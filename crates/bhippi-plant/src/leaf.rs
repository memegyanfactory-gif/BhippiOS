//! Leaves: a blade of a few quads cut to the outline of its kind, folded
//! along its midrib and bent, and one small picture with its veins in the
//! colours of the four seasons.

use std::collections::HashMap;

use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::pic::{Picture, rows};
use crate::spec::*;

/// The seasons as rows of the picture, from its top.
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "late"];
/// Leaves of different looks in each row.
///
/// 0 is young; 1 to 5 go from the sunny side to the old and shady; 6 turns
/// yellow from its rim; 7 was eaten.
pub const LOOKS: usize = 8;

/// Which look a leaf has: `light` from 0 (sun) to 1 (shade), whether it is one
/// of the last on its shoot, and its own number.
pub fn look(light: f64, last: bool, own: f64) -> usize {
    let n = (own * 61.0).fract();
    match () {
        () if n < 0.035 => 6,
        () if n < 0.075 => 7,
        () if last && n > 0.45 => 0,
        () => 1 + ((light.clamp(0.0, 0.999)) * 5.0) as usize,
    }
}
/// Of a cell of the picture, what the blade fills.
const FILL: f64 = 0.92;

/// One blade of length 1: its foot at the origin, its tip along y, its upper
/// side to +z.
#[derive(Clone, Debug, Default)]
pub struct Blade {
    p: Vec<V>,
    n: Vec<V>,
    /// Across and along, from 0 to 1.
    uv: Vec<P2>,
    q: Vec<[u32; 4]>,
    /// Looks beside one another on its picture; 0: those of a leaf.
    pub looks: usize,
}

/// The widest its outline gets.
pub fn width(l: &LeafSpec) -> f64 {
    let all = l.half.iter().chain(&l.whole).flatten();
    all.fold(0.05f64, |a, p| a.max(p[0].abs())) * 2.0
}

pub fn blade(l: &LeafSpec, fold: f64, curl: f64) -> Blade {
    let wide = width(l);
    let one = [[0.0, 0.0, 0.0, 1.0]];
    let parts: &[[f64; 4]] = if l.parts.is_empty() { &one } else { &l.parts };
    let mut b = Blade::default();
    let (fold_s, fold_c) = fold.to_radians().sin_cos();
    let stalk = l.stalk[0];
    let bend = curl.to_radians();
    // Its rim goes up and down a little, each time another way.
    let wavy = if l.veins == "line" || l.petal { 0.0 } else { 0.045 };
    let wave = |x: f64, y: f64| {
        let side = if x < 0.0 { 2.1 } else { 0.0 };
        wavy * (x.abs() / wide * 2.0).powi(2) * (y * 8.0 + fold * 1.9 + side).sin()
    };
    // From the flat leaf to the bent one: y runs along an arc.
    let bent = |x: f64, y: f64, z: f64| {
        let a = bend * y;
        let (s, c) = a.sin_cos();
        let (dy, dz) = if bend.abs() < 1e-4 { (y, 0.0) } else { (s / bend, (c - 1.0) / bend) };
        v(x, dy + z * s + stalk, dz + z * c)
    };
    for part in parts {
        let mut seen: HashMap<(i64, i64), u32> = HashMap::new();
        let (s, c) = (-part[2]).to_radians().sin_cos();
        let size = part[3];
        let mut quad = |b: &mut Blade, q: [P2; 4]| {
            let ids = q.map(|[x, y]| {
                let key = ((x * 1e4).round() as i64, (y * 1e4).round() as i64);
                *seen.entry(key).or_insert_with(|| {
                    let (fx, fz) = (x * fold_c * size, (x.abs() * fold_s + wave(x, y)) * size);
                    let y0 = y * size;
                    let at = [part[0] + fx * c - y0 * s, part[1] + fx * s + y0 * c];
                    b.p.push(bent(at[0], at[1], fz));
                    b.n.push(V::default());
                    b.uv.push([0.5 + x / wide * FILL, 0.5 + (y - 0.5) * FILL]);
                    b.p.len() as u32 - 1
                })
            });
            b.q.push(ids);
        };
        for q in &l.half {
            quad(&mut b, *q);
            // The other half, turned so that it looks up as well.
            let m = q.map(|[x, y]| [-x, y]);
            quad(&mut b, [m[1], m[0], m[3], m[2]]);
        }
        for q in &l.whole {
            quad(&mut b, *q);
        }
    }
    if stalk > 0.0 {
        let w = l.stalk[1] / 2.0;
        let at = b.p.len() as u32;
        let end = if l.parts.is_empty() {
            0.02
        } else {
            l.parts.iter().fold(0.0, |a: f64, p| a.max(p[1]))
        };
        for (x, y) in [(-w, 0.0), (w, 0.0)] {
            b.p.push(v(x, y, 0.0));
            b.n.push(V::default());
            b.uv.push([0.5 + x / wide * 0.2, 0.05]);
        }
        for (x, y) in [(w, end), (-w, end)] {
            b.p.push(bent(x, y, 0.0));
            b.n.push(V::default());
            b.uv.push([0.5 + x / wide * 0.2, 0.12]);
        }
        b.q.push([at, at + 1, at + 2, at + 3]);
    }
    for q in &b.q {
        let [a, c, d, e] = q.map(|i| b.p[i as usize]);
        let n = (d - a).cross(e - c);
        for i in q {
            b.n[*i as usize] += n;
        }
    }
    // Counter-clockwise from above, whichever way its outline was written.
    for k in 0..b.q.len() {
        let [a, c, d, e] = b.q[k].map(|i| b.p[i as usize]);
        if (d - a).cross(e - c).z < 0.0 {
            let [a, c, d, e] = b.q[k];
            b.q[k] = [a, e, d, c];
        }
    }
    b.n = vec![V::default(); b.p.len()];
    for q in &b.q {
        let [a, c, d, e] = q.map(|i| b.p[i as usize]);
        let n = (d - a).cross(e - c);
        q.iter().for_each(|i| b.n[*i as usize] += n);
    }
    b.n.iter_mut().for_each(|n| *n = n.unit());
    b
}

/// Where a leaf stands: its foot, the way to its tip, the way its upper side
/// looks (across `way`), its length.
#[derive(Clone, Copy, Debug)]
pub struct Stand {
    pub at: V,
    pub way: V,
    pub up: V,
    pub size: f64,
}

impl Blade {
    /// One quad that bears a picture of the whole leaf: half its width, and
    /// from where to where along it.
    pub fn card(x: f64, y: P2, fill: f64) -> Blade {
        let k = fill * 0.5;
        Blade {
            p: vec![v(-x, y[0], 0.0), v(x, y[0], 0.0), v(x, y[1], 0.0), v(-x, y[1], 0.0)],
            n: vec![v(0.0, 0.0, 1.0); 4],
            uv: vec![
                [0.5 - k, 0.5 - k],
                [0.5 + k, 0.5 - k],
                [0.5 + k, 0.5 + k],
                [0.5 - k, 0.5 + k],
            ],
            q: vec![[0, 1, 2, 3]],
            looks: crate::spray::LOOKS,
        }
    }

    /// Puts one on a plant. `look` is its column, `row` its season; `round`
    /// bends its light towards `out`, as a crown's leaves look together.
    #[allow(clippy::too_many_arguments)]
    pub fn put(
        &self,
        to: &mut Mesh,
        s: &Stand,
        look: usize,
        row: usize,
        sway: Sway,
        out: V,
        round: f64,
    ) {
        let base = to.p.len() as u32;
        let side = s.way.cross(s.up);
        let looks = if self.looks > 0 { self.looks } else { LOOKS };
        let (nx, ny) = (looks as f64, SEASONS.len() as f64);
        for ((p, n), uv) in self.p.iter().zip(&self.n).zip(&self.uv) {
            let at = s.at + (side * p.x + s.way * p.y + s.up * p.z) * s.size;
            let n = (side * n.x + s.way * n.y + s.up * n.z).unit();
            let n = n.lerp(out, round).unit();
            let t = [(look as f64 + uv[0]) / nx, (row as f64 + 1.0 - uv[1]) / ny];
            to.point(at, n, t, Sway { leaf: p.y.clamp(0.0, 1.0), ..sway });
        }
        to.q.extend(self.q.iter().map(|q| q.map(|i| i + base)));
    }
}

/// How near a place is to a vein: 1 on it. x is across from the midrib, y
/// along, both as shares of the leaf's length.
fn vein(l: &LeafSpec, x: f64, y: f64) -> (f64, f64) {
    let ax = x.abs();
    match l.veins.as_str() {
        "line" => {
            let mid = 1.0 - smooth(0.004, 0.012, ax);
            let k = (ax / width(l) * 2.0 * l.vein_n).fract();
            let d = (k - 0.5).abs() * 2.0;
            (mid, 0.6 * smooth(0.6, 1.0, d))
        }
        "hand" => {
            // From one point near the foot to every lobe.
            let (dx, dy) = (ax, y - 0.02);
            let a = dx.atan2(dy).to_degrees();
            let far = (dx * dx + dy * dy).sqrt();
            let n = l.vein_n.max(1.0);
            let k = (a / l.vein_angle).round().clamp(0.0, ((n - 1.0) / 2.0).floor());
            let off = ((a - k * l.vein_angle).to_radians()).sin().abs() * far;
            let main = 1.0 - smooth(0.006, 0.022 * (1.15 - far).max(0.3), off);
            // Side veins leave each of them.
            let q = (far - off * 1.2) * 11.0;
            let d = (q - q.round()).abs() / 11.0;
            (main, (1.0 - smooth(0.0015, 0.007, d)) * 0.7)
        }
        _ => {
            let mid = 1.0 - smooth(0.007, 0.026 * (1.25 - y).max(0.25), ax);
            let slope = 1.0 / l.vein_angle.to_radians().tan();
            let q = (y - ax * slope * (1.0 - ax * 0.35)) * l.vein_n * 1.12;
            let d = (q - q.round()).abs() / l.vein_n;
            let side = 1.0 - smooth(0.0016, 0.0075, d);
            // Third ones across, fine.
            let t = ((ax * 3.1 + y * 0.6) * l.vein_n * 3.4).fract();
            let fine = smooth(0.86, 1.0, (t - 0.5).abs() * 2.0) * 0.22;
            (mid, side.max(fine))
        }
    }
}

/// The two pictures of a leaf: its colours and its relief.
pub fn pictures(l: &LeafSpec, cell: usize) -> Result<[Picture; 2], String> {
    let wide = width(l);
    let (w, h) = (cell * LOOKS, cell * SEASONS.len());
    let two = |c: &[String; 2]| -> Result<[[f64; 3]; 2], String> { Ok([hex(&c[0])?, hex(&c[1])?]) };
    let colors = [two(&l.spring)?, two(&l.summer)?, two(&l.autumn)?, two(&l.late)?];
    let pale = hex(&l.vein)?;
    let foot = if l.foot.is_empty() { None } else { Some(hex(&l.foot)?) };
    // Half its width at each height.
    let edges: Vec<f64> = (0..64)
        .map(|k| {
            let y = (k as f64 + 0.5) / 64.0;
            let mut far = 0.0f64;
            for q in l.half.iter().chain(&l.whole) {
                for i in 0..4 {
                    let (a, b) = (q[i], q[(i + 1) % 4]);
                    if (a[1] - y) * (b[1] - y) <= 0.0 && (a[1] - b[1]).abs() > 1e-9 {
                        far = far.max(mix(a[0], b[0], (y - a[1]) / (b[1] - a[1])).abs());
                    }
                }
            }
            far
        })
        .collect();
    let place = |x: usize, y: usize| {
        let (cx, cy) = (x / cell, y / cell);
        let u = ((x % cell) as f64 + 0.5) / cell as f64;
        let t = 1.0 - ((y % cell) as f64 + 0.5) / cell as f64;
        (cx, cy, (u - 0.5) / FILL * wide, (t - 0.5) / FILL + 0.5)
    };
    let mut color = Picture::new(w, h);
    rows(&mut color.px, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (look, season, px, py) = place(x, y);
            let own = hash(look as i64, season as i64, 3);
            let seed = (look * 7 + season * 31) as i64;
            let blot = noise(px * 9.0 + 40.0, py * 7.0 + 9.0, 999, 999, seed);
            let fine = noise(px * 60.0 + 90.0, py * 60.0 + 90.0, 999, 999, seed + 1);
            let [a, b] = colors[season];
            let green = !l.petal && season < 2;
            let step = [0.0, 0.10, 0.30, 0.55, 0.80, 1.0, 0.45, 0.65][look];
            let t = (step * if green { 1.0 } else { 0.75 } + (blot - 0.5) * 0.55 + own * 0.1)
                .clamp(0.0, 1.0);
            let k =
                if green { [1.34, 1.12, 0.98, 0.86, 0.73, 0.60, 0.95, 0.84][look] } else { 1.0 };
            let hue = match look {
                0 if green => [1.10, 1.04, 0.80],
                5 if green => [0.90, 1.00, 1.04],
                _ => [1.0; 3],
            };
            let mut c = [0, 1, 2].map(|i| mix(a[i], b[i], t) * k * hue[i] * (0.90 + 0.20 * fine));
            let (mid, side) = vein(l, px, py);
            let near = (mid * 0.85).max(side * 0.42);
            let mut rib = pale;
            if season >= 2 {
                // Green stays longest beside the veins; brown comes from the rim.
                let green = colors[1][0];
                let stay = if season == 2 { 0.35 * (1.0 - own) } else { 0.0 };
                rib = [0, 1, 2].map(|i| mix(a[i] * 1.12, green[i], stay));
                let rim = smooth(
                    0.30,
                    0.52,
                    px.abs() / wide + (blot - 0.5) * 0.35 + (py - 0.5).abs() * 0.12,
                );
                let brown = [0.13, 0.062, 0.022];
                let how = rim * if season == 3 { 0.85 } else { 0.30 };
                c = [0, 1, 2].map(|i| mix(c[i], brown[i], how));
            }
            if green {
                rib = rib.map(|c| c * k.sqrt());
            }
            let mut c = [0, 1, 2].map(|i| mix(c[i], rib[i], near));
            if green && look == 6 {
                // It dies from its rim: yellow, then brown.
                let edge = edges[((py.clamp(0.0, 0.999)) * edges.len() as f64) as usize].max(0.02);
                let far = px.abs() / edge + (blot - 0.5) * 0.7 + (py - 0.5) * 0.3;
                let (yellow, brown) = ([0.40, 0.29, 0.045], [0.15, 0.062, 0.022]);
                c = [0, 1, 2].map(|i| mix(c[i], yellow[i], 0.85 * smooth(0.35, 0.80, far)));
                c = [0, 1, 2].map(|i| mix(c[i], brown[i], 0.9 * smooth(0.82, 1.02, far)));
            }
            if let Some(foot) = foot {
                let on = smooth(0.42, 0.10, py + 0.10 * (blot - 0.5));
                c = [0, 1, 2].map(|i| mix(c[i], foot[i], on));
            }
            // A few spots where something ate or fell.
            let spot = noise(px * 26.0 + 9.0, py * 23.0 + 5.0, 999, 999, seed + 5);
            if green && look == 7 {
                // Holes with a brown rim.
                let n = spot * 0.75 + fine * 0.25;
                let brown = [0.17, 0.085, 0.030];
                c = [0, 1, 2].map(|i| mix(c[i], brown[i], 0.8 * smooth(0.60, 0.68, n)));
                c = c.map(|c| c * (1.0 - 0.93 * smooth(0.68, 0.71, n)));
            }
            let k = 1.0 - 0.45 * smooth(0.86, 0.93, spot) * if look == 4 { 1.0 } else { 0.4 };
            *o = c.map(|c| (c * k) as f32);
        }
    });
    let mut normal = Picture::new(w, h);
    rows(&mut normal.px, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (_, _, px, py) = place(x, y);
            let e = 1.0 / cell as f64;
            let high = |x: f64, y: f64| {
                let (m, s) = vein(l, x, y);
                -(m * 0.019).max(s * 0.0100)
            };
            let dx = (high(px + e * wide, py) - high(px - e * wide, py)) / (2.0 * e * wide);
            let dy = (high(px, py + e) - high(px, py - e)) / (2.0 * e);
            let n = v(-dx, -dy, 1.0).unit();
            *o = [n.x, n.y, n.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    Ok([color, normal])
}
