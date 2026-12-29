use serde_json::{Value, json};

use super::*;
use crate::world::{Name, SceneComponent, Transform};

#[derive(
    Clone,
    Copy,
    PartialEq,
    Debug,
    Default,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
struct Health {
    hp: i32,
}

impl SceneComponent for Health {}

fn registry() -> Registry {
    let mut r = Registry::new();
    r.register::<Health>("health");
    r
}

/// One realistic file of each kind (paths decide the kind).
fn examples() -> Vec<(&'static str, Value)> {
    vec![
        (
            "game.json",
            json!({ "$schema": FileKind::Game.schema_url(), "version": 1, "name": "Coin Run",
                    "dimension": "3d", "start_scene": "scenes/level-1.scene.json",
                    "targets": ["windows", "android"], "quality": "medium", "engine": "0.1.21" }),
        ),
        (
            "scenes/level-1.scene.json",
            json!({ "version": 1, "entities": [
                { "id": 1, "name": "Level 1" },
                { "id": 2, "parent": 1, "name": "Player",
                  "components": { "transform": { "translation": [0.0, 1.0, 0.0] }, "health": { "hp": 3 } } } ] }),
        ),
        (
            "prefabs/coin.prefab.json",
            json!({ "version": 1, "entities": [
                { "id": 1, "name": "Coin", "components": { "transform": { "scale": [0.5, 0.5, 0.5] } } },
                { "id": 2, "parent": 1, "name": "Sparkle" } ] }),
        ),
        (
            "ui/hud.ui.json",
            json!({ "version": 1, "root": { "id": "hud", "kind": "panel", "anchor": "stretch", "children": [
                { "id": "score", "kind": "text", "anchor": "top-left", "offset": [16.0, 16.0], "text": "0", "font_size": 24.0 },
                { "id": "pause", "kind": "button", "anchor": "top-right", "size": [48.0, 48.0],
                  "image": "assets/sprites/pause.png", "on_click": "scripts/hud.ts#pause" } ] } }),
        ),
        (
            "materials/gold.mat.json",
            json!({ "version": 1, "base_color": [1.0, 0.78, 0.34, 1.0], "metallic": 1.0, "roughness": 0.25 }),
        ),
        (
            "plan.json",
            json!({ "version": 1, "summary": "Collect coins. Windows and Android. Arrows or touch.", "size": "M",
                    "requirements": [ { "id": "G-R1", "text": "When the player touches a coin, the score increases by 1." } ],
                    "content": [ { "name": "coin", "kind": "prop", "source": "make" } ],
                    "art": { "style": "toon", "palette": ["#ffcc33"], "lighting": "studio HDRI" },
                    "structure": ["scenes/level-1.scene.json", "scripts/coin.ts"],
                    "budgets": { "fps": 60, "triangles": 200000, "texture_mb": 128 },
                    "phases": [ { "id": "P1", "name": "Skeleton", "requirements": ["G-R1"],
                                  "tasks": [ { "id": "P1.1", "text": "Grey-box level", "status": "doing" } ],
                                  "tests": [ { "id": "T1", "file": "tests/coins.test.ts", "requirements": ["G-R1"], "locked": true } ] } ],
                    "open_questions": [] }),
        ),
    ]
}

fn validator(kind: FileKind, reg: &Registry) -> jsonschema::Validator {
    jsonschema::validator_for(&schema(kind, reg)).expect("a usable schema")
}

#[test]
fn file_kinds_come_from_names() {
    assert_eq!(FileKind::of("game.json"), Some(FileKind::Game));
    assert_eq!(FileKind::of(r"C:\games\run\plan.json"), Some(FileKind::Plan));
    assert_eq!(FileKind::of("scenes/Level-1.Scene.json"), Some(FileKind::Scene));
    assert_eq!(FileKind::of("prefabs/coin.prefab.json"), Some(FileKind::Prefab));
    assert_eq!(FileKind::of("ui/hud.ui.json"), Some(FileKind::Ui));
    assert_eq!(FileKind::of("materials/gold.mat.json"), Some(FileKind::Material));
    assert_eq!(FileKind::of("scripts/coin.ts"), None);
    assert_eq!(FileKind::of("notes.json"), None);
}

/// B3 (part): every kind has a valid draft 2020-12 schema naming itself and
/// its current version; scenes and prefabs list every registered component.
#[test]
fn every_kind_has_a_valid_schema() {
    let reg = registry();
    for kind in FileKind::ALL {
        let s = schema(kind, &reg);
        assert!(jsonschema::meta::is_valid(&s), "{} schema is not valid JSON Schema", kind.name());
        assert_eq!(s["$id"], json!(kind.schema_url()));
        assert_eq!(s["properties"]["version"]["const"], json!(kind.version()));
    }
    let scene = schema(FileKind::Scene, &reg);
    let comps = &scene["$defs"]["Entity"]["properties"]["components"]["properties"];
    assert!(comps.get("transform").is_some() && comps.get("health").is_some(), "{comps}");
}

/// B3 (part): the example of each kind passes both the engine's check and
/// its schema.
#[test]
fn examples_pass_the_check_and_the_schema() {
    let reg = registry();
    let migrations = Migrations::new();
    for (path, doc) in examples() {
        let kind = FileKind::of(path).unwrap();
        let text = serde_json::to_string_pretty(&doc).unwrap();
        let checked =
            check_file(path, &text, &reg, &migrations).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(checked.kind, kind);
        assert_eq!(checked.migrated_from, None);
        let errors: Vec<String> =
            validator(kind, &reg).iter_errors(&doc).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "{path} fails its schema: {errors:?}");
    }
}

/// The schemas and the engine's check agree: each broken file fails both.
#[test]
fn broken_files_fail_the_check_and_the_schema_alike() {
    let reg = registry();
    let migrations = Migrations::new();
    let examples = examples();
    let base = |path: &str| examples.iter().find(|(p, _)| *p == path).unwrap().1.clone();
    let mut broken: Vec<(&str, Value)> = Vec::new();
    let mut d = base("game.json");
    d["dimention"] = json!("3d"); // a typo: unknown field
    broken.push(("game.json", d));
    let mut d = base("game.json");
    d["dimension"] = json!("4d"); // not one of the choices
    broken.push(("game.json", d));
    let mut d = base("game.json");
    d.as_object_mut().unwrap().remove("start_scene"); // a required field missing
    broken.push(("game.json", d));
    let mut d = base("scenes/level-1.scene.json");
    d["entities"][1]["components"]["helth"] = json!({ "hp": 1 });
    broken.push(("scenes/level-1.scene.json", d));
    let mut d = base("scenes/level-1.scene.json");
    d["entities"][1]["components"]["health"] = json!({ "hp": "lots" });
    broken.push(("scenes/level-1.scene.json", d));
    let mut d = base("scenes/level-1.scene.json");
    d["entities"][0]["id"] = json!(0);
    broken.push(("scenes/level-1.scene.json", d));
    let mut d = base("ui/hud.ui.json");
    d["root"]["children"][0]["anchor"] = json!("middle");
    broken.push(("ui/hud.ui.json", d));
    let mut d = base("materials/gold.mat.json");
    d["base_color"] = json!([1.0, 0.5]);
    broken.push(("materials/gold.mat.json", d));
    let mut d = base("plan.json");
    d["requirements"][0]["status"] = json!("finished");
    broken.push(("plan.json", d));
    let mut d = base("prefabs/coin.prefab.json");
    d["entities"] = json!([]);
    broken.push(("prefabs/coin.prefab.json", d));
    for (path, doc) in broken {
        let kind = FileKind::of(path).unwrap();
        let text = doc.to_string();
        let engine = check_file(path, &text, &reg, &migrations);
        let schema_ok = validator(kind, &reg).is_valid(&doc);
        assert!(engine.is_err(), "{path}: the engine accepted {text}");
        assert!(!schema_ok, "{path}: the schema accepted {text}");
    }
}

#[test]
fn a_prefab_has_one_root() {
    let reg = registry();
    let text = json!({ "version": 1, "entities": [ { "id": 1 }, { "id": 2 } ] }).to_string();
    let e = check_file("prefabs/two.prefab.json", &text, &reg, &Migrations::new()).unwrap_err();
    assert_eq!(e.code, "prefab_roots");
}

/// B4: a file one version older is brought forward automatically; a file
/// from a newer engine is refused naming both versions.
#[test]
fn older_files_migrate_forward_and_newer_ones_are_refused() {
    // As if game files were at version 2, where `title` became `name`.
    fn title_to_name(mut v: Value) -> Result<Value, String> {
        let obj = v.as_object_mut().ok_or("not an object")?;
        let title = obj.remove("title").ok_or("no \"title\" to rename")?;
        obj.insert("name".into(), title);
        Ok(v)
    }
    let mut m = Migrations::new();
    m.add(FileKind::Game, 1, title_to_name);
    let old = json!({ "version": 1, "title": "Coin Run", "dimension": "2d", "start_scene": "s.scene.json",
                      "targets": ["web"], "engine": "0.1.0" });
    let (new, from) = m.migrate(FileKind::Game, 2, old, "game.json").expect("migrates");
    assert_eq!(from, Some(1));
    assert_eq!(new["version"], json!(2));
    assert_eq!(new["name"], json!("Coin Run"));
    assert!(new.get("title").is_none());
    let typed: GameFile = serde_json::from_value(new).expect("fits the type after migration");
    assert_eq!(typed.name, "Coin Run");

    // A step that cannot apply says why and where.
    let e = m
        .migrate(FileKind::Game, 2, json!({ "version": 1, "name": "x" }), "game.json")
        .unwrap_err();
    assert_eq!(e.code, "migration_failed");
    assert!(e.message.contains("title"), "{}", e.message);
    // No step for a version gap.
    let e = Migrations::new()
        .migrate(FileKind::Game, 3, json!({ "version": 1 }), "game.json")
        .unwrap_err();
    assert_eq!(e.code, "no_migration");

    // A newer file, through the real check: both versions named.
    let reg = registry();
    let newer = json!({ "version": 2, "name": "x" }).to_string();
    let e = check_file("game.json", &newer, &reg, &Migrations::new()).unwrap_err();
    assert_eq!(e.code, "newer_version");
    assert!(e.message.contains("version 2") && e.message.contains("version 1"), "{}", e.message);
    let e = check_file("ui/a.ui.json", "{\"root\":{}}", &reg, &Migrations::new()).unwrap_err();
    assert_eq!(e.code, "no_version");
}

#[test]
fn check_errors_point_at_the_line() {
    let reg = registry();
    let text = "{\n  \"version\": 1,\n  \"base_colour\": [1, 1, 1, 1]\n}";
    let e = check_file("materials/m.mat.json", text, &reg, &Migrations::new()).unwrap_err();
    assert_eq!(e.code, "bad_value");
    assert!(e.location.starts_with("materials/m.mat.json:3:"), "{}", e.location);
    assert!(e.message.contains("base_colour"), "{}", e.message);
    let text = "{\"version\":1,\"root\":{\"kind\":\"panel\",\"id\":\"r\",\"offset\":[0,0,0,0]}}";
    let e = check_file("ui/a.ui.json", text, &reg, &Migrations::new()).unwrap_err();
    assert!(e.message.contains("a list has more values than fit at line 1"), "{}", e.message);
    let _ = (Name::default(), Transform::default());
}
