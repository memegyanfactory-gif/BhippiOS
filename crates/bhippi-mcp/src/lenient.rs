//! Lenient tool arguments (harness plan H1.5). Before a tool reads its
//! arguments, [`prepare`] repairs the common ways models get them slightly
//! wrong, driven only by the tool's own declared input schema:
//!
//! - numbers, integers and booleans given as strings (`"5"`, `" 3.5 "`, `"yes"`);
//! - arrays and objects given as a JSON string, trailing commas allowed;
//! - a single scalar where an array of scalars is wanted, and pairs in a list
//!   (`[[1, 2], [3, 4]]`) or numbers in a text (`"1, 2"`) where plain ones are;
//! - enum values in the wrong case or with stray spaces;
//! - numbers or booleans where a string is wanted.
//!
//! Repairs recurse into declared object properties and array items. Each one
//! is recorded and logged once per call. Then the arguments are checked
//! against what the schema declares (required fields, types, enums); every
//! problem names the exact field (`items[2].kind`), the expected type and,
//! for enums, the allowed values. Nothing the schema does not declare is
//! checked: unknown extra fields pass, and `anyOf`/`oneOf`/`allOf` parts are
//! left alone.

use serde_json::{Number, Value};

/// One repair made to a call's arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repair {
    /// The field, like `items[2].kind`; `(arguments)` for the whole object.
    pub path: String,
    /// What was done, like `string to integer: "5" → 5`.
    pub what: String,
}

impl std::fmt::Display for Repair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.what)
    }
}

/// Repairs `args` in place against `schema`, then checks them. `Ok` with the
/// arguments to hand the tool; `Err` with a message for the agent naming each
/// field that still does not fit. Repairs are logged to stderr.
pub fn prepare(tool: &str, schema: &Value, mut args: Value) -> Result<Value, String> {
    let repairs = repair(schema, &mut args);
    if let Some(line) = log_line(tool, &repairs) {
        eprintln!("{line}");
    }
    let problems = validate(schema, &args);
    if problems.is_empty() {
        Ok(args)
    } else {
        Err(format!(
            "Invalid arguments for {tool}: {}. Fix these fields and call again.",
            problems.join("; ")
        ))
    }
}

/// The stderr line for a call's repairs; `None` when nothing was repaired.
pub fn log_line(tool: &str, repairs: &[Repair]) -> Option<String> {
    if repairs.is_empty() {
        return None;
    }
    let list: Vec<String> = repairs.iter().map(ToString::to_string).collect();
    Some(format!("bhippi-mcp: repaired arguments of {tool}: {}", list.join("; ")))
}

/// Repairs `value` in place against `schema` and returns what was done.
pub fn repair(schema: &Value, value: &mut Value) -> Vec<Repair> {
    let mut out = Vec::new();
    repair_node(schema, value, "", &mut out);
    out
}

/// What still does not fit `schema` after repair, one line per field.
pub fn validate(schema: &Value, value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    validate_node(schema, value, "", &mut out);
    out
}

fn child(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_string() } else { format!("{path}.{key}") }
}

fn item(path: &str, i: usize) -> String {
    format!("{path}[{i}]")
}

fn shown(path: &str) -> String {
    if path.is_empty() { "(arguments)".to_string() } else { path.to_string() }
}

/// Schemas this pass does not interpret: left exactly as they are.
fn opaque(schema: &Value) -> bool {
    !schema.is_object()
        || ["anyOf", "oneOf", "allOf", "not", "$ref"].iter().any(|k| schema.get(k).is_some())
}

fn types(schema: &Value) -> Vec<&str> {
    match schema.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn is_integer(value: &Value) -> bool {
    value.is_i64() || value.is_u64()
}

fn fits(value: &Value, ty: &str) -> bool {
    match ty {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => is_integer(value),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        // A type name this pass does not know: not ours to judge.
        _ => true,
    }
}

fn is_scalar(value: &Value) -> bool {
    matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_))
}

/// Compact JSON for messages, cut to a readable length.
fn compact(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= 60 {
        return text;
    }
    let cut: String = text.chars().take(57).collect();
    format!("{cut}...")
}

fn describe(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => format!("boolean {value}"),
        Value::Number(_) => format!("number {value}"),
        Value::String(_) => format!("string {}", compact(value)),
        Value::Array(_) => "an array".into(),
        Value::Object(_) => "an object".into(),
    }
}

fn whole(f: f64) -> Option<Value> {
    // 2^63: whole floats below this fit an i64 exactly enough to convert.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    (f.is_finite() && f.fract() == 0.0 && f.abs() < LIMIT).then(|| {
        #[allow(clippy::cast_possible_truncation)]
        Value::from(f as i64)
    })
}

fn parse_integer(text: &str) -> Option<Value> {
    let t = text.trim();
    if let Ok(n) = t.parse::<i64>() {
        return Some(Value::from(n));
    }
    if let Ok(n) = t.parse::<u64>() {
        return Some(Value::from(n));
    }
    t.parse::<f64>().ok().and_then(whole)
}

fn parse_number(text: &str) -> Option<Value> {
    let t = text.trim();
    if let Ok(n) = t.parse::<i64>() {
        return Some(Value::from(n));
    }
    t.parse::<f64>().ok().filter(|f| f.is_finite()).and_then(Number::from_f64).map(Value::Number)
}

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// Drops commas that directly precede `]` or `}` outside JSON strings.
fn strip_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        if c == ',' {
            let next = chars[i + 1..].iter().find(|n| !n.is_whitespace());
            if matches!(next, Some(']' | '}')) {
                continue;
            }
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    out
}

/// JSON text, tolerating trailing commas. The second value says whether
/// trailing commas had to be dropped.
fn parse_loose(text: &str) -> Option<(Value, bool)> {
    let t = text.trim();
    if let Ok(v) = serde_json::from_str(t) {
        return Some((v, false));
    }
    serde_json::from_str(&strip_trailing_commas(t)).ok().map(|v| (v, true))
}

/// Whether an array schema's items are scalars (so a lone scalar can be wrapped).
fn scalar_items(schema: &Value) -> bool {
    let Some(items) = schema.get("items").filter(|i| i.is_object()) else { return false };
    let tys = types(items);
    if tys.is_empty() {
        return items.get("enum").is_some();
    }
    tys.iter().all(|t| matches!(*t, "string" | "number" | "integer" | "boolean"))
}

/// Several numbers written as one text: "10, 20 30".
fn numbers(schema: &Value, text: &str) -> Option<Value> {
    let tys = types(&schema["items"]);
    if tys.is_empty() || !tys.iter().all(|t| matches!(*t, "number" | "integer")) {
        return None;
    }
    let parts = text.split([',', ';', ' ', '\n']).filter(|p| !p.is_empty());
    let all: Vec<Value> = parts.map(parse_number).collect::<Option<_>>()?;
    (all.len() > 1).then_some(Value::Array(all))
}

/// Lists of scalars in a list, where only scalars belong: pairs of places.
fn flat(schema: &Value, value: &Value) -> Option<Value> {
    let rows = value.as_array().filter(|a| !a.is_empty() && scalar_items(schema))?;
    let row = |r: &Value| r.as_array().is_some_and(|r| r.iter().all(is_scalar));
    let all = || rows.iter().filter_map(Value::as_array).flatten().cloned().collect();
    rows.iter().all(row).then(all)
}

/// One repair of `value` towards type `ty`: the new value and what was done.
fn coerce(value: &Value, ty: &str, schema: &Value) -> Option<(Value, String)> {
    let fixed = match (ty, value) {
        ("integer", Value::String(s)) => (parse_integer(s)?, "string to integer"),
        ("integer", Value::Number(n)) => (whole(n.as_f64()?)?, "whole number to integer"),
        ("number", Value::String(s)) => (parse_number(s)?, "string to number"),
        ("boolean", Value::String(s)) => (Value::Bool(parse_bool(s)?), "string to boolean"),
        ("boolean", Value::Number(n)) => match n.as_u64() {
            Some(1) => (Value::Bool(true), "number to boolean"),
            Some(0) => (Value::Bool(false), "number to boolean"),
            _ => return None,
        },
        ("array", Value::String(s)) if s.trim_start().starts_with('[') => {
            let (v, commas) = parse_loose(s).filter(|(v, _)| v.is_array())?;
            let what = if commas {
                "JSON string to array (trailing comma dropped)"
            } else {
                "JSON string to array"
            };
            (v, what)
        }
        ("array", Value::String(s)) if numbers(schema, s).is_some() => {
            (numbers(schema, s)?, "text to a list of numbers")
        }
        ("array", v) if is_scalar(v) && scalar_items(schema) => {
            (Value::Array(vec![v.clone()]), "single value wrapped in an array")
        }
        ("object", Value::String(s)) if s.trim_start().starts_with('{') => {
            let (v, commas) = parse_loose(s).filter(|(v, _)| v.is_object())?;
            let what = if commas {
                "JSON string to object (trailing comma dropped)"
            } else {
                "JSON string to object"
            };
            (v, what)
        }
        ("string", Value::Number(_) | Value::Bool(_)) => {
            (Value::String(value.to_string()), "value to string")
        }
        _ => return None,
    };
    let what = format!("{}: {} → {}", fixed.1, compact(value), compact(&fixed.0));
    Some((fixed.0, what))
}

fn repair_node(schema: &Value, value: &mut Value, path: &str, out: &mut Vec<Repair>) {
    if opaque(schema) {
        return;
    }
    let tys = types(schema);
    if !tys.is_empty()
        && !value.is_null()
        && !tys.iter().any(|t| fits(value, t))
        && let Some((new, what)) = tys.iter().find_map(|t| coerce(value, t, schema))
    {
        *value = new;
        out.push(Repair { path: shown(path), what });
    }
    if let Some(all) = flat(schema, value) {
        let what = format!("lists in a list to one list: {} → {}", compact(value), compact(&all));
        out.push(Repair { path: shown(path), what });
        *value = all;
    }
    match value {
        Value::Object(map) => {
            if let Some(Value::Object(props)) = schema.get("properties") {
                for (key, sub) in props {
                    if let Some(v) = map.get_mut(key) {
                        repair_node(sub, v, &child(path, key), out);
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(sub) = schema.get("items").filter(|s| s.is_object()) {
                for (i, v) in items.iter_mut().enumerate() {
                    repair_node(sub, v, &item(path, i), out);
                }
            }
        }
        _ => {}
    }
    if let (Some(Value::Array(allowed)), Value::String(given)) = (schema.get("enum"), &*value)
        && !allowed.iter().any(|a| a.as_str() == Some(given))
    {
        let wanted = given.trim().to_lowercase();
        if let Some(exact) =
            allowed.iter().filter_map(Value::as_str).find(|a| a.to_lowercase() == wanted)
        {
            let what = format!("enum spelling: {} → {}", compact(value), compact(&exact.into()));
            *value = Value::from(exact);
            out.push(Repair { path: shown(path), what });
        }
    }
}

fn validate_node(schema: &Value, value: &Value, path: &str, out: &mut Vec<String>) {
    if opaque(schema) {
        return;
    }
    let tys = types(schema);
    if !tys.is_empty() && !tys.iter().any(|t| fits(value, t)) {
        out.push(format!(
            "`{}`: expected {}, got {}",
            shown(path),
            tys.join(" or "),
            describe(value)
        ));
        return;
    }
    if let Some(Value::Array(allowed)) = schema.get("enum")
        && !allowed.contains(value)
    {
        let list: Vec<String> = allowed.iter().map(Value::to_string).collect();
        out.push(format!(
            "`{}`: {} is not allowed; allowed values: {}",
            shown(path),
            compact(value),
            list.join(", ")
        ));
    }
    match value {
        Value::Object(map) => {
            if let Some(Value::Array(required)) = schema.get("required") {
                for key in required.iter().filter_map(Value::as_str) {
                    if map.get(key).is_none_or(Value::is_null) {
                        out.push(format!("`{}`: required field is missing", child(path, key)));
                    }
                }
            }
            if let Some(Value::Object(props)) = schema.get("properties") {
                for (key, sub) in props {
                    // A null optional field counts as left out, as tools read it.
                    if let Some(v) = map.get(key).filter(|v| !v.is_null()) {
                        validate_node(sub, v, &child(path, key), out);
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(sub) = schema.get("items").filter(|s| s.is_object()) {
                for (i, v) in items.iter().enumerate() {
                    validate_node(sub, v, &item(path, i), out);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "count": { "type": "integer" },
                "scale": { "type": "number" },
                "loud": { "type": "boolean" },
                "name": { "type": "string" },
                "mode": { "type": "string", "enum": ["Fast", "slow"] },
                "tags": { "type": "array", "items": { "type": "string" } },
                "sizes": { "type": "array", "items": { "type": "integer" } },
                "options": {
                    "type": "object",
                    "properties": { "depth": { "type": "integer" }, "fine": { "type": "boolean" } }
                },
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "kind": { "type": "string", "enum": ["box", "sphere"] },
                            "size": { "type": "number" }
                        },
                        "required": ["kind"]
                    }
                }
            },
            "required": ["name"]
        })
    }

    fn fixed(args: Value) -> (Value, Vec<Repair>) {
        let mut args = args;
        let repairs = repair(&schema(), &mut args);
        (args, repairs)
    }

    #[test]
    fn numbers_and_bools_given_as_strings_are_repaired() {
        let (args, repairs) = fixed(json!({
            "name": "n", "count": "5", "scale": " 3.5 ", "loud": "YES"
        }));
        assert_eq!(args["count"], json!(5));
        assert!(args["count"].is_i64());
        assert_eq!(args["scale"], json!(3.5));
        assert_eq!(args["loud"], json!(true));
        assert_eq!(repairs.len(), 3);
        for (text, want) in
            [("true", true), ("False", false), ("no", false), ("1", true), (" 0 ", false)]
        {
            let (args, _) = fixed(json!({ "name": "n", "loud": text }));
            assert_eq!(args["loud"], json!(want), "{text}");
        }
        let (args, _) = fixed(json!({ "name": "n", "count": "7.0", "scale": "2" }));
        assert_eq!(args["count"], json!(7));
        assert_eq!(args["scale"], json!(2));
        assert!(validate(&schema(), &args).is_empty());
    }

    #[test]
    fn whole_floats_become_integers_and_scalars_become_strings() {
        let (args, repairs) = fixed(json!({ "name": 42, "count": 3.0 }));
        assert_eq!(args["name"], json!("42"));
        assert_eq!(args["count"], json!(3));
        assert!(args["count"].is_i64());
        assert_eq!(repairs.len(), 2);
    }

    #[test]
    fn arrays_and_objects_given_as_json_strings_are_parsed() {
        let (args, repairs) = fixed(json!({
            "name": "n",
            "tags": "[\"a\",\"b\"]",
            "options": "{\"depth\": 2, \"fine\": true}"
        }));
        assert_eq!(args["tags"], json!(["a", "b"]));
        assert_eq!(args["options"], json!({ "depth": 2, "fine": true }));
        assert_eq!(repairs.len(), 2);
        assert!(repairs[0].what.contains("JSON string to"));
    }

    #[test]
    fn trailing_commas_inside_json_strings_are_tolerated() {
        let (args, repairs) = fixed(json!({
            "name": "n",
            "sizes": "[1,2,]",
            "options": "{\"depth\":1, }",
            "tags": "[\"a,]\", ]"
        }));
        assert_eq!(args["sizes"], json!([1, 2]));
        assert_eq!(args["options"], json!({ "depth": 1 }));
        // A comma inside a string is kept.
        assert_eq!(args["tags"], json!(["a,]"]));
        assert!(repairs.iter().all(|r| r.what.contains("trailing comma dropped")));
        assert_eq!(strip_trailing_commas("{\"a\":[1,2,],}"), "{\"a\":[1,2]}");
    }

    #[test]
    fn a_single_scalar_is_wrapped_when_an_array_is_wanted() {
        let (args, repairs) = fixed(json!({ "name": "n", "tags": "solo", "sizes": "4" }));
        assert_eq!(args["tags"], json!(["solo"]));
        // Wrapped, then the item itself repaired.
        assert_eq!(args["sizes"], json!([4]));
        let mut paths: Vec<&str> = repairs.iter().map(|r| r.path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["sizes", "sizes[0]", "tags"]);
        // Arrays of objects are not wrapped from a scalar.
        let (args, _) = fixed(json!({ "name": "n", "items": "box" }));
        assert_eq!(args["items"], json!("box"));
    }

    #[test]
    fn places_in_pairs_or_as_text_become_one_list_of_numbers() {
        let pairs = json!({ "name": "n", "sizes": [[1, 2], ["3", 4]], "tags": [["a"], ["b"]] });
        let (args, repairs) = fixed(pairs);
        assert_eq!(args["sizes"], json!([1, 2, 3, 4]));
        assert_eq!(args["tags"], json!(["a", "b"]));
        assert!(repairs.iter().any(|r| r.what.starts_with("lists in a list")));
        for text in ["1, 2,3", "1 2 3", "1;2; 3"] {
            assert_eq!(fixed(json!({ "name": "n", "sizes": text })).0["sizes"], json!([1, 2, 3]));
        }
        // Words stay words, and a list of objects stays as it is.
        assert_eq!(fixed(json!({ "name": "n", "tags": "1, 2" })).0["tags"], json!(["1, 2"]));
        let (args, _) = fixed(json!({ "name": "n", "items": [[{ "kind": "box" }]] }));
        assert_eq!(args["items"], json!([[{ "kind": "box" }]]));
        // A mix is not guessed at.
        let (args, _) = fixed(json!({ "name": "n", "sizes": [[1, 2], 3] }));
        assert!(!validate(&schema(), &args).is_empty());
    }

    #[test]
    fn enums_match_case_insensitively_and_get_the_exact_spelling() {
        let (args, repairs) = fixed(json!({ "name": "n", "mode": "  fast " }));
        assert_eq!(args["mode"], json!("Fast"));
        assert_eq!(repairs[0].path, "mode");
        assert!(repairs[0].what.starts_with("enum spelling"));
        let (args, _) = fixed(json!({ "name": "n", "mode": "SLOW" }));
        assert_eq!(args["mode"], json!("slow"));
    }

    #[test]
    fn nested_properties_and_array_items_are_repaired_with_their_paths() {
        let (args, repairs) = fixed(json!({
            "name": "n",
            "options": { "depth": "3", "fine": "no" },
            "items": [
                { "kind": "box", "size": "1.5" },
                "{\"kind\": \"SPHERE\", \"size\": 2,}"
            ]
        }));
        assert_eq!(args["options"], json!({ "depth": 3, "fine": false }));
        assert_eq!(args["items"][0]["size"], json!(1.5));
        assert_eq!(args["items"][1], json!({ "kind": "sphere", "size": 2 }));
        let mut paths: Vec<&str> = repairs.iter().map(|r| r.path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(
            paths,
            ["items[0].size", "items[1]", "items[1].kind", "options.depth", "options.fine"]
        );
        assert!(validate(&schema(), &args).is_empty());
    }

    #[test]
    fn whole_arguments_given_as_a_json_string_are_parsed() {
        let mut args = json!("{\"name\": \"n\", \"count\": \"2\",}");
        let repairs = repair(&schema(), &mut args);
        assert_eq!(args, json!({ "name": "n", "count": 2 }));
        assert_eq!(repairs[0].path, "(arguments)");
    }

    #[test]
    fn errors_name_the_field_the_expected_type_and_the_allowed_values() {
        let err = prepare(
            "make",
            &schema(),
            json!({
                "count": "many",
                "mode": "medium",
                "items": [{ "kind": "box" }, { "kind": "cone" }, { "size": 1 }]
            }),
        )
        .unwrap_err();
        assert!(err.starts_with("Invalid arguments for make: "), "{err}");
        assert!(err.contains("`count`: expected integer, got string \"many\""), "{err}");
        assert!(
            err.contains("`mode`: \"medium\" is not allowed; allowed values: \"Fast\", \"slow\""),
            "{err}"
        );
        assert!(
            err.contains(
                "`items[1].kind`: \"cone\" is not allowed; allowed values: \"box\", \"sphere\""
            ),
            "{err}"
        );
        assert!(err.contains("`items[2].kind`: required field is missing"), "{err}");
        assert!(err.contains("`name`: required field is missing"), "{err}");
        let err = prepare("make", &schema(), json!({ "name": "n", "loud": "maybe" })).unwrap_err();
        assert!(err.contains("`loud`: expected boolean, got string \"maybe\""), "{err}");
        let err = prepare("make", &schema(), json!(5)).unwrap_err();
        assert!(err.contains("`(arguments)`: expected object, got number 5"), "{err}");
    }

    #[test]
    fn undeclared_fields_nulls_and_combinators_are_not_checked() {
        let args = json!({ "name": "n", "extra": [1, { "x": "y" }], "count": null });
        assert_eq!(prepare("make", &schema(), args.clone()), Ok(args));
        let loose = json!({ "type": "object", "properties": {
            "either": { "anyOf": [{ "type": "string" }, { "type": "integer" }] },
            "free": {}
        } });
        let args = json!({ "either": [true], "free": "5" });
        assert_eq!(prepare("t", &loose, args.clone()), Ok(args));
    }

    #[test]
    fn repairs_are_logged_in_one_line_per_call() {
        let (_, repairs) = fixed(json!({ "name": "n", "count": "5", "loud": "true" }));
        let line = log_line("make", &repairs).unwrap();
        assert_eq!(
            line,
            "bhippi-mcp: repaired arguments of make: count: string to integer: \"5\" → 5; \
             loud: string to boolean: \"true\" → true"
        );
        assert_eq!(log_line("make", &[]), None);
    }
}
