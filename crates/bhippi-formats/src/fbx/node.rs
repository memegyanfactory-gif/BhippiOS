//! The FBX node tree both file kinds parse into: a node has a name, a list
//! of property values and child nodes.

/// Text from the file as a `String`, keeping invalid UTF-8 distinct: each
/// byte that is not part of a valid sequence becomes the private-use
/// character U+F700 + byte, so two different damaged names stay different
/// (a plain lossy decode would make both "�").
pub fn decode_text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (good, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap_or_default());
                let n = e.error_len().unwrap_or(bad.len()).max(1);
                for &b in &bad[..n.min(bad.len())] {
                    out.push(char::from_u32(0xF700 + u32::from(b)).unwrap_or('\u{FFFD}'));
                }
                rest = &bad[n.min(bad.len())..];
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Bytes(Vec<u8>),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Bools(Vec<bool>),
}

impl Value {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            Value::Float(v) => Some(*v as i64),
            Value::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(v) => Some(*v),
            Value::Int(v) => Some(*v as f64),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// A numeric array as floats (any array kind, or a single number).
    pub fn floats(&self) -> Vec<f64> {
        match self {
            Value::Floats(v) => v.clone(),
            Value::Ints(v) => v.iter().map(|&x| x as f64).collect(),
            Value::Float(v) => vec![*v],
            Value::Int(v) => vec![*v as f64],
            _ => Vec::new(),
        }
    }

    /// A numeric array as integers.
    pub fn ints(&self) -> Vec<i64> {
        match self {
            Value::Ints(v) => v.clone(),
            Value::Floats(v) => v.iter().map(|&x| x as i64).collect(),
            Value::Int(v) => vec![*v],
            Value::Float(v) => vec![*v as i64],
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub values: Vec<Value>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The first value of child `name`.
    pub fn child_value(&self, name: &str) -> Option<&Value> {
        self.child(name).and_then(|c| c.values.first())
    }

    /// All values of child `name` flattened to floats (an array value, or a
    /// list of numbers as in old ASCII files).
    pub fn child_floats(&self, name: &str) -> Vec<f64> {
        let Some(c) = self.child(name) else { return Vec::new() };
        if c.values.len() == 1 {
            c.values[0].floats()
        } else {
            c.values.iter().filter_map(Value::as_f64).collect()
        }
    }

    pub fn child_ints(&self, name: &str) -> Vec<i64> {
        let Some(c) = self.child(name) else { return Vec::new() };
        if c.values.len() == 1 {
            c.values[0].ints()
        } else {
            c.values.iter().filter_map(Value::as_i64).collect()
        }
    }

    pub fn child_str(&self, name: &str) -> Option<&str> {
        self.child_value(name).and_then(Value::as_str)
    }
}
