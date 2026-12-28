//! Samples in little room, without losing one of them.
//!
//! A sample is mostly close to where the ones before it point to. Only how
//! far from there it is gets written, and small numbers take few bits. What
//! both sides have in common is written once. Together that is a third of
//! what floats take, and a second of sound is there again in half a
//! thousandth.
//!
//! Samples are whole numbers of 16 bits. Sources that have 24 keep them.

use crate::sound::Stereo;

/// So many samples are packed together. To hear one, all of them are read.
pub const BLOCK: usize = 4_096;
/// So many of them share how many bits the small part of a number takes.
const PART: usize = 256;
/// Said in place of that number: they are all nothing.
const NOTHING: u32 = 31;
/// More zeros than this in front of a number: it is written as it is.
const FAR: u32 = 20;
/// What the first samples of a block take.
const FIRST: u32 = 28;
/// No sample is larger, whatever a source says.
const MOST: f32 = 8_388_608.0;

/// How the two sides are said: each by itself, or one of them by how much
/// more there is on the left.
#[derive(Clone, Copy)]
enum Sides {
    Both = 0,
    /// Their middle and what the left one has more.
    Middle = 1,
    Left = 2,
    Right = 3,
}

struct Bits<'a> {
    out: &'a mut Vec<u8>,
    held: u64,
    n: u32,
}

impl Bits<'_> {
    /// The last `n` bits of `v`, 32 at most.
    #[inline(always)]
    fn put(&mut self, v: u32, n: u32) {
        self.held = self.held << n | u64::from(v) & ((1 << n) - 1);
        self.n += n;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.held >> self.n) as u8);
        }
    }

    #[inline(always)]
    fn number(&mut self, v: i32, small: u32) {
        let v = ((v << 1) ^ (v >> 31)) as u32;
        let zeros = v >> small;
        if zeros < FAR {
            self.put(1, zeros + 1);
            self.put(v, small);
        } else {
            self.put(0, FAR);
            self.put(v, 32);
        }
    }
}

/// Packs samples, a block at most. `sides` is one when both are the same.
pub fn pack(some: &[Stereo], sides: usize, out: &mut Vec<u8>) {
    let (fine, less) = kind(some);
    let scale = scale(fine, less);
    let whole = |k: usize| -> Vec<i32> {
        some.iter().map(|s| (s[k] * scale).round().clamp(-MOST, MOST) as i32).collect()
    };
    let mut bits = Bits { out, held: 0, n: 0 };
    bits.put(u32::from(fine), 1);
    bits.put(less, 4);
    if sides == 1 {
        let one = whole(0);
        side(&one, straight(&one).0, &mut bits);
    } else {
        let (left, right) = (whole(0), whole(1));
        let both = || left.iter().zip(&right);
        let middle: Vec<i32> = both().map(|(l, r)| (l + r) >> 1).collect();
        let more: Vec<i32> = both().map(|(l, r)| l - r).collect();
        let all = [&left, &right, &middle, &more].map(|s| (s, straight(s)));
        let ways =
            [(Sides::Both, 0, 1), (Sides::Middle, 2, 3), (Sides::Left, 0, 3), (Sides::Right, 3, 1)];
        let cost = |w: &(Sides, usize, usize)| all[w.1].1.1 + all[w.2].1.1;
        let best = ways.iter().min_by(|a, b| cost(a).total_cmp(&cost(b)));
        let (how, a, b) = *best.unwrap_or(&ways[0]);
        bits.put(how as u32, 2);
        for i in [a, b] {
            side(all[i].0, all[i].1.0, &mut bits);
        }
    }
    bits.put(0, 7);
}

/// Whether 24 bits are needed, and how often the loudest one has to be halved
/// until it fits: some sources go beyond the most there should be.
fn kind(some: &[Stereo]) -> (bool, u32) {
    let all = || some.iter().flatten();
    let most = all().fold(0.0f32, |m, v| m.max(v.abs()));
    let less = (0..15).find(|n| most <= (1 << n) as f32).unwrap_or(15);
    let whole = |scale: f32| all().all(|v| (v * scale).fract() == 0.0);
    // Written with 16 bits, or packed with loss: nobody hears more of it.
    let fine = less == 0 && !whole(32_768.0) && whole(8_388_608.0);
    (fine, less)
}

fn scale(fine: bool, less: u32) -> f32 {
    if fine { 8_388_608.0 } else { 32_768.0 / (1u32 << less) as f32 }
}

/// How many samples before one say best where it will be, and about how many
/// bits all of it takes then.
fn straight(all: &[i32]) -> (usize, f32) {
    let mut far = [0u64; 5];
    let mut last = [0i32; 4];
    for (i, v) in all.iter().enumerate() {
        // How far it is off, how far that is off, and so on.
        let mut d = *v;
        for (k, last) in last.iter_mut().enumerate() {
            if i >= 4 {
                far[k] += u64::from(d.unsigned_abs());
            }
            (d, *last) = (d.wrapping_sub(*last), d);
        }
        if i >= 4 {
            far[4] += u64::from(d.unsigned_abs());
        }
    }
    let best = (0..5).min_by_key(|k| far[*k]).unwrap_or(0).min(all.len());
    let mean = far[best] as f32 / all.len().max(1) as f32;
    (best, all.len() as f32 * (mean * 2.0 + 1.0).log2())
}

fn side(all: &[i32], order: usize, bits: &mut Bits) {
    bits.put(order as u32, 3);
    all[..order].iter().for_each(|v| bits.put(*v as u32, FIRST));
    let mut off = [0i32; PART];
    let mut from = order;
    while from < all.len() {
        // The first part is shorter by those that stand before it.
        let to = (from / PART * PART + PART).min(all.len());
        let off = &mut off[..to - from];
        for (off, i) in off.iter_mut().zip(from..) {
            *off = all[i] - ahead(order, |n| all[i - n]);
        }
        let small = smallest(off);
        bits.put(small, 5);
        if small != NOTHING {
            off.iter().for_each(|v| bits.number(*v, small));
        }
        from = to;
    }
}

/// Where the samples before one point to; `at` gives the one so many before.
#[inline(always)]
fn ahead(order: usize, at: impl Fn(usize) -> i32) -> i32 {
    let times = |n: i32, v: i32| v.wrapping_mul(n);
    match order {
        0 => 0,
        1 => at(1),
        2 => times(2, at(1)).wrapping_sub(at(2)),
        3 => times(3, at(1).wrapping_sub(at(2))).wrapping_add(at(3)),
        _ => times(4, at(1).wrapping_add(at(3))).wrapping_sub(times(6, at(2))).wrapping_sub(at(4)),
    }
}

/// How many bits the small part of these numbers takes at best.
fn smallest(all: &[i32]) -> u32 {
    let of = |v: &i32| ((v << 1) ^ (v >> 31)) as u32;
    let sum: u64 = all.iter().map(|v| u64::from(of(v))).sum();
    if sum == 0 {
        return NOTHING;
    }
    let near = (sum / all.len() as u64).max(1).ilog2();
    let long = |small: u32| -> u64 {
        let one = |v: &i32| {
            let zeros = of(v) >> small;
            u64::from(if zeros < FAR { zeros + 1 + small } else { FAR + 32 })
        };
        all.iter().map(one).sum()
    };
    (near.saturating_sub(1)..=(near + 1).min(26)).min_by_key(|s| long(*s)).unwrap_or(near)
}

struct Read<'a> {
    /// With eight more bytes behind it.
    all: &'a [u8],
    at: usize,
}

impl Read<'_> {
    /// The next bits, 57 of them at least, from the top on.
    #[inline(always)]
    fn next(&self) -> u64 {
        let from = (self.at / 8).min(self.all.len() - 8);
        let eight = self.all[from..].first_chunk().copied().unwrap_or([0; 8]);
        u64::from_be_bytes(eight) << (self.at % 8)
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> u32 {
        let v = self.next() >> 1 >> (63 - n);
        self.at += n as usize;
        v as u32
    }

    #[inline(always)]
    fn number(&mut self, small: u32) -> i32 {
        let next = self.next();
        let zeros = next.leading_zeros();
        let v = if zeros < FAR {
            self.at += (zeros + 1 + small) as usize;
            let rest = next << (zeros + 1);
            zeros << small | (rest >> 1 >> (63 - small)) as u32
        } else {
            self.at += (FAR + 32) as usize;
            (next << FAR >> 32) as u32
        };
        (v >> 1) as i32 ^ -((v & 1) as i32)
    }
}

/// The other way round: so many samples. None when that is not what [`pack`]
/// wrote. `b` gets a little longer.
pub fn unpack(b: &mut Vec<u8>, sides: usize, count: usize) -> Option<Vec<Stereo>> {
    let end = b.len() * 8;
    b.extend([0; 8]);
    let mut bits = Read { all: b, at: 0 };
    let (fine, less) = (bits.take(1) == 1, bits.take(4));
    let back = 1.0 / scale(fine, less);
    let how = if sides == 1 { 0 } else { bits.take(2) };
    let mut one = || heard(&mut bits, count, end);
    let first = one()?;
    if sides == 1 {
        return Some(first.into_iter().map(|v| [v as f32 * back; 2]).collect());
    }
    let second = one()?;
    let both = first.into_iter().zip(second);
    let out = |l: i32, r: i32| [l as f32 * back, r as f32 * back];
    Some(match how {
        0 => both.map(|(l, r)| out(l, r)).collect(),
        1 => both
            .map(|(m, d)| {
                // What was lost by halving is in the difference.
                let sum = m.wrapping_mul(2) | (d & 1);
                out(sum.wrapping_add(d) >> 1, sum.wrapping_sub(d) >> 1)
            })
            .collect(),
        2 => both.map(|(l, d)| out(l, l.wrapping_sub(d))).collect(),
        _ => both.map(|(d, r)| out(r.wrapping_add(d), r)).collect(),
    })
}

fn heard(bits: &mut Read, count: usize, end: usize) -> Option<Vec<i32>> {
    let order = bits.take(3) as usize;
    if order > 4 || order > count {
        return None;
    }
    let mut all = Vec::with_capacity(count);
    for _ in 0..order {
        let v = bits.take(FIRST);
        all.push((v << (32 - FIRST)) as i32 >> (32 - FIRST));
    }
    while all.len() < count {
        let n = (all.len() / PART * PART + PART).min(count) - all.len();
        let small = bits.take(5);
        // Each order by itself: that is quicker than asking every time.
        match (small, order) {
            (27..NOTHING, _) => return None,
            (_, 0) => go(bits, &mut all, n, small, |_, v| v),
            (_, 1) => go(bits, &mut all, n, small, |all, v| v.wrapping_add(ahead(1, all))),
            (_, 2) => go(bits, &mut all, n, small, |all, v| v.wrapping_add(ahead(2, all))),
            (_, 3) => go(bits, &mut all, n, small, |all, v| v.wrapping_add(ahead(3, all))),
            _ => go(bits, &mut all, n, small, |all, v| v.wrapping_add(ahead(4, all))),
        }
        if bits.at > end {
            return None;
        }
    }
    Some(all)
}

#[inline(always)]
fn go(
    bits: &mut Read,
    all: &mut Vec<i32>,
    n: usize,
    small: u32,
    with: impl Fn(&dyn Fn(usize) -> i32, i32) -> i32,
) {
    for _ in 0..n {
        let off = if small == NOTHING { 0 } else { bits.number(small) };
        let i = all.len();
        let v = with(&|n| all[i - n], off);
        all.push(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any numbers, the same every time.
    fn roll() -> impl FnMut() -> f32 {
        let mut x = 7u64;
        move || {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        }
    }

    fn there_and_back(some: &[Stereo], sides: usize) -> (usize, Vec<Stereo>) {
        let mut b = Vec::new();
        pack(some, sides, &mut b);
        (b.len(), unpack(&mut b, sides, some.len()).unwrap())
    }

    /// Something like music: a few tones, some noise, more on one side.
    fn tune(n: usize, noise: f32) -> Vec<Stereo> {
        let mut roll = roll();
        (0..n)
            .map(|i| {
                let t = i as f32 / 48_000.0;
                let tone = |f: f32| (t * f * std::f32::consts::TAU).sin();
                let both = tone(220.0) * 0.3 + tone(554.4) * 0.15 + tone(1_318.5) * 0.05;
                [both + roll() * noise, both * 0.8 + tone(3_300.0) * 0.02 + roll() * noise]
            })
            .collect()
    }

    #[test]
    fn whole_numbers_come_back_as_they_were() {
        let mut roll = roll();
        for (bits, noise) in [(32_768.0, 0.02), (32_768.0, 0.0), (8_388_608.0f32, 0.01)] {
            for n in [1, 2, 3, 5, 255, 256, 257, 1_000, BLOCK] {
                let whole = |v: f32| (v * bits).round() / bits;
                let some: Vec<Stereo> = tune(n, noise).iter().map(|s| s.map(whole)).collect();
                assert!(there_and_back(&some, 2).1 == some, "{n} at {bits}");
                let one: Vec<Stereo> = some.iter().map(|s| [s[0]; 2]).collect();
                assert!(there_and_back(&one, 1).1 == one, "{n} at {bits}, one side");
                // Both the same: the second costs next to nothing.
                let (long, back) = there_and_back(&one, 2);
                assert!(back == one && long <= there_and_back(&one, 1).0 + 24, "{n} at {bits}");
            }
        }
        // The loudest there is, and anything at all.
        let some: Vec<Stereo> =
            (0..BLOCK).map(|i| [if i % 2 == 0 { -1.0 } else { 1.0 }; 2]).collect();
        assert!(there_and_back(&some, 2).1 == some);
        let whole = |v: f32| (v * 32_768.0).round() / 32_768.0;
        let any: Vec<Stereo> = (0..BLOCK).map(|_| [whole(roll()), whole(roll())]).collect();
        let (long, back) = there_and_back(&any, 2);
        assert!(back == any && long < BLOCK * 4 * 21 / 20, "{long}: noise takes what it takes");
    }

    #[test]
    fn it_takes_little_room() {
        let (long, back) = there_and_back(&vec![[0.0; 2]; BLOCK], 2);
        assert!(long < 32 && back == vec![[0.0; 2]; BLOCK], "silence takes {long}");
        // As floats 32 kB. What is heard differs by less than a 16th bit.
        let some = tune(BLOCK, 0.002);
        let (long, back) = there_and_back(&some, 2);
        assert!(long < 9_500, "{long}");
        let far = some.iter().zip(&back).flat_map(|(a, b)| [a[0] - b[0], a[1] - b[1]]);
        assert!(far.fold(0.0f32, |m, d| m.max(d.abs())) <= 0.5 / 32_768.0 + 1e-7);
    }

    #[test]
    fn what_is_too_loud_stays_what_it_is() {
        let some: Vec<Stereo> = tune(900, 0.01).iter().map(|s| s.map(|v| v * 7.0)).collect();
        let (_, back) = there_and_back(&some, 2);
        for (a, b) in some.iter().flatten().zip(back.iter().flatten()) {
            assert!((a - b).abs() < 1.0 / 4_096.0, "{a} {b}");
        }
        // No number at all, and one that is not to be had: it goes on.
        there_and_back(&[[f32::NAN, f32::INFINITY], [f32::MIN, 0.1], [0.0; 2]], 2);
    }

    #[test]
    fn damaged_ones_are_said_or_sound_wrong() {
        let mut b = Vec::new();
        pack(&tune(1_500, 0.1), 2, &mut b);
        let mut roll = roll();
        let mut any = |n: usize| ((roll() + 1.0) / 2.0 * n as f32) as usize % n;
        for i in 0..2_000 {
            let mut b = b.clone();
            if i % 2 == 0 {
                b.truncate(any(b.len()));
                assert!(unpack(&mut b, 2, 1_500).is_none());
            } else {
                (0..9).for_each(|_| b[any(1_500)] = any(256) as u8);
                let _ = unpack(&mut b, 2, 1_500);
            }
        }
        assert!(unpack(&mut Vec::new(), 2, 5).is_none());
    }

    #[test]
    #[ignore = "a measurement"]
    fn how_long() {
        use std::time::Instant;
        let all = tune(BLOCK * 200, 0.01);
        let t = Instant::now();
        let packed: Vec<Vec<u8>> = all
            .chunks(BLOCK)
            .map(|some| {
                let mut b = Vec::new();
                pack(some, 2, &mut b);
                b
            })
            .collect();
        let seconds = all.len() as f64 / 48_000.0;
        let long: usize = packed.iter().map(Vec::len).sum();
        println!("measured packing a second: {:.3} ms", t.elapsed().as_secs_f64() * 1e3 / seconds);
        println!("measured {:.0} kB a second", long as f64 / seconds / 1e3);
        let t = Instant::now();
        for b in packed {
            assert_eq!(unpack(&mut { b }, 2, BLOCK).unwrap().len(), BLOCK);
        }
        println!("measured reading a second: {:.3} ms", t.elapsed().as_secs_f64() * 1e3 / seconds);
    }
}
