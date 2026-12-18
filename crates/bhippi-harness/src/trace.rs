//! Raw agent output → a normalized trace and the trial's metrics.
//!
//! Two formats, both checked against the installed CLIs on 2026-12-18:
//! - Claude Code 2.1.352 `-p --output-format stream-json --verbose`: `system`
//!   init (model, tools), `assistant`/`user` messages (text, `tool_use`,
//!   `tool_result` with `is_error`), and a final `result` with `is_error`,
//!   `result`, `total_cost_usd`, `ttft_ms`, `duration_ms` and `usage`.
//! - Codex CLI 0.178.0 `exec --json`: `thread.started`, `turn.started`,
//!   `item.started`/`item.completed` (`agent_message`, `command_execution`,
//!   `file_change`, `mcp_tool_call`, `tool_call`, …), `turn.completed` with
//!   `usage` (`input_tokens` includes `cached_input_tokens`), `turn.failed`
//!   and `error`. Codex reports no cost, so it is estimated (see
//!   [`estimate_codex_cost`]).
//!
//! The fake agent's bench mode writes the Claude format.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One line of agent output with the time it arrived (ms since start).
#[derive(Debug, Clone)]
pub struct Line {
    pub at_ms: u64,
    pub text: String,
}

/// One normalized step, written to `trace.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceEvent {
    /// Milliseconds since the agent started.
    pub at_ms: u64,
    /// `init`, `text`, `thinking`, `tool_call`, `tool_result`, `usage`,
    /// `error`, `result`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
}

/// What one trial's output says.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RunTrace {
    pub events: Vec<TraceEvent>,
    /// The agent's final answer.
    pub reply: String,
    pub model: Option<String>,
    /// Prompt tokens not served from the cache.
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: Option<f64>,
    /// `cost_usd` is our estimate, not the CLI's.
    pub cost_estimated: bool,
    pub ttft_ms: Option<u64>,
    pub tool_calls: u32,
    pub tool_errors: u32,
    /// Names of every tool used (sub-agents' too), in order.
    pub tools: Vec<String>,
    /// The CLI said the run ended in an error.
    pub error: Option<String>,
    /// An account limit stopped the run (the bench stops then).
    pub limit_hit: bool,
    /// The CLI reported a final result at all.
    pub finished: bool,
}

impl RunTrace {
    /// cached / (uncached + cached) prompt tokens.
    pub fn cache_hit_rate(&self) -> Option<f64> {
        let total = self.input_tokens + self.cache_read_tokens + self.cache_write_tokens;
        (total > 0).then(|| self.cache_read_tokens as f64 / total as f64)
    }
}

/// Whether an error text is an account limit (usage, rate or quota).
pub fn is_limit_text(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    (t.contains("limit")
        && (t.contains("usage") || t.contains("reached") || t.contains("hit your")))
        || t.contains("quota")
        || t.contains("rate_limit")
        || t.contains("rate limit")
}

fn short(text: &str) -> String {
    const MAX: usize = 4000;
    if text.len() <= MAX {
        return text.to_owned();
    }
    let mut end = MAX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… [{} bytes]", &text[..end], text.len())
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Parses Claude Code's stream-JSON output (also the fake agent's).
pub fn parse_claude(lines: &[Line]) -> RunTrace {
    let mut t = RunTrace::default();
    let mut last_text = String::new();
    for line in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line.text) else { continue };
        let at = line.at_ms;
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "system" if v.get("subtype").and_then(Value::as_str) == Some("init") => {
                t.model = v.get("model").and_then(Value::as_str).map(str::to_owned);
                t.events.push(TraceEvent {
                    at_ms: at,
                    kind: "init".into(),
                    name: t.model.clone(),
                    id: None,
                    text: v.get("tools").map(Value::to_string).unwrap_or_default(),
                    ok: None,
                });
            }
            "assistant" => {
                let content = v.pointer("/message/content").and_then(Value::as_array);
                for part in content.into_iter().flatten() {
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                            if v.get("parent_tool_use_id").is_none_or(Value::is_null) {
                                last_text = text.to_owned();
                            }
                            t.ttft_ms.get_or_insert(at);
                            t.events.push(TraceEvent {
                                at_ms: at,
                                kind: "text".into(),
                                name: None,
                                id: None,
                                text: short(text),
                                ok: None,
                            });
                        }
                        Some("thinking") => {
                            t.ttft_ms.get_or_insert(at);
                            let text = part.get("thinking").and_then(Value::as_str).unwrap_or("");
                            t.events.push(TraceEvent {
                                at_ms: at,
                                kind: "thinking".into(),
                                name: None,
                                id: None,
                                text: short(text),
                                ok: None,
                            });
                        }
                        Some("tool_use") => {
                            t.ttft_ms.get_or_insert(at);
                            let name =
                                part.get("name").and_then(Value::as_str).unwrap_or("?").to_owned();
                            t.tool_calls += 1;
                            t.tools.push(name.clone());
                            t.events.push(TraceEvent {
                                at_ms: at,
                                kind: "tool_call".into(),
                                name: Some(name),
                                id: part.get("id").and_then(Value::as_str).map(str::to_owned),
                                text: short(
                                    &part.get("input").map(Value::to_string).unwrap_or_default(),
                                ),
                                ok: None,
                            });
                        }
                        _ => {}
                    }
                }
            }
            "user" => {
                let content = v.pointer("/message/content").and_then(Value::as_array);
                for part in content.into_iter().flatten() {
                    if part.get("type").and_then(Value::as_str) != Some("tool_result") {
                        continue;
                    }
                    let error = part.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                    if error {
                        t.tool_errors += 1;
                    }
                    t.events.push(TraceEvent {
                        at_ms: at,
                        kind: "tool_result".into(),
                        name: None,
                        id: part.get("tool_use_id").and_then(Value::as_str).map(str::to_owned),
                        text: short(&text_of(part.get("content").unwrap_or(&Value::Null))),
                        ok: Some(!error),
                    });
                }
            }
            "result" => {
                t.finished = true;
                let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                let result = v.get("result").and_then(Value::as_str).unwrap_or("").to_owned();
                if let Some(ms) = v.get("ttft_ms").and_then(Value::as_u64) {
                    t.ttft_ms = Some(ms);
                }
                t.cost_usd = v.get("total_cost_usd").and_then(Value::as_f64);
                let usage = v.get("usage");
                let field =
                    |n: &str| usage.and_then(|u| u.get(n)).and_then(Value::as_u64).unwrap_or(0);
                t.input_tokens = field("input_tokens");
                t.output_tokens = field("output_tokens");
                t.cache_read_tokens = field("cache_read_input_tokens");
                t.cache_write_tokens = field("cache_creation_input_tokens");
                if is_error {
                    let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or("error");
                    let message =
                        if result.is_empty() { subtype.to_owned() } else { result.clone() };
                    t.limit_hit |= is_limit_text(&message);
                    t.error = Some(message);
                } else {
                    t.reply = result.clone();
                }
                t.events.push(TraceEvent {
                    at_ms: at,
                    kind: "result".into(),
                    name: v.get("subtype").and_then(Value::as_str).map(str::to_owned),
                    id: None,
                    text: short(&result),
                    ok: Some(!is_error),
                });
            }
            _ => {}
        }
    }
    if t.reply.is_empty() && t.error.is_none() {
        t.reply = last_text;
    }
    t
}

/// Parses `codex exec --json` output.
pub fn parse_codex(lines: &[Line]) -> RunTrace {
    let mut t = RunTrace::default();
    let mut last_message = String::new();
    for line in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line.text) else { continue };
        let at = line.at_ms;
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "item.started" | "item.completed" => {
                let Some(item) = v.get("item") else { continue };
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                let id = item.get("id").and_then(Value::as_str).map(str::to_owned);
                if kind == "item.started" {
                    t.ttft_ms.get_or_insert(at);
                    continue;
                }
                t.ttft_ms.get_or_insert(at);
                let status = item.get("status").and_then(Value::as_str).unwrap_or("completed");
                let mut tool = |name: String, input: String, output: String, ok: bool| {
                    t.tool_calls += 1;
                    if !ok {
                        t.tool_errors += 1;
                    }
                    t.tools.push(name.clone());
                    t.events.push(TraceEvent {
                        at_ms: at,
                        kind: "tool_call".into(),
                        name: Some(name),
                        id: id.clone(),
                        text: short(&input),
                        ok: None,
                    });
                    t.events.push(TraceEvent {
                        at_ms: at,
                        kind: "tool_result".into(),
                        name: None,
                        id: id.clone(),
                        text: short(&output),
                        ok: Some(ok),
                    });
                };
                match item_type {
                    "agent_message" => {
                        let text = item.get("text").and_then(Value::as_str).unwrap_or("");
                        last_message = text.to_owned();
                        t.events.push(TraceEvent {
                            at_ms: at,
                            kind: "text".into(),
                            name: item.get("phase").and_then(Value::as_str).map(str::to_owned),
                            id,
                            text: short(text),
                            ok: None,
                        });
                    }
                    "reasoning" => {
                        let text = item.get("text").and_then(Value::as_str).unwrap_or("");
                        t.events.push(TraceEvent {
                            at_ms: at,
                            kind: "thinking".into(),
                            name: None,
                            id,
                            text: short(text),
                            ok: None,
                        });
                    }
                    "command_execution" => {
                        let ok = item.get("exit_code").and_then(Value::as_i64) == Some(0)
                            && status != "failed";
                        tool(
                            "shell".into(),
                            item.get("command").and_then(Value::as_str).unwrap_or("").into(),
                            item.get("aggregated_output")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .into(),
                            ok,
                        );
                    }
                    "file_change" => tool(
                        "apply_patch".into(),
                        item.get("changes").map(Value::to_string).unwrap_or_default(),
                        String::new(),
                        status != "failed",
                    ),
                    "mcp_tool_call" => {
                        let server = item.get("server").and_then(Value::as_str).unwrap_or("");
                        let name = item.get("tool").and_then(Value::as_str).unwrap_or("?");
                        let failed =
                            status == "failed" || item.get("error").is_some_and(|e| !e.is_null());
                        tool(
                            format!("mcp__{server}__{name}"),
                            item.get("arguments").map(Value::to_string).unwrap_or_default(),
                            item.get("result")
                                .or(item.get("error"))
                                .map(Value::to_string)
                                .unwrap_or_default(),
                            !failed,
                        );
                    }
                    // `tool_call` wraps the item that does the work (a
                    // `command_execution`, a `collab_tool_call`), counted itself.
                    "tool_call" | "sub_agent_activity" | "agent_message_delta" | "todo_list" => {}
                    other => {
                        let name =
                            item.get("tool").and_then(Value::as_str).unwrap_or(other).to_owned();
                        tool(name, item.to_string(), String::new(), status != "failed");
                    }
                }
            }
            "turn.completed" => {
                t.finished = true;
                let usage = v.get("usage");
                let field =
                    |n: &str| usage.and_then(|u| u.get(n)).and_then(Value::as_u64).unwrap_or(0);
                let cached = field("cached_input_tokens");
                t.input_tokens += field("input_tokens").saturating_sub(cached);
                t.cache_read_tokens += cached;
                t.cache_write_tokens += field("cache_write_input_tokens");
                t.output_tokens += field("output_tokens");
                t.events.push(TraceEvent {
                    at_ms: at,
                    kind: "usage".into(),
                    name: None,
                    id: None,
                    text: usage.map(Value::to_string).unwrap_or_default(),
                    ok: None,
                });
            }
            "turn.failed" | "error" => {
                let message = v
                    .pointer("/error/message")
                    .or(v.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_owned();
                t.limit_hit |= is_limit_text(&message);
                if kind == "turn.failed" {
                    t.finished = true;
                }
                t.events.push(TraceEvent {
                    at_ms: at,
                    kind: "error".into(),
                    name: None,
                    id: None,
                    text: short(&message),
                    ok: Some(false),
                });
                t.error = Some(message);
            }
            _ => {}
        }
    }
    t.reply = last_message;
    // A Codex reconnect notice is an `error` line too; a finished turn wins.
    if t.error.is_some()
        && t.events
            .iter()
            .rev()
            .find(|e| e.kind == "usage" || e.kind == "error")
            .is_some_and(|e| e.kind == "usage")
    {
        t.error = None;
    }
    estimate_codex_cost(&mut t);
    t
}

/// Codex prints tokens but no cost. The estimate uses list prices of
/// OpenAI's GPT-5 family as last known (USD per million tokens: 1.25 input,
/// 0.125 cached input, 10 output) — `[unverified]` for whatever model the
/// account runs now; marked as estimated in every report.
pub fn estimate_codex_cost(t: &mut RunTrace) {
    if t.cost_usd.is_some() {
        return;
    }
    let cost = (t.input_tokens + t.cache_write_tokens) as f64 * 1.25e-6
        + t.cache_read_tokens as f64 * 0.125e-6
        + t.output_tokens as f64 * 10e-6;
    t.cost_usd = Some(cost);
    t.cost_estimated = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<Line> {
        text.lines()
            .enumerate()
            .map(|(i, l)| Line { at_ms: i as u64 * 10, text: l.into() })
            .collect()
    }

    #[test]
    fn claude_stream_json_gives_tools_tokens_and_cost() {
        let out = r#"{"type":"system","subtype":"init","model":"claude-haiku-5-5","tools":["Bash"]}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]},"parent_tool_use_id":null}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"boom","is_error":true}]}}
{"type":"assistant","message":{"content":[{"type":"text","text":"done"}]},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"result":"done","ttft_ms":1373,"total_cost_usd":0.0024,"usage":{"input_tokens":2,"cache_creation_input_tokens":100,"cache_read_input_tokens":300,"output_tokens":4}}"#;
        let t = parse_claude(&lines(out));
        assert_eq!(t.model.as_deref(), Some("claude-haiku-5-5"));
        assert_eq!((t.tool_calls, t.tool_errors), (1, 1));
        assert_eq!(t.reply, "done");
        assert_eq!(t.ttft_ms, Some(1373));
        assert_eq!(t.cost_usd, Some(0.0024));
        assert!(!t.cost_estimated);
        assert_eq!((t.input_tokens, t.cache_read_tokens, t.cache_write_tokens), (2, 300, 100));
        assert!(t.finished && t.error.is_none());
    }

    #[test]
    fn claude_limit_errors_stop_the_bench() {
        let out = r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your usage limit · resets 5pm"}"#;
        let t = parse_claude(&lines(out));
        assert!(t.limit_hit);
        assert!(t.error.is_some());
    }

    #[test]
    fn codex_exec_json_gives_commands_and_estimated_cost() {
        let out = r#"{"type":"thread.started","thread_id":"x"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Running.","phase":"commentary"}}
{"type":"item.started","item":{"id":"item_1","type":"tool_call","tool":"exec"}}
{"type":"item.completed","item":{"id":"item_2","type":"command_execution","command":"echo hi","aggregated_output":"hi","exit_code":0,"status":"completed"}}
{"type":"item.completed","item":{"id":"item_4","type":"command_execution","command":"false","aggregated_output":"","exit_code":1,"status":"failed"}}
{"type":"item.completed","item":{"id":"item_1","type":"tool_call","tool":"exec"}}
{"type":"item.completed","item":{"id":"item_3","type":"agent_message","text":"ok","phase":"final_answer"}}
{"type":"turn.completed","usage":{"input_tokens":29341,"cached_input_tokens":26012,"cache_write_input_tokens":0,"output_tokens":39}}"#;
        let t = parse_codex(&lines(out));
        assert_eq!((t.tool_calls, t.tool_errors), (2, 1));
        assert_eq!(t.reply, "ok");
        assert_eq!((t.input_tokens, t.cache_read_tokens, t.output_tokens), (3329, 26012, 39));
        assert!(t.cost_estimated && t.cost_usd.unwrap() > 0.0);
        assert!(t.finished && t.error.is_none());
    }

    #[test]
    fn codex_failures_are_errors() {
        let out =
            r#"{"type":"turn.failed","error":{"message":"You've reached your usage limit."}}"#;
        let t = parse_codex(&lines(out));
        assert!(t.limit_hit);
        assert!(t.error.is_some());
    }
}
