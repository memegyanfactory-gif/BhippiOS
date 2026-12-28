//! What a tool takes. One table per tool makes both the schema every
//! provider reads and the check of what an agent sent, so the two agree.

use bhippi_geom::command::did_you_mean;
use serde_json::{Map, Value, json};

use crate::{Answer, Place, Problem};

/// One plain type for each, so every provider's schema reader takes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    Number,
    Whole,
    Flag,
    Numbers,
    Texts,
    /// One of these words.
    Word(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub must: bool,
    pub about: &'static str,
}

pub const fn must(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, must: true, about }
}
pub const fn may(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, must: false, about }
}

pub struct Tool {
    pub name: &'static str,
    /// Tools an agent uses together: pictures, film or sound; empty for none.
    pub family: &'static str,
    pub about: &'static str,
    pub params: &'static [Param],
    pub run: fn(&Args, &Place) -> Result<Answer, Problem>,
}

impl Kind {
    fn schema(self) -> Value {
        match self {
            Kind::Text => json!({ "type": "string" }),
            Kind::Number => json!({ "type": "number" }),
            Kind::Whole => json!({ "type": "integer" }),
            Kind::Flag => json!({ "type": "boolean" }),
            Kind::Numbers => json!({ "type": "array", "items": { "type": "number" } }),
            Kind::Texts => json!({ "type": "array", "items": { "type": "string" } }),
            Kind::Word(words) => json!({ "type": "string", "enum": words }),
        }
    }

    fn written(self) -> String {
        match self {
            Kind::Text => "text".into(),
            Kind::Number => "a number".into(),
            Kind::Whole => "a whole number".into(),
            Kind::Flag => "true or false".into(),
            Kind::Numbers => "a list of numbers, such as [10, 20]".into(),
            Kind::Texts => "a list of texts".into(),
            Kind::Word(words) => format!("one of: {}", words.join(", ")),
        }
    }

    fn fits(self, v: &Value) -> bool {
        let number = |v: &Value| v.as_f64().is_some_and(f64::is_finite);
        match self {
            Kind::Text => v.is_string(),
            Kind::Number => number(v),
            Kind::Whole => v.as_f64().is_some_and(|n| n.fract() == 0.0 && n.abs() < 1e12),
            Kind::Flag => v.is_boolean(),
            Kind::Numbers => v.as_array().is_some_and(|a| a.iter().all(number)),
            Kind::Texts => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
            Kind::Word(words) => v.as_str().is_some_and(|w| words.contains(&w)),
        }
    }

    /// What was surely meant: some models send numbers as text, or a single
    /// thing where a list is asked.
    fn meant(self, v: &Value) -> Option<Value> {
        let number = |s: &str| s.trim().parse::<f64>().ok().map(Value::from);
        match (self, v) {
            (Kind::Number | Kind::Whole, Value::String(s)) => number(s),
            (Kind::Flag, Value::String(s)) => s.parse::<bool>().ok().map(Value::from),
            (Kind::Texts, Value::String(s)) => Some(json!([s])),
            (Kind::Numbers, Value::String(s)) => {
                let s = s.trim().trim_start_matches('[').trim_end_matches(']');
                let all = s.split([',', ' ']).filter(|p| !p.is_empty()).map(number);
                all.collect::<Option<Vec<_>>>().filter(|l| !l.is_empty()).map(Value::from)
            }
            // [[1, 2], [3, 4]] for [1, 2, 3, 4].
            (Kind::Numbers, Value::Array(a)) if a.iter().all(Value::is_array) => {
                Some(a.iter().filter_map(Value::as_array).flatten().cloned().collect())
            }
            (Kind::Word(words), Value::String(s)) => {
                let plain = |s: &str| s.to_lowercase().replace([' ', '-'], "_");
                words.iter().find(|w| **w == plain(s)).map(|w| Value::from(*w))
            }
            _ => None,
        }
    }
}

impl Tool {
    pub fn schema(&self) -> Value {
        let mut props = Map::new();
        for p in self.params {
            let mut one = p.kind.schema();
            one["description"] = p.about.into();
            props.insert(p.name.into(), one);
        }
        let need: Vec<&str> = self.params.iter().filter(|p| p.must).map(|p| p.name).collect();
        json!({ "type": "object", "properties": props, "required": need })
    }
}

/// What an agent sent, checked: every name is known and every kind fits.
pub struct Args {
    tool: &'static str,
    values: Map<String, Value>,
}

impl Args {
    pub fn read(tool: &Tool, sent: &Value) -> Result<Self, Problem> {
        let none = Map::new();
        let sent = match sent {
            Value::Null => &none,
            Value::Object(o) => o,
            _ => {
                return Err(Problem::new(
                    "bad_arguments",
                    format!("`{}` takes named values.", tool.name),
                    "Send an object such as {\"file\": \"picture.png\"}.",
                ));
            }
        };
        let mut values = Map::new();
        for (name, v) in sent.iter().filter(|(_, v)| !v.is_null()) {
            let Some(p) = tool.params.iter().find(|p| p.name == name) else {
                let names: Vec<&str> = tool.params.iter().map(|p| p.name).collect();
                let close = did_you_mean(name, names.iter().copied());
                let fix = match close.first() {
                    Some(c) => format!("Did you mean `{c}`? It takes: {}.", names.join(", ")),
                    None => format!("It takes: {}.", names.join(", ")),
                };
                return Err(Problem::new(
                    "unknown_name",
                    format!("`{}` has no `{name}`.", tool.name),
                    fix,
                ));
            };
            let v = if p.kind.fits(v) { Some(v.clone()) } else { p.kind.meant(v) };
            let Some(v) = v.filter(|v| p.kind.fits(v)) else {
                return Err(Problem::new(
                    "wrong_kind",
                    format!("`{name}` must be {}.", p.kind.written()),
                    format!("{}.", p.about.trim_end_matches('.')),
                ));
            };
            values.insert(name.clone(), v);
        }
        if let Some(p) = tool.params.iter().find(|p| p.must && !values.contains_key(p.name)) {
            return Err(Problem::new(
                "missing",
                format!("`{}` needs `{}`.", tool.name, p.name),
                format!("{}: {}.", p.name, p.about.trim_end_matches('.')),
            ));
        }
        Ok(Self { tool: tool.name, values })
    }

    pub fn has(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }
    pub fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name)?.as_str().filter(|s| !s.trim().is_empty())
    }
    pub fn texts(&self, name: &str) -> Vec<&str> {
        let all = self.values.get(name).and_then(Value::as_array);
        all.into_iter().flatten().filter_map(Value::as_str).collect()
    }
    pub fn number(&self, name: &str) -> Option<f64> {
        self.values.get(name)?.as_f64()
    }
    pub fn flag(&self, name: &str) -> bool {
        self.values.get(name).and_then(Value::as_bool).unwrap_or(false)
    }
    pub fn numbers(&self, name: &str) -> Vec<f64> {
        let all = self.values.get(name).and_then(Value::as_array);
        all.into_iter().flatten().filter_map(Value::as_f64).collect()
    }

    pub fn wrong(&self, name: &str, message: impl std::fmt::Display, fix: &str) -> Problem {
        Problem::new("bad_value", format!("{}.{name}: {message}", self.tool), fix)
    }

    /// A number between two others; `or` when it is not given.
    pub fn within(&self, name: &str, lo: f64, hi: f64, or: f64) -> Result<f64, Problem> {
        let v = self.number(name).unwrap_or(or);
        if (lo..=hi).contains(&v) {
            return Ok(v);
        }
        let fix = format!("Give a number from {lo} to {hi}.");
        Err(self.wrong(name, format!("{v} is out of range."), &fix))
    }
    pub fn whole(&self, name: &str, lo: usize, hi: usize, or: usize) -> Result<usize, Problem> {
        self.within(name, lo as f64, hi as f64, or as f64).map(|v| v as usize)
    }

    /// `[x, y, x, y, …]`.
    pub fn points(&self, name: &str) -> Result<Vec<[f64; 2]>, Problem> {
        let all = self.numbers(name);
        let (pairs, rest) = all.as_chunks::<2>();
        if !rest.is_empty() {
            let m = format!("{} numbers do not make pairs.", all.len());
            return Err(self.wrong(name, m, "Give [x, y, x, y, …]."));
        }
        Ok(pairs.to_vec())
    }

    /// `[left, top, width, height]`, cut to a picture of this size.
    pub fn area(&self, name: &str, size: [usize; 2]) -> Result<Option<[f64; 4]>, Problem> {
        let all = self.numbers(name);
        if all.is_empty() {
            return Ok(None);
        }
        let fix = "Give [left, top, width, height] in the picture's own pixels.";
        let [x, y, w, h] = all[..] else {
            return Err(self.wrong(name, "It needs four numbers.", fix));
        };
        let (x0, y0) = (x.floor().max(0.0), y.floor().max(0.0));
        let x1 = (x + w).ceil().min(size[0] as f64);
        let y1 = (y + h).ceil().min(size[1] as f64);
        if w <= 0.0 || h <= 0.0 || x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            let m = format!("Nothing of the picture ({} by {}) lies there.", size[0], size[1]);
            return Err(self.wrong(name, m, fix));
        }
        Ok(Some([x0, y0, x1 - x0, y1 - y0]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Tool = Tool {
        name: "t",
        family: "",
        about: "",
        params: &[
            must("file", Kind::Text, "A picture"),
            may("points", Kind::Numbers, "Places [x, y, …]"),
            may("view", Kind::Word(&["plain", "black_white"]), "How it is shown"),
            may("size", Kind::Number, "Longest side"),
            may("names", Kind::Texts, "Names"),
        ],
        run: |_, _| Ok(Answer::default()),
    };

    #[test]
    fn wrong_values_are_named_and_close_ones_are_taken() {
        let read = |v: Value| Args::read(&T, &v);
        let a = read(json!({
            "file": "a.png", "points": [[1, 2], [3, 4]], "view": "Black-White", "size": "640",
            "names": "one",
        }))
        .unwrap();
        assert_eq!(a.points("points").unwrap(), [[1.0, 2.0], [3.0, 4.0]]);
        assert_eq!((a.text("view"), a.number("size")), (Some("black_white"), Some(640.0)));
        assert_eq!(a.texts("names"), ["one"]);
        for (v, code, says) in [
            (json!({}), "missing", "`t` needs `file`"),
            (json!({ "file": "a", "veiw": "plain" }), "unknown_name", "Did you mean `view`?"),
            (json!({ "file": "a", "view": "red" }), "wrong_kind", "plain, black_white"),
            (json!({ "file": 3 }), "wrong_kind", "must be text"),
            (json!([1]), "bad_arguments", "named values"),
        ] {
            let e = read(v).err().unwrap();
            assert!(e.code == code && e.to_string().contains(says), "{e:?}");
        }
        assert_eq!(T.schema()["required"], json!(["file"]));
        let odd = read(json!({ "file": "a", "points": [1, 2, 3] })).unwrap();
        assert_eq!(odd.points("points").unwrap_err().code, "bad_value");
    }

    #[test]
    fn areas_are_cut_to_the_picture() {
        const AREA: &[Param] = &[may("area", Kind::Numbers, "")];
        let area = |v: Value| {
            let t = Tool { params: AREA, ..T };
            Args::read(&t, &json!({ "area": v })).unwrap().area("area", [100, 50])
        };
        assert_eq!(area(json!([90, -5, 40, 20])), Ok(Some([90.0, 0.0, 10.0, 15.0])));
        assert_eq!(area(json!([1.5, 1.5, 2, 2])), Ok(Some([1.0, 1.0, 3.0, 3.0])));
        assert!(area(json!([200, 0, 9, 9])).is_err());
        assert!(area(json!([1, 2, 3])).is_err());
    }
}
