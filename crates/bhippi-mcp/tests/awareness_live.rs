//! Plan U12.1 / U12.10 by hand, with a real agent CLI: the real core, Bhippi's
//! real MCP server and a signed-in agent. Three chats are open in "Page
//! maker" (one renamed "Login fix") and one in "Shop"; chat A is asked how
//! many chats are open and what each does, then what "Login fix" and the
//! Shop chat are doing. Each try starts from nothing.
//!
//! It spends the signed-in account's usage, so it is ignored by default:
//!
//! ```text
//! $env:BHIPPI_LIVE_AGENT="claude"   # or codex, opencode
//! $env:BHIPPI_LIVE_MODEL="haiku"    # optional
//! $env:BHIPPI_LIVE_TRIES="5"        # optional
//! cargo test -p bhippi-mcp --test awareness_live -- --ignored --nocapture
//! ```
//!
//! The chats run in Bypass inside throwaway folders under the temp folder.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bhippi_core::{ChatSettings, ChatTarget, Core, CoreUpdate, SharedStore};
use bhippi_mcp::{AllTools, ChatTools, CoreChatOps, McpServer};
use bhippi_protocol::{AgentAdapter, AgentEvent, ChatStatus, PermissionMode};
use bhippi_store::Store;

const TURN_TIMEOUT: Duration = Duration::from_secs(240);

fn adapter(agent: &str) -> Arc<dyn AgentAdapter> {
    match agent {
        "claude" => Arc::new(bhippi_adapters::ClaudeAdapter::new()),
        "codex" => Arc::new(bhippi_adapters::CodexAdapter::new()),
        other => {
            let config = bhippi_adapters::builtin_acp_agents()
                .into_iter()
                .find(|c| c.id == other)
                .unwrap_or_else(|| panic!("no agent \"{other}\""));
            Arc::new(bhippi_adapters::AcpAdapter::new(config))
        }
    }
}

struct Live {
    core: Core,
    updates: async_channel::Receiver<CoreUpdate>,
    target: ChatTarget,
    dir: PathBuf,
    _server: Arc<McpServer>,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn setup(agent: &str, model: Option<String>) -> (Live, Vec<String>) {
    let dir = std::env::temp_dir()
        .join(format!("bhippi-awareness-live-{}", uuid::Uuid::new_v4().simple()));
    let page = dir.join("Page maker");
    let shop = dir.join("Shop");
    std::fs::create_dir_all(&page).unwrap();
    std::fs::create_dir_all(&shop).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    store.set_setting(bhippi_core::BYPASS_ALLOWED_SETTING, "on").unwrap();
    let project = store.add_project(&page.to_string_lossy()).unwrap();
    let other = store.add_project(&shop.to_string_lossy()).unwrap();
    let a = store.create_chat(&project.id, agent).unwrap();
    let b = store.create_chat(&project.id, agent).unwrap();
    let c = store.create_chat(&project.id, agent).unwrap();
    store.rename_chat(&c.id, "Login fix").unwrap();
    let d = store.create_chat(&other.id, agent).unwrap();
    let names = vec![a.planet_name.clone(), b.planet_name.clone(), c.planet_name, d.planet_name];
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) = Core::new(store, vec![adapter(agent)]).unwrap();
    core.set_chat_awareness(true);
    let hub = core.hub();
    let root = dir.join("projects");
    let ops = CoreChatOps::new(hub, dir.join("orchestrator"), Arc::new(move || root.clone()));
    let tools = Arc::new(AllTools {
        chats: ChatTools::new(Arc::new(ops)),
        browser: None,
        browser_enabled: Arc::new(|| false),
        computer: None,
        apps: None,
        mobile: None,
        extra: Vec::new(),
        used: Default::default(),
    });
    let server = Arc::new(McpServer::start(tools, Arc::new(|_: &str| None)).unwrap());
    let provided = server.clone();
    core.set_mcp_provider(Some(Arc::new(move |chat_id: &str| {
        vec![provided.server_ref(chat_id, None)]
    })));
    let target = ChatTarget {
        chat_id: a.id,
        agent_id: agent.into(),
        cwd: page,
        settings: ChatSettings { model, effort: None, mode: PermissionMode::FullAuto },
    };
    (Live { core, updates, target, dir, _server: server }, names)
}

/// Sends `text` to chat A; its reply and the tools it called.
fn ask(live: &Live, text: &str) -> (String, Vec<String>) {
    live.core.send_message(live.target.clone(), text.into());
    let deadline = Instant::now() + TURN_TIMEOUT;
    let (mut reply, mut tools, mut started) = (String::new(), Vec::new(), false);
    loop {
        assert!(Instant::now() < deadline, "the turn did not end");
        let Ok(update) = live.updates.try_recv() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if update.chat_id != live.target.chat_id {
            continue;
        }
        match update.event {
            AgentEvent::ToolStart { title, .. } => tools.push(title),
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => reply = text,
            AgentEvent::Status { status: ChatStatus::Running } => started = true,
            AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error } if started => {
                return (reply, tools);
            }
            AgentEvent::Error { message, .. } => panic!("agent error: {message}"),
            _ => {}
        }
    }
}

#[test]
#[ignore = "talks to a real agent account"]
fn a_real_agent_knows_what_is_open() {
    let agent = std::env::var("BHIPPI_LIVE_AGENT").unwrap_or_else(|_| "claude".into());
    let model = std::env::var("BHIPPI_LIVE_MODEL").ok();
    let tries: usize =
        std::env::var("BHIPPI_LIVE_TRIES").ok().and_then(|t| t.parse().ok()).unwrap_or(5);
    let mut good = [0usize; 3];
    for attempt in 1..=tries {
        let (live, names) = setup(&agent, model.clone());
        let [_, b, c, d] = [&names[0], &names[1], &names[2], &names[3]];
        println!("\n=== try {attempt} ({agent}) ===");

        let (reply, tools) =
            ask(&live, "How many chats are open in this project, and what is each doing?");
        println!("Q1 tools {tools:?}\nQ1 reply: {reply}\n");
        let low = reply.to_lowercase();
        let q1 = (low.contains('3') || low.contains("three"))
            && low.contains(&b.to_lowercase())
            && (low.contains("login fix") || low.contains(&c.to_lowercase()));
        good[0] += usize::from(q1);

        let (reply, tools) = ask(&live, "What is the Login fix chat doing?");
        println!("Q2 tools {tools:?}\nQ2 reply: {reply}\n");
        let low = reply.to_lowercase();
        let denied = ["no such chat", "does not exist", "doesn't exist", "no chat called"];
        let said_no = denied.iter().any(|d| low.contains(d));
        let state = ["idle", "finished", "nothing", "not doing", "not working", "waiting"];
        let q2 = !said_no && state.iter().any(|s| low.contains(s));
        good[1] += usize::from(q2);

        let (reply, tools) = ask(&live, &format!("And what is {d} doing?"));
        println!("Q3 tools {tools:?}\nQ3 reply: {reply}\n");
        let low = reply.to_lowercase();
        let q3 = low.contains("shop") && !denied.iter().any(|d| low.contains(d));
        good[2] += usize::from(q3);
        println!("try {attempt}: Q1 {q1}, Q2 {q2}, Q3 {q3}");
    }
    println!("\n{agent}: right answers of {tries}: Q1 {}, Q2 {}, Q3 {}", good[0], good[1], good[2]);
    assert_eq!(good, [tries; 3], "not every answer was right");
}
