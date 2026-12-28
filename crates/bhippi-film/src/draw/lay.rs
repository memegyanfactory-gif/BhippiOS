//! A picture laid at its place: moved, made larger or smaller, turned, cut.

use bhippi_video::seen::{Blend, Spot, same_shape};

use super::sheet::{Sheet, over, strength};
use super::stretch::{Lines, Pairs, Takes, between, stretched};
use crate::team;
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

    /// Nothing of the sheet is left beside it.
    pub fn hides(&self, to: [u32; 2]) -> bool {
        let over = |i: usize| {
            let [from, end] = self.edges(i);
            from <= 0.0 && end >= f64::from(to[i])
        };
        self.turn == 0.0 && over(0) && over(1)
    }

    /// From where to where it goes, after cutting: before it is turned.
    pub fn edges(&self, side: usize) -> [f64; 2] {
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
    let (xs, ys) = (Takes::new(at, 0, left, w, old[0]), Takes::new(at, 1, top, h, old[1]));
    let long = new[0] * 4;
    team::rows(&mut to.bgra[top * long..(top + h) * long], long, |first, rows| {
        let mut lines = Lines::new(from, &xs);
        let mut line = vec![0u8; w * 4];
        let mut cover = vec![0u16; w];
        let (mut last, mut hides) = (0.0, false);
        for (row, y) in rows.chunks_exact_mut(long).zip(first..) {
            let seen = ys.cover[y];
            if seen <= 0.0 {
                continue;
            }
            if seen != last {
                // The same for all rows, but for the first and the last.
                last = seen;
                cover.iter_mut().zip(&xs.cover).for_each(|(c, x)| *c = strength(x * seen * much));
                hides = !from.clear && blend == Blend::Normal && cover.iter().all(|c| *c == 256);
            }
            let row = &mut row[left * 4..][..w * 4];
            if hides {
                lines.draw(&ys, y, row);
            } else {
                lines.draw(&ys, y, &mut line);
                over(row, &line, &cover, blend);
            }
        }
    });
}

/// So many pixels wide or high can a picture be that is turned: a place in it
/// is counted in 256ths, as exactly as a small number can say. And one pixel
/// alone has no neighbour.
const LARGEST: u32 = 32_000;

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
    if right <= left || bottom <= top {
        return;
    }
    if from.size.iter().any(|n| !(2..=LARGEST).contains(n)) {
        let from = stretched(from, ALL, from.size.map(|n| n.clamp(2, LARGEST)));
        return turned(to, &from, at, much, blend);
    }
    let long = new[0] * 4;
    team::rows(&mut to.bgra[top * long..bottom * long], long, |first, rows| {
        let mut line = vec![0u8; (right - left) * 4];
        let mut cover = vec![0u16; right - left];
        let mut along = Along::new(from, right - left);
        let whole = strength(much);
        for (row, y) in rows.chunks_exact_mut(long).zip(top + first..) {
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
            cover[some.clone()].fill(whole);
            for x in some.clone().filter(|x| !full.contains(x)) {
                cover[x] = strength(inside(x, 0) * inside(x, 1) * much);
            }
            let old = [0, 1].map(|i| {
                let mid = (at.part[i] + at.part[i + 2]) / 2.0 * f64::from(from.size[i]) - 0.5;
                let q = first[i] + way[i] * some.start as f64;
                [mid + q * step[i], way[i] * step[i]].map(|v| v as f32)
            });
            let line = &mut line[some.start * 4..some.end * 4];
            along.draw(line, old);
            over(&mut row[(left + some.start) * 4..][..line.len()], line, &cover[some], blend);
        }
    });
}

/// Fills rows with what lies along a line through a picture.
struct Along<'a> {
    from: &'a Sheet,
    /// 0, 1, 2 …
    count: Vec<f32>,
    /// Which old pixel lies up left of each new one.
    at: Vec<u32>,
    /// How much of that and of the next one, to the right and below.
    x: Vec<u32>,
    y: Vec<u32>,
    two: Pairs,
    up: Vec<u8>,
    down: Vec<u8>,
}

impl<'a> Along<'a> {
    fn new(from: &'a Sheet, n: usize) -> Self {
        let count = (0..n).map(|i| i as f32).collect();
        let [at, x, y] = [(); 3].map(|()| vec![0; n]);
        let [up, down] = [(); 2].map(|()| vec![0; n * 4]);
        Self { from, count, at, x, y, two: Pairs::new(n), up, down }
    }

    /// Where the line begins and how far each pixel is from the last, across
    /// and down.
    fn draw(&mut self, line: &mut [u8], [[x, dx], [y, dy]]: [[f32; 2]; 2]) {
        let n = line.len() / 4;
        let Self { from, count, at, x: xs, y: ys, two, up, down } = self;
        let [w, h] = from.size;
        at[..n].fill(0);
        places(&mut at[..n], &mut xs[..n], count, x, dx, w, 1);
        places(&mut at[..n], &mut ys[..n], count, y, dy, h, w);
        two.pick(&from.bgra, &at[..n], 0);
        between(&mut up[..n * 4], &two.a, &two.b, xs);
        two.pick(&from.bgra, &at[..n], w as usize);
        between(&mut down[..n * 4], &two.a, &two.b, xs);
        between(line, up, down, ys);
    }
}

wide! {
/// Between which two old ones each new one lies, in one direction: the first
/// of them is added to `at`, so many `times`. `by`: how much of both.
fn places(
    at: &mut [u32],
    by: &mut [u32],
    count: &[f32],
    from: f32,
    step: f32,
    many: u32,
    times: u32,
) {
    let far = (many - 1) as f32;
    for ((at, by), i) in at.iter_mut().zip(by).zip(count) {
        // In 256ths. The last bits of a number this large count ones.
        let v = (from + step * i).max(0.0).min(far) * 256.0;
        let v = (v + 8_388_608.0).to_bits() & 0x7f_ffff;
        let first = (v >> 8).min(many - 2);
        let next = v - (first << 8);
        *by = (256 - next) | next << 16;
        *at += first * times;
    }
}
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
