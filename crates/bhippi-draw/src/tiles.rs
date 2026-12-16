//! Tilesets: how well a tile meets its copies, the 16 tiles of one ground
//! made from two drawings, and a map drawn as text turned into tiles.

use crate::pic::{Blend, Pic};

/// The same ground lies above, right, below, left of this tile.
pub const UP: usize = 1;
pub const RIGHT: usize = 2;
pub const DOWN: usize = 4;
pub const LEFT: usize = 8;

/// Four by four tiles, numbered by which neighbours are the same ground.
/// `edge` is what lies on an open top side; it is turned for the others.
pub fn sixteen(base: &Pic, edge: &Pic) -> Pic {
    let t = base.w;
    let mut out = Pic::new(t * 4, t * 4);
    let right = edge.turned();
    let down = right.turned();
    let left = down.turned();
    for n in 0..16 {
        let at = [((n % 4) * t) as i32, ((n / 4) * t) as i32];
        out.lay(base, at, 1.0, Blend::Normal);
        // The top last: grass hangs over the sides.
        for (side, pic) in [(DOWN, &down), (LEFT, &left), (RIGHT, &right), (UP, edge)] {
            if n & side == 0 {
                out.lay(pic, at, 1.0, Blend::Normal);
            }
        }
    }
    out
}

/// How much the edges of a tile differ when it lies next to itself, from 0
/// (no seam) to 1: the step across the border, less the usual step between
/// neighbouring pixels inside.
pub fn seam(t: &Pic) -> f32 {
    let step = |a: [u8; 4], b: [u8; 4]| {
        (0..4).map(|k| f32::from(a[k].abs_diff(b[k]))).sum::<f32>() / 1020.0
    };
    let (w, h) = (t.w as i32, t.h as i32);
    let at = |x: i32, y: i32| t.get(x, y).unwrap_or_default();
    let across =
        |x: i32, n: i32| (0..h).map(|y| step(at(x, y), at(n, y))).sum::<f32>() / h.max(1) as f32;
    let along =
        |y: i32, n: i32| (0..w).map(|x| step(at(x, y), at(x, n))).sum::<f32>() / w.max(1) as f32;
    let mean = |n: i32, f: &dyn Fn(i32) -> f32| {
        if n < 2 { 0.0 } else { (0..n - 1).map(f).sum::<f32>() / (n - 1) as f32 }
    };
    let x = across(w - 1, 0) - mean(w, &|x| across(x, x + 1));
    let y = along(h - 1, 0) - mean(h, &|y| along(y, y + 1));
    x.max(y).max(0.0)
}

/// A map drawn as rows of text, `#` for ground and `.` for nothing, as the
/// numbers of the 16 tiles: what a scene's `tilemap` wants in `tiles`
/// (tile n of the set is n + 1, 0 is empty). Outside the map counts as
/// ground, so ground runs on past its border.
pub fn map(rows: &[&str]) -> (usize, usize, Vec<u32>) {
    let ground: Vec<Vec<bool>> =
        rows.iter().map(|r| r.chars().map(|c| c == '#').collect()).collect();
    let (w, h) = (ground.iter().map(Vec::len).max().unwrap_or(0), ground.len());
    let at = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return true;
        }
        ground[y as usize].get(x as usize).copied().unwrap_or(false)
    };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            out.push(if at(x, y) {
                let sides = [(UP, 0, -1), (RIGHT, 1, 0), (DOWN, 0, 1), (LEFT, -1, 0)];
                let n: usize =
                    sides.iter().filter(|(_, dx, dy)| at(x + dx, y + dy)).map(|s| s.0).sum();
                n as u32 + 1
            } else {
                0
            });
        }
    }
    (w, h, out)
}
