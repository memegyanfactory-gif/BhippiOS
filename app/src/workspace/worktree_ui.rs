//! "Remove worktree…" in a chat's ⋯ menu, for idle or archived chats that
//! own a git worktree: a confirmation that says the branch is kept unless
//! "Also delete branch" is ticked, and refuses a worktree with uncommitted
//! changes unless the user ticks "Discard them". A folder that is no longer
//! a valid worktree (its `.git` file gone, or git no longer listing it)
//! counts as uncommitted, since git cannot tell; a folder already gone is
//! just forgotten; a branch checked out elsewhere is kept and the dialog says
//! so; the user's own worktree (and one another chat works in) only loses
//! the chat, never its folder.

use bhippi_ui::kit::Ellipsis as _;
use std::path::PathBuf;

use bhippi_core::{
    WorktreeCheck, WorktreeError, WorktreeState, check_chat_worktree,
    remove_chat_worktree_and_branch,
};
use bhippi_protocol::{Chat, ChatStatus, Project, WorkspaceMode};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{RADIUS, TEXT_META, TEXT_UI, Theme};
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
    /// What the check found (state, locked, branch elsewhere, shared, yours).
    check: Option<WorktreeCheck>,
    /// Removed, with things to tell the user: the dialog stays to say them.
    done: Option<Vec<String>>,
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
    /// Archived chats, for the lists under their projects.
    pub(super) fn load_archived(&mut self) {
        self.archived = self.with_store(|store| store.archived_chats()).unwrap_or_default();
    }

    /// A chat, archived or not.
    fn any_chat(&self, chat_id: &str) -> Option<&Chat> {
        self.chats.iter().chain(self.archived.iter()).find(|c| c.id == chat_id)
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
            project: project.clone(),
            branch,
            path,
            dirty: None,
            check: None,
            done: None,
            delete_branch: false,
            discard: false,
            busy: false,
            error: None,
        });
        let id = chat_id.to_string();
        let store = self.store.clone();
        let task =
            cx.background_spawn(async move { check_chat_worktree(&store, &id, &project).ok() });
        let id = chat_id.to_string();
        cx.spawn(async move |this, cx| {
            let check = task.await;
            this.update(cx, |this, cx| {
                if let Some(open) =
                    this.remove_worktree.as_mut().filter(|r| r.chat_id == id && r.dirty.is_none())
                {
                    // When git cannot tell, assume there may be changes.
                    open.dirty = Some(check.as_ref().is_none_or(|c| c.dirty));
                    open.check = check;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Only the chat leaves the folder (the user's own worktree, or one
    /// another chat works in): nothing to discard.
    fn folder_stays(open: &RemoveWorktree) -> bool {
        open.check.as_ref().is_some_and(|c| c.external || !c.shared_with.is_empty())
    }

    fn confirm_remove_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.remove_worktree.as_mut() else { return };
        if open.done.is_some() {
            self.remove_worktree = None;
            cx.notify();
            return;
        }
        let dirty = open.dirty.unwrap_or(true) && !Self::folder_stays(open);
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
                    Ok(outcome) => {
                        let chat_id = open.chat_id.clone();
                        if outcome.notes.is_empty() {
                            this.remove_worktree = None;
                        } else {
                            open.done = Some(outcome.notes);
                        }
                        this.cwds.remove(&chat_id);
                        this.reload(window, cx);
                    }
                    Err(WorktreeError::BrokenWorktree { .. }) => {
                        open.dirty = Some(true);
                        open.error = Some(
                            "This folder is no longer a valid worktree; tick \"Discard\" to \
                             delete it."
                                .into(),
                        );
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

    /// The smoke run's view of a folder that is no longer a valid worktree
    /// (its `.git` file gone), with "Discard" ticked and the branch checked
    /// out elsewhere.
    pub fn demo_remove_broken_worktree(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.open_remove_worktree(chat_id, cx);
        if let Some(open) = self.remove_worktree.as_mut() {
            let path = open.path.clone().unwrap_or_else(|| PathBuf::from(r"C:\wt\earth"));
            open.dirty = Some(true);
            open.discard = true;
            open.delete_branch = true;
            open.check = Some(WorktreeCheck {
                path,
                branch: open.branch.clone(),
                state: WorktreeState::Broken { reason: "its .git file is missing".into() },
                dirty: true,
                external: false,
                branch_elsewhere: Some(PathBuf::from(r"D:\Projects\X-feature")),
                shared_with: Vec::new(),
            });
        }
    }

    pub(super) fn render_remove_worktree(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let open = self.remove_worktree.as_ref()?;
        let branch = open.branch.clone().unwrap_or_else(|| "its branch".into());
        let folder = open.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let stays = Self::folder_stays(open);
        let dirty = open.dirty.map(|d| d && !stays);
        let blocked = open.busy || dirty.is_none() || (dirty == Some(true) && !open.discard);
        let state = open.check.as_ref().map(|c| &c.state);
        let broken = match state {
            Some(WorktreeState::Broken { reason }) => Some(reason.clone()),
            _ => None,
        };
        let check = |id: &'static str, on: bool, label: SharedString| {
            div()
                .id(id)
                .flex()
                .items_start()
                .gap_2()
                .cursor_pointer()
                .text_size(px(TEXT_UI))
                .child(dialog::checkbox(on, theme).mt(px(1.)))
                .child(div().flex_1().min_w_0().child(label))
        };
        let line = |glyph: Icon, text: String| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(glyph).size(px(13.)).mt(px(2.)).flex_none())
                .child(div().flex_1().min_w_0().child(text))
                .into_any_element()
        };

        // Removed, with something to say (a branch kept, a folder left).
        if let Some(notes) = &open.done {
            return Some(
                dialog::backdrop()
                    .child(
                        dialog::card("remove-worktree", 460., theme)
                            .child(dialog::icon_title(
                                Icon::CircleCheck,
                                format!("{} left its worktree", open.name),
                                theme,
                            ))
                            .children(notes.iter().map(|n| line(Icon::Info, n.clone())))
                            .child(
                                dialog::buttons().child(
                                    dialog::button(
                                        "remove-wt-done",
                                        "Close",
                                        ButtonKind::Primary,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.confirm_remove_worktree(window, cx)
                                        },
                                    )),
                                ),
                            ),
                    )
                    .into_any_element(),
            );
        }

        let body = match open.check.as_ref() {
            Some(c) if c.external => format!(
                "{folder} is your own worktree: the chat stops using it and goes back to the \
                 project folder. Bhippi never deletes it, nor branch {branch}."
            ),
            Some(c) if !c.shared_with.is_empty() => format!(
                "{} also works in {folder}, so the folder stays; only {} goes back to the \
                 project folder.",
                c.shared_with.join(", "),
                open.name
            ),
            Some(c) if c.state == WorktreeState::FolderMissing => format!(
                "The folder {folder} is already gone (deleted or moved outside Bhippi). Bhippi \
                 forgets the worktree and the chat goes back to the project folder. The branch \
                 {branch} is kept unless you tick below."
            ),
            _ => format!(
                "The folder {folder} is deleted and the chat goes back to the project folder. \
                 The branch {branch} is kept, with its commits, unless you tick below."
            ),
        };
        let warning_title = match &broken {
            Some(reason) => format!(
                "This folder is no longer a valid git worktree ({reason}). Git can't tell what \
                 in it is uncommitted, so all of it counts as uncommitted."
            ),
            None => "This worktree has uncommitted changes.".to_string(),
        };
        let discard_label: SharedString = if broken.is_some() {
            "Discard everything in the folder (it cannot be recovered)".into()
        } else {
            "Discard them (they cannot be recovered)".into()
        };
        let status: Option<AnyElement> = match dirty {
            None => Some(
                div()
                    .text_size(px(TEXT_META))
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
                    .rounded(px(RADIUS))
                    .bg(theme.danger_soft)
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                icon(Icon::AlertCircle)
                                    .size(px(14.))
                                    .mt(px(2.))
                                    .flex_none()
                                    .text_color(theme.danger),
                            )
                            .child(div().flex_1().min_w_0().child(warning_title)),
                    )
                    .child(check("remove-wt-discard", open.discard, discard_label).on_click(
                        cx.listener(|this, _, _, cx| {
                            if let Some(open) = this.remove_worktree.as_mut() {
                                open.discard = !open.discard;
                            }
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            ),
            Some(false) => None,
        };
        let mut notes: Vec<AnyElement> = Vec::new();
        if let Some(WorktreeState::Healthy { locked: Some(reason) }) = state {
            let why = if reason.is_empty() { String::new() } else { format!(" ({reason})") };
            notes.push(line(
                Icon::Info,
                format!("Git has this worktree locked{why}; removing it unlocks it."),
            ));
        }
        let elsewhere = open.check.as_ref().and_then(|c| c.branch_elsewhere.clone());
        let offer_branch = !stays;
        Some(
            dialog::backdrop()
                .child(
                    dialog::card("remove-worktree", 460., theme)
                        .child(dialog::icon_title(
                            Icon::Trash,
                            if stays {
                                format!("Leave {}'s worktree?", open.name)
                            } else {
                                format!("Remove {}'s worktree?", open.name)
                            },
                            theme,
                        ))
                        .child(dialog::body(body, theme))
                        .children(status)
                        .children(notes)
                        .when(offer_branch, |card| {
                            card.child(
                                check(
                                    "remove-wt-branch",
                                    open.delete_branch,
                                    format!(
                                        "Also delete branch {branch} (commits not merged \
                                         elsewhere are lost)"
                                    )
                                    .into(),
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(open) = this.remove_worktree.as_mut() {
                                            open.delete_branch = !open.delete_branch;
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .children(
                                elsewhere.filter(|_| open.delete_branch).map(|path| {
                                    line(
                                        Icon::Branch,
                                        format!(
                                            "Branch {branch} is checked out in {}, so it will be \
                                         kept.",
                                            path.display()
                                        ),
                                    )
                                }),
                            )
                        })
                        .children(open.error.clone().map(|e| {
                            div().text_size(px(TEXT_META)).text_color(theme.danger).child(e)
                        }))
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "remove-wt-cancel",
                                        "Cancel",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.close_remove_worktree(cx)
                                        }),
                                    ),
                                )
                                .child(
                                    dialog::button(
                                        "remove-wt-confirm",
                                        match (open.busy, stays) {
                                            (true, _) => "Removing…",
                                            (false, true) => "Leave worktree",
                                            (false, false) => "Remove worktree",
                                        },
                                        ButtonKind::Danger,
                                        theme,
                                    )
                                    .when(blocked, |b| b.opacity(0.45).cursor_default())
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.confirm_remove_worktree(window, cx)
                                        },
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A project's archived chats whose name has `query` in it (all without one).
    pub(super) fn archived_matches(&self, project_id: &str, query: Option<&str>) -> Vec<&Chat> {
        self.archived
            .iter()
            .filter(|c| c.project_id == project_id)
            .filter(|c| query.is_none_or(|q| c.display_name().to_lowercase().contains(q)))
            .collect()
    }

    /// Under a project's chats: its archived ones, folded until opened or
    /// searched for. A click brings a chat back and shows it.
    pub(super) fn render_archived(
        &self,
        project_id: &str,
        query: Option<&str>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        /// Rows drawn at once; Settings › Archived chats has the rest.
        const SHOWN: usize = 50;
        let chats = self.archived_matches(project_id, query);
        if chats.is_empty() {
            return None;
        }
        let open = query.is_some() || self.archived_open.contains(project_id);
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
                .rounded(px(RADIUS))
                .text_size(px(TEXT_META))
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
                .tooltip(bhippi_ui::kit::tooltip(
                    "Chats you put away, with everything said in them",
                ))
                .child(div().flex_1().child("Archived"))
                .child(bhippi_ui::kit::count_pill(chats.len(), None, theme))
                .child(
                    icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).size(px(12.)),
                ),
        );
        if open {
            let older = chats.len().saturating_sub(SHOWN);
            for chat in chats.into_iter().take(SHOWN) {
                section = section.child(self.render_archived_row(chat, theme, cx));
            }
            if older > 0 {
                section = section.child(
                    div()
                        .pl(px(28.))
                        .py(px(4.))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("{older} older in Settings › Archived chats")),
                );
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
        let (open_id, restore_id) = (chat.id.clone(), chat.id.clone());
        let has_worktree = can_remove_worktree(chat);
        let hover = theme.bg_hover;
        let restore = bhippi_ui::kit::icon_button_sm(
            format!("archived-restore-{}", chat.id),
            Icon::Undo,
            theme,
        )
        .size(px(24.))
        .invisible()
        .group_hover(group.clone(), |s| s.visible())
        .tooltip(bhippi_ui::kit::tooltip("Restore: put it back in the list"))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.restore_chat(&restore_id, false, window, cx);
        }));
        div()
            .id(SharedString::from(format!("archived-chat-{}", chat.id)))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(bhippi_ui::kit::tooltip("Restore and open"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.restore_chat(&open_id, true, window, cx);
            }))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_2()
            .h(px(30.))
            .pl(px(28.))
            .pr_1()
            .rounded(px(RADIUS))
            .text_size(px(TEXT_UI))
            .text_color(theme.text_muted)
            .child(div().flex_1().min_w_0().ellipsis().child(chat.display_name().to_string()))
            .children(chat.branch.clone().map(|b| {
                div()
                    .flex_none()
                    .max_w(px(110.))
                    .truncate()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(b)
            }))
            .child(restore)
            // Its worktree can be removed while it stays archived.
            .when(has_worktree, |row| {
                row.child(
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            bhippi_ui::kit::icon_button_sm(
                                format!("archived-more-{id}"),
                                Icon::Ellipsis,
                                theme,
                            )
                            .size(px(24.))
                            .when(!menu_open, |b| b.invisible().group_hover(group, |s| s.visible()))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.chat_menu =
                                        if this.chat_menu.as_deref() == Some(menu_id.as_str()) {
                                            None
                                        } else {
                                            Some(menu_id.clone())
                                        };
                                    cx.notify();
                                },
                            )),
                        )
                        .when(menu_open, |more| more.child(self.render_chat_menu(chat, theme, cx))),
                )
            })
            .into_any_element()
    }
}

impl Workspace {
    /// Smoke: the chat in front after `/clear`, another one archived with the
    /// Archived list open; with `earlier`, the cleared messages shown again.
    pub fn demo_chats_kept(&mut self, earlier: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_sidebar_mode(super::SidebarMode::Full, cx);
        let Some(front) = self.open_chats().1 else { return };
        let other = self.chats.iter().find(|c| c.id != front).map(|c| c.id.clone());
        if let Some(other) = other {
            self.archive_chat(&other, window, cx);
        }
        self.archived_open = self.projects.iter().map(|p| p.id.clone()).collect();
        self.show_alone_with_tab(&front, "", window, cx);
        // The demo agent knows no `/clear`: what one leaves in the store.
        self.with_store(|store| {
            store.append_event(&front, &bhippi_protocol::AgentEvent::ConversationCleared)
        });
        self.reload_chat_view(&front, cx);
        if earlier && let Some(view) = self.chat_view(&front).cloned() {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                let _ = view.update(cx, |_, cx| cx.emit(bhippi_ui::ChatViewEvent::ShowEarlier));
            })
            .detach();
        }
        cx.notify();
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
