//! What turns in the air: propellers, rotors with their heads.

use std::f64::consts::{PI, TAU};

use super::foil::{half, ladder};
use super::{bolts, brace, rod, spun, stick};
use crate::air::{Prop, Rotor};
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{boxed, mat};

/// A section of a blade that points up (Y) and turns about Z: how far out,
/// its chord, thickness (share), pitch in degrees from the plane it turns
/// in, how far it is swept back and lies along the axis, and how round.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Cut {
    pub r: f64,
    pub chord: f64,
    pub thick: f64,
    pub pitch: f64,
    pub sweep: f64,
    pub rake: f64,
    pub round: f64,
    pub camber: f64,
}

fn between(cuts: &[Cut], r: f64) -> Cut {
    let get = |f: &dyn Fn(&Cut) -> f64| {
        let s: Vec<(f64, f64)> = cuts.iter().map(|c| (c.r, f(c))).collect();
        through(&s, r)
    };
    Cut {
        r,
        chord: get(&|c| c.chord),
        thick: get(&|c| c.thick),
        pitch: get(&|c| c.pitch),
        sweep: get(&|c| c.sweep),
        rake: get(&|c| c.rake),
        round: get(&|c| c.round),
        camber: get(&|c| c.camber),
    }
}

/// Which stuff a blade has at a share of its length and of its chord.
pub(super) type Dress<'a> = &'a dyn Fn(f64, f64) -> Mat;

/// One blade, from its first cut to its last. `fine`: points on each side.
pub(super) fn blade(cuts: &[Cut], steps: usize, fine: usize, dress: Dress<'_>) -> Geo {
    let (a, b) = (cuts[0].r, cuts[cuts.len() - 1].r);
    // From the trailing edge above to the nose and back below.
    let mut xs: Vec<(f64, bool)> = Vec::new();
    let x = |k: usize| (1.0 - (k as f64 / fine as f64 * PI / 2.0).cos()).max(0.0015);
    xs.extend((0..=fine).rev().map(|k| (x(k), true)));
    xs.extend((0..=fine).map(|k| (x(k), false)));
    let n = xs.len();
    let mut rings: Vec<Vec<V>> = Vec::new();
    let mut at: Vec<f64> = Vec::new();
    for j in 0..=steps {
        // Closer together at both ends.
        let s = j as f64 / steps as f64;
        let s = mix(s, (1.0 - (s * PI).cos()) / 2.0, 0.55);
        let c = between(cuts, mix(a, b, s));
        let (sp, cp) = c.pitch.to_radians().sin_cos();
        let ring = xs
            .iter()
            .map(|(x, top)| {
                let k = if *top { 1.0 } else { -1.0 };
                let foil = 4.0 * c.camber * x * (1.0 - x) + k * half("sym", *x) * c.thick;
                let circle = k * (x * (1.0 - x)).max(0.0).sqrt() * c.thick;
                let h = mix(foil, circle, c.round) * c.chord;
                let along = (x - mix(0.32, 0.5, c.round)) * c.chord + c.sweep;
                v(along * cp + h * sp, c.r, -along * sp + h * cp + c.rake)
            })
            .collect();
        rings.push(ring);
        at.push(s);
    }
    let mut g = grid(n, rings.len() - 1, Mat::Dark, |i, j| rings[j][i % n]);
    for j in 0..rings.len() - 1 {
        for i in 0..n {
            let x = (xs[i].0 + xs[(i + 1) % n].0) / 2.0;
            let x = if xs[i].1 || i + 1 == n { x } else { -x };
            g.m[j * n + i] = dress((at[j] + at[j + 1]) / 2.0, x);
        }
    }
    let mut g = crate::parts::trim::outward(g);
    g.add(ladder(&rings[rings.len() - 1], dress(1.0, 0.5)).facing(Y));
    g.add(ladder(&rings[0], dress(0.0, 0.5)).facing(-Y));
    g.shaded(44.0)
}

/// Blades put round the axis; `way` below zero: they turn the other way.
fn ring_of(one: &Geo, n: usize, way: f64) -> Geo {
    let one = if way < 0.0 { one.mirrored() } else { one.clone() };
    let mut g = Geo::default();
    for k in 0..n {
        g.add(one.clone().turned([0.0, 0.0, 360.0 * k as f64 / n as f64]));
    }
    g
}

pub(crate) fn prop(p: &Prop) -> Result<Geo, String> {
    let (m, tip, cone) = (mat(&p.m)?, mat(&p.tip)?, mat(&p.cone)?);
    let r = p.r;
    let [sr, sl] = p.spinner;
    let wood = p.style == "wood";
    let screw = TAU * 0.75 * r * p.pitch.to_radians().tan();
    let pitch = |q: f64| (screw / (TAU * q)).atan().to_degrees();
    // Share of the radius, chord, thickness, sweep, roundness.
    let plan: &[[f64; 5]] = match p.style.as_str() {
        "paddle" => &[
            [0.00, 0.34, 1.0, 0.0, 1.0],
            [0.10, 0.36, 0.90, 0.0, 0.85],
            [0.24, 0.80, 0.26, 0.0, 0.05],
            [0.45, 1.00, 0.12, 0.0, 0.0],
            [0.80, 1.00, 0.075, 0.02, 0.0],
            [0.95, 0.90, 0.06, 0.05, 0.0],
            [1.00, 0.66, 0.05, 0.10, 0.0],
        ],
        "scimitar" => &[
            [0.00, 0.34, 1.0, 0.0, 1.0],
            [0.10, 0.36, 0.90, 0.0, 0.85],
            [0.26, 0.78, 0.24, -0.08, 0.05],
            [0.50, 1.00, 0.10, -0.12, 0.0],
            [0.75, 0.86, 0.065, 0.10, 0.0],
            [0.92, 0.58, 0.05, 0.46, 0.0],
            [1.00, 0.26, 0.05, 0.78, 0.0],
        ],
        "fan" => &[
            [0.00, 0.60, 0.20, 0.0, 0.0],
            [0.50, 0.85, 0.10, 0.0, 0.0],
            [1.00, 1.00, 0.06, 0.05, 0.0],
        ],
        "wood" => &[
            [0.00, 0.62, 0.95, 0.0, 0.8],
            [0.12, 0.70, 0.50, 0.0, 0.25],
            [0.40, 1.00, 0.19, -0.02, 0.0],
            [0.72, 0.94, 0.11, 0.0, 0.0],
            [0.93, 0.66, 0.08, 0.06, 0.0],
            [1.00, 0.26, 0.09, 0.14, 0.0],
        ],
        _ => &[
            [0.00, 0.44, 1.0, 0.0, 1.0],
            [0.09, 0.46, 0.80, 0.0, 0.75],
            [0.22, 0.80, 0.27, 0.0, 0.05],
            [0.42, 1.00, 0.14, 0.0, 0.0],
            [0.70, 0.93, 0.085, 0.0, 0.0],
            [0.92, 0.70, 0.065, 0.03, 0.0],
            [0.985, 0.42, 0.06, 0.08, 0.0],
            [1.00, 0.20, 0.07, 0.11, 0.0],
        ],
    };
    let start = if wood { r * 0.02 } else { (sr * 0.55).max(r * 0.05) };
    let cuts: Vec<Cut> = plan
        .iter()
        .map(|c| {
            let q = mix(start, r, c[0]);
            Cut {
                r: q,
                chord: c[1] * p.chord,
                thick: c[2],
                pitch: pitch(q.max(r * 0.16)),
                sweep: c[3] * p.chord,
                rake: 0.0,
                round: c[4],
                camber: 0.03 * (1.0 - c[4]),
            }
        })
        .collect();
    let boots = matches!(p.style.as_str(), "paddle" | "scimitar");
    let dress = |s: f64, x: f64| -> Mat {
        if s > 0.90 {
            tip
        } else if wood && s > 0.55 && (-0.10..0.12).contains(&x) {
            Mat::Brass
        } else if boots && s < 0.45 && s > 0.12 && (-0.12..0.12).contains(&x) {
            Mat::Rubber
        } else if boots && s >= 0.45 && (-0.05..0.05).contains(&x) {
            Mat::Steel
        } else {
            m
        }
    };
    let one = blade(&cuts, 18, 7, &dress);
    let mut g = ring_of(&one, p.blades, p.way);
    if wood {
        // The boss with its plate and bolts.
        let d = p.chord * 0.34;
        g.add(spun(
            &[
                (-d, 0.0, m),
                (-d, r * 0.085, m),
                (d * 0.96, r * 0.085, m),
                (d, r * 0.080, Mat::Steel),
                (d + 0.012, r * 0.076, Mat::Steel),
                (d + 0.014, r * 0.03, Mat::Steel),
                (d + 0.05, r * 0.026, Mat::Brass),
                (d + 0.06, 0.0, Mat::Brass),
            ],
            28,
            40.0,
        ));
        g.add(bolts(v(0.0, 0.0, d + 0.012), Z, r * 0.056, 8, 0.009, Mat::Steel));
    }
    if sr > 0.0 && sl > 0.0 {
        // An ogive with its back plate, a seam and its screws.
        let mut l = vec![
            (-sl * 0.10, sr * 0.55, Mat::Dark),
            (-sl * 0.10, sr * 0.985, Mat::Satin),
            (-sl * 0.085, sr, Mat::Satin),
            (-sl * 0.02, sr, Mat::Dark),
            (-sl * 0.014, sr * 0.992, cone),
        ];
        let n = 16;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let z = sl * (1.0 - (1.0 - t).powf(1.35));
            let q = (z / sl).clamp(0.0, 1.0);
            l.push((z, sr * (1.0 - q.powf(1.9)).max(0.0).powf(0.62), cone));
        }
        g.add(spun(&l, 40, 35.0));
        g.add(ring_screws(sr, p.blades));
        // Cuffs where the blades come out.
        if !wood {
            let root = p.chord * 0.27;
            for k in 0..p.blades {
                let a = TAU * k as f64 / p.blades as f64;
                let d = v(-a.sin(), a.cos(), 0.0);
                let z = v(0.0, 0.0, sl * 0.0);
                let s = root.min(sl * 0.42);
                g.add(rod(
                    d * (sr * 0.90) + z,
                    d * sr * 1.2 + z,
                    &[
                        (0.0, s * 1.28, Mat::Dark),
                        (sr * 0.095, s * 1.25, Mat::Dark),
                        (sr * 0.12, s * 1.10, Mat::Dark),
                        (sr * 0.12, 0.0, Mat::Dark),
                    ],
                    20,
                ));
            }
        }
    }
    Ok(g.turned(p.rot).at(V::of(p.at)))
}

fn ring_screws(r: f64, blades: usize) -> Geo {
    let n = (blades * 6).max(12);
    let mut g = Geo::default();
    for k in 0..n {
        let a = TAU * (k as f64 + 0.5) / n as f64;
        let d = v(a.cos(), a.sin(), 0.0);
        let at = d * (r * 0.998) + v(0.0, 0.0, -r * 0.09);
        let s = r * 0.022;
        g.add(rod(
            at,
            at + d,
            &[(0.0, s, Mat::Steel), (s * 0.35, s * 0.8, Mat::Steel), (s * 0.4, 0.0, Mat::Steel)],
            6,
        ));
    }
    g
}

/// From the prop's axis Z to a rotor's Y.
fn upright(g: Geo) -> Geo {
    g.turned([-90.0, 0.0, 0.0])
}

/// What stands still: the mast's collar, the lower half of the swash plate
/// and the rods that move it.
pub(crate) fn mast(r: &Rotor) -> Result<Geo, String> {
    let m = mat(&r.hub_m)?;
    let s = r.size;
    let low = -r.mast;
    let mut g = Geo::default();
    if r.mast <= 0.0 {
        return Ok(g);
    }
    let foot = &[
        (low - 0.05 * s, 0.30 * s, Mat::Dark),
        (low + 0.03 * s, 0.27 * s, m),
        (low + 0.05 * s, 0.22 * s, m),
        (low + 0.16 * s, 0.17 * s, m),
        (low + 0.18 * s, 0.17 * s, Mat::Dark),
        (low + 0.19 * s, 0.10 * s, Mat::Dark),
        (low + 0.192 * s, 0.06 * s, Mat::Dark),
    ];
    g.add(upright(spun(foot, 32, 35.0)));
    g.add(bolts(v(0.0, low + 0.045 * s, 0.0), Y, 0.245 * s, 14, 0.012 * s, Mat::Steel));
    if r.swash {
        let y = -r.mast * 0.52;
        let ring = &[
            (y - 0.05 * s, 0.06 * s, m),
            (y - 0.05 * s, 0.235 * s, m),
            (y - 0.035 * s, 0.25 * s, m),
            (y - 0.012 * s, 0.25 * s, Mat::Dark),
            (y - 0.004 * s, 0.24 * s, Mat::Dark),
            (y - 0.004 * s, 0.06 * s, m),
        ];
        g.add(upright(spun(ring, 36, 35.0)));
        for k in 0..3 {
            let a = TAU * (f64::from(k) + 0.25) / 3.0;
            let d = v(a.cos(), 0.0, a.sin());
            let top = d * (0.262 * s) + v(0.0, y - 0.03 * s, 0.0);
            let foot = d * (0.30 * s) + v(0.0, low - 0.02 * s, 0.0);
            g.add(brace(foot, top, 0.020 * s, Mat::Steel));
        }
    }
    Ok(g.turned(r.rot).at(V::of(r.at)))
}

pub(crate) fn rotor(r: &Rotor) -> Result<Geo, String> {
    let (m, tip, hub) = (mat(&r.m)?, mat(&r.tip_m)?, mat(&r.hub_m)?);
    let s = r.size;
    let tail = r.hub == "tail";
    let teeter = r.hub == "teeter";
    // Where the blade proper begins.
    let start = if tail { r.r * 0.16 } else { (0.62 * s).max(r.r * 0.085) };
    let long = r.r - start;
    let c = r.chord;
    let hang = |q: f64| {
        let t = ((q - start) / long).clamp(0.0, 1.0);
        -r.droop * (0.25 * t + 0.75 * t * t)
    };
    let turned_by = |q: f64| {
        let t = (q - start) / long;
        r.twist * (t - 0.75) + if tail { 8.0 } else { 6.0 }
    };
    let cut = |q: f64, chord: f64, thick: f64, sweep: f64, round: f64| Cut {
        r: q,
        chord,
        thick,
        pitch: turned_by(q),
        sweep,
        rake: hang(q),
        round,
        camber: 0.008,
    };
    let e = r.r;
    let mut cuts = vec![
        cut(start, c * 0.42, 0.34, 0.0, 0.35),
        cut(start + long * 0.035, c * 0.52, 0.26, 0.0, 0.1),
        cut(start + long * 0.11, c, 0.125, 0.0, 0.0),
    ];
    for k in 1..8 {
        cuts.push(cut(
            mix(start + long * 0.11, e - c * 1.3, f64::from(k) / 7.0),
            c,
            0.11,
            0.0,
            0.0,
        ));
    }
    match r.tip.as_str() {
        "swept" => {
            cuts.push(cut(e - c * 0.95, c, 0.10, 0.0, 0.0));
            cuts.push(cut(e - c * 0.40, c * 0.88, 0.09, c * 0.16, 0.0));
            cuts.push(cut(e, c * 0.55, 0.08, c * 0.42, 0.0));
        }
        "paddle" => {
            cuts.push(cut(e - c * 1.05, c * 1.02, 0.10, 0.0, 0.0));
            cuts.push(cut(e - c * 0.80, c * 1.22, 0.085, -c * 0.02, 0.0));
            cuts.push(cut(e - c * 0.25, c * 1.10, 0.075, c * 0.10, 0.0));
            cuts.push(cut(e, c * 0.60, 0.07, c * 0.36, 0.0));
        }
        _ => {
            cuts.push(cut(e - c * 0.04, c, 0.10, 0.0, 0.0));
            cuts.push(cut(e, c * 0.97, 0.085, 0.0, 0.0));
        }
    }
    let edge = if tail { 0.0 } else { 0.08 };
    let dress = |t: f64, x: f64| -> Mat {
        if t > 0.945 && t <= 1.0 {
            tip
        } else if t > 0.12 && x.abs() < edge {
            Mat::Steel
        } else {
            m
        }
    };
    let mut one = blade(&cuts, if tail { 14 } else { 30 }, 7, &dress);
    if !tail {
        // Trim tabs on the trailing edge.
        for t in [0.62, 0.70, 0.78] {
            let q = mix(start, e, t);
            let (sp, cp) = turned_by(q).to_radians().sin_cos();
            let x = c * 0.665;
            let at = v(x * cp, q, -x * sp + hang(q));
            one.add(boxed(
                at,
                [c * 0.09, long * 0.055, 0.004],
                0.0015,
                [0.0, turned_by(q), 0.0],
                [1.0; 2],
                m,
            ));
        }
    }
    // The head: an arm, its bearing, a cuff that holds the blade.
    let (sp, cp) = turned_by(start).to_radians().sin_cos();
    let w = c * 0.42;
    if tail {
        let g = rod(
            Y * (0.04 * s),
            Y * (start + long * 0.05),
            &[
                (0.0, 0.035 * s, hub),
                (start * 0.45, 0.035 * s, hub),
                (start * 0.5, 0.05 * s, hub),
                (start * 0.9, 0.05 * s, hub),
                (start * 0.95, 0.03 * s, hub),
                (start + long * 0.03, 0.02 * s, hub),
            ],
            14,
        );
        one.add(g);
        // Its pitch link.
        one.add(brace(
            v(0.07 * s, start * 0.62, 0.02 * s),
            v(0.06 * s, 0.06 * s, 0.13 * s),
            0.009 * s,
            Mat::Steel,
        ));
    } else {
        // Two plates above and below the blade's root, bolted through.
        for k in [1.0, -1.0] {
            let h = c * 0.10;
            let mid = start + long * 0.004;
            let at = v(k * h * sp, mid, k * h * cp + hang(start));
            one.add(boxed(
                at,
                [w, long * 0.075 + 0.12 * s, 0.022 * s],
                0.006 * s,
                [0.0, turned_by(start), 0.0],
                [1.0; 2],
                hub,
            ));
        }
        for (x, y) in [(-0.25, 0.4), (0.25, 0.4), (0.0, 1.0)] {
            let q = start + (long * 0.0375) * y - 0.01 * s;
            let o = v(x * w * cp, q, -x * w * sp + hang(q));
            let n = v(sp, 0.0, cp);
            one.add(stick(o - n * (c * 0.155), o + n * (c * 0.155), 0.020 * s, 10, Mat::Steel));
        }
        // The arm out to it.
        let inner = 0.16 * s;
        one.add(rod(
            Y * inner,
            Y * start,
            &[
                (0.0, 0.085 * s, hub),
                (0.10 * s, 0.075 * s, hub),
                (0.12 * s, 0.098 * s, Mat::Rubber),
                (0.20 * s, 0.098 * s, hub),
                (0.22 * s, 0.070 * s, hub),
                (start - inner - 0.06 * s, 0.064 * s, hub),
                (start - inner, 0.050 * s, hub),
                (start - inner, 0.0, hub),
            ],
            18,
        ));
        // Pitch horn and link down to the swash plate.
        let horn = v(-0.20 * s, 0.36 * s, 0.0);
        one.add(stick(v(-0.05 * s, 0.36 * s, 0.0), horn, 0.024 * s, 10, hub));
        if r.swash && r.mast > 0.0 {
            let low = v(-0.10 * s, 0.215 * s, -r.mast * 0.50);
            one.add(brace(low, horn, 0.014 * s, Mat::Steel));
        }
        // The damper to the next arm.
        if !teeter && r.blades > 2 {
            let a = TAU / r.blades as f64;
            let next = v(-a.sin(), a.cos(), 0.0) * (0.20 * s);
            let from = v(-0.06 * s, 0.50 * s, 0.035 * s);
            let mid = from.lerp(next, 0.5);
            one.add(rod(
                from,
                mid,
                &[
                    (0.0, 0.0, Mat::Steel),
                    (0.0, 0.014 * s, Mat::Steel),
                    (0.05 * s, 0.014 * s, hub),
                    (0.052 * s, 0.030 * s, hub),
                    ((mid - from).len(), 0.030 * s, hub),
                    ((mid - from).len(), 0.0, hub),
                ],
                12,
            ));
            one.add(stick(mid, next + v(0.0, 0.0, 0.035 * s), 0.013 * s, 10, Mat::Chrome));
        }
    }
    let mut g = ring_of(&one, r.blades, 1.0);
    if tail {
        g.add(spun(
            &[
                (-0.10 * s, 0.0, hub),
                (-0.10 * s, 0.07 * s, hub),
                (0.03 * s, 0.075 * s, hub),
                (0.05 * s, 0.05 * s, hub),
                (0.11 * s, 0.032 * s, Mat::Steel),
                (0.12 * s, 0.075 * s, hub),
                (0.135 * s, 0.075 * s, hub),
                (0.15 * s, 0.03 * s, hub),
                (0.17 * s, 0.0, hub),
            ],
            24,
            38.0,
        ));
    } else {
        // Two plates, the mast through them, a cap with bolts on it.
        let wide = if teeter { 0.17 } else { 0.23 };
        g.add(spun(
            &[
                (-r.mast, 0.075 * s, Mat::Steel),
                (-0.13 * s, 0.075 * s, hub),
                (-0.125 * s, wide * 0.8 * s, hub),
                (-0.105 * s, wide * s, hub),
                (-0.078 * s, wide * s, hub),
                (-0.070 * s, wide * 0.72 * s, hub),
                (0.070 * s, wide * 0.72 * s, hub),
                (0.078 * s, wide * s, hub),
                (0.105 * s, wide * s, hub),
                (0.125 * s, wide * 0.80 * s, hub),
                (0.130 * s, 0.10 * s, hub),
                (0.175 * s, 0.095 * s, Mat::Steel),
                (0.19 * s, 0.05 * s, Mat::Steel),
                (0.19 * s, 0.0, Mat::Steel),
            ],
            40,
            35.0,
        ));
        for k in [1.0, -1.0] {
            let b = bolts(v(0.0, 0.0, 0.116 * s), Z, wide * 0.86 * s, 12, 0.012 * s, Mat::Steel);
            g.add(if k > 0.0 { b } else { b.turned([180.0, 0.0, 0.0]) });
        }
        if r.swash && r.mast > 0.0 {
            // The half of the swash plate that turns.
            let y = -r.mast * 0.52;
            g.add(spun(
                &[
                    (y, 0.06 * s, hub),
                    (y, 0.20 * s, hub),
                    (y + 0.008 * s, 0.215 * s, hub),
                    (y + 0.034 * s, 0.215 * s, hub),
                    (y + 0.045 * s, 0.19 * s, hub),
                    (y + 0.045 * s, 0.12 * s, hub),
                    (y + 0.09 * s, 0.085 * s, hub),
                    (y + 0.095 * s, 0.06 * s, hub),
                ],
                36,
                35.0,
            ));
        }
        if teeter {
            // Weights on a bar across the blades.
            let bar = X * (0.55 * s) + Z * (0.16 * s);
            g.add(stick(bar.mirrored(), bar, 0.018 * s, 12, hub));
            for k in [1.0, -1.0] {
                let at = v(bar.x * k, 0.0, bar.z);
                g.add(blob([0.13 * s, 0.13 * s, 0.13 * s], 2.0, 6, hub).shaded(60.0).at(at));
            }
        }
    }
    let g = g.turned([0.0, 0.0, r.phase]);
    let g = if r.way < 0.0 { g.mirrored() } else { g };
    Ok(upright(g).turned(r.rot).at(V::of(r.at)))
}
