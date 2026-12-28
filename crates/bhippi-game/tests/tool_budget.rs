//! Harness plan H4.2: every tool a chat gets from Bhippi's MCP server, per
//! chat kind, with every tool set on (browser, computer use for chats, app
//! tools, the phone, the game engine), as the app assembles them
//! (`app/src/browser.rs`). Lives here because only this crate sees both
//! the server and the game tools.
//!
//! `cargo test -p bhippi-game --test tool_budget -- --nocapture` prints the
//! numbers for `docs/token-audit.md`; `BHIPPI_DUMP_TOOLS=<dir>` writes each
//! kind's list and instructions as JSON (the stub server of H4.8 serves it).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bhippi_core::{Core, NewChat, Placement, SharedStore};
use bhippi_mcp::budget::{estimate_tokens, tool_tokens};
use bhippi_mcp::computer::Shot;
use bhippi_mcp::mobile::{MobileShot, Target};
use bhippi_mcp::rpc::server_instructions;
use bhippi_mcp::{AllTools, Caller, ChatTools, CoreChatOps, ToolSet};
use bhippi_protocol::{ChatOrigin, PermissionMode};
use bhippi_store::Store;
use serde_json::{Value, json};

/// The most Bhippi tools a plain coding chat may list (H4.1 target: under 25).
const CODING_CHAT_TOOLS: usize = 24;
/// The most estimated tokens (schemas + server instructions) a plain coding
/// chat may take with every tool set on. Every request pays it on agents
/// without tool search (Codex, ACP agents). Lower it as texts get shorter;
/// raise it only on purpose.
const CODING_CHAT_BUDGET: usize = 2_300;
/// The most tools a chat in a game's folder may list: a coding chat's and
/// the game tools most turns need. The rest stay behind `more_tools`.
const GAME_CHAT_TOOLS: usize = CODING_CHAT_TOOLS + 11;

struct IdleBrowser;

impl bhippi_mcp::BrowserOps for IdleBrowser {
    fn tabs(&self) -> Vec<bhippi_browser::TabInfo> {
        Vec::new()
    }
    fn active(&self) -> Option<bhippi_browser::TabId> {
        None
    }
    fn activate(&self, _: bhippi_browser::TabId) {}
    fn open_tab(&self, _: &str, _: bhippi_browser::TabOwner) -> Result<u64, String> {
        Err("idle".into())
    }
    fn navigate(&self, _: u64, _: &str) -> Result<String, String> {
        Err("idle".into())
    }
    fn wait_loaded(&self, _: u64, _: u64, _: Duration) -> bool {
        false
    }
    fn eval(&self, _: u64, _: &str) -> Result<String, String> {
        Err("idle".into())
    }
    fn cdp(&self, _: u64, _: &str, _: &Value) -> Result<Value, String> {
        Err("idle".into())
    }
    fn console(&self, _: u64) -> Vec<bhippi_browser::ConsoleEntry> {
        Vec::new()
    }
    fn capture(&self, _: u64) -> Result<Value, String> {
        Err("idle".into())
    }
    fn request_site(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn network(&self, _: u64) -> Vec<bhippi_browser::NetRequest> {
        Vec::new()
    }
}

type Refused = bhippi_computer::guard::ActionError;

/// Computer use on and allowed for chats, never driven.
struct IdleComputer;

impl bhippi_mcp::ComputerOps for IdleComputer {
    fn enabled(&self) -> bool {
        true
    }
    fn screenshot(&self, _: &str) -> Result<Shot, String> {
        Err("idle".into())
    }
    fn click(&self, _: &str, _: f64, _: f64, _: &str, _: u32) -> Result<String, Refused> {
        Err("idle".into())
    }
    fn move_to(&self, _: &str, _: f64, _: f64) -> Result<String, Refused> {
        Err("idle".into())
    }
    fn scroll(&self, _: &str, _: f64, _: f64, _: i32, _: i32) -> Result<String, Refused> {
        Err("idle".into())
    }
    fn type_text(&self, _: &str, _: &str) -> Result<String, Refused> {
        Err("idle".into())
    }
    fn key(&self, _: &str, _: &str) -> Result<String, Refused> {
        Err("idle".into())
    }
    fn grant_once(&self, _: &str, _: bhippi_computer::guard::Risky) {}
}

/// App launching on, nothing installed.
struct IdleApps;

impl bhippi_mcp::AppsOps for IdleApps {
    fn enabled(&self) -> bool {
        true
    }
    fn list(&self) -> Vec<bhippi_computer::apps::AppEntry> {
        Vec::new()
    }
    fn launch(&self, _: &bhippi_computer::apps::AppEntry, _: &[String]) -> Result<u32, String> {
        Err("idle".into())
    }
    fn run(
        &self,
        _: &bhippi_computer::apps::RunSpec,
    ) -> Result<bhippi_computer::apps::RunOutcome, String> {
        Err("idle".into())
    }
    fn runs_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    fn runs_freely(&self, _: &str) -> bool {
        false
    }
}

/// The Mobile pane opened once (tools on); no project here is a phone app
/// except the folder named "Phone".
struct IdlePhone(SharedStore);

impl bhippi_mcp::MobileOps for IdlePhone {
    fn enabled(&self) -> bool {
        true
    }
    fn relevant(&self, chat: &str) -> bool {
        folder(&self.0, chat).is_some_and(|d| d.ends_with("Phone"))
    }
    fn status(&self) -> String {
        "idle".into()
    }
    fn device(&self, _: &str, _: &str, _: Option<&str>) -> Result<String, String> {
        Err("idle".into())
    }
    fn screenshot(&self) -> Result<MobileShot, String> {
        Err("idle".into())
    }
    fn ui(&self) -> Result<String, String> {
        Err("idle".into())
    }
    fn tap(&self, _: &str, _: Target, _: bool) -> Result<String, String> {
        Err("idle".into())
    }
    fn swipe(&self, _: &str, _: (f64, f64), _: (f64, f64), _: u64) -> Result<String, String> {
        Err("idle".into())
    }
    fn type_text(&self, _: &str, _: &str, _: bool) -> Result<String, String> {
        Err("idle".into())
    }
    fn key(&self, _: &str, _: &str) -> Result<String, String> {
        Err("idle".into())
    }
    fn app(&self, _: &str, _: &str, _: &str) -> Result<String, String> {
        Err("idle".into())
    }
    fn wait(&self, _: &str, _: bool, _: u64) -> Result<String, String> {
        Err("idle".into())
    }
    fn set(&self, _: &str, _: &str, _: &str) -> Result<String, String> {
        Err("idle".into())
    }
    fn setup(&self, _: &str, _: &str, _: Option<&str>) -> Result<String, String> {
        Err("idle".into())
    }
    fn run(&self, _: &str, _: &str, _: &str) -> Result<String, String> {
        Err("idle".into())
    }
    fn logs(&self, _: Option<&str>, _: usize) -> Result<String, String> {
        Err("idle".into())
    }
}

/// The folder of a chat's project.
fn folder(store: &SharedStore, chat: &str) -> Option<PathBuf> {
    let store = store.lock().unwrap_or_else(PoisonError::into_inner);
    let chat = store.chat(chat).ok()??;
    Some(PathBuf::from(store.project(&chat.project_id).ok()??.path))
}

#[test]
fn every_tool_a_chat_gets_fits_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (notes, game, phone) =
        (dir.path().join("Notes"), dir.path().join("Game"), dir.path().join("Phone"));
    for d in [&notes, &game, &phone] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(game.join("game.json"), "{}").unwrap();
    let store = Store::open_in_memory().unwrap();
    let ids: Vec<String> = [&notes, &game, &phone]
        .iter()
        .map(|d| store.add_project(&d.to_string_lossy()).unwrap().id)
        .collect();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, _updates) =
        Core::new(store.clone(), vec![Arc::new(bhippi_adapters::ClaudeAdapter::new())]).unwrap();
    let hub = core.hub();
    let orchestrator_dir = dir.path().join("orchestrator");
    let root = dir.path().join("projects");
    let ops = Arc::new(CoreChatOps::new(
        hub.clone(),
        orchestrator_dir.clone(),
        Arc::new(move || root.clone()),
    ));
    let new_chat = |project: &str, origin, parent: Option<String>| {
        let chat = hub
            .create_chat(NewChat {
                project_id: project.to_string(),
                agent_id: "claude".into(),
                model: None,
                effort: None,
                mode: PermissionMode::Auto,
                origin,
                parent_chat_id: parent,
                placement: Placement::Shared,
            })
            .unwrap();
        Caller { chat_id: Some(chat.id), name: chat.planet_name }
    };
    let coding = new_chat(&ids[0], ChatOrigin::User, None);
    let sub = new_chat(&ids[0], ChatOrigin::SubChat, coding.chat_id.clone());
    let in_game = new_chat(&ids[1], ChatOrigin::User, None);
    let on_phone = new_chat(&ids[2], ChatOrigin::User, None);
    let lead_project = hub.orchestrator_project(&orchestrator_dir).unwrap();
    let lead = new_chat(&lead_project.id, ChatOrigin::User, None);
    let lead_id = lead.chat_id.clone().unwrap();

    let folders = store.clone();
    let all = AllTools {
        chats: ChatTools::new(ops.clone()),
        browser: Some(bhippi_mcp::BrowserTools::new(Arc::new(IdleBrowser))),
        browser_enabled: Arc::new(|| true),
        computer: Some(bhippi_mcp::ComputerTools::new(
            Arc::new(IdleComputer),
            Arc::new(move |chat: &str| chat == lead_id),
            Arc::new(|| true),
            None,
        )),
        apps: Some(bhippi_mcp::AppTools::new(Arc::new(IdleApps), None)),
        mobile: Some(bhippi_mcp::MobileTools::new(Arc::new(IdlePhone(store.clone())), None)),
        extra: vec![
            Arc::new(bhippi_mcp::MediaTools::for_chats(hub.clone(), ops)),
            Arc::new(bhippi_game::agent::GameTools::new(
                Arc::new(move |chat: &str| folder(&folders, chat)),
                Arc::new(|| unreachable!("listing starts no player")),
            )),
        ],
        used: Default::default(),
    };

    let mut coding_numbers = (0, 0);
    for (kind, caller) in [
        ("coding chat", &coding),
        ("sub-chat", &sub),
        ("game chat", &in_game),
        ("phone app chat", &on_phone),
        ("Orchestrator", &lead),
    ] {
        let tools = all.list(caller);
        let hidden = all.unlisted(caller);
        let schemas = tool_tokens(&tools);
        let instructions = estimate_tokens(&server_instructions(&all, caller));
        let names: usize =
            tools.iter().map(|t| estimate_tokens(t["name"].as_str().unwrap_or("")) + 4).sum();
        println!(
            "{kind}: {} tools listed (+{} through more_tools), schemas {schemas} tok, names \
             only {names} tok, instructions {instructions} tok, total {}",
            tools.len(),
            hidden.len(),
            schemas + instructions
        );
        if let Ok(out) = std::env::var("BHIPPI_DUMP_TOOLS") {
            let file = format!("{out}/{}.json", kind.replace(' ', "-"));
            let dump = json!({ "tools": tools, "instructions": server_instructions(&all, caller) });
            std::fs::write(file, dump.to_string()).unwrap();
            if caller == &coding {
                // What the same chat got before H4.1: every tool listed.
                let mut every: Vec<Value> =
                    tools.iter().filter(|t| t["name"] != "more_tools").cloned().collect();
                every.extend(hidden.iter().cloned());
                let instructions = server_instructions(&all, caller);
                let dump = json!({ "tools": every, "instructions": instructions });
                std::fs::write(format!("{out}/coding-chat-every-tool.json"), dump.to_string())
                    .unwrap();
                println!(
                    "coding chat, every tool listed (before H4.1): {} tools, schemas {} tok",
                    every.len(),
                    tool_tokens(&every)
                );
            }
        }
        // Every tool the chat may use is either listed or reachable.
        let listed = |n: &str| tools.iter().any(|t| t["name"] == n);
        assert!(hidden.is_empty() || listed("more_tools"), "{kind}: no way to the rest");
        if caller == &coding {
            coding_numbers = (tools.len(), schemas + instructions);
        }
        if caller == &in_game {
            assert!(listed("game_plan_write") && listed("scene_read"), "{kind}");
        }
        if caller == &in_game {
            assert!(tools.len() <= GAME_CHAT_TOOLS, "a game chat lists {} tools", tools.len());
            let reachable = |n: &str| hidden.iter().any(|t| t["name"] == n);
            assert!(reachable("asset_render") && reachable("game_phase_check"), "{kind}");
        }
        if caller == &on_phone {
            assert!(listed("mobile_ui"), "{kind}");
        }
        if caller == &lead {
            assert!(listed("computer_ui") && listed("apps_list"), "{kind}");
        }
    }

    let (count, total) = coding_numbers;
    assert!(count <= CODING_CHAT_TOOLS, "a coding chat lists {count} tools");
    assert!(
        total <= CODING_CHAT_BUDGET,
        "a coding chat's Bhippi tools and instructions take {total} tokens, over the budget of \
         {CODING_CHAT_BUDGET}: shorten them or list the new ones by relevance"
    );
    // Reaching an unlisted tool: its parameters through more_tools.
    let about = all.call(&coding, "more_tools", &json!({ "name": "computer_ui" })).unwrap();
    assert!(!about.is_error, "{:?}", about.content);
    let about = all.call(&coding, "more_tools", &json!({ "name": "game_plan_read" })).unwrap();
    assert!(!about.is_error, "{:?}", about.content);
    drop(core);
}
