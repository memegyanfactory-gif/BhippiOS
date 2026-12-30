//! Finds faces that are folded: they look another way than the shape they
//! lie on. Every point of a finished part knows which way its surface faces;
//! in a good net the faces between the points agree with that.

use std::collections::BTreeMap;

use crate::master::Master;
use crate::math::*;
use crate::mesh::Geo;

/// A place where faces are folded, or stand out of the shape.
#[derive(Clone, Debug)]
pub struct Fold {
    pub at: [f64; 3],
    /// How large the wrong faces are together.
    pub mm2: f64,
    pub many: usize,
    /// What they are made of.
    pub of: &'static str,
    /// Points that stand out of the shape instead of faces that are folded.
    pub proud: bool,
    /// The largest of the wrong faces: its corners, each with the way it
    /// says it looks.
    pub worst: [[[f64; 3]; 2]; 3],
}

/// Places so far apart are told one by one.
const CELL: f64 = 0.06;

/// What lies in one such place, by its material and kind: the sum of the
/// places, the area and how many they are.
type Cells = BTreeMap<([i32; 3], &'static str, bool), Cell>;

#[derive(Clone, Copy, Default)]
struct Cell {
    sum: V,
    mm2: f64,
    many: usize,
    most: f64,
    worst: [[V; 2]; 3],
}

#[derive(Default)]
struct Heap(Cells);

impl Heap {
    fn put(&mut self, at: V, mm2: f64, of: &'static str, proud: bool, face: [[V; 2]; 3]) {
        let cell = [at.x, at.y, at.z].map(|c| (c / CELL).round() as i32);
        let e = self.0.entry((cell, of, proud)).or_default();
        if mm2 > e.most {
            (e.most, e.worst) = (mm2, face);
        }
        (e.sum, e.mm2, e.many) = (e.sum + at, e.mm2 + mm2, e.many + 1);
    }
    fn told(self) -> Vec<Fold> {
        let mut all: Vec<Fold> = (self.0.into_iter())
            .map(|((_, of, proud), c)| {
                let flat = |p: V| [p.x, p.y, p.z];
                let at = flat(c.sum * (1.0 / c.many as f64));
                let worst = c.worst.map(|q| q.map(flat));
                Fold { at, mm2: c.mm2, many: c.many, of, proud, worst }
            })
            .collect();
        all.sort_by(|a, b| b.mm2.total_cmp(&a.mm2));
        all
    }
}

/// The folded faces of a part whose points know which way they face.
pub(crate) fn of(g: &Geo) -> Vec<Fold> {
    let mut heap = Heap::default();
    if g.n.len() == g.p.len() {
        folded(g, &mut heap);
    }
    heap.told()
}

/// How much of a part is folded, in square millimetres.
pub(crate) fn area(g: &Geo) -> f64 {
    of(g).iter().map(|f| f.mm2).sum()
}

/// The same for a panel, and every point of it that stands out of the surface
/// it was laid on.
pub(crate) fn of_panel(g: &Geo, on: &Master, lift: f64) -> Vec<Fold> {
    let mut heap = Heap::default();
    folded(g, &mut heap);
    for p in &g.p {
        let (q, m) = on.snap(*p);
        let out = (*p - q).dot(m);
        // Far away the nearest place says nothing: a well behind an opening.
        if (*p - q).len() < 0.03 && out > lift.max(0.0) + 0.0022 {
            heap.put(*p, out * 1000.0, "", true, [[*p, m]; 3]);
        }
    }
    heap.told()
}

/// The places where a surface that things are laid on runs back past itself.
pub(crate) fn of_surface(turned: &[V]) -> Vec<Fold> {
    let mut heap = Heap::default();
    for p in turned {
        heap.put(*p, 1e4, "", false, [[*p, V::default()]; 3]);
    }
    heap.told()
}

fn folded(g: &Geo, heap: &mut Heap) {
    for (q, m) in g.q.iter().zip(&g.m) {
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            let [a, b, c] = t.map(|i| g.p[i as usize]);
            let [na, nb, nc] = t.map(|i| g.n[i as usize].unit());
            let face = (b - a).cross(c - a);
            let area = face.len() * 0.5;
            let long = (b - a).len().max((c - b).len()).max((a - c).len());
            // A rounded edge may turn within one face.
            let agree = na.dot(nb).min(nb.dot(nc)).min(nc.dot(na));
            if area > 3e-7 && long > 0.0015 && agree > 0.6 {
                let mean = (na + nb + nc).unit();
                if face.dot(mean) < 0.55 * 2.0 * area {
                    let face = [[a, na], [b, nb], [c, nc]];
                    heap.put((a + b + c) * (1.0 / 3.0), area * 1e6, m.name(), false, face);
                }
            }
        }
    }
}
