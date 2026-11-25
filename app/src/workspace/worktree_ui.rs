//! "Remove worktree…" in a chat's ⋯ menu, for idle or archived chats that
//! own a git worktree: a confirmation that says the branch is kept unless
//! "Also delete branch" is ticked, and refuses a worktree with uncommitted
//! changes unless the user ticks "Discard them".

use std::path::PathBuf;

use bhippi_core::{WorktreeError, remove_chat_worktree_and_branch};
use bhippi_protocol::{Chat, ChatStatus, Project, WorkspaceMode};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::Theme;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use super::Workspace;

/// The open "Remove worktree?" question.
pub struct RemoveWorktree {
    chat_id: String,
    name: String,
    project: Project,
    branch: Option<String>,
    path: Option<PathBuf>,
    /// The worktree holds uncommitted or untracked changes (`None` while checking).
    dirty: Option<bool>,
    delete_branch: bool,
    discard: bool,
    busy: bool,
    error: Option<String>,
}

/// Whether the ⋯ menu offers "Remove worktree…": the chat owns a worktree
/// and is archived or not doing anything.
pub fn can_remove_worktree(chat: &Chat) -> bool {
    removable(chat.workspace, chat.archived, chat.status)
}

fn removable(workspace: WorkspaceMode, archived: bool, status: ChatStatus) -> bool {
    workspace == WorkspaceMode::Worktree
        && (archived || matches!(status, ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error))
}

impl Workspace {
    /// Archived chats that still own a worktree, for the sidebar.
    pub(super) fn load_archived_worktrees(&mut self) {
        self.archived_worktrees =
            self.with_store(|store| store.archived_worktree_chats()).unwrap_or_default();
    }

    /// A chat, archived or not.
    fn any_chat(&self, chat_id: &str) -> Option<&Chat> {
        self.chats.iter().chain(self.archived_worktrees.iter()).find(|c| c.id == chat_id)
    }

    pub fn is_remove_worktree_open(&self) -> bool {
        self.remove_worktree.is_some()
    }

    pub fn close_remove_worktree(&mut self, cx: &mut Context<Self>) {
        if self.remove_worktree.as_ref().is_some_and(|r| !r.busy) {
            self.remove_worktree = None;
            cx.notify();
        }
    }

    /// Opens the question for `chat_id` and checks the worktree for
    /// uncommitted changes in the background.
    pub fn open_remove_worktree(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.chat_menu = None;
        let Some(chat) = self.any_chat(chat_id).cloned() else { return };
        if !can_remove_worktree(&chat) {
            return;
        }
        let Some(project) = self.projects.iter().find(|p| p.id == chat.project_id).cloned() else {
            return;
        };
        let workspace = self.with_store(|store| store.chat_workspace(chat_id));
        let (path, branch) = match workspace {
            Some(ws) => (ws.worktree_path, ws.branch),
            None => (None, chat.branch.clone()),
        };
        self.remove_worktree = Some(RemoveWorktree {
            chat_id: chat_id.to_string(),
            name: chat.display_name().to_string(),
            project,
            branch,
            path: path.clone(),
            dirty: None,
            delete_branch: false,
            discard: false,
            busy: false,
            error: None,
        });
        let id = chat_id.to_string();
        let task = cx.background_spawn(async move {
            match path {
                Some(path) if path.exists() => bhippi_git::has_uncommitted_changes(&path).ok(),
                _ => Some(false),
            }
        });
        cx.spawn(async move |this, cx| {
            let dirty = task.await;
            this.update(cx, |this, cx| {
                if let Some(open) =
                    this.remove_worktree.as_mut().filter(|r| r.chat_id == id && r.dirty.is_none())
                {
                    // When git cannot tell, assume there may be changes.
                    open.dirty = Some(dirty.unwrap_or(true));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn confirm_remove_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.remove_worktree.as_mut() else { return };
        let dirty = open.dirty.unwrap_or(true);
        if open.busy || (dirty && !open.discard) {
            return;
        }
        open.busy = true;
        open.error = None;
        let (store, chat_id, project) =
            (self.store.clone(), open.chat_id.clone(), open.project.clone());
        let (force, delete_branch) = (open.discard, open.delete_branch);
        let task = cx.background_spawn(async move {
            remove_chat_worktree_and_branch(&store, &chat_id, &project, force, delete_branch)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                let Some(open) = this.remove_worktree.as_mut() else { return };
                open.busy = false;
                match result {
                    Ok(()) => {
                        let chat_id = open.chat_id.clone();
                        this.remove_worktree = None;
                        this.cwds.remove(&chat_id);
                        this.reload(window, cx);
                    }
                    Err(WorktreeError::UncommittedChanges(_)) => {
                        open.dirty = Some(true);
                        open.error = Some("Changes appeared in the worktree meanwhile.".into());
                    }
                    Err(err) => open.error = Some(format!("Could not remove the worktree: {err}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The smoke run's view of the question (with changes found, to show the warning).
    pub fn demo_remove_worktree(&mut self, chat_id: &str, dirty: bool, cx: &mut Context<Self>) {
        self.open_remove_worktree(chat_id, cx);
        if let Some(open) = self.remove_worktree.as_mut() {
            open.dirty = Some(dirty);
        }
    }

    pub(super) fn render_remove_worktree(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.remove_worktree.as_ref()?;
        let hover = theme.bg_hover;
        let branch = open.branch.clone().unwrap_or_else(|| "its branch".into());
        let folder = open.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let dirty = open.dirty;
        let blocked = open.busy || dirty.is_none() || (dirty == Some(true) && !open.discard);
        let check = |id: &'static str, on: bool, label: SharedString| {
            div()
                .id(id)
                .flex()
                .items_start()
                .gap_2()
                .cursor_pointer()
                .text_size(px(13.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .mt(px(1.))
                        .size(px(16.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if on { theme.accent } else { theme.border })
                        .bg(if on { theme.accent } else { theme.bg })
                        .when(on, |b| {
                            b.child(
                                icon(Icon::Check).size(px(12.)).text_color(gpui::rgba(0xffffffff)),
                            )
                        }),
                )
                .child(div().flex_1().min_w_0().child(label))
        };
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1p5()
                .rounded(px(6.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .child(label)
        };
        let status: Option<AnyElement> = match dirty {
            None => Some(
                div()
                    .text_size(px(12.))
                    .text_color(theme.text_faint)
                    .child("Checking the worktree for uncommitted changes…")
                    .into_any_element(),
            ),
            Some(true) => Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(8.))
                    .bg(theme.danger_soft)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(icon(Icon::AlertCircle).size(px(14.)).text_color(theme.danger))
                            .child("This worktree has uncommitted changes."),
                    )
                    .child(
                        check(
                            "remove-wt-discard",
                            open.discard,
                            "Discard them (they cannot be recovered)".into(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(open) = this.remove_worktree.as_mut() {
                                open.discard = !open.discard;
                            }
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            ),
            Some(false) => None,
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000066))
                .child(
                    div()
                        .id("remove-worktree")
                        .w(px(460.))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_5()
                        .rounded(px(12.))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Remove {}'s worktree?", open.name)),
                        )
                        .child(div().text_size(px(13.)).text_color(theme.text_muted).child(
                            format!(
                                "The folder {folder} is deleted and the chat goes back to the \
                                 project folder. The branch {branch} is kept, with its commits, \
                                 unless you tick below."
                            ),
                        ))
                        .children(status)
                        .child(
                            check(
                                "remove-wt-branch",
                                open.delete_branch,
                                format!("Also delete branch {branch} (commits not merged elsewhere are lost)")
                                    .into(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(open) = this.remove_worktree.as_mut() {
                                    open.delete_branch = !open.delete_branch;
                                }
                                cx.notify();
                            })),
                        )
                        .children(open.error.clone().map(|e| {
                            div().text_size(px(12.)).text_color(theme.danger).child(e)
                        }))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button("remove-wt-cancel", "Cancel")
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border)
                                        .hover(move |s| s.bg(hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_remove_worktree(cx)
                                        })),
                                )
                                .child(
                                    button(
                                        "remove-wt-confirm",
                                        if open.busy { "Removing…" } else { "Remove worktree" },
                                    )
                                    .bg(theme.danger)
                                    .text_color(gpui::rgba(0xffffffff))
                                    .when(blocked, |b| b.opacity(0.45).cursor_default())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_remove_worktree(window, cx)
                                    })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Under a project's chats: its archived chats that still own a
    /// worktree, folded by default, each with ⋯ → Remove worktree….
    pub(super) fn render_archived_worktrees(
        &self,
        project_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let chats: Vec<&Chat> =
            self.archived_worktrees.iter().filter(|c| c.project_id == project_id).collect();
        if chats.is_empty() {
            return None;
        }
        let open = self.archived_open.contains(project_id);
        let toggle_id = project_id.to_string();
        let hover = theme.bg_hover;
        let mut section = div().flex().flex_col().child(
            div()
                .id(SharedString::from(format!("archived-wt-{project_id}")))
                .flex()
                .items_center()
                .gap_2()
                .h(px(30.))
                .px(px(10.))
                .rounded(px(8.))
                .text_size(px(12.5))
                .text_color(theme.text_faint)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.archived_open.remove(&toggle_id) {
                        this.archived_open.insert(toggle_id.clone());
                    }
                    cx.notify();
                }))
                .child(icon(Icon::Archive).size(px(13.)))
                .child(div().flex_1().child(format!("Archived with worktrees ({})", chats.len())))
                .child(
                    icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).size(px(12.)),
                ),
        );
        if open {
            for chat in chats {
                section = section.child(self.render_archived_row(chat, theme, cx));
            }
        }
        Some(section.into_any_element())
    }

    fn render_archived_row(
        &self,
        chat: &Chat,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = chat.id.clone();
        let group = SharedString::from(format!("archived-row-{}", chat.id));
        let menu_open = self.chat_menu.as_deref() == Some(chat.id.as_str());
        let menu_id = chat.id.clone();
        div()
            .id(SharedString::from(format!("archived-chat-{}", chat.id)))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_2()
            .h(px(30.))
            .pl(px(28.))
            .pr_1()
            .rounded(px(8.))
            .text_size(px(13.))
            .text_color(theme.text_muted)
            .child(div().flex_1().min_w_0().truncate().child(chat.display_name().to_string()))
            .children(chat.branch.clone().map(|b| {
                div()
                    .flex_none()
                    .max_w(px(110.))
                    .truncate()
                    .text_size(px(11.))
                    .text_color(theme.text_faint)
                    .child(b)
            }))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        super::sidebar::icon_button(
                            format!("archived-more-{id}"),
                            Icon::Ellipsis,
                            theme,
                        )
                        .size(px(24.))
                        .when(!menu_open, |b| b.invisible().group_hover(group, |s| s.visible()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.chat_menu = if this.chat_menu.as_deref() == Some(menu_id.as_str())
                            {
                                None
                            } else {
                                Some(menu_id.clone())
                            };
                            cx.notify();
                        })),
                    )
                    .when(menu_open, |more| more.child(self.render_chat_menu(chat, theme, cx))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_quiet_worktree_chats_offer_removal() {
        let worktree = WorkspaceMode::Worktree;
        assert!(removable(worktree, false, ChatStatus::Idle));
        assert!(removable(worktree, false, ChatStatus::Done));
        assert!(removable(worktree, false, ChatStatus::Error));
        for busy in [ChatStatus::Running, ChatStatus::Queued, ChatStatus::Waiting] {
            assert!(!removable(worktree, false, busy), "{busy:?}");
        }
        assert!(removable(worktree, true, ChatStatus::Running), "archived chats are not running");
        assert!(!removable(WorkspaceMode::Shared, false, ChatStatus::Idle));
        assert!(!removable(WorkspaceMode::Shared, true, ChatStatus::Idle));
    }
}
