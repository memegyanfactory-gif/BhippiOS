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

    /// Something the user should know once (another engine stands in).
    fn take_notice(&mut self) -> Option<String> {
        None
    }
}

/// How long the stand-in recogniser is used before the online one is tried
/// again.
const STAND_IN_FOR: std::time::Duration = std::time::Duration::from_secs(60);

type MakeEngine = Box<dyn FnMut() -> Result<Box<dyn SpeechToText>, VoiceError>>;

/// An online recogniser with one on this PC behind it: when the service
/// cannot be reached, the same words are recognised here instead, so
/// nothing the user said is lost.
pub struct WithStandIn {
    online: Box<dyn SpeechToText>,
    make: MakeEngine,
    local: Option<Box<dyn SpeechToText>>,
    down_until: Option<std::time::Instant>,
    notice: Option<String>,
}

impl WithStandIn {
    pub fn new(online: Box<dyn SpeechToText>, make: MakeEngine) -> Self {
        Self { online, make, local: None, down_until: None, notice: None }
    }

    fn is_down(&self) -> bool {
        self.down_until.is_some_and(|t| std::time::Instant::now() < t)
    }

    /// The local engine (made on first need), noting why it is used.
    fn failed(&mut self, err: &VoiceError) {
        if self.down_until.is_none() {
            self.notice = Some(format!("{err}. Listening with this PC's own recogniser for now."));
        }
        self.down_until = Some(std::time::Instant::now() + STAND_IN_FOR);
    }

    fn local(&mut self) -> Result<&mut Box<dyn SpeechToText>, VoiceError> {
        if self.local.is_none() {
            self.local = Some((self.make)()?);
        }
        self.local.as_mut().ok_or_else(|| VoiceError::Unavailable("No recogniser.".into()))
    }

    fn start(&mut self, options: Option<&StreamOptions>) -> Result<bool, VoiceError> {
        if self.is_down() {
            return Ok(false);
        }
        let started = match options {
            Some(options) => self.online.stream_start_with(options),
            None => self.online.stream_start(),
        };
        match started {
            Ok(live) => {
                self.down_until = None;
                Ok(live)
            }
            Err(err) => {
                self.failed(&err);
                Ok(false)
            }
        }
    }
}

impl SpeechToText for WithStandIn {
    fn name(&self) -> &'static str {
        self.online.name()
    }

    fn transcribe(&mut self, audio: &[f32], phrases: &[String]) -> Result<String, VoiceError> {
        let why = if self.is_down() {
            None
        } else {
            match self.online.transcribe(audio, phrases) {
                Ok(text) => {
                    self.down_until = None;
                    return Ok(text);
                }
                Err(err) => {
                    self.failed(&err);
                    Some(err)
                }
            }
        };
        match self.local() {
            Ok(local) => local.transcribe(audio, phrases),
            Err(none) => Err(why.unwrap_or(none)),
        }
    }

    fn stream_start(&mut self) -> Result<bool, VoiceError> {
        self.start(None)
    }

    fn stream_start_with(&mut self, options: &StreamOptions) -> Result<bool, VoiceError> {
        self.start(Some(options))
    }

    fn punctuates(&self) -> bool {
        match &self.local {
            Some(local) if self.is_down() => local.punctuates(),
            _ => self.online.punctuates(),
        }
    }

    fn stream_push(&mut self, frame: &[f32]) -> Result<Vec<Heard>, VoiceError> {
        let heard = self.online.stream_push(frame);
        if let Err(err) = &heard {
            self.failed(err);
        }
        heard
    }

    fn stream_finish(&mut self) -> Result<Vec<Heard>, VoiceError> {
        self.online.stream_finish()
    }

    fn stream_cancel(&mut self) {
        self.online.stream_cancel();
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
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
            "No Deepgram key and no local Whisper model yet, so Windows' built-in recogniser is used.",
        ),
        Engine::Automatic => (
            Engine::Windows,
            "No Deepgram key, and this build has no local Whisper, so Windows' built-in recogniser is used.",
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
            Some(key) => {
                let model = whisper_model.filter(|_| available.whisper()).map(|p| p.to_path_buf());
                Ok(Box::new(WithStandIn::new(
                    Box::new(crate::deepgram::Deepgram::new(key.to_string())),
                    Box::new(move || match &model {
                        Some(path) => whisper_engine(Some(path)).or_else(|_| windows_engine()),
                        None => windows_engine(),
                    }),
                )))
            }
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

    /// An online engine whose service is gone.
    struct Offline(std::rc::Rc<std::cell::Cell<usize>>);

    impl SpeechToText for Offline {
        fn name(&self) -> &'static str {
            "Offline"
        }
        fn transcribe(&mut self, _: &[f32], _: &[String]) -> Result<String, VoiceError> {
            self.0.set(self.0.get() + 1);
            Err(VoiceError::Deepgram("could not reach api.deepgram.com".into()))
        }
        fn stream_start(&mut self) -> Result<bool, VoiceError> {
            self.0.set(self.0.get() + 1);
            Err(VoiceError::Deepgram("could not reach api.deepgram.com".into()))
        }
    }

    #[test]
    fn words_are_recognised_here_when_the_service_is_unreachable() {
        let tries = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut stt = WithStandIn::new(
            Box::new(Offline(tries.clone())),
            Box::new(|| Ok(Box::new(Scripted::new(&["Open the browser.", "And close it."])))),
        );
        assert_eq!(stt.transcribe(&[0.1], &[]).unwrap(), "Open the browser.");
        assert!(stt.take_notice().unwrap().contains("own recogniser"));
        // The dead service is not asked again for a while, nor complained about.
        assert_eq!(stt.transcribe(&[0.1], &[]).unwrap(), "And close it.");
        assert!(!stt.stream_start().unwrap(), "no live words: segment by segment");
        assert_eq!((tries.get(), stt.take_notice()), (1, None));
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
