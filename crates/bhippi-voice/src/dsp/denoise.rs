//! Noise suppression for the mic: a short-time spectral (Wiener) filter
//! with a noise estimate that follows the room.
//!
//! Audio goes through in 10 ms hops with 20 ms windows (square-root Hann,
//! 50 % overlap, so the windows add back to the original exactly when
//! nothing is removed). Each bin's noise power is tracked: it drops at once
//! to quieter frames and rises only slowly, so steady noise (fans, hum,
//! traffic, a PC's coil whine) is learnt within a second while speech,
//! which comes and goes, is not. A decision-directed a-priori SNR picks
//! each bin's gain, never below −20 dB, which keeps the "musical noise" of
//! plain spectral subtraction away. Rumble below 80 Hz is removed.
//!
//! The output is 10 ms late (one hop).

use super::fft::Fft;

/// Samples per window at 16 kHz (20 ms).
const WIN: usize = 320;
/// Samples per hop (10 ms).
const HOP: usize = WIN / 2;
const NFFT: usize = 512;
const BINS: usize = NFFT / 2 + 1;
/// The lowest gain, −20 dB.
const FLOOR_GAIN: f32 = 0.1;
/// Bins under 80 Hz (31.25 Hz each) are cut.
const HIGH_PASS_BINS: usize = 3;
/// The noise estimate rises at most this much per hop (≈ 9 dB a second).
const RISE: f32 = 1.002;
/// Weight of the last frame in the a-priori SNR.
const DD: f32 = 0.98;
/// The tracked minimum sits under the mean noise; this lifts it back.
const BIAS: f32 = 1.8;

#[derive(Debug, Clone)]
pub struct Denoiser {
    fft: Fft,
    window: Vec<f32>,
    /// The newest window of input.
    input: Vec<f32>,
    /// Overlap-add tail.
    tail: Vec<f32>,
    noise: Vec<f32>,
    /// Smoothed power per bin.
    smooth: Vec<f32>,
    /// Last hop's clean power per bin (for the a-priori SNR).
    clean: Vec<f32>,
    started: bool,
    re: Vec<f32>,
    im: Vec<f32>,
    /// Pending input shorter than a hop.
    pending: Vec<f32>,
}

impl Default for Denoiser {
    fn default() -> Self {
        Self::new()
    }
}

impl Denoiser {
    pub fn new() -> Self {
        let window = (0..WIN)
            .map(|n| (0.5 - 0.5 * (2. * std::f32::consts::PI * n as f32 / WIN as f32).cos()).sqrt())
            .collect();
        Self {
            fft: Fft::new(NFFT),
            window,
            input: vec![0.; WIN],
            tail: vec![0.; WIN],
            noise: vec![0.; BINS],
            smooth: vec![0.; BINS],
            clean: vec![0.; BINS],
            started: false,
            re: vec![0.; NFFT],
            im: vec![0.; NFFT],
            pending: Vec::with_capacity(HOP),
        }
    }

    /// Forgets the room (the next sound is learnt from scratch).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Cleans `frame` (any length; 16 kHz mono) and returns as many samples,
    /// 10 ms late.
    pub fn process(&mut self, frame: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(frame.len());
        for &s in frame {
            self.pending.push(s);
            if self.pending.len() == HOP {
                let hop = std::mem::take(&mut self.pending);
                self.hop(&hop, &mut out);
                self.pending = hop;
                self.pending.clear();
            }
        }
        // Keep the output as long as the input: what is still pending comes
        // out next time, so fill with the tail's start (delayed audio).
        while out.len() < frame.len() {
            out.push(0.);
        }
        out.truncate(frame.len());
        out
    }

    fn hop(&mut self, hop: &[f32], out: &mut Vec<f32>) {
        self.input.copy_within(HOP.., 0);
        self.input[HOP..].copy_from_slice(hop);
        for i in 0..NFFT {
            self.re[i] = if i < WIN { self.input[i] * self.window[i] } else { 0. };
            self.im[i] = 0.;
        }
        self.fft.forward(&mut self.re, &mut self.im);
        let mut power = [0f32; BINS];
        for (k, p) in power.iter_mut().enumerate() {
            *p = self.re[k] * self.re[k] + self.im[k] * self.im[k];
        }
        for k in 0..BINS {
            // A smoothed power (neighbouring bins, then over time) for the
            // noise estimate: a single bin of noise swings far too much.
            let lo = k.saturating_sub(2);
            let hi = (k + 2).min(BINS - 1);
            let local = power[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32;
            let smooth = &mut self.smooth[k];
            *smooth = if self.started { 0.7 * *smooth + 0.3 * local } else { local };
            let noise = &mut self.noise[k];
            if !self.started || *smooth < *noise {
                *noise = *smooth;
            } else {
                *noise *= RISE;
            }
            let power = power[k];
            let n = (*noise * BIAS).max(1e-12);
            let post = power / n;
            let prior = DD * self.clean[k] / n + (1. - DD) * (post - 1.).max(0.);
            let mut gain = (prior / (1. + prior)).max(FLOOR_GAIN);
            if k < HIGH_PASS_BINS {
                gain = 0.;
            }
            self.clean[k] = gain * gain * power;
            self.re[k] *= gain;
            self.im[k] *= gain;
            if k > 0 && k < NFFT / 2 {
                self.re[NFFT - k] *= gain;
                self.im[NFFT - k] *= gain;
            }
        }
        self.started = true;
        self.fft.inverse(&mut self.re, &mut self.im);
        for i in 0..WIN {
            self.tail[i] += self.re[i] * self.window[i];
        }
        out.extend_from_slice(&self.tail[..HOP]);
        self.tail.copy_within(HOP.., 0);
        self.tail[HOP..].iter_mut().for_each(|v| *v = 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::test_signals::{noise, rms_db, vowel};

    #[test]
    fn steady_noise_is_pushed_down_and_speech_stays() {
        let mut d = Denoiser::new();
        // Two seconds of fan noise alone: learnt, then strongly reduced.
        let fan = noise(32_000, 0.05, 7);
        let cleaned: Vec<f32> = fan.chunks(320).flat_map(|f| d.process(f)).collect();
        let before = rms_db(&fan[16_000..]);
        let after = rms_db(&cleaned[16_000..]);
        assert!(before - after > 12., "noise only went down {:.1} dB", before - after);
        // A vowel over the same noise keeps most of its level.
        let voice = vowel(16_000, 0.2, 140.);
        let mixed: Vec<f32> =
            voice.iter().zip(noise(16_000, 0.05, 9)).map(|(v, n)| v + n).collect();
        let out: Vec<f32> = mixed.chunks(320).flat_map(|f| d.process(f)).collect();
        let kept = rms_db(&out[3_200..]) - rms_db(&voice[3_200..]);
        assert!(kept.abs() < 3., "the voice changed by {kept:.1} dB");
    }

    #[test]
    fn with_nothing_to_remove_the_sound_comes_back_whole() {
        let mut d = Denoiser::new();
        let voice = vowel(8_000, 0.3, 200.);
        let out: Vec<f32> = voice.chunks(320).flat_map(|f| d.process(f)).collect();
        assert_eq!(out.len(), voice.len());
        // 10 ms late, the same level within 2 dB after the start.
        let diff = rms_db(&out[1_600..]) - rms_db(&voice[1_440..voice.len() - 160]);
        assert!(diff.abs() < 2., "{diff:.1} dB");
    }
}
