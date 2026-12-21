//! Acoustic echo cancellation: Bhippi's own voice, played on open speakers,
//! is subtracted from the mic before anything listens to it.
//!
//! The speaker thread hands over what it actually played (the reference,
//! 16 kHz mono). Two parts:
//!
//! - **Delay**: sound takes a while from the reference to the mic (audio
//!   buffers on both sides, then the air). Every 200 ms of playback the
//!   mic and reference are cross-correlated (both decimated 4×) over up to
//!   half a second, and the filter is placed at the peak.
//! - **Filter**: a 64 ms NLMS adaptive filter learns the room's echo path
//!   from there and its estimate of the echo is subtracted. It does not
//!   adapt while the user talks over the reply (double talk: the mic is far
//!   louder than the echo it predicts), so their voice is never learnt
//!   away.
//!
//! With no reference (nothing playing) the mic passes through untouched.

/// Filter length: 64 ms at 16 kHz.
const TAPS: usize = 1_024;
/// The longest delay searched: 500 ms.
const MAX_DELAY: usize = 8_000;
/// Samples looked at by one delay search (256 ms).
const SEARCH: usize = 4_096;
/// Decimation for the delay search.
const DECIM: usize = 4;
/// The filter starts this many samples before the found delay.
const LEAD: usize = 64;
/// NLMS step size.
const MU: f32 = 0.4;
/// Damping of the NLMS step: the reference's energy over the filter as if
/// it played at −40 dBFS, so near-silent playback (a word's tail) cannot
/// throw the filter around.
const EPS: f32 = TAPS as f32 * 1e-4;
/// The filter learns only while the reference is above about −50 dBFS.
const MIN_ENERGY: f32 = TAPS as f32 * 1e-5;
/// Search the delay every this many samples of playback (200 ms).
const SEARCH_EVERY: usize = 3_200;
/// Reference history kept (the longest delay, the filter and the search).
const HISTORY: usize = MAX_DELAY + TAPS + SEARCH;

#[derive(Debug, Clone)]
pub struct EchoCanceller {
    /// The filter whose echo estimate is subtracted (oldest tap first,
    /// lined up with a reference slice).
    w: Vec<f32>,
    /// The filter that keeps learning; copied into `w` only when it
    /// cancels more, so a filter thrown off by double talk never reaches
    /// the output.
    learner: Vec<f32>,
    /// Reference history, newest last (trimmed now and then).
    reference: Vec<f32>,
    /// Mic history, newest last, for the delay search.
    mic: Vec<f32>,
    delay: Option<usize>,
    /// A different delay seen once; it is taken when the next search agrees.
    candidate: Option<usize>,
    since_search: usize,
    /// Smoothed powers: mic, echo estimate, residual.
    mic_power: f32,
    echo_power: f32,
    out_power: f32,
    /// Fast (≈ 6 ms) powers of the mic and the echo estimate, and the
    /// samples left in a double-talk hold.
    mic_fast: f32,
    echo_fast: f32,
    hold: u32,
}

impl Default for EchoCanceller {
    fn default() -> Self {
        Self::new()
    }
}

impl EchoCanceller {
    pub fn new() -> Self {
        Self {
            w: vec![0.; TAPS],
            learner: vec![0.; TAPS],
            reference: vec![0.; HISTORY],
            mic: vec![0.; SEARCH],
            delay: None,
            candidate: None,
            since_search: 0,
            mic_power: 0.,
            echo_power: 0.,
            out_power: 0.,
            mic_fast: 0.,
            echo_fast: 0.,
            hold: 0,
        }
    }

    /// The delay in use, in samples (`None` until one is found).
    pub fn delay(&self) -> Option<usize> {
        self.delay
    }

    /// How much quieter the output is than the mic, in dB (echo return
    /// loss enhancement while only Bhippi talks).
    pub fn erle_db(&self) -> f32 {
        10. * ((self.mic_power + 1e-12) / (self.out_power + 1e-12)).log10()
    }

    /// Cleans one mic frame given what was played during it.
    pub fn process(&mut self, mic: &[f32], played: &[f32]) -> Vec<f32> {
        let n = mic.len();
        let loud = played.iter().any(|s| s.abs() > 1e-4);
        self.reference.extend((0..n).map(|i| played.get(i).copied().unwrap_or(0.)));
        self.mic.extend_from_slice(mic);
        if self.reference.len() > 4 * HISTORY {
            self.reference.drain(..self.reference.len() - HISTORY);
        }
        if self.mic.len() > 4 * SEARCH {
            self.mic.drain(..self.mic.len() - SEARCH);
        }
        if loud {
            self.since_search += n;
            if self.since_search >= SEARCH_EVERY {
                self.since_search = 0;
                self.search_delay();
            }
        }
        let Some(delay) = self.delay else { return mic.to_vec() };
        let len = self.reference.len();
        // The reference sample lined up with mic[i] (the newest filter tap).
        let start = delay.saturating_sub(LEAD);
        let newest = |i: usize| len - n + i - start;
        let first = newest(0);
        let mut energy: f32 = self.reference[first + 1 - TAPS..=first].iter().map(|v| v * v).sum();
        let mut out = Vec::with_capacity(n);
        let (mut mic_sum, mut out_sum, mut learner_sum) = (0f32, 0f32, 0f32);
        for (i, &d) in mic.iter().enumerate() {
            let top = newest(i);
            if i > 0 {
                let (a, b) = (self.reference[top], self.reference[top - TAPS]);
                energy = (energy + a * a - b * b).max(0.);
            }
            let window = &self.reference[top + 1 - TAPS..=top];
            let (mut y, mut y2) = (0f32, 0f32);
            for ((w, l), x) in self.w.iter().zip(&self.learner).zip(window) {
                y += w * x;
                y2 += l * x;
            }
            let e = d - y;
            let e2 = d - y2;
            mic_sum += d * d;
            out_sum += e * e;
            learner_sum += e2 * e2;
            self.mic_power = 0.999 * self.mic_power + 0.001 * d * d;
            self.echo_power = 0.999 * self.echo_power + 0.001 * y * y;
            self.out_power = 0.999 * self.out_power + 0.001 * e * e;
            // Double talk: the mic far louder than the echo predicted, once
            // something is learnt; the learner slows right down for 60 ms.
            self.mic_fast = 0.99 * self.mic_fast + 0.01 * d * d;
            self.echo_fast = 0.99 * self.echo_fast + 0.01 * y * y;
            if self.echo_power > 1e-7 && self.mic_fast > 4. * self.echo_fast + 1e-7 {
                self.hold = 960;
            }
            let mu = if self.hold > 0 { MU * 0.05 } else { MU };
            self.hold = self.hold.saturating_sub(1);
            if energy > MIN_ENERGY {
                let g = mu * e2 / (energy + EPS);
                self.learner.iter_mut().zip(window).for_each(|(l, x)| *l += g * x);
            }
            out.push(e);
        }
        // The learner cancels clearly more and leaves less than the mic had:
        // it becomes the output filter. Thrown far off: it starts again from
        // the output filter.
        if learner_sum < 0.8 * out_sum && learner_sum < mic_sum {
            self.w.copy_from_slice(&self.learner);
        } else if learner_sum > 4. * mic_sum.max(out_sum) {
            self.learner.copy_from_slice(&self.w);
        }
        // Never make the mic louder: an output filter that adds more than it
        // removes is dropped (the mic passes through until it learns again).
        // (Judged on the ~60 ms levels, and only when it is audible.)
        if self.out_power > 2. * self.mic_power && self.out_power > 1e-5 {
            self.w.iter_mut().for_each(|w| *w = 0.);
            self.learner.iter_mut().for_each(|w| *w = 0.);
        }
        out
    }

    /// Finds the reference-to-mic delay by cross-correlation and moves the
    /// filter there (it is cleared when the delay moved far).
    fn search_delay(&mut self) {
        let dec = |s: &[f32]| -> Vec<f32> {
            s.chunks(DECIM).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect()
        };
        let mic = dec(&self.mic[self.mic.len() - SEARCH..]);
        let reference = dec(&self.reference[self.reference.len() - SEARCH - MAX_DELAY..]);
        let (m, r) = (mic.len(), reference.len());
        let me: f32 = mic.iter().map(|v| v * v).sum();
        if me < 1e-8 {
            return;
        }
        let (mut best, mut best_lag) = (0f32, 0usize);
        for lag in 0..=(r - m) {
            let seg = &reference[r - m - lag..r - lag];
            let (mut dot, mut e) = (0f32, 0f32);
            for (a, b) in mic.iter().zip(seg) {
                dot += a * b;
                e += b * b;
            }
            if e > 1e-9 {
                let c = dot.abs() / (me * e).sqrt();
                if c > best {
                    best = c;
                    best_lag = lag;
                }
            }
        }
        if best < 0.25 {
            return;
        }
        let found = best_lag * DECIM;
        // Still inside the filter (a speech peak a pitch period off, or a
        // later reflection): nothing moves.
        if let Some(old) = self.delay
            && found + LEAD / 2 >= old
            && found <= old + TAPS / 2
        {
            self.candidate = None;
            return;
        }
        // Elsewhere: moved only when two searches in a row agree.
        let agreed =
            self.delay.is_none() || self.candidate.is_some_and(|c| c.abs_diff(found) <= LEAD / 2);
        if !agreed {
            self.candidate = Some(found);
            return;
        }
        self.candidate = None;
        self.delay = Some(found);
        self.w.iter_mut().for_each(|w| *w = 0.);
        self.learner.iter_mut().for_each(|w| *w = 0.);
        self.echo_power = 0.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::test_signals::{echo_of, rms_db, vowel};

    #[test]
    fn bhippis_voice_is_cancelled_from_the_mic() {
        // Bhippi speaks; the room returns it 120 ms later, 12 dB down, with
        // a few reflections.
        let reply = vowel(64_000, 0.3, 180.);
        let mic = echo_of(&reply, 1_920, 0.25);
        let mut aec = EchoCanceller::new();
        let out: Vec<f32> =
            mic.chunks(320).zip(reply.chunks(320)).flat_map(|(m, r)| aec.process(m, r)).collect();
        let delay = aec.delay().expect("a delay was found");
        assert!(delay.abs_diff(1_920) <= 8, "delay {delay}");
        // After two seconds the echo is at least 20 dB down.
        let reduced = rms_db(&mic[48_000..]) - rms_db(&out[48_000..]);
        assert!(reduced > 20., "echo only {reduced:.1} dB down");
    }

    #[test]
    fn the_user_talking_over_the_reply_comes_through() {
        let reply = vowel(64_000, 0.3, 180.);
        let mut mic = echo_of(&reply, 1_920, 0.25);
        let user = vowel(16_000, 0.2, 110.);
        for (m, u) in mic[48_000..].iter_mut().zip(&user) {
            *m += u;
        }
        let mut aec = EchoCanceller::new();
        let out: Vec<f32> =
            mic.chunks(320).zip(reply.chunks(320)).flat_map(|(m, r)| aec.process(m, r)).collect();
        // The user's level survives within 3 dB.
        let kept = rms_db(&out[52_000..64_000]) - rms_db(&user[4_000..16_000]);
        assert!(kept.abs() < 3., "the user changed by {kept:.1} dB");
    }

    #[test]
    fn with_nothing_playing_the_mic_is_untouched() {
        let mut aec = EchoCanceller::new();
        let mic = vowel(3_200, 0.2, 120.);
        let out: Vec<f32> = mic.chunks(320).flat_map(|m| aec.process(m, &[0.; 320])).collect();
        assert_eq!(out, mic);
    }
}
