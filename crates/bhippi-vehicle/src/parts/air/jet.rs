//! Jet engines: fans, cowlings with their pylons, nozzles, intake ducts.

use std::f64::consts::{PI, TAU};

use super::foil::half;
use super::turn::{Cut, blade};
use super::{bolts, spun, stick};
use crate::air::{Duct, Fan, Nacelle, Nozzle};
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{mat, outward};
use crate::shop::Shop;

/// Blades that stand round an axis, from a hub to a wall.
fn row(n: usize, cuts: &[Cut], z: f64, fine: [usize; 2], m: Mat, edge: Mat) -> Geo {
    let one = blade(cuts, fine[0], fine[1], &|_, x: f64| if x.abs() < 0.07 { edge } else { m });
    let one = one.at(v(0.0, 0.0, z));
    let mut g = Geo::default();
    for k in 0..n {
        g.add(one.clone().turned([0.0, 0.0, 360.0 * k as f64 / n as f64]));
    }
    g
}

/// The wall round a fan, the blades that stand still behind it, and the
/// dark beyond.
pub(crate) fn housing(f: &Fan) -> Result<Geo, String> {
    let r = f.r;
    let mut g = Geo::default();
    let back = -(r * 0.55).max(0.1);
    if f.wall > 0.0 {
        let w = f.wall;
        g.add(spun(
            &[
                (w, r * 1.012, Mat::Satin),
                (r * 0.10, r * 1.010, Mat::Dark),
                (r * 0.09, r * 1.004, Mat::Tone2),
                (-r * 0.26, r * 1.004, Mat::Dark),
                (-r * 0.27, r * 1.010, Mat::Tone1),
                (back, r * 1.010, Mat::Dark),
            ],
            56,
            35.0,
        ));
    }
    if f.vanes > 0 {
        let cuts: Vec<Cut> = [(f.hub, 24.0), (0.6, 14.0), (1.005, 8.0)]
            .iter()
            .map(|(q, a)| Cut {
                r: r * q,
                chord: r * 0.22,
                thick: 0.10,
                pitch: 90.0 + a,
                camber: 0.05,
                ..Cut::default()
            })
            .collect();
        g.add(row(f.vanes, &cuts, -r * 0.42, [5, 4], Mat::Tone1, Mat::Satin));
    }
    let hub = r * f.hub;
    g.add(spun(
        &[
            (back * 1.02, r * 1.02, Mat::Dark),
            (back * 1.0, hub, Mat::Dark),
            (-r * 0.24, hub, Mat::Dark),
            (-r * 0.24, 0.0, Mat::Dark),
        ],
        40,
        30.0,
    ));
    Ok(g.turned(f.rot).at(V::of(f.at)))
}

/// The part of it that turns, looking along Z.
pub(crate) fn fan(f: &Fan) -> Result<Geo, String> {
    let (m, cone) = (mat(&f.m)?, mat(&f.cone)?);
    let r = f.r;
    let hub = r * f.hub;
    let n = f.blades.max(3);
    // As wide as the room between them allows, twisted from root to tip.
    let chord = (TAU * r / n as f64 * 1.32).min(r * 0.46);
    let wide = f.blades < 30;
    let cuts: Vec<Cut> = [
        // Share of the way, chord, thickness, degrees, sweep.
        (0.0, 0.74, 0.10, 58.0, 0.0),
        (0.25, 0.86, 0.075, 48.0, -0.05),
        (0.5, 1.0, 0.055, 39.0, -0.10),
        (0.78, 1.06, 0.040, 30.0, 0.0),
        (1.0, 1.0, 0.030, 24.0, 0.16),
    ]
    .iter()
    .map(|(t, c, k, a, s)| Cut {
        r: mix(hub * 0.96, r * 0.994, *t),
        chord: chord * c,
        thick: *k,
        pitch: *a,
        sweep: if wide { chord * s } else { 0.0 },
        camber: 0.055 * (1.0 - t * 0.7),
        ..Cut::default()
    })
    .collect();
    let mut g = row(n, &cuts, 0.0, if wide { [12, 6] } else { [6, 4] }, m, Mat::Satin);
    if f.hub > 0.05 {
        // The spinner: a cone with a soft tip.
        let long = hub * 1.35;
        let z0 = -r * 0.02;
        let mut l = vec![
            (-r * 0.22, hub * 1.0, Mat::Dark),
            (z0 - 0.01 * r, hub * 1.0, Mat::Dark),
            (z0, hub * 0.985, cone),
        ];
        let nose = |t: f64| (z0 + long * t, hub * 0.985 * (1.0 - t.powf(1.6)).max(0.0).powf(0.72));
        for k in 1..=14 {
            let t = f64::from(k) / 14.0;
            let t = t * (2.0 - t);
            let (z, q) = nose(t);
            l.push((z, q, cone));
        }
        g.add(spun(&l, 40, 38.0));
        g.add(bolts(v(0.0, 0.0, z0 + long * 0.045), Z, hub * 0.93, 16, r * 0.008, Mat::Steel));
        if f.mark {
            // A white spiral that shows that it turns.
            let place = |t: f64, w: f64| {
                let a = t * TAU * 1.05;
                let s = mix(0.94, 0.30, t);
                let (z, q) = nose(s + w * mix(0.050, 0.020, t));
                v(q * a.cos(), q * a.sin(), z + 0.0012)
            };
            let n = 30;
            let g2 =
                grid(n, 1, Mat::Letter, |i, j| place(i as f64 / n as f64, j as f64 * 2.0 - 1.0));
            g.add(g2.facing(Z).shaded(60.0));
        }
    }
    Ok(g.turned(f.rot).at(V::of(f.at)))
}

/// The fan of an engine in its cowling.
pub(crate) fn fan_of(n: &Nacelle) -> Fan {
    let z = -n.l * fan_cowl(n) * 0.27;
    let at = V::of(n.at) + turned(v(0.0, 0.0, z), n.rot);
    Fan {
        n: n.n.clone(),
        name: n.name.clone(),
        at: [at.x, at.y, at.z],
        rot: n.rot,
        r: n.r * 0.800,
        hub: 0.30,
        blades: n.blades,
        both: n.both,
        ..Fan::default()
    }
}

/// How long the fan's cowl is, as a share of the whole engine.
fn fan_cowl(n: &Nacelle) -> f64 {
    if n.kind == "mixed" { 1.0 } else { 0.70 }
}

/// Grooves and strips on a cowl: a ring all round.
fn seam(z: f64, r: f64, w: f64, m: Mat) -> [(f64, f64, Mat); 4] {
    [
        (z - w, r, Mat::Dark),
        (z - w * 0.8, r - w, Mat::Dark),
        (z + w * 0.8, r - w, Mat::Dark),
        (z + w, r, m),
    ]
}

pub(crate) fn nacelle(n: &Nacelle) -> Result<Geo, String> {
    let (m, lip) = (mat(&n.m)?, mat(&n.lip)?);
    let r = n.r;
    let split = n.kind != "mixed";
    let cowl = n.l * fan_cowl(n);
    // The outside from the lip back: share of the cowl, share of r.
    let out = [
        (0.0, 0.862),
        (0.004, 0.884),
        (0.015, 0.905),
        (0.045, 0.932),
        (0.10, 0.962),
        (0.18, 0.984),
        (0.30, 0.998),
        (0.42, 1.0),
        (0.56, 0.988),
        (0.70, 0.958),
        (0.85, 0.905),
        (1.0, 0.835),
    ];
    let line: Vec<(f64, f64)> = out.iter().map(|p| (p.0 * cowl, p.1 * r)).collect();
    let outer = |z: f64| through(&line, z);
    let mut p: Vec<(f64, f64, Mat)> = Vec::new();
    // From the nozzle forward over the outside, round the lip, back inside.
    let exit = outer(cowl);
    let wall = r * 0.016;
    let steps = 30;
    let grooves = [0.105, 0.46, 0.60];
    let w = (r * 0.0032).clamp(0.0022, 0.006);
    let mut stops: Vec<f64> =
        (0..=steps).map(|k| cowl * (1.0 - f64::from(k) / f64::from(steps))).collect();
    stops.retain(|z| {
        *z > 0.05 * cowl && grooves.iter().all(|g| (z - g * cowl).abs() > cowl * 0.018)
    });
    for z in &stops {
        p.push((-z, outer(*z), m));
    }
    for g in grooves {
        p.extend(seam(-g * cowl, outer(g * cowl), w, m));
    }
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The bare metal of the lip reaches back to the first groove.
    for q in &mut p {
        if q.0 >= -0.105 * cowl && q.2 == m {
            q.2 = lip;
        }
    }
    for z in [0.045, 0.028, 0.015, 0.008, 0.004, 0.0015] {
        p.push((-z * cowl, outer(z * cowl), lip));
    }
    let inner = [
        (0.0, 0.858),
        (0.0015, 0.842),
        (0.004, 0.832),
        (0.012, 0.817),
        (0.03, 0.800),
        (0.06, 0.787),
        (0.10, 0.782),
        (0.16, 0.788),
        (0.23, 0.803),
        (0.262, 0.806),
    ];
    for (k, (z, q)) in inner.iter().enumerate() {
        p.push((-z * cowl, q * r, if k < 6 { lip } else { Mat::Tone1 }));
    }
    let front = p.len();
    // Past the fan to the nozzle.
    let inside = [(0.30, 0.806), (0.45, 0.80), (0.70, 0.865), (0.88, 0.850)];
    for (k, (z, q)) in inside.iter().enumerate() {
        p.push((-z * cowl, q * r, if k == 0 { Mat::Dark } else { Mat::Tone1 }));
    }
    let last = p.len() - 1;
    p[last].2 = m;
    p.push((-cowl, exit - wall, m));
    let _ = front;
    let count = 72;
    let mut skin = wheel_closed(&p, count);
    // Chevrons at its rear edge.
    if n.chevrons > 0 {
        let deep = r * 0.10;
        let teeth = n.chevrons as f64;
        skin = skin.moved(|q| {
            let near = smooth(-cowl * 0.86, -cowl, q.x);
            if near <= 0.0 {
                return q;
            }
            let a = q.z.atan2(q.y) / TAU * teeth;
            let t = (a - a.floor() - 0.5).abs() * 2.0;
            let k = 1.0 - (t - 0.0) * deep / q.y.hypot(q.z) * 0.10;
            v(q.x - near * (1.0 - t) * deep + near * deep * 0.5, q.y * k, q.z * k)
        });
    }
    let mut g = skin.turned([0.0, -90.0, 0.0]).shaded(38.0);
    // Split lines where the doors meet: below and beside the pylon.
    let groove = |a: f64, z0: f64, z1: f64| -> Geo {
        let n = 26;
        let (s, c) = a.sin_cos();
        let d = v(c, s, 0.0);
        let side = v(-s, c, 0.0);
        let g = grid(n, 1, Mat::Dark, |i, j| {
            let z = mix(z0, z1, i as f64 / n as f64) * cowl;
            d * (outer(z) + 0.0009) + side * ((j as f64 * 2.0 - 1.0) * w * 0.7) - Z * z
        });
        g.facing(d).shaded(60.0)
    };
    for a in [-0.5 * PI, 0.5 * PI - 0.22, 0.5 * PI + 0.22] {
        g.add(groove(a, 0.115, 0.985));
    }
    // Latches along the lower split line, a drain, an access door.
    for k in 0..4 {
        let z = cowl * (0.16 + 0.09 * f64::from(k));
        let g2 = rbox([r * 0.055, r * 0.006, r * 0.028], r * 0.002, Mat::Satin).shaded(45.0);
        g.add(g2.at(v(0.0, -outer(z) - 0.0006, -z)));
    }
    let hatch = |a: f64, z0: f64, z1: f64, half: f64| -> Geo {
        let mut g = Geo::default();
        for (b, c) in [
            ((a - half, z0), (a + half, z0)),
            ((a + half, z0), (a + half, z1)),
            ((a + half, z1), (a - half, z1)),
            ((a - half, z1), (a - half, z0)),
        ] {
            let n = 8;
            let at = |i: usize| {
                let t = i as f64 / n as f64;
                (mix(b.0, c.0, t), mix(b.1, c.1, t))
            };
            let along = b.1 == c.1;
            let g2 = grid(n, 1, Mat::Dark, |i, j| {
                let (mut a, mut z) = at(i);
                let k = (j as f64 * 2.0 - 1.0) * w * 0.55;
                if along {
                    z += k / cowl
                } else {
                    a += k / r
                }
                v(a.cos(), a.sin(), 0.0) * (outer(z * cowl) + 0.0008) - Z * (z * cowl)
            });
            g.add(g2.facing(v(a.cos(), a.sin(), 0.0)).shaded(60.0));
        }
        g
    };
    g.add(hatch(-0.12 * PI, 0.17, 0.29, 0.13));
    g.add(hatch(1.12 * PI, 0.20, 0.27, 0.09));
    // A fin on its inner shoulder that keeps the wing's flow alive.
    if split {
        let a = 0.5 * PI + 0.62;
        let d = v(a.cos(), a.sin(), 0.0);
        let side = v(-a.sin(), a.cos(), 0.0);
        let (z0, z1) = (0.20 * cowl, 0.50 * cowl);
        let long = z1 - z0;
        let rings: Vec<Vec<V>> = (0..=5)
            .map(|j| {
                let t = j as f64 / 5.0;
                let h = t * r * 0.17;
                let (lead, tail) = (z0 + long * 0.72 * t, z1 - long * 0.02 * t);
                (0..12)
                    .map(|i| {
                        let s = i as f64 / 6.0;
                        let (x, k) = if s <= 1.0 { (s, 1.0) } else { (2.0 - s, -1.0) };
                        let z = mix(lead, tail, x);
                        let thick = half("flat", x) * r * 0.012 * k;
                        d * (outer(z) - 0.004 + h) + side * thick - Z * z
                    })
                    .collect()
            })
            .collect();
        g.add(outward(loft(&rings, [false, true], m)).shaded(40.0));
    }
    // Vanes behind the fan.
    let cuts: Vec<Cut> = [(0.42, 26.0), (0.62, 16.0), (0.80, 10.0)]
        .iter()
        .map(|(q, a)| Cut {
            r: r * q,
            chord: r * 0.20,
            thick: 0.09,
            pitch: 90.0 + a,
            camber: 0.05,
            ..Cut::default()
        })
        .collect();
    g.add(row(30, &cuts, -0.47 * cowl, [4, 4], Mat::Tone1, Mat::Satin));
    // The core and what comes out of it.
    let hot = Mat::Hot;
    if split {
        let tail = n.l;
        let core = [
            (0.36 * cowl, 0.30 * r, Mat::Dark),
            (0.40 * cowl, 0.42 * r, Mat::Tone1),
            (0.62 * cowl, 0.56 * r, Mat::Tone1),
            (0.84 * cowl, 0.605 * r, Mat::Satin),
            (cowl, 0.590 * r, Mat::Satin),
            (mix(cowl, tail, 0.36), 0.540 * r, Mat::Dark),
            (mix(cowl, tail, 0.365), 0.535 * r, hot),
            (mix(cowl, tail, 0.60), 0.462 * r, hot),
            (mix(cowl, tail, 0.84), 0.372 * r, hot),
            (mix(cowl, tail, 0.85), 0.360 * r, hot),
            (mix(cowl, tail, 0.70), 0.385 * r, Mat::Steel),
            (mix(cowl, tail, 0.45), 0.400 * r, Mat::Steel),
            (cowl * 0.98, 0.400 * r, Mat::Engine),
            (cowl * 0.97, 0.10 * r, Mat::Engine),
        ];
        let l: Vec<(f64, f64, Mat)> = core.iter().rev().map(|c| (-c.0, c.1, c.2)).collect();
        // The stretch belongs to the point that begins it.
        let l: Vec<(f64, f64, Mat)> =
            (0..l.len()).map(|i| (l[i].0, l[i].1, l[(i + 1).min(l.len() - 1)].2)).collect();
        g.add(spun(&l, 48, 36.0));
        let plug = [
            (tail, 0.0),
            (tail - r * 0.004, 0.022 * r),
            (tail - 0.02 * r, 0.045 * r),
            (mix(cowl, tail, 0.90), 0.155 * r),
            (mix(cowl, tail, 0.70), 0.245 * r),
            (mix(cowl, tail, 0.45), 0.29 * r),
            (cowl * 0.98, 0.28 * r),
        ];
        let l: Vec<(f64, f64, Mat)> = plug.iter().map(|c| (-c.0, c.1, hot)).collect();
        g.add(spun(&l, 32, 40.0));
        for k in 0..8 {
            let a = TAU * f64::from(k) / 8.0;
            let d = v(a.cos(), a.sin(), 0.0);
            let z = -mix(cowl, tail, 0.42);
            g.add(stick(d * (0.27 * r) + Z * z, d * (0.41 * r) + Z * z, 0.012 * r, 8, Mat::Steel));
        }
    } else {
        let l = [
            (-cowl * 0.96, 0.0, Mat::Steel),
            (-cowl * 0.955, 0.03 * r, Mat::Steel),
            (-cowl * 0.86, 0.13 * r, Mat::Steel),
            (-cowl * 0.76, 0.22 * r, Mat::Steel),
            (-cowl * 0.66, 0.26 * r, Mat::Engine),
            (-cowl * 0.655, 0.52 * r, Mat::Steel),
            (-cowl * 0.70, 0.55 * r, Mat::Steel),
            (-cowl * 0.70, 0.60 * r, Mat::Tone1),
            (-cowl * 0.40, 0.42 * r, Mat::Dark),
            (-cowl * 0.36, 0.30 * r, Mat::Dark),
        ];
        g.add(spun(&l, 40, 38.0));
    }
    // Flatter below, its face leaning.
    let lean = n.droop.to_radians().tan();
    for k in 0..g.p.len() {
        let q = g.p[k];
        let front = smooth(-cowl * 0.55, 0.0, q.z);
        let y = if q.y < 0.0 { q.y * (1.0 - n.flat * mix(0.6, 1.0, front)) } else { q.y };
        g.p[k] = v(q.x, y, q.z - q.y * lean * smooth(-cowl * 0.24, 0.0, q.z));
    }
    let mut g = g.turned(n.rot).at(V::of(n.at));
    if n.pylon.len() >= 2 {
        g.add(pylon(n, cowl, m));
    }
    Ok(g)
}

/// A closed profile about X whose last point joins the first.
fn wheel_closed(p: &[(f64, f64, Mat)], n: usize) -> Geo {
    let mut p = p.to_vec();
    p.push(p[0]);
    super::wheel(&p, n)
}

/// From the engine to what carries it: a thin body with a round nose.
fn pylon(n: &Nacelle, cowl: f64, m: Mat) -> Geo {
    let at = V::of(n.at);
    let way = |z: f64| at + turned(v(0.0, 0.0, -z), n.rot);
    let (top0, top1) = (V::of(n.pylon[0]), V::of(n.pylon[1]));
    let split = n.kind != "mixed";
    let rear = if split { n.l * 1.12 } else { n.l * 0.94 };
    let (low0, low1) = (way(cowl * 0.16), way(rear));
    let up = ((top0 + top1) * 0.5 - (low0 + low1) * 0.5).unit();
    let out = up.cross(Z).unit();
    let reach = n.r * if split { 0.45 } else { 0.80 };
    let steps = 9;
    let fine = 12;
    let rings: Vec<Vec<V>> = (0..=steps)
        .map(|j| {
            let t = j as f64 / steps as f64;
            // Starts within the engine.
            let a = (low0 + up * reach).lerp(top0, smooth(0.0, 1.0, t) * 0.35 + t * 0.65);
            let b = (low1 + up * (reach * 0.55)).lerp(top1, t);
            let mut ring = Vec::new();
            for i in 0..fine * 2 {
                let (x, k) = if i <= fine {
                    (i as f64 / fine as f64, 1.0)
                } else {
                    (2.0 - i as f64 / fine as f64, -1.0)
                };
                let s = 1.0 - (x * PI / 2.0).cos();
                ring.push(a.lerp(b, s) + out * (k * half("sym", s) * n.thick * mix(1.0, 0.92, t)));
            }
            ring
        })
        .collect();
    outward(loft(&rings, [true, true], m)).shaded(40.0)
}

pub(crate) fn nozzle(n: &Nozzle) -> Result<Geo, String> {
    let (m, inner) = (mat(&n.m)?, mat(&n.inner)?);
    let ring = n.kind == "ring";
    let flat = n.kind == "flat";
    let mut g = match n.kind.as_str() {
        "flat" => paddles(n, m, inner),
        "ring" => pipe(n, m, inner),
        "round" => petals(n, m, inner),
        k => return Err(format!("there is no nozzle {k}; there are: round, flat, ring")),
    };
    // Deep inside: the wall with its ripples, the flame holder, the last
    // wheel of the turbine.
    let (wall, deep) = (if ring { n.exit * 0.93 } else { n.r * 0.80 }, n.deep);
    let from = if ring {
        -n.l * 0.6
    } else if flat {
        deep * 0.45
    } else {
        -n.l * 0.30
    };
    let mut l: Vec<(f64, f64, Mat)> = Vec::new();
    let waves = 12;
    for k in 0..=waves {
        let z = mix(from, deep, f64::from(k) / f64::from(waves));
        l.push((z, wall, inner));
        if k < waves {
            l.push((z + deep * 0.02, wall * 0.985, inner));
        }
    }
    l.reverse();
    g.add(spun(&l, 48, 50.0));
    if flat {
        // From the flat mouth to the round pipe.
        let count = 48;
        let mouth = super::round_box(n.r * n.wide * 1.92, n.r * 1.60, n.r * 0.10, 11);
        let steps = 8;
        let rings: Vec<Vec<V>> = (0..=steps)
            .map(|j| {
                let t = smooth(0.0, 1.0, j as f64 / steps as f64);
                let z = from * j as f64 / steps as f64;
                (0..count)
                    .map(|i| {
                        let q = mouth[i % mouth.len()];
                        let a = q[1].atan2(q[0] / n.wide);
                        v(mix(q[0], a.cos() * wall, t), mix(q[1], a.sin() * wall, t), z)
                    })
                    .collect()
            })
            .collect();
        g.add(loft(&rings, [false, false], inner).flipped().shaded(45.0));
    }
    g.add(spun(
        &[
            (deep - wall * 0.75, 0.0, Mat::Hot),
            (deep - wall * 0.55, wall * 0.20, Mat::Hot),
            (deep - 0.02, wall * 0.40, Mat::Hot),
            (deep - 0.01, wall * 0.42, Mat::Engine),
            (deep, wall, Mat::Engine),
        ],
        36,
        35.0,
    ));
    if !ring {
        let cuts: Vec<Cut> = [0.40, 0.7, 0.99]
            .iter()
            .map(|q| Cut {
                r: wall * q,
                chord: wall * 0.20,
                thick: 0.10,
                pitch: 50.0,
                camber: 0.04,
                ..Cut::default()
            })
            .collect();
        g.add(row(36, &cuts, deep - wall * 0.18, [3, 3], Mat::Hot, Mat::Steel));
        // Flame holders: gutters in two rings and spokes between.
        let z = deep - wall * 0.85;
        for q in [0.42, 0.72] {
            let (w, q) = (wall * 0.030, wall * q);
            g.add(spun(
                &[
                    (z - w, q - w, Mat::Engine),
                    (z + w * 0.2, q, Mat::Engine),
                    (z - w, q + w, Mat::Steel),
                    (z + w, q, Mat::Steel),
                    (z - w, q - w, Mat::Steel),
                ],
                40,
                30.0,
            ));
        }
        for k in 0..12 {
            let a = TAU * f64::from(k) / 12.0;
            let d = v(a.cos(), a.sin(), 0.0);
            let (a, b) = (d * (wall * 0.18) + Z * z, d * (wall * 0.985) + Z * z);
            g.add(stick(a, b, wall * 0.018, 8, Mat::Steel));
        }
    }
    Ok(g.turned(n.rot).at(V::of(n.at)))
}

/// Overlapping flaps that open and close: the outer ones, the ceramic ones
/// inside, and the seals between.
fn petals(n: &Nozzle, m: Mat, inner: Mat) -> Geo {
    let count = n.petals.max(6);
    let step = TAU / count as f64;
    let (r, e, l) = (n.r, n.exit, n.l);
    let mut g = Geo::default();
    // The ring they hang on.
    g.add(spun(
        &[
            (-l * 0.10, r * 0.90, Mat::Dark),
            (-l * 0.10, r * 0.985, m),
            (-l * 0.075, r * 1.0, m),
            (0.012, r * 1.0, m),
            (0.012, r * 0.96, m),
        ],
        60,
        35.0,
    ));
    // Out over the hump and in to the lip.
    let outside = [(0.0, 0.985), (0.12, 1.0), (0.35, 0.985), (0.70, 0.90), (1.0, e / r)];
    let line: Vec<(f64, f64)> = outside.iter().map(|p| (p.0, p.1 * r)).collect();
    let flap = |wide: f64,
                sink: f64,
                thick: f64,
                t0: f64,
                t1: f64,
                point: f64,
                m: Mat,
                low: bool|
     -> Geo {
        let (na, nz) = if wide > 0.6 { (6, 9) } else { (4, 8) };
        let ring = |j: usize| -> Vec<V> {
            let t = mix(t0, t1, j as f64 / nz as f64);
            let place = |i: usize, h: f64| {
                let u = i as f64 / na as f64 * 2.0 - 1.0;
                // Flat across, its edges a little lower.
                let half = step / 2.0 * wide;
                let q = through(&line, t) - sink;
                let a = u * half;
                let flat = q * half.cos() / a.cos();
                let q = mix(q, flat, 0.72) + if low { -h } else { h - thick };
                let end = 1.0 - point * u.abs().powf(1.6) * smooth(0.55, 1.0, (t - t0) / (t1 - t0));
                v(q * a.sin(), q * a.cos(), -l * (t0 + (t - t0) * end))
            };
            let mut ring: Vec<V> = (0..=na).map(|i| place(i, thick)).collect();
            ring.extend((0..=na).rev().map(|i| place(i, 0.0)));
            ring
        };
        let rings: Vec<Vec<V>> = (0..=nz).map(ring).collect();
        outward(loft(&rings, [true, true], m)).shaded(42.0)
    };
    let thick = r * 0.018;
    let one = {
        let mut one = flap(0.93, 0.0, thick, 0.07, 1.0, 0.035, m, false);
        // A rib down its middle, and the bolt of its hinge.
        let nz = 7;
        let rib: Vec<Vec<V>> = (0..=nz)
            .map(|j| {
                let t = mix(0.10, 0.62, j as f64 / nz as f64);
                let q = through(&line, t);
                let w = r * 0.016 * (1.0 - 0.5 * t);
                let h = r * 0.020 * (1.0 - t).max(0.15);
                [(-1.0, -0.4), (1.0, -0.4), (0.7, 1.0), (-0.7, 1.0)]
                    .iter()
                    .map(|(a, b)| v(a * w, q * 0.995 + b * h, -l * t))
                    .collect()
            })
            .collect();
        one.add(outward(loft(&rib, [true, true], m)).shaded(40.0));
        let y = through(&line, 0.09) + r * 0.006;
        let w = r * step * 0.20;
        one.add(stick(v(-w, y, -l * 0.085), v(w, y, -l * 0.085), r * 0.016, 10, Mat::Steel));
        one
    };
    let seal = flap(0.42, thick * 1.05, thick * 0.7, 0.09, 0.985, 0.0, Mat::Steel, false);
    let deep = {
        // The inner flaps, from the lip in to the throat and out again.
        let (na, nz) = (4, 8);
        let shape = [(0.985, e * 0.955), (0.72, e * 0.90), (0.50, e * 0.88), (0.30, r * 0.80)];
        let mut one = Geo::default();
        for (w, sink, m) in [(0.90, 0.0, inner), (0.5, -r * 0.008, Mat::Steel)] {
            let g2 = grid(na, nz, m, |i, j| {
                let s = j as f64 / nz as f64 * 3.0;
                let k = (s as usize).min(2);
                let f = s - k as f64;
                let (a, b) = (shape[k], shape[k + 1]);
                let (t, q) = (mix(a.0, b.0, f), mix(a.1, b.1, f) - sink);
                let half = step / 2.0 * w;
                let u = (i as f64 / na as f64 * 2.0 - 1.0) * half;
                let q = q * half.cos() / u.cos();
                let turn = if w < 0.6 { step / 2.0 } else { 0.0 };
                v(q * (u + turn).sin(), q * (u + turn).cos(), -l * t)
            });
            let mid = if w < 0.6 { step / 2.0 } else { 0.0 };
            one.add(g2.facing(v(-mid.sin(), -mid.cos(), 0.0)).shaded(40.0));
        }
        one
    };
    for k in 0..count {
        let a = 360.0 * k as f64 / count as f64;
        g.add(one.clone().turned([0.0, 0.0, a]));
        g.add(seal.clone().turned([0.0, 0.0, a + 180.0 / count as f64]));
        g.add(deep.clone().turned([0.0, 0.0, a]));
    }
    g
}

/// Two paddles between side walls: a flat nozzle that turns its jet.
fn paddles(n: &Nozzle, m: Mat, inner: Mat) -> Geo {
    let (h, e, l) = (n.r, n.exit, n.l);
    let w = n.r * n.wide;
    let mut g = Geo::default();
    let one = {
        // A wedge: the outer skin runs in to the edge, the inner one back.
        let side = |x: f64| -> Vec<V> {
            vec![
                v(x, h * 0.98, 0.0),
                v(x, h * 0.94, -l * 0.30),
                v(x, mix(h, e, 0.62), -l * 0.70),
                v(x, e, -l),
                v(x, e * 0.955, -l * 0.995),
                v(x, e * 0.66, -l * 0.55),
                v(x, e * 0.74, -l * 0.28),
                v(x, h * 0.80, 0.0),
            ]
        };
        let steps = 14;
        let rings: Vec<Vec<V>> = (0..=steps)
            .map(|k| {
                let x = mix(-w * 0.965, w * 0.965, k as f64 / steps as f64);
                // Its edge is cut in points.
                side(x)
                    .into_iter()
                    .map(|p| {
                        let t = (-p.z / l).clamp(0.0, 1.0);
                        v(p.x, p.y, p.z + l * 0.16 * (x.abs() / w) * smooth(0.6, 1.0, t))
                    })
                    .collect()
            })
            .collect();
        let mut one = loft(&rings, [true, true], m);
        let n = 8;
        for j in 0..steps {
            for i in 3..n - 1 {
                one.m[j * n + i] = inner;
            }
        }
        let mut one = outward(one).shaded(30.0);
        for k in 0..5 {
            let x = mix(-0.8, 0.8, f64::from(k) / 4.0) * w;
            one.add(stick(
                v(x, h * 0.955, -l * 0.27),
                v(x, mix(h, e, 0.60) + h * 0.004, -l * 0.68),
                h * 0.012,
                8,
                Mat::Steel,
            ));
        }
        one
    };
    g.add(one.clone());
    g.add(one.turned([0.0, 0.0, 180.0]));
    for s in [1.0, -1.0] {
        let p = [
            [0.0, -h * 0.98],
            [l * 0.55, -h * 0.80],
            [l * 0.86, -e * 0.55],
            [l * 0.94, 0.0],
            [l * 0.86, e * 0.55],
            [l * 0.55, h * 0.80],
            [0.0, h * 0.98],
            [-0.01, 0.0],
        ];
        g.add(super::slab(&p, v(s * w * 0.99, 0.0, 0.0), -Z, Y, h * 0.05, m));
    }
    g
}

/// A plain pipe with a rolled lip and a clamp round it.
fn pipe(n: &Nozzle, m: Mat, inner: Mat) -> Geo {
    let (r, e, l) = (n.r, n.exit, n.l);
    let t = r * 0.025;
    let mid = mix(e, r, 0.36);
    spun(
        &[
            (-l * 0.60, e * 0.93, inner),
            (-l * 0.98, e - t, m),
            (-l, e - t * 0.5, m),
            (-l * 0.985, e, m),
            (-l * 0.60, mid, Mat::Steel),
            (-l * 0.598, mid + t * 0.6, Mat::Steel),
            (-l * 0.56, mid + t * 0.6, Mat::Steel),
            (-l * 0.558, mid, m),
            (0.0, r, m),
        ],
        48,
        36.0,
    )
}

/// From an outline of the skin to the round face of an engine.
pub(crate) fn duct(shop: &Shop, d: &Duct) -> Result<Geo, String> {
    let c = shop.line(&d.c)?;
    let (m, lip) = (mat(&d.m)?, mat(&d.lip_m)?);
    let mut p = c.line.p.clone();
    let (a, b) = (p[p.len() - 1], p[0]);
    if !c.closed && !d.both && a.x.abs() < 1e-3 && b.x.abs() < 1e-3 {
        // One in the middle: the other side is the same.
        let back: Vec<V> = p.iter().rev().skip(1).map(|q| q.mirrored()).collect();
        p.extend(back);
    } else if !c.closed {
        // Straight back from its end to its start.
        for k in 1..12 {
            p.push(a.lerp(b, f64::from(k) / 12.0));
        }
        p.push(b);
    }
    let n = 56;
    let line = Line::new(p);
    let mut ring: Vec<V> = (0..n).map(|k| line.get(k as f64 / n as f64)).collect();
    let mid = ring.iter().fold(V::default(), |a, q| a + *q) * (1.0 / n as f64);
    // Anticlockwise as seen from the front, starting to the left.
    let angle = |q: V| (q.y - mid.y).atan2(q.x - mid.x);
    let turn: f64 = (0..n)
        .map(|k| {
            let (a, b) = (ring[k] - mid, ring[(k + 1) % n] - mid);
            a.x * b.y - b.x * a.y
        })
        .sum();
    if turn < 0.0 {
        ring.reverse();
    }
    let first =
        (0..n).min_by(|a, b| angle(ring[*a]).abs().total_cmp(&angle(ring[*b]).abs())).unwrap_or(0);
    ring.rotate_left(first);
    let to = V::of(d.to);
    let goal: Vec<V> = (0..n)
        .map(|k| {
            let a = TAU * k as f64 / n as f64;
            to + v(a.cos() * d.r, a.sin() * d.r, 0.0)
        })
        .collect();
    let steps = 22;
    let mut rings: Vec<Vec<V>> = Vec::new();
    // Which way the opening looks: one in a side not to the front.
    let out =
        (0..n).fold(V::default(), |a, k| a + (ring[k] - mid).cross(ring[(k + 1) % n] - mid)).unit();
    let out = if out.dot(mid - to) < 0.0 { -out } else { out };
    // Square to its edge, into the opening.
    let into: Vec<V> = (0..n)
        .map(|k| {
            let along = (ring[(k + 1) % n] - ring[(k + n - 1) % n]).unit();
            let q = out.cross(along).unit();
            if q.dot(mid - ring[k]) < 0.0 { -q } else { q }
        })
        .collect();
    // One that looks ahead begins straight to the rear, however raked it is.
    let begin = (-out).lerp(-Z, smooth(0.45, 0.75, out.z)).unit();
    // Round the lip first.
    let e = d.lip;
    for a in [0.0f64, 0.5, 1.0] {
        let a = a * PI / 2.0;
        rings.push(
            ring.iter()
                .zip(&into)
                .map(|(q, into)| *q + *into * (e * (1.0 - a.cos())) + out * (e * 0.7 * a.sin()))
                .collect(),
        );
    }
    let front = rings.len();
    for j in 0..=steps {
        let t = j as f64 / steps as f64;
        // In through the opening, and on straight to the rear.
        let (h0, h1) = (2.0 * t.powi(3) - 3.0 * t * t + 1.0, t.powi(3) - 2.0 * t * t + t);
        let h3 = t.powi(3) - t * t;
        rings.push(
            ring.iter()
                .zip(&goal)
                .zip(&into)
                .map(|((q, g), into)| {
                    let a = *q + *into * (e * mix(1.6, 2.2, smooth(0.0, 0.2, t))) - out * (e * 0.4);
                    let far = (a - *g).len();
                    a * h0 + begin * (far * h1) + *g * (1.0 - h0) - Z * (far * h3)
                })
                .collect(),
        );
    }
    let mut g = grid(n, rings.len() - 1, m, |i, j| rings[j][i % n]);
    for j in 0..front {
        g.m[j * n..(j + 1) * n].fill(lip);
    }
    // It is seen from inside.
    let q = g.q[(front + steps / 2) * n];
    let middle =
        rings[front + steps / 2].iter().fold(V::default(), |a, q| a + *q) * (1.0 / n as f64);
    if g.face_normal(q).dot(middle - g.p[q[0] as usize]) < 0.0 {
        g = g.flipped();
    }
    Ok(g.shaded(50.0))
}
