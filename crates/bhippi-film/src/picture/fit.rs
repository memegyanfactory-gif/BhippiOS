//! Rows of values at another size: smaller, each new one is the mean of all it
//! covers; larger, it lies between the old ones.

use std::borrow::Cow;

use crate::wide::wide;
use crate::{pool, team};

/// Rows of values, as they lie in a reader's memory or made anew.
pub struct Rows<'a> {
    pub all: Cow<'a, [u8]>,
    pub stride: usize,
}

impl Drop for Rows<'_> {
    fn drop(&mut self) {
        if let Cow::Owned(all) = &mut self.all {
            pool::give(std::mem::take(all));
        }
    }
}

impl Rows<'_> {
    pub fn row(&self, y: usize, n: usize) -> &[u8] {
        row(&self.all, self.stride, y, n)
    }

    /// Without gaps between them.
    pub fn packed(mut self, w: usize, h: usize) -> Vec<u8> {
        if let Cow::Owned(all) = &mut self.all
            && self.stride == w
        {
            return std::mem::take(all);
        }
        let mut out = pool::take(w * h);
        for (y, out) in out.chunks_exact_mut(w).enumerate() {
            let row = self.row(y, w);
            if row.len() == w {
                out.copy_from_slice(row);
            } else {
                out.fill(128);
            }
        }
        out
    }
}

/// `n` values of one row; none when the memory ends before.
#[inline(always)]
pub fn row(all: &[u8], stride: usize, y: usize, n: usize) -> &[u8] {
    all.get(y * stride..y * stride + n).unwrap_or(&[])
}

/// `N` values beside each other at another size, each the mean of what it
/// covers.
pub fn fit<const N: usize>(
    from: &[u8],
    stride: usize,
    size: [usize; 2],
    to: [usize; 2],
) -> Rows<'_> {
    if size == to {
        return Rows { all: from.into(), stride };
    }
    let k = size[0] / to[0];
    let most = size[0].div_ceil(to[0]).max(size[1].div_ceil(to[1]));
    let mut out = pool::take(to[0] * to[1] * N);
    if (2..=16).contains(&k) && size == to.map(|n| n * k) {
        team::rows(&mut out, to[0] * N, |first, out| {
            let from = from.get(first * k * stride..).unwrap_or(&[]);
            whole::<N>(from, stride, k, to[0], out);
        });
    } else if N < 4 && size[0] >= to[0] && size[1] >= to[1] && most <= 30 {
        // Two more: one at each end is only taken in part.
        match most {
            0..=2 => smaller::<4>(from, stride, N, size, to, &mut out),
            3..=6 => smaller::<8>(from, stride, N, size, to, &mut out),
            _ => smaller::<32>(from, stride, N, size, to, &mut out),
        }
    } else if N < 4 && (size[0] < to[0] || size[1] < to[1]) {
        let (xs, ys) = (between(size[0], to[0]), between(size[1], to[1]));
        team::rows(&mut out, to[0] * N, |first, out| {
            larger::<N>(from, stride, size, (&xs, &ys[first..]), out);
        });
    } else {
        for (out, v) in out.iter_mut().zip(mean::<N>(from, stride, size, to)) {
            *out = (v + 0.5) as u8;
        }
    }
    Rows { all: out.into(), stride: to[0] * N }
}

wide! {
/// A half, a third, a quarter…: the mean of `k` times `k` values.
fn whole<const N: usize>(from: &[u8], stride: usize, k: usize, w: usize, out: &mut [u8]) {
    let mut sum = vec![0u16; w * k * N];
    let by = ((1 << 16) as f32 / (k * k) as f32).round() as u32;
    for (y, out) in out.chunks_exact_mut(w * N).enumerate() {
        sum.fill(0);
        for r in 0..k {
            for (s, v) in sum.iter_mut().zip(row(from, stride, y * k + r, w * k * N)) {
                *s += u16::from(*v);
            }
        }
        match (k, N) {
            (2, 1) => {
                for (out, s) in out.iter_mut().zip(sum.as_chunks::<2>().0) {
                    *out = ((s[0] + s[1] + 2) >> 2) as u8;
                }
            }
            (2, 2) => {
                for (out, s) in out.as_chunks_mut::<2>().0.iter_mut().zip(sum.as_chunks::<4>().0) {
                    *out = [((s[0] + s[2] + 2) >> 2) as u8, ((s[1] + s[3] + 2) >> 2) as u8];
                }
            }
            (4, 1) => {
                for (out, s) in out.iter_mut().zip(sum.as_chunks::<4>().0) {
                    *out = ((s[0] + s[1] + s[2] + s[3] + 8) >> 4) as u8;
                }
            }
            _ => {
                for (out, s) in out.as_chunks_mut::<N>().0.iter_mut().zip(sum.chunks_exact(k * N)) {
                    for (n, out) in out.iter_mut().enumerate() {
                        let all: u32 = s.iter().skip(n).step_by(N).map(|v| u32::from(*v)).sum();
                        *out = ((all * by + (1 << 15)) >> 16) as u8;
                    }
                }
            }
        }
    }
}
}

/// For each new value which old ones it covers: the first, the last, and how
/// much of these two.
fn covered(from: usize, to: usize) -> Vec<(usize, usize, f32, f32)> {
    let step = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
            let first = a as usize;
            let last = ((b - 1e-9) as usize).clamp(first, from - 1);
            let head = if last == first { b - a } else { (first + 1) as f64 - a };
            (first, last, head as f32, (b - last as f64) as f32)
        })
        .collect()
}

/// The same with whole numbers: where each new value begins, and how much of
/// the next `T` old ones it takes. Together that is always `all`.
fn weights<const T: usize>(from: usize, to: usize, all: u32) -> Vec<(usize, [u16; T])> {
    let one = |(first, last, head, tail): (usize, usize, f32, f32)| {
        let step = from as f32 / to as f32;
        let (mut out, mut sum, mut said) = ([0; T], 0.0, 0);
        for (i, out) in out.iter_mut().enumerate().take(last + 1 - first) {
            sum += if i == 0 {
                head
            } else if first + i == last {
                tail
            } else {
                1.0
            };
            // Rounded together, so that nothing is lost.
            let now = if first + i == last { all } else { (sum / step * all as f32) as u32 };
            (*out, said) = ((now - said) as u16, now);
        }
        (first, out)
    };
    covered(from, to).into_iter().map(one).collect()
}

/// Smaller by anything else: each new value takes at most `T` old ones in
/// each direction. `n` values lie beside each other, one or two.
fn smaller<const T: usize>(
    from: &[u8],
    stride: usize,
    n: usize,
    size: [usize; 2],
    to: [usize; 2],
    out: &mut [u8],
) {
    let xs = weights::<T>(size[0], to[0], 1 << 15);
    let ys = weights::<T>(size[1], to[1], 1 << 8);
    team::rows(out, to[0] * n, |first, out| {
        part::<T>(from, stride, n, size[0], &xs, &ys[first..], out);
    });
}

wide! {
/// Rows of it, each made as `ys` says.
fn part<const T: usize>(
    from: &[u8],
    stride: usize,
    n: usize,
    fw: usize,
    xs: &[(usize, [u16; T])],
    ys: &[(usize, [u16; T])],
    out: &mut [u8],
) {
    let w = xs.len();
    let mut sum = vec![0u16; fw * n];
    // Each kind by itself, and room to read on behind the last one.
    let mut one = vec![0u16; fw + T];
    for (out, (top, by)) in out.chunks_exact_mut(w * n).zip(ys) {
        sum.fill(0);
        for (y, by) in by.iter().enumerate().filter(|(_, by)| **by > 0) {
            for (s, v) in sum.iter_mut().zip(row(from, stride, top + y, fw * n)) {
                *s = s.wrapping_add(u16::from(*v).wrapping_mul(*by));
            }
        }
        for kind in 0..n {
            if n == 2 {
                for (one, s) in one.iter_mut().zip(sum.as_chunks::<2>().0) {
                    *one = s[kind];
                }
            } else {
                one[..fw].copy_from_slice(&sum);
            }
            let take = |(first, by): &(usize, [u16; T])| {
                let Some(from) = one.get(*first..).and_then(|o| o.first_chunk::<T>()) else {
                    return 0;
                };
                let mut all = 1u32 << 22;
                for i in 0..T {
                    all = all.wrapping_add(u32::from(from[i]) * u32::from(by[i]));
                }
                (all >> 23) as u8
            };
            if n == 2 {
                for (out, x) in out.as_chunks_mut::<2>().0.iter_mut().zip(xs) {
                    out[kind] = take(x);
                }
            } else {
                for (out, x) in out.iter_mut().zip(xs) {
                    *out = take(x);
                }
            }
        }
    }
}
}

/// For each new value between which old ones it lies: the first of the two, and
/// how much of the second, up to 255 of 256.
fn between(from: usize, to: usize) -> Vec<(usize, u16)> {
    let step = from as f64 / to as f64;
    let one = |i: usize| {
        let at = ((i as f64 + 0.5) * step - 0.5).clamp(0.0, (from - 1) as f64);
        let at = (at * 256.0 + 0.5) as usize;
        (at >> 8, (at & 255) as u16)
    };
    (0..to).map(one).collect()
}

/// The old column or row before each new one, and how much of the next one
/// is in it.
type Between<'a> = &'a [(usize, u16)];

wide! {
/// Larger: every old row is stretched once, and each new one lies between two
/// of them. In 256ths, so that it is rounded only at the end.
fn larger<const N: usize>(
    from: &[u8],
    stride: usize,
    size: [usize; 2],
    places: (Between, Between),
    out: &mut [u8],
) {
    let ([fw, fh], (xs, ys)) = (size, places);
    let w = xs.len();
    let parts: Vec<u16> = xs.iter().flat_map(|x| [x.1; N]).collect();
    // One old row, and its last values once more: so each has a neighbour.
    let mut line = vec![0u8; (fw + 1) * N];
    let mut two = vec![[0u8; 2]; w * N];
    let mut rows = [(); 2].map(|()| (usize::MAX, vec![0u16; w * N]));
    for (out, (top, part)) in out.chunks_exact_mut(w * N).zip(ys) {
        let under = (top + 1).min(fh - 1);
        for y in [*top, under] {
            let (is, wide) = &mut rows[y % 2];
            if *is == y {
                continue;
            }
            *is = y;
            let old = row(from, stride, y, fw * N);
            if old.is_empty() {
                line.fill(128);
            } else {
                line[..fw * N].copy_from_slice(old);
                line.copy_within((fw - 1) * N..fw * N, fw * N);
            }
            for (two, (x, _)) in two.as_chunks_mut::<N>().0.iter_mut().zip(xs) {
                if let Some(p) = line.get(x * N..(x + 2) * N) {
                    for n in 0..N {
                        two[n] = [p[n], p[N + n]];
                    }
                }
            }
            for ((to, p), t) in wide.iter_mut().zip(&two).zip(&parts) {
                *to = u16::from(p[0]) * (256 - t) + u16::from(p[1]) * t;
            }
        }
        let (a, b) = (&rows[top % 2].1, &rows[under % 2].1);
        if *part == 0 {
            for (to, a) in out.iter_mut().zip(a) {
                *to = ((a + 128) >> 8) as u8;
            }
            continue;
        }
        // The upper half of a product of two such numbers: sixteen at once.
        let much = |v: u16, k: u16| ((u32::from(v) * u32::from(k)) >> 16) as u16;
        let (up, down) = ((256 - part) << 8, part << 8);
        for ((to, a), b) in out.iter_mut().zip(a).zip(b) {
            *to = ((much(*a, up) + much(*b, down) + 128) >> 8) as u8;
        }
    }
}
}

wide! {
/// `N` values beside each other, each the mean of what it covers. Larger
/// than before: values in between.
pub fn mean<const N: usize>(
    from: &[u8],
    stride: usize,
    size: [usize; 2],
    to: [usize; 2],
) -> Vec<f32> {
    let ([fw, fh], [w, h]) = (size, to);
    let mut out = vec![0f32; w * h * N];
    if w > fw || h > fh {
        // Between the middles of the pixels.
        let place = |i: usize, from: usize, to: usize| {
            let p =
                ((i as f32 + 0.5) * from as f32 / to as f32 - 0.5).clamp(0.0, (from - 1) as f32);
            (p as usize, (p as usize + 1).min(from - 1), p.fract())
        };
        let xs: Vec<_> = (0..w).map(|x| place(x, fw, w)).collect();
        for (y, out) in out.chunks_exact_mut(w * N).enumerate() {
            let (a, b, t) = place(y, fh, h);
            let (a, b) = (row(from, stride, a, fw * N), row(from, stride, b, fw * N));
            if a.is_empty() || b.is_empty() {
                continue;
            }
            for (out, (l, r, s)) in out.as_chunks_mut::<N>().0.iter_mut().zip(&xs) {
                for (n, out) in out.iter_mut().enumerate() {
                    let mix = |q: &[u8]| {
                        let (l, r) = (f32::from(q[l * N + n]), f32::from(q[r * N + n]));
                        l + (r - l) * s
                    };
                    let (p, q) = (mix(a), mix(b));
                    *out = p + (q - p) * t;
                }
            }
        }
        return out;
    }
    let (xs, ys) = (covered(fw, w), covered(fh, h));
    let part = (w as f32 * h as f32) / (fw as f32 * fh as f32);
    let mut sum = vec![0f32; fw * N];
    for (out, (top, bottom, head, tail)) in out.chunks_exact_mut(w * N).zip(ys) {
        sum.fill(0.0);
        for y in top..=bottom {
            let k = part
                * if y == top {
                    head
                } else if y == bottom {
                    tail
                } else {
                    1.0
                };
            for (s, v) in sum.iter_mut().zip(row(from, stride, y, fw * N)) {
                *s += k * f32::from(*v);
            }
        }
        for (out, (l, r, head, tail)) in out.as_chunks_mut::<N>().0.iter_mut().zip(&xs) {
            for (n, out) in out.iter_mut().enumerate() {
                let mut v = sum[l * N + n] * head;
                if r > l {
                    v += sum[r * N + n] * tail;
                    v += sum[(l + 1) * N..r * N].iter().skip(n).step_by(N).sum::<f32>();
                }
                *out = v;
            }
        }
    }
    out
}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Between the old ones as by the book, whatever the size.
    #[test]
    fn larger_is_what_lies_between() {
        fn same<const N: usize>(size: [usize; 2], to: [usize; 2]) {
            let stride = size[0] * N + 5;
            let from: Vec<u8> = (0..stride * size[1])
                .map(|i| (i as u32).wrapping_mul(0x9e37_79b9).rotate_left(9) as u8)
                .collect();
            let want = mean::<N>(&from, stride, size, to);
            let got = fit::<N>(&from, stride, size, to);
            assert_eq!((got.stride, got.all.len()), (to[0] * N, want.len()));
            for (i, (got, want)) in got.all.iter().zip(&want).enumerate() {
                let off = (f32::from(*got) - want).abs();
                assert!(off < 1.6, "{size:?} to {to:?}, {N}, {i}: {got}, not {want}");
            }
        }
        for (size, to) in [
            ([96, 54], [160, 90]),
            ([96, 54], [192, 108]),
            ([97, 55], [100, 57]),
            ([40, 30], [41, 30]),
            ([40, 30], [40, 77]),
            ([3, 2], [300, 201]),
            ([1, 1], [5, 4]),
            ([1, 9], [7, 10]),
            ([9, 1], [10, 7]),
        ] {
            same::<1>(size, to);
            same::<2>(size, to);
        }
        // What is all the same stays the same.
        let plain = [255u8; 100];
        assert!(fit::<1>(&plain, 10, [10, 10], [77, 33]).all.iter().all(|v| *v == 255));
    }
}
