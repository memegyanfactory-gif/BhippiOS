//! What aircraft carry outside: missiles, bombs, tanks, pods, guns.

use std::f64::consts::{PI, TAU};

use super::foil::half;
use super::{bolts, brace, rod, round_box, slab, spun, stick};
use crate::air::Store;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{mat, outward};

/// Sections of a thin even shape: where its leading edge is, how long it is
/// to the rear, how thick in metres.
pub(super) fn plate(s: &[(V, f64, f64)], side: V, m: Mat) -> Geo {
    let fine = 8;
    let rings: Vec<Vec<V>> = s
        .iter()
        .map(|(at, chord, thick)| {
            (0..fine * 2)
                .map(|i| {
                    let (x, k) = if i <= fine {
                        (i as f64 / fine as f64, 1.0)
                    } else {
                        (2.0 - i as f64 / fine as f64, -1.0)
                    };
                    let x = 1.0 - (x * PI / 2.0).cos();
                    *at - Z * (x * chord) + side * (k * half("sym", x) * thick)
                })
                .collect()
        })
        .collect();
    outward(loft(&rings, [true, true], m)).shaded(44.0)
}

/// Four fins or two: root and tip as (z of the leading edge, chord), how far
/// out they reach, turned by some degrees.
struct Fins {
    n: usize,
    turn: f64,
    root: [f64; 2],
    tip: [f64; 2],
    out: [f64; 2],
    thick: f64,
    m: Mat,
}

impl Fins {
    fn geo(&self) -> Geo {
        let mut g = Geo::default();
        for k in 0..self.n {
            let a = (self.turn + 360.0 * k as f64 / self.n as f64).to_radians();
            let o = v(a.sin(), a.cos(), 0.0);
            let side = o.cross(Z);
            let at = |t: f64, z: f64| o * mix(self.out[0], self.out[1], t) + Z * z;
            let (r, t) = (self.root, self.tip);
            let mid = |t_: f64| (mix(r[0], t[0], t_), mix(r[1], t[1], t_));
            let list: Vec<(V, f64, f64)> = [0.0, 0.5, 0.93, 1.0]
                .iter()
                .map(|q| {
                    let (z, c) = mid(*q);
                    let k = if *q == 1.0 { 0.55 } else { 1.0 };
                    (at(*q, z), c, self.thick * mix(1.0, 0.7, *q) * k)
                })
                .collect();
            g.add(plate(&list, side, self.m));
        }
        g
    }
}

/// A round body from its rear to its front, with joints cut into it.
fn hull(p: &[(f64, f64, Mat)], joints: &[f64], n: usize) -> Geo {
    let mut all: Vec<(f64, f64, Mat)> = Vec::new();
    for (k, a) in p.iter().enumerate() {
        all.push(*a);
        let Some(b) = p.get(k + 1) else { continue };
        let mut here: Vec<f64> =
            joints.iter().copied().filter(|z| *z > a.0 + 0.006 && *z < b.0 - 0.006).collect();
        here.sort_by(f64::total_cmp);
        for z in here {
            let r = mix(a.1, b.1, (z - a.0) / (b.0 - a.0));
            let e = 0.0014;
            all.extend([(z - e, r, Mat::Dark), (z, r - 0.0026, Mat::Dark), (z + e, r, a.2)]);
        }
    }
    spun(&all, n, 30.0)
}

/// Points of a nose from its foot (z, radius r) to its tip, `long` further.
fn nose(z: f64, r: f64, long: f64, blunt: f64, full: f64, m: Mat) -> Vec<(f64, f64, Mat)> {
    let n = 12;
    (0..=n)
        .map(|k| {
            let t = f64::from(k) / f64::from(n);
            let t = 1.0 - (1.0 - t).powf(1.5);
            let s = 1.0 - t;
            let round = (1.0 - (1.0 - s) * (1.0 - s)).max(0.0).powf(full);
            (z + long * t, if k == n { 0.0 } else { mix(round, 1.0, blunt * s.min(1.0)) * r }, m)
        })
        .collect()
}

fn one(s: &Store) -> Result<Geo, String> {
    let (m, m2) = (mat(&s.m)?, mat(&s.m2)?);
    let (r, l) = (s.r, s.l);
    // Slim ones need fewer sides.
    let n = (((r * 230.0) as usize) / 4 * 4).clamp(20, 32);
    let mut g = Geo::default();
    // The motor's nozzle at the rear end.
    let motor = |g: &mut Geo, r: f64| {
        g.add(spun(
            &[
                (-l + r * 0.9, 0.0, Mat::Dark),
                (-l + r * 0.9, r * 0.34, Mat::Steel),
                (-l + r * 0.02, r * 0.62, Mat::Steel),
                (-l - 0.001, r * 0.72, m2),
                (-l, r * 0.92, m2),
            ],
            n,
            30.0,
        ));
    };
    match s.kind.as_str() {
        "missile" => {
            let mut p = vec![
                (-l, r * 0.92, m),
                (-l + r * 0.12, r, m),
                (-l * 0.56, r, Mat::Tone4),
                (-l * 0.545, r, m),
            ];
            p.extend([(-l * 0.33, r, Mat::Tone3), (-l * 0.315, r, m), (-r * 6.2, r, m2)]);
            p.extend(nose(-r * 6.0, r, r * 6.0, 0.0, 0.78, m2));
            g.add(hull(&p, &[-l * 0.88, -l * 0.62, -l * 0.44, -l * 0.27], n));
            motor(&mut g, r);
            g.add(
                Fins {
                    n: 4,
                    turn: 45.0,
                    root: [-l * 0.455, l * 0.095],
                    tip: [-l * 0.535, l * 0.014],
                    out: [r * 0.9, r * 2.85],
                    thick: r * 0.10,
                    m,
                }
                .geo(),
            );
            g.add(
                Fins {
                    n: 4,
                    turn: 45.0,
                    root: [-l * 0.895, l * 0.085],
                    tip: [-l * 0.935, l * 0.040],
                    out: [r * 0.9, r * 3.1],
                    thick: r * 0.12,
                    m,
                }
                .geo(),
            );
            // The cable's cover along its back, and its hooks.
            let box_ = round_box(l * 0.30, r * 0.34, r * 0.1, 2);
            for x in [1.0, -1.0] {
                let o = v(x * r * 0.30, r * 0.955, -l * 0.62);
                g.add(slab(&box_, o, Z, X, r * 0.10, m));
            }
        }
        "short" => {
            let mut p = vec![
                (-l, r * 0.94, m),
                (-l + r * 0.15, r, m),
                (-l * 0.50, r, Mat::Tone4),
                (-l * 0.485, r, m),
            ];
            p.extend([
                (-l * 0.245, r, Mat::Tone3),
                (-l * 0.232, r, m),
                (-r * 3.4, r, Mat::Satin),
                (-r * 1.5, r * 0.80, Mat::Satin),
            ]);
            g.add(hull(&p, &[-l * 0.60, -l * 0.33, -l * 0.21, -l * 0.115], n));
            // A dome of glass over the seeker.
            g.add(spun(&nose(-r * 1.5, r * 0.78, r * 1.5, 0.0, 0.5, Mat::Privacy), n, 60.0));
            g.add(spun(
                &[
                    (-r * 1.5, r * 0.5, Mat::Reflector),
                    (-r * 0.75, r * 0.40, Mat::Reflector),
                    (-r * 0.6, 0.0, Mat::Reflector),
                ],
                20,
                30.0,
            ));
            motor(&mut g, r);
            g.add(
                Fins {
                    n: 4,
                    turn: 45.0,
                    root: [-l * 0.115, l * 0.050],
                    tip: [-l * 0.150, l * 0.014],
                    out: [r * 0.9, r * 2.7],
                    thick: r * 0.10,
                    m: m2,
                }
                .geo(),
            );
            let tail = Fins {
                n: 4,
                turn: 45.0,
                root: [-l * 0.79, l * 0.205],
                tip: [-l * 0.875, l * 0.115],
                out: [r * 0.9, r * 4.3],
                thick: r * 0.09,
                m,
            };
            g.add(tail.geo());
            // Little wheels at the fins' tips.
            for k in 0..4 {
                let a = (45.0 + 90.0 * f64::from(k)).to_radians();
                let o = v(a.sin(), a.cos(), 0.0);
                let c = o * (r * 3.95) - Z * (l * 0.978);
                g.add(slab(
                    &round_box(r * 0.7, r * 0.5, r * 0.05, 1),
                    c,
                    o,
                    Z,
                    r * 0.16,
                    Mat::Steel,
                ));
                let side = o.cross(Z);
                g.add(stick(
                    c - side * (r * 0.13),
                    c + side * (r * 0.13),
                    r * 0.24,
                    14,
                    Mat::Satin,
                ));
            }
        }
        "anti" => {
            let mut p = vec![
                (-l, r * 0.90, m),
                (-l + r * 0.2, r, m),
                (-l * 0.45, r, Mat::Tone4),
                (-l * 0.43, r, m),
            ];
            p.extend([
                (-l * 0.22, r, Mat::Tone3),
                (-l * 0.20, r, m),
                (-r * 1.7, r, m2),
                (-r * 1.05, r * 0.80, m2),
            ]);
            g.add(hull(&p, &[-l * 0.80, -l * 0.55, -l * 0.34, -l * 0.13], n));
            g.add(spun(&nose(-r * 1.05, r * 0.78, r * 1.05, 0.1, 0.5, Mat::Privacy), n, 60.0));
            g.add(spun(
                &[
                    (-r * 1.05, r * 0.6, Mat::Reflector),
                    (-r * 0.5, r * 0.34, Mat::Copper),
                    (-r * 0.4, 0.0, Mat::Copper),
                ],
                20,
                30.0,
            ));
            motor(&mut g, r);
            g.add(
                Fins {
                    n: 4,
                    turn: 45.0,
                    root: [-l * 0.74, l * 0.24],
                    tip: [-l * 0.86, l * 0.12],
                    out: [r * 0.9, r * 1.85],
                    thick: r * 0.12,
                    m: m2,
                }
                .geo(),
            );
            g.add(
                Fins {
                    n: 4,
                    turn: 45.0,
                    root: [-l * 0.145, l * 0.05],
                    tip: [-l * 0.16, l * 0.030],
                    out: [r * 0.9, r * 1.45],
                    thick: r * 0.10,
                    m: m2,
                }
                .geo(),
            );
            // Its rail, with a latch.
            let rail = round_box(l * 0.92, r * 0.62, r * 0.12, 2);
            g.add(slab(&rail, v(0.0, r * 1.30, -l * 0.52), Z, X, r * 0.42, Mat::Tone2));
            g.add(slab(
                &round_box(l * 0.92, r * 1.15, r * 0.12, 2),
                v(0.0, r * 1.52, -l * 0.52),
                Z,
                X,
                r * 0.10,
                Mat::Tone2,
            ));
            for z in [0.22, 0.74] {
                g.add(slab(
                    &round_box(r * 0.9, r * 0.36, r * 0.05, 1),
                    v(0.0, r * 1.03, -l * z),
                    Z,
                    X,
                    r * 0.16,
                    Mat::Steel,
                ));
            }
        }
        "tank" => {
            let mut p = nose(-l, r, l * 0.36, 0.0, 0.78, m);
            // The tail's cone, turned round: from its tip to its foot.
            p = p.iter().rev().map(|q| (-l + (-l + l * 0.36 - q.0), q.1, m)).collect();
            let tail: Vec<(f64, f64, Mat)> = p.iter().map(|q| (q.0, q.1, m)).collect();
            let mut p = tail;
            p.push((-l * 0.34, r, m));
            p.extend(nose(-l * 0.33, r, l * 0.33, 0.0, 0.74, m));
            g.add(hull(&p, &[-l * 0.62, -l * 0.36], 48));
            g.add(
                Fins {
                    n: 2,
                    turn: 90.0,
                    root: [-l * 0.80, l * 0.16],
                    tip: [-l * 0.90, l * 0.085],
                    out: [r * 0.35, r * 1.75],
                    thick: r * 0.07,
                    m,
                }
                .geo(),
            );
            g.add(
                Fins {
                    n: 1,
                    turn: 180.0,
                    root: [-l * 0.80, l * 0.16],
                    tip: [-l * 0.90, l * 0.085],
                    out: [r * 0.35, r * 1.5],
                    thick: r * 0.07,
                    m,
                }
                .geo(),
            );
            // Its filler cap and its bolts.
            let c = v(0.0, r * 0.995, -l * 0.40);
            g.add(rod(
                c - Y * 0.004,
                c + Y,
                &[
                    (0.0, 0.052, Mat::Satin),
                    (0.006, 0.050, Mat::Satin),
                    (0.008, 0.042, Mat::Steel),
                    (0.008, 0.0, Mat::Steel),
                ],
                24,
            ));
            g.add(bolts(c + Y * 0.002, Y, 0.045, 10, 0.004, Mat::Steel));
        }
        "bomb" | "guided" => {
            let led = s.kind == "guided";
            let front = if led { l * 0.20 } else { 0.0 };
            let body = -l * 0.70;
            let mut p = vec![
                (-l * 0.985, r * 0.50, m2),
                (-l * 0.80, r * 0.80, m2),
                (body, r * 0.985, m2),
                (body + 0.004, r * 0.985, m),
            ];
            p.push((-front - l * 0.42, r, m));
            let ogive =
                nose(-front - l * 0.40, r, l * 0.40, if led { 0.35 } else { 0.10 }, 0.70, m);
            let band = ogive.len() / 2;
            p.extend(
                ogive
                    .iter()
                    .enumerate()
                    .map(|(k, q)| (q.0, q.1, if k == band { Mat::Tone3 } else { m })),
            );
            g.add(hull(&p, &[body - 0.03, -front - l * 0.43], 36));
            g.add(spun(
                &[(-l, 0.0, Mat::Dark), (-l, r * 0.42, m2), (-l * 0.985, r * 0.50, m2)],
                36,
                30.0,
            ));
            if led {
                // The seeker on its neck, a ring round it, and four small fins.
                let mut q = vec![
                    (-front - l * 0.03, r * 0.42, m2),
                    (-front + l * 0.02, r * 0.34, m2),
                    (-front * 0.55, r * 0.33, m2),
                ];
                q.extend(nose(-front * 0.40, r * 0.33, front * 0.40, 0.2, 0.5, Mat::Privacy));
                g.add(hull(&q, &[-front * 0.8], 28));
                g.add(spun(
                    &[
                        (-front * 0.42, r * 0.50, m2),
                        (-front * 0.18, r * 0.54, m2),
                        (-front * 0.17, r * 0.50, m2),
                        (-front * 0.40, r * 0.47, m2),
                        (-front * 0.42, r * 0.50, m2),
                    ],
                    28,
                    30.0,
                ));
                g.add(
                    Fins {
                        n: 4,
                        turn: 45.0,
                        root: [-front * 0.95, l * 0.075],
                        tip: [-front * 1.18, l * 0.040],
                        out: [r * 0.3, r * 1.75],
                        thick: r * 0.08,
                        m: m2,
                    }
                    .geo(),
                );
                g.add(
                    Fins {
                        n: 4,
                        turn: 45.0,
                        root: [-l * 0.80, l * 0.19],
                        tip: [-l * 0.90, l * 0.09],
                        out: [r * 0.55, r * 3.0],
                        thick: r * 0.07,
                        m: m2,
                    }
                    .geo(),
                );
            } else {
                // Its fuze, and a tail with four fins.
                g.add(spun(
                    &[
                        (-0.02, r * 0.30, Mat::Steel),
                        (0.012, r * 0.20, Mat::Steel),
                        (0.022, r * 0.10, Mat::Brass),
                        (0.026, 0.0, Mat::Brass),
                    ],
                    20,
                    30.0,
                ));
                g.add(
                    Fins {
                        n: 4,
                        turn: 45.0,
                        root: [-l * 0.76, l * 0.235],
                        tip: [-l * 0.86, l * 0.135],
                        out: [r * 0.55, r * 1.42],
                        thick: r * 0.07,
                        m: m2,
                    }
                    .geo(),
                );
            }
            for z in [0.36, 0.60] {
                let c = v(0.0, r * 0.98, -front - (l - front) * z);
                let ring: Vec<V> = (0..=10)
                    .map(|k| {
                        let a = f64::from(k) / 10.0 * PI;
                        c + Z * (a.cos() * r * 0.17) + Y * (a.sin() * r * 0.26)
                    })
                    .collect();
                g.add(tube(&ring, r * 0.05, 8, Mat::Steel).shaded(60.0));
            }
        }
        "rockets" => {
            g.add(hull(
                &[
                    (-l, r * 0.93, m),
                    (-l + 0.03, r, m),
                    (-l * 0.5, r, m),
                    (-0.05, r, m),
                    (-0.012, r * 0.985, m),
                    (0.0, r * 0.955, m),
                    (-0.006, r * 0.93, m2),
                    (-0.02, r * 0.925, m2),
                    (-0.02, 0.0, m2),
                ],
                &[-l * 0.93, -l * 0.62, -l * 0.34, -0.06],
                40,
            ));
            // The tubes, a rocket's tip in each.
            let d = r * 0.385;
            let mut at = vec![[0.0, 0.0]];
            for (ring, count) in [(1.0, 6), (2.0, 12)] {
                for k in 0..count {
                    let a = f64::from(k) / f64::from(count) * TAU;
                    let far = if count == 12 && k % 2 == 1 { 1.732 } else { ring };
                    at.push([a.cos() * d * far, a.sin() * d * far]);
                }
            }
            let q = r * 0.165;
            for [x, y] in at {
                let mut t = spun(
                    &[
                        (-0.02, q * 1.12, Mat::Steel),
                        (-0.004, q * 1.10, Mat::Steel),
                        (-0.003, q * 0.98, Mat::Dark),
                        (-0.12, q * 0.96, Mat::Dark),
                        (-0.12, 0.0, Mat::Dark),
                    ],
                    16,
                    30.0,
                );
                t.add(spun(
                    &[
                        (-0.12, q * 0.86, Mat::Tone6),
                        (-0.07, q * 0.80, Mat::Tone6),
                        (-0.038, q * 0.42, Mat::Brass),
                        (-0.026, 0.0, Mat::Brass),
                    ],
                    14,
                    40.0,
                ));
                g.add(t.at(v(x, y, 0.0)));
                g.add(
                    spun(
                        &[
                            (-l - 0.006, 0.0, Mat::Dark),
                            (-l - 0.006, q * 0.8, Mat::Dark),
                            (-l - 0.008, q * 0.9, Mat::Steel),
                            (-l + 0.01, q * 1.08, Mat::Steel),
                        ],
                        12,
                        30.0,
                    )
                    .at(v(x, y, 0.0)),
                );
            }
            g.add(spun(&[(-l, 0.0, m2), (-l, r * 0.93, m2)], 40, 30.0));
        }
        "pod" => {
            // A camera in a head that turns, behind it a long box.
            let head = r * 2.1;
            g.add(hull(
                &[
                    (-l, 0.0, m2),
                    (-l, r * 0.55, m2),
                    (-l + r * 0.5, r * 0.86, m),
                    (-l + r * 1.2, r, m),
                    (-head - r * 0.6, r, m),
                    (-head - r * 0.16, r * 0.98, m2),
                    (-head - r * 0.10, r * 0.90, m2),
                ],
                &[-l * 0.80, -l * 0.62, -l * 0.44],
                n,
            ));
            let mut p = vec![(-head - r * 0.12, r * 0.94, m)];
            p.extend(nose(-r * 1.0, r * 0.97, r * 1.0, 0.0, 0.5, m).iter().copied());
            g.add(hull(&p, &[], n));
            for (a, w, h) in [(38.0f64, 0.60, 0.46), (-64.0, 0.34, 0.34)] {
                let o = v(0.0, -a.to_radians().sin(), a.to_radians().cos());
                let c = -Z * r + o * (r * 0.955);
                let up = X.cross(o);
                g.add(slab(
                    &round_box(r * w * 1.25, r * h * 1.25, r * 0.12, 3),
                    c,
                    X,
                    up,
                    r * 0.05,
                    m2,
                ));
                g.add(slab(
                    &round_box(r * w, r * h, r * 0.09, 3),
                    c + o * (r * 0.024),
                    X,
                    up,
                    r * 0.05,
                    Mat::Mirror,
                ));
            }
            for z in [0.42, 0.70] {
                g.add(slab(
                    &round_box(l * 0.12, r * 0.7, 0.01, 2),
                    v(r * 0.985, 0.0, -l * z),
                    Z,
                    Y,
                    0.006,
                    m2,
                ));
                g.add(slab(
                    &round_box(l * 0.12, r * 0.7, 0.01, 2),
                    v(-r * 0.985, 0.0, -l * z),
                    Z,
                    Y,
                    0.006,
                    m2,
                ));
            }
        }
        "ball" | "ball_mount" | "ball_head" => {
            // Hangs from its middle on top; the ball looks forward. In two
            // pieces when both turn: the mount, and the head in its middle.
            let c = v(0.0, -r * 1.55, 0.0);
            if s.kind != "ball_head" {
                g.add(rod(
                    v(0.0, -r * 0.42, 0.0),
                    Y * r,
                    &[
                        (0.0, 0.0, m2),
                        (0.0, r * 0.86, m2),
                        (r * 0.10, r * 0.95, m),
                        (r * 0.42, r * 0.98, m),
                        (r * 0.44, 0.0, m),
                    ],
                    36,
                ));
                for x in [1.0, -1.0] {
                    let arm = [
                        [-r * 0.36, 0.0],
                        [r * 0.36, 0.0],
                        [r * 0.34, r * 0.9],
                        [r * 0.22, r * 1.42],
                        [-r * 0.22, r * 1.42],
                        [-r * 0.34, r * 0.9],
                    ];
                    g.add(slab(&arm, v(x * r * 0.99, -r * 0.36, 0.0), Z, -Y, r * 0.20, m));
                    g.add(rod(
                        c + X * (x * r * 0.80),
                        c + X * (x * r * 2.0),
                        &[
                            (0.0, r * 0.42, m2),
                            (r * 0.36, r * 0.40, m2),
                            (r * 0.38, r * 0.30, Mat::Steel),
                            (r * 0.38, 0.0, Mat::Steel),
                        ],
                        24,
                    ));
                }
            }
            if s.kind == "ball_mount" {
                return Ok(g);
            }
            let c = if s.kind == "ball_head" { V::default() } else { c };
            g.add(blob([r * 1.78, r * 1.78, r * 1.78], 2.0, 14, m2).shaded(60.0).at(c));
            // Windows: a large one, two small ones, a laser's.
            for (x, y, q, stuff) in [
                (-0.24, 0.10, 0.40, Mat::Mirror),
                (0.36, 0.26, 0.21, Mat::Privacy),
                (0.38, -0.20, 0.17, Mat::Copper),
                (-0.20, -0.46, 0.13, Mat::Privacy),
            ] {
                let z = (0.89f64 * 0.89 - x * x - y * y).max(0.0).sqrt();
                let o = c + v(x * r, y * r, z * r - r * 0.08);
                g.add(rod(
                    o,
                    o + Z,
                    &[
                        (0.0, r * q * 1.16, m2),
                        (r * 0.10, r * q * 1.14, m2),
                        (r * 0.11, r * q, m2),
                        (r * 0.075, r * q * 0.98, stuff),
                        (r * 0.09, 0.0, stuff),
                    ],
                    28,
                ));
            }
        }
        "gun" | "gun_mount" | "gun_body" => {
            // Its pivot is at the top; it looks forward. In two pieces when
            // both turn: the mount, and the weapon in its middle.
            let w = r;
            let c = v(0.0, -w * 1.75, 0.0);
            if s.kind != "gun_body" {
                g.add(rod(
                    v(0.0, -w * 0.5, 0.0),
                    Y * w,
                    &[
                        (0.0, 0.0, m2),
                        (0.0, w * 1.5, m2),
                        (w * 0.12, w * 1.62, m),
                        (w * 0.5, w * 1.66, m),
                        (w * 0.52, 0.0, m),
                    ],
                    32,
                ));
                for x in [1.0, -1.0] {
                    let arm = [
                        [-w * 0.7, 0.0],
                        [w * 0.7, 0.0],
                        [w * 0.45, w * 1.3],
                        [w * 0.25, w * 1.6],
                        [-w * 0.25, w * 1.6],
                        [-w * 0.45, w * 1.3],
                    ];
                    g.add(slab(&arm, v(x * w * 0.92, -w * 0.45, 0.0), Z, -Y, w * 0.22, m));
                    g.add(stick(
                        c + X * (x * w * 0.7),
                        c + X * (x * w * 1.14),
                        w * 0.26,
                        18,
                        Mat::Steel,
                    ));
                }
            }
            if s.kind == "gun_mount" {
                return Ok(g);
            }
            let c = if s.kind == "gun_body" { V::default() } else { c };
            // The receiver, its motor and the feed's chute.
            let body = rbox([w * 1.1, w * 1.0, l * 0.34], w * 0.12, m2)
                .at(c - Z * (l * 0.06))
                .shaded(45.0);
            g.add(body);
            g.add(
                rbox([w * 0.66, w * 0.5, l * 0.20], w * 0.1, m2)
                    .at(c + v(0.0, w * 0.64, -l * 0.10))
                    .shaded(45.0),
            );
            g.add(rod(
                c + v(w * 0.35, -w * 0.62, -l * 0.20),
                c + v(w * 0.35, -w * 0.62, l),
                &[
                    (0.0, 0.0, Mat::Steel),
                    (0.0, w * 0.26, Mat::Steel),
                    (l * 0.17, w * 0.26, Mat::Steel),
                    (l * 0.18, 0.0, Mat::Steel),
                ],
                18,
            ));
            let chute: Vec<V> = (0..=14)
                .map(|k| {
                    let t = f64::from(k) / 14.0;
                    c + v(
                        -w * (0.55 + 0.9 * (t * PI).sin()),
                        w * mix(0.0, 1.5, t),
                        -l * mix(0.05, 0.16, t),
                    )
                })
                .collect();
            let ups = vec![Z; chute.len()];
            g.add(
                outward(sweep(
                    &chute,
                    Some(&ups),
                    &bar_section(w * 0.62, w * 0.30, w * 0.05),
                    Mat::Steel,
                ))
                .shaded(45.0),
            );
            for k in 1..14 {
                let q = chute[k];
                let t = (chute[k + 1] - chute[k - 1]).unit();
                g.add(
                    rbox([w * 0.66, w * 0.34, w * 0.045], 0.002, m2)
                        .moved(|p| q + Z * p.x + t.cross(Z) * p.y + t * p.z)
                        .shaded(45.0),
                );
            }
            let tip = l * 0.80;
            let b = w * 0.21;
            g.add(rod(
                c,
                c + Z,
                &[
                    (l * 0.08, b * 2.1, Mat::Steel),
                    (l * 0.16, b * 2.1, Mat::Steel),
                    (l * 0.18, b * 1.5, Mat::Steel),
                    (l * 0.34, b * 1.4, Mat::Steel),
                    (l * 0.36, b * 1.12, Mat::Steel),
                    (tip * 0.90, b * 0.92, Mat::Steel),
                    (tip * 0.905, b * 1.45, Mat::Steel),
                    (tip * 0.93, b * 1.5, Mat::Dark),
                    (tip * 0.935, b * 1.15, Mat::Dark),
                    (tip * 0.95, b * 1.15, Mat::Steel),
                    (tip * 0.955, b * 1.5, Mat::Steel),
                    (tip * 0.985, b * 1.45, Mat::Steel),
                    (tip, b * 1.25, Mat::Steel),
                    (tip, b * 0.62, Mat::Dark),
                    (tip * 0.93, b * 0.58, Mat::Dark),
                    (tip * 0.93, 0.0, Mat::Dark),
                ],
                20,
            ));
            for k in 0..5 {
                let z = l * (0.19 + 0.028 * f64::from(k));
                g.add(rod(
                    c + Z * z,
                    c + Z,
                    &[
                        (0.0, b * 1.9, Mat::Steel),
                        (l * 0.012, b * 1.9, Mat::Steel),
                        (l * 0.013, b * 1.4, Mat::Steel),
                    ],
                    16,
                ));
            }
            for x in [1.0, -1.0] {
                g.add(brace(
                    c + v(x * w * 0.42, -w * 0.42, l * 0.10),
                    c + v(x * w * 0.12, -w * 0.10, l * 0.34),
                    w * 0.05,
                    Mat::Steel,
                ));
            }
        }
        "rail" => {
            // A launch rail by itself.
            g.add(slab(
                &round_box(l, r * 1.5, r * 0.3, 2),
                v(0.0, 0.0, -l / 2.0),
                Z,
                X,
                r * 0.7,
                m,
            ));
            g.add(slab(
                &round_box(l * 0.98, r * 0.7, r * 0.1, 2),
                v(0.0, -r * 0.42, -l / 2.0),
                Z,
                X,
                r * 0.3,
                m2,
            ));
            for z in [0.18, 0.5, 0.82] {
                g.add(bolts(v(r * 0.75, 0.0, -l * z), X, r * 0.12, 4, r * 0.05, Mat::Steel));
            }
        }
        k => {
            return Err(format!(
                "there is no store {k}; there are: missile, short, anti, tank, bomb, guided, rockets, pod, ball, gun, rail"
            ));
        }
    }
    Ok(g)
}

pub(crate) fn store(s: &Store) -> Result<Geo, String> {
    let (m, m2) = (mat(&s.m)?, mat(&s.m2)?);
    let base = one(s)?;
    let at = V::of(s.at);
    let mut g = Geo::default();
    let [nx, ny] = s.n.map(|n| n.max(1));
    let (sx, sy) = (s.step[0], s.step[1]);
    for i in 0..nx {
        for j in 0..ny {
            let o = v((i as f64 - (nx as f64 - 1.0) / 2.0) * sx, -(j as f64) * sy, 0.0);
            g.add(base.clone().at(o));
        }
    }
    let (r, l) = (s.r, s.l);
    if nx * ny > 1 {
        // What holds them together: a frame between them.
        let w = (nx as f64 - 1.0) * sx;
        let h = (ny as f64 - 1.0) * sy;
        for z in [0.30, 0.70] {
            for j in 0..ny {
                let y = r * 1.56 - j as f64 * sy;
                g.add(slab(
                    &round_box(w + r * 1.6, l * 0.10, r * 0.1, 2),
                    v(0.0, y, -l * z),
                    X,
                    Z,
                    r * 0.22,
                    m2,
                ));
            }
            if h > 0.0 {
                g.add(slab(
                    &round_box(l * 0.12, h + r * 0.4, r * 0.1, 2),
                    v(0.0, r * 1.56 - h / 2.0, -l * z),
                    Z,
                    Y,
                    r * 0.30,
                    m2,
                ));
            }
        }
        g.add(slab(
            &round_box(l * 0.72, r * 0.6, r * 0.1, 2),
            v(0.0, r * 1.62, -l * 0.5),
            Z,
            X,
            r * 0.34,
            m2,
        ));
    }
    if s.rot != [0.0; 3] {
        g = g.turned(s.rot);
    }
    g = g.at(at);
    if let Some([up, long, back]) = s.pylon {
        // The pylon: thick in the middle, a little swept, with sway braces.
        let foot = at.y + if matches!(s.kind.as_str(), "anti") { r * 1.70 } else { r * 0.985 };
        let high = up - foot;
        if high > 0.004 {
            let z = at.z - back;
            let sweep = (high * 0.55).min(long * 0.25);
            let list: Vec<(V, f64, f64)> = [0.0, 0.08, 0.5, 1.0]
                .iter()
                .map(|t| {
                    let c = long * mix(0.80, 1.0, *t);
                    (
                        v(at.x, foot + high * t, z - sweep * (1.0 - t)),
                        c,
                        (long * 0.085).clamp(0.05, 0.17),
                    )
                })
                .collect();
            g.add(plate(&list, X, m));
            // Its joint to the wing, and the rack with its feet.
            g.add(slab(
                &round_box(long * 0.60, 0.075f64.min(r * 1.1), 0.02, 2),
                v(at.x, foot + 0.004, z - sweep - long * 0.42),
                Z,
                X,
                0.022,
                m2,
            ));
            for k in [0.25, 0.58] {
                let q = v(at.x, foot + 0.010, z - sweep - long * k);
                for x in [1.0, -1.0] {
                    let side = X * x;
                    g.add(stick(
                        q,
                        q + side * (r * 0.62) - Y * (r * 0.16),
                        0.008f64.max(r * 0.07),
                        8,
                        Mat::Steel,
                    ));
                    let e = q + side * (r * 0.62) - Y * (r * 0.16);
                    g.add(stick(
                        e,
                        e - Y * (r * 0.12) - side * (r * 0.06),
                        0.012f64.max(r * 0.10),
                        8,
                        Mat::Rubber,
                    ));
                }
            }
        }
    }
    Ok(g)
}
