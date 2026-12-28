//! Blur, and what is made with it: glow and sharpening.
//!
//! A wide blur is not done point by point: the picture is halved a few times,
//! blurred a little there and stretched again. How wide it is comes out right
//! all the same, because every step's own softness is counted.

use super::pixel::{TWO, byte, colours, full, part};
use super::sheet::Sheet;
use super::stretch::{Stretch, stretched};
use crate::wide::wide;

/// The parts of a blur together.
const ONE: f64 = (1 << 16) as f64;

/// How often a picture of this size is halved before it is blurred so wide,
/// and how wide it still has to be blurred then.
pub fn steps(mut size: [u32; 2], wide: f64) -> (usize, f64) {
    let (mut steps, mut left) = (0, wide);
    // So many of the old pixels are one of the small ones now, each way.
    let mut times = 1.0;
    // The first time saves the most; after it, being exact counts more.
    while left > if steps == 0 { 1.9 } else { 2.4 } && size.iter().all(|n| *n >= 8) {
        size = size.map(|n| n.div_ceil(2));
        steps += 1;
        times *= 2.0;
        // Halving and stretching blur by themselves.
        let own = (1.0 - 1.0 / (times * times)) / 12.0 + 1.0 / 6.0;
        left = ((wide / times).powi(2) - own).max(0.0).sqrt();
    }
    (steps, left)
}

/// A picture out of focus. `wide` is one standard deviation, in pixels.
pub fn blurred(from: &Sheet, wide: f64) -> Sheet {
    let (steps, left) = steps(from.size, wide);
    let half = |s: Option<Sheet>, _| Some(halved(s.as_ref().unwrap_or(from)));
    match (0..steps).fold(None, half) {
        None => gauss(from, left),
        Some(s) => {
            let times = f64::from(1u32 << steps);
            let part = [0, 1].map(|i| f64::from(from.size[i]) / (times * f64::from(s.size[i])));
            stretched(&gauss(&s, left), [0.0, 0.0, part[0], part[1]], from.size)
        }
    }
}

/// Half the size: each pixel is four old ones.
fn halved(from: &Sheet) -> Sheet {
    let size = from.size.map(|n| n.div_ceil(2));
    let mut to = Sheet::raw(size, from.clear);
    let last = from.size[1] as usize - 1;
    to.each(|y, row| pairs(row, from.row(y * 2), from.row((y * 2 + 1).min(last))));
    to
}

wide! {
fn pairs(to: &mut [u8], a: &[u8], b: &[u8]) {
    let (two, one) = a.as_chunks::<8>();
    let whole = two.len() * 4;
    for ((to, a), b) in to.as_chunks_mut::<4>().0.iter_mut().zip(two).zip(b.as_chunks::<8>().0) {
        let (a, b) = (u64::from_le_bytes(*a), u64::from_le_bytes(*b));
        let (p, q, r, s) = (a as u32, (a >> 32) as u32, b as u32, (b >> 32) as u32);
        let even = (p & TWO) + (q & TWO) + (r & TWO) + (s & TWO) + 0x0002_0002;
        let odd = (p >> 8 & TWO) + (q >> 8 & TWO) + (r >> 8 & TWO) + (s >> 8 & TWO) + 0x0002_0002;
        *to = (even >> 2 & TWO | (odd >> 2 & TWO) << 8).to_le_bytes();
    }
    // The last one of an odd row stands alone.
    if !one.is_empty() {
        for (i, to) in to[whole..].iter_mut().enumerate() {
            *to = (u16::from(a[whole * 2 + i]) + u16::from(b[whole * 2 + i])).div_ceil(2) as u8;
        }
    }
}
}

/// Blurs point by point; for a few pixels.
fn gauss(from: &Sheet, wide: f64) -> Sheet {
    if wide < 0.05 {
        return from.clone();
    }
    let mut to = Sheet::raw(from.size, from.clear);
    let by = parts(wide);
    let (n, reach) = (from.size[0] as usize * 4, by.len() - 1);
    let last = from.size[1] as usize - 1;
    let many = reach * 2 + 1;
    // Each part is rounded down: half of them make up for it.
    let half = by.len() as u16 / 2;
    to.some(|first, out| {
        // Rows that are blurred across already, kept as long as they are needed.
        let mut rows = vec![(usize::MAX, vec![0u16; n]); many];
        let mut long = vec![0u8; n + reach * 8];
        let mut sum = vec![0u16; n];
        for (out, y) in out.chunks_exact_mut(n).zip(first..) {
            for row in y.saturating_sub(reach)..=(y + reach).min(last) {
                let (is, wide) = &mut rows[row % many];
                if *is != row {
                    *is = row;
                    with_ends(&mut long, from.row(row), reach);
                    wide.fill(half);
                    for (i, by) in by.iter().enumerate() {
                        across(wide, &long[(reach - i) * 4..], &long[(reach + i) * 4..], *by);
                    }
                }
            }
            sum.fill(half + 64);
            for (i, by) in by.iter().enumerate() {
                let [a, b] =
                    [y.saturating_sub(i), (y + i).min(last)].map(|row| &rows[row % many].1);
                down(&mut sum, a, b, *by);
            }
            done(out, &sum);
        }
    });
    to
}

/// How much of the pixel itself, and of the ones at each distance. The first
/// is counted twice when they are added up, so it is only half. All of them
/// in 65,536ths.
pub fn parts(wide: f64) -> Vec<u16> {
    let reach = (wide * 3.0).ceil().clamp(1.0, 9.0) as usize;
    // As much as a pixel gets that is one pixel wide, not a point.
    let own = (wide * wide - 1.0 / 12.0).max(0.01);
    let far = |i: usize| (-(i as f64).powi(2) / (2.0 * own)).exp();
    let all = far(0) + 2.0 * (1..=reach).map(far).sum::<f64>();
    let mut by: Vec<u16> = (0..=reach).map(|i| (far(i) / all * ONE).round() as u16).collect();
    // Together exactly one, or a plain colour would change.
    let others: u32 = by[1..].iter().map(|v| u32::from(*v)).sum();
    by[0] = (ONE as u32 / 2 - others) as u16;
    by
}

/// The row with its first and last pixel repeated.
pub fn with_ends(to: &mut [u8], row: &[u8], reach: usize) {
    let (n, side) = (row.len(), reach * 4);
    to[side..side + n].copy_from_slice(row);
    let (first, last) = (&row[..4], &row[n - 4..]);
    to[..side].as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.copy_from_slice(first));
    to[side + n..].as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.copy_from_slice(last));
}

/// The upper half of a product: sixteen of them at once.
#[inline(always)]
fn high(v: u16, by: u16) -> u16 {
    ((u32::from(v) * u32::from(by)) >> 16) as u16
}

wide! {
/// So much of the two at one distance, in 128ths.
fn across(sum: &mut [u16], a: &[u8], b: &[u8], by: u16) {
    for ((s, a), b) in sum.iter_mut().zip(a).zip(b) {
        *s += high((u16::from(*a) + u16::from(*b)) << 7, by);
    }
}
}

wide! {
fn down(sum: &mut [u16], a: &[u16], b: &[u16], by: u16) {
    for ((s, a), b) in sum.iter_mut().zip(a).zip(b) {
        *s += high(a + b, by);
    }
}
}

wide! {
fn done(to: &mut [u8], sum: &[u16]) {
    for (to, s) in to.iter_mut().zip(sum) {
        *to = (s >> 7) as u8;
    }
}
}

/// How wide each part of a shine is, in heights of the picture, and how
/// strong.
pub const SHINE: [(f64, f32); 4] =
    [(0.0068, 0.225), (0.0146, 0.25), (0.0313, 0.275), (0.067, 0.25)];

/// Bright places shine over what is around them. Everything is measured in
/// heights of the picture, so that it is the same in every size.
pub fn glow(s: &mut Sheet, much: f32) {
    let (size, high) = (s.size, f64::from(s.size[1]));
    // Nobody sees how fine a shine is: a quarter of the size will do.
    let small = halved(&halved(s));
    let soft = SHINE.map(|(wide, _)| blurred(&small, wide * high / 4.0));
    // Of one row, all of it together.
    let light = |y: usize, to: &mut [f32]| {
        to.fill(0.0);
        let parts = soft.iter().zip(SHINE);
        parts.for_each(|(s, (_, much))| gather(to, s.row(y), much / 255.0));
    };
    let part = [0, 1].map(|i| f64::from(s.size[i]) / (4.0 * f64::from(small.size[i])));
    // What is hardly brighter than the picture as a whole does not shine, or
    // a sunny day would be nothing but white.
    let from = (0.9 * bright(&small.bgra)).max(0.10);
    let long = small.size[0] as usize * 4;
    let shine = |with: &(dyn Fn(&mut [u8], &[f32]) + Sync)| {
        let mut to = Sheet::raw(small.size, small.clear);
        to.some(|first, rows| {
            let mut line = vec![0f32; long];
            for (row, y) in rows.chunks_exact_mut(long).zip(first..) {
                light(y, &mut line);
                with(row, &line);
            }
        });
        to
    };
    let on = shine(&|to, light| strong(to, light, from, 3.2 * much));
    // Where nothing is, all of the light is seen: a word gets a halo.
    let around = s.clear.then(|| shine(&|to, light| evenly(to, light, 2.2 * much)));
    let large = |s| Stretch::new(s, [0.0, 0.0, part[0], part[1]], size);
    let (on, around) = (large(&on), around.as_ref().map(large));
    // Each row of light only when it is needed: all of them are much to
    // write and to read again.
    let long = size[0] as usize * 4;
    s.some(|first, rows| {
        let (mut on, mut around) = (on.lines(), around.as_ref().map(Stretch::lines));
        let [mut line, mut other] = [(); 2].map(|()| vec![0u8; long]);
        for (row, y) in rows.chunks_exact_mut(long).zip(first..) {
            on(y, &mut line);
            if let Some(around) = &mut around {
                around(y, &mut other);
                outside(&mut line, &other, row);
            }
            lit(row, &line, 0.35 * much);
        }
    });
}

wide! {
fn evenly(to: &mut [u8], light: &[f32], much: f32) {
    for (to, l) in to.iter_mut().zip(light) {
        *to = (l * much * 255.0 + 0.5).min(255.0) as u8;
    }
}
}

wide! {
/// Where the picture has holes, the other light.
fn outside(on: &mut [u8], around: &[u8], picture: &[u8]) {
    let sides = around.as_chunks::<4>().0.iter().zip(picture.as_chunks::<4>().0);
    for (on, (around, p)) in on.as_chunks_mut::<4>().0.iter_mut().zip(sides) {
        let a = u32::from(p[3]);
        let (v, w) = (u32::from_le_bytes(*on), u32::from_le_bytes(*around));
        let two = |v: u32, w: u32| part(v, a) + part(w, 255 - a);
        *on = (full(two(v, w)) | full(two(v >> 8, w >> 8)) << 8).to_le_bytes();
    }
}
}

wide! {
fn gather(to: &mut [f32], from: &[u8], much: f32) {
    for (to, from) in to.iter_mut().zip(from) {
        *to += f32::from(*from) * much;
    }
}
}

wide! {
fn strong(to: &mut [u8], light: &[f32], from: f32, much: f32) {
    for (to, l) in to.iter_mut().zip(light) {
        *to = ((l - from).max(0.0) * l * much * 255.0 + 0.5).min(255.0) as u8;
    }
}
}

/// How bright a picture is, from 0 to 1, where it is not empty.
fn bright(bgra: &[u8]) -> f32 {
    let mut sum = [0u64; 4];
    // Two in one number: 256 of them have room in it.
    for some in bgra.chunks(1024) {
        let [even, odd] = together(some);
        let parts = [even & 0xffff, odd & 0xffff, even >> 16, odd >> 16];
        sum.iter_mut().zip(parts).for_each(|(s, v)| *s += u64::from(v));
    }
    let [b, g, r, all] = sum.map(|v| v as f64);
    ((b * 0.11 + g * 0.59 + r * 0.3) / all.max(1.0)) as f32
}

wide! {
fn together(bgra: &[u8]) -> [u32; 2] {
    let (mut even, mut odd) = (0, 0);
    for p in bgra.as_chunks::<4>().0 {
        let v = u32::from_le_bytes(*p);
        even += v & TWO;
        odd += v >> 8 & TWO;
    }
    [even, odd]
}
}

wide! {
/// The shine is added; `soft` keeps the brightest places from burning out.
fn lit(row: &mut [u8], shine: &[u8], soft: f32) {
    for (p, s) in row.as_chunks_mut::<4>().0.iter_mut().zip(shine.as_chunks::<4>().0) {
        let (p4, s) = (u32::from_le_bytes(*p), u32::from_le_bytes(*s));
        let one = |at: u32| {
            let v = (byte(p4 >> at) + byte(s >> at)) * (1.0 / 255.0);
            // 1 − e^−x, close enough for all that can come.
            let x = v * 1.25;
            let e = 1.0 + x * (1.0 + x * (0.5 + x * (1.0 / 6.0 + x / 24.0)));
            let v = v + (1.0 - 1.0 / e - v) * soft;
            (v * 255.0).min(255.0)
        };
        *p = colours(one(0), one(8), one(16), p4);
    }
}
}

/// Edges come out clearer.
pub fn sharpen(s: &mut Sheet, much: f32) {
    let soft = blurred(s, f64::from(s.size[1]) * 0.0018);
    s.each(|y, row| clearer(row, soft.row(y), much * 1.8));
}

wide! {
fn clearer(row: &mut [u8], soft: &[u8], much: f32) {
    for (p, s) in row.as_chunks_mut::<4>().0.iter_mut().zip(soft.as_chunks::<4>().0) {
        let (p4, s) = (u32::from_le_bytes(*p), u32::from_le_bytes(*s));
        let a = byte(p4 >> 24);
        let one = |at: u32| {
            let c = byte(p4 >> at);
            (c + (c - byte(s >> at)) * much).max(0.0).min(c.max(a))
        };
        *p = colours(one(0), one(8), one(16), p4);
    }
}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far the light of a point has spread, each way.
    fn spread(s: &Sheet) -> [f64; 2] {
        let w = s.size[0] as usize;
        let mut all = [0.0; 5];
        for (i, p) in s.bgra.as_chunks::<4>().0.iter().enumerate() {
            let (x, y, v) = ((i % w) as f64, (i / w) as f64, f64::from(p[1]));
            for (a, n) in all.iter_mut().zip([v, v * x, v * y, v * x * x, v * y * y]) {
                *a += n;
            }
        }
        let [n, x, y, xx, yy] = all;
        [xx / n - (x / n).powi(2), yy / n - (y / n).powi(2)].map(f64::sqrt)
    }

    /// A square of light in the middle of the dark.
    fn square(size: [u32; 2], side: usize) -> Sheet {
        let mut s = Sheet::new(size, Some([0; 3]));
        let [w, h] = size.map(|n| n as usize);
        for y in (h - side) / 2..(h + side) / 2 {
            for x in (w - side) / 2..(w + side) / 2 {
                s.bgra[(y * w + x) * 4..][..3].fill(255);
            }
        }
        s
    }

    #[test]
    fn a_blur_is_as_wide_as_asked() {
        for size in [[400, 300], [401, 303]] {
            let from = square(size, 40);
            let own = spread(&from)[0];
            for wide in [0.7, 1.5, 2.3, 2.6, 4.0, 7.0, 12.0, 20.0] {
                let got = spread(&blurred(&from, wide));
                let want = (own * own + wide * wide).sqrt();
                for got in got {
                    // (Its faintest light is lost: less than one step.)
                    assert!(
                        (got - want).abs() < 0.035 * want,
                        "{size:?} {wide}: {got}, not {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_plain_colour_stays() {
        for size in [[64, 48], [7, 5], [1, 1], [33, 1]] {
            let from = Sheet::new(size, Some([200, 100, 3]));
            for wide in [0.3, 1.0, 5.0, 40.0] {
                assert_eq!(blurred(&from, wide).bgra, from.bgra, "{size:?} {wide}");
            }
        }
    }

    /// A slow blur has no place where it jumps.
    #[test]
    fn it_grows_evenly() {
        let from = square([320, 180], 30);
        let mut last = blurred(&from, 1.0);
        for i in 1..80 {
            let now = blurred(&from, 1.0 + f64::from(i) * 0.1);
            let most = now.bgra.iter().zip(&last.bgra).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(most <= 12, "step {i}: {most}");
            last = now;
        }
    }

    #[test]
    fn only_bright_places_shine() {
        let mut dark = Sheet::new([160, 90], Some([20, 18, 22]));
        let before = dark.bgra.clone();
        glow(&mut dark, 1.0);
        let most = dark.bgra.iter().zip(&before).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 2, "{most}");
        let mut s = square([160, 90], 20);
        glow(&mut s, 0.6);
        let at = |x: usize, y: usize| s.bgra[(y * 160 + x) * 4];
        assert!(at(80, 45) > 200, "stays bright: {}", at(80, 45));
        assert!(at(80, 32) > 8 && at(80, 32) > at(80, 20), "{} {}", at(80, 32), at(80, 20));
        assert_eq!(at(2, 2), 0);
    }

    #[test]
    fn sharp_edges_get_sharper() {
        let mut s = blurred(&square([100, 100], 40), 3.0);
        let slope = |s: &Sheet| {
            (0..99)
                .map(|x| s.bgra[(50 * 100 + x + 1) * 4].abs_diff(s.bgra[(50 * 100 + x) * 4]))
                .max()
        };
        let before = slope(&s);
        // (As if it were a large picture.)
        let soft = blurred(&s, 2.0);
        for (y, row) in s.rows().enumerate() {
            clearer(row, soft.row(y), 1.0);
        }
        assert!(slope(&s) > before);
        let mut plain = Sheet::new([90, 700], Some([9, 99, 199]));
        let same = plain.bgra.clone();
        sharpen(&mut plain, 1.0);
        assert_eq!(plain.bgra, same);
    }
}
