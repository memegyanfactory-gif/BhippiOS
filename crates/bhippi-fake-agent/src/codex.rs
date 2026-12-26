//! `codex-app-server` mode: emulates `codex app-server` (JSON-RPC over stdio,
//! no `"jsonrpc"` field) as described by the schema codex-cli 0.172.0
//! generates, and as it answered with no account signed in.
//!
//! Requests served: `initialize` (others before it get "Not initialized"),
//! `account/read`, `account/rateLimits/read`, `thread/start`, `thread/resume`
//! (thread id `missing` fails like a thread with no rollout), `turn/start`,
//! `turn/interrupt`. Turns stream `turn/started`, item notifications and
//! `turn/completed`; approvals are `item/commandExecution/requestApproval` and
//! `item/fileChange/requestApproval` server requests.
//!
//! The words in a prompt pick the scenario (first match wins):
//!
//! | word         | behaviour                                                            |
//! |--------------|----------------------------------------------------------------------|
//! | `[Quality p` | (at the start) a quality pass or a fresh review: how it stands       |
//! | `[Fresh rev` | (`quality.rs`)                                                       |
//! | `crash`      | streams one delta, writes to stderr, exits with code 3               |
//! | `auth`       | an `unauthorized` error and a failed turn                            |
//! | `limit`      | a full rate-limit window, `usageLimitExceeded`, a failed turn        |
//! | `garbage`    | malformed lines, an unknown notification and an unknown server       |
//! |              | request (its answer is reported), then the default reply             |
//! | `command`    | a command with streamed output (ok) and a failing one                |
//! | `permission` | a command that asks approval (unless `approvalPolicy` is `never`)    |
//! | `edit`       | a file change that asks approval; writes `hello.txt` when accepted   |
//! | `lookup`     | an MCP tool call and a web search                                    |
//! | `plan`       | `turn/plan/updated`, then a reply                                    |
//! | `question`   | `item/tool/requestUserInput` (an option question with "Other" and |
//! |              | a free-text one); replies `answers=<json of the response>`           |
//! | `usage`      | two `thread/tokenUsage/updated` readings, then a reply               |
//! | `slow`       | 40 deltas 50 ms apart; honours `turn/interrupt`                      |
//! | `info`       | replies with cwd, env, settings, MCP config, the prompt text and     |
//! |              | its `localImage` paths (`images=`)                                   |
//! | otherwise    | streamed reasoning summary and a markdown reply                      |
//!
//! `FAKE_CODEX_LOGGED_OUT=1` makes `account/read` report no account
//! (`model/list` still answers, as the real server does signed out).
//!
//! `model/list` answers in two pages: `fake-codex` (default) and
//! `fake-codex-mini`, then `fake-codex-max` (plus a hidden model with
//! `includeHidden`). `FAKE_CODEX_MODELS_REFUSED=1` makes it fail with
//! "401 Unauthorized".

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::quality::Quality;

pub(crate) fn run(args: &[String]) {
    // `codex logout` (after `codex-app-server` and before `app-server`).
    if args.iter().any(|a| a == "logout") {
        println!("Successfully logged out");
        return;
    }
    let mut server = Codex {
        rx: spawn_reader(),
        backlog: VecDeque::new(),
        args: args.join(" "),
        initialized: false,
        thread: String::new(),
        resumed: String::new(),
        cwd: String::new(),
        model: "fake-codex".into(),
        effort: String::new(),
        approval: "on-request".into(),
        sandbox: "workspace-write".into(),
        mcp: Vec::new(),
        turns: 0,
        next_request: 0,
        images: Vec::new(),
    };
    server.run();
}

fn spawn_reader() -> Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            if tx.send(value).is_err() {
                break;
            }
        }
    });
    rx
}

/// What a turn waits for while it is blocked on the client.
enum Wait {
    /// The answer to our server request.
    Answer(Value),
    Interrupted,
}

struct Codex {
    rx: Receiver<Value>,
    backlog: VecDeque<Value>,
    args: String,
    initialized: bool,
    thread: String,
    resumed: String,
    cwd: String,
    model: String,
    /// The last `turn/start` `effort` (kept for later turns, as Codex does).
    effort: String,
    approval: String,
    sandbox: String,
    mcp: Vec<String>,
    turns: u32,
    next_request: u32,
    /// The last `turn/start`'s `localImage` paths (`info` echoes them).
    images: Vec<String>,
}

impl Codex {
    fn run(&mut self) {
        while let Some(message) = self.backlog.pop_front().or_else(|| self.rx.recv().ok()) {
            self.dispatch(&message);
        }
        // stdin closed: the real server exits too.
    }

    fn dispatch(&mut self, message: &Value) {
        let Some(method) = message["method"].as_str() else { return };
        let Some(id) = message.get("id").filter(|id| !id.is_null()).cloned() else {
            if method == "initialized" {
                self.initialized = true;
            }
            return;
        };
        let params = &message["params"];
        if method != "initialize" && !self.initialized {
            self.error(&id, -32600, "Not initialized");
            return;
        }
        match method {
            "initialize" => {
                let name = params["clientInfo"]["name"].as_str().unwrap_or("client");
                self.respond(
                    &id,
                    json!({
                        "userAgent": format!("{name}/0.172.0-fake"),
                        "codexHome": std::env::var("CODEX_HOME").unwrap_or_default(),
                        "platformFamily": "windows", "platformOs": "windows"
                    }),
                );
            }
            "account/read" => {
                let logged_out = std::env::var("FAKE_CODEX_LOGGED_OUT").is_ok_and(|v| v == "1");
                let result = if logged_out {
                    json!({ "account": null, "userId": null, "requiresOpenaiAuth": true, "workspaceRouting": null })
                } else {
                    json!({
                        "account": { "type": "chatgpt", "email": "fake@example.com", "planType": "plus", "workspaceName": null },
                        "userId": "user-fake", "requiresOpenaiAuth": true, "workspaceRouting": null
                    })
                };
                self.respond(&id, result);
            }
            "account/rateLimits/read" => self.respond(
                &id,
                json!({
                    "ordinaryUsageAllowed": true,
                    "rateLimits": limits(20, 1_767_225_600, None),
                    "rateLimitsByLimitId": { "codex": limits(20, 1_767_225_600, None) },
                    "rateLimitResetCredits": null, "accountId": null, "rateLimitUpsell": null
                }),
            ),
            "model/list" => {
                if std::env::var("FAKE_CODEX_MODELS_REFUSED").is_ok_and(|v| v == "1") {
                    self.error(&id, -32600, "401 Unauthorized: sign in to list models");
                } else {
                    let hidden = params["includeHidden"].as_bool().unwrap_or(false);
                    let page = model_page(params["cursor"].as_str(), hidden);
                    self.respond(&id, page);
                }
            }
            "thread/start" | "thread/resume" => {
                crate::log_prompt("codex-thread");
                self.thread(&id, method, params);
            }
            "turn/start" => {
                crate::log_prompt("codex");
                self.turn(&id, params);
            }
            "turn/interrupt" => self.error(&id, -32600, "no active turn to interrupt"),
            other => {
                self.error(&id, -32600, &format!("Invalid request: unknown variant `{other}`"))
            }
        }
    }

    fn thread(&mut self, id: &Value, method: &str, params: &Value) {
        if method == "thread/resume" {
            let thread = params["threadId"].as_str().unwrap_or_default();
            if thread == "missing" {
                self.error(id, -32600, &format!("no rollout found for thread id {thread}"));
                return;
            }
            self.thread = thread.to_owned();
            self.resumed = thread.to_owned();
        } else {
            self.thread = "fake-thread-1".into();
        }
        let text = |k: &str| params[k].as_str().map(str::to_owned);
        self.cwd = text("cwd").unwrap_or_else(cwd);
        if let Some(model) = text("model") {
            self.model = model;
        }
        if let Some(approval) = text("approvalPolicy") {
            self.approval = approval;
        }
        if let Some(sandbox) = text("sandbox") {
            self.sandbox = sandbox;
        }
        self.mcp = params["config"]["mcp_servers"]
            .as_object()
            .map(|servers| {
                servers
                    .iter()
                    .map(|(name, s)| {
                        let url = s["url"].as_str().unwrap_or_default();
                        let headers = s["http_headers"].as_object().map_or(0, |h| h.len());
                        format!("{name}:{url}:{headers}")
                    })
                    .collect()
            })
            .unwrap_or_default();
        let thread = json!({
            "id": self.thread, "sessionId": self.thread, "forkedFromId": null, "parentThreadId": null,
            "preview": "", "ephemeral": false, "modelProvider": "openai", "model": self.model,
            "status": { "type": "idle" }, "cwd": self.cwd, "cliVersion": "0.172.0-fake",
            "source": "vscode", "turns": []
        });
        self.respond(
            id,
            json!({
                "thread": thread, "model": self.model, "modelProvider": "openai", "serviceTier": null,
                "cwd": self.cwd, "approvalPolicy": self.approval, "approvalsReviewer": "user",
                "sandbox": { "type": "readOnly", "networkAccess": false }, "reasoningEffort": null
            }),
        );
        self.notify("thread/started", json!({ "thread": thread }));
    }

    fn turn(&mut self, id: &Value, params: &Value) {
        self.turns += 1;
        let turn = self.turns;
        let turn_id = format!("turn-{turn}");
        if let Some(model) = params["model"].as_str() {
            self.model = model.to_owned();
        }
        if let Some(effort) = params["effort"].as_str() {
            self.effort = effort.to_owned();
        }
        if let Some(approval) = params["approvalPolicy"].as_str() {
            self.approval = approval.to_owned();
        }
        if let Some(kind) = params["sandboxPolicy"]["type"].as_str() {
            self.sandbox = kind.to_owned();
        }
        let text = params["input"]
            .as_array()
            .map(|items| {
                items.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join(" ")
            })
            .unwrap_or_default();
        self.images = params["input"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter(|i| i["type"] == "localImage")
                    .filter_map(|i| i["path"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let turn_value = |status: &str, error: Value| {
            json!({ "id": turn_id, "items": [], "itemsView": "notLoaded", "status": status, "error": error,
                    "startedAt": null, "completedAt": null, "durationMs": null })
        };
        self.respond(id, json!({ "turn": turn_value("inProgress", Value::Null) }));
        self.notify(
            "turn/started",
            json!({ "threadId": self.thread, "turn": turn_value("inProgress", Value::Null) }),
        );
        self.item(
            &turn_id,
            true,
            json!({ "type": "userMessage", "id": format!("user-{turn}"), "clientId": null,
            "content": [{ "type": "text", "text": text, "text_elements": [] }] }),
        );

        let outcome = self.scenario(turn, &turn_id, &text);
        let (status, error) = match outcome {
            Outcome::Completed => ("completed", Value::Null),
            Outcome::Interrupted => ("interrupted", Value::Null),
            Outcome::Failed(error) => ("failed", error),
        };
        self.notify(
            "turn/completed",
            json!({ "threadId": self.thread, "turn": turn_value(status, error) }),
        );
    }

    fn scenario(&mut self, turn: u32, turn_id: &str, text: &str) -> Outcome {
        let msg = format!("msg-{turn}");
        if let Some(quality) = Quality::read(text) {
            if quality.is_slow(text) && self.wait_for_interrupt(Duration::from_secs(2)) {
                return Outcome::Interrupted;
            }
            self.message(turn_id, &msg, &[&quality.reply(text)]);
            Outcome::Completed
        } else if text.contains("crash") {
            self.delta(turn_id, &msg, "About to crash");
            eprintln!("fake-codex: simulated crash in turn {turn}");
            let _ = std::io::stderr().flush();
            std::process::exit(3);
        } else if text.contains("auth") {
            let error = json!({ "message": "401 Unauthorized: sign in again", "codexErrorInfo": "unauthorized",
                                "additionalDetails": null, "misalignment": null });
            self.notify("error", json!({ "error": error, "willRetry": false, "threadId": self.thread, "turnId": turn_id }));
            Outcome::Failed(Value::Null)
        } else if text.contains("limit") {
            self.notify(
                "account/rateLimits/updated",
                json!({ "rateLimits": limits(100, 1_767_225_600, Some("rate_limit_reached")) }),
            );
            let retry = json!({ "message": "Reconnecting... 1/5", "codexErrorInfo": { "responseStreamDisconnected": { "httpStatusCode": null } },
                                "additionalDetails": null, "misalignment": null });
            self.notify("error", json!({ "error": retry, "willRetry": true, "threadId": self.thread, "turnId": turn_id }));
            let error = json!({ "message": "You've hit your usage limit. Try again later.", "codexErrorInfo": "usageLimitExceeded",
                                "additionalDetails": null, "misalignment": null });
            self.notify("error", json!({ "error": error.clone(), "willRetry": false, "threadId": self.thread, "turnId": turn_id }));
            Outcome::Failed(error)
        } else if text.contains("garbage") {
            self.raw("{this is not json");
            self.raw("42");
            self.notify("something/fromTheFuture", json!({ "x": 1 }));
            let request = self.request(
                "item/tool/somethingFromTheFuture",
                json!({ "threadId": self.thread, "turnId": turn_id, "itemId": "q" }),
            );
            let answer = match self.wait_for(&request, Duration::from_secs(10)) {
                Some(Wait::Answer(answer)) => answer,
                Some(Wait::Interrupted) => return Outcome::Interrupted,
                None => Value::Null,
            };
            let code =
                answer["error"]["code"].as_i64().map_or("none".to_owned(), |c| c.to_string());
            self.default_reply(turn, turn_id);
            self.message(
                turn_id,
                &format!("{msg}-b"),
                &[&format!("unknown request answered with error {code}")],
            );
            Outcome::Completed
        } else if text.contains("question") {
            let questions = json!([
                { "id": "lib", "header": "Library", "question": "Which library should we use?",
                  "isOther": true, "isSecret": false,
                  "options": [{ "label": "chrono", "description": "Full-featured" }, { "label": "time", "description": "Smaller" }] },
                { "id": "name", "header": "Name", "question": "What should the crate be called?",
                  "isOther": false, "isSecret": false, "options": null }
            ]);
            let request = self.request(
                "item/tool/requestUserInput",
                json!({ "threadId": self.thread, "turnId": turn_id, "itemId": "ask-1",
                        "isBlocking": true, "questions": questions }),
            );
            let answer = match self.wait_for(&request, Duration::from_secs(30)) {
                Some(Wait::Answer(answer)) => answer,
                Some(Wait::Interrupted) => return Outcome::Interrupted,
                None => Value::Null,
            };
            self.message(turn_id, &msg, &[&format!("answers={}", answer["result"]["answers"])]);
            Outcome::Completed
        } else if text.contains("command") {
            self.command(
                turn_id,
                "call-ok",
                "dir /b",
                &["a.txt\r\n", "b.txt\r\n"],
                "completed",
                Some(0),
            );
            self.command(
                turn_id,
                "call-bad",
                "cargo test",
                &["error: 1 failed\r\n"],
                "failed",
                Some(1),
            );
            self.message(turn_id, &msg, &["Listed the files."]);
            Outcome::Completed
        } else if text.contains("permission") {
            self.permission_turn(turn, turn_id)
        } else if text.contains("edit") {
            self.edit_turn(turn, turn_id)
        } else if text.contains("lookup") {
            let args = json!({ "path": "README.md" });
            let started = json!({ "type": "mcpToolCall", "id": "mcp-1", "server": "bhippi", "tool": "open",
                "status": "inProgress", "arguments": args, "result": null, "error": null, "durationMs": null });
            self.item(turn_id, false, started);
            self.notify("item/mcpToolCall/progress", json!({ "threadId": self.thread, "turnId": turn_id, "itemId": "mcp-1", "message": "opening" }));
            self.item(turn_id, true, json!({ "type": "mcpToolCall", "id": "mcp-1", "server": "bhippi", "tool": "open",
                "status": "completed", "arguments": args, "error": null, "durationMs": 5,
                "result": { "content": [{ "type": "text", "text": "opened README.md" }], "structuredContent": null, "_meta": null } }));
            self.item(turn_id, false, json!({ "type": "webSearch", "id": "ws-1", "query": "", "action": null, "results": null }));
            self.item(turn_id, true, json!({ "type": "webSearch", "id": "ws-1", "query": "rust async",
                "action": { "type": "search", "query": "rust async", "queries": null }, "results": null }));
            self.message(turn_id, &msg, &["Looked it up."]);
            Outcome::Completed
        } else if text.contains("plan") {
            self.notify(
                "turn/plan/updated",
                json!({ "threadId": self.thread, "turnId": turn_id, "explanation": null, "plan": [
                    { "step": "Read the code", "status": "completed" },
                    { "step": "Write the fix", "status": "inProgress" },
                    { "step": "Run the tests", "status": "pending" }
                ]}),
            );
            self.message(turn_id, &msg, &["Here is my plan."]);
            Outcome::Completed
        } else if text.contains("usage") {
            self.usage(turn_id, (1250, 1200, 500, 50), (1250, 1200, 500, 50));
            self.message(turn_id, &msg, &["Counting."]);
            self.usage(turn_id, (2580, 2500, 1000, 80), (1330, 1300, 500, 30));
            Outcome::Completed
        } else if text.contains("stop-race") {
            self.message(turn_id, &msg, &["Finished"]);
            if let Ok(request) = self.rx.recv_timeout(Duration::from_secs(5)) {
                self.error(&request["id"], -32600, "no active turn to interrupt");
            }
            Outcome::Completed
        } else if text.contains("slow") {
            self.item(turn_id, false, agent_message(&msg, ""));
            let mut streamed = String::new();
            for i in 0..40 {
                let part = format!("tick {i} ");
                self.delta(turn_id, &msg, &part);
                streamed.push_str(&part);
                if self.wait_for_interrupt(Duration::from_millis(50)) {
                    return Outcome::Interrupted;
                }
            }
            self.item(turn_id, true, agent_message(&msg, &streamed));
            Outcome::Completed
        } else if text.contains("info") {
            let reply = format!(
                "cwd={}\nprocess_cwd={}\nenv={}\ncodex_home={}\nmodel={}\neffort={}\napproval={}\nsandbox={}\nresume={}\nthread={}\nmcp={}\nargs={}\nimages={}\nprompt={}",
                self.cwd,
                cwd(),
                std::env::var("FAKE_AGENT_ECHO").unwrap_or_default(),
                std::env::var("CODEX_HOME").unwrap_or_default(),
                self.model,
                self.effort,
                self.approval,
                self.sandbox,
                self.resumed,
                self.thread,
                self.mcp.join(","),
                self.args,
                self.images.join(","),
                text
            );
            self.message(turn_id, &msg, &[&reply]);
            Outcome::Completed
        } else {
            self.default_reply(turn, turn_id);
            Outcome::Completed
        }
    }

    fn default_reply(&mut self, turn: u32, turn_id: &str) {
        let reasoning = format!("rs-{turn}");
        self.item(
            turn_id,
            false,
            json!({ "type": "reasoning", "id": reasoning, "summary": [], "content": [] }),
        );
        let thinking = format!("Thinking about turn {turn}.");
        self.notify("item/reasoning/summaryTextDelta", json!({ "threadId": self.thread, "turnId": turn_id, "itemId": reasoning, "delta": thinking, "summaryIndex": 0 }));
        self.item(
            turn_id,
            true,
            json!({ "type": "reasoning", "id": reasoning, "summary": [thinking], "content": [] }),
        );
        let parts = [
            "Hello",
            " from the **fake** codex",
            &format!(" (turn {turn}).\n\n"),
            "- one\n- two\n",
        ];
        self.message(turn_id, &format!("msg-{turn}"), &parts);
    }

    fn permission_turn(&mut self, turn: u32, turn_id: &str) -> Outcome {
        let item = "call-perm";
        let command = "Set-Content README.md new";
        if self.approval == "never" {
            self.command(turn_id, item, command, &["done\r\n"], "completed", Some(0));
            self.message(turn_id, &format!("msg-{turn}"), &["Permission granted (mode)."]);
            return Outcome::Completed;
        }
        let request = self.request("item/commandExecution/requestApproval", json!({
            "kind": "command", "threadId": self.thread, "turnId": turn_id, "itemId": item, "startedAtMs": 0,
            "approvalId": null, "environmentId": null, "reason": "Write README.md outside the sandbox?",
            "command": command, "cwd": self.cwd, "commandActions": [{ "type": "unknown", "command": command }],
            "proposedExecpolicyAmendment": null, "proposedNetworkPolicyAmendments": null
        }));
        let decision = match self.wait_for(&request, Duration::from_secs(60)) {
            Some(Wait::Answer(answer)) => {
                answer["result"]["decision"].as_str().unwrap_or("decline").to_owned()
            }
            Some(Wait::Interrupted) | None => {
                self.resolved(&request);
                return Outcome::Interrupted;
            }
        };
        self.resolved(&request);
        match decision.as_str() {
            "accept" | "acceptForSession" => {
                self.command(turn_id, item, command, &["done\r\n"], "completed", Some(0));
                self.message(
                    turn_id,
                    &format!("msg-{turn}"),
                    &[&format!("Permission granted ({decision}).")],
                );
                Outcome::Completed
            }
            "cancel" => {
                self.command_item(turn_id, item, command, "declined", None, None, true);
                Outcome::Interrupted
            }
            _ => {
                self.command_item(turn_id, item, command, "declined", None, None, true);
                self.message(turn_id, &format!("msg-{turn}"), &["Permission denied."]);
                Outcome::Completed
            }
        }
    }

    fn edit_turn(&mut self, turn: u32, turn_id: &str) -> Outcome {
        let path = format!("{}/hello.txt", self.cwd.trim_end_matches(['/', '\\']));
        let changes = json!([{ "path": path, "kind": { "type": "add" }, "diff": "+hi\n" }]);
        let item = |status: &str| json!({ "type": "fileChange", "id": "patch-1", "changes": changes, "status": status });
        self.item(turn_id, false, item("inProgress"));
        let request = self.request(
            "item/fileChange/requestApproval",
            json!({
                "threadId": self.thread, "turnId": turn_id, "itemId": "patch-1", "startedAtMs": 0,
                "reason": null, "grantRoot": null
            }),
        );
        let decision = match self.wait_for(&request, Duration::from_secs(60)) {
            Some(Wait::Answer(answer)) => {
                answer["result"]["decision"].as_str().unwrap_or("decline").to_owned()
            }
            Some(Wait::Interrupted) | None => {
                self.item(turn_id, true, item("declined"));
                return Outcome::Interrupted;
            }
        };
        if decision.starts_with("accept") {
            let _ = std::fs::write(&path, "hi\n");
            self.item(turn_id, true, item("completed"));
            self.message(
                turn_id,
                &format!("msg-{turn}"),
                &[&format!("Created hello.txt ({decision}).")],
            );
        } else {
            self.item(turn_id, true, item("declined"));
            self.message(turn_id, &format!("msg-{turn}"), &["The edit was declined."]);
        }
        Outcome::Completed
    }

    /// Waits for the answer to `request`; a `turn/interrupt` is answered and ends the wait.
    fn wait_for(&mut self, request: &Value, wait: Duration) -> Option<Wait> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let message = match self.rx.recv_timeout(left) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
            };
            if message.get("method").is_none() && message.get("id") == Some(request) {
                return Some(Wait::Answer(message));
            }
            if message["method"] == "turn/interrupt" {
                self.respond(&message["id"].clone(), json!({}));
                return Some(Wait::Interrupted);
            }
            self.backlog.push_back(message);
        }
    }

    /// True when `turn/interrupt` arrives within `wait`.
    fn wait_for_interrupt(&mut self, wait: Duration) -> bool {
        matches!(self.wait_for(&json!("never-sent"), wait), Some(Wait::Interrupted))
    }

    // -- output helpers -----------------------------------------------------

    fn command(
        &mut self,
        turn_id: &str,
        id: &str,
        command: &str,
        output: &[&str],
        status: &str,
        exit: Option<i64>,
    ) {
        self.command_item(turn_id, id, command, "inProgress", None, None, false);
        for part in output {
            self.notify(
                "item/commandExecution/outputDelta",
                json!({ "threadId": self.thread, "turnId": turn_id, "itemId": id, "delta": part }),
            );
        }
        self.command_item(turn_id, id, command, status, Some(output.concat()), exit, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn command_item(
        &mut self,
        turn_id: &str,
        id: &str,
        command: &str,
        status: &str,
        output: Option<String>,
        exit: Option<i64>,
        completed: bool,
    ) {
        let item = json!({ "type": "commandExecution", "id": id, "pluginId": null, "scriptPath": null,
            "command": command, "cwd": self.cwd, "processId": null, "source": "agent", "status": status,
            "commandActions": [], "aggregatedOutput": output, "exitCode": exit, "durationMs": null });
        self.item(turn_id, completed, item);
    }

    fn message(&mut self, turn_id: &str, id: &str, parts: &[&str]) {
        self.item(turn_id, false, agent_message(id, ""));
        for part in parts {
            self.delta(turn_id, id, part);
        }
        self.item(turn_id, true, agent_message(id, &parts.concat()));
    }

    fn delta(&mut self, turn_id: &str, id: &str, text: &str) {
        self.notify(
            "item/agentMessage/delta",
            json!({ "threadId": self.thread, "turnId": turn_id, "itemId": id, "delta": text }),
        );
    }

    fn usage(&mut self, turn_id: &str, total: (u64, u64, u64, u64), last: (u64, u64, u64, u64)) {
        let breakdown = |(t, i, c, o): (u64, u64, u64, u64)| {
            json!({ "totalTokens": t, "inputTokens": i,
            "cachedInputTokens": c, "cacheWriteInputTokens": 0, "outputTokens": o, "reasoningOutputTokens": 0 })
        };
        self.notify("thread/tokenUsage/updated", json!({ "threadId": self.thread, "turnId": turn_id,
            "tokenUsage": { "total": breakdown(total), "last": breakdown(last), "modelContextWindow": 272_000 } }));
    }

    fn item(&mut self, turn_id: &str, completed: bool, item: Value) {
        let method = if completed { "item/completed" } else { "item/started" };
        let stamp = if completed { "completedAtMs" } else { "startedAtMs" };
        self.notify(
            method,
            json!({ "item": item, "threadId": self.thread, "turnId": turn_id, stamp: 0 }),
        );
    }

    fn resolved(&mut self, request: &Value) {
        self.notify(
            "serverRequest/resolved",
            json!({ "threadId": self.thread, "requestId": request }),
        );
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_request += 1;
        let id = json!(self.next_request);
        self.send(&json!({ "method": method, "id": id, "params": params }));
        id
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({ "method": method, "params": params }));
    }

    fn respond(&mut self, id: &Value, result: Value) {
        self.send(&json!({ "id": id, "result": result }));
    }

    fn error(&mut self, id: &Value, code: i64, message: &str) {
        self.send(&json!({ "error": { "code": code, "message": message }, "id": id }));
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

enum Outcome {
    Completed,
    Interrupted,
    /// The turn's `error` (null when only an `error` notification carried it).
    Failed(Value),
}

fn agent_message(id: &str, text: &str) -> Value {
    json!({ "type": "agentMessage", "id": id, "text": text, "phase": null, "moderation": null,
            "memoryCitation": null, "delivery": null, "questions": null })
}

fn limits(used: u32, resets_at: i64, reached: Option<&str>) -> Value {
    json!({
        "limitId": "codex", "limitName": null, "normalModelSlug": null,
        "primary": { "usedPercent": used, "windowDurationMins": 300, "resetsAt": resets_at },
        "secondary": { "usedPercent": 10, "windowDurationMins": 10080, "resetsAt": resets_at + 500_000 },
        "credits": null, "individualLimit": null, "spendControlReached": null,
        "planType": "plus", "rateLimitReachedType": reached
    })
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()
}

/// One `model/list` page (`ModelListResponse` of 0.172.0): two pages, the
/// second with a hidden model that is only listed with `includeHidden`.
fn model_page(cursor: Option<&str>, include_hidden: bool) -> Value {
    let model = |id: &str, name: &str, default: bool, hidden: bool, efforts: &[&str]| {
        let efforts: Vec<Value> = efforts
            .iter()
            .map(|e| json!({ "reasoningEffort": e, "description": format!("{e} effort") }))
            .collect();
        json!({
            "id": id, "model": id, "upgrade": null, "upgradeInfo": null, "availabilityNux": null,
            "displayName": name, "description": format!("{name}, a fake model."),
            "modelSpecialty": null, "hidden": hidden, "supportedReasoningEfforts": efforts,
            "defaultReasoningEffort": "medium", "inputModalities": ["text", "image"],
            "supportsPersonality": false, "additionalSpeedTiers": [], "serviceTiers": [],
            "defaultServiceTier": null, "availableAccessPrograms": null, "isDefault": default
        })
    };
    match cursor {
        None => json!({
            "data": [
                model("fake-codex", "Fake Codex", true, false, &["low", "medium", "high"]),
                model("fake-codex-mini", "Fake Codex Mini", false, false, &["low", "medium"]),
            ],
            "nextCursor": "page-2"
        }),
        Some(_) => {
            let mut data =
                vec![model("fake-codex-max", "Fake Codex Max", false, false, &["high", "xhigh"])];
            if include_hidden {
                data.push(model("fake-codex-secret", "Secret", false, true, &[]));
            }
            json!({ "data": data, "nextCursor": null })
        }
    }
}
