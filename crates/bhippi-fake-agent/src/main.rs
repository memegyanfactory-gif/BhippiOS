//! A scripted Agent Client Protocol agent for tests: newline-delimited
//! JSON-RPC 2.0 on stdio, no network, no AI.
//!
//! The words in a prompt pick the scenario (first match wins):
//!
//! | word         | behaviour                                                          |
//! |--------------|--------------------------------------------------------------------|
//! | `crash`      | streams one chunk, writes to stderr, exits with code 3 mid-turn    |
//! | `auth`       | answers the prompt with ACP error -32000 (authentication required) |
//! | `garbage`    | writes malformed and unknown lines, then the default reply         |
//! | `tool`       | a read tool (start, update, completed), a failed execute tool      |
//! | `plan`       | a plan update, then a reply                                        |
//! | `permission` | asks permission for an edit; replies differently per option        |
//! | `slow`       | streams 40 chunks 50 ms apart and honours `session/cancel`         |
//! | `usage`      | a `usage_update` and turn usage on the prompt response             |
//! | `info`       | replies with its cwd, env, MCP servers, mode, model and files      |
//! | otherwise    | a thought chunk and a short markdown reply in several chunks       |
//!
//! Flags: `--version` prints a version; `--exit-immediately` exits with code 2
//! before reading anything; `--silent` reads stdin but never answers.
//!
//! With `claude-stream` as the first argument it emulates Claude Code's
//! stream-JSON mode instead (see `claude.rs`); with `codex-app-server` it
//! emulates `codex app-server` (see `codex.rs`).

mod claude;
mod codex;

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if has("--version") {
        println!("bhippi-fake-agent {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if has("--exit-immediately") {
        eprintln!("fake-agent: refusing to start");
        std::process::exit(2);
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
    };
    agent.run();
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
            ("initialize", Some(id)) => self.respond(
                &id,
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": {
                        "loadSession": true,
                        "promptCapabilities": { "image": false, "audio": false, "embeddedContext": false },
                        "mcpCapabilities": { "http": true, "sse": false }
                    },
                    "authMethods": [],
                    "agentInfo": { "name": "bhippi-fake-agent", "version": env!("CARGO_PKG_VERSION") }
                }),
            ),
            ("session/new", Some(id)) => {
                self.sessions += 1;
                self.remember_setup(&params);
                let session_id = format!("fake-session-{}", self.sessions);
                let result = json!({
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
                    "configOptions": [{
                        "id": "model",
                        "name": "Model",
                        "category": "model",
                        "type": "select",
                        "currentValue": "fake-small",
                        "options": [
                            { "value": "fake-small", "name": "Small" },
                            { "value": "fake-large", "name": "Large" }
                        ]
                    }]
                });
                self.respond(&id, result);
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
            ("session/set_config_option", Some(id)) => {
                if params["configId"] == "model" {
                    self.model = params["value"].as_str().unwrap_or_default().to_owned();
                    self.respond(&id, json!({ "configOptions": [] }));
                } else {
                    self.respond_error(&id, -32602, "unknown config option");
                }
            }
            (_, Some(id)) => self.respond_error(&id, -32601, &format!("Method not found: {method}")),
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
        self.turns += 1;
        let turn = self.turns;
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
        let text: String = blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let files: Vec<String> = blocks
            .iter()
            .filter(|b| b["type"] == "resource_link")
            .filter_map(|b| b["uri"].as_str().map(str::to_owned))
            .collect();

        if text.contains("crash") {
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
        } else if text.contains("info") {
            let process_cwd =
                std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default();
            let env = std::env::var("FAKE_AGENT_ECHO").unwrap_or_default();
            let reply = format!(
                "session_cwd={}\nprocess_cwd={}\nenv={}\nmcp={}\nmode={}\nmodel={}\nfiles={}",
                self.cwd,
                process_cwd,
                env,
                self.mcp.join(","),
                self.mode,
                self.model,
                files.join(",")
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
