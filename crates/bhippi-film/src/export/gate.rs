//! Stops an export, lets it wait, and makes it quiet, while it runs.

use std::cell::Cell;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Whoever waits looks so often whether it was stopped.
pub const LOOK: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Gate {
    state: Mutex<State>,
    bell: Condvar,
}

#[derive(Debug, Clone, Copy, Default)]
struct State {
    stopped: bool,
    paused: bool,
    quiet: bool,
}

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

impl Gate {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, to: impl FnOnce(&mut State)) {
        to(&mut self.state());
        self.bell.notify_all();
    }

    /// For good.
    pub fn stop(&self) {
        self.change(|s| s.stopped = true);
    }

    pub fn pause(&self, on: bool) {
        self.change(|s| s.paused = on);
    }

    /// One picture at a time, behind everything else that runs here.
    pub fn quiet(&self, on: bool) {
        self.change(|s| s.quiet = on);
    }

    pub fn is_quiet(&self) -> bool {
        self.state().quiet
    }

    pub fn stopped(&self) -> bool {
        self.state().stopped
    }

    pub fn paused(&self) -> bool {
        self.state().paused
    }

    /// Lets this thread on, sooner or later. `i` says which one of those that
    /// do the same it is: in quiet only the first goes on. False: stopped.
    pub fn pass(&self, i: usize) -> bool {
        let mut s = self.state();
        while !s.stopped && (s.paused || (s.quiet && i > 0)) {
            s = self.bell.wait_timeout(s, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
        let (go, quiet) = (!s.stopped, s.quiet);
        drop(s);
        if QUIET.replace(quiet) != quiet {
            behind(quiet);
        }
        go
    }
}

/// Puts this thread behind all others, or back in its place.
#[cfg(windows)]
fn behind(on: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_PRIORITY_NORMAL,
    };
    let to = if on { THREAD_PRIORITY_IDLE } else { THREAD_PRIORITY_NORMAL };
    // SAFETY: this thread's own handle.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), to) };
}

#[cfg(not(windows))]
fn behind(_: bool) {}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn it_waits_goes_on_and_stops() {
        let (gate, count) = (Gate::default(), [AtomicU32::new(0), AtomicU32::new(0)]);
        let now = || [0, 1].map(|i| count[i].load(Ordering::Relaxed));
        let nap = || std::thread::sleep(Duration::from_millis(60));
        // On a busy PC a thread behind all others gets its turn late.
        let soon = |what: &str, f: &dyn Fn() -> bool| {
            let began = std::time::Instant::now();
            while !f() {
                assert!(began.elapsed() < Duration::from_secs(30), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        /// Without it a check that fails would leave the others waiting.
        struct Stops<'a>(&'a Gate);
        impl Drop for Stops<'_> {
            fn drop(&mut self) {
                self.0.stop();
            }
        }
        std::thread::scope(|s| {
            let _stops = Stops(&gate);
            for (i, count) in count.iter().enumerate() {
                let gate = &gate;
                s.spawn(move || {
                    while gate.pass(i) {
                        count.fetch_add(1, Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(1));
                    }
                });
            }
            soon("both go on", &|| now().iter().all(|n| *n > 0));
            gate.pause(true);
            nap();
            let before = now();
            nap();
            assert_eq!(now(), before, "nobody goes on");
            gate.quiet(true);
            gate.pause(false);
            soon("one goes on", &|| now()[0] > before[0]);
            nap();
            let quiet = now();
            assert!(quiet[1] <= before[1] + 1, "the other waits");
            gate.quiet(false);
            soon("the other goes on again", &|| now()[1] > quiet[1]);
        });
        assert!(gate.stopped() && !gate.pass(0));
    }
}
