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
use crate::orchestrator::{Budget, OrchestratorSettings, usage_cost};
use crate::{ChatCommand, ChatSettings, ChatTarget, Inner, chat_cwd, lock, prepare_worktree};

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

    pub fn chat(&self, chat_id: &str) -> Result<Chat, HubError> {
        lock(&self.inner.store).chat(chat_id)?.ok_or_else(|| HubError::UnknownChat(chat_id.into()))
    }

    pub fn project(&self, project_id: &str) -> Result<Project, HubError> {
        lock(&self.inner.store)
            .project(project_id)?
            .ok_or_else(|| HubError::UnknownProject(project_id.into()))
    }

    /// Tells the UI to catch up.
    pub fn notify(&self, notice: HubNotice) {
        let _ = self.inner.notices.0.try_send(notice);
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
            store.set_chat_settings(
                &chat.id,
                &new.agent_id,
                new.model.as_deref(),
                new.effort.as_deref(),
                new.mode,
            )?;
            store.set_chat_origin(&chat.id, new.origin, new.parent_chat_id.as_deref())?;
            if let Placement::SameAs(source) = &new.placement {
                store.share_workspace(&chat.id, source)?;
            }
            chat
        };
        if new.placement == Placement::Auto {
            let others = lock(&self.inner.store).count_active_chats_in_project(&project.id)?;
            let root = lock(&self.inner.worktrees_root).clone();
            if let Some(root) = root
                && others > 1
                && bhippi_git::is_repo(Path::new(&project.path))
                && let Err(err) = prepare_worktree(&self.inner.store, &chat, &project, &root)
            {
                // The chat still works, in the shared project folder.
                eprintln!("chat {} shares the project folder: {err}", chat.planet_name);
            }
        }
        self.notify(HubNotice::ChatsChanged);
        self.chat(&chat.id)
    }

    /// Sends a message to a chat's agent in the chat's own folder, with its
    /// saved settings, starting the agent when needed.
    pub fn send(&self, chat_id: &str, text: &str) -> Result<(), HubError> {
        let chat = self.chat(chat_id)?;
        if chat.archived {
            return Err(HubError::Invalid(format!("{} is archived", chat.planet_name)));
        }
        let project = self.project(&chat.project_id)?;
        let cwd = chat_cwd(&self.inner.store, chat_id, &project)
            .map_err(|e| HubError::Invalid(e.to_string()))?;
        let target = ChatTarget {
            chat_id: chat.id.clone(),
            agent_id: chat.agent_id.clone(),
            cwd,
            settings: ChatSettings { model: chat.model, effort: chat.effort, mode: chat.mode },
        };
        crate::dispatch(
            &self.inner,
            &self.runtime,
            target.clone(),
            ChatCommand::Send(text.to_string(), target),
        );
        Ok(())
    }

    /// Stops the chat's current turn (see [`crate::Core::interrupt`]).
    pub fn interrupt(&self, chat_id: &str) {
        let sender = lock(&self.inner.chats).get(chat_id).cloned();
        if let Some(sender) = sender {
            let _ = sender.try_send(ChatCommand::Interrupt);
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

    /// Chats that are running, queued or waiting for the user, newest first.
    pub fn active_chats(&self) -> Result<Vec<Chat>, HubError> {
        let mut chats = lock(&self.inner.store).list_chats()?;
        chats.retain(|c| {
            matches!(c.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
        });
        chats.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
        Ok(chats)
    }

    /// What the chats an Orchestrator run (`lead_chat_id`) started have cost
    /// so far, in US dollars, from their usage events.
    pub fn run_spent(&self, lead_chat_id: &str) -> f64 {
        let store = lock(&self.inner.store);
        let children = store.children(lead_chat_id, ChatOrigin::Orchestrator).unwrap_or_default();
        children
            .iter()
            .map(|id| usage_cost(&store.events_of_type(id, "usage").unwrap_or_default()))
            .sum()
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
        let events = lock(&self.inner.store).list_events(chat_id)?;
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
        let events = lock(&self.inner.store).list_events(chat_id)?;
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
        self.send(&chat.id, brief)?;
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
