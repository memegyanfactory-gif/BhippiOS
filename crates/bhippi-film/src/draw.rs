//! Puts together what is seen at one moment of a video: pictures at their
//! places, words, effect layers, the way from one clip to the next.
//!
//! The list comes from the document (`bhippi_video::seen`). Everything that
//! only moves, mixes and colours pictures is done here by the processor: most
//! moments are like that, and then no graphics card has to wake up.

mod colour;
mod lay;
mod sheet;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use bhippi_video::doc::{Source, Video};
use bhippi_video::seen::{Blend, Change, Layer, Seen, Shot, Show, Thing, Turn, Words};

use self::colour::{Grade, Table};
use self::lay::{Place, halved, lay};
pub use self::sheet::Sheet;
use self::sheet::{between, over};
use crate::picture::Planes;

/// Gives the pictures of files.
pub trait Pictures {
    /// The picture of a source, upright. `at` counts pictures of the video
    /// from its beginning; `need` is how large all of it will be seen. A
    /// larger one is fine, a smaller one is taken when there is no other.
    fn picture(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2]) -> Option<Arc<Planes>>;
}

/// Kept from one moment to the next: stills and looks do not change.
const KEPT: usize = 6;

struct Ink {
    from: Arc<Planes>,
    size: [u32; 2],
    grade: Grade,
    sheet: Arc<Sheet>,
}

#[derive(Default)]
pub struct Painter {
    inks: Vec<Ink>,
    tables: Vec<(Grade, Arc<Table>)>,
    missing: usize,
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
        let mut to = Sheet::new(size, Some(rgb(&video.background).unwrap_or_default()));
        self.all(&mut to, seen, &mut Work { video, files });
        to
    }

    /// How many pictures were not there for the last moment.
    pub fn missing(&self) -> usize {
        self.missing
    }

    fn all(&mut self, to: &mut Sheet, seen: &Seen, w: &mut Work<'_>) {
        for t in &seen.things {
            match t {
                Thing::Shot(s) => self.shot(to, s, w),
                Thing::Turn(t) => self.turn(to, t, w),
                Thing::Words(t) => self.words(to, t),
                Thing::Layer(l) => self.layer(to, l),
            }
        }
    }

    fn shot(&mut self, to: &mut Sheet, s: &Shot, w: &mut Work<'_>) {
        let place = |shape| Place::new(&s.spot, shape, w.video.size, to.size);
        let grade = Grade::of(&s.change);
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
                let full = spot.covers(to.size) && spot.part == [0.0, 0.0, 1.0, 1.0];
                if full && s.fills && grade.is_nothing() {
                    // The usual case by far.
                    p.paint(to.size, &mut to.bgra);
                    return;
                }
                let size = if full { to.size } else { halved(p.size, spot.whole()) };
                let ink = self.ink(&p, size, &grade);
                if full {
                    to.put(&ink, s.opacity, s.blend);
                } else {
                    lay(to, &ink, &spot, s.opacity, s.blend);
                }
            }
            Show::Comp { seen, .. } => {
                let spot = place(w.video.size);
                let plain = grade.is_nothing() && s.opacity > 0.999 && s.blend == Blend::Normal;
                if plain && spot.covers(to.size) && (seen.solid || is_flat(seen)) {
                    return self.all(to, seen, w);
                }
                let mut inner = Sheet::new(comp_size(to.size, s.spot.scale), None);
                self.all(&mut inner, seen, w);
                if !grade.is_nothing() {
                    self.table(&grade).on(&mut inner.bgra, inner.clear, 1.0);
                }
                lay(to, &inner, &spot, s.opacity, s.blend);
            }
            Show::Code { .. } => {}
        }
    }

    /// A picture at this size with its colours changed.
    fn ink(&mut self, p: &Arc<Planes>, size: [u32; 2], grade: &Grade) -> Arc<Sheet> {
        let same = |i: &Ink| Arc::ptr_eq(&i.from, p) && i.size == size && i.grade == *grade;
        if let Some(i) = self.inks.iter().position(same) {
            let ink = self.inks.remove(i);
            let sheet = ink.sheet.clone();
            self.inks.push(ink);
            return sheet;
        }
        let mut sheet = Sheet::of(p, size);
        if !grade.is_nothing() {
            self.table(grade).on(&mut sheet.bgra, sheet.clear, 1.0);
        }
        let sheet = Arc::new(sheet);
        if self.inks.len() >= KEPT {
            self.inks.remove(0);
        }
        self.inks.push(Ink { from: p.clone(), size, grade: grade.clone(), sheet: sheet.clone() });
        sheet
    }

    fn table(&mut self, grade: &Grade) -> Arc<Table> {
        let table = match self.tables.iter().position(|(g, _)| g == grade) {
            Some(i) => self.tables.remove(i).1,
            None => Arc::new(Table::new(grade)),
        };
        if self.tables.len() >= KEPT {
            self.tables.remove(0);
        }
        self.tables.push((grade.clone(), table.clone()));
        table
    }

    fn layer(&mut self, to: &mut Sheet, l: &Layer) {
        let grade = Grade::of(&l.change);
        if grade.is_nothing() {
            return;
        }
        let table = self.table(&grade);
        if l.blend == Blend::Normal {
            table.on(&mut to.bgra, to.clear, l.opacity as f32);
        } else {
            let mut top = to.clone();
            table.on(&mut top.bgra, top.clear, 1.0);
            to.put(&top, l.opacity, l.blend);
        }
    }

    fn words(&mut self, _: &mut Sheet, _: &Words) {}

    fn turn(&mut self, to: &mut Sheet, t: &Turn, w: &mut Work<'_>) {
        let [a, b] = [0, 1].map(|i| match &t.shots[i] {
            Some(s) => {
                let mut side = Sheet::new(to.size, None);
                self.shot(&mut side, s, w);
                side
            }
            // Nothing there: the dark, or what is under the comp.
            None => Sheet::new(to.size, (!to.clear).then_some([0; 3])),
        });
        let width = to.size[0] as usize;
        let mut way = Way::new(&t.kind, t.part, width);
        let (mut line, all) = (vec![0u8; width * 4], vec![256u16; width]);
        for (y, to) in to.bgra.chunks_exact_mut(width * 4).enumerate() {
            way.row(&mut line, a.row(y), b.row(y));
            over(to, &line, &all, Blend::Normal);
        }
    }
}

/// The way from one picture to the next.
enum Way {
    /// Both at once, this much of the second at each place.
    Mix(Vec<u16>),
    /// One of them, darker.
    Dip { second: bool, light: u16 },
    /// Both move by so many pixels.
    Push(usize),
    /// The second comes in over the first, which moves and gets darker.
    Slide { by: usize, back: usize, dark: Vec<u16> },
}

impl Way {
    fn new(kind: &str, part: f64, width: usize) -> Self {
        let wide = width as f64;
        let e = soft(0.0, 1.0, part);
        let k = |v: f64| (v.clamp(0.0, 1.0) * 256.0).round() as u16;
        let place = |x: usize| (x as f64 + 0.5) / wide;
        match kind {
            "dip" => {
                let far = (part - 0.5).abs() * 2.0;
                Way::Dip { second: part >= 0.5, light: k(soft(0.0, 1.0, far)) }
            }
            "push" => Way::Push((e * wide).round() as usize),
            "slide" => {
                let edge = 1.0 - e;
                let dark = |x| 1.0 - 0.55 * e - 0.35 * ((place(x) - edge) * 14.0).exp() * edge;
                Way::Slide {
                    by: (edge * wide).round() as usize,
                    back: (e * 0.25 * wide).round() as usize,
                    dark: (0..width).map(|x| k(dark(x))).collect(),
                }
            }
            "wipe" => {
                let edge = e * 1.2 - 0.1;
                Way::Mix((0..width).map(|x| k(soft(-0.1, 0.1, edge - place(x)))).collect())
            }
            _ => Way::Mix(vec![k(e); width]),
        }
    }

    fn row(&mut self, to: &mut [u8], a: &[u8], b: &[u8]) {
        match self {
            Way::Mix(much) => between(to, a, b, much),
            Way::Dip { second, light } => {
                let from = if *second { b } else { a };
                darker(to, from, *light);
                to.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            }
            Way::Push(by) => {
                let by = (*by * 4).min(to.len());
                let (left, right) = to.split_at_mut(a.len() - by);
                left.copy_from_slice(&a[by..]);
                right.copy_from_slice(&b[..by]);
            }
            Way::Slide { by, back, dark } => {
                let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
                let last = a.len() - 1;
                for (x, to) in to.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    if x >= *by {
                        *to = b[x - *by];
                    } else {
                        *to = a[(x + *back).min(last)];
                        let k = u32::from(dark[x]);
                        to[..3]
                            .iter_mut()
                            .for_each(|c| *c = ((u32::from(*c) * k + 128) >> 8) as u8);
                    }
                }
            }
        }
    }
}

fn darker(to: &mut [u8], from: &[u8], light: u16) {
    for (to, from) in to.iter_mut().zip(from) {
        *to = ((u32::from(*from) * u32::from(light) + 128) >> 8) as u8;
    }
}

fn soft(from: f64, to: f64, v: f64) -> f64 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

/// A comp that is seen small is drawn small. A few fixed sizes, so that
/// nothing trembles while it grows.
fn comp_size(to: [u32; 2], scale: f64) -> [u32; 2] {
    const SIZES: [f64; 6] = [0.125, 0.25, 0.5, 1.0, 1.5, 2.0];
    let k = SIZES.into_iter().find(|k| *k >= scale - 1e-6).unwrap_or(2.0);
    to.map(|n| ((f64::from(n) * k).round() as u32).max(1))
}

/// Does a moment need the graphics card? Colours, places and simple ways
/// from clip to clip do not.
pub fn is_plain(seen: &Seen) -> bool {
    let calm = |c: &Change| c.effects.is_empty();
    let shot = |s: &Shot| {
        calm(&s.change)
            && match &s.show {
                Show::Comp { seen, .. } => is_plain(seen),
                Show::Source { .. } | Show::Code { .. } => true,
            }
    };
    seen.things.iter().all(|t| match t {
        Thing::Shot(s) => shot(s),
        Thing::Turn(t) => {
            matches!(&*t.kind, "dissolve" | "dip" | "push" | "slide" | "wipe")
                && t.shots.iter().flatten().all(|s| shot(s))
        }
        Thing::Words(w) => calm(&w.change),
        Thing::Layer(l) => calm(&l.change),
    })
}

/// `#ffcc00` as red, green and blue.
pub fn rgb(text: &str) -> Option<[u8; 3]> {
    let h = text.trim().strip_prefix('#')?;
    let n = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([n(0)?, n(2)?, n(4)?])
}
