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
use bhippi_ui::theme::{
    ICON_SM, ICON_XS, RADIUS_SM, SPACE_2XS, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme,
};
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
    /// Opened parts of the Environment card's list ([`AGENTS`], [`ALL_PEOPLE`], [`ALL_AGENTS`]).
    open: HashSet<&'static str>,
}

/// Rows a section shows before "Show all".
const SHOWN: usize = 5;
/// The agent worktrees group is open.
const AGENTS: &str = "agents";
/// Every one of the user's worktrees shows.
const ALL_PEOPLE: &str = "all-people";
/// Every agent worktree shows.
const ALL_AGENTS: &str = "all-agents";

fn toggle(open: &mut HashSet<&'static str>, key: &'static str) {
    if !open.remove(key) {
        open.insert(key);
    }
}

/// "just now", "5 min ago", "3 h ago", "2 d ago", "6 wk ago".
fn ago(secs: i64) -> String {
    match secs.max(0) {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86_400 => format!("{} h ago", s / 3600),
        s @ 86_400..1_209_600 => format!("{} d ago", s / 86_400),
        s => format!("{} wk ago", s / 604_800),
    }
}

/// A section's muted label with its count.
fn section_header(label: &str, count: usize, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_SM))
        .h(px(22.))
        .px(px(SPACE_XS))
        .child(
            div()
                .flex_1()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(label.to_string()),
        )
        .child(kit::count_pill(count, None, theme))
}

/// "Show all 21" / "Show fewer" under a long section.
fn more_toggle(
    id: &'static str,
    all: bool,
    count: usize,
    key: &'static str,
    theme: &Theme,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .h(px(24.))
        .px(px(SPACE_XS))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text))
        .child(icon(if all { Icon::ChevronUp } else { Icon::ChevronDown }).size(px(ICON_XS)))
        .child(if all { "Show fewer".to_string() } else { format!("Show all {count}") })
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            toggle(&mut this.user_worktrees.open, key);
            cx.notify();
        }))
        .into_any_element()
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
        // A chat the user cleared has no messages either, but it has worked
        // in its folder.
        let first = self
            .with_store(|store| store.events_of_type(chat_id, "user-message"))
            .is_some_and(|events| events.is_empty())
            && self.with_store(|store| store.conversation_start(chat_id)) == Some(0);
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
        if let Ok(repo) = bhippi_git::repo_root(std::path::Path::new(&project.path)) {
            let fix = folder.with_file_name("X-login-fix");
            let agents = repo.join(".claude").join("worktrees");
            let mut made =
                vec![(folder.clone(), "feature/x".to_string()), (fix, "fix/login-redirect".into())];
            for hex in ["a027fa6c396881869", "a0da274c5e25f7e10", "a179c27e47d7d73b4"] {
                made.push((agents.join(format!("agent-{hex}")), format!("worktree-agent-{hex}")));
            }
            for (path, branch) in made {
                if let Err(err) = bhippi_git::create_worktree(&repo, &path, &branch, None) {
                    eprintln!("smoke: could not make the worktree {branch}: {err}");
                }
            }
        }
        // The agent group open, as after a click on it.
        self.user_worktrees.open.insert(AGENTS);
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

    /// The Environment card's worktree list for the chat's project, the way
    /// IDEs show them: a readable name (the branch in words, or the newest
    /// commit for agent-made ones), when it was last worked on, uncommitted
    /// changes and who works there; newest first. Worktrees agent tools made
    /// (`.claude/worktrees/agent-…`) fold into one group, closed by default.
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
        let mine = |wt: &OtherWorktree| {
            here.as_deref().is_some_and(|p| bhippi_git::same_path(p, &wt.path))
        };
        let mut sorted: Vec<&OtherWorktree> = list.iter().collect();
        // Where this chat works, then where others work, then newest.
        sorted.sort_by_key(|wt| {
            (
                !mine(wt),
                wt.used_by.is_empty(),
                std::cmp::Reverse(wt.last_commit.as_ref().map_or(0, |(t, _)| *t)),
            )
        });
        let (agents, people): (Vec<&OtherWorktree>, Vec<&OtherWorktree>) =
            sorted.into_iter().partition(|wt| wt.is_agent() && !mine(wt) && wt.used_by.is_empty());
        let busy = self.preparing.contains_key(chat_id);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let open = &self.user_worktrees.open;
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_2XS))
            .pt(px(SPACE_SM))
            .border_t_1()
            .border_color(theme.border);
        let mut row_ix = 0usize;
        let mut push_rows =
            |out: gpui::Div, rows: &[&OtherWorktree], all: bool, cx: &mut Context<Self>| {
                let mut out = out;
                let shown = if all { rows.len() } else { rows.len().min(SHOWN) };
                for wt in &rows[..shown] {
                    out = out.child(self.worktree_row(
                        row_ix,
                        chat_id,
                        wt,
                        mine(wt),
                        busy,
                        now,
                        theme,
                        cx,
                    ));
                    row_ix += 1;
                }
                out
            };
        if !people.is_empty() {
            out = out.child(section_header("Worktrees", people.len(), theme));
            let all = open.contains(ALL_PEOPLE);
            out = push_rows(out, &people, all, cx);
            if people.len() > SHOWN {
                out = out.child(more_toggle(
                    "wt-more-people",
                    all,
                    people.len(),
                    ALL_PEOPLE,
                    theme,
                    cx,
                ));
            }
        }
        if !agents.is_empty() {
            let expanded = open.contains(AGENTS);
            out = out.child(
                div()
                    .id("wt-agents")
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(26.))
                    .px(px(SPACE_XS))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.bg_hover))
                    .tooltip(kit::tooltip(
                        "Worktrees agent tools made for their own helpers (.claude/worktrees)",
                    ))
                    .child(
                        icon(Icon::Agent)
                            .size(px(ICON_SM))
                            .flex_none()
                            .text_color(theme.text_muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child("Agent worktrees"),
                    )
                    .child(kit::count_pill(agents.len(), None, theme))
                    .child(
                        icon(if expanded { Icon::ChevronDown } else { Icon::ChevronRight })
                            .size(px(ICON_XS))
                            .flex_none()
                            .text_color(theme.text_faint),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        toggle(&mut this.user_worktrees.open, AGENTS);
                        cx.notify();
                    })),
            );
            if expanded {
                let all = open.contains(ALL_AGENTS);
                out = push_rows(out, &agents, all, cx);
                if agents.len() > SHOWN {
                    out = out.child(more_toggle(
                        "wt-more-agents",
                        all,
                        agents.len(),
                        ALL_AGENTS,
                        theme,
                        cx,
                    ));
                }
            }
        }
        Some(out.into_any_element())
    }

    /// One worktree: icon, readable name and kind chip, then "2 h ago ·
    /// 3 changed · Io works here", and an icon button to work there.
    #[allow(clippy::too_many_arguments)]
    fn worktree_row(
        &self,
        ix: usize,
        chat_id: &str,
        wt: &OtherWorktree,
        mine: bool,
        busy: bool,
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let others: Vec<&str> = wt
            .used_by
            .iter()
            .filter(|(id, _)| id != chat_id)
            .map(|(_, name)| name.as_str())
            .collect();
        let mut facts: Vec<String> = Vec::new();
        if mine {
            facts.push("this chat".into());
        }
        if let Some((at, _)) = &wt.last_commit {
            facts.push(ago(now - at));
        }
        if wt.uncommitted > 0 {
            facts.push(format!("{} changed", wt.uncommitted));
        }
        if !others.is_empty() {
            facts.push(others.join(", "));
        }
        let branch = wt.branch.clone().unwrap_or_else(|| "detached HEAD".into());
        let mut tip = format!("{branch}\n{}", wt.path.display());
        if let Some((_, subject)) = &wt.last_commit {
            tip.push_str(&format!("\nLast commit: {subject}"));
        }
        let (path, id) = (wt.path.clone(), chat_id.to_string());
        let tint = if mine {
            theme.accent_green
        } else if !others.is_empty() {
            theme.text
        } else {
            theme.text_muted
        };
        div()
            .id(SharedString::from(format!("user-wt-{ix}")))
            .tooltip(kit::tooltip(tip))
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .min_h(px(36.))
            .px(px(SPACE_XS))
            .rounded(px(RADIUS_SM))
            .hover(|s| s.bg(theme.bg_hover))
            .when(mine, |r| r.bg(theme.bg_hover))
            .child(
                icon(if wt.is_agent() { Icon::Agent } else { Icon::Branch })
                    .size(px(ICON_SM))
                    .flex_none()
                    .text_color(tint),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .ellipsis()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text)
                                    .child(wt.display_name()),
                            )
                            .when_some(wt.branch_kind().map(str::to_owned), |r, kind| {
                                r.child(kit::chip(None, kind, theme))
                            })
                            .when(wt.locked, |r| {
                                r.child(
                                    icon(Icon::Lock)
                                        .size(px(ICON_XS))
                                        .flex_none()
                                        .text_color(theme.text_faint),
                                )
                            }),
                    )
                    .when(!facts.is_empty(), |c| {
                        c.child(
                            div()
                                .ellipsis()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_faint)
                                .child(facts.join(" · ")),
                        )
                    }),
            )
            .child(if mine {
                icon(Icon::Check)
                    .size(px(ICON_SM))
                    .flex_none()
                    .text_color(theme.accent_green)
                    .into_any_element()
            } else {
                kit::icon_button_sm(format!("user-wt-work-{ix}"), Icon::ArrowRight, theme)
                    .tooltip(kit::tooltip("Work here: move this chat into this worktree"))
                    .when(busy, |b| b.opacity(0.45))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.work_in_worktree(&id, path.clone(), cx);
                    }))
                    .into_any_element()
            })
            .into_any_element()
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
