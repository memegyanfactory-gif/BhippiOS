//! The text file (video plan §5). One thing stands on one line, so a change
//! is easy to see and two versions are easy to compare. The words of a clip
//! are the words of `clip_set`; what is as usual is not written.
//!
//! Reading forgives what does no harm and says so (`hints`): a field it does
//! not know is kept, a number out of range is brought back. What would make
//! another video of it is an error with its line.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use crate::args::near as close_to;

use crate::doc::{
    Clip, Comp, DEEPEST, Ease, Effect, Extra, Facts, Head, Id, Key, Kind, Marker, Note, Num,
    Origin, Place, Source, Tie, Track, TrackId, Transition, Video, What, Word,
};
use crate::edit::Ids;
use crate::json::{self, Json, Node, Wrong, number, quote};
use crate::sum::{Here, Sum, Unit};
use crate::table::{Prop, Say};
use crate::time::Rate;

pub const FORMAT: &str = "bhippi.video/1";

// ----- writing -----

/// One thing on one line: `{ "id": "lake", … }`.
struct Fields<'a> {
    out: &'a mut String,
    first: bool,
}

impl<'a> Fields<'a> {
    fn new(out: &'a mut String) -> Self {
        out.push_str("{ ");
        Fields { out, first: true }
    }
    fn key(&mut self, k: &str) -> &mut String {
        if !std::mem::take(&mut self.first) {
            self.out.push_str(", ");
        }
        quote(self.out, k);
        self.out.push_str(": ");
        self.out
    }
    fn text(&mut self, k: &str, v: &str) {
        let out = self.key(k);
        quote(out, v);
    }
    fn raw(&mut self, k: &str, v: &str) {
        self.key(k).push_str(v);
    }
    fn number(&mut self, k: &str, v: f64) {
        self.raw(k, &number(v));
    }
    fn whole(&mut self, k: &str, v: i64) {
        let _ = write!(self.key(k), "{v}");
    }
    fn yes(&mut self, k: &str, v: bool) {
        if v {
            self.raw(k, "true");
        }
    }
    fn extra(&mut self, extra: &Extra) {
        for (k, v) in extra {
            self.raw(k, &v.write());
        }
    }
    fn end(self) {
        self.out.push_str(" }");
    }
}

/// A number, or its keyframes: `[[0, 1], [135, 1.08, "snap"]]`.
fn num_text(n: &Num) -> String {
    match n {
        Num::Still(v) => number(*v),
        Num::Keys(k) => {
            let mut out = String::from("[");
            for (i, q) in k.iter().enumerate() {
                let _ =
                    write!(out, "{}[{}, {}", if i > 0 { ", " } else { "" }, q.at, number(q.value));
                match q.ease {
                    Ease::Smooth => {}
                    Ease::Curve(c) => {
                        let c: Vec<String> = c.iter().map(|v| number(*v)).collect();
                        let _ = write!(out, ", [{}]", c.join(", "));
                    }
                    e => {
                        let _ = write!(out, ", \"{}\"", e.word());
                    }
                }
                out.push(']');
            }
            out.push(']');
            out
        }
    }
}

fn tie_row(out: &mut String, t: &Tie) {
    let mut r = Fields::new(out);
    match t {
        Tie::After { clip, .. } => r.text("after", clip),
        Tie::With { clip, .. } => r.text("with", clip),
        Tie::Word { clip, word, nth, .. } => {
            r.text("word", word);
            r.text("of", clip);
            if *nth > 1 {
                r.whole("nth", i64::from(*nth));
            }
        }
        Tie::Marker { marker, .. } => r.text("marker", marker),
    }
    if t.by() != 0 {
        r.whole("by", t.by());
    }
    r.end();
}

/// A clip as one line of the file, with the layer it is on.
pub fn write_clip(out: &mut String, track: TrackId, c: &Clip) {
    let mut r = Fields::new(out);
    r.text("id", &c.id);
    r.text("track", &track.to_string());
    match &c.what {
        What::Source(s) => r.text("source", s),
        What::Text(t) => r.text("text", t),
        What::Comp(k) => r.text("comp", k),
        What::Code(f) => r.text("code", f),
        What::Layer => r.yes("layer", true),
    }
    r.whole("at", c.at);
    r.whole("length", c.length);
    if c.from != 0.0 {
        r.number("from", c.from);
    }
    r.yes("reverse", c.reverse);
    for (s, v) in &c.says {
        r.text(s.name(), v);
    }
    for (p, n) in &c.nums {
        r.raw(p.name(), &num_text(n));
    }
    if c.fade_in > 0 {
        r.whole("fade_in", c.fade_in);
    }
    if c.fade_out > 0 {
        r.whole("fade_out", c.fade_out);
    }
    if !c.effects.is_empty() {
        let out = r.key("effects");
        out.push('[');
        for (i, e) in c.effects.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let mut r = Fields::new(out);
            r.text("kind", &e.kind);
            r.yes("off", e.off);
            for (k, v) in &e.nums {
                r.raw(k, &num_text(v));
            }
            r.extra(&e.extra);
            r.end();
        }
        out.push(']');
    }
    if !c.words.is_empty() {
        let out = r.key("words");
        out.push('[');
        for (i, w) in c.words.iter().enumerate() {
            out.push_str(if i > 0 { ", [" } else { "[" });
            quote(out, &w.text);
            let _ = write!(out, ", {}]", number(w.at));
        }
        out.push(']');
    }
    if let Some(l) = &c.link {
        r.text("link", l);
    }
    if let Some(t) = &c.tied {
        tie_row(r.key("tied"), t);
    }
    r.extra(&c.extra);
    r.end();
}

pub fn write_source(out: &mut String, s: &Source) {
    let mut r = Fields::new(out);
    r.text("id", &s.id);
    r.text(s.origin.word(), s.origin.path());
    if let Some(n) = &s.name {
        r.text("name", n);
    }
    if let Some(v) = s.facts.seconds {
        r.number("seconds", v);
    }
    if let Some([w, h]) = s.facts.picture {
        r.raw("picture", &format!("[{w}, {h}]"));
    }
    r.yes("sound", s.facts.sound);
    if !s.notes.is_empty() {
        r.text("notes", &s.notes);
    }
    r.extra(&s.extra);
    r.end();
}

pub fn write_transition(out: &mut String, x: &Transition) {
    let mut r = Fields::new(out);
    r.text("id", &x.id);
    let b = r.key("between");
    b.push('[');
    quote(b, &x.between[0]);
    b.push_str(", ");
    quote(b, &x.between[1]);
    b.push(']');
    r.text("kind", &x.kind);
    r.whole("length", x.length);
    r.extra(&x.extra);
    r.end();
}

pub fn write_marker(out: &mut String, m: &Marker) {
    let mut r = Fields::new(out);
    r.text("id", &m.id);
    r.whole("at", m.at);
    r.text("name", &m.name);
    if let Some(c) = &m.colour {
        r.text("colour", c);
    }
    r.extra(&m.extra);
    r.end();
}

pub fn write_note(out: &mut String, n: &Note) {
    let mut r = Fields::new(out);
    r.text("id", &n.id);
    if let Some(c) = &n.clip {
        r.text("clip", c);
    }
    r.whole("at", n.at);
    r.text("by", &n.by);
    r.text("say", &n.say);
    r.yes("done", n.done);
    if !n.answer.is_empty() {
        r.text("answer", &n.answer);
    }
    if !n.marks.is_empty() {
        r.raw("marks", &Node::from(Json::List(n.marks.clone())).write());
    }
    r.extra(&n.extra);
    r.end();
}

/// A layer: its name, or its name with what is set on it.
pub fn write_track(out: &mut String, id: TrackId, h: &Head) {
    if h.is_plain() {
        quote(out, &id.to_string());
        return;
    }
    let mut r = Fields::new(out);
    r.text("id", &id.to_string());
    if let Some(n) = &h.name {
        r.text("name", n);
    }
    r.yes("hidden", h.hidden);
    r.yes("muted", h.muted);
    r.yes("solo", h.solo);
    r.yes("locked", h.locked);
    r.yes("keep", h.keep);
    if let Some(v) = h.volume {
        r.number("volume", v);
    }
    if let Some(v) = h.duck {
        r.number("duck", v);
    }
    r.extra(&h.extra);
    r.end();
}

/// A list with one thing on each line, or nothing when it is empty.
fn block<T>(
    out: &mut String,
    pad: &str,
    key: &str,
    items: impl Iterator<Item = T>,
    mut write: impl FnMut(&mut String, T),
) {
    let mut any = false;
    for x in items {
        if any {
            out.push(',');
        } else {
            let _ = write!(out, ",\n{pad}\"{key}\": [");
        }
        let _ = write!(out, "\n{pad}  ");
        write(out, x);
        any = true;
    }
    if any {
        let _ = write!(out, "\n{pad}]");
    }
}

fn write_place(out: &mut String, pad: &str, p: &Place) {
    let _ = write!(out, ",\n{pad}\"tracks\": [");
    for (i, t) in p.tracks.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        write_track(out, t.id, &t.head);
    }
    out.push(']');
    block(out, pad, "clips", p.clips(), |out, (t, c)| write_clip(out, t, c));
    let cuts = p.tracks.iter().flat_map(|t| &t.transitions);
    block(out, pad, "transitions", cuts, write_transition);
    block(out, pad, "markers", p.markers.iter(), write_marker);
    block(out, pad, "notes", p.notes.iter(), |out, n| write_note(out, n));
}

/// A rate as people write it when that says exactly the same.
fn rate_text(r: Rate) -> String {
    let short = number((r.per_second() * 1000.0).round() / 1000.0);
    if Rate::read(&short) == Some(r) {
        return short;
    }
    let (a, b) = r.parts();
    format!("\"{a}/{b}\"")
}

/// The whole file.
pub fn write(v: &Video) -> String {
    let mut out = String::with_capacity(1000 + v.main.count() * 130);
    let _ = write!(out, "{{\n  \"format\": \"{FORMAT}\",\n  \"name\": ");
    quote(&mut out, &v.name);
    let _ = write!(
        out,
        ",\n  \"size\": [{}, {}], \"fps\": {}",
        v.size[0],
        v.size[1],
        rate_text(v.rate)
    );
    if v.background != "#000000" {
        out.push_str(",\n  \"background\": ");
        quote(&mut out, &v.background);
    }
    if v.subtitles != "clean" {
        out.push_str(",\n  \"subtitles\": ");
        quote(&mut out, &v.subtitles);
    }
    if let Some(y) = v.subtitles_at {
        let _ = write!(out, ",\n  \"subtitles_at\": {}", number(y));
    }
    if let Some(l) = v.loudness {
        let _ = write!(out, ",\n  \"loudness\": {}", number(l));
    }
    let _ = write!(out, ",\n  \"next_id\": {}", v.next);
    block(&mut out, "  ", "sources", v.sources.iter(), |out, s| write_source(out, s));
    write_place(&mut out, "  ", &v.main);
    block(&mut out, "  ", "comps", v.comps.iter(), |out, c| {
        out.push_str("{\n      \"id\": ");
        quote(out, &c.id);
        out.push_str(", \"name\": ");
        quote(out, &c.name);
        write_place(out, "      ", &c.place);
        for (k, n) in &c.extra {
            out.push_str(",\n      ");
            quote(out, k);
            out.push_str(": ");
            out.push_str(&n.write());
        }
        out.push_str("\n    }");
    });
    for (k, n) in &v.extra {
        out.push_str(",\n  ");
        quote(&mut out, k);
        out.push_str(": ");
        out.push_str(&n.write());
    }
    out.push_str("\n}\n");
    out
}

// ----- reading -----

type Res<T> = Result<T, Wrong>;

fn wrong<T>(line: usize, message: impl Into<String>) -> Res<T> {
    Err(Wrong { line, message: message.into() })
}

/// A video and what is odd in its text without doing harm.
#[derive(Debug, Clone)]
pub struct Read {
    pub video: Video,
    pub hints: Vec<Wrong>,
    /// Some of it is not in the text: a file was looked into.
    pub looked: bool,
}

/// Looks into a file that a video names as `written`: what is in it, or why
/// that cannot be said. Whoever writes a video by hand does not have to know.
pub type LookInto = dyn Fn(&str) -> Result<Facts, String> + Send + Sync;

/// What stands on a line of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Counted from 0.
    pub line: usize,
    /// The comp it is in; the line where a comp begins is in it too.
    pub comp: Option<Id>,
    pub what: About,
    pub id: Id,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    Source,
    Clip,
    Transition,
    Marker,
    Note,
    Comp,
}

/// What stands where in a text, from the top down. Nothing as long as it is
/// not right.
pub fn rows(text: &str) -> Vec<Row> {
    json::read(text).map_or_else(|_| Vec::new(), |root| rows_of(&root))
}

fn rows_of(root: &Node) -> Vec<Row> {
    fn row(n: &Node, what: About, comp: Option<&Id>) -> Option<Row> {
        let node = n.get("id")?;
        let id: Id = node.text()?.into();
        let comp = if what == About::Comp { Some(Arc::clone(&id)) } else { comp.cloned() };
        Some(Row { line: node.line.saturating_sub(1), comp, what, id })
    }
    fn all<'a>(n: &'a Node, key: &str) -> &'a [Node] {
        n.get(key).and_then(Node::list).unwrap_or(&[])
    }
    fn place(n: &Node, comp: Option<&Id>, out: &mut Vec<Row>) {
        for (key, what) in [
            ("clips", About::Clip),
            ("transitions", About::Transition),
            ("markers", About::Marker),
            ("notes", About::Note),
        ] {
            out.extend(all(n, key).iter().filter_map(|n| row(n, what, comp)));
        }
    }
    let mut out: Vec<Row> =
        all(root, "sources").iter().filter_map(|n| row(n, About::Source, None)).collect();
    place(root, None, &mut out);
    for n in all(root, "comps") {
        let Some(comp) = row(n, About::Comp, None) else { continue };
        let id = Arc::clone(&comp.id);
        out.push(comp);
        place(n, Some(&id), &mut out);
    }
    out.sort_by_key(|r| r.line);
    out
}

struct Reader<'a> {
    rate: Rate,
    ids: Ids,
    hints: Vec<Wrong>,
    into: Option<&'a LookInto>,
    looked: bool,
}

/// The words of a file, for a hint when one is misspelt.
const CLIP_WORDS: &[&str] = &[
    "id", "track", "source", "text", "comp", "code", "layer", "at", "length", "from", "reverse",
    "fade_in", "fade_out", "effects", "words", "link", "tied",
];

impl Reader<'_> {
    fn hint(&mut self, line: usize, message: impl Into<String>) {
        if self.hints.len() < 200 {
            self.hints.push(Wrong { line, message: message.into() });
        }
    }

    fn text<'a>(&self, k: &str, n: &'a Node) -> Res<&'a str> {
        n.text().map_or_else(|| wrong(n.line, format!("`{k}` has to be a text in quotes")), Ok)
    }

    fn yes(&self, k: &str, n: &Node) -> Res<bool> {
        n.bool().map_or_else(|| wrong(n.line, format!("`{k}` has to be true or false")), Ok)
    }

    fn number(&self, k: &str, n: &Node) -> Res<f64> {
        n.number().map_or_else(|| wrong(n.line, format!("`{k}` has to be a number")), Ok)
    }

    /// Pictures of the video. A text such as "0:12.4" or "4s" is a time.
    fn frames(&self, k: &str, n: &Node) -> Res<i64> {
        match &n.what {
            Json::Number(v) if v.fract() == 0.0 && v.abs() < 1e12 => Ok(*v as i64),
            Json::Number(v) => wrong(
                n.line,
                format!(
                    "`{k}` counts pictures, so it is a whole number. For seconds write \"{v}s\""
                ),
            ),
            Json::Text(t) => match Sum::read(t, Unit::Time(self.rate)) {
                Ok(s) => Ok(self.rate.frames(s.at(&Here::default()))),
                Err(e) => wrong(n.line, format!("`{k}`: {e}")),
            },
            _ => wrong(n.line, format!("`{k}` has to be a whole number of pictures")),
        }
    }

    fn id(&mut self, n: &Node) -> Res<Id> {
        let t = self.text("id", n)?;
        if t.trim().is_empty() || t.len() > 80 || t.contains(['"', ',', '\n']) {
            return wrong(n.line, "An id is a short word, such as \"lake-1\"");
        }
        self.ids.seen(t);
        Ok(t.into())
    }

    /// The fields that are left over; close to a known word they get a hint.
    fn keep(&mut self, extra: &mut Extra, k: &str, n: &Node, known: &[&str]) {
        let near = close_to(k, known.iter().copied());
        if let Some(near) = near.first() {
            self.hint(
                n.line,
                format!("`{k}` is not known here and does nothing. Did you mean `{near}`?"),
            );
        }
        extra.push((k.to_string(), n.clone()));
    }

    fn num(&mut self, k: &str, n: &Node, (min, max): (f64, f64)) -> Res<Num> {
        let mut odd = None;
        let mut fit = |v: f64| {
            if v < min || v > max {
                odd = Some(v);
            }
            v.clamp(min, max)
        };
        let out = match &n.what {
            Json::Number(v) => Num::Still(fit(*v)),
            Json::List(l) => {
                let mut keys = Vec::with_capacity(l.len());
                for q in l {
                    let form = "a keyframe is [picture, value] or [picture, value, \"smooth\"]";
                    let Some(p @ ([_, _] | [_, _, _])) = q.list() else {
                        return wrong(q.line, format!("`{k}`: {form}"));
                    };
                    let at = self.frames(k, &p[0])?;
                    let value = fit(self.number(k, &p[1])?);
                    let ease = match p.get(2).map(|e| &e.what) {
                        None => Ease::Smooth,
                        Some(Json::Text(t)) => match old_ease(t) {
                            Some(e) => e,
                            None => {
                                return wrong(
                                    q.line,
                                    format!("`{t}` is not a way to move. {EASE_WORDS}"),
                                );
                            }
                        },
                        Some(Json::List(c)) if c.len() == 4 => {
                            let mut h = [0.0; 4];
                            for (h, c) in h.iter_mut().zip(c) {
                                *h = self.number(k, c)?;
                            }
                            Ease::Curve(h)
                        }
                        Some(_) => return wrong(q.line, format!("`{k}`: {form}")),
                    };
                    keys.push(Key { at, value, ease });
                }
                match Num::keys(keys) {
                    Some(n) => n,
                    None => return wrong(n.line, format!("`{k}` has no keyframes in its list")),
                }
            }
            _ => return wrong(n.line, format!("`{k}` has to be a number or a list of keyframes")),
        };
        if let Some(v) = odd {
            self.hint(
                n.line,
                format!("`{k}` goes from {} to {}, not to {}", number(min), number(max), number(v)),
            );
        }
        Ok(out)
    }

    fn effect(&mut self, n: &Node) -> Res<Effect> {
        let Some(m) = n.map() else {
            return wrong(n.line, "An effect is { \"kind\": \"glow\", \"amount\": 0.4 }");
        };
        let Some(kind) = n.get("kind").and_then(Node::text) else {
            return wrong(n.line, "An effect needs its `kind`, such as \"glow\"");
        };
        let info = crate::table::effect(kind);
        if info.is_none() && !kind.starts_with("own:") {
            let near = close_to(kind, crate::table::EFFECTS.iter().map(|e| e.id));
            self.hint(
                n.line,
                format!(
                    "There is no effect `{kind}`{}",
                    near.first().map_or(String::new(), |n| format!(". Did you mean `{n}`?"))
                ),
            );
        }
        let mut e = Effect::new(info.map_or(kind, |i| i.id));
        for (k, v) in m {
            match k.as_str() {
                "kind" => {}
                "off" => e.off = self.yes(k, v)?,
                _ => {
                    let knob = info.and_then(|i| i.knobs.iter().find(|q| q.name == k));
                    let range = knob.map_or((-1e9, 1e9), |q| (q.min, q.max));
                    if knob.is_some()
                        || (info.is_none()
                            && !matches!(
                                v.what,
                                Json::Map(_) | Json::Text(_) | Json::Bool(_) | Json::Null
                            ))
                    {
                        let num = self.num(k, v, range)?;
                        e.set(k, num);
                    } else {
                        let names: Vec<&str> =
                            info.map_or(Vec::new(), |i| i.knobs.iter().map(|k| k.name).collect());
                        self.keep(&mut e.extra, k, v, &names);
                    }
                }
            }
        }
        Ok(e)
    }

    fn tie(&mut self, n: &Node) -> Res<Tie> {
        let by = n.get("by").map_or(Ok(0), |b| self.frames("by", b))?;
        let id = |k: &str| n.get(k).and_then(Node::text).map(Id::from);
        if let Some(clip) = id("after") {
            return Ok(Tie::After { clip, by });
        }
        if let Some(clip) = id("with") {
            return Ok(Tie::With { clip, by });
        }
        if let Some(marker) = id("marker") {
            return Ok(Tie::Marker { marker, by });
        }
        if let (Some(word), Some(clip)) = (id("word"), id("of")) {
            let nth = n.get("nth").and_then(Node::number).unwrap_or(1.0).clamp(1.0, 1e6) as u32;
            return Ok(Tie::Word { clip, word, nth, by });
        }
        wrong(
            n.line,
            "`tied` is { \"after\": \"lake-1\", \"by\": 12 }, or `with`, `marker`, or `word` and `of`",
        )
    }

    /// One clip and the layer it names.
    fn clip(&mut self, n: &Node) -> Res<(TrackId, Clip)> {
        let Some(m) = n.map() else {
            return wrong(
                n.line,
                "A clip is { \"id\": …, \"track\": …, \"at\": …, \"length\": … }",
            );
        };
        let line = n.line;
        let Some(track) = n.get("track") else {
            return wrong(line, "A clip needs its `track`, such as \"picture\" or \"titles 2\"");
        };
        let name = self.text("track", track)?;
        let Some(track) = TrackId::read(name) else {
            return wrong(track.line, no_layer(name));
        };
        let whats = ["source", "text", "comp", "code", "layer"];
        let there: Vec<&str> = whats.into_iter().filter(|k| n.get(k).is_some()).collect();
        let what = match there[..] {
            ["source"] => What::Source(
                self.text("source", &n.get("source").cloned().unwrap_or(Json::Null.into()))?.into(),
            ),
            ["text"] => What::Text(
                self.text("text", &n.get("text").cloned().unwrap_or(Json::Null.into()))?.into(),
            ),
            ["comp"] => What::Comp(
                self.text("comp", &n.get("comp").cloned().unwrap_or(Json::Null.into()))?.into(),
            ),
            ["code"] => What::Code(
                self.text("code", &n.get("code").cloned().unwrap_or(Json::Null.into()))?.into(),
            ),
            ["layer"] => What::Layer,
            [] => {
                return wrong(
                    line,
                    "A clip needs one of `source`, `text`, `comp`, `code` or `layer`",
                );
            }
            [a, b, ..] => {
                return wrong(line, format!("A clip has either `{a}` or `{b}`, not both"));
            }
            _ => {
                return wrong(
                    line,
                    "A clip needs one of `source`, `text`, `comp`, `code` or `layer`",
                );
            }
        };
        let need = |k: &str| {
            n.get(k).map_or_else(
                || wrong(line, format!("This clip needs `{k}`, counted in pictures")),
                Ok,
            )
        };
        let at = self.frames("at", need("at")?)?;
        let length = self.frames("length", need("length")?)?;
        if at < 0 {
            return wrong(line, "`at` cannot be below 0");
        }
        if length < 1 {
            return wrong(line, "`length` has to be at least 1");
        }
        let mut c = Clip::new("".into(), what, at, length);
        let takes = c.takes(track.kind);
        for (k, v) in m {
            match k.as_str() {
                "track" | "source" | "text" | "comp" | "code" | "layer" | "at" | "length" => {}
                "id" => c.id = self.id(v)?,
                "from" => {
                    c.from = match &v.what {
                        Json::Number(f) if *f >= 0.0 => *f,
                        Json::Text(_) => self.frames(k, v)?.max(0) as f64,
                        _ => {
                            return wrong(
                                v.line,
                                "`from` is where it starts in its source: 0 or more",
                            );
                        }
                    }
                }
                "reverse" => c.reverse = self.yes(k, v)?,
                "fade_in" => c.fade_in = self.frames(k, v)?.max(0),
                "fade_out" => c.fade_out = self.frames(k, v)?.max(0),
                "effects" => {
                    let Some(l) = v.list() else {
                        return wrong(v.line, "`effects` is a list: [{ \"kind\": \"glow\" }]");
                    };
                    c.effects = l.iter().map(|e| self.effect(e)).collect::<Res<_>>()?;
                }
                "words" => {
                    let words: Option<Vec<Word>> = v.list().and_then(|l| {
                        l.iter()
                            .map(|w| match w.list()? {
                                [t, at, ..] => {
                                    Some(Word { text: t.text()?.into(), at: at.number()? })
                                }
                                _ => None,
                            })
                            .collect()
                    });
                    match words {
                        Some(w) => c.words = w.into(),
                        None => {
                            return wrong(
                                v.line,
                                "`words` is a list: [[\"Somewhere\", 0], [\"there's\", 0.42]]",
                            );
                        }
                    }
                }
                "link" => c.link = Some(self.text(k, v)?.into()),
                "tied" => c.tied = Some(self.tie(v)?),
                _ => {
                    if let Some(p) = Prop::read(k) {
                        let i = p.info();
                        let num = self.num(k, v, (i.min, i.max))?;
                        if i.on & takes == 0 {
                            self.hint(
                                v.line,
                                format!("`{k}` does nothing on {}", track.kind.word()),
                            );
                        }
                        c.set(p, num);
                    } else if let Some(s) = Say::read(k) {
                        let t = self.text(k, v)?;
                        let i = s.info();
                        if i.on & takes == 0 {
                            self.hint(
                                v.line,
                                format!("`{k}` does nothing on {}", track.kind.word()),
                            );
                        }
                        let named = crate::table::by_name(i.one_of, t);
                        if !i.one_of.is_empty() && named.is_none() {
                            let near = close_to(t, i.one_of.iter().map(|n| n.id));
                            let near = near
                                .first()
                                .map_or(String::new(), |n| format!(". Did you mean `{n}`?"));
                            self.hint(v.line, format!("There is no {k} `{t}`{near}"));
                        }
                        c.set_say(s, named.map_or(t, |n| n.id));
                    } else {
                        let mut words: Vec<&str> = CLIP_WORDS.to_vec();
                        words.extend(crate::table::PROPS.iter().map(|p| p.name));
                        words.extend(crate::table::SAYS.iter().map(|s| s.name));
                        self.keep(&mut c.extra, k, v, &words);
                    }
                }
            }
        }
        Ok((track, c))
    }

    fn track(&mut self, n: &Node) -> Res<Track> {
        if let Some(t) = n.text() {
            return match TrackId::read(t) {
                Some(id) => Ok(Track::new(id)),
                None => wrong(n.line, no_layer(t)),
            };
        }
        let Some(m) = n.map() else {
            return wrong(n.line, "A layer is its name, or { \"id\": \"music\", \"duck\": -9 }");
        };
        let name = n.get("id").and_then(Node::text).unwrap_or("");
        let Some(id) = TrackId::read(name) else { return wrong(n.line, no_layer(name)) };
        let mut t = Track::new(id);
        for (k, v) in m {
            let h = &mut t.head;
            match k.as_str() {
                "id" => {}
                "name" => h.name = Some(self.text(k, v)?.into()),
                "hidden" => h.hidden = self.yes(k, v)?,
                "muted" => h.muted = self.yes(k, v)?,
                "solo" => h.solo = self.yes(k, v)?,
                "locked" => h.locked = self.yes(k, v)?,
                "keep" => h.keep = self.yes(k, v)?,
                "volume" => h.volume = Some(self.number(k, v)?.clamp(0.0, 4.0)),
                "duck" => h.duck = Some(self.number(k, v)?.clamp(-60.0, 0.0)),
                _ => self.keep(
                    &mut h.extra,
                    k,
                    v,
                    &["name", "hidden", "muted", "solo", "locked", "keep", "volume", "duck"],
                ),
            }
        }
        Ok(t)
    }

    fn source(&mut self, n: &Node) -> Res<Source> {
        let Some(m) = n.map() else {
            return wrong(n.line, "A source is { \"id\": \"lake\", \"file\": \"media/lake.mp4\" }");
        };
        let mut s = Source {
            id: "".into(),
            origin: Origin::File(String::new()),
            facts: Facts::default(),
            notes: String::new(),
            name: None,
            extra: Vec::new(),
        };
        for (k, v) in m {
            match k.as_str() {
                "id" => s.id = self.id(v)?,
                "file" => s.origin = Origin::File(self.text(k, v)?.into()),
                "scene" => s.origin = Origin::Scene(self.text(k, v)?.into()),
                "drawing" => s.origin = Origin::Drawing(self.text(k, v)?.into()),
                "name" => s.name = Some(self.text(k, v)?.into()),
                "seconds" => s.facts.seconds = Some(self.number(k, v)?.max(0.0)),
                "sound" => s.facts.sound = self.yes(k, v)?,
                "notes" => s.notes = self.text(k, v)?.into(),
                "picture" => match v.list() {
                    Some([w, h]) => {
                        let side = |q: &Node| {
                            q.number().filter(|v| *v >= 1.0 && *v < 1e6).map(|v| v as u32)
                        };
                        match (side(w), side(h)) {
                            (Some(w), Some(h)) => s.facts.picture = Some([w, h]),
                            _ => return wrong(v.line, "`picture` is its size: [1920, 1080]"),
                        }
                    }
                    _ => return wrong(v.line, "`picture` is its size: [1920, 1080]"),
                },
                _ => self.keep(
                    &mut s.extra,
                    k,
                    v,
                    &["file", "scene", "drawing", "name", "seconds", "sound", "picture", "notes"],
                ),
            }
        }
        if s.origin.path().is_empty() {
            return wrong(n.line, "A source needs its `file`");
        }
        if let (Origin::File(path), Some(into)) = (&s.origin, self.into)
            && s.facts == Facts::default()
        {
            s.facts = into(path).or_else(|why| wrong(n.line, why))?;
            self.looked = true;
        }
        if s.id.is_empty() {
            s.id = self.ids.make(&s.label());
        }
        Ok(s)
    }

    /// Layers, clips, transitions, markers and notes: of the video, or of a comp.
    fn place(&mut self, n: &Node, sources: &HashMap<Id, Option<f64>>) -> Res<Place> {
        let list = |k: &str| -> Res<&[Node]> {
            match n.get(k) {
                None => Ok(&[]),
                Some(l) => {
                    l.list().map_or_else(|| wrong(l.line, format!("`{k}` has to be a list")), Ok)
                }
            }
        };
        let mut tracks: Vec<Track> = Vec::new();
        for t in list("tracks")? {
            let k = self.track(t)?;
            if tracks.iter().any(|q| q.id == k.id) {
                return wrong(t.line, format!("The layer \"{}\" is there twice", k.id));
            }
            let picture = tracks.iter().any(|q| q.id.kind == Kind::Picture);
            if picture && !k.id.kind.is_sound() {
                return wrong(
                    t.line,
                    format!("\"{}\" is below \"picture\". Only sound goes there", k.id),
                );
            }
            if !k.id.kind.is_sound() && tracks.iter().any(|q| q.id.kind.is_sound()) {
                return wrong(t.line, format!("\"{}\" is below a sound. Sound comes last", k.id));
            }
            tracks.push(k);
        }
        for kind in Kind::ALL {
            if !tracks.iter().any(|t| t.id.kind == kind) {
                let at = tracks.iter().rposition(|t| t.id.kind < kind).map_or(0, |i| i + 1);
                tracks.insert(at, Track::new(TrackId::first(kind)));
            }
        }
        let mut p =
            Place { tracks: tracks.into_iter().map(Arc::new).collect(), ..Place::default() };

        let mut on: HashMap<TrackId, Vec<(usize, Clip)>> = HashMap::new();
        let mut unnamed: Vec<(TrackId, usize)> = Vec::new();
        for q in list("clips")? {
            let (track, c) = self.clip(q)?;
            let l = on.entry(track).or_default();
            if c.id.is_empty() {
                unnamed.push((track, l.len()));
            }
            l.push((q.line, c));
        }
        // New names only after all others are known.
        for (track, i) in unnamed {
            if let Some((_, c)) = on.get_mut(&track).and_then(|l| l.get_mut(i)) {
                let word = match &c.what {
                    What::Source(s) | What::Comp(s) => s.to_string(),
                    What::Text(t) | What::Code(t) => t.to_string(),
                    What::Layer => "layer".into(),
                };
                c.id = self.ids.make(&crate::edit::base_of(&word));
            }
        }
        let mut names: Vec<TrackId> = on.keys().copied().collect();
        names.sort_unstable();
        for id in names {
            // A layer that a clip names and the list leaves out is made.
            while p.track(id).is_none() {
                if p.top(id.kind) >= id.no {
                    let at = p.tracks.iter().position(|t| t.id.kind == id.kind).unwrap_or(0);
                    p.tracks.insert(at, Arc::new(Track::new(id)));
                } else if id.no - p.top(id.kind) > 100_000 {
                    return wrong(n.line, format!("\"{id}\" is too high a number for a layer"));
                } else {
                    p.add_track(id.kind);
                }
            }
            let mut l = on.remove(&id).unwrap_or_default();
            l.sort_by_key(|(_, c)| c.at);
            let mut end: (i64, Id) = (0, "".into());
            for (line, c) in &mut l {
                if c.at < end.0 {
                    return wrong(
                        *line,
                        format!(
                            "\"{}\" starts at {}, but \"{}\" on the same layer ends at {}. Put one of them on another layer, such as \"{} {}\"",
                            c.id,
                            c.at,
                            end.1,
                            end.0,
                            id.kind.word(),
                            p.top(id.kind).max(1) + 1
                        ),
                    );
                }
                let all = c.source().and_then(|s| sources.get(s).copied().flatten());
                if all.is_some_and(|all| c.fit(all)) {
                    self.hint(*line, format!("\"{}\" asked for more than its source has", c.id));
                }
                end = (c.end(), Arc::clone(&c.id));
            }
            if let Some(t) = p.track_mut(id) {
                t.clips = l.into_iter().map(|(_, c)| Arc::new(c)).collect();
            }
        }

        let where_is: HashMap<Id, (usize, usize)> = p
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(t, k)| {
                k.clips.iter().enumerate().map(move |(i, c)| (Arc::clone(&c.id), (t, i)))
            })
            .collect();
        for q in list("transitions")? {
            let Some(m) = q.map() else {
                return wrong(
                    q.line,
                    "A transition is { \"between\": [\"a\", \"b\"], \"kind\": \"dissolve\", \"length\": 18 }",
                );
            };
            let mut x = Transition {
                id: "".into(),
                between: ["".into(), "".into()],
                kind: "dissolve".into(),
                length: 18,
                extra: Vec::new(),
            };
            for (k, v) in m {
                match k.as_str() {
                    "id" => x.id = self.id(v)?,
                    "kind" => {
                        let t = self.text(k, v)?;
                        let named = crate::table::by_name(crate::table::TRANSITIONS, t);
                        if named.is_none() {
                            self.hint(v.line, format!("There is no transition `{t}`"));
                        }
                        x.kind = named.map_or(t, |n| n.id).into();
                    }
                    "length" => x.length = self.frames(k, v)?,
                    "between" => match v
                        .list()
                        .map(|l| l.iter().map(Node::text).collect::<Vec<_>>())
                        .as_deref()
                    {
                        Some([Some(a), Some(b)]) => x.between = [(*a).into(), (*b).into()],
                        _ => {
                            return wrong(
                                v.line,
                                "`between` is the two clips: [\"lake-1\", \"canoe-2\"]",
                            );
                        }
                    },
                    _ => self.keep(&mut x.extra, k, v, &["between", "kind", "length"]),
                }
            }
            let spot = where_is.get(&x.between[0]).copied().filter(|(t, i)| {
                let l = &p.tracks[*t].clips;
                l.get(i + 1).is_some_and(|b| b.id == x.between[1] && l[*i].end() == b.at)
            });
            let Some((t, _)) = spot else {
                self.hint(
                    q.line,
                    format!(
                        "\"{}\" and \"{}\" do not touch, so this transition is left out",
                        x.between[0], x.between[1]
                    ),
                );
                continue;
            };
            if x.id.is_empty() {
                x.id = self.ids.make("cut");
            }
            Arc::make_mut(&mut p.tracks[t]).transitions.push(x);
        }
        for t in &mut p.tracks {
            if !t.transitions.is_empty() {
                Arc::make_mut(t).fix_transitions();
            }
        }

        for q in list("markers")? {
            let Some(l) = q.map() else {
                return wrong(q.line, "A marker is { \"at\": 300, \"name\": \"Music opens up\" }");
            };
            let mut m = Marker {
                id: "".into(),
                at: 0,
                name: String::new(),
                colour: None,
                extra: Vec::new(),
            };
            for (k, v) in l {
                match k.as_str() {
                    "id" => m.id = self.id(v)?,
                    "at" => m.at = self.frames(k, v)?.max(0),
                    "name" => m.name = self.text(k, v)?.into(),
                    "colour" | "color" => m.colour = Some(self.text(k, v)?.into()),
                    _ => self.keep(&mut m.extra, k, v, &["at", "name", "colour"]),
                }
            }
            if m.id.is_empty() {
                m.id = self.ids.make("m");
            }
            p.markers.push(m);
        }
        for q in list("notes")? {
            let Some(l) = q.map() else {
                return wrong(
                    q.line,
                    "A note is { \"clip\": \"camp\", \"at\": 12, \"say\": \"Brighter here\" }",
                );
            };
            let mut m = Note {
                id: "".into(),
                clip: None,
                at: 0,
                by: String::new(),
                say: String::new(),
                done: false,
                answer: String::new(),
                marks: Vec::new(),
                extra: Vec::new(),
            };
            for (k, v) in l {
                match k.as_str() {
                    "id" => m.id = self.id(v)?,
                    "clip" => m.clip = Some(self.text(k, v)?.into()),
                    "at" => m.at = self.frames(k, v)?,
                    "by" => m.by = self.text(k, v)?.into(),
                    "say" => m.say = self.text(k, v)?.into(),
                    "done" => m.done = self.yes(k, v)?,
                    "answer" => m.answer = self.text(k, v)?.into(),
                    "marks" => match v.list() {
                        Some(l) => m.marks = l.to_vec(),
                        None => return wrong(v.line, "`marks` has to be a list"),
                    },
                    _ => self.keep(
                        &mut m.extra,
                        k,
                        v,
                        &["clip", "at", "by", "say", "done", "answer", "marks"],
                    ),
                }
            }
            if let Some(c) = &m.clip
                && !where_is.contains_key(c)
            {
                self.hint(q.line, format!("This note belongs to \"{c}\", which is not there"));
                continue;
            }
            if m.id.is_empty() {
                m.id = self.ids.make("note");
            }
            p.notes.push(Arc::new(m));
        }

        // What a clip is tied to has to be there.
        let gone: Vec<Id> = p
            .clips()
            .filter(|(_, c)| c.tied.as_ref().is_some_and(|t| p.tied_to(t, self.rate).is_none()))
            .map(|(_, c)| Arc::clone(&c.id))
            .collect();
        for id in gone {
            self.hint(n.line, format!("What \"{id}\" is tied to is not there"));
            if let Some(c) = p.clip_mut(&id) {
                c.tied = None;
            }
        }
        for id in p.open_rings(None) {
            self.hint(
                n.line,
                format!(
                    "\"{id}\" was tied to clips that hang on it themselves; it stays where it is"
                ),
            );
        }
        Ok(p)
    }
}

const EASE_WORDS: &str = "There are: smooth, steady, in, out, strong, snap, spring, hold";

/// The words of today and those of the first mockup.
fn old_ease(t: &str) -> Option<Ease> {
    Ease::read(t).or(match t {
        "io" => Some(Ease::Strong),
        "expo" => Some(Ease::Snap),
        "back" => Some(Ease::Spring),
        _ => None,
    })
}

fn no_layer(name: &str) -> String {
    let words = Kind::ALL.map(Kind::word);
    let first = name.split_whitespace().next().unwrap_or("");
    match close_to(first, words).first() {
        Some(n) => format!("There is no layer \"{name}\". Did you mean \"{n}\"?"),
        None => format!(
            "There is no layer \"{name}\". There are: {}, each with a number, such as \"titles 2\"",
            words.join(", ")
        ),
    }
}

impl Clip {
    /// Keeps it inside its source, which has `all` pictures: first by taking
    /// an earlier part, then by getting shorter. True when something changed.
    pub(crate) fn fit(&mut self, all: f64) -> bool {
        let wants = self.travel(self.length as f64);
        if self.from + wants <= all + 1.0 {
            return false;
        }
        self.from = crate::doc::tidy((all - wants).max(0.0));
        self.shorten(all);
        true
    }

    /// Gets shorter until it does not go past the end of its source, which
    /// has `all` pictures. True when it had to.
    pub(crate) fn shorten(&mut self, all: f64) -> bool {
        let left = all - self.from;
        if self.travel(self.length as f64) <= left + 1.0 {
            return false;
        }
        let (mut lo, mut hi) = (1, self.length);
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if self.travel(mid as f64) <= left + 1e-6 {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        self.length = lo;
        self.short_fades();
        true
    }
}

/// Reads a file. Hints name what is odd in it and does no harm.
pub fn read(text: &str) -> Result<Read, Wrong> {
    read_root(&json::read(text)?, None)
}

/// The same for a text that somebody wrote: files it says nothing about are
/// looked into, and it is told what stands on which line.
pub fn read_written(text: &str, into: &LookInto) -> Result<(Read, Vec<Row>), Wrong> {
    let root = json::read(text)?;
    Ok((read_root(&root, Some(into))?, rows_of(&root)))
}

fn read_root(root: &Node, into: Option<&LookInto>) -> Result<Read, Wrong> {
    let Some(m) = root.map() else {
        return wrong(root.line, "A video file starts with {");
    };
    if let Some(f) = root.get("format") {
        let t = f.text().unwrap_or("");
        if !t.starts_with("bhippi.video/") {
            return wrong(
                f.line,
                format!("This is not a video of Bhippi. `format` has to be \"{FORMAT}\""),
            );
        }
        if t != FORMAT {
            return wrong(
                f.line,
                "This video was made with a newer Bhippi. Update the app to open it",
            );
        }
    } else if root.get("clips").is_none() && root.get("tracks").is_none() {
        return wrong(
            root.line,
            format!("This is not a video of Bhippi. It starts with \"format\": \"{FORMAT}\""),
        );
    }
    let rate = match root.get("fps") {
        None => Rate::USUAL,
        Some(n) => {
            let r = match &n.what {
                Json::Number(v) => Rate::near(*v),
                Json::Text(t) => Rate::read(t),
                _ => None,
            };
            match r {
                Some(r) => r,
                None => return wrong(n.line, "`fps` is the pictures a second, from 1 to 240"),
            }
        }
    };
    let mut r = Reader { rate, ids: Ids { next: 1 }, hints: Vec::new(), into, looked: false };
    let mut v = Video::new("Video", [1920, 1080], rate);
    let known = [
        "name",
        "size",
        "fps",
        "background",
        "subtitles",
        "subtitles_at",
        "loudness",
        "next_id",
        "sources",
        "tracks",
        "clips",
        "transitions",
        "markers",
        "notes",
        "comps",
    ];
    for (k, n) in m {
        match k.as_str() {
            "format" | "fps" | "sources" | "tracks" | "clips" | "transitions" | "markers"
            | "notes" | "comps" => {}
            "name" => v.name = r.text(k, n)?.into(),
            "size" => {
                let size = match &n.what {
                    Json::Text(t) => crate::table::shape(t),
                    Json::List(l) if l.len() == 2 => {
                        let side = |q: &Node| {
                            q.number().filter(|v| (16.0..=16384.0).contains(v)).map(|v| v as u32)
                        };
                        side(&l[0]).zip(side(&l[1])).map(|(w, h)| [w, h])
                    }
                    _ => None,
                };
                match size {
                    Some(s) => v.size = s,
                    None => {
                        return wrong(n.line, "`size` is [1920, 1080]; each side from 16 to 16384");
                    }
                }
            }
            "background" => v.background = r.text(k, n)?.into(),
            "subtitles" => {
                let t = r.text(k, n)?;
                let named = crate::table::by_name(crate::table::SUBTITLES, t);
                if named.is_none() {
                    r.hint(n.line, format!("There is no subtitle style `{t}`"));
                }
                v.subtitles = named.map_or(t, |n| n.id).into();
            }
            "subtitles_at" => v.subtitles_at = Some(r.number(k, n)?.clamp(0.0, 1.0)),
            "loudness" => v.loudness = Some(r.number(k, n)?.clamp(-60.0, 0.0)),
            "next_id" => r.ids.next = r.ids.next.max(r.number(k, n)?.clamp(1.0, 1e15) as u64),
            _ => r.keep(&mut v.extra, k, n, &known),
        }
    }

    let mut known_ids: HashSet<Id> = HashSet::new();
    let mut frames: HashMap<Id, Option<f64>> = HashMap::new();
    if let Some(l) = root.get("sources") {
        let Some(l) = l.list() else { return wrong(l.line, "`sources` has to be a list") };
        for n in l {
            let s = r.source(n)?;
            if !known_ids.insert(Arc::clone(&s.id)) {
                return wrong(n.line, format!("Two sources are called \"{}\"", s.id));
            }
            frames.insert(Arc::clone(&s.id), s.frames(rate));
            v.sources.push(Arc::new(s));
        }
    }
    // IDs in comps count too before a new one is given out.
    let mut comps: Vec<(usize, Comp, &Node)> = Vec::new();
    if let Some(l) = root.get("comps") {
        let Some(l) = l.list() else { return wrong(l.line, "`comps` has to be a list") };
        for n in l {
            let Some(m) = n.map() else {
                return wrong(
                    n.line,
                    "A comp is { \"id\": \"fireside\", \"name\": \"Fireside\", \"clips\": [] }",
                );
            };
            let mut c = Comp {
                id: "".into(),
                name: String::new(),
                place: Place::default(),
                extra: Vec::new(),
            };
            for (k, q) in m {
                match k.as_str() {
                    "id" => c.id = r.id(q)?,
                    "name" => c.name = r.text(k, q)?.into(),
                    "tracks" | "clips" | "transitions" | "markers" | "notes" => {}
                    _ => r.keep(&mut c.extra, k, q, &["name", "tracks", "clips"]),
                }
            }
            if c.id.is_empty() {
                return wrong(n.line, "A comp needs its `id`");
            }
            if c.name.is_empty() {
                c.name = c.id.to_string();
            }
            if comps.iter().any(|(_, q, _)| q.id == c.id) {
                return wrong(n.line, format!("Two comps are called \"{}\"", c.id));
            }
            comps.push((n.line, c, n));
        }
    }
    v.main = r.place(root, &frames)?;
    for (_, c, n) in &mut comps {
        c.place = r.place(n, &frames)?;
    }
    let lines: Vec<(usize, Id)> = comps.iter().map(|(l, c, _)| (*l, Arc::clone(&c.id))).collect();
    v.comps = comps.into_iter().map(|(_, c, _)| Arc::new(c)).collect();
    check(&v, root, &lines)?;
    v.next = r.ids.next;
    if let Some(e) = v.broken() {
        return wrong(root.line, e);
    }
    Ok(Read { video: v, hints: r.hints, looked: r.looked })
}

/// What has to be right between the parts of a file, each with its line.
fn check(v: &Video, root: &Node, comps: &[(usize, Id)]) -> Res<()> {
    let lists = std::iter::once(root)
        .chain(root.get("comps").and_then(Node::list).unwrap_or(&[]))
        .filter_map(|n| n.get("clips")?.list())
        .flatten();
    let mut ids: HashSet<&str> = HashSet::new();
    for n in lists {
        if let Some(id) = n.get("id").and_then(Node::text)
            && !ids.insert(id)
        {
            return wrong(n.line, format!("Two clips are called \"{id}\""));
        }
        let missing = |k: &str, there: bool, all: Vec<&str>| -> Res<()> {
            let Some(t) = n.get(k).and_then(Node::text).filter(|_| !there) else { return Ok(()) };
            let near = close_to(t, all.iter().copied());
            let near = near.first().map_or(String::new(), |n| format!(". Did you mean \"{n}\"?"));
            wrong(n.line, format!("There is no {k} \"{t}\"{near}"))
        };
        let source = n.get("source").and_then(Node::text).unwrap_or("");
        missing("source", v.source(source).is_some(), v.sources.iter().map(|s| &*s.id).collect())?;
        let comp = n.get("comp").and_then(Node::text).unwrap_or("");
        missing("comp", v.comp(comp).is_some(), v.comps.iter().map(|c| &*c.id).collect())?;
        let kind = n.get("track").and_then(Node::text).and_then(TrackId::read).map(|t| t.kind);
        if let Some(kind) = kind {
            let what = |w: &str| n.get(w).is_some();
            let fits = if what("text") {
                matches!(kind, Kind::Titles | Kind::Subtitles)
            } else if what("layer") {
                kind == Kind::Overlay
            } else if what("code") {
                kind.is_picture()
            } else if let Some(s) = v.source(source) {
                if kind.is_sound() { s.has_sound() } else { kind.is_picture() && s.has_picture() }
            } else {
                kind.is_sound() || kind.is_picture()
            };
            if !fits {
                return wrong(n.line, format!("This cannot be on \"{}\"", kind.word()));
            }
        }
    }
    for (line, id) in comps {
        if v.comp(id).is_some_and(|c| c.place.uses().iter().any(|k| v.holds(k, id))) {
            return wrong(*line, format!("The comp \"{id}\" contains itself"));
        }
    }
    if comps.len() > DEEPEST && v.depth() > DEEPEST {
        let line = comps.first().map_or(1, |(l, _)| *l);
        return wrong(line, format!("Comps lie in one another more than {DEEPEST} deep"));
    }
    Ok(())
}

/// A clip from its line of a history file.
pub fn read_clip(n: &Node, rate: Rate) -> Result<(TrackId, Clip), Wrong> {
    plain(rate).clip(n)
}
pub fn read_source(n: &Node, rate: Rate) -> Result<Source, Wrong> {
    plain(rate).source(n)
}
pub fn read_track(n: &Node, rate: Rate) -> Result<(TrackId, Head), Wrong> {
    plain(rate).track(n).map(|t| (t.id, t.head))
}
fn plain(rate: Rate) -> Reader<'static> {
    Reader { rate, ids: Ids { next: 1 }, hints: Vec::new(), into: None, looked: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = r#"{
  "format": "bhippi.video/1", "name": "Dusk Camp trailer",
  "size": [1920, 1080], "fps": 30,
  "sources": [
    { "id": "lake", "file": "media/lake.mp4", "seconds": 9.2, "picture": [1920, 1080], "sound": true, "notes": "Dusk, slow push in. 0:02 to 0:09 is best." },
    { "id": "canoe", "file": "media/canoe.mp4", "seconds": 20, "picture": [1920, 1080] },
    { "id": "lantern", "scene": "../game/scenes/lantern.scene.json", "camera": "turntable" }
  ],
  "tracks": ["subtitles", "titles", "overlay 2", "overlay", "picture", "voice", { "id": "music", "duck": -9 }, "effects"],
  "clips": [
    { "id": "lake-1", "track": "picture", "source": "lake", "at": 0, "length": 135, "from": 60, "scale": [[0, 1], [135, 1.08, "smooth"]], "warmth": 0.12, "look": "ember" },
    { "id": "canoe-2", "track": "picture", "source": "canoe", "at": 135, "length": 100, "speed": [[0, 1, "io"], [50, 0.4, [0.2, 0, 0, 1]]] },
    { "id": "voice-6", "track": "voice", "source": "lake", "at": 800, "length": 40 },
    { "id": "name-9", "track": "titles", "text": "DUSK\nCAMP", "at": 895, "length": 105, "style": "rise", "size": 12, "tied": { "after": "voice-6", "by": 55 } },
    { "id": "rain-1", "track": "overlay 2", "layer": true, "at": 150, "length": 228, "effects": [{ "kind": "own:rain", "drops": 0.8 }, { "kind": "glow", "amount": [[0, 0], [30, 0.6]], "off": true }], "fade_in": 12 },
    { "id": "fireside-3", "track": "picture", "comp": "fireside", "at": 430, "length": 240 }
  ],
  "transitions": [ { "id": "t-4", "between": ["lake-1", "canoe-2"], "kind": "dissolve", "length": 18 } ],
  "markers": [ { "id": "m-5", "at": 300, "name": "Music opens up" } ],
  "notes": [ { "id": "n1", "clip": "lake-1", "at": 52, "by": "you", "say": "Brighter here", "marks": [ { "box": [0.565, 0.672, 0.056, 0.135] } ] } ],
  "comps": [ { "id": "fireside", "name": "Fireside", "clips": [
    { "id": "fire-7", "track": "picture", "source": "canoe", "at": 0, "length": 240 }
  ] } ],
  "effects_in_code": { "rain": { "name": "Rain", "knobs": { "drops": 0.6 } } }
}"#;

    fn ok(t: &str) -> Read {
        read(t).unwrap_or_else(|e| panic!("{e}\n{t}"))
    }

    #[test]
    fn the_plans_example_reads_and_writes_the_same() {
        let a = ok(PLAN);
        assert_eq!(a.hints, []);
        let v = a.video;
        assert_eq!(v.next, 10);
        assert_eq!((v.main.count(), v.comps.len(), v.sources.len()), (6, 1, 3));
        let c = v.main.clip("canoe-2").unwrap();
        assert_eq!(c.num(Prop::Speed).unwrap().list()[0].ease, Ease::Strong);
        assert_eq!(v.main.track(TrackId::first(Kind::Music)).unwrap().head.duck, Some(-9.0));
        let text = write(&v);
        let b = ok(&text);
        assert_eq!(b.hints, []);
        assert_eq!(b.video, v);
        assert_eq!(write(&b.video), text);
        // One clip, one line, with the words of the commands.
        let line = text.lines().find(|l| l.contains("\"lake-1\", \"track\"")).unwrap();
        assert_eq!(
            line.trim().trim_end_matches(','),
            r#"{ "id": "lake-1", "track": "picture", "source": "lake", "at": 0, "length": 135, "from": 60, "look": "ember", "scale": [[0, 1], [135, 1.08]], "warmth": 0.12 }"#
        );
        // What this version does not know is still there.
        assert!(text.contains(r#""camera": "turntable""#) && text.contains(r#""effects_in_code""#));
    }

    #[test]
    fn it_says_what_stands_on_which_line() {
        let v = ok(PLAN).video;
        for text in [PLAN.to_string(), write(&v)] {
            let (lines, rows) = (text.lines().collect::<Vec<_>>(), rows(&text));
            for r in &rows {
                assert!(lines[r.line].contains(&format!("\"id\": \"{}\"", r.id)), "{r:?}");
            }
            let names = |what: About| {
                let of = rows.iter().filter(|r| r.what == what);
                of.map(|r| (&*r.id, r.comp.as_deref())).collect::<Vec<_>>()
            };
            assert_eq!(names(About::Source), [("lake", None), ("canoe", None), ("lantern", None)]);
            let clips = names(About::Clip);
            assert_eq!((clips.len(), clips[6]), (7, ("fire-7", Some("fireside"))));
            assert!(clips[..6].iter().all(|(_, comp)| comp.is_none()));
            assert_eq!(names(About::Comp), [("fireside", Some("fireside"))]);
            assert_eq!(names(About::Transition), [("t-4", None)]);
            assert_eq!(names(About::Marker), [("m-5", None)]);
            assert_eq!(names(About::Note), [("n1", None)]);
        }
        assert_eq!(rows("{ \"clips\": ["), []);
    }

    #[test]
    fn a_file_that_nothing_is_said_about_is_looked_into() {
        let text = r#"{ "format": "bhippi.video/1",
          "sources": [{ "id": "boat", "file": "boat.mp4" }, { "id": "sea", "file": "sea.wav" },
            { "id": "lake", "file": "lake.mp4", "seconds": 9, "picture": [1920, 1080] }],
          "clips": [{ "id": "a", "track": "picture", "source": "boat", "at": 0, "length": 30 },
            { "id": "b", "track": "music", "source": "sea", "at": 0, "length": 300 }] }"#;
        let into = |file: &str| match file {
            "boat.mp4" => Ok(Facts { seconds: Some(4.0), picture: Some([640, 360]), sound: false }),
            "sea.wav" => Ok(Facts { seconds: Some(5.0), picture: None, sound: true }),
            // This one says so itself.
            "lake.mp4" => Err("looked into for nothing".to_string()),
            _ => Err(format!("There is no file {file}")),
        };
        // Nobody looks: then nothing is known of it.
        let plain = read(text).unwrap();
        assert_eq!(plain.video.source("boat").unwrap().facts, Facts::default());
        assert_eq!((plain.video.clip("b").unwrap().1.length, plain.looked), (300, false));
        let (read, rows) = read_written(text, &into).unwrap();
        assert_eq!((read.video.main.count(), rows.len(), read.looked), (2, 5, true));
        let known = |id: &str| read.video.source(id).unwrap().facts;
        assert_eq!(known("boat").picture, Some([640, 360]));
        // Longer than it is it cannot be, now that this is known.
        assert_eq!(read.video.clip("b").unwrap().1.length, 150);
        let e = read_written(&text.replace("boat.mp4", "bo"), &into).unwrap_err();
        assert_eq!((e.line, &*e.message), (2, "There is no file bo"));
        let e = read_written(
            &text.replace("\"picture\", \"source\": \"boat", "\"picture\", \"source\": \"sea"),
            &into,
        );
        assert_eq!(e.unwrap_err().message, "This cannot be on \"picture\"");
    }

    #[test]
    fn an_empty_video_is_small() {
        let v = Video::new("New", [1080, 1920], Rate::read("29.97").unwrap());
        let t = write(&v);
        assert!(t.contains("\"fps\": 29.97"), "{t}");
        assert_eq!(ok(&t).video, v);
        let odd = Video::new("x", [100, 100], Rate::new(100, 7).unwrap());
        assert_eq!(ok(&write(&odd)).video.rate, odd.rate);
        // A short file somebody writes by hand is enough.
        let v = ok(r#"{ "clips": [ { "track": "titles 3", "text": "Hi", "at": "0:02", "length": "1.5s" }, ] }"#).video;
        let (t, c) = v.main.clips().next().unwrap();
        assert_eq!((t.to_string().as_str(), &*c.id, c.at, c.length), ("titles 3", "hi-1", 60, 45));
        assert_eq!(v.main.top(Kind::Titles), 3);
    }

    #[test]
    fn mistakes_name_their_line() {
        let clip = |t: &str| {
            format!(
                "{{\n\"sources\": [{{\"id\": \"s\", \"file\": \"s.mp4\"}}],\n\"clips\": [\n{t}\n] }}"
            )
        };
        for (t, line, part) in [
            ("{ \"clips\": [\n { \"track\": \"titel\" } ] }".to_string(), 2, "Did you mean \"titles\""),
            (clip(r#"{ "track": "titles", "at": 1, "length": 2 }"#), 4, "needs one of"),
            (clip(r#"{ "track": "titles", "text": "a", "at": 1.5, "length": 2 }"#), 4, "1.5s"),
            (clip(r#"{ "track": "titles", "text": "a", "length": 2 }"#), 4, "needs `at`"),
            (clip(r#"{ "track": "voice", "text": "a", "at": 0, "length": 2 }"#), 4, "cannot be on \"voice\""),
            (clip(r#"{ "track": "picture", "source": "z", "at": 0, "length": 2 }"#), 4, "no source \"z\""),
            (
                clip("{ \"id\": \"a\", \"track\": \"titles\", \"text\": \"a\", \"at\": 0, \"length\": 9 },\n{ \"id\": \"b\", \"track\": \"titles\", \"text\": \"b\", \"at\": 8, \"length\": 2 }"),
                5,
                "\"titles 2\"",
            ),
            (
                clip("{ \"id\": \"a\", \"track\": \"titles\", \"text\": \"a\", \"at\": 0, \"length\": 9 },\n{ \"id\": \"a\", \"track\": \"titles 2\", \"text\": \"b\", \"at\": 8, \"length\": 2 }"),
                5,
                "Two clips are called",
            ),
            ("{\n\"format\": \"bhippi.video/9\" }".into(), 2, "newer Bhippi"),
            ("{ \"a\": 1 }".into(), 1, "not a video"),
            ("{ \"tracks\": [\"picture\",\n\"overlay\"] }".into(), 2, "Only sound"),
            (
                "{ \"clips\": [], \"comps\": [\n{ \"id\": \"a\", \"clips\": [{ \"track\": \"picture\", \"comp\": \"a\", \"at\": 0, \"length\": 2 }] } ] }".into(),
                2,
                "contains itself",
            ),
        ] {
            let e = read(&t).unwrap_err();
            assert!(e.message.contains(part), "{t}\n{e}");
            assert_eq!(e.line, line, "{t}\n{e}");
        }
    }

    #[test]
    fn small_things_are_put_right_and_said() {
        let r = ok(r##"{
"sources": [{ "id": "s", "file": "s.mp4", "seconds": 2 }],
"clips": [
  { "id": "a", "track": "picture", "source": "s", "at": 0, "length": 90, "from": 30, "opacity": 1.5 },
  { "id": "b", "track": "picture", "source": "s", "at": 90, "length": 30, "from": 50, "scael": 2, "look": "embr" }
],
"transitions": [{ "between": ["b", "a"] }],
"notes": [{ "clip": "z", "say": "?" }]
}"##);
        let c = r.video.main.clip("a").unwrap();
        assert_eq!((c.from, c.length, c.value(Prop::Opacity, 0.0)), (0.0, 60, 1.0));
        assert_eq!(r.video.main.clip("b").unwrap().from, 30.0);
        let said: Vec<String> = r.hints.iter().map(|h| h.to_string()).collect();
        let all = said.join("\n");
        for part in [
            "Line 4: `opacity` goes from 0 to 1",
            "Line 5: `scael` is not known here and does nothing. Did you mean `scale`?",
            "Line 5: There is no look `embr`. Did you mean `ember`?",
            "asked for more than its source has",
            "Line 7: \"b\" and \"a\" do not touch",
            "Line 8: This note belongs to \"z\"",
        ] {
            assert!(all.contains(part), "{part} is missing in\n{all}");
        }
        // The unknown word is still in the file afterwards.
        assert!(write(&r.video).contains("\"scael\": 2"));
    }
}
