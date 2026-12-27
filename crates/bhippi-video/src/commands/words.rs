//! Commands for what is said: subtitles, and cutting by words.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Out, Res, Told, Work, place_of};
use crate::args::Args;
use crate::doc::{Clip, Id, Kind, TrackId, What, Word, tidy};
use crate::edit::{Filler, plain_word};
use crate::find::Layer;
use crate::merge::Shift;
use crate::subtitles::{self, Line};
use crate::table;

/// The subtitle layer a command names, `subtitles` when it does not.
fn layer(w: &mut Work<'_>, a: &Args) -> Res<TrackId> {
    let l = match w.layer(a, "track")? {
        Some(l) if l.kind != Kind::Subtitles => {
            return Err(a.wrong(
                "does_not_fit",
                "track",
                format!("Subtitles cannot go on {}.", l.kind.word()),
                "track=subtitles or track=\"subtitles 2\"",
            ));
        }
        Some(l) => l,
        None => Layer { kind: Kind::Subtitles, one: None },
    };
    let id = l.one.unwrap_or(TrackId::first(Kind::Subtitles));
    w.need(a, "track", Layer { one: Some(id), ..l })?;
    if w.place().track(id).is_some_and(|t| t.head.locked) {
        return Err(a.wrong(
            "locked",
            "track",
            format!("\"{id}\" is locked."),
            "track_set track=… locked=false",
        ));
    }
    Ok(id)
}

/// Lays lines on a subtitle layer. Two at one time go one after the other.
fn lay(
    w: &mut Work<'_>,
    on: TrackId,
    lines: Vec<Line>,
    words: impl Fn(usize, &Line) -> Vec<Word>,
) -> Vec<Id> {
    let rate = w.v.rate;
    let mut end = 0;
    let mut made: Vec<Clip> = Vec::with_capacity(lines.len());
    for (n, l) in lines.iter().enumerate() {
        let at = rate.frames(l.from).max(end).max(0);
        let to = rate.frames(l.to).max(at + 1);
        let mut c = Clip::new(w.ids.make("line"), What::Text(l.text.as_str().into()), at, to - at);
        c.words = words(n, l).into();
        end = c.end();
        made.push(c);
    }
    let ids: Vec<Id> = made.iter().map(|c| Arc::clone(&c.id)).collect();
    let mut away = 0;
    let mut f = Filler::new(w.place_mut());
    for c in made {
        away += usize::from(f.add(Kind::Subtitles, Some(on), false, Arc::new(c)) != Some(on));
    }
    f.finish();
    if away > 0 {
        w.note(format!(
            "{away} of them lie on another subtitle layer, because \"{on}\" has lines there already"
        ));
    }
    ids
}

pub fn subtitle_add(w: &mut Work<'_>, a: &Args) -> Out {
    let text = a.need("text")?;
    let on = layer(w, a)?;
    let text = if text.contains('\n') { text } else { subtitles::rows(&text) };
    let long = w.frames(a, "length")?;
    if long.is_some_and(|l| l < 1) {
        return Err(a.wrong("bad_value", "length", "length has to be longer than nothing.", ""));
    }
    let read = w.v.rate.frames(subtitles::reading(&text));
    let (at, tie) = match a.text("at") {
        Some(t) => w.moment(a, "at", &t, long.unwrap_or(read))?,
        None => (w.world.playhead(), None),
    };
    let at = at.max(0);
    let mut length = long.unwrap_or(read);
    if long.is_none()
        && let Some(t) = w.place().track(on)
        && let Some(next) = t.clips.get(t.after(at))
    {
        // It makes room for the next line, as long as it can still be read.
        let room = next.at - at;
        if room < length && room * 2 >= length {
            length = room;
        }
    }
    let wish = a.text("id");
    let id = w.new_id(a, wish.as_deref(), "line")?;
    let mut c = Clip::new(Arc::clone(&id), What::Text(text.into()), at, length);
    c.tied = tie;
    let named = a.has("track");
    let p = w.place_mut();
    let own = p.add(Kind::Subtitles, Some(on), Arc::new(c));
    if own != on {
        if named {
            return Err(a.wrong(
                "taken",
                "at",
                format!("There is a line on \"{on}\" at that time."),
                "Another time, or leave track= out.",
            ));
        }
        w.note("There is a line at that time already, so it has a layer of its own");
    }
    Told::clips(vec![id])
}

pub fn from_text(w: &mut Work<'_>, a: &Args) -> Out {
    let texts = subtitles::cut(&a.need("text")?);
    if texts.is_empty() {
        return Err(a.missing("text"));
    }
    let on = layer(w, a)?;
    let rate = w.v.rate;
    let at = match a.text("at") {
        Some(t) => Some(rate.seconds(w.moment(a, "at", &t, 0)?.0.max(0))),
        None => None,
    };
    let until = match a.text("until") {
        Some(t) => Some(rate.seconds(w.moment(a, "until", &t, 0)?.0)),
        None => None,
    };
    if let (Some(a1), Some(b)) = (at, until)
        && b <= a1
    {
        return Err(a.wrong("bad_value", "until", "until= has to be later than at=.", ""));
    }
    // Where somebody speaks, in seconds, when nobody says when.
    let voice: Vec<(f64, f64)> = if at.is_none() && until.is_none() {
        w.place()
            .of_kind(Kind::Voice)
            .iter()
            .map(|(_, c)| (rate.seconds(c.at), rate.seconds(c.end())))
            .collect()
    } else {
        Vec::new()
    };
    let mut lines: Vec<Line> = Vec::new();
    let scripts: Vec<Vec<String>> =
        a.need("text")?.lines().filter(|l| !l.trim().is_empty()).map(subtitles::cut).collect();
    let with = if voice.is_empty() {
        let from = at.unwrap_or(0.0);
        // Not longer than the video, when there is one and nobody says more.
        let end = until.or_else(|| {
            let end = rate.seconds(w.place().end());
            let need: f64 = texts.iter().map(|t| subtitles::reading(t)).sum();
            (end > from + 1.0 && need > end - from).then_some(end)
        });
        lines = subtitles::spread(&texts, from, end);
        "spread by their length"
    } else if scripts.len() == voice.len() {
        // One line of the script for each piece of the voice.
        for (l, (from, to)) in scripts.iter().zip(&voice) {
            lines.extend(subtitles::spread(l, *from, Some(*to)));
        }
        "one line of the script for each voice clip"
    } else {
        // All of the voice as one stretch of time without its gaps.
        let all: f64 = voice.iter().map(|(a, b)| b - a).sum();
        let real = |t: f64| {
            let mut left = t;
            for (a, b) in &voice {
                if left <= b - a + 1e-9 {
                    return a + left;
                }
                left -= b - a;
            }
            voice.last().map_or(0.0, |v| v.1)
        };
        for l in subtitles::spread(&texts, 0.0, Some(all)) {
            let from = real(l.from + 1e-6);
            // It ends with the piece of voice it starts in, or a little into the next.
            let to = real(l.to).max(from + 0.3);
            lines.push(Line { from, to, text: l.text });
        }
        "along the voice"
    };
    for l in &mut lines {
        l.text = subtitles::rows(&l.text);
    }
    let made = lay(w, on, lines, |_, l| subtitles::words(&l.text, (l.to - l.from) * 0.92));
    let text = format!("{} subtitles, {with}", made.len());
    Told::both(made, text)
}

pub fn import(w: &mut Work<'_>, a: &Args) -> Out {
    let text = match (a.text("file"), a.text("text")) {
        (Some(f), None) => w.world.text(f.trim()).map_err(|e| {
            a.wrong(
                "no_file",
                "file",
                format!("{e}."),
                "Name an .srt or .vtt file of this project.",
            )
        })?,
        (None, Some(t)) => t,
        _ => {
            return Err(a.wrong(
                "missing",
                "file",
                "Say which file: file=media/lake.srt, or text= with its text.",
                "",
            ));
        }
    };
    let on = layer(w, a)?;
    let by = match w.span(a, "at")? {
        Some(f) => f / w.v.rate.per_second(),
        None => 0.0,
    };
    let key = if a.has("file") { "file" } else { "text" };
    let mut lines = subtitles::read(&text).map_err(|e| {
        a.wrong("bad_value", key, format!("{e}."), "It has to be an .srt or .vtt file.")
    })?;
    for l in &mut lines {
        l.from += by;
        l.to += by;
    }
    let before = lines.len();
    lines.retain(|l| l.to > 0.0);
    if lines.is_empty() {
        return Err(a.wrong("out_of_range", "at", "All of them would lie before the start.", ""));
    }
    if lines.len() < before {
        let n = before - lines.len();
        w.note(format!("{n} lie before the start and were left out"));
    }
    let made = lay(w, on, lines, |_, l| subtitles::words(&l.text, (l.to - l.from) * 0.92));
    let text = format!("{} subtitles", made.len());
    Told::both(made, text)
}

pub fn style(w: &mut Work<'_>, a: &Args) -> Out {
    let style = a.named("style", table::SUBTITLES)?;
    let at = match a.text("at") {
        None => None,
        Some(t) if matches!(t.trim(), "usual" | "none" | "off") => Some(None),
        Some(t) => match t.trim().parse::<f64>() {
            Ok(v) if (0.0..=1.0).contains(&v) => Some(Some(tidy(v))),
            _ => {
                return Err(a.wrong(
                    "out_of_range",
                    "at",
                    "Where subtitles stand goes from 0 (top) to 1 (bottom).",
                    "at=0.88, or at=usual",
                ));
            }
        },
    };
    if style.is_none() && at.is_none() {
        return Err(a.missing("style"));
    }
    let mut did = Vec::new();
    if let Some(s) = style {
        w.v.subtitles = s.into();
        did.push(format!(
            "Subtitles in the style \"{}\"",
            crate::doc::name_of(table::SUBTITLES, s)
        ));
    }
    if let Some(v) = at {
        w.v.subtitles_at = v;
        did.push(match v {
            Some(v) => format!("they stand at {}", crate::json::number(v)),
            None => "they stand at their usual place".into(),
        });
    }
    Told::say(0, did.join(", "))
}

/// The subtitles among the chosen clips, or an error.
fn lines(w: &mut Work<'_>, a: &Args) -> Res<Vec<Id>> {
    let ids = w.chosen(a)?;
    let place = w.place();
    for id in &ids {
        if place.find(id).is_none_or(|(t, _)| place.tracks[t].id.kind != Kind::Subtitles) {
            return Err(a.wrong(
                "does_not_fit",
                "clip",
                format!("{id} is not a subtitle."),
                "where=\"track=subtitles\" chooses them",
            ));
        }
    }
    Ok(ids)
}

pub fn split(w: &mut Work<'_>, a: &Args) -> Out {
    let ids = lines(w, a)?;
    let [id] = &ids[..] else {
        return Err(a.wrong("bad_value", "clip", "One line at a time.", ""));
    };
    let Some(c) = w.place().clip(id).cloned() else { return Err(a.missing("clip")) };
    let text = c.text().unwrap_or("").to_string();
    let all: Vec<&str> = text.split_whitespace().collect();
    if all.len() < 2 || c.length < 2 {
        return Err(a.wrong("does_not_fit", "clip", format!("{id} is too short to be split."), ""));
    }
    let timed = c.words.len() == all.len();
    let rate = w.v.rate;
    let i = match a.text("before") {
        Some(b) => {
            // One word, or the first few of the second half.
            let want: Vec<String> = b.split_whitespace().map(plain_word).collect();
            let hit = (1..all.len()).find(|i| {
                want.iter()
                    .enumerate()
                    .all(|(k, q)| all.get(i + k).is_some_and(|w| plain_word(w) == *q))
            });
            match hit.filter(|_| !want.is_empty()) {
                Some(i) => i,
                None => {
                    return Err(a.wrong(
                        "not_found",
                        "before",
                        format!(
                            "\"{b}\" is not in \"{}\", or it is its first word.",
                            all.join(" ")
                        ),
                        "",
                    ));
                }
            }
        }
        None => {
            // At the playhead when it is in there, else where it has two rows, else in the middle.
            let head = w.world.playhead() - c.at;
            let near = |want: f64| {
                (1..all.len()).min_by(|x, y| {
                    let at = |i: usize| {
                        if timed {
                            c.words[i].at
                        } else {
                            i as f64 / all.len() as f64 * rate.seconds(c.length)
                        }
                    };
                    (at(*x) - want).abs().total_cmp(&(at(*y) - want).abs())
                })
            };
            if head > 0 && head < c.length {
                near(rate.seconds(head)).unwrap_or(1)
            } else {
                match text.split_once('\n').map(|(a, _)| a.split_whitespace().count()) {
                    Some(n) if n > 0 && n < all.len() => n,
                    _ => all.len().div_ceil(2),
                }
            }
        }
    };
    let cut = if timed {
        rate.frames(c.words[i].at)
    } else {
        let n = |l: &[&str]| l.iter().map(|w| w.chars().count() + 1).sum::<usize>() as f64;
        (n(&all[..i]) / n(&all) * c.length as f64).round() as i64
    }
    .clamp(1, c.length - 1);
    let (left, right) = (all[..i].join(" "), all[i..].join(" "));
    let words = Arc::clone(&c.words);
    let which = HashSet::from([Arc::clone(id)]);
    let Work { v, ids: names, here, .. } = w;
    let place = place_of(v, here.as_ref());
    let new = place.split(c.at + cut, Some(&which), names, rate);
    let Some(new) = new.first().cloned() else {
        return Err(a.wrong("locked", "clip", format!("{id} is on a locked layer."), ""));
    };
    for (id, text, part, by) in
        [(id, left, 0..i, 0.0), (&new, right, i..all.len(), rate.seconds(cut))]
    {
        if let Some(c) = place.clip_mut(id) {
            c.what = What::Text(subtitles::rows(&text).into());
            c.words = if timed {
                words[part]
                    .iter()
                    .map(|w| Word { at: tidy((w.at - by).max(0.0)), ..w.clone() })
                    .collect()
            } else {
                Arc::from([])
            };
        }
    }
    Told::clips(vec![Arc::clone(id), new])
}

pub fn merge(w: &mut Work<'_>, a: &Args) -> Out {
    let ids = lines(w, a)?;
    let place = w.place();
    let mut list: Vec<(TrackId, usize)> =
        ids.iter().filter_map(|i| place.find(i).map(|(t, c)| (place.tracks[t].id, c))).collect();
    list.sort_unstable();
    if list.len() == 1 {
        // With the one after it.
        list.push((list[0].0, list[0].1 + 1));
    }
    let on = list[0].0;
    let track = place.track(on);
    let next = list.windows(2).all(|w| w[0].0 == w[1].0 && w[0].1 + 1 == w[1].1);
    let all: Vec<Arc<Clip>> =
        list.iter().filter_map(|(_, i)| track?.clips.get(*i).cloned()).collect();
    if !next || all.len() != list.len() {
        return Err(a.wrong(
            "does_not_fit",
            "clip",
            "Only lines that follow one another on one layer can be joined.",
            "",
        ));
    }
    let joined = join(&all, w.v.rate);
    let id = Arc::clone(&joined.id);
    let gone: HashSet<Id> = all[1..].iter().map(|c| Arc::clone(&c.id)).collect();
    let place = w.place_mut();
    place.take(&gone);
    if let Some(c) = place.clip_mut(&id) {
        *c = joined;
    }
    Told::clips(vec![id])
}

/// Several lines as one, from the start of the first to the end of the last.
fn join(all: &[Arc<Clip>], rate: crate::time::Rate) -> Clip {
    let mut out = (*all[0]).clone();
    let last = &all[all.len() - 1];
    let texts: Vec<&str> =
        all.iter().filter_map(|c| c.text()).flat_map(str::split_whitespace).collect();
    out.what = What::Text(subtitles::rows(&texts.join(" ")).into());
    out.length = last.end() - out.at;
    out.fade_out = last.fade_out;
    out.words = if all.iter().all(|c| !c.words.is_empty()) {
        all.iter()
            .flat_map(|c| {
                let by = rate.seconds(c.at - out.at);
                c.words.iter().map(move |w| Word { at: tidy(w.at + by), ..w.clone() })
            })
            .collect()
    } else {
        Arc::from([])
    };
    out
}

/// A stretch of time in which words are said that should go.
struct Said {
    from: i64,
    to: i64,
}

pub fn cut(w: &mut Work<'_>, a: &Args) -> Out {
    let what: Vec<Vec<String>> = a
        .need("words")?
        .split('|')
        .map(|p| p.split_whitespace().map(plain_word).filter(|w| !w.is_empty()).collect::<Vec<_>>())
        .filter(|p| !p.is_empty())
        .collect();
    if what.is_empty() {
        return Err(a.missing("words"));
    }
    let nth = a.count("nth", 100_000)?;
    let rate = w.v.rate;
    // The voice knows best when a word is said; a line of subtitles, or a
    // picture with somebody who speaks, is asked when there is no voice.
    let place = w.place();
    let speaks = |k: Kind| -> Vec<Arc<Clip>> {
        place
            .of_kind(k)
            .into_iter()
            .filter(|(_, c)| !c.words.is_empty())
            .map(|(_, c)| Arc::clone(c))
            .collect()
    };
    let list = [Kind::Voice, Kind::Picture, Kind::Subtitles]
        .into_iter()
        .map(speaks)
        .find(|l| !l.is_empty());
    let Some(list) = list else {
        return Err(a.wrong(
            "not_found",
            "words",
            "No clip has words with times yet.",
            "Subtitles from speech bring them.",
        ));
    };
    let mut hits: Vec<Said> = Vec::new();
    for c in &list {
        let said: Vec<String> = c.words.iter().map(|w| plain_word(&w.text)).collect();
        let end = rate.seconds(c.length);
        let mut i = 0;
        while i < said.len() {
            let hit = what.iter().filter(|p| said[i..].starts_with(p)).map(Vec::len).max();
            let Some(n) = hit else {
                i += 1;
                continue;
            };
            let from = c.words[i].at.clamp(0.0, end);
            let to = c.words.get(i + n).map_or(end, |w| w.at).clamp(0.0, end);
            let (from, to) = (c.at + rate.frames(from), c.at + rate.frames(to));
            if to > from {
                hits.push(Said { from, to });
            }
            i += n;
        }
    }
    hits.sort_by_key(|h| h.from);
    let found = hits.len();
    if let Some(n) = nth {
        if n > found {
            return Err(a.wrong("out_of_range", "nth", format!("It is said {found} times."), ""));
        }
        hits = hits.into_iter().skip(n - 1).take(1).collect();
    }
    if hits.is_empty() {
        let near: Vec<String> = {
            let mut all: Vec<String> =
                list.iter().flat_map(|c| c.words.iter().map(|w| plain_word(&w.text))).collect();
            all.sort_unstable();
            all.dedup();
            let first = &what[0][0];
            crate::args::near(first, all.iter().map(String::as_str))
        };
        let mut e = a.wrong(
            "not_found",
            "words",
            "Nobody says that.",
            "video_read track=subtitles shows what is said.",
        );
        e.did_you_mean = near;
        return Err(e);
    }
    // Two that touch are one.
    let mut holes: Vec<(i64, i64)> = Vec::new();
    for h in &hits {
        match holes.last_mut() {
            Some(l) if h.from <= l.1 => l.1 = l.1.max(h.to),
            _ => holes.push((h.from, h.to)),
        }
    }
    let gone: i64 = holes.iter().map(|(a, b)| b - a).sum();
    for (from, to) in holes.iter().rev() {
        take_time(w, *from, *to);
    }
    let n = hits.len();
    let secs = w.secs(gone);
    Told::say(
        n,
        format!(
            "Cut {n} {} out, {secs} in all; everything after moved up",
            if n == 1 { "place" } else { "places" }
        ),
    )
}

/// Takes a stretch of speech out: picture, voice and subtitles are cut at
/// both ends, music only gets shorter.
fn take_time(w: &mut Work<'_>, from: i64, to: i64) {
    let rate = w.v.rate;
    let Work { v, ids, here, shifts, .. } = w;
    shifts.push(Shift { place: here.clone(), at: from, by: from - to });
    let place = place_of(v, here.as_ref());
    // Subtitles stay one line: what is said in between leaves their text.
    let mut texts: HashMap<Id, (String, Vec<Word>)> = HashMap::new();
    for (_, c) in place.of_kind(Kind::Subtitles) {
        if c.end() <= from || c.at >= to {
            continue;
        }
        let all: Vec<&str> = c.text().unwrap_or("").split_whitespace().collect();
        if c.words.len() != all.len() {
            if c.at >= from && c.end() <= to {
                texts.insert(Arc::clone(&c.id), Default::default());
            }
            continue;
        }
        let (a, b) = (rate.seconds(from - c.at), rate.seconds(to - c.at));
        // A frame of play: words and pictures do not start at the same moment.
        let play = rate.seconds(1) * 0.6;
        let keep = |w: &Word| w.at < a - play || w.at >= b - play;
        let left: Vec<Word> = c
            .words
            .iter()
            .filter(|w| keep(w))
            .map(|w| Word {
                at: tidy(if w.at < a { w.at } else { (w.at - (b - a)).max(a.max(0.0)) }),
                ..w.clone()
            })
            .collect();
        let text: Vec<&str> =
            all.iter().zip(c.words.iter()).filter(|(_, w)| keep(w)).map(|(t, _)| *t).collect();
        texts.insert(Arc::clone(&c.id), (text.join(" "), left));
    }
    let halves: HashSet<Id> = place
        .clips()
        .filter(|(t, c)| {
            (t.kind == Kind::Picture || t.kind == Kind::Voice) && c.at < to && c.end() > from
        })
        .map(|(_, c)| Arc::clone(&c.id))
        .collect();
    let mut which = halves;
    for at in [from, to] {
        let new = place.split(at, Some(&which), ids, rate);
        which.extend(new);
    }
    place.remove_time(from, to, &HashSet::new(), rate);
    for (id, (text, words)) in texts {
        if text.is_empty() {
            place.take(&HashSet::from([id]));
        } else if let Some(c) = place.clip_mut(&id) {
            c.what = What::Text(subtitles::rows(&text).into());
            c.words = words.into();
        }
    }
}
