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

    /// Starts live recognition (words while speaking). `Ok(false)`: this
    /// engine only does whole segments (the default), so nothing is streamed.
    fn stream_start(&mut self) -> Result<bool, VoiceError> {
        Ok(false)
    }

    /// Starts live recognition for one conversation turn, with the engine's
    /// own end-of-speech detection set as `options` asks (when it has one).
    fn stream_start_with(&mut self, options: &StreamOptions) -> Result<bool, VoiceError> {
        let _ = options;
        self.stream_start()
    }

    /// Whether the text comes with punctuation (a missing full stop then
    /// suggests the speaker is not done).
    fn punctuates(&self) -> bool {
        true
    }

    /// Feeds one frame to the live recognition; what was heard since.
    fn stream_push(&mut self, _frame: &[f32]) -> Result<Vec<Heard>, VoiceError> {
        Ok(Vec::new())
    }

    /// Ends the live recognition after the audio so far; the last words.
    fn stream_finish(&mut self) -> Result<Vec<Heard>, VoiceError> {
        Ok(Vec::new())
    }

    /// Drops the live recognition without waiting for its words.
    fn stream_cancel(&mut self) {}
}

/// How a conversation turn's live recognition is set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamOptions {
    /// Silence that finalises the words so far.
    pub endpointing_ms: Option<u32>,
    /// Silence after the last word that the engine reports as the end of
    /// an utterance.
    pub utterance_end_ms: Option<u32>,
}

/// Words from live recognition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub text: String,
    /// Final for this stretch of speech; otherwise a guess that the next
    /// interim or final result replaces.
    pub is_final: bool,
}

impl Heard {
    pub fn interim(text: &str) -> Self {
        Self { text: text.into(), is_final: false }
    }

    pub fn last(text: &str) -> Self {
        Self { text: text.into(), is_final: true }
    }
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
/// With `live`, it streams: each pushed frame takes the next scripted batch
/// of [`Heard`]s (none once they run out), and finishing gives `tail`.
#[derive(Debug, Default)]
pub struct Scripted {
    pub replies: std::collections::VecDeque<String>,
    /// The `phrases` each call was given.
    pub calls: Vec<Vec<String>>,
    pub live: Option<std::collections::VecDeque<Vec<Heard>>>,
    pub tail: Vec<Heard>,
    /// A live recognition is running.
    pub streaming: bool,
    /// Live recognitions started.
    pub starts: usize,
    /// Frames pushed to live recognition.
    pub pushed: usize,
}

impl Scripted {
    pub fn new(replies: &[&str]) -> Self {
        Self { replies: replies.iter().map(|s| s.to_string()).collect(), ..Self::default() }
    }

    pub fn live(batches: Vec<Vec<Heard>>, tail: Vec<Heard>) -> Self {
        Self { live: Some(batches.into()), tail, ..Self::default() }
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

    fn stream_start(&mut self) -> Result<bool, VoiceError> {
        self.streaming = self.live.is_some();
        self.starts += 1;
        Ok(self.streaming)
    }

    fn stream_push(&mut self, _: &[f32]) -> Result<Vec<Heard>, VoiceError> {
        self.pushed += 1;
        Ok(self.live.as_mut().and_then(|l| l.pop_front()).unwrap_or_default())
    }

    fn stream_finish(&mut self) -> Result<Vec<Heard>, VoiceError> {
        self.streaming = false;
        Ok(std::mem::take(&mut self.tail))
    }

    fn stream_cancel(&mut self) {
        self.streaming = false;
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
