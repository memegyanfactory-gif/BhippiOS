//! Commands for what moves and for effects: keyframes, paths, effects,
//! effect layers.

use std::sync::Arc;

use super::clips::until_when;
use super::{Out, Res, Settings, Told, Work, named, place_of};
use crate::args::{Args, Raw};
use crate::doc::{Clip, Ease, Effect, Id, Key, Kind, Num, What, tidy};
use crate::sum::{Here, Sum, Unit};
use crate::table::{self, EffectInfo, Knob, Prop, on};
use crate::time::Rate;

// ----- what can have keyframes -----

/// A number of a clip, or of one of its effects.
#[derive(Clone, Copy)]
pub(super) enum Target {
    Prop(Prop),
    Knob(&'static EffectInfo, Knob),
}

impl Target {
    pub fn read(key: &str) -> Option<Target> {
        Prop::read(key)
            .map(Target::Prop)
            .or_else(|| table::effect(key).map(|e| Target::Knob(e, e.knobs[0])))
    }

    pub fn range(self) -> (f64, f64) {
        match self {
            Target::Prop(p) => (p.info().min, p.info().max),
            Target::Knob(_, k) => (k.min, k.max),
        }
    }

    pub fn fits(self, c: &Clip, kind: Kind) -> bool {
        let takes = c.takes(kind);
        match self {
            Target::Prop(p) => p.info().on & takes != 0,
            Target::Knob(..) => (on::PICTURE | on::TEXT | on::LAYER) & takes != 0,
        }
    }

    /// What it is now. An effect that is not there yet does nothing.
    fn get(self, c: &Clip) -> Num {
        match self {
            Target::Prop(p) => c.num(p).cloned().unwrap_or(Num::Still(c.usual(p))),
            Target::Knob(e, k) => match c.effect(e.id) {
                Some(q) => q.num(k.name).cloned().unwrap_or(Num::Still(k.usual)),
                None => Num::Still(if k.min <= 0.0 { 0.0 } else { k.usual }),
            },
        }
    }

    pub fn set(self, c: &mut Clip, n: Num) {
        match self {
            Target::Prop(p) => c.set(p, n),
            Target::Knob(e, k) => c.effect_mut(e.id).set(k.name, n),
        }
    }
}

/// `ease=snap` or `ease=[0.2, 0, 0, 1]`.
fn ease(a: &Args) -> Res<Option<Ease>> {
    let Some(t) = a.text("ease") else { return Ok(None) };
    read_ease(a, "ease", &t).map(Some)
}

fn read_ease(a: &Args, key: &str, t: &str) -> Res<Ease> {
    let l: Vec<f64> = t.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    if let [x1, y1, x2, y2] = l[..] {
        let fits = |x: f64, y: f64| (0.0..=1.0).contains(&x) && (-4.0..=4.0).contains(&y);
        if !fits(x1, y1) || !fits(x2, y2) {
            return Err(a.wrong(
                "out_of_range",
                key,
                "The two handles of a curve go from 0 to 1 in time.",
                "[0.2, 0, 0, 1]",
            ));
        }
        return Ok(Ease::Curve([x1, y1, x2, y2]));
    }
    let id = named(a, "ease", t, table::EASES)?;
    Ok(Ease::read(id).unwrap_or_default())
}

/// When, seen from the start of a clip.
enum When {
    /// A part of its length and a little more: start, middle, end-10f, 25%.
    Part(f64, Option<Sum>),
    /// A time of the video; it may be a sum with `n`.
    Sum(Sum),
    /// A moment that is the same for all, such as `marker:"Drop"`.
    At(i64),
}

impl When {
    fn read(w: &Work<'_>, a: &Args, key: &str) -> Res<Option<When>> {
        let Some(t) = a.text(key) else { return Ok(None) };
        if let Some(p) = part(&t, w.v.rate) {
            return Ok(Some(p));
        }
        Ok(Some(match Sum::read(&t, Unit::Time(w.v.rate)) {
            Ok(s) => When::Sum(s),
            Err(_) => When::At(w.moment(a, key, &t, 0)?.0),
        }))
    }

    /// Counted from the start of the clip.
    fn at(&self, a: &Args, key: &str, rate: Rate, c: &Clip, here: Here<'_>) -> Res<i64> {
        let time = |s: &Sum| -> Res<i64> {
            let v = s.at(&Here { key, ..here });
            if v.is_finite() {
                Ok(rate.frames(v + 1e-9))
            } else {
                Err(a.wrong("bad_value", key, "This sum has no answer.", ""))
            }
        };
        Ok(match self {
            When::Part(p, by) => {
                (c.length as f64 * p).round() as i64 + by.as_ref().map_or(Ok(0), time)?
            }
            When::At(f) => f - c.at,
            When::Sum(s) => time(s)? - c.at,
        })
    }
}

/// `start`, `middle`, `end`, `25%`, and any of them with `+10f` or `-1s`.
fn part(t: &str, rate: Rate) -> Option<When> {
    let t = t.trim().to_lowercase();
    // Not the first letter: `-1s` alone is a time.
    let cut = t.char_indices().skip(1).find(|(_, c)| matches!(c, '+' | '-')).map(|(i, _)| i);
    let (word, by) = t.split_at(cut.unwrap_or(t.len()));
    let p = match word.trim() {
        "start" => 0.0,
        "middle" | "center" | "centre" => 0.5,
        "end" => 1.0,
        w => {
            let v = w.strip_suffix('%')?.trim().parse::<f64>().ok()? / 100.0;
            if !(0.0..=1.0).contains(&v) {
                return None;
            }
            v
        }
    };
    let by = match by {
        "" => None,
        by => Some(Sum::read(by.strip_prefix('+').unwrap_or(by), Unit::Time(rate)).ok()?),
    };
    Some(When::Part(p, by))
}

/// Keyframes as they were written: `[[0, 1], [2s, 1.2, snap]]`, or only the
/// values, `[1, 1.2]`, spread evenly over the clip. Times count from its start.
pub(super) struct KeyList(Vec<(When, f64, Ease)>);

impl KeyList {
    /// None when it is one value and not a list.
    pub fn read(
        a: &Args,
        key: &str,
        t: Target,
        raw: &Raw,
        rate: Rate,
        usual: Ease,
    ) -> Res<Option<Self>> {
        let Raw::List(list) = raw else { return Ok(None) };
        if list.is_empty() {
            return Ok(None);
        }
        let fix = format!(
            "{key}=[1, 1.2] from start to end, or with times: {key}=[[0, 1], [2s, 1.2, snap]]"
        );
        let bad = |e: String| a.wrong("bad_value", key, e, fix.clone());
        let (min, max) = t.range();
        let value = |v: &Raw| -> Res<f64> {
            let v = v.text();
            let n: f64 = v.trim().parse().map_err(|_| bad(format!("`{v}` is not a number.")))?;
            if (min..=max).contains(&n) {
                return Ok(tidy(n));
            }
            let (min, max) = (crate::json::number(min), crate::json::number(max));
            Err(a.wrong("out_of_range", key, format!("{key} goes from {min} to {max}."), ""))
        };
        let mut out = Vec::with_capacity(list.len());
        if !list.iter().any(|k| matches!(k, Raw::List(_))) {
            let last = list.len().saturating_sub(1).max(1) as f64;
            for (i, v) in list.iter().enumerate() {
                out.push((When::Part(i as f64 / last, None), value(v)?, usual));
            }
            return Ok(Some(Self(out)));
        }
        for k in list {
            let Raw::List(k) = k else { return Err(bad("Each keyframe is [when, value].".into())) };
            let [at, v, ease @ ..] = &k[..] else {
                return Err(bad("Each keyframe is [when, value] or [when, value, ease].".into()));
            };
            if ease.len() > 1 {
                return Err(bad("Each keyframe is [when, value] or [when, value, ease].".into()));
            }
            let at = at.text();
            let at = match part(&at, rate) {
                Some(p) => p,
                None => When::Sum(Sum::read(&at, Unit::Time(rate)).map_err(bad)?),
            };
            let ease = match ease {
                [e] => read_ease(a, key, &e.text())?,
                _ => usual,
            };
            out.push((at, value(v)?, ease));
        }
        Ok(Some(Self(out)))
    }

    /// The keyframes on one clip.
    pub fn on(
        &self,
        a: &Args,
        key: &str,
        rate: Rate,
        c: &Clip,
        here: Here<'_>,
    ) -> Res<Option<Num>> {
        let mut keys = Vec::with_capacity(self.0.len());
        for (at, value, ease) in &self.0 {
            let at = match at {
                When::Sum(s) => rate.frames(s.at(&Here { key, ..here }) + 1e-9),
                at => at.at(a, key, rate, c, here)?,
            };
            keys.push(Key { at, value: *value, ease: *ease });
        }
        Ok(Num::keys(keys))
    }

    /// The largest of its values.
    pub fn most(&self) -> f64 {
        self.0.iter().map(|(_, v, _)| *v).fold(f64::MIN, f64::max)
    }
}

/// The numbers a command wants to move, and what it says about each.
fn targets(a: &Args) -> Res<Vec<(&str, Target, &Raw)>> {
    let out: Vec<_> = a.rest().filter_map(|(k, v)| Target::read(k).map(|t| (k, t, v))).collect();
    if out.is_empty() {
        return Err(a.wrong(
            "missing",
            "",
            "Say what moves.",
            "Such as scale=1.2, x=0.1, opacity=0 or blur=0.4",
        ));
    }
    Ok(out)
}

fn put(old: &Num, new: impl IntoIterator<Item = Key>) -> Num {
    let mut l = old.list().to_vec();
    l.extend(new);
    Num::keys(l).unwrap_or(Num::Still(0.0))
}

/// After its speed changed, a clip may not run past the end of its source.
fn keep_inside(w: &mut Work<'_>, ids: &[Id]) {
    let mut short = 0;
    for id in ids {
        let Some(c) = w.place().clip(id) else { continue };
        let Some(all) = w.v.frames_of(c).filter(|_| c.source().is_some()) else { continue };
        if c.from + c.travel(c.length as f64) > all + 1.0
            && let Some(c) = w.place_mut().clip_mut(id)
        {
            c.fit(all);
            short += 1;
        }
    }
    if short > 0 {
        w.note(format!("{short} of them play more of their source than there is, so they show an earlier part or got shorter"));
    }
}

/// How a value got set that fits none of the chosen clips.
fn none_fits(a: &Args, key: &str) -> bhippi_geom::CommandError {
    a.wrong(
        "does_not_fit",
        key,
        format!("`{key}` cannot be set on any of these."),
        "video_docs `settings` says what goes where.",
    )
}

pub fn key_set(w: &mut Work<'_>, a: &Args) -> Out {
    let what = targets(a)?;
    let ease = ease(a)?.unwrap_or_default();
    let when = When::read(w, a, "at")?;
    let head = w.world.playhead();
    let ids = w.chosen(a)?;
    let (rate, count) = (w.v.rate, ids.len());
    enum Value {
        List(KeyList),
        One(Sum),
    }
    let mut values: Vec<(&str, Target, Value)> = Vec::new();
    for (key, t, raw) in what {
        if let Some(l) = KeyList::read(a, key, t, raw, rate, ease)? {
            values.push((key, t, Value::List(l)));
            continue;
        }
        let (min, max) = t.range();
        let bad = |e: String| {
            a.wrong(
                "bad_value",
                key,
                e,
                "scale=1.2 at=0:04, or a list: scale=[[0, 1], [2s, 1.2, snap]]",
            )
        };
        let s = Sum::read(&raw.text(), Unit::Plain).map_err(bad)?;
        if s.still() && !s.builds_on() && !(min..=max).contains(&s.at(&Here::default())) {
            return Err(a.wrong(
                "out_of_range",
                key,
                format!(
                    "{key} goes from {} to {}.",
                    crate::json::number(min),
                    crate::json::number(max)
                ),
                "",
            ));
        }
        values.push((key, t, Value::One(s)));
    }
    if when.is_some() && values.iter().all(|(_, _, v)| matches!(v, Value::List(_))) {
        return Err(a.wrong(
            "bad_value",
            "at",
            "A list has its own times, counted from the start of the clip.",
            "Leave at= out.",
        ));
    }
    let mut fitted = vec![false; values.len()];
    let mut outside = 0;
    place_of(&mut w.v, w.here.as_ref()).each(&ids, |n, kind, c| -> Res<()> {
        let here = Here { n, count, col: n, ..Here::default() };
        let at = match &when {
            Some(t) => t.at(a, "at", rate, c, here)?,
            None => head - c.at,
        };
        let mut out = false;
        for (i, (key, t, v)) in values.iter().enumerate() {
            if !t.fits(c, kind) {
                continue;
            }
            fitted[i] = true;
            let old = t.get(c);
            let (min, max) = t.range();
            match v {
                Value::List(l) => {
                    let keys = l.on(a, key, rate, c, here)?;
                    t.set(c, keys.unwrap_or(old));
                }
                Value::One(s) => {
                    if !(0..=c.length).contains(&at) {
                        out = true;
                        continue;
                    }
                    let v = s.at(&Here { key, was: old.at(at as f64), ..here });
                    if !v.is_finite() {
                        return Err(a.wrong("bad_value", key, "This sum has no answer.", ""));
                    }
                    let value = tidy(v.clamp(min, max));
                    t.set(c, put(&old, [Key { at, value, ease }]));
                }
            }
        }
        outside += usize::from(out);
        Ok(())
    })?;
    if let Some(i) = fitted.iter().position(|f| !f) {
        return Err(none_fits(a, values[i].0));
    }
    if outside == count {
        return Err(a.wrong(
            "out_of_range",
            "at",
            "None of these clips is there at that time.",
            "at= is a time of the video, or start, middle, end, 25% of the clip.",
        ));
    }
    if outside > 0 {
        w.note(format!("{outside} of them are not there at that time and stayed as they were"));
    }
    if values.iter().any(|(_, t, _)| matches!(t, Target::Prop(Prop::Speed))) {
        keep_inside(w, &ids);
    }
    if count == 1 && values.iter().all(|(_, _, v)| matches!(v, Value::One(_))) {
        // One keyframe alone moves nothing: say so once, it is easily forgotten.
        if let Some(c) = w.place().clip(&ids[0]) {
            let lone: Vec<&str> = values
                .iter()
                .filter(|(_, t, _)| t.get(c).list().len() == 1)
                .map(|(k, ..)| *k)
                .collect();
            if !lone.is_empty() {
                let text = format!(
                    "{} has one keyframe, so it stands still; a second one at another time makes it move",
                    lone.join(" and ")
                );
                w.note(text);
            }
        }
    }
    Told::clips(ids)
}

pub fn key_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let what: Option<Vec<(String, Target)>> = match a.list("what") {
        None => None,
        Some(l) => {
            let mut out = Vec::new();
            for k in l {
                let Some(t) = Target::read(&k) else {
                    let mut e =
                        a.wrong("bad_value", "what", format!("There is no value `{k}`."), "");
                    let all = table::PROPS
                        .iter()
                        .map(|p| p.name)
                        .chain(table::EFFECTS.iter().map(|e| e.id));
                    e.did_you_mean = crate::args::near(&k, all);
                    return Err(e);
                };
                out.push((k, t));
            }
            Some(out)
        }
    };
    let when = When::read(w, a, "at")?;
    let head = w.world.playhead();
    let ids = w.chosen(a)?;
    let (rate, count) = (w.v.rate, ids.len());
    let mut gone = 0;
    place_of(&mut w.v, w.here.as_ref()).each(&ids, |n, _, c| -> Res<()> {
        let at = match &when {
            Some(t) => {
                Some(t.at(a, "at", rate, c, Here { n, count, col: n, ..Here::default() })?)
            }
            None => None,
        };
        let still = (head - c.at).clamp(0, c.length) as f64;
        let mut less = |v: &Num| -> Option<Num> {
            let l = v.list();
            let left: Vec<Key> = match at {
                None => Vec::new(),
                Some(at) => l.iter().filter(|k| k.at != at).copied().collect(),
            };
            if left.len() == l.len() {
                return None;
            }
            gone += l.len() - left.len();
            Some(Num::keys(left).unwrap_or(Num::Still(tidy(v.at(still)))))
        };
        match &what {
            Some(l) => {
                for (_, t) in l {
                    if let Some(n) = less(&t.get(c)) {
                        t.set(c, n);
                    }
                }
            }
            None => {
                let new: Vec<(Prop, Num)> =
                    c.nums.iter().filter_map(|(p, v)| less(v).map(|n| (*p, n))).collect();
                for (p, n) in new {
                    c.set(p, n);
                }
                for e in &mut c.effects {
                    for (_, v) in &mut e.nums {
                        if let Some(n) = less(v) {
                            *v = n;
                        }
                    }
                }
            }
        }
        Ok(())
    })?;
    if gone == 0 {
        return Err(a.wrong(
            "not_found",
            "",
            "There are no such keyframes.",
            "video_read shows them.",
        ));
    }
    Told::both(ids, format!("Removed {gone} {}", if gone == 1 { "keyframe" } else { "keyframes" }))
}

/// Keyframes along a path are at least this far apart.
const MOST_KEYS: i64 = 2_000;

pub fn motion_add(w: &mut Work<'_>, a: &Args) -> Out {
    let what = targets(a)?;
    let ease = ease(a)?;
    let rate = w.v.rate;
    let (from, to) = (When::read(w, a, "from")?, When::read(w, a, "to")?);
    let delay = w.sum(a, "delay", Unit::Time(rate))?;
    let step = w.frames(a, "step")?.unwrap_or(rate.frames(0.2)).max(1);
    let mut goals: Vec<(&str, Target, Sum)> = Vec::new();
    for (key, t, raw) in what {
        let s = Sum::read(&raw.text(), Unit::Plain).map_err(|e| {
            a.wrong("bad_value", key, e, "A number, or a sum such as 0.3*cos(6.28*t)")
        })?;
        let (min, max) = t.range();
        if s.still() && !s.builds_on() && !(min..=max).contains(&s.at(&Here::default())) {
            return Err(a.wrong(
                "out_of_range",
                key,
                format!(
                    "{key} goes from {} to {}.",
                    crate::json::number(min),
                    crate::json::number(max)
                ),
                "",
            ));
        }
        goals.push((key, t, s));
    }
    let ids = w.chosen(a)?;
    let count = ids.len();
    let mut fitted = vec![false; goals.len()];
    let mut outside = 0;
    place_of(&mut w.v, w.here.as_ref()).each(&ids, |n, kind, c| -> Res<()> {
        let here = Here { n, count, col: n, ..Here::default() };
        let late = match &delay {
            None => 0,
            Some(s) => {
                let v = s.at(&Here { key: "delay", ..here });
                if !v.is_finite() {
                    return Err(a.wrong("bad_value", "delay", "This sum has no answer.", ""));
                }
                rate.frames(v)
            }
        };
        let start = match &from {
            Some(t) => t.at(a, "from", rate, c, here)?,
            None => 0,
        } + late;
        let end = match &to {
            Some(t) => t.at(a, "to", rate, c, here)?,
            None => c.length,
        } + late;
        if end <= start {
            return Err(a.wrong(
                "bad_value",
                "to",
                format!("{} would arrive before it starts moving.", c.id),
                "to= has to be later than from=",
            ));
        }
        if end <= 0 || start >= c.length {
            outside += 1;
            // It fits all the same: another one of them may be there.
            for (i, (_, t, _)) in goals.iter().enumerate() {
                fitted[i] |= t.fits(c, kind);
            }
            return Ok(());
        }
        for (i, (key, t, s)) in goals.iter().enumerate() {
            if !t.fits(c, kind) {
                continue;
            }
            fitted[i] = true;
            let (min, max) = t.range();
            let old = t.get(c);
            let was = old.at(start as f64);
            let value = |t: f64| -> Res<f64> {
                let v = s.at(&Here { key, was, t, ..here });
                if v.is_finite() {
                    Ok(tidy(v.clamp(min, max)))
                } else {
                    Err(a.wrong("bad_value", key, "This sum has no answer.", ""))
                }
            };
            let mut keys: Vec<Key> =
                old.list().iter().filter(|k| k.at < start || k.at > end).copied().collect();
            if s.moves() {
                // Up to the start it stays as it was.
                let first = value(0.0)?;
                if (first - was).abs() > 1e-6 && start > 0 && keys.iter().any(|k| k.at < start) {
                    keys.push(Key {
                        at: start - 1,
                        value: tidy(old.at((start - 1) as f64)),
                        ease: Ease::Smooth,
                    });
                }
                let long = end - start;
                let step = step.max((long + MOST_KEYS - 1) / MOST_KEYS);
                let mut at = 0;
                loop {
                    let e = if at == 0 { Ease::Smooth } else { Ease::Steady };
                    keys.push(Key {
                        at: start + at,
                        value: value(at as f64 / long as f64)?,
                        ease: e,
                    });
                    if at == long {
                        break;
                    }
                    at = (at + step).min(long);
                }
            } else {
                let before = keys.iter().rev().find(|k| k.at < start);
                let next = old.list().iter().find(|k| k.at >= start);
                // Set in between two keyframes, the way up to here keeps its ease.
                let e = before.and(next).map_or(Ease::Smooth, |k| k.ease);
                keys.push(Key { at: start, value: tidy(was), ease: e });
                keys.push(Key { at: end, value: value(1.0)?, ease: ease.unwrap_or_default() });
            }
            t.set(c, Num::keys(keys).unwrap_or(old));
        }
        Ok(())
    })?;
    if let Some(i) = fitted.iter().position(|f| !f) {
        return Err(none_fits(a, goals[i].0));
    }
    if outside == count {
        return Err(a.wrong(
            "out_of_range",
            "from",
            "None of these clips is there in that time.",
            "from= and to= are times of the video, or start, middle, end, 25% of the clip.",
        ));
    }
    if outside > 0 {
        w.note(format!("{outside} of them are not there in that time and stayed as they were"));
    }
    if goals.iter().any(|(_, t, _)| matches!(t, Target::Prop(Prop::Speed))) {
        keep_inside(w, &ids);
    }
    Told::clips(ids)
}

// ----- effects -----

/// One of ours, by its id or its name.
fn effect_like(t: &str) -> Option<&'static EffectInfo> {
    let by_name = |t: &str| table::EFFECTS.iter().find(|e| e.name.eq_ignore_ascii_case(t));
    table::effect(t.trim()).or_else(|| by_name(t.trim()))
}

fn effect_named(a: &Args, t: &str) -> Res<&'static EffectInfo> {
    if let Some(e) = effect_like(t) {
        return Ok(e);
    }
    let ids = table::EFFECTS.iter().map(|e| e.id);
    let mut e = a.wrong(
        "bad_value",
        "kind",
        format!("There is no effect `{t}`."),
        format!("There are: {}.", ids.clone().collect::<Vec<_>>().join(", ")),
    );
    e.did_you_mean = crate::args::near(t, ids);
    Err(e)
}

/// The numbers of an effect as they were written, each one checked.
fn knobs<'a>(a: &'a Args, e: &'static EffectInfo) -> Res<Vec<Set<'a>>> {
    a.rest().map(|(key, raw)| knob(a, e, key, raw)).collect()
}

/// A number of an effect: the word that was used, the knob, the sum.
type Set<'a> = (&'a str, Knob, Sum);

fn knob<'a>(a: &Args, e: &'static EffectInfo, key: &'a str, raw: &Raw) -> Res<Set<'a>> {
    // `effect_set glow glow=0.4` means its first number.
    let name = if key == e.id { e.knobs[0].name } else { key };
    let Some(k) = e.knobs.iter().find(|k| k.name == name) else {
        let all: Vec<&str> = e.knobs.iter().map(|k| k.name).collect();
        let mut x = a.wrong(
            "unknown_setting",
            key,
            format!("{} has no `{key}`.", e.name),
            format!("It has: {}.", all.join(", ")),
        );
        x.did_you_mean = crate::args::near(key, all);
        return Err(x);
    };
    let s = Sum::read(&raw.text(), Unit::Plain).map_err(|e| a.wrong("bad_value", key, e, ""))?;
    if s.still() && !s.builds_on() && !(k.min..=k.max).contains(&s.at(&Here::default())) {
        return Err(a.wrong(
            "out_of_range",
            key,
            format!(
                "{key} goes from {} to {}.",
                crate::json::number(k.min),
                crate::json::number(k.max)
            ),
            k.about,
        ));
    }
    Ok((key, *k, s))
}

fn knob_value(a: &Args, key: &str, k: &Knob, s: &Sum, here: Here<'_>) -> Res<f64> {
    let v = s.at(&Here { key, ..here });
    if v.is_finite() {
        Ok(tidy(v.clamp(k.min, k.max)))
    } else {
        Err(a.wrong("bad_value", key, "This sum has no answer.", ""))
    }
}

fn may_have(c: &Clip, kind: Kind) -> bool {
    c.takes(kind) & (on::PICTURE | on::TEXT | on::LAYER) != 0
}

pub fn effect_add(w: &mut Work<'_>, a: &Args) -> Out {
    let e = effect_named(a, &a.need("kind")?)?;
    let set = knobs(a, e)?;
    let ids = w.chosen(a)?;
    let count = ids.len();
    let (mut on, mut had) = (0, 0);
    place_of(&mut w.v, w.here.as_ref()).each(&ids, |n, kind, c| -> Res<()> {
        if !may_have(c, kind) {
            return Ok(());
        }
        on += 1;
        had += usize::from(c.effect(e.id).is_some());
        let q = c.effect_mut(e.id);
        q.off = false;
        if q.nums.is_empty() {
            // Written down, so it stays the same if the usual ever changes.
            for k in e.knobs {
                q.set(k.name, Num::Still(k.usual));
            }
        }
        for (key, k, s) in &set {
            let was = q.value(k.name, 0.0);
            let v = knob_value(a, key, k, s, Here { n, count, col: n, was, ..Here::default() })?;
            q.set(k.name, Num::Still(v));
        }
        Ok(())
    })?;
    if on == 0 {
        return Err(a.wrong(
            "does_not_fit",
            "kind",
            "Sounds and subtitles take no picture effects.",
            "",
        ));
    }
    if on < count {
        w.note(format!("{} sounds or subtitles stayed as they were", count - on));
    }
    if had > 0 {
        w.note(format!("{had} had {} already; it got these numbers", e.name));
    }
    let text = format!("{} on {on} {}", e.name, if on == 1 { "clip" } else { "clips" });
    Ok(Told { did: Some(e.name), ..Told::both(ids, text)? })
}

pub fn effect_set(w: &mut Work<'_>, a: &Args) -> Out {
    let e = effect_named(a, &a.need("kind")?)?;
    let set = knobs(a, e)?;
    let off = a.switch("off")?;
    let place = a.count("to", 100)?;
    let when = When::read(w, a, "at")?;
    let ease = ease(a)?.unwrap_or_default();
    if set.is_empty() && off.is_none() && place.is_none() {
        let all: Vec<&str> = e.knobs.iter().map(|k| k.name).collect();
        return Err(a.wrong(
            "missing",
            "",
            "Say what to change.",
            format!("{}, off=true or to=1", all.join(", ")),
        ));
    }
    if when.is_some() && set.is_empty() {
        return Err(a.wrong(
            "bad_value",
            "at",
            "at= sets numbers as keyframes, and there is none.",
            "",
        ));
    }
    let ids = w.chosen(a)?;
    let (rate, count) = (w.v.rate, ids.len());
    let mut has = 0;
    place_of(&mut w.v, w.here.as_ref()).each(&ids, |n, _, c| -> Res<()> {
        let here = Here { n, count, col: n, ..Here::default() };
        let at = match &when {
            Some(t) => Some(t.at(a, "at", rate, c, here)?),
            None => None,
        };
        let length = c.length;
        let Some(i) = c.effects.iter().position(|q| &*q.kind == e.id) else { return Ok(()) };
        has += 1;
        let q = &mut c.effects[i];
        if let Some(v) = off {
            q.off = v;
        }
        for (key, k, s) in &set {
            let was = q.value(k.name, at.unwrap_or(0) as f64);
            let v = knob_value(a, key, k, s, Here { was, ..here })?;
            let new = match at {
                Some(at) => {
                    if !(0..=length).contains(&at) {
                        return Err(a.wrong(
                            "out_of_range",
                            "at",
                            "The clip is not there at that time.",
                            "at= is a time of the video, or start, middle, end, 25%.",
                        ));
                    }
                    let old = q.num(k.name).cloned().unwrap_or(Num::Still(k.usual));
                    put(&old, [Key { at, value: v, ease }])
                }
                None => Num::Still(v),
            };
            q.set(k.name, new);
        }
        if let Some(to) = place {
            let q: Effect = c.effects.remove(i);
            let to = (to - 1).min(c.effects.len());
            c.effects.insert(to, q);
        }
        Ok(())
    })?;
    if has == 0 {
        return Err(a.wrong(
            "not_found",
            "kind",
            format!("None of these has {}.", e.name),
            format!("effect_add kind={} puts it on", e.id),
        ));
    }
    let text = format!("Changed {} on {has} {}", e.name, if has == 1 { "clip" } else { "clips" });
    Ok(Told { did: Some(e.name), ..Told::both(ids, text)? })
}

pub fn effect_remove(w: &mut Work<'_>, a: &Args) -> Out {
    let kind = match a.text("kind") {
        None => None,
        Some(t) if t.trim().eq_ignore_ascii_case("all") => None,
        Some(t) => Some(match effect_named(a, &t) {
            Ok(e) => e.id.to_string(),
            // One written in code goes by its own name.
            Err(e) => {
                let own = format!("own:{}", t.trim().trim_start_matches("own:"));
                let there = w.place().clips().any(|(_, c)| c.effect(&own).is_some());
                if !there {
                    return Err(e);
                }
                own
            }
        }),
    };
    let ids = w.chosen(a)?;
    let mut gone = 0;
    w.place_mut().each(&ids, |_, _, c| -> Res<()> {
        let n = c.effects.len();
        c.effects.retain(|q| kind.as_ref().is_some_and(|k| **k != *q.kind));
        gone += n - c.effects.len();
        Ok(())
    })?;
    if gone == 0 {
        return Err(a.wrong(
            "not_found",
            "kind",
            "There is no such effect on them.",
            "video_read shows what is there.",
        ));
    }
    Told::both(ids, format!("Removed {gone} {}", if gone == 1 { "effect" } else { "effects" }))
}

pub fn layer_add(w: &mut Work<'_>, a: &Args) -> Out {
    // The word may be an effect as well: `layer_add vignette`.
    let word = a.text("look").filter(|t| table::by_name(table::LOOKS, t).is_none());
    let effect = word.and_then(|t| effect_like(&t));
    let look = match effect {
        Some(_) => None,
        None => a.named("look", table::LOOKS)?.filter(|l| *l != "none"),
    };
    // Then its own numbers are meant: `layer_add grain amount=0.6`.
    let own: Vec<&str> = effect.iter().flat_map(|e| e.knobs).map(|k| k.name).collect();
    let mine = effect.iter().flat_map(|e| a.rest().map(move |(k, raw)| (e, k, raw)));
    let mine = mine.filter(|(_, k, _)| own.contains(k)).map(|(e, k, raw)| knob(a, e, k, raw));
    let mine = mine.collect::<Res<Vec<_>>>()?;
    let set = Settings::read(w, a, &own)?;
    if look.is_none() && effect.is_none() && set.is_empty() {
        return Err(a.wrong(
            "missing",
            "look",
            "Say what the layer does.",
            "look=ember, glow=0.3, light=-0.5",
        ));
    }
    let layer = w.layer(a, "track")?;
    if let Some(l) = layer {
        if l.kind != Kind::Overlay {
            return Err(a.wrong(
                "does_not_fit",
                "track",
                "Only overlays can be effect layers.",
                "track=\"overlay 2\", or leave it out",
            ));
        }
        w.need(a, "track", l)?;
    }
    let end = w.place().end();
    let at = match a.text("at") {
        Some(t) => w.moment(a, "at", &t, 0)?.0.max(0),
        None => 0,
    };
    let length = match a.text("length") {
        Some(t) => match t.trim().strip_prefix("to:") {
            Some(to) => until_when(w, a, to, Kind::Overlay, at)? - at,
            None => w.frames(a, "length")?.unwrap_or(0),
        },
        None if end > at => end - at,
        None => w.v.rate.frames(4.0),
    };
    if length < 1 {
        return Err(a.wrong("bad_value", "length", "length has to be longer than nothing.", ""));
    }
    let wish = a.text("id");
    let name = look.or(effect.map(|e| e.id)).unwrap_or("layer");
    let id = w.new_id(a, wish.as_deref(), name)?;
    let mut c = Clip::new(Arc::clone(&id), What::Layer, at, length);
    if let Some(l) = look {
        c.set_say(table::Say::Look, l);
    }
    if let Some(e) = effect {
        let q = c.effect_mut(e.id);
        e.knobs.iter().for_each(|k| q.set(k.name, Num::Still(k.usual)));
        for (key, k, s) in &mine {
            q.set(k.name, Num::Still(knob_value(a, key, k, s, Here::default())?));
        }
    }
    let mut fitted = vec![false; set.len()];
    set.apply(a, &mut c, Kind::Overlay, Here::default(), &mut fitted)?;
    set.check(a, &fitted, "effect layers")?;
    set.keys(a, &mut c, Kind::Overlay, Here::default())?;
    c.fade_in = w.frames(a, "fade_in")?.unwrap_or(0).clamp(0, length);
    c.fade_out = w.frames(a, "fade_out")?.unwrap_or(0).clamp(0, length);
    super::clips::lay(w, a, Kind::Overlay, layer.and_then(|l| l.one), vec![c])?;
    Told::clips(vec![id])
}
