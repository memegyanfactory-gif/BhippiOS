//! The inside of old cars: a face of wood or painted metal with round dials
//! in chrome, a radio with knobs, thin steering wheels, a lever on the
//! tunnel or on the column, a crank for the window.

use std::f64::consts::TAU;

use crate::font;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::dash::{decor, driver};
use crate::parts::soft::*;
use crate::parts::trim::{boxed, outward};
use crate::screens;
use crate::spec::Cabin;

const FLAT: [f64; 3] = [0.0; 3];
const SAME: [f64; 2] = [1.0, 1.0];

/// Its side view from under the windscreen to the driver's knees: depth and
/// height from its edge, how much the hood over the dials lifts it and pulls
/// it back.
const SIDE: [[f64; 4]; 26] = [
    [0.420, -0.085, 0.00, 0.0],
    [0.310, -0.034, 0.00, 0.0],
    [0.210, -0.008, 0.10, 0.0],
    [0.125, 0.002, 0.60, 0.0],
    [0.065, 0.005, 1.00, 0.2],
    [0.028, 0.001, 1.00, 0.7],
    [0.008, -0.010, 1.00, 1.0],
    [0.000, -0.024, 1.00, 1.0],
    [0.004, -0.036, 0.90, 1.0],
    [0.020, -0.043, 0.60, 0.6],
    [0.036, -0.045, 0.00, 0.0],
    [0.033, -0.050, 0.00, 0.0],
    [0.033, -0.055, 0.00, 0.0],
    [0.036, -0.058, 0.00, 0.0],
    [0.031, -0.098, 0.00, 0.0],
    [0.026, -0.138, 0.00, 0.0],
    [0.021, -0.178, 0.00, 0.0],
    [0.017, -0.181, 0.00, 0.0],
    [0.017, -0.186, 0.00, 0.0],
    [0.020, -0.189, 0.00, 0.0],
    [0.004, -0.196, 0.00, 0.0],
    [-0.004, -0.212, 0.00, 0.0],
    [0.002, -0.236, 0.00, 0.0],
    [0.030, -0.268, 0.00, 0.0],
    [0.110, -0.322, 0.00, 0.0],
    [0.230, -0.350, 0.00, 0.0],
];

/// A dial behind glass in a chrome ring; `cell` is its part of the screens.
fn dial(g: &mut Geo, f: &Face, r: f64, cell: [f64; 4]) {
    let ring = [
        (-0.003, r * 1.17),
        (0.004, r * 1.16),
        (0.009, r * 1.11),
        (0.0105, r * 1.05),
        (0.0095, r * 1.01),
        (0.0030, r * 0.985),
        (0.0012, r * 0.980),
    ];
    let put = |p: V| f.lathe(V::default(), p);
    g.add(lathe(&ring, 40, Mat::Chrome).moved(put).shaded(50.0));
    let (n, steps) = (40, [0.990, 0.74, 0.46, 0.20, 0.004]);
    let mut face = grid(n, steps.len() - 1, Mat::Screen, |i, j| {
        let (s, c) = ((i % n) as f64 / n as f64 * TAU).sin_cos();
        f.put(v(r * steps[j] * c, r * steps[j] * s, 0.0016))
    });
    for j in 0..steps.len() {
        for i in 0..=n {
            let (s, c) = (i as f64 / n as f64 * TAU).sin_cos();
            let (x, y) = (0.5 + 0.49 * steps[j] * c, 0.5 - 0.49 * steps[j] * s);
            face.uv[j * (n + 1) + i] =
                [(cell[0] + cell[2] * x) / screens::WIDE, (cell[1] + cell[3] * y) / screens::HIGH];
        }
    }
    g.add(face.facing(f.out()).shaded(30.0));
}

/// A small knob to pull or turn, on a stem.
fn pull(g: &mut Geo, f: &Face, at: V, r: f64, m: Mat) {
    let p = [
        (0.000, r * 1.25),
        (0.0015, r * 1.20),
        (0.0022, r * 0.45),
        (0.0110, r * 0.42),
        (0.0125, r * 0.85),
        (0.0160, r),
        (0.0215, r * 0.97),
        (0.0245, r * 0.80),
        (0.0255, 0.0004),
    ];
    g.add(lathe(&p, 20, m).moved(|q| f.lathe(at, q)).shaded(38.0));
}

/// A radio of its time: a chrome mask, a scale with a needle, five keys and
/// two knobs.
fn radio(g: &mut Geo, f: &Face) {
    let plate = |g: &mut Geo, w: f64, h: f64, d: f64, at: V, m: Mat| {
        g.add(f.on(rbox([w, h, d], (d * 0.45).min(h * 0.45), m).at(at)).shaded(45.0));
    };
    plate(g, 0.196, 0.060, 0.010, V::default(), Mat::Chrome);
    plate(g, 0.136, 0.024, 0.004, v(0.0, 0.011, 0.0042), Mat::Dark);
    for i in 0..15 {
        let high = if i % 7 == 0 {
            0.010
        } else if i % 2 == 0 {
            0.007
        } else {
            0.004
        };
        let at = v((f64::from(i) - 7.0) * 0.0084, 0.0045 + high / 2.0, 0.0065);
        plate(g, 0.0011, high, 0.0008, at, Mat::Letter);
    }
    plate(g, 0.0018, 0.018, 0.0012, v(0.021, 0.011, 0.0068), Mat::Ruby);
    for i in 0..5 {
        let at = v((f64::from(i) - 2.0) * 0.027, -0.0155, 0.008);
        plate(g, 0.0235, 0.0130, 0.012, at, Mat::Letter);
    }
    for s in [-1.0, 1.0] {
        pull(g, f, v(s * 0.083, -0.002, 0.004), 0.0120, Mat::Chrome);
    }
}

/// A round vent one can turn: a chrome ring, blades, the dark behind them.
fn vent(g: &mut Geo, f: &Face, r: f64) {
    let ring = [
        (-0.004, r * 1.14),
        (0.004, r * 1.12),
        (0.0080, r * 1.04),
        (0.0075, r * 0.96),
        (0.0010, r * 0.92),
        (-0.0010, r * 0.90),
    ];
    g.add(lathe(&ring, 32, Mat::Chrome).moved(|p| f.lathe(V::default(), p)).shaded(50.0));
    let back = [(0.0008, r * 0.93), (0.0006, r * 0.5), (0.0006, 0.0004)];
    g.add(lathe(&back, 24, Mat::Dark).moved(|p| f.lathe(V::default(), p)).shaded(40.0));
    for i in 0..5 {
        let y = (f64::from(i) - 2.0) * r * 0.36;
        let w = 2.0 * (0.86 * r * r - y * y).max(0.0).sqrt();
        let slat = rbox([w, r * 0.10, 0.006], r * 0.035, Mat::Trim).at(v(0.0, y, 0.0036));
        g.add(f.on(slat).shaded(45.0));
    }
}

pub(crate) fn dash(c: &Cabin, m: Mat, m2: Mat) -> Geo {
    let [dz, dy, dw] = c.dash;
    let x0 = driver(c);
    let half = (dw + 0.05).min(c.belt[0] - 0.045).max(dw);
    let on = |x: f64, k: f64| -> V {
        let i = (k.max(0.0).floor() as usize).min(SIDE.len() - 2);
        let q = [0, 1, 2, 3].map(|j| mix(SIDE[i][j], SIDE[i + 1][j], k - i as f64));
        let h = 1.0 - smooth(0.150, 0.225, (x - x0).abs());
        let t = (x / half).abs();
        v(x, dy + q[1] + q[2] * h * 0.020, dz + q[0] - 0.045 * t.powi(4) - q[3] * h * 0.030)
    };
    // A flat place on its face.
    let face = |x: f64, k: f64| -> Face {
        let right = (on(x - 0.02, k) - on(x + 0.02, k)).unit();
        let up = (on(x, k - 0.4) - on(x, k + 0.4)).unit();
        Face { at: on(x, k) + right.cross(up) * 0.0006, right, up }
    };
    let trims = decor(c);
    let mut g = Geo::default();
    let n = 64;
    let mut body = grid(n, SIDE.len() - 1, Mat::Trim, |i, j| {
        on(half * (2.0 * i as f64 / n as f64 - 1.0), j as f64)
    });
    for (q, k) in body.m.iter_mut().enumerate() {
        *k = match q / n {
            0..=8 => m,
            9 | 10 | 12 | 16 | 18 => Mat::Dark,
            11 | 17 => Mat::Chrome,
            13..=15 => trims,
            19..=22 => m2,
            _ => Mat::Trim,
        };
    }
    g.add(body.shaded(34.0));
    // Two large dials before the driver, a small one at each side.
    let [px, py, pw, _] = screens::DIALS;
    let cell = |q: usize| {
        [px + (q % 2) as f64 * pw / 2.0, py + (q / 2) as f64 * pw / 2.0, pw / 2.0, pw / 2.0]
    };
    for (a, r, q) in
        [(0.055, 0.0440, 0), (-0.055, 0.0440, 1), (0.132, 0.0255, 2), (-0.132, 0.0255, 3)]
    {
        dial(&mut g, &face(x0 + a, 14.5), r, cell(q));
    }
    // The middle: the radio, three levers for the heater under it.
    radio(&mut g, &face(0.0, 14.0));
    let low = face(0.0, 15.55);
    g.add(low.on(rbox([0.150, 0.022, 0.004], 0.0018, Mat::Dark)).shaded(45.0));
    for (i, x) in [-0.048, 0.0, 0.048].into_iter().enumerate() {
        let slot = rbox([0.040, 0.0024, 0.0010], 0.0004, Mat::Chrome).at(v(x, 0.0, 0.0024));
        g.add(low.on(slot).shaded(45.0));
        let at = v(x + [-0.012, 0.006, 0.014][i], 0.0, 0.0060);
        g.add(low.on(rbox([0.0060, 0.0145, 0.0095], 0.0024, Mat::Letter).at(at)).shaded(45.0));
    }
    // The lid of the glove box in a line of chrome, its lock, a clock in it.
    let s = -x0.signum();
    let (a, b) = (s * 0.140, s * (half - 0.105));
    if (b - a).abs() > 0.16 {
        let (w, h) = ((b - a).abs() / 2.0, 1.25);
        let line: Vec<V> = (0..=48)
            .map(|i| {
                let (s, c) = (f64::from(i % 48) / 48.0 * TAU).sin_cos();
                let p = |x: f64| x.signum() * x.abs().powf(0.22);
                let (x, k) = ((a + b) / 2.0 + w * p(c), 14.5 + h * p(s));
                on(x, k) + face(x, k).out() * 0.0010
            })
            .collect();
        let ups: Vec<V> = line.iter().map(|_| face((a + b) / 2.0, 14.5).out()).collect();
        g.add(
            sweep(&line, Some(&ups), &bar_section(0.0030, 0.0022, 0.0008), Mat::Chrome)
                .shaded(50.0),
        );
        let f = face((a + b) / 2.0, 15.2);
        let lock = [(0.0, 0.0115), (0.004, 0.0110), (0.0062, 0.0090), (0.0060, 0.0004)];
        g.add(lathe(&lock, 20, Mat::Chrome).moved(|p| f.lathe(V::default(), p)).shaded(40.0));
        g.add(
            f.on(rbox([0.0018, 0.0075, 0.001], 0.0004, Mat::Dark).at(v(0.0, 0.0, 0.0063)))
                .shaded(40.0),
        );
    }
    for s in [-1.0, 1.0] {
        let x = s * (half - 0.055);
        if (x - x0).abs() > 0.195 {
            vent(&mut g, &face(x, 14.5), 0.029);
        }
    }
    // Knobs to pull on the roll below, left and right of the column.
    for (i, x) in [-0.215, -0.175, -0.135, 0.135, 0.175].into_iter().enumerate() {
        let f = Face::new(on(x0 + x, 20.8), -4.0, 0.0);
        pull(&mut g, &f, V::default(), 0.0078, if i == 1 { Mat::Ruby } else { Mat::Chrome });
    }
    // From the dash to the windscreen's foot.
    let front = c.ends[0].max(dz + if half < 0.5 { 0.20 } else { 0.44 });
    let cowl = grid(16, 3, Mat::Dark, |i, j| {
        let q = on(half * (2.0 * i as f64 / 16.0 - 1.0), 0.0);
        let t = j as f64 / 3.0;
        v(q.x, mix(q.y, c.belt[1] - 0.02, t), mix(q.z, front, t))
    });
    g.add(cowl.facing(Y).shaded(50.0));
    if !c.alone {
        let sports = helm(c) == "three";
        let at = v(x0, dy - if sports { 0.062 } else { 0.070 }, dz - 0.190);
        let (tilt, r) = if sports { (20.0, 0.182) } else { (30.0, 0.198) };
        g.add(wheel(c, at, tilt, r, m, m2));
    }
    g
}

/// Which wheel it has: `ring` with a horn ring, `three` slotted spokes and a
/// thin wooden rim, `pad` with a padded middle.
fn helm(c: &Cabin) -> &str {
    match c.helm.as_str() {
        "" if decor(c) == Mat::Wood => "three",
        "" => "ring",
        k => k,
    }
}

/// The steering wheel with its column. In its own ways X is to the driver's
/// right, Y up, Z to the driver.
fn wheel(c: &Cabin, at: V, tilt: f64, r: f64, m: Mat, m2: Mat) -> Geo {
    let kind = helm(c);
    let (thick, rim) = match kind {
        "three" => (0.0122, if decor(c) == Mat::Wood { Mat::Wood } else { m }),
        "pad" => (0.0150, m),
        _ => (0.0105, m),
    };
    let mut g = Geo::default();
    let (n, k) = (96usize, 14usize);
    let mut hoop = grid(n, k, rim, |i, j| {
        let (s, c) = ((i % n) as f64 / n as f64 * TAU).sin_cos();
        let b = (j % k) as f64 / k as f64 * TAU;
        let (t, u) = b.sin_cos();
        // Waves for the fingers on the far side.
        let wave = if t < -0.2 { 1.0 + 0.10 * ((i % 4) as f64 / 4.0 * TAU).cos() } else { 1.0 };
        let q = r + thick * u;
        v(q * c, q * s, thick * 1.08 * t * wave)
    });
    if kind == "three" {
        // The metal of the spokes shows between the two halves of the wood.
        for (q, x) in hoop.m.iter_mut().enumerate() {
            if q / n == k / 2 || q / n == k / 2 - 1 {
                *x = Mat::Satin;
            }
        }
    }
    g.add(outward(hoop).shaded(60.0));
    let way = |deg: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        (v(c, s, 0.0), v(-s, c, 0.0))
    };
    // A bar along a spoke, `off` beside its middle at both ends.
    let bar = |deg: f64, from: f64, to: f64, off: [f64; 2], w: f64, h: f64, m: Mat| -> Geo {
        let (a, b) = way(deg);
        let p: Vec<V> = (0..=6)
            .map(|i| {
                let t = f64::from(i) / 6.0;
                a * mix(from, to, t)
                    + b * mix(off[0], off[1], t)
                    + Z * (-0.012 * (1.0 - t) * (1.0 - t))
            })
            .collect();
        let ups = vec![Z; p.len()];
        sweep(&p, Some(&ups), &bar_section(w, h, h * 0.40), m).shaded(50.0)
    };
    match kind {
        "three" => {
            for deg in [30.0, 150.0, 270.0] {
                let end = r - 0.004;
                for s in [-1.0, 1.0] {
                    g.add(bar(
                        deg,
                        0.026,
                        end,
                        [s * 0.0150, s * 0.0095],
                        0.0075,
                        0.0034,
                        Mat::Satin,
                    ));
                }
                let (a, b) = way(deg);
                for t in [0.22, 0.44, 0.66, 0.88] {
                    let (q, w) = (mix(0.026, end, t), mix(0.0150, 0.0095, t));
                    let z = -0.012 * (1.0 - t) * (1.0 - t);
                    let p = [a * q - b * w + Z * z, a * q + b * w + Z * z];
                    let tie =
                        sweep(&p, Some(&[Z; 2]), &bar_section(0.0100, 0.0034, 0.0013), Mat::Satin);
                    g.add(tie.shaded(50.0));
                }
            }
            for i in 0..6 {
                let (a, _) = way(f64::from(i) * 60.0);
                let p = [(-0.012, 0.0048), (-0.0085, 0.0046), (-0.0075, 0.0034), (-0.0075, 0.0004)];
                g.add(
                    lathe(&p, 6, Mat::Steel).moved(|q| a * 0.0330 + v(q.y, q.z, q.x)).shaded(30.0),
                );
            }
            let hub = [
                (-0.020, 0.0420),
                (-0.012, 0.0420),
                (-0.0105, 0.0405),
                (-0.0105, 0.0265),
                (-0.004, 0.0255),
                (-0.001, 0.0235),
                (-0.0005, 0.0215),
                (-0.0020, 0.0200),
                (-0.0012, 0.0100),
                (-0.0010, 0.0004),
            ];
            g.add(turned_part(&hub, Mat::Satin, Some((7, Mat::Gloss))));
            badge(&mut g, &c.letter, 0.0215, -0.0002, Mat::Satin);
        }
        "pad" => {
            for deg in [14.0, 166.0, 218.0, 322.0] {
                g.add(bar(deg, 0.050, r - 0.006, [0.0, 0.0], 0.026, 0.010, Mat::Trim));
            }
            g.add(boxed(
                v(0.0, -0.004, -0.002),
                [0.180, 0.112, 0.034],
                0.015,
                FLAT,
                [0.92, 1.0],
                m,
            ));
            badge(&mut g, &c.letter, 0.030, 0.0155, Mat::Satin);
        }
        _ => {
            for deg in [-8.0, 188.0] {
                g.add(bar(deg, 0.030, r - 0.005, [0.0, 0.0], 0.030, 0.0085, m));
                g.add(bar(deg, 0.036, r * 0.80, [0.0, 0.0], 0.012, 0.0125, Mat::Chrome));
            }
            // The horn's ring hangs between them.
            let p: Vec<V> = (0..=32)
                .map(|i| {
                    let (s, c) = mix(186.0f64, 354.0, f64::from(i) / 32.0).to_radians().sin_cos();
                    v(r * 0.64 * c, r * 0.64 * s, 0.006)
                })
                .collect();
            g.add(tube(&p, 0.0040, 10, Mat::Chrome).shaded(60.0));
            let hub = [
                (-0.030, 0.0400),
                (-0.012, 0.0440),
                (0.000, 0.0430),
                (0.0060, 0.0385),
                (0.0066, 0.0340),
                (0.0050, 0.0325),
                (0.0085, 0.0220),
                (0.0100, 0.0110),
                (0.0104, 0.0004),
            ];
            g.add(turned_part(&hub, m, Some((3, Mat::Chrome))));
            badge(&mut g, &c.letter, 0.026, 0.0114, Mat::Dark);
        }
    }
    // The column, with a thin lever at one side; the gears at the other where
    // three sit in front.
    let col = [(-0.020, 0.030), (-0.034, 0.026), (-0.060, 0.0225), (-0.300, 0.0225)];
    let tubes = lathe(&col, 24, m2).moved(|p| v(p.y, p.z - 0.004, p.x));
    g.add(outward(tubes).shaded(50.0));
    let three = c.rows.first().is_some_and(|r| r.1 > 2);
    let side = if driver(c) > 0.0 { 1.0 } else { -1.0 };
    let mut stalk = |s: f64, long: f64, thick: f64, m: Mat| {
        let p = [
            v(s * 0.018, 0.0, -0.075),
            v(s * long * 0.55, 0.012, -0.060),
            v(s * long, 0.030, -0.036),
        ];
        let line = spline(&p, &[], false, 5);
        g.add(tube(&line, thick, 10, Mat::Chrome).shaded(60.0));
        let end = line[line.len() - 1];
        g.add(blob([thick * 5.2, thick * 3.6, thick * 3.6], 2.2, 6, m).at(end).shaded(60.0));
    };
    stalk(-side, 0.150, 0.0032, m);
    if three {
        stalk(side, 0.215, 0.0052, m);
    }
    // Turned to face the driver, then leant back.
    let mut g = g.moved(|p| v(-p.x, p.y, -p.z));
    for n in &mut g.n {
        *n = v(-n.x, n.y, -n.z);
    }
    g.turned([tilt, 0.0, 0.0]).at(at)
}

/// A turned piece that looks at the driver; from ring `inner.0` on it is
/// made of something else.
fn turned_part(p: &[(f64, f64)], m: Mat, inner: Option<(usize, Mat)>) -> Geo {
    let n = 36;
    let mut g = lathe(p, n, m).moved(|q| v(q.y, q.z, q.x));
    if let Some((from, other)) = inner {
        let rows = p.len() - 1;
        let each = g.m.len() / rows;
        for (q, x) in g.m.iter_mut().enumerate() {
            if q / each >= from {
                *x = other;
            }
        }
    }
    g.shaded(40.0)
}

/// The vehicle's letter, `h` high.
fn badge(g: &mut Geo, letter: &str, h: f64, z: f64, m: Mat) {
    let (ribbons, long) = font::ribbons(letter, 0.17, 0.0);
    for l in ribbons.iter().filter(|l| l.len() > 1) {
        let s = grid(l.len() - 1, 1, m, |i, j| {
            let q = l[i][j];
            v((q[0] - long / 2.0) * h, (q[1] - 0.5) * h, z)
        });
        g.add(s.facing(Z).shaded(40.0));
    }
}

/// The hump over the shaft with the long lever in its boot, and the brake
/// between the seats.
pub(crate) fn tunnel(c: &Cabin, m: Mat) -> Geo {
    let dz = c.dash[0];
    let first = c.rows.first().map_or(-0.1, |r| r.0);
    let half = (c.seat_x - 0.262).clamp(0.055, 0.105);
    let (a, b) = (dz + 0.10, first - 0.34);
    let high = |z: f64| c.floor + mix(0.105, 0.165, smooth(first + 0.2, dz + 0.08, z));
    let side = [(1.0, 0.0), (0.97, 0.45), (0.88, 0.80), (0.66, 0.97), (0.34, 1.0)];
    let mut across: Vec<(f64, f64)> = side.to_vec();
    across.extend(side.iter().rev().map(|p| (-p.0, p.1)));
    let hump = grid(across.len() - 1, 20, Mat::Carpet, |i, j| {
        let z = mix(a, b, j as f64 / 20.0);
        let (x, t) = across[i];
        v(x * half, mix(c.floor + 0.002, high(z), t), z)
    });
    let mut g = outward(hump).shaded(60.0);
    let end = grid(4, 2, Mat::Carpet, |i, j| {
        let x = mix(-0.92, 0.92, i as f64 / 4.0) * half;
        v(x, mix(c.floor + 0.002, high(b) - 0.004, j as f64 / 2.0), b)
    });
    g.add(end.facing(-Z).shaded(30.0));
    // The boot in a chrome frame.
    let z = first + 0.34;
    let foot = v(0.0, high(z), z);
    let up = |y: f64, back: f64| foot + v(0.0, y, -back);
    g.add(boxed(foot + v(0.0, 0.001, 0.0), [0.090, 0.006, 0.116], 0.0026, FLAT, SAME, Mat::Chrome));
    let boot = [
        (0.003, 0.050, 0.038),
        (0.014, 0.042, 0.032),
        (0.022, 0.034, 0.026),
        (0.034, 0.028, 0.021),
        (0.044, 0.018, 0.015),
        (0.056, 0.0120, 0.0115),
        (0.066, 0.0085, 0.0085),
    ];
    let rings: Vec<Vec<V>> = boot
        .iter()
        .enumerate()
        .map(|(i, (y, l, w))| {
            let fold = if i % 2 == 1 { 0.92 } else { 1.0 };
            (0..24)
                .map(|k| {
                    let (s, c) = (f64::from(k) / 24.0 * TAU).sin_cos();
                    let p = |x: f64| x.signum() * x.abs().powf(0.8);
                    up(*y, y * 0.18) + v(w * fold * p(c), 0.0, l * fold * p(s))
                })
                .collect()
        })
        .collect();
    g.add(outward(loft(&rings, [false, true], m)).shaded(50.0));
    let lever = spline(&[up(0.05, 0.009), up(0.14, 0.026), up(0.235, 0.066)], &[], false, 6);
    g.add(tube(&lever, 0.0056, 12, Mat::Chrome).shaded(60.0));
    let top = up(0.250, 0.070);
    g.add(blob([0.044, 0.046, 0.044], 2.0, 8, Mat::Gloss).at(top).shaded(60.0));
    g.add(
        lathe(&[(0.0, 0.0105), (0.006, 0.0100), (0.008, 0.0060)], 16, Mat::Chrome)
            .moved(|p| up(0.224, 0.060) + v(p.y, p.x, -p.z))
            .shaded(50.0),
    );
    // The hand brake.
    let z = first + 0.02;
    let foot = v(half * 0.30, high(z), z);
    let p = [foot, foot + v(0.0, 0.038, 0.07), foot + v(0.0, 0.100, 0.250)];
    let line = spline(&p, &[], false, 5);
    g.add(tube(&line, 0.0090, 12, Mat::Chrome).shaded(60.0));
    let t = (p[2] - p[1]).unit();
    let grip = [p[1].lerp(p[2], 0.45), p[1].lerp(p[2], 0.98)];
    g.add(tube(&grip, 0.0135, 16, Mat::Rubber).shaded(60.0));
    g.add(tube(&[grip[1], grip[1] + t * 0.016], 0.0062, 10, Mat::Chrome).shaded(60.0));
    g.add(boxed(foot + v(0.0, 0.004, 0.012), [0.034, 0.020, 0.090], 0.006, FLAT, SAME, Mat::Dark));
    g
}

/// The crank for a door's window, on a flat place of its lining.
pub(crate) fn crank(f: &Face) -> Geo {
    let put = |p: V| f.lathe(V::default(), p);
    let base = [
        (-0.002, 0.0250),
        (0.004, 0.0245),
        (0.0065, 0.0220),
        (0.0075, 0.0130),
        (0.0160, 0.0115),
        (0.0195, 0.0090),
        (0.0205, 0.0004),
    ];
    let mut g = lathe(&base, 28, Mat::Chrome).moved(put).shaded(45.0);
    let arm = [
        f.put(v(0.0, 0.0, 0.0150)),
        f.put(v(0.020, 0.030, 0.0180)),
        f.put(v(0.044, 0.066, 0.0220)),
    ];
    let line = spline(&arm, &[], false, 4);
    let ups = vec![f.out(); line.len()];
    g.add(sweep(&line, Some(&ups), &bar_section(0.0125, 0.0058, 0.0024), Mat::Chrome).shaded(50.0));
    let knob = [
        (0.0200, 0.0062),
        (0.0245, 0.0068),
        (0.0265, 0.0100),
        (0.0400, 0.0112),
        (0.0460, 0.0096),
        (0.0480, 0.0004),
    ];
    let at = v(0.044, 0.066, 0.0);
    g.add(lathe(&knob, 20, Mat::Gloss).moved(|p| f.lathe(at, p)).shaded(50.0));
    g
}
