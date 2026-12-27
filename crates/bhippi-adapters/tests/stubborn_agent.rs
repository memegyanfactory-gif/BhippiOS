//! The adapters against agents that misbehave around Stop. This executable is
//! both sides: run with a first argument of `claude`, `codex` or `acp` it is
//! the agent, one that never confirms an interrupt; otherwise it runs the
//! checks (so the target has no test harness of its own).
//!
//! The agent writes to the folder in `STUB_DIR`: `alive` grows while it runs,
//! `answers` holds what the client answered to its permission requests.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_adapters::{AcpAdapter, AcpAgentConfig, ClaudeAdapter, CodexAdapter};
use bhippi_protocol::{
    AgentAdapter, AgentEvent, ChatStatus, PermissionMode, SessionCommand, SessionHandle,
    StartOptions, ToolKind, UserInput,
};
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(60);
const JOINED: &str = "cargo test\nRemove-Item -Recurse src";

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(kind @ ("claude" | "codex" | "acp")) => {
            if args.any(|a| a == "--version") {
                println!("0.0.1");
            } else {
                agent(kind);
            }
        }
        Some("--list") => {}
        _ => tokio::runtime::Runtime::new().unwrap().block_on(checks()),
    }
}

fn say(message: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

fn note(file: &str, text: &str) {
    let Some(dir) = std::env::var_os("STUB_DIR") else { return };
    let path = Path::new(&dir).join(file);
    let file = std::fs::OpenOptions::new().create(true).append(true).open(path);
    let _ = file.and_then(|mut f| f.write_all(text.as_bytes()));
}

fn agent(kind: &str) {
    // Not even a closed stdin ends it.
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            match std::env::args().nth(1).as_deref() {
                Some("claude") => claude(&message),
                Some("codex") => codex(&message),
                _ => acp(&message),
            }
        }
    });
    let _ = kind;
    for _ in 0..1200 {
        note("alive", ".");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn claude(message: &Value) {
    match message["type"].as_str() {
        Some("control_request") if message["request"]["subtype"] == "initialize" => {
            say(json!({ "type": "control_response", "response": {
                "subtype": "success", "request_id": message["request_id"],
                "response": { "commands": [], "models": [], "account": {
                    "tokenSource": "claude.ai", "apiProvider": "firstParty" } }
            }}));
        }
        // The turn ends, then its background work asks for a command.
        Some("user") if message.to_string().contains("background") => {
            say(json!({ "type": "result", "subtype": "success", "is_error": false,
                "result": "done", "session_id": "s" }));
            say(json!({ "type": "control_request", "request_id": "ask-1", "request": {
                "subtype": "can_use_tool", "tool_name": "Bash", "title": "Run the tests",
                "input": { "command": JOINED, "description": "Run the tests" },
                "tool_use_id": "t-1"
            }}));
        }
        Some("user") if message.to_string().contains("watch") => {
            say(json!({ "type": "control_request", "request_id": "ask-2", "request": {
                "subtype": "can_use_tool", "tool_name": "Monitor", "title": "Monitor",
                "description": "errors in the log",
                "input": { "command": JOINED, "description": "errors in the log" },
                "tool_use_id": "t-2"
            }}));
        }
        Some("control_response") => note("answers", &message.to_string()),
        _ => {}
    }
}

/// Never says which turn it started, so there is nothing to interrupt.
fn codex(message: &Value) {
    let result = match message["method"].as_str() {
        Some("initialize") => json!({ "userAgent": "stub/0.0.1" }),
        Some("account/read") => {
            json!({ "account": { "type": "chatgpt", "planType": "plus" }, "requiresOpenaiAuth": true })
        }
        Some("thread/start") => json!({ "thread": { "id": "t-1" } }),
        _ => return,
    };
    say(json!({ "id": message["id"], "result": result }));
}

fn acp(message: &Value) {
    let ask = |id: &str, input: Value| {
        say(
            json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
                "sessionId": "s-1",
                "toolCall": { "toolCallId": id, "title": "cargo test", "kind": "execute", "rawInput": input },
                "options": [
                    { "optionId": "allow", "name": "Allow", "kind": "allow_once" },
                    { "optionId": "reject", "name": "Reject", "kind": "reject_once" }
                ]
            }}),
        );
    };
    let answer = |body: Value| {
        let mut reply = json!({ "jsonrpc": "2.0", "id": message["id"] });
        reply.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        say(reply);
    };
    match message["method"].as_str() {
        Some("initialize") => answer(json!({ "result": {
            "protocolVersion": 1, "agentCapabilities": { "loadSession": true }
        }})),
        Some("session/new") => answer(json!({ "result": { "sessionId": "s-1" } })),
        Some("session/load") => {
            answer(json!({ "error": { "code": -32602, "message": "Unknown session" } }));
        }
        Some("session/prompt") if message.to_string().contains("ask") => {
            ask("ask-1", json!({ "command": JOINED }));
            ask("ask-2", Value::Null);
        }
        Some("session/cancel") => ask("late", json!({ "command": "echo late" })),
        None => note("answers", &message.to_string()),
        _ => {}
    }
}

struct Stub {
    dir: PathBuf,
}

impl Stub {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("bhippi-stubborn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn options(&self) -> StartOptions {
        StartOptions {
            env: vec![("STUB_DIR".into(), self.dir.to_string_lossy().into_owned())],
            mode: PermissionMode::FullAuto,
            ..StartOptions::new(self.dir.clone())
        }
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.dir.join(file)).unwrap_or_default()
    }

    async fn answered(&self, what: &str) -> String {
        for _ in 0..400 {
            let answers = self.read("answers");
            if answers.contains(what) {
                return answers;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("no answer with {what}: {}", self.read("answers"));
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn this_as(kind: &str) -> (String, [String; 1]) {
    (std::env::current_exe().unwrap().to_string_lossy().into_owned(), [kind.to_owned()])
}

fn claude_adapter() -> ClaudeAdapter {
    let (exe, args) = this_as("claude");
    ClaudeAdapter::with_command(exe, args)
}

fn acp_adapter() -> AcpAdapter {
    let (exe, args) = this_as("acp");
    AcpAdapter::new(AcpAgentConfig::new("stub", "Stub", exe, args))
}

async fn send(handle: &SessionHandle, text: &str) {
    handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.unwrap();
}

async fn until(handle: &SessionHandle, stop: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
    loop {
        let event = handle.events.recv().await.expect("the session ended early");
        if stop(&event) {
            return event;
        }
    }
}

fn is(status: ChatStatus) -> impl Fn(&AgentEvent) -> bool {
    move |event| matches!(event, AgentEvent::Status { status: s } if *s == status)
}

async fn approval_title(handle: &SessionHandle) -> String {
    match until(handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await {
        AgentEvent::ApprovalRequest { title, .. } => title,
        _ => unreachable!(),
    }
}

/// Stop, never confirmed: the chat is only idle once the agent is gone, and
/// its session is over.
async fn an_unconfirmed_stop_ends_the_agent(adapter: &dyn AgentAdapter, name: &str) {
    let stub = Stub::new(name);
    let handle = adapter.start(stub.options()).await.unwrap();
    send(&handle, "work").await;
    until(&handle, is(ChatStatus::Running)).await;
    handle.commands.send(SessionCommand::Interrupt).await.unwrap();
    until(&handle, is(ChatStatus::Idle)).await;
    let alive = stub.read("alive").len();
    assert!(alive > 0, "{name}: the agent never ran");
    while let Ok(event) = handle.events.recv().await {
        assert!(!matches!(event, AgentEvent::Status { .. }), "{name}: {event:?} after idle");
    }
    assert!(handle.commands.is_closed(), "{name}");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(stub.read("alive").len(), alive, "{name}: it works on after the chat was idle");
    if name == "acp" {
        // Asked after Stop, with everything allowed: still a no.
        let answers = stub.read("answers");
        assert!(answers.contains("cancelled") && !answers.contains("selected"), "{answers}");
    }
}

/// Work left running after the turn asks for the whole command, and Stop
/// answers it with a no and leaves the chat idle.
async fn stop_answers_background_work() {
    let stub = Stub::new("background");
    let options = StartOptions { mode: PermissionMode::Ask, ..stub.options() };
    let handle = claude_adapter().start(options).await.unwrap();
    send(&handle, "background").await;
    assert_eq!(approval_title(&handle).await, JOINED);
    handle.commands.send(SessionCommand::Interrupt).await.unwrap();
    until(&handle, is(ChatStatus::Idle)).await;
    let answers = stub.answered("ask-1").await;
    assert!(answers.contains("deny") && !answers.contains("\"allow\""), "{answers}");
    let _ = handle.commands.send(SessionCommand::Dispose).await;
    while handle.events.recv().await.is_ok() {}
}

/// A monitor runs a command: its card shows it like any other's, and the
/// allow rules for commands count.
async fn a_monitors_card_shows_its_command() {
    let stub = Stub::new("monitor");
    let options = StartOptions { mode: PermissionMode::Ask, ..stub.options() };
    let handle = claude_adapter().start(options).await.unwrap();
    send(&handle, "watch").await;
    let ask = until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await;
    let AgentEvent::ApprovalRequest { kind, title, detail, .. } = ask else { unreachable!() };
    assert_eq!((kind, title.as_str()), (ToolKind::Bash, JOINED));
    assert_eq!(detail.as_deref(), Some("errors in the log"));
    let _ = handle.commands.send(SessionCommand::Dispose).await;
    while handle.events.recv().await.is_ok() {}
}

/// An ACP command's card shows what will run, or that it is not all known.
async fn acp_cards_show_the_whole_command() {
    let stub = Stub::new("ask");
    let options = StartOptions { mode: PermissionMode::Ask, ..stub.options() };
    let handle = acp_adapter().start(options).await.unwrap();
    send(&handle, "ask").await;
    assert_eq!(approval_title(&handle).await, JOINED);
    assert_eq!(approval_title(&handle).await, "cargo test…");
    let _ = handle.commands.send(SessionCommand::Dispose).await;
    while handle.events.recv().await.is_ok() {}
}

/// Never an empty session in place of the old one: the core must know, to
/// tell a new one the conversation.
async fn a_refused_acp_resume_is_an_error() {
    let stub = Stub::new("resume");
    let options = StartOptions { resume_id: Some("gone".into()), ..stub.options() };
    let Err(error) = acp_adapter().start(options).await else {
        panic!("it started another session without a word");
    };
    let error = error.to_string();
    assert!(error.to_lowercase().contains("no conversation found"), "{error}");
}

async fn checks() {
    let (exe, args) = this_as("codex");
    let codex = CodexAdapter::with_command(exe, args);
    let (claude, acp) = (claude_adapter(), acp_adapter());
    tokio::time::timeout(TIMEOUT, async {
        tokio::join!(
            an_unconfirmed_stop_ends_the_agent(&claude, "claude"),
            an_unconfirmed_stop_ends_the_agent(&codex, "codex"),
            an_unconfirmed_stop_ends_the_agent(&acp, "acp"),
            stop_answers_background_work(),
            a_monitors_card_shows_its_command(),
            acp_cards_show_the_whole_command(),
            a_refused_acp_resume_is_an_error(),
        );
    })
    .await
    .expect("timed out");
    println!("stubborn_agent: 7 checks passed");
}
