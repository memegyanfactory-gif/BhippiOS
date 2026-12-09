//! The animation sheet: every timing, curve and looping shape the app's
//! motion is built from, in one place, so things move the same way
//! everywhere and a change here changes them all.
//!
//! - [`dur`]: how long things take;
//! - easings (`ease_*`): how a one-shot change travels from 0 to 1;
//! - [`Spec`]: a named one-shot animation (a duration and a curve), read
//!   with [`Spec::at`] from the moment it started;
//! - loops ([`breathe`], [`travel`], [`orbit`]): shapes that repeat, fed
//!   with [`crate::status::loop_phase`] so everything on screen keeps step.
//!
//! All of it is plain maths on `f32` (unit-tested); nothing here draws or
//! asks for frames. Views that animate pair it with
//! [`crate::status::redraw_on_tick`], which also honours Windows'
//! "Animation effects" setting ([`crate::status::motion`]).

use std::f32::consts::{PI, TAU};
use std::time::{Duration, Instant};

/// How long things take.
pub mod dur {
    use std::time::Duration;

    /// Hover and press feedback.
    pub const FAST: Duration = Duration::from_millis(120);
    /// The default for small changes (a row fading in, a chevron).
    pub const BASE: Duration = Duration::from_millis(220);
    /// Larger moves (a card opening, a bar filling).
    pub const SLOW: Duration = Duration::from_millis(420);
    /// A check mark popping in.
    pub const POP: Duration = Duration::from_millis(380);
    /// A colour flash settling back (a task just done).
    pub const FLASH: Duration = Duration::from_millis(1100);
    /// A short notice that shows, stays and fades ("Plan updated").
    pub const NOTICE: Duration = Duration::from_millis(2800);
    /// The delay between rows that enter one after another.
    pub const STAGGER: Duration = Duration::from_millis(45);
    /// One pass of the working indicator along its branch.
    pub const WORKING: Duration = Duration::from_millis(1400);
}

/// Fast start, gentle stop: things entering.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// Gentle at both ends: things moving from one place to another.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
}

/// Very fast start, long soft landing: bars and panels.
pub fn ease_out_expo(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t >= 1. { 1. } else { 1. - 2f32.powf(-10. * t) }
}

/// Overshoots a little and settles: things popping in (ends at exactly 1,
/// peaks near 1.1).
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    const C1: f32 = 1.70158;
    const C3: f32 = C1 + 1.;
    1. + C3 * (t - 1.).powi(3) + C1 * (t - 1.).powi(2)
}

/// A soft spring: overshoots, swings back once and rests.
pub fn ease_spring(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (-6. * t).exp() * (t * 9.).cos()
}

/// A one-shot animation: how long, and along which curve.
#[derive(Clone, Copy)]
pub struct Spec {
    pub duration: Duration,
    pub ease: fn(f32) -> f32,
}

/// A row or card appearing.
pub const ENTER: Spec = Spec { duration: dur::BASE, ease: ease_out_cubic };
/// A mark popping in (a finished task's check).
pub const POP: Spec = Spec { duration: dur::POP, ease: ease_out_back };
/// A bar moving to a new value.
pub const PROGRESS: Spec = Spec { duration: dur::SLOW, ease: ease_out_expo };
/// A highlight settling back to rest (reads 1 → 0 with [`Spec::remaining`]).
pub const FLASH: Spec = Spec { duration: dur::FLASH, ease: ease_out_cubic };

impl Spec {
    /// Progress along the curve, `elapsed` after the start: 0 at the start,
    /// 1 once over (the curve may pass 1 on the way when it overshoots).
    pub fn value(&self, elapsed: Duration) -> f32 {
        let linear = elapsed.as_secs_f32() / self.duration.as_secs_f32().max(1e-3);
        (self.ease)(linear.min(1.))
    }

    /// Progress at `now` of an animation that started at `since`. A start
    /// still in the future (a staggered row) reads 0.
    pub fn at(&self, since: Instant, now: Instant) -> f32 {
        if now < since { 0. } else { self.value(now.saturating_duration_since(since)) }
    }

    /// What is left of it, 1 → 0 (for highlights that fade away).
    pub fn remaining(&self, since: Instant, now: Instant) -> f32 {
        (1. - self.at(since, now)).clamp(0., 1.)
    }

    /// Still moving at `now`: the view should ask for another frame.
    pub fn running(&self, since: Instant, now: Instant) -> bool {
        now < since + self.duration
    }
}

/// When row `index` of a staggered group starts, the group starting at `start`.
pub fn stagger(start: Instant, index: usize) -> Instant {
    start + dur::STAGGER * index.min(12) as u32
}

/// How visible a notice is, `elapsed` into its [`dur::NOTICE`]: quick in,
/// held, slow out.
pub fn notice(elapsed: Duration) -> f32 {
    let t = elapsed.as_secs_f32() / dur::NOTICE.as_secs_f32();
    if !(0. ..1.).contains(&t) {
        return 0.;
    }
    ease_out_cubic(t / 0.08).min(ease_in_out_cubic((1. - t) / 0.3))
}

/// A slow breath between `low` and 1 over one `phase` (0..1): eases at both
/// ends and never jumps.
pub fn breathe(phase: f32, low: f32) -> f32 {
    let wave = 0.5 - 0.5 * (phase.fract() * TAU).cos();
    low + (1. - low) * wave
}

/// How lit node `index` of `count` is while a light travels along them over
/// one `phase` (0..1): a soft bump that passes each node in turn, with a
/// short rest before the next pass.
pub fn travel(phase: f32, index: usize, count: usize) -> f32 {
    let count = count.max(1) as f32;
    // The light runs from a little before the first node to a little past
    // the last, so it fades in and out at the ends.
    let centre = phase.fract() * (count + 1.6) - 0.8;
    let distance = (index as f32 - centre).abs() / 1.1;
    if distance >= 1. { 0. } else { 0.5 + 0.5 * (distance * PI).cos() }
}

/// A point on a circle of radius `r` at `phase` (0..1), `(x, y)` from its centre.
pub fn orbit(phase: f32, r: f32) -> (f32, f32) {
    let angle = phase.fract() * TAU;
    (r * angle.cos(), r * angle.sin())
}

/// `a` to `b` by `t`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_start_at_zero_and_end_at_one() {
        for ease in [ease_out_cubic, ease_in_out_cubic, ease_out_expo, ease_out_back] {
            assert!(ease(0.).abs() < 1e-3);
            assert!((ease(1.) - 1.).abs() < 1e-3);
            // Out of range input is held at the ends.
            assert!(ease(-1.).abs() < 1e-3);
            assert!((ease(2.) - 1.).abs() < 1e-3);
        }
        assert!(ease_spring(0.).abs() < 1e-3);
        assert!((ease_spring(1.) - 1.).abs() < 0.01);
    }

    #[test]
    fn back_overshoots_and_the_others_do_not() {
        let peak = (0..=100).map(|i| ease_out_back(i as f32 / 100.)).fold(0., f32::max);
        assert!(peak > 1.05 && peak < 1.15);
        let peak = (0..=100).map(|i| ease_out_cubic(i as f32 / 100.)).fold(0., f32::max);
        assert!(peak <= 1.);
    }

    #[test]
    fn a_spec_reads_zero_before_its_start_and_one_after_its_end() {
        let start = Instant::now();
        assert_eq!(ENTER.at(start + Duration::from_secs(1), start), 0.);
        assert!((ENTER.at(start, start + Duration::from_secs(1)) - 1.).abs() < 1e-6);
        assert!(ENTER.running(start, start + dur::BASE / 2));
        assert!(!ENTER.running(start, start + dur::BASE * 2));
        assert!((FLASH.remaining(start, start) - 1.).abs() < 1e-6);
        assert_eq!(FLASH.remaining(start, start + dur::FLASH * 2), 0.);
    }

    #[test]
    fn the_travelling_light_passes_each_node_in_turn() {
        let lit = |phase: f32| {
            (0..3)
                .map(|i| travel(phase, i, 3))
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        };
        assert_eq!(lit(0.2), Some(0));
        assert_eq!(lit(0.4), Some(1));
        assert_eq!(lit(0.6), Some(2));
        // The rest between passes: nothing is lit.
        assert!((0..3).all(|i| travel(0.99, i, 3) < 0.05));
    }

    #[test]
    fn a_notice_fades_in_holds_and_fades_out() {
        assert_eq!(notice(Duration::ZERO), 0.);
        assert!(notice(dur::NOTICE / 2) > 0.99);
        assert!(notice(dur::NOTICE * 9 / 10) < 0.5);
        assert_eq!(notice(dur::NOTICE * 2), 0.);
    }

    #[test]
    fn breathing_stays_between_its_low_and_one() {
        for i in 0..50 {
            let v = breathe(i as f32 / 50., 0.3);
            assert!((0.3..=1.).contains(&v));
        }
        assert!((breathe(0.5, 0.3) - 1.).abs() < 1e-6);
    }
}
