//! Wheels: tyre with real tread blocks and raised letters, rim with spokes,
//! nuts, disc and caliper. Made for the left side, the axle along X, the
//! outside at +X, the hub at the origin.

use std::f64::consts::TAU;

use crate::font;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::spec::{Axle, Wheel};

fn polar(x: f64, r: f64, a: f64) -> V {
    // From the front (+Z) over the top.
    v(x, r * a.sin(), r * a.cos())
}

/// One row of tread blocks.
struct Row {
    /// Across, as shares of half the tread.
    x: [f64; 2],
    n: usize,
    /// How much of its share of the way round a block fills.
    fill: f64,
    /// How far round it slants, in blocks for each half tread.
    skew: f64,
    phase: f64,
    /// Every other block is shorter by this share at the outside.
    odd: f64,
}

fn row(x0: f64, x1: f64, n: usize, fill: f64, skew: f64, phase: f64) -> Row {
    Row { x: [x0, x1], n, fill, skew, phase, odd: 0.0 }
}

/// The blocks of a tyre of radius `r`: how high they stand, and their rows.
fn tread(kind: &str, r: f64) -> (f64, Vec<Row>) {
    match kind {
        "slick" => (0.0, vec![]),
        // Long bars that meet in the middle and point the way it rolls.
        "tractor" => (
            r * 0.052,
            vec![row(-1.12, 0.07, 21, 0.27, 1.15, 0.0), row(-0.07, 1.12, 21, 0.27, -1.15, 0.5)],
        ),
        // Earthmovers: broad blocks for loaders, deep flat ones for haulers.
        "loader" => (
            r * 0.040,
            vec![
                Row { odd: 0.16, ..row(-1.10, -0.07, 24, 0.60, 0.55, 0.0) },
                Row { odd: 0.16, ..row(0.07, 1.10, 24, 0.60, -0.55, 0.5) },
            ],
        ),
        "rock" => (
            r * 0.034,
            vec![
                Row { odd: 0.10, ..row(-1.06, -0.58, 28, 0.72, 0.30, 0.0) },
                row(-0.50, -0.05, 28, 0.76, 0.75, 0.30),
                row(0.05, 0.50, 28, 0.76, -0.75, 0.80),
                Row { odd: 0.10, ..row(0.58, 1.06, 28, 0.72, -0.30, 0.5) },
            ],
        ),
        // Low round-edged blocks that spare a lawn.
        "turf" => (
            r * 0.022,
            vec![
                row(-1.04, -0.66, 34, 0.66, 0.25, 0.0),
                row(-0.58, -0.22, 34, 0.70, 0.40, 0.5),
                row(-0.15, 0.15, 34, 0.74, 0.0, 0.0),
                row(0.22, 0.58, 34, 0.70, -0.40, 0.5),
                row(0.66, 1.04, 34, 0.66, -0.25, 0.0),
            ],
        ),
        // Solid rubber, for forklifts and tugs.
        "solid" => (
            r * 0.030,
            vec![row(-1.0, -0.06, 20, 0.80, 0.35, 0.0), row(0.06, 1.0, 20, 0.80, -0.35, 0.5)],
        ),
        "sport" => (
            0.0065,
            vec![
                row(-1.0, -0.60, 52, 0.86, 0.7, 0.0),
                row(-0.53, -0.20, 26, 0.93, 1.1, 0.3),
                row(-0.13, 0.13, 13, 0.985, 1.2, 0.0),
                row(0.20, 0.53, 26, 0.93, -1.1, 0.3),
                row(0.60, 1.0, 52, 0.86, -0.7, 0.0),
            ],
        ),
        "all" => (
            0.009,
            vec![
                row(-1.02, -0.62, 40, 0.80, 0.4, 0.0),
                row(-0.54, -0.20, 40, 0.80, 0.9, 0.5),
                row(-0.13, 0.13, 40, 0.86, 1.6, 0.2),
                row(0.20, 0.54, 40, 0.80, -0.9, 0.5),
                row(0.62, 1.02, 40, 0.80, -0.4, 0.0),
            ],
        ),
        "mud" => (
            0.016,
            vec![
                Row { odd: 0.2, ..row(-1.13, -0.60, 26, 0.62, 0.1, 0.0) },
                Row { odd: 0.25, ..row(-0.52, -0.06, 26, 0.66, 0.55, 0.45) },
                Row { odd: 0.25, ..row(0.06, 0.52, 26, 0.66, 0.55, 0.95) },
                Row { odd: 0.2, ..row(0.60, 1.13, 26, 0.62, -0.1, 0.5) },
            ],
        ),
        "truck" => (
            0.013,
            vec![
                row(-1.0, -0.66, 46, 0.93, 0.0, 0.0),
                row(-0.59, -0.24, 46, 0.86, 0.5, 0.5),
                row(-0.17, 0.17, 46, 0.86, 0.5, 0.0),
                row(0.24, 0.59, 46, 0.86, 0.5, 0.5),
                row(0.66, 1.0, 46, 0.93, 0.0, 0.0),
            ],
        ),
        _ => (
            0.0075,
            vec![
                row(-1.0, -0.63, 58, 0.87, 0.35, 0.0),
                row(-0.55, -0.22, 58, 0.90, 0.9, 0.5),
                row(-0.14, 0.14, 29, 0.96, 0.9, 0.2),
                row(0.22, 0.55, 58, 0.90, 0.9, 0.5),
                row(0.63, 1.0, 58, 0.87, 0.35, 0.0),
            ],
        ),
    }
}

/// The tyre's outline on one side: (x, r) from the bead to the tread.
struct Tire {
    half: f64,
    r: f64,
    rim: f64,
    /// Half the tread's width, and its height over the grooves.
    tread: f64,
    high: f64,
    side: Vec<V>,
}

impl Tire {
    fn new(r: f64, w: f64, rim: f64, high: f64, square: bool) -> Tire {
        let half = w / 2.0;
        let wall = r - rim;
        let tread = half * if square { 0.93 } else { 0.86 };
        let floor = r - high;
        let p = [
            v(half * 0.80, rim - 0.006, 0.0),
            v(half * 0.90, rim + 0.007, 0.0),
            v(half * 0.965, rim + 0.02f64.min(wall * 0.25), 0.0),
            v(half, rim + wall * 0.44, 0.0),
            v(half * 0.992, rim + wall * 0.66, 0.0),
            v(mix(half, tread, 0.45), rim + wall * 0.87, 0.0),
            v(tread, floor - (r * 0.016).min(wall * 0.12), 0.0),
        ];
        Tire { half, r, rim, tread, high, side: spline(&p, &[], false, 3) }
    }
    /// The tread's top at x: a little round across.
    fn crown(&self, x: f64) -> f64 {
        let t = x / self.tread;
        self.r - self.r * 0.011 * t * t - self.r * 0.009 * t.abs().powi(6)
    }
    /// How far out the side is at a radius.
    fn side_x(&self, r: f64) -> f64 {
        for w in self.side.windows(2) {
            if (w[0].y..=w[1].y).contains(&r) {
                return mix(w[0].x, w[1].x, (r - w[0].y) / (w[1].y - w[0].y).max(1e-9));
            }
        }
        self.half
    }
}

fn tire(t: &Tire, rows: &[Row], kind: &str, text: &str, way: f64) -> Geo {
    let mut g = Geo::default();
    let mut profile: Vec<(f64, f64)> = t.side.iter().map(|p| (-p.x, p.y)).collect();
    let across = 8;
    for i in 1..across {
        let x = mix(-t.tread, t.tread, i as f64 / across as f64);
        profile.push((x, t.crown(x) - t.high));
    }
    profile.extend(t.side.iter().rev().map(|p| (p.x, p.y)));
    let mut base = lathe(&profile, 72, Mat::Tire);
    // One island for all of the tyre: the way round, the way across.
    let mut cross = vec![0.0f64];
    for w in profile.windows(2) {
        let step = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        cross.push(cross[cross.len() - 1] + step);
    }
    for (j, c) in cross.iter().enumerate() {
        for i in 0..=72 {
            base.uv[j * 73 + i] = [i as f64 / 72.0 * TAU * t.r, *c];
        }
    }
    let foot = cross[t.side.len() - 1] + t.tread;
    let outer_side = cross[cross.len() - 1];
    g.add_same(base);
    for r in rows {
        let arc = TAU / r.n as f64;
        for k in 0..r.n {
            let odd = if k % 2 == 1 { r.odd } else { 0.0 };
            let (mut x0, mut x1) = (r.x[0] * t.tread, r.x[1] * t.tread);
            // Shorter at the end away from the middle.
            if x0.abs() > x1.abs() {
                x0 += (x1 - x0) * odd;
            } else {
                x1 -= (x1 - x0) * odd;
            }
            let steps = if r.n < 20 { 5 } else { 2 };
            let place = |a: f64, b: f64, up: f64| -> V {
                let x = mix(x0, x1, a);
                let turn = (k as f64 + r.phase + b * r.fill + r.skew * x / t.tread) * arc;
                let over = (x.abs() - t.tread).max(0.0);
                // Past the tread's edge a lug bends down over the shoulder.
                let base = t.crown(x.clamp(-t.tread, t.tread)) - over * 0.75;
                polar(x, base - t.high * (1.0 - up) - if up == 0.0 { 0.002 } else { 0.0 }, turn)
            };
            let cut = (0.0012 / ((x1 - x0).abs())).min(0.2);
            let top = grid(2, steps, Mat::Tire, |i, j| {
                place(i as f64 / 2.0, j as f64 / steps as f64, 1.0)
            });
            // Going round the block's foot and its top edge.
            let mut around: Vec<[f64; 2]> = Vec::new();
            around.extend((0..2).map(|i| [i as f64 / 2.0, 0.0]));
            around.extend((0..steps).map(|j| [1.0, j as f64 / steps as f64]));
            around.extend((0..2).map(|i| [1.0 - i as f64 / 2.0, 1.0]));
            around.extend((0..steps).map(|j| [0.0, 1.0 - j as f64 / steps as f64]));
            let m = around.len();
            let side = grid(m, 1, Mat::Tire, |i, j| {
                let a = around[i % m];
                let wide = if j == 0 { cut } else { 0.0 };
                place(mix(a[0], if a[0] < 0.5 { -1.0 } else { 2.0 }, wide), a[1], j as f64)
            });
            let mut b = top;
            b.add(side);
            // Out is away from the axle: check with the top's first quad.
            let q = b.q[0];
            let f = b.face_normal(q);
            let mid = b.p[q[0] as usize];
            let out = f.dot(v(0.0, mid.y, mid.z)) > 0.0;
            // The lathe goes round the other way, from the top.
            let turn_mid = (k as f64 + r.phase + r.fill / 2.0) * arc;
            let centre = (TAU / 4.0 - turn_mid).rem_euclid(TAU);
            let b = b.laid(|p| {
                let a = p.z.atan2(p.y);
                let off = (a - centre + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
                [(centre + off) * t.r, foot + p.x]
            });
            g.add_same(if out { b } else { b.flipped() });
        }
    }
    let wall = t.r - t.rim;
    if kind == "mud" {
        // Lugs down the side.
        for k in 0..26 {
            for s in [1.0, -1.0] {
                let a = (k as f64 + if s > 0.0 { 0.78 } else { 0.3 }) * TAU / 26.0;
                let r = t.rim + wall * 0.80;
                let lug = rbox([0.008, wall * 0.20, 0.032], 0.003, Mat::Tire)
                    .at(v(0.0, 0.0, 0.0))
                    .moved(|p| turn(p + v(0.0, r, 0.0), X, a) + X * (s * (t.side_x(r) + 0.001)));
                g.add(lug);
            }
        }
    }
    // A raised ring and the letters.
    for (at, w) in [(0.30, 0.0025), (0.76, 0.0025)] {
        let r = t.rim + wall * at;
        let ring = [(-w, 0.0), (-w * 0.5, 0.0008), (w * 0.5, 0.0008), (w, 0.0)];
        g.add(grid(72, 3, Mat::Tire, |i, j| {
            let (dr, up) = ring[j];
            polar(t.side_x(r + dr) + up, r + dr, (i % 72) as f64 / 72.0 * TAU)
        }));
    }
    let high = (wall * 0.25).clamp(0.014, 0.05);
    let r = t.rim + wall * 0.42;
    let words: Vec<&str> = text.split('|').collect();
    for (k, w) in words.iter().enumerate() {
        let (ribbons, long) = font::ribbons(w, 0.17, 0.12);
        // Beside the top, where the picture of the tyre has its seam.
        let mid = (k as f64 + 0.25) * TAU / words.len().max(1) as f64 + 1.1;
        for l in ribbons.iter().filter(|l| l.len() > 1) {
            let put = |q: [f64; 2], up: f64| {
                let rr = r + q[1] * high;
                // Read from outside, letters run clockwise.
                let a = mid + (q[0] - long / 2.0) * way * high / (r + high / 2.0);
                polar(t.side_x(rr) + up, rr, a)
            };
            // In short pieces: a long straight one would sink into the side,
            // which bulges between its ends.
            let mut fine = vec![l[0]];
            for w in l.windows(2) {
                let long = (0..2)
                    .map(|k| (w[1][k][0] - w[0][k][0]).hypot(w[1][k][1] - w[0][k][1]))
                    .fold(0.0, f64::max);
                let n = (long / 0.21).ceil().clamp(1.0, 8.0);
                fine.extend((1..=n as usize).map(|i| {
                    let t = i as f64 / n;
                    [0, 1].map(|k| [0, 1].map(|d| mix(w[0][k][d], w[1][k][d], t)))
                }));
            }
            // Cast into the rubber: a flat top with slanting sides.
            let up = 0.0009 + high * 0.022;
            let ends = fine.len() - 1;
            let mut s = grid(ends, 3, Mat::Letter, |i, j| {
                let [a, b] = fine[i];
                let q = [0, 1].map(|d| mix(a[d], b[d], [0.0, 0.16, 0.84, 1.0][j]));
                put(q, if j == 0 || j == 3 { -0.0006 } else { up })
            });
            // Its two ends are closed as well.
            for (i, out) in [(0, -1.0), (ends, 1.0)] {
                let [a, b] = fine[i];
                let d = [0, 1].map(|d| (b[d] - a[d]) * 0.16);
                let out = [d[1] * out, -d[0] * out];
                s.add(grid(1, 1, Mat::Letter, |x, y| {
                    let q = [0, 1].map(|d| mix(a[d], b[d], [0.16, 0.84][x]));
                    let q = if y == 0 { q } else { [q[0] + out[0], q[1] + out[1]] };
                    put(q, if y == 0 { up } else { -0.0006 })
                }));
            }
            let s = s.facing(X).laid(|p| {
                let r = (p.y * p.y + p.z * p.z).sqrt();
                [p.z.atan2(p.y).rem_euclid(TAU) * t.r, outer_side - (r - t.rim)]
            });
            g.add_same(s);
        }
    }
    g
}

/// The wheel of a work machine: a broad rim with its lock ring, a thick disc
/// held by a ring of nuts, the round case of the final drive in its middle.
/// `dish` is how deep the disc lies, `step` how far the case stands out of it.
fn heavy(w: &Wheel, t: &Tire) -> Geo {
    let face = Mat::of(&w.m).unwrap_or(Mat::Rim);
    let hub = Mat::of(&w.m2).unwrap_or(face);
    let lip = w.lip.as_deref().and_then(Mat::of).unwrap_or(face);
    let (r, k) = (t.rim, t.rim / 0.32);
    let xo = t.half * 0.84;
    let xd = xo - w.dish;
    let bolts = (w.hub + 0.045 * k).min(r - 0.10 * k);
    let mut g = Geo::default();
    let flange = [
        (xo - 0.008 * k, r + 0.018 * k),
        (xo + 0.002 * k, r + 0.022 * k),
        (xo + 0.009 * k, r + 0.017 * k),
        (xo + 0.010 * k, r + 0.002 * k),
        (xo + 0.005 * k, r - 0.007 * k),
        (xo - 0.008 * k, r - 0.010 * k),
    ];
    g.add(lathe(&flange, 72, lip));
    let ring = [
        (xo - 0.008 * k, r - 0.010 * k),
        (xo - 0.001 * k, r - 0.013 * k),
        (xo + 0.001 * k, r - 0.019 * k),
        (xo - 0.003 * k, r - 0.026 * k),
        (xo - 0.012 * k, r - 0.029 * k),
    ];
    g.add(lathe(&ring, 72, Mat::Steel));
    let base = [
        (xo - 0.012 * k, r - 0.029 * k),
        (xo - 0.022 * k, r - 0.031 * k),
        (mix(xo - 0.022 * k, xd, 0.5), r - 0.034 * k),
        (xd + 0.016 * k, r - 0.038 * k),
        (xd + 0.004 * k, r - 0.046 * k),
        (xd, r - 0.060 * k),
        (xd, mix(r - 0.060 * k, bolts, 0.5)),
        (xd, bolts + 0.030 * k),
        (xd + 0.006 * k, bolts + 0.022 * k),
        (xd + 0.006 * k, w.hub * 1.01),
    ];
    g.add(lathe(&base, 64, face));
    let end = xd + 0.006 * k + w.step;
    let case = [
        (xd + 0.006 * k, w.hub * 1.01),
        (xd + 0.012 * k, w.hub),
        (mix(xd, end, 0.72), w.hub * 0.96),
        (mix(xd, end, 0.74), w.hub * 1.02),
        (mix(xd, end, 0.90), w.hub * 1.02),
        (end - 0.004 * k, w.hub * 0.99),
        (end, w.hub * 0.93),
        (end + 0.002 * k, w.hub * 0.56),
        (end + 0.012 * k, w.hub * 0.50),
        (end + 0.014 * k, w.hub * 0.20),
        (end + 0.014 * k, 0.0005),
    ];
    g.add(lathe(&case, 48, hub));
    // The nuts on their studs, the screws of the case, its oil plug.
    let turned = |p: &[(f64, f64)], n: usize, c: V| lathe(p, n, Mat::Steel).flipped().at(c);
    for i in 0..w.nuts {
        let a = (i as f64 + 0.5) / w.nuts as f64 * TAU;
        let c = polar(xd + 0.006 * k, bolts, a);
        let q = 0.0155 * k;
        let nut = [
            (0.018 * k, 0.0004),
            (0.018 * k, q * 0.52),
            (0.011 * k, q * 0.54),
            (0.011 * k, q * 0.92),
            (0.002 * k, q),
            (0.0, q * 1.2),
        ];
        g.add(turned(&nut, 6, c));
    }
    for i in 0..12 {
        let a = i as f64 / 12.0 * TAU;
        let q = 0.0085 * k;
        let screw = [(0.007 * k, 0.0004), (0.007 * k, q * 0.85), (0.0, q)];
        g.add(turned(&screw, 6, polar(end, w.hub * 0.80, a)));
    }
    let q = 0.012 * k;
    let plug = [(0.010 * k, 0.0004), (0.010 * k, q * 0.9), (0.0, q)];
    g.add(turned(&plug, 6, polar(end + 0.013 * k, w.hub * 0.34, 0.9)));
    // Its inner side, seen from under the machine.
    let back = [
        (-xo * 0.2, 0.0005),
        (-xo * 0.2, w.hub * 1.1),
        (xd - 0.05 * k - xo * 0.1, w.hub * 1.25),
        (xd - 0.03 * k, r - 0.08 * k),
        (xd - 0.05 * k, r - 0.036 * k),
        (-xo + 0.03 * k, r - 0.030 * k),
        (-xo - 0.004 * k, r - 0.012 * k),
        (-xo - 0.008 * k, r + 0.012 * k),
        (-xo + 0.004 * k, r + 0.018 * k),
    ];
    g.add(lathe(&back, 48, face));
    // The valve.
    let c = polar(xd + 0.014 * k, r - 0.052 * k, 0.4);
    g.add(tube(&[c, c + v(0.03 * k, -0.004, 0.0)], 0.0045 * k, 6, Mat::Rubber));
    g
}

fn rim(w: &Wheel, t: &Tire, disc: f64) -> Geo {
    let face = Mat::of(&w.m).unwrap_or(Mat::Rim);
    let side = Mat::of(&w.m2).unwrap_or(Mat::Rim);
    let lip = w.lip.as_deref().and_then(Mat::of).unwrap_or(face);
    let mut g = Geo::default();
    let r = t.rim;
    let xo = t.half * 0.82;
    let step = w.step.clamp(0.0, t.half);
    // Lip and barrel, seen from outside.
    let outer = [
        (xo - 0.012, r + 0.010),
        (xo - 0.002, r + 0.011),
        (xo + 0.002, r + 0.007),
        (xo + 0.002, r - 0.002),
        (xo - 0.003, r - 0.007),
        (xo - 0.016, r - 0.011),
        (xo - 0.030 - step, r - 0.017 - step * 0.08),
    ];
    let n = 72;
    g.add(lathe(&outer, n, lip));
    let barrel = [
        (xo - 0.030 - step, r - 0.017 - step * 0.08),
        (xo - 0.06 - step, r - 0.022 - step * 0.08),
        ((-step).min(xo - 0.08 - step).max(-xo * 0.6), r - 0.028),
        (-xo * 0.7, r - 0.022),
        (-xo, r - 0.010),
        (-xo - 0.002, r + 0.008),
        (-xo + 0.01, r + 0.010),
    ];
    g.add(lathe(&barrel, n, side));
    let deep = xo - 0.012 - step;
    let (r0, r1) = (w.hub * 0.55, r - 0.013 - step * 0.08);
    let front = |r: f64| -> f64 {
        let s = ((r - r0) / (r1 - r0)).clamp(0.0, 1.0);
        deep - w.dish * (1.0 - s).powf(1.7)
    };
    if w.steel {
        // A pressed disc with a raised ring and round holes shown dark.
        let p: Vec<(f64, f64)> = [
            (0.0, 0.0005),
            (0.0, w.hub),
            (0.016, w.hub + 0.018),
            (0.02, r * 0.56),
            (0.006, r * 0.70),
            (-0.01, r * 0.84),
            (0.0, r1 + 0.004),
        ]
        .iter()
        .map(|(x, r)| (x + deep - w.dish, *r))
        .collect();
        g.add(lathe(&p, 48, face).flipped());
        // Its back, seen from below the vehicle.
        let back: Vec<(f64, f64)> = p.iter().map(|(x, r)| (x - 0.004, *r)).collect();
        g.add(lathe(&back, 48, side));
        for k in 0..w.n {
            let a = k as f64 / w.n as f64 * TAU;
            let c = polar(deep - w.dish + 0.0015, r * 0.77, a);
            let h = disc_quads(r * 0.085, 12, Mat::Dark);
            g.add(h.moved(|p| p + c));
        }
    } else {
        for k in 0..w.n {
            for arm in &w.arms {
                let start = (k as f64 / w.n as f64) * TAU + arm.at.to_radians();
                let steps = 10;
                let mut rings: Vec<Vec<V>> = Vec::new();
                for s in 0..=steps {
                    let f = mix(arm.from, arm.to, s as f64 / steps as f64);
                    let rr = mix(r0, r1, f);
                    let a = start + arm.lean.to_radians() * smooth(0.0, 1.0, f);
                    // Wider where it runs into the hub and the rim.
                    let foot = 1.0 + 0.55 * f.powi(9) + 0.35 * (1.0 - f).powi(7);
                    let wide = mix(arm.w[0], arm.w[1], f) * foot / 2.0;
                    let dd = mix(arm.d[0], arm.d[1], f);
                    let b = (wide * 0.32).min(0.006);
                    let x = front(rr);
                    let radial = polar(0.0, 1.0, a);
                    // Across, square to the arm's own way.
                    let slope = arm.lean.to_radians() * rr / (r1 - r0) * 6.0 * f * (1.0 - f);
                    let across = (X.cross(radial) * -1.0 + radial * -slope).unit();
                    let at = |s: f64, back: f64| radial * rr + across * s + X * (x - back);
                    rings.push(vec![
                        at(-wide, b),
                        at(-wide + b, 0.0),
                        at(wide - b, 0.0),
                        at(wide, b),
                        at(wide * 0.93, dd * 0.6),
                        at(wide * 0.62, dd),
                        at(-wide * 0.62, dd),
                        at(-wide * 0.93, dd * 0.6),
                    ]);
                }
                let mut s = loft(&rings, [false, false], side);
                // The front of the spoke.
                for (i, m) in s.m.iter_mut().enumerate() {
                    if i % 8 == 1 {
                        *m = face;
                    }
                }
                let q = s.q[1];
                let out = s.face_normal(q).x > 0.0;
                g.add(if out { s } else { s.flipped() });
                // An arm that begins or stops on its way is closed there.
                for (ring, way, open) in
                    [(&rings[0], -1.0, arm.from > 0.01), (&rings[steps], 1.0, arm.to < 0.99)]
                {
                    if open {
                        let end = grid(3, 1, side, |i, j| ring[if j == 0 { i } else { 7 - i }]);
                        let mid = (ring[1] + ring[2]) * 0.5;
                        g.add(end.facing(v(0.0, mid.y, mid.z) * way));
                    }
                }
            }
        }
        // The hub the spokes meet in.
        let xh = front(w.hub * 0.8);
        let hub = [
            (xh - 0.045, w.hub * 0.98),
            (xh - 0.006, w.hub * 1.0),
            (xh - 0.001, w.hub * 0.95),
            (xh + 0.001, w.hub * 0.86),
            (xh + 0.001, w.hub * 0.42),
            (xh - 0.004, w.hub * 0.38),
        ];
        g.add(lathe(&hub, 40, face));
    }
    let xh = if w.steel { deep - w.dish } else { front(w.hub * 0.8) };
    if w.cover[0] > 0.0 {
        g.add(cover(w, deep + 0.004, r * w.cover[0].min(0.95)));
    } else if w.lock {
        let p = [
            (xh + 0.045, 0.012),
            (xh + 0.045, 0.024),
            (xh + 0.040, 0.029),
            (xh + 0.006, 0.033),
            (xh + 0.002, 0.044),
            (xh - 0.004, 0.046),
        ];
        g.add(lathe(&p, 12, Mat::Satin).flipped());
        g.add(disc_quads(0.013, 12, Mat::Dark).at(v(xh + 0.044, 0.0, 0.0)));
    } else {
        let c = w.hub * 0.40;
        let p =
            [(xh + 0.008, 0.001), (xh + 0.0075, c * 0.6), (xh + 0.005, c * 0.88), (xh - 0.002, c)];
        g.add(lathe(&p, 24, Mat::Gloss).flipped());
        let ring = [(xh + 0.0078, c * 0.60), (xh + 0.0088, c * 0.66), (xh + 0.0074, c * 0.72)];
        g.add(lathe(&ring, 24, Mat::Chrome).flipped());
        // The vehicle's own letter on the cap.
        let (ribbons, long) = font::ribbons(&w.cap, 0.2, 0.0);
        let h = c * 0.62;
        for l in ribbons.iter().filter(|l| l.len() > 1) {
            let s = grid(l.len() - 1, 1, Mat::Chrome, |i, j| {
                let q = l[i][j];
                v(xh + 0.0092, (q[1] - 0.5) * h, -(q[0] - long / 2.0) * h)
            });
            let out = s.face_normal(s.q[0]).x > 0.0;
            g.add(if out { s } else { s.flipped() });
        }
        for k in 0..w.nuts {
            let a = (k as f64 + 0.5) / w.nuts as f64 * TAU;
            let at = w.hub * 0.68;
            let pocket = disc_quads(0.0135, 12, Mat::Dark);
            let c = polar(xh + 0.0016, at, a);
            g.add(pocket.moved(|p| p + c));
            let nut = [(0.012, 0.0005), (0.012, 0.0075), (0.010, 0.0095), (0.0, 0.0098)];
            let c = polar(xh + 0.001, at, a);
            g.add(lathe(&nut, 6, Mat::Steel).flipped().moved(|p| p + c));
        }
    }
    // The valve.
    let c = polar(deep - 0.02, r - 0.03, 0.4);
    g.add(tube(&[c, c + v(0.028, -0.004, 0.0)], 0.004, 6, Mat::Rubber));
    if disc > 0.0 {
        g.add(brake_disc(disc, disc_x(t, w)));
    }
    g
}

/// A pressed cover: a dome with the vehicle's letter, a groove, ribs, and a
/// rolled edge of radius `r`; `x` is where the edge lies.
fn cover(w: &Wheel, x: f64, r: f64) -> Geo {
    let m = Mat::of(&w.cover_m).unwrap_or(Mat::Chrome);
    let up = w.cover[1];
    let mut p: Vec<(f64, f64)> = vec![(x + up, 0.0005)];
    p.extend((1..=6).map(|i| {
        let t = i as f64 / 6.0;
        (x + up * (1.0 - 0.45 * t * t), r * 0.46 * t)
    }));
    p.extend([
        (x + up * 0.40, r * 0.49),
        (x + up * 0.34, r * 0.53),
        (x + up * 0.42, r * 0.57),
        (x + up * 0.36, r * 0.70),
        (x + up * 0.24, r * 0.86),
        (x + up * 0.10, r * 0.93),
        (x + up * 0.16, r * 0.965),
        (x, r),
        (x - 0.010, r * 0.995),
    ]);
    let mut g = lathe(&p, 64, m).flipped();
    for k in 0..w.ribs {
        let a = k as f64 / w.ribs as f64 * TAU;
        let long = r * 0.24;
        let rib = rbox([0.006, long, (r * 0.05).min(0.012)], 0.0022, m);
        g.add(rib.moved(|p| turn(p + v(x + up * 0.30, r * 0.735, 0.0), X, a)));
    }
    let (ribbons, long) = font::ribbons(&w.cap, 0.2, 0.0);
    let h = r * 0.30;
    for l in ribbons.iter().filter(|l| l.len() > 1).map(|l| short(l, 0.2)) {
        let s = grid(l.len() - 1, 1, Mat::Dark, |i, j| {
            let q = l[i][j];
            let (y, z) = ((q[1] - 0.5) * h, -(q[0] - long / 2.0) * h);
            let t = (y * y + z * z) / (r * 0.46 * r * 0.46);
            v(x + up * (1.0 - 0.45 * t) + 0.0010, y, z)
        });
        g.add(if s.face_normal(s.q[0]).x > 0.0 { s } else { s.flipped() });
    }
    g
}

/// A letter's stroke in pieces no longer than `most`: a long one would sink
/// into a dome between its ends.
fn short(stroke: &[[[f64; 2]; 2]], most: f64) -> Vec<[[f64; 2]; 2]> {
    let mut out = vec![stroke[0]];
    for w in stroke.windows(2) {
        let far = |k: usize| (w[1][k][0] - w[0][k][0]).hypot(w[1][k][1] - w[0][k][1]);
        let n = (far(0).max(far(1)) / most).ceil().max(1.0);
        out.extend(
            (1..=n as usize)
                .map(|i| [0, 1].map(|k| [0, 1].map(|d| mix(w[0][k][d], w[1][k][d], i as f64 / n)))),
        );
    }
    out
}

/// The white band on the tyre's side: it follows the wall a hair above it.
fn white(w: &Wheel, t: &Tire) -> Geo {
    if w.white[1] <= w.white[0] {
        return Geo::default();
    }
    let m = Mat::of(&w.white_m).unwrap_or(Mat::Tone12);
    let n = 8;
    let g = grid(72, n, m, |i, j| {
        let k = mix(w.white[0], w.white[1], j as f64 / n as f64);
        let r = t.rim + (t.r - t.rim) * k;
        let up = if j == 0 || j == n { -0.0004 } else { 0.0016 };
        polar(t.side_x(r) + up, r, (i % 72) as f64 / 72.0 * TAU)
    });
    let out = g.face_normal(g.q[0]).x > 0.0;
    if out { g } else { g.flipped() }.shaded(60.0)
}

/// A round flat face looking along +X, in quads.
fn disc_quads(r: f64, n: usize, m: Mat) -> Geo {
    let ring: Vec<V> = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * TAU;
            v(0.0, r * a.cos(), r * a.sin())
        })
        .collect();
    let c = cap_of(&ring, m);
    let out = c.face_normal(c.q[0]).x > 0.0;
    if out { c } else { c.flipped() }
}

fn disc_x(t: &Tire, w: &Wheel) -> f64 {
    (t.half * 0.82 - w.dish - w.step - 0.085).max(-t.half * 0.4)
}

fn brake_disc(r: f64, x: f64) -> Geo {
    let mut g = Geo::default();
    let (thick, inner) = (0.016, r * 0.60);
    let ring = [
        (x - thick, inner),
        (x - thick, r - 0.002),
        (x - thick + 0.002, r),
        (x - 0.004, r),
        (x - 0.004, r - 0.012),
        (x + 0.004, r - 0.012),
        (x + 0.004, r),
        (x + thick - 0.002, r),
        (x + thick, r - 0.002),
        (x + thick, r * 0.8),
        (x + thick, inner),
    ];
    g.add(lathe(&ring, 60, Mat::Disc));
    // Closed towards the axle, which is seen from below.
    let shut = disc_quads(inner + 0.002, 24, Mat::Dark).flipped();
    g.add(shut.at(v(x - thick + 0.003, 0.0, 0.0)));
    let bell = [
        (x + thick - 0.002, inner + 0.004),
        (x + thick + 0.004, inner - 0.004),
        (x + thick + 0.024, inner - 0.012),
        (x + thick + 0.028, inner - 0.02),
        (x + thick + 0.028, 0.03),
    ];
    g.add(lathe(&bell, 40, Mat::RimDark));
    // Drilled in slanting rows.
    let mut holes = Geo::default();
    for k in 0..24 {
        for (j, s) in [0.67, 0.77, 0.88].iter().enumerate() {
            let a = (k as f64 + j as f64 * 0.22) / 24.0 * TAU;
            let c = polar(x + thick + 0.0003, r * s, a);
            holes.add_same(
                disc_quads(0.0036, 8, Mat::Dark).moved(|p| p + c).laid(|p| [p.y + r, p.z + r]),
            );
        }
    }
    g.add(holes);
    g
}

/// The brake caliper, for the hub: it steers but does not spin. Modelled on
/// the left; for the right side `way` is -1,
/// so that its letters read well once it is mirrored.
pub(crate) fn caliper(a: &Axle, w: &Wheel, way: f64) -> Geo {
    if a.disc <= 0.0 {
        return Geo::default();
    }
    let (high, _) = tread(&w.tread, a.r);
    let t = Tire::new(a.r, a.w, a.rim, high, false);
    let x = disc_x(&t, w);
    let mut g = Geo::default();
    if a.open {
        // A wheel that stands free shows its inner side: a drum round the
        // brake closes it.
        let (r, xi) = (a.rim - 0.0295, -t.half * 0.82);
        let p = [
            (xi - 0.020, 0.0005),
            (xi - 0.020, r * 0.34),
            (xi - 0.012, r * 0.80),
            (xi - 0.002, r * 0.95),
            (xi + 0.020, r),
            (x - 0.062, r),
            (x - 0.056, r * 0.97),
            (x - 0.056, 0.0005),
        ];
        let drum = lathe(&p, 48, Mat::Carbon);
        // Its inner face looks to the middle of the vehicle.
        let inwards = drum.face_normal(drum.q[0]).x < 0.0;
        g.add(if inwards { drum } else { drum.flipped() });
    }
    let at = a.caliper.to_radians();
    let half = 0.50;
    let steps = 14;
    let (lo, hi) = (a.disc * 0.62, (a.disc + 0.017).min(a.rim - 0.028));
    let mut rings = Vec::new();
    for s in 0..=steps {
        let f = s as f64 / steps as f64 * 2.0 - 1.0;
        let end = (1.0 - f.abs().powi(6)).max(0.0);
        let (xa, xb) = (x - 0.045, x + 0.052);
        let l = mix(mix(lo, hi, 0.35), lo, end);
        let ring = bar_section(xb - xa, hi - l, 0.012);
        rings.push(
            ring.iter()
                .map(|q| {
                    polar((xa + xb) / 2.0 + q[0] * mix(0.8, 1.0, end), l + q[1], at + f * half)
                })
                .collect::<Vec<V>>(),
        );
    }
    let body = loft(&rings, [true, true], Mat::Caliper);
    let mid = body.p.iter().fold(V::default(), |a, b| a + *b) * (1.0 / body.p.len() as f64);
    let q = body.q[body.q.len() / 2];
    let c = body.p[q[0] as usize];
    let out = body.face_normal(q).dot(c - mid) > 0.0;
    g.add(if out { body } else { body.flipped() });
    // Ribs, bolts and the name.
    for f in [-0.62, 0.0, 0.62] {
        let c = polar(x + 0.004, hi + 0.001, at + f * half);
        g.add(
            rbox([0.09, 0.008, 0.02], 0.003, Mat::Caliper)
                .moved(|p| turn(p, X, -(at + f * half) + TAU / 4.0) + c),
        );
    }
    for f in [-0.8, 0.8] {
        let c = polar(x + 0.052, mix(lo, hi, 0.5), at + f * half);
        let bolt = [(0.006, 0.0005), (0.006, 0.006), (0.0, 0.0065)];
        g.add(lathe(&bolt, 6, Mat::Steel).flipped().moved(|p| p + c));
    }
    let (ribbons, long) = font::ribbons("SPORT", 0.18, 0.1);
    let h = (hi - lo) * 0.30;
    let r = mix(lo, hi, 0.40);
    for l in ribbons.iter().filter(|l| l.len() > 1) {
        let s = grid(l.len() - 1, 1, Mat::Plate, |i, j| {
            let q = l[i][j];
            polar(x + 0.0528, r + q[1] * h, at + (q[0] - long / 2.0) * way * h / r)
        });
        g.add(s.facing(X));
    }
    g.shaded(38.0)
}

/// A whole wheel, modelled on the left; `way` as for the caliper.
pub(crate) fn wheel(a: &Axle, w: &Wheel, way: f64) -> Geo {
    let (high, rows) = tread(&w.tread, a.r);
    let square = matches!(
        w.tread.as_str(),
        "slick" | "truck" | "tractor" | "loader" | "rock" | "turf" | "solid"
    );
    let t = Tire::new(a.r, a.w, a.rim, high, square);
    let mut g = tire(&t, &rows, &w.tread, &w.text, way).shaded(34.0);
    let mut r = if w.heavy { heavy(w, &t) } else { rim(w, &t, a.disc) };
    if a.dual {
        // The outer rim is deep, the inner tyre stands right behind it.
        let o = v(-(a.w + 0.035), 0.0, 0.0);
        let inner = tire(&t, &rows, &w.tread, "", way).shaded(34.0).at(o);
        g.add(inner);
        r.add(lathe(&[(o.x - t.half * 0.8, a.rim), (o.x + t.half, a.rim - 0.02)], 40, Mat::Dark));
    }
    g.add(r.shaded(36.0));
    g.add(white(w, &t));
    g
}
