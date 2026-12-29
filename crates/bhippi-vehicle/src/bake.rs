//! Baked maps: how much sky reaches a place, how exposed its edges are and
//! how much mud the wheels throw there; and the colour picture of a livery.

use std::collections::HashMap;

use crate::math::*;
use crate::mats::{Mat, hex};
use crate::mesh::Geo;
use crate::spec::{Layer, Side};
use crate::tree::Tree;

/// Triangles that stop light.
pub(crate) fn blockers(g: &Geo, at: V, solid: u32, out: &mut Vec<[V; 3]>) {
    blocking(g, solid, |q, second| {
        let [a, b, c, d] = q.map(|i| g.p[i as usize] + at);
        out.push(if second { [a, c, d] } else { [a, b, c] });
    });
}

/// The islands the same triangles belong to, counted from `first`.
pub(crate) fn owners(g: &Geo, solid: u32, first: u32, out: &mut Vec<u32>) {
    blocking(g, solid, |q, _| out.push(first + g.isl[q[0] as usize]));
}

fn blocking(g: &Geo, solid: u32, mut f: impl FnMut(&[u32; 4], bool)) {
    for (q, m) in g.q.iter().zip(&g.m) {
        if matches!(
            m,
            Mat::Glass | Mat::Canopy | Mat::Privacy | Mat::Lens | Mat::LensRed | Mat::LensAmber
        ) {
            continue;
        }
        if g.isl[q[0] as usize] >= solid {
            continue;
        }
        f(q, false);
        if q[2] != q[3] {
            f(q, true);
        }
    }
}

/// The share of the sky each point sees, 0 to 1.
pub(crate) fn sky(g: &Geo, at: V, tree: &Tree, rays: usize, far: f64) -> Vec<f32> {
    let n = g.p.len();
    let mut out = vec![1.0f32; n];
    // Points that lie inside of another thing: how short a way it may be to one
    // that does not, for that to tell how light it is there.
    let mut sunk = vec![None; n];
    // A corner that touches another thing sees nothing of the sky, and a
    // large face would be dark up to its other end: look a little inside.
    let mut inner = vec![(V::default(), 0.0f64); n];
    for q in &g.q {
        let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
        for i in q {
            let e = &mut inner[*i as usize];
            e.0 += mid;
            e.1 += 1.0;
        }
    }
    let inner = &inner;
    // On a wall of a ship a point stands for a square metre and more: its
    // rays start all over the quarters of the faces round it, or a lamp next
    // to it would darken the whole wall.
    let corner = |q: &[u32; 4], c: usize| [0, 1, 2, 3].map(|k| g.p[q[(c + k) % 4] as usize]);
    let mut wide: Vec<Vec<(u32, u8)>> = Vec::new();
    // On smaller faces only where something stands close to a point: it would
    // darken them as far as the next point.
    let mut near: Vec<Vec<(u32, u8)>> = Vec::new();
    for (j, q) in g.q.iter().enumerate() {
        let [a, b, c, d] = corner(q, 0);
        let across = (c - a).len().max((d - b).len());
        if across < 0.03 {
            continue;
        }
        let list = if across < 0.6 { &mut near } else { &mut wide };
        list.resize(n, Vec::new());
        for (c, i) in q.iter().enumerate() {
            list[*i as usize].push((j as u32, c as u8));
        }
    }
    let (wide, near) = (&wide, &near);
    let vast = far > 2.0;
    let corner = &corner;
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
        for (k, (chunk, sunk)) in out.chunks_mut(part).zip(sunk.chunks_mut(part)).enumerate() {
            let dirs = &dirs;
            s.spawn(move || {
                for (j, (o, sunk)) in chunk.iter_mut().zip(sunk).enumerate() {
                    let i = k * part + j;
                    let m = g.n[i];
                    let (sum, k) = inner[i];
                    let way =
                        if k > 0.0 { (sum * (1.0 / k) - g.p[i]) * 0.28 } else { V::default() };
                    // The middle of a face lies below what is round.
                    let q = g.p[i] + way - m * way.dot(m).min(0.0);
                    let p = q + at + m * 0.0015;
                    let u = if m.x.abs() < 0.9 { X.cross(m).unit() } else { Y.cross(m).unit() };
                    let w = m.cross(u);
                    // Each point's rays are turned a little further round.
                    let (s, c) = (noise(g.p[i] * 311.0, 0) * std::f64::consts::TAU).sin_cos();
                    // `on`: how thick a thing is that lies on a face.
                    let look = |faces: &[(u32, u8)], on: f64| {
                        let mut open = 0.0;
                        let mut taken = 0.0;
                        for (r, d) in dirs.iter().enumerate() {
                            let (x, y) = (d.x * c - d.y * s, d.x * s + d.y * c);
                            let p = if faces.is_empty() {
                                p
                            } else {
                                let (j, c) = faces[r % faces.len()];
                                let [q0, q1, q2, q3] = corner(&g.q[j as usize], c as usize);
                                // Spread without pattern: two irrational steps.
                                let t = noise(g.p[i] * 97.0, 1) + r as f64;
                                let (a, b) = ((t * 0.754_877_7).fract(), (t * 0.569_840_3).fract());
                                let (a, b) = (0.03 + 0.47 * a, 0.03 + 0.47 * b);
                                let q = q0
                                    + (q1 - q0) * a
                                    + (q3 - q0) * b
                                    + (q0 - q1 + q2 - q3) * (a * b);
                                let way = q - g.p[i];
                                // A twisted face lies up to half its twist above
                                // what is between its corners.
                                let twist = ((q0 + q2) - (q1 + q3)).dot(m).abs() * 0.25;
                                let q = q - m * way.dot(m).min(0.0) + at + m * (0.003 + twist);
                                // A lamp or a porthole that sits there covers its
                                // own place only.
                                if tree.blocked(q, m, on) {
                                    continue;
                                }
                                q
                            };
                            taken += 1.0;
                            let way = u * x + w * y + m * d.z;
                            if !tree.blocked(p, way, far) {
                                open += 1.0;
                            } else if vast && !tree.blocked(p, way, far * 0.2) {
                                // A deck some metres away throws light back.
                                open += 0.55;
                            }
                        }
                        (open, taken)
                    };
                    let plates = wide.get(i).map_or(&[][..], |f| &f[..]);
                    let faces = near.get(i).map_or(&[][..], |f| &f[..]);
                    let (mut open, mut taken) = look(plates, 0.3);
                    // Something lies on all of the faces round it.
                    let mut under = false;
                    if plates.is_empty() && !faces.is_empty() && open < 0.8 * taken {
                        let (o, t) = look(faces, 0.02);
                        under = t < 0.05 * taken;
                        if t > 0.2 * taken {
                            (open, taken) = (o, t);
                        }
                    }
                    if taken > 0.0 {
                        *o = (open / taken) as f32;
                    } else {
                        *o = 0.0;
                    }
                    // Most of what it sees there is the back of a skin.
                    if *o < 0.5 {
                        let some = dirs.iter().step_by(3);
                        let back = some.clone().filter(|d| {
                            let (x, y) = (d.x * c - d.y * s, d.x * s + d.y * c);
                            tree.behind(p, u * x + w * y + m * d.z, far)
                        });
                        *sunk = if under {
                            Some(0.006)
                        } else {
                            (back.count() * 5 > some.len() * 2).then_some(0.02)
                        };
                    }
                }
            });
        }
    });
    mend(g, &sunk, &mut out);
    calm(g, &sunk, &mut out);
    out
}

/// Takes the grain of the few rays out of the shade: a point leans on those
/// next to it that see about as much as it does, so that a ceiling is even
/// and the dark line where two parts meet stays.
fn calm(g: &Geo, sunk: &[Option<f64>], out: &mut [f32]) {
    let mut last = vec![(0.0f32, 0.0f32); out.len()];
    for _ in 0..4 {
        last.fill((0.0, 0.0));
        for q in &g.q {
            for k in 0..4 {
                let (a, b) = (q[k] as usize, q[(k + 1) % 4] as usize);
                if a == b || sunk[a].is_some() || sunk[b].is_some() {
                    continue;
                }
                let flat = g.n[a].dot(g.n[b]) as f32;
                let step = (out[a] - out[b]) / 0.16;
                let w = (-step * step).exp() * ((flat - 0.80) / 0.15).clamp(0.0, 1.0);
                last[a].0 += out[b] * w;
                last[a].1 += w;
                last[b].0 += out[a] * w;
                last[b].1 += w;
            }
        }
        for (o, (sum, w)) in out.iter_mut().zip(&last) {
            // Each edge comes twice, once for each of its faces.
            *o = (*o * 2.0 + sum) / (2.0 + w);
        }
    }
}

/// Where one part runs into another, its points inside there are dark, and
/// the dark would spread in patches over the faces that come out: they take
/// the light of the open points next to them, and those behind them theirs:
/// ribs may stand on many points in a row. Shut lines stay as they are.
fn mend(g: &Geo, sunk: &[Option<f64>], out: &mut [f32]) {
    let mut sunk = sunk.to_vec();
    for _ in 0..4 {
        let mut near: HashMap<u32, (f64, f64)> = HashMap::new();
        for q in &g.q {
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                for (a, b) in [(a, b), (b, a)] {
                    let long = (g.p[a as usize] - g.p[b as usize]).len();
                    if sunk[b as usize].is_none() && sunk[a as usize].is_some_and(|d| long > d) {
                        let e = near.entry(a).or_insert((0.0, 0.0));
                        e.0 += f64::from(out[b as usize]) / long;
                        e.1 += 1.0 / long;
                    }
                }
            }
        }
        if near.is_empty() {
            return;
        }
        for (a, (sum, k)) in near {
            let o = &mut out[a as usize];
            *o = o.max((sum / k * 0.94) as f32);
            sunk[a as usize] = None;
        }
    }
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

/// Works on the rows of something `wide` across, some for each thread.
pub(crate) fn rows<T: Send>(all: &mut [T], wide: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let some = if wide > 9000 { 1 } else { 8 };
    let left = std::sync::Mutex::new(all.chunks_mut(wide.max(1) * some).enumerate());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let Some((k, part)) = left.lock().ok().and_then(|mut l| l.next()) else {
                        return;
                    };
                    for (i, row) in part.chunks_mut(wide.max(1)).enumerate() {
                        f(k * some + i, row);
                    }
                }
            });
        }
    });
}

/// Which triangle lies at each pixel of the unwrap, and where in it.
pub(crate) struct Hits {
    pub size: usize,
    px: Vec<(u32, [f32; 2])>,
}

/// Set where a pixel only touches its triangle.
const TOUCHES: u32 = 1 << 31;

impl Hits {
    /// Later triangles lie over earlier ones.
    pub fn new(size: usize, all: &[[[f64; 2]; 3]]) -> Hits {
        let mut px = vec![(u32::MAX, [0.0f32; 2]); size * size];
        let n = size as f64;
        // The triangles each band of rows has to look at.
        let high = size.div_ceil(48).max(8);
        let mut bands: Vec<Vec<u32>> = vec![Vec::new(); size.div_ceil(high)];
        for (i, t) in all.iter().enumerate() {
            let lo = t.iter().map(|a| a[1]).fold(f64::MAX, f64::min) * n - 1.5;
            let hi = t.iter().map(|a| a[1]).fold(f64::MIN, f64::max) * n + 1.5;
            let band = |y: f64| (y.clamp(0.0, n - 1.0) as usize) / high;
            for b in &mut bands[band(lo)..=band(hi)] {
                b.push(i as u32);
            }
        }
        rows(&mut px, size * high, |k, part| {
            let y0 = k * high;
            for i in bands.get(k).into_iter().flatten() {
                let q = all[*i as usize].map(|a| [a[0] * n, a[1] * n]);
                let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1])
                    - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
                if area.abs() < 1e-12 {
                    continue;
                }
                let lo = [0, 1].map(|k| q.iter().map(|a| a[k]).fold(f64::MAX, f64::min) - 1.0);
                let hi = [0, 1].map(|k| q.iter().map(|a| a[k]).fold(f64::MIN, f64::max) + 1.0);
                let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / area
                };
                let slack = |a: [f64; 2], b: [f64; 2]| {
                    0.72 * ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() / area.abs()
                };
                let s = [slack(q[1], q[2]), slack(q[2], q[0]), slack(q[0], q[1])];
                let clip = |x: f64| x.clamp(0.0, n - 1.0) as usize;
                for y in clip(lo[1]).max(y0)..=clip(hi[1]).min(y0 + part.len() / size - 1) {
                    for x in clip(lo[0])..=clip(hi[0]) {
                        let c = [x as f64 + 0.5, y as f64 + 0.5];
                        let w = [side(q[1], q[2], c), side(q[2], q[0], c), side(q[0], q[1], c)];
                        if (0..3).any(|k| w[k] < -s[k]) {
                            continue;
                        }
                        let inside = w.iter().all(|k| *k >= 0.0);
                        let p = &mut part[(y - y0) * size + x];
                        if inside || p.0 & TOUCHES != 0 {
                            let w = w.map(|k| k.max(0.0));
                            let sum: f64 = w.iter().sum::<f64>().max(1e-9);
                            let mark = if inside { 0 } else { TOUCHES };
                            *p = (i | mark, [(w[0] / sum) as f32, (w[1] / sum) as f32]);
                        }
                    }
                }
            }
        });
        Hits { size, px }
    }

    /// The triangle, the weights of its corners, and whether the pixel's
    /// middle lies in it.
    pub fn at(&self, x: usize, y: usize) -> Option<(usize, [f64; 3], bool)> {
        let (i, w) = self.px[y * self.size + x];
        if i == u32::MAX {
            return None;
        }
        let (a, b) = (f64::from(w[0]), f64::from(w[1]));
        Some(((i & !TOUCHES) as usize, [a, b, 1.0 - a - b], i & TOUCHES == 0))
    }

    /// The first of four pixels that has one.
    pub fn first(&self, x: usize, y: usize) -> Option<(usize, [f64; 3])> {
        let here = |dx: usize, dy: usize| {
            (x + dx < self.size && y + dy < self.size).then(|| self.at(x + dx, y + dy)).flatten()
        };
        let all = [here(0, 0), here(1, 0), here(0, 1), here(1, 1)];
        let whole = all.iter().flatten().find(|h| h.2);
        whole.or(all.iter().flatten().next()).map(|h| (h.0, h.1))
    }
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

    /// Half as large, each pixel the mean of the four.
    pub fn half(&self) -> Picture {
        let n = self.size / 2;
        let mut out = Picture::new(n);
        rows(&mut out.px, n, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let (mut sum, mut k) = ([0.0f32; 3], 0.0f32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = self.px[(y * 2 + dy) * self.size + x * 2 + dx];
                    for c in 0..3 {
                        sum[c] += p[c] * p[3];
                    }
                    k += p[3];
                }
                if k > 0.0 {
                    *o = [sum[0] / k, sum[1] / k, sum[2] / k, 1.0];
                }
            }
        });
        out
    }

    /// As a JPEG of this quality; `srgb` for colours.
    pub fn jpeg(&self, srgb: bool, quality: u8) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let n = self.size as u32;
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(&self.bytes(srgb), n, n, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// As a PNG; `srgb` for colours.
    pub fn png(&self, srgb: bool) -> Result<Vec<u8>, String> {
        png(&self.bytes(srgb), self.size as u32, self.size as u32)
    }

    fn bytes(&self, srgb: bool) -> Vec<u8> {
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
        bytes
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
                let mut c = at(0.0, 0.0);
                let mut other = |x: f64, y: f64| {
                    let o = at(x, y);
                    (0..3).any(|k| (o[k] - c[k]).abs() > 0.012)
                };
                const FAR: f64 = 0.85;
                if fine
                    && (other(-FAR, -FAR)
                        || other(FAR, FAR)
                        || other(-FAR, FAR)
                        || other(FAR, -FAR))
                {
                    // Soft over two pixels: a slanting edge then stays
                    // straight between them, seen from near.
                    let mut sum = [0.0f32; 4];
                    for i in 0..36 {
                        let d = [i % 6, i / 6].map(|k| (f64::from(k) + 0.5) / 3.0 - 1.0);
                        let w = ((1.0 - d[0].abs()) * (1.0 - d[1].abs())) as f32;
                        let a = at(d[0], d[1]);
                        for k in 0..3 {
                            sum[k] += a[k] * w;
                        }
                        sum[3] += w;
                    }
                    c = [0, 1, 2].map(|k| sum[k] / sum[3]);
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
    let way = V::of(l.shard);
    let long = way.len();
    if long > 0.0 {
        let d = way * (1.0 / long);
        let p = p - d * (p.dot(d) * (1.0 - 1.0 / long.max(1.0)));
        return splinters(p * s + v(l.camo[2] * 17.3, l.camo[2] * 5.1, l.camo[2] * 9.7));
    }
    // Askew and bent, so that no edge of a cloud runs along an axis.
    let q = p * s;
    let q = v(
        q.x * 0.36 + q.y * 0.48 - q.z * 0.80,
        q.y * 0.60 - q.x * 0.80,
        q.x * 0.48 + q.y * 0.64 + q.z * 0.60,
    );
    let q = q + v(l.camo[2] * 17.3, l.camo[2] * 5.1, l.camo[2] * 9.7);
    let bend = |a: f64| clouds(q * 0.8 + v(a, a * 2.0, -a), 1, 0) - 0.5;
    clouds(q + v(bend(11.0), bend(37.0), bend(71.0)) * 1.3, 3, 0)
}

/// Whether a point lies as far along the look as the layer asks for.
fn within(l: &Layer, p: V) -> bool {
    let [a, b] = l.depth;
    let q = match l.v {
        Some(Side::F | Side::R) => p.z,
        Some(Side::T) => p.y,
        _ if l.under => p.y,
        _ => p.x.abs(),
    };
    a == b || (q >= a.min(b) && q <= a.max(b))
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
            let wanted = wanted && within(l, p);
            if !wanted || !l.m.is_empty() || (l.only != 0.0 && p.x * l.only < 0.0) {
                continue;
            }
            let (q, facing) = match l.v {
                _ if l.under => ([p.x, p.z], -n.y),
                Some(Side::S) => ([p.z, p.y], n.x.abs()),
                Some(Side::T) => ([p.x, p.z], n.y),
                Some(Side::F) => ([p.x, p.y], n.z),
                Some(Side::R) => ([p.x, p.y], -n.z),
                None => ([p.z, p.y], 1.0),
            };
            if l.soft > 0.0 || l.share > 0.0 {
                let much = if l.share > 0.0 { l.share } else { 1.0 };
                let much = much
                    * if l.soft > 0.0 {
                        smooth(0.12, 0.58, facing)
                    } else {
                        f64::from(u8::from(facing > 0.35))
                    };
                if much > 0.0 {
                    let k = (much * self.cover(r, p, n, q)) as f32;
                    c = [0, 1, 2].map(|i| c[i] + (r.color[i] - c[i]) * k);
                }
                continue;
            }
            if facing <= 0.35 {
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
            let wanted = wanted && within(l, p);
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

    /// How much of a layer with a soft edge lies here, 0 to 1.
    fn cover(&self, r: &Ready, p: V, n: V, q: [f64; 2]) -> f64 {
        let l = &r.layer;
        // Metres inside of its edge.
        let mut deep = f64::MAX;
        if l.camo[0] > 0.0 {
            deep = (patches(l, p) - r.camo) * l.camo[0] * 1.4;
        }
        let half = !matches!(l.v, Some(Side::S) | None) || l.under;
        let own = if half { [q[0].abs(), q[1]] } else { q };
        let plain = l.text.is_empty() && l.star == 0;
        if plain && l.disc > 0.0 {
            deep = deep.min(l.disc - ((q[0] - l.at[0]).powi(2) + (q[1] - l.at[1]).powi(2)).sqrt());
        } else if plain && l.area.len() > 2 {
            let mut near = f64::MAX;
            for i in 0..l.area.len() {
                let (a, b) = (l.area[i], l.area[(i + 1) % l.area.len()]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let (px, py) = (own[0] - a[0], own[1] - a[1]);
                let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                near = near.min(((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt());
            }
            deep = deep.min(if self.hit(r, n, q) { near } else { -near });
        } else if plain && r.line.p.len() > 1 {
            deep = deep.min(l.w / 2.0 - r.line.nearest(v(own[0], own[1], 0.0)).1);
        } else if !self.hit(r, n, q) {
            return 0.0;
        }
        if l.soft > 0.0 {
            smooth(-l.soft / 2.0, l.soft / 2.0, deep)
        } else {
            f64::from(u8::from(deep > 0.0))
        }
    }

    fn hit(&self, r: &Ready, n: V, q: [f64; 2]) -> bool {
        let l = &r.layer;
        if !l.text.is_empty() {
            // Read from the front of its side: letters run left to right.
            let along = match l.v {
                _ if l.under => q[0] - l.at[0],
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
            let up = (q[1] - l.at[1]) * if l.v == Some(Side::T) && !l.under { -1.0 } else { 1.0 };
            let (along, up) = if l.aft { (-along, -up) } else { (along, up) };
            let other = matches!(l.v, Some(Side::S) | None) && !l.under && n.x <= 0.0;
            let (s, c) = (if other { -l.turn } else { l.turn }).to_radians().sin_cos();
            let (along, up) = (along * c + up * s, up * c - along * s);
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
            let q = if matches!(l.v, Some(Side::S) | None) && !l.under {
                q
            } else {
                [q[0].abs(), q[1]]
            };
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
            let q = if matches!(l.v, Some(Side::S) | None) && !l.under {
                q
            } else {
                [q[0].abs(), q[1]]
            };
            return r.line.nearest(v(q[0], q[1], 0.0)).1 < l.w / 2.0;
        }
        // Neither: the whole side.
        true
    }
}
