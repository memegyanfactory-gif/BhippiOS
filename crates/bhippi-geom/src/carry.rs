//! Where the faces of a modifier stack's result came from (G4.26 follow-up):
//! each result face names the cage face it lies on and, for each of its
//! corners, weights over that face's corners. With it the cage's paint
//! (UVs and material per face) and its edge marks carry onto the result
//! for the modifiers that keep faces' identity (mirror, array, solidify,
//! subdivision, bevel, triangulate, displace, weld, shrinkwrap). Boolean,
//! decimate, wireframe and screw rebuild the faces: they have no trace.

use std::collections::HashMap;

use crate::edges::Mark;
use crate::mesh::{FaceId, Mesh};
use crate::modifier::{Layer, Modifier, ModifierError};
use crate::polys::{Polys, V3, add, dot, scale, sub};

/// A point of a face as weights over the face's corners (sparse).
pub type Weights = Vec<(u32, f32)>;

/// One face of a result: the face it lies on, and its corners there.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceTr {
    /// The face of the input (a dense index in a step; a cage face id in
    /// the stack's answer).
    pub origin: u32,
    pub corners: Vec<Weights>,
}

/// One [`FaceTr`] per result face, in face order.
pub type Trace = Vec<FaceTr>;

impl FaceTr {
    /// The same face turned round.
    pub(crate) fn reversed(&self) -> Self {
        Self { origin: self.origin, corners: self.corners.iter().rev().cloned().collect() }
    }

    /// The weights of corner `k` alone.
    fn corner(origin: u32, ks: impl Iterator<Item = u32>) -> Self {
        Self { origin, corners: ks.map(|k| vec![(k, 1.0)]).collect() }
    }
}

/// Every face of `p` lies on itself.
pub(crate) fn identity(p: &Polys) -> Trace {
    p.faces.iter().enumerate().map(|(i, f)| FaceTr::corner(i as u32, 0..f.len() as u32)).collect()
}

fn mix(into: &mut Weights, w: &Weights, by: f32) {
    for &(k, a) in w {
        match into.iter_mut().find(|e| e.0 == k) {
            Some(e) => e.1 += a * by,
            None => into.push((k, a * by)),
        }
    }
}

/// `next` traced onto what `prev` was traced onto.
pub(crate) fn compose(prev: &Trace, next: &Trace) -> Trace {
    next.iter()
        .map(|f| {
            let base = &prev[f.origin as usize];
            let corners = f
                .corners
                .iter()
                .map(|w| {
                    let mut out = Weights::new();
                    for &(k, a) in w {
                        mix(&mut out, &base.corners[k as usize], a);
                    }
                    out
                })
                .collect();
            FaceTr { origin: base.origin, corners }
        })
        .collect()
}

/// The faces of one Catmull–Clark level: face `fi` with `n` corners gives
/// `n` quads `[corner i, edge out, centre, edge in]`, in that order.
pub(crate) fn catmull_clark_step(p: &Polys) -> Trace {
    let mut out = Vec::new();
    for (fi, f) in p.faces.iter().enumerate() {
        let n = f.len() as u32;
        let centre: Weights = (0..n).map(|k| (k, 1.0 / n as f32)).collect();
        for i in 0..n {
            let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
            out.push(FaceTr {
                origin: fi as u32,
                corners: vec![
                    vec![(i, 1.0)],
                    vec![(i, 0.5), (next, 0.5)],
                    centre.clone(),
                    vec![(prev, 0.5), (i, 0.5)],
                ],
            });
        }
    }
    out
}

/// The faces of [`crate::modifier::triangulate`].
pub(crate) fn triangulate_step(p: &Polys) -> Trace {
    let mut out = Vec::new();
    for (fi, f) in p.faces.iter().enumerate() {
        for t in crate::polys::triangles(&p.points, f) {
            let at = |q: u32| f.iter().position(|&x| x == q).unwrap_or(0) as u32;
            out.push(FaceTr::corner(fi as u32, t.iter().map(|&q| at(q))));
        }
    }
    out
}

/// The closest point of triangle `abc` to `q`, as weights of a, b, c
/// (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(q: V3, a: V3, b: V3, c: V3) -> [f64; 3] {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(q, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = sub(q, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = sub(q, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    [1.0 - v - w, v, w]
}

/// Past this many face pairs the look for the nearest face takes too long.
const MAX_PAIRS: usize = 40_000_000;

/// For a result that moved its faces a little (bevel): each face lies on
/// the input face nearest its middle that faces the same way, and each
/// corner at the closest point of that face. `None` when too big.
pub(crate) fn nearest_faces(input: &Polys, output: &Polys) -> Option<Trace> {
    if input.faces.len().saturating_mul(output.faces.len()) > MAX_PAIRS {
        return None;
    }
    let tris: Vec<Vec<[u32; 3]>> =
        input.faces.iter().map(|f| crate::polys::triangles(&input.points, f)).collect();
    let normals: Vec<V3> = input.faces.iter().map(|f| input.face_normal(f)).collect();
    let corner_of = |fi: usize, q: u32| -> u32 {
        input.faces[fi].iter().position(|&x| x == q).unwrap_or(0) as u32
    };
    // Weights of the closest point of face `fi` to `q`, and its distance².
    let closest = |fi: usize, q: V3| -> (f64, Weights) {
        let mut best = (f64::MAX, Weights::new());
        for t in &tris[fi] {
            let [a, b, c] = t.map(|i| input.p(i));
            let w = closest_on_triangle(q, a, b, c);
            let at = add(add(scale(a, w[0]), scale(b, w[1])), scale(c, w[2]));
            let d = sub(at, q);
            let d2 = dot(d, d);
            if d2 < best.0 {
                let mut ws = Weights::new();
                for (&wk, &q) in w.iter().zip(t) {
                    if wk > 1e-9 {
                        mix(&mut ws, &vec![(corner_of(fi, q), 1.0)], wk as f32);
                    }
                }
                best = (d2, ws);
            }
        }
        best
    };
    let mut out = Vec::with_capacity(output.faces.len());
    for f in &output.faces {
        let mid = output.centroid(f);
        let n = output.face_normal(f);
        let mut best: Option<(f64, usize)> = None;
        for (fi, &facing) in normals.iter().enumerate() {
            if dot(facing, n) < 0.0 {
                continue;
            }
            let d = closest(fi, mid).0;
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, fi));
            }
        }
        let fi = match best {
            Some((_, fi)) => fi,
            None => return None,
        };
        let corners = f.iter().map(|&q| closest(fi, output.p(q)).1).collect();
        out.push(FaceTr { origin: fi as u32, corners });
    }
    Some(out)
}

/// The corner weights of a point: which corners it leans on.
fn support(w: &Weights) -> Vec<u32> {
    let mut s: Vec<u32> = w.iter().filter(|e| e.1 > 1e-5).map(|e| e.0).collect();
    s.sort_unstable();
    s.dedup();
    s
}

/// Marks of `prev`'s edges put on the edges of `next` that run along them
/// (`step` traces `next`'s faces, in order, onto `prev`'s, in order).
/// Creases go too unless `creases` is false (subdivision used them up).
pub(crate) fn carry_marks_traced(prev: &Mesh, next: &mut Mesh, step: &Trace, creases: bool) {
    if prev.marks.is_empty() {
        return;
    }
    let prev_faces: Vec<FaceId> = prev.faces().collect();
    let next_faces: Vec<FaceId> = next.faces().collect();
    let mut marks = std::mem::take(&mut next.marks);
    for (f, tr) in next_faces.iter().zip(step) {
        let Some(&from) = prev_faces.get(tr.origin as usize) else { continue };
        let ring: Vec<_> = prev.face_halfedges(from).collect();
        let n = ring.len() as u32;
        let halves: Vec<_> = next.face_halfedges(*f).collect();
        if halves.len() != tr.corners.len() {
            continue;
        }
        for (j, h) in halves.iter().enumerate() {
            let mut s = support(&tr.corners[j]);
            s.extend(support(&tr.corners[(j + 1) % halves.len()]));
            s.sort_unstable();
            s.dedup();
            let k = match s.as_slice() {
                [a, b] if b - a == 1 => *a,
                [0, b] if *b == n - 1 => n - 1,
                _ => continue,
            };
            let mut mark = prev.marks.get(ring[k as usize].edge());
            if !creases {
                mark.crease = 0.0;
            }
            if !mark.is_plain() {
                let had = marks.get(h.edge());
                marks.set(
                    h.edge(),
                    Mark {
                        sharp: had.sharp || mark.sharp,
                        seam: had.seam || mark.seam,
                        crease: had.crease.max(mark.crease),
                    },
                );
            }
        }
    }
    next.marks = marks;
}

/// The stack's result and, when every modifier that is on keeps faces'
/// identity, the trace of its faces onto the base's faces (origins are
/// face ids of `base`). Otherwise `Err` names the first one that does not.
/// The base's edge marks are carried onto the result either way (by
/// trace where there is one, by position after a modifier without).
pub fn evaluate_traced(
    base: &Mesh,
    layers: &[Layer],
    objects: &HashMap<String, Mesh>,
) -> Result<(Mesh, Result<Trace, &'static str>), ModifierError> {
    let mut m = base.clone();
    m.modifiers.clear();
    let mut trace: Result<Trace, &'static str> = Ok(identity(&Polys::from_mesh(base).0));
    for (i, layer) in layers.iter().enumerate().filter(|(_, l)| l.on) {
        let (mut next, step) = layer.modifier.run(&m, objects, true).map_err(|mut e| {
            e.index = Some(i);
            e
        })?;
        match &step {
            Some(s) => {
                let creases = !matches!(layer.modifier, Modifier::Subdivision { .. });
                carry_marks_traced(&m, &mut next, s, creases);
            }
            None => crate::edges::carry_marks(&m, &mut next),
        }
        trace = match (trace, step) {
            (Ok(t), Some(s)) => Ok(compose(&t, &s)),
            (Ok(_), None) => Err(layer.modifier.name()),
            (e, _) => e,
        };
        m = next;
    }
    let ids: Vec<FaceId> = base.faces().collect();
    let trace = trace
        .map(|t| t.into_iter().map(|f| FaceTr { origin: ids[f.origin as usize].0, ..f }).collect());
    Ok((m, trace))
}
