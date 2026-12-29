//! A generic Agent Client Protocol (ACP, protocol version 1) client adapter.
//!
//! Any CLI that runs as an ACP agent over stdio (`opencode acp`, `agy acp`,
//! `grok agent stdio`, `kimi acp`, `gemini --acp`, ...) is driven through
//! [`AcpAdapter`]; only the [`AcpAgentConfig`] differs.
//!
//! Behaviour worth knowing when wiring it in:
//! - `start` returns after `initialize` and `session/new` (or `session/load`)
//!   succeeded; the first event is always `SessionReady`.
//! - History an agent replays on `session/load` is not re-emitted.
//! - The client advertises no `fs` or `terminal` capabilities; agent requests
//!   for them get a JSON-RPC "method not found" error.
//! - `PermissionMode::FullAuto` (and `AutoEdit`, for edit tools) answer
//!   permission requests without asking, on top of any agent mode.
//! - `StartOptions::reasoning_effort` is set through the session's
//!   `thought_level` config option (`session/set_config_option`); agents
//!   without one ignore it.
//! - `models()` creates a session (no prompt) to read its models (the
//!   `model` config option, or the older `models.availableModels`); ACP has
//!   no other way to list models. The answer is cached per program path,
//!   version and env for the life of the process (see `cache`);
//!   `refresh_models` asks again.
//! - Agents that offer a cached-token auth method (Grok Build's
//!   `cached_token`) get `authenticate` before `session/new`. A startup that
//!   fails because the agent wants a sign-in is `AdapterError::AuthRequired`;
//!   any other startup failure is `AdapterError::Protocol` naming the agent
//!   and the step that failed.
//! - Our MCP servers are HTTP; agents that do not advertise
//!   `mcpCapabilities.http` get none, with a non-fatal `Error` saying so.

mod cache;
mod map;
mod session;
pub(crate) mod wire;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, Install, ModelInfo, SessionHandle,
    StartOptions,
};

use crate::locate::{self, Launch};
use crate::process;
use session::{Session, Setup, Transport};

/// How long `initialize` plus `session/new` may take together.
pub const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// Works out more environment for an agent.
pub type EnvNow = fn() -> Vec<(String, String)>;

/// How to launch one ACP agent.
#[derive(Debug, Clone)]
pub struct AcpAgentConfig {
    /// Stable adapter id stored with each chat, e.g. `"opencode"`.
    pub id: String,
    pub display_name: String,
    /// Program name (looked up on `PATH`, honouring `PATHEXT` on Windows) or path.
    pub command: String,
    pub args: Vec<String>,
    /// Applied before [`StartOptions::env`], which wins on conflicts.
    pub env: Vec<(String, String)>,
    /// More environment, worked out at every start (it may block: it runs off
    /// the async threads). Wins over `env`; [`StartOptions::env`] wins over it.
    pub env_now: Option<EnvNow>,
    /// Arguments that print the version, e.g. `["--version"]`; empty to skip.
    pub version_args: Vec<String>,
}

impl AcpAgentConfig {
    /// A config with no extra env and `--version` as the version arguments.
    pub fn new(
        id: impl Into<String>,
        display_name: impl Into<String>,
        command: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            id: id.into(),
            display_name: display_name.into(),
            command: command.into(),
            args: args.into_iter().map(Into::into).collect(),
            env: Vec::new(),
            env_now: None,
            version_args: vec!["--version".to_owned()],
        }
    }
}

/// The CLIs that speak ACP natively (see `docs/cli-spike.md`).
pub fn builtin_acp_agents() -> Vec<AcpAgentConfig> {
    vec![
        AcpAgentConfig::new("opencode", "OpenCode", "opencode", ["acp"]),
        // Without `--process-per-session` Antigravity does not attach the
        // HTTP MCP servers a client passes in `session/new` (Bhippi's tools).
        AcpAgentConfig::new("antigravity", "Antigravity", "agy", ["acp", "--process-per-session"]),
        AcpAgentConfig::new("grok", "Grok Build", "grok", ["agent", "stdio"]),
        AcpAgentConfig::new("kimi", "Kimi Code", "kimi", ["acp"]),
        AcpAgentConfig::new("gemini", "Gemini CLI", "gemini", ["--acp"]),
    ]
}

/// Deletes conversations OpenCode keeps in its own database, where they can
/// only be reached through OpenCode. Only ids of its own form count, so
/// another agent's are left alone. Blocks for some seconds.
pub fn delete_opencode_sessions(ids: &[String]) -> Result<(), String> {
    /// A private server starts and ends for each one.
    const LONGEST: Duration = Duration::from_secs(30);
    let own = |id: &&String| {
        let rest = id.strip_prefix("ses_");
        rest.is_some_and(|r| r.len() >= 12 && r.bytes().all(|b| b.is_ascii_alphanumeric()))
    };
    let ids: Vec<&String> = ids.iter().filter(own).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let found = locate::resolve("opencode", "opencode", &locate::acp_install_dirs("opencode"))
        .ok_or("OpenCode is not installed")?;
    let launch = locate::launch_for(found);
    // One that is gone already must not keep the others.
    let mut stays = Ok(());
    for id in ids {
        let mut command = std::process::Command::new(&launch.program);
        command
            .args(&launch.prefix)
            .args(["session", "delete", "--standalone", id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let since = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if since.elapsed() > LONGEST {
                let _ = child.kill();
                let _ = child.wait();
                return Err("OpenCode did not answer".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        if !status.success() {
            stays = Err(format!("OpenCode could not delete a session ({status})"));
        }
    }
    stays
}

/// [`AgentAdapter`] for any ACP agent. Cheap to keep: nothing runs until `start`.
#[derive(Debug, Clone)]
pub struct AcpAdapter {
    config: AcpAgentConfig,
    startup_timeout: Duration,
}

impl AcpAdapter {
    pub fn new(config: AcpAgentConfig) -> Self {
        Self { config, startup_timeout: DEFAULT_STARTUP_TIMEOUT }
    }

    /// Overrides [`DEFAULT_STARTUP_TIMEOUT`].
    #[must_use]
    pub fn with_startup_timeout(mut self, timeout: Duration) -> Self {
        self.startup_timeout = timeout;
        self
    }

    pub fn config(&self) -> &AcpAgentConfig {
        &self.config
    }

    /// Resolved afresh on every call (see [`crate::locate`]).
    fn program(&self) -> Option<Launch> {
        let command = &self.config.command;
        let found = locate::resolve(&self.config.id, command, &locate::acp_install_dirs(command))?;
        Some(locate::launch_for(found))
    }

    /// Launches the agent in `cwd` and runs `initialize` + `session/new` (or
    /// `session/load`). On failure the agent is already shut down.
    async fn set_up(
        &self,
        opts: &StartOptions,
        cwd: &Path,
        timeout: Duration,
    ) -> Result<(Transport, Setup), AdapterError> {
        let name = &self.config.display_name;
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(name.clone()))?;
        if !cwd.is_dir() {
            return Err(AdapterError::Spawn(format!(
                "working directory {} does not exist",
                cwd.display()
            )));
        }

        let env_now = match self.config.env_now {
            Some(work_out) => tokio::task::spawn_blocking(work_out)
                .await
                .map_err(|e| AdapterError::Spawn(format!("{name}: {e}")))?,
            None => Vec::new(),
        };
        let mut cmd = program.command();
        cmd.args(&self.config.args)
            .envs(self.config.env.iter().map(|(k, v)| (k, v)))
            .envs(env_now.iter().map(|(k, v)| (k, v)))
            .envs(opts.env.iter().map(|(k, v)| (k, v)))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = cmd
            .spawn()
            .map_err(|e| AdapterError::Spawn(format!("{}: {e}", program.shown().display())))?;
        let mut transport = Transport::new(child).map_err(AdapterError::Spawn)?;

        match session::handshake(&mut transport, opts, cwd, timeout).await {
            Ok(setup) => Ok((transport, setup)),
            Err(error) => {
                transport.shutdown().await;
                let stderr = transport.stderr_tail().await;
                let message = if stderr.is_empty() {
                    error.message.clone()
                } else {
                    format!("{}:\n{stderr}", error.message)
                };
                // Shown as "the agent needs you to sign in: …", which is what
                // the app looks for, as with Claude's and Codex's adapters.
                Err(if error.auth {
                    AdapterError::AuthRequired(format!(
                        // Without the agent's log: it buries the one thing to do.
                        "{name} is not signed in; sign in with its own CLI first ({})",
                        error.message
                    ))
                } else {
                    AdapterError::Protocol(format!("{name} did not start: {message}"))
                })
            }
        }
    }
}

#[async_trait]
impl AgentAdapter for AcpAdapter {
    fn id(&self) -> &str {
        &self.config.id
    }

    fn display_name(&self) -> &str {
        &self.config.display_name
    }

    fn capabilities(&self) -> Capabilities {
        // What this adapter can carry; whether a given agent uses it shows up
        // at runtime (e.g. `Usage` only when the agent reports numbers).
        Capabilities {
            // Sent when the agent advertises `promptCapabilities.image`.
            images: true,
            resume: true,
            mcp: true,
            usage: true,
            plan: true,
            // By stopping the running step and going on with the message.
            steer: true,
            ..Capabilities::default()
        }
    }

    /// `logged_in` is `Some(false)` once a model probe found the agent signed
    /// out (until one succeeds); ACP cannot tell otherwise without starting a
    /// session.
    fn program_path(&self) -> Option<std::path::PathBuf> {
        self.program().map(|launch| launch.shown())
    }

    async fn detect(&self) -> Option<Install> {
        let launch = self.program()?;
        let path = launch.shown();
        // Detecting is how the app notices an updated CLI: read the version afresh.
        cache::forget_version(&path);
        let version = self.version(&launch).await;
        let logged_in = cache::signed_out(&self.config.id, &path).then_some(false);
        Some(Install { path, version, logged_in })
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError> {
        let name = self.config.display_name.clone();
        let cwd: PathBuf = std::path::absolute(&opts.cwd)
            .map_err(|e| AdapterError::Spawn(format!("bad working directory: {e}")))?;
        let (transport, setup) = self.set_up(&opts, &cwd, self.startup_timeout).await?;

        let (commands_tx, commands_rx) = async_channel::unbounded();
        let (events_tx, events_rx) = async_channel::unbounded();
        let _ = events_tx.try_send(AgentEvent::SessionReady {
            native_session_id: Some(setup.session_id.clone()),
        });
        let mut session = Session::new(transport, setup, name, commands_rx, events_tx);
        session.apply_options(&opts);
        tokio::spawn(session.run());
        Ok(SessionHandle { commands: commands_tx, events: events_rx })
    }

    /// ACP has no request that only lists models: they come with a session,
    /// from `session/new`. So the first call creates a session (in the temp
    /// folder, with no MCP servers), reads its models and shuts the agent
    /// down; no prompt is sent. Agents that offer no models give an empty
    /// list. Later calls for the same program, version and `env` answer from
    /// memory; [`AgentAdapter::refresh_models`] asks the agent again.
    async fn models(&self, env: &[(String, String)]) -> Result<Vec<ModelInfo>, AdapterError> {
        self.cached_models(env, false).await
    }

    async fn refresh_models(
        &self,
        env: &[(String, String)],
    ) -> Result<Vec<ModelInfo>, AdapterError> {
        self.cached_models(env, true).await
    }
}

impl AcpAdapter {
    /// The program's version, from memory while the file is unchanged.
    async fn version(&self, launch: &Launch) -> Option<String> {
        let args = &self.config.version_args;
        if args.is_empty() {
            return None;
        }
        let path = launch.shown();
        if let Some(version) = cache::version(&path, args) {
            return version;
        }
        let version = process::first_output_line(launch, args, VERSION_TIMEOUT).await;
        cache::remember_version(&path, args, version.clone());
        version
    }

    /// [`AgentAdapter::models`]: from the cache unless `refresh` (or nothing
    /// is cached yet). Failures are never cached.
    async fn cached_models(
        &self,
        env: &[(String, String)],
        refresh: bool,
    ) -> Result<Vec<ModelInfo>, AdapterError> {
        let name = &self.config.display_name;
        let launch = self.program().ok_or_else(|| AdapterError::NotInstalled(name.clone()))?;
        let path = launch.shown();
        if refresh {
            cache::forget_version(&path);
        }
        let key = cache::ModelsKey {
            agent: self.config.id.clone(),
            path: path.clone(),
            version: self.version(&launch).await,
            args: self.config.args.clone(),
            env: self.config.env.iter().chain(env).cloned().collect(),
        };
        let slot = cache::models_slot(key);
        // Held while probing: a second caller waits and then reads the answer.
        let mut cached = slot.lock().await;
        if !refresh && let Some(models) = cached.as_ref() {
            return Ok(models.clone());
        }
        let result = self.probe_models(env).await;
        *cached = result.as_ref().ok().cloned();
        if env.is_empty() {
            match &result {
                Ok(_) => cache::set_signed_out(&self.config.id, &path, false),
                Err(AdapterError::AuthRequired(_)) => {
                    cache::set_signed_out(&self.config.id, &path, true)
                }
                Err(_) => {}
            }
        }
        result
    }

    /// Starts the agent, creates a session, reads its models, shuts it down.
    async fn probe_models(&self, env: &[(String, String)]) -> Result<Vec<ModelInfo>, AdapterError> {
        let cwd = process::neutral_dir();
        let opts = StartOptions { env: env.to_vec(), ..StartOptions::new(&cwd) };
        let timeout = self.startup_timeout.min(process::MODELS_TIMEOUT);
        let (mut transport, setup) = self.set_up(&opts, &cwd, timeout).await?;
        transport.shutdown().await;
        Ok(setup.models)
    }
}
