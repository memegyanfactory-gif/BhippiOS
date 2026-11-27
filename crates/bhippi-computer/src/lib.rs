//! Bhippi and the rest of Windows.
//!
//! - [`guard`] and [`keys`]: computer use's pure rules (triple Esc, the
//!   allow-list, target checks, coordinate scaling, key combos).
//! - [`Controller`]: the Orchestrator's computer use (screenshots, mouse,
//!   keyboard) behind those rules, with an "in control" overlay (a green
//!   glow round the screen, a status pill with Stop, click ripples; its look
//!   is in [`glow`]).
//! - [`top_windows`]: the windows open now (computer use's allow-list suggestions).

pub mod glow;
pub mod guard;
pub mod keys;

#[cfg(windows)]
pub mod control;
#[cfg(windows)]
pub mod monitor;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod session;
#[cfg(windows)]
pub mod win;

use std::path::PathBuf;

#[cfg(windows)]
pub use control::Button;
#[cfg(windows)]
pub use overlay::{BANNER, BANNER_HINT};
#[cfg(windows)]
pub use session::{ComputerConfig, ComputerEvent, Controller, SHOT_EDGE, Screenshot};

/// Setting: computer use is on ("on"); off by default.
pub const ENABLED_KEY: &str = "computer.enabled";
/// Setting: the computer-use allow-list (a JSON array of exe names).
pub const ALLOW_KEY: &str = "computer.allow";

/// A top-level window as the taskbar would list it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopWindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub exe: Option<PathBuf>,
    pub title: String,
}

/// Taskbar-style windows, front to back (empty off Windows).
pub fn top_windows() -> Vec<TopWindowInfo> {
    #[cfg(windows)]
    {
        win::top_windows()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}
