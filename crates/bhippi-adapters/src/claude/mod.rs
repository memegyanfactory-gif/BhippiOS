//! Claude Code, driven through its headless stream-JSON mode.
//!
//! There is no Rust Agent SDK, so this does what the TypeScript Agent SDK
//! does: it runs `claude` with stream-JSON on stdin and stdout and speaks the
//! SDK's control protocol (`control_request` / `control_response` lines) for
//! `initialize`, permission prompts (`can_use_tool`), interrupts, and model and
//! permission-mode changes. Verified against Claude Code 2.1.331.
//!
//! Behaviour worth knowing when wiring it in:
//! - `start` returns after the CLI answered `initialize`. If its `account`
//!   shows no way to authenticate, `start` fails with
//!   [`AdapterError::AuthRequired`]. The first event is `SessionReady` with the
//!   session id we gave the CLI (`--session-id`) or the resumed one; a second
//!   `SessionReady` follows only if the CLI reports a different id.
//! - Permission modes are applied by the CLI itself (`--permission-mode` and
//!   `set_permission_mode`); only what it still asks reaches the user.
//!   `--allow-dangerously-skip-permissions` is passed when a session starts
//!   in `FullAuto` or the user opted in to bypass (`allow_bypass`), so a
//!   running session can be switched into it; it does not turn bypass on.
//! - `SetModel` and `SetMode` apply to the live session (control requests).
//! - `StartOptions::reasoning_effort` becomes `--effort <level>` (2.1.331:
//!   low, medium, high, xhigh, max). The CLI can also change it live with an
//!   `apply_flag_settings` control request carrying `settings.effortLevel`
//!   (found in the binary, not exercised: there is no command for it yet).
//! - `models()` sends only `initialize` and reads its `models`; no prompt.
//! - Sign-in is per config dir: pass `CLAUDE_CONFIG_DIR` in
//!   [`StartOptions::env`] to pick an account profile. On Windows (2.1.332)
//!   the login itself lives in Credential Manager under
//!   `Claude Code-credentials-<first 8 hex of sha256(config dir)>`, or with no
//!   suffix when `CLAUDE_CONFIG_DIR` is unset or `CLAUDE_SECURESTORAGE_CONFIG_DIR`
//!   is set but empty; `.claude.json` (with `oauthAccount`) moves into the
//!   folder. `bhippi_core` sets both variables to the same folder.
//! - Subagent output (`parent_tool_use_id` set) is not shown; the subagent's
//!   `Task` tool call is.

mod long_command;
pub(crate) mod map;
mod session;
mod stream;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, Install, ModelInfo, PermissionMode,
    SessionHandle, StartOptions,
};
use serde_json::Value;
use tokio::time::Instant;

use crate::locate::{self, Launch};
use crate::process;
use session::{Session, StartError, Transport};

const NAME: &str = "Claude Code";
/// How long `initialize` may take.
pub const CLAUDE_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);
/// Claude Code's switch for deferring MCP tool schemas behind tool search.
const TOOL_SEARCH_ENV: &str = "ENABLE_TOOL_SEARCH";
/// Moves cwd, environment, memory paths and git status from Claude Code's
/// system prompt into the first user message, so the system prompt is the
/// same in every project and its cache is shared (harness plan H4.5).
const EXCLUDE_DYNAMIC_FLAG: &str = "--exclude-dynamic-system-prompt-sections";
/// The oldest version whose `--help` was seen to list it (2.1.332, also
/// 2.1.352); older CLIs reject unknown flags, so they never get it.
const EXCLUDE_DYNAMIC_SINCE: (u32, u32, u32) = (2, 1, 332);
/// The oldest CLI `--effort ultracode` was tried on.
const ULTRACODE_SINCE: (u32, u32, u32) = (2, 1, 347);

/// [`AgentAdapter`] for Claude Code. Cheap to keep: nothing runs until `start`.
#[derive(Debug, Clone)]
pub struct ClaudeAdapter {
    command: String,
    leading_args: Vec<String>,
    startup_timeout: Duration,
    /// `claude --version`, asked once (at detection or the first start).
    version: Arc<Mutex<Option<String>>>,
}

impl Default for ClaudeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl ClaudeAdapter {
    /// Runs `claude` from `PATH` (an npm `.cmd` shim is replaced by the
    /// native `claude.exe` it starts, so arguments never pass through `cmd.exe`).
    pub fn new() -> Self {
        Self::with_command("claude", Vec::<String>::new())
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
            startup_timeout: CLAUDE_STARTUP_TIMEOUT,
            version: Arc::default(),
        }
    }

    /// Records the CLI's version (what `claude --version` printed).
    pub fn set_version(&self, version: Option<String>) {
        *self.version.lock().unwrap_or_else(PoisonError::into_inner) = version;
    }

    /// Whether the CLI takes [`EXCLUDE_DYNAMIC_FLAG`] (its version is known
    /// and new enough).
    fn excludes_dynamic(&self) -> bool {
        let version = self.version.lock().unwrap_or_else(PoisonError::into_inner);
        version.as_deref().is_some_and(|v| version_at_least(v, EXCLUDE_DYNAMIC_SINCE))
    }

    /// Whether `--effort ultracode` turns Ultracode on: extra high effort
    /// with standing multi-agent workflows (verified on 2.1.347 with
    /// `get_settings`: `applied.ultracode` is true, `applied.effort` xhigh).
    /// The `ultracode` setting does it at any level (verified with low, xhigh
    /// and max;
    /// the CLI does not list it among a model's levels).
    fn has_ultracode(&self) -> bool {
        let version = self.version.lock().unwrap_or_else(PoisonError::into_inner);
        version.as_deref().is_some_and(|v| version_at_least(v, ULTRACODE_SINCE))
    }

    /// Asks the CLI its version once, for the flags only newer CLIs take.
    async fn learn_version(&self, launch: &Launch) {
        if self.version.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
            return;
        }
        let mut args = self.leading_args.clone();
        args.push("--version".to_owned());
        let version = process::first_output_line(launch, &args, VERSION_TIMEOUT).await;
        // Unknown counts as old, and is not asked again on every start.
        self.set_version(Some(version.unwrap_or_default()));
    }

    /// Overrides [`CLAUDE_STARTUP_TIMEOUT`].
    #[must_use]
    pub fn with_startup_timeout(mut self, timeout: Duration) -> Self {
        self.startup_timeout = timeout;
        self
    }

    /// The arguments `start` passes (after the leading ones). `session_id` is
    /// used for a new session (`--session-id`) when `opts.resume_id` is unset.
    pub fn arguments(&self, opts: &StartOptions, session_id: &str) -> Vec<String> {
        let mut args = self.leading_args.clone();
        args.extend(
            [
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-prompt-tool=stdio",
                // Echoes each stdin user message when Claude takes it in:
                // a message sent mid-turn stops showing as waiting then.
                "--replay-user-messages",
            ]
            .map(str::to_owned),
        );
        match (&opts.resume_id, &opts.fork_from) {
            (Some(id), _) => args.extend(["--resume".to_owned(), id.clone()]),
            // A forked chat: a copy of that session under our new id
            // (verified on 2.1.332: the copy keeps the message uuids).
            (None, Some(from)) => args.extend([
                "--resume".to_owned(),
                from.clone(),
                "--fork-session".to_owned(),
                "--session-id".to_owned(),
                session_id.to_owned(),
            ]),
            (None, None) => args.extend(["--session-id".to_owned(), session_id.to_owned()]),
        }
        if let Some(model) = &opts.model {
            args.extend(["--model".to_owned(), model.clone()]);
        }
        // Verified in 2.1.331's `--help`: `--effort <level>` (low, medium,
        // high, xhigh, max). Per-model levels come from `models()`.
        if let Some(effort) = opts.reasoning_effort.as_ref().filter(|e| !e.is_empty()) {
            // "high+ultracode" is a level with Ultracode over it, which has a
            // setting of its own; alone it is a level of the flag.
            let level = match bhippi_protocol::split_effort(Some(effort)) {
                (Some(level), true) => {
                    args.extend(["--settings".to_owned(), r#"{"ultracode":true}"#.to_owned()]);
                    level
                }
                _ => effort,
            };
            args.extend(["--effort".to_owned(), level.to_owned()]);
        }
        // The project's allow rules. `--allowedTools` takes several values;
        // the next `--` option ends the list, and rules never start with `-`.
        let allowed: Vec<&String> =
            opts.allowed_tools.iter().filter(|r| !r.is_empty() && !r.starts_with('-')).collect();
        if !allowed.is_empty() {
            args.push("--allowedTools".to_owned());
            args.extend(allowed.into_iter().cloned());
        }
        // Folders added with /add-dir (`--add-dir <directories...>`; the
        // next option ends each list).
        for dir in &opts.add_dirs {
            args.extend(["--add-dir".to_owned(), dir.to_string_lossy().into_owned()]);
        }
        // Always explicit: the CLI's own default has changed between versions.
        args.extend([
            "--permission-mode".to_owned(),
            map::permission_mode_name(opts.mode).to_owned(),
        ]);
        // The CLI refuses bypass mode, also a live switch into it, without this
        // flag. It only allows bypass; the mode above decides what is on.
        if opts.mode == PermissionMode::FullAuto || opts.allow_bypass {
            args.push("--allow-dangerously-skip-permissions".to_owned());
        }
        if let Some(config) = map::mcp_config(&opts.mcp_servers) {
            args.extend(["--mcp-config".to_owned(), config]);
        }
        // The app's standing guidance (plan multi-step work as a task list).
        // Per process, so a resumed session gets it again.
        if let Some(text) = opts.instructions.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            args.extend(["--append-system-prompt".to_owned(), text.to_owned()]);
        }
        if self.excludes_dynamic() {
            args.push(EXCLUDE_DYNAMIC_FLAG.to_owned());
        }
        args
    }

    /// Resolved afresh on every call (see [`crate::locate`]), so an install
    /// that moved since the app started is still found.
    fn program(&self) -> Option<Launch> {
        let found = locate::resolve("claude", &self.command, &locate::claude_install_dirs())?;
        Some(locate::launch_for(native_executable(found)))
    }
}

/// Whether `version` ("2.1.352 (Claude Code)") is at least `min`.
fn version_at_least(version: &str, min: (u32, u32, u32)) -> bool {
    let first = version.split_whitespace().next().unwrap_or_default();
    let mut parts = first.split('.').map(|p| {
        p.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u32>().ok()
    });
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(a), Some(b), Some(c)) => (a, b, c) >= min,
        _ => false,
    }
}

/// npm installs `claude.cmd`, which only runs the native binary next to it.
/// Starting that binary directly keeps JSON arguments away from `cmd.exe`.
fn native_executable(path: PathBuf) -> PathBuf {
    let is_cmd =
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
    if !is_cmd {
        return path;
    }
    let native = path.parent().map(|dir| {
        dir.join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code")
            .join("bin")
            .join("claude.exe")
    });
    match native {
        Some(native) if native.is_file() => native,
        _ => path,
    }
}

/// The config dir `claude` uses without `CLAUDE_CONFIG_DIR` overrides from us.
fn default_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(home).filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".claude"))
}

/// Cheap offline sign-in hint: `Some(true)` when an API key or OAuth token is
/// in the environment or `<config dir>/.credentials.json` holds a
/// `claudeAiOauth` login; otherwise `None` (other sign-in methods exist, so a
/// missing file does not prove the user is signed out).
pub(crate) fn logged_in_hint(config_dir: Option<&Path>, env_token: bool) -> Option<bool> {
    if env_token {
        return Some(true);
    }
    let raw = std::fs::read_to_string(config_dir?.join(".credentials.json")).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    value.get("claudeAiOauth").filter(|v| v.is_object()).map(|_| true)
}

fn auth_hint(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("not logged in") || lower.contains("/login") || lower.contains("please log in")
}

#[async_trait]
impl AgentAdapter for ClaudeAdapter {
    fn id(&self) -> &str {
        "claude"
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
            rewind: true,
            fork: true,
            pause_at_step: true,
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
        self.set_version(version.clone());
        let path = launch.shown();
        let env_token = ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"]
            .iter()
            .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
        let logged_in = logged_in_hint(default_config_dir().as_deref(), env_token);
        Some(Install { path, version, logged_in })
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError> {
        let session_id = opts.resume_id.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if let Some(launch) = self.program() {
            self.learn_version(&launch).await;
        }
        let args = self.arguments(&opts, &session_id);
        let (mut transport, response) =
            self.launch(&opts.cwd, &opts.env, args, self.startup_timeout).await?;
        if let Some(account) = response.get("account")
            && !map::account_signed_in(account)
        {
            transport.shutdown().await;
            return Err(signed_out());
        }

        let (commands_tx, commands_rx) = async_channel::unbounded();
        let (events_tx, events_rx) = async_channel::unbounded();
        let _ = events_tx
            .try_send(AgentEvent::SessionReady { native_session_id: Some(session_id.clone()) });
        // The commands and skills it runs in this mode (its `/` menu).
        if let Some(commands) = map::commands(&response) {
            let _ = events_tx.try_send(AgentEvent::CommandsAvailable { commands });
        }
        let plan = map::plan(&response);
        let session =
            Session::new(transport, NAME.to_owned(), session_id, plan, commands_rx, events_tx)
                .with_mode(opts.mode);
        tokio::spawn(session.run());
        Ok(SessionHandle { commands: commands_tx, events: events_rx })
    }

    /// Starts the CLI as `start` does (same flags and `env`, plus
    /// `--no-session-persistence`, in the temp folder), sends only
    /// `initialize`, reads its `models` and shuts the CLI down. No prompt is
    /// sent. A signed-out CLI still lists its generic models (verified), which
    /// are returned; only an empty list from a signed-out CLI is `AuthRequired`.
    async fn models(&self, env: &[(String, String)]) -> Result<Vec<ModelInfo>, AdapterError> {
        let cwd = process::neutral_dir();
        let opts = StartOptions { env: env.to_vec(), ..StartOptions::new(&cwd) };
        let mut args = self.arguments(&opts, &uuid::Uuid::new_v4().to_string());
        args.push("--no-session-persistence".to_owned());
        let timeout = self.startup_timeout.min(process::MODELS_TIMEOUT);
        let (mut transport, response) = self.launch(&cwd, env, args, timeout).await?;
        transport.shutdown().await;
        let mut models = map::models(&response);
        if let Some(launch) = self.program() {
            self.learn_version(&launch).await;
        }
        if self.has_ultracode() {
            map::add_ultracode(&mut models);
        }
        let logged_out =
            response.get("account").is_some_and(|account| !map::account_signed_in(account));
        if models.is_empty() && logged_out {
            return Err(signed_out());
        }
        Ok(models)
    }

    /// `claude auth status --json` with `env` (read-only; exits 1 when
    /// signed out, still printing its JSON).
    async fn account_status(
        &self,
        env: &[(String, String)],
    ) -> Result<bhippi_protocol::AccountStatusReport, AdapterError> {
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(NAME.to_owned()))?;
        let mut args = self.leading_args.clone();
        args.extend(["auth", "status", "--json"].map(str::to_owned));
        let output = process::output_with_env(&program, &args, env, AUTH_TIMEOUT)
            .await
            .ok_or_else(|| AdapterError::Spawn("`claude auth status` did not answer".into()))?;
        let text = String::from_utf8_lossy(&output.stdout);
        let json = text.find('{').map_or("", |at| &text[at..]);
        let value: Value = serde_json::from_str(json.trim()).map_err(|_| {
            AdapterError::Protocol(format!(
                "`claude auth status --json` printed no JSON: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        })?;
        Ok(map::auth_status(&value))
    }

    /// `claude -p <prompt> [--model <the chat's model>]`, text out, with no
    /// tools and no saved session (checked against 2.1.332: a few seconds).
    /// The prompt comes first: `--tools` takes several values and would
    /// swallow it.
    async fn quick_answer(
        &self,
        prompt: &str,
        model: Option<&str>,
        env: &[(String, String)],
    ) -> Option<Result<String, AdapterError>> {
        Some(self.print_answer(prompt, model, env).await)
    }

    /// `claude auth logout` with `env`: only that config folder's sign-in
    /// (its file and its own Credential Manager entry) is removed.
    async fn sign_out(&self, env: &[(String, String)]) -> Result<(), AdapterError> {
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(NAME.to_owned()))?;
        let mut args = self.leading_args.clone();
        args.extend(["auth", "logout"].map(str::to_owned));
        let output = process::output_with_env(&program, &args, env, AUTH_TIMEOUT)
            .await
            .ok_or_else(|| AdapterError::Spawn("`claude auth logout` did not finish".into()))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(AdapterError::Spawn(format!(
                "`claude auth logout` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }
}

/// How long `claude auth status` / `logout` may take.
/// How long a one-off question may take (Haiku answers in about 5 s).
const QUICK_ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const AUTH_TIMEOUT: Duration = Duration::from_secs(20);

fn signed_out() -> AdapterError {
    AdapterError::AuthRequired(format!(
        "{NAME} is not signed in for this profile (run `claude` and use /login)"
    ))
}

impl ClaudeAdapter {
    /// Launches the CLI in `cwd` with `args` and waits for its `initialize`
    /// answer. On failure the CLI is already shut down.
    async fn launch(
        &self,
        cwd: &Path,
        env: &[(String, String)],
        args: Vec<String>,
        timeout: Duration,
    ) -> Result<(Transport, Value), AdapterError> {
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(NAME.to_owned()))?;
        let cwd: PathBuf = std::path::absolute(cwd)
            .map_err(|e| AdapterError::Spawn(format!("bad working directory: {e}")))?;
        if !cwd.is_dir() {
            return Err(AdapterError::Spawn(format!(
                "working directory {} does not exist",
                cwd.display()
            )));
        }

        let model = args.iter().position(|a| a == "--model").and_then(|ix| args.get(ix + 1));
        let compact = crate::auto_compact::claude_chat_env(env, model.map(String::as_str));
        let mut cmd = program.command();
        cmd.args(args)
            // Newer models keep a task list only with this on (the task card).
            .env("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1");
        // MCP tool schemas stay behind tool search (only names and server
        // instructions go with each request) unless the user chose otherwise.
        // The CLI falls back to loading them upfront where search is not
        // supported (older models, some gateways).
        if std::env::var_os(TOOL_SEARCH_ENV).is_none()
            && !env.iter().any(|(k, _)| k == TOOL_SEARCH_ENV)
        {
            cmd.env(TOOL_SEARCH_ENV, "true");
        }
        // Compaction size from the chat's own config folder (an account's).
        match compact {
            crate::auto_compact::ClaudeCompact::Set(name, value) => {
                cmd.env(name, value);
            }
            crate::auto_compact::ClaudeCompact::Remove(name) => {
                cmd.env_remove(name);
            }
            crate::auto_compact::ClaudeCompact::Leave => {}
        }
        cmd.envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = cmd
            .spawn()
            .map_err(|e| AdapterError::Spawn(format!("{}: {e}", program.shown().display())))?;
        let mut transport = Transport::new(child).map_err(AdapterError::Spawn)?;

        let message = match transport.initialize(Instant::now() + timeout).await {
            Ok(response) => return Ok((transport, response)),
            Err(StartError::Closed) => format!("{NAME} exited during startup"),
            Err(StartError::Timeout) => {
                format!("no answer to `initialize` within {} s", timeout.as_secs_f32())
            }
            Err(StartError::Refused(e)) => format!("`initialize` failed: {e}"),
        };
        transport.shutdown().await;
        let stderr = transport.stderr_tail().await;
        let message = if stderr.is_empty() { message } else { format!("{message}:\n{stderr}") };
        Err(if auth_hint(&message) {
            AdapterError::AuthRequired(message)
        } else {
            AdapterError::Protocol(message)
        })
    }
}

impl ClaudeAdapter {
    async fn print_answer(
        &self,
        prompt: &str,
        model: Option<&str>,
        env: &[(String, String)],
    ) -> Result<String, AdapterError> {
        let program = self.program().ok_or_else(|| AdapterError::NotInstalled(NAME.to_owned()))?;
        let mut args = self.leading_args.clone();
        args.extend(["-p", prompt].map(str::to_owned));
        if let Some(model) = model.filter(|m| !m.trim().is_empty()) {
            args.extend(["--model".to_owned(), model.to_owned()]);
        }
        args.extend(
            ["--output-format", "text", "--no-session-persistence", "--tools", ""]
                .map(str::to_owned),
        );
        let output = process::output_with_env(&program, &args, env, QUICK_ANSWER_TIMEOUT)
            .await
            .ok_or_else(|| AdapterError::Spawn("`claude -p` did not answer in time".into()))?;
        if !output.status.success() {
            return Err(AdapterError::Spawn(format!(
                "`claude -p` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::McpServerRef;

    use super::*;

    #[test]
    fn command_line_for_a_new_session_and_a_resume() {
        let adapter = ClaudeAdapter::new();
        let args =
            adapter.arguments(&StartOptions::new("."), "11111111-2222-3333-4444-555555555555");
        assert_eq!(
            args.join(" "),
            "-p --input-format stream-json --output-format stream-json --verbose \
             --include-partial-messages --permission-prompt-tool=stdio --replay-user-messages \
             --session-id 11111111-2222-3333-4444-555555555555 --permission-mode manual"
        );

        let opts = StartOptions {
            model: Some("sonnet".into()),
            reasoning_effort: Some("high".into()),
            mode: PermissionMode::FullAuto,
            resume_id: Some("abc".into()),
            mcp_servers: vec![McpServerRef {
                name: "bhippi".into(),
                url: "http://127.0.0.1:9/mcp".into(),
                headers: vec![],
                stdio: None,
            }],
            ..StartOptions::new(".")
        };
        let args =
            ClaudeAdapter::with_command("fake", ["claude-stream"]).arguments(&opts, "unused");
        assert_eq!(args[0], "claude-stream");
        let tail = args[10..].join(" ");
        assert_eq!(
            tail,
            "--resume abc --model sonnet --effort high --permission-mode bypassPermissions \
             --allow-dangerously-skip-permissions --mcp-config \
             {\"mcpServers\":{\"bhippi\":{\"type\":\"http\",\"url\":\"http://127.0.0.1:9/mcp\"}}}"
        );
        for (mode, name) in [
            (PermissionMode::AutoEdit, "acceptEdits"),
            (PermissionMode::Plan, "plan"),
            (PermissionMode::FullAuto, "bypassPermissions"),
        ] {
            let opts = StartOptions { mode, ..StartOptions::new(".") };
            let args = adapter.arguments(&opts, "s");
            assert!(args.windows(2).any(|w| w == ["--permission-mode", name]), "{args:?}");
        }
    }

    #[test]
    fn allow_rules_go_to_allowed_tools() {
        let opts = StartOptions {
            allowed_tools: vec!["Bash(npm test)".into(), "Edit(src/**)".into(), "-x".into()],
            ..StartOptions::new(".")
        };
        let args = ClaudeAdapter::new().arguments(&opts, "s");
        let at = args.iter().position(|a| a == "--allowedTools").expect("flag");
        assert_eq!(args[at + 1], "Bash(npm test)");
        assert_eq!(args[at + 2], "Edit(src/**)");
        assert_eq!(args[at + 3], "--permission-mode");
        let none = ClaudeAdapter::new().arguments(&StartOptions::new("."), "s");
        assert!(!none.iter().any(|a| a == "--allowedTools"));
    }

    #[test]
    fn an_opt_in_to_bypass_lets_a_session_switch_into_it_later() {
        // The user's report: switching a running chat to Bypass failed with
        // "the session was not launched with --dangerously-skip-permissions".
        let flag = "--allow-dangerously-skip-permissions";
        let plain = ClaudeAdapter::new().arguments(&StartOptions::new("."), "s");
        assert!(!plain.iter().any(|a| a == flag));
        let opted_in = StartOptions { allow_bypass: true, ..StartOptions::new(".") };
        let args = ClaudeAdapter::new().arguments(&opted_in, "s");
        assert!(args.iter().any(|a| a == flag));
        // Allowing it does not turn it on: the mode stays what was chosen.
        let at = args.iter().position(|a| a == "--permission-mode").expect("mode");
        assert_ne!(args[at + 1], "bypassPermissions");
    }

    /// Harness plan H4.5: the flag only for a CLI known to take it.
    #[test]
    fn dynamic_sections_leave_the_system_prompt_only_on_new_enough_clis() {
        assert!(version_at_least("2.1.352 (Claude Code)", EXCLUDE_DYNAMIC_SINCE));
        assert!(version_at_least("2.1.332", EXCLUDE_DYNAMIC_SINCE));
        assert!(version_at_least("3.0.0", EXCLUDE_DYNAMIC_SINCE));
        assert!(!version_at_least("2.1.331-fake", EXCLUDE_DYNAMIC_SINCE));
        assert!(!version_at_least("2.0.99", EXCLUDE_DYNAMIC_SINCE));
        assert!(!version_at_least("garbage", EXCLUDE_DYNAMIC_SINCE));
        let has = |a: &ClaudeAdapter| {
            a.arguments(&StartOptions::new("."), "s").iter().any(|x| x == EXCLUDE_DYNAMIC_FLAG)
        };
        let adapter = ClaudeAdapter::new();
        assert!(!has(&adapter), "unknown version: not sent");
        adapter.set_version(Some("2.1.331".into()));
        assert!(!has(&adapter));
        adapter.set_version(Some("2.1.352 (Claude Code)".into()));
        assert!(has(&adapter));
    }

    #[test]
    fn the_plan_guidance_is_appended_to_the_system_prompt() {
        let flag = "--append-system-prompt";
        let plain = ClaudeAdapter::new().arguments(&StartOptions::new("."), "s");
        assert!(!plain.iter().any(|a| a == flag));
        let opts = StartOptions {
            instructions: Some(bhippi_protocol::PLAN_GUIDANCE.into()),
            ..StartOptions::new(".")
        };
        let args = ClaudeAdapter::new().arguments(&opts, "s");
        let at = args.iter().position(|a| a == flag).expect("flag");
        assert_eq!(args[at + 1], bhippi_protocol::PLAN_GUIDANCE);
        assert!(args[at + 1].contains("TodoWrite") && args[at + 1].contains("TaskCreate"));
        let blank = StartOptions { instructions: Some("  ".into()), ..StartOptions::new(".") };
        assert!(!ClaudeAdapter::new().arguments(&blank, "s").iter().any(|a| a == flag));
    }

    #[test]
    fn added_folders_go_as_add_dir() {
        let opts = StartOptions {
            add_dirs: vec!["D:/docs".into(), "D:/assets".into()],
            ..StartOptions::new(".")
        };
        let args = ClaudeAdapter::new().arguments(&opts, "s");
        let dirs: Vec<&str> =
            args.windows(2).filter(|w| w[0] == "--add-dir").map(|w| w[1].as_str()).collect();
        assert_eq!(dirs, ["D:/docs", "D:/assets"]);
    }

    #[test]
    fn logged_in_hint_reads_the_credentials_file() {
        let dir = std::env::temp_dir().join(format!("bhippi-claude-cred-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        assert_eq!(logged_in_hint(Some(&dir), false), None);
        assert_eq!(logged_in_hint(Some(&dir), true), Some(true));
        assert_eq!(logged_in_hint(None, false), None);
        let _ = std::fs::write(
            dir.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"x"}}"#,
        );
        assert_eq!(logged_in_hint(Some(&dir), false), Some(true));
        let _ = std::fs::write(dir.join(".credentials.json"), "{}");
        assert_eq!(logged_in_hint(Some(&dir), false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn npm_shims_are_replaced_by_the_native_binary() {
        let dir = std::env::temp_dir().join(format!("bhippi-claude-shim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("node_modules").join("@anthropic-ai").join("claude-code").join("bin");
        let _ = std::fs::create_dir_all(&bin);
        let shim = dir.join("claude.cmd");
        let _ = std::fs::write(&shim, "@echo off");
        assert_eq!(native_executable(shim.clone()), shim);
        let _ = std::fs::write(bin.join("claude.exe"), "");
        assert_eq!(native_executable(shim), bin.join("claude.exe"));
        let exe = dir.join("other.exe");
        assert_eq!(native_executable(exe.clone()), exe);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
