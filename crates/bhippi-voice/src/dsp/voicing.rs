//! Is this frame a human voice? Loud is not enough: a door, a keyboard,
//! a cough, a fan switching on or a dropped cup are loud too. Voiced
//! speech (vowels, and most of every word) repeats at the speaker's pitch,
//! 80–400 Hz, so its normalised autocorrelation has a strong peak at the
//! pitch period. Clicks, knocks and noise have none.
//!
//! Used for barge-in: talking over Bhippi interrupts it only when enough of
//! the loud run is voiced.

/// Shortest period looked at: 400 Hz at 16 kHz.
const MIN_LAG: usize = 40;
/// Longest: 80 Hz.
const MAX_LAG: usize = 200;
/// A peak this strong is voiced.
pub const VOICED: f32 = 0.5;

/// The strength of the frame's pitch, 0 (none) to 1 (perfectly periodic).
pub fn periodicity(frame: &[f32]) -> f32 {
    if frame.len() < MAX_LAG + 80 {
        return 0.;
    }
    let mean = frame.iter().sum::<f32>() / frame.len() as f32;
    let x: Vec<f32> = frame.iter().map(|s| s - mean).collect();
    let n = x.len();
    let mut best = 0f32;
    for lag in MIN_LAG..=MAX_LAG {
        let (a, b) = (&x[..n - lag], &x[lag..]);
        let (mut dot, mut ea, mut eb) = (0f32, 0f32, 0f32);
        for i in 0..a.len() {
            dot += a[i] * b[i];
            ea += a[i] * a[i];
            eb += b[i] * b[i];
        }
        let denom = (ea * eb).sqrt();
        if denom > 1e-9 {
            best = best.max(dot / denom);
        }
    }
    best
}

/// Whether the frame sounds like a voice.
pub fn is_voiced(frame: &[f32]) -> bool {
    periodicity(frame) >= VOICED
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::test_signals::{clicks, noise, vowel};

    fn frames(signal: &[f32]) -> impl Iterator<Item = &[f32]> {
        signal.as_chunks::<320>().0.iter().map(|f| f.as_slice())
    }

    #[test]
    fn voices_are_voiced_and_bangs_and_noise_are_not() {
        for f0 in [90., 140., 220., 330.] {
            let v = vowel(3_200, 0.3, f0);
            let voiced = frames(&v).filter(|f| is_voiced(f)).count();
            assert!(voiced >= 6, "{f0} Hz: only {voiced} of 10 voiced");
        }
        let n = noise(16_000, 0.3, 3);
        assert_eq!(frames(&n).filter(|f| is_voiced(f)).count(), 0, "white noise");
        let k = clicks(16_000, 0.8, 7);
        let wrong = frames(&k).filter(|f| is_voiced(f)).count();
        assert!(wrong <= 2, "keyboard clicks: {wrong} of 50 voiced");
    }
}
