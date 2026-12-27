//! What every change is made of: laying a clip down without covering
//! another, splitting, cutting time out of all layers, and what has to be put
//! right after a change (transitions, ties, empty layers).
//!
//! Only what changes is copied (`Arc::make_mut`); everything else stays the
//! same memory as in the step before.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::doc::{Clip, Id, Kind, Place, Tie, Track, TrackId, Transition, Video};
use crate::time::Rate;

/// Gives out IDs, each number only once in the life of a video.
#[derive(Debug)]
pub struct Ids {
    pub next: u64,
}

impl Ids {
    /// `Dusk Camp` becomes `dusk-camp-12`.
    pub fn make(&mut self, word: &str) -> Id {
        let n = self.next;
        self.next += 1;
        format!("{}-{n}", slug(word)).into()
    }

    /// Somebody named something by hand: numbers up to its own are used.
    pub fn seen(&mut self, id: &str) {
        if let Some(n) = id.rsplit('-').next().and_then(|n| n.parse::<u64>().ok())
            && n >= self.next
            && n < u64::from(u32::MAX)
        {
            self.next = n + 1;
        }
    }
}

/// A short word for an ID: small letters, digits and `-`.
pub fn slug(word: &str) -> String {
    let mut out = String::new();
    for c in word.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 16 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "clip".into() } else { out.into() }
}

/// May something new go on this layer?
fn open(t: &Track) -> bool {
    !t.head.locked && !t.head.hidden && !t.head.muted
}

impl Place {
    pub fn track_mut(&mut self, id: TrackId) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id).map(Arc::make_mut)
    }

    pub fn clip_mut(&mut self, id: &str) -> Option<&mut Clip> {
        let (t, c) = self.find(id)?;
        Some(Arc::make_mut(&mut Arc::make_mut(&mut self.tracks[t]).clips[c]))
    }

    /// Takes so many pictures off the start of a clip, or gives it more there.
    /// What was noted about one of its pictures stays with that picture.
    pub fn cut_head(&mut self, id: &str, n: i64, rate: Rate) -> Option<&mut Clip> {
        self.clip_mut(id)?.cut_head(n, rate);
        self.keep_notes(&[(id.into(), n)]);
        self.clip_mut(id)
    }

    /// The starts of these clips were cut by so much.
    fn keep_notes(&mut self, heads: &[(Id, i64)]) {
        for n in &mut self.notes {
            let by = heads.iter().find(|(id, _)| n.clip.as_ref() == Some(id));
            if let Some((_, by)) = by {
                Arc::make_mut(n).at -= by;
            }
        }
    }

    /// Where something goes without covering anything: the lowest layer of
    /// its kind that is free there. Pictures go above the pictures that are
    /// there already. Nothing free: none.
    pub fn spot(&self, kind: Kind, from: i64, to: i64, skip: Option<&str>) -> Option<TrackId> {
        match kind {
            Kind::Picture => {
                let main = self.track(TrackId::PICTURE)?;
                if open(main) && main.free(from, to, skip) {
                    return Some(TrackId::PICTURE);
                }
                self.spot(Kind::Overlay, from, to, skip)
            }
            Kind::Overlay => {
                let mut best = None;
                for t in self.tracks.iter().filter(|t| t.id.kind == Kind::Overlay) {
                    if !t.free(from, to, skip) {
                        break;
                    }
                    if open(t) {
                        best = Some(t.id);
                    }
                }
                best
            }
            _ => self
                .tracks
                .iter()
                .filter(|t| t.id.kind == kind && open(t) && t.free(from, to, skip))
                .map(|t| t.id)
                .min(),
        }
    }

    /// One more layer: pictures and words grow upwards, sound downwards.
    pub fn add_track(&mut self, kind: Kind) -> TrackId {
        let kind = if kind == Kind::Picture { Kind::Overlay } else { kind };
        let of = |t: &Arc<Track>| t.id.kind == kind;
        let at = if kind.is_sound() {
            self.tracks.iter().rposition(of).map_or(self.tracks.len(), |i| i + 1)
        } else {
            self.tracks.iter().position(of).unwrap_or(0)
        };
        self.add_track_at(kind, at)
    }

    pub fn add_track_at(&mut self, kind: Kind, at: usize) -> TrackId {
        let id = TrackId { kind, no: self.top(kind) + 1 };
        self.tracks.insert(at.min(self.tracks.len()), Arc::new(Track::new(id)));
        id
    }

    /// Makes the layer `id` when it is the next one of its kind.
    pub fn need_track(&mut self, id: TrackId) -> bool {
        if self.track(id).is_some() {
            return true;
        }
        if id.kind == Kind::Picture || id.no != self.top(id.kind) + 1 {
            return false;
        }
        self.add_track(id.kind);
        true
    }

    /// Lays a clip on a layer. The place has to be free.
    pub fn lay(&mut self, track: TrackId, clip: Arc<Clip>) {
        if let Some(t) = self.track_mut(track) {
            debug_assert!(t.free(clip.at, clip.end(), None), "{} covers something", clip.id);
            let i = t.after(clip.at);
            t.clips.insert(i, clip);
        }
    }

    /// Lays a clip down where nothing is covered: on the layer somebody
    /// wishes when it is free there, else on another of its kind, else on a
    /// new one.
    pub fn add(&mut self, kind: Kind, wish: Option<TrackId>, clip: Arc<Clip>) -> TrackId {
        let (from, to) = (clip.at, clip.end());
        let wished = wish
            .filter(|w| self.track(*w).is_some_and(|t| !t.head.locked && t.free(from, to, None)));
        let id = wished
            .or_else(|| self.spot(kind, from, to, None))
            .unwrap_or_else(|| self.add_track(kind));
        self.lay(id, clip);
        id
    }

    /// Changes the chosen clips. Each comes with its number in the choice and
    /// the kind of layer it is on.
    pub fn each<E>(
        &mut self,
        which: &[Id],
        mut change: impl FnMut(usize, Kind, &mut Clip) -> Result<(), E>,
    ) -> Result<(), E> {
        if let [one] = which {
            // One clip needs no list.
            if let Some((t, c)) = self.find(one) {
                let t = Arc::make_mut(&mut self.tracks[t]);
                change(0, t.id.kind, Arc::make_mut(&mut t.clips[c]))?;
            }
            return Ok(());
        }
        let number: HashMap<&Id, usize> = which.iter().enumerate().map(|(n, i)| (i, n)).collect();
        for t in &mut self.tracks {
            if !t.clips.iter().any(|c| number.contains_key(&c.id)) {
                continue;
            }
            let kind = t.id.kind;
            for c in &mut Arc::make_mut(t).clips {
                if let Some(n) = number.get(&c.id) {
                    change(*n, kind, Arc::make_mut(c))?;
                }
            }
        }
        Ok(())
    }

    /// Takes clips away and gives them back with the layer they were on.
    pub fn take(&mut self, which: &HashSet<Id>) -> Vec<(TrackId, Arc<Clip>)> {
        let mut out = Vec::new();
        for t in &mut self.tracks {
            if t.head.locked || !t.clips.iter().any(|c| which.contains(&c.id)) {
                continue;
            }
            let id = t.id;
            let t = Arc::make_mut(t);
            t.clips.retain(|c| {
                let goes = which.contains(&c.id);
                if goes {
                    out.push((id, Arc::clone(c)));
                }
                !goes
            });
        }
        out
    }

    /// Makes room on one layer: what lies between two moments is cut away.
    pub fn carve(&mut self, track: TrackId, from: i64, to: i64, ids: &mut Ids, rate: Rate) {
        let (mut made, mut heads) = (Vec::new(), Vec::new());
        let Some(t) = self.track_mut(track) else { return };
        let mut out = Vec::with_capacity(t.clips.len() + 1);
        for c in std::mem::take(&mut t.clips) {
            if c.end() <= from || c.at >= to {
                out.push(c);
                continue;
            }
            if c.at < from {
                let mut left = (*c).clone();
                left.cut_tail(c.end() - from);
                left.fade_out = 0;
                out.push(Arc::new(left));
            }
            if c.end() > to {
                let mut right = (*c).clone();
                if c.at < from {
                    right.id = ids.make(&base_of(&c.id));
                    right.link = None;
                    right.tied = None;
                    made.push((Arc::clone(&c.id), Arc::clone(&right.id), to - c.at));
                } else {
                    heads.push((Arc::clone(&c.id), to - c.at));
                }
                right.cut_head(to - c.at, rate);
                right.fade_in = 0;
                out.push(Arc::new(right));
            }
        }
        t.clips = out;
        self.halves(&made);
        self.keep_notes(&heads);
    }

    /// Cuts through clips at a moment: all of them, or only some. Gives back
    /// the IDs of the new right halves.
    pub fn split(
        &mut self,
        at: i64,
        which: Option<&HashSet<Id>>,
        ids: &mut Ids,
        rate: Rate,
    ) -> Vec<Id> {
        let mut made: Vec<(Id, Id, i64)> = Vec::new();
        let mut links: HashMap<Id, Id> = HashMap::new();
        for t in &mut self.tracks {
            if t.head.locked {
                continue;
            }
            let i = t.clips.partition_point(|c| c.end() <= at);
            let Some(c) = t.clips.get(i).filter(|c| c.at < at) else { continue };
            if which.is_some_and(|w| !w.contains(&c.id)) {
                continue;
            }
            let (old, n) = (Arc::clone(c), at - c.at);
            let mut right = (*old).clone();
            right.id = ids.make(&base_of(&old.id));
            right.tied = None;
            right.link = old.link.as_ref().map(|l| {
                Arc::clone(links.entry(Arc::clone(l)).or_insert_with(|| ids.make("link")))
            });
            right.cut_head(n, rate);
            right.fade_in = 0;
            let mut left = (*old).clone();
            left.cut_tail(old.length - n);
            left.fade_out = 0;
            made.push((Arc::clone(&old.id), Arc::clone(&right.id), n));
            let t = Arc::make_mut(t);
            for x in &mut t.transitions {
                if x.between[0] == old.id {
                    x.between[0] = Arc::clone(&right.id);
                }
            }
            t.clips[i] = Arc::new(left);
            t.clips.insert(i + 1, Arc::new(right));
        }
        self.halves(&made);
        made.into_iter().map(|(_, r, _)| r).collect()
    }

    /// After a split: notes and ties that meant the right half follow it.
    fn halves(&mut self, made: &[(Id, Id, i64)]) {
        if made.is_empty() {
            return;
        }
        for n in &mut self.notes {
            if let Some((_, right, cut)) =
                made.iter().find(|(old, _, cut)| n.clip.as_ref() == Some(old) && n.at >= *cut)
            {
                let n = Arc::make_mut(n);
                n.clip = Some(Arc::clone(right));
                n.at -= cut;
            }
        }
        for t in &mut self.tracks {
            let hits: Vec<(usize, Id)> = t
                .clips
                .iter()
                .enumerate()
                .filter_map(|(i, c)| match &c.tied {
                    Some(Tie::After { clip, .. }) => made
                        .iter()
                        .find(|(old, ..)| old == clip)
                        .map(|(_, right, _)| (i, Arc::clone(right))),
                    _ => None,
                })
                .collect();
            if hits.is_empty() {
                continue;
            }
            let t = Arc::make_mut(t);
            for (i, right) in hits {
                if let Some(Tie::After { clip, .. }) = &mut Arc::make_mut(&mut t.clips[i]).tied {
                    *clip = right;
                }
            }
        }
    }

    /// Takes a stretch of time out of every layer. What lies in it goes,
    /// what is longer gets shorter, what comes after moves up. Clips in
    /// `skip` and locked layers stay as they are. One that lies in it but
    /// hangs on something that stays keeps hanging on it.
    pub fn remove_time(&mut self, from: i64, to: i64, skip: &HashSet<Id>, rate: Rate) {
        let gone = to - from;
        if gone <= 0 {
            return;
        }
        let mut held: Vec<(TrackId, Arc<Clip>)> = Vec::new();
        let mut heads = Vec::new();
        for t in &mut self.tracks {
            if t.head.locked || t.end() <= from {
                continue;
            }
            let t = Arc::make_mut(t);
            let mut out: Vec<Arc<Clip>> = Vec::with_capacity(t.clips.len());
            for mut c in std::mem::take(&mut t.clips) {
                if c.end() <= from || skip.contains(&c.id) {
                    out.push(c);
                    continue;
                }
                if c.at >= from && c.end() <= to {
                    if c.tied.is_some() {
                        held.push((t.id, c));
                    }
                    continue;
                }
                let k = Arc::make_mut(&mut c);
                if k.at >= to {
                    k.at -= gone;
                } else if k.at < from && k.end() > to {
                    k.cut_tail(gone);
                } else if k.at < from {
                    k.cut_tail(k.end() - from);
                } else {
                    heads.push((Arc::clone(&k.id), to - k.at));
                    k.cut_head(to - k.at, rate);
                    k.at = from;
                }
                out.push(c);
            }
            t.clips = out;
        }
        self.keep_notes(&heads);
        self.markers.retain(|m| m.at < from || m.at >= to);
        for m in &mut self.markers {
            if m.at >= to {
                m.at -= gone;
            }
        }
        self.notes.retain(|n| n.clip.is_some() || n.at < from || n.at >= to);
        for n in &mut self.notes {
            if n.clip.is_none() && n.at >= to {
                Arc::make_mut(n).at -= gone;
            }
        }
        // One may hang on another one that is held itself.
        while let Some(i) = held.iter().position(|(_, c)| self.place_of_tie(c, rate).is_some()) {
            let (on, mut c) = held.swap_remove(i);
            let at = self.place_of_tie(&c, rate).unwrap_or(from);
            Arc::make_mut(&mut c).at = at.max(0);
            self.add(on.kind, Some(on), c);
        }
    }

    fn place_of_tie(&self, c: &Clip, rate: Rate) -> Option<i64> {
        self.tied_to(c.tied.as_ref()?, rate)
    }

    /// Makes room in time on every layer: what starts at `at` or later moves on.
    pub fn insert_time(&mut self, at: i64, length: i64, skip: &HashSet<Id>) {
        if length <= 0 {
            return;
        }
        for t in &mut self.tracks {
            if t.head.locked || !t.clips.iter().any(|c| c.at >= at && !skip.contains(&c.id)) {
                continue;
            }
            for c in &mut Arc::make_mut(t).clips {
                if c.at >= at && !skip.contains(&c.id) {
                    Arc::make_mut(c).at += length;
                }
            }
        }
        for m in &mut self.markers {
            if m.at >= at {
                m.at += length;
            }
        }
        for n in &mut self.notes {
            if n.clip.is_none() && n.at >= at {
                Arc::make_mut(n).at += length;
            }
        }
    }

    /// Takes a layer away with what is on it. The ones after it get one
    /// number less. The last one of a kind stays, empty.
    pub fn drop_track(&mut self, id: TrackId) -> bool {
        let Some(i) = self.tracks.iter().position(|t| t.id == id) else { return false };
        if self.tracks.iter().filter(|t| t.id.kind == id.kind).count() < 2 {
            self.tracks[i] = Arc::new(Track::new(TrackId::first(id.kind)));
            return true;
        }
        self.tracks.remove(i);
        for t in &mut self.tracks {
            if t.id.kind == id.kind && t.id.no > id.no {
                Arc::make_mut(t).id.no -= 1;
            }
        }
        true
    }

    /// The highest layers of a kind go when they are empty. One in between
    /// stays, so no layer gets another name by itself.
    pub fn tidy_tracks(&mut self) {
        let mut top: HashMap<Kind, u32> = HashMap::new();
        for t in &self.tracks {
            if t.id.no == 1 || t.head.keep || !t.clips.is_empty() {
                let e = top.entry(t.id.kind).or_insert(1);
                *e = (*e).max(t.id.no);
            }
        }
        if self.tracks.iter().any(|t| t.id.no > top[&t.id.kind]) {
            self.tracks.retain(|t| t.id.no <= top[&t.id.kind]);
        }
    }

    /// The layers of these kinds are counted anew after some were emptied:
    /// pictures and words from the bottom up, sound from the top down.
    pub fn squeeze(&mut self, kinds: &HashSet<Kind>) {
        for &kind in kinds {
            if kind == Kind::Picture {
                continue;
            }
            let is = |t: &Arc<Track>| t.id.kind == kind;
            let used = |t: &Arc<Track>| !t.clips.is_empty() || t.head.keep;
            if self.tracks.iter().any(|t| is(t) && used(t)) {
                self.tracks.retain(|t| !is(t) || used(t));
            } else {
                // None is left with something on it: one empty one stays.
                let mut first = true;
                self.tracks.retain(|t| !is(t) || std::mem::take(&mut first));
            }
            let n = self.tracks.iter().filter(|t| is(t)).count() as u32;
            for (i, t) in self.tracks.iter_mut().filter(|t| is(t)).enumerate() {
                let no = if kind.is_sound() { i as u32 + 1 } else { n - i as u32 };
                if t.id.no != no {
                    Arc::make_mut(t).id.no = no;
                }
            }
        }
    }

    /// The version of this layer in an older video, quickly when the order is the same.
    fn was(old: &Place, i: usize, id: TrackId) -> Option<&Arc<Track>> {
        old.tracks.get(i).filter(|t| t.id == id).or_else(|| old.track(id))
    }

    /// The end of every change: nothing without length, transitions only on
    /// real cuts, tied clips at their place, no empty layers.
    pub fn settle(&mut self, old: Option<&Place>, rate: Rate) {
        self.settle_all(old, rate, true);
    }

    /// The same after two versions were put together. What was moved by hand
    /// on either side says so in its tie, so a tie always counts here.
    pub fn settle_merged(&mut self, old: Option<&Place>, rate: Rate) {
        self.settle_all(old, rate, false);
    }

    fn settle_all(&mut self, old: Option<&Place>, rate: Rate, hands: bool) {
        for i in 0..self.tracks.len() {
            let t = &self.tracks[i];
            if old.and_then(|o| Self::was(o, i, t.id)).is_some_and(|o| Arc::ptr_eq(o, t)) {
                continue;
            }
            let short = t.clips.iter().any(|c| c.length < 1);
            if short || !t.transitions.is_empty() {
                let t = Arc::make_mut(&mut self.tracks[i]);
                t.clips.retain(|c| c.length >= 1);
                t.fix_transitions();
            }
        }
        self.settle_ties(old, rate, hands);
        self.tidy_tracks();
        if self.notes.iter().any(|n| n.clip.is_some()) {
            let there: HashSet<Id> = self
                .notes
                .iter()
                .filter_map(|n| n.clip.clone())
                .filter(|c| self.find(c).is_some())
                .collect();
            self.notes.retain(|n| n.clip.as_ref().is_none_or(|c| there.contains(c)));
        }
    }

    /// Where a tied clip should start, or none when what it hangs on is gone.
    pub fn tied_to(&self, tie: &Tie, rate: Rate) -> Option<i64> {
        Some(match tie {
            Tie::After { clip, by } => self.clip(clip)?.end() + by,
            Tie::With { clip, by } => self.clip(clip)?.at + by,
            Tie::Word { clip, word, nth, by } => {
                let c = self.clip(clip)?;
                c.at + rate.frames(word_at(c, word, *nth)?) + by
            }
            Tie::Marker { marker, by } => self.markers.iter().find(|m| m.id == *marker)?.at + by,
        })
    }

    /// Clips that hang on each other in a ring would push one another along
    /// for ever. The one that something was just tied to stays where it is;
    /// without one, the first in time does. Gives back the ones that were freed.
    pub(crate) fn open_rings(&mut self, old: Option<&Place>) -> Vec<Id> {
        let free = self.rings(old);
        for id in &free {
            if let Some(c) = self.clip_mut(id) {
                c.tied = None;
            }
        }
        free
    }

    /// One clip of every ring of ties: the one that is to be freed.
    pub(crate) fn rings(&self, old: Option<&Place>) -> Vec<Id> {
        let ties: HashMap<&Id, (&Id, &Clip)> = self
            .clips()
            .filter_map(|(_, c)| Some((&c.id, (c.tied.as_ref()?.clip()?, &**c))))
            .collect();
        let mut starts: Vec<&Id> = ties.keys().copied().collect();
        starts.sort();
        let mut done: HashSet<&Id> = HashSet::new();
        let mut free: Vec<Id> = Vec::new();
        for start in starts {
            let mut way: Vec<&Id> = Vec::new();
            let mut seen: HashMap<&Id, usize> = HashMap::new();
            let mut here = start;
            while !done.contains(here) {
                if let Some(i) = seen.get(here) {
                    let ring = &way[*i..];
                    let new = ring.iter().find(|id| {
                        let was = old.and_then(|o| o.clip(id));
                        was.is_none_or(|w| w.tied != ties[**id].1.tied)
                    });
                    let first = ring.iter().min_by_key(|id| (ties[**id].1.at, **id));
                    let one = new.map(|id| ties[*id].0).or(first.copied());
                    free.extend(one.cloned());
                    break;
                }
                seen.insert(here, way.len());
                way.push(here);
                match ties.get(here) {
                    Some((next, _)) => here = next,
                    None => break,
                }
            }
            done.extend(way);
        }
        free
    }

    /// Moves tied clips along. With `hands`, one that was moved itself keeps
    /// its new distance instead.
    fn settle_ties(&mut self, old: Option<&Place>, rate: Rate, hands: bool) {
        let tied: Vec<Id> = self
            .clips()
            .filter(|(_, c)| c.tied.is_some())
            .map(|(_, c)| Arc::clone(&c.id))
            .collect();
        if tied.is_empty() {
            return;
        }
        self.open_rings(old);
        // Chains settle one link at a time; a few rounds are enough for any
        // that a person can follow.
        let mut own: HashSet<Id> = HashSet::new();
        for round in 0..8 {
            let mut moved = false;
            for id in &tied {
                let Some((t, i)) = self.find(id) else { continue };
                let (track, clip) = (self.tracks[t].id, Arc::clone(&self.tracks[t].clips[i]));
                let Some(tie) = &clip.tied else { continue };
                let Some(want) = self.tied_to(tie, rate) else {
                    if let Some(c) = self.clip_mut(id) {
                        c.tied = None;
                    }
                    continue;
                };
                if want == clip.at {
                    continue;
                }
                let before = old.and_then(|o| o.clip(id));
                let by_hand = before.is_none_or(|b| b.at != clip.at || b.tied != clip.tied);
                if hands && round == 0 && by_hand {
                    own.insert(Arc::clone(id));
                }
                if own.contains(id) {
                    let by = tie.by() + clip.at - want;
                    if let Some(Some(t)) = self.clip_mut(id).map(|c| &mut c.tied) {
                        t.set_by(by);
                    }
                    continue;
                }
                let want = want.max(0);
                if want == clip.at {
                    continue;
                }
                let one = HashSet::from([Arc::clone(id)]);
                for (_, c) in self.take(&one) {
                    let mut c = (*c).clone();
                    c.at = want;
                    self.add(track.kind, Some(track), Arc::new(c));
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        for t in &mut self.tracks {
            if !t.transitions.is_empty() {
                Arc::make_mut(t).fix_transitions();
            }
        }
    }
}

impl Video {
    /// Other pictures a second. Every edge moves to the nearest new picture, so
    /// clips that touched still touch. Gives back how many were too short to stay.
    pub fn retime(&mut self, new: Rate) -> usize {
        let k = new.per_second() / self.rate.per_second();
        let to = |f: i64| (f as f64 * k).round() as i64;
        let seconds: Vec<(Id, Option<f64>)> =
            self.sources.iter().map(|s| (Arc::clone(&s.id), s.frames(new))).collect();
        let mut lost = 0;
        let mut change = |p: &mut Place| {
            for t in &mut p.tracks {
                if t.clips.is_empty() {
                    continue;
                }
                let t = Arc::make_mut(t);
                let starts: Vec<i64> = t.clips.iter().map(|c| to(c.at)).collect();
                for (i, c) in t.clips.iter_mut().enumerate() {
                    let c = Arc::make_mut(c);
                    let end = to(c.end());
                    c.at = starts[i];
                    c.length = end - c.at;
                    // One picture is the least, as long as there is room for it.
                    if c.length < 1 && starts.get(i + 1).is_none_or(|next| *next > c.at) {
                        c.length = 1;
                    }
                    c.from = crate::doc::tidy(c.from * k);
                    c.fade_in = to(c.fade_in);
                    c.fade_out = to(c.fade_out);
                    c.short_fades();
                    for (_, n) in &mut c.nums {
                        *n = n.stretched(k);
                    }
                    for e in &mut c.effects {
                        for (_, n) in &mut e.nums {
                            *n = n.stretched(k);
                        }
                    }
                    if let Some(t) = &mut c.tied {
                        t.set_by(to(t.by()));
                    }
                    let all = c.source().and_then(|s| seconds.iter().find(|(i, _)| i == s));
                    if let Some((_, Some(all))) = all
                        && c.length >= 1
                    {
                        c.shorten(*all);
                    }
                }
                let n = t.clips.len();
                t.clips.retain(|c| c.length >= 1);
                lost += n - t.clips.len();
                for x in &mut t.transitions {
                    x.length = to(x.length).max(2);
                }
            }
            for m in &mut p.markers {
                m.at = to(m.at);
            }
            for n in &mut p.notes {
                let n = Arc::make_mut(n);
                n.at = to(n.at);
            }
        };
        change(&mut self.main);
        for c in &mut self.comps {
            change(&mut Arc::make_mut(c).place);
        }
        self.rate = new;
        lost
    }
}

/// Finds room for many clips at once. They have to come in order of their
/// start; then each one takes about as long as there are layers.
///
/// New pictures go above the ones that were there before; among themselves
/// they share layers where they can.
pub struct Filler<'a> {
    place: &'a mut Place,
    /// In the same order as the layers.
    rows: Vec<Row>,
}

struct Row {
    id: TrackId,
    /// May something go here by itself, and by wish?
    free: bool,
    locked: bool,
    old: Arc<Track>,
    /// The first old clip that is not over yet.
    next: usize,
    from: i64,
    /// Where the last new clip ends.
    end: i64,
    new: Vec<Arc<Clip>>,
}

impl Row {
    fn of(t: &Arc<Track>) -> Self {
        Row {
            id: t.id,
            free: open(t),
            locked: t.head.locked,
            old: Arc::clone(t),
            next: 0,
            from: i64::MIN,
            end: i64::MIN,
            new: Vec::new(),
        }
    }

    /// No old clip between these moments?
    fn clear(&mut self, from: i64, to: i64) -> bool {
        let l = &self.old.clips;
        if from < self.from {
            self.next = l.partition_point(|c| c.end() <= from);
        }
        self.from = from;
        while l.get(self.next).is_some_and(|c| c.end() <= from) {
            self.next += 1;
        }
        l.get(self.next).is_none_or(|c| c.at >= to)
    }
}

impl<'a> Filler<'a> {
    pub fn new(place: &'a mut Place) -> Self {
        let rows = place.tracks.iter().map(Row::of).collect();
        Filler { place, rows }
    }

    /// The layer a clip goes on. With `only`, the wished layer or none.
    pub fn add(
        &mut self,
        kind: Kind,
        wish: Option<TrackId>,
        only: bool,
        clip: Arc<Clip>,
    ) -> Option<TrackId> {
        let (from, to) = (clip.at, clip.end());
        let wished = wish.and_then(|w| self.rows.iter().position(|r| r.id == w)).filter(|&i| {
            let r = &mut self.rows[i];
            !r.locked && r.end <= from && r.clear(from, to)
        });
        if only && wished.is_none() {
            return None;
        }
        let i = match wished.or_else(|| self.spot(kind, from, to)) {
            Some(i) => i,
            None => {
                let id = self.place.add_track(kind);
                let i = self.place.tracks.iter().position(|t| t.id == id)?;
                self.rows.insert(i, Row::of(&self.place.tracks[i]));
                i
            }
        };
        let r = &mut self.rows[i];
        r.end = to;
        r.new.push(clip);
        Some(r.id)
    }

    fn spot(&mut self, kind: Kind, from: i64, to: i64) -> Option<usize> {
        let fits = |r: &mut Row| r.free && r.end <= from && r.clear(from, to);
        if kind == Kind::Picture
            && let Some(i) = self.rows.iter().position(|r| r.id == TrackId::PICTURE)
            && fits(&mut self.rows[i])
        {
            return Some(i);
        }
        if kind.is_picture() {
            let mut best = None;
            for (i, r) in self.rows.iter_mut().enumerate() {
                if r.id.kind != Kind::Overlay {
                    continue;
                }
                if !r.clear(from, to) {
                    break;
                }
                if r.free && r.end <= from {
                    best = Some(i);
                }
            }
            return best;
        }
        let mut best: Option<usize> = None;
        for i in 0..self.rows.len() {
            if self.rows[i].id.kind == kind
                && best.is_none_or(|b| self.rows[i].id.no < self.rows[b].id.no)
                && fits(&mut self.rows[i])
            {
                best = Some(i);
            }
        }
        best
    }

    /// Lays everything on its layer.
    pub fn finish(self) {
        for (t, r) in self.place.tracks.iter_mut().zip(self.rows) {
            if !r.new.is_empty() {
                drop(r.old);
                let t = Arc::make_mut(t);
                t.clips.extend(r.new);
                t.clips.sort_by_key(|c| c.at);
            }
        }
    }
}

/// When a word is said for the `nth` time, in seconds from the clip's start.
pub fn word_at(c: &Clip, word: &str, nth: u32) -> Option<f64> {
    let want = plain_word(word);
    c.words
        .iter()
        .filter(|w| plain_word(&w.text) == want)
        .nth(nth.max(1) as usize - 1)
        .map(|w| w.at)
}

/// A word without its comma, in small letters.
pub fn plain_word(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric() || *c == '\'').flat_map(char::to_lowercase).collect()
}

/// `lake-12` is a `lake`.
pub fn base_of(id: &str) -> String {
    match id.rsplit_once('-') {
        Some((a, n)) if !a.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => a.into(),
        _ => id.into(),
    }
}

impl Track {
    /// Transitions only where two clips meet, and never longer than they are.
    pub fn fix_transitions(&mut self) {
        let clips = &self.clips;
        let mut seen: HashSet<Id> = HashSet::new();
        self.transitions.retain_mut(|x: &mut Transition| {
            let Some(i) = clips.iter().position(|c| c.id == x.between[0]) else { return false };
            let Some(b) = clips.get(i + 1) else { return false };
            let a = &clips[i];
            if b.id != x.between[1] || a.end() != b.at || !seen.insert(Arc::clone(&a.id)) {
                return false;
            }
            x.length = x.length.min(a.length.min(b.length) * 9 / 10);
            x.length >= 2
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Note, What};

    fn put(p: &mut Place, track: &str, id: &str, at: i64, length: i64) {
        let t = TrackId::read(track).unwrap();
        while p.track(t).is_none() {
            p.add_track(t.kind);
        }
        p.lay(t, Arc::new(Clip::new(id.into(), What::Source("s".into()), at, length)));
    }

    fn seen(p: &Place) -> String {
        let mut out: Vec<String> = Vec::new();
        for t in &p.tracks {
            for c in &t.clips {
                out.push(format!("{}:{}@{}+{}/{}", t.id, c.id, c.at, c.length, c.from));
            }
        }
        out.join(" ")
    }

    #[test]
    fn new_things_never_cover_old_ones() {
        let mut p = Place::empty();
        put(&mut p, "picture", "a", 0, 100);
        put(&mut p, "overlay", "b", 50, 20);
        let new = |id: &str, at, l| Arc::new(Clip::new(id.into(), What::Source("s".into()), at, l));
        assert_eq!(p.add(Kind::Picture, None, new("c", 100, 10)).to_string(), "picture");
        assert_eq!(p.add(Kind::Picture, None, new("d", 0, 10)).to_string(), "overlay");
        // Above what is there: not under `b`, although overlay 1 is free from 70.
        assert_eq!(p.add(Kind::Overlay, None, new("e", 60, 40)).to_string(), "overlay 2");
        assert_eq!(p.add(Kind::Overlay, None, new("f", 0, 100)).to_string(), "overlay 3");
        // The layer somebody wishes, when it is free there.
        let two = TrackId::read("overlay 2");
        assert_eq!(p.add(Kind::Overlay, two, new("g", 100, 5)).to_string(), "overlay 2");
        let names: Vec<String> = p.tracks.iter().map(|t| t.id.to_string()).collect();
        assert_eq!(names[2..6], ["overlay 3", "overlay 2", "overlay", "picture"]);
    }

    #[test]
    fn many_at_once_share_layers() {
        let mut p = Place::empty();
        put(&mut p, "picture", "a", 0, 100);
        put(&mut p, "overlay", "b", 50, 20);
        let new = |n: i64| {
            let id = format!("n{n}").into();
            Arc::new(Clip::new(id, What::Source("s".into()), n * 5, 12))
        };
        let mut f = Filler::new(&mut p);
        let on: Vec<String> = (0..14)
            .map(|n| f.add(Kind::Overlay, None, false, new(n)).unwrap().to_string())
            .collect();
        // Three share the time: three layers, one more above `b` while it is there.
        assert_eq!(on[..4], ["overlay", "overlay 2", "overlay 3", "overlay"]);
        assert!(on[8..].iter().all(|l| l != "overlay"), "{on:?}");
        assert_eq!(f.add(Kind::Overlay, Some(TrackId::PICTURE), true, new(14)), None);
        f.finish();
        assert_eq!(p.top(Kind::Overlay), 4);
        assert_eq!(p.count(), 16);
        for t in &p.tracks {
            assert!(t.clips.windows(2).all(|w| w[0].end() <= w[1].at), "{}", t.id);
        }
    }

    #[test]
    fn taking_time_out_of_every_layer() {
        let mut p = Place::empty();
        put(&mut p, "picture", "before", 0, 40);
        put(&mut p, "picture", "inside", 40, 20);
        put(&mut p, "picture", "later", 60, 30);
        put(&mut p, "titles", "spans", 30, 60);
        put(&mut p, "overlay", "tail", 20, 25);
        put(&mut p, "overlay", "head", 55, 25);
        p.remove_time(40, 60, &HashSet::new(), Rate::USUAL);
        assert_eq!(
            seen(&p),
            "titles:spans@30+40/0 overlay:tail@20+20/0 overlay:head@40+20/5 \
             picture:before@0+40/0 picture:later@40+30/0"
        );
        p.insert_time(40, 20, &HashSet::new());
        assert_eq!(p.clip("later").unwrap().at, 60);
        assert_eq!(p.clip("spans").unwrap().at, 30);
    }

    #[test]
    fn a_split_keeps_links_transitions_and_notes() {
        let mut p = Place::empty();
        put(&mut p, "picture", "lake", 0, 60);
        put(&mut p, "picture", "canoe", 60, 60);
        put(&mut p, "voice", "v", 10, 40);
        let x = Transition {
            id: "t".into(),
            between: ["lake".into(), "canoe".into()],
            kind: "dissolve".into(),
            length: 12,
            extra: vec![],
        };
        p.track_mut(TrackId::PICTURE).unwrap().transitions.push(x);
        p.clip_mut("v").unwrap().link = Some("l".into());
        let mut ids = Ids { next: 7 };
        let made = p.split(30, None, &mut ids, Rate::USUAL);
        assert_eq!(made.iter().map(|m| &**m).collect::<Vec<_>>(), ["lake-7", "v-8"]);
        assert_eq!(p.clip("lake").unwrap().length, 30);
        assert_eq!(p.clip("lake-7").unwrap().from, 30.0);
        assert_eq!(p.track(TrackId::PICTURE).unwrap().transitions[0].between[0], "lake-7".into());
        assert_eq!(p.clip("v-8").unwrap().link.as_deref(), Some("link-9"));
        assert_eq!(p.clip("v").unwrap().link.as_deref(), Some("l"));
        // At an edge there is nothing to cut.
        assert!(p.split(60, None, &mut ids, Rate::USUAL).is_empty());
    }

    #[test]
    fn a_note_stays_with_its_picture() {
        let mut p = Place::empty();
        put(&mut p, "picture", "lake", 10, 60);
        let note =
            |at: i64| Note { id: "n".into(), clip: Some("lake".into()), at, ..Note::default() };
        p.notes = vec![Arc::new(note(30))];
        let when = |p: &Place| (p.when(&p.notes[0]), p.notes[0].clip.clone().unwrap().to_string());
        assert_eq!(when(&p), (40, "lake".into()));
        // Its start is trimmed: the same picture is still at 40.
        p.cut_head("lake", 12, Rate::USUAL);
        assert_eq!(when(&p), (40, "lake".into()));
        // Trimmed beyond it, and back again.
        p.cut_head("lake", 25, Rate::USUAL);
        assert_eq!(when(&p), (47, "lake".into()));
        p.cut_head("lake", -37, Rate::USUAL);
        assert_eq!((p.clip("lake").unwrap().at, when(&p).0), (10, 40));
        // The end is cut off before it.
        p.clip_mut("lake").unwrap().cut_tail(40);
        assert_eq!(when(&p).0, 29);
        p.clip_mut("lake").unwrap().cut_tail(-40);
        // Something is laid over a part of the clip: it goes with the half
        // that has the picture.
        let mut q = p.clone();
        let mut ids = Ids { next: 7 };
        q.carve(TrackId::PICTURE, 20, 30, &mut ids, Rate::USUAL);
        assert_eq!(when(&q), (40, "lake-7".into()));
        let mut q = p.clone();
        q.carve(TrackId::PICTURE, 0, 30, &mut ids, Rate::USUAL);
        assert_eq!(when(&q), (40, "lake".into()));
        // Time is taken out before it, over the start of its clip.
        p.remove_time(5, 20, &HashSet::new(), Rate::USUAL);
        assert_eq!(when(&p), (25, "lake".into()));
    }

    #[test]
    fn tied_clips_follow_and_keep_their_distance() {
        let mut p = Place::empty();
        put(&mut p, "voice", "v", 10, 40);
        put(&mut p, "effects", "hit", 55, 10);
        p.clip_mut("hit").unwrap().tied = Some(Tie::After { clip: "v".into(), by: 5 });
        let old = p.clone();
        p.clip_mut("v").unwrap().at = 30;
        p.settle(Some(&old), Rate::USUAL);
        assert_eq!(p.clip("hit").unwrap().at, 75);
        // Moved by hand: from now on it is that far away.
        let old = p.clone();
        p.clip_mut("hit").unwrap().at = 90;
        p.settle(Some(&old), Rate::USUAL);
        assert_eq!(p.clip("hit").unwrap().tied, Some(Tie::After { clip: "v".into(), by: 20 }));
        // What it hung on is gone: it stays where it is.
        let old = p.clone();
        p.take(&HashSet::from(["v".into()]));
        p.settle(Some(&old), Rate::USUAL);
        assert_eq!((p.clip("hit").unwrap().at, &p.clip("hit").unwrap().tied), (90, &None));
    }

    #[test]
    fn layers_go_and_get_their_numbers() {
        let mut p = Place::empty();
        put(&mut p, "titles", "a", 0, 5);
        put(&mut p, "titles 2", "b", 0, 5);
        put(&mut p, "titles 3", "c", 0, 5);
        assert!(p.drop_track(TrackId::read("titles 2").unwrap()));
        assert_eq!(p.find("c").map(|(t, _)| p.tracks[t].id.to_string()).unwrap(), "titles 2");
        p.take(&HashSet::from(["c".into()]));
        p.tidy_tracks();
        assert_eq!(p.top(Kind::Titles), 1);
        p.drop_track(TrackId::read("titles").unwrap());
        assert_eq!((p.top(Kind::Titles), p.count()), (1, 0));
        assert_eq!(slug("Dusk Camp!"), "dusk-camp");
        assert_eq!(slug("日本"), "clip");
        assert_eq!(base_of("lake-12"), "lake");
        assert_eq!(base_of("lake-side"), "lake-side");
    }
}
