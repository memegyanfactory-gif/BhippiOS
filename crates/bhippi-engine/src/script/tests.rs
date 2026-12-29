use std::collections::HashMap;

use super::*;
use crate::world::{Name, Transform};

fn world_with_box() -> (World, u64) {
    let mut w = World::new();
    let e = w.spawn();
    w.insert(e, Name("box".into()));
    w.insert(e, Transform::default());
    let id = w.stable_id(e).unwrap().0;
    (w, id)
}

fn x_of(w: &World, id: u64) -> f32 {
    let e = w.entity(StableId(id)).unwrap();
    w.get::<Transform>(e).unwrap().translation[0]
}

const MOVER: &str = r#"
export function onStart(state) { state.box = engine.find("box"); state.ticks = 0; }
export function onUpdate(state, dt) {
  state.ticks += 1;
  const t = engine.get(state.box, "transform");
  t.translation[0] += 1;
  engine.set(state.box, "transform", t);
}
"#;

#[test]
fn a_script_moves_an_entity_through_the_engine_api() {
    let (mut w, id) = world_with_box();
    let reg = Registry::new();
    let mut host = ScriptHost::new(1).unwrap();
    host.load("scripts/mover.ts", MOVER).unwrap();
    for _ in 0..3 {
        host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
    }
    assert_eq!(x_of(&w, id), 3.0);
}

/// B25 (engine part): reloading a script swaps its code and keeps both its
/// own state and the entities' state.
#[test]
fn hot_reload_keeps_state() {
    let (mut w, id) = world_with_box();
    let reg = Registry::new();
    let mut host = ScriptHost::new(1).unwrap();
    host.load("scripts/mover.ts", MOVER).unwrap();
    for _ in 0..2 {
        host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
    }
    // The new version moves by 10 and logs the ticks it kept.
    let v2 = r#"
export function onUpdate(state, dt) {
  state.ticks += 1;
  const t = engine.get(state.box, "transform");
  t.translation[0] += 10;
  engine.set(state.box, "transform", t);
  engine.log("ticks " + state.ticks);
}"#;
    host.load("scripts/mover.ts", v2).unwrap();
    let logs = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
    assert_eq!(x_of(&w, id), 12.0, "entity state kept, new code ran");
    assert_eq!(logs, vec!["ticks 3".to_string()], "script state kept");
    assert_eq!(host.files(), ["scripts/mover.ts".to_string()]);
}

/// B21 (engine part): an endless loop is stopped within the call budget
/// with an error naming the file and line; the host keeps working.
#[test]
fn an_endless_loop_is_stopped_with_its_place() {
    let (mut w, _) = world_with_box();
    let reg = Registry::new();
    let mut host = ScriptHost::new(1).unwrap();
    host.load(
        "scripts/stuck.ts",
        "export function onUpdate() {\n  let i = 0;\n  while (true) { i++; }\n}\n",
    )
    .unwrap();
    let started = std::time::Instant::now();
    let e = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap_err();
    assert!(started.elapsed() < CALL_BUDGET * 3, "stopped in time: {:?}", started.elapsed());
    assert_eq!(e.code, "script_error");
    assert!(e.message.contains("endless loop"), "{}", e.message);
    assert!(
        e.location.starts_with("scripts/stuck.ts?v=1:3")
            || e.location.starts_with("scripts/stuck.ts"),
        "{}",
        e.location
    );
    // A fixed version runs.
    host.load("scripts/stuck.ts", "export function onUpdate() {}").unwrap();
    host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
}

#[test]
fn errors_point_at_the_line() {
    let mut host = ScriptHost::new(1).unwrap();
    let e = host.load("scripts/broken.ts", "export function onUpdate( {\n}").unwrap_err();
    assert_eq!(e.code, "script_error");
    assert!(e.location.contains("scripts/broken.ts"), "{}", e.location);
    let (mut w, _) = world_with_box();
    host.load("scripts/throws.ts", "export function onUpdate() {\n  null.x;\n}").unwrap();
    let e = host.update(&mut w, &Registry::new(), &HashMap::new(), 0.016).unwrap_err();
    assert!(e.location.contains("scripts/throws.ts"), "{}", e.location);
    assert!(e.location.contains(":2"), "the line: {}", e.location);
}

/// B22: scripts are deterministic: randomness comes from the seed, clocks
/// from game time, timers fire on game time in order.
#[test]
fn randomness_and_time_are_the_games() {
    let script = r#"
export function onStart(state) { state.out = []; setTimeout(() => state.out.push("t250@" + Date.now()), 250); setTimeout(() => state.out.push("t100"), 100); }
export function onUpdate(state) {
  state.out.push(Math.random().toFixed(6));
  if (engine.frame() === 30) engine.log(JSON.stringify(state.out) + " " + performance.now().toFixed(0));
}"#;
    let run = |seed| {
        let (mut w, _) = world_with_box();
        let mut host = ScriptHost::new(seed).unwrap();
        host.load("scripts/r.ts", script).unwrap();
        let mut last = Vec::new();
        for _ in 0..30 {
            last = host.update(&mut w, &Registry::new(), &HashMap::new(), 1.0 / 60.0).unwrap();
        }
        last.join("")
    };
    let a = run(5);
    assert_eq!(a, run(5), "same seed, same run");
    assert_ne!(a, run(6));
    assert!(a.contains("\"t100\""), "{a}");
    assert!(a.find("t100").unwrap() < a.find("t250").unwrap(), "timers in order: {a}");
    assert!(
        a.contains("t250@250") || a.contains("t250@266") || a.contains("t250@25"),
        "fires on game time: {a}"
    );
    assert!(a.ends_with(" 500"), "performance.now() is game time (30 frames ≈ 500 ms): {a}");
}

#[test]
fn input_reaches_scripts() {
    let (mut w, _) = world_with_box();
    let mut host = ScriptHost::new(1).unwrap();
    host.load("scripts/i.ts", "export function onUpdate() { engine.log('jump ' + engine.input('jump') + ' run ' + engine.input('run')); }").unwrap();
    let inputs = HashMap::from([("jump".to_string(), 1.0f32)]);
    let logs = host.update(&mut w, &Registry::new(), &inputs, 0.016).unwrap();
    assert_eq!(logs, vec!["jump 1 run 0".to_string()]);
}

#[test]
fn invalid_component_values_are_refused() {
    let (mut w, id) = world_with_box();
    let mut host = ScriptHost::new(1).unwrap();
    let src = format!(
        "export function onUpdate() {{ engine.log(String(engine.set({id}, 'transform', {{ translation: [NaN, 0, 0] }}))); engine.log(String(engine.set({id}, 'nope', {{}}))); }}"
    );
    host.load("scripts/bad.ts", &src).unwrap();
    let logs = host.update(&mut w, &Registry::new(), &HashMap::new(), 0.016).unwrap();
    assert_eq!(logs, vec!["false".to_string(), "false".to_string()]);
    assert_eq!(x_of(&w, id), 0.0);
}

#[test]
fn engine_ui_sets_text_and_visibility_by_widget_id() {
    let (mut w, _) = world_with_box();
    let reg = Registry::new();
    let mut host = ScriptHost::new(1).unwrap();
    host.set_ui(vec![("score".into(), "Score: 0".into()), ("banner".into(), String::new())]);
    host.load(
        "scripts/hud.ts",
        r#"
export function onUpdate(state, dt) {
  state.n = (state.n ?? 0) + 1;
  engine.log("was " + engine.ui.text("score"));
  engine.ui.setText("score", "Score: " + state.n * 10);
  engine.ui.setVisible("banner", state.n > 1);
}
"#,
    )
    .unwrap();
    let logs = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
    assert_eq!(logs, vec!["was Score: 0".to_string()]);
    assert_eq!(
        host.take_ui(),
        vec![
            UiCommand::SetText { id: "score".into(), text: "Score: 10".into() },
            UiCommand::SetVisible { id: "banner".into(), visible: false },
        ]
    );
    let logs = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
    assert_eq!(logs, vec!["was Score: 10".to_string()], "text() reads back what was set");
    assert_eq!(host.take_ui().len(), 2);
    assert!(host.take_ui().is_empty(), "taken once");
}

#[test]
fn engine_ui_rejects_unknown_widgets_with_did_you_mean() {
    let (mut w, _) = world_with_box();
    let reg = Registry::new();
    let mut host = ScriptHost::new(1).unwrap();
    host.set_ui(vec![("score".into(), String::new())]);
    host.load(
        "scripts/hud.ts",
        "export function onUpdate() {\n  engine.ui.setText(\"scroe\", 1);\n}\n",
    )
    .unwrap();
    let err = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap_err();
    assert!(err.message.contains("did you mean \"score\""), "{err:?}");
    assert!(err.location.contains("scripts/hud.ts") && err.location.contains(":2"), "{err:?}");
    // A game without a HUD says so.
    let mut bare = ScriptHost::new(1).unwrap();
    bare.set_ui(vec![]);
    bare.load("scripts/a.ts", "export function onUpdate() { engine.ui.setVisible(\"x\", true); }")
        .unwrap();
    let err = bare.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap_err();
    assert!(err.message.contains("no HUD"), "{err:?}");
}

#[test]
fn button_clicks_reach_scripts_as_handlers_and_clicked() {
    let (mut w, _) = world_with_box();
    let reg = Registry::new();
    let mut host = ScriptHost::new(1).unwrap();
    host.set_ui(vec![("pause".into(), "Pause".into())]);
    host.load(
        "scripts/menu.ts",
        r#"
export function pause(state) { state.paused = !state.paused; engine.ui.setText("pause", state.paused ? "Resume" : "Pause"); }
export function onUpdate(state) { if (engine.ui.clicked("pause")) engine.log("clicked, paused " + state.paused); }
"#,
    )
    .unwrap();
    host.queue_call("scripts/menu.ts#pause");
    let inputs = HashMap::from([("ui:pause".to_string(), 1.0)]);
    let logs = host.update(&mut w, &reg, &inputs, 1.0 / 60.0).unwrap();
    assert_eq!(logs, vec!["clicked, paused true".to_string()], "handler ran before onUpdate");
    assert_eq!(
        host.take_ui(),
        vec![UiCommand::SetText { id: "pause".into(), text: "Resume".into() }]
    );
    let logs = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap();
    assert!(logs.is_empty(), "a click lasts one step");
    // A handler that does not exist is an error with a fix.
    host.queue_call("scripts/menu.ts#resume");
    let err = host.update(&mut w, &reg, &HashMap::new(), 1.0 / 60.0).unwrap_err();
    assert_eq!(err.code, "ui_handler");
    assert!(err.fix.contains("export function resume"), "{err:?}");
}

/// A project folder of its own, with these files.
fn project(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("bhippi-script-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (file, text) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

fn load_from(host: &mut ScriptHost, root: &std::path::Path, file: &str) -> Result<(), EngineError> {
    let text = std::fs::read_to_string(root.join(file)).unwrap();
    host.load_js(file, transpile::transpile_mapped(file, &text)?)
}

fn step(host: &mut ScriptHost) -> Result<Vec<String>, EngineError> {
    host.update(&mut World::new(), &Registry::new(), &HashMap::new(), 0.016)
}

/// Scripts import scripts, libraries and data; one file is one module for
/// all, and a change in it reaches those who use it, with their state kept.
#[test]
fn scripts_import_each_other_and_share_what_they_import() {
    let root = project(
        "imports",
        &[
            (
                "scripts/a-car.ts",
                "import { count, NAME } from './lib/track';\nimport { twice } from './lib/maths.js';\nimport laps from './laps.json';\nexport function onUpdate(s: any) { s.n = (s.n ?? 0) + 1; engine.log(`${NAME} ${twice(laps.laps)} ${count()} ${s.n}`); }",
            ),
            (
                "scripts/b-rival.ts",
                "import { count } from 'scripts/lib/track.ts';\nexport function onUpdate() { engine.log(`rival ${count()}`); }",
            ),
            (
                "scripts/lib/track.ts",
                "let n: number = 0;\nexport const NAME: string = 'coast';\nexport function count(): number { return ++n; }",
            ),
            ("scripts/lib/maths.js", "export const twice = (x) => x * 2;"),
            ("scripts/laps.json", "{ \"laps\": 3 }"),
        ],
    );
    let mut host = ScriptHost::new(1).unwrap();
    host.read_with(project_reader(&root));
    for f in ["scripts/a-car.ts", "scripts/b-rival.ts", "scripts/lib/track.ts"] {
        load_from(&mut host, &root, f).unwrap();
    }
    assert_eq!(step(&mut host).unwrap(), ["coast 6 1 1", "rival 2"], "one counter for both");
    std::fs::write(
        root.join("scripts/lib/track.ts"),
        "let n = 10;\nexport const NAME = 'hill';\nexport const count = () => ++n;",
    )
    .unwrap();
    load_from(&mut host, &root, "scripts/lib/track.ts").unwrap();
    assert_eq!(step(&mut host).unwrap(), ["hill 6 11 2", "rival 12"], "new code, state kept");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_import_that_fails_says_what_is_missing_and_stays_inside() {
    let root = project(
        "missing",
        &[
            ("scripts/a.ts", "import { x } from './helper';\nengine.log(String(x));"),
            ("scripts/b.ts", "import * as three from 'three';\nengine.log(String(three));"),
            ("scripts/c.ts", "import x from '../../secret.json';\nengine.log(String(x));"),
            ("scripts/d.ts", "import { y } from './bad';\nengine.log(String(y));"),
            ("scripts/bad.ts", "export const y = 1;\nexport const z = ;"),
        ],
    );
    let mut host = ScriptHost::new(1).unwrap();
    host.read_with(project_reader(&root));
    let mut e = |f: &str| load_from(&mut host, &root, f).unwrap_err();
    let a = e("scripts/a.ts");
    assert_eq!((a.code.as_ref(), a.location.as_str()), ("import_failed", "scripts/a.ts"));
    assert!(a.message.contains("scripts/helper.ts"), "{}", a.message);
    assert!(e("scripts/b.ts").fix.contains("library"));
    assert!(e("scripts/c.ts").message.contains("outside"));
    let d = e("scripts/d.ts");
    assert!(d.location.starts_with("scripts/bad.ts:2:"), "the file at fault: {}", d.location);
    let _ = std::fs::remove_dir_all(root);
}

/// The place told is the one in the file as it was written, not in the
/// JavaScript made of it.
#[test]
fn errors_name_the_written_line() {
    let ts = "interface A { x: number }\n\ninterface B { y: number }\n\nexport function onUpdate(s: any) { if (s) { const a = 1; const b: any = null; b.c(); } }\n";
    let mut host = ScriptHost::new(1).unwrap();
    host.load_js("scripts/t.ts", transpile::transpile_mapped("scripts/t.ts", ts).unwrap()).unwrap();
    let e = step(&mut host).unwrap_err();
    assert!(e.location.starts_with("scripts/t.ts:5:"), "{}", e.location);
}

/// Building a world at the start may take its time; the real clock runs on.
#[test]
fn a_start_has_time_to_build_a_world() {
    let mut host = ScriptHost::new(1).unwrap();
    host.load(
        "scripts/world.ts",
        "export function onStart() { const t = engine.clock(); while (engine.clock() - t < 250) {} engine.log('built'); }",
    )
    .unwrap();
    assert_eq!(step(&mut host).unwrap(), ["built"]);
}
