//! [`ChatHub`]: a cheap, cloneable handle on the core for work that starts
//! chats rather than only talking to them: handoffs, the Orchestrator's
//! tools, and new projects. Usable from any thread; the git and file work
//! it does blocks, so call it off the UI thread.
//!
//! The hub tells the UI what changed through [`HubNotice`]s (see
//! [`crate::Core::notices`]), so chats it creates show up in the sidebar.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_protocol::{
    AgentEvent, Chat, ChatOrigin, ChatStatus, Handoff, HandoffDirection, PermissionMode, Project,
};
use bhippi_store::{NewHandoff, StoreError};

use crate::app_nav::{AppView, NavTarget};
use crate::brief::{BriefInput, agent_brief_prompt, build_brief, finish_agent_brief};
use crate::orchestrator::{Budget, OrchestratorSettings, chat_cost, usage_cost};
use crate::subchats::{
    SpawnRefusal, SubChatSettings, SubChatWorkspace, Tree, check_spawn, child_brief,
};
use crate::{
    ChatCommand, ChatSettings, ChatTarget, Inner, chat_cwd, lock, prepare_worktree, read_long,
};

/// Something the UI should catch up on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubNotice {
    /// Chats were created or changed outside the UI: re-read the list.
    ChatsChanged,
    /// A project was created: re-read the projects.
    ProjectsChanged,
    /// Bring this project's window to the front (`project_open`).
    ShowProject(String),
    /// Show this (`app_navigate`, `project_continue`). Projects and chats
    /// are given by id.
    Navigate(NavTarget),
    /// Do this in the app window (the Orchestrator's `app_action`).
    AppAction(crate::app_actions::AppAction),
    /// Do this in the app window and answer ([`ChatHub::ask_window`]).
    Ask(crate::app_actions::WindowCall),
    /// A session could not start because this agent's CLI was not found:
    /// detect agents again.
    AgentMissing(String),
    /// This chat's quality pass moved on: read it again ([`ChatHub::qp`]).
    QpChanged(String),
}

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("there is no chat \"{0}\"")]
    UnknownChat(String),
    #[error("there is no project \"{0}\"")]
    UnknownProject(String),
    #[error("no agent named \"{0}\" is set up")]
    UnknownAgent(String),
    #[error("{0}")]
    Invalid(String),
}

/// Where a new chat's agent works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// The project folder, or its own worktree when other chats already use
    /// the folder of a git project (as the sidebar's New does).
    Auto,
    /// The project folder, whatever else runs there.
    Shared,
    /// The same folder (and worktree branch) as this chat.
    SameAs(String),
    /// Its own git worktree when the project is a git repository (else the
    /// project folder), whatever else runs there.
    OwnWorktree,
}

/// A sub-chat to start under a chat ([`ChatHub::spawn_subchat`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubChatRequest {
    pub parent_chat_id: String,
    pub brief: String,
    /// `None`: the parent's agent.
    pub agent_id: Option<String>,
    /// `None`: the parent's model when the agent is the same, else the agent's default.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// `None`: the parent's mode. Bypass is only kept when the parent has it.
    pub mode: Option<PermissionMode>,
    pub workspace: SubChatWorkspace,
    /// Started by the parent's agent (its results go back to it), not the user.
    pub by_agent: bool,
    /// The account (id) of the chat's agent to start on; `None` lets the
    /// account rotation choose. The user's pick is pinned; an agent's pick
    /// is only where it starts, so the chat still moves on when that
    /// account runs out mid-task.
    pub account_id: Option<String>,
}

/// What [`ChatHub::wait_for`] saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitOutcome {
    /// The chats as they stand, in the order asked for.
    pub chats: Vec<Chat>,
    /// False when the time ran out first.
    pub finished: bool,
}

/// Whether a chat is between turns (finished, failed or never started).
pub fn is_settled(status: ChatStatus) -> bool {
    matches!(status, ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error)
}

/// Another chat of the same project, as [`ChatHub::peers`] describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    /// The planet name.
    pub name: String,
    /// The name the user gave it, if any (the sidebar shows it).
    pub title: Option<String>,
    pub agent: String,
    pub status: ChatStatus,
    pub branch: Option<String>,
    /// Its worktree folder; `None` in the project folder.
    pub worktree: Option<PathBuf>,
    /// It works in the same folder as the asking chat.
    pub same_folder: bool,
    /// Files changed in its current turn (its last one when idle).
    pub files: Vec<String>,
    /// What it is doing right now, one line (only while it works).
    pub activity: Option<String>,
}

/// What [`ChatHub::create_chat`] needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewChat {
    pub project_id: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: PermissionMode,
    pub origin: ChatOrigin,
    pub parent_chat_id: Option<String>,
    pub placement: Placement,
}

/// A handoff: to a new chat (in the source chat's project or another), or
/// to an existing chat.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HandoffRequest {
    pub from_chat_id: String,
    /// An existing chat to continue the work; `None` makes a new chat (and
    /// the agent, model, effort, mode and workspace fields apply).
    pub to_chat_id: Option<String>,
    /// The new chat's project; `None` is the source chat's project.
    pub project_id: Option<String>,
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// `None`: the source chat's mode.
    pub mode: Option<PermissionMode>,
    /// The brief, as the user left it; sent as the new chat's first message.
    pub brief_md: String,
    pub files: Vec<String>,
    /// Continue in the source chat's folder and branch (the default), or let
    /// the new chat get its own worktree. Ignored for another project.
    pub same_workspace: bool,
}

/// How long the source chat's agent gets to write a brief.
pub const AGENT_BRIEF_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffOutcome {
    pub handoff: Handoff,
    pub chat: Chat,
}

/// A brief ready for the user to edit, and the changed files it lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefDraft {
    pub brief: String,
    pub files: Vec<String>,
}

#[derive(Clone)]
pub struct ChatHub {
    pub(crate) inner: Arc<Inner>,
    pub(crate) runtime: tokio::runtime::Handle,
}

impl ChatHub {
    /// Looks for one agent's CLI on this machine now; `None` when it is not
    /// installed. Waits for it, so not for the UI thread or async code.
    pub fn find_agent(&self, agent_id: &str) -> Option<bhippi_protocol::Install> {
        let (_, adapter) = self.inner.agents().find(|(info, _)| info.id == agent_id)?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.runtime.spawn(async move {
            let found = tokio::time::timeout(crate::DETECT_TIMEOUT, adapter.detect()).await;
            let _ = tx.send(found.ok().flatten());
        });
        rx.recv().ok().flatten()
    }

    /// Registered agent ids, in order.
    pub fn agent_ids(&self) -> Vec<String> {
        self.inner.agent_order.clone()
    }

    pub fn has_agent(&self, agent_id: &str) -> bool {
        self.inner.adapters.contains_key(agent_id)
    }

    /// The agent's display name ("Claude"), or its id when unknown.
    pub fn agent_name(&self, agent_id: &str) -> String {
        self.inner
            .adapters
            .get(agent_id)
            .map_or_else(|| agent_id.to_string(), |a| a.display_name().to_string())
    }

    /// Reads the store under its lock.
    pub fn with_store<T>(&self, f: impl FnOnce(&mut bhippi_store::Store) -> T) -> T {
        f(&mut lock(&self.inner.store))
    }

    /// A long read, such as a whole conversation, that keeps nobody waiting.
    pub fn read_long<T>(&self, f: impl FnOnce(&bhippi_store::Store) -> T) -> T {
        read_long(&self.inner.store, f)
    }

    pub fn chat_has_vision(&self, chat_id: &str) -> bool {
        let Ok(chat) = self.chat(chat_id) else { return false };
        let images =
            self.inner.adapters.get(&chat.agent_id).is_some_and(|a| a.capabilities().images);
        crate::vision::with_image_support(&chat.agent_id, chat.model.as_deref(), images)
    }

    pub fn chat(&self, chat_id: &str) -> Result<Chat, HubError> {
        lock(&self.inner.store).chat(chat_id)?.ok_or_else(|| HubError::UnknownChat(chat_id.into()))
    }

    pub fn project(&self, project_id: &str) -> Result<Project, HubError> {
        lock(&self.inner.store)
            .project(project_id)?
            .ok_or_else(|| HubError::UnknownProject(project_id.into()))
    }

    /// Records an event the app writes into a chat's log (shown in its
    /// transcript), e.g. `ComputerStopped`.
    pub fn record_event(&self, chat_id: &str, event: AgentEvent) {
        if self.chat(chat_id).is_ok() {
            self.inner.record(chat_id, event);
        }
    }

    /// Tells the UI to catch up.
    pub fn notify(&self, notice: HubNotice) {
        let _ = self.inner.notices.0.try_send(notice);
    }

    /// Has the app window do something for `chat` and waits until it has
    /// happened. Not for the UI thread.
    pub fn ask_window(
        &self,
        chat: &str,
        ask: crate::app_actions::WindowAsk,
    ) -> Result<crate::app_actions::WindowAnswer, String> {
        let (call, answer) = crate::app_actions::WindowCall::new(chat, ask);
        // A little longer than the window has: its answer may be on its way.
        let left = call.left() + Duration::from_millis(500);
        self.notify(HubNotice::Ask(call));
        answer.recv_timeout(left).unwrap_or_else(|_| {
            Err("Bhippi's window did not answer (it is not open, or busy), so assume it was not \
                 done."
                .into())
        })
    }

    /// Creates a chat (planet-named, like the sidebar's New), gives it its
    /// settings, origin and folder, and tells the UI.
    pub fn create_chat(&self, new: NewChat) -> Result<Chat, HubError> {
        if !self.has_agent(&new.agent_id) {
            return Err(HubError::UnknownAgent(new.agent_id));
        }
        let project = self.project(&new.project_id)?;
        let chat = {
            let mut store = lock(&self.inner.store);
            let chat = store.create_chat(&project.id, &new.agent_id)?;
            let model = crate::providers::model_for_new_chat(&store, &new.agent_id, new.model);
            store.set_chat_settings(
                &chat.id,
                &new.agent_id,
                model.as_deref(),
                new.effort.as_deref(),
                new.mode,
            )?;
            store.set_chat_origin(&chat.id, new.origin, new.parent_chat_id.as_deref())?;
            if let Placement::SameAs(source) = &new.placement {
                store.share_workspace(&chat.id, source)?;
            }
            chat
        };
        if matches!(new.placement, Placement::Auto | Placement::OwnWorktree) {
            let others = lock(&self.inner.store).count_active_chats_in_project(&project.id)?;
            let root = lock(&self.inner.worktrees_root).clone();
            let wanted = new.placement == Placement::OwnWorktree || others > 1;
            if let Some(root) = root
                && wanted
                && bhippi_git::is_repo(Path::new(&project.path))
                && let Err(err) = prepare_worktree(&self.inner.store, &chat, &project, &root)
            {
                // The chat still works, in the shared project folder.
                log_line!("chat {} shares the project folder: {err}", chat.planet_name);
            }
        }
        self.notify(HubNotice::ChatsChanged);
        self.chat(&chat.id)
    }

    /// Where and how the chat runs: its folder and saved settings.
    /// Checks merging the sub-chat `child_id`'s worktree branch into the
    /// folder of `chat_id` (harness H3.3): commits, files and every conflict
    /// per file, changing nothing; with `apply`, merges when that is clean.
    /// Runs git; call off the UI thread.
    pub fn merge_subchat(
        &self,
        chat_id: &str,
        child_id: &str,
        apply: bool,
    ) -> Result<bhippi_git::merge::MergeCheck, HubError> {
        let chat = self.chat(chat_id)?;
        let child = self.chat(child_id)?;
        let branch = child.branch.clone().ok_or_else(|| {
            HubError::Invalid(format!(
                "{} shares your folder (no branch of its own): nothing to merge",
                child.planet_name
            ))
        })?;
        let project = self.project(&chat.project_id)?;
        let cwd = chat_cwd(&self.inner.store, &chat.id, &project)
            .map_err(|e| HubError::Invalid(e.to_string()))?;
        let result = if apply {
            bhippi_git::merge::merge_branch(&cwd, &branch)
        } else {
            bhippi_git::merge::check_merge(&cwd, &branch)
        };
        let check = result.map_err(|e| HubError::Invalid(e.to_string()))?;
        if apply && check.clean() {
            // The work is in: its build output (often tens of GB) goes.
            if let Ok(child_cwd) = chat_cwd(&self.inner.store, &child.id, &project)
                && !bhippi_git::same_path(&child_cwd, &cwd)
            {
                drop_build_output(&child_cwd);
            }
        }
        Ok(check)
    }

    /// What the core needs to run this chat, also one in a hidden project
    /// (the Orchestrator's own).
    pub fn chat_target(&self, chat_id: &str) -> Result<ChatTarget, HubError> {
        self.target_of(&self.chat(chat_id)?)
    }

    fn target_of(&self, chat: &Chat) -> Result<ChatTarget, HubError> {
        if chat.archived {
            return Err(HubError::Invalid(format!("{} is archived", chat.planet_name)));
        }
        let project = self.project(&chat.project_id)?;
        let cwd = chat_cwd(&self.inner.store, &chat.id, &project)
            .map_err(|e| HubError::Invalid(e.to_string()))?;
        Ok(ChatTarget {
            chat_id: chat.id.clone(),
            agent_id: chat.agent_id.clone(),
            cwd,
            settings: ChatSettings {
                model: chat.model.clone(),
                effort: chat.effort.clone(),
                mode: chat.mode,
            },
        })
    }

    /// Sends a message to a chat's agent in the chat's own folder, with its
    /// saved settings, starting the agent when needed.
    pub fn send(&self, chat_id: &str, text: &str) -> Result<(), HubError> {
        self.submit(chat_id, text, Vec::new(), None)
    }

    /// Calls `callback` with a chat's id when the user stops the chat or its
    /// agent's session ends, so cards that wait for the user can go.
    pub fn on_chat_stopped(&self, callback: crate::ControlEnd) {
        lock(&self.inner.on_chat_stopped).push(callback);
    }

    /// A queued message, or a steer with the composer's urgency flag.
    /// The actor queues a steer when the provider cannot steer mid-turn.
    pub fn submit(
        &self,
        chat_id: &str,
        text: &str,
        files: Vec<PathBuf>,
        steer: Option<bool>,
    ) -> Result<(), HubError> {
        let chat = self.chat(chat_id)?;
        let target = self.target_of(&chat)?;
        // The chat's actor marks it running a moment later; until then it
        // still reads as idle, and a `wait_for` straight after this send would
        // take the old idle for "finished". Mark it queued now (the actor
        // moves it on to Running, Queued or Error itself).
        if is_settled(chat.status) {
            lock(&self.inner.store).set_chat_status(&chat.id, ChatStatus::Queued)?;
            self.inner.qp.queued(&chat.id);
        }
        crate::dispatch(
            &self.inner,
            &self.runtime,
            target.clone(),
            match steer {
                Some(now) => ChatCommand::Steer(text.to_string(), files, target, now),
                None => ChatCommand::Send(text.to_string(), files, target),
            },
        );
        Ok(())
    }

    /// Has an idle chat's agent started and ready, so the next message does
    /// not wait for it to start. Nothing is sent to the agent; a working
    /// chat is left alone.
    pub fn warm_up(&self, chat_id: &str) -> Result<(), HubError> {
        let chat = self.chat(chat_id)?;
        if is_settled(chat.status) {
            let target = self.target_of(&chat)?;
            crate::dispatch(
                &self.inner,
                &self.runtime,
                target.clone(),
                ChatCommand::Retarget(target),
            );
        }
        Ok(())
    }

    /// `/clear`, `/compact` or `/add-dir` on a chat (see
    /// [`crate::Core::chat_action`]); waits for a running turn to end.
    pub fn chat_action(
        &self,
        chat_id: &str,
        action: bhippi_protocol::ChatAction,
    ) -> Result<(), HubError> {
        let target = self.target_of(&self.chat(chat_id)?)?;
        crate::dispatch(
            &self.inner,
            &self.runtime,
            target.clone(),
            ChatCommand::Action(action, target),
        );
        Ok(())
    }

    /// Takes the chat's conversation back to before its last message (the
    /// last exchange is undone; files stay as they are). Refused while a
    /// turn runs.
    pub fn rewind_last(&self, chat_id: &str) -> Result<String, HubError> {
        let chat = self.chat(chat_id)?;
        if !is_settled(chat.status) {
            return Err(HubError::Invalid(format!(
                "{} is working; stop it or wait before rewinding",
                chat.planet_name
            )));
        }
        let events = read_long(&self.inner.store, |s| s.conversation_events(chat_id))?;
        let events = bhippi_protocol::visible_events(events);
        let last = events.iter().rev().find_map(|e| match e {
            AgentEvent::UserMessage { message_id, text, .. } => {
                Some((message_id.clone(), text.clone()))
            }
            _ => None,
        });
        let Some((message_id, text)) = last else {
            return Err(HubError::Invalid(format!("{} has no messages", chat.planet_name)));
        };
        let target = self.target_of(&chat)?;
        let (reply, _rx) = async_channel::bounded(1);
        crate::dispatch(
            &self.inner,
            &self.runtime,
            target.clone(),
            ChatCommand::Rewind {
                message_id,
                scope: crate::RewindScope::Conversation,
                resend: None,
                target,
                reply,
            },
        );
        Ok(text)
    }

    /// Writes the chat's conversation as Markdown (see
    /// [`crate::Core::export_chat`]).
    pub fn export_chat(&self, chat_id: &str) -> Result<PathBuf, HubError> {
        crate::commands::export_chat(&self.inner.store, chat_id, None).map_err(HubError::Invalid)
    }

    /// Stops the chat's current turn (see [`crate::Core::interrupt`]).
    pub fn interrupt(&self, chat_id: &str) {
        self.inner.interrupt(chat_id);
    }

    /// Answers an approval the chat's agent asked for (see [`crate::Core::approve`]).
    pub fn approve(
        &self,
        chat_id: &str,
        approval_id: String,
        decision: bhippi_protocol::ApprovalDecision,
    ) {
        self.command_existing(chat_id, ChatCommand::Approve { approval_id, decision });
    }

    /// Answers the agent's questions (`None`: skipped; see [`crate::Core::answer_question`]).
    pub fn answer_question(
        &self,
        chat_id: &str,
        question_id: String,
        answers: Option<Vec<bhippi_protocol::QuestionAnswer>>,
    ) {
        self.command_existing(chat_id, ChatCommand::Answer { question_id, answers });
    }

    /// Answers a plan card (see [`crate::Core::decide_plan`]). Approving
    /// also stores the chosen mode as the chat's mode, as the app does.
    pub fn decide_plan(
        &self,
        chat_id: &str,
        approval_id: String,
        decision: bhippi_protocol::PlanDecision,
    ) {
        if let bhippi_protocol::PlanDecision::Approve { mode } = &decision
            && let Ok(chat) = self.chat(chat_id)
        {
            let _ = lock(&self.inner.store).set_chat_settings(
                chat_id,
                &chat.agent_id,
                chat.model.as_deref(),
                chat.effort.as_deref(),
                *mode,
            );
        }
        self.command_existing(chat_id, ChatCommand::DecidePlan { approval_id, decision });
    }

    fn command_existing(&self, chat_id: &str, command: ChatCommand) {
        let sender = lock(&self.inner.chats).get(chat_id).cloned();
        if let Some(sender) = sender {
            let _ = sender.try_send(command);
        }
    }

    /// What the UI last said it shows.
    pub fn app_view(&self) -> AppView {
        lock(&self.inner.app_view).clone()
    }

    /// Records what the UI shows (cheap when nothing changed).
    pub fn set_app_view(&self, view: &AppView) {
        let mut current = lock(&self.inner.app_view);
        if *current != *view {
            *current = view.clone();
        }
    }

    /// Every chat of the user's projects as `me` sees it, read now (plan
    /// U12): for `chat_list`, `chat_status`, name lookups and the standing
    /// line each turn carries.
    pub fn overview(&self, me: Option<&str>) -> crate::awareness::Overview {
        crate::awareness::overview(&self.inner, me)
    }

    /// The other chats of `chat_id`'s project (not archived), the working
    /// ones first, `limit` of them from `offset` on: where each works, what
    /// it changed this turn and what it is doing now, and how many others
    /// there are in all. For the `peers` tool.
    pub fn peers(
        &self,
        chat_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<PeerInfo>, usize), HubError> {
        let me = self.chat(chat_id)?;
        let (mine, mut chats) = {
            let store = lock(&self.inner.store);
            (store.chat_workspace(chat_id)?, store.list_chats()?)
        };
        chats.retain(|c| c.project_id == me.project_id && c.id != me.id && !c.archived);
        chats.sort_by_key(|c| (is_settled(c.status), std::cmp::Reverse(c.updated_at)));
        let total = chats.len();
        let chats: Vec<Chat> = chats.into_iter().skip(offset).take(limit).collect();
        let live = lock(&self.inner.live);
        let mut out = Vec::new();
        for chat in chats {
            let workspace = lock(&self.inner.store).chat_workspace(&chat.id)?;
            let same_folder = match (&mine.worktree_path, &workspace.worktree_path) {
                (None, None) => true,
                (Some(a), Some(b)) => bhippi_git::same_path(a, b),
                _ => false,
            };
            let view = live.view(&chat.id).unwrap_or_default();
            out.push(PeerInfo {
                name: chat.planet_name.clone(),
                title: chat.title.clone().filter(|t| !t.trim().is_empty()),
                agent: self.agent_name(&chat.agent_id),
                status: chat.status,
                branch: workspace.branch.clone(),
                worktree: workspace.worktree_path.clone(),
                same_folder,
                files: view.files,
                activity: view.activity,
            });
        }
        Ok((out, total))
    }

    /// Chats that are running, queued or waiting for the user, newest first.
    pub fn active_chats(&self) -> Result<Vec<Chat>, HubError> {
        let mut chats = lock(&self.inner.store).list_chats()?;
        chats.retain(|c| {
            matches!(c.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
        });
        chats.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
        Ok(chats)
    }

    /// What the chats below `lead_chat_id` (an Orchestrator run's chats and
    /// their sub-chats, or a chat's sub-chats) have cost so far, in US
    /// dollars, from their usage events: reported costs, or an estimate from
    /// the tokens for agents that report none (see [`chat_cost`]).
    pub fn run_spent(&self, lead_chat_id: &str) -> f64 {
        let store = lock(&self.inner.store);
        let links = store.chat_links().unwrap_or_default();
        let below = Tree::new(&links).descendants(lead_chat_id);
        below
            .iter()
            .map(|id| {
                let events = store.events_of_type(id, "usage").unwrap_or_default();
                match store.chat(id).ok().flatten() {
                    Some(chat) => chat_cost(&events, &chat.agent_id, chat.model.as_deref()),
                    None => usage_cost(&events),
                }
            })
            .sum()
    }

    /// The spending of the whole tree `chat_id` belongs to (from its top
    /// chat down) against Settings › Orchestrator's budget.
    pub fn tree_budget(&self, chat_id: &str) -> Budget {
        let root = {
            let store = lock(&self.inner.store);
            let links = store.chat_links().unwrap_or_default();
            Tree::new(&links).root(chat_id)
        };
        self.run_budget(&root)
    }

    /// The chat that leads the work this one belongs to: itself, unless it is
    /// a sub-chat (see [`Tree::leads`]).
    pub fn leading_chat(&self, chat_id: &str) -> String {
        let links = lock(&self.inner.store).chat_links().unwrap_or_default();
        Tree::new(&links).leads(chat_id)
    }

    pub fn subchat_settings(&self) -> SubChatSettings {
        SubChatSettings::load(&lock(&self.inner.store))
    }

    /// Labels are presentation only. They never confer authority.
    pub fn set_team_role(&self, chat_id: &str, role: &'static str) {
        lock(&self.inner.team_roles).insert(chat_id.to_owned(), role);
    }

    pub fn team_role(&self, chat_id: &str) -> Option<&'static str> {
        lock(&self.inner.team_roles).get(chat_id).copied()
    }

    /// Whether `chat_id` is below `ancestor` in the chat tree.
    pub fn is_below(&self, ancestor: &str, chat_id: &str) -> bool {
        let links = lock(&self.inner.store).chat_links().unwrap_or_default();
        Tree::new(&links).is_below(ancestor, chat_id)
    }

    /// Why `parent_chat_id` may not start a sub-chat now, if it may not.
    pub fn spawn_refusal(&self, parent_chat_id: &str) -> Option<SpawnRefusal> {
        let settings = self.subchat_settings();
        let (depth, open) = {
            let store = lock(&self.inner.store);
            let links = store.chat_links().unwrap_or_default();
            let tree = Tree::new(&links);
            // History stays in the sidebar. Only unfinished direct children
            // occupy a slot, including a child waiting for approval.
            let active = links
                .iter()
                .filter(|l| {
                    l.parent_chat_id.as_deref() == Some(parent_chat_id)
                        && l.origin.is_subchat()
                        && !l.archived
                        && !matches!(store.chat(&l.id),Ok(Some(c)) if is_settled(c.status))
                })
                .count();
            (tree.depth(parent_chat_id), active)
        };
        check_spawn(&settings, depth, open, self.tree_budget(parent_chat_id)).err()
    }

    /// Starts a sub-chat under a chat: a planet-named chat in the same
    /// project, linked to its parent, that gets the brief (framed with who
    /// asked and how to report) as its first message. Refused past the
    /// limits (switch, depth, sub-chats per chat, the tree's budget).
    /// Creating a worktree runs git; call off the UI thread.
    pub fn spawn_subchat(&self, request: SubChatRequest) -> Result<Chat, HubError> {
        let parent = self.chat(&request.parent_chat_id)?;
        if parent.archived {
            return Err(HubError::Invalid(format!("{} is archived", parent.planet_name)));
        }
        let brief = request.brief.trim();
        if brief.is_empty() {
            return Err(HubError::Invalid("the brief is empty".into()));
        }
        let _spawn = lock(&self.inner.spawn_gate);
        if let Some(refusal) = self.spawn_refusal(&parent.id) {
            return Err(HubError::Invalid(refusal.message()));
        }
        let agent_id = request.agent_id.clone().unwrap_or_else(|| parent.agent_id.clone());
        let model = match &request.model {
            Some(model) => Some(model.clone()),
            None if agent_id == parent.agent_id => parent.model.clone(),
            None => None,
        };
        let effort = request.effort.clone().or_else(|| {
            (agent_id == parent.agent_id && request.model.is_none())
                .then(|| parent.effort.clone())
                .flatten()
        });
        let mode = match request.mode {
            // Bypass only where the user already allowed it.
            Some(PermissionMode::FullAuto) if parent.mode != PermissionMode::FullAuto => {
                parent.mode
            }
            Some(mode) => mode,
            None => parent.mode,
        };
        let origin = if request.by_agent { ChatOrigin::SubChat } else { ChatOrigin::SubChatUser };
        let placement = match request.workspace {
            SubChatWorkspace::Shared => Placement::SameAs(parent.id.clone()),
            SubChatWorkspace::Worktree => Placement::OwnWorktree,
        };
        let chat = self.create_chat(NewChat {
            project_id: parent.project_id.clone(),
            agent_id,
            model,
            effort,
            mode,
            origin,
            parent_chat_id: Some(parent.id.clone()),
            placement,
        })?;
        let branch = (request.workspace == SubChatWorkspace::Worktree)
            .then(|| chat.branch.clone())
            .flatten();
        if let Some(account) = request.account_id.as_deref() {
            let store = lock(&self.inner.store);
            let _ = if request.by_agent {
                store.set_chat_account(&chat.id, Some(account))
            } else {
                store.pin_chat_account(&chat.id, Some(account))
            };
        }
        let text = child_brief(&parent.planet_name, request.by_agent, brief, branch.as_deref());
        self.send(&chat.id, &text)?;
        Ok(chat)
    }

    /// Marks a sub-chat's pending result as seen by its parent's agent, so
    /// it is not delivered to it again.
    pub fn collect_result(&self, chat_id: &str) {
        let store = lock(&self.inner.store);
        if store.result_state(chat_id).ok().flatten() == Some(bhippi_store::ResultState::Pending) {
            let _ = store.set_result_state(chat_id, Some(bhippi_store::ResultState::Collected));
        }
    }

    /// Blocks until the chats are settled (all of them, or with `any` the
    /// first), or `timeout` passes. Sleeps between status changes instead
    /// of polling. Call off the UI thread.
    pub fn wait_for(
        &self,
        chat_ids: &[String],
        any: bool,
        timeout: Duration,
    ) -> Result<WaitOutcome, HubError> {
        let deadline = Instant::now() + timeout;
        let (seq_lock, changed) = &self.inner.status_seq;
        loop {
            // Read the counter first, so a change during the check is not missed.
            let seen = *lock(seq_lock);
            let chats =
                chat_ids.iter().map(|id| self.chat(id)).collect::<Result<Vec<_>, HubError>>()?;
            // Between two quality passes a chat is still at work.
            let settled =
                chats.iter().filter(|c| is_settled(c.status) && !self.qp_goes_on(&c.id)).count();
            let done = if any { settled > 0 || chats.is_empty() } else { settled == chats.len() };
            let now = Instant::now();
            if done || now >= deadline {
                return Ok(WaitOutcome { chats, finished: done });
            }
            let guard = lock(seq_lock);
            if *guard == seen {
                // Woken by a status change, or every few seconds to re-check.
                let wait = (deadline - now).min(Duration::from_secs(5));
                let _ = changed.wait_timeout(guard, wait);
            }
        }
    }

    /// The run's spending against Settings › Orchestrator's budget.
    pub fn run_budget(&self, lead_chat_id: &str) -> Budget {
        let cents = OrchestratorSettings::load(&lock(&self.inner.store)).budget_cents;
        Budget::new(self.run_spent(lead_chat_id), cents)
    }

    pub fn status(&self, chat_id: &str) -> Result<ChatStatus, HubError> {
        Ok(self.chat(chat_id)?.status)
    }

    /// The agent's latest finished reply, if it has replied at all.
    pub fn last_reply(&self, chat_id: &str) -> Result<Option<String>, HubError> {
        self.chat(chat_id)?;
        let events = read_long(&self.inner.store, |s| s.conversation_events(chat_id))?;
        Ok(events.into_iter().rev().find_map(|e| match e {
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => Some(text),
            _ => None,
        }))
    }

    /// Builds the brief for handing `chat_id`'s work on: its transcript, plus
    /// the files git sees changed in its folder. Runs git; call off the UI thread.
    pub fn draft_brief(&self, chat_id: &str, note: Option<&str>) -> Result<BriefDraft, HubError> {
        let chat = self.chat(chat_id)?;
        let project = self.project(&chat.project_id)?;
        let events = read_long(&self.inner.store, |s| s.conversation_events(chat_id))?;
        let cwd = chat_cwd(&self.inner.store, chat_id, &project).ok();
        let changed: Vec<String> = cwd
            .filter(|dir| bhippi_git::is_repo(dir))
            .and_then(|dir| bhippi_git::changed_files(&dir).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|f| f.path)
            .collect();
        let agent = self.agent_name(&chat.agent_id);
        let brief = build_brief(&BriefInput {
            source_name: &chat.planet_name,
            project_name: &project.name,
            agent_name: &agent,
            branch: chat.branch.as_deref(),
            events: &events,
            changed_files: &changed,
            note,
        });
        let files = crate::brief::brief_parts(&events, &changed).files;
        Ok(BriefDraft { brief, files })
    }

    /// Asks the chat's own agent to write its handoff brief: a one-off turn
    /// in the chat with [`agent_brief_prompt`], waiting up to `timeout` for
    /// the reply. The changed files git sees (and the note) are added when
    /// the reply leaves them out. Blocks; call off the UI thread. Fails when
    /// the chat is busy, errs, or does not answer in time (the turn is then
    /// stopped), so the caller can fall back to [`Self::draft_brief`].
    pub fn agent_brief(
        &self,
        chat_id: &str,
        note: Option<&str>,
        timeout: Duration,
    ) -> Result<BriefDraft, HubError> {
        let chat = self.chat(chat_id)?;
        if matches!(chat.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting) {
            return Err(HubError::Invalid(format!("{} is busy", chat.planet_name)));
        }
        let draft = self.draft_brief(chat_id, None)?;
        let since = lock(&self.inner.store).last_event_seq(chat_id)?;
        self.send(chat_id, &agent_brief_prompt(&chat.planet_name, note))?;
        let deadline = Instant::now() + timeout;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let events = lock(&self.inner.store).events_after(chat_id, since)?;
            let mut reply = None;
            let mut started = false;
            for event in &events {
                match event {
                    AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => {
                        reply = Some(text.clone());
                    }
                    AgentEvent::Status { status: ChatStatus::Running } => started = true,
                    AgentEvent::Status { status: ChatStatus::Error } => {
                        return Err(HubError::Invalid(format!(
                            "{} stopped with an error",
                            chat.planet_name
                        )));
                    }
                    AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Done }
                        if started =>
                    {
                        let brief = reply.as_deref().and_then(|r| {
                            finish_agent_brief(r, &chat.planet_name, &draft.files, note)
                        });
                        return brief
                            .map(|brief| BriefDraft { brief, files: draft.files.clone() })
                            .ok_or_else(|| {
                                HubError::Invalid(format!("{} gave no brief", chat.planet_name))
                            });
                    }
                    _ => {}
                }
            }
            if Instant::now() >= deadline {
                self.interrupt(chat_id);
                return Err(HubError::Invalid(format!(
                    "{} did not answer within {} s",
                    chat.planet_name,
                    timeout.as_secs()
                )));
            }
        }
    }

    /// Hands a chat's work on: to a new chat (in the same project unless
    /// another is given; same folder and branch unless asked otherwise) or
    /// to an existing chat. Records the handoff, marks both chats ("Handed
    /// off to" / "Continued from") and sends the brief to the other chat.
    pub fn handoff(&self, request: HandoffRequest) -> Result<HandoffOutcome, HubError> {
        let source = self.chat(&request.from_chat_id)?;
        let brief = request.brief_md.trim();
        if brief.is_empty() {
            return Err(HubError::Invalid("the brief is empty".into()));
        }
        let chat = match &request.to_chat_id {
            Some(to) => {
                let chat = self.chat(to)?;
                if chat.id == source.id {
                    return Err(HubError::Invalid("a chat cannot hand off to itself".into()));
                }
                if chat.archived {
                    return Err(HubError::Invalid(format!("{} is archived", chat.planet_name)));
                }
                if matches!(
                    chat.status,
                    ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting
                ) {
                    return Err(HubError::Invalid(format!(
                        "{} is busy; hand off once it has finished its turn",
                        chat.planet_name
                    )));
                }
                chat
            }
            None => {
                let project_id = request.project_id.clone().unwrap_or(source.project_id.clone());
                let same_project = project_id == source.project_id;
                let placement = if request.same_workspace && same_project {
                    Placement::SameAs(source.id.clone())
                } else {
                    Placement::Auto
                };
                self.create_chat(NewChat {
                    project_id,
                    agent_id: request.agent_id.clone(),
                    model: request.model.clone(),
                    effort: request.effort.clone(),
                    mode: request.mode.unwrap_or(source.mode),
                    origin: ChatOrigin::Handoff,
                    parent_chat_id: Some(source.id.clone()),
                    placement,
                })?
            }
        };
        let handoff = lock(&self.inner.store).add_handoff(NewHandoff {
            from_chat_id: source.id.clone(),
            to_chat_id: chat.id.clone(),
            brief_md: brief.to_string(),
            files: request.files.clone(),
        })?;
        self.inner.record(
            &source.id,
            AgentEvent::Handoff {
                handoff_id: handoff.id.clone(),
                direction: HandoffDirection::To,
                chat_id: chat.id.clone(),
                chat_name: chat.planet_name.clone(),
            },
        );
        self.inner.record(
            &chat.id,
            AgentEvent::Handoff {
                handoff_id: handoff.id.clone(),
                direction: HandoffDirection::From,
                chat_id: source.id.clone(),
                chat_name: source.planet_name.clone(),
            },
        );
        // The new chat goes on with the same task and its working notes.
        let notes = {
            let store = lock(&self.inner.store);
            crate::notes::inherit(&store, &chat.id, &source.id);
            crate::notes::existing(&store, &chat.id)
        };
        let brief = match notes {
            Some(file) => format!("{brief}\n\n{}", crate::notes::line(&file)),
            None => brief.to_string(),
        };
        self.send(&chat.id, &brief)?;
        Ok(HandoffOutcome { handoff, chat })
    }

    /// Creates `<root>\<name>` with `git init`, registers it as a project
    /// and tells the UI.
    pub fn create_project(&self, root: &Path, name: &str) -> Result<Project, HubError> {
        let created =
            crate::projects::create_project_folder(root, name).map_err(HubError::Invalid)?;
        let path = created.path.to_string_lossy().into_owned();
        let project = lock(&self.inner.store).add_project(&path)?;
        self.notify(HubNotice::ProjectsChanged);
        Ok(project)
    }

    /// One quick question to the chat's own agent, model and account (see
    /// [`crate::ask_agent`]), e.g. the spoken gist of an Orchestrator reply.
    /// Answers on the returned channel; offline (`BHIPPI_OFFLINE`) it fails
    /// at once without asking anything.
    pub fn ask_chat_agent(
        &self,
        chat_id: &str,
        prompt: &str,
    ) -> async_channel::Receiver<Result<String, String>> {
        let (tx, rx) = async_channel::bounded(1);
        if std::env::var_os("BHIPPI_OFFLINE").is_some() {
            let _ = tx.try_send(Err("offline".into()));
            return rx;
        }
        let asked = self.chat(chat_id).map_err(|e| e.to_string()).and_then(|chat| {
            let adapter = self
                .inner
                .adapters
                .get(&chat.agent_id)
                .cloned()
                .ok_or_else(|| format!("no agent named \"{}\" is set up", chat.agent_id))?;
            let env = crate::chat_env(&lock(&self.inner.store), &*self.inner.secrets, chat_id)
                .map_err(|e| e.to_string())?;
            Ok((adapter, chat.model, env))
        });
        let (adapter, model, env) = match asked {
            Ok(asked) => asked,
            Err(err) => {
                let _ = tx.try_send(Err(err));
                return rx;
            }
        };
        let prompt = prompt.to_string();
        self.runtime.spawn(async move {
            let answer = crate::ask_agent(&adapter, &prompt, model.as_deref(), &env).await;
            let _ = tx.send(answer).await;
        });
        rx
    }

    /// The Orchestrator's workspace: `dir` as a hidden project (made on first use).
    pub fn orchestrator_project(&self, dir: &Path) -> Result<Project, HubError> {
        std::fs::create_dir_all(dir)
            .map_err(|e| HubError::Invalid(format!("could not create {}: {e}", dir.display())))?;
        let path = dir.to_str().ok_or_else(|| StoreError::NonUnicodePath(dir.to_path_buf()))?;
        Ok(lock(&self.inner.store).hidden_project(path, "Orchestrator")?)
    }

    /// Where per-chat worktrees go (set by the app; tests may leave it unset).
    pub fn worktrees_root(&self) -> Option<PathBuf> {
        lock(&self.inner.worktrees_root).clone()
    }
}

/// Deletes a merged worktree's cargo build folder in the background. Only a
/// folder cargo made (it holds `CACHEDIR.TAG`) is touched.
pub fn drop_build_output(worktree: &std::path::Path) -> bool {
    let target = worktree.join("target");
    if !target.join("CACHEDIR.TAG").is_file() {
        return false;
    }
    std::thread::spawn(move || {
        if let Err(e) = bhippi_git::remove_dir_robust(&target) {
            log_line!("could not delete {}: {e}", target.display());
        }
    });
    true
}

#[cfg(test)]
mod build_output_tests {
    use super::drop_build_output;

    #[test]
    fn only_a_cargo_build_folder_is_deleted() {
        let root = std::env::temp_dir().join(format!("bhippi-drop-{}", std::process::id()));
        let target = root.join("target");
        std::fs::create_dir_all(target.join("debug")).unwrap();
        // A folder named target that cargo did not make stays.
        assert!(!drop_build_output(&root));
        assert!(target.is_dir());
        std::fs::write(target.join("CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55")
            .unwrap();
        assert!(drop_build_output(&root));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while target.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
