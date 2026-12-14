//! Alembic's geometry schemas read into a [`Scene`]: the object tree with
//! each object's transform (Xform), and the first sample of each shape
//! (PolyMesh, SubD, Curves, Points, Camera, FaceSet).
//!
//! Property names and layouts are those the Alembic documentation gives
//! for `AbcGeom`: a schema's properties sit in a compound named `.xform`,
//! `.geom` or `.faceset` inside the object's own properties.

use std::collections::HashSet;

use super::archive::{Compound, Core, PropKind, Sample, TimeSampling, meta};
use super::ogawa::Group;

/// A transform, row vectors: `p' = p · M`, translation in row 3 (the
/// layout Alembic stores and `crate::model` uses).
pub type M4 = [[f64; 4]; 4];

pub const IDENTITY: M4 =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Objects nested deeper than this are not read.
const MAX_DEPTH: usize = 128;
/// Warnings kept; a damaged file could otherwise produce one per object.
const MAX_WARNINGS: usize = 48;

pub(crate) fn mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// What an object is, from its schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// No schema: only groups its children.
    Group,
    Xform,
    PolyMesh,
    SubD,
    Curves,
    Points,
    Camera,
    FaceSet,
    /// A schema this reader does not know (lights, NURBS patches, materials, …).
    Other,
}

/// Which elements of a mesh a set of values belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// One value for the whole mesh.
    Constant,
    /// One per face.
    Uniform,
    /// One per point.
    Vertex,
    /// One per corner of each face.
    FaceVarying,
    /// The file does not say (or says something unknown).
    Unknown,
}

/// Normals or UVs: values, optionally picked through indices.
#[derive(Debug, Clone, PartialEq)]
pub struct Param<const N: usize> {
    pub values: Vec<[f32; N]>,
    pub indices: Option<Vec<u32>>,
    pub scope: Scope,
}

/// The first sample of a PolyMesh or SubD.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PolyData {
    pub positions: Vec<[f32; 3]>,
    /// Corners per face.
    pub face_counts: Vec<i32>,
    /// The point of each corner, face after face (clockwise, as Alembic
    /// stores faces).
    pub face_indices: Vec<i32>,
    pub normals: Option<Param<3>>,
    pub uvs: Option<Param<2>>,
    /// The mesh has per-point velocities (not read).
    pub has_velocities: bool,
    /// Creases, corners and holes of a SubD (counted, not applied).
    pub creases: usize,
    pub corners: usize,
    pub holes: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    None,
    Mesh(PolyData),
    Curves {
        curves: usize,
        points: usize,
    },
    Points {
        points: usize,
    },
    /// Focal length and film width in millimetres; clipping in scene units.
    Camera {
        focal_length: f64,
        horizontal_aperture_mm: f64,
        near: f64,
        far: f64,
    },
    FaceSet {
        faces: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub name: String,
    /// The schema as the file names it, e.g. `AbcGeom_PolyMesh_v1`; empty for none.
    pub schema: String,
    pub kind: Kind,
    pub parent: Option<usize>,
    /// The object's own transform (identity unless it is an Xform).
    pub local: M4,
    /// False when an Xform does not inherit its parent's transform.
    pub inherits: bool,
    /// Local transform combined with the parents', at the first sample.
    pub world: M4,
    /// False when the object or a parent is marked hidden.
    pub visible: bool,
    /// Samples of what the object animates (an Xform's values, a shape's
    /// points, a camera's settings); 0 or 1: it does not change.
    pub samples: u32,
    /// Index into [`Scene::time_samplings`] for those samples.
    pub time_sampling: usize,
    /// The faces of a mesh change from sample to sample.
    pub topology_changes: bool,
    /// The object carries custom attributes (vertex colours, user
    /// properties) that are not read.
    pub extra_attributes: bool,
    pub shape: Shape,
}

/// An Alembic archive at its first sample.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    /// Parents come before their children.
    pub objects: Vec<Object>,
    pub time_samplings: Vec<TimeSampling>,
    /// The archive's metadata, e.g. `_ai_Application=Blender;…`.
    pub metadata: String,
    /// What could not be read, in words.
    pub warnings: Vec<String>,
}

pub(crate) struct Reader<'a> {
    core: Core<'a>,
    scene: Scene,
    /// Object groups already read: a group reached twice is a loop (or
    /// would make us read one object's subtree again and again).
    seen: HashSet<u64>,
    /// Bytes of shape data we may still decode.
    budget: u64,
    max_objects: usize,
    full: bool,
}

impl<'a> Reader<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Scene, String> {
        let core = Core::open(bytes)?;
        let len = bytes.len() as u64;
        let mut reader = Reader {
            scene: Scene {
                time_samplings: core.time_samplings.clone(),
                metadata: core.metadata.clone(),
                ..Scene::default()
            },
            // Ogawa shares equal blocks, so decoded data may exceed the
            // file's size, but not without limit.
            budget: (len.saturating_mul(16).saturating_add(16 << 20))
                .min(2 << 30)
                .max(len.saturating_mul(4)),
            // A real object costs well over 32 bytes of file.
            max_objects: bytes.len() / 32 + 16,
            seen: HashSet::new(),
            full: false,
            core,
        };
        let top = reader.core.top;
        reader.seen.insert(top.at);
        reader.walk(top, None, 0);
        Ok(reader.scene)
    }

    fn warn(&mut self, text: String) {
        match self.scene.warnings.len() {
            n if n < MAX_WARNINGS => self.scene.warnings.push(text),
            MAX_WARNINGS => self.scene.warnings.push("more problems are not listed".into()),
            _ => {}
        }
    }

    fn walk(&mut self, group: Group, parent: Option<usize>, depth: usize) {
        let owner =
            parent.map_or("the top object".to_string(), |p| self.scene.objects[p].name.clone());
        let headers = match self.core.object_headers(group) {
            Ok(h) => h,
            Err(e) => return self.warn(format!("{owner}: its children could not be read ({e})")),
        };
        for (i, header) in headers.into_iter().enumerate() {
            // Child 0 holds the properties and the last child the headers.
            let slot = i as u64 + 1;
            if slot + 1 >= group.count {
                self.warn(format!("{owner}: names more children than it holds"));
                break;
            }
            if self.scene.objects.len() >= self.max_objects {
                if !self.full {
                    self.full = true;
                    self.warn(
                        "the file names more objects than it can hold; the rest is skipped".into(),
                    );
                }
                return;
            }
            let child =
                match self.core.ogawa.child(group, slot).and_then(|n| self.core.ogawa.group(n)) {
                    Ok(g) => g,
                    Err(e) => {
                        self.warn(format!("{}: could not be read ({e})", header.name));
                        continue;
                    }
                };
            if child.at != 0 && !self.seen.insert(child.at) {
                self.warn(format!("{}: is in the file's tree twice; read once", header.name));
                continue;
            }
            let schema = meta(&header.metadata, "schema").unwrap_or("").to_string();
            let kind = match schema.as_str() {
                "" => Kind::Group,
                s if s.starts_with("AbcGeom_Xform") => Kind::Xform,
                s if s.starts_with("AbcGeom_PolyMesh") => Kind::PolyMesh,
                s if s.starts_with("AbcGeom_SubD") => Kind::SubD,
                s if s.starts_with("AbcGeom_Curve") => Kind::Curves,
                s if s.starts_with("AbcGeom_Points") => Kind::Points,
                s if s.starts_with("AbcGeom_Camera") => Kind::Camera,
                s if s.starts_with("AbcGeom_FaceSet") => Kind::FaceSet,
                _ => Kind::Other,
            };
            let mut object = Object {
                name: header.name,
                schema,
                kind,
                parent,
                local: IDENTITY,
                inherits: true,
                world: IDENTITY,
                visible: parent.is_none_or(|p| self.scene.objects[p].visible),
                samples: 0,
                time_sampling: 0,
                topology_changes: false,
                extra_attributes: false,
                shape: Shape::None,
            };
            if let Err(e) = self.fill(&mut object, child) {
                self.warn(format!("{}: {e}", object.name));
            }
            object.world = match parent {
                Some(p) if object.inherits => mul(&object.local, &self.scene.objects[p].world),
                _ => object.local,
            };
            let index = self.scene.objects.len();
            self.scene.objects.push(object);
            if depth + 1 < MAX_DEPTH {
                self.walk(child, Some(index), depth + 1);
            } else if child.count > 2 {
                self.warn(format!(
                    "{}: objects nested deeper than {MAX_DEPTH} levels are skipped",
                    self.scene.objects[index].name
                ));
            }
        }
    }

    /// Reads an object's own properties into `o`.
    fn fill(&mut self, o: &mut Object, group: Group) -> Result<(), String> {
        // Fewer than two children: no properties (only the headers block).
        if group.count < 2 {
            return Ok(());
        }
        let props = self.core.compound(self.core.ogawa.child(group, 0)?)?;
        // 0 hidden, 1 visible, -1 (or absent) as the parent.
        match self.core.sample(&props, "visible", 0)?.and_then(|s| s.ints().next()) {
            Some(0) => o.visible = false,
            Some(1) => o.visible = true,
            _ => {}
        }
        let geom = match o.kind {
            Kind::Xform => self.core.sub(&props, ".xform")?,
            Kind::FaceSet => self.core.sub(&props, ".faceset")?,
            Kind::Group | Kind::Other => None,
            _ => self.core.sub(&props, ".geom")?,
        };
        let Some(geom) = geom else { return Ok(()) };
        o.extra_attributes =
            [".arbGeomParams", ".userProperties"].iter().any(|n| geom.find(n).is_some());
        let animated = |o: &mut Object, name: &str| {
            if let Some((_, h)) = geom.find(name)
                && h.samples > o.samples
            {
                o.samples = h.samples;
                o.time_sampling = h.time_sampling as usize;
            }
        };
        match o.kind {
            Kind::Xform => {
                animated(o, ".vals");
                if let Some(s) = self.core.sample(&geom, ".inherits", 0)? {
                    o.inherits = s.ints().next() != Some(0);
                }
                let ops: Vec<u8> = match self.core.sample(&geom, ".ops", 0)? {
                    Some(s) => s.ints().map(|v| v as u8).collect(),
                    None => Vec::new(),
                };
                if let Some(vals) = self.core.sample(&geom, ".vals", 0)? {
                    o.local = xform(&ops, vals.floats())?;
                }
            }
            Kind::PolyMesh | Kind::SubD => {
                animated(o, "P");
                o.topology_changes = geom.find(".faceIndices").is_some_and(|(_, h)| h.samples > 1);
                let mut mesh = PolyData {
                    positions: self.vectors(&geom, "P")?,
                    face_counts: self.ints(&geom, ".faceCounts")?,
                    face_indices: self.ints(&geom, ".faceIndices")?,
                    has_velocities: geom.find(".velocities").is_some(),
                    ..PolyData::default()
                };
                mesh.uvs = self.param(&geom, "uv")?;
                if o.kind == Kind::PolyMesh {
                    mesh.normals = self.param(&geom, "N")?;
                } else {
                    let count = |name: &str| -> Result<usize, String> {
                        Ok(self.core.sample(&geom, name, 0)?.map_or(0, |s| s.elements()))
                    };
                    mesh.creases = count(".creaseLengths")?;
                    mesh.corners = count(".cornerIndices")?;
                    mesh.holes = count(".holes")?;
                }
                o.shape = Shape::Mesh(mesh);
            }
            Kind::Curves => {
                animated(o, "P");
                let count = |name: &str| -> Result<usize, String> {
                    Ok(self.core.sample(&geom, name, 0)?.map_or(0, |s| s.elements()))
                };
                o.shape = Shape::Curves { curves: count("nVertices")?, points: count("P")? };
            }
            Kind::Points => {
                animated(o, "P");
                let points = self.core.sample(&geom, "P", 0)?.map_or(0, |s| s.elements());
                o.shape = Shape::Points { points };
            }
            Kind::Camera => {
                animated(o, ".core");
                // 16 numbers: focal length, horizontal aperture (cm), …,
                // near and far clipping last.
                let core: Vec<f64> = match self.core.sample(&geom, ".core", 0)? {
                    Some(s) => s.floats().take(16).collect(),
                    None => Vec::new(),
                };
                let at = |i: usize| core.get(i).copied().unwrap_or(0.0);
                o.shape = Shape::Camera {
                    focal_length: at(0),
                    horizontal_aperture_mm: at(1) * 10.0,
                    near: at(14),
                    far: at(15),
                };
            }
            Kind::FaceSet => {
                animated(o, ".faces");
                let faces = self.core.sample(&geom, ".faces", 0)?.map_or(0, |s| s.elements());
                o.shape = Shape::FaceSet { faces };
            }
            Kind::Group | Kind::Other => {}
        }
        Ok(())
    }

    fn charge(&mut self, bytes: usize) -> Result<(), String> {
        self.budget = self.budget.checked_sub(bytes as u64).ok_or(
            "the file unpacks to far more data than its size allows; this shape is skipped",
        )?;
        Ok(())
    }

    fn ints(&mut self, geom: &Compound, name: &str) -> Result<Vec<i32>, String> {
        let Some(s) = self.core.sample(geom, name, 0)? else { return Ok(Vec::new()) };
        self.charge(s.values() * 4)?;
        // A number that is no i32 is no index we could use: it becomes -1.
        Ok(s.ints().map(|v| i32::try_from(v).unwrap_or(-1)).collect())
    }

    fn vectors<const N: usize>(
        &mut self,
        geom: &Compound,
        name: &str,
    ) -> Result<Vec<[f32; N]>, String> {
        let Some(s) = self.core.sample(geom, name, 0)? else { return Ok(Vec::new()) };
        self.vectors_of(s)
    }

    fn vectors_of<const N: usize>(&mut self, s: Sample<'a>) -> Result<Vec<[f32; N]>, String> {
        if s.extent != N {
            return Err(format!("values of {} numbers were expected, found {}", N, s.extent));
        }
        self.charge(s.values() * 4)?;
        let mut out = Vec::with_capacity(s.values() / N);
        let mut floats = s.floats();
        while let Some(first) = floats.next() {
            let mut v = [first as f32; N];
            for slot in v.iter_mut().skip(1) {
                match floats.next() {
                    Some(x) => *slot = x as f32,
                    None => return Ok(out),
                }
            }
            out.push(v);
        }
        Ok(out)
    }

    /// Normals or UVs: a plain array, or a compound of `.vals` and `.indices`.
    fn param<const N: usize>(
        &mut self,
        geom: &Compound,
        name: &str,
    ) -> Result<Option<Param<N>>, String> {
        let Some((_, header)) = geom.find(name) else { return Ok(None) };
        let scope_of = |metadata: &str| match meta(metadata, "geoScope") {
            Some("con") => Scope::Constant,
            Some("uni") => Scope::Uniform,
            Some("vtx" | "var") => Scope::Vertex,
            Some("fvr") => Scope::FaceVarying,
            _ => Scope::Unknown,
        };
        let mut scope = scope_of(&header.metadata);
        let (values, indices) = if header.kind == PropKind::Compound {
            let Some(c) = self.core.sub(geom, name)? else { return Ok(None) };
            if scope == Scope::Unknown {
                scope = c.find(".vals").map_or(scope, |(_, h)| scope_of(&h.metadata));
            }
            let values = self.vectors(&c, ".vals")?;
            let indices = match self.core.sample(&c, ".indices", 0)? {
                Some(s) => {
                    self.charge(s.values() * 4)?;
                    Some(s.ints().map(|v| u32::try_from(v).unwrap_or(u32::MAX)).collect())
                }
                None => None,
            };
            (values, indices)
        } else {
            (self.vectors(geom, name)?, None)
        };
        Ok((!values.is_empty()).then_some(Param { values, indices, scope }))
    }
}

/// An Xform's matrix from its operations and their values. Each operation
/// is one byte: the kind in the high four bits (0 scale, 1 translate,
/// 2 rotate about an axis, 3 matrix, 4/5/6 rotate about X/Y/Z), a hint in
/// the low four. Scale and translate take 3 values, rotate 4 (axis, degrees),
/// a matrix 16, the single-axis rotations 1. Later operations apply first.
fn xform(ops: &[u8], mut values: impl Iterator<Item = f64>) -> Result<M4, String> {
    let mut next = || values.next().ok_or("a transform has fewer values than its operations need");
    let mut out = IDENTITY;
    for op in ops {
        let mut m = IDENTITY;
        match op >> 4 {
            0 => {
                for (i, row) in m.iter_mut().enumerate().take(3) {
                    row[i] = next()?;
                }
            }
            1 => {
                for v in m[3].iter_mut().take(3) {
                    *v = next()?;
                }
            }
            2 => {
                let axis = [next()?, next()?, next()?];
                m = rotation(axis, next()?);
            }
            3 => {
                for v in m.iter_mut().flatten() {
                    *v = next()?;
                }
            }
            k @ 4..=6 => {
                let mut axis = [0.0; 3];
                axis[usize::from(k) - 4] = 1.0;
                m = rotation(axis, next()?);
            }
            k => return Err(format!("a transform uses an unknown operation ({k})")),
        }
        out = mul(&m, &out);
    }
    if out.iter().flatten().any(|v| !v.is_finite()) {
        return Err("a transform has numbers that are not finite; it is ignored".into());
    }
    Ok(out)
}

/// Rotation by `degrees` about `axis` (right-handed), for row vectors.
fn rotation(axis: [f64; 3], degrees: f64) -> M4 {
    let len = axis.iter().map(|a| a * a).sum::<f64>().sqrt();
    if len <= 0.0 || !len.is_finite() {
        return IDENTITY;
    }
    let [x, y, z] = axis.map(|a| a / len);
    let (s, c) = degrees.to_radians().sin_cos();
    let t = 1.0 - c;
    // The transpose of the usual column-vector matrix.
    [
        [t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.0],
        [t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.0],
        [t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(m: &M4, p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|j| p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + m[3][j])
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    #[test]
    fn xform_operations_compose_last_first() {
        // Translate by (10, 0, 0), then (listed second, applied first)
        // rotate 90 degrees about Z: +X turns to +Y, then moves.
        let ops = [1 << 4, 6 << 4];
        let m = xform(&ops, [10.0, 0.0, 0.0, 90.0].into_iter()).unwrap();
        assert!(near(apply(&m, [1.0, 0.0, 0.0]), [10.0, 1.0, 0.0]));
        // Scale, and an axis-angle rotation about X: +Y turns to +Z.
        let m = xform(&[0], [2.0, 3.0, 4.0].into_iter()).unwrap();
        assert!(near(apply(&m, [1.0, 1.0, 1.0]), [2.0, 3.0, 4.0]));
        let m = xform(&[2 << 4], [1.0, 0.0, 0.0, 90.0].into_iter()).unwrap();
        assert!(near(apply(&m, [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]));
        assert!(near(
            apply(&xform(&[4 << 4], [90.0].into_iter()).unwrap(), [0.0, 1.0, 0.0]),
            [0.0, 0.0, 1.0]
        ));
        assert!(near(
            apply(&xform(&[5 << 4], [90.0].into_iter()).unwrap(), [0.0, 0.0, 1.0]),
            [1.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn xform_refuses_missing_values_unknown_operations_and_infinities() {
        assert!(xform(&[1 << 4], [1.0, 2.0].into_iter()).is_err());
        assert!(xform(&[9 << 4], [1.0].into_iter()).is_err());
        assert!(xform(&[0], [f64::NAN, 1.0, 1.0].into_iter()).is_err());
        assert_eq!(xform(&[], std::iter::empty()).unwrap(), IDENTITY);
    }
}
