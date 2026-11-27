//! What the app knows about each agent beyond detection: its models and
//! whether a newer CLI is out. Filled in the background after detection and
//! refreshed every few hours; updating a CLI is only ever started by the user.

use std::time::Duration;

use bhippi_core::AgentInfo;
use bhippi_protocol::ModelInfo;
use bhippi_services::{UpdateStatus, check_update, cli_source, update_with_npm};
use gpui::{AppContext as _, Context};

use super::{DEMO_AGENT, Workspace};

/// Agents are detected again when Bhippi's window becomes active this long
/// after the last detection.
pub const REDETECT_AFTER: Duration = Duration::from_secs(5 * 60);

/// How often installed CLIs are checked for a newer version.
pub const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// Per-agent knowledge that arrives after detection.
#[derive(Debug, Clone, Default)]
pub struct AgentExtras {
    /// `None` until the CLI has answered.
    pub models: Option<Result<Vec<ModelInfo>, String>>,
    pub update: Option<UpdateStatus>,
    /// An update the user started is running.
    pub updating: bool,
}

impl AgentExtras {
    pub fn update_available(&self) -> Option<&str> {
        match &self.update {
            Some(UpdateStatus::Available { latest }) => Some(latest),
            _ => None,
        }
    }
}

fn offline() -> bool {
    std::env::var_os("BHIPPI_OFFLINE").is_some()
}

impl Workspace {
    /// After detection: ask every installed agent for its models and check
    /// for a newer CLI. Runs in the background; results arrive one by one.
    pub(super) fn refresh_agent_extras(&mut self, cx: &mut Context<Self>) {
        let installed: Vec<AgentInfo> =
            self.agents.iter().filter(|a| a.install.is_some()).cloned().collect();
        for agent in installed {
            let models = self.core.list_models(&agent.id);
            let id = agent.id.clone();
            cx.spawn(async move |this, cx| {
                if let Ok(result) = models.recv().await {
                    this.update(cx, |this, cx| {
                        this.extras.entry(id).or_default().models = Some(result);
                        this.push_composer_state(cx);
                        cx.notify();
                    })
                    .ok();
                }
            })
            .detach();
            self.check_agent_update(&agent, cx);
        }
    }

    /// Asks one installed agent for its models again (Settings › Providers ›
    /// Refresh models). The list shows "Loading" until it answers.
    pub fn refresh_agent_models(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        if !self.agents.iter().any(|a| a.id == agent_id && a.install.is_some()) {
            return;
        }
        self.extras.entry(agent_id.to_string()).or_default().models = None;
        let models = self.core.list_models(agent_id);
        let id = agent_id.to_string();
        cx.spawn(async move |this, cx| {
            if let Ok(result) = models.recv().await {
                this.update(cx, |this, cx| {
                    this.extras.entry(id).or_default().models = Some(result);
                    this.push_composer_state(cx);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// An agent was switched on or off for chats: the composers' pickers follow.
    pub fn providers_changed(&mut self, cx: &mut Context<Self>) {
        self.push_composer_state(cx);
        cx.notify();
    }

    fn check_agent_update(&mut self, agent: &AgentInfo, cx: &mut Context<Self>) {
        let version = agent.install.as_ref().and_then(|i| i.version.clone());
        let (Some(version), false) = (version, offline() || agent.id == DEMO_AGENT) else {
            return;
        };
        let id = agent.id.clone();
        let task = cx.background_spawn({
            let id = id.clone();
            async move { check_update(&id, &version) }
        });
        cx.spawn(async move |this, cx| {
            let status = task.await;
            this.update(cx, |this, cx| {
                this.extras.entry(id).or_default().update = Some(status);
                this.push_composer_state(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Re-checks every installed CLI for updates every [`UPDATE_CHECK_INTERVAL`].
    pub(super) fn start_update_checks(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(UPDATE_CHECK_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    let installed: Vec<AgentInfo> =
                        this.agents.iter().filter(|a| a.install.is_some()).cloned().collect();
                    for agent in installed {
                        this.check_agent_update(&agent, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// What "Install", "Sign in" or "Update" does for an agent, from the
    /// composer's provider panel or the sidebar.
    pub fn open_provider_setup(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        let installed =
            self.agents.iter().find(|a| a.id == agent_id).is_some_and(|a| a.install.is_some());
        let extras = self.extras.get(agent_id).cloned().unwrap_or_default();
        if !installed {
            if let Some(source) = cli_source(agent_id) {
                cx.open_url(source.install_page);
            }
            return;
        }
        if extras.update_available().is_some() && !extras.updating {
            self.update_agent_cli(agent_id, cx);
            return;
        }
        let command = match agent_id {
            "claude" => "claude",
            "codex" => "codex login",
            other => other,
        };
        self.error = Some(
            format!("Sign in to {agent_id} in a terminal by running `{command}`, then come back.")
                .into(),
        );
        cx.notify();
    }

    /// Updates a CLI through npm in the background, then detects agents again.
    fn update_agent_cli(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        let id = agent_id.to_string();
        self.extras.entry(id.clone()).or_default().updating = true;
        self.push_composer_state(cx);
        let task = cx.background_spawn({
            let id = id.clone();
            async move { update_with_npm(&id) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let extras = this.extras.entry(id.clone()).or_default();
                extras.updating = false;
                match result {
                    Ok(()) => {
                        extras.update = None;
                        this.redetect_agents(cx);
                    }
                    Err(message) => {
                        this.error = Some(format!("Updating {id} failed: {message}").into());
                    }
                }
                this.push_composer_state(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Detects agents again (after an update or install) and refreshes everything.
    pub fn redetect_agents(&mut self, cx: &mut Context<Self>) {
        self.last_detect = std::time::Instant::now();
        let detection = self.core.detect_agents();
        cx.spawn(async move |this, cx| {
            if let Ok(agents) = detection.recv().await {
                this.update(cx, |this, cx| this.on_agents_detected(agents, cx)).ok();
            }
        })
        .detach();
    }
}
