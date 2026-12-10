//! USD (`.usd`, `.usda`, `.usdc`, `.usdz`) through `openusd` (MIT, pure
//! Rust), which reads the files and composes the stage (references,
//! payloads, variants, instancing). From the composed stage this reads:
//! Mesh prims (polygons, normals, UVs with their interpolation and indices,
//! left-handed orientation), the primitive shapes (Sphere, Cube, Cylinder,
//! Cone, Capsule) built as polygons, every xformOp kind down the prim tree (with
//! `!invert!` and `!resetXformStack!`), the stage's up axis and units,
//! display colours and UsdPreviewSurface colours, metal and roughness.

use std::collections::HashMap;
use std::path::Path;

use openusd::{gf, sdf, tf, usd, vt};

use crate::ReadError;
use crate::model::{self, Material, Mesh, Model};

type M4 = [[f64; 4]; 4];
const I4: M4 = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];

/// An attribute's value: its default, else its first time sample.
fn value(prim: &usd::Prim, name: &str) -> Option<vt::Value> {
    let attr = prim.attribute(tf::Token::from(name));
    attr.get::<vt::Value>().ok().flatten().or_else(|| {
        let first = *attr.time_sample_times().ok()?.first()?;
        attr.get_at::<vt::Value>(usd::TimeCode::new(first)).ok().flatten()
    })
}

/// An attribute's value at a time code (None: as [alue]).
fn value_at(prim: &usd::Prim, name: &str, time: Option<f64>) -> Option<vt::Value> {
    match time {
        None => value(prim, name),
        Some(t) => prim
            .attribute(tf::Token::from(name))
            .get_at::<vt::Value>(usd::TimeCode::new(t))
            .ok()
            .flatten()
            .or_else(|| value(prim, name)),
    }
}

/// The time codes an attribute is sampled at.
fn sample_times(prim: &usd::Prim, name: &str) -> Vec<f64> {
    prim.attribute(tf::Token::from(name)).time_sample_times().unwrap_or_default()
}

fn vec3s(v: &vt::Value) -> Option<Vec<[f32; 3]>> {
    Some(match v {
        vt::Value::Vec3fVec(a) => a.iter().map(|p| [p.x, p.y, p.z]).collect(),
        vt::Value::Vec3dVec(a) => a.iter().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect(),
        vt::Value::Vec3hVec(a) => {
            a.iter().map(|p| [p.x.to_f32(), p.y.to_f32(), p.z.to_f32()]).collect()
        }
        _ => return None,
    })
}

fn vec2s(v: &vt::Value) -> Option<Vec<[f32; 2]>> {
    Some(match v {
        vt::Value::Vec2fVec(a) => a.iter().map(|p| [p.x, p.y]).collect(),
        vt::Value::Vec2dVec(a) => a.iter().map(|p| [p.x as f32, p.y as f32]).collect(),
        vt::Value::Vec2hVec(a) => a.iter().map(|p| [p.x.to_f32(), p.y.to_f32()]).collect(),
        _ => return None,
    })
}

fn ints(v: &vt::Value) -> Option<Vec<i64>> {
    Some(match v {
        vt::Value::IntVec(a) => a.iter().map(|&i| i64::from(i)).collect(),
        vt::Value::Int64Vec(a) => a.clone(),
        vt::Value::UintVec(a) => a.iter().map(|&i| i64::from(i)).collect(),
        _ => return None,
    })
}

fn scalar(v: &vt::Value) -> Option<f64> {
    Some(match v {
        vt::Value::Float(x) => f64::from(*x),
        vt::Value::Double(x) => *x,
        vt::Value::Half(x) => f64::from(x.to_f32()),
        vt::Value::Int(x) => f64::from(*x),
        _ => return None,
    })
}

fn vec3(v: &vt::Value) -> Option<[f64; 3]> {
    Some(match v {
        vt::Value::Vec3f(p) => [f64::from(p.x), f64::from(p.y), f64::from(p.z)],
        vt::Value::Vec3d(p) => [p.x, p.y, p.z],
        vt::Value::Vec3h(p) => {
            [f64::from(p.x.to_f32()), f64::from(p.y.to_f32()), f64::from(p.z.to_f32())]
        }
        vt::Value::Vec3i(p) => [f64::from(p.x), f64::from(p.y), f64::from(p.z)],
        // A color written as a one-element array.
        other => {
            vec3s(other).and_then(|a| a.first().map(|p| [0, 1, 2].map(|i| f64::from(p[i]))))?
        }
    })
}

fn token(v: &vt::Value) -> Option<String> {
    match v {
        vt::Value::Token(t) => Some(t.as_str().to_string()),
        vt::Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn tokens(v: &vt::Value) -> Vec<String> {
    match v {
        vt::Value::TokenVec(a) => a.iter().map(|t| t.as_str().to_string()).collect(),
        vt::Value::StringVec(a) => a.clone(),
        _ => Vec::new(),
    }
}

fn mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, cell) in col.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

fn translate(t: [f64; 3]) -> M4 {
    let mut m = I4;
    m[3][0] = t[0];
    m[3][1] = t[1];
    m[3][2] = t[2];
    m
}

fn scale(s: [f64; 3]) -> M4 {
    let mut m = I4;
    m[0][0] = s[0];
    m[1][1] = s[1];
    m[2][2] = s[2];
    m
}

fn rot(axis: usize, deg: f64) -> M4 {
    let (s, c) = deg.to_radians().sin_cos();
    let mut m = I4;
    let (a, b) = match axis {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    m[a][a] = c;
    m[a][b] = s;
    m[b][a] = -s;
    m[b][b] = c;
    m
}

fn quat(w: f64, x: f64, y: f64, z: f64) -> M4 {
    let l = (w * w + x * x + y * y + z * z).sqrt().max(1e-300);
    let (w, x, y, z) = (w / l, x / l, y / l, z / l);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y), 0.0],
        [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x), 0.0],
        [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// The general 4×4 inverse (identity when singular).
fn invert(m: &M4) -> M4 {
    let a: Vec<f64> = m.iter().flatten().copied().collect();
    let mut inv = [0.0f64; 16];
    let cof = |r: usize, c: usize| {
        let rows: Vec<usize> = (0..4).filter(|&i| i != r).collect();
        let cols: Vec<usize> = (0..4).filter(|&i| i != c).collect();
        let e = |i: usize, j: usize| a[cols[j] * 4 + rows[i]];
        let det3 = e(0, 0) * (e(1, 1) * e(2, 2) - e(1, 2) * e(2, 1))
            - e(0, 1) * (e(1, 0) * e(2, 2) - e(1, 2) * e(2, 0))
            + e(0, 2) * (e(1, 0) * e(2, 1) - e(1, 1) * e(2, 0));
        if (r + c).is_multiple_of(2) { det3 } else { -det3 }
    };
    // a[c*4 + r] is row r, column c.
    let mut det = 0.0;
    for c in 0..4 {
        det += a[c * 4] * cof(0, c);
    }
    if det.abs() < 1e-300 || !det.is_finite() {
        return I4;
    }
    for r in 0..4 {
        for c in 0..4 {
            // inverse(r, c) = cofactor(c, r) / det
            inv[c * 4 + r] = cof(c, r) / det;
        }
    }
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, cell) in col.iter_mut().enumerate() {
            *cell = inv[c * 4 + r];
        }
    }
    out
}

fn matrix(v: &vt::Value) -> Option<M4> {
    let vt::Value::Matrix4d(gf::Mat4d(e)) = v else { return None };
    // Row-vector matrices with translation in the last row: the same memory
    // order as column-major column-vector ones.
    let mut out = [[0.0; 4]; 4];
    for (i, x) in e.iter().enumerate() {
        out[i / 4][i % 4] = *x;
    }
    Some(out)
}

/// One xformOp as a matrix (column-vector convention).
fn op_matrix(prim: &usd::Prim, op: &str, time: Option<f64>) -> Option<M4> {
    let v = value_at(prim, op, time)?;
    let kind = op.strip_prefix("xformOp:")?;
    let kind = kind.split(':').next().unwrap_or(kind);
    Some(match kind {
        "translate" => translate(vec3(&v)?),
        "scale" => match scalar(&v) {
            Some(s) => scale([s; 3]),
            None => scale(vec3(&v)?),
        },
        "rotateX" => rot(0, scalar(&v)?),
        "rotateY" => rot(1, scalar(&v)?),
        "rotateZ" => rot(2, scalar(&v)?),
        "transform" => matrix(&v)?,
        "orient" => match &v {
            vt::Value::Quatf(q) => {
                quat(f64::from(q.w), f64::from(q.x), f64::from(q.y), f64::from(q.z))
            }
            vt::Value::Quatd(q) => quat(q.w, q.x, q.y, q.z),
            vt::Value::Quath(q) => quat(
                f64::from(q.w.to_f32()),
                f64::from(q.x.to_f32()),
                f64::from(q.y.to_f32()),
                f64::from(q.z.to_f32()),
            ),
            _ => return None,
        },
        three if three.starts_with("rotate") && three.len() == 9 => {
            // rotateXYZ: X first, then Y, then Z (column vectors: Rz·Ry·Rx).
            let r = vec3(&v)?;
            let order: Vec<usize> = three[6..]
                .chars()
                .map(|c| match c {
                    'X' => 0,
                    'Y' => 1,
                    _ => 2,
                })
                .collect();
            let mut m = I4;
            for &axis in &order {
                m = mul(&rot(axis, r[axis]), &m);
            }
            m
        }
        _ => return None,
    })
}

/// A prim's local transform from its xformOpOrder, and whether it resets
/// the parent's transform.
fn local(prim: &usd::Prim, time: Option<f64>) -> (M4, bool) {
    let order = value(prim, "xformOpOrder").map(|v| tokens(&v)).unwrap_or_default();
    let mut m = I4;
    let mut reset = false;
    for op in order {
        if op == "!resetXformStack!" {
            reset = true;
            m = I4;
            continue;
        }
        let (inverse, name) = match op.strip_prefix("!invert!") {
            Some(n) => (true, n.to_string()),
            None => (false, op.clone()),
        };
        if let Some(o) = op_matrix(prim, &name, time) {
            m = mul(&m, &if inverse { invert(&o) } else { o });
        }
    }
    (m, reset)
}

fn world(prim: &usd::Prim) -> M4 {
    world_at(prim, None)
}

fn world_at(prim: &usd::Prim, time: Option<f64>) -> M4 {
    // `ancestors` starts with the prim itself.
    let chain: Vec<usd::Prim> = prim.ancestors().collect();
    let mut m = I4;
    for p in chain.iter().rev() {
        let (l, reset) = local(p, time);
        m = if reset { l } else { mul(&m, &l) };
    }
    m
}

/// A primvar's values spread to face corners: by interpolation (constant,
/// uniform per face, vertex/varying per point, faceVarying per corner) and
/// its indices if any.
fn corners<T: Copy>(
    values: &[T],
    indices: Option<&[i64]>,
    interpolation: &str,
    face_index: usize,
    point: usize,
    corner: usize,
) -> Option<T> {
    let i = match interpolation {
        "constant" => 0,
        "uniform" => face_index,
        "faceVarying" => corner,
        _ => point,
    };
    let i = match indices {
        Some(ix) => usize::try_from(*ix.get(i)?).ok()?,
        None => i,
    };
    values.get(i).copied()
}

/// A primvar's values, indices and interpolation.
struct Primvar<T> {
    values: Vec<T>,
    indices: Option<Vec<i64>>,
    interpolation: String,
}

fn primvar<T>(
    prim: &usd::Prim,
    name: &str,
    read: impl Fn(&vt::Value) -> Option<Vec<T>>,
    default_interp: &str,
) -> Option<Primvar<T>> {
    let attr = prim.attribute(tf::Token::from(name));
    let v = attr.get::<vt::Value>().ok().flatten()?;
    let values = read(&v)?;
    let interpolation = attr
        .metadata::<vt::Value>("interpolation")
        .ok()
        .flatten()
        .and_then(|v| token(&v))
        .unwrap_or_else(|| default_interp.to_string());
    let indices = value(prim, &format!("{name}:indices")).and_then(|v| ints(&v));
    Some(Primvar { values, indices, interpolation })
}

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let stage = usd::Stage::open(&path.to_string_lossy())
        .map_err(|e| ReadError(format!("Not a readable USD file: {e}")))?;
    let mut out = Model::default();
    for e in stage.composition_errors() {
        out.warnings.push(format!("composition: {e}"));
    }
    // Units and up axis to the viewer's Y-up metres.
    let meters = stage
        .stage_metadata("metersPerUnit")
        .ok()
        .flatten()
        .and_then(|v| scalar(&v))
        .filter(|m| *m > 0.0)
        .unwrap_or(0.01);
    let z_up = stage.stage_metadata("upAxis").ok().flatten().and_then(|v| token(&v)).as_deref()
        == Some("Z");
    let mut root = scale([meters; 3]);
    if z_up {
        root =
            mul(&[[1., 0., 0., 0.], [0., 0., -1., 0.], [0., 1., 0., 0.], [0., 0., 0., 1.]], &root);
    }
    let mut paths: Vec<sdf::Path> = Vec::new();
    stage
        .traverse(usd::PrimPredicate::DEFAULT, |p| paths.push(p.clone()))
        .map_err(|e| ReadError(format!("Not a readable USD file: {e}")))?;
    let mut material_of: HashMap<String, usize> = HashMap::new();
    let mut built: Vec<(usd::Prim, Built)> = Vec::new();
    for p in &paths {
        let Ok(prim) = stage.prim(p.clone()) else { continue };
        let Ok(Some(t)) = prim.type_name() else { continue };
        let g = match t.as_str() {
            "Mesh" => geom(&prim),
            "Sphere" | "Cube" | "Cylinder" | "Cone" | "Capsule" => shape(&prim, t.as_str()),
            _ => continue,
        };
        if let Some(b) = g.and_then(|g| mesh(&prim, g, &root, &mut material_of, &mut out)) {
            built.push((prim, b));
        }
    }
    // Skins and animation (UsdSkel; animated transforms).
    let mut anim = Anim::new(&stage);
    for (prim, b) in built {
        let mesh = anim.attach(&prim, b, &mut out);
        out.meshes.push(mesh);
    }
    anim.finish(&mut out, root);
    if out.meshes.is_empty() {
        // A layer of overrides (meant to be used by another file): show the
        // geometry its overrides carry, if any.
        let mut all: Vec<sdf::Path> = Vec::new();
        let _ = stage.traverse(usd::PrimPredicate::ALL, |p| all.push(p.clone()));
        for p in all.iter().filter(|p| !paths.contains(p)) {
            let Ok(prim) = stage.prim(p.clone()) else { continue };
            if let Some(g) = geom(&prim)
                && let Some(b) = mesh(&prim, g, &root, &mut material_of, &mut out)
            {
                out.meshes.push(b.mesh);
            }
        }
        if !out.meshes.is_empty() {
            out.warnings.push(
                "this layer only overrides another file; shown are the shapes it carries".into(),
            );
        } else if paths.is_empty() {
            return Err(ReadError(
                "This USD layer only holds overrides for another file (no shapes of its own). \
                 Open the file that uses it."
                    .into(),
            ));
        }
    }
    Ok(out)
}

/// A mesh as built, with what its skin needs: the file's own points, the
/// point and the untransformed normal behind each corner.
struct Built {
    mesh: Mesh,
    points: Vec<[f32; 3]>,
    corner_point: Vec<usize>,
    local_normals: Vec<[f32; 3]>,
}

/// A prim's polygons in its own space, as a Mesh prim holds them.
struct Geom {
    points: Vec<[f32; 3]>,
    counts: Vec<i64>,
    indices: Vec<i64>,
    left: bool,
    normals: Option<Primvar<[f32; 3]>>,
    st: Option<Primvar<[f32; 2]>>,
}

/// A Mesh prim's polygons, normals and UVs.
fn geom(prim: &usd::Prim) -> Option<Geom> {
    let points = value(prim, "points").and_then(|v| vec3s(&v))?;
    let counts = value(prim, "faceVertexCounts").and_then(|v| ints(&v))?;
    let indices = value(prim, "faceVertexIndices").and_then(|v| ints(&v))?;
    let left = value(prim, "orientation").and_then(|v| token(&v)).as_deref() == Some("leftHanded");
    let normals = primvar(prim, "primvars:normals", vec3s, "vertex")
        .or_else(|| primvar(prim, "normals", vec3s, "vertex"));
    let st = primvar(prim, "primvars:st", vec2s, "faceVarying")
        .or_else(|| primvar(prim, "primvars:uv", vec2s, "faceVarying"))
        .or_else(|| primvar(prim, "primvars:st0", vec2s, "faceVarying"));
    Some(Geom { points, counts, indices, left, normals, st })
}

/// Polygons built up one corner at a time (for the primitive shapes).
#[derive(Default)]
struct Shape {
    points: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    counts: Vec<i64>,
    indices: Vec<i64>,
}

impl Shape {
    /// Adds a point with its normal and UV; returns its number.
    fn vert(&mut self, p: [f64; 3], n: [f64; 3], uv: [f64; 2]) -> i64 {
        self.points.push(p.map(|x| x as f32));
        self.normals.push(n.map(|x| x as f32));
        self.uvs.push(uv.map(|x| x as f32));
        self.points.len() as i64 - 1
    }

    /// Adds a face (counter-clockwise seen from outside).
    fn face(&mut self, corners: &[i64]) {
        self.counts.push(corners.len() as i64);
        self.indices.extend_from_slice(corners);
    }

    /// A surface of revolution round the w axis: rows from top to bottom,
    /// each (distance from the axis, height, normal across, normal along,
    /// v). A row at distance 0 closes the surface with triangles.
    fn lathe(&mut self, rows: &[(f64, f64, f64, f64, f64)], segments: usize, point: Frame) {
        let first = self.points.len() as i64;
        let cols = segments + 1;
        for &(r, w, nr, nw, v) in rows {
            for j in 0..cols {
                let a = std::f64::consts::TAU * j as f64 / segments as f64;
                let (s, c) = a.sin_cos();
                let u = j as f64 / segments as f64;
                self.vert(point([r * c, r * s, w]), point([nr * c, nr * s, nw]), [u, v]);
            }
        }
        let at = |i: usize, j: usize| first + (i * cols + j) as i64;
        for i in 0..rows.len().saturating_sub(1) {
            for j in 0..segments {
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                if rows[i].0 == 0.0 {
                    self.face(&[a, b, c]);
                } else if rows[i + 1].0 == 0.0 {
                    self.face(&[a, b, d]);
                } else {
                    self.face(&[a, b, c, d]);
                }
            }
        }
    }

    /// A flat round cap at height `w`, facing +w (`up`) or -w.
    fn disc(&mut self, r: f64, w: f64, up: bool, segments: usize, point: Frame) {
        let n = point([0.0, 0.0, if up { 1.0 } else { -1.0 }]);
        let mut ring: Vec<i64> = (0..segments)
            .map(|j| {
                let a = std::f64::consts::TAU * j as f64 / segments as f64;
                let (s, c) = a.sin_cos();
                self.vert(point([r * c, r * s, w]), n, [0.5 + 0.5 * c, 0.5 + 0.5 * s])
            })
            .collect();
        if !up {
            ring.reverse();
        }
        self.face(&ring);
    }
}

/// Places a point given along the w axis onto the shape's own axis.
type Frame = fn([f64; 3]) -> [f64; 3];

/// Around the edge of the round shapes.
const SEGMENTS: usize = 32;
/// Pole to pole on a sphere (half of them on each end of a capsule).
const RINGS: usize = 16;

/// A UsdGeom primitive (Sphere, Cube, Cylinder, Cone, Capsule) as
/// polygons, centred on the origin, from its schema attributes and their
/// defaults: smooth normals on curved parts, flat on caps and cube faces.
fn shape(prim: &usd::Prim, kind: &str) -> Option<Geom> {
    let num = |name: &str, default: f64| {
        value(prim, name).and_then(|v| scalar(&v)).filter(|x| x.is_finite()).unwrap_or(default)
    };
    // Rotations (cyclic swaps) from the w axis onto X, Y or Z.
    let point: Frame = match value(prim, "axis").and_then(|v| token(&v)).as_deref() {
        Some("X") => |p| [p[2], p[0], p[1]],
        Some("Y") => |p| [p[1], p[2], p[0]],
        _ => |p| p,
    };
    let mut s = Shape::default();
    let quarter = RINGS / 2;
    let arc = |i: usize| std::f64::consts::PI * i as f64 / RINGS as f64;
    match kind {
        "Sphere" => {
            let r = num("radius", 1.0);
            let rows: Vec<_> = (0..=RINGS)
                .map(|i| {
                    let (sn, cs) = arc(i).sin_cos();
                    let sn = if i == 0 || i == RINGS { 0.0 } else { sn };
                    (r * sn, r * cs, sn, cs, 1.0 - i as f64 / RINGS as f64)
                })
                .collect();
            s.lathe(&rows, SEGMENTS, point);
        }
        "Capsule" => {
            let (r, h) = (num("radius", 0.5), num("height", 1.0));
            // Top half-sphere, the straight part, bottom half-sphere; v by
            // length along the outline.
            let length = std::f64::consts::PI * r + h;
            let mut rows = Vec::new();
            for (range, w, before) in [(0..=quarter, h / 2.0, 0.0), (quarter..=RINGS, -h / 2.0, h)]
            {
                for i in range {
                    let (sn, cs) = arc(i).sin_cos();
                    let sn = if i == 0 || i == RINGS { 0.0 } else { sn };
                    let along = r * arc(i) + before;
                    let v = if length > 0.0 { 1.0 - along / length } else { 0.0 };
                    rows.push((r * sn, w + r * cs, sn, cs, v));
                }
            }
            s.lathe(&rows, SEGMENTS, point);
        }
        "Cylinder" => {
            let (r, h) = (num("radius", 1.0), num("height", 2.0));
            s.lathe(&[(r, h / 2.0, 1.0, 0.0, 1.0), (r, -h / 2.0, 1.0, 0.0, 0.0)], SEGMENTS, point);
            s.disc(r, h / 2.0, true, SEGMENTS, point);
            s.disc(r, -h / 2.0, false, SEGMENTS, point);
        }
        "Cone" => {
            let (r, h) = (num("radius", 1.0), num("height", 2.0));
            // The side's normal leans up by the slope.
            let l = (h * h + r * r).sqrt().max(1e-20);
            let (nr, nw) = (h / l, r / l);
            s.lathe(&[(0.0, h / 2.0, nr, nw, 1.0), (r, -h / 2.0, nr, nw, 0.0)], SEGMENTS, point);
            s.disc(r, -h / 2.0, false, SEGMENTS, point);
        }
        "Cube" => {
            let half = num("size", 2.0) / 2.0;
            for a in 0..3 {
                for sign in [1.0, -1.0] {
                    // Two in-face directions u × v = the face's axis.
                    let (ua, va) = ((a + 1) % 3, (a + 2) % 3);
                    let mut n = [0.0; 3];
                    n[a] = sign;
                    let corner = |du: f64, dv: f64| {
                        let mut p = [0.0; 3];
                        p[a] = sign * half;
                        p[ua] = du * half;
                        p[va] = dv * half;
                        p
                    };
                    let mut quad = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .map(|(du, dv)| (corner(du, dv), [(du + 1.0) / 2.0, (dv + 1.0) / 2.0]));
                    if sign < 0.0 {
                        quad.reverse();
                    }
                    let ids = quad.map(|(p, uv)| s.vert(p, n, uv));
                    s.face(&ids);
                }
            }
        }
        _ => return None,
    }
    Some(Geom {
        points: s.points,
        counts: s.counts,
        indices: s.indices,
        left: false,
        normals: Some(Primvar { values: s.normals, indices: None, interpolation: "vertex".into() }),
        st: Some(Primvar { values: s.uvs, indices: None, interpolation: "vertex".into() }),
    })
}

fn mesh(
    prim: &usd::Prim,
    g: Geom,
    root: &M4,
    material_of: &mut HashMap<String, usize>,
    out: &mut Model,
) -> Option<Built> {
    let Geom { points, counts, indices, left, normals, st } = g;
    let world = mul(root, &world(prim));
    let nworld = normal_matrix(&world);
    let flip = (det3(&world) < 0.0) != left;
    let material = material_for(prim, material_of, out);
    let mut m = Mesh {
        name: prim.path().to_string().rsplit('/').next().unwrap_or("Mesh").to_string(),
        material,
        ..Default::default()
    };
    let mut corner_point = Vec::new();
    let mut local_normals = Vec::new();
    let mut corner = 0usize;
    for (face, &n) in counts.iter().enumerate() {
        let n = usize::try_from(n).ok()?;
        if corner + n > indices.len() {
            break;
        }
        if n >= 3 {
            let base = m.positions.len() as u32;
            for k in 0..n {
                let pi = usize::try_from(indices[corner + k]).ok()?;
                let p = points.get(pi).copied().unwrap_or([0.0; 3]);
                let w = apply(&world, [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
                m.positions.push([w[0] as f32, w[1] as f32, w[2] as f32]);
                corner_point.push(pi);
                if let Some(nv) = normals.as_ref().and_then(|pv| {
                    corners(
                        &pv.values,
                        pv.indices.as_deref(),
                        &pv.interpolation,
                        face,
                        pi,
                        corner + k,
                    )
                }) {
                    local_normals.push(if left { nv.map(|x| -x) } else { nv });
                    let d = dir(&nworld, [f64::from(nv[0]), f64::from(nv[1]), f64::from(nv[2])]);
                    m.normals.push(if left { d.map(|x| -x) } else { d });
                }
                if let Some(uv) = st.as_ref().and_then(|pv| {
                    corners(
                        &pv.values,
                        pv.indices.as_deref(),
                        &pv.interpolation,
                        face,
                        pi,
                        corner + k,
                    )
                }) {
                    m.uvs.push([uv[0], 1.0 - uv[1]]);
                }
            }
            for k in 1..n as u32 - 1 {
                if flip {
                    m.indices.extend_from_slice(&[base, base + k + 1, base + k]);
                } else {
                    m.indices.extend_from_slice(&[base, base + k, base + k + 1]);
                }
            }
            out.source_faces += 1;
            if n == 4 {
                out.source_quads += 1;
            }
        }
        corner += n;
    }
    if m.normals.len() != m.positions.len() {
        m.normals.clear();
        local_normals.clear();
    }
    if m.uvs.len() != m.positions.len() {
        m.uvs.clear();
    }
    (!m.indices.is_empty()).then_some(Built { mesh: m, points, corner_point, local_normals })
}

/// The mesh's colour: its bound UsdPreviewSurface (diffuse colour, metal,
/// roughness), else its display colour.
fn material_for(
    prim: &usd::Prim,
    material_of: &mut HashMap<String, usize>,
    out: &mut Model,
) -> Option<usize> {
    let stage = prim.stage();
    let bound = prim
        .relationship(tf::Token::from("material:binding"))
        .targets()
        .ok()
        .and_then(|t| t.into_iter().next());
    if let Some(mat_path) = bound {
        let key = mat_path.to_string();
        if let Some(&i) = material_of.get(&key) {
            return Some(i);
        }
        let mat = stage.prim(mat_path.clone()).ok()?;
        // The surface shader: the material's outputs:surface connection, or
        // any UsdPreviewSurface child.
        let shader = mat
            .attribute(tf::Token::from("outputs:surface"))
            .connections()
            .ok()
            .and_then(|c| c.into_iter().next())
            .and_then(|p| stage.prim(p.prim_path()).ok())
            .or_else(|| {
                mat.children().ok()?.into_iter().find(|c| {
                    value(c, "info:id").and_then(|v| token(&v)).as_deref()
                        == Some("UsdPreviewSurface")
                })
            });
        let mut material = Material {
            name: key.rsplit('/').next().unwrap_or("").to_string(),
            ..Default::default()
        };
        if let Some(s) = shader {
            // A texture wired to the colour: its UsdUVTexture's file.
            let texture = s
                .attribute(tf::Token::from("inputs:diffuseColor"))
                .connections()
                .ok()
                .and_then(|c| c.into_iter().next())
                .and_then(|p| stage.prim(p.prim_path()).ok())
                .and_then(|tex| value(&tex, "inputs:file"))
                .and_then(|v| match v {
                    vt::Value::AssetPath(a) => Some(
                        a.resolved_path().map_or_else(|| a.authored_path.clone(), str::to_string),
                    ),
                    _ => None,
                });
            if let Some(file) = texture {
                match texture_source(&file, stage) {
                    Ok(source) => {
                        material.base_color_texture =
                            Some(out.pending_texture(source, file.clone()));
                    }
                    Err(e) => out.warnings.push(format!("texture {file}: {e}")),
                }
            }
            if let Some(c) = value(&s, "inputs:diffuseColor").and_then(|v| vec3(&v)) {
                let c = c.map(|x| x as f32);
                material.base_color = [c[0], c[1], c[2], 1.0];
            }
            if let Some(m) = value(&s, "inputs:metallic").and_then(|v| scalar(&v)) {
                material.metallic = m as f32;
            }
            if let Some(r) = value(&s, "inputs:roughness").and_then(|v| scalar(&v)) {
                material.roughness = r as f32;
            }
            if let Some(o) = value(&s, "inputs:opacity").and_then(|v| scalar(&v)) {
                material.base_color[3] = o as f32;
            }
        }
        out.materials.push(material);
        material_of.insert(key, out.materials.len() - 1);
        return Some(out.materials.len() - 1);
    }
    let display = value(prim, "primvars:displayColor").and_then(|v| vec3s(&v))?;
    let c = *display.first()?;
    let key = format!("displayColor {:.4} {:.4} {:.4}", c[0], c[1], c[2]);
    if let Some(&i) = material_of.get(&key) {
        return Some(i);
    }
    out.materials.push(Material {
        name: "displayColor".into(),
        base_color: [c[0], c[1], c[2], 1.0],
        ..Default::default()
    });
    material_of.insert(key, out.materials.len() - 1);
    Some(out.materials.len() - 1)
}

/// A texture file: a plain path (relative ones from the stage's own
/// folder) or a file inside a package (`scene.usdz[textures/a.png]`).
fn texture_source(file: &str, stage: &usd::Stage) -> Result<crate::model::TextureSource, String> {
    let bytes =
        if let Some((package, inner)) = file.strip_suffix(']').and_then(|f| f.split_once('[')) {
            let f = std::fs::File::open(package).map_err(|e| e.to_string())?;
            let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
            let mut entry = zip.by_name(inner).map_err(|e| e.to_string())?;
            let mut v = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut v).map_err(|e| e.to_string())?;
            v
        } else {
            let path = Path::new(file);
            let path = if path.is_relative() {
                let root = stage.root_layer().identifier().to_string();
                Path::new(&root).parent().map_or_else(|| path.to_path_buf(), |d| d.join(path))
            } else {
                path.to_path_buf()
            };
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?
        };
    Ok(crate::model::TextureSource::Bytes(bytes))
}

fn apply(m: &M4, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
}

fn dir(m: &M4, d: [f64; 3]) -> [f32; 3] {
    let v = [0, 1, 2].map(|r| m[0][r] * d[0] + m[1][r] * d[1] + m[2][r] * d[2]);
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-20);
    [(v[0] / l) as f32, (v[1] / l) as f32, (v[2] / l) as f32]
}

fn det3(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}

/// The inverse-transpose of the upper 3×3, for normals.
fn normal_matrix(m: &M4) -> M4 {
    let mut i = invert(m);
    i[3] = [0.0, 0.0, 0.0, 1.0];
    let mut t = i;
    for r in 0..3 {
        for c in 0..3 {
            t[c][r] = i[r][c];
        }
    }
    t
}

fn matrices(v: &vt::Value) -> Vec<M4> {
    match v {
        vt::Value::Matrix4dVec(a) => a
            .iter()
            .map(|m| {
                let mut out = [[0.0; 4]; 4];
                for (i, x) in m.0.iter().enumerate() {
                    out[i / 4][i % 4] = *x;
                }
                out
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn quats(v: &vt::Value) -> Option<Vec<[f32; 4]>> {
    Some(match v {
        vt::Value::QuatfVec(a) => a.iter().map(|q| [q.x, q.y, q.z, q.w]).collect(),
        vt::Value::QuatdVec(a) => {
            a.iter().map(|q| [q.x as f32, q.y as f32, q.z as f32, q.w as f32]).collect()
        }
        vt::Value::QuathVec(a) => {
            a.iter().map(|q| [q.x.to_f32(), q.y.to_f32(), q.z.to_f32(), q.w.to_f32()]).collect()
        }
        _ => return None,
    })
}

fn floats_of(v: &vt::Value) -> Option<Vec<f32>> {
    Some(match v {
        vt::Value::FloatVec(a) => a.clone(),
        vt::Value::DoubleVec(a) => a.iter().map(|&x| x as f32).collect(),
        vt::Value::HalfVec(a) => a.iter().map(|x| x.to_f32()).collect(),
        _ => return None,
    })
}

fn to_f32(m: &M4) -> [[f32; 4]; 4] {
    m.map(|c| c.map(|v| v as f32))
}

/// The first target of a relationship on the prim or its ancestors.
fn bound_target(prim: &usd::Prim, rel: &str) -> Option<sdf::Path> {
    std::iter::once(prim.clone()).chain(prim.ancestors()).find_map(|p| {
        p.relationship(tf::Token::from(rel)).targets().ok().and_then(|t| t.into_iter().next())
    })
}

/// A skeleton's joints as model bones.
struct Skel {
    joints: Vec<String>,
    bones: Vec<usize>,
    bind: Vec<M4>,
    animation: Option<sdf::Path>,
}

/// Skins and animation found while building the meshes.
struct Anim<'s> {
    stage: &'s usd::Stage,
    start: f64,
    per_second: f64,
    skeletons: HashMap<String, Skel>,
    /// Meshes an animated transform moves: their bone, prim and sample times.
    moving: Vec<(usize, usd::Prim, Vec<f64>)>,
}

impl<'s> Anim<'s> {
    fn new(stage: &'s usd::Stage) -> Self {
        let per_second = stage.time_codes_per_second();
        Self {
            stage,
            start: stage.start_time_code(),
            per_second: if per_second > 0.0 { per_second } else { 24.0 },
            skeletons: HashMap::new(),
            moving: Vec::new(),
        }
    }

    /// The skeleton at `path` as bones (made once).
    fn skeleton(&mut self, path: &sdf::Path, out: &mut Model) -> Option<&Skel> {
        let key = path.to_string();
        if !self.skeletons.contains_key(&key) {
            let prim = self.stage.prim(path.clone()).ok()?;
            let joints: Vec<String> =
                value(&prim, "joints").map(|v| tokens(&v)).unwrap_or_default();
            if joints.is_empty() {
                return None;
            }
            let bind = value(&prim, "bindTransforms").map(|v| matrices(&v)).unwrap_or_default();
            let rest = value(&prim, "restTransforms").map(|v| matrices(&v)).unwrap_or_default();
            let skel_bone = out.bones.len();
            out.bones.push(model::Bone {
                name: key.rsplit('/').next().unwrap_or("Skeleton").to_string(),
                parent: None,
                rest: to_f32(&world(&prim)),
                inherit: false,
                joint: false,
            });
            let mut bones = Vec::with_capacity(joints.len());
            for (i, name) in joints.iter().enumerate() {
                // The parent joint is the path one level up.
                let parent = name
                    .rsplit_once('/')
                    .and_then(|(up, _)| joints[..i].iter().position(|j| j == up));
                let local = match (rest.get(i), parent) {
                    (Some(r), _) => *r,
                    (None, Some(p)) => match (bind.get(p), bind.get(i)) {
                        (Some(bp), Some(bi)) => mul(&invert(bp), bi),
                        _ => I4,
                    },
                    (None, None) => bind.get(i).copied().unwrap_or(I4),
                };
                bones.push(out.bones.len());
                out.bones.push(model::Bone {
                    name: name.rsplit('/').next().unwrap_or(name).to_string(),
                    parent: Some(parent.map_or(skel_bone, |p| bones[p])),
                    rest: to_f32(&local),
                    inherit: true,
                    joint: true,
                });
            }
            let bind = if bind.len() == joints.len() { bind } else { vec![I4; joints.len()] };
            let animation = bound_target(&prim, "skel:animationSource");
            self.skeletons.insert(key.clone(), Skel { joints, bones, bind, animation });
        }
        self.skeletons.get(&key)
    }

    /// Gives a built mesh its skin (UsdSkel) or makes it follow its
    /// animated transform.
    fn attach(&mut self, prim: &usd::Prim, b: Built, out: &mut Model) -> Mesh {
        let Built { mut mesh, points, corner_point, local_normals } = b;
        if let Some(skel_path) = bound_target(prim, "skel:skeleton")
            && let Some(skin) =
                self.skin(prim, &skel_path, &points, &corner_point, &local_normals, out)
        {
            mesh.skin = Some(skin);
            return mesh;
        }
        // Animated transforms on the mesh or above it.
        let mut times: Vec<f64> = std::iter::once(prim.clone())
            .chain(prim.ancestors())
            .flat_map(|p| {
                let ops = value(&p, "xformOpOrder").map(|v| tokens(&v)).unwrap_or_default();
                ops.into_iter()
                    .map(|op| op.trim_start_matches("!invert!").to_string())
                    .flat_map(|op| sample_times(&p, &op))
                    .collect::<Vec<_>>()
            })
            .collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        if times.len() > 1 {
            let bone = out.bones.len();
            out.bones.push(model::Bone {
                name: mesh.name.clone(),
                parent: None,
                rest: to_f32(&world(prim)),
                inherit: false,
                joint: false,
            });
            let n = corner_point.len();
            mesh.skin = Some(model::Skin {
                bones: vec![bone],
                inverse_bind: vec![model::IDENTITY],
                joints: vec![[0; 4]; n],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
                bind_positions: corner_point
                    .iter()
                    .map(|&p| points.get(p).copied().unwrap_or_default())
                    .collect(),
                bind_normals: local_normals,
                dual_quaternion: Vec::new(),
                skinned: false,
            });
            self.moving.push((bone, prim.clone(), times));
        }
        mesh
    }

    fn skin(
        &mut self,
        prim: &usd::Prim,
        skel_path: &sdf::Path,
        points: &[[f32; 3]],
        corner_point: &[usize],
        local_normals: &[[f32; 3]],
        out: &mut Model,
    ) -> Option<model::Skin> {
        let (joints, bones, bind) = {
            let s = self.skeleton(skel_path, out)?;
            (s.joints.clone(), s.bones.clone(), s.bind.clone())
        };
        let index_attr = prim.attribute(tf::Token::from("primvars:skel:jointIndices"));
        let indices = index_attr.get::<vt::Value>().ok().flatten().and_then(|v| ints(&v))?;
        let weights = value(prim, "primvars:skel:jointWeights").and_then(|v| floats_of(&v))?;
        let size = index_attr
            .metadata::<vt::Value>("elementSize")
            .ok()
            .flatten()
            .and_then(|v| scalar(&v))
            .map_or(1, |s| s.max(1.0) as usize);
        let constant = index_attr
            .metadata::<vt::Value>("interpolation")
            .ok()
            .flatten()
            .and_then(|v| token(&v))
            .as_deref()
            == Some("constant");
        // The mesh's own joint order, when it names a subset.
        let mesh_joints: Vec<String> = std::iter::once(prim.clone())
            .chain(prim.ancestors())
            .find_map(|p| value(&p, "skel:joints").map(|v| tokens(&v)).filter(|j| !j.is_empty()))
            .unwrap_or_default();
        let map: Vec<Option<usize>> = if mesh_joints.is_empty() {
            (0..joints.len()).map(Some).collect()
        } else {
            mesh_joints.iter().map(|m| joints.iter().position(|j| j == m)).collect()
        };
        let geom_bind =
            value(prim, "primvars:skel:geomBindTransform").and_then(|v| matrix(&v)).unwrap_or(I4);
        let inverse_bind: Vec<[[f32; 4]; 4]> =
            bind.iter().map(|b| to_f32(&mul(&invert(b), &geom_bind))).collect();
        let influences = |point: usize| -> ([u16; 4], [f32; 4]) {
            let base = if constant { 0 } else { point * size };
            let mut list: Vec<(u16, f32)> = (0..size)
                .filter_map(|k| {
                    let j = usize::try_from(*indices.get(base + k)?).ok()?;
                    let w = *weights.get(base + k)?;
                    let joint = (*map.get(j)?)?;
                    (w > 0.0).then_some((u16::try_from(joint).ok()?, w))
                })
                .collect();
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            list.truncate(4);
            let total: f32 = list.iter().map(|x| x.1).sum();
            let mut jo = [0u16; 4];
            let mut we = [0.0f32; 4];
            for (k, (j, w)) in list.into_iter().enumerate() {
                jo[k] = j;
                we[k] = if total > 0.0 { w / total } else { 0.0 };
            }
            (jo, we)
        };
        let mut skin = model::Skin {
            bones,
            inverse_bind,
            skinned: true,
            bind_normals: local_normals.to_vec(),
            ..model::Skin::default()
        };
        for &p in corner_point {
            let (j, w) = influences(p);
            skin.joints.push(j);
            skin.weights.push(w);
            skin.bind_positions.push(points.get(p).copied().unwrap_or_default());
        }
        Some(skin)
    }

    /// The clips: one per skeleton animation, one for animated transforms.
    fn finish(self, out: &mut Model, root: M4) {
        out.root = to_f32(&root);
        let seconds = |t: f64| ((t - self.start) / self.per_second) as f32;
        if !self.moving.is_empty() {
            let mut tracks = Vec::new();
            let mut duration = 0.0f32;
            for (bone, prim, keys) in &self.moving {
                // USD interpolates the op values themselves (a rotateY from 0
                // to 360 turns all the way round), so sample between the
                // keys too: 30 a second, plus every key.
                let mut times = keys.clone();
                if let (Some(&first), Some(&last)) = (keys.first(), keys.last()) {
                    let step = (self.per_second / 30.0).max((last - first) / 18_000.0).max(1e-6);
                    let mut t = first;
                    while t < last {
                        times.push(t);
                        t += step;
                    }
                }
                times.sort_by(f64::total_cmp);
                times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
                let mut track = model::Track { bone: *bone, ..model::Track::default() };
                for &t in &times {
                    let (tr, r, s) = crate::pose::decompose(&to_f32(&world_at(prim, Some(t))));
                    track.times.push(seconds(t));
                    track.translation.push(tr);
                    track.rotation.push(r);
                    track.scale.push(s);
                }
                duration = duration.max(track.times.last().copied().unwrap_or(0.0));
                tracks.push(track);
            }
            out.clips.push(model::Clip {
                name: "Transforms".into(),
                duration,
                tracks,
                weights: Vec::new(),
            });
        }
        for skel in self.skeletons.values() {
            let Some(anim_path) = &skel.animation else { continue };
            let Ok(anim) = self.stage.prim(anim_path.clone()) else { continue };
            let names: Vec<String> = value(&anim, "joints").map(|v| tokens(&v)).unwrap_or_default();
            let mut times: Vec<f64> = ["translations", "rotations", "scales"]
                .iter()
                .flat_map(|a| sample_times(&anim, a))
                .collect();
            times.sort_by(f64::total_cmp);
            times.dedup();
            if names.is_empty() || times.is_empty() {
                continue;
            }
            let mut tracks: Vec<model::Track> = names
                .iter()
                .filter_map(|n| skel.joints.iter().position(|j| j == n).map(|i| skel.bones[i]))
                .map(|bone| model::Track { bone, ..model::Track::default() })
                .collect();
            let slots: Vec<Option<usize>> = names
                .iter()
                .map(|n| {
                    let i = skel.joints.iter().position(|j| j == n)?;
                    tracks.iter().position(|t| t.bone == skel.bones[i])
                })
                .collect();
            for &t in &times {
                let tr = value_at(&anim, "translations", Some(t))
                    .and_then(|v| vec3s(&v))
                    .unwrap_or_default();
                let ro = value_at(&anim, "rotations", Some(t))
                    .and_then(|v| quats(&v))
                    .unwrap_or_default();
                let sc =
                    value_at(&anim, "scales", Some(t)).and_then(|v| vec3s(&v)).unwrap_or_default();
                for (k, slot) in slots.iter().enumerate() {
                    let Some(slot) = slot else { continue };
                    let rest = crate::pose::decompose(&out.bones[tracks[*slot].bone].rest);
                    let track = &mut tracks[*slot];
                    track.times.push(seconds(t));
                    track.translation.push(tr.get(k).copied().unwrap_or(rest.0));
                    track.rotation.push(ro.get(k).copied().unwrap_or(rest.1));
                    track.scale.push(sc.get(k).copied().unwrap_or(rest.2));
                }
            }
            let duration = seconds(*times.last().unwrap_or(&self.start)).max(0.0);
            let name = anim_path.to_string().rsplit('/').next().unwrap_or("Animation").to_string();
            out.clips.push(model::Clip { name, duration, tracks, weights: Vec::new() });
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn a_text_file_with_transforms_units_and_colours() {
        let path = std::env::temp_dir().join(format!("bhippi-usd-{}.usda", std::process::id()));
        std::fs::write(
            &path,
            r#"#usda 1.0
(
    metersPerUnit = 1
    upAxis = "Z"
)
def Xform "World" (
)
{
    double3 xformOp:translate = (10, 0, 0)
    uniform token[] xformOpOrder = ["xformOp:translate"]

    def Mesh "Quad"
    {
        point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
        int[] faceVertexCounts = [4]
        int[] faceVertexIndices = [0, 1, 2, 3]
        color3f[] primvars:displayColor = [(1, 0, 0)]
        texCoord2f[] primvars:st = [(0, 0), (1, 0), (1, 1), (0, 1)] (
            interpolation = "vertex"
        )
    }
}
"#,
        )
        .unwrap();
        let m = crate::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(m.stats.triangles, 2);
        assert_eq!(m.stats.quads, 1);
        assert_eq!(m.meshes[0].uvs.len(), 4);
        assert_eq!(m.materials[0].base_color, [1.0, 0.0, 0.0, 1.0]);
        // Z-up: the quad (in the file's XY plane) lies flat in the viewer's XZ plane, moved 10 m in x.
        let (lo, hi) = m.bounds().unwrap();
        assert!((lo[0] - 10.0).abs() < 1e-5 && (hi[0] - 11.0).abs() < 1e-5, "{lo:?} {hi:?}");
        assert!((hi[1] - lo[1]).abs() < 1e-5, "flat: {lo:?} {hi:?}");
    }

    /// Reads a .usda text (metres, Y up) through a temp file.
    fn read_text(name: &str, body: &str) -> crate::model::Model {
        let path = std::env::temp_dir()
            .join(format!("bhippi-usd-prim-{name}-{}.usda", std::process::id()));
        let text = format!("#usda 1.0\n(\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\n{body}");
        std::fs::write(&path, text).unwrap();
        let m = crate::read(&path);
        std::fs::remove_file(&path).ok();
        m.unwrap()
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)
    }

    /// Every triangle faces the way its corners' normals do (outwards).
    fn faces_out(m: &crate::model::Model) {
        for mesh in &m.meshes {
            for t in mesh.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| mesh.positions[t[k] as usize]);
                let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let g = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                if g.iter().map(|x| x * x).sum::<f32>() < 1e-12 {
                    continue;
                }
                let n: f32 = t
                    .iter()
                    .map(|&i| {
                        let n = mesh.normals[i as usize];
                        n[0] * g[0] + n[1] * g[1] + n[2] * g[2]
                    })
                    .sum();
                assert!(n > 0.0, "{}: a triangle faces inwards", mesh.name);
            }
        }
    }

    #[test]
    fn a_sphere_of_radius_two() {
        let m = read_text("sphere", "def Sphere \"Ball\"\n{\n    double radius = 2\n}\n");
        assert_eq!(m.meshes.len(), 1);
        // 32 segments × 16 rings, the pole rows as triangles.
        assert_eq!(m.stats.triangles, 960);
        let (lo, hi) = m.bounds().unwrap();
        assert!(near(lo, [-2.0; 3]) && near(hi, [2.0; 3]), "{lo:?} {hi:?}");
        let mesh = &m.meshes[0];
        assert_eq!(mesh.uvs.len(), mesh.positions.len());
        // Smooth: each normal points away from the centre.
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            assert!(near(*n, p.map(|x| x / 2.0)), "{p:?} {n:?}");
        }
        faces_out(&m);
    }

    #[test]
    fn primitive_defaults_follow_the_schema() {
        // Sphere r 1, Cube size 2, Cylinder and Cone r 1 h 2, Capsule r 0.5
        // h 1 (+ its ends), all along Z.
        for (kind, tris, hi) in [
            ("Sphere", 960, [1.0, 1.0, 1.0]),
            ("Cube", 12, [1.0, 1.0, 1.0]),
            ("Cylinder", 124, [1.0, 1.0, 1.0]),
            ("Cone", 62, [1.0, 1.0, 1.0]),
            ("Capsule", 1024, [0.5, 0.5, 1.0]),
        ] {
            let m =
                read_text(&format!("default-{kind}"), &format!("def {kind} \"Shape\"\n{{\n}}\n"));
            assert_eq!(m.stats.triangles, tris, "{kind}");
            let (lo, top) = m.bounds().unwrap();
            assert!(near(top, hi) && near(lo, hi.map(|x| -x)), "{kind}: {lo:?} {top:?}");
            assert_eq!(m.meshes[0].uvs.len(), m.meshes[0].positions.len(), "{kind}");
            faces_out(&m);
        }
    }

    #[test]
    fn primitive_sizes_and_axes() {
        let m = read_text("cube", "def Cube \"Box\"\n{\n    double size = 2\n}\n");
        let (lo, hi) = m.bounds().unwrap();
        assert!(near(lo, [-1.0; 3]) && near(hi, [1.0; 3]), "{lo:?} {hi:?}");
        // Flat faces: 6 × 4 corners, each normal along an axis.
        assert_eq!(m.meshes[0].positions.len(), 24);
        assert_eq!(m.stats.quads, 6);
        let m = read_text(
            "cylinder",
            "def Cylinder \"Can\"\n{\n    uniform token axis = \"X\"\n    double height = 4\n    double radius = 1\n}\n",
        );
        let (lo, hi) = m.bounds().unwrap();
        assert!(near(lo, [-2.0, -1.0, -1.0]) && near(hi, [2.0, 1.0, 1.0]), "{lo:?} {hi:?}");
        faces_out(&m);
        let m = read_text(
            "cone",
            "def Cone \"Tip\"\n{\n    uniform token axis = \"Y\"\n    double height = 3\n    double radius = 0.5\n}\n",
        );
        let (lo, hi) = m.bounds().unwrap();
        assert!(near(lo, [-0.5, -1.5, -0.5]) && near(hi, [0.5, 1.5, 0.5]), "{lo:?} {hi:?}");
        // The point is at the top (+Y).
        let top = m.meshes[0].positions.iter().filter(|p| p[1] > 1.49).count();
        assert!(
            top > 0
                && m.meshes[0].positions.iter().filter(|p| p[1] > 1.49).all(|p| p[0].abs() < 1e-5)
        );
        faces_out(&m);
        let m = read_text(
            "capsule",
            "def Capsule \"Pill\"\n{\n    uniform token axis = \"Y\"\n    double height = 2\n    double radius = 1\n}\n",
        );
        let (lo, hi) = m.bounds().unwrap();
        assert!(near(lo, [-1.0, -2.0, -1.0]) && near(hi, [1.0, 2.0, 1.0]), "{lo:?} {hi:?}");
        faces_out(&m);
    }

    #[test]
    fn primitives_take_transforms_and_display_colour() {
        let m = read_text(
            "moved",
            r#"def Xform "World"
{
    double3 xformOp:translate = (10, 0, 0)
    uniform token[] xformOpOrder = ["xformOp:translate"]

    def Sphere "Ball"
    {
        double radius = 1
        color3f[] primvars:displayColor = [(0, 1, 0)]
        float3 xformOp:scale = (2, 2, 2)
        uniform token[] xformOpOrder = ["xformOp:scale"]
    }

    def Cube "Box"
    {
        double3 xformOp:translate = (0, 5, 0)
        double xformOp:rotateZ = 45
        uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:rotateZ"]
    }
}
"#,
        );
        assert_eq!(m.meshes.len(), 2);
        let ball = m.meshes.iter().find(|x| x.name == "Ball").unwrap();
        let lo =
            ball.positions.iter().fold([f32::MAX; 3], |a, p| [0, 1, 2].map(|k| a[k].min(p[k])));
        let hi =
            ball.positions.iter().fold([f32::MIN; 3], |a, p| [0, 1, 2].map(|k| a[k].max(p[k])));
        assert!(near(lo, [8.0, -2.0, -2.0]) && near(hi, [12.0, 2.0, 2.0]), "{lo:?} {hi:?}");
        let colour = m.materials[ball.material.unwrap()].base_color;
        assert_eq!(colour, [0.0, 1.0, 0.0, 1.0]);
        let cube = m.meshes.iter().find(|x| x.name == "Box").unwrap();
        // Turned 45° about Z: a corner reaches √2 out in x.
        let x = cube.positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!((x - (10.0 + 2f32.sqrt())).abs() < 1e-4, "{x}");
        assert!(cube.positions.iter().all(|p| p[1] > 5.0 - 1.5 && p[1] < 5.0 + 1.5));
        faces_out(&m);
    }

    #[test]
    fn the_test_folder_sphere_opens() {
        let path = std::path::Path::new(r"D:\Projects\Bhippi 3D Test\4 USD\sphere.usda");
        if !path.exists() {
            eprintln!("{} not found: skipped", path.display());
            return;
        }
        let m = crate::read(path).unwrap();
        assert_eq!(m.stats.triangles, 960);
        // radius 1 in centimetres.
        let (lo, hi) = m.bounds().unwrap();
        assert!(near(lo, [-0.01; 3]) && near(hi, [0.01; 3]), "{lo:?} {hi:?}");
    }
}
