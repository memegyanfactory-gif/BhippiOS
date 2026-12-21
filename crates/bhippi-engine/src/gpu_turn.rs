//! One GPU device at a time in test runs. Dozens of tests opening their own
//! device at once (the whole workspace's tests, every core busy) stalled
//! the whole test process for minutes on Windows, CPU-only tests too; two
//! at a time ran fine. So in test builds (this crate's unit tests, and any
//! build with the `gpu-test-turns` feature, which this crate's own
//! integration tests turn on) a [`GameRenderer`](crate::render::GameRenderer)
//! or [`Viewer`](crate::viewer::Viewer) holds a turn for its life. A thread
//! may hold several (a test with two renderers); a turn not given back
//! within [`WAIT`] is skipped with a note, so it never hangs a run. In the
//! app nothing waits: a turn is free.

/// A GPU turn; given back when dropped.
#[derive(Debug)]
pub struct GpuTurn {
    #[cfg(any(test, feature = "gpu-test-turns"))]
    held: bool,
}

#[cfg(not(any(test, feature = "gpu-test-turns")))]
pub fn take() -> GpuTurn {
    GpuTurn {}
}

#[cfg(any(test, feature = "gpu-test-turns"))]
pub use turns::take;

#[cfg(any(test, feature = "gpu-test-turns"))]
mod turns {
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::thread::ThreadId;
    use std::time::Duration;

    use super::GpuTurn;

    /// Longest wait for a turn.
    pub const WAIT: Duration = Duration::from_secs(180);

    /// The thread holding the GPU and how many turns it holds.
    static OWNER: Mutex<Option<(ThreadId, usize)>> = Mutex::new(None);
    static FREED: Condvar = Condvar::new();

    /// Waits for the GPU (at most [`WAIT`]).
    pub fn take() -> GpuTurn {
        let me = std::thread::current().id();
        let owner = OWNER.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut owner, timeout) = FREED
            .wait_timeout_while(owner, WAIT, |o| o.is_some_and(|(t, _)| t != me))
            .unwrap_or_else(PoisonError::into_inner);
        if timeout.timed_out() {
            eprintln!("gpu turn: still busy after {} s, going ahead", WAIT.as_secs());
            return GpuTurn { held: false };
        }
        match owner.as_mut() {
            Some((_, n)) => *n += 1,
            None => *owner = Some((me, 1)),
        }
        GpuTurn { held: true }
    }

    impl Drop for GpuTurn {
        fn drop(&mut self) {
            if !self.held {
                return;
            }
            let mut owner = OWNER.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, n)) = owner.as_mut() {
                *n -= 1;
                if *n == 0 {
                    *owner = None;
                    FREED.notify_all();
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn one_thread_at_a_time_and_a_thread_may_hold_several() {
            let first = take();
            let second = take(); // the same thread: no wait
            let (tx, rx) = std::sync::mpsc::channel();
            let other = std::thread::spawn(move || {
                let _turn = take();
                tx.send(()).unwrap();
            });
            assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "waits its turn");
            drop(first);
            assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "one turn still held");
            drop(second);
            rx.recv_timeout(Duration::from_secs(10)).expect("its turn came");
            other.join().unwrap();
        }
    }
}
