//! `TerminalView`: paints a [`Terminal`]'s grid and turns keys, IME text,
//! mouse selection and the wheel into terminal input.
//!
//! Frames are only drawn when output arrives (a coalesced wakeup), on input,
//! and, while the focused cursor blinks (Settings › Terminal › Cursor), at
//! the blink's pace. There is no other polling.

use std::ops::Range;
use std::time::Duration;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point as GridPoint};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::Rgb;
use bhippi_ui::theme::{Theme, active_theme, mono_font};
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    FontStyle, FontWeight, GlobalElementId, Hsla, InspectorElementId, IntoElement, KeyBinding,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Rgba, ScrollWheelEvent, ShapedLine, SharedString, StrikethroughStyle, Style,
    Subscription, Task, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill,
    outline, point, prelude::*, px, relative, size,
};

use crate::frame::{CellSpan, CursorKind, Frame, Palette, build_frame};
use crate::keys::{KeyInput, encode_key, sgr_wheel};
use crate::terminal::{ExitStatus, Terminal, TerminalOptions, TerminalSize};

/// The terminal's key context (other parts of the app keep their keys out of it).
pub const KEY_CONTEXT: &str = "BhippiTerminal";
/// Space between the pane edge and the grid.
const PADDING: Pixels = px(8.);
/// Upper bound on frame rate while output streams in.
const FRAME_INTERVAL: Duration = Duration::from_millis(8);

actions!(
    bhippi_terminal,
    [
        /// Copies the selection.
        Copy,
        /// Pastes the clipboard as typed input.
        Paste,
        /// Copies the selection if there is one, else sends Ctrl+C (interrupt).
        CopyOrInterrupt,
        SelectAll,
        ScrollPageUp,
        ScrollPageDown,
        ScrollToTop,
        ScrollToBottom,
    ]
);

/// The default copy and paste keys.
pub const COPY_KEY: &str = "ctrl-shift-c";
pub const PASTE_KEY: &str = "ctrl-shift-v";

/// Registers the terminal's key bindings. Call once at startup.
pub fn init(cx: &mut App) {
    bind_keys(cx, COPY_KEY, PASTE_KEY);
}

/// The terminal's keys, with `copy` and `paste` (GPUI syntax) chosen in
/// Settings › Keyboard; unreadable ones fall back to the defaults.
pub fn bind_keys(cx: &mut App, copy: &str, paste: &str) {
    let context = Some(KEY_CONTEXT);
    let copy = if gpui::Keystroke::parse(copy).is_ok() { copy } else { COPY_KEY };
    let paste = if gpui::Keystroke::parse(paste).is_ok() { paste } else { PASTE_KEY };
    cx.bind_keys([
        KeyBinding::new(copy, Copy, context),
        KeyBinding::new("ctrl-insert", Copy, context),
        KeyBinding::new(paste, Paste, context),
        KeyBinding::new("shift-insert", Paste, context),
        KeyBinding::new("ctrl-c", CopyOrInterrupt, context),
        KeyBinding::new("ctrl-shift-a", SelectAll, context),
        KeyBinding::new("shift-pageup", ScrollPageUp, context),
        KeyBinding::new("shift-pagedown", ScrollPageDown, context),
        KeyBinding::new("ctrl-shift-home", ScrollToTop, context),
        KeyBinding::new("ctrl-shift-end", ScrollToBottom, context),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalViewEvent {
    /// The program set (or reset) its title.
    TitleChanged(Option<String>),
    /// The program exited.
    Exited(ExitStatus),
    Bell,
    /// The program printed a new local URL (a dev server starting).
    DevServer(String),
    /// An agent CLI printed the page to sign in at.
    SignInUrl(String),
    /// The program could not start: [`Terminal::take_start_error`] says why.
    StartFailed,
}

/// The terminal's palette for a UI theme: ANSI colours for its brightness,
/// default foreground/background/cursor from the theme tokens.
pub fn palette_for(theme: &Theme) -> Palette {
    let to_rgb = |color: Rgba| Rgb {
        r: (color.r * 255.0).round() as u8,
        g: (color.g * 255.0).round() as u8,
        b: (color.b * 255.0).round() as u8,
    };
    let bg = theme.code_bg;
    let luminance = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
    let base = if luminance < 0.5 { Palette::dark() } else { Palette::light() };
    Palette {
        foreground: to_rgb(theme.text),
        background: to_rgb(theme.code_bg),
        cursor: to_rgb(theme.accent),
        ..base
    }
}

fn hsla(rgb: Rgb) -> Hsla {
    Rgba { r: rgb.r as f32 / 255.0, g: rgb.g as f32 / 255.0, b: rgb.b as f32 / 255.0, a: 1.0 }
        .into()
}

/// Cell metrics and placement from the last paint, for mouse and IME hit-testing.
#[derive(Debug, Clone, Copy)]
struct GridLayout {
    /// Top-left of cell (0, 0) in window coordinates.
    origin: Point<Pixels>,
    cell_width: Pixels,
    line_height: Pixels,
    cols: usize,
    rows: usize,
    cursor: Option<CellSpan>,
}

impl GridLayout {
    fn cell_bounds(&self, span: CellSpan) -> Bounds<Pixels> {
        Bounds::new(
            self.origin
                + point(self.cell_width * span.col as f32, self.line_height * span.row as f32),
            size(self.cell_width * span.width as f32, self.line_height),
        )
    }

    /// Viewport row/column under `position`, clamped to the grid, and which half of the cell.
    fn cell_at(&self, position: Point<Pixels>) -> (usize, usize, Direction) {
        let x = ((position.x - self.origin.x) / self.cell_width).max(0.0);
        let y = ((position.y - self.origin.y) / self.line_height).max(0.0);
        let col = (x.floor() as usize).min(self.cols.saturating_sub(1));
        let row = (y.floor() as usize).min(self.rows.saturating_sub(1));
        let past_end = x as usize >= self.cols;
        let side = if past_end || x.fract() >= 0.5 { Direction::Right } else { Direction::Left };
        (row, col, side)
    }
}

pub struct TerminalView {
    terminal: Terminal,
    focus_handle: FocusHandle,
    font_size: Pixels,
    layout: Option<GridLayout>,
    /// IME composition text, shown at the cursor until committed.
    marked_text: Option<String>,
    selecting: bool,
    /// Fractional wheel lines carried between events.
    scroll_remainder: f32,
    exit_reported: bool,
    /// The view has keyboard focus.
    focused: bool,
    /// The blinking cursor's phase: drawn while true.
    cursor_on: bool,
    /// Toggles `cursor_on` while focused and the cursor blinks.
    blink: Option<Task<()>>,
    _wakeups: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalView {
    /// Starts `options` in a new terminal and shows it.
    pub fn spawn(
        options: TerminalOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Self> {
        Ok(Self::new(Terminal::start(options), window, cx))
    }

    /// Shows an already started terminal.
    pub fn new(terminal: Terminal, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let wakeups = terminal.wakeups();
        let task = cx.spawn(async move |this, cx| {
            while wakeups.recv().await.is_ok() {
                if this.update(cx, |view, cx| view.on_wakeup(cx)).is_err() {
                    break;
                }
                // Let more output collect before the next frame.
                cx.background_executor().timer(FRAME_INTERVAL).await;
            }
        });
        let subscriptions = vec![
            cx.on_focus(&focus_handle, window, |view, _, cx| view.focus_changed(true, cx)),
            cx.on_blur(&focus_handle, window, |view, _, cx| view.focus_changed(false, cx)),
        ];
        Self {
            terminal,
            focus_handle,
            font_size: px(13.),
            layout: None,
            marked_text: None,
            selecting: false,
            scroll_remainder: 0.0,
            exit_reported: false,
            focused: false,
            cursor_on: true,
            blink: None,
            _wakeups: task,
            _subscriptions: subscriptions,
        }
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus_handle);
    }

    pub fn set_font_size(&mut self, font_size: Pixels, cx: &mut Context<Self>) {
        self.font_size = font_size.max(px(6.));
        cx.notify();
    }

    /// The cursor programs start with: its shape and whether it blinks.
    pub fn set_cursor(&mut self, cursor: crate::cursor::CursorPrefs, cx: &mut Context<Self>) {
        self.terminal.set_cursor(cursor);
        self.restart_blink(cx);
        cx.notify();
    }

    /// Shows the cursor and (re)starts its blink when it should blink:
    /// focused, and the program or the setting asks for blinking.
    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_on = true;
        if !(self.focused && self.terminal.is_running() && self.terminal.cursor_blinks()) {
            self.blink = None;
            return;
        }
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(crate::cursor::BLINK_INTERVAL).await;
                let alive = this.update(cx, |view, cx| {
                    view.cursor_on = !view.cursor_on;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    /// Sends text as if typed (no key encoding), e.g. a scripted command.
    pub fn send_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let _ = self.terminal.input(text.as_bytes());
        cx.notify();
    }

    fn on_wakeup(&mut self, cx: &mut Context<Self>) {
        if self.terminal.take_title_changed() {
            cx.emit(TerminalViewEvent::TitleChanged(self.terminal.title()));
        }
        if self.terminal.take_bell() {
            cx.emit(TerminalViewEvent::Bell);
        }
        if self.terminal.take_dev_url_changed()
            && let Some(url) = self.terminal.dev_url()
        {
            cx.emit(TerminalViewEvent::DevServer(url));
        }
        if self.terminal.take_sign_in_url_changed()
            && let Some(url) = self.terminal.sign_in_url()
        {
            cx.emit(TerminalViewEvent::SignInUrl(url));
        }
        if !self.exit_reported && self.terminal.start_failed() {
            self.exit_reported = true;
            cx.emit(TerminalViewEvent::StartFailed);
        }
        if !self.exit_reported
            && let Some(status) = self.terminal.exit_status()
        {
            self.exit_reported = true;
            cx.emit(TerminalViewEvent::Exited(status));
        }
        // Output keeps the cursor solid; the program may also have changed
        // whether it blinks.
        self.restart_blink(cx);
        cx.notify();
    }

    fn focus_changed(&mut self, focused: bool, cx: &mut Context<Self>) {
        self.focused = focused;
        self.restart_blink(cx);
        let report = self.terminal.with_term(|term| {
            term.is_focused = focused;
            term.mode().contains(TermMode::FOCUS_IN_OUT)
        });
        if report {
            let _ = self.terminal.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
        cx.notify();
    }

    fn input(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        self.marked_text = None;
        let _ = self.terminal.input(bytes);
        self.restart_blink(cx);
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.terminal.selection_text() {
            bhippi_ui::outside::copy(cx, ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(cx);
    }

    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let _ = self.terminal.paste(&text);
            cx.notify();
        }
    }

    fn copy_or_interrupt(&mut self, _: &CopyOrInterrupt, _: &mut Window, cx: &mut Context<Self>) {
        match self.terminal.selection_text() {
            Some(text) => {
                bhippi_ui::outside::copy(cx, ClipboardItem::new_string(text));
                self.terminal.with_term(|term| term.selection = None);
                cx.notify();
            }
            None => self.input(b"\x03", cx),
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal.with_term(|term| {
            let start = GridPoint::new(term.topmost_line(), Column(0));
            let end = GridPoint::new(term.bottommost_line(), term.last_column());
            let mut selection = Selection::new(SelectionType::Simple, start, Direction::Left);
            selection.update(end, Direction::Right);
            term.selection = Some(selection);
        });
        cx.notify();
    }

    fn scroll_by(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        self.terminal.scroll(scroll);
        cx.notify();
    }

    fn scroll_page_up(&mut self, _: &ScrollPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(Scroll::PageUp, cx);
    }

    fn scroll_page_down(&mut self, _: &ScrollPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(Scroll::PageDown, cx);
    }

    fn scroll_to_top(&mut self, _: &ScrollToTop, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(Scroll::Top, cx);
    }

    fn scroll_to_bottom(&mut self, _: &ScrollToBottom, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(Scroll::Bottom, cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.platform || self.marked_text.is_some() {
            return;
        }
        let input = KeyInput {
            key: &keystroke.key,
            key_char: keystroke.key_char.as_deref(),
            ctrl: modifiers.control,
            alt: modifiers.alt,
            shift: modifiers.shift,
        };
        let app_cursor = self.terminal.with_term(|term| term.mode().contains(TermMode::APP_CURSOR));
        if let Some(bytes) = encode_key(&input, app_cursor) {
            self.input(&bytes, cx);
            cx.stop_propagation();
        }
    }

    fn grid_point(&self, position: Point<Pixels>) -> Option<(GridPoint, Direction)> {
        let layout = self.layout?;
        let (row, col, side) = layout.cell_at(position);
        let offset = self.terminal.with_term(|term| term.grid().display_offset());
        Some((GridPoint::new(Line(row as i32 - offset as i32), Column(col)), side))
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        let Some((point, side)) = self.grid_point(event.position) else { return };
        let kind = match event.click_count {
            2 => SelectionType::Semantic,
            count if count >= 3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.terminal.with_term(|term| match term.selection.as_mut() {
            Some(selection) if event.modifiers.shift && kind == SelectionType::Simple => {
                selection.update(point, side);
            }
            _ => term.selection = Some(Selection::new(kind, point, side)),
        });
        self.selecting = true;
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some((point, side)) = self.grid_point(event.position) else { return };
        self.terminal.with_term(|term| {
            if let Some(selection) = term.selection.as_mut() {
                selection.update(point, side);
            }
        });
        cx.notify();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting {
            return;
        }
        self.selecting = false;
        self.terminal.with_term(|term| {
            if term.selection.as_ref().is_some_and(|selection| selection.is_empty()) {
                term.selection = None;
            }
        });
        cx.notify();
    }

    /// Right click: copy the selection if there is one (and clear it), else paste.
    fn on_right_click(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        match self.terminal.selection_text() {
            Some(text) => {
                bhippi_ui::outside::copy(cx, ClipboardItem::new_string(text));
                self.terminal.with_term(|term| term.selection = None);
                cx.notify();
            }
            None => self.paste_clipboard(cx),
        }
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.layout else { return };
        let delta = event.delta.pixel_delta(layout.line_height);
        let lines = delta.y / layout.line_height + self.scroll_remainder;
        let whole = lines.trunc();
        self.scroll_remainder = lines - whole;
        let lines = whole as i32;
        if lines == 0 {
            return;
        }
        cx.stop_propagation();
        let (mode, offset) =
            self.terminal.with_term(|term| (*term.mode(), term.grid().display_offset()));
        let up = lines > 0;
        let count = lines.unsigned_abs() as usize;
        let mouse_mode =
            TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION;
        if mode.intersects(mouse_mode) && mode.contains(TermMode::SGR_MOUSE) {
            let (row, col, _) = layout.cell_at(event.position);
            let bytes: Vec<u8> = (0..count).flat_map(|_| sgr_wheel(up, col, row)).collect();
            let _ = self.terminal.write(&bytes);
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && offset == 0 {
            // Full-screen programs without mouse support scroll with the arrows.
            let arrow = KeyInput::new(if up { "up" } else { "down" });
            if let Some(key) = encode_key(&arrow, mode.contains(TermMode::APP_CURSOR)) {
                let bytes: Vec<u8> = (0..count).flat_map(|_| key.iter().copied()).collect();
                let _ = self.terminal.write(&bytes);
            }
        } else {
            self.terminal.scroll(Scroll::Delta(lines));
        }
        cx.notify();
    }
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.marked_text.as_ref()?;
        let utf16: Vec<u16> = marked.encode_utf16().collect();
        let end = range.end.min(utf16.len());
        let start = range.start.min(end);
        actual_range.replace(start..end);
        Some(String::from_utf16_lossy(&utf16[start..end]))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked_text.as_ref().map_or(0, |text| text.encode_utf16().count());
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_text.as_ref().map(|text| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !text.is_empty() {
            self.input(text.as_bytes(), cx);
        } else {
            self.marked_text = None;
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text = (!text.is_empty()).then(|| text.to_string());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout?;
        let cursor = layout.cursor.unwrap_or(CellSpan { row: 0, col: 0, width: 1 });
        Some(layout.cell_bounds(cursor))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let exited = self.terminal.exit_status();
        div()
            .id("terminal-view")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.code_bg)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy_or_interrupt))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::scroll_page_up))
            .on_action(cx.listener(Self::scroll_page_down))
            .on_action(cx.listener(Self::scroll_to_top))
            .on_action(cx.listener(Self::scroll_to_bottom))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(div().flex_1().min_h_0().child(TerminalElement { view: cx.entity(), theme }))
            .when_some(exited, |this, status| {
                let label: SharedString = match status.code {
                    Some(code) => format!("Process exited with code {code}").into(),
                    None => "Process exited".into(),
                };
                this.child(
                    div()
                        .flex_none()
                        .px(PADDING)
                        .py_1()
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.bg_sidebar)
                        .text_size(px(12.))
                        .text_color(if status.success() { theme.text_muted } else { theme.danger })
                        .child(label),
                )
            })
    }
}

/// The custom element that sizes the grid to its bounds and paints it.
struct TerminalElement {
    view: Entity<TerminalView>,
    theme: Theme,
}

struct PaintedRun {
    origin: Point<Pixels>,
    line: ShapedLine,
}

struct TerminalPrepaint {
    background: Hsla,
    quads: Vec<gpui::PaintQuad>,
    runs: Vec<PaintedRun>,
    /// Painted after the text (outline, bar and underline cursors).
    overlays: Vec<gpui::PaintQuad>,
    marked: Option<(gpui::PaintQuad, PaintedRun)>,
    line_height: Pixels,
}

impl IntoElement for TerminalElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = TerminalPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let view = self.view.read(cx);
        let font_size = view.font_size;
        let focused = view.focus_handle.is_focused(window);
        let marked_text = view.marked_text.clone();
        let cursor_hidden = focused && !view.cursor_on;

        let font = mono_font(cx);
        let text_system = window.text_system().clone();
        let font_id = text_system.resolve_font(&font);
        let cell_width = text_system
            .advance(font_id, font_size, 'm')
            .map(|advance| advance.width)
            .unwrap_or(font_size * 0.6);
        let line_height = (font_size * 1.35).round();

        let origin = bounds.origin + point(PADDING, PADDING / 2.);
        let inner = bounds.size - size(PADDING * 2., PADDING);
        let grid = TerminalSize::fit(
            f32::from(inner.width),
            f32::from(inner.height),
            f32::from(cell_width),
            f32::from(line_height),
        );
        let palette = palette_for(&self.theme);
        let terminal = &view.terminal;
        terminal.resize(grid);
        let mut frame: Frame = terminal.with_term(|term| build_frame(term, &palette, focused));
        if !terminal.is_running() || cursor_hidden {
            // Nothing reads input any more, or the blink's off phase: no cursor.
            frame.cursor = None;
        }

        let layout = GridLayout {
            origin,
            cell_width,
            line_height,
            cols: frame.cols,
            rows: frame.rows,
            cursor: frame.cursor.map(|cursor| cursor.span),
        };

        let mut quads = Vec::with_capacity(frame.backgrounds.len() + frame.selections.len() + 1);
        for rect in &frame.backgrounds {
            quads.push(fill(layout.cell_bounds(rect.span), hsla(rect.color)));
        }
        let selection: Hsla = self.theme.selection.into();
        for span in &frame.selections {
            quads.push(fill(layout.cell_bounds(*span), selection));
        }

        let mut overlays = Vec::new();
        if let Some(cursor) = frame.cursor.filter(|_| marked_text.is_none()) {
            let cell = layout.cell_bounds(cursor.span);
            let color = hsla(cursor.color);
            match cursor.kind {
                CursorKind::Block => quads.push(fill(cell, color)),
                CursorKind::Hollow => {
                    overlays.push(outline(cell, color, gpui::BorderStyle::Solid));
                }
                CursorKind::Beam => {
                    overlays.push(fill(Bounds::new(cell.origin, size(px(2.), line_height)), color))
                }
                CursorKind::Underline => overlays.push(fill(
                    Bounds::new(
                        cell.origin + point(px(0.), line_height - px(2.)),
                        size(cell.size.width, px(2.)),
                    ),
                    color,
                )),
            }
        }

        let mut runs = Vec::with_capacity(frame.runs.len());
        for run in &frame.runs {
            let style = run.style;
            let color = hsla(style.fg);
            let mut font = font.clone();
            if style.bold {
                font.weight = FontWeight::BOLD;
            }
            if style.italic {
                font.style = FontStyle::Italic;
            }
            let text_run = TextRun {
                len: run.text.len(),
                font,
                color,
                background_color: None,
                underline: style.underline.then_some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: style
                    .strikethrough
                    .then_some(StrikethroughStyle { color: Some(color), thickness: px(1.) }),
            };
            // ASCII runs snap every glyph to the cell grid.
            let force_width = run.text.is_ascii().then_some(cell_width);
            let line = text_system.shape_line(
                SharedString::from(run.text.clone()),
                font_size,
                &[text_run],
                force_width,
            );
            runs.push(PaintedRun { origin: layout.cell_bounds(run.span).origin, line });
        }

        // IME composition: shown at the cursor over a plain background, underlined.
        let marked = marked_text.zip(frame.cursor).map(|(text, cursor)| {
            let color: Hsla = self.theme.text.into();
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: Some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: None,
            };
            let line = text_system.shape_line(text.into(), font_size, &[run], None);
            let origin = layout.cell_bounds(cursor.span).origin;
            let backdrop = fill(
                Bounds::new(origin, size(line.width.max(cell_width), line_height)),
                self.theme.code_bg,
            );
            (backdrop, PaintedRun { origin, line })
        });

        self.view.update(cx, |view, _| view.layout = Some(layout));

        TerminalPrepaint {
            background: hsla(palette.background),
            quads,
            runs,
            overlays,
            marked,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.view.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.view.clone()), cx);

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, prepaint.background));
            for quad in prepaint.quads.drain(..) {
                window.paint_quad(quad);
            }
            for run in &prepaint.runs {
                run.line.paint(run.origin, prepaint.line_height, window, cx).ok();
            }
            for quad in prepaint.overlays.drain(..) {
                window.paint_quad(quad);
            }
            if let Some((backdrop, run)) = prepaint.marked.take() {
                window.paint_quad(backdrop);
                run.line.paint(run.origin, prepaint.line_height, window, cx).ok();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::Size;

    use super::*;

    #[test]
    fn palette_follows_theme_brightness() {
        let byte = |c: f32| (c * 255.0).round() as u8;
        let (dark_theme, light_theme) = (Theme::dark(), Theme::light());
        let dark = palette_for(&dark_theme);
        assert_eq!(dark.ansi, Palette::dark().ansi);
        let bg = dark_theme.code_bg;
        assert_eq!(dark.background, Rgb { r: byte(bg.r), g: byte(bg.g), b: byte(bg.b) });
        let light = palette_for(&light_theme);
        assert_eq!(light.ansi, Palette::light().ansi);
        let fg = light_theme.text;
        assert_eq!(light.foreground, Rgb { r: byte(fg.r), g: byte(fg.g), b: byte(fg.b) });
    }

    #[test]
    fn cell_hit_testing() {
        let layout = GridLayout {
            origin: point(px(10.), px(20.)),
            cell_width: px(8.),
            line_height: px(16.),
            cols: 10,
            rows: 5,
            cursor: None,
        };
        assert_eq!(layout.cell_at(point(px(10.), px(20.))), (0, 0, Direction::Left));
        assert_eq!(layout.cell_at(point(px(23.), px(37.))), (1, 1, Direction::Right));
        // Outside the grid clamps to the edges.
        assert_eq!(layout.cell_at(point(px(500.), px(500.))), (4, 9, Direction::Right));
        assert_eq!(layout.cell_at(point(px(0.), px(0.))), (0, 0, Direction::Left));
        let cell = layout.cell_bounds(CellSpan { row: 2, col: 3, width: 2 });
        assert_eq!(cell.origin, point(px(34.), px(52.)));
        assert_eq!(cell.size, Size { width: px(16.), height: px(16.) });
    }
}
