//! Round lamps that stand by themselves: on a rally car's nose, on a roof
//! bar, on a motorcycle's fork, in the black panel of a grille. Each has its
//! case, ring, glass, mirror and light.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::Light;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::lamp::{Aim, BRIM, Made, halo, projector, shine};
use crate::parts::trim::mat;
use crate::shop::Shop;
use crate::spec::{P3, Side};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spot {
    /// The middle of its glass' edge, and the way it shines.
    pub at: P3,
    pub dir: P3,
    /// Radius of the glass.
    pub r: f64,
    /// `rally`: a deep smooth mirror, the bulb behind a cap, ribbed glass.
    /// `classic`: a domed glass cut into prisms, a mirror of facets.
    /// `led`: a projector in a ring of light. `cells`: seven small mirrors.
    /// `button`: lies on the skin and needs no hole in it, a high dome over a
    /// flat floor of light: indicators and tail lamps of old cars.
    pub style: String,
    /// What its light does: beam, high, bulb (both), fog, spot (with the high
    /// beam and by a switch of its own), reverse, tail, brake …
    pub f: String,
    /// What the ring of a `led` lamp does.
    pub ring_f: String,
    /// How deep its case is; 0: there is something behind it already.
    pub deep: f64,
    pub m: String,
    /// The ring round the glass: how wide, of what.
    pub rim: f64,
    pub rim_m: String,
    pub glass: String,
    pub both: bool,
    /// Laid on the body, as seen from this side at `at`: it looks the way
    /// the body does there. For the `button` style.
    pub seat: Option<Side>,
}

impl Default for Spot {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            dir: [0.0, 0.0, 1.0],
            r: 0.08,
            style: "rally".into(),
            f: "spot".into(),
            ring_f: "day".into(),
            deep: 0.0,
            m: "gloss".into(),
            rim: 0.007,
            rim_m: "chrome".into(),
            glass: "lens".into(),
            both: false,
            seat: None,
        }
    }
}

/// A smooth outline through these places, front or rear end first.
fn curve(p: &[(f64, f64)], per: usize) -> Vec<(f64, f64)> {
    let p: Vec<V> = p.iter().map(|a| v(a.0, a.1, 0.0)).collect();
    spline(&p, &[], false, per).iter().map(|a| (a.x, a.y.max(0.0004))).collect()
}

/// The mirror that belongs to a light: it is full of light with it.
fn bowl_of(light: Mat) -> Mat {
    match light {
        Mat::LampSpot => Mat::LampSpotBowl,
        Mat::LampBeam => Mat::Beam,
        Mat::LampBulb => Mat::LampBulbBowl,
        Mat::LampHigh => Mat::LampHighBowl,
        Mat::LampFog => Mat::LampFogBowl,
        // A small lamp of one colour lights its whole bowl.
        Mat::LampTurn
        | Mat::LampTail
        | Mat::LampBrake
        | Mat::LampTailBrake
        | Mat::LampReverse
        | Mat::LampMarker => light,
        _ => Mat::Reflector,
    }
}

pub(crate) fn spot(shop: &Shop, s: &Spot) -> Result<Geo, String> {
    let light = mat(&format!("lamp_{}", s.f.replace('+', "_")))?;
    let glass = mat(&s.glass)?;
    let r = s.r;
    if r < 0.01 {
        return Err("a round lamp needs a radius `r`".into());
    }
    let (at, dir) = match s.seat {
        Some(side) => {
            let (a, b) = match side {
                Side::S => (s.at[2], s.at[1]),
                Side::T => (s.at[0], s.at[2]),
                Side::F | Side::R => (s.at[0], s.at[1]),
            };
            let (p, n) = shop.master(None)?.seen(side, a, b);
            (p + n * 0.0012, n)
        }
        None => (V::of(s.at), V::of(s.dir)),
    };
    let aim = Aim::new(dir);
    let put = |g: Geo| g.moved(|p| aim.lathe(at, p));
    let mut made = Made::default();
    let mut lights: Vec<Light> = Vec::new();
    let w = s.rim;
    // The case, a bowl with a boss where the cable goes in.
    if s.deep > 0.0 {
        let (d, q) = (s.deep.max(r * 0.80), r + w * 0.62);
        let case = curve(
            &[
                (-d, q * 0.16),
                (-d * 0.975, q * 0.30),
                (-d * 0.86, q * 0.55),
                (-d * 0.62, q * 0.80),
                (-d * 0.34, q * 0.945),
                (-d * 0.12, q * 0.995),
                (-0.004, q),
            ],
            4,
        );
        made.soft.add(put(lathe(&case, 48, mat(&s.m)?)));
        let boss = [
            (-d - r * 0.10, 0.0005),
            (-d - r * 0.10, q * 0.10),
            (-d - r * 0.085, q * 0.125),
            (-d - r * 0.02, q * 0.13),
            (-d - r * 0.01, q * 0.165),
            (-d + r * 0.03, q * 0.175),
        ];
        made.soft.add(put(lathe(&boss, 20, Mat::Plastic)));
    }
    // The ring that holds the glass.
    if w > 0.0 {
        let ring = [
            (-0.013, r + w * 0.55),
            (-0.012, r + w * 0.80),
            (-0.009, r + w * 0.97),
            (-0.004, r + w),
            (0.001, r + w * 0.92),
            (0.0040, r + w * 0.68),
            (0.0050, r + w * 0.38),
            (0.0040, r + w * 0.10),
            (0.0010, r - 0.0012),
            (-0.0070, r - 0.0014),
        ];
        made.soft.add(put(lathe(&ring, 64, mat(&s.rim_m)?)));
    }
    let bulge = r * match s.style.as_str() {
        "classic" => 0.20,
        "button" => 0.46,
        _ => 0.10,
    };
    let dome = |q: f64| bulge * (1.0 - (q / r).powi(2)) - 0.0008;
    let cover: Vec<(f64, f64)> = (0..=7)
        .map(|i| {
            let q = r * (1.0 - i as f64 / 7.0).powf(0.85);
            (dome(q), q.max(0.0005))
        })
        .collect();
    made.soft.add(put(lathe(&cover, 48, glass)));
    let line = Mat::Satin;
    let half = |a: &Aim| at + a.dir * (-r * 0.35);
    match s.style.as_str() {
        "rally" | "classic" => {
            let cut = s.style == "classic";
            let (open, foot) = (r * 0.955, r * 0.17);
            let deep = (s.deep * 0.86).clamp(r * 0.62, r * 0.80);
            let x = |q: f64| -0.0065 - deep * (1.0 - (q / open).powi(2));
            // A true paraboloid with the bulb in its focus: lit, all of the
            // mirror fills with light, wherever one looks from.
            let focus = -0.0065 - deep + open * open / (4.0 * deep);
            let mirror = bowl_of(light);
            // A dark wall between the glass and the mirror.
            let wall = [(-0.0010, r * 0.996), (-0.0050, r * 0.985), (-0.0065, open)];
            made.soft.add(put(lathe(&wall, 48, Mat::Dark)));
            // The mirror; close to the light its facets are brightest.
            let (n, rings) = if cut { (40, 9) } else { (48, 11) };
            let place = |i: usize, j: usize| -> V {
                let t = j as f64 / rings as f64;
                let q = mix(open, foot, t.powf(0.92));
                let a = (i % n) as f64 / n as f64 * TAU;
                let up =
                    if cut && j > 0 && j < rings && (i + j) % 2 == 1 { r * 0.020 } else { 0.0 };
                v(x(q) + up, q * a.cos(), q * a.sin())
            };
            let mut bowl = grid(n, rings, mirror, place).looking(X);
            if light != Mat::Reflector && !light.lamp().is_empty() {
                for (k, m) in bowl.m.iter_mut().enumerate() {
                    let (i, j) = (k % n, k / n);
                    let near = j + 1 == rings || j + 2 == rings && i % 2 == 0;
                    if near && mirror != Mat::Reflector {
                        *m = light;
                    }
                }
            }
            if cut {
                made.cut.add(put(bowl))
            } else {
                made.soft.add(put(bowl))
            }
            // The socket at its foot, the bulb, the cap before it on two legs.
            let base = x(foot);
            let b = (r * 0.075).clamp(0.003, 0.009);
            let tip = focus + r * 0.085;
            let socket = [
                (base - 0.002, foot * 1.02),
                (base + 0.0035, foot * 0.96),
                (base + 0.0040, b * 1.55),
                (base + 0.0090, b * 1.45),
                (base + 0.0095, b * 0.9),
            ];
            made.soft.add(put(lathe(&socket, 28, line)));
            let bulb = curve(
                &[
                    (base + 0.004, b * 0.86),
                    (mix(base, tip, 0.35), b),
                    (mix(base, tip, 0.82), b * 0.97),
                    (tip - b * 0.25, b * 0.72),
                    (tip, 0.0005),
                ],
                4,
            );
            made.soft.add(put(lathe(&bulb, 18, light)));
            let (c, xc) = (b * 1.75, tip + b * 0.55);
            let cap = curve(
                &[
                    (xc - b * 1.5, c),
                    (xc - b * 0.5, c * 0.99),
                    (xc + b * 0.05, c * 0.82),
                    (xc + b * 0.42, c * 0.42),
                    (xc + b * 0.5, 0.0005),
                ],
                4,
            );
            made.soft.add(put(lathe(&cap, 24, Mat::Chrome)));
            let inner =
                [(xc + b * 0.30, 0.0005), (xc + b * 0.1, c * 0.6), (xc - b * 1.5, c * 0.96)];
            made.soft.add(put(lathe(&inner, 24, Mat::Chrome).flipped().facing(-X)));
            for k in [0.25, 0.75] {
                let a = k * TAU + 0.4;
                let q = |x: f64, q: f64| v(x, q * a.cos(), q * a.sin());
                let leg = [q(base + 0.003, foot * 0.92), q(xc - b * 2.6, c * 1.1), q(xc - b, c)];
                made.soft.add(put(tube(&leg, r * 0.009, 6, Mat::Chrome)));
            }
            // Ribs on the inner side of the glass: upright, and for the cut
            // one in three bands of prisms.
            let wide = if cut { r * 0.085 } else { r * 0.060 };
            let reach = r * 0.93;
            let count = (2.0 * reach * 0.97 / wide).round() as usize;
            let step = 2.0 * reach * 0.97 / count as f64;
            let ribs = grid(count * 3, 10, glass, |i, j| {
                let y = -reach * 0.97 + step * i as f64 / 3.0;
                let h = (reach * reach - y * y).max(0.0).sqrt();
                let z = mix(-h, h, j as f64 / 10.0);
                let out = if i % 3 == 0 { 0.0 } else { step * 0.16 };
                let band = if cut { (z / (r * 0.31)).abs().fract() * r * 0.030 } else { 0.0 };
                let q = (y * y + z * z).sqrt();
                v(dome(q) - 0.0042 - band + out, y, z)
            });
            made.soft.add(put(ribs.facing(X)));
            shine(&mut lights, "beam", light, &[at + aim.dir * focus], b * 1.2, aim.dir);
        }
        "led" => {
            let ring = mat(&format!("lamp_{}", s.ring_f.replace('+', "_")))?;
            // Black steps down to a floor of dark facets.
            let floor = -(r * 0.42).max(0.016);
            let steps = [
                (-0.0010, r * 0.996),
                (-0.0070, r * 0.985),
                (-0.0076, r * 0.955),
                (-0.0140, r * 0.950),
                (-0.0144, r * 0.936),
            ];
            made.soft.add(put(lathe(&steps, 64, Mat::Gloss)));
            made.soft.add(put(lathe(
                &[(-0.0144, r * 0.936), (-0.0150, r * 0.930)],
                64,
                Mat::Satin,
            )));
            made.soft.add(put(lathe(&[(-0.0150, r * 0.930), (floor, r * 0.915)], 64, Mat::Gloss)));
            let n = 56;
            let wall = grid(n, 6, Mat::Smoke, |i, j| {
                let q = mix(r * 0.915, r * 0.30, j as f64 / 6.0);
                let a = (i % n) as f64 / n as f64 * TAU;
                let up = if j > 0 && j < 6 && (i + j) % 2 == 1 { 0.0022 } else { 0.0 };
                v(floor + up, q * a.cos(), q * a.sin())
            });
            made.cut.add(put(wall.looking(X)));
            // The ring of light, the projector in its middle, blades between.
            let wide = (r * 0.105).max(0.004);
            let round = r * 0.915 - wide / 2.0 - 0.0062;
            halo(&mut made, &aim, at + aim.dir * -(r * 0.24), [round, wide], ring, glass);
            let p: Vec<V> = (0..=12)
                .map(|i| {
                    let a = f64::from(i) / 12.0 * TAU;
                    aim.face(at, v(round * a.cos(), round * a.sin(), -r * 0.23))
                })
                .collect();
            for (does, _) in ring.lamp() {
                lights.push(Light::new("strip", does, &p, wide / 2.0, aim.dir));
            }
            let lens = r * 0.46;
            let mid = at + aim.dir * -(r * 0.30);
            projector(&mut made, &aim, mid, lens, Mat::Satin, light);
            shine(&mut lights, "beam", light, &[mid + aim.dir * (lens * 0.2)], lens * 0.9, aim.dir);
            let (a, b) = (lens * BRIM + 0.0008, round - wide / 2.0 - 0.0058);
            if b - a > 0.003 {
                for k in 0..36 {
                    let turn = k as f64 / 36.0 * TAU;
                    let blade = rbox([0.012, b - a, 0.0014], 0.0005, line);
                    let blade = blade.moved(|p| {
                        let q = p + v(floor + 0.006, (a + b) / 2.0, 0.0);
                        v(
                            q.x,
                            q.y * turn.cos() - q.z * turn.sin(),
                            q.y * turn.sin() + q.z * turn.cos(),
                        )
                    });
                    made.soft.add(put(blade));
                }
            }
        }
        "button" => {
            // All of its floor shines, cut into facets, a little bulb on it.
            let (n, rings, low) = (36, 6, -0.0022);
            let floor = grid(n, rings, bowl_of(light), |i, j| {
                let q = mix(r * 0.992, r * 0.16, j as f64 / rings as f64);
                let a = (i % n) as f64 / n as f64 * TAU;
                let up = if j > 0 && j < rings && (i + j) % 2 == 1 { r * 0.035 } else { 0.0 };
                v(low + up, q * a.cos(), q * a.sin())
            });
            made.cut.add(put(floor.looking(X)));
            let bulb = curve(
                &[
                    (low - 0.0005, r * 0.165),
                    (low + r * 0.10, r * 0.155),
                    (low + r * 0.17, r * 0.10),
                    (low + r * 0.20, 0.0005),
                ],
                3,
            );
            made.soft.add(put(lathe(&bulb, 18, light)));
            // Rings pressed into the glass from behind.
            let rings: Vec<(f64, f64)> = (0..=14)
                .map(|k| {
                    let q = r * 0.95 * (1.0 - f64::from(k) / 14.0);
                    (dome(q) - r * if k % 2 == 0 { 0.045 } else { 0.085 }, q.max(0.0005))
                })
                .collect();
            made.soft.add(put(lathe(&rings, 40, glass)));
            shine(&mut lights, "beam", light, &[at + aim.dir * (r * 0.2)], r * 0.4, aim.dir);
        }
        "cells" => {
            let floor = -(r * 0.10).max(0.006);
            let deep = r * 0.42;
            let steps = [(-0.0010, r * 0.996), (floor - 0.001, r * 0.975)];
            made.soft.add(put(lathe(&steps, 48, Mat::Gloss)));
            made.soft.add(put(lathe(
                &[(floor - 0.001, r * 0.975), (floor - 0.0014, 0.0005)],
                48,
                Mat::Gloss,
            )));
            let cell = r * 0.300;
            for k in 0..7 {
                let turn = (k as f64 + 0.5) / 6.0 * TAU;
                let (y, z) = if k == 6 {
                    (0.0, 0.0)
                } else {
                    (r * 0.635 * turn.cos(), r * 0.635 * turn.sin())
                };
                let n = 24;
                let cup = grid(n, 5, bowl_of(light), |i, j| {
                    let t = 1.0 - j as f64 / 5.0;
                    let q = cell * (0.94 * t).max(0.14);
                    let a = (i % n) as f64 / n as f64 * TAU;
                    let up = if j > 0 && j < 5 && (i + j) % 2 == 1 { cell * 0.05 } else { 0.0 };
                    v(
                        floor + 0.0012 - deep * (1.0 - t * t) * 0.6 + up,
                        y + q * a.cos(),
                        z + q * a.sin(),
                    )
                });
                made.cut.add(put(cup.looking(X)));
                let o = v(0.0, y, z);
                let hem = [
                    (floor - 0.0012, cell),
                    (floor + 0.0016, cell * 0.99),
                    (floor + 0.0020, cell * 0.965),
                    (floor + 0.0012, cell * 0.935),
                ];
                made.soft.add(put(lathe(&hem, n, line).at(o)));
                let glow = [
                    (floor - deep * 0.6 + 0.0008, cell * 0.24),
                    (floor - deep * 0.6 + cell * 0.10, cell * 0.17),
                    (floor - deep * 0.6 + cell * 0.12, 0.0005),
                ];
                made.soft.add(put(lathe(&glow, 14, light).at(o)));
            }
            shine(&mut lights, "beam", light, &[half(&aim)], r * 0.8, aim.dir);
        }
        other => {
            return Err(format!(
                "a round lamp has no style {other}; there are: rally, classic, led, button, cells"
            ));
        }
    }
    if s.both {
        let other: Vec<Light> = lights.iter().map(Light::mirrored).collect();
        lights.extend(other);
    }
    shop.lights.borrow_mut().extend(lights);
    let mut g = made.soft.shaded(42.0);
    g.add(made.cut.shaded(2.0));
    Ok(if s.both { g.both() } else { g })
}
