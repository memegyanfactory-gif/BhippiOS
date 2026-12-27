//! Commands for everything round the clips: the video itself, sources,
//! layers, transitions, comps, markers and notes.

use std::collections::HashSet;
use std::sync::Arc;

use super::clips::{cuts, list_of, whens};
use super::{Out, Res, Told, Work};
use crate::args::{Args, Raw};
use crate::comps;
use crate::doc::{
    Clip, Comp, Facts, Id, Kind, Marker, Note, Origin, Place, Source, Track, TrackId, Transition,
    Video, What,
};
use crate::edit::slug;
use crate::find::Layer;
use crate::json::Node;
use crate::marks::{self, Drawn, INKS, Mark};
use crate::sum::Unit;
use crate::table;
use crate::time::Rate;

// ----- the video -----

pub fn video_set(w: &mut Work<'_>, a: &Args) -> Out {
    let mut did: Vec<String> = Vec::new();
    if a.has("name") {
        w.v.name = a.need("name")?.trim().chars().take(120).collect();
        did.push(format!("it is called \"{}\"", w.v.name));
    }
    if let Some(t) = a.text("size") {
        w.v.size = shape(a, "size", &t)?;
        did.push(format!("{} x {}", w.v.size[0], w.v.size[1]));
    }
    if let Some(t) = a.text("fps") {
        let new = Rate::read(&t)
            .or_else(|| t.trim().parse().ok().and_then(Rate::near))
            .filter(|r| (1.0..=240.0).contains(&r.per_second()))
            .ok_or_else(|| {
                a.wrong(
                    "bad_value",
                    "fps",
                    format!("`{t}` pictures a second is not possible."),
                    "Such as 24, 25, 30, 60 or 29.97",
                )
            })?;
        if new != w.v.rate {
            let lost = w.retime(new);
            if lost > 0 {
                w.note(format!("{lost} clips were shorter than one picture and are gone"));
            }
        }
        did.push(format!(
            "{} pictures a second",
            crate::json::number((new.per_second() * 1000.0).round() / 1000.0)
        ));
    }
    if let Some(t) = a.text("background") {
        w.v.background = table::colour(&t).ok_or_else(|| {
            a.wrong(
                "bad_value",
                "background",
                format!("`{t}` is not a colour."),
                "Such as #101014 or black",
            )
        })?;
        did.push(format!("background {}", w.v.background));
    }
    if let Some(t) = a.text("loudness") {
        w.v.loudness = match t.trim().to_lowercase().as_str() {
            "none" | "off" => None,
            n => match n.trim_end_matches("lufs").trim().parse::<f64>() {
                Ok(v) if (-40.0..=-5.0).contains(&v) => Some(v),
                _ => {
                    return Err(a.wrong(
                        "bad_value",
                        "loudness",
                        format!("`{t}` is not a loudness."),
                        "-14 for the web, -16 for phones, -23 for TV, or off",
                    ));
                }
            },
        };
        did.push(match w.v.loudness {
            Some(v) => format!("{} LUFS", crate::json::number(v)),
            None => "no target loudness".into(),
        });
    }
    if did.is_empty() {
        return Err(a.wrong(
            "missing",
            "",
            "Say what to set.",
            "name, size, fps, background or loudness",
        ));
    }
    Told::say(0, format!("Video: {}", did.join(", ")))
}

fn shape(a: &Args, key: &str, t: &str) -> Res<[u32; 2]> {
    table::shape(t).ok_or_else(|| {
        a.wrong(
            "bad_value",
            key,
            format!("`{t}` is not a shape."),
            "16:9, 9:16, 1:1, 4:5, 21:9, phone, square, 4k, or a size such as 1080x1350",
        )
    })
}

pub fn frame_to(w: &mut Work<'_>, a: &Args) -> Out {
    let new = shape(a, "shape", &a.need("shape")?)?;
    let tall = |s: [u32; 2]| s[0] < s[1];
    let was = w.v.size;
    w.v.size = new;
    let words = w.v.places().any(|(_, p)| p.clips().any(|(t, _)| t.kind == Kind::Subtitles));
    if words && tall(new) && !tall(was) && w.v.subtitles == "clean" {
        w.v.subtitles = "big".into();
        w.note("Subtitles are in the style for phones now; subtitles_style changes it");
    }
    Told::say(0, format!("The video is {} x {}", new[0], new[1]))
}

// ----- sources -----

/// Makes a file known. One that is known already is not added twice.
pub(super) fn add_file(
    w: &mut Work<'_>,
    a: &Args,
    key: &str,
    path: &str,
    wish: Option<&str>,
) -> Res<Id> {
    let bad = |e: String| {
        a.wrong(
            "no_file",
            key,
            format!("{e}."),
            "Name a video, picture or sound of this project by its path.",
        )
    };
    let (path, facts) = w.world.file(path).map_err(bad)?;
    put_source(w, a, Origin::File(path), facts, wish)
}

fn put_source(
    w: &mut Work<'_>,
    a: &Args,
    origin: Origin,
    facts: Facts,
    wish: Option<&str>,
) -> Res<Id> {
    if let Some(s) = w.v.sources.iter().find(|s| s.origin == origin) {
        return Ok(Arc::clone(&s.id));
    }
    let id: Id = match wish {
        Some(i) => {
            let good = !i.is_empty()
                && i.len() <= 60
                && i.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
            if !good {
                return Err(a.wrong(
                    "bad_value",
                    "id",
                    "An ID has letters, numbers, - and _ only.",
                    "",
                ));
            }
            if w.v.source(i).is_some() {
                return Err(a.wrong(
                    "taken",
                    "id",
                    format!("There is a source \"{i}\" already."),
                    "",
                ));
            }
            i.into()
        }
        None => {
            let p = origin.path();
            let file = p.rsplit(['/', '\\']).next().unwrap_or(p);
            let base = slug(file.split('.').next().unwrap_or(file));
            let mut id = base.clone();
            let mut n = 2;
            while w.v.source(&id).is_some() {
                id = format!("{base}-{n}");
                n += 1;
            }
            id.into()
        }
    };
    w.v.sources.push(Arc::new(Source {
        id: Arc::clone(&id),
        origin,
        facts,
        notes: String::new(),
        name: None,
        extra: Vec::new(),
    }));
    Ok(id)
}

pub fn source_add(w: &mut Work<'_>, a: &Args) -> Out {
    let given: Vec<&str> = ["file", "scene", "drawing"].into_iter().filter(|k| a.has(k)).collect();
    let [key] = given[..] else {
        return Err(a.wrong(
            "missing",
            "file",
            "Say which file: file=, scene= or drawing=, one of them.",
            "",
        ));
    };
    let wish = a.text("id");
    let known = w.v.sources.len();
    let id = if key == "file" {
        add_file(w, a, key, &a.need(key)?, wish.as_deref())?
    } else {
        let bad = |e: String| a.wrong("no_file", key, format!("{e}."), "");
        let (path, mut facts) = w.world.file(&a.need(key)?).map_err(bad)?;
        facts.sound = false;
        facts.picture = facts.picture.or(Some(w.v.size));
        let origin = if key == "scene" { Origin::Scene(path) } else { Origin::Drawing(path) };
        put_source(w, a, origin, facts, wish.as_deref())?
    };
    let old = w.v.sources.len() == known;
    say_source(w, a, &id)?;
    let Some(s) = w.v.source(&id) else { return Told::say(0, "") };
    let f = s.facts;
    let mut what: Vec<String> = Vec::new();
    if let Some(v) = f.seconds {
        what.push(format!("{} s", crate::json::number((v * 100.0).round() / 100.0)));
    }
    if let Some([x, y]) = f.picture {
        what.push(format!("{x} x {y}"));
    }
    if f.sound {
        what.push("with sound".into());
    }
    let what = if what.is_empty() { String::new() } else { format!(" ({})", what.join(", ")) };
    Told::say(
        1,
        if old {
            format!("{id} was there already{what}")
        } else {
            format!("Added the source {id}{what}")
        },
    )
}

/// `name=` and `notes=` of a source.
fn say_source(w: &mut Work<'_>, a: &Args, id: &Id) -> Res<()> {
    let (name, notes) = (a.text("name"), a.text("notes"));
    if name.is_none() && notes.is_none() {
        return Ok(());
    }
    if let Some(s) = w.v.sources.iter_mut().find(|s| s.id == *id) {
        let s = Arc::make_mut(s);
        if let Some(n) = name {
            s.name = Some(n.trim().to_string()).filter(|n| !n.is_empty());
        }
        if let Some(n) = notes {
            s.notes = n.trim().to_string();
        }
    }
    Ok(())
}

fn source_named(w: &Work<'_>, a: &Args) -> Res<Id> {
    crate::find::source(&w.v, &a.need("source")?).map_err(|m| a.miss("source", m))
}

pub fn source_note(w: &mut Work<'_>, a: &Args) -> Out {
    let id = source_named(w, a)?;
    if !a.has("notes") && !a.has("name") {
        return Err(a.missing("notes"));
    }
    say_source(w, a, &id)?;
    Told::say(1, format!("Noted for {id}"))
}

pub fn source_relink(w: &mut Work<'_>, a: &Args) -> Out {
    let id = source_named(w, a)?;
    let bad = |e: String| a.wrong("no_file", "file", format!("{e}."), "");
    let (path, facts) = w.world.file(&a.need("file")?).map_err(bad)?;
    let Some(i) = w.v.sources.iter().position(|s| s.id == id) else {
        return Err(a.missing("source"));
    };
    // The name it goes by, before another file gives it another one.
    let name = w.v.sources[i].label();
    let same = w.v.sources[i].origin == Origin::File(path.clone());
    {
        let s = Arc::make_mut(&mut w.v.sources[i]);
        s.origin = Origin::File(path.clone());
        s.facts = facts;
    }
    let s = Arc::clone(&w.v.sources[i]);
    let uses = |c: &Clip| c.source() == Some(&id);
    let wrong = w.v.places().flat_map(|(_, p)| p.clips()).find(|(t, c)| {
        uses(c) && if t.kind.is_sound() { !s.has_sound() } else { !s.has_picture() }
    });
    if let Some((t, c)) = wrong {
        let lacks = if t.kind.is_sound() { "sound" } else { "picture" };
        return Err(a.wrong(
            "does_not_fit",
            "file",
            format!("{path} has no {lacks}, and {} needs it.", c.id),
            "",
        ));
    }
    let mut fitted: Vec<Id> = Vec::new();
    if let Some(all) = s.frames(w.v.rate) {
        let mut fit = |p: &mut Place| {
            for t in &mut p.tracks {
                if !t.clips.iter().any(|c| uses(c)) {
                    continue;
                }
                for c in &mut Arc::make_mut(t).clips {
                    let mut new = Clip::clone(c);
                    if uses(c) && new.fit(all) {
                        fitted.push(new.id.clone());
                        *c = Arc::new(new);
                    }
                }
            }
        };
        fit(&mut w.v.main);
        for c in &mut w.v.comps {
            if c.place.clips().any(|(_, c)| uses(c)) {
                fit(&mut Arc::make_mut(c).place);
            }
        }
    }
    if !fitted.is_empty() {
        let which = match fitted.len() {
            1 => "1 clip shows".to_string(),
            n => format!("{n} clips show"),
        };
        w.note(format!("The new file is shorter: {which} an earlier part or got shorter"));
    }
    let text = if same { format!("{path} was read again") } else { format!("{id} is {path} now") };
    let did = Some(if same { "Read again" } else { "New file" });
    Ok(Told { did, name: Some(name), ..Told::both(fitted, text)? })
}

pub fn source_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let id = source_named(w, a)?;
    let which = all_of(&w.v, |c| c.source() == Some(&id));
    if !which.is_empty() && !a.switch("clips")?.unwrap_or(false) {
        return Err(a.wrong(
            "in_use",
            "source",
            format!("{} clips show {id}.", which.len()),
            "clips=true removes them too",
        ));
    }
    let gone = which.clone();
    let which: HashSet<Id> = which.into_iter().collect();
    let out = |p: &mut Place| {
        for t in &mut p.tracks {
            if t.clips.iter().any(|c| which.contains(&c.id)) {
                Arc::make_mut(t).clips.retain(|c| !which.contains(&c.id));
            }
        }
    };
    if !which.is_empty() {
        out(&mut w.v.main);
        for c in &mut w.v.comps {
            if c.place.clips().any(|(_, c)| which.contains(&c.id)) {
                out(&mut Arc::make_mut(c).place);
            }
        }
    }
    w.v.sources.retain(|s| s.id != id);
    let with = match gone.len() {
        0 => String::new(),
        1 => " and one clip".into(),
        n => format!(" and {n} clips"),
    };
    let text = format!("Removed the source {id}{with}; the file itself is untouched");
    Ok(Told { count: 1, gone, text: Some(text), ..Told::default() })
}

/// Every clip of the video that is like this, wherever it is.
fn all_of(v: &Video, like: impl Fn(&Clip) -> bool) -> Vec<Id> {
    let all = v.places().flat_map(|(_, p)| p.clips()).map(|(_, c)| c);
    all.filter(|c| like(c)).map(|c| Arc::clone(&c.id)).collect()
}

// ----- layers -----

/// Kinds that can be heard: sounds, and pictures that bring sound along.
fn is_heard(k: Kind) -> bool {
    k.is_sound() || k.is_picture()
}

pub fn track_add(w: &mut Work<'_>, a: &Args) -> Out {
    let l = w.look().layer(&a.need("kind")?).map_err(|m| a.miss("kind", m))?;
    if l.kind == Kind::Picture {
        return Err(a.wrong(
            "does_not_fit",
            "kind",
            "There is one main picture. More pictures go on overlay.",
            "track_add overlay",
        ));
    }
    let count = a.count("count", 500)?.unwrap_or(1);
    let name = match a.text("name") {
        Some(n) => Some(track_name(w, a, n.trim(), None)?),
        None => None,
    };
    let place = w.place_mut();
    let mut made: Vec<String> = Vec::new();
    for i in 0..count {
        let id = place.add_track(l.kind);
        if let Some(t) = place.track_mut(id) {
            t.head.keep = true;
            t.head.name =
                name.as_ref().map(|n| if i == 0 { n.clone() } else { format!("{n} {}", i + 1) });
        }
        made.push(format!("\"{id}\""));
    }
    let text = match &made[..] {
        [one] => format!("New layer {one}"),
        [first, .., last] => format!("{count} new layers, {first} to {last}"),
        [] => String::new(),
    };
    Told::say(count, text)
}

/// A name for a layer: not one that commands understand as something else.
fn track_name(w: &Work<'_>, a: &Args, n: &str, own: Option<TrackId>) -> Res<String> {
    let first = n.split_whitespace().next().unwrap_or("");
    if Kind::read(first).is_some() && TrackId::read(n) != own {
        return Err(a.wrong(
            "bad_value",
            "name",
            format!("\"{n}\" would be mixed up with the layer of that kind."),
            "Take another name.",
        ));
    }
    let taken = w.place().tracks.iter().any(|t| {
        Some(t.id) != own && t.head.name.as_deref().is_some_and(|q| q.eq_ignore_ascii_case(n))
    });
    if taken {
        return Err(a.wrong("taken", "name", format!("There is a layer \"{n}\" already."), ""));
    }
    Ok(n.chars().take(40).collect())
}

/// The layers a command means: one, or all of a kind.
fn tracks(w: &Work<'_>, l: Layer) -> Vec<TrackId> {
    let all = w.place().tracks.iter().map(|t| t.id);
    all.filter(|t| l.one.map_or(t.kind == l.kind, |o| o == *t)).collect()
}

pub fn track_set(w: &mut Work<'_>, a: &Args) -> Out {
    let l = w.old_layer(a, "track")?.ok_or_else(|| a.missing("track"))?;
    let which = tracks(w, l);
    let hidden = a.switch("hidden")?;
    let muted = a.switch("muted")?;
    let solo = a.switch("solo")?;
    let locked = a.switch("locked")?;
    let volume = match w.sum(a, "volume", Unit::Plain)? {
        None => None,
        Some(s) => {
            let v = w.answer(a, "volume", &s, &Default::default())?;
            if !(0.0..=4.0).contains(&v) {
                return Err(a.wrong(
                    "out_of_range",
                    "volume",
                    "volume goes from 0 to 4.",
                    "1 is as recorded",
                ));
            }
            Some(v)
        }
    };
    for (key, there) in
        [("muted", muted.is_some()), ("solo", solo.is_some()), ("volume", volume.is_some())]
    {
        if there && !is_heard(l.kind) {
            return Err(a.wrong(
                "does_not_fit",
                key,
                format!("{} make no sound.", l.kind.label()),
                "hidden=true hides them",
            ));
        }
    }
    if hidden.is_some() && l.kind.is_sound() {
        return Err(a.wrong(
            "does_not_fit",
            "hidden",
            "A sound layer is not seen.",
            "muted=true makes it silent",
        ));
    }
    let name = match a.text("name") {
        None => None,
        Some(_) if which.len() > 1 => {
            return Err(a.wrong(
                "bad_value",
                "name",
                "Only one layer at a time can get a name.",
                format!("track=\"{}\"", which[0]),
            ));
        }
        Some(n) if n.trim().is_empty() => Some(None),
        Some(n) => Some(Some(track_name(w, a, n.trim(), which.first().copied())?)),
    };
    if name.is_none()
        && volume.is_none()
        && [hidden, muted, solo, locked].iter().all(Option::is_none)
    {
        return Err(a.wrong(
            "missing",
            "",
            "Say what to set.",
            "name, hidden, muted, solo, locked or volume",
        ));
    }
    let place = w.place_mut();
    for id in &which {
        let Some(t) = place.track_mut(*id) else { continue };
        let h = &mut t.head;
        for (v, to) in [
            (hidden, &mut h.hidden),
            (muted, &mut h.muted),
            (solo, &mut h.solo),
            (locked, &mut h.locked),
        ] {
            if let Some(v) = v {
                *to = v;
            }
        }
        if let Some(v) = volume {
            h.volume = (v != 1.0).then_some(v);
        }
        if let Some(n) = &name {
            h.name = n.clone();
        }
    }
    let words = |v: Option<bool>, yes: &str, no: &str| {
        v.map(|v| if v { yes.to_string() } else { no.to_string() })
    };
    let mut did: Vec<String> = [
        words(hidden, "hidden", "seen again"),
        words(muted, "silent", "heard again"),
        words(solo, "the only one heard", "one of many again"),
        words(locked, "locked", "unlocked"),
        volume.map(|v| format!("volume {}", crate::json::number(v))),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(Some(n)) = &name {
        did.push(format!("called \"{n}\""));
    } else if name.is_some() {
        did.push("without a name of its own".into());
    }
    let who = match &which[..] {
        [one] => format!("\"{one}\" is"),
        l => format!("{} layers are", l.len()),
    };
    Told::say(which.len(), format!("{who} {}", did.join(", ")))
}

pub fn track_move(w: &mut Work<'_>, a: &Args) -> Out {
    let one = |w: &Work<'_>, key: &str| -> Res<Option<TrackId>> {
        Ok(w.old_layer(a, key)?.map(|l| l.one.unwrap_or(TrackId::first(l.kind))))
    };
    let id = one(w, "track")?.ok_or_else(|| a.missing("track"))?;
    let (above, below) = (one(w, "above")?, one(w, "below")?);
    let (to, up) = match (above, below) {
        (Some(t), None) => (t, true),
        (None, Some(t)) => (t, false),
        _ => {
            return Err(a.wrong(
                "missing",
                "above",
                "Say above= or below= which layer.",
                "track_move \"overlay 2\" above=titles",
            ));
        }
    };
    if id == TrackId::PICTURE {
        return Err(a.wrong(
            "does_not_fit",
            "track",
            "The main picture stays where it is.",
            "Move the other layer.",
        ));
    }
    if id == to {
        return Err(a.wrong(
            "bad_value",
            if up { "above" } else { "below" },
            "That is the same layer.",
            "",
        ));
    }
    let place = w.place_mut();
    let Some(from) = place.tracks.iter().position(|t| t.id == id) else {
        return Err(a.missing("track"));
    };
    let row = place.tracks.remove(from);
    let i = place.tracks.iter().position(|t| t.id == to).unwrap_or(0) + usize::from(!up);
    let picture = place.tracks.iter().position(|t| t.id == TrackId::PICTURE).unwrap_or(0);
    // `i` is where it goes in; everything before the main picture is above it.
    if id.kind.is_sound() == (i <= picture) {
        return Err(a.wrong(
            "does_not_fit",
            if up { "above" } else { "below" },
            if id.kind.is_sound() {
                "Sound stays below the main picture."
            } else {
                "Pictures and words stay above the main picture."
            },
            "",
        ));
    }
    place.tracks.insert(i, row);
    Told::say(1, format!("\"{id}\" is {} \"{to}\" now", if up { "above" } else { "below" }))
}

pub fn track_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let l = w.old_layer(a, "track")?.ok_or_else(|| a.missing("track"))?;
    if l.kind == Kind::Picture {
        return Err(a.wrong(
            "does_not_fit",
            "track",
            "The main picture stays.",
            "clip_remove where=\"track=picture\" empties it",
        ));
    }
    let mut which = tracks(w, l);
    if let Some(t) = w.place().tracks.iter().find(|t| which.contains(&t.id) && t.head.locked) {
        return Err(a.wrong(
            "locked",
            "track",
            format!("\"{}\" is locked.", t.id),
            "track_set track=… locked=false",
        ));
    }
    let there = w.place().tracks.iter().filter(|t| which.contains(&t.id));
    let gone: Vec<Id> = there.flat_map(|t| &t.clips).map(|c| Arc::clone(&c.id)).collect();
    let text = match &which[..] {
        [one] => format!("Removed \"{one}\""),
        l => format!("Removed {} layers", l.len()),
    };
    // From the highest number down, so none gets another name on the way.
    which.sort_by_key(|t| std::cmp::Reverse(t.no));
    for id in &which {
        w.place_mut().drop_track(*id);
    }
    let with = match gone.len() {
        0 => String::new(),
        1 => " with one clip".into(),
        n => format!(" with {n} clips"),
    };
    Ok(Told { count: which.len(), gone, text: Some(text + &with), ..Told::default() })
}

pub fn sound_duck(w: &mut Work<'_>, a: &Args) -> Out {
    let l = match w.old_layer(a, "track")? {
        Some(l) if !l.kind.is_sound() || l.kind == Kind::Voice => {
            return Err(a.wrong(
                "does_not_fit",
                "track",
                format!("{} cannot go down under a voice.", l.kind.label()),
                "track=music or track=effects",
            ));
        }
        Some(l) => l,
        None => Layer { kind: Kind::Music, one: None },
    };
    let by = match w.sum(a, "by", Unit::Plain)? {
        Some(s) => -w.answer(a, "by", &s, &Default::default())?.abs(),
        None => -9.0,
    };
    if by < -60.0 {
        return Err(a.wrong("out_of_range", "by", "by goes from 0 to -60 dB.", "-9 is usual"));
    }
    let which = tracks(w, l);
    let place = w.place_mut();
    for id in &which {
        if let Some(t) = place.track_mut(*id) {
            t.head.duck = (by != 0.0).then_some(by);
        }
    }
    if by != 0.0 && w.place().of_kind(Kind::Voice).is_empty() {
        w.note("There is no voice yet; it works as soon as there is one");
    }
    let what = l.kind.label();
    Told::say(
        which.len(),
        if by == 0.0 {
            format!("{what} stays as loud under a voice")
        } else {
            format!("{what} goes down by {} dB under a voice", crate::json::number(-by))
        },
    )
}

// ----- transitions -----

fn transition_kind(a: &Args) -> Res<Option<&'static str>> {
    a.named("kind", table::TRANSITIONS)
}

pub fn transition_add(w: &mut Work<'_>, a: &Args) -> Out {
    let kind = transition_kind(a)?;
    let usual = w.v.rate.frames(0.6).max(2);
    let length = w.frames(a, "length")?.unwrap_or(usual);
    if length < 2 {
        return Err(a.wrong(
            "bad_value",
            "length",
            "A transition takes two pictures at least.",
            "Such as length=18f",
        ));
    }
    let at = cuts(w, a)?;
    let Work { v, ids, here, notes, .. } = w;
    let place = super::place_of(v, here.as_ref());
    let mut made: Vec<Id> = Vec::new();
    let mut short = 0;
    let mut locked = 0;
    for (x, y, _) in &at {
        let Some((t, i)) = place.find(x) else { continue };
        let on = place.tracks[t].id.kind;
        if matches!(on, Kind::Titles | Kind::Subtitles) {
            return Err(a.wrong(
                "does_not_fit",
                "track",
                "Words come and go by their own style.",
                "clip_set fade_in=6f fade_out=6f, or style=rise",
            ));
        }
        if on.is_sound() && kind.is_some_and(|k| k != "dissolve") {
            return Err(a.wrong(
                "does_not_fit",
                "kind",
                "From one sound to the next there is only a dissolve.",
                "kind=dissolve",
            ));
        }
        if place.tracks[t].head.locked {
            locked += 1;
            continue;
        }
        let clips = &place.tracks[t].clips;
        let most = clips[i].length.min(clips[i + 1].length) * 8 / 10;
        if most < 2 {
            short += 1;
            continue;
        }
        short += usize::from(length > most && a.has("length"));
        let t = Arc::make_mut(&mut place.tracks[t]);
        let length = length.min(most);
        let kind = kind.unwrap_or("dissolve");
        match t.transitions.iter_mut().find(|q| q.between[0] == *x) {
            Some(q) => {
                q.kind = kind.into();
                q.length = length;
                made.push(Arc::clone(&q.id));
            }
            None => {
                let id = ids.make("cut");
                made.push(Arc::clone(&id));
                t.transitions.push(Transition {
                    id,
                    between: [Arc::clone(x), Arc::clone(y)],
                    kind: kind.into(),
                    length,
                    extra: Vec::new(),
                });
            }
        }
    }
    if made.is_empty() {
        return Err(if locked > 0 {
            a.wrong("locked", "track", "That layer is locked.", "track_set track=… locked=false")
        } else {
            a.wrong("does_not_fit", "", "The clips there are too short for one.", "")
        });
    }
    if short > 0 {
        notes.push(format!("{short} of them are shorter than asked, because the clips are"));
    }
    let name = crate::doc::name_of(table::TRANSITIONS, kind.unwrap_or("dissolve"));
    let text = match (&made[..], &at[..]) {
        ([_], [(x, y, f), ..]) => format!("{name} from {x} to {y} at {}", w.v.rate.short(*f)),
        (l, _) => format!("{name} on {} cuts", l.len()),
    };
    Told::say(made.len(), text)
}

/// The transitions a command means: those on the cuts it names, or all.
fn there(w: &Work<'_>, a: &Args) -> Res<Vec<(TrackId, Id)>> {
    let place = w.place();
    let mut out = Vec::new();
    if a.has("at") || a.has("between") || a.has("after") {
        for (x, _, at) in cuts(w, a)? {
            let on = place.tracks.iter().find_map(|t| {
                t.transitions.iter().find(|q| q.between[0] == x).map(|q| (t.id, Arc::clone(&q.id)))
            });
            match on {
                Some(q) => out.push(q),
                None => {
                    return Err(a.wrong(
                        "not_found",
                        "",
                        format!("There is no transition at {}.", w.v.rate.short(at)),
                        "transition_add makes one",
                    ));
                }
            }
        }
    } else {
        let l = w.old_layer(a, "track")?;
        for t in &place.tracks {
            if l.is_none_or(|l| l.one.map_or(l.kind == t.id.kind, |o| o == t.id)) {
                out.extend(t.transitions.iter().map(|q| (t.id, Arc::clone(&q.id))));
            }
        }
    }
    if out.is_empty() {
        return Err(a.wrong(
            "not_found",
            "",
            "There is no transition there.",
            "transition_add makes one",
        ));
    }
    if let Some((t, _)) = out.iter().find(|(t, _)| place.track(*t).is_some_and(|t| t.head.locked)) {
        return Err(a.wrong(
            "locked",
            "track",
            format!("\"{t}\" is locked."),
            "track_set track=… locked=false",
        ));
    }
    Ok(out)
}

pub fn transition_set(w: &mut Work<'_>, a: &Args) -> Out {
    let kind = transition_kind(a)?;
    let length = w.frames(a, "length")?;
    if kind.is_none() && length.is_none() {
        return Err(a.wrong("missing", "kind", "Say what to change: kind= or length=.", ""));
    }
    if length.is_some_and(|l| l < 2) {
        return Err(a.wrong(
            "bad_value",
            "length",
            "A transition takes two pictures at least.",
            "",
        ));
    }
    let which = there(w, a)?;
    let place = w.place_mut();
    for (t, id) in &which {
        if t.kind.is_sound() && kind.is_some_and(|k| k != "dissolve") {
            return Err(a.wrong(
                "does_not_fit",
                "kind",
                "From one sound to the next there is only a dissolve.",
                "",
            ));
        }
        let Some(t) = place.track_mut(*t) else { continue };
        let Track { transitions, clips, .. } = t;
        let Some(q) = transitions.iter_mut().find(|q| q.id == *id) else { continue };
        if let Some(k) = kind {
            q.kind = k.into();
        }
        if let Some(l) = length {
            let i = clips.iter().position(|c| c.id == q.between[0]).unwrap_or(0);
            let most = clips[i].length.min(clips.get(i + 1).map_or(2, |c| c.length)) * 8 / 10;
            q.length = l.min(most).max(2);
        }
    }
    let n = which.len();
    Told::say(
        n,
        if n == 1 {
            "Changed the transition".to_string()
        } else {
            format!("Changed {n} transitions")
        },
    )
}

pub fn transition_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let which = there(w, a)?;
    let place = w.place_mut();
    for (t, id) in &which {
        if let Some(t) = place.track_mut(*t) {
            t.transitions.retain(|q| q.id != *id);
        }
    }
    let n = which.len();
    Told::say(
        n,
        if n == 1 {
            "Removed the transition".to_string()
        } else {
            format!("Removed {n} transitions")
        },
    )
}

// ----- comps -----

pub fn comp_make(w: &mut Work<'_>, a: &Args) -> Out {
    let name = a.text("name").filter(|n| !n.trim().is_empty());
    let here = w.here.clone();
    if a.switch("tidy")?.unwrap_or(false) {
        if a.has("clip") || a.has("where") || a.has("at") {
            return Err(a.wrong(
                "bad_value",
                "tidy",
                "tidy= finds the clips by itself.",
                "Leave the others out.",
            ));
        }
        let made = comps::tidy_up(&mut w.v, here.as_deref(), &mut w.ids);
        if made.is_empty() {
            return Told::say(
                0,
                "Nothing is crowded: no place has more than two layers of a kind at once",
            );
        }
        let list: Vec<String> =
            made.iter().map(|p| format!("\"{}\" ({} clips)", p.name, p.count)).collect();
        return Told::both(
            made.iter().map(|p| Arc::clone(&p.clip)).collect(),
            format!("New comps: {}", list.join(", ")),
        );
    }
    if a.has("clip") || a.has("where") {
        if a.has("at") {
            return Err(a.wrong(
                "bad_value",
                "at",
                "A comp stands where its clips were.",
                "Leave at= out.",
            ));
        }
        let which: HashSet<Id> = w.chosen(a)?.into_iter().collect();
        let Some(p) = comps::pack(&mut w.v, here.as_deref(), &which, name.as_deref(), &mut w.ids)
        else {
            return Err(a.wrong("not_found", "clip", "There is nothing to put into it.", ""));
        };
        let text = format!(
            "New comp \"{}\" with {} {}; its clip is {}",
            p.name,
            p.count,
            if p.count == 1 { "clip" } else { "clips" },
            p.clip
        );
        return Told::both(vec![p.clip], text);
    }
    let Some(name) = name else {
        return Err(a.wrong(
            "missing",
            "clip",
            "Say which clips go into it, or a name for an empty one.",
            "comp_make name=\"Fireside\" where=\"track=overlay\"",
        ));
    };
    let at = match a.text("at") {
        Some(t) => Some(w.moment(a, "at", &t, 0)?.0.max(0)),
        None => None,
    };
    let name = comps::free_name(&w.v, &name);
    let id = loop {
        let id = w.ids.make(&name);
        if w.v.comp(&id).is_none() {
            break id;
        }
    };
    w.v.comps.push(Arc::new(Comp {
        id: Arc::clone(&id),
        name: name.clone(),
        place: Place::empty(),
        extra: Vec::new(),
    }));
    let mut clips = Vec::new();
    if let Some(at) = at {
        let c = Clip::new(w.ids.make(&name), What::Comp(id), at, w.v.rate.frames(4.0));
        clips.push(Arc::clone(&c.id));
        w.place_mut().add(Kind::Picture, None, Arc::new(c));
    }
    Told::both(clips, format!("New empty comp \"{name}\"; fill it with in=\"{name}\""))
}

pub fn comp_unpack(w: &mut Work<'_>, a: &Args) -> Out {
    let which = w.chosen(a)?;
    let here = w.here.clone();
    let mut out: Vec<Id> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut lost = false;
    for id in &which {
        let u = comps::unpack(&mut w.v, here.as_deref(), id, &mut w.ids)
            .map_err(|e| a.wrong("does_not_fit", "clip", format!("{e}."), ""))?;
        lost |= u.lost;
        names.push(format!("\"{}\"", u.name));
        out.extend(u.clips);
    }
    if lost {
        w.note("Its own movement, look and fades are gone; the clips keep theirs");
    }
    names.dedup();
    let text = format!("Took {} apart: {}", names.join(", "), list_of(&out));
    Told::both(out, text)
}

pub fn comp_own(w: &mut Work<'_>, a: &Args) -> Out {
    let which = w.chosen(a)?;
    let here = w.here.clone();
    let mut names = Vec::new();
    for id in &which {
        match comps::own(&mut w.v, here.as_deref(), id, &mut w.ids) {
            Some((_, name)) => names.push(format!("{id} is \"{name}\"")),
            None => {
                return Err(a.wrong("does_not_fit", "clip", format!("{id} is not a comp."), ""));
            }
        }
    }
    Told::both(which, format!("Now with a comp of their own: {}", names.join(", ")))
}

fn comp_named(w: &Work<'_>, a: &Args, key: &str) -> Res<Id> {
    crate::find::comp(&w.v, &a.need(key)?).map_err(|m| a.miss(key, m))
}

pub fn comp_rename(w: &mut Work<'_>, a: &Args) -> Out {
    let id = comp_named(w, a, "name")?;
    let was = w.v.comp(&id).map_or_else(String::new, |c| c.name.clone());
    match comps::rename(&mut w.v, &id, &a.need("to")?) {
        Some(new) => Told::say(1, format!("\"{was}\" is \"{new}\" now")),
        None => Told::say(0, format!("It is called \"{was}\" already")),
    }
}

pub fn comp_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let id = comp_named(w, a, "name")?;
    let name = w.v.comp(&id).map_or_else(String::new, |c| c.name.clone());
    let gone = all_of(&w.v, |c| c.comp() == Some(&id));
    let n = comps::remove(&mut w.v, &id);
    let with = match n {
        0 => String::new(),
        1 => " and the clip that showed it".into(),
        n => format!(" and {n} clips that showed it"),
    };
    let text = format!("Removed the comp \"{name}\"{with}");
    Ok(Told { count: n.max(1), gone, text: Some(text), ..Told::default() })
}

pub fn comp_open(w: &mut Work<'_>, a: &Args) -> Out {
    let t = a.need("name")?;
    if matches!(t.trim().to_lowercase().as_str(), "main" | "video") {
        return comp_close(w, a);
    }
    let id = comp_named(w, a, "name")?;
    let name = w.v.comp(&id).map_or_else(String::new, |c| c.name.clone());
    w.home = Some(Arc::clone(&id));
    w.here = Some(Arc::clone(&id));
    w.open = Some(Some(id));
    Told::say(1, format!("\"{name}\" is open; commands without in= work there"))
}

pub fn comp_close(w: &mut Work<'_>, _: &Args) -> Out {
    w.home = None;
    w.here = None;
    w.open = Some(None);
    Told::say(1, "The main video is open")
}

// ----- markers -----

fn colour(a: &Args) -> Res<Option<String>> {
    match a.text("colour") {
        None => Ok(None),
        Some(t) => table::colour(&t).map(Some).ok_or_else(|| {
            a.wrong(
                "bad_value",
                "colour",
                format!("`{t}` is not a colour."),
                "Such as #ffcc00 or gold",
            )
        }),
    }
}

pub fn marker_add(w: &mut Work<'_>, a: &Args) -> Out {
    let at = whens(w, a, "at")?;
    let colour = colour(a)?;
    let name = a.text("name").map(|n| n.trim().to_string()).unwrap_or_default();
    let many = at.len() > 1;
    let new: Vec<Marker> = at
        .iter()
        .enumerate()
        .map(|(n, f)| {
            let all = w.place().markers.len() + n + 1;
            let name = if name.is_empty() {
                format!("Marker {all}")
            } else if name.contains("{n}") {
                name.replace("{n}", &(n + 1).to_string())
            } else if many {
                format!("{name} {}", n + 1)
            } else {
                name.clone()
            };
            Marker {
                id: w.ids.make("m"),
                at: (*f).max(0),
                name,
                colour: colour.clone(),
                extra: Vec::new(),
            }
        })
        .collect();
    let text = match &new[..] {
        [m] => format!("Marker \"{}\" at {}", m.name, w.v.rate.short(m.at)),
        l => format!("{} markers", l.len()),
    };
    let (n, name) = (new.len(), new[0].name.clone());
    let place = w.place_mut();
    place.markers.extend(new);
    place.markers.sort_by_key(|m| m.at);
    if n == 1 { Told::named(name, text) } else { Told::say(n, text) }
}

pub fn marker_set(w: &mut Work<'_>, a: &Args) -> Out {
    let id = w.marker(a, "marker", a.need("marker")?.trim())?;
    let at = match a.text("at") {
        Some(t) => Some(w.moment(a, "at", &t, 0)?.0.max(0)),
        None => None,
    };
    let colour = colour(a)?;
    let name = a.text("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if at.is_none() && colour.is_none() && name.is_none() {
        return Err(a.wrong("missing", "at", "Say what to change: at=, name= or colour=.", ""));
    }
    let rate = w.v.rate;
    let place = w.place_mut();
    let (mut text, mut called) = (String::new(), String::new());
    if let Some(m) = place.markers.iter_mut().find(|m| m.id == id) {
        m.at = at.unwrap_or(m.at);
        m.colour = colour.or(m.colour.take());
        if let Some(n) = name {
            m.name = n;
        }
        text = format!("Marker \"{}\" at {}", m.name, rate.short(m.at));
        called.clone_from(&m.name);
    }
    place.markers.sort_by_key(|m| m.at);
    Told::named(called, text)
}

pub fn marker_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let t = a.need("marker")?;
    if t.trim().eq_ignore_ascii_case("all") {
        let n = w.place().markers.len();
        w.place_mut().markers.clear();
        return Told::say(n, format!("Removed {n} markers"));
    }
    let id = w.marker(a, "marker", t.trim())?;
    let name = w.place().markers.iter().find(|m| m.id == id).map(|m| m.name.clone());
    let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| t.trim().to_string());
    w.place_mut().markers.retain(|m| m.id != id);
    let text = format!("Removed the marker \"{name}\"");
    Ok(Told { did: Some("Marker removed"), ..Told::named(name, text)? })
}

// ----- notes -----

pub fn note_add(w: &mut Work<'_>, a: &Args) -> Out {
    // What is drawn may say it all.
    let drawn_only = a.has("marks") || a.has("box");
    let say = if drawn_only { a.text("say").unwrap_or_default() } else { a.need("say")? };
    let at = match a.text("at") {
        Some(t) => Some(w.moment(a, "at", &t, 0)?.0.max(0)),
        None => None,
    };
    let (clip, at) = match a.text("clip") {
        Some(t) => {
            let id = w.look().clip(&t).map_err(|m| a.miss("clip", m))?;
            let c = w.place().clip(&id).cloned();
            let (from, long) = c.map_or((0, 1), |c| (c.at, c.length));
            let head = w.world.playhead();
            let at = at.unwrap_or(if (from..from + long).contains(&head) { head } else { from });
            (Some(id), (at - from).clamp(0, long - 1))
        }
        None => {
            let at = at.unwrap_or_else(|| w.world.playhead());
            match w.place().track(TrackId::PICTURE).and_then(|t| t.hit(at)) {
                Some(c) => (Some(Arc::clone(&c.id)), at - c.at),
                None => (None, at),
            }
        }
    };
    let marks = match a.list("box") {
        None => Vec::new(),
        Some(l) => {
            let v: Vec<f64> = l.iter().filter_map(|t| t.trim().parse().ok()).collect();
            if v.len() != 4 || l.len() != 4 || v.iter().any(|v| !(0.0..=1.0).contains(v)) {
                return Err(a.wrong(
                    "bad_value",
                    "box",
                    "A box is [x, y, width, height], each from 0 to 1.",
                    "box=[0.4, 0.3, 0.2, 0.2]",
                ));
            }
            vec![Mark::new(INKS[0].1, Drawn::Box([v[0], v[1]], [v[2], v[3]]))]
        }
    };
    let marks: Vec<Node> = marks.iter().chain(&drawn(w, a)?).map(Mark::write).collect();
    let n = Note {
        id: w.ids.make("note"),
        clip: clip.clone(),
        at,
        by: a.text("by").unwrap_or_else(|| "you".into()),
        say: say.trim().to_string(),
        done: false,
        answer: String::new(),
        marks,
        extra: Vec::new(),
    };
    let on = clip.map_or_else(|| "on the video".to_string(), |c| format!("on {c}"));
    let text = format!("Note {} {on}", n.id);
    let name = if n.say.is_empty() { w.v.rate.short(w.place().when(&n)) } else { n.say.clone() };
    w.place_mut().notes.push(Arc::new(n));
    Told::named(name, text)
}

/// What `marks=` says is drawn.
fn drawn(w: &Work<'_>, a: &Args) -> Res<Vec<Mark>> {
    let Some(raw) = a.get("marks") else { return Ok(Vec::new()) };
    let all = match raw {
        Raw::List(l) => &l[..],
        one => std::slice::from_ref(one),
    };
    let wrong = |message: String| {
        let fix = "marks=[{box: [0.4, 0.3, 0.2, 0.2]}, {arrow: [0.1, 0.1, 0.4, 0.3]}]";
        a.wrong("bad_value", "marks", message, fix)
    };
    if all.len() > marks::MOST {
        return Err(wrong(format!("A note has {} marks at most.", marks::MOST)));
    }
    let shape = f64::from(w.v.size[0]) / f64::from(w.v.size[1].max(1));
    let mut out = Vec::with_capacity(all.len());
    for one in all {
        let read = Mark::read(&one.node());
        let Some(mark) = read else {
            let one: String = one.text().chars().take(60).collect();
            return Err(wrong(format!("`{one}` is no box, arrow, pen or words.")));
        };
        out.extend(mark.tidy(shape));
    }
    Ok(out)
}

/// The notes a command means: one by its ID, all, or those that are done.
fn notes(w: &Work<'_>, a: &Args) -> Res<Vec<Id>> {
    let t = a.need("note")?;
    let l = &w.place().notes;
    let out: Vec<Id> = match t.trim().to_lowercase().as_str() {
        "all" => l.iter().map(|n| Arc::clone(&n.id)).collect(),
        "done" => l.iter().filter(|n| n.done).map(|n| Arc::clone(&n.id)).collect(),
        id => {
            l.iter().filter(|n| n.id.eq_ignore_ascii_case(id)).map(|n| Arc::clone(&n.id)).collect()
        }
    };
    if out.is_empty() {
        let all: Vec<&str> = l.iter().take(8).map(|n| &*n.id).collect();
        let there = if all.is_empty() {
            "There are none here.".to_string()
        } else {
            format!("There are: {}", all.join(", "))
        };
        return Err(a.wrong("not_found", "note", format!("There is no note \"{t}\"."), there));
    }
    Ok(out)
}

pub fn note_done(w: &mut Work<'_>, a: &Args) -> Out {
    let which = notes(w, a)?;
    let done = a.switch("done")?.unwrap_or(true);
    // What is open again has no answer yet.
    let answer = a.text("answer").map(|t| t.trim().to_string());
    let mut said = String::new();
    for n in &mut w.place_mut().notes {
        if which.contains(&n.id) {
            let n = Arc::make_mut(n);
            n.done = done;
            match &answer {
                Some(answer) => n.answer.clone_from(answer),
                None if !done => n.answer.clear(),
                None => {}
            }
            said.clone_from(&n.say);
        }
    }
    let word = if done { "done" } else { "open again" };
    let did = if done { None } else { Some("Note open again") };
    let told = match &which[..] {
        [one] => Told::named(said, format!("Note {one} is {word}")),
        many => Told::say(many.len(), format!("{} notes are {word}", many.len())),
    };
    Ok(Told { did, ..told? })
}

pub fn note_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let which = notes(w, a)?;
    let first = w.place().notes.iter().find(|n| which.contains(&n.id));
    let say = first.map(|n| n.say.clone()).unwrap_or_default();
    w.place_mut().notes.retain(|n| !which.contains(&n.id));
    let [one] = &which[..] else {
        return Told::say(which.len(), format!("Removed {} notes", which.len()));
    };
    let told = Told::named(say, format!("Removed the note {one}"))?;
    Ok(Told { did: Some("Note removed"), ..told })
}
