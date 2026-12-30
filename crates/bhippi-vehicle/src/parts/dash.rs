//! The dashboard with its displays, vents and trims, the steering wheel,
//! and the console between the seats.

use std::f64::consts::TAU;

use crate::font;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::classic;
use crate::parts::soft::*;
use crate::parts::trim::{boxed, outward};
use crate::screens;
use crate::spec::Cabin;

const FLAT: [f64; 3] = [0.0; 3];
const SAME: [f64; 2] = [1.0, 1.0];

/// The dashboard's side view from under the windscreen to the driver's
/// knees: depth and height from its edge, then how much a hood over the
/// instruments lifts it and pulls it back.
const SIDE: [[f64; 4]; 27] = [
    [0.420, -0.085, 0.00, 0.0],
    [0.320, -0.035, 0.00, 0.0],
    [0.220, -0.010, 0.10, 0.0],
    [0.130, 0.002, 0.50, 0.0],
    [0.070, 0.006, 0.90, 0.1],
    [0.035, 0.005, 1.00, 0.4],
    [0.012, -0.001, 1.00, 0.8],
    [0.002, -0.012, 1.00, 1.0],
    [0.000, -0.024, 1.00, 1.0],
    [0.006, -0.034, 0.96, 1.0],
    [0.022, -0.040, 0.85, 0.6],
    [0.050, -0.042, 0.60, 0.0],
    [0.052, -0.066, 0.00, 0.0],
    [0.014, -0.069, 0.00, 0.0],
    [0.009, -0.0725, 0.00, 0.0],
    [0.010, -0.076, 0.00, 0.0],
    [0.004, -0.100, 0.00, 0.0],
    [0.000, -0.126, 0.00, 0.0],
    [0.003, -0.130, 0.00, 0.0],
    [0.002, -0.1340, 0.00, 0.0],
    [-0.008, -0.150, 0.00, 0.0],
    [-0.012, -0.175, 0.00, 0.0],
    [-0.004, -0.215, 0.00, 0.0],
    [0.022, -0.255, 0.00, 0.0],
    [0.070, -0.300, 0.00, 0.0],
    [0.140, -0.335, 0.00, 0.0],
    [0.230, -0.350, 0.00, 0.0],
];

pub(crate) fn driver(c: &Cabin) -> f64 {
    if c.right_hand { -c.seat_x } else { c.seat_x }
}

/// What a style's trims are made of.
pub(crate) fn decor(c: &Cabin) -> Mat {
    if let Some(m) = c.decor.as_deref().and_then(Mat::of) {
        return m;
    }
    match c.style.as_str() {
        "lux" | "classic" => Mat::Wood,
        "work" => Mat::Trim,
        _ => Mat::Carbon,
    }
}

pub(crate) fn dash(c: &Cabin, m: Mat, m2: Mat) -> Geo {
    if c.style == "classic" {
        return classic::dash(c, m, m2);
    }
    let [dz, dy, dw] = c.dash;
    let at_driver = driver(c);
    let (race, work, lux) = (c.style == "race", c.style == "work", c.style == "lux");
    let half = (dw + 0.05).min(c.belt[0] - 0.045).max(dw);
    let hood = if lux {
        0.020
    } else if work {
        0.034
    } else {
        0.050
    };
    // A place on it: across, and along its side view.
    let on = |x: f64, k: f64| -> V {
        let i = (k.max(0.0).floor() as usize).min(SIDE.len() - 2);
        let f = k - i as f64;
        let q = [0, 1, 2, 3].map(|j| mix(SIDE[i][j], SIDE[i + 1][j], f));
        let h = 1.0 - smooth(0.165, 0.240, (x - at_driver).abs());
        let t = (x / half).abs();
        v(x, dy + q[1] + q[2] * h * hood, dz + q[0] - 0.055 * t.powi(3) - q[3] * h * 0.030)
    };
    let mut g = Geo::default();
    let n = 60;
    let mut face = grid(n, SIDE.len() - 1, Mat::Trim, |i, j| {
        on(half * (2.0 * i as f64 / n as f64 - 1.0), j as f64)
    });
    let trims = decor(c);
    let (upper, lower) = if work || race { (Mat::Trim, Mat::Trim) } else { (m, m2) };
    for (q, k) in face.m.iter_mut().enumerate() {
        *k = match q / n {
            0..=9 => upper,
            10..=12 => Mat::Dark,
            13 => Mat::Satin,
            14 => Mat::Dark,
            15 | 16 => trims,
            17 => Mat::Dark,
            18 if race || work => Mat::Dark,
            18 => Mat::Glow,
            19..=22 => lower,
            _ => Mat::Trim,
        };
    }
    g.add(face.shaded(34.0));
    // Seams run along the pad and the lower panel.
    let run = |k: f64, x0: f64, x1: f64, steps: usize| -> (Vec<V>, Vec<V>) {
        (0..=steps)
            .map(|i| {
                let x = mix(x0, x1, i as f64 / steps as f64);
                let du = on(x + 0.004, k) - on(x - 0.004, k);
                let dw = on(x, k + 0.12) - on(x, k - 0.12);
                (on(x, k), du.cross(dw).unit())
            })
            .unzip()
    };
    if !race && !work {
        for k in [4.35, 4.75, 20.35] {
            let (p, up) = run(k, -half * 0.985, half * 0.985, 56);
            g.add(seam(&p, &up, 0.0038));
        }
    }
    // Air: blades all along the slot, or round vents like turbines.
    if lux || work {
        for (dy, dz) in [(-0.0110, 0.010), (-0.0205, 0.012)] {
            let p: Vec<V> = (0..=40)
                .map(|i| {
                    let x = mix(-half * 0.97, half * 0.97, i as f64 / 40.0);
                    let q = on(x, 12.0);
                    v(x, q.y + 0.032 + dy, q.z - 0.036 + dz)
                })
                .collect();
            let ups = vec![Y; p.len()];
            g.add(
                sweep(
                    &p,
                    Some(&ups),
                    &bar_section(0.014, 0.0018, 0.0007),
                    if work { Mat::Trim } else { Mat::Satin },
                )
                .shaded(50.0),
            );
        }
        for x in [-0.84, -0.17, 0.17, 0.84] {
            for i in 0..9 {
                let x = x * half + (f64::from(i) - 4.0) * 0.0165;
                let q = on(x, 12.0);
                let vane = grid(1, 1, Mat::Trim, |i, j| {
                    v(
                        x + 0.004 * i as f64,
                        q.y + 0.003 + 0.022 * j as f64,
                        q.z - 0.012 - 0.016 * i as f64,
                    )
                });
                let mut both = vane.clone();
                both.add(vane.flipped());
                g.add(both.shaded(20.0));
            }
            g.add(boxed(
                on(x * half, 12.0) + v(0.0, 0.0125, -0.040),
                [0.012, 0.007, 0.010],
                0.0025,
                FLAT,
                SAME,
                Mat::Satin,
            ));
        }
    } else if !race {
        for x in [-half * 0.86, -0.066, 0.066, half * 0.86] {
            let at = on(x, 13.0) + v(0.0, 0.010, -0.012);
            g.add(turbine(&Face::new(at, 4.0, -x.signum() * x.abs() * 14.0), 0.041));
        }
    }
    // The displays.
    let x = at_driver;
    if race {
        // No screens on the dash: a panel of switches in the middle.
        let f = Face::new(v(0.0, dy - 0.085, dz - 0.030), 14.0, if x > 0.0 { 10.0 } else { -10.0 });
        g.add(f.on(rbox([0.30, 0.150, 0.012], 0.005, Mat::Carbon)).shaded(50.0));
        for k in 0..10 {
            let (a, b) = ((k % 5) as f64 * 0.052 - 0.104, if k < 5 { 0.036 } else { -0.012 });
            let cap =
                [Mat::Ruby, Mat::Satin, Mat::Satin, Mat::Letter, Mat::Satin][(k % 5) as usize];
            if k < 5 {
                g.add(knob(&f, v(a, b, 0.006), 0.0095, 0.010, cap));
            } else {
                g.add(
                    f.on(rbox([0.020, 0.028, 0.005], 0.002, Mat::Dark).at(v(a, b, 0.008)))
                        .shaded(50.0),
                );
                let lever = [f.put(v(a, b, 0.008)), f.put(v(a, b + 0.011, 0.028))];
                g.add(tube(&lever, 0.0030, 8, Mat::Satin).shaded(60.0));
            }
        }
        for k in 0..3 {
            g.add(knob(
                &f,
                v(f64::from(k) * 0.080 - 0.080, -0.052, 0.006),
                0.016,
                0.014,
                Mat::RimDark,
            ));
        }
        let f = Face::new(v(x, dy + 0.012, dz - 0.012), 14.0, 0.0);
        g.add(display(&f, [0.215, 0.118], screens::RACE, 0.007));
    } else if work {
        let f = Face::new(v(x, dy - 0.002, dz - 0.010), 24.0, 0.0);
        g.add(f.on(rbox([0.420, 0.128, 0.014], 0.006, Mat::Gloss)).shaded(50.0));
        let [px, py, pw, _] = screens::DIALS;
        for (k, (a, r)) in
            [(-0.150, 0.043), (-0.052, 0.050), (0.060, 0.050), (0.156, 0.043)].iter().enumerate()
        {
            let q = [2, 0, 1, 3][k];
            let cell = [
                px + f64::from(q % 2) * pw / 2.0,
                py + f64::from(q / 2) * pw / 2.0,
                pw / 2.0,
                pw / 2.0,
            ];
            let at = Face { at: f.put(v(*a, 0.0, 0.0)), ..f };
            g.add(picture(&at, [r * 2.04, r * 2.04], cell, 0.0074));
            let rim =
                [(0.0070, r * 1.09), (0.0108, r * 1.07), (0.0115, r * 1.02), (0.0076, r * 0.985)];
            g.add(lathe(&rim, 40, Mat::Satin).moved(|p| f.lathe(v(*a, 0.0, 0.0), p)).shaded(50.0));
        }
        let f = Face::new(v(0.0, dy - 0.020, dz - 0.030), 14.0, if x > 0.0 { 14.0 } else { -14.0 });
        g.add(display(&f, [0.225, 0.126], screens::MAP, 0.010));
        let f = Face::new(v(0.0, dy - 0.142, dz - 0.026), 10.0, if x > 0.0 { 14.0 } else { -14.0 });
        g.add(display(&f, [0.205, 0.077], screens::RADIO, 0.008));
        for s in [-1.0, 1.0] {
            g.add(knob(&f, v(s * 0.126, 0.0, 0.0), 0.017, 0.020, Mat::Trim));
        }
    } else if lux {
        // One sheet of glass from the instruments to the middle.
        let s = x.signum();
        let (a, b) = (x + s * 0.170, -s * 0.180);
        let wide = (a - b).abs();
        let f = Face::new(v((a + b) / 2.0, dy + 0.030, dz - 0.024), 10.0, 0.0);
        g.add(f.on(rbox([wide, 0.138, 0.010], 0.0048, Mat::Gloss)).shaded(50.0));
        g.add(
            f.on(rbox([wide + 0.004, 0.142, 0.006], 0.0028, Mat::Satin).at(v(0.0, 0.0, -0.0055)))
                .shaded(50.0),
        );
        let there = |x: f64| Face { at: f.put(v((a + b) / 2.0 - x, 0.0, 0.0)), ..f };
        g.add(picture(&there(x), [0.300, 0.1125], screens::CLUSTER, 0.0053));
        g.add(picture(&there(-s * 0.035), [0.2150, 0.1210], screens::MAP, 0.0053));
        for q in [x - 0.09, x + 0.09, 0.0] {
            g.add(boxed(
                v(q, dy - 0.030, dz + 0.010),
                [0.040, 0.060, 0.020],
                0.006,
                FLAT,
                SAME,
                Mat::Gloss,
            ));
        }
    } else {
        let f = Face::new(v(x, dy - 0.004, dz + 0.004), 12.0, 0.0);
        g.add(display(&f, [0.284, 0.1065], screens::CLUSTER, 0.007));
        let f = Face::new(v(0.0, dy + 0.066, dz - 0.004), 8.0, if x > 0.0 { 7.0 } else { -7.0 });
        g.add(display(&f, [0.250, 0.1406], screens::MAP, 0.006));
        g.add(boxed(
            v(0.0, dy - 0.006, dz + 0.012),
            [0.070, 0.050, 0.022],
            0.008,
            FLAT,
            SAME,
            Mat::Gloss,
        ));
    }
    if !race && !work {
        // The climate strip below, with a knurled knob at each end.
        let f = Face::new(v(0.0, dy - 0.158, dz - 0.022), 14.0, 0.0);
        g.add(display(&f, [0.236, 0.0354], screens::CLIMATE, 0.005));
        for s in [-1.0, 1.0] {
            g.add(knob(&f, v(s * 0.150, 0.0, -0.002), 0.0185, 0.021, Mat::Satin));
        }
        // The glove box: a thin line round its lid, and its catch.
        let s = -x.signum();
        let (a, b) = (s * 0.180, s * half * 0.93);
        let line = |p: &[V]| {
            let ups = vec![v(0.0, 0.2, -1.0).unit(); p.len()];
            sweep(p, Some(&ups), &bar_section(0.0022, 0.0009, 0.0003), Mat::Dark).shaded(50.0)
        };
        let (p, _) = run(20.0, a, b, 20);
        g.add(line(&p));
        for x in [a, b] {
            let p: Vec<V> = (0..=10).map(|i| on(x, mix(20.0, 23.6, f64::from(i) / 10.0))).collect();
            g.add(line(&p));
        }
        let q = on((a + b) / 2.0, 20.6);
        g.add(boxed(q + v(0.0, 0.0, -0.001), [0.055, 0.010, 0.007], 0.003, FLAT, SAME, Mat::Satin));
    }
    // From the dash to the windscreen's foot.
    let front = c.ends[0].max(dz + 0.44);
    let cowl = grid(16, 3, Mat::Dark, |i, j| {
        let x = half * (2.0 * i as f64 / 16.0 - 1.0);
        let q = on(x, 0.0);
        let t = j as f64 / 3.0;
        v(x, mix(q.y, c.belt[1] - 0.02, t), mix(q.z, front, t))
    });
    g.add(cowl.facing(Y).shaded(50.0));
    // The wheel with its column and stalks.
    let down = if work { 0.055 } else { 0.050 };
    let at = v(x, dy - down, dz - if work { 0.190 } else { 0.175 });
    let (tilt, r) = if work { (38.0, 0.215) } else { (22.0, 0.180) };
    if !c.alone {
        g.add(wheel(at, tilt, r, c.style.as_str(), [m, m2], &c.letter));
    }
    g
}

/// The steering wheel. In its own ways X is to the driver's right, Y up, Z
/// to the driver.
pub(crate) fn wheel(at: V, tilt: f64, r: f64, style: &str, m: [Mat; 2], letter: &str) -> Geo {
    let [m, m2] = m;
    let mut g = Geo::default();
    let race = style == "race";
    let put = |g: Geo| g;
    if race {
        // A plate of carbon with a grip at each side.
        let n = 40;
        let ring = |k: f64, z: f64| -> Vec<V> {
            (0..n)
                .map(|i| {
                    let a = i as f64 / n as f64 * TAU;
                    let (s, c) = a.sin_cos();
                    let p = |x: f64, e: f64| x.signum() * x.abs().powf(e);
                    v(r * 0.80 * k * p(c, 0.55), r * 0.50 * k * p(s, 0.55), z)
                })
                .collect()
        };
        let rings = [ring(0.96, -0.012), ring(1.0, -0.008), ring(1.0, 0.004), ring(0.97, 0.009)];
        g.add(outward(loft(&rings, [true, true], Mat::Carbon)).shaded(40.0));
        for s in [-1.0, 1.0] {
            let p = [
                v(s * r * 0.70, r * 0.62, -0.004),
                v(s * r * 0.88, r * 0.52, 0.002),
                v(s * r * 0.98, r * 0.10, 0.004),
                v(s * r * 0.96, -r * 0.34, 0.002),
                v(s * r * 0.80, -r * 0.60, -0.002),
            ];
            g.add(tube(&spline(&p, &[], false, 6), 0.0185, 14, Mat::Fabric).shaded(60.0));
            for k in 0..2 {
                let y = r * (0.20 - 0.30 * f64::from(k));
                g.add(boxed(
                    v(s * r * 0.80, y, -0.030),
                    [0.070, 0.030, 0.004],
                    0.0018,
                    [0.0, s * 14.0, 0.0],
                    SAME,
                    Mat::Carbon,
                ));
            }
        }
        let f = Face { at: v(0.0, r * 0.16, 0.0085), right: X, up: Y };
        g.add(display(&f, [0.128, 0.080], screens::RACE, 0.005));
        let caps = [Mat::Ruby, Mat::Caliper, Mat::Satin, Mat::Letter];
        for i in 0..8 {
            let s = if i % 2 == 0 { -1.0 } else { 1.0 };
            let row = f64::from(i / 2);
            let at = v(s * r * mix(0.60, 0.50, row / 3.0), r * (0.36 - 0.22 * row), 0.009);
            g.add(
                lathe(&[(0.0, 0.0098), (0.003, 0.0098), (0.0038, 0.0080)], 16, Mat::Satin)
                    .moved(|p| f_plain(at, p))
                    .shaded(40.0),
            );
            g.add(
                lathe(
                    &[(0.002, 0.0078), (0.0075, 0.0074), (0.0086, 0.0060), (0.0088, 0.0005)],
                    16,
                    caps[(i % 4) as usize],
                )
                .moved(|p| f_plain(at, p))
                .shaded(40.0),
            );
        }
        let f = Face { at: V::default(), right: X, up: Y };
        for x in [-0.36, 0.0, 0.36] {
            g.add(knob(&f, v(r * x, -r * 0.34, 0.009), 0.0125, 0.012, Mat::RimDark));
        }
    } else {
        rim(&mut g, r, m, m2);
        spokes(&mut g, r, style, m, letter);
    }
    // Behind it the column's cover, its stalks, and the way into the dash.
    let shroud = [
        (v(0.0, -0.004, -0.030), 0.056, 0.046),
        (v(0.0, -0.006, -0.050), 0.066, 0.056),
        (v(0.0, -0.008, -0.110), 0.070, 0.060),
        (v(0.0, -0.010, -0.230), 0.066, 0.058),
    ];
    let rings: Vec<Vec<V>> = shroud
        .iter()
        .map(|(o, w, h)| {
            (0..20)
                .map(|i| {
                    let (s, c) = (f64::from(i) / 20.0 * TAU).sin_cos();
                    let p = |x: f64| x.signum() * x.abs().powf(0.7);
                    *o + v(w * p(c), h * p(s), 0.0)
                })
                .collect()
        })
        .collect();
    g.add(outward(loft(&rings, [true, true], Mat::Trim)).shaded(45.0));
    if !race {
        for s in [-1.0, 1.0] {
            let p = [
                v(s * 0.050, 0.004, -0.062),
                v(s * 0.100, 0.010, -0.058),
                v(s * 0.150, 0.022, -0.046),
                v(s * 0.196, 0.036, -0.034),
            ];
            let line = spline(&p, &[], false, 4);
            g.add(sweep(&line, None, &bar_section(0.010, 0.014, 0.0045), Mat::Trim).shaded(50.0));
            g.add(boxed(
                v(s * 0.192, 0.041, -0.035),
                [0.034, 0.017, 0.013],
                0.0055,
                [0.0, 0.0, s * 16.0],
                SAME,
                Mat::Satin,
            ));
        }
    }
    let g = put(g);
    // Turned to face the driver, then leant back.
    let mut g = g.moved(|p| v(-p.x, p.y, -p.z));
    for n in &mut g.n {
        *n = v(-n.x, n.y, -n.z);
    }
    g.turned([tilt, 0.0, 0.0]).at(at)
}

/// From a lathe's axes: X out to the driver.
fn f_plain(at: V, p: V) -> V {
    at + v(p.y, p.z, p.x)
}

/// A rim that is flat at its foot and thicker where the thumbs lie.
fn rim(g: &mut Geo, r: f64, m: Mat, m2: Mat) {
    let n = 84;
    let place = |a: f64| -> V {
        let (s, c) = a.sin_cos();
        let y = r * s;
        let foot = -r * 0.875;
        let y = if y < foot { foot + (y - foot) * 0.22 } else { y };
        v(r * c, y, 0.0)
    };
    let angle = |i: usize| (i % n) as f64 / n as f64 * TAU;
    let way = |i: usize| -> V {
        let a = angle(i);
        (place(a + 0.02) - place(a - 0.02)).unit()
    };
    let mut hoop = grid(n, 14, m, |i, j| {
        let a = angle(i);
        let deg = a.to_degrees();
        let b = (j % 14) as f64 / 14.0 * TAU;
        let out = way(i).cross(Z).unit();
        let bump = |c: f64| (-((deg - c) / 11.0).powi(2)).exp();
        let k = 1.0 + 0.13 * (bump(33.0) + bump(147.0));
        // Flatter on the side of the fingers.
        let (s, c) = b.sin_cos();
        place(a) + out * (0.0152 * k * c) + Z * (0.0178 * k * s)
    });
    for (q, x) in hoop.m.iter_mut().enumerate() {
        let deg = (q % n) as f64 / n as f64 * 360.0;
        let near = |c: f64, w: f64| (deg - c).abs() < w;
        *x = if near(90.0, 3.0) {
            m2
        } else if near(26.0, 1.6) || near(154.0, 1.6) || near(334.0, 1.6) || near(206.0, 1.6) {
            Mat::Satin
        } else {
            m
        };
    }
    g.add(outward(hoop).shaded(60.0));
    // Stitches along its inner side.
    let mut at = Vec::new();
    let mut up = Vec::new();
    for i in 0..=n {
        let out = way(i).cross(Z).unit();
        at.push(place(angle(i)) - out * 0.0153);
        up.push(out * -1.0);
    }
    g.add(seam(&at, &up, 0.0046));
}

fn spokes(g: &mut Geo, r: f64, style: &str, m: Mat, letter: &str) {
    let sport = style == "sport";
    // The cushion in the middle, a seam line round it, the badge.
    let n = 36;
    let ring = |k: f64, z: f64| -> Vec<V> {
        (0..n)
            .map(|i| {
                let (s, c) = (i as f64 / n as f64 * TAU).sin_cos();
                let p = |x: f64, e: f64| x.signum() * x.abs().powf(e);
                v(
                    0.072 * k * p(c, 0.80),
                    0.060 * k * p(s, 0.80) - 0.004
                        + if s < 0.0 { -0.010 * k * s.abs() } else { 0.0 },
                    z,
                )
            })
            .collect()
    };
    let rings = [
        ring(0.94, -0.030),
        ring(1.02, -0.020),
        ring(1.0, 0.004),
        ring(0.93, 0.0135),
        ring(0.78, 0.0185),
        ring(0.50, 0.0215),
    ];
    g.add(outward(loft(&rings, [true, true], m)).shaded(50.0));
    let badge = [
        (0.0205, 0.0215),
        (0.0240, 0.0210),
        (0.0252, 0.0190),
        (0.0244, 0.0175),
        (0.0236, 0.0170),
        (0.0236, 0.0005),
    ];
    let mut b = lathe(&badge, 32, Mat::Chrome).moved(|p| f_plain(V::default(), p));
    let k = b.m.len();
    for x in b.m.iter_mut().skip(k - 32) {
        *x = Mat::Gloss;
    }
    g.add(b.facing(Z).shaded(40.0));
    // The vehicle's own letter in it.
    let (ribbons, long) = font::ribbons(letter, 0.17, 0.0);
    let h = 0.0235;
    for l in ribbons.iter().filter(|l| l.len() > 1) {
        let s = grid(l.len() - 1, 1, Mat::Satin, |i, j| {
            let q = l[i][j];
            v((q[0] - long / 2.0) * h, (q[1] - 0.5) * h, 0.0240)
        });
        g.add(s.facing(Z).shaded(40.0));
    }
    for s in [-1.0, 1.0] {
        // A metal frame from the middle to the rim, with keys on it.
        let blade = |w0: f64, w1: f64, z: f64, x0: f64, x1: f64, m: Mat| {
            let rows = [(-0.007, 0.92), (0.0, 1.0), (0.0035, 0.95)];
            let rings: Vec<Vec<V>> = (0..=8)
                .map(|i| {
                    let t = i as f64 / 8.0;
                    let (x, w) = (mix(x0, x1, t), mix(w0, w1, smooth(0.0, 1.0, t)) / 2.0);
                    let y = 0.004 + 0.008 * t;
                    let mut p: Vec<V> =
                        rows.iter().map(|(d, k)| v(s * x, y + w * k, z + d)).collect();
                    p.extend(rows.iter().rev().map(|(d, k)| v(s * x, y - w * k, z + d)));
                    p
                })
                .collect();
            outward(loft(&rings, [true, true], m)).shaded(40.0)
        };
        g.add(blade(0.066, 0.036, 0.001, 0.055, r - 0.010, Mat::Satin));
        g.add(blade(0.052, 0.027, 0.0042, 0.066, r - 0.034, Mat::Gloss));
        for i in 0..4 {
            let (a, b) = ((i % 2) as f64, (i / 2) as f64);
            let at = v(s * (0.085 + a * 0.026), 0.0165 - b * 0.0185 + a * 0.002, 0.0085);
            g.add(rbox([0.0215, 0.0135, 0.0040], 0.0018, Mat::Plastic).at(at).shaded(50.0));
            g.add(
                rbox([0.0070, 0.0016, 0.0010], 0.0004, Mat::Letter)
                    .at(at + v(0.0, 0.0, 0.0022))
                    .shaded(40.0),
            );
        }
        let roll = [v(s * 0.128, 0.0005, 0.0080), v(s * 0.128, 0.0200, 0.0080)];
        g.add(tube(&roll, 0.0052, 12, Mat::Satin).shaded(50.0));
        // Shift paddles behind.
        if style != "work" {
            let w = if sport { 0.092 } else { 0.062 };
            g.add(boxed(
                v(s * 0.118, 0.030, -0.027),
                [0.044, w, 0.0042],
                0.0018,
                [0.0, s * 12.0, s * -12.0],
                [0.72, 1.0],
                if sport { Mat::Carbon } else { Mat::Satin },
            ));
        }
        // Two bars down to the flat foot.
        let line = [
            v(s * 0.018, -0.052, 0.001),
            v(s * 0.022, -0.096, 0.000),
            v(s * 0.030, -r * 0.875 + 0.010, -0.001),
        ];
        let ups = [Z; 3];
        g.add(
            sweep(&line, Some(&ups), &bar_section(0.015, 0.0085, 0.003), Mat::Satin).shaded(50.0),
        );
    }
}

/// The console from the dash to the armrest.
pub(crate) fn console(c: &Cabin, m: Mat, m2: Mat) -> Geo {
    if c.style == "classic" {
        return classic::tunnel(c, m);
    }
    let [dz, dy, _] = c.dash;
    let lux = c.style == "lux";
    let work = c.style == "work";
    let first = c.rows.first().map_or(-0.1, |r| r.0);
    let half = (c.seat_x - 0.278).clamp(0.055, 0.112);
    let high = c.hip + if work { -0.12 } else { 0.050 };
    let mut g = Geo::default();
    // Its top, from the dash down and back.
    let top = |z: f64| -> f64 {
        let stops = [
            (first - 0.36, high + 0.002),
            (first + 0.26, high),
            (mix(first + 0.26, dz, 0.55), high + 0.012),
            (dz - 0.10, mix(high, dy, 0.30)),
            (dz - 0.02, mix(high, dy, 0.55)),
            (dz + 0.05, dy - 0.180),
        ];
        through(&stops, z)
    };
    let (a, b) = (dz + 0.04, first - 0.34);
    // From the left foot over the top to the right one.
    let shape = [
        (1.0, 1.0, 0.0, 0.0),
        (1.0, 0.0, -0.075, 0.0),
        (1.0, 0.0, -0.022, 0.0),
        (0.985, 0.0, -0.006, 0.0),
        (0.945, 0.0, 0.0000, 0.0),
        (0.885, 0.0, 0.0008, 0.0),
        (0.865, 0.0, -0.0022, 0.0),
        (0.40, 0.0, -0.0030, 0.0),
    ];
    let mut across: Vec<(f64, f64, f64)> = shape.iter().map(|s| (s.0, s.1, s.2)).collect();
    across.extend(shape.iter().rev().map(|s| (-s.0, s.1, s.2)));
    let (n, k) = (26, across.len() - 1);
    let place = |j: f64, x: f64, foot: f64, h: f64| {
        let z = mix(a, b, j);
        let y = top(z);
        v(x * half, if foot > 0.5 { c.floor + 0.004 } else { y + h }, z)
    };
    let mut body = grid(k, n, m, |i, j| {
        let (x, foot, h) = across[i];
        place(j as f64 / n as f64, x, foot, h)
    });
    let deck = decor(c);
    for (q, x) in body.m.iter_mut().enumerate() {
        let i = (q % k).min(k - 1 - q % k);
        *x = match i {
            0 => Mat::Trim,
            1..=3 => m,
            4 | 5 => Mat::Satin,
            _ => deck,
        };
    }
    g.add(outward(body).shaded(40.0));
    if !work {
        for s in [-1.0, 1.0] {
            let p: Vec<V> = (0..=n).map(|j| place(j as f64 / n as f64, s, 0.0, -0.034)).collect();
            let ups = vec![v(s, 0.0, 0.0); p.len()];
            g.add(seam(&p, &ups, 0.0038));
        }
    }
    // The back end.
    let end = grid(4, 3, Mat::Trim, |i, j| {
        let x = mix(-half, half, i as f64 / 4.0);
        v(x, mix(c.floor + 0.004, top(b) - 0.004, j as f64 / 3.0), b)
    });
    g.add(end.facing(-Z).shaded(30.0));
    let flat = |z: f64, x: f64| -> Face {
        let t = v(0.0, top(z + 0.01) - top(z - 0.01), 0.02).unit();
        // Its up leads to the front, it looks up.
        Face { at: v(x, top(z) - 0.0030, z), right: v(-1.0, 0.0, 0.0), up: t }
    };
    let front = first + 0.30;
    if work {
        for z in [front - 0.02, front - 0.14] {
            cup(&mut g, &flat(z, 0.0), 0.040);
        }
        let at = flat(front + 0.12, 0.0);
        let path = [at.put(V::default()), at.put(v(0.0, -0.02, 0.10)), at.put(v(0.0, -0.05, 0.24))];
        g.add(tube(&spline(&path, &[], false, 5), 0.0085, 10, Mat::Dark).shaded(60.0));
        g.add(
            blob([0.052, 0.075, 0.056], 2.5, 6, Mat::Trim)
                .at(at.put(v(0.0, -0.055, 0.275)))
                .shaded(60.0),
        );
        return g;
    }
    // The shifter in its frame.
    let f = flat(front + 0.030, half * 0.18);
    g.add(
        f.on(rbox([0.066, 0.100, 0.004], 0.0018, Mat::Satin).at(v(0.0, 0.0, 0.0018))).shaded(50.0),
    );
    if lux {
        // A small lever of glass and metal.
        g.add(
            f.on(blob([0.044, 0.052, 0.050], 2.8, 7, Mat::Crystal).at(v(0.0, 0.0, 0.030)))
                .shaded(20.0),
        );
        g.add(
            f.on(rbox([0.048, 0.056, 0.008], 0.0035, Mat::Satin).at(v(0.0, 0.0, 0.006)))
                .shaded(50.0),
        );
    } else {
        // A leather boot, then the knob.
        let boot = [
            (0.003, 0.044, 0.030),
            (0.016, 0.034, 0.024),
            (0.030, 0.022, 0.017),
            (0.046, 0.0125, 0.012),
            (0.054, 0.0105, 0.0105),
        ];
        let rings: Vec<Vec<V>> = boot
            .iter()
            .map(|(z, y, x)| {
                (0..20)
                    .map(|i| {
                        let (s, c) = (f64::from(i) / 20.0 * TAU).sin_cos();
                        let fold = 1.0 + if i % 5 == 0 { 0.10 } else { 0.0 };
                        f.put(v(x * c * fold, y * s * fold - z * 0.12, *z))
                    })
                    .collect()
            })
            .collect();
        g.add(outward(loft(&rings, [false, true], m)).shaded(60.0));
        g.add(f.on(blob([0.044, 0.050, 0.066], 2.5, 7, m).at(v(0.0, -0.010, 0.086))).shaded(60.0));
        let ring = [(0.050, 0.0150), (0.053, 0.0165), (0.057, 0.0160), (0.060, 0.0140)];
        g.add(lathe(&ring, 24, Mat::Satin).moved(|p| f.lathe(v(0.0, -0.007, 0.0), p)).shaded(50.0));
        g.add(
            f.on(rbox([0.020, 0.024, 0.003], 0.0014, Mat::Gloss).at(v(0.0, -0.010, 0.1185)))
                .shaded(50.0),
        );
    }
    // A tray for a phone where the console begins to climb.
    let foot = mix(first + 0.26, dz, 0.42);
    if dz - foot > 0.12 {
        let t = flat(foot, 0.0);
        let w = half * 1.42;
        let brim: Vec<V> = (0..=28)
            .map(|i| {
                let (s, c) = (f64::from(i % 28) / 28.0 * TAU).sin_cos();
                let p = |x: f64| x.signum() * x.abs().powf(0.36);
                t.put(v(w / 2.0 * p(c), 0.078 * p(s), 0.0015))
            })
            .collect();
        let ups = vec![t.out(); brim.len()];
        g.add(
            sweep(&brim, Some(&ups), &bar_section(0.0046, 0.0038, 0.0016), Mat::Satin).shaded(50.0),
        );
        g.add(
            t.on(rbox([w - 0.004, 0.152, 0.003], 0.0013, Mat::Rubber).at(v(0.0, 0.0, 0.0012)))
                .shaded(50.0),
        );
        for i in 0..5 {
            let y = (f64::from(i) - 2.0) * 0.026;
            g.add(
                t.on(rbox([w * 0.62, 0.0030, 0.0018], 0.0008, Mat::Rubber).at(v(0.0, y, 0.0032)))
                    .shaded(50.0),
            );
        }
    }
    // Keys, the starter, and a dial to turn.
    let z = front - 0.055;
    let d = flat(z, half * 0.18);
    g.add(knob(&d, v(0.0, 0.0, 0.0), 0.0225, 0.017, Mat::Satin));
    let start = flat(front + 0.118, half * 0.12);
    let ring = [(0.0, 0.0175), (0.0055, 0.0175), (0.0068, 0.0162), (0.0058, 0.0148)];
    g.add(lathe(&ring, 28, Mat::Satin).moved(|p| start.lathe(V::default(), p)).shaded(50.0));
    let cap = [(0.0010, 0.0148), (0.0052, 0.0146), (0.0060, 0.0130), (0.0058, 0.0005)];
    g.add(
        lathe(&cap, 28, if lux { Mat::Gloss } else { Mat::Ruby })
            .moved(|p| start.lathe(V::default(), p))
            .shaded(50.0),
    );
    for i in 0..3 {
        let at =
            Face { at: d.put(v(-half * 0.92 + 0.012, (f64::from(i) - 1.0) * 0.026, 0.0)), ..d };
        g.add(
            at.on(rbox([0.026, 0.022, 0.006], 0.0024, Mat::Plastic).at(v(0.0, 0.0, 0.002)))
                .shaded(50.0),
        );
        g.add(
            at.on(rbox([0.008, 0.0016, 0.001], 0.0004, Mat::Letter).at(v(0.0, 0.003, 0.0053)))
                .shaded(50.0),
        );
    }
    // Two cups, then the armrest with its split lid.
    if first - front < -0.20 {
        for i in 0..2 {
            cup(
                &mut g,
                &flat(front - 0.118 - 0.086 * f64::from(i), half * 0.10),
                (half * 0.40).clamp(0.030, 0.038),
            );
        }
    }
    let (r0, r1) = (front - 0.262, b + 0.010);
    if r0 - r1 > 0.10 {
        let (mid, long) = ((r0 + r1) / 2.0, r0 - r1);
        let y = top(mid) + 0.030;
        for s in [-1.0, 1.0] {
            let w = half * 0.975;
            let lid = rbox([w, 0.056, long], 0.017, m).moved(|p| {
                // A soft pad: its top is a little full.
                let k = (1.0 - (p.x / (w / 2.0)).powi(2)).max(0.0)
                    * (1.0 - (p.z / (long / 2.0)).powi(4)).max(0.0);
                v(
                    p.x + s * (w / 2.0 + 0.0008),
                    p.y + if p.y > 0.0 { 0.005 * k } else { 0.0 } + y,
                    p.z + mid,
                )
            });
            g.add(lid.shaded(55.0));
            let p: Vec<V> = (0..=10)
                .map(|i| {
                    v(s * (w - 0.019), y + 0.0262, mid + long * 0.47 * (1.0 - f64::from(i) / 5.0))
                })
                .collect();
            let ups = vec![v(s * 0.35, 1.0, 0.0).unit(); p.len()];
            g.add(seam(&p, &ups, 0.0038));
        }
        g.add(boxed(
            v(0.0, y - 0.006, r0 + 0.002),
            [0.036, 0.014, 0.010],
            0.004,
            FLAT,
            SAME,
            Mat::Satin,
        ));
        let _ = m2;
    }
    g
}

/// A holder for a cup, sunk into the console.
fn cup(g: &mut Geo, f: &Face, r: f64) {
    let ring = [(0.0010, r * 1.10), (0.0040, r * 1.08), (0.0050, r * 1.03), (0.0034, r * 0.985)];
    g.add(lathe(&ring, 32, Mat::Satin).moved(|p| f.lathe(V::default(), p)).shaded(50.0));
    let well = [(0.0036, r * 0.985), (0.0033, r * 0.70), (0.0030, 0.0005)];
    let mut w = lathe(&well, 32, Mat::Dark).moved(|p| f.lathe(V::default(), p));
    let k = w.m.len();
    for x in w.m.iter_mut().take(k / 2) {
        *x = Mat::Rubber;
    }
    g.add(w.facing(f.out()).shaded(50.0));
    for i in 0..3 {
        let a = f64::from(i) / 3.0 * TAU + 0.4;
        let at = v(r * 0.86 * a.cos(), r * 0.86 * a.sin(), 0.004);
        g.add(
            f.on(rbox([0.010, 0.006, 0.004], 0.002, Mat::Rubber)
                .moved(|p| turned(p, [0.0, 0.0, a.to_degrees() + 90.0]) + at))
                .shaded(50.0),
        );
    }
}
