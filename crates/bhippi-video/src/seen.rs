//! What is seen at one moment: which clips, where, how large, how bright, and
//! what is done to their colours. Preview, export, thumbnails and agents all
//! go by this list, so they can never disagree.
//!
//! It looks from the top down and stops at the first picture that fills
//! everything. So a thousand layers cost no more than those that can be seen.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use crate::doc::{Clip, Comp, DEEPEST, Id, Kind, Place, Source, Track, Transition, Video, What};
use crate::table::{self, EffectInfo, Prop, Say};

/// Everything that is seen, from the bottom up.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    pub things: Vec<Thing>,
    /// The lowest one fills everything: nothing behind it can be seen.
    pub solid: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Thing {
    Shot(Shot),
    Turn(Turn),
    Words(Words),
    /// Changes everything under it.
    Layer(Layer),
}

/// On the way from one picture to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub kind: Arc<str>,
    /// How far it has come, from 0 to 1.
    pub part: f64,
    /// The one that goes and the one that comes. Nothing: it cannot be seen.
    pub shots: [Option<Box<Shot>>; 2],
}

/// A picture at its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub clip: Arc<Clip>,
    /// Pictures since its clip began. In a transition it may lie before the
    /// clip or after it.
    pub now: f64,
    pub show: Show,
    pub spot: Spot,
    pub opacity: f64,
    pub blend: Blend,
    pub change: Change,
    /// It hides all that is under it.
    pub fills: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Show {
    /// `at` counts pictures of the video from the beginning of the source.
    Source {
        source: Arc<Source>,
        at: f64,
    },
    Comp {
        comp: Arc<Comp>,
        at: f64,
        seen: Arc<Seen>,
    },
    /// Something written in code.
    Code {
        file: Arc<str>,
        at: f64,
    },
}

/// Where a picture lies. At first it takes up the whole video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// From the middle: in widths of the video to the right, in heights down.
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    /// Degrees to the right.
    pub turn: f64,
    /// What is cut off left, right, at the top and at the bottom, in parts of
    /// the picture as it lies there.
    pub crop: [f64; 4],
    /// The point that stays in view when its shape does not fit.
    pub focus: [f64; 2],
    /// All of it is seen, with room beside it. Otherwise it fills the video
    /// and loses its edges.
    pub whole: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Blend {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
    Overlay,
}

/// What is done to colours and shapes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Change {
    pub light: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub warmth: f64,
    pub tint: f64,
    /// A look, and how much of it.
    pub look: Option<(Arc<str>, f64)>,
    /// In the order in which they are done.
    pub effects: Vec<Fx>,
}

/// An effect as it is at one moment.
#[derive(Debug, Clone)]
pub enum Fx {
    /// One of ours, with a value for each of its knobs.
    Known { info: &'static EffectInfo, nums: Vec<f64> },
    /// One written in code.
    Own { kind: Arc<str>, nums: Vec<(Arc<str>, f64)> },
}

/// A title, or a line of subtitles.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub clip: Arc<Clip>,
    pub now: f64,
    pub opacity: f64,
    pub blend: Blend,
    pub change: Change,
    /// Only for subtitles: their style, and where they stand when the video
    /// says so (0 top to 1 bottom).
    pub subtitles: Option<(Arc<str>, Option<f64>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub clip: Arc<Clip>,
    pub now: f64,
    pub opacity: f64,
    /// How what is changed mixes with what was there.
    pub blend: Blend,
    pub change: Change,
}

/// What only those know who have opened the files.
pub trait Files {
    /// Nothing shines through its pictures, so they may hide others.
    fn is_solid(&self, _: &Source) -> bool {
        false
    }

    fn size(&self, s: &Source) -> Option<[u32; 2]> {
        s.facts.picture
    }
}

/// Nobody has opened them.
impl Files for () {}

/// Less than this nobody sees.
const FAINT: f64 = 1.0 / 512.0;

/// Looks at one version of a video.
pub struct Eye {
    video: Arc<Video>,
    sources: HashMap<Id, Arc<Source>>,
    comps: HashMap<Id, Arc<Comp>>,
    subtitles: Arc<str>,
}

impl Eye {
    pub fn new(video: Arc<Video>) -> Self {
        let sources = video.sources.iter().map(|s| (s.id.clone(), s.clone())).collect();
        let comps = video.comps.iter().map(|c| (c.id.clone(), c.clone())).collect();
        let subtitles = Arc::from(&*video.subtitles);
        Self { video, sources, comps, subtitles }
    }

    pub fn video(&self) -> &Arc<Video> {
        &self.video
    }

    pub fn source(&self, id: &str) -> Option<&Arc<Source>> {
        self.sources.get(id)
    }

    pub fn comp(&self, id: &str) -> Option<&Arc<Comp>> {
        self.comps.get(id)
    }

    /// What is seen at a moment of the main timeline, or of a comp's.
    pub fn seen(&self, comp: Option<&str>, at: f64, files: &dyn Files) -> Seen {
        let place = match comp {
            None => Some(&self.video.main),
            Some(id) => self.comps.get(id).map(|c| &c.place),
        };
        place.map(|p| self.look(p, at, 0, files)).unwrap_or_default()
    }

    fn look(&self, p: &Place, at: f64, deep: usize, files: &dyn Files) -> Seen {
        let end = p.end();
        let mut out = Seen::default();
        for t in &p.tracks {
            if t.id.kind.is_sound() || t.head.hidden || t.clips.is_empty() {
                continue;
            }
            let Some(thing) = self.on(t, at, end, deep, files) else { continue };
            out.solid = thing.fills();
            out.things.push(thing);
            if out.solid {
                break;
            }
        }
        out.things.reverse();
        out
    }

    /// What a layer shows.
    fn on(&self, t: &Track, at: f64, end: i64, deep: usize, files: &dyn Files) -> Option<Thing> {
        // A hair before the next picture is meant to be that one.
        let f = (at + 1e-6).floor() as i64;
        let next = t.after(f);
        if !t.transitions.is_empty()
            && let Some((x, cut)) = between(t, next, at)
        {
            let shot = |i: usize, joined| self.shot(&t.clips[i], at, joined, deep, files);
            let shots = [shot(cut - 1, [false, true]), shot(cut, [true, false])];
            if shots.iter().all(Option::is_none) {
                return None;
            }
            // The middle of the picture counts, so both ends look alike.
            let from = t.clips[cut].at as f64 - x.length as f64 / 2.0;
            let part = ((at - from + 0.5) / x.length as f64).clamp(0.0, 1.0);
            return Some(Thing::Turn(Turn {
                kind: x.kind.clone(),
                part,
                shots: shots.map(|s| s.map(Box::new)),
            }));
        }
        let c = if f < 0 {
            // Beside its ends, in a transition, a comp's first and last
            // pictures go on.
            t.clips.first().filter(|c| deep > 0 && c.at == 0)
        } else if f >= end {
            t.clips.last().filter(|c| deep > 0 && c.end() == end)
        } else {
            next.checked_sub(1).map(|i| &t.clips[i]).filter(|c| c.end() > f)
        }?;
        match &c.what {
            What::Text(_) => self.words(c, t.id.kind, at).map(Thing::Words),
            What::Layer => layer(c, at).map(Thing::Layer),
            _ => self.shot(c, at, [false; 2], deep, files).map(Thing::Shot),
        }
    }

    fn words(&self, c: &Arc<Clip>, kind: Kind, at: f64) -> Option<Words> {
        let now = at - c.at as f64;
        let opacity = opacity(c, now, [false; 2]);
        let subtitles = (kind == Kind::Subtitles).then(|| {
            (
                c.say(Say::Style).map_or_else(|| self.subtitles.clone(), Arc::from),
                self.video.subtitles_at,
            )
        });
        let hidden = subtitles.as_ref().is_some_and(|(style, _)| &**style == "none");
        (opacity >= FAINT && !hidden).then(|| Words {
            clip: c.clone(),
            now,
            opacity,
            blend: Blend::of(c),
            change: Change::of(c, now),
            subtitles,
        })
    }

    /// A clip's picture, or nothing when it cannot be seen. `joined`: another
    /// one follows without a gap, so it does not fade there.
    fn shot(
        &self,
        c: &Arc<Clip>,
        at: f64,
        joined: [bool; 2],
        deep: usize,
        files: &dyn Files,
    ) -> Option<Shot> {
        let now = at - c.at as f64;
        let opacity = opacity(c, now, joined);
        let spot = Spot::of(c, now);
        let size = self.video.size;
        if opacity < FAINT || !spot.in_view(size) {
            return None;
        }
        let inner = c.source_beyond(now);
        // Is it solid, and does it have the shape of the video?
        let (show, solid, fits) = match &c.what {
            What::Source(id) => {
                let source = self.sources.get(id)?;
                if !source.has_picture() {
                    return None;
                }
                let last = source.frames(self.video.rate).map_or(f64::MAX, |n| (n - 1.0).max(0.0));
                let fits = files.size(source).is_some_and(|s| same_shape(s, size));
                let solid = files.is_solid(source);
                (Show::Source { source: source.clone(), at: inner.clamp(0.0, last) }, solid, fits)
            }
            What::Comp(id) => {
                let comp = self.comps.get(id).filter(|_| deep < DEEPEST)?;
                let seen = self.look(&comp.place, inner, deep + 1, files);
                if seen.things.is_empty() {
                    return None;
                }
                let solid = seen.solid;
                (Show::Comp { comp: comp.clone(), at: inner, seen: Arc::new(seen) }, solid, true)
            }
            What::Code(file) => (Show::Code { file: file.clone(), at: now }, false, true),
            What::Text(_) | What::Layer => return None,
        };
        let blend = Blend::of(c);
        let change = Change::of(c, now);
        let fills = solid
            && blend == Blend::Normal
            && opacity > 0.999
            && (fits || !spot.whole)
            && spot.fills()
            && !change.opens();
        Some(Shot { clip: c.clone(), now, show, spot, opacity, blend, change, fills })
    }
}

/// The transition at this moment, and which clip comes. `next` is the first
/// clip that starts after it.
fn between(t: &Track, next: usize, at: f64) -> Option<(&Transition, usize)> {
    [next, next.wrapping_sub(1)].into_iter().find_map(|i| {
        let to = t.clips.get(i)?;
        let from = t.clips.get(i.checked_sub(1)?)?;
        let far = at - to.at as f64;
        let x = t.transitions.iter().find(|x| x.between[1] == to.id && x.between[0] == from.id)?;
        let half = x.length as f64 / 2.0;
        (from.end() == to.at && (-half..half).contains(&far)).then_some((x, i))
    })
}

fn opacity(c: &Clip, now: f64, joined: [bool; 2]) -> f64 {
    let part = |gone: f64, long: i64| (gone / long as f64).clamp(0.0, 1.0);
    let mut v = c.value(Prop::Opacity, now);
    if c.fade_in > 0 && !joined[0] {
        v *= part(now + 1.0, c.fade_in);
    }
    if c.fade_out > 0 && !joined[1] {
        v *= part(c.length as f64 - now, c.fade_out);
    }
    v.clamp(0.0, 1.0)
}

fn layer(c: &Arc<Clip>, at: f64) -> Option<Layer> {
    let now = at - c.at as f64;
    let opacity = opacity(c, now, [false; 2]);
    let change = Change::of(c, now);
    (opacity >= FAINT && !change.is_nothing()).then(|| Layer {
        clip: c.clone(),
        now,
        opacity,
        blend: Blend::of(c),
        change,
    })
}

/// Width by height, as far as the eye can tell.
pub fn same_shape(a: [u32; 2], b: [u32; 2]) -> bool {
    let shape = |s: [u32; 2]| f64::from(s[0].max(1)) / f64::from(s[1].max(1));
    (shape(a) / shape(b) - 1.0).abs() < 0.002
}

impl Thing {
    fn fills(&self) -> bool {
        match self {
            Thing::Shot(s) => s.fills,
            // Whatever the way between them is, there is no hole in it.
            Thing::Turn(t) => t.shots.iter().all(|s| s.as_ref().is_some_and(|s| s.fills)),
            Thing::Words(_) | Thing::Layer(_) => false,
        }
    }
}

impl Spot {
    /// Where a clip's picture lies, so many pictures after it began.
    pub fn of(c: &Clip, now: f64) -> Self {
        let v = |p| c.value(p, now);
        Self {
            x: v(Prop::X),
            y: v(Prop::Y),
            scale: v(Prop::Scale),
            turn: v(Prop::Turn),
            crop: [Prop::CropLeft, Prop::CropRight, Prop::CropTop, Prop::CropBottom].map(v),
            focus: [v(Prop::FocusX), v(Prop::FocusY)],
            whole: c.say(Say::Fit) == Some("whole"),
        }
    }

    /// Neither moved nor turned nor cut: it takes up the whole video.
    pub fn is_plain(&self) -> bool {
        self.x == 0.0 && self.y == 0.0 && self.scale == 1.0 && self.is_straight() && !self.is_cut()
    }

    pub fn is_straight(&self) -> bool {
        self.turn % 360.0 == 0.0
    }

    pub fn is_cut(&self) -> bool {
        self.crop.iter().any(|c| *c > 0.0)
    }

    fn fills(&self) -> bool {
        let more = (self.scale - 1.0) / 2.0;
        self.is_straight()
            && !self.is_cut()
            && more > -0.0005
            && self.x.abs() <= more.max(0.0) + 1e-4
            && self.y.abs() <= more.max(0.0) + 1e-4
    }

    /// Does any of it lie inside the picture of the video?
    fn in_view(&self, size: [u32; 2]) -> bool {
        let shape = f64::from(size[0].max(1)) / f64::from(size[1].max(1));
        let (s, c) = self.turn.to_radians().sin_cos();
        let (s, c) = (s.abs(), c.abs());
        let left =
            |a: f64, b: f64| self.crop[0] + self.crop[1] < a && self.crop[2] + self.crop[3] < b;
        left(1.0, 1.0)
            && self.x.abs() < 0.5 + self.scale * (shape * c + s) / 2.0 / shape
            && self.y.abs() < 0.5 + self.scale * (shape * s + c) / 2.0
    }
}

impl Blend {
    fn of(c: &Clip) -> Self {
        match c.say(Say::Blend) {
            Some("add") => Blend::Add,
            Some("screen") => Blend::Screen,
            Some("multiply") => Blend::Multiply,
            Some("overlay") => Blend::Overlay,
            _ => Blend::Normal,
        }
    }
}

impl Change {
    /// Only its colours, `now` pictures after its start.
    pub fn plain(c: &Clip, now: f64) -> Self {
        let v = |p| c.value(p, now);
        let look = c.say(Say::Look).map(|l| (Arc::from(l), v(Prop::Amount)));
        Self {
            light: v(Prop::Light),
            contrast: v(Prop::Contrast),
            saturation: v(Prop::Saturation),
            warmth: v(Prop::Warmth),
            tint: v(Prop::Tint),
            look: look.filter(|(_, much)| *much > 0.0),
            effects: Vec::new(),
        }
    }

    fn of(c: &Clip, now: f64) -> Self {
        let effects = c.effects.iter().filter(|e| !e.off).filter_map(|e| {
            let Some(info) = table::effect(&e.kind) else {
                let nums = e.nums.iter().map(|(n, v)| (n.clone(), v.at(now))).collect();
                return Some(Fx::Own { kind: e.kind.clone(), nums });
            };
            let nums: Vec<f64> = info.knobs.iter().map(|k| e.value(k.name, now)).collect();
            let none = info.knobs[0].name == "amount" && nums[0] == 0.0;
            (!none).then_some(Fx::Known { info, nums })
        });
        Self { effects: effects.collect(), ..Self::plain(c, now) }
    }

    pub fn is_nothing(&self) -> bool {
        self.colours().iter().all(|v| *v == 0.0) && self.look.is_none() && self.effects.is_empty()
    }

    /// Light, contrast, colour, warmth and tint.
    pub fn colours(&self) -> [f64; 5] {
        [self.light, self.contrast, self.saturation, self.warmth, self.tint]
    }

    /// The value of a knob of one of our effects; `usual` when it is not there.
    pub fn knob(&self, effect: &str, knob: &str) -> Option<f64> {
        self.effects.iter().find_map(|e| match e {
            Fx::Known { info, nums } if info.id == effect => {
                info.knobs.iter().position(|k| k.name == knob).map(|i| nums[i])
            }
            _ => None,
        })
    }

    /// Can one look through what it leaves behind?
    fn opens(&self) -> bool {
        self.effects.iter().any(|e| match e {
            Fx::Known { info, .. } => info.id == "green_screen",
            Fx::Own { .. } => true,
        })
    }
}

impl PartialEq for Fx {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Fx::Known { info: a, nums: x }, Fx::Known { info: b, nums: y }) => {
                a.id == b.id && x == y
            }
            (Fx::Own { kind: a, nums: x }, Fx::Own { kind: b, nums: y }) => a == b && x == y,
            _ => false,
        }
    }
}

impl Clip {
    /// Like [`Clip::source_at`], also before the clip begins: there it goes on
    /// backwards at the speed it begins with.
    fn source_beyond(&self, now: f64) -> f64 {
        if now >= 0.0 {
            return self.source_at(now);
        }
        let back = now * self.value(Prop::Speed, 0.0);
        self.source_at(0.0) + if self.reverse { -back } else { back }
    }
}

// ----- the same picture as before? -----

impl Seen {
    /// Two moments with the same mark look the same, as long as the files
    /// do. So a finished picture can be used again after any change that does
    /// not touch it.
    pub fn mark(&self) -> u64 {
        let mut m = Mark(DefaultHasher::new());
        m.seen(self);
        m.0.finish()
    }

    /// How many clips are seen, through comps.
    pub fn count(&self) -> usize {
        let of = |s: &Shot| match &s.show {
            Show::Comp { seen, .. } => seen.count(),
            _ => 1,
        };
        let all = self.things.iter().map(|t| match t {
            Thing::Shot(s) => of(s),
            Thing::Turn(t) => t.shots.iter().flatten().map(|s| of(s)).sum(),
            Thing::Words(_) | Thing::Layer(_) => 1,
        });
        all.sum()
    }

    /// Every source that is seen, and at which moment of it, through comps.
    pub fn sources<'a>(&'a self, found: &mut dyn FnMut(&'a Shot, &'a Arc<Source>, f64)) {
        let mut shot = |s: &'a Shot| match &s.show {
            Show::Source { source, at } => found(s, source, *at),
            Show::Comp { seen, .. } => seen.sources(found),
            Show::Code { .. } => {}
        };
        for t in &self.things {
            match t {
                Thing::Shot(s) => shot(s),
                Thing::Turn(t) => t.shots.iter().flatten().for_each(|s| shot(s)),
                Thing::Words(_) | Thing::Layer(_) => {}
            }
        }
    }
}

struct Mark(DefaultHasher);

impl Mark {
    fn num(&mut self, v: f64) {
        // 0 and -0 are the same.
        (v + 0.0).to_bits().hash(&mut self.0);
    }

    fn nums(&mut self, all: &[f64]) {
        all.iter().for_each(|v| self.num(*v));
    }

    fn seen(&mut self, s: &Seen) {
        s.things.len().hash(&mut self.0);
        for t in &s.things {
            std::mem::discriminant(t).hash(&mut self.0);
            match t {
                Thing::Shot(s) => self.shot(s),
                Thing::Turn(t) => {
                    t.kind.hash(&mut self.0);
                    self.num(t.part);
                    for s in &t.shots {
                        s.is_some().hash(&mut self.0);
                        s.iter().for_each(|s| self.shot(s));
                    }
                }
                Thing::Words(w) => self.words(w),
                Thing::Layer(l) => {
                    self.num(l.opacity);
                    l.blend.hash(&mut self.0);
                    self.change(&l.change, l.now, l.clip.length);
                }
            }
        }
    }

    fn shot(&mut self, s: &Shot) {
        std::mem::discriminant(&s.show).hash(&mut self.0);
        match &s.show {
            Show::Source { source, at } => {
                source.id.hash(&mut self.0);
                source.origin.path().hash(&mut self.0);
                self.num(*at);
            }
            Show::Comp { seen, .. } => self.seen(seen),
            Show::Code { file, at } => {
                file.hash(&mut self.0);
                self.num(*at);
            }
        }
        let p = &s.spot;
        self.nums(&[p.x, p.y, p.scale, p.turn, s.opacity]);
        self.nums(&p.crop);
        self.nums(&p.focus);
        (p.whole, s.blend).hash(&mut self.0);
        self.change(&s.change, s.now, s.clip.length);
    }

    fn change(&mut self, c: &Change, now: f64, length: i64) {
        self.nums(&c.colours());
        if let Some((look, much)) = &c.look {
            look.hash(&mut self.0);
            self.num(*much);
        }
        c.effects.len().hash(&mut self.0);
        for e in &c.effects {
            match e {
                Fx::Known { info, nums } => {
                    info.id.hash(&mut self.0);
                    self.nums(nums);
                }
                Fx::Own { kind, nums } => {
                    kind.hash(&mut self.0);
                    for (n, v) in nums {
                        n.hash(&mut self.0);
                        self.num(*v);
                    }
                }
            }
        }
        // Some of them move by themselves.
        if !c.effects.is_empty() {
            self.num(now);
            length.hash(&mut self.0);
        }
    }

    fn words(&mut self, w: &Words) {
        let c = &w.clip;
        c.text().hash(&mut self.0);
        c.says.hash(&mut self.0);
        for (p, v) in &c.nums {
            p.hash(&mut self.0);
            self.num(v.at(w.now));
        }
        for word in c.words.iter() {
            word.text.hash(&mut self.0);
            self.num(word.at);
        }
        self.change(&w.change, w.now, c.length);
        self.nums(&[w.now, w.opacity, c.length as f64]);
        if let Some((style, at)) = &w.subtitles {
            style.hash(&mut self.0);
            self.num(at.unwrap_or(-1.0));
        }
    }
}

#[cfg(test)]
mod tests;
