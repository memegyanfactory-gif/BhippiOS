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
//! - Our MCP servers are HTTP; agents that do not advertise
//!   `mcpCapabilities.http` get none, with a non-fatal `Error` saying so.

mod map;
mod session;
pub(crate) mod wire;

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, Install, SessionHandle, StartOptions,
};

use crate::process;
use session::{Session, Transport};

/// How long `initialize` plus `session/new` may take together.
pub const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// How to launch one ACP agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpAgentConfig {
    /// Stable adapter id stored with each chat, e.g. `"opencode"`.
    pub id: String,
    pub display_name: String,
    /// Program name (looked up on `PATH`, honouring `PATHEXT` on Windows) or path.
    pub command: String,
    pub args: Vec<String>,
    /// Applied before [`StartOptions::env`], which wins on conflicts.
    pub env: Vec<(String, String)>,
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
            version_args: vec!["--version".to_owned()],
        }
    }
}

/// The CLIs that speak ACP natively (see `docs/cli-spike.md`).
pub fn builtin_acp_agents() -> Vec<AcpAgentConfig> {
    vec![
        AcpAgentConfig::new("opencode", "OpenCode", "opencode", ["acp"]),
        AcpAgentConfig::new("antigravity", "Antigravity", "agy", ["acp"]),
        AcpAgentConfig::new("grok", "Grok Build", "grok", ["agent", "stdio"]),
        AcpAgentConfig::new("kimi", "Kimi Code", "kimi", ["acp"]),
        AcpAgentConfig::new("gemini", "Gemini CLI", "gemini", ["--acp"]),
    ]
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
        Capabilities { images: false, resume: true, mcp: true, usage: true, plan: true }
    }

    async fn detect(&self) -> Option<Install> {
        let path = process::find_program(&self.config.command)?;
        let version = if self.config.version_args.is_empty() {
            None
        } else {
            process::first_output_line(&path, &self.config.version_args, VERSION_TIMEOUT).await
        };
        Some(Install { path, version, logged_in: None })
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError> {
        let name = self.config.display_name.clone();
        let program = process::find_program(&self.config.command)
            .ok_or_else(|| AdapterError::NotInstalled(name.clone()))?;
        let cwd: PathBuf = std::path::absolute(&opts.cwd)
            .map_err(|e| AdapterError::Spawn(format!("bad working directory: {e}")))?;
        if !cwd.is_dir() {
            return Err(AdapterError::Spawn(format!(
                "working directory {} does not exist",
                cwd.display()
            )));
        }

        let mut cmd = process::command(&program);
        cmd.args(&self.config.args)
            .envs(self.config.env.iter().map(|(k, v)| (k, v)))
            .envs(opts.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child =
            cmd.spawn().map_err(|e| AdapterError::Spawn(format!("{}: {e}", program.display())))?;
        let mut transport = Transport::new(child).map_err(AdapterError::Spawn)?;

        let setup =
            match session::handshake(&mut transport, &opts, &cwd, self.startup_timeout).await {
                Ok(setup) => setup,
                Err(message) => {
                    transport.shutdown().await;
                    let stderr = transport.stderr_tail().await;
                    let message =
                        if stderr.is_empty() { message } else { format!("{message}:\n{stderr}") };
                    return Err(if message.contains(session::AUTH_REQUIRED_MARKER) {
                        AdapterError::AuthRequired(message)
                    } else {
                        AdapterError::Protocol(message)
                    });
                }
            };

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
}
