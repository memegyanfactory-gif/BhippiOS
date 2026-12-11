//! The real `bhippi-player` driven through `bhippi_game::PlayerHost`
//! (engine plan G2.4; acceptance B7, B8, B10, B28 engine parts).

use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_engine::control::{Command, Event, Mode, Query};
use bhippi_game::{PlayerHost, PlayerOptions};

const WAIT: Duration = Duration::from_secs(20);

fn project(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("bhippi-player-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(
        "game.json",
        r#"{ "version": 1, "name": "Box", "dimension": "3d", "start_scene": "scenes/main.scene.json",
             "targets": ["windows"], "engine": "0.1.21" }"#,
    );
    write(
        "scenes/main.scene.json",
        r#"{ "version": 1, "entities": [ { "id": 1, "name": "Box", "components": { "transform": { "translation": [0, 2, 0] } } } ] }"#,
    );
    root
}

fn host(env: &[(&str, &str)]) -> PlayerHost {
    let mut options = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Headless);
    options.load_limit = None;
    options.env = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    PlayerHost::spawn(options).expect("the player starts")
}

/// The next event that is not a log line.
fn next(h: &mut PlayerHost) -> Event {
    loop {
        match h.recv(WAIT).expect("an event in time") {
            Event::Log { .. } => continue,
            e => return e,
        }
    }
}

fn load(h: &mut PlayerHost, root: &Path) {
    h.send(Command::Load { project: root.to_path_buf(), seed: Some(1) }).unwrap();
    match next(h) {
        Event::Loaded { name, entities, .. } => {
            assert_eq!(name, "Box");
            assert_eq!(entities, 1);
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn state(h: &mut PlayerHost) -> (u64, u64) {
    h.send(Command::Query { what: Query::State }).unwrap();
    match next(h) {
        Event::State { frame, hash, .. } => (frame, hash),
        other => panic!("expected State, got {other:?}"),
    }
}

#[test]
fn headless_steps_exactly_and_stop_restores_the_scene() {
    let root = project("steps");
    let mut h = host(&[]);
    load(&mut h, &root);
    let (frame0, hash0) = state(&mut h);
    assert_eq!(frame0, 0);
    h.send(Command::Step { frames: 120 }).unwrap();
    match next(&mut h) {
        Event::State { frame, playing, .. } => {
            assert_eq!(frame, 120);
            assert!(!playing);
        }
        other => panic!("{other:?}"),
    }
    h.send(Command::Stop).unwrap();
    match next(&mut h) {
        Event::Stopped { frame, hash } => {
            assert_eq!(frame, 0);
            assert_eq!(hash, hash0, "Stop restores the scene exactly");
        }
        other => panic!("{other:?}"),
    }
    h.quit();
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn input_reaches_the_game_on_the_next_frame() {
    let root = project("input");
    let mut h = host(&[]);
    load(&mut h, &root);
    h.send(Command::Input { action: "jump".into(), value: 1.0 }).unwrap();
    h.send(Command::Step { frames: 1 }).unwrap();
    match next(&mut h) {
        Event::InputSeen { action, value, frame } => {
            assert_eq!(action, "jump");
            assert_eq!(value, 1.0);
            assert_eq!(frame, 1);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(next(&mut h), Event::State { frame: 1, .. }));
    h.quit();
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_crashed_player_is_restarted_with_its_project() {
    let root = project("crash");
    let mut h = host(&[("BHIPPI_PLAYER_ALLOW_ABORT", "1")]);
    load(&mut h, &root);
    h.send(Command::Abort).unwrap();
    match next(&mut h) {
        Event::Error { error } => assert_eq!(error.code, "player_crashed", "{error}"),
        other => panic!("expected the crash report, got {other:?}"),
    }
    // The project is reopened and the game works again.
    assert!(matches!(next(&mut h), Event::Loaded { .. }));
    let (frame, _) = state(&mut h);
    assert_eq!(frame, 0);
    assert_eq!(h.restarts, 1);
    h.quit();
    std::fs::remove_dir_all(root).ok();
}

/// Scripts run inside the player, and a saved change hot-reloads in under
/// 150 ms keeping the script's state (B25, engine part).
#[test]
fn scripts_run_and_hot_reload_keeps_their_state() {
    let root = project("scripts");
    let script = |text: &str| std::fs::write(root.join("scripts/counter.ts"), text).unwrap();
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    script(
        "export function onUpdate(state: { n?: number }) { state.n = (state.n ?? 0) + 1; engine.log(`a ${state.n}`); }\n",
    );
    let mut h = host(&[]);
    load(&mut h, &root);
    h.send(Command::Step { frames: 2 }).unwrap();
    assert_eq!(next(&mut h), Event::Log { text: "a 1".into() });
    assert_eq!(next(&mut h), Event::Log { text: "a 2".into() });
    assert!(matches!(next(&mut h), Event::State { frame: 2, .. }));
    script(
        "export function onUpdate(state: { n?: number }) { state.n = (state.n ?? 0) + 1; engine.log(`b ${state.n}`); }\n",
    );
    h.send(Command::ReloadScript { file: "scripts/counter.ts".into() }).unwrap();
    match next(&mut h) {
        Event::Reloaded { file, ms } => {
            assert_eq!(file, "scripts/counter.ts");
            assert!(ms < 150.0, "reloaded in {ms:.1} ms (budget 150)");
        }
        other => panic!("{other:?}"),
    }
    h.send(Command::Step { frames: 1 }).unwrap();
    assert_eq!(next(&mut h), Event::Log { text: "b 3".into() }, "new code, kept state");
    h.quit();
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn commands_without_a_project_say_what_to_do() {
    let mut h = host(&[]);
    h.send(Command::Step { frames: 1 }).unwrap();
    match next(&mut h) {
        Event::Error { error } => {
            assert_eq!(error.code, "no_game");
            assert!(error.fix.contains("load"), "{}", error.fix);
        }
        other => panic!("{other:?}"),
    }
    h.quit();
}
