//! Turns the device's audio (any rate, any channel count) into 16 kHz mono.
//!
//! Downsampling averages the input samples that fall into each output
//! sample ("integrate and dump"), which is a cheap low-pass that keeps
//! aliasing out of the speech band; upsampling repeats samples.

use crate::SAMPLE_RATE;

#[derive(Debug, Clone)]
pub struct Resampler {
    channels: usize,
    /// Input samples per output sample.
    step: f64,
    /// Input position within the current output sample.
    pos: f64,
    sum: f32,
    count: u32,
}

impl Resampler {
    pub fn new(input_rate: u32, channels: u16) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            step: f64::from(input_rate.max(1)) / f64::from(SAMPLE_RATE),
            pos: 0.,
            sum: 0.,
            count: 0,
        }
    }

    /// Converts interleaved samples, appending 16 kHz mono to `out`.
    pub fn push(&mut self, interleaved: &[f32], out: &mut Vec<f32>) {
        for frame in interleaved.chunks(self.channels) {
            let mono = frame.iter().sum::<f32>() / frame.len() as f32;
            if self.step <= 1. {
                // Upsampling: each input sample covers 1/step output samples.
                self.pos += 1. / self.step;
                while self.pos >= 1. {
                    out.push(mono);
                    self.pos -= 1.;
                }
                continue;
            }
            self.sum += mono;
            self.count += 1;
            self.pos += 1.;
            if self.pos >= self.step {
                out.push(self.sum / self.count as f32);
                self.sum = 0.;
                self.count = 0;
                self.pos -= self.step;
            }
        }
    }
}

/// Whole-buffer conversion (for WAV files and tests).
pub fn to_16k_mono(interleaved: &[f32], rate: u32, channels: u16) -> Vec<f32> {
    let mut out =
        Vec::with_capacity(interleaved.len() * SAMPLE_RATE as usize / rate.max(1) as usize + 1);
    Resampler::new(rate, channels).push(interleaved, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forty_eight_k_stereo_becomes_a_third_as_many_mono_samples() {
        let input: Vec<f32> =
            (0..48_000 * 2).map(|i| if i % 2 == 0 { 0.5 } else { -0.1 }).collect();
        let out = to_16k_mono(&input, 48_000, 2);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|s| (s - 0.2).abs() < 1e-5));
    }

    #[test]
    fn odd_rates_keep_the_length_in_chunks() {
        let mut r = Resampler::new(44_100, 1);
        let mut out = Vec::new();
        for _ in 0..100 {
            r.push(&[0.25; 441], &mut out);
        }
        assert!((15_990..=16_010).contains(&out.len()), "{}", out.len());
    }

    #[test]
    fn upsampling_repeats() {
        let out = to_16k_mono(&[1., 2., 3., 4.], 8_000, 1);
        assert_eq!(out, vec![1., 1., 2., 2., 3., 3., 4., 4.]);
    }

    #[test]
    fn high_frequencies_are_damped() {
        // A 24 kHz tone at 48 kHz (alternating samples) averages out.
        let input: Vec<f32> = (0..4_800).map(|i| if i % 2 == 0 { 1. } else { -1. }).collect();
        let out = to_16k_mono(&input, 48_000, 1);
        let peak = out.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak < 0.34, "{peak}");
    }
}
