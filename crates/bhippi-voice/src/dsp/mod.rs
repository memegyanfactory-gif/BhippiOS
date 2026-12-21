//! Cleaning the mic before anything listens to it: echo cancellation
//! ([`aec`]), noise suppression ([`denoise`]) and telling a voice from
//! other loud sounds ([`voicing`]). All of it is plain Rust on 16 kHz mono
//! frames, cheap enough to run on every frame of a conversation.

pub mod aec;
pub mod denoise;
pub mod fft;
pub mod voicing;

pub use aec::EchoCanceller;
pub use denoise::Denoiser;
pub use voicing::{is_voiced, periodicity};

/// The mic's cleanup chain for a conversation: the echo of what Bhippi
/// played is subtracted first, then steady noise is suppressed.
#[derive(Debug, Clone, Default)]
pub struct Cleanup {
    pub aec: EchoCanceller,
    pub denoise: Denoiser,
}

impl Cleanup {
    /// Cleans one frame; `played` is what the speaker played meanwhile
    /// (empty or silent when nothing plays).
    pub fn process(&mut self, mic: &[f32], played: &[f32]) -> Vec<f32> {
        let cancelled = self.aec.process(mic, played);
        self.denoise.process(&cancelled)
    }
}

/// Signals for tests and for the before/after clips: a syllabic voice,
/// noise, keyboard clicks and a room's echo.
pub mod test_signals {
    /// A voice-like sound: a pitch at `f0` with falling harmonics shaped by
    /// two formants, in syllables (150 ms on, 100 ms off, soft edges).
    pub fn vowel(n: usize, amp: f32, f0: f32) -> Vec<f32> {
        let rate = 16_000.;
        let formant = |f: f32| {
            let peak = |c: f32, bw: f32| 1. / (1. + ((f - c) / bw).powi(2));
            0.2 + peak(700., 150.) + 0.6 * peak(1_200., 200.)
        };
        let harmonics: Vec<(f32, f32)> = (1..)
            .map(|h| h as f32 * f0)
            .take_while(|f| *f < 3_800.)
            .map(|f| (f, formant(f) / (f / f0).sqrt()))
            .collect();
        let norm: f32 = harmonics.iter().map(|(_, a)| a * a).sum::<f32>().sqrt();
        (0..n)
            .map(|i| {
                let t = i as f32 / rate;
                // Slight vibrato, like a real voice.
                let wobble = 1. + 0.01 * (2. * std::f32::consts::PI * 5. * t).sin();
                let s: f32 = harmonics
                    .iter()
                    .map(|(f, a)| a * (2. * std::f32::consts::PI * f * wobble * t).sin())
                    .sum();
                let phase = (i % 4_000) as f32 / 4_000.;
                let env = if phase < 0.6 { (phase / 0.6 * std::f32::consts::PI).sin() } else { 0. };
                amp * std::f32::consts::SQRT_2 * s / norm * env
            })
            .collect()
    }

    /// White noise, uniform, peak `amp`.
    pub fn noise(n: usize, amp: f32, seed: u64) -> Vec<f32> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                amp * ((x >> 40) as f32 / (1u64 << 23) as f32 * 2. - 1.)
            })
            .collect()
    }

    /// Typing: a sharp, quickly fading click every 110–190 ms.
    pub fn clicks(n: usize, amp: f32, seed: u64) -> Vec<f32> {
        let jitter = noise(n / 800 + 2, 1., seed);
        let burst = noise(160, 1., seed + 1);
        let mut out = vec![0.; n];
        let (mut at, mut k) = (400usize, 0usize);
        while at < n {
            for (j, b) in burst.iter().enumerate() {
                if at + j < n {
                    out[at + j] += amp * b * (-(j as f32) / 18.).exp();
                }
            }
            at += 2_400 + (jitter[k % jitter.len()] * 640.) as usize;
            k += 1;
        }
        out
    }

    /// What a mic hears of `sound` in a room: `gain` of it after `delay`
    /// samples, with two weaker reflections.
    pub fn echo_of(sound: &[f32], delay: usize, gain: f32) -> Vec<f32> {
        let taps = [(delay, gain), (delay + 97, -0.4 * gain), (delay + 331, 0.2 * gain)];
        (0..sound.len())
            .map(|i| {
                taps.iter().filter(|(d, _)| i >= *d).map(|(d, g)| g * sound[i - d]).sum::<f32>()
            })
            .collect()
    }

    /// The level of `x`, dBFS.
    pub fn rms_db(x: &[f32]) -> f32 {
        let p = x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32;
        10. * (p + 1e-12).log10()
    }
}
