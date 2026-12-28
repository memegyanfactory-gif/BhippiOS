//! Pictures of an editing copy: plain JPEG, each by itself, so any of them
//! can be shown at once.
//!
//! Brightness and colour are written as the film has them. What they mean
//! (which matrix, which range) is noted beside the pictures, so nothing is
//! converted back and forth. Any program can open such a file; FFmpeg takes
//! many of them in a row for a film.

use zune_core::bytestream::ZCursor;
use zune_jpeg::JpegDecoder;

use crate::pool;
use crate::wide::wide;

/// The usual tables of the standard, for brightness and for colour.
const BRIGHT: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const COLOUR: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
/// From coarse to fine, as the standard walks through a block.
const WALK: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Where on that walk each value lies, when rows and columns are swapped.
const UNWALK: [u8; 64] = {
    let (mut out, mut i) = ([0; 64], 0);
    while i < 64 {
        let at = WALK[i] as usize;
        out[at % 8 * 8 + at / 8] = i as u8;
        i += 1;
    }
    out
};

/// How many codes there are of each length, and what they stand for.
type Codes = ([u8; 16], &'static [u8]);

const BRIGHT_FIRST: Codes =
    ([0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
const COLOUR_FIRST: Codes =
    ([0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
const BRIGHT_REST: Codes = (
    [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
    &[
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61,
        0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52,
        0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25,
        0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45,
        0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64,
        0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83,
        0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
        0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6,
        0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3,
        0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8,
        0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
);
const COLOUR_REST: Codes = (
    [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77],
    &[
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61,
        0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33,
        0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18,
        0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44,
        0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63,
        0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
        0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97,
        0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4,
        0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca,
        0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7,
        0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
);

/// Values beside each other in rows without gaps.
#[derive(Clone, Copy)]
pub struct Plane<'a> {
    pub size: [u32; 2],
    pub all: &'a [u8],
}

/// Code and length for each thing that can be said.
type Table = [(u16, u8); 256];

/// Writes pictures of one quality.
pub struct Writer {
    /// What each value is multiplied with (rows and columns swapped), and as
    /// it stands in the file.
    fine: [([f32; 64], [u8; 64]); 2],
    first: [Table; 2],
    rest: [Table; 2],
}

fn table((lengths, what): Codes) -> Table {
    let (mut t, mut code, mut at) = ([(0, 0); 256], 0u16, 0);
    for (i, n) in lengths.iter().enumerate() {
        for _ in 0..*n {
            t[usize::from(what[at])] = (code, i as u8 + 1);
            (code, at) = (code + 1, at + 1);
        }
        code <<= 1;
    }
    t
}

/// For what is only a difference: fine and coarse things in it are worth
/// nearly the same.
const EVEN: [[u8; 64]; 2] = [even(13, 5), even(17, 4)];

const fn even(first: usize, slow: usize) -> [u8; 64] {
    let (mut t, mut i) = ([0; 64], 0);
    while i < 64 {
        t[i] = (first + (i % 8 + i / 8) * 4 / slow) as u8;
        i += 1;
    }
    t
}

impl Writer {
    /// From 1 (small) to 100 (as good as it gets).
    pub fn new(quality: u32) -> Self {
        Self::by([BRIGHT, COLOUR], quality)
    }

    /// For pictures of what has changed.
    pub fn changes(quality: u32) -> Self {
        Self::by(EVEN, quality)
    }

    fn by(tables: [[u8; 64]; 2], quality: u32) -> Self {
        let q = quality.clamp(1, 100);
        let scale = if q < 50 { 5000 / q } else { 200 - q * 2 };
        // The quick way to change a block leaves these factors to the end.
        let k = |i: usize| match i {
            0 => 1.0,
            i => (i as f64 * std::f64::consts::PI / 16.0).cos() * std::f64::consts::SQRT_2,
        };
        let fine = tables.map(|t| {
            let (mut by, mut said) = ([0f32; 64], [0u8; 64]);
            for i in 0..64 {
                let v = ((u32::from(t[i]) * scale + 50) / 100).clamp(1, 255);
                said[i] = v as u8;
                // A block comes out of `turn` with rows and columns swapped.
                by[i % 8 * 8 + i / 8] = (1.0 / (f64::from(v) * k(i / 8) * k(i % 8) * 8.0)) as f32;
            }
            (by, said)
        });
        Self {
            fine,
            first: [table(BRIGHT_FIRST), table(COLOUR_FIRST)],
            rest: [table(BRIGHT_REST), table(COLOUR_REST)],
        }
    }

    /// Brightness, and colour at half its size.
    pub fn colour(&self, y: Plane, u: Plane, v: Plane, out: &mut Vec<u8>) {
        self.head(y.size, true, out);
        blocks(self, &[y, u, v], out);
    }

    /// One plane only: how much can be seen through.
    pub fn grey(&self, y: Plane, out: &mut Vec<u8>) {
        self.head(y.size, false, out);
        blocks(self, &[y], out);
    }

    /// Whether nothing of this block would be written: `kind` 0 is
    /// brightness, 1 colour.
    #[inline(always)]
    pub fn is_nothing(&self, p: Plane, bx: usize, by: usize, kind: usize) -> bool {
        self.whole(p, bx, by, kind).iter().fold(0, |a, v| a | v) == 0
    }

    fn head(&self, [w, h]: [u32; 2], colour: bool, out: &mut Vec<u8>) {
        out.extend([0xff, 0xd8]);
        let mut part = |kind: u8, parts: &[&[u8]]| {
            let len = 2 + parts.iter().map(|p| p.len()).sum::<usize>() as u16;
            out.extend([0xff, kind]);
            out.extend(len.to_be_bytes());
            parts.iter().for_each(|p| out.extend_from_slice(p));
        };
        for (i, (_, said)) in self.fine.iter().enumerate().take(1 + usize::from(colour)) {
            part(0xdb, &[&[i as u8], &WALK.map(|w| said[usize::from(w)])]);
        }
        let ([a, b], [c, d]) = ((h as u16).to_be_bytes(), (w as u16).to_be_bytes());
        if colour {
            part(0xc0, &[&[8, a, b, c, d, 3], &[1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]]);
        } else {
            part(0xc0, &[&[8, a, b, c, d, 1], &[1, 0x11, 0]]);
        }
        let codes =
            [(0, BRIGHT_FIRST), (0x10, BRIGHT_REST), (1, COLOUR_FIRST), (0x11, COLOUR_REST)];
        for (id, (lengths, what)) in &codes[..if colour { 4 } else { 2 }] {
            part(0xc4, &[&[*id], lengths, what]);
        }
        if colour {
            part(0xda, &[&[3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]]);
        } else {
            part(0xda, &[&[1, 1, 0, 0, 63, 0]]);
        }
    }

    /// What a block is made of, in whole numbers.
    #[inline(always)]
    fn whole(&self, p: Plane, bx: usize, by: usize, kind: usize) -> [i32; 64] {
        let mut b = cut(p, bx * 8, by * 8);
        turn(&mut b);
        swap(&mut b);
        turn(&mut b);
        // Rounded the quick way: the low bits of a large float are a whole number.
        const LARGE: f32 = 12_582_912.0;
        let fine = &self.fine[kind].0;
        let mut whole = [0i32; 64];
        let rows = whole.as_chunks_mut::<8>().0.iter_mut().zip(fine.as_chunks::<8>().0);
        for ((out, fine), Row(row)) in rows.zip(b) {
            for i in 0..8 {
                out[i] = (row[i] * fine[i] + LARGE).to_bits() as i32 - LARGE.to_bits() as i32;
            }
        }
        whole
    }

    #[inline(always)]
    fn block(
        &self,
        p: Plane,
        bx: usize,
        by: usize,
        kind: usize,
        before: &mut i32,
        bits: &mut Bits,
    ) {
        let whole = self.whole(p, bx, by, kind);
        // How it differs from the block before, then what is not zero.
        let first = whole[0];
        let (size, low) = said(first - *before);
        *before = first;
        let (code, len) = self.first[kind][usize::from(size)];
        bits.put(u32::from(code) << size | low, len + size);
        let some = whole.map(|v| u8::from(v != 0));
        let mut there = 0u64;
        for (y, row) in some.as_chunks::<8>().0.iter().enumerate() {
            // Eight bytes of 0 or 1 become eight bits.
            let row = u64::from_le_bytes(*row).wrapping_mul(0x0102_0408_1020_4080) >> 56;
            there |= row << (y * 8);
        }
        // In the order of the walk; most blocks have few.
        let (mut found, mut on_walk, mut values) = (there & !1, 0u64, [0i32; 64]);
        while found != 0 {
            let at = found.trailing_zeros() as usize;
            found &= found - 1;
            on_walk |= 1 << UNWALK[at];
            values[usize::from(UNWALK[at])] = whole[at];
        }
        let mut there = on_walk;
        let (rest, mut last) = (&self.rest[kind], 0);
        while there != 0 {
            let i = there.trailing_zeros();
            there &= there - 1;
            let mut run = i - last - 1;
            while run > 15 {
                let (code, len) = rest[0xf0];
                bits.put(code.into(), len);
                run -= 16;
            }
            let (size, low) = said(values[i as usize]);
            let (code, len) = rest[(run as usize) << 4 | usize::from(size)];
            bits.put(u32::from(code) << size | low, len + size);
            last = i;
        }
        if last < 63 {
            let (code, len) = rest[0];
            bits.put(code.into(), len);
        }
    }
}

/// How many bits a number needs, and these bits.
#[inline(always)]
fn said(v: i32) -> (u8, u32) {
    let size = 32 - v.unsigned_abs().leading_zeros();
    let low = if v < 0 { v - 1 } else { v } as u32 & ((1 << size) - 1);
    (size as u8, low)
}

wide! {
/// All blocks of a picture, one after the other: with colour four of
/// brightness and one of each colour together.
fn blocks(by: &Writer, planes: &[Plane], out: &mut Vec<u8>) {
    let mut bits = Bits::new(out);
    let mut before = [0; 3];
    let [w, h] = planes[0].size;
    if let [y, u, v] = planes {
        for my in 0..h.div_ceil(16) as usize {
            for mx in 0..w.div_ceil(16) as usize {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    by.block(*y, mx * 2 + dx, my * 2 + dy, 0, &mut before[0], &mut bits);
                }
                by.block(*u, mx, my, 1, &mut before[1], &mut bits);
                by.block(*v, mx, my, 1, &mut before[2], &mut bits);
            }
        }
    } else {
        for my in 0..h.div_ceil(8) as usize {
            for mx in 0..w.div_ceil(8) as usize {
                by.block(planes[0], mx, my, 0, &mut before[0], &mut bits);
            }
        }
    }
    bits.end();
}
}

/// Eight by eight values around zero. Beyond the edge the last ones go on.
#[inline(always)]
fn cut(p: Plane, x: usize, y: usize) -> [Row; 8] {
    let [w, h] = p.size.map(|n| n as usize);
    let mut out = [Row([0.0; 8]); 8];
    for (r, Row(out)) in out.iter_mut().enumerate() {
        let from = (y + r).min(h - 1) * w;
        let row = &p.all[from..from + w];
        if let Some(row) = row.get(x..).and_then(|r| r.first_chunk::<8>()) {
            *out = row.map(|v| f32::from(v) - 128.0);
        } else {
            for (i, out) in out.iter_mut().enumerate() {
                *out = f32::from(row[(x + i).min(w - 1)]) - 128.0;
            }
        }
    }
    out
}

/// One row of a block. Its values are added and multiplied all at once.
#[derive(Clone, Copy)]
struct Row([f32; 8]);

impl std::ops::Add for Row {
    type Output = Self;
    #[inline(always)]
    fn add(mut self, by: Self) -> Self {
        for i in 0..8 {
            self.0[i] += by.0[i];
        }
        self
    }
}

impl std::ops::Sub for Row {
    type Output = Self;
    #[inline(always)]
    fn sub(mut self, by: Self) -> Self {
        for i in 0..8 {
            self.0[i] -= by.0[i];
        }
        self
    }
}

impl std::ops::Mul<f32> for Row {
    type Output = Self;
    #[inline(always)]
    fn mul(mut self, by: f32) -> Self {
        self.0.iter_mut().for_each(|v| *v *= by);
        self
    }
}

/// Rows and columns change places.
#[inline(always)]
fn swap(b: &mut [Row; 8]) {
    // In three steps: pairs of rows go into each other like two combs.
    for _ in 0..3 {
        let old = *b;
        for i in 0..4 {
            let (Row(l), Row(r)) = (old[i], old[i + 4]);
            b[i * 2] = Row([l[0], r[0], l[1], r[1], l[2], r[2], l[3], r[3]]);
            b[i * 2 + 1] = Row([l[4], r[4], l[5], r[5], l[6], r[6], l[7], r[7]]);
        }
    }
}

/// One direction of the cosine change (Arai, Agui, Nakajima), for all eight
/// columns at once.
#[inline(always)]
fn turn(b: &mut [Row; 8]) {
    let (a0, a7) = (b[0] + b[7], b[0] - b[7]);
    let (a1, a6) = (b[1] + b[6], b[1] - b[6]);
    let (a2, a5) = (b[2] + b[5], b[2] - b[5]);
    let (a3, a4) = (b[3] + b[4], b[3] - b[4]);

    let (e0, e3) = (a0 + a3, a0 - a3);
    let (e1, e2) = (a1 + a2, a1 - a2);
    let z = (e2 + e3) * 0.707_106_77;
    (b[0], b[4], b[2], b[6]) = (e0 + e1, e0 - e1, e3 + z, e3 - z);

    let (o0, o1, o2) = (a4 + a5, a5 + a6, a6 + a7);
    let z5 = (o0 - o2) * 0.382_683_43;
    let z2 = o0 * 0.541_196_1 + z5;
    let z4 = o2 * 1.306_563 + z5;
    let z3 = o1 * 0.707_106_77;
    let (z11, z13) = (a7 + z3, a7 - z3);
    (b[5], b[3], b[1], b[7]) = (z13 + z2, z13 - z2, z11 + z4, z11 - z4);
}

/// Collects bits and gives them out as bytes.
struct Bits<'a> {
    out: &'a mut Vec<u8>,
    held: u64,
    free: u32,
}

impl<'a> Bits<'a> {
    fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out, held: 0, free: 64 }
    }

    #[inline(always)]
    fn put(&mut self, bits: u32, len: u8) {
        self.free -= u32::from(len);
        self.held |= u64::from(bits) << self.free;
        if self.free <= 32 {
            let word = (self.held >> 32) as u32;
            // A byte of ones is followed by a zero, or it would be a mark.
            if word & 0x8080_8080 & !word.wrapping_add(0x0101_0101) == 0 {
                self.out.extend_from_slice(&word.to_be_bytes());
            } else {
                word.to_be_bytes().iter().for_each(|b| self.byte(*b));
            }
            self.held <<= 32;
            self.free += 32;
        }
    }

    fn byte(&mut self, b: u8) {
        self.out.push(b);
        if b == 0xff {
            self.out.push(0);
        }
    }

    fn end(mut self) {
        // Filled up with ones.
        let left = 64 - self.free;
        self.held |= u64::MAX.checked_shr(left).unwrap_or(0);
        for i in 0..left.div_ceil(8) {
            self.byte((self.held >> (56 - i * 8)) as u8);
        }
        self.out.extend([0xff, 0xd9]);
    }
}

/// The planes of a picture written by [`Writer`]: three, or one.
pub fn read(all: &[u8]) -> Option<([u32; 2], Vec<Vec<u8>>)> {
    let mut d = JpegDecoder::new(ZCursor::new(all));
    d.decode_headers().ok()?;
    let mut raw = d.raw_output();
    let (n, layout) = (raw.num_components()?, raw.layout()?);
    let strides: Vec<usize> = layout[..n].iter().map(|p| p.width).collect();
    let mut planes: Vec<Vec<u8>> =
        layout[..n].iter().map(|p| pool::take(p.width * p.height)).collect();
    let mut rows: Vec<&mut [u8]> = planes.iter_mut().map(Vec::as_mut_slice).collect();
    raw.decode_into_planes_strided(&mut rows, &strides).ok()?;
    let size = [layout[0].width as u32, layout[0].height as u32];
    Some((size, planes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(size: [u32; 2], f: impl Fn(u32, u32) -> u8) -> Vec<u8> {
        (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect()
    }

    fn off(a: &[u8], b: &[u8]) -> f64 {
        assert_eq!(a.len(), b.len());
        let sum: f64 = a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2)).sum();
        (sum / a.len() as f64).sqrt()
    }

    /// Something with edges, slopes and grain.
    fn scene(x: u32, y: u32) -> u8 {
        let grain = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)) >> 28;
        let edge = if (x / 23 + y / 17).is_multiple_of(3) { 90 } else { 20 };
        (edge + (x + y) % 100 + grain) as u8
    }

    #[test]
    fn pictures_come_back() {
        for size in [[96, 64], [97, 63], [1, 1], [16, 8], [33, 200]] {
            let half = size.map(|n: u32| n.div_ceil(2));
            let y = picture(size, scene);
            let u = picture(half, |x, _| (100 + x % 50) as u8);
            let v = picture(half, |_, y| (180 - y % 90) as u8);
            // As close as another writer with the same tables gets.
            let as_good = |of: &[u8], got: &[u8], quality: u8| {
                let mut out = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
                    .encode(of, size[0], size[1], image::ExtendedColorType::L8)
                    .unwrap();
                let other = image::load_from_memory(&out).unwrap().into_luma8();
                let (e, theirs) = (off(of, got), off(of, other.as_raw()));
                assert!(e < theirs * 1.02 + 0.12, "{size:?} at {quality}: {e}, they {theirs}");
            };
            for quality in [40u8, 80, 100] {
                let mut out = Vec::new();
                Writer::new(quality.into()).colour(
                    Plane { size, all: &y },
                    Plane { size: half, all: &u },
                    Plane { size: half, all: &v },
                    &mut out,
                );
                let (got, planes) = read(&out).unwrap();
                assert_eq!((got, planes.len()), (size, 3));
                as_good(&y, &planes[0], quality);
                for (c, got) in [(&u, &planes[1]), (&v, &planes[2])] {
                    assert!(off(c, got) < 9.0, "{size:?} at {quality}: colour {}", off(c, got));
                }
                // Another decoder agrees on what this is.
                let other = image::load_from_memory(&out).unwrap();
                assert_eq!([other.width(), other.height()], size);
            }
            let mut out = Vec::new();
            Writer::new(95).grey(Plane { size, all: &y }, &mut out);
            let (got, planes) = read(&out).unwrap();
            assert_eq!((got, planes.len()), (size, 1));
            as_good(&y, &planes[0], 95);
        }
    }

    #[test]
    fn wild_values_and_broken_bytes() {
        // The hardest there is: every value jumps from one end to the other.
        let mut x = 3u64;
        let mut roll = || {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as u32
        };
        let size = [128, 128];
        let y: Vec<u8> = (0..128 * 128).map(|_| if roll() % 2 == 0 { 0 } else { 255 }).collect();
        let c: Vec<u8> = (0..64 * 64).map(|_| roll() as u8).collect();
        let half = Plane { size: [64, 64], all: &c };
        let mut out = Vec::new();
        Writer::new(100).colour(Plane { size, all: &y }, half, half, &mut out);
        let (_, planes) = read(&out).unwrap();
        assert!(off(&y, &planes[0]) < 2.0, "{}", off(&y, &planes[0]));
        for _ in 0..400 {
            let mut b = out.clone();
            for _ in 0..1 + roll() % 5 {
                let at = roll() as usize % b.len();
                b[at] = roll() as u8;
            }
            b.truncate(1 + roll() as usize % b.len());
            let _ = read(&b);
        }
        assert!(read(&[]).is_none());
    }
}
