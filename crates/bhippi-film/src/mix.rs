//! The sound of a video: everything that is heard, added up.
//!
//! What plays and how loud is decided in the document
//! (`bhippi_video::heard`), a hundredth of a second at a time. Here the
//! samples come from the tapes of the sources, faster and slower ones without
//! another pitch, and a limiter takes back what is too loud for any speaker.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use bhippi_video::doc::Source;
use bhippi_video::heard::{Ear, Sound};

use crate::copy::Tape;
use crate::sound::stretch::Stretch;
use crate::sound::{RATE, Stereo};

/// The samples of a source: 48,000 a second, quiet where there are none.
pub trait Reel: Send + Sync {
    fn read(&self, from: i64, out: &mut [Stereo]);
}

impl Reel for Tape {
    fn read(&self, from: i64, out: &mut [Stereo]) {
        Tape::read(self, from, out);
    }
}

/// Whoever has the samples. None as long as nobody does: the rest plays on.
pub trait Reels: Send {
    fn reel(&mut self, source: &Arc<Source>) -> Option<Arc<dyn Reel>>;
}

/// Samples in which everything goes evenly from one end to the other.
const BLOCK: usize = 480;
/// So many of them are made at a time. A little from a hundred files, and
/// often, takes longer than more of it now and then.
const FORWARDS: i64 = 5;
const BACKWARDS: i64 = 50;
/// So many samples are kept: at another speed some are read again.
const KEEP: usize = 48_000;
/// A little further on than that it does not begin anew.
const NEAR: i64 = 4_800;
/// No sample is larger than this: 1 dB below the most there can be.
const MOST: f32 = 0.891_25;
/// How much of what it was taken back comes again in each block.
const AGAIN: f32 = 0.1;
/// Slower or faster than this nobody can tell what it is.
const SPEEDS: (f64, f64) = (0.1, 8.0);

/// Another version of the video for a mixer that is at work.
#[derive(Default)]
pub struct Next(Mutex<Option<Arc<Ear>>>);

impl Next {
    pub fn put(&self, ear: Arc<Ear>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(ear);
    }

    fn take(&self) -> Option<Arc<Ear>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

pub struct Mixer {
    ear: Arc<Ear>,
    next: Arc<Next>,
    reels: Box<dyn Reels>,
    /// How each sound that plays goes on, by its way through the comps.
    lines: HashMap<u64, Line>,
    /// What is made, from this sample on, and the ones right before it.
    from: i64,
    made: VecDeque<Stereo>,
    before: Vec<Stereo>,
    limit: Limit,
    /// What was read last.
    last: [i64; 2],
}

/// One clip that is heard.
struct Line {
    source: Arc<Source>,
    reel: Option<Arc<dyn Reel>>,
    /// The sample after the last one it gave.
    next: i64,
    /// At its own speed: how far its source is ahead of the video.
    ahead: i64,
    stretch: Option<Box<Stretch>>,
    /// Read before it is needed: from this one on.
    from: i64,
    some: Vec<Stereo>,
}

impl Mixer {
    pub fn new(ear: Arc<Ear>, reels: Box<dyn Reels>, next: Arc<Next>) -> Self {
        Self {
            ear,
            next,
            reels,
            lines: HashMap::new(),
            from: 0,
            made: VecDeque::new(),
            before: Vec::new(),
            limit: Limit::default(),
            last: [i64::MIN; 2],
        }
    }

    /// The samples from this one on. Quickest one after the other, but any
    /// order will do.
    pub fn read(&mut self, from: i64, out: &mut [Stereo]) {
        let to = from + out.len() as i64;
        let ear = self.next.take();
        if let Some(ear) = ear {
            // From the old version into the new one, or it would knock.
            let [a, b] = self.last;
            let side = if b == from { Some(true) } else { (to == a).then_some(false) };
            if side.is_some() {
                self.get(from, out);
            }
            let old = side.map(|_| out.to_vec());
            (self.ear, self.last) = (ear, [i64::MIN; 2]);
            self.begin(from);
            self.get(from, out);
            if let (Some(old), Some(forwards)) = (old, side) {
                let n = old.len() as f32;
                for (i, (new, old)) in out.iter_mut().zip(&old).enumerate() {
                    let t = (i as f32 + 0.5) / n;
                    blend(old, new, if forwards { t } else { 1.0 - t });
                }
            }
        } else {
            self.get(from, out);
        }
        self.last = [from, to];
    }

    fn end(&self) -> i64 {
        self.from + self.made.len() as i64
    }

    fn get(&mut self, from: i64, out: &mut [Stereo]) {
        let to = from + out.len() as i64;
        let on = from >= self.from && from <= self.end() + NEAR;
        let back = from < self.from && to >= self.from && to <= self.end();
        if !(on || back) || self.made.is_empty() {
            self.begin(from);
        }
        while self.from > from {
            self.backwards();
        }
        while self.end() < to {
            self.forwards();
        }
        let first = (from - self.from) as usize;
        let (a, b) = self.made.as_slices();
        for (i, out) in out.iter_mut().enumerate() {
            let i = first + i;
            *out = if i < a.len() { a[i] } else { b[i - a.len()] };
        }
        self.forget(from);
    }

    /// What is far away by now goes.
    fn forget(&mut self, from: i64) {
        let behind = from - self.from;
        if behind > (KEEP * 2) as i64 {
            let n = behind as usize / BLOCK * BLOCK - KEEP;
            self.before = self.made.range(n - BLOCK..n).copied().collect();
            self.made.drain(..n);
            self.from += n as i64;
        } else if self.end() - from > (KEEP * 2) as i64 {
            self.made.truncate(KEEP);
            // Nothing goes on from there.
            self.limit = Limit::default();
            self.lines.clear();
        }
    }

    fn begin(&mut self, from: i64) {
        self.lines.clear();
        self.made.clear();
        self.limit = Limit::default();
        // A block more: backwards it is needed.
        self.from = (from.div_euclid(BLOCK as i64) - 1) * BLOCK as i64;
        while self.made.len() < BLOCK * 2 {
            self.forwards();
        }
        self.before = self.made.drain(..BLOCK).collect();
        self.from += BLOCK as i64;
    }

    fn forwards(&mut self) {
        // The last one waits in the limiter.
        let from = self.end() + self.limit.waits() as i64;
        let mut lines = std::mem::take(&mut self.lines);
        for b in self.mixed(&mut lines, from, FORWARDS) {
            self.limit.push(b, &mut self.made);
        }
        let to = from + FORWARDS * BLOCK as i64;
        lines.retain(|_, l| l.next >= to);
        self.lines = lines;
    }

    /// A longer piece before the first one, made by itself. Where they meet
    /// one goes into the other.
    fn backwards(&mut self) {
        let from = self.from - (BACKWARDS + 1) * BLOCK as i64;
        let (mut limit, mut made) = (Limit::default(), VecDeque::new());
        for b in self.mixed(&mut HashMap::new(), from, BACKWARDS + 2) {
            limit.push(b, &mut made);
        }
        let last = made.len() - BLOCK;
        for (i, (new, old)) in made.range_mut(last..).zip(&self.before).enumerate() {
            blend(old, new, 1.0 - (i as f32 + 0.5) / BLOCK as f32);
        }
        self.before = made.drain(..BLOCK).collect();
        self.from -= BACKWARDS * BLOCK as i64;
        made.append(&mut self.made);
        self.made = made;
    }

    /// So many blocks as they are, however loud.
    fn mixed(&mut self, lines: &mut HashMap<u64, Line>, from: i64, n: i64) -> Vec<Vec<Stereo>> {
        let (num, den) = self.ear.rate().parts();
        // Samples for one picture.
        let per = f64::from(RATE) * f64::from(den) / f64::from(num);
        let one = |i: i64| {
            let from = from + i * BLOCK as i64;
            let mut out = vec![[0.0; 2]; BLOCK];
            for s in self.ear.heard(from as f64 / per, (from + BLOCK as i64) as f64 / per) {
                let line = lines.entry(s.way).or_insert_with(|| Line::new(&s));
                if !line.is_of(&s.source) {
                    *line = Line::new(&s);
                }
                if line.reel.is_none() {
                    line.reel = self.reels.reel(&s.source);
                }
                line.add(&s, per, from, &mut out);
            }
            out
        };
        (0..n).map(one).collect()
    }
}

/// `new` becomes as much of itself as `t` says, the rest is `old`.
fn blend(old: &Stereo, new: &mut Stereo, t: f32) {
    *new = [0, 1].map(|s| old[s] + (new[s] - old[s]) * t);
}

impl Line {
    fn new(s: &Sound) -> Self {
        let (source, some) = (s.source.clone(), Vec::new());
        Self { source, reel: None, next: i64::MIN, ahead: 0, stretch: None, from: 0, some }
    }

    /// The same source, maybe out of another version of the video.
    fn is_of(&mut self, source: &Arc<Source>) -> bool {
        if !Arc::ptr_eq(&self.source, source) {
            if self.source != *source {
                return false;
            }
            self.source = source.clone();
        }
        true
    }

    /// Adds its part of the block that begins with this sample.
    fn add(&mut self, s: &Sound, per: f64, from: i64, out: &mut [Stereo]) {
        let Some(reel) = self.reel.clone() else { return };
        // Whole samples: where one clip ends the next begins.
        let [a, b] = s.on.map(|on| ((on * per).round() as i64 - from).clamp(0, BLOCK as i64));
        let speed = (s.at[1] - s.at[0]) / (s.on[1] - s.on[0]);
        if a >= b || !(SPEEDS.0..=SPEEDS.1).contains(&speed.abs()) {
            return;
        }
        let (first, n) = (from + a, (b - a) as usize);
        let goes_on = self.next == first;
        self.next = first + n as i64;
        let mut some = [[0.0; 2]; BLOCK];
        let some = &mut some[..n];
        // Backwards everything is counted from the other end.
        let back = speed < 0.0;
        let (at, speed) = (if back { -s.at[0] } else { s.at[0] } * per, speed.abs());
        if (speed - 1.0).abs() < 1e-6 && !(goes_on && self.stretch.is_some()) {
            let ahead = at - s.on[0] * per;
            // A sum that ends in a half must not go to and fro.
            if !goes_on || (ahead - self.ahead as f64).abs() > 0.9 {
                self.ahead = ahead.round() as i64;
            }
            self.stretch = None;
            self.read(&*reel, first + self.ahead, back, some);
        } else {
            let mut stretch = self.stretch.take().unwrap_or_default();
            let mut read = |from: i64, out: &mut [Stereo]| turned(&*reel, from, back, out);
            if !goes_on {
                stretch.begin(at, &mut read);
            }
            stretch.next(some, &mut |i| at + i as f64 * speed, &mut read);
            self.stretch = Some(stretch);
        }
        louder(&mut out[a as usize..], some, s.loud);
    }

    /// Reads more than it needs, for the blocks that follow.
    fn read(&mut self, reel: &dyn Reel, from: i64, back: bool, out: &mut [Stereo]) {
        let there = from - self.from;
        let to = there + out.len() as i64;
        if there < 0 || to > self.some.len() as i64 {
            self.some.resize(BLOCK * FORWARDS as usize, [0.0; 2]);
            self.from = from;
            turned(reel, from, back, &mut self.some);
        }
        out.copy_from_slice(&self.some[(from - self.from) as usize..][..out.len()]);
    }
}

/// Samples of a source, forwards or from the end to the beginning.
fn turned(reel: &dyn Reel, from: i64, back: bool, out: &mut [Stereo]) {
    if back {
        reel.read(-from - out.len() as i64, out);
        out.reverse();
    } else {
        reel.read(from, out);
    }
}

/// Adds samples, evenly from as loud at the beginning to as loud at the end.
fn louder(out: &mut [Stereo], some: &[Stereo], loud: [[f64; 2]; 2]) {
    let [l, r] = [0, 1].map(|s| loud[0][s] as f32);
    let n = some.len() as f32;
    let [lift, rift] = [0, 1].map(|s| (loud[1][s] - loud[0][s]) as f32 / n);
    for (i, (out, s)) in out.iter_mut().zip(some).enumerate() {
        let i = i as f32;
        out[0] += s[0] * (l + lift * i);
        out[1] += s[1] * (r + rift * i);
    }
}

/// Takes back what is too loud. It knows the block after the one it gives,
/// so it is quiet enough before something loud begins.
struct Limit {
    /// The block that waits for the next one, and how much of it may be heard.
    waits: Option<(Vec<Stereo>, f32)>,
    /// How much of the last sample it gave.
    now: f32,
}

impl Default for Limit {
    fn default() -> Self {
        Self { waits: None, now: 1.0 }
    }
}

impl Limit {
    fn waits(&self) -> usize {
        self.waits.as_ref().map_or(0, |w| w.0.len())
    }

    fn push(&mut self, block: Vec<Stereo>, out: &mut VecDeque<Stereo>) {
        let most = block.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
        let may = if most > MOST { MOST / most } else { 1.0 };
        let Some((mut ready, own)) = self.waits.replace((block, may)) else {
            self.now = may;
            return;
        };
        // Both ends are quiet enough for this block, so all of it is.
        let to = own.min(may).min(self.now + (1.0 - self.now) * AGAIN + 1e-4);
        if self.now < 1.0 || to < 1.0 {
            let step = (to - self.now) / ready.len() as f32;
            for (i, s) in ready.iter_mut().enumerate() {
                let much = self.now + step * i as f32;
                *s = s.map(|v| v * much);
            }
        }
        self.now = to;
        out.extend(ready);
    }
}

#[cfg(test)]
mod tests;
