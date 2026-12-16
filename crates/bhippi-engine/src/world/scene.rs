//! Scenes as text (engine plan §5.4, principle 4): a world saved as JSON.
//! The entity tree is written as a flat list in tree order (each root, then
//! its subtree, depth first), each entry naming its parent; children keep
//! the order they appear in. Flat means no nesting limit on how deep a tree
//! can be, and small diffs when one entity changes.
//!
//! ```json
//! { "$schema": "…/scene.schema.json", "version": 1,
//!   "entities": [
//!     { "id": 1, "name": "Level 1" },
//!     { "id": 2, "parent": 1, "name": "Player",
//!       "components": { "transform": {"translation":[1.5,0.0,-2.25], …} } } ] }
//! ```
//!
//! Saving the same world always gives the same bytes (components by name,
//! each value on one line with the shortest numbers that read back
//! exactly), so a scene saved, loaded and saved again is byte-identical.
//! Loading accepts entries in any order and reports every mistake as an
//! [`EngineError`] with its place in the file.

use std::any::TypeId;
use std::collections::{BTreeMap, HashMap};

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::value::RawValue;

use super::{EngineError, Entity, Name, StableId, Transform, World, did_you_mean};

/// The scene file version this engine writes and reads.
pub const SCENE_VERSION: u64 = 1;
const SCHEMA: &str = "https://bhippi.dev/schemas/scene.schema.json";
const FIELDS: [&str; 6] = ["id", "parent", "name", "components", "prefab", "overrides"];

/// A component scene files can hold. `check` refuses values that must not
/// be saved or loaded (NaN positions, …), with a reason.
pub trait SceneComponent:
    Serialize + DeserializeOwned + JsonSchema + Send + Sync + 'static
{
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

type SaveFn = fn(&World, Entity) -> Option<Result<Box<RawValue>, String>>;
type LoadFn = fn(&mut World, Entity, &Value) -> Result<(), String>;
type SchemaFn = fn(&mut SchemaGenerator) -> Schema;

struct Entry {
    save: SaveFn,
    load: LoadFn,
    schema: SchemaFn,
}

/// The component types scene files may hold, by their file name.
pub struct Registry {
    by_name: BTreeMap<&'static str, Entry>,
    by_type: HashMap<TypeId, &'static str>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    /// The engine's own components (`transform`).
    pub fn new() -> Self {
        let mut r = Self { by_name: BTreeMap::new(), by_type: HashMap::new() };
        r.register::<Transform>("transform");
        r
    }

    /// Lets scene files hold `T` under `name` (lowercase, hyphenated).
    pub fn register<T: SceneComponent>(&mut self, name: &'static str) {
        fn save<T: SceneComponent>(w: &World, e: Entity) -> Option<Result<Box<RawValue>, String>> {
            let v = w.get::<T>(e)?;
            Some(
                v.check()
                    .and_then(|()| serde_json::value::to_raw_value(v).map_err(|e| e.to_string())),
            )
        }
        fn load<T: SceneComponent>(w: &mut World, e: Entity, v: &Value) -> Result<(), String> {
            let value = T::deserialize(v).map_err(|e| e.to_string())?;
            value.check()?;
            w.insert(e, value);
            Ok(())
        }
        fn schema<T: SceneComponent>(generator: &mut SchemaGenerator) -> Schema {
            generator.subschema_for::<T>()
        }
        self.by_name.insert(name, Entry { save: save::<T>, load: load::<T>, schema: schema::<T> });
        self.by_type.insert(TypeId::of::<T>(), name);
    }

    /// Each registered component's name and JSON Schema, in name order
    /// (shared definitions go into `generator`).
    pub fn component_schemas(&self, generator: &mut SchemaGenerator) -> Vec<(&'static str, Value)> {
        self.by_name
            .iter()
            .map(|(name, entry)| (*name, (entry.schema)(generator).to_value()))
            .collect()
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.by_name.keys().copied()
    }

    /// A component of `e` as JSON, by its file name (`None` when absent).
    pub fn get_json(&self, world: &World, e: Entity, name: &str) -> Option<Value> {
        let entry = self.by_name.get(name)?;
        let raw = (entry.save)(world, e)?.ok()?;
        serde_json::from_str(raw.get()).ok()
    }

    /// Sets a component of `e` from JSON, by its file name; the value is
    /// checked like a scene file's.
    pub fn set_json(
        &self,
        world: &mut World,
        e: Entity,
        name: &str,
        value: &Value,
    ) -> Result<(), String> {
        let entry = self.by_name.get(name).ok_or_else(|| format!("no component named '{name}'"))?;
        (entry.load)(world, e, value)
    }

    pub fn name_of<T: 'static>(&self) -> Option<&'static str> {
        self.by_type.get(&TypeId::of::<T>()).copied()
    }
}

#[derive(Serialize)]
struct DocOut {
    #[serde(rename = "$schema")]
    schema: &'static str,
    version: u64,
    entities: Vec<EntityOut>,
}

#[derive(Serialize)]
struct EntityOut {
    id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    components: BTreeMap<&'static str, Box<RawValue>>,
}

/// The world as scene JSON (two-space indent, a newline at the end). A
/// component whose `check` fails stops the save with an error naming it.
pub fn save_scene(world: &World, registry: &Registry) -> Result<String, EngineError> {
    let id_of = |e: Entity| world.stable_id(e).map_or(0, |s| s.0);
    let mut entities = Vec::with_capacity(world.len());
    for e in world.walk() {
        let mut components = BTreeMap::new();
        for (name, entry) in &registry.by_name {
            match (entry.save)(world, e) {
                Some(Ok(raw)) => {
                    components.insert(*name, raw);
                }
                Some(Err(why)) => {
                    return Err(EngineError::new(
                        "bad_value",
                        format!("entity {} ('{}') component '{name}'", id_of(e), world.name_of(e)),
                        format!("'{name}' cannot be saved: {why}."),
                    )
                    .fix(format!("Set a valid '{name}' before saving.")));
                }
                None => {}
            }
        }
        entities.push(EntityOut {
            id: id_of(e),
            parent: world.parent(e).map(id_of),
            name: world.get::<Name>(e).filter(|n| !n.0.is_empty()).map(|n| n.0.clone()),
            components,
        });
    }
    let doc = DocOut { schema: SCHEMA, version: SCENE_VERSION, entities };
    let mut text = serde_json::to_string_pretty(&doc).expect("scene JSON");
    text.push('\n');
    Ok(text)
}

/// A world from scene JSON. `file` names the file in errors.
pub fn load_scene(text: &str, registry: &Registry, file: &str) -> Result<World, EngineError> {
    let at = |pointer: &str| format!("{file}:{pointer}");
    let doc: Value = serde_json::from_str(text).map_err(|e| {
        EngineError::new(
            "bad_json",
            format!("{file}:{}:{}", e.line(), e.column()),
            format!("Not valid JSON: {e}."),
        )
        .fix("Fix the JSON syntax at that line and column.")
    })?;
    let version = doc.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version > SCENE_VERSION {
        return Err(EngineError::new(
            "newer_version",
            at("/version"),
            format!(
                "This scene is version {version}; this engine reads up to version {SCENE_VERSION}."
            ),
        )
        .fix("Update Bhippi, or save the scene again with this version."));
    }
    if version == 0 {
        return Err(EngineError::new(
            "no_version",
            at("/version"),
            "The scene has no \"version\".",
        )
        .fix(format!("Add \"version\": {SCENE_VERSION} at the top level.")));
    }
    let Some(list) = doc.get("entities").and_then(Value::as_array) else {
        return Err(EngineError::new(
            "no_entities",
            at("/entities"),
            "The scene has no \"entities\" list.",
        )
        .fix("Add \"entities\": [] at the top level."));
    };

    // First every entity with its name and components, then the tree.
    let mut world = World::new();
    let mut parents: Vec<(Entity, u64, String)> = Vec::new();
    for (i, v) in list.iter().enumerate() {
        let pointer = format!("/entities/{i}");
        let Some(obj) = v.as_object() else {
            return Err(EngineError::new(
                "bad_entity",
                at(&pointer),
                "An entity must be a JSON object.",
            )
            .fix("Write the entity as { \"id\": …, \"components\": { … } }."));
        };
        for key in obj.keys() {
            if !FIELDS.contains(&key.as_str()) {
                return Err(EngineError::new(
                    "unknown_field",
                    at(&format!("{pointer}/{key}")),
                    format!("Entities have no field '{key}'."),
                )
                .suggest(did_you_mean(key, FIELDS))
                .fix("Use only id, parent, name, components, prefab and overrides."));
            }
        }
        let id = obj.get("id").and_then(Value::as_u64).unwrap_or(0);
        let e = world.spawn_with_id(StableId(id)).map_err(|mut err| {
            err.location = at(&format!("{pointer}/id"));
            err
        })?;
        if let Some(p) = obj.get("parent") {
            let place = at(&format!("{pointer}/parent"));
            let Some(p) = p.as_u64() else {
                return Err(EngineError::new(
                    "bad_value",
                    place,
                    "\"parent\" must be another entity's id.",
                )
                .fix("Write the parent's id, or leave \"parent\" out for a root."));
            };
            parents.push((e, p, place));
        }
        if let Some(name) = obj.get("name") {
            let place = at(&format!("{pointer}/name"));
            match name.as_str() {
                Some("") => {
                    return Err(EngineError::new("bad_value", place, "\"name\" is empty.")
                        .fix("Write a name, or leave \"name\" out."));
                }
                Some(n) => {
                    world.insert(e, Name(n.to_string()));
                }
                None => return Err(EngineError::new("bad_value", place, "\"name\" must be text.")),
            }
        }
        // An instance's values are parts of its prefab's, checked together
        // once it is written out (`files::prefab`).
        if let Some(comps) = obj.get("components").filter(|_| !obj.contains_key("prefab")) {
            let Some(comps) = comps.as_object() else {
                return Err(EngineError::new(
                    "bad_value",
                    at(&format!("{pointer}/components")),
                    "\"components\" must be an object of name → value.",
                ));
            };
            for (name, value) in comps {
                let place = at(&format!("{pointer}/components/{name}"));
                let Some(entry) = registry.by_name.get(name.as_str()) else {
                    let close = did_you_mean(name, registry.names());
                    let fix = match close.first() {
                        Some(c) => format!("Rename the key to '{c}'."),
                        None => format!(
                            "Use one of: {}.",
                            registry.names().collect::<Vec<_>>().join(", ")
                        ),
                    };
                    return Err(EngineError::new(
                        "unknown_component",
                        place,
                        format!("No component named '{name}'."),
                    )
                    .suggest(close)
                    .fix(fix));
                };
                (entry.load)(&mut world, e, value).map_err(|msg| {
                    EngineError::new(
                        "bad_value",
                        place.clone(),
                        format!("'{name}' is not valid: {msg}."),
                    )
                    .fix(format!("Check '{name}' against its schema (engine_docs \"{name}\")."))
                })?;
            }
        }
    }
    for (child, parent_id, place) in parents {
        let Some(parent) = world.entity(StableId(parent_id)) else {
            return Err(EngineError::new(
                "no_parent",
                place,
                format!("No entity has the id {parent_id}."),
            )
            .fix("Use the id of an entity in this scene, or leave \"parent\" out for a root."));
        };
        world.set_parent(child, Some(parent), None).map_err(|mut err| {
            err.location = place;
            err
        })?;
    }
    Ok(world)
}
