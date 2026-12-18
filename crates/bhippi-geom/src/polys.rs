//! A plain list of points and faces: the form modelling operations,
//! modifiers and curves build their results in before handing them to the
//! kernel ([`Polys::to_mesh`] checks every invariant). Also the small
//! vector maths they share.

use std::collections::HashMap;

use crate::carry::Trace;
use crate::mesh::{KernelError, Mesh, VertexId};

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn normalize(a: V3) -> V3 {
    let l = length(a);
    if l > 1e-300 { scale(a, 1.0 / l) } else { [0.0; 3] }
}
pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

/// Points and faces (each a list of point indices, counter-clockwise seen
/// from outside).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Polys {
    pub points: Vec<V3>,
    pub faces: Vec<Vec<u32>>,
}

impl Polys {
    pub fn new() -> Self {
        Self::default()
    }

    /// The mesh's live vertices and faces, numbered densely in id order.
    /// The second value maps a vertex id to its point index (`u32::MAX`
    /// for removed ids).
    pub fn from_mesh(mesh: &Mesh) -> (Self, Vec<u32>) {
        let mut map = vec![u32::MAX; mesh.vertex_slots()];
        let mut points = Vec::with_capacity(mesh.vertex_count());
        for v in mesh.vertices() {
            map[v.index()] = points.len() as u32;
            points.push(mesh.position(v).expect("live vertex").map(f64::from));
        }
        let faces =
            mesh.faces().map(|f| mesh.face_vertices(f).map(|v| map[v.index()]).collect()).collect();
        (Self { points, faces }, map)
    }

    /// The mesh, through the kernel, so every invariant is checked.
    /// Points no face uses are kept as loose vertices.
    pub fn to_mesh(&self) -> Result<Mesh, KernelError> {
        let pts: Vec<[f32; 3]> = self.points.iter().map(|p| p.map(|c| c as f32)).collect();
        Mesh::build(&pts, &self.faces)
    }

    pub fn add_point(&mut self, p: V3) -> u32 {
        self.points.push(p);
        (self.points.len() - 1) as u32
    }

    pub fn p(&self, i: u32) -> V3 {
        self.points[i as usize]
    }

    /// Drops points no face uses, keeping the order of the rest.
    pub fn drop_unused(&mut self) {
        let mut used = vec![false; self.points.len()];
        for f in &self.faces {
            for &i in f {
                used[i as usize] = true;
            }
        }
        let mut map = vec![u32::MAX; self.points.len()];
        let mut points = Vec::new();
        for (i, p) in self.points.iter().enumerate() {
            if used[i] {
                map[i] = points.len() as u32;
                points.push(*p);
            }
        }
        for f in &mut self.faces {
            for i in f.iter_mut() {
                *i = map[*i as usize];
            }
        }
        self.points = points;
    }

    /// Merges points closer than `distance` (the first of a cluster wins),
    /// drops corners repeated next to each other, and faces left with
    /// fewer than three corners. Returns how many points were merged away.
    pub fn weld(&mut self, distance: f64) -> usize {
        self.weld_traced(distance, None)
    }

    /// [`Polys::weld`], keeping the faces' trace in step.
    pub(crate) fn weld_traced(&mut self, distance: f64, tr: Option<&mut Trace>) -> usize {
        let cell = distance.max(1e-12) * 2.0;
        let key = |p: V3| {
            [
                (p[0] / cell).floor() as i64,
                (p[1] / cell).floor() as i64,
                (p[2] / cell).floor() as i64,
            ]
        };
        let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        let mut map = vec![0u32; self.points.len()];
        let mut merged = 0;
        for (i, &p) in self.points.iter().enumerate() {
            let k = key(p);
            let mut found = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(list) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                            for &j in list {
                                if length(sub(self.points[j as usize], p)) <= distance {
                                    found = Some(j);
                                    break 'search;
                                }
                            }
                        }
                    }
                }
            }
            match found {
                Some(j) => {
                    map[i] = j;
                    merged += 1;
                }
                None => {
                    map[i] = i as u32;
                    grid.entry(k).or_default().push(i as u32);
                }
            }
        }
        for f in &mut self.faces {
            for i in f.iter_mut() {
                *i = map[*i as usize];
            }
        }
        crate::ops::tidy_traced(self, tr);
        self.drop_unused();
        merged
    }

    /// Appends another set of points and faces.
    pub fn append(&mut self, other: &Polys) {
        let base = self.points.len() as u32;
        self.points.extend_from_slice(&other.points);
        self.faces.extend(other.faces.iter().map(|f| f.iter().map(|i| i + base).collect()));
    }

    /// Turns every face around.
    pub fn flip(&mut self) {
        for f in &mut self.faces {
            f.reverse();
        }
    }

    /// Moves every point.
    pub fn map_points(&mut self, f: impl Fn(V3) -> V3) {
        for p in &mut self.points {
            *p = f(*p);
        }
    }

    /// The face's normal times twice its area (Newell's method).
    pub fn face_normal(&self, f: &[u32]) -> V3 {
        let mut n = [0.0; 3];
        for (i, &a) in f.iter().enumerate() {
            let (p, q) = (self.p(a), self.p(f[(i + 1) % f.len()]));
            n[0] += (p[1] - q[1]) * (p[2] + q[2]);
            n[1] += (p[2] - q[2]) * (p[0] + q[0]);
            n[2] += (p[0] - q[0]) * (p[1] + q[1]);
        }
        n
    }

    pub fn centroid(&self, f: &[u32]) -> V3 {
        let mut c = [0.0; 3];
        for &i in f {
            c = add(c, self.p(i));
        }
        scale(c, 1.0 / f.len() as f64)
    }

    /// Enclosed volume (faces fanned into triangles).
    pub fn volume(&self) -> f64 {
        let mut six = 0.0;
        for f in &self.faces {
            for i in 1..f.len() - 1 {
                six += dot(self.p(f[0]), cross(self.p(f[i]), self.p(f[i + 1])));
            }
        }
        six / 6.0
    }

    /// Every directed edge `(a, b)` and the face it belongs to.
    pub fn directed_edges(&self) -> HashMap<(u32, u32), usize> {
        let mut out = HashMap::new();
        for (fi, f) in self.faces.iter().enumerate() {
            for (i, &a) in f.iter().enumerate() {
                out.insert((a, f[(i + 1) % f.len()]), fi);
            }
        }
        out
    }
}

/// The id of the `i`th live vertex, for tests and tools that think in
/// dense indices.
pub fn nth_vertex(mesh: &Mesh, i: usize) -> Option<VertexId> {
    mesh.vertices().nth(i)
}

// ----- filling outlines -----

/// Twice the outline's area vector, and per corner how far it turns left
/// (above 0: convex), in units that scale with the normal squared.
fn turns(points: &[V3], outline: &[u32]) -> (V3, Vec<f64>) {
    let n = outline.len();
    let p = |i: usize| points[outline[i % n] as usize];
    let o = p(0);
    let normal = (1..n - 1).fold([0.0; 3], |s, i| add(s, cross(sub(p(i), o), sub(p(i + 1), o))));
    let turn = (0..n)
        .map(|i| {
            let (a, b, c) = (p(i + n - 1), p(i), p(i + 1));
            dot(cross(sub(b, a), sub(c, b)), normal)
        })
        .collect();
    (normal, turn)
}

/// Fills a closed outline (point indices into `points`) with faces: one
/// face when it is convex, else triangles.
pub fn fill_polygon(points: &[V3], outline: &[u32]) -> Vec<Vec<u32>> {
    if outline.len() < 3 {
        return Vec::new();
    }
    let (normal, turn) = turns(points, outline);
    let eps = 1e-12 * dot(normal, normal);
    if turn.iter().all(|t| *t >= -eps) {
        return vec![outline.to_vec()];
    }
    triangles(points, outline).into_iter().map(Vec::from).collect()
}

/// The two triangles of a four-sided outline without a dent or a straight
/// corner (both halves face one way, and so do the halves of the other
/// cut). Most faces are these, so this allocates nothing.
pub(crate) fn quad(points: &[V3], outline: &[u32]) -> Option<[[u32; 3]; 2]> {
    let &[a, b, c, d] = outline else { return None };
    let half = |a: u32, b: u32, c: u32| {
        let [a, b, c] = [a, b, c].map(|i| points[i as usize]);
        cross(sub(b, a), sub(c, a))
    };
    let halves = [half(a, b, c), half(a, c, d), half(b, c, d), half(b, d, a)];
    let normal = add(halves[0], halves[1]);
    let eps = 1e-12 * dot(normal, normal);
    halves.iter().all(|n| dot(*n, normal) > eps).then_some([[a, b, c], [a, c, d]])
}

/// Cuts an outline into triangles: a fan when every corner turns left,
/// else ear clipping in its plane (so straight corners and dents give no
/// triangle without area and none outside the outline).
pub fn triangles(points: &[V3], outline: &[u32]) -> Vec<[u32; 3]> {
    let n = outline.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[outline[0], outline[1], outline[2]]];
    }
    if let Some(two) = quad(points, outline) {
        return two.to_vec();
    }
    let (normal, turn) = turns(points, outline);
    let eps = 1e-12 * dot(normal, normal);
    if turn.iter().all(|t| *t > eps) {
        return (1..n - 1).map(|i| [outline[0], outline[i], outline[i + 1]]).collect();
    }
    let p = |i: u32| points[i as usize];
    let mut left: Vec<u32> = outline.to_vec();
    let mut out = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let m = left.len();
        let corner = |k: usize| (left[(k + m - 1) % m], left[k], left[(k + 1) % m]);
        let turn = |k: usize| {
            let (a, b, c) = corner(k);
            dot(cross(sub(p(b), p(a)), sub(p(c), p(b))), normal)
        };
        let ear = (0..m).find(|&k| {
            if turn(k) <= eps {
                return false;
            }
            let (ia, ib, ic) = corner(k);
            let (a, b, c) = (p(ia), p(ib), p(ic));
            let side = |x: V3, y: V3, q: V3| dot(cross(sub(y, x), sub(q, x)), normal) >= -eps;
            !left.iter().any(|&j| {
                let q = p(j);
                j != ia
                    && j != ib
                    && j != ic
                    && q != a
                    && q != b
                    && q != c
                    && side(a, b, q)
                    && side(b, c, q)
                    && side(c, a, q)
            })
        });
        // An outline that crosses itself may have no ear: take the corner
        // that turns most, so the result is still all triangles.
        let k = ear.unwrap_or_else(|| {
            (0..m).max_by(|&x, &y| turn(x).total_cmp(&turn(y))).expect("corners")
        });
        let (a, b, c) = corner(k);
        out.push([a, b, c]);
        left.remove(k);
    }
    out.push([left[0], left[1], left[2]]);
    out
}
