//! One voice of a piece followed from look to look: the bass below, and the
//! tune in what is left when the backing is taken away.

use rayon::prelude::*;

use super::chord::Chord;
use super::tones::{NOTES, Row, Tones, part_of};
use crate::hear::{Fft, window};

/// A note of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    pub from: f64,
    pub to: f64,
    /// As MIDI counts them.
    pub note: i32,
    /// How far it stands out, from 0 to 1.
    pub sure: f64,
}

/// The best way through scores of each look: `cost(a, b)` is what going from
/// state `a` to `b` takes.
fn way(scores: &[Vec<f32>], cost: impl Fn(usize, usize) -> f32) -> Vec<usize> {
    let Some(first) = scores.first() else { return Vec::new() };
    let n = first.len();
    let costs: Vec<f32> =
        (0..n * n).map(|i| if i / n == i % n { 0.0 } else { cost(i / n, i % n) }).collect();
    let mut sum = first.clone();
    let mut back: Vec<Vec<u16>> = Vec::with_capacity(scores.len());
    for row in &scores[1..] {
        let mut from = vec![0u16; n];
        let mut next = vec![f32::MIN; n];
        for a in 0..n {
            for b in 0..n {
                let v = sum[a] - costs[a * n + b];
                if v > next[b] {
                    (next[b], from[b]) = (v, a as u16);
                }
            }
        }
        next.iter_mut().zip(row).for_each(|(n, r)| *n += r);
        sum = next;
        back.push(from);
    }
    let mut at = (0..n).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
    let mut out = vec![at; scores.len()];
    for i in (0..back.len()).rev() {
        at = usize::from(back[i][at]);
        out[i] = at;
    }
    out
}

/// Runs of the same state as notes: state `k` is note `low + k`, the last one
/// is silence.
fn notes(
    way: &[usize],
    low: i32,
    rest: usize,
    least: usize,
    hop: f64,
    scores: &[Vec<f32>],
) -> Vec<Note> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < way.len() {
        let end = (i..way.len()).find(|j| way[*j] != way[i]).unwrap_or(way.len());
        if way[i] != rest && end - i >= least {
            let sure = scores[i..end].iter().map(|r| r[way[i]]).sum::<f32>() / (end - i) as f32;
            let at = |k: usize| ((k as f64 - 0.5) * hop).max(0.0);
            out.push(Note {
                from: at(i),
                to: at(end),
                note: low + way[i] as i32,
                sure: f64::from(sure.min(1.0)),
            });
        }
        i = end;
    }
    out
}

/// The bass, and which note it plays at each look (0: none).
pub(crate) fn bass(t: &Tones) -> (Vec<Note>, Vec<u8>) {
    const LOW: usize = 26;
    const MANY: usize = 29;
    let mut tops: Vec<f32> =
        t.all.iter().map(|r| r[LOW..LOW + MANY].iter().copied().fold(0.0, f32::max)).collect();
    let scale = part_of(&mut tops, 0.87).max(1e-6);
    let score = |(all, near): (&Row, &Row)| -> Vec<f32> {
        let x = |n: usize| (0.48 * all[n] + 0.52 * near[n]) / scale;
        let sum = all[25..52].iter().sum::<f32>() + 1e-7;
        let one = |n: usize| {
            // A drum's deep sweep has no overtones; a tone has.
            let mut s = x(n).powf(0.8)
                * (1.0 + 0.5 * (2.0 * x(n + 12)).min(1.0) + 0.35 * (4.0 * x(n + 19)).min(1.0));
            s *= if n >= 51 {
                0.45
            } else if n >= 45 {
                0.83
            } else {
                1.0
            };
            s *= 1.0 - 0.7 * (2.0 * x(n - 12)).min(1.0);
            s *= (all[n] / sum * 4.0).min(1.0).sqrt();
            s.min(2.0)
        };
        (LOW..LOW + MANY).map(one).chain([0.15]).collect()
    };
    let scores: Vec<Vec<f32>> = t.all.par_iter().zip(&t.near).map(score).collect();
    let found = way(&scores, |a, b| {
        if a == MANY || b == MANY {
            1.6
        } else if a.abs_diff(b) <= 1 {
            3.0
        } else {
            2.3
        }
    });
    let seq = found.iter().map(|k| if *k == MANY { 0 } else { (LOW + k) as u8 }).collect();
    (notes(&found, LOW as i32, MANY, 5, t.hop, &scores), seq)
}

/// The lowest note of a tune and how many there are.
const LOW: usize = 50;
const MANY: usize = 36;

/// The tune: the strongest line in the middle of the sound that is not part
/// of what always sounds under the same chord. `fine` is from [`combs`].
pub(crate) fn tune(t: &Tones, fine: &[Vec<f32>], chords: &[Chord]) -> Vec<Note> {
    let rows = t.all.len();
    // What usually sounds when a chord with this root does.
    let mut root = vec![12usize; rows];
    for c in chords {
        if let Some(r) = c.root() {
            let (a, b) = ((c.from / t.hop).round() as usize, (c.to / t.hop).round() as usize);
            root[a.min(rows)..b.min(rows)].fill(r);
        }
    }
    let backing = |r: usize| -> Row {
        let own: Vec<usize> = (0..rows).filter(|i| root[*i] == r).collect();
        let mut out = [0f32; NOTES];
        if own.len() > 20 {
            let share = if own.len() > 190 { 0.52 } else { 0.32 };
            for (n, o) in out.iter_mut().enumerate() {
                *o = part_of(&mut own.iter().map(|i| t.all[*i][n]).collect::<Vec<f32>>(), share);
            }
        }
        out
    };
    let mut base: Vec<Row> = (0..12).into_par_iter().map(backing).collect();
    base.push([0.0; NOTES]);
    let one = |i: usize| -> Vec<f32> {
        let mut r = [0f32; NOTES];
        for (n, o) in r.iter_mut().enumerate() {
            let own = (0.64 * t.all[i][n] + 0.36 * t.near[i][n])
                * (1.0 - 0.68 * t.side[i][n] / (t.all[i][n] + 1e-8)).max(0.48);
            *o = (own - 0.89 * base[root[i]][n]).max(0.12 * own);
        }
        let ground = 0.55 * part_of(&mut r[70..97].to_vec(), 0.5);
        r.iter_mut().for_each(|v| *v = (*v - ground).max(0.0));
        let band = |n: usize| r[n] + 0.26 * (r[n - 1] + r[n + 1]);
        let one = |n: usize| {
            let [a, b, c, d, e] = [0, 12, 19, 24, 28].map(|k| band(n + k));
            let s = 0.7 * a
                + 0.48 * b
                + 0.65 * c
                + 0.32 * d
                + 0.15 * e
                + 0.9 * (a * (b + c)).sqrt()
                + 0.7 * (c * (b + d)).sqrt();
            // A tone whose octave is far stronger is the one below it.
            s * ((n as f32 - 46.0) / 16.0).clamp(0.28, 1.0)
                * (0.4 + 0.6 * ((a + c) / (b + 1e-5) * 2.0).min(1.0))
        };
        (LOW..LOW + MANY).map(one).collect()
    };
    let mut scores: Vec<Vec<f32>> = (0..rows).into_par_iter().map(one).collect();
    evened(&mut scores);
    // In a dense piece the short looks tell more.
    let mix = ((t.dense - 75.0) / 180.0).clamp(0.22, 0.76) as f32;
    for (s, f) in scores.iter_mut().zip(fine) {
        s.iter_mut().zip(f).for_each(|(s, f)| *s = (1.0 - mix) * *s + mix * f);
    }
    // A tune keeps to its height.
    let best =
        |r: &Vec<f32>| (0..MANY).max_by(|a, b| r[*a].total_cmp(&r[*b])).map(|k| (r[k], k as f32));
    let mut high: Vec<f32> =
        scores.iter().filter_map(best).filter(|b| b.0 > 0.55).map(|b| b.1).collect();
    let usual = if high.is_empty() { 15.0 } else { part_of(&mut high, 0.5) };
    for s in &mut scores {
        for (k, v) in s.iter_mut().enumerate() {
            *v = (*v * (1.31 - 0.035 * (k as f32 - usual).abs()).clamp(0.48, 1.0)).min(1.6);
        }
        s.push(0.185);
    }
    let found = way(&scores, |a, b| {
        let d = a.abs_diff(b) as f32;
        if a == MANY || b == MANY {
            1.12
        } else {
            1.45 + 0.045 * d + if d == 1.0 { 0.52 } else { 0.0 }
        }
    });
    notes(&found, LOW as i32, MANY, 4, t.hop, &scores)
}

/// Brings the usual height of the best score of each look to one.
fn evened(scores: &mut [Vec<f32>]) {
    let mut tops: Vec<f32> = scores.iter().map(|r| r.iter().copied().fold(0.0, f32::max)).collect();
    let scale = part_of(&mut tops, 0.85).max(1e-7);
    scores.iter_mut().flatten().for_each(|v| *v /= scale);
}

/// How well the overtones of each note stand out of what lies between them,
/// in short looks, for lines that move quickly.
pub(crate) fn combs(t: &Tones, middle: &[f32], sides: &[f32], rate: f64) -> Vec<Vec<f32>> {
    let (cents, rows, hop) = (t.cents.unwrap_or(0.0), t.all.len(), t.hop);
    let long = (rate * 0.08) as usize;
    // About five hertz from bin to bin.
    let n = ((rate / 5.4) as usize).next_power_of_two();
    let fft = Fft::new(n);
    let mut shape = vec![0f32; n];
    shape[..long].copy_from_slice(&window(long));
    let each = rate / n as f64;
    let last = ((5500.0 / each) as usize).min(n / 2);
    let weigh: Vec<f32> =
        (0..=last).map(|i| ((i as f64 * each / 430.0).powf(0.54).min(2.1)) as f32).collect();
    // Bins of the half and whole multiples of each of five places in a note.
    let places: Vec<[usize; 20]> = (0..MANY * 5)
        .map(|k| {
            let note = LOW as f64 - 0.4 + k as f64 * 0.2 + cents / 100.0;
            let hz = 440.0 * 2f64.powf((note - 69.0) / 12.0);
            std::array::from_fn(|m| (((m + 1) as f64 * 0.5 * hz / each).round() as usize).min(last))
        })
        .collect();
    let part = |x: &[f32], row: usize| -> Vec<f32> {
        let first = (row as f64 * hop * rate).round() as i64 - long as i64 / 2;
        (first..first + n as i64)
            .map(|i| usize::try_from(i).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0))
            .collect()
    };
    let look = |row: usize| -> Vec<f32> {
        let mut two = [Vec::new(), Vec::new()];
        fft.powers(&part(middle, row), &part(sides, row), &shape, &mut two);
        let first = (80.0 / each) as usize;
        let mut z: Vec<f32> = (0..=last)
            .map(|i| {
                if i < first || i == last {
                    0.0
                } else {
                    ((2.0 * two[0][i]).sqrt() - 0.84 * (2.0 * two[1][i]).sqrt()).max(0.0).sqrt()
                        * weigh[i]
                }
            })
            .collect();
        z[last] = 0.0;
        let one = |p: &[usize; 20]| -> f32 {
            let (mut sum, mut most) = (0f32, 0f32);
            for h in 1..=9usize {
                let own = z[p[2 * h - 1]];
                sum += (own - 0.64 * (z[p[2 * h - 2]] + z[p[2 * h]])) * (h as f32).powf(-0.26);
                most = most.max(own);
            }
            // One tone alone is not enough.
            (sum - 0.44 * most).max(0.0)
        };
        places.chunks(5).map(|c| c.iter().map(one).fold(0.0, f32::max)).collect()
    };
    let mut out: Vec<Vec<f32>> = (0..rows).into_par_iter().map(look).collect();
    evened(&mut out);
    out
}
