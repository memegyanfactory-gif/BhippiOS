//! One live ACP session: the stdio transport, the startup handshake and the
//! task that turns [`SessionCommand`]s into requests and agent messages into
//! [`AgentEvent`]s.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::Duration;

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, ModelInfo, PermissionMode,
    SessionCommand, StartOptions, TaskKind, TaskStatus, ToolKind, UserInput,
};

/// The background-task id of a shell command's tool call.
fn command_task_id(tool_call_id: &str) -> String {
    format!("cmd-{tool_call_id}")
}
use serde_json::{Value, json};
use tokio::process::Child;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::map::{self, ModelSwitch, PermissionChoice};
use super::wire::{self, AUTH_REQUIRED, Incoming, METHOD_NOT_FOUND, RpcError};
use crate::process::{self, StderrTail};

/// How long a cancelled turn may take to confirm before the agent is killed.
const CANCEL_GRACE: Duration = Duration::from_secs(10);
/// How long the agent gets to exit after its stdin closes before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(1);

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The app's standing guidance as the first block of a new session's first
/// prompt, marked so the agent reads it as instructions, not the request.
pub(crate) fn guidance_block(text: &str) -> String {
    format!("<bhippi-instructions>\n{}\n</bhippi-instructions>", text.trim())
}

// ---------------------------------------------------------------------------
// Transport
// ---------------------------------------------------------------------------

/// Line-based JSON-RPC over a child's stdio, read and written by helper tasks.
pub(crate) struct Transport {
    /// Dropping this closes the child's stdin.
    out: Option<mpsc::UnboundedSender<String>>,
    /// Ends (yields `None`) when the child's stdout closes.
    incoming: mpsc::UnboundedReceiver<Incoming>,
    stderr: StderrTail,
    child: Child,
    next_id: u64,
}

#[derive(Debug)]
pub(crate) enum CallError {
    Rpc(RpcError),
    Closed,
    Timeout,
}

impl Transport {
    pub(crate) fn new(mut child: Child) -> Result<Self, String> {
        let stdin = child.stdin.take().ok_or("the agent's stdin is not piped")?;
        let stdout = child.stdout.take().ok_or("the agent's stdout is not piped")?;
        let out_tx = process::spawn_line_writer(stdin);
        let (in_tx, in_rx) = mpsc::unbounded_channel();
        tokio::spawn(process::read_lines(stdout, move |line| {
            // Malformed lines are skipped: one bad line must not end a session.
            match wire::parse_line(line) {
                Some(message) => in_tx.send(message).is_ok(),
                None => true,
            }
        }));
        let stderr = StderrTail::spawn(child.stderr.take());
        Ok(Self { out: Some(out_tx), incoming: in_rx, stderr, child, next_id: 0 })
    }

    fn send(&self, line: String) {
        if let Some(out) = &self.out {
            // Fails only once the writer gave up; the closed stdout reports that.
            let _ = out.send(line);
        }
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(wire::request(id, method, params));
        id
    }

    fn notify(&self, method: &str, params: Value) {
        self.send(wire::notification(method, params));
    }

    fn reply(&self, id: &Value, result: Value) {
        self.send(wire::response(id, result));
    }

    /// Answers an agent request we do not serve, so the agent never hangs.
    fn reply_unsupported(&self, id: &Value, method: &str) {
        if method == "session/request_permission" {
            self.reply(id, map::cancelled_outcome());
        } else {
            self.send(wire::error_response(
                id,
                METHOD_NOT_FOUND,
                &format!("Method not found: {method}"),
            ));
        }
    }

    /// Sends a request and waits for its response, answering anything the
    /// agent asks meanwhile. Notifications are dropped (startup only).
    pub(crate) async fn call(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value, CallError> {
        let id = self.request(method, params);
        loop {
            let message = match tokio::time::timeout_at(deadline, self.incoming.recv()).await {
                Err(_) => return Err(CallError::Timeout),
                Ok(None) => return Err(CallError::Closed),
                Ok(Some(message)) => message,
            };
            match message {
                Incoming::Response { id: got, result } if got == id => {
                    return result.map_err(CallError::Rpc);
                }
                Incoming::Request { id, method, .. } => self.reply_unsupported(&id, &method),
                _ => {}
            }
        }
    }

    /// The last stderr lines, waiting briefly for the pipe to drain first.
    pub(crate) async fn stderr_tail(&mut self) -> String {
        self.stderr.text().await
    }

    /// Closes stdin, gives the agent a moment to exit, then kills it.
    pub(crate) async fn shutdown(&mut self) {
        self.out = None;
        process::terminate(&mut self.child, EXIT_GRACE).await;
    }
}

// ---------------------------------------------------------------------------
// Handshake
// ---------------------------------------------------------------------------

/// What `initialize` + `session/new|load` told us.
pub(crate) struct Setup {
    pub session_id: String,
    model_switch: ModelSwitch,
    effort_config: Option<String>,
    modes: Vec<(String, String)>,
    /// Its modes, when it offers them as a setting: see [`map::mode_option`].
    mode_option: Option<map::ModeOption>,
    /// The models the agent offered for this session.
    pub models: Vec<ModelInfo>,
    /// Problems worth telling the user about once the session is up.
    warnings: Vec<String>,
    /// `promptCapabilities.image`: prompts may carry `image` blocks.
    images: bool,
}

impl Setup {
    /// Reads a `session/new|load|resume` response.
    fn from_response(session_id: String, result: &Value, warnings: Vec<String>) -> Self {
        Self {
            session_id,
            model_switch: map::model_switch(result),
            effort_config: map::effort_config_id(result),
            modes: map::session_modes(result),
            mode_option: map::mode_option(result).filter(|_| map::session_modes(result).is_empty()),
            models: map::models(result),
            warnings,
            // Set by the caller from the `initialize` answer.
            images: false,
        }
    }
}

/// Why the handshake failed: what went wrong at which step, and whether the
/// agent said its account must sign in first.
#[derive(Debug)]
pub(crate) struct HandshakeError {
    pub message: String,
    pub auth: bool,
}

impl From<String> for HandshakeError {
    fn from(message: String) -> Self {
        Self { message, auth: false }
    }
}

impl From<&str> for HandshakeError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

/// Whether an error from the agent means "sign in first": the ACP
/// auth-required code, or a message that says so (some agents use other codes).
pub(crate) fn is_auth_error(e: &RpcError) -> bool {
    if e.code == AUTH_REQUIRED {
        return true;
    }
    let message = e.message.to_lowercase();
    [
        "authentication required",
        "auth required",
        "not authenticated",
        "unauthenticated",
        "unauthorized",
        "not logged in",
        "not signed in",
        "please log in",
        "please login",
        "please sign in",
    ]
    .iter()
    .any(|hint| message.contains(hint))
}

/// Whether an agent's error message says a plan or rate limit was hit (ACP
/// has no code for it; Gemini-based agents say `RESOURCE_EXHAUSTED` / 429,
/// others "quota" or "usage limit").
pub(crate) fn limit_reason(message: &str) -> Option<ExhaustedReason> {
    let m = message.to_lowercase();
    let has = |hints: &[&str]| hints.iter().any(|h| m.contains(h));
    if has(&["rate limit", "rate-limit", "ratelimit", "too many requests", "429"]) {
        Some(ExhaustedReason::RateLimit)
    } else if has(&["resource_exhausted", "resource exhausted", "quota", "out of credits"]) {
        Some(ExhaustedReason::Quota)
    } else if has(&["usage limit", "limit reached", "limit exceeded"]) {
        Some(ExhaustedReason::UsageLimit)
    } else {
        None
    }
}

fn describe(method: &str, error: CallError, timeout: Duration) -> HandshakeError {
    match error {
        CallError::Rpc(e) => {
            HandshakeError { auth: is_auth_error(&e), message: format!("`{method}` failed: {e}") }
        }
        CallError::Closed => format!("it exited during `{method}`").into(),
        CallError::Timeout => {
            format!("no answer to `{method}` within {} s", timeout.as_secs_f32()).into()
        }
    }
}

/// A session that cannot be resumed is an error, worded as Claude Code words
/// it: the core then starts a new one that is told the conversation so far.
/// Starting an empty one here would lose it without a word.
fn not_resumed(why: &str) -> String {
    format!("No conversation found to resume: {why}")
}

pub(crate) async fn handshake(
    t: &mut Transport,
    opts: &StartOptions,
    cwd: &Path,
    timeout: Duration,
) -> Result<Setup, HandshakeError> {
    let deadline = Instant::now() + timeout;
    let init = t
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": {
                    "name": "bhippi-os",
                    "title": "Bhippi OS",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
            deadline,
        )
        .await
        .map_err(|e| describe("initialize", e, timeout))?;
    if init.get("protocolVersion").and_then(Value::as_u64) != Some(1) {
        return Err(format!(
            "it speaks ACP protocol version {}, only version 1 is supported",
            init.get("protocolVersion").unwrap_or(&Value::Null)
        )
        .into());
    }
    // Agents that keep a token from their own sign-in (Grok Build's
    // `cached_token`) want `authenticate` before `session/new`. Interactive
    // methods (browser or terminal sign-in) are left to the user.
    if let Some(method_id) = map::cached_auth_method(&init) {
        match t.call("authenticate", json!({ "methodId": method_id }), deadline).await {
            Ok(_) => {}
            // An agent that does not need it after all: `session/new` decides.
            Err(CallError::Rpc(e)) if !is_auth_error(&e) => {}
            Err(e) => return Err(describe("authenticate", e, timeout)),
        }
    }
    let caps = init.get("agentCapabilities").unwrap_or(&Value::Null);
    let can_load = caps.get("loadSession").and_then(Value::as_bool).unwrap_or(false);
    let can_resume = caps.pointer("/sessionCapabilities/resume").is_some_and(Value::is_object);
    let http_mcp = caps.pointer("/mcpCapabilities/http").and_then(Value::as_bool).unwrap_or(false);
    let images =
        caps.pointer("/promptCapabilities/image").and_then(Value::as_bool).unwrap_or(false);

    let mut warnings = Vec::new();
    let unattached = opts.mcp_servers.iter().filter(|s| s.stdio.is_none()).count();
    if unattached > 0 && !http_mcp {
        warnings.push(format!(
            "the agent cannot connect to HTTP MCP servers; {unattached} server(s) were not attached"
        ));
    }
    let mcp = map::mcp_servers(&opts.mcp_servers, http_mcp);
    let cwd = cwd.to_string_lossy();

    if let Some(resume_id) = &opts.resume_id {
        let method = if can_load {
            Some("session/load")
        } else if can_resume {
            Some("session/resume")
        } else {
            None
        };
        match method {
            Some(method) => {
                let params = json!({ "sessionId": resume_id, "cwd": cwd, "mcpServers": mcp });
                match t.call(method, params, deadline).await {
                    Ok(result) => {
                        return Ok(Setup {
                            images,
                            ..Setup::from_response(resume_id.clone(), &result, warnings)
                        });
                    }
                    Err(CallError::Rpc(e)) if !is_auth_error(&e) => {
                        return Err(not_resumed(&e.to_string()).into());
                    }
                    Err(e) => return Err(describe(method, e, timeout)),
                }
            }
            None => return Err(not_resumed("the agent cannot resume sessions").into()),
        }
    }

    let result = t
        .call("session/new", json!({ "cwd": cwd, "mcpServers": mcp }), deadline)
        .await
        .map_err(|e| describe("session/new", e, timeout))?;
    let session_id = result
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or("`session/new` returned no sessionId")?
        .to_owned();
    Ok(Setup { images, ..Setup::from_response(session_id, &result, warnings) })
}

// ---------------------------------------------------------------------------
// Session task
// ---------------------------------------------------------------------------

enum Call {
    Prompt,
    /// A settings change; the text completes "could not …" in an error.
    Setting(&'static str),
}

enum TurnEnd {
    Answered(Result<Value, RpcError>),
    /// Cancelled, and killed: it never confirmed within the grace period.
    Abandoned,
}

/// Goes before a message the user sent while the agent worked.
const STEER_NOTE: &str = "[The user sent the message below while you were working, and your \
     running step was stopped so you could read it. Take it into account now: change or add to \
     your task list if the work changes, then carry on with what is left of the task. Do not \
     start over.]";

#[derive(Default)]
struct Turn {
    request: u64,
    messages: Vec<Segment>,
    current: Option<usize>,
    thinking: Option<Segment>,
    cancel_deadline: Option<Instant>,
}

struct Segment {
    id: String,
    acp_id: Option<String>,
    text: String,
    /// Bytes of `text` sent to the chat so far (a task list written as
    /// text is held back: it goes to the Tasks card).
    shown: usize,
    /// The task list last read from `text`.
    plan: Option<Vec<bhippi_protocol::PlanItem>>,
}

impl Segment {
    fn new(acp_id: Option<&str>) -> Self {
        Self {
            id: new_id(),
            acp_id: acp_id.map(str::to_owned),
            text: String::new(),
            shown: 0,
            plan: None,
        }
    }

    /// Whether a chunk with `acp_id` continues this segment.
    fn continues(&mut self, acp_id: Option<&str>) -> bool {
        match (acp_id, self.acp_id.as_deref()) {
            (None, _) => true,
            (Some(a), Some(b)) => a == b,
            (Some(a), None) => {
                self.acp_id = Some(a.to_owned());
                true
            }
        }
    }
}

impl Turn {
    /// The assistant message a chunk belongs to: a new one after a tool call
    /// or when the agent's `messageId` changes.
    fn message(&mut self, acp_id: Option<&str>) -> &mut Segment {
        let index = match self.current {
            Some(i) if self.messages[i].continues(acp_id) => i,
            _ => {
                self.messages.push(Segment::new(acp_id));
                self.messages.len() - 1
            }
        };
        self.current = Some(index);
        &mut self.messages[index]
    }

    fn thought(&mut self, acp_id: Option<&str>) -> &mut Segment {
        let keep = self.thinking.as_mut().is_some_and(|t| t.continues(acp_id));
        if !keep {
            self.thinking = Some(Segment::new(acp_id));
        }
        self.thinking.get_or_insert_with(|| Segment::new(acp_id))
    }

    /// A tool call separates the text before it from the text after it.
    fn break_text(&mut self) {
        self.current = None;
        self.thinking = None;
    }
}

struct ToolInfo {
    kind: ToolKind,
    title: String,
    /// What a shell command's call runs, from its input.
    command: Option<String>,
}

/// The shell command in a tool call's `rawInput`.
fn raw_command(input: Option<&Value>) -> Option<String> {
    let command = match input?.get("command")? {
        Value::String(s) => s.trim().to_owned(),
        Value::Array(parts) => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
        _ => return None,
    };
    (!command.trim().is_empty()).then_some(command)
}

/// Whether a call is only announced: it does not run yet, and what it will
/// do is not in it.
fn says_too_little(call: &Value) -> bool {
    let input = call.get("rawInput").and_then(Value::as_object);
    call["status"] == "pending"
        && call.get("content").and_then(Value::as_array).is_none_or(Vec::is_empty)
        && input.is_some_and(|input| {
            input.keys().all(|key| key == "cwd")
                || (call["kind"] == "execute" && !input.contains_key("command"))
        })
}

/// Adds what an update says to an announced call.
fn merge_call(call: &mut Value, update: &Value) {
    let (Some(call), Some(update)) = (call.as_object_mut(), update.as_object()) else { return };
    for (key, value) in update {
        let empty = value.is_null() || value.as_object().is_some_and(serde_json::Map::is_empty);
        if !empty {
            call.insert(key.clone(), value.clone());
        }
    }
}

struct PendingApproval {
    approval_id: String,
    rpc_id: Value,
    options: Vec<PermissionChoice>,
}

pub(crate) struct Session {
    t: Transport,
    name: String,
    commands: async_channel::Receiver<SessionCommand>,
    events: async_channel::Sender<AgentEvent>,
    session_id: String,
    model_switch: ModelSwitch,
    effort_config: Option<String>,
    modes: Vec<(String, String)>,
    /// Its modes, when it offers them as a setting: see [`map::mode_option`].
    mode_option: Option<map::ModeOption>,
    /// The mode that setting is on now.
    option_mode: String,
    mode: PermissionMode,
    turn: Option<Turn>,
    queued: VecDeque<UserInput>,
    /// Messages the user sent into the running turn, with their ids. ACP has
    /// no way to add to a running prompt, so the turn is cancelled at its
    /// next step and they go as the next prompt, with a note to carry on.
    steers: Vec<(UserInput, String)>,
    approvals: Vec<PendingApproval>,
    calls: HashMap<u64, Call>,
    tools: HashMap<String, ToolInfo>,
    /// Calls announced before the agent had written what they do (OpenCode):
    /// shown once that is known, or once they run.
    announced: HashMap<String, Value>,
    /// Tool calls started and not yet ended, in start order.
    open_tools: Vec<String>,
    /// Running shell commands shown as background tasks (tool call id →
    /// started, Unix ms), so every provider's commands appear in the
    /// Background tasks list as Claude's do.
    command_tasks: HashMap<String, i64>,
    /// The agent takes `image` prompt blocks.
    images: bool,
    /// The app's standing guidance, sent once ahead of a new session's
    /// first prompt (ACP has no system prompt field).
    instructions: Option<String>,
    /// The task list as last reported in this turn.
    plan: Option<Vec<bhippi_protocol::PlanItem>>,
    /// Calls of the agent's own task-list tool in this turn (not shown).
    plan_tools: Vec<String>,
}

impl Session {
    pub(crate) fn new(
        t: Transport,
        setup: Setup,
        name: String,
        commands: async_channel::Receiver<SessionCommand>,
        events: async_channel::Sender<AgentEvent>,
    ) -> Self {
        let session = Self {
            t,
            name,
            commands,
            events,
            session_id: setup.session_id,
            model_switch: setup.model_switch,
            effort_config: setup.effort_config,
            modes: setup.modes,
            option_mode: setup.mode_option.as_ref().map(|o| o.1.clone()).unwrap_or_default(),
            mode_option: setup.mode_option.map(|(id, now, modes)| {
                let start = map::working_mode(&now, &modes);
                (id, start, modes)
            }),
            mode: PermissionMode::Ask,
            turn: None,
            queued: VecDeque::new(),
            steers: Vec::new(),
            approvals: Vec::new(),
            calls: HashMap::new(),
            tools: HashMap::new(),
            announced: HashMap::new(),
            open_tools: Vec::new(),
            command_tasks: HashMap::new(),
            images: setup.images,
            instructions: None,
            plan: None,
            plan_tools: Vec::new(),
        };
        for warning in setup.warnings {
            session.warn(warning);
        }
        session
    }

    /// Applies the model and mode the session was started with.
    pub(crate) fn apply_options(&mut self, opts: &StartOptions) {
        if let Some(model) = &opts.model {
            self.set_model(model);
        }
        // After the model, whose change may reset it. Agents without a
        // `thought_level` option cannot take an effort: the value is ignored.
        if let Some(effort) = opts.reasoning_effort.as_ref().filter(|e| !e.is_empty())
            && let Some(config_id) = &self.effort_config
        {
            let id = self.t.request(
                "session/set_config_option",
                json!({ "sessionId": self.session_id, "configId": config_id, "value": effort }),
            );
            self.calls.insert(id, Call::Setting("set the reasoning effort"));
        }
        let left_planning =
            self.mode_option.as_ref().is_some_and(|(_, start, _)| *start != self.option_mode);
        if opts.mode != PermissionMode::Ask || left_planning {
            self.set_mode(opts.mode);
        }
        // An unsupported or failed resume falls back to session/new. Only
        // a session we actually resumed already received the instructions.
        if opts.resume_id.as_deref() != Some(self.session_id.as_str()) {
            // The task-list guidance names Claude Code's tools; these
            // agents have others or none, so they get wording that also
            // allows a list written as text (read by `plan_text`).
            self.instructions = opts
                .instructions
                .as_deref()
                .map(|text| match text.strip_prefix(bhippi_protocol::PLAN_GUIDANCE) {
                    Some(rest) => format!("{}{rest}", crate::plan_text::GUIDE),
                    None => text.to_string(),
                })
                .filter(|text| !text.trim().is_empty());
        }
    }

    fn emit(&self, event: AgentEvent) {
        // Unbounded: fails only when nobody listens any more.
        let _ = self.events.try_send(event);
    }

    fn status(&self, status: ChatStatus) {
        self.emit(AgentEvent::Status { status });
    }

    fn warn(&self, message: impl Into<String>) {
        self.emit(AgentEvent::Error { message: message.into(), fatal: false });
    }

    pub(crate) async fn run(mut self) {
        loop {
            let cancel_deadline = self.turn.as_ref().and_then(|t| t.cancel_deadline);
            tokio::select! {
                biased;
                message = self.t.incoming.recv() => match message {
                    Some(message) => self.on_message(message),
                    None => {
                        self.on_agent_gone().await;
                        break;
                    }
                },
                command = self.commands.recv() => match command {
                    Ok(SessionCommand::Dispose) | Err(_) => break,
                    Ok(command) => self.on_command(command),
                },
                () = sleep_until(cancel_deadline) => {
                    // It does not stop, so it is made to: an idle chat must
                    // have nothing running behind it. The core resumes the
                    // session with the next message and sends again what the
                    // agent had not read.
                    self.commands.close();
                    self.t.shutdown().await;
                    self.steers.clear();
                    self.queued.clear();
                    self.finish_turn(TurnEnd::Abandoned);
                    break;
                }
            }
        }
        self.commands.close();
        self.t.shutdown().await;
        // Dropping `self.events` closes the event channel now that the CLI is gone.
    }

    // -- agent → client -----------------------------------------------------

    fn on_message(&mut self, message: Incoming) {
        match message {
            Incoming::Response { id, result } => match self.calls.remove(&id) {
                Some(Call::Prompt) => {
                    if self.turn.as_ref().is_some_and(|t| t.request == id) {
                        self.finish_turn(TurnEnd::Answered(result));
                    }
                }
                Some(Call::Setting(what)) => {
                    if let Err(e) = result {
                        self.warn(format!("{} could not {what}: {e}", self.name));
                    }
                }
                None => {}
            },
            Incoming::Notification { method, params } => {
                let ours = params
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .is_none_or(|id| id == self.session_id);
                if method == "session/update"
                    && ours
                    && let Some(update) = params.get("update")
                {
                    self.on_update(update);
                }
            }
            Incoming::Request { id, method, params } => {
                if method == "session/request_permission" {
                    self.on_permission(id, &params);
                } else {
                    self.t.reply_unsupported(&id, &method);
                }
            }
        }
    }

    fn on_update(&mut self, update: &Value) {
        let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) else { return };
        let acp_id = update.get("messageId").and_then(Value::as_str);
        match kind {
            "agent_message_chunk" | "agent_thought_chunk" => {
                let Some(text) = update.get("content").and_then(map::block_text) else { return };
                // Chunks outside a turn (late after a cancel) have no message to join.
                let Some(turn) = self.turn.as_mut() else { return };
                if text.is_empty() {
                    return;
                }
                if kind == "agent_message_chunk" {
                    let message = turn.message(acp_id);
                    message.text.push_str(&text);
                    // A task list written as text (agents without a
                    // task-list tool) feeds the Tasks card and is kept out
                    // of the chat.
                    let mut events = Vec::new();
                    if message.text.contains("Plan:") {
                        let plan = crate::plan_text::parse(&message.text);
                        if plan.is_some() && plan != message.plan {
                            message.plan.clone_from(&plan);
                            events.extend(plan.map(|items| AgentEvent::PlanUpdate { items }));
                        }
                    }
                    let shown = crate::plan_text::shown_while_streaming(&message.text);
                    if shown.len() > message.shown {
                        let text = shown[message.shown..].to_owned();
                        message.shown = shown.len();
                        events.push(AgentEvent::MessageDelta {
                            message_id: message.id.clone(),
                            text,
                        });
                    }
                    for event in events {
                        if let AgentEvent::PlanUpdate { items } = &event {
                            self.plan = Some(items.clone());
                        }
                        self.emit(event);
                    }
                } else {
                    let thought = turn.thought(acp_id);
                    let event = AgentEvent::ThinkingDelta { message_id: thought.id.clone(), text };
                    self.emit(event);
                }
            }
            "tool_call" => self.on_tool(update, true),
            "tool_call_update" => self.on_tool(update, false),
            "plan" => {
                let items = map::plan_items(update.get("entries").unwrap_or(&Value::Null));
                self.plan = Some(items.clone());
                self.emit(AgentEvent::PlanUpdate { items });
            }
            "usage_update" => {
                if let Some(event) = map::usage_from_update(update) {
                    self.emit(event);
                }
            }
            // The agent's slash commands (sent back as prompt text `/name args`).
            "available_commands_update" => {
                let commands = map::available_commands(update);
                self.emit(AgentEvent::CommandsAvailable { commands });
            }
            // OpenCode, about its `/compact` and the compacting it does by itself.
            "session_info_update" => {
                if let Some(event) = map::compaction(update) {
                    self.emit(event);
                }
            }
            // user_message_chunk (history replay), modes, ... carry nothing
            // the event stream models yet.
            _ => {}
        }
    }

    fn on_tool(&mut self, update: &Value, is_new: bool) {
        let Some(id) = update.get("toolCallId").and_then(Value::as_str) else { return };
        // A call that says too little so far waits for its next update.
        let mut whole = None;
        if let Some(mut call) = self.announced.remove(id) {
            merge_call(&mut call, update);
            whole = Some(call);
        } else if !self.tools.contains_key(id) && says_too_little(update) {
            whole = Some(update.clone());
        }
        if let Some(call) = whole.as_ref().filter(|call| says_too_little(call)) {
            self.announced.insert(id.to_owned(), call.clone());
            return;
        }
        let update = whole.as_ref().unwrap_or(update);
        let kind = update.get("kind").and_then(Value::as_str);
        let title = update.get("title").and_then(Value::as_str);
        // The agent's own task-list tool: its list goes to the Tasks card,
        // and the call is not shown as a step in the chat.
        if self.plan_tools.iter().any(|t| t == id) {
            return;
        }
        if !self.tools.contains_key(id)
            && let Some(items) = update
                .get("rawInput")
                .and_then(|input| crate::plan_text::from_tool(title.unwrap_or_default(), input))
        {
            self.plan_tools.push(id.to_owned());
            self.plan = Some(items.clone());
            self.emit(AgentEvent::PlanUpdate { items });
            return;
        }
        let open = self.open_tools.iter().any(|t| t == id);
        let known = self.tools.contains_key(id);

        if is_new || !known {
            // A start, or an update for a call we never saw start.
            if let Some(turn) = self.turn.as_mut() {
                turn.break_text();
            }
            let info = ToolInfo {
                kind: map::tool_kind_titled(kind, title),
                title: title.unwrap_or("Tool").to_owned(),
                command: raw_command(update.get("rawInput")),
            };
            if !open {
                self.emit(AgentEvent::ToolStart {
                    tool_call_id: id.to_owned(),
                    kind: info.kind,
                    title: info.title.clone(),
                    input: map::compact_json(update.get("rawInput")),
                });
                self.open_tools.push(id.to_owned());
                if info.kind == ToolKind::Bash {
                    self.start_command_task(id, &info.title, update.get("rawInput"));
                }
            }
            self.tools.insert(id.to_owned(), info);
        } else {
            if !open {
                return; // Updates after the end change nothing we show.
            }
            if let Some(info) = self.tools.get_mut(id) {
                if let Some(kind) = kind {
                    info.kind = map::tool_kind(Some(kind));
                }
                if let Some(title) = title {
                    info.title = title.to_owned();
                }
                if let Some(command) = raw_command(update.get("rawInput")) {
                    info.command = Some(command);
                }
            }
        }

        let content = update.get("content").filter(|c| !c.is_null());
        let rendered = content.and_then(map::tool_content_text);
        match update.get("status").and_then(Value::as_str) {
            Some(status @ ("completed" | "failed")) => {
                let ok = status == "completed";
                let output = rendered.or_else(|| map::compact_json(update.get("rawOutput")));
                self.open_tools.retain(|t| t != id);
                self.emit(AgentEvent::ToolEnd { tool_call_id: id.to_owned(), ok, output });
                self.end_command_task(
                    id,
                    if ok { TaskStatus::Completed } else { TaskStatus::Failed },
                );
                if ok {
                    for (path, change) in content.map(map::diff_changes).unwrap_or_default() {
                        self.emit(AgentEvent::FileChanged { path, change });
                    }
                }
                // A step ended: the moment to hand over a message that waits.
                if !self.steers.is_empty() && self.open_tools.is_empty() {
                    self.cancel_turn();
                }
            }
            _ => {
                if let Some(output) = rendered {
                    self.emit(AgentEvent::ToolUpdate { tool_call_id: id.to_owned(), output });
                }
            }
        }
    }

    /// A shell command started: it shows in Background tasks while it runs.
    fn start_command_task(&mut self, id: &str, title: &str, input: Option<&Value>) {
        let command = raw_command(input).unwrap_or_else(|| title.to_owned());
        let started = bhippi_protocol::now_ms();
        self.command_tasks.insert(id.to_owned(), started);
        self.emit(AgentEvent::TaskStarted {
            task_id: command_task_id(id),
            kind: TaskKind::Command,
            description: input
                .and_then(|v| v["description"].as_str())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or(command),
            subagent_type: None,
            model: None,
            started_at_ms: Some(started),
            stoppable: false,
        });
    }

    /// A shell command ended (or the turn did): it moves to Finished.
    fn end_command_task(&mut self, id: &str, status: TaskStatus) {
        if let Some(started) = self.command_tasks.remove(id) {
            let duration_ms = u64::try_from(bhippi_protocol::now_ms().saturating_sub(started)).ok();
            self.emit(AgentEvent::TaskEnded {
                task_id: command_task_id(id),
                status,
                duration_ms,
                summary: None,
            });
        }
    }

    fn on_permission(&mut self, rpc_id: Value, params: &Value) {
        // The call that is asked about is shown with the question.
        let asked = params.pointer("/toolCall/toolCallId").and_then(Value::as_str);
        if let Some(mut call) = asked.and_then(|id| self.announced.remove(id)) {
            merge_call(&mut call, &params["toolCall"]);
            call["status"] = "in_progress".into();
            self.on_tool(&call, true);
        }
        // Stopped, or no turn at all: nothing is allowed any more, whatever
        // the mode says.
        if self.turn.as_ref().is_none_or(|t| t.cancel_deadline.is_some()) {
            self.t.reply(&rpc_id, map::cancelled_outcome());
            return;
        }
        let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
        let tool_call_id = tool_call.get("toolCallId").and_then(Value::as_str).map(str::to_owned);
        let known = tool_call_id.as_ref().and_then(|id| self.tools.get(id));
        let kind = match tool_call.get("kind").and_then(Value::as_str) {
            Some(kind) => map::tool_kind(Some(kind)),
            None => known.map_or(ToolKind::Other, |t| t.kind),
        };
        let title = tool_call
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| known.map(|t| t.title.clone()))
            .unwrap_or_else(|| "Permission requested".to_owned());
        // A command is shown (and matched with the user's allow rules) as
        // what will run; the agent's title may be shortened or a description.
        let title = if kind == ToolKind::Bash {
            raw_command(tool_call.get("rawInput"))
                .or_else(|| known.and_then(|t| t.command.clone()))
                .unwrap_or_else(|| process::unknown_command(&title))
        } else {
            title
        };
        let detail = tool_call
            .get("content")
            .and_then(map::tool_content_text)
            .or_else(|| map::compact_json(tool_call.get("rawInput")));
        let options = map::permission_options(params.get("options").unwrap_or(&Value::Null));

        // Plan mode on an agent without a plan mode of its own: Bhippi keeps
        // it read-only itself by refusing edits and commands.
        let client_plan = self.mode == PermissionMode::Plan
            && map::find_mode(&self.modes, PermissionMode::Plan).is_none();
        let automatic = match self.mode {
            PermissionMode::FullAuto => Some(ApprovalDecision::AllowOnce),
            PermissionMode::AutoEdit if kind == ToolKind::Edit => Some(ApprovalDecision::AllowOnce),
            PermissionMode::Plan
                if client_plan && matches!(kind, ToolKind::Edit | ToolKind::Bash) =>
            {
                Some(ApprovalDecision::Deny)
            }
            _ => None,
        };
        if let Some(decision) = automatic
            && let Some(option) = map::pick_option(&options, decision)
        {
            self.t.reply(&rpc_id, map::selected_outcome(&option.option_id));
            return;
        }

        let approval_id = new_id();
        self.approvals.push(PendingApproval { approval_id: approval_id.clone(), rpc_id, options });
        self.emit(AgentEvent::ApprovalRequest { approval_id, tool_call_id, kind, title, detail });
        self.status(ChatStatus::Waiting);
    }

    /// The agent's stdout closed: it exited or crashed.
    async fn on_agent_gone(&mut self) {
        let exit = tokio::time::timeout(Duration::from_secs(2), self.t.child.wait()).await;
        let code = exit.ok().and_then(Result::ok).and_then(|status| status.code());
        let stderr = self.t.stderr_tail().await;
        if let Some(turn) = self.turn.take() {
            // Keep what was streamed before the crash.
            self.finish_messages(turn);
        }
        let mut message = format!("{} exited unexpectedly", self.name);
        if let Some(code) = code {
            message.push_str(&format!(" (exit code {code})"));
        }
        if !stderr.is_empty() {
            message.push_str(":\n");
            message.push_str(&stderr);
        }
        self.emit(AgentEvent::Error { message, fatal: true });
        self.status(ChatStatus::Error);
    }

    // -- client → agent -----------------------------------------------------

    fn on_command(&mut self, command: SessionCommand) {
        match command {
            SessionCommand::Send(input) => {
                if self.turn.is_some() {
                    self.queued.push_back(input);
                } else {
                    self.start_turn(input);
                }
            }
            SessionCommand::Steer { input, message_id, now } => {
                if self.turn.is_none() {
                    self.emit(AgentEvent::MessageRead { message_id });
                    self.start_turn(input);
                    return;
                }
                self.steers.push((input, message_id));
                // Between steps (no tool running) or asked for now: break in.
                // Otherwise the running tool finishes first (`on_tool`).
                if now || self.open_tools.is_empty() {
                    self.cancel_turn();
                }
            }
            SessionCommand::Approve { approval_id, decision } => {
                let Some(index) = self.approvals.iter().position(|a| a.approval_id == approval_id)
                else {
                    return;
                };
                let approval = self.approvals.remove(index);
                let outcome = match map::pick_option(&approval.options, decision) {
                    Some(option) => map::selected_outcome(&option.option_id),
                    None => map::cancelled_outcome(),
                };
                self.t.reply(&approval.rpc_id, outcome);
                if self.approvals.is_empty() && self.turn.is_some() {
                    self.status(ChatStatus::Running);
                }
            }
            // This client asks no ACP questions (elicitation is not offered).
            SessionCommand::Answer { .. } => {}
            // Plan approvals are Claude Code's.
            SessionCommand::DecidePlan { .. } => {}
            // With a message waiting this is "Send now": the step stops and
            // the agent reads the message, then carries on.
            SessionCommand::Interrupt => {
                if self.steers.is_empty() {
                    self.queued.clear();
                }
                self.cancel_turn();
            }
            // This protocol has no background tasks to stop.
            SessionCommand::StopTask(_) => {}
            // ACP has no rewind: the core starts a fresh session with a summary.
            SessionCommand::RewindConversation { message_id } => {
                self.emit(AgentEvent::ConversationRewound {
                    message_id,
                    error: Some("this agent cannot rewind its conversation".to_owned()),
                });
            }
            SessionCommand::SetModel(model) => self.set_model(&model),
            SessionCommand::SetMode(mode) => self.set_mode(mode),
            // Paused after the turn by the core; nothing to hold mid-turn.
            SessionCommand::Pause | SessionCommand::Resume => {}
            SessionCommand::Dispose => {} // Handled by `run`.
        }
    }

    fn start_turn(&mut self, input: UserInput) {
        self.plan = None;
        self.plan_tools.clear();
        let mut prompt = Vec::new();
        // A command counts only when nothing stands before it; the
        // instructions wait for the next message.
        let bare = bhippi_protocol::is_compact(&input.text);
        if !bare && let Some(text) = self.instructions.take() {
            prompt.push(json!({ "type": "text", "text": guidance_block(&text) }));
        }
        // Folders (`@dir/`) are named in the text; ACP links name files.
        let (dirs, files): (Vec<_>, Vec<_>) = input.files.iter().partition(|f| f.is_dir());
        let dirs: Vec<std::path::PathBuf> = dirs.into_iter().cloned().collect();
        let text = crate::attach::text_with_files(&input.text, &dirs);
        if !text.is_empty() || files.is_empty() {
            prompt.push(json!({ "type": "text", "text": text }));
        }
        for file in files {
            // Images inline when the agent takes them (`promptCapabilities.image`);
            // otherwise, and for every other file, a `resource_link` (baseline).
            if self.images
                && bhippi_protocol::is_image_path(file)
                && let Ok(image) = crate::attach::load_image(file)
            {
                prompt.push(json!({
                    "type": "image", "mimeType": image.media_type, "data": image.base64(),
                    "uri": map::file_uri(file)
                }));
                continue;
            }
            let name = file
                .file_name()
                .map_or_else(|| file.to_string_lossy(), |n| n.to_string_lossy())
                .into_owned();
            prompt
                .push(json!({ "type": "resource_link", "uri": map::file_uri(file), "name": name }));
        }
        let request = self
            .t
            .request("session/prompt", json!({ "sessionId": self.session_id, "prompt": prompt }));
        self.calls.insert(request, Call::Prompt);
        self.turn = Some(Turn { request, ..Turn::default() });
        self.status(ChatStatus::Running);
    }

    fn cancel_turn(&mut self) {
        let Some(turn) = self.turn.as_mut() else { return };
        if turn.cancel_deadline.is_some() {
            return;
        }
        turn.cancel_deadline = Some(Instant::now() + CANCEL_GRACE);
        self.t.notify("session/cancel", json!({ "sessionId": self.session_id }));
        // ACP: the client must answer every pending permission request as cancelled.
        let was_waiting = !self.approvals.is_empty();
        for approval in std::mem::take(&mut self.approvals) {
            self.t.reply(&approval.rpc_id, map::cancelled_outcome());
        }
        if was_waiting {
            self.status(ChatStatus::Running);
        }
    }

    fn finish_messages(&mut self, turn: Turn) {
        for message in turn.messages {
            let text = crate::plan_text::without_plan(&message.text);
            // Nothing but a task list, and none of it was shown: no message.
            if !text.is_empty() || message.shown > 0 {
                self.emit(AgentEvent::MessageDone { message_id: message.id, text });
            }
        }
    }

    fn finish_turn(&mut self, end: TurnEnd) {
        let Some(turn) = self.turn.take() else { return };
        self.calls.remove(&turn.request);
        let cancelled = turn.cancel_deadline.is_some();
        for approval in std::mem::take(&mut self.approvals) {
            self.t.reply(&approval.rpc_id, map::cancelled_outcome());
        }
        self.finish_messages(turn);
        self.announced.clear();
        for tool_call_id in std::mem::take(&mut self.open_tools) {
            self.end_command_task(&tool_call_id, TaskStatus::Stopped);
            self.emit(AgentEvent::ToolEnd { tool_call_id, ok: false, output: None });
        }
        // Messages sent into the turn go on at once, as one prompt: the chat
        // stays running, and the task list is kept for the agent to change.
        let failed = matches!(&end, TurnEnd::Answered(Err(_))) && !cancelled;
        if !self.steers.is_empty() && !failed {
            if let TurnEnd::Answered(Ok(result)) = &end
                && let Some(usage) = map::usage_from_prompt(result)
            {
                self.emit(usage);
            }
            let plan = self.plan.take();
            let mut texts = Vec::new();
            let mut files = Vec::new();
            for (input, message_id) in std::mem::take(&mut self.steers) {
                self.emit(AgentEvent::MessageRead { message_id });
                texts.push(input.text);
                files.extend(input.files);
            }
            let text = format!("{STEER_NOTE}\n\n{}", texts.join("\n\n"));
            self.start_turn(UserInput { text, files, ..Default::default() });
            self.plan = plan;
            return;
        }
        match end {
            TurnEnd::Answered(Ok(result)) => {
                if let Some(usage) = map::usage_from_prompt(&result) {
                    self.emit(usage);
                }
                let stop = match result.get("stopReason").and_then(Value::as_str) {
                    Some("max_tokens") => Some("reached its output token limit"),
                    Some("max_turn_requests") => Some("reached its request limit for one turn"),
                    Some("refusal") => Some("refused to continue"),
                    _ => None,
                };
                if let Some(why) = stop {
                    self.warn(format!("{} stopped: it {why}.", self.name));
                } else if !cancelled
                    && let Some(items) = self.plan.as_deref().and_then(crate::plan_text::settled)
                {
                    // It finished without the last update of its list.
                    self.emit(AgentEvent::PlanUpdate { items });
                }
                self.status(ChatStatus::Idle);
            }
            // Some agents answer a cancelled prompt with an error.
            TurnEnd::Answered(Err(_)) | TurnEnd::Abandoned if cancelled => {
                self.status(ChatStatus::Idle);
            }
            TurnEnd::Answered(Err(e)) => {
                self.warn(format!("{}: {e}", self.name));
                let reason = if is_auth_error(&e) {
                    Some(ExhaustedReason::AuthExpired)
                } else {
                    limit_reason(&e.message)
                };
                if let Some(reason) = reason {
                    // Lets account switching move the chat to another
                    // account, as it does for Claude and Codex.
                    self.emit(AgentEvent::AccountExhausted { reason, resets_at: None });
                }
                self.status(ChatStatus::Error);
            }
            TurnEnd::Abandoned => self.status(ChatStatus::Idle),
        }
        if let Some(next) = self.queued.pop_front() {
            self.start_turn(next);
        }
    }

    fn set_model(&mut self, model: &str) {
        let id = match &self.model_switch {
            ModelSwitch::ConfigOption(config_id) => self.t.request(
                "session/set_config_option",
                json!({ "sessionId": self.session_id, "configId": config_id, "value": model }),
            ),
            // The older (unstable) method, for agents that listed their
            // models in `models.availableModels`.
            ModelSwitch::SetModel => self.t.request(
                "session/set_model",
                json!({ "sessionId": self.session_id, "modelId": model }),
            ),
            ModelSwitch::None => {
                self.warn(format!("{} does not offer model selection over ACP", self.name));
                return;
            }
        };
        self.calls.insert(id, Call::Setting("switch the model"));
    }

    /// Our mode also drives client-side auto-approval, so it applies even when
    /// the agent has no matching mode of its own.
    fn set_mode(&mut self, mode: PermissionMode) {
        self.mode = mode;
        if let Some((config_id, start, modes)) = &self.mode_option {
            // Plan or not is all such an agent knows: back to where it began.
            let to = map::find_mode(modes, mode).unwrap_or_else(|| start.clone());
            if to != self.option_mode {
                let id = self.t.request(
                    "session/set_config_option",
                    json!({ "sessionId": self.session_id, "configId": config_id, "value": to }),
                );
                self.option_mode = to;
                self.calls.insert(id, Call::Setting("change the mode"));
            }
            let plans = map::find_mode(modes, PermissionMode::Plan).is_some();
            if mode != PermissionMode::Plan || plans {
                return;
            }
        }
        if let Some(mode_id) = map::find_mode(&self.modes, mode) {
            let id = self.t.request(
                "session/set_mode",
                json!({ "sessionId": self.session_id, "modeId": mode_id }),
            );
            self.calls.insert(id, Call::Setting("change the mode"));
        } else if mode == PermissionMode::Plan {
            self.warn(format!(
                "{} has no plan mode of its own; Bhippi refuses its edits and commands while \
                 Plan mode is on.",
                self.name
            ));
        }
    }
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod limit_tests {
    use super::{ExhaustedReason, limit_reason};

    #[test]
    fn limit_messages_are_recognised() {
        assert_eq!(limit_reason("429 Too Many Requests"), Some(ExhaustedReason::RateLimit));
        assert_eq!(
            limit_reason("RESOURCE_EXHAUSTED: quota exceeded for model"),
            Some(ExhaustedReason::Quota)
        );
        assert_eq!(limit_reason("Daily usage limit reached"), Some(ExhaustedReason::UsageLimit));
        assert_eq!(limit_reason("file not found"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_shown_once_it_says_what_it_does() {
        let mut call = json!({ "toolCallId": "c", "title": "shell", "kind": "execute",
            "status": "pending", "rawInput": { "cwd": "C:/x" } });
        assert!(says_too_little(&call));
        merge_call(
            &mut call,
            &json!({ "status": "in_progress", "title": null, "rawInput": { "command": "ls" } }),
        );
        assert!(!says_too_little(&call));
        assert_eq!((&call["title"], &call["rawInput"]["command"]), (&json!("shell"), &json!("ls")));
        let read = |input: Value| json!({ "kind": "read", "status": "pending", "rawInput": input });
        assert!(says_too_little(&read(json!({}))));
        assert!(!says_too_little(&read(json!({ "path": "a.rs" }))));
        // An agent that never sends the input: shown at once, as before.
        assert!(!says_too_little(&json!({ "kind": "read", "status": "pending" })));
    }
}
