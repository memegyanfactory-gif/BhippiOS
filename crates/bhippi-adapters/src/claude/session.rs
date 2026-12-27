//! One live `claude` process in stream-JSON mode: the stdio transport, the
//! startup `initialize` exchange and the task that turns [`SessionCommand`]s
//! into stdin messages and output messages into [`AgentEvent`]s.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, PermissionMode, PlanDecision, SessionCommand,
    ToolKind, UserInput,
};
use serde_json::{Value, json};
use tokio::process::Child;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::stream::{Translator, TurnResult};
use super::{long_command, map};
use crate::process::{self, StderrTail};

/// How long an interrupted turn may take to end before we stop waiting.
const CANCEL_GRACE: Duration = Duration::from_secs(10);
/// After a `result` while a message sent mid-turn may not have been read
/// yet: how long to wait for the CLI to start a turn for it before the
/// turn counts as over.
const STEER_SETTLE: Duration = Duration::from_millis(1500);
/// How long the CLI gets to exit after its stdin closes before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(2);

pub(super) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

// ---------------------------------------------------------------------------
// Transport
// ---------------------------------------------------------------------------

/// Newline-delimited JSON over the child's stdio.
pub(crate) struct Transport {
    /// Dropping this closes the child's stdin.
    out: Option<mpsc::UnboundedSender<String>>,
    /// Ends (yields `None`) when the child's stdout closes.
    incoming: mpsc::UnboundedReceiver<Value>,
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
            match serde_json::from_str::<Value>(line.trim()) {
                Ok(value) if value.is_object() => tx.send(value).is_ok(),
                _ => true,
            }
        }));
        let stderr = StderrTail::spawn(child.stderr.take());
        Ok(Self { out: Some(out), incoming, stderr, child, next_id: 0 })
    }

    fn send(&self, message: &Value) {
        if let Some(out) = &self.out {
            // Fails only once the writer gave up; the closed stdout reports that.
            let _ = out.send(message.to_string());
        }
    }

    /// Sends a control request and returns its id.
    fn request(&mut self, request: Value) -> String {
        self.next_id += 1;
        let id = format!("bhippi-{}", self.next_id);
        self.send(&map::control_request(&id, request));
        id
    }

    /// Sends `initialize` and waits for its answer, refusing anything the CLI
    /// asks meanwhile.
    pub(crate) async fn initialize(&mut self, deadline: Instant) -> Result<Value, StartError> {
        let mut start = json!({ "subtype": "initialize" });
        if let Some(hooks) = long_command::hooks() {
            start["hooks"] = hooks;
        }
        let id = self.request(start);
        loop {
            let message = match tokio::time::timeout_at(deadline, self.incoming.recv()).await {
                Err(_) => return Err(StartError::Timeout),
                Ok(None) => return Err(StartError::Closed),
                Ok(Some(message)) => message,
            };
            match message.get("type").and_then(Value::as_str) {
                Some("control_response") => {
                    if let Some((got, result)) = map::control_response(&message)
                        && got == id
                    {
                        return result.map_err(StartError::Refused);
                    }
                }
                Some("control_request") => {
                    if let Some(request_id) = message.get("request_id").and_then(Value::as_str) {
                        self.send(&map::control_error(request_id, "the session is starting"));
                    }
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
    cancel_deadline: Option<Instant>,
    /// A `result` came while messages sent mid-turn may still be unread:
    /// the turn ends at this time unless the CLI goes on working.
    settle: Option<(Instant, Option<TurnResult>)>,
    /// The turn began for messages that still show as waiting (sent during
    /// the turn before, or put back after a stop) and nothing has come of
    /// it yet. Claude does not always echo such a message: its first work in
    /// this turn says it has read them.
    opens_unread: bool,
}

struct PendingApproval {
    approval_id: String,
    request_id: String,
    input: Value,
    suggestions: Option<Value>,
    /// An `AskUserQuestion` call, answered with `SessionCommand::Answer`.
    questions: Option<Vec<bhippi_protocol::Question>>,
    /// An `ExitPlanMode` call, answered with `SessionCommand::DecidePlan`.
    plan: bool,
}

pub(crate) struct Session {
    t: Transport,
    name: String,
    commands: async_channel::Receiver<SessionCommand>,
    events: async_channel::Sender<AgentEvent>,
    tr: Translator,
    turn: Option<Turn>,
    /// Messages for after the turn; a message sent mid-turn keeps its id.
    queued: VecDeque<(UserInput, Option<String>)>,
    /// Ids of messages sent mid-turn (`Steer`) that Claude has not taken
    /// in yet (no echo, not in a result's `user_message_uuids`).
    unread: Vec<String>,
    approvals: Vec<PendingApproval>,
    /// Our control requests awaiting an answer; the text completes "could not …".
    calls: HashMap<String, &'static str>,
    /// Our `rewind_conversation` requests awaiting an answer: the message each names.
    rewinds: HashMap<String, String>,
    /// Our `stop_task` requests awaiting an answer: the CLI's id of the task.
    task_stops: HashMap<String, String>,
    /// The id of our `interrupt` request while its answer is due.
    interrupt_call: Option<String>,
    /// The user's permission mode (what Resume restores and answers by).
    mode: PermissionMode,
    /// Paused before the next change: the CLI runs in ask-first mode and
    /// its permission requests wait in `held`, unanswered and unshown.
    paused: bool,
    /// `can_use_tool` requests that came while paused, as received.
    held: Vec<Value>,
    /// What the agent wrote where [`long_command`] put a command in a file,
    /// by tool call.
    shortened: HashMap<String, Value>,
}

impl Session {
    pub(crate) fn new(
        t: Transport,
        name: String,
        session_id: String,
        plan: Option<String>,
        commands: async_channel::Receiver<SessionCommand>,
        events: async_channel::Sender<AgentEvent>,
    ) -> Self {
        let mut tr = Translator::new(Some(session_id));
        tr.set_plan(plan);
        Self {
            t,
            name,
            commands,
            events,
            tr,
            turn: None,
            queued: VecDeque::new(),
            unread: Vec::new(),
            approvals: Vec::new(),
            calls: HashMap::new(),
            rewinds: HashMap::new(),
            task_stops: HashMap::new(),
            interrupt_call: None,
            mode: PermissionMode::Ask,
            paused: false,
            held: Vec::new(),
            shortened: HashMap::new(),
        }
    }

    /// The permission mode the session was started in.
    pub(crate) fn with_mode(mut self, mode: PermissionMode) -> Self {
        self.mode = mode;
        self
    }

    /// Holds the agent before its next change: ask-first mode in the CLI
    /// (only for modes that would not ask anyway), requests held.
    fn pause(&mut self) {
        if self.paused {
            return;
        }
        self.paused = true;
        if !matches!(self.mode, PermissionMode::Ask | PermissionMode::Plan) {
            let id = self.t.request(json!({
                "subtype": "set_permission_mode",
                "mode": map::permission_mode_name(PermissionMode::Ask)
            }));
            self.calls.insert(id, "pause before the next change");
        }
    }

    /// Restores the real mode, then answers each held request as that mode
    /// would: allowed if it allows without asking, otherwise the normal card.
    fn resume(&mut self) {
        if !self.paused {
            return;
        }
        self.paused = false;
        if !matches!(self.mode, PermissionMode::Ask | PermissionMode::Plan) {
            self.set_mode(self.mode);
        }
        for message in std::mem::take(&mut self.held) {
            let Some(request_id) = message.get("request_id").and_then(Value::as_str) else {
                continue;
            };
            let request = message.get("request").unwrap_or(&Value::Null);
            let tool = request.get("tool_name").and_then(Value::as_str).unwrap_or_default();
            if mode_allows(self.mode, tool) {
                let input = request.get("input").cloned().unwrap_or(Value::Null);
                self.t.send(&map::allow(request_id, &input, None));
            } else {
                self.on_control_request(&message);
            }
        }
    }

    /// A stopped turn: every held request is denied.
    fn deny_held(&mut self) {
        for message in std::mem::take(&mut self.held) {
            if let Some(request_id) = message.get("request_id").and_then(Value::as_str) {
                self.t.send(&map::deny(request_id, "The user stopped the turn.", true));
            }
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
            let settle_deadline =
                self.turn.as_ref().and_then(|t| t.settle.as_ref().map(|(at, _)| *at));
            tokio::select! {
                biased;
                message = self.t.incoming.recv() => match message {
                    Some(message) => self.on_message(&message),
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
                    // session with the next message and sends again what
                    // Claude had not read.
                    self.commands.close();
                    self.t.shutdown().await;
                    self.queued.clear();
                    let mut out = Vec::new();
                    self.tr.flush(&mut out);
                    self.end_turn(out, None);
                    break;
                }
                () = sleep_until(settle_deadline) => {
                    // The CLI did not go on: the messages were read within
                    // the turn that just ended.
                    for message_id in std::mem::take(&mut self.unread) {
                        self.emit(AgentEvent::MessageRead { message_id });
                    }
                    let result =
                        self.turn.as_mut().and_then(|t| t.settle.take()).and_then(|(_, r)| r);
                    self.end_turn(Vec::new(), result);
                }
            }
        }
        self.commands.close();
        self.t.shutdown().await;
        // Dropping `self.events` closes the event channel now that the CLI is gone.
    }

    // -- CLI → client -------------------------------------------------------

    fn on_message(&mut self, message: &Value) {
        match message.get("type").and_then(Value::as_str) {
            Some("control_request") => self.on_control_request(message),
            Some("control_response") => {
                let Some((id, result)) = map::control_response(message) else { return };
                if self.interrupt_call.as_deref() == Some(id.as_str()) {
                    self.interrupt_call = None;
                    if let Ok(response) = &result {
                        self.after_interrupt(response);
                    }
                }
                if let Some(message_id) = self.rewinds.remove(&id) {
                    let error = result.and_then(|r| map::rewind_outcome(&r)).err();
                    self.emit(AgentEvent::ConversationRewound { message_id, error });
                    return;
                }
                if let Some(native) = self.task_stops.remove(&id) {
                    self.on_task_stop(&native, result.err());
                    return;
                }
                if let Some(what) = self.calls.remove(&id)
                    && let Err(e) = result
                {
                    self.warn(format!("{} could not {what}: {e}", self.name));
                }
            }
            Some("control_cancel_request") => {
                let Some(id) = message.get("request_id").and_then(Value::as_str) else { return };
                let before = self.approvals.len();
                self.approvals.retain(|a| a.request_id != id);
                if before != self.approvals.len() && self.approvals.is_empty() {
                    self.answered();
                }
            }
            _ => {
                // Messages sent mid-turn were still unread: output with no
                // turn of ours is Claude going on with them.
                let expecting = !self.unread.is_empty();
                // Claude took in a message sent mid-turn (its echo, or the
                // result listing it).
                let mut read: Vec<String> =
                    map::replayed_uuid(message).map(str::to_owned).into_iter().collect();
                if message.get("type").and_then(Value::as_str) == Some("result") {
                    read.extend(map::result_message_uuids(message));
                }
                let mut took = false;
                for id in read {
                    if let Some(ix) = self.unread.iter().position(|u| *u == id) {
                        self.unread.remove(ix);
                        self.emit(AgentEvent::MessageRead { message_id: id });
                        took = true;
                    }
                }
                let mut out = Vec::new();
                let result = self.tr.handle(message, &mut out);
                // Claude goes on with messages sent before an interrupt (or
                // at the very end of a turn): their turn runs as ours. Its
                // echo of one of them, or any work, says it started.
                //
                // Claude also starts a turn by itself when background work
                // it waited for ends (a finished command or subagent wakes
                // it): its own thinking, text or tool call with no turn of
                // ours says so. Without this the chat looked stopped while
                // Claude worked on.
                let woke = out.iter().any(|event| {
                    matches!(
                        event,
                        AgentEvent::MessageDelta { .. }
                            | AgentEvent::MessageDone { .. }
                            | AgentEvent::ThinkingDelta { .. }
                            | AgentEvent::ToolStart { .. }
                    )
                });
                if result.is_none()
                    && self.turn.is_none()
                    && (took || expecting && !out.is_empty() || woke)
                {
                    self.turn =
                        Some(Turn { cancel_deadline: None, settle: None, opens_unread: expecting });
                    self.status(ChatStatus::Running);
                }
                // The first work of a turn that began for waiting messages:
                // Claude has them. Without this a message stayed "will read
                // this next" (with Send now) while Claude was answering it.
                if woke
                    && result.is_none()
                    && let Some(turn) = self.turn.as_mut()
                    && turn.opens_unread
                {
                    turn.opens_unread = false;
                    for message_id in std::mem::take(&mut self.unread) {
                        self.emit(AgentEvent::MessageRead { message_id });
                    }
                }
                // Work after a held `result`: the CLI started a turn for a
                // message sent mid-turn. It runs on as part of this turn.
                if result.is_none()
                    && let Some(turn) = self.turn.as_mut()
                    && turn.settle.is_some()
                    && !out.is_empty()
                {
                    turn.settle = None;
                }
                match result {
                    // Messages sent mid-turn may still be unread: hold the
                    // end a moment to see whether the CLI goes on.
                    Some(result)
                        if !self.unread.is_empty()
                            && self.turn.as_ref().is_some_and(|t| t.cancel_deadline.is_none()) =>
                    {
                        for event in out {
                            self.emit(event);
                        }
                        if let Some(turn) = self.turn.as_mut() {
                            turn.settle = Some((Instant::now() + STEER_SETTLE, Some(result)));
                        }
                    }
                    // A result with no turn of ours only adds its events.
                    Some(result) if self.turn.is_some() => self.end_turn(out, Some(result)),
                    _ => {
                        for event in out {
                            self.emit(event);
                        }
                    }
                }
            }
        }
    }

    fn on_control_request(&mut self, message: &Value) {
        let Some(request_id) = message.get("request_id").and_then(Value::as_str) else { return };
        let request = message.get("request").unwrap_or(&Value::Null);
        let subtype = request.get("subtype").and_then(Value::as_str).unwrap_or_default();
        if subtype == "hook_callback"
            && let Some(answer) = long_command::answer(request)
        {
            // An approval card shows the command as the agent wrote it.
            let id = request.pointer("/input/tool_use_id").or_else(|| request.get("tool_use_id"));
            if answer.get("hookSpecificOutput").is_some()
                && let Some(id) = id.and_then(Value::as_str)
                && let Some(asked) = request.pointer("/input/tool_input")
            {
                self.shortened.insert(id.to_owned(), asked.clone());
            }
            self.t.send(&map::control_success(request_id, answer));
            return;
        }
        if subtype != "can_use_tool" {
            // Other hooks, MCP messages, elicitation, dialogs: not served by this client.
            self.t.send(&map::control_error(
                request_id,
                &format!("unsupported control request: {subtype}"),
            ));
            return;
        }
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        if self.turn.as_ref().is_some_and(|t| t.cancel_deadline.is_some()) {
            self.t.send(&map::deny(request_id, "The user interrupted the turn.", true));
            return;
        }
        let tool_name = request.get("tool_name").and_then(Value::as_str).unwrap_or("Tool");
        // Paused: hold changes unanswered (questions and plans still show:
        // they wait on the user anyway).
        if self.paused && !matches!(tool_name, "ExitPlanMode" | "AskUserQuestion") {
            self.held.push(message.clone());
            return;
        }
        let tool_call_id = request.get("tool_use_id").and_then(Value::as_str).map(str::to_owned);
        if tool_name == "ExitPlanMode" {
            let plan = map::exit_plan_text(&input, |path| std::fs::read_to_string(path).ok());
            let approval_id = new_id();
            self.approvals.push(PendingApproval {
                approval_id: approval_id.clone(),
                request_id: request_id.to_owned(),
                input,
                suggestions: None,
                questions: None,
                plan: true,
            });
            self.emit(AgentEvent::PlanApproval { approval_id, tool_call_id, plan });
            self.status(ChatStatus::Waiting);
            return;
        }
        if tool_name == "AskUserQuestion" {
            let questions = map::questions(&input);
            if !questions.is_empty() {
                let question_id = new_id();
                self.approvals.push(PendingApproval {
                    approval_id: question_id.clone(),
                    request_id: request_id.to_owned(),
                    input,
                    suggestions: None,
                    questions: Some(questions.clone()),
                    plan: false,
                });
                self.emit(AgentEvent::Question { question_id, tool_call_id, questions });
                self.status(ChatStatus::Waiting);
                return;
            }
        }
        let asked = tool_call_id.as_deref().and_then(|id| self.shortened.remove(id));
        let shown = asked.as_ref().unwrap_or(&input);
        let known = tool_call_id.as_deref().and_then(|id| self.tr.tool(id));
        // A monitor runs a command as well, under the same rules.
        let kind = match tool_name {
            "Monitor" => ToolKind::Bash,
            _ => known.map_or_else(|| map::tool_kind(tool_name), |t| t.kind),
        };
        // A command's title is all of it: the user (and their allow rules)
        // decide on what will run, not on its first line or a description.
        let command = (kind == ToolKind::Bash).then(|| {
            map::runs(tool_name, shown).map_or_else(
                || process::unknown_command(&map::tool_title(tool_name, shown)),
                str::to_owned,
            )
        });
        let title = command
            .or_else(|| request.get("title").and_then(Value::as_str).map(str::to_owned))
            .or_else(|| known.map(|t| t.title.clone()))
            .unwrap_or_else(|| map::tool_title(tool_name, shown));
        let detail = ["description", "decision_reason"]
            .iter()
            .find_map(|k| request.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()))
            .map(str::to_owned)
            .or_else(|| map::compact_json(Some(shown)));

        let approval_id = new_id();
        self.approvals.push(PendingApproval {
            approval_id: approval_id.clone(),
            request_id: request_id.to_owned(),
            input,
            suggestions: request.get("permission_suggestions").cloned(),
            questions: None,
            plan: false,
        });
        self.emit(AgentEvent::ApprovalRequest { approval_id, tool_call_id, kind, title, detail });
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
                if self.turn.is_some() {
                    self.queued.push_back((input, None));
                } else {
                    self.start_turn(&input, None);
                }
            }
            // Written to the CLI at once: in stream-json input mode it reads
            // further user messages while a turn runs and takes them in at
            // its next step (or right after the turn, as a turn of its own).
            SessionCommand::Steer { input, message_id, now } => match self.turn.as_mut() {
                Some(turn) if turn.cancel_deadline.is_none() => {
                    let session_id = self.tr.session_id().unwrap_or_default().to_owned();
                    self.t.send(&map::steer_message(&input, &session_id, &message_id, now));
                    self.unread.push(message_id);
                    // A held end is no end yet: this message gets its answer.
                    if let Some((_, result)) = turn.settle.take() {
                        turn.settle = Some((Instant::now() + STEER_SETTLE, result));
                    }
                }
                // The turn is being interrupted: it goes right after.
                Some(_) => self.queued.push_back((input, Some(message_id))),
                None => self.start_turn(&input, Some(message_id)),
            },
            SessionCommand::Approve { approval_id, decision } => {
                let Some(index) = self
                    .approvals
                    .iter()
                    .position(|a| a.approval_id == approval_id && a.questions.is_none() && !a.plan)
                else {
                    return;
                };
                let approval = self.approvals.remove(index);
                let reply = match decision {
                    ApprovalDecision::AllowOnce => {
                        map::allow(&approval.request_id, &approval.input, None)
                    }
                    ApprovalDecision::AllowAlways => map::allow(
                        &approval.request_id,
                        &approval.input,
                        approval.suggestions.as_ref(),
                    ),
                    ApprovalDecision::Deny => {
                        map::deny(&approval.request_id, "The user denied this action.", false)
                    }
                };
                self.t.send(&reply);
                self.answered();
            }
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
                let reply = match answers.filter(|a| a.iter().any(|a| !a.is_empty())) {
                    Some(answers) => map::answer_questions(
                        &pending.request_id,
                        &pending.input,
                        &questions,
                        &answers,
                    ),
                    None => map::deny(
                        &pending.request_id,
                        "The user skipped the question without answering.",
                        false,
                    ),
                };
                self.t.send(&reply);
                self.answered();
            }
            SessionCommand::DecidePlan { approval_id, decision } => {
                let Some(index) =
                    self.approvals.iter().position(|a| a.approval_id == approval_id && a.plan)
                else {
                    return;
                };
                let pending = self.approvals.remove(index);
                let reply = match decision {
                    PlanDecision::Approve { mode } => {
                        map::allow_plan(&pending.request_id, &pending.input, mode)
                    }
                    PlanDecision::KeepPlanning { feedback } => {
                        let feedback = feedback.trim();
                        let message = if feedback.is_empty() {
                            "The user wants to keep planning: stay in plan mode and refine the plan."
                        } else {
                            feedback
                        };
                        map::deny(&pending.request_id, message, false)
                    }
                };
                self.t.send(&reply);
                self.answered();
            }
            SessionCommand::Interrupt => {
                // Messages Claude has not read yet stay in its input (and
                // ours, for after the turn): it reads them right after the
                // interrupt, as a turn of their own.
                self.deny_held();
                self.interrupt();
            }
            SessionCommand::Pause => self.pause(),
            SessionCommand::Resume => self.resume(),
            SessionCommand::StopTask(task_id) => {
                if let Some(native) = self.tr.native_task_id(&task_id) {
                    let id = self.t.request(json!({ "subtype": "stop_task", "task_id": native }));
                    self.task_stops.insert(id, native);
                } else {
                    self.warn("That background task has not started yet or is already over.");
                }
            }
            SessionCommand::SetModel(model) => {
                let id = self.t.request(json!({ "subtype": "set_model", "model": model }));
                self.calls.insert(id, "switch the model");
            }
            SessionCommand::SetMode(mode) => {
                self.mode = mode;
                // While paused the CLI stays ask-first; Resume applies it.
                if !self.paused {
                    self.set_mode(mode);
                }
            }
            SessionCommand::RewindConversation { message_id } => {
                if self.turn.is_some() || !self.queued.is_empty() {
                    self.emit(AgentEvent::ConversationRewound {
                        message_id,
                        error: Some("a turn is running".to_owned()),
                    });
                    return;
                }
                let id = self.t.request(map::rewind_conversation_request(&message_id));
                self.rewinds.insert(id, message_id);
            }
            SessionCommand::Dispose => {} // Handled by `run`.
        }
    }

    fn set_mode(&mut self, mode: PermissionMode) {
        let id = self.t.request(json!({
            "subtype": "set_permission_mode",
            "mode": map::permission_mode_name(mode)
        }));
        self.calls.insert(id, "change the permission mode");
    }

    /// The CLI answered a `stop_task`: the task ends here at once, also when
    /// the CLI says it runs no such task (else its row could never go).
    fn on_task_stop(&mut self, native: &str, error: Option<String>) {
        let gone = error.as_deref().is_some_and(map::task_is_gone);
        if let Some(error) = error.filter(|_| !gone) {
            return self.warn(format!("{} could not stop the background task: {error}", self.name));
        }
        let mut out = Vec::new();
        self.tr.task_stopped(native, gone, &mut out);
        for event in out {
            self.emit(event);
        }
    }

    /// Starts a turn with `input`. `message_id`: it was sent mid-turn (and
    /// shows as waiting until Claude takes it in).
    fn start_turn(&mut self, input: &UserInput, message_id: Option<String>) {
        let session_id = self.tr.session_id().unwrap_or_default().to_owned();
        let opens_unread = message_id.is_some();
        match message_id {
            Some(id) => {
                self.t.send(&map::steer_message(input, &session_id, &id, false));
                self.unread.push(id);
            }
            None => self.t.send(&map::user_message(input, &session_id)),
        }
        self.turn = Some(Turn { cancel_deadline: None, settle: None, opens_unread });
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
                let why = "The user stopped the background work's request.";
                self.t.send(&map::deny(&approval.request_id, why, true));
            }
            return self.answered();
        }
        let Some(turn) = self.turn.as_mut() else { return };
        if turn.cancel_deadline.is_some() {
            return;
        }
        turn.cancel_deadline = Some(Instant::now() + CANCEL_GRACE);
        let id = self.t.request(json!({ "subtype": "interrupt" }));
        self.calls.insert(id.clone(), "interrupt the turn");
        self.interrupt_call = Some(id);
        let was_waiting = !self.approvals.is_empty();
        for approval in std::mem::take(&mut self.approvals) {
            self.t.send(&map::deny(&approval.request_id, "The user interrupted the turn.", true));
        }
        if was_waiting {
            self.status(ChatStatus::Running);
        }
    }

    /// Emits the turn's last events and its final status, then starts the next
    /// queued input. `result` is `None` when the CLI had to be killed.
    fn end_turn(&mut self, out: Vec<AgentEvent>, result: Option<TurnResult>) {
        let Some(turn) = self.turn.take() else { return };
        let cancelled = turn.cancel_deadline.is_some();
        self.shortened.clear();
        for approval in std::mem::take(&mut self.approvals) {
            self.t.send(&map::deny(&approval.request_id, "The turn ended.", true));
        }
        for event in out {
            self.emit(event);
        }
        match result {
            Some(TurnResult { error: Some(error), exhausted }) if !cancelled => {
                self.warn(format!("{}: {error}", self.name));
                if let Some((reason, resets_at)) = exhausted {
                    self.emit(AgentEvent::AccountExhausted { reason, resets_at });
                }
                self.status(ChatStatus::Error);
            }
            // Success, an interrupted turn (which may end as an error), or an
            // interrupt the CLI never confirmed.
            _ => self.status(ChatStatus::Idle),
        }
        if let Some((next, message_id)) = self.queued.pop_front() {
            self.start_turn(&next, message_id);
        }
    }

    /// The CLI answered our `interrupt`. Messages sent mid-turn that it
    /// lists under `still_queued` survive and run right after (they stay
    /// waiting until Claude takes them in); the others were already taken
    /// in by the stopped turn. An answer without the list says nothing.
    fn after_interrupt(&mut self, response: &Value) {
        let Some(still_queued) = map::still_queued(response) else { return };
        let (waiting, taken): (Vec<String>, Vec<String>) =
            std::mem::take(&mut self.unread).into_iter().partition(|id| still_queued.contains(id));
        self.unread = waiting;
        for message_id in taken {
            self.emit(AgentEvent::MessageRead { message_id });
        }
    }
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// Whether `mode` lets `tool` run without asking (what Resume answers held
/// requests by). Modes that leave it to the agent ("auto") ask the user.
fn mode_allows(mode: PermissionMode, tool: &str) -> bool {
    match mode {
        PermissionMode::FullAuto => true,
        PermissionMode::AutoEdit => {
            matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit")
        }
        PermissionMode::Ask | PermissionMode::Auto | PermissionMode::Plan => false,
    }
}
