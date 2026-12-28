//! A picture said by another one of the same shot: where each part of it was
//! there, and what is new. That takes a third of the room of the picture
//! itself, and any picture is still there after reading two.
//!
//! Pictures are taken apart into blocks of 16 × 16. The parts that are new are
//! put beside each other into one picture, which is a JPEG like all others;
//! where something was there before, it holds the difference around grey.

use crate::jpeg::{self, Plane, Writer};
use crate::picture::{Planes, half};
use crate::pool;
use crate::wide::wide;

/// The sides of a block, in brightness and in the colours.
const BLOCK: usize = 16;
const HALF: usize = BLOCK / 2;
/// Nothing is looked for further away than this, in half pixels.
const FAR: i32 = 126;
/// A move that differs from the one of the block before costs room itself: it
/// has to be so much better.
const TURN: u32 = 48;
/// A part that is new costs room as well.
const NEW: u32 = 160;
/// Blocks that differ no more than this, on the whole and in one place, are
/// the same.
const SAME: (u32, u8) = (330, 9);

/// Half a pixel to the right, and down.
type Move = [i32; 2];

/// What is said of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// As it was there.
    Same = 0,
    /// As it was there, and a difference.
    Changed = 1,
    /// All of it is new.
    New = 2,
}

/// The planes of a picture, and how wide they are.
#[derive(Clone, Copy)]
struct Of<'a> {
    all: &'a [u8],
    w: usize,
    h: usize,
}

impl Of<'_> {
    fn y(p: &Planes) -> Of<'_> {
        let [w, h] = p.size.map(|n| n as usize);
        Of { all: &p.y, w, h }
    }

    fn colours(p: &Planes) -> [Of<'_>; 2] {
        let [w, h] = half(p.size).map(|n| n as usize);
        [&p.u, &p.v].map(|all| Of { all, w, h })
    }
}

/// So many blocks beside and below each other.
fn blocks(size: [u32; 2]) -> [usize; 2] {
    size.map(|n| (n as usize).div_ceil(BLOCK))
}

/// Cuts a block out. Beyond the edge the last pixels go on.
#[inline(always)]
fn cut<const N: usize, const A: usize>(p: Of, x: usize, y: usize) -> [u8; A] {
    let mut out = [0; A];
    for (r, out) in out.as_chunks_mut::<N>().0.iter_mut().enumerate() {
        let from = (y + r).min(p.h - 1) * p.w;
        let row = &p.all[from..from + p.w];
        if let Some(row) = row.get(x..).and_then(|r| r.first_chunk::<N>()) {
            *out = *row;
        } else {
            for (i, out) in out.iter_mut().enumerate() {
                *out = row[(x + i).min(p.w - 1)];
            }
        }
    }
    out
}

/// The block that lies `by` half pixels from there. In between two pixels it
/// is their mean.
#[inline(always)]
fn moved<const N: usize, const A: usize>(p: Of, x: usize, y: usize, by: Move) -> [u8; A] {
    let at = |from: usize, by: i32, end: usize| {
        (from as i32 + (by >> 1)).clamp(0, end.saturating_sub(1) as i32) as usize
    };
    let (x, y) = (at(x, by[0], p.w), at(y, by[1], p.h));
    let mean = |a: [u8; A], b: [u8; A]| -> [u8; A] {
        std::array::from_fn(|i| ((u16::from(a[i]) + u16::from(b[i]) + 1) >> 1) as u8)
    };
    match (by[0] & 1 == 1, by[1] & 1 == 1) {
        (false, false) => cut::<N, A>(p, x, y),
        (true, false) => mean(cut::<N, A>(p, x, y), cut::<N, A>(p, x + 1, y)),
        (false, true) => mean(cut::<N, A>(p, x, y), cut::<N, A>(p, x, y + 1)),
        (true, true) => mean(
            mean(cut::<N, A>(p, x, y), cut::<N, A>(p, x + 1, y)),
            mean(cut::<N, A>(p, x, y + 1), cut::<N, A>(p, x + 1, y + 1)),
        ),
    }
}

/// The same way in the colours, which are half as large.
#[inline(always)]
fn less(by: Move) -> Move {
    by.map(|n| (n >> 1) | (n & 1))
}

/// How much two blocks differ.
#[inline(always)]
fn apart<const A: usize>(a: &[u8; A], b: &[u8; A]) -> u32 {
    let mut sum = 0u32;
    for (a, b) in a.iter().zip(b) {
        sum += u32::from(a.abs_diff(*b));
    }
    sum
}

/// The most that one place differs.
#[inline(always)]
fn worst<const A: usize>(a: &[u8; A], b: &[u8; A]) -> u8 {
    let mut most = 0u8;
    for (a, b) in a.iter().zip(b) {
        most = most.max(a.abs_diff(*b));
    }
    most
}

/// How much there is in a block: how far it is from being one grey.
#[inline(always)]
fn busy(a: &[u8; BLOCK * BLOCK]) -> u32 {
    let mean = (a.iter().map(|v| u32::from(*v)).sum::<u32>() / a.len() as u32) as u8;
    apart(a, &[mean; BLOCK * BLOCK])
}

/// A quarter of the size, for looking far with little work.
fn little(p: Of) -> (Vec<u8>, usize, usize) {
    let (w, h) = (p.w.div_ceil(4), p.h.div_ceil(4));
    let mut out = pool::take(w * h);
    for (y, out) in out.chunks_exact_mut(w).enumerate() {
        let rows = [0, 1, 2, 3].map(|r| {
            let from = (y * 4 + r).min(p.h - 1) * p.w;
            &p.all[from..from + p.w]
        });
        for (x, out) in out.iter_mut().enumerate() {
            let mut sum = 0u16;
            for row in rows {
                for i in 0..4 {
                    sum += u16::from(row[(x * 4 + i).min(p.w - 1)]);
                }
            }
            *out = ((sum + 8) >> 4) as u8;
        }
    }
    (out, w, h)
}

wide! {
/// Where each block was, and what is to be said of it.
fn find(p: &Planes, on: &Planes) -> Vec<(How, Move)> {
    let (of, from) = (Of::y(p), Of::y(on));
    let (of_colours, from_colours) = (Of::colours(p), Of::colours(on));
    let ((a, aw, ah), (b, bw, bh)) = (little(of), little(from));
    let (far, far_from) = (Of { all: &a, w: aw, h: ah }, Of { all: &b, w: bw, h: bh });
    let [across, down] = blocks(p.size);
    let mut all: Vec<(How, Move)> = Vec::with_capacity(across * down);
    // In quarters of the size, for the blocks beside and above.
    let mut wide: Vec<Move> = vec![[0; 2]; across * down];
    let edge = [(p.size[0] as i32) * 2, (p.size[1] as i32) * 2];
    for i in 0..across * down {
        let (bx, by) = (i % across, i / across);
        let (x, y) = (bx * BLOCK, by * BLOCK);
        let near = |all: &dyn Fn(usize) -> Move| {
            let left = if bx > 0 { all(i - 1) } else { [0; 2] };
            let above = if by > 0 { all(i - across) } else { left };
            let right = if by > 0 && bx + 1 < across { all(i - across + 1) } else { above };
            [left, above, right]
        };
        // From far away, where a block is 8 × 8 with a little around it.
        let small: [u8; 64] = {
            let (x, y) = ((x / 4).saturating_sub(2), (y / 4).saturating_sub(2));
            cut::<8, 64>(far, x, y)
        };
        let (sx, sy) = ((x / 4).saturating_sub(2) as i32, (y / 4).saturating_sub(2) as i32);
        let try_far = |m: Move| -> u32 {
            let (x, y) = (sx + m[0], sy + m[1]);
            if x < 0 || y < 0 || x + 8 > bw as i32 || y + 8 > bh as i32 {
                return u32::MAX;
            }
            apart(&small, &cut::<8, 64>(far_from, x as usize, y as usize))
        };
        let mut best = ([0; 2], try_far([0; 2]));
        for m in near(&|i| wide[i]) {
            let much = try_far(m);
            if much < best.1 {
                best = (m, much);
            }
        }
        for step in [6, 3, 2, 1] {
            let mid = best.0;
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let m = [mid[0] + dx * step, mid[1] + dy * step];
                if m[0].abs() * 8 > FAR || m[1].abs() * 8 > FAR {
                    continue;
                }
                let much = try_far(m);
                if much < best.1 {
                    best = (m, much);
                }
            }
        }
        wide[i] = best.0;
        // Close by, first in whole pixels.
        let block: [u8; BLOCK * BLOCK] = cut::<BLOCK, { BLOCK * BLOCK }>(of, x, y);
        let around = near(&|i| all[i].1);
        let try_near = |m: Move| -> (u32, [u8; BLOCK * BLOCK]) {
            let (l, t) = (x as i32 * 2 + m[0], y as i32 * 2 + m[1]);
            let size = BLOCK as i32 * 2;
            // Part of a block at the edge may lie outside, as it does itself.
            let out = l < 0
                || t < 0
                || (l + size > edge[0] && m[0] > 0)
                || (t + size > edge[1] && m[1] > 0);
            if out || m[0].abs() > FAR || m[1].abs() > FAR {
                return (u32::MAX, [0; BLOCK * BLOCK]);
            }
            let there = moved::<BLOCK, { BLOCK * BLOCK }>(from, x, y, m);
            (apart(&block, &there) + if m == around[0] { 0 } else { TURN }, there)
        };
        let mut best = ([0; 2], try_near([0; 2]));
        let far = wide[i].map(|n| n * 8);
        for m in around.into_iter().chain([far]) {
            if m == best.0 {
                continue;
            }
            let much = try_near(m);
            if much.0 < best.1.0 {
                best = (m, much);
            }
        }
        for (step, times) in [(4, 3), (2, 4), (1, 1)] {
            for _ in 0..times {
                // Good enough: it will be taken as it is.
                if best.1.0 < SAME.0 / 2 {
                    break;
                }
                let mid = best.0;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let m = [mid[0] + dx * step, mid[1] + dy * step];
                    let much = try_near(m);
                    if much.0 < best.1.0 {
                        best = (m, much);
                    }
                }
                if best.0 == mid {
                    break;
                }
            }
        }
        let (way, (much, there)) = best;
        let much = if way == around[0] { much } else { much - TURN };
        // The colours decide with it whether it is the same.
        let mut colours = (0, 0);
        for (of, from) in of_colours.into_iter().zip(from_colours) {
            let a = cut::<HALF, { HALF * HALF }>(of, x / 2, y / 2);
            let b = moved::<HALF, { HALF * HALF }>(from, x / 2, y / 2, less(way));
            colours = (colours.0 + apart(&a, &b), colours.1.max(worst(&a, &b)));
        }
        let same = much + colours.0 <= SAME.0 && worst(&block, &there).max(colours.1) <= SAME.1;
        let how = match () {
            () if same => How::Same,
            () if much > busy(&block) + NEW => How::New,
            () => How::Changed,
        };
        all.push((how, if how == How::New { around[0] } else { way }));
    }
    pool::give(a);
    pool::give(b);
    all
}
}

wide! {
/// What has changed so little that nothing of it would be written stays the
/// same.
fn clear(p: &Planes, on: &Planes, by: &Writer, all: &mut [(How, Move)]) {
    let across = blocks(p.size)[0];
    let (of, from) = (Of::y(p), Of::y(on));
    let (of_colours, from_colours) = (Of::colours(p), Of::colours(on));
    for (i, (how, way)) in all.iter_mut().enumerate() {
        if *how != How::Changed {
            continue;
        }
        let (x, y) = (i % across * BLOCK, i / across * BLOCK);
        let mut a = cut::<BLOCK, { BLOCK * BLOCK }>(of, x, y);
        less_by(&mut a, &moved::<BLOCK, { BLOCK * BLOCK }>(from, x, y, *way));
        let plane = Plane { size: [BLOCK as u32; 2], all: &a };
        let mut nothing = true;
        for k in 0..4 {
            nothing &= nothing && by.is_nothing(plane, k % 2, k / 2, 0);
        }
        for k in 0..2 {
            let mut a = cut::<HALF, { HALF * HALF }>(of_colours[k], x / 2, y / 2);
            let there = moved::<HALF, { HALF * HALF }>(from_colours[k], x / 2, y / 2, less(*way));
            less_by(&mut a, &there);
            let plane = Plane { size: [HALF as u32; 2], all: &a };
            nothing &= nothing && by.is_nothing(plane, 0, 0, 1);
        }
        if nothing {
            *how = How::Same;
        }
    }
}
}

wide! {
/// The parts that are new or changed, beside each other: their planes.
fn rest(p: &Planes, on: &Planes, all: &[(How, Move)]) -> Option<([u32; 2], [Vec<u8>; 3])> {
    let some = all.iter().filter(|b| b.0 != How::Same).count();
    if some == 0 {
        return None;
    }
    let across = blocks(p.size)[0];
    let size = [(across.min(some) * BLOCK) as u32, (some.div_ceil(across) * BLOCK) as u32];
    let small = half(size);
    let mut out = [size, small, small].map(|[w, h]| {
        let mut v = pool::take((w * h) as usize);
        v.fill(128);
        v
    });
    let (of, from) = (Of::y(p), Of::y(on));
    let (of_colours, from_colours) = (Of::colours(p), Of::colours(on));
    let mut n = 0;
    for (i, (how, way)) in all.iter().enumerate() {
        if *how == How::Same {
            continue;
        }
        let (x, y) = (i % across * BLOCK, i / across * BLOCK);
        let (tx, ty) = (n % across * BLOCK, n / across * BLOCK);
        n += 1;
        let mut a = cut::<BLOCK, { BLOCK * BLOCK }>(of, x, y);
        if *how == How::Changed {
            less_by(&mut a, &moved::<BLOCK, { BLOCK * BLOCK }>(from, x, y, *way));
        }
        lay::<BLOCK, { BLOCK * BLOCK }>(&a, &mut out[0], size[0] as usize, tx, ty);
        for k in 0..2 {
            let mut a = cut::<HALF, { HALF * HALF }>(of_colours[k], x / 2, y / 2);
            if *how == How::Changed {
                let there = moved::<HALF, { HALF * HALF }>(from_colours[k], x / 2, y / 2, less(*way));
                less_by(&mut a, &there);
            }
            lay::<HALF, { HALF * HALF }>(&a, &mut out[k + 1], small[0] as usize, tx / 2, ty / 2);
        }
    }
    Some((size, out))
}
}

/// What differs, around grey.
#[inline(always)]
fn less_by<const A: usize>(a: &mut [u8; A], b: &[u8; A]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a = (i16::from(*a) - i16::from(*b) + 128).clamp(0, 255) as u8;
    }
}

#[inline(always)]
fn more_by<const A: usize>(a: &mut [u8; A], b: &[u8; A]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a = (i16::from(*a) + i16::from(*b) - 128).clamp(0, 255) as u8;
    }
}

/// Puts a block into a plane; what is beyond its edges is left out.
#[inline(always)]
fn lay<const N: usize, const A: usize>(b: &[u8; A], to: &mut [u8], w: usize, x: usize, y: usize) {
    let h = to.len() / w;
    let much = N.min(w - x);
    for (r, row) in b.as_chunks::<N>().0.iter().enumerate().take(h.saturating_sub(y)) {
        let at = (y + r) * w + x;
        match to[at..at + much].first_chunk_mut::<N>() {
            Some(to) => *to = *row,
            None => to[at..at + much].copy_from_slice(&row[..much]),
        }
    }
}

/// How the blocks are written: what is said of them, whether they come from
/// the same way as the one before, and how many like that there are.
fn say(all: &[(How, Move)], out: &mut Vec<u8>) {
    let (mut i, mut before) = (0, [0; 2]);
    while i < all.len() {
        let (how, way) = all[i];
        let same = way == before || how == How::New;
        let mut n = 1;
        if same {
            let like = |b: &(How, Move)| b.0 == how && (b.1 == before || how == How::New);
            n += all[i + 1..].iter().take(31).take_while(|b| like(b)).count();
        }
        out.push(how as u8 | u8::from(!same) << 2 | ((n - 1) as u8) << 3);
        if !same {
            out.extend(way.map(|n| n as i8 as u8));
            before = way;
        }
        i += n;
    }
}

/// The other way round. None when that is not what [`say`] wrote.
fn heard(mut b: &[u8], count: usize) -> Option<Vec<(How, Move)>> {
    let (mut all, mut way) = (Vec::with_capacity(count), [0; 2]);
    while all.len() < count {
        let (first, rest) = b.split_first()?;
        b = rest;
        if first & 4 != 0 {
            let (two, rest) = b.split_first_chunk::<2>()?;
            way = two.map(|n| i32::from(n as i8));
            b = rest;
        }
        let how = match first & 3 {
            0 => How::Same,
            1 => How::Changed,
            _ => How::New,
        };
        all.extend(std::iter::repeat_n((how, way), usize::from(first >> 3) + 1));
    }
    (all.len() == count && b.is_empty()).then_some(all)
}

/// Whether another scene begins between two pictures: how much of the light
/// there is of each kind changes at once. What only moves keeps its light.
pub fn is_cut(a: &Planes, b: &Planes) -> bool {
    let kinds = |p: &Planes| {
        let mut n = [0i32; 32];
        // One in seven is enough, and never the same column twice.
        p.y.iter().step_by(7).for_each(|v| n[usize::from(*v >> 3)] += 1);
        n
    };
    let far: i32 = kinds(a).iter().zip(kinds(b)).map(|(a, b)| (a - b).abs()).sum();
    // Twice as many as have changed: each left one kind and came to another.
    far as usize > a.y.len() / 7 * 7 / 10
}

/// Says a picture by another one: how its blocks moved, and what is new.
/// None when most of it is not there.
pub fn lean(p: &Planes, on: &Planes, by: &Writer) -> Option<[Vec<u8>; 2]> {
    let mut all = find(p, on);
    if all.iter().filter(|b| b.0 == How::New).count() * 5 > all.len() * 3 {
        return None;
    }
    clear(p, on, by, &mut all);
    let (mut moves, mut new) = (Vec::new(), Vec::new());
    say(&all, &mut moves);
    if let Some((size, [y, u, v])) = rest(p, on, &all) {
        let small = half(size);
        let plane = |all, size| Plane { size, all };
        by.colour(plane(&y, size), plane(&u, small), plane(&v, small), &mut new);
        [y, u, v].into_iter().for_each(pool::give);
    }
    Some([moves, new])
}

/// The picture again. None when something is damaged.
pub fn back(moves: &[u8], new: &[u8], on: &Planes) -> Option<Planes> {
    let [across, down] = blocks(on.size);
    let all = heard(moves, across * down)?;
    let some = all.iter().filter(|b| b.0 != How::Same).count();
    let mut parts = [const { Vec::new() }; 3];
    let mut size = [0; 2];
    if some > 0 {
        let (read, all) = jpeg::read(new)?;
        size = [(across.min(some) * BLOCK) as u32, (some.div_ceil(across) * BLOCK) as u32];
        parts = all.try_into().ok()?;
        if read != size || parts[1].len() * 4 != parts[0].len() {
            return None;
        }
    }
    let out = put(on, &all, size, &parts);
    parts.into_iter().for_each(pool::give);
    Some(out)
}

wide! {
fn put(on: &Planes, all: &[(How, Move)], size: [u32; 2], parts: &[Vec<u8>; 3]) -> Planes {
    let across = blocks(on.size)[0];
    let from = Of::y(on);
    let from_colours = Of::colours(on);
    let (w, small) = (from.w, from_colours[0].w);
    let [mut y, mut u, mut v] = [&on.y, &on.u, &on.v].map(|p| pool::take(p.len()));
    let [pw, ph] = size.map(|n| n as usize);
    let part = Of { all: &parts[0], w: pw, h: ph };
    let mut n = 0;
    for (i, (how, way)) in all.iter().enumerate() {
        let (bx, by) = (i % across * BLOCK, i / across * BLOCK);
        let (tx, ty) = (n % across * BLOCK, n / across * BLOCK);
        n += usize::from(*how != How::Same);
        let mut a = match how {
            How::New => cut::<BLOCK, { BLOCK * BLOCK }>(part, tx, ty),
            _ => moved::<BLOCK, { BLOCK * BLOCK }>(from, bx, by, *way),
        };
        if *how == How::Changed {
            more_by(&mut a, &cut::<BLOCK, { BLOCK * BLOCK }>(part, tx, ty));
        }
        lay::<BLOCK, { BLOCK * BLOCK }>(&a, &mut y, w, bx, by);
        for (k, out) in [&mut u, &mut v].into_iter().enumerate() {
            let part = Of { all: &parts[k + 1], w: pw / 2, h: ph / 2 };
            let mut a = match how {
                How::New => cut::<HALF, { HALF * HALF }>(part, tx / 2, ty / 2),
                _ => moved::<HALF, { HALF * HALF }>(from_colours[k], bx / 2, by / 2, less(*way)),
            };
            if *how == How::Changed {
                more_by(&mut a, &cut::<HALF, { HALF * HALF }>(part, tx / 2, ty / 2));
            }
            lay::<HALF, { HALF * HALF }>(&a, out, small, bx / 2, by / 2);
        }
    }
    Planes { size: on.size, y, u, v, a: None, colours: on.colours }
}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Colours;

    /// Something to see at every place, moved by so many pixels.
    fn scene(size: [u32; 2], by: [f32; 2]) -> Planes {
        let plane = |[w, h]: [u32; 2], k: f32, mean: f32| -> Vec<u8> {
            let at = |i: u32| {
                let (x, y) = ((i % w) as f32 / k + by[0], (i / w) as f32 / k + by[1]);
                let v = (x * 0.11).sin() * (y * 0.07).cos() * 60.0
                    + ((x + y * 0.6) * 0.31).sin() * 20.0;
                (mean + v).clamp(16.0, 235.0) as u8
            };
            (0..w * h).map(at).collect()
        };
        let small = half(size);
        Planes {
            size,
            y: plane(size, 1.0, 120.0),
            u: plane(small, 0.5, 128.0),
            v: plane(small, 0.5, 110.0),
            a: None,
            colours: Colours::usual(size[1]),
        }
    }

    /// How far two are apart on the whole.
    fn off(a: &Planes, b: &Planes) -> f64 {
        let sum = |a: &[u8], b: &[u8]| -> f64 {
            a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64
        };
        sum(&a.y, &b.y).max(sum(&a.u, &b.u)).max(sum(&a.v, &b.v))
    }

    #[test]
    fn what_moved_is_found_there() {
        let by = Writer::new(80);
        // Not a whole number of blocks in either direction.
        let size = [330, 186];
        let on = scene(size, [0.0; 2]);
        let mut whole = Vec::new();
        let plane = |all, size| Plane { size, all };
        by.colour(
            plane(&on.y, size),
            plane(&on.u, half(size)),
            plane(&on.v, half(size)),
            &mut whole,
        );
        for way in [[0.0, 0.0], [3.0, -2.0], [0.5, 1.5], [-21.0, 14.0], [40.0, 9.0]] {
            let p = scene(size, way);
            let [moves, new] = lean(&p, &on, &by).unwrap();
            let there = back(&moves, &new, &on).unwrap();
            assert!(off(&p, &there) < 1.6, "{way:?}: {}", off(&p, &there));
            let much = moves.len() + new.len();
            assert!(much < whole.len() * 3 / 4, "{way:?}: {much} of {}", whole.len());
        }
        // Nothing moved: next to nothing is written.
        let [moves, new] = lean(&on, &on, &by).unwrap();
        assert!(moves.len() < 20 && new.is_empty(), "{} {}", moves.len(), new.len());
        assert_eq!(back(&moves, &new, &on).unwrap(), on);
    }

    #[test]
    fn what_is_new_is_as_good_as_ever() {
        let by = Writer::new(80);
        let on = scene([320, 192], [0.0; 2]);
        // Something else from this row on.
        let other = |from: usize| {
            let mut p = scene([320, 192], [0.0; 2]);
            for (i, v) in p.y.iter_mut().enumerate().skip(from * 320) {
                *v = if (i / 5 + i / 320 / 3) % 2 == 0 { 20 } else { 80 };
            }
            p.u[from / 2 * 160..].fill(90);
            p
        };
        // Another scene has nothing in common with it.
        assert!(lean(&other(0), &on, &by).is_none() && is_cut(&on, &other(0)));
        assert!(!is_cut(&on, &scene([320, 192], [60.0, 11.0])));
        let p = other(112);
        let [moves, new] = lean(&p, &on, &by).unwrap();
        let there = back(&moves, &new, &on).unwrap();
        // Nearly as good as a picture by itself.
        let plane = |all, size| Plane { size, all };
        let (mut whole, small) = (Vec::new(), half(p.size));
        by.colour(plane(&p.y, p.size), plane(&p.u, small), plane(&p.v, small), &mut whole);
        let [y, u, v]: [Vec<u8>; 3] = jpeg::read(&whole).unwrap().1.try_into().unwrap();
        let alone = Planes { size: p.size, y, u, v, a: None, colours: p.colours };
        let [there, alone] = [there, alone].map(|q| off(&p, &q));
        assert!(there < alone * 1.2, "{there} and {alone}");
    }

    #[test]
    fn what_is_damaged_is_said() {
        let by = Writer::new(80);
        let (on, p) = (scene([160, 96], [0.0; 2]), scene([160, 96], [30.0, 7.0]));
        let [moves, new] = lean(&p, &on, &by).unwrap();
        assert!(!new.is_empty() && back(&moves, &new, &on).is_some());
        assert!(back(&moves[..moves.len() - 1], &new, &on).is_none());
        assert!(back(&moves, &new[..new.len() / 9], &on).is_none());
        assert!(back(&moves, &[], &on).is_none() && back(&[], &new, &on).is_none());
        assert!(back(&[0xff; 40], &new, &on).is_none());
    }

    #[test]
    fn ways_are_written_short() {
        let mut all = vec![(How::Same, [0, 0]); 70];
        all.extend([(How::Changed, [3, -4]), (How::Same, [3, -4]), (How::New, [3, -4])]);
        all.extend([(How::Changed, [-126, 126]), (How::Changed, [-126, 126])]);
        let mut b = Vec::new();
        say(&all, &mut b);
        assert_eq!(b.len(), 3 + 3 + 1 + 1 + 3 + 1);
        assert_eq!(heard(&b, all.len()).unwrap(), all);
        assert!(heard(&b, all.len() + 1).is_none() && heard(&b, all.len() - 1).is_none());
    }
}
