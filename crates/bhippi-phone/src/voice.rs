//! Talking from the phone: its microphone's audio (16 kHz mono PCM16 in
//! base64 chunks) goes through Bhippi's own speech recognition (the engine
//! chosen in Settings › Voice), and the Orchestrator's spoken line comes
//! back for the phone to say. Audio stays in memory and is dropped after.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use base64::Engine as _;
use bhippi_protocol::spoken::{self, SpokenPlan};
use bhippi_voice::SpeechToText;
use bhippi_voice::stt::StreamOptions;
use bhippi_voice::wake::{WakeMatcher, words};

/// At most a minute of speech per turn.
pub const MAX_SAMPLES: usize = 16_000 * 60;

/// What the phone's voice needs from Bhippi.
pub trait VoiceBackend: Send + Sync {
    /// Makes the speech engine (on the calling thread; it is used there).
    fn engine(&self) -> Result<Box<dyn SpeechToText>, String>;
    /// The wake word, the stop phrase and the matching sensitivity.
    fn phrases(&self) -> (String, String, f32);
    /// Windows' voice reading `text`, as a WAV file.
    fn synthesize(&self, text: &str) -> Result<Vec<u8>, String>;
}

/// Bhippi's voice settings and engines.
pub struct SystemVoice {
    store: bhippi_core::SharedStore,
    whisper_model: Option<std::path::PathBuf>,
    deepgram_key: Arc<dyn Fn() -> Option<String> + Send + Sync>,
}

impl SystemVoice {
    pub fn new(
        store: bhippi_core::SharedStore,
        whisper_model: Option<std::path::PathBuf>,
        deepgram_key: impl Fn() -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        Self { store, whisper_model, deepgram_key: Arc::new(deepgram_key) }
    }

    fn settings(&self) -> bhippi_voice::VoiceSettings {
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        bhippi_voice::VoiceSettings::load(&store)
    }
}

impl VoiceBackend for SystemVoice {
    fn engine(&self) -> Result<Box<dyn SpeechToText>, String> {
        let key = (self.deepgram_key)();
        bhippi_voice::stt::create(
            self.settings().engine,
            key.as_deref(),
            self.whisper_model.as_deref(),
        )
        .map_err(|e| e.to_string())
    }

    fn phrases(&self) -> (String, String, f32) {
        let s = self.settings();
        (s.wake_word, s.stop_phrase, s.wake_sensitivity)
    }

    fn synthesize(&self, text: &str) -> Result<Vec<u8>, String> {
        bhippi_voice::tts::synthesize(text).map_err(|e| e.to_string())
    }
}

/// PCM16 little-endian in base64 to samples in -1..1.
pub fn decode_pcm(b64: &str) -> Option<Vec<f32>> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    if bytes.len() % 2 != 0 {
        return None;
    }
    Some(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect(),
    )
}

/// What one heard turn means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Send this text.
    Say(String),
    /// The stop phrase: end the conversation.
    Stop,
    /// Nothing was recognised.
    Nothing,
}

/// Reads a transcript: the stop phrase ends the conversation; a leading
/// wake phrase ("Hey Chamunda, …") is dropped from what is sent.
pub fn interpret(text: &str, wake: &WakeMatcher) -> Heard {
    let text = text.trim();
    if text.is_empty() {
        return Heard::Nothing;
    }
    if wake.is_stop(text) {
        return Heard::Stop;
    }
    let original: Vec<&str> = text.split_whitespace().collect();
    if let Some((score, start, len)) = wake.best_match(text)
        && score >= wake.threshold()
        && start <= 1
        && words(text).len() == original.len()
    {
        let rest = original[(start + len).min(original.len())..].join(" ");
        let rest = rest.trim_start_matches([',', '.', '!', '?', ' ']).trim().to_string();
        return if rest.is_empty() { Heard::Nothing } else { Heard::Say(rest) };
    }
    Heard::Say(text.to_string())
}

/// What a message from the voice thread says.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceOut {
    /// Live captions: settled words and the guess so far.
    Heard {
        text: String,
        interim: String,
    },
    Transcribing,
    Done(Heard),
    Failed(String),
}

/// Runs one turn on the calling thread: audio chunks arrive on `audio`
/// (`None` ends the turn), captions and the result go to `out`.
pub fn run_turn(
    backend: &dyn VoiceBackend,
    audio: Receiver<Option<Vec<f32>>>,
    out: &dyn Fn(VoiceOut),
) {
    let mut engine = match backend.engine() {
        Ok(engine) => engine,
        Err(why) => {
            out(VoiceOut::Failed(why));
            return;
        }
    };
    let (wake, stop, sensitivity) = backend.phrases();
    let matcher = WakeMatcher::with_stop(&wake, &stop, sensitivity);
    let streaming = engine.stream_start_with(&StreamOptions::default()).unwrap_or(false);
    let mut samples: Vec<f32> = Vec::new();
    let mut settled = String::new();
    let mut interim = String::new();
    let take =
        |heard: Vec<bhippi_voice::stt::Heard>, settled: &mut String, interim: &mut String| {
            if heard.is_empty() {
                return;
            }
            for h in heard {
                if h.is_final {
                    if !h.text.trim().is_empty() {
                        if !settled.is_empty() {
                            settled.push(' ');
                        }
                        settled.push_str(h.text.trim());
                    }
                    interim.clear();
                } else {
                    *interim = h.text;
                }
            }
            out(VoiceOut::Heard { text: settled.clone(), interim: interim.clone() });
        };
    loop {
        match audio.recv_timeout(Duration::from_secs(30)) {
            Ok(Some(chunk)) => {
                if samples.len() + chunk.len() > MAX_SAMPLES {
                    break;
                }
                if streaming {
                    // Live engines take 20 ms frames.
                    for frame in chunk.chunks(bhippi_voice::FRAME) {
                        match engine.stream_push(frame) {
                            Ok(heard) => take(heard, &mut settled, &mut interim),
                            Err(why) => {
                                engine.stream_cancel();
                                out(VoiceOut::Failed(why.to_string()));
                                return;
                            }
                        }
                    }
                }
                samples.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => {
                if streaming {
                    engine.stream_cancel();
                }
                return;
            }
        }
    }
    out(VoiceOut::Transcribing);
    let text = if streaming {
        match engine.stream_finish() {
            Ok(heard) => {
                take(heard, &mut settled, &mut interim);
                if settled.is_empty() { interim.clone() } else { settled.clone() }
            }
            Err(why) => {
                out(VoiceOut::Failed(why.to_string()));
                return;
            }
        }
    } else if samples.len() < 16_000 / 4 {
        String::new()
    } else {
        match engine.transcribe(&samples, &[]) {
            Ok(text) => text,
            Err(why) => {
                out(VoiceOut::Failed(why.to_string()));
                return;
            }
        }
    };
    out(VoiceOut::Done(interpret(&text, &matcher)));
}

/// What to say for a finished reply, the way the bubble picks it: the
/// reply's spoken line, a short plain reply as it is, else its first
/// sentence and a pointer to the chat.
pub fn spoken_reply(reply: &str) -> Option<String> {
    let text = match spoken::spoken_plan(reply, true) {
        SpokenPlan::Say(text) => text,
        SpokenPlan::Gist => {
            let gist = spoken::fallback_gist(reply);
            if gist.trim().is_empty() {
                spoken::DETAILS_IN_CHAT.to_string()
            } else {
                format!("{gist} {}", spoken::DETAILS_IN_CHAT)
            }
        }
        SpokenPlan::Wait => return None,
    };
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use bhippi_voice::stt::Scripted;

    use super::*;

    pub struct FakeVoice {
        pub replies: Mutex<Vec<String>>,
    }

    impl VoiceBackend for FakeVoice {
        fn engine(&self) -> Result<Box<dyn SpeechToText>, String> {
            let replies = self.replies.lock().unwrap().clone();
            let refs: Vec<&str> = replies.iter().map(String::as_str).collect();
            Ok(Box::new(Scripted::new(&refs)))
        }
        fn phrases(&self) -> (String, String, f32) {
            ("Chamunda".into(), "Chamunda stop".into(), 0.5)
        }
        fn synthesize(&self, _: &str) -> Result<Vec<u8>, String> {
            Ok(b"RIFF".to_vec())
        }
    }

    #[test]
    fn pcm_decodes_to_samples() {
        let bytes: Vec<u8> = [0i16, 16384, -32768].iter().flat_map(|s| s.to_le_bytes()).collect();
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        assert_eq!(decode_pcm(&b64).unwrap(), vec![0.0, 0.5, -1.0]);
        assert!(decode_pcm("not base64!").is_none());
        assert!(decode_pcm(&base64::engine::general_purpose::STANDARD.encode([1u8])).is_none());
    }

    #[test]
    fn wake_phrases_are_dropped_and_stop_ends() {
        let m = WakeMatcher::with_stop("Chamunda", "Chamunda stop", 0.5);
        assert_eq!(
            interpret("Hey Chamunda what's running", &m),
            Heard::Say("what's running".into())
        );
        assert_eq!(interpret("Chamunda, open Atlas", &m), Heard::Say("open Atlas".into()));
        assert_eq!(
            interpret("how many chats are busy", &m),
            Heard::Say("how many chats are busy".into())
        );
        assert_eq!(interpret("Chamunda stop", &m), Heard::Stop);
        assert_eq!(interpret("  ", &m), Heard::Nothing);
        assert_eq!(interpret("Hey Chamunda", &m), Heard::Nothing);
    }

    #[test]
    fn a_turn_is_transcribed_by_bhippis_engine() {
        let voice = FakeVoice { replies: Mutex::new(vec!["Hey Chamunda, status please".into()]) };
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Some(vec![0.1; 16_000])).unwrap();
        tx.send(None).unwrap();
        let seen = Mutex::new(Vec::new());
        run_turn(&voice, rx, &|o| seen.lock().unwrap().push(o));
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.last(), Some(&VoiceOut::Done(Heard::Say("status please".into()))));
        assert!(seen.contains(&VoiceOut::Transcribing));
    }

    #[test]
    fn replies_are_spoken_like_the_bubble() {
        assert_eq!(
            spoken_reply("<say>Two chats are running.</say>Details…").as_deref(),
            Some("Two chats are running.")
        );
        assert_eq!(spoken_reply("All done.").as_deref(), Some("All done."));
        let long = format!("{} ```code```", "word ".repeat(80));
        assert!(spoken_reply(&long).unwrap().contains(spoken::DETAILS_IN_CHAT));
        assert_eq!(spoken_reply(""), None);
    }
}
