//! Frame pacing, as pure logic (no clocks of its own) so it can be unit tested.
//!
//! * [`FpsCap`] runs on the decode thread and thins a stream down to `max_fps` before frames
//!   are queued (so a 60 fps file at a 30 fps cap never queues the skipped frames).
//! * [`Pacer`] runs on the presenter thread and maps timestamps to wall-clock deadlines,
//!   dropping frames that are hopelessly late and re-anchoring after stalls.

use std::time::{Duration, Instant};

/// Rounding slack when comparing timestamps against the cap (MF uses 100 ns units and
/// 30000/1001 style rates, so exact equality is rare).
const CAP_EPSILON: Duration = Duration::from_millis(2);

/// Thins a stream of (monotonic) timestamps to at most `max_fps`.
#[derive(Debug)]
pub(crate) struct FpsCap {
    min_interval: Duration,
    next_allowed: Option<Duration>,
}

impl FpsCap {
    /// `max_fps` of 0 disables the cap.
    pub(crate) fn new(max_fps: u32) -> Self {
        Self {
            min_interval: if max_fps == 0 {
                Duration::ZERO
            } else {
                Duration::from_secs_f64(1.0 / f64::from(max_fps))
            },
            next_allowed: None,
        }
    }

    pub(crate) fn min_interval(&self) -> Duration {
        self.min_interval
    }

    /// True if the frame at `pts` should be kept.
    pub(crate) fn admit(&mut self, pts: Duration) -> bool {
        if self.min_interval.is_zero() {
            return true;
        }
        if let Some(next) = self.next_allowed
            && pts + CAP_EPSILON < next
        {
            return false;
        }
        let base = match self.next_allowed {
            // Keep a steady cadence, but don't let a gap make us "owe" frames.
            Some(next) if pts < next + self.min_interval => next,
            _ => pts,
        };
        self.next_allowed = Some(base + self.min_interval);
        true
    }
}

/// What to do with a frame that is due for presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    /// Too late to be useful; drop it and move on.
    DropLate,
    /// Publish the frame at this instant (sleep until then).
    ShowAt(Instant),
}

/// Maps presentation timestamps (monotonic across loops) to wall-clock deadlines.
#[derive(Debug)]
pub(crate) struct Pacer {
    /// Frames later than this past their deadline are dropped.
    late_threshold: Duration,
    /// If we are this far behind (a stall, a resume, a debugger), re-anchor instead of dropping.
    resync_threshold: Duration,
    anchor: Option<(Instant, Duration)>,
}

impl Pacer {
    /// `shown_interval` is the expected spacing of shown frames (file rate or cap, whichever
    /// is slower).
    pub(crate) fn new(shown_interval: Duration) -> Self {
        Self {
            // Allow one shown-frame interval of lateness (at least 20 ms) before dropping.
            late_threshold: shown_interval.max(Duration::from_millis(20)),
            resync_threshold: Duration::from_millis(250),
            anchor: None,
        }
    }

    /// Forget the clock: the next frame is shown immediately and becomes the new anchor.
    /// Used after pause/resume.
    pub(crate) fn reset(&mut self) {
        self.anchor = None;
    }

    pub(crate) fn decide(&mut self, pts: Duration, now: Instant) -> Decision {
        let Some((anchor_at, anchor_pts)) = self.anchor else {
            self.anchor = Some((now, pts));
            return Decision::ShowAt(now);
        };
        let Some(offset) = pts.checked_sub(anchor_pts) else {
            // Timestamps went backwards (should not happen; loops are made monotonic upstream).
            self.anchor = Some((now, pts));
            return Decision::ShowAt(now);
        };
        let deadline = anchor_at + offset;
        if now > deadline + self.resync_threshold {
            self.anchor = Some((now, pts));
            return Decision::ShowAt(now);
        }
        if now > deadline + self.late_threshold {
            return Decision::DropLate;
        }
        Decision::ShowAt(deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F30: Duration = Duration::from_nanos(33_333_333);

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn first_frame_shows_now_then_follows_pts() {
        let t0 = Instant::now();
        let mut p = Pacer::new(F30);
        assert_eq!(p.decide(Duration::ZERO, t0), Decision::ShowAt(t0));
        // Decoded early: wait for its deadline.
        assert_eq!(p.decide(F30, t0 + ms(5)), Decision::ShowAt(t0 + F30));
        assert_eq!(p.decide(F30 * 2, t0 + ms(40)), Decision::ShowAt(t0 + F30 * 2));
    }

    #[test]
    fn cap_halves_a_60fps_stream() {
        let f60 = Duration::from_nanos(16_666_667);
        let mut cap = FpsCap::new(30);
        let kept = (0..60u32).filter(|i| cap.admit(f60 * *i)).count();
        assert_eq!(kept, 30);
    }

    #[test]
    fn cap_does_not_skip_29_97_or_30() {
        for interval in [F30, Duration::from_nanos(33_366_667)] {
            let mut cap = FpsCap::new(30);
            assert!((0..90u32).all(|i| cap.admit(interval * i)));
        }
    }

    #[test]
    fn cap_zero_keeps_everything_and_24_from_60() {
        let f60 = Duration::from_nanos(16_666_667);
        let mut none = FpsCap::new(0);
        assert!((0..60u32).all(|i| none.admit(f60 * i)));
        let mut c24 = FpsCap::new(24);
        let kept = (0..600u32).filter(|i| c24.admit(f60 * *i)).count();
        // 10 s of 60 fps capped to 24 fps: 240 frames, give or take cadence rounding.
        assert!((235..=245).contains(&kept), "{kept}");
    }

    #[test]
    fn late_frames_are_dropped() {
        let t0 = Instant::now();
        let mut p = Pacer::new(F30);
        p.decide(Duration::ZERO, t0);
        // Frame 1 is due at 33 ms; arriving at 100 ms is > one interval late.
        assert_eq!(p.decide(F30, t0 + ms(100)), Decision::DropLate);
        // Slightly late (within threshold) is still shown, at its (past) deadline.
        assert_eq!(p.decide(F30 * 3, t0 + ms(110)), Decision::ShowAt(t0 + F30 * 3));
    }

    #[test]
    fn long_stall_resyncs_instead_of_dropping_forever() {
        let t0 = Instant::now();
        let mut p = Pacer::new(F30);
        p.decide(Duration::ZERO, t0);
        let later = t0 + Duration::from_secs(2);
        assert_eq!(p.decide(F30, later), Decision::ShowAt(later));
        assert_eq!(p.decide(F30 * 2, later + ms(1)), Decision::ShowAt(later + F30));
    }

    #[test]
    fn reset_reanchors() {
        let t0 = Instant::now();
        let mut p = Pacer::new(F30);
        p.decide(Duration::ZERO, t0);
        p.reset();
        let t1 = t0 + Duration::from_secs(10);
        assert_eq!(p.decide(F30 * 5, t1), Decision::ShowAt(t1));
    }
}
