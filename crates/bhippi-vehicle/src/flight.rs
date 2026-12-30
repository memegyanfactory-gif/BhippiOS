//! What an aircraft's screens and dials show, drawn by code into one
//! picture (the material `avionics`).

use crate::bake::png;
use crate::font;
use crate::math::*;

/// The measures the places below are given in; the picture is twice as fine.
pub(crate) const WIDE: f64 = 1024.0;
pub(crate) const HIGH: f64 = 768.0;
pub(crate) const FINE: f64 = 2.0;

pub(crate) const PFD: [f64; 4] = [0.0, 0.0, 256.0, 256.0];
pub(crate) const ND: [f64; 4] = [256.0, 0.0, 256.0, 256.0];
pub(crate) const RADAR: [f64; 4] = [512.0, 0.0, 256.0, 256.0];
pub(crate) const STORES: [f64; 4] = [768.0, 0.0, 256.0, 256.0];
pub(crate) const ENGINE: [f64; 4] = [0.0, 256.0, 256.0, 256.0];
pub(crate) const SYSTEM: [f64; 4] = [256.0, 256.0, 256.0, 256.0];
pub(crate) const TERRAIN: [f64; 4] = [512.0, 256.0, 256.0, 256.0];
/// Four panels of labels, one below the other.
pub(crate) const LABELS: [f64; 4] = [768.0, 256.0, 256.0, 256.0];
const DIALS: [f64; 4] = [0.0, 512.0, 1024.0, 256.0];

/// The round instruments in the order they lie in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dial {
    Speed,
    Horizon,
    Height,
    Turn,
    Heading,
    Climb,
    Revs,
    Boost,
    Oil,
    Fuel,
    Heat,
    Amps,
    Clock,
    Load,
    Beacon,
    Trim,
}

/// Where a round instrument lies in the picture.
pub(crate) fn dial(d: Dial) -> [f64; 4] {
    let k = d as usize;
    [DIALS[0] + 128.0 * (k % 8) as f64, DIALS[1] + 128.0 * (k / 8) as f64, 128.0, 128.0]
}

/// One of the four label panels.
pub(crate) fn labels(k: usize) -> [f64; 4] {
    [LABELS[0], LABELS[1] + 64.0 * (k % 4) as f64, 256.0, 64.0]
}

type Rgb = [f64; 3];
const WHITE: Rgb = [0.92, 0.94, 0.95];
const GREY: Rgb = [0.42, 0.45, 0.48];
const GREEN: Rgb = [0.16, 0.92, 0.36];
const CYAN: Rgb = [0.20, 0.82, 0.95];
const AMBER: Rgb = [0.98, 0.62, 0.08];
const YELLOW: Rgb = [0.98, 0.86, 0.12];
const PINK: Rgb = [0.95, 0.22, 0.85];
const RED: Rgb = [0.95, 0.10, 0.08];
const BLACK: Rgb = [0.006, 0.007, 0.009];

pub(crate) struct Paper {
    pub px: Vec<Rgb>,
    /// Nothing is drawn outside of this.
    pub clip: [f64; 4],
}

impl Paper {
    pub fn new() -> Paper {
        Paper::tall(HIGH)
    }
    pub fn tall(high: f64) -> Paper {
        let n = (WIDE * FINE * high * FINE) as usize;
        Paper { px: vec![BLACK; n], clip: [0.0, 0.0, WIDE, high] }
    }
    pub fn put(&mut self, r: [f64; 4], f: impl Fn(f64, f64) -> (Rgb, f64)) {
        let c = self.clip;
        let (x0, y0) = (r[0].max(c[0]), r[1].max(c[1]));
        let (x1, y1) = ((r[0] + r[2]).min(c[0] + c[2]), (r[1] + r[3]).min(c[1] + c[3]));
        let wide = (WIDE * FINE) as usize;
        for y in (y0 * FINE).floor().max(0.0) as usize..(y1 * FINE).ceil().max(0.0) as usize {
            for x in (x0 * FINE).floor().max(0.0) as usize..(x1 * FINE).ceil().max(0.0) as usize {
                let (c, a) = f((x as f64 + 0.5) / FINE, (y as f64 + 0.5) / FINE);
                let a = a.clamp(0.0, 1.0);
                if a > 0.0 {
                    let p = &mut self.px[y * wide + x];
                    for k in 0..3 {
                        p[k] = mix(p[k], c[k], a);
                    }
                }
            }
        }
    }
    pub fn fill(&mut self, r: [f64; 4], c: Rgb) {
        self.put(r, |_, _| (c, 1.0));
    }
    pub fn slab(&mut self, r: [f64; 4], round: f64, c: Rgb) {
        self.put(r, |x, y| {
            let (hx, hy) = (r[2] / 2.0 - round, r[3] / 2.0 - round);
            let dx = ((x - r[0] - r[2] / 2.0).abs() - hx).max(0.0);
            let dy = ((y - r[1] - r[3] / 2.0).abs() - hy).max(0.0);
            (c, (round - dx.hypot(dy)) * FINE + 0.5)
        });
    }
    pub fn frame(&mut self, r: [f64; 4], w: f64, c: Rgb) {
        let [x, y, a, b] = r;
        self.line(&[[x, y], [x + a, y], [x + a, y + b], [x, y + b], [x, y]], w, c);
    }
    pub fn line(&mut self, p: &[[f64; 2]], w: f64, c: Rgb) {
        for s in p.windows(2) {
            let (a, b) = (s[0], s[1]);
            let r = [
                a[0].min(b[0]) - w,
                a[1].min(b[1]) - w,
                (a[0] - b[0]).abs() + w * 2.0,
                (a[1] - b[1]).abs() + w * 2.0,
            ];
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).max(1e-9);
            self.put(r, |x, y| {
                let t = (((x - a[0]) * d[0] + (y - a[1]) * d[1]) / l).clamp(0.0, 1.0);
                let far = (x - a[0] - d[0] * t).hypot(y - a[1] - d[1] * t);
                (c, (w / 2.0 - far) * FINE + 0.5)
            });
        }
    }
    pub fn ring(&mut self, at: [f64; 2], r: [f64; 2], a: [f64; 2], c: Rgb) {
        let b = r[1] + 1.0;
        self.put([at[0] - b, at[1] - b, b * 2.0, b * 2.0], |x, y| {
            let (dx, dy) = (x - at[0], y - at[1]);
            let d = dx.hypot(dy);
            let turn = dx.atan2(-dy).to_degrees();
            let hit = (turn >= a[0] && turn <= a[1]) || (turn + 360.0 <= a[1]);
            let k = ((d - r[0]).min(r[1] - d) * FINE + 0.5).clamp(0.0, 1.0);
            (c, if hit { k } else { 0.0 })
        });
    }
    /// `x` is its middle, or where it starts when `left`.
    pub fn text(&mut self, s: &str, x: f64, y: f64, high: f64, c: Rgb, left: bool) {
        let (lines, long) = font::lines(s, 0.0);
        let x = if left { x } else { x - long * high / 2.0 };
        let thick = (high * 0.15).max(0.8);
        let w = thick / 2.0 / high;
        let r = [x - thick, y - high - thick, long * high + thick * 3.0, high + thick * 2.0];
        self.put(r, |a, b| {
            let d = font::away(&lines, [(a - x) / high, (y - b) / high]);
            (c, (w - d) * high * FINE + 0.5)
        });
    }
}

pub(crate) fn spot(at: [f64; 2], r: f64, deg: f64) -> [f64; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [at[0] + r * s, at[1] - r * c]
}

/// Sky and ground, a ladder of pitch, the angle of bank.
fn horizon(p: &mut Paper, at: [f64; 2], r: [f64; 2], bank: f64, pitch: f64, step: f64) {
    let (s, c) = bank.to_radians().sin_cos();
    p.put([at[0] - r[0], at[1] - r[1], r[0] * 2.0, r[1] * 2.0], |x, y| {
        let (dx, dy) = (x - at[0], y - at[1] - pitch);
        let h = dy * c - dx * s;
        let line = (0.8 - h.abs()).clamp(0.0, 1.0);
        let deep = (h.abs() / 130.0).min(1.0);
        let base = if h < 0.0 {
            [0.05 + 0.02 * deep, 0.30 - 0.10 * deep, 0.66 - 0.18 * deep]
        } else {
            [0.36 - 0.10 * deep, 0.19 - 0.06 * deep, 0.06]
        };
        ([0, 1, 2].map(|k| mix(base[k], WHITE[k], line)), 1.0)
    });
    for k in [-4i32, -3, -2, -1, 1, 2, 3, 4] {
        let h = f64::from(k) * step;
        let w = if k % 2 == 0 { 24.0 } else { 12.0 } * (step / 17.0);
        let q = |x: f64| [at[0] + x * c - h * s, at[1] + pitch + x * s + h * c];
        p.line(&[q(-w), q(w)], 1.2, WHITE);
        if k % 2 == 0 {
            let t = format!("{}", (k.abs() / 2) * 10);
            for x in [-w - 9.0 * step / 17.0, w + 9.0 * step / 17.0] {
                let o = q(x);
                p.text(&t, o[0], o[1] + 3.0, 6.0 * step / 17.0, WHITE, false);
            }
        }
    }
}

fn pfd(p: &mut Paper) {
    let [x, y, _, _] = PFD;
    p.clip = PFD;
    p.fill(PFD, BLACK);
    let at = [x + 124.0, y + 122.0];
    p.clip = [x + 52.0, y + 34.0, 144.0, 176.0];
    horizon(p, at, [72.0, 88.0], 3.0, 9.0, 17.0);
    for a in [-60.0, -45.0, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 45.0, 60.0f64] {
        let l = if a % 30.0 == 0.0 { 9.0 } else { 5.0 };
        p.line(&[spot(at, 70.0, a), spot(at, 70.0 + l, a)], 1.4, WHITE);
    }
    p.line(
        &[spot(at, 69.0, 3.0), spot(at, 60.0, 0.0), spot(at, 60.0, 6.0), spot(at, 69.0, 3.0)],
        1.4,
        YELLOW,
    );
    p.line(
        &[[at[0] - 46.0, at[1]], [at[0] - 18.0, at[1]], [at[0] - 18.0, at[1] + 7.0]],
        4.0,
        YELLOW,
    );
    p.line(
        &[[at[0] + 46.0, at[1]], [at[0] + 18.0, at[1]], [at[0] + 18.0, at[1] + 7.0]],
        4.0,
        YELLOW,
    );
    p.slab([at[0] - 2.5, at[1] - 2.5, 5.0, 5.0], 1.0, YELLOW);
    p.line(&[[at[0] - 30.0, at[1] + 16.0], [at[0] + 30.0, at[1] + 16.0]], 1.6, PINK);
    p.line(&[[at[0] + 9.0, at[1] - 30.0], [at[0] + 9.0, at[1] + 30.0]], 1.6, PINK);
    p.clip = PFD;
    for (tx, now, step, dir) in [(x + 8.0, 286.0f64, 10.0, 1.0), (x + 200.0, 5480.0, 100.0, -1.0)] {
        let w = 40.0;
        p.clip = [tx, y + 34.0, w, 176.0];
        p.fill([tx, y + 34.0, w, 176.0], [0.10, 0.115, 0.13]);
        let first = (now / step).floor();
        for k in -6..=6 {
            let v = (first + f64::from(k)) * step;
            let q = at[1] - (v - now) / step * 17.0;
            let (a, b) = if dir > 0.0 { (tx + w - 7.0, tx + w) } else { (tx, tx + 7.0) };
            p.line(&[[a, q], [b, q]], 1.3, WHITE);
            if (first + f64::from(k)) as i64 % 2 == 0 {
                let t = format!("{}", v as i64);
                p.text(
                    &t,
                    tx + if dir > 0.0 { 15.0 } else { 23.0 },
                    q + 3.5,
                    if step > 50.0 { 6.0 } else { 7.5 },
                    WHITE,
                    false,
                );
            }
        }
        p.clip = PFD;
        let t = format!("{}", now as i64);
        p.slab([tx - 2.0, at[1] - 9.0, w + 2.0, 18.0], 2.0, BLACK);
        p.frame([tx - 2.0, at[1] - 9.0, w + 2.0, 18.0], 1.2, WHITE);
        p.text(
            &t,
            tx + w / 2.0 - 1.0,
            at[1] + 5.0,
            if step > 50.0 { 9.0 } else { 11.0 },
            GREEN,
            false,
        );
    }
    p.line(&[[x + 247.0, y + 60.0], [x + 247.0, y + 184.0]], 1.0, GREY);
    p.line(&[[x + 243.0, at[1]], [x + 250.0, at[1] - 22.0]], 2.0, GREEN);
    for (k, t) in ["SPD", "LNAV", "VNAV"].iter().enumerate() {
        let q = x + 82.0 + 42.0 * k as f64;
        p.text(t, q, y + 20.0, 9.0, GREEN, false);
        p.line(&[[q + 21.0, y + 8.0], [q + 21.0, y + 24.0]], 1.0, GREY);
    }
    p.text("280", x + 27.0, y + 26.0, 9.0, PINK, false);
    p.text("6000", x + 220.0, y + 26.0, 9.0, PINK, false);
    p.text("1013", x + 220.0, y + 226.0, 9.0, GREEN, false);
    p.text("M.62", x + 27.0, y + 226.0, 9.0, WHITE, false);
    p.clip = [x + 58.0, y + 214.0, 132.0, 42.0];
    let c = [at[0], y + 290.0];
    p.ring(c, [0.0, 72.0], [-180.0, 180.0], [0.10, 0.115, 0.13]);
    for k in -9..=9 {
        let a = f64::from(k) * 5.0 + 2.0;
        let l = if k % 2 == 0 { 8.0 } else { 5.0 };
        p.line(&[spot(c, 72.0, a), spot(c, 72.0 - l, a)], 1.2, WHITE);
        if k % 6 == 0 {
            let q = spot(c, 56.0, a);
            p.text(&format!("{}", 27 + k / 2), q[0], q[1] + 4.0, 8.0, WHITE, false);
        }
    }
    p.line(&[[at[0] - 6.0, y + 214.0], [at[0], y + 221.0], [at[0] + 6.0, y + 214.0]], 2.0, WHITE);
}

fn nd(p: &mut Paper) {
    let [x, y, _, _] = ND;
    p.clip = ND;
    p.fill(ND, BLACK);
    let c = [x + 128.0, y + 206.0];
    p.clip = [x + 6.0, y + 40.0, 244.0, 176.0];
    // Rain ahead.
    p.put([x, y + 30.0, 256.0, 160.0], |a, b| {
        let d = (a - c[0]).hypot(b - c[1]);
        let n = clouds(v(a / 34.0, b / 34.0, 5.0), 4, 0);
        let k = smooth(0.58, 0.62, n);
        let m = smooth(0.66, 0.70, n);
        let q = [mix(0.02, 0.75, m), mix(0.36, 0.55, m), 0.05];
        (q, if d < 158.0 { k * 0.8 } else { 0.0 })
    });
    p.ring(c, [160.0, 161.4], [-70.0, 70.0], WHITE);
    p.ring(c, [80.0, 80.9], [-90.0, 90.0], GREY);
    p.clip = ND;
    for k in -13..=13 {
        let a = f64::from(k) * 5.0 + 1.5;
        let l = if k % 2 == 0 { 9.0 } else { 5.0 };
        p.line(&[spot(c, 161.0, a), spot(c, 161.0 - l, a)], 1.3, WHITE);
        if k % 6 == 0 {
            let q = spot(c, 143.0, a);
            p.text(&format!("{}", 27 + k / 2), q[0], q[1] + 4.0, 9.0, WHITE, false);
        }
    }
    let way = [[c[0], c[1]], [c[0] + 4.0, y + 142.0], [x + 88.0, y + 98.0], [x + 104.0, y + 44.0]];
    p.line(&way, 2.2, PINK);
    p.line(&[way[3], [x + 150.0, y + 26.0]], 1.6, WHITE);
    for (q, t) in [(way[1], "ORLO"), (way[2], "VENTA"), (way[3], "KELDA")] {
        p.line(
            &[
                [q[0], q[1] - 6.0],
                [q[0] + 5.0, q[1]],
                [q[0], q[1] + 6.0],
                [q[0] - 5.0, q[1]],
                [q[0], q[1] - 6.0],
            ],
            1.5,
            WHITE,
        );
        p.text(t, q[0] + 9.0, q[1] + 3.0, 7.5, PINK, true);
    }
    p.line(
        &[
            [c[0], c[1] - 9.0],
            [c[0] + 8.0, c[1] + 9.0],
            [c[0] - 8.0, c[1] + 9.0],
            [c[0], c[1] - 9.0],
        ],
        1.8,
        WHITE,
    );
    p.slab([x + 106.0, y + 8.0, 44.0, 20.0], 2.0, BLACK);
    p.frame([x + 106.0, y + 8.0, 44.0, 20.0], 1.2, WHITE);
    p.text("272", x + 128.0, y + 23.0, 11.0, WHITE, false);
    p.text("HDG", x + 88.0, y + 22.0, 8.0, GREEN, false);
    p.text("MAG", x + 168.0, y + 22.0, 8.0, GREEN, false);
    p.text("GS 452", x + 10.0, y + 16.0, 8.0, WHITE, true);
    p.text("TAS 468", x + 10.0, y + 28.0, 8.0, WHITE, true);
    p.text("KELDA", x + 214.0, y + 16.0, 8.5, PINK, false);
    p.text("42.6 NM", x + 214.0, y + 28.0, 8.0, WHITE, false);
    p.text("40", x + 54.0, y + 188.0, 8.0, CYAN, false);
    p.text("VOR 1", x + 28.0, y + 236.0, 8.0, GREEN, false);
    p.text("115.4", x + 28.0, y + 248.0, 8.0, GREEN, false);
    p.text("VOR 2", x + 226.0, y + 236.0, 8.0, CYAN, false);
    p.text("112.9", x + 226.0, y + 248.0, 8.0, CYAN, false);
}

/// The words along a military screen's edges.
fn edges(
    p: &mut Paper,
    r: [f64; 4],
    top: [&str; 5],
    low: [&str; 5],
    left: [&str; 5],
    right: [&str; 5],
) {
    let at = |k: usize| 38.0 + 45.0 * k as f64;
    for k in 0..5 {
        p.text(top[k], r[0] + at(k), r[1] + 13.0, 7.0, WHITE, false);
        p.text(low[k], r[0] + at(k), r[1] + 251.0, 7.0, WHITE, false);
        for (s, x) in [(left[k], 12.0), (right[k], 244.0)] {
            for (i, c) in s.chars().enumerate() {
                let y = at(k) - 4.0 * (s.len() as f64 - 1.0) + 8.4 * i as f64 + 3.0;
                p.text(&c.to_string(), r[0] + x, r[1] + y, 6.6, WHITE, false);
            }
        }
    }
}

fn radar(p: &mut Paper) {
    p.clip = RADAR;
    p.fill(RADAR, BLACK);
    let [x, y, _, _] = RADAR;
    let g = [0.06, 0.42, 0.18];
    for k in 0..=4 {
        let a = 28.0 + 50.0 * f64::from(k);
        p.line(&[[x + a, y + 26.0], [x + a, y + 226.0]], 0.9, g);
        p.line(&[[x + 28.0, y + a - 2.0], [x + 228.0, y + a - 2.0]], 0.9, g);
    }
    let me = [x + 128.0, y + 226.0];
    p.line(&[me, [x + 58.0, y + 26.0]], 1.0, GREEN);
    p.line(&[me, [x + 198.0, y + 26.0]], 1.0, GREEN);
    p.line(&[[x + 146.0, y + 26.0], [x + 146.0, y + 226.0]], 1.0, [0.10, 0.62, 0.28]);
    let foes = [
        (92.0, 72.0, 0.0, true),
        (104.0, 66.0, 8.0, true),
        (168.0, 108.0, -30.0, false),
        (78.0, 150.0, 60.0, false),
    ];
    for (a, b, d, hot) in foes {
        let q = [x + a, y + b];
        let k = if hot { RED } else { YELLOW };
        p.slab([q[0] - 3.5, q[1] - 3.5, 7.0, 7.0], 0.5, k);
        p.line(&[q, spot(q, 13.0, 180.0 + d)], 1.4, k);
        p.text(if hot { "27" } else { "18" }, q[0], q[1] + 13.0, 6.5, k, false);
    }
    p.ring([x + 92.0, y + 72.0], [8.0, 9.4], [-180.0, 180.0], WHITE);
    for (a, b) in [(150.0, 176.0), (184.0, 184.0)] {
        let q = [x + a, y + b];
        p.ring(q, [3.6, 5.0], [-90.0, 90.0], GREEN);
        p.line(&[q, spot(q, 11.0, 4.0)], 1.4, GREEN);
    }
    p.line(&[[x + 88.0, y + 128.0], [x + 118.0, y + 124.0]], 1.2, GREEN);
    p.line(&[[x + 138.0, y + 124.0], [x + 168.0, y + 120.0]], 1.2, GREEN);
    p.line(&[[me[0], me[1] - 6.0], [me[0], me[1] + 4.0]], 1.8, CYAN);
    p.line(&[[me[0] - 7.0, me[1]], [me[0] + 7.0, me[1]]], 1.8, CYAN);
    edges(
        p,
        RADAR,
        ["TWS", "4B", "40", "MED", "NCTR"],
        ["SMS", "HSD", "FCR", "TGP", "SWAP"],
        ["A4", "+", "40", "-", "DGT"],
        ["EXP", "NAV", "CZ", "SP", "OVR"],
    );
}

fn stores(p: &mut Paper) {
    p.clip = STORES;
    p.fill(STORES, BLACK);
    let [x, y, _, _] = STORES;
    let q = |a: f64, b: f64| [x + 128.0 + a, y + 116.0 + b];
    for s in [1.0, -1.0] {
        p.line(
            &[
                q(0.0, -80.0),
                q(5.0 * s, -52.0),
                q(9.0 * s, -26.0),
                q(24.0 * s, 0.0),
                q(78.0 * s, 42.0),
                q(78.0 * s, 54.0),
                q(16.0 * s, 58.0),
                q(14.0 * s, 74.0),
                q(5.0 * s, 78.0),
                q(0.0, 78.0),
            ],
            1.3,
            GREEN,
        );
        p.line(
            &[q(8.0 * s, -34.0), q(26.0 * s, -22.0), q(27.0 * s, -17.0), q(10.0 * s, -20.0)],
            1.2,
            GREEN,
        );
        for (k, (a, b)) in [(82.0, 30.0), (62.0, 18.0), (42.0, 2.0)].into_iter().enumerate() {
            let o = q(a * s, b);
            let k2 = if k == 0 { GREEN } else { CYAN };
            p.line(&[[o[0], o[1]], [o[0], o[1] + 30.0]], 2.4, k2);
            p.line(&[[o[0] - 3.5, o[1] + 30.0], [o[0] + 3.5, o[1] + 30.0]], 1.8, k2);
            p.text(["SR", "MR", "FT"][k], o[0], o[1] - 5.0, 7.0, k2, false);
        }
    }
    p.slab([x + 98.0, y + 206.0, 60.0, 22.0], 2.0, [0.02, 0.14, 0.06]);
    p.frame([x + 98.0, y + 206.0, 60.0, 22.0], 1.2, GREEN);
    p.text("ARM A-A", x + 128.0, y + 221.0, 8.5, GREEN, false);
    p.text("GUN 480", x + 128.0, y + 200.0, 8.0, WHITE, false);
    p.text("FUEL 6.2", x + 46.0, y + 222.0, 8.0, WHITE, false);
    p.text("CHF 60", x + 212.0, y + 222.0, 8.0, WHITE, false);
    edges(
        p,
        STORES,
        ["AAM", "AGM", "GUN", "JETT", "INV"],
        ["SMS", "HSD", "FCR", "TGP", "SWAP"],
        ["PWR", "", "SEL", "", "S-J"],
        ["2SR", "2MR", "2FT", "", "OVR"],
    );
}

/// Part of a ring with a hand: how fast an engine runs.
fn gauge(p: &mut Paper, at: [f64; 2], r: f64, now: f64, text: &str, c: Rgb) {
    let (a, b) = (-120.0, 90.0);
    let t = mix(a, b, now);
    p.put([at[0] - r, at[1] - r, r * 2.0, r * 2.0], |x, y| {
        let (dx, dy) = (x - at[0], y - at[1]);
        let turn = dx.atan2(-dy).to_degrees();
        let hit = dx.hypot(dy) < r - 2.0 && turn > a && turn < t;
        ([0.13, 0.145, 0.16], if hit { 1.0 } else { 0.0 })
    });
    p.ring(at, [r - 1.6, r], [a, b], WHITE);
    p.ring(at, [r - 1.6, r + 3.0], [b - 14.0, b - 12.0], RED);
    p.line(&[at, spot(at, r - 1.0, t)], 2.0, c);
    p.slab([at[0] + 3.0, at[1] - r * 0.62, r * 1.05, r * 0.46], 1.0, BLACK);
    p.frame([at[0] + 3.0, at[1] - r * 0.62, r * 1.05, r * 0.46], 1.0, WHITE);
    p.text(text, at[0] + 3.0 + r * 0.52, at[1] - r * 0.27, r * 0.29, c, false);
}

fn engine(p: &mut Paper) {
    p.clip = ENGINE;
    p.fill(ENGINE, BLACK);
    let [x, y, _, _] = ENGINE;
    for (k, a) in [62.0, 146.0].into_iter().enumerate() {
        gauge(p, [x + a - 6.0, y + 52.0], 34.0, 0.79 + 0.01 * k as f64, ["88.4", "88.6"][k], WHITE);
        gauge(p, [x + a - 6.0, y + 122.0], 28.0, 0.58 + 0.02 * k as f64, ["562", "571"][k], WHITE);
        for (i, (n, t)) in [
            ("N2", ["91.2", "91.5"]),
            ("FF", ["1.24", "1.26"]),
            ("OIL P", ["48", "47"]),
            ("OIL T", ["88", "91"]),
        ]
        .iter()
        .enumerate()
        {
            let q = y + 176.0 + 16.0 * i as f64;
            p.text(t[k], x + 50.0 + 100.0 * k as f64, q, 9.0, GREEN, false);
            if k == 0 {
                p.text(n, x + 100.0, q, 7.5, CYAN, false);
            }
        }
    }
    p.text("N1", x + 100.0, y + 20.0, 8.0, CYAN, false);
    p.text("EGT", x + 100.0, y + 96.0, 8.0, CYAN, false);
    p.line(&[[x + 184.0, y + 8.0], [x + 184.0, y + 246.0]], 1.0, GREY);
    for (i, (t, c)) in [
        ("SEAT BELTS", GREEN),
        ("NO SMOKING", GREEN),
        ("APU AVAIL", GREEN),
        ("ANTI-ICE", AMBER),
        ("", GREEN),
        ("FUEL", CYAN),
        ("4120", WHITE),
        ("4080", WHITE),
        ("TOTAL", CYAN),
        ("8200", WHITE),
    ]
    .iter()
    .enumerate()
    {
        p.text(t, x + 220.0, y + 20.0 + 15.0 * i as f64, if i < 4 { 6.4 } else { 8.0 }, *c, false);
    }
    // Flaps and wheels.
    p.line(&[[x + 194.0, y + 190.0], [x + 214.0, y + 188.0], [x + 226.0, y + 192.0]], 2.4, WHITE);
    p.line(&[[x + 228.0, y + 192.0], [x + 244.0, y + 202.0]], 2.4, GREEN);
    for a in [202.0, 220.0, 238.0] {
        p.line(
            &[
                [x + a - 5.0, y + 216.0],
                [x + a + 5.0, y + 216.0],
                [x + a, y + 225.0],
                [x + a - 5.0, y + 216.0],
            ],
            1.6,
            GREEN,
        );
    }
    p.text("DN", x + 220.0, y + 242.0, 8.0, GREEN, false);
}

fn system(p: &mut Paper) {
    p.clip = SYSTEM;
    p.fill(SYSTEM, BLACK);
    let [x, y, _, _] = SYSTEM;
    p.text("FUEL", x + 30.0, y + 18.0, 10.0, WHITE, false);
    p.line(&[[x + 12.0, y + 23.0], [x + 50.0, y + 23.0]], 1.2, WHITE);
    p.text("KG", x + 128.0, y + 18.0, 8.0, CYAN, false);
    for (a, w, t) in [(16.0, 62.0, "3120"), (97.0, 62.0, "1960"), (178.0, 62.0, "3120")] {
        let r = [x + a, y + 140.0, w, 46.0];
        p.frame(r, 1.4, WHITE);
        p.put([r[0] + 2.0, r[1] + 16.0, r[2] - 4.0, r[3] - 18.0], |_, _| ([0.02, 0.22, 0.10], 1.0));
        p.text(t, r[0] + w / 2.0, r[1] + 36.0, 11.0, GREEN, false);
        let c = r[0] + w / 2.0;
        p.line(&[[c, r[1]], [c, y + 92.0]], 1.6, GREEN);
        p.slab([c - 7.0, y + 116.0, 14.0, 14.0], 1.0, BLACK);
        p.frame([c - 7.0, y + 116.0, 14.0, 14.0], 1.4, GREEN);
        p.line(&[[c, y + 116.0], [c, y + 130.0]], 1.6, GREEN);
    }
    p.line(&[[x + 47.0, y + 92.0], [x + 209.0, y + 92.0]], 1.6, GREEN);
    for a in [47.0, 209.0] {
        p.line(&[[x + a, y + 92.0], [x + a, y + 66.0]], 1.6, GREEN);
        p.ring([x + a, y + 56.0], [8.6, 10.0], [-180.0, 180.0], GREEN);
        p.text("1", x + a, y + 40.0, 9.0, WHITE, false);
    }
    p.ring([x + 128.0, y + 92.0], [6.6, 8.0], [-180.0, 180.0], GREEN);
    p.text("FOB 8200", x + 128.0, y + 212.0, 11.0, GREEN, false);
    p.text("TAT -18", x + 34.0, y + 240.0, 8.0, WHITE, false);
    p.text("SAT -42", x + 128.0, y + 240.0, 8.0, WHITE, false);
    p.text("GW 64.2", x + 222.0, y + 240.0, 8.0, WHITE, false);
    p.line(&[[x + 8.0, y + 224.0], [x + 248.0, y + 224.0]], 1.0, GREY);
}

fn terrain(p: &mut Paper) {
    p.clip = TERRAIN;
    let [x, y, _, _] = TERRAIN;
    p.put(TERRAIN, |a, b| {
        let h = clouds(v(a / 70.0, b / 70.0, 9.0), 5, 0);
        let e = clouds(v(a / 70.0 + 0.03, b / 70.0 + 0.03, 9.0), 5, 0);
        let light = 1.0 + (h - e) * 9.0;
        let stops = [
            [0.03, 0.09, 0.17],
            [0.05, 0.15, 0.05],
            [0.16, 0.19, 0.06],
            [0.25, 0.17, 0.08],
            [0.40, 0.38, 0.36],
        ];
        let t = ((h - 0.34) / 0.42).clamp(0.0, 0.999) * 4.0;
        let (k, f) = (t as usize, t.fract());
        ([0, 1, 2].map(|c| mix(stops[k][c], stops[k + 1][c], f) * light.clamp(0.5, 1.6)), 1.0)
    });
    for k in 1..4 {
        let a = 64.0 * f64::from(k);
        p.line(&[[x + a, y], [x + a, y + 256.0]], 0.7, [0.20, 0.22, 0.24]);
        p.line(&[[x, y + a], [x + 256.0, y + a]], 0.7, [0.20, 0.22, 0.24]);
    }
    let way = [[128.0, 190.0], [120.0, 142.0], [168.0, 96.0], [150.0, 40.0]]
        .map(|q| [x + q[0], y + q[1]]);
    p.line(&way, 2.0, CYAN);
    for q in way.iter().skip(1) {
        p.ring(*q, [4.0, 5.6], [-180.0, 180.0], CYAN);
    }
    p.ring([x + 70.0, y + 74.0], [26.0, 27.4], [-180.0, 180.0], RED);
    p.text("SA", x + 70.0, y + 78.0, 9.0, RED, false);
    let c = way[0];
    p.line(
        &[
            [c[0], c[1] - 11.0],
            [c[0] + 8.0, c[1] + 8.0],
            [c[0], c[1] + 3.0],
            [c[0] - 8.0, c[1] + 8.0],
            [c[0], c[1] - 11.0],
        ],
        2.0,
        WHITE,
    );
    p.ring(c, [70.0, 71.0], [-180.0, 180.0], WHITE);
    p.slab([x, y, 256.0, 18.0], 0.5, BLACK);
    p.text("TAC", x + 24.0, y + 13.0, 8.0, WHITE, false);
    p.text("1-500K", x + 128.0, y + 13.0, 8.0, WHITE, false);
    p.text("10 NM", x + 226.0, y + 13.0, 8.0, CYAN, false);
    p.slab([x, y + 238.0, 256.0, 18.0], 0.5, BLACK);
    p.text("WPT 04", x + 34.0, y + 251.0, 8.0, CYAN, false);
    p.text("084 / 22.4", x + 128.0, y + 251.0, 8.0, WHITE, false);
    p.text("06-12", x + 224.0, y + 251.0, 8.0, GREEN, false);
}

fn words(p: &mut Paper) {
    let sets: [(&str, [&str; 6]); 4] = [
        ("ELEC", ["BATT", "GEN 1", "GEN 2", "EXT", "APU", "BUS"]),
        ("FUEL", ["L TANK", "XFEED", "R TANK", "PUMP", "DUMP", "QTY"]),
        ("LIGHTS", ["NAV", "STRB", "BCN", "LAND", "TAXI", "FORM"]),
        ("COMM", ["VHF 1", "VHF 2", "IFF", "ICS", "TCN", "ADF"]),
    ];
    for (k, (name, all)) in sets.iter().enumerate() {
        let r = labels(k);
        p.clip = r;
        p.fill(r, [0.030, 0.033, 0.036]);
        p.frame([r[0] + 3.0, r[1] + 3.0, r[2] - 6.0, r[3] - 6.0], 0.8, [0.34, 0.36, 0.38]);
        p.slab([r[0] + 108.0, r[1] + 1.0, 40.0, 9.0], 1.0, [0.030, 0.033, 0.036]);
        p.text(name, r[0] + 128.0, r[1] + 8.5, 6.4, WHITE, false);
        for (i, t) in all.iter().enumerate() {
            let x = r[0] + 24.0 + 41.6 * i as f64;
            p.text(t, x, r[1] + 22.0, 5.4, WHITE, false);
            p.text("OFF", x, r[1] + 58.0, 4.4, GREY, false);
            p.ring([x, r[1] + 38.0], [8.0, 8.7], [-180.0, 180.0], [0.20, 0.21, 0.22]);
        }
    }
}

struct Face<'a> {
    from: f64,
    to: f64,
    figures: &'a [&'a str],
    small: usize,
    name: &'a str,
}

fn round(
    p: &mut Paper,
    d: Dial,
    f: &Face<'_>,
    arcs: &[(f64, f64, Rgb)],
    hands: &[(f64, f64, f64)],
) {
    let r = dial(d);
    p.clip = r;
    let at = [r[0] + 64.0, r[1] + 64.0];
    let turn = |t: f64| mix(f.from, f.to, t);
    for (a, b, c) in arcs {
        p.ring(at, [55.0, 59.0], [turn(*a), turn(*b)], *c);
    }
    let n = f.figures.len().max(2) - 1;
    for i in 0..=n * f.small {
        let a = turn(i as f64 / (n * f.small) as f64);
        let big = i % f.small == 0;
        p.line(
            &[spot(at, if big { 47.0 } else { 51.5 }, a), spot(at, 58.0, a)],
            if big { 2.0 } else { 1.0 },
            WHITE,
        );
    }
    for (i, t) in f.figures.iter().enumerate() {
        let q = spot(at, 36.0, turn(i as f64 / n as f64));
        p.text(t, q[0], q[1] + 4.6, 9.4, WHITE, false);
    }
    p.text(f.name, at[0], at[1] + 24.0, 5.6, GREY, false);
    for (t, long, w) in hands {
        let a = turn(*t);
        p.line(&[spot(at, -10.0, a), spot(at, *long, a)], *w, WHITE);
    }
    p.ring(at, [0.0, 5.0], [-180.0, 180.0], [0.10, 0.11, 0.12]);
    p.ring(at, [4.0, 5.0], [-180.0, 180.0], GREY);
}

fn dials(p: &mut Paper) {
    p.clip = DIALS;
    p.fill(DIALS, BLACK);
    round(
        p,
        Dial::Speed,
        &Face {
            from: 20.0,
            to: 340.0,
            figures: &["40", "60", "80", "100", "120", "140", "160", "180"],
            small: 4,
            name: "KNOTS",
        },
        &[(0.02, 0.42, WHITE), (0.12, 0.66, GREEN), (0.66, 0.92, YELLOW), (0.92, 0.935, RED)],
        &[(0.0, 46.0, 3.0)],
    );
    // The artificial horizon.
    let r = dial(Dial::Horizon);
    p.clip = r;
    let at = [r[0] + 64.0, r[1] + 64.0];
    horizon(p, at, [56.0, 56.0], 0.0, 4.0, 11.0);
    p.put(r, |x, y| (BLACK, ((x - at[0]).hypot(y - at[1]) - 50.0) * FINE));
    for a in [-60.0, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 60.0] {
        p.line(&[spot(at, 51.0, a), spot(at, 58.0, a)], 1.6, WHITE);
    }
    p.line(
        &[
            [at[0] - 30.0, at[1]],
            [at[0] - 10.0, at[1]],
            [at[0], at[1] + 6.0],
            [at[0] + 10.0, at[1]],
            [at[0] + 30.0, at[1]],
        ],
        3.0,
        AMBER,
    );
    round(
        p,
        Dial::Height,
        &Face {
            from: 0.0,
            to: 324.0,
            figures: &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"],
            small: 5,
            name: "FEET",
        },
        &[],
        &[(0.12, 50.0, 2.2), (0.015, 32.0, 4.2)],
    );
    // Turn and slip.
    let r = dial(Dial::Turn);
    p.clip = r;
    let at = [r[0] + 64.0, r[1] + 60.0];
    p.line(&[[at[0] - 44.0, at[1]], [at[0] + 44.0, at[1]]], 3.0, WHITE);
    p.line(&[[at[0], at[1] - 14.0], [at[0], at[1]]], 3.0, WHITE);
    p.ring(at, [0.0, 8.0], [-180.0, 180.0], WHITE);
    for a in [-90.0, 90.0, -110.0, 110.0] {
        p.line(&[spot(at, 49.0, a), spot(at, 58.0, a)], 2.6, WHITE);
    }
    p.text("L", at[0] - 42.0, at[1] + 34.0, 9.0, WHITE, false);
    p.text("R", at[0] + 42.0, at[1] + 34.0, 9.0, WHITE, false);
    p.slab([at[0] - 30.0, at[1] + 24.0, 60.0, 12.0], 6.0, [0.50, 0.52, 0.48]);
    p.ring([at[0], at[1] + 30.0], [0.0, 5.0], [-180.0, 180.0], BLACK);
    p.line(&[[at[0] - 6.0, at[1] + 23.0], [at[0] - 6.0, at[1] + 37.0]], 1.2, BLACK);
    p.line(&[[at[0] + 6.0, at[1] + 23.0], [at[0] + 6.0, at[1] + 37.0]], 1.2, BLACK);
    p.text("2 MIN", at[0], at[1] + 48.0, 6.0, GREY, false);
    // The compass rose.
    let r = dial(Dial::Heading);
    p.clip = r;
    let at = [r[0] + 64.0, r[1] + 64.0];
    for (i, t) in
        ["N", "3", "6", "E", "12", "15", "S", "21", "24", "W", "30", "33"].iter().enumerate()
    {
        let a = 30.0 * i as f64 + 24.0;
        for k in 0..6 {
            let b = a + 5.0 * f64::from(k);
            p.line(
                &[spot(at, if k % 2 == 0 { 49.0 } else { 53.0 }, b), spot(at, 58.0, b)],
                1.3,
                WHITE,
            );
        }
        let q = spot(at, 41.0, a);
        p.text(t, q[0], q[1] + 4.4, 8.8, WHITE, false);
    }
    p.line(&[[at[0], at[1] - 26.0], [at[0], at[1] + 26.0]], 3.0, AMBER);
    p.line(&[[at[0] - 14.0, at[1] - 4.0], [at[0] + 14.0, at[1] - 4.0]], 3.0, AMBER);
    p.line(&[[at[0] - 7.0, at[1] + 18.0], [at[0] + 7.0, at[1] + 18.0]], 3.0, AMBER);
    p.line(&[[at[0], at[1] - 60.0], [at[0], at[1] - 50.0]], 2.6, AMBER);
    round(
        p,
        Dial::Climb,
        &Face {
            from: -260.0,
            to: 80.0,
            figures: &["20", "15", "10", "5", "0", "5", "10", "15", "20"],
            small: 5,
            name: "X100 FPM",
        },
        &[],
        &[(0.5, 46.0, 3.0)],
    );
    round(
        p,
        Dial::Revs,
        &Face {
            from: -130.0,
            to: 130.0,
            figures: &["0", "5", "10", "15", "20", "25", "30", "35"],
            small: 5,
            name: "RPM X100",
        },
        &[(0.56, 0.76, GREEN), (0.76, 0.775, RED)],
        &[(0.22, 46.0, 3.0)],
    );
    round(
        p,
        Dial::Boost,
        &Face {
            from: -130.0,
            to: 130.0,
            figures: &["10", "20", "30", "40", "50", "60"],
            small: 5,
            name: "IN HG",
        },
        &[(0.2, 0.62, GREEN), (0.62, 0.8, YELLOW), (0.8, 0.815, RED)],
        &[(0.40, 46.0, 3.0)],
    );
    for (d, a, b, now) in [
        (Dial::Oil, "OIL PSI", "OIL C", [0.55, 0.42]),
        (Dial::Fuel, "FUEL L", "FUEL R", [0.72, 0.66]),
        (Dial::Heat, "EGT", "CHT", [0.62, 0.50]),
        (Dial::Amps, "AMP", "VAC", [0.52, 0.55]),
    ] {
        // Two hands that share a face.
        let r = dial(d);
        p.clip = r;
        let at = [r[0] + 64.0, r[1] + 64.0];
        for (s, name, t) in [(-1.0, a, now[0]), (1.0, b, now[1])] {
            let c = [at[0] + s * 50.0, at[1]];
            for i in 0..=8 {
                let q = -s * mix(130.0, 50.0, f64::from(i) / 8.0);
                p.line(
                    &[spot(c, if i % 4 == 0 { 34.0 } else { 38.0 }, q), spot(c, 42.0, q)],
                    if i % 4 == 0 { 2.0 } else { 1.0 },
                    WHITE,
                );
            }
            let (x, y) = if s > 0.0 { (-116.0, -64.0) } else { (64.0, 116.0) };
            p.ring(c, [42.0, 45.0], [x, y], GREEN);
            p.line(&[c, spot(c, 40.0, -s * mix(130.0, 50.0, t))], 2.6, WHITE);
            p.ring(c, [0.0, 6.0], [-180.0, 180.0], [0.10, 0.11, 0.12]);
            p.text(name, at[0] + s * 26.0, at[1] + 48.0, 6.0, WHITE, false);
        }
    }
    round(
        p,
        Dial::Clock,
        &Face {
            from: 30.0,
            to: 360.0,
            figures: &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"],
            small: 5,
            name: "8 DAYS",
        },
        &[],
        &[(0.47, 48.0, 2.0), (0.80, 32.0, 3.4)],
    );
    round(
        p,
        Dial::Load,
        &Face {
            from: -150.0,
            to: 150.0,
            figures: &["-4", "-2", "0", "2", "4", "6", "8"],
            small: 4,
            name: "G",
        },
        &[(0.92, 0.94, RED), (0.08, 0.10, RED)],
        &[(0.417, 46.0, 3.0)],
    );
    round(
        p,
        Dial::Beacon,
        &Face {
            from: 0.0,
            to: 330.0,
            figures: &["N", "3", "6", "E", "12", "15", "S", "21", "24", "W", "30", "33"],
            small: 3,
            name: "ADF",
        },
        &[],
        &[(0.62, 44.0, 3.4)],
    );
    round(
        p,
        Dial::Trim,
        &Face {
            from: -120.0,
            to: 120.0,
            figures: &["UP", "10", "20", "30"],
            small: 2,
            name: "FLAPS",
        },
        &[(0.0, 1.0, GREY)],
        &[(0.0, 46.0, 3.6)],
    );
}

/// All of them in one picture.
pub(crate) fn picture() -> Result<Vec<u8>, String> {
    let (w, h) = ((WIDE * FINE) as usize, (HIGH * FINE) as usize);
    let mut p = Paper::new();
    pfd(&mut p);
    nd(&mut p);
    radar(&mut p);
    stores(&mut p);
    engine(&mut p);
    system(&mut p);
    terrain(&mut p);
    words(&mut p);
    dials(&mut p);
    let rgb: Vec<u8> =
        (p.px.iter()).flat_map(|p| p.map(|q| (q.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    png(&rgb, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_lie_within_the_picture() {
        for k in [PFD, ND, RADAR, STORES, ENGINE, SYSTEM, TERRAIN, dial(Dial::Trim), labels(3)] {
            assert!(k[0] + k[2] <= WIDE && k[1] + k[3] <= HIGH, "{k:?}");
        }
        assert_eq!(dial(Dial::Oil)[..2], [0.0, 640.0]);
    }
}
