//! Speech-to-text engines. Each turns one VAD segment (16 kHz mono f32)
//! into text.

use crate::VoiceError;
use crate::settings::Engine;

pub trait SpeechToText {
    fn name(&self) -> &'static str;

    /// Transcribes one segment. `phrases`, when not empty, are the phrases
    /// the caller listens for (wake word, commands): engines with constrained
    /// grammars listen for them alongside free dictation; others may use them
    /// as hints or ignore them. An empty string means nothing was recognised.
    fn transcribe(&mut self, audio: &[f32], phrases: &[String]) -> Result<String, VoiceError>;
}

/// Makes the engine chosen in Settings. Runs on the voice thread (the
/// Windows engine's COM objects live there).
pub fn create(
    engine: Engine,
    deepgram_key: Option<&str>,
) -> Result<Box<dyn SpeechToText>, VoiceError> {
    match engine {
        Engine::Windows => windows_engine(),
        Engine::Deepgram => match deepgram_key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(key) => Ok(Box::new(crate::deepgram::Deepgram::new(key.to_string()))),
            None => {
                Err(VoiceError::Unavailable("Deepgram needs an API key (Settings › Voice).".into()))
            }
        },
    }
}

#[cfg(windows)]
fn windows_engine() -> Result<Box<dyn SpeechToText>, VoiceError> {
    Ok(Box::new(crate::windows_stt::WindowsSpeech::new()?))
}

#[cfg(not(windows))]
fn windows_engine() -> Result<Box<dyn SpeechToText>, VoiceError> {
    Err(VoiceError::Unavailable("Windows speech recognition needs Windows.".into()))
}

/// A scripted engine for tests: returns the given texts in order, then "".
#[derive(Debug, Default)]
pub struct Scripted {
    pub replies: std::collections::VecDeque<String>,
    /// The `phrases` each call was given.
    pub calls: Vec<Vec<String>>,
}

impl Scripted {
    pub fn new(replies: &[&str]) -> Self {
        Self { replies: replies.iter().map(|s| s.to_string()).collect(), calls: Vec::new() }
    }
}

impl SpeechToText for Scripted {
    fn name(&self) -> &'static str {
        "Scripted"
    }

    fn transcribe(&mut self, _: &[f32], phrases: &[String]) -> Result<String, VoiceError> {
        self.calls.push(phrases.to_vec());
        Ok(self.replies.pop_front().unwrap_or_default())
    }
}
