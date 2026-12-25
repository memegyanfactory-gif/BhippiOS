//! One live `codex app-server` process: the JSON-RPC transport, the startup
//! exchange and the task that turns [`SessionCommand`]s into requests and
//! server messages into [`AgentEvent`]s.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use bhippi_protocol::{
    AgentEvent, ChatStatus, ExhaustedReason, PermissionMode, SessionCommand, ToolKind, UserInput,
};
use serde_json::{Value, json};
use tokio::process::Child;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::map;
use super::stream::{Translator, TurnEnd};
use crate::acp::wire::{self, Incoming, METHOD_NOT_FOUND};
use crate::process::{self, StderrTail};

/// How long an interrupted turn may take to end before the CLI is killed.
const CANCEL_GRACE: Duration = Duration::from_secs(10);
/// How long the CLI gets to exit after its stdin closes before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(2);

// ---------------------------------------------------------------------------
// Transport
// ---------------------------------------------------------------------------

/// Newline-delimited JSON-RPC over the child's stdio. Codex omits the
/// `"jsonrpc"` field and accepts it when present (verified).
pub(crate) struct Transport {
    /// Dropping this closes the child's stdin.
    out: Option<mpsc::UnboundedSender<String>>,
    /// Ends (yields `None`) when the child's stdout closes.
    incoming: mpsc::UnboundedReceiver<Incoming>,
    stderr: StderrTail,
    child: Child,
    next_id: u64,
}

pub(crate) enum StartError {
    /// The CLI exited or closed stdout.
    Closed,
    Timeout,
    Refused(String),
}

impl Transport {
    pub(crate) fn new(mut child: Child) -> Result<Self, String> {
        let stdin = child.stdin.take().ok_or("the CLI's stdin is not piped")?;
        let stdout = child.stdout.take().ok_or("the CLI's stdout is not piped")?;
        let out = process::spawn_line_writer(stdin);
        let (tx, incoming) = mpsc::unbounded_channel();
        tokio::spawn(process::read_lines(stdout, move |line| {
            // Malformed lines are skipped: one bad line must not end a session.
            match wire::parse_line(line) {
                Some(message) => tx.send(message).is_ok(),
                None => true,
            }
        }));
        let stderr = StderrTail::spawn(child.stderr.take());
        Ok(Self { out: Some(out), incoming, stderr, child, next_id: 0 })
    }

    fn send(&self, line: String) {
        if let Some(out) = &self.out {
            // Fails only once the writer gave up; the closed stdout reports that.
            let _ = out.send(line);
        }
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        self.send(wire::request(self.next_id, method, params));
        self.next_id
    }

    fn respond(&self, id: &Value, result: Value) {
        self.send(wire::response(id, result));
    }

    fn respond_error(&self, id: &Value, code: i64, message: &str) {
        self.send(wire::error_response(id, code, message));
    }

    /// The `initialized` notification, exactly as the schema has it (no params).
    pub(crate) fn initialized(&self) {
        self.send(json!({ "method": "initialized" }).to_string());
    }

    /// Sends a request during startup and waits for its answer, refusing
    /// anything the server asks meanwhile and ignoring notifications.
    pub(crate) async fn call(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value, StartError> {
        let id = self.request(method, params);
        loop {
            let message = match tokio::time::timeout_at(deadline, self.incoming.recv()).await {
                Err(_) => return Err(StartError::Timeout),
                Ok(None) => return Err(StartError::Closed),
                Ok(Some(message)) => message,
            };
            match message {
                Incoming::Response { id: got, result } if got == id => {
                    return result.map_err(|e| StartError::Refused(e.message));
                }
                Incoming::Request { id, .. } => {
                    self.respond_error(&id, METHOD_NOT_FOUND, "the session is starting");
                }
                _ => {}
            }
        }
    }

    pub(crate) async fn stderr_tail(&mut self) -> String {
        self.stderr.text().await
    }

    /// Closes stdin, gives the CLI a moment to exit, then kills it.
    pub(crate) async fn shutdown(&mut self) {
        self.out = None;
        process::terminate(&mut self.child, EXIT_GRACE).await;
    }
}

// ---------------------------------------------------------------------------
// Session task
// ---------------------------------------------------------------------------

struct Turn {
    /// Known from the `turn/start` answer or `turn/started`.
    id: Option<String>,
    /// Set once the user interrupted.
    cancel_deadline: Option<Instant>,
    interrupt_sent: bool,
}

/// Our requests awaiting an answer.
enum Call {
    TurnStart(Option<String>),
    /// `turn/steer` with this input; when refused (the turn just ended, or
    /// an app-server without it) the input runs as the next turn instead.
    Steer(UserInput, String),
    /// For this turn id.
    Interrupt(String),
    RateLimits,
}

struct PendingApproval {
    approval_id: String,
    request_id: Value,
    /// `humanCommand` approvals take only one-time decisions.
    session_allowed: bool,
    /// A user-input request, answered with `SessionCommand::Answer`.
    questions: Option<Vec<bhippi_protocol::Question>>,
}

impl PendingApproval {
    /// The answer that withdraws it: `cancel` for an approval, no answers
    /// for a question.
    fn cancel(&self) -> Value {
        match self.questions {
            Some(_) => json!({ "answers": {} }),
            None => json!({ "decision": "cancel" }),
        }
    }
}

pub(crate) struct Session {
    t: Transport,
    name: String,
    thread_id: String,
    commands: async_channel::Receiver<SessionCommand>,
    events: async_channel::Sender<AgentEvent>,
    tr: Translator,
    turn: Option<Turn>,
    // A refused steer still needs its original acknowledgment on acceptance.
    queued: VecDeque<(UserInput, Option<String>)>,
    approvals: Vec<PendingApproval>,
    calls: HashMap<u64, Call>,
    /// `SetModel` / `SetMode`, sent with the next `turn/start`.
    next_model: Option<String>,
    next_mode: Option<PermissionMode>,
    /// `StartOptions::reasoning_effort`, sent with every `turn/start`.
    effort: Option<String>,
}

impl Session {
    pub(crate) fn new(
        t: Transport,
        name: String,
        thread_id: String,
        effort: Option<String>,
        commands: async_channel::Receiver<SessionCommand>,
        events: async_channel::Sender<AgentEvent>,
    ) -> Self {
        let mut tr = Translator::default();
        tr.set_thread(&thread_id);
        Self {
            t,
            name,
            thread_id,
            commands,
            events,
            tr,
            turn: None,
            queued: VecDeque::new(),
            approvals: Vec::new(),
            calls: HashMap::new(),
            next_model: None,
            next_mode: None,
            effort,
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
        // The latest limit reading, so a usage-limit failure can say when it resets.
        let id = self.t.request("account/rateLimits/read", Value::Null);
        self.calls.insert(id, Call::RateLimits);
        loop {
            let cancel_deadline = self.turn.as_ref().and_then(|t| t.cancel_deadline);
            tokio::select! {
                biased;
                message = self.t.incoming.recv() => match message {
                    Some(message) => self.on_message(message),
                    None => {
                        self.on_cli_gone().await;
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
                    // thread with the next message and sends again what was
                    // still queued here.
                    self.commands.close();
                    self.t.shutdown().await;
                    self.queued.clear();
                    let mut out = Vec::new();
                    self.tr.flush(&mut out);
                    self.tr.stop_subagents(&mut out);
                    self.end_turn(out, None);
                    break;
                }
            }
        }
        self.commands.close();
        self.t.shutdown().await;
        // Dropping `self.events` closes the event channel now that the CLI is gone.
    }

    // -- CLI → client -------------------------------------------------------

    fn on_message(&mut self, message: Incoming) {
        match message {
            Incoming::Response { id, result } => match self.calls.remove(&id) {
                Some(Call::TurnStart(message_id)) => match result {
                    Ok(response) => {
                        if let Some(message_id) = message_id {
                            self.emit(AgentEvent::MessageRead { message_id });
                        }
                        if let Some(id) = response.pointer("/turn/id").and_then(Value::as_str) {
                            self.turn_started(id);
                        }
                    }
                    Err(e) => {
                        let exhausted = map::auth_hint(&e.message)
                            .then_some((ExhaustedReason::AuthExpired, None));
                        let end = TurnEnd {
                            turn_id: None,
                            interrupted: false,
                            error: Some(e.message),
                            exhausted,
                        };
                        self.end_turn(Vec::new(), Some(end));
                    }
                },
                Some(Call::Steer(input, message_id)) => {
                    // Accepted: the model reads it at its next step.
                    if result.is_ok() {
                        self.emit(AgentEvent::MessageRead { message_id });
                    } else {
                        self.send_or_queue(input, Some(message_id));
                    }
                }
                Some(Call::Interrupt(turn_id)) => {
                    // Refused because the turn already ended: nothing to report.
                    if let Err(e) = result
                        && !e.message.trim().eq_ignore_ascii_case("no active turn to interrupt")
                        && self.turn.as_ref().is_some_and(|t| t.id.as_deref() == Some(&turn_id))
                    {
                        self.warn(format!(
                            "{} could not interrupt the turn: {}",
                            self.name, e.message
                        ));
                    }
                }
                Some(Call::RateLimits) => {
                    if let Ok(response) = result
                        && let Some(limits) = self.tr.record_rate_limits(&response)
                    {
                        self.emit(limits);
                    }
                }
                None => {}
            },
            Incoming::Request { id, method, params } => self.on_request(&id, &method, &params),
            Incoming::Notification { method, params } => self.on_notification(&method, &params),
        }
    }

    fn on_notification(&mut self, method: &str, params: &Value) {
        let thread = params.get("threadId").and_then(Value::as_str);
        match method {
            "turn/started" if thread == Some(self.thread_id.as_str()) => {
                if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                    self.turn_started(id);
                }
            }
            "serverRequest/resolved" => {
                // The server withdrew a request (e.g. the turn ended).
                let Some(request_id) = params.get("requestId") else { return };
                let before = self.approvals.len();
                self.approvals.retain(|a| &a.request_id != request_id);
                if before != self.approvals.len() && self.approvals.is_empty() {
                    self.answered();
                }
            }
            _ => {
                let mut out = Vec::new();
                match self.tr.handle(method, params, &mut out) {
                    // A completion with no turn of ours (late after an
                    // abandoned interrupt) only adds its events.
                    Some(end) if self.turn_matches(end.turn_id.as_deref()) => {
                        self.end_turn(out, Some(end));
                    }
                    _ => {
                        for event in out {
                            self.emit(event);
                        }
                    }
                }
            }
        }
    }

    fn turn_matches(&self, id: Option<&str>) -> bool {
        match (&self.turn, id) {
            (None, _) => false,
            (Some(Turn { id: Some(ours), .. }), Some(id)) => ours == id,
            _ => true,
        }
    }

    fn turn_started(&mut self, id: &str) {
        if let Some(turn) = self.turn.as_mut()
            && turn.id.is_none()
        {
            turn.id = Some(id.to_owned());
            self.send_interrupt();
        }
    }

    fn on_request(&mut self, id: &Value, method: &str, params: &Value) {
        if method == "item/tool/requestUserInput" {
            return self.on_user_input(id, params);
        }
        let kind = match method {
            "item/commandExecution/requestApproval" => ToolKind::Bash,
            "item/fileChange/requestApproval" => ToolKind::Edit,
            // User input, MCP elicitation, permission profiles, dynamic tools,
            // token refresh, attestation, legacy v1 approvals: not served.
            _ => {
                self.t.respond_error(
                    id,
                    METHOD_NOT_FOUND,
                    &format!("unsupported request: {method}"),
                );
                return;
            }
        };
        if self.turn.as_ref().is_some_and(|t| t.cancel_deadline.is_some()) {
            self.t.respond(id, json!({ "decision": "cancel" }));
            return;
        }
        let text = |k: &str| params.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        let item_id = text("itemId").map(str::to_owned);
        let known = item_id.as_deref().and_then(|i| self.tr.tool(i));
        let reason = text("reason").map(str::to_owned);
        let (title, detail) = match kind {
            ToolKind::Bash => {
                let title = text("command").map(map::whole_command).unwrap_or_else(|| {
                    process::unknown_command(known.map_or("Run a command", |t| &t.title))
                });
                let detail = reason.or_else(|| text("cwd").map(|cwd| format!("in {cwd}")));
                (title, detail)
            }
            _ => {
                let title = known.map_or_else(|| "Edit files".to_owned(), |t| t.title.clone());
                let detail =
                    reason.or_else(|| known.and_then(|t| map::file_change_diff(&t.changes)));
                (title, detail)
            }
        };
        let approval_id = uuid::Uuid::new_v4().to_string();
        self.approvals.push(PendingApproval {
            approval_id: approval_id.clone(),
            request_id: id.clone(),
            session_allowed: text("kind") != Some("humanCommand"),
            questions: None,
        });
        self.emit(AgentEvent::ApprovalRequest {
            approval_id,
            tool_call_id: item_id,
            kind,
            title,
            detail,
        });
        self.status(ChatStatus::Waiting);
    }

    /// `item/tool/requestUserInput`: the agent asks the user questions.
    fn on_user_input(&mut self, id: &Value, params: &Value) {
        let questions = map::user_input_questions(params);
        if questions.is_empty() || self.turn.as_ref().is_some_and(|t| t.cancel_deadline.is_some()) {
            self.t.respond(id, json!({ "answers": {} }));
            return;
        }
        let question_id = uuid::Uuid::new_v4().to_string();
        self.approvals.push(PendingApproval {
            approval_id: question_id.clone(),
            request_id: id.clone(),
            session_allowed: false,
            questions: Some(questions.clone()),
        });
        let tool_call_id = params.get("itemId").and_then(Value::as_str).map(str::to_owned);
        self.emit(AgentEvent::Question { question_id, tool_call_id, questions });
        self.status(ChatStatus::Waiting);
    }

    /// The CLI's stdout closed: it exited or crashed.
    async fn on_cli_gone(&mut self) {
        let exit = tokio::time::timeout(Duration::from_secs(2), self.t.child.wait()).await;
        let code = exit.ok().and_then(Result::ok).and_then(|status| status.code());
        let stderr = self.t.stderr_tail().await;
        // Keep what was streamed before the crash.
        let mut out = Vec::new();
        self.tr.flush(&mut out);
        self.tr.stop_subagents(&mut out);
        for event in out {
            self.emit(event);
        }
        self.turn = None;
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

    // -- client → CLI -------------------------------------------------------

    fn on_command(&mut self, command: SessionCommand) {
        match command {
            SessionCommand::Send(input) => {
                self.send_or_queue(input, None);
            }
            // `turn/steer` adds input to the running turn; the model reads it
            // at its next step. Before the turn's id is known (or while it
            // is being stopped) the input waits for the next turn.
            SessionCommand::Steer { input, message_id, .. } => {
                let running = self
                    .turn
                    .as_ref()
                    .filter(|t| t.cancel_deadline.is_none())
                    .map(|t| t.id.clone());
                match running {
                    Some(Some(turn_id)) => {
                        let params = map::steer_params(&self.thread_id, &turn_id, &input);
                        let id = self.t.request("turn/steer", params);
                        self.calls.insert(id, Call::Steer(input, message_id));
                    }
                    _ => self.send_or_queue(input, Some(message_id)),
                }
            }
            SessionCommand::Approve { approval_id, decision } => {
                let Some(index) = self
                    .approvals
                    .iter()
                    .position(|a| a.approval_id == approval_id && a.questions.is_none())
                else {
                    return;
                };
                let approval = self.approvals.remove(index);
                let decision = map::approval_decision(decision, approval.session_allowed);
                self.t.respond(&approval.request_id, json!({ "decision": decision }));
                self.answered();
            }
            // Plan approvals are Claude Code's.
            SessionCommand::DecidePlan { .. } => {}
            SessionCommand::Answer { question_id, answers } => {
                let Some(index) = self
                    .approvals
                    .iter()
                    .position(|a| a.approval_id == question_id && a.questions.is_some())
                else {
                    return;
                };
                let pending = self.approvals.remove(index);
                let questions = pending.questions.unwrap_or_default();
                let answers = answers.unwrap_or_default();
                self.t.respond(&pending.request_id, map::user_input_response(&questions, &answers));
                self.answered();
            }
            SessionCommand::Interrupt => {
                // Messages the user sent into the turn run right after it.
                self.queued.retain(|(_, message_id)| message_id.is_some());
                self.interrupt();
            }
            // This protocol has no background tasks to stop.
            SessionCommand::StopTask(_) => {}
            // Not wired to `thread/revert` yet: the core starts a fresh
            // session with a summary instead.
            SessionCommand::RewindConversation { message_id } => {
                self.emit(AgentEvent::ConversationRewound {
                    message_id,
                    error: Some("Codex rewinds are not wired yet".to_owned()),
                });
            }
            // `turn/start` takes both as overrides that stay for later turns.
            SessionCommand::SetModel(model) => self.next_model = Some(model),
            SessionCommand::SetMode(mode) => self.next_mode = Some(mode),
            // Paused after the turn by the core; nothing to hold mid-turn.
            SessionCommand::Pause | SessionCommand::Resume => {}
            SessionCommand::Dispose => {} // Handled by `run`.
        }
    }

    fn send_or_queue(&mut self, input: UserInput, message_id: Option<String>) {
        if self.turn.is_some() {
            self.queued.push_back((input, message_id));
            return;
        }
        let params = map::turn_params(
            &self.thread_id,
            &input,
            self.next_model.take().as_deref(),
            self.next_mode.take(),
            self.effort.as_deref(),
        );
        let id = self.t.request("turn/start", params);
        self.calls.insert(id, Call::TurnStart(message_id));
        self.turn = Some(Turn { id: None, cancel_deadline: None, interrupt_sent: false });
        self.status(ChatStatus::Running);
    }

    /// The user answered a request: the chat goes on, or is idle again when
    /// background work asked with no turn running.
    fn answered(&self) {
        if self.approvals.is_empty() {
            self.status(if self.turn.is_some() { ChatStatus::Running } else { ChatStatus::Idle });
        }
    }

    fn interrupt(&mut self) {
        if self.turn.is_none() && !self.approvals.is_empty() {
            for approval in std::mem::take(&mut self.approvals) {
                self.t.respond(&approval.request_id, approval.cancel());
            }
            return self.answered();
        }
        let Some(turn) = self.turn.as_mut() else { return };
        if turn.cancel_deadline.is_some() {
            return;
        }
        turn.cancel_deadline = Some(Instant::now() + CANCEL_GRACE);
        let was_waiting = !self.approvals.is_empty();
        // `cancel` declines and interrupts the turn on the server too.
        for approval in std::mem::take(&mut self.approvals) {
            self.t.respond(&approval.request_id, approval.cancel());
        }
        if was_waiting {
            self.status(ChatStatus::Running);
        }
        self.send_interrupt();
    }

    /// Sends `turn/interrupt` once the user asked and the turn id is known.
    fn send_interrupt(&mut self) {
        let Some(turn) = self.turn.as_mut() else { return };
        let Some(turn_id) = turn.id.clone() else { return };
        if turn.cancel_deadline.is_none() || turn.interrupt_sent {
            return;
        }
        turn.interrupt_sent = true;
        let params = json!({ "threadId": self.thread_id, "turnId": turn_id });
        let id = self.t.request("turn/interrupt", params);
        self.calls.insert(id, Call::Interrupt(turn_id));
    }

    /// Emits the turn's last events and its final status, then starts the next
    /// queued input. `end` is `None` when the CLI had to be killed.
    fn end_turn(&mut self, out: Vec<AgentEvent>, end: Option<TurnEnd>) {
        let Some(turn) = self.turn.take() else {
            for event in out {
                self.emit(event);
            }
            return;
        };
        let cancelled = turn.cancel_deadline.is_some();
        for approval in std::mem::take(&mut self.approvals) {
            self.t.respond(&approval.request_id, approval.cancel());
        }
        for event in out {
            self.emit(event);
        }
        match end {
            Some(TurnEnd { error: Some(error), exhausted, .. }) if !cancelled => {
                self.warn(format!("{}: {error}", self.name));
                if let Some((reason, resets_at)) = exhausted {
                    self.emit(AgentEvent::AccountExhausted { reason, resets_at });
                }
                self.status(ChatStatus::Error);
            }
            // Success, an interrupted turn, or an interrupt never confirmed.
            _ => self.status(ChatStatus::Idle),
        }
        if let Some((next, message_id)) = self.queued.pop_front() {
            self.send_or_queue(next, message_id);
        }
    }
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}
