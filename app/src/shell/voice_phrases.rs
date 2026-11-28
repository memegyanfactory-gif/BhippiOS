//! Settings › Voice › Wake word and Stop phrase: typed (saved on Enter or
//! when the field loses focus) or spoken once with Record (the voice
//! service's one-shot compose mode on the chosen speech engine, at most
//! [`RECORD_FOR`]), then "Heard: …" with Use / Try again. Reset puts back
//! "Chamunda" / "Chamunda stop". The words are checked with
//! `bhippi_voice::wake::validate_phrases` before they are saved.

use std::sync::PoisonError;
use std::time::Duration;

use bhippi_ui::TextInput;
use bhippi_ui::theme::{SPACE_MD, SPACE_XS};
use bhippi_voice::VoiceUpdate;
use bhippi_voice::settings::VoiceSettings;
use bhippi_voice::wake::{STOP_PHRASE, WAKE_WORD, default_stop_for, tidy_phrase, validate_phrases};
use gpui::{
    AnyElement, Context, Entity, Focusable as _, SharedString, Window, div, prelude::*, px,
};

use super::Shell;
use super::settings::{button, input_box, note, setting_row};

/// The longest a spoken phrase is listened for.
const RECORD_FOR: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhraseKind {
    Wake,
    Stop,
}

impl PhraseKind {
    fn id(self) -> &'static str {
        match self {
            Self::Wake => "wake",
            Self::Stop => "stop",
        }
    }
}

/// What the two rows are doing.
#[derive(Default)]
pub struct PhraseUi {
    pub wake: Option<Entity<TextInput>>,
    pub stop: Option<Entity<TextInput>>,
    /// Listening for one of them now.
    pub recording: Option<PhraseKind>,
    /// Words heard so far while recording.
    pub live: String,
    /// What was heard, waiting for Use or Try again.
    pub heard: Option<(PhraseKind, String)>,
    /// The last save (or why it was refused, or why recording failed).
    pub result: Option<(PhraseKind, Result<String, String>)>,
}

/// The wake word and stop phrase with one of them changed. A new wake word
/// takes its default stop phrase along when the stop phrase was still the
/// old wake word's default.
pub fn with_phrase(
    wake: &str,
    stop: &str,
    kind: PhraseKind,
    text: &str,
) -> Result<(String, String), String> {
    match kind {
        PhraseKind::Wake => {
            let stop = if tidy_phrase(stop) == tidy_phrase(&default_stop_for(wake)) {
                default_stop_for(&tidy_phrase(text))
            } else {
                stop.to_string()
            };
            validate_phrases(text, &stop)
        }
        PhraseKind::Stop => validate_phrases(wake, text),
    }
}

impl Shell {
    fn phrase_input(&self, kind: PhraseKind) -> Option<&Entity<TextInput>> {
        match kind {
            PhraseKind::Wake => self.voice.phrases.wake.as_ref(),
            PhraseKind::Stop => self.voice.phrases.stop.as_ref(),
        }
    }

    /// The field for one phrase, made once with the saved words.
    fn ensure_phrase_input(
        &mut self,
        kind: PhraseKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(input) = self.phrase_input(kind) {
            return input.clone();
        }
        let saved = match kind {
            PhraseKind::Wake => self.voice.settings.wake_word.clone(),
            PhraseKind::Stop => self.voice.settings.stop_phrase.clone(),
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_max_lines(1, cx);
            input.set_text(saved, cx);
            input
        });
        cx.subscribe(&input, move |this, _, event, cx| {
            if let bhippi_ui::TextInputEvent::Submit(text) = event {
                let text = text.clone();
                this.save_phrase(kind, &text, cx);
            }
        })
        .detach();
        let handle = input.read(cx).focus_handle(cx);
        let field = input.downgrade();
        cx.on_blur(&handle, window, move |this, _, cx| {
            let Some(text) = field.upgrade().map(|f| f.read(cx).text().to_string()) else {
                return;
            };
            this.save_phrase(kind, &text, cx);
        })
        .detach();
        match kind {
            PhraseKind::Wake => self.voice.phrases.wake = Some(input.clone()),
            PhraseKind::Stop => self.voice.phrases.stop = Some(input.clone()),
        }
        input
    }

    /// Saves one phrase (nothing when it did not change).
    fn save_phrase(&mut self, kind: PhraseKind, text: &str, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = VoiceSettings::load(&store);
        let current = match kind {
            PhraseKind::Wake => &settings.wake_word,
            PhraseKind::Stop => &settings.stop_phrase,
        };
        if tidy_phrase(text) == *current {
            return;
        }
        let checked = with_phrase(&settings.wake_word, &settings.stop_phrase, kind, text);
        let result = match checked {
            Ok((wake, stop)) => {
                settings.wake_word = wake;
                settings.stop_phrase = stop;
                match settings.save(&store) {
                    Ok(()) => Ok("Saved.".to_string()),
                    Err(err) => Err(format!("Could not save: {err}")),
                }
            }
            Err(why) => Err(why),
        };
        drop(store);
        if result.is_ok() {
            self.apply_voice_settings();
            self.refresh_phrase_inputs(cx);
        }
        self.voice.phrases.result = Some((kind, result));
        cx.notify();
    }

    /// The fields show the saved words again.
    fn refresh_phrase_inputs(&mut self, cx: &mut Context<Self>) {
        let (wake, stop) =
            (self.voice.settings.wake_word.clone(), self.voice.settings.stop_phrase.clone());
        if let Some(input) = &self.voice.phrases.wake {
            input.update(cx, |i, cx| i.set_text(wake, cx));
        }
        if let Some(input) = &self.voice.phrases.stop {
            input.update(cx, |i, cx| i.set_text(stop, cx));
        }
    }

    /// Reset: "Chamunda" and "Chamunda stop" again.
    fn reset_phrases(&mut self, kind: PhraseKind, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = VoiceSettings::load(&store);
        settings.wake_word = WAKE_WORD.into();
        settings.stop_phrase = STOP_PHRASE.into();
        let saved = settings.save(&store);
        drop(store);
        self.apply_voice_settings();
        self.refresh_phrase_inputs(cx);
        self.voice.phrases.heard = None;
        self.voice.phrases.result = Some((
            kind,
            saved.map(|()| "Back to Chamunda / Chamunda stop.".into()).map_err(|e| e.to_string()),
        ));
        cx.notify();
    }

    /// Record: listens once on the chosen speech engine.
    fn record_phrase(&mut self, kind: PhraseKind, cx: &mut Context<Self>) {
        let p = &mut self.voice.phrases;
        p.heard = None;
        p.live.clear();
        let why = super::voice_compose::unavailable(
            self.voice.service.is_some(),
            self.voice.settings.input,
        );
        if let Some(why) = why {
            let hint =
                if self.voice.service.is_some() { " Turn on Voice input above." } else { "" };
            p.result = Some((kind, Err(format!("{why}{hint}"))));
            cx.notify();
            return;
        }
        // A composer being dictated into stops first.
        if self.voice.compose.take().is_some()
            && let Some(service) = &self.voice.service
        {
            service.stop_compose(true);
        }
        p.recording = Some(kind);
        p.result = None;
        if let Some(service) = &self.voice.service {
            service.start_compose();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RECORD_FOR).await;
            this.update(cx, |this, cx| {
                if this.voice.phrases.recording == Some(kind)
                    && let Some(service) = &this.voice.service
                {
                    // Whatever was heard so far is final.
                    service.stop_compose(false);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// A compose update while a phrase is recorded.
    pub(super) fn on_phrase_heard(&mut self, update: VoiceUpdate, cx: &mut Context<Self>) {
        let p = &mut self.voice.phrases;
        let Some(kind) = p.recording else { return };
        match update {
            VoiceUpdate::Partial(words) => p.live = words,
            VoiceUpdate::Heard { text, interim } => p.live = format!("{text} {interim}"),
            VoiceUpdate::Final(words) => {
                let words = tidy_phrase(&words);
                if !words.is_empty() {
                    p.heard = Some((kind, words));
                }
            }
            VoiceUpdate::Stopped => {
                p.recording = None;
                if p.heard.is_none() {
                    p.result = Some((kind, Err("Heard nothing. Try again.".into())));
                }
            }
            VoiceUpdate::Unavailable(why) | VoiceUpdate::Notice(why) => {
                p.recording = None;
                p.result = Some((kind, Err(why)));
            }
            _ => {}
        }
        cx.notify();
    }

    /// One phrase's row: the field, Record, Reset, and what happened.
    fn phrase_row(
        &mut self,
        kind: PhraseKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.ensure_phrase_input(kind, window, cx);
        let p = &self.voice.phrases;
        let id = kind.id();
        let recording = p.recording == Some(kind);
        let mut status: Option<AnyElement> = None;
        if recording {
            let live = p.live.trim();
            status = Some(
                note(if live.is_empty() {
                    "Listening\u{2026} say it once.".to_string()
                } else {
                    format!("Listening\u{2026} {live}")
                })
                .into_any_element(),
            );
        } else if let Some((_, heard)) = p.heard.as_ref().filter(|(k, _)| *k == kind) {
            let heard = heard.clone();
            status = Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .child(note(format!("Heard: \u{201c}{heard}\u{201d}")))
                    .child(button(SharedString::from(format!("phrase-use-{id}")), "Use").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.voice.phrases.heard = None;
                            this.save_phrase(kind, &heard, cx);
                        }),
                    ))
                    .child(
                        button(SharedString::from(format!("phrase-again-{id}")), "Try again")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.record_phrase(kind, cx)),
                            ),
                    )
                    .into_any_element(),
            );
        } else if let Some((_, result)) = p.result.as_ref().filter(|(k, _)| *k == kind) {
            let text = match result {
                Ok(done) => done.clone(),
                Err(why) => why.clone(),
            };
            status = Some(note(text).into_any_element());
        }
        let control = div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(SPACE_XS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(input_box(input, 180.))
                    .child(
                        button(
                            SharedString::from(format!("phrase-record-{id}")),
                            if recording { "Listening\u{2026}" } else { "Record" },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.voice.phrases.recording.is_none() {
                                this.record_phrase(kind, cx);
                            }
                        })),
                    )
                    .child(
                        button(SharedString::from(format!("phrase-reset-{id}")), "Reset").on_click(
                            cx.listener(move |this, _, _, cx| this.reset_phrases(kind, cx)),
                        ),
                    ),
            )
            .children(status);
        match kind {
            PhraseKind::Wake => setting_row(
                "Wake word",
                "One to four words that open the Orchestrator and start a conversation. Type \
                 them (Enter saves) or press Record and say them once. Unusual words work best.",
                control,
            ),
            PhraseKind::Stop => setting_row(
                "Stop phrase",
                "Ends a conversation, also while Bhippi is speaking. Must differ from the wake \
                 word.",
                control,
            ),
        }
    }

    /// The Wake word and Stop phrase rows of Settings › Voice.
    pub(super) fn render_phrase_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        [
            self.phrase_row(PhraseKind::Wake, window, cx),
            self.phrase_row(PhraseKind::Stop, window, cx),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_wake_word_brings_its_own_stop_phrase_unless_one_was_chosen() {
        assert_eq!(
            with_phrase("Chamunda", "Chamunda stop", PhraseKind::Wake, "Jarvis"),
            Ok(("Jarvis".into(), "Jarvis stop".into()))
        );
        assert_eq!(
            with_phrase("Chamunda", "Goodbye Bhippi", PhraseKind::Wake, "hey, Bhippi!"),
            Ok(("hey Bhippi".into(), "Goodbye Bhippi".into()))
        );
        assert_eq!(
            with_phrase("Jarvis", "Jarvis stop", PhraseKind::Stop, "Jarvis that's all"),
            Ok(("Jarvis".into(), "Jarvis that's all".into()))
        );
        assert!(with_phrase("Jarvis", "Jarvis stop", PhraseKind::Stop, "jarvis").is_err());
        assert!(with_phrase("Jarvis", "Jarvis stop", PhraseKind::Wake, "").is_err());
    }
}
