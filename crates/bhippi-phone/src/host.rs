//! What the phone server asks of Bhippi, behind [`PhoneHost`], and the real
//! one on the core's [`ChatHub`] (the same calls the app, the Orchestrator's
//! tools and the bubble use).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bhippi_core::orchestrator::OrchestratorSettings;
use bhippi_core::{ChatHub, CoreUpdate, NewChat, Placement};
use bhippi_protocol::{
    AgentEvent, ApprovalDecision, Chat, ChatOrigin, ChatStatus, PermissionMode, PlanDecision,
    QuestionAnswer,
};

use crate::picker::{Pick, PickerInput};
use crate::viewport::{FrameTap, ViewInput};
use crate::views::{self, AvatarRef, Home, ProjectSummary, ProjectView};

/// A chat and its log, for [`crate::live::LiveChat`].
#[derive(Debug, Clone)]
pub struct ChatLog {
    pub chat: Chat,
    /// The project's name as shown ("Orchestrator" for its own).
    pub project: String,
    /// The agent's display name.
    pub agent: String,
    pub orchestrator: bool,
    /// What its transcript is made of (rewound parts left out).
    pub events: Vec<AgentEvent>,
    /// The newest stored event's number.
    pub seq: i64,
    /// The chat has older events than `events` begin with (only the newest
    /// turns are read: a long chat has hundreds of thousands of events).
    pub earlier: bool,
}

/// What only the app's window knows: the model picker's providers, their
/// usage, and the Game pane. Called from the server's threads.
pub trait PhoneApp: Send + Sync {
    fn picker(&self, chat: &str) -> Result<PickerInput, String>;
    /// Exactly what picking it in the chat's composer does.
    fn choose(&self, chat: &str, pick: &Pick) -> Result<(), String>;
    /// Stars or unstars a model.
    fn favorite(&self, agent: &str, model: &str) -> Result<(), String>;
    /// Where the Game pane's pictures come in while [`Self::watched`].
    fn viewport(&self) -> Arc<FrameTap>;
    /// The first phone started watching the viewport, or the last one stopped.
    fn watched(&self, on: bool);
    fn view(&self, input: ViewInput);
}

pub trait PhoneHost: Send + Sync {
    fn home(&self) -> Home;
    fn project(&self, id: &str) -> Option<ProjectView>;
    /// The chat with its newest `turns` messages of the user and what came
    /// after them.
    fn log(&self, id: &str, turns: usize) -> Option<ChatLog>;
    /// The same without the events, which is quick.
    fn head(&self, id: &str) -> Option<ChatLog>;
    /// Chats working and waiting for the user, in all projects.
    fn counts(&self) -> (usize, usize);
    /// The picture behind an avatar's name in the lists, as a `data:` URL.
    fn avatar(&self, name: &str) -> Option<String>;
    /// Hears every update of the core (for the lists' live lines).
    fn note(&self, _: &CoreUpdate) {}
    fn app(&self) -> Option<Arc<dyn PhoneApp>> {
        None
    }
    fn send(&self, chat: &str, text: &str) -> Result<(), String>;
    fn stop(&self, chat: &str);
    fn approve(&self, chat: &str, id: &str, decision: ApprovalDecision);
    fn answer(&self, chat: &str, id: &str, answers: Option<Vec<QuestionAnswer>>);
    fn decide_plan(&self, chat: &str, id: &str, decision: PlanDecision);
    /// A tap on a live widget card: applies `command` if the widget is
    /// still at `revision` (docs/chat-widgets-plan.md).
    fn widget(
        &self,
        _chat: &str,
        _id: &str,
        _revision: i64,
        _command: &bhippi_protocol::widgets::WidgetCommand,
    ) -> Result<(), String> {
        Err("Widgets are not available here.".into())
    }
    /// The Orchestrator's current run (made like the bubble makes it).
    fn orchestrator(&self) -> Result<String, String>;
    fn status(&self, chat: &str) -> Option<ChatStatus>;
    fn last_reply(&self, chat: &str) -> Option<String>;
}

/// Told the Orchestrator run's chat id after the phone made it.
type OnOrchestrator = Arc<dyn Fn(&str) + Send + Sync>;

/// The host on the core.
pub struct CoreHost {
    hub: ChatHub,
    orchestrator_dir: PathBuf,
    pc_name: String,
    /// Called after the phone made the Orchestrator's run, so the app's
    /// bubble shows the same run.
    on_orchestrator: Option<OnOrchestrator>,
    app: Option<Arc<dyn PhoneApp>>,
    lines: Mutex<Lines>,
    avatars: Mutex<HashMap<String, AvatarRef>>,
}

/// The lists' second lines, so a list never reads whole logs twice.
#[derive(Default)]
struct Lines {
    /// What working chats do right now, as told by [`PhoneHost::note`].
    live: HashMap<String, String>,
    /// The last reply's line of the others, good until the chat changes.
    settled: HashMap<String, (i64, ChatStatus, Option<String>)>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_working(status: ChatStatus) -> bool {
    matches!(status, ChatStatus::Running | ChatStatus::Queued)
}

impl CoreHost {
    pub fn new(hub: ChatHub, orchestrator_dir: PathBuf, pc_name: String) -> Self {
        Self {
            hub,
            orchestrator_dir,
            pc_name,
            on_orchestrator: None,
            app: None,
            lines: Mutex::default(),
            avatars: Mutex::default(),
        }
    }

    pub fn on_orchestrator(mut self, f: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.on_orchestrator = Some(Arc::new(f));
        self
    }

    /// The app behind the picker and the viewport.
    pub fn with_app(mut self, app: Arc<dyn PhoneApp>) -> Self {
        self.app = Some(app);
        self
    }

    /// A chat's second line in a list.
    fn line(&self, chat: &Chat) -> Option<String> {
        if chat.status == ChatStatus::Waiting {
            return views::row_line(chat, &[]);
        }
        {
            let lines = lock(&self.lines);
            if is_working(chat.status) {
                if let Some(line) = lines.live.get(&chat.id) {
                    return Some(line.clone());
                }
            } else if let Some((at, status, line)) = lines.settled.get(&chat.id)
                && (*at, *status) == (chat.updated_at, chat.status)
            {
                return line.clone();
            }
        }
        let events = self.hub.with_store(|s| s.recent_events(&chat.id, 500)).unwrap_or_default();
        let line = views::row_line(chat, &events);
        let mut lines = lock(&self.lines);
        if is_working(chat.status) {
            if let Some(line) = &line {
                lines.live.insert(chat.id.clone(), line.clone());
            }
        } else {
            let kept = (chat.updated_at, chat.status, line.clone());
            lines.settled.insert(chat.id.clone(), kept);
        }
        line
    }

    /// The avatar's name; its picture goes to a phone that lacks it.
    fn avatar_name(&self, saved: Option<&str>, path: &str) -> String {
        let avatar = AvatarRef::of(saved, path);
        let name = avatar.name();
        lock(&self.avatars).entry(name.clone()).or_insert(avatar);
        name
    }

    fn described(&self, chat: Chat, events: Vec<AgentEvent>, seq: i64) -> Option<ChatLog> {
        let orchestrator =
            self.orchestrator_project_id().as_deref() == Some(chat.project_id.as_str());
        let project = if orchestrator {
            "Orchestrator".to_string()
        } else {
            self.hub.project(&chat.project_id).ok()?.name
        };
        let agent = self.hub.agent_name(&chat.agent_id);
        Some(ChatLog { chat, project, agent, orchestrator, events, seq, earlier: false })
    }

    /// The projects the app lists (not the Orchestrator's own).
    fn shown_projects(store: &bhippi_store::Store) -> Vec<bhippi_protocol::Project> {
        let mut projects = store.list_projects().unwrap_or_default();
        projects.retain(|p| !store.is_hidden_project(&p.id).unwrap_or(false));
        projects
    }

    fn orchestrator_project_id(&self) -> Option<String> {
        self.hub.orchestrator_project(&self.orchestrator_dir).ok().map(|p| p.id)
    }

    fn latest_orchestrator_chat(&self) -> Option<bhippi_protocol::Chat> {
        let project = self.orchestrator_project_id()?;
        self.hub
            .with_store(|s| s.chats_in_project(&project))
            .ok()?
            .into_iter()
            .filter(|c| !c.archived)
            .max_by_key(|c| c.created_at)
    }
}

impl PhoneHost for CoreHost {
    fn home(&self) -> Home {
        let orchestrator_project = self.orchestrator_project_id();
        let (projects, chats, avatars) = self.hub.with_store(|s| {
            let projects = Self::shown_projects(s);
            let chats = s.list_chats().unwrap_or_default();
            let avatars = s.project_avatars().unwrap_or_default();
            (projects, chats, avatars)
        });
        let mut summaries: Vec<ProjectSummary> = projects
            .iter()
            .map(|p| {
                let mine: Vec<_> =
                    chats.iter().filter(|c| c.project_id == p.id && !c.archived).collect();
                let saved = avatars.iter().find(|(id, _)| *id == p.id).map(|(_, a)| a.as_str());
                ProjectSummary {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    avatar: self.avatar_name(saved, &p.path),
                    running: mine
                        .iter()
                        .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
                        .count(),
                    waiting: mine.iter().filter(|c| c.status == ChatStatus::Waiting).count(),
                    chats: mine.len(),
                    updated_at: mine.iter().map(|c| c.updated_at).max().unwrap_or(p.created_at),
                }
            })
            .collect();
        // Working projects first, then the most recently active.
        summaries.sort_by_key(|p| {
            (std::cmp::Reverse(p.running + p.waiting > 0), std::cmp::Reverse(p.updated_at))
        });
        let orchestrator = orchestrator_project
            .and_then(|_| self.latest_orchestrator_chat())
            .map(|c| views::chat_row(&c, &self.hub.agent_name(&c.agent_id), 0, self.line(&c)));
        Home {
            pc: self.pc_name.clone(),
            running: summaries.iter().map(|p| p.running).sum(),
            waiting: summaries.iter().map(|p| p.waiting).sum(),
            projects: summaries,
            orchestrator,
        }
    }

    fn project(&self, id: &str) -> Option<ProjectView> {
        let project = self.hub.project(id).ok()?;
        let (chats, saved) = self.hub.with_store(|s| {
            (s.chats_in_project(id).unwrap_or_default(), s.project_avatar(id).ok().flatten())
        });
        let chats: Vec<_> = chats.into_iter().filter(|c| !c.archived).collect();
        let rows = views::tree_order(&chats)
            .into_iter()
            .map(|(depth, chat)| {
                let agent = self.hub.agent_name(&chat.agent_id);
                views::chat_row(chat, &agent, depth, self.line(chat))
            })
            .collect();
        Some(ProjectView {
            id: project.id,
            name: project.name,
            avatar: self.avatar_name(saved.as_deref(), &project.path),
            path: project.path,
            chats: rows,
        })
    }

    fn log(&self, id: &str, turns: usize) -> Option<ChatLog> {
        let chat = self.hub.chat(id).ok()?;
        let (events, seq, earlier) = self.hub.with_store(|s| {
            let (from, earlier) =
                s.earlier_start(id, i64::MAX, turns).ok().flatten().unwrap_or((0, false));
            // Together, so the number is the last of these events.
            (
                s.list_events_timed_from(id, from).unwrap_or_default(),
                s.last_event_seq(id).unwrap_or_default(),
                earlier,
            )
        });
        let events = events.into_iter().map(|(event, _)| event).collect::<Vec<_>>();
        let mut log = self.described(chat, bhippi_protocol::visible_events(events), seq)?;
        log.earlier = earlier;
        Some(log)
    }

    fn head(&self, id: &str) -> Option<ChatLog> {
        self.described(self.hub.chat(id).ok()?, Vec::new(), 0)
    }

    fn counts(&self) -> (usize, usize) {
        let (projects, chats) =
            self.hub.with_store(|s| (Self::shown_projects(s), s.list_chats().unwrap_or_default()));
        let mine = |c: &&Chat| !c.archived && projects.iter().any(|p| p.id == c.project_id);
        let count = |f: &dyn Fn(ChatStatus) -> bool| {
            chats.iter().filter(mine).filter(|c| f(c.status)).count()
        };
        (count(&is_working), count(&|s| s == ChatStatus::Waiting))
    }

    fn avatar(&self, name: &str) -> Option<String> {
        let avatar = lock(&self.avatars).get(name).cloned()?;
        avatar.url()
    }

    fn note(&self, update: &CoreUpdate) {
        let line = match &update.event {
            AgentEvent::Activity { text: Some(text) } if !text.trim().is_empty() => {
                bhippi_ui::steps::one_line(text, 100)
            }
            AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
                views::working_line(tool_call_id, *kind, title, input.as_deref())
            }
            AgentEvent::Status { status } if !is_working(*status) => {
                lock(&self.lines).live.remove(&update.chat_id);
                return;
            }
            _ => return,
        };
        lock(&self.lines).live.insert(update.chat_id.clone(), line);
    }

    fn app(&self) -> Option<Arc<dyn PhoneApp>> {
        self.app.clone()
    }

    fn send(&self, chat: &str, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Nothing to send.".into());
        }
        if text.len() > 100_000 {
            return Err("That message is too long.".into());
        }
        self.hub.send(chat, text).map_err(|e| e.to_string())
    }

    fn stop(&self, chat: &str) {
        self.hub.interrupt(chat);
    }

    fn approve(&self, chat: &str, id: &str, decision: ApprovalDecision) {
        self.hub.approve(chat, id.to_string(), decision);
    }

    fn answer(&self, chat: &str, id: &str, answers: Option<Vec<QuestionAnswer>>) {
        self.hub.answer_question(chat, id.to_string(), answers);
    }

    fn decide_plan(&self, chat: &str, id: &str, decision: PlanDecision) {
        self.hub.decide_plan(chat, id.to_string(), decision);
    }

    fn widget(
        &self,
        chat: &str,
        id: &str,
        revision: i64,
        command: &bhippi_protocol::widgets::WidgetCommand,
    ) -> Result<(), String> {
        self.hub.widget_command(chat, id, command, Some(revision)).map(drop)
    }

    fn orchestrator(&self) -> Result<String, String> {
        if let Some(chat) = self.latest_orchestrator_chat() {
            return Ok(chat.id);
        }
        let project =
            self.hub.orchestrator_project(&self.orchestrator_dir).map_err(|e| e.to_string())?;
        let (settings, off, default) = self.hub.with_store(|s| {
            let default = s.get_setting("default_agent").ok().flatten();
            (OrchestratorSettings::load(s), bhippi_core::providers::off(s), default)
        });
        let agent = bhippi_core::providers::pick_agent(
            &settings.agent,
            &[default.as_deref().unwrap_or(""), bhippi_core::orchestrator::DEFAULT_AGENT],
            &self.hub.agent_ids(),
            &off,
        );
        let model = if agent == settings.agent { settings.model } else { None };
        let chat = self
            .hub
            .create_chat(NewChat {
                project_id: project.id,
                agent_id: agent,
                model,
                effort: None,
                mode: PermissionMode::Auto,
                origin: ChatOrigin::User,
                parent_chat_id: None,
                placement: Placement::Shared,
            })
            .map_err(|e| e.to_string())?;
        if let Some(f) = &self.on_orchestrator {
            f(&chat.id);
        }
        Ok(chat.id)
    }

    fn status(&self, chat: &str) -> Option<ChatStatus> {
        self.hub.status(chat).ok()
    }

    fn last_reply(&self, chat: &str) -> Option<String> {
        self.hub.last_reply(chat).ok().flatten()
    }
}
