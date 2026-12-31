//! Making a project and editing scene files for the agent tools (G2.18).
//! Scenes are edited as their JSON, then loaded with the full component
//! registry before anything is written, so a bad edit never reaches disk.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use bhippi_engine::looks::Looks;
use bhippi_engine::places::{self, On};
use bhippi_engine::render::probes;
use bhippi_engine::world::{EngineError, Name, load_scene, save_scene};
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

/// Where baked light goes.
const LIGHT_DIR: &str = "assets/light";
/// One lighting change at a time: a bake writes its grid, names it in the
/// scene and may remove the old one, and no other may come in between.
static LIGHTING: Mutex<()> = Mutex::new(());

/// A grid's file, named by what is in it: other light is another file.
fn grid_file(bytes: &[u8]) -> String {
    format!("{LIGHT_DIR}/{}.light", &crate::plan::sha256_hex(bytes)[..16])
}

/// Writes a grid whole or not at all. A damaged file of its name is replaced.
fn write_grid(root: &Path, rel: &str, bytes: &[u8]) -> Result<(), EngineError> {
    let dest = root.join(rel);
    if std::fs::read(&dest).is_ok_and(|b| b == bytes) {
        return Ok(());
    }
    // Hidden, so a stopped write is not taken for an asset.
    let half = root.join(LIGHT_DIR).join(format!(".{}.part", std::process::id()));
    std::fs::create_dir_all(root.join(LIGHT_DIR))
        .and_then(|()| std::fs::write(&half, bytes))
        .and_then(|()| std::fs::rename(&half, &dest))
        .map_err(|e| {
            let _ = std::fs::remove_file(&half);
            EngineError::new("write_failed", rel, e.to_string()).fix(
                "Check the free disk space and that no program holds the file, then bake again.",
            )
        })
}

/// Removes a grid that `lighting_bake` made and nothing uses any more.
fn remove_unused_grid(root: &Path, rel: &str) {
    let name = rel.strip_prefix(LIGHT_DIR).and_then(|f| f.strip_prefix('/'));
    let Some(stem) = name.and_then(|f| f.strip_suffix(".light")) else { return };
    if stem.len() != 16 || !stem.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return;
    }
    // Ours are named by their content, older ones by their stamp.
    let path = root.join(rel);
    let ours = std::fs::read(&path).is_ok_and(|b| {
        crate::plan::sha256_hex(&b).starts_with(stem)
            || probes::read_header(&b).is_ok_and(|h| h.stamp == stem)
    });
    if ours && !mentioned(root, stem) {
        // One that cannot be removed now only takes up room.
        let _ = std::fs::remove_file(path);
    }
}

/// Whether a scene, prefab, script or other text of the project under `dir`
/// names `word`. What cannot be read counts as yes.
fn mentioned(dir: &Path, word: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return true };
    for e in entries {
        let Ok(e) = e else { return true };
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = e.file_type() else { return true };
        let found = if kind.is_symlink() {
            true
        } else if kind.is_dir() {
            mentioned(&e.path(), word)
        } else if [".json", ".ts", ".js", ".md"].iter().any(|end| name.ends_with(end)) {
            std::fs::read(e.path())
                .map_or(true, |b| String::from_utf8_lossy(&b).to_lowercase().contains(word))
        } else {
            false
        };
        if found {
            return true;
        }
    }
    false
}

/// Keep a single environment component. A failed bake leaves the scene unchanged.
pub(crate) fn lighting(
    root: &Path,
    file: &str,
    args: &Value,
    bake: bool,
) -> Result<Value, EngineError> {
    let path = crate::agent::inside(root, file)?;
    let bad = |e: String| EngineError::new("lighting", file, e);
    let text = std::fs::read_to_string(&path).map_err(|e| bad(e.to_string()))?;
    let read = bhippi_engine::files::prefab::from_project(root);
    let world = bhippi_engine::files::prefab::load(&text, &bhippi_engine::registry(), file, &read)?;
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
    let old = env["baked"].as_str().map(String::from);
    let mut baked = None;
    if bake {
        let moving: Vec<String> =
            serde_json::from_value(args.get("moving").cloned().unwrap_or(json!([])))
                .map_err(|e| bad(e.to_string()))?;
        let grid =
            probes::bake(&world, root, &probes::BakeOptions { moving, ..Default::default() })
                .map_err(|e| bad(e.to_string()))?;
        let bytes = grid.to_bytes();
        let rel = grid_file(&bytes);
        env["baked"] = json!(rel);
        env["mode"] = json!("baked");
        baked = Some((rel, bytes));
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
    let _one = LIGHTING.lock().unwrap_or_else(PoisonError::into_inner);
    if std::fs::read_to_string(&path).map_err(|e| bad(e.to_string()))? != text {
        return Err(bad("Scene changed during lighting work.".into()).fix("Try again."));
    }
    if let Some((rel, bytes)) = &baked {
        write_grid(root, rel, bytes)?;
    }
    let (tool, edit) = match existing {
        Some(e) => (
            "scene_set_component",
            json!({"entity":e["id"].to_string(),"component":"environment","value":env}),
        ),
        None => {
            ("scene_add_entity", json!({"name":"Environment","components":{"environment":env}}))
        }
    };
    let edited = edit_scene(root, &path, file, tool, &edit);
    if let Some((rel, _)) = &baked {
        // The grid this one replaces, or this one when the scene refused it.
        let gone = if edited.is_ok() { old.as_deref() } else { Some(rel.as_str()) };
        if let Some(gone) = gone {
            remove_unused_grid(root, gone);
        }
    }
    edited?;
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

fn entities_have_prefabs(doc: &Value) -> bool {
    doc["entities"].as_array().is_some_and(|l| l.iter().any(|e| !e["prefab"].is_null()))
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
            let prefab = arg("prefab");
            if !prefab.is_empty() {
                e["prefab"] = json!(prefab);
            }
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
    let read = bhippi_engine::files::prefab::from_project(root);
    let world = bhippi_engine::files::prefab::load(&doc.to_string(), &registry, file, &read)?;
    // The canonical form writes instances out; a scene that has some keeps
    // them, so it stays tied to its prefabs.
    let out = if entities_have_prefabs(&doc) {
        serde_json::to_string_pretty(&doc).expect("scene JSON") + "\n"
    } else {
        save_scene(&world, &registry)?
    };
    // Photographs that a material is painted from come before the scene that
    // shows them. The scene is good without: the engine says what is missing.
    for laid in world.query::<Looks>().flat_map(|(_, looks)| &looks.parts) {
        let _ = crate::materials::bring_pictures(root, &laid.look, &laid.set);
    }
    bhippi_formats::save::write_file(path, out.as_bytes())
        .map_err(|e| EngineError::new("write_failed", file, e.to_string()))?;
    Ok(count)
}

/// What one can use round a place of a scene: `near` is [x, y, z] in metres.
pub fn usable(
    root: &Path,
    text: &str,
    file: &str,
    near: &Value,
    reach: f32,
) -> Result<Value, EngineError> {
    /// More than this says little.
    const MOST: usize = 60;
    let numbers = near.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
    let Some([x, y, z]) = numbers.as_deref() else {
        let told = "`near` is a place in the world: [x, y, z] in metres.";
        return Err(EngineError::new("bad_argument", "near", told));
    };
    let at = [*x as f32, *y as f32, *z as f32];
    let world = load_scene(text, &bhippi_engine::registry(), file)?;
    let on = |on: &On| match on {
        On::Piece(piece) => json!(piece),
        On::Entity(e) => json!({
            "id": world.stable_id(*e).map(|i| i.0), "name": world.get::<Name>(*e).map(|n| &n.0)
        }),
    };
    let short = |v: f32| (f64::from(v) * 100.0).round() / 100.0;
    let found = places::near(&world, root, at, reach, None);
    let opens = places::opens(&world, root, at, reach);
    let all = json!({ "places": found.len(), "opens": opens.len() });
    let found: Vec<Value> = found
        .iter()
        .take(MOST)
        .map(|f| {
            json!({ "kind": f.place.kind, "at": f.place.at.map(short), "yaw": f.place.yaw.round(),
                "distance": short(f.distance), "on": on(&f.on) })
        })
        .collect();
    let opens: Vec<Value> = opens
        .iter()
        .take(MOST)
        .map(|(of, o)| {
            json!({ "label": o.label, "part": o.part, "at": o.at.map(short), "ends": o.ends,
                "on": on(of) })
        })
        .collect();
    Ok(json!({
        "near": at, "reach": reach, "all": all, "places": found, "opens": opens,
        "next": "`yaw` is the way one looks there: 0 along +z, 90 along +x. A script finds the same \
                 with engine.places.near and engine.moves.near, and opens a part with \
                 engine.moves.set(id, part, one of its ends).",
    }))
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

    /// The seat of a chair in the scene and its drawer, where they are.
    #[test]
    fn a_scene_tells_what_one_can_use_round_a_place() {
        use bhippi_formats::glb_scene::{
            Scene, SceneMaterial, SceneMesh, SceneMotion, SceneNode, SceneView, write_scene,
        };
        let root = dir("usable");
        create(&root, "Room", "3d").unwrap();
        let mesh = SceneMesh {
            positions: vec![[0.0, 0.5, 0.0], [0.0, 0.5, 0.4], [0.4, 0.5, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            ..SceneMesh::default()
        };
        let (at, to) = ([0.0, 0.45, 0.1], [0.0, 0.45, 1.1]);
        let motion = SceneMotion {
            kind: "slide",
            axis: [0.0, 0.0, 1.0],
            range: [0.0, 0.3],
            name: "Drawer".into(),
        };
        let part = |name: &str| SceneNode {
            name: name.into(),
            meshes: vec![mesh.clone()],
            ..SceneNode::default()
        };
        let glb = write_scene(&Scene {
            name: "chair".into(),
            materials: vec![SceneMaterial::default()],
            nodes: vec![part("body"), SceneNode { motion: Some(motion), ..part("box") }],
            views: vec![SceneView { name: "@sit".into(), at, to }],
            ..Scene::default()
        });
        std::fs::write(root.join("assets/chair.glb"), glb.unwrap()).unwrap();
        let add = json!({ "file": MAIN, "name": "Chair", "components": {
            "transform": { "translation": [5.0, 0.0, 0.0] },
            "mesh": { "model": "assets/chair.glb" } } });
        edit_scene(&root, &root.join(MAIN), MAIN, "scene_add_entity", &add).unwrap();
        let text = std::fs::read_to_string(root.join(MAIN)).unwrap();
        let near = usable(&root, &text, MAIN, &json!([4.0, 0.0, 0.0]), 3.0).unwrap();
        assert_eq!(near["all"], json!({ "places": 1, "opens": 1 }), "{near}");
        assert_eq!(near["places"][0]["kind"], "sit");
        assert_eq!(near["places"][0]["at"], json!([5.0, 0.45, 0.1]));
        assert_eq!(near["places"][0]["on"]["name"], "Chair");
        assert_eq!(near["opens"][0]["part"], "box");
        let far = usable(&root, &text, MAIN, &json!([40.0, 0.0, 0.0]), 3.0).unwrap();
        assert_eq!(far["all"], json!({ "places": 0, "opens": 0 }));
        assert!(usable(&root, &text, MAIN, &json!("here"), 3.0).is_err());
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

    const MAIN: &str = "scenes/main.scene.json";

    /// Bakes `file` and returns where its grid is.
    fn bake(root: &Path, file: &str, moving: &[&str]) -> String {
        let env = lighting(root, file, &json!({ "moving": moving }), true).unwrap();
        env["baked"].as_str().unwrap().to_string()
    }

    /// The names in `assets/light`, hidden ones too.
    fn grids(root: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(root.join(LIGHT_DIR)).unwrap();
        let mut all: Vec<String> = entries
            .map(|e| format!("{LIGHT_DIR}/{}", e.unwrap().file_name().to_string_lossy()))
            .collect();
        all.sort();
        all
    }

    fn unused_assets(root: &Path) -> Vec<String> {
        let report = bhippi_engine::files::validate_project(
            root,
            &bhippi_engine::registry(),
            &bhippi_engine::files::Migrations::new(),
        );
        let unused = report.errors.into_iter().filter(|e| e.code == "unused_asset");
        unused.map(|e| e.location).collect()
    }

    /// The same stamp with other bytes is another file, a damaged file is
    /// made again, and a replaced one goes once no scene uses it.
    #[test]
    fn baked_grids_are_named_by_content_and_do_not_pile_up() {
        let root = dir("grids");
        create(&root, "Grids", "3d").unwrap();
        let stamp = |rel: &str| probes::LightGrid::read(&root.join(rel)).unwrap().head.stamp;
        let first = bake(&root, MAIN, &["a", "b"]);
        let first_stamp = stamp(&first);
        let second = bake(&root, MAIN, &["b", "a"]);
        assert_ne!(first, second);
        assert_eq!(first_stamp, stamp(&second));
        assert_eq!(grids(&root), std::slice::from_ref(&second), "the replaced grid is gone");
        assert!(unused_assets(&root).is_empty());

        // As an interrupted write left it.
        let whole = std::fs::read(root.join(&second)).unwrap();
        std::fs::write(root.join(&second), &whole[..whole.len() / 2]).unwrap();
        assert_eq!(bake(&root, MAIN, &["b", "a"]), second);
        assert_eq!(std::fs::read(root.join(&second)).unwrap(), whole);

        // Another scene still uses it; then none does.
        let other = "scenes/other.scene.json";
        std::fs::copy(root.join(MAIN), root.join(other)).unwrap();
        let third = bake(&root, MAIN, &[]);
        assert!(root.join(&second).is_file() && root.join(&third).is_file());
        assert_eq!(bake(&root, other, &[]), third);
        assert_eq!(grids(&root), std::slice::from_ref(&third));

        // A grid named by its stamp, as before, goes too. Files of the user
        // stay, whatever they are called.
        let old = format!("{LIGHT_DIR}/{first_stamp}.light");
        let own = format!("{LIGHT_DIR}/room.light");
        let hex = format!("{LIGHT_DIR}/0123456789abcdef.light");
        for rel in [&old, &own, &hex] {
            std::fs::write(root.join(rel), &whole).unwrap();
            remove_unused_grid(&root, rel);
        }
        assert!(!root.join(&old).exists());
        assert!(root.join(&own).is_file() && root.join(&hex).is_file());
        std::fs::remove_dir_all(root).ok();
    }

    /// A scene that refuses its environment stays as it was, with no grid
    /// left behind.
    #[test]
    fn a_refused_bake_leaves_no_grid() {
        let root = dir("refused-bake");
        create(&root, "Grids", "3d").unwrap();
        let path = root.join(MAIN);
        let taken = json!({ "name": "Environment", "components": { "transform": {} } });
        edit_scene(&root, &path, MAIN, "scene_add_entity", &taken).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        assert_eq!(lighting(&root, MAIN, &json!({}), true).unwrap_err().code, "exists");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(grids(&root).is_empty());
        std::fs::remove_dir_all(root).ok();
    }

    /// C34: `environment_set` and `lighting_bake` on the room of the golden
    /// images (`scene_room` in bhippi-engine's `golden_game.rs`).
    #[test]
    fn the_lighting_tools_do_what_they_say_on_the_test_room() {
        use bhippi_engine::render::{Environment, EnvironmentMode};
        let root = dir("light-room");
        create(&root, "Room", "3d").unwrap();
        let path = root.join(MAIN);
        let mut entities = vec![
            json!({ "id": 1, "name": "camera", "components": { "transform": { "translation": [0.0, 2.0, 8.5] }, "camera": { "fov": 50.0 } } }),
            json!({ "id": 2, "name": "sun", "components": { "transform": { "rotation": [-0.35, 0.35, 0.14, 0.86] }, "light": { "kind": "directional", "intensity": 3.0 }, "sky": {} } }),
        ];
        for (name, at, size, color) in [
            ("floor", [0.0, -0.25, 0.0], [8.0, 0.5, 8.0], [0.8, 0.8, 0.8, 1.0]),
            ("ceiling", [0.0, 4.25, 0.0], [8.0, 0.5, 8.0], [0.8, 0.8, 0.8, 1.0]),
            ("back", [0.0, 2.0, -4.0], [8.0, 4.0, 0.5], [0.8, 0.8, 0.8, 1.0]),
            ("left", [-4.0, 2.0, 0.0], [0.5, 4.0, 8.0], [0.85, 0.12, 0.1, 1.0]),
            ("right", [4.0, 2.0, 0.0], [0.5, 4.0, 8.0], [0.15, 0.7, 0.2, 1.0]),
            ("screen", [1.8, 1.0, -1.5], [2.0, 2.0, 0.3], [0.8, 0.8, 0.8, 1.0]),
            ("block", [-1.6, 0.75, 0.0], [1.5, 1.5, 1.5], [0.9, 0.9, 0.9, 1.0]),
        ] {
            entities.push(json!({ "id": entities.len() + 1, "name": name, "components": {
                "transform": { "translation": at, "scale": size },
                "mesh": { "primitive": "cube", "surface": { "color": color, "roughness": 0.9 } },
            } }));
        }
        let lamp = |live: bool| json!({ "color": [1.0, 0.75, 0.45], "intensity": 6.0, "range": 8.0, "live": live });
        entities.push(json!({ "id": 20, "name": "lamp", "components": { "transform": { "translation": [2.0, 1.2, -2.8] }, "light": lamp(true) } }));
        std::fs::write(&path, json!({ "version": 1, "entities": entities }).to_string()).unwrap();

        let world = || {
            let text = std::fs::read_to_string(&path).unwrap();
            load_scene(&text, &bhippi_engine::registry(), MAIN).unwrap()
        };
        // What the scene on disk says now; there is never a second one.
        let written = || -> Environment {
            let w = world();
            let all: Vec<_> = w.query::<Environment>().map(|(_, e)| e.clone()).collect();
            assert_eq!(all.len(), 1);
            all[0].clone()
        };
        let set = |args: Value| lighting(&root, MAIN, &args, false);

        let untouched = std::fs::read_to_string(&path).unwrap();
        let e = set(json!({ "mode": "baked" })).unwrap_err();
        assert!(e.message.contains("lighting_bake"), "{e:?}");
        assert!(set(json!({ "mode": "bright" })).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), untouched);

        // A live lamp is not in the grid. Each side of the room takes the
        // colour of its wall.
        let first = bake(&root, MAIN, &[]);
        let grid = probes::LightGrid::read(&root.join(&first)).unwrap();
        assert!(grid.lights().is_empty());
        assert!(grid.probes.iter().flatten().flatten().all(|v| v.is_finite()));
        let red = grid.at([-3.0, 1.5, 0.0], [-1.0, 0.0, 0.0]);
        let green = grid.at([3.0, 1.5, 0.0], [1.0, 0.0, 0.0]);
        assert!(red.iter().chain(&green).all(|v| *v > 0.0), "{red:?} {green:?}");
        assert!(red[0] / red[1] > green[0] / green[1], "{red:?} {green:?}");
        let floor = |g: &probes::LightGrid| g.at([2.0, 0.0, -2.8], [0.0, 1.0, 0.0])[0];
        let without = floor(&grid);

        // A still lamp is, and lights the floor under it.
        let still = json!({ "entity": "lamp", "component": "light", "value": lamp(false) });
        edit_scene(&root, &path, MAIN, "scene_set_component", &still).unwrap();
        let second = bake(&root, MAIN, &[]);
        assert_eq!(grids(&root), std::slice::from_ref(&second));
        let grid = probes::LightGrid::read(&root.join(&second)).unwrap();
        assert_eq!(grid.lights(), [20]);
        assert!(floor(&grid) > without * 1.5, "{} {without}", floor(&grid));
        assert_eq!(grid.head.stamp, probes::stamp(&world(), &root, &[]), "up to date");
        let env = written();
        assert_eq!((env.mode, env.baked.as_deref()), (EnvironmentMode::Baked, Some(&*second)));

        // The modes are written to the scene and keep the grid for later.
        set(json!({ "mode": "none", "show_sky": false, "background": [0.1, 0.2, 0.3] })).unwrap();
        let env = written();
        assert_eq!((env.mode, env.show_sky), (EnvironmentMode::None, false));
        assert_eq!(env.background, [0.1, 0.2, 0.3]);
        for (name, mode) in [("live", EnvironmentMode::Live), ("baked", EnvironmentMode::Baked)] {
            set(json!({ "mode": name })).unwrap();
            let env = written();
            assert_eq!((env.mode, env.baked.as_deref()), (mode, Some(&*second)));
        }
        assert!(unused_assets(&root).is_empty());
        std::fs::remove_dir_all(root).ok();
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
