//! Pictures as encoders take them: all of the brightness, then the two
//! colours side by side at half the size. In the range of BT.709 that every
//! player expects: 16 is black, 235 is white.

use std::sync::Arc;

use crate::draw::Sheet;
use crate::draw::card::Flat;
use crate::wide::wide;
use crate::{pool, team};

/// Parts of 65,536.
const ONE: f64 = 65_536.0;
const RED: f64 = 0.2126;
const BLUE: f64 = 0.0722;
const GREEN: f64 = 1.0 - RED - BLUE;
/// From 0..255 to 16..235 and, for the colours, to 16..240.
const LIGHT: f64 = 219.0 / 255.0 * ONE;
const COLOUR: f64 = 224.0 / 255.0 * ONE;

/// How much of blue, green and red is in the brightness.
const Y: [i32; 3] = [round(BLUE * LIGHT), round(GREEN * LIGHT), round(RED * LIGHT)];
/// The same for the blue and for the red difference.
const U: [i32; 3] = [
    round(0.5 * COLOUR),
    -round(GREEN / (1.0 - BLUE) * 0.5 * COLOUR),
    -round(RED / (1.0 - BLUE) * 0.5 * COLOUR),
];
const V: [i32; 3] = [
    -round(BLUE / (1.0 - RED) * 0.5 * COLOUR),
    -round(GREEN / (1.0 - RED) * 0.5 * COLOUR),
    round(0.5 * COLOUR),
];

const fn round(v: f64) -> i32 {
    (v + 0.5) as i32
}

/// One picture. Its memory is used again for the next one.
#[derive(Debug, PartialEq)]
pub struct Nv12 {
    /// Even, and never less than what it was made of.
    pub size: [u32; 2],
    pub all: Vec<u8>,
}

/// One on its way to an encoder.
#[derive(Clone)]
pub enum Ready {
    Here(Arc<Nv12>),
    /// Still in the memory of the graphics card that drew it: where the
    /// encoder sits as well it need not come here.
    There(Arc<Flat>),
}

impl Ready {
    /// In the PC's memory.
    pub fn here(&self) -> Result<Arc<Nv12>, String> {
        match self {
            Ready::Here(p) => Ok(p.clone()),
            Ready::There(p) => {
                let all = p.fetch().map_err(|e| format!("The graphics card failed: {e}"))?;
                Ok(Arc::new(Nv12 { size: p.size(), all }))
            }
        }
    }
}

impl Drop for Nv12 {
    fn drop(&mut self) {
        pool::give(std::mem::take(&mut self.all));
    }
}

impl Nv12 {
    /// `whole` is the size it gets: where the sheet ends, its last pixels go
    /// on. Encoders have a least size, films may be smaller.
    pub fn of(sheet: &Sheet, whole: [u32; 2]) -> Self {
        let size = [0, 1].map(|i| whole[i].max(sheet.size[i]).next_multiple_of(2));
        let [w, h] = size.map(|n| n as usize);
        let mut all = pool::take(w * h * 3 / 2);
        let (light, colours) = all.split_at_mut(w * h);
        // Two rows of the one belong to one of the other.
        let share = team::share(h / 2, w * h * 4);
        let parts = light.chunks_mut(w * 2 * share).zip(colours.chunks_mut(w * share));
        team::each(parts.enumerate(), |(i, (light, colours))| {
            some(sheet, i * share, w, light, colours);
        });
        Self { size, all }
    }
}

/// Some rows of the brightness, and of the colours: from this one of them on.
fn some(sheet: &Sheet, first: usize, w: usize, light: &mut [u8], colours: &mut [u8]) {
    let [n, rows] = sheet.size.map(|n| n as usize);
    // For the last column of an odd width, and beyond the edge.
    let mut wide = [Vec::new(), Vec::new()];
    let mut sums = vec![0u32; w * 2];
    let both = light.chunks_exact_mut(w * 2).zip(colours.chunks_exact_mut(w));
    for ((light, colours), i) in both.zip(first..) {
        let [a, b] = [i * 2, i * 2 + 1].map(|y| sheet.row(y.min(rows - 1)));
        let (a, b) = if n == w {
            (a, b)
        } else {
            for (wide, row) in wide.iter_mut().zip([a, b]) {
                wide.clear();
                wide.extend_from_slice(row);
                let last: [u8; 4] = std::array::from_fn(|k| row[(n - 1) * 4 + k]);
                wide.extend((n..w).flat_map(|_| last));
            }
            (&*wide[0], &*wide[1])
        };
        let (up, down) = light.split_at_mut(w);
        brightness(up, a);
        brightness(down, b);
        colour(colours, a, b, &mut sums);
    }
}

wide! {
fn brightness(to: &mut [u8], from: &[u8]) {
    const HALF: i32 = 16 * 65_536 + 32_768;
    for (to, p) in to.iter_mut().zip(from.as_chunks::<4>().0) {
        let p = u32::from_le_bytes(*p);
        let [b, g, r] = [p & 255, p >> 8 & 255, p >> 16 & 255].map(|v| v as i32);
        *to = ((Y[0] * b + Y[1] * g + Y[2] * r + HALF) >> 16) as u8;
    }
}
}

wide! {
/// The mean of four pixels each.
fn colour(to: &mut [u8], a: &[u8], b: &[u8], sums: &mut [u32]) {
    const TWO: u32 = 0x00ff_00ff;
    const HALF: i32 = 128 * 4 * 65_536 + 2 * 65_536;
    let n = to.len();
    let (sides, middle) = sums.split_at_mut(n);
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    for (((side, middle), a), b) in sides.iter_mut().zip(middle.iter_mut()).zip(a).zip(b) {
        let (a, b) = (u32::from_le_bytes(*a), u32::from_le_bytes(*b));
        // Blue and red beside each other in one number.
        *side = (a & TWO) + (b & TWO);
        *middle = (a >> 8 & 255) + (b >> 8 & 255);
    }
    let (sides, middle) = (sides.as_chunks::<2>().0, middle.as_chunks::<2>().0);
    for ((to, side), middle) in to.as_chunks_mut::<2>().0.iter_mut().zip(sides).zip(middle) {
        let side = side[0] + side[1];
        let (b, r, g) = ((side & 0xffff) as i32, (side >> 16) as i32, (middle[0] + middle[1]) as i32);
        to[0] = ((U[0] * b + U[1] * g + U[2] * r + HALF) >> 18) as u8;
        to[1] = ((V[0] * b + V[1] * g + V[2] * r + HALF) >> 18) as u8;
    }
}
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use crate::picture::{Colours, Matrix, Picture, Pixels};

    const HD: Colours = Colours { matrix: Matrix::Bt709, full: false };

    fn sheet(size: [u32; 2], of: impl Fn(u32, u32) -> [u8; 3]) -> Sheet {
        let mut s = Sheet::raw(size, false);
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [r, g, b] = of(i as u32 % size[0], i as u32 / size[0]);
            *p = [b, g, r, 255];
        }
        s
    }

    #[test]
    fn colours_come_back_as_they_were() {
        // Squares of one colour, so that halving the colours changes nothing.
        let of = |x: u32, y: u32| {
            let n = (x / 4 + y / 4 * 16) * 7 % 4_096;
            [n & 15, n >> 4 & 15, n >> 8 & 15].map(|v| (v * 17) as u8)
        };
        let s = sheet([64, 64], of);
        let n = Nv12::of(&s, [0, 0]);
        assert_eq!((n.size, n.all.len()), ([64, 64], 64 * 96));
        let (y, uv) = n.all.split_at(64 * 64);
        let (y, uv) = (Cow::Borrowed(y), Cow::Borrowed(uv));
        let pixels = Pixels::Yuv { y, uv, stride: 64, colours: HD };
        let back = Picture { size: [64, 64], pixels, turn: 0, flip: false }.small([64, 64]);
        for (i, (a, b)) in s.bgra.iter().zip(&back.bgra).enumerate() {
            // Inside a square, where no other colour is near.
            let (x, y) = (i / 4 % 64 % 4, i / 256 % 4);
            if (1..3).contains(&x) && (1..3).contains(&y) {
                assert!(a.abs_diff(*b) <= 2, "{i}: {a} became {b}");
            }
        }
    }

    #[test]
    fn black_and_white_are_what_players_expect() {
        for (rgb, want) in [
            ([0, 0, 0], [16, 128, 128]),
            ([255, 255, 255], [235, 128, 128]),
            // Red, green and blue as BT.709 says.
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
        ] {
            let n = Nv12::of(&sheet([4, 4], |_, _| rgb), [0, 0]);
            assert_eq!([n.all[0], n.all[16], n.all[17]], want, "{rgb:?}");
        }
    }

    #[test]
    fn beyond_its_edge_the_last_pixels_go_on() {
        let s = sheet([5, 3], |x, y| [(x * 40) as u8, (y * 100) as u8, 9]);
        let n = Nv12::of(&s, [10, 8]);
        assert_eq!(n.size, [10, 8]);
        let y = |x: usize, y: usize| n.all[y * 10 + x];
        for (x, inside) in [(5, 4), (9, 4), (4, 4)] {
            assert_eq!(y(x, 1), y(inside, 1));
        }
        assert_eq!((y(2, 3), y(2, 7)), (y(2, 2), y(2, 2)));
        assert_ne!(y(0, 0), y(4, 2));
        assert_eq!(Nv12::of(&s, [0, 0]).size, [6, 4], "never odd");
    }
}
