//! The building maker (engine plan G3.50). A settings file says what a
//! building is: a style, blocks, which module stands in which cell. This crate
//! works out its walls and their openings, its bands, corners and roofs, its
//! rooms and stairs, and writes them down as settings for the maker of the
//! vehicles (`bhippi-vehicle`), which models, shades and packs them.
//!
//! `docs/buildings/GUIDE.md` tells how a building, a style and a module are
//! written.

mod front;
mod module;
pub mod palette;
mod plan;
mod roof;
mod rooms;
pub mod spec;
pub mod weather;
mod work;

use std::collections::BTreeMap;
use std::path::Path;

use bhippi_vehicle::family::{self, Fetch};
use bhippi_vehicle::{Spec, Vehicle};
use serde_json::{Map, Value, json};

pub use spec::Building;
use work::{Out, Work};

/// How the files of buildings end.
pub const FILE: &str = ".building.json";

fn parse(what: &str, text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("{what}: {e}"))
}

/// A building that is another one with changes, put together.
fn related(own: Value, fetch: Fetch<'_>, deep: usize) -> Result<Value, String> {
    let Some(from) = own.get("from").and_then(Value::as_str).map(str::to_string) else {
        return Ok(own);
    };
    if deep > 6 {
        return Err(format!("{from}: relatives of relatives without end"));
    }
    let text = fetch(&format!("{from}{FILE}")).map_err(|e| format!("from {from}: {e}"))?;
    let mut base = related(parse(&from, &text)?, fetch, deep + 1)?;
    if let Some(o) = base.as_object_mut() {
        o.remove("order");
    }
    family::merge(&mut base, own)?;
    if let Some(o) = base.as_object_mut() {
        o.remove("from");
    }
    Ok(base)
}

/// A style, and what that one is made from.
fn style(name: &str, fetch: Fetch<'_>, deep: usize) -> Result<Value, String> {
    if deep > 6 {
        return Err(format!("style {name}: styles of styles without end"));
    }
    let text =
        fetch(&format!("styles/{name}.style.json")).map_err(|e| format!("style {name}: {e}"))?;
    let mut own = parse(&format!("style {name}"), &text)?;
    let from = own.as_object_mut().and_then(|o| o.remove("from"));
    let Some(from) = from.as_ref().and_then(Value::as_str) else { return Ok(own) };
    let mut base = style(from, fetch, deep + 1)?;
    family::merge(&mut base, own)?;
    Ok(base)
}

/// Works out the numbers of what is not a module's own: whatever does not lie
/// under a `with`.
fn plain(v: &mut Value, with: &Map<String, Value>) -> Result<(), String> {
    match v {
        Value::String(s) if s.starts_with(['=', '$']) => family::fill(v, with),
        Value::Array(a) => a.iter_mut().try_for_each(|v| plain(v, with)),
        Value::Object(o) => {
            o.iter_mut().filter(|(k, _)| *k != "with").try_for_each(|(_, v)| plain(v, with))
        }
        _ => Ok(()),
    }
}

/// The settings of a building with its style put in, before anything is
/// worked out: what the knobs turn.
pub fn whole(text: &str, fetch: Fetch<'_>) -> Result<Value, String> {
    let own = related(parse("settings", text)?, fetch, 0)?;
    let Some(name) = own.get("style").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
        return Ok(own);
    };
    let mut all = style(name, fetch, 0)?;
    if let Some(o) = all.as_object_mut() {
        // What a style says of itself is not said of the building.
        for k in ["about", "name", "kind", "category", "order"] {
            o.remove(k);
        }
    }
    family::merge(&mut all, own)?;
    Ok(all)
}

/// Reads a building. `fetch` finds a file by its name: `x.building.json`,
/// `styles/x.style.json`, `kits/x.kit.json`.
pub fn read_with(text: &str, fetch: Fetch<'_>) -> Result<Building, String> {
    let mut v = whole(text, fetch)?;
    if let Some(vars) = v.get_mut("vars").and_then(Value::as_object_mut) {
        family::settle(vars)?;
    }
    let vars = v.get("vars").and_then(Value::as_object).cloned().unwrap_or_default();
    let keys = [
        "storey", "ground", "base", "bay", "thick", "blocks", "walls", "bays", "bands", "corners",
        "roof", "parts", "inside", "nodes", "views",
    ];
    for k in keys {
        if let Some(v) = v.get_mut(k) {
            plain(v, &vars).map_err(|e| format!("{k}: {e}"))?;
        }
    }
    let b: Building = serde_json::from_value(v).map_err(|e| e.to_string())?;
    if b.format != "bhippi-building" {
        return Err("a building's settings start with \"format\": \"bhippi-building\"".into());
    }
    Ok(b)
}

/// The files beside a building's own: buildings, styles and kits here, and the
/// kits of the vehicles.
pub fn beside(file: &Path) -> impl Fn(&str) -> Result<String, String> + use<> {
    let here = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let root = here.parent().map(Path::to_path_buf).unwrap_or_default();
    move |name: &str| {
        let own =
            [root.join(name), here.join(name), root.join("../bhippi-vehicle/vehicles").join(name)];
        for p in &own {
            if p.is_file() {
                return std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
            }
        }
        Err(format!("{name} is not there"))
    }
}

/// The building as settings for the maker of the vehicles.
pub fn settings(b: &Building, fetch: Fetch<'_>) -> Result<Value, String> {
    if b.blocks.is_empty() && b.parts.is_empty() && b.nodes.is_empty() {
        return Err("a building has `blocks`, or parts of its own".into());
    }
    let usual = plan::Usual {
        storey: b.storey.unwrap_or(3.0),
        ground: b.ground.or(b.storey).unwrap_or(3.0),
        base: b.base.unwrap_or(0.0),
        bay: b.bay.unwrap_or(2.4),
        thick: b.thick.unwrap_or(0.3),
    };
    let mut bodies = Vec::with_capacity(b.blocks.len());
    let mut crowns = Vec::with_capacity(b.blocks.len());
    let mut bay = Vec::with_capacity(b.blocks.len());
    for (i, block) in b.blocks.iter().enumerate() {
        let body = plan::body(block, &usual, i)?;
        if bodies.iter().any(|o: &plan::Body| o.n == body.n) {
            return Err(format!("two blocks are called {}", body.n));
        }
        let roof = match &block.roof {
            None => b.roof.clone(),
            Some(own) => {
                let mut all = roof_value(&b.roof)?;
                family::merge(&mut all, own.clone())?;
                serde_json::from_value(all).map_err(|e| format!("roof of {}: {e}", body.n))?
            }
        };
        crowns.push(roof::crown(&body, &roof)?);
        bodies.push(body);
        bay.push(block.bay.unwrap_or(usual.bay));
    }
    let mut work = Work {
        b,
        kits: module::Kits::new(fetch),
        bodies,
        crowns,
        bay,
        through: Vec::new(),
        parapets: BTreeMap::new(),
        slopes_cut: Vec::new(),
        out: Out::default(),
    };
    for i in 0..work.bodies.len() {
        front::walls(&mut work, i)?;
    }
    front::bands(&mut work)?;
    front::corners(&mut work)?;
    roof::cuts(&mut work)?;
    roof::roofs(&mut work)?;
    roof::parapets(&mut work);
    rooms::rooms(&mut work, &usual)?;
    work.out.done();
    let Out { mut parts, mut inside, mut nodes, mut views, mut places, .. } = work.out;
    places.extend(b.places.iter().cloned());
    parts.extend(b.parts.iter().cloned());
    inside.extend(b.inside.iter().cloned());
    nodes.extend(b.nodes.iter().cloned());
    // One's own places to look from come first.
    let made = std::mem::replace(&mut views, b.views.clone());
    views.extend(made);
    let mut out = json!({
        "format": "bhippi-vehicle", "version": 1, "name": b.name, "kind": b.kind, "category": b.category,
        "about": b.about, "order": b.order, "parts": parts, "inside": inside, "nodes": nodes, "views": views,
        "places": places,
        "colors": b.colors, "skin": b.skin, "livery": b.livery,
    });
    // Kits in kits are opened here, so that their materials have names too.
    out = family::whole(&out.to_string(), fetch)?;
    let mut palette = palette::Palette::new(&b.mats);
    for k in ["parts", "inside", "nodes"] {
        if let Some(v) = out.get_mut(k) {
            palette.lay(v)?;
        }
    }
    out["wear"] = weather::wear(&b.wear, b.seed, &palette.named)?;
    for (k, more) in [("colors", palette.colors), ("skin", palette.skin)] {
        if let Some(o) = out[k].as_object_mut() {
            o.extend(more);
        }
    }
    for (k, v) in [("paint", &b.paint), ("paint2", &b.paint2)] {
        if !v.is_null() {
            out[k] = v.clone();
        }
    }
    Ok(out)
}

fn roof_value(r: &spec::Roof) -> Result<Value, String> {
    serde_json::to_value(r).map_err(|e| e.to_string())
}

/// A building's settings file as the maker of the vehicles takes it.
pub fn spec(text: &str, fetch: Fetch<'_>) -> Result<(Building, Spec), String> {
    let b = read_with(text, fetch)?;
    let all = settings(&b, fetch)?;
    let spec = bhippi_vehicle::read_with(&all.to_string(), fetch)?;
    Ok((b, spec))
}

/// Makes the building in a file.
pub fn make(file: &Path, most: u32) -> Result<(Building, Spec, Vehicle), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let fetch = beside(file);
    let (b, spec) = spec(&text, &fetch)?;
    let v = bhippi_vehicle::make_at(&spec, most)?;
    Ok((b, spec, v))
}
