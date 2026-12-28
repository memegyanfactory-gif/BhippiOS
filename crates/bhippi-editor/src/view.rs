//! The code view: one buffer drawn with a gutter, syntax colours, carets
//! and selections, scrolled both ways, and edited with the keyboard, the
//! mouse and the IME.
//!
//! Text is laid out on a monospace grid: x = display column × the width
//! of one cell (tabs expand to stops), which keeps hit-testing exact and
//! cheap; each visible line is shaped once per frame for its colours.

use std::ops::Range;
use std::sync::Mutex;
use std::time::Duration;

use bhippi_ui::theme::{
    MENU_ROW_H, RADIUS_SM, SPACE_MD, SPACE_SM, TEXT_META, Theme, active_theme, mono_family,
};
use bhippi_ui::{TextInput, TextInputEvent, kit};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Render, ScrollWheelEvent, ShapedLine,
    SharedString, Subscription, Task, TextRun, UTF16Selection, UnderlineStyle, Window, anchored,
    canvas, div, fill, font, point, prelude::*, px, size,
};

use crate::buffer::{Buffer, EditKind, Selection, Snippet};
use crate::colors::EditorColors;
use crate::highlight::Syntax;
use crate::keys::*;
use crate::lang::Lang;
use crate::layout::{WrapMap, char_for_display_col, display_col, expand_tabs, line_width};
use crate::movement;
use crate::problems::Severity;
use crate::settings::{AUTO_SAVE_DELAY, EditorSettings};

pub const DEFAULT_FONT_SIZE: f32 = 13.;
const MIN_FONT_SIZE: f32 = 8.;
const MAX_FONT_SIZE: f32 = 32.;
/// How long the caret stays shown, then hidden, while blinking.
const CARET_BLINK: Duration = Duration::from_millis(530);
/// Lines longer than this are cut when drawn (the text itself is kept).
const MAX_DRAWN_COLS: usize = 4000;
/// A line with more chars than this (a minified script, a data file on one
/// line) is never handled whole while drawing: only the part on screen is
/// read, coloured and measured, or every frame costs as much as the line is
/// long. Its tab stops count from the start of each row.
const LONG_LINE: usize = 8000;
/// Text of at least this many bytes is first parsed on a background thread
/// (a parse costs about 6 ms per 64 KB).
const BACKGROUND_PARSE: usize = 64 * 1024;
/// Empty space kept past the last line, in lines, so the end can scroll up.
const OVERSCROLL_LINES: f32 = 3.;

/// What changed, for the panel (dirty dot, status bar), and what the user
/// asked of the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorEvent {
    Edited,
    SelectionChanged,
    /// "Attach as context": these lines go to the focused chat's composer.
    AttachContext(Snippet),
    /// "Add comment": a note on these lines for the agent's next message.
    Comment {
        snippet: Snippet,
        comment: String,
    },
    /// Auto save is on and the text has rested since the last edit: save it.
    AutoSave,
}

/// What floats over the code: the right-click menu, a comment being
/// written under its lines, or the Go to line box.
enum Popup {
    /// Where the menu was opened (window px).
    Menu(Point<Pixels>),
    Comment {
        input: Entity<TextInput>,
        snippet: Snippet,
        _subscription: Subscription,
    },
    GoToLine {
        input: Entity<TextInput>,
        _subscription: Subscription,
    },
}

/// What a right-click menu row does.
type MenuAction = fn(&mut CodeEditor, &mut Window, &mut Context<CodeEditor>);

/// The last copy from any editor: whether it was whole lines, so pasting
/// it puts the lines above the caret, as VS Code does.
static LAST_COPY: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// Where the text was last drawn, for the mouse and the IME.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    bounds: Bounds<Pixels>,
    /// Window x of display column 0 before horizontal scrolling.
    text_x: f32,
    char_w: f32,
    line_h: f32,
}

#[derive(Debug, Clone)]
enum Drag {
    Chars(usize),
    Words(Range<usize>),
    Lines(usize),
    /// A scrollbar thumb held `grab` px from its start (along the bar).
    Bar {
        vertical: bool,
        grab: f32,
    },
}

/// Where a scrollbar was drawn in the last frame (window px), for clicks.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bar {
    /// Start of the track along the bar, and its length.
    start: f32,
    track: f32,
    /// Across the bar: the band a click counts in.
    across: (f32, f32),
    thumb: f32,
    /// The scroll offset the end of the track stands for.
    max: f32,
}

impl Bar {
    fn thumb_start(&self, scroll: f32) -> f32 {
        self.start + (self.track - self.thumb) * (scroll / self.max.max(1.)).clamp(0., 1.)
    }

    /// The scroll offset that puts the thumb's start at `thumb_start`.
    fn scroll_for(&self, thumb_start: f32) -> f32 {
        let room = (self.track - self.thumb).max(1.);
        ((thumb_start - self.start) / room).clamp(0., 1.) * self.max
    }
}

/// A line problem (from the last build) marked in the gutter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMark {
    /// 0-based.
    pub line: usize,
    pub severity: Severity,
}

/// Another chat working on lines of this file (plan SW16): a green bar in
/// the gutter beside `lines` and a small label on the first of them. Display
/// only; the user's caret, selection, undo and scroll are untouched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentMark {
    /// 0-based, end exclusive.
    pub lines: Range<usize>,
    /// e.g. "Mercury · Editing" (for the reader; the gutter shows `badge`).
    pub label: SharedString,
    /// Two letters shown in place of the first line's number, e.g. "ME".
    pub badge: SharedString,
    /// Editing (solid bar) rather than reading (faint bar).
    pub editing: bool,
}

/// How some lines look beside the others, for a text whose lines stand for
/// something: on a ground of their own, or with a small bar at their number.
#[derive(Debug, Clone, PartialEq)]
pub struct LineLook {
    /// 0-based, end exclusive.
    pub lines: Range<usize>,
    pub ground: Option<Hsla>,
    pub bar: Option<Hsla>,
}

/// One row on screen: a line, or a part of one that is too long for one row.
struct Row {
    line: usize,
    /// The chars of the line that stand on it.
    chars: Range<usize>,
    /// It is the line's last one.
    last: bool,
    /// So many columns further right than the text begins.
    hang: usize,
}

/// The rows of the lines that are `mine`, those that follow each other as one.
fn runs_of(rows: &[(usize, Row)], mine: impl Fn(usize) -> bool) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (row, _) in rows.iter().filter(|(_, r)| mine(r.line)) {
        match runs.last_mut() {
            Some(run) if run.end == *row => run.end += 1,
            _ => runs.push(*row..*row + 1),
        }
    }
    runs
}

/// Further away than this, a line is not glided to all the way, in pixels.
const FAR: f32 = 700.;

/// The agent mark's green, flat: Bhippi green for the bar, the badge's
/// emerald-to-forest gradient for the label pill.
const AGENT_GREEN: u32 = 0x3be47aff;
const AGENT_PILL_LEFT: u32 = 0x14904aff;
const AGENT_PILL_RIGHT: u32 = 0x0b6634ff;

pub struct CodeEditor {
    pub buffer: Buffer,
    syntax: Syntax,
    focus: FocusHandle,
    scroll_x: f32,
    scroll_y: f32,
    /// The wheel's motion.
    glide: bhippi_ui::glide::Glide,
    /// The scrollbars of the last frame (vertical, horizontal), for clicks.
    bars: (Option<Bar>, Option<Bar>),
    /// Bring the primary caret into view at the next frame.
    autoscroll: bool,
    /// ...in the middle of the view (a jump from search or Problems).
    center: bool,
    font_size: f32,
    /// IME composition, in chars.
    marked: Option<Range<usize>>,
    drag: Option<Drag>,
    geometry: Option<Geometry>,
    /// Find matches (char ranges) and the current one.
    matches: Vec<Range<usize>>,
    current_match: Option<usize>,
    marks: Vec<LineMark>,
    agents: Vec<AgentMark>,
    looks: Vec<LineLook>,
    /// Part of another view: calm colours, nothing about chats in its menu.
    calm: bool,
    /// A line to bring into sight at the next frame, wherever the caret is.
    bring: Option<usize>,
    /// Widest line in display columns (only grows until the next reload).
    widest: usize,
    /// Soft wrap (Alt+Z), and the rows it makes for the current width.
    wrap: bool,
    wrap_map: Option<WrapMap>,
    caret_on: bool,
    blink: Option<Task<()>>,
    blink_key: (u64, usize),
    /// The blink stopped while the window was in the background.
    blink_paused: bool,
    popup: Option<Popup>,
    /// Auto save's wait after the last edit (dropping it cancels it).
    auto_save: Option<Task<()>>,
}

impl EventEmitter<EditorEvent> for CodeEditor {}

impl Focusable for CodeEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl CodeEditor {
    pub fn new(text: &str, lang: Lang, cx: &mut Context<Self>) -> Self {
        let buffer = Buffer::new(text, lang);
        let widest = widest_line(&buffer);
        let mut this = Self {
            buffer,
            syntax: Syntax::new(lang),
            focus: cx.focus_handle(),
            scroll_x: 0.,
            scroll_y: 0.,
            glide: bhippi_ui::glide::Glide::default(),
            bars: (None, None),
            autoscroll: false,
            center: false,
            font_size: DEFAULT_FONT_SIZE,
            marked: None,
            drag: None,
            geometry: None,
            matches: Vec::new(),
            current_match: None,
            marks: Vec::new(),
            agents: Vec::new(),
            looks: Vec::new(),
            calm: false,
            bring: None,
            widest,
            // Long lines wrap to the pane's width (no sideways scrolling);
            // a wrapped line keeps one number. Alt+Z turns it off.
            wrap: true,
            wrap_map: None,
            caret_on: true,
            blink: None,
            blink_key: (0, 0),
            blink_paused: false,
            popup: None,
            auto_save: None,
        };
        this.start_syntax(cx);
        this
    }

    /// A big text gets its colours from a background thread: parsing it here
    /// would hold the whole window for as long as it takes (0.7 s for 5 MB).
    /// Until the tree arrives the text shows uncoloured; later edits re-parse
    /// only what changed, which is quick.
    fn start_syntax(&mut self, cx: &mut Context<Self>) {
        if self.buffer.rope().len_bytes() < BACKGROUND_PARSE || !self.syntax.supported() {
            return;
        }
        // The tree will be of the text as it is now: earlier edits are in it.
        let _ = self.buffer.take_syntax_edits();
        self.syntax.wait();
        let (rope, version, lang) =
            (self.buffer.rope().clone(), self.buffer.version(), self.buffer.lang);
        cx.spawn(async move |this, cx| {
            let tree =
                cx.background_spawn(async move { crate::highlight::parse_rope(lang, &rope) }).await;
            this.update(cx, |this, cx| {
                if this.buffer.version() == version {
                    let _ = this.buffer.take_syntax_edits();
                    this.syntax.finish(tree);
                } else {
                    // Edited meanwhile: the tree is of an older text.
                    this.start_syntax(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn lang(&self) -> Lang {
        self.buffer.lang
    }

    /// The file was saved under a new name: colours for its language.
    pub fn set_lang(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.buffer.lang = lang;
        self.syntax = Syntax::new(lang);
        cx.notify();
    }

    pub fn is_dirty(&self) -> bool {
        self.buffer.is_dirty()
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    pub fn set_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.font_size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        cx.notify();
    }

    /// Replaces the text with the file's new contents (kept as one undo step).
    pub fn reload(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer.reload(text);
        self.widest = widest_line(&self.buffer);
        self.start_syntax(cx);
        self.edited(cx);
    }

    /// It is a part of another view from now on, not a file in the Editor.
    pub fn set_calm(&mut self) {
        self.calm = true;
    }

    /// The text has become another one without anybody typing here: see
    /// [`Buffer::follow`]. What is seen stays where it is, and nobody is told.
    pub fn follow(&mut self, changes: Vec<(Range<usize>, String)>, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        let top = self.top().map(|(at, past)| (crate::buffer::map_pos(at, &changes), past));
        let much: usize = changes.iter().map(|(_, text)| text.len()).sum();
        self.buffer.follow(changes);
        self.measure();
        if much >= BACKGROUND_PARSE {
            self.start_syntax(cx);
        }
        self.put_top(top);
        self.marked = None;
        cx.notify();
    }

    /// The first row that is seen: where in the text it begins, and which
    /// part of it is scrolled past.
    fn top(&self) -> Option<(usize, f32)> {
        let g = self.geometry.filter(|_| self.scroll_y > 0.)?;
        let rows = self.scroll_y / g.line_h;
        let row = (rows as usize).min(self.row_count() - 1);
        let shown = self.row(row);
        Some((self.buffer.line_start(shown.line) + shown.chars.start, rows - row as f32))
    }

    /// Puts it there again after the rows have changed.
    fn put_top(&mut self, top: Option<(usize, f32)>) {
        let (Some((at, past)), Some(g)) = (top, self.geometry) else { return };
        self.scroll_y = (self.row_x(at.min(self.buffer.len())).0 as f32 + past) * g.line_h;
    }

    /// How some lines look beside the others (replaces what was set before).
    pub fn set_looks(&mut self, looks: Vec<LineLook>, cx: &mut Context<Self>) {
        if self.looks != looks {
            self.looks = looks;
            cx.notify();
        }
    }

    /// Brings a line into sight; the caret stays where it is.
    pub fn bring(&mut self, line: usize, cx: &mut Context<Self>) {
        self.bring = Some(line);
        cx.notify();
    }

    pub fn mark_saved(&mut self, cx: &mut Context<Self>) {
        self.buffer.mark_saved();
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    /// Puts the caret at (0-based) `line`, `col` and centres it.
    pub fn go_to(&mut self, line: usize, col: usize, cx: &mut Context<Self>) {
        let at = self.buffer.offset(line, col);
        self.buffer.set_caret(at);
        self.autoscroll = true;
        self.center = true;
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    /// Selects `range` (chars) and centres it.
    pub fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.buffer.set_selections(vec![Selection::new(range.start, range.end)]);
        self.autoscroll = true;
        self.center = true;
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    /// Highlights find matches; `current` is drawn stronger.
    pub fn set_matches(
        &mut self,
        matches: Vec<Range<usize>>,
        current: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.matches = matches;
        self.current_match = current;
        cx.notify();
    }

    /// Lines other chats are working on (replaces the previous set).
    pub fn set_agent_marks(&mut self, marks: Vec<AgentMark>, cx: &mut Context<Self>) {
        if self.agents != marks {
            self.agents = marks;
            cx.notify();
        }
    }

    pub fn agent_marks(&self) -> &[AgentMark] {
        &self.agents
    }

    pub fn set_marks(&mut self, marks: Vec<LineMark>, cx: &mut Context<Self>) {
        if self.marks != marks {
            self.marks = marks;
            cx.notify();
        }
    }

    /// The selected text when it is on one line (to seed the find box).
    pub fn selected_word(&self) -> Option<String> {
        let s = self.buffer.primary();
        let text = if s.is_empty() {
            let word = movement::word_range(&self.buffer, s.head);
            self.buffer.slice(word)
        } else {
            self.buffer.slice(s.range())
        };
        (!text.is_empty() && !text.contains('\n')).then_some(text)
    }

    /// Runs `f` as an edit: notifies, scrolls to the caret, updates caches.
    pub fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Buffer)) {
        f(&mut self.buffer);
        self.edited(cx);
    }

    /// The widest line and the rows, after the text has changed: only the
    /// lines that were touched are looked at.
    fn measure(&mut self) {
        let Some(lines) = self.buffer.take_touched_lines() else { return };
        let tab = self.buffer.tab_size;
        let rope = self.buffer.rope();
        for line in lines.start..lines.end.min(rope.len_lines()) {
            self.widest = self.widest.max(line_width(rope.line(line).chars(), tab));
        }
        if let Some(map) = &mut self.wrap_map {
            map.change(rope, lines);
        }
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        self.measure();
        self.marked = None;
        self.autoscroll = true;
        self.caret_on = true;
        self.schedule_auto_save(cx);
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    /// With auto save on and unsaved changes, asks the host to save once the
    /// text has rested for [`AUTO_SAVE_DELAY`] (each edit restarts the wait).
    pub fn schedule_auto_save(&mut self, cx: &mut Context<Self>) {
        if !EditorSettings::get(cx).auto_save || !self.buffer.is_dirty() {
            self.auto_save = None;
            return;
        }
        self.auto_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTO_SAVE_DELAY).await;
            this.update(cx, |this, cx| {
                this.auto_save = None;
                let on = EditorSettings::get(cx).auto_save;
                if on && this.buffer.is_dirty() && this.marked.is_none() {
                    cx.emit(EditorEvent::AutoSave);
                }
            })
            .ok();
        }));
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.autoscroll = true;
        self.caret_on = true;
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    // ------------------------------------------------------------ motion

    fn horizontal(&mut self, extend: bool, cx: &mut Context<Self>, f: fn(&Buffer, usize) -> usize) {
        self.buffer.move_selections(extend, |b, s| {
            if !extend && !s.is_empty() {
                // A selection collapses to its edge in the move's direction.
                let next = f(b, s.head);
                return (if next < s.head { s.start() } else { s.end() }, None);
            }
            (f(b, s.head), None)
        });
        self.moved(cx);
    }

    /// Moves every caret `rows` screen rows, keeping its column.
    fn vertical(&mut self, rows: isize, extend: bool, cx: &mut Context<Self>) {
        let count = self.row_count();
        let targets: Vec<(usize, Option<usize>)> = self
            .buffer
            .selections()
            .iter()
            .map(|s| {
                let (row, x) = self.row_x(s.head);
                let goal = s.goal.unwrap_or(x);
                let target = row as isize + rows;
                if target < 0 {
                    (0, Some(goal))
                } else if target as usize >= count {
                    (self.buffer.len(), Some(goal))
                } else {
                    (self.at_row_x(target as usize, goal), Some(goal))
                }
            })
            .collect();
        let mut targets = targets.into_iter();
        self.buffer.move_selections(extend, |_, _| targets.next().unwrap_or((0, None)));
        self.moved(cx);
    }

    fn page_rows(&self) -> isize {
        self.geometry
            .map(|g| ((f32::from(g.bounds.size.height) / g.line_h).floor() as isize - 1).max(1))
            .unwrap_or(20)
    }

    fn move_left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(false, cx, movement::prev_grapheme);
    }
    fn move_right(&mut self, _: &MoveRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(false, cx, movement::next_grapheme);
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(true, cx, movement::prev_grapheme);
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(true, cx, movement::next_grapheme);
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(false, cx, movement::prev_word_start);
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(false, cx, movement::next_word_end);
    }
    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(true, cx, movement::prev_word_start);
    }
    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(true, cx, movement::next_word_end);
    }
    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(false, |b, s| (movement::smart_home(b, s.head), None));
        self.moved(cx);
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(true, |b, s| (movement::smart_home(b, s.head), None));
        self.moved(cx);
    }
    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(false, |b, s| (b.line_end(b.char_to_line(s.head)), None));
        self.moved(cx);
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(true, |b, s| (b.line_end(b.char_to_line(s.head)), None));
        self.moved(cx);
    }
    fn move_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, false, cx);
    }
    fn move_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, false, cx);
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, true, cx);
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, true, cx);
    }
    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.page_rows();
        self.scroll_by_lines(-rows);
        self.vertical(-rows, false, cx);
    }
    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.page_rows();
        self.scroll_by_lines(rows);
        self.vertical(rows, false, cx);
    }
    fn select_page_up(&mut self, _: &SelectPageUp, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.page_rows();
        self.scroll_by_lines(-rows);
        self.vertical(-rows, true, cx);
    }
    fn select_page_down(&mut self, _: &SelectPageDown, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.page_rows();
        self.scroll_by_lines(rows);
        self.vertical(rows, true, cx);
    }
    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(false, |_, _| (0, None));
        self.buffer.single_selection();
        self.moved(cx);
    }
    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(false, |b, _| (b.len(), None));
        self.buffer.single_selection();
        self.moved(cx);
    }
    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(true, |_, _| (0, None));
        self.moved(cx);
    }
    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_selections(true, |b, _| (b.len(), None));
        self.moved(cx);
    }

    /// Scrolls the text by whole lines (down when positive).
    pub fn scroll_lines(&mut self, rows: isize, cx: &mut Context<Self>) {
        self.scroll_by_lines(rows);
        self.clamp_scroll();
        cx.notify();
    }

    fn scroll_by_lines(&mut self, rows: isize) {
        if let Some(g) = self.geometry {
            self.scroll_y += rows as f32 * g.line_h;
        }
    }

    // ------------------------------------------------------------ edits

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::backspace);
    }
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::delete_forward);
    }
    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.delete_word(false));
    }
    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.delete_word(true));
    }
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::newline);
    }
    fn newline_below(&mut self, _: &NewlineBelow, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.open_line(false));
    }
    fn newline_above(&mut self, _: &NewlineAbove, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.open_line(true));
    }
    fn indent(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::indent);
    }
    fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::outdent);
    }
    fn toggle_comment(&mut self, _: &ToggleComment, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::toggle_comment);
    }
    fn move_line_up(&mut self, _: &MoveLineUp, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.move_lines(false));
    }
    fn move_line_down(&mut self, _: &MoveLineDown, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.move_lines(true));
    }
    fn copy_line_up(&mut self, _: &CopyLineUp, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.copy_lines(false));
    }
    fn copy_line_down(&mut self, _: &CopyLineDown, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.copy_lines(true));
    }
    fn delete_line(&mut self, _: &DeleteLine, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Buffer::delete_lines);
    }
    fn select_line(&mut self, _: &SelectLine, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_line();
        self.moved(cx);
    }
    fn select_next(&mut self, _: &SelectNextOccurrence, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.add_next_occurrence();
        self.moved(cx);
    }
    fn add_caret_above(&mut self, _: &AddCaretAbove, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.add_caret_vertically(false);
        self.moved(cx);
    }
    fn add_caret_below(&mut self, _: &AddCaretBelow, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.add_caret_vertically(true);
        self.moved(cx);
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_all();
        self.caret_on = true;
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let (text, whole) = self.buffer.copy_text();
        remember_copy(&text, whole);
        bhippi_ui::outside::copy(cx, ClipboardItem::new_string(text));
    }
    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        let mut copied = (String::new(), false);
        self.edit(cx, |b| copied = b.cut());
        remember_copy(&copied.0, copied.1);
        bhippi_ui::outside::copy(cx, ClipboardItem::new_string(copied.0));
    }
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        let text = crate::textfile::normalize(&text);
        let whole = LAST_COPY
            .lock()
            .ok()
            .and_then(|last| last.as_ref().map(|(t, w)| *w && *t == text))
            .unwrap_or(false);
        self.edit(cx, |b| b.paste(&text, whole));
    }
    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.undo() {
            self.edited(cx);
        }
    }
    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.redo() {
            self.edited(cx);
        }
    }
    fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_some() {
            self.close_popup(window, cx);
        } else if self.buffer.single_selection() {
            self.moved(cx);
        } else if self.buffer.has_selection() {
            let head = self.buffer.primary().head;
            self.buffer.set_caret(head);
            self.moved(cx);
        } else {
            // Let the panel close its find bar.
            cx.propagate();
        }
    }
    fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.set_font_size(self.font_size + 1., cx);
    }
    fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.set_font_size(self.font_size - 1., cx);
    }
    fn zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.set_font_size(DEFAULT_FONT_SIZE, cx);
    }
    fn character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    // ------------------------------------------------------------ menu

    /// Right-click: the caret moves there (unless the press is inside a
    /// selection, which stays for the menu to act on), then the menu opens.
    fn on_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus);
        let at = self.offset_at(event.position);
        if !self.buffer.selections().iter().any(|s| !s.is_empty() && s.range().contains(&at)) {
            self.buffer.set_caret(at);
        }
        self.popup = Some(Popup::Menu(event.position));
        self.moved(cx);
    }

    /// It has been drawn once (it knows where its lines are).
    pub fn is_drawn(&self) -> bool {
        self.geometry.is_some()
    }

    /// The right-click menu is open.
    pub fn menu_open(&self) -> bool {
        matches!(self.popup, Some(Popup::Menu(_)))
    }

    /// For the smoke screens: the right-click menu at char `at`.
    pub fn demo_menu(&mut self, at: usize, cx: &mut Context<Self>) {
        let origin = self.range_bounds(at..at).map_or(point(px(200.), px(200.)), |b| b.origin);
        self.popup = Some(Popup::Menu(point(origin.x + px(4.), origin.y + px(8.))));
        cx.notify();
    }

    fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        window.focus(&self.focus);
        cx.notify();
    }

    /// "Attach as context": the selection (or the caret's line) for the chat.
    pub fn attach_context(&mut self, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::AttachContext(self.buffer.snippet()));
    }

    /// "Add comment": a small box under the lines to write a note in.
    pub fn open_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snippet = self.buffer.snippet();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Add a comment for the agent", cx);
            input.set_max_lines(4, cx);
            input
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &TextInputEvent, window, cx| {
                if let TextInputEvent::Submit(_) = event {
                    this.submit_comment(window, cx);
                }
            });
        input.read(cx).focus(window);
        self.popup = Some(Popup::Comment { input, snippet, _subscription: subscription });
        cx.notify();
    }

    /// For the smoke screens: a comment being written.
    pub fn demo_comment(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_comment(window, cx);
        if let Some(Popup::Comment { input, .. }) = &self.popup {
            input.update(cx, |i, cx| i.set_text(text, cx));
        }
    }

    /// The comment box's Comment (Enter): the note goes to the host.
    pub fn submit_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Popup::Comment { input, snippet, .. }) = &self.popup else { return };
        let comment = input.read(cx).text().trim().to_string();
        let snippet = snippet.clone();
        self.close_popup(window, cx);
        if !comment.is_empty() {
            cx.emit(EditorEvent::Comment { snippet, comment });
        }
    }

    /// Ctrl+G: a small box for a line number (or line:column).
    pub fn open_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.buffer.line_count();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder(format!("Go to line (1-{lines}), or line:column"), cx);
            input.set_max_lines(1, cx);
            input
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &TextInputEvent, window, cx| {
                if let TextInputEvent::Submit(text) = event {
                    let mut parts = text.trim().split([':', ',']);
                    let line = parts.next().and_then(|l| l.trim().parse::<usize>().ok());
                    let col =
                        parts.next().and_then(|c| c.trim().parse::<usize>().ok()).unwrap_or(1);
                    this.close_popup(window, cx);
                    if let Some(line) = line {
                        this.go_to(line.saturating_sub(1), col.saturating_sub(1), cx);
                    }
                }
            });
        input.read(cx).focus(window);
        self.popup = Some(Popup::GoToLine { input, _subscription: subscription });
        cx.notify();
    }

    fn go_to_line(&mut self, _: &GoToLine, window: &mut Window, cx: &mut Context<Self>) {
        self.open_go_to_line(window, cx);
    }

    /// The right-click menu, Claude's: chat items, edit history, clipboard,
    /// select all, go to line; shortcuts shown, unavailable items greyed.
    fn render_menu(&self, at: Point<Pixels>, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            if this.menu_open() {
                this.popup = None;
                cx.notify();
            }
        });
        let row = |id: &'static str,
                   label: &'static str,
                   keys: &'static str,
                   enabled: bool,
                   act: MenuAction| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .h(px(MENU_ROW_H - 2.))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS_SM))
                .text_color(if enabled { theme.text } else { theme.text_faint })
                .when(enabled, |r| {
                    r.cursor_pointer().hover(move |s| s.bg(hover)).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.popup = None;
                            window.focus(&this.focus);
                            act(this, window, cx);
                            cx.notify();
                        },
                    ))
                })
                .child(div().flex_1().min_w_0().child(label))
                .when(!keys.is_empty(), |r| {
                    r.child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(keys),
                    )
                })
        };
        let (undo, redo) = (self.buffer.can_undo(), self.buffer.can_redo());
        let menu = kit::popover("code-editor-menu", theme)
            .w(px(236.))
            .on_mouse_down_out(close)
            .when(!self.calm, |menu| {
                menu.child(row("cem-attach", "Attach as context", "", true, |this, _, cx| {
                    this.attach_context(cx)
                }))
                .child(row("cem-comment", "Add comment", "", true, |this, window, cx| {
                    this.open_comment(window, cx)
                }))
                .child(kit::menu_separator(theme))
            })
            .child(row("cem-undo", "Undo", "Ctrl+Z", undo, |this, window, cx| {
                this.undo(&Undo, window, cx)
            }))
            .child(row("cem-redo", "Redo", "Ctrl+Y", redo, |this, window, cx| {
                this.redo(&Redo, window, cx)
            }))
            .child(kit::menu_separator(theme))
            .child(row("cem-cut", "Cut", "Ctrl+X", true, |this, window, cx| {
                this.cut(&Cut, window, cx)
            }))
            .child(row("cem-copy", "Copy", "Ctrl+C", true, |this, window, cx| {
                this.copy(&Copy, window, cx)
            }))
            .child(row("cem-paste", "Paste", "Ctrl+V", true, |this, window, cx| {
                this.paste(&Paste, window, cx)
            }))
            .child(kit::menu_separator(theme))
            .child(row("cem-select-all", "Select all", "Ctrl+A", true, |this, window, cx| {
                this.select_all(&SelectAll, window, cx)
            }))
            .child(kit::menu_separator(theme))
            .child(row("cem-go-to-line", "Go to line", "Ctrl+G", true, |this, window, cx| {
                this.open_go_to_line(window, cx)
            }));
        bhippi_ui::layer(anchored().position(at).snap_to_window_with_margin(px(8.)).child(menu))
            .with_priority(1)
            .into_any_element()
    }

    /// The comment box under its lines, or the Go to line box at the top.
    fn render_box(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let g = self.geometry?;
        let left = g.text_x - f32::from(g.bounds.origin.x);
        let width = (f32::from(g.bounds.size.width) - left - 24.).clamp(160., 460.);
        let field = |input: &Entity<TextInput>| {
            div()
                .px(px(SPACE_SM))
                .py(px(4.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg)
                .cursor(CursorStyle::IBeam)
                .child(input.clone())
        };
        match self.popup.as_ref()? {
            Popup::Menu(_) => None,
            Popup::Comment { input, snippet, .. } => {
                let last = snippet.last_line.saturating_sub(1).min(self.buffer.line_count() - 1);
                let end_row = self.row_x(self.buffer.line_end(last)).0;
                let top = (end_row + 1) as f32 * g.line_h - self.scroll_y + 2.;
                let lines = if snippet.last_line > snippet.first_line {
                    format!("Comment on lines {}-{}", snippet.first_line, snippet.last_line)
                } else {
                    format!("Comment on line {}", snippet.first_line)
                };
                let card = kit::popover("code-editor-comment", theme)
                    .absolute()
                    .top(px(top))
                    .left(px(left))
                    .w(px(width))
                    .p(px(SPACE_MD))
                    .gap(px(SPACE_SM))
                    .cursor(CursorStyle::Arrow)
                    .key_context(POPUP_CONTEXT)
                    .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(lines))
                    .child(field(input))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(SPACE_SM))
                            .child(
                                kit::outline_button("cec-cancel", None, "Cancel", theme).on_click(
                                    cx.listener(|this, _, window, cx| this.close_popup(window, cx)),
                                ),
                            )
                            .child(
                                kit::outline_button("cec-add", None, "Comment", theme).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.submit_comment(window, cx)
                                    }),
                                ),
                            ),
                    );
                Some(card.into_any_element())
            }
            Popup::GoToLine { input, .. } => Some(
                kit::popover("code-editor-go-to-line", theme)
                    .absolute()
                    .top(px(8.))
                    .right(px(20.))
                    .w(px(width.min(320.)))
                    .cursor(CursorStyle::Arrow)
                    .key_context(POPUP_CONTEXT)
                    .child(field(input))
                    .into_any_element(),
            ),
        }
    }

    // ------------------------------------------------------------ mouse

    /// The char offset under a window position.
    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let Some(g) = self.geometry else { return 0 };
        let y = f32::from(position.y) - f32::from(g.bounds.origin.y) + self.scroll_y;
        let row = ((y / g.line_h).floor().max(0.) as usize).min(self.row_count() - 1);
        let x = f32::from(position.x) - g.text_x + self.scroll_x;
        let col = (x / g.char_w).round().max(0.) as usize;
        self.at_row_x(row, col)
    }

    fn in_gutter(&self, position: Point<Pixels>) -> bool {
        self.geometry.is_some_and(|g| f32::from(position.x) < g.text_x - 4.)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus);
        if self.press_bar(event.position, cx) {
            return;
        }
        let at = self.offset_at(event.position);
        if self.in_gutter(event.position) {
            let line = self.buffer.char_to_line(at);
            self.drag = Some(Drag::Lines(line));
            self.select_lines(line, line);
        } else if event.modifiers.alt && event.click_count == 1 {
            self.buffer.add_selection(Selection::caret(at));
            self.drag = Some(Drag::Chars(at));
        } else if event.modifiers.shift {
            let anchor = self.buffer.primary().anchor;
            self.buffer.set_selections(vec![Selection::new(anchor, at)]);
            self.drag = Some(Drag::Chars(anchor));
        } else {
            match event.click_count {
                2 => {
                    let word = movement::word_range(&self.buffer, at);
                    let word = if word.is_empty() { at..at } else { word };
                    self.buffer.set_selections(vec![Selection::new(word.start, word.end)]);
                    self.drag = Some(Drag::Words(word));
                }
                n if n >= 3 => {
                    let line = self.buffer.char_to_line(at);
                    self.select_lines(line, line);
                    self.drag = Some(Drag::Lines(line));
                }
                _ => {
                    self.buffer.set_caret(at);
                    self.drag = Some(Drag::Chars(at));
                }
            }
        }
        self.moved(cx);
    }

    /// A press on a scrollbar: on the thumb it grabs it, on the track it
    /// jumps there (and keeps the thumb under the pointer). True when it was one.
    fn press_bar(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let (x, y) = (f32::from(position.x), f32::from(position.y));
        for (vertical, bar) in [(true, self.bars.0), (false, self.bars.1)] {
            let Some(bar) = bar else { continue };
            let (along, across) = if vertical { (y, x) } else { (x, y) };
            let in_band = across >= bar.across.0 && across <= bar.across.1;
            if !in_band || along < bar.start || along > bar.start + bar.track {
                continue;
            }
            let scroll = if vertical { self.scroll_y } else { self.scroll_x };
            let thumb_start = bar.thumb_start(scroll);
            let grab = if (thumb_start..=thumb_start + bar.thumb).contains(&along) {
                along - thumb_start
            } else {
                let grab = bar.thumb / 2.;
                let to = bar.scroll_for(along - grab);
                if vertical {
                    self.scroll_y = to
                } else {
                    self.scroll_x = to
                }
                self.clamp_scroll();
                grab
            };
            self.drag = Some(Drag::Bar { vertical, grab });
            cx.notify();
            return true;
        }
        false
    }

    fn select_lines(&mut self, a: usize, b: usize) {
        let (first, last) = (a.min(b), a.max(b));
        let start = self.buffer.line_start(first);
        let end = if last + 1 < self.buffer.line_count() {
            self.buffer.line_start(last + 1)
        } else {
            self.buffer.len()
        };
        let sel = if b < a { Selection::new(end, start) } else { Selection::new(start, end) };
        self.buffer.set_selections(vec![sel]);
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.clone() else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        if let Drag::Bar { vertical, grab } = drag {
            let bar = if vertical { self.bars.0 } else { self.bars.1 };
            if let Some(bar) = bar {
                let along = if vertical {
                    f32::from(event.position.y)
                } else {
                    f32::from(event.position.x)
                };
                let to = bar.scroll_for(along - grab);
                if vertical {
                    self.scroll_y = to
                } else {
                    self.scroll_x = to
                }
                self.clamp_scroll();
                cx.notify();
            }
            return;
        }
        let at = self.offset_at(event.position);
        let mut sels = self.buffer.selections().to_vec();
        let ix = self.buffer.primary_index();
        let new = match drag {
            Drag::Chars(anchor) => Selection::new(anchor, at),
            Drag::Words(word) => {
                let here = movement::word_range(&self.buffer, at);
                if at < word.start {
                    Selection::new(word.end, here.start.min(at))
                } else {
                    Selection::new(word.start, here.end.max(at))
                }
            }
            Drag::Lines(line) => {
                let to = self.buffer.char_to_line(at);
                self.select_lines(line, to);
                self.moved(cx);
                return;
            }
            // Handled above.
            Drag::Bar { .. } => return,
        };
        sels.remove(ix);
        sels.push(new);
        self.buffer.set_selections(sels);
        self.moved(cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.drag = None;
    }

    fn on_scroll(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A mouse wheel's notch glides; a trackpad's fine steps go through.
        if let Some(distance) = bhippi_ui::glide::notch_distance(event, 20.) {
            cx.stop_propagation();
            let (this, glide) = (cx.weak_entity(), self.glide.clone());
            // Deferred: the first step updates this view, which is in use here.
            window.defer(cx, move |window, cx| {
                glide.push(distance, window, cx, move |by, _, cx| {
                    this.update(cx, |this, cx| this.glide_by(by, cx)).unwrap_or(false)
                });
            });
            return;
        }
        let line_h = self.geometry.map_or(20., |g| g.line_h);
        let delta = event.delta.pixel_delta(px(line_h));
        let (mut dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        let mut dy = dy;
        if event.modifiers.shift && dx == 0. {
            dx = dy;
            dy = 0.;
        }
        self.scroll_x -= dx;
        self.scroll_y -= dy;
        self.clamp_scroll();
        cx.stop_propagation();
        cx.notify();
    }

    /// One step of a wheel glide; false at the end of the file.
    fn glide_by(&mut self, by: f32, cx: &mut Context<Self>) -> bool {
        let before = self.scroll_y;
        self.scroll_y += by;
        self.clamp_scroll();
        let moved = self.scroll_y != before;
        if moved {
            cx.notify();
        }
        moved
    }

    fn clamp_scroll(&mut self) {
        let Some(g) = self.geometry else { return };
        let height = f32::from(g.bounds.size.height);
        let content = (self.row_count() as f32 + OVERSCROLL_LINES) * g.line_h;
        self.scroll_y = self.scroll_y.min((content - height).max(0.)).max(0.);
        if self.wrap {
            self.scroll_x = 0.;
            return;
        }
        let text_w = f32::from(g.bounds.size.width) - (g.text_x - f32::from(g.bounds.origin.x));
        let wide = (self.widest.min(MAX_DRAWN_COLS) as f32 + 4.) * g.char_w;
        self.scroll_x = self.scroll_x.min((wide - text_w).max(0.)).max(0.);
    }

    // ------------------------------------------------------------ frame

    fn sync_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            self.blink = None;
            self.caret_on = true;
            return;
        }
        let key = (self.buffer.version(), self.buffer.primary().head);
        if self.blink.is_some() && key == self.blink_key && !self.blink_paused {
            return;
        }
        self.blink_key = key;
        self.blink_paused = false;
        self.caret_on = true;
        self.blink = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK).await;
                // Each blink redraws the window: none while Bhippi is in the
                // background (the caret stays shown; it starts again on return).
                let go_on = this.update_in(cx, |this, window, cx| {
                    if window.is_window_active() {
                        this.caret_on = !this.caret_on;
                    } else {
                        this.caret_on = true;
                        this.blink_paused = true;
                    }
                    cx.notify();
                    !this.blink_paused
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Scrolls to the line that somebody asked for, if it is not seen: the
    /// last part of a long way is glided. `before`: it was drawn already.
    fn bring_now(&mut self, before: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(line), Some(g)) = (self.bring.take(), self.geometry) else { return };
        let row = self.line_first_row(line.min(self.buffer.line_count() - 1));
        let (y, height) = (row as f32 * g.line_h, f32::from(g.bounds.size.height));
        let room = g.line_h.min(height / 4.);
        if y >= self.scroll_y + room && y + g.line_h <= self.scroll_y + height - room {
            return;
        }
        let from = self.scroll_y;
        self.glide.stop();
        self.scroll_y = y - (height * 0.4).round();
        self.clamp_scroll();
        let way = self.scroll_y - from;
        if !before || !bhippi_ui::status::motion(cx) || way == 0. {
            return;
        }
        let way = way.clamp(-FAR, FAR);
        self.scroll_y -= way;
        let (this, glide) = (cx.weak_entity(), self.glide.clone());
        window.defer(cx, move |window, cx| {
            glide.push(way, window, cx, move |by, _, cx| {
                this.update(cx, |this, cx| this.glide_by(by, cx)).unwrap_or(false)
            });
        });
    }

    /// Lays out the visible rows and everything drawn with them.
    fn frame(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Frame {
        let theme = active_theme(window, cx);
        let colors = if self.calm { EditorColors::calm(&theme) } else { EditorColors::new(&theme) };
        let before = self.geometry.is_some();
        let family = mono_family(cx);
        let mono = font(family);
        let font_size = px(self.font_size);
        let run = |len: usize, color: Hsla| TextRun {
            len,
            font: mono.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text_system = window.text_system().clone();
        let char_w = f32::from(
            text_system
                .shape_line("0000000000".into(), font_size, &[run(10, colors.text.into())], None)
                .width,
        ) / 10.;
        let line_h = (self.font_size * 1.5).round();
        let line_count = self.buffer.line_count();
        let digits = line_count.to_string().len().max(3);
        let gutter_w = (digits as f32 + 1.) * char_w + 28.;
        let origin_x = f32::from(bounds.origin.x);
        let origin_y = f32::from(bounds.origin.y);
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let text_x = origin_x + gutter_w;
        let text_w = width - gutter_w;
        // Another width or size of the letters: what is read stays in place.
        let cols = ((text_w - 14.) / char_w.max(1.)).floor().max(8.) as usize;
        let same = self.geometry.is_some_and(|g| g.line_h == line_h)
            && self.wrap_map.as_ref().is_none_or(|m| m.cols() == cols);
        let top = if same { None } else { self.top() };
        self.geometry = Some(Geometry { bounds, text_x, char_w, line_h });
        self.measure();
        self.wrap_to(cols);
        self.put_top(top);

        // Syntax tree up to date with the edits.
        let edits = self.buffer.take_syntax_edits();
        self.syntax.edit(&edits);
        self.syntax.reparse(self.buffer.rope());

        // Keep the caret in sight.
        let tab = self.buffer.tab_size;
        if self.autoscroll {
            let (row, xcol) = self.row_x(self.buffer.primary().head);
            let x = xcol as f32 * char_w;
            let y = row as f32 * line_h;
            if self.center {
                if y < self.scroll_y || y + line_h > self.scroll_y + height {
                    self.scroll_y = y - height / 3.;
                }
            } else if y < self.scroll_y {
                self.scroll_y = y;
            } else if y + line_h > self.scroll_y + height {
                self.scroll_y = y + line_h - height;
            }
            let margin = 4. * char_w;
            if x < self.scroll_x + margin {
                self.scroll_x = (x - margin).max(0.);
            } else if x > self.scroll_x + text_w - margin {
                self.scroll_x = x - text_w + margin;
            }
            self.autoscroll = false;
            self.center = false;
        }
        self.bring_now(before, window, cx);
        self.clamp_scroll();
        let (scroll_x, scroll_y) = (self.scroll_x, self.scroll_y);

        let row_count = self.row_count();
        let last = (((scroll_y + height) / line_h).ceil() as usize + 1).min(row_count);
        let first = ((scroll_y / line_h).floor().max(0.) as usize).min(last);
        let row_top = |row: usize| origin_y + row as f32 * line_h - scroll_y;
        let col_x = |col: usize| text_x + col as f32 * char_w - scroll_x;
        let rows: Vec<(usize, Row)> = (first..last).map(|r| (r, self.row(r))).collect();
        let first_line = rows.first().map_or(0, |(_, r)| r.line);
        let last_line = rows.last().map_or(0, |(_, r)| r.line);
        // What is said about lines that are not seen costs nothing more.
        let seen = |l: &&LineLook| l.lines.start <= last_line && l.lines.end > first_line;
        let looks: Vec<&LineLook> = self.looks.iter().filter(seen).collect();

        let focused = self.focus.is_focused(window);
        let mut under: Vec<PaintQuad> = Vec::new();
        let mut over: Vec<PaintQuad> = Vec::new();
        let rope = self.buffer.rope();

        // The grounds of single lines, one for all rows that belong together.
        for (ix, look) in looks.iter().enumerate() {
            let Some(ground) = look.ground else { continue };
            // Where two of them meet, the later one is on top.
            let mine = |line: usize| {
                let over = &looks[ix + 1..];
                look.lines.contains(&line)
                    && !over.iter().any(|l| l.ground.is_some() && l.lines.contains(&line))
            };
            for run in runs_of(&rows, mine) {
                let top = point(px(text_x - 2.), px(row_top(run.start)));
                let high = run.len() as f32 * line_h;
                let quad = fill(Bounds::new(top, size(px(text_w - 12.), px(high))), ground);
                under.push(quad.corner_radii(px(3.)));
            }
        }

        // The caret rows (only for carets, as VS Code).
        let primary = self.buffer.primary();
        for s in self.buffer.selections().iter().filter(|s| s.is_empty()) {
            let row = self.row_x(s.head).0;
            if (first..last).contains(&row) {
                under.push(fill(
                    Bounds::new(point(px(origin_x), px(row_top(row))), size(px(width), px(line_h))),
                    colors.current_line,
                ));
            }
        }

        // Ranges painted as boxes behind the text: find matches, selections, bracket pair.
        let boxes = |range: Range<usize>, color: Hsla, quads: &mut Vec<PaintQuad>| {
            for (row, Row { line, chars, last, hang }) in &rows {
                let ls = self.buffer.line_start(*line);
                let (rs, re) = (ls + chars.start, ls + chars.end);
                if range.end < rs || range.start > re {
                    continue;
                }
                let a = range.start.max(rs);
                let b = range.end.min(re);
                // The line break is selected too when the range runs past it.
                let with_break = *last && range.end > re && *line + 1 < line_count;
                if b < a || (a == b && !with_break) {
                    continue;
                }
                let col = |at: usize| hang + self.cols_between(*line, chars.start, at - ls);
                let (x0, x1) = (col(a), col(b) + usize::from(with_break));
                if x1 <= x0 {
                    continue;
                }
                quads.push(fill(
                    Bounds::new(
                        point(px(col_x(x0)), px(row_top(*row))),
                        size(px((x1 - x0) as f32 * char_w), px(line_h)),
                    ),
                    color,
                ));
            }
        };
        let visible_chars = self.buffer.line_start(first_line)..if last_line + 1 < line_count {
            self.buffer.line_start(last_line + 1)
        } else {
            self.buffer.len()
        };
        for (ix, m) in self.matches.iter().enumerate() {
            if m.end < visible_chars.start || m.start > visible_chars.end {
                continue;
            }
            let current = self.current_match == Some(ix);
            let color = if current { colors.find_current } else { colors.find_match };
            boxes(m.clone(), color.into(), &mut under);
        }
        let selection_color: Hsla =
            if focused { colors.selection.into() } else { colors.selection_inactive.into() };
        for s in self.buffer.selections() {
            if !s.is_empty() {
                boxes(s.range(), selection_color, &mut under);
            }
        }
        if focused && let Some((a, b)) = self.buffer.matching_bracket() {
            for at in [a, b] {
                boxes(at..at + 1, Hsla::from(colors.bracket_border).opacity(0.35), &mut under);
            }
        }

        // The rows' text, coloured: runs are built once per line, then cut per row.
        // The chars of each line that are read to draw it: the whole line,
        // or for a very long one only what its rows on screen show.
        let window = |line: usize| -> Range<usize> {
            let len = self.buffer.line_len(line);
            if len <= LONG_LINE {
                return 0..len;
            }
            let mine = rows.iter().map(|(_, r)| r).filter(|r| r.line == line);
            let start = mine.clone().map(|r| r.chars.start).min().unwrap_or(0);
            let end = mine.map(|r| r.chars.end).max().unwrap_or(len);
            // Unwrapped, a row is the whole line: only its drawn columns.
            start..if self.wrap { end } else { end.min(start + MAX_DRAWN_COLS + 1) }
        };
        let (byte_start, byte_end) = if rows.is_empty() {
            (0, 0)
        } else {
            let (first, last) = (window(first_line), window(last_line));
            let a = self.buffer.line_start(first_line) + first.start;
            let b = (self.buffer.line_start(last_line) + last.end + 1).min(self.buffer.len());
            (rope.char_to_byte(a), rope.char_to_byte(b.max(a)))
        };
        let spans = self.syntax.highlights(rope, byte_start..byte_end);
        let mut span_ix = 0;
        let mut lines: Vec<(Point<Pixels>, ShapedLine)> = Vec::new();
        let marked = self.marked.clone();
        let mut cached: Option<DrawnLine> = None;
        for (row, Row { line, chars, hang, .. }) in &rows {
            if cached.as_ref().is_none_or(|c| c.line != *line) {
                let win = window(*line);
                let win_start = self.buffer.line_start(*line) + win.start;
                let raw = if win.len() == self.buffer.line_len(*line) {
                    self.buffer.line_text(*line)
                } else {
                    self.buffer.slice(win_start..win_start + win.len())
                };
                let line_byte = rope.char_to_byte(win_start);
                let (mut shown, offsets) = expand_tabs(&raw, tab);
                // Shown byte offset of each source byte boundary.
                let mut src_to_shown = Vec::with_capacity(raw.len() + 1);
                for (ci, c) in raw.chars().enumerate() {
                    for _ in 0..c.len_utf8() {
                        src_to_shown.push(offsets[ci]);
                    }
                }
                src_to_shown.push(shown.len());
                let mut cut = shown.len();
                if !self.wrap && shown.chars().count() > MAX_DRAWN_COLS {
                    cut = shown.char_indices().nth(MAX_DRAWN_COLS).map_or(shown.len(), |(i, _)| i);
                    shown.truncate(cut);
                }
                let mut runs: Vec<TextRun> = Vec::new();
                let mut pos = 0usize;
                let line_end_byte = line_byte + raw.len();
                while span_ix < spans.len() && spans[span_ix].0.end <= line_byte {
                    span_ix += 1;
                }
                let mut k = span_ix;
                while k < spans.len() && spans[k].0.start < line_end_byte {
                    let (r, hl) = &spans[k];
                    let s = src_to_shown[r.start.max(line_byte) - line_byte].min(cut);
                    let e = src_to_shown[r.end.min(line_end_byte) - line_byte].min(cut);
                    if s > pos {
                        runs.push(run(s - pos, colors.text.into()));
                    }
                    if e > s.max(pos) {
                        runs.push(run(e - s.max(pos), colors.syntax(*hl).into()));
                        pos = e;
                    }
                    k += 1;
                }
                if pos < shown.len() {
                    runs.push(run(shown.len() - pos, colors.text.into()));
                }
                // The IME's composition is underlined.
                if let Some(m) = marked.as_ref() {
                    let ls = win_start;
                    let le = ls + raw.chars().count();
                    if m.start <= le && m.end >= ls && !m.is_empty() {
                        let a = offsets[m.start.max(ls) - ls].min(cut);
                        let b = offsets[m.end.min(le) - ls].min(cut);
                        runs = underline_runs(runs, a..b, colors.text.into());
                    }
                }
                let mut offsets = offsets;
                for o in &mut offsets {
                    *o = (*o).min(cut);
                }
                cached = Some(DrawnLine { line: *line, from: win.start, shown, offsets, runs });
            }
            let Some(DrawnLine { from, shown, offsets, runs, .. }) = cached.as_ref() else {
                continue;
            };
            let a = offsets[chars.start.saturating_sub(*from).min(offsets.len() - 1)];
            let b = offsets[chars.end.saturating_sub(*from).min(offsets.len() - 1)];
            if b <= a {
                continue;
            }
            let text = shown[a..b].to_string();
            let row_runs = slice_runs(runs, a..b);
            let shaped =
                text_system.shape_line(SharedString::from(text), font_size, &row_runs, None);
            lines.push((point(px(col_x(*hang)), px(row_top(*row))), shaped));
        }

        // Gutter numbers (on a line's first row) and problem marks.
        let active_lines: Vec<usize> =
            self.buffer.selections().iter().map(|s| self.buffer.char_to_line(s.head)).collect();
        let mut gutter: Vec<(Point<Pixels>, ShapedLine)> = Vec::new();
        let mut gutter_quads: Vec<PaintQuad> = Vec::new();
        // The small bars: each as long as the line it stands at.
        for look in &looks {
            let Some(bar) = look.bar else { continue };
            for line in look.lines.clone().filter(|l| (first_line..=last_line).contains(l)) {
                let Some(run) = runs_of(&rows, |l| l == line).pop() else { continue };
                let off = (line_h * 0.21).round();
                let (top, high) = (row_top(run.start) + off, run.len() as f32 * line_h - 2. * off);
                gutter_quads.push(
                    fill(
                        Bounds::new(
                            point(px(origin_x + gutter_w - 9.), px(top)),
                            size(px(3.), px(high)),
                        ),
                        bar,
                    )
                    .corner_radii(px(1.5)),
                );
            }
        }
        for (row, Row { line, chars, .. }) in &rows {
            if chars.start != 0 {
                continue;
            }
            let number = (line + 1).to_string();
            let mark = self.marks.iter().filter(|m| m.line == *line).map(|m| m.severity).min();
            let bar = looks.iter().filter(|l| l.lines.contains(line)).find_map(|l| l.bar);
            let color: Hsla = match mark {
                Some(Severity::Error) => colors.error.into(),
                Some(Severity::Warning) => colors.warning.into(),
                _ if bar.is_some() || active_lines.contains(line) => colors.gutter_active.into(),
                _ => colors.gutter_text.into(),
            };
            let len = number.len();
            let shaped = text_system.shape_line(number.into(), font_size, &[run(len, color)], None);
            let x = origin_x + gutter_w - 16. - len as f32 * char_w;
            gutter.push((point(px(x), px(row_top(*row))), shaped));
            if let Some(severity) = mark {
                let dot: Hsla = match severity {
                    Severity::Error => colors.error.into(),
                    Severity::Warning => colors.warning.into(),
                    Severity::Info => colors.info.into(),
                };
                let d = 6.;
                gutter_quads.push(
                    fill(
                        Bounds::new(
                            point(px(origin_x + 6.), px(row_top(*row) + (line_h - d) / 2.)),
                            size(px(d), px(d)),
                        ),
                        dot,
                    )
                    .corner_radii(px(d / 2.)),
                );
            }
        }

        // Other chats' lines: a bar between the numbers and the text, and the
        // chat's two-letter badge in place of the first row's number, so the
        // code itself is never covered.
        let mut agent_pills: Vec<(PaintQuad, Point<Pixels>, ShapedLine)> = Vec::new();
        for mark in &self.agents {
            let green: Hsla = gpui::rgba(AGENT_GREEN).into();
            let bar = if mark.editing { green } else { green.opacity(0.45) };
            let mut labelled = false;
            for (row, Row { line, .. }) in &rows {
                if !mark.lines.contains(line) {
                    continue;
                }
                gutter_quads.push(fill(
                    Bounds::new(
                        point(px(origin_x + gutter_w - 8.), px(row_top(*row))),
                        size(px(3.), px(line_h)),
                    ),
                    bar,
                ));
                if labelled {
                    continue;
                }
                labelled = true;
                let top = row_top(*row);
                gutter.retain(|(origin, _)| f32::from(origin.y) != top);
                let text = mark.badge.clone();
                let len = text.len();
                let ink: Hsla = if mark.editing { gpui::rgba(0xffffffff).into() } else { green };
                let small = font_size * 0.78;
                let shaped = text_system.shape_line(text, small, &[run(len, ink)], None);
                let pill_h = (line_h - 4.).clamp(12., 18.);
                let pill_w = f32::from(shaped.width) + 8.;
                let right = origin_x + gutter_w - 12.;
                let x = (right - pill_w).max(origin_x + 2.);
                let y = top + (line_h - pill_h) / 2.;
                let bounds = Bounds::new(point(px(x), px(y)), size(px(pill_w), px(pill_h)));
                let pill = if mark.editing {
                    fill(
                        bounds,
                        gpui::linear_gradient(
                            90.,
                            gpui::linear_color_stop(gpui::rgba(AGENT_PILL_LEFT), 0.),
                            gpui::linear_color_stop(gpui::rgba(AGENT_PILL_RIGHT), 1.),
                        ),
                    )
                } else {
                    fill(bounds, green.opacity(0.16))
                }
                .corner_radii(px(pill_h / 2.));
                let text_y = top + (line_h - f32::from(small) * 1.3) / 2.;
                agent_pills.push((pill, point(px(x + 4.), px(text_y)), shaped));
            }
        }

        // Carets.
        if focused && self.caret_on {
            for s in self.buffer.selections() {
                let (row, x) = self.row_x(s.head);
                if !(first..last).contains(&row) {
                    continue;
                }
                let w = if *s == primary { 2. } else { 1.5 };
                over.push(fill(
                    Bounds::new(
                        point(px(col_x(x) - 0.5), px(row_top(row))),
                        size(px(w), px(line_h)),
                    ),
                    colors.caret,
                ));
            }
        }

        // Scrollbar thumbs (drawn only when there is something to scroll).
        let mut bars: Vec<PaintQuad> = Vec::new();
        let content_h = (row_count as f32 + OVERSCROLL_LINES) * line_h;
        // Too small a view gets none: a thumb would sit on whatever is next to it.
        let roomy = height >= 3. * line_h && text_w >= 6. * char_w;
        self.bars = (None, None);
        if roomy && content_h > height + 1. {
            let thumb_h = (height * height / content_h).max(24.);
            self.bars.0 = Some(Bar {
                start: origin_y,
                track: height,
                across: (origin_x + width - 14., origin_x + width),
                thumb: thumb_h,
                max: content_h - height,
            });
            let y = origin_y + (height - thumb_h) * (scroll_y / (content_h - height)).clamp(0., 1.);
            bars.push(
                fill(
                    Bounds::new(
                        point(px(origin_x + width - 10.), px(y)),
                        size(px(8.), px(thumb_h)),
                    ),
                    colors.scrollbar,
                )
                .corner_radii(px(4.)),
            );
            // Other chats' lines on the track.
            for mark in &self.agents {
                let row = self.line_first_row(mark.lines.start);
                let y = origin_y + height * (row as f32 / row_count.max(1) as f32);
                bars.push(fill(
                    Bounds::new(point(px(origin_x + width - 6.), px(y)), size(px(6.), px(3.))),
                    gpui::rgba(AGENT_GREEN),
                ));
            }
            // Problems on the track.
            for m in &self.marks {
                let row = self.line_first_row(m.line);
                let y = origin_y + height * (row as f32 / row_count.max(1) as f32);
                let c = if m.severity == Severity::Error { colors.error } else { colors.warning };
                bars.push(fill(
                    Bounds::new(point(px(origin_x + width - 6.), px(y)), size(px(6.), px(2.))),
                    c,
                ));
            }
        }
        let content_w = (self.widest.min(MAX_DRAWN_COLS) as f32 + 4.) * char_w;
        if roomy && !self.wrap && content_w > text_w + 1. {
            let thumb_w = (text_w * text_w / content_w).max(24.);
            self.bars.1 = Some(Bar {
                start: text_x,
                track: text_w,
                across: (origin_y + height - 14., origin_y + height),
                thumb: thumb_w,
                max: content_w - text_w,
            });
            let x = text_x + (text_w - thumb_w) * (scroll_x / (content_w - text_w)).clamp(0., 1.);
            bars.push(
                fill(
                    Bounds::new(
                        point(px(x), px(origin_y + height - 10.)),
                        size(px(thumb_w), px(8.)),
                    ),
                    colors.scrollbar,
                )
                .corner_radii(px(4.)),
            );
        }

        let text_bounds = Bounds::new(
            point(px(text_x - 2.), bounds.origin.y),
            size(px((text_w + 2.).max(0.)), bounds.size.height),
        );
        Frame {
            bg: colors.bg.into(),
            line_h,
            text_bounds,
            under,
            lines,
            over,
            gutter,
            gutter_quads,
            bars,
            agent_pills,
            focus: self.focus.clone(),
        }
    }

    /// The window bounds of a char range's first row (for the IME window).
    fn range_bounds(&self, range: Range<usize>) -> Option<Bounds<Pixels>> {
        let g = self.geometry?;
        let (row, x) = self.row_x(range.start);
        let (end_row, end_x) = self.row_x(range.end);
        let left = g.text_x + x as f32 * g.char_w - self.scroll_x;
        let y = f32::from(g.bounds.origin.y) + row as f32 * g.line_h - self.scroll_y;
        let w = if end_row == row { (end_x.saturating_sub(x)) as f32 * g.char_w } else { 2. };
        Some(Bounds::new(point(px(left), px(y)), size(px(w.max(2.)), px(g.line_h))))
    }

    // ------------------------------------------------------------ rows

    /// Soft wrap is on.
    pub fn wrap(&self) -> bool {
        self.wrap
    }

    pub fn set_wrap(&mut self, on: bool, cx: &mut Context<Self>) {
        self.wrap = on;
        self.wrap_map = None;
        self.scroll_x = 0.;
        self.autoscroll = true;
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    fn toggle_wrap(&mut self, _: &ToggleWrap, _: &mut Window, cx: &mut Context<Self>) {
        self.set_wrap(!self.wrap, cx);
    }

    /// The rows for a view of so many columns.
    fn wrap_to(&mut self, cols: usize) {
        if !self.wrap {
            self.wrap_map = None;
            return;
        }
        let tab = self.buffer.tab_size;
        let deeper = if self.buffer.lang.is_prose() { 0 } else { tab };
        match &mut self.wrap_map {
            Some(map) if map.style() == (tab, deeper) => map.set_cols(self.buffer.rope(), cols),
            map => *map = Some(WrapMap::new(self.buffer.rope(), tab, cols, deeper)),
        }
    }

    fn row_count(&self) -> usize {
        match &self.wrap_map {
            Some(map) => map.rows(),
            None => self.buffer.line_count(),
        }
    }

    fn line_first_row(&self, line: usize) -> usize {
        self.wrap_map.as_ref().map_or(line, |m| m.line_row(line))
    }

    fn row(&self, row: usize) -> Row {
        match &self.wrap_map {
            Some(map) => {
                let (line, seg) = map.row_line(row);
                let line = line.min(self.buffer.line_count() - 1);
                let chars = map.segment_range(line, seg, self.buffer.line_len(line));
                Row { line, chars, last: map.is_last_segment(line, seg), hang: map.hang(line, seg) }
            }
            None => {
                let line = row.min(self.buffer.line_count() - 1);
                Row { line, chars: 0..self.buffer.line_len(line), last: true, hang: 0 }
            }
        }
    }

    /// The row a char offset is on, and the column it is drawn at there.
    fn row_x(&self, at: usize) -> (usize, usize) {
        let (line, col) = self.buffer.line_col(at);
        let (row, start, hang) = match &self.wrap_map {
            Some(map) => {
                let (seg, start) = map.segment_of(line, col);
                (map.line_row(line) + seg, start, map.hang(line, seg))
            }
            None => (line, 0, 0),
        };
        (row, hang + self.cols_between(line, start, col))
    }

    /// Display columns from char `from` to char `to` of `line` (`from` is
    /// where a row starts). A very long line is read only between the two.
    fn cols_between(&self, line: usize, from: usize, to: usize) -> usize {
        let tab = self.buffer.tab_size;
        if self.buffer.line_len(line) > LONG_LINE {
            let start = self.buffer.line_start(line);
            let to = to.max(from);
            return line_width(self.buffer.rope().slice(start + from..start + to).chars(), tab);
        }
        let text = self.buffer.line_text(line);
        display_col(&text, to, tab).saturating_sub(display_col(&text, from, tab))
    }

    /// The char offset nearest display column `x` of `row`.
    fn at_row_x(&self, row: usize, x: usize) -> usize {
        let Row { line, chars: span, last, hang } = self.row(row);
        let x = x.saturating_sub(hang);
        let tab = self.buffer.tab_size;
        let mut c = if self.buffer.line_len(line) > LONG_LINE {
            // Only the row itself is read.
            let start = self.buffer.line_start(line);
            let shown_end = if self.wrap { span.end } else { span.end.min(x + 1) };
            let text = self.buffer.slice(start + span.start..start + shown_end);
            span.start + char_for_display_col(&text, x, tab)
        } else {
            let text = self.buffer.line_text(line);
            let base = display_col(&text, span.start, tab);
            char_for_display_col(&text, base + x, tab)
        }
        .clamp(span.start, span.end);
        // The end of a wrapped row is the start of the next one.
        if !last && c >= span.end && span.end > span.start {
            c = span.end - 1;
        }
        self.buffer.line_start(line) + c
    }

    fn utf16_to_char(&self, utf16: usize) -> usize {
        let rope = self.buffer.rope();
        rope.utf16_cu_to_char(utf16.min(rope.len_utf16_cu()))
    }

    fn char_to_utf16(&self, at: usize) -> usize {
        let rope = self.buffer.rope();
        rope.char_to_utf16_cu(at.min(rope.len_chars()))
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.utf16_to_char(range.start);
        start..self.utf16_to_char(range.end).max(start)
    }
}

fn remember_copy(text: &str, whole: bool) {
    if let Ok(mut last) = LAST_COPY.lock() {
        *last = Some((text.to_string(), whole));
    }
}

fn widest_line(buffer: &Buffer) -> usize {
    let tab = buffer.tab_size;
    let rope = buffer.rope();
    // Very long files: the first lines give a good enough estimate.
    rope.lines().take(50_000).map(|l| line_width(l.chars(), tab)).max().unwrap_or(0)
}

/// The part of `runs` covering `range` (bytes of the text they style).
fn slice_runs(runs: &[TextRun], range: Range<usize>) -> Vec<TextRun> {
    let mut out = Vec::new();
    let mut at = 0;
    for run in runs {
        let (s, e) = (at, at + run.len);
        at = e;
        let (a, b) = (s.max(range.start), e.min(range.end));
        if b > a {
            out.push(TextRun { len: b - a, ..run.clone() });
        }
    }
    out
}

/// Splits `runs` so `range` (shown bytes) is underlined.
fn underline_runs(runs: Vec<TextRun>, range: Range<usize>, color: Hsla) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs {
        let (s, e) = (at, at + run.len);
        at = e;
        let cuts = [s, range.start.clamp(s, e), range.end.clamp(s, e), e];
        for w in cuts.windows(2) {
            if w[1] > w[0] {
                let inside = w[0] >= range.start && w[1] <= range.end;
                out.push(TextRun {
                    len: w[1] - w[0],
                    underline: inside.then_some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                });
            }
        }
    }
    out
}

/// One frame's drawing, built in prepaint.
/// One line prepared for drawing: its rows are cut from it.
struct DrawnLine {
    line: usize,
    /// The first char of the line that was read (0 unless it is very long).
    from: usize,
    /// The text with tabs as spaces.
    shown: String,
    /// Byte offset in `shown` of each char from `from` on.
    offsets: Vec<usize>,
    runs: Vec<TextRun>,
}

struct Frame {
    bg: Hsla,
    line_h: f32,
    text_bounds: Bounds<Pixels>,
    under: Vec<PaintQuad>,
    lines: Vec<(Point<Pixels>, ShapedLine)>,
    over: Vec<PaintQuad>,
    gutter: Vec<(Point<Pixels>, ShapedLine)>,
    gutter_quads: Vec<PaintQuad>,
    bars: Vec<PaintQuad>,
    agent_pills: Vec<(PaintQuad, Point<Pixels>, ShapedLine)>,
    focus: FocusHandle,
}

impl Render for CodeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_blink(window, cx);
        let entity = cx.entity();
        let paint_entity = entity.clone();
        let theme = active_theme(window, cx);
        let menu = match &self.popup {
            Some(Popup::Menu(at)) => Some(self.render_menu(*at, &theme, cx)),
            _ => None,
        };
        let floating = self.render_box(&theme, cx);
        div()
            .id("code-editor")
            .key_context(EDITOR_CONTEXT)
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::move_left))
            .on_action(cx.listener(Self::move_right))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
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
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_page_up))
            .on_action(cx.listener(Self::select_page_down))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::newline_below))
            .on_action(cx.listener(Self::newline_above))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::toggle_comment))
            .on_action(cx.listener(Self::move_line_up))
            .on_action(cx.listener(Self::move_line_down))
            .on_action(cx.listener(Self::copy_line_up))
            .on_action(cx.listener(Self::copy_line_down))
            .on_action(cx.listener(Self::delete_line))
            .on_action(cx.listener(Self::select_line))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::add_caret_above))
            .on_action(cx.listener(Self::add_caret_below))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::zoom_reset))
            .on_action(cx.listener(Self::character_palette))
            .on_action(cx.listener(Self::toggle_wrap))
            .on_action(cx.listener(Self::go_to_line))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        entity.update(cx, |this, cx| this.frame(bounds, window, cx))
                    },
                    move |bounds, frame, window, cx| {
                        window.handle_input(
                            &frame.focus,
                            ElementInputHandler::new(bounds, paint_entity.clone()),
                            cx,
                        );
                        window.paint_quad(fill(bounds, frame.bg));
                        let line_h = px(frame.line_h);
                        window.with_content_mask(
                            Some(gpui::ContentMask { bounds: frame.text_bounds }),
                            |window| {
                                for quad in frame.under {
                                    window.paint_quad(quad);
                                }
                                for (origin, line) in &frame.lines {
                                    line.paint(*origin, line_h, window, cx).ok();
                                }
                                for quad in frame.over {
                                    window.paint_quad(quad);
                                }
                            },
                        );
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            for quad in frame.gutter_quads {
                                window.paint_quad(quad);
                            }
                            for (origin, line) in &frame.gutter {
                                line.paint(*origin, line_h, window, cx).ok();
                            }
                            for quad in frame.bars {
                                window.paint_quad(quad);
                            }
                            for (pill, origin, text) in &frame.agent_pills {
                                window.paint_quad(pill.clone());
                                text.paint(*origin, line_h, window, cx).ok();
                            }
                        });
                    },
                )
                .size_full(),
            )
            .children(floating)
            .children(menu)
    }
}

impl EntityInputHandler for CodeEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.char_to_utf16(range.start)..self.char_to_utf16(range.end));
        Some(self.buffer.slice(range))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let s = self.buffer.primary();
        Some(UTF16Selection {
            range: self.char_to_utf16(s.start())..self.char_to_utf16(s.end()),
            reversed: s.reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|m| self.char_to_utf16(m.start)..self.char_to_utf16(m.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = crate::textfile::normalize(new_text);
        let range = range_utf16.map(|r| self.range_from_utf16(&r)).or(self.marked.take());
        match range {
            Some(range) => {
                self.buffer.apply(vec![(range, text)], EditKind::Typing, |_, ranges| {
                    vec![Selection::caret(ranges[0].end)]
                });
            }
            None => {
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => self.buffer.type_char(c),
                    _ => self.buffer.insert(&text),
                }
            }
        }
        self.edited(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|r| self.range_from_utf16(&r))
            .or(self.marked.clone())
            .unwrap_or_else(|| self.buffer.primary().range());
        let mut inserted = range.start..range.start;
        self.buffer.apply(vec![(range, new_text.to_string())], EditKind::Typing, |_, ranges| {
            inserted = ranges[0].clone();
            vec![Selection::caret(ranges[0].end)]
        });
        if let Some(sel) = new_selected_range_utf16 {
            // Offsets within the new text, in UTF-16.
            let to_char = |u: usize| {
                let mut units = 0;
                let mut chars = 0;
                for c in new_text.chars() {
                    if units >= u {
                        break;
                    }
                    units += c.len_utf16();
                    chars += 1;
                }
                chars
            };
            let a = inserted.start + to_char(sel.start);
            let b = inserted.start + to_char(sel.end);
            self.buffer.set_selections(vec![Selection::new(a, b.max(a))]);
        }
        self.edited(cx);
        self.marked = (!new_text.is_empty()).then_some(inserted);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        self.range_bounds(range)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.char_to_utf16(self.offset_at(point)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_cut_to_a_row() {
        let base = TextRun {
            len: 4,
            font: font("Mono"),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs =
            vec![base.clone(), TextRun { len: 6, ..base.clone() }, TextRun { len: 3, ..base }];
        let lens: Vec<usize> = slice_runs(&runs, 2..11).iter().map(|r| r.len).collect();
        assert_eq!(lens, vec![2, 6, 1]);
        assert!(slice_runs(&runs, 13..13).is_empty());
    }

    #[test]
    fn underlines_split_runs() {
        let base = TextRun {
            len: 10,
            font: font("Mono"),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs =
            underline_runs(vec![base.clone(), TextRun { len: 5, ..base }], 8..12, Hsla::default());
        let lens: Vec<(usize, bool)> =
            runs.iter().map(|r| (r.len, r.underline.is_some())).collect();
        assert_eq!(lens, vec![(8, false), (2, true), (2, true), (3, false)]);
    }
}

#[cfg(test)]
mod scrollbar_tests {
    use super::Bar;

    #[test]
    fn a_thumb_maps_to_the_scroll_offset_and_back() {
        let bar = Bar { start: 100., track: 400., across: (0., 14.), thumb: 100., max: 900. };
        assert_eq!(bar.thumb_start(0.), 100.);
        assert_eq!(bar.thumb_start(900.), 400.);
        assert_eq!(bar.scroll_for(250.), 450.);
        // Beyond the ends it stays at the ends.
        assert_eq!(bar.scroll_for(0.), 0.);
        assert_eq!(bar.scroll_for(10_000.), 900.);
        assert!((bar.scroll_for(bar.thumb_start(333.)) - 333.).abs() < 1e-3);
    }
}
