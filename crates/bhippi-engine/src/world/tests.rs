use std::collections::HashMap;

use super::*;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
struct Health(i32);

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
struct Speed(f32);

#[test]
fn handles_of_despawned_entities_never_reach_the_next_one() {
    let mut w = World::new();
    let a = w.spawn();
    w.insert(a, Health(5));
    assert!(w.despawn(a));
    let b = w.spawn(); // reuses a's slot
    assert!(!w.is_alive(a));
    assert!(w.is_alive(b));
    assert_eq!(w.get::<Health>(a), None);
    assert_eq!(w.insert(a, Health(1)), None, "a dead handle writes nothing");
    assert_eq!(w.get::<Health>(b), None);
    assert_ne!(w.stable_id(b), Some(StableId(1)), "stable IDs are never reused");
}

#[test]
fn stable_ids_are_unique_and_found_again() {
    let mut w = World::new();
    let a = w.spawn();
    let b = w.spawn_with_id(StableId(40)).unwrap();
    let c = w.spawn();
    assert_eq!(w.stable_id(a), Some(StableId(1)));
    assert_eq!(w.stable_id(c), Some(StableId(41)), "fresh IDs continue past loaded ones");
    assert_eq!(w.entity(StableId(40)), Some(b));
    let err = w.spawn_with_id(StableId(40)).unwrap_err();
    assert_eq!(err.code, "duplicate_id");
    assert!(err.fix.contains("42"), "{}", err.fix);
}

/// B2: a reader sees exactly what was added, changed and removed since its
/// last read, with adds, changes and removes in one frame, and two readers
/// each see every write once.
#[test]
fn readers_see_exactly_the_changes_since_their_last_read() {
    let mut w = World::new();
    let (a, b, c) = (w.spawn(), w.spawn(), w.spawn());
    w.insert(a, Health(1));
    w.insert(b, Health(2));
    let mut physics = ChangeCursor::default();
    let mut ui = ChangeCursor::default();

    let first = w.read_changes::<Health>(&mut physics);
    assert_eq!(sorted(first.added), sorted(vec![a, b]));
    assert!(first.changed.is_empty() && first.removed.is_empty());

    // One frame: c gains health, a's changes, b loses it.
    w.insert(c, Health(3));
    w.get_mut::<Health>(a).unwrap().0 = 10;
    w.remove::<Health>(b);
    let ch = w.read_changes::<Health>(&mut physics);
    assert_eq!(ch.added, vec![c]);
    assert_eq!(ch.changed, vec![a]);
    assert_eq!(ch.removed, vec![b]);

    // Nothing new for physics; the UI reader still sees everything once.
    assert_eq!(w.read_changes::<Health>(&mut physics), Changes::default());
    let ui1 = w.read_changes::<Health>(&mut ui);
    assert_eq!(sorted(ui1.added), sorted(vec![a, c]), "a was added before ui's first read");
    assert!(ui1.removed.is_empty(), "ui never saw b's health, so it hears nothing of it");

    // A write after a reader ran in the same frame reaches it next time.
    w.get_mut::<Health>(c).unwrap().0 = 4;
    assert_eq!(w.read_changes::<Health>(&mut ui).changed, vec![c]);
    assert_eq!(w.read_changes::<Health>(&mut physics).changed, vec![c]);

    // Despawning counts as removal; a reading only an unrelated type sees nothing.
    w.despawn(a);
    assert_eq!(w.read_changes::<Health>(&mut physics).removed, vec![a]);
    let mut other = ChangeCursor::default();
    assert_eq!(w.read_changes::<Speed>(&mut other), Changes::default());

    // Trimming up to the slowest reader (ui, which last read before a was
    // despawned) keeps what that reader still needs.
    w.trim_removed(ui);
    assert_eq!(
        w.read_changes::<Health>(&mut ui).removed,
        vec![a],
        "a's removal is newer than ui's cursor"
    );
}

fn sorted(mut v: Vec<Entity>) -> Vec<Entity> {
    v.sort();
    v
}

/// The storage against a plain map under thousands of random operations.
#[test]
fn storage_matches_a_simple_model_under_random_operations() {
    let mut w = World::new();
    let mut model: HashMap<StableId, Option<i32>> = HashMap::new();
    let mut live: Vec<Entity> = Vec::new();
    let mut x: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for step in 0..20_000 {
        let r = next();
        match r % 6 {
            0 | 1 => {
                let e = w.spawn();
                model.insert(w.stable_id(e).unwrap(), None);
                live.push(e);
            }
            2 if !live.is_empty() => {
                let e = live[(r >> 8) as usize % live.len()];
                let v = (r >> 20) as i32;
                w.insert(e, Health(v));
                model.insert(w.stable_id(e).unwrap(), Some(v));
            }
            3 if !live.is_empty() => {
                let e = live[(r >> 8) as usize % live.len()];
                w.remove::<Health>(e);
                model.insert(w.stable_id(e).unwrap(), None);
            }
            4 if !live.is_empty() => {
                let i = (r >> 8) as usize % live.len();
                let e = live.swap_remove(i);
                model.remove(&w.stable_id(e).unwrap());
                w.despawn(e);
            }
            _ if !live.is_empty() => {
                let e = live[(r >> 8) as usize % live.len()];
                if let Some(h) = w.get_mut::<Health>(e) {
                    h.0 += 1;
                    *model.get_mut(&w.stable_id(e).unwrap()).unwrap() = Some(h.0);
                }
            }
            _ => {}
        }
        if step % 997 == 0 {
            for e in &live {
                let id = w.stable_id(*e).unwrap();
                assert_eq!(w.get::<Health>(*e).map(|h| h.0), model[&id], "step {step}");
            }
            assert_eq!(w.query::<Health>().count(), model.values().filter(|v| v.is_some()).count());
            assert_eq!(w.len(), live.len());
        }
    }
}

#[test]
fn the_tree_keeps_order_refuses_cycles_and_despawns_subtrees() {
    let mut w = World::new();
    let root = w.spawn();
    let (a, b, c) = (w.spawn(), w.spawn(), w.spawn());
    w.set_parent(a, Some(root), None).unwrap();
    w.set_parent(b, Some(root), None).unwrap();
    w.set_parent(c, Some(root), Some(0)).unwrap();
    assert_eq!(w.children(root), &[c, a, b]);
    assert_eq!(w.roots(), &[root]);
    let grand = w.spawn();
    w.set_parent(grand, Some(a), None).unwrap();
    assert_eq!(w.walk(), vec![root, c, a, grand, b]);

    w.insert(root, Name("Level".into()));
    let err = w.set_parent(root, Some(grand), None).unwrap_err();
    assert_eq!(err.code, "cycle");
    assert!(err.message.contains("Level"), "{}", err.message);
    assert_eq!(w.parent(root), None, "a refused move changes nothing");

    // Back to the roots, then the subtree goes with its parent.
    w.set_parent(c, None, None).unwrap();
    assert_eq!(w.roots(), &[root, c]);
    w.despawn(a);
    assert!(!w.is_alive(grand));
    assert_eq!(w.children(root), &[b]);
    assert_eq!(w.walk(), vec![root, b, c]);
}

#[test]
fn world_matrices_compose_down_the_tree() {
    let mut w = World::new();
    let parent = w.spawn();
    let child = w.spawn();
    w.set_parent(child, Some(parent), None).unwrap();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    // The parent turns 90° about Z and moves +X; the child sits 1 along its X.
    w.insert(
        parent,
        Transform {
            translation: [5.0, 0.0, 0.0],
            rotation: [0.0, 0.0, half, half],
            ..Default::default()
        },
    );
    w.insert(child, Transform { translation: [1.0, 0.0, 0.0], ..Default::default() });
    let m = w.world_matrix(child);
    assert!((m[3][0] - 5.0).abs() < 1e-5 && (m[3][1] - 1.0).abs() < 1e-5, "{:?}", m[3]);
}

impl SceneComponent for Health {}
impl SceneComponent for Speed {
    fn check(&self) -> Result<(), String> {
        if self.0.is_finite() { Ok(()) } else { Err("speed must be finite".into()) }
    }
}

fn sample() -> (World, Registry) {
    let mut reg = Registry::new();
    reg.register::<Health>("health");
    reg.register::<Speed>("speed");
    let mut w = World::new();
    let level = w.spawn();
    w.insert(level, Name("Level 1".into()));
    let player = w.spawn();
    w.insert(player, Name("Player".into()));
    w.insert(player, Transform { translation: [1.5, 0.0, -2.25], ..Default::default() });
    w.insert(player, Health(3));
    w.insert(player, Speed(4.2));
    w.set_parent(player, Some(level), None).unwrap();
    let coin = w.spawn();
    w.insert(
        coin,
        Transform {
            translation: [0.1, 0.2, 0.3],
            rotation: [0.0, 0.38268343, 0.0, 0.9238795],
            scale: [0.5; 3],
        },
    );
    w.set_parent(coin, Some(level), None).unwrap();
    let sky = w.spawn();
    w.insert(sky, Name("Sky".into()));
    (w, reg)
}

/// B1: stable IDs, names, components and order survive save and load, and
/// a scene saved, loaded and saved again is byte-identical.
#[test]
fn scenes_round_trip_byte_for_byte() {
    let (w, reg) = sample();
    let text = save_scene(&w, &reg).unwrap();
    let loaded = load_scene(&text, &reg, "scenes/level-1.scene.json").expect("loads");
    assert_eq!(save_scene(&loaded, &reg).unwrap(), text, "save → load → save changes nothing");
    let player = loaded.entity(StableId(2)).expect("id kept");
    assert_eq!(loaded.name_of(player), "Player");
    assert_eq!(loaded.get::<Health>(player), Some(&Health(3)));
    assert_eq!(loaded.get::<Speed>(player), Some(&Speed(4.2)));
    assert_eq!(loaded.parent(player), loaded.entity(StableId(1)));
    let order: Vec<u64> = loaded.walk().iter().map(|e| loaded.stable_id(*e).unwrap().0).collect();
    assert_eq!(order, vec![1, 2, 3, 4]);
    // New entities continue after the loaded IDs.
    let mut more = loaded;
    let e = more.spawn();
    assert_eq!(more.stable_id(e), Some(StableId(5)));
    // Components come out in name order, with short numbers.
    let h = text.find("\"health\"").unwrap();
    let s = text.find("\"speed\"").unwrap();
    let t = text.find("\"transform\"").unwrap();
    assert!(h < s && s < t);
    assert!(text.contains("[0.1,0.2,0.3]"), "{text}");
    assert!(text.contains("4.2") && !text.contains("4.19999"), "{text}");
}

/// A tree hundreds of levels deep saves and loads (the file is flat).
#[test]
fn deep_trees_round_trip() {
    let reg = Registry::new();
    let mut w = World::new();
    let mut parent = w.spawn();
    for _ in 0..500 {
        let e = w.spawn();
        w.set_parent(e, Some(parent), None).unwrap();
        parent = e;
    }
    let text = save_scene(&w, &reg).unwrap();
    let loaded = load_scene(&text, &reg, "deep.scene.json").expect("a deep tree loads");
    assert_eq!(save_scene(&loaded, &reg).unwrap(), text);
    let deepest = loaded.entity(StableId(501)).unwrap();
    let mut depth = 0;
    let mut up = loaded.parent(deepest);
    while let Some(p) = up {
        depth += 1;
        up = loaded.parent(p);
    }
    assert_eq!(depth, 500);
}

/// Entries may come in any order; saving puts them in tree order.
#[test]
fn scenes_load_in_any_order() {
    let reg = Registry::new();
    let text = r#"{"version":1,"entities":[
        {"id":3,"parent":1,"name":"b"},
        {"id":2,"parent":1,"name":"a"},
        {"id":1,"name":"root"},
        {"id":4,"parent":2}]}"#;
    let w = load_scene(text, &reg, "x").unwrap();
    let root = w.entity(StableId(1)).unwrap();
    let names: Vec<String> = w.children(root).iter().map(|c| w.name_of(*c)).collect();
    assert_eq!(names, vec!["b", "a"], "children keep the order they appear in");
    let canonical = save_scene(&w, &reg).unwrap();
    let again = load_scene(&canonical, &reg, "x").unwrap();
    let ids: Vec<u64> = again.walk().iter().map(|e| again.stable_id(*e).unwrap().0).collect();
    assert_eq!(ids, vec![1, 3, 2, 4]);
}

#[test]
fn removed_then_added_again_is_a_change_and_a_flash_is_nothing() {
    let mut w = World::new();
    let (a, b) = (w.spawn(), w.spawn());
    w.insert(a, Health(1));
    let mut c = ChangeCursor::default();
    w.read_changes::<Health>(&mut c);
    // a loses and regains health; b gains and loses it, all in one frame.
    w.remove::<Health>(a);
    w.insert(a, Health(2));
    w.insert(b, Health(5));
    w.remove::<Health>(b);
    let ch = w.read_changes::<Health>(&mut c);
    assert_eq!(ch.changed, vec![a]);
    assert!(ch.added.is_empty() && ch.removed.is_empty(), "{ch:?}");
    // A reader that never saw a sees it as added, not removed.
    let mut fresh = ChangeCursor::default();
    let ch = w.read_changes::<Health>(&mut fresh);
    assert_eq!(ch.added, vec![a]);
    assert!(ch.removed.is_empty());
}

#[test]
fn bad_values_are_refused_on_save_and_on_load() {
    let (mut w, reg) = sample();
    let player = w.entity(StableId(2)).unwrap();
    w.get_mut::<Transform>(player).unwrap().translation[0] = f32::NAN;
    let e = save_scene(&w, &reg).unwrap_err();
    assert_eq!(e.code, "bad_value");
    assert!(e.location.contains("Player") && e.location.contains("transform"), "{}", e.location);
    assert!(e.message.contains("finite"), "{}", e.message);

    let load = |text: &str| load_scene(text, &reg, "s").err().expect("an error");
    let e = load(
        r#"{"version":1,"entities":[{"id":1,"components":{"transform":{"translation":[0,null,0]}}}]}"#,
    );
    assert_eq!(e.code, "bad_value");
    let e = load(
        r#"{"version":1,"entities":[{"id":1,"components":{"transform":{"tranlation":[1,2,3]}}}]}"#,
    );
    assert_eq!(e.code, "bad_value");
    assert!(
        e.message.contains("tranlation"),
        "a typo inside a component is reported: {}",
        e.message
    );
    let e = load(
        r#"{"version":1,"entities":[{"id":1,"components":{"transform":{"rotation":[0,0,0,0]}}}]}"#,
    );
    assert!(e.message.contains("quaternion"), "{}", e.message);
    let e = load(r#"{"version":1,"entities":[{"id":18446744073709551615}]}"#);
    assert_eq!(e.code, "bad_id");
    let e = load(r#"{"version":1,"entities":[{"id":1,"name":""}]}"#);
    assert_eq!(e.code, "bad_value");
}

#[test]
fn scene_mistakes_come_back_as_actionable_errors() {
    let (_, reg) = sample();
    let file = "scenes/a.scene.json";
    let err = |text: &str| load_scene(text, &reg, file).err().expect("an error");

    let e = err(r#"{"version":1,"entities":[{"id":1},{"id":2,"components":{"helth": 3}}]}"#);
    assert_eq!(e.code, "unknown_component");
    assert_eq!(e.location, "scenes/a.scene.json:/entities/1/components/helth");
    assert_eq!(e.did_you_mean, vec!["health"]);
    assert_eq!(e.fix, "Rename the key to 'health'.");

    let e = err(r#"{"version":1,"entities":[{"id":1},{"id":1}]}"#);
    assert_eq!(e.code, "duplicate_id");
    assert_eq!(e.location, "scenes/a.scene.json:/entities/1/id");

    let e = err(r#"{"version":1,"entities":[{"id":1,"components":{"health":"lots"}}]}"#);
    assert_eq!(e.code, "bad_value");

    let e = err(r#"{"version":1,"entities":[{"id":1,"parnet":2}]}"#);
    assert_eq!(e.code, "unknown_field");
    assert_eq!(e.did_you_mean, vec!["parent"]);

    let e = err(r#"{"version":1,"entities":[{"id":1,"parent":9}]}"#);
    assert_eq!(e.code, "no_parent");
    assert_eq!(e.location, "scenes/a.scene.json:/entities/0/parent");

    let e = err(r#"{"version":1,"entities":[{"id":1,"parent":2},{"id":2,"parent":1}]}"#);
    assert_eq!(e.code, "cycle");

    let e = err(r#"{"version":9,"entities":[]}"#);
    assert_eq!(e.code, "newer_version");
    assert!(e.message.contains('9') && e.message.contains('1'));

    let e = err("{\"version\":1,\n \"entities\": [ }");
    assert_eq!(e.code, "bad_json");
    assert!(e.location.starts_with("scenes/a.scene.json:2:"), "{}", e.location);
}
