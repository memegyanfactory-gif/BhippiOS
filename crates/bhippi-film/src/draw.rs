//! Puts together what is seen at one moment of a video: pictures at their
//! places, words, effect layers, the way from one clip to the next.
//!
//! The list comes from the document (`bhippi_video::seen`). The processor can
//! do all of it: so the preview never waits for a graphics card that is busy
//! with something else. Where there is a card with nothing else to do, it does
//! the very same sums, many times faster ([`card`]).
//!
//! What a clip goes through, in this order: its picture, colours, effects one
//! after the other, its place (cut, moved, sized, turned), how much of it and
//! how it mixes, and at last the way to the next clip.

#[cfg(windows)]
pub mod card;
#[cfg(not(windows))]
#[path = "draw/none.rs"]
pub mod card;
mod colour;
mod effects;
mod lay;
mod pixel;
mod sheet;
mod soft;
mod stretch;
#[cfg(test)]
mod tests;
mod ways;
pub mod words;

use std::sync::Arc;

use bhippi_video::doc::{Source, Video};
use bhippi_video::seen::{Blend, Change, Fx, Layer, Seen, Shot, Show, Thing, Turn, Words};

pub use self::colour::Grade;
pub use self::lay::Place;
use self::lay::{ALL, halved, lay};
pub use self::sheet::Sheet;
use self::sheet::{over, strength, toward};
use self::stretch::stretched;
use crate::picture::Planes;

/// Another number for every other way of drawing the same thing. Whoever
/// changes how something looks counts it up: finished pieces of films that
/// are kept from before are made anew then.
pub const VERSION: u32 = 1;

/// Gives the pictures of files.
pub trait Pictures {
    /// The picture of a source, upright. `at` counts pictures of the video
    /// from its beginning; `need` is how large all of it will be seen. A
    /// larger one is fine, a smaller one is taken when there is no other.
    fn picture(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2]) -> Option<Arc<Planes>>;

    /// The same in the graphics card's memory. An error: the card is lost.
    fn there(
        &mut self,
        easel: &card::Easel,
        source: &Arc<Source>,
        at: f64,
        need: [f64; 2],
    ) -> Result<Option<Arc<card::Lies>>, card::Error> {
        self.picture(source, at, need).map(|p| easel.film(&p)).transpose()
    }
}

/// Kept from one moment to the next, for stills do not change; but no more
/// than so many.
const KEPT: usize = 6;

/// A picture as it is before it goes to its place.
struct Ink {
    from: From,
    how: How,
    sheet: Arc<Sheet>,
    /// Seen in the moment that was drawn last.
    seen: bool,
}

enum From {
    Picture(Arc<Planes>),
    Words(Arc<words::Ink>),
}

impl PartialEq for From {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (From::Picture(a), From::Picture(b)) => Arc::ptr_eq(a, b),
            (From::Words(a), From::Words(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(PartialEq)]
struct How {
    size: [u32; 2],
    /// Left, top, right, bottom, from 0 to 1.
    part: [f64; 4],
    grade: Grade,
    effects: Vec<Fx>,
    /// Seconds of the clip, when an effect moves by itself.
    now: f64,
}

impl How {
    fn new(size: [u32; 2], c: &Change, now: f64) -> Self {
        let now = if effects::moves(&c.effects) { now } else { 0.0 };
        Self { size, part: ALL, grade: Grade::of(c), effects: c.effects.clone(), now }
    }

    /// Effects are done to what is seen of a picture, and as large as it is
    /// seen: `spot` is where all of that lies then. `own`: how large the
    /// picture is.
    fn fit(&mut self, scale: f64, spot: &mut Place, own: [u32; 2]) {
        if self.effects.is_empty() {
            return;
        }
        self.size = grown(spot.half.map(|h| h * 2.0 / scale), scale);
        std::mem::swap(&mut self.part, &mut spot.part);
        if self.effects.iter().all(effects::is_soft) {
            // Larger than the picture itself nothing comes out any finer.
            let own = [0, 1].map(|i| (self.part[i + 2] - self.part[i]) * f64::from(own[i]));
            let own = own.map(|n| (n.round() as u32).max(1));
            if own[0] < self.size[0] && own[1] < self.size[1] {
                self.size = own;
            }
        }
    }

    /// First the colours, then the effects one after the other.
    fn change(&self, s: &mut Sheet) {
        if !self.grade.is_nothing() {
            self.grade.on(&mut s.bgra, s.clear, 1.0);
        }
        effects::apply(s, &self.effects, self.now);
    }
}

#[derive(Default)]
pub struct Painter {
    inks: Vec<Ink>,
    texts: words::Texts,
    missing: usize,
    /// What the sheet has to be filled with before something is laid on it.
    /// Mostly the lowest picture hides all of it, and nobody ever does that.
    bare: Option<[u8; 4]>,
    /// The picture that was drawn last right on its sheet.
    last: Option<(From, How)>,
}

/// One moment that is being drawn.
struct Work<'a> {
    video: &'a Video,
    files: &'a mut dyn Pictures,
}

impl Painter {
    /// Draws a moment at this size.
    pub fn draw(
        &mut self,
        video: &Video,
        seen: &Seen,
        size: [u32; 2],
        files: &mut dyn Pictures,
    ) -> Sheet {
        self.missing = 0;
        // Films go on: what was not seen the last time does not come back.
        self.inks.retain_mut(|i| std::mem::take(&mut i.seen));
        let [r, g, b] = rgb(&video.background).unwrap_or_default();
        self.bare = Some([b, g, r, 255]);
        let mut to = Sheet::raw(size, false);
        self.all(&mut to, seen, &mut Work { video, files });
        self.ground(&mut to);
        to
    }

    /// How many pictures were not there for the last moment.
    pub fn missing(&self) -> usize {
        self.missing
    }

    /// Something is laid on it now, and more than that may be seen.
    fn ground(&mut self, to: &mut Sheet) {
        self.bare.take().into_iter().for_each(|pixel| to.fill(pixel));
    }

    /// What `draw` draws, on a sheet of its own with nothing around it.
    fn alone(&mut self, size: [u32; 2], draw: impl FnOnce(&mut Self, &mut Sheet)) -> Sheet {
        let under = self.bare.replace([0; 4]);
        let mut own = Sheet::raw(size, true);
        draw(self, &mut own);
        self.ground(&mut own);
        self.bare = under;
        own
    }

    fn all(&mut self, to: &mut Sheet, seen: &Seen, w: &mut Work<'_>) {
        for t in &seen.things {
            match t {
                Thing::Shot(s) => self.shot(to, s, w),
                Thing::Turn(t) => self.turn(to, t, w),
                Thing::Words(t) => self.words(to, t, w.video.rate.per_second()),
                Thing::Layer(l) => {
                    self.ground(to);
                    layer(to, l, w.video.rate.per_second());
                }
            }
        }
    }

    fn shot(&mut self, to: &mut Sheet, s: &Shot, w: &mut Work<'_>) {
        if s.spot.scale <= 0.0 {
            return;
        }
        let place = |shape| Place::new(&s.spot, shape, w.video.size, to.size);
        let now = s.now / w.video.rate.per_second();
        match &s.show {
            Show::Source { source, at } => {
                let known = source.facts.picture;
                let mut spot = place(known.unwrap_or(w.video.size));
                let Some(p) = w.files.picture(source, *at, spot.whole()) else {
                    self.missing += 1;
                    return;
                };
                if known.is_none() {
                    spot = place(p.size);
                }
                let full = spot.covers(to.size) && spot.part == ALL;
                let hides = s.fills && p.a.is_none() && spot.hides(to.size);
                if hides {
                    (self.bare, to.clear) = (None, false);
                } else {
                    self.ground(to);
                }
                let size = if full { to.size } else { halved(p.size, spot.whole()) };
                let mut how = How::new(size, &s.change, now);
                how.fit(s.spot.scale, &mut spot, p.size);
                let from = From::Picture(p.clone());
                if full && hides && how.size == to.size && !self.again(&from, &how) {
                    // The usual case by far.
                    p.ink(to.size, &mut to.bgra);
                    how.change(to);
                    self.last = Some((from, how));
                    return;
                }
                let ink = self.ink(from, how);
                if full && ink.size == to.size {
                    to.put(&ink, [0, 0], s.opacity, s.blend);
                } else {
                    lay(to, &ink, &spot, s.opacity, s.blend);
                }
            }
            Show::Comp { seen, .. } => {
                let spot = place(w.video.size);
                let Some(size) = apart(s, seen, &spot, to.size) else {
                    return self.all(to, seen, w);
                };
                let mut inner = self.alone(size, |p, inner| p.all(inner, seen, w));
                How::new(size, &s.change, now).change(&mut inner);
                if s.fills && !inner.clear && spot.hides(to.size) {
                    (self.bare, to.clear) = (None, false);
                } else {
                    self.ground(to);
                }
                lay(to, &inner, &spot, s.opacity, s.blend);
            }
            Show::Code { .. } => {}
        }
    }

    /// It was drawn a moment ago. So it does not move, and is worth keeping.
    fn again(&self, from: &From, how: &How) -> bool {
        self.last.as_ref().is_some_and(|l| l.0 == *from && l.1 == *how)
            || self.inks.iter().any(|i| i.from == *from && i.how == *how)
    }

    /// A picture with its colours and effects.
    fn ink(&mut self, from: From, how: How) -> Arc<Sheet> {
        if let Some(i) = self.inks.iter().position(|i| i.from == from && i.how == how) {
            let mut ink = self.inks.remove(i);
            let sheet = ink.sheet.clone();
            ink.seen = true;
            self.inks.push(ink);
            return sheet;
        }
        let mut sheet = match &from {
            From::Picture(p) if how.part == ALL => Sheet::of(p, how.size),
            From::Picture(p) => {
                let part = |i: usize| (how.part[i + 2] - how.part[i]).max(1e-9);
                let whole = [0, 1].map(|i| f64::from(how.size[i]) / part(i));
                stretched(&Sheet::of(p, halved(p.size, whole)), how.part, how.size)
            }
            // On all of the picture: an effect may reach far beyond letters.
            From::Words(w) => {
                let mut all = Sheet::new(how.size, None);
                all.put(&w.sheet, w.at, 1.0, Blend::Normal);
                all
            }
        };
        how.change(&mut sheet);
        let sheet = Arc::new(sheet);
        if self.inks.len() >= KEPT {
            self.inks.remove(0);
        }
        self.inks.push(Ink { from, how, sheet: sheet.clone(), seen: true });
        sheet
    }

    fn words(&mut self, to: &mut Sheet, w: &Words, per_second: f64) {
        let Some(ink) = self.texts.ink(w, per_second, to.size) else { return };
        self.ground(to);
        if w.change.is_nothing() {
            return to.put(&ink.sheet, ink.at, w.opacity, w.blend);
        }
        let how = How::new(to.size, &w.change, w.now / per_second);
        let all = self.ink(From::Words(ink), how);
        to.put(&all, [0, 0], w.opacity, w.blend);
    }

    fn turn(&mut self, to: &mut Sheet, t: &Turn, w: &mut Work<'_>) {
        let [a, b] = [0, 1].map(|i| match &t.shots[i] {
            Some(s) => self.alone(to.size, |p, side| p.shot(side, s, w)),
            // Nothing there: the dark, or what is under the comp.
            None => Sheet::new(to.size, (!to.clear).then_some([0; 3])),
        });
        let way = ways::between(&t.kind, t.part, a, b);
        if !way.clear {
            // Nothing is seen through it.
            self.bare = None;
            *to = way;
            return;
        }
        self.ground(to);
        let all = vec![256u16; to.size[0] as usize];
        to.each(|y, to| over(to, way.row(y), &all, Blend::Normal));
    }
}

/// The size of the sheet of its own that a comp is drawn on. None: it is
/// drawn right where it is seen.
fn apart(s: &Shot, seen: &Seen, spot: &Place, to: [u32; 2]) -> Option<[u32; 2]> {
    let plain = s.change.is_nothing() && s.opacity > 0.999 && s.blend == Blend::Normal;
    let there = plain && spot.covers(to) && (seen.solid || is_flat(seen));
    (!there).then(|| grown(to.map(f64::from), s.spot.scale))
}

/// Hears of a picture that is needed: the source, when, and how large.
pub type Found<'a> = dyn FnMut(&Arc<Source>, f64, [f64; 2]) + 'a;

/// Every picture a [`Painter`] asks for when it draws this moment at this
/// size. So they can be read before.
pub fn asked(video: &Video, seen: &Seen, size: [u32; 2], found: &mut Found) {
    let mut shot = |s: &Shot| {
        if s.spot.scale <= 0.0 {
            return;
        }
        let place = |shape| Place::new(&s.spot, shape, video.size, size);
        match &s.show {
            Show::Source { source, at } => {
                found(source, *at, place(source.facts.picture.unwrap_or(video.size)).whole());
            }
            Show::Comp { seen, .. } => {
                let inner = apart(s, seen, &place(video.size), size).unwrap_or(size);
                asked(video, seen, inner, found);
            }
            Show::Code { .. } => {}
        }
    };
    for t in &seen.things {
        match t {
            Thing::Shot(s) => shot(s),
            Thing::Turn(t) => t.shots.iter().flatten().for_each(|s| shot(s)),
            Thing::Words(_) | Thing::Layer(_) => {}
        }
    }
}

/// An effect layer: what is there so far goes through it and comes back
/// changed, as much as the layer is seen.
fn layer(to: &mut Sheet, l: &Layer, per_second: f64) {
    if l.change.is_nothing() {
        return;
    }
    if l.blend == Blend::Normal && l.change.effects.is_empty() {
        return Grade::of(&l.change).on(&mut to.bgra, to.clear, l.opacity);
    }
    let mut top = to.clone();
    How::new(to.size, &l.change, l.now / per_second).change(&mut top);
    if l.blend != Blend::Normal {
        return to.put(&top, [0, 0], l.opacity, l.blend);
    }
    // Instead of what was there, not on top of it: something may have become
    // smaller or softer.
    let much = vec![strength(l.opacity); to.size[0] as usize];
    let ground = top.clear && !to.clear;
    to.each(|y, to| {
        toward(to, top.row(y), &much);
        if ground {
            to.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        }
    });
}

/// Every thing in it simply lies on the one below: then a comp can be drawn
/// right where it is seen, without a picture of its own.
fn is_flat(seen: &Seen) -> bool {
    let shot = |s: &Shot| s.blend == Blend::Normal;
    seen.things.iter().all(|t| match t {
        Thing::Shot(s) => shot(s),
        Thing::Turn(t) => t.shots.iter().flatten().all(|s| shot(s)),
        Thing::Words(w) => w.blend == Blend::Normal,
        Thing::Layer(_) => false,
    })
}

/// What is seen small is drawn small, and larger for a closer look. A few
/// fixed sizes, so that nothing trembles while it grows. `size` is the one it
/// has at a scale of 1.
fn grown(size: [f64; 2], scale: f64) -> [u32; 2] {
    const SIZES: [f64; 6] = [0.125, 0.25, 0.5, 1.0, 1.5, 2.0];
    let k = SIZES.into_iter().find(|k| *k >= scale - 1e-6).unwrap_or(2.0);
    size.map(|n| ((n * k).round() as u32).max(1))
}

/// `#ffcc00` as red, green and blue.
pub fn rgb(text: &str) -> Option<[u8; 3]> {
    let h = text.trim().strip_prefix('#')?;
    let n = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([n(0)?, n(2)?, n(4)?])
}
