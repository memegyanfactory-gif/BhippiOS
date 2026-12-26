//! A spoken conversation with the Orchestrator, as the bubble shows it: an
//! orb that listens (follows your voice), thinks (three dots circling) and
//! speaks (follows Bhippi's voice), with live captions of what you are
//! saying and of the sentence being read. The voice service does the
//! listening, endpointing and speaking (see `bhippi_voice::conversation`);
//! this keeps the state it reports and follows the Orchestrator's whole
//! answer: every message it writes until it is done working (see
//! [`Turn::follow`]), sentence by sentence as it is written, with a word in
//! between when it takes long, needs the user, or fails. The card shows the
//! same words at once, and what the agent is doing right now.
//!
//! Of each message only the gist is spoken: its `<say>` line, or its plain
//! sentences until it turns into details (see
//! `bhippi_protocol::spoken::SpokenStream`). The full reply stays in the chat.

use std::time::{Duration, Instant};

use bhippi_protocol::ChatStatus;
use bhippi_protocol::spoken::SpokenStream;
use bhippi_ui::chat_view::turns::{LiveKind, live_status};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::transcript::TranscriptItem;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px, rgba};

use super::Shell;
use super::orchestrator::PANEL_WIDTH;
use super::voice::VoiceUpdate;

/// The voice card's height (the panel above it gives up this much).
pub const VOICE_CARD_HEIGHT: f32 = 84.;
const CARD_BG: u32 = 0x161618ff;
const ORB: f32 = 60.;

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
    /// The end of the last answer: stays on the card until you speak.
    pub last: Option<String>,
    /// Bhippi's voice level, 0–1, eased for the orb.
    pub speaker_level: f32,
    /// Your voice level, 0–1, eased for the orb.
    pub mic_level: f32,
    /// The answer to the last spoken turn, while it is followed.
    pub turn: Option<Turn>,
    /// What the agent is doing right now ("Reading the chats · 6 s").
    pub doing: String,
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
                self.last = self.said.take().or(self.last.take());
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
                self.said = None;
                self.last = None;
                self.doing.clear();
                return true;
            }
            VoiceUpdate::Thinking => {
                // A noise had stopped the reply: it goes on.
                if self.phase == TalkPhase::Listening
                    && let Some(turn) = &mut self.turn
                {
                    turn.closed = false;
                }
                self.phase = TalkPhase::Thinking;
            }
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

    /// The caption line: what Bhippi says while it speaks, else your words.
    pub fn caption(&self) -> (String, String, bool) {
        match (&self.said, self.phase) {
            (Some(said), TalkPhase::Speaking | TalkPhase::Thinking) => {
                (said.clone(), String::new(), true)
            }
            (Some(said), _) if self.heard.is_empty() && self.interim.is_empty() => {
                (said.clone(), String::new(), true)
            }
            _ => (self.heard.clone(), self.interim.clone(), false),
        }
    }

    /// The line above the caption.
    pub fn status(&self) -> SharedString {
        match self.phase {
            TalkPhase::Off => "".into(),
            TalkPhase::Listening if self.heard.is_empty() && self.interim.is_empty() => {
                "Listening \u{b7} speak whenever you're ready".into()
            }
            TalkPhase::Listening => "Listening \u{b7} pause when you're done".into(),
            TalkPhase::Thinking if self.doing.is_empty() => "Got it".into(),
            TalkPhase::Thinking => self.doing.clone().into(),
            TalkPhase::Speaking => "Speaking \u{b7} talk to interrupt".into(),
        }
    }
}

/// Nothing said yet after this long: a word that the turn was heard.
const FIRST_WORD: Duration = Duration::from_secs(4);
/// Silence while the agent works on for this long gets a word too.
const STILL_WORKING: Duration = Duration::from_secs(40);
/// How long the run must have been settled before the answer is complete
/// (its last words may still be on their way to the view).
const SETTLED: Duration = Duration::from_millis(400);
/// A settled run without the user's words by then never got them.
const NEVER_SENT: Duration = Duration::from_secs(5);

pub const ONE_MOMENT: &str = "One moment.";
pub const STILL_ON_IT: &str = "Still working on it.";
pub const NEEDS_YOU: &str = "I need your answer on the screen.";
pub const WENT_WRONG: &str = "Something went wrong. The chat says why.";
pub const NOT_SENT: &str = "That didn't reach the agent. Please say it again.";
pub const NO_WORDS: &str = "That's done.";

/// What to do about the answer now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Voiced {
    Say(String),
    /// The answer is complete: the user's turn (`asked`: it ended with a question).
    Done {
        asked: bool,
    },
}

/// One spoken turn's answer, followed until the agent is done working.
#[derive(Debug, Clone)]
pub struct Turn {
    sent: Instant,
    /// The run's newest user message before this turn.
    before: Option<String>,
    /// Each message of the answer, as far as it has been said.
    messages: Vec<(String, SpokenStream)>,
    /// When something was last said.
    last_word: Option<Instant>,
    settled: Option<Instant>,
    asked_user: bool,
    closed: bool,
}

/// The newest user message's place and id.
fn newest_user(items: &[TranscriptItem]) -> Option<(usize, &str)> {
    items.iter().enumerate().rev().find_map(|(at, item)| match item {
        TranscriptItem::User(m) => Some((at, m.message_id.as_str())),
        _ => None,
    })
}

impl Turn {
    pub fn new(items: &[TranscriptItem], now: Instant) -> Self {
        Self {
            sent: now,
            before: newest_user(items).map(|(_, id)| id.to_string()),
            messages: Vec::new(),
            last_word: None,
            settled: None,
            asked_user: false,
            closed: false,
        }
    }

    /// What to say now, given the run's transcript and state: each new
    /// sentence of every message, a word when it takes long or needs the
    /// user, and once the agent is done, that the turn is over.
    pub fn follow(
        &mut self,
        items: &[TranscriptItem],
        status: ChatStatus,
        now: Instant,
    ) -> Vec<Voiced> {
        let mut out = Vec::new();
        if self.closed {
            return out;
        }
        let since = |t: Instant| now.saturating_duration_since(t);
        let settled = matches!(status, ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error);
        if settled {
            self.settled.get_or_insert(now);
        } else {
            self.settled = None;
        }
        let over = self.settled.is_some_and(|t| since(t) >= SETTLED);
        let sent = newest_user(items).filter(|(_, id)| self.before.as_deref() != Some(*id));
        let mut newest = "";
        if let Some((at, _)) = sent {
            for item in &items[at..] {
                let TranscriptItem::Assistant(m) = item else { continue };
                newest = &m.text;
                let known = self.messages.iter().position(|(id, _)| *id == m.message_id);
                let i = known.unwrap_or_else(|| {
                    self.messages.push((m.message_id.clone(), SpokenStream::default()));
                    self.messages.len() - 1
                });
                let lines = self.messages[i].1.push(&m.text, m.done || over);
                out.extend(lines.into_iter().map(Voiced::Say));
            }
        }
        if !out.is_empty() {
            self.last_word = Some(now);
        }
        if over {
            let failed = status == ChatStatus::Error;
            let end = match sent {
                None if failed => Some(WENT_WRONG),
                None if since(self.sent) < NEVER_SENT => return out,
                None => Some(NOT_SENT),
                Some(_) if failed => Some(WENT_WRONG),
                Some(_) if self.messages.is_empty() => Some(NO_WORDS),
                Some(_) => None,
            };
            out.extend(end.map(|line| Voiced::Say(line.into())));
            self.closed = true;
            out.push(Voiced::Done { asked: bhippi_voice::conversation::asks_question(newest) });
            return out;
        }
        let word = if status == ChatStatus::Waiting {
            (!std::mem::replace(&mut self.asked_user, true)).then_some(NEEDS_YOU)
        } else {
            self.asked_user = false;
            match self.last_word {
                None if since(self.sent) >= FIRST_WORD => Some(ONE_MOMENT),
                Some(t) if since(t) >= STILL_WORKING => Some(STILL_ON_IT),
                _ => None,
            }
        };
        if let Some(word) = word {
            self.last_word = Some(now);
            out.push(Voiced::Say(word.into()));
        }
        out
    }
}

/// How often the answer to a spoken turn is looked at.
const FOLLOW_EVERY: Duration = Duration::from_millis(80);

impl Shell {
    /// The user's spoken words go to the run, and its answer is followed
    /// until the conversation ends (whether or not anything is drawn).
    pub(super) fn send_spoken(&mut self, text: &str, cx: &mut Context<Self>) {
        let turn = match &self.orchestrator.view {
            Some(view) => Turn::new(view.read(cx).transcript().items(), Instant::now()),
            None => Turn::new(&[], Instant::now()),
        };
        self.orchestrator.talk.turn = Some(turn);
        if !self.send_to_orchestrator(text, cx) {
            // The notice says why; nothing will answer.
            self.orchestrator.talk.turn = None;
            self.voice_turn(vec![Voiced::Say(NOT_SENT.into()), Voiced::Done { asked: false }]);
            return;
        }
        self.orchestrator.talk_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FOLLOW_EVERY).await;
                let going = this.update(cx, |this, cx| {
                    this.follow_answer(cx);
                    this.orchestrator.talk.active()
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// Looks at the answer to the last spoken turn: new sentences are said
    /// and shown, and the card tells what the agent is doing.
    fn follow_answer(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.orchestrator.talk.phase, TalkPhase::Thinking | TalkPhase::Speaking) {
            return;
        }
        let Some(chat_id) = self.orchestrator.chat_id.clone() else { return };
        let Some(view) = self.orchestrator.view.clone() else { return };
        let workspace = self.workspace.read(cx);
        let Ok(chat) = workspace.hub().chat(&chat_id) else { return };
        let agent = workspace.agent_name(&chat.agent_id);
        let transcript = view.read(cx).transcript();
        let settled =
            |s: ChatStatus| matches!(s, ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error);
        // Over only when both the run and what the view shows of it are.
        let status = match (chat.status, transcript.status()) {
            (stored, shown) if settled(stored) && !settled(shown) => shown,
            (stored, _) => stored,
        };
        let live = live_status(transcript.items(), status);
        let now = Instant::now();
        let talk = &mut self.orchestrator.talk;
        let Some(turn) = &mut talk.turn else { return };
        let voiced = turn.follow(transcript.items(), status, now);
        let what = match live {
            Some(live) if live.kind == LiveKind::Thinking => format!("{agent} is thinking"),
            Some(live) => live.text.clone(),
            None => format!("Sent to {agent}"),
        };
        let seconds = now.saturating_duration_since(turn.sent).as_secs();
        let doing = if seconds == 0 { what } else { format!("{what} \u{b7} {seconds} s") };
        let changed = doing != talk.doing || !voiced.is_empty();
        talk.doing = doing;
        self.voice_turn(voiced);
        if changed {
            cx.notify();
        }
    }

    /// Hands lines of the answer to the voice service. The card shows the
    /// first one at once; the voice brings the others as it says them.
    fn voice_turn(&mut self, voiced: Vec<Voiced>) {
        let speaks = self.voice.settings.speak_replies;
        for step in voiced {
            match step {
                Voiced::Say(line) => {
                    let talk = &mut self.orchestrator.talk;
                    if talk.phase == TalkPhase::Thinking && (talk.said.is_none() || !speaks) {
                        talk.said = Some(line.clone());
                    }
                    if let Some(service) = &self.voice.service {
                        service.turn_say(&line);
                    } else if crate::smoke::showing("voice-turn") {
                        println!("SMOKE_SAID {line}");
                    }
                }
                Voiced::Done { asked } => match &self.voice.service {
                    Some(service) => service.turn_done(asked),
                    // The smoke run's voice: the user's turn at once.
                    None => {
                        self.orchestrator.talk.apply(&VoiceUpdate::Listening);
                    }
                },
            }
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
            TalkPhase::Thinking => {
                talk.heard = "What's on my plate today?".into();
                talk.doing = "Claude is thinking \u{b7} 3 s".into();
            }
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
            s.conversation_events(&chat_id)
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
    pub(super) fn render_voice_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let talk = &self.orchestrator.talk;
        if !talk.active() {
            return talk.just_ended().then(|| self.render_ended_card());
        }
        let (words, interim, bhippi) = talk.caption();
        let quiet = words.is_empty() && interim.is_empty();
        let last = talk.last.clone().filter(|_| quiet);
        let who = if bhippi || last.is_some() { "Bhippi" } else { "You" };
        let caption = if quiet {
            div()
                .line_clamp(3)
                .text_color(rgba(if last.is_some() { 0xf5f5f7b3 } else { 0xf5f5f766 }))
                .child(last.unwrap_or_else(|| "\u{2026}".into()))
        } else {
            div()
                .line_clamp(3)
                .text_color(if bhippi { rgba(0xf5f5f7ff) } else { rgba(0xf5f5f7e6) })
                .child(words)
                .when(!interim.is_empty(), |d| {
                    d.child(
                        div().italic().text_color(rgba(0xf5f5f780)).child(format!(" {interim}")),
                    )
                })
        };
        // Under Bhippi's words, what was asked stays in sight.
        let asked = (bhippi && !talk.heard.is_empty()).then(|| {
            div()
                .ellipsis()
                .text_size(px(12.))
                .text_color(rgba(0xf5f5f780))
                .child(SharedString::from(format!("You: {}", talk.heard)))
        });
        let card = div()
            .id("voice-card")
            .flex()
            .items_center()
            .gap_3()
            .w(px(PANEL_WIDTH - 16.))
            .min_h(px(VOICE_CARD_HEIGHT))
            .py(px(12.))
            .px_3()
            .rounded(px(16.))
            .bg(rgba(CARD_BG))
            .border_1()
            .border_color(rgba(0xffffff1f))
            .child(self.render_orb(cx))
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
                            .child(SharedString::from(who))
                            .child(div().size(px(3.)).rounded_full().bg(rgba(0xf5f5f74d)))
                            .child(div().min_w_0().ellipsis().child(talk.status())),
                    )
                    .child(div().text_size(px(14.)).child(caption))
                    .children(asked),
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
        Some(card.into_any_element())
    }

    /// The card for a moment after the conversation ended (with the
    /// "ended" sound): a quiet orb and how to start again.
    fn render_ended_card(&self) -> AnyElement {
        let card = div()
            .id("voice-card-ended")
            .flex()
            .items_center()
            .gap_3()
            .w(px(PANEL_WIDTH - 16.))
            .h(px(VOICE_CARD_HEIGHT))
            .px_3()
            .rounded(px(16.))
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
        card.into_any_element()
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

    /// The orb ([`super::orb`]), large. A click sends what was said now, or
    /// stops Bhippi and listens.
    fn render_orb(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let speaking = self.orchestrator.talk.phase == TalkPhase::Speaking;
        div()
            .id("voice-orb")
            .occlude()
            .flex_none()
            .size(px(ORB))
            .rounded_full()
            .cursor_pointer()
            .tooltip(bhippi_ui::kit::tooltip(if speaking { "Stop and listen" } else { "Send now" }))
            .child(self.orchestrator.orb.draw(ORB, false))
            .on_click(cx.listener(|this, _, _, cx| {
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
        // An answer read to its end stays on the card until the next words.
        talk.apply(&VoiceUpdate::Sentence(None));
        talk.apply(&VoiceUpdate::Final("And now?".into()));
        talk.apply(&VoiceUpdate::Sentence(Some("All done.".into())));
        talk.apply(&VoiceUpdate::Listening);
        assert_eq!((talk.said.clone(), talk.last.as_deref()), (None, Some("All done.")));
        talk.apply(&VoiceUpdate::Final("Thanks.".into()));
        assert_eq!(talk.last, None);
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

    /// The run's transcript from (kind, id, text); an "open" reply is
    /// still being written.
    fn items(messages: &[(&str, &str, &str)]) -> Vec<TranscriptItem> {
        use bhippi_protocol::AgentEvent;
        let events: Vec<AgentEvent> = messages
            .iter()
            .map(|(kind, id, text)| match *kind {
                "user" => AgentEvent::UserMessage {
                    message_id: (*id).into(),
                    text: (*text).into(),
                    files: Vec::new(),
                },
                "open" => {
                    AgentEvent::MessageDelta { message_id: (*id).into(), text: (*text).into() }
                }
                _ => AgentEvent::MessageDone { message_id: (*id).into(), text: (*text).into() },
            })
            .collect();
        bhippi_ui::transcript::Transcript::from_events(&events).items().to_vec()
    }

    fn say(line: &str) -> Voiced {
        Voiced::Say(line.into())
    }

    const OLD: [(&str, &str, &str); 2] = [("user", "u1", "Hi"), ("done", "a1", "Hello there.")];

    #[test]
    fn every_message_of_the_answer_is_spoken_not_only_the_first() {
        use ChatStatus::{Done, Running};
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut turn = Turn::new(&items(&OLD), start);
        assert!(
            turn.follow(&items(&OLD), Running, at(10)).is_empty(),
            "the old answer is not ours"
        );
        // A word before it looks something up: spoken, and the turn goes on.
        let mut run = OLD.to_vec();
        run.extend([
            ("user", "u2", "What are we doing?"),
            ("done", "a2", "Checking the chats now."),
        ]);
        assert_eq!(turn.follow(&items(&run), Running, at(900)), [say("Checking the chats now.")]);
        assert!(turn.follow(&items(&run), Running, at(1_000)).is_empty());
        // The real answer, as it is written.
        run.push(("open", "a3", "<say>Two chats are busy. One"));
        assert_eq!(turn.follow(&items(&run), Running, at(3_000)), [say("Two chats are busy.")]);
        let last = run.len() - 1;
        run[last] = ("done", "a3", "<say>Two chats are busy. One needs you?</say>\n\n- a\n- b");
        assert_eq!(turn.follow(&items(&run), Done, at(4_000)), [say("One needs you?")]);
        assert_eq!(
            turn.follow(&items(&run), Done, at(4_500)),
            [Voiced::Done { asked: false }],
            "only now is it the user's turn"
        );
        assert!(turn.follow(&items(&run), Done, at(9_000)).is_empty());
    }

    #[test]
    fn it_is_never_silent_for_long() {
        use ChatStatus::{Done, Error, Idle, Running, Waiting};
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut run = OLD.to_vec();
        run.push(("user", "u2", "Fix it"));
        let mut turn = Turn::new(&items(&OLD), start);
        assert!(turn.follow(&items(&run), Running, at(2)).is_empty());
        assert_eq!(turn.follow(&items(&run), Running, at(4)), [say(ONE_MOMENT)]);
        assert!(turn.follow(&items(&run), Running, at(20)).is_empty());
        assert_eq!(turn.follow(&items(&run), Running, at(45)), [say(STILL_ON_IT)]);
        assert_eq!(turn.follow(&items(&run), Waiting, at(50)), [say(NEEDS_YOU)]);
        assert!(turn.follow(&items(&run), Waiting, at(200)).is_empty(), "asked once");
        // Done without a word, or with an error: said, and the mic opens.
        let ended = |turn: &Turn, run: &[(&str, &str, &str)], status| {
            let mut turn = turn.clone();
            turn.follow(&items(run), status, at(201));
            turn.follow(&items(run), status, at(202))
        };
        let done = Voiced::Done { asked: false };
        assert_eq!(ended(&turn, &run, Done), [say(NO_WORDS), done.clone()]);
        assert_eq!(ended(&turn, &run, Error), [say(WENT_WRONG), done.clone()]);
        // The words never reached the run.
        assert_eq!(ended(&turn, &OLD, Idle), [say(NOT_SENT), done]);
    }

    #[test]
    fn a_noise_over_the_reply_lets_it_go_on() {
        let mut talk = Talk::default();
        talk.apply(&VoiceUpdate::Listening);
        talk.apply(&VoiceUpdate::Final("Fix it.".into()));
        let mut turn = Turn::new(&[], Instant::now());
        turn.closed = true;
        talk.turn = Some(turn);
        talk.apply(&VoiceUpdate::BargeIn);
        talk.apply(&VoiceUpdate::Listening);
        talk.apply(&VoiceUpdate::Thinking);
        assert_eq!(talk.phase, TalkPhase::Thinking);
        assert!(talk.turn.is_some_and(|t| !t.closed), "the turn is handed back when it is over");
    }
}
