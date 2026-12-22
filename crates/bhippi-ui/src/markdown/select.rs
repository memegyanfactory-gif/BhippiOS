//! Selecting text in rendered markdown with the mouse, like in a document:
//! drag to select, double-click for a word, triple-click for the paragraph,
//! Ctrl+C (Cmd+C on a Mac) or the right-click menu to copy.
//!
//! One piece of text is selected at a time in the whole app. The selection
//! lives here (the UI thread only) so the stateless markdown renderer can
//! draw it; each frame the selected text's element listens for the mouse
//! and the copy key.

use std::cell::RefCell;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, SharedString, TextLayout, Window,
};

#[derive(Debug, Clone)]
struct Selection {
    /// The text element's id (unique in the window).
    id: SharedString,
    /// The whole text of the element.
    text: SharedString,
    anchor: usize,
    head: usize,
    /// The mouse is still down.
    dragging: bool,
}

thread_local! {
    static SELECTION: RefCell<Option<Selection>> = const { RefCell::new(None) };
}

/// The selected range of the element `id`, if it holds a non-empty selection.
pub(crate) fn range_of(id: &str, text: &str) -> Option<Range<usize>> {
    SELECTION.with_borrow(|sel| {
        let sel = sel.as_ref().filter(|s| s.id.as_ref() == id)?;
        let (a, b) = (snap(text, sel.anchor.min(sel.head)), snap(text, sel.anchor.max(sel.head)));
        (a < b).then_some(a..b)
    })
}

/// The selected text anywhere in the app (empty when nothing is selected).
pub fn selected_text() -> Option<String> {
    SELECTION.with_borrow(|sel| {
        let sel = sel.as_ref()?;
        let (a, b) = (sel.anchor.min(sel.head), sel.anchor.max(sel.head));
        let text = sel.text.get(snap(&sel.text, a)..snap(&sel.text, b))?;
        (!text.is_empty()).then(|| text.to_string())
    })
}

/// Drops the selection (a click somewhere else).
pub fn clear() {
    SELECTION.with_borrow_mut(|sel| *sel = None);
}

/// Copies the selection; `true` when there was one.
pub fn copy(cx: &mut App) -> bool {
    match selected_text() {
        Some(text) => {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            true
        }
        None => false,
    }
}

/// The nearest char boundary at or before `ix`.
fn snap(text: &str, ix: usize) -> usize {
    let mut ix = ix.min(text.len());
    while !text.is_char_boundary(ix) {
        ix -= 1;
    }
    ix
}

/// The word (letters, digits, `_`) around `ix`; a lone other char else.
fn word_range(text: &str, ix: usize) -> Range<usize> {
    let ix = snap(text, ix);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // On a space or a mark, select just that character.
    match text[ix..].chars().next() {
        Some(c) if !is_word(c) => return ix..ix + c.len_utf8(),
        None => return ix..ix,
        _ => {}
    }
    let start = text[..ix]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(ix, |(i, _)| i);
    let end =
        text[ix..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| ix + i);
    start..end
}

/// Makes the text element `id` (drawn with `layout` inside `bounds`)
/// selectable. Called from a canvas's paint, every frame.
pub(crate) fn listen(
    id: SharedString,
    text: SharedString,
    layout: TextLayout,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let index = {
        let layout = layout.clone();
        move |pos| match layout.index_for_position(pos) {
            Ok(ix) | Err(ix) => ix,
        }
    };
    let down_id = id.clone();
    let down_index = index.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let inside = bounds.contains(&event.position);
        let mine = SELECTION.with_borrow(|s| s.as_ref().is_some_and(|s| s.id == down_id));
        if !inside {
            // A click elsewhere drops this text's selection.
            if mine && event.button == MouseButton::Left {
                clear();
                window.refresh();
            }
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        let ix = down_index(event.position);
        let (anchor, head) = match event.click_count {
            1 => (ix, ix),
            2 => {
                let w = word_range(&text, ix);
                (w.start, w.end)
            }
            _ => (0, text.len()),
        };
        // Shift+click extends this text's selection.
        let (anchor, head) = match SELECTION.with_borrow(|s| s.clone()) {
            Some(s) if event.modifiers.shift && s.id == down_id => (s.anchor, ix),
            _ => (anchor, head),
        };
        let had = mine && selected_text().is_some();
        SELECTION.with_borrow_mut(|sel| {
            *sel = Some(Selection {
                id: down_id.clone(),
                text: text.clone(),
                anchor,
                head,
                dragging: true,
            });
        });
        if had || anchor != head {
            window.refresh();
        }
    });
    let mine = SELECTION.with_borrow(|s| s.as_ref().is_some_and(|s| s.id == id));
    if !mine {
        return;
    }
    // Only the selected text listens for drags and the copy key.
    let move_id = id.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let changed = SELECTION.with_borrow_mut(|sel| {
            let Some(sel) = sel.as_mut().filter(|s| s.id == move_id && s.dragging) else {
                return false;
            };
            if event.pressed_button != Some(MouseButton::Left) {
                sel.dragging = false;
                return false;
            }
            let ix = index(event.position);
            let changed = sel.head != ix;
            sel.head = ix;
            changed
        });
        if changed {
            window.refresh();
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
        if phase == DispatchPhase::Bubble {
            SELECTION.with_borrow_mut(|sel| {
                if let Some(sel) = sel.as_mut() {
                    sel.dragging = false;
                }
            });
        }
    });
    window.on_key_event(move |event: &KeyDownEvent, phase, _, cx| {
        let keys = &event.keystroke;
        let command = if cfg!(target_os = "macos") {
            keys.modifiers.platform
        } else {
            keys.modifiers.control
        };
        if phase == DispatchPhase::Bubble && command && keys.key == "c" && !keys.modifiers.shift {
            copy(cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_selects_the_word_under_it() {
        let text = "Hello wörld, fine_day!";
        assert_eq!(&text[word_range(text, 2)], "Hello");
        assert_eq!(&text[word_range(text, 8)], "wörld");
        assert_eq!(&text[word_range(text, 15)], "fine_day");
        assert_eq!(&text[word_range(text, 5)], " ");
        assert_eq!(word_range(text, text.len()), text.len()..text.len());
    }

    #[test]
    fn the_selection_is_clamped_and_copied_whole_chars() {
        SELECTION.with_borrow_mut(|s| {
            *s = Some(Selection {
                id: "t".into(),
                text: "añb".into(),
                anchor: 99,
                head: 2,
                dragging: false,
            })
        });
        assert_eq!(selected_text().as_deref(), Some("ñb"));
        assert_eq!(range_of("t", "añb"), Some(1..4));
        assert_eq!(range_of("other", "añb"), None);
        clear();
        assert_eq!(selected_text(), None);
    }
}
