//! A box tree over triangles: nearest place, first hit, and whether a ray
//! hits anything (for the baked sky light).

use crate::math::*;

#[derive(Clone, Copy)]
struct Node {
    lo: [f32; 3],
    /// A leaf: its first triangle. A branch: its second child.
    next: u32,
    hi: [f32; 3],
    /// Triangles in a leaf; 0 for a branch.
    count: u32,
}

#[derive(Default)]
pub(crate) struct Tree {
    nodes: Vec<Node>,
    /// The triangles' numbers in tree order.
    pub order: Vec<u32>,
    tri: Vec<[V; 3]>,
}

pub(crate) struct Hit {
    pub t: f64,
    /// The triangle's number in the list the tree was made from.
    pub tri: u32,
    /// The weights of its corners.
    pub w: [f64; 3],
}

impl Tree {
    pub fn new(tris: Vec<[V; 3]>) -> Tree {
        let boxes: Vec<([f32; 3], [f32; 3])> = tris
            .iter()
            .map(|t| {
                let mut lo = [f32::MAX; 3];
                let mut hi = [f32::MIN; 3];
                for p in t {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p.axis(k) as f32 - 1e-6);
                        hi[k] = hi[k].max(p.axis(k) as f32 + 1e-6);
                    }
                }
                (lo, hi)
            })
            .collect();
        let mut order: Vec<u32> = (0..tris.len() as u32).collect();
        let mut nodes = Vec::with_capacity(tris.len());
        if !tris.is_empty() {
            let n = order.len();
            split(&boxes, &mut order, 0, n, &mut nodes);
        }
        let tri = order.iter().map(|i| tris[*i as usize]).collect();
        Tree { nodes, order, tri }
    }

    /// The nearest place on any triangle.
    pub fn nearest(&self, p: V) -> Option<Hit> {
        let q = p.f32();
        let away = |n: &Node| -> f64 {
            let mut d = 0.0f32;
            for k in 0..3 {
                let e = (n.lo[k] - q[k]).max(q[k] - n.hi[k]).max(0.0);
                d += e * e;
            }
            f64::from(d)
        };
        let mut best: Option<Hit> = None;
        let mut close = f64::MAX;
        let mut stack = vec![(0u32, 0.0f64)];
        if self.nodes.is_empty() {
            return None;
        }
        while let Some((i, d)) = stack.pop() {
            if d >= close {
                continue;
            }
            let n = &self.nodes[i as usize];
            if n.count > 0 {
                for k in n.next..n.next + n.count {
                    let t = &self.tri[k as usize];
                    let w = nearest_on(p, t);
                    let c = t[0] * w[0] + t[1] * w[1] + t[2] * w[2];
                    let d = (c - p).dot(c - p);
                    if d < close {
                        close = d;
                        best = Some(Hit { t: d.sqrt(), tri: self.order[k as usize], w });
                    }
                }
                continue;
            }
            let (a, b) = (i + 1, n.next);
            let (da, db) = (away(&self.nodes[a as usize]), away(&self.nodes[b as usize]));
            if da < db {
                stack.push((b, db));
                stack.push((a, da));
            } else {
                stack.push((a, da));
                stack.push((b, db));
            }
        }
        best
    }

    /// The first triangle a ray meets, from either side.
    pub fn ray(&self, o: V, d: V, far: f64) -> Option<Hit> {
        self.ray_by(o, d, far, &|_, _| true)
    }

    /// The same, where a triangle may have holes: asked by its number in the
    /// list the tree was made from, and the shares of its corners.
    pub fn ray_by(
        &self,
        o: V,
        d: V,
        far: f64,
        there: &dyn Fn(u32, [f64; 3]) -> bool,
    ) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        let mut limit = far;
        self.walk(
            o,
            d,
            &mut |k, far| {
                if let Some((t, w)) = meets(o, d, &self.tri[k as usize])
                    && t < limit
                    && there(self.order[k as usize], w)
                {
                    limit = t;
                    best = Some(Hit { t, tri: self.order[k as usize], w });
                    *far = t;
                }
                false
            },
            far,
        );
        best
    }

    /// Whether the first thing along a ray is seen from its back: then the
    /// ray starts inside of something.
    pub fn behind(&self, o: V, d: V, far: f64) -> bool {
        let mut limit = far;
        let mut back = false;
        self.walk(
            o,
            d,
            &mut |k, far| {
                let t = &self.tri[k as usize];
                if let Some((at, _)) = meets(o, d, t)
                    && at < limit
                {
                    limit = at;
                    back = (t[1] - t[0]).cross(t[2] - t[0]).dot(d) > 0.0;
                    *far = at;
                }
                false
            },
            far,
        );
        back
    }

    /// Whether anything is within `far` along a ray.
    pub fn blocked(&self, o: V, d: V, far: f64) -> bool {
        self.blocked_by(o, d, far, &|_, _| true)
    }

    /// The same, where only some triangles hold light back (asked by their
    /// numbers in the list the tree was made from).
    pub fn blocked_by(&self, o: V, d: V, far: f64, solid: &dyn Fn(u32, [f64; 3]) -> bool) -> bool {
        self.walk(
            o,
            d,
            &mut |k, _| {
                meets(o, d, &self.tri[k as usize])
                    .is_some_and(|(t, w)| t < far && solid(self.order[k as usize], w))
            },
            far,
        )
    }

    fn walk(&self, o: V, d: V, leaf: &mut dyn FnMut(u32, &mut f64) -> bool, far: f64) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let inv = [d.x, d.y, d.z].map(|c| 1.0 / if c.abs() < 1e-12 { 1e-12 } else { c } as f32);
        let from = o.f32();
        let mut far = far;
        let mut stack = [0u32; 64];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let i = stack[top];
            let n = &self.nodes[i as usize];
            let (mut t0, mut t1) = (0.0f32, far as f32);
            for k in 0..3 {
                let a = (n.lo[k] - from[k]) * inv[k];
                let b = (n.hi[k] - from[k]) * inv[k];
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
            if t0 > t1 {
                continue;
            }
            if n.count > 0 {
                for k in n.next..n.next + n.count {
                    if leaf(k, &mut far) {
                        return true;
                    }
                }
            } else if top + 2 <= stack.len() {
                stack[top] = n.next;
                stack[top + 1] = i + 1;
                top += 2;
            }
        }
        false
    }
}

fn split(
    boxes: &[([f32; 3], [f32; 3])],
    order: &mut [u32],
    from: usize,
    to: usize,
    nodes: &mut Vec<Node>,
) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    let (mut clo, mut chi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for i in &order[from..to] {
        let b = &boxes[*i as usize];
        for k in 0..3 {
            lo[k] = lo[k].min(b.0[k]);
            hi[k] = hi[k].max(b.1[k]);
            let c = b.0[k] + b.1[k];
            clo[k] = clo[k].min(c);
            chi[k] = chi[k].max(c);
        }
    }
    let me = nodes.len();
    nodes.push(Node { lo, next: from as u32, hi, count: (to - from) as u32 });
    if to - from <= 4 {
        return;
    }
    let k = (0..3).max_by(|a, b| (chi[*a] - clo[*a]).total_cmp(&(chi[*b] - clo[*b]))).unwrap_or(0);
    let mid = from + (to - from) / 2;
    let centre = |i: &u32| boxes[*i as usize].0[k] + boxes[*i as usize].1[k];
    order[from..to].select_nth_unstable_by(mid - from, |a, b| centre(a).total_cmp(&centre(b)));
    split(boxes, order, from, mid, nodes);
    nodes[me].next = nodes.len() as u32;
    nodes[me].count = 0;
    split(boxes, order, mid, to, nodes);
}

fn meets(o: V, d: V, t: &[V; 3]) -> Option<(f64, [f64; 3])> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let w = d.dot(q) * inv;
    if w < -1e-9 || u + w > 1.0 + 1e-9 {
        return None;
    }
    let far = e2.dot(q) * inv;
    (far > 1e-7).then_some((far, [1.0 - u - w, u, w]))
}

/// The weights of the corners at the place on a triangle nearest to `p`
/// (Ericson, Real-Time Collision Detection, 5.1.5).
fn nearest_on(p: V, t: &[V; 3]) -> [f64; 3] {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let w = d1 / (d1 - d3);
        return [1.0 - w, w, 0.0];
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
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
    let s = 1.0 / (va + vb + vc);
    let (y, z) = (vb * s, vc * s);
    [1.0 - y - z, y, z]
}
