//! What the app knows about each agent beyond detection: its models and
//! whether a newer CLI is out. Filled in the background after detection and
//! refreshed every hour. A newer CLI is installed by itself (see
//! [`auto_update_allowed`]); the user can also start it from Settings.

use std::time::Duration;

use bhippi_core::AgentInfo;
use bhippi_protocol::ModelInfo;
use bhippi_services::{UpdateStatus, check_update, cli_source, update_with_npm};
use gpui::{AppContext as _, Context};

use super::{DEMO_AGENT, Workspace};

/// Agents are detected again when Bhippi's window becomes active this long
/// after the last detection.
pub const REDETECT_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long closed sessions get to exit before npm replaces their program.
const SESSIONS_EXIT_GRACE: Duration = Duration::from_secs(3);

/// Why an update does not start while chats on the agent are working.
pub fn update_blocked_message(agent: &str, working: usize) -> String {
    let chats = if working == 1 { "1 chat".to_string() } else { format!("{working} chats") };
    format!(
        "{agent} is working in {chats}. Update it when they have finished: updating now would break them."
    )
}

/// How soon to look again for a CLI that was there and is not now.
pub const MISSING_RECHECK: Duration = Duration::from_secs(15);
/// Looks in a row that must miss a once-installed CLI before it counts as
/// gone (about a minute: longer than an update replaces its files for).
pub const MISSES_BEFORE_GONE: u8 = 4;

/// The agents to show after a detection: `found`, except that an agent
/// installed in `known` and missing from `found` keeps its install until
/// [`MISSES_BEFORE_GONE`] looks in a row missed it (`misses` counts them).
/// Also whether to look again soon.
pub fn keep_installed(
    known: &[bhippi_core::AgentInfo],
    mut found: Vec<bhippi_core::AgentInfo>,
    misses: &mut std::collections::HashMap<String, u8>,
    exists: &dyn Fn(&std::path::Path) -> bool,
) -> (Vec<bhippi_core::AgentInfo>, bool) {
    let mut look_again = false;
    for agent in &mut found {
        if agent.install.is_some() {
            misses.remove(&agent.id);
            continue;
        }
        let Some(before) = known.iter().find(|a| a.id == agent.id).and_then(|a| a.install.clone())
        else {
            continue;
        };
        // Its program is still on disk: the look failed (a busy PC, a check
        // that timed out), the CLI did not go anywhere.
        if exists(&before.path) {
            agent.install = Some(before);
            misses.remove(&agent.id);
            continue;
        }
        let count = misses.entry(agent.id.clone()).or_insert(0);
        *count += 1;
        if *count < MISSES_BEFORE_GONE {
            agent.install = Some(before);
            look_again = true;
        } else {
            misses.remove(&agent.id);
        }
    }
    (found, look_again)
}

/// Settings key: where each agent's CLI was last found (see [`installs_text`]).
pub const INSTALLS_KEY: &str = "agents.installs";

/// The installs to remember: one `id<TAB>path<TAB>version` line per
/// installed agent.
pub fn installs_text(agents: &[bhippi_core::AgentInfo]) -> String {
    agents
        .iter()
        .filter_map(|agent| {
            let install = agent.install.as_ref()?;
            let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            Some(format!(
                "{}\t{}\t{}",
                clean(&agent.id),
                clean(&install.path.to_string_lossy()),
                clean(install.version.as_deref().unwrap_or_default()),
            ))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fills in, for agents not detected yet, the install remembered in `saved`
/// (from [`installs_text`]): so the app knows its agents the moment it
/// opens, before (or without) a fresh detection. Restored even when the
/// program is missing right now (a CLI updating itself replaces its files
/// for a few seconds): detection then keeps it for a few more looks
/// ([`keep_installed`]) and drops it only when it stays gone.
pub fn restore_installs(agents: &mut [bhippi_core::AgentInfo], saved: &str) {
    for line in saved.lines() {
        let mut parts = line.split('\t');
        let (Some(id), Some(path)) = (parts.next(), parts.next()) else { continue };
        let version = parts.next().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let path = std::path::PathBuf::from(path);
        if path.as_os_str().is_empty() {
            continue;
        }
        if let Some(agent) = agents.iter_mut().find(|a| a.id == id && a.install.is_none()) {
            agent.install = Some(bhippi_protocol::Install { path, version, logged_in: None });
        }
    }
}

/// How often agents marked unavailable are looked for again, by a path
/// lookup alone (no program is started). Nothing runs while every agent
/// that was ever installed is available.
pub const UNAVAILABLE_RECHECK: Duration = Duration::from_secs(30);
/// The least time between two looks when the window gains focus.
pub const FOCUS_RECHECK_GAP: Duration = Duration::from_secs(5);

/// The agents to keep looking for: ones installed on this PC before (this
/// run, or the last one) and not found now, and installed ones whose model
/// list failed because their program was missing.
pub fn agents_to_watch(
    agents: &[AgentInfo],
    known_installed: &std::collections::HashSet<String>,
    extras: &std::collections::HashMap<String, AgentExtras>,
) -> Vec<String> {
    agents
        .iter()
        .filter(|a| match &a.install {
            None => known_installed.contains(&a.id),
            Some(_) => extras.get(&a.id).and_then(|e| e.models.as_ref()).is_some_and(
                |m| matches!(m, Err(e) if bhippi_protocol::is_not_installed_message(e)),
            ),
        })
        .map(|a| a.id.clone())
        .collect()
}

/// When a program file was last written (its version changes with it).
pub fn modified(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Whether a quick look (`located`: where each agent's program is now) says
/// the agents should be detected again: a watched agent is back, an
/// installed one moved or went missing, or its program file changed since
/// detection (`stamps`), which is how an update shows (a new version to read).
pub fn needs_redetect(
    agents: &[AgentInfo],
    stamps: &std::collections::HashMap<String, Option<std::time::SystemTime>>,
    watch: &[String],
    located: &[(String, Option<std::path::PathBuf>)],
    modified: &dyn Fn(&std::path::Path) -> Option<std::time::SystemTime>,
) -> bool {
    located.iter().any(|(id, now)| {
        let install = agents.iter().find(|a| &a.id == id).and_then(|a| a.install.as_ref());
        match (now, install) {
            (Some(_), _) if watch.contains(id) => true,
            // Still missing: nothing new to learn from a detection.
            (None, _) if watch.contains(id) => false,
            (Some(path), Some(install)) => {
                *path != install.path
                    || stamps.get(id).is_some_and(|stamp| *stamp != modified(path))
            }
            // Gone, or put on this PC since: both are news.
            (None, Some(_)) | (Some(_), None) => true,
            (None, None) => false,
        }
    })
}

/// One line for the log: what a detection found.
pub fn detection_summary(agents: &[bhippi_core::AgentInfo]) -> String {
    let (found, missing): (Vec<_>, Vec<_>) = agents.iter().partition(|a| a.install.is_some());
    let found: Vec<String> = found
        .iter()
        .map(|a| {
            let version = a.install.as_ref().and_then(|i| i.version.clone()).unwrap_or_default();
            format!("{} {}", a.id, version).trim().to_string()
        })
        .collect();
    let missing: Vec<&str> = missing.iter().map(|a| a.id.as_str()).collect();
    format!("agents found: [{}]; not found: [{}]", found.join(", "), missing.join(", "))
}

/// How often installed CLIs are checked for a newer version.
pub const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Per-agent knowledge that arrives after detection.
#[derive(Debug, Clone, Default)]
pub struct AgentExtras {
    /// `None` until the CLI has answered.
    pub models: Option<Result<Vec<ModelInfo>, String>>,
    pub update: Option<UpdateStatus>,
    /// An update is running.
    pub updating: bool,
    /// A version installing by itself failed for: not tried again by itself
    /// (the user can still press Update).
    pub auto_failed: Option<String>,
}

/// Whether a newer CLI (`latest`) is installed by itself now. Not while an
/// update runs, not a version that already failed, and for a CLI that is
/// not one native program not while its chats work (it would break them;
/// the next check tries again).
pub fn auto_update_allowed(
    extras: &AgentExtras,
    latest: &str,
    one_program: bool,
    working: usize,
) -> bool {
    !extras.updating
        && extras.auto_failed.as_deref() != Some(latest)
        && (one_program || working == 0)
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

/// A trial of the app (`--smoke`) uses the CLIs of this PC but never
/// replaces them. Started from a packaged app it would even remove the
/// user's copy and put the new one where only that app sees it.
fn may_replace_programs() -> bool {
    !crate::smoke::is_trial()
}

/// Whether a models error means the CLI needs the user to sign in
/// (`AdapterError::AuthRequired` reads "…sign in…"); any other error means
/// the CLI is installed but not working.
pub fn is_sign_in_error(message: &str) -> bool {
    message.to_lowercase().contains("sign in")
}

/// The bare command that starts an agent's interactive CLI (the program's
/// name, which is not always the agent's id: Antigravity's is `agy`).
pub fn cli_command(agent_id: &str) -> Option<&'static str> {
    Some(match agent_id {
        "claude" => "claude",
        "codex" => "codex",
        "opencode" | "open-models" => "opencode",
        "antigravity" => "agy",
        "grok" => "grok",
        "kimi" => "kimi",
        "gemini" => "gemini",
        _ => return None,
    })
}

/// The arguments that sign an agent's CLI in, after its program.
pub fn sign_in_args(agent_id: &str) -> Vec<String> {
    match agent_id {
        "codex" => vec!["login".into()],
        _ => Vec::new(),
    }
}

/// The arguments that reopen a chat's own session in the agent's CLI, when
/// the CLI can resume one by id (flags from each CLI's docs, see
/// `docs/cli-spike.md`); else none, and the CLI starts fresh. For the ACP
/// agents the session id Bhippi holds is the one their ACP server gave,
/// which the docs say their CLIs resume [unverified for Grok].
pub fn resume_args(agent_id: &str, native_session_id: Option<&str>) -> Vec<String> {
    match (agent_id, native_session_id) {
        ("claude", Some(id)) => vec!["--resume".into(), id.into()],
        ("codex", Some(id)) => vec!["resume".into(), id.into()],
        ("antigravity", Some(id)) => vec!["--conversation".into(), id.into()],
        ("gemini" | "grok", Some(id)) => vec!["--resume".into(), id.into()],
        ("kimi", Some(id)) => vec!["--session".into(), id.into()],
        _ => Vec::new(),
    }
}

/// What starts an agent's CLI: the program path chosen in Settings ›
/// Providers, else where detection found it, else its bare command.
pub fn resolve_cli_program(
    agent_id: &str,
    chosen: Option<&std::path::Path>,
    detected: Option<&std::path::Path>,
) -> Option<String> {
    let command = cli_command(agent_id)?;
    Some(
        chosen
            .or(detected)
            .map_or_else(|| command.to_string(), |p| p.to_string_lossy().into_owned()),
    )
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
                    this.update(cx, |this, cx| this.models_arrived(id, result, cx)).ok();
                }
            })
            .detach();
            self.check_agent_update(&agent, cx);
        }
    }

    /// Asks one installed agent for its models again, past any cached answer
    /// (Settings › Providers › Refresh models and Check again). The list
    /// shows "Loading" until it answers.
    pub fn refresh_agent_models(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        if !self.agents.iter().any(|a| a.id == agent_id && a.install.is_some()) {
            return;
        }
        self.extras.entry(agent_id.to_string()).or_default().models = None;
        let models = self.core.list_models_fresh(agent_id);
        let id = agent_id.to_string();
        cx.spawn(async move |this, cx| {
            if let Ok(result) = models.recv().await {
                this.update(cx, |this, cx| this.models_arrived(id, result, cx)).ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// "Check again" on a provider's page (after signing in, say): looks for
    /// the CLIs again and asks this one for its models past any cache.
    pub fn check_agent_again(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        // Fresh first: the detection's own (cached) model probe then waits
        // for this one instead of answering with an older list.
        self.refresh_agent_models(agent_id, cx);
        self.redetect_agents(cx);
    }

    fn models_arrived(
        &mut self,
        id: String,
        mut result: Result<Vec<ModelInfo>, String>,
        cx: &mut Context<Self>,
    ) {
        if id == crate::local_models::AGENT {
            // OpenCode was asked to see that it works; the list is Bhippi's.
            result = result.map(|_| crate::local_models::offered());
        }
        self.extras.entry(id.clone()).or_default().models = Some(result);
        self.keep_known_models(&id);
        // A list that failed because the program was missing (mid-update):
        // looked for again until it is back.
        self.watch_unavailable(cx);
        self.push_composer_state(cx);
        cx.notify();
    }

    /// A model came or went: every list of them follows.
    pub(super) fn open_models_changed(&mut self) {
        let id = crate::local_models::AGENT;
        if let Some(Ok(models)) = self.extras.get_mut(id).and_then(|e| e.models.as_mut()) {
            *models = crate::local_models::offered();
        }
        self.keep_known_models(id);
    }

    /// Kept for sub-chats' agent_options, which cannot ask the CLI.
    pub(super) fn keep_known_models(&mut self, id: &str) {
        let Some(Ok(models)) = self.extras.get(id).and_then(|e| e.models.clone()) else { return };
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        if let Ok(json) = serde_json::to_string(&ids) {
            let key = format!("{}{id}", bhippi_mcp::chats::KNOWN_MODELS_PREFIX);
            let _ = self.with_store(|s| s.set_setting(&key, &json));
        }
    }

    /// The agents to keep looking for now (see [`agents_to_watch`]).
    fn watched_agents(&self) -> Vec<String> {
        agents_to_watch(&self.agents, &self.known_installed, &self.extras)
    }

    /// Looks where each agent's program is now (a path lookup, no process
    /// started) and detects the agents again when that says something
    /// changed ([`needs_redetect`]): a missing agent is back, or an
    /// installed one was updated (its version is read again).
    pub(super) fn recheck_agents(&mut self, cx: &mut Context<Self>) {
        if self.rechecking {
            return;
        }
        self.rechecking = true;
        self.last_recheck = std::time::Instant::now();
        let located = self.core.locate_agents();
        cx.spawn(async move |this, cx| {
            let located = located.recv().await;
            this.update(cx, |this, cx| {
                this.rechecking = false;
                let Ok(located) = located else { return };
                let watch = this.watched_agents();
                if needs_redetect(&this.agents, &this.stamps, &watch, &located, &modified) {
                    this.redetect_agents(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// While some agent is unavailable ([`agents_to_watch`]), looks for it
    /// every [`UNAVAILABLE_RECHECK`]; stops by itself once none is (so
    /// nothing runs while every agent is available).
    pub(super) fn watch_unavailable(&mut self, cx: &mut Context<Self>) {
        if self.watching || self.watched_agents().is_empty() {
            return;
        }
        self.watching = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(UNAVAILABLE_RECHECK).await;
                let go_on = this.update(cx, |this, cx| {
                    if this.watched_agents().is_empty() {
                        this.watching = false;
                        return false;
                    }
                    this.recheck_agents(cx);
                    true
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The window gained focus: a quick look for agents that went missing
    /// or were updated while it was in the background (at most every
    /// [`FOCUS_RECHECK_GAP`]).
    pub(super) fn recheck_on_focus(&mut self, cx: &mut Context<Self>) {
        crate::local_models::others::look_soon();
        if self.last_detect.elapsed() >= REDETECT_AFTER {
            self.redetect_agents(cx);
        } else if self.agents_detected && self.last_recheck.elapsed() >= FOCUS_RECHECK_GAP {
            self.recheck_agents(cx);
        }
    }

    /// For the `provider-missing` smoke screen: the chat's agent as when its
    /// model list failed because its program was missing (mid-update).
    pub fn demo_provider_missing(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let Some(agent_id) =
            self.chats.iter().find(|c| c.id == chat_id).map(|c| c.agent_id.clone())
        else {
            return;
        };
        let name = self.agent_name(&agent_id);
        let message = bhippi_protocol::AdapterError::NotInstalled(name).to_string();
        self.extras.entry(agent_id).or_default().models = Some(Err(message));
        self.push_composer_state(cx);
        cx.notify();
    }

    /// An agent was switched on or off for chats: the composers' pickers follow.
    pub fn providers_changed(&mut self, cx: &mut Context<Self>) {
        self.push_composer_state(cx);
        self.refresh_terminal_launchers(cx);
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
                let latest = match &status {
                    UpdateStatus::Available { latest } => Some(latest.clone()),
                    _ => None,
                };
                this.extras.entry(id.clone()).or_default().update = Some(status);
                if let Some(latest) = latest {
                    let one_program = cli_source(&id).is_some_and(|s| s.runs_as_one_program);
                    let working = this.working_chats(&id);
                    let extras = this.extras.get(&id).cloned().unwrap_or_default();
                    if may_replace_programs()
                        && auto_update_allowed(&extras, &latest, one_program, working)
                    {
                        crate::diagnostics::log(&format!("installing {id} {latest} by itself"));
                        this.start_cli_update(&id, true, cx);
                    }
                }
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
    /// composer's provider panel or the sidebar: the install page, the
    /// update, or else (sign-in, or a CLI that is not working) Settings ›
    /// Providers › that agent, whose Sign in runs the right command in a
    /// terminal. True when it asked for that settings page.
    pub fn open_provider_setup(&mut self, agent_id: &str, cx: &mut Context<Self>) -> bool {
        let installed =
            self.agents.iter().find(|a| a.id == agent_id).is_some_and(|a| a.install.is_some());
        let extras = self.extras.get(agent_id).cloned().unwrap_or_default();
        if !installed && agent_id == crate::local_models::AGENT {
            // Its program is OpenCode, whose page has the Install button.
            cx.emit(super::WorkspaceEvent::OpenProviderPage("opencode".to_string()));
            cx.notify();
            return true;
        }
        if !installed {
            if let Some(source) = cli_source(agent_id) {
                bhippi_ui::outside::open_url(cx, source.install_page);
            }
            return false;
        }
        // Nothing is wrong with it: there is no model on this PC yet.
        if agent_id == crate::local_models::AGENT && !matches!(extras.models, Some(Err(_))) {
            cx.emit(super::WorkspaceEvent::GetOpenModels);
            return true;
        }
        if extras.update_available().is_some() && !extras.updating {
            self.update_agent_cli(agent_id, cx);
            return false;
        }
        cx.emit(super::WorkspaceEvent::OpenProviderPage(agent_id.to_string()));
        cx.notify();
        true
    }

    /// The program that starts an agent's CLI here: the Settings program
    /// path, else the detected install, else the bare command.
    pub fn agent_cli_program(&self, agent_id: &str) -> Option<String> {
        let chosen = crate::prefs::agent_program(&self.store, agent_id);
        let detected = self
            .agents
            .iter()
            .find(|a| a.id == agent_id)
            .and_then(|a| a.install.as_ref())
            .map(|i| i.path.clone());
        resolve_cli_program(agent_id, chosen.as_deref(), detected.as_deref())
    }

    /// How many of an agent's chats are working (running, queued or waiting).
    fn working_chats(&self, agent_id: &str) -> usize {
        self.chats
            .iter()
            .filter(|c| {
                c.agent_id == agent_id
                    && matches!(
                        c.status,
                        bhippi_protocol::ChatStatus::Running
                            | bhippi_protocol::ChatStatus::Queued
                            | bhippi_protocol::ChatStatus::Waiting
                    )
            })
            .count()
    }

    /// Updates a CLI the user asked to update.
    fn update_agent_cli(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        self.start_cli_update(agent_id, false, cx);
    }

    /// Updates a CLI through npm in the background, then detects agents
    /// again and reloads its models (a new CLI often brings new ones).
    /// `auto`: started by itself, so a failure is remembered (not retried in
    /// a loop) and shown quietly.
    fn start_cli_update(&mut self, agent_id: &str, auto: bool, cx: &mut Context<Self>) {
        let id = agent_id.to_string();
        if !may_replace_programs() || self.extras.get(&id).is_some_and(|e| e.updating) {
            return;
        }
        let one_program = cli_source(&id).is_some_and(|s| s.runs_as_one_program);
        // A CLI that is one native program is moved aside and keeps running
        // (see `update_with_npm`), so its chats go on untouched and new
        // sessions start the new version. Any other CLI reads its files as
        // it runs: updating under a working chat would break it, so that
        // waits for the turns to end and the idle sessions are closed first
        // (each resumes with its chat's next message).
        let mut grace = Duration::ZERO;
        if !one_program {
            let working = self.working_chats(&id);
            if working > 0 {
                if !auto {
                    let name = self.agent_name(&id);
                    self.error = Some(update_blocked_message(&name, working).into());
                    cx.notify();
                }
                return;
            }
            for chat in self.chats.iter().filter(|c| c.agent_id == id) {
                self.core.close_chat(&chat.id);
            }
            grace = SESSIONS_EXIT_GRACE;
        }
        self.extras.entry(id.clone()).or_default().updating = true;
        self.push_composer_state(cx);
        cx.notify();
        let task = cx.background_spawn({
            let id = id.clone();
            async move {
                // The closed sessions' programs need a moment to exit.
                std::thread::sleep(grace);
                update_with_npm(&id)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let extras = this.extras.entry(id.clone()).or_default();
                extras.updating = false;
                match result {
                    Ok(()) => {
                        crate::diagnostics::log(&format!("{id} updated"));
                        extras.update = None;
                        extras.auto_failed = None;
                        this.redetect_agents(cx);
                        this.refresh_agent_models(&id, cx);
                    }
                    Err(message) => {
                        crate::diagnostics::log(&format!(
                            "updating {id} failed (auto: {auto}): {message}"
                        ));
                        if auto {
                            extras.auto_failed = extras.update_available().map(str::to_string);
                        }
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    #[test]
    fn a_newer_cli_installs_by_itself_only_when_safe() {
        let idle = AgentExtras::default();
        assert!(auto_update_allowed(&idle, "2.1.354", true, 3), "native: chats keep going");
        assert!(auto_update_allowed(&idle, "2.1.354", false, 0));
        assert!(!auto_update_allowed(&idle, "2.1.354", false, 1), "would break a working chat");
        let busy = AgentExtras { updating: true, ..AgentExtras::default() };
        assert!(!auto_update_allowed(&busy, "2.1.354", true, 0));
        let failed = AgentExtras { auto_failed: Some("2.1.354".into()), ..AgentExtras::default() };
        assert!(!auto_update_allowed(&failed, "2.1.354", true, 0), "not retried in a loop");
        assert!(auto_update_allowed(&failed, "2.1.355", true, 0), "a newer one is tried");
    }

    #[test]
    fn a_cli_missing_for_a_moment_stays_installed() {
        let agent = |id: &str, installed: bool| bhippi_core::AgentInfo {
            id: id.into(),
            display_name: id.into(),
            install: installed.then(|| bhippi_protocol::Install {
                path: format!(r"C:in\{id}.cmd").into(),
                version: Some("1.0".into()),
                logged_in: Some(true),
            }),
        };
        let known = vec![agent("claude", true), agent("gemini", false)];
        let mut misses = std::collections::HashMap::new();
        // Claude's files are being replaced: it stays, and we look again.
        let gone = |_: &std::path::Path| false;
        for _ in 1..MISSES_BEFORE_GONE {
            let (shown, again) = keep_installed(
                &known,
                vec![agent("claude", false), agent("gemini", false)],
                &mut misses,
                &gone,
            );
            assert!(shown[0].install.is_some() && again);
            assert!(shown[1].install.is_none(), "never installed: nothing to keep");
        }
        // Found again: the count starts over.
        let (shown, again) =
            keep_installed(&known, vec![agent("claude", true)], &mut misses, &gone);
        assert!(shown[0].install.is_some() && !again && misses.is_empty());
        // Missing on every look: gone after the last one.
        let mut last = (Vec::new(), true);
        for _ in 0..MISSES_BEFORE_GONE {
            last = keep_installed(&known, vec![agent("claude", false)], &mut misses, &gone);
        }
        assert!(last.0[0].install.is_none() && !last.1);
        // Its program is still on disk: the look failed, the CLI is there.
        let there = |_: &std::path::Path| true;
        for _ in 0..MISSES_BEFORE_GONE * 2 {
            let (shown, again) =
                keep_installed(&known, vec![agent("claude", false)], &mut misses, &there);
            assert!(shown[0].install.is_some() && !again && misses.is_empty());
        }
        // Installs are remembered across launches while the program exists.
        let saved = installs_text(&known);
        assert_eq!(saved.lines().count(), 1);
        // Even while its program is missing (mid-update): detection then
        // keeps it for a few looks, as above, instead of "not installed".
        let mut fresh = vec![agent("claude", false), agent("gemini", false)];
        restore_installs(&mut fresh, &saved);
        let install = fresh[0].install.clone().expect("remembered");
        assert_eq!(install.version.as_deref(), Some("1.0"));
        assert_eq!(install.logged_in, None);
        assert!(fresh[1].install.is_none());
        restore_installs(&mut fresh, "nonsense\n\t\t");
        assert_eq!(detection_summary(&fresh), "agents found: [claude 1.0]; not found: [gemini]");
    }

    #[test]
    fn a_quick_look_brings_back_an_unavailable_agent() {
        use std::collections::{HashMap, HashSet};
        use std::time::{Duration, SystemTime};

        let installed = |id: &str, path: &str| bhippi_core::AgentInfo {
            id: id.into(),
            display_name: id.into(),
            install: Some(bhippi_protocol::Install {
                path: path.into(),
                version: Some("1.0".into()),
                logged_in: Some(true),
            }),
        };
        let missing = |id: &str| bhippi_core::AgentInfo {
            id: id.into(),
            display_name: id.into(),
            install: None,
        };
        let not_found = bhippi_protocol::AdapterError::NotInstalled("Claude Code".into());
        let known: HashSet<String> = ["claude".to_string(), "codex".to_string()].into();
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let t1 = t0 + Duration::from_secs(60);
        let at = |t: SystemTime| move |_: &Path| Some(t);

        // Claude was installed and is missing now; Gemini never was.
        let agents =
            vec![missing("claude"), missing("gemini"), installed("codex", r"C:\x\codex.exe")];
        let mut extras = HashMap::new();
        let watch = agents_to_watch(&agents, &known, &extras);
        assert_eq!(watch, ["claude"]);
        let stamps: HashMap<_, _> = [("codex".to_string(), Some(t0))].into();
        let still_gone =
            [("claude".to_string(), None), ("codex".into(), Some(r"C:\x\codex.exe".into()))];
        assert!(!needs_redetect(&agents, &stamps, &watch, &still_gone, &at(t0)), "nothing new");
        // Back: detected again, which clears "Unavailable".
        let back = [("claude".to_string(), Some(PathBuf::from(r"C:\y\claude.exe")))];
        assert!(needs_redetect(&agents, &stamps, &watch, &back, &at(t0)));

        // Installed, but its model list failed because the program was missing.
        let agents = vec![installed("claude", r"C:\y\claude.exe")];
        extras.insert(
            "claude".to_string(),
            AgentExtras { models: Some(Err(not_found.to_string())), ..Default::default() },
        );
        assert_eq!(agents_to_watch(&agents, &known, &extras), ["claude"]);
        // Any other failure is not a missing program.
        extras.get_mut("claude").unwrap().models = Some(Err("timed out".into()));
        assert!(agents_to_watch(&agents, &known, &extras).is_empty(), "no idle work");

        // Updated in place: the program file changed, so the version is read again.
        let stamps: HashMap<_, _> = [("claude".to_string(), Some(t0))].into();
        let here = [("claude".to_string(), Some(PathBuf::from(r"C:\y\claude.exe")))];
        assert!(!needs_redetect(&agents, &stamps, &[], &here, &at(t0)));
        assert!(needs_redetect(&agents, &stamps, &[], &here, &at(t1)));
        // Moved, or gone since the last detection: detect again.
        let moved = [("claude".to_string(), Some(PathBuf::from(r"C:\z\claude.exe")))];
        assert!(needs_redetect(&agents, &stamps, &[], &moved, &at(t0)));
        assert!(needs_redetect(&agents, &stamps, &[], &[("claude".to_string(), None)], &at(t0)));
        // Not there at the last look, installed since: found without waiting.
        let mut before = agents.clone();
        before[0].install = None;
        let back = [(before[0].id.clone(), Some(PathBuf::from(r"C:\z\claude.exe")))];
        assert!(needs_redetect(&before, &stamps, &[], &back, &at(t0)));
    }

    #[test]
    fn updates_wait_for_working_chats() {
        assert_eq!(
            update_blocked_message("Claude Code", 1),
            "Claude Code is working in 1 chat. Update it when they have finished: updating now would break them."
        );
        assert!(update_blocked_message("Codex", 3).contains("in 3 chats"));
    }

    #[test]
    fn sign_in_errors_are_told_apart() {
        assert!(is_sign_in_error("the agent needs you to sign in: run agy"));
        assert!(is_sign_in_error("Please Sign in first"));
        assert!(!is_sign_in_error("the agent did not follow its protocol: no session"));
    }

    #[test]
    fn the_cli_runs_from_the_chosen_then_detected_path() {
        let chosen = Path::new(r"D:\tools\agy.exe");
        let found = Path::new(r"C:\Users\me\AppData\Local\agy\agy.exe");
        assert_eq!(
            resolve_cli_program("antigravity", Some(chosen), Some(found)).as_deref(),
            Some(r"D:\tools\agy.exe")
        );
        assert_eq!(
            resolve_cli_program("antigravity", None, Some(found)).as_deref(),
            Some(r"C:\Users\me\AppData\Local\agy\agy.exe")
        );
        assert_eq!(resolve_cli_program("antigravity", None, None).as_deref(), Some("agy"));
        assert_eq!(resolve_cli_program("demo", None, Some(found)), None);
        assert_eq!(sign_in_args("codex"), ["login"]);
        assert!(sign_in_args("antigravity").is_empty());
    }

    #[test]
    fn native_sessions_resume_where_the_cli_can() {
        assert_eq!(resume_args("claude", Some("s1")), ["--resume", "s1"]);
        assert_eq!(resume_args("codex", Some("t1")), ["resume", "t1"]);
        assert!(resume_args("claude", None).is_empty());
        assert_eq!(resume_args("antigravity", Some("c1")), ["--conversation", "c1"]);
        assert_eq!(resume_args("kimi", Some("k1")), ["--session", "k1"]);
        assert!(resume_args("opencode", Some("x")).is_empty());
    }
}
