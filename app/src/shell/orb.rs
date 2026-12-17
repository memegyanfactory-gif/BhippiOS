//! The Orchestrator's orb: a small globe of dots, turning in space. What it
//! does says what is going on: it breathes while nothing happens, its dots
//! are pushed out by your voice, they run along a winding spiral while
//! Bhippi works, pulse while it speaks, glow amber when it needs you and
//! stand still and red after an error. One state flows into the next.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::time::Instant;

use gpui::{Bounds, IntoElement, Rgba, Styled, canvas, fill, point, px, size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Idle,
    Listening,
    Working,
    Speaking,
    NeedsYou,
    Failed,
}

const MOODS: usize = 6;
/// How fast one mood gives way to another: most of it in this many seconds.
const BLEND: f32 = 0.22;
/// Sound levels that lie round the globe, from its middle to its poles.
const BANDS: usize = 8;
/// The golden angle: dots laid by it cover the globe evenly.
const GOLDEN: f32 = 2.399_963;

/// One dot as seen: its place in a circle of radius 1, how near it is
/// (0 to 1), and its looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub near: f32,
    pub alpha: f32,
    /// Of the dots' usual size.
    pub size: f32,
    /// How much light it catches.
    pub shine: f32,
}

/// The globe as it moves.
#[derive(Debug, Clone)]
pub struct Orb {
    mix: [f32; MOODS],
    tint: [f32; 3],
    level: f32,
    bands: [f32; BANDS],
    time: f32,
    turn: f32,
    flow: f32,
    run: f32,
    last: Option<Instant>,
}

impl Default for Orb {
    fn default() -> Self {
        let mut mix = [0.; MOODS];
        mix[Mood::Idle as usize] = 1.;
        Self {
            mix,
            tint: [0.24, 0.84, 0.47],
            level: 0.,
            bands: [0.; BANDS],
            time: 2.,
            turn: 0.6,
            flow: 0.,
            run: 0.,
            last: None,
        }
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

impl Orb {
    /// Moves on to `now` in `mood`, in its colour, with the sound heard or
    /// spoken (`level`, and the newest of `levels` last). Without `motion`
    /// it takes the mood at once and stands still. True while it needs
    /// every frame, not just a few a second.
    pub fn tick(
        &mut self,
        mood: Mood,
        tint: Rgba,
        level: f32,
        levels: &VecDeque<f32>,
        motion: bool,
        now: Instant,
    ) -> bool {
        let dt = self.last.map_or(0., |t| now.saturating_duration_since(t).as_secs_f32()).min(0.1);
        self.last = Some(now);
        let target = [tint.r, tint.g, tint.b];
        let ease = if motion { 1. - (-dt / BLEND).exp() } else { 1. };
        let mut changing = false;
        for (i, share) in self.mix.iter_mut().enumerate() {
            let to = if i == mood as usize { 1. } else { 0. };
            *share += (to - *share) * ease;
            if (to - *share).abs() < 0.004 {
                *share = to;
            }
            changing |= *share != to;
        }
        for (c, to) in self.tint.iter_mut().zip(target) {
            *c += (to - *c) * ease;
        }
        if !motion {
            (self.level, self.bands) = (0., [0.; BANDS]);
            return false;
        }
        // Up with the sound, down a little slower.
        let follow = |at: &mut f32, to: f32| {
            let quick = if to > *at { 0.05 } else { 0.16 };
            *at += (to - *at) * (1. - (-dt / quick).exp());
        };
        follow(&mut self.level, level.clamp(0., 1.));
        let heard = self.mix[Mood::Listening as usize] > 0.;
        for (band, at) in self.bands.iter_mut().enumerate() {
            // The newest sound is at the middle and runs out to the poles.
            let back = band * 2 + 1;
            let to = levels.len().checked_sub(back).and_then(|i| levels.get(i)).copied();
            follow(at, if heard { to.unwrap_or(0.).clamp(0., 1.) } else { 0. });
        }
        let m = |mood: Mood| self.mix[mood as usize];
        let speed = 0.30 * m(Mood::Idle)
            + 0.50 * m(Mood::Listening)
            + 0.85 * m(Mood::Working)
            + 0.55 * m(Mood::Speaking)
            + 0.25 * m(Mood::NeedsYou);
        let alive = 1. - m(Mood::Failed);
        let working = m(Mood::Working);
        self.time += dt * alive;
        self.turn = (self.turn + dt * speed) % TAU;
        self.flow = (self.flow + dt * 0.10 * working) % 1.;
        self.run = (self.run + dt * 0.45 * working) % 1.;
        changing || !matches!(mood, Mood::Idle | Mood::NeedsYou | Mood::Failed)
    }

    /// `n` dots, the farthest first.
    pub fn dots(&self, n: usize) -> Vec<Dot> {
        let m = |mood: Mood| self.mix[mood as usize];
        let t = self.time;
        let spiral = smooth(m(Mood::Working));
        let turns = 2.9 + 0.9 * (t * 0.7).sin();
        let (tilt_sin, tilt_cos) = (0.42 + 0.12 * (t * 0.5).sin()).sin_cos();
        let breath = (t * 1.5).sin();
        let mut dots: Vec<Dot> = (0..n)
            .map(|i| {
                let y = 1. - 2. * (i as f32 + 0.5) / n as f32;
                let (sin, cos) = (i as f32 * GOLDEN + self.turn).sin_cos();
                let ring = (1. - y * y).sqrt();
                let globe = [ring * cos, y, ring * sin];
                // The same dot on one of two arms that wind from pole to pole.
                let along = ((i / 2 * 2 + 1) as f32 / n as f32 + self.flow) % 1.;
                let y = 0.98 * (0.62 * (1. - 2. * along) + 0.38 * (PI * along).cos());
                let ring = (1. - y * y).sqrt();
                let (sin, cos) = (TAU * turns * along + (i % 2) as f32 * PI + self.turn).sin_cos();
                let wound = [ring * cos, y, ring * sin];
                let mut p: [f32; 3] =
                    std::array::from_fn(|k| globe[k] + (wound[k] - globe[k]) * spiral);
                let length = p.iter().map(|c| c * c).sum::<f32>().sqrt().max(1e-3);
                p = p.map(|c| c / length);
                let band = self.bands[((p[1].abs() * BANDS as f32) as usize).min(BANDS - 1)];
                let wave = (p[1] * 7. - t * 9.).sin();
                let radius = (0.80 + 0.02 * breath) * m(Mood::Idle)
                    + (0.70 + 0.30 * band) * m(Mood::Listening)
                    + (0.86 + 0.02 * breath) * m(Mood::Working)
                    + (0.74 + 0.20 * self.level + 0.06 * self.level * wave) * m(Mood::Speaking)
                    + (0.80 + 0.05 * (t * 2.2).sin()) * m(Mood::NeedsYou)
                    + 0.74 * m(Mood::Failed);
                let [x, y, z] = p.map(|c| c * radius.min(1.));
                let (y, z) = (y * tilt_cos - z * tilt_sin, y * tilt_sin + z * tilt_cos);
                let near = (z + 1.) / 2.;
                // Light from the top left, and a glint along the spiral.
                let light = (-0.45 * x + 0.55 * y + 0.7 * z).max(0.).powi(2);
                let glint = ((along - self.run + 1.) % 1.).powi(5) * spiral;
                let shine = (0.75 * light / radius.max(0.1).powi(2) + 0.9 * glint).min(1.);
                // Dots come and go at the spiral's ends.
                let shown = 1. - spiral * (1. - smooth(ring / 0.35));
                let alpha = (0.10 + 0.62 * near.powf(1.8) + 0.34 * shine).min(1.) * shown;
                // Nearer is larger and farther out; 1.026 keeps the widest inside.
                let scale = 1. / (1. - 0.22 * z) / 1.026;
                Dot {
                    x: x * scale,
                    y: -y * scale,
                    near,
                    alpha,
                    size: 0.50 + 0.62 * near + 0.22 * shine,
                    shine,
                }
            })
            .collect();
        dots.sort_by(|a, b| a.near.total_cmp(&b.near));
        dots
    }

    /// The orb, `diameter` wide, on a `light` or dark ground.
    pub fn draw(&self, diameter: f32, light: bool) -> impl IntoElement + use<> {
        // Few on the small one, so it stays clear.
        let n = if diameter < 44. { 84 } else { 120 };
        let dots = self.dots(n);
        let radius = diameter / 2.;
        let unit = (diameter * 0.028).max(0.9);
        let glow = 0.012 + 0.016 * self.level;
        let lift = if light { 0.2 } else { 0.72 };
        let [r, g, b] = self.tint;
        // On white the dots need more body.
        let body = if light { 1.35 } else { 1. };
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let middle = bounds.center();
                let mut disc = |x: f32, y: f32, r: f32, color: Rgba| {
                    let corner = middle + point(px(x - r), px(y - r));
                    let bounds = Bounds { origin: corner, size: size(px(2. * r), px(2. * r)) };
                    window.paint_quad(fill(bounds, color).corner_radii(px(r)));
                };
                for k in 0..10 {
                    disc(0., 0., radius * (1. - 0.085 * k as f32), Rgba { r, g, b, a: glow });
                }
                for dot in dots {
                    let r_dot = unit * dot.size;
                    let reach = radius - r_dot - 0.5;
                    let up = |c: f32| c + (1. - c) * lift * dot.shine;
                    let a = (dot.alpha * body).min(1.);
                    let color = Rgba { r: up(r), g: up(g), b: up(b), a };
                    disc(dot.x * reach, dot.y * reach, r_dot, color);
                }
            },
        )
        .size(px(diameter))
        .flex_none()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const ALL: [Mood; MOODS] =
        [Mood::Idle, Mood::Listening, Mood::Working, Mood::Speaking, Mood::NeedsYou, Mood::Failed];
    const GREEN: Rgba = Rgba { r: 0.24, g: 0.84, b: 0.47, a: 1. };

    fn run(orb: &mut Orb, mood: Mood, level: f32, seconds: f32, now: &mut Instant) -> bool {
        let levels = VecDeque::from(vec![level; 24]);
        let mut busy = true;
        for _ in 0..(seconds * 60.) as usize {
            *now += Duration::from_micros(16_667);
            busy = orb.tick(mood, GREEN, level, &levels, true, *now);
        }
        busy
    }

    #[test]
    fn every_dot_stays_inside_its_circle_at_any_level() {
        for mood in ALL {
            for level in [0., 0.5, 1., 9.] {
                let (mut orb, mut now) = (Orb::default(), Instant::now());
                for _ in 0..12 {
                    run(&mut orb, mood, level, 0.4, &mut now);
                    for d in orb.dots(120) {
                        assert!(d.x.hypot(d.y) <= 1.001, "{mood:?} at {level}: {d:?}");
                        assert!((0. ..=1.).contains(&d.alpha) && (0. ..=1.).contains(&d.near));
                        assert!(d.size > 0.4 && d.size < 1.4);
                    }
                }
            }
        }
    }

    #[test]
    fn dots_cover_the_globe_evenly_and_the_nearest_come_last() {
        let dots = Orb::default().dots(100);
        assert_eq!(dots.len(), 100);
        assert!(dots.windows(2).all(|w| w[0].near <= w[1].near));
        let left = dots.iter().filter(|d| d.x < 0.).count();
        let top = dots.iter().filter(|d| d.y < 0.).count();
        assert!((40..=60).contains(&left) && (40..=60).contains(&top), "{left} {top}");
        // Near ones are larger and clearer.
        assert!(dots[99].size > dots[0].size && dots[99].alpha > dots[0].alpha);
    }

    #[test]
    fn moods_flow_into_each_other() {
        let (mut orb, mut now) = (Orb::default(), Instant::now());
        run(&mut orb, Mood::Idle, 0., 1., &mut now);
        for mood in ALL.into_iter().chain([Mood::Working, Mood::Idle]) {
            for _ in 0..60 {
                let before = orb.mix;
                run(&mut orb, mood, 0.6, 0.02, &mut now);
                let sum: f32 = orb.mix.iter().sum();
                assert!((sum - 1.).abs() < 0.02, "{sum}");
                let most = before.iter().zip(orb.mix).map(|(a, b)| (a - b).abs());
                assert!(most.fold(0., f32::max) < 0.1, "no jump");
            }
            run(&mut orb, mood, 0.6, 1.5, &mut now);
            assert_eq!(orb.mix[mood as usize], 1.);
        }
    }

    #[test]
    fn sound_pushes_the_dots_out_and_idle_needs_few_frames() {
        let width = |orb: &Orb| orb.dots(84).iter().map(|d| d.x.hypot(d.y)).fold(0., f32::max);
        let (mut quiet, mut loud, mut now) = (Orb::default(), Orb::default(), Instant::now());
        assert!(run(&mut quiet, Mood::Listening, 0., 2., &mut now));
        assert!(run(&mut loud, Mood::Listening, 1., 2., &mut now));
        assert!(width(&loud) > width(&quiet) + 0.2);
        assert!(!run(&mut quiet, Mood::Idle, 0., 2., &mut now));
        // An error stands still.
        run(&mut quiet, Mood::Failed, 0., 3., &mut now);
        let before = quiet.dots(20);
        assert!(!run(&mut quiet, Mood::Failed, 0., 1., &mut now));
        assert_eq!(before, quiet.dots(20));
    }

    #[test]
    fn without_motion_it_stands_still_in_its_state() {
        let mut orb = Orb::default();
        let now = Instant::now();
        assert!(!orb.tick(Mood::Working, GREEN, 1., &VecDeque::new(), false, now));
        let before = orb.dots(30);
        let later = now + Duration::from_secs(5);
        assert!(!orb.tick(Mood::Working, GREEN, 1., &VecDeque::new(), false, later));
        assert_eq!(before, orb.dots(30));
    }
}
