//! The text file's own reader and writer. Every value knows the line it
//! stands on, so a mistake in a file written by hand or by an agent is named
//! by its line. Reading forgives what people and models often write: a comma
//! too many, and notes after `//`. Fields keep their order.

use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

/// A value and its line, counted from 1.
#[derive(Debug, Clone)]
pub struct Node {
    pub line: usize,
    pub what: Json,
}

/// Where a value stands does not matter when two are compared.
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.what == other.what
    }
}

impl From<Json> for Node {
    fn from(what: Json) -> Self {
        Node { line: 0, what }
    }
}
impl From<f64> for Node {
    fn from(v: f64) -> Self {
        Json::Number(v).into()
    }
}
impl From<&str> for Node {
    fn from(v: &str) -> Self {
        Json::Text(v.into()).into()
    }
}
impl From<bool> for Node {
    fn from(v: bool) -> Self {
        Json::Bool(v).into()
    }
}

/// What is wrong in a text, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for Wrong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Line {}: {}", self.line, self.message)
    }
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match &self.what {
            Json::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match &self.what {
            Json::Text(t) => Some(t),
            _ => None,
        }
    }
    pub fn number(&self) -> Option<f64> {
        match self.what {
            Json::Number(n) => Some(n),
            _ => None,
        }
    }
    pub fn bool(&self) -> Option<bool> {
        match self.what {
            Json::Bool(b) => Some(b),
            _ => None,
        }
    }
    pub fn list(&self) -> Option<&[Node]> {
        match &self.what {
            Json::List(l) => Some(l),
            _ => None,
        }
    }
    pub fn map(&self) -> Option<&[(String, Node)]> {
        match &self.what {
            Json::Map(m) => Some(m),
            _ => None,
        }
    }
    /// On one line, with a little air: `{ "a": 1, "b": [1, 2] }`.
    pub fn write(&self) -> String {
        let mut out = String::new();
        write_into(&mut out, &self.what);
        out
    }
}

/// A number as short as it can be: `135`, `1.08`.
pub fn number(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if v == 0.0 { "0".into() } else { format!("{v}") }
}

pub fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_into(out: &mut String, v: &Json) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(n) => out.push_str(&number(*n)),
        Json::Text(t) => quote(out, t),
        Json::List(l) => {
            out.push('[');
            for (i, n) in l.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_into(out, &n.what);
            }
            out.push(']');
        }
        Json::Map(m) if m.is_empty() => out.push_str("{}"),
        Json::Map(m) => {
            out.push_str("{ ");
            for (i, (k, n)) in m.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                quote(out, k);
                out.push_str(": ");
                write_into(out, &n.what);
            }
            out.push_str(" }");
        }
    }
}

/// How deep brackets may stand in one another.
const DEEP: usize = 64;

pub fn read(text: &str) -> Result<Node, Wrong> {
    let mut r = Reader { bytes: text.as_bytes(), text, at: 0, line: 1 };
    r.space();
    let node = r.value(0)?;
    r.space();
    if r.at < r.bytes.len() {
        return Err(r.wrong("There is something after the end of the file's last bracket"));
    }
    Ok(node)
}

fn open(line: usize, message: &str) -> Wrong {
    Wrong { line, message: message.into() }
}

struct Reader<'a> {
    bytes: &'a [u8],
    text: &'a str,
    at: usize,
    line: usize,
}

impl Reader<'_> {
    fn wrong(&self, message: impl Into<String>) -> Wrong {
        Wrong { line: self.line, message: message.into() }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// Goes past spaces, line ends and notes after `//`.
    fn space(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b'\n' => {
                    self.line += 1;
                    self.at += 1;
                }
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'/' if self.bytes.get(self.at + 1) == Some(&b'/') => {
                    while self.peek().is_some_and(|b| b != b'\n') {
                        self.at += 1;
                    }
                }
                // A mark some editors put at the start of a file.
                0xEF if self.at == 0 && self.bytes.starts_with(&[0xEF, 0xBB, 0xBF]) => self.at = 3,
                _ => return,
            }
        }
    }

    fn value(&mut self, deep: usize) -> Result<Node, Wrong> {
        if deep > DEEP {
            return Err(self.wrong("Too many brackets inside one another"));
        }
        let line = self.line;
        let what = match self.peek() {
            None => return Err(self.wrong("The file stops in the middle")),
            Some(b'{') => self.map(deep)?,
            Some(b'[') => self.list(deep)?,
            Some(b'"') => Json::Text(self.string()?),
            Some(b'-' | b'0'..=b'9' | b'.' | b'+') => {
                let start = self.at;
                while self
                    .peek()
                    .is_some_and(|b| matches!(b, b'0'..=b'9' | b'.' | b'-' | b'+' | b'e' | b'E'))
                {
                    self.at += 1;
                }
                let t = &self.text[start..self.at];
                match t.parse::<f64>() {
                    Ok(n) if n.is_finite() => Json::Number(n),
                    _ => return Err(self.wrong(format!("`{t}` is not a number"))),
                }
            }
            Some(b) if b.is_ascii_alphabetic() => {
                let start = self.at;
                while self.peek().is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    self.at += 1;
                }
                match &self.text[start..self.at] {
                    "true" => Json::Bool(true),
                    "false" => Json::Bool(false),
                    "null" => Json::Null,
                    word => {
                        return Err(
                            self.wrong(format!("`{word}` needs quotes round it: \"{word}\""))
                        );
                    }
                }
            }
            Some(_) => {
                let c = self.text[self.at..].chars().next().unwrap_or(' ');
                return Err(self.wrong(format!("`{c}` is not expected here")));
            }
        };
        Ok(Node { line, what })
    }

    fn list(&mut self, deep: usize) -> Result<Json, Wrong> {
        let from = self.line;
        self.at += 1;
        let mut out = Vec::new();
        loop {
            self.space();
            match self.peek() {
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::List(out));
                }
                None | Some(b'}') => return Err(open(from, "This [ has no ]")),
                _ => {}
            }
            out.push(self.value(deep + 1)?);
            let line = self.line;
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {}
                None | Some(b'}') => return Err(open(from, "This [ has no ]")),
                Some(_) => return Err(self.between(line)),
            }
        }
    }

    fn map(&mut self, deep: usize) -> Result<Json, Wrong> {
        let from = self.line;
        self.at += 1;
        let mut out: Vec<(String, Node)> = Vec::new();
        loop {
            self.space();
            match self.peek() {
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Map(out));
                }
                None | Some(b'{' | b']') => return Err(open(from, "This { has no }")),
                Some(b'"') => {}
                Some(_) => return Err(self.wrong("A name in \"quotes\" is expected here")),
            }
            let line = self.line;
            let key = self.string()?;
            self.space();
            if self.peek() != Some(b':') {
                return Err(self.wrong(format!("A : is missing after \"{key}\"")));
            }
            self.at += 1;
            self.space();
            let value = self.value(deep + 1)?;
            if out.iter().any(|(k, _)| *k == key) {
                return Err(Wrong { line, message: format!("\"{key}\" is there twice") });
            }
            out.push((key, value));
            let line = self.line;
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {}
                None | Some(b'{' | b']') => return Err(open(from, "This { has no }")),
                Some(_) => return Err(self.between(line)),
            }
        }
    }

    /// Neither a comma nor the end stands behind a value, which ended on
    /// `line`.
    fn between(&self, line: usize) -> Wrong {
        let rest = &self.text[self.at..];
        let first = rest.chars().next().unwrap_or(' ');
        let begins = matches!(first, '"' | '{' | '[' | '-' | '0'..='9');
        if begins && self.line > line {
            return open(line, "A comma is missing at the end");
        }
        let many = match first {
            '"' => rest[1..].find(['"', '\n']).map_or(rest.len(), |n| n + 2),
            c => {
                let word = |c: char| !(c.is_alphanumeric() || c == '_');
                rest.find(word).unwrap_or(rest.len()).max(c.len_utf8())
            }
        };
        let word: String = rest[..many.min(rest.len())].trim_end().chars().take(24).collect();
        self.wrong(match begins {
            true => format!("A comma is missing before {word}"),
            false => format!("`{word}` is not expected here"),
        })
    }

    fn string(&mut self) -> Result<String, Wrong> {
        let from = self.line;
        let open = || Wrong { line: from, message: "This quote is not closed".into() };
        self.at += 1;
        let mut out = String::new();
        loop {
            let start = self.at;
            while self.peek().is_some_and(|b| b != b'"' && b != b'\\' && b != b'\n') {
                self.at += 1;
            }
            out.push_str(&self.text[start..self.at]);
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    let c = self.bytes.get(self.at + 1).copied().ok_or_else(open)?;
                    self.at += 2;
                    match c {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'"' | b'\\' | b'/' => out.push(c as char),
                        b'u' => out.push(self.unicode()?),
                        _ => {
                            return Err(
                                self.wrong("A \\ in a text is followed by one of \" \\ / n r t u")
                            );
                        }
                    }
                }
                _ => return Err(open()),
            }
        }
    }

    fn hex(&mut self) -> Option<u32> {
        let t = self.text.get(self.at..self.at + 4)?;
        let v = u32::from_str_radix(t, 16).ok()?;
        self.at += 4;
        Some(v)
    }

    fn unicode(&mut self) -> Result<char, Wrong> {
        let bad = |r: &Self| r.wrong("\\u needs four letters or digits, such as \\u00e9");
        let a = self.hex().ok_or_else(|| bad(self))?;
        let code = if (0xD800..0xDC00).contains(&a) {
            if self.bytes.get(self.at..self.at + 2) != Some(b"\\u") {
                return Err(bad(self));
            }
            self.at += 2;
            let b = self.hex().ok_or_else(|| bad(self))?;
            if !(0xDC00..0xE000).contains(&b) {
                return Err(bad(self));
            }
            0x10000 + ((a - 0xD800) << 10) + (b - 0xDC00)
        } else {
            a
        };
        char::from_u32(code).ok_or_else(|| bad(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let text = r#"{ "a": 1, "b": [1.5, true, null, "x\"\\\n\u00e9😀"], "c": { "d": {} } }"#;
        let n = read(text).unwrap();
        let again = read(&n.write()).unwrap();
        assert_eq!(n, again);
        assert_eq!(n.get("b").unwrap().list().unwrap()[3].text(), Some("x\"\\\né😀"));
        assert_eq!(read("\"\\ud83d\\ude00\"").unwrap().text(), Some("😀"));
    }

    #[test]
    fn forgives_commas_and_notes_and_names_the_line() {
        let n = read("{ // a note\n \"a\": [1, 2,],\n}").unwrap();
        assert_eq!(n.get("a").unwrap().list().unwrap().len(), 2);
        assert_eq!(n.get("a").unwrap().line, 2);
        for (text, line, part) in [
            // The line that has to be mended, not the one where it is noticed.
            ("{\n \"a\": 1\n \"b\": 2 }", 2, "A comma is missing at the end"),
            ("[\n { \"a\": 1 }\n { \"b\": 2 } ]", 2, "A comma is missing at the end"),
            ("{ \"a\": 1 \"fade_in\": 2 }", 1, "A comma is missing before \"fade_in\""),
            ("{ \"a\": [1 {}] }", 1, "A comma is missing before {"),
            ("{ \"a\": [1 12] }", 1, "A comma is missing before 12"),
            ("{ \"a\": 0.49x, }", 1, "`x` is not expected here"),
            ("{ \"a\": 1 \u{e9}t\u{e9} }", 1, "`\u{e9}t\u{e9}` is not expected here"),
            ("{ \"a\": 1 \"b", 1, "A comma is missing before \"b"),
            ("[\n { \"a\": 1,\n { \"b\": 2 }\n]", 2, "This { has no }"),
            ("[\n { \"a\": 1\n]", 2, "This { has no }"),
            ("{ \"a\": [\n 1, 2 }", 1, "This [ has no ]"),
            ("{ \"a\": [1, 2, }", 1, "This [ has no ]"),
            ("{\n \"a\": ember }", 2, "quotes"),
            ("{\n\n \"a\": [1, 2", 3, "no ]"),
            ("{ \"a\": 1,\n \"a\": 2 }", 2, "twice"),
            ("{ \"a\": \"x\n y\" }", 1, "not closed"),
            ("", 1, "stops"),
            ("{} {}", 1, "after the end"),
            ("{ \"a\": 1.2.3 }", 1, "not a number"),
        ] {
            let e = read(text).unwrap_err();
            assert_eq!(e.line, line, "{text}: {e}");
            assert!(e.message.contains(part), "{text}: {e}");
        }
        assert!(read(&"[".repeat(5000)).is_err());
    }
}
