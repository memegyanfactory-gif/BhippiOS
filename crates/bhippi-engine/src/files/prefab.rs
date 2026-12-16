//! Prefab instances in scenes (engine plan §5.4, G4.9). An entity of a scene
//! may say which prefab it is an instance of and what differs on it:
//!
//! ```json
//! { "id": 4, "name": "Crate A", "prefab": "prefabs/crate.prefab.json",
//!   "components": { "transform": { "translation": [2, 0, 0] } },
//!   "overrides": { "2": { "mesh": { "surface": { "roughness": 0.1 } } } } }
//! ```
//!
//! `components` differ on the prefab's root, `overrides` on its other
//! entities by their id in the prefab. Only what is written there differs:
//! the rest follows the prefab. A null leaves a value out.
//!
//! The instance keeps its id for the root. The entities below get ids made
//! from both ids, so they are the same at every load.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::world::{EngineError, Registry, StableId, World, load_scene};

const CHILD_BITS: u32 = 20;
const MARK: u64 = 1 << 52;

/// The id in the scene of entity `child` of the prefab behind `instance`.
pub fn child_id(instance: u64, child: u64) -> Option<StableId> {
    (instance < 1 << 32 && child < 1 << CHILD_BITS)
        .then_some(StableId(MARK | (instance << CHILD_BITS) | child))
}

/// The instance and the prefab's entity behind an id made by [`child_id`].
pub fn split_id(id: StableId) -> Option<(u64, u64)> {
    (id.0 & MARK != 0).then_some(((id.0 & !MARK) >> CHILD_BITS, id.0 & ((1 << CHILD_BITS) - 1)))
}

/// `over` laid on `base`: objects go together, the rest is replaced, null removes.
pub fn merge(base: &Value, over: &Value) -> Value {
    let (Some(b), Some(o)) = (base.as_object(), over.as_object()) else { return over.clone() };
    let mut out = b.clone();
    for (k, v) in o {
        if v.is_null() {
            out.remove(k);
        } else {
            let merged = merge(b.get(k).unwrap_or(&json!({})), v);
            out.insert(k.clone(), merged);
        }
    }
    Value::Object(out)
}

/// The root of a prefab file's entities (the one without a parent).
pub fn root_of(prefab: &Value) -> Option<&Value> {
    prefab["entities"].as_array()?.iter().find(|e| e["parent"].is_null())
}

/// Reads a project file as text.
pub type Read<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// The files of the project at `root`.
pub fn from_project(root: &Path) -> impl Fn(&str) -> Result<String, String> + '_ {
    move |file| std::fs::read_to_string(root.join(file)).map_err(|e| e.to_string())
}

fn is_prefab_path(file: &str) -> bool {
    file.starts_with("prefabs/") && file.ends_with(".prefab.json") && !file.contains("..")
}

/// The scene with every instance written out as plain entities.
pub fn expand<'a>(text: &'a str, file: &str, read: Read) -> Result<Cow<'a, str>, EngineError> {
    let Ok(mut doc) = serde_json::from_str::<Value>(text) else { return Ok(text.into()) };
    let Some(list) = doc["entities"].as_array() else { return Ok(text.into()) };
    if list.iter().all(|e| e["prefab"].is_null()) {
        return Ok(text.into());
    }
    let mut prefabs: HashMap<String, Value> = HashMap::new();
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let fail = |at: &str, why: String, fix: &str| {
            EngineError::new("bad_prefab", format!("{file}:/entities/{i}/{at}"), why).fix(fix)
        };
        if e["prefab"].is_null() {
            out.push(e.clone());
            continue;
        }
        let path = e["prefab"].as_str().unwrap_or_default();
        if !is_prefab_path(path) {
            return Err(fail(
                "prefab",
                format!("\"{path}\" is not a prefab of this project."),
                "Write prefabs/<name>.prefab.json.",
            ));
        }
        if !prefabs.contains_key(path) {
            let text = read(path).map_err(|why| {
                fail("prefab", format!("\"{path}\" cannot be read: {why}."), "Fix the path.")
            })?;
            let parsed: Value = serde_json::from_str(&text).map_err(|why| {
                fail("prefab", format!("\"{path}\" is not valid JSON: {why}."), "Fix the prefab.")
            })?;
            prefabs.insert(path.to_string(), parsed);
        }
        let prefab = &prefabs[path];
        let entities = prefab["entities"].as_array().map(Vec::as_slice).unwrap_or_default();
        let roots = entities.iter().filter(|c| c["parent"].is_null()).count();
        if roots != 1 || entities.iter().any(|c| !c["prefab"].is_null()) {
            return Err(fail(
                "prefab",
                format!("\"{path}\" needs one root and no prefab inside it."),
                "Put everything under one root, as plain entities.",
            ));
        }
        let instance = e["id"].as_u64().unwrap_or(0);
        let empty = Map::new();
        let overrides = e["overrides"].as_object().unwrap_or(&empty);
        let mut used = 0;
        let root = root_of(prefab).expect("counted above")["id"].clone();
        let own = |id: &Value| {
            if *id == root {
                return Some(instance);
            }
            child_id(instance, id.as_u64()?).map(|s| s.0)
        };
        for c in entities {
            let too_big = || {
                fail("id", "The id is too large for a prefab.".into(), "Use ids counted from 1.")
            };
            let is_root = c["id"] == root;
            let mut made = json!({ "id": own(&c["id"]).ok_or_else(too_big)? });
            let over = if is_root {
                for key in ["parent", "name"] {
                    let v = if e[key].is_null() && key == "name" { &c[key] } else { &e[key] };
                    if !v.is_null() {
                        made[key] = v.clone();
                    }
                }
                e["components"].clone()
            } else {
                made["parent"] = json!(own(&c["parent"]).ok_or_else(too_big)?);
                if !c["name"].is_null() {
                    made["name"] = c["name"].clone();
                }
                let over = overrides.get(&c["id"].to_string());
                used += usize::from(over.is_some());
                over.cloned().unwrap_or_default()
            };
            let base = if c["components"].is_null() { json!({}) } else { c["components"].clone() };
            made["components"] = if over.is_null() { base } else { merge(&base, &over) };
            out.push(made);
        }
        if used != overrides.len() {
            return Err(fail(
                "overrides",
                format!("\"{path}\" has no such entity below its root."),
                "Use the ids of the prefab's entities; the root's values go in \"components\".",
            ));
        }
    }
    doc["entities"] = Value::Array(out);
    Ok(doc.to_string().into())
}

/// A world from a scene that may hold prefab instances.
pub fn load(text: &str, registry: &Registry, file: &str, read: Read) -> Result<World, EngineError> {
    load_scene(&expand(text, file, read)?, registry, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Transform;

    const CRATE: &str = r#"{ "version": 1, "entities": [
        { "id": 1, "name": "Crate", "components": { "mesh": { "primitive": "cube" } } },
        { "id": 2, "parent": 1, "name": "Lid", "components": {
            "transform": { "translation": [0, 1, 0] }, "mesh": { "surface": { "roughness": 0.4 } } } } ] }"#;
    const SCENE: &str = r#"{ "version": 1, "entities": [
        { "id": 4, "name": "A", "prefab": "prefabs/crate.prefab.json",
          "components": { "transform": { "translation": [2, 0, 0] } } },
        { "id": 5, "prefab": "prefabs/crate.prefab.json",
          "overrides": { "2": { "mesh": { "surface": { "metallic": 1 } } } } },
        { "id": 6, "parent": 4, "name": "Sticker" } ] }"#;

    fn read(file: &str) -> Result<String, String> {
        (file == "prefabs/crate.prefab.json").then(|| CRATE.into()).ok_or("missing".into())
    }

    #[test]
    fn instances_stand_where_they_say_and_differ_only_there() {
        let r = crate::registry();
        let w = load(SCENE, &r, "s", &read).unwrap();
        assert_eq!(w.len(), 5);
        let lid = |i| w.entity(child_id(i, 2).unwrap()).unwrap();
        let a = w.entity(StableId(4)).unwrap();
        assert_eq!(w.parent(lid(4)), Some(a));
        assert_eq!(w.world_matrix(lid(4))[3][..3], [2.0, 1.0, 0.0]);
        assert_eq!(w.get::<Transform>(lid(5)).unwrap().translation, [0.0, 1.0, 0.0]);
        assert_eq!(
            (w.name_of(a), w.name_of(w.entity(StableId(5)).unwrap())),
            ("A".into(), "Crate".into())
        );
        let surface = |i| r.get_json(&w, lid(i), "mesh").unwrap()["surface"].clone();
        assert_eq!((&surface(4)["metallic"], &surface(5)["metallic"]), (&json!(0.0), &json!(1.0)));
        assert_eq!(surface(5)["roughness"], json!(0.4), "the rest follows the prefab");
        assert_eq!(split_id(child_id(5, 2).unwrap()), Some((5, 2)));
        assert_eq!(split_id(StableId(5)), None);
        // Entities made while playing still get ids.
        let mut w = w;
        let e = w.spawn();
        assert!(w.stable_id(e).unwrap().0 <= StableId::MAX);
    }

    #[test]
    fn broken_instances_say_what_is_wrong() {
        let r = crate::registry();
        for (from, to) in [
            ("prefabs/crate", "prefabs/gone"),
            ("prefabs/crate", "../crate"),
            ("\"2\": {", "\"9\": {"),
            ("\"metallic\": 1", "\"metallic\": 7"),
        ] {
            assert!(load(&SCENE.replace(from, to), &r, "s", &read).is_err(), "{to}");
        }
        // Without its prefabs a scene can still be checked for its shape.
        assert_eq!(load_scene(SCENE, &r, "s").unwrap().len(), 3);
        // Plain scenes pass through as they are.
        assert!(matches!(expand(CRATE, "s", &read), Ok(Cow::Borrowed(_))));
    }

    #[test]
    fn null_leaves_an_inherited_value_out() {
        let base = json!({ "a": { "b": 1, "c": [1, 2] } });
        assert_eq!(merge(&base, &json!({ "a": { "b": null } })), json!({ "a": { "c": [1, 2] } }));
        assert_eq!(merge(&base, &json!({ "a": { "c": [3] } }))["a"], json!({ "b": 1, "c": [3] }));
    }
}
