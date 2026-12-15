//! Booleans (task G3.4, acceptance C9): union, difference and intersection
//! of closed meshes through `manifold-rust` (the G0.4 decision). Our n-gons
//! are cut into triangles on the way in; the result comes back as
//! triangles, welded and checked by the kernel.

use std::fmt;

use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error, MeshGL64};

use crate::mesh::{KernelError, Mesh, VertexId};
use crate::polys::{V3, quad, triangles};

/// Which boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Difference,
    Intersection,
}

/// Why a boolean was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BooleanError {
    pub code: &'static str,
    pub message: String,
}

impl fmt::Display for BooleanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for BooleanError {}

fn err(code: &'static str, message: impl Into<String>) -> BooleanError {
    BooleanError { code, message: message.into() }
}

/// From this many faces each, the two meshes are made ready side by side on
/// two threads (about 40 % of the time of a large boolean).
const BOTH_AT_ONCE: usize = 5_000;

/// Our mesh as a Manifold. Refuses open input, naming the operand.
pub(crate) fn to_manifold(mesh: &Mesh, which: &str) -> Result<Manifold, BooleanError> {
    if !mesh.is_closed() {
        return Err(err(
            "not_closed",
            format!("The {which} mesh has holes or no faces; booleans need closed meshes."),
        ));
    }
    let mut map = vec![0u32; mesh.vertex_slots()];
    let mut points: Vec<V3> = Vec::with_capacity(mesh.vertex_count());
    for v in mesh.vertices() {
        map[v.index()] = points.len() as u32;
        points.push(mesh.position(v).expect("live vertex").map(f64::from));
    }
    let mut gl = MeshGL64 { num_prop: 3, ..Default::default() };
    gl.vert_properties = points.as_flattened().to_vec();
    gl.tri_verts.reserve(mesh.face_count() * 6);
    let mut outline: Vec<u32> = Vec::new();
    for f in mesh.faces() {
        outline.clear();
        outline.extend(mesh.face_vertices(f).map(|v| map[v.index()]));
        if let Some(two) = quad(&points, &outline) {
            gl.tri_verts.extend(two.as_flattened().iter().map(|i| u64::from(*i)));
        } else {
            for t in triangles(&points, &outline) {
                gl.tri_verts.extend(t.map(u64::from));
            }
        }
    }
    let m = Manifold::from_mesh_gl64(&gl);
    if m.status() != Error::NoError {
        return Err(err(
            "not_manifold",
            format!("The {which} mesh was refused by the boolean engine: {:?}.", m.status()),
        ));
    }
    Ok(m)
}

/// A Manifold back to our mesh, every point multiplied by `scale`, with its
/// split vertices merged.
pub(crate) fn from_manifold(m: &Manifold, scale: f64) -> Result<Mesh, KernelError> {
    let gl = m.get_mesh_gl64(-1);
    let width = gl.num_prop as usize;
    let count = gl.vert_properties.len() / width;
    let mut to: Vec<usize> = (0..count).collect();
    for (&a, &b) in gl.merge_from_vert.iter().zip(&gl.merge_to_vert) {
        to[a as usize] = b as usize;
    }
    let mut used = vec![false; count];
    for &i in &gl.tri_verts {
        used[to[i as usize]] = true;
    }
    let mut mesh = Mesh::new();
    let mut ids = vec![VertexId(0); count];
    for (i, p) in gl.vert_properties.chunks_exact(width).enumerate().filter(|(i, _)| used[*i]) {
        ids[i] = mesh.add_vertex([0, 1, 2].map(|k| (p[k] * scale) as f32));
    }
    for t in gl.tri_verts.as_chunks::<3>().0 {
        mesh.add_face(&t.map(|i| ids[to[i as usize]]))?;
    }
    match mesh.pinched_vertices().first() {
        Some(&vertex) => Err(KernelError::Pinched { vertex }),
        None => Ok(mesh),
    }
}

/// `a` op `b`. An empty result is an empty mesh.
pub fn boolean(a: &Mesh, b: &Mesh, op: BoolOp) -> Result<Mesh, BooleanError> {
    let (ma, mb) = if a.face_count().min(b.face_count()) < BOTH_AT_ONCE {
        (to_manifold(a, "first"), to_manifold(b, "second"))
    } else {
        std::thread::scope(|s| {
            let first = s.spawn(|| to_manifold(a, "first"));
            let mb = to_manifold(b, "second");
            (first.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), mb)
        })
    };
    let (ma, mb) = (ma?, mb?);
    let r = match op {
        BoolOp::Union => ma.union(&mb),
        BoolOp::Difference => ma.difference(&mb),
        BoolOp::Intersection => ma.intersection(&mb),
    };
    if r.status() != Error::NoError {
        return Err(err(
            "boolean_failed",
            format!("The boolean engine reported {:?}.", r.status()),
        ));
    }
    if r.is_empty() {
        return Ok(Mesh::new());
    }
    from_manifold(&r, 1.0).map_err(|e| err("bad_result", e.to_string()))
}
