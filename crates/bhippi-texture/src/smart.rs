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
    Flow { amount: f32, scale: f32, seed: u32 },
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
                    SmartKind::Flow { amount, scale, seed } => {
                        let u = (x as f32 + 0.5) / res as f32;
                        let v = (y as f32 + 0.5) / res as f32;
                        let [value, _, _] = periodic_flow([u, v], scale, seed as f32 * 2.3999631);
                        smoothstep(1. - amount - s, 1. - amount + s, 0.5 + 0.5 * value)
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

// Rust adaptation of https://github.com/stegu/psrdnoise/blob/main/src/psrdnoise2.glsl
// Copyright (c) 2021 Stefan Gustavson and Ian McEwan.
//
// Permission is hereby granted, free of charge, to any person obtaining a
// copy of this software and associated documentation files (the "Software"),
// to deal in the Software without restriction, including without limitation
// the rights to use, copy, modify, merge, publish, distribute, sublicense,
// and/or sell copies of the Software, and to permit persons to whom the
// Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included
// in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
// THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
// FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
// DEALINGS IN THE SOFTWARE.
/// Tiling simplex value and analytic derivatives in UV coordinates.
/// An even period closes the staggered lattice on both axes.
pub fn periodic_flow([u, v]: [f32; 2], cells: f32, phase: f32) -> [f32; 3] {
    let period = 2. * (cells * 0.5).round().clamp(1., 1024.);
    let (x, y) = (u * period, v * period);
    let skew = x + 0.5 * y;
    let (i, j) = (skew.floor(), y.floor());
    let mid = if skew - i >= y - j { (1., 0.) } else { (0., 1.) };
    let mut out = [0.; 3];
    for (a, b) in [(0., 0.), mid, (1., 1.)] {
        let py = j + b;
        let px = i + a - 0.5 * py;
        let (dx, dy) = (x - px, y - py);
        let w = (0.8 - dx * dx - dy * dy).max(0.);
        let row = py.rem_euclid(period);
        let h = (px.rem_euclid(period) + 0.5 * row).round().rem_euclid(289.);
        let h = ((51. * h + 2.) * h + row).rem_euclid(289.);
        let h = ((34. * h + 10.) * h).rem_euclid(289.);
        let (gy, gx) = (h * 0.07482 + phase).sin_cos();
        let g = gx * dx + gy * dy;
        let k = 10.9 * w * w * w;
        out[0] += k * w * g;
        out[1] += period * k * (w * gx - 8. * g * dx);
        out[2] += period * k * (w * gy - 8. * g * dy);
    }
    out
}

#[test]
fn flow_wraps_and_has_analytic_slopes() {
    for i in 0..64 {
        let x = i as f32 / 64.;
        let f = |u, v| periodic_flow([u, v], 8., 0.7);
        assert_eq!(f(x, 0.), f(x, 1.));
        assert_eq!(f(0., x), f(1., x));
        let h = 0.0001;
        let [_, du, dv] = f(x, 0.31);
        assert!((du - (f(x + h, 0.31)[0] - f(x - h, 0.31)[0]) / (2. * h)).abs() < 0.04);
        assert!((dv - (f(x, 0.31 + h)[0] - f(x, 0.31 - h)[0]) / (2. * h)).abs() < 0.04);
    }
}
