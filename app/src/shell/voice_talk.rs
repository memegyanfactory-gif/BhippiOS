//! A spoken conversation with the Orchestrator, as the bubble shows it: an
//! orb that listens (follows your voice), thinks (three dots circling) and
//! speaks (follows Bhippi's voice), with live captions of what you are
//! saying and of the sentence being read. The voice service does the
//! listening, endpointing and speaking (see `bhippi_voice::conversation`);
//! this keeps the state it reports and streams each reply back to it so it
//! can be spoken sentence by sentence.

use std::time::Instant;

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
    /// When the orb started moving (its animations run from here).
    pub since: Option<Instant>,
}

impl Talk {
    pub fn active(&self) -> bool {
        self.phase != TalkPhase::Off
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
                *self = Self::default();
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
            TalkPhase::Thinking => "Thinking\u{2026}",
            TalkPhase::Speaking => "Speaking \u{b7} talk to interrupt",
        }
    }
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

    /// Hands the reply to the last spoken turn to the voice service as it
    /// streams in (it speaks each sentence once complete).
    pub(super) fn stream_reply_to_voice(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.orchestrator.view else { return };
        let Some(service) = &self.voice.service else { return };
        let update = {
            let items = view.read(cx).transcript().items();
            self.orchestrator.talk.reply_update(replies(items))
        };
        if let Some((id, text, done)) = update {
            service.reply(&id, &text, done);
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
            TalkPhase::Off => {}
        }
        self.orchestrator.listening = phase != TalkPhase::Off;
        self.voice.mic_live = phase != TalkPhase::Off;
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
            return None;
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
