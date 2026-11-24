//! Double-tap Ctrl: two taps of Ctrl on its own, close together, with no
//! other key in between. Pure state machine; the shell feeds it.
//!
//! GPUI reports Ctrl pressed and released with nothing else in between as
//! a keystroke named `control` (the shell binds it to an action, which
//! arrives as [`Input::Tap`]); every other key press arrives as
//! [`Input::Key`] and breaks a half-done pair. Ctrl+C is a key press, and
//! GPUI sends no tap for the Ctrl around it.

use std::time::{Duration, Instant};

/// The longest gap between the end of the first tap and the end of the second.
pub const WINDOW: Duration = Duration::from_millis(350);

/// What the keyboard did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Ctrl was pressed and released on its own.
    Tap,
    /// Any other key press.
    Key,
}

#[derive(Debug, Clone, Default)]
pub struct DoubleTap {
    /// When the last lone Ctrl tap ended, if the next tap could complete a pair.
    last_tap: Option<Instant>,
}

impl DoubleTap {
    /// Feeds one input seen at `at`. True when it completes a double tap;
    /// the sequence then starts over.
    pub fn input(&mut self, input: Input, at: Instant) -> bool {
        match input {
            Input::Key => {
                self.last_tap = None;
                false
            }
            Input::Tap => match self.last_tap.take() {
                Some(first) if at.saturating_duration_since(first) <= WINDOW => true,
                _ => {
                    self.last_tap = Some(at);
                    false
                }
            },
        }
    }

    /// Forgets a half-finished pair (e.g. when the bubble closes).
    pub fn reset(&mut self) {
        self.last_tap = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn two_quick_taps_fire_once() {
        let t = Instant::now();
        let mut state = DoubleTap::default();
        assert!(!state.input(Input::Tap, t));
        assert!(state.input(Input::Tap, t + ms(200)));
        // A third tap starts a new pair rather than firing again.
        assert!(!state.input(Input::Tap, t + ms(300)));
        assert!(state.input(Input::Tap, t + ms(500)));
    }

    #[test]
    fn the_window_is_350_ms() {
        let t = Instant::now();
        let mut state = DoubleTap::default();
        state.input(Input::Tap, t);
        assert!(state.input(Input::Tap, t + ms(350)));
        let mut slow = DoubleTap::default();
        slow.input(Input::Tap, t);
        assert!(!slow.input(Input::Tap, t + ms(351)));
        // The late tap counts as the first of a new pair.
        assert!(slow.input(Input::Tap, t + ms(500)));
    }

    #[test]
    fn any_key_between_taps_breaks_the_pair() {
        let t = Instant::now();
        let mut state = DoubleTap::default();
        state.input(Input::Tap, t);
        assert!(!state.input(Input::Key, t + ms(50)));
        assert!(!state.input(Input::Tap, t + ms(100)));
        assert!(state.input(Input::Tap, t + ms(200)));
    }

    #[test]
    fn keys_alone_never_fire() {
        let t = Instant::now();
        let mut state = DoubleTap::default();
        for n in 0..5 {
            assert!(!state.input(Input::Key, t + ms(n * 10)));
        }
    }

    #[test]
    fn reset_forgets_the_first_tap() {
        let t = Instant::now();
        let mut state = DoubleTap::default();
        state.input(Input::Tap, t);
        state.reset();
        assert!(!state.input(Input::Tap, t + ms(100)));
    }

    #[test]
    fn a_clock_going_backwards_counts_as_quick() {
        let t = Instant::now() + ms(1000);
        let mut state = DoubleTap::default();
        state.input(Input::Tap, t);
        assert!(state.input(Input::Tap, t - ms(10)));
    }
}
