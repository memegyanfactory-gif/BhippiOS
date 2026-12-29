//! A multi-line text input for the chat composer.
//!
//! Based on GPUI's `examples/input.rs`, extended to wrap, grow from one line
//! to [`TextInput::set_max_lines`] lines and then scroll. Enter submits,
//! Shift+Enter inserts a newline. Text arrives through the platform input
//! handler, so IME composition works.

mod element;
pub mod movement;

use std::ops::Range;

use gpui::{
    App, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollWheelEvent, SharedString, Task, UTF16Selection, Window, actions, div, point,
    prelude::*, px,
};

use self::element::{InputLayout, TextElement};
use crate::theme::{FONT_UI, active_theme};

const KEY_CONTEXT: &str = "BhippiTextInput";
/// How long the caret stays shown, then hidden, while blinking.
const CARET_BLINK: std::time::Duration = std::time::Duration::from_millis(530);

actions!(
    bhippi_text_input,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        MoveToStart,
        MoveToEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Confirm,
        ConfirmAlways,
        InsertNewline,
        ShowCharacterPalette,
    ]
);

/// Registers the input's key bindings. Call once at startup.
pub fn init(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    let word = if cfg!(target_os = "macos") { "alt" } else { "ctrl" };
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new(&format!("{word}-backspace"), DeleteWordLeft, context),
        KeyBinding::new(&format!("{word}-delete"), DeleteWordRight, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new(&format!("{word}-left"), WordLeft, context),
        KeyBinding::new(&format!("{word}-right"), WordRight, context),
        KeyBinding::new(&format!("{word}-shift-left"), SelectWordLeft, context),
        KeyBinding::new(&format!("{word}-shift-right"), SelectWordRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("ctrl-home", MoveToStart, context),
        KeyBinding::new("ctrl-end", MoveToEnd, context),
        KeyBinding::new("secondary-a", SelectAll, context),
        KeyBinding::new("secondary-c", Copy, context),
        KeyBinding::new("secondary-x", Cut, context),
        KeyBinding::new("secondary-v", Paste, context),
        KeyBinding::new("shift-delete", Cut, context),
        KeyBinding::new("ctrl-insert", Copy, context),
        KeyBinding::new("shift-insert", Paste, context),
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("ctrl-enter", ConfirmAlways, context),
        KeyBinding::new("shift-enter", InsertNewline, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputEvent {
    /// Enter was pressed. Carries the full text; the input is not cleared.
    Submit(String),
    /// The text changed through user input.
    Changed,
    /// Paste with an image (and no text) on the clipboard: the host may
    /// attach it. Inputs whose host ignores it simply paste nothing.
    PasteImage { format: gpui::ImageFormat, bytes: std::sync::Arc<Vec<u8>> },
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    /// Words being dictated: shown in italic and muted until they are
    /// final (see [`crate::dictation`]).
    ghost: Option<Range<usize>>,
    /// A typing suggestion (see [`crate::suggest`]): shown faded after the
    /// text while the caret is at its end; Tab, Right, End or a click on it
    /// takes it. Set by the host; any edit drops it.
    completion: Option<String>,
    disabled: bool,
    is_selecting: bool,
    max_lines: usize,
    /// Pixels scrolled past the top once the text exceeds `max_lines`.
    scroll_top: Pixels,
    /// Bring the cursor into view at the next layout.
    scroll_to_cursor: bool,
    /// Horizontal position kept across Up/Down moves.
    goal_x: Option<Pixels>,
    last_layout: Option<InputLayout>,
    /// The caret's blink phase: shown while true.
    cursor_on: bool,
    /// Toggles `cursor_on` while the input has focus.
    blink: Option<Task<()>>,
    /// Caret position and text length at the last render; a change restarts
    /// the blink with the caret shown, so it stays solid while typing.
    blink_key: (usize, usize),
    /// Shows a bullet per character (tokens and keys); copy and cut do nothing.
    masked: bool,
    /// The host attaches pasted images: a paste that is only the path of
    /// image files (what Windows' screenshot tool leaves on the clipboard
    /// beside the picture) is handed over as the pictures, not typed.
    image_paste: bool,
    /// Small text, for the dense fields of an inspector.
    compact: bool,
    /// Letters of another size: how high they and their lines are.
    letters: Option<[f32; 2]>,
    /// Letters of another colour.
    ink: Option<gpui::Rgba>,
    /// Marks misspelt words and fixes them as you type (see
    /// [`crate::spell`]), when the person's settings allow it.
    spell_check: bool,
    /// The misspelt words in `checked`, the text they were found in.
    mistakes: Vec<crate::spell::Mistake>,
    checked: String,
    /// The right-click menu: where it opens and the text offset it is for.
    menu: Option<(Point<Pixels>, usize)>,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            // Reachable with Tab, like every other control.
            focus_handle: cx.focus_handle().tab_stop(true),
            content: String::new(),
            placeholder: SharedString::default(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            ghost: None,
            completion: None,
            disabled: false,
            is_selecting: false,
            max_lines: 8,
            scroll_top: px(0.),
            scroll_to_cursor: false,
            goal_x: None,
            last_layout: None,
            cursor_on: true,
            blink: None,
            blink_key: (0, 0),
            masked: false,
            image_paste: false,
            compact: false,
            letters: None,
            ink: None,
            spell_check: false,
            mistakes: Vec::new(),
            checked: String::new(),
            menu: None,
        }
    }

    /// See the field.
    pub fn set_compact(&mut self, compact: bool) {
        self.compact = compact;
    }

    /// Letters so high, in lines so high, for a field that stands where a
    /// text of that size was.
    pub fn set_letters(&mut self, size: f32, line: f32) {
        self.letters = Some([size, line]);
    }

    /// Letters of this colour, for a field on a ground of its own.
    pub fn set_ink(&mut self, ink: gpui::Rgba) {
        self.ink = Some(ink);
    }

    /// Offers `completion` after the text (or nothing). See the field.
    pub fn set_completion(&mut self, completion: Option<String>, cx: &mut Context<Self>) {
        let completion = completion.filter(|c| !c.is_empty());
        if self.completion != completion {
            self.completion = completion;
            cx.notify();
        }
    }

    /// The suggestion as shown now: only with the caret at the end of a
    /// plain, unselected text.
    pub fn visible_completion(&self) -> Option<&str> {
        let at_end =
            self.selected_range.is_empty() && self.selected_range.end == self.content.len();
        let plain = self.marked_range.is_none() && self.ghost.is_none() && !self.masked;
        self.completion
            .as_deref()
            .filter(|_| at_end && plain && !self.disabled && !self.content.is_empty())
    }

    /// Takes the shown suggestion into the text; false when none is shown.
    pub fn accept_completion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.visible_completion().map(str::to_string) else {
            return false;
        };
        self.completion = None;
        self.content.push_str(&completion);
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.goal_x = None;
        self.scroll_to_cursor = true;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
        true
    }

    /// Takes the suggestion's next word only (Ctrl+Right).
    fn accept_completion_word(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.visible_completion().map(str::to_string) else {
            return false;
        };
        let lead = completion.len() - completion.trim_start().len();
        let word_end =
            completion[lead..].find(char::is_whitespace).map_or(completion.len(), |i| lead + i);
        let (word, rest) = completion.split_at(word_end);
        self.content.push_str(word);
        self.completion = (!rest.trim().is_empty()).then(|| rest.to_string());
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.goal_x = None;
        self.scroll_to_cursor = true;
        // Not `Changed`: the host would replace what is left of the suggestion.
        cx.notify();
        true
    }

    /// See the field: on for prose inputs (the chat composer).
    pub fn set_spell_check(&mut self, on: bool) {
        self.spell_check = on;
    }

    /// Whether marks are shown now: the input asks for them, the person's
    /// settings allow them and the text is plain prose being typed.
    fn spelling_on(&self, cx: &App) -> bool {
        self.spell_check
            && !self.masked
            && !self.disabled
            && self.marked_range.is_none()
            && crate::theme::ui_prefs(cx).spell_check
    }

    /// Re-checks the text when it changed since the last check. Cheap when
    /// it did not (one string compare), so it can run on every draw.
    fn refresh_mistakes(&mut self, cx: &App) {
        if !self.spelling_on(cx) {
            self.mistakes.clear();
            self.checked.clear();
            return;
        }
        if self.checked != self.content {
            self.mistakes = crate::spell::check(&self.content);
            self.checked.clone_from(&self.content);
        }
    }

    /// The mistakes to underline: not the word the caret is still typing.
    fn shown_mistakes(&self) -> impl Iterator<Item = &crate::spell::Mistake> {
        let caret = self.selected_range.is_empty().then_some(self.selected_range.end);
        let fresh = self.checked == self.content;
        self.mistakes.iter().filter(move |m| {
            fresh && caret.is_none_or(|c| !(m.range.start <= c && c <= m.range.end))
        })
    }

    /// Autocorrect: after a space or stop is typed right behind a word the
    /// system knows a fix for, swap the word for the fix.
    fn autocorrect_before(&mut self, at: usize, cx: &mut Context<Self>) {
        if !self.spelling_on(cx) || !crate::theme::ui_prefs(cx).autocorrect || at == 0 {
            return;
        }
        let Some(range) = crate::spell::word_before_last(&self.content[..at]) else { return };
        if crate::spell::in_a_name(&self.content, &range) {
            return;
        }
        let word = &self.content[range.clone()];
        let Some(fix) = crate::spell::check(word).into_iter().find_map(|m| m.replace) else {
            return;
        };
        if fix.is_empty() || fix == word {
            return;
        }
        let grow = fix.len() as isize - word.len() as isize;
        self.content.replace_range(range, &fix);
        let shift = |i: usize| (i as isize + grow).max(0) as usize;
        self.selected_range = shift(self.selected_range.start)..shift(self.selected_range.end);
        self.ghost = None;
    }

    /// Puts `fix` in place of the word at `range` (a spelling choice).
    fn replace_word(
        &mut self,
        range: Range<usize>,
        fix: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if range.end > self.content.len() {
            return;
        }
        self.selected_range = range;
        self.replace_text_in_range(None, fix, window, cx);
    }

    /// See the field: on for a composer that attaches pasted images.
    pub fn set_image_paste(&mut self, on: bool) {
        self.image_paste = on;
    }

    /// Hides the text behind bullets (secrets), or shows it again.
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        self.masked = masked;
        cx.notify();
    }

    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// Starts, restarts or stops the caret blink to match focus and edits.
    fn sync_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus_handle.is_focused(window) && !self.disabled;
        let key = (self.cursor_offset(), self.content.len());
        if !focused {
            self.blink = None;
            self.cursor_on = true;
            return;
        }
        if self.blink.is_some() && key == self.blink_key {
            return;
        }
        self.blink_key = key;
        self.cursor_on = true;
        self.blink = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK).await;
                let alive = this.update(cx, |this, cx| {
                    this.cursor_on = !this.cursor_on;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    /// Whether the caret is in the visible half of its blink.
    pub(crate) fn caret_visible(&self) -> bool {
        self.cursor_on
    }

    /// Rows the text takes on screen (soft-wrapped rows included, as last
    /// painted), at least its hard lines; 1 when empty.
    pub fn row_count(&self) -> usize {
        let painted = self
            .last_layout
            .as_ref()
            .filter(|layout| !layout.is_placeholder)
            .map_or(1, element::InputLayout::row_count);
        painted.max(self.text().lines().count()).max(1)
    }

    /// Where the cursor is, in bytes from the start.
    pub fn cursor(&self) -> usize {
        self.cursor_offset()
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replaces the text and puts the cursor at the end. Does not emit `Changed`.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content = movement::normalize_newlines(&text.into());
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.ghost = None;
        self.completion = None;
        self.goal_x = None;
        self.scroll_to_cursor = true;
        cx.notify();
    }

    /// The text, caret and dictation ghost.
    pub fn draft(&self) -> crate::dictation::Draft {
        crate::dictation::Draft {
            text: self.content.clone(),
            caret: self.cursor_offset(),
            ghost: self.ghost.clone(),
        }
    }

    /// Shows a dictation draft: its text, caret and ghost. Emits `Changed`.
    pub fn set_draft(&mut self, draft: crate::dictation::Draft, cx: &mut Context<Self>) {
        self.content = movement::normalize_newlines(&draft.text);
        let caret = movement::clamp(&self.content, draft.caret);
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.ghost = draft.ghost.filter(|g| g.start <= g.end && g.end <= self.content.len());
        self.completion = None;
        self.goal_x = None;
        self.scroll_to_cursor = true;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    /// Puts the cursor at the start and scrolls to the top (e.g. after
    /// filling in a long draft for the user to read).
    pub fn scroll_to_start(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.goal_x = None;
        self.scroll_top = px(0.);
        self.scroll_to_cursor = true;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text(String::new(), cx);
        self.scroll_top = px(0.);
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// A disabled input shows its text but ignores edits and Enter.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        cx.notify();
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Lines shown before the input starts scrolling (default 8).
    pub fn set_max_lines(&mut self, max_lines: usize, cx: &mut Context<Self>) {
        let max_lines = max_lines.max(1);
        if self.max_lines != max_lines {
            self.max_lines = max_lines;
            // The cursor stays in view in the new height.
            self.scroll_to_cursor = true;
            cx.notify();
        }
    }

    pub fn max_lines(&self) -> usize {
        self.max_lines
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus_handle);
    }

    /// All of it is chosen: what is typed next takes its place.
    pub fn pick_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    /// Emits `Submit` as if Enter was pressed (unless disabled).
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.disabled {
            cx.emit(TextInputEvent::Submit(self.content.clone()));
        }
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = movement::clamp(&self.content, offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.after_move(cx);
    }

    /// The perf run: what a drag of the mouse does.
    pub(crate) fn perf_select(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        self.select_to(to, cx);
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = movement::clamp(&self.content, offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        // Text selected here wins over text selected in a transcript.
        crate::markdown::select::clear();
        self.after_move(cx);
    }

    fn after_move(&mut self, cx: &mut Context<Self>) {
        self.scroll_to_cursor = true;
        cx.notify();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected_range.is_empty() {
            self.move_to(movement::prev_grapheme(&self.content, self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.accept_completion(cx) {
            return;
        }
        self.goal_x = None;
        if self.selected_range.is_empty() {
            self.move_to(movement::next_grapheme(&self.content, self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(movement::prev_grapheme(&self.content, self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(movement::next_grapheme(&self.content, self.cursor_offset()), cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(movement::prev_word(&self.content, self.cursor_offset()), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.accept_completion_word(cx) {
            return;
        }
        self.goal_x = None;
        self.move_to(movement::next_word(&self.content, self.cursor_offset()), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(movement::prev_word(&self.content, self.cursor_offset()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(movement::next_word(&self.content, self.cursor_offset()), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(movement::line_start(&self.content, self.cursor_offset()), cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        if self.accept_completion(cx) {
            return;
        }
        self.goal_x = None;
        self.move_to(movement::line_end(&self.content, self.cursor_offset()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(movement::line_start(&self.content, self.cursor_offset()), cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(movement::line_end(&self.content, self.cursor_offset()), cx);
    }

    fn move_to_start(&mut self, _: &MoveToStart, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(0, cx);
    }

    fn move_to_end(&mut self, _: &MoveToEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.content.len(), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1);
        self.move_to(target, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1);
        self.move_to(target, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1);
        self.select_to(target, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1);
        self.select_to(target, cx);
    }

    /// The offset one visual row up (`-1`) or down (`1`), keeping the goal column.
    fn vertical_target(&mut self, direction: i32) -> usize {
        let cursor = self.cursor_offset();
        let Some(layout) = self.last_layout.as_ref().filter(|layout| !layout.is_placeholder) else {
            return if direction < 0 { 0 } else { self.content.len() };
        };
        let position = layout.position_for_index(cursor);
        let x = *self.goal_x.get_or_insert(position.x);
        let line_height = layout.line_height;
        let y = position.y + line_height * (direction as f32) + line_height / 2.;
        if y < px(0.) {
            return 0;
        }
        if y >= layout.content_height() {
            return self.content.len();
        }
        layout.index_for_position(point(x, y))
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        crate::markdown::select::clear();
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(movement::prev_grapheme(&self.content, self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(movement::next_grapheme(&self.content, self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            self.select_to(movement::prev_word(&self.content, self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            self.select_to(movement::next_word(&self.content, self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.masked {
            return;
        }
        if let Some(selected) = self.content.get(self.selected_range.clone())
            && !selected.is_empty()
        {
            crate::outside::copy(cx, ClipboardItem::new_string(selected.to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.masked {
            return;
        }
        self.copy(&Copy, window, cx);
        if !self.selected_range.is_empty() {
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        // A screenshot: its bitmap if the clipboard has one, else its file.
        let pasted_files = item
            .text()
            .filter(|_| self.image_paste)
            .and_then(|text| crate::images::pasted_image_files(&text));
        if let Some(files) = pasted_files {
            let mut sent = false;
            for entry in item.entries() {
                if let gpui::ClipboardEntry::Image(image) = entry {
                    cx.emit(TextInputEvent::PasteImage {
                        format: image.format,
                        bytes: std::sync::Arc::new(image.bytes.clone()),
                    });
                    sent = true;
                }
            }
            if !sent {
                for path in files {
                    if let (Some(format), Ok(bytes)) =
                        (crate::images::image_format(&path), std::fs::read(&path))
                    {
                        cx.emit(TextInputEvent::PasteImage {
                            format,
                            bytes: std::sync::Arc::new(bytes),
                        });
                    }
                }
            }
            return;
        }
        if let Some(text) = item.text().filter(|t| !t.is_empty()) {
            let text = movement::normalize_newlines(&text);
            self.replace_text_in_range(None, &text, window, cx);
            return;
        }
        for entry in item.entries() {
            if let gpui::ClipboardEntry::Image(image) = entry {
                cx.emit(TextInputEvent::PasteImage {
                    format: image.format,
                    bytes: std::sync::Arc::new(image.bytes.clone()),
                });
            }
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        // With "Ctrl+Enter sends", Enter adds a line in multi-line inputs.
        if self.max_lines > 1 && crate::theme::ui_prefs(cx).ctrl_enter_sends {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            self.submit(cx);
        }
    }

    fn confirm_always(&mut self, _: &ConfirmAlways, _: &mut Window, cx: &mut Context<Self>) {
        self.submit(cx);
    }

    fn insert_newline(&mut self, _: &InsertNewline, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        self.goal_x = None;
        // A click on the suggestion takes it.
        if self.visible_completion().is_some()
            && self.last_layout.as_ref().is_some_and(|l| l.hits_completion(event.position))
            && self.accept_completion(cx)
        {
            return;
        }
        let offset = self.index_for_mouse_position(event.position);
        if event.click_count >= 3 {
            let start = movement::line_start(&self.content, offset);
            self.move_to(start, cx);
            self.select_to(movement::line_end(&self.content, offset), cx);
            return;
        }
        if event.click_count == 2 {
            let range = movement::word_range(&self.content, offset);
            self.move_to(range.start, cx);
            self.select_to(range.end, cx);
            return;
        }
        self.is_selecting = true;
        cx.notify();
        if event.modifiers.shift {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    /// Right-click: the edit menu, with spelling fixes for a marked word.
    fn on_right_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        let offset = self.index_for_mouse_position(event.position);
        // Like Word: a click outside the selection moves the caret there.
        if !(self.selected_range.start <= offset && offset <= self.selected_range.end) {
            self.move_to(offset, cx);
        }
        self.menu = Some((event.position, offset));
        cx.stop_propagation();
        cx.notify();
    }

    fn render_menu(
        &self,
        theme: &crate::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        use crate::icons::Icon;
        use crate::kit;
        let (at, offset) = self.menu?;
        type Act = Box<dyn Fn(&mut TextInput, &mut Window, &mut Context<TextInput>)>;
        type Row = (String, Option<Icon>, String, &'static str, Act);
        let mut rows: Vec<Option<Row>> = Vec::new();
        let prefs = crate::theme::ui_prefs(cx);
        // Spelling first, as in Word.
        if self.spelling_on(cx)
            && let Some(m) = crate::spell::mistake_at(&self.mistakes, offset).cloned()
            && self.checked == self.content
        {
            let word = self.content[m.range.clone()].to_string();
            let fixes = crate::spell::suggest(&word, 5);
            if fixes.is_empty() {
                rows.push(Some((
                    "none".into(),
                    None,
                    "No spelling suggestions".into(),
                    "",
                    Box::new(|_, _, _| {}),
                )));
            }
            for (n, fix) in fixes.into_iter().enumerate() {
                let range = m.range.clone();
                let label = fix.clone();
                rows.push(Some((
                    format!("fix-{n}"),
                    Some(Icon::Pencil),
                    label,
                    "",
                    Box::new(move |t, window, cx| t.replace_word(range.clone(), &fix, window, cx)),
                )));
            }
            rows.push(Some((
                "learn".into(),
                Some(Icon::Plus),
                format!("Add \"{word}\" to dictionary"),
                "",
                Box::new(move |t, _, _| {
                    crate::spell::add_to_dictionary(&word);
                    t.checked.clear();
                }),
            )));
            rows.push(None);
        }
        let has_sel = !self.selected_range.is_empty() && !self.masked;
        if !self.disabled && has_sel {
            rows.push(Some((
                "cut".into(),
                Some(Icon::Scissors),
                "Cut".into(),
                "Ctrl+X",
                Box::new(|t, w, cx| t.cut(&Cut, w, cx)),
            )));
        }
        if has_sel {
            rows.push(Some((
                "copy".into(),
                Some(Icon::Copy),
                "Copy".into(),
                "Ctrl+C",
                Box::new(|t, w, cx| t.copy(&Copy, w, cx)),
            )));
        }
        if !self.disabled {
            rows.push(Some((
                "paste".into(),
                Some(Icon::Clipboard),
                "Paste".into(),
                "Ctrl+V",
                Box::new(|t, w, cx| t.paste(&Paste, w, cx)),
            )));
        }
        if !self.content.is_empty() {
            rows.push(Some((
                "all".into(),
                Some(Icon::Marquee),
                "Select all".into(),
                "Ctrl+A",
                Box::new(|t, w, cx| t.select_all(&SelectAll, w, cx)),
            )));
        }
        let mut menu = kit::popover("text-input-menu", theme).min_w(px(200.));
        let mut last_sep = true;
        for row in rows {
            match row {
                None if !last_sep => {
                    menu = menu.child(kit::menu_separator(theme));
                    last_sep = true;
                }
                None => {}
                Some((id, glyph, label, keys, act)) => {
                    last_sep = false;
                    let keys = (!keys.is_empty()).then(|| SharedString::from(keys));
                    menu = menu.child(
                        kit::menu_row(
                            format!("text-input-menu-{id}"),
                            glyph,
                            label,
                            keys,
                            false,
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.menu = None;
                                act(this, window, cx);
                                cx.notify();
                            },
                        )),
                    );
                }
            }
        }
        if self.spell_check && !self.masked {
            if !last_sep {
                menu = menu.child(kit::menu_separator(theme));
            }
            for (id, label, on) in [
                ("spell", "Check spelling", prefs.spell_check),
                ("autocorrect", "Autocorrect", prefs.autocorrect),
            ] {
                menu = menu.child(
                    kit::menu_row(format!("text-input-menu-{id}"), None, label, None, on, theme)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            let mut p = crate::theme::ui_prefs(cx);
                            if id == "spell" {
                                p.spell_check = !p.spell_check;
                            } else {
                                p.autocorrect = !p.autocorrect;
                            }
                            crate::theme::save_ui_prefs(p, cx);
                            this.checked.clear();
                            cx.notify();
                        })),
                );
            }
        }
        let menu = menu.on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.menu = None;
            cx.notify();
        }));
        let place = gpui::anchored().position(at).snap_to_window_with_margin(px(8.)).child(menu);
        Some(crate::layer(place).with_priority(2).into_any_element())
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    /// While the mouse is down the selection follows it anywhere in the
    /// window: a hand never stays on a line as thin as a word. Called from
    /// the element's paint.
    fn follow_mouse(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_selecting {
            return;
        }
        let input = cx.weak_entity();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase != gpui::DispatchPhase::Capture {
                return;
            }
            let _ = input.update(cx, |this, cx| this.drag_to(event, cx));
        });
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.is_selecting {
            return;
        }
        // Let go where nobody saw it, such as outside the window.
        if event.pressed_button != Some(MouseButton::Left) {
            self.is_selecting = false;
            return;
        }
        let to = self.index_for_mouse_position(event.position);
        if to != self.cursor_offset() {
            self.select_to(to, cx);
        }
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.last_layout.as_ref() else { return };
        let max_scroll = (layout.content_height() - layout.bounds.size.height).max(px(0.));
        if max_scroll <= px(0.) {
            return;
        }
        let delta = event.delta.pixel_delta(layout.line_height);
        self.scroll_top = (self.scroll_top - delta.y).max(px(0.)).min(max_scroll);
        cx.stop_propagation();
        cx.notify();
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        match self.last_layout.as_ref() {
            Some(layout) if !layout.is_placeholder => {
                layout.index_for_position(position - layout.content_origin())
            }
            _ => 0,
        }
    }

    fn replace(&mut self, range: Range<usize>, new_text: &str) -> Range<usize> {
        let start = movement::clamp(&self.content, range.start);
        let end = movement::clamp(&self.content, range.end.max(start));
        self.ghost = crate::dictation::shift_ghost(self.ghost.take(), start..end, new_text.len());
        self.completion = None;
        self.content.replace_range(start..end, new_text);
        start..start + new_text.len()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let start = movement::offset_from_utf16(&self.content, range_utf16.start);
        let end = movement::offset_from_utf16(&self.content, range_utf16.end).max(start);
        actual_range.replace(
            movement::offset_to_utf16(&self.content, start)
                ..movement::offset_to_utf16(&self.content, end),
        );
        self.content.get(start..end).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = movement::normalize_newlines(new_text);
        let typed_one = range.is_empty() && new_text.chars().count() == 1;
        let inserted = self.replace(range, &new_text);
        self.selected_range = inserted.end..inserted.end;
        self.selection_reversed = false;
        self.marked_range = None;
        if typed_one && new_text.chars().all(|c| c.is_whitespace() || ".,;:!?)".contains(c)) {
            self.autocorrect_before(inserted.end, cx);
        }
        self.goal_x = None;
        self.scroll_to_cursor = true;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let inserted = self.replace(range, new_text);
        self.marked_range = (!new_text.is_empty()).then(|| inserted.clone());
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|selected| {
                let selected_start = movement::offset_from_utf16(new_text, selected.start);
                let selected_end = movement::offset_from_utf16(new_text, selected.end);
                inserted.start + selected_start..inserted.start + selected_end.max(selected_start)
            })
            .unwrap_or(inserted.end..inserted.end);
        self.selection_reversed = false;
        self.scroll_to_cursor = true;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: gpui::Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        Some(layout.bounds_for_range(range))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let layout = self.last_layout.as_ref()?;
        let index = layout.index_for_position(point - layout.content_origin());
        Some(movement::offset_to_utf16(&self.content, index))
    }
}

impl TextInput {
    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        movement::offset_to_utf16(&self.content, range.start)
            ..movement::offset_to_utf16(&self.content, range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        movement::offset_from_utf16(&self.content, range.start)
            ..movement::offset_from_utf16(&self.content, range.end)
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        self.sync_blink(window, cx);
        self.refresh_mistakes(cx);
        let menu = self.render_menu(&theme, cx);
        let usual = if self.compact { [crate::theme::TEXT_META, 18.] } else { [15., 22.] };
        let [letters, line] = self.letters.unwrap_or(usual);
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .w_full()
            .cursor(if self.disabled { CursorStyle::Arrow } else { CursorStyle::IBeam })
            .font_family(FONT_UI)
            .text_size(px(letters))
            .line_height(px(line))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::move_to_start))
            .on_action(cx.listener(Self::move_to_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::confirm_always))
            .on_action(cx.listener(Self::insert_newline))
            .on_action(cx.listener(Self::show_character_palette))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(TextElement::new(cx.entity(), &theme, self.disabled, self.ink))
            .children(menu)
    }
}
