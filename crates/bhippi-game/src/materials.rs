//! The tools for the library's materials (engine plan G3.55b): find one, read
//! what can be set about it, put it on a part of a thing in a scene, change it
//! there and take it off again. Only the component `looks` of that one thing
//! changes; its model's file and the library stay as they are.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use bhippi_engine::files::prefab::split_id;
use bhippi_engine::looks::{Laid, Looks, pictures_of, recipe_of};
use bhippi_engine::render::GameRenderer;
use bhippi_engine::render::components::MeshRenderer;
use bhippi_engine::world::{EngineError, Entity, did_you_mean, load_scene};
use bhippi_material::material::{Blend, LAYER, Look, Mask, Word};
use bhippi_material::{Library, Material, measured, photo, tone};
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use serde_json::{Map, Value, json};

use crate::agent::{inside, need_str, ok};
use crate::library::{Item, Loaded, Pack};
use crate::packed::MATERIALS;
use crate::pieces::online::Recipes;

/// So many materials in one answer.
const PAGE: usize = 20;
/// Pixels a side of the picture of one.
const SIDE: u32 = 320;

pub(crate) fn definitions() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let file = s("scenes/main.scene.json");
    let entity = s("The thing: its name or id in the scene");
    let part = s(
        "The name of the model's own material on that part, as material_read names them; without it all of the thing",
    );
    let set = json!({ "type": "object", "description": "What to change in it: { \"rust.spread\": 0.4, \"rust.main\": \"#8a4b38\", \"rust.mask.edges\": 1 }" });
    vec![
        tool(
            "material_search",
            "Finds materials by words and kind: metals, paints, woods, stones, cloth, glass and more, clean or worn. They lie right on any shape, in true size. An empty search lists the kinds.",
            json!({
                "query": s("Words, such as \"rusty iron\""),
                "kind": s("One kind, such as metals"),
                "offset": { "type": "integer", "minimum": 0, "description": "Start at next_offset to go on" },
            }),
            &[],
        ),
        tool(
            "material_read",
            "What can be set about a material, layer by layer; or, with file and entity, which parts a thing has and what lies on them.",
            json!({
                "material": s("Its name from material_search"), "set": set.clone(),
                "picture": { "type": "boolean", "description": "Show it on a ball, with what `set` changes" },
                "file": file.clone(), "entity": entity.clone(), "part": part.clone(),
            }),
            &[],
        ),
        tool(
            "material_put",
            "Puts a material on one part of a thing in a scene, or on all of it. Without `material` it changes the one that is there. The model's file stays as it is.",
            json!({
                "file": file.clone(), "entity": entity.clone(), "part": part.clone(),
                "material": s("Its name from material_search"), "set": set,
            }),
            &["file", "entity"],
        ),
        tool(
            "material_take_off",
            "Takes the material off one part of a thing, or without `part` all that lie on it. The model's own show again.",
            json!({ "file": file, "entity": entity, "part": part }),
            &["file", "entity"],
        ),
    ]
}

/// Every material there is: the program's, and those that the website has
/// besides, as far as they are known and this program can paint them.
pub fn all() -> Arc<Library> {
    type Kept = (Option<Arc<Recipes>>, Arc<Library>);
    static ALL: Mutex<Option<Kept>> = Mutex::new(None);
    let recipes = crate::pieces::online::recipes();
    let same = |of: &Option<Arc<Recipes>>| match (of, &recipes) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    let mut kept = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, library)) = kept.as_ref().filter(|(of, _)| same(of)) {
        return library.clone();
    }
    let library = Arc::new(with(Library::built_in(), recipes.as_deref().map_or(&[], |r| r)));
    *kept = Some((recipes, library.clone()));
    library
}

/// A library with more materials. One that it has stays as it is: things of
/// games must not change by themselves.
fn with(library: &Library, more: &[(String, String)]) -> Library {
    let mut out = library.clone();
    for (id, text) in more.iter().filter(|(id, _)| !library.materials.contains_key(id)) {
        let read = Material::read(id, text);
        // It may be of a surface that only a newer program can paint.
        if let Ok(m) = read.map_err(drop)
            && bhippi_material::check::check(library, &m).is_empty()
        {
            out.materials.insert(id.clone(), m);
        }
    }
    out
}

/// A material that the program does not have goes into the project with its
/// recipe, so that the game has it wherever it is played.
fn bring_recipe(root: &Path, look: &str) -> Result<Option<String>, EngineError> {
    let (at, all) = (recipe_of(look), all());
    let path = root.join(&at);
    if Library::built_in().materials.contains_key(look) || path.is_file() {
        return Ok(None);
    }
    let Some(m) = all.materials.get(look) else { return Ok(None) };
    let text = serde_json::to_string_pretty(m).expect("a material as text") + "\n";
    std::fs::create_dir_all(path.parent().unwrap_or(root))
        .and_then(|()| bhippi_formats::save::write_file(&path, text.as_bytes()))
        .map_err(|e| EngineError::new("write_failed", at.as_str(), e.to_string()))?;
    Ok(Some(at))
}

/// The shelf of them in the library, with a small picture of each: the list
/// is written by `tools/library/pieces.py`. What the website has besides
/// stands there too.
const SHELF: &str = "materials";

pub(crate) fn shelf() -> Loaded {
    let mut pack: Pack = serde_json::from_str(include_str!("../library/materials.json"))
        .unwrap_or_else(|_| Pack::empty("Materials"));
    pack.items.extend(crate::library_online::materials());
    Loaded::built_in(SHELF, pack)
}

/// The small picture of one (`materials/gold-polished.jpg`).
pub(crate) fn picture(name: &str) -> Option<Vec<u8>> {
    MATERIALS.file(name)
}

/// The name of the material that an item of the library is. It is laid on a
/// thing of a scene ([`lay`]) and is no file that could stand in one.
pub fn of<'a>(pack: &Loaded, item: &'a Item) -> Option<&'a str> {
    pack.is_built_in(SHELF).then_some(item.id.as_str())
}

/// How a material looks on a ball, and what can be set about it.
pub(crate) fn shown(
    root: &Path,
    look: &str,
    set: Option<&Value>,
) -> Result<ToolOutput, EngineError> {
    read(root, &json!({ "material": look, "picture": true, "set": set }))
}

/// Lays a material on a thing of a scene's file, on one part of it or
/// (`None`) on all of it, as `material_put` does for an AI.
pub fn lay(
    root: &Path,
    file: &str,
    entity: &str,
    part: Option<&str>,
    look: &str,
) -> Result<(), EngineError> {
    put(root, &json!({ "file": file, "entity": entity, "part": part, "material": look }))?;
    Ok(())
}

pub(crate) fn call(root: &Path, name: &str, args: &Value) -> Result<ToolOutput, EngineError> {
    match name {
        "material_search" => search(args),
        "material_read" => read(root, args),
        "material_put" => put(root, args),
        _ => take_off(root, args),
    }
}

/// A text among the arguments; an empty one counts as none.
fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())
}

fn search(args: &Value) -> Result<ToolOutput, EngineError> {
    crate::pieces::online::first_known();
    let library = all();
    let kinds = library.kinds();
    let kind = text(args, "kind").unwrap_or_default().to_lowercase();
    if !kind.is_empty() && !kinds.contains_key(kind.as_str()) {
        let all: Vec<&str> = kinds.keys().copied().collect();
        return Err(EngineError::new(
            "unknown_kind",
            "kind",
            format!("There is no kind `{kind}`."),
        )
        .suggest(did_you_mean(&kind, all.iter().copied()))
        .fix(format!("Kinds: {}.", all.join(", "))));
    }
    let Some(query) = text(args, "query").or((!kind.is_empty()).then_some("")) else {
        return Ok(ok(json!({ "kinds": kinds, "next": "Search with words, a kind, or both." })));
    };
    let mut found = Vec::new();
    for words in crate::library::in_other_words(query) {
        for m in library.find(&words.join(" "), &kind) {
            if !found.iter().any(|f: &&Material| f.id == m.id) {
                found.push(m);
            }
        }
    }
    let from = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let shown: Vec<Value> = (found.iter().skip(from).take(PAGE))
        .map(|m| json!({ "material": m.id, "name": m.name, "kind": m.kind, "about": m.about }))
        .collect();
    let next = match shown.is_empty() {
        true => "Every word has to fit: try fewer words, or a kind.",
        false => "material_put puts one on a thing; material_read says what can be set about it.",
    };
    let mut out = json!({ "found": found.len(), "materials": shown, "next": next });
    if from + PAGE < found.len() {
        out["next_offset"] = json!(from + PAGE);
    }
    Ok(ok(out))
}

/// The changes among the arguments.
fn changes(args: &Value) -> Result<Map<String, Value>, EngineError> {
    match args.get("set") {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(set)) => Ok(set.clone()),
        Some(other) => {
            Err(EngineError::new("bad_argument", "set", format!("{other} is no list of changes."))
                .fix("Name each thing with its new value: { \"rust.spread\": 0.4 }."))
        }
    }
}

fn material<'a>(library: &'a Library, name: &str) -> Result<&'a Material, EngineError> {
    library.materials.get(name).ok_or_else(|| {
        let all = library.materials.keys().map(String::as_str);
        EngineError::new("unknown_material", "material", format!("There is no material `{name}`."))
            .suggest(did_you_mean(name, all))
            .fix("material_search finds one by words.")
    })
}

/// A material with changes in it, as it will look.
fn changed(library: &Library, laid: &Laid) -> Result<Material, EngineError> {
    material(library, &laid.look)?.changed(library, &laid.set).map_err(|e| {
        EngineError::new("bad_change", "set", format!("{}: {e}", laid.look)).fix(
            "material_read says what can be set about it; engine_docs `materials` has every word.",
        )
    })
}

/// Copies the photographs that a material is painted from into the project,
/// where the game finds them wherever it is played; most have none. What is
/// there already stays. Whatever lays a material on a thing calls this before
/// it writes the scene. Gives the files that came.
pub fn bring_pictures(
    root: &Path,
    look: &str,
    set: &Map<String, Value>,
) -> Result<Vec<String>, EngineError> {
    let library = &*all();
    let laid = Laid { part: None, look: look.into(), set: set.clone() };
    let m = changed(library, &laid)?;
    let mut came: Vec<String> = bring_recipe(root, look)?.into_iter().collect();
    for name in library.photographs(&m) {
        let failed = |e: String| EngineError::new("write_failed", name, e);
        let files = photo(name).ok_or_else(|| failed("It is not in this program.".into()))?;
        for (at, file) in pictures_of(name).into_iter().zip(&files) {
            let path = root.join(&at);
            if path.is_file() {
                continue;
            }
            std::fs::create_dir_all(path.parent().unwrap_or(root))
                .and_then(|()| bhippi_formats::save::write_file(&path, file))
                .map_err(|e| failed(e.to_string()))?;
            came.push(at);
        }
    }
    Ok(came)
}

/// All that can be set about a material, as it is now.
fn about(library: &Library, m: &Material) -> Value {
    let layers = m.layers.iter().zip(m.names()).filter_map(|(l, name)| {
        let s = library.surfaces.get(&l.surface)?;
        let settings: Map<String, Value> = (s.sets.iter())
            .map(|q| {
                let now = l.set.get(&q.key).unwrap_or(&q.value);
                let line = format!("{now}, from {} to {}: {}", q.low, q.high, q.about);
                (q.key.clone(), line.into())
            })
            .collect();
        let colors: Map<String, Value> = (s.colors.iter())
            .map(|q| {
                let now = bhippi_material::color_of(l, s, &q.key).unwrap_or_default();
                (q.key.clone(), format!("{}: {}", tone::hex(now), q.about).into())
            })
            .collect();
        let mut all = json!({
            "layer": name, "about": s.about, "size_m": l.size.unwrap_or(s.size),
            "settings": settings, "colors": colors,
        });
        let look = bhippi_material::look_of(l, s);
        let more = [
            ("metal", json!(l.metal)),
            ("mask", json!(l.mask)),
            ("blend", json!(l.blend)),
            ("look", json!(look)),
            ("on", if l.off { json!(false) } else { Value::Null }),
        ];
        for (key, value) in more {
            if !value.is_null() && value != json!({}) {
                all[key] = value;
            }
        }
        Some(all)
    });
    json!({
        "material": m.id, "name": m.name, "kind": m.kind, "about": m.about,
        "layers_from_below": layers.collect::<Vec<_>>(),
        "next": "Change any of it with `set` in material_put, as \"layer.word\"; engine_docs `materials` has every word of masks and light.",
    })
}

/// How wide a ball shows it best, in metres: as the library's page has it, or
/// a little more than one tile of its first layer.
fn width(library: &Library, m: &Material) -> f64 {
    let tile = m
        .layers
        .first()
        .and_then(|l| l.size.or_else(|| library.surfaces.get(&l.surface).map(|s| s.size)));
    let own = m.show.as_ref().and_then(|s| s.size);
    own.unwrap_or((tile.unwrap_or(0.3) * 1.1).clamp(0.1, 3.0))
}

/// The material on a ball in the sun, as the game shows it.
fn ball(laid: &Laid, wide: f64) -> Result<image::RgbaImage, String> {
    let at = |x: f64, y: f64, z: f64| json!([x * wide, y * wide, z * wide]);
    let tilt = |degrees: f64| {
        let half = degrees.to_radians() / 2.0;
        json!([half.sin(), 0.0, 0.0, half.cos()])
    };
    let floor = json!({ "color": [0.4, 0.4, 0.4, 1.0], "roughness": 0.9 });
    let scene = json!({ "version": 1, "entities": [
        { "id": 1, "name": "camera", "components": {
            "transform": { "translation": at(0.0, 0.95, 2.5), "rotation": tilt(-10.0) },
            "camera": { "fov": 28, "near": 0.02 * wide, "far": 100.0 * wide } } },
        { "id": 2, "name": "sun", "components": {
            "transform": { "rotation": [-0.365, 0.2778, 0.1151, 0.8811] },
            "light": { "kind": "directional", "intensity": 2.2 },
            // Evenly bright: under a blue sky every mirror is blue.
            "sky": { "top": [0.62, 0.66, 0.72], "horizon": [0.92, 0.94, 0.96],
                     "ground": [0.4, 0.39, 0.38], "ambient": 0.5 } } },
        { "id": 3, "name": "floor", "components": {
            "transform": { "scale": at(30.0, 1.0, 30.0) },
            "mesh": { "primitive": "plane", "surface": floor } } },
        { "id": 4, "name": "ball", "components": {
            "transform": { "translation": at(0.0, 0.5, 0.0), "scale": at(1.0, 1.0, 1.0) },
            "mesh": { "primitive": "sphere" }, "looks": { "parts": [laid] } } },
    ] });
    let world = load_scene(&scene.to_string(), &bhippi_engine::registry(), "a ball")
        .map_err(|e| e.message)?;
    // One of the website is read from a project: this is all there is of it.
    let project = std::env::temp_dir().join("bhippi-materials");
    bring_recipe(&project, &laid.look).map_err(|e| e.message)?;
    let mut renderer = GameRenderer::new(&project)?;
    let f = renderer.render(&world, &[], &[], SIDE, SIDE)?;
    if let Some(e) = renderer.errors.first() {
        return Err(e.clone());
    }
    let rgba = f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    image::RgbaImage::from_raw(f.width, f.height, rgba).ok_or_else(|| "bad picture size".into())
}

/// A thing in a scene that has a model.
struct Thing {
    model: Option<String>,
    /// How the model's file calls its materials.
    parts: Vec<String>,
    looks: Looks,
}

impl Thing {
    fn find(root: &Path, file: &str, key: &str) -> Result<Self, EngineError> {
        let failed = |e: std::io::Error| EngineError::new("read_failed", file, e.to_string());
        let text = std::fs::read_to_string(inside(root, file)?).map_err(failed)?;
        let read = bhippi_engine::files::prefab::from_project(root);
        let registry = bhippi_engine::registry();
        let world = bhippi_engine::files::prefab::load(&text, &registry, file, &read)?;
        let id = |e| world.stable_id(e).map(|id| id.0.to_string());
        // What `save` can write to: the scene's own, not a prefab's inner ones.
        let own = |e: Entity| world.stable_id(e).is_none_or(|id| split_id(id).is_none());
        let found = world
            .entities()
            .find(|e| own(*e) && (world.name_of(*e) == key || id(*e).as_deref() == Some(key)));
        let with_mesh = || -> Vec<String> {
            let all = world.query::<MeshRenderer>().filter(|(e, _)| own(*e));
            all.map(|(e, _)| world.name_of(e)).collect()
        };
        let Some(e) = found else {
            let names: Vec<String> =
                world.entities().filter(|e| own(*e)).map(|e| world.name_of(e)).collect();
            return Err(EngineError::new(
                "unknown_entity",
                key,
                format!("No entity \"{key}\" in this scene."),
            )
            .suggest(did_you_mean(key, names.iter().map(String::as_str)))
            .fix(format!("These have a shape: {}.", with_mesh().join(", "))));
        };
        let Some(mesh) = world.get::<MeshRenderer>(e) else {
            return Err(EngineError::new(
                "no_mesh",
                key,
                format!("\"{key}\" has no shape of its own."),
            )
            .fix(format!("Name one that has: {}.", with_mesh().join(", "))));
        };
        let parts = match &mesh.model {
            Some(model) => parts_of(&inside(root, model)?),
            None => Vec::new(),
        };
        let looks = world.get::<Looks>(e).cloned().unwrap_or_default();
        Ok(Self { model: mesh.model.clone(), parts, looks })
    }

    /// The part that is asked for, when the model has it.
    fn part<'a>(&self, args: &'a Value) -> Result<Option<&'a str>, EngineError> {
        let Some(part) = text(args, "part") else { return Ok(None) };
        if self.parts.iter().any(|p| p == part) {
            return Ok(Some(part));
        }
        let fix = match self.parts.is_empty() {
            true => "It is of one piece: leave `part` out.".into(),
            false => format!("Its parts: {}.", self.parts.join(", ")),
        };
        Err(EngineError::new("unknown_part", part, format!("The thing has no part `{part}`."))
            .suggest(did_you_mean(part, self.parts.iter().map(String::as_str)))
            .fix(fix))
    }

    /// Writes what lies on it into the scene, as every other edit is.
    fn save(&self, root: &Path, file: &str, key: &str) -> Result<(), EngineError> {
        let value = match self.looks.parts.is_empty() {
            true => Value::Null,
            false => json!(self.looks),
        };
        let at = inside(root, file)?;
        let write = |value: &Value| {
            let edit = json!({ "entity": key, "component": "looks", "value": value });
            crate::project::edit_scene(root, &at, file, "scene_set_component", &edit)
        };
        write(&value)?;
        // An instance that says nothing has what its prefab has: an empty
        // list covers that.
        if value.is_null() && !Self::find(root, file, key)?.looks.parts.is_empty() {
            write(&json!({ "parts": [] }))?;
        }
        Ok(())
    }

    /// Each part and what lies on it.
    fn told(&self) -> Vec<Value> {
        let one = |part: &str| match self.looks.on(part) {
            Some(l) if l.set.is_empty() => json!({ "part": part, "material": l.look }),
            Some(l) => json!({ "part": part, "material": l.look, "set": l.set }),
            None => json!({ "part": part }),
        };
        self.parts.iter().map(|p| one(p)).collect()
    }
}

/// How a model's file calls its materials, each once: the parts of it that a
/// material can be laid on by itself.
pub fn parts_of(model: &Path) -> Vec<String> {
    let names: Vec<String> = match bhippi_formats::head(model) {
        Some(head) => (head["materials"].as_array().into_iter().flatten())
            .filter_map(|m| m["name"].as_str().map(str::to_string))
            .collect(),
        None => bhippi_formats::read_parts(model)
            .map(|m| m.materials.into_iter().map(|m| m.name).collect())
            .unwrap_or_default(),
    };
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn read(root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
    let library = &*all();
    let set = changes(args)?;
    if let Some(name) = text(args, "material") {
        let laid = Laid { part: None, look: name.into(), set };
        let m = changed(library, &laid)?;
        let mut out = ok(about(library, &m));
        if args.get("picture").and_then(Value::as_bool).unwrap_or(false) {
            let wide = width(library, &m);
            let img = ball(&laid, wide).map_err(|e| EngineError::new("no_picture", name, e))?;
            crate::asset_tools::show(&mut out, &img, format!("{name} on a ball {wide:.2} m wide"))?;
        }
        return Ok(out);
    }
    let Some(file) = text(args, "file") else {
        return Err(EngineError::new(
            "missing_argument",
            "material",
            "Name a material, or a file and an entity.",
        )
        .fix("material_search finds materials."));
    };
    let thing = Thing::find(root, file, need_str(args, "entity")?)?;
    let part = thing.part(args)?;
    let mut out = json!({ "model": thing.model, "parts": thing.told() });
    if let Some(all) = thing.looks.parts.iter().rev().find(|l| l.part.is_none()) {
        out["on_all_the_rest"] = json!({ "material": all.look, "set": all.set });
    }
    // With a part, or on a thing that is of one piece, all about it.
    if let Some(l) = thing
        .looks
        .on(part.unwrap_or_default())
        .filter(|_| part.is_some() || thing.parts.is_empty())
    {
        out["there"] = about(library, &changed(library, l)?);
    }
    out["next"] = json!("material_put with one of these parts, or without `part` on all of it.");
    Ok(ok(out))
}

/// Lays `new` over what was there: objects into each other, the rest in its
/// place.
fn over(was: &mut Value, new: Value) {
    match (was, new) {
        (Value::Object(was), Value::Object(new)) => {
            for (k, v) in new {
                over(was.entry(k).or_insert(Value::Null), v);
            }
        }
        (was, new) => *was = new,
    }
}

/// The changes that were there with new ones over them. `null` for a change
/// that was there takes it back.
fn together(library: &Library, was: &Laid, new: Map<String, Value>) -> Map<String, Value> {
    let own = library.materials.get(&was.look).map(Material::names).unwrap_or_default();
    let mut out = was.set.clone();
    for (path, value) in new {
        // A layer that goes takes its other changes along.
        if value.is_null() && !path.contains('.') {
            let below = format!("{path}.");
            out.retain(|k, _| !k.starts_with(&below));
        }
        // What an object says now counts more than a single word before.
        let said = |rest: &str| value.pointer(&format!("/{}", rest.replace('.', "/"))).is_some();
        let below = format!("{path}.");
        out.retain(|k, _| !k.strip_prefix(&below).is_some_and(said));
        // One of the library's layers has to be named to be gone.
        if value.is_null()
            && out.remove(&path).is_some_and(|v| !v.is_null())
            && !own.contains(&path)
        {
            continue;
        }
        over(out.entry(path).or_insert(Value::Null), value);
    }
    out
}

fn put(root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
    let library = &*all();
    let (file, key) = (need_str(args, "file")?, need_str(args, "entity")?);
    let set = changes(args)?;
    let mut thing = Thing::find(root, file, key)?;
    let part = thing.part(args)?;
    let own = part.map(str::to_string);
    let laid = match (text(args, "material"), thing.looks.on(part.unwrap_or_default())) {
        (Some(name), _) => Laid { part: own.clone(), look: name.into(), set },
        (None, Some(was)) => {
            Laid { part: own.clone(), look: was.look.clone(), set: together(library, was, set) }
        }
        (None, None) => {
            return Err(EngineError::new(
                "missing_argument",
                "material",
                "No material lies there yet: name one.",
            )
            .fix("material_search finds one by words."));
        }
    };
    let m = changed(library, &laid)?;
    let wrong = bhippi_material::check::check(library, &m);
    if let Some(e) = wrong.first() {
        return Err(EngineError::new("bad_change", "set", format!("{}: {e}", laid.look))
            .fix("material_read says what can be set about it."));
    }
    let answer = json!({ "material": laid.look, "set": laid.set });
    // One for all comes first, so that the file reads as it counts.
    thing.looks.parts.retain(|l| l.part != own);
    let at = if own.is_none() { 0 } else { thing.looks.parts.len() };
    thing.looks.parts.insert(at, laid);
    thing.save(root, file, key)?;
    let mut out = json!({
        "file": file, "entity": key, "on": own.as_deref().unwrap_or("all of it"), "now": answer,
        "next": "game_screenshot shows it. material_put without `material` changes it, material_take_off takes it off.",
    });
    let others: Vec<&String> = thing.looks.parts.iter().filter_map(|l| l.part.as_ref()).collect();
    if own.is_none() && !others.is_empty() {
        out["parts_that_keep_their_own"] = json!(others);
    }
    Ok(ok(out))
}

fn take_off(root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
    let (file, key) = (need_str(args, "file")?, need_str(args, "entity")?);
    let mut thing = Thing::find(root, file, key)?;
    // A part that the model has no more can still be named here.
    let part = text(args, "part");
    let before = thing.looks.parts.len();
    thing.looks.parts.retain(|l| part.is_some() && l.part.as_deref() != part);
    if thing.looks.parts.len() == before {
        let on: Vec<&str> =
            (thing.looks.parts.iter()).map(|l| l.part.as_deref().unwrap_or("all of it")).collect();
        let fix = match on.is_empty() {
            true => "Its model's own materials show already.".into(),
            false => format!("Materials lie on: {}. Without `part` all of them go.", on.join(", ")),
        };
        let where_ = part.map_or_else(|| key.to_string(), |p| format!("{key}, {p}"));
        return Err(EngineError::new(
            "nothing_there",
            where_,
            "No material of the library lies there by itself.",
        )
        .fix(fix));
    }
    thing.save(root, file, key)?;
    Ok(ok(json!({
        "file": file, "entity": key, "taken_off": before - thing.looks.parts.len(),
        "left": thing.looks.parts,
    })))
}

/// `engine_docs` topic `materials`. Its scene is loaded by a test.
const GUIDE: &str = r##"# Materials of the library

Materials that lie right on any shape: they are laid on from three sides in true metres, so nothing
stretches, and the model needs no UVs. Each is up to eight layers, one over the other, with settings,
colours, a mask that says where it lies, and measured optics.

- material_search { query: "rusty iron" } or { kind: "woods" }; an empty search lists the kinds.
- material_read { material: "steel-brushed", picture: true }: its layers from below, every setting, and
  how it looks on a ball. With file and entity instead: which parts a thing has and what lies on them.
- material_put { file: "scenes/main.scene.json", entity: "car", part: "paint", material: "steel-brushed" }.
  A part is what the model's own file calls its material there. Without part it lies on all of the
  thing but the parts that have one of their own. Without material it changes the one that is there.
- material_take_off { file, entity, part }: the model's own shows again; without part, everywhere.

`set` names what is different, as "layer.word" (a word alone means the first layer, or the only one that has it):
  "rust.spread": 0.4                  a setting of the layer rust
  "rust.main": "#8a4b38"              a colour: "#rrggbb", [r, g, b] in linear light, or one number for a grey
  "rust.mask.edges": 1                where it lies
  "paint.coat": 0.5                   what light does with it
  "metal_brushed.metal": "copper"     a measured metal gives its colour
  "dust": { "mask": { "up": 1 } }     one more layer, of the surface dust; "place": 1 is the lowest
  "rust.on": false, "rust": null      hides a layer, takes it off
  "rust.spread": null                 as it was before

It is the component `looks` of that one thing, so scene_set_component can write it too. The model's file
never changes. It shows in the game, in game_screenshot and in the editor's lit view; a thing with it
shows no dents or mud there. `set` may be left out:
```scene
{ "version": 1, "entities": [
  { "id": 1, "name": "ball", "components": {
    "transform": {}, "mesh": { "primitive": "sphere" },
    "looks": { "parts": [ { "look": "gold-polished" },
      { "part": "paint", "look": "steel-brushed", "set": { "metal_brushed.metal": "copper" } } ] } } } ] }
```
"##;

pub(crate) fn guide() -> String {
    let mut out = GUIDE.to_string();
    let mut words = |title: &str, all: &[Word]| {
        out.push_str(&format!("\n{title}:\n"));
        for w in all {
            let range = w.range.map_or("a colour".into(), |(low, high)| format!("{low} to {high}"));
            out.push_str(&format!("- {} ({range}): {}\n", w.key, w.about));
        }
    };
    words("Of a layer itself", LAYER);
    words(
        "mask, where it lies; the shares add up, and a layer without any lies everywhere",
        Mask::WORDS,
    );
    words("blend, how it lies on what is under it", Blend::WORDS);
    words("look, what light does with it", Look::WORDS);
    let metals: Vec<&str> = measured::metals().keys().map(String::as_str).collect();
    out.push_str(&format!(
        "\nMeasured metals: {}.\n\nSurfaces that a layer can be of:\n",
        metals.join(", ")
    ));
    let library = Library::built_in();
    let mut kinds: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for s in library.surfaces.values() {
        kinds.entry(&s.kind).or_default().push(&s.id);
    }
    for (kind, names) in kinds {
        out.push_str(&format!("- {kind}: {}\n", names.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_formats::glb_scene::{Scene, SceneMaterial, SceneMesh, SceneNode, write_scene};

    const SCENE: &str = "scenes/main.scene.json";

    /// A project with a thing of two parts, `paint` and `glass`.
    fn project(tag: &str) -> tempfile::TempDir {
        let dir = tempfile::Builder::new().prefix(tag).tempdir().unwrap();
        for d in ["scenes", "assets"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        let part = |name: &str| SceneMaterial { name: name.into(), ..Default::default() };
        let mesh = |material| SceneMesh {
            name: "side".into(),
            material,
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0; 2]; 3],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let node =
            SceneNode { name: "body".into(), meshes: vec![mesh(0), mesh(1)], ..Default::default() };
        let model = Scene {
            name: "car".into(),
            nodes: vec![node],
            materials: vec![part("paint"), part("glass")],
            ..Default::default()
        };
        std::fs::write(dir.path().join("assets/car.glb"), write_scene(&model).unwrap()).unwrap();
        let scene = json!({ "version": 1, "entities": [
            { "id": 1, "name": "car", "components": { "transform": {}, "mesh": { "model": "assets/car.glb" } } },
            { "id": 2, "name": "lamp", "components": { "transform": {}, "light": {} } } ] });
        std::fs::write(dir.path().join(SCENE), scene.to_string()).unwrap();
        dir
    }

    fn said(out: Result<ToolOutput, EngineError>) -> Value {
        let out = out.unwrap();
        serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap()
    }

    fn looks(root: &Path) -> Value {
        let scene: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(SCENE)).unwrap()).unwrap();
        scene["entities"][0]["components"]["looks"].clone()
    }

    #[test]
    fn materials_are_found_and_read() {
        let root = Path::new(".");
        let kinds = said(call(root, "material_search", &json!({})));
        assert!(kinds["kinds"]["metals"].as_u64().unwrap() > 10, "{kinds}");
        let found = said(call(root, "material_search", &json!({ "query": "brushed steel" })));
        let names: Vec<&str> = found["materials"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["material"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"steel-brushed"), "{names:?}");
        let e = call(root, "material_search", &json!({ "kind": "metal" })).unwrap_err();
        assert_eq!(e.did_you_mean, ["metals"]);
        // Page after page gives every one of a kind once.
        let (mut all, mut from) = (Vec::new(), 0);
        loop {
            let page =
                said(call(root, "material_search", &json!({ "kind": "metals", "offset": from })));
            all.extend(
                page["materials"].as_array().unwrap().iter().map(|m| m["material"].to_string()),
            );
            match page["next_offset"].as_u64() {
                Some(next) => from = next,
                None => break,
            }
        }
        let count = all.len() as u64;
        all.sort();
        all.dedup();
        assert_eq!((all.len() as u64, count), (count, kinds["kinds"]["metals"].as_u64().unwrap()));

        let steel = said(call(root, "material_read", &json!({ "material": "steel-brushed" })));
        let layer = &steel["layers_from_below"][0];
        assert_eq!(layer["metal"], "stainless", "{steel}");
        assert!(layer["settings"].as_object().is_some_and(|s| !s.is_empty()), "{layer}");
        assert!(layer["colors"]["main"].as_str().unwrap().starts_with('#'), "{layer}");
        let e = call(root, "material_read", &json!({ "material": "steel-brushd" })).unwrap_err();
        assert!(e.did_you_mean.contains(&"steel-brushed".to_string()), "{e:?}");
    }

    /// On a part, changed there, on all of it, and off again; the model's file
    /// stays as it was.
    #[test]
    fn a_material_goes_on_a_part_and_off_again() {
        let dir = project("bhippi-looks-tool");
        let root = dir.path();
        let model = std::fs::read(root.join("assets/car.glb")).unwrap();
        let go = |name: &str, more: Value| {
            let mut args = json!({ "file": SCENE, "entity": "car" });
            for (k, v) in more.as_object().unwrap() {
                args[k] = v.clone();
            }
            call(root, name, &args)
        };
        let parts = said(go("material_read", json!({})));
        assert_eq!(parts["parts"], json!([{ "part": "paint" }, { "part": "glass" }]));

        let e =
            go("material_put", json!({ "part": "pant", "material": "gold-polished" })).unwrap_err();
        assert_eq!((e.code.as_str(), e.did_you_mean), ("unknown_part", vec!["paint".to_string()]));
        let e = go("material_put", json!({ "part": "paint" })).unwrap_err();
        assert!(e.message.contains("name one"), "{e:?}");
        assert!(looks(root).is_null(), "nothing is written when it is refused");

        let set = json!({ "metal_brushed.metal": "copper" });
        go("material_put", json!({ "part": "paint", "material": "steel-brushed", "set": set }))
            .unwrap();
        let one = json!({ "part": "paint", "look": "steel-brushed", "set": set });
        assert_eq!(looks(root), json!({ "parts": [one] }));
        // More changes come to those that are there, and go again.
        let dust = json!({ "dust": { "mask": { "up": 1 } }, "dust.mask.noise": 0.5 });
        let now = said(go("material_put", json!({ "part": "paint", "set": dust })));
        assert_eq!(now["now"]["set"].as_object().unwrap().len(), 3, "{now}");
        let there = said(go("material_read", json!({ "part": "paint" })));
        assert_eq!(there["there"]["layers_from_below"][1]["layer"], "dust", "{there}");
        // Told as an object once more: what it does not name stays.
        let more = json!({ "dust": { "mask": { "noise": 0.7 } } });
        let now = said(go("material_put", json!({ "part": "paint", "set": more })));
        let set_now = json!({ "metal_brushed.metal": "copper", "dust": { "mask": { "up": 1, "noise": 0.7 } } });
        assert_eq!(now["now"]["set"], set_now);
        let e = go("material_put", json!({ "part": "paint", "set": { "dust.mask.upp": 1 } }))
            .unwrap_err();
        assert!(e.message.contains("up"), "{e:?}");
        go("material_put", json!({ "part": "paint", "set": { "dust": null } })).unwrap();
        assert_eq!(looks(root)["parts"][0]["set"], set, "the layer took its changes along");

        // On all the rest; the part keeps its own.
        let all = said(go("material_put", json!({ "material": "gold-polished" })));
        assert_eq!(all["parts_that_keep_their_own"], json!(["paint"]));
        let parts = said(go("material_read", json!({})));
        assert_eq!(parts["parts"][0]["material"], "steel-brushed");
        assert_eq!(parts["parts"][1]["material"], "gold-polished");
        // Changing it on one part only makes that one's own.
        go("material_put", json!({ "part": "glass", "set": { "tint": 0.5 } })).unwrap();
        assert_eq!(looks(root)["parts"].as_array().unwrap().len(), 3);

        go("material_take_off", json!({ "part": "paint" })).unwrap();
        assert_eq!(looks(root)["parts"].as_array().unwrap().len(), 2);
        assert_eq!(
            go("material_take_off", json!({ "part": "paint" })).unwrap_err().code,
            "nothing_there"
        );
        go("material_take_off", json!({})).unwrap();
        assert!(looks(root).is_null(), "as it was: {}", looks(root));
        assert!(go("material_take_off", json!({})).is_err());
        assert!(
            std::fs::read(root.join("assets/car.glb")).unwrap() == model,
            "the model never changed"
        );

        let lamp = call(
            root,
            "material_put",
            &json!({ "file": SCENE, "entity": "lamp", "material": "gold-polished" }),
        );
        assert!(lamp.unwrap_err().fix.contains("car"), "it says which things have a shape");
    }

    /// A material that is painted from a photograph brings its pictures along,
    /// once, and the project is whole with them.
    #[test]
    fn pictures_come_along() {
        let dir = project("bhippi-looks-photo");
        let root = dir.path();
        let library = Library::built_in();
        let with = |m: &&Material| !library.photographs(m).is_empty();
        let m = library.materials.values().find(with).unwrap();
        let args = json!({ "file": SCENE, "entity": "car", "material": m.id });
        call(root, "material_put", &args).unwrap();
        for at in library.photographs(m).into_iter().flat_map(pictures_of) {
            let picture = std::fs::read(root.join(&at)).unwrap();
            assert!(picture.starts_with(b"\xff\xd8"), "{at}");
            std::fs::write(root.join(&at), "mine").unwrap();
        }
        assert_eq!(bring_pictures(root, &m.id, &Map::new()).unwrap(), Vec::<String>::new());
        let first = &pictures_of(library.photographs(m)[0])[0];
        assert_eq!(std::fs::read(root.join(first)).unwrap(), b"mine", "what is there stays");
        assert_eq!(
            bring_pictures(root, "steel-brushed", &Map::new()).unwrap(),
            Vec::<String>::new()
        );
        assert!(bring_pictures(root, "no-such", &Map::new()).is_err());
    }

    /// What it costs is told with `--nocapture`.
    #[test]
    fn a_material_shows_on_a_ball() {
        if let Err(e) = GameRenderer::new(&std::env::temp_dir()) {
            eprintln!("no graphics adapter ({e}): skipped");
            return;
        }
        let start = std::time::Instant::now();
        let args = json!({ "material": "gold-polished", "picture": true });
        let out = call(Path::new("."), "material_read", &args).unwrap();
        eprintln!("a picture of a material took {:.1} s", start.elapsed().as_secs_f64());
        assert_eq!(out.content[1]["type"], "image");
        let gold = Laid { part: None, look: "gold-polished".into(), set: Map::new() };
        let img = ball(&gold, 0.3).unwrap();
        if let Some(to) = std::env::var_os("BHIPPI_SHOW") {
            img.save(Path::new(&to).join("ball.png")).unwrap();
        }
        // Below the middle it mirrors the grey floor, in gold; above it the
        // blue of the sky. The corner is sky.
        let [r, _, b, _] = img.get_pixel(SIDE / 2, SIDE * 7 / 10).0;
        assert!(r > b.saturating_add(25), "{r} {b}");
        let [r, _, b, _] = img.get_pixel(4, 4).0;
        assert!(b > r, "{r} {b}");
    }

    /// One layer of the library's own that is taken off stays named.
    #[test]
    fn taking_back_a_change_is_not_taking_off_a_layer() {
        let library = Library::built_in();
        let laid = |set: Value| Laid {
            part: None,
            look: "steel-brushed".into(),
            set: set.as_object().unwrap().clone(),
        };
        let after = |was: Value, new: Value| {
            Value::Object(together(library, &laid(was), new.as_object().unwrap().clone()))
        };
        let gone = json!({ "metal_brushed": null });
        assert_eq!(after(json!({ "metal_brushed.metal": "gold" }), gone.clone()), gone);
        assert_eq!(after(gone.clone(), gone.clone()), gone);
        assert_eq!(after(json!({ "bump": 2 }), json!({ "bump": null })), json!({}));
        assert_eq!(after(json!({ "bump": 2 }), json!({ "bump": 1 })), json!({ "bump": 1 }));
    }

    #[test]
    fn the_guide_is_whole_and_its_scene_loads() {
        let text = guide();
        assert!(text.len() < 16_000, "it reaches an agent in one piece: {}", text.len());
        for w in LAYER.iter().chain(Mask::WORDS).chain(Blend::WORDS).chain(Look::WORDS) {
            assert!(text.contains(&format!("\n- {} (", w.key)), "{}", w.key);
        }
        let scene = crate::docs::example(GUIDE, "scene").join("\n");
        let world =
            bhippi_engine::world::load_scene(&scene, &bhippi_engine::registry(), "s").unwrap();
        let looks = world.query::<Looks>().next().unwrap().1.clone();
        for l in &looks.parts {
            changed(Library::built_in(), l).unwrap();
        }
        // Every tool is told of, and each line of `set` is one that works.
        for d in definitions() {
            assert!(text.contains(d["name"].as_str().unwrap()), "{}", d["name"]);
        }
    }

    /// What its prefab lays on an instance comes off, and a prefab's inner
    /// parts are not taken for things of the scene.
    #[test]
    fn an_instance_of_a_prefab_has_its_own_materials() {
        let dir = project("bhippi-looks-prefab");
        let root = dir.path();
        let cube = || json!({ "primitive": "cube" });
        let prefab = json!({ "version": 1, "entities": [
            { "id": 1, "name": "crate", "components": { "mesh": cube(),
                "looks": { "parts": [{ "look": "gold-polished" }] } } },
            { "id": 2, "parent": 1, "name": "lid", "components": { "mesh": cube() } },
            { "id": 3, "parent": 1, "name": "hinge", "components": { "mesh": cube() } } ] });
        std::fs::create_dir_all(root.join("prefabs")).unwrap();
        std::fs::write(root.join("prefabs/crate.prefab.json"), prefab.to_string()).unwrap();
        let scene = json!({ "version": 1, "entities": [
            { "id": 1, "name": "box", "prefab": "prefabs/crate.prefab.json", "components": {} },
            { "id": 2, "name": "lid", "components": { "mesh": cube() } } ] });
        std::fs::write(root.join(SCENE), scene.to_string()).unwrap();
        let go = |name: &str, entity: &str| {
            let mut args = json!({ "file": SCENE, "entity": entity });
            if name == "material_put" {
                args["material"] = "steel-brushed".into();
            }
            call(root, name, &args)
        };
        let looks = |entity: usize| {
            let text = std::fs::read_to_string(root.join(SCENE)).unwrap();
            let scene: Value = serde_json::from_str(&text).unwrap();
            scene["entities"][entity]["components"]["looks"].clone()
        };

        assert_eq!(said(go("material_take_off", "box"))["taken_off"], 1);
        assert_eq!(looks(0), json!({ "parts": [] }), "over what its prefab has");
        assert_eq!(go("material_take_off", "box").unwrap_err().code, "nothing_there");
        go("material_put", "box").unwrap();
        assert_eq!(looks(0)["parts"][0]["look"], "steel-brushed");

        go("material_put", "lid").unwrap();
        assert_eq!(looks(1)["parts"][0]["look"], "steel-brushed", "the scene's own lid");
        let e = go("material_put", "hinge").unwrap_err();
        assert_eq!(e.code, "unknown_entity");
        assert!(e.fix.contains("box") && !e.fix.contains("hinge"), "{e:?}");
    }

    #[test]
    fn a_material_of_the_website_joins_and_comes_with_its_recipe() {
        let ours = Library::built_in();
        let gold = &ours.materials["gold-polished"];
        let text = |m: &Material| serde_json::to_string(m).unwrap();
        let named = |name: &str| Material { name: name.into(), ..gold.clone() };
        let mut strange = named("Of tomorrow");
        strange.layers[0].surface = "not_there_yet".into();
        let all = with(
            ours,
            &[
                ("gold-new".into(), text(&named("Gold, new"))),
                ("gold-polished".into(), text(&named("Another"))),
                ("tomorrow".into(), text(&strange)),
                ("broken".into(), "{".into()),
            ],
        );
        assert_eq!(all.materials.len(), ours.materials.len() + 1);
        assert_eq!(all.materials["gold-new"].name, "Gold, new");
        assert_eq!(all.materials["gold-polished"].name, gold.name, "ours stay as they are");

        // The engine reads one from the project that the program has not.
        let dir = project("site-material");
        let at = dir.path().join(recipe_of("gold-new"));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, text(&all.materials["gold-new"])).unwrap();
        let read = |look: &str| bhippi_engine::looks::material(ours, dir.path(), look);
        assert_eq!(read("gold-new").unwrap().name, "Gold, new");
        assert_eq!(read("gold-polished").unwrap().name, gold.name);
        assert!(read("../gold-new").is_err() && read("gold-old").is_err());
    }
}
