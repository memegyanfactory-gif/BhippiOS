//! Voice for Bhippi OS.
//!
//! - [`capture`]: the microphone through `cpal`, downmixed and resampled to
//!   16 kHz mono f32 frames of [`FRAME`] samples.
//! - [`vad`]: an energy-based voice activity detector that cuts the stream
//!   into speech segments (pure, tested with synthetic frames).
//! - [`stt`]: speech-to-text engines behind one trait: Deepgram (with the
//!   user's key), local Whisper (whisper.cpp, the `local-whisper` feature,
//!   with the model from [`model`]) and Windows' built-in recognizer, and
//!   the "Automatic" choice between them.
//! - [`model`]: the Whisper model download (user-started, SHA-256 checked).
//! - [`wake`]: the "Chamunda" / "Chamunda end" fuzzy matcher.
//! - [`dictation`]: "start typing" / "stop typing" and what gets typed.
//! - [`pipeline`]: the modes (Orchestrator utterance, dictation, always-on
//!   listening) as a pure state machine over frames and an engine.
//! - [`service`]: the thread that owns the mic and runs the pipeline.
//! - [`tts`], [`typing`], [`hotkey`]: Windows speech synthesis, typing into
//!   the focused app (SendInput) and the dictation shortcut.
//! - [`settings`]: Settings › Voice, saved in the store's settings table.
//! - [`sounds`]: the conversation's synthesised sound cues (listening,
//!   done talking, ended) and the gate that keeps them out of the mic.
//!
//! Audio never leaves memory: segments are transcribed and dropped. Only the
//! Deepgram engine sends audio anywhere (to Deepgram, with the user's key).
//! Local Whisper runs on this PC.

pub mod capture;
pub mod conversation;
pub mod deepgram;
pub mod deepgram_live;
pub mod dictation;
pub mod dsp;
pub mod headset;
pub mod hotkey;
pub mod model;
pub mod pipeline;
pub mod resample;
pub mod service;
pub mod settings;
pub mod sounds;
pub mod stt;
pub mod tts;
pub mod typing;
pub mod vad;
pub mod wake;
pub mod wav;
#[cfg(feature = "local-whisper")]
pub mod whisper;
#[cfg(windows)]
mod windows_stt;

pub use dictation::{Dictation, DictationAction};
pub use pipeline::{Output, Pipeline, PipelineConfig, Playback};
pub use service::{VoiceEvent, VoiceService};
pub use settings::{Engine, VoiceSettings};
pub use sounds::Cue;
pub use stt::SpeechToText;
pub use vad::{Vad, VadEvent, level_from_rms};
pub use wake::{WAKE_WORD, WakeEvent, WakeMatcher};

/// Everything after capture runs at this rate.
pub const SAMPLE_RATE: u32 = 16_000;
/// One frame: 20 ms at 16 kHz.
pub const FRAME: usize = 320;

/// What the Orchestrator bubble hears from a voice engine.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceUpdate {
    /// The mic is open for the bubble.
    Listening,
    /// Input level, 0–1, about 50 times a second while listening.
    Level(f32),
    /// Speech ended; the engine is turning it into text.
    Transcribing,
    /// Words heard so far, replaced as recognition improves.
    Partial(String),
    /// The user stopped speaking: send this text.
    Final(String),
    /// Live captions of the user's turn: the words settled so far and the
    /// words still being recognised (shown in italics).
    Heard { text: String, interim: String },
    /// The turn was sent; Bhippi is working on its reply.
    Thinking,
    /// The user talked over the reply: it stops, and listening starts.
    BargeIn,
    /// Bhippi chimed in (also spoken).
    Nudge(String),
    /// How loud Bhippi's voice is right now, 0–1 (while it speaks).
    SpeakerLevel(f32),
    /// The sentence being spoken (`None` once nothing is).
    Sentence(Option<String>),
    /// The conversation ended on its own; the reason is shown (and spoken).
    Ended(String),
    /// Listening stopped (by the user, the engine, or nothing was heard).
    Stopped,
    /// A short message for under the pill ("Didn't hear anything").
    Notice(String),
    /// Why voice cannot be used right now.
    Unavailable(String),
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum VoiceError {
    #[error(
        "no microphone was found. Connect one, or for a Bluetooth headset check that it is on and not in use by a phone, then try again"
    )]
    NoMicrophone,
    #[error("the microphone could not be opened: {0}")]
    Microphone(String),
    #[error("speech recognition failed: {0}")]
    Recognition(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("Deepgram: {0}")]
    Deepgram(String),
    #[error("speech synthesis failed: {0}")]
    Synthesis(String),
}
