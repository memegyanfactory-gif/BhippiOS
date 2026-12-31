//! Things of the library that are made from settings when they are added
//! (engine plan G3.48f; UI fixes U61): the program holds the settings, the
//! project gets the model. Vehicles, buildings (with them roads, street
//! things, stones and furniture) and plants; another kind is a variant of
//! [`Maker`] and its arms here, nothing else knows them apart.
//!
//! An agent sees one from all sides before it takes it (`library_look`), and
//! may say what should be different (`changes`): colours, wear, floors, age,
//! parts away or added. The library's own stays as it is.

use std::sync::{Mutex, MutexGuard, PoisonError};

use bhippi_engine::world::{EngineError, did_you_mean};
use bhippi_formats::glb_scene::Scene;
use bhippi_plant::Plant;
use bhippi_vehicle::look::{Studio, Style, View};
use bhippi_vehicle::{Spec, Vehicle};
use image::{RgbaImage, imageops};
use serde_json::{Map, Value, json};

use crate::library_vehicles;
use crate::packed::{BUILDINGS, PLANTS, VEHICLES};

/// Sides of the pictures on a model that is only looked at.
const LOOK_PICTURES: u32 = 1024;
/// One view, and how many stand side by side.
const VIEW: (u32, u32) = (440, 280);
const ACROSS: u32 = 3;
/// Most names of parts in an answer.
const NAMES: usize = 40;
/// Longest `changes`, in bytes: they say what differs, not a whole thing.
const CHANGES: usize = 64 * 1024;

/// Most leaves on a changed plant, and floors on a changed block: more would
/// fill the memory.
const LEAVES: usize = 1_500_000;
const FLOORS: usize = 80;
/// Longest side of a changed block, in metres.
const BLOCK: f64 = 200.0;

/// Who makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Maker {
    Vehicle,
    Building,
    Plant,
}

impl Maker {
    const ALL: [Maker; 3] = [Maker::Vehicle, Maker::Building, Maker::Plant];

    /// By the ending of its settings.
    pub(crate) fn of(file: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| file.ends_with(m.ending()))
    }

    /// The ending of its settings, in a project too.
    pub(crate) fn ending(self) -> &'static str {
        match self {
            Maker::Vehicle => library_vehicles::FILE,
            Maker::Building => bhippi_building::FILE,
            Maker::Plant => bhippi_plant::FILE,
        }
    }

    /// The topic of `engine_docs` about it.
    pub(crate) fn topic(self) -> &'static str {
        match self {
            Maker::Vehicle => "vehicles",
            Maker::Building => "buildings",
            Maker::Plant => "plants",
        }
    }

    /// How one is used that is in the project now.
    pub(crate) fn use_it(self) -> &'static str {
        match self {
            Maker::Vehicle => {
                "Use it in a scene: mesh { model: file }, and beside it wear, lamps and moves, {} \
                 is enough. engine_docs `vehicles` has the rest."
            }
            Maker::Building => {
                "Use it in a scene: mesh { model: file }, with collider { shape: { type: mesh } } \
                 to walk on and in it, and moves {} when parts of it move. engine_docs `buildings`."
            }
            Maker::Plant => {
                "Use it in a scene: mesh { model: file }; the wind moves it by itself. \
                 engine_docs `plants` has seasons, forests and what is light enough for many."
            }
        }
    }

    /// Whether the program has these settings.
    #[cfg(test)]
    pub(crate) fn has(self, name: &str) -> bool {
        self.text(name).is_ok()
    }

    /// The text of a file of the program that its settings name.
    fn text(self, name: &str) -> Result<String, String> {
        match self {
            Maker::Vehicle => VEHICLES.text(name),
            // Buildings use some kits of the vehicles.
            Maker::Building => BUILDINGS.text(name).or_else(|e| VEHICLES.text(name).or(Err(e))),
            // The lists name a plant without its folder.
            Maker::Plant if !name.contains('/') => PLANTS.text(&format!("plants/{name}")),
            Maker::Plant => PLANTS.text(name),
        }
    }

    /// Its settings with all they build on, before anything is worked out.
    fn whole(self, text: &str) -> Result<Value, String> {
        let fetch = |name: &str| self.text(name);
        match self {
            Maker::Vehicle => {
                let spec = bhippi_vehicle::read_with(text, &fetch)?;
                serde_json::to_value(spec).map_err(|e| e.to_string())
            }
            Maker::Building => bhippi_building::whole(text, &fetch),
            Maker::Plant => {
                let spec = bhippi_plant::read_with(text, &fetch)?;
                serde_json::to_value(spec).map_err(|e| e.to_string())
            }
        }
    }
}

/// What is made from settings, ready to be made.
enum Recipe {
    Vehicle(Box<Spec>),
    /// With its settings as [`bhippi_building::whole`] gives them.
    Building(Box<Spec>, Value),
    Plant(Box<bhippi_plant::spec::Spec>),
}

enum Made {
    Model(Vehicle),
    Plant(Plant),
}

impl Made {
    fn scene(&self) -> &Scene {
        match self {
            Made::Model(v) => &v.scene,
            Made::Plant(p) => &p.scene,
        }
    }
}

/// One at a time: making takes all cores for some seconds and much memory.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(settings: &str, e: impl Into<String>) -> EngineError {
    EngineError::new("making_failed", settings, e.into())
}

/// The settings of a thing that differs from a ready one: what an agent
/// gave, on top of `settings`.
pub(crate) fn changed(settings: &str, changes: &Value) -> Result<String, EngineError> {
    let bad = |m: &str| EngineError::new("bad_argument", "changes", m);
    let Value::Object(own) = changes else {
        return Err(bad("Expected an object with only what differs.")
            .fix("Such as { \"paint\": { \"color\": \"#b01818\" } }."));
    };
    if own.contains_key("from") {
        return Err(bad("`from` is the item itself.").fix("Leave it out."));
    }
    // Finer quads than it was drawn for would fill the memory.
    if own.contains_key("quad") {
        return Err(bad("The size of its quads cannot be changed.").fix("Leave out `quad`."));
    }
    let maker = Maker::of(settings).ok_or_else(|| bad("It is not made from settings."))?;
    let from = settings.rsplit('/').next().unwrap_or(settings).trim_end_matches(maker.ending());
    let (deep, mut own): (Map<_, _>, Map<_, _>) =
        own.clone().into_iter().partition(|(k, _)| k.contains('.'));
    if !deep.is_empty() || own.contains_key("vars") {
        let text = maker.text(settings).map_err(|e| failed(settings, e))?;
        let whole = maker.whole(&text).map_err(|e| failed(settings, e))?;
        for (path, v) in deep {
            put(&mut own, &whole, &path, v)?;
        }
        // A name nobody reads would change nothing and say nothing.
        if let (Some(mine), Some(known)) = (own.get("vars"), whole["vars"].as_object())
            && let Some(name) =
                mine.as_object().and_then(|m| m.keys().find(|k| !known.contains_key(*k)))
        {
            return Err(no_value(&format!("vars.{name}"), name, known));
        }
    }
    own.insert("from".into(), json!(from));
    let text = serde_json::to_string_pretty(&own).map_err(|e| bad(&e.to_string()))?;
    if text.len() > CHANGES {
        return Err(bad("Too long.").fix("Say only what differs."));
    }
    Ok(text)
}

/// Whether changes can be made to a piece, without making it.
#[cfg(test)]
pub(crate) fn can_be(settings: &str, changes: &Value) -> Result<(), EngineError> {
    let own = changed(settings, changes)?;
    recipe(settings, Some(&own)).map(drop)
}

fn no_value(path: &str, name: &str, known: &Map<String, Value>) -> EngineError {
    let all: Vec<&str> = known.keys().map(String::as_str).take(NAMES).collect();
    EngineError::new("bad_changes", format!("changes.{path}"), format!("There is no `{name}`."))
        .suggest(did_you_mean(name, all.iter().copied()))
        .fix(format!("There is: {}.", all.join(", ")))
}

/// Sets one value by its path in the whole settings, such as
/// `blocks.0.floors`: what lies in a list needs the whole list said.
fn put(
    own: &mut Map<String, Value>,
    whole: &Value,
    path: &str,
    v: Value,
) -> Result<(), EngineError> {
    let wrong = |m: String| {
        EngineError::new("bad_changes", format!("changes.{path}"), m)
            .fix("library_look without changes lists what can be changed and how.")
    };
    let steps: Vec<&str> = path.split('.').collect();
    let mut was = whole;
    let mut now: Option<&mut Value> = None;
    for (n, step) in steps.iter().enumerate() {
        let last = n + 1 == steps.len();
        let next = match was {
            Value::Object(o) => o.get(*step),
            Value::Array(a) => {
                let at = step.parse::<usize>().ok().and_then(|i| a.get(i));
                Some(at.ok_or_else(|| {
                    wrong(format!(
                        "`{step}` is no place in this list of {}, counted from 0.",
                        a.len()
                    ))
                })?)
            }
            _ => return Err(wrong(format!("There is nothing below `{}`.", steps[..n].join(".")))),
        };
        // The last one may be new, such as one more colour.
        if next.is_none() && !last {
            let empty = Map::new();
            return Err(no_value(path, step, was.as_object().unwrap_or(&empty)));
        }
        let said = next.unwrap_or(&Value::Null);
        // A list is taken as it is, to change one thing in it.
        let start = || if said.is_array() { said.clone() } else { json!({}) };
        let slot: &mut Value = match now {
            None => own.entry(step.to_string()).or_insert_with(start),
            Some(Value::Array(a)) => {
                let i: usize = step.parse().unwrap_or(usize::MAX);
                a.get_mut(i).ok_or_else(|| wrong(format!("`{step}` is not in the list given.")))?
            }
            Some(Value::Object(o)) => o.entry(step.to_string()).or_insert_with(start),
            Some(_) => return Err(wrong("It is said twice, in two ways.".into())),
        };
        if last {
            *slot = v;
            return Ok(());
        }
        (was, now) = (said, Some(slot));
    }
    Ok(())
}

fn recipe(settings: &str, own: Option<&str>) -> Result<Recipe, EngineError> {
    let maker = Maker::of(settings).ok_or_else(|| failed(settings, "Nobody makes this."))?;
    let bad = |e: String| match own {
        None => failed(settings, e),
        Some(_) => EngineError::new("bad_changes", "changes", e)
            .fix("library_look without changes lists what can be changed and how."),
    };
    let ready;
    let text = match own {
        Some(text) => text,
        None => {
            ready = maker.text(settings).map_err(bad)?;
            &ready
        }
    };
    let fetch = |name: &str| maker.text(name);
    match maker {
        Maker::Vehicle => {
            bhippi_vehicle::read_with(text, &fetch).map(|s| Recipe::Vehicle(Box::new(s)))
        }
        Maker::Building => (|| {
            let (b, spec) = bhippi_building::spec(text, &fetch)?;
            for block in &b.blocks {
                let floors = match &block.floors {
                    bhippi_building::spec::Floors::Many(n) => *n,
                    bhippi_building::spec::Floors::Each(all) => all.len() as f64,
                };
                if floors > FLOORS as f64 {
                    return Err(format!("a block has {FLOORS} floors at most"));
                }
                if block.size.iter().any(|m| *m > BLOCK) {
                    return Err(format!("a block is {BLOCK} metres long at most"));
                }
            }
            Ok(Recipe::Building(Box::new(spec), bhippi_building::whole(text, &fetch)?))
        })(),
        Maker::Plant => bhippi_plant::read_with(text, &fetch).and_then(|s| {
            if s.leaf.n.max(s.flower.as_ref().map_or(0, |f| f.n)) > LEAVES {
                return Err(format!("a plant has {LEAVES} leaves at most"));
            }
            Ok(Recipe::Plant(Box::new(s)))
        }),
    }
    .map_err(bad)
}

fn make(settings: &str, of: &Recipe, pictures: u32, light: bool) -> Result<Made, EngineError> {
    let _one = alone();
    // Numbers nobody tried yet may break a rule deep inside.
    let made = std::panic::catch_unwind(|| match of {
        Recipe::Vehicle(spec) | Recipe::Building(spec, _) => {
            bhippi_vehicle::make_at(spec, pictures).map(Made::Model)
        }
        Recipe::Plant(spec) => {
            bhippi_plant::make(spec, light, &|name: &str| Maker::Plant.text(name)).map(Made::Plant)
        }
    });
    made.unwrap_or_else(|_| Err("It cannot be made with these settings.".into())).map_err(|e| {
        failed(settings, e).fix("Take back the last change, or use the item as it is.")
    })
}

/// The model as a .glb; `own`: its settings as [`changed`] gave them.
pub(crate) fn glb_of(
    settings: &str,
    own: Option<&str>,
    pictures: u32,
    light: bool,
) -> Result<Vec<u8>, EngineError> {
    let glb = match make(settings, &recipe(settings, own)?, pictures, light)? {
        Made::Model(v) => v.glb(),
        Made::Plant(p) => p.glb(),
    };
    glb.map_err(|e| failed(settings, e))
}

/// Pictures of it, and what an agent has to know to choose or change it.
pub(crate) struct Seen {
    pub sheet: RgbaImage,
    /// What the pictures show, from left to right, row by row.
    pub views: Vec<String>,
    pub facts: Value,
}

/// Makes it with small pictures and looks at it from outside and inside, its
/// moving parts where `pose` says (by the names in its facts).
pub(crate) fn look(
    settings: &str,
    own: Option<&str>,
    pose: &[(String, f64)],
) -> Result<Seen, EngineError> {
    let of = recipe(settings, own)?;
    let made = make(settings, &of, LOOK_PICTURES, false)?;
    let none = Vec::new();
    let (moves, places) = match &made {
        Made::Model(v) => (&v.facts.moves, v.facts.views.as_slice()),
        Made::Plant(_) => (&none, [].as_slice()),
    };
    let mut nodes = Vec::new();
    for (name, to) in pose {
        let all: Vec<_> = (moves.iter())
            .filter(|m| m.name.eq_ignore_ascii_case(name) || m.node == *name)
            .collect();
        if all.is_empty() {
            let known = names(moves.iter().map(|m| m.name.as_str())).join(", ");
            let fix = if known.is_empty() { "Nothing moves on it".into() } else { known };
            return Err(EngineError::new("bad_argument", "pose", format!("No part `{name}`."))
                .fix(format!("What moves on it: {fix}.")));
        }
        for m in all {
            let (lo, hi) = (m.range[0].min(m.range[1]), m.range[0].max(m.range[1]));
            nodes.push((m.node.clone(), to.clamp(f64::from(lo), f64::from(hi))));
        }
    }
    let _one = alone();
    let studio = Studio::posed(made.scene(), &nodes);
    // From outside, and how many places inside.
    let (round, inside): (&[(&str, f64, f64)], usize) = match of {
        Recipe::Vehicle(_) => (
            &[
                ("front left", 35.0, 9.0),
                ("left side", 90.0, 4.0),
                ("rear right", 215.0, 14.0),
                ("above", 30.0, 62.0),
            ],
            2,
        ),
        Recipe::Building(..) => (
            &[
                ("front left", 32.0, 12.0),
                ("front", 0.0, 5.0),
                ("rear right", 215.0, 16.0),
                ("above", 30.0, 58.0),
            ],
            5,
        ),
        Recipe::Plant(_) => {
            (&[("front", 20.0, 5.0), ("side", 110.0, 5.0), ("above", 30.0, 50.0)], 0)
        }
    };
    let mut views: Vec<(String, View)> = (round.iter())
        .map(|(name, yaw, pitch)| (name.to_string(), studio.whole(*yaw, *pitch)))
        .collect();
    if let Made::Plant(p) = &made {
        // Near enough to see leaves, or into the crown from below.
        let [wide, high, _] = p.size.map(f64::from);
        let tall = high > 3.0;
        views.push((
            if tall { "from below" } else { "near" }.into(),
            View {
                yaw: 20.0,
                pitch: if tall { -24.0 } else { 14.0 },
                dist: if tall {
                    (high * 0.5 - 1.6).max(1.0) / 0.4067
                } else {
                    high.max(wide) * 0.8
                },
                aim: [0.0, high * if tall { 0.5 } else { 0.6 }, 0.0],
                fov: if tall { 52.0 } else { 30.0 },
            },
        ));
    }
    views.extend(places.iter().take(inside).filter_map(|w| {
        let d: [f64; 3] = std::array::from_fn(|k| w.at[k] - w.to[k]);
        let dist = d.iter().map(|x| x * x).sum::<f64>().sqrt();
        (dist > 1e-6).then(|| {
            let view = View {
                yaw: d[0].atan2(d[2]).to_degrees(),
                pitch: (d[1] / dist).asin().to_degrees(),
                dist,
                aim: w.to,
                fov: 68.0,
            };
            (format!("from \"{}\"", w.n), view)
        })
    }));
    let rows = (views.len() as u32).div_ceil(ACROSS);
    let mut sheet = RgbaImage::new(VIEW.0 * ACROSS, VIEW.1 * rows);
    for (i, (_, view)) in views.iter().enumerate() {
        let px = studio.picture(view, VIEW.0 as usize, VIEW.1 as usize, Style::Full);
        let Some(one) = image::RgbImage::from_raw(VIEW.0, VIEW.1, px) else { continue };
        let one = image::DynamicImage::ImageRgb8(one).to_rgba8();
        let (x, y) = (i as u32 % ACROSS * VIEW.0, i as u32 / ACROSS * VIEW.1);
        imageops::overlay(&mut sheet, &one, i64::from(x), i64::from(y));
    }
    Ok(Seen { sheet, views: views.into_iter().map(|v| v.0).collect(), facts: facts(&of, &made) })
}

/// Each once, in their order.
fn names<'a>(all: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for n in all.filter(|n| !n.is_empty()) {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

fn facts(of: &Recipe, made: &Made) -> Value {
    let (v, spec, can_change) = match (of, made) {
        (Recipe::Vehicle(spec), Made::Model(v)) => (v, spec, can_change(spec)),
        (Recipe::Building(spec, whole), Made::Model(v)) => (v, spec, building_can(whole)),
        (Recipe::Plant(spec), Made::Plant(p)) => {
            return json!({
                "name": spec.name, "kind": spec.kind, "about": spec.about,
                "size_m": p.size, "triangles": triangles(&p.scene),
                "materials": p.scene.materials.len(), "leaves": p.leaves,
                "can_change": plant_can(spec),
            });
        }
        _ => return Value::Null,
    };
    let f = &v.facts;
    let mut moves: Vec<Value> = Vec::new();
    for name in names(f.moves.iter().map(|m| m.name.as_str())) {
        if let Some(m) = f.moves.iter().find(|m| m.name == name) {
            moves.push(json!({ "name": name, "kind": m.kind, "range": m.range }));
        }
    }
    let lamps = names(f.lights.iter().map(|l| l.group));
    let places = names(f.places.iter().map(|p| p.n.as_str()));
    let mut out = json!({
        "name": spec.name, "kind": spec.kind, "about": spec.about,
        "size_m": f.size_m, "triangles": f.triangles, "materials": f.materials,
        "moves": moves, "lamps": lamps, "seats": f.seats.len(),
        "views": f.views.iter().map(|v| v.n.as_str()).collect::<Vec<_>>(),
        "places": places, "can_change": can_change,
    });
    // Only what it has.
    if let Some(o) = out.as_object_mut() {
        o.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()) && *v != json!(0));
    }
    out
}

fn triangles(scene: &Scene) -> usize {
    scene.nodes.iter().flat_map(|n| &n.meshes).map(|m| m.indices.len() / 3).sum()
}

/// A value by its path in settings.
fn at<'a>(whole: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(whole, |v, step| match step.parse::<usize>() {
        Ok(i) if v.is_array() => &v[i],
        _ => &v[step],
    })
}

/// Of a building, a road, a street thing, a stone or a piece of furniture.
fn building_can(whole: &Value) -> Value {
    let list = |key: &str| whole[key].as_array().into_iter().flatten();
    let knobs: Vec<Value> = list("knobs")
        .map(|k| {
            let mut k = k.clone();
            k["now"] = at(whole, k["key"].as_str().unwrap_or_default()).clone();
            k
        })
        .collect();
    let blocks: Vec<Value> = list("blocks")
        .map(|b| json!({ "n": b["n"], "size": b["size"], "floors": b["floors"] }))
        .collect();
    // Which kits it is put together from, with their values.
    let parts: Vec<Value> = list("parts")
        .enumerate()
        .filter(|(_, p)| p["kit"].is_string() && p["with"].is_object())
        .map(|(i, p)| json!({ "key": format!("parts.{i}.with"), "kit": p["kit"], "with": p["with"] }))
        .take(12)
        .collect();
    let rooms: Vec<&str> = names(
        whole["rooms"]["plan"].as_array().into_iter().flatten().filter_map(|r| r["n"].as_str()),
    );
    let mut out = json!({
        "knobs": knobs, "style": whole["style"], "seed": whole["seed"], "blocks": blocks,
        "vars": whole["vars"], "roof": { "kind": whole["roof"]["kind"], "pitch": whole["roof"]["pitch"] },
        "mats": whole["mats"], "colors": whole["colors"], "wear": whole["wear"],
        "parts": parts, "rooms": rooms,
    });
    if let Some(o) = out.as_object_mut() {
        if o["blocks"].as_array().is_some_and(|b| b.is_empty()) {
            // Not a house.
            ["style", "roof", "rooms", "blocks"].iter().for_each(|k| drop(o.remove(*k)));
        } else {
            o.insert("styles".into(), json!(BUILDINGS.names_in("styles/", ".style.json")));
        }
        o.retain(|_, v| match v {
            Value::Null => false,
            Value::Array(a) => !a.is_empty(),
            Value::Object(o) => !o.is_empty() && o.values().any(|v| !v.is_null()),
            _ => true,
        });
    }
    out["how"] = json!(
        "changes holds only what differs, by its path or as an object: { \"blocks.0.floors\": 4, \
         \"blocks.0.size\": [12, 9] }, { \"parts.0.with.w\": 1.4 }, { \"mats\": { \"wall\": \
         \"brick #8a4632/0.85\" } } (surface, colour, roughness), { \"wear\": { \"level\": 0.3 } }, \
         { \"style\": \"victorian\" }, { \"seed\": 5 }. engine_docs `buildings` has rows, cells, \
         rooms and roofs."
    );
    out
}

fn plant_can(spec: &bhippi_plant::spec::Spec) -> Value {
    let v = serde_json::to_value(spec).unwrap_or_default();
    let mut out = json!({
        "season": v["season"], "seasons": ["spring", "summer", "autumn", "winter"],
        "age": v["age"], "height": v["height"], "seed": v["seed"], "full": v["full"],
        "crown": v["crown"], "trunk": v["trunk"], "broken": v["broken"], "wind": v["wind"],
        "bark": v["bark"], "barks": PLANTS.names_in("barks/", ".bark.json"),
        "leaf": v["leaf"], "leaves": PLANTS.names_in("leaves/", ".leaf.json"),
    });
    for key in ["flower", "fruit", "head", "tuft", "log", "cactus", "frond", "fill"] {
        if !v[key].is_null() {
            out[key] = v[key].clone();
        }
    }
    out["how"] = json!(
        "changes holds only what differs, by its path or as an object: { \"season\": \"autumn\" }, \
         { \"age\": 0.3 } (0 a sapling, 1 as old as it gets), { \"seed\": 4 } (another one of its \
         kind), { \"height\": 9, \"crown.width\": 7 }, { \"bark\": \"birch\" }."
    );
    out
}

/// What `changes` may name, with how it is now.
fn can_change(spec: &Spec) -> Value {
    let whole = serde_json::to_value(spec).unwrap_or_default();
    let list = |key: &str| whole[key].as_array().cloned().unwrap_or_default();
    // Only what is said: no empty words, nulls or lists.
    let said = |v: &Value| -> Value {
        let full = |v: &Value| match v {
            Value::Null => false,
            Value::String(s) => !s.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Number(n) => n.as_f64() != Some(0.0),
            _ => true,
        };
        let all = v.as_object().into_iter().flatten().filter(|(_, v)| full(v));
        Value::Object(all.map(|(k, v)| (k.clone(), v.clone())).collect())
    };
    let word = |v: &Value| {
        let named = ["n", "t"].iter().filter_map(|k| v[*k].as_str()).find(|s| !s.is_empty());
        named.map(str::to_string)
    };
    let mut letters = Vec::new();
    for key in ["livery", "parts"] {
        for one in list(key) {
            let text = one["text"].as_str().unwrap_or_default();
            let entry = json!({ "in": key, "text": text });
            if !text.is_empty() && !letters.contains(&entry) {
                letters.push(entry);
            }
        }
    }
    let of = |key: &str| {
        let all: Vec<String> = list(key).iter().filter_map(word).collect();
        let all = names(all.iter().map(String::as_str));
        all.into_iter().take(NAMES).map(str::to_string).collect::<Vec<_>>()
    };
    let mut wear = said(&whole["wear"]);
    if let Some(w) = wear.as_object_mut() {
        w.retain(|_, v| !v.is_array());
    }
    json!({
        "paint": said(&whole["paint"]), "paint2": said(&whole["paint2"]), "colors": spec.colors,
        "wear": wear, "letters": letters, "parts": of("parts"), "nodes": of("nodes"),
        "how": "changes holds only what differs: { \"paint\": { \"color\": \"#b01818\" }, \
                \"wear\": { \"level\": 0 } }. Letters: { \"livery~\": [[{ \"text\": \"OLD\" }, \
                { \"text\": \"NEW\" }]] }, or \"parts~\". Parts away: { \"parts-\": [\"name\"] }, \
                \"nodes-\" the same.",
    })
}
