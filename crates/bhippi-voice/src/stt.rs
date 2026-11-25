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

/// What engines could run right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Available {
    /// A Deepgram key is saved.
    pub deepgram_key: bool,
    /// The local Whisper model file is installed.
    pub whisper_model: bool,
    /// This build includes local Whisper (the `local-whisper` feature).
    pub whisper_built: bool,
}

impl Available {
    pub fn new(deepgram_key: Option<&str>, whisper_model: Option<&std::path::Path>) -> Self {
        Self {
            deepgram_key: deepgram_key.is_some_and(|k| !k.trim().is_empty()),
            whisper_model: whisper_model.is_some_and(|p| p.is_file()),
            whisper_built: WHISPER_BUILT,
        }
    }

    fn whisper(self) -> bool {
        self.whisper_model && self.whisper_built
    }
}

/// Local Whisper is compiled into this build.
pub const WHISPER_BUILT: bool = cfg!(feature = "local-whisper");

/// The engine that will run, and why (for Settings › Voice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// Never [`Engine::Automatic`].
    pub engine: Engine,
    pub reason: &'static str,
}

/// Picks the engine for `chosen`: a forced engine stays itself (and fails
/// when it is made, if it cannot run); Automatic takes Deepgram if a key is
/// saved, else local Whisper if its model is installed, else Windows.
pub fn resolve(chosen: Engine, available: Available) -> Resolved {
    let (engine, reason) = match chosen {
        Engine::Automatic if available.deepgram_key => {
            (Engine::Deepgram, "A Deepgram key is saved, so Deepgram is used.")
        }
        Engine::Automatic if available.whisper() => (
            Engine::Whisper,
            "No Deepgram key; the local Whisper model is installed, so it runs on this PC.",
        ),
        Engine::Automatic if available.whisper_built => (
            Engine::Windows,
            "No Deepgram key and no local Whisper model yet, so Windows' built-in              recogniser is used.",
        ),
        Engine::Automatic => (
            Engine::Windows,
            "No Deepgram key, and this build has no local Whisper, so Windows' built-in              recogniser is used.",
        ),
        forced => (forced, "Chosen above."),
    };
    Resolved { engine, reason }
}

/// Makes the engine chosen in Settings (Automatic resolved first). Runs on
/// the voice thread (the Windows engine's COM objects live there).
pub fn create(
    engine: Engine,
    deepgram_key: Option<&str>,
    whisper_model: Option<&std::path::Path>,
) -> Result<Box<dyn SpeechToText>, VoiceError> {
    let available = Available::new(deepgram_key, whisper_model);
    match resolve(engine, available).engine {
        Engine::Automatic | Engine::Windows => windows_engine(),
        Engine::Whisper => whisper_engine(whisper_model.filter(|_| available.whisper_model)),
        Engine::Deepgram => match deepgram_key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(key) => Ok(Box::new(crate::deepgram::Deepgram::new(key.to_string()))),
            None => {
                Err(VoiceError::Unavailable("Deepgram needs an API key (Settings › Voice).".into()))
            }
        },
    }
}

#[cfg(feature = "local-whisper")]
fn whisper_engine(model: Option<&std::path::Path>) -> Result<Box<dyn SpeechToText>, VoiceError> {
    match model {
        Some(path) => Ok(Box::new(crate::whisper::LocalWhisper::load(path)?)),
        None => Err(VoiceError::Unavailable(
            "Local Whisper needs its voice model: download it in Settings › Voice.".into(),
        )),
    }
}

#[cfg(not(feature = "local-whisper"))]
fn whisper_engine(_: Option<&std::path::Path>) -> Result<Box<dyn SpeechToText>, VoiceError> {
    Err(VoiceError::Unavailable("This build of Bhippi does not include local Whisper.".into()))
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

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_BUILT: Available =
        Available { deepgram_key: true, whisper_model: true, whisper_built: true };

    #[test]
    fn automatic_prefers_deepgram_then_whisper_then_windows() {
        let pick = |a| resolve(Engine::Automatic, a).engine;
        assert_eq!(pick(ALL_BUILT), Engine::Deepgram);
        assert_eq!(pick(Available { deepgram_key: false, ..ALL_BUILT }), Engine::Whisper);
        let no_model = Available { deepgram_key: false, whisper_model: false, ..ALL_BUILT };
        assert_eq!(pick(no_model), Engine::Windows);
        // A model on disk is no use to a build without Whisper.
        let not_built = Available { deepgram_key: false, whisper_built: false, ..ALL_BUILT };
        assert_eq!(pick(not_built), Engine::Windows);
        assert_ne!(
            resolve(Engine::Automatic, no_model).reason,
            resolve(Engine::Automatic, not_built).reason
        );
        assert_eq!(pick(Available::default()), Engine::Windows);
    }

    #[test]
    fn a_forced_engine_is_kept_even_when_it_cannot_run() {
        for engine in [Engine::Deepgram, Engine::Whisper, Engine::Windows] {
            for available in [ALL_BUILT, Available::default()] {
                let resolved = resolve(engine, available);
                assert_eq!(resolved.engine, engine);
                assert_eq!(resolved.reason, "Chosen above.");
            }
        }
    }

    #[test]
    fn availability_reads_the_key_and_the_model_file() {
        assert!(!Available::new(Some("  "), None).deepgram_key);
        assert!(Available::new(Some("key"), None).deepgram_key);
        let missing = std::env::temp_dir().join("bhippi-no-such-model.bin");
        assert!(!Available::new(None, Some(&missing)).whisper_model);
        let dir = std::env::temp_dir().join(format!("bhippi-stt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("model.bin");
        std::fs::write(&file, b"x").unwrap();
        assert!(Available::new(None, Some(&file)).whisper_model);
        assert!(!Available::new(None, Some(&dir)).whisper_model, "a folder is not a model");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forced_engines_that_cannot_run_explain_why() {
        let err = |e| create(e, None, None).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err(Engine::Deepgram).contains("API key"));
        assert!(err(Engine::Whisper).contains("Whisper"));
    }
}
