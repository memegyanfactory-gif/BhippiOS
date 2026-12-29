//! The inside: tub, dashboard, screens, console, seats, steering wheel,
//! door linings, roll cage.

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{boxed, mat, outward};
use crate::spec::Cabin;

const FLAT: [f64; 3] = [0.0; 3];
const SAME: [f64; 2] = [1.0, 1.0];

/// A long cushion: rings along a path, bolsters at both sides, the middle
/// of another material.
fn cushion(path: &[(V, V, f64, f64)], thick: f64, m: Mat, middle: Mat) -> Geo {
    // Across and up, for half width 1 and bolster height 1.
    let ring = [
        (0.88, -1.0, 0.0),
        (1.0, -0.45, 0.2),
        (1.02, 0.0, 0.55),
        (0.94, 0.0, 1.0),
        (0.78, 0.0, 0.92),
        (0.62, 0.0, 0.18),
        (0.30, 0.0, 0.0),
    ];
    let n = path.len();
    let rings: Vec<Vec<V>> = (0..n)
        .map(|i| {
            let (p, up, wide, bolster) = path[i];
            let t = (path[(i + 1).min(n - 1)].0 - path[i.saturating_sub(1)].0).unit();
            let side = up.cross(t).unit();
            let up = t.cross(side).unit();
            // The ends are drawn in.
            let end = if i == 0 || i == n - 1 { 0.90 } else { 1.0 };
            let low = if i == 0 || i == n - 1 { thick * 0.25 } else { 0.0 };
            let at = |(x, d, b): (f64, f64, f64), s: f64| {
                p + side * (x * s * wide * end) + up * (d * thick + b * bolster * end - low)
            };
            let mut r: Vec<V> = ring.iter().map(|q| at(*q, 1.0)).collect();
            r.extend(ring.iter().rev().map(|q| at(*q, -1.0)));
            r
        })
        .collect();
    let mut g = loft(&rings, [true, true], m);
    for (i, k) in g.m.iter_mut().enumerate().take((n - 1) * 14) {
        if (5..8).contains(&(i % 14)) {
            *k = middle;
        }
    }
    outward(g)
}

pub(crate) fn seat(at: V, style: &str, m: Mat, m2: Mat) -> Geo {
    let sport = matches!(style, "sport" | "race");
    let race = style == "race";
    let b = if race {
        0.085
    } else if sport {
        0.055
    } else {
        0.026
    };
    let w = if style == "bench" { 0.235 } else { 0.265 };
    let mut g = Geo::default();
    let up = Y;
    let base = [
        (v(0.0, -0.085, 0.475), v(0.0, 0.25, 1.0), w * 0.90, b * 0.4),
        (v(0.0, -0.015, 0.455), v(0.0, 0.8, 0.6), w * 0.94, b * 0.6),
        (v(0.0, 0.012, 0.38), up, w * 0.97, b * 0.8),
        (v(0.0, 0.0, 0.24), up, w, b),
        (v(0.0, -0.02, 0.10), up, w, b),
        (v(0.0, -0.03, -0.02), up, w, b),
        (v(0.0, -0.03, -0.10), up, w * 0.96, b),
    ];
    g.add(cushion(&base, 0.11, m, m2));
    let front = |lean: f64| v(0.0, lean.sin(), lean.cos());
    let mut back = vec![
        (v(0.0, -0.05, -0.085), front(0.30), w * 0.95, b * 0.7),
        (v(0.0, 0.04, -0.10), front(0.28), w * 1.0, b),
        (v(0.0, 0.18, -0.13), front(0.26), w * 1.02, b * 1.25),
        (v(0.0, 0.33, -0.175), front(0.28), w * 1.0, b * 1.25),
        (v(0.0, 0.46, -0.22), front(0.30), w * 0.93, b),
        (v(0.0, 0.555, -0.25), front(0.32), w * 0.80, b * 0.7),
    ];
    if sport {
        back.push((v(0.0, 0.64, -0.275), front(0.30), w * 0.62, b * 0.4));
        back.push((v(0.0, 0.74, -0.295), front(0.26), w * 0.54, b * if race { 1.1 } else { 0.35 }));
        back.push((v(0.0, 0.81, -0.305), front(0.24), w * 0.47, b * if race { 1.0 } else { 0.3 }));
        back.push((v(0.0, 0.845, -0.310), front(0.24), w * 0.40, b * 0.3));
    } else {
        back.push((v(0.0, 0.605, -0.265), front(0.34), w * 0.70, b * 0.4));
    }
    g.add(cushion(&back, 0.10, m, m2));
    let mut g = g.shaded(48.0);
    if !sport {
        g.add(blob([0.27, 0.17, 0.10], 3.0, 6, m).at(v(0.0, 0.735, -0.285)).shaded(60.0));
        for x in [-0.055, 0.055] {
            let post = [v(x, 0.60, -0.285), v(x, 0.68, -0.29)];
            g.add(tube(&post, 0.006, 8, Mat::Chrome).shaded(50.0));
        }
    }
    g.add(boxed(v(0.0, -0.19, 0.17), [0.40, 0.14, 0.42], 0.03, FLAT, SAME, Mat::Trim));
    if race {
        // Belts over the shoulders and round the hips.
        for s in [-1.0, 1.0] {
            let p = [
                v(s * 0.075, 0.66, -0.23),
                v(s * 0.08, 0.50, -0.115),
                v(s * 0.075, 0.30, -0.055),
                v(s * 0.04, 0.12, 0.02),
            ];
            let line = spline(&p, &[], false, 5);
            let ups = vec![v(0.0, 0.3, 1.0).unit(); line.len()];
            g.add(
                sweep(&line, Some(&ups), &bar_section(0.05, 0.004, 0.001), Mat::Caliper)
                    .shaded(50.0),
            );
        }
        g.add(boxed(
            v(0.0, 0.11, 0.03),
            [0.07, 0.07, 0.02],
            0.008,
            [20.0, 0.0, 0.0],
            SAME,
            Mat::Steel,
        ));
    }
    g.at(at)
}

pub(crate) fn steering(at: V, tilt: f64, r: f64, race: bool) -> Geo {
    let mut g = Geo::default();
    let n = 48;
    let rim = |a: f64| -> V {
        // Flat at the bottom.
        let (s, c) = a.sin_cos();
        let y = (r * s).max(-r * 0.86);
        v(r * c, y, 0.0)
    };
    if race {
        g.add(rbox([r * 1.5, r * 0.95, 0.03], 0.012, Mat::Carbon));
        for s in [-1.0, 1.0] {
            g.add(rbox([0.036, r * 1.05, 0.042], 0.016, Mat::Leather).at(v(
                s * r * 0.80,
                0.0,
                0.004,
            )));
        }
        g.add(rbox([r * 0.62, r * 0.36, 0.006], 0.003, Mat::Screen).at(v(0.0, r * 0.14, 0.017)));
        for i in 0..8 {
            let x = (i % 4) as f64 * 0.25 - 0.375;
            let y = if i < 4 { -0.20 } else { -0.36 };
            let b = lathe(
                &[(0.0, 0.007), (0.008, 0.007), (0.010, 0.0005)],
                10,
                if i % 3 == 0 { Mat::LedRed } else { Mat::LedAmber },
            );
            g.add(b.flipped().moved(|p| v(p.z + x * r * 1.2, p.y + y * r, p.x + 0.014)));
        }
    } else {
        g.add(outward(grid(n, 10, Mat::Leather, |i, j| {
            let a = (i % n) as f64 / n as f64 * std::f64::consts::TAU;
            let b = (j % 10) as f64 / 10.0 * std::f64::consts::TAU;
            let c = rim(a);
            let out = c.unit();
            c + out * (0.0155 * b.cos()) + Z * (0.0175 * b.sin())
        })));
        g.add(blob([0.15, 0.13, 0.06], 2.8, 6, Mat::Trim).at(v(0.0, -0.005, -0.008)));
        for (a, w) in [(0.0f64, 0.040), (180.0, 0.040), (270.0, 0.046)] {
            let d = v(a.to_radians().cos(), a.to_radians().sin(), 0.0);
            let far = if a == 270.0 { r * 0.86 } else { r };
            let line = [d * 0.05 - Z * 0.008, d * (far * 0.6) - Z * 0.006, d * (far - 0.004)];
            let ups = [Z; 3];
            g.add(sweep(&line, Some(&ups), &bar_section(w, 0.013, 0.005), Mat::Satin));
        }
        let ring = [(0.0225, 0.0005), (0.0225, 0.016), (0.0205, 0.018)];
        g.add(lathe(&ring, 20, Mat::Chrome).moved(|p| v(p.z, p.y, p.x)));
    }
    let column = [V::default(), v(0.0, 0.0, -0.34)];
    g.add(tube(&column, 0.028, 10, Mat::Trim));
    // Its face looks back and up at the driver.
    g.shaded(45.0).moved(|p| v(-p.x, p.y, -p.z)).turned([0.0; 3]).tilted(tilt).at(at)
}

impl Geo {
    /// Turned about X with its normals, after a half turn about Y.
    fn tilted(mut self, deg: f64) -> Geo {
        for n in &mut self.n {
            *n = v(-n.x, n.y, -n.z);
        }
        self.turned([-deg, 0.0, 0.0])
    }
}

pub(crate) fn cabin(c: &Cabin) -> Result<Geo, String> {
    let (m, m2) = (mat(&c.m)?, mat(&c.m2)?);
    let race = c.style == "race";
    let work = c.style == "work";
    let lux = c.style == "lux";
    let mut g = Geo::default();
    // The tub: walls facing in, floor facing up.
    let [z0, z1] = c.ends;
    let [half, belt] = c.belt;
    let ring = |shrink: f64, y: f64| -> Vec<V> {
        let (w, r) = (half - shrink, 0.10);
        let (front, rear) = (z0 - shrink * 0.5, z1 + shrink * 0.5);
        let mut p = Vec::new();
        for (cx, cz, from) in [
            (w - r, front - r, 0.0),
            (-w + r, front - r, 90.0),
            (-w + r, rear + r, 180.0),
            (w - r, rear + r, 270.0),
        ] {
            for k in 0..=2 {
                let a = f64::to_radians(from + 45.0 * k as f64);
                p.push(v(cx + r * a.cos(), y, cz + r * a.sin()));
            }
        }
        // Long sides in steps, so that light falls evenly on them.
        let l = Line::new({
            let mut q = p.clone();
            q.push(p[0]);
            q
        });
        let mut e = l.even(40);
        e.pop();
        e
    };
    let rings = [
        ring(0.0, belt),
        ring(0.035, belt - 0.05),
        ring(0.05, belt - 0.22),
        ring(0.10, mix(c.floor, belt, 0.35)),
        ring(0.13, c.floor + 0.05),
        ring(0.16, c.floor),
    ];
    let walls = loft(&rings, [false, false], Mat::Trim);
    let q = walls.q[0];
    let f = walls.face_normal(q);
    let p = walls.p[q[0] as usize];
    let inwards = f.dot(v(-p.x, 0.0, (z0 + z1) / 2.0 - p.z)) > 0.0;
    g.add(if inwards { walls } else { walls.flipped() });
    let bottom = cap_of(&rings[5], Mat::Carpet);
    g.add(if bottom.face_normal(bottom.q[0]).y > 0.0 { bottom } else { bottom.flipped() });
    let mut g = g.shaded(40.0);
    let driver = if c.right_hand { -c.seat_x } else { c.seat_x };
    let [dz, dy, dw] = c.dash;
    // The dashboard, a shape carried across.
    let shape: &[(f64, f64)] = if work {
        &[
            (0.36, -0.02),
            (0.05, 0.0),
            (0.0, -0.03),
            (0.02, -0.20),
            (0.0, -0.24),
            (0.06, -0.36),
            (0.36, -0.38),
        ]
    } else {
        &[
            (0.42, -0.05),
            (0.24, 0.0),
            (0.06, 0.0),
            (0.0, -0.022),
            (0.012, -0.055),
            (0.045, -0.075),
            (0.045, -0.135),
            (0.0, -0.16),
            (0.02, -0.24),
            (0.10, -0.31),
            (0.42, -0.33),
        ]
    };
    let steps = 14;
    let rings: Vec<Vec<V>> = (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64 * 2.0 - 1.0;
            let wrap = -0.05 * t.abs().powi(3);
            shape.iter().map(|(z, y)| v(t * dw, dy + y, dz + z + wrap)).collect()
        })
        .collect();
    let mut dash = loft(&rings, [true, true], Mat::Trim);
    let n = shape.len();
    for (i, k) in dash.m.iter_mut().enumerate().take(steps * n) {
        let part = i % n;
        if !work && (part == 5 || part == 6) {
            *k = if lux {
                Mat::Wood
            } else if race {
                Mat::Carbon
            } else {
                m2
            };
        } else if !work && !race && part <= 3 {
            *k = m;
        }
    }
    g.add(outward(dash).shaded(38.0));
    let wheel_at = v(driver, dy - 0.045, dz - 0.16);
    g.add(steering(
        wheel_at,
        if work { 38.0 } else { 23.0 },
        if work { 0.215 } else { 0.182 },
        race,
    ));
    // Instruments and the screen in the middle.
    g.add(boxed(
        v(driver, dy + 0.028, dz + 0.05),
        [0.36, 0.05, 0.16],
        0.02,
        FLAT,
        [0.9, 0.8],
        Mat::Trim,
    ));
    g.add(boxed(
        v(driver, dy - 0.012, dz - 0.002),
        [0.30, 0.095, 0.012],
        0.005,
        [-14.0, 0.0, 0.0],
        SAME,
        Mat::Gloss,
    ));
    g.add(boxed(
        v(driver, dy - 0.012, dz - 0.0095),
        [0.285, 0.082, 0.002],
        0.0008,
        [-14.0, 0.0, 0.0],
        SAME,
        Mat::Screen,
    ));
    if !race {
        let (w, h) = if lux { (0.34, 0.15) } else { (0.27, 0.155) };
        g.add(boxed(
            v(0.0, dy + 0.01, dz - 0.012),
            [w, h, 0.012],
            0.005,
            [-10.0, 0.0, 0.0],
            SAME,
            Mat::Gloss,
        ));
        g.add(boxed(
            v(0.0, dy + 0.0095, dz - 0.0192),
            [w - 0.014, h - 0.014, 0.002],
            0.0008,
            [-10.0, 0.0, 0.0],
            SAME,
            Mat::Screen,
        ));
        for x in [-0.88, -0.24, 0.24, 0.88] {
            let at = v(x * dw, dy - 0.105, dz + 0.030);
            g.add(boxed(at, [0.115, 0.044, 0.03], 0.008, FLAT, SAME, Mat::Satin));
            g.add(boxed(
                at + v(0.0, 0.0, -0.004),
                [0.103, 0.033, 0.03],
                0.005,
                FLAT,
                SAME,
                Mat::Dark,
            ));
            for k in 0..3 {
                g.add(boxed(
                    at + v(0.0, (k as f64 - 1.0) * 0.010, -0.018),
                    [0.100, 0.0022, 0.012],
                    0.0008,
                    FLAT,
                    SAME,
                    Mat::Trim,
                ));
            }
        }
    }
    // Between the seats.
    let first = c.rows.first().map_or(-0.1, |r| r.0);
    let split = c.rows.first().is_some_and(|r| r.1 == 2);
    if split && !race && !work {
        let (a, b) = (dz + 0.12, first - 0.28);
        let top = c.floor + 0.30;
        let s = vec![
            vec![0.0, top - 0.02, a, 0.20, 0.36, 0.03],
            vec![0.0, top - 0.10, mix(a, b, 0.35), 0.21, 0.22, 0.03],
            vec![0.0, top - 0.10, mix(a, b, 0.6), 0.21, 0.22, 0.03],
            vec![0.0, top - 0.06, b, 0.21, 0.28, 0.03],
        ];
        g.add(crate::parts::trim::sections(&s, "z", 4, Mat::Trim)?);
        g.add(boxed(v(0.0, top + 0.055, mix(a, b, 0.86)), [0.18, 0.06, 0.32], 0.02, FLAT, SAME, m));
        g.add(boxed(
            v(0.0, top + 0.012, mix(a, b, 0.47)),
            [0.17, 0.006, 0.26],
            0.002,
            FLAT,
            SAME,
            if lux { Mat::Wood } else { Mat::Carbon },
        ));
        let at = v(0.0, top + 0.015, mix(a, b, 0.42));
        g.add(
            lathe(&[(0.0, 0.032), (0.012, 0.026), (0.014, 0.0005)], 20, Mat::Chrome)
                .moved(|p| v(p.y, p.x, -p.z) + at)
                .shaded(40.0),
        );
        g.add(tube(&[at, at + v(0.0, 0.07, 0.01)], 0.008, 8, Mat::Leather).shaded(50.0));
        g.add(
            blob([0.042, 0.062, 0.05], 2.6, 5, Mat::Leather)
                .at(at + v(0.0, 0.085, 0.012))
                .shaded(60.0),
        );
        for (k, r) in [(0.60, 0.036), (0.69, 0.036)] {
            let at = v(0.0, top + 0.017, mix(a, b, k));
            let cup =
                [(0.0, r), (0.003, r), (0.003, r - 0.004), (-0.05, r - 0.006), (-0.05, 0.0005)];
            let c = lathe(&cup, 20, Mat::Satin).moved(|p| v(p.y, p.x, -p.z) + at);
            g.add(c.shaded(40.0));
        }
    }
    // Door linings with armrests.
    if !race {
        for s in [-1.0, 1.0] {
            let mut z = dz - 0.05;
            for (k, r) in c.rows.iter().enumerate() {
                let end = r.0 - 0.28;
                if z - end < 0.3 || k > 1 {
                    continue;
                }
                let mid = (z + end) / 2.0;
                let l = z - end;
                let x = s * (half - 0.052);
                g.add(boxed(v(x, belt - 0.15, mid), [0.03, 0.12, l * 0.86], 0.012, FLAT, SAME, m2));
                g.add(boxed(
                    v(x - s * 0.02, belt - 0.24, mid - l * 0.04),
                    [0.09, 0.045, l * 0.66],
                    0.018,
                    FLAT,
                    SAME,
                    m,
                ));
                g.add(boxed(
                    v(x - s * 0.012, belt - 0.10, mid + l * 0.24),
                    [0.03, 0.022, 0.12],
                    0.008,
                    FLAT,
                    SAME,
                    Mat::Chrome,
                ));
                z = end - 0.05;
            }
        }
    }
    for (k, (z, count)) in c.rows.iter().enumerate() {
        let y = c.hip + if k > 0 { 0.02 } else { 0.0 };
        let style = match (k, c.style.as_str()) {
            (0, "sport") => "sport",
            (0, "race") => "race",
            (0, _) => "lux",
            _ => "bench",
        };
        match count {
            1 => g.add(seat(v(driver, y, *z), style, m, m2)),
            2 => {
                for s in [-1.0, 1.0] {
                    g.add(seat(v(s * c.seat_x, y, *z), style, m, m2));
                }
            }
            _ => {
                let w = (half - 0.16) * 2.0 / *count as f64;
                for i in 0..*count {
                    let x = (i as f64 - (*count as f64 - 1.0) / 2.0) * w;
                    g.add(seat(v(x, y, *z), "bench", m, m2));
                }
            }
        }
    }
    // Pedals.
    for (i, x) in [-0.10, 0.02, 0.12].iter().enumerate() {
        let h = if i == 2 { 0.12 } else { 0.07 };
        g.add(boxed(
            v(driver + x, c.floor + 0.14, dz + 0.16),
            [0.055, h, 0.008],
            0.003,
            [-35.0, 0.0, 0.0],
            SAME,
            Mat::Satin,
        ));
    }
    if c.roof > 0.0 {
        let [a, b] = c.roof_ends;
        let lining = grid(10, 12, Mat::Fabric, |i, j| {
            let (x, z) = (i as f64 / 10.0 * 2.0 - 1.0, j as f64 / 12.0);
            let drop = 0.045 * x.abs().powi(3) + 0.03 * (2.0 * z - 1.0).abs().powi(4);
            v(x * c.roof_x, c.roof - drop, mix(a, b, z))
        });
        let f = lining.face_normal(lining.q[0]);
        g.add(if f.y < 0.0 { lining } else { lining.flipped() }.shaded(60.0));
        if !race {
            g.add(boxed(
                v(0.0, c.roof - 0.085, a - 0.02),
                [0.23, 0.06, 0.025],
                0.011,
                [8.0, 0.0, 0.0],
                SAME,
                Mat::Trim,
            ));
            g.add(boxed(
                v(0.0, c.roof - 0.085, a - 0.034),
                [0.215, 0.047, 0.004],
                0.0015,
                [8.0, 0.0, 0.0],
                SAME,
                Mat::Mirror,
            ));
            for s in [-1.0, 1.0] {
                g.add(boxed(
                    v(s * c.roof_x * 0.5, c.roof - 0.035, a - 0.03),
                    [0.36, 0.014, 0.13],
                    0.005,
                    [-6.0, 0.0, 0.0],
                    SAME,
                    Mat::Fabric,
                ));
            }
        }
    }
    if c.cage {
        let (x, top) =
            (c.roof_x.min(half - 0.05), if c.roof > 0.0 { c.roof - 0.03 } else { belt + 0.42 });
        let z = first - 0.36;
        let a = c.roof_ends[0];
        let mut pipe =
            |p: &[V]| g.add(tube(&spline(p, &[], false, 6), 0.020, 10, Mat::RimDark).shaded(60.0));
        pipe(&[
            v(half - 0.08, c.floor, z),
            v(half - 0.06, belt, z),
            v(x, top - 0.05, z),
            v(x - 0.12, top, z),
            v(-x + 0.12, top, z),
            v(-x, top - 0.05, z),
            v(-half + 0.06, belt, z),
            v(-half + 0.08, c.floor, z),
        ]);
        for s in [-1.0, 1.0] {
            pipe(&[
                v(s * x, top - 0.02, z),
                v(s * x, top - 0.01, a),
                v(s * (half - 0.07), belt, dz + 0.16),
                v(s * (half - 0.08), c.floor, dz + 0.16),
            ]);
            pipe(&[
                v(s * (half - 0.09), c.floor + 0.34, z),
                v(s * (half - 0.09), c.floor + 0.14, dz + 0.12),
            ]);
            pipe(&[
                v(s * (half - 0.09), c.floor + 0.14, z),
                v(s * (half - 0.09), c.floor + 0.40, dz + 0.12),
            ]);
            pipe(&[v(s * x, top - 0.03, z), v(s * x * 0.9, belt - 0.05, z - 0.55)]);
        }
        pipe(&[v(x, top - 0.02, z), v(-x + 0.1, c.floor + 0.2, z)]);
        pipe(&[v(x, top - 0.02, a), v(-x, top - 0.02, a)]);
    }
    Ok(g)
}

/// The driver's eye, and the hip point of every seat.
pub(crate) fn places(c: &Cabin) -> ([f32; 3], Vec<[f32; 3]>) {
    let driver = if c.right_hand { -c.seat_x } else { c.seat_x };
    let first = c.rows.first().map_or(-0.1, |r| r.0);
    let top = if c.roof > 0.0 { c.roof - 0.10 } else { f64::MAX };
    let eye = v(driver, (c.hip + 0.64).min(top), first - 0.10);
    let mut seats = Vec::new();
    for (k, (z, n)) in c.rows.iter().enumerate() {
        let y = c.hip + if k > 0 { 0.02 } else { 0.0 };
        match n {
            0 => {}
            1 => seats.push(v(driver, y, *z).f32()),
            2 => seats.extend([1.0, -1.0].map(|s| v(s * c.seat_x, y, *z).f32())),
            n => {
                let w = (c.belt[0] - 0.16) * 2.0 / *n as f64;
                let mid = (*n as f64 - 1.0) / 2.0;
                seats.extend((0..*n).map(|i| v((i as f64 - mid) * w, y, *z).f32()));
            }
        }
    }
    (eye.f32(), seats)
}
