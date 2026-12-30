//! Faces that nobody can ever see: the under side of a book on its shelf, the
//! end of a board against the side of a cupboard, the back of a picture on a
//! wall. A furnished house has more of them than of all others.

use std::collections::{HashMap, HashSet};

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::Geo;

/// Size of the cells in which the blocks are looked up.
const CELL: f64 = 0.3;

/// Through a slit as narrow as this nobody looks.
const SLIT: f64 = 0.0025;

/// A solid box as it stands: its middle, its three ways, half its size.
struct Block {
    mid: V,
    ways: [V; 3],
    half: [f64; 3],
}

impl Block {
    /// The box that six quads are, if they are one.
    fn of(g: &Geo, q: &[[u32; 4]]) -> Option<Block> {
        let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 20_000.0).round() as i64);
        let mut seen = HashSet::new();
        let mut all = Vec::with_capacity(8);
        for i in q.iter().flatten() {
            let p = g.p[*i as usize];
            if seen.insert(key(p)) {
                all.push(p);
            }
        }
        if all.len() != 8 {
            return None;
        }
        let mid = all.iter().fold(V::default(), |s, p| s + *p) * 0.125;
        let [a, b, c, d] = q[0].map(|i| g.p[i as usize]);
        let face = (a + b + c + d) * 0.25;
        let edges = [b - a, d - a, (mid - face) * 2.0];
        let ways = edges.map(V::unit);
        let half = edges.map(|e| e.len() / 2.0);
        let square = (0..3).all(|k| ways[k].dot(ways[(k + 1) % 3]).abs() < 1e-4);
        let block = Block { mid, ways, half };
        let fits = all.iter().all(|p| {
            let o = *p - mid;
            (0..3).all(|k| (o.dot(ways[k]).abs() - half[k]).abs() < 2e-4)
        });
        (square && fits && half.iter().all(|h| *h > 1e-4)).then_some(block)
    }
    fn holds(&self, p: V) -> bool {
        let o = p - self.mid;
        (0..3).all(|k| o.dot(self.ways[k]).abs() <= self.half[k] + 2e-4)
    }
}

fn cell(p: V) -> [i32; 3] {
    [p.x, p.y, p.z].map(|c| (c / CELL).floor() as i32)
}

/// Takes them out. Only solid boxes hide something, and only what lies in one
/// of them, or against it, as a whole.
pub(crate) fn drop(g: &mut Geo) {
    let mut blocks = Vec::new();
    let mut k = 0;
    while k + 6 <= g.q.len() {
        let same = g.m[k..k + 6].iter().all(|m| *m == g.m[k]);
        match (same && solid(g.m[k])).then(|| Block::of(g, &g.q[k..k + 6])).flatten() {
            Some(b) => {
                blocks.push(b);
                k += 6;
            }
            None => k += 1,
        }
    }
    let mut near: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    for (i, b) in blocks.iter().enumerate() {
        let reach = (0..3).fold(V::default(), |s, k| {
            let w = b.ways[k] * b.half[k];
            s + v(w.x.abs(), w.y.abs(), w.z.abs())
        });
        let (lo, hi) = (cell(b.mid - reach), cell(b.mid + reach));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    near.entry([x, y, z]).or_default().push(i as u32);
                }
            }
        }
    }
    if near.is_empty() {
        return;
    }
    let hidden = |q: &[u32; 4]| {
        let c = q.map(|i| g.p[i as usize]);
        let mid = (c[0] + c[1] + c[2] + c[3]) * 0.25;
        let out = g.face_normal(*q).unit();
        [4e-4, SLIT].iter().any(|far| {
            let by = out * *far;
            near.get(&cell(mid + by)).is_some_and(|l| {
                l.iter().any(|i| {
                    let b = &blocks[*i as usize];
                    b.holds(mid + by) && c.iter().all(|p| b.holds(*p + by))
                })
            })
        })
    };
    let keep: Vec<bool> = g.q.iter().map(|q| !hidden(q)).collect();
    let mut k = keep.iter();
    g.q.retain(|_| *k.next().unwrap_or(&true));
    let mut k = keep.iter();
    g.m.retain(|_| *k.next().unwrap_or(&true));
}

/// Nobody looks through it.
fn solid(m: Mat) -> bool {
    !matches!(
        m,
        Mat::Glass
            | Mat::Privacy
            | Mat::Canopy
            | Mat::Frit
            | Mat::Lens
            | Mat::LensRed
            | Mat::LensAmber
            | Mat::Ruby
            | Mat::Crystal
            | Mat::Smoke
            | Mat::Mesh
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::trim::boxed;

    #[test]
    fn a_box_on_a_board_loses_its_under_side_only() {
        let one = |at: V, size: [f64; 3]| boxed(at, size, 0.0, [0.0; 3], [1.0; 2], Mat::Plastic);
        let mut g = one(v(0.0, -0.01, 0.0), [1.0, 0.02, 1.0]);
        g.add(one(v(0.0, 0.05, 0.0), [0.1, 0.1, 0.1]));
        // A label on the board, facing up, stays; so does all of the board.
        g.add(one(v(0.3, 0.0005, 0.0), [0.1, 0.001, 0.1]));
        drop(&mut g);
        assert_eq!(g.q.len(), 6 + 5 + 5);
        assert!(g.q.iter().all(|q| {
            let y = q.iter().map(|i| g.p[*i as usize].y).fold(f64::MIN, f64::max);
            y > 0.0 || g.face_normal(*q).unit().y < 0.5 || y.abs() < 1e-9
        }));
    }
}
