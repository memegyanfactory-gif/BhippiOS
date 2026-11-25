//! Side pane → Diff: every changed file of the focused chat as a unified or
//! side-by-side diff with line numbers, long unchanged runs folded, long
//! lines scrolling sideways (Shift+wheel), a file list with line counts,
//! search (Ctrl+F, see `diff_search`), and reverting a file.

use std::ops::Range;

use bhippi_git::{Change, FileChange};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{Theme, mono_family};
use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, Rgba, SharedString, Window, div, prelude::*,
    px, relative,
};

use super::Workspace;
use super::diff_model::{FileDiff, LineKind, Row, SplitRow, fold_rows, overlay, split_rows};
use super::sidebar::{bhippi_ui_tooltip, icon_button};

/// Unchanged lines kept next to each change.
const CONTEXT: usize = 3;
/// Shorter unchanged runs are shown rather than folded.
const MIN_FOLD: usize = 4;
/// Rows drawn across all files; past this a note says the rest is not shown.
const MAX_ROWS: usize = 4000;
/// Line height of diff rows.
pub(super) const ROW_H: f32 = 20.;
/// Height of an "N unmodified lines" row.
pub(super) const FOLD_H: f32 = 26.;
/// Height of a file's header row.
pub(super) const FILE_HEADER_H: f32 = 36.;
/// Below this pane width the file list sits above the diffs, not beside them.
const LIST_BESIDE_MIN_WIDTH: f32 = 640.;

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
        let mode = |id: &'static str, label: &'static str, on: bool| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex()
                .items_center()
                .h(px(20.))
                .px_2()
                .rounded(px(5.))
                .text_size(px(12.))
                .cursor_pointer()
                .text_color(if on { theme.text } else { theme.text_muted })
                .when(on, |b| b.bg(theme.bg_active))
                .when(!on, |b| b.hover(move |s| s.bg(hover)))
                .child(label)
        };
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(px(2.))
                    .mr_1()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(theme.border)
                    .child(mode("diff-unified", "Unified", !split).on_click(
                        cx.listener(|this, _, window, cx| this.set_diff_split(false, window, cx)),
                    ))
                    .child(mode("diff-split", "Split", split).on_click(
                        cx.listener(|this, _, window, cx| this.set_diff_split(true, window, cx)),
                    )),
            )
            .child(
                icon_button("diff-search", Icon::Search, theme)
                    .when(self.changes.search.is_some(), |b| b.bg(theme.bg_active))
                    .tooltip(bhippi_ui_tooltip("Find in diff (Ctrl+F)", theme))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.changes.search.is_some() {
                            this.close_diff_search(window, cx);
                        } else {
                            this.open_diff_search(window, cx);
                        }
                    })),
            )
            .child(
                icon_button("diff-list", Icon::List, theme)
                    .when(!self.changes.hide_list, |b| b.bg(theme.bg_active))
                    .tooltip(bhippi_ui_tooltip("Show files", theme))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.changes.hide_list = !this.changes.hide_list;
                        cx.notify();
                    })),
            )
            .child(
                icon_button(
                    "diff-fold-all",
                    if all_collapsed { Icon::UnfoldVertical } else { Icon::FoldVertical },
                    theme,
                )
                .tooltip(bhippi_ui_tooltip(
                    if all_collapsed { "Expand all files" } else { "Collapse all files" },
                    theme,
                ))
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
                icon_button("diff-refresh", Icon::Refresh, theme)
                    .tooltip(bhippi_ui_tooltip("Refresh", theme))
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
        _window: &mut Window,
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
                return empty_state(
                    Icon::CircleCheck,
                    "No changes",
                    "The working tree matches the last commit.",
                    theme,
                );
            }
            Some(Ok(files)) => files.clone(),
        };

        let mono = mono_family(cx);
        let mut body = div()
            .id("diff-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.diff_scroll);
        let mut budget = MAX_ROWS;
        for (ix, file) in files.iter().enumerate() {
            body = body.child(self.render_file_diff(ix, file, &mut budget, &mono, theme, cx));
        }

        if self.changes.hide_list {
            return body.into_any_element();
        }
        let list = self.render_diff_list(&files, theme, cx);
        if self.side_width() >= LIST_BESIDE_MIN_WIDTH {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(body)
                .child(
                    div()
                        .id("diff-files-beside")
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(240.))
                        .h_full()
                        .overflow_y_scroll()
                        .border_l_1()
                        .border_color(theme.border)
                        .child(list),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("diff-files-above")
                        .flex()
                        .flex_col()
                        .flex_none()
                        .max_h(px(168.))
                        .overflow_y_scroll()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(list),
                )
                .child(body)
                .into_any_element()
        }
    }

    /// One row per changed file: icon, name (new files green), folder, counts.
    fn render_diff_list(
        &self,
        files: &[FileChange],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut list = div().flex().flex_col().w_full().py_1();
        for (ix, file) in files.iter().enumerate() {
            let (dir, name) = split_path(&file.path);
            let hover = theme.bg_hover;
            let path = file.path.clone();
            list = list.child(
                div()
                    .id(("diff-list-row", ix))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(28.))
                    .px_3()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.changes.collapsed.remove(&path);
                        this.diff_scroll.scroll_to_top_of_item(ix);
                        cx.notify();
                    }))
                    .child(icon(Icon::FileCode).size(px(14.)).text_color(theme.text_faint))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_baseline()
                            .gap_1p5()
                            .text_size(px(13.))
                            .child(
                                div()
                                    .flex_none()
                                    .max_w_full()
                                    .truncate()
                                    .text_color(name_colour(file.change, theme))
                                    .child(name.to_string()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme.text_faint)
                                    .child(dir.to_string()),
                            ),
                    )
                    .child(self.counts(&file.path, theme, cx)),
            );
        }
        list
    }

    /// `+N −M` for a file, in green and red.
    fn counts(&self, path: &str, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (added, removed) = match self.changes.diffs.get(path) {
            Some(Ok(diff)) => (diff.added, diff.removed),
            _ => (0, 0),
        };
        div()
            .flex()
            .flex_none()
            .gap_1()
            .font_family(mono_family(cx))
            .text_size(px(12.))
            .when(added > 0, |d| {
                d.child(div().text_color(theme.diff_add).child(format!("+{added}")))
            })
            .when(removed > 0, |d| {
                d.child(div().text_color(theme.diff_del).child(format!("−{removed}")))
            })
    }

    /// A file's header row and, unless collapsed, its lines.
    fn render_file_diff(
        &self,
        ix: usize,
        file: &FileChange,
        budget: &mut usize,
        mono: &SharedString,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let collapsed = self.changes.collapsed.contains(&file.path);
        let (dir, name) = split_path(&file.path);
        let group = SharedString::from(format!("diff-file-{ix}"));
        let hover = theme.bg_hover;
        let (toggle_path, revert_file) = (file.path.clone(), file.clone());

        let header = div()
            .id(("diff-file", ix))
            .group(group.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(FILE_HEADER_H))
            .pl_2()
            .pr_2()
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.changes.collapsed.remove(&toggle_path) {
                    this.changes.collapsed.insert(toggle_path.clone());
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
                    .text_size(px(13.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.text_muted)
                            .child(dir.to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(name_colour(file.change, theme))
                            .child(name.to_string()),
                    ),
            )
            .child(self.counts(&file.path, theme, cx))
            .child(
                div()
                    .id(("diff-revert", ix))
                    .flex()
                    .items_center()
                    .h(px(22.))
                    .px_1p5()
                    .rounded(px(5.))
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .hover(|s| s.bg(theme.bg_active))
                    .child("Revert")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.changes.confirm_revert = Some(revert_file.clone());
                        cx.notify();
                    })),
            );

        let mut block = div().flex().flex_col().flex_none().w_full().child(header);
        if self.changes.confirm_revert.as_ref().is_some_and(|f| f.path == file.path) {
            block = block.child(self.render_revert_confirm(file.clone(), theme, cx));
        }
        if collapsed {
            return block.into_any_element();
        }
        let lines = match self.changes.diffs.get(&file.path) {
            None => {
                return block
                    .child(note_row("Too many files: diff not loaded.", theme))
                    .into_any_element();
            }
            Some(Err(message)) => return block.child(note_row(message, theme)).into_any_element(),
            Some(Ok(diff)) if diff.binary => {
                return block.child(note_row("Binary file", theme)).into_any_element();
            }
            Some(Ok(diff)) if diff.lines.is_empty() => {
                return block.child(note_row("No line changes", theme)).into_any_element();
            }
            Some(Ok(diff)) => diff,
        };
        block
            .child(self.render_lines(&file.path, lines, budget, mono, theme, cx))
            .into_any_element()
    }

    fn render_lines(
        &self,
        path: &str,
        diff: &FileDiff,
        budget: &mut usize,
        mono: &SharedString,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.diff_rows(path, diff);
        let hits = self.hits_in(path);
        let language = bhippi_ui::syntax::Language::from_path(path);
        let paint = LinePaint {
            hits: &hits,
            language,
            add_bg: tint(theme.diff_add, 0.11),
            del_bg: tint(theme.diff_del, 0.11),
            hit_bg: tint(theme.warn, 0.35),
            current_bg: tint(theme.accent, 0.6),
            theme,
        };
        let hscroll = self.changes.hscroll_for(path);
        if self.changes.split {
            let split = split_rows(&diff.lines, &rows);
            let mut left = Column::new(mono);
            let mut right = Column::new(mono);
            let (mut left_state, mut right_state) = Default::default();
            for (shown, row) in split.iter().enumerate() {
                if *budget == 0 {
                    let rest = split.len() - shown;
                    left.push(note_row(&format!("{rest} more rows not shown"), theme));
                    right.push(div().h(px(33.)).into_any_element());
                    break;
                }
                *budget -= 1;
                match *row {
                    SplitRow::Pair { left: l, right: r } => {
                        left.push(paint.side_row(diff, l, Side::Old, &mut left_state));
                        right.push(paint.side_row(diff, r, Side::New, &mut right_state));
                    }
                    SplitRow::Fold { start, len } => {
                        left.push(self.fold_row(path, start, len, true, theme, cx));
                        right.push(self.fold_row(path, start, len, false, theme, cx));
                    }
                }
            }
            return div()
                .flex()
                .w_full()
                .child(
                    h_scroll(SharedString::from(format!("diff-l-{path}")), &hscroll.0)
                        .flex_none()
                        .w(relative(0.5))
                        .child(left.finish()),
                )
                .child(div().flex_none().w(px(1.)).bg(theme.border))
                .child(
                    h_scroll(SharedString::from(format!("diff-r-{path}")), &hscroll.1)
                        .flex_1()
                        .min_w_0()
                        .child(right.finish()),
                )
                .into_any_element();
        }

        // Comments and strings that span lines carry on across shown rows.
        let mut syntax_state = bhippi_ui::syntax::LineState::default();
        let mut column = Column::new(mono);
        for (shown, row) in rows.iter().enumerate() {
            if *budget == 0 {
                let rest = rows.len() - shown;
                column.push(note_row(&format!("{rest} more rows not shown"), theme));
                break;
            }
            *budget -= 1;
            match *row {
                Row::Line(ix) => column.push(paint.unified_row(diff, ix, &mut syntax_state)),
                Row::Fold { start, len } => {
                    column.push(self.fold_row(path, start, len, true, theme, cx));
                }
            }
        }
        h_scroll(SharedString::from(format!("diff-u-{path}")), &hscroll.0)
            .w_full()
            .child(column.finish())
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

    /// "N unmodified lines" (with `label`), or the same band without text
    /// for the right half of the side-by-side view; a click unfolds it.
    fn fold_row(
        &self,
        path: &str,
        start: usize,
        len: usize,
        label: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = (path.to_string(), start);
        let hover = theme.bg_active;
        div()
            .id(SharedString::from(format!("fold-{path}-{start}-{label}")))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(FOLD_H))
            .pl(px(3. + 42. - 14.))
            .pr_4()
            .bg(tint(theme.bg_raised, 0.55))
            .border_y_1()
            .border_color(theme.border)
            .font_family(bhippi_ui::theme::FONT_UI)
            .text_size(px(12.))
            .text_color(theme.text_muted)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.changes.unfolded.insert(key.clone());
                cx.notify();
            }))
            .when(label, |row| {
                row.child(icon(Icon::UnfoldVertical).size(px(13.)).text_color(theme.text_faint))
                    .child(format!("{len} unmodified line{}", if len == 1 { "" } else { "s" }))
            })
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
            let hover = theme.bg_hover;
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_raised)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(label)
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2p5()
            .bg(theme.warn_soft)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(13.))
            .child(div().font_weight(FontWeight::MEDIUM).child(format!("Revert {}?", file.path)))
            .child(div().text_color(theme.text_muted).child(format!("{what} It cannot be undone.")))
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

/// A vertical list of diff rows, as wide as its widest row (at least the
/// pane), so long lines scroll sideways instead of being cut off.
struct Column {
    el: gpui::Div,
}

impl Column {
    fn new(mono: &SharedString) -> Self {
        Self {
            el: div()
                .flex()
                .flex_col()
                .flex_none()
                .min_w_full()
                .font_family(mono.clone())
                .text_size(px(12.)),
        }
    }

    fn push(&mut self, row: AnyElement) {
        self.el = std::mem::replace(&mut self.el, div()).child(row);
    }

    fn finish(self) -> gpui::Div {
        self.el
    }
}

/// A container that scrolls sideways with Shift+wheel (or a sideways
/// wheel), leaving plain wheel turns to the pane's vertical scroll.
fn h_scroll(id: SharedString, handle: &gpui::ScrollHandle) -> gpui::Stateful<gpui::Div> {
    let mut el = div().id(id).flex().overflow_x_scroll().track_scroll(handle);
    el.style().restrict_scroll_to_axis = Some(true);
    el
}

/// How diff lines are drawn: colours, search hits, syntax.
struct LinePaint<'a> {
    /// Search hits in this file: line, byte range, and whether it is the current one.
    hits: &'a [(usize, Range<usize>, bool)],
    language: Option<bhippi_ui::syntax::Language>,
    add_bg: Rgba,
    del_bg: Rgba,
    hit_bg: Rgba,
    current_bg: Rgba,
    theme: &'a Theme,
}

impl LinePaint<'_> {
    fn text(
        &self,
        ix: usize,
        raw: &str,
        state: &mut bhippi_ui::syntax::LineState,
    ) -> gpui::StyledText {
        let text = expand_tabs(raw);
        let syntax = bhippi_ui::syntax::highlights(&text, self.language, state, self.theme);
        let in_line = |current: bool| -> Vec<Range<usize>> {
            self.hits
                .iter()
                .filter(|(line, _, c)| *line == ix && (!current || *c))
                .map(|(_, r, _)| r.clone())
                .collect()
        };
        let marks = overlay(&syntax, &in_line(false), |b| with_bg(b, self.hit_bg));
        let marks = overlay(&marks, &in_line(true), |b| with_bg(b, self.current_bg));
        gpui::StyledText::new(text).with_highlights(marks)
    }

    fn number(&self, n: Option<u32>) -> gpui::Div {
        div()
            .flex_none()
            .w(px(42.))
            .pr_2()
            .text_right()
            .text_color(self.theme.text_faint)
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    }

    fn row(&self, bg: Option<Rgba>, bar: Option<Rgba>) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW_H))
            .when_some(bg, |d, bg| d.bg(bg))
            .child(div().flex_none().w(px(3.)).h_full().when_some(bar, |d, bar| d.bg(bar)))
    }

    fn text_cell(&self, text: gpui::StyledText) -> gpui::Div {
        div().flex_none().pl_2().pr_4().whitespace_nowrap().text_color(self.theme.text).child(text)
    }

    /// Old and new numbers, then the line.
    fn unified_row(
        &self,
        diff: &FileDiff,
        ix: usize,
        state: &mut bhippi_ui::syntax::LineState,
    ) -> AnyElement {
        let line = &diff.lines[ix];
        let (bg, bar) = match line.kind {
            LineKind::Added => (Some(self.add_bg), Some(self.theme.diff_add)),
            LineKind::Removed => (Some(self.del_bg), Some(self.theme.diff_del)),
            LineKind::Context => (None, None),
        };
        self.row(bg, bar)
            .child(self.number(line.old))
            .child(self.number(line.new))
            .child(self.text_cell(self.text(ix, &line.text, state)))
            .into_any_element()
    }

    /// One half of a side-by-side row; an empty half is a shaded gap.
    fn side_row(
        &self,
        diff: &FileDiff,
        ix: Option<usize>,
        side: Side,
        state: &mut bhippi_ui::syntax::LineState,
    ) -> AnyElement {
        let Some(ix) = ix else {
            return div()
                .flex_none()
                .h(px(ROW_H))
                .bg(tint(self.theme.bg_raised, 0.45))
                .into_any_element();
        };
        let line = &diff.lines[ix];
        let (bg, bar) = match (line.kind, side) {
            (LineKind::Removed, _) => (Some(self.del_bg), Some(self.theme.diff_del)),
            (LineKind::Added, _) => (Some(self.add_bg), Some(self.theme.diff_add)),
            (LineKind::Context, _) => (None, None),
        };
        let number = if side == Side::Old { line.old } else { line.new };
        self.row(bg, bar)
            .child(self.number(number))
            .child(self.text_cell(self.text(ix, &line.text, state)))
            .into_any_element()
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

fn tint(colour: Rgba, alpha: f32) -> Rgba {
    Rgba { a: alpha, ..colour }
}

/// Tabs as four spaces, so code lines up in the monospace column.
pub(super) fn expand_tabs(text: &str) -> String {
    let text = if text.is_empty() { " " } else { text };
    text.replace('\t', "    ")
}

fn note_row(text: &str, theme: &Theme) -> AnyElement {
    div()
        .px_4()
        .py_2()
        .text_size(px(12.))
        .text_color(theme.text_muted)
        .child(text.to_string())
        .into_any_element()
}

/// A centred icon, title and one line of explanation, for empty panes.
pub(super) fn empty_state(glyph: Icon, title: &str, detail: &str, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .child(icon(glyph).size(px(28.)).text_color(theme.text_faint))
        .child(
            div()
                .mt_1()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .child(title.to_string()),
        )
        .when(!detail.is_empty(), |d| {
            d.child(
                div()
                    .max_w(px(300.))
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child(detail.to_string()),
            )
        })
        .into_any_element()
}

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
