//! Motion helpers for the OS layer: easing curves, a show/hide transition
//! that can reverse mid-way, and the dock's bounce. Pure maths, so it is
//! unit-tested; the shell asks for a new frame only while something moves.

use std::time::{Duration, Instant};

/// Fast start, gentle stop: entering things.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// Slow start, quick finish: leaving things.
pub fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * t
}

/// Smooth both ways.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Where `t` sits between `start` and `end`, clamped to 0–1.
pub fn progress(t: f32, start: f32, end: f32) -> f32 {
    if end <= start {
        return if t >= end { 1. } else { 0. };
    }
    ((t - start) / (end - start)).clamp(0., 1.)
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

    pub fn is_shown(&self) -> bool {
        self.shown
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

/// How long an opening icon bounces.
pub const BOUNCE_SECS: f32 = 0.8;

/// The dock bounce: two hops that lose height, as a fraction of the first
/// hop's height (0 = resting on the shelf). `t` is seconds since the click.
pub fn bounce_height(t: f32) -> f32 {
    // Two arcs of falling length and height; each is a half sine, which
    // leaves the shelf quickly and lands softly enough to read as a hop.
    const ARCS: [(f32, f32); 2] = [(0.46, 1.0), (0.34, 0.38)];
    if t <= 0. {
        return 0.;
    }
    let mut start = 0.;
    for (length, height) in ARCS {
        if t < start + length {
            let u = (t - start) / length;
            return height * (std::f32::consts::PI * u).sin();
        }
        start += length;
    }
    0.
}

/// Moves `current` towards `target` with a frame-rate independent ease
/// (exponential, time constant `tau` seconds). Returns true once settled.
pub fn approach(current: &mut f32, target: f32, dt: f32, tau: f32) -> bool {
    let k = 1. - (-dt / tau.max(1e-4)).exp();
    *current += (target - *current) * k;
    if (target - *current).abs() < 0.002 {
        *current = target;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_start_at_zero_and_end_at_one() {
        for f in [ease_out_cubic, ease_in_cubic, ease_in_out_cubic] {
            assert!(f(0.).abs() < 1e-6);
            assert!((f(1.) - 1.).abs() < 1e-6);
            assert!((0.0..=1.0).contains(&f(0.37)));
        }
        // Ease-out is ahead of linear, ease-in behind.
        assert!(ease_out_cubic(0.3) > 0.3);
        assert!(ease_in_cubic(0.3) < 0.3);
        assert_eq!(progress(5., 0., 10.), 0.5);
        assert_eq!(progress(-1., 0., 10.), 0.);
        assert_eq!(progress(11., 0., 10.), 1.);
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

    #[test]
    fn bounce_hops_twice_and_settles() {
        assert_eq!(bounce_height(0.), 0.);
        assert_eq!(bounce_height(BOUNCE_SECS + 0.01), 0.);
        let first = (0..46).map(|i| bounce_height(i as f32 / 100.)).fold(0., f32::max);
        let second = (46..80).map(|i| bounce_height(i as f32 / 100.)).fold(0., f32::max);
        assert!(first > 0.95, "first hop peaks near full height: {first}");
        assert!(second > 0.2 && second < first * 0.5, "second hop is lower: {second}");
        // Lands between the hops.
        assert!(bounce_height(0.46) < 0.02);
        assert!((0..100).all(|i| bounce_height(i as f32 / 100.) >= 0.));
    }

    #[test]
    fn approach_eases_in_and_settles() {
        let mut v = 1.;
        let settled = approach(&mut v, 2., 1. / 60., 0.08);
        assert!(!settled && v > 1. && v < 2.);
        for _ in 0..200 {
            if approach(&mut v, 2., 1. / 60., 0.08) {
                break;
            }
        }
        assert_eq!(v, 2.);
    }
}
