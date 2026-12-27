//! Comps: a video inside the video (video plan §14.12). Many layers become
//! one clip on the timeline and can be opened again; picture and sound of the
//! whole stay exactly the same.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::doc::{
    Clip, Comp, Head, Id, Kind, Num, Place, Track, TrackId, Transition, Video, What, tidy,
};
use crate::edit::Ids;
use crate::table::Prop;

/// What putting clips into a comp made.
#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    pub comp: Id,
    /// The clip that stands where they were.
    pub clip: Id,
    pub name: String,
    pub count: usize,
}

/// What taking a comp apart brought back.
#[derive(Debug, Clone, PartialEq)]
pub struct Unpacked {
    pub clips: Vec<Id>,
    pub name: String,
    /// The comp's clip had effects or movement of its own; those are gone.
    pub lost: bool,
}

/// A name no other comp has, of at most 40 letters.
pub fn free_name(v: &Video, wish: &str) -> String {
    let clean = wish.replace('"', " ");
    let clean: String =
        clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    let base = if clean.trim().is_empty() { "Comp".to_string() } else { clean.trim().to_string() };
    let taken = |n: &str| v.comps.iter().any(|c| c.name.to_lowercase() == n.to_lowercase());
    let mut name = base.clone();
    let mut i = 2;
    while taken(&name) {
        name = format!("{base} {i}");
        i += 1;
    }
    name
}

/// A name for what somebody packs without saying one.
fn guess(v: &Video, chosen: &[(TrackId, Arc<Clip>)]) -> String {
    let only = |kinds: &[Kind]| chosen.iter().all(|(t, _)| kinds.contains(&t.kind));
    for (kinds, name) in [
        (&[Kind::Voice][..], "Voice"),
        (&[Kind::Music], "Music"),
        (&[Kind::Voice, Kind::Music, Kind::Effects], "Sounds"),
        (&[Kind::Titles], "Titles"),
        (&[Kind::Subtitles], "Subtitles"),
    ] {
        if only(kinds) {
            return name.into();
        }
    }
    let of = |kind: Kind| -> Vec<&Arc<Clip>> {
        chosen
            .iter()
            .filter(|(t, c)| t.kind == kind && c.what != What::Layer)
            .map(|(_, c)| c)
            .collect()
    };
    let (main, over) = (of(Kind::Picture), of(Kind::Overlay));
    match (&main[..], &over[..]) {
        ([one], _) => v.label(one),
        ([], [one]) => v.label(one),
        ([], []) if chosen.iter().all(|(_, c)| c.what == What::Layer) => "Effects".into(),
        ([], [_, ..]) => "Pictures".into(),
        _ => "Scene".into(),
    }
}

/// The usual layers for kinds that have none, each at its usual place.
fn fill_kinds(tracks: &mut Vec<Arc<Track>>) {
    for kind in Kind::ALL {
        if !tracks.iter().any(|t| t.id.kind == kind) {
            let at = tracks.iter().rposition(|t| t.id.kind < kind).map_or(0, |i| i + 1);
            tracks.insert(at, Arc::new(Track::new(TrackId::first(kind))));
        }
    }
}

/// Something from a layer like `own`, in a comp on a layer like `outer`: is
/// it still seen and heard as before?
fn goes_through(outer: &Head, own: &Head, seen: bool, heard: bool) -> bool {
    let sight = !seen || own.hidden || !outer.hidden;
    let quiet = own.muted || (!outer.muted && outer.volume.is_none() && outer.duck.is_none());
    sight && (!heard || quiet)
}

/// Is what lies on the one seen and heard as on the other?
fn does_the_same(a: &Head, b: &Head, seen: bool, heard: bool) -> bool {
    let loud = |h: &Head| (h.volume.unwrap_or(1.0), h.duck);
    (!seen || a.hidden == b.hidden)
        && (!heard || a.muted == b.muted && (a.muted || loud(a) == loud(b)))
}

/// What a layer does and what the layer of its comp does, on one layer.
fn both(outer: &Head, own: &Head) -> Head {
    Head {
        hidden: outer.hidden || own.hidden,
        muted: outer.muted || own.muted,
        volume: match (outer.volume, own.volume) {
            (Some(a), Some(b)) => Some(tidy(a * b)),
            (a, b) => a.or(b),
        },
        duck: own.duck.or(outer.duck),
        ..own.clone()
    }
}

/// From when to when something lies on a layer, in order.
type Spans = Vec<(i64, i64)>;

/// Is there a moment at which something of both is there?
fn meet(a: &[(i64, i64)], b: &[(i64, i64)]) -> bool {
    let (mut i, mut j) = (0, 0);
    while let (Some(p), Some(q)) = (a.get(i), b.get(j)) {
        if p.0 < q.1 && q.0 < p.1 {
            return true;
        }
        if p.1 <= q.1 { i += 1 } else { j += 1 }
    }
    false
}

/// Where the clip of a new comp goes.
enum Goes {
    /// On the layer with this number in the list.
    On(usize),
    /// On a new one, at this height.
    New(Kind, usize),
}

/// A layer for the comp, so that everything is seen and heard as before:
/// what lay over the chosen clips stays over them and what lay under them
/// under them, and no layer hides or quiets what it did not before.
fn way_for(
    v: &Video,
    place: &Place,
    chosen: &[(TrackId, Arc<Clip>)],
    mine: &HashSet<Id>,
    (from, to): (i64, i64),
) -> Goes {
    let tracks = &place.tracks;
    // The layers they are on now: which, and is something heard from it?
    let mut rows: Vec<(usize, bool)> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let mut on = chosen.iter().filter(|(o, _)| *o == t.id).peekable();
        if on.peek().is_some() {
            rows.push((i, on.any(|(_, c)| v.is_heard(c))));
        }
    }
    let was_on = |i: usize| rows.iter().any(|(r, _)| *r == i);
    let free = |i: usize| {
        let other = |c: &&Arc<Clip>| c.at < to && c.end() > from && !mine.contains(&c.id);
        !tracks[i].clips.iter().any(|c| other(&c))
    };
    let fits = |i: usize| {
        let h = &tracks[i].head;
        !h.locked
            && (was_on(i) || !h.hidden && !h.muted)
            && free(i)
            && rows.iter().all(|&(r, heard)| {
                let t = &tracks[r];
                r == i || goes_through(h, &t.head, !t.id.kind.is_sound(), heard)
            })
    };
    let kind_of = |i: usize| tracks[i].id.kind;
    let seen: Vec<usize> =
        rows.iter().map(|(i, _)| *i).filter(|i| !kind_of(*i).is_sound()).collect();
    let Some(&top) = seen.first() else {
        let first = rows.first().map_or(Kind::Effects, |(i, _)| kind_of(*i));
        let one = rows.iter().all(|(i, _)| kind_of(*i) == first);
        let kind = if one { first } else { Kind::Effects };
        let of_kind = (0..tracks.len()).filter(|&i| kind_of(i) == kind && fits(i));
        return match of_kind.min_by_key(|&i| (!was_on(i), tracks[i].id.no)) {
            Some(i) => Goes::On(i),
            None => Goes::New(kind, tracks.len()),
        };
    };

    let spans = |t: &Track, own: bool| -> Spans {
        if t.id.kind.is_sound() || t.head.hidden {
            return Vec::new();
        }
        let here = |c: &&Arc<Clip>| c.at < to && c.end() > from && mine.contains(&c.id) == own;
        t.clips.iter().filter(here).map(|c| (c.at, c.end())).collect()
    };
    let others: Vec<Spans> = tracks.iter().map(|t| spans(t, false)).collect();
    // It has to come after the layer before the first number, and not after the second.
    let between = |rows: &[usize]| {
        let (mut lo, mut hi) = (0, tracks.len());
        for &i in rows {
            let own = spans(&tracks[i], true);
            for (j, o) in others.iter().enumerate() {
                if j != i && !o.is_empty() && meet(&own, o) {
                    if j < i { lo = lo.max(j + 1) } else { hi = hi.min(j) }
                }
            }
        }
        (lo, hi)
    };
    let (mut lo, mut hi) = between(&seen);
    if lo > hi {
        // Something lies between them, and one layer cannot be on both
        // sides of it: the comp is where the highest of them was.
        lo = between(&[top]).0;
        hi = top + 1;
    }
    let main = tracks.iter().position(|t| t.id == TrackId::PICTURE).unwrap_or(tracks.len());
    let full = {
        let mut on = chosen.iter().filter(|(t, _)| *t == TrackId::PICTURE).map(|(_, c)| c);
        let mut end = from;
        on.all(|c| std::mem::replace(&mut end, c.end()) == c.at) && end == to
    };
    if full && (lo..hi).contains(&main) && fits(main) {
        return Goes::On(main);
    }
    let hi = hi.min(main);
    match (lo..hi).rev().find(|&i| kind_of(i) == Kind::Overlay && fits(i)) {
        Some(i) => Goes::On(i),
        None => {
            let at = if top != main && !free(top) { top + 1 } else { top };
            Goes::New(Kind::Overlay, at.clamp(lo.min(hi), hi))
        }
    }
}

/// Takes clips off a timeline and puts them into a new comp, whose clip
/// stands where they were. Clips on locked layers stay. None: nothing to pack.
pub fn pack(
    v: &mut Video,
    here: Option<&str>,
    which: &HashSet<Id>,
    name: Option<&str>,
    ids: &mut Ids,
) -> Option<Packed> {
    let place = v.place(here)?;
    let chosen: Vec<(TrackId, Arc<Clip>)> = place
        .tracks
        .iter()
        .filter(|t| !t.head.locked)
        .flat_map(|t| {
            t.clips.iter().filter(|c| which.contains(&c.id)).map(move |c| (t.id, Arc::clone(c)))
        })
        .collect();
    let from = chosen.iter().map(|(_, c)| c.at).min()?;
    let to = chosen.iter().map(|(_, c)| c.end()).max()?;
    let mine: HashSet<Id> = chosen.iter().map(|(_, c)| Arc::clone(&c.id)).collect();
    let used: HashSet<TrackId> = chosen.iter().map(|(t, _)| *t).collect();
    let name = free_name(v, &name.map_or_else(|| guess(v, &chosen), String::from));
    let comp_id = loop {
        let id = ids.make(&name);
        if v.comp(&id).is_none() {
            break id;
        }
    };

    // The layers inside: the ones that were used, in their order, counted anew.
    let place = v.place(here)?;
    let goes = way_for(v, place, &chosen, &mine, (from, to));
    let on = match goes {
        Goes::On(i) => Some(place.tracks[i].id),
        Goes::New(..) => None,
    };
    let mut inner: Vec<Arc<Track>> = Vec::new();
    for t in place.tracks.iter().filter(|t| used.contains(&t.id)) {
        let kind = t.id.kind;
        let all = place.tracks.iter().filter(|q| q.id.kind == kind && used.contains(&q.id));
        let before = inner.iter().filter(|q| q.id.kind == kind).count() as u32;
        let no = if kind.is_sound() { before + 1 } else { all.count() as u32 - before };
        let mut n = Track::new(TrackId { kind, no });
        n.head = Head { locked: false, keep: false, solo: false, ..t.head.clone() };
        if on == Some(t.id) {
            // What this layer does, it goes on doing to the comp.
            let same = Head::default();
            (n.head.hidden, n.head.muted) = (same.hidden, same.muted);
            (n.head.volume, n.head.duck) = (same.volume, same.duck);
        }
        n.clips = t
            .clips
            .iter()
            .filter(|c| mine.contains(&c.id))
            .map(|c| {
                let mut c = (**c).clone();
                c.at -= from;
                Arc::new(c)
            })
            .collect();
        n.transitions = t
            .transitions
            .iter()
            .filter(|x| x.between.iter().all(|c| mine.contains(c)))
            .cloned()
            .collect();
        inner.push(Arc::new(n));
    }
    fill_kinds(&mut inner);
    // Markers stay outside; notes go with their clips.
    let notes: Vec<_> = place
        .notes
        .iter()
        .filter(|n| n.clip.as_ref().is_some_and(|c| mine.contains(c)))
        .cloned()
        .collect();

    let mut clip = Clip::new(ids.make(&name), What::Comp(Arc::clone(&comp_id)), from, to - from);
    let place = place_mut(v, here)?;
    place.notes.retain(|n| !n.clip.as_ref().is_some_and(|c| mine.contains(c)));
    place.take(&mine);

    let kinds: HashSet<Kind> = used.iter().map(|t| t.kind).collect();
    let target = match goes {
        Goes::On(_) => on?,
        Goes::New(kind, _) if kind.is_sound() => place.add_track(kind),
        Goes::New(kind, at) => place.add_track_at(kind, at),
    };
    if target == TrackId::PICTURE
        && let Some(t) = place.track_mut(target)
    {
        // Its first and its last clip may be in a transition with others.
        let on_main = || chosen.iter().filter(|(t, _)| *t == TrackId::PICTURE).map(|(_, c)| &c.id);
        let (first, last) = (on_main().next(), on_main().next_back());
        t.transitions.retain(|x| !x.between.iter().all(|c| mine.contains(c)));
        for x in &mut t.transitions {
            if Some(&x.between[0]) == last {
                x.between[0] = Arc::clone(&clip.id);
            }
            if Some(&x.between[1]) == first {
                x.between[1] = Arc::clone(&clip.id);
            }
        }
    }
    let count = chosen.len();
    clip.from = 0.0;
    let clip_id = Arc::clone(&clip.id);
    place.lay(target, Arc::new(clip));
    place.squeeze(&kinds);
    v.comps.push(Arc::new(Comp {
        id: Arc::clone(&comp_id),
        name: name.clone(),
        place: Place { tracks: inner, markers: Vec::new(), notes },
        extra: Vec::new(),
    }));
    Some(Packed { comp: comp_id, clip: clip_id, name, count })
}

pub(crate) fn place_mut<'a>(v: &'a mut Video, here: Option<&str>) -> Option<&'a mut Place> {
    match here {
        None => Some(&mut v.main),
        Some(id) => v.comps.iter_mut().find(|c| &*c.id == id).map(|c| &mut Arc::make_mut(c).place),
    }
}

/// The other way round: what is in the comp lies on the timeline again, on
/// layers of its own where it needs them. A comp that is then used nowhere goes.
pub fn unpack(
    v: &mut Video,
    here: Option<&str>,
    id: &str,
    ids: &mut Ids,
) -> Result<Unpacked, String> {
    let rate = v.rate;
    let place = v.place(here).ok_or("That timeline is not there")?;
    let (t0, i0) = place.find(id).ok_or_else(|| format!("There is no clip \"{id}\""))?;
    let home = place.tracks[t0].id;
    let clip = Arc::clone(&place.tracks[t0].clips[i0]);
    let comp_id =
        clip.comp().cloned().ok_or_else(|| format!("{} is not a comp", v.label(&clip)))?;
    let comp = v.comp(&comp_id).cloned().ok_or("Its comp is not there")?;
    if clip.num(Prop::Speed).is_some_and(Num::moves) || clip.reverse {
        return Err(format!(
            "{} runs backwards or changes its speed. Give it one speed first: clip_set clip={id} speed=1",
            comp.name
        ));
    }
    if place.tracks[t0].head.locked {
        return Err(format!("The layer {home} is locked"));
    }
    let speed = clip.value(Prop::Speed, 0.0);
    if speed <= 0.0 {
        return Err(format!("{} stands still here, so there is nothing to take apart", comp.name));
    }
    let (from, to) = (clip.from, clip.from + clip.length as f64 * speed);
    let (start, end) = (clip.at, clip.end());
    // Its own volume goes on to what is in it.
    let volume = clip.num(Prop::Volume).cloned();
    let silent = matches!(volume, Some(Num::Still(v)) if v == 0.0);
    let mut lost = false;
    let when = |f: f64| start + ((f - from) / speed).round() as i64;

    let mut taken: HashSet<Id> =
        v.places().flat_map(|(_, p)| p.clips()).map(|(_, c)| Arc::clone(&c.id)).collect();
    // What is only in this comp keeps its IDs when the comp goes away.
    let last_use = v
        .places()
        .map(|(_, p)| p.clips().filter(|(_, c)| c.comp() == Some(&comp_id)).count())
        .sum::<usize>()
        == 1;
    if last_use {
        for (_, c) in comp.place.clips() {
            taken.remove(&c.id);
        }
    }
    let links: HashSet<Id> = place.clips().filter_map(|(_, c)| c.link.clone()).collect();
    let mut new_links: HashMap<Id, Id> = HashMap::new();
    let mut names: HashMap<Id, Id> = HashMap::new();

    let mut bring = |c: &Arc<Clip>, kind: Kind, ids: &mut Ids| -> Option<Arc<Clip>> {
        if (c.at as f64) >= to || (c.end() as f64) <= from {
            return None;
        }
        let heard = v.is_heard(c);
        if home.kind.is_sound() && !heard || kind.is_sound() && silent {
            return None;
        }
        let mut r = (**c).clone();
        let before = (from.floor() as i64 - r.at).max(0);
        if before > 0 {
            r.cut_head(before, rate);
            r.fade_in = (r.fade_in - before).max(0);
        }
        let after = r.end() - to.ceil() as i64;
        if after > 0 {
            r.cut_tail(after);
            r.fade_out = (r.fade_out - after).max(0);
        }
        let (a, b) = (when(r.at as f64).max(start), when(r.end() as f64).min(end));
        if b <= a {
            return None;
        }
        if speed != 1.0 {
            if !matches!(r.what, What::Text(_) | What::Layer) {
                let own = r.num(Prop::Speed).cloned().unwrap_or(Num::Still(1.0));
                r.set(Prop::Speed, own.map(|s| tidy(s * speed)));
            }
            for (p, n) in &mut r.nums {
                if *p != Prop::Speed || n.moves() {
                    *n = n.stretched(1.0 / speed);
                }
            }
            for e in &mut r.effects {
                for (_, n) in &mut e.nums {
                    *n = n.stretched(1.0 / speed);
                }
            }
            r.words = r
                .words
                .iter()
                .map(|w| crate::doc::Word { at: tidy(w.at / speed), ..w.clone() })
                .collect();
            r.fade_in = (r.fade_in as f64 / speed).round() as i64;
            r.fade_out = (r.fade_out as f64 / speed).round() as i64;
        }
        r.at = a;
        r.length = b - a;
        if heard && let Some(volume) = &volume {
            let own = r.num(Prop::Volume).cloned().unwrap_or(Num::Still(1.0));
            let new = match (volume, &own) {
                (Num::Still(v), own) => Some(own.map(|o| tidy(o * v))),
                (moves, Num::Still(o)) => Some(moves.shifted(start - a).map(|v| tidy(v * o))),
                _ => None,
            };
            match new {
                Some(new) => r.set(Prop::Volume, new),
                None => lost = true,
            }
        }
        if home.kind.is_sound() && !kind.is_sound() {
            r = r.only_sound();
        }
        let old = Arc::clone(&r.id);
        if taken.contains(&r.id) {
            r.id = ids.make(&crate::edit::base_of(&old));
        }
        taken.insert(Arc::clone(&r.id));
        names.insert(old, Arc::clone(&r.id));
        if let Some(l) = &r.link
            && links.contains(l)
        {
            r.link = Some(Arc::clone(
                new_links.entry(Arc::clone(l)).or_insert_with(|| ids.make("link")),
            ));
        }
        Some(Arc::new(r))
    };

    // Sound first, then pictures and words from the bottom to the top.
    let sound = comp.place.tracks.iter().filter(|t| t.id.kind.is_sound());
    let sight = comp.place.tracks.iter().rev().filter(|t| !t.id.kind.is_sound());
    let rows: Vec<(Arc<Track>, Vec<Arc<Clip>>)> = sound
        .chain(sight)
        .map(|t| {
            let clips = t.clips.iter().filter_map(|c| bring(c, t.id.kind, ids)).collect();
            if t.id.kind.is_sound() || !home.kind.is_sound() {
                return (Arc::clone(t), clips);
            }
            // Of a comp among the sounds, nothing is to be seen.
            let mut only = Track::new(TrackId { kind: home.kind, no: 1 });
            only.head = Head { name: None, ..t.head.clone() };
            (Arc::new(only), clips)
        })
        .collect();

    let rows: Vec<(Arc<Track>, Vec<Arc<Clip>>, bool)> = rows
        .into_iter()
        .map(|(t, clips)| {
            let heard = clips.iter().any(|c| v.is_heard(c));
            (t, clips, heard)
        })
        .collect();
    let place = place_mut(v, here).ok_or("That timeline is not there")?;
    place.take(&HashSet::from([Arc::clone(&clip.id)]));
    let outer = place.track(home).map(|t| t.head.clone()).unwrap_or_default();
    // When something of each layer is to be seen.
    let shown: Vec<Spans> = rows
        .iter()
        .map(|(row, clips, _)| {
            let seen = !row.id.kind.is_sound() && !row.head.hidden && !outer.hidden;
            clips.iter().filter(|_| seen).map(|c| (c.at, c.end())).collect()
        })
        .collect();
    // Everything goes to where the comp was or over it, one over the other.
    let mut height = place.tracks.iter().position(|t| t.id == home).map_or(0, |i| i + 1);
    let mut last: HashMap<Kind, u32> = HashMap::new();
    let mut made: Vec<Id> = Vec::new();
    for (r, (row, clips, heard)) in rows.iter().enumerate() {
        if clips.is_empty() {
            continue;
        }
        let kind = if row.id.kind == Kind::Picture && home != TrackId::PICTURE {
            Kind::Overlay
        } else {
            row.id.kind
        };
        let head = both(&outer, &row.head);
        let seen = !kind.is_sound();
        let may = |t: &Track| {
            t.id.kind == kind
                && !t.head.locked
                && does_the_same(&t.head, &head, seen, *heard)
                && clips.iter().all(|c| t.free(c.at, c.end(), None))
        };
        let mut fresh = false;
        let target = if seen {
            // What lay over the comp stays over all that comes out of it: of
            // this layer, and of those that come over this one.
            let covers = |t: &Track| {
                let all: Spans = t.clips.iter().map(|c| (c.at, c.end())).collect();
                !t.head.hidden && shown[r..].iter().any(|s| meet(&all, s))
            };
            let mut found = None;
            for i in (0..height).rev() {
                let t = &place.tracks[i];
                if covers(t) {
                    break;
                }
                if may(t) {
                    found = Some(i);
                    break;
                }
            }
            let i = found.unwrap_or_else(|| {
                fresh = true;
                // The main picture is the lowest of all.
                let main = place.tracks.iter().position(|t| t.id == TrackId::PICTURE);
                let at = height.min(main.unwrap_or(height));
                let kind = if kind == Kind::Picture { Kind::Overlay } else { kind };
                place.add_track_at(kind, at);
                at
            });
            height = i;
            place.tracks[i].id
        } else {
            let above = last.get(&kind).copied().unwrap_or(0);
            let found = place.tracks.iter().filter(|t| t.id.no > above && may(t)).map(|t| t.id);
            let id = found.min().unwrap_or_else(|| {
                fresh = true;
                place.add_track(kind)
            });
            last.insert(kind, id.no);
            id
        };
        if let Some(t) = place.track_mut(target) {
            for c in clips {
                let i = t.after(c.at);
                t.clips.insert(i, Arc::clone(c));
                made.push(Arc::clone(&c.id));
            }
            for x in &row.transitions {
                if let (Some(a), Some(b)) = (names.get(&x.between[0]), names.get(&x.between[1])) {
                    t.transitions.push(Transition {
                        id: ids.make("cut"),
                        between: [Arc::clone(a), Arc::clone(b)],
                        length: ((x.length as f64 / speed).round() as i64).max(2),
                        ..x.clone()
                    });
                }
            }
            if fresh {
                t.head = head;
            }
        }
    }
    // Transitions at the two ends go to what lies there now.
    if let Some(t) = place.track_mut(home) {
        let at_start = t.clips.iter().find(|c| c.at == start).map(|c| Arc::clone(&c.id));
        let at_end = t.clips.iter().find(|c| c.end() == end).map(|c| Arc::clone(&c.id));
        for x in &mut t.transitions {
            if x.between[1] == clip.id
                && let Some(c) = &at_start
            {
                x.between[1] = Arc::clone(c);
            }
            if x.between[0] == clip.id
                && let Some(c) = &at_end
            {
                x.between[0] = Arc::clone(c);
            }
        }
    }
    for m in &comp.place.markers {
        let at = when(m.at as f64);
        if (m.at as f64) >= from && (m.at as f64) < to && !place.markers.iter().any(|q| q.at == at)
        {
            place.markers.push(crate::doc::Marker { id: ids.make("m"), at, ..m.clone() });
        }
    }
    for n in &comp.place.notes {
        let mut n = (**n).clone();
        match &n.clip {
            Some(c) => match names.get(c) {
                Some(c) => n.clip = Some(Arc::clone(c)),
                None => continue,
            },
            None if (n.at as f64) >= from && (n.at as f64) < to => n.at = when(n.at as f64),
            None => continue,
        }
        if !last_use {
            n.id = ids.make("note");
        }
        place.notes.push(Arc::new(n));
    }
    if last_use {
        v.comps.retain(|c| c.id != comp_id);
    }
    let lost = lost
        || clip.nums.iter().any(|(p, _)| !matches!(p, Prop::Speed | Prop::Volume))
        || !clip.effects.is_empty()
        || clip.fade_in > 0
        || clip.fade_out > 0
        || clip.say(crate::table::Say::Look).is_some();
    Ok(Unpacked { clips: made, name: comp.name.clone(), lost })
}

/// What lies on more than two layers of one kind at the same time goes into
/// a comp. The timeline then has a few clean rows.
pub fn tidy_up(v: &mut Video, here: Option<&str>, ids: &mut Ids) -> Vec<Packed> {
    let mut made = Vec::new();
    for (kind, name) in [
        (Kind::Overlay, "Pictures"),
        (Kind::Titles, "Titles"),
        (Kind::Voice, "Voice"),
        (Kind::Music, "Music"),
        (Kind::Effects, "Sounds"),
    ] {
        let Some(p) = v.place(here) else { break };
        let mut list: Vec<(TrackId, Arc<Clip>)> = p
            .tracks
            .iter()
            .filter(|t| t.id.kind == kind && !t.head.locked)
            .flat_map(|t| t.clips.iter().map(move |c| (t.id, Arc::clone(c))))
            .filter(|(_, c)| !matches!(c.what, What::Layer | What::Comp(_)))
            .collect();
        list.sort_by_key(|(_, c)| c.at);
        // Clips that overlap one another, directly or through others.
        let mut groups: Vec<Vec<(TrackId, Arc<Clip>)>> = Vec::new();
        let mut end = i64::MIN;
        for (t, c) in list {
            if c.at >= end {
                groups.push(Vec::new());
                end = i64::MIN;
            }
            end = end.max(c.end());
            if let Some(g) = groups.last_mut() {
                g.push((t, c));
            }
        }
        for g in groups {
            let layers: HashSet<TrackId> = g.iter().map(|(t, _)| *t).collect();
            if g.len() > 3 && layers.len() > 2 {
                let which: HashSet<Id> = g.iter().map(|(_, c)| Arc::clone(&c.id)).collect();
                made.extend(pack(v, here, &which, Some(name), ids));
            }
        }
    }
    made
}

/// One use of a comp becomes a comp of its own.
pub fn own(v: &mut Video, here: Option<&str>, clip: &str, ids: &mut Ids) -> Option<(Id, String)> {
    let old = v.place(here)?.clip(clip)?.comp()?.clone();
    let comp = v.comp(&old)?.clone();
    let base = comp.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_string();
    let name = free_name(v, if base.is_empty() { &comp.name } else { &base });
    let id = ids.make(&name);
    let mut new = (*comp).clone();
    new.id = Arc::clone(&id);
    new.name = name.clone();
    // Its clips are new ones: an ID is only once in a video.
    fresh_ids(&mut new.place, ids);
    v.comps.push(Arc::new(new));
    place_mut(v, here)?.clip_mut(clip)?.what = What::Comp(Arc::clone(&id));
    Some((id, name))
}

/// Gives every clip of a timeline a new ID, and what points at it too.
pub fn fresh_ids(p: &mut Place, ids: &mut Ids) {
    let mut names: HashMap<Id, Id> = HashMap::new();
    let mut links: HashMap<Id, Id> = HashMap::new();
    for t in &mut p.tracks {
        if t.clips.is_empty() {
            continue;
        }
        for c in &mut Arc::make_mut(t).clips {
            let c = Arc::make_mut(c);
            let new = ids.make(&crate::edit::base_of(&c.id));
            names.insert(std::mem::replace(&mut c.id, Arc::clone(&new)), new);
            if let Some(l) = &c.link {
                c.link = Some(Arc::clone(
                    links.entry(Arc::clone(l)).or_insert_with(|| ids.make("link")),
                ));
            }
        }
    }
    for t in &mut p.tracks {
        if t.clips.is_empty() {
            continue;
        }
        let t = Arc::make_mut(t);
        for x in &mut t.transitions {
            x.id = ids.make("cut");
            for c in &mut x.between {
                if let Some(n) = names.get(c) {
                    *c = Arc::clone(n);
                }
            }
        }
        for c in &mut t.clips {
            if c.tied.is_none() {
                continue;
            }
            if let Some(
                crate::doc::Tie::After { clip, .. }
                | crate::doc::Tie::With { clip, .. }
                | crate::doc::Tie::Word { clip, .. },
            ) = &mut Arc::make_mut(c).tied
                && let Some(n) = names.get(clip)
            {
                *clip = Arc::clone(n);
            }
        }
    }
    for n in &mut p.notes {
        let n = Arc::make_mut(n);
        n.id = ids.make("note");
        if let Some(new) = n.clip.as_ref().and_then(|c| names.get(c)) {
            n.clip = Some(Arc::clone(new));
        }
    }
}

pub fn rename(v: &mut Video, id: &str, name: &str) -> Option<String> {
    let i = v.comps.iter().position(|c| &*c.id == id)?;
    if v.comps[i].name == name.trim() || name.trim().is_empty() {
        return None;
    }
    // Its own name does not count as taken.
    let old = std::mem::take(&mut Arc::make_mut(&mut v.comps[i]).name);
    let new = free_name(v, name);
    if new == old {
        Arc::make_mut(&mut v.comps[i]).name = old;
        return None;
    }
    Arc::make_mut(&mut v.comps[i]).name = new.clone();
    Some(new)
}

/// A comp goes, and every clip that shows it.
pub fn remove(v: &mut Video, id: &str) -> usize {
    let mut n = 0;
    let places: Vec<Option<Id>> =
        std::iter::once(None).chain(v.comps.iter().map(|c| Some(Arc::clone(&c.id)))).collect();
    for k in places {
        let gone: HashSet<Id> = v
            .place(k.as_deref())
            .into_iter()
            .flat_map(|p| p.clips())
            .filter(|(_, c)| c.comp().is_some_and(|c| &**c == id))
            .map(|(_, c)| Arc::clone(&c.id))
            .collect();
        if gone.is_empty() {
            continue;
        }
        n += gone.len();
        if let Some(p) = place_mut(v, k.as_deref()) {
            let locked =
                |t: &Arc<Track>| t.head.locked && t.clips.iter().any(|c| gone.contains(&c.id));
            // A lock does not keep a clip whose comp is gone.
            for t in p.tracks.iter_mut().filter(|t| locked(t)) {
                Arc::make_mut(t).clips.retain(|c| !gone.contains(&c.id));
            }
            p.take(&gone);
        }
    }
    v.comps.retain(|c| &*c.id != id);
    n
}

/// After a change inside comps: clips that showed all of a comp follow its
/// new length as far as there is room, and the comps they are in follow too.
pub fn follow_lengths(v: &mut Video, old: &Video) {
    let mut todo: Vec<(Id, i64, i64)> = v
        .comps
        .iter()
        .filter_map(|c| {
            let was = old.comp(&c.id)?;
            let (a, b) = if Arc::ptr_eq(was, c) {
                return None;
            } else {
                (was.place.end(), c.place.end())
            };
            (a != b).then(|| (Arc::clone(&c.id), a, b))
        })
        .collect();
    let mut rounds = 0;
    while let Some((id, a, b)) = todo.pop() {
        rounds += 1;
        if rounds > 200 || b == 0 {
            continue;
        }
        let places: Vec<Option<Id>> =
            std::iter::once(None).chain(v.comps.iter().map(|c| Some(Arc::clone(&c.id)))).collect();
        for k in places {
            let Some(p) = v.place(k.as_deref()) else { continue };
            let hits: Vec<(Id, i64)> = p
                .tracks
                .iter()
                .flat_map(|t| {
                    t.clips.iter().enumerate().filter_map(|(i, c)| {
                        let whole = c.comp() == Some(&id)
                            && c.from == 0.0
                            && !c.reverse
                            && c.num(Prop::Speed).is_none()
                            && (a == 0 || c.length == a);
                        if !whole {
                            return None;
                        }
                        let next = t.clips.get(i + 1).map(|n| n.at);
                        let length = match next {
                            // Getting shorter would leave a hole before the next one.
                            Some(n) if b < a && n == c.end() => a,
                            Some(n) => b.min(n - c.at),
                            None => b,
                        };
                        (length != c.length).then(|| (Arc::clone(&c.id), length))
                    })
                })
                .collect();
            if hits.is_empty() {
                continue;
            }
            let was = p.end();
            let rate = v.rate;
            let Some(p) = place_mut(v, k.as_deref()) else { continue };
            let before = p.clone();
            for (c, length) in hits {
                if let Some(c) = p.clip_mut(&c) {
                    c.length = length;
                }
            }
            p.settle(Some(&before), rate);
            let now = p.end();
            if let Some(k) = k
                && now != was
            {
                todo.push((k, was, now));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{DEEPEST, Ease, Facts, Key, Origin, Source};
    use crate::time::Rate;

    fn video() -> Video {
        let mut v = Video::new("t", [1920, 1080], Rate::USUAL);
        v.sources.push(Arc::new(Source {
            id: "s".into(),
            origin: Origin::File("s.mp4".into()),
            facts: Facts { seconds: Some(1000.0), picture: Some([1920, 1080]), sound: true },
            notes: String::new(),
            name: None,
            extra: vec![],
        }));
        v
    }

    fn put(p: &mut Place, track: &str, id: &str, at: i64, length: i64) {
        let t = TrackId::read(track).unwrap();
        while p.track(t).is_none() {
            p.add_track(t.kind);
        }
        let what = match t.kind {
            Kind::Titles | Kind::Subtitles => What::Text(id.into()),
            _ => What::Source("s".into()),
        };
        p.lay(t, Arc::new(Clip::new(id.into(), what, at, length)));
    }

    /// What is seen at a moment, from the bottom to the top, through comps.
    pub(crate) fn stack(v: &Video, p: &Place, at: i64, out: &mut Vec<String>, sound: bool) {
        for t in p.tracks.iter().rev().filter(|t| t.id.kind.is_sound() == sound) {
            if let Some(c) = t.hit(at) {
                match c.comp() {
                    Some(k) => {
                        let inner = c.source_at((at - c.at) as f64) as i64;
                        stack(v, &v.comp(k).unwrap().place, inner, out, sound);
                    }
                    None => out.push(format!("{}@{}", c.id, c.source_at((at - c.at) as f64))),
                }
            }
        }
    }
    fn seen(v: &Video, at: i64) -> Vec<String> {
        let mut out = Vec::new();
        stack(v, &v.main, at, &mut out, false);
        out
    }

    #[test]
    fn in_and_out_again_looks_the_same() {
        let mut v = video();
        for (t, id, at, l) in [
            ("picture", "a", 0, 50),
            ("picture", "b", 50, 50),
            ("picture", "c", 100, 50),
            ("overlay", "o1", 40, 30),
            ("overlay 2", "o2", 45, 40),
            ("titles", "t1", 60, 20),
            ("overlay 3", "top", 0, 150),
        ] {
            put(&mut v.main, t, id, at, l);
        }
        assert_eq!(v.broken(), None);
        let before: Vec<_> = (0..150).map(|f| seen(&v, f)).collect();
        let mut ids = Ids { next: 100 };
        let which: HashSet<Id> = ["b", "o1", "o2", "t1"].map(Id::from).into();
        let old = v.clone();
        let made = pack(&mut v, None, &which, None, &mut ids).unwrap();
        v.main.settle(Some(&old.main), v.rate);
        assert_eq!(v.broken(), None);
        assert_eq!((made.count, made.name.as_str()), (4, "s"));
        // `top` was in front of the pictures and behind the title: the comp
        // cannot be both, so what is compared here is without the title.
        let no_title = |s: &Vec<String>| -> Vec<String> {
            let mut s: Vec<String> = s.iter().filter(|q| !q.starts_with("t1")).cloned().collect();
            s.sort();
            s
        };
        for (f, was) in before.iter().enumerate() {
            assert_eq!(no_title(&seen(&v, f as i64)), no_title(was), "at {f}");
        }
        let back = unpack(&mut v, None, &made.clip, &mut ids).unwrap();
        v.main.settle(None, v.rate);
        assert_eq!(v.broken(), None);
        assert_eq!((back.clips.len(), back.lost, v.comps.len()), (4, false, 0));
        for (f, was) in before.iter().enumerate() {
            let mut now = seen(&v, f as i64);
            let mut was = was.clone();
            now.sort();
            was.sort();
            assert_eq!(now, was, "at {f}");
        }
    }

    #[test]
    fn a_comp_on_the_main_picture_keeps_its_transitions() {
        let mut v = video();
        for (id, at) in [("a", 0), ("b", 50), ("c", 100), ("d", 150)] {
            put(&mut v.main, "picture", id, at, 50);
        }
        let x = |id: &str, a: &str, b: &str| Transition {
            id: id.into(),
            between: [a.into(), b.into()],
            kind: "dissolve".into(),
            length: 10,
            extra: vec![],
        };
        v.main.track_mut(TrackId::PICTURE).unwrap().transitions =
            vec![x("x", "a", "b"), x("y", "b", "c"), x("z", "c", "d")];
        let mut ids = Ids { next: 100 };
        let made =
            pack(&mut v, None, &["b", "c"].map(Id::from).into(), Some("Middle"), &mut ids).unwrap();
        v.main.settle(None, v.rate);
        assert_eq!(v.broken(), None);
        let t = v.main.track(TrackId::PICTURE).unwrap();
        assert_eq!(t.clips.len(), 3);
        assert_eq!(t.transitions.len(), 2);
        assert_eq!(t.transitions[0].between[1], made.clip);
        assert_eq!(t.transitions[1].between[0], made.clip);
        assert_eq!(
            v.comp(&made.comp).unwrap().place.track(TrackId::PICTURE).unwrap().transitions.len(),
            1
        );
        unpack(&mut v, None, &made.clip, &mut ids).unwrap();
        v.main.settle(None, v.rate);
        assert_eq!(v.broken(), None);
        assert_eq!(v.main.track(TrackId::PICTURE).unwrap().transitions.len(), 3);
    }

    #[test]
    fn a_faster_comp_comes_out_faster() {
        let mut v = video();
        put(&mut v.main, "picture", "a", 0, 60);
        put(&mut v.main, "picture", "b", 60, 60);
        let mut ids = Ids { next: 100 };
        let made = pack(&mut v, None, &["a", "b"].map(Id::from).into(), None, &mut ids).unwrap();
        let c = v.main.clip_mut(&made.clip).unwrap();
        c.set(Prop::Speed, Num::Still(2.0));
        c.from = 30.0;
        c.length = 45;
        let before: Vec<_> = (0..45).map(|f| seen(&v, f)).collect();
        unpack(&mut v, None, &made.clip, &mut ids).unwrap();
        v.main.settle(None, v.rate);
        assert_eq!(v.broken(), None);
        for (f, was) in before.iter().enumerate() {
            assert_eq!(&seen(&v, f as i64), was, "at {f}");
        }
    }

    #[test]
    fn names_own_copies_and_lengths() {
        let mut v = video();
        put(&mut v.main, "picture", "a", 0, 60);
        put(&mut v.main, "overlay", "o", 0, 30);
        let mut ids = Ids { next: 100 };
        let made =
            pack(&mut v, None, &["o".into()].into(), Some("Night \"scene\""), &mut ids).unwrap();
        assert_eq!(made.name, "Night scene");
        assert_eq!(free_name(&v, "night scene"), "night scene 2");
        let (id, name) = own(&mut v, None, &made.clip, &mut ids).unwrap();
        assert_eq!((name.as_str(), v.comps.len()), ("Night scene 2", 2));
        assert_eq!(v.broken(), None);
        assert_eq!(rename(&mut v, &id, "Day").as_deref(), Some("Day"));
        assert_eq!(rename(&mut v, &id, "Day"), None);
        assert_eq!(rename(&mut v, &id, "Night scene").as_deref(), Some("Night scene 2"));
        // The comp gets longer inside: the clip that shows all of it follows.
        let old = v.clone();
        let inner = v.comp(&id).unwrap().place.clips().next().unwrap().1.id.clone();
        place_mut(&mut v, Some(&id)).unwrap().clip_mut(&inner).unwrap().length = 50;
        follow_lengths(&mut v, &old);
        assert_eq!(v.main.clip(&made.clip).unwrap().length, 50);
        assert_eq!(remove(&mut v, &id), 1);
        assert_eq!(v.main.count(), 1);
        assert_eq!(v.broken(), None);
    }
    /// What a moment shows, from the bottom to the top, through comps. Each
    /// clip with the picture of its source.
    fn sight(v: &Video, p: &Place, at: i64, out: &mut Vec<String>) {
        for t in p.tracks.iter().rev().filter(|t| !t.id.kind.is_sound() && !t.head.hidden) {
            let Some(c) = t.hit(at) else { continue };
            let inner = c.source_at((at - c.at) as f64);
            match c.comp() {
                Some(k) => sight(v, &v.comp(k).unwrap().place, inner as i64, out),
                None => out.push(format!("{}@{inner:.0}", crate::edit::base_of(&c.id))),
            }
        }
    }

    /// What is heard at a moment, and how loud, through comps.
    fn sound(v: &Video, p: &Place, at: i64, loud: f64, out: &mut Vec<(String, f64)>) {
        for t in p.tracks.iter().filter(|t| !t.head.muted) {
            let Some(c) = t.hit(at) else { continue };
            let l = (at - c.at) as f64;
            let inner = c.source_at(l);
            let loud = loud * t.head.volume.unwrap_or(1.0) * c.value(Prop::Volume, l);
            match &c.what {
                What::Comp(k) => sound(v, &v.comp(k).unwrap().place, inner as i64, loud, out),
                What::Source(_) if loud > 1e-9 => {
                    out.push((format!("{}@{inner:.0}", crate::edit::base_of(&c.id)), loud));
                }
                _ => {}
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    }

    /// Can something of these layers be one layer without covering or being
    /// covered by anything new? By what lies there at the same time.
    fn one_layer_will_do(p: &Place, which: &HashSet<Id>) -> bool {
        let (mut over, mut under) = (None::<usize>, None::<usize>);
        let seen: Vec<_> = p
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.id.kind.is_sound() && !t.head.hidden)
            .flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c)))
            .collect();
        for (i, c) in seen.iter().filter(|(_, c)| which.contains(&c.id)) {
            for (j, o) in seen.iter().filter(|(_, o)| !which.contains(&o.id)) {
                if o.at < c.end() && c.at < o.end() {
                    if j < i {
                        over = Some(over.map_or(*j, |k| k.max(*j)));
                    } else {
                        under = Some(under.map_or(*j, |k| k.min(*j)));
                    }
                }
            }
        }
        over.zip(under).is_none_or(|(a, b)| a < b)
    }

    /// Video plan §17: packing and unpacking by chance changes nothing that
    /// is seen or heard.
    #[test]
    fn packing_and_unpacking_by_chance() {
        use crate::commands::tests::{Dice, rounds};
        let (mut packs, mut unpacks, mut in_order) = (0, 0, 0);
        for n in rounds(120) {
            let mut d = Dice(0x51ed_270b * n + 7);
            let mut v = video();
            let layers = [
                "picture",
                "picture",
                "overlay",
                "overlay 2",
                "overlay 3",
                "titles",
                "titles 2",
                "subtitles",
                "voice",
                "music",
                "music 2",
                "effects",
            ];
            for i in 0..3 + d.to(14) {
                let (t, at, l) =
                    (layers[d.to(layers.len())], d.to(180) as i64, 4 + d.to(60) as i64);
                let id = TrackId::read(t).unwrap();
                if v.main.track(id).is_none_or(|t| t.free(at, at + l, None)) {
                    put(&mut v.main, t, &format!("k{i}"), at, l);
                }
            }
            for t in &mut v.main.tracks {
                let h = &mut Arc::make_mut(t).head;
                h.hidden = d.to(9) == 0;
                h.muted = d.to(9) == 0;
                h.volume = (d.to(5) == 0).then_some(0.5);
            }
            v.main.settle(None, v.rate);
            assert_eq!(v.broken(), None);
            let mut ids = Ids { next: 1000 };
            for step in 0..9 {
                let at: Option<Id> = match d.to(3) {
                    0 if !v.comps.is_empty() => Some(Arc::clone(&v.comps[d.to(v.comps.len())].id)),
                    _ => None,
                };
                let here = at.as_deref();
                // A comp with a volume of its own, or once more among the sounds.
                let comp_clips: Vec<Id> = v
                    .place(here)
                    .unwrap()
                    .clips()
                    .filter(|(_, c)| c.comp().is_some())
                    .map(|(_, c)| Arc::clone(&c.id))
                    .collect();
                if !comp_clips.is_empty() && d.to(3) == 0 {
                    let id = &comp_clips[d.to(comp_clips.len())];
                    let p = place_mut(&mut v, here).unwrap();
                    let c = p.clip_mut(id).unwrap();
                    let key = |at: i64, value: f64| Key { at, value, ease: Ease::Smooth };
                    match d.to(4) {
                        0 => c.set(Prop::Volume, Num::Still(0.0)),
                        1 => c.set(Prop::Volume, Num::Still(0.25)),
                        2 => {
                            let keys = vec![key(0, 0.0), key(c.length, 1.0)];
                            c.set(Prop::Volume, Num::keys(keys).unwrap());
                        }
                        _ => {
                            let mut c = c.clone();
                            c.id = ids.make("again");
                            c.at += d.to(40) as i64;
                            p.add(Kind::Effects, None, Arc::new(c));
                        }
                    }
                }
                let old = v.clone();
                let place = v.place(here).unwrap();
                let end = place.end();
                let comps: Vec<Id> = place
                    .clips()
                    .filter(|(_, c)| c.comp().is_some())
                    .map(|(_, c)| Arc::clone(&c.id))
                    .collect();
                let mut same_order = true;
                let what = if !comps.is_empty() && d.to(5) < 2 {
                    let id = &comps[d.to(comps.len())];
                    let u = unpack(&mut v, here, id, &mut ids);
                    if u.unwrap_or_else(|e| panic!("round {n}: {e}")).lost {
                        // Two volumes that both move are not one: said, not kept.
                        v = old;
                        continue;
                    }
                    unpacks += 1;
                    format!("unpack {id}")
                } else {
                    let all: Vec<Id> = place.clips().map(|(_, c)| Arc::clone(&c.id)).collect();
                    let many = 1 + d.to(3);
                    let which: HashSet<Id> =
                        all.iter().filter(|_| d.to(4) < many).map(Arc::clone).collect();
                    let will_do = one_layer_will_do(place, &which);
                    if v.depth() >= DEEPEST - 1
                        || pack(&mut v, here, &which, None, &mut ids).is_none()
                    {
                        continue;
                    }
                    packs += 1;
                    same_order = will_do;
                    in_order += usize::from(will_do);
                    let mut which: Vec<&str> = which.iter().map(|i| &**i).collect();
                    which.sort_unstable();
                    format!("pack {}", which.join(" "))
                };
                place_mut(&mut v, here).unwrap().settle(old.place(here), old.rate);
                assert_eq!(v.broken(), None, "round {n}, step {step}: {what}");
                for f in 0..end {
                    let look = |v: &Video| {
                        let (mut a, mut b) = (Vec::new(), Vec::new());
                        let Some(p) = v.place(here) else { return (a, b) };
                        sight(v, p, f, &mut a);
                        sound(v, p, f, 1.0, &mut b);
                        if !same_order {
                            a.sort();
                        }
                        (a, b)
                    };
                    let (was, now) = (look(&old), look(&v));
                    let near = |a: &(String, f64), b: &(String, f64)| {
                        a.0 == b.0 && (a.1 - b.1).abs() < 0.001
                    };
                    let heard = was.1.len() == now.1.len()
                        && was.1.iter().zip(&now.1).all(|(a, b)| near(a, b));
                    let told = || {
                        let words = |v: &Video| {
                            crate::outline::read(v, here, &crate::outline::Ask::default()).unwrap()
                        };
                        format!(
                            "round {n}, step {step}, frame {f}: {what}\n{}\n---\n{}",
                            words(&old),
                            words(&v)
                        )
                    };
                    assert_eq!(was.0, now.0, "seen, {}", told());
                    assert!(heard, "heard {:?}, now {:?}, {}", was.1, now.1, told());
                }
            }
        }
        assert!(
            packs >= 500 && unpacks >= 150 && in_order > packs / 2,
            "{packs} {unpacks} {in_order}"
        );
        eprintln!("{packs} packed ({in_order} in order), {unpacks} unpacked");
    }
}
