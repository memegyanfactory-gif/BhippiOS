//! Settings files that build on others: relatives (`from`) and kits.
//!
//! A relative says only what is different. Objects are merged, `null` takes
//! something away. Lists are replaced, unless the key ends in
//!
//! - `-`: a list of patterns; every element that has all of a pattern's
//!   values goes. A pattern that is a word is the element's `n`, `c` or `t`.
//! - `~`: a list of `[pattern, changes]`; the changes are merged into every
//!   element that fits.
//! - `+`: elements to add at the end.
//!
//! A kit is a file in `kits/` with `parts` or `nodes` (and `with`, the
//! values it takes: a word `"$m"` in it becomes the value of `m`, and a word
//! that begins with `=` is worked out: see `formula`). In its lists
//!
//! - `{"t": "repeat", "n": .., "as": "i", "parts": [..]}` stands for its parts
//!   so many times, `i` counting from 0 (in `nodes`: `{"repeat": ..,
//!   "as": "i", "nodes": [..]}`), and
//! - `{"t": "if", "is": .., "parts": [..], "else": [..]}` for one of the two
//!   (in `nodes`: `{"if": .., "nodes": [..], "else": [..]}`).
//!
//! A settings file that has a `with` of its own may do the same.

use serde_json::{Map, Value, json};

use crate::formula;

use crate::math::{turned, v};

/// Finds a file by its name: `sedan-sport.vehicle.json`, `kits/bar.kit.json`.
pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// A settings file with everything it builds on put in.
pub fn whole(text: &str, fetch: Fetch<'_>) -> Result<Value, String> {
    let mut v = related(parse(text)?, fetch, 0)?;
    if let Some(Value::Object(mut with)) = v.as_object_mut().and_then(|o| o.remove("with")) {
        settle(&mut with)?;
        fill(&mut v, &with)?;
    }
    kits(&mut v, fetch, 0)?;
    Ok(v)
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn related(own: Value, fetch: Fetch<'_>, deep: usize) -> Result<Value, String> {
    let Some(from) = own.get("from").and_then(Value::as_str).map(str::to_string) else {
        return Ok(own);
    };
    if deep > 6 {
        return Err(format!("{from}: relatives of relatives without end"));
    }
    let base = fetch(&format!("{from}{}", crate::FILE)).map_err(|e| format!("from {from}: {e}"))?;
    let mut base = related(parse(&base)?, fetch, deep + 1)?;
    if let Some(o) = base.as_object_mut() {
        // These are never the relative's own.
        o.remove("pair");
        o.remove("order");
    }
    merge(&mut base, own)?;
    if let Some(o) = base.as_object_mut() {
        o.remove("from");
    }
    Ok(base)
}

fn fits(e: &Value, pattern: &Value) -> bool {
    match pattern {
        Value::String(s) => ["n", "c", "t", "at"].iter().any(|k| e.get(k).is_some_and(|v| v == s)),
        Value::Object(p) => p.iter().all(|(k, v)| match (e.get(k), v) {
            (Some(Value::Object(_)), Value::Object(_)) => fits(&e[k], v),
            (Some(x), v) => same(x, v),
            (None, _) => false,
        }),
        _ => e == pattern,
    }
}

/// Numbers are the same whether they are written `1` or `1.0`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}

/// Puts what `own` says over `base`.
pub fn merge(base: &mut Value, own: Value) -> Result<(), String> {
    let Value::Object(own) = own else {
        *base = own;
        return Ok(());
    };
    if !base.is_object() {
        *base = json!({});
    }
    let list = |base: &mut Map<String, Value>, key: &str| -> Result<Vec<Value>, String> {
        match base.remove(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(a)) => Ok(a),
            Some(_) => Err(format!("{key} is no list")),
        }
    };
    let Some(to) = base.as_object_mut() else { return Ok(()) };
    let (changes, plain): (Vec<_>, Vec<_>) =
        own.into_iter().partition(|(k, _)| k.ends_with(['-', '~', '+']));
    for (k, v) in plain {
        if v.is_null() {
            to.remove(&k);
        } else if v.is_object() {
            merge(to.entry(k).or_insert_with(|| json!({})), v)?;
        } else {
            to.insert(k, v);
        }
    }
    for sign in ['-', '~', '+'] {
        for (k, v) in changes.iter().filter(|(k, _)| k.ends_with(sign)) {
            let key = &k[..k.len() - 1];
            let Value::Array(v) = v else { return Err(format!("{k} takes a list")) };
            let mut all = list(to, key)?;
            match sign {
                '-' => {
                    for p in v {
                        let n = all.len();
                        all.retain(|e| !fits(e, p));
                        if all.len() == n {
                            return Err(format!("{k}: nothing fits {p}"));
                        }
                    }
                }
                '~' => {
                    for c in v {
                        let (Some(p), Some(change)) = (c.get(0), c.get(1)) else {
                            return Err(format!("{k} takes [pattern, changes], not {c}"));
                        };
                        let mut any = false;
                        for e in all.iter_mut().filter(|e| fits(e, p)) {
                            merge(e, change.clone())?;
                            any = true;
                        }
                        if !any {
                            return Err(format!("{k}: nothing fits {p}"));
                        }
                    }
                }
                _ => all.extend(v.iter().cloned()),
            }
            to.insert(key.into(), all.into());
        }
    }
    Ok(())
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_bool().map(|b| f64::from(u8::from(b))))
}

/// What a value is worth: a number as it is, a word that begins with `=`
/// worked out.
fn worth(v: &Value, with: &Map<String, Value>) -> Result<f64, String> {
    match v.as_str().and_then(|s| s.strip_prefix('=')) {
        Some(text) => formula::worth(text, &|name| with.get(name).and_then(number)),
        None => number(v).ok_or_else(|| format!("{v} is no number")),
    }
}

/// Whole numbers stay whole: some settings count.
fn told(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e12 { json!(x as i64) } else { json!(x) }
}

/// Values may be worked out from each other, in any order.
pub fn settle(with: &mut Map<String, Value>) -> Result<(), String> {
    let open = |with: &Map<String, Value>| -> Vec<String> {
        let is = |v: &Value| v.as_str().is_some_and(|s| s.starts_with('='));
        with.iter().filter(|(_, v)| is(v)).map(|(k, _)| k.clone()).collect()
    };
    let mut left = open(with);
    while !left.is_empty() {
        let mut why = String::new();
        for k in &left {
            match worth(&with[k], with) {
                Ok(x) => {
                    with.insert(k.clone(), told(x));
                }
                Err(e) => why = format!("{k}: {e}"),
            }
        }
        let now = open(with);
        if now.len() == left.len() {
            return Err(why);
        }
        left = now;
    }
    Ok(())
}

/// Puts values in: `"$m"` becomes what `with` says of `m`, `"=a+b"` a number;
/// repeats and choices become the parts they stand for.
pub fn fill(v: &mut Value, with: &Map<String, Value>) -> Result<(), String> {
    match v {
        Value::String(s) => {
            if let Some(name) = s.strip_prefix('$') {
                *v = with
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("it needs a value for {name}"))?;
            } else if s.starts_with('=') {
                *v = told(worth(v, with)?);
            }
        }
        Value::Array(a) => {
            let grows = |e: &Value| {
                e.get("repeat").is_some()
                    || e.get("if").is_some()
                    || e.get("t")
                        .and_then(Value::as_str)
                        .is_some_and(|t| t == "repeat" || t == "if")
            };
            if a.iter().any(grows) {
                let mut out = Vec::with_capacity(a.len() * 4);
                for e in std::mem::take(a) {
                    if grows(&e) { grown(e, with, &mut out)? } else { out.push(e) }
                }
                *a = out;
            }
            a.iter_mut().try_for_each(|v| fill(v, with))?;
        }
        Value::Object(o) => o.values_mut().try_for_each(|v| fill(v, with))?,
        _ => {}
    }
    Ok(())
}

/// What a repeat or a choice stands for, with its values put in.
fn grown(mut e: Value, with: &Map<String, Value>, out: &mut Vec<Value>) -> Result<(), String> {
    let mut list = |key: &str| -> Vec<Value> {
        match e.get_mut(key).map(Value::take) {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        }
    };
    let (mut own, other) = (list("parts"), list("else"));
    own.extend(list("nodes"));
    let is = e.get("if").or_else(|| e.get("is"));
    if let Some(is) = is {
        let mut one: Value = if worth(is, with)? != 0.0 { own } else { other }.into();
        fill(&mut one, with)?;
        if let Value::Array(a) = one {
            out.extend(a);
        }
        return Ok(());
    }
    let n = e.get("repeat").or_else(|| e.get("n")).ok_or("a repeat without its `n`")?;
    let n = worth(n, with)?;
    if !(0.0..=20_000.0).contains(&n.max(0.0)) {
        return Err(format!("a repeat of {n}"));
    }
    let n = (n + 1e-6).max(0.0) as usize;
    let mut all = with.clone();
    all.insert("n".into(), json!(n));
    let name = e.get("as").and_then(Value::as_str).unwrap_or("i").to_string();
    for i in 0..n {
        all.insert(name.clone(), json!(i));
        let mut one: Value = own.clone().into();
        fill(&mut one, &all)?;
        if let Value::Array(a) = one {
            out.extend(a);
        }
    }
    Ok(())
}

/// The kit `name` with its values put in.
fn kit(name: &str, with: Option<Value>, fetch: Fetch<'_>) -> Result<Value, String> {
    let text = fetch(&format!("kits/{name}.kit.json")).map_err(|e| format!("kit {name}: {e}"))?;
    let mut k = parse(&text).map_err(|e| format!("kit {name}: {e}"))?;
    let mut values = match k.as_object_mut().and_then(|o| o.remove("with")) {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    };
    if let Some(Value::Object(own)) = with {
        values.extend(own);
    }
    settle(&mut values).map_err(|e| format!("kit {name}: {e}"))?;
    fill(&mut k, &values).map_err(|e| format!("kit {name}: {e}"))?;
    Ok(k)
}

/// Replaces every use of a kit by what is in it.
fn kits(v: &mut Value, fetch: Fetch<'_>, deep: usize) -> Result<(), String> {
    if deep > 24 {
        return Err("kits of kits without end".into());
    }
    match v {
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for mut e in std::mem::take(a) {
                let name = e.get("kit").and_then(Value::as_str).map(str::to_string);
                let Some(name) = name else {
                    kits(&mut e, fetch, deep + 1)?;
                    out.push(e);
                    continue;
                };
                let Some(o) = e.as_object_mut() else { continue };
                o.remove("kit");
                let mut k = kit(&name, o.remove("with"), fetch)?;
                if o.get("t").is_some() {
                    // Parts: a group of them, placed as this one says.
                    o.insert("t".into(), "group".into());
                    let parts = k.get_mut("parts").map(Value::take).unwrap_or_default();
                    o.insert("parts".into(), parts);
                    kits(&mut e, fetch, deep + 1)?;
                    out.push(e);
                } else {
                    let nodes = k.get_mut("nodes").map(Value::take).unwrap_or_default();
                    for n in placed(&name, o, nodes)? {
                        let mut n = n;
                        kits(&mut n, fetch, deep + 1)?;
                        out.push(n);
                    }
                }
            }
            *a = out;
        }
        Value::Object(o) => {
            for v in o.values_mut() {
                kits(v, fetch, deep + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A kit's nodes: the first one is the thing itself and takes the name and
/// the place, the others are fixed to it or to each other. `scale` makes all of
/// it larger or smaller: one gun in several calibres. Where the first node has
/// a place of its own in the kit, it is counted from the place asked for: a
/// wheel turns at the height of its stand, not on the floor.
fn placed(kit: &str, own: &Map<String, Value>, nodes: Value) -> Result<Vec<Value>, String> {
    let Value::Array(nodes) = nodes else { return Err(format!("kit {kit} has no nodes")) };
    let name = own.get("n").and_then(Value::as_str).unwrap_or(kit).to_string();
    let mut own = own.clone();
    let scale = own.remove("scale").and_then(|s| s.as_f64()).unwrap_or(1.0);
    let mut out = Vec::new();
    for (i, mut n) in nodes.into_iter().enumerate() {
        if (scale - 1.0).abs() > 1e-9 {
            if let Some(parts) = n.get_mut("parts").map(Value::take) {
                n["parts"] = json!([{"t": "group", "scale": scale, "parts": parts}]);
            }
            for c in n.get_mut("at").and_then(Value::as_array_mut).into_iter().flatten() {
                *c = json!(c.as_f64().unwrap_or(0.0) * scale);
            }
        }
        // Other nodes of the kit it points at or goes by.
        for key in ["aim", "follow"] {
            let Some(to) = n.get_mut(key).and_then(Value::as_object_mut) else { continue };
            let of = to.get("node").and_then(Value::as_str).unwrap_or_default();
            let of = if of.is_empty() { name.clone() } else { format!("{name}_{of}") };
            to.insert("node".into(), json!(of));
            for c in to.get_mut("at").and_then(Value::as_array_mut).into_iter().flatten() {
                *c = json!(c.as_f64().unwrap_or(0.0) * scale);
            }
        }
        if i == 0 {
            let three = |v: Option<&Value>| -> [f64; 3] {
                let of = |i| v.and_then(|v| v.get(i)).and_then(Value::as_f64).unwrap_or(0.0);
                [of(0), of(1), of(2)]
            };
            let (hub, foot) = (three(n.get("at")), three(own.get("at")));
            let hub = turned(v(hub[0], hub[1], hub[2]), three(own.get("rot")));
            merge(&mut n, own.clone().into())?;
            n["at"] = json!([foot[0] + hub.x, foot[1] + hub.y, foot[2] + hub.z]);
            n["n"] = json!(name);
        } else {
            let (own, of) = (n["n"].as_str().unwrap_or("part").to_string(), n["of"].as_str());
            let of = of.filter(|o| !o.is_empty()).map_or(name.clone(), |o| format!("{name}_{o}"));
            n["of"] = json!(of);
            n["n"] = json!(format!("{name}_{own}"));
        }
        if n.get("local").is_none() {
            n["local"] = json!(true);
        }
        out.push(n);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(name: &str) -> Result<String, String> {
        Ok(match name {
            "base.vehicle.json" => {
                r##"{"format": "bhippi-vehicle", "name": "Base", "order": 7, "paint": {"color": "#fff", "coat": 1},
                "parts": [{"t": "text", "text": "A"}, {"t": "box", "size": [1.0, 2, 3]}, {"t": "box", "size": [1, 1, 1]}]}"##
            }
            "kits/bar.kit.json" => {
                r#"{"with": {"m": "steel"}, "parts": [{"t": "box", "m": "$m"}, {"t": "box", "m": "dark"}]}"#
            }
            "kits/gun.kit.json" => {
                r#"{"nodes": [{"parts": [{"t": "kit", "kit": "bar"}]}, {"n": "barrel", "at": [0, 0, 1]},
                {"n": "tip", "of": "barrel", "aim": {"node": "", "at": [0, 1, 0]}, "follow": {"node": "barrel", "table": []}}]}"#
            }
            "kits/sash.kit.json" => {
                r#"{"with": {"w": 1.2, "bars": "=ceil(w/0.5)-1", "gap": "=w/(bars+1)", "wide": 0},
                "parts": [{"t": "repeat", "n": "=bars", "as": "i", "parts": [{"t": "box", "at": ["=(i+1)*gap-w/2", 0, 0], "of": "$i"}]},
                {"t": "if", "is": "=wide>0", "parts": [{"t": "tube"}], "else": [{"t": "bar", "w": "=w"}]}],
                "nodes": [{"n": "a"}, {"repeat": 2, "as": "k", "nodes": [{"n": "b", "at": ["=k*2", 0, 0]}]}]}"#
            }
            other => return Err(format!("{other} is not there")),
        }
        .into())
    }

    #[test]
    fn a_relative_changes_adds_and_takes_away() {
        let own = r#"{"from": "base", "name": "Child", "paint": {"coat": null},
            "parts-": [{"t": "text"}], "parts~": [[{"size": [1, 2, 3]}, {"m": "red"}]], "parts+": [{"t": "tube"}]}"#;
        let v = whole(own, &files).unwrap();
        assert_eq!(v["name"], "Child");
        assert_eq!(v["paint"], json!({"color": "#fff"}));
        assert!(v.get("order").is_none() && v.get("from").is_none());
        let parts = v["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0]["m"], "red");
        assert!(parts[1].get("m").is_none());
        assert_eq!(parts[2]["t"], "tube");
    }

    #[test]
    fn what_fits_nothing_is_an_error() {
        let own = r#"{"from": "base", "parts-": [{"t": "lamp"}]}"#;
        assert!(whole(own, &files).unwrap_err().contains("nothing fits"));
        assert!(whole(r#"{"from": "gone"}"#, &files).is_err());
    }

    #[test]
    fn kits_become_groups_and_nodes_with_their_values() {
        let own = r#"{"parts": [{"t": "kit", "kit": "bar", "at": [0, 1, 0], "with": {"m": "gold"}}],
            "nodes": [{"kit": "gun", "n": "turret_a", "at": [0, 5, 9], "yaw": 180}]}"#;
        let v = whole(own, &files).unwrap();
        assert_eq!(v["parts"][0]["t"], "group");
        assert_eq!(v["parts"][0]["parts"][0]["m"], "gold");
        let nodes = v["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!((&nodes[0]["n"], &nodes[0]["yaw"]), (&json!("turret_a"), &json!(180)));
        assert_eq!(nodes[0]["parts"][0]["parts"][0]["m"], "steel");
        assert_eq!(
            (&nodes[1]["n"], &nodes[1]["of"]),
            (&json!("turret_a_barrel"), &json!("turret_a"))
        );
        assert_eq!(nodes[2]["of"], "turret_a_barrel");
        assert_eq!(nodes[2]["aim"]["node"], "turret_a");
        assert_eq!(nodes[2]["follow"]["node"], "turret_a_barrel");
    }
    #[test]
    fn kits_work_out_their_numbers_repeat_and_choose() {
        let own = r#"{"parts": [{"t": "kit", "kit": "sash", "with": {"w": 1.6}}]}"#;
        let v = whole(own, &files).unwrap();
        let parts = v["parts"][0]["parts"].as_array().unwrap();
        // 1.6 wide: three bars, 0.4 apart.
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0]["at"][0].as_f64().map(|x| (x * 1e6).round() / 1e6), Some(-0.4));
        assert_eq!((&parts[2]["of"], &parts[3]["t"]), (&json!(2), &json!("bar")));
        assert_eq!(parts[3]["w"], 1.6);
        let v = whole(r#"{"nodes": [{"kit": "sash", "n": "s", "with": {"wide": 1}}]}"#, &files);
        let v = v.unwrap();
        assert_eq!(v["nodes"].as_array().unwrap().len(), 3);
        assert_eq!(v["nodes"][2]["at"][0], 2);
    }

    #[test]
    fn a_file_may_work_out_its_own_numbers() {
        let own =
            r#"{"with": {"a": 2, "b": "=a*3"}, "parts": [{"t": "box", "at": ["=b", "=-a", 0]}]}"#;
        let v = whole(own, &files).unwrap();
        assert_eq!(v["parts"][0]["at"], json!([6, -2, 0]));
        assert!(v.get("with").is_none());
        let round = r#"{"with": {"a": "=b", "b": "=a"}}"#;
        assert!(whole(round, &files).is_err());
    }
}
