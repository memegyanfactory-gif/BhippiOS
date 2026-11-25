//! App-wide keys: Ctrl+Q and Alt+F4 quit, Ctrl+H minimises. Global, so they
//! work wherever the focus is, including when nothing has it. (Ctrl+K and
//! Ctrl+, are caught by the shell's keystroke watcher.)

use gpui::{App, KeyBinding, actions};

actions!(bhippi, [Quit, Hide]);

pub fn init(cx: &mut App) {
    bind_keys(cx, "ctrl-h", "ctrl-q");
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| hide_active_window(cx));
}

/// Hide and Quit on their keys (Settings › Keyboard); Alt+F4 always quits.
pub fn bind_keys(cx: &mut App, hide: &str, quit: &str) {
    use crate::shortcuts::binding;
    cx.bind_keys([
        binding(quit, "ctrl-q", Quit, None),
        KeyBinding::new("alt-f4", Quit, None),
        binding(hide, "ctrl-h", Hide, None),
    ]);
}

/// Minimises the Bhippi window (the taskbar brings it back).
pub fn hide_active_window(cx: &mut App) {
    // Deferred: a key action runs while the window is being updated, so it
    // cannot be borrowed again until the dispatch is over.
    cx.defer(|cx| {
        if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });
}
