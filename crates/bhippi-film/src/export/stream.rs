//! What encoders give, made ready for an MP4 file: H.264 and HEVC as units
//! with their length in front, AV1 without its marks between pictures, and
//! the few facts about the whole stream that players read first.
//!
//! Those facts are put right on the way: which part of a picture is seen
//! (encoders want more than a small film has), that the colours are BT.709 in
//! the usual range (Windows' own encoder does not say so), and how fast a
//! player has to be.

use serde::{Deserialize, Serialize};

/// How pictures are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

/// What has to be known before the first picture: the parameter sets in
/// their order, or AV1's sequence header.
pub type Sets = Vec<Vec<u8>>;

/// The stream as it should describe itself.
#[derive(Debug, Clone, Copy)]
pub struct Truth {
    /// The part that is seen, from the upper left corner.
    pub size: [u32; 2],
    /// Pictures a second, as a fraction.
    pub rate: [u32; 2],
    /// Bits a second.
    pub bits: u32,
}

impl Truth {
    fn per_second(&self) -> f64 {
        f64::from(self.rate[0]) / f64::from(self.rate[1].max(1))
    }
}

/// Takes one packet of an encoder apart: the facts in it, if there are any,
/// and the picture itself. None: that is no such stream.
pub fn apart(codec: Codec, packet: &[u8]) -> Option<(Sets, Vec<u8>)> {
    let (sets, picture) = parts(codec, packet)?;
    (!picture.is_empty()).then_some((sets, picture))
}

/// Only the facts, from an encoder that says them by themselves.
pub fn facts(codec: Codec, said: &[u8]) -> Sets {
    parts(codec, said).map_or_else(Sets::new, |(sets, _)| sets)
}

fn parts(codec: Codec, packet: &[u8]) -> Option<(Sets, Vec<u8>)> {
    let mut sets = Sets::new();
    let mut picture = Vec::with_capacity(packet.len() + 16);
    if codec == Codec::Av1 {
        for one in Obus(packet) {
            let (kind, whole) = one?;
            match kind {
                SEQUENCE => sets.push(whole),
                BETWEEN | PADDING => {}
                _ => picture.extend(whole),
            }
        }
        return Some((sets, picture));
    }
    for unit in units(packet) {
        match (codec, kind(codec, unit)) {
            (Codec::H264, 7 | 8) | (Codec::Hevc, 32..=34) => sets.push(unit.to_vec()),
            // Marks between pictures, ends, filling, and notes of the encoder
            // about itself: nobody needs them.
            (Codec::H264, 6 | 9..=12) | (Codec::Hevc, 35..=40) => {}
            _ => {
                picture.extend(u32::try_from(unit.len()).ok()?.to_be_bytes());
                picture.extend(unit);
            }
        }
    }
    Some((sets, picture))
}

fn kind(codec: Codec, unit: &[u8]) -> u8 {
    let first = unit.first().copied().unwrap_or(0);
    if codec == Codec::H264 { first & 31 } else { first >> 1 & 63 }
}

/// Whether playing can begin here: nothing before it is needed.
pub fn is_full(codec: Codec, picture: &[u8]) -> bool {
    if codec == Codec::Av1 {
        return true; // The encoder's word is taken for it.
    }
    let mut rest = picture;
    while let Some((n, after)) = rest.split_first_chunk::<4>() {
        let Some(unit) = after.get(..u32::from_be_bytes(*n) as usize) else { return false };
        match (codec, kind(codec, unit)) {
            (Codec::H264, 5) | (Codec::Hevc, 19 | 20) => return true,
            (Codec::H264, 1) | (Codec::Hevc, 0..=18 | 21) => return false,
            _ => rest = &after[unit.len()..],
        }
    }
    false
}

/// The units between start codes.
fn units(all: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = after_code(all);
    std::iter::from_fn(move || {
        let all = rest?;
        rest = after_code(all);
        let next = rest.map_or(all.len(), |r| all.len() - r.len() - 3);
        // A unit never ends with zeros: they belong to the next start code.
        let end = all[..next].iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
        Some(&all[..end])
    })
    .filter(|u| !u.is_empty())
}

/// What follows the next start code.
fn after_code(all: &[u8]) -> Option<&[u8]> {
    let mut i = 0;
    while let Some(three) = all.get(i..i + 3) {
        match three {
            [0, 0, 1] => return Some(&all[i + 3..]),
            // No start code can lie over a larger number.
            [_, _, 2..=255] => i += 3,
            _ => i += 1,
        }
    }
    None
}

const SEQUENCE: u8 = 1;
const BETWEEN: u8 = 2;
const PADDING: u8 = 15;

/// The parts of an AV1 stream, each with its size in it.
struct Obus<'a>(&'a [u8]);

impl Iterator for Obus<'_> {
    type Item = Option<(u8, Vec<u8>)>;

    fn next(&mut self) -> Option<Self::Item> {
        let head = *self.0.first()?;
        let mut one = || {
            let (more, sized) = (head & 4 != 0, head & 2 != 0);
            let from = 1 + usize::from(more);
            let (n, from) = if sized {
                let (n, bytes) = leb(self.0.get(from..)?)?;
                (n, from + bytes)
            } else {
                (self.0.len().checked_sub(from)?, from)
            };
            let body = self.0.get(from..from.checked_add(n)?)?;
            let mut whole = vec![head | 2];
            whole.extend(more.then(|| self.0[1]));
            let mut left = n;
            loop {
                let last = left < 128;
                whole.push((left & 127) as u8 | if last { 0 } else { 128 });
                left >>= 7;
                if last {
                    break;
                }
            }
            whole.extend(body);
            self.0 = &self.0[from + n..];
            Some((head >> 3 & 15, whole))
        };
        let found = one();
        if found.is_none() {
            self.0 = &[];
        }
        Some(found)
    }
}

/// A number of any length, and how many bytes it took.
fn leb(all: &[u8]) -> Option<(usize, usize)> {
    let mut n = 0;
    for (i, b) in all.iter().take(5).enumerate() {
        n |= usize::from(b & 127) << (i * 7);
        if b & 128 == 0 {
            return Some((n, i + 1));
        }
    }
    None
}

/// The sets with everything in them put right. None: they say something
/// nobody expects.
pub fn right(codec: Codec, sets: &Sets, truth: &Truth) -> Option<Sets> {
    let one = |unit: &Vec<u8>| match (codec, kind(codec, unit)) {
        (Codec::H264, 7) => h264(unit, truth),
        (Codec::Hevc, 32) => level(unit, 17, truth),
        (Codec::Hevc, 33) => hevc(unit, truth),
        _ => Some(unit.clone()),
    };
    sets.iter().map(one).collect()
}

/// H.264: what is seen, the colours, the level, how fast it goes.
fn h264(unit: &[u8], truth: &Truth) -> Option<Vec<u8>> {
    let plain = without_guards(unit);
    let mut b = Bits::new(&plain);
    b.copy(8)?;
    let profile = b.copy(8)?;
    b.copy(8)?;
    let level = b.read(8)?;
    b.write(level.max(h264_level(truth)), 8);
    b.copy_number()?;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        let colours = b.copy_number()?;
        // Four kinds of colours; only one is ever asked for.
        if colours != 1 {
            return None;
        }
        b.copy_number()?;
        b.copy_number()?;
        b.copy(1)?;
        if b.copy(1)? == 1 {
            return None; // Lists of its own: no encoder used here has them.
        }
    }
    b.copy_number()?;
    match b.copy_number()? {
        0 => {
            b.copy_number()?;
        }
        1 => {
            b.copy(1)?;
            b.copy_number()?;
            b.copy_number()?;
            for _ in 0..b.copy_number()?.min(255) {
                b.copy_number()?;
            }
        }
        _ => {}
    }
    b.copy_number()?;
    b.copy(1)?;
    let wide = (b.copy_number()? + 1) * 16;
    let high = b.copy_number()? + 1;
    let whole = b.copy(1)?;
    if whole == 0 {
        b.copy(1)?;
    }
    let high = high * 16 * (2 - whole);
    b.copy(1)?;
    skip_window(&mut b)?;
    window(&mut b, [wide, high], truth.size)?;
    if b.read(1)? == 0 {
        b.write(1, 1);
        b.write(1, 1); // Pixels are square.
        b.write(1, 8);
        b.write(0, 1);
        colours(&mut b);
        b.write(0, 6); // Nothing else: places of colours, times, restrictions.
    } else {
        b.write(1, 1);
        if b.copy(1)? == 1 && b.copy(8)? == 255 {
            b.copy(32)?;
        }
        if b.copy(1)? == 1 {
            b.copy(1)?;
        }
        if b.read(1)? == 1 {
            b.read(4)?;
            if b.read(1)? == 1 {
                b.read(24)?;
            }
        }
        colours(&mut b);
        if b.copy(1)? == 1 {
            b.copy_number()?;
            b.copy_number()?;
        }
        if b.copy(1)? == 1 {
            b.read(65)?;
            // Counted in halves of a picture.
            b.write(truth.rate[1], 32);
            b.write(truth.rate[0] * 2, 32);
            b.write(1, 1);
        }
        b.copy_rest()?;
    }
    Some(with_guards(&b.end()))
}

/// The colours are BT.709, 16 is black and 235 white.
fn colours(b: &mut Bits) {
    b.write(1, 1);
    b.write(5, 3);
    b.write(0, 1);
    b.write(1, 1);
    for _ in 0..3 {
        b.write(1, 8);
    }
}

fn skip_window(b: &mut Bits) -> Option<()> {
    if b.read(1)? == 1 {
        for _ in 0..4 {
            b.read_number()?;
        }
    }
    Some(())
}

/// The part that is seen. It counts in twos.
fn window(b: &mut Bits, whole: [u32; 2], seen: [u32; 2]) -> Option<()> {
    let [x, y] = [0, 1].map(|i| whole[i].checked_sub(seen[i]).map(|n| n / 2));
    let (x, y) = (x?, y?);
    let some = x + y > 0;
    b.write(some.into(), 1);
    if some {
        for n in [0, x, 0, y] {
            b.write_number(n);
        }
    }
    Some(())
}

/// HEVC: what is seen and the level. Chips say the colours by themselves.
fn hevc(unit: &[u8], truth: &Truth) -> Option<Vec<u8>> {
    let unit = level(unit, 14, truth)?;
    let plain = without_guards(&unit);
    let mut b = Bits::new(&plain);
    b.copy(16 + 4)?;
    if b.copy(3)? != 0 {
        return None; // Layers in time: not asked for.
    }
    b.copy(1)?;
    for _ in 0..3 {
        b.copy(32)?;
    }
    b.copy_number()?;
    if b.copy_number()? != 1 {
        return None;
    }
    let whole = [b.copy_number()?, b.copy_number()?];
    skip_window(&mut b)?;
    window(&mut b, whole, truth.size)?;
    b.copy_rest()?;
    Some(with_guards(&b.end()))
}

/// HEVC's level is a byte at the same place always.
fn level(unit: &[u8], at: usize, truth: &Truth) -> Option<Vec<u8>> {
    let mut plain = without_guards(unit);
    let level = plain.get_mut(at)?;
    *level = (*level).max(hevc_level(truth) as u8);
    Some(with_guards(&plain))
}

/// The least level that may hold so many blocks, blocks a second and bits.
fn h264_level(t: &Truth) -> u32 {
    const LEVELS: [(u32, u32, f64, f64); 13] = [
        (30, 1_620, 40_500.0, 12.5e6),
        (31, 3_600, 108_000.0, 17.5e6),
        (32, 5_120, 216_000.0, 25e6),
        (40, 8_192, 245_760.0, 25e6),
        (41, 8_192, 245_760.0, 62.5e6),
        (42, 8_704, 522_240.0, 62.5e6),
        (50, 22_080, 589_824.0, 168.75e6),
        (51, 36_864, 983_040.0, 300e6),
        (52, 36_864, 2_073_600.0, 300e6),
        (60, 139_264, 4_177_920.0, 300e6),
        (61, 139_264, 8_355_840.0, 600e6),
        (62, 139_264, 16_711_680.0, 1e9),
        (62, u32::MAX, f64::MAX, f64::MAX),
    ];
    let blocks = t.size.map(|n| n.div_ceil(16)).iter().product::<u32>();
    let fits = |l: &&(u32, u32, f64, f64)| {
        let fast = f64::from(blocks) * t.per_second();
        blocks <= l.1 && fast <= l.2 && f64::from(t.bits) <= l.3
    };
    LEVELS.iter().find(fits).map_or(62, |l| l.0)
}

fn hevc_level(t: &Truth) -> u32 {
    const LEVELS: [(u32, u32, f64, f64); 11] = [
        (90, 552_960, 16_588_800.0, 6e6),
        (93, 983_040, 33_177_600.0, 10e6),
        (120, 2_228_224, 66_846_720.0, 12e6),
        (123, 2_228_224, 133_693_440.0, 20e6),
        (150, 8_912_896, 267_386_880.0, 25e6),
        (153, 8_912_896, 534_773_760.0, 40e6),
        (156, 8_912_896, 1_069_547_520.0, 60e6),
        (180, 35_651_584, 1_069_547_520.0, 60e6),
        (183, 35_651_584, 2_139_095_040.0, 120e6),
        (186, 35_651_584, 4_278_190_080.0, 240e6),
        (186, u32::MAX, f64::MAX, f64::MAX),
    ];
    let pixels = t.size.iter().product::<u32>();
    let fits = |l: &&(u32, u32, f64, f64)| {
        let fast = f64::from(pixels) * t.per_second();
        pixels <= l.1 && fast <= l.2 && f64::from(t.bits) <= l.3
    };
    LEVELS.iter().find(fits).map_or(186, |l| l.0)
}

/// How a file describes the stream: the name of the box and what is in it.
pub fn described(codec: Codec, sets: &Sets) -> Option<([u8; 4], Vec<u8>)> {
    let of = |k: u8| sets.iter().filter(move |s| kind(codec, s) == k);
    let list = |to: &mut Vec<u8>, unit: &Vec<u8>| {
        to.extend((unit.len() as u16).to_be_bytes());
        to.extend(unit);
    };
    match codec {
        Codec::H264 => {
            let (facts, more) = (of(7).next()?, of(8).collect::<Vec<_>>());
            let mut to = vec![1, *facts.get(1)?, *facts.get(2)?, *facts.get(3)?, 0xff, 0xe1];
            list(&mut to, facts);
            to.push(more.len() as u8);
            more.iter().for_each(|m| list(&mut to, m));
            if !matches!(facts[1], 66 | 77 | 88) {
                to.extend([0xfd, 0xf8, 0xf8, 0]);
            }
            Some((*b"avcC", to))
        }
        Codec::Hevc => {
            let plain = without_guards(of(33).next()?);
            let mut to = vec![1];
            to.extend(plain.get(3..15)?);
            to.extend([0xf0, 0, 0xfc, 0xfd, 0xf8, 0xf8, 0, 0, 0x0f, 3]);
            for k in 32..=34 {
                let all: Vec<_> = of(k).collect();
                to.push(0x80 | k);
                to.extend((all.len() as u16).to_be_bytes());
                all.iter().for_each(|m| list(&mut to, m));
            }
            Some((*b"hvcC", to))
        }
        Codec::Av1 => {
            // Profile, level and tier stand at the beginning of the header.
            let whole = sets.first()?;
            let (_, bytes) = leb(whole.get(1..)?)?;
            let body = whole.get(1 + bytes..)?;
            let mut b = Bits::new(body);
            let profile = b.read(3)?;
            b.read(1)?;
            if b.read(1)? == 1 {
                return None; // The short form is for single pictures.
            }
            if b.read(1)? == 1 {
                return None; // Times in the stream: not asked for.
            }
            b.read(1)?;
            b.read(5)?;
            b.read(12)?;
            let level = b.read(5)?;
            let tier = if level > 7 { b.read(1)? } else { 0 };
            let facts = (profile << 5 | level) as u8;
            let mut to = vec![0x81, facts, (tier << 7) as u8 | 0x0c, 0];
            to.extend(whole);
            Some((*b"av1C", to))
        }
    }
}

/// In a unit, two zeros and a small number have a 3 between them, so that
/// they look like no start code.
fn without_guards(unit: &[u8]) -> Vec<u8> {
    let mut to = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for b in unit {
        if zeros >= 2 && *b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if *b == 0 { zeros + 1 } else { 0 };
        to.push(*b);
    }
    to
}

fn with_guards(plain: &[u8]) -> Vec<u8> {
    let mut to = Vec::with_capacity(plain.len() + 4);
    let mut zeros = 0;
    for b in plain {
        if zeros >= 2 && *b <= 3 {
            to.push(3);
            zeros = 0;
        }
        zeros = if *b == 0 { zeros + 1 } else { 0 };
        to.push(*b);
    }
    to
}

/// Reads bits from one place and writes them to another.
struct Bits<'a> {
    from: &'a [u8],
    at: usize,
    to: Vec<bool>,
}

impl<'a> Bits<'a> {
    fn new(from: &'a [u8]) -> Self {
        Self { from, at: 0, to: Vec::with_capacity(from.len() * 8 + 64) }
    }

    /// The last 32 of them as a number.
    fn read(&mut self, n: usize) -> Option<u32> {
        let mut v: u32 = 0;
        for _ in 0..n {
            let byte = self.from.get(self.at / 8)?;
            v = v << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Some(v)
    }

    fn write(&mut self, v: u32, n: usize) {
        self.to.extend((0..n).rev().map(|i| v >> i & 1 == 1));
    }

    fn copy(&mut self, n: usize) -> Option<u32> {
        let v = self.read(n)?;
        self.write(v, n);
        Some(v)
    }

    /// Small numbers take few bits.
    fn read_number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.read(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros | self.read(zeros)?) - 1)
    }

    fn write_number(&mut self, v: u32) {
        let n = (v + 1).ilog2() as usize;
        self.write(0, n);
        self.write(v + 1, n + 1);
    }

    fn copy_number(&mut self) -> Option<u32> {
        let v = self.read_number()?;
        self.write_number(v);
        Some(v)
    }

    /// Everything but the last one, which only marks the end.
    fn copy_rest(&mut self) -> Option<()> {
        let last = self.from.iter().rposition(|b| *b != 0)?;
        let end = last * 8 + 7 - self.from[last].trailing_zeros() as usize;
        while self.at < end {
            self.copy(1)?;
        }
        Some(())
    }

    fn end(mut self) -> Vec<u8> {
        self.to.push(true);
        self.to.resize(self.to.len().next_multiple_of(8), false);
        let byte = |b: &[bool]| b.iter().fold(0, |v, b| v << 1 | u8::from(*b));
        self.to.chunks(8).map(byte).collect()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What a chip of NVIDIA and Windows' own encoder say about 1920 × 1080
    /// at 30 a second.
    const CHIP: [&str; 2] =
        ["67640028ac2b403c0113f2e02d4040405000003e80000ea600f1c2aa", "68ee3cb0"];
    const WINDOWS: [&str; 2] =
        ["67640028ac2cac0780227e5c0440000003004000000f036822114e", "68ce3c30"];
    const HEVC: [&str; 3] = [
        "40010c01ffff216000000300900000030000030078ac09",
        "420101216000000300900000030000030078a003c0801107cb96b4a421192c301420202020800000030080\
         00000f04",
        "4401c0f7c0cc90",
    ];
    /// What the encoder libaom says about 320 × 180.
    const AV1: &str = "0a0b000000043cfeccdaf90040";

    pub fn sets(all: &[&str]) -> Sets {
        let byte = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap();
        all.iter().map(|s| s.as_bytes().chunks(2).map(byte).collect()).collect()
    }

    fn hex(all: &[u8]) -> String {
        all.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn a_stream_says_what_is_seen_and_its_colours() {
        let full = Truth { size: [1920, 1080], rate: [30, 1], bits: 6_000_000 };
        // Both as FFmpeg reads them: 1920 × 1080, BT.709, 30 a second.
        let chip = right(Codec::H264, &sets(&CHIP), &full).unwrap();
        assert_eq!(hex(&chip[0]), "67640028ac2b403c0113f2e02d40404050000003001000000303c8f1c2aa");
        assert_eq!(chip[1], sets(&CHIP)[1]);
        let windows = right(Codec::H264, &sets(&WINDOWS), &full).unwrap();
        assert_eq!(
            hex(&windows[0]),
            "67640028ac2cac0780227e5c05a808080a000003000200000300791b41108a70"
        );
        // A smaller film in it, faster, and nothing more changes after that.
        let part = Truth { size: [1916, 1062], rate: [240, 1], bits: 90_000_000 };
        for (codec, all) in
            [(Codec::H264, &CHIP[..]), (Codec::H264, &WINDOWS[..]), (Codec::Hevc, &HEVC[..])]
        {
            let once = right(codec, &sets(all), &part).unwrap();
            assert_ne!(once[0..2], sets(all)[0..2]);
            assert_eq!(right(codec, &once, &part).unwrap(), once);
            let back = right(codec, &once, &full).unwrap();
            assert_eq!(
                hex(&back[0]).len(),
                hex(&right(codec, &sets(all), &full).unwrap()[0]).len()
            );
        }
        // Larger than its stream it cannot be.
        let large = Truth { size: [1922, 1080], ..full };
        assert!(right(Codec::H264, &sets(&CHIP), &large).is_none());
    }

    #[test]
    fn a_file_is_told_what_the_stream_is() {
        let (name, facts) = described(Codec::H264, &sets(&CHIP)).unwrap();
        assert_eq!((&name, facts.len()), (b"avcC", 6 + 2 + 28 + 1 + 2 + 4 + 4));
        assert_eq!(facts[..6], [1, 100, 0, 40, 0xff, 0xe1]);
        let (name, facts) = described(Codec::Hevc, &sets(&HEVC)).unwrap();
        assert_eq!(&name, b"hvcC");
        assert_eq!(
            hex(&facts[..23]),
            "0121600000009000000000007 8f000fcfdf8f800000f03".replace(' ', "")
        );
        assert_eq!(facts.len(), 23 + 3 * 5 + 23 + 47 + 7);
        let (name, facts) = described(Codec::Av1, &sets(&[AV1])).unwrap();
        assert_eq!((&name, hex(&facts)), (b"av1C", format!("81000c00{AV1}")));
        assert!(described(Codec::H264, &vec![]).is_none());
    }

    #[test]
    fn units_are_found_between_their_marks() {
        let all = [
            &[0, 0, 0, 1, 9, 0x10][..],
            &[0, 0, 1, 0x67, 1, 0, 0, 3, 1],
            &[0, 0, 0, 1, 0x68, 7, 0],
            &[0, 0, 1, 0x65, 5, 5, 0, 0, 3, 0, 0, 0],
        ]
        .concat();
        let (sets, picture) = apart(Codec::H264, &all).unwrap();
        assert_eq!(sets, [vec![0x67, 1, 0, 0, 3, 1], vec![0x68, 7]]);
        assert_eq!(picture, [0, 0, 0, 6, 0x65, 5, 5, 0, 0, 3]);
        assert!(is_full(Codec::H264, &picture));
        assert!(!is_full(Codec::H264, &[0, 0, 0, 2, 0x41, 5]));
        assert!(!is_full(Codec::H264, &[0, 0, 0, 9, 0x65]), "it ends too early");
        assert!(apart(Codec::H264, &[1, 2, 3, 4]).is_none());
        // A mark may lie anywhere.
        for n in 0..9 {
            let mut all = vec![7; n];
            all.extend([0, 0, 1, 0x41, 9, 0, 0, 1, 0x41, 8]);
            let found: Vec<_> = units(&all).collect();
            assert_eq!(found, [&[0x41, 9][..], &[0x41, 8]], "{n}");
        }
    }

    #[test]
    fn an_av1_picture_comes_without_its_marks() {
        let all = sets(&["1200", AV1, "3203010203", "1000"]).concat();
        let (facts, picture) = apart(Codec::Av1, &all).unwrap();
        assert_eq!((hex(&facts[0]).as_str(), hex(&picture).as_str()), (AV1, "3203010203"));
        // Some leave out the size of the last part.
        let (_, picture) = apart(Codec::Av1, &sets(&["1200", "30010203"]).concat()).unwrap();
        assert_eq!(hex(&picture), "3203010203");
        assert!(apart(Codec::Av1, &[0x32, 9, 1]).is_none(), "it ends too early");
    }

    #[test]
    fn guards_are_taken_out_and_put_back() {
        let plain = [0, 0, 0, 0, 0, 1, 0, 0, 3, 5, 0, 0, 2, 0, 0, 4];
        let guarded = with_guards(&plain);
        assert_eq!(guarded, [0, 0, 3, 0, 0, 3, 0, 1, 0, 0, 3, 3, 5, 0, 0, 3, 2, 0, 0, 4]);
        assert_eq!(without_guards(&guarded), plain);
    }

    #[test]
    fn numbers_of_any_size_come_back() {
        let from = vec![0; 64];
        let mut b = Bits::new(&from);
        let all = [0, 1, 2, 3, 7, 8, 254, 255, 65_535, 1_000_000];
        all.iter().for_each(|n| b.write_number(*n));
        let written = b.end();
        let mut b = Bits::new(&written);
        assert_eq!(all.map(|_| b.read_number().unwrap()), all);
    }

    #[test]
    fn a_level_holds_what_it_has_to() {
        let of = |w, h, rate, bits| Truth { size: [w, h], rate: [rate, 1], bits };
        assert_eq!(h264_level(&of(1920, 1080, 30, 6_000_000)), 40);
        assert_eq!(h264_level(&of(1920, 1080, 60, 9_000_000)), 42);
        assert_eq!(h264_level(&of(3840, 2160, 30, 40_000_000)), 51);
        assert_eq!(h264_level(&of(3840, 2160, 60, 40_000_000)), 52);
        assert_eq!(h264_level(&of(1920, 1080, 240, 40_000_000)), 52);
        assert_eq!(h264_level(&of(7680, 4320, 30, 40_000_000)), 60);
        assert_eq!(hevc_level(&of(1920, 1080, 30, 6_000_000)), 120);
        assert_eq!(hevc_level(&of(3840, 2160, 60, 30_000_000)), 153);
        assert_eq!(hevc_level(&of(7680, 4320, 30, 40_000_000)), 180);
    }
}
