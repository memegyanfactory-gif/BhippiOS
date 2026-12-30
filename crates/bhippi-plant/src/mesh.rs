//! Quads with what a plant's points carry: a place on a picture, and how the
//! wind moves them.

use bhippi_formats::glb_scene::SceneMesh;

use crate::math::*;

/// How the wind takes a point: "Wind" in `docs/plants/GUIDE.md`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sway {
    /// How far it goes with its bough, 0 at the trunk to 1.
    pub bough: f64,
    /// Which bough: a number from 0 to 1.
    pub limb: f64,
    /// How far it flutters with its leaf, 0 at the stalk to 1 at the tip.
    pub leaf: f64,
    /// The leaf's own number from 0 to 1: its beat, and when it falls.
    pub own: f64,
}

impl Sway {
    /// Two numbers that carry all four: whole parts and what is behind the
    /// point.
    pub fn packed(self) -> [f32; 2] {
        let part = |x: f64| x.clamp(0.0, 0.998);
        let leaf = (self.leaf.clamp(0.0, 1.0) * 8.0).round();
        let limb = (part(self.limb) * 64.0).floor();
        [(leaf + part(self.bough)) as f32, (limb + part(self.own)) as f32]
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub p: Vec<V>,
    pub n: Vec<V>,
    pub uv: Vec<[f64; 2]>,
    pub w: Vec<Sway>,
    pub q: Vec<[u32; 4]>,
}

impl Mesh {
    pub fn point(&mut self, p: V, n: V, uv: [f64; 2], w: Sway) -> u32 {
        self.p.push(p);
        self.n.push(n);
        self.uv.push(uv);
        self.w.push(w);
        self.p.len() as u32 - 1
    }

    /// Puts another one beside it.
    pub fn join(&mut self, o: Mesh) {
        let base = self.p.len() as u32;
        self.p.extend(o.p);
        self.n.extend(o.n);
        self.uv.extend(o.uv);
        self.w.extend(o.w);
        self.q.extend(o.q.into_iter().map(|q| q.map(|i| i + base)));
    }

    /// Lays a skin over rows of points that go round something. All rows have
    /// as many points; the first one is not said again at their end.
    pub fn loft(
        &mut self,
        all: &[Vec<V>],
        uv: impl Fn(usize, usize) -> [f64; 2],
        sway: impl Fn(usize) -> Sway,
    ) {
        let n = all[0].len();
        let (base, first) = (self.p.len(), self.q.len());
        for (k, row) in all.iter().enumerate() {
            for j in 0..=n {
                self.point(row[j % n], V::default(), uv(k, j), sway(k));
            }
        }
        let m = n + 1;
        for k in 0..all.len() - 1 {
            for j in 0..n {
                let i = base + k * m + j;
                self.q.push([i, i + 1, i + m + 1, i + m].map(|i| i as u32));
            }
        }
        // It looks outwards.
        let half = all.len() / 2;
        let mid = all[half].iter().fold(V::default(), |a, p| a + *p) * (1.0 / n as f64);
        let q = self.q[first + (half.min(all.len() - 2)) * n].map(|i| self.p[i as usize]);
        if (q[2] - q[0]).cross(q[3] - q[1]).dot(q[0] - mid) < 0.0 {
            self.q[first..].iter_mut().for_each(|q| q.reverse());
        }
        self.lit(base, first, None);
        for k in 0..all.len() {
            let (a, b) = (base + k * m, base + k * m + n);
            let s = (self.n[a] + self.n[b]).unit();
            (self.n[a], self.n[b]) = (s, s);
        }
    }

    /// Smooth normals for the points from `p` on, out of the quads from `q`
    /// on; those look along `out` if that is given.
    pub fn lit(&mut self, p: usize, q: usize, out: Option<V>) {
        for k in q..self.q.len() {
            let [a, b, c, d] = self.q[k].map(|i| self.p[i as usize]);
            let mut n = (c - a).cross(d - b);
            if out.is_some_and(|o| o.dot(n) < 0.0) {
                self.q[k].reverse();
                n = n * -1.0;
            }
            for i in self.q[k] {
                self.n[i as usize] += n;
            }
        }
        self.n[p..].iter_mut().for_each(|n| *n = n.unit());
    }

    /// Takes some of its quads out into a mesh of their own.
    pub fn split(&mut self, take: impl Fn(V) -> bool) -> Mesh {
        let mut out = Mesh::default();
        let mut new: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut stay = Vec::with_capacity(self.q.len());
        for q in std::mem::take(&mut self.q) {
            let mid = q.iter().fold(V::default(), |a, i| a + self.p[*i as usize] * 0.25);
            if !take(mid) {
                stay.push(q);
                continue;
            }
            let all = q.map(|i| {
                *new.entry(i).or_insert_with(|| {
                    let k = i as usize;
                    out.point(self.p[k], self.n[k], self.uv[k], self.w[k])
                })
            });
            out.q.push(all);
        }
        self.q = stay;
        self.tidy();
        out
    }

    /// Leaves out the points no quad uses.
    fn tidy(&mut self) {
        let mut new = vec![u32::MAX; self.p.len()];
        let mut to = Mesh::default();
        for q in &self.q {
            let all = q.map(|i| {
                let k = i as usize;
                if new[k] == u32::MAX {
                    new[k] = to.point(self.p[k], self.n[k], self.uv[k], self.w[k]);
                }
                new[k]
            });
            to.q.push(all);
        }
        *self = to;
    }

    pub fn scene(&self, name: &str, material: usize) -> SceneMesh {
        SceneMesh {
            name: name.into(),
            positions: self.p.iter().map(|p| p.f32()).collect(),
            normals: self.n.iter().map(|n| n.unit().f32()).collect(),
            uvs: self.uv.iter().map(|u| u.map(|x| x as f32)).collect(),
            uvs2: self.w.iter().map(|w| w.packed()).collect(),
            indices: self.q.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect(),
            material,
        }
    }
}
