//! The same pictures, drawn by the graphics card: many times faster where
//! much lies on top of each other, or in large sizes.
//!
//! It goes through the list as [`Painter`](super::Painter) does and does the
//! same sums (`card/shade.hlsl`), so that nobody can tell which of the two
//! drew something. That one stays: where there is no such card, where
//! something else keeps it busy, or where it fails, the processor draws.
//!
//! Everything that takes the processor's time, films and words, is made ready
//! first. Then the card is told all there is to do in one go, and while it
//! works the next picture can be made ready.

mod change;
mod gear;
mod shades;
#[cfg(test)]
mod tests;
mod ways;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use bhippi_video::doc::Video;
use bhippi_video::seen::{Blend, Layer, Seen, Shot, Show, Thing, Turn, Words};
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL};
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;
use windows::core::Result;

pub use self::gear::{Back, Flat};
use self::gear::{Gear, Kind, Mix, NUMBERS, Numbers, Pane, View};
use self::shades::Shade;
use super::colour::Sum;
use super::lay::{ALL, Place, halved};
use super::{Grade, How, Pictures, apart, rgb, words};
use crate::card::{Card, Stays};
use crate::picture::{Colours, Planes, apart as split, half};
use crate::pool;

/// Why the card does not draw.
pub use windows::core::Error;

/// Bytes of pictures that stay there after they were seen: what stands still
/// is not brought again and again.
const BROUGHT: usize = 160 << 20;
/// For pictures of films that the card reads itself: at least and at most so
/// many bytes of its memory, or one of so many parts of what is left there.
const ROOM: (u64, u64, u64) = (160 << 20, 1_500 << 20, 3);

/// The card, and what several painters share on it. They draw one after the
/// other, each its own pictures.
pub struct Easel {
    gear: Mutex<Gear>,
    card: Arc<Card>,
    brought: Mutex<Vec<Brought>>,
}

/// Something of the PC's memory that lies in the card's now.
struct Brought {
    from: Origin,
    is: Arc<Lies>,
    bytes: usize,
}

/// What it was made of. Nobody else gets that place in memory for as long as
/// this is kept.
enum Origin {
    Picture(Weak<Planes>),
    Words(Weak<words::Ink>),
}

impl Origin {
    /// Somebody still has it.
    fn is_left(&self) -> bool {
        match self {
            Origin::Picture(p) => p.strong_count() > 0,
            Origin::Words(w) => w.strong_count() > 0,
        }
    }

    fn is(&self, o: &Self) -> bool {
        match (self, o) {
            (Origin::Picture(a), Origin::Picture(b)) => a.ptr_eq(b),
            (Origin::Words(a), Origin::Words(b)) => a.ptr_eq(b),
            _ => false,
        }
    }
}

/// A picture that lies in the card's memory, ready to be looked at.
#[expect(clippy::large_enum_variant, reason = "there are a few dozen, each in a place of its own")]
pub enum Lies {
    Film(Film),
    Words(View),
}

/// One picture of a film.
pub struct Film {
    pub size: [u32; 2],
    pub colours: Colours,
    pub light: View,
    /// Both beside each other, or each by itself.
    pub tints: View,
    pub other: Option<View>,
    /// How much is there, where something shines through.
    pub all: Option<View>,
    /// Their rooms, when they were made there.
    own: Option<[Pane; 2]>,
}

impl Lies {
    /// So much of the card's memory it takes.
    pub fn bytes(&self) -> usize {
        let area = |v: &View| v.room[0] as usize * v.room[1] as usize;
        match self {
            Lies::Film(f) => {
                let tints = if f.own.is_some() { 2 } else { 1 } * area(&f.tints);
                area(&f.light)
                    + tints
                    + [&f.other, &f.all].into_iter().flatten().map(area).sum::<usize>()
            }
            Lies::Words(v) => area(v) * 4,
        }
    }
}

impl Easel {
    /// On the card that reads films and packs them too.
    pub fn open() -> Result<Self> {
        let none = || Error::new(E_FAIL, "There is no graphics card that could draw");
        Self::new(Card::shared().ok_or_else(none)?)
    }

    /// The one that all players of a program have.
    pub fn shared() -> Option<Arc<Self>> {
        static ONE: OnceLock<Option<Arc<Easel>>> = OnceLock::new();
        ONE.get_or_init(|| Self::open().ok().map(Arc::new)).clone()
    }

    pub(crate) fn new(card: Arc<Card>) -> Result<Self> {
        let gear = Mutex::new(Gear::new(card.clone())?);
        Ok(Self { gear, card, brought: Mutex::default() })
    }

    fn gear(&self) -> MutexGuard<'_, Gear> {
        self.gear.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn brought(&self) -> MutexGuard<'_, Vec<Brought>> {
        self.brought.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lies there already, or is brought now.
    fn bring(
        &self,
        from: Origin,
        bytes: usize,
        make: impl FnOnce() -> Result<Lies>,
    ) -> Result<Arc<Lies>> {
        let mut all = self.brought();
        if let Some(i) = all.iter().position(|b| b.from.is(&from)) {
            // What was asked for last is the last one.
            let one = all.remove(i);
            let is = one.is.clone();
            all.push(one);
            return Ok(is);
        }
        drop(all);
        let is = Arc::new(make()?);
        let mut all = self.brought();
        // What nobody has any more does not come back. It goes after the lock.
        let mut old: Vec<_> = all.extract_if(.., |b| !b.from.is_left()).collect();
        all.push(Brought { from, is: is.clone(), bytes });
        while all.len() > 1 && all.iter().map(|b| b.bytes).sum::<usize>() > BROUGHT {
            old.push(all.remove(0));
        }
        drop(all);
        drop(old);
        Ok(is)
    }

    /// So many bytes of its memory pictures of films may take.
    pub fn room(&self) -> usize {
        let (least, most, part) = ROOM;
        (self.card.room().unwrap_or(0) / part).clamp(least, most) as usize
    }

    /// A film's picture, brought there. As long as somebody has it, that
    /// happens once.
    pub(crate) fn film(&self, p: &Arc<Planes>) -> Result<Arc<Lies>> {
        let bytes = p.y.len() + p.u.len() + p.v.len() + p.a.as_ref().map_or(0, Vec::len);
        self.bring(Origin::Picture(Arc::downgrade(p)), bytes, || self.once(p))
    }

    /// The same for whoever keeps what he gets.
    pub(crate) fn once(&self, p: &Planes) -> Result<Lies> {
        let one = |all: &[u8], size: [u32; 2]| {
            gear::bring(&self.card, size, Kind::One, all, size[0] as usize)
        };
        let small = half(p.size);
        Ok(Lies::Film(Film {
            size: p.size,
            colours: p.colours,
            light: one(&p.y, p.size)?,
            tints: one(&p.u, small)?,
            other: Some(one(&p.v, small)?),
            all: p.a.as_ref().map(|a| one(a, p.size)).transpose()?,
            own: None,
        }))
    }

    /// A film's picture that lies there as a chip unpacked it: held upright,
    /// and at this size.
    pub(crate) fn there(&self, from: &Stays, size: [u32; 2]) -> Result<Lies> {
        if !from.is_on(&self.card) {
            return Err(E_NOTIMPL.into());
        }
        let ([light, tints], room, ten) = from.views()?;
        let view = |reads: &ID3D11ShaderResourceView, seen: [u32; 2], room| View {
            reads: reads.clone(),
            seen: seen.map(f64::from),
            room,
        };
        let light = view(light, from.size, room);
        let tints = view(tints, half(from.size), half(room));
        // From a place on the new one to the same on the old one, as
        // `picture::turned` does it: how much of x, of y, and what is added.
        let (mut x, y) = match from.turn % 4 {
            0 => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            1 => ([0.0, 1.0, 0.0], [-1.0, 0.0, 1.0]),
            2 => ([-1.0, 0.0, 1.0], [0.0, -1.0, 1.0]),
            _ => ([0.0, -1.0, 1.0], [1.0, 0.0, 0.0]),
        };
        if from.flip {
            x = [-x[0], -x[1], 1.0 - x[2]];
        }
        // Ten bits lie in the upper part of sixteen.
        let bright = if ten { 65_535.0 / 65_280.0 } else { 1.0 };
        let gear = self.gear();
        let _alone = gear.begin()?;
        let one = |from_: &View, size: [u32; 2], kind| -> Result<Pane> {
            let to = gear.pane(size, kind, false)?;
            let [w, h] = if from.turn % 2 == 1 { [size[1], size[0]] } else { size };
            let mut n = NONE;
            n[0] = from_.size();
            n[1] = four([from_.seen[0] / f64::from(w), from_.seen[1] / f64::from(h), 0.0, 0.0]);
            n[2] = [x[0], x[1], y[0], y[1]];
            n[3] = [x[2], y[2], bright, 0.0];
            gear.draw(Shade::Shrink, &to, whole(size), &[from_], &n, Mix::Instead)?;
            Ok(to)
        };
        let own = [one(&light, size, Kind::One)?, one(&tints, half(size), Kind::Two)?];
        Ok(Lies::Film(Film {
            size,
            colours: from.colours,
            light: own[0].view()?,
            tints: own[1].view()?,
            other: None,
            all: None,
            own: Some(own),
        }))
    }

    /// The same, and brought back: for whoever wants many small ones.
    pub(crate) fn small(&self, from: &Stays, size: [u32; 2]) -> Result<Planes> {
        let made = self.there(from, size)?;
        let Lies::Film(Film { own: Some([light, tints]), colours, .. }) = made else {
            return Err(E_NOTIMPL.into());
        };
        let (light, tints) = {
            let gear = self.gear();
            let _alone = gear.begin()?;
            (gear.fetch(&light)?, gear.fetch(&tints)?)
        };
        let [w, h] = size.map(|n| n as usize);
        let [few, rows] = half(size).map(|n| n as usize);
        let (mut y, mut u, mut v) =
            (pool::take(w * h), pool::take(few * rows), pool::take(few * rows));
        light.rows(|i, row| y[i * w..][..w].copy_from_slice(&row[..w]))?;
        tints.rows(|i, row| {
            split(&row[..few * 2], &mut u[i * few..][..few], &mut v[i * few..][..few]);
        })?;
        Ok(Planes { size, y, u, v, a: None, colours })
    }

    fn words(&self, ink: &Arc<words::Ink>) -> Result<Arc<Lies>> {
        let s = &ink.sheet;
        self.bring(Origin::Words(Arc::downgrade(ink)), s.bgra.len(), || {
            let long = s.size[0] as usize * 4;
            gear::bring(&self.card, s.size, Kind::Bgra, &s.bgra, long).map(Lies::Words)
        })
    }
}

/// Draws one picture after the other.
pub struct Painter {
    easel: Arc<Easel>,
    texts: words::Texts,
    missing: usize,
}

/// What the processor has made ready, by the part of the list that needs it.
type Ready = HashMap<usize, (Arc<Lies>, [i32; 2])>;

/// Nothing in a list has the same place in memory as something else in it.
fn place_of<T>(part: &T) -> usize {
    std::ptr::from_ref(part) as usize
}

impl Painter {
    pub fn new(easel: Arc<Easel>) -> Self {
        Self { easel, texts: words::Texts::default(), missing: 0 }
    }

    /// Has a moment drawn at this size. It is on its way then.
    pub fn draw(
        &mut self,
        video: &Video,
        seen: &Seen,
        size: [u32; 2],
        files: &mut dyn Pictures,
    ) -> Result<Back> {
        self.drawn(video, seen, size, files, |gear, to| gear.fetch(to))
    }

    /// Has it drawn once for several who want it: for encoders, of at least
    /// each of these sizes, where it stays in the card's memory, and with
    /// `back` as a whole.
    pub fn several(
        &mut self,
        video: &Video,
        seen: &Seen,
        size: [u32; 2],
        files: &mut dyn Pictures,
        (flat, back): (&[[u32; 2]], bool),
    ) -> Result<(Vec<Flat>, Option<Back>)> {
        self.drawn(video, seen, size, files, |gear, to| {
            let flat = flat.iter().map(|whole| gear.flat(to, *whole)).collect::<Result<_>>()?;
            Ok((flat, back.then(|| gear.fetch(to)).transpose()?))
        })
    }

    fn drawn<T>(
        &mut self,
        video: &Video,
        seen: &Seen,
        size: [u32; 2],
        files: &mut dyn Pictures,
        then: impl FnOnce(&Gear, &Pane) -> Result<T>,
    ) -> Result<T> {
        self.missing = 0;
        let mut ready = Ready::new();
        self.ready(video, seen, size, files, &mut ready)?;
        let gear = self.easel.gear();
        let _alone = gear.begin()?;
        let to = Work { gear: &gear, video, ready: &ready }.whole(seen, size)?;
        then(&gear, &to)
    }

    /// How many pictures were not there for the last moment.
    pub fn missing(&self) -> usize {
        self.missing
    }

    /// Films and words for everything that will be drawn on a sheet of this
    /// size.
    fn ready(
        &mut self,
        video: &Video,
        seen: &Seen,
        size: [u32; 2],
        files: &mut dyn Pictures,
        to: &mut Ready,
    ) -> Result<()> {
        for t in &seen.things {
            match t {
                Thing::Shot(s) => self.shot(video, s, size, files, to)?,
                Thing::Turn(t) => {
                    for s in t.shots.iter().flatten() {
                        self.shot(video, s, size, files, to)?;
                    }
                }
                Thing::Words(w) => {
                    if let Some(ink) = self.texts.ink(w, video.rate.per_second(), size) {
                        to.insert(place_of(w), (self.easel.words(&ink)?, ink.at));
                    }
                }
                Thing::Layer(_) => {}
            }
        }
        Ok(())
    }

    fn shot(
        &mut self,
        video: &Video,
        s: &Shot,
        size: [u32; 2],
        files: &mut dyn Pictures,
        to: &mut Ready,
    ) -> Result<()> {
        if s.spot.scale <= 0.0 {
            return Ok(());
        }
        let place = |shape| Place::new(&s.spot, shape, video.size, size);
        match &s.show {
            Show::Source { source, at } => {
                let need = place(source.facts.picture.unwrap_or(video.size)).whole();
                match files.there(&self.easel, source, *at, need)? {
                    Some(film) => drop(to.insert(place_of(s), (film, [0, 0]))),
                    None => self.missing += 1,
                }
            }
            Show::Comp { seen, .. } => {
                let inner = apart(s, seen, &place(video.size), size).unwrap_or(size);
                self.ready(video, seen, inner, files, to)?;
            }
            Show::Code { .. } => {}
        }
        Ok(())
    }
}

/// One moment that is being drawn.
struct Work<'a> {
    gear: &'a Gear,
    video: &'a Video,
    ready: &'a Ready,
}

/// All numbers of a pass that has none.
const NONE: Numbers = [[0.0; 4]; NUMBERS];

fn four(v: [f64; 4]) -> [f32; 4] {
    v.map(|n| n as f32)
}

fn on(b: bool) -> f32 {
    f32::from(u8::from(b))
}

/// All of a picture as a box.
fn whole(size: [u32; 2]) -> [u32; 4] {
    [0, 0, size[0], size[1]]
}

/// Three ways to lay the same thing down: where the card can mix it with what
/// lies there, and two where the pass has to look at that itself.
type Ways = [Shade; 3];

impl Work<'_> {
    fn whole(&self, seen: &Seen, size: [u32; 2]) -> Result<Pane> {
        let mut to = self.gear.pane(size, Kind::Bgra, false)?;
        let ground = rgb(&self.video.background).unwrap_or_default();
        let [r, g, b] = ground.map(|v| f32::from(v) / 255.0);
        self.gear.fill(&to, [r, g, b, 1.0]);
        self.all(&mut to, seen)?;
        Ok(to)
    }

    /// Nothing yet, and nothing around it.
    fn empty(&self, size: [u32; 2]) -> Result<Pane> {
        let to = self.gear.pane(size, Kind::Bgra, true)?;
        self.gear.fill(&to, [0.0; 4]);
        Ok(to)
    }

    fn all(&self, to: &mut Pane, seen: &Seen) -> Result<()> {
        seen.things.iter().try_for_each(|t| match t {
            Thing::Shot(s) => self.shot(to, s),
            Thing::Turn(t) => self.turn(to, t),
            Thing::Words(w) => self.words(to, w),
            Thing::Layer(l) => self.layer(to, l),
        })
    }

    fn per_second(&self) -> f64 {
        self.video.rate.per_second()
    }

    fn shot(&self, to: &mut Pane, s: &Shot) -> Result<()> {
        if s.spot.scale <= 0.0 {
            return Ok(());
        }
        let place = |shape| Place::new(&s.spot, shape, self.video.size, to.size);
        let now = s.now / self.per_second();
        match &s.show {
            Show::Source { source, .. } => {
                let Some((film, _)) = self.ready.get(&place_of(s)) else { return Ok(()) };
                let Lies::Film(film) = &**film else { return Ok(()) };
                let mut spot = place(source.facts.picture.unwrap_or(film.size));
                let full = spot.covers(to.size) && spot.part == ALL;
                let hides = s.fills && film.all.is_none() && spot.hides(to.size);
                to.clear &= !hides;
                let size = if full { to.size } else { halved(film.size, spot.whole()) };
                let mut how = How::new(size, &s.change, now);
                how.fit(s.spot.scale, &mut spot, film.size);
                if full && hides && how.effects.is_empty() {
                    // The usual case by far: right where it is seen.
                    return self.film(to, film, &how.grade);
                }
                let ink = self.ink(film, &how)?;
                if full && hides && ink.size == to.size && !ink.clear {
                    *to = ink;
                    return Ok(());
                }
                if full && ink.size == to.size {
                    return self.put(to, &ink, s.opacity, s.blend);
                }
                self.lay(to, &ink, &spot, s.opacity, s.blend)
            }
            Show::Comp { seen, .. } => {
                let spot = place(self.video.size);
                let Some(size) = apart(s, seen, &spot, to.size) else {
                    return self.all(to, seen);
                };
                let mut inner = self.empty(size)?;
                self.all(&mut inner, seen)?;
                let how = How::new(size, &s.change, now);
                let inner = self.change(&inner, &how)?.unwrap_or(inner);
                to.clear &= !(s.fills && !inner.clear && spot.hides(to.size));
                self.lay(to, &inner, &spot, s.opacity, s.blend)
            }
            Show::Code { .. } => Ok(()),
        }
    }

    /// A film's picture with its colours and effects.
    fn ink(&self, film: &Film, how: &How) -> Result<Pane> {
        let first = |size| {
            let to = self.gear.pane(size, Kind::Bgra, film.all.is_some())?;
            self.film(&to, film, &how.grade).map(|()| to)
        };
        let mut ink = if how.part == ALL {
            first(how.size)?
        } else {
            let part = |i: usize| (how.part[i + 2] - how.part[i]).max(1e-9);
            let all = [0, 1].map(|i| f64::from(how.size[i]) / part(i));
            self.stretched(&first(halved(film.size, all))?, how.part, how.size)?
        };
        for e in &how.effects {
            ink = self.effect(&ink, e, how.now)?.unwrap_or(ink);
        }
        Ok(ink)
    }

    /// A film's picture on all of a pane, its colours changed.
    fn film(&self, to: &Pane, film: &Film, grade: &Grade) -> Result<()> {
        let mut n = NONE;
        let step = [0, 1].map(|i| f64::from(film.size[i]) / f64::from(to.size[i]));
        n[0] = film.light.size();
        n[1] = four([0.0, 0.0, step[0], step[1]]);
        n[2] = film.tints.size();
        n[3] = [on(film.other.is_none()), on(film.all.is_some()), on(!grade.is_nothing()), 1.0];
        // What is taken off before the factors: 16 and 128 of 255.
        let dark = if film.colours.full { 0.0 } else { 16.0 / 255.0 };
        for (to, [y, u, v]) in n[4..7].iter_mut().zip(film.colours.factors()) {
            *to = [y, u, v, -y * dark - (u + v) * (128.0 / 255.0)];
        }
        put_sum(&mut n, grade);
        let or = |v: &'_ Option<View>| v.clone().unwrap_or_else(|| film.light.clone());
        let from = [&film.light, &film.tints, &or(&film.other), &or(&film.all)];
        self.gear.draw(Shade::Film, to, whole(to.size), &from, &n, Mix::Instead)
    }

    /// First the colours, then the effects one after the other. None: it
    /// stays as it is.
    fn change(&self, s: &Pane, how: &How) -> Result<Option<Pane>> {
        let mut new = None;
        if !how.grade.is_nothing() {
            new = Some(self.graded(s, &how.grade, 1.0)?);
        }
        for e in &how.effects {
            new = self.effect(new.as_ref().unwrap_or(s), e, how.now)?.or(new);
        }
        Ok(new)
    }

    fn graded(&self, s: &Pane, grade: &Grade, much: f64) -> Result<Pane> {
        let mut n = NONE;
        n[0] = [on(s.clear), much.clamp(0.0, 1.0) as f32, 0.0, 0.0];
        put_sum(&mut n, grade);
        self.made(Shade::Grade, s, &[&s.view()?], &n)
    }

    /// A new picture as large as this one.
    fn made(&self, shade: Shade, like: &Pane, from: &[&View], n: &Numbers) -> Result<Pane> {
        self.sized(shade, like.size, Kind::Bgra, like.clear, from, n)
    }

    fn sized(
        &self,
        shade: Shade,
        size: [u32; 2],
        kind: Kind,
        clear: bool,
        from: &[&View],
        n: &Numbers,
    ) -> Result<Pane> {
        let to = self.gear.pane(size, kind, clear)?;
        self.gear.draw(shade, &to, whole(to.size), from, n, Mix::Instead)?;
        Ok(to)
    }

    /// This part of a picture at another size. Beyond its edges it goes on as
    /// its last pixels are.
    fn stretched(&self, from: &Pane, part: [f64; 4], size: [u32; 2]) -> Result<Pane> {
        let view = from.view()?;
        let mut n = NONE;
        let (at, [x, y]) = taken(&view, part, size);
        (n[1], n[2], n[3]) = (at, view.size(), [x, y, 0.0, 0.0]);
        self.sized(Shade::Stretch, size, Kind::Bgra, from.clear, &[&view], &n)
    }

    fn words(&self, to: &mut Pane, w: &Words) -> Result<()> {
        let Some((ink, at)) = self.ready.get(&place_of(w)) else { return Ok(()) };
        let Lies::Words(ink) = &**ink else { return Ok(()) };
        if w.change.is_nothing() {
            return self.put_at(to, ink, *at, w.opacity, w.blend);
        }
        // On all of the picture: an effect may reach far beyond letters.
        let mut all = self.empty(to.size)?;
        self.put_at(&mut all, ink, *at, 1.0, Blend::Normal)?;
        let how = How::new(to.size, &w.change, w.now / self.per_second());
        let all = self.change(&all, &how)?.unwrap_or(all);
        self.put(to, &all, w.opacity, w.blend)
    }

    fn turn(&self, to: &mut Pane, t: &Turn) -> Result<()> {
        let side = |i: usize| -> Result<Pane> {
            let mut own = self.empty(to.size)?;
            match &t.shots[i] {
                Some(s) => self.shot(&mut own, s)?,
                // Nothing there: what is under the comp, or the dark.
                None if to.clear => {}
                None => {
                    self.gear.fill(&own, [0.0, 0.0, 0.0, 1.0]);
                    own.clear = false;
                }
            }
            Ok(own)
        };
        let way = self.between(&t.kind, t.part, side(0)?, side(1)?)?;
        if !way.clear {
            // Nothing is seen through it.
            *to = way;
            return Ok(());
        }
        self.put(to, &way, 1.0, Blend::Normal)
    }

    /// An effect layer: what is there so far goes through it and comes back
    /// changed, as much as the layer is seen.
    fn layer(&self, to: &mut Pane, l: &Layer) -> Result<()> {
        if l.change.is_nothing() {
            return Ok(());
        }
        if l.blend == Blend::Normal && l.change.effects.is_empty() {
            *to = self.graded(to, &Grade::of(&l.change), l.opacity)?;
            return Ok(());
        }
        let how = How::new(to.size, &l.change, l.now / self.per_second());
        let Some(top) = self.change(to, &how)? else { return Ok(()) };
        if l.blend != Blend::Normal {
            return self.put(to, &top, l.opacity, l.blend);
        }
        // Instead of what was there, not on top of it: something may have
        // become smaller or softer.
        let ground = top.clear && !to.clear;
        let much = l.opacity.clamp(0.0, 1.0) as f32;
        let mut n = NONE;
        n[0][2] = 1.0;
        let (at, view) = (whole(to.size), top.view()?);
        self.gear.draw(Shade::Put, to, at, &[&view], &n, Mix::Toward(much, !ground))
    }

    /// Another one of the same size on top of it.
    fn put(&self, to: &mut Pane, top: &Pane, much: f64, blend: Blend) -> Result<()> {
        self.put_at(to, &top.view()?, [0, 0], much, blend)
    }

    /// Another one on top of it, its corner at `at`.
    fn put_at(
        &self,
        to: &mut Pane,
        top: &View,
        at: [i32; 2],
        much: f64,
        blend: Blend,
    ) -> Result<()> {
        let ends = |i: usize| {
            let end = at[i] + top.room[i] as i32;
            [at[i], end].map(|v| v.clamp(0, to.size[i] as i32) as u32)
        };
        let ([left, right], [first, last]) = (ends(0), ends(1));
        let mut n = NONE;
        n[0] = [at[0] as f32, at[1] as f32, much.clamp(0.0, 1.0) as f32, 0.0];
        let ways = [Shade::Put, Shade::PutMultiply, Shade::PutOverlay];
        self.mixed(to, ways, [left, first, right, last], top, n, blend)
    }

    /// Draws a picture at its place.
    fn lay(&self, to: &mut Pane, from: &Pane, at: &Place, much: f64, blend: Blend) -> Result<()> {
        let much = much.clamp(0.0, 1.0);
        if much <= 0.0 || at.half.iter().any(|h| *h <= 0.0) {
            return Ok(());
        }
        let view = from.view()?;
        let long = |i: usize| (at.part[i + 2] - at.part[i]) * view.seen[i];
        let step = [0, 1].map(|i| long(i) / (2.0 * at.half[i]));
        let end = |i: usize, v: f64| v.clamp(0.0, f64::from(to.size[i])) as u32;
        let ([x0, x1], [y0, y1]) = (at.edges(0), at.edges(1));
        let mut n = NONE;
        n[2] = view.size();
        if at.turn == 0.0 {
            let from =
                [0, 1].map(|i| at.part[i] * view.seen[i] - (at.mid[i] - at.half[i]) * step[i]);
            let [x, y] = step.map(|s| s.clamp(1.0, 2.5));
            n[0] = four([x0, x1, y0, y1]);
            n[1] = four([from[0], from[1], step[0], step[1]]);
            n[3] = four([x, y, much, 0.0]);
            let ends =
                [end(0, x0.floor()), end(1, y0.floor()), end(0, x1.ceil()), end(1, y1.ceil())];
            let ways = [Shade::Lay, Shade::LayMultiply, Shade::LayOverlay];
            return self.mixed(to, ways, ends, &view, n, blend);
        }
        let (s, c) = at.turn.sin_cos();
        // Measured from the middle it turns around.
        let [xs, ys] = [[x0, x1].map(|x| x - at.mid[0]), [y0, y1].map(|y| y - at.mid[1])];
        let corners =
            xs.map(|x| ys.map(|y| [at.mid[0] + x * c - y * s, at.mid[1] + x * s + y * c]));
        let ends = |i: usize| {
            let all = corners.iter().flatten().map(|p| p[i]);
            let low = all.clone().fold(f64::MAX, f64::min) - 1.0;
            [end(i, low), end(i, all.fold(f64::MIN, f64::max) + 2.0)]
        };
        let ([left, right], [top, bottom]) = (ends(0), ends(1));
        // In between two, as long as nothing would be left out.
        let small = step[0].max(step[1]) > 1.25;
        let [x, y] = if small { step.map(|s| s.clamp(1.0, 2.5)) } else { [1.0; 2] };
        let mid = [0, 1].map(|i| at.part[i] * view.seen[i] + long(i) / 2.0);
        n[0] = four([at.mid[0], at.mid[1], c, s]);
        n[1] = four([xs[0], xs[1], ys[0], ys[1]]);
        n[3] = four([x, y, much, 0.0]);
        n[4] = four([mid[0], mid[1], step[0], step[1]]);
        let ways = [Shade::Turned, Shade::TurnedMultiply, Shade::TurnedOverlay];
        self.mixed(to, ways, [left, top, right, bottom], &view, n, blend)
    }

    /// Draws one thing on what is there.
    fn mixed(
        &self,
        to: &mut Pane,
        ways: Ways,
        at: [u32; 4],
        from: &View,
        n: Numbers,
        blend: Blend,
    ) -> Result<()> {
        let (way, mix) = match blend {
            Blend::Normal => (0, Mix::Over),
            Blend::Add => (0, Mix::Add),
            Blend::Screen => (0, Mix::Screen),
            Blend::Multiply if !to.clear => (0, Mix::Multiply),
            Blend::Multiply => (1, Mix::Instead),
            Blend::Overlay => (2, Mix::Instead),
        };
        if way == 0 {
            return self.gear.draw(ways[0], to, at, &[from], &n, mix);
        }
        let under = self.gear.pane(to.size, Kind::Bgra, to.clear)?;
        self.gear.copy(&under, to, at)?;
        self.gear.draw(ways[way], to, at, &[from, &under.view()?], &n, mix)
    }
}

/// Where the pixels of a new picture of this size are found in a part of an
/// old one: which place lies at 0, and how far it is to the next one. And how
/// far each of them reaches.
fn taken(from: &View, part: [f64; 4], size: [u32; 2]) -> ([f32; 4], [f32; 2]) {
    let step = [0, 1].map(|i| (part[i + 2] - part[i]) * from.seen[i] / f64::from(size[i]));
    let at = [part[0] * from.seen[0], part[1] * from.seen[1], step[0], step[1]];
    (four(at), step.map(|s| s.clamp(1.0, 2.5) as f32))
}

fn put_sum(n: &mut Numbers, grade: &Grade) {
    let s = Sum::of(grade);
    let with = |v: [f32; 3], last: f32| [v[0], v[1], v[2], last];
    n[7..10].copy_from_slice(&s.from);
    n[10] = with(s.c0, s.low);
    n[11] = with(s.c1, s.high);
    n[12] = with(s.l0, 0.0);
    n[13] = with(s.one, 0.0);
    n[14] = with(s.one1, 0.0);
}
