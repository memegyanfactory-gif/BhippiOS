//! The splash's artwork: some four thousand small white lights. They start
//! on the outline the cursor drew, flow together into a loop (∞) and run
//! round it; a finished start-up step sends a brighter stretch round once.
//! In the end the loop rushes at you, its holes open onto the app, and the
//! lights streak past.
//!
//! Places are in card units from the card's corner.

use std::f32::consts::{PI, TAU};

use super::paint::{Kind, Light};
use super::timeline::{DROP, clamp01, ease_out, mix, smooth};

const COUNT: usize = 4000;
/// The loop's middle on the card.
const MIDDLE: (f32, f32) = (280., 140.);
/// Half as wide as the loop is.
const REACH: f32 = 118.;
/// The middle of its right hole, which the flight goes through.
const HOLE: (f32, f32) = (MIDDLE.0 + 76., MIDDLE.1);
/// How many times larger the loop is when it has gone past.
const ZOOM: f32 = 42.;
/// The part of the card where loose lights float: left, top, right, foot.
const FLOAT: (f32, f32, f32, f32) = (0., 58., 560., 214.);

struct Grain {
    /// Where on the drawn outline it starts.
    start: (f32, f32),
    /// Its place along the loop, off its middle line, and off its plane.
    turn: f32,
    aside: f32,
    lift: f32,
    speed: f32,
    late: f32,
    size: f32,
    light: f32,
    way: f32,
    /// It does not join the loop but floats here.
    loose: Option<(f32, f32)>,
}

pub struct Swarm {
    grains: Vec<Grain>,
}

/// The loop at angle `turn`, `aside` and `lift` off its line, as it hangs at
/// `t`: where, and how near (0 to 1).
fn on_loop(turn: f32, aside: f32, lift: f32, t: f32) -> ((f32, f32), f32) {
    let (s, c) = turn.sin_cos();
    let d = 1. + s * s;
    let wide = 3.5 + 6. * c.abs();
    let x = REACH * c / d + aside * wide * 0.6;
    let y = REACH * 1.1 * s * c / d + aside * wide;
    let z = 34. * s + lift * 10.;
    let (sa, ca) = (0.2 * (t * 0.7).sin()).sin_cos();
    let (x, z) = (x * ca + z * sa, z * ca - x * sa);
    let near = 620. / (620. - z);
    ((MIDDLE.0 + x * near, MIDDLE.1 + y * near), clamp01((z + 44.) / 88.))
}

/// The eye during the flight: what of the card's plane it sees where.
#[derive(Debug, Clone, Copy)]
pub struct View {
    scale: f32,
    at: (f32, f32),
}

impl View {
    /// At `f` of the flight to an app window whose middle is at `to` and
    /// that is `wide` units wide.
    pub fn new(f: f32, to: (f32, f32), wide: f32) -> Self {
        // A short step back first.
        let dip = 1. - 0.1 * (PI * clamp01(f / 0.22)).sin();
        let zoom = ZOOM * (wide / 1360.).max(1.);
        let scale = dip * (zoom.ln() * clamp01((f - 0.1) / 0.9).powf(1.35)).exp();
        let pan = smooth(0.08, 0.5, f);
        Self { scale, at: (mix(HOLE.0, to.0, pan), mix(HOLE.1, to.1, pan)) }
    }

    fn see(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.at.0 + (x - HOLE.0) * self.scale, self.at.1 + (y - HOLE.1) * self.scale)
    }
}

/// The loop's own line as `view` sees it at `t`: a closed row of points
/// that crosses itself, round two holes.
pub fn outline(t: f32, view: &View) -> Vec<(f32, f32)> {
    (0..=360).map(|i| view.see(on_loop(i as f32 / 360. * TAU, 0., 0., t).0)).collect()
}

/// The loop's bright edge during the flight, on the picture of `k` pixels a
/// unit whose card corner is at `corner`.
pub fn edge(line: &[(f32, f32)], f: f32, view: &View, k: f32, corner: (f32, f32)) -> Vec<Light> {
    let place = |p: (f32, f32)| (corner.0 + p.0 * k, corner.1 + p.1 * k);
    let strength = smooth(0.06, 0.3, f) * left(f);
    let wide = k * view.scale.powf(0.55);
    let mut out = Vec::with_capacity(line.len() * 2);
    for pair in line.windows(2) {
        let (from, to) = (place(pair[0]), place(pair[1]));
        out.push(Light { from, to, half: 3.4 * wide, strength: strength * 0.12, kind: Kind::Glow });
        out.push(Light { from, to, half: 0.55 * wide, strength: strength * 0.6, kind: Kind::Edge });
    }
    out
}

/// How much of the lights is left at `f` of the flight.
fn left(f: f32) -> f32 {
    1. - smooth(0.72, 0.98, f)
}

impl Swarm {
    /// For a card of `w` × `h` units.
    pub fn new(w: f32, h: f32) -> Self {
        let mut seed = 7u32;
        let mut roll = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / 16_777_216.
        };
        let grains = (0..COUNT)
            .map(|_| {
                let along = roll() * 2. * (w + h);
                let start = if along < w {
                    (along, 0.)
                } else if along < w + h {
                    (w, along - w)
                } else if along < 2. * w + h {
                    (along - w - h, h)
                } else {
                    (0., along - 2. * w - h)
                };
                let mut bell = || (roll() + roll() + roll() + roll() - 2.) * 0.87;
                let (aside, lift) = (bell(), bell());
                Grain {
                    start,
                    aside,
                    lift,
                    turn: roll() * TAU,
                    speed: 0.8 + roll() * 0.4,
                    late: roll(),
                    size: 0.6 + roll() * roll() * 0.9,
                    light: 0.35 + roll() * 0.65,
                    way: roll() * TAU,
                    loose: (roll() < 0.07).then(|| {
                        (mix(FLOAT.0, FLOAT.2, roll()), mix(FLOAT.1 + 10., FLOAT.3 - 10., roll()))
                    }),
                }
            })
            .collect();
        Self { grains }
    }

    /// The lights on the card at `t`, with the steps' dots `lit` when.
    pub fn lights(&self, t: f32, lit: &[f32], k: f32, corner: (f32, f32)) -> Vec<Light> {
        let since = t - DROP;
        let laps: Vec<f32> =
            lit.iter().map(|at| (t - at - 0.1) / 0.95).filter(|l| (0. ..1.).contains(l)).collect();
        let one = |g: &Grain| {
            let (mut at, mut strength, mut size) = ((0., 0.), g.light, g.size);
            if let Some((x, y)) = g.loose {
                at.0 = x + 14. * (t * 0.5 + g.way).sin();
                at.1 = y + 10. * (t * 0.4 + g.way).cos();
                strength *= 0.2 * smooth(0., 0.8, since);
                size *= 0.8;
            } else {
                let turn = g.turn + t * 1.15 * g.speed;
                let (place, near) = on_loop(turn, g.aside, g.lift, t);
                strength *= 0.5 + 0.5 * near;
                size *= 0.75 + 0.5 * near;
                let mut bright = 0f32;
                for lap in &laps {
                    let behind = (turn - PI + lap * TAU).rem_euclid(TAU);
                    bright = bright.max((1. - behind / 0.9) * (1. - lap * 0.5));
                }
                let come = ease_out((since - g.late * 0.16) / 0.85);
                let sway = (1. - come) * come * 70.;
                at.0 = mix(g.start.0, place.0, come) + g.way.cos() * sway;
                at.1 = mix(g.start.1, place.1, come) + g.way.sin() * sway;
                strength += bright * 0.55;
                size *= 1. + bright * 0.35;
            }
            let at = (corner.0 + at.0 * k, corner.1 + at.1 * k);
            let half = size * k / 2.;
            Light { from: at, to: at, half, strength: clamp01(strength), kind: Kind::Dot }
        };
        self.grains.iter().map(one).collect()
    }

    /// The lights streaking past at `f` of the flight, `now` and a moment
    /// before (`was`).
    pub fn streaks(
        &self,
        t: f32,
        f: f32,
        (was, now): (&View, &View),
        k: f32,
        corner: (f32, f32),
    ) -> Vec<Light> {
        let (left, spin) = (left(f), 2.6 * f * f);
        let wide = now.scale.powf(0.3).min(2.2) * k / 2.;
        let one = |g: &Grain| {
            let (at, strength) = if let Some((x, y)) = g.loose {
                let at = (x + 14. * (t * 0.5 + g.way).sin(), y + 10. * (t * 0.4 + g.way).cos());
                (at, 0.2 * g.light)
            } else {
                let turn = g.turn + t * 1.15 * g.speed + spin;
                let (at, near) = on_loop(turn, g.aside * (1. + 1.2 * f), g.lift, t);
                (at, g.light * (0.5 + 0.5 * near + 0.3 * f))
            };
            let place = |p: (f32, f32)| (corner.0 + p.0 * k, corner.1 + p.1 * k);
            let (from, to) = (place(was.see(at)), place(now.see(at)));
            // The longer the streak, the thinner its light is spread.
            let long = (to.0 - from.0).hypot(to.1 - from.1) / k;
            let strength = clamp01(strength * (5. / (long + 1.)).min(1.).powf(0.45)) * left;
            Light { from, to, half: g.size * wide, strength, kind: Kind::Streak }
        };
        self.grains.iter().map(one).filter(|l| l.strength > 0.004).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lights_start_on_the_outline_and_gather_in_the_loop() {
        let swarm = Swarm::new(560., 320.);
        let joined = |t: f32| {
            let all = swarm.lights(t, &[], 1., (0., 0.));
            let pairs = all.into_iter().zip(&swarm.grains);
            pairs.filter(|(_, g)| g.loose.is_none()).map(|(l, _)| l.from).collect::<Vec<_>>()
        };
        for (x, y) in joined(DROP) {
            let away = x.min(560. - x).min(y).min(320. - y);
            assert!(away.abs() < 0.5, "{x} {y}");
        }
        for t in [DROP + 1.1, 4., 12.] {
            for (x, y) in joined(t) {
                assert!((130. ..430.).contains(&x) && (60. ..220.).contains(&y), "{t}: {x} {y}");
            }
        }
    }

    #[test]
    fn at_the_end_the_right_hole_is_larger_than_any_app_window() {
        for (w, h) in [(1360., 860.), (2560., 1400.), (3840., 2160.), (700., 500.)] {
            let to = (280., 160.);
            let line = outline(9., &View::new(1., to, w));
            // Every corner lies in one of the two holes.
            for (x, y) in [(-w, -h), (w, -h), (-w, h), (w, h)] {
                let (x, y) = (to.0 + x / 2., to.1 + y / 2.);
                let crossed = line.windows(2).filter(|p| {
                    let ((ax, ay), (bx, by)) = (p[0], p[1]);
                    (ay > y) != (by > y) && x < ax + (bx - ax) * (y - ay) / (by - ay)
                });
                assert_eq!(crossed.count() % 2, 1, "{w} {h}: {x} {y}");
            }
        }
    }
}
