//! What roto works with: a picture as three planes of light, values carried on
//! from where they are known, and smoothing that stops at the picture's edges.

use bhippi_draw::Pic;

/// How many threads a tool uses at most: the rest of the computer goes on.
pub const HANDS: usize = 3;

/// Does `work` for 0 to `n` on a few threads; the answers come in order.
pub fn shared<T: Send>(n: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    use rayon::prelude::*;
    use std::sync::OnceLock;
    static CREW: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    let crew = CREW.get_or_init(|| {
        let hands =
            std::thread::available_parallelism().map_or(1, |p| p.get().div_ceil(2)).clamp(1, HANDS);
        rayon::ThreadPoolBuilder::new()
            .num_threads(hands)
            .thread_name(|i| format!("media-{i}"))
            .build()
            .ok()
    });
    match crew {
        Some(crew) if n > 1 => {
            crew.install(|| (0..n).into_par_iter().with_max_len(1).map(&work).collect())
        }
        _ => (0..n).map(work).collect(),
    }
}

/// A picture as three planes, 0 to 255. Pixel middles lie at whole numbers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Planes {
    pub w: usize,
    pub h: usize,
    pub c: [Vec<f32>; 3],
}

impl Planes {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, c: std::array::from_fn(|_| vec![0.0; w * h]) }
    }

    pub fn of(p: &Pic) -> Self {
        Self {
            w: p.w,
            h: p.h,
            c: std::array::from_fn(|k| p.px.iter().map(|c| f32::from(c[k])).collect()),
        }
    }

    pub fn px(&self, i: usize) -> [f32; 3] {
        [self.c[0][i], self.c[1][i], self.c[2][i]]
    }

    pub fn put(&mut self, i: usize, v: [f32; 3]) {
        (0..3).for_each(|k| self.c[k][i] = v[k]);
    }

    /// The same at a larger size, its last column and row carried on.
    pub fn carried_on(&self, w: usize, h: usize) -> Self {
        let from = |i: usize| (i / w).min(self.h - 1) * self.w + (i % w).min(self.w - 1);
        Self { w, h, c: std::array::from_fn(|n| (0..w * h).map(|i| self.c[n][from(i)]).collect()) }
    }

    /// `k` times smaller, each pixel the mean of `k` × `k`; what is left over
    /// at the right and at the bottom is left out.
    pub fn smaller(&self, k: usize) -> Self {
        let [w, h] = [self.w, self.h].map(|v| (v / k).max(1));
        let one = |c: &Vec<f32>| {
            let mut out = vec![0f32; w * h];
            for (y, row) in out.chunks_mut(w).enumerate() {
                for from in c.chunks(self.w).skip(y * k).take(k) {
                    for (x, o) in row.iter_mut().enumerate() {
                        *o += from[(x * k).min(self.w - 1)..((x + 1) * k).min(self.w)]
                            .iter()
                            .sum::<f32>();
                    }
                }
                row.iter_mut().for_each(|o| *o /= (k * k) as f32);
            }
            out
        };
        Self { w, h, c: std::array::from_fn(|i| one(&self.c[i])) }
    }

    /// Only what is drawn finely: each pixel against the mean of the square
    /// round it, `r` pixels each way, on a middle gray.
    pub fn fine(&self, r: usize) -> Self {
        let (w, h) = (self.w, self.h);
        let one = |c: &Vec<f32>| {
            // Running sums, first along the rows, then down; the edges go on.
            let n = (2 * r + 1) as f32;
            let mut rows = vec![0f32; w * h];
            for (o, v) in rows.chunks_exact_mut(w).zip(c.chunks_exact(w)) {
                let at = |x: i64| v[x.clamp(0, w as i64 - 1) as usize];
                let mut sum: f32 = (-(r as i64)..=r as i64).map(at).sum();
                for (x, o) in (0i64..).zip(o.iter_mut()) {
                    *o = sum;
                    sum += at(x + r as i64 + 1) - at(x - r as i64);
                }
            }
            let line = |y: i64| &rows[y.clamp(0, h as i64 - 1) as usize * w..][..w];
            let mut sum = vec![0f32; w];
            (-(r as i64)..=r as i64)
                .for_each(|y| sum.iter_mut().zip(line(y)).for_each(|(s, v)| *s += v));
            let mut out = vec![0f32; w * h];
            for (y, (o, v)) in (0i64..).zip(out.chunks_exact_mut(w).zip(c.chunks_exact(w))) {
                o.iter_mut().zip(v).zip(&sum).for_each(|((o, v), s)| *o = v - s / (n * n) + 128.0);
                let (new, old) = (line(y + r as i64 + 1), line(y - r as i64));
                sum.iter_mut().zip(new.iter().zip(old)).for_each(|(s, (a, b))| *s += a - b);
            }
            out
        };
        Self { w, h, c: std::array::from_fn(|i| one(&self.c[i])) }
    }

    /// Grain taken off: each pixel with a little of its eight neighbours.
    pub fn calmed(&self) -> Self {
        let (w, h) = (self.w, self.h);
        let one = |c: &Vec<f32>| {
            let line = |v: &[f32], step: usize, n: usize, i: usize, at: usize| {
                let (a, b) =
                    (if at > 0 { i - step } else { i }, if at + 1 < n { i + step } else { i });
                0.25 * v[a] + 0.5 * v[i] + 0.25 * v[b]
            };
            let rows: Vec<f32> = (0..w * h).map(|i| line(c, 1, w, i, i % w)).collect();
            (0..w * h).map(|i| line(&rows, w, h, i, i / w)).collect()
        };
        Self { w, h, c: std::array::from_fn(|k| one(&self.c[k])) }
    }

    /// The colour between pixels; the border goes on outside.
    pub fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (i, [a, b, c, d]) = corners(self.w, self.h, x, y);
        std::array::from_fn(|k| {
            let v = &self.c[k];
            v[i[0]] * a + v[i[1]] * b + v[i[2]] * c + v[i[3]] * d
        })
    }
}

/// The four pixels round a place and what each weighs.
#[inline]
pub fn corners(w: usize, h: usize, x: f32, y: f32) -> ([usize; 4], [f32; 4]) {
    let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    (
        [y0 * w + x0, y0 * w + x1, y1 * w + x0, y1 * w + x1],
        [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy],
    )
}

/// One value between pixels.
pub fn between(v: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let (i, k) = corners(w, h, x, y);
    (0..4).map(|n| v[i[n]] * k[n]).sum()
}

/// Smooths values, but not across the picture's edges: each row and column is
/// solved exactly, three times over (Min and others, "Fast global image
/// smoothing", 2014). `far` is how far values reach, `tight` how small a step
/// of colour already counts as an edge.
pub fn along<const N: usize>(v: &mut [Vec<f32>; N], guide: &Planes, far: f32, tight: f32) {
    let (w, h) = (guide.w, guide.h);
    let table: Vec<f32> = (0..256).map(|d| (-(d as f32) / tight).exp()).collect();
    let step = |a: usize, b: usize| {
        let d = (0..3).map(|k| (guide.c[k][a] - guide.c[k][b]).abs()).fold(0.0, f32::max);
        table[(d as usize).min(255)]
    };
    const ROUNDS: i32 = 3;
    // To the next in the row, and to the one under it.
    let across: Vec<f32> =
        (0..w * h).map(|i| if i % w + 1 < w { step(i, i + 1) } else { 0.0 }).collect();
    let down: Vec<f32> =
        (0..w * h).map(|i| if i + w < w * h { step(i, i + w) } else { 0.0 }).collect();
    let mut c = vec![0f32; w * h];
    for t in 1..=ROUNDS {
        let l = 1.5 * 4f32.powi(ROUNDS - t) / (4f32.powi(ROUNDS) - 1.0) * far;
        for y in 0..h {
            let row = y * w;
            let mut before = 0.0;
            for x in 0..w {
                let i = row + x;
                let (a, b) = (l * before, l * across[i]);
                before = across[i];
                let last = if x > 0 { c[i - 1] } else { 0.0 };
                let m = 1.0 / (1.0 + a + b - a * last);
                c[i] = b * m;
                for f in v.iter_mut() {
                    let last = if x > 0 { f[i - 1] } else { 0.0 };
                    f[i] = (f[i] + a * last) * m;
                }
            }
            for f in v.iter_mut() {
                for x in (0..w - 1).rev() {
                    f[row + x] += c[row + x] * f[row + x + 1];
                }
            }
        }
        // All columns at once, row by row.
        for y in 0..h {
            for i in y * w..(y + 1) * w {
                let a = if y > 0 { l * down[i - w] } else { 0.0 };
                let b = l * down[i];
                let last = if y > 0 { c[i - w] } else { 0.0 };
                c[i] = 1.0 / (1.0 + a + b - a * last);
            }
            for f in v.iter_mut() {
                for i in y * w..(y + 1) * w {
                    let last = if y > 0 { l * down[i - w] * f[i - w] } else { 0.0 };
                    f[i] = (f[i] + last) * c[i];
                }
            }
            for i in y * w..(y + 1) * w {
                c[i] *= l * down[i];
            }
        }
        for f in v.iter_mut() {
            for i in (0..w * (h - 1)).rev() {
                f[i] += c[i] * f[i + w];
            }
        }
    }
}

/// How far each pixel is from the nearest one that is `on`, in pixels
/// (Felzenszwalb and Huttenlocher's exact distance).
pub fn away(on: impl Fn(usize) -> bool, w: usize, h: usize) -> Vec<f32> {
    const NONE: f32 = 1e12;
    let mut v: Vec<f32> = (0..w * h).map(|i| if on(i) { 0.0 } else { NONE }).collect();
    let n = w.max(h);
    let (mut place, mut edge, mut own) = (vec![0usize; n], vec![0f32; n + 1], vec![0f32; n]);
    let mut line = |v: &mut [f32], from: usize, step: usize, n: usize| {
        (0..n).for_each(|i| own[i] = v[from + i * step]);
        let mut k = 0;
        (place[0], edge[0], edge[1]) = (0, -NONE, NONE);
        let meet = |q: usize, p: usize, own: &[f32]| {
            let sq = |v: usize| (v * v) as f32;
            ((own[q] + sq(q)) - (own[p] + sq(p))) / (2 * q - 2 * p) as f32
        };
        for q in 1..n {
            let mut s = meet(q, place[k], &own);
            while k > 0 && s <= edge[k] {
                k -= 1;
                s = meet(q, place[k], &own);
            }
            k = if s <= edge[k] { 0 } else { k + 1 };
            (place[k], edge[k], edge[k + 1]) = (q, if k == 0 { -NONE } else { s }, NONE);
        }
        k = 0;
        for q in 0..n {
            while edge[k + 1] < q as f32 {
                k += 1;
            }
            let d = q as f32 - place[k] as f32;
            v[from + q * step] = d * d + own[place[k]];
        }
    };
    (0..w).for_each(|x| line(&mut v, x, w, h));
    (0..h).for_each(|y| line(&mut v, y * w, 1, w));
    v.iter_mut().for_each(|d| *d = d.sqrt());
    v
}

/// How deep inside (above 0) or outside (below 0) of a shape each pixel lies;
/// its edge runs between the pixels.
pub fn depth(on: &[bool], w: usize, h: usize) -> Vec<f32> {
    let (inside, outside) = (away(|i| !on[i], w, h), away(|i| on[i], w, h));
    inside.iter().zip(&outside).map(|(a, b)| if *a > 0.0 { a - 0.5 } else { 0.5 - b }).collect()
}

/// Values known in some places (weight above 0) carried on smoothly to all
/// others, from coarse to fine.
pub fn spread<const N: usize>(v: &mut [([f32; N], f32)], w: usize, h: usize) {
    if w * h <= 1 {
        return;
    }
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let mut half = vec![([0f32; N], 0f32); hw * hh];
    for (i, (a, k)) in v.iter().enumerate() {
        let o = &mut half[i / w / 2 * hw + i % w / 2];
        (0..N).for_each(|n| o.0[n] += a[n] * k);
        o.1 += k;
    }
    for o in half.iter_mut().filter(|o| o.1 > 0.0) {
        o.0.iter_mut().for_each(|n| *n /= o.1);
        o.1 = o.1.min(1.0);
    }
    if half.iter().any(|o| o.1 < 1.0) && half.iter().any(|o| o.1 > 0.0) {
        spread(&mut half, hw, hh);
    }
    for (i, o) in v.iter_mut().enumerate().filter(|(_, o)| o.1 < 1.0) {
        let at = [i % w, i / w].map(|x| x as f32 / 2.0 - 0.25);
        let (c, k) = corners(hw, hh, at[0], at[1]);
        for n in 0..N {
            let from: f32 = (0..4).map(|j| half[c[j]].0[n] * k[j]).sum();
            o.0[n] = o.0[n] * o.1 + from * (1.0 - o.1);
        }
        o.1 = 1.0;
    }
}

/// The mean of all values within `r` pixels, across and down.
pub fn mean_near(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = vec![0f32; w * h];
    for (row, out) in v.chunks(w).zip(a.chunks_mut(w)) {
        let mut s: f64 = row[..r.min(w)].iter().map(|v| f64::from(*v)).sum();
        for x in 0..w {
            if x + r < w {
                s += f64::from(row[x + r]);
            }
            if x > r {
                s -= f64::from(row[x - r - 1]);
            }
            out[x] = (s / ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f64) as f32;
        }
    }
    let mut out = vec![0f32; w * h];
    let mut s = vec![0f64; w];
    for y in 0..r.min(h) {
        s.iter_mut().zip(&a[y * w..]).for_each(|(s, v)| *s += f64::from(*v));
    }
    for y in 0..h {
        if y + r < h {
            s.iter_mut().zip(&a[(y + r) * w..]).for_each(|(s, v)| *s += f64::from(*v));
        }
        if y > r {
            s.iter_mut().zip(&a[(y - r - 1) * w..]).for_each(|(s, v)| *s -= f64::from(*v));
        }
        let n = ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as f64;
        out[y * w..(y + 1) * w].iter_mut().zip(&s).for_each(|(o, s)| *o = (*s / n) as f32);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_is_calmed_and_light_stays() {
        let mut p = Planes::new(9, 7);
        p.c[1].fill(80.0);
        p.c[0][3 * 9 + 4] = 16.0;
        let q = p.calmed();
        assert_eq!(q.c[1], p.c[1]);
        assert_eq!([q.c[0][3 * 9 + 4], q.c[0][3 * 9 + 5], q.c[0][2 * 9 + 3]], [4.0, 2.0, 1.0]);
        assert_eq!(q.c[0].iter().sum::<f32>(), 16.0);
    }

    #[test]
    fn a_picture_of_any_size_is_made_smaller() {
        let mut p = Planes::new(7, 5);
        (0..35).for_each(|i| p.put(i, [(i % 7) as f32, (i / 7) as f32, 1.0]));
        let q = p.carried_on(9, 6).smaller(3);
        assert_eq!((q.w, q.h, q.c[2][5]), (3, 2, 1.0));
        assert!(
            (q.c[0][0] - 1.0).abs() < 1e-5
                && (q.c[0][2] - 6.0).abs() < 1e-5
                && (q.c[1][3] - 11.0 / 3.0).abs() < 1e-5,
            "{q:?}"
        );
    }

    #[test]
    fn distances_are_exact() {
        let (w, h) = (37, 23);
        let on = |i: usize| i == 5 * w + 7 || i == 20 * w + 30 || i == 20 * w + 31;
        let d = away(on, w, h);
        for (i, d) in d.iter().enumerate() {
            let near = (0..w * h).filter(|j| on(*j)).map(|j| {
                let k = [i % w, i / w, j % w, j / w].map(|v| v as f32);
                (k[0] - k[2]).hypot(k[1] - k[3])
            });
            assert!((near.fold(f32::MAX, f32::min) - d).abs() < 1e-3, "{i}");
        }
        assert!(away(|_| false, 4, 4)[0] > 1e5);
    }

    #[test]
    fn values_stop_at_an_edge_and_reach_everywhere_else() {
        let (w, h) = (60, 40);
        let mut guide = Planes::new(w, h);
        (0..w * h).filter(|i| i % w >= 25).for_each(|i| guide.put(i, [90.0, 40.0, 40.0]));
        // Known in two places only.
        let mut v = [vec![0f32; w * h], vec![0f32; w * h]];
        for (i, k) in [(20 * w + 3, 1.0), (9 * w + 55, -1.0)] {
            (v[0][i], v[1][i]) = (k, 1.0);
        }
        along(&mut v, &guide, 4000.0, 6.0);
        for i in 0..w * h {
            let told = v[0][i] / v[1][i];
            assert!(
                (told - if i % w < 25 { 1.0 } else { -1.0 }).abs() < 0.05,
                "{} {}: {told}",
                i % w,
                i / w
            );
        }
    }

    #[test]
    fn known_values_stay_and_go_on_between() {
        let (w, h) = (33, 20);
        let mut v: Vec<([f32; 1], f32)> = (0..w * h)
            .map(|i| ([(i % w) as f32], if i % w % 8 == 0 { 1.0 } else { 0.0 }))
            .collect();
        spread(&mut v, w, h);
        for (i, (v, _)) in v.iter().enumerate() {
            assert!(
                (v[0] - (i % w) as f32).abs() < if i % w % 8 == 0 { 1e-6 } else { 3.6 },
                "{} {}",
                i % w,
                v[0]
            );
        }
        let flat = mean_near(&vec![2.0; w * h], w, h, 4);
        assert!(flat.iter().all(|v| (v - 2.0).abs() < 1e-5));
        assert_eq!(shared(50, |i| i * i)[49], 2401);
    }
}
