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
