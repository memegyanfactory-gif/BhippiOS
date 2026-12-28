//! What a musician hears in a piece: its beats and bars, whether it swings,
//! its key, the chord under each beat, the bass, the tune on top and its
//! parts. All of it is worked out from the sound itself, without a trained
//! model, and every answer says how sure it is.

mod beat;
mod chord;
mod form;
mod harmony;
mod keep;
mod tones;
mod voices;

use rayon::prelude::*;

pub use beat::Pulse;
pub use chord::{Chord, Key};
pub use form::Part;
pub use voices::Note;

use crate::hear::{Fft, NAMES, window};

/// Samples a second that are enough for music, about.
pub const RATE: f64 = 22_050.0;

/// Magnitudes of a sound over time; the middle of row `i` is at `i * hop`.
pub(crate) struct Spectra {
    pub hop: f64,
    /// Hertz from one bin to the next.
    pub each: f64,
    pub bins: usize,
    pub v: Vec<f32>,
}

impl Spectra {
    /// Looks through a window of about so many seconds, up to `top` hertz.
    pub fn of(x: &[f32], rate: f64, seconds: f64, hop: f64, top: f64) -> Self {
        let n = (rate * seconds * 0.71).max(64.0) as usize;
        let n = n.next_power_of_two();
        let (fft, shape) = (Fft::new(n), window(n));
        let each = rate / n as f64;
        let bins = ((top / each).ceil() as usize + 2).min(n / 2 + 1);
        let rows = (x.len() as f64 / rate / hop).ceil() as usize + 1;
        let mut v = vec![0f32; rows * bins];
        let part = |row: usize| -> Vec<f32> {
            let first = (row as f64 * hop * rate).round() as i64 - n as i64 / 2;
            (first..first + n as i64)
                .map(|i| usize::try_from(i).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0))
                .collect()
        };
        v.par_chunks_mut(2 * bins).enumerate().for_each(|(i, out)| {
            let mut two = [Vec::new(), Vec::new()];
            fft.powers(&part(2 * i), &part(2 * i + 1), &shape, &mut two);
            for (o, p) in out.chunks_mut(bins).zip(&two) {
                o.iter_mut().zip(p).for_each(|(o, p)| *o = p.sqrt());
            }
        });
        Self { hop, each, bins, v }
    }

    pub fn rows(&self) -> usize {
        self.v.len() / self.bins
    }

    pub fn row(&self, i: usize) -> &[f32] {
        &self.v[i * self.bins..(i + 1) * self.bins]
    }
}

/// A single tone in one look: its place in half tones as MIDI counts them,
/// and how high its wave is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Top {
    pub note: f32,
    pub high: f32,
}

/// The sharp tops of a row that stand out of what lies beside them.
pub(crate) fn tops(row: &[f32], each: f64, from: f64, stands: f32) -> Vec<Top> {
    let n = row.len();
    let mut out = Vec::new();
    let most = row.iter().copied().fold(0f32, f32::max);
    if most < 1e-6 {
        return out;
    }
    let mut near: Vec<f32> = Vec::with_capacity(64);
    for i in ((from / each) as usize).max(2)..n - 1 {
        let p = row[i];
        if p < most * 0.001 || p < row[i - 1] || p <= row[i + 1] {
            continue;
        }
        let wide = (i / 10).clamp(9, 40);
        near.clear();
        near.extend(
            (i.saturating_sub(wide)..(i + wide + 1).min(n))
                .filter(|k| k.abs_diff(i) > 2)
                .map(|k| row[k]),
        );
        let half = near.len() / 2;
        let ground = *near.select_nth_unstable_by(half, f32::total_cmp).1;
        if p < ground * stands {
            continue;
        }
        let [a, b, c] = [row[i - 1], p, row[i + 1]].map(|v| f64::from(v.max(1e-12)).ln());
        let off = ((a - c) / (2.0 * (a - 2.0 * b + c)).min(-1e-9)).clamp(-0.5, 0.5);
        let high = (b - (a - c) * off / 4.0).exp() as f32 - ground;
        let hz = (i as f64 + off) * each;
        out.push(Top { note: crate::hear::note_of(hz) as f32, high });
    }
    out
}

/// The mean over a stretch round each place, by running sums.
pub(crate) fn round_about(v: &[f32], reach: usize) -> Vec<f32> {
    let mut sums = Vec::with_capacity(v.len() + 1);
    let mut sum = 0f64;
    sums.push(0.0);
    for x in v {
        sum += f64::from(*x);
        sums.push(sum);
    }
    (0..v.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(reach), (i + reach + 1).min(v.len()));
            ((sums[b] - sums[a]) / (b - a) as f64) as f32
        })
        .collect()
}

/// A piece of music, written down. All times are seconds from its beginning.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    pub seconds: f64,
    pub pulse: Pulse,
    pub key: Option<Key>,
    /// Hundredths of a half tone above A = 440 Hz, when its tones agree.
    pub cents: Option<f64>,
    pub chords: Vec<Chord>,
    pub bass: Vec<Note>,
    pub tune: Vec<Note>,
    pub parts: Vec<Part>,
    /// Its tones over time, kept for a picture of its notes.
    looks: Option<chord::Looks>,
}

impl Piece {
    /// Listens to a piece: what its two channels have in common, and what
    /// they do not (half their difference; nothing for one channel). `bpm`
    /// and `per_bar` may be given when they are known.
    pub fn of(
        middle: &[f32],
        sides: &[f32],
        rate: f64,
        bpm: Option<f64>,
        per_bar: Option<usize>,
    ) -> Self {
        let seconds = middle.len() as f64 / rate;
        // Channels that are each other's opposite have nothing in common.
        let size = |x: &[f32]| x.iter().map(|v| f64::from(v * v)).sum::<f64>();
        let none = vec![0.0; if size(middle) < 0.01 * size(sides) { sides.len() } else { 0 }];
        let (middle, sides) = if none.is_empty() { (middle, sides) } else { (sides, &none[..]) };
        let heard = beat::Begins::of(middle, rate);
        let tones = tones::Tones::of(middle, sides, rate);
        let notes = chord::Looks { cents: tones.cents, ..chord::Looks::of(middle, rate) };
        let mut out = Self {
            seconds,
            cents: tones.cents,
            pulse: beat::beats(&heard, bpm),
            ..Self::default()
        };
        let (bass, played) = voices::bass(&tones);
        out.bass = bass;
        out.pulse.count(&heard, &notes, per_bar, |edges| harmony::fits(&tones, &played, edges));
        let edges = out.pulse.edges(seconds);
        out.chords = harmony::chords(&tones, &played, &edges);
        // The tune stands out better once the harmony under it is known.
        out.tune = voices::tune(&tones, &voices::combs(&tones, middle, sides, rate), &out.chords);
        // Tones that lie anywhere between the notes, as of a clock or of
        // steps, are in no key.
        out.key = tones.cents.and_then(|_| chord::key(&notes, &edges, &out.chords, &out.tune));
        out.parts = form::parts(middle, rate, &heard, &out.pulse, seconds);
        out.looks = Some(notes);
        out
    }

    /// Whether it has a beat one can count. Speech, rain, steps and typing
    /// come to 0.02 to 0.07, songs to 0.17 and more; in a short piece more
    /// comes again by chance.
    pub fn has_beat(&self) -> bool {
        let n = self.pulse.beats.len();
        n >= 8 && self.pulse.clear > 0.11 + 0.9 / n as f64 && self.pulse.steady > 0.5
    }

    /// How a note is written in its key: E flat major has no D sharp.
    pub fn flats(&self) -> bool {
        const MAJOR: [&str; 5] = ["F", "A#", "D#", "G#", "C#"];
        const MINOR: [&str; 6] = ["D", "G", "C", "F", "A#", "D#"];
        let split = self.key.as_ref().and_then(|k| k.name.split_once(' '));
        split.is_some_and(
            |(n, kind)| if kind == "minor" { MINOR.contains(&n) } else { MAJOR.contains(&n) },
        )
    }

    /// A name such as `D#`, `D#m7`, `D#4` or `D# major` as it is written in
    /// this key.
    pub fn spelled(&self, name: &str) -> String {
        const FLAT: [(&str, &str); 5] =
            [("C#", "Db"), ("D#", "Eb"), ("F#", "Gb"), ("G#", "Ab"), ("A#", "Bb")];
        let flat = FLAT.iter().find(|(s, _)| self.flats() && name.starts_with(s));
        flat.map_or_else(|| name.into(), |(s, f)| format!("{f}{}", &name[s.len()..]))
    }

    /// The major or minor key with the same notes, spelled as this one.
    pub fn sister(&self) -> Option<String> {
        let (n, kind) = self.key.as_ref()?.name.split_once(' ')?;
        let i = NAMES.iter().position(|x| *x == n)?;
        let (i, kind) = if kind == "minor" { (i + 3, "major") } else { (i + 9, "minor") };
        Some(self.spelled(&format!("{} {kind}", NAMES[i % 12])))
    }

    /// What it is part of at a moment: the last of a row that has begun and
    /// not ended.
    fn at<T>(row: &[T], t: f64, span: impl Fn(&T) -> (f64, f64)) -> Option<&T> {
        row.iter().rev().find(|x| span(x).0 <= t && t < span(x).1)
    }

    /// How strongly each note of a range sounds in each of so many equal
    /// steps, from a moment on.
    pub fn sounding(
        &self,
        from: f64,
        long: f64,
        steps: usize,
        notes: std::ops::Range<i32>,
    ) -> Vec<Vec<f32>> {
        let Some(looks) = &self.looks else { return vec![vec![0.0; notes.len()]; steps] };
        let each = long / steps.max(1) as f64;
        let one = |i: usize| -> Vec<f32> {
            let (a, b) = (from + i as f64 * each, from + (i + 1) as f64 * each);
            if a < 0.0 || a >= self.seconds {
                return vec![0.0; notes.len()];
            }
            let v = looks.notes(a, b);
            notes
                .clone()
                .map(|n| {
                    usize::try_from(n - chord::LOW)
                        .ok()
                        .and_then(|k| v.get(k))
                        .copied()
                        .unwrap_or(0.0)
                })
                .collect()
        };
        (0..steps).into_par_iter().map(one).collect()
    }

    pub fn chord_at(&self, t: f64) -> Option<&Chord> {
        Self::at(&self.chords, t, |c| (c.from, c.to)).filter(|c| !c.name.is_empty())
    }
}
