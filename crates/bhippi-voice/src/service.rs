//! The voice thread: owns the mic, the engine, the pipeline and the
//! speaker. The mic is open only while something needs it (a conversation
//! with the Orchestrator, typing, or the always-on wake word / voice
//! dictation) and closed otherwise. Everything it has to say arrives as
//! [`VoiceEvent`]s on one channel.
//!
//! A conversation is a loop: the user's turn is sent (`Final`), the app
//! streams the reply back with [`VoiceService::reply`], each finished
//! sentence is spoken as soon as it is complete, and once the reply is done
//! and spoken the next turn opens. While Bhippi speaks, the mic only
//! listens for the user talking over it (the speaker's live level tells
//! its echo apart); nothing goes to the recogniser.
//!
//! Sound cues (listening, done, ended) play through the same speaker queue
//! as replies; mic frames captured while one plays are pushed as muted
//! (see [`crate::sounds::CueGate`]), so a chime is never heard as speech.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::capture::{FrameGate, Mic, MicProblem};
use crate::conversation::{EchoPath, Envelope, SentenceChunker, asks_question, is_headphones};
use crate::hotkey::Hotkey;
use crate::pipeline::{BARGE_FADE_MS, Output, Pipeline, PipelineConfig, Playback};
use crate::settings::{Engine, VoiceSettings};
use crate::sounds::{Cue, CueGate};
use crate::stt::{self, SpeechToText};
use crate::tts::{Speaker, SpeakerEvent, Voice, speakable};
use crate::wake::WakeEvent;
use crate::{VoiceUpdate, typing};

/// The longest reply read aloud, in characters.
const SPEAK_LIMIT: usize = 600;
/// How often the Windows default mic is checked while the mic follows it.
const DEFAULT_POLL: Duration = Duration::from_millis(1000);
/// Frames waiting for the voice thread before new ones are dropped (5 s:
/// the words after "Chamunda" wait here while the wake word is checked and
/// live recognition connects).
const FRAME_BACKLOG: usize = 250;
/// How far back the speaker's level is held for the echo guard (the echo
/// reaches the mic a little after the sound leaves).
const ECHO_SPAN_MS: u32 = 120;
/// What the voice preview says.
pub const PREVIEW_TEXT: &str = "Hi, I'm Bhippi. This is how I'll read replies to you.";

#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    /// For the Orchestrator bubble.
    Bubble(VoiceUpdate),
    /// The mic opened or closed (the menu bar's indicator).
    MicLive(bool),
    Wake(WakeEvent),
    /// Typing into other apps turned on or off.
    Dictation(bool),
    /// For the chat composer being dictated into (see [`Output::Compose`]).
    Compose(VoiceUpdate),
    /// The dictation shortcut was pressed while Bhippi is in front (or
    /// while dictating into its composer): the app decides what it means.
    Hotkey,
    /// Something to tell the user.
    Notice(String),
}

/// What the service runs with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ServiceConfig {
    pub settings: VoiceSettings,
    pub deepgram_key: Option<String>,
    /// Where the local Whisper model is (or would be) saved.
    pub whisper_model: Option<PathBuf>,
}

impl ServiceConfig {
    /// The engine that runs with this config (Automatic resolved).
    pub fn resolved(&self) -> stt::Resolved {
        let available =
            stt::Available::new(self.deepgram_key.as_deref(), self.whisper_model.as_deref());
        stt::resolve(self.settings.engine, available)
    }

    /// What the engine is made from: when this changes, a new one is made.
    fn engine_spec(&self) -> EngineSpec {
        match self.resolved().engine {
            Engine::Deepgram => EngineSpec::Deepgram(self.deepgram_key.clone()),
            Engine::Whisper => EngineSpec::Whisper(self.whisper_model.clone()),
            _ => EngineSpec::Windows,
        }
    }

    /// Who reads replies: Deepgram Aura when chosen (or Automatic) and a
    /// key is saved, else Windows.
    pub fn reply_voice(&self) -> Voice {
        match self.deepgram_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            Some(key) if self.settings.reply_voice.uses_deepgram(true) => {
                Voice::Deepgram { key: key.to_string(), voice: self.settings.aura_voice.clone() }
            }
            _ => Voice::Windows,
        }
    }

    fn pipeline(&self) -> PipelineConfig {
        PipelineConfig {
            wake: self.settings.wake,
            wake_sensitivity: self.settings.wake_sensitivity,
            dictation_voice: self.settings.dictation,
            silence_ms: self.settings.silence_ms,
            endpoint: self.settings.endpoint(),
            chime_in: self.settings.chime_in,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum EngineSpec {
    Windows,
    Deepgram(Option<String>),
    Whisper(Option<PathBuf>),
}

enum Msg {
    Config(Box<ServiceConfig>),
    StartUtterance,
    StopUtterance {
        send: bool,
    },
    ToggleDictation,
    StartCompose,
    StopCompose {
        cancel: bool,
    },
    Hotkey,
    Speak(String),
    /// The reply to the conversation's last turn so far (`done` once complete).
    Reply {
        id: String,
        text: String,
        done: bool,
    },
    Speaker(SpeakerEvent),
    Preview(String),
    PreviewCue(Cue),
    StopSpeaking,
    /// A mic frame and when it was captured.
    Audio(Vec<f32>, Instant),
    MicProblem(MicProblem, String),
    Shutdown,
}

struct Joiner {
    tx: mpsc::Sender<Msg>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for Joiner {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        if let Some(thread) = self.thread.lock().ok().and_then(|mut t| t.take()) {
            let _ = thread.join();
        }
    }
}

/// A handle to the voice thread. Clones share it; the thread stops (and the
/// mic closes) when the last one is dropped.
#[derive(Clone)]
pub struct VoiceService {
    tx: mpsc::Sender<Msg>,
    events: async_channel::Receiver<VoiceEvent>,
    _joiner: Arc<Joiner>,
}

impl VoiceService {
    pub fn start(config: ServiceConfig) -> Self {
        let (tx, rx) = mpsc::channel();
        let (events_tx, events) = async_channel::unbounded();
        let audio_tx = tx.clone();
        let thread = std::thread::Builder::new()
            .name("bhippi-voice".into())
            .spawn(move || Worker::new(config, audio_tx, events_tx).run(rx))
            .ok();
        let joiner = Arc::new(Joiner { tx: tx.clone(), thread: Mutex::new(thread) });
        Self { tx, events, _joiner: joiner }
    }

    pub fn events(&self) -> async_channel::Receiver<VoiceEvent> {
        self.events.clone()
    }

    pub fn set_config(&self, config: ServiceConfig) {
        let _ = self.tx.send(Msg::Config(Box::new(config)));
    }

    /// Starts a conversation (or, while Bhippi speaks, interrupts it and
    /// listens).
    pub fn start_utterance(&self) {
        let _ = self.tx.send(Msg::StartUtterance);
    }

    /// With `send`: sends what was said so far now (or, while Bhippi
    /// speaks, stops it and listens). Without: ends the conversation.
    pub fn stop_utterance(&self, send: bool) {
        let _ = self.tx.send(Msg::StopUtterance { send });
    }

    pub fn toggle_dictation(&self) {
        let _ = self.tx.send(Msg::ToggleDictation);
    }

    /// Starts dictating into Bhippi's chat composer: `VoiceEvent::Compose`
    /// updates follow.
    pub fn start_compose(&self) {
        let _ = self.tx.send(Msg::StartCompose);
    }

    /// Stops composer dictation; with `cancel`, nothing more is written.
    pub fn stop_compose(&self, cancel: bool) {
        let _ = self.tx.send(Msg::StopCompose { cancel });
    }

    /// Reads a short sample with the Aura voice `voice` (Settings › Voice).
    pub fn preview_voice(&self, voice: &str) {
        let _ = self.tx.send(Msg::Preview(voice.to_string()));
    }

    /// Plays a sound cue once at the chosen volume (Settings › Voice ›
    /// Preview), even with sound effects off.
    pub fn preview_cue(&self, cue: Cue) {
        let _ = self.tx.send(Msg::PreviewCue(cue));
    }

    /// Reads a reply aloud (markdown stripped, long replies shortened).
    pub fn speak(&self, text: &str) {
        let _ = self.tx.send(Msg::Speak(text.to_string()));
    }

    /// The Orchestrator's reply (message `id`) to the conversation's last
    /// turn, as far as it has been written; `done` once it is complete.
    /// Its sentences are spoken as they finish; once it is done and spoken,
    /// the next turn opens.
    pub fn reply(&self, id: &str, text: &str, done: bool) {
        let _ = self.tx.send(Msg::Reply { id: id.to_string(), text: text.to_string(), done });
    }

    pub fn stop_speaking(&self) {
        let _ = self.tx.send(Msg::StopSpeaking);
    }
}

struct Worker {
    config: ServiceConfig,
    pipeline: Pipeline,
    engine: Option<Box<dyn SpeechToText>>,
    /// What `engine` was made from.
    engine_spec: Option<EngineSpec>,
    mic: Option<Mic>,
    /// The mic failed to open; not retried until the settings change.
    mic_failed: bool,
    /// The user just asked to talk, so a sleeping headset may be connected,
    /// once. Listening in the background never does it: connecting the
    /// microphone interrupts the headset's music.
    may_wake: bool,
    /// The device the mic was last opened on (to say when it switched).
    mic_device: Option<String>,
    /// The last check of the Windows default mic.
    default_checked: Instant,
    gate: FrameGate,
    speaker: Option<Speaker>,
    /// The speaker's recent loudest level (what the mic may hear back).
    envelope: Envelope,
    /// Echo cancellation and noise suppression on every mic frame (off
    /// with `BHIPPI_VOICE_RAW=1`, to compare).
    cleanup: Option<crate::dsp::Cleanup>,
    /// The reply being spoken in the conversation.
    reply: Option<ReplyState>,
    /// Frames heard (the speaker's level goes to the bubble every other one).
    frames: u64,
    /// While a sound cue plays, the mic is not listened to.
    cue_gate: CueGate,
    hotkey: Option<Hotkey>,
    tx: mpsc::Sender<Msg>,
    events: async_channel::Sender<VoiceEvent>,
}

impl Worker {
    fn new(
        config: ServiceConfig,
        tx: mpsc::Sender<Msg>,
        events: async_channel::Sender<VoiceEvent>,
    ) -> Self {
        Self {
            pipeline: {
                let mut pipeline = Pipeline::new(config.pipeline());
                pipeline.set_phrases(&config.settings.wake_word, &config.settings.stop_phrase);
                crate::deepgram_live::set_keyterms(&pipeline.matcher().phrases());
                pipeline
            },
            config,
            engine: None,
            engine_spec: None,
            mic: None,
            mic_failed: false,
            may_wake: false,
            mic_device: None,
            default_checked: Instant::now(),
            gate: FrameGate::new(FRAME_BACKLOG),
            speaker: None,
            envelope: Envelope::new(ECHO_SPAN_MS),
            cleanup: (std::env::var_os("BHIPPI_VOICE_RAW").is_none())
                .then(crate::dsp::Cleanup::default),
            reply: None,
            frames: 0,
            cue_gate: CueGate::default(),
            hotkey: None,
            tx,
            events,
        }
    }

    fn emit(&self, event: VoiceEvent) {
        let _ = self.events.send_blocking(event);
    }

    fn run(mut self, rx: mpsc::Receiver<Msg>) {
        #[cfg(windows)]
        crate::windows_stt::init_com();
        let config = self.config.clone();
        self.apply_config(config);
        loop {
            // While the mic follows the Windows default, wake up now and then
            // to see whether the default moved (earphones, a headset).
            let msg = if self.mic.as_ref().is_some_and(Mic::on_default) {
                match rx.recv_timeout(DEFAULT_POLL) {
                    Ok(msg) => Some(msg),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => break,
                }
            };
            self.check_default_mic();
            let Some(msg) = msg else { continue };
            let outputs = match msg {
                Msg::Shutdown => break,
                Msg::Config(config) => {
                    self.apply_config(*config);
                    Vec::new()
                }
                Msg::StartUtterance => self.start_utterance(),
                Msg::StopUtterance { send } => self.stop_utterance(send),
                Msg::ToggleDictation => {
                    if self.ensure_engine() {
                        self.pipeline.toggle_dictation()
                    } else {
                        Vec::new()
                    }
                }
                Msg::Hotkey => {
                    if !self.pipeline.is_typing()
                        && (self.pipeline.is_composing() || typing::bhippi_in_front())
                    {
                        // Bhippi's own composer may be the target: the app decides.
                        self.emit(VoiceEvent::Hotkey);
                        Vec::new()
                    } else if self.ensure_engine() {
                        self.may_wake = true;
                        self.pipeline.toggle_dictation()
                    } else {
                        Vec::new()
                    }
                }
                Msg::StartCompose => self.start_compose(),
                Msg::StopCompose { cancel } => match self.engine.as_deref_mut() {
                    Some(engine) => self.pipeline.stop_compose(cancel, engine),
                    None => vec![Output::Compose(VoiceUpdate::Stopped)],
                },
                Msg::Speak(text) => {
                    let text = speakable(&text, SPEAK_LIMIT);
                    if !text.is_empty() {
                        let device = self.config.settings.speaker.clone();
                        let voice = self.config.reply_voice();
                        self.speaker().speak(&text, device, voice);
                    }
                    Vec::new()
                }
                Msg::Reply { id, text, done } => self.on_reply(&id, &text, done),
                Msg::Speaker(event) => self.on_speaker(event),
                Msg::Preview(voice) => {
                    let device = self.config.settings.speaker.clone();
                    match self.config.deepgram_key.clone().filter(|k| !k.trim().is_empty()) {
                        Some(key) => {
                            let voice = Voice::Deepgram { key, voice };
                            self.speaker().speak(PREVIEW_TEXT, device, voice);
                        }
                        None => self.emit(VoiceEvent::Notice(
                            "Save a Deepgram key to hear its voices.".into(),
                        )),
                    }
                    Vec::new()
                }
                Msg::PreviewCue(cue) => {
                    self.play_cue(cue, true);
                    Vec::new()
                }
                Msg::StopSpeaking => {
                    if let Some(speaker) = &self.speaker {
                        speaker.stop(0);
                    }
                    Vec::new()
                }
                Msg::Audio(frame, captured) => {
                    self.gate.done();
                    self.audio(&frame, captured)
                }
                Msg::MicProblem(MicProblem::Glitch, _) => Vec::new(),
                Msg::MicProblem(MicProblem::Reopen, _) => {
                    // The device went away or the default moved: the next
                    // sync opens the mic again (on the default if needed),
                    // and whatever is in progress carries on.
                    self.mic = None;
                    Vec::new()
                }
                Msg::MicProblem(MicProblem::Fatal, why) => {
                    self.close_mic();
                    self.mic_failed = true;
                    let mut out = self.reset_pipeline();
                    out.push(Output::Error(format!("The microphone stopped: {why}")));
                    out
                }
            };
            for output in outputs {
                self.handle(output);
            }
            self.sync_mic();
        }
        self.close_mic();
    }

    fn speaker(&mut self) -> &Speaker {
        let tx = self.tx.clone();
        self.speaker.get_or_insert_with(|| {
            Speaker::new(move |event| {
                let _ = tx.send(Msg::Speaker(event));
            })
        })
    }

    /// Queues one sentence of the conversation (when replies are spoken).
    fn say(&mut self, text: &str) {
        if !self.config.settings.speak_replies {
            return;
        }
        let device = self.config.settings.speaker.clone();
        let voice = self.config.reply_voice();
        self.speaker().say(text, device, voice);
    }

    /// Plays a sound cue (only with sound effects on, unless `preview`) and
    /// stops listening to the mic until it has played.
    fn play_cue(&mut self, cue: Cue, preview: bool) {
        let settings = &self.config.settings;
        if !preview && !settings.sound_effects {
            return;
        }
        let (device, wav) = (settings.speaker.clone(), cue.wav(settings.sound_volume));
        // Something still playing (a reply fading out) goes first.
        let before = if self.speaker.as_ref().is_some_and(Speaker::is_busy) {
            BARGE_FADE_MS + 100
        } else {
            0
        };
        self.speaker().cue(wav, device);
        self.cue_gate.hold(Instant::now(), before + cue.quiet_ms());
    }

    /// One mic frame captured at `captured`, with what is playing (for the
    /// echo guard).
    fn audio(&mut self, frame: &[f32], captured: Instant) -> Vec<Output> {
        let muted = self.cue_gate.mutes(captured);
        let speaking = self.speaker.as_ref().filter(|s| s.is_busy());
        let level = self.envelope.push(speaking.and_then(Speaker::level_db));
        let path = match speaking.and_then(Speaker::output_name) {
            Some(name) if is_headphones(&name) => EchoPath::Safe,
            _ => EchoPath::Open,
        };
        let playback = Playback { level_db: level, path };
        self.frames += 1;
        if self.pipeline.is_waiting()
            && self.frames.is_multiple_of(2)
            && let Some(db) = speaking.and_then(Speaker::level_db)
        {
            let level = ((db + 60.) / 50.).clamp(0., 1.);
            self.emit(VoiceEvent::Bubble(VoiceUpdate::SpeakerLevel(level)));
        }
        // What the speaker played meanwhile is the echo canceller's
        // reference (drained even when not cleaning, so it stays current).
        let played = self.speaker.as_ref().map(|s| s.take_played(frame.len()));
        let cleaned =
            self.cleanup.as_mut().map(|c| c.process(frame, played.as_deref().unwrap_or(&[])));
        let frame = cleaned.as_deref().unwrap_or(frame);
        match (self.mic.is_some(), self.engine.as_deref_mut()) {
            (true, Some(engine)) => self.pipeline.push_frame(frame, playback, muted, engine),
            _ => Vec::new(),
        }
    }

    /// The mic button or Esc while a conversation runs.
    fn stop_utterance(&mut self, send: bool) -> Vec<Output> {
        let Some(engine) = self.engine.as_deref_mut() else {
            return vec![Output::Bubble(VoiceUpdate::Stopped)];
        };
        if send {
            return self.pipeline.send_now(engine);
        }
        let out = self.pipeline.end_conversation(engine);
        self.reply = None;
        if let Some(speaker) = &self.speaker {
            speaker.stop(BARGE_FADE_MS);
        }
        if out.is_empty() { vec![Output::Bubble(VoiceUpdate::Stopped)] } else { out }
    }

    /// More of the reply to the last turn: its finished sentences are spoken.
    fn on_reply(&mut self, id: &str, text: &str, done: bool) -> Vec<Output> {
        if !self.pipeline.is_waiting() {
            return Vec::new();
        }
        let Some(reply) = &mut self.reply else { return Vec::new() };
        // The first reply after the turn is the one; others are not spoken.
        if reply.id.get_or_insert_with(|| id.to_string()) != id || reply.done {
            return Vec::new();
        }
        let sentences = if done { reply.chunker.finish(text) } else { reply.chunker.push(text) };
        if done {
            reply.done = true;
            reply.asked = asks_question(text);
        }
        for sentence in sentences {
            self.pipeline.spoke(&sentence);
            self.say(&sentence);
        }
        self.resume_if_spoken()
    }

    fn on_speaker(&mut self, event: SpeakerEvent) -> Vec<Output> {
        match event {
            SpeakerEvent::Started(sentence) => {
                vec![Output::Bubble(VoiceUpdate::Sentence(Some(sentence)))]
            }
            SpeakerEvent::Idle => {
                let mut out = vec![Output::Bubble(VoiceUpdate::Sentence(None))];
                out.extend(self.resume_if_spoken());
                out
            }
            SpeakerEvent::Error(message) => vec![Output::Error(message)],
        }
    }

    /// The reply is complete and nothing is left to say: the next turn opens.
    fn resume_if_spoken(&mut self) -> Vec<Output> {
        let done = self.reply.as_ref().is_some_and(|r| r.done);
        let speaking = self.speaker.as_ref().is_some_and(Speaker::is_busy);
        if !done || speaking || !self.pipeline.is_waiting() {
            return Vec::new();
        }
        let asked = self.reply.take().is_some_and(|r| r.asked);
        match self.engine.as_deref_mut() {
            Some(engine) => self.pipeline.resume_listening(asked, engine),
            None => Vec::new(),
        }
    }

    fn apply_config(&mut self, config: ServiceConfig) {
        // Automatic can move (a key saved, the model downloaded).
        if self.engine_spec.as_ref() != Some(&config.engine_spec()) {
            self.engine = None;
            self.engine_spec = None;
        }
        self.mic_failed = false;
        // Another microphone: the open one closes, and the next need opens the new one.
        if config.settings.mic != self.config.settings.mic {
            self.close_mic();
        }
        self.pipeline.set_config(config.pipeline());
        self.pipeline.set_phrases(&config.settings.wake_word, &config.settings.stop_phrase);
        crate::deepgram_live::set_keyterms(&self.pipeline.matcher().phrases());
        self.config = config;

        // Turning voice input off ends a running utterance or dictation.
        if !self.config.settings.input
            && (self.pipeline.is_listening() || self.pipeline.is_composing())
        {
            for output in self.reset_pipeline() {
                self.handle(output);
            }
        }
        if self.config.settings.always_listening() {
            self.ensure_engine();
        }

        match (self.config.settings.dictation_shortcut, self.hotkey.is_some()) {
            (true, false) => {
                let tx = self.tx.clone();
                match Hotkey::register(move || {
                    let _ = tx.send(Msg::Hotkey);
                }) {
                    Ok(hotkey) => self.hotkey = Some(hotkey),
                    Err(err) => self.emit(VoiceEvent::Notice(err.to_string())),
                }
            }
            (false, true) => self.hotkey = None,
            _ => {}
        }
    }

    /// Makes the engine if there is none; false (with a notice) if it cannot be made.
    fn ensure_engine(&mut self) -> bool {
        if self.engine.is_some() {
            return true;
        }
        match stt::create(
            self.config.settings.engine,
            self.config.deepgram_key.as_deref(),
            self.config.whisper_model.as_deref(),
        ) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.engine_spec = Some(self.config.engine_spec());
                true
            }
            Err(err) => {
                self.emit(VoiceEvent::Notice(err.to_string()));
                false
            }
        }
    }

    fn start_utterance(&mut self) -> Vec<Output> {
        if !self.config.settings.input {
            return vec![Output::Bubble(VoiceUpdate::Unavailable(
                "Voice input is off. Turn it on in Settings › Voice.".into(),
            ))];
        }
        if !self.ensure_engine() {
            return vec![Output::Bubble(VoiceUpdate::Unavailable(
                "Speech recognition could not start. See Settings › Voice.".into(),
            ))];
        }
        // A reply being read aloud (outside a conversation) stops when you
        // start talking back; inside one, the pipeline fades it (barge-in).
        if !self.pipeline.is_listening()
            && let Some(speaker) = &self.speaker
        {
            speaker.stop(0);
        }
        self.mic_failed = false;
        self.may_wake = true;
        match self.engine.as_deref_mut() {
            Some(engine) => self.pipeline.start_conversation(None, engine),
            None => Vec::new(),
        }
    }

    /// Starts dictating into the composer, or says why it cannot.
    fn start_compose(&mut self) -> Vec<Output> {
        if !self.config.settings.input {
            return vec![Output::Compose(VoiceUpdate::Unavailable("Voice input is off.".into()))];
        }
        if !self.ensure_engine() {
            return vec![Output::Compose(VoiceUpdate::Unavailable(
                "Speech recognition could not start.".into(),
            ))];
        }
        // Talking back stops a reply being read aloud.
        if let Some(speaker) = &self.speaker {
            speaker.stop(0);
        }
        self.mic_failed = false;
        self.may_wake = true;
        match self.engine.as_deref_mut() {
            Some(engine) => self.pipeline.start_compose(engine),
            None => Vec::new(),
        }
    }

    /// Ends everything in progress (and any live recognition).
    fn reset_pipeline(&mut self) -> Vec<Output> {
        if let Some(engine) = self.engine.as_deref_mut() {
            engine.stream_cancel();
        }
        self.pipeline.reset()
    }

    /// While the mic follows the Windows default: reopens it when the
    /// default moved (at most once a second).
    fn check_default_mic(&mut self) {
        if self.default_checked.elapsed() < DEFAULT_POLL {
            return;
        }
        self.default_checked = Instant::now();
        let Some(mic) = self.mic.as_ref().filter(|m| m.on_default()) else { return };
        let open = mic.id().map(str::to_string);
        if crate::capture::default_moved(
            open.as_deref(),
            crate::capture::default_input_id().as_deref(),
        ) {
            self.mic = None;
            self.sync_mic();
        }
    }

    fn handle(&mut self, output: Output) {
        match output {
            Output::Bubble(update) => {
                match &update {
                    // A turn was sent: its reply is the next one spoken.
                    VoiceUpdate::Final(_) => self.reply = Some(ReplyState::default()),
                    VoiceUpdate::Stopped | VoiceUpdate::Ended(_) => self.reply = None,
                    _ => {}
                }
                self.emit(VoiceEvent::Bubble(update));
            }
            Output::Say(text) => self.say(&text),
            Output::StopSpeaking { fade_ms } => {
                self.reply = None;
                if let Some(speaker) = &self.speaker {
                    speaker.stop(fade_ms);
                }
            }
            Output::Compose(update) => self.emit(VoiceEvent::Compose(update)),
            Output::SpeechStarted => {
                if (self.pipeline.is_listening() || self.pipeline.is_composing())
                    && let Some(speaker) = &self.speaker
                {
                    speaker.stop(0);
                }
            }
            Output::Wake(event) => self.emit(VoiceEvent::Wake(event)),
            Output::Dictation(on) => self.emit(VoiceEvent::Dictation(on)),
            Output::Type(text) => {
                if let Err(err) = typing::type_text(&text) {
                    self.emit(VoiceEvent::Notice(err.to_string()));
                }
            }
            Output::Error(message) => self.emit(VoiceEvent::Notice(message)),
            Output::Cue(cue) => self.play_cue(cue, false),
        }
    }

    /// Opens or closes the mic to match what the pipeline needs.
    fn sync_mic(&mut self) {
        // Used up here whether needed or not, so it never outlives the request.
        let wake = std::mem::take(&mut self.may_wake);
        let need = self.pipeline.needs_mic() && self.engine.is_some() && !self.mic_failed;
        if need && self.mic.is_none() {
            let (frames, failures) = (self.tx.clone(), self.tx.clone());
            let gate = self.gate.clone();
            let failed = Arc::new(Mutex::new(false));
            let chosen = self.config.settings.mic.clone();
            let opened = Mic::open(
                chosen.as_deref(),
                wake,
                move |frame| {
                    // Never blocks the audio thread: a frame the voice
                    // thread has no room for is dropped.
                    if gate.try_enter() && frames.send(Msg::Audio(frame, Instant::now())).is_err() {
                        gate.done();
                    }
                },
                move |problem, why| {
                    // Report each stream's problem once.
                    let mut failed = failed.lock().unwrap_or_else(|e| e.into_inner());
                    if !*failed {
                        *failed = true;
                        let _ = failures.send(Msg::MicProblem(problem, why));
                    }
                },
            );
            match opened {
                Ok(mic) => {
                    // A chosen device that is gone: say where it went.
                    if let Some(note) =
                        switch_notice(chosen.as_deref(), self.mic_device.as_deref(), &mic)
                    {
                        self.emit(VoiceEvent::Notice(note));
                    }
                    self.mic_device = Some(mic.name().to_string());
                    self.mic = Some(mic);
                    self.emit(VoiceEvent::MicLive(true));
                }
                Err(err) => {
                    self.mic_failed = true;
                    self.emit(VoiceEvent::MicLive(false));
                    for output in self.reset_pipeline() {
                        self.handle(output);
                    }
                    self.emit(VoiceEvent::Notice(err.to_string()));
                }
            }
        } else if !need && self.mic.is_some() {
            self.close_mic();
        }
    }

    fn close_mic(&mut self) {
        if self.mic.take().is_some() {
            self.emit(VoiceEvent::MicLive(false));
        }
    }
}

/// The reply to the conversation's last turn, while it is spoken.
#[derive(Default)]
struct ReplyState {
    /// The message being spoken (the first one that arrived).
    id: Option<String>,
    chunker: SentenceChunker,
    /// The whole reply has arrived.
    done: bool,
    /// It ended with a question.
    asked: bool,
}

/// "Switched to …" when the chosen mic is gone and the default opened in
/// its place (said once: not again while it stays on that device).
fn switch_notice(chosen: Option<&str>, last: Option<&str>, opened: &Mic) -> Option<String> {
    switch_message(chosen, last, opened.name(), opened.on_default())
}

fn switch_message(
    chosen: Option<&str>,
    last: Option<&str>,
    opened: &str,
    on_default: bool,
) -> Option<String> {
    let chosen = chosen.map(str::trim).filter(|c| !c.is_empty())?;
    (on_default && last != Some(opened))
        .then(|| format!("Switched to {opened} (\u{201c}{chosen}\u{201d} is not connected)."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_chosen_mic_is_reported_once() {
        let headset = Some("Headset (USB)");
        // The chosen one opened: nothing to say.
        assert_eq!(switch_message(headset, None, "Headset (USB)", false), None);
        // Gone: the default opened in its place.
        let note = switch_message(headset, Some("Headset (USB)"), "Microphone (Realtek)", true);
        assert!(note.unwrap().starts_with("Switched to Microphone (Realtek)"));
        // Reopened on the same default again: not repeated.
        assert_eq!(
            switch_message(headset, Some("Microphone (Realtek)"), "Microphone (Realtek)", true),
            None
        );
        // Following the default (nothing chosen): switches are silent.
        assert_eq!(switch_message(None, Some("A"), "B", true), None);
    }

    #[test]
    fn replies_use_deepgram_only_with_a_key() {
        let mut config = ServiceConfig::default();
        assert_eq!(config.reply_voice(), Voice::Windows);
        config.deepgram_key = Some("k".into());
        assert_eq!(
            config.reply_voice(),
            Voice::Deepgram { key: "k".into(), voice: "thalia".into() }
        );
        assert!(!format!("{:?}", config.reply_voice()).contains('k'), "the key is never shown");
        config.settings.reply_voice = crate::settings::ReplyVoice::Windows;
        assert_eq!(config.reply_voice(), Voice::Windows);
    }

    #[test]
    fn a_new_engine_only_when_the_running_one_changes() {
        let auto = ServiceConfig::default();
        let with_key = ServiceConfig { deepgram_key: Some("k".into()), ..auto.clone() };
        assert_ne!(auto.engine_spec(), with_key.engine_spec(), "Automatic moves to Deepgram");
        let other_key = ServiceConfig { deepgram_key: Some("k2".into()), ..auto.clone() };
        assert_ne!(with_key.engine_spec(), other_key.engine_spec(), "a new key, a new client");
        let quieter = ServiceConfig {
            settings: VoiceSettings { silence_ms: 1500, ..auto.settings.clone() },
            ..auto.clone()
        };
        assert_eq!(auto.engine_spec(), quieter.engine_spec());
        let windows = ServiceConfig {
            settings: VoiceSettings { engine: Engine::Windows, ..auto.settings.clone() },
            ..auto.clone()
        };
        // Automatic without a key or model is already Windows.
        assert_eq!(auto.engine_spec(), windows.engine_spec());
        assert_eq!(windows.resolved().engine, Engine::Windows);
        // A missing model file keeps Automatic on Windows.
        let no_file = ServiceConfig {
            whisper_model: Some(std::env::temp_dir().join("bhippi-missing-model.bin")),
            ..auto.clone()
        };
        assert_eq!(no_file.engine_spec(), EngineSpec::Windows);
    }

    #[test]
    fn with_everything_off_the_mic_stays_closed() {
        // Default settings: nothing needs the mic, so starting the service opens nothing.
        let service = VoiceService::start(ServiceConfig::default());
        let events = service.events();
        service.start_utterance();
        let event = events.recv_blocking().unwrap();
        assert!(
            matches!(event, VoiceEvent::Bubble(VoiceUpdate::Unavailable(_))),
            "voice input is off: {event:?}"
        );
        drop(service);
        // The thread ended without ever reporting a live mic.
        while let Ok(event) = events.try_recv() {
            assert_ne!(event, VoiceEvent::MicLive(true));
        }
    }
}
