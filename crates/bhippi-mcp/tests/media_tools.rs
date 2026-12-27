//! Media plan M10: the picture and film tools as an agent meets them, over
//! Bhippi's real server and the app's own wiring. Two chats, one on Claude and
//! one on Codex, stand in for the agents: each sends what its program sends
//! (Claude an object, Codex the arguments as text), and both must get the same.

use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use bhippi_core::{Core, NewChat, Placement, SharedStore};
use bhippi_draw::Pic;
use bhippi_mcp::{AllTools, ChatTools, CoreChatOps, McpServer, MediaTools};
use bhippi_protocol::{ChatOrigin, PermissionMode};
use bhippi_store::Store;
use serde_json::{Value, json};

struct Bhippi {
    server: McpServer,
    hub: bhippi_core::ChatHub,
    project: String,
    folder: std::path::PathBuf,
    _core: Core,
    _dir: tempfile::TempDir,
}

/// A disc of radius 40 round (100.3, 79.6), smooth at its rim.
fn disc(to: &Path) {
    let mut p = Pic { w: 200, h: 160, px: vec![[240, 238, 230, 255]; 200 * 160] };
    for (i, c) in p.px.iter_mut().enumerate() {
        let d = ((i % 200) as f64 + 0.5 - 100.3).hypot((i / 200) as f64 + 0.5 - 79.6);
        let on = (40.5 - d).clamp(0.0, 1.0);
        for (k, dark) in [30.0, 60.0, 120.0].into_iter().enumerate() {
            c[k] = (f64::from(c[k]) * (1.0 - on) + dark * on).round() as u8;
        }
    }
    std::fs::write(to, bhippi_media::files::png(&p).unwrap()).unwrap();
}

/// Two seconds of A4, 440 Hz, in 16 bits.
fn tone(to: &Path) {
    let v = (0..88_200)
        .map(|i| ((f64::from(i) * 440.0 / 44_100.0 * std::f64::consts::TAU).sin() * 9000.0) as i16);
    let data: Vec<u8> = v.flat_map(i16::to_le_bytes).collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(44_100u32.to_le_bytes());
    out.extend(88_200u32.to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(to, out).unwrap();
}

fn bhippi() -> Bhippi {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Film");
    std::fs::create_dir_all(&folder).unwrap();
    disc(&folder.join("disc.png"));
    tone(&folder.join("tone.wav"));
    let store = Store::open_in_memory().unwrap();
    store.set_setting(bhippi_core::BYPASS_ALLOWED_SETTING, "on").unwrap();
    let project = store.add_project(&folder.to_string_lossy()).unwrap().id;
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, _updates) = Core::new(
        store,
        vec![
            Arc::new(bhippi_adapters::ClaudeAdapter::new()),
            Arc::new(bhippi_adapters::CodexAdapter::new()),
        ],
    )
    .unwrap();
    let hub = core.hub();
    let root = dir.path().join("projects");
    let ops = Arc::new(CoreChatOps::new(
        hub.clone(),
        dir.path().join("orchestrator"),
        Arc::new(move || root.clone()),
    ));
    let tools = Arc::new(AllTools {
        chats: ChatTools::new(ops.clone()),
        browser: None,
        browser_enabled: Arc::new(|| false),
        computer: None,
        apps: None,
        mobile: None,
        extra: vec![Arc::new(MediaTools::for_chats(hub.clone(), ops))],
        used: Default::default(),
    });
    let server = McpServer::start(tools, Arc::new(|_: &str| None)).unwrap();
    Bhippi { server, hub, project, folder, _core: core, _dir: dir }
}

impl Bhippi {
    fn chat(&self, agent: &str, mode: PermissionMode) -> String {
        let chat = NewChat {
            project_id: self.project.clone(),
            agent_id: agent.into(),
            model: None,
            effort: None,
            mode,
            origin: ChatOrigin::User,
            parent_chat_id: None,
            placement: Placement::Shared,
        };
        self.hub.create_chat(chat).unwrap().id
    }

    fn ask(&self, chat: &str, method: &str, params: Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let path = format!("/mcp/{chat}");
        let (status, reply) = bhippi_mcp::bridge::post(
            &self.server.host_port(),
            &path,
            self.server.token(),
            &body.to_string(),
        )
        .unwrap();
        assert_eq!(status, 200, "{reply}");
        serde_json::from_str::<Value>(&reply).unwrap()["result"].clone()
    }

    fn listed(&self, chat: &str) -> Vec<String> {
        let all = self.ask(chat, "tools/list", json!({}));
        let name = |t: &Value| t["name"].as_str().unwrap().to_string();
        all["tools"].as_array().unwrap().iter().map(name).collect()
    }

    fn tool(&self, chat: &str, name: &str, arguments: Value) -> Value {
        self.ask(chat, "tools/call", json!({ "name": name, "arguments": arguments }))
    }
}

fn text(answer: &Value) -> &str {
    answer["content"][0]["text"].as_str().unwrap()
}

#[test]
fn claude_and_codex_find_the_tools_and_get_the_same_answers() {
    let b = bhippi();
    let args = json!({ "file": "disc.png", "circle": [95, 85] });
    let mut answers = Vec::new();
    for (agent, sent) in [("claude", args.clone()), ("codex", args.to_string().into())] {
        let chat = b.chat(agent, PermissionMode::Auto);
        // Told in the first lines, listed only after the first use.
        let start = b.ask(&chat, "initialize", json!({ "protocolVersion": "2025-06-18" }));
        let told = start["instructions"].as_str().unwrap();
        assert!(told.contains("media_guide for exact work on pictures"), "{told}");
        let before = b.listed(&chat);
        assert!(before.contains(&"more_tools".into()) && !before.contains(&"picture_look".into()));

        let guide = b.tool(&chat, "more_tools", json!({ "name": "media_guide", "arguments": {} }));
        assert!(text(&guide).contains("your own way") && text(&guide).contains("- roto:"));
        assert_eq!(b.listed(&chat), before, "reading the guide turns nothing on");
        let about = b.tool(&chat, "more_tools", json!({ "name": "picture_measure" }));
        assert!(text(&about).contains("parameters") && text(&about).contains("circle"));

        let call = json!({ "name": "picture_measure", "arguments": sent });
        let answer = b.tool(&chat, "more_tools", call);
        assert_eq!(answer["isError"], false, "{agent}: {}", text(&answer));
        let circle = &serde_json::from_str::<Value>(text(&answer)).unwrap();
        let at: Vec<f64> =
            circle["middle"].as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect();
        assert!((at[0] - 100.3).hypot(at[1] - 79.6) < 0.1, "{agent}: {circle}");
        assert!((circle["radius"].as_f64().unwrap() - 40.0).abs() < 0.2, "{agent}: {circle}");
        let picture = answer["content"].as_array().unwrap().iter().find(|c| c["type"] == "image");
        let data =
            picture.unwrap_or_else(|| panic!("{agent} got no picture: {}", text(&answer)))["data"]
                .as_str()
                .unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"), "{agent}");

        // Its family is listed from now on, the film tools still are not.
        let after = b.listed(&chat);
        assert!(after.contains(&"picture_look".into()) && !after.contains(&"roto".into()));
        // Called by its own name, with places in pairs as many models write them.
        let direct = json!({ "file": "disc.png", "points": [[100, 80], [20, 20]] });
        let direct = b.tool(&chat, "picture_measure", direct);
        assert_eq!(direct["isError"], false, "{agent}: {}", text(&direct));
        answers.push((answer, direct));
    }
    assert_eq!(answers[0], answers[1], "every provider gets the same");
}

#[test]
fn both_hear_the_same_sound() {
    let b = bhippi();
    let args = json!({ "file": "tone.wav", "view": "made_of" });
    let hear = |agent: &str, sent: Value| {
        let chat = b.chat(agent, PermissionMode::Auto);
        let guide = b.tool(
            &chat,
            "more_tools",
            json!({ "name": "media_guide", "arguments": { "topic": "sound" } }),
        );
        assert!(text(&guide).contains("sound_look {"), "{}", text(&guide));
        let answer =
            b.tool(&chat, "more_tools", json!({ "name": "sound_look", "arguments": sent }));
        assert_eq!(answer["isError"], false, "{agent}: {}", text(&answer));
        let said: Value = serde_json::from_str(text(&answer)).unwrap();
        let tone = &said["tones"]["strongest"][0];
        assert_eq!(
            (tone["hz"].as_f64(), tone["note"].as_str()),
            (Some(440.0), Some("A4")),
            "{agent}: {said}"
        );
        assert!(
            answer["content"].as_array().unwrap().iter().any(|c| c["type"] == "image"),
            "{agent} got no graph"
        );
        answer
    };
    assert_eq!(hear("claude", args.clone()), hear("codex", args.to_string().into()));
}

/// What Claude had to script for itself in its own app, ready-made for both:
/// how near things are, seen by the model that comes with Bhippi, and many
/// takes on one sheet.
#[test]
fn both_see_how_near_things_are_and_compare_takes() {
    let b = bhippi();
    tone(&b.folder.join("tone-2.wav"));
    let both = |tool: &str, args: Value| {
        let sent = [("claude", args.clone()), ("codex", args.to_string().into())];
        let [one, two] = sent.map(|(agent, sent)| {
            let chat = b.chat(agent, PermissionMode::Auto);
            let answer = b.tool(&chat, "more_tools", json!({ "name": tool, "arguments": sent }));
            assert_eq!(answer["isError"], false, "{agent}: {}", text(&answer));
            answer
        });
        assert_eq!(one, two, "every provider gets the same");
        assert!(one["content"].as_array().unwrap().iter().any(|c| c["type"] == "image"));
        serde_json::from_str::<Value>(text(&one)).unwrap()
    };
    let args = json!({ "files": ["disc.png"], "detail": "quick", "places": [100, 80, 12, 12] });
    let said = both("depth_map", args);
    let near = said["places"].as_array().unwrap().iter().map(|p| p["near"].as_f64().unwrap());
    let near: Vec<f64> = near.collect();
    assert!(near.len() == 2 && near.iter().all(|n| (0.0..=100.0).contains(n)), "{said}");
    let said = both("sound_look", json!({ "file": "tone*.wav" }));
    let names: Vec<&str> =
        said["takes"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["tone", "tone-2"], "in the order people count");
}

#[test]
fn a_mode_allows_what_it_allows_elsewhere() {
    let b = bhippi();
    let other = tempfile::tempdir().unwrap();
    disc(&other.path().join("far.png"));
    let far = other.path().join("far.png").to_string_lossy().into_owned();
    let run = |mode, args: Value| {
        let chat = b.chat("codex", mode);
        b.tool(&chat, "more_tools", json!({ "name": "picture_look", "arguments": args }))
    };
    let save = |to: &str| json!({ "file": "disc.png", "save": to });
    let plan = run(PermissionMode::Plan, save("plan.png"));
    assert!(plan["isError"] == true && text(&plan).contains("Plan mode"), "{plan}");
    assert!(!b.folder.join("plan.png").exists());
    assert_eq!(run(PermissionMode::Plan, json!({ "file": "disc.png" }))["isError"], false);

    assert_eq!(run(PermissionMode::Ask, save("views/a.png"))["isError"], false);
    assert!(b.folder.join("views/a.png").exists());
    for mode in [PermissionMode::Ask, PermissionMode::Auto, PermissionMode::AutoEdit] {
        let out = run(mode, json!({ "file": far }));
        assert!(out["isError"] == true && text(&out).contains("outside"), "{mode:?}: {out}");
        assert_eq!(run(mode, save("../b.png"))["isError"], true, "{mode:?}");
    }
    assert_eq!(run(PermissionMode::FullAuto, json!({ "file": far }))["isError"], false);
}
