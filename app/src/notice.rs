//! Error notices that go away by themselves.
//!
//! The window and the workspace each keep one message (`error`). It used to
//! stay until its close button was pressed, so an old problem ("no microphone
//! was found") sat on screen long after it was over. Now each message shows
//! for a few seconds, longer the more there is to read, and then leaves; the
//! close button still closes it at once.

use std::time::Duration;

use gpui::SharedString;

/// How long a notice of `chars` characters stays: time to notice it plus
/// time to read it, within 5 to 12 seconds.
pub fn stay(chars: usize) -> Duration {
    Duration::from_millis((4000 + chars as u64 * 50).clamp(5000, 12_000))
}

/// Which message the running timer belongs to.
#[derive(Default)]
pub struct NoticeTimer {
    shown: Option<SharedString>,
    generation: u64,
}

impl NoticeTimer {
    /// Called on every draw with the message on screen. Returns
    /// `Some((generation, stay))` when a new message appeared: the caller
    /// starts a timer and, when it ends, clears the message if
    /// [`NoticeTimer::is_current`] still says so.
    pub fn track(&mut self, message: Option<&SharedString>) -> Option<(u64, Duration)> {
        if self.shown.as_ref() == message {
            return None;
        }
        self.shown = message.cloned();
        self.generation += 1;
        message.map(|m| (self.generation, stay(m.chars().count())))
    }

    /// Whether the timer started for `generation` is still the newest.
    pub fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_stays_longer_the_more_there_is_to_read() {
        assert_eq!(stay(10), Duration::from_secs(5));
        assert_eq!(stay(60), Duration::from_secs(7));
        assert_eq!(stay(1000), Duration::from_secs(12));
    }

    #[test]
    fn a_timer_only_closes_the_message_it_was_started_for() {
        let mut timer = NoticeTimer::default();
        assert_eq!(timer.track(None), None);
        let first: SharedString = "no microphone was found".into();
        let (generation, _) = timer.track(Some(&first)).expect("a new message starts a timer");
        // Drawn again with the same message: no second timer.
        assert_eq!(timer.track(Some(&first)), None);
        assert!(timer.is_current(generation));
        // Another message replaced it: the first timer must not close this one.
        let second: SharedString = "Could not save notes.txt".into();
        let (later, _) = timer.track(Some(&second)).expect("a new message starts a timer");
        assert!(!timer.is_current(generation) && timer.is_current(later));
        // Closed by hand, then the same text shown again: it gets its own time.
        assert_eq!(timer.track(None), None);
        assert!(timer.track(Some(&second)).is_some());
    }
}
