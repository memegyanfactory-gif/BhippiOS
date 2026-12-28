//! Clips, layers, comps and sources by the words people use for them: an ID,
//! a name, the start of a title, or a choice such as
//! `track=titles and longer than 4s`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::args::near as close_to;

use crate::doc::{Clip, Id, Kind, Place, TrackId, Video, What};
use crate::sum::{Here, Sum, Unit};
use crate::table::{self, Prop, Say};

/// Why something was not found, and what was probably meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miss {
    pub message: String,
    pub near: Vec<String>,
}

fn miss<T>(message: impl Into<String>, near: Vec<String>) -> Result<T, Miss> {
    Err(Miss { message: message.into(), near })
}

/// One layer, or all of a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer {
    pub kind: Kind,
    /// Set when it was named with its number, such as `titles 2`.
    pub one: Option<TrackId>,
}

/// One timeline of a video, to look things up in.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub video: &'a Video,
    pub place: &'a Place,
}

impl Look<'_> {
    /// Everything there is to read about a clip, in small letters.
    pub fn words(&self, c: &Clip) -> String {
        let mut out = String::new();
        let mut say = |t: &str| {
            out.push(' ');
            out.push_str(&t.to_lowercase());
        };
        say(&c.id);
        for s in [Say::Name, Say::Sub] {
            say(c.say(s).unwrap_or(""));
        }
        match &c.what {
            What::Text(t) => say(t),
            What::Source(s) => {
                if let Some(s) = self.video.source(s) {
                    say(&s.label());
                    say(s.origin.path());
                    say(&s.notes);
                }
            }
            What::Comp(k) => {
                say("comp");
                say(self.video.comp(k).map_or("", |c| &c.name));
            }
            What::Code(f) => say(f),
            What::Layer => say("layer"),
        }
        for e in &c.effects {
            say(table::effect(&e.kind).map_or(e.kind.trim_start_matches("own:"), |i| i.name));
        }
        out
    }

    /// The clip somebody means. A name that fits several is not guessed.
    pub fn clip(&self, name: &str) -> Result<Id, Miss> {
        let w = name.trim();
        if let Some(c) = self.place.clip(w) {
            return Ok(Arc::clone(&c.id));
        }
        let low = w.to_lowercase();
        if low.is_empty() {
            return miss("Say which clip", vec![]);
        }
        let label = |c: &Clip| self.video.label(c).to_lowercase();
        let steps: [&dyn Fn(&Clip) -> bool; 4] = [
            &|c| c.id.eq_ignore_ascii_case(w),
            &|c| label(c) == low,
            &|c| label(c).starts_with(&low),
            &|c| self.words(c).contains(&low),
        ];
        for fits in steps {
            let hits: Vec<_> = self.place.clips().filter(|(_, c)| fits(c)).collect();
            match hits[..] {
                [] => {}
                [(_, c)] => return Ok(Arc::clone(&c.id)),
                _ => {
                    let list: Vec<String> = hits
                        .iter()
                        .take(6)
                        .map(|(t, c)| format!("{} ({t}, {})", c.id, self.video.rate.short(c.at)))
                        .collect();
                    let more = if hits.len() > 6 { ", …" } else { "" };
                    return miss(
                        format!(
                            "{} clips fit \"{w}\": {}{more}. Take one by its ID, or all with where=\"has {w}\"",
                            hits.len(),
                            list.join(", ")
                        ),
                        vec![],
                    );
                }
            }
        }
        for (k, p) in self.video.places() {
            if !std::ptr::eq(p, self.place)
                && let Some(c) = p.clip(w)
            {
                let place = k.and_then(|k| self.video.comp(k)).map_or("main", |c| &c.name);
                return miss(format!("{} is in another place: in=\"{place}\"", c.id), vec![]);
            }
        }
        let names: Vec<String> = self
            .place
            .clips()
            .flat_map(|(_, c)| [c.id.to_string(), self.video.label(c)])
            .filter(|n| n.len() < 60)
            .collect();
        miss(format!("There is no clip \"{w}\""), close_to(w, names.iter().map(String::as_str)))
    }

    pub fn clips(&self, names: &[String]) -> Result<Vec<Id>, Miss> {
        // Many IDs at once are looked up in a list made once.
        let ids: HashMap<&str, &Id> = if names.len() > 8 {
            self.place.clips().map(|(_, c)| (&*c.id, &c.id)).collect()
        } else {
            HashMap::new()
        };
        let mut out: Vec<Id> = Vec::with_capacity(names.len());
        for n in names {
            let id = match ids.get(n.trim()) {
                Some(id) => Arc::clone(id),
                None => self.clip(n)?,
            };
            if names.len() > 1000 || !out.contains(&id) {
                out.push(id);
            }
        }
        Ok(out)
    }

    /// A layer by its word, its number or the name it was given.
    pub fn layer(&self, name: &str) -> Result<Layer, Miss> {
        let w = name.trim();
        if let Some(t) = self
            .place
            .tracks
            .iter()
            .find(|t| t.head.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(w)))
        {
            return Ok(Layer { kind: t.id.kind, one: Some(t.id) });
        }
        let mut words = w.split_whitespace();
        let first = words.next().unwrap_or("");
        let Some(kind) = Kind::read(first) else {
            let all = Kind::ALL.map(Kind::word);
            let near = close_to(first, all);
            let list = if near.is_empty() {
                format!(". There are: {}", all.join(", "))
            } else {
                String::new()
            };
            return miss(format!("There is no layer \"{w}\"{list}"), near);
        };
        let Some(no) = words.next() else {
            return Ok(Layer { kind, one: (kind == Kind::Picture).then_some(TrackId::PICTURE) });
        };
        match no.parse::<u32>() {
            Ok(no) if no >= 1 && words.next().is_none() => {
                if kind == Kind::Picture && no > 1 {
                    return miss("There is one main picture. More pictures go on overlay", vec![]);
                }
                Ok(Layer { kind, one: Some(TrackId { kind, no }) })
            }
            _ => miss(format!("There is no layer \"{w}\""), vec![]),
        }
    }

    /// The same, for a layer that has to be there.
    pub fn old_layer(&self, name: &str) -> Result<Layer, Miss> {
        let l = self.layer(name)?;
        match l.one {
            Some(id) if self.place.track(id).is_none() => {
                let top = TrackId { kind: l.kind, no: self.place.top(l.kind) };
                miss(format!("There is no layer \"{id}\". The highest one is \"{top}\""), vec![])
            }
            _ => Ok(l),
        }
    }

    /// Clips that fit a choice, in time: `track=titles 2 and longer than 4s`.
    pub fn pick(&self, choice: &str) -> Result<Vec<Id>, Miss> {
        let mut ways: Vec<Vec<Test>> = Vec::new();
        let mut key: Option<String> = None;
        for way in split_at_word(choice, "or") {
            let mut tests = Vec::new();
            for t in split_at_word(&way, "and") {
                let test = self.test(&t);
                // `source=camp or stars` means two sources.
                tests.push(match &key {
                    Some(k) if test.is_err() && compare(&t).is_none() => {
                        self.test(&format!("{k}={t}"))?
                    }
                    _ => test?,
                });
                if let Some((k, '=', _)) = compare(&t) {
                    key = Some(k.to_string());
                }
            }
            ways.push(tests);
        }
        if ways.iter().all(Vec::is_empty) {
            return miss("Say which clips, such as where=\"track=picture\"", vec![]);
        }
        let mut out: Vec<(i64, Id)> = self
            .place
            .clips()
            .filter(|(t, c)| ways.iter().any(|tests| tests.iter().all(|q| q(*t, c))))
            .map(|(_, c)| (c.at, Arc::clone(&c.id)))
            .collect();
        out.sort_by_key(|(at, _)| *at);
        Ok(out.into_iter().map(|(_, id)| id).collect())
    }

    /// A time as commands take it: `0:12.4`, `2s`, `40f`.
    pub fn time(&self, t: &str) -> Result<i64, Miss> {
        match Sum::read(t, Unit::Time(self.video.rate)) {
            Ok(s) => Ok(self.video.rate.frames(s.at(&Here::default()))),
            Err(e) => miss(e, vec![]),
        }
    }

    fn test(&self, text: &str) -> Result<Test<'_>, Miss> {
        let t = text.trim();
        let low = t.to_lowercase();
        if let Some(rest) = low.strip_prefix("not ") {
            let inner = self.test(&t[t.len() - rest.len()..])?;
            return Ok(Box::new(move |k, c| !inner(k, c)));
        }
        // What stands behind a word, in the letters it was written in.
        let after =
            |w: &str| low.strip_prefix(w).map(|r| t[t.len() - r.len()..].trim().to_string());
        let after = |w: &str| after(w).map(|s| s.trim_matches('"').to_string());
        match low.as_str() {
            "all" | "everything" => return Ok(Box::new(|_, _| true)),
            "comps" | "comp" => return Ok(Box::new(|_, c| c.comp().is_some())),
            "layers" | "effect layers" => return Ok(Box::new(|_, c| c.what == What::Layer)),
            "moving" | "moves" => return Ok(Box::new(|_, c| c.moves())),
            _ => {}
        }
        if let Some((key, op, value)) = compare(t) {
            let key = key.to_lowercase();
            let value = value.trim_matches('"');
            if op == '=' {
                match key.as_str() {
                    "track" | "layer" => {
                        let l = self.old_layer(value)?;
                        return Ok(Box::new(move |k, _| {
                            l.one.map_or(k.kind == l.kind, |o| o == k)
                        }));
                    }
                    "source" => {
                        let id = source(self.video, value)?;
                        return Ok(Box::new(move |_, c| c.source() == Some(&id)));
                    }
                    "comp" => {
                        let id = comp(self.video, value)?;
                        return Ok(Box::new(move |_, c| c.comp() == Some(&id)));
                    }
                    "effect" => {
                        let Some(e) = table::effect(value) else {
                            let all = table::EFFECTS.iter().map(|e| e.id);
                            return miss(
                                format!("There is no effect \"{value}\""),
                                close_to(value, all),
                            );
                        };
                        return Ok(Box::new(move |_, c| c.effect(e.id).is_some()));
                    }
                    _ => {}
                }
                if let Some(s) = Say::read(&key) {
                    let list = s.info().one_of;
                    let want = match table::by_name(list, value) {
                        Some(n) => n.id.to_string(),
                        None if list.is_empty() => value.to_lowercase(),
                        None => {
                            let near = close_to(value, list.iter().map(|n| n.id));
                            return miss(format!("There is no {key} \"{value}\""), near);
                        }
                    };
                    return Ok(Box::new(move |_, c| {
                        let has = c.say(s).unwrap_or(list.first().map_or("", |n| n.id));
                        has.eq_ignore_ascii_case(&want)
                    }));
                }
            }
            if let Some(p) = Prop::read(&key) {
                let Ok(v) = value.parse::<f64>() else {
                    return miss(format!("\"{value}\" is not a number"), vec![]);
                };
                return Ok(Box::new(move |_, c| {
                    let has = c.value(p, 0.0);
                    match op {
                        '=' => (has - v).abs() < 1e-6,
                        '>' => has > v,
                        _ => has < v,
                    }
                }));
            }
        }
        for (word, longer) in [("longer than ", true), ("shorter than ", false)] {
            if let Some(r) = after(word) {
                let n = self.time(&r)?;
                return Ok(Box::new(move |_, c| if longer { c.length > n } else { c.length < n }));
            }
        }
        if let Some(r) = after("from ") {
            let Some((a, b)) = r.split_once(" to ") else {
                return miss("Write from 0:10 to 0:20", vec![]);
            };
            let (a, b) = (self.time(a)?, self.time(b)?);
            return Ok(Box::new(move |_, c| c.at < b && c.end() > a));
        }
        if let Some(r) = after("after ") {
            let n = self.time(&r)?;
            return Ok(Box::new(move |_, c| c.at >= n));
        }
        if let Some(r) = after("before ") {
            let n = self.time(&r)?;
            return Ok(Box::new(move |_, c| c.end() <= n));
        }
        if let Some(r) = after("at ") {
            let n = self.time(&r)?;
            return Ok(Box::new(move |_, c| c.at <= n && c.end() > n));
        }
        for w in ["has ", "with "] {
            if let Some(r) = after(w) {
                let r = r.to_lowercase();
                return Ok(Box::new(move |_, c| self.words(c).contains(&r)));
            }
        }
        miss(
            format!(
                "\"{t}\" is not clear. Use track=picture, source=lake, longer than 4s, look=ember, has fire, after 0:20, from 0:10 to 0:20, volume > 0.5, comps, all, with `and`, `or`, `not`"
            ),
            vec![],
        )
    }
}

type Test<'a> = Box<dyn Fn(TrackId, &Clip) -> bool + 'a>;

/// `volume > 0.8` in its three parts.
fn compare(t: &str) -> Option<(&str, char, &str)> {
    let i = t.find(['=', '<', '>'])?;
    let key = t[..i].trim();
    let op = t[i..].chars().next()?;
    let plain = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    plain.then(|| (key, op, t[i + 1..].trim()))
}

/// Parts between a word such as `and`, outside quotes.
fn split_at_word(t: &str, at: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    let mut quoted = false;
    for word in t.split_whitespace() {
        if !quoted && word.eq_ignore_ascii_case(at) {
            out.push(String::new());
            continue;
        }
        if word.matches('"').count() % 2 == 1 {
            quoted = !quoted;
        }
        if let Some(last) = out.last_mut() {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(word);
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

/// Where something happens: `main` (none), or a comp by its name.
pub fn place(v: &Video, name: &str) -> Result<Option<Id>, Miss> {
    match name.trim().to_lowercase().as_str() {
        "main" | "video" => Ok(None),
        _ => comp(v, name).map(Some),
    }
}

pub fn comp(v: &Video, name: &str) -> Result<Id, Miss> {
    let w = name.trim();
    if let Some(c) = v.comp(w) {
        return Ok(Arc::clone(&c.id));
    }
    if let Some(c) = v.comps.iter().find(|c| c.name.eq_ignore_ascii_case(w)) {
        return Ok(Arc::clone(&c.id));
    }
    if v.comps.is_empty() {
        return miss(format!("There is no comp \"{w}\". comp_make puts clips into one"), vec![]);
    }
    let near = close_to(w, v.comps.iter().map(|c| c.name.as_str()));
    let list: Vec<&str> = v.comps.iter().take(8).map(|c| c.name.as_str()).collect();
    let list =
        if near.is_empty() { format!(". There are: {}", list.join(", ")) } else { String::new() };
    miss(format!("There is no comp \"{w}\"{list}"), near)
}

/// A source by its ID, its name or its file.
pub fn source(v: &Video, name: &str) -> Result<Id, Miss> {
    let w = name.trim();
    if let Some(s) = v.source(w) {
        return Ok(Arc::clone(&s.id));
    }
    let low = w.to_lowercase().replace('\\', "/");
    let hits: Vec<_> = v
        .sources
        .iter()
        .filter(|s| {
            let p = s.origin.path().to_lowercase().replace('\\', "/");
            s.label().to_lowercase() == low || p == low || p.ends_with(&format!("/{low}"))
        })
        .collect();
    match hits[..] {
        [s] => return Ok(Arc::clone(&s.id)),
        [] => {}
        _ => {
            let list: Vec<&str> = hits.iter().map(|s| &*s.id).collect();
            return miss(
                format!("Several sources are called \"{w}\": {}", list.join(", ")),
                vec![],
            );
        }
    }
    let names: Vec<String> = v.sources.iter().flat_map(|s| [s.id.to_string(), s.label()]).collect();
    miss(format!("There is no source \"{w}\""), close_to(w, names.iter().map(String::as_str)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video() -> Video {
        crate::file::read(
            r#"{ "sources": [{ "id": "lake", "file": "media/lake.mp4", "notes": "Dusk, birds" }],
  "tracks": ["subtitles", "titles 2", "titles", "overlay", { "id": "voice", "name": "Narrator" }],
  "clips": [
    { "id": "lake-1", "track": "picture", "source": "lake", "at": 0, "length": 135, "look": "ember" },
    { "id": "lake-2", "track": "picture", "source": "lake", "at": 135, "length": 60, "scale": 1.5 },
    { "id": "night", "track": "picture", "comp": "c1", "at": 195, "length": 60 },
    { "id": "t1", "track": "titles", "text": "DUSK CAMP", "at": 30, "length": 60 },
    { "id": "t2", "track": "titles 2", "text": "Salt and pepper", "at": 40, "length": 150, "effects": [{ "kind": "glow" }] },
    { "id": "v1", "track": "voice", "source": "lake", "at": 0, "length": 60 }
  ],
  "comps": [{ "id": "c1", "name": "Night scene", "clips": [{ "id": "in-1", "track": "titles", "text": "Deep", "at": 0, "length": 60 }] }] }"#,
        )
        .unwrap()
        .video
    }

    #[test]
    fn clips_by_what_people_call_them() {
        let v = video();
        let l = Look { video: &v, place: &v.main };
        for (name, id) in [
            ("lake-2", "lake-2"),
            ("dusk", "t1"),
            ("DUSK CAMP", "t1"),
            ("Night scene", "night"),
            ("pepper", "t2"),
        ] {
            assert_eq!(l.clip(name).as_deref(), Ok(id), "{name}");
        }
        let e = l.clip("lake").unwrap_err();
        assert!(
            e.message.contains("3 clips fit") && e.message.contains("lake-2 (picture, 0:04.5)"),
            "{e:?}"
        );
        assert_eq!(l.clip("lake-3").unwrap_err().near.first().map(String::as_str), Some("lake-1"));
        assert!(l.clip("in-1").unwrap_err().message.contains("in=\"Night scene\""));
        assert_eq!(comp(&v, "night SCENE").as_deref(), Ok("c1"));
        assert_eq!(source(&v, "lake.mp4").as_deref(), Ok("lake"));
    }

    #[test]
    fn choices() {
        let v = video();
        let l = Look { video: &v, place: &v.main };
        for (q, want) in [
            ("track=picture", "lake-1 lake-2 night"),
            ("track=titles", "t1 t2"),
            ("track=titles 2", "t2"),
            ("track=titles 1", "t1"),
            ("track=narrator", "v1"),
            ("track=picture and longer than 2s", "lake-1"),
            ("shorter than 61f and not track=voice", "t1 lake-2 night"),
            ("look=ember", "lake-1"),
            ("source=lake", "lake-1 v1 lake-2"),
            ("comps", "night"),
            ("has \"salt and pepper\"", "t2"),
            ("effect=glow", "t2"),
            ("scale > 1", "lake-2"),
            ("after 0:04", "lake-2 night"),
            ("before 0:03", "t1 v1"),
            ("at 0:05", "t2 lake-2"),
            ("from 0:06 to 0:07", "t2 lake-2 night"),
        ] {
            let got = l.pick(q).unwrap_or_else(|e| panic!("{q}: {e:?}"));
            let mut got: Vec<&str> = got.iter().map(|i| &**i).collect();
            let mut want: Vec<&str> = want.split(' ').collect();
            got.sort_unstable();
            want.sort_unstable();
            assert_eq!(got, want, "{q}");
        }
        for (q, part) in [
            ("track=titel", "no layer"),
            ("track=titles 7", "highest one is \"titles 2\""),
            ("nonsense", "not clear"),
            ("look=embr", "no look"),
        ] {
            let e = l.pick(q).unwrap_err();
            assert!(e.message.contains(part), "{q}: {e:?}");
        }
        assert_eq!(l.pick("look=embr").unwrap_err().near, ["ember"]);
        // `or`, also without saying the same word again; `and` binds more.
        let ids = |q: &str| -> Vec<String> {
            l.pick(q)
                .unwrap_or_else(|e| panic!("{q}: {e:?}"))
                .iter()
                .map(|i| i.to_string())
                .collect()
        };
        assert_eq!(ids("track=titles or comps"), ["t1", "t2", "night"]);
        assert_eq!(ids("track=voice or titles"), ["v1", "t1", "t2"]);
        assert_eq!(
            ids("track=titles and has pepper or track=picture and scale > 1"),
            ["t2", "lake-2"]
        );
        assert_eq!(l.pick("source=lake or lke").unwrap_err().near, ["lake"]);
    }
}
