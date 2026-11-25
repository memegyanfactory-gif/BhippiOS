//! The voice thread: owns the mic, the engine and the pipeline. The mic is
//! open only while something needs it (an Orchestrator utterance, typing,
//! or the always-on wake word / voice dictation) and closed otherwise.
//! Everything it has to say arrives as [`VoiceEvent`]s on one channel.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use crate::capture::Mic;
use crate::hotkey::Hotkey;
use crate::pipeline::{Output, Pipeline, PipelineConfig};
use crate::settings::{Engine, VoiceSettings};
use crate::stt::{self, SpeechToText};
use crate::tts::{Speaker, speakable};
use crate::wake::WakeEvent;
use crate::{VoiceUpdate, typing};

/// The longest reply read aloud, in characters.
const SPEAK_LIMIT: usize = 600;

#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    /// For the Orchestrator bubble.
    Bubble(VoiceUpdate),
    /// The mic opened or closed (the menu bar's indicator).
    MicLive(bool),
    Wake(WakeEvent),
    /// Typing into other apps turned on or off.
    Dictation(bool),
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

    fn pipeline(&self) -> PipelineConfig {
        PipelineConfig {
            wake: self.settings.wake,
            wake_sensitivity: self.settings.wake_sensitivity,
            dictation_voice: self.settings.dictation,
            silence_ms: self.settings.silence_ms,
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
    StopUtterance { send: bool },
    ToggleDictation,
    Speak(String),
    StopSpeaking,
    Audio(Vec<f32>),
    MicFailed(String),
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

    pub fn start_utterance(&self) {
        let _ = self.tx.send(Msg::StartUtterance);
    }

    /// Stops listening; with `send`, what was said becomes the message.
    pub fn stop_utterance(&self, send: bool) {
        let _ = self.tx.send(Msg::StopUtterance { send });
    }

    pub fn toggle_dictation(&self) {
        let _ = self.tx.send(Msg::ToggleDictation);
    }

    /// Reads a reply aloud (markdown stripped, long replies shortened).
    pub fn speak(&self, text: &str) {
        let _ = self.tx.send(Msg::Speak(text.to_string()));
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
    speaker: Option<Speaker>,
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
            pipeline: Pipeline::new(config.pipeline()),
            config,
            engine: None,
            engine_spec: None,
            mic: None,
            mic_failed: false,
            speaker: None,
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
        while let Ok(msg) = rx.recv() {
            let outputs = match msg {
                Msg::Shutdown => break,
                Msg::Config(config) => {
                    self.apply_config(*config);
                    Vec::new()
                }
                Msg::StartUtterance => self.start_utterance(),
                Msg::StopUtterance { send } => match self.engine.as_deref_mut() {
                    Some(engine) => self.pipeline.stop_utterance(send, engine),
                    None => vec![Output::Bubble(VoiceUpdate::Stopped)],
                },
                Msg::ToggleDictation => {
                    if self.ensure_engine() {
                        self.pipeline.toggle_dictation()
                    } else {
                        Vec::new()
                    }
                }
                Msg::Speak(text) => {
                    let text = speakable(&text, SPEAK_LIMIT);
                    if !text.is_empty() {
                        let device = self.config.settings.speaker.clone();
                        self.speaker().speak(&text, device);
                    }
                    Vec::new()
                }
                Msg::StopSpeaking => {
                    if let Some(speaker) = &self.speaker {
                        speaker.stop();
                    }
                    Vec::new()
                }
                Msg::Audio(frame) => match (self.mic.is_some(), self.engine.as_deref_mut()) {
                    (true, Some(engine)) => self.pipeline.push(&frame, engine),
                    _ => Vec::new(),
                },
                Msg::MicFailed(why) => {
                    self.close_mic();
                    self.mic_failed = true;
                    let mut out = self.pipeline.reset();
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
        let events = self.events.clone();
        self.speaker.get_or_insert_with(|| {
            Speaker::new(move |err| {
                let _ = events.send_blocking(VoiceEvent::Notice(err));
            })
        })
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
        self.config = config;

        // Turning voice input off ends a running utterance.
        if !self.config.settings.input && self.pipeline.is_listening() {
            for output in self.pipeline.reset() {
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
                    let _ = tx.send(Msg::ToggleDictation);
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
        // A reply being read aloud stops when you start talking back.
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        self.mic_failed = false;
        self.pipeline.start_utterance()
    }

    fn handle(&mut self, output: Output) {
        match output {
            Output::Bubble(update) => self.emit(VoiceEvent::Bubble(update)),
            Output::SpeechStarted => {
                if self.pipeline.is_listening()
                    && let Some(speaker) = &self.speaker
                {
                    speaker.stop();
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
        }
    }

    /// Opens or closes the mic to match what the pipeline needs.
    fn sync_mic(&mut self) {
        let need = self.pipeline.needs_mic() && self.engine.is_some() && !self.mic_failed;
        if need && self.mic.is_none() {
            let (frames, failures) = (self.tx.clone(), self.tx.clone());
            let failed = Arc::new(Mutex::new(false));
            let opened = Mic::open(
                self.config.settings.mic.as_deref(),
                move |frame| {
                    let _ = frames.send(Msg::Audio(frame));
                },
                move |why| {
                    // Report a lost device once.
                    let mut failed = failed.lock().unwrap_or_else(|e| e.into_inner());
                    if !*failed {
                        *failed = true;
                        let _ = failures.send(Msg::MicFailed(why));
                    }
                },
            );
            match opened {
                Ok(mic) => {
                    self.mic = Some(mic);
                    self.emit(VoiceEvent::MicLive(true));
                }
                Err(err) => {
                    self.mic_failed = true;
                    for output in self.pipeline.reset() {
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

#[cfg(test)]
mod tests {
    use super::*;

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
