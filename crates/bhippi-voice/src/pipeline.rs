//! The voice modes as one state machine over 16 kHz frames. No threads, no
//! devices: the service feeds it mic frames and an engine; tests feed it
//! synthetic frames and a scripted engine.
//!
//! - **Conversation** (the Orchestrator's mic, or "Chamunda"): a loop of
//!   turns. While the user's turn is open, levels and live captions go to
//!   the bubble and the turn ends after an adaptive pause (see
//!   [`crate::conversation::Endpointer`]); its words are sent and the
//!   conversation waits while Bhippi thinks and speaks. The app says when
//!   the reply has been spoken, and the next turn opens by itself. Talking
//!   over the reply (barge-in) stops it and opens a turn at once, with the
//!   moments before replayed so the first words are kept. Nobody speaking
//!   for a while, "Chamunda end", or the user ends it.
//! - **Typing** (dictation): each segment's words are typed; "stop typing"
//!   ends it.
//! - **Always-on** (wake word and/or voice dictation): each segment is
//!   checked for "Chamunda", "Chamunda end" or "start typing" and otherwise
//!   dropped. "Chamunda, open the browser" in one breath starts the
//!   conversation with "Open the browser" already heard.
//! - **Compose** (dictating into Bhippi's own chat composer): levels for the
//!   composer's waveform, live words (from a streaming engine, else a
//!   "Listening…" placeholder while a segment is spoken), each finished
//!   stretch as final text. A true toggle: pauses and silence never stop
//!   it; only the user does (the mic again, Enter, Esc).
//!
//! Sound cues ([`Output::Cue`]) mark the moments the user should hear: the
//! mic starts taking their turn ([`Cue::Listening`]), the turn is over
//! ([`Cue::Done`]), the conversation ended ([`Cue::Ended`]). Composer
//! dictation and typing get Listening when they start and Done when they
//! stop. Frames heard while a cue plays are pushed as `muted` (see
//! [`Pipeline::push_frame`]): time passes, nothing is listened to.

use crate::VoiceUpdate;
use crate::conversation::{
    self, EchoGuard, EchoPath, Endpoint, EndpointConfig, Endpointer, Nudger, PreRoll,
};
use crate::dictation::{Dictation, DictationAction};
use crate::sounds::Cue;
use crate::stt::{Heard, SpeechToText, StreamOptions};
use crate::vad::{Vad, VadConfig, VadEvent, db_from_rms, level_from_rms, rms};
use crate::wake::{STOP_PHRASE, WAKE_WORD, WakeEvent, WakeMatcher};

/// Shown in the composer while a segment is spoken to an engine that has
/// no live words (Whisper, Windows).
pub const LISTENING_PLACEHOLDER: &str = "Listening\u{2026}";
/// Inside a turn, segments for engines without live words are cut at
/// pauses this long (the turn itself waits longer).
const TURN_SEGMENT_MS: u32 = 600;
/// A turn opened by a sound over a reply, still without a word after this
/// long, was a false alarm.
const FALSE_ALARM_MS: u32 = 2_500;
/// Audio replayed into a turn opened by talking over a reply.
const BARGE_REPLAY_MS: u32 = 900;
/// With live words, loud audio that brings no new words for this long is
/// noise, not speech.
const WORDLESS_MS: u32 = 2_500;
/// How Bhippi's voice fades when talked over.
pub const BARGE_FADE_MS: u32 = 150;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineConfig {
    pub wake: bool,
    pub wake_sensitivity: f32,
    /// "start typing" by voice.
    pub dictation_voice: bool,
    /// End-of-speech delay for dictation.
    pub silence_ms: u32,
    /// How patient a conversation turn is.
    pub endpoint: EndpointConfig,
    /// Bhippi may chime in during a turn.
    pub chime_in: bool,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            wake: false,
            wake_sensitivity: 0.5,
            dictation_voice: false,
            silence_ms: 800,
            endpoint: EndpointConfig::default(),
            chime_in: true,
        }
    }
}

/// What is playing while a frame was heard: Bhippi's voice level (the
/// recent peak, dBFS; `None` when silent) and whether it can come back into
/// the mic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Playback {
    pub level_db: Option<f32>,
    pub path: EchoPath,
}

impl Playback {
    pub const NONE: Self = Self { level_db: None, path: EchoPath::Safe };
}

/// What the pipeline asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// For the Orchestrator bubble.
    Bubble(VoiceUpdate),
    /// Someone started speaking (stops a reply being read aloud).
    SpeechStarted,
    Wake(WakeEvent),
    /// Typing turned on or off.
    Dictation(bool),
    /// Type this into the focused app.
    Type(String),
    /// For the chat composer being dictated into: `Listening`, `Level`,
    /// `Partial` (live words, replaced by the next), `Transcribing`,
    /// `Final` (a finished stretch: commit it), `Notice`, `Stopped`.
    Compose(VoiceUpdate),
    /// Say this now (a chime-in, a goodbye).
    Say(String),
    /// Stop Bhippi's voice, fading out over this many milliseconds.
    StopSpeaking {
        fade_ms: u32,
    },
    /// Something failed outside an utterance (shown as a notice).
    Error(String),
    /// Play this sound cue (when sound effects are on).
    Cue(Cue),
}

/// Dictation into the composer.
#[derive(Debug, Clone, Copy, Default)]
struct Compose {
    /// The engine sends live words.
    streaming: bool,
}

/// One turn of the user's.
struct Turn {
    end: Endpointer,
    /// The engine sends live words.
    streaming: bool,
    /// Words settled so far.
    committed: String,
    /// Words still being recognised.
    interim: String,
    /// Loud audio since the last new words (live engines).
    wordless_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Off,
    Listening,
    Waiting,
}

enum Phase {
    Listening(Box<Turn>),
    /// The turn was sent: Bhippi thinks, then speaks.
    Waiting,
}

struct Conversation {
    phase: Phase,
    /// The turn's segmenter and noise floor (kept across turns).
    vad: Vad,
    preroll: PreRoll,
    echo: EchoGuard,
    nudger: Nudger,
    /// Bhippi's last reply asked something.
    asked: bool,
    /// What Bhippi said last (its echo is dropped from the next turn).
    spoken: String,
    /// A sound over the reply opened this turn; without words it was no
    /// interruption, and the reply goes on.
    interrupted: bool,
}

pub struct Pipeline {
    config: PipelineConfig,
    vad: Vad,
    matcher: WakeMatcher,
    /// The wake word and stop phrase the matcher was made from.
    phrases: (String, String),
    dictation: Dictation,
    conversation: Option<Conversation>,
    compose: Option<Compose>,
}

impl Pipeline {
    pub fn new(config: PipelineConfig) -> Self {
        let vad = Vad::new(VadConfig { hangover_ms: config.silence_ms, ..VadConfig::default() });
        Self {
            config,
            vad,
            matcher: WakeMatcher::with_stop(WAKE_WORD, STOP_PHRASE, config.wake_sensitivity),
            phrases: (WAKE_WORD.into(), STOP_PHRASE.into()),
            dictation: Dictation::default(),
            conversation: None,
            compose: None,
        }
    }

    pub fn config(&self) -> PipelineConfig {
        self.config
    }

    pub fn set_config(&mut self, config: PipelineConfig) {
        self.config = config;
        self.vad.set_hangover_ms(config.silence_ms);
        let (wake, stop) = &self.phrases;
        self.matcher = WakeMatcher::with_stop(wake, stop, config.wake_sensitivity);
        if let Some(conv) = &mut self.conversation {
            conv.nudger.enabled = config.chime_in;
        }
    }

    /// The user's wake word and stop phrase (Settings › Voice).
    pub fn set_phrases(&mut self, wake: &str, stop: &str) {
        self.phrases = (wake.to_string(), stop.to_string());
        self.matcher = WakeMatcher::with_stop(wake, stop, self.config.wake_sensitivity);
    }

    pub fn matcher(&self) -> &WakeMatcher {
        &self.matcher
    }

    /// The mic must be open.
    pub fn needs_mic(&self) -> bool {
        self.conversation.is_some()
            || self.compose.is_some()
            || self.dictation.is_typing()
            || self.config.wake
            || self.config.dictation_voice
    }

    fn state(&self) -> State {
        match &self.conversation {
            None => State::Off,
            Some(Conversation { phase: Phase::Listening(_), .. }) => State::Listening,
            Some(Conversation { phase: Phase::Waiting, .. }) => State::Waiting,
        }
    }

    /// A conversation is going on (listening, thinking or speaking).
    pub fn is_listening(&self) -> bool {
        self.conversation.is_some()
    }

    /// The user's turn is open.
    pub fn in_turn(&self) -> bool {
        self.state() == State::Listening
    }

    /// The turn was sent and Bhippi is thinking or speaking.
    pub fn is_waiting(&self) -> bool {
        self.state() == State::Waiting
    }

    pub fn is_typing(&self) -> bool {
        self.dictation.is_typing()
    }

    pub fn is_composing(&self) -> bool {
        self.compose.is_some()
    }

    /// Starts dictating into the composer (no-op when already dictating).
    /// A streaming engine is asked for live words; one that cannot stream
    /// (or fails to start) is used segment by segment.
    pub fn start_compose(&mut self, stt: &mut dyn SpeechToText) -> Vec<Output> {
        let mut out = Vec::new();
        if self.compose.is_none() {
            self.vad.reset();
            let streaming = stt.stream_start().unwrap_or(false);
            self.compose = Some(Compose { streaming });
            out.push(Output::Cue(Cue::Listening));
        }
        out.push(Output::Compose(VoiceUpdate::Listening));
        out
    }

    /// Stops dictating. With `cancel`, nothing more is written; otherwise
    /// the words spoken so far are finished first.
    pub fn stop_compose(&mut self, cancel: bool, stt: &mut dyn SpeechToText) -> Vec<Output> {
        let Some(compose) = self.compose else { return Vec::new() };
        if cancel {
            if compose.streaming {
                stt.stream_cancel();
            }
            self.vad.reset();
            self.compose = None;
            return vec![Output::Cue(Cue::Done), Output::Compose(VoiceUpdate::Stopped)];
        }
        let segment = self.vad.flush();
        self.vad.reset();
        let mut out = vec![Output::Cue(Cue::Done)];
        out.extend(self.finish_compose(segment.as_deref(), stt));
        out
    }

    /// The mic closed or failed: everything in progress ends.
    pub fn reset(&mut self) -> Vec<Output> {
        self.vad.reset();
        let mut out = Vec::new();
        if self.conversation.take().is_some() {
            out.extend([Output::Cue(Cue::Ended), Output::Bubble(VoiceUpdate::Stopped)]);
        }
        if self.compose.take().is_some() {
            out.push(Output::Compose(VoiceUpdate::Stopped));
        }
        if self.dictation.stop().is_some() {
            out.push(Output::Dictation(false));
        }
        out
    }

    // ── Conversation ────────────────────────────────────────────────────────────────

    /// Starts a conversation (the mic, or the wake word with `seed`: the
    /// words said with it). While Bhippi is speaking, this is a barge-in;
    /// while the turn is open, nothing changes.
    pub fn start_conversation(
        &mut self,
        seed: Option<String>,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        match self.state() {
            State::Listening => return vec![Output::Bubble(VoiceUpdate::Listening)],
            State::Waiting => {
                // The mic (or orb) pressed while Bhippi speaks: it stops,
                // and the chime says the mic is the user's.
                let mut out = vec![
                    Output::StopSpeaking { fade_ms: BARGE_FADE_MS },
                    Output::Bubble(VoiceUpdate::BargeIn),
                ];
                out.extend(self.open_turn(None, Vec::new(), true, stt));
                return out;
            }
            State::Off => {}
        }
        let mut vad = Vad::new(VadConfig { hangover_ms: TURN_SEGMENT_MS, ..VadConfig::default() });
        // The room's noise floor carries over from the always-on listener.
        vad.set_floor_db(self.vad.noise_floor_db());
        self.vad.reset();
        self.conversation = Some(Conversation {
            phase: Phase::Waiting,
            vad,
            preroll: PreRoll::new(conversation::PREROLL_MS),
            echo: EchoGuard::default(),
            nudger: Nudger::new(self.config.chime_in),
            asked: false,
            spoken: String::new(),
            interrupted: false,
        });
        self.open_turn(seed.filter(|s| !s.trim().is_empty()), Vec::new(), true, stt)
    }

    /// Ends the conversation (the user: Esc, ×, "Chamunda end").
    pub fn end_conversation(&mut self, stt: &mut dyn SpeechToText) -> Vec<Output> {
        let Some(conv) = self.conversation.take() else { return Vec::new() };
        if let Phase::Listening(turn) = conv.phase
            && turn.streaming
        {
            stt.stream_cancel();
        }
        vec![Output::Cue(Cue::Ended), Output::Bubble(VoiceUpdate::Stopped)]
    }

    /// The mic button while the turn is open: send what was said now. While
    /// Bhippi speaks: stop it and listen.
    pub fn send_now(&mut self, stt: &mut dyn SpeechToText) -> Vec<Output> {
        match self.state() {
            State::Listening => self.finish_turn(stt, true),
            State::Waiting => self.start_conversation(None, stt),
            State::Off => Vec::new(),
        }
    }

    /// The reply was spoken (or there was nothing to speak): the next turn
    /// opens. `asked`: the reply ended with a question.
    pub fn resume_listening(&mut self, asked: bool, stt: &mut dyn SpeechToText) -> Vec<Output> {
        let Some(conv) = &mut self.conversation else { return Vec::new() };
        conv.asked = asked;
        if !matches!(conv.phase, Phase::Waiting) {
            return Vec::new();
        }
        self.open_turn(None, Vec::new(), true, stt)
    }

    /// Bhippi said `text` (its echo is dropped from the next turn).
    pub fn spoke(&mut self, text: &str) {
        if let Some(conv) = &mut self.conversation {
            conv.spoken.push(' ');
            conv.spoken.push_str(text);
            let len = conv.spoken.chars().count();
            if len > 600 {
                conv.spoken = conv.spoken.chars().skip(len - 600).collect();
            }
        }
    }

    /// Opens the user's turn: live recognition when the engine has it, the
    /// `seed` words already heard, and `replay` (audio from before) fed in.
    /// With `chime`, the listening cue plays as the orb turns to listening
    /// (not when the user is already talking over a reply).
    fn open_turn(
        &mut self,
        seed: Option<String>,
        replay: Vec<Vec<f32>>,
        chime: bool,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        let endpoint = self.config.endpoint;
        let Some(conv) = &mut self.conversation else { return Vec::new() };
        let options = StreamOptions {
            endpointing_ms: Some(endpoint.gap_ms),
            utterance_end_ms: Some(endpoint.gap_ms),
        };
        let streaming = stt.stream_start_with(&options).unwrap_or(false);
        let mut end = Endpointer::new(endpoint, stt.punctuates());
        let committed = seed.unwrap_or_default();
        if !committed.is_empty() {
            end.words_arrived();
            end.set_text(&committed);
        }
        conv.vad.reset();
        conv.echo.reset();
        conv.interrupted = false;
        conv.nudger.new_turn(conv.asked);
        let mut out = Vec::new();
        if chime {
            out.push(Output::Cue(Cue::Listening));
        }
        out.push(Output::Bubble(VoiceUpdate::Listening));
        if !committed.is_empty() {
            out.push(Output::Bubble(VoiceUpdate::Heard {
                text: committed.clone(),
                interim: String::new(),
            }));
        }
        conv.phase = Phase::Listening(Box::new(Turn {
            end,
            streaming,
            committed,
            interim: String::new(),
            wordless_ms: 0,
        }));
        for frame in replay {
            out.extend(self.turn_frame(&frame, Playback::NONE, false, stt));
        }
        out
    }

    /// One frame of the user's turn; a `muted` one (a cue was playing) is
    /// only time passing.
    fn turn_frame(
        &mut self,
        frame: &[f32],
        playback: Playback,
        muted: bool,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        let mut out = Vec::new();
        let Some(conv) = &mut self.conversation else { return out };
        let Phase::Listening(turn) = &mut conv.phase else { return out };
        if muted {
            return self.turn_endpoint(false, stt);
        }
        let db = db_from_rms(rms(frame));
        let loud =
            conv.echo.is_speech(db, conv.vad.noise_floor_db(), playback.level_db, playback.path);
        let event = conv.vad.push(frame);
        let mut speech = loud;
        if turn.streaming {
            match stt.stream_push(frame) {
                Ok(heard) => {
                    if apply_words(turn, heard) {
                        turn.end.words_arrived();
                        turn.wordless_ms = 0;
                        out.push(caption(turn));
                    }
                }
                Err(err) => {
                    // Live words failed: the rest of the turn goes segment by segment.
                    // What is still being said comes again as a segment.
                    stt.stream_cancel();
                    turn.streaming = false;
                    let interim = std::mem::take(&mut turn.interim);
                    if !conv.vad.in_speech() {
                        join(&mut turn.committed, &interim);
                    }
                    out.push(Output::Bubble(VoiceUpdate::Notice(err.to_string())));
                }
            }
            if loud {
                turn.wordless_ms += conversation::FRAME_MS;
            }
            speech = loud && turn.wordless_ms <= WORDLESS_MS;
        } else if let Some(VadEvent::SpeechEnd(segment)) = event {
            match stt.transcribe(&segment, &[]) {
                Ok(text) if !text.trim().is_empty() => {
                    join(&mut turn.committed, text.trim());
                    out.push(caption(turn));
                }
                Ok(_) if turn.committed.is_empty() => turn.end.discard_noise(),
                Ok(_) => {}
                Err(err) => out.push(Output::Bubble(VoiceUpdate::Notice(err.to_string()))),
            }
        }
        let words = format!("{} {}", turn.committed, turn.interim);
        // The stop phrase ends the conversation as soon as it is heard
        // (also right after talking over a reply).
        if self.matcher.is_stop(&words) {
            if turn.streaming {
                stt.stream_cancel();
            }
            self.conversation = None;
            out.extend(stop_phrase_heard());
            return out;
        }
        turn.end.set_text(&words);
        out.extend(self.turn_endpoint(speech, stt));
        out
    }

    /// The turn's clock moves one frame (`speech`: the user's voice is in
    /// it): the turn may end, the conversation may time out, Bhippi may
    /// chime in.
    fn turn_endpoint(&mut self, speech: bool, stt: &mut dyn SpeechToText) -> Vec<Output> {
        let mut out = Vec::new();
        let Some(conv) = &mut self.conversation else { return out };
        let Phase::Listening(turn) = &mut conv.phase else { return out };
        // A cough or a door over the reply: nobody said anything after all.
        if conv.interrupted
            && turn.end.text().is_empty()
            && turn.end.elapsed_ms() >= FALSE_ALARM_MS
            && !speech
            && !conv.vad.in_speech()
        {
            if turn.streaming {
                stt.stream_cancel();
            }
            conv.interrupted = false;
            conv.phase = Phase::Waiting;
            conv.echo.reset();
            out.push(Output::Bubble(VoiceUpdate::Thinking));
            return out;
        }
        match turn.end.frame(speech) {
            Some(Endpoint::EndOfTurn | Endpoint::TooLong) => {
                out.extend(self.finish_turn(stt, false))
            }
            Some(Endpoint::Idle) => {
                if turn.streaming {
                    stt.stream_cancel();
                }
                self.conversation = None;
                let goodbye = conversation::idle_goodbye(self.matcher.wake_word());
                out.extend([
                    Output::Cue(Cue::Ended),
                    Output::Say(goodbye.clone()),
                    Output::Bubble(VoiceUpdate::Ended(goodbye)),
                    Output::Bubble(VoiceUpdate::Stopped),
                ]);
            }
            None => {
                if let Some(nudge) = conv.nudger.check(&turn.end) {
                    out.push(Output::Say(nudge.into()));
                    out.push(Output::Bubble(VoiceUpdate::Nudge(nudge.into())));
                    self.spoke(nudge);
                }
            }
        }
        out
    }

    /// The turn is over: its words are sent (or it was the wake word's end,
    /// a "stop", or nothing at all, which keeps listening).
    fn finish_turn(&mut self, stt: &mut dyn SpeechToText, now: bool) -> Vec<Output> {
        let Some(conv) = &mut self.conversation else { return Vec::new() };
        let Phase::Listening(turn) = &mut conv.phase else { return Vec::new() };
        let mut out = Vec::new();
        if turn.streaming {
            match stt.stream_finish() {
                Ok(heard) => {
                    apply_words(turn, heard);
                }
                Err(err) => out.push(Output::Bubble(VoiceUpdate::Notice(err.to_string()))),
            }
            let interim = std::mem::take(&mut turn.interim);
            join(&mut turn.committed, &interim);
        } else if let Some(segment) = conv.vad.flush() {
            if now {
                out.push(Output::Bubble(VoiceUpdate::Transcribing));
            }
            match stt.transcribe(&segment, &[]) {
                Ok(text) => join(&mut turn.committed, text.trim()),
                Err(err) => out.push(Output::Bubble(VoiceUpdate::Notice(err.to_string()))),
            }
        }
        let raw = std::mem::take(&mut turn.committed);
        if self.matcher.is_stop(&raw) {
            if turn.streaming {
                stt.stream_cancel();
            }
            self.conversation = None;
            out.extend(stop_phrase_heard());
            return out;
        }
        let text = conversation::strip_wake_word(&raw, &self.matcher);
        let text = conversation::remove_echo(&text, &conv.spoken);
        if text.trim().is_empty() || conversation::is_stop_command(&text) {
            // Nothing (or only "stop"): listen on, with the idle clock running.
            conv.interrupted &= text.trim().is_empty();
            if turn.streaming {
                turn.streaming = stt
                    .stream_start_with(&StreamOptions {
                        endpointing_ms: Some(self.config.endpoint.gap_ms),
                        utterance_end_ms: Some(self.config.endpoint.gap_ms),
                    })
                    .unwrap_or(false);
            }
            turn.interim.clear();
            turn.end.discard_noise();
            out.push(caption(turn));
            return out;
        }
        conv.phase = Phase::Waiting;
        conv.echo.reset();
        conv.spoken.clear();
        out.extend([
            Output::Cue(Cue::Done),
            Output::Bubble(VoiceUpdate::Final(text)),
            Output::Bubble(VoiceUpdate::Thinking),
        ]);
        out
    }

    /// One frame while Bhippi thinks or speaks: the user talking over it
    /// for long enough interrupts.
    fn waiting_frame(
        &mut self,
        frame: &[f32],
        playback: Playback,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        let Some(conv) = &mut self.conversation else { return Vec::new() };
        let db = db_from_rms(rms(frame));
        let voiced = crate::dsp::is_voiced(frame);
        if !conv.echo.frame(db, conv.vad.noise_floor_db(), playback.level_db, playback.path, voiced)
        {
            return Vec::new();
        }
        let replay = conv.preroll.take_last(BARGE_REPLAY_MS);
        let mut out = vec![
            Output::StopSpeaking { fade_ms: BARGE_FADE_MS },
            Output::Bubble(VoiceUpdate::BargeIn),
        ];
        out.extend(self.open_turn(None, replay, false, stt));
        if let Some(conv) = &mut self.conversation {
            conv.interrupted = true;
        }
        out
    }

    /// Dictation on/off (the shortcut): a cue says which.
    pub fn toggle_dictation(&mut self) -> Vec<Output> {
        self.vad.reset();
        match self.dictation.toggle() {
            Some(DictationAction::Start) => {
                vec![Output::Cue(Cue::Listening), Output::Dictation(true)]
            }
            Some(DictationAction::Stop) => vec![Output::Cue(Cue::Done), Output::Dictation(false)],
            _ => Vec::new(),
        }
    }

    /// Feeds one frame of 16 kHz mono audio (nothing playing).
    pub fn push(&mut self, frame: &[f32], stt: &mut dyn SpeechToText) -> Vec<Output> {
        self.push_frame(frame, Playback::NONE, false, stt)
    }

    /// Feeds one frame of 16 kHz mono audio, heard while `playback` plays.
    pub fn push_with(
        &mut self,
        frame: &[f32],
        playback: Playback,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        self.push_frame(frame, playback, false, stt)
    }

    /// Feeds one frame. A `muted` frame was captured while one of Bhippi's
    /// cues played: it is not listened to (no recogniser, no level, no
    /// noise floor, no barge-in), only the turn's clock moves.
    pub fn push_frame(
        &mut self,
        frame: &[f32],
        playback: Playback,
        muted: bool,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        if muted {
            let mut out = Vec::new();
            if self.conversation.is_some() {
                out.push(Output::Bubble(VoiceUpdate::Level(0.)));
                if self.state() == State::Listening {
                    out.extend(self.turn_frame(frame, playback, true, stt));
                }
            }
            if self.compose.is_some() {
                out.push(Output::Compose(VoiceUpdate::Level(0.)));
            }
            return out;
        }
        let mut out = Vec::new();
        if let Some(conv) = &mut self.conversation {
            out.push(Output::Bubble(VoiceUpdate::Level(level_from_rms(rms(frame)))));
            conv.preroll.push(frame);
            if self.state() == State::Listening {
                out.extend(self.turn_frame(frame, playback, false, stt));
            } else {
                out.extend(self.waiting_frame(frame, playback, stt));
            }
            if self.compose.is_none() {
                // The conversation has the mic to itself.
                return out;
            }
        }
        if let Some(compose) = &mut self.compose {
            out.push(Output::Compose(VoiceUpdate::Level(level_from_rms(rms(frame)))));
            if compose.streaming {
                match stt.stream_push(frame) {
                    Ok(heard) => out.extend(heard.into_iter().map(compose_words)),
                    Err(_) => {
                        // Live words failed: the rest goes segment by segment.
                        stt.stream_cancel();
                        compose.streaming = false;
                    }
                }
            }
        }
        match self.vad.push(frame) {
            Some(VadEvent::SpeechStart) => {
                out.push(Output::SpeechStarted);
                if self.compose.is_some_and(|c| !c.streaming) {
                    out.push(Output::Compose(VoiceUpdate::Partial(LISTENING_PLACEHOLDER.into())));
                }
            }
            Some(VadEvent::SpeechEnd(segment)) => out.extend(self.segment(&segment, stt)),
            Some(VadEvent::Discarded) | None => {}
        }
        out
    }

    /// The end of composer dictation: the last words, then `Stopped`.
    /// Noise without words (segment by segment) keeps listening instead.
    fn finish_compose(
        &mut self,
        segment: Option<&[f32]>,
        stt: &mut dyn SpeechToText,
    ) -> Vec<Output> {
        let Some(compose) = self.compose else { return Vec::new() };
        let mut out = Vec::new();
        if compose.streaming {
            match stt.stream_finish() {
                // Whatever is left is final now.
                Ok(heard) => {
                    out.extend(heard.into_iter().map(|h| compose_words(Heard::last(&h.text))))
                }
                Err(err) => out.push(Output::Compose(VoiceUpdate::Notice(err.to_string()))),
            }
        } else if let Some(segment) = segment {
            out.push(Output::Compose(VoiceUpdate::Transcribing));
            match stt.transcribe(segment, &[]) {
                Ok(text) => out.push(Output::Compose(VoiceUpdate::Final(text.trim().to_string()))),
                Err(err) => out.push(Output::Compose(VoiceUpdate::Notice(err.to_string()))),
            }
        }
        self.compose = None;
        out.push(Output::Compose(VoiceUpdate::Stopped));
        out
    }

    fn segment(&mut self, segment: &[f32], stt: &mut dyn SpeechToText) -> Vec<Output> {
        if self.compose.is_some() {
            return self.compose_segment(segment, stt);
        }
        if self.conversation.is_some() {
            return Vec::new();
        }
        if self.dictation.is_typing() {
            let text = match stt.transcribe(segment, &[]) {
                Ok(text) => text,
                Err(err) => return vec![Output::Error(err.to_string())],
            };
            if self.config.wake && self.matcher.detect(&text) == Some(WakeEvent::End) {
                self.dictation.stop();
                return vec![Output::Dictation(false), Output::Wake(WakeEvent::End)];
            }
            return self.dictate(&text);
        }
        if !(self.config.wake || self.config.dictation_voice) {
            return Vec::new();
        }

        let mut phrases = Vec::new();
        if self.config.wake {
            phrases.extend(self.matcher.phrases());
        }
        if self.config.dictation_voice {
            phrases.push("start typing".to_string());
        }
        let text = match stt.transcribe(segment, &phrases) {
            Ok(text) => text,
            Err(err) => return vec![Output::Error(err.to_string())],
        };
        if self.config.wake {
            match self.matcher.detect(&text) {
                Some(WakeEvent::Open) => {
                    // "Chamunda, open the browser": the words after it are
                    // the start of the first turn.
                    let seed = conversation::after_wake_word(&text, &self.matcher);
                    let mut out = vec![Output::Wake(WakeEvent::Open)];
                    out.extend(self.start_conversation(seed, stt));
                    return out;
                }
                Some(WakeEvent::End) => return vec![Output::Wake(WakeEvent::End)],
                None => {}
            }
        }
        if self.config.dictation_voice {
            return self.dictate(&text);
        }
        // Not for us: the audio and its text are dropped here.
        Vec::new()
    }

    /// A pause ended a stretch of speech while dictating into the composer:
    /// its words are final and dictation goes on (only the user stops it).
    /// A live engine keeps sending its own words across pauses.
    fn compose_segment(&mut self, segment: &[f32], stt: &mut dyn SpeechToText) -> Vec<Output> {
        let Some(compose) = self.compose else { return Vec::new() };
        if compose.streaming {
            return Vec::new();
        }
        let mut out = vec![Output::Compose(VoiceUpdate::Transcribing)];
        match stt.transcribe(segment, &[]) {
            // Clears the placeholder; listening goes on.
            Ok(text) if text.trim().is_empty() => {
                out.push(Output::Compose(VoiceUpdate::Partial(String::new())))
            }
            Ok(text) => out.push(Output::Compose(VoiceUpdate::Final(text.trim().to_string()))),
            Err(err) => {
                out.push(Output::Compose(VoiceUpdate::Partial(String::new())));
                out.push(Output::Compose(VoiceUpdate::Notice(err.to_string())));
            }
        }
        out
    }

    fn dictate(&mut self, text: &str) -> Vec<Output> {
        self.dictation
            .handle(text)
            .into_iter()
            .map(|action| match action {
                DictationAction::Start => Output::Dictation(true),
                DictationAction::Stop => Output::Dictation(false),
                DictationAction::Type(text) => Output::Type(text),
            })
            .collect()
    }
}

/// The stop phrase was heard: the "ended" sound, the bubble stops, then
/// the app ends the rest (closes the bubble, takes back computer use).
/// `Stopped` comes before `Wake(End)` so the app knows nothing is left to
/// stop (no second stop).
fn stop_phrase_heard() -> [Output; 3] {
    [Output::Cue(Cue::Ended), Output::Bubble(VoiceUpdate::Stopped), Output::Wake(WakeEvent::End)]
}

/// Live words into the turn; whether its words changed.
fn apply_words(turn: &mut Turn, heard: Vec<Heard>) -> bool {
    let mut changed = false;
    for h in heard {
        let text = h.text.trim();
        if h.is_final {
            if !text.is_empty() {
                join(&mut turn.committed, text);
                changed = true;
            }
            changed |= !turn.interim.is_empty();
            turn.interim.clear();
        } else if turn.interim != text {
            turn.interim = text.to_string();
            changed = true;
        }
    }
    changed
}

fn join(to: &mut String, words: &str) {
    if words.is_empty() {
        return;
    }
    if !to.is_empty() {
        to.push(' ');
    }
    to.push_str(words);
}

/// The turn's captions for the bubble.
fn caption(turn: &Turn) -> Output {
    Output::Bubble(VoiceUpdate::Heard {
        text: turn.committed.clone(),
        interim: turn.interim.clone(),
    })
}

/// Live words for the composer.
fn compose_words(heard: Heard) -> Output {
    let text = heard.text.trim().to_string();
    Output::Compose(if heard.is_final {
        VoiceUpdate::Final(text)
    } else {
        VoiceUpdate::Partial(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FRAME;
    use crate::conversation::DEFAULT_IDLE_CAP_MS;
    use crate::stt::Scripted;

    fn frame(amplitude: f32) -> Vec<f32> {
        (0..FRAME).map(|i| amplitude * (i as f32 * 0.3).sin()).collect()
    }

    /// `quiet_before` ms of quiet, `ms` of "speech", then `quiet_after` ms.
    fn speak(
        p: &mut Pipeline,
        stt: &mut Scripted,
        quiet_before: usize,
        ms: usize,
        quiet_after: usize,
    ) -> Vec<Output> {
        let mut out = Vec::new();
        let frames = |n: usize, a: f32| vec![frame(a); n];
        for f in frames(quiet_before / 20, 0.0005)
            .into_iter()
            .chain(frames(ms / 20, 0.3))
            .chain(frames(quiet_after / 20, 0.0005))
        {
            out.extend(p.push(&f, stt));
        }
        out
    }

    /// Half a second of quiet, `ms` of "speech", then a second of quiet.
    fn say(p: &mut Pipeline, stt: &mut Scripted, ms: usize) -> Vec<Output> {
        speak(p, stt, 500, ms, 1000)
    }

    /// Without levels and sound cues (cues have their own tests).
    fn without_levels(out: Vec<Output>) -> Vec<Output> {
        out.into_iter()
            .filter(|o| {
                !matches!(
                    o,
                    Output::Bubble(VoiceUpdate::Level(_)) | Output::SpeechStarted | Output::Cue(_)
                )
            })
            .collect()
    }

    /// The cues and the bubble's states, in order: what the user hears
    /// and sees.
    fn heard_and_seen(out: &[Output]) -> Vec<String> {
        out.iter()
            .filter_map(|o| match o {
                Output::Cue(cue) => Some(format!("cue:{}", cue.id())),
                Output::Bubble(VoiceUpdate::Listening) => Some("listening".into()),
                Output::Bubble(VoiceUpdate::Final(_)) => Some("sent".into()),
                Output::Bubble(VoiceUpdate::Thinking) => Some("thinking".into()),
                Output::Bubble(VoiceUpdate::BargeIn) => Some("barge-in".into()),
                Output::Bubble(VoiceUpdate::Ended(_)) => Some("ended".into()),
                Output::Bubble(VoiceUpdate::Stopped) => Some("stopped".into()),
                Output::Wake(WakeEvent::Open) => Some("wake".into()),
                Output::Wake(WakeEvent::End) => Some("wake-end".into()),
                Output::StopSpeaking { .. } => Some("stop-speaking".into()),
                Output::Say(_) => Some("say".into()),
                _ => None,
            })
            .collect()
    }

    fn cues(out: &[Output]) -> Vec<Cue> {
        out.iter()
            .filter_map(|o| match o {
                Output::Cue(cue) => Some(*cue),
                _ => None,
            })
            .collect()
    }

    /// The bubble's updates without levels and captions.
    fn bubble(out: Vec<Output>) -> Vec<Output> {
        without_levels(out)
            .into_iter()
            .filter(|o| !matches!(o, Output::Bubble(VoiceUpdate::Heard { .. })))
            .collect()
    }

    fn wake_config() -> PipelineConfig {
        PipelineConfig { wake: true, ..PipelineConfig::default() }
    }

    fn sent(out: &[Output]) -> Option<String> {
        out.iter().find_map(|o| match o {
            Output::Bubble(VoiceUpdate::Final(text)) => Some(text.clone()),
            _ => None,
        })
    }

    #[test]
    fn nothing_listens_by_default() {
        let mut p = Pipeline::new(PipelineConfig::default());
        assert!(!p.needs_mic());
        let mut stt = Scripted::new(&["Chamunda"]);
        assert!(without_levels(say(&mut p, &mut stt, 600)).is_empty());
        assert!(stt.calls.is_empty(), "no engine call without a mode");
    }

    #[test]
    fn the_wake_word_opens_a_conversation_and_the_next_words_are_sent() {
        let mut p = Pipeline::new(wake_config());
        assert!(p.needs_mic());
        let mut stt = Scripted::new(&["Chamunda", "Make a new project", "called Atlas."]);
        let out = without_levels(say(&mut p, &mut stt, 600));
        assert_eq!(
            out,
            vec![Output::Wake(WakeEvent::Open), Output::Bubble(VoiceUpdate::Listening)]
        );
        assert!(p.in_turn());
        assert!(stt.calls[0].contains(&"Chamunda".to_string()));

        // A thinking pause (1 s) in the middle does not end the turn.
        let out = speak(&mut p, &mut stt, 300, 1200, 1000);
        assert!(out.iter().any(|o| matches!(o, Output::Bubble(VoiceUpdate::Level(_)))));
        assert_eq!(sent(&out), None);
        assert!(out.contains(&Output::Bubble(VoiceUpdate::Heard {
            text: "Make a new project".into(),
            interim: String::new()
        })));
        let out = speak(&mut p, &mut stt, 0, 800, 2600);
        assert_eq!(sent(&out).as_deref(), Some("Make a new project called Atlas."));
        assert!(out.contains(&Output::Bubble(VoiceUpdate::Thinking)));
        assert!(p.is_waiting() && p.needs_mic());
        // The turn was transcribed freely, without the wake phrases.
        assert!(stt.calls[1].is_empty());
    }

    #[test]
    fn the_wake_word_and_a_command_in_one_breath() {
        let mut p = Pipeline::new(wake_config());
        let mut stt = Scripted::new(&["Chamunda, open the browser."]);
        let out = say(&mut p, &mut stt, 1500);
        assert_eq!(
            without_levels(out),
            vec![
                Output::Wake(WakeEvent::Open),
                Output::Bubble(VoiceUpdate::Listening),
                Output::Bubble(VoiceUpdate::Heard {
                    text: "Open the browser.".into(),
                    interim: String::new()
                }),
            ]
        );
        // Nothing more is said: it is sent after the pause.
        let out = speak(&mut p, &mut stt, 1600, 0, 0);
        assert_eq!(sent(&out).as_deref(), Some("Open the browser."));
    }

    #[test]
    fn other_speech_is_dropped_while_waiting_for_the_wake_word() {
        let mut p = Pipeline::new(wake_config());
        let mut stt = Scripted::new(&["what time is it", ""]);
        assert!(without_levels(say(&mut p, &mut stt, 600)).is_empty());
        assert!(without_levels(say(&mut p, &mut stt, 600)).is_empty());
        assert!(!p.is_listening());
    }

    #[test]
    fn chamunda_end_stops_the_conversation() {
        let mut p = Pipeline::new(wake_config());
        let mut stt = Scripted::new(&["Chamunda end"]);
        p.start_conversation(None, &mut stt);
        let out = bubble(speak(&mut p, &mut stt, 300, 700, 2600));
        assert_eq!(out, vec![Output::Bubble(VoiceUpdate::Stopped), Output::Wake(WakeEvent::End)]);
        assert!(!p.is_listening());
        // While idle it is an End too (closes the bubble).
        let mut stt = Scripted::new(&["Chamunda end"]);
        assert_eq!(without_levels(say(&mut p, &mut stt, 700)), vec![Output::Wake(WakeEvent::End)]);
    }

    #[test]
    fn chamunda_stop_ends_the_conversation_as_soon_as_it_is_heard() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Chamunda stop"]);
        p.start_conversation(None, &mut stt);
        let out = bubble(speak(&mut p, &mut stt, 300, 700, 2600));
        assert_eq!(out, vec![Output::Bubble(VoiceUpdate::Stopped), Output::Wake(WakeEvent::End)]);
        assert!(!p.is_listening(), "ends even with the wake word off");
    }

    #[test]
    fn a_custom_wake_word_and_stop_phrase_drive_the_loop() {
        let mut p = Pipeline::new(wake_config());
        p.set_phrases("Hey Bhippi", "Goodbye Bhippi");
        let mut stt = Scripted::new(&["Chamunda"]);
        assert!(without_levels(say(&mut p, &mut stt, 600)).is_empty(), "the old word sleeps");
        let mut stt = Scripted::new(&["Hey Bippy"]);
        let out = without_levels(say(&mut p, &mut stt, 600));
        assert_eq!(out[0], Output::Wake(WakeEvent::Open));
        assert!(stt.calls[0].contains(&"Hey Bhippi".to_string()), "{:?}", stt.calls);
        let mut stt = Scripted::new(&["Good bye, Bhippi."]);
        let out = bubble(speak(&mut p, &mut stt, 300, 700, 2600));
        assert_eq!(out, vec![Output::Bubble(VoiceUpdate::Stopped), Output::Wake(WakeEvent::End)]);
    }

    #[test]
    fn the_loop_listens_again_after_the_reply() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["What's on my plate today?", "Thanks."]);
        p.start_conversation(None, &mut stt);
        let out = speak(&mut p, &mut stt, 300, 900, 1700);
        assert_eq!(sent(&out).as_deref(), Some("What's on my plate today?"));
        // Thinking: silence never times out.
        assert!(bubble(speak(&mut p, &mut stt, 20_000, 0, 0)).is_empty());
        assert!(p.is_waiting());
        // The reply was spoken: the next turn opens by itself.
        assert_eq!(
            without_levels(p.resume_listening(false, &mut stt)),
            vec![Output::Bubble(VoiceUpdate::Listening)]
        );
        let out = speak(&mut p, &mut stt, 300, 600, 1700);
        assert_eq!(sent(&out).as_deref(), Some("Thanks."));
    }

    #[test]
    fn nobody_speaking_ends_the_conversation_at_the_cap() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&[]);
        p.start_conversation(None, &mut stt);
        let out = bubble(speak(&mut p, &mut stt, 12_000, 0, 0));
        assert_eq!(
            out,
            vec![
                Output::Say(conversation::idle_goodbye(WAKE_WORD)),
                Output::Bubble(VoiceUpdate::Ended(conversation::idle_goodbye(WAKE_WORD))),
                Output::Bubble(VoiceUpdate::Stopped),
            ]
        );
        assert!(!p.is_listening() && !p.needs_mic());
    }

    #[test]
    fn talking_over_the_reply_interrupts_and_keeps_the_first_words() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Open the browser.", "No, the other one."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        assert!(p.is_waiting());
        // Bhippi speaks at −12 dBFS into speakers; its echo comes back at
        // −40 dB (quiet frames here) and never interrupts.
        let playing = Playback { level_db: Some(-12.), path: EchoPath::Open };
        let quiet = frame(0.003);
        for _ in 0..150 {
            assert!(bubble(p.push_with(&quiet, playing, &mut stt)).is_empty());
        }
        // The user talks over it, loudly: within a quarter second it fades.
        let loud = frame(0.3);
        let mut out = Vec::new();
        for _ in 0..13 {
            out.extend(p.push_with(&loud, playing, &mut stt));
        }
        let out = bubble(out);
        assert_eq!(
            out[..3],
            [
                Output::StopSpeaking { fade_ms: BARGE_FADE_MS },
                Output::Bubble(VoiceUpdate::BargeIn),
                Output::Bubble(VoiceUpdate::Listening),
            ]
        );
        assert!(p.in_turn());
        // The turn includes what was said before the interruption was certain.
        let out = speak(&mut p, &mut stt, 0, 600, 1700);
        assert_eq!(sent(&out).as_deref(), Some("No, the other one."));
    }

    #[test]
    fn a_noise_over_the_reply_does_not_lose_it() {
        let mut p = Pipeline::new(PipelineConfig::default());
        // The noise gives no words.
        let mut stt = Scripted::new(&["Open the browser.", ""]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        let playing = Playback { level_db: Some(-12.), path: EchoPath::Open };
        for _ in 0..150 {
            p.push_with(&frame(0.003), playing, &mut stt);
        }
        for _ in 0..13 {
            p.push_with(&frame(0.3), playing, &mut stt);
        }
        assert!(p.in_turn(), "it was loud enough to interrupt");
        let mut out = Vec::new();
        for _ in 0..200 {
            out.extend(p.push(&frame(0.0005), &mut stt));
        }
        assert!(p.is_waiting(), "back to the reply");
        assert!(out.contains(&Output::Bubble(VoiceUpdate::Thinking)));
        assert_eq!(sent(&out), None, "nothing was sent");
    }

    #[test]
    fn stop_while_speaking_only_stops() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Tell me a story.", "Stop."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        let playing = Playback { level_db: Some(-12.), path: EchoPath::Safe };
        let mut out = Vec::new();
        for _ in 0..30 {
            out.extend(p.push_with(&frame(0.3), playing, &mut stt));
        }
        assert!(out.contains(&Output::StopSpeaking { fade_ms: BARGE_FADE_MS }));
        let out = speak(&mut p, &mut stt, 0, 0, 1700);
        assert_eq!(sent(&out), None, "\"stop\" is not sent");
        assert!(p.in_turn(), "it listens on");
    }

    #[test]
    fn bhippis_echo_is_dropped_from_the_next_turn() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Hi.", "the build is done. Great, ship it."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        p.spoke("I checked and the build is done.");
        p.resume_listening(false, &mut stt);
        let out = speak(&mut p, &mut stt, 300, 900, 1700);
        assert_eq!(sent(&out).as_deref(), Some("Great, ship it."));
    }

    #[test]
    fn live_words_caption_the_turn_and_unfinished_words_wait_longer() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut batches = vec![
            vec![Heard::interim("Make the")],
            vec![Heard::interim("Make the header")],
            vec![Heard::last("Make the header blue and")],
        ];
        batches.resize(400, Vec::new());
        let mut stt = Scripted::live(batches, vec![Heard::last("bold.")]);
        let out = without_levels(p.start_conversation(None, &mut stt));
        assert_eq!(out, vec![Output::Bubble(VoiceUpdate::Listening)]);
        assert_eq!(stt.starts, 1);
        let mut out = Vec::new();
        for _ in 0..3 {
            out.extend(p.push(&frame(0.3), &mut stt));
        }
        let captions: Vec<_> = out
            .into_iter()
            .filter_map(|o| match o {
                Output::Bubble(VoiceUpdate::Heard { text, interim }) => Some((text, interim)),
                _ => None,
            })
            .collect();
        assert_eq!(
            captions,
            [
                (String::new(), "Make the".to_string()),
                (String::new(), "Make the header".to_string()),
                ("Make the header blue and".to_string(), String::new()),
            ]
        );
        // "… and": 0.8 s of quiet is not enough; 1.7 s is.
        assert_eq!(sent(&speak(&mut p, &mut stt, 1200, 0, 0)), None);
        let out = speak(&mut p, &mut stt, 520, 0, 0);
        assert_eq!(sent(&out).as_deref(), Some("Make the header blue and bold."));
    }

    #[test]
    fn the_mic_button_sends_now_and_cancelling_sends_nothing() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["open the browser"]);
        p.start_conversation(None, &mut stt);
        for _ in 0..25 {
            p.push(&frame(0.0005), &mut stt);
        }
        for _ in 0..30 {
            p.push(&frame(0.3), &mut stt);
        }
        let out = without_levels(p.send_now(&mut stt));
        assert_eq!(
            out,
            vec![
                Output::Bubble(VoiceUpdate::Transcribing),
                Output::Bubble(VoiceUpdate::Final("open the browser".into())),
                Output::Bubble(VoiceUpdate::Thinking),
            ]
        );
        // Ending it sends nothing.
        p.start_conversation(None, &mut stt);
        assert_eq!(
            without_levels(p.end_conversation(&mut stt)),
            vec![Output::Bubble(VoiceUpdate::Stopped)]
        );
        assert!(!p.needs_mic());
    }

    #[test]
    fn noise_without_words_keeps_listening() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["", "Yes."]);
        p.start_conversation(None, &mut stt);
        let out = speak(&mut p, &mut stt, 300, 400, 2000);
        assert_eq!(sent(&out), None);
        assert!(p.in_turn());
        let out = speak(&mut p, &mut stt, 300, 400, 1700);
        assert_eq!(sent(&out).as_deref(), Some("Yes."));
    }

    #[test]
    fn bhippi_chimes_in_after_a_question() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Plan my day."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        p.resume_listening(true, &mut stt);
        let out = bubble(speak(&mut p, &mut stt, 6000, 0, 0));
        assert_eq!(
            out,
            vec![
                Output::Say(conversation::NUDGE_QUIET.into()),
                Output::Bubble(VoiceUpdate::Nudge(conversation::NUDGE_QUIET.into())),
            ]
        );
        // Off in Settings: never.
        let mut p = Pipeline::new(PipelineConfig { chime_in: false, ..PipelineConfig::default() });
        let mut stt = Scripted::new(&["Plan my day."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        p.resume_listening(true, &mut stt);
        assert!(bubble(speak(&mut p, &mut stt, 8000, 0, 0)).is_empty());
    }

    #[test]
    fn voice_dictation_types_until_stop_typing() {
        let config = PipelineConfig { dictation_voice: true, ..PipelineConfig::default() };
        let mut p = Pipeline::new(config);
        let mut stt =
            Scripted::new(&["start typing", "Dear Sam,", "see you soon. Stop typing.", "ignored"]);
        let mut out = Vec::new();
        for _ in 0..4 {
            out.extend(without_levels(say(&mut p, &mut stt, 600)));
        }
        assert_eq!(
            out,
            vec![
                Output::Dictation(true),
                Output::Type("Dear Sam,".into()),
                Output::Type(" see you soon.".into()),
                Output::Dictation(false),
            ]
        );
        assert_eq!(stt.calls[0], vec!["start typing".to_string()]);
        assert!(stt.calls[1].is_empty(), "typing transcribes freely");
    }

    #[test]
    fn the_shortcut_types_without_the_voice_command() {
        let mut p = Pipeline::new(PipelineConfig::default());
        assert_eq!(without_levels(p.toggle_dictation()), vec![Output::Dictation(true)]);
        assert!(p.needs_mic());
        let mut stt = Scripted::new(&["hello"]);
        assert_eq!(without_levels(say(&mut p, &mut stt, 500)), vec![Output::Type("hello".into())]);
        assert_eq!(without_levels(p.toggle_dictation()), vec![Output::Dictation(false)]);
        assert!(!p.needs_mic());
    }

    fn compose(out: Vec<Output>) -> Vec<VoiceUpdate> {
        out.into_iter()
            .filter_map(|o| match o {
                Output::Compose(VoiceUpdate::Level(_)) => None,
                Output::Compose(u) => Some(u),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn composer_dictation_keeps_listening_across_pauses_until_toggled_off() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["And once a person speaks,", "it should show."]);
        let out = p.start_compose(&mut stt);
        assert_eq!(cues(&out), [Cue::Listening], "the chime says it listens");
        assert_eq!(compose(out), vec![VoiceUpdate::Listening]);
        assert!(p.needs_mic() && p.is_composing());
        let out = say(&mut p, &mut stt, 800);
        assert!(out.iter().any(|o| matches!(o, Output::Compose(VoiceUpdate::Level(_)))));
        assert_eq!(
            compose(out),
            vec![
                VoiceUpdate::Partial(LISTENING_PLACEHOLDER.into()),
                VoiceUpdate::Transcribing,
                VoiceUpdate::Final("And once a person speaks,".into()),
            ],
            "the pause makes the words final but does not stop"
        );
        assert!(p.is_composing() && p.needs_mic());
        // A long silence (a minute) does not stop it either.
        let out = speak(&mut p, &mut stt, 60_000, 0, 0);
        assert!(!compose(out).contains(&VoiceUpdate::Stopped));
        assert!(p.is_composing());
        // More words after the pause are appended as their own stretch.
        let out = compose(say(&mut p, &mut stt, 700));
        assert_eq!(out.last(), Some(&VoiceUpdate::Final("it should show.".into())));
        assert!(p.is_composing());
        // Only the toggle (or Enter / Esc) stops it, with the "done" sound.
        let out = p.stop_compose(false, &mut stt);
        assert_eq!(cues(&out), [Cue::Done]);
        assert_eq!(compose(out), vec![VoiceUpdate::Stopped]);
        assert!(!p.is_composing() && !p.needs_mic());
        // Starting again while it runs changes nothing (no second chime).
        p.start_compose(&mut stt);
        assert!(cues(&p.start_compose(&mut stt)).is_empty());
    }

    #[test]
    fn composer_dictation_streams_live_words() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let batches = vec![
            vec![],
            vec![Heard::interim("And once")],
            vec![Heard::interim("And once a person")],
            vec![Heard::last("And once a person speaks,")],
            vec![Heard::interim("it should")],
        ];
        let mut stt = Scripted::live(batches, vec![Heard::interim("it should show")]);
        p.start_compose(&mut stt);
        assert!(stt.streaming);
        let mut out = Vec::new();
        for _ in 0..5 {
            out.extend(p.push(&frame(0.3), &mut stt));
        }
        assert_eq!(
            compose(out),
            vec![
                VoiceUpdate::Partial("And once".into()),
                VoiceUpdate::Partial("And once a person".into()),
                VoiceUpdate::Final("And once a person speaks,".into()),
                VoiceUpdate::Partial("it should".into()),
            ]
        );
        // The mic button: what is left becomes final, then it stops.
        assert_eq!(
            compose(p.stop_compose(false, &mut stt)),
            vec![VoiceUpdate::Final("it should show".into()), VoiceUpdate::Stopped]
        );
        assert!(!stt.streaming && !p.needs_mic());
    }

    #[test]
    fn composer_dictation_stop_conditions() {
        // Esc: nothing more is written.
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::live(vec![vec![Heard::interim("hel")]], vec![Heard::last("x")]);
        p.start_compose(&mut stt);
        p.push(&frame(0.3), &mut stt);
        let out = p.stop_compose(true, &mut stt);
        assert_eq!(cues(&out), [Cue::Done]);
        assert_eq!(compose(out), vec![VoiceUpdate::Stopped]);
        assert!(!stt.streaming && !p.needs_mic());
        assert!(p.stop_compose(true, &mut stt).is_empty(), "already stopped: no second sound");

        // Nothing said at all: it keeps listening (no timeout).
        let mut stt = Scripted::new(&[]);
        p.start_compose(&mut stt);
        let out = speak(&mut p, &mut stt, 20_000, 0, 0);
        assert!(compose(out).is_empty());
        assert!(p.is_composing() && p.needs_mic());
        p.stop_compose(true, &mut stt);

        // A live engine: speech ending (a pause) keeps the stream going.
        let mut batches = vec![vec![Heard::last("Hello there.")]];
        batches.resize(200, Vec::new());
        batches.push(vec![Heard::last("And more.")]);
        let mut stt = Scripted::live(batches, Vec::new());
        p.start_compose(&mut stt);
        let out = compose(speak(&mut p, &mut stt, 0, 600, 3_400));
        assert_eq!(out, vec![VoiceUpdate::Final("Hello there.".into())]);
        assert!(p.is_composing() && stt.streaming, "still streaming after the pause");
        let out = compose(speak(&mut p, &mut stt, 0, 40, 0));
        assert_eq!(out, vec![VoiceUpdate::Final("And more.".into())]);
        assert_eq!(compose(p.stop_compose(false, &mut stt)), vec![VoiceUpdate::Stopped]);
        assert!(!stt.streaming);

        // Noise without words keeps listening; the mic button mid-sentence
        // finishes the words spoken so far.
        let mut stt = Scripted::new(&["", "open the browser"]);
        p.start_compose(&mut stt);
        let out = compose(say(&mut p, &mut stt, 400));
        assert_eq!(out.last(), Some(&VoiceUpdate::Partial(String::new())));
        assert!(p.is_composing());
        for _ in 0..30 {
            p.push(&frame(0.3), &mut stt);
        }
        assert_eq!(
            compose(p.stop_compose(false, &mut stt)),
            vec![
                VoiceUpdate::Transcribing,
                VoiceUpdate::Final("open the browser".into()),
                VoiceUpdate::Stopped,
            ]
        );

        // The mic closing (lost device) ends it too.
        p.start_compose(&mut stt);
        assert_eq!(p.reset(), vec![Output::Compose(VoiceUpdate::Stopped)]);
        assert!(!p.needs_mic());
    }

    #[test]
    fn typing_dictation_is_a_toggle_with_sounds() {
        let mut p = Pipeline::new(PipelineConfig::default());
        assert_eq!(
            p.toggle_dictation(),
            vec![Output::Cue(Cue::Listening), Output::Dictation(true)]
        );
        let mut stt = Scripted::new(&["one", "two"]);
        // Pauses and silence never stop typing.
        say(&mut p, &mut stt, 500);
        speak(&mut p, &mut stt, 30_000, 0, 0);
        say(&mut p, &mut stt, 500);
        assert!(p.is_typing());
        assert_eq!(p.toggle_dictation(), vec![Output::Cue(Cue::Done), Output::Dictation(false)]);
    }

    // ── The spoken conversation, end to end, with its sounds ──

    /// Bhippi speaks `ms` of its reply into open speakers while the user is
    /// quiet (its echo comes back softly).
    fn reply_plays(p: &mut Pipeline, stt: &mut Scripted, ms: usize) -> Vec<Output> {
        let playing = Playback { level_db: Some(-12.), path: EchoPath::Open };
        let mut out = Vec::new();
        for _ in 0..ms / 20 {
            out.extend(p.push_with(&frame(0.003), playing, stt));
        }
        out
    }

    /// The user talks over whatever plays for `ms`.
    fn talk_over(p: &mut Pipeline, stt: &mut Scripted, ms: usize, play: bool) -> Vec<Output> {
        let playing = if play {
            Playback { level_db: Some(-12.), path: EchoPath::Open }
        } else {
            Playback::NONE
        };
        let mut out = Vec::new();
        for _ in 0..ms / 20 {
            out.extend(p.push_with(&frame(0.3), playing, stt));
        }
        out
    }

    #[test]
    fn the_whole_loop_sounds_and_shows_each_step() {
        let mut p = Pipeline::new(wake_config());
        let mut stt =
            Scripted::new(&["Chamunda", "Open the browser.", "And make it dark.", "Chamunda stop"]);
        // Idle → the wake word: the chime as the orb turns to listening.
        let out = say(&mut p, &mut stt, 600);
        assert_eq!(heard_and_seen(&out), ["wake", "cue:listening", "listening"]);
        // Speaking, then the pause: the "done" tone with the words sent.
        let out = speak(&mut p, &mut stt, 300, 900, 1700);
        assert_eq!(heard_and_seen(&out), ["cue:done", "sent", "thinking"]);
        assert!(p.is_waiting());
        // Thinking, then speaking the gist: no sounds, nothing captured.
        let calls = stt.calls.len();
        let out = speak(&mut p, &mut stt, 3_000, 0, 0);
        assert!(heard_and_seen(&out).is_empty());
        assert!(heard_and_seen(&reply_plays(&mut p, &mut stt, 2_000)).is_empty());
        assert_eq!(stt.calls.len(), calls, "the reply never reaches the recogniser");
        // The reply was spoken: the loop listens again, with the chime.
        let out = p.resume_listening(false, &mut stt);
        assert_eq!(heard_and_seen(&out), ["cue:listening", "listening"]);
        let out = speak(&mut p, &mut stt, 300, 900, 1700);
        assert_eq!(heard_and_seen(&out), ["cue:done", "sent", "thinking"]);
        p.resume_listening(false, &mut stt);
        // "Chamunda stop" while listening: the "ended" sound, once.
        let out = speak(&mut p, &mut stt, 300, 700, 2600);
        assert_eq!(heard_and_seen(&out), ["cue:ended", "stopped", "wake-end"]);
        assert!(!p.is_listening());
        // Back to waiting for the wake word: the mic stays open only for it.
        assert!(p.needs_mic());
        let mut off = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Chamunda stop"]);
        off.start_conversation(None, &mut stt);
        speak(&mut off, &mut stt, 300, 700, 2600);
        assert!(!off.needs_mic(), "no lingering capture without the wake word");
    }

    #[test]
    fn the_stop_phrase_ends_it_while_thinking() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Plan my week.", "Chamunda stop"]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 900, 1700);
        assert!(p.is_waiting());
        // Talking while it thinks opens a turn at once (no chime: the user
        // is already speaking), then the stop phrase ends everything.
        let mut out = talk_over(&mut p, &mut stt, 700, false);
        out.extend(speak(&mut p, &mut stt, 0, 0, 1000));
        let seen = heard_and_seen(&out);
        assert_eq!(seen[..3], ["stop-speaking", "barge-in", "listening"]);
        assert_eq!(seen[3..], ["cue:ended", "stopped", "wake-end"]);
        assert!(!p.is_listening() && !p.needs_mic());
    }

    #[test]
    fn the_stop_phrase_ends_it_while_speaking() {
        // A custom stop phrase, said over the reply on open speakers.
        let mut p = Pipeline::new(PipelineConfig::default());
        p.set_phrases("Hey Bhippi", "Goodbye Bhippi");
        let mut stt = Scripted::new(&["Tell me a story.", "Goodbye Bhippi."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 900, 1700);
        reply_plays(&mut p, &mut stt, 1_000);
        let mut out = talk_over(&mut p, &mut stt, 700, true);
        out.extend(speak(&mut p, &mut stt, 0, 0, 1000));
        let seen = heard_and_seen(&out);
        assert_eq!(seen[..3], ["stop-speaking", "barge-in", "listening"]);
        assert_eq!(seen[3..], ["cue:ended", "stopped", "wake-end"]);
        assert_eq!(cues(&out), [Cue::Ended], "one sound, no chime over the user");
        assert!(!p.is_listening() && !p.needs_mic());
    }

    #[test]
    fn chamunda_end_and_live_words_end_it_too() {
        // "Chamunda end" through a live engine, heard mid-turn: the stream
        // is cancelled with it.
        let mut batches = vec![vec![Heard::interim("Chamunda")], vec![Heard::last("Chamunda end")]];
        batches.resize(50, Vec::new());
        let mut stt = Scripted::live(batches, Vec::new());
        let mut p = Pipeline::new(PipelineConfig::default());
        p.start_conversation(None, &mut stt);
        let out = talk_over(&mut p, &mut stt, 60, false);
        assert_eq!(heard_and_seen(&out), ["cue:ended", "stopped", "wake-end"]);
        assert!(!stt.streaming, "no lingering capture");
        assert!(!p.is_listening());
    }

    #[test]
    fn nobody_speaking_ends_it_with_the_ended_sound_first() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&[]);
        let out = p.start_conversation(None, &mut stt);
        assert_eq!(cues(&out), [Cue::Listening]);
        let out = speak(&mut p, &mut stt, 12_000, 0, 0);
        // The sound, then the goodbye (the speaker plays them in order).
        assert_eq!(heard_and_seen(&out), ["cue:ended", "say", "ended", "stopped"]);
        assert!(!p.needs_mic());
    }

    #[test]
    fn the_close_button_and_a_lost_mic_end_it_once() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Hi."]);
        p.start_conversation(None, &mut stt);
        assert_eq!(heard_and_seen(&p.end_conversation(&mut stt)), ["cue:ended", "stopped"]);
        assert!(p.end_conversation(&mut stt).is_empty(), "a second stop does nothing");
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        assert!(p.is_waiting());
        assert_eq!(heard_and_seen(&p.reset()), ["cue:ended", "stopped"]);
        assert!(p.reset().is_empty());
    }

    #[test]
    fn the_mic_button_chimes_but_a_spoken_interruption_does_not() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Hi.", "", ""]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        // The orb pressed while Bhippi speaks: it stops and the chime plays.
        let out = p.send_now(&mut stt);
        assert_eq!(
            heard_and_seen(&out),
            ["stop-speaking", "barge-in", "cue:listening", "listening"]
        );
        // Pressing again sends what was said (nothing: listening goes on).
        assert!(cues(&p.send_now(&mut stt)).is_empty());
        // Starting while already listening: no second chime.
        assert!(cues(&p.start_conversation(None, &mut stt)).is_empty());
    }

    #[test]
    fn frames_heard_while_a_cue_plays_are_not_listened_to() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::live(vec![vec![Heard::last("ding")]; 20], Vec::new());
        p.start_conversation(None, &mut stt);
        // The chime is loud in the mic: muted frames reach no recogniser,
        // show no level and never count as speech.
        let mut out = Vec::new();
        for _ in 0..12 {
            out.extend(p.push_frame(&frame(0.4), Playback::NONE, true, &mut stt));
        }
        assert_eq!(stt.pushed, 0);
        assert!(!out.iter().any(|o| matches!(o, Output::Bubble(VoiceUpdate::Heard { .. }))));
        assert!(
            out.iter()
                .filter_map(|o| match o {
                    Output::Bubble(VoiceUpdate::Level(l)) => Some(*l),
                    _ => None,
                })
                .all(|l| l == 0.)
        );
        assert!(p.in_turn());
        // The idle clock still runs through them: a muted conversation
        // still times out.
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&[]);
        p.start_conversation(None, &mut stt);
        let mut out = Vec::new();
        for _ in 0..(DEFAULT_IDLE_CAP_MS / 20) {
            out.extend(p.push_frame(&frame(0.4), Playback::NONE, true, &mut stt));
        }
        assert_eq!(cues(&out), [Cue::Ended]);
        // A muted frame while thinking never interrupts the reply.
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["Hi."]);
        p.start_conversation(None, &mut stt);
        speak(&mut p, &mut stt, 300, 600, 1700);
        for _ in 0..50 {
            assert!(
                heard_and_seen(&p.push_frame(&frame(0.4), Playback::NONE, true, &mut stt))
                    .is_empty()
            );
        }
        assert!(p.is_waiting());
        // The wake listener ignores them too.
        let mut p = Pipeline::new(wake_config());
        let mut stt = Scripted::new(&["Chamunda"]);
        for _ in 0..60 {
            p.push_frame(&frame(0.4), Playback::NONE, true, &mut stt);
        }
        for _ in 0..60 {
            p.push(&frame(0.0005), &mut stt);
        }
        assert!(stt.calls.is_empty() && !p.is_listening());
    }

    #[test]
    fn a_custom_wake_word_opens_with_the_chime() {
        let mut p = Pipeline::new(wake_config());
        p.set_phrases("Jarvis", "Jarvis stop");
        let mut stt = Scripted::new(&["Jarvis, what's next?"]);
        let out = say(&mut p, &mut stt, 1200);
        assert_eq!(heard_and_seen(&out), ["wake", "cue:listening", "listening"]);
        let out = speak(&mut p, &mut stt, 1700, 0, 0);
        assert_eq!(sent(&out).as_deref(), Some("What's next?"));
        assert_eq!(cues(&out), [Cue::Done]);
        p.resume_listening(false, &mut stt);
        let mut stt = Scripted::new(&["Jarvis stop"]);
        let out = speak(&mut p, &mut stt, 300, 700, 2600);
        assert_eq!(heard_and_seen(&out), ["cue:ended", "stopped", "wake-end"]);
    }
}
