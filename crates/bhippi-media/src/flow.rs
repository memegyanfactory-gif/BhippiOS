//! Where every place of one picture lies in another one, to a part of a pixel.
//! Found from coarse to fine in small patches that look for their own best
//! place (after Kroeger and others, "Fast optical flow using dense inverse
//! search", 2016); neighbours try each other's answer; then the patches are
//! joined, each pixel by how well a patch fits there, and what has nothing to
//! hold on to takes the movement of its surroundings.

use bhippi_draw::Pic;

use crate::field::Field;
use crate::planes::{Planes, along, shared};

/// Side of a patch, and how far apart patches lie, in pixels.
const P: usize = 8;
const STEP: usize = 4;
const N: usize = P * P;

/// The way each pixel goes, in pixels to the right and down.
#[derive(Debug, Clone, Default)]
pub struct Flow {
    pub w: usize,
    pub h: usize,
    pub x: Vec<f32>,
    pub y: Vec<f32>,
}

/// A picture made ready: the same in half, a quarter and so on.
pub struct Ready {
    sizes: Vec<Size>,
}

struct Size {
    light: Field,
    /// How the light changes to the right and down.
    slope: [Vec<f32>; 2],
    colours: Planes,
}

impl Size {
    fn of(colours: Planes) -> Self {
        let (w, h) = (colours.w, colours.h);
        let light: Vec<f32> = (0..w * h)
            .map(|i| 0.299 * colours.c[0][i] + 0.587 * colours.c[1][i] + 0.114 * colours.c[2][i])
            .collect();
        let at = |x: usize, y: usize| light[y.min(h - 1) * w + x.min(w - 1)];
        let across = (0..w * h).map(|i| {
            let (x, y) = (i % w, i / w);
            (at(x + 1, y) - at(x.saturating_sub(1), y)) * 0.5
        });
        let down = (0..w * h).map(|i| {
            let (x, y) = (i % w, i / w);
            (at(x, y + 1) - at(x, y.saturating_sub(1))) * 0.5
        });
        let slope = [across.collect(), down.collect()];
        Self { light: Field { w, h, v: light }, slope, colours }
    }
}

impl Ready {
    pub fn new(p: &Pic) -> Self {
        let mut colours = Planes::of(p).calmed();
        let mut sizes = Vec::new();
        while colours.w.min(colours.h) >= 3 * P || sizes.is_empty() {
            let half = colours.smaller(2);
            sizes.push(Size::of(colours));
            colours = half.calmed();
            if sizes.len() == 8 {
                break;
            }
        }
        Self { sizes }
    }
}

/// A patch as it is looked for.
struct Patch {
    /// Its light and slopes, each around its own mean.
    v: [f32; N],
    slope: [[f32; N]; 2],
    /// The inverse of how its slopes go together.
    turned: [f32; 3],
    /// How much there is to hold on to, 0 to 1.
    firm: f32,
}

/// The light of `P` × `P` pixels from a place between pixels on.
fn taken(f: &Field, x: f32, y: f32) -> [f32; N] {
    let mut out = [0f32; N];
    let (x0, y0) = (x.floor(), y.floor());
    let (a, b) = (x - x0, y - y0);
    let k = [(1.0 - a) * (1.0 - b), a * (1.0 - b), (1.0 - a) * b, a * b];
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (w, h) = (f.w, f.h);
    if x0 >= 0 && y0 >= 0 && x0 as usize + P < w && y0 as usize + P < h {
        for (r, out) in out.as_chunks_mut::<P>().0.iter_mut().enumerate() {
            let i = (y0 as usize + r) * w + x0 as usize;
            let (up, low) = (&f.v[i..=i + P], &f.v[i + w..=i + w + P]);
            for (c, o) in out.iter_mut().enumerate() {
                *o = up[c] * k[0] + up[c + 1] * k[1] + low[c] * k[2] + low[c + 1] * k[3];
            }
        }
    } else {
        let at = |x: i64, y: i64| {
            f.v[y.clamp(0, h as i64 - 1) as usize * w + x.clamp(0, w as i64 - 1) as usize]
        };
        for (i, o) in out.iter_mut().enumerate() {
            let (x, y) = (x0 + (i % P) as i64, y0 + (i / P) as i64);
            *o = at(x, y) * k[0]
                + at(x + 1, y) * k[1]
                + at(x, y + 1) * k[2]
                + at(x + 1, y + 1) * k[3];
        }
    }
    out
}

fn mean(v: &[f32; N]) -> f32 {
    v.iter().sum::<f32>() / N as f32
}

impl Patch {
    fn of(s: &Size, x: usize, y: usize) -> Self {
        let w = s.light.w;
        let cut = |f: &[f32]| -> [f32; N] {
            let mut out = [0f32; N];
            for (r, out) in out.as_chunks_mut::<P>().0.iter_mut().enumerate() {
                let i = (y + r) * w + x;
                out.copy_from_slice(&f[i..i + P]);
            }
            let m = mean(&out);
            out.iter_mut().for_each(|v| *v -= m);
            out
        };
        let v = cut(&s.light.v);
        let slope = [cut(&s.slope[0]), cut(&s.slope[1])];
        let sum = |a: &[f32; N], b: &[f32; N]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        // A little more on the diagonal: a patch without marks stays put.
        let small = 0.35 * N as f32;
        let (xx, yy) = (sum(&slope[0], &slope[0]) + small, sum(&slope[1], &slope[1]) + small);
        let xy = sum(&slope[0], &slope[1]);
        let d = 1.0 / (xx * yy - xy * xy).max(1e-6);
        let least = (xx + yy) / 2.0 - (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt();
        let firm = least / N as f32;
        Self { v, slope, turned: [yy * d, -xy * d, xx * d], firm: firm / (firm + 3.0) }
    }

    /// How far off it is there: the mean square, each round its own mean.
    fn off(&self, b: &Field, x: f32, y: f32) -> f32 {
        let q = taken(b, x, y);
        let m = mean(&q);
        self.v.iter().zip(&q).map(|(a, q)| (q - m - a) * (q - m - a)).sum::<f32>() / N as f32
    }

    /// Its best place in `b` near `x`, `y`, and how far off it is there.
    fn found(&self, b: &Field, from: [f32; 2], rounds: usize) -> ([f32; 2], f32) {
        let mut at = from;
        let mut best = (from, f32::MAX);
        for _ in 0..=rounds {
            let q = taken(b, at[0], at[1]);
            let m = mean(&q);
            let (mut e, mut gx, mut gy) = (0f32, 0f32, 0f32);
            for i in 0..N {
                let r = q[i] - m - self.v[i];
                e += r * r;
                gx += self.slope[0][i] * r;
                gy += self.slope[1][i] * r;
            }
            let e = e / N as f32;
            if e < best.1 {
                best = (at, e);
            } else if e > best.1 * 1.05 {
                break;
            }
            let dx = self.turned[0] * gx + self.turned[1] * gy;
            let dy = self.turned[1] * gx + self.turned[2] * gy;
            if dx * dx + dy * dy < 1e-4 {
                break;
            }
            at = [at[0] - dx.clamp(-2.0, 2.0), at[1] - dy.clamp(-2.0, 2.0)];
            // Farther than its own size it has lost its way.
            if (at[0] - from[0]).abs().max((at[1] - from[1]).abs()) > P as f32 {
                break;
            }
        }
        best
    }
}

/// Places of the patches along one side.
fn places(n: usize) -> Vec<usize> {
    let mut out: Vec<usize> = (0..=n - P).step_by(STEP).collect();
    if out.last().is_some_and(|l| *l < n - P) {
        out.push(n - P);
    }
    out
}

/// One size: from the way found in half the size to the way at this one.
fn finer(a: &Size, b: &Size, before: &Flow, last: bool) -> Flow {
    let (w, h) = (a.light.w, a.light.h);
    let (xs, ys) = (places(w), places(h));
    let first = |x: usize, y: usize| {
        let i = (y + P / 2).min(h - 1) * w + (x + P / 2).min(w - 1);
        [before.x[i], before.y[i]]
    };
    type Row = Vec<(Patch, [f32; 2], f32)>;
    let rows: Vec<Row> = shared(ys.len(), |j| {
        let y = ys[j];
        let mut left: Option<[f32; 2]> = None;
        let one = |x: &usize| {
            let p = Patch::of(a, *x, y);
            let to = |v: [f32; 2]| [*x as f32 + v[0], y as f32 + v[1]];
            let mut start = first(*x, y);
            let mut e = p.off(&b.light, to(start)[0], to(start)[1]);
            for other in [left, Some([0.0; 2])].into_iter().flatten() {
                let o = p.off(&b.light, to(other)[0], to(other)[1]);
                if o < e * 0.8 {
                    (start, e) = (other, o);
                }
            }
            let (at, e) = p.found(&b.light, to(start), 10);
            let v = [at[0] - *x as f32, at[1] - y as f32];
            left = Some(v);
            (p, v, e)
        };
        xs.iter().map(one).collect()
    });
    // Each patch tries what its neighbours found.
    let ways: Vec<Vec<([f32; 2], f32, f32)>> = shared(ys.len(), |j| {
        (0..xs.len())
            .map(|i| {
                let (p, own, e) = &rows[j][i];
                let to = |v: [f32; 2]| [xs[i] as f32 + v[0], ys[j] as f32 + v[1]];
                let (mut v, mut e) = (*own, *e);
                let near = [(0, 1), (1, 0), (2, 1), (1, 2), (0, 0), (2, 2), (0, 2), (2, 0)];
                let mut better = None;
                for (dy, dx) in near {
                    let (Some(r), true) = ((j + dy).checked_sub(1), i + dx > 0) else { continue };
                    let Some((_, o, _)) = rows.get(r).and_then(|r| r.get(i + dx - 1)) else {
                        continue;
                    };
                    let off = p.off(&b.light, to(*o)[0], to(*o)[1]);
                    if off < 0.8 * better.map_or(e, |b: ([f32; 2], f32)| b.1) {
                        better = Some((*o, off));
                    }
                }
                if let Some((o, _)) = better {
                    let (at, off) = p.found(&b.light, to(o), 6);
                    if off < e {
                        (v, e) = ([at[0] - xs[i] as f32, at[1] - ys[j] as f32], off);
                    }
                }
                (v, e, p.firm)
            })
            .collect()
    });

    // Each pixel takes the ways of the patches it lies in.
    const ROWS: usize = 32;
    let parts = shared(h.div_ceil(ROWS), |part| {
        let (from, to) = (part * ROWS, ((part + 1) * ROWS).min(h));
        let mut sum = vec![[0f32; 4]; (to - from) * w];
        for (j, y) in ys.iter().enumerate().filter(|(_, y)| **y + P > from && **y < to) {
            for (i, x) in xs.iter().enumerate() {
                let (v, e, firm) = ways[j][i];
                let q = taken(&b.light, *x as f32 + v[0], *y as f32 + v[1]);
                let m = mean(&q);
                let own = &rows[j][i].0.v;
                for r in from.saturating_sub(*y)..P.min(to - y) {
                    let line = &mut sum[(y + r - from) * w + x..][..P];
                    for (c, o) in line.iter_mut().enumerate() {
                        let d = q[r * P + c] - m - own[r * P + c];
                        let k = firm / (d * d + 0.5 * e + 1.0);
                        o[0] += v[0] * k;
                        o[1] += v[1] * k;
                        o[2] += k;
                        o[3] += 1.0;
                    }
                }
            }
        }
        sum
    });
    let sum = parts.concat();
    let mut v: [Vec<f32>; 3] =
        std::array::from_fn(|k| sum.iter().map(|s| s[k] / s[3].max(1.0)).collect());
    along(&mut v, &a.colours, if last { 6.0 } else { 12.0 }, 9.0);
    let [x, y, much] = v;
    let of = |v: Vec<f32>, old: &[f32]| {
        let one = |(i, v): (usize, f32)| if much[i] > 1e-6 { v / much[i] } else { old[i] };
        v.into_iter().enumerate().map(one).collect()
    };
    Flow { w, h, x: of(x, &before.x), y: of(y, &before.y) }
}

impl Flow {
    pub fn still(w: usize, h: usize) -> Self {
        Self { w, h, x: vec![0.0; w * h], y: vec![0.0; w * h] }
    }

    /// The same way in a picture of another size.
    pub fn sized(&self, w: usize, h: usize) -> Self {
        let k = [w as f32 / self.w as f32, h as f32 / self.h as f32];
        let one = |v: &[f32], k: f32, kx: [f32; 2]| {
            let rows = shared(h.div_ceil(64), |part| {
                let mut out = Vec::with_capacity(64 * w);
                for y in part * 64..((part + 1) * 64).min(h) {
                    for x in 0..w {
                        let (u, v0) =
                            ((x as f32 + 0.5) / kx[0] - 0.5, (y as f32 + 0.5) / kx[1] - 0.5);
                        out.push(crate::planes::between(v, self.w, self.h, u, v0) * k);
                    }
                }
                out
            });
            rows.concat()
        };
        Self { w, h, x: one(&self.x, k[0], k), y: one(&self.y, k[1], k) }
    }

    /// Where each pixel of `a` lies in `b`.
    pub fn between(a: &Ready, b: &Ready) -> Self {
        let n = a.sizes.len().min(b.sizes.len());
        let s = &a.sizes[n - 1].light;
        let mut flow = Self::still(s.w, s.h);
        for k in (0..n).rev() {
            let (a, b) = (&a.sizes[k], &b.sizes[k]);
            if [a.light.w, a.light.h] != [flow.w, flow.h] {
                flow = flow.sized(a.light.w, a.light.h);
            }
            if a.light.w >= P && a.light.h >= P && b.light.w == a.light.w && b.light.h == a.light.h
            {
                flow = finer(a, b, &flow, k == 0);
            }
        }
        flow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A painted ground, moved, with a round thing on it that goes its own way.
    fn scene(moved: [f32; 2], thing: Option<[f32; 2]>) -> Pic {
        let (w, h) = (320usize, 200usize);
        let paint = |x: f32, y: f32| {
            (x * 0.21).sin() * (y * 0.17).cos()
                + (x * 0.052 + y * 0.083).sin()
                + 0.6 * (x * 0.47 - y * 0.39).sin()
                + 0.4 * (x * 0.9 + y * 0.71).sin()
        };
        let mut p = Pic::new(w, h);
        for (i, c) in p.px.iter_mut().enumerate() {
            let at = [(i % w) as f32, (i / w) as f32];
            let mut v = 128.0 + 34.0 * paint(at[0] - moved[0], at[1] - moved[1]);
            if let Some(t) = thing {
                let (x, y) = (at[0] - t[0], at[1] - t[1]);
                let on = (31.0 - x.hypot(y)).clamp(0.0, 1.0);
                v += (120.0 + 40.0 * paint(x * 1.7 + 900.0, y * 1.7) - v) * on;
            }
            let v = v.clamp(0.0, 255.0) as u8;
            *c = [v, v, v, 255];
        }
        p
    }

    /// The middle error, and the share of places more than a pixel off.
    fn off(f: &Flow, want: impl Fn(usize, usize) -> Option<[f32; 2]>) -> [f32; 2] {
        let mut v: Vec<f32> = (0..f.w * f.h)
            .filter_map(|i| {
                let [x, y] = want(i % f.w, i / f.w)?;
                Some((f.x[i] - x).hypot(f.y[i] - y))
            })
            .collect();
        v.sort_unstable_by(f32::total_cmp);
        let bad = v.iter().filter(|v| **v > 1.0).count();
        [v[v.len() / 2], bad as f32 / v.len() as f32]
    }

    #[test]
    fn a_ground_that_moves_is_followed_to_a_part_of_a_pixel() {
        let a = Ready::new(&scene([0.0; 2], None));
        for by in [[0.0, 0.0], [3.4, -1.6], [-11.3, 6.8]] {
            let f = Flow::between(&a, &Ready::new(&scene(by, None)));
            // What leaves the picture cannot be found.
            let inside = |x: usize, y: usize| {
                ((16..304).contains(&x) && (12..188).contains(&y)).then_some(by)
            };
            let [middle, bad] = off(&f, inside);
            assert!(middle < 0.1 && bad < 0.02, "{by:?}: {middle} px, {bad} far off");
        }
    }

    #[test]
    fn a_thing_in_front_keeps_its_own_way() {
        let (from, to) = ([150.0, 100.0], [159.5, 96.0]);
        let a = Ready::new(&scene([0.0; 2], Some(from)));
        let f = Flow::between(&a, &Ready::new(&scene([-3.0, 0.0], Some(to))));
        let way = |x: usize, y: usize| (x as f32 - from[0]).hypot(y as f32 - from[1]);
        let on = off(&f, |x, y| (way(x, y) < 26.0).then_some([9.5, -4.0]));
        let round =
            off(&f, |x, y| (way(x, y) > 48.0 && (12..308).contains(&x)).then_some([-3.0, 0.0]));
        assert!(on[0] < 0.2 && on[1] < 0.05, "the thing: {on:?}");
        assert!(round[0] < 0.1 && round[1] < 0.03, "the ground: {round:?}");
    }

    #[test]
    fn any_size_is_taken() {
        for (w, h) in [(1, 1), (7, 300), (9, 9), (25, 31)] {
            let p = Pic { w, h, px: vec![[90, 90, 90, 255]; w * h] };
            let f = Flow::between(&Ready::new(&p), &Ready::new(&p));
            assert_eq!([f.w, f.h, f.x.len(), f.y.len()], [w, h, w * h, w * h]);
            assert!(f.x.iter().chain(&f.y).all(|v| v.abs() < 0.01));
        }
    }
}
