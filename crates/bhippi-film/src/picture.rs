//! One picture of a film, as the reader gives it: brightness and colour apart
//! ("NV12", as every decoder writes it), or red, green, blue and see-through.
//!
//! [`Picture::small`] makes it smaller, upright and ready to show in one go.
//! Each new pixel is the mean of all it covers, so fine lines do not flicker
//! while a film plays.

use std::borrow::Cow;

use crate::pool;
use crate::wide::wide;

/// How brightness and colour become red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matrix {
    /// Television before HD.
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colours {
    pub matrix: Matrix,
    /// 0 to 255 instead of 16 to 235.
    pub full: bool,
}

impl Colours {
    /// What a film of this height has when it does not say so.
    pub fn usual(height: u32) -> Self {
        Self { matrix: if height < 720 { Matrix::Bt601 } else { Matrix::Bt709 }, full: false }
    }

    /// From the numbers of ITU-T H.273 (`colr`, VP9, AV1).
    pub fn read(matrix: u16, full: bool, height: u32) -> Self {
        let matrix = match matrix {
            1 => Matrix::Bt709,
            4..=6 => Matrix::Bt601,
            9 | 10 => Matrix::Bt2020,
            _ => Self::usual(height).matrix,
        };
        Self { matrix, full }
    }

    /// Brightness and the two colours from red, green and blue, in full range.
    fn weights(self) -> [[f32; 3]; 3] {
        let (kr, kb) = self.parts();
        let kg = 1.0 - kr - kb;
        let (b, r) = (0.5 / (1.0 - kb), 0.5 / (1.0 - kr));
        [[kr, kg, kb], [-kr * b, -kg * b, (1.0 - kb) * b], [(1.0 - kr) * r, -kg * r, -kb * r]]
    }

    /// How much of the brightness is red, and how much blue.
    fn parts(self) -> (f32, f32) {
        match self.matrix {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
            Matrix::Bt2020 => (0.2627, 0.0593),
        }
    }

    /// Red, green and blue from brightness and the two colours, as three rows
    /// of factors after `16` and `128` are taken off.
    pub fn factors(self) -> [[f32; 3]; 3] {
        let (kr, kb) = self.parts();
        let kg = 1.0 - kr - kb;
        let (y, c) = if self.full { (1.0, 1.0) } else { (255.0 / 219.0, 255.0 / 224.0) };
        let (r, b) = (2.0 * (1.0 - kr) * c, 2.0 * (1.0 - kb) * c);
        [[y, 0.0, r], [y, -b * kb / kg, -r * kr / kg], [y, b, 0.0]]
    }
}

/// The pixels of a picture. A reader lends its own memory where it can.
#[derive(Debug, Clone, PartialEq)]
pub enum Pixels<'a> {
    /// Brightness, then the two colours beside each other at half the size.
    /// Rows are `stride` bytes apart in both.
    Yuv { y: Cow<'a, [u8]>, uv: Cow<'a, [u8]>, stride: usize, colours: Colours },
    /// Red, green, blue, see-through (not multiplied in).
    Rgba(Cow<'a, [u8]>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture<'a> {
    /// As stored.
    pub size: [u32; 2],
    pub pixels: Pixels<'a>,
    /// Quarter turns clockwise to hold it upright.
    pub turn: u8,
    /// Mirrored, before it is turned.
    pub flip: bool,
}

/// A small picture: blue, green, red, see-through, as the app paints it.
#[derive(Debug, Clone, PartialEq)]
pub struct Small {
    pub size: [u32; 2],
    pub bgra: Vec<u8>,
    /// Something in it can be seen through.
    pub clear: bool,
}

/// Brightness, and the two colours at half its size, each by itself and in
/// rows without gaps: what an editing copy holds and what is drawn from.
#[derive(Debug, Clone, PartialEq)]
pub struct Planes {
    pub size: [u32; 2],
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    /// How much is there, when something can be seen through. The other
    /// planes then fade to black with it.
    pub a: Option<Vec<u8>>,
    pub colours: Colours,
}

impl Drop for Planes {
    fn drop(&mut self) {
        let Self { y, u, v, a, .. } = self;
        let all = [y, u, v].into_iter().chain(a);
        all.for_each(|p| pool::give(std::mem::take(p)));
    }
}

/// The size of the colours of a picture of this size.
pub fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.div_ceil(2))
}

impl Planes {
    /// The same picture at another size.
    pub fn to(&self, size: [u32; 2]) -> Self {
        let one = |p: &[u8], from: [u32; 2], to: [u32; 2]| {
            let [from, to] = [from, to].map(|s| s.map(|n| n.max(1) as usize));
            fit::<1>(p, from[0], from, to).packed(to[0], to[1])
        };
        let (from, to) = (half(self.size), half(size));
        Self {
            size,
            y: one(&self.y, self.size, size),
            u: one(&self.u, from, to),
            v: one(&self.v, from, to),
            a: self.a.as_ref().map(|a| one(a, self.size, size)),
            colours: self.colours,
        }
    }

    /// The same picture, ready to be painted.
    pub fn small(&self, size: [u32; 2]) -> Small {
        let mut bgra = vec![0; size.map(|n| n.max(1) as usize).iter().product::<usize>() * 4];
        self.paint(size, &mut bgra);
        Small { size: size.map(|n| n.max(1)), bgra, clear: self.a.is_some() }
    }

    /// Paints it at this size, four bytes a pixel.
    pub fn paint(&self, size: [u32; 2], out: &mut [u8]) {
        self.ink(size, out);
        if self.a.is_some() {
            for p in out.as_chunks_mut::<4>().0 {
                let k = if p[3] > 0 { 255.0 / f32::from(p[3]) } else { 0.0 };
                p[..3].iter_mut().for_each(|c| *c = (f32::from(*c) * k + 0.5) as u8);
            }
        }
    }

    /// The same, but where something shines through the colours stay faded
    /// with it: so it can be laid on another picture.
    pub fn ink(&self, size: [u32; 2], out: &mut [u8]) {
        let to = size.map(|n| n.max(1) as usize);
        let from = self.size.map(|n| n as usize);
        let small = half(self.size).map(|n| n as usize);
        let y = fit::<1>(&self.y, from[0], from, to);
        let colour = |all: &[u8], to| fit::<1>(all, small[0], small, to).packed(to[0], to[1]);
        let to_half = half(size.map(|n| n.max(1))).map(|n| n as usize);
        // Colours as fine as the new picture need nothing in between.
        let fine = small[0] >= to[0] && small[1] >= to[1];
        let ask = if fine { to } else { to_half };
        let two = if ask == small {
            paint(&y.all, y.stride, &Two::Apart(&self.u, &self.v), ask, to, self.colours, out);
            None
        } else {
            Some((colour(&self.u, ask), colour(&self.v, ask)))
        };
        if let Some((u, v)) = two {
            paint(&y.all, y.stride, &Two::Apart(&u, &v), ask, to, self.colours, out);
            pool::give(u);
            pool::give(v);
        }
        if let Some(a) = &self.a {
            let a = fit::<1>(a, from[0], from, to);
            for (y, out) in out.chunks_exact_mut(to[0] * 4).enumerate() {
                for (p, a) in out.as_chunks_mut::<4>().0.iter_mut().zip(a.row(y, to[0])) {
                    *p = [p[0].min(*a), p[1].min(*a), p[2].min(*a), *a];
                }
            }
        }
    }
}

impl Picture<'_> {
    /// The same with memory of its own.
    pub fn owned(&self) -> Picture<'static> {
        let own = |c: &Cow<[u8]>| Cow::Owned(c.to_vec());
        let pixels = match &self.pixels {
            Pixels::Yuv { y, uv, stride, colours } => {
                Pixels::Yuv { y: own(y), uv: own(uv), stride: *stride, colours: *colours }
            }
            Pixels::Rgba(all) => Pixels::Rgba(own(all)),
        };
        Picture { size: self.size, pixels, turn: self.turn, flip: self.flip }
    }

    /// Upright, at this size, brightness and colours apart.
    pub fn planes(&self, size: [u32; 2]) -> Planes {
        let size = size.map(|n| n.max(1));
        let turned_size = |s: [u32; 2]| if self.turn % 2 == 1 { [s[1], s[0]] } else { s };
        // Shrunk first, turned then: a tenth of the work.
        let to = turned_size(size).map(|n| n as usize);
        let half_to = turned_size(half(size)).map(|n| n as usize);
        let from = self.size.map(|n| n.max(1) as usize);
        let upright = |v: Vec<u8>, from: [usize; 2]| {
            if self.flip || !self.turn.is_multiple_of(4) {
                let mut out = pool::take(v.len());
                turned::<1>(&v, from, self.turn % 4, self.flip, &mut out);
                pool::give(v);
                out
            } else {
                v
            }
        };
        let (y, u, v, a, colours) = match &self.pixels {
            Pixels::Yuv { y, uv, stride, colours } => {
                let y = fit::<1>(y, *stride, from, to).packed(to[0], to[1]);
                let uv = fit::<2>(uv, *stride, from.map(|n| n.div_ceil(2)), half_to);
                let mut two = [(); 2].map(|()| pool::take(half_to[0] * half_to[1]));
                let [u, v] = &mut two;
                let rows = u.chunks_exact_mut(half_to[0]).zip(v.chunks_exact_mut(half_to[0]));
                for (i, (u, v)) in rows.enumerate() {
                    apart(uv.row(i, half_to[0] * 2), u, v);
                }
                let [u, v] = two;
                (y, u, v, None, *colours)
            }
            Pixels::Rgba(all) => {
                let clear = all.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
                let all = if clear { faded(all).into() } else { Cow::from(&**all) };
                let colours = Colours { matrix: Matrix::Bt709, full: true };
                let [luma, blue, red] = colours.weights();
                let mix = |p: &[f32; 4], w: [f32; 3]| p[0] * w[0] + p[1] * w[1] + p[2] * w[2];
                let large = mean::<4>(&all, from[0] * 4, from, to);
                let small = mean::<4>(&all, from[0] * 4, from, half_to);
                let (large, small) = (large.as_chunks::<4>().0, small.as_chunks::<4>().0);
                let one = |w: [f32; 3]| small.iter().map(|p| (mix(p, w) + 128.5) as u8).collect();
                let y = large.iter().map(|p| (mix(p, luma) + 0.5) as u8).collect();
                let a = clear.then(|| large.iter().map(|p| (p[3] + 0.5) as u8).collect());
                (y, one(blue), one(red), a, colours)
            }
        };
        Planes {
            size,
            y: upright(y, to),
            u: upright(u, half_to),
            v: upright(v, half_to),
            a: a.map(|a| upright(a, to)),
            colours,
        }
    }

    /// Upright, at this size.
    pub fn small(&self, size: [u32; 2]) -> Small {
        let size = size.map(|n| n.max(1));
        let mut bgra = vec![0; size.map(|n| n as usize).iter().product::<usize>() * 4];
        let clear = self.paint(size, &mut bgra);
        Small { size, bgra, clear }
    }

    /// Paints it upright at this size, four bytes a pixel. Says whether
    /// something in it can be seen through.
    pub fn paint(&self, size: [u32; 2], out: &mut [u8]) -> bool {
        let [w, h] = size.map(|n| n.max(1) as usize);
        // Shrink first, turn the little one: that is a tenth of the work.
        let to = if self.turn % 2 == 1 { [h, w] } else { [w, h] };
        if self.flip || !self.turn.is_multiple_of(4) {
            let mut lying = pool::take(w * h * 4);
            let clear = self.lying(to, &mut lying);
            turned::<4>(&lying, to, self.turn % 4, self.flip, out);
            pool::give(lying);
            return clear;
        }
        self.lying(to, out)
    }

    /// As it is stored.
    fn lying(&self, to: [usize; 2], out: &mut [u8]) -> bool {
        let from = self.size.map(|n| n.max(1) as usize);
        match &self.pixels {
            Pixels::Yuv { y, uv, stride, colours } => {
                let small = from.map(|n| n.div_ceil(2));
                let y = fit::<1>(y, *stride, from, to);
                // Colours as fine as the new picture need nothing in between.
                let fine = small[0] >= to[0] && small[1] >= to[1];
                let ask = if fine { to } else { to.map(|n| n.div_ceil(2)) };
                let uv = fit::<2>(uv, *stride, small, ask);
                let two = Two::Together(&uv.all, uv.stride);
                paint(&y.all, y.stride, &two, ask, to, *colours, out);
                false
            }
            Pixels::Rgba(all) => {
                let clear = all.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
                rgba(all, from, to, clear, out);
                clear
            }
        }
    }

    /// The size it is shown at when it is held upright.
    pub fn upright(&self) -> [u32; 2] {
        let [w, h] = self.size;
        if self.turn % 2 == 1 { [h, w] } else { [w, h] }
    }
}

/// The size that fits a long side, even in both directions, never larger.
pub fn fitted(size: [u32; 2], long: u32) -> [u32; 2] {
    let most = size[0].max(size[1]).max(1);
    if most <= long {
        return size.map(|n| n.max(1));
    }
    size.map(|n| {
        (((f64::from(n) * f64::from(long) / f64::from(most) / 2.0).round() as u32) * 2).max(2)
    })
}

/// Rows of values, as they lie in a reader's memory or made anew.
struct Rows<'a> {
    all: Cow<'a, [u8]>,
    stride: usize,
}

impl Drop for Rows<'_> {
    fn drop(&mut self) {
        if let Cow::Owned(all) = &mut self.all {
            pool::give(std::mem::take(all));
        }
    }
}

impl Rows<'_> {
    fn row(&self, y: usize, n: usize) -> &[u8] {
        row(&self.all, self.stride, y, n)
    }

    /// Without gaps between them.
    fn packed(mut self, w: usize, h: usize) -> Vec<u8> {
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
fn row(all: &[u8], stride: usize, y: usize, n: usize) -> &[u8] {
    all.get(y * stride..y * stride + n).unwrap_or(&[])
}

/// `N` values beside each other at another size, each the mean of what it
/// covers.
fn fit<const N: usize>(from: &[u8], stride: usize, size: [usize; 2], to: [usize; 2]) -> Rows<'_> {
    if size == to {
        return Rows { all: from.into(), stride };
    }
    let k = size[0] / to[0];
    let most = size[0].div_ceil(to[0]).max(size[1].div_ceil(to[1]));
    let mut out = pool::take(to[0] * to[1] * N);
    if (2..=16).contains(&k) && size == to.map(|n| n * k) {
        whole::<N>(from, stride, k, to[0], &mut out);
    } else if N < 4 && size[0] >= to[0] && size[1] >= to[1] && most <= 30 {
        // Two more: one at each end is only taken in part.
        match most {
            0..=2 => part::<4>(from, stride, N, size, to, &mut out),
            3..=6 => part::<8>(from, stride, N, size, to, &mut out),
            _ => part::<32>(from, stride, N, size, to, &mut out),
        }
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

wide! {
/// Smaller by anything else: each new value takes at most `T` old ones in
/// each direction. `n` values lie beside each other, one or two.
fn part<const T: usize>(
    from: &[u8],
    stride: usize,
    n: usize,
    size: [usize; 2],
    to: [usize; 2],
    out: &mut [u8],
) {
    let ([fw, fh], [w, h]) = (size, to);
    let (xs, ys) = (weights::<T>(fw, w, 1 << 15), weights::<T>(fh, h, 1 << 8));
    let mut sum = vec![0u16; fw * n];
    // Each kind by itself, and room to read on behind the last one.
    let mut one = vec![0u16; fw + T];
    for (out, (top, by)) in out.chunks_exact_mut(w * n).zip(&ys) {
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
                for (out, x) in out.as_chunks_mut::<2>().0.iter_mut().zip(&xs) {
                    out[kind] = take(x);
                }
            } else {
                for (out, x) in out.iter_mut().zip(&xs) {
                    *out = take(x);
                }
            }
        }
    }
}
}

wide! {
/// `N` values beside each other, each the mean of what it covers. Larger
/// than before: values in between.
fn mean<const N: usize>(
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

/// The two colours, as they lie.
enum Two<'a> {
    /// Taking turns, with this many bytes from row to row.
    Together(&'a [u8], usize),
    /// Each by itself, without gaps.
    Apart(&'a [u8], &'a [u8]),
}

wide! {
/// Takes the two colours apart.
fn apart(from: &[u8], u: &mut [u8], v: &mut [u8]) {
    for ((u, v), p) in u.iter_mut().zip(v).zip(from.as_chunks::<2>().0) {
        (*u, *v) = (p[0], p[1]);
    }
}
}

wide! {
/// Blue, green, red and 255 from brightness and colours. These are either as
/// many as the brightness (`ask` is `to`) or half as many in each direction;
/// then each pixel lies between four of them.
fn paint(
    y: &[u8],
    stride: usize,
    two: &Two,
    ask: [usize; 2],
    to: [usize; 2],
    colours: Colours,
    out: &mut [u8],
) {
    let [[ky, _, rv], [_, gu, gv], [_, bu, _]] = colours.factors();
    let low = if colours.full { 0 } else { 16 };
    let ky = (ky * 65_536.0).round() as i32;
    // The colours come as sixteenths.
    let [rv, gu, gv, bu] = [rv, gu, gv, bu].map(|k| (k * 4_096.0).round() as i32);
    let ([w, _], [cw, ch]) = (to, ask);
    let load = |y: usize, u: &mut [u8], v: &mut [u8]| match two {
        Two::Together(all, stride) => {
            for ((u, v), p) in u.iter_mut().zip(v).zip(row(all, *stride, y, cw * 2).as_chunks::<2>().0) {
                (*u, *v) = (p[0], p[1]);
            }
        }
        Two::Apart(a, b) => {
            for (to, all) in [(u, a), (v, b)] {
                let row = row(all, cw, y, cw);
                if row.len() == cw {
                    to.copy_from_slice(row);
                }
            }
        }
    };
    let mut near = [(); 2].map(|()| vec![128u8; cw]);
    let mut far = near.clone();
    let mut sum = vec![0i16; cw + 2];
    let mut wide = [(); 2].map(|()| vec![0i16; cw.max(w).next_multiple_of(2)]);
    for (i, out) in out.chunks_exact_mut(w * 4).enumerate() {
        if ask == to {
            let [u, v] = &mut near;
            load(i, u, v);
            for (wide, near) in wide.iter_mut().zip(&near) {
                for (w, n) in wide.iter_mut().zip(near) {
                    *w = (i16::from(*n) - 128) * 16;
                }
            }
        } else {
            let [u, v] = &mut near;
            load(i / 2, u, v);
            let [u, v] = &mut far;
            load(if i % 2 == 0 { (i / 2).saturating_sub(1) } else { (i / 2 + 1).min(ch - 1) }, u, v);
            for (wide, (near, far)) in wide.iter_mut().zip(near.iter().zip(&far)) {
                for (s, (n, f)) in sum[1..].iter_mut().zip(near.iter().zip(far)) {
                    *s = i16::from(*n) * 3 + i16::from(*f);
                }
                (sum[0], sum[cw + 1]) = (sum[1], sum[cw]);
                let beside = sum[..cw].iter().zip(&sum[1..=cw]).zip(&sum[2..]);
                for (wide, ((l, m), r)) in wide.as_chunks_mut::<2>().0.iter_mut().zip(beside) {
                    *wide = [m * 3 + l - 2_048, m * 3 + r - 2_048];
                }
            }
        }
        let y = row(y, stride, i, w);
        let [u, v] = &wide;
        for (((out, y), u), v) in out.as_chunks_mut::<4>().0.iter_mut().zip(y).zip(u).zip(v) {
            let y = (i32::from(*y) - low) * ky + 32_768;
            let (u, v) = (i32::from(*u), i32::from(*v));
            let c = |v: i32| (v >> 16).clamp(0, 255) as u32;
            let (b, g, r) = (c(y + bu * u), c(y + gu * u + gv * v), c(y + rv * v));
            *out = (0xff00_0000 | r << 16 | g << 8 | b).to_le_bytes();
        }
    }
}
}

/// Colours as strong as they can be seen.
fn faded(from: &[u8]) -> Vec<u8> {
    let one = |p: &[u8; 4]| {
        let a = u16::from(p[3]);
        let m = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        [m(p[0]), m(p[1]), m(p[2]), p[3]]
    };
    from.as_chunks::<4>().0.iter().flat_map(one).collect()
}

fn rgba(from: &[u8], size: [usize; 2], to: [usize; 2], clear: bool, out: &mut [u8]) {
    if !clear {
        let small = fit::<4>(from, size[0] * 4, size, to);
        for (out, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(small.all.as_chunks::<4>().0) {
            *out = [p[2], p[1], p[0], 255];
        }
        return;
    }
    // What is seen through counts less, or its colour would shine at edges.
    let small = mean::<4>(&faded(from), size[0] * 4, size, to);
    for (out, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(small.as_chunks::<4>().0) {
        let k = if p[3] > 0.0 { 255.0 / p[3] } else { 1.0 };
        let c = |v: f32| (v * k + 0.5) as u8;
        *out = [c(p[2]), c(p[1]), c(p[0]), (p[3] + 0.5) as u8];
    }
}

/// Mirrored if it is to be, then turned clockwise by quarters.
fn turned<const N: usize>(from: &[u8], [w, h]: [usize; 2], turn: u8, flip: bool, out: &mut [u8]) {
    let (from, out) = (from.as_chunks::<N>().0, out.as_chunks_mut::<N>().0);
    let nw = if turn % 2 == 1 { h } else { w };
    // Where the first one was before, and how far it is to the next.
    let at = |x: usize, y: usize| {
        let (sx, sy) = match turn {
            0 => (x, y),
            1 => (y, h - 1 - x),
            2 => (w - 1 - x, h - 1 - y),
            _ => (w - 1 - y, x),
        };
        (sy * w + if flip { w - 1 - sx } else { sx }) as isize
    };
    let step = if nw > 1 { at(1, 0) - at(0, 0) } else { 0 };
    for (y, out) in out.chunks_exact_mut(nw).enumerate() {
        let mut from_at = at(0, y);
        for out in out {
            *out = from[from_at as usize];
            from_at += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yuv(size: [u32; 2], f: impl Fn(u32, u32) -> [u8; 3], colours: Colours) -> Picture<'static> {
        let [w, h] = size;
        let stride = w.next_multiple_of(2) as usize + 6;
        let mut y = vec![0; stride * h as usize];
        let mut uv = vec![0; stride * h.div_ceil(2) as usize];
        for j in 0..h {
            for i in 0..w {
                let [a, b, c] = f(i, j);
                y[j as usize * stride + i as usize] = a;
                let at = (j / 2) as usize * stride + (i / 2 * 2) as usize;
                (uv[at], uv[at + 1]) = (b, c);
            }
        }
        let pixels = Pixels::Yuv { y: y.into(), uv: uv.into(), stride, colours };
        Picture { size, pixels, turn: 0, flip: false }
    }

    fn at(s: &Small, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * s.size[0] + x) * 4) as usize;
        s.bgra[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn colours_come_out_right() {
        let film = Colours { matrix: Matrix::Bt709, full: false };
        // White, black and the pure colours of BT.709, in blue, green, red.
        for (c, want) in [
            ([235, 128, 128], [255, 255, 255]),
            ([16, 128, 128], [0, 0, 0]),
            ([63, 102, 240], [0, 0, 255]),
            ([173, 42, 26], [0, 255, 0]),
            ([32, 240, 118], [255, 0, 0]),
            // Brighter than white and darker than black stay inside.
            ([255, 128, 128], [255, 255, 255]),
            ([1, 128, 128], [0, 0, 0]),
        ] {
            let p = yuv([8, 8], |_, _| c, film).small([4, 4]);
            let got = at(&p, 1, 1);
            for (g, w) in got.iter().zip(want) {
                assert!(g.abs_diff(w) <= 2, "{c:?}: {got:?}, wanted {want:?}");
            }
            assert_eq!(got[3], 255);
        }
        let old = Colours { matrix: Matrix::Bt601, full: true };
        let p = yuv([4, 4], |_, _| [76, 85, 255], old).small([4, 4]);
        assert!(at(&p, 0, 0)[2] >= 253 && at(&p, 0, 0)[1] <= 2, "{:?}", at(&p, 0, 0));
        assert_eq!(Colours::read(2, false, 480).matrix, Matrix::Bt601);
        assert_eq!(Colours::read(9, true, 480), Colours { matrix: Matrix::Bt2020, full: true });
    }

    #[test]
    fn small_ones_are_the_mean_of_all() {
        let grey = Colours { matrix: Matrix::Bt601, full: true };
        // Lines of one pixel become an even grey at any size, no pattern.
        for to in [[50, 40], [37, 31], [99, 79], [1, 1], [64, 3]] {
            let p = yuv([100, 80], |x, _| [if x % 2 == 0 { 0 } else { 200 }, 128, 128], grey);
            let s = p.small(to);
            assert_eq!(s.bgra.len(), (to[0] * to[1] * 4) as usize);
            let mean =
                s.bgra.chunks(4).map(|p| f64::from(p[1])).sum::<f64>() / f64::from(to[0] * to[1]);
            assert!((mean - 100.0).abs() < 1.5, "{to:?}: {mean}");
            // Pairs of lines are even; three quarters of one more cannot be.
            let most = if to[0] == 50 || to[0] == 1 { 1 } else { 100 };
            assert!(s.bgra.chunks(4).all(|p| p[1].abs_diff(100) <= most), "{to:?}");
        }
        // Larger: the corners stay what they were, nothing in between jumps.
        let s = yuv([4, 4], |x, _| [(x * 60) as u8, 128, 128], grey).small([40, 40]);
        assert_eq!((at(&s, 0, 0)[1], at(&s, 39, 39)[1]), (0, 180));
        assert!((1..40).all(|x| at(&s, x, 9)[1].wrapping_sub(at(&s, x - 1, 9)[1]) <= 7));
        assert_eq!(fitted([1920, 1080], 960), [960, 540]);
        assert_eq!(fitted([1080, 1920], 960), [540, 960]);
        assert_eq!(fitted([640, 360], 960), [640, 360]);
        assert_eq!(fitted([4000, 3], 960), [960, 2]);
    }

    #[test]
    fn upright_whichever_way_it_was_held() {
        // A white corner at the top left of a film held upright.
        let grey = Colours { matrix: Matrix::Bt601, full: true };
        let corner = |x0: u32, y0: u32| {
            move |x: u32, y: u32| [if x / 4 == x0 && y / 4 == y0 { 255 } else { 0 }, 128, 128]
        };
        // 8 wide, 4 high: where that corner is stored for each way of holding.
        for (turn, flip, x, y) in [
            (0, false, 0, 0),
            (1, false, 0, 1),
            (2, false, 3, 1),
            (3, false, 3, 0),
            (0, true, 3, 0),
            (1, true, 3, 1),
        ] {
            let mut p = yuv([16, 8], corner(x, y), grey);
            (p.turn, p.flip) = (turn, flip);
            let [w, h] = p.upright();
            assert_eq!([w, h], if turn % 2 == 1 { [8, 16] } else { [16, 8] });
            let s = p.small([w, h]);
            assert_eq!(at(&s, 1, 1)[1], 255, "turn {turn}, flip {flip}");
            let white = s.bgra.chunks(4).filter(|p| p[1] == 255).count();
            assert_eq!((white, at(&s, w - 1, h - 1)[1]), (16, 0));
        }
    }

    #[test]
    fn planes_say_the_same_as_the_picture() {
        let film = Colours { matrix: Matrix::Bt709, full: false };
        let scene = |x: u32, y: u32| [(40 + x * 2 + y) as u8, (90 + x / 2) as u8, (150 - y) as u8];
        for (turn, flip) in [(0, false), (1, false), (2, true), (3, false), (0, true)] {
            for to in [[64, 48], [32, 24], [30, 20], [33, 25]] {
                let mut p = yuv([64, 48], scene, film);
                (p.turn, p.flip) = (turn, flip);
                let to = if turn % 2 == 1 { [to[1], to[0]] } else { to };
                let planes = p.planes(to);
                assert_eq!(planes.y.len() as u32, to[0] * to[1]);
                assert_eq!(planes.u.len() as u32, to[0].div_ceil(2) * to[1].div_ceil(2));
                let (a, b) = (p.small(to), planes.small(to));
                let far = a.bgra.iter().zip(&b.bgra).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(far < Some(9), "{turn} {flip} {to:?}: {far:?}");
            }
        }
        // Red, green and blue go there and back, and what is seen through.
        for clear in [255, 128] {
            let all = [[250, 20, 40, 255], [250, 20, 40, clear]].concat().repeat(128);
            let p =
                Picture { size: [16, 16], pixels: Pixels::Rgba(all.into()), turn: 0, flip: false };
            let planes = p.planes([8, 8]);
            assert_eq!(planes.a.is_some(), clear < 255);
            let s = planes.small([8, 8]);
            let want = [40, 20, 250, ((255 + u32::from(clear)) / 2) as u8];
            let got = at(&s, 3, 3);
            assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 5), "{got:?} {want:?}");
        }
    }

    #[test]
    fn see_through_edges_keep_their_colour() {
        // Red beside nothing: half of it is there, and it is still red.
        let mut all = Vec::new();
        for _ in 0..4 {
            all.extend([[255, 0, 0, 255], [0, 0, 0, 0]].concat());
        }
        let p = Picture { size: [2, 4], pixels: Pixels::Rgba(all.into()), turn: 0, flip: false };
        let s = p.small([1, 2]);
        assert!(s.clear);
        assert_eq!(at(&s, 0, 0), [0, 0, 255, 128]);
    }
}
