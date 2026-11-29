//! Bhippi's own short sound cues for a spoken conversation, synthesised in
//! code (no recorded or borrowed audio):
//!
//! - [`Cue::Listening`]: a soft rising two-note chime the moment the mic
//!   starts taking the user's turn (after the wake word, the mic button,
//!   and each time the loop listens again).
//! - [`Cue::Done`]: a falling two-note tone when the turn is over and its
//!   words are sent.
//! - [`Cue::Ended`]: a slower three-note fall when the conversation ends
//!   (the stop phrase, ×, nobody speaking).
//!
//! They play through the speaker's queue (the speaker chosen in Settings ›
//! Voice), so they never overlap Bhippi's voice, and the mic is not listened
//! to while one plays ([`CueGate`]), so a chime is never heard as the
//! user's speech.

use std::time::{Duration, Instant};

/// The rate the cues are made at.
pub const CUE_RATE: u32 = 24_000;
/// The default volume (Settings › Voice), about 60% of Bhippi's voice.
pub const DEFAULT_VOLUME: f32 = 0.6;
/// The loudest a cue gets at full volume.
const PEAK: f32 = 0.7;
/// Time for a queued sound to reach the speaker (the output stream opens).
const START_LATENCY_MS: u32 = 80;
/// The room's echo of a cue dies away within this long after it ends.
const ECHO_TAIL_MS: u32 = 150;

/// One of the conversation's sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// The mic is listening for the user's turn.
    Listening,
    /// The turn is over and was sent.
    Done,
    /// The conversation ended.
    Ended,
}

/// A note: frequency (Hz), start and length (ms), loudness 0–1.
type Note = (f32, u32, u32, f32);

impl Cue {
    pub const ALL: [Self; 3] = [Self::Listening, Self::Done, Self::Ended];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Listening => "listening",
            Self::Done => "done",
            Self::Ended => "ended",
        }
    }

    /// What Settings › Voice calls it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Listening => "Listening",
            Self::Done => "Done talking",
            Self::Ended => "Ended",
        }
    }

    /// Its notes. Listening rises a fourth (E5 → A5); Done falls back down
    /// (A5 → E5), shorter and softer; Ended falls slowly through a major
    /// triad (G5 → E5 → C5) a little lower and longer.
    fn notes(self) -> &'static [Note] {
        match self {
            Self::Listening => &[(659.26, 0, 110, 0.85), (880.0, 85, 140, 1.0)],
            Self::Done => &[(880.0, 0, 90, 0.8), (659.26, 70, 120, 0.7)],
            Self::Ended => {
                &[(783.99, 0, 130, 0.75), (659.26, 110, 130, 0.7), (523.25, 220, 210, 0.75)]
            }
        }
    }

    /// How long it plays, in milliseconds.
    pub fn duration_ms(self) -> u32 {
        self.notes().iter().map(|&(_, start, len, _)| start + len).max().unwrap_or(0)
    }

    /// How long the mic is not listened to when it is played on an idle
    /// speaker: until it has reached the speaker, played, and its echo died.
    pub fn quiet_ms(self) -> u32 {
        START_LATENCY_MS + self.duration_ms() + ECHO_TAIL_MS
    }

    /// Its samples at [`CUE_RATE`], mono, at `volume` (0–1).
    pub fn samples(self, volume: f32) -> Vec<f32> {
        let len = (self.duration_ms() * CUE_RATE / 1000) as usize;
        let mut out = vec![0f32; len];
        for &(freq, start, ms, loud) in self.notes() {
            add_note(&mut out, freq, start, ms, loud);
        }
        let gain = PEAK * volume.clamp(0., 1.);
        let peak = out.iter().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
        out.iter_mut().for_each(|s| *s *= gain / peak);
        out
    }

    /// It as a 16-bit mono WAV, at `volume` (0–1).
    pub fn wav(self, volume: f32) -> Vec<u8> {
        crate::wav::encode(&self.samples(volume), CUE_RATE)
    }
}

/// Adds one soft bell-like note: a sine with a quieter octave and a touch of
/// the fifth above, a 6 ms attack, an exponential decay and a short fade so
/// it never clicks.
fn add_note(out: &mut [f32], freq: f32, start_ms: u32, len_ms: u32, loud: f32) {
    let rate = CUE_RATE as f32;
    let start = (start_ms * CUE_RATE / 1000) as usize;
    let len = (len_ms * CUE_RATE / 1000) as usize;
    let attack = 0.006 * rate;
    let fade = (0.012 * rate).min(len as f32 / 2.);
    let decay = len as f32 / 3.2;
    for i in 0..len {
        let Some(slot) = out.get_mut(start + i) else { break };
        let t = i as f32 / rate;
        let phase = std::f32::consts::TAU * freq * t;
        let tone = phase.sin() + 0.28 * (2. * phase).sin() + 0.08 * (3. * phase).sin();
        let x = i as f32;
        let mut env = (-x / decay).exp();
        if x < attack {
            env *= x / attack;
        }
        let left = (len - i) as f32;
        if left < fade {
            env *= left / fade;
        }
        *slot += loud * env * tone;
    }
}

/// While a cue plays, what the mic hears is Bhippi's own sound: frames
/// captured inside that window are not listened to (like Bhippi's voice is
/// told apart when the user talks over it).
#[derive(Debug, Clone, Copy, Default)]
pub struct CueGate {
    quiet: Option<(Instant, Instant)>,
}

impl CueGate {
    /// A cue was queued at `now` and will be heard for `ms` (from
    /// [`Cue::quiet_ms`], plus whatever plays before it).
    pub fn hold(&mut self, now: Instant, ms: u32) {
        let until = now + Duration::from_millis(u64::from(ms));
        self.quiet = Some(match self.quiet {
            // Overlapping windows join up.
            Some((from, old)) if old >= now => (from, old.max(until)),
            _ => (now, until),
        });
    }

    /// Whether a frame captured at `at` must be ignored.
    pub fn mutes(&self, at: Instant) -> bool {
        self.quiet.is_some_and(|(from, until)| at >= from && at < until)
    }

    /// Forgets the window (the cue was never played).
    pub fn clear(&mut self) {
        self.quiet = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }

    /// The dominant frequency of `s` around `candidates`, by correlation.
    fn strongest(s: &[f32], candidates: &[f32]) -> f32 {
        let power = |f: f32| {
            let (mut re, mut im) = (0f32, 0f32);
            for (i, x) in s.iter().enumerate() {
                let p = std::f32::consts::TAU * f * i as f32 / CUE_RATE as f32;
                re += x * p.cos();
                im += x * p.sin();
            }
            re * re + im * im
        };
        candidates
            .iter()
            .copied()
            .fold((0., 0.), |(bf, bp), f| {
                let p = power(f);
                if p > bp { (f, p) } else { (bf, bp) }
            })
            .0
    }

    #[test]
    fn the_cues_are_short_and_different() {
        for cue in Cue::ALL {
            let ms = cue.duration_ms();
            assert!((150..=450).contains(&ms), "{cue:?}: {ms} ms");
            let s = cue.samples(1.);
            assert_eq!(s.len(), (ms * CUE_RATE / 1000) as usize);
            let peak = s.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((peak - PEAK).abs() < 1e-3, "{cue:?} peaks at {peak}");
            // Starts and ends quietly: no clicks.
            assert!(s[0].abs() < 0.01 && s[s.len() - 1].abs() < 0.01, "{cue:?}");
        }
        assert!((150..=250).contains(&Cue::Listening.duration_ms()));
        assert!(Cue::Ended.duration_ms() > Cue::Listening.duration_ms() + 100);
        // Listening rises, Done falls.
        let notes = [523.25, 659.26, 783.99, 880.0];
        let listening = Cue::Listening.samples(1.);
        let (head, tail) = listening.split_at(listening.len() / 3);
        assert_eq!(strongest(head, &notes), 659.26);
        assert_eq!(strongest(&tail[tail.len() / 2..], &notes), 880.0);
        let done = Cue::Done.samples(1.);
        assert_eq!(strongest(&done[..done.len() / 3], &notes), 880.0);
        assert_eq!(strongest(&done[done.len() * 2 / 3..], &notes), 659.26);
        let ended = Cue::Ended.samples(1.);
        assert_eq!(strongest(&ended[ended.len() * 3 / 4..], &notes), 523.25);
    }

    #[test]
    fn volume_scales_and_the_wav_reads_back() {
        let full = Cue::Listening.samples(1.);
        let soft = Cue::Listening.samples(DEFAULT_VOLUME);
        assert!((rms(&soft) / rms(&full) - DEFAULT_VOLUME).abs() < 1e-3);
        assert!(Cue::Done.samples(0.).iter().all(|s| *s == 0.), "volume 0 is silent");
        assert!(Cue::Done.samples(3.).iter().all(|s| s.abs() <= PEAK + 1e-4), "clamped");
        let decoded = crate::wav::decode(&Cue::Ended.wav(0.5)).expect("a valid WAV");
        assert_eq!((decoded.rate, decoded.channels), (CUE_RATE, 1));
        assert_eq!(decoded.samples.len(), Cue::Ended.samples(0.5).len());
    }

    #[test]
    fn the_gate_ignores_the_mic_while_a_cue_plays() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut gate = CueGate::default();
        assert!(!gate.mutes(t0), "nothing played yet");
        gate.hold(t0, Cue::Listening.quiet_ms());
        assert!(gate.mutes(t0) && gate.mutes(ms(200)));
        assert!(!gate.mutes(ms(u64::from(Cue::Listening.quiet_ms()))), "over after its echo");
        // Frames captured before the cue (waiting in the backlog) are kept.
        assert!(!gate.mutes(t0 - Duration::from_millis(20)));
        // A second cue while the first plays extends the window.
        gate.hold(ms(300), 400);
        assert!(gate.mutes(ms(650)) && !gate.mutes(ms(700)));
        assert!(!gate.mutes(t0 - Duration::from_millis(1)));
        gate.clear();
        assert!(!gate.mutes(ms(320)));
    }
}
