//! OpenAI Codex CLI, driven through `codex app-server` (JSON-RPC over stdio,
//! one JSON message per line; marked experimental by Codex).
//!
//! Verified against codex-cli 0.172.0: its generated schema
//! (`codex app-server generate-ts` / `generate-json-schema`) and its live
//! answers to `initialize`, `account/read`, `thread/start`, `thread/resume`
//! and `turn/interrupt` with no account signed in. Turns were not run.
//!
//! Behaviour worth knowing when wiring it in:
//! - `start` returns after `initialize` + `initialized`, `account/read` and
//!   `thread/start` (or `thread/resume` when `resume_id` is set) succeeded.
//!   Signed out (`account: null` with `requiresOpenaiAuth: true`) fails with
//!   [`AdapterError::AuthRequired`]. The first event is `SessionReady` with
//!   the thread id, which is what a later resume needs.
//! - Sign-in is per `CODEX_HOME`: pass it in [`StartOptions::env`] to pick an
//!   account profile (set `cli_auth_credentials_store = "file"` in that
//!   profile's `config.toml` so its login lives there, not in the keyring).
//! - Permission modes map to `approvalPolicy` + `sandbox` (see
//!   `map::approval_and_sandbox`); Codex itself decides what to ask.
//! - MCP servers go into the thread's `config.mcp_servers` (per thread; no
//!   `config.toml` is written).
//! - `SetModel` / `SetMode` are sent with the next `turn/start`, as overrides
//!   that Codex keeps for later turns; a running turn keeps its settings.
//! - `StartOptions::reasoning_effort` is sent as `effort` with every
//!   `turn/start` (a free string in the schema; 0.172.0's models advertise
//!   low, medium, high, xhigh, max and, for most, ultra).
//! - `models()` runs `initialize` + `model/list` only (it works signed out).
//! - Usage is reported once per turn (the growth of the thread total);
//!   Codex reports no cost.

mod map;
mod session;
mod stream;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, Install, ModelInfo, SessionHandle,
    StartOptions,
};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::locate::{self, Launch};
use crate::process;
use session::{Session, StartError, Transport};

const NAME: &str = "Codex";
/// How long the startup exchange (`initialize` to `thread/start`) may take.
pub const CODEX_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);

/// [`AgentAdapter`] for the Codex CLI. Cheap to keep: nothing runs until `start`.
#[derive(Debug, Clone)]
pub struct CodexAdapter {
    command: String,
    leading_args: Vec<String>,
    startup_timeout: Duration,
}

impl Default for CodexAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexAdapter {
    /// Runs `codex` from `PATH` (an npm `.cmd` shim is replaced by the native
    /// `codex.exe` it starts).
    pub fn new() -> Self {
        Self::with_command("codex", Vec::<String>::new())
    }

    /// Runs another program (a name on `PATH` or a path), with `args` placed
    /// before the adapter's own arguments. For tests and custom installs.
    pub fn with_command(
        command: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            command: command.into(),
            leading_args: args.into_iter().map(Into::into).collect(),
            startup_timeout: CODEX_STARTUP_TIMEOUT,
        }
    }

    /// Overrides [`CODEX_STARTUP_TIMEOUT`].
    #[must_use]
    pub fn with_startup_timeout(mut self, timeout: Duration) -> Self {
        self.startup_timeout = timeout;
        self
    }

    /// The arguments `start` passes: the leading ones, then `app-server`
    /// (stdio is its default transport).
    pub fn arguments(&self) -> Vec<String> {
        let mut args = self.leading_args.clone();
        args.push("app-server".to_owned());
        args
    }

    /// Resolved afresh on every call (see [`crate::locate`]).
    fn program(&self) -> Option<Launch> {
        let found = locate::resolve("codex", &self.command, &locate::codex_install_dirs())?;
        Some(locate::launch_for(native_executable(found)))
    }
}

/// npm installs `codex.cmd`, which runs `node bin/codex.js`, which starts the
/// native binary of the platform package (verified layout of 0.172.0:
/// `node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/
/// x86_64-pc-windows-msvc/bin/codex.exe`; the platform package may also be
/// hoisted, or the binary may sit in `@openai/codex/vendor`).
fn native_executable(path: PathBuf) -> PathBuf {
    let is_cmd =
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
    if !is_cmd {
        return path;
    }
    let (package, triple) = if cfg!(target_arch = "aarch64") {
        ("codex-win32-arm64", "aarch64-pc-windows-msvc")
    } else {
        ("codex-win32-x64", "x86_64-pc-windows-msvc")
    };
    let Some(dir) = path.parent() else { return path };
    let modules = dir.join("node_modules").join("@openai");
    let candidates = [
        modules.join("codex").join("node_modules").join("@openai").join(package).join("vendor"),
        modules.join(package).join("vendor"),
        modules.join("codex").join("vendor"),
    ];
    candidates
        .iter()
        .map(|vendor| vendor.join(triple).join("bin").join("codex.exe"))
        .find(|exe| exe.is_file())
        .unwrap_or(path)
}

/// The `CODEX_HOME` the CLI uses: `opts.env`'s, else ours, else `~/.codex`.
fn codex_home(env: &[(String, String)]) -> Option<PathBuf> {
    if let Some((_, dir)) = env.iter().rev().find(|(k, v)| k == "CODEX_HOME" && !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(home).filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".codex"))
}

/// Cheap offline sign-in hint: `Some(true)` when an API key is in the
/// environment or `<CODEX_HOME>/auth.json` holds tokens or a key; otherwise
/// `None` (the keyring credential store leaves no file, so a missing file
/// does not prove the user is signed out). The `auth.json` keys
/// (`OPENAI_API_KEY`, `tokens`) are inferred from Codex's source, not verified.
pub(crate) fn logged_in_hint(home: Option<&Path>, env_key: bool) -> Option<bool> {
    if env_key {
        return Some(true);
    }
    let raw = std::fs::read_to_string(home?.join("auth.json")).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    let key = value.get("OPENAI_API_KEY").and_then(Value::as_str).is_some_and(|k| !k.is_empty());
    let tokens = value.get("tokens").is_some_and(|t| t.is_object());
    (key || tokens).then_some(true)
}

#[async_trait]
impl AgentAdapter for CodexAdapter {
    fn id(&self) -> &str {
        "codex"
    }

    fn display_name(&self) -> &str {
        NAME
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            images: true,
            resume: true,
            mcp: true,
            usage: true,
            plan: true,
            steer: true,
            ..Capabilities::default()
        }
    }

    fn program_path(&self) -> Option<std::path::PathBuf> {
        self.program().map(|launch| launch.shown())
    }

    async fn detect(&self) -> Option<Install> {
        let launch = self.program()?;
        let mut args = self.leading_args.clone();
        args.push("--version".to_owned());
        let version = process::first_output_line(&launch, &args, VERSION_TIMEOUT).await;
        let path = launch.shown();
        let env_key = ["OPENAI_API_KEY", "CODEX_API_KEY"]
            .iter()
            .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
        let logged_in = logged_in_hint(codex_home(&[]).as_deref(), env_key);
        Some(Install { path, version, logged_in })
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError> {
        let (mut transport, cwd) =
            self.spawn(&opts.cwd, &opts.env, crate::auto_compact::codex_args(&opts.env))?;
        let deadline = Instant::now() + self.startup_timeout;
        let params = map::thread_params(
            &cwd.to_string_lossy(),
            opts.model.as_deref(),
            opts.mode,
            &opts.mcp_servers,
            opts.resume_id.as_deref(),
            opts.instructions.as_deref(),
        );
        let result = startup(&mut transport, params, opts.resume_id.is_some(), deadline).await;
        let thread_id = match result {
            Ok(thread_id) => thread_id,
            Err(failure) => return Err(fail(transport, failure, self.startup_timeout).await),
        };

        let (commands_tx, commands_rx) = async_channel::unbounded();
        let (events_tx, events_rx) = async_channel::unbounded();
        let _ = events_tx
            .try_send(AgentEvent::SessionReady { native_session_id: Some(thread_id.clone()) });
        let session = Session::new(
            transport,
            NAME.to_owned(),
            thread_id,
            opts.reasoning_effort.clone(),
            commands_rx,
            events_tx,
        );
        tokio::spawn(session.run());
        Ok(SessionHandle { commands: commands_tx, events: events_rx })
    }

    /// Runs `codex app-server` (same `env` as `start`, in the temp folder),
    /// does the `initialize` handshake and pages through `model/list`, then
    /// shuts it down. No thread or turn is started. Verified: 0.172.0 lists
    /// its models with no account signed in, so sign-in is not checked here.
    async fn models(&self, env: &[(String, String)]) -> Result<Vec<ModelInfo>, AdapterError> {
        let (mut transport, _) = self.spawn(&process::neutral_dir(), env, Vec::new())?;
        let timeout = self.startup_timeout.min(process::MODELS_TIMEOUT);
        let result = list_models(&mut transport, Instant::now() + timeout).await;
        match result {
            Ok(models) => {
                transport.shutdown().await;
                Ok(models)
            }
            Err(failure) => Err(fail(transport, failure, timeout).await),
        }
    }

    /// `initialize` + `account/read` on `codex app-server` with `env`; no
    /// thread is started.
    async fn account_status(
        &self,
        env: &[(String, String)],
    ) -> Result<bhippi_protocol::AccountStatusReport, AdapterError> {
        let (mut transport, _) = self.spawn(&process::neutral_dir(), env, Vec::new())?;
        let timeout = self.startup_timeout.min(process::MODELS_TIMEOUT);
        let deadline = Instant::now() + timeout;
        let result = async {
            transport
                .call("initialize", map::initialize_params(), deadline)
                .await
                .map_err(|e| Startup::Failed("initialize", e))?;
            transport.initialized();
            transport
                .call("account/read", json!({ "refreshToken": false }), deadline)
                .await
                .map_err(|e| Startup::Failed("account/read", e))
        }
        .await;
        match result {
            Ok(response) => {
                transport.shutdown().await;
                Ok(map::account_status(&response))
            }
            Err(failure) => Err(fail(transport, failure, timeout).await),
        }
    }

    /// Reads Codex's account-level rate limits without creating a thread or
    /// sending a prompt, using the selected account's `CODEX_HOME`.
    async fn usage_limits(
        &self,
        env: &[(String, String)],
    ) -> Result<Option<bhippi_protocol::AccountUsageLimits>, AdapterError> {
        let (mut transport, _) = self.spawn(&process::neutral_dir(), env, Vec::new())?;
        let timeout = self.startup_timeout.min(process::MODELS_TIMEOUT);
        let deadline = Instant::now() + timeout;
        let result = async {
            transport
                .call("initialize", map::initialize_params(), deadline)
                .await
                .map_err(|e| Startup::Failed("initialize", e))?;
            transport.initialized();
            let account = transport
                .call("account/read", json!({ "refreshToken": false }), deadline)
                .await
                .map_err(|e| Startup::Failed("account/read", e))?;
            if !map::account_signed_in(&account) {
                return Err(Startup::SignedOut);
            }
            transport
                .call("account/rateLimits/read", Value::Null, deadline)
                .await
                .map_err(|e| Startup::Failed("account/rateLimits/read", e))
        }
        .await;
        match result {
            Ok(response) => {
                transport.shutdown().await;
                let mut translator = stream::Translator::default();
                let Some(AgentEvent::UsageLimits { plan, windows }) =
                    translator.record_rate_limits(&response)
                else {
                    return Ok(None);
                };
                Ok(Some(bhippi_protocol::AccountUsageLimits { plan, windows }))
            }
            Err(Startup::SignedOut) => {
                transport.shutdown().await;
                Err(AdapterError::AuthRequired(NAME.to_owned()))
            }
            Err(failure @ Startup::Failed(_, _)) => Err(fail(transport, failure, timeout).await),
        }
    }

    /// `codex logout` with `env`: removes that `CODEX_HOME`'s stored login only.
    async fn sign_out(&self, env: &[(String, String)]) -> Result<(), AdapterError> {
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(NAME.to_owned()))?;
        let mut args = self.leading_args.clone();
        args.push("logout".to_owned());
        let output = process::output_with_env(&program, &args, env, Duration::from_secs(20))
            .await
            .ok_or_else(|| AdapterError::Spawn("`codex logout` did not finish".into()))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(AdapterError::Spawn(format!(
                "`codex logout` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }
}

impl CodexAdapter {
    /// Launches `codex app-server` in `cwd` with `extra` arguments; returns the transport and the
    /// absolute `cwd`.
    fn spawn(
        &self,
        cwd: &Path,
        env: &[(String, String)],
        extra: Vec<String>,
    ) -> Result<(Transport, PathBuf), AdapterError> {
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(NAME.to_owned()))?;
        let cwd: PathBuf = std::path::absolute(cwd)
            .map_err(|e| AdapterError::Spawn(format!("bad working directory: {e}")))?;
        if !cwd.is_dir() {
            return Err(AdapterError::Spawn(format!(
                "working directory {} does not exist",
                cwd.display()
            )));
        }
        let mut cmd = program.command();
        cmd.args(self.arguments())
            .args(extra)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = cmd
            .spawn()
            .map_err(|e| AdapterError::Spawn(format!("{}: {e}", program.shown().display())))?;
        let transport = Transport::new(child).map_err(AdapterError::Spawn)?;
        Ok((transport, cwd))
    }
}

/// Shuts the server down and turns a startup failure into an error.
async fn fail(mut transport: Transport, failure: Startup, timeout: Duration) -> AdapterError {
    transport.shutdown().await;
    let stderr = transport.stderr_tail().await;
    match failure {
        Startup::SignedOut => AdapterError::AuthRequired(format!(
            "{NAME} is not signed in for this profile (run `codex login`)"
        )),
        Startup::Failed(stage, error) => {
            let message = match error {
                StartError::Closed => format!("{NAME} exited during startup"),
                StartError::Timeout => {
                    format!("no answer to `{stage}` within {} s", timeout.as_secs_f32())
                }
                StartError::Refused(e) => format!("`{stage}` failed: {e}"),
            };
            let auth = map::auth_hint(&message);
            let message = if stderr.is_empty() { message } else { format!("{message}:\n{stderr}") };
            if auth { AdapterError::AuthRequired(message) } else { AdapterError::Protocol(message) }
        }
    }
}

/// Most `model/list` pages followed; a guard against a cursor that never ends.
const MAX_MODEL_PAGES: usize = 20;

/// The handshake, then every page of `model/list` (hidden models excluded).
async fn list_models(t: &mut Transport, deadline: Instant) -> Result<Vec<ModelInfo>, Startup> {
    t.call("initialize", map::initialize_params(), deadline)
        .await
        .map_err(|e| Startup::Failed("initialize", e))?;
    t.initialized();
    let mut models: Vec<ModelInfo> = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_MODEL_PAGES {
        let mut params = json!({ "includeHidden": false });
        if let Some(cursor) = &cursor {
            params["cursor"] = Value::String(cursor.clone());
        }
        let page = t
            .call("model/list", params, deadline)
            .await
            .map_err(|e| Startup::Failed("model/list", e))?;
        let (found, next) = map::model_page(&page);
        for model in found {
            if !models.iter().any(|m| m.id == model.id) {
                models.push(model);
            }
        }
        match next {
            Some(next) if cursor.as_deref() != Some(next.as_str()) => cursor = Some(next),
            _ => break,
        }
    }
    Ok(models)
}

enum Startup {
    SignedOut,
    /// The request that failed, and how.
    Failed(&'static str, StartError),
}

/// The handshake, the account check and the thread; returns the thread id.
async fn startup(
    t: &mut Transport,
    thread_params: Value,
    resume: bool,
    deadline: Instant,
) -> Result<String, Startup> {
    t.call("initialize", map::initialize_params(), deadline)
        .await
        .map_err(|e| Startup::Failed("initialize", e))?;
    t.initialized();
    let account = t
        .call("account/read", json!({ "refreshToken": false }), deadline)
        .await
        .map_err(|e| Startup::Failed("account/read", e))?;
    if !map::account_signed_in(&account) {
        return Err(Startup::SignedOut);
    }
    let method = if resume { "thread/resume" } else { "thread/start" };
    let response =
        t.call(method, thread_params, deadline).await.map_err(|e| Startup::Failed(method, e))?;
    response.pointer("/thread/id").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| {
        Startup::Failed(method, StartError::Refused("no thread id in the answer".into()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bhippi-codex-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn command_line() {
        assert_eq!(CodexAdapter::new().arguments(), ["app-server"]);
        assert_eq!(
            CodexAdapter::with_command("fake", ["codex-app-server"]).arguments(),
            ["codex-app-server", "app-server"]
        );
    }

    #[test]
    fn logged_in_hint_reads_auth_json() {
        let dir = scratch("auth");
        assert_eq!(logged_in_hint(Some(&dir), false), None);
        assert_eq!(logged_in_hint(Some(&dir), true), Some(true));
        assert_eq!(logged_in_hint(None, false), None);
        let _ = std::fs::write(
            dir.join("auth.json"),
            r#"{"OPENAI_API_KEY":null,"tokens":{"id_token":"x","access_token":"y","refresh_token":"z"},"last_refresh":"2026-01-01T00:00:00Z"}"#,
        );
        assert_eq!(logged_in_hint(Some(&dir), false), Some(true));
        let _ = std::fs::write(dir.join("auth.json"), r#"{"OPENAI_API_KEY":"sk-x"}"#);
        assert_eq!(logged_in_hint(Some(&dir), false), Some(true));
        let _ = std::fs::write(dir.join("auth.json"), r#"{"OPENAI_API_KEY":null}"#);
        assert_eq!(logged_in_hint(Some(&dir), false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_home_prefers_the_profile_env() {
        let env = vec![("CODEX_HOME".to_owned(), "C:\\profiles\\work".to_owned())];
        assert_eq!(codex_home(&env), Some(PathBuf::from("C:\\profiles\\work")));
    }

    #[test]
    fn npm_shims_are_replaced_by_the_native_binary() {
        let dir = scratch("shim");
        let triple = if cfg!(target_arch = "aarch64") {
            "aarch64-pc-windows-msvc"
        } else {
            "x86_64-pc-windows-msvc"
        };
        let package =
            if cfg!(target_arch = "aarch64") { "codex-win32-arm64" } else { "codex-win32-x64" };
        let bin = dir
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("node_modules")
            .join("@openai")
            .join(package)
            .join("vendor")
            .join(triple)
            .join("bin");
        let _ = std::fs::create_dir_all(&bin);
        let shim = dir.join("codex.cmd");
        let _ = std::fs::write(&shim, "@echo off");
        assert_eq!(native_executable(shim.clone()), shim);
        let _ = std::fs::write(bin.join("codex.exe"), "");
        assert_eq!(native_executable(shim), bin.join("codex.exe"));
        let exe = dir.join("other.exe");
        assert_eq!(native_executable(exe.clone()), exe);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
