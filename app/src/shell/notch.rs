//! The Orchestrator's shape: a notch hanging from the top edge of the
//! screen. It grows out of nothing like a drop of liquid, changes size the
//! same way when what it shows changes, and draws back into the edge when
//! it closes. Only the maths lives here; [`super::bubble`] cuts the window
//! to the shape.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use super::orchestrator::PANEL_WIDTH;

/// The bottom corners, once there is room for them.
const RADIUS: f32 = 24.;
/// The curves by which the shape leaves the screen's edge.
pub const SHOULDER: f32 = 12.;
/// Room around the full size for the spring's overshoot.
pub const SLACK: f32 = 24.;
/// How wide the drop is when it appears. On a Mac with a camera notch it
/// starts as wide as that one, about 200 pt. [unverified: no Mac here]
const START_WIDTH: f32 = if cfg!(target_os = "macos") { 200. } else { 96. };
/// What lies under a Mac's camera notch and menu bar stays empty.
/// [unverified: no Mac here]
pub const TOP_INSET: f32 = if cfg!(target_os = "macos") { 38. } else { 0. };

/// A value pulled to its target by a damped spring.
#[derive(Debug, Clone, Copy)]
struct Spring {
    at: f32,
    speed: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    fn new(at: f32) -> Self {
        Self { at, speed: 0., stiffness: 1., damping: 1. }
    }

    /// `bounce` 1 settles without passing the target, less overshoots.
    fn tune(&mut self, stiffness: f32, bounce: f32) {
        self.stiffness = stiffness;
        self.damping = 2. * stiffness.sqrt() * bounce;
    }

    /// Moves on by `dt` seconds; false once it rests on `target`.
    fn step(&mut self, target: f32, dt: f32) -> bool {
        // Small steps: the same motion at any frame rate.
        let n = (dt * 480.).ceil().max(1.);
        let h = dt / n;
        for _ in 0..n as usize {
            self.speed += (self.stiffness * (target - self.at) - self.damping * self.speed) * h;
            self.at += self.speed * h;
        }
        let rests = (self.at - target).abs() < 0.3 && self.speed.abs() < 6.;
        if rests {
            (self.at, self.speed) = (target, 0.);
        }
        !rests
    }
}

/// What to draw this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub shoulder: f32,
    /// How much of the content shows, 0 to 1.
    pub content: f32,
}

/// The notch as it moves.
pub struct Notch {
    width: Spring,
    height: Spring,
    last: Option<Instant>,
    /// Opening or closing (content fades with the size), until it rests.
    unfolding: bool,
    open: bool,
    moving: bool,
    /// False: it changes at once (Windows' animation effects are off).
    motion: bool,
    /// The height of what is in it, as last laid out.
    pub natural: Rc<Cell<f32>>,
}

impl Notch {
    pub fn new(motion: bool) -> Self {
        Self {
            width: Spring::new(START_WIDTH),
            height: Spring::new(0.),
            last: None,
            unfolding: false,
            open: false,
            moving: false,
            motion,
            natural: Rc::new(Cell::new(0.)),
        }
    }

    /// Moves on to `now`, towards the size of its content (`open`) or to
    /// nothing. `None` once it is closed and gone.
    pub fn tick(&mut self, open: bool, now: Instant) -> Option<Shape> {
        if open != self.open {
            self.open = open;
            self.unfolding = true;
            // The first picture is the drop itself, not a jump.
            self.last = None;
        }
        let natural = self.natural.get();
        let (width, height) = if open { (PANEL_WIDTH, natural) } else { (START_WIDTH, 0.) };
        if open {
            self.width.tune(260., 0.74);
            self.height.tune(210., 0.72);
        } else {
            // In a little quicker, and without bouncing off the edge.
            self.width.tune(330., 1.);
            self.height.tune(430., 1.);
        }
        if self.motion {
            let dt = self.last.map_or(1. / 60., |t| now.saturating_duration_since(t).as_secs_f32());
            // After a pause (nothing moved) it starts gently.
            let dt = if self.moving { dt.min(1. / 20.) } else { dt.min(1. / 60.) };
            let wide = self.width.step(width, dt);
            let high = self.height.step(height, dt);
            self.moving = wide || high;
        } else {
            (self.width.at, self.height.at) = (width, height);
            (self.width.speed, self.height.speed) = (0., 0.);
            self.moving = false;
        }
        self.last = Some(now);
        if !open && self.height.at <= 1. {
            self.moving = false;
            return None;
        }
        // Measured first, then there is something to rest on.
        if !self.moving && natural > 0. {
            self.unfolding = false;
        }
        Some(self.shape(natural))
    }

    fn shape(&self, natural: f32) -> Shape {
        let height = self.height.at.max(0.);
        // Like a liquid it gets narrower while it stretches.
        let pull = (self.height.speed * 0.005).clamp(-5., 5.);
        let width = (self.width.at - if self.unfolding { 0. } else { pull }).max(0.);
        let radius = RADIUS.min(height / 2.).min(width / 2.);
        let content = if self.unfolding {
            ((height / natural.max(1.) - 0.45) / 0.5).clamp(0., 1.)
        } else {
            1.
        };
        Shape { width, height, radius, shoulder: SHOULDER.min(height - radius).max(0.), content }
    }

    /// Still on its way: another frame is needed.
    pub fn is_moving(&self) -> bool {
        self.moving || (self.open && self.natural.get() <= 0.)
    }
}

impl Shape {
    /// The outline from the top left, down, round and up to the top right,
    /// `inset` inside, with the middle of the top edge at `(middle, 0)`.
    pub fn outline(&self, middle: f32, inset: f32) -> Vec<(f32, f32)> {
        const STEPS: usize = 12;
        let turn = |i: usize| i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
        let half = (self.width / 2. - inset).max(0.);
        let bottom = (self.height - inset).max(0.);
        let (s, r) = (self.shoulder, (self.radius - inset).max(0.));
        let mut left = Vec::with_capacity(2 * STEPS + 2);
        for i in 0..=STEPS {
            // A quarter round a centre outside: the shoulder.
            let (sin, cos) = turn(i).sin_cos();
            left.push((-half - s + s * sin, s - s * cos));
        }
        for i in 0..=STEPS {
            let (sin, cos) = turn(i).sin_cos();
            left.push((-half + r - r * cos, bottom - r + r * sin));
        }
        let right: Vec<_> = left.iter().rev().map(|(x, y)| (-x, *y)).collect();
        left.into_iter().chain(right).map(|(x, y)| (middle + x, y)).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Runs `notch` at 60 fps until it rests; every shape on the way.
    fn run(notch: &mut Notch, open: bool, now: &mut Instant) -> Vec<Shape> {
        let mut shapes = Vec::new();
        for _ in 0..600 {
            *now += Duration::from_micros(16_667);
            match notch.tick(open, *now) {
                Some(shape) => shapes.push(shape),
                None => break,
            }
            if !notch.is_moving() {
                break;
            }
        }
        shapes
    }

    #[test]
    fn it_grows_from_nothing_overshoots_a_little_and_rests() {
        let (mut notch, mut now) = (Notch::new(true), Instant::now());
        notch.natural.set(48.);
        let shapes = run(&mut notch, true, &mut now);
        assert!(shapes[0].height < 6. && shapes[0].width < 130., "{:?}", shapes[0]);
        assert_eq!(shapes[0].content, 0.);
        let last = *shapes.last().unwrap();
        assert_eq!((last.width, last.height, last.content), (PANEL_WIDTH, 48., 1.));
        let most = |f: fn(&Shape) -> f32| shapes.iter().map(f).fold(0., f32::max);
        assert!(most(|s| s.height) > 48.5 && most(|s| s.width) > PANEL_WIDTH + 1.);
        // Under a second, and never past the window's room for it.
        assert!((15..60).contains(&shapes.len()), "{} frames", shapes.len());
        assert!(most(|s| s.width) < PANEL_WIDTH + SLACK);
        assert!(!notch.is_moving());
    }

    #[test]
    fn it_flows_to_a_new_size_and_back_into_the_edge() {
        let (mut notch, mut now) = (Notch::new(true), Instant::now());
        notch.natural.set(48.);
        run(&mut notch, true, &mut now);
        notch.natural.set(440.);
        let shapes = run(&mut notch, true, &mut now);
        // No jump, the content stays, and the overshoot fits the window.
        assert!(shapes[0].height < 80. && shapes.iter().all(|s| s.content == 1.));
        assert!(shapes.iter().all(|s| s.height < 440. + SLACK));
        assert!(shapes.iter().any(|s| s.width < PANEL_WIDTH - 2.), "it stretches");
        let shapes = run(&mut notch, false, &mut now);
        assert!(shapes.windows(2).all(|w| w[1].height <= w[0].height + 0.01), "no bounce");
        assert!(shapes.len() < 45, "{} frames", shapes.len());
        assert_eq!(notch.tick(false, now), None);
        assert!(!notch.is_moving());
    }

    #[test]
    fn without_motion_it_is_there_at_once() {
        let mut notch = Notch::new(false);
        let now = Instant::now();
        notch.natural.set(100.);
        let shape = notch.tick(true, now).unwrap();
        assert_eq!((shape.height, shape.width, shape.content), (100., PANEL_WIDTH, 1.));
        assert!(!notch.is_moving());
        assert_eq!(notch.tick(false, now), None);
    }

    #[test]
    fn the_outline_is_even_and_stays_inside() {
        let shape = Shape { width: 200., height: 80., radius: 20., shoulder: 10., content: 1. };
        let points = shape.outline(300., 0.);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 0.01;
        // It leaves the edge a shoulder outside its sides.
        assert!(near(points[0], (190., 0.)) && near(*points.last().unwrap(), (410., 0.)));
        assert!(points.iter().any(|p| near(*p, (200., 60.))), "the straight side ends");
        assert!(points.iter().any(|p| near(*p, (220., 80.))), "the bottom begins");
        for (a, b) in points.iter().zip(points.iter().rev()) {
            assert!(near(*a, (600. - b.0, b.1)), "mirrored: {a:?} {b:?}");
        }
        assert!(points.iter().all(|p| (0. ..=80.01).contains(&p.1)));
        // A drop too small for its curves has no knots in it.
        let drop = Notch::new(true).tick(true, Instant::now()).unwrap();
        assert!(drop.radius <= drop.height / 2. && drop.shoulder <= drop.height);
    }
}
