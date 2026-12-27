//! The harmony: which notes sound at each moment, with their overtones taken
//! out, and the chord and the key they make.

use rayon::prelude::*;

use super::voices::Note;
use super::{Spectra, Top, tops};
use crate::hear::NAMES;

/// The lowest note looked for (E1) and how many there are up to C7.
pub(crate) const LOW: i32 = 28;
pub(crate) const MANY: usize = 69;
/// Rows of a look: its notes and what sounds above them.
const ROWS: usize = MANY + 24;

/// The tones of a piece over time.
#[derive(Debug, Clone)]
pub(crate) struct Looks {
    pub hop: f64,
    pub tops: Vec<Vec<Top>>,
    pub cents: Option<f64>,
    /// How high its loudest tones are.
    pub most: f32,
}

/// The notes of a stretch: how strongly each one from [`LOW`] on is played.
pub(crate) type Notes = Vec<f32>;

impl Looks {
    pub fn of(x: &[f32], rate: f64) -> Self {
        let s = Spectra::of(x, rate, 0.37, 0.04, 5000.0);
        let all: Vec<Vec<Top>> =
            (0..s.rows()).into_par_iter().map(|r| tops(s.row(r), s.each, 36.0, 2.2)).collect();
        let mut high: Vec<f32> =
            all.iter().filter_map(|r| r.iter().map(|t| t.high).reduce(f32::max)).collect();
        high.sort_by(f32::total_cmp);
        let most = high.get(high.len() * 95 / 100).copied().unwrap_or(0.0).max(1e-9);
        // Where its tones lie between the notes, by all of them.
        let (mut c, mut si, mut w) = (0.0, 0.0, 0.0);
        for t in all.iter().flatten().filter(|t| (45.0..96.0).contains(&t.note)) {
            let turn = std::f64::consts::TAU * f64::from(t.note);
            let v = f64::from(t.high);
            (c, si, w) = (c + v * turn.cos(), si + v * turn.sin(), w + v);
        }
        let agree = (c * c + si * si).sqrt() / w.max(1e-12);
        let cents = (agree > 0.12).then(|| si.atan2(c) / std::f64::consts::TAU * 100.0);
        Self { hop: s.hop, tops: all, cents, most }
    }

    /// The notes played from one moment to another.
    pub fn notes(&self, from: f64, to: f64) -> Notes {
        let shift = self.cents.unwrap_or(0.0) as f32 / 100.0;
        let mut row = [0f32; ROWS];
        let (a, b) =
            ((from / self.hop).ceil().max(0.0) as usize, (to / self.hop).ceil().max(0.0) as usize);
        let b = b.max(a + 1).min(self.tops.len());
        let a = a.min(b.saturating_sub(1));
        let middle = (a + b - 1) as f32 / 2.0;
        let reach = ((b - a) as f32 / 2.0).max(1.0);
        let mut all = 0.0;
        for (i, tops) in self.tops[a..b].iter().enumerate() {
            // What sounds in the middle of the stretch belongs to it alone.
            let w = 1.0 - 0.6 * (((a + i) as f32 - middle) / reach).abs();
            all += w;
            for t in tops {
                let n = (t.note - shift).round() as i32 - LOW;
                if let Some(o) = usize::try_from(n).ok().and_then(|n| row.get_mut(n)) {
                    // Quiet tones count more than their height alone.
                    *o += w * (t.high / self.most).powf(0.7);
                }
            }
        }
        row.iter_mut().for_each(|v| *v /= all.max(1e-6));
        played(&row)
    }

    /// How much the harmony changes at a beat: what sounds in the two beats
    /// before it against the two after it.
    pub fn changes(&self, beats: &[f64], i: usize) -> f64 {
        if i == 0 || i + 1 >= beats.len() {
            return 0.0;
        }
        let step = beats[i + 1] - beats[i];
        // Two beats against two, and four against four.
        let over = |reach: f64| -> f64 {
            let before = self.notes(beats[i] - step * (reach - 0.1), beats[i] - step * 0.1);
            let after = self.notes(beats[i] + step * 0.1, beats[i] + step * (reach - 0.1));
            let (a, b) = (classes(&before), classes(&after));
            let (c, d) = (deep(&before), deep(&after));
            0.7 * (1.0 - alike(&a, &b)) + 0.5 * (1.0 - alike(&c, &d))
        };
        over(2.0) + over(4.0)
    }
}

fn alike(a: &[f32; 12], b: &[f32; 12]) -> f64 {
    let dot =
        |a: &[f32; 12], b: &[f32; 12]| a.iter().zip(b).map(|(x, y)| f64::from(x * y)).sum::<f64>();
    let size = (dot(a, a) * dot(b, b)).sqrt();
    if size < 1e-9 { 1.0 } else { dot(a, b) / size }
}

/// Each note has overtones; finds the notes whose overtones together make
/// what is there, none of them played less than not at all.
fn played(row: &[f32; ROWS]) -> Notes {
    use std::sync::OnceLock;
    const PARTS: usize = 12;
    static SHAPES: OnceLock<(Vec<[f32; ROWS]>, Vec<f32>)> = OnceLock::new();
    let (shapes, both) = SHAPES.get_or_init(|| {
        let shapes: Vec<[f32; ROWS]> = (0..MANY)
            .map(|n| {
                let mut v = [0f32; ROWS];
                for k in 1..=PARTS {
                    let at = n + (12.0 * (k as f64).log2()).round() as usize;
                    if at < ROWS {
                        v[at] += 0.74f32.powi(k as i32 - 1).powf(0.8);
                    }
                }
                v
            })
            .collect();
        let dot =
            |a: &[f32; ROWS], b: &[f32; ROWS]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        let both = (0..MANY * MANY).map(|i| dot(&shapes[i / MANY], &shapes[i % MANY])).collect();
        (shapes, both)
    });
    let want: Vec<f32> =
        shapes.iter().map(|s| s.iter().zip(row).map(|(a, b)| a * b).sum()).collect();
    // Pays a little for each note, so that few explain it.
    let cost = 0.02 * want.iter().copied().fold(0.0, f32::max);
    let mut out = vec![0f32; MANY];
    let mut now = vec![0f32; MANY];
    for _ in 0..40 {
        let mut moved = 0f32;
        for j in 0..MANY {
            let own = both[j * MANY + j];
            let v = (out[j] + (want[j] - cost - now[j]) / own).max(0.0);
            let d = v - out[j];
            if d != 0.0 {
                now.iter_mut().zip(&both[j * MANY..(j + 1) * MANY]).for_each(|(n, b)| *n += d * b);
                out[j] = v;
                moved = moved.max(d.abs());
            }
        }
        if moved < 1e-4 {
            break;
        }
    }
    out
}

/// The notes of the harmony by name, whatever their octave.
pub(crate) fn classes(notes: &[f32]) -> [f32; 12] {
    let mut out = [0f32; 12];
    for (i, v) in notes.iter().enumerate() {
        let n = i as i32 + LOW;
        // Middle notes make the chord; the lowest and the highest say less.
        let w = match n {
            ..=43 => 0.35,
            44..=52 => 0.75,
            53..=76 => 1.0,
            77..=84 => 0.6,
            _ => 0.3,
        };
        out[n.rem_euclid(12) as usize] += w * v;
    }
    out
}

/// The low notes by name.
pub(crate) fn deep(notes: &[f32]) -> [f32; 12] {
    let mut out = [0f32; 12];
    for (i, v) in notes.iter().enumerate().take(28) {
        let w = if i < 17 { 1.0 } else { 1.0 - (i - 17) as f32 / 12.0 };
        out[(i as i32 + LOW).rem_euclid(12) as usize] += w * v;
    }
    out
}

/// A chord and how long it sounds.
#[derive(Debug, Clone, PartialEq)]
pub struct Chord {
    pub from: f64,
    pub to: f64,
    /// `Am7`; empty where no chord is clear.
    pub name: String,
    /// How surely it is this one and no other, from 0 to 1.
    pub sure: f64,
}

impl Chord {
    /// Its root, counted from C.
    pub fn root(&self) -> Option<usize> {
        NAMES.iter().position(|n| *n == self.split().0)
    }

    /// The name of its root and its kind.
    fn split(&self) -> (&str, &str) {
        let at = if self.name.get(1..2) == Some("#") { 2 } else { 1 };
        self.name.split_at_checked(at).unwrap_or(("", ""))
    }

    /// Its notes near the middle of a piano, as MIDI counts them.
    pub fn notes(&self) -> Vec<i32> {
        const KINDS: [(&str, &[i32]); 9] = [
            ("", &[0, 4, 7]),
            ("m", &[0, 3, 7]),
            ("7", &[0, 4, 7, 10]),
            ("m7", &[0, 3, 7, 10]),
            ("maj7", &[0, 4, 7, 11]),
            ("sus4", &[0, 5, 7]),
            ("sus2", &[0, 2, 7]),
            ("dim", &[0, 3, 6]),
            ("5", &[0, 7]),
        ];
        let kind = KINDS.iter().find(|k| k.0 == self.split().1);
        let (Some(root), Some((_, steps))) = (self.root(), kind) else { return Vec::new() };
        steps.iter().map(|s| 53 + (root as i32 + 7) % 12 + s).collect()
    }
}

/// The key of a piece.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub name: String,
    /// How clearly it is that one, from 0 to 1.
    pub sure: f64,
    /// Another one that fits as well.
    pub or: Option<String>,
}

/// The key by its chords, by all notes that sound and by the tune.
pub(crate) fn key(looks: &Looks, cuts: &[f64], chords: &[Chord], tune: &[Note]) -> Option<Key> {
    let steps: Vec<Notes> = cuts.par_windows(2).map(|w| looks.notes(w[0], w[1])).collect();
    let mut notes = [0f64; 12];
    for s in &steps {
        let own = classes(s);
        let size = own.iter().sum::<f32>().max(1e-9);
        notes.iter_mut().zip(own).for_each(|(n, v)| *n += f64::from(v / size.sqrt()));
    }
    // One tone or a fifth belongs to many keys.
    let all = notes.iter().sum::<f64>();
    if all < 1e-6 || notes.iter().filter(|n| **n > all * 0.04).count() < 4 {
        return None;
    }
    let mut sung = [0f64; 12];
    for n in tune {
        sung[n.note.rem_euclid(12) as usize] += n.to - n.from;
    }
    let sang = sung.iter().sum::<f64>().max(1e-9);
    let known: Vec<(usize, &str, f64)> =
        chords.iter().filter_map(|c| Some((c.root()?, c.split().1, c.to - c.from))).collect();
    let long = known.iter().map(|k| k.2).sum::<f64>().max(1e-9);
    // The steps of a scale, and whether the chord on each has a small third;
    // on the fifth step of a minor key both are usual.
    const MAJOR: [(usize, Option<bool>); 7] = [
        (0, Some(false)),
        (2, Some(true)),
        (4, Some(true)),
        (5, Some(false)),
        (7, Some(false)),
        (9, Some(true)),
        (11, Some(true)),
    ];
    const MINOR: [(usize, Option<bool>); 7] = [
        (0, Some(true)),
        (2, Some(true)),
        (3, Some(false)),
        (5, Some(true)),
        (7, None),
        (8, Some(false)),
        (10, Some(false)),
    ];
    let fits = |tonic: usize, scale: &[(usize, Option<bool>); 7]| -> f64 {
        let inside = |v: &[f64; 12]| scale.iter().map(|s| v[(s.0 + tonic) % 12]).sum::<f64>();
        let on = |step: usize| {
            known.iter().filter(|k| k.0 == (tonic + step) % 12).map(|k| k.2).sum::<f64>() / long
        };
        let own = |k: &(usize, &str, f64)| -> f64 {
            let third = scale.iter().find(|s| s.0 == (k.0 + 12 - tonic) % 12);
            let bare = k.1.starts_with(['s', '5']);
            let small = (k.1.starts_with('m') && !k.1.starts_with("maj")) || k.1 == "dim";
            k.2 / long
                * match third {
                    None => -0.8,
                    Some(_) if bare => 0.0,
                    Some((_, third)) if third.is_none_or(|t| t == small) => 0.55,
                    Some(_) => -0.5,
                }
        };
        // The home chord sounds most, and first or last.
        let ends =
            |k: Option<&(usize, &str, f64)>| f64::from(u8::from(k.is_some_and(|k| k.0 == tonic)));
        known.iter().map(own).sum::<f64>()
            + 1.7 * inside(&notes) / all
            + 1.35 * inside(&sung) / sang
            + 1.55 * on(0)
            + 0.43 * on(7)
            + 0.21 * on(5)
            + 0.215 * ends(known.first())
            + 0.065 * ends(known.last())
    };
    let mut all: Vec<(f64, String)> = (0..12)
        .flat_map(|k| {
            [
                (fits(k, &MAJOR), format!("{} major", NAMES[k])),
                (fits(k, &MINOR), format!("{} minor", NAMES[k])),
            ]
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let sure = ((all[0].0 - all[1].0) * 4.0).clamp(0.0, 1.0);
    // Of 35 pieces with a known key all above 0.2 but one were right, and
    // both below it were the key with the same notes.
    let or = (sure < 0.2).then(|| all[1].1.clone());
    Some(Key { name: all[0].1.clone(), sure, or })
}
