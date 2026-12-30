//! Selecting text in rendered markdown with the mouse, like in a document:
//! drag to select (across paragraphs, list items and table cells of one
//! message), double-click for a word, triple-click for the paragraph,
//! Ctrl+C (Cmd+C on a Mac) or the right-click menu to copy.
//!
//! One selection exists in the whole app. It lives here (the UI thread only)
//! so the stateless markdown renderer can draw it. Every text piece of a
//! message shares the message's `root` id; piece ids sort in document order
//! (see [`order`]). Ctrl+C is caught before the focused view sees it (see
//! [`init`]), so it copies the transcript selection even while the composer
//! has focus.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, TextLayout, Window,
};

/// A place in the text: a piece and a byte offset in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Point {
    id: SharedString,
    offset: usize,
}

#[derive(Debug, Clone)]
struct Selection {
    /// The message (markdown root) the selection is in.
    root: SharedString,
    anchor: Point,
    head: Point,
    /// The mouse is still down.
    dragging: bool,
    /// Where the mouse was last, and how far the nearest piece is from it.
    near: Option<(gpui::Point<Pixels>, f32)>,
}

/// How far a place is from a piece. Rows come first: beside a line is nearer
/// than above it.
fn away(at: gpui::Point<Pixels>, b: &Bounds<Pixels>) -> f32 {
    let out = |v: Pixels, lo: Pixels, hi: Pixels| f32::from((lo - v).max(v - hi)).max(0.0);
    out(at.y, b.top(), b.bottom()) * 1000.0 + out(at.x, b.left(), b.right())
}

impl Selection {
    /// Every piece on screen is asked about each move of the mouse; the
    /// nearest so far takes it.
    fn is_nearest(&mut self, at: gpui::Point<Pixels>, piece: &Bounds<Pixels>) -> bool {
        let far = away(at, piece);
        if self.near.is_some_and(|(before, best)| before == at && best <= far) {
            return false;
        }
        self.near = Some((at, far));
        true
    }

    /// The anchor and head in document order.
    fn ordered(&self) -> (&Point, &Point) {
        let ahead = order(&self.root, &self.anchor.id, &self.head.id)
            .then(self.anchor.offset.cmp(&self.head.offset));
        if ahead == Ordering::Greater {
            (&self.head, &self.anchor)
        } else {
            (&self.anchor, &self.head)
        }
    }
}

/// What a selection needs to know about a piece it does not draw itself.
#[derive(Debug, Clone)]
struct Piece {
    root: SharedString,
    text: SharedString,
}

/// Pieces kept at most; older ones of other messages are dropped first.
const MAX_PIECES: usize = 4096;

thread_local! {
    static SELECTION: RefCell<Option<Selection>> = const { RefCell::new(None) };
    static PIECES: RefCell<HashMap<SharedString, Piece>> = RefCell::new(HashMap::new());
    static COPY_KEY: Cell<bool> = const { Cell::new(false) };
    /// The open right-click menu: the piece it was opened on and where.
    static MENU: RefCell<Option<(SharedString, gpui::Point<Pixels>)>> = const { RefCell::new(None) };
}

/// Compares two piece ids of `root` in document order. Ids are the root
/// followed by `-`-separated parts (`3`, `r12`, `h`, `text`); numbers in a
/// part compare as numbers, so `r2` comes before `r10`.
fn order(root: &str, a: &str, b: &str) -> Ordering {
    let a = a.strip_prefix(root).unwrap_or(a);
    let b = b.strip_prefix(root).unwrap_or(b);
    natural(a, b)
}

fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.is_empty(), b.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let (da, db) = (digits(a), digits(b));
        let step = if da > 0 && db > 0 {
            let (na, nb) = (&a[..da], &b[..db]);
            let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            (ord, da, db)
        } else {
            let (ca, cb) = (a.chars().next().unwrap_or(' '), b.chars().next().unwrap_or(' '));
            (ca.cmp(&cb), ca.len_utf8(), cb.len_utf8())
        };
        if step.0 != Ordering::Equal {
            return step.0;
        }
        a = &a[step.1..];
        b = &b[step.2..];
    }
}

/// Notes the text of a piece so a selection running through it can copy it.
fn remember(id: &SharedString, root: &SharedString, text: &SharedString) {
    PIECES.with_borrow_mut(|pieces| {
        if pieces.get(id).is_some_and(|p| p.text == *text && p.root == *root) {
            return;
        }
        if pieces.len() >= MAX_PIECES {
            let keep = SELECTION.with_borrow(|s| s.as_ref().map(|s| s.root.clone()));
            pieces.retain(|_, p| Some(&p.root) == keep.as_ref());
        }
        pieces.insert(id.clone(), Piece { root: root.clone(), text: text.clone() });
    });
}

/// The selected range of the piece `id` of `root`, if the selection covers
/// part of it.
pub(crate) fn range_of(root: &str, id: &str, text: &str) -> Option<Range<usize>> {
    SELECTION.with_borrow(|sel| {
        let sel = sel.as_ref().filter(|s| s.root.as_ref() == root)?;
        let (start, end) = sel.ordered();
        let a = match order(root, id, &start.id) {
            Ordering::Less => return None,
            Ordering::Equal => snap(text, start.offset),
            Ordering::Greater => 0,
        };
        let b = match order(root, id, &end.id) {
            Ordering::Greater => return None,
            Ordering::Equal => snap(text, end.offset),
            Ordering::Less => text.len(),
        };
        (a < b).then_some(a..b)
    })
}

/// The selected text anywhere in the app (`None` when nothing is selected).
/// Pieces are joined with line breaks.
pub fn selected_text() -> Option<String> {
    let sel = SELECTION.with_borrow(|s| s.clone())?;
    let mut parts: Vec<(SharedString, SharedString)> = PIECES.with_borrow(|pieces| {
        pieces
            .iter()
            .filter(|(_, p)| p.root == sel.root)
            .map(|(id, p)| (id.clone(), p.text.clone()))
            .collect()
    });
    parts.sort_by(|a, b| order(&sel.root, &a.0, &b.0));
    let out: Vec<&str> = parts
        .iter()
        .filter_map(|(id, text)| {
            range_of(&sel.root, id, text).and_then(|r| text.get(r)).filter(|t| !t.is_empty())
        })
        .collect();
    (!out.is_empty()).then(|| out.join("\n"))
}

/// Drops the selection (a click somewhere else).
pub fn clear() {
    SELECTION.with_borrow_mut(|sel| *sel = None);
}

/// Opens the right-click menu on the piece `id` of `root` at `position`.
/// A right-click outside the selection first selects the word under the
/// pointer (`ix`), like a word processor; inside it the selection stays.
pub(crate) fn open_menu(
    root: &SharedString,
    id: &SharedString,
    text: &SharedString,
    ix: usize,
    position: gpui::Point<Pixels>,
) {
    remember(id, root, text);
    let inside =
        range_of(root, id, text).is_some_and(|r| !r.is_empty() && r.start <= ix && ix <= r.end);
    if !inside {
        let w = word_range(text, ix);
        let point = |offset| Point { id: id.clone(), offset };
        SELECTION.with_borrow_mut(|sel| {
            *sel = Some(Selection {
                root: root.clone(),
                anchor: point(w.start),
                head: point(w.end),
                dragging: false,
                near: None,
            });
        });
    }
    MENU.with_borrow_mut(|m| *m = Some((id.clone(), position)));
}

/// Where the right-click menu of the piece `id` is open, if it is.
pub(crate) fn menu_at(id: &str) -> Option<gpui::Point<Pixels>> {
    MENU.with_borrow(|m| m.as_ref().filter(|(i, _)| i.as_ref() == id).map(|(_, at)| *at))
}

/// Closes the right-click menu.
pub(crate) fn close_menu() {
    MENU.with_borrow_mut(|m| *m = None);
}

/// Selects the whole message `root` (every piece of it seen so far).
pub(crate) fn select_all(root: &str) {
    let mut ids: Vec<(SharedString, usize)> = PIECES.with_borrow(|pieces| {
        pieces
            .iter()
            .filter(|(_, p)| p.root.as_ref() == root)
            .map(|(id, p)| (id.clone(), p.text.len()))
            .collect()
    });
    ids.sort_by(|a, b| order(root, &a.0, &b.0));
    let (Some(first), Some(last)) = (ids.first(), ids.last()) else { return };
    SELECTION.with_borrow_mut(|sel| {
        *sel = Some(Selection {
            root: root.to_string().into(),
            anchor: Point { id: first.0.clone(), offset: 0 },
            head: Point { id: last.0.clone(), offset: last.1 },
            dragging: false,
            near: None,
        });
    });
}

/// Copies the selection; `true` when there was one.
pub fn copy(cx: &mut App) -> bool {
    match selected_text() {
        Some(text) => {
            crate::outside::copy(cx, ClipboardItem::new_string(text));
            true
        }
        None => false,
    }
}

/// Catches Ctrl+C (Cmd+C on a Mac) before the focused view: when transcript
/// text is selected it is copied and the key goes no further. Safe to call
/// more than once.
pub fn init(cx: &mut App) {
    if COPY_KEY.replace(true) {
        return;
    }
    cx.intercept_keystrokes(|event, _, cx| {
        let keys = &event.keystroke;
        let m = &keys.modifiers;
        let command = if cfg!(target_os = "macos") { m.platform } else { m.control };
        let other = if cfg!(target_os = "macos") { m.control } else { m.platform };
        if command && !other && !m.shift && !m.alt && keys.key == "c" && copy(cx) {
            cx.stop_propagation();
        }
    })
    .detach();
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

/// Makes the text piece `id` of the message `root` (drawn with `layout`
/// inside `bounds`) selectable. Called from a canvas's paint, every frame.
pub(crate) fn listen(
    root: SharedString,
    id: SharedString,
    text: SharedString,
    layout: TextLayout,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    remember(&id, &root, &text);
    let index = move |pos| match layout.index_for_position(pos) {
        Ok(ix) | Err(ix) => ix,
    };
    let (in_root, anchor_here) = SELECTION.with_borrow(|s| match s.as_ref() {
        Some(s) if s.root == root => (true, s.anchor.id == id),
        _ => (false, false),
    });
    {
        let (root, id, text, index) = (root.clone(), id.clone(), text.clone(), index.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            if !bounds.contains(&event.position) {
                // A click elsewhere drops the selection (once: by its anchor).
                let anchor =
                    SELECTION.with_borrow(|s| s.as_ref().is_some_and(|s| s.anchor.id == id));
                if anchor && !event.modifiers.shift {
                    clear();
                    window.refresh();
                }
                return;
            }
            let ix = index(event.position);
            let (anchor, head) = match event.click_count {
                1 => (ix, ix),
                2 => {
                    let w = word_range(&text, ix);
                    (w.start, w.end)
                }
                _ => (0, text.len()),
            };
            let point = |offset| Point { id: id.clone(), offset };
            // Shift+click extends the selection in the same message.
            let anchor = match SELECTION.with_borrow(|s| s.clone()) {
                Some(s) if event.modifiers.shift && s.root == root => s.anchor,
                _ => point(anchor),
            };
            SELECTION.with_borrow_mut(|sel| {
                *sel = Some(Selection {
                    root: root.clone(),
                    anchor,
                    head: point(head),
                    dragging: true,
                    near: None,
                });
            });
            window.refresh();
        });
    }
    if !in_root {
        return;
    }
    // While a drag runs in this message, the piece nearest to the pointer
    // moves the head: between two paragraphs or beside them it goes on.
    let move_id = id.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let changed = SELECTION.with_borrow_mut(|sel| {
            let Some(sel) = sel.as_mut().filter(|s| s.root == root && s.dragging) else {
                return false;
            };
            if event.pressed_button != Some(MouseButton::Left) {
                sel.dragging = false;
                return false;
            }
            if !sel.is_nearest(event.position, &bounds) {
                return false;
            }
            let head = Point { id: move_id.clone(), offset: index(event.position) };
            let changed = sel.head != head;
            sel.head = head;
            changed
        });
        if changed {
            window.refresh();
        }
    });
    if anchor_here {
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
            if phase == DispatchPhase::Bubble {
                SELECTION.with_borrow_mut(|sel| {
                    if let Some(sel) = sel.as_mut() {
                        sel.dragging = false;
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(root: &str, anchor: (&str, usize), head: (&str, usize)) {
        SELECTION.with_borrow_mut(|s| {
            *s = Some(Selection {
                root: root.to_string().into(),
                anchor: Point { id: anchor.0.to_string().into(), offset: anchor.1 },
                head: Point { id: head.0.to_string().into(), offset: head.1 },
                dragging: false,
                near: None,
            })
        });
    }

    #[test]
    fn a_drag_goes_on_between_and_beside_paragraphs() {
        use gpui::{point, px, size};
        // Three paragraphs with gaps between them, the second one short.
        let pieces =
            [(0., 20., 300.), (40., 60., 80.), (80., 100., 300.)].map(|(top, bottom, wide)| {
                Bounds { origin: point(px(10.), px(top)), size: size(px(wide), px(bottom - top)) }
            });
        let mut sel = Selection {
            root: "m".into(),
            anchor: Point { id: "a".into(), offset: 0 },
            head: Point { id: "a".into(), offset: 0 },
            dragging: true,
            near: None,
        };
        let mut takes = |x: f32, y: f32| {
            let at = point(px(x), px(y));
            (0..3).filter(|i| sel.is_nearest(at, &pieces[*i])).last()
        };
        assert_eq!(takes(50., 10.), Some(0), "on the first");
        assert_eq!(takes(50., 25.), Some(0), "in the gap, nearer to the first");
        assert_eq!(takes(50., 36.), Some(1), "in the gap, nearer to the second");
        assert_eq!(takes(250., 50.), Some(1), "right of the short one");
        assert_eq!(takes(0., 90.), Some(2), "left of the third");
        assert_eq!(takes(50., 500.), Some(2), "far below them all");
        assert_eq!(takes(50., -30.), Some(0), "above them all");
    }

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
        remember(&"m-0-text".into(), &"m".into(), &"añb".into());
        select("m", ("m-0-text", 99), ("m-0-text", 2));
        assert_eq!(selected_text().as_deref(), Some("ñb"));
        assert_eq!(range_of("m", "m-0-text", "añb"), Some(1..4));
        assert_eq!(range_of("other", "m-0-text", "añb"), None);
        clear();
        assert_eq!(selected_text(), None);
    }

    #[test]
    fn piece_ids_sort_in_document_order() {
        let mut ids =
            vec!["m-10-text", "m-2-r10-0-text", "m-2-h-0-text", "m-2-r2-0-text", "m-1-0-0-text"];
        ids.sort_by(|a, b| order("m", a, b));
        assert_eq!(
            ids,
            ["m-1-0-0-text", "m-2-h-0-text", "m-2-r2-0-text", "m-2-r10-0-text", "m-10-text"]
        );
    }

    #[test]
    fn a_drag_across_list_items_selects_and_copies_each() {
        remember(&"x-0-0-0-text".into(), &"x".into(), &"one".into());
        remember(&"x-0-1-0-text".into(), &"x".into(), &"two".into());
        remember(&"x-0-2-0-text".into(), &"x".into(), &"three".into());
        remember(&"y-0-text".into(), &"y".into(), &"other message".into());
        // Dragged upwards from inside "three" to inside "one".
        select("x", ("x-0-2-0-text", 2), ("x-0-0-0-text", 1));
        assert_eq!(range_of("x", "x-0-0-0-text", "one"), Some(1..3));
        assert_eq!(range_of("x", "x-0-1-0-text", "two"), Some(0..3));
        assert_eq!(range_of("x", "x-0-2-0-text", "three"), Some(0..2));
        assert_eq!(range_of("y", "y-0-text", "other message"), None);
        assert_eq!(selected_text().as_deref(), Some("ne\ntwo\nth"));
        clear();
    }

    #[test]
    fn a_right_click_selects_the_word_and_select_all_takes_the_message() {
        let root: SharedString = "menu-root".into();
        let a: SharedString = "menu-root-1-text".into();
        let b: SharedString = "menu-root-2-text".into();
        let ta: SharedString = "copy this word".into();
        let tb: SharedString = "second".into();
        clear();
        remember(&b, &root, &tb);
        open_menu(&root, &a, &ta, 6, gpui::point(gpui::px(3.), gpui::px(4.)));
        assert_eq!(selected_text().as_deref(), Some("this"));
        assert!(menu_at(&a).is_some());
        assert!(menu_at(&b).is_none());
        // A right-click inside the selection keeps it.
        open_menu(&root, &a, &ta, 7, gpui::point(gpui::px(3.), gpui::px(4.)));
        assert_eq!(selected_text().as_deref(), Some("this"));
        select_all(&root);
        assert_eq!(selected_text().as_deref(), Some("copy this word\nsecond"));
        close_menu();
        assert!(menu_at(&a).is_none());
        clear();
    }
}
