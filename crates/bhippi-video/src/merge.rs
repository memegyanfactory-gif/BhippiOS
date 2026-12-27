//! Three versions of a video become one. This is how one person's step is
//! taken back while others have gone on working, and how a file that was
//! edited as text joins what happened in the pane meanwhile.
//!
//! `mine` was made from `base`, and so was `theirs`. What differs between
//! `base` and `mine` is done to `theirs`, value by value: what somebody else
//! has changed since stays as they left it. Something new never covers what
//! is there; it gets another layer.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use crate::doc::{
    Clip, Comp, DEEPEST, Effect, Extra, Head, Id, Marker, Note, Place, Source, Tie, Track, TrackId,
    Transition, Video, What, tidy,
};
use crate::edit::Ids;
use crate::table::Prop;
use crate::time::Rate;

/// A stretch of time that was put in (`by` above 0) or taken out at a moment
/// of one timeline. Everything after it moved. Counted in pictures of the
/// video that came out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shift {
    pub place: Option<Id>,
    pub at: i64,
    pub by: i64,
}

/// The same the other way round.
pub fn back(shifts: &[Shift]) -> Vec<Shift> {
    shifts.iter().rev().map(|s| Shift { by: -s.by, ..s.clone() }).collect()
}

/// The same shifts, counted in other pictures a second.
pub fn counted_in(shifts: &[Shift], from: Rate, to: Rate) -> Vec<Shift> {
    let k = to.per_second() / from.per_second();
    let f = |f: i64| if from == to { f } else { (f as f64 * k).round() as i64 };
    shifts.iter().map(|s| Shift { at: f(s.at), by: f(s.by), ..s.clone() }).collect()
}

/// Where a moment is after these shifts.
fn moved(shifts: &[Shift], here: Option<&Id>, t: i64) -> i64 {
    shifts.iter().filter(|s| s.place.as_ref() == here).fold(t, |t, s| {
        if s.by >= 0 {
            if t >= s.at { t + s.by } else { t }
        } else if t >= s.at - s.by {
            t + s.by
        } else {
            t.min(s.at)
        }
    })
}

/// Mine where I changed it and nobody else did.
fn pick<T: PartialEq + Clone>(b: &T, m: &T, t: &T) -> T {
    if m != b && t == b { m.clone() } else { t.clone() }
}

/// The order of a list. `stay`: what I took away is not taken away here.
fn order<K: Eq + Hash + Clone>(b: &[K], m: &[K], t: &[K], stay: bool) -> Vec<K> {
    if b == m {
        return t.to_vec();
    }
    if t == b && !stay {
        return m.to_vec();
    }
    let set = |l: &[K]| -> HashSet<K> { l.iter().cloned().collect() };
    let (in_b, in_m, in_t) = (set(b), set(m), set(t));
    let mut out: Vec<K> =
        t.iter().filter(|k| stay || !in_b.contains(k) || in_m.contains(k)).cloned().collect();
    let all = |k: &K| in_b.contains(k) && in_m.contains(k) && in_t.contains(k);
    let common = |l: &[K]| -> Vec<K> { l.iter().filter(|k| all(k)).cloned().collect() };
    let (x, y) = (common(b), common(m));
    if x != y && x == common(t) {
        let mut next = y.into_iter();
        for k in &mut out {
            if all(k)
                && let Some(n) = next.next()
            {
                *k = n;
            }
        }
    }
    for (i, k) in m.iter().enumerate() {
        if in_b.contains(k) || in_t.contains(k) {
            continue;
        }
        let before = m[..i].iter().rev().find_map(|p| out.iter().position(|o| o == p));
        out.insert(before.map_or(0, |i| i + 1), k.clone());
    }
    out
}

fn extras(b: &Extra, m: &Extra, t: &Extra) -> Extra {
    if b == m {
        return t.clone();
    }
    let keys = |e: &Extra| -> Vec<String> { e.iter().map(|(k, _)| k.clone()).collect() };
    let of = |e: &Extra, k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    order(&keys(b), &keys(m), &keys(t), false)
        .into_iter()
        .filter_map(|k| {
            let v = pick(&of(b, &k), &of(m, &k), &of(t, &k))?;
            Some((k, v))
        })
        .collect()
}

// ----- one clip -----

fn effects(b: &[Effect], m: &[Effect], t: &[Effect]) -> Vec<Effect> {
    if b == m {
        return t.to_vec();
    }
    let keys = |l: &[Effect]| -> Vec<Id> { l.iter().map(|e| Arc::clone(&e.kind)).collect() };
    let of = |l: &[Effect], k: &Id| l.iter().find(|e| e.kind == *k).cloned();
    let list = order(&keys(b), &keys(m), &keys(t), false);
    list.into_iter()
        .filter_map(|k| {
            let (b, m, t) = (of(b, &k), of(m, &k), of(t, &k));
            let (Some(b), Some(m), Some(t)) = (&b, &m, &t) else { return t.or(m) };
            let mut out = t.clone();
            out.off = pick(&b.off, &m.off, &t.off);
            out.extra = extras(&b.extra, &m.extra, &t.extra);
            for (name, v) in &m.nums {
                if b.num(name) != Some(v) && b.num(name) == t.num(name) {
                    out.set(name, v.clone());
                }
            }
            Some(out)
        })
        .collect()
}

/// `moved` says where a moment of `theirs` is after the time I put in or took
/// out. `followed`: the clip's length only followed the length of its comp,
/// for me and for the others.
fn clip(b: &Clip, m: &Clip, t: &Clip, followed: bool, moved: impl Fn(i64) -> i64) -> Clip {
    let mut c = t.clone();
    c.what = pick(&b.what, &m.what, &t.what);
    if followed || (m.length == b.length && m.from == b.from) {
        c.at = if t.at == b.at { m.at } else { moved(t.at) };
    } else if (t.at, t.length, t.from) == (b.at, b.length, b.from) {
        (c.at, c.length, c.from) = (m.at, m.length, m.from);
    } else if (t.length, t.from) == (m.length, m.from) {
        c.at = moved(t.at);
    } else {
        // Both changed its edges: both changes count, and what is seen at
        // each moment stays in step.
        c.at = (t.at + m.at - b.at).max(0);
        c.length = (t.length + m.length - b.length).max(1);
        c.from = tidy(t.from + m.from - b.from).max(0.0);
    }
    c.reverse = pick(&b.reverse, &m.reverse, &t.reverse);
    c.fade_in = pick(&b.fade_in, &m.fade_in, &t.fade_in).min(c.length);
    c.fade_out = pick(&b.fade_out, &m.fade_out, &t.fade_out).min(c.length);
    if b.nums != m.nums {
        let all: Vec<_> = b.nums.iter().chain(&m.nums).map(|(p, _)| *p).collect();
        for p in all {
            if b.num(p) == m.num(p) || t.num(p) != b.num(p) {
                continue;
            }
            match m.num(p) {
                Some(v) => c.set(p, v.clone()),
                None => c.nums.retain(|(q, _)| *q != p),
            }
        }
    }
    if b.says != m.says {
        let all: Vec<_> = b.says.iter().chain(&m.says).map(|(s, _)| *s).collect();
        for s in all {
            if b.say(s) == m.say(s) || t.say(s) != b.say(s) {
                continue;
            }
            match m.say(s) {
                Some(v) => c.set_say(s, v),
                None => c.says.retain(|(q, _)| *q != s),
            }
        }
    }
    c.effects = effects(&b.effects, &m.effects, &t.effects);
    c.words = pick(&b.words, &m.words, &t.words);
    c.link = pick(&b.link, &m.link, &t.link);
    c.tied = pick(&b.tied, &m.tied, &t.tied);
    c.extra = extras(&b.extra, &m.extra, &t.extra);
    c
}

// ----- layers, cuts, markers, notes of one timeline -----

fn head(b: &Head, m: &Head, t: &Head) -> Head {
    Head {
        name: pick(&b.name, &m.name, &t.name),
        hidden: pick(&b.hidden, &m.hidden, &t.hidden),
        muted: pick(&b.muted, &m.muted, &t.muted),
        solo: pick(&b.solo, &m.solo, &t.solo),
        locked: pick(&b.locked, &m.locked, &t.locked),
        keep: pick(&b.keep, &m.keep, &t.keep),
        volume: pick(&b.volume, &m.volume, &t.volume),
        duck: pick(&b.duck, &m.duck, &t.duck),
        extra: extras(&b.extra, &m.extra, &t.extra),
    }
}

/// The layers, still with the clips `out` has on them.
fn layers(b: &Place, m: &Place, out: &mut Place) {
    let same = b.tracks.len() == m.tracks.len()
        && b.tracks.iter().zip(&m.tracks).all(|(b, m)| b.id == m.id && b.head == m.head);
    if same {
        return;
    }
    let ids = |p: &Place| -> Vec<TrackId> { p.tracks.iter().map(|t| t.id).collect() };
    let map = |p: &Place| -> HashMap<TrackId, Arc<Track>> {
        p.tracks.iter().map(|t| (t.id, Arc::clone(t))).collect()
    };
    let (in_b, in_m) = (map(b), map(m));
    let mut mine = map(out);
    let list = order(&ids(b), &ids(m), &ids(out), true);
    out.tracks = list
        .into_iter()
        .map(|id| match (mine.remove(&id), in_b.get(&id), in_m.get(&id)) {
            (Some(mut t), Some(b), Some(m)) => {
                if b.head != m.head {
                    let h = head(&b.head, &m.head, &t.head);
                    if h != t.head {
                        Arc::make_mut(&mut t).head = h;
                    }
                }
                t
            }
            // I made this layer: it goes when nothing is left on it.
            (Some(mut t), Some(b), None) => {
                if t.head.keep && t.head == b.head {
                    Arc::make_mut(&mut t).head.keep = false;
                }
                t
            }
            (Some(t), ..) => t,
            (None, _, m) => {
                let mut t = Track::new(id);
                t.head = m.map(|m| m.head.clone()).unwrap_or_default();
                Arc::new(t)
            }
        })
        .collect();
    // Numbers have no holes.
    for kind in crate::doc::Kind::ALL {
        for no in 1..out.top(kind) {
            let id = TrackId { kind, no };
            if out.track(id).is_some() {
                continue;
            }
            let by = |no: u32| out.tracks.iter().position(|t| t.id == TrackId { kind, no });
            let at = match (kind.is_sound(), by(no.wrapping_sub(1))) {
                (true, Some(i)) => i + 1,
                (false, Some(i)) => i,
                (sound, None) => by(no + 1).map_or(0, |i| if sound { i } else { i + 1 }),
            };
            out.tracks.insert(at, Arc::new(Track::new(id)));
        }
    }
}

fn cuts(b: &Place, m: &Place, out: &mut Place) {
    let none: &[Transition] = &[];
    for t in &mut out.tracks {
        let (x, y) = (b.track(t.id), m.track(t.id));
        if x.zip(y).is_some_and(|(x, y)| Arc::ptr_eq(x, y)) {
            continue;
        }
        let x = x.map_or(none, |t| &t.transitions[..]);
        let y = y.map_or(none, |t| &t.transitions[..]);
        if x == y {
            continue;
        }
        let ids = |l: &[Transition]| -> Vec<Id> { l.iter().map(|x| Arc::clone(&x.id)).collect() };
        let of = |l: &[Transition], k: &Id| l.iter().find(|x| x.id == *k).cloned();
        let t = Arc::make_mut(t);
        let list = order(&ids(x), &ids(y), &ids(&t.transitions), false);
        t.transitions = list
            .into_iter()
            .filter_map(|k| {
                let (b, m, t) = (of(x, &k), of(y, &k), of(&t.transitions, &k));
                let (Some(b), Some(m), Some(t)) = (&b, &m, &t) else { return t.or(m) };
                Some(Transition {
                    id: k,
                    between: pick(&b.between, &m.between, &t.between),
                    kind: pick(&b.kind, &m.kind, &t.kind),
                    length: pick(&b.length, &m.length, &t.length),
                    extra: extras(&b.extra, &m.extra, &t.extra),
                })
            })
            .collect();
    }
}

fn markers(b: &[Marker], m: &[Marker], out: &mut Vec<Marker>, moved: impl Fn(i64) -> i64) {
    let ids = |l: &[Marker]| -> Vec<Id> { l.iter().map(|x| Arc::clone(&x.id)).collect() };
    let of = |l: &[Marker], k: &Id| l.iter().find(|x| x.id == *k).cloned();
    let sorted = m.is_sorted_by_key(|m| m.at) && out.is_sorted_by_key(|m| m.at);
    let list = order(&ids(b), &ids(m), &ids(out), false);
    *out = list
        .into_iter()
        .filter_map(|k| {
            let (b, m, t) = (of(b, &k), of(m, &k), of(out, &k));
            match (b, m, t) {
                (Some(b), Some(m), Some(t)) => Some(Marker {
                    id: k,
                    at: if t.at == b.at { m.at } else { moved(t.at) },
                    name: pick(&b.name, &m.name, &t.name),
                    colour: pick(&b.colour, &m.colour, &t.colour),
                    extra: extras(&b.extra, &m.extra, &t.extra),
                }),
                (None, _, Some(t)) => Some(Marker { at: moved(t.at), ..t }),
                (_, m, t) => t.or(m),
            }
        })
        .collect();
    if sorted {
        out.sort_by_key(|m| m.at);
    }
}

fn notes(b: &[Arc<Note>], m: &[Arc<Note>], out: &mut Vec<Arc<Note>>, moved: impl Fn(i64) -> i64) {
    let ids = |l: &[Arc<Note>]| -> Vec<Id> { l.iter().map(|x| Arc::clone(&x.id)).collect() };
    let of = |l: &[Arc<Note>], k: &Id| l.iter().find(|x| x.id == *k).cloned();
    // One on a clip counts from the clip's start and does not move by itself.
    let there = |t: &Note| if t.clip.is_none() { moved(t.at) } else { t.at };
    let list = order(&ids(b), &ids(m), &ids(out), false);
    *out = list
        .into_iter()
        .filter_map(|k| {
            let (b, m, t) = (of(b, &k), of(m, &k), of(out, &k));
            match (b, m, t) {
                (Some(b), Some(m), Some(t)) => {
                    let new = Note {
                        id: k,
                        clip: pick(&b.clip, &m.clip, &t.clip),
                        at: if t.at == b.at { m.at } else { there(&t) },
                        by: pick(&b.by, &m.by, &t.by),
                        say: pick(&b.say, &m.say, &t.say),
                        done: pick(&b.done, &m.done, &t.done),
                        answer: pick(&b.answer, &m.answer, &t.answer),
                        marks: pick(&b.marks, &m.marks, &t.marks),
                        extra: extras(&b.extra, &m.extra, &t.extra),
                    };
                    Some(if new == *t { t } else { Arc::new(new) })
                }
                (None, _, Some(t)) => {
                    let at = there(&t);
                    Some(if at == t.at { t } else { Arc::new(Note { at, ..(*t).clone() }) })
                }
                (_, m, t) => t.or(m),
            }
        })
        .collect();
}

// ----- the whole video -----

/// On which timeline, and on which layer.
pub(crate) type Where = (Option<Id>, TrackId);

/// A clip that is on its way to its place.
struct Going {
    to: Where,
    clip: Clip,
    /// It was on that layer before, from here to there.
    was: Option<(i64, i64)>,
}

/// The clips of `a` that may differ in `b`.
pub(crate) fn changed(a: &Video, b: &Video) -> HashMap<Id, (Where, Arc<Clip>)> {
    let mut out = HashMap::new();
    for (k, p) in a.places() {
        let q = b.place(k.map(|k| &**k));
        for (i, t) in p.tracks.iter().enumerate() {
            let u =
                q.and_then(|q| q.tracks.get(i).filter(|u| u.id == t.id).or_else(|| q.track(t.id)));
            if u.is_some_and(|u| Arc::ptr_eq(u, t)) {
                continue;
            }
            let l = &t.clips[..];
            let r = u.map_or(&[][..], |u| &u.clips[..]);
            let first = l.iter().zip(r).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
            let (l, r) = (&l[first..], &r[first..]);
            let last = l.iter().rev().zip(r.iter().rev());
            let last = last.take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
            for c in &l[..l.len() - last] {
                out.insert(Arc::clone(&c.id), ((k.cloned(), t.id), Arc::clone(c)));
            }
        }
    }
    out
}

/// The clips that are different in two videos, or only in one of them.
pub fn different(a: &Video, b: &Video) -> Vec<Id> {
    let (x, y) = (changed(a, b), changed(b, a));
    let mut out: Vec<(i64, Id)> = Vec::new();
    for (k, (at, c)) in x.iter().chain(&y) {
        let same = x
            .get(k)
            .zip(y.get(k))
            .is_some_and(|((l, a), (m, b))| l == m && (Arc::ptr_eq(a, b) || a == b));
        let once = y.contains_key(k) && x.get(k).is_some_and(|(l, o)| l == at && Arc::ptr_eq(o, c));
        if !same && !once {
            out.push((c.at, Arc::clone(k)));
        }
    }
    out.sort();
    out.dedup();
    out.into_iter().map(|(_, k)| k).collect()
}

/// Lets a video that was read from a text use the same memory as another one
/// wherever nothing is different, so that comparing them stays quick.
pub fn share(new: &mut Video, old: &Video) {
    fn place(new: &mut Place, old: &Place) {
        for t in &mut new.tracks {
            let Some(o) = old.track(t.id) else { continue };
            if t == o {
                *t = Arc::clone(o);
                continue;
            }
            let mut j = 0;
            for c in &mut Arc::make_mut(t).clips {
                // Both are in the order of time; one that moved far is not worth looking for.
                let near = o.clips.iter().skip(j).take(8).position(|q| q.id == c.id);
                let Some(i) = near.map(|n| j + n) else { continue };
                if o.clips[i] == *c {
                    *c = Arc::clone(&o.clips[i]);
                }
                j = i + 1;
            }
        }
        for n in &mut new.notes {
            if let Some(o) = old.notes.iter().find(|o| o.id == n.id && *o == n) {
                *n = Arc::clone(o);
            }
        }
    }
    place(&mut new.main, &old.main);
    for c in &mut new.comps {
        let Some(o) = old.comp(&c.id) else { continue };
        if c == o {
            *c = Arc::clone(o);
        } else {
            place(&mut Arc::make_mut(c).place, &o.place);
        }
    }
    for s in &mut new.sources {
        if let Some(o) = old.source(&s.id).filter(|o| *o == s) {
            *s = Arc::clone(o);
        }
    }
}

/// Both sides may have given the same new name to different things. Mine get
/// another one, wherever they are mentioned. `next` is the first free number.
pub fn apart(base: &Video, mut mine: Video, theirs: &Video, next: u64) -> Video {
    type Names = HashMap<Id, Id>;
    let mut ids = Ids { next: next.max(mine.next).max(theirs.next) };
    let taken = |new: &mut Ids, id: &Id, free: &dyn Fn(&str) -> bool| -> Id {
        loop {
            let id = new.make(&crate::edit::base_of(id));
            if free(&id) {
                return id;
            }
        }
    };
    let clips = |v: &Video| -> HashMap<Id, Arc<Clip>> {
        v.places()
            .flat_map(|(_, p)| p.clips())
            .map(|(_, c)| (Arc::clone(&c.id), Arc::clone(c)))
            .collect()
    };
    let (mut c, mut s, mut k): (Names, Names, Names) = Default::default();
    let (old, new, now) = (clips(base), clips(&mine), clips(theirs));
    for (id, clip) in new.iter().filter(|(id, _)| !old.contains_key(*id)) {
        if now.get(id).is_some_and(|o| o != clip) {
            let free =
                |n: &str| !new.contains_key(n) && !now.contains_key(n) && !old.contains_key(n);
            c.insert(Arc::clone(id), taken(&mut ids, id, &free));
        }
    }
    for one in mine.sources.iter().filter(|x| base.source(&x.id).is_none()) {
        if theirs.source(&one.id).is_some_and(|o| o != one) {
            let free = |n: &str| {
                mine.source(n).is_none() && theirs.source(n).is_none() && base.source(n).is_none()
            };
            s.insert(Arc::clone(&one.id), taken(&mut ids, &one.id, &free));
        }
    }
    for one in mine.comps.iter().filter(|x| base.comp(&x.id).is_none()) {
        if theirs.comp(&one.id).is_some_and(|o| o != one) {
            let free = |n: &str| {
                mine.comp(n).is_none() && theirs.comp(n).is_none() && base.comp(n).is_none()
            };
            k.insert(Arc::clone(&one.id), taken(&mut ids, &one.id, &free));
        }
    }
    // Cuts, markers and notes: nobody but a tie mentions them.
    let small = |v: &Video| -> HashSet<Id> {
        let mut out = HashSet::new();
        for (_, p) in v.places() {
            out.extend(p.tracks.iter().flat_map(|t| &t.transitions).map(|x| Arc::clone(&x.id)));
            out.extend(p.markers.iter().map(|x| Arc::clone(&x.id)));
            out.extend(p.notes.iter().map(|x| Arc::clone(&x.id)));
        }
        out
    };
    let (old, now) = (small(base), small(theirs));
    let mut x: Names = small(&mine)
        .into_iter()
        .filter(|id| !old.contains(id) && now.contains(id))
        .map(|id| (id, Id::from("")))
        .collect();
    for (id, new) in &mut x {
        *new = taken(&mut ids, id, &|n| !old.contains(n) && !now.contains(n));
    }
    mine.next = ids.next;
    if c.is_empty() && s.is_empty() && k.is_empty() && x.is_empty() {
        return mine;
    }
    let swap = |names: &Names, id: &mut Id| {
        if let Some(n) = names.get(id) {
            *id = Arc::clone(n);
        }
    };
    let place = |p: &mut Place| {
        for t in &mut p.tracks {
            let t = Arc::make_mut(t);
            for one in &mut t.clips {
                let mut n = (**one).clone();
                swap(&c, &mut n.id);
                match &mut n.what {
                    What::Source(id) => swap(&s, id),
                    What::Comp(id) => swap(&k, id),
                    _ => {}
                }
                match &mut n.tied {
                    Some(
                        Tie::After { clip, .. } | Tie::With { clip, .. } | Tie::Word { clip, .. },
                    ) => swap(&c, clip),
                    Some(Tie::Marker { marker, .. }) => swap(&x, marker),
                    None => {}
                }
                if n != **one {
                    *one = Arc::new(n);
                }
            }
            for cut in &mut t.transitions {
                swap(&x, &mut cut.id);
                cut.between.iter_mut().for_each(|id| swap(&c, id));
            }
        }
        p.markers.iter_mut().for_each(|m| swap(&x, &mut m.id));
        for n in &mut p.notes {
            let n = Arc::make_mut(n);
            swap(&x, &mut n.id);
            if let Some(id) = &mut n.clip {
                swap(&c, id);
            }
        }
    };
    place(&mut mine.main);
    for one in &mut mine.comps {
        let one = Arc::make_mut(one);
        swap(&k, &mut one.id);
        place(&mut one.place);
    }
    for one in mine.sources.iter_mut().filter(|x| s.contains_key(&x.id)) {
        swap(&s, &mut Arc::make_mut(one).id);
    }
    mine
}

/// Every clip of a video with its place, or only the ones that are asked for.
fn found(v: &Video, which: &HashSet<Id>) -> HashMap<Id, (Where, Arc<Clip>)> {
    let mut out = HashMap::with_capacity(which.len());
    for (k, p) in v.places() {
        for (t, c) in p.clips() {
            if which.contains(&c.id) {
                out.insert(Arc::clone(&c.id), ((k.cloned(), t), Arc::clone(c)));
            }
        }
    }
    out
}

/// Moves videos along with the time that others have put in or taken out, so
/// that every moment is where it is now. What two videos share stays shared.
struct Along<'a> {
    shifts: &'a [Shift],
    tracks: HashMap<(Option<Id>, *const Track), Arc<Track>>,
    clips: HashMap<(Option<Id>, *const Clip), Arc<Clip>>,
}

impl Along<'_> {
    fn place(&mut self, here: Option<&Id>, p: &mut Place) {
        let shifts = self.shifts;
        let to = |at: i64| moved(shifts, here, at);
        for t in &mut p.tracks {
            if t.clips.iter().all(|c| to(c.at) == c.at) {
                continue;
            }
            let key = (here.cloned(), Arc::as_ptr(t));
            if let Some(new) = self.tracks.get(&key) {
                *t = Arc::clone(new);
                continue;
            }
            for c in &mut Arc::make_mut(t).clips {
                let at = to(c.at);
                if at == c.at {
                    continue;
                }
                let key = (here.cloned(), Arc::as_ptr(c));
                let new = || Arc::new(Clip { at, ..(**c).clone() });
                let new = Arc::clone(self.clips.entry(key).or_insert_with(new));
                *c = new;
            }
            self.tracks.insert(key, Arc::clone(t));
        }
        for m in &mut p.markers {
            m.at = to(m.at);
        }
        for n in &mut p.notes {
            if n.clip.is_none() && to(n.at) != n.at {
                Arc::make_mut(n).at = to(n.at);
            }
        }
    }

    fn video(&mut self, v: &Video) -> Video {
        let mut v = v.clone();
        self.place(None, &mut v.main);
        for c in &mut v.comps {
            if self.shifts.iter().any(|s| s.place.as_ref() == Some(&c.id)) {
                let c = Arc::make_mut(c);
                let id = Arc::clone(&c.id);
                self.place(Some(&id), &mut c.place);
            }
        }
        v
    }
}

fn at_rate(v: &Video, rate: Rate) -> Cow<'_, Video> {
    if v.rate == rate {
        return Cow::Borrowed(v);
    }
    let mut v = v.clone();
    v.retime(rate);
    Cow::Owned(v)
}

/// Time that was put in or taken out, counted in pictures of `counted`.
#[derive(Debug, Clone, Copy)]
pub struct Time<'a> {
    pub shifts: &'a [Shift],
    pub counted: Rate,
}

/// What I changed between `base` and `mine`, done to `theirs`. `ours` is the
/// time I put in or took out on the way: what others have added since moves
/// along with what is around it. `later` is the time they put in or took out:
/// what I bring back goes to where its moment is now.
pub fn merge(base: &Video, mine: &Video, theirs: &Video, ours: Time<'_>, later: Time<'_>) -> Video {
    let rate = if theirs.rate == base.rate { mine.rate } else { theirs.rate };
    let mut shifts = counted_in(ours.shifts, ours.counted, rate);
    let later = counted_in(later.shifts, later.counted, rate);
    let (mut b, mut m, t) = (at_rate(base, rate), at_rate(mine, rate), at_rate(theirs, rate));
    if !later.is_empty() {
        let mut along = Along { shifts: &later, tracks: HashMap::new(), clips: HashMap::new() };
        (b, m) = (Cow::Owned(along.video(&b)), Cow::Owned(along.video(&m)));
        for s in &mut shifts {
            s.at = moved(&later, s.place.as_ref(), s.at);
        }
    }
    let mut out = (*t).clone();
    out.next = b.next.max(m.next).max(t.next);
    out.name = pick(&b.name, &m.name, &t.name);
    out.size = pick(&b.size, &m.size, &t.size);
    out.background = pick(&b.background, &m.background, &t.background);
    out.subtitles = pick(&b.subtitles, &m.subtitles, &t.subtitles);
    out.subtitles_at = pick(&b.subtitles_at, &m.subtitles_at, &t.subtitles_at);
    out.loudness = pick(&b.loudness, &m.loudness, &t.loudness);
    out.extra = extras(&b.extra, &m.extra, &t.extra);
    out.sources = sources(&b.sources, &m.sources, &t.sources);
    out.comps = comps(&b, &m, &t);

    clips(&b, &m, &t, &mut out, &shifts);

    let keys: Vec<Option<Id>> = out.places().map(|(k, _)| k.cloned()).collect();
    for k in keys {
        let k = k.as_ref();
        let empty = Place::default();
        let of = |v: &Video| v.place(k.map(|k| &**k)).cloned();
        let (x, y) = (of(&b).unwrap_or_else(|| empty.clone()), of(&m).unwrap_or(empty));
        let Some(o) = place_mut(&mut out, k) else { continue };
        cuts(&x, &y, o);
        markers(&x.markers, &y.markers, &mut o.markers, |a| moved(&shifts, k, a));
        notes(&x.notes, &y.notes, &mut o.notes, |a| moved(&shifts, k, a));
    }
    finish(&b, &m, &t, &mut out);
    out
}

fn place_mut<'a>(v: &'a mut Video, here: Option<&Id>) -> Option<&'a mut Place> {
    crate::comps::place_mut(v, here.map(|k| &**k))
}

fn sources(b: &[Arc<Source>], m: &[Arc<Source>], t: &[Arc<Source>]) -> Vec<Arc<Source>> {
    let ids = |l: &[Arc<Source>]| -> Vec<Id> { l.iter().map(|s| Arc::clone(&s.id)).collect() };
    let map = |l: &[Arc<Source>]| -> HashMap<Id, Arc<Source>> {
        l.iter().map(|s| (Arc::clone(&s.id), Arc::clone(s))).collect()
    };
    let (kb, km, kt) = (ids(b), ids(m), ids(t));
    let (b, m, t) = (map(b), map(m), map(t));
    // One that I added stays for now: somebody may use it (see `finish`).
    order(&kb, &km, &kt, true)
        .into_iter()
        .filter_map(|k| {
            let (b, m, t) = (b.get(&k), m.get(&k), t.get(&k));
            let (Some(b), Some(m), Some(t)) = (b, m, t) else { return t.or(m).cloned() };
            if Arc::ptr_eq(b, m) || b == m {
                return Some(Arc::clone(t));
            }
            Some(Arc::new(Source {
                id: k,
                origin: pick(&b.origin, &m.origin, &t.origin),
                facts: pick(&b.facts, &m.facts, &t.facts),
                notes: pick(&b.notes, &m.notes, &t.notes),
                name: pick(&b.name, &m.name, &t.name),
                extra: extras(&b.extra, &m.extra, &t.extra),
            }))
        })
        .collect()
}

/// The comps with their layers, and with the clips they have in `theirs`.
fn comps(b: &Video, m: &Video, t: &Video) -> Vec<Arc<Comp>> {
    let ids = |v: &Video| -> Vec<Id> { v.comps.iter().map(|c| Arc::clone(&c.id)).collect() };
    order(&ids(b), &ids(m), &ids(t), true)
        .into_iter()
        .filter_map(|k| {
            let (b, m, t) = (b.comp(&k), m.comp(&k), t.comp(&k));
            match (b, m, t) {
                (Some(b), Some(m), Some(t)) if !Arc::ptr_eq(b, m) => {
                    let (name, extra) =
                        (pick(&b.name, &m.name, &t.name), extras(&b.extra, &m.extra, &t.extra));
                    if name == t.name && extra == t.extra {
                        return Some(Arc::clone(t));
                    }
                    Some(Arc::new(Comp { name, extra, ..(**t).clone() }))
                }
                (_, _, Some(t)) => Some(Arc::clone(t)),
                // One that I took apart or removed: an empty one, its clips come by themselves.
                (None, Some(m), None) => {
                    Some(Arc::new(Comp { place: Place::default(), ..(**m).clone() }))
                }
                _ => None,
            }
        })
        .collect()
}

/// Every clip that I added, removed or changed.
fn clips(b: &Video, m: &Video, t: &Video, out: &mut Video, shifts: &[Shift]) {
    let (old, new) = (changed(b, m), changed(m, b));
    let mut which: HashSet<Id> = old.keys().chain(new.keys()).cloned().collect();
    which.retain(|k| match (old.get(k), new.get(k)) {
        (Some((l0, a)), Some((l1, b))) => l0 != l1 || (!Arc::ptr_eq(a, b) && a != b),
        _ => true,
    });
    let there = found(t, &which);
    let mut ids = Ids { next: out.next };

    // Comps that were made by the step I take back. One that somebody else
    // has used since stays as it is.
    let fresh: Vec<&Arc<Comp>> =
        b.comps.iter().filter(|c| m.comp(&c.id).is_none() && t.comp(&c.id).is_some()).collect();
    let mut goes: HashSet<Id> = HashSet::new();
    for c in fresh {
        let shows = |q: &Clip| q.comp() == Some(&c.id);
        let shown = t.places().flat_map(|(_, p)| p.clips()).any(|(_, q)| {
            shows(q)
                && match (old.get(&q.id), new.get(&q.id)) {
                    (Some(_), None) => false,
                    (Some((_, o)), Some((_, n))) => !shows(o) || shows(n),
                    _ => true,
                }
        });
        if !shown {
            goes.insert(Arc::clone(&c.id));
        }
    }

    // What others have put into a comp that goes is laid out where it was
    // seen: on this timeline, so much later.
    let shown_at = |k: &Id| -> (Option<Id>, i64) {
        let show = |(_, c): &(TrackId, &Arc<Clip>)| c.comp() == Some(k);
        let mut all = t.places().filter_map(|(o, p)| Some((o, p.clips().find(show)?.1)));
        all.next().map_or((None, 0), |(o, c)| (o.cloned(), c.at - c.from.round() as i64))
    };
    let homes: HashMap<Id, (Option<Id>, i64)> = goes
        .iter()
        .map(|k| {
            let (mut place, mut by) = shown_at(k);
            for _ in 0..DEEPEST {
                let Some(o) = place.clone().filter(|o| goes.contains(o)) else { break };
                let up = shown_at(&o);
                (place, by) = (up.0, by + up.1);
            }
            (Arc::clone(k), (place.filter(|o| !goes.contains(o)), by))
        })
        .collect();

    let mut take: HashSet<Id> = HashSet::new();
    let mut going: Vec<Going> = Vec::new();
    // In the order of the timeline, so that the same always comes out.
    let mut list: Vec<&Id> = which.iter().collect();
    let start = |k: &Id| new.get(k).or(old.get(k)).map_or(0, |(_, c)| c.at);
    list.sort_by(|a, b| start(a).cmp(&start(b)).then_with(|| a.cmp(b)));
    for id in list {
        match (old.get(id), new.get(id), there.get(id)) {
            (None, Some((to, c)), None) => {
                going.push(Going { to: to.clone(), clip: (**c).clone(), was: None });
            }
            (Some(_), None, Some(_)) => {
                take.insert(Arc::clone(id));
            }
            (Some((l0, c0)), Some((l1, c1)), Some((l, now))) => {
                let here = l.0.as_ref();
                let all = |v: &Video, c: &Clip| shows_all(v, c).is_some_and(|(_, all)| all);
                let both = c0.length != c1.length && now.length != c0.length;
                let followed = both && all(b, c0) && all(m, c1);
                let mut c = clip(c0, c1, now, followed, |a| moved(shifts, here, a));
                let mut to = l.clone();
                if l.0 != l0.0 {
                    // Others have put it on another timeline: there it stays.
                    c.at = now.at;
                    if let Some((home, by)) = l.0.as_ref().and_then(|k| homes.get(k)) {
                        (to.0, c.at) = (home.clone(), (now.at + by).max(0));
                    }
                } else if l0.0 != l1.0 {
                    // Into a comp or out of one: times there count anew.
                    to = (l1.0.clone(), if l.1 == l0.1 { l1.1 } else { l.1 });
                    c.at = (c1.at + now.at - c0.at).max(0);
                    if l0.0.as_ref().is_some_and(|k| m.comp(k).is_none() && !goes.contains(k)) {
                        // Somebody else shows that comp too, so it keeps its clips.
                        c.id = ids.make(&crate::edit::base_of(&c.id));
                        c.link = None;
                        going.push(Going { to, clip: c, was: None });
                        continue;
                    }
                } else if l.1 == l0.1 {
                    to.1 = l1.1;
                }
                if to != *l || c != **now {
                    take.insert(Arc::clone(id));
                    let was = (to == *l).then(|| (now.at, now.end()));
                    going.push(Going { to, clip: c, was });
                }
            }
            _ => {}
        }
    }

    // What others have added since moves with the time around it, and leaves
    // a comp that goes.
    if !shifts.is_empty() || !goes.is_empty() {
        let known: HashSet<Id> = b
            .places()
            .chain(m.places())
            .flat_map(|(_, p)| p.clips())
            .map(|(_, c)| Arc::clone(&c.id))
            .collect();
        for (k, p) in t.places() {
            let home = k.and_then(|k| homes.get(k));
            if home.is_none() && !shifts.iter().any(|s| s.place.as_ref() == k) {
                continue;
            }
            for track in &p.tracks {
                // Out of a comp that goes comes all that I did not touch.
                let mine = if home.is_some() { &which } else { &known };
                for c in track.clips.iter().filter(|c| !mine.contains(&c.id)) {
                    let (to, at) = match home {
                        Some((o, by)) => ((o.clone(), track.id), (c.at + by).max(0)),
                        None if track.head.locked => continue,
                        None => ((k.cloned(), track.id), moved(shifts, k, c.at)),
                    };
                    if home.is_none() && at == c.at {
                        continue;
                    }
                    take.insert(Arc::clone(&c.id));
                    going.push(Going { to, clip: Clip { at, ..(**c).clone() }, was: None });
                }
            }
        }
    }

    // Layers first, then everything that moves leaves its place, then it comes back.
    let keys: Vec<Option<Id>> = out.places().map(|(k, _)| k.cloned()).collect();
    for k in keys {
        let key = k.as_deref();
        let empty = Place::default();
        let (x, y) = (b.place(key).unwrap_or(&empty), m.place(key).unwrap_or(&empty));
        let Some(o) = place_mut(out, k.as_ref()) else { continue };
        layers(x, y, o);
        if o.tracks.is_empty() {
            *o = Place::empty();
        }
        for t in &mut o.tracks {
            if t.clips.iter().any(|c| take.contains(&c.id)) {
                Arc::make_mut(t).clips.retain(|c| !take.contains(&c.id));
            }
        }
    }
    out.comps.retain(|c| !goes.contains(&c.id));
    for g in &going {
        needs(out, [m, b], &g.clip);
    }
    let rate = out.rate;
    let mut by_place: Vec<(Option<Id>, Vec<Going>)> = Vec::new();
    for mut g in going {
        if let Some(k) = g.clip.comp()
            && g.to.0.as_ref().is_some_and(|p| p == k || out.holds(k, p))
        {
            // It would contain itself by now.
            continue;
        }
        if out.place(g.to.0.as_deref()).is_none() {
            g.to.0 = None;
        }
        if let Some(all) = out.frames_of(&g.clip).filter(|_| g.clip.source().is_some()) {
            g.clip.fit(all);
        }
        match by_place.iter_mut().find(|(k, _)| *k == g.to.0) {
            Some((_, l)) => l.push(g),
            None => by_place.push((g.to.0.clone(), vec![g])),
        }
    }
    for (k, l) in by_place {
        if let Some(p) = place_mut(out, k.as_ref()) {
            settle_in(p, l, rate);
        }
    }
    out.next = ids.next;
}

/// Lays clips where they belong: in one go where nothing is in their way.
fn settle_in(p: &mut Place, mut l: Vec<Going>, rate: Rate) {
    l.sort_by_key(|g| g.clip.at);
    let mut rows: HashMap<TrackId, Vec<Going>> = HashMap::new();
    let mut order: Vec<TrackId> = Vec::new();
    for g in l {
        let id = g.to.1;
        rows.entry(id).or_insert_with(|| {
            order.push(id);
            Vec::new()
        });
        if let Some(r) = rows.get_mut(&id) {
            r.push(g);
        }
    }
    let mut late: Vec<Going> = Vec::new();
    for id in order {
        let row = rows.remove(&id).unwrap_or_default();
        let Some(t) = p.track_mut(id) else {
            late.extend(row);
            continue;
        };
        let there = std::mem::take(&mut t.clips);
        let mut all: Vec<Arc<Clip>> = Vec::with_capacity(there.len() + row.len());
        let mut there = there.into_iter().peekable();
        for g in row {
            while let Some(c) = there.next_if(|c| c.at <= g.clip.at) {
                all.push(c);
            }
            let free = all.last().is_none_or(|c| c.end() <= g.clip.at)
                && there.peek().is_none_or(|c| c.at >= g.clip.end());
            if free {
                all.push(Arc::new(g.clip));
            } else {
                late.push(g);
            }
        }
        all.extend(there);
        t.clips = all;
    }
    for mut g in late {
        let id = g.to.1;
        // One that was there and only grew takes the room there is.
        if let (Some((from, to)), Some(t)) = (g.was, p.track(id))
            && t.free(from, to, None)
        {
            let i = t.after(from);
            let lo = i.checked_sub(1).map_or(0, |i| t.clips[i].end());
            let hi = t.clips.get(i).map_or(i64::MAX, |c| c.at);
            let c = &mut g.clip;
            if c.at < lo && c.end() > lo {
                c.cut_head(lo - c.at, rate);
            }
            if c.end() > hi && c.at < hi {
                c.cut_tail(c.end() - hi);
            }
            if c.at >= lo && c.end() <= hi && c.length >= 1 {
                p.lay(id, Arc::new(g.clip));
                continue;
            }
        }
        p.add(id.kind, Some(id), Arc::new(g.clip));
    }
}

/// A clip comes back whose source or comp somebody has removed: they come too.
fn needs(out: &mut Video, from: [&Video; 2], c: &Clip) {
    match &c.what {
        What::Source(s) if out.source(s).is_none() => {
            if let Some(s) = from.iter().find_map(|v| v.source(s)) {
                out.sources.push(Arc::clone(s));
            }
        }
        What::Comp(k) if out.comp(k).is_none() => {
            let Some(comp) = from.iter().find_map(|v| v.comp(k)) else { return };
            let mut comp = (**comp).clone();
            let there: HashSet<Id> =
                out.places().flat_map(|(_, p)| p.clips()).map(|(_, c)| Arc::clone(&c.id)).collect();
            for t in &mut comp.place.tracks {
                if t.clips.iter().any(|c| there.contains(&c.id)) {
                    Arc::make_mut(t).clips.retain(|c| !there.contains(&c.id));
                }
            }
            let inner: Vec<Arc<Clip>> = comp.place.clips().map(|(_, c)| Arc::clone(c)).collect();
            out.comps.push(Arc::new(comp));
            for c in inner {
                needs(out, from, &c);
            }
        }
        _ => {}
    }
}

/// Does this clip show all of its comp, and how long is it?
fn shows_all(v: &Video, c: &Clip) -> Option<(i64, bool)> {
    let all = v.comp(c.comp()?)?.place.end();
    let plain = c.from == 0.0 && !c.reverse && c.num(Prop::Speed).is_none();
    Some((c.length, plain && c.length == all))
}

/// Clips that showed all of a comp still do when the comp got another length
/// from both sides.
fn follow(b: &Video, m: &Video, t: &Video, out: &mut Video) {
    let end = |v: &Video, k: &Id| v.comp(k).map(|c| c.place.end());
    for _ in 0..DEEPEST {
        let other = |c: &&Arc<Comp>| {
            let now = Some(c.place.end());
            now != end(t, &c.id) || now != end(m, &c.id)
        };
        let changed: HashSet<Id> =
            out.comps.iter().filter(other).map(|c| Arc::clone(&c.id)).collect();
        if changed.is_empty() {
            return;
        }
        let mut todo: Vec<(Option<Id>, Id, i64)> = Vec::new();
        for (k, p) in out.places() {
            for t0 in &p.tracks {
                for (i, c) in t0.clips.iter().enumerate() {
                    let Some(comp) = c.comp().filter(|k| changed.contains(*k)) else { continue };
                    let new = end(out, comp).unwrap_or(0);
                    if new == c.length || new == 0 {
                        continue;
                    }
                    let whole = |v: &Video| shows_all(v, v.clip(&c.id)?.1);
                    let (mine, theirs) = (whole(m), whole(t));
                    let by_me = mine.is_some_and(|(l, _)| l == c.length)
                        && (theirs.is_none()
                            || end(m, comp) != end(b, comp)
                            || mine.map(|x| x.0) != whole(b).map(|x| x.0));
                    let all = if by_me { mine } else { theirs };
                    if all.is_none_or(|(l, all)| !all || l != c.length) {
                        continue;
                    }
                    let length = match t0.clips.get(i + 1).map(|n| n.at) {
                        // Getting shorter would leave a hole before the next one.
                        Some(n) if new < c.length && n == c.end() => c.length,
                        Some(n) => new.min(n - c.at),
                        None => new,
                    };
                    if length != c.length {
                        todo.push((k.cloned(), Arc::clone(&c.id), length));
                    }
                }
            }
        }
        if todo.is_empty() {
            return;
        }
        let rate = out.rate;
        let mut places: Vec<Option<Id>> = todo.iter().map(|(k, ..)| k.clone()).collect();
        places.sort();
        places.dedup();
        for k in places {
            let Some(p) = place_mut(out, k.as_ref()) else { continue };
            let before = p.clone();
            for (_, id, length) in todo.iter().filter(|(q, ..)| *q == k) {
                if let Some(c) = p.clip_mut(id) {
                    c.length = *length;
                }
            }
            p.settle_merged(Some(&before), rate);
        }
    }
}

/// What every change ends with, and what nobody needs any more.
fn finish(b: &Video, m: &Video, t: &Video, out: &mut Video) {
    let rate = out.rate;
    out.main.settle_merged(Some(&t.main), rate);
    for c in &mut out.comps {
        let old = t.comp(&c.id);
        if old.is_none_or(|o| !Arc::ptr_eq(o, c)) {
            Arc::make_mut(c).place.settle_merged(old.map(|o| &o.place), rate);
        }
    }
    follow(b, m, t, out);
    let extra: Vec<Id> =
        b.sources.iter().filter(|s| m.source(&s.id).is_none()).map(|s| Arc::clone(&s.id)).collect();
    if !extra.is_empty() {
        let used: HashSet<Id> = out
            .places()
            .flat_map(|(_, p)| p.clips())
            .filter_map(|(_, c)| c.source().cloned())
            .collect();
        out.sources.retain(|s| !extra.contains(&s.id) || used.contains(&s.id));
    }
}
