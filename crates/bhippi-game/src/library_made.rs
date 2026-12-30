//! Things of the library that are made from settings when they are added
//! (engine plan G3.48f; UI fixes U61): the program holds the settings, the
//! project gets the model. Vehicles are the first kind; another one is a
//! variant of [`Maker`] and its arms here, nothing else knows them apart.
//!
//! An agent sees one from all sides before it takes it (`library_look`), and
//! may say what should be different (`changes`): colours, wear, letters,
//! parts away or added.

use std::sync::{Mutex, MutexGuard, PoisonError};

use bhippi_engine::world::EngineError;
use bhippi_vehicle::look::{Studio, Style, View};
use bhippi_vehicle::{Spec, Vehicle};
use image::{RgbaImage, imageops};
use serde_json::{Value, json};

use crate::library_vehicles;

/// Sides of the pictures on a model that is only looked at.
const LOOK_PICTURES: u32 = 1024;
/// One view, and how many stand side by side.
const VIEW: (u32, u32) = (440, 280);
const ACROSS: u32 = 3;
/// Most places inside that are shown.
const INSIDE: usize = 2;
/// Most names of parts in an answer.
const NAMES: usize = 40;
/// Longest `changes`, in bytes: they say what differs, not a whole thing.
const CHANGES: usize = 64 * 1024;

/// Who makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Maker {
    Vehicle,
}

impl Maker {
    /// By the ending of its settings.
    pub(crate) fn of(file: &str) -> Option<Self> {
        file.ends_with(library_vehicles::FILE).then_some(Maker::Vehicle)
    }

    /// The ending of its settings, in a project too.
    pub(crate) fn ending(self) -> &'static str {
        match self {
            Maker::Vehicle => library_vehicles::FILE,
        }
    }

    /// The topic of `engine_docs` about it.
    pub(crate) fn topic(self) -> &'static str {
        match self {
            Maker::Vehicle => "vehicles",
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
    let mut own = own.clone();
    let from = Maker::of(settings).map_or(settings, |m| settings.trim_end_matches(m.ending()));
    own.insert("from".into(), json!(from));
    let text = serde_json::to_string_pretty(&own).map_err(|e| bad(&e.to_string()))?;
    if text.len() > CHANGES {
        return Err(bad("Too long.").fix("Say only what differs."));
    }
    Ok(text)
}

fn spec_of(settings: &str, own: Option<&str>) -> Result<Spec, EngineError> {
    match own {
        None => library_vehicles::read(settings).map_err(|e| failed(settings, e)),
        Some(text) => library_vehicles::read_text(text).map_err(|e| {
            EngineError::new("bad_changes", "changes", e)
                .fix("library_look without changes lists what can be changed and how.")
        }),
    }
}

fn make(settings: &str, spec: &Spec, pictures: u32) -> Result<Vehicle, EngineError> {
    let _one = alone();
    // Numbers nobody tried yet may break a rule deep inside.
    let made = std::panic::catch_unwind(|| bhippi_vehicle::make_at(spec, pictures));
    made.unwrap_or_else(|_| Err("It cannot be made with these settings.".into())).map_err(|e| {
        failed(settings, e).fix("Take back the last change, or use the item as it is.")
    })
}

/// The model as a .glb; `own`: its settings as [`changed`] gave them.
pub(crate) fn glb_of(
    settings: &str,
    own: Option<&str>,
    pictures: u32,
) -> Result<Vec<u8>, EngineError> {
    let spec = spec_of(settings, own)?;
    make(settings, &spec, pictures)?.glb().map_err(|e| failed(settings, e))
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
    let spec = spec_of(settings, own)?;
    let made = make(settings, &spec, LOOK_PICTURES)?;
    let mut nodes = Vec::new();
    for (name, to) in pose {
        let all: Vec<_> = (made.facts.moves.iter())
            .filter(|m| m.name.eq_ignore_ascii_case(name) || m.node == *name)
            .collect();
        if all.is_empty() {
            let known: Vec<&str> = names(made.facts.moves.iter().map(|m| m.name.as_str()));
            return Err(EngineError::new("bad_argument", "pose", format!("No part `{name}`."))
                .fix(format!("What moves on it: {}.", known.join(", "))));
        }
        for m in all {
            let (lo, hi) = (m.range[0].min(m.range[1]), m.range[0].max(m.range[1]));
            nodes.push((m.node.clone(), to.clamp(f64::from(lo), f64::from(hi))));
        }
    }
    let _one = alone();
    let studio = Studio::posed(&made.scene, &nodes);
    let mut views: Vec<(String, View)> = [
        ("front left", 35.0, 9.0),
        ("left side", 90.0, 4.0),
        ("rear right", 215.0, 14.0),
        ("above", 30.0, 62.0),
    ]
    .map(|(name, yaw, pitch)| (name.to_string(), studio.whole(yaw, pitch)))
    .into();
    views.extend(made.facts.views.iter().take(INSIDE).filter_map(|w| {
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
    Ok(Seen { sheet, views: views.into_iter().map(|v| v.0).collect(), facts: facts(&spec, &made) })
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

fn facts(spec: &Spec, made: &Vehicle) -> Value {
    let f = &made.facts;
    let mut moves: Vec<Value> = Vec::new();
    for name in names(f.moves.iter().map(|m| m.name.as_str())) {
        if let Some(m) = f.moves.iter().find(|m| m.name == name) {
            moves.push(json!({ "name": name, "kind": m.kind, "range": m.range }));
        }
    }
    let lamps = names(f.lights.iter().map(|l| l.group));
    json!({
        "name": spec.name, "kind": spec.kind, "about": spec.about,
        "size_m": f.size_m, "triangles": f.triangles, "materials": f.materials,
        "moves": moves, "lamps": lamps, "seats": f.seats.len(),
        "views": f.views.iter().map(|v| v.n.as_str()).collect::<Vec<_>>(),
        "can_change": can_change(spec),
    })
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
