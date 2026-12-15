//! Alembic (`.abc`) reader, our own code (engine plan §9.4, task G3.16), and
//! its counterpart, the writer ([`write`], task G3.17).
//!
//! Three layers: [`ogawa`] (the container: groups and data blocks),
//! [`archive`] (objects, properties, samples, time samplings) and [`schema`]
//! (Xform, PolyMesh, SubD, Curves, Points, Camera, FaceSet). [`read_scene`]
//! gives the object tree as the file has it; [`read_bytes`] turns it into
//! the crate's [`Model`].
//!
//! What a model gets: every visible PolyMesh and SubD (as its control mesh)
//! at the first sample, in world space, with normals and UVs. Everything
//! else in the file (curves, points, cameras, face sets, animation, hidden
//! objects, custom attributes) is named in the model's warnings.
//!
//! The file is never trusted: offsets and sizes are checked against the
//! bytes, loops in the tree are cut, and how much is decoded is capped.
//! Old HDF5 archives are refused with a message.

mod archive;
mod ogawa;
mod schema;
#[cfg(test)]
mod testkit;
pub mod write;

use std::path::Path;

pub use self::archive::TimeSampling;
pub use self::schema::{IDENTITY, Kind, M4, Object, Param, PolyData, Scene, Scope, Shape};
use crate::ReadError;
use crate::model::{Mesh, Model};

/// Reads an Alembic file into a model.
pub fn read(path: &Path) -> Result<Model, ReadError> {
    let bytes = std::fs::read(path).map_err(|e| ReadError(format!("cannot open the file: {e}")))?;
    read_bytes(&bytes)
}

/// The object tree of an Alembic archive at its first sample.
pub fn read_scene(bytes: &[u8]) -> Result<Scene, ReadError> {
    schema::Reader::read(bytes).map_err(ReadError)
}

/// Reads an Alembic archive held in memory into a model (before
/// `Model::finish`, which [`crate::read`] runs).
pub fn read_bytes(bytes: &[u8]) -> Result<Model, ReadError> {
    let scene = read_scene(bytes)?;
    let mut model = Model { warnings: scene.warnings.clone(), ..Model::default() };
    let mut notes = Notes::default();
    for o in &scene.objects {
        notes.object(o);
        if !o.visible {
            continue;
        }
        if let Shape::Mesh(data) = &o.shape {
            match build_mesh(&o.name, data, &o.world) {
                Some(built) => {
                    model.source_faces += built.faces;
                    model.source_quads += built.quads;
                    if built.skipped > 0 {
                        model.warnings.push(format!(
                            "{}: {} faces with bad point numbers are skipped",
                            o.name, built.skipped
                        ));
                    }
                    model.meshes.push(built.mesh);
                }
                None => model.warnings.push(format!("{}: the mesh has no faces", o.name)),
            }
        }
    }
    notes.finish(&scene, &mut model.warnings);
    if scene.objects.is_empty() {
        model.warnings.push("the file has no objects".into());
    }
    Ok(model)
}

/// What the model does not reproduce, gathered to say once per kind.
#[derive(Default)]
struct Notes {
    cameras: Vec<String>,
    curves: Vec<String>,
    points: Vec<String>,
    subds: usize,
    creased: usize,
    face_sets: usize,
    hidden: usize,
    other: Vec<String>,
    extra: usize,
    animated: usize,
    most_samples: u32,
    sampling: usize,
    topology: usize,
}

/// Up to three names, then how many more.
fn names(list: &[String]) -> String {
    let mut text = list.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > 3 {
        text.push_str(&format!(" and {} more", list.len() - 3));
    }
    text
}

impl Notes {
    fn object(&mut self, o: &Object) {
        if o.samples > 1 {
            self.animated += 1;
            if o.samples > self.most_samples {
                self.most_samples = o.samples;
                self.sampling = o.time_sampling;
            }
        }
        self.topology += usize::from(o.topology_changes);
        self.extra += usize::from(o.extra_attributes);
        let hidden_shape = !o.visible && !matches!(o.kind, Kind::Group | Kind::Xform);
        self.hidden += usize::from(hidden_shape);
        match &o.shape {
            Shape::Camera { focal_length, .. } => {
                self.cameras.push(format!("{} ({focal_length:.0} mm)", o.name));
            }
            Shape::Curves { curves, points } => {
                self.curves.push(format!("{} ({curves} curves, {points} points)", o.name));
            }
            Shape::Points { points } => self.points.push(format!("{} ({points} points)", o.name)),
            Shape::FaceSet { .. } => self.face_sets += 1,
            Shape::Mesh(data) if o.kind == Kind::SubD => {
                self.subds += 1;
                self.creased += usize::from(data.creases + data.corners + data.holes > 0);
            }
            Shape::Mesh(_) => {}
            Shape::None => match o.kind {
                Kind::Other => self.other.push(format!("{} ({})", o.name, o.schema)),
                Kind::Group | Kind::Xform => {}
                // A shape whose data could not be read already has a warning.
                _ => {}
            },
        }
    }

    fn finish(self, scene: &Scene, out: &mut Vec<String>) {
        if !self.cameras.is_empty() {
            out.push(format!("cameras are not shown: {}", names(&self.cameras)));
        }
        if !self.curves.is_empty() {
            out.push(format!("curves are not shown: {}", names(&self.curves)));
        }
        if !self.points.is_empty() {
            out.push(format!("points are not shown: {}", names(&self.points)));
        }
        if self.subds > 0 {
            let creases =
                if self.creased > 0 { "; creases, corners and holes are ignored" } else { "" };
            out.push(format!(
                "{} subdivision surfaces are shown as their control meshes, not smoothed{creases}",
                self.subds
            ));
        }
        if self.face_sets > 0 {
            out.push(format!("{} face sets (material groups) are not used", self.face_sets));
        }
        if self.hidden > 0 {
            out.push(format!("{} hidden objects are not shown", self.hidden));
        }
        if !self.other.is_empty() {
            out.push(format!("objects of unknown kinds are not read: {}", names(&self.other)));
        }
        if self.extra > 0 {
            out.push(format!(
                "custom attributes (vertex colours, user properties) on {} objects are not read",
                self.extra
            ));
        }
        if self.animated > 0 {
            let timing = match scene.time_samplings.get(self.sampling) {
                Some(ts) => match ts.rate() {
                    Some(rate) => {
                        format!(", {rate:.3} per second from {:.3} s", ts.start())
                    }
                    None if ts.time_per_cycle.is_some() => format!(
                        ", {} per cycle of {:.3} s from {:.3} s",
                        ts.times.len(),
                        ts.time_per_cycle.unwrap_or(0.0),
                        ts.start()
                    ),
                    None => format!(", at uneven times from {:.3} s", ts.start()),
                },
                None => String::new(),
            };
            let topology = if self.topology > 0 {
                format!(" ({} meshes change their faces over time)", self.topology)
            } else {
                String::new()
            };
            out.push(format!(
                "animation is not played: {} objects change over time, up to {} samples{timing}{topology}; the first sample is shown",
                self.animated, self.most_samples
            ));
        }
    }
}

struct Built {
    mesh: Mesh,
    faces: usize,
    quads: usize,
    skipped: usize,
}

fn point(m: &M4, p: [f32; 3]) -> [f32; 3] {
    let p = p.map(f64::from);
    std::array::from_fn(|j| (p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + m[3][j]) as f32)
}

fn det3(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// The matrix that carries normals: the cofactors of the upper 3×3 (its
/// inverse transpose times its determinant), signed so normals keep their side.
fn normal_matrix(m: &M4) -> [[f64; 3]; 3] {
    let sign = if det3(m) < 0.0 { -1.0 } else { 1.0 };
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let (a, b) = ((i + 1) % 3, (i + 2) % 3);
            let (c, d) = ((j + 1) % 3, (j + 2) % 3);
            sign * (m[a][c] * m[b][d] - m[a][d] * m[b][c])
        })
    })
}

fn normal(m: &[[f64; 3]; 3], n: [f32; 3]) -> [f32; 3] {
    let n = n.map(f64::from);
    let v: [f64; 3] = std::array::from_fn(|j| n[0] * m[0][j] + n[1] * m[1][j] + n[2] * m[2][j]);
    let len = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if len > 0.0 && len.is_finite() { v.map(|x| (x / len) as f32) } else { [0.0, 1.0, 0.0] }
}

/// Where a parameter's value for one corner is found.
struct Lookup<'p, const N: usize> {
    param: &'p Param<N>,
    scope: Scope,
}

impl<'p, const N: usize> Lookup<'p, N> {
    /// Settles the scope (from the counts when the file does not say) and
    /// drops a parameter whose scope cannot be told.
    fn new(
        param: Option<&'p Param<N>>,
        points: usize,
        faces: usize,
        corners: usize,
    ) -> Option<Self> {
        let param = param?;
        let count = param.indices.as_ref().map_or(param.values.len(), Vec::len);
        let scope = match param.scope {
            Scope::Unknown if count == corners => Scope::FaceVarying,
            Scope::Unknown if count == points => Scope::Vertex,
            Scope::Unknown if count == faces => Scope::Uniform,
            Scope::Unknown | Scope::Constant => return None,
            known => known,
        };
        Some(Self { param, scope })
    }

    fn per_point(&self) -> bool {
        self.scope == Scope::Vertex
    }

    fn get(&self, face: usize, point: usize, corner: usize) -> Option<[f32; N]> {
        let at = match self.scope {
            Scope::Uniform => face,
            Scope::Vertex => point,
            _ => corner,
        };
        let at = match &self.param.indices {
            Some(indices) => *indices.get(at)? as usize,
            None => at,
        };
        self.param.values.get(at).copied()
    }
}

/// One mesh in world space, triangulated. Alembic lists a face's corners
/// clockwise; the model wants them counter-clockwise, so triangles are
/// turned (and turned back under a mirroring transform).
fn build_mesh(name: &str, data: &PolyData, world: &M4) -> Option<Built> {
    let points = data.positions.len();
    let corners = data.face_indices.len();
    let normals = Lookup::new(data.normals.as_ref(), points, data.face_counts.len(), corners);
    let uvs = Lookup::new(data.uvs.as_ref(), points, data.face_counts.len(), corners);
    // Points are shared between faces unless a value differs per corner.
    let shared = normals.as_ref().is_none_or(Lookup::per_point)
        && uvs.as_ref().is_none_or(Lookup::per_point);
    let nmat = normal_matrix(world);
    let mirrored = det3(world) < 0.0;
    let mut mesh = Mesh { name: name.to_string(), ..Mesh::default() };
    if shared {
        mesh.positions = data.positions.iter().map(|p| point(world, *p)).collect();
        if let Some(n) = &normals {
            mesh.normals = (0..points)
                .map(|i| n.get(0, i, 0).map(|v| normal(&nmat, v)))
                .collect::<Option<_>>()
                .unwrap_or_default();
        }
        if let Some(uv) = &uvs {
            mesh.uvs = (0..points)
                .map(|i| uv.get(0, i, 0).map(|v| [v[0], 1.0 - v[1]]))
                .collect::<Option<_>>()
                .unwrap_or_default();
        }
    }
    let (mut faces, mut quads, mut skipped) = (0, 0, 0);
    let mut corner = 0usize;
    for (face, &count) in data.face_counts.iter().enumerate() {
        let Ok(count) = usize::try_from(count) else {
            skipped += 1;
            continue;
        };
        let Some(face_points) =
            corner.checked_add(count).and_then(|end| data.face_indices.get(corner..end))
        else {
            // The counts ask for more corners than the file has.
            skipped += data.face_counts.len() - face;
            break;
        };
        let first = corner;
        corner += count;
        if count < 3 {
            continue;
        }
        let valid = face_points.iter().all(|&p| usize::try_from(p).is_ok_and(|p| p < points));
        if !valid {
            skipped += 1;
            continue;
        }
        let base = if shared { 0 } else { mesh.positions.len() as u32 };
        if !shared {
            for (k, &p) in face_points.iter().enumerate() {
                let p = p as usize;
                mesh.positions.push(point(world, data.positions[p]));
                if let Some(v) = normals.as_ref().and_then(|n| n.get(face, p, first + k)) {
                    mesh.normals.push(normal(&nmat, v));
                }
                if let Some(v) = uvs.as_ref().and_then(|uv| uv.get(face, p, first + k)) {
                    mesh.uvs.push([v[0], 1.0 - v[1]]);
                }
            }
        }
        let at = |k: usize| if shared { face_points[k] as u32 } else { base + k as u32 };
        for k in 1..count - 1 {
            if mirrored {
                mesh.indices.extend_from_slice(&[at(0), at(k), at(k + 1)]);
            } else {
                mesh.indices.extend_from_slice(&[at(0), at(k + 1), at(k)]);
            }
        }
        faces += 1;
        quads += usize::from(count == 4);
    }
    // Values that did not cover every vertex are dropped (normals are then
    // computed by `Model::finish`).
    if mesh.normals.len() != mesh.positions.len() {
        mesh.normals.clear();
    }
    if mesh.uvs.len() != mesh.positions.len() {
        mesh.uvs.clear();
    }
    (!mesh.indices.is_empty()).then_some(Built { mesh, faces, quads, skipped })
}

#[cfg(test)]
mod tests;
