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
