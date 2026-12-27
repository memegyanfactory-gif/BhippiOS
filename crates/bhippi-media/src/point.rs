//! Follows things through frames to a fraction of a pixel: a mark of a few
//! pixels, a pen, a sign on a wall.
//!
//! A thing is a patch of a key frame. In each frame it is looked for where it
//! should be, then laid on exactly: patch and frame are compared pixel by
//! pixel, changed light allowed for, hidden parts left out (Malis' second-order
//! way with Tukey's weights). When all frames are known, each is laid on once
//! more with the mean look of its neighbours: the grain is gone from it, and
//! what does not move with the thing (the paper behind a pen) counts less.
//! Points may lie anywhere on the thing, also where they cannot be seen.

use crate::geo::{P, sub};
use crate::layer::Sizes;
use crate::planes::{Planes, shared};
use crate::tracks::Points;

mod polish;

/// How a thing may change from frame to frame, each including the ones before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Move,
    Turn,
    Size,
    Tilt,
    /// A flat thing seen by a camera.
    Flat,
}

impl How {
    /// Without a change of size, for the rough steps.
    fn plain(self) -> Self {
        if self == How::Size { How::Turn } else { self }
    }

    fn many(self) -> usize {
        match self {
            How::Move => 2,
            How::Turn => 3,
            How::Size => 4,
            How::Tilt => 6,
            How::Flat => 8,
        }
    }
}

/// Where a thing's own places lie in a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose(pub [[f64; 3]; 3]);

impl Pose {
    pub fn put(&self, p: P) -> P {
        let of = |r: usize| self.0[r][0] * p[0] + self.0[r][1] * p[1] + self.0[r][2];
        let w = of(2);
        let w = if w.abs() < 1e-9 { 1e-9 } else { w };
        [of(0) / w, of(1) / w]
    }

    pub fn of(&self, o: &Self) -> Self {
        Self(std::array::from_fn(|r| {
            std::array::from_fn(|c| (0..3).map(|k| self.0[r][k] * o.0[k][c]).sum())
        }))
    }

    pub fn back(&self) -> Option<Self> {
        let m = &self.0;
        let part = |a: usize, b: usize, c: usize, d: usize| m[a][c] * m[b][d] - m[a][d] * m[b][c];
        let det =
            m[0][0] * part(1, 2, 1, 2) - m[0][1] * part(1, 2, 0, 2) + m[0][2] * part(1, 2, 0, 1);
        if det.abs() < 1e-15 {
            return None;
        }
        let i = [
            [part(1, 2, 1, 2), -part(0, 2, 1, 2), part(0, 1, 1, 2)],
            [-part(1, 2, 0, 2), part(0, 2, 0, 2), -part(0, 1, 0, 2)],
            [part(1, 2, 0, 1), -part(0, 2, 0, 1), part(0, 1, 0, 1)],
        ];
        Some(Self(i.map(|r| r.map(|v| v / det))))
    }

    /// Moved in the frame.
    pub fn moved(&self, by: P) -> Self {
        Self([[1.0, 0.0, by[0]], [0.0, 1.0, by[1]], [0.0, 0.0, 1.0]]).of(self)
    }

    /// Part of the way to another one that lies near.
    fn toward(&self, to: &Self, t: f64) -> Self {
        let one = |m: &Self| m.0.map(|r| r.map(|v| v / m.0[2][2]));
        let (a, b) = (one(self), one(to));
        Self(std::array::from_fn(|r| std::array::from_fn(|c| a[r][c] * (1.0 - t) + b[r][c] * t)))
    }

    /// The small change made of its parts: moves, turn, size, two tilts, two
    /// ways of leaning away.
    fn small(d: &[f64]) -> Self {
        let g = |i: usize| d.get(i).copied().unwrap_or(0.0);
        let a = [
            [g(3) + g(4), g(5) - g(2), g(0)],
            [g(5) + g(2), g(3) - g(4), g(1)],
            [-g(6), -g(7), 0.0],
        ];
        // The exponential, so that a turn stays a turn.
        let mut sum = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut term = Self(sum);
        for n in 1..10 {
            term = Self(term.of(&Self(a)).0.map(|r| r.map(|v| v / f64::from(n))));
            for (s, t) in sum.iter_mut().flatten().zip(term.0.iter().flatten()) {
                *s += t;
            }
        }
        Self(sum)
    }
}

/// How each part of a small change moves a place.
fn ways([u, v]: P) -> [P; 8] {
    [[1.0, 0.0], [0.0, 1.0], [-v, u], [u, v], [u, -v], [v, u], [u * u, u * v], [u * v, v * v]]
}

/// A patch of a picture, read into the thing's own places.
#[derive(Debug, Clone)]
struct Patch {
    w: usize,
    h: usize,
    /// Which of the smaller pictures it is read from.
    level: usize,
    /// Own units from one sample to the next.
    step: f64,
    /// How much each sample would count, were all of the thing in the picture.
    want: Vec<f32>,
    /// Whether its colour was seen, and is not just that of the picture's rim.
    known: Vec<bool>,
    /// How much each sample counts: those that are known and lie among known
    /// ones, so that the picture's own rim is no edge of the thing.
    on: Vec<f32>,
    /// The samples that are needed: those that count and their neighbours.
    need: Vec<u32>,
    c: [Vec<f32>; 3],
    /// The point that is asked for, in own places.
    point: P,
}

impl Patch {
    /// All samples of a small patch, for what moves is smeared with what lies
    /// round it; of a large one those that count.
    fn everywhere(&self) -> Vec<u32> {
        if self.on.len() <= 40_000 {
            (0..self.on.len()).map(|i| i as u32).collect()
        } else {
            self.wanted()
        }
    }

    /// Lets those count that are known, with all their neighbours.
    fn counted(&mut self) {
        let w = self.w;
        for i in 0..self.on.len() {
            let whole = self.want[i] > 0.0
                && [i, i - 1, i + 1, i - w, i + w].iter().all(|j| self.known[*j]);
            self.on[i] = if whole { self.want[i] } else { 0.0 };
        }
        self.need = self.wanted();
    }

    /// The samples that count and those beside them.
    fn wanted(&self) -> Vec<u32> {
        let (w, n) = (self.w, self.on.len());
        let near = |i: usize| {
            self.on[i] > 0.0
                || [1, w].iter().any(|d| {
                    (i >= *d && self.on[i - d] > 0.0) || (i + d < n && self.on[i + d] > 0.0)
                })
        };
        (0..n).filter(|i| near(*i)).map(|i| i as u32).collect()
    }

    /// Of a large patch only the places with something drawn on them are kept,
    /// the clearest ones of every part of it.
    fn telling(&mut self, is: &Part, pose: &Pose) {
        const MOST: usize = 5000;
        const CELL: usize = 12;
        let many = self.on.iter().filter(|v| **v > 0.0).count();
        if many <= MOST {
            return;
        }
        let (c, _) = under(is, pose, self);
        let (w, h) = (self.w, self.h);
        let clear = |i: usize| -> f32 {
            (0..3)
                .map(|k| (c[k][i + 1] - c[k][i - 1]).abs() + (c[k][i + w] - c[k][i - w]).abs())
                .sum()
        };
        let cells = w.div_ceil(CELL) * h.div_ceil(CELL);
        let each = (2 * MOST).div_ceil(cells).max(2);
        let mut best: Vec<(f32, usize)> = Vec::new();
        for cy in (0..h).step_by(CELL) {
            for cx in (0..w).step_by(CELL) {
                let mut own: Vec<(f32, usize)> = Vec::new();
                for y in cy.max(1)..(cy + CELL).min(h - 1) {
                    own.extend(
                        (cx.max(1)..(cx + CELL).min(w - 1))
                            .map(|x| y * w + x)
                            .filter(|i| self.on[*i] > 0.0)
                            .map(|i| (clear(i), i)),
                    );
                }
                own.sort_by(|a, b| b.0.total_cmp(&a.0));
                best.extend(own.into_iter().take(each));
            }
        }
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut on = vec![0.0; self.on.len()];
        best.into_iter().take(MOST).for_each(|(_, i)| on[i] = 1.0);
        self.on = on;
    }

    /// How steep the look is at these samples, a sample's width taken as one.
    fn steep(&self, at: &[usize]) -> Vec<f32> {
        let (w, h) = (self.w, self.h);
        let one = |i: &usize| {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                return 0.0;
            }
            let sum: f32 = self
                .c
                .iter()
                .map(|c| (c[i + 1] - c[i - 1]).powi(2) + (c[i + w] - c[i - w]).powi(2))
                .sum();
            (sum / 12.0).sqrt()
        };
        at.iter().map(one).collect()
    }

    fn place(&self, i: usize) -> P {
        let (x, y) = ((i % self.w) as f64, (i / self.w) as f64);
        [(x - (self.w - 1) as f64 / 2.0) * self.step, (y - (self.h - 1) as f64 / 2.0) * self.step]
    }
}

/// How a thing looked in one frame, or in several: one patch for each of the
/// smaller pictures, the finest first.
#[derive(Debug, Clone)]
pub struct Look {
    all: Vec<Patch>,
}

/// One size of a frame, or only the part of it round a thing.
#[derive(Debug, Clone)]
struct Part<'a> {
    p: std::borrow::Cow<'a, Planes>,
    /// Which pixel of that size its first one is.
    from: [f64; 2],
}

impl<'a> Part<'a> {
    fn whole(is: &'a Sizes, level: usize) -> Self {
        Self { p: std::borrow::Cow::Borrowed(&is.0[level]), from: [0.0; 2] }
    }

    /// What lies round a patch, with some room for it to move.
    fn round(is: &Sizes, pose: &Pose, t: &Patch) -> Part<'static> {
        const ROOM: f64 = 5.0;
        let (p, k) = (&is.0[t.level], f64::from(1 << t.level));
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for i in [0, t.w - 1, t.w * (t.h - 1), t.w * t.h - 1] {
            let at = pose.put(t.place(i));
            for j in 0..2 {
                let v = (at[j] + 0.5) / k - 0.5;
                (lo[j], hi[j]) = (lo[j].min(v - ROOM), hi[j].max(v + ROOM));
            }
        }
        let size = [p.w, p.h];
        let a: [usize; 2] =
            std::array::from_fn(|j| lo[j].floor().clamp(0.0, size[j] as f64 - 1.0) as usize);
        let b: [usize; 2] = std::array::from_fn(|j| {
            (hi[j].ceil().clamp(0.0, size[j] as f64 - 1.0) as usize).max(a[j]) + 1
        });
        let mut out = Planes::new(b[0] - a[0], b[1] - a[1]);
        for (o, c) in out.c.iter_mut().zip(&p.c) {
            for (y, row) in o.chunks_exact_mut(b[0] - a[0]).enumerate() {
                let from = (a[1] + y) * p.w;
                row.copy_from_slice(&c[from + a[0]..from + b[0]]);
            }
        }
        Part { p: std::borrow::Cow::Owned(out), from: a.map(|v| v as f64) }
    }
}

/// A part of a frame in little room.
#[derive(Debug, Clone)]
struct Kept {
    size: [usize; 2],
    from: [f64; 2],
    c: Vec<u8>,
}

impl Kept {
    fn of(p: &Part) -> Self {
        let c = p.p.c.iter().flatten().map(|v| v.round().clamp(0.0, 255.0) as u8).collect();
        Self { size: [p.p.w, p.p.h], from: p.from, c }
    }

    fn back(&self) -> Part<'static> {
        let mut p = Planes::new(self.size[0], self.size[1]);
        p.c.iter_mut().flatten().zip(&self.c).for_each(|(o, v)| *o = f32::from(*v));
        Part { p: std::borrow::Cow::Owned(p), from: self.from }
    }
}

/// What the four samples round a place weigh, by Catmull and Rom's cubic.
pub fn cubic(t: f32) -> [f32; 4] {
    let (a, b) = (t * t, t * t * t);
    [
        -0.5 * b + a - 0.5 * t,
        1.5 * b - 2.5 * a + 1.0,
        -1.5 * b + 2.0 * a + 0.5 * t,
        0.5 * b - 0.5 * a,
    ]
}

/// Smooth between pixels, and whether the place lies in the picture: outside
/// of it the colours of its rim go on.
fn read(p: &Planes, x: f64, y: f64) -> ([f32; 3], bool) {
    let inside = x >= -0.5 && y >= -0.5 && x <= p.w as f64 - 0.5 && y <= p.h as f64 - 0.5;
    let (x, y) = if inside {
        (x, y)
    } else {
        (x.clamp(-0.5, p.w as f64 - 0.5), y.clamp(-0.5, p.h as f64 - 0.5))
    };
    let (x0, y0) = (x.floor(), y.floor());
    let (kx, ky) = (cubic((x - x0) as f32), cubic((y - y0) as f32));
    let (x0, y0) = (x0 as i64, y0 as i64);
    let col: [usize; 4] =
        std::array::from_fn(|i| (x0 - 1 + i as i64).clamp(0, p.w as i64 - 1) as usize);
    let mut out = [0f32; 3];
    for (j, ky) in ky.iter().enumerate() {
        let row = (y0 - 1 + j as i64).clamp(0, p.h as i64 - 1) as usize * p.w;
        for (o, c) in out.iter_mut().zip(&p.c) {
            let c = &c[row..row + p.w];
            *o += ky
                * (kx[0] * c[col[0]] + kx[1] * c[col[1]] + kx[2] * c[col[2]] + kx[3] * c[col[3]]);
        }
    }
    (out, inside)
}

/// What lies under a patch in a frame, and which samples lie in the picture.
fn under(is: &Part, pose: &Pose, t: &Patch) -> ([Vec<f32>; 3], Vec<bool>) {
    let n = t.w * t.h;
    let mut c: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0.0; n]);
    let mut seen = vec![false; n];
    let k = f64::from(1 << t.level);
    for i in &t.need {
        let i = *i as usize;
        let [x, y] = pose.put(t.place(i));
        let (v, inside) =
            read(&is.p, (x + 0.5) / k - 0.5 - is.from[0], (y + 0.5) / k - 0.5 - is.from[1]);
        (0..3).for_each(|j| c[j][i] = v[j]);
        seen[i] = inside;
    }
    (c, seen)
}

/// How many pixels an edge may lie beside its place.
const BESIDE: f32 = 0.6;

/// How well a patch lies on a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub pose: Pose,
    /// How alike they are where the thing is seen, up to 1.
    pub alike: f64,
    /// How much of it is seen.
    pub seen: f64,
    /// How far off it may be, in pixels of the frame, by the grain left.
    pub off: f64,
    /// How unsure its turn and its size are, for comparing frames.
    pub wide: [f64; 2],
    /// How much of what says where it lies is seen, in the direction that is
    /// told least: 1 for all of it, 0 when it could as well slide along.
    pub told: f64,
}

/// So little of what says where a thing lies is not enough.
const TOLD: f64 = 0.2;

impl Fit {
    fn worth(&self) -> f64 {
        self.alike.max(0.0) * (0.35 + 0.65 * self.seen) * (0.7 + 0.3 * (self.told / 0.4).min(1.0))
    }
}

/// How much `part` leaves of what says where a look lies, in the direction
/// that is told least. The plain middle of a pen looks the same all along it:
/// without its tip and its marks it could lie anywhere on that line.
fn told(t: &Patch, used: &[usize], part: &dyn Fn(usize) -> f64) -> f64 {
    let (mut a, mut b) = ([0.0f64; 3], [0.0f64; 3]);
    for i in used {
        let (x, y) = (i % t.w, i / t.w);
        if x == 0 || y == 0 || x + 1 == t.w || y + 1 == t.h {
            continue;
        }
        let (on, left) = (f64::from(t.on[*i]), part(*i));
        for c in &t.c {
            let (gx, gy) = (f64::from(c[i + 1] - c[i - 1]), f64::from(c[i + t.w] - c[i - t.w]));
            for (k, v) in [gx * gx, gx * gy, gy * gy].into_iter().enumerate() {
                a[k] += on * v;
                b[k] += on * left * v;
            }
        }
    }
    let det = |m: &[f64; 3]| m[0] * m[2] - m[1] * m[1];
    let both = a[0] * b[2] + a[2] * b[0] - 2.0 * a[1] * b[1];
    let all = det(&a);
    if all < 1e-9 * (a[0] + a[2]).powi(2) {
        return 1.0;
    }
    ((both - (both * both - 4.0 * all * det(&b)).max(0.0).sqrt()) / (2.0 * all)).clamp(0.0, 1.0)
}

/// Solves equations by Gauss' way; none when they do not tell enough.
pub fn solve(a: &mut [[f64; 13]; 12], n: usize) -> Option<[f64; 12]> {
    for i in 0..n {
        let p = (i..n).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-9 {
            return None;
        }
        let row = a[i];
        for r in (0..n).filter(|r| *r != i) {
            let f = a[r][i] / row[i];
            (i..=n).for_each(|c| a[r][c] -= f * row[c]);
        }
    }
    let mut out = [0.0; 12];
    (0..n).for_each(|i| out[i] = a[i][n] / a[i][i]);
    Some(out)
}

/// How far a point may be off, for each level of grain: the grain over what
/// there is to hold on to, with all that may change at once. A point far from
/// what can be seen is less sure than one in its middle.
fn unsure(a: &[[f64; 13]; 12], all: usize, n: usize, point: P) -> f64 {
    let ways = ways(point);
    let mut sum = 0.0;
    for axis in 0..2 {
        let mut b = *a;
        (0..all).for_each(|r| b[r][all] = if r < n { ways[r][axis] } else { 0.0 });
        let Some(x) = solve(&mut b, all) else { return f64::MAX };
        sum += (0..n).map(|k| ways[k][axis] * x[k]).sum::<f64>();
    }
    // Neighbouring pixels err alike.
    (4.0 * sum.max(0.0)).sqrt()
}

/// By how much a thing usually changes from one frame to the next: turn, size,
/// two tilts, two ways of leaning away (as [`Pose::small`] counts them).
const USUAL: [f64; 6] = [0.05, 0.015, 0.012, 0.012, 0.006, 0.006];

/// Lays a patch onto a frame, from a pose that is nearly right. Where the
/// picture hardly tells two changes apart (the point of a cone moved along, or
/// grown) the one that is more usual is taken.
fn laid(is: &Part, t: &Patch, how: How, start: Pose, rounds: usize) -> Fit {
    let n = how.many();
    let mut pose = start;
    let mut out =
        Fit { pose, alike: 0.0, seen: 0.0, off: f64::MAX, wide: [f64::MAX; 2], told: 0.0 };
    let whole: f64 = t.on.iter().map(|v| f64::from(*v)).sum();
    let used: Vec<usize> = t.need.iter().map(|i| *i as usize).filter(|i| t.on[*i] > 0.0).collect();
    if whole <= 0.0 {
        return out;
    }
    // In pixels of the frame, what one own unit is.
    let unit = {
        let (a, b) = (start.put([0.0, 0.0]), start.put([1.0, 0.0]));
        crate::geo::far(a, b).max(1e-6)
    };
    let steep = t.steep(&used);
    let mut total = [0.0; 8];
    let mut firm: Vec<f32> = vec![1.0; t.on.len()];
    let mut parts: Vec<f32> = Vec::with_capacity(used.len());
    for round in 0..=rounds {
        let (p, seen) = under(is, &pose, t);
        let weight =
            |i: usize, firm: &[f32]| if seen[i] { f64::from(t.on[i] * firm[i]) } else { 0.0 };
        // The light: a gain for all, and for each colour how much is added.
        let (mut sum, mut mt, mut mp) = (0.0, [0.0; 3], [0.0; 3]);
        for i in &used {
            let w = weight(*i, &firm);
            sum += w;
            for c in 0..3 {
                mt[c] += w * f64::from(t.c[c][*i]);
                mp[c] += w * f64::from(p[c][*i]);
            }
        }
        if sum < whole * 0.08 {
            return Fit {
                pose,
                alike: 0.0,
                seen: sum / whole,
                off: f64::MAX,
                wide: [f64::MAX; 2],
                told: 0.0,
            };
        }
        (0..3).for_each(|c| (mt[c], mp[c]) = (mt[c] / sum, mp[c] / sum));
        let (mut tt, mut tp, mut pp) = (0.0, 0.0, 0.0);
        for i in &used {
            let w = weight(*i, &firm);
            for c in 0..3 {
                let (a, b) = (f64::from(t.c[c][*i]) - mt[c], f64::from(p[c][*i]) - mp[c]);
                (tt, tp, pp) = (tt + w * a * a, tp + w * a * b, pp + w * b * b);
            }
        }
        let gain = (tp / tt.max(1e-9)).clamp(0.25, 4.0);
        let left =
            |i: usize, c: usize| f64::from(p[c][i]) - mp[c] - gain * (f64::from(t.c[c][i]) - mt[c]);
        // What lies far off is something else, in front of the thing.
        let far =
            |i: usize| (((0..3).map(|c| left(i, c).powi(2)).sum::<f64>() / 3.0).sqrt()) as f32;
        parts.clear();
        parts.extend(used.iter().filter(|i| seen[**i]).map(|i| far(*i)));
        let mid = parts.len() / 2;
        let grain = f64::from(*parts.select_nth_unstable_by(mid, f32::total_cmp).1) * 1.4826;
        let edge = (grain * 4.685).max(9.0) as f32;
        let (mut kept, mut inside) = (0.0, 0.0);
        // An edge that lies a little beside its place differs much there, and
        // is still what tells best where the thing is.
        let slack = if round < 3 { 1.2 } else { BESIDE } * gain as f32;
        for (i, steep) in used.iter().zip(&steep) {
            let e = far(*i) / edge.hypot(slack * steep);
            firm[*i] = if e < 1.0 { (1.0 - e * e).powi(2) } else { 0.0 };
            if seen[*i] {
                inside += f64::from(t.on[*i]);
                kept += if firm[*i] > 0.3 { f64::from(t.on[*i]) } else { 0.0 };
            }
        }
        out = Fit {
            pose,
            alike: tp / (tt * pp).sqrt().max(1e-9),
            seen: kept / (0.8 * inside + 0.2 * whole),
            ..out
        };
        if round == rounds {
            out.told = told(t, &used, &|i| if seen[i] { f64::from(firm[i]) } else { 0.0 });
            break;
        }
        // One step: moves that lessen what is left, the light found with them.
        let mut a = [[0.0; 13]; 12];
        let all = n + 4;
        let half = 0.25 / t.step;
        for i in &used {
            let w = weight(*i, &firm);
            if w <= 0.0 {
                continue;
            }
            let (x, y) = (i % t.w, i / t.w);
            if x == 0
                || y == 0
                || x + 1 == t.w
                || y + 1 == t.h
                || !(seen[i - 1] && seen[i + 1] && seen[i - t.w] && seen[i + t.w])
            {
                continue;
            }
            let ways = ways(t.place(*i));
            for c in 0..3 {
                let slope = |a: usize, b: usize| {
                    (f64::from(p[c][b]) - f64::from(p[c][a])
                        + gain * (f64::from(t.c[c][b]) - f64::from(t.c[c][a])))
                        * half
                };
                let g = [slope(i - 1, i + 1), slope(i - t.w, i + t.w)];
                let mut j = [0.0; 12];
                (0..n).for_each(|k| j[k] = g[0] * ways[k][0] + g[1] * ways[k][1]);
                j[n] = -(f64::from(t.c[c][*i]) - mt[c]);
                j[n + 1 + c] = -1.0;
                let r = left(*i, c);
                for (k, a) in
                    a.iter_mut().enumerate().take(all).filter(|(k, _)| *k <= n || *k == n + 1 + c)
                {
                    let v = w * j[k];
                    for (l, a) in a.iter_mut().enumerate().take(all).skip(k) {
                        *a += v * j[l];
                    }
                    a[all] -= v * r;
                }
            }
        }
        for r in 0..all {
            for c in 0..r {
                a[r][c] = a[c][r];
            }
            a[r][r] += a[r][r] * 1e-7 + 1e-9;
            if (2..n).contains(&r) {
                // Neighbouring pixels err alike: they are fewer than they seem.
                let own = 12.0 * grain.max(1.0).powi(2) / USUAL[r - 2].powi(2);
                a[r][r] += own;
                a[r][all] -= own * total[r];
            }
        }
        if round + 1 >= rounds || round % 4 == 2 {
            out.off = unsure(&a, all, n, t.point) * grain.max(0.3) * unit;
            for (k, wide) in out.wide.iter_mut().enumerate().filter(|(k, _)| k + 2 < n) {
                let mut b = a;
                (0..all).for_each(|r| b[r][all] = f64::from(u8::from(r == k + 2)));
                *wide = solve(&mut b, all)
                    .map_or(f64::MAX, |x| x[k + 2].max(0.0).sqrt() * grain.max(0.3));
            }
        }
        let Some(mut d) = solve(&mut a, all) else { break };
        let far = (0..n).map(|k| d[k].abs()).fold(0.0, f64::max);
        let most = 2.0 * t.step;
        if far > most {
            d[..n].iter_mut().for_each(|v| *v *= most / far);
        }
        (0..n).for_each(|k| total[k] += d[k]);
        pose = pose.of(&Pose::small(&d[..n]));
        if far * unit < 0.002 && round > 1 {
            // Near enough: say how well it lies there.
            let last = laid(is, t, how, pose, 0);
            return Fit { off: out.off, wide: out.wide, ..last };
        }
    }
    out
}

/// Samples kept round a thing: what a moving one is smeared with.
const ROUND: usize = 10;

impl Look {
    /// How the thing inside an outline looks, given in its own places.
    fn new(
        is: &Sizes,
        pose: &Pose,
        half: P,
        unit: f64,
        point: P,
        inside: &dyn Fn(P) -> f32,
    ) -> Self {
        let area = 4.0 * half[0] * half[1] * unit * unit;
        let finest = (0..2).find(|l| area / f64::from(1 << (2 * l)) <= 200_000.0).unwrap_or(2);
        let mut all = Vec::new();
        for level in finest..4 {
            let step = f64::from(1 << level) / unit;
            let bare = half.map(|v| (2.0 * v / step).round().max(1.0) as usize);
            let [w, h] = bare.map(|v| v + 3 + 2 * if level == finest { ROUND } else { 2 });
            if level > finest && bare[0].min(bare[1]) < 6 {
                break;
            }
            let mut t = Patch {
                w,
                h,
                level,
                step,
                want: Vec::new(),
                known: Vec::new(),
                on: vec![0.0; w * h],
                need: Vec::new(),
                c: Default::default(),
                point,
            };
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    t.on[y * w + x] = inside(t.place(y * w + x));
                }
            }
            // A thin thing is nothing but a line of pixels on a small copy.
            if level > finest && t.on.iter().filter(|v| **v > 0.25).count() < 70 {
                break;
            }
            t.need = (0..w * h).map(|i| i as u32).collect();
            t.telling(&Part::whole(is, level), pose);
            t.want = t.on.clone();
            all.push(t);
        }
        let mut out = Self { all };
        out.fill(is, pose);
        out
    }

    /// Takes on how the thing looks in a frame.
    fn fill(&mut self, is: &Sizes, pose: &Pose) {
        for t in &mut self.all {
            t.on.clone_from(&t.want);
            t.need = t.everywhere();
            (t.c, t.known) = under(&Part::whole(is, t.level), pose, t);
            t.counted();
        }
    }

    /// Whether parts of it have not been seen yet.
    fn lacks(&self) -> bool {
        self.all.iter().any(|t| t.want.iter().zip(&t.known).any(|(w, k)| *w > 0.0 && !k))
    }

    /// Parts that lay outside the picture so far and have come in: how they
    /// look is added.
    fn grown(&mut self, is: &Sizes, pose: &Pose) {
        for t in &mut self.all {
            let mut whole = t.clone();
            whole.on.clone_from(&t.want);
            whole.need = whole.everywhere();
            let (c, seen) = under(&Part::whole(is, t.level), pose, &whole);
            let light = t.light(&c, &seen);
            for i in 0..seen.len() {
                if seen[i] && !t.known[i] {
                    (0..3).for_each(|k| t.c[k][i] = (c[k][i] - light[k + 1]) / light[0]);
                    t.known[i] = true;
                }
            }
            t.counted();
        }
    }

    /// The same places as seen in another frame.
    fn again(&self, is: &Sizes, pose: &Pose) -> Self {
        let mut out = self.clone();
        out.fill(is, pose);
        out
    }

    /// From coarse to fine.
    fn laid(&self, is: &Sizes, how: How, start: Pose, from: usize, to: usize) -> Fit {
        let mut fit = Fit {
            pose: start,
            alike: 0.0,
            seen: 0.0,
            off: f64::MAX,
            wide: [f64::MAX; 2],
            told: 0.0,
        };
        for (l, t) in self.all.iter().enumerate().rev().filter(|(l, _)| (to..=from).contains(l)) {
            // Few samples cannot tell a lean from a turn.
            let how = if l > 0 && t.w.min(t.h) < 14 {
                if how == How::Move { How::Move } else { How::Turn }
            } else {
                how
            };
            fit = laid(&Part::whole(is, t.level), t, how, fit.pose, if l == 0 { 14 } else { 10 });
        }
        fit
    }

    /// The finest size alone.
    fn exact(&self, is: &Sizes, how: How, start: Pose) -> Fit {
        self.laid(is, how, start, 0, 0)
    }

    /// Another place on the key frame that could be taken for the thing.
    fn twin(&self, is: &Sizes, pose: &Pose, unit: f64) -> Option<(f64, f64)> {
        let from = pose.put([0.0, 0.0]);
        let all = self.looked(is, pose, 1.6 * unit + 24.0, 8);
        let last = self.all.len() - 1;
        let fits = shared(all.len(), |i| self.laid(is, How::Move, all[i], last, 0));
        let away = |f: &Fit| crate::geo::far(f.pose.put([0.0, 0.0]), from);
        let others = fits
            .iter()
            .filter(|f| away(f) > 5.0 && f.alike > 0.72 && f.seen > 0.7 && f.told > TOLD);
        others
            .map(|f| (away(f), f.alike * f.seen))
            .filter(|t| t.1 > 0.7)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Places near a guess that look like it, best first.
    fn looked(&self, is: &Sizes, guess: &Pose, reach: f64, most: usize) -> Vec<Pose> {
        let Some(t) = self.all.last() else { return Vec::new() };
        let (p, k) = (&is.0[t.level], f64::from(1 << t.level));
        let middle = guess.put([0.0, 0.0]);
        let mut own: Vec<(i32, i32, [f32; 3], f32)> = Vec::new();
        let count = t.on.iter().filter(|v| **v > 0.0).count();
        for i in (0..t.on.len()).filter(|i| t.on[*i] > 0.0).step_by(count.div_ceil(260).max(1)) {
            let at = guess.put(t.place(i));
            let off = [0, 1].map(|j| ((at[j] - middle[j]) / k).round() as i32);
            own.push((off[0], off[1], std::array::from_fn(|c| t.c[c][i]), t.on[i]));
        }
        let sum: f32 = own.iter().map(|o| o.3).sum();
        if sum <= 0.0 {
            return Vec::new();
        }
        let mean: [f32; 3] =
            std::array::from_fn(|c| own.iter().map(|o| o.2[c] * o.3).sum::<f32>() / sum);
        own.iter_mut().for_each(|o| (0..3).for_each(|c| o.2[c] -= mean[c]));
        let tt: f32 = own.iter().map(|o| o.3 * o.2.iter().map(|v| v * v).sum::<f32>()).sum();
        let [mx, my] = middle.map(|v| ((v + 0.5) / k - 0.5).round() as i32);
        let r = (reach / k).ceil() as i32;
        let (w, h) = (p.w as i32, p.h as i32);
        let (x0, x1, y0, y1) =
            ((mx - r).max(0), (mx + r).min(w - 1), (my - r).max(0), (my + r).min(h - 1));
        if x1 < x0 || y1 < y0 {
            return Vec::new();
        }
        let wide = (x1 - x0 + 1) as usize;
        let rows = shared((y1 - y0 + 1) as usize, |row| {
            let y = y0 + row as i32;
            (x0..=x1)
                .map(|x| {
                    let (mut n, mut m, mut pp, mut tp) = (0.0f32, [0f32; 3], 0.0f32, 0.0f32);
                    let (mut vs, mut vv) = ([0f32; 3], 0.0f32);
                    for (dx, dy, v, on) in &own {
                        let (px, py) = (x + dx, y + dy);
                        if px < 0 || py < 0 || px >= w || py >= h {
                            continue;
                        }
                        let i = (py * w + px) as usize;
                        n += on;
                        for c in 0..3 {
                            let q = p.c[c][i];
                            m[c] += on * q;
                            pp += on * q * q;
                            tp += on * q * v[c];
                            vs[c] += on * v[c];
                            vv += on * v[c] * v[c];
                        }
                    }
                    if n < sum * 0.5 {
                        return -1.0;
                    }
                    // A part of it may lie outside: the rest is compared alone.
                    let spread = pp - m.iter().map(|v| v * v / n).sum::<f32>();
                    let own = vv - vs.iter().map(|v| v * v / n).sum::<f32>();
                    let same = tp - m.iter().zip(&vs).map(|(m, v)| m * v / n).sum::<f32>();
                    let away = (f64::from((x - mx).pow(2) + (y - my).pow(2)).sqrt() * k
                        / reach.max(1.0)) as f32;
                    same / (own.max(0.1 * tt) * spread.max(0.05 * tt).max(1.0)).sqrt()
                        - 0.12 * away * away
                })
                .collect::<Vec<f32>>()
        });
        let v = rows.concat();
        let high = v.len() / wide;
        let mut tops: Vec<(f32, usize)> = (0..v.len())
            .filter(|i| {
                let (x, y) = (i % wide, i / wide);
                let near = |dx: i32, dy: i32| {
                    let (x, y) = (x as i32 + dx, y as i32 + dy);
                    if x < 0 || y < 0 || x >= wide as i32 || y >= high as i32 {
                        -2.0
                    } else {
                        v[y as usize * wide + x as usize]
                    }
                };
                v[*i] > 0.2 && (-1..=1).all(|dy| (-1..=1).all(|dx| near(dx, dy) <= v[*i]))
            })
            .map(|i| (v[i], i))
            .collect();
        tops.sort_by(|a, b| b.0.total_cmp(&a.0));
        tops.truncate(most);
        tops.iter()
            .map(|(_, i)| {
                let to = [x0 + (i % wide) as i32, y0 + (i / wide) as i32]
                    .map(|v| (f64::from(v) + 0.5) * k - 0.5);
                guess.moved([to[0] - middle[0], to[1] - middle[1]])
            })
            .collect()
    }
}

/// What is followed: its outline on a key frame, and where its point is known.
#[derive(Debug, Clone)]
pub struct Thing {
    pub how: How,
    /// The frame it is first shown on, counted from 0.
    pub from: usize,
    /// The point that is asked for, on that frame; it may lie beside the thing.
    pub point: P,
    /// What it is recognised by.
    pub outline: Vec<P>,
    /// When nobody said how it may change: whether it grows at all is found out.
    pub open: bool,
    /// Frames on which its point is known too.
    pub keys: Vec<(usize, P)>,
    /// Frames, first and last, on which it cannot be seen.
    pub hidden: Vec<[usize; 2]>,
}

/// One frame of a followed thing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub pose: Pose,
    pub alike: f64,
    pub seen: f64,
    pub off: f64,
    /// Found, not only guessed.
    pub sure: bool,
    /// How unsure its turn and its size are, for comparing frames.
    wide: [f64; 2],
}

impl Step {
    fn found(f: Fit) -> Self {
        Self { pose: f.pose, alike: f.alike, seen: f.seen, off: f.off, sure: true, wide: f.wide }
    }

    /// Where nothing was found.
    fn guess(pose: Pose) -> Self {
        Self { pose, alike: 0.0, seen: 0.0, off: f64::MAX, sure: false, wide: [f64::MAX; 2] }
    }

    fn known(pose: Pose) -> Self {
        Self { pose, alike: 1.0, seen: 1.0, off: 0.0, sure: true, wide: [1e-4; 2] }
    }
}

/// A followed thing: its poses, frame by frame.
#[derive(Debug, Clone)]
pub struct Followed {
    pub steps: Vec<Option<Step>>,
    /// The point in the thing's own places.
    pub point: P,
    /// Where a key was reached by following from another one: the frame and
    /// how many pixels beside it.
    pub missed: Vec<(usize, f64)>,
    first: Pose,
    /// The number of the first frame, for those who count from there.
    pub first_frame: usize,
    /// How it was found to change.
    pub how: How,
    /// For which part of the time between two frames the shutter was open, and
    /// how many pictures lie over each other instead of an even smear (0).
    pub shutter: (f64, usize),
    /// Another place on the key frame that looks almost the same: how far away
    /// and how alike, from 0 to 1.
    pub twin: Option<(f64, f64)>,
}

impl Followed {
    pub fn at(&self, frame: usize) -> Option<P> {
        Some(self.steps.get(frame)?.as_ref()?.pose.put(self.point))
    }

    /// The pose on the frame it was first shown on.
    pub fn base(&self) -> Pose {
        self.first
    }

    /// Where another point of the thing is, given on its first key frame.
    pub fn other(&self, point: P, frame: usize) -> Option<P> {
        let own = self.first.back()?.put(point);
        Some(self.steps.get(frame)?.as_ref()?.pose.put(own))
    }
}

/// Follows a thing through all frames. `get` gives a frame's sizes; the
/// frames are gone through one after another, away from each key and back.
/// `ground` are points followed all over the picture: with them a large thing
/// is told from what moves in front of it.
pub fn follow(
    count: usize,
    get: &(dyn Fn(usize) -> Option<Sizes> + Sync),
    thing: &Thing,
    ground: Option<&Points>,
) -> Option<Followed> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &thing.outline {
        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k])));
    }
    let middle = [0, 1].map(|k| (lo[k] + hi[k]) / 2.0);
    let half = [0, 1].map(|k| (hi[k] - lo[k]) / 2.0);
    let unit = crate::geo::long(half).max(2.0);
    let first = Pose([[unit, 0.0, middle[0]], [0.0, unit, middle[1]], [0.0, 0.0, 1.0]]);
    let own: Vec<P> = thing
        .outline
        .iter()
        .map(|p| [(p[0] - middle[0]) / unit, (p[1] - middle[1]) / unit])
        .collect();
    // The outline is drawn by hand: a rim outside of it counts too, what does
    // not move along is left out later.
    let rim = 2.5 / unit;
    let edge = own.clone();
    let inside = move |p: P| {
        if contains(&edge, p) {
            return 1.0;
        }
        let off =
            crate::geo::pieces(&edge, true).map(|(a, b)| beside(p, a, b)).fold(f64::MAX, f64::min);
        if off < rim { 0.5 } else { 0.0 }
    };
    let start = get(thing.from)?;
    let point = first.back()?.put(thing.point);
    let look = Look::new(&start, &first, half.map(|v| v / unit), unit, point, &inside);
    let twin = if ground.is_none() { look.twin(&start, &first, unit) } else { None };
    let mut run = Run {
        get,
        thing,
        point,
        steps: vec![None; count],
        looks: vec![(thing.from, look)],
        round: vec![None; count],
        how: thing.how,
        own,
        trust: vec![1.0; ground.map_or(0, |g| g.tracks.len())],
        ground,
        held: 0,
        missed: Vec::new(),
        given: vec![(thing.from, first)],
        first,
        twin,
    };
    run.steps[thing.from] = Some(Step::known(first));
    run.keep(thing.from, &start);
    let mut keys: Vec<(usize, P)> =
        thing.keys.iter().filter(|k| k.0 != thing.from && k.0 < count).copied().collect();
    keys.sort_by_key(|k| k.0);
    // Forward from key to key, then on to the end; the same backward.
    for way in [1i64, -1] {
        let mut at = thing.from;
        let ahead: Vec<(usize, P)> = if way > 0 {
            keys.iter().filter(|k| k.0 > thing.from).copied().collect()
        } else {
            keys.iter().rev().filter(|k| k.0 < thing.from).copied().collect()
        };
        for (frame, p) in ahead {
            run.go(at, frame, way);
            run.keyed(frame, p, at)?;
            let there = run.steps.clone();
            run.go(frame, at, -way);
            run.blended(at, frame, &there);
            at = frame;
        }
        run.go(at, if way > 0 { count - 1 } else { 0 }, way);
    }
    let by = run.polished();
    run.bridged();
    run.honest();
    Some(Followed {
        steps: run.steps,
        point,
        missed: run.missed,
        first,
        first_frame: 0,
        how: run.how,
        shutter: (by.open, by.ghosts),
        twin,
    })
}

/// By how much a thing turned and grew from one pose to another; the size as a
/// logarithm.
fn changed(from: &Pose, to: &Pose) -> (f64, f64) {
    let ends = |p: &Pose| {
        let o = p.put([0.0, 0.0]);
        (crate::geo::sub(p.put([0.5, 0.0]), o), crate::geo::sub(p.put([0.0, 0.5]), o))
    };
    let ((ax, ay), (bx, by)) = (ends(from), ends(to));
    let cross = |a: P, b: P| a[0] * b[1] - a[1] * b[0];
    let size = (cross(bx, by) / cross(ax, ay)).abs().sqrt();
    let turn =
        (cross(ax, bx) + cross(ay, by)).atan2(crate::geo::dot(ax, bx) + crate::geo::dot(ay, by));
    (turn, size.max(1e-9).ln())
}

/// Whether a thing can have changed so much in so many frames.
fn usual(from: &Pose, to: &Pose, frames: usize) -> bool {
    let (turn, size) = changed(from, to);
    let n = 1.0 + (frames as f64).min(12.0) / 3.0;
    size.is_finite() && size.abs() < 0.1 * n && turn.abs() < 0.3 * n
}

/// How far a place lies from a straight piece.
fn beside(p: P, a: P, b: P) -> f64 {
    let (on, to) = (crate::geo::sub(b, a), crate::geo::sub(p, a));
    let t = (crate::geo::dot(on, to) / crate::geo::dot(on, on).max(1e-12)).clamp(0.0, 1.0);
    crate::geo::far(p, crate::geo::mix(a, b, t))
}

pub fn contains(outline: &[P], p: P) -> bool {
    crate::geo::pieces(outline, true).fold(false, |on, (a, b)| {
        let cross = (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
        on != cross
    })
}

/// How large a thing is, as a logarithm, and how fast it grows: followed as
/// steadily as what is measured allows (Kalman's filter).
struct Grows {
    x: [f64; 2],
    p: [[f64; 2]; 2],
}

impl Grows {
    fn new() -> Self {
        Self { x: [0.0; 2], p: [[1e-8, 0.0], [0.0, 1e-4]] }
    }

    /// One frame on: by how much it is larger there.
    fn on(&mut self) -> f64 {
        const Q: f64 = 0.0012 * 0.0012;
        let p = self.p;
        let a = p[0][0] + 2.0 * p[0][1] + p[1][1] + Q / 3.0;
        let b = p[0][1] + p[1][1] + Q / 2.0;
        self.p = [[a, b], [b, p[1][1] + Q]];
        self.x[0] += self.x[1];
        self.x[1]
    }

    /// It was measured to be larger by this than expected: how much of it is
    /// believed.
    fn seen(&mut self, more: f64, doubt: f64, clear: bool) -> f64 {
        if clear && more.abs() > 4.0 * (self.p[0][0] + doubt * doubt).sqrt() {
            // It does something new.
            self.p = [[0.01, 0.0], [0.0, 0.0025]];
        }
        let (p, s) = (self.p, self.p[0][0] + doubt * doubt);
        let k = [p[0][0] / s, p[1][0] / s];
        self.x = [self.x[0] + k[0] * more, self.x[1] + k[1] * more];
        self.p = [
            [p[0][0] * (1.0 - k[0]), p[0][1] * (1.0 - k[0])],
            [p[1][0] - k[1] * p[0][0], p[1][1] - k[1] * p[0][1]],
        ];
        k[0] * more
    }
}

struct Run<'a> {
    get: &'a (dyn Fn(usize) -> Option<Sizes> + Sync),
    thing: &'a Thing,
    how: How,
    /// Its outline in its own places.
    own: Vec<P>,
    /// Points followed all over the picture, and how much each is trusted to
    /// lie on the thing.
    ground: Option<&'a Points>,
    trust: Vec<f64>,
    point: P,
    steps: Vec<Option<Step>>,
    /// How it looked on frames where it is known, with their numbers.
    looks: Vec<(usize, Look)>,
    /// What lies round the thing in each frame, at its finest size; frames
    /// that take too much room are read again when they are needed.
    round: Vec<Option<Kept>>,
    held: usize,
    missed: Vec<(usize, f64)>,
    /// Its pose on each key frame, as it was said.
    given: Vec<(usize, Pose)>,
    first: Pose,
    twin: Option<(f64, f64)>,
}

impl Run<'_> {
    fn keep(&mut self, frame: usize, is: &Sizes) {
        const MOST: usize = 300 << 20;
        if let Some(s) = self.steps[frame] {
            self.held -= self.round[frame].take().map_or(0, |k| k.c.len());
            let one = Kept::of(&Part::round(is, &s.pose, &self.looks[0].1.all[0]));
            if self.held + one.c.len() < MOST {
                self.held += one.c.len();
                self.round[frame] = Some(one);
            }
        }
    }

    /// What lies round the thing in a frame.
    fn about(&self, frame: usize) -> Option<Part<'static>> {
        if let Some(k) = &self.round[frame] {
            return Some(k.back());
        }
        if self.hidden(frame) {
            return None;
        }
        let s = self.steps[frame]?;
        Some(Part::round(&(self.get)(frame)?, &s.pose, &self.looks[0].1.all[0]))
    }

    fn hidden(&self, frame: usize) -> bool {
        self.thing.hidden.iter().any(|h| (h[0]..=h[1]).contains(&frame))
    }

    /// How far two poses lie apart, on the thing and at its point.
    fn apart(&self, a: &Pose, b: &Pose) -> f64 {
        let ends = [[-0.7, -0.7], [0.7, -0.7], [0.7, 0.7], [-0.7, 0.7], [0.0, 0.0]];
        ends.iter().map(|p| crate::geo::far(a.put(*p), b.put(*p))).fold(0.0, f64::max)
    }

    /// Where most of the thing's ground went between two frames, whatever
    /// moves in front of it.
    fn led(&mut self, seen: (usize, Pose), at: usize) -> Option<Pose> {
        let all = self.ground?;
        let back = seen.1.back()?;
        let mut which = Vec::new();
        let mut pairs = Vec::new();
        for (k, t) in all.tracks.iter().enumerate() {
            if let (Some(a), Some(b)) = (t.on(seen.0), t.on(at))
                && contains(&self.own, back.put(a))
            {
                which.push(k);
                pairs.push((a, b));
            }
        }
        if pairs.len() < 8 {
            return None;
        }
        let weight: Vec<f64> = which.iter().map(|k| self.trust[*k]).collect();
        let how = if pairs.len() < 14 && self.how == How::Flat { How::Tilt } else { self.how };
        let near = (all.size[0].max(all.size[1]) as f64 / 900.0).max(1.0);
        let found = crate::tracks::agreed(&pairs, &weight, how, near)?;
        if found.covers < 0.3 {
            return None;
        }
        for (k, own) in which.iter().zip(&found.own) {
            let t = &mut self.trust[*k];
            *t = if *own { (*t + 0.4).min(5.0) } else { (*t * 0.5).max(0.05) };
        }
        Some(found.pose.of(&seen.1))
    }

    /// Follows from a known frame up to another one, without touching known
    /// ones on the way.
    fn go(&mut self, from: usize, to: usize, way: i64) {
        let Some(start) = self.steps[from] else { return };
        let key = self.looks.iter().min_by_key(|l| l.0.abs_diff(from)).map_or(0, |l| l.0);
        let Some(mut strong) = self.looks.iter().find(|l| l.0 == key).map(|l| l.1.clone()) else {
            return;
        };
        let mut recent = strong.clone();
        let mut ready: std::collections::VecDeque<Option<Sizes>> =
            std::collections::VecDeque::new();
        let (mut was, mut before) = (start.pose, None::<Pose>);
        let mut lost = 0usize;
        let mut at = from;
        let mut grows = Grows::new();
        let mut seen = (from, start.pose);
        while at != to {
            at = (at as i64 + way) as usize;
            if at == to && self.looks.iter().any(|l| l.0 == to) {
                break;
            }
            let guess = match before {
                Some(b) if lost == 0 => {
                    let (a, b) = (was.put([0.0, 0.0]), b.put([0.0, 0.0]));
                    was.moved([a[0] - b[0], a[1] - b[1]])
                }
                _ => was,
            };
            let guess = if self.how == How::Size {
                guess.of(&Pose::small(&[0.0, 0.0, 0.0, grows.on()]))
            } else {
                guess
            };
            if ready.is_empty() {
                let many = at.abs_diff(to).min(5) + 1;
                ready.extend(shared(many, |k| {
                    let f = (at as i64 + way * k as i64) as usize;
                    if self.hidden(f) { None } else { (self.get)(f) }
                }));
            }
            let is = ready.pop_front().flatten();
            let Some(is) = is else {
                self.steps[at] = Some(Step::guess(guess));
                (was, before, lost) = (guess, None, lost + 1);
                continue;
            };
            let speed =
                before.map_or(0.0, |b| crate::geo::far(was.put([0.0, 0.0]), b.put([0.0, 0.0])));
            // Right after a key nothing is known of its speed yet.
            let new = if before.is_none() && lost == 0 {
                0.04 * is.0[0].w.max(is.0[0].h) as f64
            } else {
                0.0
            };
            let mut reach = 18.0 + 1.5 * speed + 40.0 * lost as f64 + new;
            if let Some((far, _)) = self.twin.filter(|_| lost == 0) {
                // Not over to what looks the same.
                reach = reach.min((0.5 * far).max(12.0) + speed);
            }
            let how = self.how.plain();
            if let Some(led) = self.led(seen, at) {
                // The points lead; how it looked on the key says it exactly.
                let f = strong.exact(&is, how, led);
                let best = if f.alike > 0.5 && self.apart(&f.pose, &led) < 2.5 {
                    f
                } else {
                    Fit { pose: led, ..f }
                };
                self.steps[at] = Some(Step {
                    seen: best.seen.max(0.3),
                    ..Step::found(Fit { off: best.off.min(1.0), ..best })
                });
                self.keep(at, &is);
                (before, was, lost, seen) =
                    (if lost == 0 { Some(was) } else { None }, best.pose, 0, (at, best.pose));
                continue;
            }
            let coarse = strong.all.len() - 1;
            let mut tries = vec![guess];
            if before.is_some() {
                let back = sub(was.put([0.0, 0.0]), guess.put([0.0, 0.0]));
                tries.push(guess.moved(back));
            }
            let by = if lost > 0 { &strong } else { &recent };
            tries.extend(by.looked(&is, &guess, reach, if lost > 0 { 10 } else { 4 }));
            let worth = |f: &Fit| {
                let away = self.apart(&f.pose, &guess) / reach;
                f.worth() - 0.06 * away * away
            };
            // All of them roughly, then the best few exactly.
            let best = if before.is_none() { 4 } else { 2 };
            let mut rough =
                shared(tries.len(), |i| by.laid(&is, how, tries[i], coarse, 1.min(coarse)));
            rough.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
            let mut few: Vec<Pose> = Vec::new();
            for f in &rough {
                if few.len() < best && few.iter().all(|p| self.apart(p, &f.pose) > 1.0) {
                    few.push(f.pose);
                }
            }
            let found = shared(few.len(), |i| by.exact(&is, how, few[i]));
            let Some(one) = found.into_iter().max_by(|a, b| worth(a).total_cmp(&worth(b))) else {
                return;
            };
            // Laid on once more with how it looked where it is known, so that
            // small mistakes do not add up.
            let last = was;
            let sure = |f: &Fit| {
                f.alike > 0.72 && f.seen > 0.4 && f.told > TOLD && usual(&last, &f.pose, lost)
            };
            let two = strong.exact(
                &is,
                how,
                strong.laid(&is, how, one.pose, 1.min(coarse), 1.min(coarse)).pose,
            );
            let same = self.apart(&two.pose, &one.pose) < 1.5 + 0.02 * lost as f64;
            let mut best =
                if sure(&two) && same && two.worth() > one.worth() - 0.2 { two } else { one };
            if lost > 0 && !(sure(&two) && same) || !sure(&best) {
                self.steps[at] =
                    Some(Step { alike: best.alike, seen: best.seen, ..Step::guess(guess) });
                (was, before, lost) = (guess, None, lost + 1);
                continue;
            }
            if self.how == How::Size {
                let free = strong.exact(&is, How::Size, best.pose);
                let clear = 1.0 - free.alike < 0.7 * (1.0 - best.alike);
                let more = grows.seen(
                    changed(&best.pose, &free.pose).1,
                    0.004 + 4.0 * free.wide[1],
                    clear,
                );
                if more.abs() > 1e-4 {
                    let sized =
                        strong.exact(&is, how, best.pose.of(&Pose::small(&[0.0, 0.0, 0.0, more])));
                    if sized.worth() > best.worth() - 0.05 {
                        best = sized;
                    }
                }
            }
            self.steps[at] = Some(Step::found(best));
            self.keep(at, &is);
            if best.alike > 0.85 && best.told > 0.3 && strong.lacks() {
                strong.grown(&is, &best.pose);
                recent.grown(&is, &best.pose);
                for l in self.looks.iter_mut().filter(|l| l.0 == key) {
                    l.1 = strong.clone();
                }
                if self.looks[0].0 != key {
                    self.looks[0].1.grown(&is, &best.pose);
                }
            }
            (before, was, lost, seen) =
                (if lost == 0 { Some(was) } else { None }, best.pose, 0, (at, best.pose));
            // The recent look goes slowly with the thing.
            if best.seen > 0.8 {
                let now = strong.again(&is, &best.pose);
                for (old, new) in recent.all.iter_mut().zip(&now.all) {
                    for c in 0..3 {
                        let both = old.c[c].iter_mut().zip(&new.c[c]).zip(&new.known);
                        both.filter(|(_, k)| **k).for_each(|((o, n), _)| *o += 0.3 * (n - *o));
                    }
                }
            }
        }
    }

    /// Takes the word of a key: the point lies there.
    fn keyed(&mut self, frame: usize, p: P, from: usize) -> Option<()> {
        let pose = self.steps[frame].or(self.steps[from])?.pose;
        let was = pose.put(self.point);
        let by = [p[0] - was[0], p[1] - was[1]];
        if self.steps[frame].is_some_and(|s| s.sure) {
            self.missed.push((frame, crate::geo::long(by)));
        }
        let pose = pose.moved(by);
        self.given.push((frame, pose));
        self.steps[frame] = Some(Step::known(pose));
        if !self.hidden(frame) {
            let is = (self.get)(frame)?;
            self.looks.push((frame, self.looks[0].1.again(&is, &pose)));
            self.looks[0].1.grown(&is, &pose);
            self.keep(frame, &is);
        }
        Some(())
    }

    /// How far off each place may be. The grain alone promises too much: on
    /// clips whose truth is known the usual error was four times that, and what
    /// lies far from the middle errs with the measured size too.
    fn honest(&mut self) {
        let far = if self.how == How::Size { 0.004 * crate::geo::long(self.point) } else { 0.0 };
        for s in self.steps.iter_mut().flatten().filter(|s| s.sure) {
            let unit = crate::geo::far(s.pose.put([0.5, 0.0]), s.pose.put([-0.5, 0.0]));
            s.off = (4.0 * s.off).hypot(0.1).hypot(far * unit);
        }
        for (frame, _) in &self.given {
            if let Some(s) = &mut self.steps[*frame] {
                s.off = 0.0;
            }
        }
    }

    /// Between two keys both ways count, the nearer one more.
    fn blended(&mut self, a: usize, b: usize, there: &[Option<Step>]) {
        for i in a.min(b) + 1..a.max(b) {
            let (Some(x), Some(y)) = (there[i], self.steps[i]) else { continue };
            let t = i.abs_diff(a) as f64 / a.abs_diff(b) as f64;
            let t = t * t * (3.0 - 2.0 * t);
            self.steps[i] = Some(match (x.sure, y.sure) {
                (true, false) => x,
                (false, true) => y,
                _ => Step {
                    pose: x.pose.toward(&y.pose, t),
                    alike: x.alike.min(y.alike),
                    seen: x.seen.min(y.seen),
                    off: x.off.max(y.off),
                    wide: [x.wide[0].max(y.wide[0]), x.wide[1].max(y.wide[1])],
                    // Both are sure but do not agree.
                    sure: x.sure && self.apart(&x.pose, &y.pose) < 6.0,
                },
            });
        }
    }

    /// Where it was not found it goes evenly from where it was last seen to
    /// where it is seen again, as fast at both ends as it was going there.
    fn bridged(&mut self) {
        let sure: Vec<usize> =
            (0..self.steps.len()).filter(|i| self.steps[*i].is_some_and(|s| s.sure)).collect();
        for pair in sure.windows(2).filter(|p| p[1] - p[0] > 1) {
            let [a, b] = [pair[0], pair[1]];
            let pose =
                |i: usize| self.steps.get(i).copied().flatten().filter(|s| s.sure).map(|s| s.pose);
            let (Some(from), Some(to)) = (pose(a), pose(b)) else { continue };
            let middle = |p: Pose| p.put([0.0, 0.0]);
            let speed = |x: Option<Pose>, y: Option<Pose>| match (x, y) {
                (Some(x), Some(y)) => crate::geo::sub(middle(y), middle(x)),
                _ => {
                    crate::geo::mul(crate::geo::sub(middle(to), middle(from)), 1.0 / (b - a) as f64)
                }
            };
            let (go, come) =
                (speed(a.checked_sub(1).and_then(pose), Some(from)), speed(Some(to), pose(b + 1)));
            let long = (b - a) as f64;
            for (i, step) in self.steps.iter_mut().enumerate().take(b).skip(a + 1) {
                let t = (i - a) as f64 / long;
                let even = from.toward(&to, t);
                let (t2, t3) = (t * t, t * t * t);
                let k = [
                    2.0 * t3 - 3.0 * t2 + 1.0,
                    (t3 - 2.0 * t2 + t) * long,
                    3.0 * t2 - 2.0 * t3,
                    (t3 - t2) * long,
                ];
                let (p, q) = (middle(from), middle(to));
                let want =
                    [0, 1].map(|j| k[0] * p[j] + k[1] * go[j] + k[2] * q[j] + k[3] * come[j]);
                let by = crate::geo::sub(want, middle(even));
                if let Some(s) = step {
                    s.pose = even.moved(by);
                }
            }
        }
    }
}
