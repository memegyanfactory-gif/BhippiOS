//! What is heard of a video: every sound that plays, from where in its
//! source, and how loud it is on both sides.
//!
//! The mixer asks for one short piece of time after the other. Within a
//! piece everything goes evenly from one end to the other: with a hundredth
//! of a second nobody hears steps in a fade.

use std::f64::consts::FRAC_PI_2;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use crate::doc::{Clip, DEEPEST, Id, Kind, Place, Source, Track, What};
use crate::seen::Eye;
use crate::table::Prop;
use crate::time::Rate;

/// One sound during a piece of time.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub source: Arc<Source>,
    /// The way to its clip, through comps: the same from piece to piece.
    pub way: u64,
    /// From when to when it is heard, in pictures of the timeline.
    pub on: [f64; 2],
    /// Where in its source that is, in pictures of the video too. It plays
    /// backwards when the second is the smaller one.
    pub at: [f64; 2],
    /// How loud it is left and right, at both ends.
    pub loud: [[f64; 2]; 2],
}

/// So long before somebody speaks the music goes down, and so long after
/// that it comes back, in seconds.
const DOWN: f64 = 0.3;
const BACK: f64 = 0.6;

/// Listens to one version of a video, or to one of its comps.
pub struct Ear {
    eye: Arc<Eye>,
    comp: Option<Id>,
    /// From when to when somebody speaks. Short breaks do not count.
    voices: Vec<[f64; 2]>,
}

/// A piece of time as a timeline sees it that lies in another one.
#[derive(Clone, Copy)]
struct Span {
    on: [f64; 2],
    at: [f64; 2],
    loud: [[f64; 2]; 2],
}

impl Ear {
    pub fn new(eye: Arc<Eye>, comp: Option<&str>) -> Self {
        let mut ear = Self { eye, comp: comp.map(Id::from), voices: Vec::new() };
        let video = ear.eye.video().clone();
        let all = std::iter::once(&video.main).chain(video.comps.iter().map(|c| &c.place));
        if all.flat_map(|p| &p.tracks).any(|t| t.head.duck.is_some()) {
            let mut found = Vec::new();
            ear.place().inspect(|p| ear.speaking(p, &|at| Some(at), 0, &mut found));
            ear.voices = joined(found, (DOWN + BACK) * video.rate.per_second());
        }
        ear
    }

    fn place(&self) -> Option<&Place> {
        match &self.comp {
            None => Some(&self.eye.video().main),
            Some(id) => self.eye.comp(id).map(|c| &c.place),
        }
    }

    pub fn rate(&self) -> Rate {
        self.eye.video().rate
    }

    /// When it is over, in pictures.
    pub fn end(&self) -> i64 {
        self.place().map_or(0, Place::end)
    }

    /// All that sounds between these two moments, in pictures.
    pub fn heard(&self, from: f64, to: f64) -> Vec<Sound> {
        let mut out = Vec::new();
        if let Some(p) = self.place() {
            let span = Span { on: [from, to], at: [from, to], loud: [[1.0; 2]; 2] };
            self.walk(p, span, 0, 0, &mut out);
        }
        out
    }

    fn walk(&self, p: &Place, span: Span, way: u64, deep: usize, out: &mut Vec<Sound>) {
        let [from, to] = if span.at[0] <= span.at[1] { span.at } else { [span.at[1], span.at[0]] };
        for t in sounding(p) {
            // On its way to the next one a clip is heard beside its own time.
            let far = t.transitions.iter().map(|x| x.length).max().unwrap_or(0) as f64 / 2.0;
            let first = t.clips.partition_point(|c| c.end() as f64 + far <= from);
            for i in first..t.clips.len() {
                let c = &t.clips[i];
                if c.at as f64 - far >= to {
                    break;
                }
                if matches!(c.what, What::Source(_) | What::Comp(_)) {
                    self.clip(t, i, span, way, deep, out);
                }
            }
        }
    }

    fn clip(&self, t: &Track, i: usize, span: Span, way: u64, deep: usize, out: &mut Vec<Sound>) {
        let c = &t.clips[i];
        let halves = halves(t, i);
        let begin = c.at as f64;
        let Some(mut s) = span.part(begin - halves[0], c.end() as f64 + halves[1]) else { return };
        for e in 0..2 {
            let l = s.at[e] - begin;
            let duck = t.head.duck.map_or(1.0, |by| self.ducked(by, s.on[e]));
            let all = loud(c, l, halves) * t.head.volume.unwrap_or(1.0) * duck;
            let pan = c.value(Prop::Pan, l).clamp(-1.0, 1.0);
            s.loud[e][0] *= all * (1.0 - pan).min(1.0);
            s.loud[e][1] *= all * (1.0 + pan).min(1.0);
            s.at[e] = inside(c, l);
        }
        // Nobody hears it, or it stands still.
        if s.loud == [[0.0; 2]; 2] || s.at[0] == s.at[1] {
            return;
        }
        let mut h = DefaultHasher::new();
        (way, &c.id).hash(&mut h);
        let way = h.finish();
        match &c.what {
            What::Source(id) => {
                if let Some(source) = self.eye.source(id).filter(|s| s.facts.sound) {
                    let source = source.clone();
                    out.push(Sound { source, way, on: s.on, at: s.at, loud: s.loud });
                }
            }
            What::Comp(id) if deep < DEEPEST => {
                if let Some(comp) = self.eye.comp(id) {
                    self.walk(&comp.place, s, way, deep + 1, out);
                }
            }
            _ => {}
        }
    }

    /// How loud something stays that steps back for a voice by so many dB.
    fn ducked(&self, by: f64, at: f64) -> f64 {
        let second = self.eye.video().rate.per_second();
        let (down, back) = (DOWN * second, BACK * second);
        // They lie so far apart that only one of them counts.
        let i = self.voices.partition_point(|v| v[0] - down <= at);
        let Some([from, to]) = i.checked_sub(1).map(|i| self.voices[i]) else { return 1.0 };
        let much = soft((at - from) / down + 1.0).min(1.0 - soft((at - to) / back));
        10f64.powf(-by.abs() * much / 20.0)
    }

    /// Collects when somebody speaks. `out` says when a moment of this place
    /// comes in the timeline that is played; None: it does not.
    fn speaking(
        &self,
        p: &Place,
        when: &dyn Fn(f64) -> Option<f64>,
        deep: usize,
        found: &mut Vec<[f64; 2]>,
    ) {
        for t in sounding(p) {
            for c in &t.clips {
                match &c.what {
                    What::Source(id) if t.id.kind == Kind::Voice => {
                        let sound = self.eye.source(id).is_some_and(|s| s.facts.sound);
                        let middle = c.length as f64 / 2.0;
                        if !sound || c.value(Prop::Volume, middle) < 0.02 {
                            continue;
                        }
                        if let (Some(a), Some(b)) = (when(c.at as f64), when(c.end() as f64))
                            && a != b
                        {
                            found.push([a.min(b), a.max(b)]);
                        }
                    }
                    What::Comp(id) if deep < DEEPEST => {
                        let Some(comp) = self.eye.comp(id) else { continue };
                        let when = |at: f64| when(c.at as f64 + outside(c, at));
                        self.speaking(&comp.place, &when, deep + 1, found);
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Span {
    /// What of it lies between two moments of its own time, the earlier one
    /// first.
    fn part(&self, from: f64, to: f64) -> Option<Span> {
        let long = self.at[1] - self.at[0];
        let share = |at: f64| ((at - self.at[0]) / long).clamp(0.0, 1.0);
        let (a, b) = if long > 0.0 { (share(from), share(to)) } else { (share(to), share(from)) };
        if long == 0.0 || b <= a {
            return None;
        }
        let mix = |v: [f64; 2], t: f64| match t {
            0.0 => v[0],
            1.0 => v[1],
            _ => v[0] + (v[1] - v[0]) * t,
        };
        let both = |v: [f64; 2]| [mix(v, a), mix(v, b)];
        let side = |i: usize| both([self.loud[0][i], self.loud[1][i]]);
        let (left, right) = (side(0), side(1));
        Some(Span {
            on: both(self.on),
            at: both(self.at),
            loud: [[left[0], right[0]], [left[1], right[1]]],
        })
    }
}

/// The layers of a place that are not silent.
fn sounding(p: &Place) -> impl Iterator<Item = &Arc<Track>> {
    let solo = p.tracks.iter().any(|t| t.head.solo);
    p.tracks.iter().filter(move |t| {
        let words = matches!(t.id.kind, Kind::Subtitles | Kind::Titles);
        !words && !t.head.muted && (!solo || t.head.solo) && !t.clips.is_empty()
    })
}

/// How far a clip goes on beside its own time, into the one before it and
/// into the one after it: half of the transition there.
fn halves(t: &Track, i: usize) -> [f64; 2] {
    let half = |a: Option<usize>, b: usize| {
        let (a, b) = (t.clips.get(a?)?, t.clips.get(b)?);
        let x = t.transitions.iter().find(|x| x.between[0] == a.id && x.between[1] == b.id)?;
        (a.end() == b.at).then_some(x.length as f64 / 2.0)
    };
    if t.transitions.is_empty() {
        return [0.0; 2];
    }
    [half(i.checked_sub(1), i), half(Some(i), i + 1)].map(|h| h.unwrap_or(0.0))
}

/// Slow, fast, slow.
fn soft(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How loud a clip is `l` pictures after it began, with its fades.
fn loud(c: &Clip, l: f64, halves: [f64; 2]) -> f64 {
    let gone = [l, c.length as f64 - l];
    let fades = [c.fade_in, c.fade_out];
    (0..2).fold(c.value(Prop::Volume, l), |v, i| {
        if halves[i] > 0.0 {
            // One goes and one comes: together they stay as loud.
            v * (((gone[i] / halves[i] + 1.0) / 2.0).clamp(0.0, 1.0) * FRAC_PI_2).sin()
        } else if fades[i] > 0 {
            v * soft(gone[i] / fades[i] as f64)
        } else {
            v
        }
    })
}

/// Where in its source a clip is `l` pictures after it began. Beside its own
/// time it goes on as it was.
fn inside(c: &Clip, l: f64) -> f64 {
    let gone = if l < 0.0 { l * c.value(Prop::Speed, 0.0) } else { c.travel(l) };
    if c.reverse { c.from + c.travel(c.length as f64) - gone } else { c.from + gone }
}

/// The other way round: how long after its beginning a clip comes to this
/// moment of its source. Its beginning or end when it never does.
fn outside(c: &Clip, at: f64) -> f64 {
    let long = c.length as f64;
    let before = |l: f64| if c.reverse { inside(c, l) > at } else { inside(c, l) < at };
    let (mut a, mut b) = (0.0, long);
    if !before(a) || before(b) {
        return if before(b) { b } else { a };
    }
    for _ in 0..40 {
        let mid = (a + b) / 2.0;
        *(if before(mid) { &mut a } else { &mut b }) = mid;
    }
    b
}

/// In order, and what is close together as one.
fn joined(mut all: Vec<[f64; 2]>, near: f64) -> Vec<[f64; 2]> {
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<[f64; 2]> = Vec::new();
    for v in all {
        match out.last_mut() {
            Some(last) if v[0] - last[1] < near => last[1] = last[1].max(v[1]),
            _ => out.push(v),
        }
    }
    out
}

#[cfg(test)]
mod tests;
