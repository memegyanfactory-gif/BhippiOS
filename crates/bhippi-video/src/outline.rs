//! The timeline in words, for agents (video plan §13.2, `video_read`).
//!
//! A clip is one line, written with the words commands take: what an agent
//! reads there is what it may write. A video with many clips is told as an
//! outline first (its layers, how much is on them, where they are crowded),
//! then any part of it, and what changed since a step.

use std::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use bhippi_geom::CommandError;

use crate::args::error;
use crate::doc::{
    Clip, Ease, Effect, Id, Key, Kind, Num, Place, Source, Tie, Track, TrackId, Video, What,
};
use crate::find::{Look, Miss};
use crate::history::{History, StepId};
use crate::json::{number, quote};
use crate::merge;
use crate::table;
use crate::time::Rate;

/// Up to this many clips are told at once; more come as an outline.
const WHOLE: usize = 70;
/// At most this many clips in one answer.
const MOST: usize = 160;
/// So many comps, sources or steps are named before the rest is counted.
const NAMED: usize = 40;
/// More keyframes of one value than this are only summed up.
const KEYS: usize = 12;

/// Which part of a timeline is asked for. All of it is in the words commands
/// take: `titles 2`, `0:10`, `track=picture and longer than 4s`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ask<'a> {
    pub track: Option<&'a str>,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub pick: Option<&'a str>,
}

impl Ask<'_> {
    fn is_all(&self) -> bool {
        self.track.is_none() && self.from.is_none() && self.to.is_none() && self.pick.is_none()
    }
}

fn wrong(key: &str, m: Miss) -> CommandError {
    let mut e = error("not_found", format!("video_read {key}"), m.message, "");
    e.fix = m.near.first().map_or_else(
        || "video_read without settings shows what is there.".into(),
        |n| format!("{key}={}", said(n)),
    );
    e.did_you_mean = m.near;
    e
}

/// The timeline of the main video or of a comp, in words.
pub fn read(v: &Video, comp: Option<&str>, ask: &Ask<'_>) -> Result<String, CommandError> {
    let comp = match comp {
        None => None,
        Some(name) => crate::find::place(v, name).map_err(|m| wrong("in", m))?,
    };
    let place = v.place(comp.as_deref()).unwrap_or(&v.main);
    let mut out = head(v, comp.as_deref(), place);
    let count = place.count();
    if ask.is_all() && count > WHOLE {
        outline(&mut out, place, v.rate);
        rest(&mut out, v, comp.as_deref(), place);
        return Ok(out);
    }
    part(&mut out, v, place, ask)?;
    if ask.is_all() {
        rest(&mut out, v, comp.as_deref(), place);
    }
    Ok(out)
}

fn head(v: &Video, comp: Option<&str>, place: &Place) -> String {
    let name = match comp.and_then(|c| v.comp(c)) {
        Some(c) => format!("comp {} of {}", said(&c.name), said(&v.name)),
        None => v.name.clone(),
    };
    let [w, h] = v.size;
    let fps = (v.rate.per_second() * 1000.0).round() / 1000.0;
    format!("{name}: {w}x{h}, {} fps, {}\n", number(fps), v.rate.short(place.end()))
}

// ----- the outline of a large one -----

fn outline(out: &mut String, place: &Place, rate: Rate) {
    let layers = place.tracks.iter().filter(|t| !t.clips.is_empty()).count();
    let _ = writeln!(out, "{}, {}\n", many(layers, "layer"), many(place.count(), "clip"));
    for kind in Kind::ALL {
        let tracks: Vec<_> =
            place.tracks.iter().filter(|t| t.id.kind == kind && !t.clips.is_empty()).collect();
        if tracks.is_empty() {
            continue;
        }
        let clips: usize = tracks.iter().map(|t| t.clips.len()).sum();
        let _ = write!(
            out,
            "{:<10} {:>10} {:>12}",
            kind.word(),
            many(tracks.len(), "layer"),
            many(clips, "clip")
        );
        let (most, at) = crowd(&tracks);
        if most > 1 {
            let _ = write!(out, "   at most {most} at once, at {}", rate.short(at));
        }
        out.push('\n');
    }
    let busy = place.tracks.iter().filter(|t| !t.clips.is_empty()).max_by_key(|t| t.clips.len());
    out.push_str("\nOne part of it:\n");
    if let Some(t) = busy {
        let _ = writeln!(out, "video_read track={}", said(&t.id.to_string()));
    }
    let (_, at) = crowd(&place.tracks.iter().collect::<Vec<_>>());
    let from = (at - rate.frames(2.0)).max(0);
    let _ = writeln!(
        out,
        "video_read from={} to={}",
        rate.short(from),
        rate.short(from + rate.frames(4.0))
    );
}

/// How many clips there are at the same time at most, and where first.
fn crowd(tracks: &[&Arc<Track>]) -> (usize, i64) {
    let mut edges: Vec<(i64, i32)> =
        tracks.iter().flat_map(|t| &t.clips).flat_map(|c| [(c.at, 1), (c.end(), -1)]).collect();
    // What ends makes room for what starts at the same moment.
    edges.sort_unstable();
    let (mut now, mut most, mut at) = (0, 0, 0);
    for (f, step) in edges {
        now += step;
        if now > most {
            (most, at) = (now, f);
        }
    }
    (usize::try_from(most).unwrap_or(0), at)
}

// ----- clips, one by one -----

fn part(out: &mut String, v: &Video, place: &Place, ask: &Ask<'_>) -> Result<(), CommandError> {
    let look = Look { video: v, place };
    let time = |key: &str, t: Option<&str>| match t {
        Some(t) => look.time(t).map(Some).map_err(|m| wrong(key, m)),
        None => Ok(None),
    };
    let from = time("from", ask.from)?.unwrap_or(0);
    let to = time("to", ask.to)?.unwrap_or(i64::MAX);
    let layer = match ask.track {
        Some(t) => Some(look.old_layer(t).map_err(|m| wrong("track", m))?),
        None => None,
    };
    let picked: Option<HashSet<Id>> = match ask.pick {
        Some(p) => Some(look.pick(p).map_err(|m| wrong("where", m))?.into_iter().collect()),
        None => None,
    };
    let groups = groups(place);
    let (mut told, mut left) = (0, 0);
    let mut line = String::new();
    for t in &place.tracks {
        let fits = |l: crate::find::Layer| l.kind == t.id.kind && l.one.is_none_or(|o| o == t.id);
        if layer.is_some_and(|l| !fits(l)) {
            continue;
        }
        let clips: Vec<&Arc<Clip>> = t
            .between(from, to)
            .iter()
            .filter(|c| picked.as_ref().is_none_or(|p| p.contains(&c.id)))
            .collect();
        // Without a clip a layer is only worth a word when it was asked for
        // or has settings of its own.
        let plain = t.head.is_plain() && layer.is_none_or(|l| l.one.is_none());
        if clips.is_empty() && (plain || picked.is_some()) {
            continue;
        }
        if told >= MOST {
            left += clips.len();
            continue;
        }
        let _ = writeln!(out, "\n{}", layer_line(t));
        if clips.is_empty() {
            out.push_str("  nothing on it\n");
        }
        let mut end = None;
        for c in &clips {
            if told >= MOST {
                left += 1;
                continue;
            }
            // Where nothing is on the main picture the video is black.
            let gap = end.unwrap_or(0);
            if t.id.kind == Kind::Picture && picked.is_none() && c.at > gap && gap >= from {
                let _ = writeln!(
                    out,
                    "  {} {} (gap, nothing here)",
                    v.rate.short(gap),
                    long(v.rate, c.at - gap)
                );
            }
            end = Some(c.end());
            line.clear();
            clip_line(&mut line, v, t, c, &groups);
            let _ = writeln!(out, "  {line}");
            told += 1;
        }
    }
    if left > 0 {
        let _ =
            writeln!(out, "\nand {left} more. Ask for less at a time with track=, from= and to=.");
    }
    if told == 0 {
        let any = if ask.is_all() { "Nothing is on it yet." } else { "No clip is there." };
        let _ = writeln!(out, "\n{any}");
    }
    Ok(())
}

/// `titles 2 "Names" (hidden, locked)`.
fn layer_line(t: &Track) -> String {
    let h = &t.head;
    let mut out = t.id.to_string();
    if let Some(n) = &h.name {
        out.push(' ');
        quote(&mut out, n);
    }
    let set = settings_of(t);
    if !set.is_empty() {
        let _ = write!(out, " ({})", set.join(", "));
    }
    out
}

fn settings_of(t: &Track) -> Vec<String> {
    let h = &t.head;
    let mut set: Vec<String> =
        [(h.hidden, "hidden"), (h.muted, "muted"), (h.solo, "solo"), (h.locked, "locked")]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, w)| (*w).to_string())
            .collect();
    set.extend(h.volume.map(|v| format!("volume={}", short(v))));
    set.extend(h.duck.map(|d| format!("goes down by {} dB under a voice", short(d.abs()))));
    set
}

/// Clips that move together, by the word they share.
fn groups(place: &Place) -> HashMap<Id, Vec<Id>> {
    let mut out: HashMap<Id, Vec<Id>> = HashMap::new();
    for (_, c) in place.clips() {
        if let Some(l) = &c.link {
            out.entry(Arc::clone(l)).or_default().push(Arc::clone(&c.id));
        }
    }
    out
}

/// The clips that move together with this one.
fn others<'a>(groups: &'a HashMap<Id, Vec<Id>>, c: &Clip) -> Vec<&'a str> {
    let all = c.link.as_ref().and_then(|l| groups.get(l));
    all.into_iter().flatten().filter(|i| **i != c.id).map(|i| &**i).collect()
}

fn moves_with(others: &[&str]) -> Option<String> {
    match others.len() {
        0 => None,
        1..=4 => Some(format!("moves with {}", others.join(", "))),
        n => Some(format!("moves with {n} others")),
    }
}

/// `0:04 4.5s lake source=lake speed=1.5 look=ember`.
fn clip_line(out: &mut String, v: &Video, t: &Track, c: &Clip, groups: &HashMap<Id, Vec<Id>>) {
    let _ = write!(out, "{} {} {}", v.rate.short(c.at), long(v.rate, c.length), c.id);
    for f in facts(v, c) {
        out.push(' ');
        out.push_str(&f.text);
    }
    if let Some(with) = moves_with(&others(groups, c)) {
        let _ = write!(out, " ({with})");
    }
    if let Some(x) = t.transitions.iter().find(|x| x.between[1] == c.id) {
        let _ = write!(out, " ({} {} from {})", x.kind, long(v.rate, x.length), x.between[0]);
    }
}

/// One clip with the layer it is on, as it is told with the others:
/// `picture: 0:04 4.5s lake source=lake`.
pub fn clip(v: &Video, id: &str) -> Option<String> {
    let (place, (t, c)) = v.places().find_map(|(_, p)| Some((p, p.find(id)?)))?;
    let track = place.tracks.get(t)?;
    let mut out = format!("{}: ", track.id);
    clip_line(&mut out, v, track, track.clips.get(c)?, &groups(place));
    Some(out)
}

/// One thing that is to be said about a clip. Two clips are compared by it.
#[derive(Debug, PartialEq)]
struct Fact {
    key: String,
    text: String,
}

/// All that is not as usual on a clip.
fn facts(v: &Video, c: &Clip) -> Vec<Fact> {
    let rate = v.rate;
    let mut out: Vec<Fact> = Vec::new();
    let mut add = |key: &str, text: String| out.push(Fact { key: key.into(), text });
    match &c.what {
        What::Source(s) => add("source", format!("source={}", said(s))),
        What::Text(t) => {
            let mut q = String::new();
            quote(&mut q, &cut(t, 160));
            add("text", q);
        }
        What::Comp(k) => {
            let (name, inside) = v.comp(k).map_or_else(
                || (k.to_string(), String::new()),
                |k| {
                    let n = k.place.tracks.iter().filter(|t| !t.clips.is_empty()).count();
                    let clips = many(k.place.count(), "clip");
                    (k.name.clone(), format!(" ({}, {clips} inside)", many(n, "layer")))
                },
            );
            add("comp", format!("comp={}{inside}", said(&name)));
        }
        What::Code(f) => add("code", format!("code={}", said(f))),
        What::Layer => add("layer", "effect layer".into()),
    }
    if let Some(t) = &c.tied {
        add("at", format!("at={}", tie(v, c, t)));
    }
    if c.from != 0.0 {
        add("from", format!("from={}", seconds(rate, c.from)));
    }
    if c.reverse {
        add("reverse", "reverse=true".into());
    }
    for (s, t) in &c.says {
        let mut q = String::new();
        if matches!(s, table::Say::Name | table::Say::Sub) {
            quote(&mut q, &cut(t, 80));
        } else {
            q = said(t);
        }
        add(s.name(), format!("{}={q}", s.name()));
    }
    for (p, n) in &c.nums {
        add(p.name(), format!("{}={}", p.name(), num(rate, n)));
    }
    for (name, f) in [("fade_in", c.fade_in), ("fade_out", c.fade_out)] {
        if f > 0 {
            add(name, format!("{name}={}", long(rate, f)));
        }
    }
    for e in &c.effects {
        add(&e.kind, effect(rate, e));
    }
    if !c.words.is_empty() {
        add("words", format!("({} spoken with times)", many(c.words.len(), "word")));
    }
    out
}

/// `1.5`, or keyframes as `key_set` takes them: `[[0, 1], [2s, 1.2, snap]]`.
fn num(rate: Rate, n: &Num) -> String {
    let k = match n {
        Num::Still(v) => return short(*v),
        Num::Keys(k) => k,
    };
    if k.len() > KEYS {
        let edge = |q: &Key| format!("{} at {}", short(q.value), long(rate, q.at));
        let (low, high) =
            k.iter().fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.value), b.max(q.value)));
        return format!(
            "({} keyframes, {} to {}, between {} and {})",
            k.len(),
            edge(&k[0]),
            edge(&k[k.len() - 1]),
            short(low),
            short(high)
        );
    }
    let keys = k.iter().map(|q| {
        let ease = match q.ease {
            Ease::Smooth => String::new(),
            Ease::Curve(c) => format!(", [{}]", c.map(short).join(", ")),
            e => format!(", {}", e.word()),
        };
        let at = if q.at == 0 { "0".into() } else { long(rate, q.at) };
        format!("[{at}, {}{ease}]", short(q.value))
    });
    format!("[{}]", keys.collect::<Vec<_>>().join(", "))
}

/// `glow=0.4`, or `wave(amount=0.3 size=0.2)`.
fn effect(rate: Rate, e: &Effect) -> String {
    let first = table::effect(&e.kind).and_then(|i| i.knobs.first()).map(|k| k.name);
    let off = if e.off { " (off)" } else { "" };
    match &e.nums[..] {
        [] => format!("{}{off}", e.kind),
        [(k, n)] if first == Some(&**k) => format!("{}={}{off}", e.kind, num(rate, n)),
        all => {
            let all = all.iter().map(|(k, n)| format!("{k}={}", num(rate, n)));
            format!("{}({}){off}", e.kind, all.collect::<Vec<_>>().join(" "))
        }
    }
}

/// What a clip hangs on, as `at=` takes it.
fn tie(v: &Video, c: &Clip, t: &Tie) -> String {
    let by = match t.by() {
        0 => String::new(),
        n => format!("{n:+}f"),
    };
    match t {
        Tie::After { clip, .. } => format!("after:{clip}{by}"),
        Tie::With { clip, .. } => format!("with:{clip}{by}"),
        Tie::Word { word, clip, nth, .. } => {
            let nth = if *nth > 1 { format!(", {nth}") } else { String::new() };
            format!("on:word(\"{word}\"{nth}){by} in {clip}")
        }
        Tie::Marker { marker, .. } => {
            // Markers stand beside the clip, in the main video or in its comp.
            let place = v.places().find(|(_, p)| p.clip(&c.id).is_some()).map(|(_, p)| p);
            let name = place
                .and_then(|p| p.markers.iter().find(|m| m.id == *marker))
                .map_or(&**marker, |m| &m.name);
            format!("marker:\"{name}\"{by}")
        }
    }
}

// ----- what else there is -----

fn rest(out: &mut String, v: &Video, comp: Option<&str>, place: &Place) {
    if !place.markers.is_empty() {
        let all = place.markers.iter().take(NAMED).map(|m| {
            let mut name = String::new();
            quote(&mut name, &m.name);
            format!("{name} {}", v.rate.short(m.at))
        });
        let more = match place.markers.len().saturating_sub(NAMED) {
            0 => String::new(),
            n => format!(", and {n} more"),
        };
        let _ = writeln!(out, "\nmarkers: {}{more}", all.collect::<Vec<_>>().join(", "));
    }
    let open: Vec<_> = place.notes.iter().filter(|n| !n.done).collect();
    if !open.is_empty() {
        let _ = writeln!(out, "\nnotes to work on (note_done ID ticks one off)");
        for n in open.iter().take(NAMED) {
            let on = n.clip.as_ref().map_or_else(String::new, |c| format!(" on {c}"));
            let mut say = String::new();
            quote(&mut say, &cut(&n.say, 400));
            let drawn = crate::marks::said(&crate::marks::all(&n.marks));
            let marks =
                if drawn.is_empty() { drawn } else { format!(". Drawn on the picture: {drawn}") };
            let at = v.rate.short(place.when(n));
            let _ = writeln!(out, "  {} {at}{on}, {}: {say}{marks}", n.id, n.by);
        }
        if open.len() > NAMED {
            let _ = writeln!(out, "  and {} more", open.len() - NAMED);
        }
    }
    let others: Vec<_> = v.comps.iter().filter(|c| Some(&*c.id) != comp).collect();
    if !others.is_empty() {
        let _ = writeln!(out, "\ncomps");
        let uses = uses(v);
        for c in others.iter().take(NAMED) {
            let layers = c.place.tracks.iter().filter(|t| !t.clips.is_empty()).count();
            let used = match uses.get(&*c.id).copied().unwrap_or(0) {
                0 => "not used yet".to_string(),
                1 => "used once".to_string(),
                n => format!("used {n} times"),
            };
            let _ = writeln!(
                out,
                "  {}: {}, {}, {}, {used}",
                said(&c.name),
                many(layers, "layer"),
                many(c.place.count(), "clip"),
                v.rate.short(c.place.end())
            );
        }
        if others.len() > NAMED {
            let _ = writeln!(out, "  and {} more", others.len() - NAMED);
        }
        let _ = writeln!(out, "one of them: video_read in={}", said(&others[0].name));
    }
    if comp.is_none() && !v.sources.is_empty() {
        out.push('\n');
        out.push_str(&sources(v, 24));
    }
}

/// How often each comp is shown, anywhere.
fn uses(v: &Video) -> HashMap<&str, usize> {
    let mut out: HashMap<&str, usize> = HashMap::new();
    for (_, p) in v.places() {
        for (_, c) in p.clips() {
            if let What::Comp(k) = &c.what {
                *out.entry(k).or_default() += 1;
            }
        }
    }
    out
}

/// The files a video is made from, those that are used first.
pub fn sources(v: &Video, most: usize) -> String {
    let mut used: HashMap<&str, usize> = HashMap::new();
    for (_, p) in v.places() {
        for (_, c) in p.clips() {
            if let What::Source(s) = &c.what {
                *used.entry(s).or_default() += 1;
            }
        }
    }
    let count = |s: &Source| used.get(&*s.id).copied().unwrap_or(0);
    let mut all: Vec<&Arc<Source>> = v.sources.iter().collect();
    all.sort_by_key(|s| count(s) == 0);
    let mut out = String::from("sources\n");
    for s in all.iter().take(most) {
        out.push_str("  ");
        source_line(&mut out, s);
        if count(s) == 0 {
            out.push_str(", not used yet");
        }
        if !s.notes.is_empty() {
            let _ = write!(out, ". {}", cut(&s.notes.replace('\n', " "), 200));
        }
        out.push('\n');
    }
    if all.len() > most {
        let _ = writeln!(out, "  and {} more", all.len() - most);
    }
    out
}

/// `lake media/lake.mp4, 30s, 1920x1080, with sound`.
fn source_line(out: &mut String, s: &Source) {
    let _ = write!(out, "{} {}", s.id, said(s.origin.path()));
    let f = &s.facts;
    if s.unknown() {
        out.push_str(", not looked at yet");
    }
    if let Some(t) = f.seconds {
        let _ = write!(out, ", {}s", short(t));
    } else if s.has_picture() && !s.unknown() {
        out.push_str(", a still");
    }
    if let Some([w, h]) = f.picture {
        let _ = write!(out, ", {w}x{h}");
    }
    if f.sound {
        out.push_str(if f.picture.is_some() { ", with sound" } else { ", sound" });
    }
    if let Some(n) = &s.name {
        let _ = write!(out, ", called {}", said(n));
    }
}

// ----- what changed -----

/// What is different since a step, and who did it: for an agent that comes
/// back to a video others worked on.
pub fn since(h: &mut History, id: StepId) -> Result<String, CommandError> {
    let now = Arc::clone(h.video());
    let Some(old) = h.at(id) else {
        return Err(error(
            "not_found",
            "video_read since",
            format!("Step {id} is not known any more."),
            "video_read without since= shows all of it.",
        ));
    };
    let mut out = String::new();
    let after: Vec<_> = h.path().take_while(|s| s.id != id && s.after.is_some()).collect();
    let on_the_way = h.path().any(|s| s.id == id);
    if !on_the_way {
        let _ = writeln!(out, "Step {id} belongs to another version. What is different now:");
    } else if after.is_empty() {
        return Ok(format!("Nothing changed since step {id}.\n"));
    } else {
        let _ = writeln!(
            out,
            "{} since step {id}, the last one is {}",
            many(after.len(), "step"),
            h.head()
        );
        for s in after.iter().rev().take(NAMED) {
            let _ = writeln!(out, "  {} {}: {}", s.id, s.who.name, cut(&s.label, 120));
        }
        if after.len() > NAMED {
            let _ = writeln!(out, "  and {} more", after.len() - NAMED);
        }
    }
    let differs = compare(&old, &now);
    out.push_str(if differs.is_empty() { "\nIt is the same as it was.\n" } else { &differs });
    Ok(out)
}

/// What is different from one video to the other, in words. Empty when
/// nothing is.
pub fn compare(old: &Video, new: &Video) -> String {
    let mut out = String::new();
    let mut whole: Vec<String> = Vec::new();
    let mut set = |name: &str, a: String, b: String| {
        if a != b {
            whole.push(format!("{name} {a} → {b}"));
        }
    };
    set("name", said(&old.name), said(&new.name));
    let size = |v: &Video| format!("{}x{}", v.size[0], v.size[1]);
    set("size", size(old), size(new));
    set("fps", short(old.rate.per_second()), short(new.rate.per_second()));
    set("background", old.background.clone(), new.background.clone());
    set("subtitle style", old.subtitles.clone(), new.subtitles.clone());
    let place = |v: &Video| v.subtitles_at.map_or_else(|| "usual".into(), short);
    set("subtitles at", place(old), place(new));
    let loud = |v: &Video| v.loudness.map_or_else(|| "not set".into(), short);
    set("loudness", loud(old), loud(new));
    if !whole.is_empty() {
        let _ = writeln!(out, "\nthe video: {}", whole.join(", "));
    }

    let ids = |v: &Video| -> HashSet<Id> { v.sources.iter().map(|s| Arc::clone(&s.id)).collect() };
    names(&mut out, "sources", &ids(old), &ids(new));
    let other = |s: &&Arc<Source>| old.source(&s.id).is_some_and(|o| o != *s);
    for s in new.sources.iter().filter(other).take(NAMED) {
        out.push_str("\nsource changed: ");
        source_line(&mut out, s);
        out.push('\n');
    }
    let comps =
        |v: &Video| -> HashSet<Id> { v.comps.iter().map(|c| said(&c.name).into()).collect() };
    names(&mut out, "comps", &comps(old), &comps(new));

    let (was, is) = (merge::changed(old, new), merge::changed(new, old));
    let mut places: Vec<Option<&Id>> = new.places().map(|(k, _)| k).collect();
    places.extend(
        old.comps
            .iter()
            .map(|c| Some(&c.id))
            .filter(|c| !new.comps.iter().any(|n| Some(&n.id) == *c)),
    );
    for k in places {
        let mut text = String::new();
        one_place(&mut text, (old, new), k, &was, &is);
        if text.is_empty() {
            continue;
        }
        let comp = k.and_then(|k| new.comp(k).or_else(|| old.comp(k)));
        match comp {
            Some(c) => {
                let _ = write!(out, "\nin comp {}{text}", said(&c.name));
            }
            None => out.push_str(&text),
        }
    }
    out
}

/// `sources: new fire, birds; gone water`.
fn names(out: &mut String, what: &str, old: &HashSet<Id>, new: &HashSet<Id>) {
    let list = |a: &HashSet<Id>, b: &HashSet<Id>| {
        let mut l: Vec<&str> = a.difference(b).map(|s| &**s).collect();
        l.sort_unstable();
        let more = l.len().saturating_sub(12);
        l.truncate(12);
        let mut t = l.join(", ");
        if more > 0 {
            let _ = write!(t, " and {more} more");
        }
        t
    };
    let (more, less) = (list(new, old), list(old, new));
    let mut said = Vec::new();
    if !more.is_empty() {
        said.push(format!("new {more}"));
    }
    if !less.is_empty() {
        said.push(format!("gone {less}"));
    }
    if !said.is_empty() {
        let _ = writeln!(out, "\n{what}: {}", said.join("; "));
    }
}

type Changed = HashMap<Id, (merge::Where, Arc<Clip>)>;

fn one_place(
    out: &mut String,
    (old, new): (&Video, &Video),
    comp: Option<&Id>,
    was: &Changed,
    is: &Changed,
) {
    let here = |l: &Changed| -> Vec<(TrackId, Arc<Clip>)> {
        let mut all: Vec<_> = l
            .values()
            .filter(|((k, _), _)| k.as_ref() == comp)
            .map(|((_, t), c)| (*t, Arc::clone(c)))
            .collect();
        all.sort_by(|(t, a), (u, b)| (a.at, t, &a.id).cmp(&(b.at, u, &b.id)));
        all
    };
    let rate = new.rate;
    let groups = |v: &Video| v.place(comp.map(|k| &**k)).map(groups).unwrap_or_default();
    let (before, after) = (LazyCell::new(|| groups(old)), LazyCell::new(|| groups(new)));
    let (mut fresh, mut other, mut only) = (Vec::new(), Vec::new(), Vec::new());
    for (t, c) in here(is) {
        match was.get(&c.id) {
            Some(((k, u), o)) if k.as_ref() == comp => {
                let mut words = differs((old, o, *u), (new, &c, t));
                if o.link != c.link {
                    let now = others(&after, &c);
                    if others(&before, o) != now {
                        words.push(moves_with(&now).unwrap_or_else(|| "moves alone".into()));
                    }
                }
                if !words.is_empty() && o.at != c.at {
                    words.insert(0, format!("was at {}", old.rate.short(o.at)));
                }
                let words = words.join(", ");
                if words.is_empty() {
                    let by = c.at - o.at;
                    if by != 0 {
                        only.push((by, c));
                    }
                } else {
                    other.push(format!("{} ({t}, {}): {words}", c.id, rate.short(c.at)));
                }
            }
            _ => fresh.push((t, c)),
        }
    }
    let gone: Vec<_> = here(was)
        .into_iter()
        .filter(|(_, c)| is.get(&c.id).is_none_or(|((k, _), _)| k.as_ref() != comp))
        .collect();
    let mut left = MOST;
    let mut lines = |title: &str, list: Vec<String>| {
        if list.is_empty() {
            return;
        }
        let _ = writeln!(out, "\n{title}");
        let n = list.len().min(left);
        for l in &list[..n] {
            let _ = writeln!(out, "  {l}");
        }
        left -= n;
        if list.len() > n {
            let _ = writeln!(out, "  and {} more", list.len() - n);
        }
    };
    let none = HashMap::new();
    let track = |t: TrackId| new.place(comp.map(|k| &**k)).and_then(|p| p.track(t));
    lines(
        "new",
        fresh
            .iter()
            .map(|(t, c)| {
                let mut l = format!("{t}: ");
                match track(*t) {
                    Some(track) => clip_line(&mut l, new, track, c, &none),
                    None => l.push_str(&c.id),
                }
                l
            })
            .collect(),
    );
    lines("changed", other);
    // A cut early in a film moves everything after it: one line says so.
    let mut by: Vec<(i64, Vec<&Arc<Clip>>)> = Vec::new();
    for (n, c) in &only {
        match by.iter_mut().find(|(m, _)| m == n) {
            Some((_, l)) => l.push(c),
            None => by.push((*n, vec![c])),
        }
    }
    lines(
        "only moved",
        by.iter()
            .map(|(n, l)| {
                let way = if *n > 0 { "later" } else { "earlier" };
                let first = format!("{} {way}", long(rate, n.abs()));
                match &l[..] {
                    [.., last] if l.len() > 8 => format!(
                        "{first}: {} clips, from {} (now {}) to {} (now {})",
                        l.len(),
                        l[0].id,
                        rate.short(l[0].at),
                        last.id,
                        rate.short(last.at)
                    ),
                    l => {
                        let l = l.iter().map(|c| format!("{} (now {})", c.id, rate.short(c.at)));
                        format!("{first}: {}", l.collect::<Vec<_>>().join(", "))
                    }
                }
            })
            .collect(),
    );
    lines(
        "gone",
        gone.iter()
            .map(|(t, c)| {
                let name = old.label(c);
                let name = if name.eq_ignore_ascii_case(&c.id) {
                    String::new()
                } else {
                    format!(" {}", said(&cut(&name, 60)))
                };
                let to = old.rate.short(c.end());
                format!("{}{name} ({t}, {} to {to})", c.id, old.rate.short(c.at))
            })
            .collect(),
    );
    let key = comp.map(|k| &**k);
    let (p, q) = (old.place(key), new.place(key));
    let empty = Place::default();
    let (p, q) = (p.unwrap_or(&empty), q.unwrap_or(&empty));
    lines("layers", heads(p, q));
    lines("transitions", transitions(rate, p, q));
    lines("markers and notes", marks(new, p, q));
}

/// How a clip differs from what it was, apart from being somewhere else in
/// time. Empty when that is all.
fn differs(
    (v, a, t): (&Video, &Clip, TrackId),
    (w, b, u): (&Video, &Clip, TrackId),
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if t != u {
        out.push(format!("on {u} (was on {t})"));
    }
    if a.length != b.length {
        let (was, is) = (long(v.rate, a.length), long(w.rate, b.length));
        out.push(format!("{is} long (was {was})"));
    }
    let (was, is) = (facts(v, a), facts(w, b));
    for f in &is {
        match was.iter().find(|o| o.key == f.key) {
            Some(o) if o == f => {}
            Some(o) => {
                let was = o.text.strip_prefix(&format!("{}=", f.key)).unwrap_or(&o.text);
                out.push(format!("{} (was {was})", f.text));
            }
            None => out.push(f.text.clone()),
        }
    }
    for o in &was {
        if !is.iter().any(|f| f.key == o.key) {
            out.push(format!("no {} any more (was {})", o.key, o.text));
        }
    }
    out
}

fn heads(a: &Place, b: &Place) -> Vec<String> {
    let mut out = Vec::new();
    let called =
        |t: &Track| t.head.name.as_ref().map_or(String::new(), |n| format!(" {}", said(n)));
    for t in &b.tracks {
        let o = a.track(t.id);
        if o.is_some_and(|o| o.head == t.head) || (o.is_none() && t.head.is_plain()) {
            continue;
        }
        let mut set = settings_of(t);
        if o.is_none() {
            set.insert(0, "new".into());
        }
        let set = if set.is_empty() { "as usual".into() } else { set.join(", ") };
        out.push(format!("{}{}: {set}", t.id, called(t)));
    }
    // One with nothing set goes with its last clip, and that is told already.
    for t in a.tracks.iter().filter(|t| b.track(t.id).is_none() && !t.head.is_plain()) {
        out.push(format!("{}{}: gone", t.id, called(t)));
    }
    // What lies over what.
    let order = |p: &Place, q: &Place| -> Vec<TrackId> {
        p.tracks.iter().map(|t| t.id).filter(|t| q.track(*t).is_some()).collect()
    };
    if order(a, b) != order(b, a) {
        let now = b.tracks.iter().filter(|t| !t.id.kind.is_sound()).map(|t| t.id.to_string());
        out.push(format!("from top to bottom now: {}", now.collect::<Vec<_>>().join(", ")));
    }
    out
}

fn transitions(rate: Rate, a: &Place, b: &Place) -> Vec<String> {
    let all = |p: &Place| -> Vec<(Id, Id, Arc<str>, i64)> {
        let x = p.tracks.iter().flat_map(|t| &t.transitions);
        x.map(|x| {
            let [a, b] = &x.between;
            (Arc::clone(a), Arc::clone(b), Arc::clone(&x.kind), x.length)
        })
        .collect()
    };
    let (was, is) = (all(a), all(b));
    let (olds, news): (HashSet<_>, HashSet<_>) = (was.iter().collect(), is.iter().collect());
    let say = |x: &(Id, Id, Arc<str>, i64)| {
        format!("{} {} from {} to {}", x.2, long(rate, x.3), x.0, x.1)
    };
    let pair = |l: &HashSet<&(Id, Id, Arc<str>, i64)>, x: &(Id, Id, Arc<str>, i64)| {
        l.iter().any(|y| (&y.0, &y.1) == (&x.0, &x.1))
    };
    let mut out: Vec<String> = is.iter().filter(|x| !olds.contains(x)).map(say).collect();
    out.extend(
        was.iter()
            .filter(|x| !news.contains(x) && !pair(&news, x))
            .map(|x| format!("gone: {}", say(x))),
    );
    out
}

fn marks(v: &Video, a: &Place, b: &Place) -> Vec<String> {
    let mut out = Vec::new();
    for m in &b.markers {
        if !a.markers.iter().any(|o| o == m) {
            let colour = m.colour.as_ref().map_or(String::new(), |c| format!(", {c}"));
            out.push(format!("marker {} at {}{colour}", said(&m.name), v.rate.short(m.at)));
        }
    }
    for m in &a.markers {
        if !b.markers.iter().any(|o| o.id == m.id) {
            out.push(format!("marker {} is gone", said(&m.name)));
        }
    }
    for n in &b.notes {
        match a.notes.iter().find(|o| o.id == n.id) {
            Some(o) if o.done == n.done && o.say == n.say && o.answer == n.answer => {}
            Some(o) if o.say == n.say => {
                let how = if n.done { "done" } else { "open again" };
                let mut said = format!("note {} is {how}", n.id);
                if !n.answer.is_empty() {
                    said.push_str(": ");
                    quote(&mut said, &cut(&n.answer, 200));
                }
                out.push(said);
            }
            _ => {
                let mut say = String::new();
                quote(&mut say, &cut(&n.say, 400));
                let on = n.clip.as_ref().map_or_else(String::new, |c| format!(" on {c}"));
                out.push(format!("note {}{on}, {}: {say}", n.id, n.by));
            }
        }
    }
    for n in &a.notes {
        if !b.notes.iter().any(|o| o.id == n.id) {
            out.push(format!("note {} is gone", n.id));
        }
    }
    out
}

// ----- how things are written -----

/// `4.5s`, exact enough to give the same number of pictures again.
fn long(rate: Rate, frames: i64) -> String {
    seconds(rate, frames as f64)
}

fn seconds(rate: Rate, frames: f64) -> String {
    let s = frames / rate.per_second();
    let step = if rate.per_second() > 90.0 { 1000.0 } else { 100.0 };
    // A little bit is not nothing: a slow clip may start between two pictures.
    let step = [step, 1e4, 1e6].into_iter().find(|n| (s * n).round() != 0.0).unwrap_or(step);
    format!("{}s", number((s * step).round() / step))
}

/// A number with at most four digits behind the point.
fn short(v: f64) -> String {
    number((v * 10_000.0).round() / 10_000.0)
}

/// A name as commands take it: in quotes when it is more than one word.
fn said(name: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_./#%".contains(c);
    if !name.is_empty() && name.chars().all(plain) {
        return name.to_string();
    }
    let mut out = String::new();
    quote(&mut out, name);
    out
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        None => text.to_string(),
        Some((i, _)) => format!("{}…", text[..i].trim_end()),
    }
}

fn many(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::{Dice, by_chance, empty, film, many, rounds};
    use crate::commands::{NoWorld, run};
    use crate::history::Who;

    fn all(v: &Video) -> String {
        read(v, None, &Ask::default()).unwrap()
    }

    fn go(v: &Arc<Video>, t: &str) -> Arc<Video> {
        run(v, &NoWorld, t).unwrap_or_else(|e| panic!("{t}: {e}")).video
    }

    /// Without the sources, which are the same every time.
    fn clips(text: &str) -> &str {
        text.split("\nsources\n").next().unwrap()
    }

    #[test]
    fn a_small_video_is_told_whole() {
        let v = go(
            &film(),
            r#"clip_set lake look=ember amount=0.6 glow=0.4 scale=[1, 1.2]
key_set canoe scale=[[0, 1], [end-1s, 1.3, snap]]
transition_add between=[lake, canoe] length=0.6
marker_add at=5s name="Music opens up"
comp_make name="Night scene" clip=[forest]
track_set titles hidden=true name=Names
clip_add source=song volume=0.5 id=song
title_add "TWO\nLINES" at=after:hello+12f id=two
note_add "make this warmer" at=1s"#,
        );
        let want = r#"t: 1920x1080, 30 fps, 0:09.9

titles 2
  0:06.9 3s two "TWO\nLINES" at=after:hello+12f

titles "Names" (hidden)
  0:04.5 2s hello "HELLO"

picture
  0:00 4s lake source=lake look=ember scale=[[0, 1], [4s, 1.2]] amount=0.6 glow=0.4
  0:04 3s canoe source=canoe scale=[[0, 1], [2s, 1.3, snap]] (dissolve 0.6s from lake)
  0:07 2s night-scene-4 comp="Night scene" (1 layer, 1 clip inside)

music
  0:00 9s song source=song volume=0.5 fade_out=0.4s

markers: "Music opens up" 0:05

notes to work on (note_done ID ticks one off)
  note-5 0:01 on lake, you: "make this warmer"

comps
  "Night scene": 1 layer, 1 clip, 0:02, used once
one of them: video_read in="Night scene"
"#;
        assert_eq!(clips(&all(&v)), want);
        assert!(all(&v).contains("\n  lake media/lake.mp4, 30s, 1920x1080, with sound\n"));
        assert!(all(&v).contains("\n  still media/still.mp4, a still, 1920x1080, not used yet\n"));
        // In the comp, by its name. Its own name is not among the others.
        let inside = read(&v, Some("night scene"), &Ask::default()).unwrap();
        assert_eq!(
            inside,
            "comp \"Night scene\" of t: 1920x1080, 30 fps, 0:02\n\npicture\n  0:00 2s forest source=forest\n"
        );
        assert_eq!(read(&v, Some("main"), &Ask::default()).unwrap(), all(&v));
        // Nothing yet, and a hole in the picture.
        assert!(all(&empty()).contains("Nothing is on it yet."));
        let v = go(&film(), "clip_remove canoe");
        assert!(all(&v).contains("\n  0:04 3s (gap, nothing here)\n"), "{}", all(&v));
    }

    #[test]
    fn a_large_one_is_told_part_by_part() {
        let v = go(&many(), "comp_unpack where=comps");
        let text = all(&v);
        assert!(text.len() < 1_800, "{} letters:\n{text}", text.len());
        for part in [
            "356 layers, 2078 clips",
            "\neffects    192 layers   1900 clips   at most 192 at once, at 0:03.2\n",
            "\npicture       1 layer     15 clips\n",
            "\nOne part of it:\nvideo_read track=picture\nvideo_read from=0:03.17 to=0:07.17\n",
        ] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }
        let ask = |track, from, to, pick| read(&v, None, &Ask { track, from, to, pick });
        let lines = |t: &str| t.lines().filter(|l| l.starts_with("  ")).count();
        // One layer, a stretch of time, a choice, all of them together.
        assert_eq!(lines(&ask(Some("picture"), None, None, None).unwrap()), 15);
        let few = ask(Some("picture"), Some("0:30"), Some("0:31"), None).unwrap();
        assert_eq!(lines(&few), 3, "{few}");
        let few = ask(None, None, None, Some("source=still and longer than 7s")).unwrap();
        assert_eq!(lines(&few), 1, "{few}");
        // Never more than fits an answer, and it says so.
        let much = ask(Some("effects"), None, None, None).unwrap();
        assert_eq!(lines(&much), MOST);
        assert!(much.contains("and 1740 more. Ask for less"), "{much}");
        // What is not there is named, with what was probably meant.
        let e = ask(Some("titels"), None, None, None).unwrap_err();
        assert_eq!((&*e.location, &*e.fix), ("video_read track", "track=titles"));
        assert!(ask(None, Some("soon"), None, None).is_err());
        assert!(
            read(&many(), Some("Word fild"), &Ask::default())
                .unwrap_err()
                .fix
                .contains("Word field")
        );
        let none = ask(None, Some("5:00"), None, None).unwrap();
        assert!(none.contains("No clip is there."), "{none}");
    }

    #[test]
    fn since_a_step_it_tells_who_did_what() {
        let mut h = History::new((*empty()).clone(), 0);
        let go = |h: &mut History, who: &Who, t: &str| {
            h.run(who, &NoWorld, t, None, 0).unwrap_or_else(|e| panic!("{t}: {e}"));
            h.head()
        };
        let (you, venus) = (Who::you(), Who::new("venus", "Venus"));
        let a = go(&mut h, &you, "clip_add source=lake,canoe,camp,stars length=2s");
        let b = go(&mut h, &venus, "title_add HELLO at=1s id=t");
        go(&mut h, &you, "clip_add source=road at=2s length=1s insert=true id=r");
        let d = go(&mut h, &you, "clip_trim t length=1s\nclip_remove camp-3");
        assert_eq!(since(&mut h, d).unwrap(), format!("Nothing changed since step {d}.\n"));
        let text = since(&mut h, a).unwrap();
        assert!(
            text.starts_with(&format!(
                "3 steps since step {a}, the last one is {d}\n  {b} Venus: "
            )),
            "{text}"
        );
        for part in [
            "\nnew\n  titles: 0:01 1s t \"HELLO\"\n  picture: 0:02 1s r source=road\n",
            "\nonly moved\n  1s later: canoe-2 (now 0:03), stars-4 (now 0:07)\n",
            "\ngone\n  camp-3 camp (picture, 0:04 to 0:06)\n",
        ] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }
        let text = since(&mut h, b).unwrap();
        assert!(text.contains("\nchanged\n  t (titles, 0:01): 1s long (was 3s)\n"), "{text}");
        assert_eq!(since(&mut h, 999).unwrap_err().code, "not_found");
        // Undo goes back to that step itself.
        for _ in 0..2 {
            h.undo(&you, 0).unwrap();
        }
        assert_eq!(since(&mut h, b).unwrap(), format!("Nothing changed since step {b}.\n"));
        // What was undone is another version now.
        let text = since(&mut h, d).unwrap();
        assert!(text.starts_with(&format!("Step {d} belongs to another version.")), "{text}");
        assert!(text.contains("\ngone\n  r road (picture, "), "{text}");
    }

    /// A video by chance, step by step.
    fn steps(seed: u64) -> Vec<Arc<Video>> {
        let mut d = Dice(seed * 7919 + 11);
        let mut out = vec![film()];
        for _ in 0..40 {
            let v = out.last().unwrap();
            let t = by_chance(&mut d, v);
            if let Ok(done) = run(v, &NoWorld, &t) {
                out.push(done.video);
            }
        }
        out
    }

    /// What a link is called does not matter, only which clips it holds.
    fn links_by_clip(v: &Video) -> Video {
        fn place(p: &mut Place) {
            let all = groups(p);
            for t in &mut p.tracks {
                for c in &mut Arc::make_mut(t).clips {
                    let Some(l) = c.link.clone() else { continue };
                    let first = all[&l].iter().min().filter(|_| all[&l].len() > 1).cloned();
                    Arc::make_mut(c).link = first;
                }
            }
        }
        let mut v = v.clone();
        place(&mut v.main);
        for c in &mut v.comps {
            place(&mut Arc::make_mut(c).place);
        }
        v
    }

    #[test]
    fn a_difference_is_never_left_out() {
        for seed in rounds(30) {
            let all = steps(seed);
            for (i, v) in all.iter().enumerate() {
                let old = &all[i.saturating_sub(1 + seed as usize % 9)];
                let text = compare(old, v);
                let (a, b) = (links_by_clip(old), links_by_clip(v));
                let what = crate::commands::tests::unlike(&b, &a);
                assert_eq!(text.is_empty(), a.same(&b), "seed {seed}, step {i}: {what:?}\n{text}");
            }
        }
    }

    #[test]
    fn small_things_are_told_too() {
        let v = film();
        let named = go(&v, "track_add titles name=Names");
        for (t, want) in [
            (
                "source_note lake notes=\"Dusk\" name=\"Lake at dusk\"",
                "\nsource changed: lake media/lake.mp4, 30s, 1920x1080, with sound, called \"Lake at dusk\"\n",
            ),
            (
                "marker_add at=1s name=Drop colour=#ffcc00",
                "\nmarkers and notes\n  marker Drop at 0:01, #ffcc00\n",
            ),
            ("track_add titles name=Names", "\nlayers\n  titles 2 Names: new\n"),
            ("track_set music volume=0.5 muted=true", "\nlayers\n  music: muted, volume=0.5\n"),
            ("track_remove \"titles 2\"", "\nlayers\n  titles 2 Names: gone\n"),
            (
                "video_set name=Film size=9:16 fps=25",
                "\nthe video: name t → Film, size 1920x1080 → 1080x1920, fps 30 → 25\n",
            ),
            (
                "subtitles_style plate at=0.8",
                "\nthe video: subtitle style clean → plate, subtitles at usual → 0.8\n",
            ),
            (
                "clip_link clip=[lake, hello]",
                "\nchanged\n  lake (picture, 0:00): moves with hello\n  hello (titles, 0:04.5): moves with lake\n",
            ),
            ("clip_set lake look=ember", "\nchanged\n  lake (picture, 0:00): look=ember\n"),
            (
                "clip_move hello track=\"titles 2\"",
                "\nchanged\n  hello (titles 2, 0:04.5): on titles 2 (was on titles)\n",
            ),
        ] {
            let v = if t.starts_with("track_remove") { &named } else { &v };
            let text = compare(v, &go(v, t));
            assert!(text.starts_with(want), "{t}\n{text}\nwanted\n{want}");
        }
        let (a, b) =
            (go(&v, "clip_set lake look=ember scale=1.2"), go(&v, "clip_set lake scale=1.5"));
        let text = compare(&a, &b);
        assert_eq!(
            text,
            "\nchanged\n  lake (picture, 0:00): scale=1.5 (was 1.2), no look any more (was look=ember)\n"
        );
    }

    #[test]
    fn what_is_read_can_be_written() {
        let (mut told, mut lists) = (0, 0);
        for seed in rounds(30) {
            let v = steps(seed).pop().unwrap();
            // Locked layers would not take it.
            let mut open = String::new();
            for (k, p) in v.places() {
                for t in p.tracks.iter().filter(|t| t.head.locked) {
                    let place = k.map_or("main", |k| k);
                    let _ = writeln!(open, "track_set \"{}\" locked=false in={place}", t.id);
                }
            }
            let v = if open.is_empty() { v } else { go(&v, &open) };
            for (k, p) in v.places() {
                let place = k.map_or("main", |k| k);
                for (t, c) in p.clips() {
                    for f in facts(&v, c) {
                        let Some((key, value)) = f.text.split_once('=') else { continue };
                        // Sums of many keyframes are only for reading; what an
                        // effect has in brackets goes with effect_set.
                        if value.starts_with('(') || key.contains('(') || value.ends_with("(off)") {
                            continue;
                        }
                        let list = value.starts_with('[');
                        let what = match key {
                            "source" | "comp" | "code" | "at" | "reverse" => continue,
                            // The second half of a title goes on where the first one ended.
                            "from" if c.is_text() || c.what == What::Layer => continue,
                            "from" => "clip_slip",
                            _ if list => "key_set",
                            _ => "clip_set",
                        };
                        if (key, value) == ("speed", "0") {
                            // A picture that stands still comes from clip_freeze.
                            continue;
                        }
                        let line = format!("{what} {} {key}={value} in={place}", c.id);
                        let new = go(&v, &line);
                        let (_, now) = new.clip(&c.id).unwrap();
                        let same = |v: &Video, c: &Clip| facts(v, c);
                        assert_eq!(same(&new, now), same(&v, c), "seed {seed}, {t}: {line}");
                        told += 1;
                        lists += usize::from(list);
                    }
                }
            }
        }
        assert!(told > 300 && lists > 20, "{told}, {lists} of them keyframes");
    }
}
