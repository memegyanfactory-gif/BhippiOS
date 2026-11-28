//! Dictating into a chat composer: the composer's mic (or Ctrl+M, or the
//! global dictation shortcut while Bhippi's composer has the focus) opens
//! the voice service's compose mode, and its updates go to that composer:
//! the lit mic, the waveform and the words as they are spoken.

use std::time::{Duration, Instant};

use bhippi_ui::ChatView;
use bhippi_ui::dictation::DictationUpdate;
use bhippi_voice::VoiceUpdate;
use gpui::{Context, Entity, Window};

use super::Shell;
use super::voice::FakeVoice;

/// Why the composer cannot be dictated into, if it cannot.
pub fn unavailable(service_running: bool, input_on: bool) -> Option<&'static str> {
    if !service_running {
        Some("Voice is not running in this session.")
    } else if !input_on {
        Some("Voice input is off.")
    } else {
        None
    }
}

/// The voice service's compose update, as the composer takes it.
pub fn for_composer(update: VoiceUpdate) -> DictationUpdate {
    match update {
        VoiceUpdate::Listening => DictationUpdate::Listening,
        VoiceUpdate::Level(level) => DictationUpdate::Level(level),
        VoiceUpdate::Transcribing => DictationUpdate::Transcribing,
        VoiceUpdate::Partial(words) => DictationUpdate::Interim(words),
        VoiceUpdate::Final(words) => DictationUpdate::Final(words),
        VoiceUpdate::Stopped => DictationUpdate::Stopped,
        VoiceUpdate::Notice(text) => DictationUpdate::Notice(text),
        VoiceUpdate::Unavailable(why) => DictationUpdate::Unavailable(why),
        // Conversation updates never reach a composer; mapped for completeness.
        VoiceUpdate::Heard { text, interim } => {
            DictationUpdate::Interim(format!("{text} {interim}").trim().to_string())
        }
        VoiceUpdate::Ended(why) => DictationUpdate::Notice(why),
        VoiceUpdate::SpeakerLevel(_) => DictationUpdate::Level(0.),
        VoiceUpdate::Thinking
        | VoiceUpdate::BargeIn
        | VoiceUpdate::Nudge(_)
        | VoiceUpdate::Sentence(_) => DictationUpdate::Transcribing,
    }
}

impl Shell {
    /// A composer's mic: dictate into it, or tell it why not.
    pub(super) fn dictate_into(&mut self, view: Entity<ChatView>, cx: &mut Context<Self>) {
        // Another composer being dictated into stops first.
        if let Some(old) = self.voice.compose.take().and_then(|w| w.upgrade())
            && old != view
        {
            if let Some(service) = &self.voice.service {
                service.stop_compose(true);
            }
            old.update(cx, |v, cx| v.dictation_update(DictationUpdate::Stopped, cx));
        }
        if let Some(why) = unavailable(self.voice.service.is_some(), self.voice.settings.input) {
            view.update(cx, |v, cx| {
                v.dictation_update(DictationUpdate::Unavailable(why.into()), cx)
            });
            return;
        }
        self.voice.compose = Some(view.downgrade());
        // Lit at once; the service's own Listening follows.
        view.update(cx, |v, cx| v.dictation_update(DictationUpdate::Listening, cx));
        if let Some(service) = &self.voice.service {
            service.start_compose();
        }
    }

    /// Dictation was stopped in the composer (Enter, Esc, the mic).
    pub(super) fn stop_dictating(&mut self, cancel: bool) {
        if let Some(service) = &self.voice.service {
            service.stop_compose(cancel);
        }
        if cancel {
            self.voice.compose = None;
        }
    }

    /// A compose update from the voice service, for its composer.
    pub(super) fn on_compose_update(&mut self, update: VoiceUpdate, cx: &mut Context<Self>) {
        // Settings › Voice is recording a wake word or stop phrase.
        if self.voice.compose.is_none() && self.voice.phrases.recording.is_some() {
            self.on_phrase_heard(update, cx);
            return;
        }
        let ends = matches!(update, VoiceUpdate::Stopped | VoiceUpdate::Unavailable(_));
        let Some(view) = self.voice.compose.as_ref().and_then(|w| w.upgrade()) else {
            return;
        };
        if ends {
            self.voice.compose = None;
        }
        view.update(cx, |v, cx| v.dictation_update(for_composer(update), cx));
    }

    /// The dictation shortcut while Bhippi is in front: stops dictating into
    /// a composer, starts dictating into the focused one, or else types as
    /// it does in other apps.
    pub(super) fn on_dictation_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .voice
            .compose
            .as_ref()
            .and_then(|w| w.upgrade())
            .or_else(|| self.workspace.read(cx).focused_composer(window, cx));
        match target {
            Some(view) => view.update(cx, |v, cx| v.toggle_dictation(cx)),
            None => {
                if let Some(service) = &self.voice.service {
                    service.toggle_dictation();
                }
            }
        }
    }

    /// The smoke run's dictating composer: a made-up level stream and words
    /// appearing, no mic.
    pub fn demo_composer_dictating(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.workspace.read(cx).focused_view() else { return };
        view.update(cx, |v, cx| {
            v.input().update(cx, |i, cx| i.clear(cx));
            v.dictation_update(DictationUpdate::Listening, cx);
            v.dictation_update(DictationUpdate::Final("And once a person speaks,".into()), cx);
            v.dictation_update(DictationUpdate::Interim("it should show at least".into()), cx);
        });
        let started = Instant::now();
        let view = view.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(20)).await;
                let level = FakeVoice::level_at(started.elapsed().as_secs_f32());
                let alive =
                    view.update(cx, |v, cx| v.dictation_update(DictationUpdate::Level(level), cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_says_why_the_mic_cannot_dictate() {
        assert_eq!(unavailable(true, true), None);
        assert_eq!(unavailable(true, false), Some("Voice input is off."));
        assert!(unavailable(false, true).unwrap().contains("not running"));
    }

    /// One short Aura request with the key saved in Credential Manager
    /// (never printed). Run by hand only.
    #[test]
    #[ignore = "calls Deepgram with the saved key"]
    fn the_deepgram_voice_answers() {
        use bhippi_core::{KeyringSecrets, SecretStore};
        let key = KeyringSecrets.get(bhippi_voice::settings::DEEPGRAM_SECRET).ok().flatten();
        let Some(key) = key else {
            eprintln!("no Deepgram key is saved");
            return;
        };
        let wav = bhippi_voice::deepgram::speak(&key, "thalia", "Hi, I'm Bhippi.")
            .unwrap_or_else(|e| panic!("Aura: {e}"));
        let decoded = bhippi_voice::wav::decode(&wav).expect("a WAV");
        eprintln!("Aura answered: {} samples at {} Hz", decoded.samples.len(), decoded.rate);
        assert!(decoded.samples.len() > decoded.rate as usize / 4);
    }

    #[test]
    fn service_updates_map_onto_the_composer() {
        assert_eq!(
            for_composer(VoiceUpdate::Partial("hi".into())),
            DictationUpdate::Interim("hi".into())
        );
        assert_eq!(
            for_composer(VoiceUpdate::Final("hi.".into())),
            DictationUpdate::Final("hi.".into())
        );
        assert_eq!(for_composer(VoiceUpdate::Level(0.5)), DictationUpdate::Level(0.5));
        assert_eq!(for_composer(VoiceUpdate::Stopped), DictationUpdate::Stopped);
    }
}
