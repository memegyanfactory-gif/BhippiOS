//! Whether anybody sees what plays. A pane that was closed or covered is not
//! painted any more; what plays in it stops then.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// So long something new may wait until it is painted,
const HIDDEN: Duration = Duration::from_millis(500);
/// and so many new things may: a window that was busy paints them late, but
/// it does.
const MANY: u32 = 8;

/// Copies of it know the same.
#[derive(Clone)]
pub(crate) struct Eyes(Rc<Cell<Seen>>);

#[derive(Clone, Copy)]
struct Seen {
    painted: Instant,
    /// So much is new since then, the first of it from this moment on.
    new: u32,
    since: Option<Instant>,
}

impl Eyes {
    pub fn new() -> Self {
        Self(Rc::new(Cell::new(Seen { painted: Instant::now(), new: 0, since: None })))
    }

    /// It is painted in this moment.
    pub fn see(&self) {
        self.0.set(Seen { painted: Instant::now(), new: 0, since: None });
    }

    /// Something new will be painted with the next picture of the screen.
    /// True: that has not happened for a while, so nobody sees it. `active`:
    /// the window is in use. One that is not may be anywhere.
    pub fn miss(&self, active: bool) -> bool {
        let mut seen = self.0.get();
        let since = seen.since.unwrap_or_else(Instant::now);
        (seen.new, seen.since) = if active { (seen.new + 1, Some(since)) } else { (0, None) };
        self.0.set(seen);
        seen.new >= MANY && since.elapsed() > HIDDEN
    }

    /// So long it was not painted.
    pub fn away(&self) -> Duration {
        self.0.get().painted.elapsed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something new, and so long nothing was painted.
    fn after(eyes: &Eyes, long: u64, active: bool) -> bool {
        let mut seen = eyes.0.get();
        let past = Duration::from_millis(long);
        seen.since = seen.since.and_then(|s| s.checked_sub(past));
        eyes.0.set(seen);
        eyes.miss(active)
    }

    #[test]
    fn a_film_that_opens_slowly_still_plays() {
        let eyes = Eyes::new();
        // Nothing is painted while nothing is new, however long that takes.
        assert!(!after(&eyes, 5_000, true));
        // The first news come together, and the window was busy.
        assert!(!after(&eyes, 900, true));
        eyes.see();
        assert!((0..20).all(|_| !after(&eyes, 20, true)));
    }

    #[test]
    fn what_nobody_sees_stops() {
        let eyes = Eyes::new();
        let news: Vec<bool> = (0..20).map(|_| after(&eyes, 33, true)).collect();
        let first = news.iter().position(|n| *n);
        assert!(first.is_some_and(|n| (14..18).contains(&n)), "{first:?}");
        // In a window that is not in use nobody knows, and it begins anew
        // when somebody comes back.
        assert!(!after(&eyes, 5_000, false) && !after(&eyes, 5_000, true));
    }
}
