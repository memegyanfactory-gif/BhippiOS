//! The voice modes as one state machine over 16 kHz frames. No threads, no
//! devices: the service feeds it mic frames and an engine; tests feed it
//! synthetic frames and a scripted engine.
//!
//! - **Utterance** (the Orchestrator's mic): levels go to the pill; the
//!   first segment with words becomes the message. Nothing heard for a few
//!   seconds stops it.
//! - **Typing** (dictation): each segment's words are typed; "stop typing"
//!   ends it.
//! - **Always-on** (wake word and/or voice dictation): each segment is
//!   checked for "Chamunda", "Chamunda end" or "start typing" and otherwise
//!   dropped.
//! - **Compose** (dictating into Bhippi's own chat composer): levels for the
//!   composer's waveform, live words (from a streaming engine, else a
//!   "Listening…" placeholder while a segment is spoken), each finished
//!   stretch as final text. It stops when the user pauses for the
//!   configured silence, stops it, or says nothing for a while.

use crate::dictation::{Dictation, DictationAction};
use crate::stt::{Heard, SpeechToText};
use crate::vad::{Vad, VadConfig, VadEvent, level_from_rms, rms};
use crate::wake::{WAKE_WORD, WakeEvent, WakeMatcher};
use crate::{FRAME, SAMPLE_RATE, VoiceUpdate};

/// An utterance with no speech for this long stops.
pub const UTTERANCE_TIMEOUT_MS: u32 = 8_000;
/// Shown in the composer while a segment is spoken to an engine that has
/// no live words (Whisper, Windows).
pub const LISTENING_PLACEHOLDER: &str = "Listening\u{2026}";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineConfig {
    pub wake: bool,
    pub wake_sensitivity: f32,
    /// "start typing" by voice.
    pub dictation_voice: bool,
    /// End-of-speech delay.
    pub silence_ms: u32,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self { wake: false, wake_sensitivity: 0.5, dictation_voice: false, silence_ms: 800 }
    }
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
    /// Something failed outside an utterance (shown as a notice).
    Error(String),
}

#[derive(Debug, Clone, Copy, Default)]
struct Utterance {
    frames: usize,
    heard: bool,
}

/// Dictation into the composer.
#[derive(Debug, Clone, Copy, Default)]
struct Compose {
    frames: usize,
    heard: bool,
    /// The engine sends live words.
    streaming: bool,
}

pub struct Pipeline {
    config: PipelineConfig,
    vad: Vad,
    matcher: WakeMatcher,
    dictation: Dictation,
    utterance: Option<Utterance>,
    compose: Option<Compose>,
}

impl Pipeline {
    pub fn new(config: PipelineConfig) -> Self {
        let vad = Vad::new(VadConfig { hangover_ms: config.silence_ms, ..VadConfig::default() });
        Self {
            config,
            vad,
            matcher: WakeMatcher::new(WAKE_WORD, config.wake_sensitivity),
            dictation: Dictation::default(),
            utterance: None,
            compose: None,
        }
    }

    pub fn config(&self) -> PipelineConfig {
        self.config
    }

    pub fn set_config(&mut self, config: PipelineConfig) {
        self.config = config;
        self.vad.set_hangover_ms(config.silence_ms);
        self.matcher = WakeMatcher::new(WAKE_WORD, config.wake_sensitivity);
    }

    /// The mic must be open.
    pub fn needs_mic(&self) -> bool {
        self.utterance.is_some()
            || self.compose.is_some()
            || self.dictation.is_typing()
            || self.config.wake
            || self.config.dictation_voice
    }

    pub fn is_listening(&self) -> bool {
        self.utterance.is_some()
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
        if self.compose.is_none() {
            self.vad.reset();
            let streaming = stt.stream_start().unwrap_or(false);
            self.compose = Some(Compose { streaming, ..Compose::default() });
        }
        vec![Output::Compose(VoiceUpdate::Listening)]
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
            return vec![Output::Compose(VoiceUpdate::Stopped)];
        }
        let segment = self.vad.flush();
        self.vad.reset();
        self.finish_compose(segment.as_deref(), stt)
    }

    /// The mic closed or failed: everything in progress ends.
    pub fn reset(&mut self) -> Vec<Output> {
        self.vad.reset();
        let mut out = Vec::new();
        if self.utterance.take().is_some() {
            out.push(Output::Bubble(VoiceUpdate::Stopped));
        }
        if self.compose.take().is_some() {
            out.push(Output::Compose(VoiceUpdate::Stopped));
        }
        if self.dictation.stop().is_some() {
            out.push(Output::Dictation(false));
        }
        out
    }

    /// Starts listening for one Orchestrator message (no-op when already listening).
    pub fn start_utterance(&mut self) -> Vec<Output> {
        if self.utterance.is_none() {
            self.vad.reset();
            self.utterance = Some(Utterance::default());
        }
        vec![Output::Bubble(VoiceUpdate::Listening)]
    }

    /// Stops listening; with `send`, what was said so far becomes the message.
    pub fn stop_utterance(&mut self, send: bool, stt: &mut dyn SpeechToText) -> Vec<Output> {
        if self.utterance.is_none() {
            return Vec::new();
        }
        let segment = if send { self.vad.flush() } else { None };
        self.vad.reset();
        match segment {
            Some(segment) => {
                let mut out = vec![Output::Bubble(VoiceUpdate::Transcribing)];
                out.extend(self.finish_utterance(&segment, stt, true));
                out
            }
            None => {
                self.utterance = None;
                vec![Output::Bubble(VoiceUpdate::Stopped)]
            }
        }
    }

    /// Dictation on/off (the shortcut).
    pub fn toggle_dictation(&mut self) -> Vec<Output> {
        self.vad.reset();
        match self.dictation.toggle() {
            Some(DictationAction::Start) => vec![Output::Dictation(true)],
            Some(DictationAction::Stop) => vec![Output::Dictation(false)],
            _ => Vec::new(),
        }
    }

    /// Feeds one frame of 16 kHz mono audio.
    pub fn push(&mut self, frame: &[f32], stt: &mut dyn SpeechToText) -> Vec<Output> {
        let mut out = Vec::new();
        if self.utterance.is_some() {
            out.push(Output::Bubble(VoiceUpdate::Level(level_from_rms(rms(frame)))));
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
                if let Some(u) = &mut self.utterance {
                    u.heard = true;
                }
                if let Some(c) = &mut self.compose {
                    c.heard = true;
                    if !c.streaming {
                        out.push(Output::Compose(VoiceUpdate::Partial(
                            LISTENING_PLACEHOLDER.into(),
                        )));
                    }
                }
            }
            Some(VadEvent::SpeechEnd(segment)) => out.extend(self.segment(&segment, stt)),
            Some(VadEvent::Discarded) | None => {}
        }
        let timeout = (UTTERANCE_TIMEOUT_MS as usize * SAMPLE_RATE as usize / 1000) / FRAME;
        let in_speech = self.vad.in_speech();
        if let Some(u) = &mut self.utterance {
            u.frames += 1;
            if !u.heard && !in_speech && u.frames >= timeout {
                self.utterance = None;
                out.push(Output::Bubble(VoiceUpdate::Notice("Didn't hear anything.".into())));
                out.push(Output::Bubble(VoiceUpdate::Stopped));
            }
        }
        if let Some(c) = &mut self.compose {
            c.frames += 1;
            if !c.heard && !in_speech && c.frames >= timeout {
                if c.streaming {
                    stt.stream_cancel();
                }
                self.compose = None;
                out.push(Output::Compose(VoiceUpdate::Notice("Didn't hear anything.".into())));
                out.push(Output::Compose(VoiceUpdate::Stopped));
            }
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
        if self.utterance.is_some() {
            let mut out = vec![Output::Bubble(VoiceUpdate::Transcribing)];
            out.extend(self.finish_utterance(segment, stt, false));
            return out;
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
            phrases.extend(WakeMatcher::phrases());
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
                    let mut out = vec![Output::Wake(WakeEvent::Open)];
                    out.extend(self.start_utterance());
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

    fn finish_utterance(
        &mut self,
        segment: &[f32],
        stt: &mut dyn SpeechToText,
        stopping: bool,
    ) -> Vec<Output> {
        match stt.transcribe(segment, &[]) {
            Ok(text) if self.config.wake && self.matcher.detect(&text) == Some(WakeEvent::End) => {
                self.utterance = None;
                vec![Output::Wake(WakeEvent::End), Output::Bubble(VoiceUpdate::Stopped)]
            }
            Ok(text) if text.trim().is_empty() => {
                if stopping {
                    self.utterance = None;
                    vec![Output::Bubble(VoiceUpdate::Stopped)]
                } else {
                    // Noise, not words: keep listening, with a fresh timeout.
                    self.utterance = Some(Utterance::default());
                    vec![Output::Bubble(VoiceUpdate::Listening)]
                }
            }
            Ok(text) => {
                self.utterance = None;
                vec![Output::Bubble(VoiceUpdate::Final(text.trim().to_string()))]
            }
            Err(err) => {
                self.utterance = None;
                vec![
                    Output::Bubble(VoiceUpdate::Notice(err.to_string())),
                    Output::Bubble(VoiceUpdate::Stopped),
                ]
            }
        }
    }

    /// A pause ended a stretch of speech while dictating into the composer:
    /// its words are final and dictation stops, unless it was only noise
    /// (no words yet), which keeps listening with a fresh timeout.
    fn compose_segment(&mut self, segment: &[f32], stt: &mut dyn SpeechToText) -> Vec<Output> {
        let Some(compose) = self.compose else { return Vec::new() };
        if compose.streaming {
            return self.finish_compose(None, stt);
        }
        let mut out = vec![Output::Compose(VoiceUpdate::Transcribing)];
        match stt.transcribe(segment, &[]) {
            Ok(text) if text.trim().is_empty() => {
                // Clears the placeholder; listening goes on.
                out.push(Output::Compose(VoiceUpdate::Partial(String::new())));
                self.compose = Some(Compose { streaming: false, ..Compose::default() });
            }
            Ok(text) => {
                out.push(Output::Compose(VoiceUpdate::Final(text.trim().to_string())));
                self.compose = None;
                out.push(Output::Compose(VoiceUpdate::Stopped));
            }
            Err(err) => {
                out.push(Output::Compose(VoiceUpdate::Notice(err.to_string())));
                self.compose = None;
                out.push(Output::Compose(VoiceUpdate::Stopped));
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
    use crate::stt::Scripted;

    fn frame(amplitude: f32) -> Vec<f32> {
        (0..FRAME).map(|i| amplitude * (i as f32 * 0.3).sin()).collect()
    }

    /// Half a second of quiet, `ms` of "speech", then a second of quiet.
    fn say(p: &mut Pipeline, stt: &mut Scripted, ms: usize) -> Vec<Output> {
        let mut out = Vec::new();
        let frames = |n: usize, a: f32| vec![frame(a); n];
        for f in
            frames(25, 0.0005).into_iter().chain(frames(ms / 20, 0.3)).chain(frames(50, 0.0005))
        {
            out.extend(p.push(&f, stt));
        }
        out
    }

    fn without_levels(out: Vec<Output>) -> Vec<Output> {
        out.into_iter()
            .filter(|o| !matches!(o, Output::Bubble(VoiceUpdate::Level(_)) | Output::SpeechStarted))
            .collect()
    }

    fn wake_config() -> PipelineConfig {
        PipelineConfig { wake: true, ..PipelineConfig::default() }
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
    fn the_wake_word_opens_and_the_next_words_are_sent() {
        let mut p = Pipeline::new(wake_config());
        assert!(p.needs_mic());
        let mut stt = Scripted::new(&["Chamunda", "Make a new project called Atlas."]);
        let out = without_levels(say(&mut p, &mut stt, 600));
        assert_eq!(
            out,
            vec![Output::Wake(WakeEvent::Open), Output::Bubble(VoiceUpdate::Listening)]
        );
        assert!(p.is_listening());
        assert!(stt.calls[0].contains(&"Chamunda".to_string()));

        let out = say(&mut p, &mut stt, 1200);
        assert!(out.iter().any(|o| matches!(o, Output::Bubble(VoiceUpdate::Level(_)))));
        assert_eq!(
            without_levels(out),
            vec![
                Output::Bubble(VoiceUpdate::Transcribing),
                Output::Bubble(VoiceUpdate::Final("Make a new project called Atlas.".into())),
            ]
        );
        assert!(!p.is_listening());
        // The utterance was transcribed freely, without the wake phrases.
        assert!(stt.calls[1].is_empty());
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
    fn chamunda_end_stops_listening() {
        let mut p = Pipeline::new(wake_config());
        p.start_utterance();
        let mut stt = Scripted::new(&["Chamunda end"]);
        let out = without_levels(say(&mut p, &mut stt, 700));
        assert_eq!(
            out,
            vec![
                Output::Bubble(VoiceUpdate::Transcribing),
                Output::Wake(WakeEvent::End),
                Output::Bubble(VoiceUpdate::Stopped),
            ]
        );
        // While idle it is an End too (closes the bubble).
        let mut stt = Scripted::new(&["Chamunda end"]);
        assert_eq!(without_levels(say(&mut p, &mut stt, 700)), vec![Output::Wake(WakeEvent::End)]);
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
        assert_eq!(p.toggle_dictation(), vec![Output::Dictation(true)]);
        assert!(p.needs_mic());
        let mut stt = Scripted::new(&["hello"]);
        assert_eq!(without_levels(say(&mut p, &mut stt, 500)), vec![Output::Type("hello".into())]);
        assert_eq!(p.toggle_dictation(), vec![Output::Dictation(false)]);
        assert!(!p.needs_mic());
    }

    #[test]
    fn silence_times_out_an_utterance() {
        let mut p = Pipeline::new(PipelineConfig::default());
        p.start_utterance();
        let mut stt = Scripted::new(&[]);
        let quiet = frame(0.0005);
        let mut out = Vec::new();
        for _ in 0..(UTTERANCE_TIMEOUT_MS / 20) {
            out.extend(p.push(&quiet, &mut stt));
        }
        assert_eq!(out.last(), Some(&Output::Bubble(VoiceUpdate::Stopped)));
        assert!(!p.is_listening());
    }

    #[test]
    fn stopping_mid_sentence_sends_what_was_said() {
        let mut p = Pipeline::new(PipelineConfig::default());
        p.start_utterance();
        let mut stt = Scripted::new(&["open the browser"]);
        for _ in 0..25 {
            p.push(&frame(0.0005), &mut stt);
        }
        for _ in 0..30 {
            p.push(&frame(0.3), &mut stt);
        }
        assert_eq!(
            p.stop_utterance(true, &mut stt),
            vec![
                Output::Bubble(VoiceUpdate::Transcribing),
                Output::Bubble(VoiceUpdate::Final("open the browser".into())),
            ]
        );
        // Cancelling sends nothing.
        p.start_utterance();
        assert_eq!(p.stop_utterance(false, &mut stt), vec![Output::Bubble(VoiceUpdate::Stopped)]);
    }

    #[test]
    fn noise_without_words_keeps_listening() {
        let mut p = Pipeline::new(PipelineConfig::default());
        p.start_utterance();
        let mut stt = Scripted::new(&["", "yes"]);
        let out = without_levels(say(&mut p, &mut stt, 400));
        assert_eq!(out.last(), Some(&Output::Bubble(VoiceUpdate::Listening)));
        assert!(p.is_listening());
        let out = without_levels(say(&mut p, &mut stt, 400));
        assert_eq!(out.last(), Some(&Output::Bubble(VoiceUpdate::Final("yes".into()))));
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
    fn composer_dictation_shows_a_placeholder_then_stops_at_the_pause() {
        let mut p = Pipeline::new(PipelineConfig::default());
        let mut stt = Scripted::new(&["And once a person speaks"]);
        assert_eq!(compose(p.start_compose(&mut stt)), vec![VoiceUpdate::Listening]);
        assert!(p.needs_mic() && p.is_composing());
        let out = say(&mut p, &mut stt, 800);
        assert!(out.iter().any(|o| matches!(o, Output::Compose(VoiceUpdate::Level(_)))));
        assert_eq!(
            compose(out),
            vec![
                VoiceUpdate::Partial(LISTENING_PLACEHOLDER.into()),
                VoiceUpdate::Transcribing,
                VoiceUpdate::Final("And once a person speaks".into()),
                VoiceUpdate::Stopped,
            ]
        );
        // Stopped means the mic may close.
        assert!(!p.is_composing() && !p.needs_mic());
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
        assert_eq!(compose(p.stop_compose(true, &mut stt)), vec![VoiceUpdate::Stopped]);
        assert!(!stt.streaming && !p.needs_mic());
        assert!(p.stop_compose(true, &mut stt).is_empty(), "already stopped");

        // Silence: a notice, then it stops.
        let mut stt = Scripted::new(&[]);
        p.start_compose(&mut stt);
        let mut out = Vec::new();
        for _ in 0..(UTTERANCE_TIMEOUT_MS / 20) {
            out.extend(p.push(&frame(0.0005), &mut stt));
        }
        assert_eq!(
            compose(out),
            vec![VoiceUpdate::Notice("Didn't hear anything.".into()), VoiceUpdate::Stopped]
        );
        assert!(!p.needs_mic());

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
}
