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
//! output), `rate_limit_event`, `result` (end of turn). Messages with a
//! non-null `parent_tool_use_id` come from subagents and are not shown.

use std::collections::HashMap;

use bhippi_protocol::{AgentEvent, ExhaustedReason, FileChange, ToolKind};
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
    /// The turn's API error: (`error` code, HTTP status).
    api_error: Option<(Option<String>, Option<u64>)>,
    context_used: Option<u64>,
}

impl Translator {
    pub(crate) fn new(session_id: Option<String>) -> Self {
        Self { session_id, ..Self::default() }
    }

    pub(crate) fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub(crate) fn tool(&self, tool_use_id: &str) -> Option<&ToolInfo> {
        self.tools.get(tool_use_id)
    }

    /// Handles one output message; returns `Some` when it ended the turn.
    pub(crate) fn handle(&mut self, msg: &Value, out: &mut Vec<AgentEvent>) -> Option<TurnResult> {
        let kind = msg.get("type").and_then(Value::as_str)?;
        let from_subagent = msg.get("parent_tool_use_id").is_some_and(|p| !p.is_null());
        match kind {
            "system" => {
                if msg.get("subtype").and_then(Value::as_str) == Some("init")
                    && let Some(id) = msg.get("session_id").and_then(Value::as_str)
                    && self.session_id.as_deref() != Some(id)
                {
                    self.session_id = Some(id.to_owned());
                    out.push(AgentEvent::SessionReady { native_session_id: Some(id.to_owned()) });
                }
            }
            "stream_event" if !from_subagent => {
                if let Some(event) = msg.get("event") {
                    self.on_stream_event(event, out);
                }
            }
            "assistant" if !from_subagent => self.on_assistant(msg, out),
            "user" if !from_subagent => self.on_user(msg, out),
            "rate_limit_event" => {
                if let Some(limit) = map::rate_limit(msg) {
                    self.rate_limit = Some(limit);
                }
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
        let Some(blocks) = msg.pointer("/message/content").and_then(Value::as_array) else {
            return;
        };
        let structured = msg.get("tool_use_result");
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let Some(id) = block.get("tool_use_id").and_then(Value::as_str) else { continue };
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
            let Some(info) = self.tools.get(id).cloned() else { continue };
            if !ok {
                continue;
            }
            // `tool_use_result` belongs to this block only when it is the sole result.
            let structured = structured.filter(|_| blocks.len() == 1);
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
        let exhausted = error.as_ref().and_then(|_| {
            let (code, status) = self.api_error.clone().unwrap_or_default();
            let status = status.or_else(|| msg.get("api_error_status").and_then(Value::as_u64));
            map::exhausted(code.as_deref(), status, self.rate_limit.as_ref())
        });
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
            out.push(AgentEvent::ToolEnd { tool_call_id, ok: false, output: None });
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
            items: vec![PlanItem { content: "Do it".into(), status: PlanItemStatus::InProgress }]
        }));
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })));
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
