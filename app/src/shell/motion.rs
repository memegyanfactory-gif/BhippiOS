//! A show/hide transition that can reverse mid-way, for the Orchestrator
//! bubble and Settings. Pure maths, so it is unit-tested; the shell asks for
//! a new frame only while something moves.

use std::time::{Duration, Instant};

/// Fast start, gentle stop: entering things.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// Something that is shown or hidden with an eased transition, and that
/// turns around smoothly when toggled half-way.
#[derive(Debug, Clone)]
pub struct Presence {
    shown: bool,
    /// Linear progress (0 hidden … 1 shown) when the current transition began.
    from: f32,
    since: Option<Instant>,
    enter: Duration,
    leave: Duration,
}

impl Presence {
    pub fn new(shown: bool, enter: Duration, leave: Duration) -> Self {
        Self { shown, from: if shown { 1. } else { 0. }, since: None, enter, leave }
    }

    /// Starts showing or hiding from wherever the transition is now.
    pub fn set(&mut self, shown: bool, now: Instant) {
        if shown == self.shown {
            return;
        }
        self.from = self.linear(now);
        self.shown = shown;
        self.since = Some(now);
    }

    fn linear(&self, now: Instant) -> f32 {
        let Some(since) = self.since else { return if self.shown { 1. } else { 0. } };
        let elapsed = now.saturating_duration_since(since).as_secs_f32();
        if self.shown {
            (self.from + elapsed / self.enter.as_secs_f32().max(1e-3)).min(1.)
        } else {
            (self.from - elapsed / self.leave.as_secs_f32().max(1e-3)).max(0.)
        }
    }

    /// The eased amount shown, 0–1: ease-out while entering and (the same
    /// curve run backwards) ease-in while leaving, so a reversal never jumps.
    pub fn value(&self, now: Instant) -> f32 {
        ease_out_cubic(self.linear(now))
    }

    /// Still moving: the caller should ask for another frame.
    pub fn is_animating(&self, now: Instant) -> bool {
        let v = self.linear(now);
        if self.shown { v < 1. } else { v > 0. }
    }

    /// Worth rendering at all.
    pub fn is_visible(&self, now: Instant) -> bool {
        self.shown || self.linear(now) > 0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_at_zero_and_ends_at_one() {
        assert!(ease_out_cubic(0.).abs() < 1e-6);
        assert!((ease_out_cubic(1.) - 1.).abs() < 1e-6);
        // Ahead of linear.
        assert!(ease_out_cubic(0.3) > 0.3);
    }

    #[test]
    fn presence_runs_and_reverses_without_jumping() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Presence::new(false, ms(200), ms(200));
        assert!(!p.is_visible(t0));
        p.set(true, t0);
        assert!(p.is_animating(t0 + ms(100)));
        let mid = p.value(t0 + ms(100));
        assert!(mid > 0.5 && mid < 1., "ease-out is past half-way at half time: {mid}");
        assert_eq!(p.value(t0 + ms(250)), 1.);
        assert!(!p.is_animating(t0 + ms(250)));

        // Reverse half-way: the value carries on from where it was.
        let mut q = Presence::new(false, ms(200), ms(200));
        q.set(true, t0);
        let before = q.value(t0 + ms(100));
        q.set(false, t0 + ms(100));
        let after = q.value(t0 + ms(100));
        assert!((before - after).abs() < 1e-4);
        assert!(q.is_visible(t0 + ms(150)));
        assert!(!q.is_visible(t0 + ms(250)));
        assert!(Presence::new(true, ms(1), ms(1)).value(t0) == 1.);
    }
}
