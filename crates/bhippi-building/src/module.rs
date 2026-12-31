//! Modules: kits with holes, parts, what stands inside, and what moves; and the
//! addresses by which a building says where which of them goes.

use std::cell::RefCell;
use std::collections::HashMap;

use bhippi_vehicle::family::{self, Fetch};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// A number short enough to be read.
pub(crate) fn num(x: f64) -> Value {
    let x = (x * 1e5).round() / 1e5;
    json!(if x == 0.0 { 0.0 } else { x })
}

pub(crate) fn three(p: [f64; 3]) -> Value {
    Value::Array(p.map(num).to_vec())
}

/// An opening that a module cuts into its wall, seen from the middle of its
/// cell.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Hole {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub arch: f64,
    #[serde(deserialize_with = "bhippi_vehicle::spec::flag")]
    pub point: bool,
    #[serde(deserialize_with = "bhippi_vehicle::spec::flag")]
    pub round: bool,
    /// What lines it outside, and how deep, up to the frame.
    pub reveal: String,
    pub deep: f64,
    /// It does not go through to the room: a niche, a letter box.
    #[serde(deserialize_with = "bhippi_vehicle::spec::flag")]
    pub blind: bool,
    /// One can walk through it.
    #[serde(deserialize_with = "bhippi_vehicle::spec::flag")]
    pub door: bool,
}

/// A module with its numbers worked out.
#[derive(Clone, Debug, Default)]
pub(crate) struct Made {
    pub holes: Vec<Hole>,
    pub parts: Vec<Value>,
    pub inside: Vec<Value>,
    pub nodes: Vec<Value>,
    /// For games: `{"n": "loot", "at": [x, y, z], "yaw": 0}`.
    pub places: Vec<Value>,
    pub with: Map<String, Value>,
}

/// The kits, each read once.
pub(crate) struct Kits<'a> {
    fetch: Fetch<'a>,
    known: RefCell<HashMap<String, Value>>,
}

impl<'a> Kits<'a> {
    pub fn new(fetch: Fetch<'a>) -> Self {
        Self { fetch, known: RefCell::default() }
    }

    /// Whether there is a kit of this name.
    pub fn has(&self, name: &str) -> bool {
        self.read(name).is_ok()
    }

    pub fn read(&self, name: &str) -> Result<Value, String> {
        if let Some(k) = self.known.borrow().get(name) {
            return Ok(k.clone());
        }
        let text = (self.fetch)(&format!("kits/{name}.kit.json"))
            .map_err(|e| format!("kit {name}: {e}"))?;
        let k: Value = serde_json::from_str(&text).map_err(|e| format!("kit {name}: {e}"))?;
        self.known.borrow_mut().insert(name.into(), k.clone());
        Ok(k)
    }

    /// `module` is a kit's name or `{"kit": .., "with": ..}`; `given` are the
    /// values the maker knows.
    pub fn make(&self, module: &Value, given: &Map<String, Value>) -> Result<Made, String> {
        let name = module.as_str().or_else(|| module["kit"].as_str()).unwrap_or_default();
        if name.is_empty() {
            return Ok(Made::default());
        }
        let mut k = self.read(name)?;
        let mut with = match k.as_object_mut().and_then(|o| o.remove("with")) {
            Some(Value::Object(o)) => o,
            _ => Map::new(),
        };
        with.extend(given.clone());
        if let Some(own) = module.get("with").and_then(Value::as_object) {
            with.extend(own.clone());
        }
        let wrong = |e: String| format!("kit {name}: {e}");
        family::settle(&mut with).map_err(wrong)?;
        family::fill(&mut k, &with).map_err(wrong)?;
        let Value::Object(mut k) = k else { return Err(format!("kit {name} is no object")) };
        let mut list = |key: &str| match k.remove(key) {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        };
        let (parts, inside, nodes) = (list("parts"), list("inside"), list("nodes"));
        let places = list("places");
        let holes = Value::Array(list("holes"));
        let holes = serde_json::from_value(holes).map_err(|e| format!("kit {name}, holes: {e}"))?;
        Ok(Made { holes, parts, inside, nodes, places, with })
    }
}

/// A place on a building, as an address names it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place<'a> {
    pub block: &'a str,
    pub side: &'a str,
    /// The gable is above the last floor.
    pub floor: usize,
    pub floors: usize,
    pub bay: usize,
    pub bays: usize,
}

/// How exactly one word of an address names number `i` of `n`; none: not at
/// all.
fn counts(word: &str, i: usize, n: usize) -> Option<u32> {
    // Several: `1,3` or `0,4-`.
    if word.contains(',') {
        return word.split(',').filter_map(|w| counts(w.trim(), i, n)).max();
    }
    let last = n.saturating_sub(1);
    let (hit, score) = match word {
        "*" => (true, 0),
        "odd" => (i % 2 == 1, 1),
        "even" => (i.is_multiple_of(2), 1),
        "first" => (i == 0, 3),
        "last" | "top" => (i == last, 3),
        "mid" => (2 * i == last || 2 * i == last + 1 || 2 * i + 1 == last, 3),
        "inner" => (i > 0 && i < last, 1),
        _ => match word.split_once('-') {
            Some((a, b)) => {
                let a: usize = a.parse().ok()?;
                let b = if b.is_empty() || b == "*" { usize::MAX } else { b.parse().ok()? };
                (i >= a && i <= b, 2)
            }
            None => (word.parse() == Ok(i), 4),
        },
    };
    hit.then_some(score)
}

fn named(word: &str, name: &str) -> Option<u32> {
    if word == "*" { Some(0) } else { word.split(',').any(|w| w.trim() == name).then_some(4) }
}

impl Place<'_> {
    /// How exactly an address names this place. `words` says what it is made
    /// of: 3 for `side.floor.bay`, 2 for `side.floor`; one more word in front
    /// is the block.
    pub fn fits(&self, address: &str, words: usize) -> Option<u32> {
        let mut w: Vec<&str> = address.split('.').collect();
        let mut score = 0;
        if w.len() == words + 1 {
            score += named(w.remove(0), self.block)? * 1000 + 500;
        }
        if w.len() != words {
            return None;
        }
        score += named(w[0], self.side)? * 100;
        if words > 1 {
            score += if w[1] == "gable" {
                (self.floor == self.floors).then_some(40)?
            } else if self.floor == self.floors {
                return None;
            } else {
                counts(w[1], self.floor, self.floors)? * 10
            };
        }
        if words > 2 {
            score += counts(w[2], self.bay, self.bays)?;
        }
        Some(score)
    }
    /// The entry that names it most exactly.
    pub fn best<'v, T>(
        &self,
        all: impl IntoIterator<Item = (&'v String, &'v T)>,
        words: usize,
    ) -> Option<&'v T> {
        all.into_iter()
            .filter_map(|(k, v)| Some((self.fits(k, words)?, v)))
            .max_by_key(|a| a.0)
            .map(|a| a.1)
    }
}

/// One cell of a row before it has a place.
#[derive(Clone, Debug)]
struct Entry {
    module: Value,
    /// So many of them; none: as many as there is room for.
    times: Option<usize>,
    /// Bays it takes; none: all that are left.
    span: Option<usize>,
}

/// `"window"`, `"window*"`, `"window*3"`, `"shop/2"`, `"shop/*"`, or
/// `{"is": "window", "with": {..}, "times": 2, "span": 2}`.
fn entry(v: &Value) -> Result<Entry, String> {
    if let Some(o) = v.as_object() {
        let count = |k: &str| o.get(k).and_then(Value::as_f64).map(|x| x as usize);
        let times = if o.get("times").is_some_and(|t| t == "*") {
            None
        } else {
            count("times").or(Some(1))
        };
        return Ok(Entry {
            module: v.clone(),
            times,
            span: Some(count("span").unwrap_or(1).max(1)),
        });
    }
    let word = v.as_str().ok_or_else(|| format!("{v} is no module"))?;
    if let Some((name, n)) = word.split_once('*').filter(|(name, _)| !name.ends_with('/')) {
        let times = if n.is_empty() {
            None
        } else {
            Some(n.parse().map_err(|_| format!("{word}: {n} is no number"))?)
        };
        return Ok(Entry { module: json!(name), times, span: Some(1) });
    }
    if let Some((name, n)) = word.split_once('/') {
        let span = if n == "*" {
            None
        } else {
            Some(n.parse().map_err(|_| format!("{word}: {n} is no number"))?)
        };
        return Ok(Entry { module: json!(name), times: Some(1), span });
    }
    Ok(Entry { module: v.clone(), times: Some(1), span: Some(1) })
}

/// A row as modules with the bays each takes: `(module, first, span)`.
pub(crate) fn row(v: &Value, bays: usize) -> Result<Vec<(Value, usize, usize)>, String> {
    let entries: Vec<Entry> = match v {
        Value::Array(a) => a.iter().map(entry).collect::<Result<_, _>>()?,
        _ => vec![entry(v)?],
    };
    let mut out: Vec<(Value, usize, usize)> = Vec::new();
    // What is fixed takes its room first.
    let need = |e: &Entry| e.times.unwrap_or(0) * e.span.unwrap_or(1).max(1);
    let open = entries.iter().filter(|e| e.times.is_none() || e.span.is_none()).count();
    let fixed: usize = entries.iter().filter(|e| e.span.is_some()).map(need).sum();
    let mut left = bays.saturating_sub(fixed);
    let mut at = 0;
    let mut seen = 0;
    for e in &entries {
        if e.times.is_some() && e.span.is_some() {
            for _ in 0..e.times.unwrap_or(0) {
                let span = e.span.unwrap_or(1).min(bays.saturating_sub(at));
                if span == 0 {
                    break;
                }
                out.push((e.module.clone(), at, span));
                at += span;
            }
            continue;
        }
        // Several that fill share what is left.
        let n = left.div_ceil(open - seen);
        seen += 1;
        left -= n;
        let n = n.min(bays.saturating_sub(at));
        if e.span.is_none() {
            if n > 0 {
                out.push((e.module.clone(), at, n));
            }
        } else {
            out.extend((0..n).map(|k| (e.module.clone(), at + k, 1)));
        }
        at += n;
    }
    // Too short: its last cell goes on.
    while at < bays {
        let Some(last) = out.last().map(|o| o.0.clone()) else { break };
        out.push((last, at, 1));
        at += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(side: &'static str, floor: usize, bay: usize) -> Place<'static> {
        Place { block: "main", side, floor, floors: 4, bay, bays: 5 }
    }

    #[test]
    fn the_most_exact_address_wins() {
        let all: Vec<(String, u32)> = [
            ("*.*.*", 1),
            ("front.*.*", 2),
            ("front.1-2.*", 3),
            ("main.front.2.*", 4),
            ("main.front.2.4", 5),
            ("back.*.mid", 6),
            ("*.top.*", 7),
            ("front.gable.*", 8),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .to_vec();
        let find = |p: Place<'_>| p.best(all.iter().map(|a| (&a.0, &a.1)), 3).copied();
        assert_eq!(find(at("left", 0, 0)), Some(1));
        assert_eq!(find(at("front", 0, 0)), Some(2));
        assert_eq!(find(at("front", 1, 0)), Some(3));
        assert_eq!(find(at("front", 2, 0)), Some(4));
        assert_eq!(find(at("front", 2, 4)), Some(5));
        assert_eq!(find(at("back", 1, 2)), Some(6));
        assert_eq!(find(at("left", 3, 1)), Some(7));
        assert_eq!(find(at("front", 4, 0)), Some(8));
        assert_eq!(find(at("left", 4, 0)), None);
    }

    #[test]
    fn rows_fill_their_bays() {
        let names = |v: Value, n: usize| -> Vec<String> {
            row(&v, n)
                .unwrap()
                .iter()
                .map(|(m, at, span)| format!("{}@{at}+{span}", m.as_str().unwrap()))
                .collect()
        };
        assert_eq!(names(json!("window*"), 3), ["window@0+1", "window@1+1", "window@2+1"]);
        assert_eq!(names(json!(["door", "window*"]), 3), ["door@0+1", "window@1+1", "window@2+1"]);
        assert_eq!(names(json!(["w*", "door", "w*"]), 4), ["w@0+1", "w@1+1", "door@2+1", "w@3+1"]);
        assert_eq!(names(json!(["door", "shop/*"]), 4), ["door@0+1", "shop@1+3"]);
        assert_eq!(names(json!(["a", "b"]), 4), ["a@0+1", "b@1+1", "b@2+1", "b@3+1"]);
        assert_eq!(names(json!(["a", "b", "c"]), 2), ["a@0+1", "b@1+1"]);
        assert_eq!(names(json!(["shop/2", "door"]), 3), ["shop@0+2", "door@2+1"]);
    }

    #[test]
    fn a_kit_is_made_with_what_the_maker_knows() {
        let text = r#"{"with": {"w": 1, "h2": "=h*0.6", "m": "tone4"},
            "holes": [{"x": 0, "y": 0.8, "w": "=w*0.5", "h": "=h2", "reveal": "$m", "deep": 0.12}],
            "parts": [{"t": "box", "size": ["=w", 0.1, 0.1]}], "about": "A window"}"#;
        let fetch = |n: &str| {
            if n == "kits/win.kit.json" { Ok(text.to_string()) } else { Err("not there".into()) }
        };
        let kits = Kits::new(&fetch);
        let given = json!({"w": 2.0, "h": 3.0}).as_object().unwrap().clone();
        let m = kits.make(&json!({"kit": "win", "with": {"m": "steel"}}), &given).unwrap();
        assert_eq!((m.holes[0].w, m.holes[0].reveal.as_str()), (1.0, "steel"));
        assert!((m.holes[0].h - 1.8).abs() < 1e-9);
        assert_eq!(m.parts[0]["size"][0], 2);
        assert!(kits.make(&json!("gone"), &given).is_err());
    }
}
