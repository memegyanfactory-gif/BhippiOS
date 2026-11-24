//! Voice input for the Orchestrator bubble's mic button. The real engine is
//! [`bhippi_voice::VoiceService`] (mic, VAD, speech-to-text on its own
//! thread); its updates reach the bubble through the shell's voice event
//! loop. [`FakeVoice`] feeds a made-up level stream for the smoke run's
//! screenshots without touching the mic; [`NoVoice`] is what is left when
//! the service is not running.

use std::time::{Duration, Instant};

use bhippi_voice::VoiceService;
pub use bhippi_voice::VoiceUpdate;

/// A source of dictated text for the bubble. `start` and `stop` answer at
/// once when they can; later updates come from `poll` (called each frame)
/// or, for the service, from the shell's voice event loop.
pub trait VoiceInput {
    /// A short name for tooltips ("Windows", "Off", …).
    fn name(&self) -> &str;
    /// Starts listening. `Some` is an immediate answer (listening, or why not).
    fn start(&mut self) -> Option<VoiceUpdate>;
    /// Stops listening; with `send`, what was said becomes the message.
    fn stop(&mut self, send: bool);
    /// The next update, if any.
    fn poll(&mut self) -> Option<VoiceUpdate> {
        None
    }
}

/// No voice engine (the smoke run, or the service could not start).
#[derive(Debug, Default)]
pub struct NoVoice;

pub const NOT_RUNNING: &str = "Voice is not available in this session. Type to the Orchestrator.";

impl VoiceInput for NoVoice {
    fn name(&self) -> &str {
        "Off"
    }

    fn start(&mut self) -> Option<VoiceUpdate> {
        Some(VoiceUpdate::Unavailable(NOT_RUNNING.into()))
    }

    fn stop(&mut self, _: bool) {}
}

/// The real thing: the voice service's utterance mode.
pub struct ServiceVoice {
    service: VoiceService,
    engine: &'static str,
}

impl ServiceVoice {
    pub fn new(service: VoiceService, engine: &'static str) -> Self {
        Self { service, engine }
    }
}

impl VoiceInput for ServiceVoice {
    fn name(&self) -> &str {
        self.engine
    }

    fn start(&mut self) -> Option<VoiceUpdate> {
        self.service.start_utterance();
        None
    }

    fn stop(&mut self, send: bool) {
        self.service.stop_utterance(send);
    }
}

/// A made-up voice for screenshots: listens forever with a lively level and
/// never opens the mic.
#[derive(Debug)]
pub struct FakeVoice {
    started: Option<Instant>,
    last: Instant,
}

impl Default for FakeVoice {
    fn default() -> Self {
        Self { started: None, last: Instant::now() }
    }
}

impl FakeVoice {
    /// The level at `t` seconds: syllable-like bursts.
    pub fn level_at(t: f32) -> f32 {
        let syllables = (t * 9.).sin().abs();
        let words = 0.55 + 0.45 * (t * 1.7).sin();
        (0.12 + 0.85 * syllables * words).clamp(0., 1.)
    }
}

impl VoiceInput for FakeVoice {
    fn name(&self) -> &str {
        "Demo"
    }

    fn start(&mut self) -> Option<VoiceUpdate> {
        self.started = Some(Instant::now());
        Some(VoiceUpdate::Listening)
    }

    fn stop(&mut self, _: bool) {
        self.started = None;
    }

    fn poll(&mut self) -> Option<VoiceUpdate> {
        let started = self.started?;
        // About 50 levels a second, like the real mic.
        if self.last.elapsed() < Duration::from_millis(20) {
            return None;
        }
        self.last = Instant::now();
        Some(VoiceUpdate::Level(Self::level_at(started.elapsed().as_secs_f32())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_voice_explains_itself() {
        let mut voice = NoVoice;
        assert_eq!(voice.start(), Some(VoiceUpdate::Unavailable(NOT_RUNNING.into())));
        assert_eq!(voice.poll(), None);
        voice.stop(true);
    }

    #[test]
    fn the_fake_voice_only_moves_while_listening() {
        let mut voice = FakeVoice::default();
        assert_eq!(voice.poll(), None);
        assert_eq!(voice.start(), Some(VoiceUpdate::Listening));
        std::thread::sleep(Duration::from_millis(25));
        assert!(matches!(voice.poll(), Some(VoiceUpdate::Level(l)) if (0. ..=1.).contains(&l)));
        voice.stop(false);
        assert_eq!(voice.poll(), None);
        for i in 0..100 {
            let l = FakeVoice::level_at(i as f32 * 0.05);
            assert!((0. ..=1.).contains(&l));
        }
    }
}
