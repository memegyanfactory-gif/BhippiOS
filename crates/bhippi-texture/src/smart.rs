//! Smart masks and smart materials (engine plan §10.3, task G3.11).
//!
//! A smart mask is not pixels: it is a rule over the bakes, evaluated each
//! time the stack is, so it follows the mesh and its bake when either
//! changes. A smart material is a list of layers whose masks are smart
//! masks; dropping it on any baked mesh gives wear where that mesh has
//! edges, dirt where it has cavities, and so on.
//!
//! | Mask | Reads | Rule (before noise) |
//! |---|---|---|
//! | EdgeWear | curvature | `smoothstep(1 − amount − softness, 1 − amount + softness, 2·(curvature − 0.5)·sharpness)` |
//! | Dirt | ao, curvature | `smoothstep(1 − amount − softness, 1 − amount + softness, cavity)`, cavity = `max(1 − ao, 2·(0.5 − curvature))` |
//! | Dust | world_normal | `smoothstep(1 − amount − softness, 1 − amount + softness, n·up)` |
//! | Slope | world_normal | 1 where the angle between n and up is in `[min_deg, max_deg]`, soft over `softness` (degrees·0.01) |
//! | Position | position | 0 at height `from`, 1 at height `to` (fractions of the mesh's height, either way up) |
//! | Grunge | position | `smoothstep(1 − amount − softness, 1 − amount + softness, n)`, n = four octaves of `scale`-cell noise |
//! | Thickness | thickness | thin: `1 − smoothstep(level − softness, level + softness, thickness)`; else the opposite |
//!
//! Noise (optional) adds `(noise − 0.5)·strength` before the smoothstep,
//! from value noise over the baked position, so it runs on across UV seams.
//! `scale` counts cells along the mesh's longest side.

use crate::bake::BakeSet;
use crate::image::Image;
use crate::layers::{BlendMode, Channel, Layer, LayerStack, Mask};
use crate::math::{smoothstep, value_noise};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Noise {
    /// Cells along the mesh's longest side.
    pub scale: f32,
    pub strength: f32,
    pub seed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SmartKind {
    EdgeWear { amount: f32, sharpness: f32 },
    Dirt { amount: f32 },
    Dust { amount: f32, up: [f32; 3] },
    Slope { min_deg: f32, max_deg: f32, up: [f32; 3] },
    Thickness { level: f32, thin: bool },
    Position { from: f32, to: f32 },
    Grunge { amount: f32, scale: f32, seed: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmartMask {
    pub kind: SmartKind,
    pub softness: f32,
    pub noise: Option<Noise>,
}

/// Y is up in the engine (§4 scene units).
pub const UP: [f32; 3] = [0.0, 1.0, 0.0];

impl SmartMask {
    pub fn new(kind: SmartKind) -> Self {
        Self { kind, softness: 0.1, noise: None }
    }
    pub fn edge_wear(amount: f32) -> Self {
        Self::new(SmartKind::EdgeWear { amount, sharpness: 1.0 })
    }
    pub fn dirt(amount: f32) -> Self {
        Self::new(SmartKind::Dirt { amount })
    }
    pub fn dust(amount: f32) -> Self {
        Self::new(SmartKind::Dust { amount, up: UP })
    }
    pub fn slope(min_deg: f32, max_deg: f32) -> Self {
        Self::new(SmartKind::Slope { min_deg, max_deg, up: UP })
    }
    pub fn thin(level: f32) -> Self {
        Self::new(SmartKind::Thickness { level, thin: true })
    }
    pub fn with_noise(mut self, scale: f32, strength: f32, seed: u32) -> Self {
        self.noise = Some(Noise { scale, strength, seed });
        self
    }

    /// The mask (one channel) from the bakes.
    pub fn evaluate(&self, b: &BakeSet) -> Image {
        let res = b.resolution();
        let mut out = Image::new(res, res, 1);
        let s = self.softness.max(1e-4);
        for y in 0..res {
            for x in 0..res {
                let at = |cells: f32| {
                    let (p, size) = (b.position.get(x, y), b.size);
                    let longest = size[0].max(size[1]).max(size[2]).max(1e-9);
                    [0, 1, 2].map(|k| p[k] * size[k] / longest * cells)
                };
                let noise = self
                    .noise
                    .map_or(0.0, |n| (value_noise(at(n.scale), n.seed) - 0.5) * n.strength);
                let wn = || {
                    let v = b.world_normal.get(x, y);
                    [v[0] * 2.0 - 1.0, v[1] * 2.0 - 1.0, v[2] * 2.0 - 1.0]
                };
                let up_dot = |up: [f32; 3]| {
                    let n = crate::math::normalize(wn());
                    crate::math::dot(n, crate::math::normalize(up))
                };
                let v = match self.kind {
                    SmartKind::EdgeWear { amount, sharpness } => {
                        let c = 2.0 * (b.curvature.get(x, y)[0] - 0.5) * sharpness + noise;
                        smoothstep(1.0 - amount - s, 1.0 - amount + s, c)
                    }
                    SmartKind::Dirt { amount } => {
                        let cavity = (1.0 - b.ao.get(x, y)[0])
                            .max(2.0 * (0.5 - b.curvature.get(x, y)[0]))
                            + noise;
                        smoothstep(1.0 - amount - s, 1.0 - amount + s, cavity)
                    }
                    SmartKind::Dust { amount, up } => {
                        smoothstep(1.0 - amount - s, 1.0 - amount + s, up_dot(up) + noise)
                    }
                    SmartKind::Slope { min_deg, max_deg, up } => {
                        let angle = up_dot(up).clamp(-1.0, 1.0).acos().to_degrees() + noise * 90.0;
                        let soft = s * 100.0;
                        smoothstep(min_deg - soft, min_deg, angle)
                            * (1.0 - smoothstep(max_deg, max_deg + soft, angle))
                    }
                    SmartKind::Thickness { level, thin } => {
                        let t = smoothstep(level - s, level + s, b.thickness.get(x, y)[0] + noise);
                        if thin { 1.0 - t } else { t }
                    }
                    SmartKind::Position { from, to } => {
                        let h = b.position.get(x, y)[1] + noise;
                        let t = (h - from) / if from == to { 1e-6 } else { to - from };
                        smoothstep(0.0, 1.0, t)
                    }
                    SmartKind::Grunge { amount, scale, seed } => {
                        let (mut n, mut total, mut part) = (0.0, 0.0, 1.0);
                        for k in 0..4u32 {
                            n += part * value_noise(at(scale * 2f32.powi(k as i32)), seed + k);
                            total += part;
                            part *= 0.55;
                        }
                        smoothstep(1.0 - amount - s, 1.0 - amount + s, n / total + noise)
                    }
                };
                out.set(x, y, &[v.clamp(0.0, 1.0)]);
            }
        }
        out
    }
}

/// A named list of layers to drop on a stack.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartMaterial {
    pub name: &'static str,
    pub layers: Vec<Layer>,
}

impl SmartMaterial {
    /// Adds its layers on top of `stack`.
    pub fn apply_to(&self, stack: &mut LayerStack) {
        stack.layers.extend(self.layers.iter().cloned());
    }
    /// A stack holding only this material.
    pub fn stack(&self) -> LayerStack {
        LayerStack { layers: self.layers.clone() }
    }
}

use Channel::{BaseColor as C, Metallic as M, Roughness as R};

fn worn_paint(name: &'static str, paint: [f32; 3], metal: [f32; 3]) -> SmartMaterial {
    SmartMaterial {
        name,
        layers: vec![
            Layer::fill("bare_metal", &[(C, &metal), (R, &[0.35]), (M, &[1.0])]),
            Layer::fill("paint", &[(C, &paint), (R, &[0.55]), (M, &[0.0])]).with_mask(Mask {
                invert: true,
                ..Mask::smart(SmartMask::edge_wear(0.3).with_noise(14.0, 1.1, 7))
            }),
            Layer::fill("dirt", &[(C, &[0.18, 0.15, 0.12]), (R, &[0.9])])
                .with_mask(Mask::smart(SmartMask::dirt(0.4).with_noise(16.0, 0.3, 11)))
                .with_opacity(0.8),
        ],
    }
}

/// The starter smart materials (G3.11).
pub fn starter_set() -> Vec<SmartMaterial> {
    vec![
        worn_paint("painted_metal_worn", [0.12, 0.32, 0.55], [0.62, 0.62, 0.64]),
        SmartMaterial {
            name: "rusty_iron",
            layers: vec![
                Layer::fill("iron", &[(C, &[0.45, 0.44, 0.43]), (R, &[0.4]), (M, &[1.0])]),
                Layer::fill("rust", &[(C, &[0.42, 0.17, 0.07]), (R, &[0.85]), (M, &[0.0])])
                    .with_mask(Mask::smart(SmartMask::dirt(0.7).with_noise(12.0, 0.8, 3))),
                Layer::fill("rust_streaks", &[(C, &[0.55, 0.25, 0.1])])
                    .with_blend(C, BlendMode::Multiply)
                    .with_mask(Mask::smart(SmartMask::slope(60.0, 120.0).with_noise(32.0, 0.3, 5)))
                    .with_opacity(0.5),
            ],
        },
        SmartMaterial {
            name: "worn_plastic",
            layers: vec![
                Layer::fill("plastic", &[(C, &[0.75, 0.2, 0.15]), (R, &[0.4]), (M, &[0.0])]),
                Layer::fill("scuffs", &[(C, &[0.9, 0.85, 0.8]), (R, &[0.7])])
                    .with_blend(C, BlendMode::Screen)
                    .with_mask(Mask::smart(SmartMask::edge_wear(0.25).with_noise(18.0, 1.1, 9)))
                    .with_opacity(0.45),
            ],
        },
        SmartMaterial {
            name: "dusty_stone",
            layers: vec![
                Layer::fill("stone", &[(C, &[0.42, 0.4, 0.37]), (R, &[0.85]), (M, &[0.0])]),
                Layer::fill("cavity_dark", &[(C, &[0.3, 0.28, 0.26])])
                    .with_blend(C, BlendMode::Multiply)
                    .with_mask(Mask::smart(SmartMask::dirt(0.5))),
                Layer::fill("dust", &[(C, &[0.78, 0.74, 0.66]), (R, &[0.95])])
                    .with_mask(Mask::smart(SmartMask::dust(0.4).with_noise(20.0, 0.4, 13))),
            ],
        },
        SmartMaterial {
            name: "polished_gold",
            layers: vec![
                Layer::fill("gold", &[(C, &[1.0, 0.89, 0.61]), (R, &[0.18]), (M, &[1.0])]),
                Layer::fill("tarnish", &[(C, &[0.5, 0.38, 0.2]), (R, &[0.5])])
                    .with_mask(Mask::smart(SmartMask::dirt(0.3)))
                    .with_opacity(0.6),
                Layer::fill("rubbed_edges", &[(R, &[0.08])])
                    .with_mask(Mask::smart(SmartMask::edge_wear(0.3))),
            ],
        },
        SmartMaterial {
            name: "rubber",
            layers: vec![
                Layer::fill("rubber", &[(C, &[0.05, 0.05, 0.05]), (R, &[0.9]), (M, &[0.0])]),
                Layer::fill("worn_grey", &[(C, &[0.22, 0.22, 0.22]), (R, &[0.75])])
                    .with_mask(Mask::smart(SmartMask::edge_wear(0.3).with_noise(16.0, 0.9, 17))),
            ],
        },
    ]
}
