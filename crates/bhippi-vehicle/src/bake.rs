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
pub(crate) fn blockers(g: &Geo, at: V, solid: u32, out: &mut Vec<[V; 3]>) {
    for (q, m) in g.q.iter().zip(&g.m) {
        if matches!(
            m,
            Mat::Glass
                | Mat::Canopy
                | Mat::Privacy
                | Mat::Lens
                | Mat::LensRed
                | Mat::LensAmber
        ) {
            continue;
        }
        if g.isl[q[0] as usize] >= solid {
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
    pub fn triangle(&mut self, t: [[f64; 2]; 3], f: impl FnMut([f64; 3]) -> [f32; 3]) {
        fill(&mut self.px, self.size, 0, t, false, f);
    }

    /// Paints many triangles, a band of rows for each thread; `f` gets the
    /// triangle's number and the weights of its corners.
    pub fn triangles(
        &mut self,
        all: &[[[f64; 2]; 3]],
        f: &(impl Fn(usize, [f64; 3]) -> [f32; 3] + Sync),
    ) {
        let size = self.size;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
        let rows = size.div_ceil(threads * 4).max(16);
        let bands: Vec<_> = self.px.chunks_mut(size * rows).enumerate().collect();
        let bands = std::sync::Mutex::new(bands);
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let Some((k, band)) = bands.lock().ok().and_then(|mut b| b.pop()) else {
                            return;
                        };
                        let (y0, y1) = (k * rows, k * rows + band.len() / size);
                        for (i, t) in all.iter().enumerate() {
                            let high = t.iter().map(|a| a[1]).fold(f64::MIN, f64::max);
                            let low = t.iter().map(|a| a[1]).fold(f64::MAX, f64::min);
                            if (high * size as f64) + 1.5 > y0 as f64
                                && (low * size as f64) - 1.5 < y1 as f64
                            {
                                fill(band, size, y0, *t, true, |w| f(i, w));
                            }
                        }
                    }
                });
            }
        });
    }

    /// Spreads the borders outwards, so that smaller copies stay clean.
    pub fn spread(&mut self, steps: usize, empty: [f32; 3]) {
        let n = self.size as isize;
        const ROUND: [(isize, isize); 8] =
            [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];
        let round = move |i: usize| {
            let (x, y) = (i as isize % n, i as isize / n);
            ROUND.iter().filter_map(move |(dx, dy)| {
                let (a, b) = (x + dx, y + dy);
                (a >= 0 && b >= 0 && a < n && b < n).then_some((b * n + a) as usize)
            })
        };
        // The empty places next to painted ones; then those next to them.
        let mut edge: Vec<usize> = (0..self.px.len())
            .filter(|i| self.px[*i][3] == 0.0 && round(*i).any(|o| self.px[o][3] > 0.0))
            .collect();
        for _ in 0..steps {
            let new: Vec<[f32; 4]> = edge
                .iter()
                .map(|i| {
                    let (mut sum, mut k) = ([0.0f32; 3], 0.0f32);
                    for o in round(*i).map(|o| self.px[o]).filter(|o| o[3] > 0.0) {
                        for c in 0..3 {
                            sum[c] += o[c];
                        }
                        k += 1.0;
                    }
                    [sum[0] / k, sum[1] / k, sum[2] / k, 0.25]
                })
                .collect();
            for (i, c) in edge.iter().zip(new) {
                self.px[*i] = c;
            }
            let mut next: Vec<usize> =
                edge.iter().flat_map(|i| round(*i)).filter(|o| self.px[*o][3] == 0.0).collect();
            next.sort_unstable();
            next.dedup();
            edge = next;
        }
        for p in &mut self.px {
            if p[3] == 0.0 {
                *p = [empty[0], empty[1], empty[2], 0.0];
            }
        }
    }

    /// As a PNG; `srgb` for colours.
    pub fn png(&self, srgb: bool) -> Result<Vec<u8>, String> {
        let level: Vec<u8> = (0..=65535u32)
            .map(|i| {
                let c = i as f32 / 65535.0;
                let c = if !srgb {
                    c
                } else if c <= 0.003_130_8 {
                    c * 12.92
                } else {
                    1.055 * c.powf(1.0 / 2.4) - 0.055
                };
                (c * 255.0 + 0.5) as u8
            })
            .collect();
        let mut bytes = Vec::with_capacity(self.px.len() * 3);
        for p in &self.px {
            for c in &p[..3] {
                bytes.push(level[(c.clamp(0.0, 1.0) * 65535.0 + 0.5) as usize]);
            }
        }
        png(&bytes, self.size as u32, self.size as u32)
    }
}

/// Fills a triangle into rows of a picture `size` wide, `y0` the first row.
/// `fine` smooths where one colour meets another.
fn fill(
    px: &mut [[f32; 4]],
    size: usize,
    y0: usize,
    t: [[f64; 2]; 3],
    fine: bool,
    mut f: impl FnMut([f64; 3]) -> [f32; 3],
) {
    let n = size as f64;
    let rows = px.len() / size;
    let q = t.map(|a| [a[0] * n, a[1] * n]);
    let area =
        (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
    if area.abs() < 1e-12 {
        return;
    }
    let lo = [0, 1].map(|k| q.iter().map(|a| a[k]).fold(f64::MAX, f64::min) - 1.0);
    let hi = [0, 1].map(|k| q.iter().map(|a| a[k]).fold(f64::MIN, f64::max) + 1.0);
    let clip = |x: f64| x.clamp(0.0, n - 1.0) as usize;
    let side_of = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / area
    };
    // Half a pixel over the edge, so that borders are filled.
    let slack = |a: [f64; 2], b: [f64; 2]| {
        0.72 * ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() / area.abs()
    };
    let s = [slack(q[1], q[2]), slack(q[2], q[0]), slack(q[0], q[1])];
    for y in clip(lo[1]).max(y0)..=clip(hi[1]).min(y0 + rows - 1) {
        for x in clip(lo[0])..=clip(hi[0]) {
            let c = [x as f64 + 0.5, y as f64 + 0.5];
            let w = [side_of(q[1], q[2], c), side_of(q[2], q[0], c), side_of(q[0], q[1], c)];
            if (0..3).any(|k| w[k] < -s[k]) {
                continue;
            }
            let inside = w.iter().all(|k| *k >= 0.0);
            let p = &mut px[(y - y0) * size + x];
            if inside || p[3] < 0.5 {
                let mut at = |dx: f64, dy: f64| {
                    let c = [c[0] + dx, c[1] + dy];
                    let w = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| side_of(q[a], q[b], c).max(0.0));
                    let sum: f64 = w.iter().sum();
                    f(w.map(|k| k / sum.max(1e-9)))
                };
                let mut c = at(if fine { 0.36 } else { 0.0 }, if fine { 0.36 } else { 0.0 });
                if fine && (c != at(-0.36, -0.36) || c != at(0.36, -0.36)) {
                    let mut sum = [0.0f32; 3];
                    for i in 0..16 {
                        let a = at((i % 4) as f64 * 0.25 - 0.375, (i / 4) as f64 * 0.25 - 0.375);
                        for k in 0..3 {
                            sum[k] += a[k] / 16.0;
                        }
                    }
                    c = sum;
                }
                *p = [c[0], c[1], c[2], if inside { 1.0 } else { 0.5 }];
            }
        }
    }
}

/// Three bytes a pixel as a PNG file.
pub(crate) fn png(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    // Big ones are liveries: plain areas, small enough without the effort.
    let (how, filter) = if w > 2048 {
        (image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Up)
    } else {
        (image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive)
    };
    image::codecs::png::PngEncoder::new_with_quality(&mut out, how, filter)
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
    text: crate::face::Words,
    /// Above this the clouds of a camouflage are painted.
    camo: f64,
}

/// The clouds a camouflage is cut out of.
fn patches(l: &Layer, p: V) -> f64 {
    let p = if l.pixel > 0.0 {
        let q = |x: f64| ((x / l.pixel).floor() + 0.5) * l.pixel;
        v(q(p.x), q(p.y), q(p.z))
    } else {
        p
    };
    let s = 1.0 / l.camo[0].max(0.01);
    clouds(p * s + v(l.camo[2] * 17.3, l.camo[2] * 5.1, l.camo[2] * 9.7), 3, 0)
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
                let mut camo = 0.0;
                if l.camo[0] > 0.0 {
                    // The share that is asked for, counted.
                    let mut c = Chance(41);
                    let mut all: Vec<f64> = (0..3000)
                        .map(|_| patches(l, v(c.next(), c.next(), c.next()) * (l.camo[0] * 60.0)))
                        .collect();
                    all.sort_by(f64::total_cmp);
                    camo = all[((1.0 - l.camo[1].clamp(0.0, 1.0)) * 2999.0) as usize];
                }
                Ok(Ready {
                    camo,
                    color,
                    line,
                    text: crate::face::set(&l.text, if l.w > 0.0 { l.w } else { 0.2 }, 1.0, 0.19),
                    layer: l.clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Livery { layers })
    }

    pub fn color(&self, p: V, n: V, base: [f32; 3], on: Mat) -> [f32; 3] {
        let mut c = base;
        for r in &self.layers {
            let l = &r.layer;
            let wanted = if l.on.is_empty() { on == Mat::Paint } else { l.on == on.name() };
            if !wanted || !l.m.is_empty() || (l.only != 0.0 && p.x * l.only < 0.0) {
                continue;
            }
            let (q, facing) = match l.v {
                _ if l.under => ([p.x, p.z], n.y < -0.35),
                Some(Side::S) => ([p.z, p.y], n.x.abs() > 0.35),
                Some(Side::T) => ([p.x, p.z], n.y > 0.35),
                Some(Side::F) => ([p.x, p.y], n.z > 0.35),
                Some(Side::R) => ([p.x, p.y], n.z < -0.35),
                None => ([p.z, p.y], true),
            };
            if !facing {
                continue;
            }
            if self.hit(r, n, q) && (l.camo[0] <= 0.0 || patches(l, p) > r.camo) {
                c = r.color;
            }
        }
        c
    }

    /// The material of the last layer made of whole quads that lies here.
    pub fn inlay(&self, panel: &str, p: V, n: V, on: Mat) -> Option<&str> {
        let mut found = None;
        for r in self.layers.iter().filter(|r| !r.layer.m.is_empty()) {
            let l = &r.layer;
            let wanted = if l.on.is_empty() { on == Mat::Paint } else { l.on == on.name() };
            let wanted = wanted && (l.panels.is_empty() || l.panels.iter().any(|a| a == panel));
            if !wanted || (l.only != 0.0 && p.x * l.only < 0.0) {
                continue;
            }
            let (q, facing) = match l.v {
                Some(Side::S) => ([p.z, p.y], n.x.abs() > 0.35),
                Some(Side::T) => ([p.x, p.z], n.y > 0.10),
                Some(Side::F) => ([p.x, p.y], n.z > 0.35),
                Some(Side::R) => ([p.x, p.y], n.z < -0.35),
                None => ([p.z, p.y], true),
            };
            if facing && self.hit(r, n, q) {
                found = Some(l.m.as_str());
            }
        }
        found
    }

    fn hit(&self, r: &Ready, n: V, q: [f64; 2]) -> bool {
        let l = &r.layer;
        if !l.text.is_empty() {
            // Read from the front of its side: letters run left to right.
            let along = match l.v {
                _ if l.under => -(q[0] - l.at[0]),
                Some(Side::S) | None => {
                    if n.x > 0.0 {
                        -(q[0] - l.at[0])
                    } else {
                        q[0] - l.at[0]
                    }
                }
                Some(Side::T) => q[0] - l.at[0],
                Some(Side::F) => q[0] - l.at[0],
                Some(Side::R) => -(q[0] - l.at[0]),
            };
            // On top they are read from the front of the vehicle.
            let up = (q[1] - l.at[1])
                * if l.v == Some(Side::T) && !l.under { -1.0 } else { 1.0 };
            let h = l.h.max(1e-6);
            let high = up / h + 0.5;
            let a = [along / h + r.text.long / 2.0 - (high - 0.5) * l.lean, high];
            return (0.0..=r.text.long).contains(&a[0])
                && (0.0..=1.0).contains(&a[1])
                && r.text.away(a) < 0.0;
        }
        if l.star > 2 && l.disc > 0.0 {
            // The way up is up; inside one of its points.
            let (x, y) = (q[0] - l.at[0], q[1] - l.at[1]);
            let y = if l.v == Some(Side::T) { -y } else { y };
            let part = std::f64::consts::PI / l.star as f64;
            let a = (x.atan2(y).rem_euclid(2.0 * part) - part).abs();
            let a = part - a;
            let r = (x * x + y * y).sqrt();
            // From the tip to the corner between two points.
            let inner = l.disc * if l.star == 5 { 0.382 } else { 0.42 };
            let (tx, ty) = (l.disc, 0.0);
            let (cx, cy) = (inner * part.cos(), inner * part.sin());
            let (px, py) = (r * a.cos(), r * a.sin());
            return (cx - tx) * (py - ty) - (cy - ty) * (px - tx) > 0.0;
        }
        if l.disc > 0.0 {
            return (q[0] - l.at[0]).powi(2) + (q[1] - l.at[1]).powi(2) < l.disc * l.disc;
        }
        if l.area.len() > 2 {
            let q = if matches!(l.v, Some(Side::S) | None) && !l.under { q } else { [q[0].abs(), q[1]] };
            let mut inside = false;
            for i in 0..l.area.len() {
                let (a, b) = (l.area[i], l.area[(i + 1) % l.area.len()]);
                if (a[1] > q[1]) != (b[1] > q[1])
                    && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0]
                {
                    inside = !inside;
                }
            }
            if inside && l.stripe[0] > 0.0 {
                let a = l.stripe[1].to_radians();
                let d = (q[0] * a.cos() + q[1] * a.sin()) / l.stripe[0];
                return (d.floor() as i64).rem_euclid(2) == 0;
            }
            if inside && l.check > 0.0 {
                let cell = (q[0] / l.check).floor() as i64 + (q[1] / l.check).floor() as i64;
                return cell.rem_euclid(2) == 0;
            }
            return inside;
        }
        if r.line.p.len() > 1 {
            let q = if matches!(l.v, Some(Side::S) | None) && !l.under { q } else { [q[0].abs(), q[1]] };
            return r.line.nearest(v(q[0], q[1], 0.0)).1 < l.w / 2.0;
        }
        // Neither: the whole side.
        true
    }
}
