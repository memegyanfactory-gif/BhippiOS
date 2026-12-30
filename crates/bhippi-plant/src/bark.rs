//! Bark: ridges, plates, rings, marks and patches on a square that repeats
//! without a seam, with its colour, its roughness and its relief.

use crate::math::*;
use crate::pic::{Picture, rows};
use crate::spec::{BarkSpec, hex};

#[derive(Clone, Copy, Default)]
struct Px {
    h: f64,
    c: [f64; 3],
    r: f64,
}

pub struct Bark {
    pub color: Vec<u8>,
    /// Green roughness.
    pub rough: Vec<u8>,
    pub normal: Vec<u8>,
}

fn blend(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| mix(a[i], b[i], t))
}

/// Noise of a true size on a tile `wide` metres large, 0 to 1.
fn soft(x: f64, y: f64, wide: f64, sx: f64, sy: f64, seed: i64) -> f64 {
    let (nx, ny) = ((wide / sx).round().max(1.0), (wide / sy).round().max(1.0));
    let one = |k: f64, s: i64| {
        noise(x / wide * nx * k, y / wide * ny * k, (nx * k) as i64, (ny * k) as i64, seed * 13 + s)
    };
    one(1.0, 0) * 0.57 + one(2.0, 1) * 0.28 + one(4.0, 2) * 0.15
}

/// The two nearest of points spread over a grid: how far the line between
/// them is, in metres, and the nearest one's own number.
fn cells(x: f64, y: f64, wide: f64, size: [f64; 2], seed: i64) -> (f64, f64, V) {
    let n = size.map(|s| (wide / s).round().max(1.0));
    let (u, w) = (x / wide * n[0], y / wide * n[1]);
    let (fx, fy) = (u.floor(), w.floor());
    let mut best = [(f64::MAX, V::default(), 0.0); 2];
    for j in -2..=2i64 {
        for i in -2..=2i64 {
            let (cx, cy) = (fx as i64 + i, fy as i64 + j);
            let (kx, ky) = (cx.rem_euclid(n[0] as i64), cy.rem_euclid(n[1] as i64));
            let px = cx as f64 + 0.10 + 0.80 * hash(kx, ky, seed);
            let py = cy as f64 + 0.05 + 0.90 * hash(kx, ky, seed + 1);
            let d = v(px - u, py - w, 0.0);
            let far = d.dot(d);
            let me = (far, d, hash(kx, ky, seed + 2));
            if far < best[0].0 {
                best = [me, best[0]];
            } else if far < best[1].0 {
                best[1] = me;
            }
        }
    }
    let mid = (best[0].1 + best[1].1) * 0.5;
    let way = (best[1].1 - best[0].1).unit();
    let steep = v(way.x * n[0], way.y * n[1], 0.0).len() / wide;
    (mid.dot(way).max(0.0) / steep, best[0].2, best[0].1)
}

struct Tones {
    color: [f64; 3],
    second: [f64; 3],
    crack: [f64; 3],
    marks: [f64; 3],
    moss: [f64; 3],
    peel: Vec<[f64; 3]>,
}

fn place(b: &BarkSpec, t: &Tones, x: f64, y: f64) -> Px {
    let w = b.wide;
    let mut h = 0.0;
    let tone = soft(x, y, w, w * 0.22, w * 0.30, 1);
    let grain = soft(x, y, w, 0.010, 0.030, 2);
    let mut c =
        blend(t.color, t.second, smooth(0.30, 0.70, tone) * 0.8 + (grain - 0.5) * 0.5 * b.grain);
    let mut rough = b.rough;
    let mut crack = 0.0;
    if b.plates[0] > 0.0 {
        // Ridges wander, and meet again.
        let far = b.wander;
        let size = [b.plates[0] * 4.0, b.plates[1] * 1.2];
        let wx = (soft(x, y, w, size[0], size[1], 5) - 0.5) * far * 2.0
            + (soft(x, y, w, b.plates[0] * 1.2, b.plates[1] * 0.4, 6) - 0.5) * far * 0.8;
        let wy = (soft(x, y, w, size[0], size[1], 7) - 0.5) * far * 2.0;
        let (edge, own, d) = cells(x + wx, y + wy, w, b.plates, 11);
        let rag = soft(x, y, w, b.plates[0] * 0.30, b.plates[1] * 0.10, 8) - 0.5;
        let half = b.crack * b.plates[0] * 0.60;
        let plate = smooth(0.0, half, edge + rag * half * 0.9);
        let tops = plate.powf(0.75) * (0.80 + 0.40 * own);
        h += b.deep * tops;
        crack = 1.0 - smooth(0.02, 0.62, plate);
        if b.cross > 0.0 {
            let n = [b.plates[0] * 0.9, b.plates[1] * 0.28];
            let (e, k, _) = cells(x + wx * 1.4, y + wy, w, n, 23);
            let cut = (1.0 - smooth(0.0, n[0] * 0.10, e)) * b.cross * smooth(0.25, 0.6, k);
            h -= b.deep * 0.55 * cut * plate;
            crack = crack.max(cut * 0.6);
        }
        if b.flakes > 0.0 {
            // Thin sheets, one over the other.
            let q = (own * 3.0
                + d.y * 0.9
                + soft(x, y, w, b.plates[0] * 0.6, b.plates[1] * 0.5, 9) * 3.0)
                * 1.3;
            let sheet = q - q.floor();
            h += b.deep * 0.35 * b.flakes * (1.0 - sheet);
            c = blend(c, t.second, b.flakes * 0.7 * smooth(0.75, 1.0, sheet));
            let own = hash(q.floor() as i64, (own * 999.0) as i64, 4);
            c = c.map(|c| c * (1.0 + b.flakes * 0.35 * (own - 0.5)));
        }
        c = c.map(|c| c * (0.82 + 0.36 * own));
    }
    if b.peel[0] > 0.0 && !t.peel.is_empty() {
        let s = b.peel[0];
        let wx = (soft(x, y, w, s * 0.8, s * 1.0, 31) - 0.5) * s * 1.1;
        let wy = (soft(x, y, w, s * 0.8, s * 1.0, 32) - 0.5) * s * 1.3;
        let (edge, own, _) = cells(x + wx, y + wy, w, [s, s * 1.6], 33);
        if own < b.peel[1] {
            let k = (own / b.peel[1] * t.peel.len() as f64) as usize;
            let bare = t.peel[k.min(t.peel.len() - 1)].map(|c| c * (0.92 + 0.16 * grain));
            let on = smooth(0.0, 0.006, edge);
            c = blend(c, bare, on);
            h = mix(h, -0.0025 - 0.0015 * own, on);
            crack *= 1.0 - on;
            rough = mix(rough, rough - 0.22, on);
        }
    }
    if b.fibre > 0.0 {
        let f = soft(x, y, w, 0.006, 0.16, 41);
        h += (f - 0.5) * 0.004 * b.fibre;
        c = c.map(|c| c * (1.0 + (f - 0.5) * 0.9 * b.fibre));
    }
    if b.rings[0] > 0.0 {
        let n = (b.rings[0] * w).round().max(1.0);
        let q = y / w * n + (soft(x, y, w, w * 0.4, w * 0.4, 43) - 0.5) * 0.7;
        let d = (q - q.round()).abs();
        let step = 1.0 - smooth(0.0, 0.16, d);
        h -= step * b.rings[1];
        c = blend(c, t.crack, step * 0.38);
    }
    if b.marks[0] > 0.0 {
        // Lenticels: short lines across, pores of the bark.
        let [n, long, high, clear] = b.marks;
        let across = (w / (long * 2.2)).round().max(1.0);
        let up = (n * w).round().max(1.0);
        for lay in 0..2i64 {
            let v0 = y / w * up + lay as f64 * 0.5;
            let row = v0.floor();
            let u0 = x / w * across + hash(row as i64 % up as i64, lay, 50);
            let k = u0.floor();
            let id = (
                (k as i64).rem_euclid(across as i64),
                (row as i64).rem_euclid(up as i64) + lay * 977,
            );
            let own = hash(id.0, id.1, 51);
            let dx = (u0 - k - 0.5) / (0.18 + 0.30 * own);
            let thick = high * n * (0.4 + 1.0 * hash(id.0, id.1, 52));
            let dy = (v0 - row - 0.5) / thick.max(1e-3);
            let ends = (1.0 - dx * dx).max(0.0).sqrt();
            let on = if hash(id.0, id.1, 53) < 0.72 {
                smooth(1.0, 0.55, dy.abs() / ends.max(1e-3))
            } else {
                0.0
            };
            c = blend(c, t.marks, on * clear);
            h += 0.0011 * on * clear;
            rough = mix(rough, 0.92, on * clear);
        }
    }
    c = blend(c, t.crack, crack * 0.92);
    if b.moss > 0.0 {
        let m = soft(x, y, w, w * 0.30, w * 0.45, 61);
        let fine = soft(x, y, w, 0.012, 0.012, 62);
        let on = smooth(0.62 - 0.35 * b.moss, 0.86 - 0.25 * b.moss, m + (fine - 0.5) * 0.5)
            * b.moss.min(1.0);
        c = blend(c, t.moss.map(|c| c * (0.6 + 0.8 * fine)), on * 0.85);
        h += 0.002 * on * fine;
    }
    h += (grain - 0.5) * 0.0022 * b.grain;
    Px { h, c, r: rough + 0.10 * (tone - 0.5) }
}

pub fn draw(b: &BarkSpec, size: usize) -> Result<Bark, String> {
    let peel: Result<Vec<_>, _> = b.peel_colors.iter().map(|c| hex(c)).collect();
    let t = Tones {
        color: hex(&b.color)?,
        second: hex(&b.second)?,
        crack: hex(&b.crack_color)?,
        marks: hex(&b.marks_color)?,
        moss: hex(&b.moss_color)?,
        peel: peel?,
    };
    let step = b.wide / size as f64;
    let mut all = vec![Px::default(); size * size];
    rows(&mut all, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            // The picture's top is up on the tree.
            *o = place(b, &t, (x as f64 + 0.5) * step, (size as f64 - y as f64 - 0.5) * step);
        }
    });
    let mut color = Picture::new(size, size);
    let mut rough = Picture::new(size, size);
    let mut normal = Picture::new(size, size);
    let at = |x: i64, y: i64| {
        let n = size as i64;
        all[(y.rem_euclid(n) * n + x.rem_euclid(n)) as usize].h
    };
    rows(&mut color.px, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let p = all[y * size + x];
            // What lies deep between others gets less light.
            let r = (0.012 / step) as i64;
            let (x, y) = (x as i64, y as i64);
            let mut around = 0.0;
            for (i, j) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                around += at(x + i * r, y + j * r) + at(x + i * r / 3, y + j * r / 3);
            }
            let deep = ((around / 16.0 - p.h) / (b.deep * 0.8 + 0.002)).clamp(0.0, 1.0);
            *o = p.c.map(|c| (c * (1.0 - 0.55 * deep)) as f32);
        }
    });
    rows(&mut rough.px, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = [1.0, all[y * size + x].r.clamp(0.05, 1.0) as f32, 0.0];
        }
    });
    rows(&mut normal.px, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (x, y) = (x as i64, y as i64);
            let dx = (at(x + 1, y) - at(x - 1, y)) / (2.0 * step);
            let dy = (at(x, y - 1) - at(x, y + 1)) / (2.0 * step);
            let k = 1.0 / (1.0 + (dx * dx + dy * dy).sqrt() / 3.0);
            let n = v(-dx * k, -dy * k, 1.0).unit();
            *o = [n.x, n.y, n.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    Ok(Bark {
        color: color.jpeg(true, 88)?,
        rough: rough.half().jpeg(false, 84)?,
        normal: normal.jpeg(false, 90)?,
    })
}
