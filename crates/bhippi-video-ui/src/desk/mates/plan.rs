//! What a hand would do for what an agent has done: trimming is a pull at an
//! end, a title is brought from the shelves, a grade is a knob that turns,
//! and twelve subtitles are one sweep (`docs/video-plan.md` §13.4). Nothing
//! here knows where things are on the screen, or what time it is.

use std::collections::HashMap;

use bhippi_film::live::Does;
use bhippi_video::{Clip, Id, Kind, Place, Said, TrackId, Video, What};

use super::change::{Change, Number, between};
use crate::cut::Act;
use crate::library::Shelf;

/// So many movements one after the other; more become one sweep.
const FEW: usize = 3;
/// A sweep takes so long at least and at most, in seconds, and so much longer
/// for each clip.
const SWEEP: [f32; 2] = [0.4, 1.15];
const EACH: f32 = 0.05;

/// Where a pointer goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Spot {
    /// On a clip, so much of the way from its start to its end.
    Clip(Id, f32),
    /// The last end of a clip, or its first.
    End { clip: Id, last: bool },
    /// A moment on a layer.
    Moment(f64, TrackId),
    /// The name of a layer.
    Layer(TrackId),
    /// A moment on the ruler.
    Ruler(f64),
    /// The sign that opens a shelf.
    Shelf(Shelf),
    /// In the picture, from 0 to 1.
    Picture([f32; 2]),
    /// Where the files are shown that are being made.
    Corner,
}

/// What it does there.
#[derive(Debug, Clone, PartialEq)]
pub enum Hand {
    /// It only looks.
    Stands,
    Taps,
    /// It lets go of something it has brought.
    Drops {
        name: String,
        kind: Kind,
    },
    /// It holds on to a clip while that moves.
    Pulls,
    /// It runs along, and what it passes appears.
    Sweeps(Spot),
    Turns(Number),
    Types(String),
    /// It chooses something by its name.
    Chooses {
        what: String,
        now: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Move {
    pub to: Spot,
    pub hand: Hand,
    /// So long it is busy once it is there, in seconds.
    pub lasts: f32,
    /// What it does, for people: `adding a title`.
    pub says: String,
    /// The clips that change when it is there, each with the part of the time
    /// after which it does.
    pub clips: Vec<(Id, f32)>,
    /// The moment at which one sees best what was done.
    pub seen: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// The comp it all happens in. None: the main timeline.
    pub comp: Option<Id>,
    pub moves: Vec<Move>,
}

fn go(to: Spot, hand: Hand, lasts: f32, says: impl Into<String>) -> Move {
    Move { to, hand, lasts, says: says.into(), clips: Vec::new(), seen: None }
}

/// The movements for one step.
pub fn plan(act: &Act) -> Plan {
    let Some(last) = act.said.last() else { return taken_back(act) };
    let comp = last.place.clone();
    let both = Both::of(act, comp.as_ref());
    let mut groups: Vec<Group> = Vec::new();
    for said in act.said.iter().filter(|s| s.place == comp) {
        match groups.iter_mut().find(|g| g.command == said.command) {
            Some(g) => g.add(said),
            None => {
                let mut g = Group { command: said.command, ..Group::default() };
                g.add(said);
                groups.push(g);
            }
        }
    }
    // Making a file known is seen when something is done with it.
    if groups.iter().any(|g| !g.clips.is_empty()) {
        groups.retain(|g| !g.command.starts_with("source_"));
    }
    let mut moves: Vec<Move> = groups.iter().flat_map(|g| both.moves(g)).collect();
    // A first cut is one thing, however it was put together.
    let first = both.was.is_empty() && moves.len() > 1;
    if first || moves.len() > FEW {
        moves = vec![both.at_once(&groups)];
    }
    Plan { comp, moves }
}

/// Everything one kind of command did in this step.
#[derive(Default)]
struct Group {
    command: &'static str,
    clips: Vec<Id>,
    gone: Vec<Id>,
}

impl Group {
    fn add(&mut self, said: &Said) {
        let new = |all: &Vec<Id>, id: &&Id| !all.contains(id);
        let clips: Vec<Id> = said.clips.iter().filter(|c| new(&self.clips, c)).cloned().collect();
        self.clips.extend(clips);
        self.gone.extend(said.gone.iter().cloned());
    }
}

/// A place in the video before and after.
struct Both<'a> {
    videos: [&'a Video; 2],
    was: Place,
    now: Place,
}

type Found<'a> = Option<(TrackId, &'a Clip)>;

fn find<'a>(place: &'a Place, id: &str) -> Found<'a> {
    let (t, i) = place.find(id)?;
    Some((place.tracks[t].id, &place.tracks[t].clips[i]))
}

impl<'a> Both<'a> {
    fn of(act: &'a Act, comp: Option<&Id>) -> Self {
        let place = |v: &Video| v.place(comp.map(|c| &**c)).cloned().unwrap_or_default();
        Self { videos: [&act.was, &act.now], was: place(&act.was), now: place(&act.now) }
    }

    fn change(&self, id: &Id) -> Option<(Change, TrackId, &Clip)> {
        match (find(&self.was, id), find(&self.now, id)) {
            (None, Some((t, c))) => Some((Change::Born, t, c)),
            (Some((t, c)), None) => Some((Change::Gone, t, c)),
            (Some((from, old)), Some((t, c))) => {
                let rate = self.videos[1].rate;
                Some((between(old, c, t.kind, from != t, rate)?, t, c))
            }
            (None, None) => None,
        }
    }

    fn name(&self, clip: &Clip) -> String {
        self.videos[1].label(clip).to_string()
    }

    fn moves(&self, g: &Group) -> Vec<Move> {
        let ids: Vec<&Id> = g.clips.iter().chain(&g.gone).collect();
        let changed: Vec<_> = ids.iter().filter_map(|id| self.change(id)).collect();
        if let Some(own) = self.of_command(g, &changed) {
            return own;
        }
        if changed.len() > FEW {
            return vec![self.sweep(g.command, &changed)];
        }
        let says = |t: &TrackId, c: &Clip| says(g.command, 1, Some((t.kind, c)));
        changed.iter().map(|(what, t, c)| self.one(what, *t, c, says(t, c))).collect()
    }

    /// What is done to one clip.
    fn one(&self, what: &Change, track: TrackId, c: &Clip, says: String) -> Move {
        let at = |part: f32| Spot::Clip(c.id.clone(), part);
        let middle = c.at + c.length / 2;
        let (mut m, seen) = match what {
            Change::Born => {
                let hand = Hand::Drops { name: self.name(c), kind: track.kind };
                (go(at(0.0), hand, 0.2, says), middle)
            }
            Change::Gone => {
                // It is not there any more when somebody looks for it.
                let there = Spot::Moment(middle as f64, track);
                (go(there, Hand::Taps, 0.16, says), c.at)
            }
            Change::Moved(_) => (go(at(0.3), Hand::Pulls, 0.42, says), middle),
            Change::Pulled { last } => {
                let to = Spot::End { clip: c.id.clone(), last: *last };
                let seen = if *last { c.end() - 1 } else { c.at };
                (go(to, Hand::Pulls, 0.42, says), seen)
            }
            Change::Words(text) => {
                let long = (0.25 + text.chars().count() as f32 * 0.03).min(0.8);
                (go(at(0.2), Hand::Types(text.clone()), long, says), middle)
            }
            Change::Named { what, now } => {
                let hand = Hand::Chooses { what: what.clone(), now: now.clone() };
                (go(at(0.5), hand, 0.4, says), middle)
            }
            Change::Number(n) => {
                let part = n.at as f32 / c.length.max(1) as f32;
                let says = turning(n, track.kind).unwrap_or(says);
                let seen = (c.at + n.at).min(c.end() - 1);
                (go(at(part), Hand::Turns(n.clone()), 0.5, says), seen)
            }
            Change::Other => (go(at(0.5), Hand::Taps, 0.16, says), middle),
        };
        m.clips = vec![(c.id.clone(), 0.0)];
        m.seen = Some(seen);
        m
    }

    /// Runs along everything that has changed, from the first to the last.
    fn sweep(&self, command: &str, all: &[(Change, TrackId, &Clip)]) -> Move {
        let kinds = all.iter().map(|(_, t, _)| t.kind);
        let same = kinds.clone().all(|k| Some(k) == all.first().map(|a| a.1.kind));
        let first = all.first().map(|(_, t, c)| (t.kind, *c)).filter(|_| same);
        // The same number at each of them.
        let number = |c: &Change| match c {
            Change::Number(n) => Some(n.name),
            _ => None,
        };
        let name = all.first().and_then(|a| number(&a.0));
        let name = name.filter(|name| all.iter().all(|a| number(&a.0) == Some(name)));
        let these = many(first.map(|f| f.0), all.len());
        let words = name.filter(|n| !n.is_empty()).map(|name| turning_all(name, &these));
        self.along(all, words.unwrap_or_else(|| says(command, all.len(), first)))
    }

    fn along(&self, all: &[(Change, TrackId, &Clip)], says: String) -> Move {
        let from = all.iter().map(|a| a.2.at).min().unwrap_or(0);
        let to = all.iter().map(|a| a.2.at).max().unwrap_or(from);
        // Along the layer that has most of it.
        let mut many: HashMap<TrackId, usize> = HashMap::new();
        all.iter().for_each(|a| *many.entry(a.1).or_default() += 1);
        let most = many.into_iter().max_by_key(|(t, n)| (*n, std::cmp::Reverse(t.no)));
        let track = most.map_or(TrackId::PICTURE, |(t, _)| t);
        let lasts = (0.25 + all.len() as f32 * EACH).clamp(SWEEP[0], SWEEP[1]);
        let long = (to - from).max(1) as f32;
        let part = |c: &Clip| ((c.at - from) as f32 / long).clamp(0.0, 1.0);
        let [a, b] = [from, to].map(|at| Spot::Moment(at as f64, track));
        let mut m = go(a, Hand::Sweeps(b), lasts, says);
        m.clips = all.iter().map(|(_, _, c)| (c.id.clone(), part(c))).collect();
        m.seen = Some(from);
        m
    }

    /// Too much for one movement after the other.
    fn at_once(&self, groups: &[Group]) -> Move {
        let ids = groups.iter().flat_map(|g| g.clips.iter().chain(&g.gone));
        let all: Vec<_> = ids.filter_map(|id| self.change(id)).collect();
        let new = all.iter().filter(|a| a.0 == Change::Born).count();
        let says = if self.was.is_empty() {
            "putting it together".into()
        } else if new == all.len() {
            format!("adding {}", many(None, new))
        } else {
            format!("changing {}", many(None, all.len()))
        };
        if all.is_empty() {
            return go(Spot::Picture([0.5; 2]), Hand::Taps, 0.2, "setting it up");
        }
        self.along(&all, says)
    }

    /// Commands that are not about what clips look like afterwards.
    fn of_command(&self, g: &Group, all: &[(Change, TrackId, &Clip)]) -> Option<Vec<Move>> {
        let one = |to: Spot, says: String| Some(vec![go(to, Hand::Taps, 0.16, says)]);
        let words = || says(g.command, all.len(), all.first().map(|a| (a.1.kind, a.2)));
        match g.command {
            "clip_split" | "subtitle_split" if all.len() <= FEW => {
                let new: Vec<_> = all.iter().filter(|a| a.0 == Change::Born).collect();
                // One cut goes through everything that lies there.
                let same = |a: &[&(Change, TrackId, &Clip)]| a.iter().all(|b| b.2.at == a[0].2.at);
                let cuts = if same(&new) { new.chunks(new.len().max(1)) } else { new.chunks(1) };
                let cut = |some: &[&(Change, TrackId, &Clip)]| {
                    let (_, t, c) = some.iter().min_by_key(|a| a.1.kind != Kind::Picture)?;
                    let first = (some.len() == 1).then_some((t.kind, *c));
                    let words = says(g.command, some.len(), first);
                    let mut m = go(Spot::Moment(c.at as f64, *t), Hand::Taps, 0.14, words);
                    m.clips = some.iter().map(|a| (a.2.id.clone(), 0.0)).collect();
                    m.seen = Some(c.at);
                    Some(m)
                };
                Some(cuts.filter_map(cut).collect())
            }
            "comp_make" => {
                let (.., c) = all.iter().find(|a| matches!(a.2.what, What::Comp(_)))?;
                let mut m = go(Spot::Clip(c.id.clone(), 0.1), Hand::Taps, 0.2, words());
                m.clips = all.iter().map(|a| (a.2.id.clone(), 0.0)).collect();
                m.seen = Some(c.at + c.length / 2);
                Some(vec![m])
            }
            c if c.starts_with("transition_") => Some(self.ways(words())),
            "gap_close" => {
                let (at, track) = self.first_moved()?;
                let mut m = go(Spot::Moment(at as f64, track), Hand::Taps, 0.3, words());
                m.seen = Some(at);
                Some(vec![m])
            }
            c if c.starts_with("marker_") => {
                let at = self.marker()?;
                one(Spot::Ruler(at as f64), words())
            }
            c if c.starts_with("note_") => {
                let at = self.note()?;
                one(Spot::Ruler(at as f64), words())
            }
            c if c.starts_with("track_") || c == "sound_duck" => {
                one(Spot::Layer(self.layer(c)), words())
            }
            c if c.starts_with("source_") => one(Spot::Shelf(Shelf::Media), words()),
            "subtitles_style" => one(Spot::Picture([0.5, 0.86]), words()),
            "video_set" | "frame_to" => one(Spot::Picture([0.5; 2]), words()),
            _ if !all.is_empty() => None,
            // Nothing to see of it on the timeline.
            _ => one(Spot::Picture([0.5; 2]), words()),
        }
    }

    /// The cuts whose transitions are other ones now.
    fn ways(&self, says: String) -> Vec<Move> {
        let all = |p: &Place| {
            let mut all = Vec::new();
            for t in &p.tracks {
                for q in &t.transitions {
                    let cut = t.clips.iter().find(|c| c.id == q.between[0]).map(|c| c.end());
                    all.extend(cut.map(|cut| (q.clone(), t.id, cut)));
                }
            }
            all
        };
        let (was, now) = (all(&self.was), all(&self.now));
        let mut other: Vec<_> = now.iter().filter(|n| !was.contains(n)).collect();
        let gone = |w: &&_| {
            let (q, ..): &(bhippi_video::Transition, TrackId, i64) = w;
            !now.iter().any(|n| n.0.id == q.id)
        };
        other.extend(was.iter().filter(gone));
        other.sort_by_key(|o| o.2);
        let one = |(q, t, cut): &&(bhippi_video::Transition, TrackId, i64)| {
            let mut m = go(Spot::Moment(*cut as f64, *t), Hand::Taps, 0.18, says.clone());
            m.clips = vec![(q.id.clone(), 0.0)];
            m.seen = Some(*cut);
            m
        };
        let (Some(first), Some(last)) = (other.first(), other.last()) else { return Vec::new() };
        if other.len() <= FEW {
            return other.iter().map(one).collect();
        }
        let (from, long) = (first.2, (last.2 - first.2).max(1) as f32);
        let lasts = (0.25 + other.len() as f32 * EACH * 1.6).clamp(SWEEP[0], SWEEP[1]);
        let end = Spot::Moment(last.2 as f64, last.1);
        let says = format!("{} at {} cuts", says, other.len());
        let mut m = go(Spot::Moment(from as f64, first.1), Hand::Sweeps(end), lasts, says);
        m.clips =
            other.iter().map(|(q, _, cut)| (q.id.clone(), (cut - from) as f32 / long)).collect();
        m.seen = Some(from);
        vec![m]
    }

    /// Where the first clip was that lies somewhere else now.
    fn first_moved(&self) -> Option<(i64, TrackId)> {
        let now: HashMap<&Id, i64> = self.now.clips().map(|(_, c)| (&c.id, c.at)).collect();
        let moved = self.was.clips().filter(|(_, c)| now.get(&c.id).is_some_and(|at| *at != c.at));
        moved.map(|(t, c)| (c.at, t)).min_by_key(|(at, t)| (*at, t.kind != Kind::Picture))
    }

    fn marker(&self) -> Option<i64> {
        let other =
            |a: &Place, b: &Place| a.markers.iter().find(|m| !b.markers.contains(m)).map(|m| m.at);
        other(&self.now, &self.was).or_else(|| other(&self.was, &self.now))
    }

    fn note(&self) -> Option<i64> {
        let other =
            |a: &Place, b: &Place| a.notes.iter().find(|n| !b.notes.contains(n)).map(|n| a.when(n));
        other(&self.now, &self.was).or_else(|| other(&self.was, &self.now))
    }

    /// The layer whose head is another one now.
    fn layer(&self, command: &str) -> TrackId {
        let known = |t: &TrackId| self.was.track(*t).map(|t| &t.head);
        let other = self.now.tracks.iter().find(|t| known(&t.id) != Some(&t.head));
        let usual = if command == "sound_duck" { Kind::Music } else { Kind::Picture };
        let first = || self.now.tracks.iter().find(|t| t.id.kind == usual);
        other.or_else(first).map_or(TrackId::PICTURE, |t| t.id)
    }
}

/// Steps that were taken back: one movement over all of it.
fn taken_back(act: &Act) -> Plan {
    let of = |v: &Video, id: &Id| v.clip(id).map(|(comp, _)| comp.cloned());
    let comp = act.clips.iter().find_map(|id| of(&act.now, id).or_else(|| of(&act.was, id)));
    let comp = comp.flatten();
    let both = Both::of(act, comp.as_ref());
    let all: Vec<_> = act.clips.iter().filter_map(|id| both.change(id)).collect();
    let says = "taking it back".to_string();
    let moves = match &all[..] {
        [] => vec![go(Spot::Picture([0.5; 2]), Hand::Taps, 0.2, says)],
        [(what, t, c)] => vec![both.one(what, *t, c, says)],
        _ => vec![both.along(&all, says)],
    };
    Plan { comp, moves }
}

/// The movement of somebody who only looks or listens.
pub fn looks(does: &Does, video: &Video) -> Plan {
    let ruler = |at: i64| Spot::Ruler(at as f64);
    let along = |from: i64, to: i64, lasts: f32, says: &str| {
        let hand = if to > from { Hand::Sweeps(ruler(to)) } else { Hand::Stands };
        let mut m = go(ruler(from), hand, lasts, says);
        m.seen = Some(from);
        m
    };
    let end = video.main.end();
    let (comp, one) = match does {
        Does::Reads => (None, along(0, 0, 0.1, "looking at the timeline")),
        Does::Checks => (None, along(0, end, 1.1, "looking for mistakes")),
        Does::Looks { comp, at } => {
            let (from, to) = (at.iter().min().copied(), at.iter().max().copied());
            let (from, to) = (from.unwrap_or(0), to.unwrap_or(0));
            let lasts = if from == to { 0.1 } else { 0.9 };
            (comp.clone(), along(from, to, lasts, "looking at the picture"))
        }
        Does::Listens { comp, from, to } => (comp.clone(), along(*from, *to, 1.0, "listening")),
        Does::Exports => (None, go(Spot::Corner, Hand::Taps, 0.2, "making the files")),
    };
    Plan { comp, moves: vec![one] }
}

// ------------------------------------------------------------------ words

/// So many of what is on such a layer.
fn many(kind: Option<Kind>, n: usize) -> String {
    let [one, more] = match kind {
        Some(Kind::Subtitles) => ["a subtitle", "subtitles"],
        Some(Kind::Titles) => ["a title", "titles"],
        Some(Kind::Overlay) => ["a layer", "layers"],
        Some(Kind::Picture) => ["a shot", "shots"],
        Some(Kind::Voice) => ["a voice", "voices"],
        Some(Kind::Music) => ["music", "pieces of music"],
        Some(Kind::Effects) => ["a sound", "sounds"],
        None => ["a clip", "clips"],
    };
    if n == 1 { one.into() } else { format!("{n} {more}") }
}

/// What a command does, as somebody would say it of a person.
fn says(command: &str, n: usize, first: Option<(Kind, &Clip)>) -> String {
    let look = first.is_some_and(|(_, c)| matches!(c.what, What::Layer));
    let these = match first {
        Some(_) if look && n == 1 => "a look".into(),
        Some(_) if look => format!("{n} looks"),
        first => many(first.map(|f| f.0), n.max(1)),
    };
    match command {
        "clip_add"
        | "title_add"
        | "layer_add"
        | "subtitle_add"
        | "subtitles_from_text"
        | "subtitles_import"
        | "source_add" => match command {
            "source_add" => "adding a file".into(),
            _ => format!("adding {these}"),
        },
        "clip_copy" => format!("copying {these}"),
        "clip_remove" | "words_cut" => format!("removing {these}"),
        "clip_trim" => format!("trimming {these}"),
        "clip_split" | "subtitle_split" => format!("cutting {these} in two"),
        "clip_slip" => "choosing another part".into(),
        "clip_move" | "clip_slide" => format!("moving {these}"),
        "clip_roll" => "moving the cut".into(),
        "clip_replace" => "putting another file in".into(),
        "clip_freeze" => "freezing the picture".into(),
        "clip_reverse" => "playing it backwards".into(),
        "gap_close" => "closing a gap".into(),
        "speed_set" => "changing the speed".into(),
        "key_set" | "key_remove" | "motion_add" => format!("animating {these}"),
        "effect_add" => "adding an effect".into(),
        "effect_remove" => "removing an effect".into(),
        "transition_add" => "adding a transition".into(),
        "transition_remove" => "removing a transition".into(),
        "transition_set" => "changing a transition".into(),
        "comp_make" => "making a comp".into(),
        "comp_unpack" => "taking a comp apart".into(),
        "subtitle_merge" => "joining subtitles".into(),
        "subtitles_style" => "styling the subtitles".into(),
        "sound_duck" => "making room for the voice".into(),
        "marker_add" | "marker_set" => "setting a marker".into(),
        "marker_remove" => "removing a marker".into(),
        "note_add" => "leaving a note".into(),
        "note_done" => "answering a note".into(),
        "note_remove" => "removing a note".into(),
        "frame_to" => "changing the shape".into(),
        "video_set" => "setting it up".into(),
        c if c.starts_with("track_") => "arranging the layers".into(),
        c if c.starts_with("source_") => "looking through the files".into(),
        c if c.starts_with("comp_") => "arranging the comps".into(),
        _ => format!("changing {these}"),
    }
}

/// What it does when it turns this number.
fn turning(n: &Number, kind: Kind) -> Option<String> {
    Some(match n.name {
        "Left, right" | "Up, down" if kind.is_sound() => "moving the sound".into(),
        "Left, right" | "Up, down" => "moving it in the picture".into(),
        "Speed" => "changing the speed".into(),
        "Fade in" => "fading it in".into(),
        "Fade out" => "fading it out".into(),
        "Turn" => "turning it".into(),
        name if !name.is_empty() => format!("setting the {}", name.to_lowercase()),
        _ => return None,
    })
}

/// The same for all of these: `4 sounds`.
fn turning_all(name: &str, these: &str) -> String {
    match name {
        "Left, right" | "Up, down" => format!("moving {these}"),
        "Speed" => format!("changing the speed of {these}"),
        "Fade in" => format!("fading in {these}"),
        "Fade out" => format!("fading out {these}"),
        "Turn" => format!("turning {these}"),
        name => format!("setting the {} of {these}", name.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{Facts, Rate, Who, World, run};

    use super::*;

    struct Files;
    impl World for Files {
        fn file(&self, path: &str) -> Result<(String, Facts), String> {
            let sound = path.ends_with(".wav");
            let picture = (!sound).then_some([1920, 1080]);
            Ok((path.into(), Facts { seconds: Some(60.0), picture, sound }))
        }
    }

    const FILM: &str = "clip_add lake.mp4 length=4 id=lake\n\
        clip_add forest.mp4 length=5 id=forest\n\
        clip_add camp.mp4 length=6 id=camp\n\
        clip_add music.wav id=mus\n\
        title_add \"Hello\" at=2 length=3 id=hello\n";

    fn begun() -> Arc<Video> {
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        run(&empty, &Files, FILM).unwrap_or_else(|e| panic!("{}", e.message)).video
    }

    fn act(was: &Arc<Video>, text: &str) -> Act {
        let done = run(was, &Files, text).unwrap_or_else(|e| panic!("{text}: {}", e.message));
        let clips = done.said.iter().flat_map(|s| s.clips.clone()).collect();
        let who = Who::new("chat-1/2", "Venus");
        Act { who, label: done.label, said: done.said, clips, was: was.clone(), now: done.video }
    }

    fn moves(text: &str) -> Vec<Move> {
        plan(&act(&begun(), text)).moves
    }

    fn one(text: &str) -> Move {
        let mut all = moves(text);
        assert_eq!(all.len(), 1, "{text}: {all:#?}");
        all.remove(0)
    }

    fn picture() -> TrackId {
        TrackId::PICTURE
    }

    #[test]
    fn a_new_title_is_brought() {
        let m = one("title_add \"Camp\" at=9 length=2 id=low");
        assert_eq!(m.to, Spot::Clip("low".into(), 0.0));
        assert_eq!(m.hand, Hand::Drops { name: "Camp".into(), kind: Kind::Titles });
        assert_eq!((&*m.says, m.seen), ("adding a title", Some(300)));
        assert_eq!(m.clips, [("low".into(), 0.0)]);
        // Making its file known is not a movement of its own.
        let bird = "source_add file=bird.wav id=bird\n\
             clip_add bird at=1 length=2 track=effects id=b1";
        let m = one(bird);
        assert_eq!(&*m.says, "adding a sound");
    }

    #[test]
    fn an_end_is_pulled() {
        let m = one("clip_trim forest length=3 ripple=true");
        assert_eq!(m.to, Spot::End { clip: "forest".into(), last: true });
        assert_eq!((&m.hand, &*m.says), (&Hand::Pulls, "trimming a shot"));
        assert_eq!(m.seen, Some(4 * 30 + 3 * 30 - 1));
        let m = one("clip_trim hello start=2.5");
        assert_eq!(m.to, Spot::End { clip: "hello".into(), last: false });
        assert_eq!((&*m.says, m.seen), ("trimming a title", Some(60 + 75)));
    }

    #[test]
    fn a_clip_is_carried_to_another_place() {
        let m = one("clip_move hello to=8");
        assert_eq!((&m.to, &m.hand), (&Spot::Clip("hello".into(), 0.3), &Hand::Pulls));
        assert_eq!(&*m.says, "moving a title");
    }

    #[test]
    fn numbers_are_knobs_and_words_are_typed() {
        let m = one("clip_set forest scale=1.4");
        let Hand::Turns(n) = &m.hand else { panic!("{m:?}") };
        assert_eq!((n.name, n.write(0.0), n.write(1.0)), ("Size", "100%".into(), "140%".into()));
        assert_eq!(&*m.says, "setting the size");
        let m = one("clip_set hello text=\"Good evening\"");
        assert_eq!((m.hand, &*m.says), (Hand::Types("Good evening".into()), "changing a title"));
        let m = one("clip_set forest look=ember");
        let Hand::Chooses { what, now } = &m.hand else { panic!("{m:?}") };
        assert_eq!((&**what, &**now), ("Look", "Ember"));
        let m = one("effect_add forest glow amount=0.6");
        let Hand::Turns(n) = &m.hand else { panic!("{m:?}") };
        assert_eq!((n.name, n.write(0.0), n.write(1.0)), ("Glow", "0%".into(), "60%".into()));
        // It is shown where it is furthest away from how it was.
        let m = one("key_set forest at=4 opacity=1\nkey_set forest at=6.5 opacity=0.2");
        let Hand::Turns(n) = &m.hand else { panic!("{m:?}") };
        assert_eq!((n.name, m.seen), ("Opacity", Some(195)));
    }

    #[test]
    fn a_cut_is_where_it_is() {
        // The music under it is cut there as well: that is one press.
        let m = one("clip_split at=6");
        assert_eq!((&m.to, &m.hand), (&Spot::Moment(180.0, picture()), &Hand::Taps));
        assert_eq!((m.clips.len(), &*m.says), (2, "cutting 2 clips in two"));
        assert_eq!(one("clip_split at=1 clip=lake").says, "cutting a shot in two");
        assert_eq!(moves("clip_split at=1 clip=lake\nclip_split at=6 clip=forest").len(), 2);
        let m = one("transition_add dissolve after=lake length=0.6");
        assert_eq!((&m.to, m.seen), (&Spot::Moment(120.0, picture()), Some(120)));
        assert_eq!(&*m.says, "adding a transition");
        assert_eq!(m.clips.len(), 1);
        let m = one("clip_remove forest close=true");
        assert_eq!((&m.to, &*m.says), (&Spot::Moment(195.0, picture()), "removing a shot"));
    }

    #[test]
    fn many_things_are_one_sweep() {
        let text = "subtitles_from_text at=0 until=14 text=\"\"\"One\nTwo\nThree\nFour\nFive\"\"\"";
        let m = one(text);
        let Hand::Sweeps(to) = &m.hand else { panic!("{m:?}") };
        assert_eq!((&*m.says, m.clips.len()), ("adding 5 subtitles", 5));
        assert!(matches!((&m.to, to), (Spot::Moment(a, _), Spot::Moment(b, _)) if a < b));
        let parts: Vec<f32> = m.clips.iter().map(|c| c.1).collect();
        assert!(parts[0] == 0.0 && parts[4] == 1.0 && parts.is_sorted(), "{parts:?}");
        // The same number at all of them has its name.
        let all = "clip_split at=1 clip=lake\nclip_split at=5 clip=forest";
        let v = act(&begun(), all).now;
        let ids: Vec<String> =
            v.main.of_kind(Kind::Picture).iter().map(|(_, c)| c.id.to_string()).collect();
        let m = plan(&act(&v, &format!("clip_set clip=[{}] opacity=0.5", ids.join(", "))));
        assert_eq!(&*m.moves[0].says, "setting the opacity of 5 shots");
        // Four different things are one movement, too: nobody could follow.
        let m = one("title_add \"A\" at=7 length=1\nclip_trim camp length=3\n\
             clip_set forest scale=1.2\nclip_split at=1 clip=lake");
        assert!(matches!(m.hand, Hand::Sweeps(_)) && m.says.starts_with("changing "), "{m:?}");
        // But three are three.
        let three = "title_add \"A\" at=7 length=1\nclip_trim camp length=3\n\
             clip_set forest scale=1.2";
        assert_eq!(moves(three).len(), 3);
    }

    #[test]
    fn the_first_cut_is_put_together_in_one_go() {
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        let plan = plan(&act(&empty, FILM));
        let [m] = &plan.moves[..] else { panic!("{plan:?}") };
        // Along the pictures: there is most of it.
        assert!(matches!(&m.to, Spot::Moment(at, t) if *at == 0.0 && *t == picture()));
        assert_eq!((m.clips.len(), m.lasts <= SWEEP[1]), (5, true));
    }

    #[test]
    fn what_is_no_clip_has_a_place_as_well() {
        assert_eq!(one("marker_add at=3 name=Drop").to, Spot::Ruler(90.0));
        assert_eq!(one("note_add \"Longer?\" at=2").to, Spot::Ruler(60.0));
        assert_eq!(one("frame_to 9:16").to, Spot::Picture([0.5; 2]));
        let m = one("sound_duck by=8");
        assert!(matches!(m.to, Spot::Layer(t) if t.kind == Kind::Music), "{m:?}");
        let m = one("track_set titles hidden=true");
        assert!(matches!(m.to, Spot::Layer(t) if t.kind == Kind::Titles), "{m:?}");
        let v = begun();
        let gap = run(&v, &Files, "clip_remove forest").unwrap().video;
        let m = plan(&act(&gap, "gap_close at=5")).moves.remove(0);
        assert_eq!((&m.to, &*m.says), (&Spot::Moment(270.0, picture()), "closing a gap"));
    }

    #[test]
    fn steps_that_are_taken_back_are_one_movement() {
        let v = begun();
        let done = act(&v, "clip_trim forest length=3");
        let back = Act {
            said: Vec::new(),
            clips: vec!["forest".into()],
            was: done.now.clone(),
            now: done.was.clone(),
            ..done
        };
        let plan = plan(&back);
        assert_eq!((plan.moves.len(), &*plan.moves[0].says), (1, "taking it back"));
        assert_eq!(plan.moves[0].hand, Hand::Pulls);
    }

    #[test]
    fn it_happens_in_the_comp() {
        let v = begun();
        let in_comp = act(&v, "comp_make \"Fire\" clip=[forest]");
        assert_eq!(plan(&in_comp).comp, None);
        let m = plan(&in_comp).moves.remove(0);
        assert_eq!((&*m.says, matches!(m.to, Spot::Clip(..))), ("making a comp", true));
        let id = in_comp.now.comps[0].id.clone();
        let inside = act(&in_comp.now, &format!("clip_set in={id} forest scale=1.3"));
        assert_eq!(plan(&inside).comp, Some(id));
    }
}
