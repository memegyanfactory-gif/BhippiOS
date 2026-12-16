//! Bhippi and the rest of Windows.
//!
//! - [`guard`] and [`keys`]: computer use's pure rules (Esc Esc, the
//!   allow-list or any app, target checks, downloads and program runs,
//!   coordinate scaling, key combos); [`look`]: what the agent sees (zoom
//!   regions, the pointer marker, waiting for the screen to settle); [`ui`]:
//!   the front window's controls as text (UI Automation); [`draw`]: marks drawn
//!   on the screen to explain things (arrows, boxes, labels, panels).
//! - [`stop`]: when the user takes the PC back (real input versus Bhippi's own).
//! - [`Controller`]: agents' computer use (screenshots, mouse, keyboard)
//!   behind those rules, with an "in control" overlay (a green glow round
//!   the screen, a status pill with Stop, click ripples; its look is in
//!   [`glow`]).
//! - [`apps`]: other apps for agents (recipes for headless runs, the runner);
//!   [`installed_apps`] finds what is installed.
//! - [`top_windows`]: the windows open now (computer use's allow-list suggestions).

pub mod apps;
pub mod choice;
pub mod cloud;
pub mod draw;
pub mod glow;
pub mod guard;
pub mod keys;
pub mod look;
pub mod stop;
pub mod ui;

#[cfg(windows)]
mod apps_win;
#[cfg(windows)]
pub mod control;
#[cfg(windows)]
mod hooks;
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
/// Setting: any app may be used, not just the allow-list ("on"); off by default.
pub const ANY_APP_KEY: &str = "computer.any_app";
/// Setting: refuse administrator windows, password fields and card numbers;
/// on unless "off".
pub const REFUSE_SENSITIVE_KEY: &str = "computer.refuse_sensitive";
/// Setting: downloads and running programs without asking ("on", only
/// with Any app); off by default.
pub const DOWNLOADS_RUN_KEY: &str = "computer.downloads_run";
/// Setting: project chats get computer use too ("on"); off by default.
pub const CHATS_KEY: &str = "computer.chats";
/// Setting: agents may list, launch and run other apps; on unless "off".
pub const APPS_KEY: &str = "apps.launch";
/// "Prefer Blender when installed" (off by default): agents may choose it
/// themselves (engine plan §10.5).
pub const PREFER_BLENDER_KEY: &str = "apps.prefer_blender";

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

/// Installed apps (Start menu, App Paths, the recipes' usual folders,
/// PATH), sorted by name; empty off Windows. Takes a moment.
pub fn installed_apps() -> Vec<apps::AppEntry> {
    #[cfg(windows)]
    {
        apps_win::installed_apps()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}
