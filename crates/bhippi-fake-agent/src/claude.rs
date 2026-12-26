//! `claude-stream` mode: emulates `claude -p --input-format stream-json
//! --output-format stream-json --verbose --include-partial-messages
//! --permission-prompt-tool=stdio` as observed from Claude Code 2.1.331.
//!
//! Control protocol: `initialize`, `interrupt`, `set_model`,
//! `set_permission_mode` requests are answered; permission prompts are sent as
//! `can_use_tool` control requests. Each turn starts with `system/init` and
//! ends with a `result` message.
//!
//! The words in a prompt pick the scenario (first match wins):
//!
//! | word         | behaviour                                                         |
//! |--------------|-------------------------------------------------------------------|
//! | `[Quality p` | (at the start) a quality pass or a fresh review (`quality.rs`):   |
//! | `[Fresh rev` | a Read, an Edit and a Bash call, then the benchmark or the points |
//! | `flaky`      | the first such prompt of a session fails as overloaded (529), |
//! |              | later ones get the default reply                                  |
//! | `overloaded` | always fails as overloaded (529)                                  |
//! | `quietturn`  | sends nothing for 3 seconds, then the default reply               |
//! | `samecall`   | the same failing Read call three times, then text                 |
//! | `[Landing c` | (at the start) Bhippi's landing follow-up: "Fixed: …", no tools  |
//! | `landing`    | an Edit ticking a box in `NOTES.md` without evidence, then a reply |
//! |              | naming a missing file and claiming the tests pass (no test run)  |
//! | `subagent`   | TodoWrite (one task in progress), an `Agent` subagent call, then  |
//! |              | TodoWrite with every task done                                    |
//! | `crash`      | streams one text delta, writes to stderr, exits with code 3       |
//! | `auth`       | the captured "Not logged in" turn (`authentication_failed`)       |
//! | `limit`      | a rejected `rate_limit_event` and a `rate_limit` API error        |
//! | `garbage`    | malformed and unknown lines, then the default reply               |
//! | `tool`       | a Read tool (ok) and a Bash tool (error), then text               |
//! | `exitplan`   | an `ExitPlanMode` call asked through `can_use_tool` (input with   |
//! |              | `plan` and `planFilePath`, as the CLI fills them in); allowed:   |
//! |              | takes the `setMode` update, replies `approved mode=<mode>`;      |
//! |              | denied: replies `keep planning: <message>`                       |
//! | `plan`       | a `TodoWrite` call, then text                                     |
//! | `tasks`      | `TaskCreate` twice and a `TaskUpdate`, then text                  |
//! | `permission` | an Edit that asks `can_use_tool` (unless bypassPermissions)       |
//! | `question`   | an `AskUserQuestion` call (two questions, one multi-select) asked |
//! |              | through `can_use_tool`; replies `answers=<json>` or `skipped=..`   |
//! | `steer`      | a Bash step; a message sent mid-turn is read in the same turn,   |
//! |              | echoed, answered "I saw your message: …" (one result)            |
//! | `slow`       | 40 text deltas 50 ms apart; honours the `interrupt` request       |
//! |              | (messages sent meanwhile stay queued: the answer lists them under |
//! |              | `still_queued` and they run right after, as the real CLI does)    |
//! | `usage`      | text, then a result with usage, cost and `modelUsage`             |
//! | `history`    | replies `history=<the conversation's prompts, joined by |>`      |
//! | `info`       | replies with cwd, env, flags, MCP config, the prompt text and its |
//! |              | image blocks (`images=<media type>:<bytes>,...`)                  |
//! | otherwise    | streamed thinking and a markdown reply                            |
//!
//! Slash commands: `initialize` lists [`commands`] (as 2.1.332 shapes them:
//! `name`, `description`, `argumentHint`, `builtin`, `aliases`), each turn's
//! `system/init` names them in `slash_commands` and the skills in `skills`.
//! A prompt `/compact [focus]` compacts like the real CLI (a `status:
//! compacting`, then `compact_boundary` with `trigger: manual`, then a
//! result, no model turn); `/context` answers a synthetic usage line.
//!
//! With `--replay-user-messages`, a user message carrying a `uuid` is echoed
//! back when its turn starts (and when a turn takes it in mid-way).
//!
//! `rewind_conversation {target_message_uuid}` drops that prompt and every
//! later one from the conversation (as verified on 2.1.332), answering
//! `{rewound, targetMessageUuid, prefillText}` or `reason: target_not_found`.
//! `--resume <id> --fork-session --session-id <new>` runs as session `<new>`.
//!
//! A `fake-limit` file in `CLAUDE_CONFIG_DIR` makes every turn hit the
//! 5-hour limit (resetting an hour later), whatever the prompt; `auth status`
//! and `auth logout` read and delete `fake-login.json` there. Sessions are
//! kept per signed-in `CLAUDE_CONFIG_DIR` (one with a `fake-login.json`) as
//! the real CLI keeps them (a marker file in `fake-sessions`): `--resume <id>` of a session that folder never ran ends
//! with "No conversation found with session ID: <id>" and exit code 1, before
//! `initialize` is answered (as verified on 2.1.332).
//!
//! `FAKE_CLAUDE_LOGGED_OUT=1` makes `initialize` report no account (and the
//! short generic model list the real CLI then gives); `FAKE_CLAUDE_NO_MODELS=1`
//! makes it list no models. `initialize` otherwise lists three models: a
//! `default` entry, `opus` (both with effort levels) and `fake-haiku-1`.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::quality::Quality;

struct Flags {
    model: String,
    effort: String,
    mode: String,
    resume: Option<String>,
    session_id: Option<String>,
    mcp: Vec<String>,
}

fn parse_flags(args: &[String]) -> Flags {
    let value =
        |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let mcp = value("--mcp-config")
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|config| config.get("mcpServers").and_then(Value::as_object).cloned())
        .map(|servers| {
            servers
                .iter()
                .map(|(name, s)| {
                    let kind = s["type"].as_str().unwrap_or("stdio");
                    let url = s["url"].as_str().unwrap_or_default();
                    let headers = s["headers"].as_object().map_or(0, |h| h.len());
                    format!("{kind}:{name}:{url}:{headers}")
                })
                .collect()
        })
        .unwrap_or_default();
    Flags {
        model: value("--model").unwrap_or_else(|| "fake-claude".into()),
        effort: value("--effort").unwrap_or_default(),
        mode: value("--permission-mode").unwrap_or_else(|| "default".into()),
        resume: value("--resume"),
        session_id: value("--session-id"),
        mcp,
    }
}

/// `auth status --json` and `auth logout`, as the real CLI's subcommands:
/// "signed in" means `<CLAUDE_CONFIG_DIR>/fake-login.json` exists; its JSON
/// (`{"email", "orgId", "orgName", "subscriptionType"}`) is the identity.
/// Logging out deletes it. The status also echoes `configDirectory`,
/// `secureStorageDir` and whether `ANTHROPIC_API_KEY` is non-empty, so
/// tests can check the environment an account's commands run with.
fn auth(args: &[String]) {
    let dir = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_default();
    let login = std::path::Path::new(&dir).join("fake-login.json");
    if args.first().is_some_and(|a| a == "logout") {
        let _ = std::fs::remove_file(&login);
        println!("Successfully logged out from your Anthropic account.");
        return;
    }
    let identity: Option<Value> = (!dir.is_empty())
        .then(|| std::fs::read_to_string(&login).ok())
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok());
    let mut status = json!({
        "loggedIn": identity.is_some(),
        "authMethod": if identity.is_some() { "claude.ai" } else { "none" },
        "apiProvider": "firstParty",
        "configDirectory": dir,
        "secureStorageDir": std::env::var("CLAUDE_SECURESTORAGE_CONFIG_DIR").ok(),
        "apiKeySet": std::env::var("ANTHROPIC_API_KEY").is_ok_and(|k| !k.is_empty()),
    });
    if let (Some(identity), Some(out)) =
        (identity.as_ref().and_then(Value::as_object), status.as_object_mut())
    {
        for (k, v) in identity {
            out.insert(k.clone(), v.clone());
        }
    }
    println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default());
    if identity.is_none() {
        std::process::exit(1);
    }
}

/// `<CLAUDE_CONFIG_DIR>/fake-limit` exists: every turn of this account hits
/// its usage limit (for tests of switching accounts).
fn account_used_up() -> bool {
    std::env::var("CLAUDE_CONFIG_DIR")
        .is_ok_and(|dir| !dir.is_empty() && std::path::Path::new(&dir).join("fake-limit").exists())
}

/// Where this account's sessions are remembered: only in a test account's
/// own `CLAUDE_CONFIG_DIR` (one with a `fake-login.json`), never in a real
/// Claude Code folder the variable may point at.
fn sessions_dir() -> Option<std::path::PathBuf> {
    let dir = std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|dir| !dir.is_empty())?;
    let dir = std::path::Path::new(&dir);
    dir.join("fake-login.json").exists().then(|| dir.join("fake-sessions"))
}

pub(crate) fn run(args: &[String]) {
    if args.first().is_some_and(|a| a == "auth") {
        auth(&args[1..]);
        return;
    }
    let flags = parse_flags(args);
    // A fork runs under its own new id; a resume under the resumed one.
    let fork = args.iter().any(|a| a == "--fork-session");
    let session = (if fork { flags.session_id.clone() } else { None })
        .or_else(|| flags.resume.clone())
        .or_else(|| flags.session_id.clone())
        .unwrap_or_else(|| "fake-claude-session".into());
    if let Some(sessions) = sessions_dir() {
        if let Some(id) = flags.resume.as_ref().filter(|id| !sessions.join(id).exists()) {
            eprintln!("No conversation found with session ID: {id}");
            std::process::exit(1);
        }
        let _ = std::fs::create_dir_all(&sessions);
        let _ = std::fs::write(sessions.join(&session), "");
    }
    let mut agent = Claude {
        rx: spawn_reader(),
        backlog: VecDeque::new(),
        session,
        flags,
        turns: 0,
        args: args.join(" "),
        history: Vec::new(),
    };
    agent.run();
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

struct Claude {
    rx: Receiver<Value>,
    backlog: VecDeque<Value>,
    session: String,
    flags: Flags,
    turns: u32,
    args: String,
    /// The conversation's prompts (uuid, text), for rewinds.
    history: Vec<(String, String)>,
}

impl Claude {
    fn run(&mut self) {
        while let Some(message) = self.backlog.pop_front().or_else(|| self.rx.recv().ok()) {
            match message["type"].as_str() {
                Some("control_request") => {
                    let id = message["request_id"].as_str().unwrap_or_default().to_owned();
                    self.control(&id, &message["request"]);
                }
                Some("user") => self.turn(&message),
                _ => {}
            }
        }
        // stdin closed: the real CLI exits too.
    }

    fn control(&mut self, id: &str, request: &Value) {
        match request["subtype"].as_str().unwrap_or_default() {
            "initialize" => {
                let logged_out = std::env::var("FAKE_CLAUDE_LOGGED_OUT").is_ok_and(|v| v == "1");
                let account = if logged_out {
                    json!({ "tokenSource": "none", "apiProvider": "firstParty" })
                } else {
                    json!({ "tokenSource": "claude.ai", "subscriptionType": "max", "apiProvider": "firstParty" })
                };
                let no_models = std::env::var("FAKE_CLAUDE_NO_MODELS").is_ok_and(|v| v == "1");
                let models = if no_models { json!([]) } else { models(logged_out) };
                self.success(
                    id,
                    json!({
                        "commands": commands(), "agents": [], "output_style": "default",
                        "models": models,
                        "account": account, "pid": std::process::id(),
                        "claude_code_version": "2.1.331-fake",
                        "current_permission_mode": self.flags.mode,
                        "session_state": "idle"
                    }),
                );
            }
            "set_model" => {
                self.flags.model = request["model"].as_str().unwrap_or("default").to_owned();
                let model = self.flags.model.clone();
                self.success(id, json!({ "model": model }));
            }
            "set_permission_mode" => {
                self.flags.mode = request["mode"].as_str().unwrap_or("default").to_owned();
                let mode = self.flags.mode.clone();
                self.success(id, json!({ "mode": mode }));
                self.send(&json!({ "type": "system", "subtype": "status", "status": null, "permissionMode": mode, "session_id": self.session }));
            }
            "interrupt" => self.answer_interrupt(id),
            "rewind_conversation" => {
                let target = request["target_message_uuid"].as_str().unwrap_or_default();
                match self.history.iter().position(|(uuid, _)| uuid == target) {
                    Some(at) => {
                        let prefill = self.history[at].1.clone();
                        self.history.truncate(at);
                        self.success(
                            id,
                            json!({ "rewound": true, "targetMessageUuid": target, "prefillText": prefill, "precedingAssistantUuid": null }),
                        );
                    }
                    None => self.success(
                        id,
                        json!({ "rewound": false, "prefillText": null, "error": "target not found", "reason": "target_not_found" }),
                    ),
                }
            }
            other => self.send(&json!({
                "type": "control_response",
                "response": { "subtype": "error", "request_id": id, "error": format!("unsupported: {other}") }
            })),
        }
    }

    fn turn(&mut self, message: &Value) {
        crate::log_prompt("claude");
        self.turns += 1;
        let turn = self.turns;
        let text = match &message["message"]["content"] {
            Value::String(s) => s.clone(),
            Value::Array(blocks) => {
                blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(" ")
            }
            _ => String::new(),
        };
        let images: Vec<String> = message["message"]["content"]
            .as_array()
            .map(|blocks| {
                blocks
                    .iter()
                    .filter(|b| b["type"] == "image")
                    .map(|b| {
                        let data = b["source"]["data"].as_str().unwrap_or_default();
                        format!(
                            "{}:{}",
                            b["source"]["media_type"].as_str().unwrap_or("?"),
                            data.len()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let uuid = message["uuid"].as_str().unwrap_or_default().to_owned();
        self.history.push((uuid, text.clone()));
        // The keywords below are read from the person's own message only, not
        // from a carried-over summary of earlier replies Bhippi put before it.
        let full = text.clone();
        let text = full
            .rsplit_once("The user's message:\n\n")
            .map_or_else(|| full.clone(), |(_, ask)| ask.to_string());
        if self.args.contains("--replay-user-messages") && message["uuid"].is_string() {
            let mut echo = message.clone();
            echo["isReplay"] = Value::Bool(true);
            self.send(&echo);
        }
        self.send(&json!({
            "type": "system", "subtype": "init", "cwd": cwd(), "session_id": self.session,
            "tools": ["Bash", "Edit", "Read", "TodoWrite", "TaskCreate", "TaskUpdate", "ExitPlanMode"],
            "mcp_servers": [], "model": self.flags.model, "permissionMode": self.flags.mode,
            "apiKeySource": "none", "claude_code_version": "2.1.331-fake",
            "slash_commands": command_names(false), "skills": command_names(true),
            "uuid": format!("init-{turn}")
        }));

        if text.trim_start().starts_with("/compact") {
            // The real CLI compacts without a model turn.
            self.send(&json!({ "type": "system", "subtype": "status", "status": "compacting", "session_id": self.session }));
            self.send(&json!({
                "type": "system", "subtype": "compact_boundary", "session_id": self.session,
                "compact_metadata": { "trigger": "manual", "pre_tokens": 1234 }
            }));
            self.result_ok(None);
        } else if text.trim_start().starts_with("/context") {
            self.stream_text(
                &format!("msg-{turn}"),
                0,
                &["Context: 12k of 200k tokens used (6%)."],
            );
            self.result_ok(None);
        } else if let Some(quality) = Quality::read(&text) {
            self.quality_turn(turn, quality, &text);
        } else if text.contains("flaky")
            && self.history.iter().filter(|(_, t)| t.contains("flaky")).count() == 1
        {
            // Overloaded the first time this session sees it, fine after.
            self.api_error("overloaded", Some(529), "API Error: 529 Overloaded");
        } else if text.contains("overloaded") {
            self.api_error("overloaded", Some(529), "API Error: 529 Overloaded");
        } else if text.contains("quietturn") {
            // Says nothing for 3 seconds, then answers.
            std::thread::sleep(Duration::from_secs(3));
            self.default_reply(turn);
        } else if text.contains("samecall") {
            for n in 0..3 {
                let id = format!("t-rep-{n}");
                self.tool_use(turn, &id, "Read", json!({ "file_path": "same.rs" }));
                self.tool_result(&id, "File does not exist.", true, None);
            }
            self.stream_text(&format!("msg-{turn}-end"), 0, &["I could not read it."]);
            self.result_ok(None);
        } else if text.trim_start().starts_with("[Landing check]") {
            self.stream_text(&format!("msg-{turn}"), 0, &["Fixed: the evidence is now written."]);
            self.result_ok(None);
        } else if text.contains("landing") {
            self.tool_use(
                turn,
                "t-edit",
                "Edit",
                json!({ "file_path": "NOTES.md", "old_string": "- [ ] Ship it", "new_string": "- [x] Ship it" }),
            );
            self.tool_result("t-edit", "The file NOTES.md has been updated.", false, None);
            self.stream_text(
                &format!("msg-{turn}-end"),
                0,
                &["Updated `NOTES.md` and created `src/ghost.rs`.\nAll tests pass."],
            );
            self.result_ok(None);
        } else if text.contains("subagent") {
            self.subagent_plan_turn(turn);
        } else if text.contains("crash") {
            self.stream_text(&format!("msg-{turn}"), 0, &["About to crash"]);
            eprintln!("fake-claude: simulated crash in turn {turn}");
            let _ = std::io::stderr().flush();
            std::process::exit(3);
        } else if text.contains("auth") {
            self.api_error("authentication_failed", None, "Not logged in · Please run /login");
        } else if account_used_up() {
            // This account (its config folder) is out of its 5-hour limit,
            // whatever the prompt: resets an hour from now.
            let resets_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
                + 3600;
            self.send(&json!({
                "type": "rate_limit_event",
                "rate_limit_info": { "status": "rejected", "resetsAt": resets_at, "rateLimitType": "five_hour", "utilization": 1.0 },
                "uuid": "rl-1", "session_id": self.session
            }));
            self.api_error("rate_limit", Some(429), "You've hit your limit · resets in an hour");
        } else if text.contains("limit") {
            self.plan_limit();
        } else if text.contains("garbage") {
            self.raw("{this is not json");
            self.raw("42");
            self.send(&json!({ "type": "something_from_the_future", "x": 1 }));
            self.send(&json!({ "type": "system", "subtype": "api_retry", "attempt": 1 }));
            self.default_reply(turn);
        } else if text.contains("tool") {
            self.tool_use(turn, "t-read", "Read", json!({ "file_path": "README.md" }));
            self.tool_result("t-read", "# Readme\nhello", false, None);
            self.tool_use(turn, "t-bash", "Bash", json!({ "command": "cargo test" }));
            self.tool_result("t-bash", "exit code 1", true, None);
            self.stream_text(&format!("msg-{turn}-end"), 0, &["The file has a title."]);
            self.result_ok(None);
        } else if text.contains("exitplan") {
            self.exit_plan_turn(turn);
        } else if text.contains("plan") {
            self.tool_use(
                turn,
                "t-todo",
                "TodoWrite",
                json!({ "todos": [
                    { "content": "Read the code", "status": "completed", "activeForm": "Reading" },
                    { "content": "Write the fix", "status": "in_progress", "activeForm": "Writing" },
                    { "content": "Run the tests", "status": "pending", "activeForm": "Running" }
                ]}),
            );
            self.tool_result("t-todo", "Todos have been modified successfully.", false, None);
            self.stream_text(&format!("msg-{turn}-end"), 0, &["Here is my plan."]);
            self.result_ok(None);
        } else if text.contains("tasks") {
            self.tool_use(
                turn,
                "t-c1",
                "TaskCreate",
                json!({ "subject": "Write code", "description": "x" }),
            );
            self.tool_result(
                "t-c1",
                "Task #1 created successfully: Write code",
                false,
                Some(json!({ "task": { "id": "1", "subject": "Write code" } })),
            );
            self.tool_use(
                turn,
                "t-c2",
                "TaskCreate",
                json!({ "subject": "Test it", "description": "y" }),
            );
            self.tool_result("t-c2", "Task #2 created successfully: Test it", false, None);
            self.tool_use(
                turn,
                "t-u1",
                "TaskUpdate",
                json!({ "taskId": "1", "status": "in_progress" }),
            );
            self.tool_result("t-u1", "Updated task #1 status", false, None);
            self.stream_text(&format!("msg-{turn}-end"), 0, &["Tasks set."]);
            self.result_ok(None);
        } else if text.contains("longcmd") {
            self.long_command_turn(turn);
        } else if text.contains("permission") {
            self.permission_turn(turn);
        } else if text.contains("question") {
            self.question_turn(turn);
        } else if text.contains("steer") {
            self.steer_turn(turn);
        } else if text.contains("slow") {
            let id = format!("msg-{turn}");
            self.message_start(&id);
            let mut streamed = String::new();
            for i in 0..40 {
                let part = format!("tick {i} ");
                self.delta(0, "text_delta", "text", &part);
                streamed.push_str(&part);
                if self.wait_for_interrupt(Duration::from_millis(50)) {
                    // Inferred: an interrupted turn ends with an error result.
                    self.send(&json!({
                        "type": "result", "subtype": "error_during_execution", "is_error": true,
                        "session_id": self.session, "errors": ["Request was aborted."], "uuid": "res"
                    }));
                    return;
                }
            }
            self.assistant(&id, json!([{ "type": "text", "text": streamed }]));
            self.result_ok(None);
        } else if text.contains("usage") {
            self.stream_text(&format!("msg-{turn}"), 0, &["Counting."]);
            self.result_ok(Some(json!({
                "total_cost_usd": 0.25,
                "usage": { "input_tokens": 100, "output_tokens": 50, "cache_read_input_tokens": 20, "cache_creation_input_tokens": 5 },
                "modelUsage": { "fake-claude": { "inputTokens": 100, "outputTokens": 50, "costUSD": 0.25, "contextWindow": 200000 } }
            })));
        } else if text.contains("wakeup") {
            // The turn ends while background work runs; when that finishes
            // the CLI starts a turn by itself (nobody sent a message).
            self.stream_text(&format!("msg-{turn}"), 0, &["Waiting for the build."]);
            self.result_ok(None);
            std::thread::sleep(std::time::Duration::from_millis(300));
            self.stream_text(&format!("msg-{turn}-woke"), 0, &["The build passed."]);
            self.result_ok(None);
        } else if text.contains("history") {
            let prompts: Vec<&str> = self.history.iter().map(|(_, t)| t.as_str()).collect();
            let reply = format!("history={}", prompts.join("|"));
            self.stream_text(&format!("msg-{turn}"), 0, &[&reply]);
            self.result_ok(None);
        } else if text.contains("info") {
            let reply = format!(
                "cwd={}\nenv={}\nconfig_dir={}\nmodel={}\neffort={}\nmode={}\nresume={}\nsession={}\nmcp={}\nargs={}\nimages={}\nprompt={}",
                cwd(),
                std::env::var("FAKE_AGENT_ECHO").unwrap_or_default(),
                std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_default(),
                self.flags.model,
                self.flags.effort,
                self.flags.mode,
                self.flags.resume.clone().unwrap_or_default(),
                self.session,
                self.flags.mcp.join(","),
                self.args,
                images.join(","),
                full
            );
            self.stream_text(&format!("msg-{turn}"), 0, &[&reply]);
            self.result_ok(None);
        } else {
            self.default_reply(turn);
        }
    }

    /// A task list kept up to date while a subagent does the middle task:
    /// TodoWrite (one in progress), an `Agent` call, TodoWrite (all done).
    fn subagent_plan_turn(&mut self, turn: u32) {
        let todos = |second: &str, third: &str| {
            json!({ "todos": [
                { "content": "Read the code", "status": "completed", "activeForm": "Reading the code" },
                { "content": "Survey the callers", "status": second, "activeForm": "Surveying the callers" },
                { "content": "Write the fix", "status": third, "activeForm": "Writing the fix" }
            ]})
        };
        self.tool_use(turn, "t-todo-1", "TodoWrite", todos("in_progress", "pending"));
        self.tool_result("t-todo-1", "Todos have been modified successfully.", false, None);
        self.tool_use(
            turn,
            "t-agent",
            "Agent",
            json!({ "description": "Find the callers", "prompt": "x", "subagent_type": "Explore" }),
        );
        self.tool_result("t-agent", "Three callers.", false, None);
        self.tool_use(turn, "t-todo-2", "TodoWrite", todos("completed", "completed"));
        self.tool_result("t-todo-2", "Todos have been modified successfully.", false, None);
        self.stream_text(&format!("msg-{turn}-end"), 0, &["All three tasks are done."]);
        self.result_ok(None);
    }

    fn default_reply(&mut self, turn: u32) {
        let id = format!("msg-{turn}");
        self.message_start(&id);
        let thinking = format!("Thinking about turn {turn}.");
        self.delta(0, "thinking_delta", "thinking", &thinking);
        self.assistant(
            &id,
            json!([{ "type": "thinking", "thinking": thinking, "signature": "sig" }]),
        );
        let parts = [
            "Hello",
            " from the **fake** claude",
            &format!(" (turn {turn}).\n\n"),
            "- one\n- two\n",
        ];
        for part in parts {
            self.delta(1, "text_delta", "text", part);
        }
        self.assistant(&id, json!([{ "type": "text", "text": parts.concat() }]));
        self.result_ok(None);
    }

    /// Asks two questions with `AskUserQuestion` and replies with what came back.
    fn question_turn(&mut self, turn: u32) {
        let input = json!({ "questions": [
            { "question": "Which library should we use?", "header": "Library", "multiSelect": false,
              "options": [
                { "label": "chrono", "description": "Full-featured dates and times" },
                { "label": "time", "description": "Smaller, no time zones" }
              ] },
            { "question": "Which checks should run?", "header": "Checks", "multiSelect": true,
              "options": [
                { "label": "Tests", "description": "cargo test" },
                { "label": "Lints", "description": "cargo clippy" }
              ] }
        ]});
        self.tool_use(turn, "t-ask", "AskUserQuestion", input.clone());
        let request_id = format!("ask-{turn}");
        self.send(&json!({
            "type": "control_request",
            "request_id": request_id,
            "request": {
                "subtype": "can_use_tool", "tool_name": "AskUserQuestion",
                "display_name": "AskUserQuestion", "input": input, "tool_use_id": "t-ask"
            }
        }));
        let answer = loop {
            let Ok(message) = self.rx.recv() else { std::process::exit(0) };
            match message["type"].as_str() {
                Some("control_response")
                    if message["response"]["request_id"] == request_id.as_str() =>
                {
                    break message["response"]["response"].clone();
                }
                Some("control_request") if message["request"]["subtype"] == "interrupt" => {
                    let id = message["request_id"].as_str().unwrap_or_default().to_owned();
                    self.answer_interrupt(&id);
                }
                _ => self.backlog.push_back(message),
            }
        };
        let reply = if answer["behavior"] == "allow" {
            let answers = &answer["updatedInput"]["answers"];
            self.tool_result("t-ask", &format!("User answered: {answers}"), false, None);
            format!("answers={answers}")
        } else {
            let reason = answer["message"].as_str().unwrap_or("denied").to_owned();
            self.tool_result("t-ask", &reason, true, None);
            format!("skipped={reason}")
        };
        self.stream_text(&format!("msg-{turn}-end"), 0, &[&reply]);
        self.result_ok(None);
    }

    /// Asks the client and waits for its answer.
    fn ask(&mut self, id: &str, request: Value) -> Value {
        self.send(&json!({ "type": "control_request", "request_id": id, "request": request }));
        loop {
            let Ok(message) = self.rx.recv() else { std::process::exit(0) };
            if message["type"] == "control_response" && message["response"]["request_id"] == id {
                return message["response"]["response"].clone();
            }
            self.backlog.push_back(message);
        }
    }

    /// A command longer than Windows takes: the hook, then the permission
    /// for what it made of it, as 2.1.348 does.
    fn long_command_turn(&mut self, turn: u32) {
        let mut input = json!({ "command": format!("echo start # {}", "x".repeat(40_000)) });
        self.tool_use(turn, "t-long", "Bash", input.clone());
        let hook = json!({
            "subtype": "hook_callback", "callback_id": "bhippi-long-command",
            "tool_use_id": "t-long",
            "input": { "hook_event_name": "PreToolUse", "tool_name": "Bash",
                "tool_use_id": "t-long", "tool_input": input }
        });
        let answer = self.ask("hook-1", hook);
        let updated = &answer["hookSpecificOutput"]["updatedInput"];
        if updated.is_object() {
            input = updated.clone();
        }
        let request = json!({ "subtype": "can_use_tool", "tool_name": "Bash",
            "input": input, "tool_use_id": "t-long" });
        let answer = self.ask("perm-long", request);
        let command = answer["updatedInput"]["command"].as_str().unwrap_or_default();
        let fits = command.len() < 30_000;
        self.tool_result("t-long", if fits { "ran" } else { "too long" }, !fits, None);
        self.stream_text(&format!("msg-{turn}-end"), 0, &[&format!("ran={command}")]);
        self.result_ok(None);
    }

    /// A quality pass or a fresh review: looks, works, then says how it stands.
    fn quality_turn(&mut self, turn: u32, quality: Quality, text: &str) {
        let same = |t: &str| Quality::read(t) == Some(quality);
        let earlier = self.history.iter().filter(|(_, t)| same(t)).count().saturating_sub(1);
        let id = |what: &str| format!("t-{what}-{turn}");
        self.tool_use(turn, &id("look"), "Read", json!({ "file_path": "README.md" }));
        self.tool_result(&id("look"), "# Readme\nhello", false, None);
        if quality.fails("failpass", text, earlier) {
            self.api_error("invalid_request", Some(400), "API Error: 400 Could not go on");
            return;
        }
        if quality.fails("limitpass", text, earlier) {
            self.plan_limit();
            return;
        }
        if quality == Quality::Review && text.contains("asklook") {
            let input = json!({ "file_path": "README.md", "old_string": "a", "new_string": "b" });
            let request = json!({ "subtype": "can_use_tool", "tool_name": "Edit",
                "input": input, "tool_use_id": id("ask") });
            self.tool_use(turn, &id("ask"), "Edit", input);
            let answer = self.ask(&format!("perm-{turn}"), request);
            let allowed = answer["behavior"] == "allow";
            self.tool_result(
                &id("ask"),
                if allowed { "changed" } else { "denied" },
                !allowed,
                None,
            );
        }
        if quality.is_slow(text) && self.wait_for_interrupt(Duration::from_secs(2)) {
            self.send(&json!({
                "type": "result", "subtype": "error_during_execution", "is_error": true,
                "session_id": self.session, "errors": ["Request was aborted."], "uuid": "res"
            }));
            return;
        }
        if quality != Quality::Review {
            let edit =
                json!({ "file_path": "README.md", "old_string": "hello", "new_string": "hello" });
            self.tool_use(turn, &id("work"), "Edit", edit);
            self.tool_result(&id("work"), "The file README.md has been updated.", false, None);
            self.tool_use(turn, &id("proof"), "Bash", json!({ "command": "echo looks right" }));
            self.tool_result(&id("proof"), "looks right", false, None);
        }
        self.stream_text(&format!("msg-{turn}-end"), 0, &[&quality.reply(text)]);
        self.result_ok(None);
    }

    fn permission_turn(&mut self, turn: u32) {
        let path = format!("{}/README.md", cwd().trim_end_matches(['/', '\\']));
        let input = json!({ "file_path": path, "old_string": "old", "new_string": "new" });
        self.tool_use(turn, "t-perm", "Edit", input.clone());
        if self.flags.mode == "bypassPermissions" {
            self.tool_result("t-perm", "The file has been updated.", false, None);
            self.stream_text(&format!("msg-{turn}-end"), 0, &["Permission granted (mode)."]);
            self.result_ok(None);
            return;
        }
        let request_id = format!("perm-{turn}");
        self.send(&json!({
            "type": "control_request",
            "request_id": request_id,
            "request": {
                "subtype": "can_use_tool",
                "tool_name": "Edit",
                "display_name": "Edit",
                "input": input,
                "tool_use_id": "t-perm",
                "permission_suggestions": [{
                    "type": "addRules", "rules": [{ "toolName": "Edit" }],
                    "behavior": "allow", "destination": "session"
                }]
            }
        }));
        // Wait for the answer; an interrupt is answered and remembered.
        let mut interrupted = false;
        let answer = loop {
            let Ok(message) = self.rx.recv() else { std::process::exit(0) };
            match message["type"].as_str() {
                Some("control_response")
                    if message["response"]["request_id"] == request_id.as_str() =>
                {
                    break message["response"]["response"].clone();
                }
                Some("control_request") if message["request"]["subtype"] == "interrupt" => {
                    interrupted = true;
                    let id = message["request_id"].as_str().unwrap_or_default().to_owned();
                    self.answer_interrupt(&id);
                }
                _ => self.backlog.push_back(message),
            }
        };
        if answer["behavior"] == "allow" {
            let always = answer["updatedPermissions"].as_array().is_some_and(|p| !p.is_empty());
            self.tool_result(
                "t-perm",
                "The file has been updated.",
                false,
                Some(json!({ "filePath": path })),
            );
            let how = if always { "always" } else { "once" };
            self.stream_text(
                &format!("msg-{turn}-end"),
                0,
                &[&format!("Permission granted ({how}).")],
            );
            self.result_ok(None);
        } else {
            let reason = answer["message"].as_str().unwrap_or("denied").to_owned();
            self.tool_result("t-perm", &reason, true, None);
            if interrupted || answer["interrupt"] == true {
                self.send(&json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "session_id": self.session, "errors": ["Request was aborted."], "uuid": "res"
                }));
            } else {
                self.stream_text(&format!("msg-{turn}-end"), 0, &["Permission denied."]);
                self.result_ok(None);
            }
        }
    }

    /// `steer`: as observed from 2.1.332, a Bash step runs (`task_summary`
    /// says what it does) and a user message written to stdin meanwhile is
    /// read in the same turn once the step ends: echoed back (with
    /// `--replay-user-messages`), answered ("I saw your message: …"), and
    /// listed in the one `result`'s `user_message_uuids`. Without a message
    /// within 3 s the turn just ends.
    fn steer_turn(&mut self, turn: u32) {
        let replay = self.args.contains("--replay-user-messages");
        self.tool_use(
            turn,
            "toolu_ping",
            "Bash",
            json!({ "command": "ping -n 8 localhost", "description": "Ping localhost 8 times" }),
        );
        self.send(&json!({ "type": "system", "subtype": "task_summary", "detail": "Pinging localhost 8 times", "session_id": self.session }));
        // Wait for a message sent mid-turn (or an interrupt).
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut steered: Option<Value> = None;
        while steered.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(m) if m["type"] == "user" => steered = Some(m),
                Ok(m)
                    if m["type"] == "control_request" && m["request"]["subtype"] == "interrupt" =>
                {
                    let id = m["request_id"].as_str().unwrap_or_default().to_owned();
                    self.answer_interrupt(&id);
                    self.send(&json!({
                        "type": "result", "subtype": "error_during_execution", "is_error": true,
                        "session_id": self.session, "errors": ["Request was aborted."], "uuid": "res"
                    }));
                    return;
                }
                Ok(m) => self.backlog.push_back(m),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
            }
        }
        self.tool_result(
            "toolu_ping",
            "8 packets transmitted, 8 received, 0% packet loss",
            false,
            None,
        );
        self.send(&json!({ "type": "system", "subtype": "task_summary", "detail": null, "session_id": self.session }));
        let mut uuids = Vec::new();
        match steered {
            Some(message) => {
                let uuid = message["uuid"].as_str().unwrap_or("no-uuid").to_owned();
                if replay {
                    let mut echo = message.clone();
                    echo["isReplay"] = Value::Bool(true);
                    self.send(&echo);
                }
                let said = match &message["message"]["content"] {
                    Value::String(s) => s.clone(),
                    Value::Array(blocks) => blocks
                        .iter()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    _ => String::new(),
                };
                let priority = message["priority"].as_str().unwrap_or("next");
                self.stream_text(
                    &format!("msg-{turn}-steer"),
                    0,
                    &["I saw your message: ", &said, &format!(" (priority {priority})")],
                );
                uuids.push(Value::String(uuid));
            }
            None => self.stream_text(&format!("msg-{turn}"), 0, &["8/8 received."]),
        }
        self.send(&json!({
            "type": "system", "subtype": "post_turn_summary", "status_category": "completed",
            "status_detail": "ping to 127.0.0.1: 8/8 received, 0% loss", "needs_action": "",
            "session_id": self.session
        }));
        self.result_ok(Some(json!({ "num_turns": 2, "user_message_uuids": uuids })));
    }

    /// `exitplan`: Claude leaves plan mode with `ExitPlanMode`. The model's
    /// call has no plan in it; the CLI adds `plan` (the plan file's text)
    /// and `planFilePath` to the input it asks about.
    fn exit_plan_turn(&mut self, turn: u32) {
        self.tool_use(turn, "t-exit", "ExitPlanMode", json!({}));
        let plan = "# Plan\n\n1. Read the parser\n2. Add the date column\n3. Run the tests";
        let input = json!({ "plan": plan, "planFilePath": "C:\\fake\\plans\\plan.md" });
        let request_id = format!("exit-{turn}");
        self.send(&json!({
            "type": "control_request",
            "request_id": request_id,
            "request": {
                "subtype": "can_use_tool", "tool_name": "ExitPlanMode",
                "display_name": "ExitPlanMode", "input": input, "tool_use_id": "t-exit"
            }
        }));
        let answer = loop {
            let Ok(message) = self.rx.recv() else { std::process::exit(0) };
            match message["type"].as_str() {
                Some("control_response")
                    if message["response"]["request_id"] == request_id.as_str() =>
                {
                    break message["response"]["response"].clone();
                }
                Some("control_request") if message["request"]["subtype"] == "interrupt" => {
                    let id = message["request_id"].as_str().unwrap_or_default().to_owned();
                    self.answer_interrupt(&id);
                }
                _ => self.backlog.push_back(message),
            }
        };
        let reply = if answer["behavior"] == "allow" {
            let set_mode = answer["updatedPermissions"]
                .as_array()
                .and_then(|updates| updates.iter().find(|u| u["type"] == "setMode"))
                .and_then(|u| u["mode"].as_str());
            if let Some(mode) = set_mode {
                self.flags.mode = mode.to_owned();
            }
            self.tool_result("t-exit", "User has approved your plan.", false, None);
            format!("approved mode={}", self.flags.mode)
        } else {
            let reason = answer["message"].as_str().unwrap_or("denied").to_owned();
            self.tool_result("t-exit", &reason, true, None);
            format!("keep planning: {reason}")
        };
        self.stream_text(&format!("msg-{turn}-end"), 0, &[&reply]);
        self.result_ok(None);
    }

    /// Answers `interrupt` like the real CLI: user messages that came in
    /// meanwhile and were not taken in yet survive (`still_queued`) and run
    /// after the stopped turn.
    fn answer_interrupt(&mut self, id: &str) {
        let still_queued: Vec<Value> = self
            .backlog
            .iter()
            .filter(|m| m["type"] == "user")
            .filter_map(|m| m["uuid"].as_str().map(|u| Value::String(u.to_owned())))
            .collect();
        self.success(id, json!({ "still_queued": still_queued }));
    }

    /// True when an `interrupt` control request arrives within `wait`.
    fn wait_for_interrupt(&mut self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(m)
                    if m["type"] == "control_request" && m["request"]["subtype"] == "interrupt" =>
                {
                    let id = m["request_id"].as_str().unwrap_or_default().to_owned();
                    self.answer_interrupt(&id);
                    return true;
                }
                Ok(m) => self.backlog.push_back(m),
                Err(RecvTimeoutError::Timeout) => return false,
                Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
            }
        }
    }

    // -- output helpers -----------------------------------------------------

    fn message_start(&mut self, id: &str) {
        self.stream(json!({
            "type": "message_start",
            "message": { "id": id, "type": "message", "role": "assistant", "model": self.flags.model, "content": [],
                         "usage": { "input_tokens": 1000, "cache_read_input_tokens": 200, "output_tokens": 1 } }
        }));
    }

    fn delta(&mut self, index: u64, kind: &str, field: &str, text: &str) {
        let mut delta = json!({ "type": kind });
        delta[field] = Value::String(text.to_owned());
        self.stream(json!({ "type": "content_block_delta", "index": index, "delta": delta }));
    }

    fn stream(&mut self, event: Value) {
        self.send(&json!({
            "type": "stream_event", "event": event, "parent_tool_use_id": null,
            "session_id": self.session, "uuid": "se"
        }));
    }

    fn stream_text(&mut self, id: &str, index: u64, parts: &[&str]) {
        self.message_start(id);
        self.stream(json!({ "type": "content_block_start", "index": index, "content_block": { "type": "text", "text": "" } }));
        for part in parts {
            self.delta(index, "text_delta", "text", part);
        }
        self.stream(json!({ "type": "content_block_stop", "index": index }));
        self.assistant(id, json!([{ "type": "text", "text": parts.concat() }]));
    }

    fn assistant(&mut self, id: &str, content: Value) {
        self.send(&json!({
            "type": "assistant",
            "message": { "id": id, "type": "message", "role": "assistant", "model": self.flags.model, "content": content },
            "parent_tool_use_id": null, "session_id": self.session, "uuid": "as"
        }));
    }

    fn tool_use(&mut self, turn: u32, id: &str, name: &str, input: Value) {
        self.assistant(
            &format!("msg-{turn}-{id}"),
            json!([{ "type": "tool_use", "id": id, "name": name, "input": input }]),
        );
    }

    fn tool_result(&mut self, id: &str, content: &str, is_error: bool, structured: Option<Value>) {
        let mut message = json!({
            "type": "user",
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error }] },
            "parent_tool_use_id": null, "session_id": self.session, "uuid": "us"
        });
        if let Some(structured) = structured {
            message["tool_use_result"] = structured;
        }
        self.send(&message);
    }

    /// The synthetic assistant message and error result the real CLI sends on
    /// an API failure (shape captured from 2.1.331 for the auth case).
    /// The plan's 5-hour limit is reached.
    fn plan_limit(&mut self) {
        self.send(&json!({
            "type": "rate_limit_event",
            "rate_limit_info": { "status": "rejected", "resetsAt": 1_767_225_600, "rateLimitType": "five_hour", "utilization": 1.0 },
            "uuid": "rl-1", "session_id": self.session
        }));
        self.api_error("rate_limit", Some(429), "You've hit your limit · resets 5am");
    }

    fn api_error(&mut self, error: &str, status: Option<u16>, text: &str) {
        self.send(&json!({
            "type": "assistant",
            "message": { "id": "synthetic", "model": "<synthetic>", "role": "assistant", "type": "message",
                         "content": [{ "type": "text", "text": text }] },
            "parent_tool_use_id": null, "session_id": self.session, "uuid": "as",
            "error": error, "is_api_error_message": true, "api_error_status": status
        }));
        self.send(&json!({
            "type": "result", "subtype": "success", "is_error": true, "api_error_status": status,
            "result": text, "session_id": self.session, "terminal_reason": "api_error", "uuid": "res"
        }));
    }

    fn result_ok(&mut self, extra: Option<Value>) {
        let mut result = json!({
            "type": "result", "subtype": "success", "is_error": false, "num_turns": 1,
            "result": "", "session_id": self.session, "terminal_reason": "completed", "uuid": "res"
        });
        if let Some(Value::Object(extra)) = extra {
            for (k, v) in extra {
                result[k] = v;
            }
        }
        self.send(&result);
    }

    fn success(&mut self, id: &str, response: Value) {
        self.send(&json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": id, "response": response }
        }));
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

/// The slash commands and skills `initialize` lists (a trimmed copy of
/// 2.1.332's: built-ins carry `builtin: true`, skills do not).
fn commands() -> Value {
    json!([
        { "name": "compact", "description": "Free up context by summarizing the conversation so far",
          "argumentHint": "<optional custom summarization instructions>", "builtin": true },
        { "name": "context", "description": "Show current context usage", "argumentHint": "", "builtin": true },
        { "name": "clear", "description": "Start a new session with empty context", "argumentHint": "[name]",
          "aliases": ["reset", "new"], "builtin": true },
        { "name": "init", "description": "Initialize a new CLAUDE.md file with codebase documentation",
          "argumentHint": "", "builtin": true },
        { "name": "code-review", "description": "Review the current diff, or a PR number/branch/path target, for correctness bugs",
          "argumentHint": "[low|medium|high] [--fix] [<pr#>|<branch>|<path>]", "aliases": ["review"], "builtin": true },
        { "name": "security-review", "description": "Complete a security review of the pending changes on the current branch",
          "argumentHint": "", "builtin": true },
        { "name": "usage", "description": "Show session cost, plan usage, and what's contributing to your limits",
          "argumentHint": "", "aliases": ["cost", "stats"], "builtin": true },
        { "name": "__remote-workflow", "description": "internal", "argumentHint": "", "builtin": true },
        { "name": "fake-skill", "description": "A skill the fake agent offers", "argumentHint": "[topic]" }
    ])
}

/// The names `system/init` lists: every command, or (`skills`) the skills.
fn command_names(skills: bool) -> Value {
    let all = commands();
    let names: Vec<Value> = all
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| !skills || c.get("builtin").is_none())
        .filter_map(|c| c.get("name").cloned())
        .collect();
    Value::Array(names)
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()
}

/// The `models` of `initialize`, shaped like 2.1.331's: signed in, a longer
/// list with effort levels; signed out, the CLI's generic aliases.
fn models(logged_out: bool) -> Value {
    let efforts = json!(["low", "medium", "high", "xhigh", "max"]);
    if logged_out {
        return json!([
            { "value": "default", "displayName": "Default (recommended)", "description": "Fake default" },
            { "value": "sonnet", "displayName": "Sonnet", "description": "Fake sonnet" }
        ]);
    }
    json!([
        { "value": "default", "resolvedModel": "fake-opus-9", "displayName": "Default (recommended)",
          "description": "Fake Opus 9 · Best for everyday tasks", "supportsEffort": true,
          "supportedEffortLevels": efforts, "supportsAdaptiveThinking": true },
        { "value": "opus", "resolvedModel": "fake-opus-9", "displayName": "Opus 9",
          "description": "Best for everyday tasks", "supportsEffort": true,
          "supportedEffortLevels": efforts },
        { "value": "fake-haiku-1", "resolvedModel": "fake-haiku-1", "displayName": "Haiku 1",
          "description": "Fastest for quick answers", "supportsThinkingOff": true }
    ])
}
