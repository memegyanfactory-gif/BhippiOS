//! A picture laid at its place: moved, made larger or smaller, turned, cut.

use bhippi_video::seen::{Blend, Spot, same_shape};

use super::sheet::{Sheet, over, strength};
use crate::wide::wide;

/// Where a picture lies, in pixels of the sheet it is drawn on.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The middle, and from there to the right edge and to the lower one,
    /// before anything is cut off.
    pub mid: [f64; 2],
    pub half: [f64; 2],
    /// What of the picture is seen: left, top, right, bottom, from 0 to 1.
    pub part: [f64; 4],
    /// Cut off left, right, at the top, at the bottom, in parts of what is
    /// seen.
    pub cut: [f64; 4],
    /// To the right, in radians.
    pub turn: f64,
}

/// All of a picture: left, top, right, bottom.
pub const ALL: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

impl Place {
    /// `picture` and `video` only by their shape; `to` in pixels.
    pub fn new(spot: &Spot, picture: [u32; 2], video: [u32; 2], to: [u32; 2]) -> Self {
        let shape = |s: [u32; 2]| f64::from(s[0].max(1)) / f64::from(s[1].max(1));
        let to = to.map(f64::from);
        // The picture is so many times as wide, for its height, as the video.
        let wide = if same_shape(picture, video) { 1.0 } else { shape(picture) / shape(video) };
        let (mut half, mut part) = ([to[0] / 2.0, to[1] / 2.0], ALL);
        if spot.whole {
            half[usize::from(wide > 1.0)] *= if wide > 1.0 { 1.0 / wide } else { wide };
        } else {
            let (side, seen) = if wide > 1.0 { (0, 1.0 / wide) } else { (1, wide) };
            let mid = spot.focus[side].clamp(seen / 2.0, 1.0 - seen / 2.0);
            (part[side], part[side + 2]) = (mid - seen / 2.0, mid + seen / 2.0);
        }
        Self {
            mid: [to[0] * (0.5 + spot.x), to[1] * (0.5 + spot.y)],
            half: half.map(|h| h * spot.scale),
            part,
            cut: spot.crop,
            turn: if spot.is_straight() { 0.0 } else { spot.turn.to_radians() },
        }
    }

    /// How large all of the picture would be here.
    pub fn whole(&self) -> [f64; 2] {
        [0, 1].map(|i| 2.0 * self.half[i] / (self.part[i + 2] - self.part[i]).max(1e-9))
    }

    /// It lies exactly on the sheet, edge on edge.
    pub fn covers(&self, to: [u32; 2]) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
        self.turn == 0.0
            && self.cut == [0.0; 4]
            && (0..2).all(|i| {
                let to = f64::from(to[i]) / 2.0;
                near(self.mid[i], to) && near(self.half[i], to)
            })
    }

    /// From where to where it goes, after cutting: before it is turned.
    fn edges(&self, side: usize) -> [f64; 2] {
        let (from, long) = (self.mid[side] - self.half[side], self.half[side] * 2.0);
        [from + long * self.cut[side * 2], from + long * (1.0 - self.cut[side * 2 + 1])]
    }
}

/// A size close above the one that is needed, by halves: then every picture
/// of a slow zoom is made from the same one, and nothing trembles.
pub fn halved(size: [u32; 2], need: [f64; 2]) -> [u32; 2] {
    let mut size = size.map(|n| n.max(1));
    while (0..2).all(|i| f64::from(size[i]) >= need[i] * 2.0 && size[i] >= 4) {
        size = size.map(|n| n.div_ceil(2));
    }
    size
}

/// Draws `from` at its place.
pub fn lay(to: &mut Sheet, from: &Sheet, at: &Place, much: f64, blend: Blend) {
    if strength(much) == 0 || at.half.iter().any(|h| *h <= 0.0) {
        return;
    }
    if at.turn == 0.0 {
        straight(to, from, at, much, blend);
    } else {
        turned(to, from, at, much, blend);
    }
}

/// At most so many old pixels for a new one, in each direction.
const TAPS: usize = 6;

/// One new pixel: how much of it is covered, where its old ones begin, and
/// how much it takes of each. Together that is `ONE`.
struct Take {
    cover: f64,
    first: usize,
    by: [i32; TAPS],
}
const ONE: i32 = 1 << 14;

/// `n` new pixels from `at` on; `old` are there to take from.
fn takes(place: &Place, side: usize, at: usize, n: usize, old: usize) -> Vec<Take> {
    let edges = place.edges(side);
    let from = place.mid[side] - place.half[side];
    let (a, b) = (place.part[side], place.part[side + 2]);
    let step = (b - a) * old as f64 / (2.0 * place.half[side]);
    // Larger: between two of them. Smaller: all that it covers, softly.
    let reach = step.clamp(1.0, (TAPS - 1) as f64 / 2.0);
    let one = |i: usize| {
        let i = i as f64;
        let cover = ((i + 1.0).min(edges[1]) - i.max(edges[0])).clamp(0.0, 1.0);
        let mid = (a * old as f64 + (i + 0.5 - from) * step).clamp(0.5, old as f64 - 0.5);
        let first = (mid - reach - 0.5).ceil().max(0.0) as usize;
        let far = |k: usize| ((first + k) as f64 + 0.5 - mid).abs();
        let part = |k: usize| if first + k < old { (1.0 - far(k) / reach).max(0.0) } else { 0.0 };
        let all: f64 = (0..TAPS).map(part).sum::<f64>().max(1e-9);
        let (mut by, mut sum, mut said) = ([0; TAPS], 0.0, 0);
        for (k, by) in by.iter_mut().enumerate() {
            sum += part(k);
            let now = (sum / all * f64::from(ONE)).round() as i32;
            (*by, said) = (now - said, now);
        }
        Take { cover, first, by }
    };
    (at..at + n).map(one).collect()
}

fn straight(to: &mut Sheet, from: &Sheet, at: &Place, much: f64, blend: Blend) {
    let old = from.size.map(|n| n as usize);
    let new = to.size.map(|n| n as usize);
    let range = |side: usize| {
        let [a, b] = at.edges(side);
        let a = a.floor().clamp(0.0, new[side] as f64) as usize;
        (a, (b.ceil().clamp(0.0, new[side] as f64) as usize).saturating_sub(a))
    };
    let ((left, w), (top, h)) = (range(0), range(1));
    if w == 0 || h == 0 {
        return;
    }
    let (xs, ys) = (takes(at, 0, left, w, old[0]), takes(at, 1, top, h, old[1]));
    let mut lines = Lines::new(from, &xs);
    let mut line = vec![0u8; w * 4];
    let mut cover = vec![0u16; w];
    for (y, take) in ys.iter().enumerate() {
        if take.cover <= 0.0 {
            continue;
        }
        lines.draw(take, &mut line);
        for (c, x) in cover.iter_mut().zip(&xs) {
            *c = strength(x.cover * take.cover * much);
        }
        let row = ((top + y) * new[0] + left) * 4;
        over(&mut to.bgra[row..row + w * 4], &line, &cover, blend);
    }
}

/// This part of a picture (left, top, right, bottom, from 0 to 1) at another
/// size. Beyond its edges it goes on as its last pixels are.
pub fn stretched(from: &Sheet, part: [f64; 4], size: [u32; 2]) -> Sheet {
    let mut to = Sheet::new(size, None);
    to.clear = from.clear;
    let half = to.size.map(|n| f64::from(n) / 2.0);
    let at = Place { mid: half, half, part, cut: [0.0; 4], turn: 0.0 };
    let all = |side: usize| takes(&at, side, 0, to.size[side] as usize, from.size[side] as usize);
    let (xs, ys) = (all(0), all(1));
    let mut lines = Lines::new(from, &xs);
    for (take, out) in ys.iter().zip(to.rows()) {
        lines.draw(take, out);
    }
    to
}

/// Makes the new rows out of the old ones.
struct Lines<'a> {
    from: &'a Sheet,
    xs: &'a [Take],
    /// Old rows at their new width, as long as they are needed.
    rows: Vec<(usize, Vec<i16>)>,
    sum: Vec<i32>,
}

impl<'a> Lines<'a> {
    fn new(from: &'a Sheet, xs: &'a [Take]) -> Self {
        let n = xs.len() * 4;
        Self { from, xs, rows: vec![(usize::MAX, vec![0; n]); TAPS], sum: vec![0; n] }
    }

    fn draw(&mut self, y: &Take, line: &mut [u8]) {
        self.sum.fill(1 << 19);
        for (k, by) in y.by.iter().enumerate().filter(|(_, by)| **by != 0) {
            let row = y.first + k;
            let slot = &mut self.rows[row % TAPS];
            if slot.0 != row {
                across(self.from.row(row), self.xs, &mut slot.1);
                slot.0 = row;
            }
            add(&mut self.sum, &slot.1, *by);
        }
        done(line, &self.sum);
    }
}

wide! {
/// One old row at its new width, in 64ths.
fn across(from: &[u8], xs: &[Take], out: &mut [i16]) {
    let from = from.as_chunks::<4>().0;
    for (out, x) in out.as_chunks_mut::<4>().0.iter_mut().zip(xs) {
        let mut sum = [128i32; 4];
        for (p, by) in from[x.first..].iter().zip(&x.by) {
            for i in 0..4 {
                sum[i] += i32::from(p[i]) * by;
            }
        }
        *out = sum.map(|v| (v >> 8) as i16);
    }
}
}

wide! {
fn add(sum: &mut [i32], row: &[i16], by: i32) {
    for (s, v) in sum.iter_mut().zip(row) {
        *s += i32::from(*v) * by;
    }
}
}

wide! {
fn done(line: &mut [u8], sum: &[i32]) {
    for (to, s) in line.iter_mut().zip(sum) {
        *to = (s >> 20).clamp(0, 255) as u8;
    }
}
}

/// Turned: every new pixel looks where it comes from.
fn turned(to: &mut Sheet, from: &Sheet, at: &Place, much: f64, blend: Blend) {
    let step = [0, 1]
        .map(|i| (at.part[i + 2] - at.part[i]) * f64::from(from.size[i]) / (2.0 * at.half[i]));
    if step[0].max(step[1]) > 1.25 {
        // First to the size it will have, so that nothing is skipped.
        let size = at.whole().map(|n| (n.round() as u32).max(1));
        let mut small = Sheet::new(size, None);
        let half = size.map(|n| f64::from(n) / 2.0);
        let all = Place { mid: half, half, part: ALL, cut: [0.0; 4], turn: 0.0 };
        straight(&mut small, from, &all, 1.0, Blend::Normal);
        return turned(to, &small, at, much, blend);
    }
    let new = to.size.map(|n| n as usize);
    let (s, c) = at.turn.sin_cos();
    // Measured from the middle it turns around.
    let edges = [0, 1].map(|i| at.edges(i).map(|e| e - at.mid[i]));
    let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, k)| {
        let (x, y) = (edges[0][i], edges[1][k]);
        [at.mid[0] + x * c - y * s, at.mid[1] + x * s + y * c]
    });
    let range = |side: usize| {
        let all = corners.map(|p| p[side]);
        let low = all.iter().copied().fold(f64::MAX, f64::min) - 1.0;
        let high = all.iter().copied().fold(f64::MIN, f64::max) + 1.0;
        [low, high].map(|v| v.clamp(0.0, new[side] as f64) as usize)
    };
    let ([left, right], [top, bottom]) = (range(0), range(1));
    if right <= left {
        return;
    }
    let mut line = vec![0u8; (right - left) * 4];
    let mut cover = vec![0u16; right - left];
    for y in top..bottom {
        let dy = y as f64 + 0.5 - at.mid[1];
        // Turned back, the first pixel of this row lies here, and each next
        // one a step of (c, −s) further.
        let dx = left as f64 + 0.5 - at.mid[0];
        let first = [dx * c + dy * s, dy * c - dx * s];
        let way = [c, -s];
        let span = |out: f64| {
            // Where the row is inside of both pairs of edges.
            let (mut a, mut b) = (0.0f64, (right - left) as f64);
            for i in 0..2 {
                let [low, high] = [edges[i][0] - out - first[i], edges[i][1] + out - first[i]];
                if way[i].abs() < 1e-9 {
                    if low > 0.0 || high < 0.0 {
                        b = a;
                    }
                } else {
                    let (p, q) = (low / way[i], high / way[i]);
                    (a, b) = (a.max(p.min(q)), b.min(p.max(q)));
                }
            }
            let a = (a.ceil() as usize).min(right - left);
            a..(b.floor().max(-1.0) as isize + 1).max(a as isize).min((right - left) as isize)
                as usize
        };
        let some = span(0.5);
        if some.is_empty() {
            continue;
        }
        // Inside all of a pixel counts, at the edge a part of it.
        let full = span(-0.5);
        let inside = |x: usize, i: usize| {
            let q = first[i] + way[i] * x as f64;
            ((q - edges[i][0]).min(edges[i][1] - q) + 0.5).clamp(0.0, 1.0)
        };
        for x in some.clone() {
            cover[x] = if full.contains(&x) {
                strength(much)
            } else {
                strength(inside(x, 0) * inside(x, 1) * much)
            };
        }
        let old = [0, 1].map(|i| {
            let mid = (at.part[i] + at.part[i + 2]) / 2.0 * f64::from(from.size[i]) - 0.5;
            let q = first[i] + way[i] * some.start as f64;
            (mid + q * step[i], way[i] * step[i])
        });
        let line = &mut line[some.start * 4..some.end * 4];
        pick(line, from, old);
        let row = (y * new[0] + left + some.start) * 4;
        over(&mut to.bgra[row..row + line.len()], line, &cover[some], blend);
    }
}

/// Fills a row with what lies along a line through `from`: where it begins
/// and how far each pixel is from the last, across and down.
fn pick(line: &mut [u8], from: &Sheet, [(x, dx), (y, dy)]: [(f64, f64); 2]) {
    // Counted in parts of a pixel, 65536 to one.
    let fine = |v: f64| (v * 65536.0).round() as i64;
    let (mut x, mut y, dx, dy) = (fine(x), fine(y), fine(dx), fine(dy));
    let [w, h] = from.size.map(|n| n as usize);
    let (right, bottom) = (((w - 1) as i64) << 16, ((h - 1) as i64) << 16);
    let pixels = from.bgra.as_chunks::<4>().0;
    let p = |i: usize| u32::from_le_bytes(pixels[i]);
    for to in line.as_chunks_mut::<4>().0 {
        let (cx, cy) = (x.clamp(0, right), y.clamp(0, bottom));
        let (l, t) = ((cx >> 16) as usize, (cy >> 16) as usize);
        let (fx, fy) = ((cx >> 8 & 255) as u32, (cy >> 8 & 255) as u32);
        let r = usize::from(l + 1 < w);
        let b = if t + 1 < h { w } else { 0 };
        let i = t * w + l;
        let up = halfway(p(i), p(i + r), fx);
        let down = halfway(p(i + b), p(i + b + r), fx);
        *to = halfway(up, down, fy).to_le_bytes();
        x += dx;
        y += dy;
    }
}

/// Four bytes at once from one to the other, `t` up to 256.
#[inline(always)]
fn halfway(a: u32, b: u32, t: u32) -> u32 {
    const TWO: u32 = 0x00ff_00ff;
    let mix = |a: u32, b: u32| ((a * (256 - t) + b * t + 0x0080_0080) >> 8) & TWO;
    mix(a & TWO, b & TWO) | mix(a >> 8 & TWO, b >> 8 & TWO) << 8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot() -> Spot {
        Spot {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            turn: 0.0,
            crop: [0.0; 4],
            focus: [0.5; 2],
            whole: false,
        }
    }

    /// Every pixel says where it lies: blue across, green down.
    fn chart(size: [u32; 2]) -> Sheet {
        let mut s = Sheet::new(size, Some([0, 0, 0]));
        let w = size[0] as usize;
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let part = |n: usize, of: u32| ((n as f64 + 0.5) / f64::from(of) * 255.0) as u8;
            *p = [part(i % w, size[0]), part(i / w, size[1]), 200, 255];
        }
        s
    }

    fn drawn(from: &Sheet, spot: &Spot, video: [u32; 2]) -> Sheet {
        let mut to = Sheet::new(video, Some([0, 0, 0]));
        lay(&mut to, from, &Place::new(spot, from.size, video, video), 1.0, Blend::Normal);
        to
    }

    fn at(s: &Sheet, x: u32, y: u32) -> [u8; 4] {
        let i = (y * s.size[0] + x) as usize;
        s.bgra.as_chunks::<4>().0[i]
    }

    fn close(a: [u8; 4], b: [u8; 4], off: u8) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= off)
    }

    #[test]
    fn as_it_is_nothing_changes() {
        let c = chart([64, 36]);
        assert_eq!(drawn(&c, &spot(), [64, 36]), c);
        assert!(Place::new(&spot(), [64, 36], [64, 36], [64, 36]).covers([64, 36]));
        // A whole pixel to the side is a whole pixel to the side.
        let moved = drawn(&c, &Spot { x: 3.0 / 64.0, y: -2.0 / 36.0, ..spot() }, [64, 36]);
        for (x, y) in [(3, 0), (40, 20), (63, 33)] {
            assert_eq!(at(&moved, x, y), at(&c, x - 3, y + 2));
        }
        assert_eq!((at(&moved, 2, 5), at(&moved, 10, 34)), ([0, 0, 0, 255], [0, 0, 0, 255]));
    }

    #[test]
    fn half_as_large_in_the_middle() {
        let c = chart([64, 36]);
        let s = drawn(&c, &Spot { scale: 0.5, ..spot() }, [64, 36]);
        assert_eq!((at(&s, 15, 18), at(&s, 48, 18)), ([0, 0, 0, 255], [0, 0, 0, 255]));
        assert!(close(at(&s, 16, 9), [5, 9, 200, 255], 4), "{:?}", at(&s, 16, 9));
        assert!(close(at(&s, 32, 18), [131, 134, 200, 255], 4), "{:?}", at(&s, 32, 18));
        // Between two pixels the edge is half there.
        let s = drawn(&c, &Spot { scale: 0.5, x: 0.5 / 64.0, ..spot() }, [64, 36]);
        assert_eq!((at(&s, 16, 18)[2], at(&s, 17, 18)[2], at(&s, 48, 18)[2]), (100, 200, 100));
    }

    #[test]
    fn another_shape_fills_or_is_seen_as_a_whole() {
        // Twice as wide as high, into a square: the middle half is seen.
        let c = chart([80, 40]);
        let s = drawn(&c, &spot(), [40, 40]);
        assert!(close(at(&s, 0, 20), [65, 130, 200, 255], 3), "{:?}", at(&s, 0, 20));
        assert!(close(at(&s, 39, 20), [189, 130, 200, 255], 3), "{:?}", at(&s, 39, 20));
        // Another point is to stay in view, as far as there is picture.
        let s = drawn(&c, &Spot { focus: [0.0, 0.5], ..spot() }, [40, 40]);
        assert!(close(at(&s, 0, 20), [1, 130, 200, 255], 3), "{:?}", at(&s, 0, 20));
        let s = drawn(&c, &Spot { whole: true, ..spot() }, [40, 40]);
        assert_eq!((at(&s, 20, 9), at(&s, 20, 30)), ([0, 0, 0, 255], [0, 0, 0, 255]));
        assert!(close(at(&s, 0, 10), [2, 5, 200, 255], 4), "{:?}", at(&s, 0, 10));
        // Taller than the video.
        let c = chart([40, 80]);
        let s = drawn(&c, &Spot { focus: [0.5, 1.0], ..spot() }, [40, 40]);
        assert!(close(at(&s, 20, 0), [130, 129, 200, 255], 3), "{:?}", at(&s, 20, 0));
        let s = drawn(&c, &Spot { whole: true, scale: 0.5, ..spot() }, [40, 40]);
        assert_eq!((at(&s, 14, 20), at(&s, 25, 20)), ([0, 0, 0, 255], [0, 0, 0, 255]));
        assert_eq!((at(&s, 15, 10)[2], at(&s, 24, 29)[2]), (200, 200));
    }

    #[test]
    fn cut_and_turned() {
        let c = chart([64, 64]);
        let cut = Spot { crop: [0.25, 0.125, 0.5, 0.0], ..spot() };
        let s = drawn(&c, &cut, [64, 64]);
        for (x, y, there) in
            [(15, 40, 0), (16, 40, 200), (55, 40, 200), (56, 40, 0), (30, 31, 0), (30, 32, 200)]
        {
            assert_eq!(at(&s, x, y)[2], there, "{x} {y}");
        }
        assert_eq!(at(&s, 20, 40), at(&c, 20, 40), "what is left stays where it was");
        // A quarter to the right: what was at the top is on the right.
        let s = drawn(&c, &Spot { turn: 90.0, ..spot() }, [64, 64]);
        assert!(close(at(&s, 63, 5), at(&c, 5, 0), 2), "{:?} {:?}", at(&s, 63, 5), at(&c, 5, 0));
        assert!(close(at(&s, 10, 50), at(&c, 50, 53), 2));
        // All around is as it was.
        assert_eq!(drawn(&c, &Spot { turn: -720.0, ..spot() }, [64, 64]), c);
        // Turned a little, the corners are empty and the middle stays.
        let s = drawn(&c, &Spot { turn: 45.0, scale: 0.5, ..spot() }, [64, 64]);
        assert!(at(&s, 17, 17)[2] == 0 && at(&s, 32, 12)[2] == 200 && at(&s, 32, 7)[2] == 0);
        assert!(close(at(&s, 32, 32), [129, 131, 200, 255], 4), "{:?}", at(&s, 32, 32));
    }

    /// The mean stays the same, however large it is drawn: no light comes in
    /// or goes.
    #[test]
    fn no_light_is_lost() {
        let mut c = Sheet::new([200, 120], Some([0, 0, 0]));
        for (i, p) in c.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let on = (i % 200 / 3 + i / 200 / 2).is_multiple_of(2);
            *p = if on { [255, 180, 40, 255] } else { [0, 20, 90, 255] };
        }
        let mean = |s: &Sheet| {
            let n = s.bgra.len() as f64 / 4.0;
            let all = s.bgra.as_chunks::<4>().0;
            [0, 1, 2].map(|i| all.iter().map(|p| f64::from(p[i])).sum::<f64>() / n)
        };
        let want = mean(&c);
        for to in [[400, 240], [200, 120], [150, 90], [101, 61], [100, 60]] {
            let mut s = Sheet::new(to, Some([0, 0, 0]));
            lay(&mut s, &c, &Place::new(&spot(), c.size, c.size, to), 1.0, Blend::Normal);
            for (a, b) in mean(&s).iter().zip(want) {
                assert!((a - b).abs() < 1.5, "{to:?}: {:?}, not {want:?}", mean(&s));
            }
        }
        assert_eq!(halved([1920, 1080], [500.0, 281.0]), [960, 540]);
        assert_eq!(halved([1920, 1080], [480.0, 270.0]), [480, 270]);
        assert_eq!(halved([1920, 1080], [2000.0, 1200.0]), [1920, 1080]);
        assert_eq!(halved([3, 5], [0.1, 0.1]), [3, 5]);
    }
}
