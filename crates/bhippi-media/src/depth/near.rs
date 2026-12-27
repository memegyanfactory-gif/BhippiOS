//! A map of how near each place is, brought to the size of its picture with its
//! steps laid onto the picture's edges.

use bhippi_draw::Pic;

use crate::canvas::resized;
use crate::field::Field;
use crate::planes::{Planes, shared};

/// Rows a thread works on at once.
const ROWS: usize = 48;

/// Makes a field row by row, on a few threads.
pub fn made(w: usize, h: usize, of: impl Fn(usize, usize) -> f32 + Sync) -> Field {
    let rows = shared(h.div_ceil(ROWS), |part| {
        let mut out = Vec::with_capacity(ROWS * w);
        for y in part * ROWS..((part + 1) * ROWS).min(h) {
            out.extend((0..w).map(|x| of(x, y)));
        }
        out
    });
    Field { w, h, v: rows.concat() }
}

/// From 0 to 1 while `v` goes from `a` to `b`, without a corner.
pub fn even(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The least or the most within `r` pixels, across and down.
pub fn most_near(f: &Field, r: usize, better: fn(f32, f32) -> f32) -> Field {
    let line = |f: &Field, across: bool| {
        made(f.w, f.h, |x, y| {
            let (at, n) = if across { (x, f.w) } else { (y, f.h) };
            let from = at.saturating_sub(r)..(at + r + 1).min(n);
            let of = |k: usize| if across { f.v[y * f.w + k] } else { f.v[k * f.w + x] };
            from.map(of).reduce(better).unwrap_or(0.0)
        })
    };
    line(&line(f, true), false)
}

/// The map at another size, straight between its places.
pub fn stretched(f: &Field, w: usize, h: usize) -> Field {
    let k = [f.w as f64 / w as f64, f.h as f64 / h as f64];
    made(w, h, |x, y| f.at((x as f64 + 0.5) * k[0], (y as f64 + 0.5) * k[1]))
}

/// The map at the size of its picture. Its own steps from near to far are soft
/// and a little off; they are laid onto the edges the picture shows, in stages
/// of at most twice the size.
pub fn lifted(small: &Field, p: &Pic) -> Field {
    let range = small.part(0.998) - small.part(0.002);
    let mut d = small.clone();
    let mut reach = 3.0;
    loop {
        let last = p.w <= 2 * d.w;
        let [w, h] = if last { [p.w, p.h] } else { [2 * d.w, 2 * d.h] };
        let own = (w as f32 / d.w as f32).max(1.0);
        let whole = [0.0, 0.0, p.w as f64, p.h as f64];
        let shown = if last { Planes::of(p) } else { Planes::of(&resized(p, whole, w, h)) };
        d = stretched(&d, w, h);
        if range > 1e-6 {
            d = laid(d, &shown.calmed(), (reach * own).round() as usize, 0.02 * range);
        }
        if last {
            return d;
        }
        reach = 1.5;
    }
}

/// Where the map steps, each pixel takes the middle one of the values round
/// it, those of its own colour counting most.
fn laid(mut d: Field, shown: &Planes, reach: usize, step: f32) -> Field {
    const GROUPS: usize = 24;
    const ALIKE: f32 = 20.0;
    let (w, h, r) = (d.w, d.h, reach.max(1));
    for _ in 0..2 {
        let (lo, hi) = (most_near(&d, r, f32::min), most_near(&d, r, f32::max));
        let next = made(w, h, |x, y| {
            let i = y * w + x;
            let (lo, wide) = (lo.v[i], hi.v[i] - lo.v[i]);
            if wide < step {
                return d.v[i];
            }
            let c = shown.px(i);
            let (mut sum, mut much) = ([0f32; GROUPS], [0f32; GROUPS]);
            for b in y.saturating_sub(r)..(y + r + 1).min(h) {
                for a in x.saturating_sub(r)..(x + r + 1).min(w) {
                    let j = b * w + a;
                    let q = shown.px(j);
                    let off = (0..3).map(|k| (q[k] - c[k]).abs()).fold(0.0, f32::max) / ALIKE;
                    let far = (a.abs_diff(x).pow(2) + b.abs_diff(y).pow(2)) as f32;
                    let k = (-0.5 * off * off - far / (r * r) as f32).exp();
                    let n = ((d.v[j] - lo) / wide * GROUPS as f32) as usize;
                    sum[n.min(GROUPS - 1)] += d.v[j] * k;
                    much[n.min(GROUPS - 1)] += k;
                }
            }
            let half = much.iter().sum::<f32>() / 2.0;
            let mut so_far = 0.0;
            for (s, m) in sum.iter().zip(&much) {
                so_far += m;
                if so_far >= half && *m > 0.0 {
                    return s / m;
                }
            }
            d.v[i]
        });
        d = next;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_lie_on_the_edges_of_the_picture() {
        // The picture's edge stands at 50; the small map has its own two
        // pixels too far left, and soft.
        let (w, h) = (96usize, 64usize);
        let mut p = Pic::new(w, h);
        for (i, c) in p.px.iter_mut().enumerate() {
            let grain = (i * 7 % 5) as u8;
            *c = if i % w < 50 { [60 + grain, 70, 90, 255] } else { [190, 150 + grain, 80, 255] };
        }
        let small = made(24, 16, |x, _| [0.2, 0.35, 0.65, 0.8][x.saturating_sub(10).min(3)]);
        let f = lifted(&small, &p);
        assert_eq!([f.w, f.h], [w, h]);
        for y in [8, 31, 55] {
            let row = &f.v[y * w..(y + 1) * w];
            assert!(row[..48].iter().all(|v| (v - 0.2).abs() < 0.09), "{:?}", &row[36..56]);
            assert!(row[52..].iter().all(|v| (v - 0.8).abs() < 0.09), "{:?}", &row[36..56]);
        }
        // A map without steps stays as it is.
        let flat = lifted(&Field { w: 24, h: 16, v: vec![0.4; 24 * 16] }, &p);
        assert!(flat.v.iter().all(|v| (v - 0.4).abs() < 1e-6));
    }

    #[test]
    fn the_nearest_round_a_place_is_found() {
        let f = made(9, 5, |x, y| f32::from(x == 4 && y == 2));
        let most = most_near(&f, 1, f32::max);
        assert_eq!(most.v.iter().sum::<f32>(), 9.0);
        assert_eq!(most_near(&f, 1, f32::min).v.iter().sum::<f32>(), 0.0);
    }
}
