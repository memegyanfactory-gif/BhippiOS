//! Whether this run's hands are tied: a program presses every button (the
//! smoke run's `press`), so nothing may reach outside the app. No browser
//! or folder opens, nothing is asked in a system dialog, the user's saved
//! keys and clipboard stay as they are, and the app does not quit.

use std::sync::OnceLock;

/// The variable that ties them.
pub const HANDS_TIED: &str = "BHIPPI_HANDS_TIED";

pub fn hands_tied() -> bool {
    static TIED: OnceLock<bool> = OnceLock::new();
    *TIED.get_or_init(|| std::env::var_os(HANDS_TIED).is_some())
}

/// The variable that makes a run silent. Its helpers inherit it.
pub const QUIET: &str = "BHIPPI_QUIET";

/// Whether this run makes no sound: a trial beside somebody who works,
/// sleeps or listens to something else. Everything goes on as it would, only
/// the speakers are given silence.
pub fn quiet() -> bool {
    static QUIET_RUN: OnceLock<bool> = OnceLock::new();
    *QUIET_RUN.get_or_init(|| std::env::var_os(QUIET).is_some() || hands_tied())
}

/// Makes this program and all it starts silent, when `trial`.
///
/// # Safety
/// Only at the very beginning, while nothing else runs that could read the
/// environment.
pub unsafe fn hush(trial: bool) {
    if trial {
        // SAFETY: the caller promises that nothing else runs yet.
        unsafe { std::env::set_var(QUIET, "1") };
    }
}
