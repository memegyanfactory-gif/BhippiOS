//! What an agent learns of a running game through the tools, with the real
//! player: the picture with its HUD after some input, another scene, and a
//! recorded replay.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_engine::control::Mode;
use bhippi_game::PlayerOptions;
use bhippi_game::agent::{Caller, GameTools, ToolSet};
use serde_json::{Value, json};

const SECOND: &str = "scenes/second.scene.json";

/// The runner template with a second scene, in a folder below the chat's.
fn project(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("bhippi-looks-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let game = root.join("game");
    std::fs::create_dir_all(&game).unwrap();
    bhippi_game::templates::create(&game, "runner").unwrap();
    let scene = r#"{ "version": 1, "entities": [ { "id": 1, "name": "far", "components": { "transform": { "translation": [0, 2, 0] } } } ] }"#;
    std::fs::write(game.join(SECOND), scene).unwrap();
    root
}

fn tools(root: &Path) -> GameTools {
    let folder = root.to_path_buf();
    GameTools::new(
        Arc::new(move |_: &str| Some(folder.clone())),
        Arc::new(|| {
            let exe = env!("CARGO_BIN_EXE_bhippi-player");
            let mut options = PlayerOptions::new(exe, Mode::Headless);
            options.load_limit = None;
            options
        }),
    )
}

/// The answer's blocks and whether it is an error.
fn call(tools: &GameTools, name: &str, args: Value) -> (Vec<Value>, bool) {
    let caller = Caller { chat_id: Some("c".into()), name: "Agent".into() };
    let out = tools.call(&caller, name, &args).unwrap();
    (out.content, out.is_error)
}

fn said(blocks: &[Value]) -> Value {
    serde_json::from_str(blocks[0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn a_run_starts_in_the_scene_asked_for() {
    let root = project("scene");
    let tools = tools(&root);
    let run = |scene: Option<&str>| {
        let (blocks, error) =
            call(&tools, "game_run", json!({ "frames": 5, "watch": ["far"], "scene": scene }));
        assert!(!error, "{blocks:?}");
        said(&blocks)
    };
    assert_eq!(run(None)["watch"]["far"], Value::Null);
    let second = run(Some(SECOND));
    assert!(second["watch"]["far"]["transform"].is_object(), "{second}");
    assert_eq!(second["state"]["frame"], 5);
    let (blocks, error) = call(&tools, "game_run", json!({ "frames": 1, "scene": "scenes/no" }));
    assert!(error, "{blocks:?}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_recorded_replay_passes() {
    let root = project("replay");
    let tools = tools(&root);
    let inputs = json!([{ "frame": 1, "action": "move_x", "value": 1 }]);
    let args = json!({ "name": "right", "frames": 60, "inputs": inputs });
    let (blocks, error) = call(&tools, "game_replay_record", args);
    assert!(!error, "{blocks:?}");
    let replay = said(&call(&tools, "game_replay", json!({ "name": "right" })).0);
    assert_eq!(replay["passed"], true, "{replay}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_screenshot_shows_the_hud_the_input_and_the_scene() {
    let root = project("shot");
    if let Err(e) = bhippi_engine::render::GameRenderer::new(&root.join("game")) {
        eprintln!("no graphics adapter ({e}): skipped");
        return;
    }
    let tools = tools(&root);
    let shot = |more: Value| {
        let mut args =
            json!({ "frames": 40, "width": 320, "height": 180, "save": "docs/evidence/a.png" });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let (blocks, error) = call(&tools, "game_screenshot", args);
        assert!(!error, "{blocks:?}");
        assert_eq!(blocks[1]["type"], "image");
        std::fs::read(root.join("game/docs/evidence/a.png")).unwrap()
    };
    let still = shot(json!({}));
    let moved = json!([{ "frame": 1, "action": "move_x", "value": 1 }]);
    assert!(shot(json!({ "inputs": moved })) != still, "the input changes the picture");
    let second = shot(json!({ "scene": SECOND }));
    assert!(second != still, "another scene, another picture");

    // A model that cannot see is told what the HUD says.
    let blind = GameTools::with_vision(self::tools(&root), Arc::new(|_: &str| false));
    let (blocks, _) = call(&blind, "game_screenshot", json!({ "frames": 40 }));
    assert!(blocks.iter().all(|b| b["type"] == "text"), "{blocks:?}");
    assert!(blocks[0]["text"].as_str().unwrap().contains("Score: "), "{blocks:?}");

    // Nothing in the second scene writes on the HUD, so without its file
    // only the HUD's own pixels are missing.
    std::fs::remove_file(root.join("game/ui/hud.ui.json")).unwrap();
    assert!(shot(json!({ "scene": SECOND })) != second, "the HUD is in the picture");
    std::fs::remove_dir_all(&root).ok();
}
