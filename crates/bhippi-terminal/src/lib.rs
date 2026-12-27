//! Terminal panes for Bhippi OS: ConPTY shells and a GPUI terminal view.
//!
//! - [`terminal`]: [`Terminal`], a program in a pseudo console feeding an
//!   `alacritty_terminal` grid (no GPUI).
//! - [`keys`]: key presses to terminal bytes (pure).
//! - [`frame`]: the visible grid to paint instructions (pure).

pub mod cursor;
pub mod dev_url;
pub mod frame;
pub mod keys;
pub mod shells;
pub mod terminal;

pub use cursor::{CursorPrefs, CursorShapePref};
pub use dev_url::{DevUrlScanner, is_sign_in_url, local_urls, short_url, sign_in_urls};
pub use frame::Palette;
pub use terminal::{ExitStatus, Terminal, TerminalOptions, TerminalSize};
pub mod tabs;
pub mod view;

pub use shells::{ShellKind, ShellSpec, detect_shells};
pub use tabs::{Launcher, TabId, TerminalPrefs, TerminalTabs, TerminalTabsEvent};
pub use view::{TerminalView, TerminalViewEvent, palette_for};

/// Registers the terminal key bindings. Call once at startup.
pub fn init(cx: &mut gpui::App) {
    view::init(cx);
}

/// Binds the terminal's keys again with chosen copy and paste keys (after
/// the keymap was cleared to rebind shortcuts).
pub fn bind_keys(cx: &mut gpui::App, copy: &str, paste: &str) {
    view::bind_keys(cx, copy, paste);
}
