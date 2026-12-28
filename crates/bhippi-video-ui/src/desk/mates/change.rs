//! What somebody has changed at a clip, for the small card at their pointer:
//! a number that runs from the old value to the new one, words that are
//! typed, another look.

use bhippi_video::doc::Num;
use bhippi_video::table::{EFFECTS, SAYS, by_name};
use bhippi_video::{Clip, Kind, Prop, Rate, Say, What};

use crate::settings::rows::{How, Numbers, Row, Sort, sort};

/// So many keyframes are looked at.
const KEYS: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// It was not there before.
    Born,
    Gone,
    /// It lies so many pictures further, or on another layer.
    Moved(i64),
    /// One of its ends was pulled: the last one, or the first.
    Pulled {
        last: bool,
    },
    /// The words it has now.
    Words(String),
    /// Something that has a name: its look, its style, its picture.
    Named {
        what: String,
        now: String,
    },
    Number(Number),
    /// Something nobody would see on the timeline.
    Other,
}

/// A number that was turned.
#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    pub name: &'static str,
    pub from: f64,
    pub to: f64,
    /// Both of them on their slider, from 0 to 1.
    pub parts: [f32; 2],
    pub how: How,
    /// The moment of the clip at which it is seen best.
    pub at: i64,
}

impl Number {
    /// How it is written on the way, from 0 to 1.
    pub fn write(&self, k: f32) -> String {
        self.how.write(self.from + (self.to - self.from) * f64::from(k))
    }

    pub fn part(&self, k: f32) -> f32 {
        self.parts[0] + (self.parts[1] - self.parts[0]) * k
    }
}

/// What is different at a clip that was there and is there still. None:
/// nothing is.
pub fn between(was: &Clip, now: &Clip, kind: Kind, moved: bool, rate: Rate) -> Option<Change> {
    if was == now && !moved {
        return None;
    }
    if (was.at, was.length) != (now.at, now.length) || moved {
        let still = was.length == now.length;
        return Some(if still {
            Change::Moved(now.at - was.at)
        } else {
            Change::Pulled { last: was.at == now.at || was.end() != now.end() }
        });
    }
    let words = |c: &Clip| c.text().map(str::to_string);
    if words(was) != words(now) {
        return Some(Change::Words(words(now).unwrap_or_default()));
    }
    let named = named(was, now);
    Some(named.or_else(|| number(was, now, kind, rate)).unwrap_or(Change::Other))
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    (first + letters.as_str()).replace('_', " ")
}

/// Something with a name is another one now.
fn named(was: &Clip, now: &Clip) -> Option<Change> {
    let said = |what: &str, now: &str| Change::Named { what: what.into(), now: now.into() };
    if was.what != now.what {
        return Some(match &now.what {
            What::Source(id) | What::Comp(id) => said("Shows", id),
            _ => Change::Other,
        });
    }
    // The words under a title are words, too.
    if was.say(Say::Sub) != now.say(Say::Sub) {
        return Some(Change::Words(now.say(Say::Sub).unwrap_or_default().into()));
    }
    let other = SAYS.iter().find(|s| was.say(s.say) != now.say(s.say));
    if let Some(info) = other {
        let value = now.say(info.say).unwrap_or("none");
        let value = by_name(info.one_of, value).map_or(value, |n| n.name);
        return Some(said(&capital(info.name), value));
    }
    let has = |c: &Clip, id: &str| c.effect(id).is_some_and(|e| !e.off);
    let effect = EFFECTS.iter().find(|e| has(was, e.id) && !has(now, e.id));
    if let Some(gone) = effect {
        return Some(said(gone.name, "off"));
    }
    (was.reverse != now.reverse).then(|| said("Backwards", if now.reverse { "on" } else { "off" }))
}

/// All numbers of a clip that can be turned, at one moment of it.
fn numbers(kind: Kind, clip: &Clip, at: i64, rate: Rate) -> Vec<Row> {
    let n = Numbers { clip, at, rate };
    let mut all = match sort(kind, clip) {
        Sort::Sound => vec![n.volume(), n.side()],
        Sort::Title => n.spot().into_iter().chain(n.letters()).chain([n.opacity()]).collect(),
        Sort::Subtitle => vec![n.opacity()],
        Sort::Layer => n.colour().into_iter().chain([n.opacity()]).collect(),
        Sort::Picture | Sort::Code => n.motion().into_iter().chain(n.colour()).collect(),
    };
    if matches!(clip.what, What::Source(_) | What::Comp(_)) {
        all.push(n.speed());
    }
    all.extend(n.fades(rate.frames(4.0)));
    all.extend(EFFECTS.iter().flat_map(|e| n.effect(e)));
    all
}

/// The moments at which something new was set, and then those at which one
/// sees what is the same all along.
fn moments(was: &Clip, now: &Clip) -> Vec<i64> {
    let last = (now.length - 1).max(0);
    let known = |p: &Prop| was.nums.iter().find(|(q, _)| q == p).map(|(_, n)| n);
    let other = now.nums.iter().filter(|(p, n)| known(p) != Some(n));
    let keys = other.flat_map(|(_, n)| match n {
        Num::Keys(keys) => keys.iter().map(|k| k.at.clamp(0, last)).collect(),
        Num::Still(_) => Vec::new(),
    });
    keys.take(KEYS).chain([last / 2, last, 0]).collect()
}

/// The number that has changed most, and the moment at which it did.
fn number(was: &Clip, now: &Clip, kind: Kind, rate: Rate) -> Option<Change> {
    let mut best: Option<(f32, Number)> = None;
    for at in moments(was, now) {
        let old = numbers(kind, was, at, rate);
        for row in numbers(kind, now, at, rate) {
            let known = old.iter().find(|o| o.what == row.what);
            // An effect that is new grows out of nothing.
            let from = known.map_or(row.ends[0].max(0.0), |o| o.now);
            if (from - row.now).abs() < 1e-9 {
                continue;
            }
            let parts = [row.part(from), row.part(row.now)];
            let far = (parts[1] - parts[0]).abs() + if known.is_none() { 1.0 } else { 0.0 };
            // The first moment wins when it is the same all along.
            if best.as_ref().is_none_or(|(most, _)| far > most + 1e-3) {
                let number = Number { name: row.label, from, to: row.now, parts, how: row.how, at };
                best = Some((far, number));
            }
        }
    }
    best.map(|(_, number)| Change::Number(number))
}
