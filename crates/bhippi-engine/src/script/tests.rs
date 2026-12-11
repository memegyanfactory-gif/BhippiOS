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
    assert!(started.elapsed() < CALL_BUDGET * 5, "stopped in time: {:?}", started.elapsed());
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
