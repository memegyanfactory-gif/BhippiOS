//! Checks run after every step (task G3.7, acceptance C6): holes, flipped
//! shells, self-intersections, parts poking through each other, stray
//! vertices, zero-area faces and budget overruns. [`check`] looks at one
//! mesh; [`crate::History::checks`] runs it after every command and names
//! the command that caused each finding.
//!
//! What the intersection check does not see: two faces that share a corner
//! (they always touch there), and faces lying flat on each other.

use std::collections::BTreeMap;
use std::fmt;

use crate::mesh::{FaceId, Mesh, VertexId};
use crate::polys::{V3, cross, dot, sub, triangles};

/// Faces smaller than this are reported as zero-area.
pub const ZERO_AREA: f64 = 1e-10;

/// Limits a model must stay inside. `None` means no limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Budget {
    pub max_faces: Option<usize>,
    pub max_vertices: Option<usize>,
    pub max_triangles: Option<usize>,
}

/// One problem found in a mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// `hole`, `flipped_face`, `self_intersection`, `poking_through`,
    /// `stray_vertex`, `zero_area_face` or `over_budget`.
    pub code: &'static str,
    pub message: String,
    /// The elements involved, written `v3`, `f7`.
    pub elements: Vec<String>,
    /// Where it is: the positions of those vertices, or of the faces'
    /// corners (empty for a budget).
    pub points: Vec<[f32; 3]>,
    /// The step (counted from 1) after which it first appeared, when found
    /// through a history; `None` when it was there in the start mesh.
    pub step: Option<usize>,
    /// That step's command as text.
    pub command: Option<String>,
}

impl Finding {
    fn new(
        code: &'static str,
        message: String,
        elements: Vec<String>,
        points: Vec<[f32; 3]>,
    ) -> Self {
        Self { code, message, elements, points, step: None, command: None }
    }

    /// Takes over the step and command of the findings in `old` (the mesh
    /// one command earlier) that are the same problem; the rest get `step`
    /// and `command`. `rebuilt` says the command renumbered every id, so
    /// problems are matched by place instead of by name.
    pub(crate) fn blame(
        found: &mut [Finding],
        old: &[Finding],
        step: usize,
        command: &str,
        rebuilt: bool,
    ) {
        let sorted = |f: &Finding| {
            let mut p: Vec<[u32; 3]> = f.points.iter().map(|q| q.map(f32::to_bits)).collect();
            p.sort();
            p
        };
        let exact = |a: &Finding, b: &Finding| {
            if rebuilt && !a.points.is_empty() {
                sorted(a) == sorted(b)
            } else {
                a.elements == b.elements
            }
        };
        // A border or a part a command changed only partly is still the same.
        let partly = |a: &Finding, b: &Finding| {
            matches!(a.code, "hole" | "flipped_face")
                && if rebuilt {
                    a.points.iter().any(|q| b.points.contains(q))
                } else {
                    a.elements.iter().any(|e| b.elements.contains(e))
                }
        };
        let mut used = vec![false; old.len()];
        let mut done = vec![false; found.len()];
        for pass in 0..2 {
            for (f, done) in found.iter_mut().zip(&mut done).filter(|(_, d)| !**d) {
                let same = old.iter().enumerate().find(|(i, o)| {
                    !used[*i]
                        && o.code == f.code
                        && if pass == 0 { exact(f, o) } else { partly(f, o) }
                });
                if let Some((i, o)) = same {
                    f.step = o.step;
                    f.command.clone_from(&o.command);
                    (used[i], *done) = (true, true);
                }
            }
        }
        for (f, _) in found.iter_mut().zip(done).filter(|(_, d)| !d) {
            f.step = Some(step);
            f.command = Some(command.to_string());
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let (Some(s), Some(c)) = (self.step, &self.command) {
            write!(f, " (caused by step {s}: `{c}`)")?;
        }
        Ok(())
    }
}

fn vname(v: VertexId) -> String {
    format!("v{}", v.0)
}
fn fname(f: FaceId) -> String {
    format!("f{}", f.0)
}

/// Every check on one mesh. Findings come in a fixed order.
pub fn check(mesh: &Mesh, budget: &Budget) -> Vec<Finding> {
    let mut out = Vec::new();
    let place = |v: VertexId| mesh.position(v).expect("live vertex");
    let corners = |f: FaceId| mesh.face_vertices(f).map(place);

    // Stray vertices.
    for v in mesh.vertices() {
        if mesh.valence(v) == 0 {
            out.push(Finding::new(
                "stray_vertex",
                format!("Vertex {} has no edges.", v.0),
                vec![vname(v)],
                vec![place(v)],
            ));
        }
    }

    // Holes: one finding per border loop, named by its vertices.
    let mut seen = vec![false; mesh.edge_slots() * 2];
    for e in mesh.edges() {
        for side in 0..2 {
            let h = e.half(side);
            if mesh.is_border_half(h) && !seen[h.index()] {
                let mut verts: Vec<VertexId> = Vec::new();
                for x in mesh.loop_from(h) {
                    seen[x.index()] = true;
                    verts.push(mesh.from(x));
                }
                verts.sort_by_key(|v| v.0);
                let at = verts.iter().map(|v| place(*v)).collect();
                out.push(Finding::new(
                    "hole",
                    format!("An open border of {} edges.", verts.len()),
                    verts.into_iter().map(vname).collect(),
                    at,
                ));
            }
        }
    }

    // Zero-area faces.
    for f in mesh.faces() {
        if mesh.face_area(f) < ZERO_AREA {
            out.push(Finding::new(
                "zero_area_face",
                format!("Face {} has no area.", f.0),
                vec![fname(f)],
                corners(f).collect(),
            ));
        }
    }

    // Shells of faces.
    let faces: Vec<FaceId> = mesh.faces().collect();
    let mut index = vec![usize::MAX; mesh.face_slots()];
    for (i, f) in faces.iter().enumerate() {
        index[f.index()] = i;
    }
    let mut parent: Vec<usize> = (0..faces.len()).collect();
    fn root(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for e in mesh.edges() {
        if let (Some(a), Some(b)) = (mesh.face(e.half(0)), mesh.face(e.half(1))) {
            let (ra, rb) =
                (root(&mut parent, index[a.index()]), root(&mut parent, index[b.index()]));
            parent[ra] = rb;
        }
    }
    let shell: Vec<usize> = (0..faces.len()).map(|i| root(&mut parent, i)).collect();

    // The faces as triangles.
    struct Tri {
        face: usize,
        v: [u32; 3],
        p: [V3; 3],
        lo: V3,
        hi: V3,
    }
    let mut at = vec![[0.0; 3]; mesh.vertex_slots()];
    for v in mesh.vertices() {
        at[v.index()] = place(v).map(f64::from);
    }
    let mut tris = Vec::new();
    for (face, &f) in faces.iter().enumerate() {
        let outline: Vec<u32> = mesh.face_vertices(f).map(|v| v.0).collect();
        for v in triangles(&at, &outline) {
            let p = v.map(|x| at[x as usize]);
            let lo = [0, 1, 2].map(|k| p[0][k].min(p[1][k]).min(p[2][k]));
            let hi = [0, 1, 2].map(|k| p[0][k].max(p[1][k]).max(p[2][k]));
            tris.push(Tri { face, v, p, lo, hi });
        }
    }

    // Flipped: a closed shell that encloses less than nothing points
    // inwards, unless it is the inside of a hollow part.
    #[derive(Default)]
    struct Shell {
        open: bool,
        volume: f64,
        faces: Vec<FaceId>,
        tris: Vec<[V3; 3]>,
    }
    let mut shells: BTreeMap<usize, Shell> = BTreeMap::new();
    for (&f, &s) in faces.iter().zip(&shell) {
        let s = shells.entry(s).or_default();
        s.open |= mesh.face_halfedges(f).any(|h| mesh.is_border_half(h.twin()));
        s.faces.push(f);
    }
    for t in &tris {
        let s = shells.get_mut(&shell[t.face]).expect("shell");
        s.volume += dot(t.p[0], cross(t.p[1], t.p[2])) / 6.0;
        s.tris.push(t.p);
    }
    for s in shells.values().filter(|s| !s.open && s.volume < 0.0) {
        let probe = s.tris[0][0];
        if shells.values().any(|o| !o.open && o.volume > -s.volume && holds(&o.tris, probe)) {
            continue;
        }
        out.push(Finding::new(
            "flipped_face",
            format!("A closed part of {} faces points inwards.", s.faces.len()),
            s.faces.iter().map(|&f| fname(f)).collect(),
            s.faces.iter().flat_map(|&f| corners(f)).collect(),
        ));
    }

    // Intersections between triangles of faces sharing no vertex.
    tris.sort_by(|a, b| a.lo[0].total_cmp(&b.lo[0]));
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..tris.len() {
        for j in i + 1..tris.len() {
            let (a, b) = (&tris[i], &tris[j]);
            if b.lo[0] > a.hi[0] {
                break;
            }
            if a.face == b.face
                || (1..3).any(|k| a.lo[k] > b.hi[k] || b.lo[k] > a.hi[k])
                || a.v.iter().any(|x| b.v.contains(x))
            {
                continue;
            }
            if tri_tri(&a.p, &b.p) {
                let (x, y) = (a.face.min(b.face), a.face.max(b.face));
                pairs.push((x, y));
            }
        }
    }
    pairs.sort();
    pairs.dedup();
    for (x, y) in pairs {
        let (fx, fy) = (faces[x], faces[y]);
        let at = corners(fx).chain(corners(fy)).collect();
        if shell[x] == shell[y] {
            out.push(Finding::new(
                "self_intersection",
                format!("Faces {} and {} cut through each other.", fx.0, fy.0),
                vec![fname(fx), fname(fy)],
                at,
            ));
        } else {
            out.push(Finding::new(
                "poking_through",
                format!("Face {} of one part pokes through face {} of another.", fx.0, fy.0),
                vec![fname(fx), fname(fy)],
                at,
            ));
        }
    }

    // Budgets.
    for (what, have, max) in [
        ("faces", mesh.face_count(), budget.max_faces),
        ("vertices", mesh.vertex_count(), budget.max_vertices),
        ("triangles", tris.len(), budget.max_triangles),
    ] {
        if let Some(max) = max
            && have > max
        {
            out.push(Finding::new(
                "over_budget",
                format!("{have} {what}, over the budget of {max}."),
                vec![what.to_string()],
                Vec::new(),
            ));
        }
    }
    out
}

/// Whether a closed set of triangles holds the point inside: a ray from it
/// leaves through an odd number of them. The direction leans off every axis
/// so it does not run along the edges models have.
fn holds(tris: &[[V3; 3]], from: V3) -> bool {
    let dir = [0.573_214_7, 0.318_925_1, 0.754_763_9];
    let through = tris.iter().filter(|t| {
        let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let h = cross(dir, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-300 {
            return false;
        }
        let s = sub(from, t[0]);
        let u = dot(s, h) / det;
        let q = cross(s, e1);
        let v = dot(dir, q) / det;
        u >= 0.0 && v >= 0.0 && u + v <= 1.0 && dot(e2, q) / det > 0.0
    });
    through.count() % 2 == 1
}

/// Whether segment `a`–`b` crosses triangle `t` (touching counts as not).
fn seg_tri(a: V3, b: V3, t: &[V3; 3]) -> bool {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let (da, db) = (dot(n, sub(a, t[0])), dot(n, sub(b, t[0])));
    let eps = 1e-12 * dot(n, n).sqrt().max(1e-30);
    if (da > eps && db > eps) || (da < -eps && db < -eps) || (da.abs() <= eps && db.abs() <= eps) {
        return false;
    }
    let s = da / (da - db);
    let p = [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s];
    (0..3).all(|i| {
        let e = sub(t[(i + 1) % 3], t[i]);
        dot(n, cross(e, sub(p, t[i]))) > eps
    })
}

/// Whether two triangles cut through each other (not coplanar).
fn tri_tri(a: &[V3; 3], b: &[V3; 3]) -> bool {
    (0..3).any(|i| seg_tri(a[i], a[(i + 1) % 3], b) || seg_tri(b[i], b[(i + 1) % 3], a))
}
