//! The sound of a film or a sound file, from its first moment on, as 48 kHz
//! stereo in floats. That is what everything after it works with.
//!
//! Films go through Windows, sound files through `symphonia`, the rest
//! through FFmpeg. Each says when its samples are heard; [`Line`] puts them
//! there: what begins later gets silence in front, what an encoder put
//! before the beginning is left out, holes stay holes.

mod live;
#[cfg(windows)]
mod mf;
mod pipe;
mod resample;
pub(crate) mod stretch;
mod tones;

use std::path::Path;

use bhippi_geom::CommandError;

use crate::reader::{By, Facts, Kind, SoundFacts, is_sound, is_windows, name_of, trouble};
use crate::table;
use crate::ticks;

pub use live::Live;
use resample::Resampler;

/// Samples a second, everywhere.
pub const RATE: u32 = 48_000;

/// Left and right.
pub type Stereo = [f32; 2];

/// Samples that belong together, as a decoder gives them.
struct Packet {
    /// When the first one is heard, in [`ticks`] from the start of the film.
    /// None: right after the one before.
    at: Option<i64>,
    /// Samples a second.
    rate: u32,
    channels: usize,
}

trait Packets: Send {
    /// The next ones, one channel beside the other in `out`. None at the end.
    fn next(&mut self, out: &mut Vec<f32>) -> Option<Packet>;

    /// To this time or a little before it. The next packet says where that
    /// is. None when it cannot.
    fn go(&mut self, at: i64) -> Option<()>;

    /// What is known of it before it is read.
    fn about(&self) -> About;
}

struct About {
    sound: SoundFacts,
    /// In [`ticks`], when the file says so.
    end: Option<i64>,
    by: By,
}

/// What is in a file that holds nothing but sound. One that does not say how
/// long it is is read once to its end.
pub fn look(path: &Path) -> Result<Facts, CommandError> {
    let about = open(path)?.about();
    let end = match about.end.filter(|e| *e > 0) {
        Some(end) => end,
        None => ticks::of(decode(path, |_, _| true)? as i64, RATE),
    };
    Ok(about.facts(end))
}

/// The same when all of it was heard: then its length is known exactly.
pub(crate) fn heard(path: &Path, samples: u64) -> Result<Facts, CommandError> {
    Ok(open(path)?.about().facts(ticks::of(samples as i64, RATE)))
}

impl About {
    fn facts(self, end: i64) -> Facts {
        Facts {
            kind: Kind::Sound,
            size: [0, 0],
            rate: 0.0,
            uneven: false,
            pictures: None,
            end,
            codec: String::new(),
            bits: 0,
            sound: Some(self.sound),
            by: self.by,
        }
    }
}

/// Decodes all of it, a piece at a time, however long it is. `out` gets the
/// samples and how many channels the source has, and says whether to go on.
/// Gives back how many samples there were.
pub fn decode(
    path: &Path,
    mut out: impl FnMut(&[Stereo], usize) -> bool,
) -> Result<u64, CommandError> {
    let mut from = open(path)?;
    let mut line = Line::default();
    let (mut raw, mut all, mut channels) = (Vec::new(), 0u64, 2);
    while let Some(p) = from.next(&mut raw) {
        channels = p.channels;
        line.push(&raw, &p);
        if !line.out.is_empty() {
            all += line.out.len() as u64;
            if !out(&line.out, channels) {
                return Ok(all);
            }
            line.out.clear();
        }
    }
    line.finish();
    if all == 0 && line.out.is_empty() {
        return Err(trouble(
            "no_sound",
            path,
            format!("There is no sound in {}.", name_of(path)),
            "",
        ));
    }
    all += line.out.len() as u64;
    out(&line.out, channels);
    Ok(all)
}

fn open(path: &Path) -> Result<Box<dyn Packets>, CommandError> {
    let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if matches!(end.as_str(), "wav" | "wave" | "ogg" | "oga" | "mp3" | "flac")
        && let Ok(s) = tones::open(path)
    {
        return Ok(s);
    }
    #[cfg(windows)]
    {
        let table = table::read(path).ok().flatten();
        if table.as_ref().is_some_and(|t| t.sound.is_none()) {
            return Err(trouble("no_sound", path, "There is no sound in it.", ""));
        }
        // As with their pictures, or the two would not fit together.
        if table.is_none()
            && !is_sound(path)
            && !is_windows(path)
            && let Ok(p) = pipe::open(path)
        {
            return Ok(Box::new(p));
        }
        if let Ok(s) = mf::open(path, table.as_ref()) {
            return Ok(s);
        }
    }
    pipe::open(path).map(|p| Box::new(p) as Box<dyn Packets>)
}

/// Puts packets in their places, one after the other.
#[derive(Default)]
struct Line {
    /// Where it begins, in [`ticks`].
    begin: i64,
    /// Samples of the source so far, counted from the start of the film.
    at: i64,
    rate: u32,
    change: Option<Resampler>,
    out: Vec<Stereo>,
    /// The present packet as stereo.
    pair: Vec<Stereo>,
}

impl Line {
    fn push(&mut self, raw: &[f32], p: &Packet) {
        if p.rate == 0 || p.channels == 0 {
            return;
        }
        let half = ticks::SECOND / i64::from(p.rate) / 2;
        let fresh = self.rate == 0;
        if fresh {
            self.at = ticks::to(self.begin + half, p.rate);
        }
        if self.rate != p.rate {
            // Another rate in the middle: rare, and only the count changes.
            self.finish();
            if !fresh {
                self.at = (i128::from(self.at) * i128::from(p.rate) / i128::from(self.rate)) as i64;
            }
            self.rate = p.rate;
            self.change = (p.rate != RATE).then(|| Resampler::new(p.rate, RATE));
        }
        self.pair.clear();
        stereo(raw, p.channels, &mut self.pair);
        let mut skip = 0;
        if let Some(at) = p.at {
            let gap = ticks::to(at + half, p.rate) - self.at;
            // Times are rounded; only a real hole counts, or the beginning.
            let small = if fresh || self.at == 0 { 0 } else { i64::from(p.rate) / 50 };
            if gap > small {
                // At most an hour: a wrong time must not fill the disk.
                let gap = gap.min(3_600 * i64::from(p.rate)) as usize;
                let quiet = vec![[0.0; 2]; gap.min(p.rate as usize)];
                let mut left = gap;
                while left > 0 {
                    let n = left.min(quiet.len());
                    self.give(&quiet[..n]);
                    left -= n;
                }
            } else if gap < -small {
                skip = (-gap) as usize;
            }
        }
        let pair = std::mem::take(&mut self.pair);
        if skip < pair.len() {
            self.give(&pair[skip..]);
        }
        self.pair = pair;
    }

    fn give(&mut self, pair: &[Stereo]) {
        self.at += pair.len() as i64;
        match &mut self.change {
            Some(r) => r.push(pair, &mut self.out),
            None => self.out.extend_from_slice(pair),
        }
    }

    fn finish(&mut self) {
        if let Some(r) = &mut self.change {
            r.finish(&mut self.out);
        }
    }
}

/// Any number of channels as two. The middle and the sides go to both, a
/// little quieter, as cinemas' own rules say; the bass channel is left out.
fn stereo(raw: &[f32], channels: usize, out: &mut Vec<Stereo>) {
    const PART: f32 = std::f32::consts::FRAC_1_SQRT_2;
    match channels {
        1 => out.extend(raw.iter().map(|s| [*s; 2])),
        2 => out.extend(raw.as_chunks::<2>().0),
        3 => out.extend(
            raw.as_chunks::<3>()
                .0
                .iter()
                .map(|s| [s[0] + PART * s[2], s[1] + PART * s[2]].map(|v| v / (1.0 + PART))),
        ),
        4 => out.extend(
            raw.as_chunks::<4>()
                .0
                .iter()
                .map(|s| [s[0] + PART * s[2], s[1] + PART * s[3]].map(|v| v / (1.0 + PART))),
        ),
        n => out.extend(raw.chunks_exact(n).map(|s| {
            // Left, right, middle, bass, then sides in pairs.
            let (mut l, mut r) = (s[0] + PART * s[2], s[1] + PART * s[2]);
            let mut most = 1.0 + PART;
            for p in s.get(4..).unwrap_or(&[]).as_chunks::<2>().0 {
                l += PART * p[0];
                r += PART * p[1];
                most += PART;
            }
            [l / most, r / most]
        })),
    }
}

/// A film's sound held open, as while it is played.
#[cfg(test)]
pub(crate) fn held_open(path: &Path) -> Option<impl Sized + use<>> {
    open(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name)
    }

    fn all(path: &Path) -> Vec<Stereo> {
        let mut out = Vec::new();
        let n = decode(path, |s, _| {
            out.extend_from_slice(s);
            true
        });
        assert_eq!(n.unwrap(), out.len() as u64);
        out
    }

    /// Where it becomes loud, after having been quiet.
    fn begins(s: &[Stereo]) -> Vec<usize> {
        let (mut quiet, mut at) = (RATE as usize, Vec::new());
        for (i, s) in s.iter().enumerate() {
            if s[0].abs() > 0.25 {
                if quiet > 4_800 {
                    at.push(i);
                }
                quiet = 0;
            } else {
                quiet += 1;
            }
        }
        at
    }

    /// A tone begins at every full second. Its first loud sample comes 2 or 3
    /// samples later: it starts as a sine does.
    #[test]
    fn sound_is_where_it_belongs() {
        for (name, want) in [
            ("numbers.mp4", vec![0, 48_000]),
            // All of it comes two pictures later. And it does not hide what the
            // encoder put before the beginning, as the others do.
            ("pieces.mp4", vec![679, 51_200]),
            ("late.mp4", vec![0, 48_000]),
            // Windows' Opus begins softly, for the first 6 ms of a file.
            ("numbers.webm", vec![274, 48_000]),
            ("opus.mp4", vec![274, 48_000]),
            ("late.mkv", vec![0, 48_000]),
            ("sound.m4a", vec![0, 48_000]),
            ("tv.mov", vec![0, 48_000]),
            // Cut at 0.7 s: the next full second is 0.3 s away.
            ("cut.mp4", vec![14_400]),
        ] {
            let s = all(&film(name));
            let got = begins(&s);
            assert_eq!(got.len(), want.len(), "{name}: {got:?}");
            for (g, w) in got.iter().zip(&want) {
                // Codecs smear a beginning over a few samples.
                assert!((*g as i64 - *w as i64).abs() <= 60, "{name}: {got:?}, wanted {want:?}");
            }
            let long = s.len() as f64 / f64::from(RATE);
            let end = if name == "cut.mp4" { 1.3 } else { 2.03 };
            assert!((long - end).abs() < 0.09, "{name}: {long} s");
            // Both sides play the same, but for the noise a codec puts in.
            let sum = |f: fn(&Stereo) -> f32| s.iter().map(|s| f(s).powi(2)).sum::<f32>();
            let apart = (sum(|s| s[0] - s[1]) / sum(|s| s[0])).sqrt();
            assert!(apart < 0.1, "{name}: the sides differ by {apart}");
        }
    }

    #[test]
    fn a_file_with_only_sound_says_what_it_is() {
        let f = look(&film("sound.m4a")).unwrap();
        let s = f.sound.unwrap();
        assert_eq!((f.kind, s.codec.as_str(), s.rate, s.channels), (Kind::Sound, "AAC", 48_000, 2));
        assert!((ticks::seconds(f.end) - 2.0).abs() < 0.09);
        // A WAV as recorders write them: one channel, 44,100 numbers a second.
        let (rate, long) = (44_100u32, 66_150u32);
        let mut b = b"RIFF".to_vec();
        b.extend((36 + long * 2).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1u16, 1].iter().flat_map(|n| n.to_le_bytes()));
        b.extend([rate, rate * 2].iter().flat_map(|n| n.to_le_bytes()));
        b.extend([2u16, 16].iter().flat_map(|n| n.to_le_bytes()));
        b.extend(b"data");
        b.extend((long * 2).to_le_bytes());
        b.extend((0..long).flat_map(|i| (((i % 100) as i16 - 50) * 300).to_le_bytes()));
        let path = std::env::temp_dir().join(format!("bhippi-look-{}.wav", std::process::id()));
        std::fs::write(&path, b).unwrap();
        let f = look(&path);
        let samples = decode(&path, |_, _| true).unwrap();
        let exact = heard(&path, samples).unwrap().end;
        let _ = std::fs::remove_file(&path);
        let f = f.unwrap();
        let s = f.sound.unwrap();
        assert_eq!((s.codec.as_str(), s.rate, s.channels), ("PCM", rate, 1));
        assert_eq!(f.end, ticks::SECOND * 3 / 2);
        assert!((exact - f.end).abs() < ticks::SECOND / 1_000, "{exact}");
    }

    #[test]
    fn films_without_sound_say_so() {
        for name in ["ten.mp4", "uneven.mp4"] {
            assert_eq!(decode(&film(name), |_, _| true).unwrap_err().code, "no_sound", "{name}");
        }
    }

    /// Read from anywhere it is the same as read from the front.
    #[test]
    fn any_place_has_its_sound() {
        let mut names: Vec<_> = std::fs::read_dir(film("")).unwrap().flatten().collect();
        names.sort_by_key(|e| e.file_name());
        let mut tried = 0;
        for e in names {
            let name = e.file_name().to_string_lossy().into_owned();
            let sounds = open(&e.path()).is_ok();
            if name.ends_with(".py") || !sounds {
                continue;
            }
            let all = all(&e.path());
            let mut live = Live::new(&e.path());
            let end = all.len() as i64;
            let mut worst = 0f32;
            // On, back, far back, over the end, and on in small steps.
            let places = [0.0, 0.4, 0.42, 0.1, 0.7, 0.05, 0.99, 0.5, 0.51, 0.52];
            for (i, part) in places.into_iter().enumerate() {
                let from = (end as f64 * part) as i64 - 3;
                let mut out = vec![[9.0; 2]; 2_000];
                live.read(from, &mut out);
                for (k, s) in out.iter().enumerate() {
                    let at = from + k as i64;
                    let want =
                        usize::try_from(at).ok().and_then(|i| all.get(i)).unwrap_or(&[0.0; 2]);
                    worst = worst.max((s[0] - want[0]).abs());
                    assert!(
                        (s[0] - want[0]).abs() < 0.02,
                        "{name}, place {i}, {at}: {s:?} {want:?}"
                    );
                }
            }
            tried += 1;
            println!("{name}: {worst}");
        }
        assert!(tried >= 8, "{tried}");
        let mut out = vec![[1.0; 2]; 10];
        Live::new(&film("make.py")).read(5, &mut out);
        assert_eq!(out, [[0.0; 2]; 10], "nothing to hear: quiet");
    }

    #[test]
    fn holes_stay_holes() {
        let mut line = Line::default();
        let p = |ms: i64| Packet { at: Some(ticks::of(ms, 1000)), rate: RATE, channels: 1 };
        // 10 ms at 20 ms, 10 ms right after, then a hole of 170 ms.
        for ms in [20, 30, 210] {
            line.push(&[0.5; 480], &p(ms));
        }
        let loud = |from: usize, to: usize| line.out[from..to].iter().all(|s| s[0] == 0.5);
        let quiet = |from: usize, to: usize| line.out[from..to].iter().all(|s| s[0] == 0.0);
        assert_eq!(line.out.len(), 220 * 48);
        assert!(quiet(0, 960) && loud(960, 1920) && quiet(1920, 10_080) && loud(10_080, 10_560));
        // A time that is off by a hair is only rounded.
        let mut line = Line::default();
        for ms in [0, 11, 19] {
            line.push(&[0.5; 480], &p(ms));
        }
        assert_eq!(line.out.len(), 1440);
        // What comes before the beginning is left out.
        let mut line = Line::default();
        line.push(&[0.25; 480], &p(-20));
        line.push(&[0.5; 480], &p(-5));
        assert_eq!((line.out.len(), line.out[0]), (240, [0.5; 2]));
    }

    #[test]
    fn many_channels_become_two() {
        let mut out = Vec::new();
        stereo(&[1.0, 0.0, 0.0, 9.0, 0.0, 0.0], 6, &mut out);
        stereo(&[0.0, 0.0, 1.0, 9.0, 0.0, 0.0], 6, &mut out);
        stereo(&[1.0, 1.0, 1.0, 0.0, 1.0, 1.0], 6, &mut out);
        assert!(out[0][0] > 0.4 && out[0][1] == 0.0);
        assert!((out[1][0] - out[1][1]).abs() < 1e-6 && out[1][0] > 0.28);
        assert!((out[2][0] - 1.0).abs() < 1e-6, "never louder than it can be: {out:?}");
        assert!(out.iter().flatten().all(|v| *v <= 1.0), "no bass: {out:?}");
    }
}
