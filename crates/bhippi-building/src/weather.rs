//! How old a building looks: one word for all of it, and each effect by
//! itself. The maker of the models paints it (`wear.rs` there).

use serde_json::{Map, Value, json};

/// The effects, and how much of each a building of that age has.
pub const AGES: &[(&str, [f64; 14])] = &[
    // tone, streaks, damp, moss, salt, cracks, patches, soot, grime, rust, fade, chips, film, scuffs
    ("new", [0.28, 0.08, 0.10, 0.0, 0.04, 0.0, 0.0, 0.06, 0.15, 0.0, 0.08, 0.0, 0.05, 0.0]),
    ("kept", [0.60, 0.46, 0.42, 0.26, 0.20, 0.14, 0.22, 0.32, 0.36, 0.14, 0.24, 0.14, 0.14, 0.1]),
    ("old", [0.85, 0.80, 0.75, 0.56, 0.42, 0.52, 0.55, 0.52, 0.62, 0.52, 0.45, 0.42, 0.30, 0.2]),
    ("ruin", [1.0, 1.0, 1.0, 0.95, 0.60, 0.95, 0.75, 0.72, 0.85, 0.92, 0.60, 0.85, 0.50, 0.3]),
];

const NAMES: [&str; 14] = [
    "tone", "streaks", "damp", "moss", "salt", "cracks", "patches", "soot", "grime", "rust",
    "fade", "chips", "film", "scuffs",
];

/// Surfaces that crack.
const BRITTLE: &[&str] = &[
    "plaster",
    "plaster_old",
    "stucco",
    "roughcast",
    "adobe",
    "concrete",
    "concrete_board",
    "concrete_panel",
    "concrete_rib",
    "brick_painted",
];

/// What hangs, lies or grows there and is not part of the walls.
const SPARE: &[&str] = &[
    "cloth", "cloth2", "curtain", "rug", "plant", "soil", "linen", "shade", "book", "book2",
    "book3", "enamel", "bloom", "awning",
];

/// `"old"`, or `{"age": "old", "moss": 0, "streaks": 0.9, "seed": 4}`.
/// `named` says which tone each name of a material got, and its surface.
pub fn wear(asked: &Value, seed: f64, named: &[(String, String, String)]) -> Result<Value, String> {
    let mut own = match asked {
        Value::Null => Map::new(),
        Value::String(s) => Map::from_iter([("age".to_string(), json!(s))]),
        Value::Object(o) => o.clone(),
        o => return Err(format!("wear is a word like \"old\" or a list of effects, not {o}")),
    };
    let age = own.remove("age").unwrap_or_else(|| json!("kept"));
    let shares = AGES.iter().find(|a| age == a.0).map(|a| a.1).ok_or_else(|| {
        let all: Vec<&str> = AGES.iter().map(|a| a.0).collect();
        format!("wear: there is no age {age}; there are: {}", all.join(", "))
    })?;
    let mut out =
        Map::from_iter([("house".to_string(), json!(true)), ("seed".to_string(), json!(seed))]);
    for (n, k) in NAMES.iter().zip(shares) {
        out.insert((*n).into(), json!(k));
    }
    let (mut brittle, mut bleeds, mut spare) = (Vec::new(), Vec::new(), Vec::new());
    for (name, tone, skin) in named {
        if SPARE.contains(&name.as_str()) || skin == "rug" || skin.starts_with("carpet") {
            spare.push(tone.clone());
        }
        if BRITTLE.contains(&skin.as_str()) {
            brittle.push(tone.clone());
        }
        let what = match (name.as_str(), skin.as_str()) {
            (_, "copper") | ("copper", _) => "copper",
            (_, "lead") | ("lead", _) => "lead",
            (_, "corrugate_wall" | "tin" | "seam") => "rust",
            (n, _) if ["iron", "steel", "rust", "gutter", "metal"].contains(&n) => "rust",
            _ => continue,
        };
        bleeds.push((tone.clone(), what));
    }
    brittle.sort();
    brittle.dedup();
    bleeds.sort();
    bleeds.dedup();
    spare.sort();
    spare.dedup();
    spare.retain(|t| !brittle.contains(t));
    out.insert("spare".into(), json!(spare));
    out.insert("brittle".into(), json!(brittle));
    out.insert("bleeds".into(), json!(bleeds));
    out.extend(own);
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_or_each_effect_by_itself() {
        let named = [
            ("wall".to_string(), "tone19".to_string(), "stucco".to_string()),
            ("iron".to_string(), "tone20".to_string(), String::new()),
        ];
        let w = wear(&json!("old"), 7.0, &named).unwrap();
        assert_eq!(
            (&w["streaks"], &w["house"], &w["seed"]),
            (&json!(0.8), &json!(true), &json!(7.0))
        );
        assert_eq!(
            (&w["brittle"], &w["bleeds"]),
            (&json!(["tone19"]), &json!([["tone20", "rust"]]))
        );
        // One of them taken away, the others as they were.
        let w = wear(&json!({"age": "old", "moss": 0}), 0.0, &named).unwrap();
        assert_eq!((&w["moss"], &w["damp"]), (&json!(0), &json!(0.75)));
        assert!(wear(&json!("shabby"), 0.0, &named).unwrap_err().contains("kept"));
    }
}
