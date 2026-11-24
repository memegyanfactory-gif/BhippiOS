//! Side pane → Files: what the focused chat changed in its folder, each file's
//! diff, and reverting a file (after a confirmation, since it cannot be undone).

use std::path::PathBuf;

use bhippi_git::{Change, FileChange, changed_files, file_diff, revert_file};
use bhippi_ui::theme::{Theme, mono_family};
use gpui::{AnyElement, AppContext as _, Context, FontWeight, SharedString, div, prelude::*, px};

use super::Workspace;

/// The Files tab's state for the focused chat.
#[derive(Default)]
pub struct FilesState {
    /// The folder the list belongs to.
    pub dir: Option<PathBuf>,
    pub list: Option<Result<Vec<FileChange>, String>>,
    /// The file whose diff is shown, and the diff.
    pub open: Option<(FileChange, Result<String, String>)>,
    /// A revert waiting for the user to confirm it.
    pub confirm_revert: Option<FileChange>,
    pub loading: bool,
}

impl Workspace {
    /// The focused chat's working folder: its worktree, or the project folder.
    pub(super) fn focused_dir(&self) -> Option<PathBuf> {
        let chat_id = self.focused_chat_id()?;
        if let Some(dir) = self.cwds.get(&chat_id) {
            return Some(dir.clone());
        }
        let (_, project) = self.chat_and_project(&chat_id)?;
        Some(PathBuf::from(&project.path))
    }

    /// Re-reads the changed files of the focused chat's folder, off the UI thread.
    pub(super) fn refresh_files(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.focused_dir() else {
            self.files = FilesState::default();
            return;
        };
        if self.files.dir.as_ref() != Some(&dir) {
            self.files = FilesState { dir: Some(dir.clone()), ..FilesState::default() };
        }
        if !bhippi_git::is_repo(&dir) {
            self.files.list = Some(Err(
                "This folder is not a git repository, so changes cannot be listed.".into(),
            ));
            return;
        }
        self.files.loading = true;
        let task = cx.background_spawn({
            let dir = dir.clone();
            async move { changed_files(&dir).map_err(|e| e.to_string()) }
        });
        cx.spawn(async move |this, cx| {
            let list = task.await;
            this.update(cx, |this, cx| {
                // Ignore an answer for a folder the pane has moved away from.
                if this.files.dir.as_ref() == Some(&dir) {
                    this.files.loading = false;
                    // Drop an open diff whose file is no longer changed.
                    if let (Some((open, _)), Ok(files)) = (&this.files.open, &list)
                        && !files.iter().any(|f| f.path == open.path)
                    {
                        this.files.open = None;
                    }
                    this.files.list = Some(list);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_diff(&mut self, file: FileChange, cx: &mut Context<Self>) {
        let Some(dir) = self.files.dir.clone() else { return };
        if self.files.open.as_ref().is_some_and(|(open, _)| open.path == file.path) {
            self.files.open = None;
            cx.notify();
            return;
        }
        let task = cx.background_spawn({
            let (dir, file) = (dir.clone(), file.clone());
            async move { file_diff(&dir, &file).map_err(|e| e.to_string()) }
        });
        cx.spawn(async move |this, cx| {
            let diff = task.await;
            this.update(cx, |this, cx| {
                if this.files.dir.as_ref() == Some(&dir) {
                    this.files.open = Some((file, diff));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn revert(&mut self, file: FileChange, cx: &mut Context<Self>) {
        self.files.confirm_revert = None;
        let Some(dir) = self.files.dir.clone() else { return };
        let task =
            cx.background_spawn(async move { revert_file(&dir, &file).map_err(|e| e.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if let Err(message) = result {
                    this.error = Some(format!("Could not revert: {message}").into());
                }
                this.refresh_files(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_files(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let muted = |text: String| {
            div()
                .p_4()
                .text_size(px(13.))
                .text_color(theme.text_muted)
                .child(text)
                .into_any_element()
        };
        let files = match &self.files.list {
            None if self.files.dir.is_none() => {
                return muted("Open a chat to see what it changes.".into());
            }
            None => return muted("Looking for changes…".into()),
            Some(Err(message)) => return muted(message.clone()),
            Some(Ok(files)) if files.is_empty() => {
                return muted("No changes in this chat's folder.".into());
            }
            Some(Ok(files)) => files.clone(),
        };

        let mono = mono_family(cx);
        let mut list = div().flex().flex_col().p_2().gap_0p5();
        for (ix, file) in files.into_iter().enumerate() {
            let open = self.files.open.as_ref().is_some_and(|(f, _)| f.path == file.path);
            let colour = match file.change {
                Change::Added | Change::Untracked => theme.success,
                Change::Deleted => theme.danger,
                Change::Modified | Change::Renamed => theme.warn,
            };
            let (for_open, for_revert) = (file.clone(), file.clone());
            let hover = theme.bg_hover;
            list = list.child(
                div()
                    .id(("changed-file", ix))
                    .group(SharedString::from(format!("file-{ix}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(28.))
                    .px_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(open, |row| row.bg(theme.bg_active))
                    .when(!open, |row| row.hover(move |s| s.bg(hover)))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.open_diff(for_open.clone(), cx)),
                    )
                    .child(
                        div()
                            .w(px(14.))
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .text_color(colour)
                            .child(file.change.letter().to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .child(file.path.clone()),
                    )
                    .child(
                        div()
                            .id(("revert", ix))
                            .invisible()
                            .group_hover(SharedString::from(format!("file-{ix}")), |s| s.visible())
                            .px_1p5()
                            .rounded(px(4.))
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .hover(move |s| s.bg(hover))
                            .child("Revert")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.files.confirm_revert = Some(for_revert.clone());
                                cx.notify();
                            })),
                    ),
            );
        }

        let mut pane = div().flex().flex_col().flex_1().min_h_0().child(list);

        if let Some(file) = self.files.confirm_revert.clone() {
            let what = if file.change == Change::Untracked || file.change == Change::Added {
                "This deletes the new file."
            } else {
                "This puts it back to the last commit."
            };
            pane = pane.child(
                div()
                    .mx_2()
                    .p_3()
                    .rounded(px(8.))
                    .bg(theme.warn_soft)
                    .text_size(px(13.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("Revert {}?", file.path)),
                    )
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .child(format!("{what} It cannot be undone.")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .mt_2()
                            .child(pill("revert-cancel", "Cancel", theme).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.files.confirm_revert = None;
                                    cx.notify();
                                },
                            )))
                            .child(
                                pill("revert-confirm", "Revert", theme)
                                    .text_color(theme.danger)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.revert(file.clone(), cx)
                                    })),
                            ),
                    ),
            );
        }

        if let Some((file, diff)) = &self.files.open {
            let body = match diff {
                Err(message) => {
                    div().p_3().text_color(theme.danger).child(message.clone()).into_any_element()
                }
                Ok(text) if text.trim().is_empty() => div()
                    .p_3()
                    .text_color(theme.text_muted)
                    .child("No differences.")
                    .into_any_element(),
                Ok(text) => {
                    let mut lines =
                        div().flex().flex_col().font_family(mono.clone()).text_size(px(12.));
                    // Skip git's header lines; keep hunks and their content.
                    for line in text.lines().skip_while(|l| !l.starts_with("@@")).take(2000) {
                        let (bg, fg) = match line.chars().next() {
                            Some('+') => (Some(theme.success.opacity_soft()), theme.text),
                            Some('-') => (Some(theme.danger.opacity_soft()), theme.text),
                            Some('@') => (None, theme.text_faint),
                            _ => (None, theme.text_muted),
                        };
                        lines = lines.child(
                            div()
                                .px_3()
                                .whitespace_nowrap()
                                .when_some(bg, |d, bg| d.bg(bg))
                                .text_color(fg)
                                .child(if line.is_empty() {
                                    " ".to_string()
                                } else {
                                    line.to_string()
                                }),
                        );
                    }
                    lines.into_any_element()
                }
            };
            pane = pane.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .mt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .text_size(px(12.))
                            .text_color(theme.text_muted)
                            .child(file.path.clone()),
                    )
                    .child(
                        div().id("diff-scroll").flex_1().min_h_0().overflow_scroll().child(body),
                    ),
            );
        }
        pane.into_any_element()
    }
}

fn pill(id: &'static str, label: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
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
}

/// A faint tint of a colour, for diff line backgrounds.
trait SoftTint {
    fn opacity_soft(self) -> gpui::Rgba;
}

impl SoftTint for gpui::Rgba {
    fn opacity_soft(self) -> gpui::Rgba {
        gpui::Rgba { a: 0.16, ..self }
    }
}

impl Workspace {
    /// A chat's working folder (worktree or project folder), when known.
    pub fn chat_folder(&self, chat_id: &str) -> Option<PathBuf> {
        if let Some(dir) = self.cwds.get(chat_id) {
            return Some(dir.clone());
        }
        let (chat, project) = self.chat_and_project(chat_id)?;
        match chat.workspace {
            bhippi_protocol::WorkspaceMode::Worktree => {
                bhippi_core::chat_cwd(&self.store, chat_id, project).ok()
            }
            bhippi_protocol::WorkspaceMode::Shared => Some(PathBuf::from(&project.path)),
        }
    }
}
