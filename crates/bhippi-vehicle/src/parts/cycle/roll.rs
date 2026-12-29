//! What rolls: tyres, rims, spokes, brakes, chain wheels and chains.

use std::f64::consts::{PI, TAU};

use super::*;
use crate::font;
use crate::parts::trim::mat;

/// A groove of a tread: where it lies in one of the pattern's repeats, and
/// across from -1 to 1. Beyond 0 and 1 it goes all the way round.
type Cut = [f64; 4];

struct Tread {
    reps: usize,
    depth: f64,
    /// How far (radians) the pattern runs ahead at the edge, and how it bends.
    sweep: P2,
    cuts: Vec<Cut>,
    knobs: Vec<Knob>,
}

/// A row of knobs: how many round it, where (0 to 1), across from the
/// middle, half its breadth, its length as a share of a step.
struct Knob {
    n: usize,
    phase: f64,
    u: f64,
    half: f64,
    long: f64,
}

fn tread(kind: &str) -> Result<Tread, String> {
    let t = |reps: usize, depth: f64, sweep: P2, cuts: &[Cut]| Tread {
        reps,
        depth,
        sweep,
        cuts: cuts.to_vec(),
        knobs: Vec::new(),
    };
    let row = |n: usize, phase: f64, u: f64, half: f64, long: f64| Knob { n, phase, u, half, long };
    Ok(match kind {
        "slick" | "bicycle" => t(1, 0.0, [0.0, 1.0], &[]),
        "sport" => t(
            9,
            0.0042,
            [-0.40, 1.5],
            &[
                [0.050, 0.086, 0.07, 0.86],
                [0.550, 0.586, -0.86, -0.07],
                [0.300, 0.326, 0.38, 0.93],
                [0.800, 0.826, -0.93, -0.38],
            ],
        ),
        "cruiser" => t(
            16,
            0.0055,
            [-0.16, 1.2],
            &[
                [-1.0, 2.0, -0.030, 0.030],
                [0.080, 0.150, 0.14, 0.90],
                [0.580, 0.650, -0.90, -0.14],
                [0.330, 0.365, 0.34, 0.72],
                [0.830, 0.865, -0.72, -0.34],
            ],
        ),
        "city" => t(
            18,
            0.0042,
            [0.20, 1.1],
            &[
                [0.080, 0.170, 0.05, 0.88],
                [0.580, 0.670, -0.88, -0.05],
                [0.360, 0.410, 0.45, 0.95],
                [0.860, 0.910, -0.95, -0.45],
            ],
        ),
        "classic" => t(
            30,
            0.0050,
            [0.0, 1.0],
            &[
                [-1.0, 2.0, -0.035, 0.035],
                [-1.0, 2.0, 0.31, 0.37],
                [-1.0, 2.0, -0.37, -0.31],
                [0.10, 0.20, 0.42, 0.92],
                [0.60, 0.70, -0.92, -0.42],
            ],
        ),
        "knob" => Tread {
            knobs: vec![
                row(26, 0.00, 0.0, 0.17, 0.46),
                row(26, 0.50, 0.30, 0.13, 0.48),
                row(26, 0.50, -0.30, 0.13, 0.48),
                row(26, 0.00, 0.60, 0.12, 0.52),
                row(26, 0.00, -0.60, 0.12, 0.52),
                row(26, 0.50, 0.90, 0.10, 0.50),
                row(26, 0.50, -0.90, 0.10, 0.50),
            ],
            ..t(1, 0.013, [0.0, 1.0], &[])
        },
        "trail" => Tread {
            knobs: vec![
                row(34, 0.00, 0.16, 0.14, 0.74),
                row(34, 0.50, -0.16, 0.14, 0.74),
                row(34, 0.25, 0.50, 0.14, 0.74),
                row(34, 0.75, -0.50, 0.14, 0.74),
                row(34, 0.60, 0.85, 0.13, 0.72),
                row(34, 0.10, -0.85, 0.13, 0.72),
            ],
            ..t(1, 0.0075, [0.0, 1.0], &[])
        },
        other => {
            return Err(format!(
                "no tread {other}; there are: sport, cruiser, city, classic, knob, trail, slick, \
                 bicycle"
            ));
        }
    })
}

/// Stops across a range with a wall at both edges of every cut, none further
/// apart than `most`.
fn stops(lo: f64, hi: f64, cuts: &[P2], wall: f64, most: f64) -> Vec<f64> {
    let mut p = vec![lo, hi];
    for c in cuts {
        let wall = wall.min((c[1] - c[0]) * 0.3);
        p.extend([c[0], c[0] + wall, c[1] - wall, c[1]]);
    }
    p.retain(|x| (lo..=hi).contains(x));
    p.sort_by(f64::total_cmp);
    p.dedup_by(|a, b| (*a - *b).abs() < wall * 0.15);
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        let n = ((w[1] - w[0]) / most).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| mix(w[0], w[1], k as f64 / n as f64)));
    }
    out
}

/// A round tyre's outline.
struct Tire {
    half: f64,
    r: f64,
    w: f64,
    rim: f64,
    crown: f64,
    /// From the tread's edge down to the rim: (x, r).
    side: Vec<V>,
}

impl Tire {
    fn new(w: &Wheel, b: f64) -> Tire {
        let half = w.w / 2.0;
        let edge = w.r - w.crown * w.w;
        let h = (edge - w.rim).max(0.004);
        let p = [
            v(half, edge, 0.0),
            v(half * 1.004, edge - h * 0.10, 0.0),
            v(mix(half, b, 0.16), edge - h * 0.36, 0.0),
            v(mix(half, b, 0.55), edge - h * 0.68, 0.0),
            v(b + 0.0025, w.rim + h * 0.13, 0.0),
            v(b - 0.0015, w.rim + 0.001, 0.0),
        ];
        let side = spline(&p, &[], false, 3);
        Tire { half, r: w.r, w: w.w, rim: w.rim, crown: w.crown, side }
    }
    /// The tread's radius at a share across.
    fn top(&self, u: f64) -> f64 {
        self.r - self.crown * self.w * u.abs().powf(2.15)
    }
    fn side_x(&self, r: f64) -> f64 {
        for w in self.side.windows(2) {
            if (w[1].y..=w[0].y).contains(&r) {
                return mix(w[1].x, w[0].x, (r - w[1].y) / (w[0].y - w[1].y).max(1e-9));
            }
        }
        self.half
    }
}

/// Turned over when it does not look away from the axle.
fn away(g: Geo) -> Geo {
    let sum: f64 = (g.q.iter())
        .map(|q| {
            let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]);
            g.face_normal(*q).dot(v(0.0, mid.y, mid.z))
        })
        .sum();
    if sum < 0.0 { g.flipped() } else { g }
}

fn tire(w: &Wheel, t: &Tire) -> Result<Geo, String> {
    let kind = tread(&w.tread)?;
    let around: Vec<P2> = kind.cuts.iter().map(|c| [c[0], c[1]]).collect();
    let across: Vec<P2> = kind.cuts.iter().map(|c| [c[2], c[3]]).collect();
    let period = TAU / kind.reps as f64 * t.r;
    let (wa, wu) = (0.0016 / period, 0.0016 / t.half);
    let a = stops(0.0, 1.0, &around, wa, (TAU * t.r / 104.0 / period).min(1.0 / 3.0));
    let u = stops(-1.0, 1.0, &across, wu, 0.17);
    let sunk = |a: f64, u: f64| -> bool {
        kind.cuts.iter().any(|c| {
            let wa = wa.min((c[1] - c[0]) * 0.3) * 0.9;
            let wu = wu.min((c[3] - c[2]) * 0.3) * 0.9;
            (c[0] + wa..=c[1] - wa).contains(&a) && (c[2] + wu..=c[3] - wu).contains(&u)
        })
    };
    // The floor between knobs lies lower than their tops.
    let low = if kind.knobs.is_empty() { 0.0 } else { kind.depth };
    let mut rows: Vec<P3> = t.side.iter().skip(1).rev().map(|p| [-p.x, p.y, -1.0]).collect();
    let first = rows.len();
    rows.extend(u.iter().map(|u| [u * t.half, t.top(*u) - low * (1.0 - u.abs().powi(8)), *u]));
    let last = rows.len();
    rows.extend(t.side.iter().skip(1).map(|p| [p.x, p.y, 1.0]));
    let per = a.len() - 1;
    let nu = per * kind.reps;
    let side = mat(&w.side)?;
    let ahead = |u: f64| kind.sweep[0] * u.abs().powf(kind.sweep[1]);
    let mut g = grid(nu, rows.len() - 1, Mat::Tire, |i, j| {
        let i = i % nu;
        let (rep, at) = (i / per, a[i % per]);
        let [x, r, u] = rows[j];
        let cut = (first..last).contains(&j) && sunk(at, u);
        let turn = (rep as f64 + at) / kind.reps as f64 * TAU + ahead(u);
        polar(x, r - if cut { kind.depth } else { 0.0 }, turn)
    });
    if side != Mat::Tire {
        for (k, m) in g.m.iter_mut().enumerate() {
            let j = k / nu;
            if j < first || j + 1 >= last {
                *m = side;
            }
        }
    }
    let mut g = away(g).shaded(32.0);
    if !kind.knobs.is_empty() {
        g.add(knobs(&kind, t).shaded(30.0));
    }
    // Two raised rings on each side, and its name.
    let wall = t.side[0].y - t.rim;
    let mut more = Geo::default();
    if wall > 0.03 {
        for at in [0.22, 0.86] {
            let r = t.rim + wall * at;
            let ring = [(-0.0022, 0.0), (-0.0010, 0.0007), (0.0010, 0.0007), (0.0022, 0.0)];
            let one = grid(72, 3, side, |i, j| {
                let (dr, up) = ring[j];
                polar(t.side_x(r + dr) + up, r + dr, (i % 72) as f64 / 72.0 * TAU)
            });
            more.add(one.facing(X));
        }
        let high = (wall * 0.27).clamp(0.007, 0.022);
        let r = t.rim + wall * 0.42;
        let words: Vec<&str> = w.text.split('|').filter(|w| !w.is_empty()).collect();
        for (k, word) in words.iter().enumerate() {
            let (ribbons, long) = font::ribbons(word, 0.17, 0.12);
            let mid = (k as f64 + 0.25) * TAU / words.len() as f64;
            for l in ribbons.iter().filter(|l| l.len() > 1) {
                let s = grid(l.len() - 1, 1, Mat::Letter, |i, j| {
                    let q = l[i][j];
                    let rr = r + q[1] * high;
                    let a = mid + (q[0] - long / 2.0) * high / (r + high / 2.0);
                    polar(t.side_x(rr) + 0.0008, rr, a)
                });
                more.add(s.facing(X));
            }
        }
    }
    let other = more.clone().moved(|p| v(-p.x, p.y, -p.z));
    more.add(other);
    if !more.p.is_empty() {
        g.add(more.shaded(40.0));
    }
    Ok(g)
}

/// The knobs of a tyre for soft ground.
fn knobs(kind: &Tread, t: &Tire) -> Geo {
    let mut g = Geo::default();
    let island = 0;
    for row in &kind.knobs {
        for k in 0..row.n {
            let step = TAU / row.n as f64;
            let mid = (k as f64 + row.phase) * step;
            let half = step * row.long / 2.0;
            // Across along the crown, round the axle, up from the floor.
            let at = |a: f64, b: f64, up: f64| -> V {
                let u = row.u + a * row.half;
                let e = 0.02;
                let (p, q) = (
                    v((u - e) * t.half, t.top((u - e).clamp(-1.0, 1.0)), 0.0),
                    v((u + e) * t.half, t.top((u + e).clamp(-1.0, 1.0)), 0.0),
                );
                let d = (q - p).unit();
                let n = v(-d.y, d.x, 0.0);
                let c =
                    v(u * t.half, t.top(u.clamp(-1.0, 1.0)), 0.0) - n * (kind.depth * (1.0 - up));
                polar(c.x, c.y, mid + b * half)
            };
            let top = 0.84;
            let mut one = grid(1, 1, Mat::Tire, |i, j| {
                at(top * (i as f64 * 2.0 - 1.0), top * (j as f64 * 2.0 - 1.0), 1.0)
            });
            let round = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            one.add_same(grid(4, 1, Mat::Tire, |i, j| {
                let (a, b) = round[i % 4];
                let s = if j == 0 { 1.0 } else { top };
                at(a * s, b * s, if j == 0 { -0.12 } else { 1.0 })
            }));
            let c = at(0.0, 0.0, 0.2);
            for q in 0..one.q.len() {
                let f = one.q[q];
                let m = f.iter().fold(V::default(), |a, i| a + one.p[*i as usize]) * 0.25;
                if one.face_normal(f).dot(m - c) < 0.0 {
                    one.q[q] = [f[3], f[2], f[1], f[0]];
                }
            }
            one.isl.iter_mut().for_each(|i| *i = island);
            g.add_same(one);
        }
    }
    g
}

/// The rim, from one edge under its well to the other.
fn rim(w: &Wheel, b: f64) -> Result<Geo, String> {
    let (r, d) = (w.rim, w.deep);
    let slim = d > b * 1.15;
    let half: Vec<(f64, f64)> = if slim {
        vec![
            (b - 0.0022, r + 0.0034),
            (b - 0.0004, r + 0.0032),
            (b, r + 0.0010),
            (b * 1.03, r - d * 0.18),
            (b * 1.05, r - d * 0.36),
            (b * 0.98, r - d * 0.56),
            (b * 0.80, r - d * 0.76),
            (b * 0.52, r - d * 0.92),
            (b * 0.22, r - d),
        ]
    } else {
        vec![
            (b - 0.0040, r + 0.0060),
            (b - 0.0008, r + 0.0058),
            (b + 0.0010, r + 0.0036),
            (b + 0.0010, r - 0.0044),
            (b - 0.0024, r - 0.0090),
            (b - 0.0090, r - 0.0118),
            (b * 0.70, r - d * 0.62),
            (b * 0.52, r - d * 0.90),
            (b * 0.30, r - d),
        ]
    };
    let mut p = half.clone();
    p.extend(half.iter().rev().map(|(x, r)| (-x, *r)));
    let mut g = lathe(&p, 84, mat(&w.m)?);
    if !w.line.is_empty() {
        let m = mat(&w.line)?;
        let ring = if slim {
            [(b * 1.045 + 0.0004, r - d * 0.30), (b * 1.055 + 0.0004, r - d * 0.38)]
        } else {
            [(b + 0.0013, r + 0.0022), (b + 0.0013, r - 0.0036)]
        };
        let one = lathe(&ring, 84, m).facing(X);
        let other = one.clone().moved(|p| v(-p.x, p.y, -p.z));
        g.add(one);
        g.add(other);
    }
    Ok(g)
}

fn cast(w: &Wheel) -> Result<Geo, String> {
    let m = mat(&w.m2)?;
    let mut g = Geo::default();
    // A deep rim is narrow at its edge: the arms have to reach well into it.
    let into = if w.deep > 0.035 { w.deep * 0.45 } else { 0.005 };
    let (r0, r1) = (w.hub[0] * 0.90, w.rim - w.deep + into);
    let arms: &[f64] = if w.fork > 0.0 { &[-1.0, 1.0] } else { &[0.0] };
    let stop = [0.0, 0.04, 0.10, 0.18, 0.30, 0.45, 0.60, 0.74, 0.85, 0.93, 0.975, 1.0];
    for k in 0..w.n {
        for s in arms {
            let mid = k as f64 / w.n as f64 * TAU;
            let near = s * (w.spoke[0] * 0.42 / w.hub[0].max(0.02));
            let far = s * w.fork.to_radians() / 2.0 + w.lean.to_radians();
            let rings: Vec<Vec<V>> = stop
                .iter()
                .map(|t| {
                    let a = mid + mix(near, far, *t);
                    let flare = 1.0 + 0.55 * (-t / 0.07).exp() + 0.9 * (-(1.0 - t) / 0.055).exp();
                    let wide = mix(w.spoke[0], w.spoke[1], *t) * flare;
                    let deep =
                        mix(w.spoke[2], w.spoke[3], *t) * (1.0 + 0.35 * (-(1.0 - t) / 0.06).exp());
                    let c = polar(0.0, mix(r0, r1, *t), a);
                    let round = polar(0.0, 1.0, a + PI / 2.0);
                    plate(wide, deep, wide.min(deep) * 0.34, 3)
                        .iter()
                        .map(|q| c + round * q[0] + X * q[1])
                        .collect()
                })
                .collect();
            let one = outward(loft(&rings, [false, false], m));
            alike(&mut g, one, 0);
        }
    }
    Ok(g)
}

fn wires(w: &Wheel, b: f64) -> Result<Geo, String> {
    let m = mat(&w.m2)?;
    let mut g = Geo::default();
    let half = w.n / 2;
    let (rf, xf) = (w.hub[0] * 0.90, w.hub[1] * 0.62);
    let foot = w.rim - w.deep;
    for k in 0..w.n {
        let (s, i) = (if k % 2 == 0 { 1.0 } else { -1.0 }, k / 2);
        let step = TAU / half as f64;
        let way = if i % 2 == 0 { 1.0 } else { -1.0 };
        let a0 = (i as f64 + if s > 0.0 { 0.0 } else { 0.5 }) * step;
        let a1 = a0 + way * w.cross * step * 0.5;
        // In turns on the outer and the inner side of the flange.
        let x0 = s * (xf + way * 0.0026);
        let from = polar(x0, rf, a0);
        let to = polar(s * b * 0.14, foot + 0.004, a1);
        let line = (to - from).unit();
        let mut one = tube(&[from, to], w.spoke[0].min(0.0026), 6, m);
        let nip = [(-0.017, 0.0021), (-0.016, 0.0030), (-0.002, 0.0032), (0.0, 0.0040)];
        one.add(set(lathe(&nip, 8, m), to, line, X));
        one.add(set(dome(0.0036, m), polar(s * (xf + way * 0.0030), rf, a0), X * (s * way), Y));
        alike(&mut g, one, 0);
    }
    Ok(g)
}

pub(super) fn wheel(w: &Wheel) -> Result<Geo, String> {
    let bare = w.style == "ring";
    if w.r <= w.rim || (!bare && w.rim <= w.hub[0]) {
        return Err("a wheel needs r > rim > its hub".into());
    }
    let b = if w.rim_w > 0.0 { w.rim_w } else { w.w * 0.72 } / 2.0;
    let mut g = tire(w, &Tire::new(w, b))?;
    let mut r = rim(w, b)?;
    if bare {
        // Tyre and rim alone: a wheel that runs without a hub.
        g.add(r.shaded(36.0));
        return Ok(g.at(V::of(w.at)));
    }
    let hub_m = mat(&w.hub_m)?;
    let (rh, h, ax) = (w.hub[0], w.hub[1], w.axle);
    match w.style.as_str() {
        "wire" => {
            r.add(wires(w, b)?);
            let f = h * 0.62;
            let p = [
                (-h, ax),
                (-h, rh * 0.42),
                (-h * 0.86, rh * 0.50),
                (-f - 0.004, rh * 0.56),
                (-f - 0.0028, rh * 0.99),
                (-f - 0.0012, rh * 1.02),
                (-f + 0.0012, rh * 1.02),
                (-f + 0.0028, rh * 0.99),
                (-f + 0.006, rh * 0.60),
                (-f * 0.55, rh * 0.50),
                (0.0, rh * 0.48),
            ];
            let mut q = p.to_vec();
            q.extend(p.iter().rev().skip(1).map(|(x, r)| (-x, *r)));
            r.add(lathe(&q, 40, hub_m));
        }
        "disc" => {
            let m = mat(&w.m2)?;
            let foot = w.rim - w.deep * 0.8;
            let p = [
                (b * 0.42, foot),
                (b * 0.50, foot * 0.96),
                (b * 0.62, mix(rh, foot, 0.62)),
                (h * 0.72, mix(rh, foot, 0.22)),
                (h * 0.86, rh * 1.05),
                (h, rh * 0.92),
                (h, ax),
            ];
            let one = lathe(&p, 72, m).facing(X);
            r.add(one.clone().moved(|p| v(-p.x, p.y, -p.z)));
            r.add(one);
        }
        "cast" => {
            r.add(cast(w)?);
            let p = [
                (-h, ax),
                (-h, rh * 0.60),
                (-h + 0.003, rh * 0.68),
                (-h * 0.76, rh * 0.74),
                (-h * 0.58, rh * 0.98),
                (-h * 0.50, rh * 1.02),
                (0.0, rh * 0.96),
            ];
            let mut q = p.to_vec();
            q.extend(p.iter().rev().skip(1).map(|(x, r)| (-x, *r)));
            r.add(lathe(&q, 40, hub_m));
        }
        other => return Err(format!("no wheel {other}; there are: cast, wire, disc, ring")),
    }
    // Its bearings' seals, and the axle through it.
    let e = rh * if w.style == "wire" { 0.40 } else { 0.57 };
    let seal = [(h, e), (h + 0.0008, e - 0.0008), (h + 0.0010, e * 0.8), (h + 0.0004, ax)];
    let one = lathe(&seal, 32, Mat::Rubber).facing(X);
    r.add(one.clone().moved(|p| v(-p.x, p.y, -p.z)));
    r.add(one);
    let far = h + 0.010;
    let rod = [(-far, 0.0002), (-far, ax), (far, ax), (far, 0.0002)];
    r.add(lathe(&rod, 20, Mat::Steel));
    g.add(r.shaded(36.0));
    Ok(g.at(V::of(w.at)))
}

/// Cells of a ring, each with a round hole through it (radius 0: none).
struct Ring<F: Fn(f64) -> f64> {
    r0: f64,
    r1: F,
    n: usize,
    rows: usize,
    hole: f64,
    /// Every side of a cell in so many; a hole has four times as many sides.
    fine: usize,
    /// How far each row stands ahead of the one within, in cells.
    lean: f64,
    thick: f64,
}

impl<F: Fn(f64) -> f64> Ring<F> {
    fn made(&self, m: Mat) -> Geo {
        let s = self.fine;
        let (nu, nv) = (self.n * s, self.rows * s);
        let at = |i: usize, j: usize, x: f64| -> V {
            let t = j as f64 / nv as f64;
            let a = ((i % nu) as f64 / s as f64 + self.lean * t * self.rows as f64) / self.n as f64
                * TAU;
            polar(x, mix(self.r0, (self.r1)(a), t), a)
        };
        let h = self.thick / 2.0;
        let mut g = Geo::default();
        let mut walls = Geo::default();
        for x in [h, -h] {
            let mut face = Geo::default();
            for j in 0..=nv {
                for i in 0..nu {
                    let p = at(i, j, x);
                    face.vert(p, [p.z + self.r0 * 3.0, p.y + self.r0 * 3.0], 0);
                }
            }
            let id = |i: usize, j: usize| (j * nu + i % nu) as u32;
            for cj in 0..self.rows {
                for ci in 0..self.n {
                    let (i0, j0) = (ci * s, cj * s);
                    if self.hole <= 0.0 {
                        for (a, b) in (0..s).flat_map(|b| (0..s).map(move |a| (a, b))) {
                            let (i, j) = (i0 + a, j0 + b);
                            face.quad([id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)], m);
                        }
                        continue;
                    }
                    let mut round: Vec<(usize, usize)> = Vec::new();
                    round.extend((0..s).map(|a| (i0 + a, j0)));
                    round.extend((0..s).map(|b| (i0 + s, j0 + b)));
                    round.extend((0..s).map(|a| (i0 + s - a, j0 + s)));
                    round.extend((0..s).map(|b| (i0, j0 + s - b)));
                    let k = round.len();
                    let ids: Vec<u32> = round.iter().map(|(i, j)| id(*i, *j)).collect();
                    let c = ids.iter().fold(V::default(), |a, i| a + face.p[*i as usize])
                        * (1.0 / k as f64);
                    let edge: Vec<u32> = (0..k)
                        .map(|q| {
                            // Even steps round the hole.
                            let first = face.p[ids[0] as usize] - c;
                            let next = face.p[ids[1] as usize] - c;
                            let way = first.cross(next).x.signum();
                            let d = turn(first.unit(), X * way, q as f64 / k as f64 * TAU);
                            let p = c + d * self.hole;
                            face.vert(p, [p.z + self.r0 * 3.0, p.y + self.r0 * 3.0], 0)
                        })
                        .collect();
                    for q in 0..k {
                        let n = (q + 1) % k;
                        face.quad([ids[q], ids[n], edge[n], edge[q]], m);
                    }
                    if x > 0.0 {
                        let e: Vec<V> = edge.iter().map(|i| face.p[*i as usize]).collect();
                        let wall = grid(k, 1, m, |i, j| {
                            e[i % k] - X * if j == 0 { 0.0 } else { self.thick }
                        });
                        // It looks at the hole's middle.
                        let q = wall.q[0];
                        let mid = (wall.p[q[0] as usize] + wall.p[q[2] as usize]) * 0.5;
                        let to = c - X * h - mid;
                        let over = wall.face_normal(q).dot(to) < 0.0;
                        let wall = if over { wall.flipped() } else { wall };
                        alike(&mut walls, wall, 0);
                    }
                }
            }
            g.add(face.facing(X * x));
        }
        g.add(walls);
        // Its outer and its inner edge.
        for (j, out) in [(nv, true), (0, false)] {
            let e = grid(nu, 1, m, |i, k| at(i, j, if k == 0 { -h } else { h }));
            let e = away(e);
            g.add(if out { e } else { e.flipped() });
        }
        g
    }
}

pub(super) fn disc(d: &Disc) -> Result<Geo, String> {
    let m = mat(&d.m)?;
    let m2 = mat(&d.m2)?;
    let wave = d.wave;
    let mut g = Ring {
        r0: d.inner,
        r1: |a: f64| d.r - wave[1] * (0.5 + 0.5 * (a * wave[0]).cos()).powi(2),
        n: (d.holes[0] as usize).max(12),
        rows: (d.holes[1] as usize).max(1),
        hole: d.holes[2],
        fine: 3,
        lean: 0.30,
        thick: d.thick,
    }
    .made(m);
    // The carrier: a ring at its foot, arms out to the disc, a button on
    // each where the two are joined.
    let foot = -d.step;
    let t = 0.0055;
    let rf = d.hub;
    let p = [
        (foot - t / 2.0, rf * 0.60),
        (foot - t / 2.0, rf),
        (foot + t / 2.0, rf),
        (foot + t / 2.0, rf * 0.60),
        (foot - t / 2.0, rf * 0.60),
    ];
    g.add(outward(lathe(&p, 48, m2)));
    for k in 0..d.arms {
        let a = k as f64 / d.arms as f64 * TAU;
        let sw = 0.16;
        let end = d.inner - 0.004;
        let rings: Vec<Vec<V>> = [0.0, 0.25, 0.55, 0.82, 1.0]
            .iter()
            .map(|s| {
                let r = mix(rf * 0.94, end, *s);
                let x = mix(foot, 0.0, smooth(0.1, 0.9, *s));
                let wide = mix(rf * TAU / d.arms as f64 * 0.62, 0.0135, smooth(0.0, 0.8, *s));
                let turn = a + sw * (*s - 1.0);
                let c = polar(x, r, turn);
                let round = polar(0.0, 1.0, turn + PI / 2.0);
                plate(wide, t, 0.0014, 1).iter().map(|q| c + round * q[0] + X * q[1]).collect()
            })
            .collect();
        g.add(outward(loft(&rings, [true, true], m2)));
        let b = 0.0078;
        let x = d.thick / 2.0 + 0.0012;
        let p = [
            (-x, 0.0002),
            (-x, b),
            (x, b),
            (x, b * 0.55),
            (x - 0.0016, b * 0.5),
            (x - 0.0016, 0.0002),
        ];
        g.add(lathe(&p, 14, Mat::Satin).at(polar(0.0, d.inner + 0.0010, a)));
    }
    for k in 0..6 {
        let a = (k as f64 + 0.5) / 6.0 * TAU;
        let one = allen(0.0050, Mat::Steel);
        g.add(set(one.clone(), polar(foot + t / 2.0, rf * 0.80, a), X, Y));
        g.add(set(one, polar(foot - t / 2.0, rf * 0.80, a), -X, Y));
    }
    Ok(pair(g.shaded(34.0).at(V::of(d.at)), d.both))
}

pub(super) fn caliper(c: &Caliper) -> Result<Geo, String> {
    let m = mat(&c.m)?;
    let mut g = Geo::default();
    let half = c.size[0].to_radians() / 2.0;
    let (lo, hi) = (c.r - c.size[1], c.r + 0.012);
    let mid = c.turn.to_radians();
    let gap = 0.0055;
    let wide = c.size[2];
    let steps = 12;
    // Two halves, one on each side of the disc.
    for s in [1.0, -1.0] {
        let rings: Vec<Vec<V>> = (0..=steps)
            .map(|k| {
                let f = k as f64 / steps as f64 * 2.0 - 1.0;
                let end = (1.0 - f.abs().powi(5)).max(0.0);
                let l = mix(mix(lo, hi, 0.42), lo, end);
                let t = mix((wide - gap) * 0.55, wide - gap, end);
                let x = s * (gap + t / 2.0);
                let q = plate(t, hi - l, 0.0065, 3);
                q.iter().map(|q| polar(x + q[0], (l + hi) / 2.0 + q[1], mid + f * half)).collect()
            })
            .collect();
        g.add(outward(loft(&rings, [true, true], m)));
        // The pistons' caps, and a groove round each.
        for k in 0..c.pistons {
            let f = (k as f64 + 0.5) / c.pistons as f64 * 2.0 - 1.0;
            let big = (half * c.r / c.pistons as f64 * 0.62).min(c.size[1] * 0.38);
            let cap = [
                (0.0, big),
                (0.0030, big * 0.97),
                (0.0036, big * 0.90),
                (0.0022, big * 0.84),
                (0.0022, big * 0.74),
                (0.0044, big * 0.68),
                (0.0048, 0.0002),
            ];
            let at = polar(s * wide, mix(lo, hi, 0.46), mid + f * half * 0.86);
            g.add(set(lathe(&cap, 24, m), at, X * s, Y));
        }
        // The bolts that hold the halves together.
        for f in [-0.86, 0.86] {
            let at = polar(s * mix(gap, wide, 0.80), mix(lo, hi, 0.72), mid + f * half);
            g.add(set(allen(0.0055, Mat::Steel), at, X * s, Y));
        }
    }
    // Bridges over the disc's edge.
    for (f, l) in [(-0.62, 0.012), (0.0, 0.016), (0.62, 0.012)] {
        let at = polar(0.0, hi - 0.004, mid + f * half);
        let one = rbox([wide * 1.5, 0.010, l], 0.003, m);
        g.add(one.moved(|p| turn(p, X, -(mid + f * half) + PI / 2.0) + at));
    }
    // Where the hose comes in, and the screw that lets air out.
    let at = polar(wide * 0.6, hi + 0.001, mid - half * 0.80);
    let up = polar(0.0, 1.0, mid - half * 0.80);
    g.add(set(nut(0.0045, Mat::Steel), at, up, X));
    let at = polar(wide * 0.6, hi, mid + half * 0.74);
    let up = polar(0.0, 1.0, mid + half * 0.74);
    let nip = [(0.0, 0.0042), (0.006, 0.0042), (0.007, 0.0026), (0.013, 0.0026), (0.014, 0.0002)];
    g.add(set(lathe(&nip, 8, Mat::Rubber), at, up, X));
    if !c.text.is_empty() {
        let (ribbons, long) = font::ribbons(&c.text, 0.18, 0.1);
        let high = 0.0085;
        let r = mix(lo, hi, 0.83);
        for l in ribbons.iter().filter(|l| l.len() > 1) {
            let s = grid(l.len() - 1, 1, Mat::Plate, |i, j| {
                let q = l[i][j];
                polar(wide + 0.0006, r + q[1] * high, mid + (q[0] - long / 2.0) * high / r)
            });
            g.add(s.facing(X));
        }
    }
    Ok(pair(g.shaded(38.0).at(V::of(c.at)), c.both))
}

/// How far the middles of a chain's rollers lie from the wheel's.
fn pitch_r(teeth: f64, pitch: f64) -> f64 {
    pitch / 2.0 / (PI / teeth).sin()
}

pub(super) fn sprocket(s: &Sprocket) -> Result<Geo, String> {
    let m = mat(&s.m)?;
    let m2 = if s.m2.is_empty() { m } else { mat(&s.m2)? };
    let pr = pitch_r(s.teeth as f64, s.pitch);
    let k = s.pitch / 0.015875;
    let roll = 0.0051 * k;
    // One tooth, from one valley to the next.
    let shape = [
        (0.0, pr - roll),
        (0.16, pr - roll * 0.86),
        (0.29, pr - roll * 0.20),
        (0.40, pr + roll * 0.62),
        (0.47, pr + roll * 0.86),
        (0.53, pr + roll * 0.86),
        (0.60, pr + roll * 0.62),
        (0.71, pr - roll * 0.20),
        (0.84, pr - roll * 0.86),
    ];
    let n = shape.len() * s.teeth;
    let h = s.thick / 2.0;
    let inner = pr - roll * 2.6;
    let holes = (s.holes[0] as usize).max(3);
    let fine = if s.holes[1] > 0.008 { 7 } else { 4 };
    // The web's outline has corners; the toothed ring covers them.
    let within = inner * (PI / (holes * fine) as f64).cos() - 0.0010;
    // Rings: inner edge, face, chamfer, edge, and back.
    let rows = [
        (h * 0.82, 0.0, false),
        (h, 0.45, false),
        (h, 0.80, false),
        (h * 0.45, 1.0, true),
        (-h * 0.45, 1.0, true),
        (-h, 0.80, false),
        (-h, 0.45, false),
        (-h * 0.82, 0.0, false),
    ];
    let mut g = grid(n, rows.len() - 1, m, |i, j| {
        let i = i % n;
        let (a, r) = shape[i % shape.len()];
        let turn = ((i / shape.len()) as f64 + a) / s.teeth as f64 * TAU;
        let (x, t, _) = rows[j];
        // Within, the ring is round.
        let r = mix(within, r, t);
        polar(x, r, turn)
    });
    let q = g.q[n * 3];
    let mid = g.p[q[0] as usize];
    if g.face_normal(q).dot(v(0.0, mid.y, mid.z)) < 0.0 {
        g = g.flipped();
    }
    let web = Ring {
        r0: s.hub,
        r1: |_: f64| inner + 0.0008,
        n: holes,
        rows: 1,
        hole: s.holes[1].min((inner - s.hub) * 0.42),
        fine,
        lean: 0.0,
        thick: s.thick * 0.74,
    };
    if inner - s.hub > 0.012 {
        g.add(web.made(m2));
    }
    let boss = [
        (-h * 1.3, 0.0002),
        (-h * 1.3, s.hub * 1.02),
        (-h * 1.1, s.hub * 1.06),
        (h * 1.1, s.hub * 1.06),
        (h * 1.3, s.hub * 1.02),
        (h * 1.3, 0.0002),
    ];
    g.add(lathe(&boss, 40, m2));
    for k in 0..s.bolts {
        let a = (k as f64 + 0.5) / s.bolts as f64 * TAU;
        for d in [1.0, -1.0] {
            let at = polar(d * h * 1.3, s.hub * 0.80, a);
            let r = (s.hub * 0.10).clamp(0.0022, 0.0055);
            g.add(set(nut(r, Mat::Steel), at, X * d, Y));
        }
    }
    Ok(pair(g.shaded(32.0).at(V::of(s.at)), s.both))
}

/// A wheel a chain runs round: its middle (z, y), its rollers' radius, its
/// teeth, and 1 when the chain has it on its right hand, or -1.
struct Run {
    c: V,
    r: f64,
    teeth: f64,
    side: f64,
}

/// Where the joints of a chain round these wheels are: in the valleys of
/// their teeth, and evenly between them.
fn joints(wheels: &[Run], pitch: f64, sag: f64) -> Vec<V> {
    let n = wheels.len();
    // Where the straight run from one wheel to the next leaves and arrives.
    let run = |i: usize| -> (V, V) {
        let (a, b) = (&wheels[i % n], &wheels[(i + 1) % n]);
        let d = b.c - a.c;
        let off = ((a.r * a.side - b.r * b.side) / d.len()).clamp(-1.0, 1.0).acos();
        let t = d.y.atan2(d.x) + off;
        let k = v(t.cos(), t.sin(), 0.0);
        (a.c + k * (a.r * a.side), b.c + k * (b.r * b.side))
    };
    let mut path = Vec::new();
    let mut fixed = Vec::new();
    for i in 0..n {
        let (from, to) = run(i);
        for k in 0..=24 {
            let t = f64::from(k) / 24.0;
            let mut p = from.lerp(to, t);
            // The slack run hangs a little.
            if n == 2 && i == 1 {
                p.y -= sag * 4.0 * t * (1.0 - t);
            }
            path.push(p);
        }
        // Round the next wheel to where the next run begins.
        let w = &wheels[(i + 1) % n];
        let angle = |p: V| (p - w.c).y.atan2((p - w.c).x);
        let (a0, mut a1) = (angle(to), angle(run(i + 1).0));
        while (a1 - a0) * w.side > 0.0 {
            a1 -= TAU * w.side;
        }
        let step = TAU / w.teeth;
        let steps = ((a1 - a0).abs() / step).ceil() as usize * 6 + 2;
        for k in 1..steps {
            let t = mix(a0, a1, k as f64 / steps as f64);
            path.push(w.c + v(t.cos(), t.sin(), 0.0) * w.r);
        }
        let (lo, hi) = (a0.min(a1), a0.max(a1));
        let first = ((lo + step * 0.10) / step).ceil() as i64;
        let last = ((hi - step * 0.10) / step).floor() as i64;
        let mut round: Vec<V> = (first..=last)
            .map(|k| k as f64 * step)
            .map(|t| w.c + v(t.cos(), t.sin(), 0.0) * w.r)
            .collect();
        if w.side > 0.0 {
            round.reverse();
        }
        fixed.extend(round);
    }
    path.push(path[0]);
    let line = Line::new(path);
    let mut at: Vec<f64> = fixed.iter().map(|p| line.nearest(*p).0).collect();
    at.sort_by(f64::total_cmp);
    let long = line.length();
    let k = at.len();
    // How many links between one fixed joint and the next.
    let gap = |i: usize| (at[(i + 1) % k] - at[i]).rem_euclid(long);
    let mut links: Vec<usize> =
        (0..k).map(|i| (gap(i) / pitch).round().max(1.0) as usize).collect();
    if links.iter().sum::<usize>() % 2 == 1 {
        let far = (0..k).max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(0);
        links[far] += 1;
    }
    let mut out = Vec::new();
    for (i, m) in links.iter().enumerate() {
        for j in 0..*m {
            let p = line.along((at[i] + gap(i) * j as f64 / *m as f64).rem_euclid(long));
            out.push(v(0.0, p.y, p.x));
        }
    }
    out
}

pub(super) fn chain(c: &Chain) -> Result<Geo, String> {
    let (m, m2) = (mat(&c.m)?, mat(&c.m2)?);
    if c.a[2] < 6.0 || c.b[2] < 6.0 {
        return Err("a chain needs two wheels: z, y and teeth of each".into());
    }
    let of = |w: &P3, side: f64| Run {
        c: v(w[0], w[1], 0.0),
        r: pitch_r(w[2], c.pitch),
        teeth: w[2],
        side,
    };
    // Along the top from the rear wheel to the front one, back below.
    let (rear, front) = if c.a[0] < c.b[0] { (&c.a, &c.b) } else { (&c.b, &c.a) };
    let mut wheels = vec![of(rear, 1.0), of(front, 1.0)];
    for (k, j) in c.jockey.iter().enumerate() {
        // Under and round the first, over and round the last.
        wheels.push(of(j, if k > 0 && k + 1 == c.jockey.len() { -1.0 } else { 1.0 }));
    }
    let joint = joints(&wheels, c.pitch, c.sag);
    let n = joint.len();
    if n > 300 {
        return Err("a chain of more than 300 links".into());
    }
    let [wide, high, thick] = c.size;
    let r = high / 2.0;
    // Half a plate's outline: round ends and a waist.
    let half: Vec<P2> = {
        let e = |deg: f64| [-r * deg.to_radians().cos(), r * deg.to_radians().sin()];
        let mut p = vec![e(18.0), e(52.0), e(90.0), [c.pitch / 2.0, r * 0.80]];
        p.extend(
            [90.0, 52.0, 18.0]
                .map(|d: f64| [c.pitch + r * d.to_radians().cos(), r * d.to_radians().sin()]),
        );
        p
    };
    let mut g = Geo::default();
    for k in 0..n {
        let (a, b) = (joint[k], joint[(k + 1) % n]);
        let t = (b - a).unit();
        let up = X.cross(t);
        let outer = k % 2 == 0;
        let x = wide / 2.0 + if outer { thick * 1.55 } else { thick * 0.5 };
        let m = if outer { m } else { m2 };
        let put = |q: P2, s: f64, up_: f64, x: f64| a + t * q[0] + up * (q[1] * up_) + X * (x * s);
        let mut one = Geo::default();
        let k2 = half.len();
        for s in [1.0, -1.0] {
            let face = grid(k2 - 1, 1, m, |i, j| {
                put(half[i], s, if j == 0 { -1.0 } else { 1.0 }, x + thick / 2.0)
            });
            one.add_same(face.facing(X * s));
            // What the other row of plates sees of it.
            let face = grid(k2 - 1, 1, m, |i, j| {
                put(half[i], s, if j == 0 { -1.0 } else { 1.0 }, x - thick / 2.0)
            });
            one.add_same(face.facing(X * -s));
            let around: Vec<(usize, f64)> =
                (0..k2).map(|i| (i, 1.0)).chain((0..k2).rev().map(|i| (i, -1.0))).collect();
            let len = around.len();
            let edge = grid(len, 1, m, |i, j| {
                let (i, u) = around[i % len];
                put(half[i], s, u, x + if j == 0 { -thick / 2.0 } else { thick / 2.0 })
            });
            let c = (a + b) * 0.5 + X * (s * x);
            let q = edge.q[0];
            let mid = (edge.p[q[0] as usize] + edge.p[q[2] as usize]) * 0.5;
            let over = edge.face_normal(q).dot(mid - c) < 0.0;
            one.add_same(if over { edge.flipped() } else { edge });
            if outer {
                // The rivets.
                for p in [a, b] {
                    let e = x + thick / 2.0;
                    let pin = [(e, r * 0.36), (e + 0.0007, r * 0.33), (e + 0.0009, 0.0002)];
                    let pin = lathe(&pin, 8, m).moved(|q| v(q.x * s, q.y, q.z * s) + p);
                    one.add_same(pin);
                }
            }
        }
        let q = r * 0.66;
        one.add_same(lathe(&[(-wide / 2.0, q), (wide / 2.0, q)], 10, m2).at(a));
        alike(&mut g, one, 0);
    }
    Ok(g.shaded(35.0).at(X * c.x))
}

pub(super) fn crank(c: &Crank) -> Result<Geo, String> {
    let (m, m2) = (mat(&c.m)?, mat(&c.m2)?);
    let mut g = Geo::default();
    let axle = [(-c.x, 0.012), (c.x, 0.012)];
    g.add(lathe(&axle, 24, m2));
    for s in [1.0, -1.0] {
        let a = c.turn.to_radians() + if s > 0.0 { 0.0 } else { PI };
        let out = c.x + 0.010;
        let eye = polar(s * out, c.r, a);
        let path: Vec<V> = (0..=8)
            .map(|k| {
                let t = k as f64 / 8.0;
                polar(s * mix(c.x, out, t), c.r * t, a)
            })
            .collect();
        let arm = swept(
            &path,
            X,
            |t| {
                let end = 1.0 + 0.25 * (-t / 0.10).exp() + 0.20 * (-(1.0 - t) / 0.08).exp();
                plate(mix(0.030, 0.021, t) * end, mix(0.017, 0.013, t), 0.0060, 3)
            },
            m,
        );
        g.add(arm);
        for (p, r) in [(polar(s * c.x, 0.0, 0.0), 0.0185), (eye, 0.0135)] {
            let boss =
                [(-0.0080, 0.0002), (-0.0080, r), (0.0075, r), (0.0090, r * 0.9), (0.0090, 0.0002)];
            g.add(set(lathe(&boss, 28, m), p, X * s, Y));
        }
        g.add(set(allen(0.0095, m2), polar(s * (c.x + 0.009), 0.0, 0.0), X * s, Y));
        g.add(pedal(&c.pedals, eye + X * (s * 0.009), s, m, m2)?);
    }
    Ok(g.shaded(36.0).at(V::of(c.at)))
}

/// A pedal on its axle, level.
fn pedal(kind: &str, at: V, s: f64, m: Mat, m2: Mat) -> Result<Geo, String> {
    let mut g = Geo::default();
    let axle = [(0.0, 0.0085), (0.008, 0.0085), (0.010, 0.0062), (0.055, 0.0050), (0.056, 0.0002)];
    g.add(set(lathe(&axle, 14, m2), at, X * s, Y));
    let mid = at + X * (s * 0.052);
    match kind {
        "clip" => {
            // A body, wide in front, with a spring behind.
            let body = |z: f64, w: f64, h: f64, y: f64| -> Vec<V> {
                plate(w, h, 0.005, 2).iter().map(|q| mid + v(q[0], q[1] + y, z)).collect()
            };
            let rings = [
                body(-0.040, 0.030, 0.012, 0.004),
                body(-0.030, 0.040, 0.020, 0.002),
                body(0.0, 0.052, 0.019, 0.0),
                body(0.026, 0.060, 0.013, -0.001),
                body(0.044, 0.046, 0.008, 0.001),
            ];
            g.add(outward(loft(&rings, [true, true], m)));
            g.add(rbox([0.048, 0.003, 0.030], 0.001, m2).at(mid + v(0.0, 0.0105, 0.004)));
            g.add(rbox([0.034, 0.012, 0.007], 0.002, m2).at(mid + v(0.0, 0.010, -0.036)));
        }
        "flat" => {
            // A cage with pins and reflectors.
            for z in [-0.044, 0.044] {
                g.add(rbox([0.092, 0.017, 0.008], 0.003, m).at(mid + v(0.0, 0.0, z)));
                let lens = rbox([0.036, 0.010, 0.003], 0.001, Mat::LensAmber);
                g.add(lens.at(mid + v(0.0, 0.0, z * 1.09)));
            }
            for x in [-0.043, 0.0, 0.043] {
                g.add(rbox([0.010, 0.015, 0.088], 0.003, m).at(mid + v(x, 0.0, 0.0)));
            }
            for (x, z) in
                (0..4).flat_map(|i| [-0.044, 0.044].map(|z| (i as f64 * 0.026 - 0.039, z)))
            {
                for y in [1.0, -1.0] {
                    let pin = lathe(&[(0.0, 0.0018), (0.0032, 0.0016), (0.0036, 0.0002)], 6, m2);
                    g.add(set(pin, mid + v(x, y * 0.0085, z), Y * y, X));
                }
            }
        }
        "rubber" => {
            let body = plate(0.070, 0.026, 0.009, 4);
            let rings: Vec<Vec<V>> = (0..=10)
                .map(|k| {
                    let z = mix(-0.045, 0.045, k as f64 / 10.0);
                    let s = if k == 0 || k == 10 {
                        0.86
                    } else if k % 2 == 0 {
                        1.0
                    } else {
                        0.94
                    };
                    body.iter().map(|q| mid + v(q[0] * 1.2, q[1] * s, z)).collect()
                })
                .collect();
            g.add(outward(loft(&rings, [true, true], Mat::Rubber)));
        }
        other => return Err(format!("no pedal {other}; there are: clip, flat, rubber")),
    }
    Ok(g)
}

pub(super) fn mech(a: &Mech) -> Result<Geo, String> {
    let (m, m2) = (mat(&a.m)?, mat(&a.m2)?);
    let p = |q: P2, x: f64| v(a.x + x, q[1], q[0]);
    let mut g = Geo::default();
    // From the frame's eye down to the cage: two links and their joints.
    let joint = [a.at[0] - 0.006, a.at[1] - 0.022];
    let knee = [mix(a.at[0], a.up[0], 0.55) - 0.012, mix(a.at[1], a.up[1], 0.60)];
    for (from, to, r) in [(a.at, joint, 0.0105), (joint, knee, 0.012), (knee, a.up, 0.0115)] {
        let body =
            swept(&[p(from, -0.010), p(to, -0.012)], X, |_| plate(r * 2.0, 0.017, 0.005, 3), m);
        g.add(body);
        let cap = [(-0.011, 0.0002), (-0.011, r), (0.010, r), (0.0115, r * 0.85), (0.0115, 0.0002)];
        g.add(lathe(&cap, 24, m).at(p(from, -0.010)));
    }
    let bolt = allen(0.0065, m2);
    g.add(set(bolt, p(a.at, -0.0215), -X, Y));
    // The cage's two plates and its wheels.
    for x in [-0.0068, 0.0068] {
        let path = [
            p(a.up, x),
            p([mix(a.up[0], a.low[0], 0.5) - 0.006, mix(a.up[1], a.low[1], 0.5)], x),
            p(a.low, x),
        ];
        let line = spline(&path, &[], false, 5);
        g.add(swept(&line, X, |t| plate(mix(0.016, 0.013, (t * PI).sin()), 0.0018, 0.0007, 1), m));
        for q in [a.up, a.low] {
            let eye = [(-0.0009, 0.0002), (-0.0009, 0.0095), (0.0009, 0.0095), (0.0009, 0.0002)];
            g.add(lathe(&eye, 18, m).at(p(q, x)));
        }
    }
    let mut g = g.shaded(36.0);
    for (q, r) in [(a.up, a.r[0]), (a.low, a.r[1])] {
        let teeth = (TAU * r / 0.0127).round().max(9.0) as usize;
        let wheel = Sprocket {
            at: [a.x, q[1], q[0]],
            teeth,
            pitch: 0.0127,
            thick: 0.0022,
            hub: 0.0062,
            holes: [5.0, 0.0030],
            bolts: 0,
            m: "gloss".into(),
            m2: "satin".into(),
            ..Sprocket::default()
        };
        g.add(sprocket(&wheel)?);
    }
    Ok(g)
}
