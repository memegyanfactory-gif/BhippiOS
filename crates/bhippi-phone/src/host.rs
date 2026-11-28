//! What the phone server asks of Bhippi, behind [`PhoneHost`], and the real
//! one on the core's [`ChatHub`] (the same calls the app, the Orchestrator's
//! tools and the bubble use).

use std::path::PathBuf;
use std::sync::Arc;

use bhippi_core::orchestrator::OrchestratorSettings;
use bhippi_core::{ChatHub, NewChat, Placement};
use bhippi_protocol::{
    ApprovalDecision, ChatOrigin, ChatStatus, PermissionMode, PlanDecision, QuestionAnswer,
};

use crate::views::{self, ChatView, Home, ProjectSummary, ProjectView};

pub trait PhoneHost: Send + Sync {
    fn home(&self) -> Home;
    fn project(&self, id: &str) -> Option<ProjectView>;
    fn chat(&self, id: &str, limit: usize) -> Option<ChatView>;
    fn send(&self, chat: &str, text: &str) -> Result<(), String>;
    fn stop(&self, chat: &str);
    fn approve(&self, chat: &str, id: &str, decision: ApprovalDecision);
    fn answer(&self, chat: &str, id: &str, answers: Option<Vec<QuestionAnswer>>);
    fn decide_plan(&self, chat: &str, id: &str, decision: PlanDecision);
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
}

impl CoreHost {
    pub fn new(hub: ChatHub, orchestrator_dir: PathBuf, pc_name: String) -> Self {
        Self { hub, orchestrator_dir, pc_name, on_orchestrator: None }
    }

    pub fn on_orchestrator(mut self, f: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.on_orchestrator = Some(Arc::new(f));
        self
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
            let projects = s.list_projects().unwrap_or_default();
            let hidden: Vec<String> = projects
                .iter()
                .filter(|p| s.is_hidden_project(&p.id).unwrap_or(false))
                .map(|p| p.id.clone())
                .collect();
            let projects: Vec<_> =
                projects.into_iter().filter(|p| !hidden.contains(&p.id)).collect();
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
                    avatar: views::avatar_url(saved, &p.path),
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
        let orchestrator =
            orchestrator_project.and_then(|_| self.latest_orchestrator_chat()).map(|c| {
                let events = self.hub.with_store(|s| s.list_events(&c.id)).unwrap_or_default();
                views::chat_row(&c, &self.hub.agent_name(&c.agent_id), 0, &events)
            });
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
                // Only working chats need their log for the live line, and
                // the last reply for the others is one query either way.
                let events = self.hub.with_store(|s| s.list_events(&chat.id)).unwrap_or_default();
                views::chat_row(chat, &self.hub.agent_name(&chat.agent_id), depth, &events)
            })
            .collect();
        Some(ProjectView {
            id: project.id,
            name: project.name,
            avatar: views::avatar_url(saved.as_deref(), &project.path),
            path: project.path,
            chats: rows,
        })
    }

    fn chat(&self, id: &str, limit: usize) -> Option<ChatView> {
        let chat = self.hub.chat(id).ok()?;
        let project = self.hub.project(&chat.project_id).ok()?;
        let events = self.hub.with_store(|s| s.list_events(id)).ok()?;
        let orchestrator =
            self.orchestrator_project_id().as_deref() == Some(chat.project_id.as_str());
        let project_name = if orchestrator { "Orchestrator".to_string() } else { project.name };
        Some(views::chat_view(
            &chat,
            &project_name,
            &self.hub.agent_name(&chat.agent_id),
            &events,
            limit,
            orchestrator,
        ))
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
