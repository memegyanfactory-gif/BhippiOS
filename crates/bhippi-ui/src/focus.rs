//! Keyboard focus: Tab and Shift+Tab move between controls, and the focused
//! control shows a ring while the keyboard is being used (a mouse click
//! hides the rings again, like `:focus-visible` on the web).
//!
//! Controls opt in with [`tab_stop`]; Enter or Space then clicks the focused
//! one (GPUI turns those keys into a click on a focused element). The
//! terminal keeps Tab for the shell.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, Div, Hsla, InteractiveElement, KeyBinding, Stateful, Styled, Window, actions};

actions!(bhippi_focus, [FocusNext, FocusPrev]);

/// Key context of views that keep Tab for themselves.
const KEEPS_TAB: &str = "BhippiTerminal";

static KEYBOARD: AtomicBool = AtomicBool::new(false);

pub fn init(cx: &mut App) {
    let context = format!("!{KEEPS_TAB}");
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, Some(&context)),
        KeyBinding::new("shift-tab", FocusPrev, Some(&context)),
        // Where the app gives Tab another meaning.
        KeyBinding::new("f6", FocusNext, Some(&context)),
        KeyBinding::new("shift-f6", FocusPrev, Some(&context)),
    ]);
}

/// True after Tab was used, until the next mouse press.
pub fn keyboard_active() -> bool {
    KEYBOARD.load(Ordering::Relaxed)
}

/// Shows (keyboard) or hides (mouse) focus rings, redrawing when that changes.
pub fn set_keyboard_active(on: bool, cx: &mut App) {
    if KEYBOARD.swap(on, Ordering::Relaxed) != on {
        cx.refresh_windows();
    }
}

/// Moves focus to the next (or previous) control and shows the ring.
pub fn move_focus(forward: bool, window: &mut Window, cx: &mut App) {
    set_keyboard_active(true, cx);
    if forward {
        window.focus_next();
    } else {
        window.focus_prev();
    }
}

/// Makes a control reachable with Tab. It gets a 1 px border (transparent
/// unless the caller colours it) that turns `color` while it has keyboard
/// focus, so the ring never moves anything. (GPUI's shadows fill the whole
/// box behind a control, so they cannot draw a ring around a transparent one.)
pub fn tab_stop(element: Stateful<Div>, color: impl Into<Hsla>) -> Stateful<Div> {
    let color = color.into();
    let element = element.tab_index(0).border_1().border_color(gpui::transparent_black());
    if keyboard_active() { element.focus(move |s| s.border_color(color)) } else { element }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_mode_is_a_switch() {
        KEYBOARD.store(false, Ordering::Relaxed);
        assert!(!keyboard_active());
        KEYBOARD.store(true, Ordering::Relaxed);
        assert!(keyboard_active());
        KEYBOARD.store(false, Ordering::Relaxed);
    }
}
