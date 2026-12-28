//! The video: layers with clips on them, comps, markers, notes, sources.
//!
//! Every layer and every clip is shared (`Arc`): a changed video is a new
//! value that keeps all that did not change, so the history can hold every
//! step and one change among twenty thousand clips stays quick.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::json::Node;
use crate::table::{Named, Prop, Say, on};
use crate::time::Rate;

pub type Id = Arc<str>;

/// Fields a later version wrote and this one does not know. They are kept.
pub type Extra = Vec<(String, Node)>;

// ----- layers -----

/// The kinds of layers, from top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Subtitles,
    Titles,
    Overlay,
    Picture,
    Voice,
    Music,
    Effects,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Subtitles,
        Kind::Titles,
        Kind::Overlay,
        Kind::Picture,
        Kind::Voice,
        Kind::Music,
        Kind::Effects,
    ];

    /// Its word in the file and in commands.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Subtitles => "subtitles",
            Kind::Titles => "titles",
            Kind::Overlay => "overlay",
            Kind::Picture => "picture",
            Kind::Voice => "voice",
            Kind::Music => "music",
            Kind::Effects => "effects",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Subtitles => "Subtitles",
            Kind::Titles => "Titles",
            Kind::Overlay => "Overlay",
            Kind::Picture => "Picture",
            Kind::Voice => "Voice",
            Kind::Music => "Music",
            Kind::Effects => "Effects",
        }
    }

    pub fn read(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.word().eq_ignore_ascii_case(word))
    }

    /// Is it heard and not seen?
    pub fn is_sound(self) -> bool {
        self >= Kind::Voice
    }

    /// Pictures lie here: the main picture and the overlays.
    pub fn is_picture(self) -> bool {
        matches!(self, Kind::Overlay | Kind::Picture)
    }
}

/// A layer: its kind and its number. `titles` is `titles 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackId {
    pub kind: Kind,
    pub no: u32,
}

impl TrackId {
    pub const PICTURE: TrackId = TrackId { kind: Kind::Picture, no: 1 };

    pub fn first(kind: Kind) -> Self {
        TrackId { kind, no: 1 }
    }

    /// `titles`, `titles 2`, `overlay 14`.
    pub fn read(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let kind = Kind::read(words.next()?)?;
        let no = words.next().map_or(Some(1), |n| n.parse().ok())?;
        (words.next().is_none() && no >= 1 && (no == 1 || kind != Kind::Picture))
            .then_some(TrackId { kind, no })
    }

    pub fn label(self) -> String {
        if self.no == 1 {
            self.kind.label().into()
        } else {
            format!("{} {}", self.kind.label(), self.no)
        }
    }
}

impl fmt::Display for TrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.no == 1 {
            f.write_str(self.kind.word())
        } else {
            write!(f, "{} {}", self.kind.word(), self.no)
        }
    }
}

/// What is set on a layer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Head {
    pub name: Option<String>,
    pub hidden: bool,
    pub muted: bool,
    pub solo: bool,
    pub locked: bool,
    /// Added by hand: it stays when it is empty.
    pub keep: bool,
    pub volume: Option<f64>,
    /// Goes down by this many dB while somebody speaks.
    pub duck: Option<f64>,
    pub extra: Extra,
}

impl Head {
    pub fn is_plain(&self) -> bool {
        *self == Head::default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub head: Head,
    /// In order; two never lie over one another.
    pub clips: Vec<Arc<Clip>>,
    pub transitions: Vec<Transition>,
}

impl Track {
    pub fn new(id: TrackId) -> Self {
        Track { id, head: Head::default(), clips: Vec::new(), transitions: Vec::new() }
    }

    pub fn end(&self) -> i64 {
        self.clips.last().map_or(0, |c| c.end())
    }

    /// The first clip that starts after this moment.
    pub fn after(&self, at: i64) -> usize {
        self.clips.partition_point(|c| c.at <= at)
    }

    /// The clip that is there at this moment.
    pub fn hit(&self, at: i64) -> Option<&Arc<Clip>> {
        let c = self.clips.get(self.after(at).checked_sub(1)?)?;
        (c.end() > at).then_some(c)
    }

    /// Nothing between these two moments, apart from the clip `skip`?
    pub fn free(&self, from: i64, to: i64, skip: Option<&str>) -> bool {
        let mut i = self.clips.partition_point(|c| c.end() <= from);
        while let Some(c) = self.clips.get(i) {
            if c.at >= to {
                return true;
            }
            if skip != Some(&*c.id) {
                return false;
            }
            i += 1;
        }
        true
    }

    /// The clips seen between two moments.
    pub fn between(&self, from: i64, to: i64) -> &[Arc<Clip>] {
        let a = self.clips.partition_point(|c| c.end() <= from);
        let b = self.clips.partition_point(|c| c.at < to);
        &self.clips[a..b.max(a)]
    }

    pub fn label(&self) -> String {
        self.head.name.clone().unwrap_or_else(|| self.id.label())
    }

    /// The same as another version? What both share is not looked at.
    pub fn same(&self, o: &Track) -> bool {
        self.id == o.id
            && self.clips.len() == o.clips.len()
            && self.head == o.head
            && self.transitions == o.transitions
            && self.clips.iter().zip(&o.clips).all(|(a, b)| alike(a, b))
    }
}

/// The same thing in the same memory, or one that says the same.
pub(crate) fn alike<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
    Arc::ptr_eq(a, b) || **a == **b
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    pub id: Id,
    /// The clip before the cut and the one after it.
    pub between: [Id; 2],
    pub kind: Arc<str>,
    pub length: i64,
    pub extra: Extra,
}

// ----- numbers that may move -----

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Ease {
    #[default]
    Smooth,
    Steady,
    In,
    Out,
    Strong,
    Snap,
    Spring,
    Hold,
    /// Drawn by hand: the two handles of a curve, as in CSS.
    Curve([f64; 4]),
}

impl Ease {
    pub fn read(word: &str) -> Option<Ease> {
        Some(match word.to_ascii_lowercase().as_str() {
            "smooth" => Ease::Smooth,
            "steady" | "linear" => Ease::Steady,
            "in" => Ease::In,
            "out" => Ease::Out,
            "strong" => Ease::Strong,
            "snap" => Ease::Snap,
            "spring" => Ease::Spring,
            "hold" => Ease::Hold,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Ease::Smooth => "smooth",
            Ease::Steady => "steady",
            Ease::In => "in",
            Ease::Out => "out",
            Ease::Strong => "strong",
            Ease::Snap => "snap",
            Ease::Spring => "spring",
            Ease::Hold => "hold",
            Ease::Curve(_) => "curve",
        }
    }

    /// From 0 to 1, how far it has come after part `t` of the time.
    pub fn at(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Smooth => t * t * (3.0 - 2.0 * t),
            Ease::Steady => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::Strong if t < 0.5 => 4.0 * t * t * t,
            Ease::Strong => 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0,
            Ease::Snap if t >= 1.0 => 1.0,
            Ease::Snap => 1.0 - 2f64.powf(-10.0 * t),
            Ease::Spring if t <= 0.0 => 0.0,
            Ease::Spring if t >= 1.0 => 1.0,
            Ease::Spring => (1.0 + 2.2 * (t - 1.0).powi(3) + 1.2 * (t - 1.0).powi(2)).max(0.0),
            Ease::Hold => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::Curve([x1, y1, x2, y2]) => {
                let bez = |a: f64, b: f64, u: f64| {
                    let v = 1.0 - u;
                    3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
                };
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..24 {
                    let mid = (lo + hi) / 2.0;
                    if bez(x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0), mid) < t {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                bez(y1, y2, (lo + hi) / 2.0)
            }
        }
    }
}

/// A keyframe, counted from the start of its clip. `ease` is how it is reached.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    pub at: i64,
    pub value: f64,
    pub ease: Ease,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Num {
    Still(f64),
    /// In order, one for a moment, at least one.
    Keys(Arc<[Key]>),
}

impl Num {
    /// Keyframes in order, the last one wins where two are at one moment.
    pub fn keys(mut list: Vec<Key>) -> Option<Num> {
        list.sort_by_key(|k| k.at);
        let mut out: Vec<Key> = Vec::with_capacity(list.len());
        for k in list {
            match out.last_mut() {
                Some(last) if last.at == k.at => *last = k,
                _ => out.push(k),
            }
        }
        (!out.is_empty()).then(|| Num::Keys(out.into()))
    }

    pub fn at(&self, l: f64) -> f64 {
        match self {
            Num::Still(v) => *v,
            Num::Keys(k) => {
                let i = k.partition_point(|q| (q.at as f64) <= l);
                let Some(b) = k.get(i) else { return k[k.len() - 1].value };
                let Some(a) = i.checked_sub(1).map(|i| &k[i]) else { return b.value };
                let t = (l - a.at as f64) / (b.at - a.at) as f64;
                a.value + (b.value - a.value) * b.ease.at(t)
            }
        }
    }

    pub fn list(&self) -> &[Key] {
        match self {
            Num::Still(_) => &[],
            Num::Keys(k) => k,
        }
    }

    pub fn moves(&self) -> bool {
        matches!(self, Num::Keys(_))
    }

    pub(crate) fn shifted(&self, by: i64) -> Num {
        match self {
            Num::Still(v) => Num::Still(*v),
            Num::Keys(k) => Num::Keys(k.iter().map(|q| Key { at: q.at + by, ..*q }).collect()),
        }
    }

    pub(crate) fn map(&self, f: impl Fn(f64) -> f64) -> Num {
        match self {
            Num::Still(v) => Num::Still(f(*v)),
            Num::Keys(k) => Num::Keys(k.iter().map(|q| Key { value: f(q.value), ..*q }).collect()),
        }
    }

    /// Stretched in time: a clip that plays twice as fast has its keyframes twice as close.
    pub(crate) fn stretched(&self, by: f64) -> Num {
        match self {
            Num::Still(v) => Num::Still(*v),
            Num::Keys(k) => {
                let list =
                    k.iter().map(|q| Key { at: (q.at as f64 * by).round() as i64, ..*q }).collect();
                Num::keys(list).unwrap_or(Num::Still(0.0))
            }
        }
    }
}

// ----- clips -----

/// What a clip shows or plays.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// A file, a 3D shot or a drawing: one of the video's sources.
    Source(Id),
    /// A title, or a line of subtitles.
    Text(Arc<str>),
    /// A video inside the video.
    Comp(Id),
    /// Something written in code, by its file.
    Code(Arc<str>),
    /// Nothing of its own: its effects and colours change what is under it.
    Layer,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    /// `glow`, or `own:rain` for one written in code.
    pub kind: Arc<str>,
    pub off: bool,
    pub nums: Vec<(Arc<str>, Num)>,
    pub extra: Extra,
}

impl Effect {
    pub fn new(kind: &str) -> Self {
        Effect { kind: kind.into(), off: false, nums: Vec::new(), extra: Vec::new() }
    }

    pub fn num(&self, name: &str) -> Option<&Num> {
        self.nums.iter().find(|(n, _)| &**n == name).map(|(_, v)| v)
    }

    /// Its number at a moment, or what is usual for it.
    pub fn value(&self, name: &str, l: f64) -> f64 {
        self.num(name).map(|n| n.at(l)).unwrap_or_else(|| {
            crate::table::effect(&self.kind)
                .and_then(|e| e.knobs.iter().find(|k| k.name == name))
                .map_or(0.0, |k| k.usual)
        })
    }

    pub fn set(&mut self, name: &str, v: Num) {
        match self.nums.iter_mut().find(|(n, _)| &**n == name) {
            Some((_, old)) => *old = v,
            None => self.nums.push((name.into(), v)),
        }
    }
}

/// Where a clip gets its place from. `by` is added to it.
#[derive(Debug, Clone, PartialEq)]
pub enum Tie {
    /// Starts when that clip ends.
    After {
        clip: Id,
        by: i64,
    },
    /// Starts with it.
    With {
        clip: Id,
        by: i64,
    },
    /// Starts when a word is said in it; `nth` counts from 1.
    Word {
        clip: Id,
        word: Arc<str>,
        nth: u32,
        by: i64,
    },
    Marker {
        marker: Id,
        by: i64,
    },
}

impl Tie {
    pub fn by(&self) -> i64 {
        match self {
            Tie::After { by, .. }
            | Tie::With { by, .. }
            | Tie::Word { by, .. }
            | Tie::Marker { by, .. } => *by,
        }
    }

    pub fn set_by(&mut self, new: i64) {
        match self {
            Tie::After { by, .. }
            | Tie::With { by, .. }
            | Tie::Word { by, .. }
            | Tie::Marker { by, .. } => *by = new,
        }
    }

    pub fn clip(&self) -> Option<&Id> {
        match self {
            Tie::After { clip, .. } | Tie::With { clip, .. } | Tie::Word { clip, .. } => Some(clip),
            Tie::Marker { .. } => None,
        }
    }
}

/// A spoken word and when it starts, in seconds from the start of its clip.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: Arc<str>,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub id: Id,
    pub what: What,
    /// Where it starts and how long it is, in pictures of the video.
    pub at: i64,
    pub length: i64,
    /// Where it starts inside its source, in pictures of the video. After a
    /// cut at another speed this may lie between two pictures.
    pub from: f64,
    pub reverse: bool,
    pub fade_in: i64,
    pub fade_out: i64,
    /// Only what is not as usual, in the order of the enum.
    pub nums: Vec<(Prop, Num)>,
    pub says: Vec<(Say, Arc<str>)>,
    pub effects: Vec<Effect>,
    pub words: Arc<[Word]>,
    /// Clips with the same word here move together.
    pub link: Option<Id>,
    pub tied: Option<Tie>,
    pub extra: Extra,
}

impl Clip {
    pub fn new(id: Id, what: What, at: i64, length: i64) -> Self {
        Clip {
            id,
            what,
            at,
            length,
            from: 0.0,
            reverse: false,
            fade_in: 0,
            fade_out: 0,
            nums: Vec::new(),
            says: Vec::new(),
            effects: Vec::new(),
            words: Arc::from([]),
            link: None,
            tied: None,
            extra: Vec::new(),
        }
    }

    pub fn end(&self) -> i64 {
        self.at + self.length
    }

    pub fn is_text(&self) -> bool {
        matches!(self.what, What::Text(_))
    }

    pub fn text(&self) -> Option<&str> {
        match &self.what {
            What::Text(t) => Some(t),
            _ => None,
        }
    }

    pub fn source(&self) -> Option<&Id> {
        match &self.what {
            What::Source(s) => Some(s),
            _ => None,
        }
    }

    pub fn comp(&self) -> Option<&Id> {
        match &self.what {
            What::Comp(c) => Some(c),
            _ => None,
        }
    }

    /// What may be set on it, on a layer of this kind (see [`on`]).
    pub fn takes(&self, kind: Kind) -> u8 {
        match &self.what {
            What::Text(_) if kind == Kind::Subtitles => on::SUBTITLE,
            What::Text(_) => on::TEXT,
            What::Layer => on::LAYER,
            _ if kind.is_sound() => on::SOUND,
            _ => on::PICTURE,
        }
    }

    pub fn num(&self, p: Prop) -> Option<&Num> {
        self.nums.iter().find(|(q, _)| *q == p).map(|(_, v)| v)
    }

    /// What a number is when nobody has set it.
    pub fn usual(&self, p: Prop) -> f64 {
        match p {
            Prop::X if self.is_text() => 0.5,
            Prop::Y if self.is_text() => 0.45,
            _ => p.info().usual,
        }
    }

    /// The value of a number at a moment counted from the clip's start.
    pub fn value(&self, p: Prop, l: f64) -> f64 {
        self.num(p).map_or_else(|| self.usual(p), |n| n.at(l))
    }

    /// Sets a number. What is as usual is not kept.
    pub fn set(&mut self, p: Prop, v: Num) {
        let usual = matches!(v, Num::Still(x) if x == self.usual(p));
        match self.nums.binary_search_by_key(&p, |(q, _)| *q) {
            Ok(i) if usual => {
                self.nums.remove(i);
            }
            Ok(i) => self.nums[i].1 = v,
            Err(_) if usual => {}
            Err(i) => self.nums.insert(i, (p, v)),
        }
    }

    pub fn say(&self, s: Say) -> Option<&str> {
        self.says.iter().find(|(q, _)| *q == s).map(|(_, v)| &**v)
    }

    /// Sets a word; an empty one is taken away.
    pub fn set_say(&mut self, s: Say, v: &str) {
        match self.says.binary_search_by_key(&s, |(q, _)| *q) {
            Ok(i) if v.is_empty() => {
                self.says.remove(i);
            }
            Ok(i) => self.says[i].1 = v.into(),
            Err(_) if v.is_empty() => {}
            Err(i) => self.says.insert(i, (s, v.into())),
        }
    }

    pub fn effect(&self, kind: &str) -> Option<&Effect> {
        self.effects.iter().find(|e| &*e.kind == kind)
    }

    pub fn effect_mut(&mut self, kind: &str) -> &mut Effect {
        let i = self.effects.iter().position(|e| &*e.kind == kind).unwrap_or_else(|| {
            self.effects.push(Effect::new(kind));
            self.effects.len() - 1
        });
        &mut self.effects[i]
    }

    /// Does anything on it have keyframes?
    pub fn moves(&self) -> bool {
        self.nums.iter().any(|(_, n)| n.moves())
            || self.effects.iter().any(|e| e.nums.iter().any(|(_, n)| n.moves()))
    }

    /// How much of its source has gone by after `l` pictures.
    pub fn travel(&self, l: f64) -> f64 {
        match self.num(Prop::Speed) {
            None => l,
            Some(Num::Still(v)) => l * v,
            Some(n) => {
                let l = l.max(0.0);
                let whole = l.floor() as i64;
                let mut sum = 0.0;
                let mut before = n.at(0.0);
                for i in 0..whole {
                    let next = n.at((i + 1) as f64);
                    sum += (before + next) / 2.0;
                    before = next;
                }
                sum + (l - whole as f64) * (before + n.at(l)) / 2.0
            }
        }
    }

    /// The same clip with only what is heard of it.
    pub(crate) fn only_sound(&self) -> Clip {
        let mut c = Clip::new(Arc::clone(&self.id), self.what.clone(), self.at, self.length);
        c.from = self.from;
        c.reverse = self.reverse;
        (c.fade_in, c.fade_out) = (self.fade_in, self.fade_out);
        c.words = Arc::clone(&self.words);
        for p in [Prop::Speed, Prop::Volume, Prop::Pan] {
            if let Some(v) = self.num(p) {
                c.set(p, v.clone());
            }
        }
        c
    }

    /// Which picture of its source is seen at a moment counted from its start.
    pub fn source_at(&self, l: f64) -> f64 {
        if self.reverse {
            self.from + self.travel(self.length as f64) - self.travel(l) - 1.0
        } else {
            self.from + self.travel(l)
        }
    }

    /// Takes `n` pictures off its start (or adds some when `n` is below 0).
    pub(crate) fn cut_head(&mut self, n: i64, rate: Rate) {
        if n == 0 {
            return;
        }
        if !self.reverse {
            // Words, layers and photos have nothing to go further back in.
            self.from = tidy(self.from + self.walk(n)).max(0.0);
        }
        self.at += n;
        self.length -= n;
        for (_, v) in &mut self.nums {
            *v = v.shifted(-n);
        }
        for e in &mut self.effects {
            for (_, v) in &mut e.nums {
                *v = v.shifted(-n);
            }
        }
        if !self.words.is_empty() {
            let by = rate.seconds(n);
            self.words =
                self.words.iter().map(|w| Word { at: tidy(w.at - by), ..w.clone() }).collect();
        }
        self.short_fades();
    }

    /// A fade is never longer than its clip.
    pub(crate) fn short_fades(&mut self) {
        self.fade_in = self.fade_in.min(self.length.max(0));
        self.fade_out = self.fade_out.min(self.length.max(0));
    }

    /// Takes `n` pictures off its end (or adds some when `n` is below 0).
    pub(crate) fn cut_tail(&mut self, n: i64) {
        if self.reverse {
            let whole = self.travel(self.length as f64);
            let left = self.travel((self.length - n) as f64);
            self.from = tidy(self.from + whole - left).max(0.0);
        }
        self.length -= n;
        self.short_fades();
    }

    /// Like [`Clip::travel`], also for a way back before the start.
    fn walk(&self, n: i64) -> f64 {
        if n >= 0 { self.travel(n as f64) } else { n as f64 * self.value(Prop::Speed, 0.0) }
    }
}

/// Six digits after the point are enough for anything here.
pub(crate) fn tidy(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

// ----- markers, notes, sources -----

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub id: Id,
    pub at: i64,
    pub name: String,
    pub colour: Option<String>,
    pub extra: Extra,
}

/// Something drawn on the picture and said about it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Note {
    pub id: Id,
    /// The clip it belongs to; it moves along with it.
    pub clip: Option<Id>,
    /// Counted from the start of its clip, or of the video when it has none.
    pub at: i64,
    pub by: String,
    pub say: String,
    pub done: bool,
    /// What was done about it, in the words of who did it. Empty: nothing yet.
    pub answer: String,
    /// Boxes, arrows, strokes and words, in parts of the picture: see
    /// [`crate::marks`].
    pub marks: Vec<Node>,
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    File(String),
    /// A 3D scene of a game in this project.
    Scene(String),
    Drawing(String),
}

impl Origin {
    pub fn path(&self) -> &str {
        match self {
            Origin::File(p) | Origin::Scene(p) | Origin::Drawing(p) => p,
        }
    }
    pub fn word(&self) -> &'static str {
        match self {
            Origin::File(_) => "file",
            Origin::Scene(_) => "scene",
            Origin::Drawing(_) => "drawing",
        }
    }
}

/// What is known about a file.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Facts {
    /// Its length. A still picture and a 3D scene have none: they never end.
    pub seconds: Option<f64>,
    pub picture: Option<[u32; 2]>,
    pub sound: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub id: Id,
    pub origin: Origin,
    pub facts: Facts,
    /// What is in it and which part is good.
    pub notes: String,
    pub name: Option<String>,
    pub extra: Extra,
}

impl Source {
    /// Its length in pictures of the video, when it has an end.
    pub fn frames(&self, rate: Rate) -> Option<f64> {
        self.facts.seconds.map(|s| s * rate.per_second())
    }

    /// Nobody has looked into it yet: it may have a picture, sound, or both.
    pub fn unknown(&self) -> bool {
        self.facts.picture.is_none() && !self.facts.sound
    }

    pub fn has_picture(&self) -> bool {
        self.facts.picture.is_some() || self.unknown()
    }

    pub fn has_sound(&self) -> bool {
        self.facts.sound || self.unknown()
    }

    /// What people call it: its name, or the file's.
    pub fn label(&self) -> String {
        if let Some(n) = &self.name {
            return n.clone();
        }
        let p = self.origin.path();
        let file = p.rsplit(['/', '\\']).next().unwrap_or(p);
        let stem = file.split('.').next().unwrap_or(file);
        if stem.is_empty() { file.to_string() } else { stem.replace(['_', '-'], " ") }
    }
}

// ----- a timeline, a comp, the video -----

/// One timeline: the main video's or a comp's.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Place {
    /// From top to bottom.
    pub tracks: Vec<Arc<Track>>,
    pub markers: Vec<Marker>,
    pub notes: Vec<Arc<Note>>,
}

impl Place {
    /// The usual layers, with nothing on them.
    pub fn empty() -> Self {
        Place {
            tracks: Kind::ALL.iter().map(|k| Arc::new(Track::new(TrackId::first(*k)))).collect(),
            ..Default::default()
        }
    }

    pub fn end(&self) -> i64 {
        self.tracks.iter().map(|t| t.end()).max().unwrap_or(0)
    }

    pub fn track(&self, id: TrackId) -> Option<&Arc<Track>> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The highest number a kind has; 0 when it has no layer.
    pub fn top(&self, kind: Kind) -> u32 {
        self.tracks.iter().filter(|t| t.id.kind == kind).map(|t| t.id.no).max().unwrap_or(0)
    }

    /// Where a clip is: which layer, and which one on it.
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(t, k)| k.clips.iter().position(|c| &*c.id == id).map(|c| (t, c)))
    }

    pub fn clip(&self, id: &str) -> Option<&Arc<Clip>> {
        self.find(id).map(|(t, c)| &self.tracks[t].clips[c])
    }

    /// When a note is meant to be seen. The picture it is about may have been
    /// cut away: then it is at the nearest one its clip still has.
    pub fn when(&self, n: &Note) -> i64 {
        match n.clip.as_ref().and_then(|c| self.clip(c)) {
            Some(c) => (c.at + n.at).clamp(c.at, (c.end() - 1).max(c.at)),
            None => n.at.max(0),
        }
    }

    pub fn clips(&self) -> impl Iterator<Item = (TrackId, &Arc<Clip>)> {
        self.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t.id, c)))
    }

    pub fn count(&self) -> usize {
        self.tracks.iter().map(|t| t.clips.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.iter().all(|t| t.clips.is_empty())
    }

    /// Clips of one kind, in time.
    pub fn of_kind(&self, kind: Kind) -> Vec<(TrackId, &Arc<Clip>)> {
        let mut out: Vec<_> = self.clips().filter(|(t, _)| t.kind == kind).collect();
        out.sort_by_key(|(_, c)| c.at);
        out
    }

    /// The same as another version?
    pub fn same(&self, o: &Place) -> bool {
        self.tracks.len() == o.tracks.len()
            && self.markers == o.markers
            && self.notes.len() == o.notes.len()
            && self.tracks.iter().zip(&o.tracks).all(|(a, b)| Arc::ptr_eq(a, b) || a.same(b))
            && self.notes.iter().zip(&o.notes).all(|(a, b)| alike(a, b))
    }

    /// Not touched at all, as far as a quick look can tell.
    pub fn untouched(&self, o: &Place) -> bool {
        self.tracks.len() == o.tracks.len()
            && self.markers == o.markers
            && self.notes.len() == o.notes.len()
            && self.tracks.iter().zip(&o.tracks).all(|(a, b)| Arc::ptr_eq(a, b))
            && self.notes.iter().zip(&o.notes).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Comps that are used on this timeline, each once.
    pub fn uses(&self) -> Vec<Id> {
        let mut seen = HashSet::new();
        self.clips()
            .filter_map(|(_, c)| c.comp())
            .filter(|c| seen.insert(Arc::clone(c)))
            .cloned()
            .collect()
    }

    /// The moments at which something starts or ends, each once, in order.
    pub fn edges(&self, kind: Option<Kind>) -> Vec<i64> {
        let mut out: Vec<i64> = self
            .clips()
            .filter(|(t, _)| kind.is_none_or(|k| t.kind == k))
            .flat_map(|(_, c)| [c.at, c.end()])
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// A video inside the video.
#[derive(Debug, Clone, PartialEq)]
pub struct Comp {
    pub id: Id,
    pub name: String,
    pub place: Place,
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub name: String,
    pub size: [u32; 2],
    pub rate: Rate,
    pub background: String,
    /// The style of all subtitles.
    pub subtitles: String,
    /// Where subtitles stand: 0 top to 1 bottom.
    pub subtitles_at: Option<f64>,
    /// Target loudness in LUFS.
    pub loudness: Option<f64>,
    pub sources: Vec<Arc<Source>>,
    pub main: Place,
    pub comps: Vec<Arc<Comp>>,
    /// The next number for a new ID. It only grows.
    pub next: u64,
    /// Effects written in code, and fields of later versions.
    pub extra: Extra,
}

impl Default for Video {
    fn default() -> Self {
        Video::new("Video", [1920, 1080], Rate::USUAL)
    }
}

/// How deep comps may lie in one another.
pub const DEEPEST: usize = 12;

impl Video {
    pub fn new(name: &str, size: [u32; 2], rate: Rate) -> Self {
        Video {
            name: name.into(),
            size,
            rate,
            background: "#000000".into(),
            subtitles: "clean".into(),
            subtitles_at: None,
            loudness: None,
            sources: Vec::new(),
            main: Place::empty(),
            comps: Vec::new(),
            next: 1,
            extra: Vec::new(),
        }
    }

    /// The same video? The counter for new IDs does not matter.
    pub fn same(&self, o: &Video) -> bool {
        self.name == o.name
            && self.size == o.size
            && self.rate == o.rate
            && self.background == o.background
            && self.subtitles == o.subtitles
            && self.subtitles_at == o.subtitles_at
            && self.loudness == o.loudness
            && self.extra == o.extra
            && self.sources.len() == o.sources.len()
            && self.comps.len() == o.comps.len()
            && self.sources.iter().zip(&o.sources).all(|(a, b)| alike(a, b))
            && self.main.same(&o.main)
            && self.comps.iter().zip(&o.comps).all(|(a, b)| {
                Arc::ptr_eq(a, b)
                    || (a.id == b.id
                        && a.name == b.name
                        && a.extra == b.extra
                        && a.place.same(&b.place))
            })
    }

    pub fn source(&self, id: &str) -> Option<&Arc<Source>> {
        self.sources.iter().find(|s| &*s.id == id)
    }

    pub fn comp(&self, id: &str) -> Option<&Arc<Comp>> {
        self.comps.iter().find(|c| &*c.id == id)
    }

    /// A timeline: the main one, or a comp's.
    pub fn place(&self, comp: Option<&str>) -> Option<&Place> {
        match comp {
            None => Some(&self.main),
            Some(id) => self.comp(id).map(|c| &c.place),
        }
    }

    /// The main timeline first, then every comp's.
    pub fn places(&self) -> impl Iterator<Item = (Option<&Id>, &Place)> {
        std::iter::once((None, &self.main))
            .chain(self.comps.iter().map(|c| (Some(&c.id), &c.place)))
    }

    /// The clip with this ID and the comp it is in.
    pub fn clip(&self, id: &str) -> Option<(Option<&Id>, &Arc<Clip>)> {
        self.places().find_map(|(k, p)| p.clip(id).map(|c| (k, c)))
    }

    pub fn end(&self) -> i64 {
        self.main.end()
    }

    /// Is `inner` the comp `outer` itself, or somewhere inside it?
    pub fn holds(&self, outer: &str, inner: &str) -> bool {
        let mut todo = vec![Id::from(outer)];
        let mut seen: HashSet<Id> = HashSet::new();
        while let Some(id) = todo.pop() {
            if &*id == inner {
                return true;
            }
            if seen.insert(Arc::clone(&id))
                && let Some(c) = self.comp(&id)
            {
                todo.extend(c.place.uses());
            }
        }
        false
    }

    /// A comp as a video of its own, with the comps that lie in it.
    pub fn alone(&self, comp: &str) -> Option<Video> {
        let main = self.comp(comp)?.place.clone();
        let mut comps = self.comps.clone();
        comps.retain(|c| &*c.id != comp && self.holds(comp, &c.id));
        Some(Video { main, comps, ..self.clone() })
    }

    /// How many comps lie in one another at most. Only for a video in which
    /// no comp contains itself.
    pub fn depth(&self) -> usize {
        fn of<'a>(v: &'a Video, id: &'a str, known: &mut HashMap<&'a str, usize>) -> usize {
            if let Some(n) = known.get(id) {
                return *n;
            }
            // A ring would end here.
            known.insert(id, 0);
            let inside = v.comp(id).map_or(0, |c| {
                let uses = c.place.clips().filter_map(|(_, c)| c.comp());
                uses.map(|k| of(v, k, known)).max().unwrap_or(0)
            });
            known.insert(id, inside + 1);
            inside + 1
        }
        let mut known = HashMap::new();
        self.comps.iter().map(|c| of(self, &c.id, &mut known)).max().unwrap_or(0)
    }

    /// Is anything seen in a comp?
    pub fn comp_is_seen(&self, id: &str) -> bool {
        self.comp(id)
            .is_none_or(|c| c.place.is_empty() || c.place.clips().any(|(t, _)| !t.kind.is_sound()))
    }

    /// Does a clip have a sound of its own, or one in its comp?
    pub fn is_heard(&self, c: &Clip) -> bool {
        match &c.what {
            What::Source(s) => self.source(s).is_some_and(|s| s.has_sound()),
            What::Comp(k) => self.comp_is_heard(k),
            _ => false,
        }
    }

    /// Is anything heard in a comp?
    pub fn comp_is_heard(&self, id: &str) -> bool {
        fn look(v: &Video, id: &str, deep: usize) -> bool {
            deep < DEEPEST
                && v.comp(id).is_some_and(|c| {
                    c.place.clips().any(|(t, c)| match &c.what {
                        What::Comp(k) => look(v, k, deep + 1),
                        What::Source(s) => {
                            t.kind.is_sound() || v.source(s).is_some_and(|s| s.has_sound())
                        }
                        _ => false,
                    })
                })
        }
        look(self, id, 0)
    }

    /// How many pictures a clip has to show, counted from the start of its
    /// source; none when it never ends.
    pub fn frames_of(&self, clip: &Clip) -> Option<f64> {
        match &clip.what {
            What::Source(s) => self.source(s)?.frames(self.rate),
            What::Comp(c) => self.comp(c).map(|c| c.place.end() as f64),
            _ => None,
        }
    }

    /// What people read on a clip.
    pub fn label(&self, clip: &Clip) -> String {
        if let Some(n) = clip.say(Say::Name) {
            return n.into();
        }
        match &clip.what {
            What::Text(t) => t.split_whitespace().collect::<Vec<_>>().join(" "),
            What::Source(s) => self.source(s).map_or_else(|| s.to_string(), |s| s.label()),
            What::Comp(c) => self.comp(c).map_or_else(|| c.to_string(), |c| c.name.clone()),
            What::Code(f) => f.rsplit(['/', '\\']).next().unwrap_or(f).to_string(),
            What::Layer => match (clip.say(Say::Look), clip.effects.first()) {
                (Some(l), _) => name_of(crate::table::LOOKS, l),
                (_, Some(e)) => crate::table::effect(&e.kind).map_or_else(
                    || e.kind.trim_start_matches("own:").to_string(),
                    |e| e.name.to_string(),
                ),
                _ => "Effect layer".into(),
            },
        }
    }

    /// Everything that is really there: layers with something on them,
    /// clips, comps. Each comp counts once.
    pub fn tally(&self) -> Tally {
        let mut out = Tally::default();
        let mut todo = vec![&self.main];
        let mut seen: HashSet<Id> = HashSet::new();
        while let Some(p) = todo.pop() {
            out.layers += p.tracks.iter().filter(|t| !t.clips.is_empty()).count();
            for (_, c) in p.clips() {
                match c.comp() {
                    None => out.clips += 1,
                    Some(id) => {
                        if seen.insert(Arc::clone(id))
                            && let Some(k) = self.comp(id)
                        {
                            out.comps += 1;
                            todo.push(&k.place);
                        }
                    }
                }
            }
        }
        out
    }

    /// The first rule of the file that does not hold (plan §5), or nothing.
    /// Every change ends with a video for which this says nothing.
    pub fn broken(&self) -> Option<String> {
        let mut ids: HashSet<&str> = HashSet::new();
        for s in &self.sources {
            if !ids.insert(&s.id) {
                return Some(format!("two sources are called {}", s.id));
            }
        }
        ids.clear();
        for c in &self.comps {
            if !ids.insert(&c.id) {
                return Some(format!("two comps are called {}", c.id));
            }
            if c.place.uses().iter().any(|k| self.holds(k, &c.id)) {
                return Some(format!("the comp {} contains itself", c.id));
            }
        }
        if self.comps.len() > DEEPEST && self.depth() > DEEPEST {
            return Some(format!("comps lie in one another more than {DEEPEST} deep"));
        }
        ids.clear();
        for (k, p) in self.places() {
            let here = k.map_or_else(String::new, |k| format!(" in {k}"));
            if let Some(e) = self.place_broken(p, &mut ids) {
                return Some(e + &here);
            }
        }
        None
    }

    fn place_broken<'a>(&'a self, p: &'a Place, ids: &mut HashSet<&'a str>) -> Option<String> {
        let mut layers = HashSet::new();
        // From top to bottom: words and overlays, the main picture, sound.
        let mut level = 0;
        for t in &p.tracks {
            if !layers.insert(t.id) {
                return Some(format!("the layer {} is there twice", t.id));
            }
            let here = match t.id.kind {
                Kind::Picture => 1,
                k if k.is_sound() => 2,
                _ => 0,
            };
            if here < level {
                return Some(format!("the layer {} is too far down", t.id));
            }
            level = here;
            if t.id.kind == Kind::Picture && t.id.no != 1 {
                return Some("there are two main pictures".into());
            }
            let mut end = 0;
            for c in &t.clips {
                if !ids.insert(&c.id) {
                    return Some(format!("two clips are called {}", c.id));
                }
                if c.length < 1 {
                    return Some(format!("{} has no length", c.id));
                }
                if c.at < end {
                    return Some(format!("{} starts before the one before it ends", c.id));
                }
                end = c.end();
                if let Some(e) = self.clip_broken(t.id.kind, c) {
                    return Some(e);
                }
            }
            for x in &t.transitions {
                let i = t.clips.iter().position(|c| c.id == x.between[0]);
                let pair = i.and_then(|i| Some((&t.clips[i], t.clips.get(i + 1)?)));
                let fits = pair.is_some_and(|(a, b)| {
                    b.id == x.between[1]
                        && a.end() == b.at
                        && x.length >= 2
                        && x.length <= a.length.min(b.length)
                });
                if !fits {
                    return Some(format!("the transition {} is not on a cut", x.id));
                }
            }
        }
        if let Some(id) = p.rings(None).first() {
            return Some(format!("{id} is tied to itself, round some others"));
        }
        if let Some(k) = Kind::ALL.iter().find(|k| p.top(**k) == 0) {
            return Some(format!("there is no layer for {}", k.word()));
        }
        if p.markers.iter().any(|m| m.at < 0) {
            return Some("a marker is before the start".into());
        }
        None
    }

    fn clip_broken(&self, kind: Kind, c: &Clip) -> Option<String> {
        let fits = match &c.what {
            What::Text(_) => matches!(kind, Kind::Titles | Kind::Subtitles),
            What::Layer => kind == Kind::Overlay,
            What::Code(_) => kind.is_picture(),
            What::Source(s) => {
                let Some(s) = self.source(s) else {
                    return Some(format!("{} has a source that is not there: {s}", c.id));
                };
                if kind.is_sound() { s.has_sound() } else { kind.is_picture() && s.has_picture() }
            }
            What::Comp(k) => {
                if self.comp(k).is_none() {
                    return Some(format!("{} has a comp that is not there: {k}", c.id));
                }
                kind.is_sound() || kind.is_picture()
            }
        };
        if !fits {
            return Some(format!("{} cannot be on {}", c.id, kind.word()));
        }
        if !c.from.is_finite() || c.from < 0.0 {
            return Some(format!("{} starts before its source does", c.id));
        }
        if let What::Source(_) = c.what
            && let Some(all) = self.frames_of(c)
            && c.from + c.travel(c.length as f64) > all + 1.0
        {
            return Some(format!("{} is longer than its source", c.id));
        }
        for (p, n) in &c.nums {
            let bad = |v: f64| !v.is_finite();
            let wrong = match n {
                Num::Still(v) => bad(*v),
                Num::Keys(k) => {
                    k.is_empty()
                        || k.iter().any(|k| bad(k.value))
                        || k.windows(2).any(|w| w[0].at >= w[1].at)
                }
            };
            if wrong {
                return Some(format!("{} of {} is not a number", p.name(), c.id));
            }
        }
        None
    }
}

/// The name people read for an id of a list.
pub fn name_of(list: &'static [Named], id: &str) -> String {
    list.iter().find(|n| n.id == id).map_or_else(|| id.to_string(), |n| n.name.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tally {
    pub layers: usize,
    pub clips: usize,
    pub comps: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(at: i64, length: i64) -> Clip {
        Clip::new("a".into(), What::Source("s".into()), at, length)
    }

    #[test]
    fn layers_by_name() {
        assert_eq!(TrackId::read("titles 2"), Some(TrackId { kind: Kind::Titles, no: 2 }));
        assert_eq!(TrackId::read("Picture"), Some(TrackId::PICTURE));
        assert_eq!(TrackId::read("overlay 14").unwrap().to_string(), "overlay 14");
        assert_eq!(TrackId::read("overlay 1").unwrap().to_string(), "overlay");
        for bad in ["picture 2", "titles 0", "titles x", "titles 2 3", "", "sky"] {
            assert_eq!(TrackId::read(bad), None, "{bad}");
        }
    }

    #[test]
    fn keyframes_go_from_one_to_the_next() {
        let n = Num::keys(vec![
            Key { at: 30, value: 2.0, ease: Ease::Steady },
            Key { at: 0, value: 1.0, ease: Ease::Smooth },
            Key { at: 40, value: 5.0, ease: Ease::Hold },
        ])
        .unwrap();
        assert_eq!(n.at(-5.0), 1.0);
        assert_eq!(n.at(15.0), 1.5);
        assert_eq!(n.at(30.0), 2.0);
        assert_eq!(n.at(39.9), 2.0);
        assert_eq!(n.at(40.0), 5.0);
        assert_eq!(n.at(400.0), 5.0);
        for e in ["smooth", "steady", "in", "out", "strong", "snap", "spring", "hold"] {
            let e = Ease::read(e).unwrap();
            assert_eq!(Ease::read(e.word()), Some(e));
            assert!(e.at(0.0).abs() < 1e-9 && (e.at(1.0) - 1.0).abs() < 1e-9, "{e:?}");
        }
        let line = Ease::Curve([0.25, 0.25, 0.75, 0.75]);
        assert!((line.at(0.3) - 0.3).abs() < 1e-3);
    }

    #[test]
    fn a_cut_keeps_what_is_seen() {
        // The same picture of the source is seen at the same moment, whatever
        // was cut off before or after it, at every speed, forwards and back.
        let ramp = Num::keys(vec![
            Key { at: 0, value: 1.0, ease: Ease::Steady },
            Key { at: 40, value: 3.0, ease: Ease::Smooth },
        ])
        .unwrap();
        for speed in [Num::Still(1.0), Num::Still(1.15), Num::Still(0.4), ramp] {
            for reverse in [false, true] {
                let mut c = clip(100, 60);
                c.from = 12.0;
                c.reverse = reverse;
                c.set(Prop::Speed, speed.clone());
                c.set(
                    Prop::Scale,
                    Num::keys(vec![
                        Key { at: 0, value: 1.0, ease: Ease::Smooth },
                        Key { at: 60, value: 2.0, ease: Ease::Smooth },
                    ])
                    .unwrap(),
                );
                let seen = |c: &Clip, at: i64| {
                    let l = (at - c.at) as f64;
                    (c.source_at(l), c.value(Prop::Scale, l))
                };
                let mut cut = c.clone();
                cut.cut_head(17, Rate::USUAL);
                cut.cut_tail(9);
                assert_eq!((cut.at, cut.length), (117, 34));
                for at in [117, 130, 150] {
                    let (a, b) = (seen(&c, at), seen(&cut, at));
                    assert!(
                        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-9,
                        "{speed:?} {reverse} at {at}: {a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn what_is_usual_is_not_kept() {
        let mut c = clip(0, 10);
        c.set(Prop::Scale, Num::Still(2.0));
        c.set(Prop::X, Num::Still(0.1));
        assert_eq!(c.nums.iter().map(|(p, _)| *p).collect::<Vec<_>>(), [Prop::X, Prop::Scale]);
        c.set(Prop::Scale, Num::Still(1.0));
        c.set(Prop::X, Num::Still(0.0));
        assert!(c.nums.is_empty());
        let mut t = Clip::new("t".into(), What::Text("hi".into()), 0, 9);
        t.set(Prop::X, Num::Still(0.5));
        assert!(t.nums.is_empty());
        t.set(Prop::X, Num::Still(0.0));
        assert_eq!(t.value(Prop::X, 0.0), 0.0);
    }

    #[test]
    fn free_places_on_a_layer() {
        let mut t = Track::new(TrackId::first(Kind::Overlay));
        for (id, at) in [("a", 10), ("b", 30)] {
            let mut c = clip(at, 10);
            c.id = id.into();
            t.clips.push(Arc::new(c));
        }
        assert!(t.free(0, 10, None) && t.free(20, 30, None) && t.free(40, 900, None));
        assert!(!t.free(0, 11, None) && !t.free(19, 25, None) && !t.free(35, 36, None));
        assert!(t.free(5, 25, Some("a")) && !t.free(5, 31, Some("a")));
        assert_eq!(t.hit(19).map(|c| &*c.id), Some("a"));
        assert_eq!(t.hit(20), None);
        assert_eq!(t.between(15, 31).len(), 2);
        assert_eq!(t.between(20, 30).len(), 0);
    }
}
