//! From one number of samples a second to another. Each new sample is made
//! from the ones around it, weighted by a windowed sine cardinal: nothing
//! that can be heard is lost or added.

use super::Stereo;

/// So many places between two samples have their weights ready; what lies
/// between them is interpolated.
const STEPS: usize = 1024;

pub struct Resampler {
    /// How far one new sample goes in the old ones.
    step: f64,
    /// Where the next new one is, from the start of `held`.
    at: f64,
    /// Weights for [`STEPS`] places, and one more to interpolate to.
    weights: Vec<f32>,
    /// Old samples on each side of a new one.
    side: usize,
    held: Vec<Stereo>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = f64::from(from) / f64::from(to);
        // Fewer samples afterwards can only hold lower tones.
        let low = step.max(1.0);
        let side = (48.0 * low).ceil() as usize;
        // The last bit under half the rate falls away to be quiet there.
        let cut = 0.955 / low;
        let mut weights = Vec::with_capacity((STEPS + 1) * side * 2);
        for s in 0..=STEPS {
            let between = s as f64 / STEPS as f64;
            let from = weights.len();
            for k in 0..side * 2 {
                let x = k as f64 - (side as f64 - 1.0) - between;
                weights.push((cut * sinc(cut * x) * window(x / side as f64)) as f32);
            }
            // Together exactly one, or a steady tone would hum.
            let all: f32 = weights[from..].iter().sum();
            weights[from..].iter_mut().for_each(|w| *w /= all);
        }
        // The first new sample is at the first old one.
        Self { step, at: side as f64 - 1.0, weights, side, held: vec![[0.0; 2]; side - 1] }
    }

    pub fn push(&mut self, new: &[Stereo], out: &mut Vec<Stereo>) {
        self.held.extend_from_slice(new);
        self.work(out);
    }

    /// What is still on its way.
    pub fn finish(&mut self, out: &mut Vec<Stereo>) {
        let end = self.held.len();
        self.held.extend(std::iter::repeat_n([0.0; 2], self.side));
        self.work(out);
        // Only for samples that were there.
        let over = ((self.at - end as f64) / self.step).ceil().max(0.0) as usize;
        out.truncate(out.len().saturating_sub(over));
        self.held = vec![[0.0; 2]; self.side - 1];
        self.at = self.side as f64 - 1.0;
    }

    fn work(&mut self, out: &mut Vec<Stereo>) {
        let n = self.side * 2;
        loop {
            let i = self.at as usize;
            let first = i + 1 - self.side;
            let Some(old) = self.held.get(first..first + n) else { break };
            let place = (self.at - i as f64) * STEPS as f64;
            let (s, t) = (place as usize, place.fract() as f32);
            let (a, b) = self.weights[s * n..(s + 2) * n].split_at(n);
            // Eight sums beside each other, which the processor does at once.
            let mut sum = [[0f32; 8]; 2];
            for ((old, a), b) in old.chunks(8).zip(a.chunks(8)).zip(b.chunks(8)) {
                for (k, ((old, a), b)) in old.iter().zip(a).zip(b).enumerate() {
                    let w = a + (b - a) * t;
                    sum[0][k] += old[0] * w;
                    sum[1][k] += old[1] * w;
                }
            }
            out.push(sum.map(|s| s.iter().sum()));
            self.at += self.step;
        }
        // Let go of what no new sample reaches any more.
        let done = (self.at as usize + 1).saturating_sub(self.side).min(self.held.len());
        if done > 4096 {
            self.held.drain(..done);
            self.at -= done as f64;
        }
    }
}

fn sinc(x: f64) -> f64 {
    let x = x * std::f64::consts::PI;
    if x.abs() < 1e-9 { 1.0 } else { x.sin() / x }
}

/// Kaiser's window: 1 in the middle, nearly nothing at -1 and 1.
fn window(x: f64) -> f64 {
    const BETA: f64 = 9.5;
    if x.abs() >= 1.0 { 0.0 } else { bessel(BETA * (1.0 - x * x).sqrt()) / bessel(BETA) }
}

fn bessel(x: f64) -> f64 {
    let (mut sum, mut part, half) = (1.0, 1.0, x / 2.0);
    for k in 1..40 {
        part *= (half / f64::from(k)).powi(2);
        sum += part;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far a tone comes out from what it should be, in decibels.
    fn error(from: u32, to: u32, hz: f64, pieces: usize) -> f64 {
        let tone = |i: usize, rate: u32| {
            let v = (i as f64 / f64::from(rate) * hz * std::f64::consts::TAU).sin() * 0.5;
            [v as f32, -v as f32]
        };
        let old: Vec<Stereo> = (0..from as usize / 2).map(|i| tone(i, from)).collect();
        let (mut r, mut out) = (Resampler::new(from, to), Vec::new());
        for p in old.chunks(pieces) {
            r.push(p, &mut out);
        }
        r.finish(&mut out);
        assert!((out.len() as i64 - i64::from(to) / 2).abs() <= 1, "{from} to {to}: {}", out.len());
        // The very ends know only one side.
        let (skip, mut worst) = (600, 0f64);
        for (i, s) in out.iter().enumerate().skip(skip).take(out.len() - 2 * skip) {
            let want = tone(i, to);
            worst = worst.max(f64::from((s[0] - want[0]).abs().max((s[1] - want[1]).abs())));
        }
        20.0 * (worst / 0.5).log10()
    }

    #[test]
    fn tones_stay_what_they_are() {
        for (from, to, hz) in [
            (44_100, 48_000, 997.0),
            (44_100, 48_000, 18_000.0),
            (96_000, 48_000, 15_000.0),
            (22_050, 48_000, 8_000.0),
            (8_000, 48_000, 440.0),
            (32_000, 48_000, 60.0),
            (44_101, 48_000, 5_000.0),
        ] {
            let e = error(from, to, hz, 1024);
            assert!(e < -80.0, "{from} to {to} at {hz} Hz: {e:.0} dB");
        }
    }

    #[test]
    fn pieces_do_not_matter() {
        let old: Vec<Stereo> = (0..9_000).map(|i| [(i as f32 * 0.31).sin(), 0.1]).collect();
        let whole = {
            let (mut r, mut out) = (Resampler::new(44_100, 48_000), Vec::new());
            r.push(&old, &mut out);
            r.finish(&mut out);
            out
        };
        for piece in [1, 7, 480, 5_000] {
            let (mut r, mut out) = (Resampler::new(44_100, 48_000), Vec::new());
            old.chunks(piece).for_each(|p| r.push(p, &mut out));
            r.finish(&mut out);
            assert_eq!(out.len(), whole.len());
            assert!(out.iter().zip(&whole).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5), "{piece}");
        }
    }

    #[test]
    fn tones_too_high_disappear() {
        // 30 kHz cannot be in 48 kHz: it must not come back as another tone.
        let old: Vec<Stereo> = (0..48_000)
            .map(|i| [(f64::from(i) / 96_000.0 * 30_000.0 * std::f64::consts::TAU).sin() as f32; 2])
            .collect();
        let (mut r, mut out) = (Resampler::new(96_000, 48_000), Vec::new());
        r.push(&old, &mut out);
        assert!(out[600..].iter().all(|s| s[0].abs() < 1e-3));
    }
}
