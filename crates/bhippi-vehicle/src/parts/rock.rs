//! Grown stone: boulders round from ice, blocks with broken faces, slate and
//! sandstone in layers, columns of basalt, lumps of lava, pebbles, walls of
//! rock that join, arches and heaps of stones. All of it in quads.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::spec::{P2, P3};

/// Its origin is the middle of its foot; what lies below the ground by more
/// than `sink` is left away.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rock {
    /// `boulder` `block` `lump` `pebble`: one stone. `layers`: one that is
    /// built up in beds. `columns`: basalt. `cliff`: a wall that joins the
    /// next one at both ends. `arch`. `heap`: many stones on a slope or flat
    /// on the ground.
    pub i: String,
    pub at: P3,
    pub rot: P3,
    /// How wide, how high and how deep it is.
    pub size: P3,
    pub seed: f64,
    /// Length of its quads; 0: as its size asks for.
    pub q: f64,
    /// How many planes it broke along, and how round their edges are, 0 to 1.
    pub faces: usize,
    pub round: f64,
    /// How uneven it is, in metres.
    pub rough: f64,
    /// Beds: how thick, and how far they stand out. Columns: how wide, and
    /// how different their heights are.
    pub layer: f64,
    pub step: f64,
    /// Its width at the foot, in the middle and at the top, as shares.
    pub taper: P3,
    /// Its top is cut flat at this share of its height; 1: it is not.
    pub flat: f64,
    /// Moss on what looks up, 0 to 1.
    pub moss: f64,
    /// How far earth lies heaped against its foot.
    pub foot: f64,
    pub sink: f64,
    /// A heap: how many stones, of what size, and which kind.
    pub n: usize,
    pub scale: P2,
    pub of: String,
    pub m: String,
    /// The moss, and what lies on top of a cliff, under a heap or heaped
    /// against its foot; empty: nothing.
    pub m2: String,
    pub m3: String,
    pub both: bool,
}

impl Default for Rock {
    fn default() -> Self {
        Self {
            i: "boulder".into(),
            at: [0.0; 3],
            rot: [0.0; 3],
            size: [1.0; 3],
            seed: 1.0,
            q: 0.0,
            faces: 9,
            round: 0.5,
            rough: 0.03,
            layer: 0.12,
            step: 0.06,
            taper: [1.0, 1.0, 0.8],
            flat: 1.0,
            moss: 0.0,
            foot: 0.0,
            sink: 0.05,
            n: 40,
            scale: [0.08, 0.3],
            of: "block".into(),
            m: "tone1".into(),
            m2: String::new(),
            m3: String::new(),
            both: false,
        }
    }
}

/// Planes round a middle: which way they look and how far away they are.
struct Planes {
    all: Vec<(V, f64)>,
    sharp: f64,
    /// Pieces that have come out: what lies beyond both planes of a pair.
    out: Vec<[(V, f64); 2]>,
}

impl Planes {
    /// Six sides that lean a little, and more that take the corners off.
    fn new(c: &mut Chance, faces: usize, round: f64, lean: f64) -> Planes {
        let mut all = Vec::new();
        for d in [X, Y, Z] {
            for s in [1.0, -1.0] {
                let off = v(c.next() - 0.5, c.next() - 0.5, c.next() - 0.5) * lean;
                all.push(((d * s + off).unit(), mix(0.90, 1.02, c.next())));
            }
        }
        for _ in 0..faces.saturating_sub(6) {
            let d = v(c.next() * 2.0 - 1.0, c.next() * 1.6 - 0.6, c.next() * 2.0 - 1.0).unit();
            // Between the side of a box and its corner.
            let far = d.x.abs() + d.y.abs() + d.z.abs();
            all.push((d, mix(0.74, 0.98, c.next()) * mix(1.0, far, 0.72)));
        }
        Planes { all, sharp: mix(70.0, 3.2, round.clamp(0.0, 1.0).powf(0.40)), out: Vec::new() }
    }
    /// How far it is from the middle to the surface.
    fn reach(&self, d: V) -> f64 {
        let sum: f64 =
            (self.all.iter()).map(|(n, far)| (d.dot(*n) / far).max(0.0).powf(self.sharp)).sum();
        let far = sum.max(1e-12).powf(-1.0 / self.sharp);
        (self.out.iter()).fold(far, |far, [a, b]| {
            let (x, y) = (d.dot(a.0) / a.1, d.dot(b.0) / b.1);
            if x > 1e-6 && y > 1e-6 { far.min(1.0 / x.min(y)) } else { far }
        })
    }
    /// Breaks `n` pieces out of it.
    fn broken(mut self, c: &mut Chance, n: usize) -> Planes {
        for _ in 0..n {
            let a = v(c.next() * 2.0 - 1.0, c.next() * 1.2 - 0.3, c.next() * 2.0 - 1.0).unit();
            let b = v(c.next() * 2.0 - 1.0, c.next() * 1.2 - 0.3, c.next() * 2.0 - 1.0);
            // The second face stands about square on the first.
            let b = (b - a * b.dot(a)).unit();
            let far = |d: V| d.x.abs() + d.y.abs() + d.z.abs();
            let at = |d: V, k: f64| (d, mix(0.42, 0.66, k) * mix(1.0, far(d), 0.72));
            self.out.push([at(a, c.next()), at(b, c.next())]);
        }
        self
    }
}

/// Uneven ground: large and small together, about -1 to 1.
fn uneven(p: V, wide: f64, octaves: u32, seed: f64) -> f64 {
    (clouds(p * (1.0 / wide) + v(seed * 7.31, seed * 3.7, seed * 11.9), octaves, 0) - 0.5) * 2.6
}

/// One stone by itself: a cube blown up to a ball and pressed into shape.
fn stone(r: &Rock, m: Mat) -> Geo {
    let [w, h, d] = r.size;
    let mean = (w + h + d) / 3.0;
    let kind = r.i.as_str();
    let q = if r.q > 0.0 { r.q } else { (mean / 42.0).clamp(0.006, 0.30) };
    let mut c = Chance((r.seed * 1009.0) as u64 + 17);
    let round = match kind {
        "boulder" => mix(0.34, 1.0, r.round),
        "pebble" => 1.0,
        "lump" => 0.75,
        _ => r.round * 0.35,
    };
    let lean = match kind {
        "pebble" => 0.25,
        "block" => 0.46,
        _ => 0.60,
    };
    let planes = Planes::new(&mut c, if kind == "pebble" { 6 } else { r.faces }, round, lean);
    let planes = if kind == "block" { planes.broken(&mut c, r.faces / 6) } else { planes };
    let half = v(w / 2.0, h / 2.0, d / 2.0);
    let shape = |u: V| -> V {
        let p = u * planes.reach(u);
        let p = v(p.x * half.x, p.y * half.y, p.z * half.z);
        let out = v(u.x / half.x, u.y / half.y, u.z / half.z).unit();
        let k = r.rough;
        let deep = match kind {
            "pebble" => k * 0.5 * uneven(p, mean * 0.55, 2, r.seed),
            "boulder" => {
                let fine = uneven(p, mean * 0.11, 3, r.seed + 5.0);
                k * (1.1 * uneven(p, mean * 0.50, 2, r.seed) + 0.35 * fine)
            }
            "lump" => {
                // Bubbles have left holes, and it was tough when it stopped.
                let hole = noise(p * (1.0 / (mean * 0.10)) + v(r.seed, 0.0, 9.0), 0) - 0.55;
                let tip = uneven(p, mean * 0.20, 3, r.seed).abs();
                k * (1.4 * uneven(p, mean * 0.42, 3, r.seed) + 0.7 * tip - 2.6 * hole.max(0.0))
            }
            _ => {
                // Broken faces: ridges where two shells met, and a rough break.
                let ridge = 0.5 - uneven(p, mean * 0.46, 2, r.seed).abs();
                let fine = uneven(p, mean * 0.13, 4, r.seed + 3.0);
                k * (0.36 * ridge + 0.34 * fine + 0.22 * uneven(p, mean * 0.70, 1, r.seed + 9.0))
            }
        };
        p + out * deep
    };
    let t = |i: usize, n: usize| ((i as f64 / n as f64 * 2.0 - 1.0) * PI / 4.0).tan();
    let long = |w: V| (w.x.abs() * half.x + w.y.abs() * half.y + w.z.abs() * half.z) * 1.7;
    let n = |w: V| ((long(w) / q / 2.0).ceil() as usize * 2).clamp(4, 110);
    let (nx, ny, nz) = (n(X), n(Y), n(Z));
    // Its four sides in one strip, so that the stone's drawing runs round it;
    // the seam lies at the back.
    let ways =
        [(-X, -Z, nx / 2, nx), (Z, -X, 0, nz), (X, Z, 0, nx), (-Z, X, 0, nz), (-X, -Z, 0, nx / 2)];
    let mut round: Vec<V> = Vec::new();
    for (a, n, from, to) in ways {
        let all = if a.x == 0.0 { nz } else { nx };
        round.extend((from..to).map(|i| n + a * t(i, all)));
    }
    round.push(round[0]);
    let mut g = grid(round.len() - 1, ny, m, |i, j| shape((round[i] + Y * t(j, ny)).unit()))
        .facing_out(Y * 0.0);
    for (n, a) in [(Y, -Z), (-Y, Z)] {
        let lid = grid(nx, nz, m, |i, j| shape((n + X * t(i, nx) + a * t(j, nz)).unit()));
        g.add(lid.looking(n));
    }
    if r.flat < 1.0 {
        let top = half.y * 2.0 * r.flat - half.y;
        for p in g.p.iter_mut().filter(|p| p.y > top) {
            let k = uneven(*p, mean * 0.4, 3, r.seed + 8.0) * r.rough * 0.5;
            p.y = top + (p.y - top) * 0.06 + k;
        }
    }
    g.at(Y * (half.y - r.sink.min(h * 0.8)))
}

/// The heights at which a stone of beds changes, thin and thick ones by
/// chance, from below the ground to the top: foot and head of each.
fn beds(r: &Rock, from: f64, to: f64) -> Vec<[f64; 2]> {
    let mut c = Chance((r.seed * 733.0) as u64 + 5);
    let mut out = Vec::new();
    let mut y = from;
    while y < to - r.layer * 0.35 {
        let k = c.next();
        let t = r.layer * if k < 0.22 { 0.38 } else { mix(0.6, 1.65, k) };
        let end = if y + t > to - r.layer * 0.35 { to } else { y + t };
        out.push([y, end]);
        y = end;
    }
    out
}

/// Rows of a bed: height and how far its edge is worn back there.
fn bed_rows(b: &[f64; 2], worn: f64) -> Vec<(f64, f64)> {
    let [a, e] = *b;
    let h = e - a;
    let w = worn.min(h * 0.3);
    let mut out = vec![(a, w * 0.9), (a + w * 0.8, 0.0)];
    // A thick bed has rows in between, to be rough.
    let n = ((h - 1.8 * w) / (worn * 2.6)).floor().clamp(0.0, 9.0) as usize;
    for k in 1..=n {
        out.push((mix(a + w * 0.8, e - w, k as f64 / (n + 1) as f64), 0.0));
    }
    out.extend([(e - w, 0.0), (e - w * 0.25, w * 0.35), (e, w * 1.2)]);
    out
}

/// A stone, a crag or a stack built up in beds: outlines one on the other.
fn layered(r: &Rock, m: Mat) -> Geo {
    let [w, h, d] = r.size;
    let mut c = Chance((r.seed * 1013.0) as u64 + 29);
    // Its outline: upright planes round the middle.
    let around = r.faces.max(5);
    let sides: Vec<([f64; 2], f64)> = (0..around)
        .map(|k| {
            let a = (k as f64 + c.next() * 0.8) / around as f64 * TAU;
            ([a.cos(), a.sin()], mix(0.80, 1.0, c.next()))
        })
        .collect();
    let sharp = mix(40.0, 3.0, r.round.clamp(0.0, 1.0).sqrt());
    let sharp_ = smooth(0.34, 0.12, r.round);
    let q = if r.q > 0.0 { r.q } else { ((w + d) / 84.0).clamp(0.012, 0.4) };
    let n = (((w + d) * 1.6 / q) as usize / 4 * 4).clamp(16, 200);
    let wide = |y: f64| {
        let t = (y / h).clamp(0.0, 1.0);
        through(&[(0.0, r.taper[0]), (0.5, r.taper[1]), (1.0, r.taper[2])], t)
    };
    // Beds are not quite level, and all lie alike.
    let bend = (r.layer * 0.9).min((w + d) * 0.022);
    let wave = |p: V| bend * uneven(v(p.x, 0.0, p.z), (w + d) * 0.45, 2, r.seed + 1.0);
    // Pieces that have come off: a plane that some beds end at.
    let mut off: Vec<([f64; 2], f64, usize)> = Vec::new();
    let mut rings: Vec<Vec<V>> = Vec::new();
    let [ax, _, az] = r.rot.map(|a| a.to_radians().sin().abs());
    let all = beds(r, -r.sink - (d * ax + w * az) * 0.6, h);
    for (k, b) in all.iter().enumerate() {
        off.retain(|o| o.2 > k);
        if c.next() < 0.62 && k > 0 {
            let a = c.next() * TAU;
            let last = k + 1 + (c.next() * 4.0) as usize;
            off.push(([a.cos(), a.sin()], mix(0.62, 0.92, c.next()), last));
        }
        let mid = (b[0] + b[1]) / 2.0;
        let out = c.next();
        let reach = |a: f64| -> f64 {
            let (s, k) = a.sin_cos();
            let sum: f64 = (sides.iter().map(|(n, f)| (n, *f)))
                .chain(off.iter().map(|(n, f, _)| (n, *f)))
                .map(|(n, f)| ((n[0] * k + n[1] * s) / f).max(0.0).powf(sharp))
                .sum();
            sum.max(1e-12).powf(-1.0 / sharp).min(1.25)
        };
        let far: Vec<f64> = (0..n).map(|i| reach(i as f64 / n as f64 * TAU)).collect();
        let ring = |y: f64, worn: f64| -> Vec<V> {
            (0..n)
                .map(|i| {
                    let (s, co) = (i as f64 / n as f64 * TAU).sin_cos();
                    let far = far[i] * wide(mid);
                    let p = v(co * w / 2.0 * far, y, s * d / 2.0 * far);
                    // Each bed stands out or back, more here and less there.
                    let at =
                        |f: f64, o: f64| noise(v(co * f + k as f64 * 9.1 + o, s * f, r.seed), 0);
                    let own = 0.8 * at(1.6, 0.0) + 0.5 * at(5.0, 3.0);
                    // A joint runs down through it here and there.
                    let split = (1.0 - ((at(3.1, 50.0) - 0.5).abs() / 0.035).min(1.0)).powi(2);
                    let open = smooth(
                        0.34,
                        0.62,
                        noise(v(co * 1.9 + 70.0, y / (r.layer * 1.7), s * 1.9 + r.seed), 0),
                    );
                    // Broken faces, unless it is worn round.
                    let (t, size) = (i as f64 / n as f64, [(w + d) * 1.5, h]);
                    let broke =
                        |tall: f64, k: f64| faces(t, y, size, tall.min(h), r.seed + k) * sharp_;
                    let broke = 1.9 * broke(r.layer * 1.7, 5.0) + 0.9 * broke(r.layer * 0.7, 9.0);
                    let back = r.step * (0.45 * out + own + 0.5 * split)
                        + worn * (0.12 + 1.05 * open)
                        - r.rough * broke
                        + r.rough * (0.5 * uneven(p, r.layer * 1.6, 3, r.seed) + 0.5)
                        + r.rough * 1.5 * uneven(p, (w + d + h) * 0.13, 3, r.seed + 6.0);
                    p - v(co, 0.0, s) * back + Y * wave(p)
                })
                .collect()
        };
        rings.extend(bed_rows(b, (r.layer * 0.13).min(0.05)).into_iter().map(|(y, o)| ring(y, o)));
    }
    let g = grid(n, rings.len() - 1, m, |i, j| rings[j][i % n]);
    let first = g.p[0];
    let mut g = g.facing_first(v(first.x, 0.0, first.z));
    if let Some(last) = rings.last() {
        // Its rim stays where the side ends.
        let cap = cap_of(last, m).facing(Y);
        let soft = (w + d) * 0.06;
        let wild = |p: V| {
            let near = last.iter().map(|q| (*q - p).len()).fold(f64::MAX, f64::min);
            let k = uneven(p, (w + d) * 0.14, 3, r.seed + 2.0) * r.rough * 0.6;
            Y * (k * smooth(0.0, soft, near))
        };
        g.add(cap.moved(|p| p + wild(p)));
    }
    g
}

/// The part of an outline that lies nearer to its middle than to a neighbour
/// that is `e` away.
fn nearer(cell: &[[f64; 2]], e: [f64; 2]) -> Vec<[f64; 2]> {
    let far = e[0].hypot(e[1]);
    let side = |p: &[f64; 2]| (p[0] * e[0] + p[1] * e[1]) / far - far / 2.0;
    let mut out = Vec::new();
    for (i, p) in cell.iter().enumerate() {
        let q = &cell[(i + 1) % cell.len()];
        let (a, b) = (side(p), side(q));
        if a <= 0.0 {
            out.push(*p);
        }
        if (a < 0.0) != (b < 0.0) && (a - b).abs() > 1e-12 {
            let t = a / (a - b);
            out.push([mix(p[0], q[0], t), mix(p[1], q[1], t)]);
        }
    }
    out
}

/// Columns of basalt: the cells round places in a loose net of triangles.
fn columns(r: &Rock, m: Mat) -> Geo {
    let [w, h, d] = r.size;
    let s = r.layer.max(0.06);
    let mut c = Chance((r.seed * 877.0) as u64 + 3);
    let (nx, nz) = ((w / s).ceil() as i64 + 1, (d / (s * 0.866)).ceil() as i64 + 1);
    let mut sites: Vec<[f64; 2]> = Vec::new();
    for j in -nz..=nz {
        for i in -nx..=nx {
            let half = if j.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
            let (a, b) = ((c.next() - 0.5) * 0.42 * s, (c.next() - 0.5) * 0.42 * s);
            sites.push([(i as f64 + half) * s + a, j as f64 * s * 0.866 + b]);
        }
    }
    // How high it stands at a place: a hill whose foot runs out in steps.
    let high = |p: &[f64; 2]| -> f64 {
        let rim = 0.16 * uneven(v(p[0], 0.0, p[1]), (w + d) * 0.22, 2, r.seed);
        let t = (2.0 * p[0] / w).hypot(2.0 * p[1] / d) + rim;
        if t >= 1.0 {
            return 0.0;
        }
        let k = through(&[(0.0, r.taper[2]), (0.5, r.taper[1]), (1.0, r.taper[0])], t.max(0.0));
        let own = lattice((p[0] * 977.0) as i64, (p[1] * 991.0) as i64, r.seed as i64) - 0.5;
        (k * h + own * r.step * 2.0).max(s * 0.25)
    };
    let highs: Vec<f64> = sites.iter().map(high).collect();
    let mut g = Geo::default();
    for (k, at) in sites.iter().enumerate().filter(|(k, _)| highs[*k] > 0.0) {
        // Its cell: a square that every neighbour takes a piece from.
        let big = s * 1.2;
        let mut cell = vec![[-big, -big], [big, -big], [big, big], [-big, big]];
        let mut low = highs[k];
        for (l, o) in sites.iter().enumerate() {
            let e = [o[0] - at[0], o[1] - at[1]];
            if l == k || e[0].hypot(e[1]) > s * 2.4 {
                continue;
            }
            let cut = nearer(&cell, e);
            if cut != cell {
                low = low.min(if highs[l] > 0.0 { highs[l] } else { -r.sink });
            }
            cell = cut;
        }
        cell.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < s * 0.12);
        if cell.len() < 3 {
            continue;
        }
        // Its outline with rounded corners, a hair away from its neighbours.
        let gap = 1.0 - 0.012 / s;
        let count = cell.len();
        let ring = |y: f64, k: f64, lift: f64| -> Vec<V> {
            let mut out = Vec::new();
            for (i, p) in cell.iter().enumerate() {
                let (a, b) = (cell[(i + count - 1) % count], cell[(i + 1) % count]);
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                for (o, t) in [(a, 0.30), (a, 0.11), (mid, 0.045), (b, 0.11), (b, 0.30)] {
                    let q = v(mix(p[0], o[0], t) * k * gap, 0.0, mix(p[1], o[1], t) * k * gap);
                    let place = q + v(at[0], y, at[1]);
                    let wild = r.rough * 0.35 * uneven(place, s * 0.8, 2, r.seed);
                    out.push(place + q.unit() * wild + Y * lift * wild);
                }
            }
            out
        };
        let (from, to) = ((low - s * 0.4).max(-r.sink), highs[k]);
        let mut rows = vec![ring(from, 1.0, 0.0)];
        // Cross joints at heights of its own.
        let mut y = from + s * mix(0.5, 1.6, c.next());
        while y < to - s * 0.45 {
            rows.extend(
                [(y - 0.014, 1.0), (y, 0.965), (y + 0.014, 1.0)].map(|(y, k)| ring(y, k, 0.0)),
            );
            y += s * mix(0.9, 2.4, c.next());
        }
        rows.extend([
            ring(to - 0.020, 1.0, 0.0),
            ring(to - 0.004, 0.965, 0.6),
            ring(to, 0.88, 1.0),
        ]);
        let n = rows[0].len();
        let side = grid(n, rows.len() - 1, m, |i, j| rows[j][i % n]);
        let p = side.p[0];
        g.add(side.facing_first(v(p.x - at[0], 0.0, p.z - at[1])));
        if let Some(last) = rows.last() {
            // Worn hollow by rain.
            let cap = cap_of(last, m).facing(Y);
            g.add(cap.moved(|p| {
                let e = ((p.x - at[0]).hypot(p.z - at[1]) / (s * 0.5)).min(1.0);
                p - Y * (0.05 * s * (1.0 - e * e))
            }));
        }
    }
    g
}

/// Noise that is the same at both ends of a stretch: `x` from 0 to 1.
fn round_about(x: f64, y: f64, waves: f64, seed: f64) -> f64 {
    let a = x * TAU;
    let k = waves / TAU;
    noise(v(a.cos() * k + 40.0 + seed * 3.1, a.sin() * k + 40.0, y + seed * 7.7), 0)
}

/// The faces of a crag, about `tall` high, each leaning its own way, that
/// meet in edges and clefts: 0 on the whole, the same at both ends of a
/// stretch.
fn faces(x: f64, y: f64, size: [f64; 2], tall: f64, seed: f64) -> f64 {
    let high = size[1] / (size[1] / tall).round().max(1.0);
    let many = (size[0] / (high * 1.1)).round().max(3.0) as i64;
    let (cx, cy) = (x * many as f64, y / high);
    let (i, j) = (cx.floor() as i64, cy.floor() as i64);
    let mut out = f64::MIN;
    for b in j - 2..=j + 2 {
        for a in i - 2..=i + 2 {
            let own = |k: i64| lattice(a.rem_euclid(many), b * 11 + k, seed as i64 + 31);
            let dx = cx - (a as f64 + 0.5 + 0.8 * (own(0) - 0.5));
            let dy = cy - (b as f64 + 0.5 + 0.8 * (own(1) - 0.5));
            let lean = 1.1 * (own(2) - 0.5) * dx + 0.9 * (own(3) - 0.62) * dy;
            out = out.max(0.55 * own(4) + lean - 0.75 * (dx * dx + 0.6 * dy * dy));
        }
    }
    out - 0.35
}

/// A wall of rock that looks to the front. Both its ends have the same
/// outline, so that one joins the next.
fn cliff(r: &Rock, m: Mat, top: Mat) -> Geo {
    let [w, h, d] = r.size;
    let mut c = Chance((r.seed * 787.0) as u64 + 11);
    let q = if r.q > 0.0 { r.q } else { (w / 160.0).clamp(0.04, 0.4) };
    let n = (w / q).ceil() as usize;
    let waves = (w / 2.6).max(2.0);
    // Joints that go up through some beds: a number for the block between two
    // of them, and how far away the next one is.
    let many = (w / (r.layer * 1.9)).round().max(3.0) as usize;
    // From one block to the next within two of its squares: a border that runs
    // aslant would be a stair otherwise.
    let block = |x: f64, set: usize| -> (f64, f64) {
        let own = |i: usize, k: i64| lattice((i % many) as i64, set as i64 * 7 + k, r.seed as i64);
        let from = |i: usize| (i as f64 - many as f64 + 0.72 * (own(i, 1) - 0.5)) / many as f64;
        let at = (x * many as f64).floor() as usize + many;
        let Some(i) = (at - 1..=at + 1).find(|i| x >= from(*i) && x < from(i + 1)) else {
            return (0.5, 0.0);
        };
        let (a, b) = ((x - from(i)) * w, (from(i + 1) - x) * w);
        let (edge, next) = if a < b { (a, i + many - 1) } else { (b, i + 1) };
        let half = (own(i, 2) + own(next, 2)) / 2.0;
        (mix(half, own(i, 2), smooth(0.0, q * 1.6, edge)), edge)
    };
    let front = |x: f64, y: f64, bed: usize, set: usize, out: f64, worn: f64| -> V {
        // Some beds have grown together: they stand out as one there, and no
        // line shows between them.
        let grown = smooth(0.42, 0.58, round_about(x, set as f64 * 2.9, waves, r.seed + 31.0));
        let own = |b: f64| round_about(x, b * 5.3, waves * 2.0, r.seed + 2.0);
        let own = mix(own(bed as f64), own(set as f64 + 0.5), grown);
        let out = mix(out, lattice(set as i64, 5, r.seed as i64), grown);
        // A joint never runs quite straight, and it opens and closes.
        let bend = round_about(x, y / (h * 0.36), waves * 1.1, r.seed + 21.0) - 0.5;
        let shake = round_about(x, y / 0.7, waves * 1.6, r.seed + 27.0) - 0.5;
        // The squares themselves lean with it: a joint keeps to one column of
        // them, or it would be a stair.
        let thick = r.layer.min(0.8);
        let aside = thick * (0.55 * bend + 0.16 * shake) * smooth(0.0, 0.05, x.min(1.0 - x));
        let (id, edge) = block(x.rem_euclid(1.0), set);
        let (id2, edge2) = block((x + 0.37).fract(), set + 40);
        let open =
            smooth(0.38, 0.62, round_about(x, y / (r.layer * 2.4), waves * 1.8, r.seed + 23.0));
        let loose = smooth(0.36, 0.60, round_about(x, y / (h * 0.3), waves * 1.2, r.seed + 25.0));
        let crack = |e: f64| (1.0 - (e / 0.09).min(1.0)).powi(2);
        let lean = r.taper[2] * y / h;
        let blocks = 0.5 * out + 0.9 * own + (0.35 + 1.0 * loose) * id + 0.6 * loose * id2;
        let joints = (0.45 * crack(edge) + 0.18 * crack(edge2)) * (0.15 + 0.85 * open);
        let big = round_about(x, y / h * 0.9, waves * 0.7, r.seed) - 0.5;
        let mid = round_about(x, y / (h * 0.24), waves * 2.4, r.seed + 14.0) - 0.5;
        let fine = round_about(x, y / 0.55, w / 0.55, r.seed + 4.0) - 0.5;
        let least = (q * 4.5).max(0.16);
        let finer = round_about(x, y / least, w / least, r.seed + 6.0) - 0.5;
        // Where it broke, small faces lie on the large ones.
        let broke = |tall: f64, k: f64| faces(x, y, [w, h], tall, r.seed + k);
        let sharp = 1.0 - r.round.clamp(0.0, 1.0);
        let small = sharp * (2.6 * broke(1.05, 5.0) + 1.25 * broke(0.42, 9.0));
        let z = d
            * (0.30 * big + 0.62 * broke(2.9, 0.0) + mix(0.10, 0.20, 1.0 - sharp) * mid
                - 0.42 * lean)
            - r.step * (blocks + joints)
            - worn * (0.12 + 1.0 * open) * (1.0 - 0.9 * grown)
            + r.rough * (small + mix(1.7, 0.6, sharp) * fine + mix(0.7, 0.5, sharp) * finer);
        // Beds dip and rise a little.
        let wave = thick * 0.8 * (round_about(x, 0.0, waves * 0.45, r.seed + 12.0) - 0.5)
            + thick
                * 0.35
                * (round_about(x, y / (r.layer * 2.0), waves * 2.2, r.seed + 13.0) - 0.5);
        v((x - 0.5) * w + aside, y + wave * smooth(0.0, h * 0.2, y), z)
    };
    let mut rows: Vec<Vec<V>> = Vec::new();
    let (mut set, mut left) = (0usize, 0usize);
    for (k, b) in beds(r, -r.sink, h).iter().enumerate() {
        if left == 0 {
            (set, left) = (set + 1, 1 + (c.next() * 3.0) as usize);
        }
        left -= 1;
        let out = c.next();
        for (y, worn) in bed_rows(b, (r.layer * 0.10).min(0.08)) {
            rows.push((0..=n).map(|i| front(i as f64 / n as f64, y, k, set, out, worn)).collect());
        }
    }
    let mut g = grid(n, rows.len() - 1, m, |i, j| rows[j][i]).looking(Z);
    // Over its edge and back.
    let last = rows.last().cloned().unwrap_or_default();
    let deep = (d / q).ceil() as usize;
    let sheet = grid(n, deep, top, |i, j| {
        let (t, x, e) = (j as f64 / deep as f64, i as f64 / n as f64, last[i]);
        let wild = round_about(x, t * d / 0.9, w / 0.9, r.seed + 9.0) - 0.5;
        let y = e.y + r.rough * 2.2 * wild * smooth(0.0, 0.15, t) + 0.10 * smooth(0.0, 0.3, t);
        v(e.x, y, mix(e.z, -d, t))
    });
    g.add(sheet.laid(|p| [p.x, -p.z]).facing(Y));
    g
}

/// A gate the sea has made: a thick rope of stone over an opening, in beds.
fn arch(r: &Rock, m: Mat) -> Geo {
    let [w, h, d] = r.size;
    let foot = w * 0.30;
    let q = if r.q > 0.0 { r.q } else { (w / 90.0).clamp(0.04, 0.4) };
    let x = w / 2.0 - foot / 2.0;
    let line = [
        v(-x * 1.04, -r.sink - 0.3, 0.0),
        v(-x, h * 0.30, 0.0),
        v(-x * 0.80, h * 0.62, 0.02 * d),
        v(-x * 0.30, h * 0.80, 0.04 * d),
        v(x * 0.32, h * 0.80, -0.03 * d),
        v(x * 0.82, h * 0.60, 0.0),
        v(x, h * 0.28, 0.0),
        v(x * 1.02, -r.sink - 0.3, 0.0),
    ];
    let l = Line::new(spline(&line, &[], false, 14));
    let (nu, nv) = ((l.length() / q) as usize, ((foot + d) * 1.5 / q) as usize / 8 * 8);
    let place = |i: usize, j: usize| {
        let t = j as f64 / nu as f64;
        let s = t * l.length();
        let (o, way) = (l.along(s), l.tangent(s));
        let side = way.cross(Z).unit();
        let (sa, ca) = ((i % nv) as f64 / nv as f64 * TAU).sin_cos();
        // Thick feet, a thinner back; square rather than round.
        let k = through(&[(0.0, 1.0), (0.24, 0.92), (0.5, 0.74), (0.76, 0.86), (1.0, 1.02)], t);
        let p = 1.0 / (ca.abs().powf(3.2) + sa.abs().powf(3.2)).powf(1.0 / 3.2);
        let off = side * (ca * foot / 2.0 * k * p) + Z * (sa * d / 2.0 * mix(1.0, k, 0.5) * p);
        let q = o + off;
        let bed = q.y / r.layer + uneven(q, w * 0.4, 1, r.seed) * 0.35;
        let own = lattice(bed.floor() as i64, 3, r.seed as i64);
        let e = (bed - bed.floor()).min(bed.ceil() - bed);
        let back = r.step * (own + 0.9 * (1.0 - (e / 0.16).min(1.0)).powi(2));
        let fine = uneven(q, r.layer, 3, r.seed + 3.0);
        let wild = r.rough * (1.6 * uneven(q, w * 0.16, 3, r.seed) + 0.7 * fine);
        q + off.unit() * (wild - back)
    };
    // Outer side, front, inner side, back: its beds stay level on all four.
    let mut g = Geo::default();
    for k in 0..4 {
        let from = nv / 8 + k * nv / 4;
        let strip = grid(nv / 4, nu, m, |i, j| place(from + i, j));
        let (p, o) = (strip.p[nv / 8], l.along(0.0));
        let strip = strip.facing_first(p - o);
        g.add(if k % 2 == 0 { strip.laid(|p| [p.x, p.y]) } else { strip });
    }
    g
}

/// Many stones: a few shapes, turned and strewn, on a slope of their own or
/// on the flat ground.
fn heap(r: &Rock, m: Mat, under: Option<Mat>) -> Geo {
    let [w, h, d] = r.size;
    let mut c = Chance((r.seed * 1019.0) as u64 + 41);
    // How far it reaches to a side: never a clean oval.
    let reach = |s: f64, co: f64| {
        let wild = noise(v(co * 2.0 + 9.0, s * 2.0 + 9.0, r.seed), 0)
            + 0.4 * noise(v(co * 9.0 + 9.0, s * 9.0 + 9.0, r.seed), 0);
        mix(0.78, 1.04, wild / 1.4)
    };
    let high = |x: f64, z: f64| -> f64 {
        if h <= 0.0 {
            return 0.0;
        }
        let (a, b) = (2.0 * x / w, 2.0 * z / d);
        let t = a.hypot(b);
        let t = t / reach(b / t.max(1e-9), a / t.max(1e-9));
        let wild = uneven(v(x, 0.0, z), (w + d) * 0.12, 3, r.seed);
        // It runs out thin at its rim.
        let s = (1.0 - t).max(0.0);
        let rim = (s / 0.3).min(1.0).powf(0.7);
        (h * s.powf(0.85) * rim * (1.0 + 0.16 * wild)).max(0.0)
    };
    let mut g = Geo::default();
    if let Some(k) = under {
        let (nr, na) = (16usize, 64usize);
        let ground = grid(na, nr, k, |i, j| {
            let (s, co) = ((i % na) as f64 / na as f64 * TAU).sin_cos();
            let t = 1.0 - j as f64 / nr as f64 * 0.985;
            let e = t * reach(s, co);
            let (x, z) = (co * w / 2.0 * e, s * d / 2.0 * e);
            let low = if h > 0.0 { 0.004 } else { 0.004 + 0.014 * (1.0 - t.powi(6)) };
            v(x, high(x, z) + low - if j == 0 { 0.03 } else { 0.0 }, z)
        });
        g.add(ground.laid(|p| [p.x, -p.z]).facing(Y).shaded(60.0));
    }
    // Their shapes, each once in the pictures.
    let kinds = 7usize.min(r.n.max(1));
    let shapes: Vec<Geo> = (0..kinds)
        .map(|k| {
            let k = k as f64;
            let one = Rock {
                i: r.of.clone(),
                size: [1.0, mix(0.55, 0.85, c.next()), mix(0.62, 0.98, c.next())],
                seed: r.seed * 13.0 + k * 3.0 + 1.0,
                q: if r.q > 0.0 { r.q / r.scale[1].max(1e-6) } else { 0.13 },
                sink: 0.0,
                rough: r.rough,
                faces: r.faces,
                round: r.round,
                ..Rock::default()
            };
            stone(&one, m).at(Y * (-one.size[1] / 2.0))
        })
        .collect();
    let mut placed: Vec<[f64; 3]> = Vec::new();
    // The islands of the first one of each, and how large that was.
    let mut first: Vec<Option<(u32, f64)>> = vec![None; kinds];
    let mut sizes: Vec<f64> =
        (0..r.n).map(|_| mix(r.scale[0], r.scale[1], c.next().powf(2.6))).collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    for (k, s) in sizes.iter().enumerate() {
        for _ in 0..40 {
            let ((sa, ca), t) = ((c.next() * TAU).sin_cos(), c.next().sqrt());
            let (x, z) = (ca * t * w * 0.47, sa * t * d * 0.47);
            if placed.iter().any(|p| (p[0] - x).hypot(p[1] - z) < (p[2] + s) * 0.40) {
                continue;
            }
            placed.push([x, z, *s]);
            let tip = if r.of == "pebble" { 16.0 } else { 46.0 };
            let rot = [(c.next() - 0.5) * tip, c.next() * 360.0, (c.next() - 0.5) * tip];
            let deep = if h > 0.0 { 0.10 } else { 0.20 };
            let y = high(x, z) + s * (0.35 - deep);
            let one = shapes[k % kinds].clone().moved(|p| p * *s).turned(rot);
            let mut one = one.at(v(x, y, z)).shaded(48.0);
            let (isl, big) = *first[k % kinds].get_or_insert((g.islands(), *s));
            one.uv.iter_mut().for_each(|uv| *uv = uv.map(|c| c * big));
            g.add_alike(one, isl);
            break;
        }
    }
    g
}

/// Moss on what looks up and lies still: a skin of its own that comes out of
/// the stone and goes back into it, so that its edge is the line in which two
/// smooth surfaces meet.
fn mossy(g: &Geo, r: &Rock, moss: Mat) -> Geo {
    let size = (r.size[0] + r.size[2]) / 2.0;
    let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 2e4).round() as i64);
    let mut out: std::collections::HashMap<[i64; 3], V> = Default::default();
    for q in &g.q {
        let n = g.face_normal(*q);
        for k in q {
            *out.entry(key(g.p[*k as usize])).or_default() += n;
        }
    }
    let lift = (size * 0.020).clamp(0.006, 0.045);
    let mut m = Geo { p: g.p.clone(), uv: g.uv.clone(), isl: g.isl.clone(), ..Geo::default() };
    let mut grown = vec![0.0; g.p.len()];
    for (k, p) in m.p.iter_mut().enumerate() {
        let n = out.get(&key(*p)).copied().unwrap_or(Y).unit();
        let wish = clouds(*p * (3.4 / size.max(0.3)) + v(r.seed * 5.0, 2.0, 1.0), 5, 0);
        let up = smooth(0.10, 0.75, n.y);
        let steep = if r.i == "cliff" { 0.70 } else { 0.42 };
        let on = (wish + steep * (up - 1.0) - (0.80 - 0.62 * r.moss)) / 0.10;
        grown[k] = on;
        let tuft = 0.65 + 0.7 * noise(*p * (1.0 / 0.055), 0);
        *p += (n + Y * 0.35).unit() * lift * on.clamp(-0.8, 1.0) * tuft;
    }
    for q in &g.q {
        if q.iter().any(|k| grown[*k as usize] > 0.0) {
            m.quad(*q, moss);
        }
    }
    m
}

/// Earth heaped against its foot, `wide` metres of it, thinning out on the
/// ground.
fn earth(g: &Geo, r: &Rock, m: Mat) -> Geo {
    let n = 72;
    let mut far = vec![0.0f64; n];
    for p in g.p.iter().filter(|p| p.y < 0.04) {
        let a = p.z.atan2(p.x).rem_euclid(TAU) / TAU * n as f64;
        for k in [0, 1] {
            let k = (a as usize + k) % n;
            far[k] = far[k].max((p.x * p.x + p.z * p.z).sqrt());
        }
    }
    let rows = [(-0.10, 0.55), (0.0, 0.50), (0.25, 0.26), (0.62, 0.09), (1.0, -0.06)];
    grid(n, rows.len() - 1, m, |i, j| {
        let i = i % n;
        let around = (far[(i + n - 1) % n] + 2.0 * far[i] + far[(i + 1) % n]) / 4.0;
        let (s, c) = (i as f64 / n as f64 * TAU).sin_cos();
        let wild = noise(v(c * 3.0 + 9.0, s * 3.0 + 9.0, r.seed), 0);
        let (t, y) = rows[j];
        let e = around + r.foot * t * (0.45 + 1.1 * wild);
        let lump = noise(v(c * e * 9.0, s * e * 9.0, r.seed + 3.0), 0) - 0.5;
        v(c * e, r.foot * (0.42 * y * (0.5 + wild) + if j == 4 { 0.0 } else { 0.07 * lump }), s * e)
    })
    .laid(|p| [p.x, -p.z])
    .facing(Y)
}

pub(crate) fn rock(r: &Rock, mat: &dyn Fn(&str) -> Result<Mat, String>) -> Result<Geo, String> {
    let m = mat(&r.m)?;
    let or = |s: &str| if s.is_empty() { Ok(m) } else { mat(s) };
    let (moss, top) = (or(&r.m2)?, or(&r.m3)?);
    if r.size[0] <= 0.0 || r.size[2] <= 0.0 {
        return Err("a stone needs a size".into());
    }
    let soft = |a: f64, b: f64| mix(a, b, r.round.clamp(0.0, 1.0));
    let (g, angle) = match r.i.as_str() {
        "boulder" => (stone(r, m), 75.0),
        "pebble" => (stone(r, m), 85.0),
        "lump" => (stone(r, m), 55.0),
        "block" => (stone(r, m), soft(26.0, 50.0)),
        "layers" => (layered(r, m), 34.0),
        "columns" => (columns(r, m), 36.0),
        "cliff" => (cliff(r, m, top), soft(26.0, 50.0)),
        "arch" => (arch(r, m), 50.0),
        "heap" => {
            let under = if r.m3.is_empty() { None } else { Some(top) };
            return Ok(heap(r, m, under).turned(r.rot).at(V::of(r.at)));
        }
        o => return Err(format!("there is no stone of the kind {o}")),
    };
    // It leans before it is cut off at the ground.
    let mut g = g.turned(r.rot);
    let seen: Vec<bool> =
        g.q.iter().map(|q| q.iter().any(|k| g.p[*k as usize].y > -r.sink + 1e-6)).collect();
    g.keep(|k| seen[k]);
    g.p.iter_mut().for_each(|p| p.y = p.y.max(-r.sink));
    let more = [
        (r.moss > 0.0 && !r.m2.is_empty()).then(|| mossy(&g, r, moss).shaded(80.0)),
        (r.foot > 0.0 && !r.m3.is_empty()).then(|| earth(&g, r, top).shaded(80.0)),
    ];
    let mut g = g.shaded(angle);
    more.into_iter().flatten().filter(|o| !o.q.is_empty()).for_each(|o| g.add(o));
    Ok(g.at(V::of(r.at)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_stone_is_made_of_sound_quads() {
        for i in
            ["boulder", "block", "lump", "pebble", "layers", "columns", "cliff", "arch", "heap"]
        {
            let r = Rock {
                i: i.into(),
                size: [2.0, 1.4, 1.6],
                layer: 0.3,
                moss: 0.6,
                ..Rock::default()
            };
            let g = rock(&r, &|_| Ok(Mat::Trim)).unwrap();
            assert!(g.q.len() > 100, "{i}: {}", g.q.len());
            assert_eq!(g.n.len(), g.p.len(), "{i}");
            for p in &g.p {
                assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite(), "{i}");
                assert!(
                    p.x.abs() < 1.6 && p.y > -1.2 && p.y < 2.2 && p.z.abs() < 2.4,
                    "{i}: {p:?}"
                );
            }
        }
    }

    #[test]
    fn a_wall_of_rock_joins_the_next_one() {
        let r = Rock { i: "cliff".into(), size: [6.0, 4.0, 2.0], layer: 0.5, ..Rock::default() };
        let g = cliff(&r, Mat::Trim, Mat::Trim);
        let end =
            |x: f64| -> Vec<V> { g.p.iter().filter(|p| (p.x - x).abs() < 1e-9).copied().collect() };
        let (a, b) = (end(-3.0), end(3.0));
        assert!(a.len() > 20 && a.len() == b.len());
        for (p, q) in a.iter().zip(&b) {
            assert!((p.y - q.y).abs() < 1e-6 && (p.z - q.z).abs() < 1e-6, "{p:?} {q:?}");
        }
    }
}
