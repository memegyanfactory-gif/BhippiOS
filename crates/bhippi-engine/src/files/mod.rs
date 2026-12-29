//! Project files (engine plan G2.2, §5.4): which file is which kind, the
//! JSON Schema of each kind (from the Rust types through `schemars`, and
//! for scenes and prefabs from the component registry), and the migrations
//! that bring an older file up to the current version. A file from a newer
//! engine is refused with both versions named.
//!
//! | File | Kind |
//! |---|---|
//! | `game.json` | [`FileKind::Game`] |
//! | `scenes/*.scene.json` | [`FileKind::Scene`] |
//! | `prefabs/*.prefab.json` | [`FileKind::Prefab`] |
//! | `ui/*.ui.json` | [`FileKind::Ui`] |
//! | `materials/*.mat.json` | [`FileKind::Material`] |
//! | `plan.json` | [`FileKind::Plan`] |

pub mod kinds;
pub mod prefab;
pub mod validate;

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, SchemaGenerator};
use serde_json::{Map, Value, json};

use crate::world::scene::SCENE_VERSION;
use crate::world::{EngineError, Registry, StableId, World, load_scene};
pub use kinds::{GameFile, MaterialFile, PlanFile, UiFile};
pub use validate::{
    Report, Stamps, named_elsewhere, stamp, stamps, validate_project, walk as project_files,
};

/// A kind of project file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Game,
    Scene,
    Prefab,
    Ui,
    Material,
    Plan,
}

impl FileKind {
    pub const ALL: [FileKind; 6] = [
        FileKind::Game,
        FileKind::Scene,
        FileKind::Prefab,
        FileKind::Ui,
        FileKind::Material,
        FileKind::Plan,
    ];

    /// Its short name: `game`, `scene`, `prefab`, `ui`, `material`, `plan`.
    pub fn name(self) -> &'static str {
        match self {
            FileKind::Game => "game",
            FileKind::Scene => "scene",
            FileKind::Prefab => "prefab",
            FileKind::Ui => "ui",
            FileKind::Material => "material",
            FileKind::Plan => "plan",
        }
    }

    /// The kind of a file by its name (any folder; `/` or `\` separators).
    pub fn of(path: &str) -> Option<FileKind> {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
        Some(match file.as_str() {
            "game.json" => FileKind::Game,
            "plan.json" => FileKind::Plan,
            f if f.ends_with(".scene.json") => FileKind::Scene,
            f if f.ends_with(".prefab.json") => FileKind::Prefab,
            f if f.ends_with(".ui.json") => FileKind::Ui,
            f if f.ends_with(".mat.json") => FileKind::Material,
            _ => return None,
        })
    }

    /// The version this engine writes.
    pub fn version(self) -> u64 {
        match self {
            FileKind::Scene | FileKind::Prefab => SCENE_VERSION,
            _ => 1,
        }
    }

    pub fn schema_url(self) -> String {
        format!("https://bhippi.dev/schemas/{}.schema.json", self.name())
    }
}

fn generator() -> SchemaGenerator {
    SchemaGenerator::new(SchemaSettings::draft2020_12())
}

fn typed_schema<T: JsonSchema>(kind: FileKind) -> Value {
    let mut v = generator().into_root_schema_for::<T>().to_value();
    if let Some(obj) = v.as_object_mut() {
        obj.insert("$id".into(), Value::from(kind.schema_url()));
        if let Some(props) = obj.get_mut("properties").and_then(Value::as_object_mut) {
            props.insert("version".into(), json!({ "const": kind.version() }));
        }
    }
    v
}

/// The JSON Schema (draft 2020-12) of a file kind. Scenes and prefabs
/// describe every component the registry knows.
pub fn schema(kind: FileKind, registry: &Registry) -> Value {
    match kind {
        FileKind::Game => typed_schema::<GameFile>(kind),
        FileKind::Material => typed_schema::<MaterialFile>(kind),
        FileKind::Ui => typed_schema::<UiFile>(kind),
        FileKind::Plan => typed_schema::<PlanFile>(kind),
        FileKind::Scene | FileKind::Prefab => scene_schema(kind, registry),
    }
}

/// Scenes and prefabs: a flat entity list whose `components` are exactly
/// the registered ones, each with its own schema.
fn scene_schema(kind: FileKind, registry: &Registry) -> Value {
    let mut generator = generator();
    let mut components = Map::new();
    for (name, schema) in registry.component_schemas(&mut generator) {
        components.insert(name.to_string(), schema);
    }
    let mut defs = generator.take_definitions(true);
    let id = json!({ "type": "integer", "minimum": 1, "maximum": StableId::MAX });
    defs.insert(
        "Entity".into(),
        json!({
            "type": "object",
            "properties": {
                "id": id,
                "parent": id,
                "name": { "type": "string", "minLength": 1 },
                "components": { "type": "object", "properties": components, "additionalProperties": false }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
    );
    if kind == FileKind::Scene {
        // What a prefab instance says (see `prefab`).
        let own = &mut defs["Entity"]["properties"];
        own["prefab"] = json!({ "type": "string", "description": "An instance of this prefabs/*.prefab.json; components then hold only what differs on its root." });
        own["overrides"] = json!({ "type": "object", "description": "What differs on the prefab's other entities: their id in the prefab to components." });
    }
    let mut entities = json!({ "type": "array", "items": { "$ref": "#/$defs/Entity" } });
    if kind == FileKind::Prefab {
        entities["minItems"] = json!(1);
    }
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": kind.schema_url(),
        "title": if kind == FileKind::Prefab { "Bhippi prefab" } else { "Bhippi scene" },
        "type": "object",
        "properties": {
            "$schema": { "type": "string" },
            "version": { "const": kind.version() },
            "entities": entities
        },
        "required": ["version", "entities"],
        "additionalProperties": false,
        "$defs": defs
    })
}

/// One step that turns a file of version `from` into version `from + 1`.
pub type MigrateFn = fn(Value) -> Result<Value, String>;

/// The engine's migrations, per file kind and version.
#[derive(Default)]
pub struct Migrations {
    steps: Vec<(FileKind, u64, MigrateFn)>,
}

impl Migrations {
    /// The engine's own migrations (none yet: every kind is at version 1).
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the step from `from` to `from + 1` for `kind`.
    pub fn add(&mut self, kind: FileKind, from: u64, step: MigrateFn) {
        self.steps.push((kind, from, step));
    }

    /// Brings `value` up to version `current`. Returns the migrated value and
    /// the version it started at when it was older.
    pub fn migrate(
        &self,
        kind: FileKind,
        current: u64,
        mut value: Value,
        file: &str,
    ) -> Result<(Value, Option<u64>), EngineError> {
        let at = format!("{file}:/version");
        let Some(start) = value.get("version").and_then(Value::as_u64).filter(|v| *v > 0) else {
            return Err(EngineError::new(
                "no_version",
                at,
                format!("This {} file has no \"version\".", kind.name()),
            )
            .fix(format!("Add \"version\": {current} at the top level.")));
        };
        if start > current {
            return Err(EngineError::new(
                "newer_version",
                at,
                format!(
                    "This {} file is version {start}; this engine reads up to version {current}.",
                    kind.name()
                ),
            )
            .fix("Update Bhippi to open it, or save it again with this version."));
        }
        let mut v = start;
        while v < current {
            let Some((_, _, step)) =
                self.steps.iter().find(|(k, from, _)| *k == kind && *from == v)
            else {
                return Err(EngineError::new(
                    "no_migration",
                    at,
                    format!(
                        "No way to bring a {} file from version {v} to {}.",
                        kind.name(),
                        v + 1
                    ),
                )
                .fix("Open it with the Bhippi version that wrote it and save it again."));
            };
            value = step(value).map_err(|why| {
                EngineError::new(
                    "migration_failed",
                    format!("{file}:/"),
                    format!(
                        "Bringing this {} file from version {v} to {} failed: {why}.",
                        kind.name(),
                        v + 1
                    ),
                )
                .fix("Fix the file by hand at the place named, then open it again.")
            })?;
            v += 1;
            value["version"] = Value::from(v);
        }
        Ok((value, (start < current).then_some(start)))
    }
}

/// A file read, migrated and checked.
#[derive(Debug)]
pub struct Checked {
    pub kind: FileKind,
    /// The file at the current version.
    pub value: Value,
    /// The version it was before migration, when it was older.
    pub migrated_from: Option<u64>,
}

/// Reads one project file: its kind from its name, migration to the current
/// version, then a full check against its type (scenes and prefabs through
/// the scene loader, so their entities, ids and tree are checked too).
pub fn check_file(
    path: &str,
    text: &str,
    registry: &Registry,
    migrations: &Migrations,
) -> Result<Checked, EngineError> {
    let Some(kind) = FileKind::of(path) else {
        return Err(EngineError::new(
            "unknown_file_kind",
            path,
            "This is not a Bhippi project file.",
        )
        .fix(
            "Name it game.json, plan.json, or *.scene.json, *.prefab.json, *.ui.json, *.mat.json.",
        ));
    };
    let parsed: Value = serde_json::from_str(text).map_err(|e| {
        EngineError::new(
            "bad_json",
            format!("{path}:{}:{}", e.line(), e.column()),
            format!("Not valid JSON: {e}."),
        )
        .fix("Fix the JSON syntax at that line and column.")
    })?;
    let (value, migrated_from) = migrations.migrate(kind, kind.version(), parsed, path)?;
    // Unchanged files are checked from their text, so errors carry lines.
    let current_text = match migrated_from {
        None => text.to_string(),
        Some(_) => value.to_string(),
    };
    let typed = |result: Result<(), serde_json::Error>| {
        result.map_err(|e| {
            let place = if migrated_from.is_none() {
                format!("{path}:{}:{}", e.line(), e.column())
            } else {
                path.to_string()
            };
            EngineError::new(
                "bad_value",
                place,
                format!("This {} file does not fit its schema: {}.", kind.name(), plain(&e)),
            )
            .fix(format!(
                "Check it against {} (engine_docs \"{}\").",
                kind.schema_url(),
                kind.name()
            ))
        })
    };
    match kind {
        FileKind::Game => typed(serde_json::from_str::<GameFile>(&current_text).map(drop))?,
        FileKind::Material => typed(serde_json::from_str::<MaterialFile>(&current_text).map(drop))?,
        FileKind::Ui => typed(serde_json::from_str::<UiFile>(&current_text).map(drop))?,
        FileKind::Plan => typed(serde_json::from_str::<PlanFile>(&current_text).map(drop))?,
        FileKind::Scene => drop(load_scene(&current_text, registry, path)?),
        FileKind::Prefab => {
            let world: World = load_scene(&current_text, registry, path)?;
            if world.roots().len() != 1 {
                return Err(EngineError::new(
                    "prefab_roots",
                    format!("{path}:/entities"),
                    format!(
                        "A prefab has exactly one root entity; this one has {}.",
                        world.roots().len()
                    ),
                )
                .fix("Put the other entities under one root (give them a \"parent\")."));
            }
        }
    }
    Ok(Checked { kind, value, migrated_from })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod validate_tests;

/// serde calls a list with too many values "trailing characters", which sends
/// the reader looking for broken JSON.
fn plain(e: &serde_json::Error) -> String {
    let text = e.to_string();
    match text.strip_prefix("trailing characters") {
        Some(place) => format!("a list has more values than fit{place}"),
        None => text,
    }
}
