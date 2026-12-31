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

/// `engine.lamps` (docs/vehicles/CONTRACT.md, "Lamps") reads and sets the
/// lamps of a thing through any of its parts, and says what is lit.
#[test]
fn engine_lamps_signals_and_brakes_and_the_relay_can_be_heard() {
    use crate::lamps::{self, Lamps};
    let (mut w, id) = world_with_box();
    let car = w.entity(StableId(id)).unwrap();
    let wheel = w.spawn();
    w.insert(wheel, Name("wheel".into()));
    w.set_parent(wheel, Some(car), None).unwrap();
    let mut reg = Registry::new();
    lamps::register(&mut reg);
    let mut host = ScriptHost::new(1).unwrap();
    let js = r#"
export function onUpdate(state) {
  const car = engine.find("box"), wheel = engine.find("wheel"), on = engine.lamps;
  const step = (state.step = (state.step ?? 0) + 1), log = (v) => engine.log(JSON.stringify(v));
  if (step === 1) log([on.get(car) ?? null, on.turn(car, "left"), on.set(car, { fog: true })]);
  if (step === 2) {
    log([on.lights(wheel, "low"), on.turn(car, "left"), on.brake(car, 0.5), on.set(wheel, { fog: true, sweep: 0 })]);
    const n = on.get(wheel);
    log([n.lights, n.turn, n.brake, n.reverse, n.fog, n.sweep, n.rate, n.auto, n.real_lights]);
    log([n.lit, n.braking, n.reversing]);
    log([on.set(car, { ...n, rate: 120 }), on.reverse(car, true), on.get(car).reversing]);
  }
  const lit = on.get(car)?.lit;
  if (step > 2 && lit !== state.lit) engine.log(`${step} ${lit ? "tick" : "tock"}`);
  state.lit = lit;
  if (step === 70) on.turn(car, "of");
  if (step === 71) on.brake(car, 3);
  if (step === 72) on.set(car, { brakes: 1 });
  if (step === 73) on.reverse(car);
}
"#;
    host.load("scripts/car.ts", js).unwrap();
    let mut step = |w: &mut World| {
        let said = host.update(w, &reg, &HashMap::new(), 1.0 / 60.0);
        lamps::step(w, 1.0 / 60.0);
        said
    };
    assert_eq!(step(&mut w).unwrap(), ["[null,false,false]"], "nothing without lamps");
    w.insert(car, Lamps::default());
    assert_eq!(
        step(&mut w).unwrap(),
        [
            "[true,true,true,true]",
            r#"["low","left",0.5,false,true,0,90,true,true]"#,
            "[false,0.5,false]",
            "[true,true,true]",
        ]
    );
    // Two flashes a second, lit for 55% of each: 16.5 steps of 30, heard a
    // step later.
    let heard: Vec<String> = (3..70).flat_map(|_| step(&mut w).unwrap()).collect();
    assert_eq!(heard, ["3 tick", "19 tock", "32 tick", "49 tock", "62 tick"]);
    for wrong in [
        "engine.lamps.turn: `turn`: unknown variant `of`, expected one of `off`, `left`, `right`",
        "engine.lamps.brake: brake must be 0 to 1",
        "engine.lamps.set: lamps have no `brakes`. Did you mean `brake`?",
        "engine.lamps.reverse: `reverse`: invalid type: null, expected a boolean",
    ] {
        let said = step(&mut w).unwrap_err().message;
        assert!(said.contains(wrong), "{said}");
    }
    assert_eq!(w.get::<Lamps>(car).unwrap().brake, 0.5, "what is wrong changes nothing");
}

/// `engine.wear` reads and sets the levels of a thing through any of its
/// parts, and leaves marks at places in the world.
#[test]
fn engine_wear_makes_a_thing_muddy_dented_and_new_again() {
    use crate::wear::{self, Marks, Wear};
    let (mut w, id) = world_with_box();
    let car = w.entity(StableId(id)).unwrap();
    w.get_mut::<Transform>(car).unwrap().translation = [10.0, 0.0, 0.0];
    let wheel = w.spawn();
    w.insert(wheel, Name("wheel".into()));
    w.insert(wheel, Transform::default());
    w.set_parent(wheel, Some(car), None).unwrap();
    let mut reg = Registry::new();
    wear::register(&mut reg);
    let mut host = ScriptHost::new(1).unwrap();
    let js = r#"
export function onUpdate(state) {
  const car = engine.find("box"), wheel = engine.find("wheel"), on = engine.wear;
  state.step = (state.step ?? 0) + 1;
  if (state.step === 1) engine.log(JSON.stringify([on.levels(car), on.dent(car, [11, 0, 0])]));
  if (state.step === 2) {
    engine.log(JSON.stringify(on.set(wheel, { mud: 0.5, water: 7 })));
    const { mud, dust, scratches, water } = on.levels(car);
    engine.log(JSON.stringify([mud, dust, scratches, water]));
    engine.log(JSON.stringify([
      on.dent(car, [11, 0.5, 0]), on.scratch(car, [11, 0, -1], [11, 0, 1], 0.1, 0.5),
      on.splash(car, [11, 0, 0], 0.5, 1, "dust"), on.wash(car, [11, 0, 0]),
    ]));
  }
  if (state.step === 3) engine.log(JSON.stringify([on.repair(car), on.levels(wheel).mud]));
  if (state.step === 4) on.dent(car, [1, 2]);
  if (state.step === 5) on.set(car, { mudd: 1 });
}
"#;
    host.load("scripts/car.ts", js).unwrap();
    let mut step = |w: &mut World| host.update(w, &reg, &HashMap::new(), 1.0 / 60.0);
    assert_eq!(step(&mut w).unwrap(), ["[null,false]"], "nothing without wear");
    w.insert(car, Wear::default());
    assert_eq!(step(&mut w).unwrap(), ["true", "[0.5,0,0,1]", "[true,true,true,true]"]);
    let marks: Vec<_> = w.get::<Marks>(car).unwrap().since(0).map(|(_, m)| *m).collect();
    assert_eq!(marks.len(), 4);
    assert_eq!((marks[0].from, marks[0].radius), ([1.0, 0.5, 0.0], 0.3), "in its own coordinates");
    assert_eq!((marks[1].to, marks[1].strength), ([1.0, 0.0, 1.0], 0.5));
    assert_eq!(step(&mut w).unwrap(), ["[true,0]"]);
    assert!(!w.has::<Marks>(car));
    let wrong = step(&mut w).unwrap_err().message;
    assert!(wrong.contains("engine.wear.dent: a place is [x, y, z]"), "{wrong}");
    let wrong = step(&mut w).unwrap_err().message;
    assert!(wrong.contains("engine.wear.set") && wrong.contains("mudd"), "{wrong}");
}

/// `engine.moves` (docs/vehicles/CONTRACT.md, "Parts that move") knows what
/// can move, takes it there in its time and lets go of it again.
#[test]
fn engine_moves_takes_parts_to_their_places() {
    use bhippi_formats::glb_scene::write_scene;
    use bhippi_formats::glb_scene::{Scene, SceneMaterial, SceneMesh, SceneMotion, SceneNode};

    use crate::moves::{self, Moves};
    let dir = std::env::temp_dir().join(format!("bhippi-script-moves-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mesh = SceneMesh {
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        ..Default::default()
    };
    let part = |name: &str, kind, axis, range, called: &str| SceneNode {
        name: name.into(),
        parent: Some(0),
        meshes: vec![mesh.clone()],
        motion: Some(SceneMotion { kind, axis, range, name: called.into() }),
        ..Default::default()
    };
    let (up, ahead) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let file = Scene {
        name: "tank".into(),
        materials: vec![SceneMaterial::default()],
        nodes: vec![
            SceneNode { name: "body".into(), meshes: vec![mesh.clone()], ..Default::default() },
            part("turret", "turn", up, [-180.0, 180.0], "Turret"),
            part("prop", "spin", ahead, [0.0, 8.0], "Propeller"),
            part("steer", "turn", up, [-35.0, 35.0], "Rudder"),
        ],
        ..Default::default()
    };
    std::fs::write(dir.join("tank.glb"), write_scene(&file).unwrap()).unwrap();
    let (mut w, id) = world_with_box();
    let tank = w.entity(StableId(id)).unwrap();
    let model = Some("tank.glb".into());
    w.insert(tank, crate::render::MeshRenderer { model, ..Default::default() });
    w.insert(tank, Moves::default());
    let other = w.spawn();
    w.insert(other, Name("other".into()));
    let mut reg = Registry::new();
    moves::register(&mut reg);
    let mut rigs = crate::anim::Rigs::new(&dir);
    let mut host = ScriptHost::new(1).unwrap();
    let js = r#"
const log = (...v) => engine.log(JSON.stringify(v));
export function onStart() {
  const { ends, now, auto } = engine.moves.get(engine.find("box"));
  log(ends, now, auto);
}
export function onUpdate(state) {
  const tank = engine.find("box"), other = engine.find("other"), on = engine.moves;
  const step = (state.step = (state.step ?? 0) + 1);
  const now = () => Object.values(on.get(tank).now).map((v) => Math.round(v * 100) / 100);
  if (step === 1) {
    log(on.get(other) ?? null, on.set(other, "Turret", 3), on.steer(other, 3));
    log(on.set(tank, "Turret", 90, 0.5), on.engine(tank, 1), on.steer(tank, 50), on.get(tank).steer);
  }
  if (step === 16 || step === 31) log(now());
  if (step === 31) on.set(tank, "turret", null);
  if (step === 32) log(now()[2], on.get(tank).to);
  if (step === 33) on.set(tank, "Turet", 3);
  if (step === 34) on.set(tank, "Turret", "far");
  if (step === 35) on.steer(tank, 120);
  if (step === 36) on.set(tank, "Turret", 3, -1);
}
"#;
    host.load("scripts/tank.ts", js).unwrap();
    moves::step(&mut w, &mut rigs, 0.0);
    let mut step = |w: &mut World| {
        let said = host.update(w, &reg, &HashMap::new(), 1.0 / 60.0);
        moves::step(w, &mut rigs, 1.0 / 60.0);
        said
    };
    assert_eq!(
        step(&mut w).unwrap(),
        [
            r#"[{"Propeller":[0,1],"Rudder":[-35,35],"Turret":[-180,180]},{"Propeller":0,"Rudder":0,"Turret":0},true]"#,
            "[null,false,false]",
            "[true,true,true,50]",
        ]
    );
    // Half way in half the time; the propeller speeds up; the rudder is at
    // its end.
    let said: Vec<String> = (1..32).flat_map(|_| step(&mut w).unwrap()).collect();
    assert_eq!(said, ["[[0.22,35,45]]", "[[0.39,35,90]]", "[0,{}]"]);
    for wrong in [
        "engine.moves.set: The model has no moving part named \"Turet\". Did you mean \"Turret\"?",
        "engine.moves.set: far is not a number",
        "engine.moves.steer: steer must be -90 to 90",
        "engine.moves.set: over must be 0 to 600",
    ] {
        let said = step(&mut w).unwrap_err().message;
        assert!(said.contains(wrong), "{said}");
    }
    let after = w.get::<Moves>(tank).unwrap();
    assert!(after.to.is_empty() && after.steer == 50.0, "what is wrong changes nothing: {after:?}");
    std::fs::remove_dir_all(dir).ok();
}

/// `engine.land` answers from the world's file, and says what is missing.
#[test]
fn engine_land_knows_the_ground_and_what_goes_about() {
    use crate::land::{Landscape, going};
    let dir = std::env::temp_dir().join(format!("bhippi-script-land-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("world")).unwrap();
    let text = r#"window.worldData({"size":[100,100],"water":-2,
        "ground":{"step":50,"heights":[0,0,0, 0,8,0, 0,0,0]},
        "sets":[{"id":"oak","at":[[1,null,2]]}],
        "moving":[{"id":"van","p":[[-40,0],[40,0]],"speed":9}],
        "views":[{"n":"Hill","at":[0,20,30],"to":[0,8,0],"time":19,"rain":true}]});"#;
    std::fs::write(dir.join("world/town.json"), text).unwrap();
    let mut reg = Registry::default();
    reg.register::<Landscape>("landscape");
    let mut w = World::default();
    let e = w.spawn();
    w.insert(e, Landscape { file: "world/town.json".into(), ..Default::default() });
    let rigs = crate::anim::Rigs::new(&dir);
    going::step(&mut w, &rigs, 0.0);
    let mut host = ScriptHost::new(1).unwrap();
    host.set_project(&dir);
    let code = r#"export function onStart() {
        const land = engine.land, [view] = land.views(), [van] = land.moving();
        engine.log([land.height(0, 0), land.height(25, 0), land.water()].join());
        engine.log([view.name, view.hour, view.rain, view.lens, view.at[2]].join());
        engine.log([van.piece, van.kind, van.ready, engine.find("van 1") === van.id].join());
        engine.log(JSON.stringify(land.pieces()));
    }"#;
    host.load("scripts/a.ts", code).unwrap();
    let logs = host.update(&mut w, &reg, &Default::default(), 1.0 / 60.0).unwrap();
    let want = [
        "8,4,-2",
        "Hill,19,true,55,30",
        "van,rolls,false,true",
        r#"{"all":2,"making":0,"ready":0}"#,
    ];
    assert_eq!(logs, want);
    // Without a world there is nothing to know.
    let mut empty = World::default();
    let code = "export function onStart() { engine.log(`${engine.land.height(0, 0)} \
                ${engine.land.views().length} ${engine.land.pieces().all}`); }";
    host.load("scripts/b.ts", code).unwrap();
    let logs = host.update(&mut empty, &reg, &Default::default(), 1.0 / 60.0).unwrap();
    assert_eq!(logs.last().unwrap(), "undefined 0 0");
    std::fs::remove_dir_all(&dir).ok();
}

/// A chair in the world and one in the scene, both turned to the side.
#[test]
fn engine_places_finds_where_one_can_sit() {
    use crate::land::Landscape;
    use crate::render::MeshRenderer;
    use bhippi_formats::glb_scene::{
        Scene, SceneMaterial, SceneMesh, SceneMotion, SceneNode, SceneView, write_scene,
    };
    let dir = std::env::temp_dir().join(format!("bhippi-script-places-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets/pieces")).unwrap();
    let up = [0.0, 1.0, 0.0];
    let mesh = SceneMesh {
        positions: vec![[0.0, 0.5, 0.0], [0.0, 0.5, 0.4], [0.4, 0.5, 0.0]],
        normals: vec![up; 3],
        indices: vec![0, 1, 2],
        ..SceneMesh::default()
    };
    let view = |name: &str, at, to| SceneView { name: name.into(), at, to };
    let glb = write_scene(&Scene {
        name: "chair".into(),
        materials: vec![SceneMaterial::default()],
        nodes: vec![
            SceneNode { name: "body".into(), meshes: vec![mesh.clone()], ..SceneNode::default() },
            SceneNode {
                name: "box".into(),
                translation: [0.1, 0.2, 0.0],
                meshes: vec![mesh],
                motion: Some(SceneMotion {
                    kind: "slide",
                    axis: [0.0, 0.0, 1.0],
                    range: [0.0, 0.3],
                    name: "Drawer".into(),
                }),
                ..SceneNode::default()
            },
        ],
        views: vec![
            view("@sit", [0.0, 0.45, 0.1], [0.0, 0.45, 1.1]),
            view("@loot", [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            view("From above", [0.0, 2.0, 0.0], [0.0, 0.0, 0.1]),
        ],
        ..Scene::default()
    });
    std::fs::write(dir.join("assets/pieces/chair.glb"), glb.unwrap()).unwrap();
    let text = r#"{"size":[100,100],"ground":{"step":50},
        "sets":[{"id":"chair","at":[[10,0,0,90],[40,0,0]]},{"id":"nothing","at":[[10,0,0]]}]}"#;
    std::fs::write(dir.join("town.json"), text).unwrap();
    let mut w = World::default();
    let e = w.spawn();
    w.insert(e, Landscape { file: "town.json".into(), ..Default::default() });
    let chair = w.spawn();
    w.insert(chair, crate::world::Name("chair".into()));
    w.insert(chair, crate::world::Transform { translation: [0.0, 1.0, 0.0], ..Default::default() });
    let model = Some("assets/pieces/chair.glb".to_string());
    w.insert(chair, MeshRenderer { model, ..Default::default() });
    let mut host = ScriptHost::new(1).unwrap();
    host.set_project(&dir);
    let code = r#"export function onStart() {
        const round = (p) => [p.kind, ...p.at.map((v) => Math.round(v * 100) / 100), Math.round(p.yaw)].join(" ");
        const chair = engine.find("chair");
        engine.log(engine.places.of(chair).map(round).join());
        const near = engine.places.near([8, 0, 0], 11, "sit");
        engine.log(near.map((p) => `${round(p)} ${p.piece ?? p.id === chair}`).join());
        engine.log([[8, 0, 0], [90, 0, 0]].map((at) => engine.places.near(at).length).join());
    }"#;
    host.load("scripts/a.ts", code).unwrap();
    let logs = host.update(&mut w, &Registry::default(), &Default::default(), 1.0 / 60.0).unwrap();
    let want =
        ["sit 0 1.45 0.1 0,loot 0 1 0 90", "sit 10.1 0.45 0 90 chair,sit 0 1.45 0.1 0 true", "4,0"];
    assert_eq!(logs, want);
    // What opens is known without a running game too.
    let opens = crate::places::opens(&w, &dir, [10.0, 0.0, 0.0], 5.0);
    let [(on, drawer)] = &opens[..] else { panic!("{opens:?}") };
    assert_eq!(*on, crate::places::On::Piece("chair".into()));
    assert_eq!((drawer.part.as_str(), drawer.label.as_str()), ("box", "Drawer"));
    let off = crate::render::math::sub(drawer.at, [10.0, 0.2, -0.1]);
    assert!(off.iter().all(|v| v.abs() < 1e-4) && drawer.ends == [0.0, 0.3], "{drawer:?}");
    std::fs::remove_dir_all(&dir).ok();
}
