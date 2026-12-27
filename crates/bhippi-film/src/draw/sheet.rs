//! A picture while it is put together, and one laid on another.

use bhippi_video::seen::Blend;

use crate::picture::Planes;
use crate::pool;
use crate::wide::wide;

/// Blue, green, red, and how much is there: four bytes a pixel, the colours
/// multiplied with the last one. So pictures can be laid on each other
/// without a dark edge.
#[derive(Debug, PartialEq)]
pub struct Sheet {
    pub size: [u32; 2],
    pub bgra: Vec<u8>,
    /// Something can be seen through it.
    pub clear: bool,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        pool::give(std::mem::take(&mut self.bgra));
    }
}

impl Clone for Sheet {
    fn clone(&self) -> Self {
        let mut bgra = pool::take(self.bgra.len());
        bgra.copy_from_slice(&self.bgra);
        Self { size: self.size, bgra, clear: self.clear }
    }
}

impl Sheet {
    /// All of one colour: red, green, blue. None: nothing is there.
    pub fn new(size: [u32; 2], colour: Option<[u8; 3]>) -> Self {
        let size = size.map(|n| n.max(1));
        let mut bgra = pool::take(size[0] as usize * size[1] as usize * 4);
        match colour {
            None => bgra.fill(0),
            Some([r, g, b]) => bgra.as_chunks_mut::<4>().0.fill([b, g, r, 255]),
        }
        Self { size, bgra, clear: colour.is_none() }
    }

    /// A picture of a film at this size.
    pub fn of(p: &Planes, size: [u32; 2]) -> Self {
        let size = size.map(|n| n.max(1));
        let mut bgra = pool::take(size[0] as usize * size[1] as usize * 4);
        p.ink(size, &mut bgra);
        Self { size, bgra, clear: p.a.is_some() }
    }

    pub fn row(&self, y: usize) -> &[u8] {
        let w = self.size[0] as usize * 4;
        &self.bgra[y * w..(y + 1) * w]
    }

    pub fn rows(&mut self) -> std::slice::ChunksExactMut<'_, u8> {
        self.bgra.chunks_exact_mut(self.size[0] as usize * 4)
    }

    /// Another one on top of this one, its corner at `at`.
    pub fn put(&mut self, top: &Sheet, at: [i32; 2], much: f64, blend: Blend) {
        let much = strength(much);
        let [w, h] = self.size.map(|n| n as i32);
        let [tw, th] = top.size.map(|n| n as i32);
        let (left, right) = (at[0].max(0), (at[0] + tw).min(w));
        if much == 0 || right <= left {
            return;
        }
        let (n, from) = ((right - left) as usize, (left - at[0]) as usize * 4);
        let cover = vec![much; n];
        let hides = much == 256 && !top.clear && blend == Blend::Normal;
        for y in at[1].max(0)..(at[1] + th).min(h) {
            let to = (y * w + left) as usize * 4;
            let row = &top.row((y - at[1]) as usize)[from..from + n * 4];
            let to = &mut self.bgra[to..to + n * 4];
            if hides {
                to.copy_from_slice(row);
            } else {
                over(to, row, &cover, blend);
            }
        }
    }
}

/// From 0 to 256.
pub fn strength(much: f64) -> u16 {
    (much.clamp(0.0, 1.0) * 256.0).round() as u16
}

/// One row on another. `cover` says how much of each pixel, up to 256.
pub fn over(to: &mut [u8], from: &[u8], cover: &[u16], blend: Blend) {
    match blend {
        Blend::Normal => normal(to, from, cover),
        Blend::Add => add(to, from, cover),
        Blend::Screen => screen(to, from, cover),
        Blend::Multiply => multiply(to, from, cover),
        Blend::Overlay => overlay(to, from, cover),
    }
}

// Light covers nothing: a flare in a comp has no dark box around it.
wide! {
fn add(to: &mut [u8], from: &[u8], cover: &[u16]) {
    mixed(to, from, cover, false, |s, d, _, _| s + d)
}
}

wide! {
fn screen(to: &mut [u8], from: &[u8], cover: &[u16]) {
    mixed(to, from, cover, false, |s, d, _, _| s + d - part(s * d))
}
}

wide! {
fn multiply(to: &mut [u8], from: &[u8], cover: &[u16]) {
    mixed(to, from, cover, true, |s, d, a, b| part(s * d + s * (255 - b) + d * (255 - a)))
}
}

wide! {
fn overlay(to: &mut [u8], from: &[u8], cover: &[u16]) {
    mixed(to, from, cover, true, |s, d, a, b| {
        let both = if 2 * d <= b { 2 * s * d } else { a * b - 2 * (a - s) * (b - d) };
        part(both + s * (255 - b) + d * (255 - a))
    })
}
}

/// A 255th of it, rounded: exact for all that two bytes can be together.
#[inline(always)]
fn part(v: i32) -> i32 {
    ((v + 128) * 257) >> 16
}

wide! {
fn normal(to: &mut [u8], from: &[u8], cover: &[u16]) {
    for ((d, s), k) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0).zip(cover) {
        let k = u32::from(*k);
        let rest = 255 * 256 - u32::from(s[3]) * k;
        for i in 0..4 {
            // Together at most 255 times 255 times 256.
            let v = u32::from(s[i]) * k * 255 + u32::from(d[i]) * rest;
            d[i] = ((v + 255 * 128) / (255 * 256)).min(255) as u8;
        }
    }
}
}

/// `with` gets a colour of the upper and of the lower one, and how much is
/// there of each. `covers`: the upper one hides what is under it.
#[inline(always)]
fn mixed(
    to: &mut [u8],
    from: &[u8],
    cover: &[u16],
    covers: bool,
    with: impl Fn(i32, i32, i32, i32) -> i32,
) {
    // Four bytes as one number: so eight pixels go at once.
    for ((d, s), k) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0).zip(cover)
    {
        let (s, p, k) = (u32::from_le_bytes(*s), u32::from_le_bytes(*d), i32::from(*k));
        let top = |at: u32| ((s >> at & 255) as i32 * k + 128) >> 8;
        let (a, b) = (top(24), (p >> 24) as i32);
        let one = |at: u32| {
            let new = with(top(at), (p >> at & 255) as i32, a, b);
            (new.clamp(0, 255) as u32) << at
        };
        let all = if covers { (a + b - part(a * b)) as u32 } else { b as u32 };
        *d = (one(0) | one(8) | one(16) | all << 24).to_le_bytes();
    }
}

wide! {
/// A row becomes another one: `t` up to 256 says how much of it.
pub fn toward(a: &mut [u8], b: &[u8], t: &[u16]) {
    for ((a, b), t) in a.as_chunks_mut::<4>().0.iter_mut().zip(b.as_chunks::<4>().0).zip(t) {
        let t = u32::from(*t);
        for i in 0..4 {
            a[i] = ((u32::from(a[i]) * (256 - t) + u32::from(b[i]) * t + 128) >> 8) as u8;
        }
    }
}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(blend: Blend, s: [u8; 4], d: [u8; 4], much: u16) -> [u8; 4] {
        let mut to = d;
        over(&mut to, &s, &[much], blend);
        to
    }

    /// The textbook, with numbers from 0 to 1 and colours by themselves.
    fn textbook(blend: Blend, s: [u8; 4], d: [u8; 4], much: u16) -> [f64; 4] {
        let k = f64::from(much) / 256.0;
        let s = s.map(|v| f64::from(v) / 255.0 * k);
        let d = d.map(|v| f64::from(v) / 255.0);
        let (a, b) = (s[3], d[3]);
        let light = matches!(blend, Blend::Add | Blend::Screen);
        let all = if light { b } else { a + b - a * b };
        let one = |i: usize| {
            let (cs, cd) =
                (if a > 0.0 { s[i] / a } else { 0.0 }, if b > 0.0 { d[i] / b } else { 0.0 });
            let mix = match blend {
                Blend::Normal => cs,
                Blend::Add => return (s[i] + d[i]).min(1.0),
                Blend::Screen => cs + cd - cs * cd,
                Blend::Multiply => cs * cd,
                Blend::Overlay if cd <= 0.5 => 2.0 * cs * cd,
                Blend::Overlay => 1.0 - 2.0 * (1.0 - cs) * (1.0 - cd),
            };
            (1.0 - b) * s[i] + (1.0 - a) * d[i] + a * b * mix
        };
        [one(0), one(1), one(2), all].map(|v| v * 255.0)
    }

    #[test]
    fn it_mixes_as_the_textbook_says() {
        let mut dice = 7u32;
        let mut roll = || {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 24) as u8
        };
        for blend in [Blend::Normal, Blend::Add, Blend::Screen, Blend::Multiply, Blend::Overlay] {
            for n in 0..3_000 {
                let mut colour = |a: u8| {
                    let mut c = [0, 0, 0].map(|_| (u16::from(roll()) * u16::from(a) / 255) as u8);
                    c.sort_unstable();
                    [c[1], c[0], c[2], a]
                };
                let (a, b) = ([255, 200, 90, 0][n % 4], [255, 255, 128, 0][n / 4 % 4]);
                let (s, d) = (colour(a), colour(b));
                let much = [256, 256, 100, 31][n / 16 % 4];
                let (got, want) = (one(blend, s, d, much), textbook(blend, s, d, much));
                for (g, w) in got.iter().zip(want) {
                    let off = (f64::from(*g) - w).abs();
                    assert!(off <= 2.1, "{blend:?} {s:?} on {d:?} ({much}): {got:?}, not {want:?}");
                }
            }
        }
    }

    #[test]
    fn all_or_nothing_is_exact() {
        for v in 0..=255u8 {
            let (s, d) = ([v, 255 - v, 7, 255], [9, v, 200, 255]);
            assert_eq!(one(Blend::Normal, s, d, 256), s);
            assert_eq!(one(Blend::Normal, s, d, 0), d);
            assert_eq!(one(Blend::Normal, [0; 4], d, 256), d);
        }
        let mut to = [10, 20, 30, 255];
        toward(&mut to, &[250, 40, 30, 255], &[0]);
        assert_eq!(to, [10, 20, 30, 255]);
        toward(&mut to, &[250, 40, 30, 255], &[256]);
        assert_eq!(to, [250, 40, 30, 255]);
    }
}
