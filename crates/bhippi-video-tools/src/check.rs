//! `video_check`: what somebody would notice who watches the video once with
//! open eyes. First what the timeline itself says ([`on_paper`]), then what
//! its pictures and its sound say.
//!
//! What has only one right answer comes with the command that puts it right.

use std::collections::HashSet;
use std::sync::Arc;

use bhippi_draw::Pic;
use bhippi_film::draw::{Place as Laid, words};
use bhippi_film::live::{Does, Now};
use bhippi_media::args::{Args, Kind as Takes, may};
use bhippi_media::hear::db;
use bhippi_media::{Answer, Problem};
use bhippi_video::doc::{Kind, Track};
use bhippi_video::seen::{Eye, Show, Thing};
use bhippi_video::{Clip, Id, NoWorld, Place, Prop, Say, Video, table};

use crate::hear::{self, Group};
use crate::scene::{self, Scene, Tile, apart, light, luma};
use crate::which::{VIDEO, named};
use crate::{Ask, Tool, run, tool};

pub const TOOL: Tool = tool(
    "video_check",
    "Finds what is easily missed: gaps, black frames, missing files, shots seen twice, words nobody can read, sound out of step, cut off, too loud or covered, open notes. Good to know before it is called finished; what is meant to be so can stay.",
    &[VIDEO, may("fix", Takes::Flag, "Put right what has one right answer")],
    run,
);

/// Something that is not as it should be.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    /// It is surely a mistake. The others are worth a look.
    pub hard: bool,
    /// What kind it is, in a word.
    pub kind: &'static str,
    /// In this comp; on the main timeline when there is none.
    pub comp: Option<Id>,
    pub at: i64,
    pub ids: Vec<Id>,
    pub say: String,
    /// The commands that put it right, when only one thing can be meant.
    pub cure: Option<String>,
}

/// Pictures that are shown larger than they are.
const SOFT: &str = "soft";
/// So many of one kind are named, and so many that are only worth a look.
const NAMED: [usize; 2] = [6, 3];
/// So many clips with words are looked at, and so many shots.
const WORDS: usize = 400;
const SHOTS: usize = 120;
/// Letters a second that can be read along.
const FAST: f64 = 21.0;
/// Pictures so many times as large as they are get soft.
const BLOWN: f64 = 1.5;
/// How much two pictures differ when they are not of the same shot, and when
/// they surely are (0 to 255).
const OTHER: f64 = 30.0;
const SAME: f64 = 10.0;

struct List {
    all: Vec<Fault>,
    comp: Option<Id>,
}

impl List {
    fn add(
        &mut self,
        hard: bool,
        kind: &'static str,
        at: i64,
        ids: &[&Id],
        say: String,
    ) -> &mut Fault {
        let ids = ids.iter().map(|i| (*i).clone()).collect();
        self.all.push(Fault { hard, kind, comp: self.comp.clone(), at, ids, say, cure: None });
        self.all.last_mut().expect("it was just put there")
    }
}

impl Fault {
    /// The command for it; inside a comp it says so.
    fn cure(&mut self, command: String) {
        let place = self.comp.as_ref().map_or(String::new(), |c| format!(" in={c}"));
        let lines = command.lines().map(|l| format!("{l}{place}"));
        self.cure = Some(lines.collect::<Vec<_>>().join("\n"));
    }
}

// ------------------------------------------------------------ on paper

/// What the timeline itself says, without a look at a single picture.
pub fn on_paper(v: &Arc<Video>, lost: &[(Id, String)]) -> Vec<Fault> {
    let mut list = List { all: Vec::new(), comp: None };
    for (id, why) in lost {
        list.add(true, "missing", 0, &[id], format!("The file of {id} is missing. {why}"));
    }
    if v.main.is_empty() {
        return list.all;
    }
    gaps(v, &mut list);
    ending(v, &mut list);
    let eye = Eye::new(v.clone());
    let used = |id: &str| v.places().any(|(_, p)| p.uses().iter().any(|u| &**u == id));
    for (comp, place) in v.places() {
        if comp.is_some_and(|id| !used(id)) {
            continue;
        }
        list.comp = comp.cloned();
        layers(place, &mut list);
        shots(v, place, &mut list);
        steps(v, place, &mut list);
        text(v, &eye, comp, place, &mut list);
        sizes(v, &eye, comp, place, &mut list);
        for n in place.notes.iter().filter(|n| !n.done) {
            let say = if n.say.trim().is_empty() { "a drawing" } else { n.say.trim() };
            let say = format!("The note {} waits: {say}", n.id);
            list.add(true, "note", place.when(n), &[&n.id], say);
        }
    }
    list.all
}

/// Clips that can be seen, and when.
fn seen(place: &Place) -> Vec<[i64; 2]> {
    let clips = place.tracks.iter().filter(|t| !t.head.hidden && t.id.kind != Kind::Subtitles);
    let clips = clips.flat_map(|t| &t.clips).filter(|c| scene::is_seen(place, c));
    let mut all: Vec<[i64; 2]> = clips.map(|c| [c.at, c.end()]).collect();
    all.sort_unstable();
    let mut out: Vec<[i64; 2]> = Vec::new();
    for s in all {
        match out.last_mut() {
            Some(last) if s[0] <= last[1] => last[1] = last[1].max(s[1]),
            _ => out.push(s),
        }
    }
    out
}

fn picture(place: &Place) -> Option<&Arc<Track>> {
    place.tracks.iter().find(|t| t.id.kind == Kind::Picture && !t.head.hidden)
}

/// Stretches of the main timeline in which nothing is seen.
fn gaps(v: &Video, list: &mut List) {
    let place = &v.main;
    let rate = v.rate;
    let seen = seen(place);
    let clips = picture(place).map(|t| &t.clips[..]).unwrap_or_default();
    let mut end = 0;
    for [from, to] in seen {
        if from > end {
            let before = clips.iter().rev().find(|c| c.end() <= end);
            let after = clips.iter().find(|c| c.at >= from);
            let fades =
                before.is_some_and(|c| c.fade_out > 0) || after.is_some_and(|c| c.fade_in > 0);
            let long = rate.seconds(from - end);
            let say = format!("Nothing is seen for {}: black.", length(long));
            let ids: Vec<&Id> = [before, after].into_iter().flatten().map(|c| &c.id).collect();
            // On the way through black it is meant so.
            let whole = clips.iter().all(|c| c.end() <= end || c.at >= from)
                && before.is_none_or(|c| c.end() == end)
                && after.is_some_and(|c| c.at == from);
            let cure = (whole && long <= 1.0 && !fades)
                .then(|| closed(v, before, after, [end, from]))
                .flatten();
            let f = list.add(!fades, "gap", end, &ids, say);
            f.cure = cure;
        }
        end = end.max(to);
    }
}

/// What closes a gap: the shot before it goes on, or the one after it begins
/// earlier. When there is no more of them the gap is cut out, unless that
/// would cut into something that is said.
fn closed(
    v: &Video,
    before: Option<&Arc<Clip>>,
    after: Option<&Arc<Clip>>,
    [from, to]: [i64; 2],
) -> Option<String> {
    let video = Arc::new(v.clone());
    let full = |command: &String| {
        let done = bhippi_video::run(&video, &NoWorld, command);
        done.is_ok_and(|d| {
            !seen(&d.video.main).windows(2).any(|s| s[0][1] == from && s[1][0] > from)
        })
    };
    let longer = before.map(|c| format!("clip_trim clip={} length={}f", c.id, to - c.at));
    let earlier = after.map(|c| format!("clip_trim clip={} start={}f", c.id, from - to));
    let spoken =
        v.main.tracks.iter().filter(|t| matches!(t.id.kind, Kind::Voice | Kind::Subtitles));
    let spoken = spoken.flat_map(|t| &t.clips).any(|c| c.at < to && c.end() > from);
    let out = (!spoken).then(|| format!("gap_close at={from}f"));
    [longer, earlier, out].into_iter().flatten().find(full)
}

/// The pictures are over and something still sounds.
fn ending(v: &Video, list: &mut List) {
    let place = &v.main;
    let Some(end) = seen(place).last().map(|s| s[1]) else { return };
    let rate = v.rate;
    for t in place.tracks.iter().filter(|t| t.id.kind.is_sound() && !t.head.muted) {
        for c in t.clips.iter().filter(|c| c.end() - end > rate.frames(0.2) && v.is_heard(c)) {
            let more = length(rate.seconds(c.end() - end));
            let say = format!("{} goes on for {more} after the last picture.", c.id);
            let f = list.add(true, "ending", end, &[&c.id], say);
            if t.id.kind == Kind::Voice || c.at >= end {
                continue;
            }
            let fade = rate.frames(1.5).min((end - c.at) / 2);
            f.cure(format!(
                "clip_trim clip={0} end=-{1}f\nclip_set clip={0} fade_out={fade}f",
                c.id,
                c.end() - end
            ));
        }
    }
}

/// Layers that were left alone or hidden.
fn layers(place: &Place, list: &mut List) {
    for t in place.tracks.iter().filter(|t| !t.clips.is_empty()) {
        if t.head.solo {
            let say = format!("Only the layer \"{}\" is heard (solo).", t.label());
            list.add(true, "solo", 0, &[], say)
                .cure(format!("track_set track=\"{}\" solo=false", t.id));
        }
        let off = match (t.head.hidden, t.head.muted && t.id.kind.is_sound()) {
            (true, _) => "hidden",
            (_, true) => "muted",
            _ => continue,
        };
        let say = format!("The layer \"{}\" with {} clips is {off}.", t.label(), t.clips.len());
        list.add(false, "layer", 0, &[], say);
    }
}

/// The main pictures one after the other.
fn shots(v: &Video, place: &Place, list: &mut List) {
    let Some(track) = picture(place) else { return };
    let rate = v.rate;
    for c in &track.clips {
        if c.length < 3 {
            let say = format!("{} is only {} long: a flash.", c.id, pictures(c.length));
            let f = list.add(true, "flash", c.at, &[&c.id], say);
            f.cure(format!("clip_remove clip={} close=true", c.id));
        }
    }
    for pair in track.clips.windows(2) {
        let [a, b] = pair else { continue };
        let turns = track.transitions.iter().any(|x| x.between[0] == a.id && x.between[1] == b.id);
        if a.source().is_none() || a.source() != b.source() || a.end() != b.at || turns {
            continue;
        }
        let part = |c: &Clip| {
            let ends = [c.from, c.from + c.travel(c.length as f64)];
            (!c.reverse && c.num(Prop::Speed).is_none_or(|n| !n.moves())).then_some(ends)
        };
        let film = v.source(a.source().map_or("", |s| s)).and_then(|s| s.facts.seconds);
        let (Some([a0, a1]), Some([b0, b1]), Some(_)) = (part(a), part(b), film) else { continue };
        let twice = a1.min(b1) - a0.max(b0);
        let same = |p: Prop| (a.value(p, a.length as f64) - b.value(p, 0.0)).abs() < 0.02;
        let ids = [&a.id, &b.id];
        if twice > 2.0 {
            let long = length(rate.seconds(twice.round() as i64));
            let say = format!("{} shows {long} of what was just seen in {}.", b.id, a.id);
            list.add(false, "twice", b.at, &ids, say);
        } else if b0 - a1 > 2.0
            && b0 - a1 < rate.per_second() * 4.0
            && [Prop::Scale, Prop::X, Prop::Y].into_iter().all(same)
        {
            let say = format!(
                "{} goes on a little later in the same shot as {}: it jumps. A closer picture \
                 (scale=1.15) or another shot over the cut hides that.",
                b.id, a.id
            );
            list.add(false, "jump", b.at, &ids, say);
        }
    }
}

/// A film and the sound that belongs to it, moved apart.
fn steps(v: &Video, place: &Place, list: &mut List) {
    let linked = |sound: bool| {
        let tracks = place.tracks.iter().filter(move |t| t.id.kind.is_sound() == sound);
        tracks.flat_map(|t| &t.clips).filter(|c| c.link.is_some() && c.source().is_some())
    };
    let still = |c: &Clip| c.num(Prop::Speed).is_none() && !c.reverse;
    for sound in linked(true).filter(|c| still(c)) {
        let film = linked(false).find(|c| {
            c.link == sound.link
                && c.source() == sound.source()
                && still(c)
                && c.end() > sound.at
                && c.at < sound.end()
        });
        let Some(film) = film else { continue };
        let begins = |c: &Clip| c.at as f64 - c.from;
        let late = (begins(sound) - begins(film)).round() as i64;
        if late == 0 {
            continue;
        }
        let way = if late > 0 { "late" } else { "early" };
        let say =
            format!("The sound {} is {} {way} for {}.", sound.id, pictures(late.abs()), film.id);
        let f = list.add(true, "step", film.at, &[&sound.id, &film.id], say);
        f.cure(format!("clip_move clip={} by={}f alone=true", sound.id, -late));
    }
    for t in place.tracks.iter().filter(|t| t.id.kind == Kind::Music && !t.head.muted) {
        for (i, c) in t.clips.iter().enumerate() {
            let next = t.clips.get(i + 1).is_some_and(|n| n.at <= c.end() + v.rate.frames(0.5));
            let all = v.frames_of(c).unwrap_or(0.0);
            let left = all - c.from - c.travel(c.length as f64);
            if c.fade_out == 0 && !next && left > v.rate.per_second() * 0.5 && !c.reverse {
                let say = format!("{} is cut off hard at {}.", c.id, v.rate.short(c.end()));
                let fade = v.rate.frames(1.5).min(c.length / 3).max(1);
                let f = list.add(false, "cut", c.end(), &[&c.id], say);
                f.cure(format!("clip_set clip={} fade_out={fade}f", c.id));
            }
        }
    }
}

/// Titles and subtitles: where they stand, and whether there is time to read
/// them.
fn text(v: &Video, eye: &Eye, comp: Option<&Id>, place: &Place, list: &mut List) {
    let rate = v.rate;
    let (size, per_second) = (v.size, rate.per_second());
    let tall = f64::from(size[1]) > f64::from(size[0]) * 1.3;
    let mut over: HashSet<[Id; 2]> = HashSet::new();
    let tracks = place.tracks.iter().filter(|t| !t.head.hidden);
    let tracks = tracks.filter(|t| matches!(t.id.kind, Kind::Titles | Kind::Subtitles));
    let clips = tracks.flat_map(|t| t.clips.iter().enumerate().map(move |(i, c)| (t, i, c)));
    for (t, i, c) in clips.filter(|(_, _, c)| c.is_text()).take(WORDS) {
        let words_in = c.text().unwrap_or("");
        let letters = words_in.chars().filter(|c| !c.is_whitespace()).count()
            + c.say(Say::Sub).map_or(0, |s| s.chars().count());
        if letters == 0 {
            list.add(true, "empty", c.at, &[&c.id], format!("{} has no words.", c.id));
            continue;
        }
        let seconds = rate.seconds(c.length);
        let sub = t.id.kind == Kind::Subtitles;
        // One word to a beat is seen, not read.
        let need = if sub { (letters as f64 / FAST).max(0.7) } else { letters as f64 / 24.0 + 0.4 };
        let few = !sub && words_in.split_whitespace().count() <= 2;
        if seconds + 0.02 < need && !few {
            let what = if sub { "read along" } else { "read" };
            let say = format!(
                "{} ({}) stands for {}: too short to {what}, {} would do.",
                c.id,
                short(words_in),
                length(seconds),
                length((need * 10.0).ceil() / 10.0)
            );
            let next = t.clips.get(i + 1).map_or(i64::MAX, |n| n.at - 2);
            let want = c.at + rate.frames(need) + 1;
            let f = list.add(false, "short", c.at, &[&c.id], say);
            if want <= next && want <= place.end().max(c.end()) {
                f.cure(format!("clip_trim clip={} length={}f", c.id, want - c.at));
            }
        }
        if sub && seconds > 7.5 {
            let say = format!("{} stands for {}: split it.", c.id, length(seconds));
            list.add(false, "long", c.at, &[&c.id], say);
        }
        // Where it really stands, and what else stands there.
        let at = c.at as f64 + c.length as f64 / 2.0;
        let now = eye.seen(comp.map(|c| &**c), at.floor(), &());
        let frames: Vec<_> = now
            .things
            .iter()
            .filter_map(|t| match t {
                Thing::Words(w) => Some((w.clip.clone(), words::frame(w, per_second, size))),
                _ => None,
            })
            .collect();
        let Some((_, (f, letter))) = frames.iter().find(|(o, _)| o.id == c.id) else { continue };
        let f = f.map(f64::from);
        let turned = c.value(Prop::Turn, 0.0) != 0.0;
        let out = [-f[0], -f[1], f[2] - 1.0, f[3] - 1.0].into_iter().fold(f64::MIN, f64::max);
        if out > 0.004 && !turned {
            let say = format!("{} ({}) reaches out of the picture.", c.id, short(words_in));
            let fault = list.add(true, "outside", c.at, &[&c.id], say);
            if let Some(command) = brought_in(c, f, f64::from(*letter), sub) {
                fault.cure(command);
            }
        } else if out > -0.025 && !turned {
            let say = format!("{} ({}) stands close to the edge.", c.id, short(words_in));
            list.add(false, "edge", c.at, &[&c.id], say);
        } else if tall && comp.is_none() && (f[3] > 0.84 || f[1] < 0.05) {
            let say = format!(
                "{} ({}) stands where phone apps lay their own buttons: keep words between 0.07 \
                 and 0.82 of the height{}.",
                c.id,
                short(words_in),
                if sub { " (subtitles_style at=0.72)" } else { "" }
            );
            list.add(false, "phone", c.at, &[&c.id], say);
        }
        for (other, (o, _)) in frames.iter().filter(|(o, _)| o.id != c.id) {
            let o = o.map(f64::from);
            let both = |a: usize| (f[a + 2].min(o[a + 2]) - f[a].max(o[a])).max(0.0);
            let area = |r: [f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
            let shares = both(0) * both(1) / area(f).min(area(o)).max(1e-9);
            let mut pair = [c.id.clone(), other.id.clone()];
            pair.sort();
            if shares > 0.18 && over.insert(pair) {
                let say = format!("{} and {} stand over each other.", c.id, other.id);
                list.add(true, "over", c.at.max(other.at), &[&c.id, &other.id], say);
            }
        }
    }
}

/// The place, and if need be the size, with which words stand inside.
fn brought_in(c: &Clip, f: [f64; 4], letter: f64, sub: bool) -> Option<String> {
    let moves = |p: Prop| c.num(p).is_some_and(bhippi_video::Num::moves);
    if sub || moves(Prop::X) || moves(Prop::Y) || moves(Prop::Size) || moves(Prop::Scale) {
        return None;
    }
    const EDGE: f64 = 0.05;
    let long = [f[2] - f[0], f[3] - f[1]];
    let k = long.iter().map(|l| (1.0 - 2.0 * EDGE) / l).fold(1.0, f64::min);
    let mut out = format!("clip_set clip={}", c.id);
    let mut push =
        |name: &str, v: f64| out.push_str(&format!(" {name}={}", (v * 1000.0).round() / 1000.0));
    if k < 1.0 {
        push("size", ((letter * k * 0.98) * 10.0).floor() / 10.0);
    }
    for (i, prop, name) in [(0, Prop::X, "x"), (1, Prop::Y, "y")] {
        // Where its edges will be, seen from the place it stands at.
        let at = c.value(prop, 0.0);
        let [low, high] = [f[i], f[i + 2]].map(|e| (e - at) * k);
        let to = at.clamp(EDGE - low, (1.0 - EDGE - high).max(EDGE - low));
        if (to - at).abs() > 0.002 {
            push(name, to);
        }
    }
    Some(out)
}

/// Pictures that are shown larger than they are.
fn sizes(v: &Video, eye: &Eye, comp: Option<&Id>, place: &Place, list: &mut List) {
    let mut worst: Vec<(Id, f64, i64, Id)> = Vec::new();
    let tracks = place.tracks.iter().filter(|t| t.id.kind.is_picture() && !t.head.hidden);
    let clips: Vec<&Arc<Clip>> =
        tracks.flat_map(|t| &t.clips).filter(|c| c.source().is_some()).take(WORDS).collect();
    for c in clips {
        let turns = c.num(Prop::Scale).is_some_and(bhippi_video::Num::moves);
        let ends: &[i64] = if turns { &[0, c.length - 1] } else { &[c.length / 2] };
        for l in ends {
            let now = eye.seen(comp.map(|c| &**c), (c.at + l) as f64, &());
            let shots = now.things.iter().flat_map(|t| match t {
                Thing::Shot(s) => vec![s],
                Thing::Turn(t) => t.shots.iter().flatten().map(|s| &**s).collect(),
                _ => Vec::new(),
            });
            let Some(shot) = shots.into_iter().find(|s| s.clip.id == c.id) else { continue };
            let Show::Source { source, .. } = &shot.show else { continue };
            let Some(size) = source.facts.picture else { continue };
            let whole = Laid::new(&shot.spot, size, v.size, v.size).whole();
            let much = whole[0] / f64::from(size[0].max(1));
            match worst.iter_mut().find(|w| w.0 == source.id) {
                Some(w) if w.1 < much => (w.1, w.2, w.3) = (much, c.at, c.id.clone()),
                Some(_) => {}
                None => worst.push((source.id.clone(), much, c.at, c.id.clone())),
            }
        }
    }
    for (id, much, at, clip) in worst.into_iter().filter(|w| w.1 > BLOWN) {
        let Some(source) = v.source(&id) else { continue };
        let [w, h] = source.facts.picture.unwrap_or_default();
        let say = format!(
            "{} ({w}x{h}) {much:.1} times in {clip}",
            source.origin.path().rsplit('/').next().unwrap_or(&id)
        );
        list.add(false, SOFT, at, &[&clip], say);
    }
}

fn short(words: &str) -> String {
    let words = words.replace('\n', " ");
    let mut out: String = words.chars().take(24).collect();
    if out.len() < words.len() {
        out.push('…');
    }
    format!("\"{out}\"")
}

fn length(seconds: f64) -> String {
    let s = format!("{seconds:.2}");
    format!("{} s", s.trim_end_matches('0').trim_end_matches('.'))
}

fn pictures(n: i64) -> String {
    if n == 1 { "1 frame".into() } else { format!("{n} frames") }
}

/// What a change made worse, in a few sentences.
pub fn worse(was: &Arc<Video>, now: &Arc<Video>) -> Vec<String> {
    let known = |f: &Fault| (f.kind, f.ids.clone());
    let old: HashSet<_> = on_paper(was, &[]).iter().map(known).collect();
    let mut new = on_paper(now, &[]);
    // What waits in a note was there before; what is empty is only begun.
    new.retain(|f| f.kind != "note" && !old.contains(&known(f)));
    new.sort_by_key(|f| !f.hard);
    let more = new.len().saturating_sub(4);
    let one = |f: &Fault| {
        let soft = if f.kind == SOFT { "Shown larger than it is, so it looks soft: " } else { "" };
        let end = if f.say.ends_with('.') { "" } else { "." };
        format!("{} {soft}{}{end}", now.rate.short(f.at), f.say)
    };
    let mut out: Vec<String> = new.iter().take(4).map(one).collect();
    if more > 0 {
        out.push(format!("And {more} more: video_check names them."));
    }
    out
}

// ------------------------------------------------------------ in pictures

/// A version of the video in which only some kinds of layers are seen.
fn only(v: &Arc<Video>, kinds: &[Kind]) -> Arc<Video> {
    let mut v = (**v).clone();
    for t in &mut v.main.tracks {
        if !kinds.contains(&t.id.kind) && !t.id.kind.is_sound() {
            Arc::make_mut(t).head.hidden = true;
        }
    }
    Arc::new(v)
}

/// Black pictures, and pictures of another shot at the ends of a clip.
fn frames(ask: &Ask<'_>, now: &Now, list: &mut List) -> Result<(), Problem> {
    let bare = Scene::new(now, &only(&now.video, &[Kind::Picture]), None);
    let Some(track) = picture(&now.video.main) else { return Ok(()) };
    let films = track.clips.iter().filter(|c| c.source().is_some() && c.length >= 8);
    // In a transition two shots are seen, as it should be.
    let half = |c: &Clip, end: usize| {
        let own = track.transitions.iter().filter(|x| x.between[1 - end] == c.id);
        own.map(|x| x.length / 2 + 1).max().unwrap_or(0)
    };
    let shots: Vec<(&Arc<Clip>, [i64; 4])> = films
        .filter_map(|c| {
            let (a, b) = (c.at + half(c, 0), c.end() - 1 - half(c, 1));
            (b - a >= 7).then_some((c, [a, a + 3, b - 3, b]))
        })
        .take(SHOTS)
        .collect();
    let at: Vec<i64> = shots.iter().flat_map(|(_, f)| *f).collect();
    if at.is_empty() {
        return Ok(());
    }
    let tiles = bare.look(ask, &at, 96)?;
    let black = |p: &Pic| light(p) < 5.0 && p.px.iter().all(|c| luma(*c) < 28);
    let mut odd: Vec<(&Arc<Clip>, bool)> = Vec::new();
    for ((c, _), four) in shots.iter().zip(tiles.as_chunks::<4>().0) {
        if four.iter().any(|t| t.lost.is_some()) {
            // Its file is missing, which is said already.
            continue;
        }
        let [a, a3, b3, b] = [0, 1, 2, 3].map(|i| &four[i].pic);
        if [a, a3, b3, b].into_iter().all(black) {
            let say = format!("{} is black.", c.id);
            list.add(true, "black", c.at, &[&c.id], say);
            continue;
        }
        if c.fade_in == 0 && apart(a, a3) > OTHER {
            odd.push((*c, true));
        }
        if c.fade_out == 0 && apart(b3, b) > OTHER {
            odd.push((*c, false));
        }
    }
    // Which of the frames at an end belong to something else.
    let edge = |c: &Clip, first: bool| -> [i64; 4] {
        let [a, .., b] = shots.iter().find(|(s, _)| s.id == c.id).map_or([0; 4], |s| s.1);
        if first { [a, a + 1, a + 2, a + 3] } else { [b, b - 1, b - 2, b - 3] }
    };
    odd.truncate(24);
    let at: Vec<i64> = odd.iter().flat_map(|(c, first)| edge(c, *first)).collect();
    let tiles = if at.is_empty() { Vec::new() } else { bare.look(ask, &at, 96)? };
    for ((c, first), four) in odd.iter().zip(tiles.as_chunks::<4>().0) {
        let Some(n) = strays(four) else { continue };
        let what = if black(&four[0].pic) { "black" } else { "of another shot" };
        let end = if *first { "begins" } else { "ends" };
        let say = format!("{} {end} with {} {what}.", c.id, pictures(n));
        let at = if *first { c.at } else { c.end() - n };
        let f = list.add(true, "stray", at, &[&c.id], say);
        let all = now.video.frames_of(c).unwrap_or(f64::MAX);
        let after = all - c.from - c.travel(c.length as f64);
        let fits = if *first { after >= n as f64 } else { c.from >= n as f64 };
        if fits && !c.reverse && c.num(Prop::Speed).is_none() {
            f.cure(format!("clip_slip clip={} by={}f", c.id, if *first { n } else { -n }));
        }
    }
    Ok(())
}

/// How many of the first of four frames are of something else: where one
/// step is large and the others are small.
fn strays(four: &[Tile; 4]) -> Option<i64> {
    let steps = [0, 1, 2].map(|i| apart(&four[i].pic, &four[i + 1].pic));
    let most = (0..3).max_by(|a, b| steps[*a].total_cmp(&steps[*b]))?;
    let calm = (0..3).filter(|i| *i != most).all(|i| steps[i] < SAME);
    (steps[most] > OTHER && calm).then_some(most as i64 + 1)
}

/// Words that hardly stand out from the picture under them.
fn letters(ask: &Ask<'_>, now: &Now, list: &mut List) -> Result<(), Problem> {
    let v = &now.video;
    let under = [Kind::Picture, Kind::Overlay];
    let scene = Scene::new(now, &only(v, &under), None);
    let eye = Eye::new(v.clone());
    let tracks = v.main.tracks.iter().filter(|t| !t.head.hidden);
    let texts = tracks
        .filter(|t| matches!(t.id.kind, Kind::Titles | Kind::Subtitles))
        .flat_map(|t| t.clips.iter().map(move |c| (t.id.kind, c)))
        .filter(|(kind, c)| {
            // A plate brings its own ground.
            let plate = *kind == Kind::Subtitles && &*v.subtitles == "plate";
            c.is_text() && !plate && c.value(Prop::Turn, 0.0) == 0.0
        });
    let texts: Vec<_> = texts.take(SHOTS).collect();
    let at: Vec<i64> = texts.iter().map(|(_, c)| scene::middle(c)).collect();
    if at.is_empty() {
        return Ok(());
    }
    let tiles = scene.look(ask, &at, 240)?;
    for ((_, c), tile) in texts.iter().zip(tiles) {
        let now = eye.seen(None, tile.at as f64, &());
        let words = now.things.iter().find_map(|t| match t {
            Thing::Words(w) if w.clip.id == c.id => Some(w),
            _ => None,
        });
        let Some(words) = words.filter(|w| w.opacity > 0.3) else { continue };
        let ([l, t, r, b], _) = words::frame(words, v.rate.per_second(), v.size);
        let ink = c.say(Say::Colour).and_then(table::colour).unwrap_or_else(|| "#ffffff".into());
        let Some(ink) = bhippi_film::draw::rgb(&ink) else { continue };
        let on = |v: f32, long: usize| (v.clamp(0.0, 1.0) * long as f32) as usize;
        let (x, y) = (on(l, tile.pic.w)..on(r, tile.pic.w), on(t, tile.pic.h)..on(b, tile.pic.h));
        let pixels = y.flat_map(|y| x.clone().map(move |x| (x, y)));
        let ground: Vec<f64> = pixels
            .map(|(x, y)| {
                let [r, g, b, _] = tile.pic.px[y * tile.pic.w + x];
                bright([r, g, b].map(f64::from))
            })
            .collect();
        if ground.is_empty() {
            continue;
        }
        let ground = ground.iter().sum::<f64>() / ground.len() as f64;
        let ink = bright(ink.map(f64::from));
        let ratio = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
        if ratio < 1.7 {
            let say = format!(
                "{} ({}) is hard to read on its picture. Another colour or place, or a darker \
                 picture (light=-0.7) helps.",
                c.id,
                short(c.text().unwrap_or(""))
            );
            list.add(false, "faint", c.at, &[&c.id], say);
        }
    }
    Ok(())
}

/// How light a colour is, as the eye takes it (WCAG), from 0 to 1.
fn bright(c: [f64; 3]) -> f64 {
    let [r, g, b] = c.map(|c| {
        let c = c / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// ------------------------------------------------------------ in sound

fn sound(ask: &Ask<'_>, now: &Now, list: &mut List) -> Result<(), Problem> {
    let v = &now.video;
    let scene = Scene::new(now, v, None);
    if !v.main.clips().any(|(t, c)| !matches!(t.kind, Kind::Titles) && v.is_heard(c)) {
        list.add(false, "silent", 0, &[], "The video has no sound at all.".into());
        return Ok(());
    }
    let part = [0, scene.place().end().min(v.rate.frames(900.0))];
    let s = hear::listen(ask, &scene, part)?;
    let Some(loud) = s.all.loudness() else {
        list.add(true, "silent", 0, &[], "Nothing can be heard: all of it is silent.".into());
        return Ok(());
    };
    let aim = v.loudness;
    let peak = db(s.all.true_peak * s.all.true_peak);
    if (s.all.flat_count > 0 || peak > 0.0) && aim.is_none() {
        let at = s.all.flat.first().map_or(0, |t| v.rate.frames(*t));
        let say = format!("The sound is too loud and is cut off at the top (peak {peak:.1} dB).");
        list.add(true, "loud", at, &[], say).cure("video_set loudness=-14".into());
    } else if aim.is_none() && !(-19.0..=-11.0).contains(&loud) {
        let say = format!("It is {loud:.0} LUFS loud; -14 is usual on the web.");
        list.add(false, "loud", 0, &[], say).cure("video_set loudness=-14".into());
    }
    for [a, b] in s.silences(&scene) {
        let long = v.rate.seconds(b - a);
        let last = b + 2 >= part[1] && silent_ends(v, list, a);
        if last || long < 1.0 || a == 0 && long < 2.0 {
            continue;
        }
        let say = format!("Nothing is heard for {}.", length(long));
        list.add(false, "silent", a, &[], say);
    }
    let ducks = v.main.tracks.iter().any(|t| t.head.duck.is_some());
    let covered = s.covered(&scene);
    if let Some(first) = covered.first() {
        let names: Vec<String> = covered
            .iter()
            .take(NAMED[0])
            .map(|(c, by)| format!("{} ({by:.0} LU above)", c.id))
            .collect();
        let say = format!("The voice hardly stands out from the rest: {}.", names.join(", "));
        let hard = covered.iter().any(|(_, by)| *by < 0.0);
        let ids: Vec<&Id> = covered.iter().map(|(c, _)| &c.id).collect();
        let f = list.add(hard, "covered", first.0.at, &ids, say);
        let music = s.each.iter().any(|(g, _)| *g == Group::Music);
        if music && !ducks {
            f.cure("sound_duck track=music by=9".into());
        }
    }
    Ok(())
}

/// A recording that goes on after the last picture, but in silence: the rest
/// of it can go.
fn silent_ends(v: &Video, list: &mut List, from: i64) -> bool {
    let mut some = false;
    let near = v.rate.frames(0.2);
    for f in list.all.iter_mut().filter(|f| f.kind == "ending" && f.cure.is_none()) {
        let clip = f.ids.first().and_then(|id| v.main.clip(id));
        let Some(c) = clip.filter(|c| from <= f.at + near && c.at < f.at) else { continue };
        let more = c.end() - f.at;
        f.say = format!(
            "{} goes on in silence for {} after the last picture.",
            c.id,
            length(v.rate.seconds(more))
        );
        f.cure(format!("clip_trim clip={} end=-{more}f", c.id));
        some = true;
    }
    some
}

// ------------------------------------------------------------ the tool

/// Looks at one side of it and puts what is wrong on the list.
type Step = fn(&Ask<'_>, &Now, &mut List) -> Result<(), Problem>;

/// Everything, and what could not be looked at.
fn all(ask: &Ask<'_>, now: &Now) -> (Vec<Fault>, Vec<String>) {
    let mut list = List { all: on_paper(&now.video, &now.lost), comp: None };
    let mut not = Vec::new();
    let steps: [(&str, Step); 3] =
        [("the pictures", frames), ("how words read on them", letters), ("the sound", sound)];
    for (what, step) in steps {
        if let Err(e) = step(ask, now, &mut list) {
            not.push(format!("{what} ({})", e.message.trim_end_matches('.')));
        }
    }
    list.all.sort_by_key(|f| (!f.hard, f.comp.is_some(), f.at));
    (list.all, not)
}

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    if args.flag("fix") {
        ask.may_change("Nothing is put right")?;
    }
    let which = ask.which(args)?;
    let mut now = ask.now(&which)?;
    if now.video.main.is_empty() {
        let fix = "video_build or video_run puts something on it.";
        return Err(Problem::new("empty", "Nothing is on the timeline yet.", fix));
    }
    ask.does(&which, Does::Checks);
    let (mut faults, mut not) = all(ask, &now);
    let mut answer = Answer::default();
    if args.flag("fix") {
        match cures(&now.video, &faults) {
            None => answer.words = "Nothing here has only one right answer.".into(),
            Some(commands) => {
                answer = run::serve(ask, &which, &commands, false, true, Answer::default())?;
                now = ask.now(&which)?;
                (faults, not) = all(ask, &now);
            }
        }
        answer.words.push_str("\n\nAfter that:\n");
    }
    let hard = faults.iter().filter(|f| f.hard).count();
    let fine = hard == 0 && not.is_empty();
    ask.keep(&which, |known| known.fine = fine.then_some(now.step));
    let file = named(ask.project(), &which.file);
    let out = &mut answer.words;
    out.push_str(&format!("{file}, step {}: ", now.step));
    out.push_str(&match (hard, not.len()) {
        (0, 0) => "nothing wrong.".to_string(),
        (0, _) => "nothing wrong in what could be checked.".to_string(),
        (1, _) => "1 thing looks wrong. If it is meant so, it can stay.".to_string(),
        (n, _) => format!("{n} things look wrong. What is meant so can stay."),
    });
    listed(out, &now.video, &faults, true);
    if faults.len() > hard {
        out.push_str("\nWorth a look:");
        listed(out, &now.video, &faults, false);
    }
    if !not.is_empty() {
        out.push_str(&format!("\nNot checked: {}.", not.join("; ")));
    }
    if !args.flag("fix") && faults.iter().any(|f| f.cure.is_some()) {
        out.push_str("\nvideo_check fix=true does those with ->.");
    }
    Ok(answer)
}

fn listed(out: &mut String, v: &Video, faults: &[Fault], hard: bool) {
    let mut named: Vec<(&str, usize)> = Vec::new();
    let most = NAMED[usize::from(!hard)];
    // One reason for all of them.
    let soft: Vec<&str> = faults
        .iter()
        .filter(|f| f.kind == SOFT && f.hard == hard)
        .map(|f| f.say.as_str())
        .collect();
    if !soft.is_empty() {
        out.push_str("\n  Shown larger than they are, so they look soft: ");
        out.push_str(&soft.iter().take(8).copied().collect::<Vec<_>>().join(", "));
        if soft.len() > 8 {
            out.push_str(&format!(" and {} more", soft.len() - 8));
        }
    }
    for f in faults.iter().filter(|f| f.hard == hard && f.kind != SOFT) {
        let n = match named.iter_mut().find(|(k, _)| *k == f.kind) {
            Some((_, n)) => n,
            None => {
                named.push((f.kind, 0));
                &mut named.last_mut().expect("it was just put there").1
            }
        };
        *n += 1;
        if *n > most {
            continue;
        }
        let place = f.comp.as_ref().and_then(|c| v.comp(c));
        let place = place.map_or(String::new(), |c| format!(" in \"{}\"", c.name));
        let cure =
            f.cure.as_ref().map_or(String::new(), |c| format!("  -> {}", c.replace('\n', " / ")));
        out.push_str(&format!("\n  {}{place} {}{cure}", v.rate.short(f.at), f.say));
    }
    for (kind, n) in named.into_iter().filter(|(_, n)| *n > most) {
        out.push_str(&format!("\n  and {} more like that ({kind})", n - most));
    }
}

/// The commands that put right what they can, each tried out first.
fn cures(v: &Arc<Video>, faults: &[Fault]) -> Option<String> {
    let mut video = v.clone();
    let mut done: Vec<&str> = Vec::new();
    for cure in faults.iter().filter_map(|f| f.cure.as_deref()) {
        // Another one may have put it right on the way.
        if done.contains(&cure) {
            continue;
        }
        if let Ok(after) = bhippi_video::run(&video, &NoWorld, cure)
            && after.changed
        {
            video = after.video;
            done.push(cure);
        }
    }
    (!done.is_empty()).then(|| done.join("\n"))
}
