//! How far away each place of a single picture is, guessed from what it shows,
//! as the network "Depth Anything V2" does it (Yang and others, 2024): DINOv2
//! looks at the picture in patches, a DPT head puts four of its views together.
//! Reckoned here on the processor, so it needs no other program and no GPU.
//! What the network has learned lies in `data/depth.bin`: the small model of
//! its makers (Apache 2.0, `data/depth.md`), packed from 99 to 18 MB.

use std::borrow::Cow;
use std::sync::Mutex;

use bhippi_draw::Pic;
use serde_json::Value;

use crate::Problem;
use crate::planes::shared;

/// Pixels of a patch, across and down.
const PATCH: usize = 14;
/// The shorter side the network was taught with.
pub const USUAL: usize = 518;

/// A table seen in steps: `down` from row to row, `across` from place to place.
#[derive(Clone, Copy)]
struct Table<'a> {
    v: &'a [f32],
    rows: usize,
    wide: usize,
    down: usize,
    across: usize,
}

impl<'a> Table<'a> {
    fn new(v: &'a [f32], rows: usize, wide: usize) -> Self {
        Self { v, rows, wide, down: wide, across: 1 }
    }

    /// Rows become columns.
    fn turned(self) -> Self {
        Self { rows: self.wide, wide: self.rows, down: self.across, across: self.down, ..self }
    }

    fn fits(&self) -> bool {
        self.rows == 0
            || self.wide == 0
            || (self.rows - 1) * self.down + (self.wide - 1) * self.across < self.v.len()
    }
}

/// `out` = `a` · `b`, its rows `down` apart.
fn product(a: Table, b: Table, out: &mut [f32], down: usize) {
    if a.rows == 0 || b.wide == 0 {
        return;
    }
    assert!(
        a.wide == b.rows
            && a.fits()
            && b.fits()
            && down >= b.wide
            && (a.rows - 1) * down + b.wide <= out.len(),
        "tables of the wrong size"
    );
    // SAFETY: every place that is read or written lies inside its slice, as
    // the line above makes sure; `out` is borrowed alone.
    unsafe {
        matrixmultiply::sgemm(
            a.rows,
            a.wide,
            b.wide,
            1.0,
            a.v.as_ptr(),
            a.down as isize,
            a.across as isize,
            b.v.as_ptr(),
            b.down as isize,
            b.across as isize,
            0.0,
            out.as_mut_ptr(),
            down as isize,
            1,
        );
    }
}

/// Fills `out`, `each` rows of `wide` at a time, on a few threads.
fn in_parts(out: &mut [f32], wide: usize, each: usize, work: impl Fn(usize, &mut [f32]) + Sync) {
    let parts: Vec<Mutex<&mut [f32]>> = out.chunks_mut(each * wide).map(Mutex::new).collect();
    shared(parts.len(), |i| {
        if let Ok(mut part) = parts[i].lock() {
            work(i * each, &mut part);
        }
    });
}

/// e to the power of x, to a part in ten million; a loop of it runs many at once.
#[inline(always)]
fn e(x: f32) -> f32 {
    const ROUND: f32 = 12_582_912.0;
    let x = x.clamp(-87.0, 87.0);
    let n = (x * std::f32::consts::LOG2_E + ROUND) - ROUND;
    let r = x - n * 0.693_359_4 + n * 2.121_944_4e-4;
    let p = 1.987_569_1e-4;
    let p = p * r + 1.398_2e-3;
    let p = p * r + 8.333_452e-3;
    let p = p * r + 4.166_579_6e-2;
    let p = p * r + 0.166_666_65;
    let p = p * r + 0.5;
    let p = 1.0 + r + r * r * p;
    p * f32::from_bits(((n as i32).wrapping_add(127) as u32) << 23)
}

/// What each of a row weighs among all of them: e to the power of `k` times
/// its number, made so that all together are 1.
fn shares(row: &mut [f32], k: f32) {
    const AT_ONCE: usize = 8;
    let mut top = [f32::MIN; AT_ONCE];
    for eight in row.chunks(AT_ONCE) {
        for (t, v) in top.iter_mut().zip(eight) {
            *t = if *v > *t { *v } else { *t };
        }
    }
    let top = top.into_iter().fold(f32::MIN, f32::max);
    let mut sum = [0f32; AT_ONCE];
    for eight in row.chunks_mut(AT_ONCE) {
        for (s, v) in sum.iter_mut().zip(eight) {
            *v = e((*v - top) * k);
            *s += *v;
        }
    }
    let k = 1.0 / sum.into_iter().sum::<f32>();
    row.iter_mut().for_each(|v| *v *= k);
}

/// The share of a bell curve left of x, times x (GELU).
#[inline(always)]
fn gelu(x: f32) -> f32 {
    let a = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * a);
    let p = 1.061_405_4;
    let p = p * t - 1.453_152_1;
    let p = p * t + 1.421_413_8;
    let p = p * t - 0.284_496_72;
    let p = p * t + 0.254_829_6;
    let rest = 0.5 * p * t * e(-a * a);
    x * if x > 0.0 { 1.0 - rest } else { rest }
}

/// Places of `d` numbers each, as many as `w` × `h`.
#[derive(Debug, Clone, Default)]
struct Sheet {
    w: usize,
    h: usize,
    d: usize,
    v: Vec<f32>,
}

impl Sheet {
    fn new(w: usize, h: usize, d: usize) -> Self {
        Self { w, h, d, v: vec![0.0; w * h * d] }
    }

    /// At another size, straight between the places; the corners stay.
    fn resized(&self, w: usize, h: usize) -> Self {
        let mut out = Self::new(w, h, self.d);
        let at = |i: usize, n: usize, own: usize| {
            let x = if n > 1 { (i * (own - 1)) as f32 / (n - 1) as f32 } else { 0.0 };
            let a = (x as usize).min(own - 1);
            (a, (a + 1).min(own - 1), x - a as f32)
        };
        let across: Vec<_> = (0..w).map(|x| at(x, w, self.w)).collect();
        in_parts(&mut out.v, w * self.d, 8, |from, part| {
            for (y, row) in part.chunks_mut(w * self.d).enumerate() {
                let (a, b, k) = at(from + y, h, self.h);
                for (o, (p, q, j)) in row.chunks_exact_mut(self.d).zip(&across) {
                    let of = |y: usize, x: usize| &self.v[(y * self.w + x) * self.d..][..self.d];
                    let (aa, ab, ba, bb) = (of(a, *p), of(a, *q), of(b, *p), of(b, *q));
                    let (kaa, kab) = ((1.0 - k) * (1.0 - j), (1.0 - k) * j);
                    let (kba, kbb) = (k * (1.0 - j), k * j);
                    for (n, o) in o.iter_mut().enumerate() {
                        *o = aa[n] * kaa + ab[n] * kab + ba[n] * kba + bb[n] * kbb;
                    }
                }
            }
        });
        out
    }
}

/// `into` numbers out of `from`: a table and what is added.
#[derive(Default)]
struct Line {
    from: usize,
    into: usize,
    w: Vec<f32>,
    b: Vec<f32>,
}

impl Line {
    fn run(&self, x: &[f32], out: &mut [f32]) {
        in_parts(out, self.into, 816, |from, part| {
            let rows = part.len() / self.into;
            let a = Table::new(&x[from * self.from..], rows, self.from);
            product(a, Table::new(&self.w, self.into, self.from).turned(), part, self.into);
            self.add(part);
        });
    }

    fn add(&self, out: &mut [f32]) {
        for row in out.chunks_exact_mut(self.into) {
            row.iter_mut().zip(&self.b).for_each(|(o, b)| *o += b);
        }
    }

    fn of(&self, s: &Sheet) -> Sheet {
        let mut out = Sheet::new(s.w, s.h, self.into);
        self.run(&s.v, &mut out.v);
        out
    }
}

/// A look at 3 × 3 places round each: `line` takes them in reading order.
#[derive(Default)]
struct Round {
    line: Line,
}

impl Round {
    /// Every place, or every `step`-th.
    fn of(&self, s: &Sheet, step: usize) -> Sheet {
        let [w, h] = [s.w, s.h].map(|v| (v - 1) / step + 1);
        let mut out = Sheet::new(w, h, self.line.into);
        let (d, wide) = (s.d, self.line.from);
        in_parts(&mut out.v, self.line.into, 192, |from, part| {
            let rows = part.len() / self.line.into;
            let mut near = vec![0f32; rows * wide];
            for (i, near) in near.chunks_exact_mut(wide).enumerate() {
                let (x, y) = ((from + i) % w * step, (from + i) / w * step);
                // The first and last column may have a neighbour missing.
                let (a, b) = (usize::from(x == 0), 3 - usize::from(x + 1 >= s.w));
                for ky in 0..3 {
                    if y + ky < 1 || y + ky > s.h {
                        continue;
                    }
                    let row = (y + ky - 1) * s.w;
                    near[(ky * 3 + a) * d..(ky * 3 + b) * d]
                        .copy_from_slice(&s.v[(row + x + a - 1) * d..(row + x + b - 1) * d]);
                }
            }
            let a = Table::new(&near, rows, wide);
            let b = Table::new(&self.line.w, self.line.into, wide).turned();
            product(a, b, part, self.line.into);
            self.line.add(part);
        });
        out
    }
}

/// Each place becomes `times` × `times` places.
#[derive(Default)]
struct Grow {
    times: usize,
    line: Line,
}

impl Grow {
    fn of(&self, s: &Sheet) -> Sheet {
        let (k, d) = (self.times, self.line.into / (self.times * self.times));
        let all = self.line.of(s);
        let mut out = Sheet::new(s.w * k, s.h * k, d);
        for (i, v) in all.v.chunks_exact(self.line.into).enumerate() {
            let (x, y) = (i % s.w * k, i / s.w * k);
            for (ky, v) in v.chunks_exact(k * d).enumerate() {
                out.v[((y + ky) * s.w * k + x) * d..][..k * d].copy_from_slice(v);
            }
        }
        out
    }
}

/// Mean and spread of each row taken away, then its own put in.
#[derive(Default)]
struct Norm {
    w: Vec<f32>,
    b: Vec<f32>,
}

impl Norm {
    fn of(&self, x: &[f32]) -> Vec<f32> {
        let d = self.w.len();
        let mut out = x.to_vec();
        in_parts(&mut out, d, 256, |_, part| {
            for row in part.chunks_exact_mut(d) {
                let mean = row.iter().sum::<f32>() / d as f32;
                let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / d as f32;
                let k = 1.0 / (var + 1e-6).sqrt();
                for (v, (w, b)) in row.iter_mut().zip(self.w.iter().zip(&self.b)) {
                    *v = (*v - mean) * k * w + b;
                }
            }
        });
        out
    }
}

/// One round of looking: each patch asks all others, then thinks for itself.
#[derive(Default)]
struct Block {
    before: Norm,
    /// What each asks, what it answers to and what it says: three in one.
    ask: Line,
    told: Line,
    much: Vec<f32>,
    then: Norm,
    wide: Line,
    back: Line,
    also: Vec<f32>,
}

impl Block {
    fn run(&self, x: &mut [f32], heads: usize) {
        let d = self.much.len();
        let n = x.len() / d;
        let y = self.before.of(x);
        let mut all = vec![0f32; n * 3 * d];
        self.ask.run(&y, &mut all);
        let one = d / heads;
        let near = 1.0 / (one as f32).sqrt();
        let part_of = |k: usize, h: usize, from: usize, rows: usize| Table {
            v: &all[from * 3 * d + k * d + h * one..],
            rows,
            wide: one,
            down: 3 * d,
            across: 1,
        };
        let mut heard = vec![0f32; n * d];
        in_parts(&mut heard, d, 408, |from, part| {
            let rows = part.len() / d;
            let mut like = vec![0f32; rows * n];
            for h in 0..heads {
                product(part_of(0, h, from, rows), part_of(1, h, 0, n).turned(), &mut like, n);
                like.chunks_exact_mut(n).for_each(|row| shares(row, near));
                product(Table::new(&like, rows, n), part_of(2, h, 0, n), &mut part[h * one..], d);
            }
        });
        let mut said = vec![0f32; n * d];
        self.told.run(&heard, &mut said);
        let add = |x: &mut [f32], y: &[f32], much: &[f32]| {
            for (x, y) in x.chunks_exact_mut(d).zip(y.chunks_exact(d)) {
                x.iter_mut().zip(y.iter().zip(much)).for_each(|(x, (y, k))| *x += y * k);
            }
        };
        add(x, &said, &self.much);
        let y = self.then.of(x);
        let mut wide = vec![0f32; n * self.wide.into];
        self.wide.run(&y, &mut wide);
        in_parts(&mut wide, self.wide.into, 64, |_, part| {
            part.iter_mut().for_each(|v| *v = gelu(*v));
        });
        self.back.run(&wide, &mut said);
        add(x, &said, &self.also);
    }
}

/// Two looks round, laid on what was there.
#[derive(Default)]
struct Twice([Round; 2]);

impl Twice {
    fn of(&self, s: Sheet) -> Sheet {
        let bend = |s: &mut Sheet| s.v.iter_mut().for_each(|v| *v = v.max(0.0));
        let mut one = s.clone();
        bend(&mut one);
        let mut one = self.0[0].of(&one, 1);
        bend(&mut one);
        let mut one = self.0[1].of(&one, 1);
        one.v.iter_mut().zip(&s.v).for_each(|(a, b)| *a += b);
        one
    }
}

/// Two views of different fineness become one.
#[derive(Default)]
struct Join {
    finer: Option<Twice>,
    both: Twice,
    out: Line,
}

/// Numbers that share one scale when they are packed.
pub const GROUP: usize = 32;
/// Bytes of such a group: its scale (16 bits), then five bits for each.
pub const PACKED: usize = 2 + GROUP * 5 / 8;

/// The file of weights: a table of names, then the numbers, as a
/// `.safetensors` file has them. `Q5` is our own: see [`GROUP`].
pub struct Weights {
    table: serde_json::Map<String, Value>,
    bytes: Cow<'static, [u8]>,
    from: usize,
}

fn broken(why: impl Into<String>) -> Problem {
    Problem::new(
        "bad_model",
        format!("The depth model cannot be used: {}", why.into()),
        "Give a depth map of another program with `depth` instead.",
    )
}

impl Weights {
    pub fn of(bytes: impl Into<Cow<'static, [u8]>>) -> Result<Self, Problem> {
        let bytes = bytes.into();
        let long = bytes
            .first_chunk::<8>()
            .map(|b| u64::from_le_bytes(*b))
            .filter(|n| *n < 50_000_000 && *n as usize + 8 <= bytes.len())
            .ok_or_else(|| broken("its file begins wrong."))?;
        let from = 8 + long as usize;
        let Ok(Value::Object(table)) = serde_json::from_slice(&bytes[8..from]) else {
            return Err(broken("its table of contents cannot be read."));
        };
        Ok(Self { table, bytes, from })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.table.keys().map(String::as_str).filter(|n| *n != "__metadata__")
    }

    pub fn shape(&self, name: &str) -> Option<Vec<usize>> {
        let v = self.table.get(name)?.get("shape")?.as_array()?;
        v.iter().map(|v| v.as_u64().map(|v| v as usize)).collect()
    }

    pub fn get(&self, name: &str, shape: &[usize]) -> Result<Vec<f32>, Problem> {
        let one = self.table.get(name).ok_or_else(|| broken(format!("`{name}` is missing.")))?;
        if self.shape(name).as_deref() != Some(shape) {
            return Err(broken(format!("`{name}` has another size than expected.")));
        }
        let ends = one.get("data_offsets").and_then(Value::as_array);
        let end = |k: usize| ends.and_then(|e| e.get(k)?.as_u64()).map(|v| v as usize);
        let raw = end(0)
            .zip(end(1))
            .and_then(|(a, b)| Some((self.from.checked_add(a)?, self.from.checked_add(b)?)))
            .and_then(|(a, b)| self.bytes.get(a..b))
            .ok_or_else(|| broken(format!("`{name}` lies outside its file.")))?;
        let count: usize = shape.iter().product();
        let mut v: Vec<f32> = match one.get("dtype").and_then(Value::as_str) {
            Some("F32") => raw.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
            Some("F16") => {
                raw.as_chunks().0.iter().map(|b| halved(u16::from_le_bytes(*b))).collect()
            }
            Some("Q5") => unpacked(raw),
            kind => return Err(broken(format!("numbers of the kind {kind:?} are not read."))),
        };
        if v.len() < count || v.len() >= count + GROUP {
            return Err(broken(format!("`{name}` has another length than expected.")));
        }
        v.truncate(count);
        Ok(v)
    }

    fn line(&self, name: &str, from: usize, into: usize) -> Result<Line, Problem> {
        Ok(Line {
            from,
            into,
            w: self.get(&format!("{name}.weight"), &[into, from])?,
            b: self.get(&format!("{name}.bias"), &[into])?,
        })
    }

    /// The same, kept as a look at a single place.
    fn single(&self, name: &str, from: usize, into: usize) -> Result<Line, Problem> {
        Ok(Line {
            from,
            into,
            w: self.get(&format!("{name}.weight"), &[into, from, 1, 1])?,
            b: self.get(&format!("{name}.bias"), &[into])?,
        })
    }

    fn round(&self, name: &str, from: usize, into: usize, adds: bool) -> Result<Round, Problem> {
        let own = self.get(&format!("{name}.weight"), &[into, from, 3, 3])?;
        let mut w = vec![0f32; own.len()];
        for (i, v) in own.iter().enumerate() {
            let (k, c, o) = (i % 9, i / 9 % from, i / 9 / from);
            w[o * 9 * from + k * from + c] = *v;
        }
        let b = if adds { self.get(&format!("{name}.bias"), &[into])? } else { vec![0.0; into] };
        Ok(Round { line: Line { from: 9 * from, into, w, b } })
    }

    fn grow(&self, name: &str, d: usize, times: usize) -> Result<Grow, Problem> {
        let own = self.get(&format!("{name}.weight"), &[d, d, times, times])?;
        let bias = self.get(&format!("{name}.bias"), &[d])?;
        let many = times * times;
        let mut w = vec![0f32; own.len()];
        for (i, v) in own.iter().enumerate() {
            let (k, o, c) = (i % many, i / many % d, i / many / d);
            w[(k * d + o) * d + c] = *v;
        }
        let b = (0..many * d).map(|i| bias[i % d]).collect();
        Ok(Grow { times, line: Line { from: d, into: many * d, w, b } })
    }

    fn norm(&self, name: &str, d: usize) -> Result<Norm, Problem> {
        Ok(Norm {
            w: self.get(&format!("{name}.weight"), &[d])?,
            b: self.get(&format!("{name}.bias"), &[d])?,
        })
    }

    fn twice(&self, name: &str, d: usize) -> Result<Twice, Problem> {
        let one = |k: usize| self.round(&format!("{name}.convolution{k}"), d, d, true);
        Ok(Twice([one(1)?, one(2)?]))
    }
}

/// Groups of numbers with five bits each, times the scale before them.
fn unpacked(raw: &[u8]) -> Vec<f32> {
    let mut out = vec![0f32; raw.len() / PACKED * GROUP];
    in_parts(&mut out, GROUP, 8192, |from, part| {
        let groups = raw[from * PACKED..].as_chunks::<PACKED>().0;
        for (group, out) in groups.iter().zip(part.chunks_mut(GROUP)) {
            let k = halved(u16::from_le_bytes([group[0], group[1]]));
            for (five, out) in group[2..].as_chunks::<5>().0.iter().zip(out.chunks_mut(8)) {
                let bits = five.iter().rev().fold(0u64, |all, b| all << 8 | u64::from(*b));
                for (i, o) in out.iter_mut().enumerate() {
                    *o = ((bits >> (5 * i) & 31) as f32 - 16.0) * k;
                }
            }
        }
    });
    out
}

/// A number of 16 bits.
pub fn halved(b: u16) -> f32 {
    let sign = u32::from(b >> 15) << 31;
    let (up, rest) = (u32::from(b >> 10 & 31), u32::from(b & 1023));
    match (up, rest) {
        (0, 0) => f32::from_bits(sign),
        (0, _) => {
            let v = rest as f32 / 16_777_216.0;
            if sign == 0 { v } else { -v }
        }
        (31, _) => f32::from_bits(sign | 0x7f80_0000 | rest << 13),
        _ => f32::from_bits(sign | (up + 112) << 23 | rest << 13),
    }
}

/// The nearest number of 16 bits.
pub fn half(v: f32) -> u16 {
    let sign = (v.to_bits() >> 16 & 0x8000) as u16;
    let a = v.to_bits() & 0x7fff_ffff;
    if a >= 0x477f_f000 {
        return sign | 0x7bff;
    }
    if a < 0x3880_0000 {
        // Smaller than its own steps allow: even steps from nothing on.
        return sign | (f32::from_bits(a) * 16_777_216.0).round_ties_even() as u16;
    }
    let up = a + 0x0fff + (a >> 13 & 1);
    sign | ((up - 0x3800_0000) >> 13) as u16
}

/// The whole network, ready to look.
pub struct Net {
    heads: usize,
    /// After which rounds a view is taken.
    taken: Vec<usize>,
    first: Vec<f32>,
    /// What says where a patch lies: `side` × `side` of them.
    places: Vec<f32>,
    side: usize,
    patch: Line,
    blocks: Vec<Block>,
    norm: Norm,
    bring: Vec<Line>,
    grow: [Grow; 2],
    fewer: Round,
    alike: Vec<Round>,
    joins: Vec<Join>,
    end: (Round, Round, Line),
}

impl Net {
    /// The one that comes with Bhippi.
    pub fn own() -> Result<Self, Problem> {
        Self::of(&Weights::of(&include_bytes!("../data/depth.bin")[..])?)
    }

    pub fn of(w: &Weights) -> Result<Self, Problem> {
        let at = "backbone.embeddings";
        let size: Option<[usize; 3]> =
            w.shape(&format!("{at}.position_embeddings")).and_then(|s| s.try_into().ok());
        let Some([1, many, d]) = size else {
            return Err(broken("it is not Depth Anything V2."));
        };
        let heads = d / 64;
        let mut rounds = 0;
        while w.shape(&format!("backbone.encoder.layer.{rounds}.norm1.weight")).is_some() {
            rounds += 1;
        }
        let side = (many.saturating_sub(1) as f64).sqrt().round() as usize;
        if heads == 0 || d % heads != 0 || rounds < 4 || side * side + 1 != many || side == 0 {
            return Err(broken("it is not Depth Anything V2."));
        }
        let taken = (1..=4).map(|k| k * rounds / 4).collect();

        let patch_from = 3 * PATCH * PATCH;
        let name = format!("{at}.patch_embeddings.projection");
        let patch = Line {
            from: patch_from,
            into: d,
            w: w.get(&format!("{name}.weight"), &[d, 3, PATCH, PATCH])?,
            b: w.get(&format!("{name}.bias"), &[d])?,
        };
        let blocks = (0..rounds)
            .map(|k| {
                let at = format!("backbone.encoder.layer.{k}");
                let mut ask = Line { from: d, into: 3 * d, ..Default::default() };
                for part in ["query", "key", "value"] {
                    let one = w.line(&format!("{at}.attention.attention.{part}"), d, d)?;
                    ask.w.extend(one.w);
                    ask.b.extend(one.b);
                }
                let wide = w
                    .shape(&format!("{at}.mlp.fc1.bias"))
                    .and_then(|s| s.first().copied())
                    .ok_or_else(|| broken("a part of it is missing."))?;
                Ok(Block {
                    before: w.norm(&format!("{at}.norm1"), d)?,
                    ask,
                    told: w.line(&format!("{at}.attention.output.dense"), d, d)?,
                    much: w.get(&format!("{at}.layer_scale1.lambda1"), &[d])?,
                    then: w.norm(&format!("{at}.norm2"), d)?,
                    wide: w.line(&format!("{at}.mlp.fc1"), d, wide)?,
                    back: w.line(&format!("{at}.mlp.fc2"), wide, d)?,
                    also: w.get(&format!("{at}.layer_scale2.lambda1"), &[d])?,
                })
            })
            .collect::<Result<Vec<_>, Problem>>()?;

        let stage = |k: usize| format!("neck.reassemble_stage.layers.{k}");
        let deep = (0..4)
            .map(|k| {
                w.shape(&format!("{}.projection.bias", stage(k)))
                    .and_then(|s| s.first().copied())
                    .ok_or_else(|| broken("a part of it is missing."))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let bring = (0..4)
            .map(|k| w.single(&format!("{}.projection", stage(k)), d, deep[k]))
            .collect::<Result<Vec<_>, _>>()?;
        let one = w
            .shape("neck.convs.0.weight")
            .and_then(|s| s.first().copied())
            .ok_or_else(|| broken("a part of it is missing."))?;
        let joins = (0..4)
            .map(|k| {
                let at = format!("neck.fusion_stage.layers.{k}");
                let finer =
                    (k > 0).then(|| w.twice(&format!("{at}.residual_layer1"), one)).transpose()?;
                Ok(Join {
                    finer,
                    both: w.twice(&format!("{at}.residual_layer2"), one)?,
                    out: w.single(&format!("{at}.projection"), one, one)?,
                })
            })
            .collect::<Result<Vec<_>, Problem>>()?;
        let last = w
            .shape("head.conv2.bias")
            .and_then(|s| s.first().copied())
            .ok_or_else(|| broken("a part of it is missing."))?;
        Ok(Self {
            heads,
            taken,
            first: w.get(&format!("{at}.cls_token"), &[1, 1, d])?,
            places: w.get(&format!("{at}.position_embeddings"), &[1, many, d])?,
            side,
            patch,
            blocks,
            norm: w.norm("backbone.layernorm", d)?,
            bring,
            grow: [
                w.grow(&format!("{}.resize", stage(0)), deep[0], 4)?,
                w.grow(&format!("{}.resize", stage(1)), deep[1], 2)?,
            ],
            fewer: w.round(&format!("{}.resize", stage(3)), deep[3], deep[3], true)?,
            alike: (0..4)
                .map(|k| w.round(&format!("neck.convs.{k}"), deep[k], one, false))
                .collect::<Result<Vec<_>, _>>()?,
            joins,
            end: (
                w.round("head.conv1", one, one / 2, true)?,
                w.round("head.conv2", one / 2, last, true)?,
                w.single("head.conv3", last, 1)?,
            ),
        })
    }

    /// What says where a patch lies, for `w` × `h` patches: the table it was
    /// taught with, bent to that size (cubic, as its makers do).
    fn placed(&self, w: usize, h: usize) -> Vec<f32> {
        let (d, n) = (self.norm.w.len(), self.side);
        let own = &self.places[d..];
        if (w, h) == (n, n) {
            return own.to_vec();
        }
        let weigh = |i: usize, long: usize| -> [(usize, f32); 4] {
            const A: f32 = -0.75;
            let x = (i as f32 + 0.5) * (n as f32 / long as f32) - 0.5;
            let (from, t) = (x.floor(), x - x.floor());
            let near = |t: f32| ((A + 2.0) * t - (A + 3.0)) * t * t + 1.0;
            let far = |t: f32| ((A * t - 5.0 * A) * t + 8.0 * A) * t - 4.0 * A;
            let k = [far(t + 1.0), near(t), near(1.0 - t), far(2.0 - t)];
            std::array::from_fn(|j| {
                ((from as i64 + j as i64 - 1).clamp(0, n as i64 - 1) as usize, k[j])
            })
        };
        let across: Vec<_> = (0..w).map(|x| weigh(x, w)).collect();
        let mut out = vec![0f32; w * h * d];
        for (i, o) in out.chunks_exact_mut(d).enumerate() {
            for (y, a) in weigh(i / w, h) {
                for (x, b) in across[i % w] {
                    let from = &own[(y * n + x) * d..][..d];
                    o.iter_mut().zip(from).for_each(|(o, v)| *o += v * a * b);
                }
            }
        }
        out
    }

    /// `x`: three planes of `w` × `h`, both a multiple of the patch, light and
    /// spread as it was taught. The answer is as large; more is nearer.
    pub fn look(&self, x: &[f32], w: usize, h: usize) -> Vec<f32> {
        let (pw, ph, d) = (w / PATCH, h / PATCH, self.norm.w.len());
        let n = pw * ph;
        let mut patches = vec![0f32; n * self.patch.from];
        for (i, out) in patches.chunks_exact_mut(self.patch.from).enumerate() {
            for (j, row) in out.as_chunks_mut::<PATCH>().0.iter_mut().enumerate() {
                let (c, y) = (j / PATCH, i / pw * PATCH + j % PATCH);
                row.copy_from_slice(&x[(c * h + y) * w + i % pw * PATCH..][..PATCH]);
            }
        }
        let mut all = vec![0f32; (n + 1) * d];
        let (first, rest) = all.split_at_mut(d);
        for (o, (a, b)) in first.iter_mut().zip(self.first.iter().zip(&self.places)) {
            *o = a + b;
        }
        self.patch.run(&patches, rest);
        rest.iter_mut().zip(self.placed(pw, ph)).for_each(|(o, v)| *o += v);

        let mut views = Vec::with_capacity(4);
        for (k, block) in self.blocks.iter().enumerate() {
            block.run(&mut all, self.heads);
            for (j, _) in self.taken.iter().enumerate().filter(|(_, t)| **t == k + 1) {
                let v = self.norm.of(&all)[d..].to_vec();
                views.push((j, self.bring[j].of(&Sheet { w: pw, h: ph, d, v })));
            }
        }
        views.sort_by_key(|(j, _)| *j);
        let views: Vec<Sheet> = views
            .into_iter()
            .map(|(j, v)| {
                let v = match j {
                    0 | 1 => self.grow[j].of(&v),
                    2 => v,
                    _ => self.fewer.of(&v, 2),
                };
                self.alike[j].of(&v, 1)
            })
            .collect();

        let mut now = Sheet::default();
        for (k, join) in self.joins.iter().enumerate() {
            let own = views[3 - k].clone();
            let both = match &join.finer {
                Some(finer) => {
                    let mut own = finer.of(own);
                    own.v.iter_mut().zip(&now.v).for_each(|(a, b)| *a += b);
                    own
                }
                None => own,
            };
            let both = join.both.of(both);
            let [bw, bh] =
                if k < 3 { [views[2 - k].w, views[2 - k].h] } else { [both.w * 2, both.h * 2] };
            now = join.out.of(&both.resized(bw, bh));
        }
        let now = self.end.0.of(&now, 1).resized(w, h);
        let mut now = self.end.1.of(&now, 1);
        now.v.iter_mut().for_each(|v| *v = v.max(0.0));
        let mut out = self.end.2.of(&now).v;
        out.iter_mut().for_each(|v| *v = v.max(0.0));
        out
    }

    /// How near each place of a picture is (more is nearer; no unit), at the
    /// size the network looks at: its shorter side `short` pixels long.
    pub fn near(&self, p: &Pic, short: usize) -> crate::field::Field {
        let [w, h] = fitted(p.w, p.h, short);
        let q = crate::canvas::resized(p, [0.0, 0.0, p.w as f64, p.h as f64], w, h);
        let usual = [(0.485, 0.229), (0.456, 0.224), (0.406, 0.225)];
        let mut x = Vec::with_capacity(3 * w * h);
        for (k, (mean, spread)) in usual.into_iter().enumerate() {
            // What is see-through is looked at on white.
            x.extend(q.px.iter().map(|c| {
                let a = f32::from(c[3]) / 255.0;
                ((f32::from(c[k]) / 255.0 * a + 1.0 - a) - mean) / spread
            }));
        }
        crate::field::Field { w, h, v: self.look(&x, w, h) }
    }
}

/// The size a picture is looked at: whole patches, its sides in proportion,
/// its shorter side `short` pixels long, or less when there would be more
/// patches than can be reckoned in good time.
pub fn fitted(w: usize, h: usize, short: usize) -> [usize; 2] {
    const MOST: f64 = 7_000.0;
    let [w, h] = [w.max(1) as f64, h.max(1) as f64];
    let side = short as f64 / PATCH as f64;
    let k = side / w.min(h);
    // The time grows with their square: a strip is looked at less closely.
    let most = (4.0 * side * side).min(MOST);
    let k = k * (most / (w * h * k * k)).sqrt().min(1.0);
    [w, h].map(|v| ((v * k).round() as usize).max(1) * PATCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dice(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        *seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    #[test]
    fn the_small_sums_are_right() {
        for i in -400..400 {
            let x = i as f32 * 0.05;
            let want = f64::from(x).exp();
            assert!((f64::from(e(x)) / want - 1.0).abs() < 4e-7, "e to the power of {x}: {}", e(x));
        }
        // Values of x · Φ(x), from a table of the bell curve.
        for (x, want) in [
            (0.0, 0.0),
            (0.5, 0.345_731_23),
            (1.0, 0.841_344_8),
            (-1.0, -0.158_655_25),
            (3.0, 2.995_950_3),
            (-3.0, -0.004_049_693),
        ] {
            assert!((gelu(x) - want).abs() < 1e-6, "{x}: {}", gelu(x));
        }
        let mut row = [1.0, 2.0, 3.0];
        shares(&mut row, 1.0);
        let want = [0.090_030_57, 0.244_728_47, 0.665_240_96];
        assert!(row.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{row:?}");
        let mut seed = 5;
        let mut long: Vec<f32> = (0..1369).map(|_| dice(&mut seed) * 40.0).collect();
        shares(&mut long, 0.5);
        assert!((long.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn tables_are_multiplied_as_on_paper() {
        let mut seed = 9;
        let mut some = |n: usize| (0..n).map(|_| dice(&mut seed)).collect::<Vec<f32>>();
        let (a, b) = (some(7 * 5), some(5 * 9));
        // The second one lies turned in memory; the rows of the answer have
        // two places between them.
        let turned: Vec<f32> = (0..45).map(|i| b[i % 5 * 9 + i / 5]).collect();
        let mut out = vec![7.0; 7 * 11];
        product(Table::new(&a, 7, 5), Table::new(&turned, 9, 5).turned(), &mut out, 11);
        for r in 0..7 {
            for c in 0..9 {
                let want: f32 = (0..5).map(|k| a[r * 5 + k] * b[k * 9 + c]).sum();
                assert!((out[r * 11 + c] - want).abs() < 1e-5);
            }
            assert_eq!(out[r * 11 + 9..(r + 1) * 11], [7.0; 2], "what lies between is left alone");
        }
    }

    #[test]
    fn short_numbers_come_back() {
        for b in (0..=u16::MAX).filter(|b| b >> 10 & 31 != 31) {
            assert_eq!(half(halved(b)), b, "{}", halved(b));
        }
        let mut seed = 3;
        for _ in 0..5000 {
            let v = dice(&mut seed) * 60.0;
            assert!((halved(half(v)) - v).abs() <= v.abs() / 2048.0 + 1e-7, "{v}");
        }
        assert_eq!(halved(half(1e9)), 65504.0, "what is too large stays as large as it can be");
        // Five bits each: 0 to 31 stand for -16 to 15 times their scale.
        let mut group = half(0.25).to_le_bytes().to_vec();
        let mut bits = 0u64;
        for i in 0..8u64 {
            bits |= (i * 4 + 1) << (5 * i);
        }
        (0..4).for_each(|_| group.extend(&bits.to_le_bytes()[..5]));
        assert_eq!(group.len(), PACKED);
        let v = unpacked(&group);
        let want: Vec<f32> = (0..GROUP).map(|i| ((i % 8 * 4 + 1) as f32 - 16.0) * 0.25).collect();
        assert_eq!(v, want);
    }

    #[test]
    fn a_broken_file_is_named_as_such() {
        let file = |table: &str, more: usize| {
            let mut out = (table.len() as u64).to_le_bytes().to_vec();
            out.extend(table.as_bytes());
            out.resize(out.len() + more, 0);
            out
        };
        for bytes in [vec![], vec![255; 40], file("[1]", 0), file("{", 0)] {
            assert_eq!(Weights::of(bytes).map(|_| ()).unwrap_err().code, "bad_model");
        }
        let table = r#"{"a":{"dtype":"F32","shape":[2,3],"data_offsets":[0,24]}}"#;
        let w = Weights::of(file(table, 24)).unwrap();
        assert_eq!(w.get("a", &[2, 3]).unwrap(), [0.0; 6]);
        assert_eq!(w.get("a", &[3, 2]).unwrap_err().code, "bad_model");
        assert_eq!(w.get("b", &[2, 3]).unwrap_err().code, "bad_model");
        assert_eq!(Net::of(&w).map(|_| ()).unwrap_err().code, "bad_model");
        // Cut off in the middle.
        let w = Weights::of(file(table, 9)).unwrap();
        assert_eq!(w.get("a", &[2, 3]).unwrap_err().code, "bad_model");
    }

    #[test]
    fn a_picture_is_looked_at_in_whole_patches() {
        assert_eq!(fitted(1664, 928, USUAL), [924, 518]);
        assert_eq!(fitted(168, 126, 126), [168, 126]);
        assert_eq!(fitted(100, 2000, 518)[0] % PATCH, 0);
        let [w, h] = fitted(16_000, 200, 770);
        assert!(w * h / PATCH / PATCH <= 7_400, "{w} by {h}");
        let [w, h] = fitted(641, 13, 378);
        assert!(w * h / PATCH / PATCH <= 3_300, "{w} by {h}");
    }

    /// The original network (Depth Anything V2 Small, in Python) looked at
    /// this same drawing. With all of its numbers ours says the same to
    /// 0.00003; packed to a sixth of the size it may be a little off.
    #[test]
    fn it_sees_what_the_original_sees() {
        let (w, h) = (168usize, 126usize);
        let mut p = Pic::new(w, h);
        for (i, c) in p.px.iter_mut().enumerate() {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            *c = if y < 50 {
                [150 + y as u8, 170 + (y / 2) as u8, 210, 255]
            } else {
                let d = y - 49;
                let even = ((x - 84) * 40).div_euclid(d) + 2000 / d;
                let v = if even.rem_euclid(2) == 0 { 90 } else { 130 };
                [v, v - 10, v - 25, 255]
            };
            if (60..100).contains(&x) && (40..90).contains(&y) {
                *c = [180, 60, 50, 255];
            }
            if (100..112).contains(&x) && (44..86).contains(&y) {
                *c = [120, 40, 35, 255];
            }
        }
        let f = Net::own().unwrap().near(&p, 126);
        assert_eq!([f.w, f.h], [w, h]);
        let across = [15, 50, 80, 105, 130, 155];
        for (y, want) in [
            (10, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            (45, [0.0, 0.0, 1.851, 1.728, 0.0, 0.0]),
            (65, [1.679, 1.683, 1.905, 1.851, 1.702, 1.625]),
            (85, [1.927, 1.907, 1.966, 1.926, 1.889, 1.846]),
            (105, [2.464, 2.443, 2.423, 2.404, 2.382, 2.351]),
            (120, [2.869, 2.858, 2.833, 2.807, 2.776, 2.737]),
        ] {
            let got = across.map(|x| f.v[y * w + x]);
            let off =
                got.iter().zip(want).map(|(a, b): (&f32, f32)| (a - b).abs()).fold(0.0, f32::max);
            assert!(off < 0.2, "row {y}: {got:?} for {want:?}");
        }
    }
}
