//! Double-tap Ctrl while another app is in front (Settings › Orchestrator ›
//! Double-tap Ctrl: Everywhere). A low-level keyboard hook (`WH_KEYBOARD_LL`)
//! on its own thread looks only at whether a key event is Ctrl going down or
//! up, or some other key going down; it never records which other key it
//! was, and nothing is logged or stored. Injected input (Bhippi's own typing
//! and clicks, other apps' automation) is ignored. The hook is removed when
//! the setting is turned off or Bhippi quits ([`GlobalCtrl`] dropped).
//!
//! [`CtrlTracker`] is the pure part: it turns those edges into lone Ctrl taps
//! and feeds them to the same [`DoubleTap`] the in-app path uses.

use std::time::{Duration, Instant};

use super::double_tap::{DoubleTap, Input};

/// A Ctrl press held longer than this is not a tap (Ctrl held for a shortcut).
pub const MAX_HOLD: Duration = Duration::from_millis(500);

/// What the hook reports: all it looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    CtrlDown,
    CtrlUp,
    /// Any other key went down (which one is not looked at).
    OtherDown,
}

/// Lone Ctrl taps from key edges, then double taps from those.
#[derive(Debug, Clone, Default)]
pub struct CtrlTracker {
    /// When Ctrl went down, while it is held.
    down_at: Option<Instant>,
    /// Another key went down while Ctrl was held (Ctrl+C is not a tap).
    combined: bool,
    taps: DoubleTap,
}

impl CtrlTracker {
    /// Feeds one edge seen at `at`; true when it completes a double tap.
    pub fn edge(&mut self, edge: Edge, at: Instant) -> bool {
        match edge {
            // Held Ctrl repeats its key-down; only the first one counts.
            Edge::CtrlDown => {
                if self.down_at.is_none() {
                    self.down_at = Some(at);
                    self.combined = false;
                }
                false
            }
            Edge::OtherDown => {
                if self.down_at.is_some() {
                    self.combined = true;
                }
                self.taps.input(Input::Key, at)
            }
            Edge::CtrlUp => {
                let Some(down) = self.down_at.take() else { return false };
                let lone = !self.combined && at.saturating_duration_since(down) <= MAX_HOLD;
                if lone { self.taps.input(Input::Tap, at) } else { self.taps.input(Input::Key, at) }
            }
        }
    }
}

/// The installed hook; dropping it removes the hook and ends its thread.
pub struct GlobalCtrl {
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl GlobalCtrl {
    /// Installs the hook. Each double tap sends `()` on `fired`.
    pub fn install(fired: async_channel::Sender<()>) -> Result<Self, String> {
        imp::install(fired)
    }
}

impl Drop for GlobalCtrl {
    fn drop(&mut self) {
        #[cfg(windows)]
        imp::uninstall(self);
    }
}

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::time::Instant;

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LCONTROL, VK_RCONTROL};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
        PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    use super::{CtrlTracker, Edge, GlobalCtrl};

    thread_local! {
        /// The hook thread's state: the callback has no user data.
        static STATE: RefCell<Option<(CtrlTracker, async_channel::Sender<()>)>> =
            const { RefCell::new(None) };
    }

    /// Runs on the hook thread for every key event in the session. Kept
    /// short: Windows drops hooks that take too long.
    unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
            let ctrl = [VK_LCONTROL.0, VK_RCONTROL.0, VK_CONTROL.0]
                .contains(&u16::try_from(info.vkCode).unwrap_or(0));
            let message = u32::try_from(wparam.0).unwrap_or(0);
            let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let up = message == WM_KEYUP || message == WM_SYSKEYUP;
            let edge = match (ctrl, down, up) {
                (true, true, _) => Some(Edge::CtrlDown),
                (true, _, true) => Some(Edge::CtrlUp),
                (false, true, _) => Some(Edge::OtherDown),
                _ => None,
            };
            if let Some(edge) = edge.filter(|_| !injected) {
                STATE.with(|state| {
                    if let Some((tracker, fired)) = state.borrow_mut().as_mut()
                        && tracker.edge(edge, Instant::now())
                    {
                        let _ = fired.try_send(());
                    }
                });
            }
        }
        // The key always goes on to the app it was meant for.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    pub(super) fn install(fired: async_channel::Sender<()>) -> Result<GlobalCtrl, String> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("bhippi-ctrl-hook".into())
            .spawn(move || {
                STATE.with(|state| *state.borrow_mut() = Some((CtrlTracker::default(), fired)));
                // SAFETY: plain Win32 calls; the hook procedure lives as long as the process.
                let installed = unsafe {
                    let module = GetModuleHandleW(None).ok();
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module.map(Into::into), 0)
                };
                let hook = match installed {
                    Ok(hook) => hook,
                    Err(err) => {
                        let _ = ready_tx.send(Err(err.message().to_string()));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(unsafe { GetCurrentThreadId() }));
                // Low-level hooks are called through this thread's message loop.
                let mut msg = MSG::default();
                // SAFETY: a standard message loop on the thread that owns the hook.
                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(hook);
                }
                STATE.with(|state| *state.borrow_mut() = None);
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(GlobalCtrl { thread_id, thread: Some(thread) }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(format!("The keyboard hook could not be installed: {err}"))
            }
            Err(_) => Err("The keyboard hook thread stopped.".into()),
        }
    }

    pub(super) fn uninstall(ctrl: &mut GlobalCtrl) {
        // SAFETY: asks the hook thread's message loop to end; it unhooks itself.
        unsafe {
            let _ = PostThreadMessageW(ctrl.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = ctrl.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::GlobalCtrl;

    pub(super) fn install(_: async_channel::Sender<()>) -> Result<GlobalCtrl, String> {
        Err("Double-tap Ctrl everywhere needs Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Feeds `(edge, ms)` pairs; returns the times at which a double tap fired.
    fn run(edges: &[(Edge, u64)]) -> Vec<u64> {
        let start = Instant::now();
        let mut tracker = CtrlTracker::default();
        edges.iter().filter(|(e, t)| tracker.edge(*e, start + ms(*t))).map(|(_, t)| *t).collect()
    }

    use Edge::{CtrlDown as D, CtrlUp as U, OtherDown as K};

    #[test]
    fn two_lone_taps_fire() {
        assert_eq!(run(&[(D, 0), (U, 60), (D, 200), (U, 260)]), [260]);
    }

    #[test]
    fn held_ctrl_repeats_count_once() {
        assert_eq!(run(&[(D, 0), (D, 30), (D, 60), (U, 90), (D, 200), (D, 230), (U, 280)]), [280]);
    }

    #[test]
    fn a_shortcut_is_not_a_tap() {
        // Ctrl+C, then a lone tap: no pair.
        assert_eq!(run(&[(D, 0), (K, 20), (U, 60), (D, 150), (U, 200)]), Vec::<u64>::new());
        // A key between two taps breaks the pair.
        assert_eq!(run(&[(D, 0), (U, 50), (K, 100), (D, 150), (U, 200)]), Vec::<u64>::new());
    }

    #[test]
    fn a_long_hold_or_a_slow_second_tap_is_not_a_double_tap() {
        assert_eq!(run(&[(D, 0), (U, 600), (D, 700), (U, 750)]), Vec::<u64>::new());
        assert_eq!(run(&[(D, 0), (U, 50), (D, 500), (U, 550)]), Vec::<u64>::new());
        // The slow tap starts a new pair.
        assert_eq!(run(&[(D, 0), (U, 50), (D, 500), (U, 550), (D, 650), (U, 700)]), [700]);
    }

    #[test]
    fn an_up_without_a_down_is_ignored() {
        assert_eq!(run(&[(U, 0), (D, 100), (U, 150), (D, 250), (U, 300)]), [300]);
    }

    /// Installs the real hook for a moment and removes it (no keys are sent;
    /// injected ones would be ignored anyway). Run by hand only.
    #[cfg(windows)]
    #[test]
    #[ignore = "installs a system-wide keyboard hook"]
    fn the_hook_installs_and_uninstalls() {
        let (fired, taps) = async_channel::bounded(1);
        let hook = GlobalCtrl::install(fired).expect("the hook installs");
        std::thread::sleep(Duration::from_millis(200));
        drop(hook);
        // The hook thread ended, so its sender is gone.
        assert!(taps.recv_blocking().is_err());
    }

    #[test]
    fn three_taps_fire_once_then_start_over() {
        let edges = [(D, 0), (U, 40), (D, 100), (U, 140), (D, 200), (U, 240), (D, 300), (U, 340)];
        assert_eq!(run(&edges), [140, 340]);
    }
}
