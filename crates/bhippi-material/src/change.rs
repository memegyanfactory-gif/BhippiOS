//! Changes to a material by name: `rust.spread` is a setting of the layer
//! `rust`, `paint.main` its colour, `rust.mask.edges` where it lies,
//! `paint.coat` what light does with it. A layer's name with an object adds
//! or changes a whole layer, with `null` takes it off.

use serde_json::{Map, Value, json};

use crate::check;
use crate::library::{Library, near, or};
use crate::material::{Blend, LAYER, Layer, Look, Mask, Material, Word};
use crate::surface::Surface;
use crate::tone::Tone;

/// Words of a layer that are neither numbers nor colours.
const OTHER: [&str; 4] = ["metal", "lay", "surface", "off"];

/// The groups that a word may be named with: `rust.mask.edges`.
const GROUPS: [&str; 5] = ["set", "colors", "mask", "blend", "look"];

/// In which group of a layer a word lies: `Some("mask")`, or `None` for one
/// of the layer itself. A setting of the surface comes before all others.
fn group(s: &Surface, key: &str, value: &Value) -> Option<Option<&'static str>> {
    let has = |all: &[Word]| all.iter().any(|w| w.key == key);
    let color = s.colors.iter().any(|q| q.key == key);
    if s.sets.iter().any(|q| q.key == key) && !(color && !value.is_number()) {
        Some(Some("set"))
    } else if color {
        Some(Some("colors"))
    } else if has(LAYER) || OTHER.contains(&key) {
        Some(None)
    } else if has(Mask::WORDS) {
        Some(Some("mask"))
    } else if has(Blend::WORDS) {
        Some(Some("blend"))
    } else if has(Look::WORDS) {
        Some(Some("look"))
    } else {
        None
    }
}

/// Everything that a layer of this surface can be asked for.
fn words(s: &Surface) -> impl Iterator<Item = &str> {
    let own = s.sets.iter().map(|q| q.key.as_str()).chain(s.colors.iter().map(|q| q.key.as_str()));
    let general = LAYER.iter().chain(Mask::WORDS).chain(Blend::WORDS).chain(Look::WORDS);
    own.chain(general.map(|w| w.key)).chain(["metal", "lay", "on", "place"])
}

/// Puts one value into a layer; `null` takes it out again.
fn put(l: &mut Layer, group: Option<&str>, key: &str, value: &Value) -> Result<(), String> {
    let tone = match group {
        Some("colors") => true,
        None => key == "tint",
        Some("look") => Look::WORDS.iter().any(|w| w.key == key && w.range.is_none()),
        _ => false,
    };
    if tone && !value.is_null() && serde_json::from_value::<Tone>(value.clone()).is_err() {
        return Err(format!("{key}: {value} is no colour like \"#8a4b38\" or [0.25, 0.07, 0.04]"));
    }
    let mut all = serde_json::to_value(&*l).map_err(|e| e.to_string())?;
    let mut at = &mut all;
    if let Some(group) = group {
        at = &mut at[group];
        if at.is_null() {
            *at = json!({});
        }
    }
    let Some(at) = at.as_object_mut() else { return Err(format!("{key} cannot be set")) };
    if value.is_null() {
        at.remove(key);
    } else {
        at.insert(key.into(), value.clone());
    }
    *l = serde_json::from_value(all).map_err(|e| format!("{key}: {e}"))?;
    Ok(())
}

/// Lays `more` over `all`: objects into each other, the rest in its place.
fn merge(all: &mut Value, more: &Value) {
    match (all, more) {
        (Value::Object(all), Value::Object(more)) => {
            for (k, v) in more {
                if v.is_null() {
                    all.remove(k);
                } else {
                    merge(all.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        (all, more) => *all = more.clone(),
    }
}

impl Material {
    /// Changes one thing by its name; nothing changes when it is refused.
    pub fn set(&mut self, library: &Library, path: &str, value: &Value) -> Result<(), String> {
        let mut new = self.clone();
        new.change(library, path, value).map_err(|e| format!("{path}: {e}"))?;
        let on = new.layers.iter().filter(|l| !l.off).count();
        if on == 0 {
            return Err(format!("{path}: then nothing would be left of it"));
        }
        if on > crate::material::LAYERS {
            return Err(format!("{path}: more than {} layers", crate::material::LAYERS));
        }
        *self = new;
        Ok(())
    }

    /// All changes of a map, whole layers first, taking away and moving last,
    /// so that their order in the map does not matter.
    pub fn changed(&self, library: &Library, set: &Map<String, Value>) -> Result<Self, String> {
        let mut out = self.clone();
        let turn = |(path, value): &(&String, &Value)| {
            let last = path.rsplit('.').next().unwrap_or_default();
            match (path.contains('.'), value) {
                (_, Value::Object(_)) => (0, 0),
                (true, v) if last == "place" => (2, v.as_i64().unwrap_or(0)),
                (false, Value::Null | Value::Bool(false)) => (3, 0),
                _ => (1, 0),
            }
        };
        let mut all: Vec<_> = set.iter().collect();
        all.sort_by_key(turn);
        for (path, value) in all {
            out.set(library, path, value)?;
        }
        Ok(out)
    }

    fn change(&mut self, library: &Library, path: &str, value: &Value) -> Result<(), String> {
        let Some((name, rest)) = path.split_once('.') else {
            if value.is_object() || self.layer(path).is_some() {
                return self.whole(library, path, value);
            }
            // A word alone means the base; else the one layer that has it.
            let known = |l: &Layer| {
                let s = library.surfaces.get(&l.surface)?;
                group(s, path, value).or_else(|| ["on", "place"].contains(&path).then_some(None))
            };
            let first = self.layers.first().and_then(known).is_some();
            let mut found = self.layers.iter().enumerate().filter(|(_, l)| known(l).is_some());
            let at = if first { Some(0) } else { found.next().map(|(i, _)| i) };
            return match at {
                None => {
                    Err(format!("it has no such layer or word{}", or(&self.like(library, path))))
                }
                Some(_) if !first && found.next().is_some() => Err(format!(
                    "more than one layer has it; name the layer: {}.{path}",
                    self.names().join(", ")
                )),
                Some(i) => self.one(library, i, path, value),
            };
        };
        let at = self.layer(name).ok_or_else(|| {
            let names = self.names();
            format!("it has no layer {name}; its layers are {}", names.join(", "))
        })?;
        self.one(library, at, rest, value)
    }

    /// Names most like one that is not there.
    fn like(&self, library: &Library, path: &str) -> Vec<String> {
        let names = self.names();
        let all = self.layers.iter().filter_map(|l| library.surfaces.get(&l.surface));
        near(path, names.iter().map(String::as_str).chain(all.flat_map(words)))
    }

    /// One word of the layer at `at`.
    fn one(
        &mut self,
        library: &Library,
        at: usize,
        key: &str,
        value: &Value,
    ) -> Result<(), String> {
        match key {
            "on" => {
                let on = value.as_bool().unwrap_or(value.is_null());
                self.layers[at].off = !on;
                return Ok(());
            }
            "place" => {
                let to = value.as_u64().filter(|n| *n >= 1).ok_or("1 is the lowest layer")?;
                let l = self.layers.remove(at);
                self.layers.insert((to as usize - 1).min(self.layers.len()), l);
                return Ok(());
            }
            _ => {}
        }
        let l = &mut self.layers[at];
        let s = library.surface(&l.surface)?;
        let (group, key) = match key.split_once('.') {
            Some((g, key)) => {
                let g = if g == "color" { "colors" } else { g };
                let g = GROUPS.iter().find(|k| **k == g);
                (Some(*g.ok_or_else(|| format!("name one of {}", GROUPS.join(", ")))?), key)
            }
            None => {
                let found = group(s, key, value);
                let missing = || {
                    let settings: Vec<&str> = s.sets.iter().map(|q| q.key.as_str()).collect();
                    let near = or(&near(key, words(s)));
                    format!(
                        "{} has no {key}{near} Its settings are {}.",
                        l.surface,
                        settings.join(", ")
                    )
                };
                (found.ok_or_else(missing)?, key)
            }
        };
        put(l, group, key, value)?;
        match check::layer(library, l).into_iter().next() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// A whole layer: more of one that is there, or a new one on top.
    fn whole(&mut self, library: &Library, name: &str, value: &Value) -> Result<(), String> {
        let at = self.layer(name);
        match (value, at) {
            (Value::Null | Value::Bool(false), Some(i)) => {
                self.layers.remove(i);
                return Ok(());
            }
            (Value::Bool(true), Some(i)) => {
                self.layers[i].off = false;
                return Ok(());
            }
            (Value::Object(_), _) => {}
            _ => return Err("a layer is an object, or null to take it off".into()),
        }
        let mut more = value.clone();
        let place = more.as_object_mut().and_then(|m| m.remove("place"));
        // `dust-2` is a second layer of dust.
        let surface = match name.rsplit_once('-') {
            Some((s, nth)) if nth.parse::<usize>().is_ok() => s,
            _ => name,
        };
        library.surface(surface)?;
        let was = at.map_or_else(
            || Layer { surface: surface.into(), ..Layer::default() },
            |i| self.layers[i].clone(),
        );
        let mut all = serde_json::to_value(was).map_err(|e| e.to_string())?;
        merge(&mut all, &more);
        let new: Layer = serde_json::from_value(all).map_err(|e| e.to_string())?;
        if let Some(e) = check::layer(library, &new).into_iter().next() {
            return Err(e);
        }
        let at = match at {
            Some(i) => {
                self.layers[i] = new;
                i
            }
            None => {
                self.layers.push(new);
                self.layers.len() - 1
            }
        };
        place.map_or(Ok(()), |p| self.one(library, at, "place", &p))
    }
}
