//! What a musician would write down of a piece: its bars, and in each how
//! loud it is, its chord, the notes that sound and the tune on top.

use crate::hear::{Heard, NAMES, NOTE_ONE, NOTES, lufs, note_word};

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Seconds from the beginning of the part.
    pub at: f64,
    pub lufs: f64,
    /// Empty where no chord is clear.
    pub chord: String,
    /// The strongest notes, strongest first.
    pub notes: Vec<String>,
    /// The highest clear note of each half beat; `-` where there is none.
    pub tune: Vec<String>,
}

/// The chords that are told apart, by their notes above the lowest.
const CHORDS: [(&str, &[usize]); 8] = [
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("5", &[0, 7]),
    ("sus4", &[0, 5, 7]),
    ("sus2", &[0, 2, 7]),
    ("dim", &[0, 3, 6]),
    ("m7", &[0, 3, 7, 10]),
    ("7", &[0, 4, 7, 10]),
];

/// The chord of a set of notes, by how well it covers them.
pub fn chord(notes: &[f32]) -> Option<String> {
    let mut each = [0f64; 12];
    let mut low = [0f64; 12];
    for (i, p) in notes.iter().enumerate() {
        let (k, v) = (i % 12, f64::from(*p).sqrt());
        each[k] += v;
        low[k] += if i < 30 { v } else { 0.0 };
    }
    let size = |v: &[f64; 12]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let (all, deep) = (size(&each), size(&low).max(1e-12));
    if all < 1e-5 {
        return None;
    }
    let mut best = (0.0, String::new());
    for root in 0..12 {
        for (name, steps) in CHORDS {
            let own: f64 = steps.iter().map(|s| each[(root + s) % 12]).sum();
            // Four notes must earn their fourth one, and the lowest note is
            // most often the one a chord is named by.
            let fit = own / (all * (steps.len() as f64).sqrt()) - if steps.len() > 3 { 0.04 } else { 0.0 } + 0.05 * low[root] / deep;
            if fit > best.0 {
                best = (fit, format!("{}{name}", NAMES[root]));
            }
        }
    }
    (best.0 > 0.72).then_some(best.1)
}

/// The note on top: the strongest in the upper middle, helped by its own
/// overtones.
fn top(notes: &[f32]) -> Option<usize> {
    let at = |i: usize| notes.get(i).copied().unwrap_or(0.0).sqrt();
    let all = notes.iter().map(|p| p.sqrt()).fold(0.0, f32::max);
    let score = |i: usize| at(i) + 0.5 * at(i + 12) + 0.33 * at(i + 19);
    // From D4 up to C7.
    let best = (38..=72).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    (at(best) > all * 0.12 && all > 1e-5).then_some(best)
}

/// Reads the bars of a piece, given its beats a minute, its first beat and
/// how many beats a bar has.
pub fn bars(h: &Heard, bpm: f64, first: f64, beats: usize) -> Vec<Bar> {
    let beat = 60.0 / bpm;
    let long = beat * beats as f64;
    if long <= 0.0 || h.notes.is_empty() {
        return Vec::new();
    }
    // A bar begins on the beat at which most begins, and the chord changes.
    let news = h.news();
    let sum = |a: f64, b: f64| -> [f32; NOTES] {
        let mut out = [0f32; NOTES];
        let (a, b) = ((a / h.notes_hop).ceil().max(0.0) as usize, (b / h.notes_hop).ceil().max(0.0) as usize);
        for row in &h.notes[a.min(h.notes.len() - 1)..b.clamp(a + 1, h.notes.len().max(a + 1)).min(h.notes.len())] {
            out.iter_mut().zip(row).for_each(|(o, p)| *o += p);
        }
        out
    };
    // The tune changes on every beat; the bass and the chord under it do not.
    let changes = |at: f64| -> Option<f64> {
        const UNDER: usize = 36;
        if at < beat || at + beat > h.seconds {
            return None;
        }
        let (a, b) = (sum(at - beat * 0.9, at - 0.1), sum(at + 0.1, at + beat * 0.9));
        let size = |v: &[f32]| v.iter().sum::<f32>().sqrt();
        let (a, b) = (&a[..UNDER], &b[..UNDER]);
        let both: f32 = a.iter().zip(b).map(|(x, y)| (x * y).sqrt()).sum();
        let all = size(a) * size(b);
        (all > 1e-9).then(|| 1.0 - f64::from(both / all))
    };
    let strong = |at: f64| -> f64 {
        let i = (at / h.hop) as usize;
        news.get(i.saturating_sub(2)..(i + 4).min(news.len())).map_or(0.0, |v| v.iter().copied().fold(0.0, f64::max))
    };
    let usual = news.iter().copied().fold(0.0, f64::max).max(1e-9);
    let start = (0..beats)
        .map(|k| {
            let from = first + k as f64 * beat;
            let many = ((h.seconds - from) / long).ceil().clamp(1.0, 64.0) as usize;
            let points = || (0..many).map(|m| from + m as f64 * long);
            let changed: Vec<f64> = points().filter_map(&changes).collect();
            let change = changed.iter().sum::<f64>() / changed.len().max(1) as f64;
            let begins = points().map(&strong).sum::<f64>() / (usual * many as f64);
            (begins + 1.5 * change, from)
        })
        .fold((f64::MIN, first), |a, b| if b.0 > a.0 + 0.03 { b } else { a })
        .1;
    let mut out = Vec::new();
    // What sounds before the first full bar belongs to one of its own.
    let mut at = if start > beat * 0.75 { start - long } else { start };
    while at + long * 0.5 < h.seconds {
        let (a, b) = (at.max(0.0), (at + long).min(h.seconds));
        let part = h.close.get((a * 100.0) as usize..((b * 100.0) as usize).min(h.close.len())).unwrap_or(&[]);
        let power = part.iter().map(|p| f64::from(*p)).sum::<f64>() / part.len().max(1) as f64;
        let notes = sum(a, b);
        let mut order: Vec<usize> = (0..NOTES).filter(|i| notes[*i] > 0.0).collect();
        order.sort_by(|x, y| notes[*y].total_cmp(&notes[*x]));
        let most = order.first().map_or(0.0, |i| notes[*i]);
        let name = |i: usize| note_word(i as i32 + NOTE_ONE);
        let tune = (0..beats * 2)
            .map(|k| {
                let from = at + k as f64 * beat / 2.0;
                if from < -1e-6 || from >= h.seconds { None } else { top(&sum(from + 0.03, from + beat / 2.0)) }
            })
            .map(|t| t.map_or("-".into(), name))
            .collect();
        out.push(Bar {
            at: a,
            lufs: lufs(power),
            chord: chord(&notes).unwrap_or_default(),
            notes: order.into_iter().filter(|i| notes[*i] > most * 0.01).take(5).map(name).collect(),
            tune,
        });
        at += long;
    }
    out
}

/// By how many hundredths of a half tone a piece lies above A = 440 Hz.
pub fn tuning(h: &Heard) -> Option<f64> {
    let (mut c, mut s, mut all) = (0.0, 0.0, 0.0);
    for t in h.tones(40).iter().filter(|t| (100.0..4000.0).contains(&t.hz)) {
        let n = crate::hear::note_of(t.hz);
        let turn = std::f64::consts::TAU * (n - n.round());
        let weight = 10f64.powf(t.db / 20.0);
        (c, s, all) = (c + weight * turn.cos(), s + weight * turn.sin(), all + weight);
    }
    // Only when its tones agree.
    (all > 0.0 && (c * c + s * s).sqrt() / all > 0.7).then(|| s.atan2(c) / std::f64::consts::TAU * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn bars_chords_and_the_tune_are_read() {
        // 120 beats a minute, four in a bar, from 0.25 s on: Am, F, C, G; the
        // tune climbs over it in half beats.
        let hz = |n: i32| crate::hear::note_hz(n);
        let chords = [[45, 60, 64], [41, 60, 57], [48, 55, 64], [43, 59, 62]];
        let tune = [[69, 72, 76, 72], [77, 72, 69, 72], [79, 76, 72, 76], [74, 71, 74, 79]];
        let v: Vec<[f32; 2]> = (0..48000 * 8 + 12000)
            .map(|i| {
                let t = f64::from(i) / 48000.0 - 0.25;
                if t < 0.0 {
                    return [0.0; 2];
                }
                let (bar, beat) = ((t / 2.0) as usize % 4, (t % 2.0) / 0.5);
                let since = t % 0.5;
                let voice = |n: i32, on: f64, high: f64| {
                    let f = hz(n);
                    (0..4).map(|k| (TAU * f * f64::from(k + 1) * t).sin() * 0.5f64.powi(k)).sum::<f64>() * (-on * 2.0).exp() * high
                };
                let own: f64 = chords[bar].iter().map(|n| voice(*n, t % 2.0, 0.08)).sum();
                [(own + voice(tune[bar][beat as usize], since, 0.12)) as f32; 2]
            })
            .collect();
        let h = Heard::samples(48000.0, &v);
        let (bpm, _, first) = h.tempo().unwrap();
        assert!((bpm - 120.0).abs() < 0.5, "{bpm}");
        let b = bars(&h, bpm, first, 4);
        assert!((b[0].at - 0.25).abs() < 0.03 && b.len() == 4, "{first} {b:?}");
        let chords: Vec<&str> = b.iter().map(|b| b.chord.as_str()).collect();
        assert_eq!(chords, ["Am", "F", "C", "G"], "{b:#?}");
        let want = [["A4", "C5", "E5", "C5"], ["F5", "C5", "A4", "C5"], ["G5", "E5", "C5", "E5"], ["D5", "B4", "D5", "G5"]];
        let right = (0..16).filter(|i| b[i / 4].tune[i % 4 * 2] == want[i / 4][i % 4]).count();
        assert!(right >= 14, "{right} of 16: {b:#?}");
        assert!(tuning(&h).unwrap().abs() < 3.0, "{:?}", tuning(&h));
    }

    #[test]
    fn a_piece_that_is_tuned_higher_is_noticed() {
        let v: Vec<[f32; 2]> =
            (0..96000).map(|i| [[446.0, 557.5, 669.0].iter().map(|f| (TAU * f * f64::from(i) / 48000.0).sin() * 0.2).sum::<f64>() as f32; 2]).collect();
        let t = tuning(&Heard::samples(48000.0, &v)).unwrap();
        assert!((18.0..28.0).contains(&t), "{t}");
        assert_eq!(chord(&[0.0; NOTES]), None);
    }
}
