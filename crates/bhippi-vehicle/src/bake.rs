//! Baked maps: how much sky reaches a place, how exposed its edges are and
//! how much mud the wheels throw there; and the colour picture of a livery.

use std::collections::HashMap;

use crate::font;
use crate::math::*;
use crate::mats::{Mat, hex};
use crate::mesh::Geo;
use crate::spec::{Layer, Side};
use crate::tree::Tree;

/// Triangles that stop light.
pub(crate) fn blockers(g: &Geo, at: V, out: &mut Vec<[V; 3]>) {
    for (q, m) in g.q.iter().zip(&g.m) {
        if matches!(m, Mat::Glass | Mat::Privacy | Mat::Lens | Mat::LensRed | Mat::LensAmber) {
            continue;
        }
        let [a, b, c, d] = q.map(|i| g.p[i as usize] + at);
        out.push([a, b, c]);
        if q[2] != q[3] {
            out.push([a, c, d]);
        }
    }
}

/// The share of the sky each point sees, 0 to 1.
pub(crate) fn sky(g: &Geo, at: V, tree: &Tree, rays: usize, far: f64) -> Vec<f32> {
    let n = g.p.len();
    let mut out = vec![1.0f32; n];
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get()).clamp(1, 8);
    let part = n.div_ceil(threads).max(1);
    // Evenly spread over the half ball, more of them near its top.
    let dirs: Vec<V> = (0..rays)
        .map(|i| {
            let u = (i as f64 + 0.5) / rays as f64;
            let a = i as f64 * 2.399_963_2;
            let r = u.sqrt();
            v(r * a.cos(), r * a.sin(), (1.0 - u).sqrt())
        })
        .collect();
    std::thread::scope(|s| {
        for (k, chunk) in out.chunks_mut(part).enumerate() {
            let dirs = &dirs;
            s.spawn(move || {
                for (j, o) in chunk.iter_mut().enumerate() {
                    let i = k * part + j;
                    let m = g.n[i];
                    let p = g.p[i] + at + m * 0.0015;
                    let u = if m.x.abs() < 0.9 { X.cross(m).unit() } else { Y.cross(m).unit() };
                    let w = m.cross(u);
                    // Each point's rays are turned a little further round.
                    let (s, c) = (noise(g.p[i] * 311.0, 0) * 6.283).sin_cos();
                    let mut open = 0.0;
                    for d in dirs {
                        let (x, y) = (d.x * c - d.y * s, d.x * s + d.y * c);
                        if !tree.blocked(p, u * x + w * y + m * d.z, far) {
                            open += 1.0;
                        }
                    }
                    *o = (open / dirs.len() as f64) as f32;
                }
            });
        }
    });
    out
}

/// How much each point stands out from its neighbours: 1 on a sharp edge.
pub(crate) fn edges(g: &Geo) -> Vec<f32> {
    // Points split at a crease count as one.
    let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 20_000.0).round() as i64);
    let mut spots: HashMap<[i64; 3], (f64, f64)> = HashMap::new();
    for q in &g.q {
        for k in 0..4 {
            let (a, b) = (q[k] as usize, q[(k + 1) % 4] as usize);
            for (i, j) in [(a, b), (b, a)] {
                let d = g.p[j] - g.p[i];
                let l = d.len();
                if l < 1e-9 {
                    continue;
                }
                let e = spots.entry(key(g.p[i])).or_insert((0.0, 0.0));
                // How far the surface falls away, for each way to a neighbour.
                e.0 += -g.n[i].dot(d) / l;
                e.1 += 1.0;
            }
        }
    }
    g.p.iter()
        .map(|p| {
            let (s, n) = spots.get(&key(*p)).copied().unwrap_or((0.0, 1.0));
            smooth(0.06, 0.38, s / n.max(1.0)) as f32
        })
        .collect()
}

/// How much mud the wheels throw at a place: [`(z, radius, x)`] for each.
pub(crate) fn mud_at(p: V, n: V, wheels: &[(f64, f64, f64)], ends: (f64, f64)) -> f64 {
    let mut most: f64 = 0.0;
    for (z, r, _) in wheels {
        let (dz, dy) = (p.z - z, p.y - r);
        let round = (dz * dz + dy * dy).sqrt();
        // All round the arch.
        most = most.max(0.9 * (1.0 - smooth(r * 1.02, r * 1.75, round)));
        // Thrown back along the side, falling.
        if dz < 0.0 {
            let far = smooth(0.0, 1.6, -dz);
            let top = mix(r * 1.9, r * 0.9, far);
            most = most.max((1.0 - far * 0.55) * (1.0 - smooth(top * 0.35, top, p.y)));
        }
        // And a little to the front.
        let far = smooth(0.0, 0.55, dz.max(0.0));
        if dz >= 0.0 {
            most = most.max(0.6 * (1.0 - far) * (1.0 - smooth(r * 0.4, r * 1.3, p.y)));
        }
    }
    // The sill and the underside.
    most = most.max(0.75 * (1.0 - smooth(0.18, 0.55, p.y)));
    // What is sucked onto the tail.
    if n.z < -0.4 {
        let low = 1.0 - smooth(0.4, 1.25, p.y);
        most = most.max(0.72 * low * smooth(0.4, 0.9, -n.z));
    }
    let _ = ends;
    // Flat tops catch less of it.
    most * (1.0 - 0.55 * smooth(0.5, 0.95, n.y))
}

pub(crate) struct Picture {
    pub size: usize,
    pub px: Vec<[f32; 4]>,
}

impl Picture {
    pub fn new(size: usize) -> Picture {
        // Alpha 0: nothing painted here yet.
        Picture { size, px: vec![[0.0; 4]; size * size] }
    }

    /// Paints a triangle; `f` gets the weights of its corners.
    pub fn triangle(&mut self, t: [[f64; 2]; 3], mut f: impl FnMut([f64; 3]) -> [f32; 3]) {
        let n = self.size as f64;
        let q = t.map(|a| [a[0] * n, a[1] * n]);
        let area =
            (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
        if area.abs() < 1e-12 {
            return;
        }
        let lo = [0, 1].map(|k| q.iter().map(|a| a[k]).fold(f64::MAX, f64::min) - 1.0);
        let hi = [0, 1].map(|k| q.iter().map(|a| a[k]).fold(f64::MIN, f64::max) + 1.0);
        let clip = |x: f64| x.clamp(0.0, n - 1.0) as usize;
        for y in clip(lo[1])..=clip(hi[1]) {
            for x in clip(lo[0])..=clip(hi[0]) {
                let c = [x as f64 + 0.5, y as f64 + 0.5];
                let side = |a: [f64; 2], b: [f64; 2]| {
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / area
                };
                let w = [side(q[1], q[2]), side(q[2], q[0]), side(q[0], q[1])];
                // Half a pixel over the edge, so that borders are filled.
                let slack = |a: [f64; 2], b: [f64; 2]| {
                    0.72 * ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() / area.abs()
                };
                let s = [slack(q[1], q[2]), slack(q[2], q[0]), slack(q[0], q[1])];
                if (0..3).any(|k| w[k] < -s[k]) {
                    continue;
                }
                let inside = w.iter().all(|k| *k >= 0.0);
                let p = &mut self.px[y * self.size + x];
                if inside || p[3] < 0.5 {
                    let sum: f64 = w.iter().map(|k| k.max(0.0)).sum();
                    let w = w.map(|k| k.max(0.0) / sum.max(1e-9));
                    let c = f(w);
                    *p = [c[0], c[1], c[2], if inside { 1.0 } else { 0.5 }];
                }
            }
        }
    }

    /// Spreads the borders outwards, so that smaller copies stay clean.
    pub fn spread(&mut self, steps: usize, empty: [f32; 3]) {
        let n = self.size as isize;
        for _ in 0..steps {
            let old = self.px.clone();
            for y in 0..n {
                for x in 0..n {
                    let i = (y * n + x) as usize;
                    if old[i][3] > 0.0 {
                        continue;
                    }
                    let (mut sum, mut k) = ([0.0f32; 3], 0.0f32);
                    for (dx, dy) in
                        [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)]
                    {
                        let (a, b) = (x + dx, y + dy);
                        if a < 0 || b < 0 || a >= n || b >= n {
                            continue;
                        }
                        let o = old[(b * n + a) as usize];
                        if o[3] > 0.0 {
                            for c in 0..3 {
                                sum[c] += o[c];
                            }
                            k += 1.0;
                        }
                    }
                    if k > 0.0 {
                        self.px[i] = [sum[0] / k, sum[1] / k, sum[2] / k, 0.25];
                    }
                }
            }
        }
        for p in &mut self.px {
            if p[3] == 0.0 {
                *p = [empty[0], empty[1], empty[2], 0.0];
            }
        }
    }

    /// As a PNG; `srgb` for colours.
    pub fn png(&self, srgb: bool) -> Result<Vec<u8>, String> {
        let bytes: Vec<u8> = self
            .px
            .iter()
            .flat_map(|p| {
                [p[0], p[1], p[2]].map(|c| {
                    let c = c.clamp(0.0, 1.0);
                    let c = if !srgb {
                        c
                    } else if c <= 0.003_130_8 {
                        c * 12.92
                    } else {
                        1.055 * c.powf(1.0 / 2.4) - 0.055
                    };
                    (c * 255.0 + 0.5) as u8
                })
            })
            .collect();
        png(&bytes, self.size as u32, self.size as u32)
    }
}

/// Three bytes a pixel as a PNG file.
pub(crate) fn png(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(rgb, w, h, image::ExtendedColorType::Rgb8)
    .map_err(|e| e.to_string())?;
    Ok(out)
}

/// A livery's layers made ready to be asked for a colour at a place.
pub(crate) struct Livery {
    layers: Vec<Ready>,
}

struct Ready {
    layer: Layer,
    color: [f32; 3],
    line: Line,
    text: (Vec<Vec<[f64; 2]>>, f64),
}

impl Livery {
    pub fn new(layers: &[Layer]) -> Result<Livery, String> {
        let layers = layers
            .iter()
            .map(|l| {
                let color = hex(&l.color)
                    .ok_or_else(|| format!("{} is not a colour like #aabbcc", l.color))?;
                let p: Vec<V> = l.p.iter().map(|a| v(a[0], a[1], 0.0)).collect();
                let line = if p.len() > 1 {
                    let corners = vec![l.lin; p.len()];
                    Line::new(spline(&p, &corners, false, 12))
                } else {
                    Line::default()
                };
                Ok(Ready { color, line, text: font::lines(&l.text, l.lean), layer: l.clone() })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Livery { layers })
    }

    pub fn color(&self, p: V, n: V, base: [f32; 3], on: Mat) -> [f32; 3] {
        let mut c = base;
        for r in &self.layers {
            let l = &r.layer;
            let wanted = if l.on.is_empty() { on == Mat::Paint } else { l.on == on.name() };
            if !wanted || (l.only != 0.0 && p.x * l.only < 0.0) {
                continue;
            }
            let (q, facing) = match l.v {
                Some(Side::S) => ([p.z, p.y], n.x.abs() > 0.35),
                Some(Side::T) => ([p.x, p.z], n.y > 0.35),
                Some(Side::F) => ([p.x, p.y], n.z > 0.35),
                Some(Side::R) => ([p.x, p.y], n.z < -0.35),
                None => ([p.z, p.y], true),
            };
            if !facing {
                continue;
            }
            if self.hit(r, p, q) {
                c = r.color;
            }
        }
        c
    }

    fn hit(&self, r: &Ready, p: V, q: [f64; 2]) -> bool {
        let l = &r.layer;
        if !l.text.is_empty() {
            // Read from the front of its side: letters run left to right.
            let along = match l.v {
                Some(Side::S) | None => {
                    if p.x > 0.0 {
                        -(q[0] - l.at[0])
                    } else {
                        q[0] - l.at[0]
                    }
                }
                Some(Side::T) => q[0] - l.at[0],
                Some(Side::F) => q[0] - l.at[0],
                Some(Side::R) => -(q[0] - l.at[0]),
            };
            let up = q[1] - l.at[1];
            let h = l.h.max(1e-6);
            let a = [along / h + r.text.1 / 2.0, up / h + 0.5];
            let w = if l.w > 0.0 { l.w } else { 0.2 };
            if a[0] < -w || a[0] > r.text.1 + 0.4 || !(-w..=1.0 + w).contains(&a[1]) {
                return false;
            }
            return font::away(&r.text.0, a) < w / 2.0;
        }
        if l.disc > 0.0 {
            return (q[0] - l.at[0]).powi(2) + (q[1] - l.at[1]).powi(2) < l.disc * l.disc;
        }
        if l.area.len() > 2 {
            let q = if matches!(l.v, Some(Side::S) | None) { q } else { [q[0].abs(), q[1]] };
            let mut inside = false;
            for i in 0..l.area.len() {
                let (a, b) = (l.area[i], l.area[(i + 1) % l.area.len()]);
                if (a[1] > q[1]) != (b[1] > q[1])
                    && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0]
                {
                    inside = !inside;
                }
            }
            if inside && l.check > 0.0 {
                let cell = (q[0] / l.check).floor() as i64 + (q[1] / l.check).floor() as i64;
                return cell.rem_euclid(2) == 0;
            }
            return inside;
        }
        if r.line.p.len() > 1 {
            let q = if matches!(l.v, Some(Side::S) | None) { q } else { [q[0].abs(), q[1]] };
            return r.line.nearest(v(q[0], q[1], 0.0)).1 < l.w / 2.0;
        }
        // Neither: the whole side.
        true
    }
}
