//! Side pane → Files: the focused chat's folder as a tree with a filter, and
//! the files the user opens, as tabs, with line numbers. Changed files and
//! the folders holding them are marked in amber.

use bhippi_ui::kit::Ellipsis as _;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bhippi_git::Change;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    BUTTON_H, RADIUS_SM, TAB_H, TEXT_META, TEXT_UI, TOOLBAR_H, Theme, mono_family,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{AnyElement, AppContext as _, Context, Focusable, Window, div, prelude::*, px};

use super::Workspace;
use super::diff_pane::empty_state;
use super::file_tree::{Tree, ancestors};

/// Files read for the viewer are cut off past this size.
const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
/// Lines drawn in the viewer.
const MAX_VIEW_LINES: usize = 5000;
/// Files listed when walking a folder that is not a git repository.
const MAX_WALK: usize = 20_000;
/// Width of the tree column.
const TREE_WIDTH: f32 = 230.;

#[derive(Default)]
pub struct BrowserState {
    /// The folder the tree shows.
    pub dir: Option<PathBuf>,
    pub tree: Option<Result<Tree, String>>,
    pub open_dirs: HashSet<String>,
    pub filter: Option<gpui::Entity<TextInput>>,
    /// Open files, left to right, and which one is shown.
    pub tabs: Vec<OpenFile>,
    pub active: usize,
    generation: u64,
}

pub struct OpenFile {
    pub path: String,
    /// The file's lines once read, or why it could not be shown.
    pub lines: Option<Result<Vec<String>, String>>,
}

impl Workspace {
    /// Re-lists the focused chat's folder for the tree, off the UI thread.
    pub(super) fn refresh_browser(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.focused_dir() else {
            self.browser.dir = None;
            self.browser.tree = None;
            return;
        };
        if self.browser.dir.as_ref() != Some(&dir) {
            let filter = self.browser.filter.take();
            self.browser = BrowserState { dir: Some(dir.clone()), filter, ..Default::default() };
        }
        self.browser.generation += 1;
        let generation = self.browser.generation;
        let task = cx.background_spawn({
            let dir = dir.clone();
            async move {
                let paths = if bhippi_git::is_repo(&dir) {
                    bhippi_git::list_files(&dir).map_err(|e| e.to_string())
                } else {
                    walk(&dir)
                };
                paths.map(|paths| Tree::new(paths.iter().map(String::as_str)))
            }
        });
        cx.spawn(async move |this, cx| {
            let tree = task.await;
            this.update(cx, |this, cx| {
                if this.browser.dir.as_ref() == Some(&dir) && this.browser.generation == generation
                {
                    this.browser.tree = Some(tree);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The tree's filter box, made the first time the Files pane is drawn.
    pub(super) fn ensure_file_filter(&mut self, cx: &mut Context<Self>) {
        if self.browser.filter.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Filter files", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&input, |_, _, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Changed {
                cx.notify();
            }
        })
        .detach();
        self.browser.filter = Some(input);
    }

    /// Opens `path` (relative to the chat's folder) in a viewer tab, or shows
    /// its tab when it is already open.
    pub fn open_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.browser.tabs.iter().position(|t| t.path == path) {
            self.browser.active = ix;
            cx.notify();
            return;
        }
        let Some(dir) = self.browser.dir.clone().or_else(|| self.focused_dir()) else { return };
        self.browser.dir = Some(dir.clone());
        for folder in ancestors(path) {
            self.browser.open_dirs.insert(folder);
        }
        self.browser.tabs.push(OpenFile { path: path.to_string(), lines: None });
        self.browser.active = self.browser.tabs.len() - 1;
        let full = dir.join(native(path));
        let task = cx.background_spawn(async move { read_lines(&full) });
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let lines = task.await;
            this.update(cx, |this, cx| {
                if let Some(tab) = this.browser.tabs.iter_mut().find(|t| t.path == path) {
                    tab.lines = Some(lines);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn close_file(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.browser.tabs.len() {
            return;
        }
        self.browser.tabs.remove(ix);
        if self.browser.active > ix || self.browser.active >= self.browser.tabs.len() {
            self.browser.active = self.browser.active.saturating_sub(1);
        }
        cx.notify();
    }

    /// The Files pane's header buttons: collapse all folders, refresh.
    pub(super) fn files_header_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                bhippi_ui::kit::icon_button_sm("files-collapse", Icon::FoldVertical, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Collapse folders"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.browser.open_dirs.clear();
                        cx.notify();
                    })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("files-refresh", Icon::Refresh, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_changes(cx);
                        this.refresh_browser(cx);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_files(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.render_viewer(theme, cx))
            .child(self.render_tree(theme, window, cx))
            .into_any_element()
    }

    /// The Editor with no file open (or a folder with no files), with a
    /// way to the folder in Explorer.
    fn render_files_empty(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let listed_empty = matches!(&self.browser.tree, Some(Ok(tree)) if tree.is_empty());
        let dir = self.browser.dir.clone();
        crate::empty_states::render(
            crate::empty_states::files_empty(listed_empty),
            theme,
            cx.listener(move |_, _, _, _| {
                if let Some(dir) = &dir {
                    crate::diagnostics::reveal(dir);
                }
            }),
        )
    }

    /// Open files as tabs over the shown file, or the empty state.
    fn render_viewer(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.browser.tabs.get(self.browser.active) else {
            return div()
                .flex()
                .flex_1()
                .min_w_0()
                .child(self.render_files_empty(theme, cx))
                .into_any_element();
        };

        let mut strip = div()
            .id("file-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_H))
            .px_1p5()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.border);
        for (ix, tab) in self.browser.tabs.iter().enumerate() {
            let active = ix == self.browser.active;
            let hover = theme.bg_hover;
            let name = tab.path.rsplit('/').next().unwrap_or(&tab.path).to_string();
            strip = strip.child(
                div()
                    .id(("file-tab", ix))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .h(px(TAB_H))
                    .pl_2p5()
                    .pr_1()
                    .rounded(px(RADIUS_SM))
                    .text_size(px(TEXT_UI))
                    .cursor_pointer()
                    .when(active, |s| s.bg(theme.bg_active))
                    .when(!active, |s| s.text_color(theme.text_muted).hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.browser.active = ix;
                        cx.notify();
                    }))
                    .child(name)
                    .child(
                        div()
                            .id(("file-tab-close", ix))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(theme.bg_hover))
                            .child(icon(Icon::Close).size(px(12.)).text_color(theme.text_faint))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_file(ix, cx);
                            })),
                    ),
            );
        }

        let body = match &open.lines {
            None => empty_state(Icon::Loader, "Opening…", "", theme),
            Some(Err(message)) => empty_state(Icon::File, "Cannot show this file", message, theme),
            Some(Ok(lines)) => {
                let digits = lines.len().max(1).to_string().len();
                let number_w = 14. + 7.5 * digits as f32;
                // As wide as the longest line: long lines scroll sideways (Shift+wheel).
                let mut column = div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .min_w_full()
                    .py_1()
                    .font_family(mono_family(cx))
                    .text_size(px(12.))
                    .line_height(px(19.));
                let language = bhippi_ui::syntax::Language::from_path(&open.path);
                let mut syntax_state = bhippi_ui::syntax::LineState::default();
                for (n, line) in lines.iter().take(MAX_VIEW_LINES).enumerate() {
                    let text =
                        if line.is_empty() { " ".to_string() } else { line.replace('\t', "    ") };
                    let marks =
                        bhippi_ui::syntax::highlights(&text, language, &mut syntax_state, theme);
                    column = column.child(
                        div()
                            .flex()
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(number_w))
                                    .pr_3()
                                    .text_right()
                                    .text_color(theme.text_faint)
                                    .child((n + 1).to_string()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .pr_4()
                                    .whitespace_nowrap()
                                    .text_color(theme.text)
                                    .child(gpui::StyledText::new(text).with_highlights(marks)),
                            ),
                    );
                }
                if lines.len() > MAX_VIEW_LINES {
                    column =
                        column.child(div().px_4().py_2().text_color(theme.text_muted).child(
                            format!("{} more lines not shown", lines.len() - MAX_VIEW_LINES),
                        ));
                }
                div()
                    .id(gpui::SharedString::from(format!("file-view-{}", open.path)))
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .child(column)
                    .into_any_element()
            }
        };

        div().flex().flex_col().flex_1().min_w_0().child(strip).child(body).into_any_element()
    }

    /// The filter box over the folder tree.
    fn render_tree(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let filter_text =
            self.browser.filter.as_ref().map(|f| f.read(cx).text().to_string()).unwrap_or_default();
        let focused =
            self.browser.filter.as_ref().is_some_and(|f| f.focus_handle(cx).is_focused(window));
        // A toolbar as tall as the file tabs beside it, so their lines meet.
        let filter_box = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TOOLBAR_H))
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .h(px(BUTTON_H))
                    .px_2()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(if focused { theme.focus_ring } else { theme.border })
                    .child(icon(Icon::Search).size(px(14.)).text_color(theme.text_faint))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(TEXT_UI))
                            .children(self.browser.filter.clone()),
                    ),
            );

        let body = match &self.browser.tree {
            None if self.browser.dir.is_none() => {
                tree_note("Open a chat to browse its folder.", theme)
            }
            None => tree_note("Listing files…", theme),
            Some(Err(message)) => tree_note(message, theme),
            Some(Ok(tree)) => {
                let rows = tree.rows(&self.browser.open_dirs, &filter_text);
                if rows.is_empty() {
                    tree_note(
                        if filter_text.trim().is_empty() { "No files." } else { "No matches." },
                        theme,
                    )
                } else {
                    let changed: Vec<(&str, Change)> =
                        self.changes.files().iter().map(|f| (f.path.as_str(), f.change)).collect();
                    let active =
                        self.browser.tabs.get(self.browser.active).map(|t| t.path.as_str());
                    let mut list = div().flex().flex_col().pb_2();
                    for (ix, row) in rows.into_iter().enumerate() {
                        let change = if row.is_dir {
                            let prefix = format!("{}/", row.path);
                            changed.iter().any(|(p, _)| p.starts_with(&prefix)).then_some(None)
                        } else {
                            changed.iter().find(|(p, _)| *p == row.path).map(|(_, c)| Some(*c))
                        };
                        list = list.child(self.render_tree_row(ix, row, change, active, theme, cx));
                    }
                    div()
                        .id("file-tree")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(list)
                        .into_any_element()
                }
            }
        };

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(TREE_WIDTH))
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .child(filter_box)
            .child(body)
            .into_any_element()
    }

    /// One tree row. `change` is `Some(None)` for a folder holding changes,
    /// `Some(Some(c))` for a changed file.
    fn render_tree_row(
        &self,
        ix: usize,
        row: super::file_tree::TreeRow,
        change: Option<Option<Change>>,
        active: Option<&str>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = active == Some(row.path.as_str());
        let hover = theme.bg_hover;
        let colour = match change {
            Some(Some(Change::Added | Change::Untracked)) => theme.diff_add,
            Some(Some(Change::Deleted)) => theme.diff_del,
            Some(_) => theme.warn,
            None => theme.text,
        };
        let path = row.path.clone();
        let is_dir = row.is_dir;
        div()
            .id(("tree-row", ix))
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h(px(26.))
            .mx_1()
            .pl(px(6. + 14. * row.depth as f32))
            .pr_2()
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_UI))
            .cursor_pointer()
            .when(selected, |s| s.bg(theme.bg_active))
            .when(!selected, |s| s.hover(move |s| s.bg(hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if is_dir {
                    if !this.browser.open_dirs.remove(&path) {
                        this.browser.open_dirs.insert(path.clone());
                    }
                    cx.notify();
                } else {
                    this.open_file(&path, cx);
                }
            }))
            .child(if row.is_dir {
                icon(if row.open { Icon::ChevronDown } else { Icon::ChevronRight })
                    .size(px(12.))
                    .text_color(theme.text_faint)
                    .into_any_element()
            } else {
                div().flex_none().w(px(12.)).into_any_element()
            })
            .child(
                icon(if row.is_dir { Icon::Folder } else { Icon::File })
                    .size(px(14.))
                    .text_color(if change.is_some() { colour } else { theme.text_muted }),
            )
            .child(div().flex_1().min_w_0().ellipsis().text_color(colour).child(row.name))
            .map(|r| match change {
                Some(Some(c)) => r.child(
                    div()
                        .flex_none()
                        .font_family(mono_family(cx))
                        .text_size(px(TEXT_META))
                        .text_color(colour)
                        .child(c.letter().to_string()),
                ),
                Some(None) => r.child(div().flex_none().size(px(6.)).rounded_full().bg(theme.warn)),
                None => r,
            })
    }
}

fn tree_note(text: &str, theme: &Theme) -> AnyElement {
    div()
        .px_3()
        .py_2()
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(text.to_string())
        .into_any_element()
}

fn native(path: &str) -> PathBuf {
    if cfg!(windows) { PathBuf::from(path.replace('/', "\\")) } else { PathBuf::from(path) }
}

/// A file's lines for the viewer; binary and very large files are refused.
fn read_lines(path: &Path) -> Result<Vec<String>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(format!(
            "It is {} MB; files over 2 MB are not shown.",
            bytes.len() / (1024 * 1024)
        ));
    }
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return Err("It is a binary file.".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.lines().map(|l| l.trim_end_matches('\r').to_string()).collect())
}

/// Every file under `dir`, for folders that are not git repositories.
/// Skips hidden folders and common build output.
fn walk(dir: &Path) -> Result<Vec<String>, String> {
    const SKIP: [&str; 4] = ["node_modules", "target", "dist", "build"];
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = stack.pop() {
        let entries = std::fs::read_dir(&folder).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    stack.push((entry.path(), rel));
                }
            } else {
                out.push(rel);
                if out.len() >= MAX_WALK {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}
