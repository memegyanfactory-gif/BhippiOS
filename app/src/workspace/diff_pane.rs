//! Side pane → Diff: every changed file of the focused chat as a unified or
//! side-by-side diff with line numbers, long unchanged runs folded, long
//! lines scrolling sideways together (Shift+wheel, a sideways swipe or the
//! bottom scrollbar) while the line numbers stay put, or wrapping ("Wrap
//! lines", remembered), a file list with line counts, search (Ctrl+F, see
//! `diff_search`), and reverting a file.
//!
//! The window is drawn again up to 30 times a second while an agent works, so
//! a frame here costs one screenful, however long the diffs are: each file's
//! rows are laid out once and kept ([`FileRows`]), and only the rows near the
//! screen become elements.

use std::ops::Range;
use std::rc::Rc;

use bhippi_git::{Change, FileChange};
use bhippi_ui::code_text::{Letters, code_text};
use bhippi_ui::dialog::{self, ButtonKind};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{
    RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, Theme, mono_family, with_alpha as tint,
};
use gpui::{
    AnyElement, App, Context, FontWeight, HighlightStyle, Rgba, SharedString, StyledText, Window,
    canvas, div, prelude::*, px, relative,
};

use super::Workspace;
use super::diff_model::{FileDiff, FileRows, LineKind, Row, RowsKey, SplitRow, fold_rows, overlay};

/// Size of the code text.
const CODE_TEXT: f32 = 12.;
/// Narrowest line-number column (wider for 5-digit line numbers).
const NUM_W: f32 = 42.;
/// The coloured bar at the left edge of changed lines.
const BAR_W: f32 = 3.;
/// Space before and after a line's text.
const TEXT_PAD_L: f32 = 8.;
const TEXT_PAD_R: f32 = 16.;

/// Unchanged lines kept next to each change.
const CONTEXT: usize = 3;
/// Shorter unchanged runs are shown rather than folded.
const MIN_FOLD: usize = 4;
/// Line height of diff rows.
pub(super) const ROW_H: f32 = 20.;
/// Height of an "N unmodified lines" row.
pub(super) const FOLD_H: f32 = 26.;
/// Height of a file's header row.
pub(super) const FILE_HEADER_H: f32 = 36.;
/// Below this pane width the file list sits above the diffs, not beside them.
const LIST_BESIDE_MIN_WIDTH: f32 = 640.;
/// Below this pane width the header shows one view toggle, not two labels.
const COMPACT_HEADER_WIDTH: f32 = 560.;
/// Below this width of the lines' area two halves are too narrow to read:
/// side by side shows as unified until there is room.
const SPLIT_MIN_WIDTH: f32 = 520.;
/// Height of a row in the file list, and of the totals above it.
const LIST_ROW_H: f32 = 28.;
/// Most files the list above the diffs shows before it scrolls.
const LIST_ABOVE_ROWS: usize = 6;
/// Height of a one-line note in place of a file's lines.
const NOTE_H: f32 = 34.;
/// Height of the question before a file is reverted.
const CONFIRM_H: f32 = 96.;
/// The pane's height taken before its first layout.
const FIRST_HEIGHT: f32 = 900.;

/// What stands under a file's header.
enum FileBody {
    Folded,
    Note(SharedString),
    Rows(Rc<FileRows>),
}

/// Where a file's block stands in the scrolled content.
struct FilePlace {
    top: f32,
    confirm: bool,
    body: FileBody,
}

impl FilePlace {
    /// Top of the lines (or the note).
    fn body_top(&self) -> f32 {
        self.top + FILE_HEADER_H + if self.confirm { CONFIRM_H } else { 0. }
    }

    fn bottom(&self) -> f32 {
        self.body_top()
            + match &self.body {
                FileBody::Folded => 0.,
                FileBody::Note(_) => NOTE_H,
                FileBody::Rows(rows) => rows.height(),
            }
    }
}

impl Workspace {
    /// "main → working tree", for the Diff pane's header.
    pub(super) fn diff_title(&self) -> String {
        match &self.changes.branch {
            Some(branch) => format!("{branch} → working tree"),
            None => "HEAD → working tree".into(),
        }
    }

    /// The Diff pane's header buttons: file list, collapse all, refresh.
    pub(super) fn diff_header_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let files: Vec<String> = self.changes.files().iter().map(|f| f.path.clone()).collect();
        let all_collapsed =
            !files.is_empty() && files.iter().all(|p| self.changes.collapsed.contains(p));
        let split = self.changes.split;
        let wrap = self.changes.wrap;
        let mode = |id: &'static str, label: &'static str, on: bool| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex()
                .items_center()
                .h(px(22.))
                .px_2()
                .rounded(px(RADIUS_SM))
                .text_size(px(TEXT_META))
                .cursor_pointer()
                .text_color(if on { theme.text } else { theme.text_muted })
                .when(on, |b| b.bg(theme.bg_active))
                .when(!on, |b| b.hover(move |s| s.bg(hover)))
                .child(label)
        };
        // A narrow pane trades the Unified/Split labels for one toggle, so
        // the title keeps room to be read.
        let compact = self.tool_width(super::PaneTab::Diff) < COMPACT_HEADER_WIDTH;
        let modes = if compact {
            bhippi_ui::kit::icon_button_sm("diff-split-toggle", Icon::Columns, theme)
                .when(split, |b| b.bg(theme.bg_active))
                .tooltip(bhippi_ui::kit::tooltip(if split {
                    "Side by side: on (needs a wide panel)"
                } else {
                    "Side by side"
                }))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.set_diff_split(!split, window, cx)),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .p(px(2.))
                .mr_1()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .child(mode("diff-unified", "Unified", !split).on_click(
                    cx.listener(|this, _, window, cx| this.set_diff_split(false, window, cx)),
                ))
                .child(mode("diff-split", "Split", split).on_click(
                    cx.listener(|this, _, window, cx| this.set_diff_split(true, window, cx)),
                ))
                .into_any_element()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(modes)
            .child(
                bhippi_ui::kit::icon_button_sm("diff-wrap", Icon::WrapText, theme)
                    .when(wrap, |b| b.bg(theme.bg_active))
                    .tooltip(bhippi_ui::kit::tooltip(if wrap {
                        "Wrap lines: on"
                    } else {
                        "Wrap lines"
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_diff_wrap(!wrap, window, cx)
                    })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("diff-search", Icon::Search, theme)
                    .when(self.changes.search.is_some(), |b| b.bg(theme.bg_active))
                    .tooltip(bhippi_ui::kit::tooltip("Find in diff (Ctrl+F)"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.changes.search.is_some() {
                            this.close_diff_search(window, cx);
                        } else {
                            this.open_diff_search(window, cx);
                        }
                    })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("diff-list", Icon::List, theme)
                    .when(!self.changes.hide_list, |b| b.bg(theme.bg_active))
                    .tooltip(bhippi_ui::kit::tooltip("Show files"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.changes.hide_list = !this.changes.hide_list;
                        cx.notify();
                    })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm(
                    "diff-fold-all",
                    if all_collapsed { Icon::UnfoldVertical } else { Icon::FoldVertical },
                    theme,
                )
                .tooltip(bhippi_ui::kit::tooltip(if all_collapsed {
                    "Expand all files"
                } else {
                    "Collapse all files"
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if all_collapsed {
                        this.changes.collapsed.clear();
                    } else {
                        this.changes.collapsed.extend(files.iter().cloned());
                    }
                    cx.notify();
                })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("diff-refresh", Icon::Refresh, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_changes(cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Unified or side by side; the search keeps its place.
    pub fn set_diff_split(&mut self, split: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes.split != split {
            self.changes.split = split;
            let value = if split { "on" } else { "off" };
            let _ = crate::prefs::set(&self.store, crate::prefs::DIFF_SPLIT_KEY, value);
            if self.changes.search.as_ref().is_some_and(|s| !s.hits.is_empty()) {
                self.step_diff_hit(0, window, cx);
            }
            cx.notify();
        }
    }

    /// The Diff pane's body: the search bar (while open) over the diffs.
    /// Ctrl+F in the pane opens the search; Esc closes it.
    pub(super) fn render_diff(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus = self.diff_focus.clone();
        div()
            .id("diff-pane")
            .key_context("DiffPane")
            .track_focus(&self.diff_focus)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                if !focus.contains_focused(window, cx) {
                    window.focus(&focus);
                }
            })
            .on_action(cx.listener(|this, _: &super::FindInDiff, window, cx| {
                this.open_diff_search(window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::CloseDiffSearch, window, cx| {
                this.close_diff_search(window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::DiffSearchNext, window, cx| {
                this.step_diff_hit(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::DiffSearchPrev, window, cx| {
                this.step_diff_hit(-1, window, cx)
            }))
            .children(self.render_diff_search(theme, cx))
            .child(self.render_diff_content(theme, window, cx))
            .into_any_element()
    }

    fn render_diff_content(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = match &self.changes.list {
            None if self.changes.dir.is_none() => {
                return empty_state(
                    Icon::Diff,
                    "No chat open",
                    "Open a chat to see what it changes.",
                    theme,
                );
            }
            None => return empty_state(Icon::Loader, "Looking for changes…", "", theme),
            Some(Err(message)) => return empty_state(Icon::AlertCircle, "No diff", message, theme),
            Some(Ok(files)) if files.is_empty() => {
                return crate::empty_states::render(
                    crate::empty_states::EmptyKind::NoChanges,
                    theme,
                    cx.listener(|this, _, _, cx| this.refresh_changes(cx)),
                );
            }
            Some(Ok(files)) => files.clone(),
        };

        let geo = self.diff_geometry(window, cx);
        let places = self.diff_places(&files, &geo);
        let total = places.last().map_or(0., FilePlace::bottom);
        let mut height = f32::from(self.diff_scroll.bounds().size.height);
        if height <= 1. {
            height = FIRST_HEIGHT;
        }
        // A shorter diff than last time: the place it scrolls back to.
        let top = (-f32::from(self.diff_scroll.offset().y)).clamp(0., (total - height).max(0.));
        let mut body = div()
            .id("diff-scroll")
            .flex()
            .flex_col()
            .size_full()
            .pb(px(bhippi_ui::scrollbar::BAR))
            .overflow_y_scroll()
            .track_scroll(&self.diff_scroll)
            // Shift+wheel and sideways wheels scroll the lines (not the
            // whole pane); plain wheel turns stay vertical.
            .on_scroll_wheel(cx.listener(|this, event: &gpui::ScrollWheelEvent, window, cx| {
                this.diff_wheel(event, window, cx)
            }));
        body.style().restrict_scroll_to_axis = Some(true);
        // Half a screen above and below, so a fast wheel never shows a gap.
        let (from, to) = (top - height * 0.5, top + height * 1.5);
        let near = |a: f32, b: f32| b > from && a < to;
        let mut gap = 0.;
        let fill = |body: gpui::Stateful<gpui::Div>, gap: &mut f32| {
            let h = std::mem::take(gap);
            if h > 0. { body.child(div().flex_none().w_full().h(px(h))) } else { body }
        };
        for (ix, (file, place)) in files.iter().zip(&places).enumerate() {
            if !near(place.top, place.bottom()) {
                gap += place.bottom() - place.top;
                continue;
            }
            body = fill(body, &mut gap).child(self.render_file_header(ix, file, false, theme, cx));
            if place.confirm {
                body = body.child(self.render_revert_confirm(file.clone(), theme, cx));
            }
            match &place.body {
                FileBody::Folded => {}
                FileBody::Note(text) => body = body.child(note_row(text.clone(), theme)),
                FileBody::Rows(rows) => {
                    let Some(Ok(diff)) = self.changes.diffs.get(&file.path) else { continue };
                    let shown = rows.visible(from - place.body_top(), to - place.body_top());
                    gap += rows.tops[shown.start];
                    if !shown.is_empty() {
                        body = fill(body, &mut gap).child(self.render_rows(
                            &file.path,
                            diff,
                            &rows.rows[shown.clone()],
                            &geo,
                            theme,
                            cx,
                        ));
                    }
                    gap += rows.height() - rows.tops[shown.end];
                }
            }
        }
        let body = fill(body, &mut gap);
        // The file being read keeps its header in sight; the next one's
        // pushes it out.
        let reading = places.iter().rposition(|p| p.top <= top + 0.5);
        let pinned = reading.filter(|ix| top > places[*ix].top + 0.5).map(|ix| {
            let push = (places[ix].bottom() - top - FILE_HEADER_H).min(0.);
            div()
                .absolute()
                .top(px(push))
                .left_0()
                .w_full()
                .child(self.render_file_header(ix, &files[ix], true, theme, cx))
        });
        let vbar = bhippi_ui::scrollbar::for_handle(
            "diff-vbar",
            bhippi_ui::scrollbar::Axis::Vertical,
            &self.diff_scroll,
            theme,
            window,
            cx,
        );
        let entity = cx.entity().downgrade();
        let hbar = (!geo.wrap)
            .then(|| {
                bhippi_ui::scrollbar::scrollbar(
                    "diff-hbar",
                    bhippi_ui::scrollbar::Axis::Horizontal,
                    bhippi_ui::scrollbar::ScrollModel {
                        offset: geo.hx,
                        max: geo.max_hx,
                        viewport: geo.text_w,
                    },
                    move |to, _, cx| {
                        entity
                            .update(cx, |this, cx| {
                                this.changes.hx = to;
                                cx.notify();
                            })
                            .ok();
                    },
                    theme,
                    window,
                    cx,
                )
            })
            .flatten();
        let body = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(body)
            .children(pinned)
            .child(self.width_watch(&geo))
            .children(vbar)
            .children(hbar);

        if self.changes.hide_list {
            return body.into_any_element();
        }
        let list = self.render_diff_list(files.len(), reading, theme, window, cx);
        if self.tool_width(super::PaneTab::Diff) >= LIST_BESIDE_MIN_WIDTH {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(body)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(260.))
                        .h_full()
                        .border_l_1()
                        .border_color(theme.border)
                        .child(list),
                )
                .into_any_element()
        } else {
            // Whole rows only, so the last one is never cut in half.
            let rows = files.len().min(LIST_ABOVE_ROWS) as f32;
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .h(px((rows + 1.) * LIST_ROW_H + 5.))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(list),
                )
                .child(body)
                .into_any_element()
        }
    }

    /// Where every file's block stands, top to bottom.
    fn diff_places(&self, files: &[FileChange], geo: &Geometry) -> Vec<FilePlace> {
        let mut top = 0.;
        files
            .iter()
            .map(|file| {
                let confirm =
                    self.changes.confirm_revert.as_ref().is_some_and(|f| f.path == file.path);
                let body = if self.changes.collapsed.contains(&file.path) {
                    FileBody::Folded
                } else {
                    match self.changes.diffs.get(&file.path) {
                        None if self.changes.loading => FileBody::Note("Reading…".into()),
                        None => FileBody::Note("Too many files: diff not loaded".into()),
                        Some(Err(message)) => FileBody::Note(message.clone().into()),
                        Some(Ok(diff)) => match (&diff.note, diff.binary) {
                            (Some(note), _) => FileBody::Note(note.clone().into()),
                            (None, true) => FileBody::Note("Binary file".into()),
                            _ if diff.lines.is_empty() => FileBody::Note("No line changes".into()),
                            _ => FileBody::Rows(self.file_rows(&file.path, diff, geo)),
                        },
                    }
                };
                let place = FilePlace { top, confirm, body };
                top = place.bottom();
                place
            })
            .collect()
    }

    /// The file's rows laid out for how the pane is viewed now.
    pub(super) fn file_rows(&self, path: &str, diff: &FileDiff, geo: &Geometry) -> Rc<FileRows> {
        let key = RowsKey {
            split: geo.split,
            unfolded: self.changes.unfolded.iter().filter(|(p, _)| p == path).count(),
            wrap: geo.wrap.then(|| geo.text_width(diff)),
        };
        if let Some(kept) = self.changes.rows.borrow().get(path).filter(|r| r.key == key) {
            return kept.clone();
        }
        let room = geo.text_width(diff);
        let line_h = |text: &str| geo.line_h(text, room);
        let rows = Rc::new(FileRows::new(diff, &self.diff_rows(path, diff), key, line_h, FOLD_H));
        self.changes.rows.borrow_mut().insert(path.to_string(), rows.clone());
        rows
    }

    /// Top of a file's lines in the scrolled content, and the whole height.
    pub(super) fn diff_file_top(&self, path: &str, geo: &Geometry) -> Option<(f32, f32)> {
        let files = self.changes.files();
        let ix = files.iter().position(|f| f.path == path)?;
        let places = self.diff_places(files, geo);
        Some((places[ix].body_top(), places.last()?.bottom()))
    }

    /// Scrolls to a file's header (a click in the list).
    fn show_diff_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.changes.collapsed.remove(path);
        let geo = self.diff_geometry(window, cx);
        let files = self.changes.files();
        let places = self.diff_places(files, &geo);
        if let Some(ix) = files.iter().position(|f| f.path == path) {
            let height = f32::from(self.diff_scroll.bounds().size.height);
            let room = bhippi_ui::scrollbar::BAR;
            let max = places.last().map_or(0., FilePlace::bottom) + room - height;
            let y = places[ix].top.min(max.max(0.));
            self.diff_scroll.set_offset(gpui::point(px(0.), px(-y)));
        }
        cx.notify();
    }

    /// Widths the rows are laid out with this frame: the monospace character,
    /// the line-number columns, the room for text and how far it scrolls.
    pub(super) fn diff_geometry(&self, window: &Window, cx: &App) -> Geometry {
        let mono = mono_family(cx);
        let letters = Letters::new(&bhippi_ui::theme::mono_font(cx), px(CODE_TEXT), window);
        let char_w = letters.one();
        let shown = || {
            self.changes
                .files()
                .iter()
                .filter(|f| !self.changes.collapsed.contains(&f.path))
                .filter_map(|f| self.changes.diffs.get(&f.path)?.as_ref().ok())
        };
        let last_line = shown().map(|d| d.last_line).max().unwrap_or(0);
        let digits = last_line.max(1).ilog10() as f32 + 1.;
        let num_w = (digits * char_w + 16.).max(NUM_W);
        let mut body_w = f32::from(self.diff_scroll.bounds().size.width);
        if body_w <= 1. {
            body_w = self.tool_width(super::PaneTab::Diff).max(320.);
        }
        let wrap = self.changes.wrap;
        let mut geo = Geometry {
            mono,
            letters,
            char_w,
            num_w,
            body_w,
            text_w: 0.,
            max_hx: 0.,
            hx: 0.,
            wrap,
            split: self.changes.split && body_w >= SPLIT_MIN_WIDTH,
        };
        geo.text_w = geo.text_width(&FileDiff::default());
        geo.max_hx =
            shown().map(|d| d.widest as f32 * char_w - geo.text_width(d)).fold(0., f32::max);
        if !wrap {
            geo.hx = self.changes.hx.clamp(0., geo.max_hx);
        }
        geo
    }

    /// Draws once more when the pane has become wider or narrower than the
    /// rows were counted for: what is off screen keeps its right height.
    fn width_watch(&self, geo: &Geometry) -> impl IntoElement + use<> {
        let (body_w, pane) = (geo.body_w, self.diff_scroll.clone());
        let look = move |_, window: &mut Window, _: &mut App| {
            let now = f32::from(pane.bounds().size.width);
            if now > 1. && (now - body_w).abs() > 0.5 {
                window.request_animation_frame();
            }
        };
        canvas(look, |_, _, _, _| {}).absolute().inset_0()
    }

    /// Sideways wheel turns (Shift+wheel, a trackpad swipe) scroll the lines.
    fn diff_wheel(
        &mut self,
        event: &gpui::ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changes.wrap {
            return;
        }
        let delta = event.delta.pixel_delta(window.line_height());
        if f32::from(delta.x) == 0. {
            return;
        }
        let geo = self.diff_geometry(window, cx);
        let next = (geo.hx - f32::from(delta.x)).clamp(0., geo.max_hx);
        if next != self.changes.hx {
            self.changes.hx = next;
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Wraps long lines instead of scrolling them sideways (remembered).
    pub fn set_diff_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes.wrap == wrap {
            return;
        }
        self.changes.wrap = wrap;
        let _ = crate::prefs::set(
            &self.store,
            crate::prefs::DIFF_WRAP_KEY,
            if wrap { "on" } else { "off" },
        );
        if self.changes.search.as_ref().is_some_and(|s| !s.hits.is_empty()) {
            self.step_diff_hit(0, window, cx);
        }
        cx.notify();
    }

    /// Shows a made-up branch name in the header once the changes have
    /// loaded (for screenshots of long names).
    pub fn demo_diff_branch(&mut self, branch: &str, cx: &mut Context<Self>) {
        let branch = branch.to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
            this.update(cx, |this, cx| {
                this.changes.branch = Some(branch);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Searches the diff once the changes have loaded, as a user typing
    /// would (for screenshots of the jump to a hit).
    pub fn demo_diff_search_later(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = query.to_string();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
            this.update_in(cx, |this, window, cx| this.demo_diff_search(&query, window, cx)).ok();
        })
        .detach();
    }

    /// Scrolls the lines sideways (for screenshots and tests).
    pub fn demo_diff_hscroll(&mut self, x: f32, cx: &mut Context<Self>) {
        self.changes.hx = x;
        cx.notify();
    }

    /// The totals, then one row per changed file: icon, name (new files
    /// green), folder, counts. Only the rows on screen are built.
    fn render_diff_list(
        &self,
        count: usize,
        reading: Option<usize>,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (added, removed) = self.changes.totals();
        let bar = bhippi_ui::scrollbar::for_handle(
            "diff-list-vbar",
            bhippi_ui::scrollbar::Axis::Vertical,
            &self.diff_list_scroll.0.borrow().base_handle.clone(),
            theme,
            window,
            cx,
        );
        let list = gpui::uniform_list(
            "diff-files",
            count,
            cx.processor(move |this, range: Range<usize>, window, cx| {
                let theme = bhippi_ui::theme::active_theme(window, cx);
                range
                    .filter_map(|ix| {
                        let file = this.changes.files().get(ix)?.clone();
                        Some(this.render_diff_list_row(ix, &file, reading == Some(ix), &theme, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(self.diff_list_scroll.clone())
        .size_full();
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(LIST_ROW_H))
                    .px_3()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(if count == 1 {
                        "1 changed file".to_string()
                    } else {
                        format!("{count} changed files")
                    })
                    .child(counts(added, removed, theme, cx)),
            )
            .child(div().relative().flex_1().min_h_0().pb(px(4.)).child(list).children(bar))
            .into_any_element()
    }

    fn render_diff_list_row(
        &self,
        ix: usize,
        file: &FileChange,
        reading: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (dir, name) = split_path(&file.path);
        let hover = theme.bg_hover;
        let path = file.path.clone();
        // One line height for both sizes of text, so they stand level.
        let line = px(20.);
        div()
            .id(("diff-list-row", ix))
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(LIST_ROW_H))
            .px_3()
            .cursor_pointer()
            .when(reading, |d| d.bg(theme.bg_active))
            .when(!reading, |d| d.hover(move |s| s.bg(hover)))
            .tooltip(bhippi_ui::kit::tooltip(file.path.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.show_diff_file(&path, window, cx);
            }))
            .child(icon(Icon::FileCode).flex_none().size(px(14.)).text_color(theme.text_faint))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .line_height(line)
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(relative(0.7))
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .text_color(name_colour(file.change, theme))
                            .child(name.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(dir.trim_end_matches('/').to_string()),
                    ),
            )
            .child(self.file_counts(&file.path, theme, cx))
            .into_any_element()
    }

    /// `+N −M` for a file, in green and red.
    fn file_counts(&self, path: &str, theme: &Theme, cx: &App) -> gpui::Div {
        let (added, removed) = match self.changes.diffs.get(path) {
            Some(Ok(diff)) => (diff.added, diff.removed),
            _ => (0, 0),
        };
        counts(added, removed, theme, cx)
    }

    /// A file's header row; `pinned`: the copy that stays at the top of the
    /// pane while the file's lines scroll under it.
    fn render_file_header(
        &self,
        ix: usize,
        file: &FileChange,
        pinned: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = |name: &str| {
            SharedString::from(format!("{name}{}-{ix}", if pinned { "-pinned" } else { "" }))
        };
        let collapsed = self.changes.collapsed.contains(&file.path);
        let (dir, name) = split_path(&file.path);
        let group = id("diff-file-group");
        let hover = theme.bg_hover;
        let (toggle_path, open_path, revert_file) =
            (file.path.clone(), file.path.clone(), file.clone());
        let gone = file.change == Change::Deleted;
        let on_hover = |button: gpui::Stateful<gpui::Div>| {
            button.invisible().group_hover(group.clone(), |s| s.visible())
        };

        div()
            .id(id("diff-file"))
            .group(group.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(FILE_HEADER_H))
            .pl_2()
            // Under the list's counts, and clear of the scrollbar.
            .pr(px(bhippi_ui::scrollbar::BAR + 4.))
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(bhippi_ui::kit::tooltip(file.path.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !this.changes.collapsed.remove(&toggle_path) {
                    this.changes.collapsed.insert(toggle_path.clone());
                    // Folded from half-way down: its header stays in sight.
                    if pinned {
                        this.show_folded_file(&toggle_path, window, cx);
                    }
                }
                cx.notify();
            }))
            .child(
                icon(if collapsed { Icon::ChevronRight } else { Icon::ChevronDown })
                    .size(px(14.))
                    .text_color(theme.text_faint),
            )
            .child(icon(Icon::FileCode).size(px(14.)).text_color(theme.text_muted))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(TEXT_UI))
                    .child(
                        div()
                            .min_w_0()
                            .ellipsis()
                            .text_color(theme.text_muted)
                            .child(dir.to_string()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(relative(0.85))
                            .ellipsis()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(name_colour(file.change, theme))
                            .child(name.to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .when(!gone, |d| {
                        d.child(
                            on_hover(bhippi_ui::kit::icon_button_sm(
                                id("diff-open"),
                                Icon::ExternalLink,
                                theme,
                            ))
                            .tooltip(bhippi_ui::kit::tooltip("Open the file"))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.show_panel(super::PaneTab::Files, window, cx);
                                    this.open_file(&open_path, window, cx);
                                },
                            )),
                        )
                    })
                    .child(
                        on_hover(bhippi_ui::kit::icon_button_sm(
                            id("diff-revert"),
                            Icon::Undo,
                            theme,
                        ))
                        .tooltip(bhippi_ui::kit::tooltip("Revert this file…"))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.changes.confirm_revert = Some(revert_file.clone());
                                // The question stands under the real header.
                                if pinned {
                                    this.show_diff_file(&revert_file.path, window, cx);
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(self.file_counts(&file.path, theme, cx))
            .into_any_element()
    }

    /// Scrolls so that the header of a file just folded is at the top.
    fn show_folded_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let geo = self.diff_geometry(window, cx);
        if let Some((top, _)) = self.diff_file_top(path, &geo) {
            let y = (top - FILE_HEADER_H).max(0.);
            self.diff_scroll.set_offset(gpui::point(px(0.), px(-y)));
        }
    }

    /// The given rows of one file.
    fn render_rows(
        &self,
        path: &str,
        diff: &FileDiff,
        rows: &[SplitRow],
        geo: &Geometry,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hits = self.hits_in(path);
        let paint = LinePaint {
            hits: &hits,
            language: bhippi_ui::syntax::Language::from_path(path),
            add_bg: tint(theme.diff_add, 0.11),
            del_bg: tint(theme.diff_del, 0.11),
            hit_bg: tint(theme.warn, 0.35),
            current_bg: tint(theme.accent, 0.6),
            geo,
            theme,
        };
        let paired = geo.split && !diff.one_sided();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .font_family(geo.mono.clone())
            .text_size(px(CODE_TEXT))
            .line_height(px(ROW_H))
            .children(rows.iter().map(|row| match *row {
                SplitRow::Pair { left, right } if paired => paint.split_row(diff, left, right),
                SplitRow::Pair { left, right } => {
                    paint.unified_row(diff, left.or(right).unwrap_or_default())
                }
                SplitRow::Fold { start, len } => self.fold_row(path, start, len, geo, theme, cx),
            }))
            .into_any_element()
    }

    /// The rows a file's diff shows now (folds the user opened stay open).
    pub(super) fn diff_rows(&self, path: &str, diff: &FileDiff) -> Vec<Row> {
        let unfolded: std::collections::HashSet<usize> = self
            .changes
            .unfolded
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, start)| *start)
            .collect();
        fold_rows(&diff.lines, CONTEXT, MIN_FOLD, &unfolded)
    }

    /// "N unmodified lines" across the whole row (it does not scroll
    /// sideways); a click unfolds it.
    fn fold_row(
        &self,
        path: &str,
        start: usize,
        len: usize,
        geo: &Geometry,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = (path.to_string(), start);
        let hover = theme.bg_active;
        div()
            .id(SharedString::from(format!("fold-{path}-{start}")))
            .flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_2()
            .h(px(FOLD_H))
            .pl(px(BAR_W + geo.num_w - 14.))
            .pr_4()
            .overflow_hidden()
            .bg(tint(theme.bg_raised, 0.55))
            .border_y_1()
            .border_color(theme.border)
            .font_family(bhippi_ui::theme::FONT_UI)
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.changes.unfolded.insert(key.clone());
                cx.notify();
            }))
            .child(icon(Icon::UnfoldVertical).size(px(13.)).text_color(theme.text_faint))
            .child(format!("{len} unmodified line{}", if len == 1 { "" } else { "s" }))
            .into_any_element()
    }

    fn render_revert_confirm(
        &self,
        file: FileChange,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let what = if matches!(file.change, Change::Untracked | Change::Added) {
            "This deletes the new file."
        } else {
            "This puts it back to the last commit."
        };
        let button = |id: &'static str, label: &'static str| {
            dialog::button(id, label, ButtonKind::Secondary, theme)
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .gap_1()
            .w_full()
            .h(px(CONFIRM_H))
            .overflow_hidden()
            .px_3()
            .bg(theme.warn_soft)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(TEXT_UI))
            .child(
                div()
                    .ellipsis()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("Revert {}?", file.path)),
            )
            .child(
                div()
                    .ellipsis()
                    .text_color(theme.text_muted)
                    .child(format!("{what} It cannot be undone.")),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .mt_1()
                    .child(button("revert-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.changes.confirm_revert = None;
                            cx.notify();
                        },
                    )))
                    .child(button("revert-confirm", "Revert").text_color(theme.danger).on_click(
                        cx.listener(move |this, _, _, cx| this.revert(file.clone(), cx)),
                    )),
            )
    }
}

/// Which file a side-by-side half shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Old,
    New,
}

/// How the Diff pane's rows are laid out this frame (see `diff_geometry`).
pub(super) struct Geometry {
    pub mono: SharedString,
    pub letters: Letters,
    /// Width of one monospace character at the code size.
    pub char_w: f32,
    /// Width of one line-number column.
    pub num_w: f32,
    /// Width of the lines' area.
    pub body_w: f32,
    /// Side by side, and wide enough for it.
    pub split: bool,
    /// Room for text in one column (the whole row, or one half), in pixels.
    pub text_w: f32,
    /// How far the lines can scroll sideways, and how far they are.
    pub max_hx: f32,
    pub hx: f32,
    pub wrap: bool,
}

impl Geometry {
    /// Room for the text of one of a file's lines. Below each other every
    /// file has both columns of numbers, so all text starts at the same
    /// place; side by side a new or deleted file has the whole width.
    pub fn text_width(&self, diff: &FileDiff) -> f32 {
        let (column, numbers) = match (diff.one_sided(), self.split) {
            (true, true) => (self.body_w, 1.),
            (false, true) => ((self.body_w - 1.) / 2., 1.),
            (_, false) => (self.body_w, 2.),
        };
        let gutter = BAR_W + numbers * self.num_w + TEXT_PAD_L + TEXT_PAD_R;
        (column - gutter).max(self.char_w * 8.)
    }

    /// Height of a line in this much room: one row, or as many as it goes
    /// on below.
    fn line_h(&self, text: &str, room: f32) -> f32 {
        // Nearly every line fits, whatever its tabs do.
        if !self.wrap || text.len() as f32 * 4. * self.char_w <= room {
            return ROW_H;
        }
        self.letters.count(&expand_tabs(text), room) as f32 * ROW_H
    }

    /// How far below a line's top the row is on which this byte of its shown
    /// text stands.
    pub fn below(&self, text: &str, byte: usize, room: f32) -> f32 {
        if !self.wrap {
            return 0.;
        }
        let rows = self.letters.rows(&expand_tabs(text), room);
        rows.partition_point(|r| r.bytes.end <= byte).min(rows.len() - 1) as f32 * ROW_H
    }

    /// Where a character column starts, from the left of the text area
    /// (before sideways scrolling).
    pub fn column_x(&self, col: usize) -> f32 {
        TEXT_PAD_L + col as f32 * self.char_w
    }
}

/// How the parts of a line look, by their bytes.
type Marks = Vec<(Range<usize>, HighlightStyle)>;

/// How diff lines are drawn: colours, search hits, syntax.
struct LinePaint<'a> {
    /// Search hits in this file: line, byte range, and whether it is the current one.
    hits: &'a [(usize, Range<usize>, bool)],
    language: Option<bhippi_ui::syntax::Language>,
    add_bg: Rgba,
    del_bg: Rgba,
    hit_bg: Rgba,
    current_bg: Rgba,
    geo: &'a Geometry,
    theme: &'a Theme,
}

impl LinePaint<'_> {
    fn text(&self, diff: &FileDiff, ix: usize) -> (String, Marks) {
        let text = expand_tabs(&diff.lines[ix].text);
        let mut state = diff.state_at(ix);
        let syntax = bhippi_ui::syntax::highlights(&text, self.language, &mut state, self.theme);
        let in_line = |current: bool| -> Vec<Range<usize>> {
            self.hits
                .iter()
                .filter(|(line, _, c)| *line == ix && (!current || *c))
                .map(|(_, r, _)| r.clone())
                .collect()
        };
        let marks = overlay(&syntax, &in_line(false), |b| with_bg(b, self.hit_bg));
        let marks = overlay(&marks, &in_line(true), |b| with_bg(b, self.current_bg));
        (text, marks)
    }

    /// A line number; it stays put while the text scrolls sideways.
    fn number(&self, n: Option<u32>) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .justify_end()
            .items_center()
            .w(px(self.geo.num_w))
            .h(px(ROW_H))
            .pr_2()
            .text_color(self.theme.text_faint)
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    }

    /// The coloured bar at the left edge of a changed line.
    fn bar(&self, bar: Option<Rgba>) -> gpui::Div {
        div().flex_none().w(px(BAR_W)).when_some(bar, |d, bar| d.bg(bar))
    }

    /// The text: on as many rows as it takes, or one line clipped to the
    /// column and moved by the sideways scroll.
    fn text_cell(&self, (text, marks): (String, Marks)) -> gpui::Div {
        if self.geo.wrap {
            return div()
                .flex_1()
                .min_w_0()
                .pl(px(TEXT_PAD_L))
                .pr(px(TEXT_PAD_R))
                .text_color(self.theme.text)
                .child(code_text(text).with_highlights(marks));
        }
        let text = StyledText::new(text).with_highlights(marks);
        div().flex_1().min_w_0().h(px(ROW_H)).overflow_hidden().child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .h_full()
                .ml(px(-self.geo.hx))
                .pl(px(TEXT_PAD_L))
                .pr(px(TEXT_PAD_R))
                .whitespace_nowrap()
                .text_color(self.theme.text)
                .child(text),
        )
    }

    fn colours(&self, kind: LineKind) -> (Option<Rgba>, Option<Rgba>) {
        match kind {
            LineKind::Added => (Some(self.add_bg), Some(self.theme.diff_add)),
            LineKind::Removed => (Some(self.del_bg), Some(self.theme.diff_del)),
            LineKind::Context => (None, None),
        }
    }

    /// Old and new numbers, then the line.
    fn unified_row(&self, diff: &FileDiff, ix: usize) -> AnyElement {
        let line = &diff.lines[ix];
        let (bg, bar) = self.colours(line.kind);
        div()
            .flex()
            .flex_none()
            .w_full()
            .min_h(px(ROW_H))
            .when_some(bg, |d, bg| d.bg(bg))
            .child(self.bar(bar))
            .map(|d| {
                if self.geo.split {
                    // A new or deleted file beside files in two halves.
                    d.child(self.number(line.new.or(line.old)))
                } else {
                    d.child(self.number(line.old)).child(self.number(line.new))
                }
            })
            .child(self.text_cell(self.text(diff, ix)))
            .into_any_element()
    }

    /// Both halves of a side-by-side row, drawn as one row so they stay
    /// level when lines wrap.
    fn split_row(&self, diff: &FileDiff, left: Option<usize>, right: Option<usize>) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .w_full()
            .min_h(px(ROW_H))
            .child(self.half(diff, left, Side::Old))
            .child(div().flex_none().w(px(1.)).bg(self.theme.border))
            .child(self.half(diff, right, Side::New))
            .into_any_element()
    }

    /// One half of a side-by-side row; an empty half is a shaded gap.
    fn half(&self, diff: &FileDiff, ix: Option<usize>, side: Side) -> gpui::Div {
        let half = div().flex().flex_1().flex_basis(relative(0.)).min_w_0();
        let Some(ix) = ix else {
            return half.bg(tint(self.theme.bg_raised, 0.45));
        };
        let line = &diff.lines[ix];
        let (bg, bar) = self.colours(line.kind);
        let number = if side == Side::Old { line.old } else { line.new };
        half.when_some(bg, |d, bg| d.bg(bg))
            .child(self.bar(bar))
            .child(self.number(number))
            .child(self.text_cell(self.text(diff, ix)))
    }
}

/// A syntax style (or none) with a search-hit background.
fn with_bg(base: Option<&HighlightStyle>, bg: Rgba) -> HighlightStyle {
    let mut style = base.cloned().unwrap_or_default();
    style.background_color = Some(bg.into());
    style
}

/// `src/ui/view.rs` → (`src/ui/`, `view.rs`).
fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(at) => (&path[..=at], &path[at + 1..]),
        None => ("", path),
    }
}

fn name_colour(change: Change, theme: &Theme) -> Rgba {
    match change {
        Change::Added | Change::Untracked => theme.diff_add,
        Change::Deleted => theme.diff_del,
        Change::Modified | Change::Renamed => theme.text,
    }
}

/// Tabs as four spaces, so code lines up in the monospace column.
pub(super) fn expand_tabs(text: &str) -> String {
    let text = if text.is_empty() { " " } else { text };
    text.replace('\t', "    ")
}

/// `+N −M`, in green and red, digits of one width.
fn counts(added: usize, removed: usize, theme: &Theme, cx: &App) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .font_family(mono_family(cx))
        .text_size(px(TEXT_META))
        .when(added > 0, |d| d.child(div().text_color(theme.diff_add).child(format!("+{added}"))))
        .when(removed > 0, |d| {
            d.child(div().text_color(theme.diff_del).child(format!("−{removed}")))
        })
}

fn note_row(text: SharedString, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(NOTE_H))
        .px_4()
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(div().min_w_0().ellipsis().child(text))
        .into_any_element()
}

/// A centred icon, title and one line of explanation, for empty panes.
pub(super) use bhippi_ui::empty::empty_state;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_split_into_folder_and_name() {
        assert_eq!(split_path("src/ui/view.rs"), ("src/ui/", "view.rs"));
        assert_eq!(split_path("README.md"), ("", "README.md"));
        assert_eq!(expand_tabs("\tx"), "    x");
        assert_eq!(expand_tabs(""), " ");
    }
}
