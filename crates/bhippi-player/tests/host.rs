//! The real `bhippi-player` driven through `bhippi_game::PlayerHost`
//! (engine plan G2.4; acceptance B7, B8, B10, B28 engine parts).

use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_engine::control::{Command, Event, Mode, Query};
use bhippi_engine::input::DeviceEvent;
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
/// The next event, logs included.
fn raw(h: &mut PlayerHost) -> Event {
    h.recv(WAIT).expect("an event in time")
}

fn next(h: &mut PlayerHost) -> Event {
    loop {
        match h.recv(WAIT).expect("an event in time") {
            // The cameras come with every picture that changes them.
            Event::Log { .. } | Event::Views { .. } => continue,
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
    assert_eq!(raw(&mut h), Event::Log { text: "a 1".into() });
    assert_eq!(raw(&mut h), Event::Log { text: "a 2".into() });
    assert!(matches!(raw(&mut h), Event::State { frame: 2, .. }));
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
    assert_eq!(raw(&mut h), Event::Log { text: "b 3".into() }, "new code, kept state");
    h.quit();
    std::fs::remove_dir_all(root).ok();
}

/// B15 through the player: one action fires from a key, a gamepad button
/// and a touch zone, as bound in game.json.
#[test]
fn one_action_from_key_gamepad_and_touch() {
    let root = project("actions");
    std::fs::write(
        root.join("game.json"),
        r#"{ "version": 1, "name": "Box", "dimension": "3d", "start_scene": "scenes/main.scene.json",
             "targets": ["windows"], "engine": "0.1.21",
             "actions": { "jump": [ { "device": "key", "key": "space" },
                                    { "device": "gamepad_button", "button": "south" },
                                    { "device": "touch", "zone": [0.5, 0.5, 0.5, 0.5] } ] } }"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(
        root.join("scripts/jump.ts"),
        "export function onUpdate() { if (engine.input(\"jump\") > 0) engine.log(`jump ${engine.frame()}`); }\n",
    )
    .unwrap();
    let mut h = host(&[]);
    load(&mut h, &root);
    let press = |h: &mut PlayerHost, down: DeviceEvent, up: DeviceEvent| {
        h.send(Command::Device { event: down }).unwrap();
        h.send(Command::Step { frames: 1 }).unwrap();
        let fired = matches!(raw(h), Event::Log { text } if text.starts_with("jump"));
        while !matches!(raw(h), Event::State { .. }) {}
        h.send(Command::Device { event: up }).unwrap();
        h.send(Command::Step { frames: 1 }).unwrap();
        assert!(matches!(raw(h), Event::State { .. }), "released: no jump");
        fired
    };
    assert!(
        press(
            &mut h,
            DeviceEvent::KeyDown { key: "space".into() },
            DeviceEvent::KeyUp { key: "space".into() }
        ),
        "keyboard"
    );
    assert!(
        press(
            &mut h,
            DeviceEvent::GamepadButton { button: "south".into(), pressed: true },
            DeviceEvent::GamepadButton { button: "south".into(), pressed: false }
        ),
        "gamepad"
    );
    assert!(
        press(
            &mut h,
            DeviceEvent::TouchDown { id: 1, x: 0.9, y: 0.9 },
            DeviceEvent::TouchUp { id: 1 }
        ),
        "touch"
    );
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

/// G4-D1: no extra input may be needed to flush a stopped frame.
#[cfg(windows)]
#[test]
fn stopped_picks_follow_published_frames_and_never_leak_into_play() {
    use bhippi_engine::frames::FrameReader;
    let root = project("pick");
    std::fs::write(root.join("scenes/main.scene.json"),
        r#"{ "version":1, "entities":[{"id":1,"name":"Box","components":{"transform":{},"mesh":{"primitive":"cube"}}}]}"#).unwrap();
    let name = format!("Local\\g4-pick-{}", std::process::id());
    let mut options = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Editor);
    options.extra = vec!["--frames".into(), name.clone()];
    let mut h = PlayerHost::spawn(options).unwrap();
    h.send(Command::Resize { width: 160, height: 120 }).unwrap();
    load(&mut h, &root);
    let mut reader = FrameReader::open(&name, 3840, 2160).unwrap();
    let read = |reader: &mut FrameReader| {
        let start = std::time::Instant::now();
        loop {
            if let Some(f) = reader.read() {
                break f;
            }
            assert!(start.elapsed() < WAIT, "stopped frame not published");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let first = read(&mut reader);
    h.send(Command::Resize { width: 162, height: 122 }).unwrap();
    let resized = read(&mut reader);
    assert_eq!(resized.width, 162);
    let pick =
        |sequence| Command::ScenePick { sequence, pixel: Some([81, 61]), mode: Default::default() };
    h.send(pick(first.sequence)).unwrap();
    // A query is a barrier in the player's command queue.
    assert_eq!(state(&mut h).0, 0);
    assert!(reader.read().is_none(), "a stale click must not publish an outline");
    h.send(pick(resized.sequence)).unwrap();
    let selected = read(&mut reader);
    assert_eq!(selected.sequence, resized.sequence + 1);
    assert_ne!(selected.bgra, resized.bgra);
    h.send(Command::Play).unwrap();
    assert_eq!(read(&mut reader).bgra, resized.bgra);
    h.quit();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn scene_drag_previews_cancels_and_commits_only_against_unchanged_source() {
    use bhippi_engine::frames::FrameReader;
    use bhippi_engine::world::{StableId, Transform, load_scene};
    let root = project("edit");
    let path = root.join("scenes/main.scene.json");
    let source = r#"{"version":1,"entities":[
        {"id":1,"components":{"transform":{"rotation":[0,0,0.70710677,0.70710677]}}},
        {"id":2,"parent":1,"name":"Platform","components":{"transform":{},"mesh":{"primitive":"cube"}}}
    ]}"#;
    std::fs::write(&path, source).unwrap();
    let name = format!("Local\\g42-{}", std::process::id());
    let mut options = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Editor);
    options.extra = vec!["--frames".into(), name.clone()];
    let mut h = PlayerHost::spawn(options).unwrap();
    h.send(Command::Resize { width: 160, height: 120 }).unwrap();
    h.send(Command::Load { project: root.clone(), seed: None }).unwrap();
    assert!(matches!(next(&mut h), Event::Loaded { .. }));
    let mut reader = FrameReader::open(&name, 3840, 2160).unwrap();
    let start = std::time::Instant::now();
    let first = loop {
        if let Some(frame) = reader.read() {
            break frame;
        }
        assert!(start.elapsed() < WAIT);
        std::thread::sleep(Duration::from_millis(10));
    };
    h.send(Command::ScenePick {
        sequence: first.sequence,
        pixel: Some([80, 60]),
        mode: Default::default(),
    })
    .unwrap();
    let selected = |h: &mut PlayerHost| match next(h) {
        Event::SceneSelection { gizmo: Some(g), .. } => g,
        e => panic!("{e:?}"),
    };
    let g = selected(&mut h);
    assert_eq!(g.id, StableId(2));
    let drag =
        |original, value, commit| Command::SceneTransform { id: g.id, original, value, commit };
    let moved = Transform { translation: [0.5, 0., 0.], ..g.transform };
    h.send(drag(g.transform, Some(moved), false)).unwrap();
    assert!(selected(&mut h).pivot[1] < g.pivot[1]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    h.send(drag(g.transform, None, false)).unwrap();
    assert_eq!(selected(&mut h), g);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    let half = 7.5f32.to_radians();
    let rotated = Transform { rotation: [0., 0., half.sin(), half.cos()], ..moved };
    let scaled = Transform { scale: [1.1, 1., 1.], ..rotated };
    for (before, after) in [(g.transform, moved), (moved, rotated), (rotated, scaled)] {
        h.send(drag(before, Some(after), true)).unwrap();
        assert_eq!(selected(&mut h).transform, after);
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let world = load_scene(&text, &bhippi_engine::registry(), "scene").unwrap();
    let e = world.entity(g.id).unwrap();
    assert_eq!(world.get::<Transform>(e), Some(&scaled));
    let matrix = world.world_matrix(e);
    assert!((matrix[3][1] - 0.5).abs() < 0.0001);
    assert!((matrix[0][1] - 1.1 * 15f32.to_radians().cos()).abs() < 0.0001);
    std::fs::write(&path, source).unwrap();
    h.send(drag(scaled, Some(moved), true)).unwrap();
    assert!(matches!(next(&mut h),Event::Error{error} if error.code=="scene_edit"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    h.quit();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn scene_history_groups_previews_preserves_bytes_and_rejects_external_changes() {
    use bhippi_engine::frames::FrameReader;
    use bhippi_engine::world::{StableId, Transform};
    let root = project("history");
    let path = root.join("scenes/main.scene.json");
    let source = r#"{ "version": 1, "entities": [
      {"id":7,"name":"Box","components":{"mesh":{"primitive":"cube"}}}
    ] }"#;
    std::fs::write(&path, source).unwrap();
    let name = format!("Local\\g43-{}", std::process::id());
    let mut options = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Editor);
    options.extra = vec!["--frames".into(), name.clone()];
    let mut h = PlayerHost::spawn(options).unwrap();
    h.send(Command::Resize { width: 160, height: 120 }).unwrap();
    load(&mut h, &root);
    let mut reader = FrameReader::open(&name, 3840, 2160).unwrap();
    let read = |r: &mut FrameReader| {
        let start = std::time::Instant::now();
        loop {
            if let Some(frame) = r.read() {
                break frame.sequence;
            }
            assert!(start.elapsed() < WAIT);
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let id = StableId(7);
    let base = Transform::default();
    let check = |h: &mut PlayerHost, expected: Option<Transform>, undo, redo| {
        let Event::SceneSelection { gizmo, can_undo, can_redo, .. } = next(h) else {
            panic!("missing selection")
        };
        assert_eq!(gizmo.map(|g| (g.id, g.transform)), expected.map(|t| (id, t)));
        assert_eq!((can_undo, can_redo), (undo, redo));
    };
    h.send(Command::ScenePick {
        sequence: read(&mut reader),
        pixel: Some([80, 60]),
        mode: Default::default(),
    })
    .unwrap();
    check(&mut h, Some(base), false, false);
    let change = |original, value, commit| Command::SceneTransform {
        id,
        original,
        value: Some(value),
        commit,
    };
    let moved = Transform { translation: [0.5, 0., 0.], ..base };
    for x in [0.1, 0.2, 0.3] {
        let preview = Transform { translation: [x, 0., 0.], ..base };
        h.send(change(base, preview, false)).unwrap();
        check(&mut h, Some(preview), false, false);
    }
    h.send(change(base, moved, true)).unwrap();
    check(&mut h, Some(moved), true, false);
    let saved = std::fs::read_to_string(&path).unwrap();
    h.send(Command::ScenePick {
        sequence: read(&mut reader),
        pixel: Some([0, 0]),
        mode: Default::default(),
    })
    .unwrap();
    check(&mut h, None, true, false);
    let undo = Command::SceneHistory { redo: false };
    let redo = Command::SceneHistory { redo: true };
    h.send(undo.clone()).unwrap();
    check(&mut h, Some(base), false, true);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    h.send(redo.clone()).unwrap();
    check(&mut h, Some(moved), true, false);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    let rotated = Transform { rotation: [0., 0., 1., 0.], ..moved };
    let scaled = Transform { scale: [2., 1., 1.], ..rotated };
    for (a, b) in [(moved, rotated), (rotated, scaled)] {
        h.send(change(a, b, true)).unwrap();
        check(&mut h, Some(b), true, false);
    }
    for t in [rotated, moved] {
        h.send(undo.clone()).unwrap();
        check(&mut h, Some(t), true, true);
    }
    for t in [rotated, scaled] {
        h.send(redo.clone()).unwrap();
        check(&mut h, Some(t), true, t == rotated);
    }
    h.send(undo.clone()).unwrap();
    check(&mut h, Some(rotated), true, true);
    h.send(change(rotated, base, true)).unwrap();
    check(&mut h, Some(base), true, false);
    let current = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, source).unwrap();
    h.send(undo.clone()).unwrap();
    assert!(matches!(next(&mut h),Event::Error{error} if error.code=="scene_edit"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    std::fs::write(&path, current).unwrap();
    h.send(undo).unwrap();
    check(&mut h, Some(rotated), true, true);
    h.quit();
    std::fs::remove_dir_all(root).unwrap();
}

/// Acceptance G4-D4: a swapped mesh changes only its reference and opens
/// again; a refused value names its field and leaves the file alone.
#[test]
fn inspector_swaps_a_mesh_and_refuses_bad_values_without_writing() {
    use bhippi_engine::inspect::{Change, Details};
    use bhippi_engine::world::StableId;
    use serde_json::{Value, json};
    let root = project("inspector");
    let path = root.join("scenes/main.scene.json");
    let source = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Arm","components":{"transform":{"rotation":[0,0,0.7071068,0.7071068]}}},
      {"id":2,"parent":1,"name":"Platform","components":{
        "transform":{"translation":[1,0,0]},
        "mesh":{"model":"assets/models/platform.obj","surface":{"roughness":0.4}}}}
    ] }"#;
    std::fs::write(&path, source).unwrap();
    std::fs::create_dir_all(root.join("assets/models")).unwrap();
    for (name, size) in [("platform", 1), ("crate", 2)] {
        let obj = format!("v 0 0 0\nv {size} 0 0\nv 0 {size} 0\nf 1 2 3\n");
        std::fs::write(root.join(format!("assets/models/{name}.obj")), obj).unwrap();
    }
    let id = StableId(2);
    let open = || {
        let options = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Editor);
        let mut h = PlayerHost::spawn(options).unwrap();
        h.send(Command::Load { project: root.clone(), seed: None }).unwrap();
        assert!(matches!(next(&mut h), Event::Loaded { entities: 2, .. }));
        h
    };
    let inspect = |h: &mut PlayerHost| -> Details {
        h.send(Command::SceneInspect { id }).unwrap();
        match next(h) {
            Event::SceneDetails { details: Some(d) } => *d,
            other => panic!("expected details, got {other:?}"),
        }
    };
    let value = |d: &Details, component: &str, path: &str| {
        let part = d.parts.iter().find(|p| p.component == component).unwrap();
        part.fields.iter().find(|f| f.path == path).unwrap().value.clone()
    };
    let set = |component: &str, path: &str, value: Value| Command::SceneFields {
        id,
        component: component.into(),
        changes: vec![Change { path: path.into(), value: Some(value) }],
    };
    let read = || std::fs::read_to_string(&path).unwrap();

    let mut h = open();
    let d = inspect(&mut h);
    assert_eq!(d.name, "Platform");
    assert_eq!(d.files, ["assets/models/crate.obj", "assets/models/platform.obj"]);
    for (component, field, bad) in [
        ("mesh", "/surface/roughness", json!(7)),
        ("mesh", "/surface/metallic", json!("shiny")),
        ("mesh", "/model", json!("assets/models/gone.obj")),
        ("transform", "/scale", json!([1, 2])),
    ] {
        h.send(set(component, field, bad)).unwrap();
        let Event::Error { error } = next(&mut h) else { panic!("{field} was accepted") };
        assert_eq!(error.code, "scene_field");
        assert_eq!(error.location, format!("2/{component}{field}"));
        assert_eq!(read(), source);
    }
    h.send(set("mesh", "/model", json!("assets/models/crate.obj"))).unwrap();
    let left = ["assets/models/platform.obj".to_string()];
    assert!(matches!(next(&mut h), Event::Unused { files } if files == left));
    assert_eq!(value(&inspect(&mut h), "mesh", "/model"), "assets/models/crate.obj");
    let mut expected: Value = serde_json::from_str(source).unwrap();
    expected["entities"][1]["components"]["mesh"]["model"] = json!("assets/models/crate.obj");
    assert_eq!(serde_json::from_str::<Value>(&read()).unwrap(), expected);

    // Undone to the byte, and done again.
    let swapped = read();
    h.send(Command::SceneHistory { redo: false }).unwrap();
    assert_eq!(value(&inspect(&mut h), "mesh", "/model"), "assets/models/platform.obj");
    assert_eq!(read(), source);
    h.send(Command::SceneHistory { redo: true }).unwrap();
    inspect(&mut h);
    assert_eq!(read(), swapped);

    // A newer file on disk is never overwritten.
    std::fs::write(&path, source).unwrap();
    h.send(set("mesh", "/surface/roughness", json!(0.9))).unwrap();
    assert!(matches!(next(&mut h), Event::Error { error } if error.code == "scene_edit"));
    assert_eq!(read(), source);
    std::fs::write(&path, &swapped).unwrap();

    // Fields are the stopped editor's alone.
    h.send(Command::Step { frames: 1 }).unwrap();
    assert!(matches!(next(&mut h), Event::State { .. }));
    h.send(set("mesh", "/surface/roughness", json!(0.9))).unwrap();
    inspect(&mut h);
    assert_eq!(read(), swapped);
    h.quit();

    // It opens again, though nothing uses the old file now.
    let mut h = open();
    let d = inspect(&mut h);
    assert_eq!(value(&d, "mesh", "/model"), "assets/models/crate.obj");
    assert_eq!(value(&d, "transform", "/translation"), json!([1.0, 0.0, 0.0]));
    h.quit();
    std::fs::remove_dir_all(root).unwrap();
}

/// G5-D5: a script switches a character's clips, and the same inputs give
/// the same state twice, with crossfades on the way.
#[test]
fn a_script_switches_clips_and_a_second_run_is_the_same() {
    let root = project("clips");
    let write = |path: &str, text: &str| {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    // One triangle on a node that two clips move.
    let floats: [f32; 17] = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 2., 0., 0.];
    let hex: String = floats
        .iter()
        .flat_map(|f| f.to_le_bytes())
        .fold(String::new(), |s, b| s + &format!("%{b:02x}"));
    let clip = |name: &str| {
        format!(
            r#"{{ "name": "{name}", "samplers": [{{ "input": 1, "output": 2 }}],
                "channels": [{{ "sampler": 0, "target": {{ "node": 0, "path": "translation" }} }}] }}"#
        )
    };
    write(
        "assets/models/hero.gltf",
        &format!(
            r#"{{ "asset": {{ "version": "2.0" }}, "scene": 0, "scenes": [{{ "nodes": [0] }}],
            "nodes": [{{ "name": "hips", "mesh": 0 }}],
            "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }} }}] }}],
            "animations": [{}, {}],
            "buffers": [{{ "uri": "data:application/octet-stream,{hex}", "byteLength": 68 }}],
            "bufferViews": [{{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
                {{ "buffer": 0, "byteOffset": 36, "byteLength": 8 }},
                {{ "buffer": 0, "byteOffset": 44, "byteLength": 24 }}],
            "accessors": [
                {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }},
                {{ "bufferView": 1, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0], "max": [1] }},
                {{ "bufferView": 2, "componentType": 5126, "count": 2, "type": "VEC3" }}] }}"#,
            clip("idle"),
            clip("walk")
        ),
    );
    write(
        "scenes/main.scene.json",
        r#"{ "version": 1, "entities": [ { "id": 1, "name": "Hero", "components": {
            "transform": {}, "mesh": { "model": "assets/models/hero.gltf" }, "animation": { "clip": "idle" } } } ] }"#,
    );
    write(
        "scripts/hero.ts",
        r#"export function onUpdate(state: { was?: string }) {
            const hero = engine.find("Hero")!;
            const now = engine.get(hero, "animation")!;
            const clip = engine.input("move_x") !== 0 ? "walk" : "idle";
            if (state.was !== clip) engine.log(`${clip} from ${(now.time ?? 0) > 0}`);
            state.was = clip;
            engine.set(hero, "animation", { ...now, clip });
        }"#,
    );
    let run = || {
        let mut h = host(&[]);
        load(&mut h, &root);
        let mut seen = Vec::new();
        for (value, frames) in [(0.0, 30), (1.0, 7), (0.0, 5), (1.0, 40)] {
            h.send(Command::Input { action: "move_x".into(), value }).unwrap();
            h.send(Command::Step { frames }).unwrap();
            loop {
                match raw(&mut h) {
                    Event::Log { text } => seen.push(text),
                    Event::State { frame, hash, .. } => {
                        seen.push(format!("{frame} {hash}"));
                        break;
                    }
                    _ => {}
                }
            }
        }
        h.quit();
        seen
    };
    let first = run();
    let told: Vec<&String> =
        first.iter().filter(|l| !l.starts_with(|c: char| c.is_ascii_digit())).collect();
    assert_eq!(told, ["idle from false", "walk from true", "idle from true", "walk from true"]);
    let hashes: std::collections::HashSet<_> = first.iter().collect();
    assert!(hashes.len() > 6, "each stretch leaves another state: {first:?}");
    assert_eq!(first, run());
    std::fs::remove_dir_all(root).ok();
}
