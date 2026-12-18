//! What unwrap, bake and preview all need from a mesh face: how it splits
//! into triangles, its corner normals (smooth or hard), and its tangents.

use bevy_mikktspace::{Geometry, StdOps, TangentSpace, generate_tangents};
use bhippi_geom::{EdgeId, FaceId, HalfEdgeId, Mesh, VertexId};

use crate::math::{V2, V3, add, area2, basis, cross, dot, len, normalize, scale, sub};
use crate::uv::UvMap;

/// The positions of a face's corners.
pub(crate) fn face_points(mesh: &Mesh, f: FaceId) -> Vec<V3> {
    mesh.face_vertices(f).map(|v| mesh.position(v).unwrap_or_default()).collect()
}

/// Newell's normal: twice the area vector, right for concave faces too.
pub(crate) fn area_vector(p: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 1..p.len().saturating_sub(1) {
        n = add(n, cross(sub(p[i], p[0]), sub(p[i + 1], p[0])));
    }
    n
}

/// Splits a face into triangles of corner indices. Convex corners fan out;
/// concave faces are cut ear by ear, so no triangle leaves the face.
pub fn triangulate(p: &[V3]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return Vec::new();
    }
    let up = normalize(area_vector(p));
    let fan: Vec<[usize; 3]> = (1..n - 1).map(|i| [0, i, i + 1]).collect();
    let good = |t: &[usize; 3]| dot(area_vector(&t.map(|k| p[k])), up) > 0.0;
    // A fan whose triangles all face up and whose turns are all convex.
    if n == 3 || (fan.iter().all(good) && (0..n).all(|i| good(&[i, (i + 1) % n, (i + 2) % n]))) {
        return fan;
    }
    let (t, b) = basis(up);
    let q: Vec<V2> = p.iter().map(|&v| [dot(v, t), dot(v, b)]).collect();
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&i| {
            let c = [left[(i + m - 1) % m], left[i], left[(i + 1) % m]];
            let [x, y, z] = c.map(|k| q[k]);
            area2(x, y, z) > 0.0
                && !left.iter().any(|&k| {
                    !c.contains(&k)
                        && area2(x, y, q[k]) >= 0.0
                        && area2(y, z, q[k]) >= 0.0
                        && area2(z, x, q[k]) >= 0.0
                })
        });
        // A self-crossing outline has no ear left: take any corner.
        let i = ear.unwrap_or(0);
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
    }
    out.push([left[0], left[1], left[2]]);
    out
}

/// Edges whose faces meet at more than `degrees`. Pass them as seams to
/// [`crate::uv::unwrap`] so a hard edge never lies inside a chart.
pub fn hard_edges(mesh: &Mesh, degrees: f32) -> Vec<EdgeId> {
    let limit = degrees.to_radians().cos();
    let normal = |f: FaceId| normalize(area_vector(&face_points(mesh, f)));
    mesh.edges()
        .filter(|&e| match (mesh.face(e.half(0)), mesh.face(e.half(1))) {
            (Some(a), Some(b)) => dot(normal(a), normal(b)) < limit,
            _ => false,
        })
        .collect()
}

/// Normals per face corner (by face slot, in `Mesh::face_vertices` order).
/// Faces round a vertex share a normal while the edges between them turn by
/// at most `degrees`; 180 is smooth everywhere, 0 is flat shaded. Edges
/// marked sharp (`Mesh::marks`) always break the shading, except at 180,
/// which gives the cage's directions.
pub fn corner_normals(mesh: &Mesh, degrees: f32) -> Vec<Vec<V3>> {
    let use_marks = degrees < 180.0;
    let limit = degrees.clamp(0.0, 180.0).to_radians().cos() - 1e-5;
    let mut face_n = vec![[0.0; 3]; mesh.face_slots()];
    for f in mesh.faces() {
        face_n[f.index()] = normalize(area_vector(&face_points(mesh, f)));
    }
    // A face's share at a corner: its normal, weighted by the corner angle.
    let share = |h: HalfEdgeId, f: FaceId| -> V3 {
        let at = |v: VertexId| mesh.position(v).unwrap_or_default();
        let o = at(mesh.from(h));
        let a = normalize(sub(at(mesh.to(h)), o));
        let b = normalize(sub(at(mesh.from(mesh.prev(h))), o));
        scale(face_n[f.index()], dot(a, b).clamp(-1.0, 1.0).acos())
    };
    let soft = |a: FaceId, b: FaceId, e: EdgeId| {
        dot(face_n[a.index()], face_n[b.index()]) >= limit && !(use_marks && mesh.marks.sharp(e))
    };
    let mut out = vec![Vec::new(); mesh.face_slots()];
    for f in mesh.faces() {
        for h in mesh.face_halfedges(f) {
            let mut sum = share(h, f);
            // Walk both ways round the vertex until a hard edge or a border.
            let (mut at, mut g, mut closed) = (h, f, false);
            loop {
                let out_h = mesh.prev(at).twin();
                let Some(next) = mesh.face(out_h) else { break };
                if !soft(g, next, out_h.edge()) {
                    break;
                }
                if out_h == h {
                    closed = true;
                    break;
                }
                sum = add(sum, share(out_h, next));
                (at, g) = (out_h, next);
            }
            if !closed {
                (at, g) = (h, f);
                while let Some(next) = mesh.face(at.twin()) {
                    if !soft(g, next, at.edge()) {
                        break;
                    }
                    let out_h = mesh.next(at.twin());
                    if out_h == h {
                        break;
                    }
                    sum = add(sum, share(out_h, next));
                    (at, g) = (out_h, next);
                }
            }
            let n = normalize(sum);
            out[f.index()].push(if len(n) > 0.5 { n } else { face_n[f.index()] });
        }
    }
    out
}

/// One triangle of a mesh with everything a texel needs.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceTri {
    pub vertices: [bhippi_geom::VertexId; 3],
    pub face: FaceId,
    pub pos: [V3; 3],
    /// Shading normals (smooth up to the smoothing angle).
    pub normal: [V3; 3],
    /// Normals smooth over every edge: the cage's directions.
    pub cage: [V3; 3],
    pub uv: [V2; 3],
    /// MikkTSpace tangent and sign: texture "up" is `cross(n, t) · w`.
    pub tangent: [[f32; 4]; 3],
}

struct Mikk<'a>(&'a mut [SurfaceTri]);

impl Geometry<StdOps> for Mikk<'_> {
    fn num_faces(&self) -> usize {
        self.0.len()
    }
    fn num_vertices_of_face(&self, _: usize) -> usize {
        3
    }
    fn position(&self, f: usize, v: usize) -> [f32; 3] {
        self.0[f].pos[v]
    }
    fn normal(&self, f: usize, v: usize) -> [f32; 3] {
        self.0[f].normal[v]
    }
    fn tex_coord(&self, f: usize, v: usize) -> [f32; 2] {
        // MikkTSpace wants v upward; ours (as in glTF) points down.
        let t = self.0[f].uv[v];
        [t[0], 1.0 - t[1]]
    }
    fn set_tangent(&mut self, space: Option<TangentSpace>, f: usize, v: usize) {
        if let Some(s) = space {
            self.0[f].tangent[v] = s.tangent_encoded();
        }
    }
}

/// The mesh's triangles with normals, UVs (zero without a map) and
/// MikkTSpace tangents.
pub fn surface(mesh: &Mesh, uv: Option<&UvMap>, smooth_angle: f32) -> Vec<SurfaceTri> {
    let normals = corner_normals(mesh, smooth_angle);
    let cage = corner_normals(mesh, 180.0);
    let mut out = Vec::new();
    for f in mesh.faces() {
        let p = face_points(mesh, f);
        let corners = match uv {
            Some(map) => match map.corners.get(f.index()) {
                Some(Some(c)) if c.len() == p.len() => Some(c),
                _ => continue,
            },
            None => None,
        };
        let vertices: Vec<_> = mesh.face_vertices(f).collect();
        for c in triangulate(&p) {
            let normal = c.map(|k| normals[f.index()][k]);
            out.push(SurfaceTri {
                vertices: c.map(|k| vertices[k]),
                face: f,
                pos: c.map(|k| p[k]),
                normal,
                cage: c.map(|k| cage[f.index()][k]),
                uv: corners.map_or([[0.0; 2]; 3], |u| c.map(|k| u[k])),
                tangent: normal.map(|n| {
                    let t = basis(n).0;
                    [t[0], t[1], t[2], 1.0]
                }),
            });
        }
    }
    if uv.is_some() {
        // The error type has no values: this cannot fail.
        let _ = generate_tangents(&mut Mikk(&mut out));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_concave_face_splits_into_triangles_that_stay_inside() {
        // An L: area 3. A fan from corner 0 is fine, from corner 2 is not.
        let l = [[0., 0.], [2., 0.], [2., 1.], [1., 1.], [1., 2.], [0., 2.]];
        for turn in 0..6 {
            let p: Vec<V3> =
                (0..6).map(|i| l[(i + turn) % 6]).map(|v: [f32; 2]| [v[0], v[1], 0.0]).collect();
            let tris = triangulate(&p);
            assert_eq!(tris.len(), 4);
            let areas: Vec<f32> =
                tris.iter().map(|t| area_vector(&t.map(|k| p[k]))[2] * 0.5).collect();
            assert!(areas.iter().all(|&a| a > 0.0), "turn {turn}: {areas:?}");
            assert!((areas.iter().sum::<f32>() - 3.0).abs() < 1e-5);
        }
    }
}
