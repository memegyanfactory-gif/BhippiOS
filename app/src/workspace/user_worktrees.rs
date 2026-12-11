//! The user's own worktrees, and chat worktrees that went missing.
//!
//! Every chat keeps its own worktree (Settings › Projects), but when the
//! project's repository has other worktrees the user made (`D:\Projects\X-feature`
//! on `feature/x`), Bhippi shows them in the chat's Environment card and the
//! project's ⋯ menu ("Work in feature/x (D:\Projects\X-feature)"), and a chat
//! whose first message names that branch or folder is put there instead of
//! a worktree of its own. Bhippi never deletes those worktrees, and says so
//! when two chats end up in the same one.
//!
//! A chat whose worktree folder was deleted or moved outside Bhippi gets one
//! question when it is opened (or sent to): "Recreate" or "Use project folder".

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bhippi_core::{
    OtherWorktree, WorktreeError, attach_worktree, match_worktree_request, missing_worktree,
    other_worktrees, recreate_chat_worktree, use_project_folder,
};
use bhippi_protocol::WorkspaceMode;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{ICON_SM, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};

use super::Workspace;

/// The user's worktrees per project, read in the background.
#[derive(Default)]
pub struct UserWorktrees {
    by_project: HashMap<String, Vec<OtherWorktree>>,
    loading: HashSet<String>,
    /// Asked for again while a read ran: read once more when it ends.
    again: HashSet<String>,
    /// Chats to move into a worktree once their own is ready (the first
    /// message named it while the chat's worktree was still being made).
    attach_after_prepare: HashMap<String, PathBuf>,
}

/// The question for a chat whose worktree folder is gone.
pub struct MissingWorktree {
    chat_id: String,
    name: String,
    path: PathBuf,
    busy: bool,
    error: Option<String>,
}

/// What [`MissingState`] remembers across the session.
#[derive(Default)]
pub struct MissingState {
    pub(super) open: Option<MissingWorktree>,
    /// Chats already asked about (no question again on every focus).
    asked: HashSet<String>,
    /// Chats whose folder is gone and whose messages wait for an answer.
    pending: HashSet<String>,
}

impl Workspace {
    /// The user's worktrees of `project_id`, as last read.
    pub(super) fn user_worktrees(&self, project_id: &str) -> &[OtherWorktree] {
        self.user_worktrees.by_project.get(project_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Reads the project's other worktrees again, off the UI thread.
    pub(super) fn refresh_user_worktrees(&mut self, project_id: &str, cx: &mut Context<Self>) {
        if !self.user_worktrees.loading.insert(project_id.to_string()) {
            self.user_worktrees.again.insert(project_id.to_string());
            return;
        }
        let Some(project) = self.projects.iter().find(|p| p.id == project_id).cloned() else {
            self.user_worktrees.loading.remove(project_id);
            return;
        };
        let (store, root) = (self.store.clone(), self.worktrees_root.clone());
        let task = cx.background_spawn(async move {
            if !bhippi_git::is_repo(std::path::Path::new(&project.path)) {
                return Vec::new();
            }
            other_worktrees(&store, &project, Some(&root)).unwrap_or_default()
        });
        let id = project_id.to_string();
        cx.spawn(async move |this, cx| {
            let list = task.await;
            this.update(cx, |this, cx| {
                this.user_worktrees.loading.remove(&id);
                if this.user_worktrees.by_project.get(&id) != Some(&list) {
                    this.user_worktrees.by_project.insert(id.clone(), list);
                    cx.notify();
                }
                if this.user_worktrees.again.remove(&id) {
                    this.refresh_user_worktrees(&id, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Before a typed message goes out: it waits when the chat's worktree
    /// folder is gone (and the question is asked), or when it names one of
    /// the user's worktrees (and the chat moves there first). True when the
    /// message was taken care of here.
    pub(super) fn hold_or_route(
        &mut self,
        chat_id: &str,
        text: &str,
        files: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> bool {
        self.hold_for_missing(chat_id, text, files, cx)
            || self.route_first_message(chat_id, text, files, cx)
    }

    /// When the chat's first message clearly names one of the user's
    /// worktrees (its branch or folder), the chat moves there before the
    /// agent starts: the message waits meanwhile. True when it waits.
    pub(super) fn route_first_message(
        &mut self,
        chat_id: &str,
        text: &str,
        files: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((chat, _)) = self.chat_and_project(chat_id) else { return false };
        let project_id = chat.project_id.clone();
        let Some(target) = match_worktree_request(text, self.user_worktrees(&project_id)).cloned()
        else {
            return false;
        };
        let first = self
            .with_store(|store| store.events_of_type(chat_id, "user-message"))
            .is_some_and(|events| events.is_empty());
        let already_there = self
            .with_store(|store| store.chat_workspace(chat_id))
            .and_then(|ws| ws.worktree_path)
            .is_some_and(|p| bhippi_git::same_path(&p, &target.path));
        if !first || already_there {
            return false;
        }
        if let Some((_, name)) = target.used_by.iter().find(|(id, _)| id != chat_id) {
            // Never two chats writing one worktree without the user knowing.
            self.error = Some(
                format!(
                    "{name} already works in {}, so this chat stays in its own worktree. \
                     To join it anyway, use the Environment card's \"Work here\".",
                    target.label()
                )
                .into(),
            );
            cx.notify();
            return false;
        }
        if let Some(waiting) = self.preparing.get_mut(chat_id) {
            // Its own worktree is still being made: move once it is.
            waiting.push((text.to_string(), files.to_vec()));
            self.user_worktrees.attach_after_prepare.insert(chat_id.to_string(), target.path);
            return true;
        }
        self.preparing.insert(chat_id.to_string(), vec![(text.to_string(), files.to_vec())]);
        self.start_attach(chat_id, target.path, cx);
        true
    }

    /// After a chat's own worktree was made: a move the first message asked
    /// for meanwhile. True when it started (the messages then wait for it).
    pub(super) fn attach_pending_after_prepare(
        &mut self,
        chat_id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(path) = self.user_worktrees.attach_after_prepare.remove(chat_id) else {
            return false;
        };
        self.preparing.entry(chat_id.to_string()).or_default();
        self.start_attach(chat_id, path, cx);
        true
    }

    /// Moves the chat into the user's worktree at `path` ("Work here").
    pub fn work_in_worktree(&mut self, chat_id: &str, path: PathBuf, cx: &mut Context<Self>) {
        if self.preparing.contains_key(chat_id) {
            return;
        }
        self.preparing.insert(chat_id.to_string(), Vec::new());
        self.start_attach(chat_id, path, cx);
    }

    /// A new chat in the project, working in the user's worktree at `path`
    /// (the project menu's "Work in …").
    pub fn new_chat_in_worktree(
        &mut self,
        project_id: &str,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) =
            self.create_chat_placed(project_id, self.click_mode(false), false, window, cx)
        else {
            return;
        };
        self.preparing.insert(chat.id.clone(), Vec::new());
        self.start_attach(&chat.id, path, cx);
    }

    /// Runs the move off the UI thread; messages sent meanwhile wait in
    /// `preparing` and go out once the chat's folder is known.
    fn start_attach(&mut self, chat_id: &str, path: PathBuf, cx: &mut Context<Self>) {
        let Some((chat, project)) = self.chat_and_project(chat_id) else {
            self.flush_waiting(chat_id, cx);
            return;
        };
        let project = project.clone();
        let project_id = chat.project_id.clone();
        let (store, root) = (self.store.clone(), self.worktrees_root.clone());
        let id = chat_id.to_string();
        // A running session keeps its old folder; the next message restarts it.
        self.core.close_chat(chat_id);
        let task = cx.background_spawn(async move {
            attach_worktree(&store, &id, &project, &path, Some(&root))
        });
        let id = chat_id.to_string();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(outcome) => {
                        this.cwds.insert(id.clone(), outcome.worktree.cwd.clone());
                        if !outcome.shared_with.is_empty() {
                            this.error = Some(
                                format!(
                                    "{} also works in {} ({}): both chats may edit the same \
                                     files. Each is told when the other edits a file it is \
                                     editing.",
                                    outcome.shared_with.join(", "),
                                    outcome.worktree.branch,
                                    outcome.worktree.path.display()
                                )
                                .into(),
                            );
                        }
                    }
                    Err(WorktreeError::AlreadyWorktree) => {
                        this.error = Some(
                            "This chat already has its own worktree with work in it, so it \
                             stays there. Start a new chat in that worktree from the \
                             project's ⋯ menu instead."
                                .into(),
                        );
                    }
                    Err(err) => {
                        this.error = Some(format!("Could not work in that worktree: {err}").into())
                    }
                }
                if let Some(chats) = this.with_store(|store| store.list_chats()) {
                    this.chats = chats;
                }
                this.refresh_user_worktrees(&project_id, cx);
                this.refresh_pane_headers(cx);
                this.refresh_changes(cx);
                this.flush_waiting(&id, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Sends the messages that waited for the chat's folder.
    fn flush_waiting(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        for (text, files) in self.preparing.remove(chat_id).unwrap_or_default() {
            self.send_message_with_files(chat_id, text, files);
        }
        cx.notify();
    }

    // ----- A worktree folder deleted or moved outside Bhippi -----

    /// Checks, off the UI thread, whether the chat's worktree folder is
    /// still there; asks once per session when it is not.
    pub(super) fn check_missing_worktree(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.iter().find(|c| c.id == chat_id) else { return };
        if chat.workspace != WorkspaceMode::Worktree || self.missing.asked.contains(chat_id) {
            return;
        }
        let store = self.store.clone();
        let id = chat_id.to_string();
        let task = cx.background_spawn(async move { missing_worktree(&store, &id) });
        let id = chat_id.to_string();
        cx.spawn(async move |this, cx| {
            if let Some(path) = task.await {
                this.update(cx, |this, cx| this.ask_missing(&id, path, cx)).ok();
            }
        })
        .detach();
    }

    /// Whether a message to this chat must wait for the missing-folder
    /// answer; asks (again) when it does.
    pub(super) fn hold_for_missing(
        &mut self,
        chat_id: &str,
        text: &str,
        files: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> bool {
        let known = self.missing.pending.contains(chat_id);
        let path = if known {
            None
        } else {
            let worktree = self
                .chats
                .iter()
                .any(|c| c.id == chat_id && c.workspace == WorkspaceMode::Worktree);
            if !worktree {
                return false;
            }
            match missing_worktree(&self.store, chat_id) {
                Some(path) => Some(path),
                None => return false,
            }
        };
        self.preparing
            .entry(chat_id.to_string())
            .or_default()
            .push((text.to_string(), files.to_vec()));
        let path = path.or_else(|| {
            self.with_store(|store| store.chat_workspace(chat_id)).and_then(|ws| ws.worktree_path)
        });
        if let Some(path) = path {
            self.missing.asked.remove(chat_id);
            self.ask_missing(chat_id, path, cx);
        }
        true
    }

    fn ask_missing(&mut self, chat_id: &str, path: PathBuf, cx: &mut Context<Self>) {
        if self.missing.open.is_some() || !self.missing.asked.insert(chat_id.to_string()) {
            return;
        }
        let name = self
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .map(|c| c.display_name().to_string())
            .unwrap_or_default();
        self.missing.pending.insert(chat_id.to_string());
        self.missing.open =
            Some(MissingWorktree { chat_id: chat_id.into(), name, path, busy: false, error: None });
        cx.notify();
    }

    pub fn is_missing_worktree_open(&self) -> bool {
        self.missing.open.is_some()
    }

    /// "Later": the question closes; messages keep waiting and ask again.
    pub fn close_missing_worktree(&mut self, cx: &mut Context<Self>) {
        if self.missing.open.as_ref().is_some_and(|m| !m.busy) {
            self.missing.open = None;
            cx.notify();
        }
    }

    /// The smoke run's view of the question.
    pub fn demo_missing_worktree(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let path = self
            .with_store(|store| store.chat_workspace(chat_id))
            .and_then(|ws| ws.worktree_path)
            .unwrap_or_else(|| PathBuf::from(r"C:\wt\mercury"));
        self.missing.asked.remove(chat_id);
        self.ask_missing(chat_id, path, cx);
    }

    fn answer_missing(&mut self, recreate: bool, cx: &mut Context<Self>) {
        let Some(open) = self.missing.open.as_mut() else { return };
        if open.busy {
            return;
        }
        open.busy = true;
        open.error = None;
        let id = open.chat_id.clone();
        let Some((_, project)) = self.chat_and_project(&id) else { return };
        let project = project.clone();
        let store = self.store.clone();
        self.core.close_chat(&id);
        let task = cx.background_spawn({
            let id = id.clone();
            async move {
                if recreate {
                    recreate_chat_worktree(&store, &id, &project).map(|wt| wt.cwd)
                } else {
                    use_project_folder(&store, &id, &project).map(|()| PathBuf::from(&project.path))
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(cwd) => {
                        this.missing.open = None;
                        this.missing.pending.remove(&id);
                        this.cwds.insert(id.clone(), cwd);
                        if let Some(chats) = this.with_store(|store| store.list_chats()) {
                            this.chats = chats;
                        }
                        this.refresh_pane_headers(cx);
                        this.refresh_changes(cx);
                        this.flush_waiting(&id, cx);
                    }
                    Err(err) => {
                        if let Some(open) = this.missing.open.as_mut() {
                            open.busy = false;
                            open.error = Some(format!("Could not do that: {err}"));
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_missing_worktree(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let open = self.missing.open.as_ref()?;
        let busy = open.busy;
        Some(
            dialog::backdrop()
                .child(
                    dialog::card("missing-worktree", 460., theme)
                        .child(dialog::icon_title(
                            Icon::Folder,
                            format!("{}'s worktree folder is gone", open.name),
                            theme,
                        ))
                        .child(dialog::body(
                            format!(
                                "{} was deleted or moved outside Bhippi. Recreate it (the chat's \
                                 branch is checked out there again, with its commits; changes \
                                 that were never committed are lost), or let the chat work in \
                                 the project folder.",
                                open.path.display()
                            ),
                            theme,
                        ))
                        .children(open.error.clone().map(|e| {
                            div().text_size(px(TEXT_META)).text_color(theme.danger).child(e)
                        }))
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "missing-wt-later",
                                        "Later",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.close_missing_worktree(cx)
                                        }),
                                    ),
                                )
                                .child(
                                    dialog::button(
                                        "missing-wt-project",
                                        "Use project folder",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .when(busy, |b| b.opacity(0.45).cursor_default())
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.answer_missing(false, cx)
                                        }),
                                    ),
                                )
                                .child(
                                    dialog::button(
                                        "missing-wt-recreate",
                                        if busy { "Working…" } else { "Recreate" },
                                        ButtonKind::Primary,
                                        theme,
                                    )
                                    .when(busy, |b| b.opacity(0.45).cursor_default())
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.answer_missing(true, cx)),
                                    ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The smoke run's user worktree: `feature/x` at `<folder>` in the chat's
    /// project (a throwaway repository), then the Environment card.
    pub fn demo_user_worktree(&mut self, chat_id: &str, folder: PathBuf, cx: &mut Context<Self>) {
        let Some((chat, project)) = self.chat_and_project(chat_id) else { return };
        let project_id = chat.project_id.clone();
        if let Ok(repo) = bhippi_git::repo_root(std::path::Path::new(&project.path))
            && let Err(err) = bhippi_git::create_worktree(&repo, &folder, "feature/x", None)
        {
            eprintln!("smoke: could not make the user worktree: {err}");
        }
        self.set_right_column(true, cx);
        self.refresh_user_worktrees(&project_id, cx);
    }

    /// The smoke run's "also editing" notice in the chat's transcript.
    pub fn demo_peer_editing(&mut self, chat_id: &str, other: &str, cx: &mut Context<Self>) {
        let Some(view) = self.chat_view(chat_id).cloned() else { return };
        let other_id = self
            .chats
            .iter()
            .find(|c| c.planet_name == other)
            .map(|c| c.id.clone())
            .unwrap_or_default();
        view.update(cx, |view, cx| {
            view.push(
                &bhippi_protocol::AgentEvent::PeerEditing {
                    chat_id: other_id,
                    chat_name: other.to_string(),
                    path: "src/app.rs".into(),
                },
                cx,
            )
        });
    }

    // ----- Showing them -----

    /// The Environment card's "Other worktrees" rows for the chat's project:
    /// each with its branch and folder, who works there, and "Work here".
    pub(super) fn render_user_worktree_rows(
        &self,
        chat_id: &str,
        project_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let list = self.user_worktrees(project_id);
        if list.is_empty() {
            return None;
        }
        let here = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .chat_workspace(chat_id)
            .ok()
            .and_then(|ws| ws.worktree_path);
        let busy = self.preparing.contains_key(chat_id);
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .pt(px(SPACE_SM))
            .border_t_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child("Your other worktrees"),
            );
        for (ix, wt) in list.iter().enumerate() {
            let mine = here.as_deref().is_some_and(|p| bhippi_git::same_path(p, &wt.path));
            let others: Vec<&str> = wt
                .used_by
                .iter()
                .filter(|(id, _)| id != chat_id)
                .map(|(_, name)| name.as_str())
                .collect();
            let note = match (mine, others.is_empty()) {
                (true, _) => "this chat works here".to_string(),
                (false, false) => format!("{} works here", others.join(", ")),
                (false, true) => String::new(),
            };
            let branch = wt.branch.clone().unwrap_or_else(|| "detached HEAD".into());
            let path = wt.path.clone();
            let id = chat_id.to_string();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("user-wt-{ix}")))
                    .tooltip(kit::tooltip(format!("Work in {}", wt.label())))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .min_h(px(24.))
                    .text_size(px(TEXT_UI))
                    .child(icon(Icon::Branch).size(px(ICON_SM)).flex_none().text_color(if mine {
                        theme.accent_green
                    } else {
                        theme.text_muted
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().ellipsis().child(branch))
                            .child(
                                div()
                                    .ellipsis()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(if note.is_empty() {
                                        wt.path.display().to_string()
                                    } else {
                                        format!("{} · {note}", wt.path.display())
                                    }),
                            ),
                    )
                    .when(!mine, |row| {
                        row.child(
                            kit::outline_button(
                                format!("user-wt-work-{ix}"),
                                None,
                                "Work here",
                                theme,
                            )
                            .flex_none()
                            .when(busy, |b| b.opacity(0.45))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.work_in_worktree(&id, path.clone(), cx);
                                },
                            )),
                        )
                    }),
            );
        }
        Some(rows.into_any_element())
    }

    /// The project menu's "Work in feature/x (D:\Projects\X-feature)" rows.
    pub(super) fn user_worktree_menu_rows(
        &self,
        project_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.user_worktrees(project_id)
            .iter()
            .enumerate()
            .map(|(ix, wt)| {
                let (project, path) = (project_id.to_string(), wt.path.clone());
                let busy = wt.used_by.first().map(|(_, n)| SharedString::from(n.clone()));
                kit::menu_row(
                    format!("pm-wt-{project_id}-{ix}"),
                    Some(Icon::Branch),
                    format!("Work in {}", wt.label()),
                    busy,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.project_menu = None;
                    this.new_chat_in_worktree(&project, path.clone(), window, cx);
                    cx.notify();
                }))
                .into_any_element()
            })
            .collect()
    }
}
