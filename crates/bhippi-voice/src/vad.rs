//! Energy-based voice activity detection: a small state machine over 20 ms
//! frames that tracks the room's noise floor and cuts speech segments.
//!
//! A frame is "loud" when its level is a margin above the noise floor (and
//! above an absolute minimum). A few loud frames in a row start a segment
//! (with a short pre-roll so the first syllable is kept); a run of quiet
//! frames as long as the hangover ends it. Segments shorter than the minimum
//! speech length (a click, a cough) are dropped; very long ones are cut.

use std::collections::VecDeque;

use crate::{FRAME, SAMPLE_RATE};

const FRAME_MS: u32 = (FRAME as u32 * 1000) / SAMPLE_RATE;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadConfig {
    /// Loud frames in a row that start speech.
    pub start_frames: usize,
    /// Quiet time that ends speech (end-of-speech delay).
    pub hangover_ms: u32,
    /// Audio kept from before speech started.
    pub preroll_ms: u32,
    /// Segments with less speech than this are dropped.
    pub min_speech_ms: u32,
    /// Segments are cut at this length.
    pub max_segment_ms: u32,
    /// How far above the noise floor counts as speech, in dB.
    pub margin_db: f32,
    /// Never speech below this level, in dBFS.
    pub floor_min_db: f32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            start_frames: 3,
            hangover_ms: 800,
            preroll_ms: 300,
            min_speech_ms: 200,
            max_segment_ms: 15_000,
            margin_db: 10.,
            floor_min_db: -50.,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum VadEvent {
    /// Speech began (the segment is still being collected).
    SpeechStart,
    /// Speech ended: the whole segment, pre-roll included.
    SpeechEnd(Vec<f32>),
    /// Something loud that was too short to be speech.
    Discarded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Silence,
    Speech,
}

#[derive(Debug, Clone)]
pub struct Vad {
    config: VadConfig,
    state: State,
    /// Noise floor estimate, dBFS.
    floor_db: f32,
    loud_run: usize,
    quiet_run: usize,
    speech_frames: usize,
    /// Sum of the segment's frame levels, for learning steady noise.
    segment_db: f32,
    segment_frames: usize,
    preroll: VecDeque<Vec<f32>>,
    segment: Vec<f32>,
}

impl Default for Vad {
    fn default() -> Self {
        Self::new(VadConfig::default())
    }
}

impl Vad {
    pub fn new(config: VadConfig) -> Self {
        Self {
            config,
            state: State::Silence,
            floor_db: -60.,
            loud_run: 0,
            quiet_run: 0,
            speech_frames: 0,
            segment_db: 0.,
            segment_frames: 0,
            preroll: VecDeque::new(),
            segment: Vec::new(),
        }
    }

    pub fn config(&self) -> VadConfig {
        self.config
    }

    pub fn set_hangover_ms(&mut self, ms: u32) {
        self.config.hangover_ms = ms;
    }

    pub fn in_speech(&self) -> bool {
        self.state == State::Speech
    }

    /// The current noise floor, dBFS.
    pub fn noise_floor_db(&self) -> f32 {
        self.floor_db
    }

    /// Starts from a floor learned elsewhere (the same room, another listener).
    pub fn set_floor_db(&mut self, db: f32) {
        if db.is_finite() {
            self.floor_db = db.clamp(-90., -10.);
        }
    }

    /// Forgets everything (a new utterance starts clean). The noise floor is kept.
    pub fn reset(&mut self) {
        self.state = State::Silence;
        self.loud_run = 0;
        self.quiet_run = 0;
        self.speech_frames = 0;
        self.segment_db = 0.;
        self.segment_frames = 0;
        self.preroll.clear();
        self.segment.clear();
    }

    /// Ends speech now (the user pressed stop): the segment so far, if it
    /// holds enough speech.
    pub fn flush(&mut self) -> Option<Vec<f32>> {
        let enough = self.state == State::Speech && self.speech_frames >= self.min_speech_frames();
        let segment = std::mem::take(&mut self.segment);
        self.reset();
        enough.then_some(segment)
    }

    fn frames(&self, ms: u32) -> usize {
        (ms / FRAME_MS.max(1)) as usize
    }

    fn min_speech_frames(&self) -> usize {
        self.frames(self.config.min_speech_ms).max(1)
    }

    /// Feeds one frame (any length, normally [`FRAME`] samples).
    pub fn push(&mut self, frame: &[f32]) -> Option<VadEvent> {
        let db = db_from_rms(rms(frame));
        let threshold = (self.floor_db + self.config.margin_db).max(self.config.floor_min_db);
        let loud = db > threshold;

        match self.state {
            State::Silence => {
                // The floor follows quiet frames quickly down and slowly up.
                if !loud {
                    let rate = if db < self.floor_db { 0.3 } else { 0.05 };
                    self.floor_db += (db - self.floor_db) * rate;
                }
                self.preroll.push_back(frame.to_vec());
                let keep = self.frames(self.config.preroll_ms).max(self.config.start_frames);
                while self.preroll.len() > keep {
                    self.preroll.pop_front();
                }
                self.loud_run = if loud { self.loud_run + 1 } else { 0 };
                if self.loud_run >= self.config.start_frames {
                    self.state = State::Speech;
                    self.segment = self.preroll.drain(..).flatten().collect();
                    self.speech_frames = self.loud_run;
                    self.quiet_run = 0;
                    return Some(VadEvent::SpeechStart);
                }
                None
            }
            State::Speech => {
                self.segment.extend_from_slice(frame);
                self.segment_db += db;
                self.segment_frames += 1;
                if loud {
                    self.speech_frames += 1;
                    self.quiet_run = 0;
                } else {
                    self.quiet_run += 1;
                }
                let too_long = self.segment.len()
                    >= (self.config.max_segment_ms as usize * SAMPLE_RATE as usize) / 1000;
                if self.quiet_run >= self.frames(self.config.hangover_ms).max(1) || too_long {
                    let enough = self.speech_frames >= self.min_speech_frames();
                    let segment = std::mem::take(&mut self.segment);
                    // A segment that never paused is likely steady noise (a fan):
                    // learn it as the floor so it does not start speech again.
                    let learned = (too_long && self.segment_frames > 0)
                        .then(|| self.segment_db / self.segment_frames as f32 - 3.);
                    self.reset();
                    if let Some(floor) = learned {
                        self.floor_db = self.floor_db.max(floor);
                    }
                    return Some(if enough {
                        VadEvent::SpeechEnd(segment)
                    } else {
                        VadEvent::Discarded
                    });
                }
                None
            }
        }
    }
}

pub fn rms(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.;
    }
    (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt()
}

pub fn db_from_rms(rms: f32) -> f32 {
    20. * rms.max(1e-6).log10()
}

/// A 0–1 level for meters: −60 dBFS and below is 0, −10 dBFS and above is 1.
pub fn level_from_rms(rms: f32) -> f32 {
    ((db_from_rms(rms) + 60.) / 50.).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(amplitude: f32) -> Vec<f32> {
        (0..FRAME).map(|i| amplitude * (i as f32 * 0.2).sin()).collect()
    }

    fn quiet() -> Vec<f32> {
        tone(0.0005)
    }

    fn loud() -> Vec<f32> {
        tone(0.2)
    }

    /// Feeds frames, collecting events.
    fn run(vad: &mut Vad, frames: impl IntoIterator<Item = Vec<f32>>) -> Vec<VadEvent> {
        frames.into_iter().filter_map(|f| vad.push(&f)).collect()
    }

    fn repeat(frame: Vec<f32>, n: usize) -> Vec<Vec<f32>> {
        vec![frame; n]
    }

    #[test]
    fn silence_never_starts_speech() {
        let mut vad = Vad::default();
        assert!(run(&mut vad, repeat(quiet(), 200)).is_empty());
        assert!(!vad.in_speech());
    }

    #[test]
    fn speech_then_silence_makes_one_segment_with_preroll() {
        let mut vad = Vad::default();
        let mut frames = repeat(quiet(), 50);
        frames.extend(repeat(loud(), 40)); // 800 ms
        frames.extend(repeat(quiet(), 60)); // 1.2 s
        let events = run(&mut vad, frames);
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0], VadEvent::SpeechStart);
        let VadEvent::SpeechEnd(segment) = &events[1] else { panic!("{events:?}") };
        // 40 loud frames + up to 15 pre-roll frames + 40 hangover frames.
        let frames = segment.len() / FRAME;
        assert!((80..=96).contains(&frames), "{frames}");
        assert!(!vad.in_speech());
    }

    #[test]
    fn a_click_is_discarded() {
        let mut vad = Vad::default();
        let mut frames = repeat(quiet(), 30);
        frames.extend(repeat(loud(), 4)); // 80 ms, under the 200 ms minimum
        frames.extend(repeat(quiet(), 60));
        let events = run(&mut vad, frames);
        assert_eq!(events, vec![VadEvent::SpeechStart, VadEvent::Discarded]);
    }

    #[test]
    fn two_loud_frames_do_not_start_speech() {
        let mut vad = Vad::default();
        let mut frames = repeat(quiet(), 30);
        frames.extend(repeat(loud(), 2));
        frames.extend(repeat(quiet(), 30));
        assert!(run(&mut vad, frames).is_empty());
    }

    #[test]
    fn short_pauses_stay_in_one_segment() {
        let mut vad = Vad::default();
        let mut frames = repeat(quiet(), 30);
        for _ in 0..3 {
            frames.extend(repeat(loud(), 20));
            frames.extend(repeat(quiet(), 15)); // 300 ms pause < 800 ms hangover
        }
        frames.extend(repeat(quiet(), 60));
        let events = run(&mut vad, frames);
        assert_eq!(events.len(), 2, "{events:?}");
    }

    #[test]
    fn the_hangover_is_the_end_of_speech_delay() {
        let mut vad = Vad::default();
        vad.set_hangover_ms(400);
        let mut frames = repeat(quiet(), 30);
        frames.extend(repeat(loud(), 20));
        frames.extend(repeat(quiet(), 19));
        let events = run(&mut vad, frames);
        assert_eq!(events, vec![VadEvent::SpeechStart]);
        assert!(matches!(vad.push(&quiet()), Some(VadEvent::SpeechEnd(_))));
    }

    #[test]
    fn long_speech_is_cut() {
        let config = VadConfig { max_segment_ms: 2_000, ..VadConfig::default() };
        let mut vad = Vad::new(config);
        let mut frames = repeat(quiet(), 30);
        frames.extend(repeat(loud(), 101));
        let events = run(&mut vad, frames);
        assert!(matches!(events.last(), Some(VadEvent::SpeechEnd(s)) if s.len() >= 100 * FRAME));
    }

    #[test]
    fn steady_noise_is_learned_after_one_long_segment() {
        let config = VadConfig { max_segment_ms: 2_000, ..VadConfig::default() };
        let mut vad = Vad::new(config);
        let noise = tone(0.04);
        let events = run(&mut vad, repeat(noise.clone(), 110));
        assert!(events.iter().any(|e| matches!(e, VadEvent::SpeechEnd(_))), "{events:?}");
        // From now on the same noise is the floor…
        assert!(run(&mut vad, repeat(noise, 300)).is_empty());
        // …and speech well above it still starts.
        assert_eq!(run(&mut vad, repeat(tone(0.5), 5)), vec![VadEvent::SpeechStart]);
    }

    #[test]
    fn the_floor_follows_quiet_rooms() {
        let mut vad = Vad::default();
        run(&mut vad, repeat(tone(0.002), 300));
        let floor = vad.noise_floor_db();
        assert!(floor > -60. && floor < -55., "{floor}");
        assert_eq!(run(&mut vad, repeat(loud(), 5)), vec![VadEvent::SpeechStart]);
    }

    #[test]
    fn flush_returns_speech_in_progress() {
        let mut vad = Vad::default();
        run(&mut vad, repeat(quiet(), 20));
        run(&mut vad, repeat(loud(), 30));
        let segment = vad.flush().expect("speech in progress");
        assert!(segment.len() >= 30 * FRAME);
        assert!(!vad.in_speech());
        assert_eq!(vad.flush(), None);
    }

    #[test]
    fn levels_map_to_zero_one() {
        assert_eq!(level_from_rms(0.), 0.);
        assert_eq!(level_from_rms(1.), 1.);
        let mid = level_from_rms(rms(&tone(0.02)));
        assert!(mid > 0.2 && mid < 0.8, "{mid}");
    }
}
