//! The editor's own choices, shared by every code view (the Files pane and
//! the chat's side view): auto save, and whether its one-time hint was seen.
//! The app loads and saves them; here they are a GPUI global.

use gpui::{App, Global};

/// How long the text rests after the last edit before auto save writes it.
pub const AUTO_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(1000);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorSettings {
    /// Files save on their own about a second after the last edit.
    pub auto_save: bool,
    /// The "Auto save is on" bubble was dismissed once.
    pub auto_save_hint_seen: bool,
}

impl Global for EditorSettings {}

impl EditorSettings {
    /// The current settings (the defaults until the app sets them).
    pub fn get(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    pub fn set(self, cx: &mut App) {
        if Self::get(cx) != self || !cx.has_global::<Self>() {
            cx.set_global(self);
        }
    }
}
