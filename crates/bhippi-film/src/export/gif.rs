//! GIFs. They know 256 colours at a time, so the best 255 of all of the film
//! are found first, and what lies between two of them is made of dots of
//! both. The last one means "as before": most of a picture stays the same,
//! and that takes no room.

use std::borrow::Cow;
use std::io::Write;
use std::sync::Arc;

use bhippi_video::time::Rate;
use gif::{DisposalMethod, Encoder, EncodingError, Frame, Repeat};

use crate::draw::Sheet;

/// The one that means "as before".
const SAME: u8 = 255;
/// Of so many pictures the colours are taken.
pub const SAMPLES: u32 = 30;
/// How far the dots go from the colour that is meant.
const DOTS: f32 = 17.0;
/// How much the eye makes of red, green and blue.
const EYE: [i32; 3] = [3, 6, 2];

/// Colours, and which of them is closest to any other.
pub struct Palette {
    colours: Vec<[u8; 3]>,
    /// For 64 steps of red, green and blue each.
    near: Vec<u8>,
}

/// Colours that lie together, each with how often it is there.
struct Group {
    all: Vec<([f32; 3], f32)>,
    mean: [f32; 3],
    /// How far they are from their mean, for each of the three.
    far: [f32; 3],
}

impl Group {
    fn new(all: Vec<([f32; 3], f32)>) -> Self {
        let n: f32 = all.iter().map(|c| c.1).sum::<f32>().max(1.0);
        let sum = |k: usize| all.iter().map(|(c, n)| c[k] * n).sum::<f32>();
        let mean = [0, 1, 2].map(|k| sum(k) / n);
        let far = |k: usize| all.iter().map(|(c, n)| (c[k] - mean[k]).powi(2) * n).sum::<f32>();
        let far = [0, 1, 2].map(|k| far(k) * EYE[k] as f32);
        Self { all, mean, far }
    }

    /// Two that lie closer together each, cut across its longest side.
    fn halves(self) -> [Self; 2] {
        let k = (0..3).max_by(|a, b| self.far[*a].total_cmp(&self.far[*b])).unwrap_or(0);
        let (a, b) = self.all.into_iter().partition(|(c, _)| c[k] < self.mean[k]);
        [Self::new(a), Self::new(b)]
    }
}

impl Palette {
    pub fn of(samples: &[Arc<Sheet>]) -> Self {
        // Colours that hardly differ count as one.
        let mut all = vec![[0u64; 4]; 1 << 15];
        for p in samples.iter().flat_map(|s| s.bgra.as_chunks::<4>().0) {
            let [b, g, r] = [0, 1, 2].map(|i| usize::from(p[i]));
            let one = &mut all[(r >> 3) << 10 | (g >> 3) << 5 | b >> 3];
            [r, g, b, 1].iter().zip(one).for_each(|(v, to)| *to += *v as u64);
        }
        let some = all.iter().filter(|c| c[3] > 0);
        let mean = |c: &[u64; 4]| {
            let n = c[3] as f32;
            ([0, 1, 2].map(|k| c[k] as f32 / n), n)
        };
        let mut groups = vec![Group::new(some.map(mean).collect())];
        while groups.len() < usize::from(SAME) {
            let far = |g: &Group| g.far.iter().sum::<f32>();
            let widest =
                (0..groups.len()).max_by(|a, b| far(&groups[*a]).total_cmp(&far(&groups[*b])));
            let Some(i) = widest.filter(|i| far(&groups[*i]) > 0.0 && groups[*i].all.len() > 1)
            else {
                break;
            };
            let [a, b] = groups.swap_remove(i).halves();
            groups.extend([a, b]);
        }
        let colours: Vec<[u8; 3]> =
            groups.iter().map(|g| g.mean.map(|v| v.round().clamp(0.0, 255.0) as u8)).collect();
        let near =
            (0..1 << 18).map(|i| closest(&colours, [i >> 12, i >> 6, i].map(|v| (v & 63) * 4 + 2)));
        Self { near: near.collect(), colours }
    }

    fn near(&self, [r, g, b]: [i32; 3]) -> u8 {
        let step = |v: i32| v.clamp(0, 255) as usize >> 2;
        self.near[step(r) << 12 | step(g) << 6 | step(b)]
    }

    /// As it stands in the file.
    fn bytes(&self) -> Vec<u8> {
        let mut all: Vec<u8> = self.colours.iter().flatten().copied().collect();
        all.resize(256 * 3, 0);
        all
    }
}

fn closest(all: &[[u8; 3]], c: [i32; 3]) -> u8 {
    let far =
        |p: &[u8; 3]| -> i32 { (0..3).map(|k| (i32::from(p[k]) - c[k]).pow(2) * EYE[k]).sum() };
    let (mut best, mut least) = (0, i32::MAX);
    for (i, p) in all.iter().enumerate() {
        let far = far(p);
        if far < least {
            (best, least) = (i as u8, far);
        }
    }
    best
}

/// Which dots become the brighter one first: evenly spread, and the same in
/// every picture, so nothing swims.
fn dots() -> [i32; 64] {
    std::array::from_fn(|i| {
        let (x, y) = (i % 8, i / 8);
        let (mut v, a) = (0, x ^ y);
        for bit in 0..3 {
            v = v << 2 | (a >> bit & 1) << 1 | (y >> bit & 1);
        }
        (((v as f32 + 0.5) / 64.0 - 0.5) * DOTS).round() as i32
    })
}

pub struct Gif<W: Write> {
    to: Encoder<W>,
    palette: Palette,
    dots: [i32; 64],
    size: [usize; 2],
    rate: Rate,
    /// What is seen now, and of which colours that was made.
    shown: Vec<u8>,
    was: Vec<[u8; 4]>,
    /// A change that small is none.
    small: u8,
    pub count: u32,
}

impl<W: Write> Gif<W> {
    pub fn new(to: W, size: [u32; 2], rate: Rate, palette: Palette, small: u8) -> Written<Self> {
        let mut to = Encoder::new(to, size[0] as u16, size[1] as u16, &palette.bytes())?;
        to.set_repeat(Repeat::Infinite)?;
        let size = size.map(|n| n as usize);
        let (shown, was) = (vec![SAME; size[0] * size[1]], vec![[0; 4]; size[0] * size[1]]);
        Ok(Self { to, palette, dots: dots(), size, rate, shown, was, small, count: 0 })
    }

    /// How long this one is seen, in hundredths of a second. Rounded so that
    /// all of them together are right.
    fn long(&self) -> u16 {
        let at = |i: u32| (self.rate.seconds(i.into()) * 100.0).round();
        (at(self.count + 1) - at(self.count)) as u16
    }

    pub fn add(&mut self, sheet: &Sheet) -> Written<()> {
        let [w, h] = self.size;
        let mut new = vec![SAME; w * h];
        // The part that changed: left, top, right, bottom.
        let mut part = [w, h, 0, 0];
        for (y, new) in new.chunks_exact_mut(w).enumerate() {
            let at = y * w;
            let (shown, was) = (&mut self.shown[at..at + w], &mut self.was[at..at + w]);
            for (x, p) in sheet.row(y).as_chunks::<4>().0.iter().enumerate() {
                let far = (0..3).map(|i| p[i].abs_diff(was[x][i])).max().unwrap_or(0);
                if far <= self.small && shown[x] != SAME {
                    continue;
                }
                let dot = self.dots[(y % 8) * 8 + x % 8];
                let i = self.palette.near([p[2], p[1], p[0]].map(|v| i32::from(v) + dot));
                was[x] = *p;
                if i != shown[x] {
                    (new[x], shown[x]) = (i, i);
                    part = [part[0].min(x), part[1].min(y), part[2].max(x + 1), part[3].max(y + 1)];
                }
            }
        }
        // One that is just like the one before takes a single dot.
        let [left, top, right, bottom] = if part[2] == 0 { [0, 0, 1, 1] } else { part };
        let rows = new.chunks_exact(w).take(bottom).skip(top);
        let buffer: Vec<u8> = rows.flat_map(|r| &r[left..right]).copied().collect();
        let frame = Frame {
            delay: self.long(),
            dispose: DisposalMethod::Keep,
            transparent: Some(SAME),
            left: left as u16,
            top: top as u16,
            width: (right - left) as u16,
            height: (bottom - top) as u16,
            buffer: Cow::Owned(buffer),
            ..Frame::default()
        };
        self.count += 1;
        self.to.write_frame(&frame)
    }

    pub fn end(self) -> Written<W> {
        let mut to = self.to.into_inner()?;
        to.flush().map_err(EncodingError::from)?;
        Ok(to)
    }
}

pub type Written<T> = Result<T, EncodingError>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{By, Film};
    use crate::ticks;

    /// A soft picture over which a square goes from left to right.
    fn picture(i: u32) -> Sheet {
        let mut s = Sheet::raw([96, 64], false);
        for (k, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (k as u32 % 96, k as u32 / 96);
            let inside = (i * 4..i * 4 + 16).contains(&x) && (24..40).contains(&y);
            *p = if inside { [30, 40, 230, 255] } else { [(x * 2) as u8, (y * 3) as u8, 60, 255] };
        }
        s
    }

    fn made(all: &[Sheet], rate: Rate) -> Vec<u8> {
        let samples: Vec<_> = all.iter().map(|s| Arc::new(s.clone())).collect();
        let mut g = Gif::new(Vec::new(), all[0].size, rate, Palette::of(&samples), 0).unwrap();
        all.iter().for_each(|s| g.add(s).unwrap());
        g.end().unwrap()
    }

    #[test]
    fn what_moves_and_what_stays_comes_back() {
        // Twice the same in the middle.
        let all: Vec<Sheet> = [0, 1, 2, 3, 3, 4, 9, 14].map(picture).into();
        let rate = Rate::new(12, 1).unwrap();
        let file = made(&all, rate);
        let path = std::env::temp_dir().join(format!("bhippi-gif-{}.gif", std::process::id()));
        std::fs::write(&path, &file).unwrap();
        let mut film = Film::open_by(&path, By::Bhippi).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((film.facts.size, film.facts.pictures), ([96, 64], Some(8)));
        for (i, want) in all.iter().enumerate() {
            let at = ticks::of((i as i64 * 100 + 6) / 12, 100);
            let (begun, p) = film.at(at).unwrap().unwrap();
            assert_eq!(begun, ticks::of((i as f64 * 100.0 / 12.0).round() as i64, 100), "{i}");
            let got = p.small([96, 64]);
            // A dot may be another colour, a few of them together are right.
            let mean = |b: &[u8], x: usize, y: usize, k: usize| -> i32 {
                let one = |i: usize| i32::from(b[((y + i / 8) * 96 + x + i % 8) * 4 + k]);
                (0..64).map(one).sum::<i32>() / 64
            };
            for (x, y) in (0..88).step_by(8).flat_map(|x| (0..56).step_by(8).map(move |y| (x, y))) {
                for k in 0..3 {
                    let (a, b) = (mean(&want.bgra, x, y, k), mean(&got.bgra, x, y, k));
                    assert!((a - b).abs() <= 9, "picture {i} at {x}, {y}: {a} became {b}");
                }
            }
        }
        // The first one is most of it.
        let first = made(&all[..1], rate).len();
        assert!(file.len() < first * 3, "{} after {first}", file.len());
    }

    #[test]
    fn few_colours_stay_what_they_are() {
        let colours = [[0, 0, 0], [255, 255, 255], [200, 30, 40], [10, 120, 240]];
        let mut s = Sheet::raw([64, 64], false);
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [r, g, b] = colours[i / 1_024];
            *p = [b, g, r, 255];
        }
        let p = Palette::of(&[Arc::new(s)]);
        assert_eq!(p.colours.len(), 4);
        for c in colours {
            assert_eq!(p.colours[usize::from(p.near(c.map(i32::from)))], c.map(|v| v as u8));
        }
        let mut dots = dots();
        dots.sort_unstable();
        assert_eq!((dots[0], dots[63], dots.iter().sum::<i32>().abs() < 8), (-8, 8, true));
    }
}
