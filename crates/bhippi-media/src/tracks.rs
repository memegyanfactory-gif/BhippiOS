//! Many points followed at once, each found by itself: what camera tracking,
//! steadying and flat things with something in front of them rest on.
//!
//! A point is a small patch with something drawn on it in both directions. From
//! frame to frame it is moved by Lucas and Kanade's way, from coarse to fine;
//! then it is laid on exactly as it looked when it was first seen, turned and
//! stretched where needed, so that small mistakes never add up. It ends where
//! it no longer looks like itself, or where following it back leads elsewhere.

use bhippi_draw::Pic;

use crate::geo::{P, add, far, mul, sub};
use crate::planes::shared;
use crate::point::{How, Pose, solve};

/// A picture in one shade, and its smaller sizes, each half the one before:
/// pixel x of a size is pixel 2x of the one before.
pub struct Gray {
    all: Vec<(usize, usize, Vec<f32>)>,
}

impl Gray {
    pub fn of(p: &Pic) -> Self {
        let first: Vec<f32> = p
            .px
            .iter()
            .map(|c| 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]))
            .collect();
        let mut all = vec![(p.w, p.h, first)];
        while all.len() < 6 {
            let (w, h, v) = &all[all.len() - 1];
            if *w.min(h) < 49 {
                break;
            }
            let next = half(v, *w, *h);
            all.push(next);
        }
        Self { all }
    }

    pub fn size(&self) -> [usize; 2] {
        [self.all[0].0, self.all[0].1]
    }
}

fn half(v: &[f32], w: usize, h: usize) -> (usize, usize, Vec<f32>) {
    let (sw, sh) = (w.div_ceil(2), h.div_ceil(2));
    const K: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
    let mut rows = vec![0f32; sw * h];
    for (o, r) in rows.chunks_exact_mut(sw).zip(v.chunks_exact(w)) {
        for (x, o) in o.iter_mut().enumerate() {
            let c = 2 * x;
            *o = if c >= 2 && c + 2 < w {
                K[0] * (r[c - 2] + r[c + 2]) + K[1] * (r[c - 1] + r[c + 1]) + K[2] * r[c]
            } else {
                (0..5).map(|k| K[k] * r[(c + k).saturating_sub(2).min(w - 1)]).sum()
            };
        }
    }
    let mut out = vec![0f32; sw * sh];
    for (y, o) in out.chunks_exact_mut(sw).enumerate() {
        for (k, weight) in K.iter().enumerate() {
            let row = (2 * y + k).saturating_sub(2).min(h - 1) * sw;
            o.iter_mut().zip(&rows[row..row + sw]).for_each(|(o, r)| *o += weight * r);
        }
    }
    (sw, sh, out)
}

/// Reads a square of samples round a place, one pixel apart, evenly between
/// pixels. None when it does not lie inside.
fn square<const N: usize>(v: &[f32], w: usize, h: usize, at: P, out: &mut [f32]) -> Option<()> {
    let r = (N / 2) as f64;
    let (x, y) = (at[0] - r, at[1] - r);
    if !(x >= 0.0 && y >= 0.0 && x + N as f64 <= (w - 1) as f64 && y + N as f64 <= (h - 1) as f64) {
        return None;
    }
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let k = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    for (j, o) in out.as_chunks_mut::<N>().0.iter_mut().enumerate() {
        let a = &v[(y0 + j) * w + x0..][..=N];
        let b = &v[(y0 + j + 1) * w + x0..][..=N];
        for i in 0..N {
            o[i] = k[0] * a[i] + k[1] * a[i + 1] + k[2] * b[i] + k[3] * b[i + 1];
        }
    }
    Some(())
}

/// Moves a place from one frame to the next, from coarse to fine; `go` is how
/// far it is thought to have moved.
fn moved(from: &Gray, at: P, to: &Gray, go: P, top: usize) -> Option<P> {
    const N: usize = 15;
    const M: usize = N + 2;
    let mut u = go;
    let mut good = false;
    for l in (0..=top.min(from.all.len() - 1)).rev() {
        let k = f64::from(1u32 << l);
        let (w, h, a) = &from.all[l];
        let b = &to.all[l].2;
        let c = mul(at, 1.0 / k);
        let mut t = [0f32; M * M];
        good = false;
        if square::<M>(a, *w, *h, c, &mut t).is_none() {
            continue;
        }
        let mut g = [[0f32; 2]; N * N];
        let mut own = [0f32; N * N];
        let mut mean = [0f32; 2];
        for y in 0..N {
            for x in 0..N {
                let i = (y + 1) * M + x + 1;
                let one = [0.5 * (t[i + 1] - t[i - 1]), 0.5 * (t[i + M] - t[i - M])];
                (g[y * N + x], own[y * N + x]) = (one, t[i]);
                (mean[0], mean[1]) = (mean[0] + one[0], mean[1] + one[1]);
            }
        }
        let n = (N * N) as f32;
        let (mut xx, mut xy, mut yy) = (0f32, 0f32, 0f32);
        for g in &mut g {
            *g = [g[0] - mean[0] / n, g[1] - mean[1] / n];
            (xx, xy, yy) = (xx + g[0] * g[0], xy + g[0] * g[1], yy + g[1] * g[1]);
        }
        let det = xx * yy - xy * xy;
        if det < 1e-3 * (xx + yy).powi(2) || xx + yy < 60.0 {
            continue;
        }
        let mut d = mul(u, 1.0 / k);
        let mut s = [0f32; N * N];
        let mut inside = true;
        for _ in 0..12 {
            if square::<N>(b, *w, *h, add(c, d), &mut s).is_none() {
                inside = false;
                break;
            }
            let (mut ex, mut ey) = (0f32, 0f32);
            for i in 0..N * N {
                let e = s[i] - own[i];
                (ex, ey) = (ex + g[i][0] * e, ey + g[i][1] * e);
            }
            let by = [(yy * ex - xy * ey) / det, (xx * ey - xy * ex) / det];
            d = [d[0] - f64::from(by[0]), d[1] - f64::from(by[1])];
            if by[0].hypot(by[1]) < 0.01 {
                break;
            }
        }
        if inside {
            // A coarse size that runs off says nothing.
            if far(d, mul(u, 1.0 / k)) < 8.0 {
                u = mul(d, k);
                good = true;
            }
        } else if l == 0 {
            return None;
        }
    }
    good.then_some(u)
}

const SIDE: usize = 21;
const NEAR: usize = 9;

/// How a point looked when it was first seen, evened in light, and what small
/// changes do to that look.
#[derive(Clone)]
struct Own {
    /// The same look at half its size, for looking round.
    coarse: [f32; NEAR * NEAR],
    t: Vec<f32>,
    j: Vec<[f32; 6]>,
    inv: [[f64; 6]; 6],
}

/// Reads the patch as it lies in a frame, smoothly between pixels, evened in
/// light. Also gives its contrast.
fn seen(
    v: &[f32],
    w: usize,
    h: usize,
    at: P,
    a: &[[f64; 2]; 2],
    side: usize,
    out: &mut [f32],
) -> Option<f32> {
    let r = (side / 2) as f64;
    let reach = |k: usize| r * (a[k][0].abs() + a[k][1].abs()) + 2.0;
    if at[0] - reach(0) < 0.0
        || at[1] - reach(1) < 0.0
        || at[0] + reach(0) > (w - 1) as f64
        || at[1] + reach(1) > (h - 1) as f64
    {
        return None;
    }
    for (i, o) in out.iter_mut().enumerate() {
        let (x, y) = ((i % side) as f64 - r, (i / side) as f64 - r);
        let (x, y) = (at[0] + a[0][0] * x + a[0][1] * y, at[1] + a[1][0] * x + a[1][1] * y);
        let (x0, y0) = (x as usize, y as usize);
        let (kx, ky) = (
            crate::point::cubic((x - x0 as f64) as f32),
            crate::point::cubic((y - y0 as f64) as f32),
        );
        let mut sum = 0.0;
        for (j, ky) in ky.iter().enumerate() {
            let row = &v[(y0 + j - 1) * w + x0 - 1..][..4];
            sum += ky * (kx[0] * row[0] + kx[1] * row[1] + kx[2] * row[2] + kx[3] * row[3]);
        }
        *o = sum;
    }
    let n = out.len() as f32;
    let mean = out.iter().sum::<f32>() / n;
    out.iter_mut().for_each(|o| *o -= mean);
    let long = out.iter().map(|v| v * v).sum::<f32>().sqrt();
    if long < 1.0 {
        return None;
    }
    out.iter_mut().for_each(|o| *o /= long);
    Some(long)
}

const STILL: [[f64; 2]; 2] = [[1.0, 0.0], [0.0, 1.0]];

impl Own {
    fn new(g: &Gray, at: P) -> Option<Self> {
        const BIG: usize = SIDE + 2;
        let (w, h, v) = &g.all[0];
        let mut big = [0f32; BIG * BIG];
        let long = seen(v, *w, *h, at, &STILL, BIG, &mut big)?;
        let n = SIDE * SIDE;
        let (mut t, mut j) = (vec![0f32; n], vec![[0f32; 6]; n]);
        for i in 0..n {
            let (x, y) = (i % SIDE, i / SIDE);
            let k = (y + 1) * BIG + x + 1;
            let (gx, gy) = (0.5 * (big[k + 1] - big[k - 1]), 0.5 * (big[k + BIG] - big[k - BIG]));
            let (ux, uy) = (x as f32 - (SIDE / 2) as f32, y as f32 - (SIDE / 2) as f32);
            t[i] = big[k];
            j[i] = [gx, gy, gx * ux, gx * uy, gy * ux, gy * uy];
        }
        // Evened in light, so are the changes.
        let mean = t.iter().sum::<f32>() / n as f32;
        t.iter_mut().for_each(|v| *v -= mean);
        let inner = t.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
        t.iter_mut().for_each(|v| *v /= inner);
        j.iter_mut().flatten().for_each(|v| *v /= inner);
        for k in 0..6 {
            let m = j.iter().map(|j| j[k]).sum::<f32>() / n as f32;
            let on = j.iter().zip(&t).map(|(j, t)| j[k] * t).sum::<f32>();
            j.iter_mut().zip(&t).for_each(|(j, t)| j[k] -= m + on * t);
        }
        let mut a = [[0f64; 6]; 6];
        for j in &j {
            for r in 0..6 {
                (0..6).for_each(|c| a[r][c] += f64::from(j[r] * j[c]));
            }
        }
        // Stretching and turning are held back where the patch hardly tells
        // them from moving.
        let grain = (9.0 / f64::from(long * inner)).powi(2);
        (2..6).for_each(|k| a[k][k] += grain / (0.05 * 0.05));
        const K: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
        let mut coarse = [0f32; NEAR * NEAR];
        for (i, c) in coarse.iter_mut().enumerate() {
            let (x, y) = (2 * (i % NEAR), 2 * (i / NEAR));
            *c = (0..25).map(|k| K[k % 5] * K[k / 5] * t[(y + k / 5) * SIDE + x + k % 5]).sum();
        }
        evened(&mut coarse);
        Some(Self { coarse, t, j, inv: turned(a)? })
    }

    /// The place within `reach` pixels where it is most alike.
    fn sought(&self, g: &Gray, at: P, reach: f64) -> Option<P> {
        let (w, h, v) = g.all.get(1)?;
        let mut s = [0f32; NEAR * NEAR];
        let n = (reach / 2.0).ceil() as i64;
        let mut best = (0.6f32, None);
        for (y, x) in (-n..=n).flat_map(|y| (-n..=n).map(move |x| (y, x))) {
            let to = [at[0] / 2.0 + x as f64, at[1] / 2.0 + y as f64];
            if square::<NEAR>(v, *w, *h, to, &mut s).is_none() {
                continue;
            }
            evened(&mut s);
            let alike: f32 = s.iter().zip(&self.coarse).map(|(a, b)| a * b).sum();
            if alike > best.0 {
                best = (alike, Some(mul(to, 2.0)));
            }
        }
        best.1
    }

    /// Lays it on a frame from a place that is nearly right: where it lies, how
    /// it is stretched, how alike it is, and how far off it may be.
    fn laid(
        &self,
        g: &Gray,
        mut at: P,
        mut a: [[f64; 2]; 2],
    ) -> Option<(P, [[f64; 2]; 2], f64, f64)> {
        let (w, h, v) = &g.all[0];
        let mut s = vec![0f32; SIDE * SIDE];
        let mut left = 2.0;
        for round in 0..14 {
            seen(v, *w, *h, at, &a, SIDE, &mut s)?;
            let (mut b, mut e2) = ([0f64; 6], 0.0);
            for ((s, t), j) in s.iter().zip(&self.t).zip(&self.j) {
                let e = s - t;
                e2 += f64::from(e * e);
                (0..6).for_each(|k| b[k] += f64::from(e * j[k]));
            }
            left = e2;
            if round == 13 {
                break;
            }
            let d: [f64; 6] = std::array::from_fn(|r| (0..6).map(|c| self.inv[r][c] * b[c]).sum());
            let m = [[1.0 + d[2], d[3]], [d[4], 1.0 + d[5]]];
            let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
            if det.abs() < 0.2 {
                return None;
            }
            let back = [[m[1][1] / det, -m[0][1] / det], [-m[1][0] / det, m[0][0] / det]];
            a = std::array::from_fn(|r| {
                std::array::from_fn(|c| a[r][0] * back[0][c] + a[r][1] * back[1][c])
            });
            at = [at[0] - a[0][0] * d[0] - a[0][1] * d[1], at[1] - a[1][0] * d[0] - a[1][1] * d[1]];
            if d[0].hypot(d[1]) < 0.003 {
                break;
            }
        }
        let grain = left / (SIDE * SIDE - 8) as f64;
        // Neighbouring pixels err alike.
        let off = (4.0 * grain * (self.inv[0][0] + self.inv[1][1])).sqrt();
        Some((at, a, 1.0 - left / 2.0, off))
    }
}

/// Without its mean, and of length one.
fn evened(v: &mut [f32]) {
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    let long = v.iter().map(|v| (v - mean).powi(2)).sum::<f32>().sqrt().max(1e-6);
    v.iter_mut().for_each(|v| *v = (*v - mean) / long);
}

/// Turns a table of six round, by Gauss' way.
fn turned(a: [[f64; 6]; 6]) -> Option<[[f64; 6]; 6]> {
    let mut m = [[0f64; 12]; 6];
    for r in 0..6 {
        m[r][..6].copy_from_slice(&a[r]);
        m[r][6 + r] = 1.0;
    }
    for i in 0..6 {
        let p = (i..6).max_by(|x, y| m[*x][i].abs().total_cmp(&m[*y][i].abs()))?;
        m.swap(i, p);
        let own = m[i][i];
        if own.abs() < 1e-10 {
            return None;
        }
        m[i].iter_mut().for_each(|v| *v /= own);
        let row = m[i];
        for r in (0..6).filter(|r| *r != i) {
            let f = m[r][i];
            m[r].iter_mut().zip(&row).for_each(|(v, o)| *v -= f * o);
        }
    }
    Some(std::array::from_fn(|r| std::array::from_fn(|c| m[r][6 + c])))
}

/// Good places to follow: the clearest corner of each cell that has no point
/// yet, best first.
fn clear(g: &Gray, cell: f64, taken: &[(P, f64)], on: &dyn Fn(P) -> bool) -> Vec<P> {
    let l = usize::from(g.all[0].0.max(g.all[0].1) > 1500).min(g.all.len() - 1);
    let k = f64::from(1u32 << l);
    let (w, h, v) = &g.all[l];
    let (w, h) = (*w, *h);
    const R: usize = 3;
    // The mean of the slopes' products over a small square.
    let rows = shared(3, |which| {
        let mut p = vec![0f32; w * h];
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                let (gx, gy) = (0.5 * (v[i + 1] - v[i - 1]), 0.5 * (v[i + w] - v[i - w]));
                p[i] = [gx * gx, gx * gy, gy * gy][which];
            }
        }
        // First along the rows, then down.
        let mut q = vec![0f32; w * h];
        for (o, r) in q.chunks_exact_mut(w).zip(p.chunks_exact(w)) {
            let mut sum: f32 = r[..2 * R + 1].iter().sum();
            for x in R..w - R {
                o[x] = sum;
                if x + R + 1 < w {
                    sum += r[x + R + 1] - r[x - R];
                }
            }
        }
        let mut out = vec![0f32; w * h];
        let mut sum = vec![0f32; w];
        (0..2 * R + 1).for_each(|y| sum.iter_mut().zip(&q[y * w..]).for_each(|(s, v)| *s += v));
        for y in R..h - R {
            out[y * w..(y + 1) * w].copy_from_slice(&sum);
            if y + R + 1 < h {
                for x in 0..w {
                    sum[x] += q[(y + R + 1) * w + x] - q[(y - R) * w + x];
                }
            }
        }
        out
    });
    let n = ((2 * R + 1) * (2 * R + 1)) as f32;
    let least: Vec<f32> = (0..w * h)
        .map(|i| {
            (0.5 * (rows[0][i] + rows[2][i])
                - (0.25 * (rows[0][i] - rows[2][i]).powi(2) + rows[1][i].powi(2)).sqrt())
                / n
        })
        .collect();
    let mut some: Vec<f32> = least.iter().step_by(37).copied().collect();
    let mid = some.len() / 2;
    let usual = *some.select_nth_unstable_by(mid, f32::total_cmp).1;
    let edge = (4.0 * usual).max(6.0);
    let c = cell / k;
    let (cw, ch) = ((w as f64 / c).ceil() as usize, (h as f64 / c).ceil() as usize);
    let mut free = vec![true; w * h];
    for (p, round) in taken {
        let [x, y, r] = [p[0] / k, p[1] / k, round / k];
        for j in (y - r).max(0.0) as usize..((y + r + 1.0).max(0.0) as usize).min(h) {
            for i in (x - r).max(0.0) as usize..((x + r + 1.0).max(0.0) as usize).min(w) {
                free[j * w + i] &= (i as f64 - x).hypot(j as f64 - y) > r;
            }
        }
    }
    let mut best = vec![(edge, usize::MAX); cw * ch];
    let rim = (SIDE / 2 + 3).max((14.0 / k) as usize);
    for y in rim..h.saturating_sub(rim) {
        for x in rim..w.saturating_sub(rim) {
            let i = y * w + x;
            let b = &mut best[(y as f64 / c) as usize * cw + (x as f64 / c) as usize];
            if least[i] > b.0 && free[i] {
                *b = (least[i], i);
            }
        }
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<P> = Vec::new();
    for (_, i) in best.into_iter().filter(|b| b.1 != usize::MAX) {
        let p = [(i % w) as f64 * k, (i / w) as f64 * k];
        if out.iter().all(|q| far(p, *q) > 0.6 * cell) && on(p) {
            out.push(p);
        }
    }
    out
}

/// One followed point: where it is in the frames from its first one on. Where
/// it was hidden or outside the picture its place is no number (NaN).
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub from: usize,
    pub at: Vec<P>,
    /// How far off it may be in each, in pixels.
    pub off: Vec<f32>,
}

impl Track {
    pub fn on(&self, frame: usize) -> Option<P> {
        self.at.get(frame.checked_sub(self.from)?).copied().filter(|p| p[0].is_finite())
    }

    pub fn last(&self) -> usize {
        self.from + self.at.len() - 1
    }

    /// The frames in which it was seen, with its place and its doubt.
    pub fn seen(&self) -> impl Iterator<Item = (usize, P, f64)> + '_ {
        self.at
            .iter()
            .zip(&self.off)
            .enumerate()
            .filter(|(_, (p, _))| p[0].is_finite())
            .map(|(k, (p, off))| (self.from + k, *p, f64::from(*off)))
    }
}

pub struct Points {
    pub count: usize,
    pub size: [usize; 2],
    pub tracks: Vec<Track>,
    /// How the picture as a whole seems to have gone from the frame before,
    /// for the frames where that had to be searched for.
    pub leaps: Vec<Option<P>>,
    /// Where the thread was torn: how far the picture lies in a later frame
    /// from where it lay in an earlier one.
    pub bridges: Vec<(usize, usize, P)>,
}

/// A point out of sight: since which frame, and where it would be now had it
/// gone with those round it.
struct Gone {
    live: Live,
    since: usize,
    guess: P,
}

/// So many frames a point out of sight is waited for.
const WAITED: usize = 150;

#[derive(Clone)]
struct Live {
    track: usize,
    /// The frame it was first seen in.
    since: usize,
    at: P,
    go: P,
    own: Own,
    a: [[f64; 2]; 2],
}

/// Follows up to about `most` points at a time through all frames. `cut` says
/// whether another shot begins at a frame; `on` where points may be found.
/// Points that something hides, that leave the picture, or that a leap of the
/// whole picture loses are found again when they come back.
pub fn points(
    count: usize,
    get: &(dyn Fn(usize) -> Option<Gray> + Sync),
    most: usize,
    cut: &dyn Fn(usize) -> bool,
    on: &dyn Fn(usize, P) -> bool,
) -> Points {
    let mut out = Points {
        count,
        size: [0; 2],
        tracks: Vec::new(),
        leaps: vec![None; count],
        bridges: Vec::new(),
    };
    let mut live: Vec<Live> = Vec::new();
    let mut gone: Vec<Gone> = Vec::new();
    // The last frame of which the lost points' places are known, when the
    // thread was torn.
    let mut torn: Option<(usize, Gray)> = None;
    let mut was: Option<Gray> = None;
    let mut ready: std::collections::VecDeque<Option<Gray>> = std::collections::VecDeque::new();
    let mut cell = 0.0;
    let mut limit = 0.2;
    // Where points stopped looking like themselves: no new ones there.
    let mut odd: Vec<(usize, P)> = Vec::new();
    for i in 0..count {
        if ready.is_empty() {
            ready.extend(shared((count - i).min(6), |k| get(i + k)));
        }
        let Some(is) = ready.pop_front().flatten() else {
            (was, live, gone, torn) = (None, Vec::new(), Vec::new(), None);
            continue;
        };
        if cell == 0.0 {
            out.size = is.size();
            cell = ((out.size[0] * out.size[1]) as f64 / most.max(1) as f64).sqrt().max(12.0);
        }
        if cut(i) {
            (live, gone, torn, odd) = (Vec::new(), Vec::new(), None, Vec::new());
        }
        if let Some(was) = was.take()
            && !live.is_empty()
        {
            let mut found = all(&live, &was, &is, &|k| Some(live[k].go));
            if found.iter().filter(|f| f.is_some()).count() * 5 < live.len() * 3
                && let Some((shift, sure)) = leapt(&was, &is)
            {
                out.leaps[i] = Some(shift);
                if sure {
                    // The whole picture leapt: from there each finds its
                    // place, and what seems to have gone elsewhere is only
                    // something alike.
                    let again = all(&live, &was, &is, &|_| Some(shift));
                    let reach = 0.06 * out.size[0].max(out.size[1]) as f64;
                    for ((f, again), l) in found.iter_mut().zip(again).zip(&live) {
                        let went = |f: &Found| far(sub(f.at, l.at), shift) < reach;
                        *f = f.take().filter(went).or(again.filter(went));
                    }
                }
            }
            // What was not found is looked for again where its neighbours went.
            let moves = |found: &[Option<Found>]| -> Vec<(P, P)> {
                live.iter()
                    .zip(found)
                    .filter_map(|(l, f)| Some((l.at, sub(f.as_ref()?.at, l.at))))
                    .collect()
            };
            let some = moves(&found);
            if some.len() > 4 && some.len() < live.len() {
                let again =
                    all(&live, &was, &is, &|k| found[k].is_none().then(|| near(&some, live[k].at)));
                found.iter_mut().zip(again).for_each(|(f, a)| *f = f.take().or(a));
            }
            // Where a near thing's edge crosses something behind it there is
            // no real place: such a point goes with neither, and looks less and
            // less like itself. What is usual depends on the film.
            let mut all: Vec<f64> = found.iter().flatten().map(|f| f.left).collect();
            if all.len() > 7 {
                let mid = all.len() / 2;
                let usual = *all.select_nth_unstable_by(mid, f64::total_cmp).1;
                limit = (5.0 * usual).clamp(0.05, 0.2);
                for (f, l) in found.iter_mut().zip(&live) {
                    if let Some(no) = f.take_if(|f| f.left >= limit) {
                        odd.push((i, no.at));
                        // It never was a real place if that shows so soon.
                        let t = &mut out.tracks[l.track];
                        if t.at.len() < 15 {
                            t.at.clear();
                        }
                    }
                }
            }
            let some = moves(&found);
            let tears = some.len() < 5 || some.len() * 5 < live.len();
            let mut next: Vec<Live> = Vec::with_capacity(live.len());
            for (mut l, f) in live.into_iter().zip(found) {
                let Some(f) = f else {
                    // Seen for a moment only is not worth waiting for; nor
                    // what was found after the thread was torn.
                    let lived = out.tracks[l.track].at.len();
                    let long = lived > 4;
                    if lived > 0 && torn.as_ref().map_or(long || tears, |t| long && l.since <= t.0)
                    {
                        gone.push(Gone { since: i - 1, guess: l.at, live: l });
                    }
                    continue;
                };
                if next.iter().any(|n| far(n.at, f.at) < 0.25 * cell) {
                    continue;
                }
                (l.go, l.at, l.a) = (sub(f.at, l.at), f.at, f.a);
                out.tracks[l.track].put(i, f.at, f.off);
                next.push(l);
            }
            live = next;
            if torn.is_none() {
                if tears {
                    torn = Some((i - 1, was));
                } else {
                    gone.iter_mut().for_each(|g| g.guess = add(g.guess, near(&some, g.guess)));
                    odd.iter_mut()
                        .filter(|o| o.0 < i)
                        .for_each(|o| o.1 = add(o.1, near(&some, o.1)));
                }
            }
        }
        if let Some((at, before)) = &torn
            && *at + 1 < i
            && let Some((shift, true)) = leapt(before, &is)
        {
            // The torn thread is taken up again from the frame before the tear.
            let at = *at;
            let lost: Vec<usize> = (0..gone.len()).filter(|k| gone[*k].since == at).collect();
            let each: Vec<Live> = lost.iter().map(|k| gone[*k].live.clone()).collect();
            let found = all(&each, before, &is, &|_| Some(shift));
            let some: Vec<(usize, Found)> =
                lost.iter().zip(found).filter_map(|(k, f)| Some((*k, f?))).collect();
            let pairs: Vec<(P, P)> = some.iter().map(|(k, f)| (gone[*k].live.at, f.at)).collect();
            let long = out.size[0].max(out.size[1]) as f64;
            let mid = mul(out.size.map(|v| v as f64), 0.5);
            let same = agreed(&pairs, &vec![1.0; pairs.len()], How::Size, (long / 640.0).max(1.0));
            let same = same.filter(|a| {
                a.own.iter().filter(|o| **o).count() >= 6
                    && far(sub(a.pose.put(mid), mid), shift) < 0.02 * long
            });
            if let Some(same) = same {
                gone.iter_mut().for_each(|g| g.guess = same.pose.put(g.guess));
                for ((k, f), _) in some.into_iter().zip(&same.own).filter(|(_, own)| **own) {
                    let g = &gone[k];
                    live.retain(|l| far(l.at, f.at) >= 0.25 * cell);
                    out.tracks[g.live.track].put(i, f.at, f.off);
                    live.push(Live { at: f.at, a: f.a, go: [0.0; 2], ..g.live.clone() });
                }
                gone.retain(|g| live.iter().all(|l| l.track != g.live.track));
                torn = None;
            } else {
                out.bridges.push((at, i, shift));
                if out.bridges.iter().filter(|b| b.0 == at).count() > 7 || i > at + 40 {
                    (gone, torn) = (Vec::new(), None);
                }
            }
        }
        if torn.is_none() && !gone.is_empty() {
            let [w, h] = out.size.map(|v| v as f64);
            gone.retain(|g| {
                g.since + WAITED > i
                    && g.guess[0] > -0.8 * w
                    && g.guess[0] < 1.8 * w
                    && g.guess[1] > -0.8 * h
                    && g.guess[1] < 1.8 * h
            });
            if gone.len() > 500 {
                gone.drain(..gone.len() - 500);
            }
            back(
                &mut gone,
                &mut live,
                &mut out.tracks,
                &is,
                i,
                cell,
                limit.min(0.08),
                &|k| (i + k) % 3 == 0,
                &|p| on(i, p),
            );
        }
        if live.is_empty() || i % 4 == 0 {
            odd.retain(|o| o.0 + 60 > i);
            let taken: Vec<(P, f64)> = live
                .iter()
                .map(|l| (l.at, 0.6 * cell))
                .chain(odd.iter().map(|o| (o.1, 7.0)))
                .collect();
            let new = clear(&is, cell, &taken, &|p| on(i, p));
            let moves: Vec<(P, P)> = live.iter().map(|l| (l.at, l.go)).collect();
            for at in new.into_iter().take((most + most / 4).saturating_sub(live.len())) {
                let Some(own) = Own::new(&is, at) else { continue };
                out.tracks.push(Track { from: i, at: vec![at], off: vec![0.0] });
                live.push(Live {
                    track: out.tracks.len() - 1,
                    since: i,
                    at,
                    go: if moves.len() > 4 { near(&moves, at) } else { [0.0; 2] },
                    own,
                    a: STILL,
                });
            }
        }
        was = Some(is);
    }
    out.tracks.retain(|t| !t.at.is_empty());
    out
}

/// Each point's place in the next frame, from where it is thought to have gone.
fn all(
    live: &[Live],
    was: &Gray,
    is: &Gray,
    start: &(dyn Fn(usize) -> Option<P> + Sync),
) -> Vec<Option<Found>> {
    const EACH: usize = 24;
    shared(live.len().div_ceil(EACH), |c| {
        live.iter()
            .enumerate()
            .skip(c * EACH)
            .take(EACH)
            .map(|(k, l)| one(was, is, l, start(k)?))
            .collect::<Vec<_>>()
    })
    .concat()
}

/// Looks for points out of sight where they should be by now.
#[allow(clippy::too_many_arguments)]
fn back(
    gone: &mut Vec<Gone>,
    live: &mut Vec<Live>,
    tracks: &mut [Track],
    is: &Gray,
    i: usize,
    cell: f64,
    limit: f64,
    now: &(dyn Fn(usize) -> bool + Sync),
    on: &dyn Fn(P) -> bool,
) {
    let [w, h] = is.size().map(|v| v as f64);
    let list: &[Gone] = gone;
    const EACH: usize = 24;
    let found = shared(list.len().div_ceil(EACH), |c| {
        let try_one = |(k, g): (usize, &Gone)| -> Option<Found> {
            let rim = (SIDE / 2) as f64;
            if !now(k)
                || g.since >= i
                || g.guess[0] < rim
                || g.guess[1] < rim
                || g.guess[0] > w - rim
                || g.guess[1] > h - rim
            {
                return None;
            }
            let reach = (4.0 + 0.3 * (i - g.since) as f64).min(14.0);
            let from = g.live.own.sought(is, g.guess, reach)?;
            let (at, a, alike, off) = g.live.own.laid(is, from, g.live.a)?;
            let changed = (0..4)
                .map(|k| (a[k / 2][k % 2] - g.live.a[k / 2][k % 2]).abs())
                .fold(0.0, f64::max);
            (1.0 - alike < limit && changed < 0.35 && far(at, g.guess) < reach + 2.0)
                .then_some(Found { at, a, off, left: 1.0 - alike })
        };
        list.iter().enumerate().skip(c * EACH).take(EACH).map(try_one).collect::<Vec<_>>()
    })
    .concat();
    if found.iter().all(Option::is_none) {
        return;
    }
    let old = std::mem::take(gone);
    for (g, f) in old.into_iter().zip(found) {
        let Some(f) = f.filter(|f| on(f.at)) else {
            gone.push(g);
            continue;
        };
        // One that stood in for it goes; an older one stays.
        if live.iter().any(|l| far(l.at, f.at) < 0.25 * cell && l.since <= g.since) {
            continue;
        }
        live.retain(|l| far(l.at, f.at) >= 0.25 * cell);
        tracks[g.live.track].put(i, f.at, f.off);
        live.push(Live { at: f.at, a: f.a, go: [0.0; 2], ..g.live });
    }
}

impl Track {
    /// Seen in a frame again; between, it was not.
    fn put(&mut self, frame: usize, at: P, off: f64) {
        while self.from + self.at.len() < frame {
            self.at.push([f64::NAN; 2]);
            self.off.push(f32::NAN);
        }
        self.at.push(at);
        self.off.push(off as f32);
    }
}

/// How far the picture as a whole went, however far that is, found by trying
/// every shift on a small size; and whether that is sure.
pub fn leapt(was: &Gray, is: &Gray) -> Option<(P, bool)> {
    let l = was.all.iter().rposition(|s| s.0.min(s.1) >= 60).unwrap_or(0);
    let ((w, h, a), (_, _, b)) = (&was.all[l], &is.all.get(l)?);
    let (w, h) = (*w as i64, *h as i64);
    // Slopes, not light: a flash or a fade does not disturb.
    let sharp = |v: &[f32]| -> Vec<f32> {
        (0..v.len())
            .map(|i| {
                let (x, y) = (i as i64 % w, i as i64 / w);
                let at = |x: i64, y: i64| v[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
                4.0 * at(x, y) - at(x - 1, y) - at(x + 1, y) - at(x, y - 1) - at(x, y + 1)
            })
            .map(|v| v.clamp(-40.0, 40.0))
            .collect()
    };
    let (a, b) = (sharp(a), sharp(b));
    let (reach_x, reach_y) = (w * 45 / 100, h * 45 / 100);
    // Every small part of the picture votes for itself, so that a face drawn
    // anew does not outvote a whole floor.
    const PART: i64 = 9;
    let (across, down) = (w / PART, h / PART);
    let drawn: Vec<f32> = (0..across * down)
        .map(|t| {
            let (x, y) = ((t % across) * PART, (t / across) * PART);
            (y..y + PART)
                .map(|y| {
                    a[(y * w + x) as usize..][..PART as usize].iter().map(|v| v * v).sum::<f32>()
                })
                .sum()
        })
        .collect();
    let usual = drawn.iter().sum::<f32>() / drawn.len().max(1) as f32;
    let weight: Vec<f32> = drawn.iter().map(|d| (d / usual.max(1e-6)).min(1.0)).collect();
    let whole: f32 = weight.iter().sum();
    let alike = |dx: i64, dy: i64| -> f64 {
        let (mut sum, mut all) = (0f32, 0.3 * whole);
        for ty in 0..down {
            let y = ty * PART;
            if y + dy < 0 || y + dy + PART > h {
                continue;
            }
            for tx in 0..across {
                let (x, k) = (tx * PART, (ty * across + tx) as usize);
                if x + dx < 0 || x + dx + PART > w || weight[k] < 0.05 {
                    continue;
                }
                let (mut ab, mut bb) = (0f32, 0f32);
                for j in 0..PART {
                    let p = &a[((y + j) * w + x) as usize..][..PART as usize];
                    let q = &b[((y + j + dy) * w + x + dx) as usize..][..PART as usize];
                    for (p, q) in p.iter().zip(q) {
                        (ab, bb) = (ab + p * q, bb + q * q);
                    }
                }
                all += weight[k];
                sum += weight[k]
                    * ((ab / (drawn[k] * bb).sqrt().max(1e-6) - 0.25) / 0.6).clamp(0.0, 1.0);
            }
        }
        f64::from(sum / all.max(1e-6))
    };
    // The best three of each row, well apart: one of them is the runner-up.
    let rows = shared((2 * reach_y + 1) as usize, |r| {
        let dy = r as i64 - reach_y;
        let mut row: Vec<(f64, i64, i64)> =
            (-reach_x..=reach_x).map(|dx| (alike(dx, dy), dx, dy)).collect();
        row.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut some: Vec<(f64, i64, i64)> = Vec::new();
        for one in row {
            if some.iter().all(|s| (s.1 - one.1).abs() > 4) {
                some.push(one);
            }
            if some.len() == 3 {
                break;
            }
        }
        some
    })
    .concat();
    let (best, dx, dy) = rows.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))?;
    let other = rows
        .iter()
        .filter(|o| (o.1 - dx).abs().max((o.2 - dy).abs()) > 4)
        .map(|o| o.0)
        .fold(0.0, f64::max);
    // Between the steps: the top of the hill.
    let top = |a: f64, b: f64, c: f64| {
        if a + c < 2.0 * b { ((a - c) / (2.0 * (a - 2.0 * b + c))).clamp(-0.5, 0.5) } else { 0.0 }
    };
    let k = f64::from(1u32 << l);
    let fine = [
        dx as f64 + top(alike(dx - 1, dy), best, alike(dx + 1, dy)),
        dy as f64 + top(alike(dx, dy - 1), best, alike(dx, dy + 1)),
    ];
    Some((mul(fine, k), best > 0.35 || best > 0.1 && best > 1.5 * other))
}

/// The middle move of the points nearest to a place.
fn near(moves: &[(P, P)], at: P) -> P {
    let mut by: Vec<(f64, P)> = moves.iter().map(|m| (far(m.0, at), m.1)).collect();
    let k = by.len().min(9);
    by.select_nth_unstable_by(k - 1, |a, b| a.0.total_cmp(&b.0));
    let mid = |j: usize| {
        let mut v: Vec<f64> = by[..k].iter().map(|b| b.1[j]).collect();
        *v.select_nth_unstable_by(k / 2, f64::total_cmp).1
    };
    [mid(0), mid(1)]
}

#[derive(Clone)]
struct Found {
    at: P,
    a: [[f64; 2]; 2],
    off: f64,
    /// Which part of its look is not as it was: 0 for none.
    left: f64,
}

fn one(was: &Gray, is: &Gray, l: &Live, go: P) -> Option<Found> {
    let by = moved(was, l.at, is, go, 4)?;
    let to = add(l.at, by);
    // Back again it must lead to where it came from.
    let back = moved(is, to, was, mul(by, -1.0), 1)?;
    if far(add(to, back), l.at) > 0.8 {
        return None;
    }
    let (at, a, alike, off) = l.own.laid(is, to, l.a)?;
    let size = (a[0][0] * a[1][1] - a[0][1] * a[1][0]).abs().sqrt();
    (alike > 0.8 && far(at, to) < 2.5 && (0.6..1.7).contains(&size)).then_some(Found {
        at,
        a,
        off,
        left: 1.0 - alike,
    })
}

/// What most pairs of places agree on.
#[derive(Debug, Clone)]
pub struct Agreed {
    pub pose: Pose,
    /// Which pairs belong to it.
    pub own: Vec<bool>,
    /// How much of the ground it covers, of 1.
    pub covers: f64,
    /// The usual distance of those that belong to it, in pixels.
    pub off: f64,
}

/// The one move that most of the ground agrees on, whatever else moves in front
/// of it (sampling by Fischler and Bolles; what counts is how much of the
/// ground agrees, not how many points: a hand full of lines is no ground).
pub fn agreed(pairs: &[(P, P)], weight: &[f64], how: How, near: f64) -> Option<Agreed> {
    let need = match how {
        How::Move => 1,
        How::Turn | How::Size => 2,
        How::Tilt => 3,
        How::Flat => 4,
    };
    if pairs.len() < need.max(2) {
        return None;
    }
    const GRID: usize = 10;
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (p, _) in pairs {
        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k])));
    }
    let cell = |p: P| -> usize {
        let at = |k: usize| {
            (((p[k] - lo[k]) / (hi[k] - lo[k]).max(1e-9) * GRID as f64) as usize).min(GRID - 1)
        };
        at(1) * GRID + at(0)
    };
    let cells: Vec<usize> = pairs.iter().map(|p| cell(p.0)).collect();
    let mut full = [0f64; GRID * GRID];
    cells.iter().zip(weight).for_each(|(c, w)| full[*c] = full[*c].max(*w));
    let all: f64 = full.iter().sum();
    let score = |m: &Pose| -> f64 {
        let mut by = [0f64; GRID * GRID];
        for ((p, c), w) in pairs.iter().zip(&cells).zip(weight) {
            let e = far(m.put(p.0), p.1) / near;
            if e < 1.0 {
                by[*c] = by[*c].max(w * (1.0 - e * e));
            }
        }
        by.iter().sum()
    };
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut chance = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut best: Option<(f64, Pose)> = None;
    let tries = match need {
        1 => pairs.len().min(200),
        2 => 300,
        3 => 500,
        _ => 800,
    };
    for _ in 0..tries {
        let mut few: Vec<usize> = Vec::with_capacity(need);
        for _ in 0..40 {
            let k = chance(pairs.len());
            if few.len() < need && !few.iter().any(|f| cells[*f] == cells[k]) {
                few.push(k);
            }
        }
        if few.len() < need {
            continue;
        }
        let own: Vec<(P, P, f64)> = few.iter().map(|k| (pairs[*k].0, pairs[*k].1, 1.0)).collect();
        let Some(m) = fitted(&own, how) else { continue };
        let s = score(&m);
        if best.as_ref().is_none_or(|b| s > b.0) {
            best = Some((s, m));
        }
    }
    let (_, mut pose) = best?;
    // All that agree, together.
    for _ in 0..8 {
        let own: Vec<(P, P, f64)> = pairs
            .iter()
            .zip(weight)
            .filter_map(|((p, q), w)| {
                let e = far(pose.put(*p), *q) / near;
                (e < 1.0).then(|| (*p, *q, w * (1.0 - e * e).powi(2)))
            })
            .collect();
        if own.len() < need {
            break;
        }
        pose = fitted(&own, how)?;
    }
    let off: Vec<f64> = pairs.iter().map(|p| far(pose.put(p.0), p.1)).collect();
    let own: Vec<bool> = off.iter().map(|e| *e < near).collect();
    let mut kept: Vec<f64> = off.iter().copied().filter(|e| *e < near).collect();
    if kept.len() < need {
        return None;
    }
    let mid = kept.len() / 2;
    let usual = *kept.select_nth_unstable_by(mid, f64::total_cmp).1;
    Some(Agreed { pose, own, covers: score(&pose) / all.max(1e-9), off: usual })
}

/// The move that fits pairs of places best, each counting by its weight.
pub fn fitted(pairs: &[(P, P, f64)], how: How) -> Option<Pose> {
    let sum: f64 = pairs.iter().map(|p| p.2).sum();
    if sum <= 0.0 {
        return None;
    }
    // Both sides evened out, so that no large numbers swallow small ones.
    let even = |of: &dyn Fn(&(P, P, f64)) -> P| {
        let m = pairs.iter().fold([0.0; 2], |m, p| add(m, mul(of(p), p.2 / sum)));
        let r =
            (pairs.iter().map(|p| p.2 * far(of(p), m).powi(2)).sum::<f64>() / sum).sqrt().max(1e-6);
        (m, r)
    };
    let ((ma, ra), (mb, rb)) = (even(&|p| p.0), even(&|p| p.1));
    if how == How::Move {
        let d = sub(mb, ma);
        return Some(Pose([[1.0, 0.0, d[0]], [0.0, 1.0, d[1]], [0.0, 0.0, 1.0]]));
    }
    let to = |p: P, m: P, r: f64| mul(sub(p, m), 1.0 / r);
    let m = match how {
        How::Turn | How::Size => {
            let (mut c, mut s, mut n) = (0.0, 0.0, 0.0);
            for (p, q, w) in pairs {
                let (a, b) = (to(*p, ma, ra), to(*q, mb, rb));
                c += w * (a[0] * b[0] + a[1] * b[1]);
                s += w * (a[0] * b[1] - a[1] * b[0]);
                n += w * (a[0] * a[0] + a[1] * a[1]);
            }
            let k =
                if how == How::Turn { ra / rb / c.hypot(s).max(1e-12) } else { 1.0 / n.max(1e-12) };
            let (c, s) = (c * k, s * k);
            [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
        }
        _ => {
            let many = if how == How::Tilt { 6 } else { 8 };
            let mut h = [0f64; 9];
            h[8] = 1.0;
            let mut far_off = vec![1f64; pairs.len()];
            for round in 0..if many == 6 { 1 } else { 4 } {
                let mut a = [[0f64; 13]; 12];
                for ((p, q, w), deep) in pairs.iter().zip(&far_off) {
                    let ([x, y], [u, v]) = (to(*p, ma, ra), to(*q, mb, rb));
                    let w = w / (deep * deep);
                    let rows = [
                        [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u, u],
                        [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v, v],
                    ];
                    for r in rows {
                        for i in 0..many {
                            for j in 0..many {
                                a[i][j] += w * r[i] * r[j];
                            }
                            a[i][many] += w * r[i] * r[8];
                        }
                    }
                }
                (0..many).for_each(|i| a[i][i] += 1e-12 * sum);
                let x = solve(&mut a, many)?;
                h[..many].copy_from_slice(&x[..many]);
                if round < 3 {
                    for (d, (p, _, _)) in far_off.iter_mut().zip(pairs) {
                        let [x, y] = to(*p, ma, ra);
                        *d = (h[6] * x + h[7] * y + 1.0).abs().max(0.05);
                    }
                }
            }
            [[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], h[8]]]
        }
    };
    let from = Pose([[1.0 / ra, 0.0, -ma[0] / ra], [0.0, 1.0 / ra, -ma[1] / ra], [0.0, 0.0, 1.0]]);
    let back = Pose([[rb, 0.0, mb[0]], [0.0, rb, mb[1]], [0.0, 0.0, 1.0]]);
    let all = back.of(&Pose(m)).of(&from);
    let k = all.0[2][2];
    (k.abs() > 1e-9 && all.0.iter().flatten().all(|v| v.is_finite()))
        .then(|| Pose(all.0.map(|r| r.map(|v| v / k))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture full of soft spots, seen by a camera that moves, turns and
    /// comes nearer; the middle covered by something that moves its own way.
    fn frame(m: &Pose, cover: Option<P>) -> Gray {
        let (w, h) = (320usize, 240usize);
        let back = m.back().unwrap();
        let spot = |p: P| -> f64 {
            let (cx, cy) = ((p[0] / 14.0).floor(), (p[1] / 14.0).floor());
            let mut v = 128.0;
            for (dx, dy) in
                (-1..=1).flat_map(|y| (-1..=1).map(move |x| (f64::from(x), f64::from(y))))
            {
                let (ix, iy) = (cx + dx, cy + dy);
                let hash = |a: f64, b: f64| ((ix * a + iy * b).sin() * 43758.5453).rem_euclid(1.0);
                let c = [
                    (ix + 0.2 + 0.6 * hash(12.99, 78.23)) * 14.0,
                    (iy + 0.2 + 0.6 * hash(39.35, 11.14)) * 14.0,
                ];
                v += 100.0 * (hash(73.16, 52.24) - 0.5) * (-far(p, c).powi(2) / 30.0).exp();
            }
            v
        };
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let at = [x as f64, y as f64];
                let v = match cover {
                    Some(c) if far(at, c) < 45.0 => {
                        spot([at[0] - c[0] + 900.0, at[1] - c[1] + 900.0])
                    }
                    _ => spot(back.put(at)),
                };
                let v = v.clamp(0.0, 255.0) as u8;
                px.push([v, v, v, 255]);
            }
        }
        Gray::of(&Pic { w, h, px })
    }

    fn view(i: usize) -> Pose {
        let t = i as f64;
        let (turn, size) = (0.004 * t, 1.0 + 0.004 * t);
        let (s, c) = (turn.sin() * size, turn.cos() * size);
        Pose([[c, -s, 2.3 * t], [s, c, -1.1 * t], [0.00002 * t, -0.00001 * t, 1.0]])
    }

    #[test]
    fn many_points_are_followed_and_the_ground_is_told_from_what_covers_it() {
        let cover = |i: usize| [100.0 + 6.0 * i as f64, 120.0];
        let get = |i: usize| Some(frame(&view(i), Some(cover(i))));
        let all = points(20, &get, 150, &|_| false, &|_, _| true);
        let pairs: Vec<(P, P)> =
            all.tracks.iter().filter_map(|t| Some((t.on(0)?, t.on(12)?))).collect();
        assert!(pairs.len() > 45, "{} points", pairs.len());
        let found = agreed(&pairs, &vec![1.0; pairs.len()], How::Flat, 1.5).unwrap();
        let true_move = view(12).of(&view(0).back().unwrap());
        for p in [[40.0, 40.0], [280.0, 40.0], [280.0, 200.0], [40.0, 200.0]] {
            let e = far(found.pose.put(p), true_move.put(p));
            assert!(e < 0.25, "{e} px beside at {p:?}");
        }
        let mut off: Vec<f64> = all
            .tracks
            .iter()
            .filter(|t| t.from == 0)
            .flat_map(|t| {
                t.at.iter().enumerate().map(|(i, p)| {
                    (i, far(*p, view(i).put(t.at[0])), far(*p, add(t.at[0], [6.0 * i as f64, 0.0])))
                })
            })
            .map(|(_, ground, other)| ground.min(other))
            .collect();
        off.sort_by(f64::total_cmp);
        let (half, most) = (off[off.len() / 2], off[off.len() * 95 / 100]);
        assert!(half < 0.05 && most < 0.3, "usual {half}, 95 % under {most}");
    }

    #[test]
    fn a_leap_of_the_whole_picture_is_followed() {
        // From one frame to the next the picture jumps by a third of itself.
        let jump = |i: usize| {
            Pose([
                [1.0, 0.0, if i % 2 == 1 { 96.0 } else { 0.0 }],
                [0.0, 1.0, if i % 2 == 1 { -61.0 } else { 0.0 }],
                [0.0, 0.0, 1.0],
            ])
        };
        let get = |i: usize| Some(frame(&jump(i), None));
        let all = points(4, &get, 150, &|_| false, &|_, _| true);
        let long: Vec<&Track> =
            all.tracks.iter().filter(|t| t.from == 0 && t.at.len() == 4).collect();
        assert!(long.len() > 15, "{} points stayed", long.len());
        assert!(long.iter().all(|t| far(t.at[1], add(t.at[0], [96.0, -61.0])) < 0.3));
    }

    #[test]
    fn what_was_hidden_is_found_again() {
        // Something passes over the ground; in the middle of it two frames
        // show nothing at all.
        let get = |i: usize| {
            if i == 14 || i == 15 {
                return Some(Gray::of(&Pic {
                    w: 320,
                    h: 240,
                    px: vec![[90, 90, 90, 255]; 320 * 240],
                }));
            }
            Some(frame(&view(i), Some([-60.0 + 20.0 * i as f64, 120.0])))
        };
        let all = points(30, &get, 150, &|_| false, &|_, _| true);
        let own: Vec<&Track> = all.tracks.iter().filter(|t| t.from == 0).collect();
        let whole = own.iter().filter(|t| t.last() == 29 && t.on(15).is_none()).count();
        assert!(whole * 2 > own.len(), "{whole} of {} came back", own.len());
        let mut off: Vec<f64> = own
            .iter()
            .flat_map(|t| t.seen().map(|(i, p, _)| far(p, view(i).put(t.at[0]))))
            .collect();
        off.sort_by(f64::total_cmp);
        assert!(off[off.len() * 9 / 10] < 0.3, "{}", off[off.len() * 9 / 10]);
    }

    #[test]
    fn moves_are_fitted_exactly() {
        let true_move = Pose([[1.05, -0.08, 14.0], [0.06, 0.97, -9.0], [0.0002, -0.0001, 1.0]]);
        let pairs: Vec<(P, P, f64)> = (0..30)
            .map(|i| [f64::from(i % 6) * 100.0, f64::from(i / 6) * 90.0])
            .map(|p| (p, true_move.put(p), 1.0))
            .collect();
        let m = fitted(&pairs, How::Flat).unwrap();
        assert!(pairs.iter().all(|(p, q, _)| far(m.put(*p), *q) < 1e-6));
        let (s, c) = (0.2f64.sin(), 0.2f64.cos());
        let turn = Pose([[c, -s, 3.0], [s, c, 8.0], [0.0, 0.0, 1.0]]);
        let pairs: Vec<(P, P, f64)> =
            pairs.iter().map(|(p, _, w)| (*p, turn.put(*p), *w)).collect();
        for how in [How::Turn, How::Size, How::Tilt, How::Flat] {
            let m = fitted(&pairs, how).unwrap();
            assert!(pairs.iter().all(|(p, q, _)| far(m.put(*p), *q) < 1e-6), "{how:?}");
        }
    }
}
