//! Pixels at another size. Larger: each new one lies between two old ones.
//! Smaller: it takes a little of all that it covers.
//!
//! What is looked up here and there is brought together first; the sums are
//! done then, eight pixels at once.

use super::lay::Place;
use super::pixel::{HALF, TWO, mixed};
use super::sheet::Sheet;
use crate::wide::wide;

/// At most so many old pixels for a new one, in each direction.
const TAPS: usize = 6;

/// New pixels in one direction, and which old ones each is made of.
pub struct Takes {
    /// How much of it is covered, up to 1.
    pub cover: Vec<f64>,
    /// Where its old ones begin.
    first: Vec<u32>,
    /// How much it takes of each, two by two; all together are 256. The lower
    /// half of a number belongs to the first of the two.
    by: Vec<Vec<u32>>,
}

impl Takes {
    /// `n` new pixels from `at` on; `old` are there to take from.
    pub fn new(place: &Place, side: usize, at: usize, n: usize, old: usize) -> Self {
        let edges = place.edges(side);
        let from = place.mid[side] - place.half[side];
        let (a, b) = (place.part[side], place.part[side + 2]);
        let step = (b - a) * old as f64 / (2.0 * place.half[side]);
        // Larger: between two of them. Smaller: all that it covers, softly.
        let reach = step.clamp(1.0, (TAPS - 1) as f64 / 2.0);
        let mut to =
            Self { cover: vec![0.0; n], first: vec![0; n], by: vec![vec![0; n]; TAPS / 2] };
        let mut most = 1;
        for i in 0..n {
            let x = (at + i) as f64;
            to.cover[i] = ((x + 1.0).min(edges[1]) - x.max(edges[0])).clamp(0.0, 1.0);
            let mid = (a * old as f64 + (x + 0.5 - from) * step).clamp(0.5, old as f64 - 0.5);
            let first = (mid - reach - 0.5).ceil().max(0.0) as usize;
            to.first[i] = first as u32;
            let part = |k: usize| {
                let far = ((first + k) as f64 + 0.5 - mid).abs();
                if first + k < old { (1.0 - far / reach).max(0.0) } else { 0.0 }
            };
            let parts: [f64; TAPS] = std::array::from_fn(part);
            let per = 256.0 / parts.iter().sum::<f64>().max(1e-9);
            let (mut sum, mut said) = (0.0, 0);
            for (k, part) in parts.iter().enumerate().filter(|(_, p)| **p > 0.0) {
                // Rounded together, so that nothing is lost.
                sum += part * per;
                let now = (sum + 0.5) as u32;
                if now > said {
                    to.by[k / 2][i] |= (now - said) << (k % 2 * 16);
                    (said, most) = (now, most.max(k / 2 + 1));
                }
            }
        }
        to.by.truncate(most);
        to
    }
}

/// Makes the new rows out of the old ones.
pub struct Lines<'a> {
    from: &'a Sheet,
    xs: &'a Takes,
    /// Old rows at their new width, as long as they are needed.
    rows: Vec<(usize, Vec<u8>)>,
    /// An old row, and its last pixel again for all that reach over its end.
    line: Vec<u8>,
    two: Pairs,
    sums: [Vec<u32>; 2],
}

impl<'a> Lines<'a> {
    pub fn new(from: &'a Sheet, xs: &'a Takes) -> Self {
        let n = xs.first.len();
        Self {
            from,
            xs,
            rows: vec![(usize::MAX, vec![0; n * 4]); TAPS],
            line: vec![0; (from.size[0] as usize + TAPS) * 4],
            two: Pairs::new(n),
            sums: [vec![0; n], vec![0; n]],
        }
    }

    /// The new row number `y` of these.
    pub fn draw(&mut self, ys: &Takes, y: usize, out: &mut [u8]) {
        let first = ys.first[y] as usize;
        for (pair, by) in ys.by.iter().enumerate() {
            for (k, by) in [by[y] & 0xffff, by[y] >> 16].into_iter().enumerate() {
                if by > 0 {
                    self.keep(first + pair * 2 + k);
                }
            }
        }
        let Self { rows, sums: [even, odd], .. } = self;
        let two = |pair: usize| [0, 1].map(|k| rows[(first + pair * 2 + k) % TAPS].1.as_slice());
        if let [by] = &ys.by[..] {
            let [a, b] = two(0);
            return mix(out, a, b, by[y] >> 16);
        }
        even.fill(HALF);
        odd.fill(HALF);
        for (pair, by) in ys.by.iter().enumerate().filter(|(_, by)| by[y] > 0) {
            let [a, b] = two(pair);
            add(even, odd, a, b, by[y] & 0xffff, by[y] >> 16);
        }
        done(out, even, odd);
    }

    /// Stretches an old row, if that has not been done.
    fn keep(&mut self, row: usize) {
        let Self { from, xs, rows, line, two, sums: [even, odd] } = self;
        let (is, to) = &mut rows[row % TAPS];
        if *is == row {
            return;
        }
        *is = row;
        let old = from.row(row);
        let (line_is, more) = line.split_at_mut(old.len());
        line_is.copy_from_slice(old);
        more.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p.copy_from_slice(&old[old.len() - 4..]));
        if let [by] = &xs.by[..] {
            two.pick(line, &xs.first, 0);
            return between(to, &two.a, &two.b, by);
        }
        even.fill(HALF);
        odd.fill(HALF);
        for (pair, by) in xs.by.iter().enumerate() {
            two.pick(line, &xs.first, pair * 2);
            gather(even, odd, &two.a, &two.b, by);
        }
        done(to, even, odd);
    }
}

/// This part of a picture (left, top, right, bottom, from 0 to 1) at another
/// size. Beyond its edges it goes on as its last pixels are.
pub fn stretched(from: &Sheet, part: [f64; 4], size: [u32; 2]) -> Sheet {
    let mut to = Sheet::raw(size, from.clear);
    let stretch = Stretch::new(from, part, to.size);
    let long = to.size[0] as usize * 4;
    to.some(|first, rows| {
        let mut lines = stretch.lines();
        rows.chunks_exact_mut(long).zip(first..).for_each(|(row, y)| lines(y, row));
    });
    to
}

/// The same, a row at a time, for those who need each only for a moment.
pub struct Stretch<'a> {
    from: &'a Sheet,
    xs: Takes,
    ys: Takes,
}

impl<'a> Stretch<'a> {
    pub fn new(from: &'a Sheet, part: [f64; 4], size: [u32; 2]) -> Self {
        let half = size.map(|n| f64::from(n) / 2.0);
        let at = Place { mid: half, half, part, cut: [0.0; 4], turn: 0.0 };
        let all =
            |side: usize| Takes::new(&at, side, 0, size[side] as usize, from.size[side] as usize);
        Self { from, xs: all(0), ys: all(1) }
    }

    /// Draws the row of this number; quickest one after the other.
    pub fn lines(&self) -> impl FnMut(usize, &mut [u8]) {
        let mut lines = Lines::new(self.from, &self.xs);
        move |y, row| lines.draw(&self.ys, y, row)
    }
}

/// Pixels that were far from each other, brought together: for each new one an
/// old one and its neighbour.
pub struct Pairs {
    pub a: Vec<u8>,
    pub b: Vec<u8>,
}

impl Pairs {
    pub fn new(n: usize) -> Self {
        Self { a: vec![0; n * 4], b: vec![0; n * 4] }
    }

    /// The pixels at these places (`on` further), each with the one after it.
    pub fn pick(&mut self, from: &[u8], at: &[u32], on: usize) {
        let to = self.a.as_chunks_mut::<4>().0.iter_mut().zip(self.b.as_chunks_mut::<4>().0);
        for ((a, b), at) in to.zip(at) {
            let at = (*at as usize + on) * 4;
            if let Some([p, q, r, s, t, u, v, w]) =
                from.get(at..at + 8).and_then(|two| two.first_chunk::<8>())
            {
                (*a, *b) = ([*p, *q, *r, *s], [*t, *u, *v, *w]);
            }
        }
    }
}

wide! {
/// Each pixel between two. How much of both: the lower half of a number is
/// for the first of them; together 256.
pub fn between(to: &mut [u8], a: &[u8], b: &[u8], by: &[u32]) {
    let both = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    for ((to, (a, b)), by) in to.as_chunks_mut::<4>().0.iter_mut().zip(both).zip(by) {
        let (a, b) = (u32::from_le_bytes(*a), u32::from_le_bytes(*b));
        *to = mixed(a, b, by & 0xffff, by >> 16).to_le_bytes();
    }
}
}

wide! {
/// A row between two others, `t` of 256 toward the second.
pub fn mix(to: &mut [u8], a: &[u8], b: &[u8], t: u32) {
    let both = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    for (to, (a, b)) in to.as_chunks_mut::<4>().0.iter_mut().zip(both) {
        *to = mixed(u32::from_le_bytes(*a), u32::from_le_bytes(*b), 256 - t, t).to_le_bytes();
    }
}
}

wide! {
/// Two more for each pixel.
fn gather(even: &mut [u32], odd: &mut [u32], a: &[u8], b: &[u8], by: &[u32]) {
    let both = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    for (((even, odd), (a, b)), by) in even.iter_mut().zip(odd).zip(both).zip(by) {
        let (a, b) = (u32::from_le_bytes(*a), u32::from_le_bytes(*b));
        let (x, y) = (by & 0xffff, by >> 16);
        *even += (a & TWO) * x + (b & TWO) * y;
        *odd += (a >> 8 & TWO) * x + (b >> 8 & TWO) * y;
    }
}
}

wide! {
/// Two more rows.
fn add(even: &mut [u32], odd: &mut [u32], a: &[u8], b: &[u8], x: u32, y: u32) {
    let both = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    for ((even, odd), (a, b)) in even.iter_mut().zip(odd).zip(both) {
        let (a, b) = (u32::from_le_bytes(*a), u32::from_le_bytes(*b));
        *even += (a & TWO) * x + (b & TWO) * y;
        *odd += (a >> 8 & TWO) * x + (b >> 8 & TWO) * y;
    }
}
}

wide! {
fn done(to: &mut [u8], even: &[u32], odd: &[u32]) {
    for ((to, even), odd) in to.as_chunks_mut::<4>().0.iter_mut().zip(even).zip(odd) {
        *to = (even >> 8 & TWO | odd & !TWO).to_le_bytes();
    }
}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::effects::dice;
    use crate::draw::lay::ALL;

    fn noise(size: [u32; 2]) -> Sheet {
        let mut s = Sheet::new(size, Some([0; 3]));
        s.bgra.iter_mut().enumerate().for_each(|(i, v)| *v = dice(i as u32) as u8);
        s
    }

    /// The same by the book: each new pixel by itself, in parts of one.
    fn textbook(from: &Sheet, part: [f64; 4], to: [u32; 2]) -> Vec<f64> {
        let take = |side: usize, i: u32| -> Vec<(usize, f64)> {
            let old = f64::from(from.size[side]);
            let step = (part[side + 2] - part[side]) * old / f64::from(to[side]);
            let mid = (part[side] * old + (f64::from(i) + 0.5) * step).clamp(0.5, old - 0.5);
            let reach = step.clamp(1.0, 2.5);
            let one = |k: u32| (1.0 - (f64::from(k) + 0.5 - mid).abs() / reach).max(0.0);
            let all: f64 = (0..from.size[side]).map(one).sum();
            (0..from.size[side]).map(|k| (k as usize, one(k) / all)).filter(|k| k.1 > 0.0).collect()
        };
        let xs: Vec<_> = (0..to[0]).map(|x| take(0, x)).collect();
        let mut out = Vec::new();
        for ys in (0..to[1]).map(|y| take(1, y)) {
            for xs in &xs {
                for i in 0..4 {
                    let at = |x: usize, y: usize| f64::from(from.row(y)[x * 4 + i]);
                    let line = |y: usize| xs.iter().map(|(x, k)| at(*x, y) * k).sum::<f64>();
                    out.push(ys.iter().map(|(y, k)| line(*y) * k).sum());
                }
            }
        }
        out
    }

    #[test]
    fn any_size_is_as_the_textbook_says() {
        let from = noise([40, 30]);
        for (part, to) in [
            (ALL, [40, 30]),
            (ALL, [97, 61]),
            (ALL, [31, 19]),
            (ALL, [17, 12]),
            (ALL, [41, 14]),
            ([0.2, 0.1, 0.9, 0.95], [55, 44]),
            // Beyond its edges.
            ([-0.1, -0.2, 1.1, 1.3], [60, 50]),
            ([0.0, 0.0, 1.0, 0.01], [9, 3]),
        ] {
            let (got, want) = (stretched(&from, part, to), textbook(&from, part, to));
            assert_eq!((got.size, got.bgra.len()), (to, want.len()));
            for (i, (got, want)) in got.bgra.iter().zip(&want).enumerate() {
                // Rounded twice, and each part to one of 256.
                let off = (f64::from(*got) - want).abs();
                assert!(off < 3.0, "{part:?} {to:?} {i}: {got}, not {want}");
            }
        }
        assert_eq!(stretched(&from, ALL, [40, 30]), from, "the same size is the same picture");
    }

    #[test]
    fn a_plain_colour_stays_at_any_size() {
        for from in [[1, 1], [2, 1], [1, 7], [64, 36]] {
            for to in [[1, 1], [3, 5], [64, 36], [40, 31], [27, 100]] {
                let s = stretched(&Sheet::new(from, Some([255, 254, 1])), ALL, to);
                assert!(s.bgra.as_chunks::<4>().0.iter().all(|p| *p == [1, 254, 255, 255]));
            }
        }
    }
}
