//! `engine_docs` (G2.18): the engine's reference for agents, made from the
//! engine itself (schemas, the script API) so it cannot drift from the code.

use bhippi_engine::files::{FileKind, schema};
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::Value;

const FILES: &str = "\
# Project files

game.json                 name, dimension (2d/3d), start_scene, targets, quality, input actions
plan.json, PLAN.md        the plan ledger (write with game_plan_write; PLAN.md is generated)
scenes/*.scene.json       entities in tree order: { id, name, parent?, components { name: value } }
prefabs/*.prefab.json     reusable entity trees
scripts/*.ts              TypeScript behaviours: export onStart(state) / onUpdate(state, dt)
ui/hud.ui.json            the HUD: anchored panels, text, images, buttons; scripts use engine.ui.setText(id, text),
                          engine.ui.setVisible(id, bool), engine.ui.clicked(id); a button's on_click
                          \"scripts/<file>.ts#<fn>\" calls that export with the script's state
materials/*.material.json surface looks
assets/                   pictures, models, sounds (lowercase-hyphenated names)
tests/*.test.ts           acceptance tests (locked once the user approves them)
docs/                     one page per system you touch

Names: lowercase, hyphenated, no spaces. Every file has a version and validates (game_validate).";

const RECIPES: &str = "\
# Recipes

Player that walks (3D): an entity with transform, mesh (capsule), rigid-body { kind: kinematic },
  collider { shape: { type: capsule, half_height: 0.5, radius: 0.25 } } and character {};
  a script reads engine.input(\"move_x\") / (\"move_z\") and sets the character's intent.
Platformer (2D): sprite + collider-2d + character-2d { mode: platformer }; a tilemap with solid tiles
  gives the level its floors (colliders are built for you).
Coin pickup: a sensor collider (sensor: true); in a script, when the player is near, despawn the coin
  and add to the score; show it with engine.ui.setText(\"score\", `Coins: ${n}`) on a HUD text widget.
Sounds: spawn an entity with audio-source { sound: \"assets/coin.ogg\", despawn_when_done: true }.
Explosion: an entity with emitter (start from the explosion preset values).
Check behaviour: game_run with inputs at frames and watch the entities that should change; the same
  run with no input must not pass (that proves the test checks real behaviour).";

const INDEX: &str = "\
engine_docs topics: components (every component), <component name> (its JSON schema), files,
scripts (the script API as TypeScript), plan (the plan.json schema), scene, ui, game (file schemas),
recipes. Read the schema before writing a component; errors name the field and the fix.";

fn generator() -> SchemaGenerator {
    SchemaGenerator::new(SchemaSettings::draft2020_12())
}

/// The definitions `schema` refers to, and the ones those refer to.
fn referenced(
    schema: &Value,
    defs: &serde_json::Map<String, Value>,
) -> serde_json::Map<String, Value> {
    fn refs(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(o) => {
                if let Some(r) =
                    o.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/$defs/"))
                {
                    out.push(r.to_string());
                }
                o.values().for_each(|x| refs(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| refs(x, out)),
            _ => {}
        }
    }
    let mut todo = Vec::new();
    refs(schema, &mut todo);
    let mut used = serde_json::Map::new();
    while let Some(name) = todo.pop() {
        if used.contains_key(&name) {
            continue;
        }
        if let Some(d) = defs.get(&name) {
            refs(d, &mut todo);
            used.insert(name, d.clone());
        }
    }
    used
}

/// The first line of a schema's description, for the component list.
fn first_line(v: &Value) -> String {
    v.get("description")
        .and_then(Value::as_str)
        .and_then(|d| d.lines().next())
        .unwrap_or("")
        .to_string()
}

/// One topic as text.
pub fn topic(name: &str) -> String {
    let registry = bhippi_engine::registry();
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let name = name.trim().to_ascii_lowercase();
    let mut generator = generator();
    let raw = registry.component_schemas(&mut generator);
    let defs: serde_json::Map<String, Value> =
        generator.definitions().clone().into_iter().collect();
    // Each component as a whole schema: its own definition, with the
    // definitions it refers to alongside.
    let schemas: Vec<(&str, Value)> = raw
        .into_iter()
        .map(|(n, s)| {
            let own = s
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
                .and_then(|k| defs.get(k).cloned())
                .unwrap_or(s);
            let mut whole = own;
            let used = referenced(&whole, &defs);
            if let Some(o) = whole.as_object_mut()
                && !used.is_empty()
            {
                o.insert("$defs".into(), Value::Object(used));
            }
            (n, whole)
        })
        .collect();
    match name.as_str() {
        "" | "index" => INDEX.to_string(),
        "files" => FILES.to_string(),
        "recipes" => RECIPES.to_string(),
        "scripts" => bhippi_engine::script::dts::engine_dts(&registry),
        "components" => {
            let mut out = String::from("# Components\n\n");
            for (n, s) in &schemas {
                out.push_str(&format!("- {n}: {}\n", first_line(s)));
            }
            out.push_str("\nRead one with engine_docs topic <name>.");
            out
        }
        "plan" => pretty(&schema(FileKind::Plan, &registry)),
        "scene" => pretty(&schema(FileKind::Scene, &registry)),
        "ui" => pretty(&schema(FileKind::Ui, &registry)),
        "game" => pretty(&schema(FileKind::Game, &registry)),
        other => {
            if let Some((_, s)) = schemas.iter().find(|(n, _)| *n == other) {
                let about = s.get("description").and_then(Value::as_str).unwrap_or("");
                return format!("# {other}\n\n{about}\n\n```json\n{}\n```", pretty(s));
            }
            let mut known: Vec<&str> = schemas.iter().map(|(n, _)| *n).collect();
            known.extend([
                "components",
                "files",
                "scripts",
                "plan",
                "scene",
                "ui",
                "game",
                "recipes",
            ]);
            let near = bhippi_engine::world::did_you_mean(other, known.iter().copied());
            match near.first() {
                Some(n) => format!("No topic \"{other}\". Did you mean \"{n}\"?\n\n{INDEX}"),
                None => format!("No topic \"{other}\".\n\n{INDEX}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_component_has_a_schema_topic() {
        let list = topic("components");
        for n in ["transform", "mesh", "light", "rigid-body", "sprite", "emitter", "audio-source"] {
            assert!(list.contains(&format!("- {n}:")), "{n} listed");
            assert!(
                topic(n).contains("\"properties\"")
                    || topic(n).contains("\"oneOf\"")
                    || topic(n).contains("\"type\""),
                "{n} has a schema"
            );
        }
        assert!(topic("ligth").contains("Did you mean \"light\""));
        assert!(topic("scripts").contains("engine"));
    }
}
