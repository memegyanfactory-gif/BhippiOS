//! The editor in the real player: scene tree, HUD, placing, prefabs and
//! their shared history (engine plan G4.5–G4.9; acceptance G4-D3, D5, D6,
//! D7, D9 and D10, engine parts).
#![cfg(windows)]

use bhippi_engine::control::{
    Command, Create, DragPhase, EditorState, Event, Gizmo, Mode, PrefabStep, Query, SelectMode,
    Shading, Snap, TreeRow, ViewCamera, ViewKind, ViewState, Widget, WidgetRow,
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
    others: Vec<StableId>,
    gizmo: Option<Gizmo>,
    cameras: Vec<ViewCamera>,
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
            others: Vec::new(),
            gizmo: None,
            cameras: Vec::new(),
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
            Event::Views { views } => self.cameras = views.clone(),
            Event::SceneSelection { gizmo, can_undo, can_redo, others, .. } => {
                self.others = others.clone();
                self.gizmo = *gizmo;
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
        self.ok(Command::SceneSelect {
            id: Some(StableId(id)),
            widget: None,
            ids: vec![],
            mode: Default::default(),
        });
        assert_eq!(self.selected, Some(StableId(id)));
    }

    fn widget(&self) -> Widget {
        self.state.widget.clone().expect("a selected widget")
    }

    fn pick(&mut self, pixel: [u32; 2]) {
        // The sequence of the newest picture.
        self.ok(Command::SceneSelect {
            id: None,
            widget: None,
            ids: vec![],
            mode: Default::default(),
        });
        while self.frames.read().is_some() {}
        self.ok(Command::Resize { width: 162, height: 120 });
        self.frame();
        self.ok(Command::Resize { width: 160, height: 120 });
        let sequence = self.frame().sequence;
        self.ok(Command::ScenePick { sequence, pixel: Some(pixel), mode: Default::default() });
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
    e.ok(Command::SceneSelect {
        id: None,
        widget: Some("score".into()),
        ids: vec![],
        mode: Default::default(),
    });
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

/// G3.55b: a material of the library is laid on an object by hand, on all of
/// it or on one part, and each is one step that undo takes back whole.
#[test]
fn a_material_is_laid_on_an_object_and_undone() {
    let post = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Post","components":{"transform":{},"mesh":{"primitive":"cube"},
        "looks":{"parts":[{"look":"oak-oiled"}]}}}
    ] }"#;
    let scene = r#"{ "version": 1, "entities": [
      {"id":1,"name":"Box","components":{"transform":{},"mesh":{"primitive":"cube"}}},
      {"id":2,"name":"Lamp","components":{"transform":{"translation":[0,3,0]},"light":{}}},
      {"id":3,"name":"Post","prefab":"prefabs/post.prefab.json","components":{"transform":{"translation":[2,0,0]}}}
    ] }"#;
    let mut e = Editor::new("lay", "3d", &[(SCENE, scene), ("prefabs/post.prefab.json", post)]);
    let before = e.all();
    let lay = |id: u64, part: Option<&str>, look: Option<&str>| Command::SceneLay {
        id: StableId(id),
        part: part.map(str::to_string),
        look: look.map(str::to_string),
    };
    let on = |e: &Editor, at: usize| e.json(SCENE)["entities"][at]["components"]["looks"].clone();
    e.ok(lay(1, None, Some("gold-polished")));
    assert_eq!(on(&e, 0), json!({ "parts": [{ "look": "gold-polished" }] }));
    e.ok(lay(1, Some("lid"), Some("steel-brushed")));
    e.ok(lay(1, Some("lid"), Some("copper-polished")));
    let both = json!({ "parts": [
        { "look": "gold-polished" }, { "part": "lid", "look": "copper-polished" } ] });
    assert_eq!(on(&e, 0), both, "the newest one is on the part");
    e.ok(lay(1, None, Some("steel-brushed")));
    assert_eq!(on(&e, 0), json!({ "parts": [{ "look": "steel-brushed" }] }), "all of it is all");
    e.undo();
    assert_eq!(on(&e, 0), both);
    e.ok(lay(1, Some("lid"), None));
    e.ok(lay(1, None, None));
    assert_eq!(on(&e, 0), Value::Null, "nothing is left behind");
    // A copy of a prefab has its own; the prefab keeps what it had.
    e.ok(lay(3, None, Some("gold-polished")));
    assert_eq!(on(&e, 2), json!({ "parts": [{ "look": "gold-polished" }] }));
    e.ok(lay(3, None, None));
    assert_eq!(on(&e, 2), json!({ "parts": [] }), "bare, where the prefab has one");
    assert_eq!(e.read("prefabs/post.prefab.json"), post);
    // A lamp has no shape.
    let why = e.refused(lay(2, None, Some("gold-polished")));
    assert!(why.message.contains("no shape"), "{why:?}");
    for _ in 0..7 {
        e.undo();
    }
    assert!(!e.undo.0, "no step is left");
    assert_eq!(e.all(), before);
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
        e.ok(Command::SceneSelect { id, widget: None, ids: vec![], mode: Default::default() });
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

/// The models of a world come one after the other while it is shown: that is
/// no reason to read all of the project again. A change of one is, and so is
/// one of the world's own file.
#[test]
fn a_world_takes_in_its_models_without_a_new_start() {
    let scene = r#"{ "version": 1, "entities": [
        { "id": 1, "name": "camera", "components": { "camera": {}, "transform": { "translation": [0, 1, 5] } } },
        { "id": 2, "name": "world", "components": { "landscape": { "file": "world/town.json" } } }
    ] }"#;
    let town = r#"{"size":[100,100],"ground":{"step":50},"sets":[{"id":"stone","at":[[0,0,0]]}]}"#;
    let mut e = Editor::new("arrive", "3d", &[(SCENE, scene), ("world/town.json", town)]);
    let loads =
        |events: &[Event]| events.iter().filter(|e| matches!(e, Event::Loaded { .. })).count();
    // One that stands nowhere, so that nobody reads it.
    let model = e.root.join("assets/pieces/oak.glb");
    std::fs::create_dir_all(model.parent().unwrap()).unwrap();
    std::fs::write(&model, "a model").unwrap();
    std::fs::write(e.root.join("world/fir.missing.txt"), "fir: no such piece").unwrap();
    assert_eq!(loads(&e.ok(Command::Refresh)), 0, "it came by itself");
    std::fs::write(&model, "another model").unwrap();
    assert_eq!(loads(&e.ok(Command::Refresh)), 1, "somebody changed it");
    std::fs::write(e.root.join("world/town.json"), town.replace("50", "25")).unwrap();
    assert_eq!(loads(&e.ok(Command::Refresh)), 1, "the world is another one");
    e.end();
}

/// Another scene of the project opens in the editor, is the one saved, stays
/// open when files change, and Load goes back to the start scene. A folder
/// the game does not know is no reason not to open it.
#[test]
fn another_scene_opens_and_is_the_one_edited() {
    let scene = |name: &str| {
        format!(
            r#"{{ "version": 1, "entities": [
            {{ "id": 1, "name": "camera", "components": {{ "camera": {{}}, "transform": {{ "translation": [0, 1, 5] }} }} }},
            {{ "id": 2, "name": "{name}", "components": {{ "transform": {{}}, "mesh": {{}} }} }}
        ] }}"#
        )
    };
    const CAVE: &str = "scenes/cave.scene.json";
    let (main, cave) = (scene("box"), scene("rock"));
    let files = [(SCENE, main.as_str()), (CAVE, cave.as_str()), ("tools/build.py", "x")];
    let mut e = Editor::new("scenes", "3d", &files);
    let named = |e: &mut Editor, name: &str| e.tree().0.iter().any(|r| r.name == name);
    assert!(named(&mut e, "box"));
    e.ok(Command::OpenScene { file: CAVE.into() });
    assert!(named(&mut e, "rock"));
    let before = e.read(SCENE);
    e.select(2);
    e.ok(e.set(StableId(2), "transform", "/translation", json!([1, 0, 0])));
    assert_eq!(e.read(SCENE), before, "the other scene is untouched");
    assert_ne!(e.read(CAVE), cave);
    std::fs::write(e.root.join(CAVE), scene("stone")).unwrap();
    e.ok(Command::Refresh);
    assert!(named(&mut e, "stone"), "still the opened scene");
    for wrong in ["scenes/none.scene.json", "game.json", "scenes/../game.json"] {
        e.refused(Command::OpenScene { file: wrong.into() });
    }
    assert!(named(&mut e, "stone"));
    e.end();
}

// ------------------------------------------------ views and moving by hand

const THINGS: &str = r#"{ "version": 1, "entities": [
  {"id":1,"name":"Eye","components":{"transform":{"translation":[0,8,8],"rotation":[-0.38268343,0,0,0.92387953]},"camera":{}}},
  {"id":2,"name":"Ground","components":{"transform":{"translation":[0,-0.5,0],"scale":[20,1,20]},"mesh":{"primitive":"cube"}}},
  {"id":3,"name":"Post","components":{"transform":{"translation":[0,0.5,0]},"mesh":{"primitive":"cube"}}},
  {"id":4,"name":"Table","components":{"transform":{"translation":[4,1,0],"scale":[2,2,2]},"mesh":{"primitive":"cube"}}},
  {"id":5,"name":"Arm","components":{"transform":{"translation":[-4,0,0],"rotation":[0,0.70710677,0,0.70710677],"scale":[2,2,2]}}},
  {"id":6,"parent":5,"name":"Hand","components":{"transform":{"translation":[0,0.5,0]},"mesh":{"primitive":"cube"}}}
] }"#;

fn views(shading: Shading) -> Command {
    let of = |kind| ViewState { kind, shading, ..Default::default() };
    let kinds = [ViewKind::Top, ViewKind::Persp, ViewKind::Front, ViewKind::Side];
    Command::Views { views: kinds.map(of).into(), active: 1 }
}

impl Editor {
    /// Four views of 400 by 300 each, the flat ones 20 metres high around
    /// the origin.
    fn four(tag: &str, shading: Shading) -> Self {
        let mut e = Self::new(tag, "3d", &[(SCENE, THINGS)]);
        e.ok(Command::Resize { width: 802, height: 602 });
        e.ok(views(shading));
        for view in [0, 2, 3] {
            e.ok(Command::SceneFrame { all: true, view: Some(view) });
            let zoom = 20.0 / e.cameras[view].ortho_height;
            let to = e.cameras[view];
            // The middle of all is not the origin.
            let off =
                |axis: [f32; 3]| -(0..3).map(|i| to.position[i] * axis[i]).sum::<f32>() / 20.0;
            let travel = [off(to.right), off(to.up), 0.0];
            e.navigate(view, [0.0; 3], zoom, None);
            e.navigate(view, travel, 1.0, None);
        }
        assert_eq!(e.cameras.len(), 4);
        e
    }

    fn navigate(&mut self, view: usize, travel: [f32; 3], zoom: f32, at: Option<[f32; 2]>) {
        self.ok(Command::Navigate { turn: [0.0; 2], travel, orbit: true, view, zoom, at });
    }

    /// The pixel of the picture where a view shows a place.
    fn pixel(&self, view: usize, p: [f32; 3]) -> [u32; 2] {
        let c = self.cameras[view];
        let d = [0, 1, 2].map(|i| p[i] - c.position[i]);
        let dot = |a: [f32; 3]| (0..3).map(|i| a[i] * d[i]).sum::<f32>();
        let half = if c.ortho_height > 0.0 {
            c.ortho_height / 2.0
        } else {
            (c.fov.to_radians() / 2.0).tan() * dot(c.forward)
        };
        let (w, h) = (802.0, 602.0);
        let aspect = c.rect[2] * w / (c.rect[3] * h);
        let x = c.rect[0] + c.rect[2] * (0.5 + dot(c.right) / half / aspect / 2.0);
        let y = c.rect[1] + c.rect[3] * (0.5 - dot(c.up) / half / 2.0);
        [(x * w) as u32, (y * h) as u32]
    }

    fn newest(&mut self) -> u64 {
        let mut last = None;
        while let Some(f) = self.frames.read() {
            last = Some(f.sequence);
        }
        last.unwrap_or_else(|| {
            self.h.send(Command::Resize { width: 804, height: 602 }).unwrap();
            self.frame();
            self.ok(Command::Resize { width: 802, height: 602 });
            self.frame().sequence
        })
    }

    fn click(&mut self, pixel: [u32; 2], mode: SelectMode) {
        let sequence = self.newest();
        self.ok(Command::ScenePick { sequence, pixel: Some(pixel), mode });
    }

    fn marquee(&mut self, rect: [u32; 4], mode: SelectMode) {
        let sequence = self.newest();
        self.ok(Command::ScenePickBox { sequence, rect, mode });
    }

    fn all_selected(&self) -> Vec<u64> {
        self.others.iter().chain(&self.selected).map(|s| s.0).collect()
    }

    fn drag(&mut self, id: u64, pixel: [u32; 2], phase: DragPhase, snap: Snap) {
        self.ok(Command::SceneDrag { id: StableId(id), pixel, phase, snap });
    }

    /// Where an object of the saved scene stands.
    fn stands(&self, id: u64) -> [f32; 3] {
        let w = self.saved();
        let m = w.world_matrix(w.entity(StableId(id)).unwrap());
        [m[3][0], m[3][1], m[3][2]]
    }
}

fn close(a: [f32; 3], b: [f32; 3], by: f32) {
    assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= by), "{a:?} is not {b:?}");
}

/// The four views: each has its camera, answers for its own pixels, and is
/// told again after loading, stopping and resizing.
#[test]
fn each_view_picks_and_moves_for_itself() {
    let mut e = Editor::four("views", Shading::Solid);
    let kinds: Vec<_> = e.cameras.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ViewKind::Top, ViewKind::Persp, ViewKind::Front, ViewKind::Side]);
    assert!(
        e.cameras[0].rect[0] == 0.0 && e.cameras[3].rect[0] > 0.5 && e.cameras[3].rect[1] > 0.5
    );
    for (view, id, place) in [
        (0, 4, [4.0, 2.0, 0.0]),
        (1, 3, [0.0, 1.0, 0.0]),
        (2, 6, [-4.0, 1.0, 1.0]),
        (3, 4, [5.0, 1.0, 0.5]),
    ] {
        let at = e.pixel(view, place);
        e.click(at, SelectMode::Replace);
        assert_eq!(e.all_selected(), [id], "view {view}");
        let g = e.gizmo.unwrap();
        assert_eq!(g.view, 1, "the handles are the active view's");
        close(g.world, e.stands(id), 1e-3);
    }
    let g = {
        let at = e.pixel(2, [-4.0, 1.0, 1.0]);
        e.click(at, SelectMode::Replace);
        e.gizmo.unwrap()
    };
    // Turned a quarter and twice as large.
    close(g.parent[0], [0.0, 0.0, -2.0], 1e-3);
    close(g.parent[1], [0.0, 2.0, 0.0], 1e-3);

    // What is under the pointer, without a picture or a selection.
    let before = e.all_selected();
    e.newest();
    let pixel = e.pixel(0, [4.0, 2.0, 0.0]);
    let out = e.ok(Command::SceneUnder { sequence: 0, pixel });
    let under = Event::Under { pixel, id: Some(StableId(4)), view: 0, ground: false };
    assert!(out.contains(&under), "{out:?}");
    assert!(e.frames.read().is_none() && e.all_selected() == before);

    // Moving one camera leaves the others.
    let was = e.cameras.clone();
    e.navigate(2, [0.25, 0.0, 0.0], 0.5, None);
    assert_eq!((was[0], was[1], was[3]), (e.cameras[0], e.cameras[1], e.cameras[3]));
    assert!((e.cameras[2].position[0] - was[2].position[0] - 5.0).abs() < 1e-3);
    assert!((e.cameras[2].ortho_height - 10.0).abs() < 1e-3);
    let was = e.cameras.clone();
    for c in [Command::Step { frames: 1 }, Command::Stop] {
        e.cameras.clear();
        e.ok(c);
    }
    assert_eq!(e.cameras, was, "told again after a stop, as they were");
    e.cameras.clear();
    e.ok(views(Shading::Wire));
    assert_eq!(e.cameras, was);
    e.end();
}

/// Moving by hand in a flat view: exactly with the pointer, saved once.
#[test]
fn a_drag_follows_the_pointer_and_is_one_step() {
    let mut e = Editor::four("drag", Shading::Solid);
    let before = e.read(SCENE);
    let from = e.pixel(0, [0.0, 1.0, 0.0]);
    let to = |dx: i32, dy: i32| [(from[0] as i32 + dx) as u32, (from[1] as i32 + dy) as u32];
    let metre = 20.0 / 300.0;
    e.drag(3, from, DragPhase::Start, Snap::None);
    assert_eq!(e.all_selected(), [3], "what is dragged is selected");
    for i in 1..6 {
        e.drag(3, to(i * 10, i * 4), DragPhase::Move, Snap::None);
        let g = e.gizmo.unwrap();
        close(g.world, [i as f32 * 10.0 * metre, 0.5, i as f32 * 4.0 * metre], 1e-3);
    }
    assert_eq!(e.read(SCENE), before, "only shown so far");
    e.drag(3, to(50, 20), DragPhase::Cancel, Snap::None);
    close(e.gizmo.unwrap().world, [0.0, 0.5, 0.0], 0.0);
    assert_eq!((e.read(SCENE), e.undo), (before.clone(), (false, false)), "as if nothing happened");

    e.drag(3, from, DragPhase::Start, Snap::None);
    e.drag(3, to(30, 0), DragPhase::Move, Snap::None);
    e.drag(3, to(60, 0), DragPhase::End, Snap::None);
    close(e.stands(3), [60.0 * metre, 0.5, 0.0], 1e-3);
    assert_eq!(e.undo, (true, false));
    e.undo();
    assert_eq!((e.read(SCENE), e.undo), (before.clone(), (false, true)), "one step, to the byte");

    // A press without a move is no edit.
    e.drag(3, from, DragPhase::Start, Snap::None);
    e.drag(3, from, DragPhase::End, Snap::None);
    assert_eq!((e.read(SCENE), e.undo), (before, (false, true)));

    // From the front and the side: their own two axes.
    for (view, axis) in [(2, 0), (3, 2)] {
        let from = e.pixel(view, [0.0, 0.5, 0.0]);
        e.drag(3, from, DragPhase::Start, Snap::None);
        e.drag(3, [from[0] + 30, from[1] - 60], DragPhase::End, Snap::None);
        let mut want = [0.0, 4.5, 0.0];
        want[axis] = if view == 2 { 2.0 } else { -2.0 };
        close(e.stands(3), want, 1e-3);
        e.undo();
    }
    e.end();
}

/// In perspective a camera looking down moves things over the ground.
#[test]
fn a_drag_in_perspective_keeps_the_point_under_the_pointer() {
    let mut e = Editor::four("drag3", Shading::Lit);
    let held = [0.2, 1.0, 0.3];
    let from = e.pixel(1, held);
    e.drag(3, from, DragPhase::Start, Snap::None);
    let target = [from[0] + 70, from[1] + 25];
    e.drag(3, target, DragPhase::Move, Snap::None);
    let at = e.gizmo.unwrap().world;
    assert!((at[1] - 0.5).abs() < 1e-4, "over the ground: {at:?}");
    let now = e.pixel(1, [held[0] + at[0], 1.0, held[2] + at[2]]);
    assert!(
        now[0].abs_diff(target[0]) <= 1 && now[1].abs_diff(target[1]) <= 1,
        "{now:?} {target:?}"
    );
    // Over the sky it stays in the world.
    e.drag(3, [from[0], 1], DragPhase::Move, Snap::None);
    assert!(e.gizmo.unwrap().world.iter().all(|v| v.is_finite() && v.abs() < 400.0));
    e.drag(3, from, DragPhase::Cancel, Snap::None);
    e.end();
}

/// An object in a turned and scaled parent, and several at once.
#[test]
fn parented_and_several_objects_move_together() {
    let mut e = Editor::four("drag2", Shading::Solid);
    let before = e.read(SCENE);
    let from = e.pixel(0, [-4.0, 2.0, 0.0]);
    let at = e.pixel(0, [0.0, 1.0, 0.0]);
    e.click(at, SelectMode::Replace);
    e.click(from, SelectMode::Toggle);
    assert_eq!(e.all_selected(), [3, 6]);
    let (a, b, still) = (e.stands(3), e.stands(6), e.stands(4));
    e.drag(6, from, DragPhase::Start, Snap::None);
    e.drag(6, [from[0] + 30, from[1] + 45], DragPhase::End, Snap::None);
    close(e.stands(6), [b[0] + 2.0, b[1], b[2] + 3.0], 1e-3);
    close(e.stands(3), [a[0] + 2.0, a[1], a[2] + 3.0], 1e-3);
    assert_eq!(e.stands(4), still);
    assert_eq!(e.all_selected(), [3, 6], "still both");
    e.undo();
    assert_eq!((e.read(SCENE), e.all_selected()), (before.clone(), vec![3, 6]));

    // A parent and its child: the child goes along once.
    e.ok(Command::SceneSelect {
        id: None,
        widget: None,
        ids: vec![StableId(5), StableId(6)],
        mode: SelectMode::Replace,
    });
    e.drag(6, from, DragPhase::Start, Snap::None);
    e.drag(6, [from[0] + 30, from[1]], DragPhase::End, Snap::None);
    close(e.stands(6), [b[0] + 2.0, b[1], b[2]], 1e-3);
    assert_eq!(
        e.json(SCENE)["entities"][5],
        serde_json::from_str::<Value>(&before).unwrap()["entities"][5]
    );
    e.undo();
    e.end();
}

#[test]
fn a_drag_snaps_to_the_grid_a_surface_and_a_vertex() {
    let mut e = Editor::four("snap", Shading::Solid);
    let from = e.pixel(0, [0.0, 1.0, 0.0]);
    e.drag(3, from, DragPhase::Start, Snap::None);
    e.drag(3, [from[0] + 28, from[1] - 20], DragPhase::Move, Snap::Grid(0.5));
    close(e.gizmo.unwrap().world, [2.0, 0.5, -1.5], 1e-4);
    // Onto the table, standing on it.
    let table = e.pixel(0, [4.2, 2.0, 0.4]);
    e.drag(3, table, DragPhase::Move, Snap::Surface);
    let w = e.gizmo.unwrap().world;
    close(w, [4.2, 2.5, 0.4], 0.07);
    assert!((w[1] - 2.5).abs() < 2e-3, "its foot is on the table: {w:?}");
    // Beside it, on the ground; itself is never in the way.
    e.drag(3, e.pixel(0, [1.0, 0.0, 1.0]), DragPhase::Move, Snap::Surface);
    assert!((e.gizmo.unwrap().world[1] - 0.5).abs() < 2e-3);
    // The table's corner, from a few pixels away.
    let corner = e.pixel(0, [5.0, 2.0, 1.0]);
    e.drag(3, [corner[0] + 6, corner[1] - 5], DragPhase::Move, Snap::Vertex);
    close(e.gizmo.unwrap().world, [5.0, 2.0, 1.0], 1e-3);
    e.drag(3, [corner[0] + 25, corner[1]], DragPhase::End, Snap::Vertex);
    assert!(e.stands(3)[0] > 6.0, "nothing near: free again");
    e.undo();

    // In perspective too.
    let from = e.pixel(1, [0.0, 1.0, 0.0]);
    e.drag(3, from, DragPhase::Start, Snap::None);
    e.drag(3, e.pixel(1, [4.0, 2.0, 0.0]), DragPhase::End, Snap::Surface);
    let at = e.stands(3);
    close(at, [4.0, 2.5, 0.0], 0.08);
    assert!((at[1] - 2.5).abs() < 5e-3, "{at:?}");
    e.end();
}

/// The marquee takes what it touches, also behind something, in its view.
#[test]
fn a_marquee_selects_what_it_touches() {
    let mut e = Editor::four("box", Shading::Wire);
    let around = |e: &Editor, view: usize, a: [f32; 3], b: [f32; 3]| {
        let (a, b) = (e.pixel(view, a), e.pixel(view, b));
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        [x, y, a[0].max(b[0]) - x, a[1].max(b[1]) - y]
    };
    // Above the ground in the front view: post and table, not the hand.
    let rect = around(&e, 2, [-0.2, 0.3, 0.0], [3.5, 1.5, 0.0]);
    e.marquee(rect, SelectMode::Replace);
    assert_eq!(e.all_selected(), [3, 4]);
    let rect = around(&e, 2, [-4.2, 0.3, 0.0], [-3.8, 0.6, 0.0]);
    e.marquee(rect, SelectMode::Add);
    assert_eq!(e.all_selected(), [3, 4, 6]);
    e.marquee(rect, SelectMode::Toggle);
    assert_eq!(e.all_selected(), [3, 4]);
    // From the side post, table and hand are behind each other.
    let rect = around(&e, 3, [0.0, 0.2, 0.2], [0.0, 0.8, -0.2]);
    e.marquee(rect, SelectMode::Replace);
    assert_eq!(e.all_selected(), [3, 4, 6]);
    e.marquee(rect, SelectMode::Remove);
    assert_eq!(e.all_selected(), [0u64; 0]);
    // The ground under the table is not meant; alone it is.
    let rect = around(&e, 0, [3.5, 0.0, -0.5], [4.5, 0.0, 0.5]);
    e.marquee(rect, SelectMode::Replace);
    assert_eq!(e.all_selected(), [4]);

    // Several go and are copied as one step.
    let before = e.read(SCENE);
    e.ok(Command::SceneSelect {
        id: None,
        widget: None,
        ids: vec![StableId(3), StableId(4)],
        mode: SelectMode::Replace,
    });
    e.ok(Command::SceneDuplicate { id: StableId(4) });
    assert_eq!(ids(&e.json(SCENE)).len(), 8);
    assert_eq!(e.all_selected(), [7, 8], "the copies");
    e.ok(Command::SceneDelete { id: StableId(8) });
    assert_eq!(e.json(SCENE), serde_json::from_str::<Value>(&before).unwrap());
    e.undo();
    assert_eq!(e.all_selected(), [7, 8]);
    e.undo();
    assert_eq!((e.read(SCENE), e.all_selected()), (before, vec![3, 4]));
    e.end();
}

/// A change of the lead by its handles: the others take the same step and
/// turn about its pivot.
#[test]
fn handles_change_the_whole_selection_as_one_step() {
    let mut e = Editor::four("multi", Shading::Solid);
    let before = e.read(SCENE);
    let pick = vec![StableId(6), StableId(4), StableId(3)];
    e.ok(Command::SceneSelect { id: None, widget: None, ids: pick, mode: SelectMode::Replace });
    let id = StableId(3);
    let original = e.gizmo.unwrap().transform;
    // A quarter turn about Y at the origin, one metre along X, twice as large.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let value = Transform {
        translation: [1.0, 0.5, 0.0],
        rotation: [0.0, half, 0.0, half],
        scale: [2.0, 2.0, 2.0],
    };
    let send = |value, commit| Command::SceneTransform { id, original, value, commit };
    e.ok(send(Some(value), false));
    assert_eq!(e.read(SCENE), before);
    e.ok(send(None, false));
    close(e.gizmo.unwrap().world, [0.0, 0.5, 0.0], 0.0);
    e.ok(send(Some(value), true));
    close(e.stands(3), [1.0, 0.5, 0.0], 1e-4);
    close(e.stands(4), [1.0, 1.0, -4.0], 1e-3);
    close(e.stands(6), [1.0, 1.0, 4.0], 1e-3);
    let w = e.saved();
    let m = w.world_matrix(w.entity(StableId(4)).unwrap());
    close([m[0][0], m[0][1], m[0][2]], [0.0, 0.0, -4.0], 1e-3);
    assert_eq!(e.all_selected(), [6, 4, 3]);
    e.undo();
    assert_eq!((e.read(SCENE), e.undo), (before, (false, true)));
    e.end();
}

#[test]
fn everything_that_can_be_made_stands_where_the_pointer_is() {
    let mut e = Editor::four("make", Shading::Lit);
    let before = e.read(SCENE);
    let table = e.pixel(1, [4.0, 2.0, 0.0]);
    for shape in Create::ALL {
        e.ok(Command::SceneCreate { shape, pixel: Some(table) });
        let id = e.selected.expect("selected").0;
        assert_eq!(id, 7, "{shape:?}");
        let at = e.stands(id);
        assert!((at[0] - 4.0).abs() < 0.1 && at[2].abs() < 0.1 && at[1] > 1.95, "{shape:?} {at:?}");
        assert_eq!(e.problems(), [], "{shape:?}");
        e.undo();
        assert_eq!(e.read(SCENE), before, "{shape:?}: one step");
    }
    // A cube stands on the table and has a name of its own.
    e.ok(Command::SceneCreate { shape: Create::Cube, pixel: Some(table) });
    e.ok(Command::SceneCreate { shape: Create::Cube, pixel: None });
    let doc = e.json(SCENE);
    assert_eq!(
        (&doc["entities"][6]["name"], &doc["entities"][7]["name"]),
        (&json!("cube"), &json!("cube-2"))
    );
    assert!((e.stands(7)[1] - 2.5).abs() < 0.02, "{:?}", e.stands(7));
    // Without a place a camera sees what the view sees.
    e.ok(Command::SceneCreate { shape: Create::Camera, pixel: None });
    close(e.stands(9), [0.0, 8.0, 8.0], 0.01);
    let w = e.saved();
    let m = w.world_matrix(w.entity(StableId(9)).unwrap());
    close([m[2][0], m[2][1], m[2][2]], e.cameras[1].forward.map(|v| -v), 1e-3);
    e.end();
}

/// F: the view goes to what is selected, A: to everything.
#[test]
fn framing_moves_the_cameras_asked_for() {
    let mut e = Editor::four("frame", Shading::Solid);
    e.select(4);
    let was = e.cameras.clone();
    e.ok(Command::SceneFrame { all: false, view: Some(0) });
    assert_eq!(e.cameras[1], was[1]);
    close([e.cameras[0].position[0], 0.0, e.cameras[0].position[2]], [4.0, 0.0, 0.0], 1e-3);
    assert!((e.cameras[0].ortho_height - 2.5).abs() < 1e-3);
    e.ok(Command::SceneFrame { all: false, view: None });
    let c = e.cameras[1];
    let seen = [0, 1, 2].map(|i| c.position[i] + c.forward[i] * c.distance);
    close(seen, [4.0, 1.0, 0.0], 1e-3);
    e.end();
}

/// A moving camera gives a picture at once and the full one when it rests;
/// a click means what the host saw, whichever of the two that was. Then
/// nothing is drawn. Many sizes in a row end at the last one right away.
#[test]
fn pictures_follow_the_camera_and_the_last_size() {
    let mut e = Editor::four("moving", Shading::Solid);
    e.select(3);
    let quiet = |e: &mut Editor| {
        std::thread::sleep(Duration::from_millis(400));
        while e.frames.read().is_some() {}
    };
    quiet(&mut e);
    let go = |e: &mut Editor, turn| {
        let (travel, orbit) = ([0.0; 3], true);
        let c = Command::Navigate { turn, travel, orbit, view: 1, zoom: 1.0, at: None };
        e.h.send(c).unwrap();
        e.frame().sequence
    };
    let first = go(&mut e, [0.02, 0.0]);
    let full = e.frame().sequence;
    assert_eq!(full, first + 1);
    std::thread::sleep(Duration::from_millis(300));
    assert!(e.frames.read().is_none(), "at rest nothing is drawn");
    e.ok(Command::Query { what: Query::State }); // the new camera
    let pixel = e.pixel(0, [4.0, 2.0, 0.0]);
    e.ok(Command::ScenePick { sequence: first, pixel: Some(pixel), mode: Default::default() });
    assert_eq!(e.all_selected(), [4], "a click on the first of the two counts");
    quiet(&mut e);
    // The host need not ask about the object again for a camera.
    let moved = |out: &[Event]| -> Vec<bool> {
        let told = out.iter().filter_map(|e| match e {
            Event::SceneSelection { camera_only, .. } => Some(*camera_only),
            _ => None,
        });
        told.collect()
    };
    let (turn, travel) = ([0.01, 0.0], [0.0; 3]);
    let c = Command::Navigate { turn, travel, orbit: true, view: 1, zoom: 1.0, at: None };
    let told = moved(&e.ok(c));
    assert!(!told.is_empty() && told.iter().all(|m| *m), "{told:?}");
    let other = Command::SceneSelect {
        id: Some(StableId(3)),
        widget: None,
        ids: vec![],
        mode: Default::default(),
    };
    assert_eq!(moved(&e.ok(other)), [false], "another object");
    let c = e.set(StableId(3), "transform", "/translation", json!([0.5, 0.5, 0.0]));
    assert!(moved(&e.ok(c)).contains(&false), "its place in the file");
    let name = |e: &mut Editor| e.tree().0.iter().find(|r| r.id.0 == 3).unwrap().name.clone();
    let was = name(&mut e);
    assert_eq!(name(&mut e), was, "listed again");
    quiet(&mut e);
    // At once, before the full picture.
    let first = go(&mut e, [-0.02, 0.0]);
    let pixel = e.pixel(2, [-4.0, 1.0, 1.0]);
    e.ok(Command::ScenePick { sequence: first, pixel: Some(pixel), mode: Default::default() });
    assert_eq!(e.all_selected(), [6]);
    e.ok(Command::ScenePick { sequence: 1, pixel: Some(pixel), mode: SelectMode::Toggle });
    assert_eq!(e.all_selected(), [6], "an old picture says nothing");
    quiet(&mut e);

    let start = Instant::now();
    for i in 0..60 {
        e.h.send(Command::Resize { width: 700 - i * 5, height: 500 }).unwrap();
    }
    let mut pictures = 1;
    while e.frame().width != 700 - 59 * 5 {
        pictures += 1;
    }
    assert!(pictures < 30, "{pictures} pictures for sizes nobody sees");
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    e.end();
}
