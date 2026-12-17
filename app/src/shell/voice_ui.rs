//! Voice in the shell: starting the voice service, its events (bubble
//! updates, wake word, dictation, the mic indicator), Settings › Voice, the
//! title bar's mic indicator and the pill's waveform.

use std::sync::PoisonError;

use bhippi_core::{KeyringSecrets, SecretStore};
use bhippi_ui::TextInput;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{SPACE_MD, SPACE_XS, TEXT_META};
use bhippi_voice::model::{Download, DownloadEvent, ModelState, model_path};
use bhippi_voice::service::ServiceConfig;
use bhippi_voice::settings::{
    AURA_VOICES, DEEPGRAM_SECRET, MAX_NO_SPEECH_S, MAX_SILENCE_MS, MAX_TURN_PAUSE_MS,
    MIN_NO_SPEECH_S, MIN_SILENCE_MS, MIN_TURN_PAUSE_MS, ReplyVoice,
};
use bhippi_voice::stt::WHISPER_BUILT;
use bhippi_voice::{Cue, Engine, VoiceEvent, VoiceService, VoiceSettings, WakeEvent};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, SharedString, Window, div, prelude::*, px,
};

use super::settings::{
    Section, button, icon_button, note, note_row, page, pick_button, section, setting_row, stepper,
    toggle,
};
use super::voice::{FakeVoice, ServiceVoice, VoiceUpdate};
use super::{Shell, glass};

/// The newest `n` levels, oldest first, padded with silence in front.
fn newest_levels(levels: &std::collections::VecDeque<f32>, n: usize) -> Vec<f32> {
    let kept = levels.len().min(n);
    let mut out = vec![0.; n - kept];
    out.extend(levels.iter().skip(levels.len() - kept));
    out
}

#[cfg(test)]
mod wave_tests {
    use super::newest_levels;

    #[test]
    fn short_and_long_histories_fill_the_bars() {
        let few: std::collections::VecDeque<f32> = [0.5, 0.7].into();
        assert_eq!(newest_levels(&few, 4), [0., 0., 0.5, 0.7]);
        let many: std::collections::VecDeque<f32> = (0..10).map(|i| i as f32).collect();
        assert_eq!(newest_levels(&many, 3), [7., 8., 9.]);
        assert_eq!(newest_levels(&Default::default(), 2), [0., 0.]);
    }
}

/// Level history kept for the waveform.
pub const WAVE_BARS: usize = 28;
/// Bars the pill shows (the newest of the history).
const PILL_BARS: usize = 16;

/// Voice state kept by the shell.
#[derive(Default)]
pub struct VoiceState {
    pub service: Option<VoiceService>,
    pub settings: VoiceSettings,
    /// The mic is open (wake word, dictation or the bubble).
    pub mic_live: bool,
    /// Typing into other apps is on.
    pub dictating: bool,
    /// A Deepgram key is saved in Credential Manager.
    pub deepgram_saved: bool,
    /// The default microphone's name, read while Settings › Voice shows.
    pub mic_name: Option<Option<String>>,
    /// Microphones and speakers by name, read while Settings › Voice shows
    /// (listing opens nothing).
    pub devices: Option<AudioDevices>,
    /// When they were read: a headset connected since then shows up.
    devices_read: Option<std::time::Instant>,
    pub key_input: Option<Entity<TextInput>>,
    /// The Deepgram key field shows what was typed (the eye button).
    pub key_revealed: bool,
    /// The local Whisper model (read when Settings › Voice first opens).
    pub model: Option<ModelState>,
    /// The model download the user started, while it runs.
    pub download: Option<Download>,
    /// The chat composer being dictated into.
    pub compose: Option<gpui::WeakEntity<bhippi_ui::ChatView>>,
    /// Settings › Voice › Wake word and Stop phrase, being typed or recorded.
    pub phrases: super::voice_phrases::PhraseUi,
}

/// The audio devices Settings › Voice offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioDevices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

impl Shell {
    /// Starts the voice thread (not in the smoke run). With everything off,
    /// as on a fresh install, it never opens the mic.
    pub fn start_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.load_voice_settings();
        let config = self.voice_config(settings);
        let service = VoiceService::start(config);
        let events = service.events();
        self.orchestrator.voice =
            Box::new(ServiceVoice::new(service.clone(), self.voice_engine_name()));
        self.voice.service = Some(service);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let handled = this.update_in(cx, |this, window, cx| {
                    this.on_voice_event(event, window, cx);
                    cx.notify();
                });
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn load_voice_settings(&mut self) -> VoiceSettings {
        let settings =
            VoiceSettings::load(&self.store.lock().unwrap_or_else(PoisonError::into_inner));
        self.voice.settings = settings.clone();
        settings
    }

    /// What the voice thread runs with: the settings, the Deepgram key (read
    /// from Credential Manager) and where the Whisper model is saved.
    fn voice_config(&mut self, settings: VoiceSettings) -> ServiceConfig {
        let key = KeyringSecrets.get(DEEPGRAM_SECRET).ok().flatten();
        self.voice.deepgram_saved = key.is_some();
        ServiceConfig { settings, deepgram_key: key, whisper_model: whisper_model_path() }
    }

    /// The engine in use right now (Automatic resolved), for the bubble.
    fn voice_engine_name(&self) -> &'static str {
        self.resolved_engine().engine.short_name()
    }

    /// Which engine runs for the saved choice, and why (no secret is read).
    fn resolved_engine(&self) -> bhippi_voice::stt::Resolved {
        let available = bhippi_voice::stt::Available {
            deepgram_key: self.voice.deepgram_saved,
            whisper_model: whisper_model_path().is_some_and(|p| p.is_file()),
            whisper_built: WHISPER_BUILT,
        };
        bhippi_voice::stt::resolve(self.voice.settings.engine, available)
    }

    /// Re-reads Settings › Voice and hands it to the voice thread.
    pub(super) fn apply_voice_settings(&mut self) {
        let settings = self.load_voice_settings();
        let Some(service) = self.voice.service.clone() else { return };
        let config = self.voice_config(settings);
        service.set_config(config);
        self.orchestrator.voice = Box::new(ServiceVoice::new(service, self.voice_engine_name()));
    }

    /// Starts the model download (only ever from the user's click).
    fn start_model_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dest) = whisper_model_path() else {
            self.error = Some("The data folder is not known; the model cannot be saved.".into());
            return;
        };
        let state = self.voice.model.get_or_insert_with(|| ModelState::detect(&dest));
        if !state.begin() {
            return;
        }
        let download = Download::start(dest);
        let events = download.events.clone();
        self.voice.download = Some(download);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let done = matches!(
                    event,
                    DownloadEvent::Installed | DownloadEvent::Failed(_) | DownloadEvent::Cancelled
                );
                let alive = this.update(cx, |this, cx| {
                    if let Some(state) = &mut this.voice.model {
                        state.apply(event);
                    }
                    if done {
                        this.voice.download = None;
                        // Automatic may pick local Whisper now.
                        this.apply_voice_settings();
                    }
                    cx.notify();
                });
                if alive.is_err() || done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn cancel_model_download(&mut self, cx: &mut Context<Self>) {
        if let Some(download) = &self.voice.download {
            download.cancel();
        }
        cx.notify();
    }

    fn remove_model(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = whisper_model_path() {
            match std::fs::remove_file(&path) {
                Ok(()) => self.voice.model = Some(ModelState::Missing),
                Err(err) => self.error = Some(format!("Could not remove the model: {err}").into()),
            }
        }
        self.apply_voice_settings();
        cx.notify();
    }

    fn on_voice_event(&mut self, event: VoiceEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            VoiceEvent::Bubble(update) => self.on_voice_update(update, cx),
            VoiceEvent::Compose(update) => self.on_compose_update(update, cx),
            VoiceEvent::Hotkey => self.on_dictation_hotkey(window, cx),
            VoiceEvent::MicLive(live) => {
                self.voice.mic_live = live;
                // The microphone is open: an earlier complaint about it is over.
                if live {
                    let stale = |m: &SharedString| m.to_lowercase().contains("microphone");
                    if self.error.as_ref().is_some_and(stale) {
                        self.error = None;
                    }
                    if self.orchestrator.notice.as_ref().is_some_and(stale) {
                        self.orchestrator.notice = None;
                    }
                }
            }
            VoiceEvent::Dictation(on) => self.voice.dictating = on,
            VoiceEvent::Wake(WakeEvent::Open) => {
                // The bubble comes up on top; the app window stays where it is.
                if !self.orchestrator.open {
                    self.open_orchestrator(cx);
                }
                self.orchestrator.listening = true;
            }
            VoiceEvent::Wake(WakeEvent::End) => {
                // The stop phrase also takes the PC back from the Orchestrator.

                self.stop_computer(bhippi_computer::stop::StopCause::StopPhrase, cx);
                if let Some(service) = &self.voice.service {
                    service.stop_speaking();
                }
                if self.orchestrator.listening {
                    self.orchestrator.voice.stop(false);
                }
                if self.orchestrator.open {
                    self.close_orchestrator(cx);
                }
            }
            VoiceEvent::Notice(text) => {
                if self.orchestrator.open {
                    self.orchestrator.notice = Some(text.into());
                } else {
                    self.error = Some(text.into());
                }
            }
        }
    }

    /// An update for the bubble, from the service or a [`super::voice::VoiceInput`]'s poll.
    pub(super) fn on_voice_update(&mut self, update: VoiceUpdate, cx: &mut Context<Self>) {
        // The reply to this turn is the first assistant message after the
        // ones there now.
        if matches!(update, VoiceUpdate::Final(_)) {
            self.orchestrator.talk.reply_after = self.assistant_count(cx);
        }
        let state = &mut self.orchestrator;
        state.talk.apply(&update);
        match update {
            VoiceUpdate::Listening => {
                state.listening = true;
                state.transcribing = false;
                state.notice = None;
                state.levels.clear();
            }
            VoiceUpdate::Level(level) => {
                state.levels.push_back(level);
                while state.levels.len() > WAVE_BARS {
                    state.levels.pop_front();
                }
            }
            VoiceUpdate::Transcribing => state.transcribing = true,
            VoiceUpdate::Partial(text) => {
                if let Some(view) = &state.view {
                    view.update(cx, |v, cx| v.input().update(cx, |i, cx| i.set_text(text, cx)));
                }
            }
            VoiceUpdate::Final(text) => {
                // The conversation goes on: the mic stays open for the
                // next turn (and for talking over the reply).
                state.transcribing = false;
                if let Some(view) = state.view.clone().filter(|_| state.open) {
                    view.update(cx, |v, cx| {
                        v.input().update(cx, |i, cx| {
                            i.set_text(text, cx);
                            i.submit(cx);
                        })
                    });
                }
            }
            VoiceUpdate::Stopped => {
                state.listening = false;
                state.transcribing = false;
            }
            VoiceUpdate::Notice(text) => state.notice = Some(text.into()),
            VoiceUpdate::Ended(why) => {
                state.listening = false;
                state.transcribing = false;
                state.notice = Some(why.into());
            }
            VoiceUpdate::Heard { .. }
            | VoiceUpdate::Thinking
            | VoiceUpdate::BargeIn
            | VoiceUpdate::Nudge(_)
            | VoiceUpdate::SpeakerLevel(_)
            | VoiceUpdate::Sentence(_) => {}
            VoiceUpdate::Unavailable(why) => {
                state.listening = false;
                state.transcribing = false;
                state.notice = Some(why.into());
            }
        }
        cx.notify();
    }

    /// The bubble's mic: start, or stop and send what was said.
    pub(super) fn press_mic(&mut self, cx: &mut Context<Self>) {
        if self.orchestrator.listening {
            self.orchestrator.voice.stop(true);
            // The fake voice has no service to say so.
            if self.voice.service.is_none() {
                self.on_voice_update(VoiceUpdate::Stopped, cx);
            }
        } else if let Some(update) = self.orchestrator.voice.start() {
            self.on_voice_update(update, cx);
        } else {
            // The service answers shortly; show listening right away.
            self.orchestrator.notice = None;
        }
        cx.notify();
    }

    /// The smoke run's listening bubble: a made-up level stream, no mic.
    pub fn demo_voice(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.voice = Box::new(FakeVoice::default());
        // Shows the title bar's indicator as it would look; no mic is open.
        self.voice.mic_live = true;
        self.press_mic(cx);
    }

    /// Scrolls the settings page down by `y` pixels (the smoke run's screenshots).
    pub fn scroll_settings_down(&mut self, y: f32) {
        self.settings.scroll.set_offset(gpui::point(px(0.), px(-y)));
    }

    pub fn scroll_settings_to_bottom(&mut self) {
        self.settings.scroll.scroll_to_bottom();
    }

    pub fn mic_live(&self) -> bool {
        self.voice.mic_live
    }

    pub fn voice_running(&self) -> bool {
        self.voice.service.is_some()
    }

    /// Reads the newest finished Orchestrator reply aloud once, when Speak
    /// replies is on and the run is not working.
    pub(super) fn speak_new_reply(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.orchestrator.view else { return };
        let latest = view.read(cx).transcript().items().iter().rev().find_map(|item| match item {
            bhippi_ui::transcript::TranscriptItem::Assistant(m) if m.done => {
                Some((m.message_id.clone(), m.text.clone()))
            }
            _ => None,
        });
        let Some((id, text)) = latest else { return };
        if self.orchestrator.spoken.as_deref() == Some(id.as_str()) {
            return;
        }
        // In a conversation the voice service speaks the reply as it streams.
        if self.orchestrator.talk.active() {
            self.orchestrator.spoken = Some(id);
            return;
        }
        let busy = self.orchestrator.chat_id.as_deref().is_some_and(|chat| {
            self.workspace.read(cx).hub().chat(chat).is_ok_and(|c| {
                matches!(
                    c.status,
                    bhippi_protocol::ChatStatus::Running | bhippi_protocol::ChatStatus::Queued
                )
            })
        });
        if busy {
            return;
        }
        self.orchestrator.spoken = Some(id.clone());
        if !self.voice.settings.speak_replies || self.voice.service.is_none() {
            return;
        }
        // Only the gist is read: the spoken line, a short reply, or a gist made first.
        match bhippi_protocol::spoken::spoken_plan(&text, true) {
            bhippi_protocol::spoken::SpokenPlan::Say(line) => {
                if let Some(service) = &self.voice.service
                    && !line.is_empty()
                {
                    service.speak(&line);
                }
            }
            bhippi_protocol::spoken::SpokenPlan::Gist => {
                self.make_gist(id, text, super::voice_talk::GistTo::Speak, cx);
            }
            bhippi_protocol::spoken::SpokenPlan::Wait => {}
        }
    }

    /// Marks every reply so far as already heard (a run just loaded).
    pub(super) fn mark_replies_heard(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.orchestrator.view else { return };
        self.orchestrator.spoken =
            view.read(cx).transcript().items().iter().rev().find_map(|item| match item {
                bhippi_ui::transcript::TranscriptItem::Assistant(m) => Some(m.message_id.clone()),
                _ => None,
            });
    }

    /// The title bar's mic indicator, while the mic is open or typing is on.
    pub(super) fn render_mic_indicator(
        &self,
        theme: &bhippi_ui::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (live, typing) = (self.voice.mic_live, self.voice.dictating);
        if !live && !typing {
            return None;
        }
        let label = if typing {
            "Typing · say \u{201c}stop typing\u{201d}".to_string()
        } else if self.orchestrator.listening {
            "Listening".to_string()
        } else if self.voice.settings.wake {
            format!("Mic on · \u{201c}{}\u{201d}", self.voice.settings.wake_word)
        } else {
            "Mic on".to_string()
        };
        let color = if typing { theme.accent } else { theme.danger };
        let hover = theme.bg_active;
        Some(
            div()
                .id("title-mic")
                .occlude()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(26.))
                .px_2()
                .rounded_full()
                .bg(theme.bg_hover)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(div().size(px(7.)).rounded_full().bg(color))
                .child(icon(Icon::Mic).size(px(13.)).text_color(theme.text_muted))
                .child(div().text_size(px(12.)).text_color(theme.text).child(label))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_settings(super::settings::Section::Voice, cx)
                }))
                .into_any_element(),
        )
    }

    /// The pill's live level: bars, newest on the right. Each bar eases
    /// towards its level frame by frame, so the wave moves smoothly.
    pub(super) fn render_waveform(&mut self, color: gpui::Rgba) -> impl IntoElement {
        let targets = newest_levels(&self.orchestrator.levels, PILL_BARS);
        let wave = &mut self.orchestrator.wave;
        wave.resize(PILL_BARS, 0.);
        for (shown, level) in wave.iter_mut().zip(targets) {
            *shown += (level - *shown) * 0.35;
        }
        let dim = self.orchestrator.transcribing;
        let mut bars = div().flex().items_center().gap(px(2.)).h(px(20.));
        for level in wave.iter() {
            let height = 3. + level.clamp(0., 1.) * 15.;
            bars = bars.child(div().w(px(2.5)).h(px(height)).rounded_full().bg(if dim {
                gpui::Rgba { a: color.a * 0.35, ..color }
            } else {
                color
            }));
        }
        bars
    }

    /// Settings › Voice.
    pub(super) fn render_voice_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.voice.settings.clone();
        let stale = match self.voice.devices_read {
            Some(read) => read.elapsed() > std::time::Duration::from_secs(2),
            None => self.voice.mic_name.is_none(),
        };
        if stale && self.voice.service.is_some() {
            // Reads the device list only; nothing is opened.
            self.voice.devices_read = Some(std::time::Instant::now());
            self.voice.mic_name = Some(bhippi_voice::capture::default_device_name());
            self.voice.devices = Some(AudioDevices {
                inputs: bhippi_voice::capture::input_devices(),
                outputs: bhippi_voice::capture::output_devices(),
            });
        }
        let save = |change: fn(&mut VoiceSettings)| {
            move |this: &mut Shell,
                  _: &gpui::ClickEvent,
                  _: &mut Window,
                  cx: &mut Context<Shell>| {
                let store = this.store.clone();
                let store = store.lock().unwrap_or_else(PoisonError::into_inner);
                let mut settings = VoiceSettings::load(&store);
                change(&mut settings);
                let saved = settings.save(&store);
                drop(store);
                if let Err(err) = saved {
                    this.error = Some(format!("Could not save: {err}").into());
                }
                this.apply_voice_settings();
                cx.notify();
            }
        };

        let choices = div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(420.));
        let engines = Engine::ALL.into_iter().fold(choices, |row, engine| {
            row.child(
                pick_button(
                    SharedString::from(format!("voice-engine-{}", engine.id())),
                    engine.label(),
                    s.engine == engine,
                )
                .on_click(cx.listener(match engine {
                    Engine::Automatic => save(|s| s.engine = Engine::Automatic),
                    Engine::Deepgram => save(|s| s.engine = Engine::Deepgram),
                    Engine::Whisper => save(|s| s.engine = Engine::Whisper),
                    Engine::Windows => save(|s| s.engine = Engine::Windows),
                })),
            )
        });

        let resolved = self.resolved_engine();
        let engine_status = if s.engine == Engine::Automatic {
            format!("Automatic is using {} right now. {}", resolved.engine.label(), resolved.reason)
        } else {
            format!("Always uses {}.", resolved.engine.label())
        };
        let model_control = self.render_model_control(cx);
        let [wake_row, stop_row] = self.render_phrase_rows(window, cx);
        let mut phrase_rows = [Some(wake_row), Some(stop_row)];

        let silence = s.silence_ms;
        let sensitivity = s.wake_sensitivity;
        let slider =
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(button("wake-less", "−").on_click(cx.listener(save(|s| {
                    s.wake_sensitivity = ((s.wake_sensitivity - 0.1) * 10.).round() / 10.;
                    s.wake_sensitivity = s.wake_sensitivity.clamp(0., 1.);
                }))))
                .child(div().w(px(120.)).h(px(6.)).rounded_full().bg(glass::edge()).child(
                    div().h_full().w(px(120. * sensitivity)).rounded_full().bg(glass::accent()),
                ))
                .child(button("wake-more", "+").on_click(cx.listener(save(|s| {
                    s.wake_sensitivity = ((s.wake_sensitivity + 0.1) * 10.).round() / 10.;
                    s.wake_sensitivity = s.wake_sensitivity.clamp(0., 1.);
                }))))
                .child(div().w(px(64.)).text_size(px(TEXT_META)).text_color(glass::muted()).child(
                    match sensitivity {
                        v if v < 0.34 => "Strict",
                        v if v < 0.67 => "Balanced",
                        _ => "Loose",
                    },
                ));

        let mic = match (&s.mic, self.voice.mic_name.clone().flatten()) {
            (Some(chosen), _) => format!("Uses the microphone {chosen}."),
            (None, Some(name)) => format!("Uses the Windows default microphone: {name}."),
            (None, None) if self.voice.service.is_none() && self.voice.devices.is_none() => {
                "Voice is not running in this session.".to_string()
            }
            (None, None) => match self.voice.devices.as_ref().and_then(|d| d.inputs.first()) {
                // Only a sleeping headset: it is connected on the first use.
                Some(headset) => format!("Connects {headset} when you start talking."),
                None => "No microphone found.".to_string(),
            },
        };
        let reply_choices = ReplyVoice::ALL.into_iter().fold(
            div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(420.)),
            |row, voice| {
                row.child(
                    pick_button(
                        SharedString::from(format!("voice-reply-{}", voice.id())),
                        voice.label(),
                        s.reply_voice == voice,
                    )
                    .on_click(cx.listener(match voice {
                        ReplyVoice::Automatic => save(|s| s.reply_voice = ReplyVoice::Automatic),
                        ReplyVoice::Deepgram => save(|s| s.reply_voice = ReplyVoice::Deepgram),
                        ReplyVoice::Windows => save(|s| s.reply_voice = ReplyVoice::Windows),
                    })),
                )
            },
        );
        let reply_status = if s.reply_voice.uses_deepgram(self.voice.deepgram_saved) {
            format!("Replies use Deepgram ({}).", bhippi_voice::settings::aura_label(&s.aura_voice))
        } else if s.reply_voice == ReplyVoice::Deepgram {
            "No Deepgram key is saved, so the Windows voice reads.".to_string()
        } else {
            "Replies use the Windows voice.".to_string()
        };
        let mut aura_choices =
            div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(420.));
        for (id, label) in AURA_VOICES {
            let name = label.split(" \u{b7} ").next().unwrap_or(label);
            aura_choices = aura_choices.child(
                pick_button(
                    SharedString::from(format!("voice-aura-{id}")),
                    name,
                    s.aura_voice == *id,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_aura_voice(id);
                    cx.notify();
                })),
            );
        }
        let aura_choices = aura_choices.child(
            icon_button("voice-aura-preview", Icon::ChevronRight, "Preview").on_click(cx.listener(
                |this, _, _, cx| {
                    match &this.voice.service {
                        Some(service) if this.voice.deepgram_saved => {
                            service.preview_voice(&this.voice.settings.aura_voice)
                        }
                        Some(_) => {
                            this.error = Some(
                                "Save a Deepgram key (Settings › Secrets) to hear its voices."
                                    .into(),
                            )
                        }
                        None => this.error = Some("Voice is not running in this session.".into()),
                    }
                    cx.notify();
                },
            )),
        );
        let mic_choices = self.device_choices(true, s.mic.as_deref(), cx);
        let speaker_choices = self.device_choices(false, s.speaker.as_deref(), cx);
        let deepgram_saved = self.voice.deepgram_saved;

        page(Section::Voice, None)
            .child(section(
                "Devices",
                [
                    note_row(format!(
                        "Everything here is off until you turn it on. Audio stays in memory and \
                         is dropped once it is turned into text (with Deepgram it is sent to \
                         Deepgram for that). {mic} Windows shows its own mic icon in the taskbar \
                         whenever the mic is open."
                    )),
                    setting_row(
                        "Microphone",
                        "What the Orchestrator's mic, the wake word and dictation listen to. A \
                         device that is unplugged falls back to the Windows default.",
                        mic_choices,
                    ),
                    setting_row(
                        "Speaker",
                        "Where spoken replies play. Bhippi plays them on the chosen device itself \
                         (Windows' own speech playback can only use the default output).",
                        speaker_choices,
                    ),
                ],
            ))
            .child(section(
                "Talking to the Orchestrator",
                [
                    setting_row(
                        "Voice input",
                        "The Orchestrator's mic starts a conversation: what you say is sent \
                         when you pause, the reply is read, and Bhippi listens again. The chat composer's mic (Ctrl+M) writes what you say into \
                         the message as you speak.",
                        toggle("voice-input", s.input)
                            .on_click(cx.listener(save(|s| s.input = !s.input))),
                    ),
                    setting_row(
                        "Listen when the Orchestrator opens",
                        "Double-tap Ctrl and start talking; no need to press the mic.",
                        toggle("voice-listen-on-open", s.listen_on_open)
                            .on_click(cx.listener(save(|s| s.listen_on_open = !s.listen_on_open))),
                    ),
                    setting_row(
                        "Speak replies",
                        "Reads the gist of each Orchestrator reply aloud: its short spoken line \
                         (one or two sentences); the full reply stays in the chat. Talking over \
                         it (or pressing the orb) stops it and Bhippi listens; its own voice \
                         coming back from the speakers is ignored.",
                        toggle("voice-speak", s.speak_replies)
                            .on_click(cx.listener(save(|s| s.speak_replies = !s.speak_replies))),
                    ),
                    setting_row(
                        "Voice",
                        format!(
                            "Automatic uses Deepgram's Aura voice when a Deepgram key is saved, \
                             else the Windows voice. If Deepgram cannot be reached, the Windows \
                             voice reads instead and Bhippi says so once. {reply_status}"
                        ),
                        reply_choices,
                    ),
                    setting_row(
                        "Aura voice",
                        "Deepgram's voice for replies. Preview reads a short sentence with it.",
                        aura_choices,
                    ),
                    setting_row(
                        "End my turn after a pause of",
                        "In a conversation, how long you stay quiet before what you said is \
                         sent. Bhippi waits about a second longer when your words sound \
                         unfinished (\u{201c}and\u{2026}\u{201d}, \u{201c}um\u{201d}), and \
                         never cuts you off mid-sentence.",
                        stepper(
                            "turn-pause",
                            format!("{:.1} s", s.turn_pause_ms as f32 / 1000.),
                            56.,
                            cx.listener(save(|s| {
                                s.turn_pause_ms =
                                    s.turn_pause_ms.saturating_sub(100).max(MIN_TURN_PAUSE_MS)
                            })),
                            cx.listener(save(|s| {
                                s.turn_pause_ms = (s.turn_pause_ms + 100).min(MAX_TURN_PAUSE_MS)
                            })),
                        ),
                    ),
                    setting_row(
                        "Stop listening after",
                        format!(
                            "A conversation ends when nobody speaks for this long (Bhippi says \
                             so). Say \u{201c}{}\u{201d} or press the mic to start again.",
                            s.wake_word
                        ),
                        stepper(
                            "no-speech",
                            format!("{} s", s.no_speech_s),
                            56.,
                            cx.listener(save(|s| {
                                s.no_speech_s = s.no_speech_s.saturating_sub(1).max(MIN_NO_SPEECH_S)
                            })),
                            cx.listener(save(|s| {
                                s.no_speech_s = (s.no_speech_s + 1).min(MAX_NO_SPEECH_S)
                            })),
                        ),
                    ),
                    setting_row(
                        "Chime in",
                        "Bhippi may gently say \u{201c}Take your time\u{201d} after asking you \
                         something, or \u{201c}Want me to go ahead?\u{201d} after a long turn. \
                         At most once a turn.",
                        toggle("voice-chime-in", s.chime_in)
                            .on_click(cx.listener(save(|s| s.chime_in = !s.chime_in))),
                    ),
                    setting_row(
                        "Dictation pause",
                        "How long you stay quiet before dictated words are typed (the \
                         composer's mic keeps listening until you stop it).",
                        stepper(
                            "silence",
                            format!("{:.1} s", silence as f32 / 1000.),
                            56.,
                            cx.listener(save(|s| {
                                s.silence_ms = s.silence_ms.saturating_sub(100).max(MIN_SILENCE_MS)
                            })),
                            cx.listener(save(|s| {
                                s.silence_ms = (s.silence_ms + 100).min(MAX_SILENCE_MS)
                            })),
                        ),
                    ),
                ],
            ))
            .child(self.render_sound_section(cx))
            .child(self.render_personality_section(cx))
            .child(section(
                "Speech recognition",
                [
                    setting_row(
                        "Speech recognition",
                        format!(
                            "Automatic picks Deepgram if a key is saved, else local Whisper if its \
                             model is downloaded, else Windows. Deepgram: most accurate, sends \
                             audio to Deepgram. Local Whisper: good, runs on this PC. Windows: \
                             built in, less accurate. {engine_status}"
                        ),
                        engines,
                    ),
                    setting_row(
                        "Local Whisper voice model",
                        "ggml-base.en, about 148 MB, from huggingface.co/ggerganov/whisper.cpp. \
                         Downloaded only when you click, saved in Bhippi's data folder, and \
                         checked against its SHA-256 before it is used.",
                        model_control,
                    ),
                    setting_row(
                        "Deepgram API key",
                        "Kept with the other keys under Secrets.",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_MD))
                            .child(note(if deepgram_saved { "Saved" } else { "Not set" }))
                            .child(
                                icon_button("voice-open-secrets", Icon::Key, "Secrets").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.select_section(Section::Secrets, cx)
                                    }),
                                ),
                            ),
                    ),
                ],
            ))
            .child(section(
                "Wake word",
                [
                    setting_row(
                        "Listen for the wake word",
                        format!(
                            "Say \u{201c}{}\u{201d} to open the Orchestrator and start a \
                             conversation; \u{201c}{}\u{201d} ends it (also mid-reply, and \
                             \u{201c}{} end\u{201d} still works). Keeps the mic open; what you say \
                             is dropped unless it is the wake word.",
                            s.wake_word, s.stop_phrase, s.wake_word
                        ),
                        toggle("voice-wake", s.wake)
                            .on_click(cx.listener(save(|s| s.wake = !s.wake))),
                    ),
                    phrase_rows[0].take().unwrap_or_else(|| div().into_any_element()),
                    phrase_rows[1].take().unwrap_or_else(|| div().into_any_element()),
                    setting_row(
                        "Sensitivity",
                        "Looser wakes on rougher matches (more false wakes); stricter misses more.",
                        slider,
                    ),
                ],
            ))
            .child(section(
                "Dictation",
                [
                    setting_row(
                        "\u{201c}Start typing\u{201d}",
                        "Say \u{201c}start typing\u{201d} and your speech is typed into the app in \
                         front; \u{201c}stop typing\u{201d} ends it. Keeps the mic open.",
                        toggle("voice-dictation", s.dictation)
                            .on_click(cx.listener(save(|s| s.dictation = !s.dictation))),
                    ),
                    setting_row(
                        "Shortcut Ctrl+Shift+Space",
                        "Starts and stops typing from any app.",
                        toggle("voice-shortcut", s.dictation_shortcut).on_click(
                            cx.listener(save(|s| s.dictation_shortcut = !s.dictation_shortcut)),
                        ),
                    ),
                ],
            ))
            .into_any_element()
    }

    /// Settings › Voice › Sound effects: the cues when the mic starts and
    /// stops listening and when a conversation ends, their volume, and a
    /// preview of each.
    fn render_sound_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.voice.settings;
        let (on, volume) = (s.sound_effects, s.sound_volume);
        let change = |f: fn(&mut VoiceSettings)| {
            move |this: &mut Shell,
                  _: &gpui::ClickEvent,
                  _: &mut Window,
                  cx: &mut Context<Shell>| {
                this.change_voice_settings(f);
                cx.notify();
            }
        };
        let slider =
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(button("sound-quieter", "−").on_click(cx.listener(change(|s| {
                    s.sound_volume = (((s.sound_volume - 0.1) * 10.).round() / 10.).clamp(0., 1.)
                }))))
                .child(
                    div().w(px(120.)).h(px(6.)).rounded_full().bg(glass::edge()).child(
                        div().h_full().w(px(120. * volume)).rounded_full().bg(glass::accent()),
                    ),
                )
                .child(button("sound-louder", "+").on_click(cx.listener(change(|s| {
                    s.sound_volume = (((s.sound_volume + 0.1) * 10.).round() / 10.).clamp(0., 1.)
                }))))
                .child(
                    div()
                        .w(px(40.))
                        .text_size(px(TEXT_META))
                        .text_color(glass::muted())
                        .child(format!("{}%", (volume * 100.).round() as u32)),
                );
        let previews = Cue::ALL.into_iter().fold(
            div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(420.)),
            |row, cue| {
                row.child(
                    icon_button(
                        SharedString::from(format!("sound-preview-{}", cue.id())),
                        Icon::ChevronRight,
                        cue.label(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match &this.voice.service {
                            Some(service) => service.preview_cue(cue),
                            None => {
                                this.error = Some("Voice is not running in this session.".into())
                            }
                        }
                        cx.notify();
                    })),
                )
            },
        );
        section(
            "Sound effects",
            [
                setting_row(
                    "Sound effects",
                    "A soft rising chime when Bhippi starts listening to you (after the wake \
                     word, the mic, and each time a conversation listens again), a falling tone \
                     when your turn is over, and a slower one when the conversation ends. They \
                     play on the speaker above, never over Bhippi's voice, and the mic ignores \
                     them. The chat composer's mic uses the first two.",
                    toggle("voice-sound-effects", on)
                        .on_click(cx.listener(change(|s| s.sound_effects = !s.sound_effects))),
                ),
                setting_row(
                    "Volume",
                    "How loud the sounds are (60% sits a little under Bhippi's voice).",
                    slider,
                ),
                setting_row("Preview", "Plays each sound once at this volume.", previews),
            ],
        )
        .into_any_element()
    }

    /// Changes Settings › Voice, saves it and hands it to the voice thread.
    fn change_voice_settings(&mut self, change: fn(&mut VoiceSettings)) {
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = VoiceSettings::load(&store);
        change(&mut settings);
        let saved = settings.save(&store);
        drop(store);
        if let Err(err) = saved {
            self.error = Some(format!("Could not save: {err}").into());
        }
        self.apply_voice_settings();
    }

    /// Settings › Secrets › Deepgram API key.
    pub(super) fn render_deepgram_key_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let saved = self.voice.deepgram_saved;
        let control = match &self.voice.key_input {
            Some(input) => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(super::settings_extra::secret_field(
                    input.clone(),
                    300.,
                    self.voice.key_revealed,
                    "voice-key-reveal",
                    cx.listener(|this, _, _, cx| {
                        this.voice.key_revealed = !this.voice.key_revealed;
                        let masked = !this.voice.key_revealed;
                        if let Some(input) = &this.voice.key_input {
                            input.update(cx, |i, cx| i.set_masked(masked, cx));
                        }
                        cx.notify();
                    }),
                ))
                .child(button("voice-key-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.voice.key_input = None;
                        cx.notify();
                    },
                )))
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(note(if saved { "Saved in Windows Credential Manager" } else { "Not set" }))
                .child(
                    button("voice-key-set", if saved { "Replace…" } else { "Add key…" }).on_click(
                        cx.listener(|this, _, window, cx| this.edit_deepgram_key(window, cx)),
                    ),
                )
                .when(saved, |row| {
                    row.child(button("voice-key-remove", "Remove").on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Err(err) = KeyringSecrets.delete(DEEPGRAM_SECRET) {
                                this.error =
                                    Some(format!("Could not remove the key: {err}").into());
                            }
                            this.voice.deepgram_saved = false;
                            this.apply_voice_settings();
                            cx.notify();
                        },
                    )))
                })
                .into_any_element(),
        };
        setting_row(
            "Deepgram API key",
            "For Voice › Speech recognition. Audio is sent to Deepgram only while you talk \
             and Deepgram is the engine in use.",
            control,
        )
    }

    /// The model's state and its buttons: download (with progress), cancel, remove.
    fn render_model_control(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !WHISPER_BUILT {
            return div()
                .text_color(glass::muted())
                .child("Not included in this build.")
                .into_any_element();
        }
        let Some(path) = whisper_model_path() else {
            return div()
                .text_color(glass::muted())
                .child("Voice is not running in this session.")
                .into_any_element();
        };
        let state = self.voice.model.get_or_insert_with(|| ModelState::detect(&path)).clone();
        let label = div().text_size(px(12.)).text_color(glass::muted()).child(state.describe());
        let column = div().flex().flex_col().items_end().gap_1().max_w(px(320.));
        let buttons = div().flex().items_center().gap_2();
        match &state {
            ModelState::Missing | ModelState::Failed(_) => column
                .child(buttons.child(
                    button("voice-model-download", "Download voice model").on_click(
                        cx.listener(|this, _, window, cx| this.start_model_download(window, cx)),
                    ),
                ))
                .child(label),
            ModelState::Downloading { .. } | ModelState::Verifying => {
                let fraction = state.fraction().unwrap_or(0.);
                let bar = div().w(px(160.)).h(px(6.)).rounded_full().bg(glass::edge()).child(
                    div().h_full().w(px(160. * fraction)).rounded_full().bg(glass::accent()),
                );
                let downloading = matches!(state, ModelState::Downloading { .. });
                column
                    .child(buttons.child(bar).when(downloading, |b| {
                        b.child(
                            button("voice-model-cancel", "Cancel").on_click(
                                cx.listener(|this, _, _, cx| this.cancel_model_download(cx)),
                            ),
                        )
                    }))
                    .child(label)
            }
            ModelState::Installed => column.child(
                buttons.child(label).child(
                    button("voice-model-remove", "Remove")
                        .on_click(cx.listener(|this, _, _, cx| this.remove_model(cx))),
                ),
            ),
        }
        .into_any_element()
    }

    /// Made-up model states for the smoke run's screenshots (nothing is downloaded).
    pub fn demo_voice_model(&mut self, state: ModelState) {
        self.voice.model = Some(state);
    }

    /// "System default" and every device, as buttons; the saved one is lit.
    /// A saved device that is not plugged in shows too, marked.
    fn device_choices(
        &self,
        input: bool,
        chosen: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(devices) = &self.voice.devices else {
            return div()
                .text_color(glass::muted())
                .child("Voice is not running in this session.")
                .into_any_element();
        };
        let names = if input { &devices.inputs } else { &devices.outputs };
        let kind = if input { "mic" } else { "speaker" };
        let mut row = div().flex().flex_wrap().justify_end().gap_1().max_w(px(420.)).child(
            pick_button(
                SharedString::from(format!("voice-{kind}-default")),
                "Automatic (Windows default)",
                chosen.is_none(),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_voice_device(input, None);
                cx.notify();
            })),
        );
        let mut shown: Vec<String> = names.clone();
        if let Some(saved) = chosen
            && bhippi_voice::capture::pick_device(names, Some(saved)).is_none()
        {
            shown.push(saved.to_string());
        }
        for (ix, name) in shown.iter().enumerate() {
            let missing = ix >= names.len();
            let selected = chosen.is_some_and(|c| c.eq_ignore_ascii_case(name));
            let label = if missing { format!("{name} (not connected)") } else { name.clone() };
            let pick = name.clone();
            row = row.child(
                pick_button(SharedString::from(format!("voice-{kind}-{ix}")), label, selected)
                    .when(missing, |b| b.opacity(0.6))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_voice_device(input, Some(pick.clone()));
                        cx.notify();
                    })),
            );
        }
        if names.is_empty() {
            row = row.child(div().text_color(glass::muted()).child(if input {
                "No microphone found."
            } else {
                "No speaker found."
            }));
        }
        row.into_any_element()
    }

    /// Saves the microphone (`input`) or speaker; `None` is the Windows default.
    fn set_voice_device(&mut self, input: bool, name: Option<String>) {
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = VoiceSettings::load(&store);
        if input {
            settings.mic = name;
        } else {
            settings.speaker = name;
        }
        let saved = settings.save(&store);
        drop(store);
        if let Err(err) = saved {
            self.error = Some(format!("Could not save: {err}").into());
        }
        self.apply_voice_settings();
    }

    /// Saves the Aura voice for spoken replies.
    fn set_aura_voice(&mut self, id: &str) {
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = VoiceSettings::load(&store);
        settings.aura_voice = id.to_string();
        let saved = settings.save(&store);
        drop(store);
        if let Err(err) = saved {
            self.error = Some(format!("Could not save: {err}").into());
        }
        self.apply_voice_settings();
    }

    /// Made-up devices for the smoke run's screenshot (nothing is listed or opened).
    pub fn demo_voice_devices(&mut self) {
        self.voice.devices = Some(AudioDevices {
            inputs: vec!["Microphone (Realtek(R) Audio)".into(), "Headset (USB Audio)".into()],
            outputs: vec![
                "Speakers (Realtek(R) Audio)".into(),
                "Headset (USB Audio)".into(),
                "Monitor (NVIDIA High Definition Audio)".into(),
            ],
        });
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = VoiceSettings::load(&store);
        settings.mic = Some("Headset (USB Audio)".into());
        settings.speaker = Some("Bluetooth Speaker".into());
        let _ = settings.save(&store);
        drop(store);
        self.load_voice_settings();
    }

    fn edit_deepgram_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Paste your Deepgram API key, then Enter", cx);
            input.set_max_lines(1, cx);
            input.set_masked(true, cx);
            input
        });
        self.voice.key_revealed = false;
        cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if let bhippi_ui::TextInputEvent::Submit(key) = event {
                let key = key.trim().to_string();
                if !key.is_empty()
                    && let Err(err) = KeyringSecrets.set(DEEPGRAM_SECRET, &key)
                {
                    this.error = Some(format!("Could not save the key: {err}").into());
                }
                this.voice.key_input = None;
                this.apply_voice_settings();
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.voice.key_input = Some(input);
        cx.notify();
    }
}

/// `<data>/models/ggml-base.en.bin`, once the data folder is known.
pub(super) fn whisper_model_path() -> Option<std::path::PathBuf> {
    crate::diagnostics::data_dir().map(|dir| model_path(&dir))
}
