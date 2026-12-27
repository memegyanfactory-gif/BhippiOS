//! Command lines, read and checked: `name key=value key="with spaces"`.
//! Several stand on lines of their own or are parted by `;`. A setting a
//! command does not know is refused and named; none is ever ignored.

use bhippi_geom::CommandError;

use crate::json::{Json, Node};

/// A value as it was written.
#[derive(Debug, Clone, PartialEq)]
pub enum Raw {
    /// `4.5`, `lake`, `1+0.02*n`, `on:word("fire")`
    Word(String),
    /// In quotes.
    Text(String),
    List(Vec<Raw>),
    Map(Vec<(String, Raw)>),
}

impl Raw {
    /// As one text: `[a, b]` is `a, b`.
    pub fn text(&self) -> String {
        match self {
            Raw::Word(t) | Raw::Text(t) => t.clone(),
            Raw::List(l) => l.iter().map(Raw::text).collect::<Vec<_>>().join(", "),
            Raw::Map(m) => {
                m.iter().map(|(k, v)| format!("{k}: {}", v.text())).collect::<Vec<_>>().join(", ")
            }
        }
    }

    /// As it would stand in the file.
    pub fn node(&self) -> Node {
        match self {
            Raw::Word(t) => match t.as_str() {
                "true" => true.into(),
                "false" => false.into(),
                t => t.parse::<f64>().map_or_else(|_| t.into(), Node::from),
            },
            Raw::Text(t) => t.as_str().into(),
            Raw::List(l) => Json::List(l.iter().map(Raw::node).collect()).into(),
            Raw::Map(m) => Json::Map(m.iter().map(|(k, v)| (k.clone(), v.node())).collect()).into(),
        }
    }

    /// The parts of a list, written `[a, b]` or `a,b`. A text in quotes is one part.
    pub fn parts(&self) -> Vec<String> {
        match self {
            Raw::List(l) => l.iter().map(Raw::text).collect(),
            Raw::Text(t) if !t.contains(',') => vec![t.clone()],
            Raw::Word(t) | Raw::Text(t) => split_commas(t),
            Raw::Map(_) => vec![self.text()],
        }
    }
}

/// Parts between commas that stand outside brackets and quotes.
pub fn split_commas(t: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let (mut deep, mut quote) = (0i32, false);
    for c in t.chars() {
        match c {
            '"' => quote = !quote,
            '(' | '[' if !quote => deep += 1,
            ')' | ']' if !quote => deep -= 1,
            ',' if deep <= 0 && !quote => {
                out.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// One command as it was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Counted from 1.
    pub number: usize,
    pub name: String,
    /// Values without a name, in order.
    pub bare: Vec<Raw>,
    pub set: Vec<(String, Raw)>,
    /// The command itself, for the history.
    pub text: String,
}

pub(crate) fn error(
    code: &'static str,
    location: impl Into<String>,
    message: impl Into<String>,
    fix: impl Into<String>,
) -> CommandError {
    CommandError {
        code,
        location: location.into(),
        message: message.into(),
        did_you_mean: Vec::new(),
        fix: fix.into(),
    }
}

/// The longest list that is read. Code clips come as files, so this is plenty.
const LONGEST: usize = 2_000_000;

/// Every command of a list. Empty lines and lines starting with `#` or `//` are left out.
pub fn read_lines(text: &str) -> Result<Vec<Line>, CommandError> {
    if text.len() > LONGEST {
        return Err(error(
            "too_long",
            "the list",
            "These commands are longer than 2 MB.",
            "Send them in parts.",
        ));
    }
    let mut r = Reader { text, at: 0, line: 1 };
    let mut out = Vec::new();
    loop {
        r.between();
        if r.at >= text.len() {
            return Ok(out);
        }
        out.push(r.command()?);
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn step(&mut self) -> Option<char> {
        let c = self.peek()?;
        if c == '\n' {
            self.line += 1;
        }
        self.at += c.len_utf8();
        Some(c)
    }

    fn bad(&self, message: impl Into<String>) -> CommandError {
        error(
            "bad_syntax",
            format!("line {}", self.line),
            message,
            "Write key=value pairs, such as clip_add source=lake at=0:12 length=4s; put quotes round texts with spaces.",
        )
    }

    /// To the start of the next command.
    fn between(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() || c == ';' {
                self.step();
            } else if c == '#' || self.rest().starts_with("//") {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.step();
                }
            } else {
                return;
            }
        }
    }

    /// Spaces inside a command; a `\` at the end of a line goes on in the next one.
    fn space(&mut self) {
        loop {
            match self.peek() {
                Some(' ' | '\t' | '\r') => {
                    self.step();
                }
                Some('\\')
                    if self.rest().starts_with("\\\n") || self.rest().starts_with("\\\r\n") =>
                {
                    while self.step().is_some_and(|c| c != '\n') {}
                }
                _ => return,
            }
        }
    }

    fn command(&mut self) -> Result<Line, CommandError> {
        let (from, number) = (self.at, self.line);
        let mut name = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_ascii_alphanumeric() || *c == '_') {
            name.push(c.to_ascii_lowercase());
            self.step();
        }
        if name.is_empty() {
            let c = self.peek().unwrap_or(' ');
            return Err(self.bad(format!("A command starts with its name, not with `{c}`.")));
        }
        let mut line =
            Line { number, name, bare: Vec::new(), set: Vec::new(), text: String::new() };
        loop {
            self.space();
            match self.peek() {
                None | Some('\n' | ';') => break,
                Some('#') if line.set.is_empty() && line.bare.is_empty() => break,
                _ => {}
            }
            if self.rest().starts_with("//") {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.step();
                }
                break;
            }
            let start = self.at;
            let mut key = String::new();
            while let Some(c) = self.peek().filter(|c| c.is_ascii_alphanumeric() || *c == '_') {
                key.push(c.to_ascii_lowercase());
                self.step();
            }
            let named = !key.is_empty()
                && key.starts_with(|c: char| c.is_ascii_alphabetic())
                && self.peek() == Some('=');
            if named {
                self.step();
                self.space();
                if matches!(self.peek(), None | Some('\n' | ';')) {
                    return Err(self.bad(format!("`{key}=` has no value.")));
                }
                let v = self.value(false)?;
                if line.set.iter().any(|(k, _)| *k == key) {
                    return Err(self.bad(format!("`{key}` is there twice.")));
                }
                line.set.push((key, v));
            } else {
                self.at = start;
                let v = self.value(false)?;
                line.bare.push(v);
            }
        }
        line.text = self.text[from..self.at].trim().to_string();
        Ok(line)
    }

    fn value(&mut self, inside: bool) -> Result<Raw, CommandError> {
        match self.peek() {
            Some('"') if self.rest().starts_with("\"\"\"") => {
                self.at += 3;
                let Some(end) = self.rest().find("\"\"\"") else {
                    return Err(self.bad("The text that starts with \"\"\" has no end."));
                };
                let t = self.rest()[..end].to_string();
                self.line += t.matches('\n').count();
                self.at += end + 3;
                Ok(Raw::Text(t.trim_start_matches(['\r', '\n']).to_string()))
            }
            Some(q @ ('"' | '\'')) => self.quoted(q).map(Raw::Text),
            Some('[') => {
                self.step();
                let mut out = Vec::new();
                loop {
                    self.inner_space();
                    match self.peek() {
                        Some(']') => {
                            self.step();
                            return Ok(Raw::List(out));
                        }
                        None => return Err(self.bad("A [ has no ].")),
                        _ => out.push(self.value(true)?),
                    }
                }
            }
            Some('{') => {
                self.step();
                let mut out = Vec::new();
                loop {
                    self.inner_space();
                    match self.peek() {
                        Some('}') => {
                            self.step();
                            return Ok(Raw::Map(out));
                        }
                        None => return Err(self.bad("A { has no }.")),
                        _ => {}
                    }
                    let key = if matches!(self.peek(), Some('"' | '\'')) {
                        self.quoted('"')?
                    } else {
                        let mut k = String::new();
                        while let Some(c) = self.peek().filter(|c| c.is_alphanumeric() || *c == '_')
                        {
                            k.push(c);
                            self.step();
                        }
                        k
                    };
                    self.inner_space();
                    if key.is_empty() || !matches!(self.peek(), Some(':' | '=')) {
                        return Err(self.bad("Inside { } write name: value."));
                    }
                    self.step();
                    self.inner_space();
                    out.push((key, self.value(true)?));
                }
            }
            _ => self.word(inside).map(Raw::Word),
        }
    }

    fn inner_space(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace() || c == ',') {
            self.step();
        }
    }

    fn quoted(&mut self, q: char) -> Result<String, CommandError> {
        let from = self.line;
        self.step();
        let mut out = String::new();
        loop {
            match self.step() {
                None => {
                    self.line = from;
                    return Err(self.bad("A quote is not closed."));
                }
                Some(c) if c == q => return Ok(out),
                Some('\\') => match self.step() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(c @ ('"' | '\'' | '\\')) => out.push(c),
                    Some(c) => {
                        out.push('\\');
                        out.push(c);
                    }
                    None => {}
                },
                Some(c) => out.push(c),
            }
        }
    }

    /// A word up to the next space. Brackets keep spaces inside, and a sum
    /// may have spaces round its signs: `1 + 0.02*n`.
    fn word(&mut self, inside: bool) -> Result<String, CommandError> {
        let mut out = String::new();
        let mut deep = 0usize;
        while let Some(c) = self.peek() {
            if c == '"' {
                // Quotes inside a word: on:word("camp fire")
                let t = self.quoted('"')?;
                out.push('"');
                out.push_str(&t);
                out.push('"');
                continue;
            }
            let ends = match c {
                '\n' | ';' => deep == 0 || c == '\n',
                ',' | ']' | '}' if inside && deep == 0 => true,
                c if c.is_whitespace() => deep == 0,
                _ => false,
            };
            if ends {
                if (c == ' ' || c == '\t') && self.goes_on(&out) {
                    self.space();
                    continue;
                }
                break;
            }
            match c {
                '(' => deep += 1,
                ')' => deep = deep.saturating_sub(1),
                _ => {}
            }
            out.push(c);
            self.step();
        }
        if deep > 0 {
            return Err(self.bad(format!("A bracket is not closed in `{out}`.")));
        }
        if out.is_empty() {
            let c = self.peek().unwrap_or(' ');
            return Err(self.bad(format!("`{c}` is not expected here.")));
        }
        Ok(out)
    }

    /// Is the space here one inside a sum? The word ends with a sign, or a
    /// sign with a space after it comes next.
    fn goes_on(&self, word: &str) -> bool {
        let sign = |c: char| matches!(c, '+' | '*' | '/' | '-');
        let next = self.rest().trim_start_matches([' ', '\t']);
        let number =
            |w: &str| w.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '(' | '.' | '-'));
        if word.ends_with(sign) && word.len() > 1 {
            return !next.is_empty() && !next.starts_with('\n');
        }
        let mut c = next.chars();
        c.next().is_some_and(sign)
            && c.next().is_some_and(|c| c == ' ')
            && (number(word)
                || word.ends_with(')')
                || word.chars().all(|c| c.is_ascii_alphanumeric()))
    }
}

// ----- what a command takes -----

/// What a setting is, for the docs and for messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Time,
    Number,
    Count,
    Switch,
    Name,
    Text,
    Clips,
    Where,
    Layer,
    List,
    Comp,
    File,
}

impl Takes {
    pub fn written(self) -> &'static str {
        match self {
            Takes::Time => "a time: 4s, 12f, 0:20, 00:00:12:12, or a sum such as 1s+n*2s",
            Takes::Number => "a number, or a sum such as 1+0.02*n",
            Takes::Count => "a whole number",
            Takes::Switch => "true or false",
            Takes::Name => "a word from its list",
            Takes::Text => "text in \"quotes\"",
            Takes::Clips => "clips by ID or name: lake-1 or [lake-1, canoe-2]",
            Takes::Where => "a choice: \"track=titles and longer than 4s\"",
            Takes::Layer => "a layer: titles, \"titles 2\", picture",
            Takes::List => "a list [a, b, …]",
            Takes::Comp => "a comp by its name, or main",
            Takes::File => "a file of the project",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub takes: Takes,
    pub about: &'static str,
}

/// Which clip settings a command takes besides its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Also {
    Nothing,
    /// Every number and word of a clip, and every simple effect.
    Settings,
    /// Only numbers that can have keyframes, also those of simple effects.
    Numbers,
    /// Whatever its effect has; the command itself checks them.
    Knobs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    pub group: &'static str,
    pub about: &'static str,
    /// The first one may be written without its name (see also [`SECOND`]).
    pub params: &'static [Param],
    pub also: Also,
    /// Said in the history: "Moved".
    pub did: &'static str,
}

/// A command that is known, with settings that are all known.
#[derive(Debug, Clone)]
pub struct Args {
    pub spec: &'static Spec,
    pub line: Line,
}

/// What a second word without a name means: `speed_set lake 0.5`.
pub const SECOND: &[(&str, &str)] = &[
    ("clip_move", "to"),
    ("clip_replace", "source"),
    ("comp_rename", "to"),
    ("effect_add", "kind"),
    ("effect_remove", "kind"),
    ("effect_set", "kind"),
    ("marker_add", "name"),
    ("source_note", "notes"),
    ("speed_set", "speed"),
    ("title_add", "at"),
];

impl Spec {
    /// The settings that may be written without their name, in order.
    pub fn bare(&self) -> impl Iterator<Item = &'static str> + use<> {
        let second = SECOND.iter().find(|(c, _)| *c == self.name).map(|(_, s)| *s);
        self.params.first().map(|p| p.name).into_iter().chain(second)
    }
}

/// The names closest to a wrong one, each once.
pub(crate) fn near<'a>(word: &str, known: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut all: Vec<&str> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    all.extend(known.into_iter().filter(|k| seen.insert(*k)));
    bhippi_geom::command::did_you_mean(word, all)
}

/// Other words people and models use for a setting.
const ALIASES: &[(&str, &str)] = &[
    ("color", "colour"),
    ("start", "from"),
    ("duration", "length"),
    ("len", "length"),
    ("rotation", "turn"),
    ("rotate", "turn"),
    ("rot", "turn"),
    ("vol", "volume"),
    ("brightness", "light"),
    ("exposure", "light"),
    ("clips", "clip"),
    ("layer", "track"),
    ("vign", "vignette"),
    ("pixel", "pixelate"),
    ("hide", "hidden"),
    ("mute", "muted"),
    ("lock", "locked"),
];

/// The same, but only in one command.
const ALIASES_OF: &[(&str, &str, &str)] =
    &[("clip_move", "at", "to"), ("clip_copy", "at", "to"), ("marker_set", "to", "at")];

impl Args {
    pub fn check(
        line: Line,
        specs: impl Iterator<Item = &'static Spec> + Clone,
    ) -> Result<Self, CommandError> {
        let Some(spec) = specs.clone().find(|s| s.name == line.name) else {
            let mut e = error(
                "unknown_command",
                format!("line {}", line.number),
                format!("There is no command `{}`.", line.name),
                "video_docs `commands` lists them all.",
            );
            e.did_you_mean = near(&line.name, specs.map(|s| s.name));
            return Err(e);
        };
        let mut a = Args { spec, line };
        let known = |k: &str| {
            k == "in"
                || spec.params.iter().any(|p| p.name == k)
                || match spec.also {
                    Also::Nothing => false,
                    Also::Settings => {
                        crate::table::Prop::read(k).is_some()
                            || crate::table::Say::read(k).is_some()
                            || crate::table::effect(k).is_some()
                    }
                    Also::Numbers => {
                        crate::table::Prop::read(k).is_some() || crate::table::effect(k).is_some()
                    }
                    Also::Knobs => true,
                }
        };
        for i in 0..a.line.set.len() {
            let key = a.line.set[i].0.clone();
            if known(&key) {
                continue;
            }
            let of_this = ALIASES_OF.iter().filter(|(c, ..)| *c == spec.name).map(|a| (a.1, a.2));
            let right = of_this.chain(ALIASES.iter().copied()).find(|(k, r)| *k == key && known(r));
            if let Some((_, right)) = right {
                if a.line.set.iter().any(|(k, _)| k == right) {
                    return Err(a.wrong(
                        "twice",
                        &key,
                        format!("`{key}` and `{right}` are the same setting."),
                        "Keep one of them.",
                    ));
                }
                a.line.set[i].0 = right.to_string();
                continue;
            }
            let mut names: Vec<&str> = spec.params.iter().map(|p| p.name).collect();
            if spec.also != Also::Nothing {
                names.extend(crate::table::PROPS.iter().map(|p| p.name));
            }
            if spec.also == Also::Settings {
                names.extend(crate::table::SAYS.iter().map(|s| s.name));
            }
            if matches!(spec.also, Also::Settings | Also::Numbers) {
                names.extend(crate::table::EFFECTS.iter().map(|e| e.id));
            }
            let mut e = a.wrong(
                "unknown_setting",
                &key,
                format!("{} has no setting `{key}`.", spec.name),
                format!(
                    "It takes {}.",
                    if names.is_empty() { "none".into() } else { names.join(", ") }
                ),
            );
            e.did_you_mean = near(&key, names);
            return Err(e);
        }
        // Words without a name are the first setting, then the second one.
        let mut open = spec.bare();
        for v in std::mem::take(&mut a.line.bare) {
            // `where=` says which clips, so there is no word for one.
            let next = open.find(|k| !a.has(k) && !(*k == "clip" && a.has("where")));
            let Some(key) = next else {
                return Err(a.wrong(
                    "bad_syntax",
                    "",
                    format!("`{}` stands alone.", v.text()),
                    "Write name=value, and quotes round a text with spaces.",
                ));
            };
            a.line.set.push((key.to_string(), v));
        }
        Ok(a)
    }

    /// An error of this command, at one of its settings.
    pub fn wrong(
        &self,
        code: &'static str,
        key: &str,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> CommandError {
        let place = if key.is_empty() {
            format!("line {}: {}", self.line.number, self.spec.name)
        } else {
            format!("line {}: {} {key}", self.line.number, self.spec.name)
        };
        error(code, place, message, fix)
    }

    pub fn missing(&self, key: &str) -> CommandError {
        let about = self
            .spec
            .params
            .iter()
            .find(|p| p.name == key)
            .map_or_else(String::new, |p| format!("{} ({})", p.about, p.takes.written()));
        self.wrong("missing", key, format!("`{key}` is missing."), format!("{key}: {about}"))
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn get(&self, key: &str) -> Option<&Raw> {
        self.line.set.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn text(&self, key: &str) -> Option<String> {
        self.get(key).map(Raw::text)
    }

    pub fn need(&self, key: &str) -> Result<String, CommandError> {
        self.text(key).filter(|t| !t.trim().is_empty()).ok_or_else(|| self.missing(key))
    }

    pub fn list(&self, key: &str) -> Option<Vec<String>> {
        self.get(key).map(Raw::parts)
    }

    pub fn switch(&self, key: &str) -> Result<Option<bool>, CommandError> {
        let Some(t) = self.text(key) else { return Ok(None) };
        match t.to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Ok(Some(true)),
            "false" | "no" | "off" | "0" => Ok(Some(false)),
            _ => Err(self.wrong("bad_value", key, format!("`{t}` is neither true nor false."), "")),
        }
    }

    pub fn count(&self, key: &str, most: usize) -> Result<Option<usize>, CommandError> {
        let Some(t) = self.text(key) else { return Ok(None) };
        match t.trim().parse::<usize>() {
            Ok(n) if n >= 1 && n <= most => Ok(Some(n)),
            _ => Err(self.wrong(
                "bad_value",
                key,
                format!("`{t}` is not a whole number from 1 to {most}."),
                "",
            )),
        }
    }

    /// The settings that are none of the command's own: numbers, words, effects.
    pub fn rest(&self) -> impl Iterator<Item = (&str, &Raw)> {
        self.line
            .set
            .iter()
            .filter(|(k, _)| k != "in" && !self.spec.params.iter().any(|p| p.name == k))
            .map(|(k, v)| (k.as_str(), v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(t: &str) -> Line {
        read_lines(t).unwrap().remove(0)
    }

    #[test]
    fn lines_with_every_kind_of_value() {
        let l = one(
            "clip_add source=lake,canoe text=\"a \\\"b\\\"\\nc\" between=[lake, \"dusk camp\"] at=on:word(\"camp fire\") x=0.46*sqrt(n / count) where='track=titles and longer than 4s' values={text: \"HI\", n: 2} y=1 + 0.02*n",
        );
        assert_eq!(l.name, "clip_add");
        let get = |k: &str| l.set.iter().find(|(q, _)| q == k).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(get("source").parts(), ["lake", "canoe"]);
        assert_eq!(get("text"), Raw::Text("a \"b\"\nc".into()));
        assert_eq!(get("between").parts(), ["lake", "dusk camp"]);
        assert_eq!(get("at").text(), "on:word(\"camp fire\")");
        assert_eq!(get("x").text(), "0.46*sqrt(n / count)");
        assert_eq!(get("where").text(), "track=titles and longer than 4s");
        assert_eq!(
            get("values"),
            Raw::Map(vec![
                ("text".into(), Raw::Text("HI".into())),
                ("n".into(), Raw::Word("2".into()))
            ])
        );
        assert_eq!(get("y").text(), "1+0.02*n");
    }

    #[test]
    fn many_lines_notes_and_long_texts() {
        let l = read_lines(
            "# the cut\nclip_split 0:04; clip_remove lake-1 // gone\n\n  effect_write name=Rain code=\"\"\"\nknob a = 1;\nvec3 e() { }\n\"\"\" at=0\nmarker_add at=2s \\\n  name=x\n",
        )
        .unwrap();
        let names: Vec<(&str, usize)> = l.iter().map(|l| (l.name.as_str(), l.number)).collect();
        assert_eq!(
            names,
            [("clip_split", 2), ("clip_remove", 2), ("effect_write", 4), ("marker_add", 8)]
        );
        assert_eq!(l[0].bare, [Raw::Word("0:04".into())]);
        assert_eq!(l[2].set[1].1.text(), "knob a = 1;\nvec3 e() { }\n");
        assert_eq!(l[3].set.len(), 2);
        assert_eq!(l[1].text, "clip_remove lake-1 // gone");
    }

    #[test]
    fn a_minus_after_a_space_is_a_new_value() {
        let l = one("sound_duck by=-9 under=voice");
        assert_eq!(l.set[0].1.text(), "-9");
        assert_eq!(l.set[1].1.text(), "voice");
        let l = one("clip_move lake by=-12f");
        assert_eq!((l.bare.len(), l.set[0].1.text()), (1, "-12f".to_string()));
    }

    #[test]
    fn says_what_is_not_closed() {
        for (t, line, part) in [
            ("a x=\"b", 1, "quote is not closed"),
            ("a\nb x=[1, 2", 2, "[ has no ]"),
            ("a x=sin(2", 1, "bracket is not closed"),
            ("a x=", 1, "has no value"),
            ("a x=1 x=2", 1, "there twice"),
            ("=3", 1, "starts with its name"),
            ("a code=\"\"\"x", 1, "has no end"),
        ] {
            let e = read_lines(t).unwrap_err();
            assert!(e.message.contains(part), "{t}: {e}");
            assert_eq!(e.location, format!("line {line}"), "{t}");
        }
    }
}
