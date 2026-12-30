//! Materials by what they are for. A kit says `frame`; the style says what
//! that is: `"#f2f0ea/0.4"`, or with a surface of true size
//! `"brick #8a4632/0.85 #b9b1a5"`. Each one that is used becomes a tone of the
//! maker of the vehicles.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// What every kit may count on. A style says otherwise in its `mats`.
pub const USUAL: &[(&str, &str)] = &[
    // Outside.
    ("wall", "plaster #e3dac6/0.9"),
    ("wall2", "plaster #d2c6ae/0.9"),
    ("stone", "ashlar #cfc6b3/0.85"),
    ("base", "ashlar_large #a9a294/0.88"),
    ("sill", "#cbc4b4/0.8"),
    ("cornice", "#ded6c4/0.8"),
    ("frame", "#efece4/0.42"),
    ("sash", "#efece4/0.42"),
    ("door", "#2c4a41/0.34"),
    ("joinery", "#ebe6da/0.45"),
    ("shutter", "#4f6a5a/0.5"),
    ("iron", "#1c1e20/0.45/0.4"),
    ("metal", "#8d9296/0.38/1"),
    ("lead", "lead #777b80"),
    ("roof", "slate #59616b"),
    ("ridge", "#6a5148/0.8"),
    ("fascia", "#e6e0d2/0.5"),
    ("soffit", "shiplap #ddd7c9/0.6"),
    ("gutter", "#4c5155/0.42/0.6"),
    ("coping", "#bdb6a7/0.85"),
    ("deck", "gravel #9a948a"),
    ("chimney", "brick #8a4a37 #b5ab9b"),
    ("pot", "clay #b0603f"),
    ("steps", "#b3ab9c/0.85"),
    ("paving", "paving #b3aea4"),
    ("awning", "#8f2f2a/0.85"),
    ("sign", "#22312c/0.4"),
    ("gold", "#c79a4b/0.3/1"),
    ("plant", "#4d6b35/0.75"),
    ("soil", "earth #5b4634"),
    ("concrete", "concrete #a5a29a/0.9"),
    ("board", "#a88a60/0.9"),
    ("beam", "beam #3b2b1f/0.85"),
    ("rust", "#6b3a22/0.95"),
    ("plywood", "#b08d5c/0.85"),
    ("canvas", "#77745f/0.95"),
    ("mortar", "#b3aa9b/0.95"),
    ("rubbed", "#a8543c/0.9"),
    ("cheek", "lead #777b80"),
    ("paper", "shoji #f3eee0/0.9"),
    // Inside.
    ("floor", "boards #a3754a/0.42"),
    ("floor_wet", "tile_check #e9e5da #3a3b3c"),
    ("inner", "plaster #e8e2d4/0.9"),
    ("inner_wet", "metro #f0eee8"),
    ("ceiling", "#f2f0ea/0.92"),
    ("lining", "#f0ece2/0.45"),
    ("skirting", "#f0ece2/0.42"),
    ("door_in", "#efebe1/0.42"),
    ("stairs", "#8a5f3a/0.4"),
    ("rail", "#6a4327/0.32"),
    ("cabinet", "#d9d6cc/0.42"),
    ("worktop", "granite #6f6b66/0.25"),
    ("oak", "beam #a97c4f/0.45"),
    ("walnut", "beam #5f3f2a/0.4"),
    ("cloth", "#6f7f8c/0.95"),
    ("cloth2", "#b7a58a/0.95"),
    ("curtain", "#cfc5b2/0.95"),
    ("rug", "rug #7a2d2a"),
    ("linen", "#eeeae1/0.95"),
    ("enamel", "#f4f4f1/0.12"),
    ("shade", "#efe2c4/0.8"),
    ("book", "#6b2f2a/0.8"),
    ("book2", "#2f4a5c/0.8"),
    ("book3", "#b08a4c/0.8"),
];

/// Keys whose words are materials.
const KEYS: &[&str] = &[
    "m", "m2", "m3", "frame_m", "edge", "back", "cover", "house", "plate_m", "under", "boot",
    "deck", "wall", "cap", "rail_m", "door_m", "roof", "lining", "ceiling", "floor", "ring",
    "case", "fill", "reveal",
];

/// The tones that are free: 19 to 160.
const TONES: std::ops::RangeInclusive<usize> = 19..=160;

pub(crate) struct Palette<'a> {
    own: &'a BTreeMap<String, String>,
    /// What was asked for, and the tone it got.
    given: BTreeMap<String, usize>,
    pub colors: Map<String, Value>,
    pub skin: Map<String, Value>,
    /// Each name that was asked for, its tone and its surface.
    pub named: Vec<(String, String, String)>,
}

/// A plain colour `#rrggbb/rough/metal`: red, green, blue, rough, metal.
fn plain(what: &str) -> Option<[f64; 5]> {
    let mut w = what.strip_prefix('#')?.split('/');
    let c = w.next().filter(|c| c.len() == 6 && !what.contains(' '))?;
    let part =
        |i: usize| u8::from_str_radix(c.get(i..i + 2)?, 16).ok().map(|v| f64::from(v) / 255.0);
    let rough = w.next().map_or(Some(0.7), |v| v.parse().ok())?;
    let metal = w.next().map_or(Some(0.0), |v| v.parse().ok())?;
    Some([part(0)?, part(2)?, part(4)?, rough, metal])
}

fn near(a: [f64; 5], b: [f64; 5]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 0.026) && (a[3] - b[3]).abs() < 0.06 && a[4] == b[4]
}

impl<'a> Palette<'a> {
    pub fn new(own: &'a BTreeMap<String, String>) -> Self {
        Self {
            own,
            given: BTreeMap::new(),
            colors: Map::new(),
            skin: Map::new(),
            named: Vec::new(),
        }
    }

    /// What a name stands for in the end.
    fn told(&self, name: &str) -> Option<String> {
        let mut at = name.to_string();
        for _ in 0..8 {
            if at.contains('#') {
                return Some(at);
            }
            let usual = || USUAL.iter().find(|u| u.0 == at).map(|u| u.1.to_string());
            match self.own.get(&at).cloned().or_else(usual) {
                Some(next) if next != at => at = next,
                // A name the other maker knows.
                _ => return (at != name).then_some(at),
            }
        }
        None
    }

    fn tone(&mut self, name: &str) -> Result<Option<String>, String> {
        let Some(what) = self.told(name) else { return Ok(None) };
        if !what.contains('#') {
            return Ok(Some(what));
        }
        let surface = what.split_whitespace().next().filter(|w| !w.starts_with('#')).unwrap_or("");
        let named = |k: usize| (name.to_string(), format!("tone{k}"), surface.to_string());
        if let Some(k) = self.given.get(&what) {
            let one = named(*k);
            if !self.named.contains(&one) {
                self.named.push(one);
            }
            return Ok(Some(format!("tone{k}")));
        }
        // Two plain colours that no eye tells apart are one material.
        if let Some(k) = plain(&what).and_then(|a| {
            self.given.iter().find(|(b, _)| plain(b).is_some_and(|b| near(a, b))).map(|g| *g.1)
        }) {
            self.named.push(named(k));
            self.given.insert(what, k);
            return Ok(Some(format!("tone{k}")));
        }
        let k = self.given.values().max().map_or(*TONES.start(), |k| k + 1);
        if !TONES.contains(&k) {
            return Err(format!("{name}: more than {} materials", TONES.count()));
        }
        let tone = format!("tone{k}");
        self.named.push(named(k));
        let (mut skin, mut color, mut second, mut size) = ("", "", "", "1");
        for word in what.split_whitespace() {
            if word.starts_with('#') {
                if color.is_empty() { color = word } else { second = word }
            } else if word.parse::<f64>().is_ok() {
                size = word;
            } else if skin.is_empty() {
                skin = word;
            } else {
                return Err(format!("{name}: {what:?} has two surfaces"));
            }
        }
        // Wood and paint are neither metal nor wet unless they say so.
        let mut color = color.to_string();
        if color.matches('/').count() == 0 {
            color.push_str("/0.7");
        }
        if color.matches('/').count() == 1 {
            color.push_str("/0");
        }
        self.colors.insert(tone.clone(), json!(color));
        if !skin.is_empty() {
            let second = if second.is_empty() { String::new() } else { format!(":{second}") };
            self.skin.insert(tone.clone(), json!(format!("{skin}:{size}{second}")));
        }
        self.given.insert(what, k);
        Ok(Some(tone))
    }

    /// Puts tones for all names in a list of parts or nodes.
    pub fn lay(&mut self, v: &mut Value) -> Result<(), String> {
        match v {
            Value::Array(a) => a.iter_mut().try_for_each(|v| self.lay(v)),
            Value::Object(o) => o.iter_mut().try_for_each(|(k, v)| {
                if let (Value::String(s), true) = (&*v, KEYS.contains(&k.as_str())) {
                    // A lamp's turn or size may stand behind its name.
                    if let Some(t) = self.tone(s)? {
                        *v = json!(t);
                    }
                    return Ok(());
                }
                self.lay(v)
            }),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_tones_with_their_colour_and_surface() {
        let own = BTreeMap::from([
            ("wall".to_string(), "brick #8a4632/0.85 #b9b1a5 1.2".to_string()),
            ("jamb".to_string(), "frame".to_string()),
            ("trunk".to_string(), "wood".to_string()),
        ]);
        let mut p = Palette::new(&own);
        let mut v = json!([{"t": "box", "m": "wall"}, {"t": "group", "parts": [{"m": "jamb"}, {"m": "frame"}, {"m": "glass"},
            {"m": "#102030"}, {"m": "trunk"}]}, {"t": "text", "text": "wall"}]);
        p.lay(&mut v).unwrap();
        assert_eq!(v[0]["m"], "tone19");
        assert_eq!(
            (&p.colors["tone19"], &p.skin["tone19"]),
            (&json!("#8a4632/0.85/0"), &json!("brick:1.2:#b9b1a5"))
        );
        // The same thing has one tone, whatever it is called.
        assert_eq!(v[1]["parts"][0]["m"], v[1]["parts"][1]["m"]);
        assert_eq!(v[1]["parts"][2]["m"], "glass");
        assert_eq!(p.colors["tone21"], "#102030/0.7/0");
        assert_eq!(v[1]["parts"][4]["m"], "wood");
        assert_eq!(v[2]["text"], "wall");
    }

    #[test]
    fn every_usual_surface_is_there() {
        for (name, what) in USUAL {
            let skin = what.split_whitespace().next().filter(|w| !w.starts_with('#'));
            if let Some(s) = skin {
                assert!(bhippi_vehicle::skins::NAMES.contains(&s), "{name}: {s}");
            }
        }
    }
}
