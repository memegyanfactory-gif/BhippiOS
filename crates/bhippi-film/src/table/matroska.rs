//! What a Matroska or WebM file says about itself. It has no list of its
//! pictures, so the file is gone through from one to the next, reading only
//! the few bytes in front of each.

use std::io::{self, Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

use super::{Colour, Sound, Table, Video};
use crate::ticks;

/// How long to go through a file before it is opened without a full list.
pub const PATIENCE: Duration = Duration::from_millis(1_200);

const HEAD: u64 = 0x1a45_dfa3;
const SEGMENT: u64 = 0x1853_8067;
const INFO: u64 = 0x1549_a966;
const TRACKS: u64 = 0x1654_ae6b;
const TRACK: u64 = 0xae;
const CLUSTER: u64 = 0x1f43_b675;
const TIME: u64 = 0xe7;
const SIMPLE_BLOCK: u64 = 0xa3;
const GROUP: u64 = 0xa0;
const BLOCK: u64 = 0xa1;
const NEEDS: u64 = 0xfb;

/// No description in front of the pictures is larger than this.
const MOST: u64 = 64 << 20;

struct Walk<'a, F> {
    file: &'a mut F,
    at: u64,
    end: u64,
}

impl<F: Read + Seek> Walk<'_, F> {
    fn byte(&mut self) -> io::Result<u8> {
        let mut b = [0];
        self.file.read_exact(&mut b)?;
        self.at += 1;
        Ok(b[0])
    }

    /// The first byte says how long a number is. Names keep that bit.
    fn number(&mut self, name: bool) -> io::Result<u64> {
        let first = self.byte()?;
        let more = first.leading_zeros();
        if more > 7 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut n = u64::from(first) & if name { 0xff } else { 0xff >> (more + 1) };
        for _ in 0..more {
            n = n << 8 | u64::from(self.byte()?);
        }
        Ok(n)
    }

    /// Name and length of the next part. None at the end, also of a file
    /// that is cut short.
    fn next(&mut self) -> Option<(u64, u64)> {
        if self.at >= self.end {
            return None;
        }
        Some((self.number(true).ok()?, self.number(false).ok()?))
    }

    fn skip(&mut self, n: u64) -> Option<()> {
        let n = i64::try_from(n).ok()?;
        self.at = self.at.checked_add(n as u64)?;
        self.file.seek_relative(n).ok()
    }

    fn take(&mut self, n: u64) -> Option<Vec<u8>> {
        if n > MOST || n > self.end.saturating_sub(self.at) {
            return None;
        }
        let mut b = vec![0; n as usize];
        self.file.read_exact(&mut b).ok()?;
        self.at += n;
        Some(b)
    }

    /// Track, time in its cluster and marks of a picture, which itself is
    /// stepped over.
    fn block(&mut self, size: u64) -> Option<(u64, i16, u8)> {
        let from = self.at;
        let track = self.number(false).ok()?;
        let at = i16::from_be_bytes([self.byte().ok()?, self.byte().ok()?]);
        let marks = self.byte().ok()?;
        self.skip(size.checked_sub(self.at - from)?)?;
        Some((track, at, marks))
    }
}

/// The parts inside one that is already read.
struct Parts<'a>(&'a [u8]);

impl<'a> Iterator for Parts<'a> {
    type Item = (u64, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let mut inside = io::Cursor::new(self.0);
        let end = self.0.len() as u64;
        let mut walk = Walk { file: &mut inside, at: 0, end };
        let (name, size) = walk.next()?;
        let from = walk.at as usize;
        let to = from.saturating_add(usize::try_from(size).ok()?).min(self.0.len());
        let body = &self.0[from..to];
        self.0 = &self.0[to..];
        Some((name, body))
    }
}

fn find(b: &[u8], name: u64) -> Option<&[u8]> {
    Parts(b).find(|p| p.0 == name).map(|p| p.1)
}

fn whole(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |n, b| n << 8 | u64::from(*b))
}

fn real(b: &[u8]) -> f64 {
    match *b {
        [a, b, c, d] => f32::from_be_bytes([a, b, c, d]).into(),
        [a, b, c, d, e, f, g, h] => f64::from_be_bytes([a, b, c, d, e, f, g, h]),
        _ => 0.0,
    }
}

/// None when it is not such a file. Without `patience` it is always gone
/// through to its end.
pub fn scan(
    file: &mut (impl Read + Seek),
    end: u64,
    patience: Option<Duration>,
) -> io::Result<Option<Table>> {
    file.seek(SeekFrom::Start(0))?;
    let mut walk = Walk { file, at: 0, end };
    match walk.next() {
        Some((HEAD, size)) if size < 4_096 => walk.skip(size),
        _ => return Ok(None),
    };
    let started = Instant::now();
    let (mut table, mut film, mut sound) = (Table::default(), 0, 0);
    // Most count in thousandths of a second.
    let (mut scale, mut long, mut cluster) = (1_000_000, 0.0, 0i64);
    let mut shown: Vec<(i64, bool)> = Vec::new();
    let mut heard: Option<(i64, i64)> = None;
    let mut whole_film = true;
    while let Some((name, size)) = walk.next() {
        let mut one = |track: u64, at: i64, key: bool, marks: u8| {
            // The eighth marks a picture that only helps others.
            if track == film && film > 0 && marks & 8 == 0 {
                shown.push((at, key));
            } else if track == sound {
                heard = Some(heard.map_or((at, at), |(a, b)| (a.min(at), b.max(at))));
            }
        };
        let read = match name {
            // What holds others: they simply come next. Some have no length.
            SEGMENT | CLUSTER => Some(()),
            INFO => walk.take(size).map(|b| {
                scale = find(&b, 0x2a_d7b1).map_or(scale, whole).max(1);
                long = find(&b, 0x4489).map_or(0.0, real);
            }),
            TRACKS => walk.take(size).map(|b| {
                for (_, t) in Parts(&b).filter(|p| p.0 == TRACK) {
                    let number = find(t, 0xd7).map_or(0, whole);
                    match find(t, 0x83).map(whole) {
                        Some(1) if table.video.is_none() => {
                            table.video = Some(video(t));
                            film = number;
                        }
                        Some(2) if table.sound.is_none() => {
                            table.sound = Some(audio(t));
                            sound = number;
                        }
                        _ => {}
                    }
                }
            }),
            TIME => walk.take(size.min(8)).map(|b| cluster = whole(&b) as i64),
            SIMPLE_BLOCK => walk.block(size).map(|(track, at, marks)| {
                one(track, cluster + i64::from(at), marks & 0x80 != 0, marks)
            }),
            GROUP => {
                let (to, mut block, mut alone) = (walk.at.saturating_add(size), None, true);
                while walk.at < to {
                    let Some((name, size)) = walk.next() else { break };
                    match name {
                        BLOCK => block = walk.block(size),
                        n => {
                            alone &= n != NEEDS;
                            if walk.skip(size).is_none() {
                                break;
                            }
                        }
                    }
                }
                block.map(|(track, at, marks)| one(track, cluster + i64::from(at), alone, marks))
            }
            _ => walk.skip(size),
        };
        if read.is_none() {
            break;
        }
        if shown.len() > 200 && patience.is_some_and(|p| started.elapsed() > p) {
            whole_film = false;
            break;
        }
    }
    let time = |n: i64| {
        (i128::from(n) * i128::from(scale) * i128::from(ticks::SECOND) / 1_000_000_000) as i64
    };
    shown.sort_unstable_by_key(|s| s.0);
    let long = (long * scale as f64 / 1e9 * ticks::SECOND as f64) as i64;
    match &mut table.video {
        Some(v) if !shown.is_empty() => {
            v.times = shown.iter().map(|s| time(s.0)).collect();
            v.keys = (0..).zip(&shown).filter(|(_, s)| s.1).map(|(i, _)| i).collect();
            v.whole = whole_film;
            v.first = v.times[0];
            let last = v.times.last().copied().unwrap_or(0);
            // The last one is on for as long as they are on the average.
            let gap = (last - v.times[0]) / (v.times.len() as i64 - 1).max(1);
            v.end = if whole_film { last + gap } else { long.max(last + gap) };
        }
        _ => table.video = None,
    }
    if let Some(s) = &mut table.sound {
        s.first = time(heard.map_or(0, |h| h.0)) - s.delay;
        s.end = heard.filter(|h| whole_film && h.1 > 0).map_or(long, |h| time(h.1));
    }
    Ok(Some(table))
}

fn video(track: &[u8]) -> Video {
    let mut out = Video { codec: codec(track), stretch: 1.0, ..Default::default() };
    let Some(v) = find(track, 0xe0) else { return out };
    let get = |name| find(v, name).map_or(0, whole) as u32;
    out.size = [get(0xb0), get(0xba)];
    out.clear = get(0x53c0) == 1;
    let (w, h) = (f64::from(get(0x54b0)), f64::from(get(0x54ba)));
    if w > 0.0 && h > 0.0 && !out.size.contains(&0) {
        out.stretch = (w / h) / (f64::from(out.size[0]) / f64::from(out.size[1]));
    }
    if let Some(c) = find(v, 0x55b0) {
        let get = |name, usual| find(c, name).map_or(usual, whole) as u16;
        out.colour = Some(Colour {
            matrix: get(0x55b1, 2),
            transfer: get(0x55ba, 2),
            primaries: get(0x55bb, 2),
            full: get(0x55b9, 0) == 2,
        });
        out.bits = Some(get(0x55b2, 0) as u8).filter(|b| *b > 0);
    }
    let roll = find(v, 0x7670).and_then(|p| find(p, 0x7675)).map_or(0.0, real);
    out.turn = (-(roll / 90.0).round() as i64).rem_euclid(4) as u8;
    out
}

fn audio(track: &[u8]) -> Sound {
    let a = find(track, 0xe1).unwrap_or(&[]);
    Sound {
        codec: codec(track),
        rate: find(a, 0xb5).map_or(8_000.0, real) as u32,
        channels: find(a, 0x9f).map_or(1, whole) as u32,
        delay: ticks::of(find(track, 0x56aa).map_or(0, whole) as i64, 1_000_000_000),
        ..Default::default()
    }
}

/// The short names that MP4 files use too.
fn codec(track: &[u8]) -> String {
    let id = String::from_utf8_lossy(find(track, 0x86).unwrap_or(&[])).into_owned();
    let id = id.trim_end_matches('\0');
    match id {
        "V_MPEG4/ISO/AVC" => "h264",
        "V_MPEGH/ISO/HEVC" => "hevc",
        "V_MPEG2" => "mpeg2video",
        "A_MPEG/L3" => "mp3",
        _ if id.starts_with("V_MPEG4") => "mpeg4",
        _ if id.starts_with("A_PCM") => "pcm",
        _ if id.starts_with("A_AAC") => "aac",
        _ => return id.split('/').next().unwrap_or(id).get(2..).unwrap_or_default().to_lowercase(),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn film(name: &str) -> Vec<u8> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name);
        std::fs::read(p).unwrap()
    }

    fn look(b: &[u8], patience: Option<Duration>) -> Option<Table> {
        scan(&mut io::Cursor::new(b), b.len() as u64, patience).unwrap()
    }

    #[test]
    fn a_web_film_lists_its_pictures() {
        let t = look(&film("numbers.webm"), None).unwrap();
        let (v, s) = (t.video.unwrap(), t.sound.unwrap());
        assert_eq!((v.codec.as_str(), v.size, v.times.len()), ("vp9", [96, 64], 60));
        assert!(v.whole && !v.clear && v.stretch == 1.0 && v.times[0] == 0);
        assert_eq!(v.keys, [0, 15, 30, 45]);
        // Thousandths of a second, so they are off by half of one.
        for (i, t) in v.times.iter().enumerate() {
            assert!((ticks::seconds(*t) - i as f64 / 30.0).abs() < 0.0006, "{i}: {t}");
        }
        assert!((ticks::seconds(v.end) - 2.0).abs() < 0.002);
        assert_eq!((s.codec.as_str(), s.rate, s.channels), ("opus", 48_000, 2));
        assert!((ticks::seconds(s.first) + 0.0065).abs() < 1e-6);
    }

    #[test]
    fn one_from_another_program() {
        // H.264 with pictures that wait for later ones, half a second late.
        let v = look(&film("late.mkv"), None).unwrap().video.unwrap();
        assert_eq!((v.codec.as_str(), v.times.len()), ("h264", 60));
        assert!((ticks::seconds(v.times[0]) - 0.5).abs() < 0.0006);
        assert_eq!(v.keys, [0, 15, 30, 45]);
    }

    #[test]
    fn a_very_long_one_is_not_waited_for() {
        // The same second again and again, as a film of many hours.
        let mut b = film("numbers.webm");
        let from = b.windows(4).position(|w| w == [0x1f, 0x43, 0xb6, 0x75]).unwrap();
        // The first mention is only in the list of what is where.
        let to = b.windows(4).rposition(|w| w == [0x1c, 0x53, 0xbb, 0x6b]).unwrap();
        let part = b[from..to].to_vec();
        for _ in 0..20 {
            b.splice(to..to, part.iter().copied());
        }
        let v = look(&b, Some(Duration::ZERO)).unwrap().video.unwrap();
        assert!(!v.whole && v.times.len() < 250, "{}", v.times.len());
        assert_eq!(look(&b, None).unwrap().video.unwrap().times.len(), 60 * 21);
    }

    #[test]
    fn broken_ones_do_not_matter() {
        let all = film("numbers.webm");
        for end in (0..all.len()).step_by(41) {
            look(&all[..end], None);
        }
        let mut x = 99u64;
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
            if let Some(Table { video: Some(v), .. }) = look(&b, None) {
                assert!(v.times.len() < all.len() && v.times.windows(2).all(|w| w[0] <= w[1]));
            }
        }
        assert_eq!(look(b"RIFF\x10\0\0\0AVI LIST", None), None);
        assert_eq!(look(b"", None), None);
    }
}
