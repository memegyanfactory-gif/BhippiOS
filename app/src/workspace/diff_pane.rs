//! Side pane → Diff: every changed file of the focused chat as a unified or
//! side-by-side diff with line numbers, long unchanged runs folded, long
//! lines going on below (or, with "Wrap lines" off, remembered, scrolling
//! sideways together while the line numbers stay put), a file list with line
//! counts, search (Ctrl+F, see `diff_search`), and reverting a file.

use std::ops::Range;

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
use super::diff_model::{FileDiff, LineKind, Row, SplitRow, fold_rows, overlay, split_rows};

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
/// Below this pane width the header shows one view toggle, not two labels.
const COMPACT_HEADER_WIDTH: f32 = 560.;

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
                    "Side by side: on"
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
        let mut budget = MAX_ROWS;
        let shown = self.diff_window(files.len(), window);
        for (ix, file) in files.iter().enumerate() {
            let cull = shown.as_ref().and_then(|w| w.get(ix).copied().flatten());
            body = body.child(self.render_file_diff(ix, file, &mut budget, cull, &geo, theme, cx));
        }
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
            .child(body)
            .child(self.width_watch(&geo))
            .children(vbar)
            .children(hbar);

        if self.changes.hide_list {
            return body.into_any_element();
        }
        let list = self.render_diff_list(&files, theme, cx);
        if self.tool_width(super::PaneTab::Diff) >= LIST_BESIDE_MIN_WIDTH {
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

    /// Widths the rows are laid out with this frame: the monospace character,
    /// the line-number columns, the room for text and how far it scrolls.
    pub(super) fn diff_geometry(&self, window: &Window, cx: &App) -> Geometry {
        let mono = mono_family(cx);
        let letters = Letters::new(&bhippi_ui::theme::mono_font(cx), px(CODE_TEXT), window);
        let char_w = letters.one();
        let (mut widest, mut last_line) = (0usize, 0u32);
        for file in self.changes.files() {
            if self.changes.collapsed.contains(&file.path) {
                continue;
            }
            if let Some(Ok(diff)) = self.changes.diffs.get(&file.path) {
                widest = widest.max(diff.widest);
                let last = |f: fn(&super::diff_model::DiffLine) -> Option<u32>| {
                    diff.lines.iter().rev().find_map(f).unwrap_or(0)
                };
                last_line = last_line.max(last(|l| l.old)).max(last(|l| l.new));
            }
        }
        let digits = last_line.max(1).ilog10() as f32 + 1.;
        let num_w = (digits * char_w + 12.).max(NUM_W);
        let mut body_w = f32::from(self.diff_scroll.bounds().size.width);
        if body_w <= 1. {
            body_w = self.tool_width(super::PaneTab::Diff).max(320.);
        }
        let split = self.changes.split;
        let (column_w, gutter) =
            if split { ((body_w - 1.) / 2., BAR_W + num_w) } else { (body_w, BAR_W + 2. * num_w) };
        let text_w = (column_w - gutter - TEXT_PAD_L - TEXT_PAD_R).max(char_w * 8.);
        let max_hx = (widest as f32 * char_w - text_w).max(0.);
        let wrap = self.changes.wrap;
        Geometry {
            mono,
            letters,
            body_w,
            char_w,
            num_w,
            text_w,
            max_hx,
            hx: if wrap { 0. } else { self.changes.hx.clamp(0., max_hx) },
            wrap,
        }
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
                    .tooltip(bhippi_ui::kit::tooltip(file.path.clone()))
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
                            .text_size(px(TEXT_UI))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(relative(0.7))
                                    .ellipsis()
                                    .text_color(name_colour(file.change, theme))
                                    .child(name.to_string()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .ellipsis()
                                    .text_size(px(TEXT_META))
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
            .text_size(px(TEXT_META))
            .when(added > 0, |d| {
                d.child(div().text_color(theme.diff_add).child(format!("+{added}")))
            })
            .when(removed > 0, |d| {
                d.child(div().text_color(theme.diff_del).child(format!("−{removed}")))
            })
    }

    /// A file's header row and, unless collapsed, its lines.
    /// The part of each file's rows worth building now: from the files'
    /// places in the last layout and the scroll, the band (in px from the
    /// top of the file's block) around what is on screen. Rows outside it
    /// become one empty spacer of the same height, so a long diff costs
    /// a screenful per redraw. `None`: build everything (the first layout is
    /// not known yet).
    fn diff_window(&self, files: usize, window: &mut Window) -> Option<Vec<Option<(f32, f32)>>> {
        let pane = self.diff_scroll.bounds();
        let height = f32::from(pane.size.height);
        if height <= 0. {
            return None;
        }
        let top = -f32::from(self.diff_scroll.offset().y);
        let tops: Vec<Option<f32>> = (0..files)
            .map(|ix| self.diff_scroll.bounds_for_item(ix).map(|b| f32::from(b.top() - pane.top())))
            .collect();
        // Files moved since the last frame (a fold opened, a file collapsed):
        // draw once more so the band matches where they are now.
        if *self.changes.cull_tops.borrow() != tops {
            self.changes.cull_tops.replace(tops.clone());
            window.request_animation_frame();
        }
        // A screen above and below, so fast scrolling never shows a gap.
        let (from, to) = (top - height, top + 2. * height);
        Some(tops.into_iter().map(|t| t.map(|t| (from - t, to - t))).collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_file_diff(
        &self,
        ix: usize,
        file: &FileChange,
        budget: &mut usize,
        cull: Option<(f32, f32)>,
        geo: &Geometry,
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
            .tooltip(bhippi_ui::kit::tooltip(file.path.clone()))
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
            .child(self.counts(&file.path, theme, cx))
            .child(
                div()
                    .id(("diff-revert", ix))
                    .flex()
                    .items_center()
                    .h(px(22.))
                    .px_1p5()
                    .rounded(px(RADIUS_SM))
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .text_size(px(TEXT_META))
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
        // The rows start under the header (the band is from the block's top).
        let mut cull = cull.map(|(a, b)| (a - FILE_HEADER_H, b - FILE_HEADER_H));
        if self.changes.confirm_revert.as_ref().is_some_and(|f| f.path == file.path) {
            block = block.child(self.render_revert_confirm(file.clone(), theme, cx));
            cull = None;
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
            .child(self.render_lines(&file.path, lines, budget, cull, geo, theme, cx))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_lines(
        &self,
        path: &str,
        diff: &FileDiff,
        budget: &mut usize,
        cull: Option<(f32, f32)>,
        geo: &Geometry,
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
            geo,
            theme,
        };
        let mut column = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .font_family(geo.mono.clone())
            .text_size(px(CODE_TEXT))
            .line_height(px(ROW_H));
        // Rows outside the band are skipped (one spacer per run of them);
        // their syntax state still carries on.
        let mut band = Band { cull, y: 0., gap: 0. };
        let skip = |ix: Option<usize>, state: &mut bhippi_ui::syntax::LineState| {
            if let (Some(ix), Some(lang)) = (ix, language) {
                bhippi_ui::syntax::highlight_line(&expand_tabs(&diff.lines[ix].text), lang, state);
            }
        };
        if self.changes.split {
            let split = split_rows(&diff.lines, &rows);
            let (mut left_state, mut right_state) = Default::default();
            for (shown, row) in split.iter().enumerate() {
                if *budget == 0 {
                    column = band.flush(column);
                    let rest = split.len() - shown;
                    column = column.child(note_row(&format!("{rest} more rows not shown"), theme));
                    break;
                }
                *budget -= 1;
                let high =
                    |ix: Option<usize>| ix.map_or(ROW_H, |ix| geo.line_h(&diff.lines[ix].text));
                let h = match *row {
                    SplitRow::Fold { .. } => FOLD_H,
                    SplitRow::Pair { left, right } => high(left).max(high(right)),
                };
                if band.skip(h) {
                    if let SplitRow::Pair { left, right } = *row {
                        skip(left, &mut left_state);
                        skip(right, &mut right_state);
                    }
                    continue;
                }
                column = band.flush(column);
                column = column.child(match *row {
                    SplitRow::Pair { left, right } => {
                        paint.split_row(diff, left, right, &mut left_state, &mut right_state)
                    }
                    SplitRow::Fold { start, len } => {
                        self.fold_row(path, start, len, geo, theme, cx)
                    }
                });
            }
            return band.flush(column).into_any_element();
        }

        // Comments and strings that span lines carry on across shown rows.
        let mut syntax_state = bhippi_ui::syntax::LineState::default();
        for (shown, row) in rows.iter().enumerate() {
            if *budget == 0 {
                column = band.flush(column);
                let rest = rows.len() - shown;
                column = column.child(note_row(&format!("{rest} more rows not shown"), theme));
                break;
            }
            *budget -= 1;
            let h = match *row {
                Row::Fold { .. } => FOLD_H,
                Row::Line(ix) => geo.line_h(&diff.lines[ix].text),
            };
            if band.skip(h) {
                if let Row::Line(ix) = *row {
                    skip(Some(ix), &mut syntax_state);
                }
                continue;
            }
            column = band.flush(column);
            column = column.child(match *row {
                Row::Line(ix) => paint.unified_row(diff, ix, &mut syntax_state),
                Row::Fold { start, len } => self.fold_row(path, start, len, geo, theme, cx),
            });
        }
        band.flush(column).into_any_element()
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
            .gap_1()
            .px_3()
            .py_2p5()
            .bg(theme.warn_soft)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(TEXT_UI))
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

/// How the Diff pane's rows are laid out this frame (see `diff_geometry`).
pub(super) struct Geometry {
    pub mono: SharedString,
    pub letters: Letters,
    /// The width all of it was worked out for.
    pub body_w: f32,
    /// Width of one monospace character at the code size.
    pub char_w: f32,
    /// Width of one line-number column.
    pub num_w: f32,
    /// Room for text in one column (the whole row, or one half), in pixels.
    pub text_w: f32,
    /// How far the lines can scroll sideways, and how far they are.
    pub max_hx: f32,
    pub hx: f32,
    pub wrap: bool,
}

impl Geometry {
    /// Height of a diff line: one row, or as many as it wraps onto.
    pub fn line_h(&self, text: &str) -> f32 {
        // Nearly every line fits, whatever its tabs do.
        if !self.wrap || text.len() as f32 * 4. * self.char_w <= self.text_w {
            return ROW_H;
        }
        self.letters.count(&expand_tabs(text), self.text_w) as f32 * ROW_H
    }

    /// How far below a line's top the row is on which this byte of it stands.
    pub fn below(&self, text: &str, byte: usize) -> f32 {
        if !self.wrap {
            return 0.;
        }
        let rows = self.letters.rows(&expand_tabs(text), self.text_w);
        rows.partition_point(|r| r.bytes.end <= byte).min(rows.len() - 1) as f32 * ROW_H
    }

    /// Where a character column starts, from the left of the text area
    /// (before sideways scrolling).
    pub fn column_x(&self, col: usize) -> f32 {
        TEXT_PAD_L + col as f32 * self.char_w
    }
}

/// Which rows of a file are built: those inside `cull` (px from the top
/// of the rows); the rest add up into spacers of the same height.
struct Band {
    cull: Option<(f32, f32)>,
    /// Top of the next row.
    y: f32,
    /// Height of the skipped rows not yet put in as a spacer.
    gap: f32,
}

impl Band {
    /// Moves past a row `h` tall; true when it is outside the band.
    fn skip(&mut self, h: f32) -> bool {
        let top = self.y;
        self.y += h;
        let out = self.cull.is_some_and(|(from, to)| top + h < from || top > to);
        if out {
            self.gap += h;
        }
        out
    }

    /// Puts in the spacer for the rows skipped so far.
    fn flush(&mut self, column: gpui::Div) -> gpui::Div {
        if self.gap <= 0. {
            return column;
        }
        let gap = std::mem::take(&mut self.gap);
        column.child(div().flex_none().w_full().h(px(gap)))
    }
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
    geo: &'a Geometry,
    theme: &'a Theme,
}

impl LinePaint<'_> {
    fn text(
        &self,
        ix: usize,
        raw: &str,
        state: &mut bhippi_ui::syntax::LineState,
    ) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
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
    fn text_cell(&self, (text, marks): (String, Vec<(Range<usize>, HighlightStyle)>)) -> gpui::Div {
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
    fn unified_row(
        &self,
        diff: &FileDiff,
        ix: usize,
        state: &mut bhippi_ui::syntax::LineState,
    ) -> AnyElement {
        let line = &diff.lines[ix];
        let (bg, bar) = self.colours(line.kind);
        div()
            .flex()
            .flex_none()
            .w_full()
            .min_h(px(ROW_H))
            .when_some(bg, |d, bg| d.bg(bg))
            .child(self.bar(bar))
            .child(self.number(line.old))
            .child(self.number(line.new))
            .child(self.text_cell(self.text(ix, &line.text, state)))
            .into_any_element()
    }

    /// Both halves of a side-by-side row, drawn as one row so they stay
    /// level when lines wrap.
    fn split_row(
        &self,
        diff: &FileDiff,
        left: Option<usize>,
        right: Option<usize>,
        left_state: &mut bhippi_ui::syntax::LineState,
        right_state: &mut bhippi_ui::syntax::LineState,
    ) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .w_full()
            .min_h(px(ROW_H))
            .child(self.half(diff, left, Side::Old, left_state))
            .child(div().flex_none().w(px(1.)).bg(self.theme.border))
            .child(self.half(diff, right, Side::New, right_state))
            .into_any_element()
    }

    /// One half of a side-by-side row; an empty half is a shaded gap.
    fn half(
        &self,
        diff: &FileDiff,
        ix: Option<usize>,
        side: Side,
        state: &mut bhippi_ui::syntax::LineState,
    ) -> gpui::Div {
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
            .child(self.text_cell(self.text(ix, &line.text, state)))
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

fn note_row(text: &str, theme: &Theme) -> AnyElement {
    div()
        .px_4()
        .py_2()
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(text.to_string())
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
