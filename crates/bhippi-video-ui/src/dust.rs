//! What is deleted falls to dust (`docs/video-plan.md` §14.13): small pieces
//! of its own picture come loose from the right to the left, drift up and
//! away, and are gone in under a second. It is only painted: the change
//! itself is done at the first moment.

use std::sync::Arc;

use gpui::RenderImage;

/// From the left, from the top, how wide, how high.
type Box4 = [f32; 4];

/// All of it takes so long, in seconds.
pub const LASTS: f32 = SWEEP + LATER + LIVES;
/// Never more pieces than this, however much is deleted.
pub const MOST: usize = 2_600;

/// From the first piece on the right to the last one on the left.
const SWEEP: f32 = 0.30;
/// Some come loose so much later than the ones beside them.
const LATER: f32 = 0.13;
/// A piece is on its way for so long, at most.
const LIVES: f32 = 0.43;
const SMALLEST: f32 = 4.0;

/// One piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bit {
    /// Where it was.
    pub at: Box4,
    /// Its right edge in the whole, from 0 to 1.
    edge: f32,
    begins: f32,
    lives: f32,
    to: [f32; 2],
    /// It sways: where it begins with that, and how far.
    sways: [f32; 2],
}

impl Bit {
    /// Where it is after so many seconds, and how much of it is seen. None:
    /// it is gone, or a part of what still stands covers it. `stands`: the
    /// part that has not come apart yet is painted as it was.
    pub fn now(&self, t: f32, stands: bool) -> Option<(Box4, f32)> {
        let p = (t - self.begins) / self.lives;
        if p >= 1.0 {
            return None;
        }
        if p <= 0.0 {
            let covered = stands && self.edge <= standing(t);
            return (!covered).then_some((self.at, 1.0));
        }
        let far = p * p * (1.6 - 0.6 * p);
        let small = 1.0 - 0.72 * p;
        let [x, y, w, h] = self.at;
        let ([turn, wide], [dx, dy]) = (self.sways, self.to);
        let x = x + dx * far + w * (1.0 - small) / 2.0 + (turn + p * 5.0).sin() * wide * p;
        let y = y + dy * far + h * (1.0 - small) / 2.0 + (turn + p * 4.0).cos() * wide * 0.6 * p;
        Some(([x, y, w * small, h * small], 1.0 - p * p * p))
    }
}

/// What takes its place comes in while the last pieces go: so much of it is
/// seen.
pub fn after(since: std::time::Instant) -> f32 {
    ((since.elapsed().as_secs_f32() / LASTS - 0.4) / 0.6).clamp(0.0, 1.0)
}

/// So much of it still stands after so many seconds, seen from the left.
pub fn standing(t: f32) -> f32 {
    (1.0 - t / SWEEP).clamp(0.0, 1.0)
}

/// How large the pieces are when so much falls apart at once, in points.
pub fn size(area: f32) -> f32 {
    (area / MOST as f32).sqrt().max(SMALLEST)
}

/// Numbers by chance, the same ones every time.
#[derive(Debug, Clone)]
pub struct Chance(u32);

impl Default for Chance {
    fn default() -> Self {
        Self(0x9e37_79b9)
    }
}

impl Chance {
    /// From 0 to 1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    /// A piece that lies here. `from` and `to`: its edges in the whole, from
    /// 0 to 1. It drifts so `far`.
    pub fn bit(&mut self, at: Box4, [from, to]: [f32; 2], far: f32) -> Bit {
        Bit {
            at,
            edge: to,
            begins: (1.0 - (from + to) / 2.0) * SWEEP + self.next() * LATER,
            lives: LIVES * (0.7 + self.next() * 0.3),
            to: [far * (0.35 + self.next() * 1.1), -far * (0.12 + self.next() * 0.75)],
            sways: [self.next() * std::f32::consts::TAU, 2.0 + self.next() * 5.0],
        }
    }

    /// A box in pieces of about this size.
    pub fn bits(&mut self, [x, y, w, h]: Box4, each: f32, far: f32) -> Vec<Bit> {
        let count = |n: f32| (n / each).round().max(1.0);
        let (across, down) = (count(w), count(h));
        let (bw, bh) = (w / across, h / down);
        let mut all = Vec::with_capacity((across * down) as usize);
        for i in 0..across as usize {
            let i = i as f32;
            for j in 0..down as usize {
                let at = [x + i * bw, y + j as f32 * bh, bw, bh];
                all.push(self.bit(at, [i / across, (i + 1.0) / across], far));
            }
        }
        all
    }
}

/// Where two pictures are compared.
pub struct Grid {
    /// The frame they are shown in, in points.
    pub size: [f32; 2],
    /// Pixels of the screen for one point.
    pub scale: f32,
    /// They were made the same way: whatever is different has changed.
    pub alike: bool,
}

/// The parts of a picture that are not the same in the one that is there now,
/// as pieces of the old one: none when they are as good as the same, and all
/// of it when there is no picture now.
pub fn between(was: &RenderImage, now: Option<&RenderImage>, grid: &Grid, far: f32) -> Vec<Bit> {
    let [w, h] = grid.size;
    let mut each = (w * h / (2 * MOST) as f32).sqrt().max(SMALLEST);
    loop {
        let [across, down] = [w, h].map(|n| (n / each).round().max(1.0) as usize);
        let other = match now {
            Some(now) => different([was, now], [across, down], grid.alike),
            None => (0..across * down).map(|n| [n / down, n % down]).collect(),
        };
        if other.len() > MOST {
            each *= (other.len() as f32 / MOST as f32).sqrt() * 1.02;
            continue;
        }
        let first = other.iter().map(|c| c[0]).min().unwrap_or(0);
        let last = other.iter().map(|c| c[0]).max().unwrap_or(0) + 1;
        let part = |i: usize| (i - first) as f32 / (last - first) as f32;
        // On whole pixels, so that there is no line between two of them.
        let edge = |i: usize, all: usize, long: f32| {
            (i as f32 / all as f32 * long * grid.scale).round() / grid.scale
        };
        let mut chance = Chance::default();
        let bit = |[i, j]: &[usize; 2]| {
            let [x, y] = [edge(*i, across, w), edge(*j, down, h)];
            let [right, under] = [edge(i + 1, across, w), edge(j + 1, down, h)];
            chance.bit([x, y, right - x, under - y], [part(*i), part(i + 1)], far)
        };
        return other.iter().map(bit).collect();
    }
}

/// The squares of a grid where two pictures are not the same.
fn different(
    [was, now]: [&RenderImage; 2],
    [across, down]: [usize; 2],
    alike: bool,
) -> Vec<[usize; 2]> {
    let (Some(was), Some(now)) = (Sample::new(was), Sample::new(now)) else { return Vec::new() };
    // One that was made smaller, or from another file, is never quite the
    // same.
    let least = if alike && was.size == now.size { 10 } else { 34 };
    let mut all = Vec::new();
    for i in 0..across {
        for j in 0..down {
            let part = [i, j, across, down];
            let (a, b) = (was.mean(part), now.mean(part));
            let off: u32 = (0..4).map(|c| a[c].abs_diff(b[c])).sum();
            if off > least {
                all.push([i, j]);
            }
        }
    }
    all
}

struct Sample<'a> {
    size: [usize; 2],
    all: &'a [u8],
}

impl<'a> Sample<'a> {
    fn new(image: &'a RenderImage) -> Option<Self> {
        let size = image.size(0);
        let size = [size.width.0, size.height.0].map(|n| n.max(0) as usize);
        let all = image.as_bytes(0)?;
        (size[0] > 0 && size[1] > 0 && all.len() >= size[0] * size[1] * 4)
            .then_some(Self { size, all })
    }

    /// The colour of a square of the grid, from sixteen places in it.
    fn mean(&self, [i, j, across, down]: [usize; 4]) -> [u32; 4] {
        const EACH: usize = 4;
        let place = |i: usize, k: usize, count: usize, size: usize| {
            ((i * EACH + k) * 2 + 1) * size / (count * EACH * 2)
        };
        let mut sum = [0u32; 4];
        for k in 0..EACH {
            let row = place(j, k, down, self.size[1]) * self.size[0];
            for l in 0..EACH {
                let at = (row + place(i, l, across, self.size[0])) * 4;
                for (s, v) in sum.iter_mut().zip(&self.all[at..at + 4]) {
                    *s += u32::from(*v);
                }
            }
        }
        sum.map(|s| s / (EACH * EACH) as u32)
    }
}

/// What a piece is made of.
#[derive(Clone)]
pub enum Ink {
    Colour(gpui::Hsla),
    /// This part of a picture, in its own pixels.
    Picture(Arc<RenderImage>, Box4),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::drawable;

    const BOX: Box4 = [10.0, 20.0, 300.0, 40.0];

    #[test]
    fn it_is_over_in_time_and_never_too_much() {
        for area in [100.0, 12_000.0, 400_000.0, 3_000_000.0] {
            let side = f32::sqrt(area);
            let all = Chance::default().bits([0.0, 0.0, side, side], size(area), 34.0);
            // Rounding to whole rows makes a few more or less.
            assert!(all.len() as f32 <= MOST as f32 * 1.05, "{area}: {}", all.len());
            assert!(all.iter().all(|b| b.now(LASTS, true).is_none()));
            assert!(all.iter().any(|b| b.now(LASTS * 0.7, true).is_some()));
        }
    }

    #[test]
    fn nothing_is_missing_until_it_comes_loose() {
        let all = Chance::default().bits(BOX, 5.0, 34.0);
        // At first all of it stands.
        assert!(all.iter().all(|b| b.now(0.0, true).is_none()));
        assert!(all.iter().all(|b| b.now(0.0, false) == Some((b.at, 1.0))));
        for t in [0.05, 0.12, 0.21, 0.29] {
            let front = standing(t);
            for b in &all {
                let covered = (b.at[0] + b.at[2] - BOX[0]) / BOX[2] <= front + 1e-4;
                let loose = t > b.begins;
                // Either what stands covers it, or it is painted by itself.
                assert!(covered || b.now(t, true).is_some() || t >= b.begins + b.lives, "{t}");
                if loose && t < b.begins + b.lives {
                    assert!(b.now(t, true).is_some());
                }
            }
        }
    }

    #[test]
    fn the_right_side_goes_first_and_up() {
        let all = Chance::default().bits(BOX, 5.0, 34.0);
        let mean = |left: bool| {
            let half = BOX[0] + BOX[2] / 2.0;
            let some: Vec<f32> =
                all.iter().filter(|b| (b.at[0] < half) == left).map(|b| b.begins).collect();
            some.iter().sum::<f32>() / some.len() as f32
        };
        assert!(mean(false) + 0.1 < mean(true));
        let b = all[all.len() - 1];
        let (late, much) = b.now(b.begins + b.lives * 0.9, true).unwrap();
        assert!(late[1] < b.at[1] && late[0] > b.at[0] && much < 0.5 && late[2] < b.at[2]);
    }

    /// A gray picture with a white box in it: from, to, across and down.
    fn picture(size: [u32; 2], white: Option<[u32; 4]>) -> Arc<RenderImage> {
        let mut all = Vec::new();
        for y in 0..size[1] {
            for x in 0..size[0] {
                let lit = white.is_some_and(|[l, t, r, b]| x >= l && x < r && y >= t && y < b);
                all.extend(if lit { [255, 255, 255, 255] } else { [90, 80, 70, 255] });
            }
        }
        drawable(size, all).unwrap()
    }

    #[test]
    fn only_what_is_gone_falls_apart() {
        let was = picture([640, 360], Some([320, 90, 480, 180]));
        let now = picture([640, 360], None);
        let grid = |alike| Grid { size: [320.0, 180.0], scale: 1.5, alike };
        let bits = between(&was, Some(&now), &grid(true), 60.0);
        assert!(!bits.is_empty() && bits.len() <= MOST);
        for b in &bits {
            let [x, y, w, h] = b.at;
            assert!(x + w > 159.0 && x < 241.0 && y + h > 44.0 && y < 91.0, "{:?}", b.at);
            // Its edges are on whole pixels of the screen.
            for n in [x, y, x + w, y + h] {
                assert!((n * 1.5 - (n * 1.5).round()).abs() < 1e-3, "{:?}", b.at);
            }
        }
        // Together they are as large as the box was.
        let area: f32 = bits.iter().map(|b| b.at[2] * b.at[3]).sum();
        assert!((3_600.0..4_700.0).contains(&area), "{area}");
        assert!(between(&now, Some(&now), &grid(true), 60.0).is_empty());
        // A smaller picture of the same is the same.
        let small = picture([320, 180], None);
        assert!(between(&small, Some(&now), &grid(false), 60.0).is_empty());
    }

    #[test]
    fn a_whole_picture_is_not_too_much() {
        let was = picture([960, 540], Some([0, 0, 960, 540]));
        let now = picture([960, 540], None);
        let grid = Grid { size: [1_280.0, 720.0], scale: 1.0, alike: true };
        for now in [Some(&*now), None] {
            let bits = between(&was, now, &grid, 60.0);
            assert!((1_800..=MOST).contains(&bits.len()), "{}", bits.len());
            let area: f32 = bits.iter().map(|b| b.at[2] * b.at[3]).sum();
            assert!((area - 1_280.0 * 720.0).abs() < 10.0);
        }
    }
}
