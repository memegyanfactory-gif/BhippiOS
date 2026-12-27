//! Writes MP4 files. Everything about the pictures and the sound stands in
//! front of them, so a film plays while the rest of it is still loading.
//!
//! Sound and picture begin together to the sample: encoders of sound begin
//! with some silence, and some encoders of pictures give them in another
//! order than they are seen in. The file says how much of both is to be left
//! out.

use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::stream::{Codec, Sets, described};
use crate::sound::RATE;

/// Samples of one packet of AAC.
pub const PACKET: u32 = 1_024;
/// Pictures and sound take turns so often.
const TURN: f64 = 0.5;
/// The usual names of the two tracks in the list of the film.
const TRACKS: [u32; 2] = [1, 2];
/// Nobody knows which language it is.
const LANGUAGE: u16 = 0x55c4;

/// One packed picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct One {
    pub bytes: u32,
    /// Playing can begin here.
    pub full: bool,
    /// Which one of the film it is, from 0: some are packed before others
    /// that are seen earlier.
    pub shown: u32,
}

pub struct Pictures<'a> {
    pub size: [u32; 2],
    pub rate: Rate,
    pub codec: Codec,
    pub sets: &'a Sets,
    /// In the order in which they are in the file.
    pub all: &'a [One],
}

pub struct Sound<'a> {
    /// What the encoder says about its stream.
    pub about: &'a [u8],
    /// Bits a second.
    pub bits: u32,
    /// How many bytes each packet has.
    pub all: &'a [u32],
    /// So many samples at the beginning are not to be heard, and so many
    /// after them are.
    pub skip: u32,
    pub length: u64,
}

/// Pictures, or packets of sound, that lie together in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub sound: bool,
    pub all: std::ops::Range<usize>,
}

/// The beginning of a file, and what follows it in which order.
pub struct Plan {
    pub head: Vec<u8>,
    pub runs: Vec<Run>,
    /// Of the whole file.
    pub bytes: u64,
}

/// None: there is nothing in it, or nobody knows the stream.
pub fn plan(pictures: Option<&Pictures>, sound: Option<&Sound>) -> Option<Plan> {
    let pictures = pictures.filter(|p| !p.all.is_empty());
    let sound = sound.filter(|s| !s.all.is_empty());
    if pictures.is_none() && sound.is_none() {
        return None;
    }
    let runs = turns(pictures, sound);
    let bytes = |r: &Run| -> u64 {
        if r.sound {
            let all = sound.map_or(&[][..], |s| &s.all[r.all.clone()]);
            all.iter().map(|n| u64::from(*n)).sum()
        } else {
            let all = pictures.map_or(&[][..], |p| &p.all[r.all.clone()]);
            all.iter().map(|o| u64::from(o.bytes)).sum()
        }
    };
    let sizes: Vec<u64> = runs.iter().map(bytes).collect();
    let all: u64 = sizes.iter().sum();
    // Beyond four gigabytes places need more room.
    let wide = all > u64::from(u32::MAX) - (64 << 20);
    let head = |begin: u64| {
        let mut at = begin;
        let places: Vec<u64> = sizes
            .iter()
            .map(|n| {
                at += n;
                at - n
            })
            .collect();
        let mut to = Out::default();
        kind(&mut to, pictures);
        movie(&mut to, pictures, sound, &runs, &places, wide)?;
        if wide {
            to.n32(1);
            to.0.extend(b"mdat");
            to.n64(all + 16);
        } else {
            to.n32(all as u32 + 8);
            to.0.extend(b"mdat");
        }
        Some(to.0)
    };
    // How long it is does not depend on what the places are.
    let begin = head(0)?.len() as u64;
    Some(Plan { head: head(begin)?, runs, bytes: begin + all })
}

/// Half a second of pictures, half a second of sound.
fn turns(pictures: Option<&Pictures>, sound: Option<&Sound>) -> Vec<Run> {
    let mut runs = Vec::new();
    let one = [
        pictures.map(|p| (p.all.len(), 1.0 / p.rate.per_second())),
        sound.map(|s| (s.all.len(), f64::from(PACKET) / f64::from(RATE))),
    ];
    let mut at = [0; 2];
    let mut turn = 1.0;
    while one.iter().zip(at).any(|(o, at)| o.is_some_and(|(n, _)| at < n)) {
        for i in 0..2 {
            let Some((n, long)) = one[i] else { continue };
            let to = ((turn * TURN / long).round() as usize).clamp(at[i], n);
            if to > at[i] {
                runs.push(Run { sound: i == 1, all: at[i]..to });
            }
            at[i] = to;
        }
        turn += 1.0;
    }
    runs
}

/// A tree of boxes: each has its length and its name in front.
#[derive(Default)]
struct Out(Vec<u8>);

impl Out {
    fn n16(&mut self, n: u16) {
        self.0.extend(n.to_be_bytes());
    }

    fn n32(&mut self, n: u32) {
        self.0.extend(n.to_be_bytes());
    }

    fn n64(&mut self, n: u64) {
        self.0.extend(n.to_be_bytes());
    }

    fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }

    /// A time, in a box whose version says how long they are.
    fn time(&mut self, wide: bool, n: u64) {
        if wide { self.n64(n) } else { self.n32(n as u32) }
    }

    fn put(&mut self, name: &[u8; 4], inside: impl FnOnce(&mut Self)) {
        let at = self.0.len();
        self.n32(0);
        self.0.extend(name);
        inside(self);
        let n = (self.0.len() - at) as u32;
        self.0[at..at + 4].copy_from_slice(&n.to_be_bytes());
    }

    /// With a version and flags.
    fn full(&mut self, name: &[u8; 4], version: u8, flags: u32, inside: impl FnOnce(&mut Self)) {
        self.put(name, |to| {
            to.n32(u32::from(version) << 24 | flags);
            inside(to);
        });
    }

    fn upright(&mut self) {
        for n in [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000] {
            self.n32(n);
        }
    }

    /// Nested parts of the description of sound: a number and their length.
    fn part(&mut self, tag: u8, inside: impl FnOnce(&mut Self)) {
        let mut own = Self::default();
        inside(&mut own);
        self.0.extend([tag, 0x80, 0x80, 0x80, own.0.len() as u8]);
        self.0.extend(own.0);
    }
}

fn kind(to: &mut Out, pictures: Option<&Pictures>) {
    to.put(b"ftyp", |to| {
        let (first, more): (_, &[&[u8; 4]]) = match pictures.map(|p| p.codec) {
            None => (b"M4A ", &[b"M4A ", b"mp42", b"isom"]),
            Some(Codec::H264) => (b"isom", &[b"isom", b"iso2", b"avc1", b"mp41"]),
            Some(Codec::Hevc) => (b"isom", &[b"isom", b"iso2", b"hvc1", b"mp41"]),
            Some(Codec::Av1) => (b"isom", &[b"isom", b"iso2", b"av01", b"mp41"]),
        };
        to.0.extend(first);
        to.n32(512);
        more.iter().for_each(|m| to.0.extend(*m));
    });
}

/// Everything is counted in the samples of the sound.
fn movie(
    to: &mut Out,
    pictures: Option<&Pictures>,
    sound: Option<&Sound>,
    runs: &[Run],
    places: &[u64],
    wide: bool,
) -> Option<()> {
    let long = |n: usize, rate: Rate| (rate.seconds(n as i64) * f64::from(RATE)).round() as u64;
    let seen = pictures.map_or(0, |p| long(p.all.len(), p.rate));
    let heard = sound.map_or(0, |s| s.length);
    let of = |sound: bool| -> Vec<(&Run, u64)> {
        let all = runs.iter().zip(places.iter().copied());
        all.filter(|(r, _)| r.sound == sound).collect()
    };
    let mut known = Some(());
    to.put(b"moov", |to| {
        let all = seen.max(heard);
        let far = all > u32::MAX.into();
        to.full(b"mvhd", far.into(), 0, |to| {
            to.time(far, 0);
            to.time(far, 0);
            to.n32(RATE);
            to.time(far, all);
            to.n32(0x1_0000);
            to.n16(0x100);
            to.zeros(10);
            to.upright();
            to.zeros(24);
            to.n32(3);
        });
        if let Some(p) = pictures {
            known = film(to, p, seen, &of(false), wide);
        }
        if let Some(s) = sound {
            heard_track(to, s, &of(true), wide);
        }
    });
    known
}

/// How long a track is, how large, and which part of it counts.
fn track(to: &mut Out, id: u32, long: u64, size: [u32; 2], from: u64) {
    let far = long > u32::MAX.into();
    to.full(b"tkhd", far.into(), 3, |to| {
        to.time(far, 0);
        to.time(far, 0);
        to.n32(id);
        to.n32(0);
        to.time(far, long);
        to.zeros(12);
        to.n16(if size == [0, 0] { 0x100 } else { 0 });
        to.n16(0);
        to.upright();
        size.iter().for_each(|n| to.n32(n << 16));
    });
    to.put(b"edts", |to| {
        let far = far || from > i32::MAX as u64;
        to.full(b"elst", far.into(), 0, |to| {
            to.n32(1);
            to.time(far, long);
            to.time(far, from);
            to.n32(0x1_0000);
        });
    });
}

fn about(to: &mut Out, scale: u32, long: u64, kind: &[u8; 4], name: &str) {
    let far = long > u32::MAX.into();
    to.full(b"mdhd", far.into(), 0, |to| {
        to.time(far, 0);
        to.time(far, 0);
        to.n32(scale);
        to.time(far, long);
        to.n16(LANGUAGE);
        to.n16(0);
    });
    to.full(b"hdlr", 0, 0, |to| {
        to.n32(0);
        to.0.extend(kind);
        to.zeros(12);
        to.0.extend(name.as_bytes());
        to.zeros(1);
    });
}

/// It is all in this file.
fn here(to: &mut Out) {
    to.put(b"dinf", |to| {
        to.full(b"dref", 0, 0, |to| {
            to.n32(1);
            to.full(b"url ", 0, 1, |_| {});
        });
    });
}

fn film(to: &mut Out, p: &Pictures, long: u64, runs: &[(&Run, u64)], wide: bool) -> Option<()> {
    let (name, facts) = described(p.codec, p.sets)?;
    // Fine enough for every program, and every picture is a whole number.
    let (num, den) = p.rate.parts();
    let many = (0..).map(|i| 1 << i).find(|m| num * m >= 10_000).unwrap_or(1);
    let (scale, one) = (num * many, den * many);
    // Nothing is packed later than it is seen, once all are seen later.
    let ahead = |(i, o): (usize, &One)| (i as u32).saturating_sub(o.shown);
    let later = p.all.iter().enumerate().map(ahead).max().unwrap_or(0);
    let n = p.all.len() as u32;
    to.put(b"trak", |to| {
        track(to, TRACKS[0], long, p.size, u64::from(later) * u64::from(one));
        to.put(b"mdia", |to| {
            about(to, scale, u64::from(n) * u64::from(one), b"vide", "VideoHandler");
            to.put(b"minf", |to| {
                to.full(b"vmhd", 0, 1, |to| to.zeros(8));
                here(to);
                to.put(b"stbl", |to| {
                    to.full(b"stsd", 0, 0, |to| {
                        to.n32(1);
                        look(to, p, &name, &facts);
                    });
                    to.full(b"stts", 0, 0, |to| [1, n, one].iter().for_each(|v| to.n32(*v)));
                    if later > 0 {
                        moved(to, p.all, later, one);
                    }
                    let full = p.all.iter().zip(1..).filter(|(o, _)| o.full).map(|(_, i)| i);
                    let full: Vec<u32> = full.collect();
                    if full.len() < p.all.len() {
                        to.full(b"stss", 0, 0, |to| list(to, &full));
                    }
                    to.full(b"stsz", 0, 0, |to| {
                        to.n32(0);
                        to.n32(n);
                        p.all.iter().for_each(|o| to.n32(o.bytes));
                    });
                    lie(to, runs, wide);
                });
            });
        });
    });
    Some(())
}

fn list(to: &mut Out, all: &[u32]) {
    to.n32(all.len() as u32);
    all.iter().for_each(|n| to.n32(*n));
}

/// How much later than it is packed each one is seen.
fn moved(to: &mut Out, all: &[One], later: u32, one: u32) {
    let mut runs: Vec<[u32; 2]> = Vec::new();
    for (i, o) in all.iter().enumerate() {
        let by = (o.shown + later - i as u32) * one;
        match runs.last_mut() {
            Some(last) if last[1] == by => last[0] += 1,
            _ => runs.push([1, by]),
        }
    }
    to.full(b"ctts", 0, 0, |to| {
        to.n32(runs.len() as u32);
        runs.iter().flatten().for_each(|n| to.n32(*n));
    });
}

/// How many lie together, and where.
fn lie(to: &mut Out, runs: &[(&Run, u64)], wide: bool) {
    let mut many: Vec<[u32; 3]> = Vec::new();
    for (i, (r, _)) in runs.iter().enumerate() {
        let n = r.all.len() as u32;
        if many.last().is_none_or(|l| l[1] != n) {
            many.push([i as u32 + 1, n, 1]);
        }
    }
    to.full(b"stsc", 0, 0, |to| {
        to.n32(many.len() as u32);
        many.iter().flatten().for_each(|n| to.n32(*n));
    });
    to.full(if wide { b"co64" } else { b"stco" }, 0, 0, |to| {
        to.n32(runs.len() as u32);
        runs.iter().for_each(|(_, at)| to.time(wide, *at));
    });
}

/// The stream of pictures: how large, how packed, which colours.
fn look(to: &mut Out, p: &Pictures, name: &[u8; 4], facts: &[u8]) {
    let kind = match p.codec {
        Codec::H264 => b"avc1",
        // The name Apple's players take.
        Codec::Hevc => b"hvc1",
        Codec::Av1 => b"av01",
    };
    to.put(kind, |to| {
        to.zeros(6);
        to.n16(1);
        to.zeros(16);
        p.size.iter().for_each(|n| to.n16(*n as u16));
        to.n32(72 << 16);
        to.n32(72 << 16);
        to.n32(0);
        to.n16(1);
        to.zeros(32);
        to.n16(24);
        to.n16(0xffff);
        to.put(name, |to| to.0.extend(facts));
        to.put(b"colr", |to| {
            to.0.extend(b"nclx");
            // BT.709 for everything, and not the full range.
            (0..3).for_each(|_| to.n16(1));
            to.0.push(0);
        });
        to.put(b"pasp", |to| (0..2).for_each(|_| to.n32(1)));
    });
}

fn heard_track(to: &mut Out, s: &Sound, runs: &[(&Run, u64)], wide: bool) {
    let n = s.all.len() as u32;
    to.put(b"trak", |to| {
        track(to, TRACKS[1], s.length, [0, 0], s.skip.into());
        to.put(b"mdia", |to| {
            let long = u64::from(n) * u64::from(PACKET);
            about(to, RATE, long, b"soun", "SoundHandler");
            to.put(b"minf", |to| {
                to.full(b"smhd", 0, 0, |to| to.zeros(4));
                here(to);
                to.put(b"stbl", |to| {
                    to.full(b"stsd", 0, 0, |to| {
                        to.n32(1);
                        voice(to, s);
                    });
                    to.full(b"stts", 0, 0, |to| [1, n, PACKET].iter().for_each(|v| to.n32(*v)));
                    to.full(b"stsz", 0, 0, |to| {
                        to.n32(0);
                        list(to, s.all);
                    });
                    lie(to, runs, wide);
                });
            });
        });
    });
}

/// The stream of sound: two channels of AAC.
fn voice(to: &mut Out, s: &Sound) {
    let most = s.all.iter().max().copied().unwrap_or(0);
    to.put(b"mp4a", |to| {
        to.zeros(6);
        to.n16(1);
        to.zeros(8);
        to.n16(2);
        to.n16(16);
        to.zeros(4);
        to.n32(RATE << 16);
        to.full(b"esds", 0, 0, |to| {
            to.part(3, |to| {
                to.zeros(3);
                to.part(4, |to| {
                    to.0.extend([0x40, 0x15]);
                    to.0.extend(&most.to_be_bytes()[1..]);
                    to.n32(most * 8 * (RATE / PACKET + 1));
                    to.n32(s.bits);
                    to.part(5, |to| to.0.extend(s.about));
                });
                to.part(6, |to| to.0.push(2));
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(bytes: u32, full: bool, shown: u32) -> One {
        One { bytes, full, shown }
    }

    #[test]
    fn pictures_and_sound_take_turns() {
        let sets = super::super::stream::tests::sets(&["67640028ac2b", "68ee3cb0"]);
        let all: Vec<_> = (0..75).map(|i| one(10 + i, i % 30 == 0, i)).collect();
        let rate = Rate::USUAL;
        let p = Pictures { size: [64, 36], rate, codec: Codec::H264, sets: &sets, all: &all };
        let packets = [7; 119];
        let s = Sound {
            about: &[0x11, 0x90],
            bits: 96_000,
            all: &packets,
            skip: 1_024,
            length: 120_000,
        };
        let plan = plan(Some(&p), Some(&s)).unwrap();
        let pictures: Vec<_> =
            plan.runs.iter().filter(|r| !r.sound).map(|r| r.all.clone()).collect();
        assert_eq!(pictures, [0..15, 15..30, 30..45, 45..60, 60..75]);
        let sound: Vec<_> = plan.runs.iter().filter(|r| r.sound).map(|r| r.all.clone()).collect();
        assert_eq!((sound[0].clone(), sound.last().unwrap().end), (0..23, 119));
        let bytes: u32 = all.iter().map(|o| o.bytes).sum::<u32>() + 7 * 119;
        assert_eq!(plan.bytes, plan.head.len() as u64 + u64::from(bytes));
        // The first picture lies right behind the beginning.
        let at = plan.head.windows(4).position(|w| w == b"stco").unwrap();
        let place = u32::from_be_bytes(plan.head[at + 12..at + 16].try_into().unwrap());
        assert_eq!(u64::from(place), plan.head.len() as u64);
    }

    #[test]
    fn a_very_large_film_finds_its_pictures() {
        let sets = super::super::stream::tests::sets(&["67640028ac2b", "68ee3cb0"]);
        let all: Vec<_> = (0..600).map(|i| one(9_000_000, true, i)).collect();
        let rate = Rate::USUAL;
        let p = Pictures { size: [64, 36], rate, codec: Codec::H264, sets: &sets, all: &all };
        let plan = plan(Some(&p), None).unwrap();
        assert_eq!(plan.bytes, 600 * 9_000_000 + plan.head.len() as u64);
        let at = plan.head.windows(4).position(|w| w == b"co64").unwrap();
        let place = |i: usize| {
            let at = at + 12 + i * 8;
            u64::from_be_bytes(plan.head[at..at + 8].try_into().unwrap())
        };
        assert_eq!(place(39), plan.head.len() as u64 + 39 * 15 * 9_000_000);
        assert!(!plan.head.windows(4).any(|w| w == b"stss"), "all of them are full");
    }

    #[test]
    fn nothing_makes_no_file() {
        assert!(plan(None, None).is_none());
        let sets = Sets::new();
        let rate = Rate::USUAL;
        let all = [one(1, true, 0)];
        let p = Pictures { size: [64, 36], rate, codec: Codec::H264, sets: &sets, all: &all };
        assert!(plan(Some(&p), None).is_none(), "nobody could read it");
    }
}
