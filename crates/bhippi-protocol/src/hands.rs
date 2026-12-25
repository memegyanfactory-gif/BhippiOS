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
