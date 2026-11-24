//! Voice input for the Orchestrator bubble's mic button: the hook the voice
//! phase fills in (VAD, speech-to-text, sending on end of speech). Nothing
//! records audio yet; [`NoVoice`] says so.

/// What a voice engine tells the bubble.
#[derive(Debug, Clone, PartialEq, Eq)]
// Only the voice phase's engines make the listening variants.
#[allow(dead_code)]
pub enum VoiceUpdate {
    /// Words heard so far, replaced as recognition improves.
    Partial(String),
    /// The user stopped speaking: send this text.
    Final(String),
    /// Listening stopped (by the user or the engine).
    Stopped,
    /// Why voice cannot be used right now.
    Unavailable(String),
}

/// A source of dictated text. The bubble calls `start` when the mic button is
/// pressed and `stop` when it is pressed again or the bubble closes; the
/// engine answers through `poll` (called each frame while listening).
pub trait VoiceInput {
    /// A short name for Settings and tooltips ("Off", "whisper.cpp", …).
    fn name(&self) -> &str;
    fn is_available(&self) -> bool;
    fn is_listening(&self) -> bool;
    fn start(&mut self) -> VoiceUpdate;
    fn stop(&mut self);
    /// The next update, if any.
    fn poll(&mut self) -> Option<VoiceUpdate>;
}

/// Voice is not built yet: the mic explains that and never listens.
#[derive(Debug, Default)]
pub struct NoVoice;

pub const NOT_YET: &str =
    "Voice input is coming in a later update. Type to the Orchestrator for now.";

impl VoiceInput for NoVoice {
    fn name(&self) -> &str {
        "Off"
    }

    fn is_available(&self) -> bool {
        false
    }

    fn is_listening(&self) -> bool {
        false
    }

    fn start(&mut self) -> VoiceUpdate {
        VoiceUpdate::Unavailable(NOT_YET.into())
    }

    fn stop(&mut self) {}

    fn poll(&mut self) -> Option<VoiceUpdate> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_never_listens() {
        let mut voice = NoVoice;
        assert!(!voice.is_available());
        assert_eq!(voice.start(), VoiceUpdate::Unavailable(NOT_YET.into()));
        assert!(!voice.is_listening());
        assert_eq!(voice.poll(), None);
        voice.stop();
    }
}
