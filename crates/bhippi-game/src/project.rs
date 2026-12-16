//! Making a project and editing scene files for the agent tools (G2.18).
//! Scenes are edited as their JSON, then loaded with the full component
//! registry before anything is written, so a bad edit never reaches disk.

use std::path::Path;

use bhippi_engine::world::{EngineError, load_scene, save_scene};
use serde_json::{Value, json};

/// Writes `game.json`, the folders and a start scene. Refuses to overwrite.
pub fn create(root: &Path, name: &str, dimension: &str) -> Result<Vec<String>, EngineError> {
    let three = match dimension.trim().to_ascii_lowercase().as_str() {
        "3d" => true,
        "2d" => false,
        other => {
            return Err(EngineError::new(
                "bad_argument",
                "dimension",
                format!("\"{other}\" is not 2d or 3d."),
            )
            .suggest(vec!["2d".into(), "3d".into()]));
        }
    };
    if root.join("game.json").exists() {
        return Err(EngineError::new("exists", "game.json", "This folder already has a game.")
            .fix("Edit it instead, or use an empty folder."));
    }
    if name.trim().is_empty() {
        return Err(EngineError::new("bad_argument", "name", "The game needs a name."));
    }
    for dir in ["scenes", "scripts", "assets", "ui", "tests", "docs"] {
        std::fs::create_dir_all(root.join(dir))
            .map_err(|e| EngineError::new("write_failed", dir, e.to_string()))?;
    }
    let game = json!({
        "version": 1,
        "name": name.trim(),
        "dimension": if three { "3d" } else { "2d" },
        "start_scene": "scenes/main.scene.json",
        "targets": ["windows"],
        "engine": env!("CARGO_PKG_VERSION"),
    });
    let scene = if three {
        json!({ "version": 1, "entities": [
            { "id": 1, "name": "camera", "components": { "transform": { "translation": [0.0, 3.0, 8.0], "rotation": [-0.13, 0.0, 0.0, 0.99] }, "camera": {}, "audio-listener": {} } },
            { "id": 2, "name": "sun", "components": { "transform": { "rotation": [-0.5, 0.3, 0.1, 0.8] }, "light": { "kind": "directional", "intensity": 3.0 }, "sky": {} } },
            { "id": 3, "name": "ground", "components": { "transform": { "scale": [30.0, 1.0, 30.0] }, "mesh": { "primitive": "plane" }, "rigid-body": { "kind": "fixed" }, "collider": { "shape": { "type": "box", "half_extents": [0.5, 0.05, 0.5] } } } }
        ] })
    } else {
        json!({ "version": 1, "entities": [
            { "id": 1, "name": "camera", "components": { "transform": {}, "camera-2d": {} } }
        ] })
    };
    let write = |rel: &str, v: &Value| {
        std::fs::write(root.join(rel), serde_json::to_string_pretty(v).unwrap_or_default() + "\n")
            .map_err(|e| EngineError::new("write_failed", rel, e.to_string()))
    };
    // The start scene must load before anything is written.
    let registry = bhippi_engine::registry();
    load_scene(&scene.to_string(), &registry, "scenes/main.scene.json")?;
    write("game.json", &game)?;
    write("scenes/main.scene.json", &scene)?;
    Ok(vec![
        "game.json".into(),
        "scenes/main.scene.json".into(),
        "scenes/ scripts/ assets/ ui/ tests/ docs/".into(),
    ])
}

/// Finds an entity in a scene document by name or id.
fn find(entities: &[Value], key: &str) -> Option<usize> {
    let by_id = key.parse::<u64>().ok();
    entities.iter().position(|e| {
        e.get("name").and_then(Value::as_str) == Some(key)
            || (by_id.is_some() && e.get("id").and_then(Value::as_u64) == by_id)
    })
}

fn names(entities: &[Value]) -> Vec<String> {
    entities
        .iter()
        .filter_map(|e| e.get("name").and_then(Value::as_str).map(String::from))
        .collect()
}

fn not_found(key: &str, entities: &[Value]) -> EngineError {
    let all = names(entities);
    EngineError::new("unknown_entity", key, format!("No entity \"{key}\" in this scene."))
        .suggest(bhippi_engine::world::did_you_mean(key, all.iter().map(String::as_str)))
        .fix("Use scene_read to see the entities.")
}

/// Keep a single environment component. A failed bake leaves the scene unchanged.
pub(crate) fn lighting(
    root: &Path,
    file: &str,
    args: &Value,
    bake: bool,
) -> Result<Value, EngineError> {
    use bhippi_engine::render::probes;
    let path = crate::agent::inside(root, file)?;
    let bad = |e: String| EngineError::new("lighting", file, e);
    let text = std::fs::read_to_string(&path).map_err(|e| bad(e.to_string()))?;
    let world = bhippi_engine::world::load_scene(&text, &bhippi_engine::registry(), file)?;
    let doc: Value = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
    let mut envs = doc["entities"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["components"]["environment"].is_object());
    let existing = envs.next();
    if envs.next().is_some() {
        return Err(bad("Keep only one environment entity.".into()));
    }
    let mut env = existing.map_or_else(|| json!({}), |e| e["components"]["environment"].clone());
    if bake {
        let moving: Vec<String> =
            serde_json::from_value(args.get("moving").cloned().unwrap_or(json!([])))
                .map_err(|e| bad(e.to_string()))?;
        let grid =
            probes::bake(&world, root, &probes::BakeOptions { moving, ..Default::default() })
                .map_err(|e| bad(e.to_string()))?;
        let rel = format!("assets/light/{}.light", grid.head.stamp);
        let dest = crate::agent::inside(root, &rel)?;
        std::fs::create_dir_all(root.join("assets/light")).map_err(|e| bad(e.to_string()))?;
        let bytes = grid.to_bytes();
        if dest.exists() {
            if std::fs::read(&dest).map_err(|e| bad(e.to_string()))? != bytes {
                return Err(bad("Conflicting grid file.".into()));
            }
        } else {
            use std::io::Write;
            std::fs::File::create_new(&dest)
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(|e| bad(e.to_string()))?;
        }
        env["baked"] = json!(rel);
        env["mode"] = json!("baked");
    } else {
        env["mode"] = args["mode"].clone();
        if env["mode"] == "baked" {
            let rel =
                env["baked"].as_str().ok_or_else(|| bad("Run lighting_bake first.".into()))?;
            probes::LightGrid::read(&crate::agent::inside(root, rel)?).map_err(bad)?;
        }
        for k in ["background", "show_sky"] {
            if let Some(v) = args.get(k) {
                env[k] = v.clone();
            }
        }
    }
    if std::fs::read_to_string(&path).map_err(|e| bad(e.to_string()))? != text {
        return Err(bad("Scene changed during lighting work. Retry.".into()));
    }
    if let Some(e) = existing {
        edit_scene(
            root,
            &path,
            file,
            "scene_set_component",
            &json!({"entity":e["id"].to_string(),"component":"environment","value":env}),
        )?;
    } else {
        edit_scene(
            root,
            &path,
            file,
            "scene_add_entity",
            &json!({"name":"Environment","components":{"environment":env}}),
        )?;
    }
    Ok(env)
}

/// Drop a library model at the origin of the project's configured start scene.
pub fn place_model(root: &Path, model: &str) -> Result<(), EngineError> {
    let path = crate::agent::inside(root, model)?;
    if !path.is_file() || !(model.ends_with(".glb") || model.ends_with(".gltf")) {
        return Err(EngineError::new("bad_model", model, "Drop a GLB or glTF model."));
    }
    let game = std::fs::read(crate::agent::inside(root, "game.json")?)
        .map_err(|e| EngineError::new("read_failed", "game.json", e.to_string()))?;
    let doc: Value = serde_json::from_slice(&game)
        .map_err(|e| EngineError::new("bad_json", "game.json", e.to_string()))?;
    let file = doc["start_scene"]
        .as_str()
        .ok_or_else(|| EngineError::new("bad_scene", "game.json", "Missing start scene."))?;
    let scene = crate::agent::inside(root, file)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    edit_scene(
        root,
        &scene,
        file,
        "scene_add_entity",
        &json!({"name":name,"components":{"transform":{},"mesh":{"model":model}}}),
    )?;
    Ok(())
}

/// Applies one tool's edit to the scene at `path`; returns the entity count.
pub fn edit_scene(
    root: &Path,
    path: &Path,
    file: &str,
    tool: &str,
    args: &Value,
) -> Result<usize, EngineError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| EngineError::new("read_failed", file, e.to_string()))?;
    let mut doc: Value = serde_json::from_str(&text)
        .map_err(|e| EngineError::new("bad_json", file, e.to_string()))?;
    let entities = doc
        .get_mut("entities")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| EngineError::new("bad_scene", file, "No entities list."))?;
    let arg = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    match tool {
        "scene_add_entity" => {
            let name = arg("name");
            if name.is_empty() {
                return Err(EngineError::new(
                    "missing_argument",
                    "name",
                    "The entity needs a name.",
                ));
            }
            if find(entities, &name).is_some() {
                return Err(EngineError::new("exists", name, "An entity has this name already.")
                    .fix("Pick another name, or edit it with scene_set_component."));
            }
            let id = entities
                .iter()
                .filter_map(|e| e.get("id").and_then(Value::as_u64))
                .max()
                .unwrap_or(0)
                + 1;
            let mut e = json!({ "id": id, "name": name, "components": args.get("components").cloned().unwrap_or(json!({})) });
            let parent = arg("parent");
            if !parent.is_empty() {
                let p = find(entities, &parent).ok_or_else(|| not_found(&parent, entities))?;
                e["parent"] = entities[p]["id"].clone();
                // Children follow their parent in the file (tree order).
                let mut at = p + 1;
                let pid = entities[p]["id"].as_u64();
                while at < entities.len()
                    && entities[at].get("parent").and_then(Value::as_u64) == pid
                {
                    at += 1;
                }
                entities.insert(at, e);
            } else {
                entities.push(e);
            }
        }
        "scene_set_component" => {
            let key = arg("entity");
            let i = find(entities, &key).ok_or_else(|| not_found(&key, entities))?;
            let component = arg("component");
            let comps = entities[i]
                .as_object_mut()
                .expect("an entity")
                .entry("components")
                .or_insert(json!({}));
            match args.get("value") {
                None | Some(Value::Null) => {
                    comps.as_object_mut().map(|c| c.remove(&component));
                }
                Some(v) => {
                    comps[&component] = v.clone();
                }
            }
        }
        "scene_remove_entity" => {
            let key = arg("entity");
            let i = find(entities, &key).ok_or_else(|| not_found(&key, entities))?;
            // The entity and everything below it.
            let mut gone = vec![entities[i]["id"].as_u64()];
            let mut keep = Vec::new();
            for e in entities.drain(..) {
                let id = e.get("id").and_then(Value::as_u64);
                let parent = e.get("parent").and_then(Value::as_u64);
                if gone.contains(&id) && id == gone[0] || parent.is_some() && gone.contains(&parent)
                {
                    gone.push(id);
                } else {
                    keep.push(e);
                }
            }
            *entities = keep;
        }
        _ => return Err(EngineError::new("unknown_tool", tool, "Not a scene tool.")),
    }
    let count = entities.len();
    crate::rounds::check_scene(root, &doc)?;
    // Checked with the engine's own loader; saved in its canonical form.
    let registry = bhippi_engine::registry();
    let world = load_scene(&doc.to_string(), &registry, file)?;
    let out = save_scene(&world, &registry)?;
    std::fs::write(path, out).map_err(|e| EngineError::new("write_failed", file, e.to_string()))?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bhippi-project-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lighting_reuses_the_environment_and_requires_a_grid() {
        let root = dir("lighting");
        create(&root, "Sky", "3d").unwrap();
        let file = "scenes/main.scene.json";
        for mode in ["none", "live"] {
            assert_eq!(lighting(&root, file, &json!({"mode":mode}), false).unwrap()["mode"], mode);
        }
        assert!(lighting(&root, file, &json!({"mode":"baked"}), false).is_err());
        let baked = lighting(&root, file, &json!({}), true).unwrap();
        assert!(root.join(baked["baked"].as_str().unwrap()).is_file());
    }
    /// G3.20b: a model dropped on the viewport joins the start scene at
    /// the origin; anything else is refused and the scene stays as it was.
    #[test]
    fn a_dropped_model_joins_the_start_scene() {
        let root = dir("drop");
        create(&root, "Drop", "3d").unwrap();
        crate::studio::Studio::open(&root, "workpiece")
            .unwrap()
            .run(false, &["box position=[0,0,0.5] size=[1,1,1]".into()])
            .unwrap();
        let scene = root.join("scenes/main.scene.json");
        let before = std::fs::read_to_string(&scene).unwrap();
        assert_eq!(place_model(&root, "game.json").unwrap_err().code, "bad_model");
        assert_eq!(place_model(&root, "assets/models/none.glb").unwrap_err().code, "bad_model");
        assert_eq!(std::fs::read_to_string(&scene).unwrap(), before);
        place_model(&root, "assets/models/workpiece.glb").unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&scene).unwrap()).unwrap();
        let placed: Vec<&Value> = doc["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["components"]["mesh"]["model"] == "assets/models/workpiece.glb")
            .collect();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0]["name"], "workpiece");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_new_3d_project_loads_and_validates() {
        let d = dir("new");
        create(&d, "Coins", "3d").unwrap();
        let report = bhippi_engine::files::validate_project(
            &d,
            &bhippi_engine::registry(),
            &bhippi_engine::files::Migrations::new(),
        );
        assert!(report.is_clean(), "{:?}", report.errors);
        assert_eq!(create(&d, "Coins", "3d").unwrap_err().code, "exists");
        assert_eq!(create(&dir("bad"), "X", "4d").unwrap_err().code, "bad_argument");
    }

    #[test]
    fn scene_edits_are_checked_before_they_are_written() {
        let d = dir("edit");
        create(&d, "Coins", "3d").unwrap();
        let file = "scenes/main.scene.json";
        let path = d.join(file);
        let n = edit_scene(&d, &path, file, "scene_add_entity", &json!({ "name": "coin", "components": { "transform": { "translation": [1, 1, 0] }, "mesh": { "primitive": "sphere" } } })).unwrap();
        assert_eq!(n, 4);
        let before = std::fs::read_to_string(&path).unwrap();
        let e = edit_scene(
            &d,
            &path,
            file,
            "scene_set_component",
            &json!({ "entity": "coin", "component": "mesh", "value": { "primitive": "teapot" } }),
        )
        .unwrap_err();
        assert!(!e.message.is_empty());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            before,
            "a bad edit never reaches disk"
        );
        let e = edit_scene(
            &d,
            &path,
            file,
            "scene_set_component",
            &json!({ "entity": "cion", "component": "mesh", "value": null }),
        )
        .unwrap_err();
        assert_eq!(e.code, "unknown_entity");
        assert_eq!(e.did_you_mean, vec!["coin".to_string()]);
        edit_scene(
            &d,
            &path,
            file,
            "scene_add_entity",
            &json!({ "name": "spark", "parent": "coin", "components": { "transform": {} } }),
        )
        .unwrap();
        let n = edit_scene(&d, &path, file, "scene_remove_entity", &json!({ "entity": "coin" }))
            .unwrap();
        assert_eq!(n, 3, "the coin and its child are gone");
    }
}
