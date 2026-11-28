//! The phone app against made-up projects, for looking at it in a browser:
//! `cargo run -p bhippi-phone --example demo`. Serves on 127.0.0.1 only,
//! allows every pairing request by itself, and prints the pairing link.
//! Nothing runs: the agents here never start.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use bhippi_core::{Core, SharedStore};
use bhippi_phone::{Bind, CoreHost, Devices, PhoneOptions, PhoneServer};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, ChatStatus, Install, PlanItem,
    PlanItemStatus, SessionHandle, StartOptions, ToolKind,
};
use bhippi_store::Store;

struct Named(&'static str, &'static str);

#[async_trait]
impl AgentAdapter for Named {
    fn id(&self) -> &str {
        self.0
    }
    fn display_name(&self) -> &str {
        self.1
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn detect(&self) -> Option<Install> {
        None
    }
    async fn start(&self, _: StartOptions) -> Result<SessionHandle, AdapterError> {
        Err(AdapterError::NotInstalled(self.1.into()))
    }
}

struct NoVoice;

impl bhippi_phone::VoiceBackend for NoVoice {
    fn engine(&self) -> Result<Box<dyn bhippi_voice::SpeechToText>, String> {
        Err("No speech engine in the demo.".into())
    }
    fn phrases(&self) -> (String, String, f32) {
        ("Chamunda".into(), "Chamunda stop".into(), 0.5)
    }
    fn synthesize(&self, _: &str) -> Result<Vec<u8>, String> {
        Err("No voice in the demo.".into())
    }
}

struct NoInput;

impl bhippi_phone::InputSink for NoInput {
    fn desktop_ready(&self) -> bool {
        true
    }
    fn run(&self, action: &bhippi_phone::input::Action) -> Result<(), String> {
        println!("input: {action:?}");
        Ok(())
    }
}

fn tool(id: &str, kind: ToolKind, title: &str, input: Option<&str>) -> AgentEvent {
    AgentEvent::ToolStart {
        tool_call_id: id.into(),
        kind,
        title: title.into(),
        input: input.map(str::to_string),
    }
}

fn end(id: &str) -> AgentEvent {
    AgentEvent::ToolEnd { tool_call_id: id.into(), ok: true, output: None }
}

fn user(id: &str, text: &str) -> AgentEvent {
    AgentEvent::UserMessage { message_id: id.into(), text: text.into(), files: vec![] }
}

fn reply(id: &str, text: &str) -> AgentEvent {
    AgentEvent::MessageDone { message_id: id.into(), text: text.into() }
}

fn fill(store: &SharedStore, root: &std::path::Path) -> std::io::Result<()> {
    let mut s = store.lock().unwrap();
    let err = |e: bhippi_store::StoreError| std::io::Error::other(e.to_string());
    let atlas = s.add_project(&root.join("Atlas").to_string_lossy()).map_err(err)?;
    let shop = s.add_project(&root.join("Shop").to_string_lossy()).map_err(err)?;
    let notes = s.add_project(&root.join("Field Notes").to_string_lossy()).map_err(err)?;
    s.set_project_avatar(&shop.id, Some("builtin:12")).map_err(err)?;

    let mercury = s.create_chat(&atlas.id, "claude").map_err(err)?;
    s.rename_chat(&mercury.id, "Fix the login redirect").map_err(err)?;
    s.append_events(
        &mercury.id,
        &[
            user("u1", "The login page sends people back to /home instead of where they came from. Fix it and add a test."),
            tool("t1", ToolKind::Search, "redirect", Some(r#"{"pattern":"redirect_to","path":"src"}"#)),
            end("t1"),
            tool("t2", ToolKind::Read, "src/auth/login.rs", None),
            end("t2"),
            AgentEvent::MessageDone {
                message_id: "a1".into(),
                text: "Found it: `login.rs` drops the `next` parameter before redirecting. I'll keep it and check it is a local path.".into(),
            },
            tool("t3", ToolKind::Edit, "src/auth/login.rs", Some("@@\n-    redirect(\"/home\")\n+    redirect(safe_next(&next))\n+    // only local paths\n")),
            end("t3"),
            tool("t4", ToolKind::Bash, "cargo test auth", Some(r#"{"command":"cargo test auth","description":"Running the auth tests"}"#)),
            AgentEvent::Status { status: ChatStatus::Running },
        ],
    )
    .map_err(err)?;
    s.set_chat_status(&mercury.id, ChatStatus::Running).map_err(err)?;

    let venus = s.create_chat(&atlas.id, "codex").map_err(err)?;
    s.rename_chat(&venus.id, "Upgrade the HTTP client").map_err(err)?;
    s.append_events(
        &venus.id,
        &[
            user("u1", "Move us to the new HTTP client version."),
            tool("t1", ToolKind::Bash, "cargo update -p reqwest", None),
            end("t1"),
            AgentEvent::ApprovalRequest {
                approval_id: "ap1".into(),
                tool_call_id: None,
                kind: ToolKind::Bash,
                title: "Run cargo build --release".into(),
                detail: Some("cargo build --release".into()),
            },
            AgentEvent::Status { status: ChatStatus::Waiting },
        ],
    )
    .map_err(err)?;
    s.set_chat_status(&venus.id, ChatStatus::Waiting).map_err(err)?;

    let earth = s.create_chat(&atlas.id, "claude").map_err(err)?;
    s.rename_chat(&earth.id, "Write the release notes").map_err(err)?;
    s.append_events(
        &earth.id,
        &[
            user("u1", "Draft release notes for 2.4."),
            AgentEvent::PlanUpdate {
                items: vec![
                    PlanItem { content: "Read the merged PRs".into(), status: PlanItemStatus::Completed, active_form: None },
                    PlanItem { content: "Group them by area".into(), status: PlanItemStatus::Completed, active_form: None },
                    PlanItem { content: "Write the notes".into(), status: PlanItemStatus::Completed, active_form: None },
                ],
            },
            reply("a1", "Release notes are in `CHANGELOG.md`:\n\n- **Login** keeps you on the page you came from\n- **Search** is 3× faster on big projects\n- Fixed a crash when a project folder is renamed"),
            AgentEvent::Status { status: ChatStatus::Done },
        ],
    )
    .map_err(err)?;
    s.set_chat_status(&earth.id, ChatStatus::Done).map_err(err)?;

    let mars = s.create_chat(&shop.id, "claude").map_err(err)?;
    s.rename_chat(&mars.id, "Checkout page layout").map_err(err)?;
    s.append_events(
        &mars.id,
        &[
            user("u1", "Tidy the checkout page on phones."),
            reply("a1", "Done — the summary card now stacks under the form below 600 px."),
        ],
    )
    .map_err(err)?;
    let jupiter = s.create_chat(&notes.id, "claude").map_err(err)?;
    s.append_events(
        &jupiter.id,
        &[
            user("u1", "Summarise this week's notes."),
            reply("a1", "Three themes this week: onboarding, pricing, and the iOS beta."),
        ],
    )
    .map_err(err)?;
    Ok(())
}

fn main() -> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("bhippi-phone-demo-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let store: SharedStore = Arc::new(Mutex::new(
        Store::open_in_memory().map_err(|e| std::io::Error::other(e.to_string()))?,
    ));
    let adapters: Vec<Arc<dyn AgentAdapter>> =
        vec![Arc::new(Named("claude", "Claude Code")), Arc::new(Named("codex", "Codex"))];
    let (core, _updates) = Core::new(store.clone(), adapters)?;
    let hub = core.hub();
    // After the core starts: it marks chats from a previous run idle.
    fill(&store, &root)?;
    // An Orchestrator run with one exchange.
    let host =
        Arc::new(CoreHost::new(hub.clone(), root.join("orchestrator"), "DESKTOP-BHIPPI".into()));
    let orch =
        bhippi_phone::PhoneHost::orchestrator(host.as_ref()).map_err(std::io::Error::other)?;
    store.lock().unwrap().append_events(
        &orch,
        &[
            user("u1", "What's running right now?"),
            reply("a1", "<say>Two chats are busy in Atlas and one needs you.</say>**Atlas**: *Fix the login redirect* is running the auth tests; *Upgrade the HTTP client* is waiting for you to allow a release build. Everything else is idle."),
        ],
    ).map_err(|e| std::io::Error::other(e.to_string()))?;

    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
    let (server, _events, _tap) = PhoneServer::start(
        PhoneOptions {
            dir: root.join("phone"),
            pc_name: "DESKTOP-BHIPPI".into(),
            port,
            bind: Bind::Loopback,
            input_enabled: true,
        },
        host,
        Arc::new(NoVoice),
        Arc::new(NoInput),
        Devices::new(store.clone()),
    )?;
    println!("PAIR {}", server.pairing_url().unwrap_or_default());
    loop {
        for request in server.pending() {
            server.answer(&request.id, true);
            println!("allowed {}", request.name);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
