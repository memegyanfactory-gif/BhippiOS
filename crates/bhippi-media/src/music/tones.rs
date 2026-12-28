//! The tones of a piece over time, note by note, with what lies in its sides
//! apart from what lies in its middle: a tune usually stands in the middle,
//! while pads and doubled guitars are spread to both sides.

use rayon::prelude::*;

use crate::hear::{Fft, window};

/// Notes as MIDI counts them.
pub(crate) const NOTES: usize = 128;
pub(crate) type Row = [f32; NOTES];

pub(crate) struct Tones {
    pub hop: f64,
    /// How high the tones of each note are.
    pub all: Vec<Row>,
    /// The same, counting only what lies on the note, and what lies near it.
    pub tight: Vec<Row>,
    pub near: Vec<Row>,
    /// The part of `all` that is in the sides alone.
    pub side: Vec<Row>,
    /// How many tones a look has: how dense the piece is.
    pub dense: f64,
    pub cents: Option<f64>,
}

#[derive(Clone, Copy)]
struct Tone {
    note: f32,
    high: f32,
    side: f32,
}

impl Tones {
    /// Reads the middle and the sides of a piece, 50 looks a second.
    pub fn of(middle: &[f32], sides: &[f32], rate: f64) -> Self {
        let hop = 0.02;
        let long = (rate * 0.2) as usize;
        let n = long.next_power_of_two();
        let fft = Fft::new(n);
        let mut shape = vec![0f32; n];
        shape[..long].copy_from_slice(&window(long));
        let each = rate / n as f64;
        let bins = ((4200.0 / each) as usize).min(n / 2 + 1);
        let rows = (middle.len() as f64 / rate / hop).ceil() as usize;
        let part = |x: &[f32], row: usize| -> Vec<f32> {
            let first = (row as f64 * hop * rate).round() as i64 - long as i64 / 2;
            (first..first + n as i64)
                .map(|i| usize::try_from(i).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0))
                .collect()
        };
        let look = |row: usize| -> Vec<Tone> {
            let mut two = [Vec::new(), Vec::new()];
            fft.powers(&part(middle, row), &part(sides, row), &shape, &mut two);
            let v: Vec<f32> = two[1].iter().take(bins).map(|p| (2.0 * p).sqrt()).collect();
            let z: Vec<f32> = two[0]
                .iter()
                .zip(&two[1])
                .take(bins)
                .map(|(a, b)| (2.0 * (a + b)).sqrt())
                .collect();
            let least = z.iter().copied().fold(0f32, f32::max) * 0.015;
            let mut out = Vec::new();
            for b in ((29.0 / each) as usize + 1).max(1)..bins.saturating_sub(1) {
                if z[b] <= z[b - 1] || z[b] < z[b + 1] || z[b] <= least.max(1e-6) {
                    continue;
                }
                let [l, c, r] = [z[b - 1], z[b], z[b + 1]].map(|v| (v + 1e-10).ln());
                let d = 0.5 * (l - r) / (l + r - 2.0 * c).min(-1e-8);
                let hz = (b as f64 + f64::from(d)) * each;
                out.push(Tone {
                    note: (69.0 + 12.0 * (hz / 440.0).log2()) as f32,
                    high: (c - 0.25 * d * (l - r)).exp(),
                    side: v[b] / z[b],
                });
            }
            out
        };
        let tones: Vec<Vec<Tone>> = (0..rows).into_par_iter().map(look).collect();
        let cents = tuning(tones.iter().flatten());
        let shift = cents.unwrap_or(0.0) as f32 / 100.0;
        let gather = |weigh: &(dyn Fn(f32, &Tone) -> f32 + Sync)| -> Vec<Row> {
            let one = |t: &Vec<Tone>| {
                let mut row = [0f32; NOTES];
                for t in t {
                    let p = t.note - shift;
                    let near = p.round();
                    row[near.clamp(0.0, 127.0) as usize] += t.high * weigh(p - near, t);
                }
                row
            };
            tones.par_iter().map(one).collect()
        };
        Self {
            hop,
            all: gather(&|_, _| 1.0),
            tight: gather(&|d, _| (-0.5 * (d / 0.085).powi(2)).exp()),
            near: gather(&|d, _| (-0.5 * (d / 0.31).powi(2)).exp()),
            side: gather(&|_, t| t.side),
            dense: tones.iter().map(Vec::len).sum::<usize>() as f64 / rows.max(1) as f64,
            cents,
        }
    }
}

/// How many hundredths of a half tone all tones lie beside the notes of
/// A = 440 Hz; None when they lie anywhere.
fn tuning<'a>(tones: impl Iterator<Item = &'a Tone>) -> Option<f64> {
    let own: Vec<(f64, f64)> = tones
        .filter(|t| t.note > 44.0 && t.note < 82.0)
        .map(|t| (f64::from(t.note), f64::from(t.high).powf(1.25)))
        .collect();
    let (mut c, mut s, mut w) = (0.0, 0.0, 1e-10);
    for (p, h) in &own {
        let turn = std::f64::consts::TAU * p;
        (c, s, w) = (c + h * turn.cos(), s + h * turn.sin(), w + h);
    }
    if (c * c + s * s).sqrt() / w < 0.07 {
        return None;
    }
    let mut middle = s.atan2(c) / std::f64::consts::TAU;
    // Fifths and sevenths among the overtones pull the mean down; most tones
    // lie together.
    for _ in 0..5 {
        let (mut sum, mut all) = (0.0, 1e-12);
        for (p, h) in &own {
            let d = (p - middle + 0.5).rem_euclid(1.0) - 0.5;
            let h = h * (-0.5 * (d / 0.055).powi(2)).exp();
            (sum, all) = (sum + d * h, all + h);
        }
        middle += sum / all;
    }
    Some(((middle + 0.5).rem_euclid(1.0) - 0.5) * 100.0)
}

/// The value under which a share of a row lies.
pub(crate) fn part_of(v: &mut [f32], share: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let k = ((v.len() - 1) as f64 * share).round() as usize;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}
