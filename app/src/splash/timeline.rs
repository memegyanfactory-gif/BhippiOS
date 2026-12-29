//! The launch splash's clockwork, apart from any window: when the cursor
//! draws the box, how the start-up's steps are told, and how the loop opens
//! onto the app. Pure maths, so it is unit-tested.
//!
//! Times are seconds since the splash's first frame.

/// The cursor presses, lets go of the drawn box, and the box is a card.
pub const PRESS: f32 = 0.62;
pub const DROP: f32 = 1.18;
pub const OPEN: f32 = 1.42;
/// The cursor is off the screen again.
pub const AWAY: f32 = DROP + 0.67;
/// Not before this does the card leave, however fast the app was: the loop
/// has just formed.
const SETTLED: f32 = 2.15;
/// The flight through the loop takes this long.
pub const FLIGHT: f32 = 1.3;
/// The card has grown over the app window at this part of the flight, and
/// the app may come out under it.
pub const ASK_AT: f32 = 0.34;
/// A splash that must go at once (turned off, or no app to hand over to)
/// fades over this long.
pub const FADE: f32 = 0.20;
/// A failed start-up keeps its message up this long, then the app exits.
pub const FAILED_FOR: f32 = 9.;
/// How many steps are told.
pub const STEPS: usize = 6;

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

pub fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

pub fn ease_out(t: f32) -> f32 {
    1. - (1. - clamp01(t)).powi(4)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 { 8. * t.powi(4) } else { 1. - (2. - 2. * t).powi(4) / 2. }
}

/// Smoothstep from `a` to `b`.
pub fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = clamp01((t - a) / (b - a));
    x * x * (3. - 2. * x)
}

/// How far the box is drawn at `t`, 0 to 1.
pub fn pulled(t: f32) -> f32 {
    ease_in_out((t - PRESS - 0.06) / (DROP - PRESS - 0.06))
}

/// How much the drawn box has become the card.
pub fn opened(t: f32) -> f32 {
    smooth(DROP, OPEN, t)
}

/// Where the cursor's tip is at `t`, in card units from the card's corner,
/// on a card of `w` × `h` with the screen's right edge at `edge`.
pub fn cursor(t: f32, (w, h): (f32, f32), edge: f32) -> (f32, f32) {
    let out = edge + 30.;
    if t < PRESS {
        let a = ease_in_out(t / (PRESS - 0.06));
        let u = 1. - a;
        let x = u * u * out + 2. * u * a * w * 0.45;
        (x, u * u * h * 0.72 - 2. * u * a * h * 0.32)
    } else if t < DROP + 0.12 {
        let k = pulled(t);
        (w * k, h * k - 12. * (k * std::f32::consts::PI).sin())
    } else {
        let a = clamp01((t - DROP - 0.12) / 0.55);
        let dip = 14. * (a * std::f32::consts::PI).sin();
        (mix(w, out, a * a), h + 50. * a * a + dip)
    }
}

/// When the flight starts, for an app ready at `ready` whose last step was
/// told at `told`.
pub fn flight_from(ready: f32, told: f32) -> f32 {
    ready.max(told + 0.15).max(SETTLED)
}

/// The card's size on its way to the app window's, 0 to 1.
pub fn grown(f: f32) -> f32 {
    smooth(0.03, ASK_AT, f)
}

/// How far the app shows through the loop's holes.
pub fn shown(f: f32) -> f32 {
    smooth(ASK_AT, 0.50, f)
}

/// The whole splash's opacity, `f` seconds into leaving at once.
pub fn fade(f: f32, motion: bool) -> f32 {
    if motion { 1. - smooth(0., FADE, f) } else { f32::from(f <= 0.) }
}

/// The start-up as the splash tells it: when each step's dot was lit. Steps
/// that were done before the card opened are lit one after the other.
#[derive(Debug, Clone, Default)]
pub struct Course {
    lit: Vec<f32>,
}

impl Course {
    /// Lights what is `done` by now. `still`: nothing moves, so what is new
    /// looks as if it had long been there.
    pub fn follow(&mut self, t: f32, done: [bool; STEPS], still: bool) {
        while self.lit.len() < STEPS && done[self.lit.len()] {
            let at = if still { t - 9. } else { self.lit.last().map_or(0., |l| l + 0.08) };
            let at = if still { at } else { at.max(DROP + 0.32) };
            if at > t {
                return;
            }
            // On time, unless several were waiting.
            self.lit.push(if still { at } else { t });
        }
    }

    /// The dots lit so far, and when.
    pub fn lit(&self) -> &[f32] {
        &self.lit
    }

    pub fn finished(&self) -> Option<f32> {
        self.lit.get(STEPS - 1).copied()
    }

    /// When step `i` (or, after the last, "Ready") began to be told.
    pub fn since(&self, i: usize) -> f32 {
        if i == 0 { DROP + 0.2 } else { self.lit.get(i - 1).copied().unwrap_or(f32::MAX) }
    }

    /// How far the line is filled, 0 to 1. Nobody knows how long a step
    /// still takes, so its part fills slower and slower and never whole.
    pub fn far(&self, t: f32) -> f32 {
        let guess = |spent: f32| 0.85 * (1. - (-spent.max(0.) / 0.6).exp());
        let mut far = 0.;
        for i in 0..=self.lit.len().min(STEPS - 1) {
            let since = self.since(i);
            far += match self.lit.get(i) {
                Some(&at) => mix(guess(at - since), 1., ease_out((t - at) / 0.25)),
                None => guess(t - since),
            };
        }
        far / STEPS as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_comes_from_off_the_screen_draws_the_box_and_leaves() {
        let size = (560., 320.);
        assert!(cursor(0., size, 900.).0 > 900.);
        let (x, y) = cursor(PRESS, size, 900.);
        assert!(x.abs() < 1. && y.abs() < 1., "{x} {y}");
        let (x, y) = cursor(DROP, size, 900.);
        assert!((x - 560.).abs() < 1. && (y - 320.).abs() < 1., "{x} {y}");
        assert!(cursor(AWAY, size, 900.).0 > 900.);
        // It never jumps.
        let mut last = cursor(0., size, 900.);
        for i in 1..=(AWAY * 1000.) as usize {
            let now = cursor(i as f32 / 1000., size, 900.);
            let step = (now.0 - last.0).hypot(now.1 - last.1);
            assert!(step < 12., "{i}: {step}");
            last = now;
        }
    }

    #[test]
    fn the_flight_waits_only_for_the_loop_and_the_last_dot() {
        assert_eq!(flight_from(4., 3.), 4.);
        assert_eq!(flight_from(4., 4.), 4.15);
        // Everything ready at once: it is still over in under 4 s.
        assert!(flight_from(0.1, 1.9) + FLIGHT < 4.);
    }

    #[test]
    fn the_app_comes_out_only_when_the_card_covers_it() {
        assert_eq!((grown(0.), grown(ASK_AT)), (0., 1.));
        assert_eq!(shown(ASK_AT), 0.);
        assert_eq!(shown(1.), 1.);
    }

    #[test]
    fn dots_light_in_order_and_the_line_never_goes_back() {
        let mut course = Course::default();
        // Three were done before the card opened: none is lit before it.
        let mut done = [true, true, true, false, false, false];
        course.follow(0.5, done, false);
        assert!(course.lit().is_empty());
        let mut last = 0.;
        for i in 0..400 {
            let t = i as f32 * 0.01;
            // The fifth finishes before the fourth: it waits for it.
            done[4] = t > 2.;
            done[3] = t > 2.5;
            done[5] = t > 3.;
            course.follow(t, done, false);
            let far = course.far(t);
            assert!(far >= last - 1e-4, "{t}: {far} after {last}");
            last = far;
            if t < 2.5 {
                assert!(course.lit().len() <= 3);
            }
        }
        assert!(course.lit().windows(2).all(|w| w[1] - w[0] > 0.07), "{:?}", course.lit());
        assert!(course.finished().is_some() && last > 0.99);
    }

    #[test]
    fn without_animation_effects_it_leaves_at_once() {
        assert_eq!(fade(0., false), 1.);
        assert_eq!(fade(0.01, false), 0.);
        assert_eq!(fade(0., true), 1.);
        assert_eq!(fade(FADE, true), 0.);
        let mut course = Course::default();
        course.follow(50., [true; STEPS], true);
        assert!(course.far(50.) > 0.99);
    }
}
