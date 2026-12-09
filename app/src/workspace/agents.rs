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
/// (from [`installs_text`]) when its program still exists: so the app knows
/// its agents the moment it opens, before (or without) a fresh detection.
pub fn restore_installs(
    agents: &mut [bhippi_core::AgentInfo],
    saved: &str,
    exists: &dyn Fn(&std::path::Path) -> bool,
) {
    for line in saved.lines() {
        let mut parts = line.split('\t');
        let (Some(id), Some(path)) = (parts.next(), parts.next()) else { continue };
        let version = parts.next().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let path = std::path::PathBuf::from(path);
        if path.as_os_str().is_empty() || !exists(&path) {
            continue;
        }
        if let Some(agent) = agents.iter_mut().find(|a| a.id == id && a.install.is_none()) {
            agent.install = Some(bhippi_protocol::Install { path, version, logged_in: None });
        }
    }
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
        "opencode" => "opencode",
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

    /// "Check again" on a provider's page (after signing in, say): looks for
    /// the CLIs again and asks this one for its models past any cache.
    pub fn check_agent_again(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        // Fresh first: the detection's own (cached) model probe then waits
        // for this one instead of answering with an older list.
        self.refresh_agent_models(agent_id, cx);
        self.redetect_agents(cx);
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
    /// composer's provider panel or the sidebar: the install page, the
    /// update, or else (sign-in, or a CLI that is not working) Settings ›
    /// Providers › that agent, whose Sign in runs the right command in a
    /// terminal. True when it asked for that settings page.
    pub fn open_provider_setup(&mut self, agent_id: &str, cx: &mut Context<Self>) -> bool {
        let installed =
            self.agents.iter().find(|a| a.id == agent_id).is_some_and(|a| a.install.is_some());
        let extras = self.extras.get(agent_id).cloned().unwrap_or_default();
        if !installed {
            if let Some(source) = cli_source(agent_id) {
                cx.open_url(source.install_page);
            }
            return false;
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

    /// Updates a CLI through npm in the background, then detects agents again.
    fn update_agent_cli(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        let id = agent_id.to_string();
        // npm cannot replace a program that is running: updating under a
        // working chat leaves the CLI half-installed (and every chat on it
        // broken). So it waits for the turns to end, and the idle sessions
        // are closed first (each resumes with its chat's next message).
        let mine: Vec<&bhippi_protocol::Chat> =
            self.chats.iter().filter(|c| c.agent_id == id).collect();
        let working = mine
            .iter()
            .filter(|c| {
                matches!(
                    c.status,
                    bhippi_protocol::ChatStatus::Running
                        | bhippi_protocol::ChatStatus::Queued
                        | bhippi_protocol::ChatStatus::Waiting
                )
            })
            .count();
        if working > 0 {
            let name = self.agent_name(&id);
            self.error = Some(update_blocked_message(&name, working).into());
            cx.notify();
            return;
        }
        for chat in mine {
            self.core.close_chat(&chat.id);
        }
        self.extras.entry(id.clone()).or_default().updating = true;
        self.push_composer_state(cx);
        let task = cx.background_spawn({
            let id = id.clone();
            async move {
                // The closed sessions' programs need a moment to exit.
                std::thread::sleep(SESSIONS_EXIT_GRACE);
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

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
        let mut fresh = vec![agent("claude", false), agent("gemini", false)];
        restore_installs(&mut fresh, &saved, &gone);
        assert!(fresh[0].install.is_none(), "the program is gone");
        restore_installs(&mut fresh, &saved, &there);
        let install = fresh[0].install.clone().expect("remembered");
        assert_eq!(install.version.as_deref(), Some("1.0"));
        assert_eq!(install.logged_in, None);
        assert!(fresh[1].install.is_none());
        restore_installs(&mut fresh, "nonsense\n\t\t", &there);
        assert_eq!(detection_summary(&fresh), "agents found: [claude 1.0]; not found: [gemini]");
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
