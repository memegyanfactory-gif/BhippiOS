//! The editor in the real player: scene tree, HUD, placing, prefabs and
//! their shared history (engine plan G4.5–G4.9; acceptance G4-D3, D5, D6,
//! D7, D9 and D10, engine parts).
#![cfg(windows)]

use bhippi_engine::control::{
    Command, EditorState, Event, Mode, PrefabStep, Query, TreeRow, Widget, WidgetRow,
};
use bhippi_engine::frames::{FrameReader, SharedFrame};
use bhippi_engine::inspect::{Change, Details};
use bhippi_engine::world::{EngineError, StableId, Transform, World};
use bhippi_game::{PlayerHost, PlayerOptions};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);
const SCENE: &str = "scenes/main.scene.json";
const HUD: &str = "ui/hud.ui.json";

/// A project with the player open on it, and the last of all it said.
struct Editor {
    root: PathBuf,
    h: PlayerHost,
    frames: FrameReader,
    state: EditorState,
    selected: Option<StableId>,
    undo: (bool, bool),
}

impl Editor {
    fn new(tag: &str, dimension: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("bhippi-edit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = json!({ "version": 1, "name": "Box", "dimension": dimension,
            "start_scene": SCENE, "targets": ["windows"], "engine": "0.1.21" });
        let write = |path: &str, text: &str| {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write("game.json", &game.to_string());
        files.iter().for_each(|(p, t)| write(p, t));
        let (h, frames) = Self::open(&root, tag);
        let mut e = Self {
            root,
            h,
            frames,
            state: Default::default(),
            selected: None,
            undo: (false, false),
        };
        e.frame();
        e
    }

    fn open(root: &std::path::Path, tag: &str) -> (PlayerHost, FrameReader) {
        static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("Local\\g4e-{tag}-{run}-{}", std::process::id());
        let mut options = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Editor);
        options.extra = vec!["--frames".into(), name.clone()];
        let mut h = PlayerHost::spawn(options).unwrap();
        h.send(Command::Resize { width: 160, height: 120 }).unwrap();
        h.send(Command::Load { project: root.to_path_buf(), seed: None }).unwrap();
        loop {
            match h.recv(WAIT).expect("an event in time") {
                Event::Loaded { .. } => break,
                Event::Error { error } => panic!("{error:?}"),
                _ => {}
            }
        }
        (h, FrameReader::open(&name, 3840, 2160).unwrap())
    }

    /// Closes the player and opens the project anew.
    fn reopen(&mut self, tag: &str) {
        let (h, frames) = Self::open(&self.root, tag);
        std::mem::replace(&mut self.h, h).quit();
        self.frames = frames;
        (self.state, self.selected, self.undo) = Default::default();
        self.frame();
    }

    fn note(&mut self, e: &Event) {
        match e {
            Event::EditorState { state } => self.state = *state.clone(),
            Event::SceneSelection { gizmo, can_undo, can_redo } => {
                self.selected = gizmo.map(|g| g.id);
                self.undo = (*can_undo, *can_redo);
            }
            _ => {}
        }
    }

    /// The next picture.
    fn frame(&mut self) -> SharedFrame {
        let start = Instant::now();
        loop {
            if let Some(f) = self.frames.read() {
                return f;
            }
            assert!(start.elapsed() < WAIT, "no picture");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Sends a command and collects what it caused. Two barriers: pictures
    /// are drawn between commands.
    fn send(&mut self, command: Command) -> Vec<Event> {
        self.h.send(command).unwrap();
        let mut out = Vec::new();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(40));
            self.h.send(Command::Query { what: Query::State }).unwrap();
            loop {
                let e = self.h.recv(WAIT).expect("an event in time");
                if matches!(e, Event::State { .. }) {
                    break;
                }
                self.note(&e);
                out.push(e);
            }
        }
        out
    }

    /// Sends a command that must work.
    fn ok(&mut self, command: Command) -> Vec<Event> {
        let out = self.send(command.clone());
        let bad = out.iter().find(|e| matches!(e, Event::Error { .. }));
        assert!(bad.is_none(), "{command:?}: {bad:?}");
        out
    }

    /// Sends a command that must be refused.
    fn refused(&mut self, command: Command) -> EngineError {
        let out = self.send(command.clone());
        out.into_iter()
            .find_map(|e| if let Event::Error { error } = e { Some(error) } else { None })
            .unwrap_or_else(|| panic!("{command:?} was accepted"))
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap()
    }

    fn json(&self, path: &str) -> Value {
        serde_json::from_str(&self.read(path)).unwrap()
    }

    fn has(&self, path: &str) -> bool {
        self.root.join(path).exists()
    }

    /// Every file of the project with its bytes, to see that nothing changed.
    fn all(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut out, mut stack) = (Vec::new(), vec![self.root.clone()]);
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                if e.path().is_dir() {
                    stack.push(e.path());
                } else {
                    out.push((e.path(), std::fs::read(e.path()).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    fn tree(&mut self) -> (Vec<TreeRow>, Vec<WidgetRow>) {
        let out = self.ok(Command::SceneTree);
        out.into_iter()
            .find_map(|e| match e {
                Event::SceneTree { rows, widgets } => Some((rows, widgets)),
                _ => None,
            })
            .expect("a tree")
    }

    fn details(&mut self, id: StableId) -> Details {
        let out = self.ok(Command::SceneInspect { id });
        let found = out.into_iter().find_map(|e| match e {
            Event::SceneDetails { details } => details,
            _ => None,
        });
        *found.expect("details")
    }

    fn field(&mut self, id: StableId, component: &str, path: &str) -> Value {
        let d = self.details(id);
        let part = d.parts.iter().find(|p| p.component == component).expect("the component");
        part.fields.iter().find(|f| f.path == path).expect("the field").value.clone()
    }

    fn set(&self, id: StableId, component: &str, path: &str, value: Value) -> Command {
        Command::SceneFields { id, component: component.into(), changes: vec![change(path, value)] }
    }

    fn select(&mut self, id: u64) {
        self.ok(Command::SceneSelect { id: Some(StableId(id)), widget: None });
        assert_eq!(self.selected, Some(StableId(id)));
    }

    fn widget(&self) -> Widget {
        self.state.widget.clone().expect("a selected widget")
    }

    fn pick(&mut self, pixel: [u32; 2]) {
        // The sequence of the newest picture.
        self.ok(Command::SceneSelect { id: None, widget: None });
        while self.frames.read().is_some() {}
        self.ok(Command::Resize { width: 162, height: 120 });
        self.frame();
        self.ok(Command::Resize { width: 160, height: 120 });
        let sequence = self.frame().sequence;
        self.ok(Command::ScenePick { sequence, pixel: Some(pixel) });
    }

    fn undo(&mut self) -> Vec<Event> {
        self.ok(Command::SceneHistory { redo: false })
    }

    fn redo(&mut self) -> Vec<Event> {
        self.ok(Command::SceneHistory { redo: true })
    }

    /// The saved scene as the engine loads it.
    fn saved(&self) -> World {
        let read = bhippi_engine::files::prefab::from_project(&self.root);
        let text = self.read(SCENE);
        bhippi_engine::files::prefab::load(&text, &bhippi_engine::registry(), SCENE, &read).unwrap()
    }

    fn problems(&self) -> Vec<EngineError> {
        let migrations = bhippi_engine::files::Migrations::new();
        let registry = bhippi_engine::registry();
        bhippi_engine::files::validate_project(&self.root, &registry, &migrations).errors
    }

    fn end(self) {
        self.h.quit();
        std::fs::remove_dir_all(self.root).unwrap();
    }
}

fn change(path: &str, value: Value) -> Change {
    Change { path: path.into(), value: Some(value) }
}

fn hud(id: &str, changes: &[(&str, Value)], commit: bool) -> Command {
    let changes = changes.iter().map(|(p, v)| change(p, v.clone())).collect();
    Command::HudFields { id: id.into(), changes, commit }
}

fn obj(size: u32) -> String {
    format!("v 0 0 0\nv {size} 0 0\nv 0 {size} 0\nf 1 2 3\n")
}

fn ids(doc: &Value) -> Vec<u64> {
    doc["entities"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect()
}

/// Acceptance G4-D5, and G4-D3 for duplicate and delete.
#[test]
fn tree_selects_duplicates_and_deletes_a_subtree() {
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Tower","components":{"transform":{}}},
      {"id":2,"parent":1,"name":"Body","components":{"mesh":{"primitive":"cube"}}},
      {"id":4,"parent":2,"name":"Top-2","components":{"transform":{"translation":[0,1,0]}}},
      {"id":9,"name":"Goal","components":{"transform":{"translation":[9,0,0]}}}
    ] }"#;
    let script = "export function find() { return engine.find(\"Goal\"); }\n";
    let files = [(SCENE, scene), ("scripts/goal.ts", script)];
    let mut e = Editor::new("tree", "3d", &files);
    let (rows, widgets) = e.tree();
    let shape: Vec<_> = rows.iter().map(|r| (r.id.0, r.depth, r.name.as_str())).collect();
    assert_eq!(shape, [(1, 0, "Tower"), (2, 1, "Body"), (4, 2, "Top-2"), (9, 0, "Goal")]);
    assert_eq!(rows[1].kind, "mesh");
    assert!(widgets.is_empty());

    // The same ID from the picture, the tree and the inspector.
    e.pick([80, 60]);
    assert_eq!(e.selected, Some(StableId(2)));
    assert_eq!(e.details(StableId(2)).id, StableId(2));
    e.select(1);

    e.ok(Command::SceneDuplicate { id: StableId(1) });
    let doc = e.json(SCENE);
    assert_eq!(ids(&doc), [1, 2, 4, 10, 11, 12, 9]);
    let copy = |i: usize| (&doc["entities"][i]["name"], &doc["entities"][i]["parent"]);
    assert_eq!(copy(3), (&json!("Tower-2"), &Value::Null));
    assert_eq!(copy(4), (&json!("Body-2"), &json!(10)));
    assert_eq!(copy(5), (&json!("Top-3"), &json!(11)));
    assert_eq!(e.selected, Some(StableId(10)), "the copy is selected");
    e.saved();
    let duplicated = e.read(SCENE);

    e.ok(Command::SceneDelete { id: StableId(10) });
    assert_eq!(e.json(SCENE), serde_json::from_str::<Value>(scene).unwrap());
    assert_eq!(e.selected, None);
    // One gesture, one undo, with its selection.
    e.undo();
    assert_eq!(e.read(SCENE), duplicated);
    assert_eq!(e.selected, Some(StableId(10)));
    e.undo();
    assert_eq!(e.read(SCENE), scene, "back to the byte");
    assert_eq!(e.selected, Some(StableId(1)));
    e.redo();
    assert_eq!(e.read(SCENE), duplicated);
    e.undo();

    // A script needs the goal: it stays.
    let error = e.refused(Command::SceneDelete { id: StableId(9) });
    assert!(error.message.contains("scripts/goal.ts"), "{error:?}");
    assert_eq!(e.read(SCENE), scene);

    // A newer file on disk is never overwritten, and redo waits for it.
    let newer = scene.replace("Tower", "Castle");
    std::fs::write(e.root.join(SCENE), &newer).unwrap();
    assert_eq!(e.refused(Command::SceneHistory { redo: true }).code, "scene_edit");
    assert_eq!(e.read(SCENE), newer);
    std::fs::write(e.root.join(SCENE), scene).unwrap();
    e.redo();
    assert_eq!(e.read(SCENE), duplicated);
    e.end();
}

/// A copied camera follows the copy; one that stays keeps its target.
#[test]
fn cameras_keep_what_they_follow() {
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Level","components":{"transform":{}}},
      {"id":2,"parent":1,"name":"Hero","components":{"transform":{}}},
      {"id":3,"parent":1,"name":"Eye","components":{"camera-2d":{"follow":"Hero"}}}
    ] }"#;
    let mut e = Editor::new("follow", "2d", &[(SCENE, scene)]);
    let error = e.refused(Command::SceneDelete { id: StableId(2) });
    assert!(error.message.contains("Eye"), "{error:?}");
    assert_eq!(e.read(SCENE), scene);
    e.ok(Command::SceneDuplicate { id: StableId(1) });
    let doc = e.json(SCENE);
    assert_eq!(doc["entities"][5]["components"]["camera-2d"]["follow"], "Hero-2");
    assert_eq!(doc["entities"][2]["components"]["camera-2d"]["follow"], "Hero");
    e.end();
}

/// Acceptance G4-D6, and G4-D3 for the HUD.
#[test]
fn hud_edits_while_paused_stay_and_the_game_does_not() {
    let scene = r#"{ "version": 1, "entities": [ {"id":1,"name":"Box","components":{
      "transform":{"translation":[0,50,0]},"mesh":{"primitive":"cube"},
      "rigid-body":{},"collider":{"shape":{"type":"box","half_extents":[0.5,0.5,0.5]}}}} ] }"#;
    let source = r#"{ "version": 1, "root": { "id": "root", "kind": "panel", "anchor": "stretch", "children": [
      { "id": "score", "kind": "text", "anchor": "top-left", "offset": [8, 8], "size": [60, 20], "text": "Score" },
      { "id": "go", "kind": "button", "anchor": "bottom-right", "offset": [8, 8], "size": [40, 20], "text": "Go" } ] } }"#;
    let mut e = Editor::new("hud", "3d", &[(SCENE, scene), (HUD, source)]);
    let before = e.read(SCENE);
    assert_eq!(e.tree().1.len(), 3);
    e.ok(Command::Step { frames: 20 });

    e.pick([20, 15]);
    let w = e.widget();
    assert_eq!(
        (w.id.as_str(), w.rect, w.parent),
        ("score", [8., 8., 60., 20.], [0., 0., 160., 120.])
    );
    // Shown while dragging, saved at the end.
    e.ok(hud("score", &[("/offset", json!([30, 20]))], false));
    assert_eq!(e.widget().rect, [30., 20., 60., 20.]);
    assert_eq!(e.read(HUD), source);
    e.ok(hud("score", &[], false));
    assert_eq!(e.widget().rect, [8., 8., 60., 20.]);
    e.ok(hud("score", &[("/offset", json!([12, 10])), ("/size", json!([80, 24]))], true));
    e.ok(hud("score", &[("/text", json!("Points"))], true));
    // A new anchor leaves it where it is.
    e.ok(hud("score", &[("/anchor", json!("bottom-right"))], true));
    let w = e.widget();
    assert_eq!((w.rect, w.offset), ([12., 10., 80., 24.], [68., 86.]));
    assert_eq!(w.text.as_deref(), Some("Points"));
    let error = e.refused(hud("score", &[("/size", json!([-5, 10]))], true));
    assert_eq!((error.code.as_str(), error.location.as_str()), ("scene_field", "0/widget/size"));
    assert_eq!(e.read(SCENE), before, "simulated places are not saved");

    // A phone held upright: the anchor holds.
    e.ok(Command::Resize { width: 120, height: 200 });
    assert_eq!(e.widget().rect, [120. - 68. - 80., 200. - 86. - 24., 80., 24.]);
    e.ok(Command::Resize { width: 160, height: 120 });
    e.ok(Command::Stop);
    let y = e.field(StableId(1), "transform", "/translation")[1].as_f64().unwrap();
    assert_eq!(y, 50.0, "the simulation is reset");
    let edited = e.read(HUD);
    for _ in 0..3 {
        e.undo();
    }
    assert_eq!(e.read(HUD), source);
    assert!(!e.undo.0);
    for _ in 0..3 {
        e.redo();
    }
    assert_eq!(e.read(HUD), edited);
    e.reopen("hud");
    e.ok(Command::SceneSelect { id: None, widget: Some("score".into()) });
    let w = e.widget();
    assert_eq!((w.rect, w.text.as_deref()), ([12., 10., 80., 24.], Some("Points")));
    assert_eq!(e.problems(), []);
    e.end();
}

/// Acceptance G4-D7 (engine part) and G4-D3 for placing.
#[test]
fn placing_lands_where_the_preview_was_and_undoes_the_import() {
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Eye","components":{"transform":{"translation":[0,0,5]},"camera":{}}},
      {"id":2,"name":"Wall","components":{"transform":{"scale":[4,4,1]},"mesh":{"primitive":"cube"}}}
    ] }"#;
    let mut e = Editor::new("place", "3d", &[(SCENE, scene), ("docs/credits.md", "# Credits\n")]);
    // The front of the wall, half a unit this side of its middle.
    let out = e.ok(Command::PlacePreview { pixel: Some([80, 60]) });
    let point = |out: &[Event]| {
        out.iter().rev().find_map(|e| match e {
            Event::PlacePoint { position, at } => Some((*position, *at)),
            _ => None,
        })
    };
    let (position, at) = point(&out).expect("a place");
    let position = position.expect("on the wall");
    assert!((position[2] - 0.5).abs() < 0.01, "{position:?}");
    assert!((at[0] - 0.5).abs() < 0.01 && (at[1] - 0.5).abs() < 0.01, "{at:?}");
    // The same picture answers the next move.
    while e.frames.read().is_some() {}
    let moved = point(&e.ok(Command::PlacePreview { pixel: Some([90, 60]) })).unwrap();
    assert!(moved.0.unwrap()[0] > position[0]);
    assert!(e.frames.read().is_none(), "no new picture for a pointer move");
    e.ok(Command::PlacePreview { pixel: None });

    // An import, as the host does it, then the placing.
    let before = e.all();
    let import = |e: &Editor| {
        std::fs::create_dir_all(e.root.join("assets/models")).unwrap();
        std::fs::write(e.root.join("assets/models/crate.obj"), obj(1)).unwrap();
        std::fs::write(e.root.join("docs/credits.md"), "# Credits\n\n- crate\n").unwrap();
    };
    let written = vec![
        ("assets/models/crate.obj".to_string(), None),
        ("docs/credits.md".to_string(), Some("# Credits\n".to_string())),
    ];
    let place = |file: &str, written: &Vec<(String, Option<String>)>| Command::ScenePlace {
        file: file.into(),
        position,
        written: written.clone(),
    };
    import(&e);
    e.ok(place("assets/models/crate.obj", &written));
    let doc = e.json(SCENE);
    let made = &doc["entities"][2];
    assert_eq!((&made["id"], &made["name"]), (&json!(3), &json!("crate")));
    let id = StableId(3);
    let world = e.saved();
    let t = world.get::<Transform>(world.entity(id).unwrap()).unwrap();
    assert_eq!(t.translation, position, "where the preview was");
    assert_eq!(e.selected, Some(id));
    assert_eq!(e.problems(), []);
    let after = e.all();
    e.undo();
    assert_eq!(e.all(), before, "the import is undone with it");
    e.redo();
    assert_eq!(e.all(), after);
    // A second one needs no import.
    e.ok(place("assets/models/crate.obj", &vec![]));
    assert_eq!(e.json(SCENE)["entities"][3]["name"], "crate-2");
    e.undo();
    e.undo();

    // What cannot stand here leaves nothing behind.
    import(&e);
    std::fs::write(e.root.join("assets/models/crate.txt"), "no model").unwrap();
    let mut odd = written.clone();
    odd.push(("assets/models/crate.txt".to_string(), None));
    e.refused(place("assets/models/crate.txt", &odd));
    e.refused(place("../outside.obj", &vec![]));
    e.refused(place("assets/models/gone.obj", &vec![]));
    assert_eq!(e.all(), before);
    e.end();
}

#[test]
fn placing_in_a_flat_scene_uses_its_plane() {
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Eye","components":{"transform":{"translation":[3,2,10]},"camera-2d":{}}} ] }"#;
    let mut e = Editor::new("place2", "2d", &[(SCENE, scene)]);
    let png = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../bhippi-game/library/base-human-male.png"
    ))
    .unwrap();
    std::fs::create_dir_all(e.root.join("assets/images")).unwrap();
    std::fs::write(e.root.join("assets/images/coin.png"), png).unwrap();
    std::fs::write(e.root.join("assets/images/coin.obj"), obj(1)).unwrap();
    let out = e.ok(Command::PlacePreview { pixel: Some([80, 60]) });
    let position = out.iter().find_map(|e| match e {
        Event::PlacePoint { position, .. } => *position,
        _ => None,
    });
    let position = position.expect("the plane is everywhere");
    assert!((position[0] - 3.0).abs() < 0.1 && (position[1] - 2.0).abs() < 0.1, "{position:?}");
    assert_eq!(position[2], 0.0);
    let place = |file: &str| Command::ScenePlace { file: file.into(), position, written: vec![] };
    e.refused(place("assets/images/coin.obj"));
    e.ok(place("assets/images/coin.png"));
    let made = e.json(SCENE)["entities"][1].clone();
    assert_eq!(made["components"]["sprite"]["image"], "assets/images/coin.png");
    e.end();
}

/// Acceptance G4-D9, and G4-D3 for prefabs.
#[test]
fn prefab_edits_reach_every_instance_and_own_edits_stay_local() {
    let lamp = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Lamp","components":{"transform":{},"mesh":{"primitive":"cube"}}},
      {"id":2,"parent":1,"name":"Bulb","components":{"transform":{"translation":[0,1,0]},"light":{"intensity":5}}}
    ] }"#;
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Left","prefab":"prefabs/lamp.prefab.json","components":{"transform":{"translation":[-2,0,0]}}},
      {"id":2,"name":"Right","prefab":"prefabs/lamp.prefab.json","components":{"transform":{"translation":[2,0,0]}}}
    ] }"#;
    const LAMP: &str = "prefabs/lamp.prefab.json";
    let mut e = Editor::new("prefab", "3d", &[(SCENE, scene), (LAMP, lamp)]);
    let (rows, _) = e.tree();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].prefab.as_deref(), Some(LAMP));
    assert!(rows[1].inherited && rows[3].inherited);
    let (left, right) = (rows[1].id, rows[3].id);
    let root = StableId(1);

    // An instance's own value stays in the scene.
    let own = e.set(left, "light", "/intensity", json!(9.0));
    e.ok(own);
    assert_eq!(e.read(LAMP), lamp);
    assert_eq!(e.field(left, "light", "/intensity"), json!(9.0));
    assert_eq!(e.field(right, "light", "/intensity"), json!(5.0));
    assert_eq!(e.json(SCENE)["entities"][0]["overrides"]["2"], json!({"light":{"intensity":9.0}}));
    e.refused(Command::SceneDelete { id: left });

    // The shared source, cancelled: nothing is written.
    let before = e.all();
    e.select(1);
    assert_eq!(e.state.prefab.as_deref(), Some(LAMP));
    let step = |step| Command::ScenePrefab { step };
    e.ok(step(PrefabStep::Open { id: root }));
    let scope = e.state.scope.clone().expect("the scope shows");
    assert_eq!((scope.path.as_str(), scope.instances, scope.changed), (LAMP, 2, false));
    let shared = e.set(right, "light", "/intensity", json!(7.0));
    let sphere = e.set(root, "mesh", "/primitive", json!("sphere"));
    e.ok(shared.clone());
    assert!(e.state.scope.as_ref().unwrap().changed);
    assert_eq!(e.field(right, "light", "/intensity"), json!(7.0), "previewed");
    assert_eq!(e.field(left, "light", "/intensity"), json!(9.0), "its own value stays");
    e.ok(sphere.clone());
    assert_eq!(e.field(StableId(2), "mesh", "/primitive"), "sphere");
    e.undo();
    assert_eq!(e.field(StableId(2), "mesh", "/primitive"), "cube");
    e.refused(Command::Play);
    let place = e.set(root, "transform", "/translation", json!([0, 0, 0]));
    e.refused(place);
    e.ok(step(PrefabStep::Cancel));
    assert_eq!(e.state.scope, None);
    assert_eq!(e.all(), before);
    assert_eq!(e.field(right, "light", "/intensity"), json!(5.0));

    // Applied: one step for both instances.
    e.ok(step(PrefabStep::Open { id: root }));
    e.ok(shared);
    e.ok(sphere);
    e.ok(Command::SceneDuplicate { id: right });
    assert_eq!(e.tree().0.len(), 6, "the copy is in both");
    e.ok(step(PrefabStep::Apply));
    let saved = e.json(LAMP);
    assert_eq!(saved["entities"][1]["components"]["light"]["intensity"], json!(7.0));
    assert_eq!(ids(&saved), [1, 2, 3]);
    let applied = e.read(LAMP);
    e.undo();
    assert_eq!(e.read(LAMP), lamp);
    assert_eq!(e.field(right, "light", "/intensity"), json!(5.0));
    e.redo();
    assert_eq!(e.read(LAMP), applied);

    e.reopen("prefab");
    assert_eq!(e.field(left, "light", "/intensity"), json!(9.0));
    assert_eq!(e.field(right, "light", "/intensity"), json!(7.0));
    assert_eq!(e.field(root, "mesh", "/primitive"), "sphere");
    assert_eq!(e.problems(), []);
    e.end();
}

/// Acceptance G4-D10 (engine part): a label, a platform and a mesh, then
/// the validator and a run.
#[test]
fn an_edited_game_validates_and_plays() {
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Eye","components":{"transform":{"translation":[0,0,5]},"camera":{}}},
      {"id":2,"name":"Platform","components":{"transform":{},"mesh":{"model":"assets/models/plate.obj"}}}
    ] }"#;
    let label = r#"{ "version": 1, "root": { "id": "label", "kind": "text", "text": "Hi" } }"#;
    let (plate, crate_) = (obj(1), obj(2));
    let files = [
        (SCENE, scene),
        (HUD, label),
        ("assets/models/plate.obj", &plate),
        ("assets/models/plate.model.txt", "box 1 1 1\n"),
        ("assets/models/crate.obj", &crate_),
    ];
    let mut e = Editor::new("whole", "3d", &files);
    let id = StableId(2);
    let before = e.all();
    e.ok(hud("label", &[("/text", json!("Hello"))], true));
    e.select(2);
    let to = Transform { translation: [1., 0., 0.], ..Default::default() };
    let original = Transform::default();
    e.ok(Command::SceneTransform { id, original, value: Some(to), commit: true });
    let swap = e.set(id, "mesh", "/model", json!("assets/models/crate.obj"));
    let out = e.ok(swap);
    let unused = out.iter().find_map(|e| match e {
        Event::Unused { files } => Some(files.clone()),
        _ => None,
    });
    assert_eq!(unused.as_deref(), Some(&["assets/models/plate.obj".to_string()][..]));
    let used = vec!["assets/models/crate.obj".to_string()];
    e.refused(Command::RemoveUnused { files: used });
    e.ok(Command::RemoveUnused { files: unused.unwrap() });
    assert!(!e.has("assets/models/plate.obj") && !e.has("assets/models/plate.model.txt"));
    assert_eq!(e.problems(), [], "the validator has nothing to say");
    e.reopen("whole");
    assert_eq!(e.field(id, "mesh", "/model"), "assets/models/crate.obj");
    e.ok(Command::Step { frames: 5 });
    e.ok(Command::Stop);
    assert_eq!(e.problems(), []);
    assert_ne!(e.all(), before);
    e.end();
}

/// G4-D11: a stopped editor draws once for a change, then nothing, with and
/// without a selection.
#[test]
fn a_stopped_editor_draws_nothing_while_nothing_changes() {
    let scene = r#"{ "version": 1, "entities": [
        { "id": 1, "name": "camera", "components": { "camera": {}, "transform": { "translation": [0, 1, 5] } } },
        { "id": 2, "name": "box", "components": { "transform": {}, "mesh": {} } }
    ] }"#;
    let mut e = Editor::new("idle", "3d", &[(SCENE, scene)]);
    for id in [None, Some(StableId(2))] {
        e.ok(Command::SceneSelect { id, widget: None });
        while e.frames.read().is_some() {}
        std::thread::sleep(Duration::from_millis(1500));
        assert!(e.frames.read().is_none(), "a picture without a change, {id:?}");
        assert!(e.h.recv(Duration::ZERO).is_none(), "an event without a change, {id:?}");
    }
    e.end();
}

/// G4.11: what an agent writes while the game is open shows at once when
/// stopped, with undo and the selection kept; the editor's own edits do not
/// count, and files that do not load leave the last good scene.
#[test]
fn files_changed_by_someone_else_are_read_again() {
    let scene = r#"{ "version": 1, "entities": [
        { "id": 1, "name": "camera", "components": { "camera": {}, "transform": { "translation": [0, 1, 5] } } },
        { "id": 2, "name": "box", "components": { "transform": {}, "mesh": {} } }
    ] }"#;
    let mut e = Editor::new("refresh", "3d", &[(SCENE, scene)]);
    let loads =
        |events: &[Event]| events.iter().filter(|e| matches!(e, Event::Loaded { .. })).count();
    e.select(2);
    e.ok(e.set(StableId(2), "transform", "/translation", json!([1, 0, 0])));
    assert_eq!(loads(&e.ok(Command::Refresh)), 0, "its own edit is no news");

    let text = e.read(SCENE);
    let more = text.replacen("\"box\"", "\"crate\"", 1);
    assert_ne!(text, more);
    std::fs::write(e.root.join(SCENE), &more).unwrap();
    assert_eq!(loads(&e.ok(Command::Refresh)), 1);
    assert!(e.tree().0.iter().any(|r| r.name == "crate"));
    assert_eq!(e.selected, Some(StableId(2)), "still selected");
    assert_eq!(e.undo, (true, false), "undo is kept");
    assert_eq!(loads(&e.ok(Command::Refresh)), 0);

    std::fs::write(e.root.join(SCENE), "{ half").unwrap();
    let why = e.refused(Command::Refresh);
    assert!(why.message.starts_with("The changed files do not load"), "{why:?}");
    assert!(e.tree().0.iter().any(|r| r.name == "crate"), "the last good scene stays");
    e.ok(Command::Refresh);

    // A running game is left alone until it stops.
    std::fs::write(e.root.join(SCENE), &text).unwrap();
    e.ok(Command::Step { frames: 1 });
    assert_eq!(loads(&e.ok(Command::Refresh)), 0);
    assert_eq!(loads(&e.ok(Command::Stop)), 1);
    assert!(e.tree().0.iter().any(|r| r.name == "box"));
    e.ok(Command::SceneHistory { redo: false });
    assert_eq!(e.json(SCENE)["entities"][1]["components"]["transform"], json!({}));
    e.end();
}
