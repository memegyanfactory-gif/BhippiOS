//! A spoken conversation with the Orchestrator, as the bubble shows it: an
//! orb that listens (follows your voice), thinks (three dots circling) and
//! speaks (follows Bhippi's voice), with live captions of what you are
//! saying and of the sentence being read. The voice service does the
//! listening, endpointing and speaking (see `bhippi_voice::conversation`);
//! this keeps the state it reports and streams each reply back to it so it
//! can be spoken sentence by sentence.
//!
//! Only a reply's gist is spoken: its `<say>` line, a short plain reply as
//! it is, or a gist the Orchestrator's own agent makes of a long one (see
//! `bhippi_protocol::spoken`). The full reply stays in the chat.

use std::time::{Duration, Instant};

use bhippi_protocol::spoken::{self, SpokenPlan};

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::Theme;
use bhippi_ui::transcript::TranscriptItem;
use gpui::{AnyElement, Context, FontWeight, Rgba, SharedString, div, prelude::*, px, rgba};

use super::Shell;
use super::bubble::shape;
use super::orchestrator::PANEL_WIDTH;
use super::voice::VoiceUpdate;

/// The voice card's height (the panel above it gives up this much).
pub const VOICE_CARD_HEIGHT: f32 = 84.;
const CARD_BG: u32 = 0x161618ff;
const ORB: f32 = 52.;

/// Where the conversation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TalkPhase {
    /// No conversation.
    #[default]
    Off,
    /// Your turn: Bhippi listens.
    Listening,
    /// Your words were sent; the Orchestrator is working on its reply.
    Thinking,
    /// Bhippi is reading its reply.
    Speaking,
}

/// The conversation as the bubble shows it.
#[derive(Debug, Clone, Default)]
pub struct Talk {
    pub phase: TalkPhase,
    /// Your words, settled so far (or the turn just sent).
    pub heard: String,
    /// Your words still being recognised.
    pub interim: String,
    /// What Bhippi is saying now (a reply sentence or a chime-in).
    pub said: Option<String>,
    /// Bhippi's voice level, 0–1, eased for the orb.
    pub speaker_level: f32,
    /// Your voice level, 0–1, eased for the orb.
    pub mic_level: f32,
    /// Assistant messages in the run before the turn was sent: the reply
    /// is the first one after them.
    pub reply_after: usize,
    /// What was last handed to the voice service: message id, length, done.
    pub streamed: Option<(String, usize, bool)>,
    /// The reply whose spoken line was handed over (or is being made).
    pub voiced: Option<String>,
    /// When the orb started moving (its animations run from here).
    pub since: Option<Instant>,
    /// When the conversation ended (the card says so briefly, as the
    /// "ended" sound plays).
    pub ended: Option<Instant>,
}

/// How long the card says the conversation ended.
pub const ENDED_SHOWN: Duration = Duration::from_millis(1_600);

impl Talk {
    pub fn active(&self) -> bool {
        self.phase != TalkPhase::Off
    }

    /// The conversation ended a moment ago (the card shows it ended).
    pub fn just_ended(&self) -> bool {
        !self.active() && self.ended.is_some_and(|t| t.elapsed() < ENDED_SHOWN)
    }

    /// The voice card is on screen (a conversation, or one just ended).
    pub fn card_visible(&self) -> bool {
        self.active() || self.just_ended()
    }

    /// Applies one update from the voice service. True when the turn's
    /// words (`Final`) should be sent.
    pub fn apply(&mut self, update: &VoiceUpdate) -> bool {
        match update {
            VoiceUpdate::Listening => {
                if !self.active() {
                    self.since = Some(Instant::now());
                }
                self.phase = TalkPhase::Listening;
                self.ended = None;
                self.heard.clear();
                self.interim.clear();
                self.said = None;
                self.speaker_level = 0.;
            }
            VoiceUpdate::Heard { text, interim } => {
                self.heard = text.clone();
                self.interim = interim.clone();
            }
            VoiceUpdate::Final(text) => {
                self.heard = text.clone();
                self.interim.clear();
                self.phase = TalkPhase::Thinking;
                self.streamed = None;
                self.voiced = None;
                return true;
            }
            VoiceUpdate::Thinking => self.phase = TalkPhase::Thinking,
            VoiceUpdate::BargeIn => {
                self.phase = TalkPhase::Listening;
                self.said = None;
                self.speaker_level = 0.;
            }
            VoiceUpdate::Nudge(text) => self.said = Some(text.clone()),
            VoiceUpdate::Sentence(Some(text)) => {
                if self.phase != TalkPhase::Listening {
                    self.phase = TalkPhase::Speaking;
                }
                self.said = Some(text.clone());
            }
            VoiceUpdate::Sentence(None) => self.speaker_level = 0.,
            VoiceUpdate::SpeakerLevel(level) => {
                self.speaker_level += (level.clamp(0., 1.) - self.speaker_level) * 0.5;
            }
            VoiceUpdate::Level(level) => {
                self.mic_level += (level.clamp(0., 1.) - self.mic_level) * 0.4;
            }
            VoiceUpdate::Stopped | VoiceUpdate::Unavailable(_) | VoiceUpdate::Ended(_) => {
                let ended = if self.active() { Some(Instant::now()) } else { self.ended };
                *self = Self { ended, ..Self::default() };
            }
            VoiceUpdate::Transcribing | VoiceUpdate::Partial(_) | VoiceUpdate::Notice(_) => {}
        }
        false
    }

    /// The reply to stream to the voice service now, if it changed: the
    /// first assistant message after `reply_after` (id, text, done).
    pub fn reply_update<'a>(
        &mut self,
        mut replies: impl Iterator<Item = (&'a str, &'a str, bool)>,
    ) -> Option<(String, String, bool)> {
        if !matches!(self.phase, TalkPhase::Thinking | TalkPhase::Speaking) {
            return None;
        }
        let (id, text, done) = replies.nth(self.reply_after)?;
        let now = (id.to_string(), text.len(), done);
        if self.streamed.as_ref() == Some(&now) {
            return None;
        }
        self.streamed = Some(now);
        Some((id.to_string(), text.to_string(), done))
    }

    /// What to hand the voice service for this state of the reply: its
    /// spoken line once it is known, or that a gist must be made first.
    /// Each reply is voiced once; `None` while more of it is needed.
    pub fn voice_line(&mut self, id: &str, text: &str, done: bool) -> Option<SpokenPlan> {
        if self.voiced.as_deref() == Some(id) {
            return None;
        }
        match spoken::spoken_plan(text, done) {
            SpokenPlan::Wait => None,
            plan => {
                self.voiced = Some(id.to_string());
                Some(plan)
            }
        }
    }

    /// The caption line: what Bhippi says while it speaks, else your words.
    pub fn caption(&self) -> (String, String, bool) {
        match (&self.said, self.phase) {
            (Some(said), TalkPhase::Speaking) => (said.clone(), String::new(), true),
            (Some(said), _) if self.heard.is_empty() && self.interim.is_empty() => {
                (said.clone(), String::new(), true)
            }
            _ => (self.heard.clone(), self.interim.clone(), false),
        }
    }

    /// The line under the caption.
    pub fn status(&self) -> &'static str {
        match self.phase {
            TalkPhase::Off => "",
            TalkPhase::Listening if self.heard.is_empty() && self.interim.is_empty() => {
                "Listening \u{b7} speak whenever you're ready"
            }
            TalkPhase::Listening => "Listening \u{b7} pause when you're done",
            TalkPhase::Thinking => "Got it \u{b7} thinking\u{2026}",
            TalkPhase::Speaking => "Speaking \u{b7} talk to interrupt",
        }
    }
}

/// How long a spoken gist may take before the plain fallback is said.
const GIST_WAIT: Duration = Duration::from_secs(12);

/// Where a gist goes once made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GistTo {
    /// The conversation's reply (the next turn opens after it).
    Reply,
    /// "Speak replies" outside a conversation.
    Speak,
}

/// Assistant messages of a transcript: id, text, done.
fn replies(items: &[TranscriptItem]) -> impl Iterator<Item = (&str, &str, bool)> {
    items.iter().filter_map(|item| match item {
        TranscriptItem::Assistant(m) => Some((m.message_id.as_str(), m.text.as_str(), m.done)),
        _ => None,
    })
}

fn with_alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a: a.clamp(0., 1.), ..color }
}

impl Shell {
    /// The run's assistant messages so far (where the next reply starts).
    pub(super) fn assistant_count(&self, cx: &Context<Self>) -> usize {
        self.orchestrator
            .view
            .as_ref()
            .map_or(0, |v| replies(v.read(cx).transcript().items()).count())
    }

    /// Hands the spoken line of the reply to the last spoken turn to the
    /// voice service once it is known (its `<say>` line as soon as that is
    /// written; a short plain reply once done; else a gist, made first).
    pub(super) fn stream_reply_to_voice(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.orchestrator.view else { return };
        if self.voice.service.is_none() {
            return;
        }
        let update = {
            let items = view.read(cx).transcript().items();
            self.orchestrator.talk.reply_update(replies(items))
        };
        let Some((id, text, done)) = update else { return };
        match self.orchestrator.talk.voice_line(&id, &text, done) {
            Some(SpokenPlan::Say(line)) => {
                if let Some(service) = &self.voice.service {
                    service.reply(&id, &line, true);
                }
            }
            Some(SpokenPlan::Gist) => self.make_gist(id, text, GistTo::Reply, cx),
            Some(SpokenPlan::Wait) | None => {}
        }
    }

    /// Asks the Orchestrator's own agent (its provider, model and account)
    /// for the spoken gist of a long reply, then hands it on. If it takes
    /// longer than [`GIST_WAIT`] or fails, the reply's first sentence and
    /// "I've put the details in the chat" are said instead.
    pub(super) fn make_gist(
        &mut self,
        id: String,
        text: String,
        to: GistTo,
        cx: &mut Context<Self>,
    ) {
        let fallback = spoken::fallback_gist(&text);
        self.orchestrator.gist_pending = Some(id.clone());
        let answer = self.orchestrator.chat_id.clone().map(|chat| {
            self.workspace.read(cx).hub().ask_chat_agent(&chat, &spoken::gist_prompt(&text))
        });
        let (late_id, late_line) = (id.clone(), fallback.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GIST_WAIT).await;
            this.update(cx, |this, _| this.deliver_gist(&late_id, &late_line, to)).ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let asked = match answer {
                Some(answer) => answer.recv().await.ok().and_then(Result::ok),
                None => None,
            };
            let line = asked.and_then(|a| spoken::clean_gist_answer(&a)).unwrap_or(fallback);
            this.update(cx, |this, _| this.deliver_gist(&id, &line, to)).ok();
        })
        .detach();
    }

    /// Says a gist made for reply `id`, unless one was said already.
    fn deliver_gist(&mut self, id: &str, line: &str, to: GistTo) {
        if self.orchestrator.gist_pending.as_deref() != Some(id) {
            return;
        }
        self.orchestrator.gist_pending = None;
        let Some(service) = &self.voice.service else { return };
        match to {
            GistTo::Reply => service.reply(id, line, true),
            GistTo::Speak => service.speak(line),
        }
    }

    /// The smoke run: the conversation card as it looks in `phase`, with
    /// made-up words. No mic is opened and nothing is spoken.
    pub fn demo_talk(&mut self, phase: TalkPhase, cx: &mut Context<Self>) {
        let talk = &mut self.orchestrator.talk;
        *talk = Talk { phase, since: Some(Instant::now()), ..Talk::default() };
        match phase {
            TalkPhase::Listening => {
                talk.heard = "Make a new project called Atlas".into();
                talk.interim = "and open it in the editor".into();
                talk.mic_level = 0.6;
            }
            TalkPhase::Thinking => talk.heard = "What's on my plate today?".into(),
            TalkPhase::Speaking => {
                talk.heard = "What's on my plate today?".into();
                talk.said =
                    Some("You have two chats waiting on you, and Mercury's build finished.".into());
                talk.speaker_level = 0.55;
            }
            TalkPhase::Off => {
                // The card just after a conversation ended, held for the
                // screenshot (an instant ahead counts as just now).
                talk.ended = Some(Instant::now() + Duration::from_secs(600));
            }
        }
        self.orchestrator.listening = phase != TalkPhase::Off;
        self.voice.mic_live = phase != TalkPhase::Off;
        cx.notify();
    }

    /// The smoke run: a made-up spoken exchange in the run (stored in the
    /// run's throwaway data folder) whose reply starts with its spoken
    /// line, and the card speaking that line. Nothing is spoken.
    pub fn demo_spoken_reply(&mut self, cx: &mut Context<Self>) {
        use bhippi_protocol::AgentEvent;
        let say = "Mercury fixed the date column and all fourteen tests pass, Sam.";
        let reply = format!(
            "<say>{say}</say>\n\nMercury finished in **Atlas**:\n\n\
             - `src/parse.rs`: dates like `2026-11-28` and `28/11/2026` both parse now\n\
             - `tests/dates.rs`: 6 new tests, 14 pass in total\n\n\
             Nothing is pushed yet. Want me to open a pull request?"
        );
        let Some(chat_id) = self.orchestrator.chat_id.clone() else { return };
        let events = [
            AgentEvent::UserMessage {
                message_id: "demo-voice-turn".into(),
                text: "How did Mercury do with the date column?".into(),
                files: Vec::new(),
            },
            AgentEvent::MessageDone { message_id: "demo-voice-reply".into(), text: reply },
        ];
        let hub = self.workspace.read(cx).hub();
        let stored = hub.with_store(|s| {
            s.append_events(&chat_id, &events)?;
            s.list_events(&chat_id)
        });
        if let (Ok(all), Some(view)) = (stored, &self.orchestrator.view) {
            view.update(cx, |view, cx| view.load(all, cx));
        }
        self.mark_replies_heard(cx);
        self.demo_talk(TalkPhase::Speaking, cx);
        let talk = &mut self.orchestrator.talk;
        talk.heard = "How did Mercury do with the date column?".into();
        talk.said = Some(say.into());
        cx.notify();
    }

    /// The conversation card above the pill: the orb, the caption and
    /// what is happening. Click the orb to send now (or interrupt).
    pub(super) fn render_voice_card(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let talk = &self.orchestrator.talk;
        if !talk.active() {
            return talk.just_ended().then(|| self.render_ended_card());
        }
        let (words, interim, bhippi) = talk.caption();
        let caption = if words.is_empty() && interim.is_empty() {
            div().text_color(rgba(0xf5f5f766)).child("\u{2026}")
        } else {
            div()
                .line_clamp(2)
                .text_color(if bhippi { rgba(0xf5f5f7ff) } else { rgba(0xf5f5f7e6) })
                .child(words)
                .when(!interim.is_empty(), |d| {
                    d.child(
                        div().italic().text_color(rgba(0xf5f5f780)).child(format!(" {interim}")),
                    )
                })
        };
        let card = div()
            .id("voice-card")
            .flex()
            .items_center()
            .gap_3()
            .w(px(PANEL_WIDTH))
            .h(px(VOICE_CARD_HEIGHT))
            .px_3()
            .rounded(px(18.))
            .bg(rgba(CARD_BG))
            .border_1()
            .border_color(rgba(0xffffff1f))
            .child(self.render_orb(theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0xf5f5f78c))
                            .child(SharedString::from(if bhippi { "Bhippi" } else { "You" }))
                            .child(div().size(px(3.)).rounded_full().bg(rgba(0xf5f5f74d)))
                            .child(talk.status()),
                    )
                    .child(div().text_size(px(14.)).child(caption)),
            )
            .child(
                div()
                    .id("voice-end")
                    .occlude()
                    .flex_none()
                    .size(px(28.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff1a)))
                    .child(icon(Icon::Close).size(px(13.)).text_color(rgba(0xf5f5f7b3)))
                    .on_click(cx.listener(|this, _, _, cx| this.end_talk(cx))),
            );
        Some(shape(card, 18., rgba(CARD_BG)).into_any_element())
    }

    /// The card for a moment after the conversation ended (with the
    /// "ended" sound): a quiet orb and how to start again.
    fn render_ended_card(&self) -> AnyElement {
        let card = div()
            .id("voice-card-ended")
            .flex()
            .items_center()
            .gap_3()
            .w(px(PANEL_WIDTH))
            .h(px(VOICE_CARD_HEIGHT))
            .px_3()
            .rounded(px(18.))
            .bg(rgba(CARD_BG))
            .border_1()
            .border_color(rgba(0xffffff1f))
            .child(
                div().flex_none().size(px(ORB)).flex().items_center().justify_center().child(
                    div()
                        .size(px(30.))
                        .rounded_full()
                        .bg(rgba(0xf5f5f72e))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Mic).size(px(14.)).text_color(rgba(0xf5f5f780))),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0xf5f5f78c))
                            .child("Conversation ended"),
                    )
                    .child(div().text_size(px(14.)).text_color(rgba(0xf5f5f7b3)).child(format!(
                        "Say \u{201c}{}\u{201d} or press the mic to talk again.",
                        self.voice.settings.wake_word
                    ))),
            );
        shape(card, 18., rgba(CARD_BG)).into_any_element()
    }

    /// Ends the conversation (the card's ×).
    pub(super) fn end_talk(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.voice.stop(false);
        if let Some(service) = &self.voice.service {
            service.stop_speaking();
        } else {
            self.on_voice_update(VoiceUpdate::Stopped, cx);
        }
        cx.notify();
    }

    /// The orb: green and following your voice while it listens, three
    /// dots circling while it thinks, the theme's accent swelling with
    /// Bhippi's voice while it speaks.
    fn render_orb(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let talk = &self.orchestrator.talk;
        let t = talk.since.map_or(0., |s| s.elapsed().as_secs_f32());
        let (color, level) = match talk.phase {
            TalkPhase::Listening => (theme.accent_green, talk.mic_level),
            TalkPhase::Speaking => (theme.accent, talk.speaker_level),
            _ => (rgba(0xf5f5f7ff), 0.),
        };
        // A slow breath under the level, so the orb is never still.
        let breath = 0.5 + 0.5 * (t * 1.6).sin();
        let core = 26. + 10. * level + 2. * breath;
        let halo = core + 10. + 14. * level;
        let centred = |size: f32| {
            div()
                .absolute()
                .left(px((ORB - size) / 2.))
                .top(px((ORB - size) / 2.))
                .size(px(size))
                .rounded_full()
        };
        let mut orb = div()
            .id("voice-orb")
            .occlude()
            .relative()
            .flex_none()
            .size(px(ORB))
            .cursor_pointer()
            .child(centred(halo).bg(with_alpha(color, 0.10 + 0.12 * level)))
            .child(centred(core + 6.).bg(with_alpha(color, 0.22)))
            .child(centred(core).bg(with_alpha(
                color,
                if talk.phase == TalkPhase::Thinking { 0.16 } else { 0.92 },
            )));
        if talk.phase == TalkPhase::Thinking {
            for i in 0..3 {
                let angle = t * 3.2 + i as f32 * std::f32::consts::TAU / 3.;
                let (x, y) = (ORB / 2. + 13. * angle.cos(), ORB / 2. + 13. * angle.sin());
                orb = orb.child(
                    div()
                        .absolute()
                        .left(px(x - 3.))
                        .top(px(y - 3.))
                        .size(px(6.))
                        .rounded_full()
                        .bg(with_alpha(rgba(0xf5f5f7ff), 0.55 + 0.3 * i as f32 / 2.)),
                );
            }
        } else {
            orb = orb.child(
                icon(if talk.phase == TalkPhase::Speaking { Icon::Stop } else { Icon::Mic })
                    .absolute()
                    .left(px(ORB / 2. - 7.))
                    .top(px(ORB / 2. - 7.))
                    .size(px(14.))
                    .text_color(rgba(0x0b0b0cff)),
            );
        }
        // Click: send what was said now, or stop Bhippi and listen.
        orb.on_click(cx.listener(|this, _, _, cx| {
            this.orchestrator.voice.stop(true);
            cx.notify();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conversation_moves_through_its_phases() {
        let mut talk = Talk::default();
        assert!(!talk.active());
        assert!(!talk.apply(&VoiceUpdate::Listening));
        assert_eq!(talk.phase, TalkPhase::Listening);
        talk.apply(&VoiceUpdate::Heard { text: "Open the".into(), interim: "browser".into() });
        assert_eq!(talk.caption(), ("Open the".into(), "browser".into(), false));
        assert!(talk.apply(&VoiceUpdate::Final("Open the browser.".into())), "sent");
        assert_eq!(talk.phase, TalkPhase::Thinking);
        talk.apply(&VoiceUpdate::Sentence(Some("Done.".into())));
        assert_eq!(talk.phase, TalkPhase::Speaking);
        assert_eq!(talk.caption(), ("Done.".into(), String::new(), true));
        talk.apply(&VoiceUpdate::SpeakerLevel(1.));
        assert!(talk.speaker_level > 0.4);
        // Talking over it: listening again at once.
        talk.apply(&VoiceUpdate::BargeIn);
        assert_eq!((talk.phase, talk.said.clone()), (TalkPhase::Listening, None));
        talk.apply(&VoiceUpdate::Ended("I'll be here.".into()));
        assert!(!talk.active());
        // The card says it ended for a moment (with the "ended" sound).
        assert!(talk.just_ended() && talk.card_visible());
        talk.ended = Some(Instant::now() - ENDED_SHOWN);
        assert!(!talk.card_visible());
        // A stop with no conversation running shows nothing.
        let mut idle = Talk::default();
        idle.apply(&VoiceUpdate::Stopped);
        assert!(!idle.card_visible());
        // Listening again replaces it at once.
        talk.ended = Some(Instant::now());
        talk.apply(&VoiceUpdate::Listening);
        assert!(talk.active() && talk.ended.is_none());
        assert_eq!(talk.status(), "Listening \u{b7} speak whenever you're ready");
    }

    #[test]
    fn only_the_spoken_line_is_voiced_once() {
        let mut talk = Talk { phase: TalkPhase::Thinking, ..Talk::default() };
        assert_eq!(talk.voice_line("m1", "<say>Done, all", false), None, "still being written");
        let reply = "<say>Done, all three pass.</say>\n\n```\ncargo test\n```";
        assert_eq!(
            talk.voice_line("m1", reply, false),
            Some(SpokenPlan::Say("Done, all three pass.".into()))
        );
        assert_eq!(talk.voice_line("m1", reply, true), None, "said once");
        // A new turn: the next reply is voiced again.
        talk.apply(&VoiceUpdate::Final("And the docs?".into()));
        let long = "The docs build. ".repeat(20);
        assert_eq!(talk.voice_line("m2", &long, false), None);
        assert_eq!(talk.voice_line("m2", &long, true), Some(SpokenPlan::Gist));
        assert_eq!(talk.voice_line("m2", &long, true), None);
        // A short plain reply is read as it is.
        assert_eq!(
            talk.voice_line("m3", "Sure, opening it.", true),
            Some(SpokenPlan::Say("Sure, opening it.".into()))
        );
    }

    #[test]
    fn only_the_reply_after_the_turn_is_streamed_and_only_when_it_changes() {
        let mut talk = Talk { phase: TalkPhase::Thinking, reply_after: 1, ..Talk::default() };
        let old = ("m1", "Earlier reply.", true);
        assert_eq!(talk.reply_update([old].into_iter()), None, "nothing new yet");
        let partial = ("m2", "Sure. I'll", false);
        assert_eq!(
            talk.reply_update([old, partial].into_iter()),
            Some(("m2".into(), "Sure. I'll".into(), false))
        );
        assert_eq!(talk.reply_update([old, partial].into_iter()), None, "unchanged");
        let done = ("m2", "Sure. I'll open it.", true);
        assert_eq!(
            talk.reply_update([old, done].into_iter()),
            Some(("m2".into(), "Sure. I'll open it.".into(), true))
        );
        // Listening: nothing is streamed.
        talk.phase = TalkPhase::Listening;
        talk.streamed = None;
        assert_eq!(talk.reply_update([old, done].into_iter()), None);
    }
}
