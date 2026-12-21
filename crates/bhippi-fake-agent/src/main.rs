//! A scripted Agent Client Protocol agent for tests: newline-delimited
//! JSON-RPC 2.0 on stdio, no network, no AI.
//!
//! The words in a prompt pick the scenario (first match wins):
//!
//! | word         | behaviour                                                          |
//! |--------------|--------------------------------------------------------------------|
//! | `[QA pass N` | (at the start) a QA pass: "Fixed: …" on pass 1 unless the text    |
//! |              | says `clean`, else "No issues found"                               |
//! | `crash`      | streams one chunk, writes to stderr, exits with code 3 mid-turn    |
//! | `auth`       | answers the prompt with ACP error -32000 (authentication required) |
//! | `garbage`    | writes malformed and unknown lines, then the default reply         |
//! | `tool`       | a read tool (start, update, completed), a failed execute tool      |
//! | `plan`       | a plan update, then a reply                                        |
//! | `permission` | asks permission for an edit; replies differently per option        |
//! | `slow`       | streams 40 chunks 50 ms apart and honours `session/cancel`         |
//! | `usage`      | a `usage_update` and turn usage on the prompt response             |
//! | `info`       | replies with its cwd, env, MCP servers, mode, model, files and     |
//! |              | image blocks (`images=<mimeType>:<base64 length>`)                 |
//! | `stream N`   | streams N words of markdown fast (`every M ms`, default 2 ms each; |
//! |              | several words per chunk when the timer is coarser); honours cancel |
//! | otherwise    | a thought chunk and a short markdown reply in several chunks       |
//!
//! Flags: `--version` prints a version; `--exit-immediately` exits with code 2
//! before reading anything; `--silent` reads stdin but never answers.
//!
//! `session/new` offers three models in a `model` config option (a group
//! "Fast" with `fake-small` and a group "Smart" with `fake-large` and
//! `fake-huge`; `fake-small` is current) and a `thought_level` option `effort`
//! (low, medium, high; `info` echoes it). `FAKE_ACP_NO_MODELS=1` leaves the
//! option out; `FAKE_ACP_AUTH=1` refuses `session/new` with -32000.
//! `FAKE_ACP_OLD_MODELS=1` offers the same models the older way instead
//! (`models.availableModels` / `currentModelId`, switched with the unstable
//! `session/set_model`; there is no `model` config option then).
//! `FAKE_ACP_AUTH_METHOD=<id>` advertises `<id>` (plus an interactive
//! `oauth-personal`) in `authMethods` and refuses `session/new` with -32000
//! until `authenticate {methodId: <id>}` succeeded; `FAKE_ACP_AUTH_FAILS=1`
//! makes that `authenticate` fail with -32000 (an expired token).
//!
//! Right after `session/new` it sends an `available_commands_update` with two
//! commands (`compress`, `memory` with an input hint).
//!
//! In every mode, `FAKE_AGENT_LOG=<file>` appends `start <args>` at launch and
//! `prompt <mode>` for every turn (and, over ACP, `authenticate <id>`).
//!
//! With `bench` as the first argument it is a free stand-in for Claude
//! Code's print mode in HarnessBench (see `bench.rs`).
//!
//! With `claude-stream` as the first argument it emulates Claude Code's
//! stream-JSON mode instead (see `claude.rs`); with `codex-app-server` it
//! emulates `codex app-server` (see `codex.rs`).

mod bench;
mod claude;
mod codex;

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log(&format!("start {}", args.join(" ")));
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if has("--version") {
        println!("bhippi-fake-agent {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if has("--exit-immediately") {
        eprintln!("fake-agent: refusing to start");
        std::process::exit(2);
    }
    if args.first().is_some_and(|a| a == "bench") {
        bench::run(&args[1..]);
        return;
    }
    if args.first().is_some_and(|a| a == "claude-stream") {
        claude::run(&args[1..]);
        return;
    }
    if args.first().is_some_and(|a| a == "codex-app-server") {
        codex::run(&args[1..]);
        return;
    }
    let mut agent = Agent {
        rx: spawn_reader(),
        backlog: VecDeque::new(),
        silent: has("--silent"),
        sessions: 0,
        turns: 0,
        cwd: String::new(),
        mcp: Vec::new(),
        mode: "default".into(),
        model: "fake-small".into(),
        effort: "medium".into(),
        authenticated: None,
    };
    agent.run();
}

/// Appends `line` to the file named by `FAKE_AGENT_LOG`, if set, so tests can
/// check what a run did (e.g. that listing models sent no prompt).
fn log(line: &str) {
    let Some(path) = std::env::var_os("FAKE_AGENT_LOG").filter(|p| !p.is_empty()) else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

/// Records that a prompt (a turn) reached the agent in `mode`.
pub(crate) fn log_prompt(mode: &str) {
    log(&format!("prompt {mode}"));
}

/// Reads stdin on a thread so turns can wait for `session/cancel` with a timeout.
fn spawn_reader() -> Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            // A client never sends garbage, but a fake agent should not die on it either.
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            if tx.send(value).is_err() {
                break;
            }
        }
    });
    rx
}

struct Agent {
    rx: Receiver<Value>,
    /// Messages read while a turn waited for something else.
    backlog: VecDeque<Value>,
    silent: bool,
    sessions: u32,
    turns: u32,
    cwd: String,
    mcp: Vec<String>,
    mode: String,
    model: String,
    effort: String,
    /// The auth method `authenticate` accepted, if any.
    authenticated: Option<String>,
}

fn env_is(name: &str, value: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == value)
}

/// The non-interactive auth method `FAKE_ACP_AUTH_METHOD` names, if set.
fn auth_method() -> Option<String> {
    std::env::var("FAKE_ACP_AUTH_METHOD").ok().filter(|m| !m.is_empty())
}

impl Agent {
    fn run(&mut self) {
        while let Some(message) = self.next_message() {
            if !self.silent {
                self.dispatch(message);
            }
        }
    }

    fn next_message(&mut self) -> Option<Value> {
        self.backlog.pop_front().or_else(|| self.rx.recv().ok())
    }

    fn dispatch(&mut self, message: Value) {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return; // A response nobody is waiting for.
        };
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match (method, id) {
            ("initialize", Some(id)) => {
                let auth_methods: Vec<Value> = auth_method()
                    .map(|m| {
                        vec![
                            json!({ "id": m, "name": "Cached token" }),
                            json!({ "id": "oauth-personal", "name": "Sign in with a browser" }),
                        ]
                    })
                    .unwrap_or_default();
                self.respond(
                &id,
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": {
                        "loadSession": true,
                        "promptCapabilities": { "image": std::env::var("FAKE_ACP_NO_IMAGES").is_err(), "audio": false, "embeddedContext": false },
                        "mcpCapabilities": { "http": true, "sse": false }
                    },
                    "authMethods": auth_methods,
                    "agentInfo": { "name": "bhippi-fake-agent", "version": env!("CARGO_PKG_VERSION") }
                }),
                );
            }
            ("authenticate", Some(id)) => {
                let method = params["methodId"].as_str().unwrap_or_default().to_owned();
                log(&format!("authenticate {method}"));
                if auth_method().as_deref() == Some(method.as_str())
                    && !env_is("FAKE_ACP_AUTH_FAILS", "1")
                {
                    self.authenticated = Some(method);
                    self.respond(&id, json!({}));
                } else {
                    self.respond_error(&id, -32000, "Authentication required");
                }
            }
            ("session/new", Some(id)) => {
                let needs_auth = auth_method().is_some() && self.authenticated.is_none();
                if env_is("FAKE_ACP_AUTH", "1") || needs_auth {
                    self.respond_error(&id, -32000, "Authentication required");
                    return;
                }
                self.sessions += 1;
                self.remember_setup(&params);
                let session_id = format!("fake-session-{}", self.sessions);
                let mut config_options = vec![json!({
                    "id": "effort",
                    "name": "Thinking",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": "medium",
                    "options": [
                        { "value": "low", "name": "Low" },
                        { "value": "medium", "name": "Medium" },
                        { "value": "high", "name": "High" }
                    ]
                })];
                let old_models = env_is("FAKE_ACP_OLD_MODELS", "1");
                if !env_is("FAKE_ACP_NO_MODELS", "1") && !old_models {
                    config_options.push(json!({
                        "id": "model",
                        "name": "Model",
                        "category": "model",
                        "type": "select",
                        "currentValue": "fake-small",
                        "options": [
                            { "group": "fast", "name": "Fast", "options": [
                                { "value": "fake-small", "name": "Small", "description": "Quick and cheap" }
                            ] },
                            { "group": "smart", "name": "Smart", "options": [
                                { "value": "fake-large", "name": "Large" },
                                { "value": "fake-huge", "name": "Huge", "description": "Slow and thorough" }
                            ] }
                        ]
                    }));
                }
                let mut result = json!({
                    "sessionId": session_id,
                    "modes": {
                        "currentModeId": "default",
                        "availableModes": [
                            { "id": "default", "name": "Default" },
                            { "id": "acceptEdits", "name": "Accept edits" },
                            { "id": "plan", "name": "Plan" },
                            { "id": "bypassPermissions", "name": "Bypass permissions" }
                        ]
                    },
                    "configOptions": config_options
                });
                if old_models {
                    result["models"] = json!({
                        "currentModelId": "fake-small",
                        "availableModels": [
                            { "modelId": "fake-small", "name": "Small", "description": "Quick and cheap" },
                            { "modelId": "fake-large", "name": "Large" },
                            { "modelId": "fake-huge", "name": "Huge", "description": "Slow and thorough" }
                        ]
                    });
                }
                self.respond(&id, result);
                self.update(
                    &session_id,
                    json!({
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": [
                            { "name": "compress", "description": "Compress the context" },
                            { "name": "memory", "description": "Show or add memory", "input": { "hint": "add <text>" } }
                        ]
                    }),
                );
            }
            ("session/load", Some(id)) => {
                self.remember_setup(&params);
                let session_id = params["sessionId"].as_str().unwrap_or_default().to_owned();
                // Replay history the way ACP agents do before answering.
                self.update(
                    &session_id,
                    json!({ "sessionUpdate": "user_message_chunk", "content": { "type": "text", "text": "old question" } }),
                );
                self.update(
                    &session_id,
                    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "old answer" } }),
                );
                self.respond(&id, Value::Null);
            }
            ("session/prompt", Some(id)) => self.prompt(&id, &params),
            ("session/set_mode", Some(id)) => {
                self.mode = params["modeId"].as_str().unwrap_or_default().to_owned();
                self.respond(&id, json!({}));
            }
            ("session/set_model", Some(id)) if env_is("FAKE_ACP_OLD_MODELS", "1") => {
                self.model = params["modelId"].as_str().unwrap_or_default().to_owned();
                self.respond(&id, json!({}));
            }
            ("session/set_config_option", Some(id)) => {
                if params["configId"] == "model" && !env_is("FAKE_ACP_OLD_MODELS", "1") {
                    self.model = params["value"].as_str().unwrap_or_default().to_owned();
                    self.respond(&id, json!({ "configOptions": [] }));
                } else if params["configId"] == "effort" {
                    self.effort = params["value"].as_str().unwrap_or_default().to_owned();
                    self.respond(&id, json!({ "configOptions": [] }));
                } else {
                    self.respond_error(&id, -32602, "unknown config option");
                }
            }
            (_, Some(id)) => {
                self.respond_error(&id, -32601, &format!("Method not found: {method}"))
            }
            // `session/cancel` outside a turn and unknown notifications.
            (_, None) => {}
        }
    }

    fn remember_setup(&mut self, params: &Value) {
        self.cwd = params["cwd"].as_str().unwrap_or_default().to_owned();
        self.mcp = params["mcpServers"]
            .as_array()
            .map(|servers| {
                servers
                    .iter()
                    .map(|s| {
                        let kind = s["type"].as_str().unwrap_or("stdio");
                        let name = s["name"].as_str().unwrap_or_default();
                        let url = s["url"].as_str().unwrap_or_default();
                        let headers = s["headers"].as_array().map_or(0, Vec::len);
                        format!("{kind}:{name}:{url}:{headers}")
                    })
                    .collect()
            })
            .unwrap_or_default();
    }

    fn prompt(&mut self, id: &Value, params: &Value) {
        log_prompt("acp");
        self.turns += 1;
        let turn = self.turns;
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
        // The client's standing guidance block (Bhippi's "plan as a task
        // list") is instructions, not the request: it picks no scenario.
        let is_guidance = |b: &Value| {
            b["type"] == "text"
                && b["text"].as_str().is_some_and(|t| t.starts_with("<bhippi-instructions>"))
        };
        let instructions = blocks.iter().filter(|b| is_guidance(b)).count();
        let text: String = blocks
            .iter()
            .filter(|b| b["type"] == "text" && !is_guidance(b))
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let files: Vec<String> = blocks
            .iter()
            .filter(|b| b["type"] == "resource_link")
            .filter_map(|b| b["uri"].as_str().map(str::to_owned))
            .collect();
        let images: Vec<String> = blocks
            .iter()
            .filter(|b| b["type"] == "image")
            .map(|b| {
                let data = b["data"].as_str().unwrap_or_default();
                format!("{}:{}", b["mimeType"].as_str().unwrap_or("?"), data.len())
            })
            .collect();

        if let Some(pass) = claude::qa_pass(&text) {
            // A QA pass: as in `claude.rs`.
            let verdict = if pass > 1 || text.contains("clean") {
                "No issues found"
            } else {
                "Fixed: the empty state now shows its hint"
            };
            self.chunk(&session, &format!("Reviewed the work (pass {pass}).\n\n{verdict}"));
            self.end_turn(id, "end_turn");
        } else if text.contains("crash") {
            self.chunk(&session, "About to crash");
            eprintln!("fake-agent: simulated crash in turn {turn}");
            let _ = std::io::stderr().flush();
            std::process::exit(3);
        } else if text.contains("auth") {
            self.respond_error(id, -32000, "Authentication required");
        } else if text.contains("garbage") {
            self.raw("{this is not json");
            self.raw("42");
            self.update(&session, json!({ "sessionUpdate": "something_from_the_future", "x": 1 }));
            self.default_reply(id, &session, turn);
        } else if text.contains("tool") {
            self.tool_turn(id, &session);
        } else if text.contains("plan") {
            self.update(
                &session,
                json!({
                    "sessionUpdate": "plan",
                    "entries": [
                        { "content": "Read the code", "priority": "high", "status": "completed" },
                        { "content": "Write the fix", "priority": "medium", "status": "in_progress" },
                        { "content": "Run the tests", "priority": "low", "status": "pending" }
                    ]
                }),
            );
            self.chunk(&session, "Here is my plan.");
            self.end_turn(id, "end_turn");
        } else if text.contains("permission") {
            self.permission_turn(id, &session);
        } else if text.contains("slow") {
            for i in 0..40 {
                self.chunk(&session, &format!("tick {i} "));
                if self.wait_for_cancel(Duration::from_millis(50)) {
                    self.end_turn(id, "cancelled");
                    return;
                }
            }
            self.end_turn(id, "end_turn");
        } else if text.contains("usage") {
            self.chunk(&session, "Counting.");
            self.update(
                &session,
                json!({
                    "sessionUpdate": "usage_update",
                    "used": 1200,
                    "size": 200000,
                    "cost": { "amount": 0.25, "currency": "USD" }
                }),
            );
            self.respond(
                id,
                json!({
                    "stopReason": "end_turn",
                    "usage": { "totalTokens": 150, "inputTokens": 100, "outputTokens": 50, "cachedReadTokens": 20 }
                }),
            );
        } else if let Some((words, every)) = stream_request(&text) {
            self.stream_turn(id, &session, turn, words, every);
        } else if text.contains("filelinks") {
            // Files named as agents name them: inline code the chat links.
            let reply = "Changed `README.md`, `src/main.rs:3` and `notes.txt`; see `src/` too.";
            self.chunk(&session, reply);
            self.end_turn(id, "end_turn");
        } else if text.contains("info") {
            let process_cwd =
                std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default();
            let env = std::env::var("FAKE_AGENT_ECHO").unwrap_or_default();
            let reply = format!(
                "session_cwd={}
process_cwd={}
env={}
mcp={}
mode={}
model={}
effort={}
auth={}
files={}
images={}
instructions={instructions}",
                self.cwd,
                process_cwd,
                env,
                self.mcp.join(","),
                self.mode,
                self.model,
                self.effort,
                self.authenticated.as_deref().unwrap_or("none"),
                files.join(","),
                images.join(",")
            );
            self.chunk(&session, &reply);
            self.end_turn(id, "end_turn");
        } else {
            self.default_reply(id, &session, turn);
        }
    }

    fn default_reply(&mut self, id: &Value, session: &str, turn: u32) {
        self.update(
            session,
            json!({
                "sessionUpdate": "agent_thought_chunk",
                "content": { "type": "text", "text": format!("Thinking about turn {turn}.") }
            }),
        );
        let message_id = format!("msg-{turn}");
        for part in
            ["Hello", " from the **fake** agent", &format!(" (turn {turn}).\n\n"), "- one\n- two\n"]
        {
            self.update(
                session,
                json!({
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": message_id,
                    "content": { "type": "text", "text": part }
                }),
            );
        }
        self.end_turn(id, "end_turn");
    }

    /// Streams `words` words of markdown, one every `every` (batched to keep
    /// the rate when the OS timer is coarse). Ends early on `session/cancel`.
    fn stream_turn(&mut self, id: &Value, session: &str, turn: u32, words: usize, every: Duration) {
        let message_id = format!("msg-{turn}");
        let started = Instant::now();
        let mut sent = 0;
        while sent < words {
            let due = if every.is_zero() {
                words
            } else {
                ((started.elapsed().as_micros() / every.as_micros().max(1)) as usize + 1).min(words)
            };
            if due > sent {
                let chunk: String = (sent..due).map(stream_word).collect();
                self.update(
                    session,
                    json!({
                        "sessionUpdate": "agent_message_chunk",
                        "messageId": message_id,
                        "content": { "type": "text", "text": chunk }
                    }),
                );
                sent = due;
            }
            if self.wait_for_cancel(Duration::from_millis(1)) {
                self.end_turn(id, "cancelled");
                return;
            }
        }
        self.end_turn(id, "end_turn");
    }

    fn tool_turn(&mut self, id: &Value, session: &str) {
        self.update(
            session,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call_1",
                "title": "Read README.md",
                "kind": "read",
                "status": "pending",
                "rawInput": { "path": "README.md" },
                "locations": [{ "path": "README.md" }]
            }),
        );
        self.update(
            session,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_1",
                "status": "in_progress",
                "content": [{ "type": "content", "content": { "type": "text", "text": "# Readme" } }]
            }),
        );
        self.update(
            session,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_1",
                "status": "completed",
                "content": [{ "type": "content", "content": { "type": "text", "text": "# Readme\nhello" } }]
            }),
        );
        self.update(
            session,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call_2",
                "title": "Run tests",
                "kind": "execute",
                "status": "in_progress",
                "rawInput": { "command": "cargo test" }
            }),
        );
        self.update(
            session,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_2",
                "status": "failed",
                "rawOutput": { "exitCode": 1 }
            }),
        );
        self.chunk(session, "The file has a title.");
        self.end_turn(id, "end_turn");
    }

    fn permission_turn(&mut self, id: &Value, session: &str) {
        let path = format!("{}/README.md", self.cwd.trim_end_matches(['/', '\\']));
        self.update(
            session,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "perm_1",
                "title": "Edit README.md",
                "kind": "edit",
                "status": "pending",
                "rawInput": { "path": path }
            }),
        );
        let request_id = json!(format!("perm-req-{}", self.turns));
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "session/request_permission",
            "params": {
                "sessionId": session,
                "toolCall": { "toolCallId": "perm_1", "title": "Edit README.md", "kind": "edit" },
                "options": [
                    { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
                    { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
                    { "optionId": "reject", "name": "Reject", "kind": "reject_once" }
                ]
            }
        }));
        // Wait for the client's answer; a cancel must still be followed by one.
        let outcome = loop {
            let Some(message) = self.rx.recv().ok() else { std::process::exit(0) };
            if message.get("method").is_none() && message.get("id") == Some(&request_id) {
                break message["result"]["outcome"].clone();
            }
            if message.get("method").and_then(Value::as_str) != Some("session/cancel") {
                self.backlog.push_back(message);
            }
        };
        let selected = (outcome["outcome"] == "selected")
            .then(|| outcome["optionId"].as_str().unwrap_or_default().to_owned());
        match selected.as_deref() {
            Some(option @ ("allow" | "always")) => {
                self.update(
                    session,
                    json!({
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": "perm_1",
                        "status": "completed",
                        "content": [{ "type": "diff", "path": path, "oldText": "old", "newText": "new" }]
                    }),
                );
                self.chunk(session, &format!("Permission granted ({option})."));
                self.end_turn(id, "end_turn");
            }
            Some(_) => {
                self.update(
                    session,
                    json!({ "sessionUpdate": "tool_call_update", "toolCallId": "perm_1", "status": "failed" }),
                );
                self.chunk(session, "Permission denied.");
                self.end_turn(id, "end_turn");
            }
            None => {
                self.update(
                    session,
                    json!({ "sessionUpdate": "tool_call_update", "toolCallId": "perm_1", "status": "failed" }),
                );
                self.end_turn(id, "cancelled");
            }
        }
    }

    /// True when `session/cancel` arrives within `wait`; other messages are kept for later.
    fn wait_for_cancel(&mut self, wait: Duration) -> bool {
        let is_cancel =
            |m: &Value| m.get("method").and_then(Value::as_str) == Some("session/cancel");
        if let Some(pos) = self.backlog.iter().position(is_cancel) {
            self.backlog.remove(pos);
            return true;
        }
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(message) if is_cancel(&message) => return true,
                Ok(message) => self.backlog.push_back(message),
                Err(RecvTimeoutError::Timeout) => return false,
                Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
            }
        }
    }

    fn chunk(&mut self, session: &str, text: &str) {
        self.update(
            session,
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }),
        );
    }

    fn update(&mut self, session: &str, update: Value) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": session, "update": update }
        }));
    }

    fn end_turn(&mut self, id: &Value, stop_reason: &str) {
        self.respond(id, json!({ "stopReason": stop_reason }));
    }

    fn respond(&mut self, id: &Value, result: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    fn respond_error(&mut self, id: &Value, code: i64, message: &str) {
        self.send(
            &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        );
    }

    fn send(&mut self, message: &Value) {
        self.raw(&message.to_string());
    }

    fn raw(&mut self, line: &str) {
        let mut out = std::io::stdout().lock();
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            std::process::exit(0); // The client went away.
        }
    }
}

/// `stream 3000` or `stream 3000 every 2 ms`: how many words and how often.
fn stream_request(text: &str) -> Option<(usize, Duration)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let at = words.iter().position(|w| *w == "stream")?;
    let count = words.get(at + 1)?.parse().ok()?;
    let every = words
        .iter()
        .position(|w| *w == "every")
        .and_then(|i| words.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(2);
    Some((count, Duration::from_millis(every)))
}

/// Word `ix` of an endless markdown reply: paragraphs, a list and a fenced
/// code block in a repeating 240-word cycle, each word with its separator.
fn stream_word(ix: usize) -> String {
    const WORDS: [&str; 16] = [
        "the",
        "agent",
        "reads",
        "**every**",
        "file",
        "in",
        "`src`",
        "and",
        "checks",
        "that",
        "the",
        "tests",
        "still",
        "pass",
        "after",
        "each",
    ];
    let pos = ix % 240;
    let word = WORDS[ix % WORDS.len()];
    match pos {
        0 if ix > 0 => format!("\n\n{word} "),
        80 => format!("\n\n- {word} "),
        90 | 100 => format!("\n- {word} "),
        120 => "\n\n```rust\nfn step() -> u32 {\n".to_string(),
        121..=131 => format!("    let x{pos} = {pos}; // {word}\n"),
        132 => "    42\n}\n```\n\n".to_string(),
        160 => format!("\n\n## Step {}\n\n{word} ", ix / 240 + 1),
        _ => format!("{word} "),
    }
}

/// The working folder, for the bench mode's init line.
fn bench_cwd() -> String {
    std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default()
}
