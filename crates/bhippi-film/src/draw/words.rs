//! Titles and subtitles.
//!
//! [`title`] and [`subtitle`] say what stands where at a moment, [`ink`]
//! draws it. While a text stands still the list stays the same, and then it
//! is not drawn again.

mod emoji;
mod ink;
pub mod letters;
mod subtitle;
#[cfg(test)]
mod tests;
mod title;

use std::sync::Arc;

use bhippi_video::seen::Words;

pub use self::ink::Ink;
use self::letters::Line;

/// What a text is made of at one moment, in pixels of the picture.
#[derive(Debug, Default, PartialEq)]
pub struct Drawing {
    /// From the bottom up.
    pub parts: Vec<Part>,
    pub shadow: Option<Shadow>,
    /// Around the text when it stands still: left, top, right, bottom.
    pub frame: [f32; 4],
    /// How large the letters of a title are, as its size counts them. What
    /// does not fit is written smaller than it was asked for.
    pub size: f32,
    /// Turned to the right around a point, in radians.
    pub turn: f32,
    pub around: [f32; 2],
}

#[derive(Debug, PartialEq)]
pub enum Part {
    Letter(Stamp),
    /// A plate, a line, a cursor: left, top, right, bottom.
    Plate {
        at: [f32; 4],
        round: f32,
        colour: Colour,
    },
}

/// A letter at its place.
#[derive(Debug)]
pub struct Stamp {
    pub line: Arc<Line>,
    pub letter: usize,
    /// Where it begins on its line, and how high letters are.
    pub at: [f32; 2],
    pub size: f32,
    pub colour: Colour,
    /// Only its edge, so wide, instead of all of it.
    pub edge: f32,
}

impl PartialEq for Stamp {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.line, &o.line)
            && (self.letter, self.at, self.size, self.colour, self.edge)
                == (o.letter, o.at, o.size, o.colour, o.edge)
    }
}

/// Dark behind the letters, so that they can be read on anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub much: f32,
    pub soft: f32,
    pub down: f32,
}

/// Red, green, blue from 0 to 1, and how much of it.
pub type Colour = [f32; 4];

pub fn colour(text: Option<&str>, usual: [u8; 3]) -> [f32; 3] {
    text.and_then(super::rgb).unwrap_or(usual).map(|v| f32::from(v) / 255.0)
}

/// How long everything takes was found at 30 pictures a second.
const PACE: f64 = 30.0;

/// The height the size of letters counts from: phones held upright get larger
/// ones for their width.
fn unit(size: [f32; 2]) -> f32 {
    let more = if size[0] / size[1] < 1.2 { 1.45 } else { 1.1 };
    size[1].min(size[0] * 0.5625 * more)
}

fn part(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// Fast at first, then slower.
fn out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn drawing(w: &Words, per_second: f64, size: [u32; 2]) -> Drawing {
    let size = size.map(|n| n as f32);
    let pace = PACE / per_second;
    match &w.subtitles {
        Some((style, at)) => subtitle::drawing(&w.clip, w.now * pace, pace, style, *at, size),
        None => title::drawing(&w.clip, w.now, pace, size),
    }
}

/// So many texts are kept as they were drawn last.
const KEPT: usize = 24;

/// Texts that stand still are drawn once.
#[derive(Default)]
pub struct Texts {
    kept: Vec<(Drawing, Option<Arc<Ink>>)>,
}

impl Texts {
    pub fn ink(&mut self, w: &Words, per_second: f64, size: [u32; 2]) -> Option<Arc<Ink>> {
        let d = drawing(w, per_second, size);
        if let Some(i) = self.kept.iter().position(|k| k.0 == d) {
            let kept = self.kept.remove(i);
            let ink = kept.1.clone();
            self.kept.push(kept);
            return ink;
        }
        let ink = ink::draw(&d, size).map(Arc::new);
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push((d, ink.clone()));
        ink
    }
}

/// Where a text stands before it is turned: left, top, right, bottom, in
/// parts of the picture. And how large the letters of a title really are.
pub fn frame(w: &Words, per_second: f64, size: [u32; 2]) -> ([f32; 4], f32) {
    let d = drawing(w, per_second, size);
    let [x, y] = size.map(|n| n.max(1) as f32);
    let f = d.frame;
    ([f[0] / x, f[1] / y, f[2] / x, f[3] / y], d.size)
}

/// Where the lowest row of subtitles stands when nobody has said so, from 0
/// at the top to 1 at the bottom.
pub fn usual_height(style: &str, size: [u32; 2]) -> f64 {
    let v = subtitle::usual(style, size.map(|n| n as f32));
    (f64::from(v) * 1000.0).round() / 1000.0
}
