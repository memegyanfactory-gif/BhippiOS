//! Turns Claude Code's stream-JSON output messages into [`AgentEvent`]s.
//!
//! Pure and stateful: feed it parsed lines with [`Translator::handle`]. The
//! control protocol (`control_request` / `control_response`) is not handled
//! here but in the session.
//!
//! Verified message shapes (2.1.331): `system/init` (once per turn, first),
//! `stream_event` (Anthropic API stream events, with
//! `--include-partial-messages`), `assistant` (one or more per API message,
//! each with full content blocks; `error` + `is_api_error_message` on API
//! failures), `user` (tool results, `tool_use_result` holds the structured
//! output), `rate_limit_event` (plan limits: see [`map::limit_windows`]),
//! `result` (end of turn).
//!
//! Subagents and background commands become tasks: an `Agent` (or older
//! `Task`) tool call starts a subagent (`TaskStarted`, its id is the tool
//! call's id) and its tool result ends it; messages whose
//! `parent_tool_use_id` names it are its own steps, wrapped in `TaskEvent`.
//! A `Bash` call with `run_in_background` starts a command task. The
//! `system` messages `task_started` (which carries the CLI's own task id,
//! needed by the `stop_task` control request) and `task_notification` (how a
//! background task ended) complete the picture.

use std::collections::HashMap;
use std::time::Instant;

use bhippi_protocol::{
    AgentEvent, ExhaustedReason, FileChange, LimitWindow, TaskKind, TaskStatus, ToolKind,
    background, claude_window_label, now_ms,
};
use serde_json::Value;

use super::map::{self, RateLimit, TaskBoard};

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// One streamed text or thinking block.
struct Segment {
    id: String,
    /// The API message id and block index it came from.
    api_id: String,
    index: u64,
    thinking: bool,
    text: String,
    /// The complete block arrived in an `assistant` message.
    done: bool,
}

#[derive(Clone)]
pub(crate) struct ToolInfo {
    pub name: String,
    pub kind: ToolKind,
    pub title: String,
    pub input: Value,
}

/// A subagent or background command this translator started.
#[derive(Clone)]
struct TaskTrack {
    kind: TaskKind,
    description: String,
    subagent_type: Option<String>,
    model: Option<String>,
    started_at_ms: i64,
    started: Instant,
    /// Keeps running after its tool call returned (and after the turn).
    background: bool,
    /// The CLI's own task id (from `task_started`), for `stop_task`.
    native: Option<String>,
    ended: bool,
}

impl TaskTrack {
    fn started_event(&self, task_id: &str) -> AgentEvent {
        AgentEvent::TaskStarted {
            task_id: task_id.to_owned(),
            kind: self.kind,
            description: self.description.clone(),
            subagent_type: self.subagent_type.clone(),
            model: self.model.clone(),
            started_at_ms: Some(self.started_at_ms),
            stoppable: self.native.is_some() && !self.ended,
        }
    }
}

/// The tool names that run a subagent.
fn is_agent_tool(name: &str) -> bool {
    matches!(name, "Agent" | "Task")
}

/// How a background task ended, in the CLI's words.
struct TaskEnd<'a> {
    /// The CLI's own task id.
    native: Option<&'a str>,
    /// The tool call that started it (our task id).
    tool_use: Option<&'a str>,
    status: Option<&'a str>,
    summary: Option<&'a str>,
    /// What a monitor saw (its notices carry no status).
    event: Option<&'a str>,
    duration_ms: Option<u64>,
}

impl TaskEnd<'_> {
    /// A monitor's report while it goes on watching: `Monitor event: "…"`
    /// with no status. Its last one is the CLI's own words in brackets
    /// ("[Monitor expired after 30m …]").
    fn still_running(&self) -> bool {
        self.status.is_none()
            && self.summary.is_some_and(|s| s.trim_start().starts_with("Monitor event"))
            && !self.event.is_some_and(|e| e.trim_start().starts_with("[Monitor "))
    }
}

fn task_status(status: Option<&str>) -> TaskStatus {
    match status {
        Some("failed" | "error") => TaskStatus::Failed,
        Some("stopped" | "killed" | "cancelled") => TaskStatus::Stopped,
        _ => TaskStatus::Completed,
    }
}

/// What a `result` message said about the turn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TurnResult {
    /// `Some` when the turn failed.
    pub error: Option<String>,
    pub exhausted: Option<(ExhaustedReason, Option<i64>)>,
}

#[derive(Default)]
pub(crate) struct Translator {
    session_id: Option<String>,
    segments: Vec<Segment>,
    /// The API message the stream events currently belong to.
    api_message: Option<String>,
    tools: HashMap<String, ToolInfo>,
    /// Tool calls started and not yet ended, in start order.
    open_tools: Vec<String>,
    tasks: TaskBoard,
    rate_limit: Option<RateLimit>,
    /// Every limit window reported so far: kind → (percent used, reset).
    windows: std::collections::BTreeMap<(usize, String), (f64, Option<i64>)>,
    /// The account's plan, from `initialize`.
    plan: Option<String>,
    /// The turn's API error: (`error` code, HTTP status).
    api_error: Option<(Option<String>, Option<u64>)>,
    context_used: Option<u64>,
    /// Subagents and background commands, by task id (their tool call's id).
    bg: HashMap<String, TaskTrack>,
    /// The CLI's task ids to ours.
    native_tasks: HashMap<String, String>,
    /// Each subagent's own messages, translated like the chat's.
    subs: HashMap<String, Translator>,
}

impl Translator {
    pub(crate) fn new(session_id: Option<String>) -> Self {
        Self { session_id, ..Self::default() }
    }

    pub(crate) fn set_plan(&mut self, plan: Option<String>) {
        self.plan = plan;
    }

    pub(crate) fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub(crate) fn tool(&self, tool_use_id: &str) -> Option<&ToolInfo> {
        self.tools.get(tool_use_id)
    }

    /// The CLI's own id of a running task, for the `stop_task` request.
    pub(crate) fn native_task_id(&self, task_id: &str) -> Option<String> {
        if let Some(track) = self.bg.get(task_id).filter(|t| !t.ended) {
            return track.native.clone();
        }
        self.subs.values().find_map(|sub| sub.native_task_id(task_id))
    }

    /// `task_id` is one of this translator's tasks, or one of its subagents'.
    fn knows_task(&self, task_id: &str) -> bool {
        self.bg.contains_key(task_id) || self.subs.values().any(|s| s.knows_task(task_id))
    }

    /// Hands a subagent's message to the subagent it belongs to (directly,
    /// or through the subagent that started it); false when no task owns it.
    fn route(&mut self, parent: &str, msg: &Value, out: &mut Vec<AgentEvent>) -> bool {
        let owner = if self.bg.contains_key(parent) {
            parent.to_owned()
        } else if let Some(id) =
            self.subs.iter().find(|(_, sub)| sub.knows_task(parent)).map(|(id, _)| id.clone())
        {
            id
        } else {
            return false;
        };
        let sub = self.subs.entry(owner.clone()).or_default();
        let mut inner = Vec::new();
        if owner == parent {
            match msg.get("type").and_then(Value::as_str) {
                Some("assistant") => {
                    if let Some(model) = msg.pointer("/message/model").and_then(Value::as_str)
                        && let Some(track) = self.bg.get_mut(&owner)
                        && track.model.is_none()
                    {
                        track.model = Some(model.to_owned());
                        out.push(track.started_event(&owner));
                    }
                    let sub = self.subs.get_mut(&owner).expect("inserted above");
                    sub.on_assistant(msg, &mut inner);
                }
                Some("user") => sub.on_user(msg, &mut inner),
                _ => {}
            }
        } else {
            sub.route(parent, msg, &mut inner);
        }
        let at_ms = Some(now_ms());
        out.extend(inner.into_iter().map(|event| AgentEvent::TaskEvent {
            task_id: owner.clone(),
            event: Box::new(event),
            at_ms,
        }));
        true
    }

    /// `task_started`: the CLI's id for a task (and the start of a background
    /// task Bhippi has not seen as a tool call).
    fn on_task_started(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) {
        let Some(native) = msg.get("task_id").and_then(Value::as_str) else { return };
        let tool_use = msg.get("tool_use_id").and_then(Value::as_str);
        let id = tool_use.unwrap_or(native).to_owned();
        // A subagent's own background task belongs to that subagent.
        if !self.bg.contains_key(&id)
            && let Some((owner, sub)) = self.subs.iter_mut().find(|(_, s)| s.knows_task(&id))
        {
            let mut inner = Vec::new();
            sub.on_task_started(msg, &mut inner);
            let owner = owner.clone();
            out.extend(inner.into_iter().map(|event| AgentEvent::TaskEvent {
                task_id: owner.clone(),
                event: Box::new(event),
                at_ms: Some(now_ms()),
            }));
            return;
        }
        // Claude Code reports every foreground command's run as a task too;
        // its tool call already shows it. Only commands sent to the
        // background (or subagents) become tasks here.
        let local_bash = msg.get("task_type").and_then(Value::as_str) == Some("local_bash");
        let backgrounded = msg.get("is_backgrounded").and_then(Value::as_bool) == Some(true);
        if local_bash && !backgrounded && !self.bg.contains_key(&id) {
            return;
        }
        self.native_tasks.insert(native.to_owned(), id.clone());
        let description = msg.get("description").and_then(Value::as_str).unwrap_or_default();
        let track = self.bg.entry(id.clone()).or_insert_with(|| TaskTrack {
            kind: if msg.get("task_type").and_then(Value::as_str) == Some("local_bash") {
                TaskKind::Command
            } else {
                TaskKind::Agent
            },
            description: if description.is_empty() {
                "Background task".into()
            } else {
                description.into()
            },
            subagent_type: msg.get("subagent_type").and_then(Value::as_str).map(str::to_owned),
            model: None,
            started_at_ms: now_ms(),
            started: Instant::now(),
            background: true,
            native: None,
            ended: false,
        });
        if msg.get("is_backgrounded").and_then(Value::as_bool) == Some(true) {
            track.background = true;
        }
        track.native = Some(native.to_owned());
        out.push(track.started_event(&id));
    }

    /// `task_notification`: a background task ended.
    fn on_task_notification(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) {
        let text = |key: &str| msg.get(key).and_then(Value::as_str);
        let end = TaskEnd {
            native: text("task_id"),
            tool_use: text("tool_use_id"),
            status: text("status"),
            summary: text("summary"),
            event: text("event"),
            duration_ms: msg.pointer("/usage/duration_ms").and_then(Value::as_u64),
        };
        self.end_task(&end, out);
    }

    /// A background task ended (a `task_notification` message, or a
    /// `<task-notification>` block in a queued user message). Repeats of an
    /// ended task, and tasks this translator never saw, change nothing.
    fn end_task(&mut self, end: &TaskEnd<'_>, out: &mut Vec<AgentEvent>) {
        if end.still_running() {
            return;
        }
        let id = end
            .native
            .and_then(|n| self.native_tasks.get(n).cloned())
            .or_else(|| end.tool_use.map(str::to_owned));
        let Some(id) = id else { return };
        let Some(track) = self.bg.get_mut(&id) else {
            // A subagent's own task.
            if let Some((owner, sub)) = self.subs.iter_mut().find(|(_, s)| s.knows_task(&id)) {
                let mut inner = Vec::new();
                sub.end_task(end, &mut inner);
                let owner = owner.clone();
                out.extend(inner.into_iter().map(|event| AgentEvent::TaskEvent {
                    task_id: owner.clone(),
                    event: Box::new(event),
                    at_ms: Some(now_ms()),
                }));
            }
            return;
        };
        if track.ended {
            return;
        }
        track.ended = true;
        let started = track.started;
        self.close_sub(&id, out);
        let duration_ms = end.duration_ms.or(Some(started.elapsed().as_millis() as u64));
        let summary = end.summary.filter(|s| !s.trim().is_empty()).map(str::to_owned);
        out.push(AgentEvent::TaskEnded {
            task_id: id,
            status: task_status(end.status),
            duration_ms,
            summary,
        });
    }

    /// The user stopped the task the CLI calls `native`, and the CLI said it
    /// is stopped, or (`gone`) that it runs no such task any more.
    pub(crate) fn task_stopped(&mut self, native: &str, gone: bool, out: &mut Vec<AgentEvent>) {
        let end = TaskEnd {
            native: Some(native),
            tool_use: None,
            status: Some("stopped"),
            summary: gone.then_some("It was no longer running."),
            event: None,
            duration_ms: None,
        };
        if self.native_tasks.contains_key(native) {
            return self.end_task(&end, out);
        }
        // A subagent's own task: that subagent knows it by this id.
        for (owner, sub) in &mut self.subs {
            let mut inner = Vec::new();
            sub.task_stopped(native, gone, &mut inner);
            out.extend(inner.into_iter().map(|event| AgentEvent::TaskEvent {
                task_id: owner.clone(),
                event: Box::new(event),
                at_ms: Some(now_ms()),
            }));
        }
    }

    /// Background tasks still running: how many. (The core ends them as
    /// "unknown" when the session goes; this is for tests and logs.)
    #[cfg(test)]
    fn running_tasks(&self) -> usize {
        self.bg.values().filter(|t| !t.ended).count()
    }

    /// A background command's tool result names the CLI's id for it (and
    /// its output file): with it, a later notification that carries only
    /// that id still finds the task, and the task can be stopped.
    fn learn_background_id(
        &mut self,
        id: &str,
        output: Option<&str>,
        structured: Option<&Value>,
        out: &mut Vec<AgentEvent>,
    ) {
        let Some(track) = self.bg.get_mut(id) else { return };
        if track.kind != TaskKind::Command || track.ended || track.native.is_some() {
            return;
        }
        let native = structured
            .and_then(|s| s.get("backgroundTaskId"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| output.and_then(background::background_start).map(|s| s.task_id));
        let Some(native) = native else { return };
        track.native = Some(native.clone());
        self.native_tasks.insert(native, id.to_owned());
        out.push(track.started_event(id));
    }

    /// `<task-notification>` blocks Claude Code queues as a user message when
    /// background work ends (shown to the model; some versions echo it).
    fn on_queued_notifications(&mut self, text: &str, out: &mut Vec<AgentEvent>) {
        for note in background::task_notifications(text) {
            let end = TaskEnd {
                native: note.task_id.as_deref(),
                tool_use: note.tool_use_id.as_deref(),
                status: note.status.as_deref(),
                summary: note.summary.as_deref(),
                event: note.event.as_deref(),
                duration_ms: None,
            };
            self.end_task(&end, out);
        }
    }

    /// Closes what a finished subagent left open (its unfinished tool calls).
    fn close_sub(&mut self, task_id: &str, out: &mut Vec<AgentEvent>) {
        let Some(sub) = self.subs.get_mut(task_id) else { return };
        let mut inner = Vec::new();
        sub.flush(&mut inner);
        let at_ms = Some(now_ms());
        out.extend(inner.into_iter().map(|event| AgentEvent::TaskEvent {
            task_id: task_id.to_owned(),
            event: Box::new(event),
            at_ms,
        }));
    }

    fn start_task(&mut self, id: &str, kind: TaskKind, info: &ToolInfo, out: &mut Vec<AgentEvent>) {
        let input = &info.input;
        let text =
            |key: &str| input.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        let description = match kind {
            TaskKind::Agent => text("description").unwrap_or("Subagent").to_owned(),
            TaskKind::Command => {
                text("description").map_or_else(|| info.title.clone(), str::to_owned)
            }
        };
        let track = TaskTrack {
            kind,
            description,
            subagent_type: text("subagent_type").map(str::to_owned),
            model: text("model").map(str::to_owned),
            started_at_ms: now_ms(),
            started: Instant::now(),
            background: kind == TaskKind::Command
                || input.get("run_in_background").and_then(Value::as_bool) == Some(true),
            native: None,
            ended: false,
        };
        out.push(track.started_event(id));
        self.bg.insert(id.to_owned(), track);
    }

    /// Handles one output message; returns `Some` when it ended the turn.
    /// A `rate_limit_event` with window readings: the account's limits, all
    /// windows seen in this session (a later reading replaces an earlier one).
    fn on_limit_windows(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) {
        let windows = map::limit_windows(msg);
        if windows.is_empty() {
            return;
        }
        for (kind, used, resets_at) in windows {
            self.windows.insert(map::window_rank(&kind), (used, resets_at));
        }
        out.push(AgentEvent::UsageLimits {
            plan: self.plan.clone(),
            windows: self
                .windows
                .iter()
                .map(|((_, kind), (used, resets_at))| LimitWindow {
                    kind: kind.clone(),
                    label: claude_window_label(kind),
                    used_pct: *used,
                    resets_at: *resets_at,
                })
                .collect(),
        });
    }

    pub(crate) fn handle(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) -> Option<TurnResult> {
        let kind = msg.get("type").and_then(Value::as_str)?;
        let from_subagent = msg.get("parent_tool_use_id").is_some_and(|p| !p.is_null());
        if from_subagent && matches!(kind, "assistant" | "user") {
            let parent = msg.get("parent_tool_use_id").and_then(Value::as_str).unwrap_or_default();
            self.route(parent, msg, out);
            return None;
        }
        match kind {
            "system" => match msg.get("subtype").and_then(Value::as_str) {
                Some("init") => {
                    if let Some(id) = msg.get("session_id").and_then(Value::as_str)
                        && self.session_id.as_deref() != Some(id)
                    {
                        self.session_id = Some(id.to_owned());
                        out.push(AgentEvent::SessionReady {
                            native_session_id: Some(id.to_owned()),
                        });
                    }
                }
                // Skills or plugins were added or reloaded: the new list.
                Some("commands_changed") if !from_subagent => {
                    if let Some(commands) = map::commands(msg) {
                        out.push(AgentEvent::CommandsAvailable { commands });
                    }
                }
                Some("task_started") => self.on_task_started(msg, out),
                Some("task_notification") => self.on_task_notification(msg, out),
                // What Claude is doing now, in its words ("Pinging localhost
                // 8 times"); `detail: null` clears it.
                Some("task_summary") if !from_subagent => {
                    let text = msg
                        .get("detail")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned);
                    out.push(AgentEvent::Activity { text });
                }
                Some("thinking_tokens") if !from_subagent => {
                    if let Some(tokens) = msg.get("estimated_tokens").and_then(Value::as_u64) {
                        out.push(AgentEvent::ThinkingProgress { tokens });
                    }
                }
                // The request to the model is under way (no step runs now),
                // or Claude compacts the conversation.
                Some("status") if !from_subagent => {
                    match msg.get("status").and_then(Value::as_str) {
                        Some("requesting") => out.push(AgentEvent::Activity { text: None }),
                        Some("compacting") => out.push(AgentEvent::Activity {
                            text: Some("Compacting the conversation".to_owned()),
                        }),
                        _ => {}
                    }
                }
                // The conversation was compacted (Agent SDK's
                // `SDKCompactBoundaryMessage`: `compact_metadata.trigger`).
                Some("compact_boundary") if !from_subagent => {
                    let trigger = msg
                        .pointer("/compact_metadata/trigger")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    out.push(AgentEvent::Compacted { trigger });
                }
                Some("api_retry") if !from_subagent => {
                    let n = |k: &str| msg.get(k).and_then(Value::as_u64);
                    let text = match (n("attempt"), n("max_retries")) {
                        (Some(a), Some(m)) => format!("Retrying the request ({a}/{m})"),
                        _ => "Retrying the request".to_owned(),
                    };
                    out.push(AgentEvent::Activity { text: Some(text) });
                }
                Some("post_turn_summary") if !from_subagent => {
                    let field = |k: &str| {
                        msg.get(k)
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                            .map(str::to_owned)
                    };
                    if let Some(detail) = field("status_detail") {
                        out.push(AgentEvent::TurnSummary {
                            detail,
                            needs_action: field("needs_action"),
                        });
                    }
                }
                _ => {}
            },
            "stream_event" if !from_subagent => {
                if let Some(event) = msg.get("event") {
                    self.on_stream_event(event, out);
                }
            }
            "assistant" => self.on_assistant(msg, out),
            "user" => self.on_user(msg, out),
            "rate_limit_event" => {
                if let Some(limit) = map::rate_limit(msg) {
                    self.rate_limit = Some(limit);
                }
                self.on_limit_windows(msg, out);
            }
            "result" => return Some(self.on_result(msg, out)),
            // keep_alive, tool_progress, other system subtypes, subagent output,
            // and message types from future versions carry nothing we show.
            _ => {}
        }
        None
    }

    fn segment(&mut self, api_id: &str, index: u64, thinking: bool) -> &mut Segment {
        let pos = self
            .segments
            .iter()
            .position(|s| s.api_id == api_id && s.index == index && s.thinking == thinking);
        let pos = pos.unwrap_or_else(|| {
            self.segments.push(Segment {
                id: new_id(),
                api_id: api_id.to_owned(),
                index,
                thinking,
                text: String::new(),
                done: false,
            });
            self.segments.len() - 1
        });
        &mut self.segments[pos]
    }

    fn on_stream_event(&mut self, event: &Value, out: &mut Vec<AgentEvent>) {
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                let message = event.get("message").unwrap_or(&Value::Null);
                self.api_message = message.get("id").and_then(Value::as_str).map(str::to_owned);
                if let Some(tokens) = map::prompt_tokens(message) {
                    self.context_used = Some(tokens);
                }
            }
            Some("content_block_delta") => {
                let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                let Some(delta) = event.get("delta") else { return };
                let (thinking, text) = match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => (false, delta.get("text")),
                    Some("thinking_delta") => (true, delta.get("thinking")),
                    _ => return,
                };
                let Some(text) = text.and_then(Value::as_str).filter(|t| !t.is_empty()) else {
                    return;
                };
                let api_id = self.api_message.clone().unwrap_or_default();
                let segment = self.segment(&api_id, index, thinking);
                if segment.done {
                    return;
                }
                segment.text.push_str(text);
                let message_id = segment.id.clone();
                let text = text.to_owned();
                out.push(if thinking {
                    AgentEvent::ThinkingDelta { message_id, text }
                } else {
                    AgentEvent::MessageDelta { message_id, text }
                });
            }
            _ => {}
        }
    }

    /// The first unfinished streamed segment of this API message and kind.
    fn take_streamed(&mut self, api_id: &str, thinking: bool) -> Option<&mut Segment> {
        self.segments.iter_mut().find(|s| s.api_id == api_id && s.thinking == thinking && !s.done)
    }

    fn on_assistant(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) {
        let api_error = msg.get("error").and_then(Value::as_str);
        if api_error.is_some()
            || msg.get("is_api_error_message").and_then(Value::as_bool) == Some(true)
        {
            // A synthetic message carrying an API failure ("Not logged in", a
            // usage limit, ...): reported as an error at the end of the turn.
            let status = msg.get("api_error_status").and_then(Value::as_u64);
            self.api_error = Some((api_error.map(str::to_owned), status));
            return;
        }
        let Some(message) = msg.get("message") else { return };
        let api_id = message.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let Some(blocks) = message.get("content").and_then(Value::as_array) else { return };
        for block in blocks {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let text = block.get("text").and_then(Value::as_str).unwrap_or_default();
                    let message_id = match self.take_streamed(&api_id, false) {
                        Some(segment) => {
                            segment.done = true;
                            segment.id.clone()
                        }
                        None => new_id(),
                    };
                    if !text.is_empty() {
                        out.push(AgentEvent::MessageDone { message_id, text: text.to_owned() });
                    }
                }
                Some("thinking") => match self.take_streamed(&api_id, true) {
                    Some(segment) => segment.done = true,
                    None => {
                        let text =
                            block.get("thinking").and_then(Value::as_str).unwrap_or_default();
                        if !text.is_empty() {
                            out.push(AgentEvent::ThinkingDelta {
                                message_id: new_id(),
                                text: text.to_owned(),
                            });
                        }
                    }
                },
                Some("tool_use") => self.on_tool_use(block, out),
                _ => {}
            }
        }
    }

    fn on_tool_use(&mut self, block: &Value, out: &mut Vec<AgentEvent>) {
        let Some(id) = block.get("id").and_then(Value::as_str) else { return };
        if self.tools.contains_key(id) {
            return;
        }
        let name = block.get("name").and_then(Value::as_str).unwrap_or("Tool").to_owned();
        let input = block.get("input").cloned().unwrap_or(Value::Null);
        let info = ToolInfo {
            kind: map::tool_kind(&name),
            title: map::tool_title(&name, &input),
            name,
            input,
        };
        if is_agent_tool(&info.name) {
            // Shown as a subagent, not as a tool call.
            self.start_task(id, TaskKind::Agent, &info, out);
            self.tools.insert(id.to_owned(), info);
            return;
        }
        if info.name == "Bash"
            && info.input.get("run_in_background").and_then(Value::as_bool) == Some(true)
        {
            self.start_task(id, TaskKind::Command, &info, out);
        }
        out.push(AgentEvent::ToolStart {
            tool_call_id: id.to_owned(),
            kind: info.kind,
            title: info.title.clone(),
            input: map::compact_json(Some(&info.input)),
        });
        if info.name == "TodoWrite"
            && let Some(items) = map::todo_items(&info.input)
        {
            out.push(AgentEvent::PlanUpdate { items });
        }
        self.open_tools.push(id.to_owned());
        self.tools.insert(id.to_owned(), info);
    }

    fn on_user(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) {
        let content = msg.pointer("/message/content");
        if let Some(text) = content.and_then(Value::as_str) {
            self.on_queued_notifications(text, out);
            return;
        }
        let Some(blocks) = content.and_then(Value::as_array) else {
            return;
        };
        let structured = msg.get("tool_use_result");
        for block in blocks {
            if block.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    self.on_queued_notifications(text, out);
                }
                continue;
            }
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let Some(id) = block.get("tool_use_id").and_then(Value::as_str) else { continue };
            // A subagent that ran in the foreground ends with its tool result.
            if let Some(track) = self.bg.get_mut(id)
                && track.kind == TaskKind::Agent
                && !track.background
                && !track.ended
            {
                track.ended = true;
                let duration_ms = Some(track.started.elapsed().as_millis() as u64);
                let failed = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                self.close_sub(id, out);
                out.push(AgentEvent::TaskEnded {
                    task_id: id.to_owned(),
                    status: if failed { TaskStatus::Failed } else { TaskStatus::Completed },
                    duration_ms,
                    summary: None,
                });
                continue;
            }
            if !self.open_tools.iter().any(|t| t == id) {
                continue;
            }
            self.open_tools.retain(|t| t != id);
            let ok = !block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            let output = map::tool_result_text(block.get("content"));
            out.push(AgentEvent::ToolEnd {
                tool_call_id: id.to_owned(),
                ok,
                output: output.clone(),
            });
            // A command that could not even be sent to the background (denied,
            // bad input) never gets a notification: it ends here.
            if !ok
                && let Some(track) = self.bg.get_mut(id)
                && track.kind == TaskKind::Command
                && !track.ended
            {
                track.ended = true;
                out.push(AgentEvent::TaskEnded {
                    task_id: id.to_owned(),
                    status: TaskStatus::Failed,
                    duration_ms: Some(track.started.elapsed().as_millis() as u64),
                    summary: output.clone(),
                });
            }
            let Some(info) = self.tools.get(id).cloned() else { continue };
            if !ok {
                continue;
            }
            // `tool_use_result` belongs to this block only when it is the sole result.
            let structured = structured.filter(|_| blocks.len() == 1);
            self.learn_background_id(id, output.as_deref(), structured, out);
            if let Some(change) = file_change(&info, structured) {
                out.push(change);
            }
            if self.tasks.apply(&info.name, &info.input, structured, output.as_deref()) {
                out.push(AgentEvent::PlanUpdate { items: self.tasks.items() });
            }
        }
    }

    fn on_result(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) -> TurnResult {
        self.flush(out);
        if let Some(usage) = map::usage_from_result(msg, self.context_used) {
            out.push(usage);
        }
        let error = map::result_error(msg);
        let (code, status) = self.api_error.clone().unwrap_or_default();
        let status = status.or_else(|| msg.get("api_error_status").and_then(Value::as_u64));
        let exhausted = error
            .as_ref()
            .and_then(|_| map::exhausted(code.as_deref(), status, self.rate_limit.as_ref()));
        // A server-side failure that may pass: said in words the core's
        // retry recognises (`bhippi_core::robust::is_transient`).
        let error = match error {
            Some(e) if exhausted.is_none() && map::transient(code.as_deref(), status) => {
                Some(map::mark_transient(e))
            }
            other => other,
        };
        self.api_error = None;
        self.context_used = None;
        TurnResult { error, exhausted }
    }

    /// Ends the turn's open pieces: streamed text without its complete block
    /// gets `MessageDone`, open tool calls end as failed.
    pub(crate) fn flush(&mut self, out: &mut Vec<AgentEvent>) {
        for segment in std::mem::take(&mut self.segments) {
            if !segment.done && !segment.thinking && !segment.text.is_empty() {
                out.push(AgentEvent::MessageDone { message_id: segment.id, text: segment.text });
            }
        }
        self.api_message = None;
        for tool_call_id in std::mem::take(&mut self.open_tools) {
            // A background command whose call never returned never started.
            if let Some(track) = self.bg.get_mut(&tool_call_id)
                && track.kind == TaskKind::Command
                && !track.ended
                && track.native.is_none()
            {
                track.ended = true;
                out.push(AgentEvent::TaskEnded {
                    task_id: tool_call_id.clone(),
                    status: TaskStatus::Failed,
                    duration_ms: Some(track.started.elapsed().as_millis() as u64),
                    summary: None,
                });
            }
            out.push(AgentEvent::ToolEnd { tool_call_id, ok: false, output: None });
        }
        // A foreground subagent cannot outlive its turn; background tasks can.
        let open: Vec<(String, u64)> = self
            .bg
            .iter_mut()
            .filter(|(_, t)| !t.ended && !t.background)
            .map(|(id, t)| {
                t.ended = true;
                (id.clone(), t.started.elapsed().as_millis() as u64)
            })
            .collect();
        for (task_id, took) in open {
            self.close_sub(&task_id, out);
            out.push(AgentEvent::TaskEnded {
                task_id,
                status: TaskStatus::Failed,
                duration_ms: Some(took),
                summary: None,
            });
        }
        // Tool calls are only looked up within their turn.
        self.tools.clear();
    }
}

fn file_change(info: &ToolInfo, structured: Option<&Value>) -> Option<AgentEvent> {
    let change = match info.name.as_str() {
        "Write" => match structured.and_then(|s| s.get("type")).and_then(Value::as_str) {
            Some("create") => FileChange::Created,
            _ => FileChange::Modified,
        },
        "Edit" | "MultiEdit" | "NotebookEdit" => FileChange::Modified,
        _ => return None,
    };
    let path = structured
        .and_then(|s| s.get("filePath"))
        .or_else(|| info.input.get("file_path"))
        .or_else(|| info.input.get("notebook_path"))
        .and_then(Value::as_str)?;
    Some(AgentEvent::FileChanged { path: path.to_owned(), change })
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{PlanItem, PlanItemStatus};

    use super::*;

    fn feed(t: &mut Translator, lines: &str) -> (Vec<AgentEvent>, Option<TurnResult>) {
        let mut out = Vec::new();
        let mut result = None;
        for line in lines.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
            if let Some(r) = t.handle(&value, &mut out) {
                result = Some(r);
            }
        }
        (out, result)
    }

    /// Captured from `claude` 2.1.331 (`-p --input-format stream-json
    /// --output-format stream-json --verbose --include-partial-messages`) with
    /// an empty `CLAUDE_CONFIG_DIR`; paths and long lists trimmed.
    const NOT_LOGGED_IN: &str = include_str!("../../tests/fixtures/claude/not_logged_in.jsonl");
    /// Doc-derived: a streamed turn with thinking, text, a tool call and usage.
    const STREAMED_TURN: &str = include_str!("../../tests/fixtures/claude/streamed_turn.jsonl");
    /// Doc-derived: a usage-limit failure.
    const USAGE_LIMIT: &str = include_str!("../../tests/fixtures/claude/usage_limit.jsonl");

    /// Captured live from `claude` 2.1.331 (`-p "Reply with OK" --model
    /// haiku --output-format stream-json --verbose`) on a Team plan; ids
    /// replaced.
    const RATE_LIMITS: &str = include_str!("../../tests/fixtures/claude/rate_limits.jsonl");

    #[test]
    fn captured_rate_limit_event_reports_every_window() {
        let mut t = Translator::new(None);
        t.set_plan(map::plan(&serde_json::json!({
            "account": { "subscriptionType": "Claude Team", "apiProvider": "firstParty" }
        })));
        let (events, _) = feed(&mut t, RATE_LIMITS);
        assert_eq!(
            events,
            vec![AgentEvent::UsageLimits {
                plan: Some("Team".into()),
                windows: vec![
                    LimitWindow {
                        kind: "five_hour".into(),
                        label: "5-hour limit".into(),
                        used_pct: 4.0,
                        resets_at: Some(1_795_805_400),
                    },
                    LimitWindow {
                        kind: "seven_day".into(),
                        label: "Weekly · all models".into(),
                        used_pct: 79.0,
                        resets_at: Some(1_795_863_600),
                    },
                ],
            }]
        );
    }

    /// The system lines a live 2.1.332 Haiku turn sent around a foreground
    /// Bash step (probed 2026-11-28; ids shortened).
    const LIVE_SYSTEM_LINES: &str = r#"{"type":"system","subtype":"status","status":"requesting","session_id":"s"}
{"type":"system","subtype":"thinking_tokens","estimated_tokens":207,"session_id":"s"}
{"type":"assistant","message":{"id":"m1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ping -n 8 localhost","description":"Ping localhost 8 times"}}]},"parent_tool_use_id":null,"session_id":"s"}
{"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"toolu_1","description":"Ping localhost 8 times","task_type":"local_bash","is_backgrounded":false,"session_id":"s"}
{"type":"system","subtype":"task_summary","detail":"Pinging localhost 8 times","session_id":"s"}
{"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"toolu_1","status":"completed","summary":"done","session_id":"s"}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"8 received","is_error":false}]},"parent_tool_use_id":null,"session_id":"s"}
{"type":"system","subtype":"task_summary","detail":null,"session_id":"s"}
{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":500,"session_id":"s"}
{"type":"system","subtype":"status","status":"compacting","session_id":"s"}
{"type":"system","subtype":"post_turn_summary","status_category":"completed","status_detail":"ping to 127.0.0.1: 8/8 received, 0% loss","needs_action":"","session_id":"s"}"#;

    #[test]
    fn a_compact_boundary_becomes_a_compacted_notice() {
        let mut t = Translator::new(None);
        let line = r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","pre_tokens":150000},"session_id":"s"}"#;
        let (events, _) = feed(&mut t, line);
        assert_eq!(events, vec![AgentEvent::Compacted { trigger: Some("auto".into()) }]);
    }

    #[test]
    fn live_system_lines_become_activity_and_a_turn_summary() {
        let mut t = Translator::new(None);
        let (events, _) = feed(&mut t, LIVE_SYSTEM_LINES);
        let expected = [
            AgentEvent::Activity { text: None },
            AgentEvent::ThinkingProgress { tokens: 207 },
            AgentEvent::Activity { text: Some("Pinging localhost 8 times".into()) },
            AgentEvent::Activity { text: None },
            AgentEvent::Activity { text: Some("Retrying the request (2/10)".into()) },
            AgentEvent::Activity { text: Some("Compacting the conversation".into()) },
            AgentEvent::TurnSummary {
                detail: "ping to 127.0.0.1: 8/8 received, 0% loss".into(),
                needs_action: None,
            },
        ];
        let live: Vec<&AgentEvent> = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    AgentEvent::Activity { .. }
                        | AgentEvent::ThinkingProgress { .. }
                        | AgentEvent::TurnSummary { .. }
                )
            })
            .collect();
        assert_eq!(live, expected.iter().collect::<Vec<_>>());
        // A foreground command's run is its tool call, not a background task.
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::TaskStarted { .. })), "{events:?}");
        let tool = events.iter().find_map(|e| match e {
            AgentEvent::ToolStart { kind, title, input, .. } => Some((*kind, title, input)),
            _ => None,
        });
        let (kind, title, input) = tool.expect("the Bash call");
        assert_eq!(kind, ToolKind::Bash);
        assert_eq!(title, "ping -n 8 localhost");
        assert!(input.as_deref().is_some_and(|i| i.contains("Ping localhost 8 times")));
        assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolEnd { ok: true, .. })));
        // A turn that needs the user says so.
        let mut t = Translator::new(None);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"system","subtype":"post_turn_summary","status_category":"blocked","status_detail":"Tests fail","needs_action":"Pick a library"}"#,
        );
        assert_eq!(
            events,
            vec![AgentEvent::TurnSummary {
                detail: "Tests fail".into(),
                needs_action: Some("Pick a library".into())
            }]
        );
    }

    #[test]
    fn limiting_window_outside_unified_windows_is_added_and_kept() {
        let mut t = Translator::new(None);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":200,"rateLimitType":"seven_day_opus","utilization":0.91,"unifiedWindows":{"five_hour":{"utilization":0.5,"resetsAt":100}}}}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.6,"resetsAt":100}}}}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":5,"rateLimitType":"five_hour"}}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"overage","utilization":0.2}}"#,
        );
        // The last two carry no reading (no utilization; overage is not a window).
        assert_eq!(events.len(), 2, "{events:?}");
        let AgentEvent::UsageLimits { plan, windows } = &events[1] else { panic!() };
        assert_eq!(*plan, None);
        let got: Vec<_> = windows.iter().map(|w| (w.kind.as_str(), w.used_pct.round())).collect();
        assert_eq!(got, [("five_hour", 60.0), ("seven_day_opus", 91.0)]);
        assert_eq!(windows[1].label, "Weekly · Opus");
    }

    #[test]
    fn a_status_only_event_reports_no_limits() {
        let mut t = Translator::new(None);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1767225600,"rateLimitType":"five_hour"}}"#,
        );
        assert!(events.is_empty());
    }

    #[test]
    fn captured_not_logged_in_turn() {
        let mut t = Translator::new(None);
        let (events, result) = feed(&mut t, NOT_LOGGED_IN);
        assert_eq!(
            events[0],
            AgentEvent::SessionReady {
                native_session_id: Some("e245cc77-3fea-4473-8488-9f46cc48dcf2".into())
            }
        );
        // The synthetic "Not logged in" assistant text is an error, not a reply.
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })));
        assert_eq!(
            result,
            Some(TurnResult {
                error: Some("Not logged in · Please run /login".into()),
                exhausted: Some((ExhaustedReason::AuthExpired, None)),
            })
        );
    }

    #[test]
    fn streamed_turn_maps_deltas_blocks_tools_and_usage() {
        let mut t = Translator::new(Some("sess-1".into()));
        let (events, result) = feed(&mut t, STREAMED_TURN);
        assert_eq!(result, Some(TurnResult { error: None, exhausted: None }));
        // Same session id as announced: no second SessionReady.
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::SessionReady { .. })));

        let thinking: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ThinkingDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(thinking, ["Let me ", "look."]);

        let deltas: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::MessageDelta { message_id, text } => Some((message_id, text)),
                _ => None,
            })
            .collect();
        let dones: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::MessageDone { message_id, text } => Some((message_id, text)),
                _ => None,
            })
            .collect();
        assert_eq!(dones.len(), 2);
        assert_eq!(dones[0].1, "I'll read it.");
        assert!(deltas.iter().filter(|(id, _)| *id == dones[0].0).count() == 2);
        assert_eq!(dones[1].1, "It has a title.");
        assert_ne!(dones[0].0, dones[1].0);

        assert!(events.contains(&AgentEvent::ToolStart {
            tool_call_id: "toolu_1".into(),
            kind: ToolKind::Read,
            title: "Read README.md".into(),
            input: Some(r#"{"file_path":"README.md"}"#.into()),
        }));
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "toolu_1".into(),
            ok: true,
            output: Some("# Readme".into()),
        }));
        assert_eq!(
            events.last(),
            Some(&AgentEvent::Usage {
                input_tokens: Some(30),
                output_tokens: Some(40),
                cache_tokens: Some(1500),
                cost_usd: Some(0.0123),
                context_used: Some(1600),
                context_limit: Some(200_000),
            })
        );
    }

    #[test]
    fn usage_limit_turn_reports_exhaustion_with_reset() {
        let mut t = Translator::new(Some("s".into()));
        let (_, result) = feed(&mut t, USAGE_LIMIT);
        let result = result.unwrap_or(TurnResult { error: None, exhausted: None });
        assert!(result.error.is_some_and(|e| e.contains("limit")));
        assert_eq!(result.exhausted, Some((ExhaustedReason::UsageLimit, Some(1_767_225_600))));
    }

    #[test]
    fn partial_text_is_finished_on_flush_and_tools_closed() {
        let mut t = Translator::new(None);
        let (mut events, _) = feed(
            &mut t,
            r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m1"}}}
{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"half"}}}
{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m0","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}"#,
        );
        t.flush(&mut events);
        let id = match &events[0] {
            AgentEvent::MessageDelta { message_id, .. } => message_id.clone(),
            other => panic!("{other:?}"),
        };
        assert!(events.contains(&AgentEvent::MessageDone { message_id: id, text: "half".into() }));
        assert_eq!(
            events.last(),
            Some(&AgentEvent::ToolEnd { tool_call_id: "t1".into(), ok: false, output: None })
        );
    }

    #[test]
    fn todo_write_subagents_and_unknown_messages() {
        let mut t = Translator::new(None);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"tool_use","id":"t","name":"TodoWrite","input":{"todos":[{"content":"Do it","status":"in_progress","activeForm":"Doing it"}]}}]}}
{"type":"assistant","parent_tool_use_id":"t","message":{"id":"sub","content":[{"type":"text","text":"subagent says hi"}]}}
{"type":"something_from_the_future","x":1}
{"type":"system","subtype":"api_retry","attempt":1}
42"#,
        );
        assert!(events.contains(&AgentEvent::PlanUpdate {
            items: vec![PlanItem {
                content: "Do it".into(),
                status: PlanItemStatus::InProgress,
                active_form: Some("Doing it".into())
            }]
        }));
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })));
    }

    /// Doc-derived from 2.1.331's stream: a foreground subagent with its own
    /// tool call, a background command, and the `task_*` system messages.
    const SUBAGENTS: &str = include_str!("../../tests/fixtures/claude/subagents.jsonl");

    #[test]
    fn subagents_get_their_own_steps_and_end() {
        let mut t = Translator::new(None);
        let (events, _) = feed(&mut t, SUBAGENTS);
        let started: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskStarted {
                    task_id, kind, description, model, stoppable, ..
                } => {
                    Some((task_id.as_str(), *kind, description.as_str(), model.clone(), *stoppable))
                }
                _ => None,
            })
            .collect();
        assert_eq!(started[0], ("toolu_agent", TaskKind::Agent, "Find the config", None, false));
        // `task_started` gives the CLI's id, so it can now be stopped.
        assert!(started.contains(&("toolu_agent", TaskKind::Agent, "Find the config", None, true)));
        // The subagent's first message names its model.
        assert!(
            started
                .iter()
                .any(|s| s.0 == "toolu_agent" && s.3.as_deref() == Some("claude-opus-5-5"))
        );
        assert!(
            started.iter().any(|s| s.0 == "toolu_bg"
                && s.1 == TaskKind::Command
                && s.2 == "Run the dev server")
        );
        assert!(started.iter().any(|s| s.0 == "toolu_bg" && s.4), "stoppable once its id is known");

        // The Agent tool call is not a tool line of the chat.
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "toolu_agent")));
        // Its own tool call and text are wrapped.
        let inner: Vec<&AgentEvent> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskEvent { task_id, event, at_ms } if task_id == "toolu_agent" => {
                    assert!(at_ms.is_some());
                    Some(event.as_ref())
                }
                _ => None,
            })
            .collect();
        assert!(inner.iter().any(|e| matches!(e, AgentEvent::ToolStart { title, .. } if title.contains("cat config.toml"))));
        assert!(inner.iter().any(|e| matches!(e, AgentEvent::ToolEnd { ok: true, .. })));
        assert!(inner.iter().any(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Found it in config.toml.")));
        // The subagent's text never shows as the chat's.
        assert!(!events.iter().any(
            |e| matches!(e, AgentEvent::MessageDone { text, .. } if text.contains("Found it"))
        ));

        let ended: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskEnded { task_id, status, duration_ms, summary } => {
                    Some((task_id.as_str(), *status, duration_ms.is_some(), summary.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            ended,
            vec![
                ("toolu_agent", TaskStatus::Completed, true, None),
                ("toolu_bg", TaskStatus::Failed, true, Some("exited with code 1".into())),
            ]
        );
        assert_eq!(t.native_task_id("toolu_bg"), None, "an ended task cannot be stopped");
    }

    /// The owner's "Push to main" turn (2026-12-11): a `Bash` call sent to
    /// the background whose result names the CLI's id, the turn's end, and
    /// later, between turns, the end in one of the two shapes the CLI uses.
    /// Ids and paths shortened; no `task_started` line, so only the tool
    /// result names the CLI's id.
    const BACKGROUND_TURN: &str = r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_ship","name":"Bash","input":{"command":"powershell.exe -NoProfile -File scripts/ship.ps1 > ship.log 2>&1; echo \"ship exit $?\"","description":"Push to main, build the release and install it","run_in_background":true}}]},"session_id":"s"}
{"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_ship","content":"Command running in background with ID: b3en1lqit. Output is being written to: C:\\Users\\u\\AppData\\Local\\Temp\\claude\\14e4\\7512\\tasks\\b3en1lqit.output. You will be notified when it completes. To check interim output, use Read on that file path.","is_error":false}]},"tool_use_result":{"stdout":"","stderr":"","interrupted":false,"backgroundTaskId":"b3en1lqit"},"session_id":"s"}
{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m2","content":[{"type":"text","text":"Shipping is running in the background."}]},"session_id":"s"}
{"type":"result","subtype":"success","is_error":false,"result":"Shipping is running in the background.","session_id":"s"}"#;

    fn ended(events: &[AgentEvent]) -> Vec<(String, TaskStatus, Option<String>)> {
        events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskEnded { task_id, status, summary, .. } => {
                    Some((task_id.clone(), *status, summary.clone()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_background_command_ends_by_the_cli_id_its_result_named() {
        let mut t = Translator::new(Some("s".into()));
        let (events, result) = feed(&mut t, BACKGROUND_TURN);
        assert!(result.is_some());
        // Running past its turn, and stoppable once the id is known.
        assert!(ended(&events).is_empty(), "{events:?}");
        assert!(events.iter().any(|e| matches!(e,
            AgentEvent::TaskStarted { task_id, kind: TaskKind::Command, stoppable: true, .. }
                if task_id == "toolu_ship")));
        assert_eq!(t.native_task_id("toolu_ship").as_deref(), Some("b3en1lqit"));
        assert_eq!(t.running_tasks(), 1);

        // Between turns: the system message names only the CLI's id.
        let (events, _) = feed(
            &mut t,
            r#"{"type":"system","subtype":"task_notification","task_id":"b3en1lqit","status":"completed","summary":"Background command \"Push to main, build the release and install it\" completed (exit code 0)","output_file":"C:\\t\\b3en1lqit.output","session_id":"s"}"#,
        );
        assert_eq!(
            ended(&events),
            vec![(
                "toolu_ship".into(),
                TaskStatus::Completed,
                Some(
                    "Background command \"Push to main, build the release and install it\" completed (exit code 0)"
                        .into()
                )
            )]
        );
        assert_eq!(t.running_tasks(), 0);
        assert_eq!(t.native_task_id("toolu_ship"), None, "an ended task cannot be stopped");
        // The queued copy of the same news changes nothing.
        let (events, _) = feed(
            &mut t,
            r#"{"type":"user","message":{"role":"user","content":"<task-notification>\n<task-id>b3en1lqit</task-id>\n<status>completed</status>\n</task-notification>"},"session_id":"s"}"#,
        );
        assert!(ended(&events).is_empty());
    }

    #[test]
    fn a_queued_task_notification_ends_the_command() {
        let mut t = Translator::new(Some("s".into()));
        feed(&mut t, BACKGROUND_TURN);
        // As a text block too (the shape of Claude Code's queued message).
        let (events, _) = feed(
            &mut t,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"<task-notification>\n<task-id>b3en1lqit</task-id>\n<tool-use-id>toolu_ship</tool-use-id>\n<output-file>C:\\t\\b3en1lqit.output</output-file>\n<status>failed</status>\n<summary>Background command \"Push to main\" failed with exit code 1</summary>\n</task-notification>"}]},"session_id":"s"}"#,
        );
        assert_eq!(
            ended(&events),
            vec![(
                "toolu_ship".into(),
                TaskStatus::Failed,
                Some("Background command \"Push to main\" failed with exit code 1".into())
            )]
        );
        // `killed` reads as stopped.
        let mut t = Translator::new(Some("s".into()));
        feed(&mut t, BACKGROUND_TURN);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"user","message":{"role":"user","content":"<task-notification>\n<task-id>b3en1lqit</task-id>\n<status>killed</status>\n</task-notification>"}}"#,
        );
        assert_eq!(ended(&events), vec![("toolu_ship".into(), TaskStatus::Stopped, None)]);
    }

    #[test]
    fn a_monitor_runs_on_after_each_event_and_can_be_stopped() {
        let event = |text: &str| {
            format!(
                r#"{{"type":"user","message":{{"role":"user","content":"<task-notification>\n<task-id>b3en1lqit</task-id>\n<summary>Monitor event: \"scene\"</summary>\n<event>{text}</event>\n</task-notification>"}},"session_id":"s"}}"#
            )
        };
        let mut t = Translator::new(Some("s".into()));
        feed(&mut t, BACKGROUND_TURN);
        let (events, _) = feed(&mut t, &event("clip 3 of 9 is drawn"));
        assert!(ended(&events).is_empty(), "{events:?}");
        let (events, _) = feed(
            &mut t,
            r#"{"type":"system","subtype":"task_notification","task_id":"b3en1lqit","summary":"Monitor event: \"scene\"","session_id":"s"}"#,
        );
        assert!(ended(&events).is_empty(), "{events:?}");
        assert_eq!(t.native_task_id("toolu_ship").as_deref(), Some("b3en1lqit"));

        let mut out = Vec::new();
        t.task_stopped("b3en1lqit", false, &mut out);
        assert_eq!(ended(&out), vec![("toolu_ship".into(), TaskStatus::Stopped, None)]);
        // The CLI's own notice of the same stop changes nothing.
        out.clear();
        t.task_stopped("b3en1lqit", true, &mut out);
        assert!(out.is_empty());

        // One that ran out of time is over.
        let mut t = Translator::new(Some("s".into()));
        feed(&mut t, BACKGROUND_TURN);
        let (events, _) =
            feed(&mut t, &event("[Monitor expired after 30m with 11 events delivered.]"));
        assert_eq!(ended(&events).len(), 1);
    }

    #[test]
    fn a_background_command_that_never_started_ends_failed() {
        let mut t = Translator::new(None);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"tool_use","id":"b1","name":"Bash","input":{"command":"npm run dev","run_in_background":true}}]}}
{"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"b1","content":"The user denied this action.","is_error":true}]}}"#,
        );
        assert_eq!(
            ended(&events),
            vec![("b1".into(), TaskStatus::Failed, Some("The user denied this action.".into()))]
        );
        // Its call never came back before the turn ended: not running either.
        let mut t = Translator::new(None);
        let (mut events, _) = feed(
            &mut t,
            r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"tool_use","id":"b2","name":"Bash","input":{"command":"npm run dev","run_in_background":true}}]}}"#,
        );
        t.flush(&mut events);
        assert_eq!(ended(&events), vec![("b2".into(), TaskStatus::Failed, None)]);
        assert_eq!(t.running_tasks(), 0);
    }

    #[test]
    fn a_foreground_subagent_left_open_fails_at_the_end_of_the_turn() {
        let mut t = Translator::new(None);
        let (mut events, _) = feed(
            &mut t,
            r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"tool_use","id":"a1","name":"Task","input":{"description":"Look around","prompt":"x","subagent_type":"Explore"}}]}}"#,
        );
        assert!(
            matches!(&events[0], AgentEvent::TaskStarted { subagent_type: Some(t), .. } if t == "Explore")
        );
        events.clear();
        t.flush(&mut events);
        assert!(matches!(&events[0], AgentEvent::TaskEnded { status: TaskStatus::Failed, .. }));
    }

    #[test]
    fn write_tool_reports_created_files() {
        let mut t = Translator::new(None);
        let (events, _) = feed(
            &mut t,
            r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"tool_use","id":"w","name":"Write","input":{"file_path":"C:\\p\\new.txt","content":"x"}}]}}
{"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"w","content":"File created"}]},"tool_use_result":{"type":"create","filePath":"C:\\p\\new.txt","content":"x"}}"#,
        );
        assert!(events.contains(&AgentEvent::FileChanged {
            path: "C:\\p\\new.txt".into(),
            change: FileChange::Created
        }));
    }
}
