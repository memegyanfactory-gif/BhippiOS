//! The tables inside an MP4 or MOV file.

use std::io::{Read, Seek, SeekFrom};

use super::{Colour, Sound, Table, Video};
use crate::ticks;

/// More than this is not a table any more.
const MOST: u64 = 512 << 20;

/// Reads the tables. None when it is not such a file.
pub fn scan(file: &mut (impl Read + Seek), end: u64) -> std::io::Result<Option<Table>> {
    let (mut at, mut moov, mut parts, mut known) = (0u64, None, Vec::new(), false);
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head[..8])?;
        let kind = [head[4], head[5], head[6], head[7]];
        let (mut size, mut skip) = (u64::from(u32_at(&head, 0)), 8);
        if size == 1 {
            if file.read_exact(&mut head[8..]).is_err() {
                break;
            }
            (size, skip) = (u64::from_be_bytes(head[8..].try_into().unwrap_or_default()), 16);
        } else if size == 0 {
            size = end - at;
        }
        // The first one tells whether this is such a file at all.
        if !known {
            let usual = [b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"pnot"];
            if !usual.contains(&&kind) {
                return Ok(None);
            }
            known = true;
        }
        if size < skip {
            break;
        }
        if &kind == b"moov" || &kind == b"moof" {
            let len = size.min(end - at) - skip;
            if len > MOST {
                return Err(std::io::Error::other("its table is too large"));
            }
            let mut body = vec![0; len as usize];
            file.read_exact(&mut body)?;
            if &kind == b"moov" { moov = Some(body) } else { parts.push(body) }
        }
        at = at.saturating_add(size);
    }
    Ok(moov.map(|m| table(&m, &parts)))
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at)) << 32 | u64::from(u32_at(b, at + 4))
}

/// The boxes inside one, each with its kind.
struct Boxes<'a>(&'a [u8]);

impl<'a> Iterator for Boxes<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let b = self.0;
        if b.len() < 8 {
            return None;
        }
        let kind = [b[4], b[5], b[6], b[7]];
        let (size, skip) = match u32_at(b, 0) {
            0 => (b.len(), 8),
            1 => (usize::try_from(u64_at(b, 8)).ok()?, 16),
            n => (n as usize, 8),
        };
        if size < skip || skip > b.len() {
            return None;
        }
        let end = size.min(b.len());
        self.0 = &b[end..];
        Some((kind, &b[skip..end]))
    }
}

fn find<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, want| Boxes(b).find(|(k, _)| k == *want).map(|(_, b)| b))
}

/// Entries of a list box: after its version, flags and count.
fn entries(b: &[u8], size: usize) -> impl Iterator<Item = &[u8]> {
    let n = u32_at(b, 4) as usize;
    b.get(8..).unwrap_or(&[]).chunks_exact(size).take(n)
}

/// One sample: its time in the file, how long it is shown, readable alone.
type Sample = (i64, i64, bool);

struct Track<'a> {
    id: u32,
    body: &'a [u8],
    per: u32,
    /// Samples and where the next one would come, before `ctts` moves it.
    samples: Vec<Sample>,
    next: i64,
    /// From `trex`: duration and flags of samples that do not say them.
    usual: (u32, u32),
}

fn table(moov: &[u8], parts: &[Vec<u8>]) -> Table {
    let film = find(moov, &[b"mvhd"])
        .map_or(1000, |b| u32_at(b, if b.first() == Some(&1) { 20 } else { 12 }));
    let mut usual: Vec<(u32, u32, u32)> = Vec::new();
    if let Some(b) = find(moov, &[b"mvex"]) {
        for (k, b) in Boxes(b) {
            if &k == b"trex" {
                usual.push((u32_at(b, 4), u32_at(b, 12), u32_at(b, 20)));
            }
        }
    }
    let mut out = Table::default();
    for (k, trak) in Boxes(moov) {
        if &k != b"trak" {
            continue;
        }
        let kind = find(trak, &[b"mdia", b"hdlr"]).and_then(|b| b.get(8..12));
        let (Some(head), Some(mdhd)) = (find(trak, &[b"tkhd"]), find(trak, &[b"mdia", b"mdhd"]))
        else {
            continue;
        };
        let new = head.first() == Some(&1);
        let id = u32_at(head, if new { 20 } else { 12 });
        let u = usual.iter().find(|u| u.0 == id);
        let mut t = Track {
            id,
            body: trak,
            per: u32_at(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 }).max(1),
            samples: Vec::new(),
            next: 0,
            usual: u.map_or((0, 0), |u| (u.1, u.2)),
        };
        match kind {
            Some(b"vide") if out.video.is_none() => {
                t.list();
                parts.iter().for_each(|p| t.part(p));
                // A picture inside the file (a cover) is no film.
                if !t.samples.is_empty() {
                    out.video = Some(t.video(head, new, film));
                }
            }
            Some(b"soun") if out.sound.is_none() => {
                t.list();
                parts.iter().for_each(|p| t.part(p));
                out.sound = t.sound(film);
            }
            _ => {}
        }
    }
    out
}

impl Track<'_> {
    /// The samples of `stbl`.
    fn list(&mut self) {
        let Some(stbl) = find(self.body, &[b"mdia", b"minf", b"stbl"]) else { return };
        let get = |k: &[u8; 4]| find(stbl, &[k]);
        let count = get(b"stsz").or_else(|| get(b"stz2")).map_or(0, |b| u32_at(b, 8)) as usize;
        let mut times = Vec::with_capacity(count.min(1 << 24));
        for e in get(b"stts").into_iter().flat_map(|b| entries(b, 8)) {
            let (n, d) = (u32_at(e, 0) as usize, i64::from(u32_at(e, 4)));
            for _ in 0..n.min(count.saturating_sub(times.len())) {
                times.push((self.next, d, false));
                self.next += d;
            }
        }
        // What `ctts` says is read with a sign, as QuickTime writes it.
        let mut i = 0;
        for e in get(b"ctts").into_iter().flat_map(|b| entries(b, 8)) {
            for _ in 0..u32_at(e, 0) {
                let Some(t) = times.get_mut(i) else { break };
                t.0 += i64::from(u32_at(e, 4) as i32);
                i += 1;
            }
        }
        match get(b"stss") {
            Some(b) => {
                for e in entries(b, 4) {
                    if let Some(t) = times.get_mut((u32_at(e, 0) as usize).wrapping_sub(1)) {
                        t.2 = true;
                    }
                }
            }
            None => times.iter_mut().for_each(|t| t.2 = true),
        }
        self.samples = times;
    }

    /// The samples of one `moof`: a film written in pieces.
    fn part(&mut self, moof: &[u8]) {
        for (k, traf) in Boxes(moof) {
            let Some(head) =
                find(traf, &[b"tfhd"]).filter(|h| &k == b"traf" && u32_at(h, 4) == self.id)
            else {
                continue;
            };
            let flags = u32_at(head, 0) & 0xff_ffff;
            let mut at = 8;
            let mut take = |bit: u32, len: usize| {
                let here = (flags & bit != 0).then_some(at);
                at += if here.is_some() { len } else { 0 };
                here
            };
            take(0x1, 8);
            take(0x2, 4);
            let long = take(0x8, 4).map_or(self.usual.0, |i| u32_at(head, i));
            take(0x10, 4);
            let kind = take(0x20, 4).map_or(self.usual.1, |i| u32_at(head, i));
            if let Some(b) = find(traf, &[b"tfdt"]) {
                let new = b.first() == Some(&1);
                self.next = if new { u64_at(b, 4) as i64 } else { i64::from(u32_at(b, 4)) };
            }
            for (_, run) in Boxes(traf).filter(|(k, _)| k == b"trun") {
                let flags = u32_at(run, 0) & 0xff_ffff;
                let mut at = 8 + if flags & 0x1 != 0 { 4 } else { 0 };
                let first = (flags & 0x4 != 0).then(|| u32_at(run, at));
                at += if first.is_some() { 4 } else { 0 };
                for i in 0..u32_at(run, 4) {
                    let mut take = |bit: u32| {
                        let here = (flags & bit != 0).then(|| u32_at(run, at));
                        at += if here.is_some() { 4 } else { 0 };
                        here
                    };
                    let (d, _, f, c) = (take(0x100), take(0x200), take(0x400), take(0x800));
                    if at > run.len() {
                        break;
                    }
                    let f = f.or(first.filter(|_| i == 0)).unwrap_or(kind);
                    let d = i64::from(d.unwrap_or(long));
                    let shown = self.next + i64::from(c.unwrap_or(0) as i32);
                    // Bit 16: needs others.
                    self.samples.push((shown, d, f & 0x1_0000 == 0));
                    self.next += d;
                }
            }
        }
    }

    /// What the edit list takes off, and how long it lets the film be.
    fn shift(&self, film: u32) -> (i64, Option<i64>) {
        let Some(b) = find(self.body, &[b"edts", b"elst"]) else { return (0, None) };
        let new = b.first() == Some(&1);
        let mut empty = 0;
        for e in entries(b, if new { 20 } else { 12 }) {
            let (long, from) = if new {
                (u64_at(e, 0) as i64, u64_at(e, 8) as i64)
            } else {
                (i64::from(u32_at(e, 0)), i64::from(u32_at(e, 4) as i32))
            };
            if from < 0 {
                empty += ticks::of(long, film);
            } else {
                let end = (long > 0).then(|| empty + ticks::of(long, film));
                return (ticks::of(from, self.per) - empty, end);
            }
        }
        (0, None)
    }

    fn video(&self, head: &[u8], new: bool, film: u32) -> Video {
        let mut out = Video { stretch: 1.0, whole: true, ..Default::default() };
        let (shift, till) = self.shift(film);
        out.first =
            self.samples.iter().map(|s| ticks::of(s.0, self.per) - shift).min().unwrap_or(0);
        let mut all: Vec<Sample> = self
            .samples
            .iter()
            .map(|(at, long, key)| {
                (ticks::of(*at, self.per) - shift, ticks::of(*long, self.per), *key)
            })
            // What ends before the film begins is only there to read the rest.
            .filter(|(at, long, _)| at + long > 0 && till.is_none_or(|t| *at < t))
            .collect();
        all.sort_by_key(|s| s.0);
        out.end = all.iter().map(|(at, long, _)| at + long).max().unwrap_or(0);
        out.keys = (0..).zip(&all).filter(|(_, s)| s.2).map(|(i, _)| i).collect();
        out.times = all.iter().map(|s| s.0).collect();

        // Which way up: the first four numbers of the matrix.
        let m = if new { 52 } else { 40 };
        let n = |i: usize| f64::from(u32_at(head, m + i) as i32) / 65536.0;
        let (a, b, c, d) = (n(0), n(4), n(12), n(16));
        out.flip = a * d - b * c < 0.0;
        let (a, b) = if out.flip { (-a, -b) } else { (a, b) };
        if a != 0.0 || b != 0.0 {
            out.turn = ((b.atan2(a).to_degrees() / 90.0).round() as i64).rem_euclid(4) as u8;
        }

        let Some(e) = find(self.body, &[b"mdia", b"minf", b"stbl", b"stsd"])
            .and_then(|b| Boxes(b.get(8..)?).next())
        else {
            return out;
        };
        out.codec = name(e.0);
        out.size = [u32::from(u16_at(e.1, 24)), u32::from(u16_at(e.1, 26))];
        for (k, b) in Boxes(e.1.get(78..).unwrap_or(&[])) {
            match &k {
                b"pasp" if u32_at(b, 0) > 0 && u32_at(b, 4) > 0 => {
                    out.stretch = f64::from(u32_at(b, 0)) / f64::from(u32_at(b, 4));
                }
                b"colr" if matches!(b.get(..4), Some(b"nclx" | b"nclc")) => {
                    out.colour = Some(Colour {
                        primaries: u16_at(b, 4),
                        transfer: u16_at(b, 6),
                        matrix: u16_at(b, 8),
                        full: b.get(10).is_some_and(|f| f & 0x80 != 0),
                    });
                }
                // Profile 100 and up say their depth at the end; only High 10
                // and above go beyond eight bits.
                b"avcC" => {
                    out.bits = b.get(1).map(|p| if matches!(p, 110 | 122 | 244) { 10 } else { 8 })
                }
                b"hvcC" => out.bits = b.get(17).map(|v| 8 + (v & 7)),
                b"av1C" => out.bits = b.get(2).map(|v| if v & 0x40 == 0 { 8 } else { 10 }),
                b"vpcC" => out.bits = b.get(6).map(|v| v >> 4),
                _ => {}
            }
        }
        out
    }

    fn sound(&self, film: u32) -> Option<Sound> {
        let stsd = find(self.body, &[b"mdia", b"minf", b"stbl", b"stsd"])?;
        let (kind, e) = Boxes(stsd.get(8..)?).next()?;
        let (shift, _) = self.shift(film);
        let begin = self.samples.iter().map(|s| s.0).min().unwrap_or(0);
        let end = self.samples.iter().map(|s| s.0 + s.1).max().unwrap_or(0);
        // Opus says it here too, always in samples of 48 kHz.
        let opus = Boxes(e.get(28..).unwrap_or(&[])).find(|b| &b.0 == b"dOps");
        let delay = opus.map_or(0, |b| i64::from(u16_at(b.1, 2)));
        Some(Sound {
            codec: name(kind),
            rate: u32_at(e, 24) >> 16,
            channels: u32::from(u16_at(e, 16)),
            first: ticks::of(begin, self.per) - shift,
            delay: ticks::of(delay, 48_000),
            end: (ticks::of(end, self.per) - shift).max(0),
        })
    }
}

fn name(kind: [u8; 4]) -> String {
    String::from_utf8_lossy(&kind).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn film(name: &str) -> Table {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name);
        super::super::read(&p).unwrap().unwrap_or_else(|| panic!("{name} has no table"))
    }

    fn per_second(times: &[i64]) -> Vec<f64> {
        times.windows(2).map(|w| ticks::SECOND as f64 / (w[1] - w[0]) as f64).collect()
    }

    #[test]
    fn times_start_where_the_film_does() {
        let t = film("numbers.mp4");
        let v = t.video.unwrap();
        assert_eq!(
            (v.codec.as_str(), v.size, v.turn, v.flip, v.bits),
            ("avc1", [96, 64], 0, false, Some(8))
        );
        assert_eq!((v.times.len(), v.times[0], v.stretch), (60, 0, 1.0));
        assert!(per_second(&v.times).iter().all(|r| (r - 30.0).abs() < 1e-9));
        // A key picture every half second; two pictures wait for later ones.
        assert_eq!(v.keys, [0, 15, 30, 45]);
        assert_eq!((v.first, v.end), (0, ticks::of(2, 1)));
        let s = t.sound.unwrap();
        assert_eq!((s.codec.as_str(), s.rate, s.channels), ("mp4a", 48_000, 2));
        assert_eq!(s.first, -ticks::of(1024, 48_000), "what the encoder needs to begin");
        assert!((ticks::seconds(s.end) - 2.0).abs() < 0.03, "{}", ticks::seconds(s.end));
    }

    #[test]
    fn a_picture_that_comes_later() {
        let v = film("late.mp4").video.unwrap();
        assert_eq!(v.times.len(), 60);
        assert_eq!(ticks::seconds(v.times[0]), 0.5);
        assert!((ticks::seconds(v.end) - 2.5).abs() < 1e-3, "{}", ticks::seconds(v.end));
    }

    #[test]
    fn a_film_that_was_cut_begins_where_it_says() {
        // From 0.7 s on, but the picture to begin reading with is at 0.5.
        let v = film("cut.mp4").video.unwrap();
        assert_eq!((v.times.len(), v.times[0]), (39, 0));
        assert_eq!(v.first, -ticks::of(6, 30));
        assert_eq!(v.keys, [9, 24]);
    }

    #[test]
    fn a_film_in_pieces_is_the_same_film() {
        let (a, b) = (film("numbers.mp4").video.unwrap(), film("pieces.mp4").video.unwrap());
        assert_eq!(b.times.len(), 60);
        assert_eq!((b.keys, b.size), (a.keys, a.size));
        // It says nothing about beginning later, so its first picture does.
        let from = b.times[0];
        assert_eq!(from, ticks::of(2, 30));
        assert!(a.times.iter().zip(&b.times).all(|(a, b)| *a == b - from));
    }

    #[test]
    fn a_phone_held_upright() {
        // Written as "a quarter turn against the clock", which is three with it.
        let v = film("turned.mp4").video.unwrap();
        assert_eq!((v.size, v.turn, v.flip), ([96, 64], 3, false));
        assert_eq!(film("turned.mp4").sound, None);
    }

    #[test]
    fn television_and_uneven_times() {
        let v = film("tv.mov").video.unwrap();
        assert!(per_second(&v.times).iter().all(|r| (r - 30_000.0 / 1001.0).abs() < 1e-9));
        assert!((v.stretch - 4.0 / 3.0).abs() < 1e-9);
        let s = film("tv.mov").sound.unwrap();
        assert_eq!((s.rate, s.channels, s.first), (8_000, 1, 0));
        let v = film("uneven.mp4").video.unwrap();
        let r = per_second(&v.times);
        assert_eq!(v.times.len(), 60);
        assert!(r.iter().any(|r| *r > 45.0) && r.iter().any(|r| *r < 27.0), "{r:?}");
        assert!(v.times.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(film("ten.mp4").video.unwrap().bits, Some(10));
    }

    #[test]
    fn only_sound() {
        let t = film("sound.m4a");
        assert!(t.video.is_none() && t.sound.is_some());
    }

    /// Cut anywhere, or with wrong bytes: a table, no table or an error, but
    /// never a crash and never a long wait.
    #[test]
    fn broken_files_do_not_matter() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films/numbers.mp4");
        let all = std::fs::read(p).unwrap();
        let look = |b: &[u8]| scan(&mut std::io::Cursor::new(b), b.len() as u64);
        for end in (0..all.len()).step_by(37) {
            let _ = look(&all[..end]);
        }
        let mut x = 77u64;
        let mut roll = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n
        };
        for _ in 0..3_000 {
            let mut b = all.clone();
            for _ in 0..1 + roll(6) {
                let at = roll(b.len());
                b[at] = [0, 1, 0x7f, 0xff, roll(256) as u8][roll(5)];
            }
            if let Ok(Some(Table { video: Some(v), .. })) = look(&b) {
                assert!(v.times.len() <= all.len());
                assert!(v.times.windows(2).all(|w| w[0] <= w[1]));
                assert!(v.keys.iter().all(|k| (*k as usize) < v.times.len()));
            }
        }
        assert_eq!(look(b"RIFF\x10\0\0\0AVI LIST").unwrap(), None);
        assert_eq!(look(b"").unwrap(), None);
    }
}
