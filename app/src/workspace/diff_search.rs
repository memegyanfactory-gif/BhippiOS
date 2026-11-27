//! Side pane → Diff → search (Ctrl+F in the pane): every hit highlighted,
//! the current one stronger, Enter / ↓ for the next and ↑ for the previous;
//! jumping to a hit opens its file and fold and scrolls it into view.

use std::ops::Range;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{TEXT_META, TEXT_UI, TOOLBAR_H, Theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{AnyElement, AppContext as _, Context, Entity, Window, div, point, prelude::*, px};

use super::Workspace;
use super::diff_model::{
    Match, find_matches, fold_hiding, split_offset, split_rows, unified_offset,
};
use super::diff_pane::{FILE_HEADER_H, FOLD_H, ROW_H, expand_tabs};

/// Approximate width of one character of the 12 px monospace text.
const CHAR_W: f32 = 7.2;

/// The open search box and what it found.
pub struct DiffSearch {
    pub input: Entity<TextInput>,
    pub query: String,
    /// Hits across the files, in the pane's order: path and where.
    pub hits: Vec<(String, Match)>,
    pub current: usize,
}

impl Workspace {
    /// Opens the search box (or focuses it again).
    pub(super) fn open_diff_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = &self.changes.search {
            let input = search.input.clone();
            input.update(cx, |i, _| i.focus(window));
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Find in diff", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, input, event, window, cx| match event {
            TextInputEvent::Changed => {
                let text = input.read(cx).text().to_string();
                if let Some(search) = &mut this.changes.search {
                    search.query = text;
                    search.current = 0;
                }
                this.recompute_diff_hits();
                if this.changes.search.as_ref().is_some_and(|s| !s.hits.is_empty()) {
                    this.reveal_hit(window, cx);
                }
                cx.notify();
            }
            TextInputEvent::Submit(_) => this.step_diff_hit(1, window, cx),
            TextInputEvent::PasteImage { .. } => {}
        })
        .detach();
        input.update(cx, |i, _| i.focus(window));
        self.changes.search =
            Some(DiffSearch { input, query: String::new(), hits: Vec::new(), current: 0 });
        cx.notify();
    }

    pub(super) fn close_diff_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes.search.take().is_some() {
            window.focus(&self.diff_focus);
            cx.notify();
        }
    }

    /// Finds the query again in every loaded diff (after typing or a refresh).
    pub(super) fn recompute_diff_hits(&mut self) {
        let Some(search) = &self.changes.search else { return };
        let query = search.query.clone();
        let mut hits = Vec::new();
        if !query.trim().is_empty() {
            for file in self.changes.files() {
                if let Some(Ok(diff)) = self.changes.diffs.get(&file.path) {
                    hits.extend(
                        find_matches(&diff.lines, &query, expand_tabs)
                            .into_iter()
                            .map(|m| (file.path.clone(), m)),
                    );
                }
            }
        }
        if let Some(search) = &mut self.changes.search {
            search.current = search.current.min(hits.len().saturating_sub(1));
            search.hits = hits;
        }
    }

    /// The hits in one file, for drawing: line, range, current or not.
    pub(super) fn hits_in(&self, path: &str) -> Vec<(usize, Range<usize>, bool)> {
        let Some(search) = &self.changes.search else { return Vec::new() };
        search
            .hits
            .iter()
            .enumerate()
            .filter(|(_, (p, _))| p == path)
            .map(|(ix, (_, m))| (m.line, m.range.clone(), ix == search.current))
            .collect()
    }

    /// Moves to the next (`1`) or previous (`-1`) hit, wrapping around.
    pub(super) fn step_diff_hit(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(search) = &mut self.changes.search else { return };
        let count = search.hits.len();
        if count == 0 {
            return;
        }
        search.current = (search.current as isize + delta).rem_euclid(count as isize) as usize;
        self.reveal_hit(window, cx);
        cx.notify();
    }

    /// Opens the current hit's file and fold, then scrolls to it once the
    /// next frame has laid them out.
    fn reveal_hit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, hit)) =
            self.changes.search.as_ref().and_then(|s| s.hits.get(s.current).cloned())
        else {
            return;
        };
        self.changes.collapsed.remove(&path);
        if let Some(Ok(diff)) = self.changes.diffs.get(&path) {
            let rows = self.diff_rows(&path, diff);
            if let Some(start) = fold_hiding(&rows, hit.line) {
                self.changes.unfolded.insert((path.clone(), start));
            }
        }
        cx.on_next_frame(window, |this, _, cx| {
            this.scroll_to_hit();
            cx.notify();
        });
    }

    /// Puts the current hit about a third of the way down the pane, and
    /// scrolls its file sideways when the hit is off to the right.
    fn scroll_to_hit(&self) {
        let Some((path, hit)) =
            self.changes.search.as_ref().and_then(|s| s.hits.get(s.current).cloned())
        else {
            return;
        };
        let Some(file_ix) = self.changes.files().iter().position(|f| f.path == path) else {
            return;
        };
        let Some(Ok(diff)) = self.changes.diffs.get(&path) else { return };
        let rows = self.diff_rows(&path, diff);
        let offset = if self.changes.split {
            split_offset(&split_rows(&diff.lines, &rows), hit.line, ROW_H, FOLD_H)
        } else {
            unified_offset(&rows, hit.line, ROW_H, FOLD_H)
        };
        let (Some(offset), Some(item)) = (offset, self.diff_scroll.bounds_for_item(file_ix)) else {
            return;
        };
        let pane = self.diff_scroll.bounds();
        let top = f32::from(item.top() - pane.top()) + FILE_HEADER_H + offset;
        let height = f32::from(pane.size.height);
        let max = f32::from(self.diff_scroll.max_offset().height);
        let y = (top - height / 3.).clamp(0., max.max(0.));
        let x = self.diff_scroll.offset().x;
        self.diff_scroll.set_offset(point(x, px(-y)));

        // Sideways: where the hit starts, past the line numbers.
        let line = &diff.lines[hit.line];
        let shown = expand_tabs(&line.text);
        let col = shown[..hit.range.start.min(shown.len())].chars().count() as f32;
        let gutter = if self.changes.split { 3. + 42. + 8. } else { 3. + 42. + 42. + 8. };
        let hit_x = gutter + col * CHAR_W;
        let (unified_or_left, right) = self.changes.hscroll_for(&path);
        let handle = match (self.changes.split, line.kind) {
            (true, super::diff_model::LineKind::Added) => right,
            _ => unified_or_left,
        };
        let width = f32::from(handle.bounds().size.width);
        let current = handle.offset();
        let new_x = if hit_x + 40. > width { -(hit_x - width / 2.).max(0.) } else { 0. };
        handle.set_offset(point(px(new_x), current.y));
    }

    /// The bar above the diffs while searching.
    pub(super) fn render_diff_search(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let search = self.changes.search.as_ref()?;
        let count = search.hits.len();
        let status = if search.query.trim().is_empty() {
            String::new()
        } else if count == 0 {
            "No results".to_string()
        } else {
            format!("{} of {count}", search.current + 1)
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .h(px(TOOLBAR_H))
                .pl_3()
                .pr_1p5()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.panel)
                .child(icon(Icon::Search).size(px(14.)).text_color(theme.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ml_1()
                        .text_size(px(TEXT_UI))
                        .child(search.input.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .px_1()
                        .text_size(px(TEXT_META))
                        .text_color(if count == 0 && !search.query.is_empty() {
                            theme.danger
                        } else {
                            theme.text_muted
                        })
                        .child(status),
                )
                .child(
                    bhippi_ui::kit::icon_button_sm("diff-search-prev", Icon::ChevronUp, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Previous (Shift+F3)"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.step_diff_hit(-1, window, cx)),
                        ),
                )
                .child(
                    bhippi_ui::kit::icon_button_sm("diff-search-next", Icon::ChevronDown, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Next (Enter, F3)"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.step_diff_hit(1, window, cx)),
                        ),
                )
                .child(
                    bhippi_ui::kit::icon_button_sm("diff-search-close", Icon::Close, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Close (Esc)"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_diff_search(window, cx)),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The smoke run's search: opens the box with `query` and jumps to the
    /// first hit.
    pub fn demo_diff_search(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_diff_search(window, cx);
        if let Some(search) = &self.changes.search {
            let input = search.input.clone();
            input.update(cx, |i, cx| i.set_text(query, cx));
        }
        if let Some(search) = &mut self.changes.search {
            search.query = query.to_string();
            search.current = 0;
        }
        self.recompute_diff_hits();
        self.reveal_hit(window, cx);
        cx.notify();
    }
}
