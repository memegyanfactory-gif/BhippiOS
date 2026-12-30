//! What a rider touches and sees: saddles, grips, levers, dials, mudguards,
//! foot rests.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::frame::path;
use super::*;
use crate::font;
use crate::parts::trim::mat;

/// Short stitches along a line, each a flat bit of thread on the skin.
fn stitches(line: &Line, up: impl Fn(f64) -> V, g: &mut Geo) {
    let step = 0.0085;
    let n = (line.length() / step) as usize;
    let first = g.islands();
    for k in 0..n {
        let s = (k as f64 + 0.5) * step;
        let (a, b) = (line.along(s - 0.0027), line.along(s + 0.0027));
        let u = up(s / line.length());
        let side = (b - a).cross(u).unit() * 0.00055;
        let lift = u * 0.0005;
        let one = grid(1, 1, Mat::Stitch, |i, j| {
            (if i == 0 { a } else { b }) + side * (j as f64 * 2.0 - 1.0) + lift
        });
        alike(g, one.facing(u), first);
    }
}

pub(super) fn saddle(s: &Saddle) -> Result<Geo, String> {
    if s.s.len() < 2 {
        return Err("a saddle needs two or more of: z, height, width, crown, thickness".into());
    }
    let (m, m2, base) = (mat(&s.m)?, mat(&s.m2)?, mat(&s.base)?);
    let mut list = s.s.clone();
    list.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (z0, z1) = (list[0][0], list[list.len() - 1][0]);
    let value = |z: f64, k: usize| {
        let stops: Vec<(f64, f64)> = list.iter().map(|a| (a[0], a[k])).collect();
        through(&stops, z)
    };
    // Where it is cut across; closer together at seams and round ends.
    let n = ((z1 - z0) / 0.016).ceil() as usize;
    let mut zs: Vec<f64> = (0..=n).map(|i| mix(z0, z1, i as f64 / n as f64)).collect();
    let seams: Vec<f64> = if s.ribs[2] > 0.0 {
        let (a, b) = (s.ribs[0].min(s.ribs[1]), s.ribs[0].max(s.ribs[1]));
        let k = ((b - a) / s.ribs[2]).round() as usize;
        (0..=k).map(|i| mix(a, b, i as f64 / k.max(1) as f64)).collect()
    } else {
        Vec::new()
    };
    zs.retain(|z| seams.iter().all(|q| (z - q).abs() > 0.010));
    zs.extend(seams.iter().flat_map(|q| [q - 0.0065, q - 0.0018, *q, q + 0.0018, q + 0.0065]));
    let end = s.round * 0.9;
    zs.retain(|z| *z > z0 + end && *z < z1 - end);
    for t in [0.0f64, 0.12, 0.34, 0.62, 1.0] {
        zs.extend([z0 + end * t, z1 - end * t]);
    }
    zs.sort_by(f64::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 0.0006);
    let press = |z: f64| -> f64 {
        let d = seams.iter().map(|q| (z - q).abs()).fold(f64::MAX, f64::min);
        if d < 0.0009 { 0.0046 } else { 0.0046 * (-(d / 0.0042).powi(2)).exp() }
    };
    let section = |z: f64| -> (Vec<V>, Vec<u8>) {
        let (y, w, crown, thick) = (value(z, 1), value(z, 2), value(z, 3), value(z, 4));
        // Round ends.
        let near = (z - z0).min(z1 - z).max(0.0);
        let k = (1.0 - (1.0 - (near / end).min(1.0)).powi(2)).sqrt();
        let draw = s.round * (1.0 - k);
        let half = (w / 2.0 - draw).max(0.004);
        let r = s.round.min(half * 0.8).min(thick * 0.45);
        let inner = half - r;
        // Its seams end before the piping.
        let top = |x: f64| {
            let seam = press(z) * (1.0 - smooth(0.70, 0.98, x.abs() / inner));
            y - crown * (x / (w / 2.0)).abs().powf(2.4) - draw * 0.9 - seam
        };
        let mut p: Vec<(P2, u8)> = Vec::new();
        for i in 0..=7 {
            let x = inner * f64::from(i) / 7.0;
            p.push(([x, top(x)], 0));
        }
        let ye = top(inner);
        for i in 1..=4 {
            let a = FRAC_PI_2 * (1.0 - f64::from(i) / 4.0);
            p.push(([inner + r * a.cos(), ye - r + r * a.sin()], 0));
        }
        let foot = (y - thick + draw * 0.8).min(ye - r - 0.002);
        for i in 1..=4 {
            let t = f64::from(i) / 4.0;
            p.push(([half - s.tuck * t.powf(1.4), mix(ye - r, foot, t)], 1));
        }
        for i in 1..=3 {
            let t = f64::from(i) / 3.0;
            p.push(([(half - s.tuck) * (1.0 - t), foot], 2));
        }
        let mut ring: Vec<V> = p.iter().map(|(q, _)| v(q[0], q[1], z)).collect();
        let mut kind: Vec<u8> = p.iter().skip(1).map(|q| q.1).collect();
        let back: Vec<V> = (1..p.len() - 1).rev().map(|i| v(-p[i].0[0], p[i].0[1], z)).collect();
        kind.extend((1..p.len()).rev().map(|i| p[i].1));
        ring.extend(back);
        (ring, kind)
    };
    let all: Vec<(Vec<V>, Vec<u8>)> = zs.iter().map(|z| section(*z)).collect();
    let rings: Vec<Vec<V>> = all.iter().map(|a| a.0.clone()).collect();
    let kinds = &all[0].1;
    let mut g = loft(&rings, [true, true], m);
    let per = rings[0].len();
    for k in 0..per * (rings.len() - 1) {
        g.m[k] = [m, m2, base][kinds[k % per] as usize];
    }
    let mut g = outward(g).shaded(48.0);
    // The seam along its shoulder, with piping, and stitches beside it.
    let mut more = Geo::default();
    let at = 7 + 4;
    let inside = |k: usize| rings[k][at];
    let line: Vec<V> = (1..rings.len() - 1).map(inside).collect();
    if !s.piping.is_empty() {
        let pm = mat(&s.piping)?;
        for side in [1.0, -1.0] {
            let p: Vec<V> = line.iter().map(|p| v(p.x * side, p.y, p.z)).collect();
            more.add(tube(&p, 0.0024, 8, pm));
        }
    }
    let below: Vec<V> =
        (2..rings.len() - 2).map(|k| rings[k][at].lerp(rings[k][at + 1], 0.55)).collect();
    for side in [1.0, -1.0] {
        let p: Vec<V> = below.iter().map(|p| v(p.x * side, p.y, p.z)).collect();
        stitches(&Line::new(p), |_| X * side, &mut more);
    }
    for z in &seams {
        let (ring, _) = section(*z + 0.0052);
        let p: Vec<V> = (0..=9)
            .rev()
            .map(|i| v(-ring[i].x, ring[i].y, ring[i].z))
            .chain((1..=9).map(|i| ring[i]))
            .collect();
        stitches(&Line::new(p), |_| Y, &mut more);
    }
    g.add(more.shaded(50.0));
    Ok(g)
}

pub(super) fn guard(c: &Guard) -> Result<Geo, String> {
    let (m, inner) = (mat(&c.m)?, mat(&c.inner)?);
    let (a0, a1) = (c.span[0].to_radians(), c.span[1].to_radians());
    if a1 <= a0 {
        return Err("a mudguard's `span` goes from a smaller to a larger angle".into());
    }
    let tips = c.tips.map(f64::to_radians);
    // Closer together where the ends draw in.
    let ease = |t: f64| {
        let e = t * t * (3.0 - 2.0 * t);
        mix(t, e, 0.65)
    };
    let nu = (((a1 - a0) * c.r / 0.017).ceil() as usize).clamp(16, 96);
    let nv = 16;
    let skin = |i: usize, j: usize, off: f64| -> V {
        let a = mix(a0, a1, ease(i as f64 / nu as f64));
        let u = j as f64 / nv as f64 * 2.0 - 1.0;
        // Points crowd at the edges.
        let u = (u * FRAC_PI_2).sin().mul_add(0.35, u * 0.65);
        let near = |d: f64, tip: f64| {
            if tip <= 0.0 {
                1.0
            } else {
                (1.0 - (1.0 - (d / tip).min(1.0)).powi(2)).max(0.0).sqrt()
            }
        };
        let k = near(a - a0, tips[0]).min(near(a1 - a, tips[1])).max(0.16);
        let t = (a - a0) / (a1 - a0);
        let out = c.flare * smooth(0.55, 1.0, t).powi(2);
        let r = c.r + out - c.drop * (u * k).abs().powf(c.pow) - off;
        polar(c.x + u * k * (c.w / 2.0 - off), r, a) + v(0.0, c.c[1], c.c[0])
    };
    let mut g = away_from(grid(nu, nv, m, |i, j| skin(i, j, 0.0)), c.c, true);
    g.add(away_from(grid(nu, nv, inner, |i, j| skin(i, j, c.thick)), c.c, false));
    // Its edge, rolled over a wire.
    let mut round: Vec<(usize, usize)> = Vec::new();
    round.extend((0..nu).map(|i| (i, 0)));
    round.extend((0..nv).map(|j| (nu, j)));
    round.extend((0..nu).map(|i| (nu - i, nv)));
    round.extend((0..nv).map(|j| (0, nv - j)));
    let line: Vec<V> = round.iter().map(|(i, j)| skin(*i, *j, c.thick / 2.0)).collect();
    let ups: Vec<V> = (line.iter()).map(|p| v(0.0, p.y - c.c[1], p.z - c.c[0]).unit()).collect();
    g.add(outward(hoop(&line, &ups, &oval(c.lip * 2.0, c.lip * 2.0, 2.0, 8), m)));
    Ok(g.shaded(44.0))
}

/// A skin round an axle at (z, y), looking away from it or towards it.
fn away_from(g: Geo, c: P2, out: bool) -> Geo {
    let sum: f64 = (g.q.iter())
        .map(|q| {
            let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
            g.face_normal(*q).dot(v(0.0, mid.y - c[1], mid.z - c[0]))
        })
        .sum();
    if (sum > 0.0) == out { g } else { g.flipped() }
}

pub(super) fn grip(c: &Grip) -> Result<Geo, String> {
    let (at, to) = (V::of(c.at), V::of(c.to));
    let long = (to - at).len();
    if long < 0.03 {
        return Err("a grip goes from its inner end `at` out to `to`".into());
    }
    let (m, lm, em) = (mat(&c.m)?, mat(&c.lever_m)?, mat(&c.end)?);
    let d = (to - at).unit();
    // Straight ahead and up, seen from the grip.
    let front = (Z - d * Z.dot(d)).unit();
    let up = {
        let k = d.cross(front);
        if k.y > 0.0 { k } else { -k }
    };
    let r = c.r;
    let put = |g: Geo| set(g, at, d, up);
    let mut g = Geo::default();
    match c.style.as_str() {
        "rubber" => {
            let mut p = vec![
                (0.0, r * 0.70),
                (0.0, r + 0.0060),
                (0.0008, r + 0.0070),
                (0.0040, r + 0.0070),
                (0.0052, r + 0.0056),
                (0.0062, r + 0.0010),
            ];
            let n = ((long - 0.016) / 0.0062) as usize;
            for k in 0..n {
                let x = 0.010 + k as f64 * 0.0062;
                p.extend([
                    (x, r - 0.0009),
                    (x + 0.0010, r),
                    (x + 0.0046, r),
                    (x + 0.0056, r - 0.0009),
                ]);
            }
            p.extend([
                (long - 0.0040, r + 0.0018),
                (long - 0.0008, r + 0.0018),
                (long, r + 0.0006),
                (long, r * 0.70),
            ]);
            g.add(put(lathe(&p, 28, Mat::Rubber)));
        }
        "chrome" => {
            // Rings of rubber let into a bright sleeve.
            let mut p =
                vec![(0.0, r * 0.7), (0.0, r + 0.0050), (0.0050, r + 0.0060), (0.0100, r + 0.0010)];
            p.extend([
                (long - 0.010, r + 0.0010),
                (long - 0.004, r + 0.0030),
                (long, r + 0.0016),
                (long, r * 0.7),
            ]);
            g.add(put(lathe(&p, 32, Mat::Chrome)));
            let n = 5;
            for k in 0..n {
                let x = mix(0.022, long - 0.022, k as f64 / (n - 1) as f64);
                let q = [
                    (x - 0.007, r + 0.0006),
                    (x - 0.006, r + 0.0030),
                    (x + 0.006, r + 0.0030),
                    (x + 0.007, r + 0.0006),
                ];
                g.add(put(lathe(&q, 32, Mat::Rubber)));
            }
        }
        "tape" => {}
        other => return Err(format!("no grip {other}; there are: rubber, chrome, tape")),
    }
    let w = r * 0.94;
    let weight = [
        (long + 0.0006, w * 0.7),
        (long + 0.0006, w),
        (long + 0.0120, w),
        (long + 0.0126, w * 0.90),
        (long + 0.0146, w * 0.90),
        (long + 0.0152, w),
        (long + 0.0260, w * 0.98),
        (long + 0.0290, w * 0.86),
        (long + 0.0290, w * 0.42),
    ];
    g.add(put(lathe(&weight, 28, em)));
    g.add(put(lathe(
        &[(long + 0.0290, w * 0.42), (long + 0.0230, w * 0.40), (long + 0.0230, 0.0002)],
        6,
        Mat::Dark,
    )));
    // In the grip's own measures: x out along it, y up, z ahead or behind.
    let zf = d.cross(up).dot(front).signum();
    let own = |x: f64, y: f64, f: f64| v(x, y, f * zf);
    if c.switches {
        g.add(put(rbox([0.034, 0.040, 0.040], 0.010, m).at(own(-0.0190, 0.0, 0.0))));
        g.add(put(rbox([0.0012, 0.0405, 0.0405], 0.0004, Mat::Dark).at(own(-0.0190, 0.0, 0.0))));
        // Its buttons look at the rider.
        let knobs: [(f64, f64, [f64; 2], Mat); 3] = [
            (-0.0255, 0.0085, [0.0120, 0.0075], Mat::Caliper),
            (-0.0245, -0.0035, [0.0145, 0.0070], Mat::Rubber),
            (-0.0110, -0.0010, [0.0070, 0.0140], Mat::Rubber),
        ];
        for (x, y, s, k) in knobs {
            g.add(put(rbox([s[0], s[1], 0.008], 0.0022, k).at(own(x, y, -0.0205))));
        }
    }
    if c.lever[0] > 0.0 {
        let far = c.lever[0];
        let tilt = c.lever[1].to_radians();
        let ahead = |x: f64, f: f64| own(x, -f * tilt.sin(), f * tilt.cos());
        let flat = own(0.0, tilt.cos(), tilt.sin());
        // The clamp on the bar with its arm to the pivot.
        let q = r * 0.70;
        let ring = [
            (-0.0585, q),
            (-0.0585, q + 0.0070),
            (-0.0575, q + 0.0080),
            (-0.0445, q + 0.0080),
            (-0.0435, q + 0.0070),
            (-0.0435, q),
        ];
        g.add(put(lathe(&ring, 28, m)));
        let arm = [ahead(-0.051, 0.010), ahead(-0.048, far * 0.36), ahead(-0.036, far * 0.62)];
        let arm = spline(&arm, &[], false, 5);
        g.add(put(swept(
            &arm,
            flat,
            |t| plate(mix(0.024, 0.018, t), mix(0.017, 0.020, t), 0.005, 3),
            m,
        )));
        let pivot = [(-0.0118, 0.0002), (-0.0118, 0.0070), (0.0118, 0.0070), (0.0118, 0.0002)];
        let p = ahead(-0.034, far * 0.62);
        g.add(put(set(lathe(&pivot, 18, Mat::Steel), p, flat, X)));
        // The lever: a blade that bends back to the grip and ends in a ball.
        let line = [
            ahead(-0.038, far * 0.60),
            ahead(-0.022, far * 0.86),
            ahead(0.004, far * 1.00),
            ahead(long * 0.40, far * 0.98),
            ahead(long * 0.75, far * 0.90),
            ahead(long * 1.00, far * 0.98),
        ];
        let line = spline(&line, &[], false, 7);
        let blade = swept(
            &line,
            flat,
            |t| {
                let w = mix(0.0092, 0.0068, smooth(0.1, 0.9, t));
                plate(w, mix(0.0170, 0.0105, smooth(0.0, 0.7, t)), 0.0032, 3)
            },
            lm,
        );
        g.add(put(blade));
        let tip = line[line.len() - 1];
        g.add(put(blob([0.0165, 0.0135, 0.0135], 2.0, 6, lm).at(tip)));
    }
    match c.cup.as_str() {
        "" => {}
        "sport" => {
            let foot = own(-0.052, r * 0.70 + 0.006, 0.022);
            let cup = foot + own(0.0, 0.034, 0.014);
            g.add(put(swept(
                &[foot, cup - own(0.0, 0.004, 0.0)],
                X,
                |_| plate(0.014, 0.006, 0.002, 2),
                m,
            )));
            let p = [
                (-0.016, 0.0002),
                (-0.016, 0.0150),
                (-0.013, 0.0180),
                (0.012, 0.0190),
                (0.0125, 0.0215),
                (0.0220, 0.0215),
                (0.0235, 0.0195),
                (0.0235, 0.0060),
                (0.0220, 0.0002),
            ];
            let mut one = lathe(&p, 28, Mat::Smoke);
            let n = 28;
            for (k, x) in one.m.iter_mut().enumerate() {
                if k / n >= 3 {
                    *x = Mat::Gloss;
                }
            }
            let y = own(0.0, 1.0, 0.0);
            g.add(put(set(one, cup, y, X)));
        }
        "box" => {
            let mid = own(-0.036, r * 0.70 + 0.022, 0.020);
            g.add(put(rbox([0.060, 0.026, 0.040], 0.006, m).at(mid)));
            g.add(put(rbox([0.063, 0.005, 0.043], 0.002, lm).at(mid + own(0.0, 0.0150, 0.0))));
            let y = own(0.0, 1.0, 0.0);
            for (x, f) in [(-0.024, 0.0), (0.024, 0.0)] {
                g.add(put(set(allen(0.0032, Mat::Steel), mid + own(x, 0.0175, f), y, X)));
            }
            let eye = [
                (0.0, 0.0068),
                (0.0014, 0.0064),
                (0.0016, 0.0050),
                (0.0006, 0.0048),
                (0.0008, 0.0002),
            ];
            let at = mid + own(-0.010, 0.0, -0.0200);
            g.add(put(set(lathe(&eye, 20, Mat::Chrome), at, own(0.0, 0.0, -1.0), X)));
        }
        other => return Err(format!("no cup {other}; there are: sport, box")),
    }
    Ok(pair(g.shaded(38.0), c.both))
}

pub(super) fn tape(t: &Tape) -> Result<Geo, String> {
    let m = mat(&t.m)?;
    let line = Line::new(path(&t.p, false, 10));
    let long = line.length();
    let steps = (long / (t.turn / 6.0)).ceil() as usize;
    let n = 18;
    let mut up = Y;
    let mut rings = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        let s = long * k as f64 / steps as f64;
        let d = line.tangent(s);
        let side = up.cross(d);
        let side = if side.len() < 1e-3 { X } else { side.unit() };
        up = d.cross(side).unit();
        let c = line.along(s);
        rings.push(
            (0..n)
                .map(|i| {
                    let a = i as f64 / n as f64 * TAU;
                    // Each round lies a little over the one before.
                    let f = (s / t.turn + i as f64 / n as f64).fract();
                    let r = t.r + 0.0009 * (1.0 - (2.0 * f - 1.0).abs().powi(4)) - 0.0005;
                    c + side * (r * a.cos()) + up * (r * a.sin())
                })
                .collect::<Vec<V>>(),
        );
    }
    let mut g = outward(loft(&rings, [true, true], m));
    // The plug at its end.
    let end = line.along(long);
    let d = line.tangent(long);
    let p = [(0.0, t.r * 1.02), (0.003, t.r * 1.02), (0.005, t.r * 0.85), (0.005, 0.0002)];
    g.add(set(lathe(&p, 24, Mat::Gloss), end, d, Y));
    Ok(pair(g.shaded(46.0), t.both))
}

/// Letters in the plane of an instrument: `at` from its middle (to the
/// right, up), so high; drawn at `x` before its face.
fn write(text: &str, at: P2, high: f64, x: f64, m: Mat) -> Geo {
    let (ribbons, long) = font::ribbons(text, 0.17, 0.0);
    let mut g = Geo::default();
    for l in ribbons.iter().filter(|l| l.len() > 1) {
        let one = grid(l.len() - 1, 1, m, |i, j| {
            let q = l[i][j];
            v(x, at[1] + (q[1] - 0.5) * high, -(at[0] + (q[0] - long / 2.0) * high))
        });
        g.add(one.facing(X));
    }
    g
}

/// A flat piece between these corners (to the right, up).
fn patch(p: [P2; 4], x: f64, m: Mat) -> Geo {
    let c = [p[0], p[1], p[3], p[2]];
    grid(1, 1, m, |i, j| {
        let q = c[i + 2 * j];
        v(x, q[1], -q[0])
    })
    .facing(X)
}

pub(super) fn dial(c: &Dial) -> Result<Geo, String> {
    let (m, face, ink, hand) = (mat(&c.m)?, mat(&c.face)?, mat(&c.ink)?, mat(&c.hand_m)?);
    let r = c.r;
    let mut g = Geo::default();
    let case = [
        (-c.deep, 0.0002),
        (-c.deep, r * 0.66),
        (-c.deep * 0.92, r * 0.78),
        (-c.deep * 0.45, r * 0.98),
        (-0.0040, r * 1.03),
        (-0.0030, r * 1.08),
        (0.0030, r * 1.09),
        (0.0075, r * 1.06),
        (0.0092, r * 1.01),
        (0.0088, r * 0.965),
        (0.0050, r * 0.945),
        (0.0, r * 0.940),
    ];
    g.add(lathe(&case, 56, m));
    g.add(lathe(&[(0.0, r * 0.945), (0.0, r * 0.55), (0.0, 0.0002)], 56, face));
    g.add(lathe(&[(0.0066, r * 0.955), (0.0086, r * 0.6), (0.0094, 0.0002)], 48, Mat::Lens));
    let [lo, hi, step] = c.scale;
    let turn = |t: f64| (t * 270.0 - 135.0_f64).to_radians();
    let on =
        |a: f64, q: f64, w: f64| -> P2 { [q * a.sin() + w * a.cos(), q * a.cos() - w * a.sin()] };
    let n = ((hi - lo) / step).round().max(1.0) as usize;
    for k in 0..=n * 5 {
        let a = turn(k as f64 / (n * 5) as f64);
        let (l, w) = if k % 5 == 0 { (0.13, 0.0105) } else { (0.065, 0.0055) };
        let (q0, q1, w) = (r * (0.90 - l), r * 0.90, r * w);
        g.add(patch([on(a, q0, -w), on(a, q0, w), on(a, q1, w), on(a, q1, -w)], 0.0004, ink));
    }
    for k in 0..=n {
        let a = turn(k as f64 / n as f64);
        let number = lo + (hi - lo) * k as f64 / n as f64;
        g.add(write(&format!("{number:.0}"), on(a, r * 0.61, 0.0), r * 0.13, 0.0004, ink));
    }
    g.add(write(&c.text, [0.0, -r * 0.36], r * 0.10, 0.0004, ink));
    // The hand on its hub.
    let a = turn(((c.hand - lo) / (hi - lo)).clamp(0.0, 1.0));
    let p = [
        on(a, -r * 0.16, -r * 0.030),
        on(a, -r * 0.16, r * 0.030),
        on(a, r * 0.80, r * 0.008),
        on(a, r * 0.80, -r * 0.008),
    ];
    g.add(patch(p, 0.0036, hand));
    let hub = [(0.0, r * 0.085), (0.0042, r * 0.085), (0.0052, r * 0.065), (0.0052, 0.0002)];
    g.add(lathe(&hub, 24, Mat::Gloss));
    // Two small signals.
    for (x, k) in [(-0.26, Mat::LensAmber), (0.26, Mat::LensRed)] {
        let one = dome(r * 0.040, k).at(v(0.0002, -r * 0.62, -x * r));
        g.add(one);
    }
    Ok(set(g, V::of(c.at), V::of(c.dir), V::of(c.up)).shaded(36.0))
}

pub(super) fn dash(c: &Dash) -> Result<Geo, String> {
    let (m, ink, ink2) = (mat(&c.m)?, mat(&c.ink)?, mat(&c.ink2)?);
    let (w, h, d) = (c.w, c.h, c.d);
    let mut g = Geo::default();
    let ring = |x: f64, k: f64, r: f64| -> Vec<V> {
        plate(w - k * 2.0, h - k * 2.0, r, 6).iter().map(|q| v(x, q[1], q[0])).collect()
    };
    let rows = [
        ring(-d, 0.012, 0.010),
        ring(-d * 0.8, 0.003, 0.012),
        ring(-d * 0.3, 0.0, 0.013),
        ring(-0.0012, 0.0, 0.013),
        ring(0.0, 0.0012, 0.012),
        ring(0.0, 0.0050, 0.009),
        ring(-0.0012, 0.0054, 0.009),
    ];
    g.add(outward(loft(&rows, [true, false], m)));
    // The pane, dark, with its picture right behind.
    let pane: Vec<V> = ring(-0.0011, 0.0050, 0.009);
    g.add(cap_of(&pane, Mat::Gloss).facing(X));
    let x = -0.0006;
    let (hw, hh) = (w / 2.0 - 0.010, h / 2.0 - 0.009);
    match c.style.as_str() {
        "race" => {
            // Revolutions as a rising row of bars, gear, speed, small facts.
            let n = 22;
            for k in 0..n {
                let t = k as f64 / n as f64;
                let (x0, x1) = (mix(-hw, hw, t), mix(-hw, hw, t + 0.66 / n as f64));
                let y0 = hh * 0.40;
                let y1 = y0 + hh * 0.60 * (0.30 + 0.70 * t.powf(1.3));
                let k = if k * 10 > n * 8 { ink2 } else { ink };
                g.add(patch([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], x, k));
            }
            g.add(write("N", [-hw * 0.62, -hh * 0.22], hh * 0.86, x, ink));
            g.add(write("0", [hw * 0.18, -hh * 0.14], hh * 0.70, x, ink));
            g.add(write("km/h", [hw * 0.66, -hh * 0.36], hh * 0.20, x, ink));
            g.add(write("ODO 1204", [hw * 0.02, -hh * 0.84], hh * 0.18, x, ink));
            g.add(write("21 C", [hw * 0.78, -hh * 0.84], hh * 0.18, x, ink));
            for k in 0..6 {
                let y0 = mix(-hh * 0.95, hh * 0.20, k as f64 / 6.0);
                let p =
                    [[hw * 0.93, y0], [hw, y0], [hw, y0 + hh * 0.13], [hw * 0.93, y0 + hh * 0.13]];
                g.add(patch(p, x, ink));
            }
        }
        "round" => {
            // A ring of marks, the speed within it.
            let q = hh * 0.96;
            for k in 0..=30 {
                let a = (f64::from(k) * 9.0 - 135.0).to_radians();
                let l = if k % 5 == 0 { 0.20 } else { 0.10 };
                let on = |r: f64, w: f64| [r * a.sin() + w * a.cos(), r * a.cos() - w * a.sin()];
                let w = hh * 0.016;
                let k = if k > 24 { ink2 } else { ink };
                g.add(patch(
                    [on(q * (1.0 - l), -w), on(q * (1.0 - l), w), on(q, w), on(q, -w)],
                    x,
                    k,
                ));
            }
            g.add(write("0", [0.0, hh * 0.08], hh * 0.62, x, ink));
            g.add(write("km/h", [0.0, -hh * 0.42], hh * 0.17, x, ink));
            if hw > hh * 1.25 {
                g.add(write("N", [-hw * 0.84, hh * 0.05], hh * 0.42, x, ink));
                g.add(write("78", [hw * 0.82, hh * 0.05], hh * 0.30, x, ink));
            }
        }
        "small" => {
            // An electric scooter's: the speed, the battery below.
            g.add(write("0", [0.0, hh * 0.30], hh * 0.90, x, ink));
            g.add(write("km/h", [0.0, -hh * 0.36], hh * 0.20, x, ink));
            for k in 0..5 {
                let x0 = mix(-hw * 0.72, hw * 0.72, k as f64 / 5.0);
                let p = [
                    [x0, -hh * 0.92],
                    [x0 + hw * 0.22, -hh * 0.92],
                    [x0 + hw * 0.22, -hh * 0.68],
                    [x0, -hh * 0.68],
                ];
                g.add(patch(p, x, ink));
            }
        }
        other => return Err(format!("no picture {other}; there are: race, round, small")),
    }
    Ok(set(g, V::of(c.at), V::of(c.dir), V::of(c.up)).shaded(36.0))
}

pub(super) fn peg(c: &Peg) -> Result<Geo, String> {
    let m = mat(&c.m)?;
    let at = V::of(c.at);
    let s = if at.x < 0.0 { -1.0 } else { 1.0 };
    let (l, r) = (c.long, c.r);
    let mut g = Geo::default();
    let out = |g: Geo| set(g, at, X * s, Y);
    match c.style.as_str() {
        "sport" => {
            let mut p = vec![(0.0, 0.0002), (0.0, r * 0.75), (0.010, r * 0.80), (0.012, r)];
            let n = ((l - 0.022) / 0.0046) as usize;
            for k in 0..n {
                let x = 0.014 + k as f64 * 0.0046;
                p.extend([(x, r), (x + 0.0026, r), (x + 0.0032, r * 0.86), (x + 0.0040, r * 0.86)]);
            }
            p.extend([
                (l - 0.006, r),
                (l - 0.004, r * 1.18),
                (l - 0.001, r * 1.18),
                (l, r * 1.05),
                (l, 0.0002),
            ]);
            g.add(out(lathe(&p, 20, m)));
        }
        "rubber" => {
            let n = 12;
            let rings: Vec<Vec<V>> = (0..=n)
                .map(|k| {
                    let t = k as f64 / n as f64;
                    let q = if k == 0 || k == n {
                        0.84
                    } else if k % 2 == 0 {
                        0.92
                    } else {
                        1.0
                    };
                    let o = plate(r * 3.0 * q, r * 1.9 * q, r * 0.7, 3);
                    o.iter().map(|q| v(mix(0.008, l, t), q[1], q[0])).collect()
                })
                .collect();
            g.add(out(outward(loft(&rings, [true, true], Mat::Rubber))));
            g.add(out(lathe(&[(-0.006, 0.0002), (-0.006, r * 0.7), (0.012, r * 0.7)], 18, m)));
            g.add(out(allen(r * 0.6, Mat::Steel).at(X * l)));
        }
        "dirt" => {
            // An open frame, teeth all round it.
            let w = c.w / 2.0;
            for z in [-w, w] {
                g.add(out(rbox([l, 0.018, 0.0040], 0.0012, m).at(v(l / 2.0, 0.0, z))));
            }
            for k in 0..4 {
                let x = mix(0.004, l - 0.003, f64::from(k) / 3.0);
                g.add(out(rbox([0.0045, 0.015, c.w], 0.0012, m).at(v(x, -0.001, 0.0))));
            }
            let n = 7;
            for k in 0..n {
                let x = mix(0.008, l - 0.007, k as f64 / (n - 1) as f64);
                for z in [-w, w] {
                    let p = [(0.0, 0.0030), (0.0050, 0.0014), (0.0052, 0.0002)];
                    g.add(out(set(lathe(&p, 6, m), v(x, 0.0085, z), Y, X)));
                }
            }
            g.add(out(lathe(&[(-0.020, 0.0002), (-0.020, r), (0.004, r)], 18, m)));
        }
        "board" => {
            // A long tread plate with strips of rubber.
            let w = c.w;
            let top = plate(l, w, 0.022, 5);
            let rows = [(0.0, 0.985), (0.0010, 1.0), (0.0060, 1.0), (0.0072, 0.985)];
            let rings: Vec<Vec<V>> = rows
                .iter()
                .map(|(y, k)| {
                    top.iter().map(|q| v(q[0] * k + l / 2.0, y - 0.008, q[1] * k)).collect()
                })
                .collect();
            g.add(out(outward(loft(&rings, [true, true], m))));
            let n = 5;
            for k in 0..n {
                let x = mix(l * 0.16, l * 0.84, k as f64 / (n - 1) as f64);
                g.add(out(
                    rbox([l * 0.085, 0.006, w * 0.86], 0.0022, Mat::Rubber).at(v(x, 0.0012, 0.0))
                ));
            }
        }
        other => {
            return Err(format!("no foot rest {other}; there are: sport, rubber, dirt, board"));
        }
    }
    // The hinge it folds up on.
    if c.style != "board" {
        g.add(out(rbox([0.020, 0.024, 0.022], 0.005, m).at(v(-0.012, 0.0, 0.0))));
        let pin = [(-0.0135, 0.0002), (-0.0135, 0.0048), (0.0135, 0.0048), (0.0135, 0.0002)];
        g.add(out(set(lathe(&pin, 14, Mat::Steel), v(-0.008, 0.0, 0.0), Y, X)));
    }
    if let [pivot, tip] = c.arm[..] {
        let p = |q: P2, x: f64| v(at.x + s * x, q[1], q[0]);
        let (a, b) = (p(pivot, 0.004), p(tip, 0.014));
        let mid = a.lerp(b, 0.5) + Y * -0.006;
        let line = spline(&[a, mid, b], &[], false, 6);
        g.add(swept(
            &line,
            X,
            |t| plate(mix(0.022, 0.013, (t * PI * 0.5).sin()), mix(0.0085, 0.0075, t), 0.0028, 3),
            m,
        ));
        let boss = [
            (-0.009, 0.0002),
            (-0.009, 0.0150),
            (0.009, 0.0150),
            (0.0095, 0.0140),
            (0.0095, 0.0002),
        ];
        g.add(set(lathe(&boss, 24, m), a, X * s, Y));
        g.add(set(allen(0.0060, Mat::Steel), a + X * (s * 0.0095), X * s, Y));
        let toe = [
            (-0.006, 0.0002),
            (-0.006, 0.0055),
            (0.004, 0.0060),
            (0.005, 0.0088),
            (0.011, 0.0092),
            (0.017, 0.0088),
            (0.023, 0.0092),
            (0.029, 0.0088),
            (0.033, 0.0070),
            (0.033, 0.0002),
        ];
        let mut one = lathe(&toe, 18, Mat::Rubber);
        for (k, x) in one.m.iter_mut().enumerate() {
            if k / 18 < 2 {
                *x = m;
            }
        }
        g.add(set(one, b, X * s, Y));
    }
    Ok(pair(g.shaded(38.0), c.both))
}
