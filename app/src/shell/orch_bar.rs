//! The Orchestrator's bar (plan `docs/orchestrator-plan.md`): the small
//! thing you talk to. An orb, one line to type in, the model, the
//! microphone, and Send (Stop while it works); under it what it is doing
//! and its short answer, or the model picker. The orb opens the full chat
//! (see [`super::orchestrator`]).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bhippi_mcp::approvals::{ApprovalAnswer, ApprovalPrompt};
use bhippi_protocol::{BhippiCommand, ChatStatus, spoken};
use bhippi_ui::chat_view::turns::{LiveKind, live_status};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Ellipsis as _};
use bhippi_ui::theme::Theme;
use bhippi_ui::transcript::TranscriptItem;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, AppContext as _, Context, FontWeight, MouseButton, MouseDownEvent, Rgba,
    SharedString, Window, div, prelude::*, px,
};

use super::Shell;
use super::orb::Mood;
use super::orchestrator::PANEL_WIDTH;
use super::voice_talk::TalkPhase;

const BAR_HEIGHT: f32 = 48.;
const ORB: f32 = 36.;
/// The most words the card shows of an answer; the chat has the rest.
const CARD_WORDS: usize = 45;
const HINT: &str = "Ask, or tell me what to do";
const HINT_WORKING: &str = "Working. Type to change course";

/// The newest exchange, as the card tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Exchange {
    /// The user's message (its id says which exchange this is).
    id: String,
    asked: String,
    /// The agent's newest words since, short.
    answer: String,
    /// The answer has more than the card shows.
    more: bool,
}

/// The short form of an answer: its spoken line when it has one, else its
/// own words, cut at a sentence. True when something was left out.
fn short_answer(text: &str, done: bool) -> (String, bool) {
    let split = spoken::split_say(text);
    if let Some(say) = split.say.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return (say.to_string(), !split.body.trim().is_empty());
    }
    let body = split.body.trim();
    if body.is_empty() {
        return (String::new(), false);
    }
    if spoken::has_details(body) || spoken::word_count(body) > CARD_WORDS {
        let short = if done {
            spoken::fallback_gist(body)
        } else {
            spoken::limit_words(&spoken::speech_line(body), CARD_WORDS)
        };
        return (short, done);
    }
    (spoken::speech_line(body), false)
}

/// The exchange since the user's last message, if there is one.
fn latest_exchange(items: &[TranscriptItem]) -> Option<Exchange> {
    let at = items.iter().rposition(|i| matches!(i, TranscriptItem::User(_)))?;
    let TranscriptItem::User(user) = &items[at] else { return None };
    let (answer, more) = items[at..]
        .iter()
        .rev()
        .find_map(|item| match item {
            TranscriptItem::Assistant(m) => {
                Some(short_answer(&m.text, m.done)).filter(|(text, _)| !text.is_empty())
            }
            _ => None,
        })
        .unwrap_or_default();
    Some(Exchange {
        id: user.message_id.clone(),
        asked: user.text.split_whitespace().collect::<Vec<_>>().join(" "),
        answer,
        more,
    })
}

fn working(status: ChatStatus) -> bool {
    matches!(status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
}

impl Shell {
    fn run_status(&self, cx: &Context<Self>) -> ChatStatus {
        self.orchestrator
            .view
            .as_ref()
            .map_or(ChatStatus::Idle, |v| v.read(cx).transcript().status())
    }

    fn exchange(&self, cx: &Context<Self>) -> Option<Exchange> {
        latest_exchange(self.orchestrator.view.as_ref()?.read(cx).transcript().items())
    }

    /// The bar opens clean: an answer from before is in the chat, not on
    /// the card. Work still going on shows. Read from what is stored, as
    /// the window (and its view) may only be made after the next message.
    pub(super) fn start_bar_clean(&mut self, cx: &Context<Self>) {
        let Some(id) = self.orchestrator.chat_id.clone() else { return };
        let hub = self.workspace.read(cx).hub();
        let busy = hub.chat(&id).is_ok_and(|c| working(c.status));
        let events = hub.with_store(|s| s.list_events(&id)).unwrap_or_default();
        self.orchestrator.seen = events.iter().rev().filter(|_| !busy).find_map(|e| match e {
            bhippi_protocol::AgentEvent::UserMessage { message_id, .. } => Some(message_id.clone()),
            _ => None,
        });
    }

    /// The bar's text field, made in the bubble's window.
    pub(super) fn make_bar_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder(HINT, cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            TextInputEvent::Submit(_) => this.send_bar(window, cx),
            TextInputEvent::Changed => cx.notify(),
            TextInputEvent::PasteImage { .. } => {}
        })
        .detach();
        self.orchestrator.bar_input = Some(input);
    }

    /// Sends what the bar holds. While a turn runs it redirects it.
    fn send_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.orchestrator.bar_input.clone() else { return };
        let text = input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.orchestrator.notice = None;
        let command = bhippi_protocol::parse_slash(&text)
            .and_then(|(name, args)| Some((BhippiCommand::parse(name)?, args.to_string())));
        let accepted = if let Some((command, args)) = command {
            match self.active_orchestrator_run(cx) {
                Ok(chat) => self.run_orchestrator_command(&chat, command, &args, window, cx),
                Err(why) => {
                    self.orchestrator.notice = Some(why.into());
                    cx.notify();
                    false
                }
            }
        } else {
            self.send_to_orchestrator(&text, cx)
        };
        if accepted {
            input.update(cx, |input, cx| input.clear(cx));
            if self.orchestrator.view.is_none() {
                self.make_orchestrator_view(window, cx);
            }
        }
    }

    /// Esc with something typed clears it first. True when it did.
    pub(super) fn clear_bar_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.orchestrator.bar_input.clone() else { return false };
        if self.orchestrator.expanded || input.read(cx).text().is_empty() {
            return false;
        }
        input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
        true
    }

    /// Swaps between the bar and the full chat; the keyboard follows.
    pub(super) fn show_full_chat(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.orchestrator.expanded != on {
            // What comes in its place fades in while the shape flows.
            self.orchestrator.swap = self.orchestrator.motion.then(std::time::Instant::now);
        }
        self.orchestrator.expanded = on;
        if on {
            if let Some(view) = &self.orchestrator.view {
                view.update(cx, |view, cx| view.focus_input(window, cx));
            }
        } else if let Some(input) = &self.orchestrator.bar_input {
            input.update(cx, |input, _| input.focus(window));
        }
        cx.notify();
    }

    /// The run's review card waiting for an answer (its own, or of a chat
    /// it started).
    fn run_prompt(&self, cx: &Context<Self>) -> Option<ApprovalPrompt> {
        let lead = self.orchestrator.chat_id.as_deref()?;
        let hub = self.workspace.read(cx).hub();
        self.computer
            .pending
            .iter()
            .find(|p| p.chat_id == lead || hub.is_below(lead, &p.chat_id))
            .cloned()
    }

    /// A question, plan or permission of the agent has its buttons in the
    /// chat: it opens by itself, once each time.
    pub(super) fn open_chat_for_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asks = self.computer.pending.is_empty()
            && self.orchestrator.view.as_ref().is_some_and(|v| {
                let transcript = v.read(cx).transcript();
                live_status(transcript.items(), transcript.status())
                    .is_some_and(|live| live.kind == LiveKind::Waiting)
            });
        let newly = asks && !self.orchestrator.asked;
        self.orchestrator.asked = asks;
        if newly && !self.orchestrator.expanded {
            self.show_full_chat(true, window, cx);
        }
    }

    /// Moves the orb on and asks for its next frame: every one while
    /// something happens, about 24 a second while it only breathes, none
    /// when it stands still.
    pub(super) fn tick_orb(
        &mut self,
        tint: Rgba,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let status = self.run_status(cx);
        let talk = &self.orchestrator.talk;
        let hears = self.orchestrator.listening || self.voice.mic_live || self.voice.dictating;
        let heard = self.orchestrator.levels.back().copied().unwrap_or(0.);
        let (mood, tint, level) = if talk.phase == TalkPhase::Speaking {
            (Mood::Speaking, theme.accent, talk.speaker_level)
        } else if talk.phase == TalkPhase::Listening {
            (Mood::Listening, theme.accent_green, talk.mic_level)
        } else if status == ChatStatus::Waiting || self.run_prompt(cx).is_some() {
            (Mood::NeedsYou, theme.warn, 0.)
        } else if talk.phase == TalkPhase::Thinking || self.orchestrator.transcribing {
            (Mood::Working, theme.accent_green, 0.)
        } else if hears {
            (Mood::Listening, tint, heard)
        } else if working(status) {
            (Mood::Working, theme.accent_green, 0.)
        } else if status == ChatStatus::Error {
            (Mood::Failed, theme.danger, 0.)
        } else {
            (Mood::Idle, tint, 0.)
        };
        let o = &mut self.orchestrator;
        let now = Instant::now();
        let busy = o.orb.tick(mood, tint, level, &o.levels, o.motion, now);
        if busy {
            self.next_bubble_frame(60., window);
        } else if o.motion && mood != Mood::Failed {
            self.next_bubble_frame(24., window);
        }
    }

    /// Draws the bubble again at `rate` frames a second at most, however
    /// fast the screen is. Only its own window is drawn, not the app's.
    pub(super) fn next_bubble_frame(&self, rate: f32, window: &mut Window) {
        /// Clears the mark when the frame came, or its window closed first.
        struct Waiting(Rc<Cell<bool>>);
        impl Drop for Waiting {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        fn wait(due: Instant, waiting: Waiting, window: &mut Window) {
            window.on_next_frame(move |window, _| {
                if Instant::now() < due {
                    return wait(due, waiting, window);
                }
                drop(waiting);
                window.refresh();
            });
        }
        let waiting = &self.orchestrator.frame_waiting;
        if !waiting.replace(true) {
            // A little early, so a 60 Hz screen does not miss every other.
            let due = Instant::now() + Duration::from_secs_f32(1. / rate - 0.003);
            wait(due, Waiting(waiting.clone()), window);
        }
    }

    /// The bar.
    pub(super) fn render_bar(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mic_on = self.orchestrator.listening;
        let status = self.run_status(cx);
        let busy = working(status);
        let typed =
            self.orchestrator.bar_input.as_ref().is_some_and(|i| !i.read(cx).text().is_empty());
        if let Some(input) = &self.orchestrator.bar_input {
            let hint = if busy { HINT_WORKING } else { HINT };
            input.update(cx, |input, cx| input.set_placeholder(hint, cx));
        }
        let middle = if mic_on {
            div()
                .flex_1()
                .flex()
                .justify_center()
                .child(self.render_waveform(theme.text))
                .into_any_element()
        } else {
            div()
                .id("orch-bar-text")
                .occlude()
                .flex_1()
                .min_w_0()
                .text_size(px(15.))
                .children(self.orchestrator.bar_input.clone())
                .into_any_element()
        };
        let mic_icon = if mic_on { Icon::Stop } else { Icon::Mic };
        let mic = kit::icon_button("orch-bar-mic", mic_icon, false, theme)
            .occlude()
            .tooltip(kit::tooltip(if mic_on { "Stop listening" } else { "Talk" }))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.orchestrator.talk.active() { this.end_talk(cx) } else { this.press_mic(cx) }
            }));
        let model = self.render_bar_model(theme, cx);
        // One round button: Stop while it works, Send once something is typed.
        let stop = busy && !typed;
        let ready = stop || typed;
        let act = div()
            .id("orch-bar-act")
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded_full()
            .bg(if ready { theme.text } else { theme.bg_hover })
            .child(
                icon(if stop { Icon::Stop } else { Icon::ArrowUp })
                    .size(px(if stop { 13. } else { 16. }))
                    .text_color(if ready { theme.popover } else { theme.text_faint }),
            )
            .tooltip(kit::tooltip(if stop { "Stop" } else { "Send" }))
            .when(ready, |b| b.cursor_pointer().hover(|s| s.opacity(0.85)))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !stop {
                    return this.send_bar(window, cx);
                }
                if let Some(id) = this.orchestrator.chat_id.clone() {
                    this.workspace.update(cx, |w, _| w.core().interrupt(&id));
                }
                cx.notify();
            }));
        let bar = div()
            .id("orchestrator-bar")
            .flex()
            .items_center()
            .gap_1()
            .w(px(PANEL_WIDTH))
            .h(px(BAR_HEIGHT))
            .flex_none()
            .pl(px(10.))
            .pr(px(8.))
            .child(
                div()
                    .id("orch-bar-orb")
                    .flex_none()
                    .cursor_pointer()
                    .rounded_full()
                    .hover(|s| s.opacity(0.8))
                    .tooltip(kit::tooltip("Open the full chat"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show_full_chat(true, window, cx)),
                    )
                    .child(self.orchestrator.orb.draw(ORB, is_light(theme))),
            )
            .child(middle)
            .children(model)
            .child(mic)
            .child(act);
        bar.into_any_element()
    }

    /// Which model answers; a press shows the same picker as in chats.
    fn render_bar_model(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.orchestrator.view.clone()?;
        let (agent, chip) = view.read(cx).chosen_model()?;
        let open = view.read(cx).is_model_picker_open();
        let hover = theme.bg_hover;
        let effort = chip.effort.as_deref().map(bhippi_ui::composer::effort_label);
        let about = [Some(chip.provider_name.to_string()), Some(chip.model.clone()), effort]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        Some(
            div()
                .id("orch-bar-model")
                .occlude()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .h(px(28.))
                .max_w(px(132.))
                .px(px(8.))
                .rounded_full()
                .cursor_pointer()
                .when(open, |b| b.bg(theme.bg_active))
                .when(!open, |b| b.hover(move |s| s.bg(hover)))
                .text_size(px(12.))
                .text_color(if chip.unavailable { theme.danger } else { theme.text_muted })
                .child(bhippi_ui::chat_view::provider_mark(&agent, 14., theme))
                .child(div().min_w_0().ellipsis().child(chip.model))
                .child(icon(Icon::ChevronDown).size(px(11.)).text_color(theme.text_faint))
                .when(!open, |b| b.tooltip(kit::tooltip(format!("{about}: choose another model"))))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        view.update(cx, |view, cx| view.toggle_model_picker(event, window, cx));
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    /// The card under the bar: a review to answer, what is going on, or the
    /// short answer. `None` when there is nothing to say.
    pub(super) fn render_answer_card(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let body = match self.run_prompt(cx) {
            Some(prompt) => Self::review_card(prompt, theme, cx),
            None => {
                let exchange = self.exchange(cx)?;
                if self.orchestrator.seen.as_deref() == Some(exchange.id.as_str()) {
                    return None;
                }
                self.exchange_card(exchange, theme, cx)
            }
        };
        let card = body
            .w(px(PANEL_WIDTH))
            .flex_none()
            .px(px(16.))
            .pt(px(12.))
            .pb(px(16.))
            .border_t_1()
            .border_color(theme.border);
        Some(card.into_any_element())
    }

    fn review_card(prompt: ApprovalPrompt, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let id = prompt.id;
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon(Icon::AlertTriangle).size(px(16.)).text_color(theme.warn))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(prompt.title),
            );
        let detail = div()
            .line_clamp(4)
            .text_size(px(13.))
            .text_color(theme.text_muted)
            .child(prompt.detail);
        let yes_no = prompt.kind == bhippi_mcp::approvals::DELETE_CHAT;
        let (deny_label, allow_label) =
            if yes_no { ("No", "Yes, delete") } else { ("Deny", "Allow once") };
        let deny = kit::outline_button("orch-deny", None, deny_label, theme).on_click(
            cx.listener(move |this, _, _, cx| this.answer_approval(id, ApprovalAnswer::Deny, cx)),
        );
        let allow = kit::outline_button("orch-allow", None, allow_label, theme)
            .bg(theme.text)
            .text_color(theme.popover)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.answer_approval(id, ApprovalAnswer::Once, cx)
            }));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(title)
            .child(detail)
            .child(div().flex().justify_end().gap_2().child(deny).child(allow))
    }

    fn exchange_card(
        &self,
        exchange: Exchange,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let live = self.orchestrator.view.as_ref().and_then(|v| {
            let transcript = v.read(cx).transcript();
            live_status(transcript.items(), transcript.status())
        });
        // "Thinking" is odd next to words already appearing.
        let speaking = !exchange.answer.is_empty();
        let words = live.as_ref().map(|l| match l.kind {
            LiveKind::Thinking if speaking => "Working on it".to_string(),
            _ => l.text.clone(),
        });
        let failed = self.run_status(cx) == ChatStatus::Error;
        let seen = exchange.id;
        let row = || div().flex().items_center().gap_2().text_size(px(13.));
        let asked = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(20.))
            .text_size(px(12.))
            .text_color(theme.text_faint)
            .child(div().flex_1().min_w_0().ellipsis().child(exchange.asked))
            .child(
                kit::icon_button_sm("orch-answer-close", Icon::Close, theme)
                    .tooltip(kit::tooltip("Hide"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.orchestrator.seen = Some(seen.clone());
                        cx.notify();
                    })),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(asked)
            .when(!exchange.answer.is_empty(), |card| {
                card.child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(22.))
                        .child(SharedString::from(exchange.answer)),
                )
            })
            .when_some(live, |card, live| {
                let waits = live.kind == LiveKind::Waiting;
                let tint = if waits { theme.warn } else { theme.accent_green };
                card.child(
                    row()
                        .text_color(theme.text_muted)
                        .child(div().flex_none().size(px(6.)).rounded_full().bg(tint))
                        .child(div().min_w_0().ellipsis().children(words)),
                )
            })
            .when(failed, |card| {
                card.child(
                    row()
                        .text_color(theme.danger)
                        .child(icon(Icon::AlertCircle).size(px(14.)).text_color(theme.danger))
                        .child("It stopped with an error. The full chat says why."),
                )
            })
            .when(exchange.more, |card| {
                card.child(
                    row()
                        .id("orch-more")
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.8))
                        .child("Show the full answer")
                        .child(icon(Icon::ArrowRight).size(px(13.)).text_color(theme.text_muted))
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.show_full_chat(true, window, cx)
                            }),
                        ),
                )
            })
    }
}

/// The theme's surfaces are light.
pub(super) fn is_light(theme: &Theme) -> bool {
    theme.popover.r + theme.popover.g + theme.popover.b > 1.5
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::AgentEvent;
    use bhippi_ui::Transcript;

    use super::*;

    fn said(events: &[(&str, &str)]) -> Option<Exchange> {
        let events: Vec<AgentEvent> = events
            .iter()
            .enumerate()
            .map(|(i, (who, text))| {
                let (message_id, text) = (format!("m{i}"), text.to_string());
                match *who {
                    "user" => AgentEvent::UserMessage { message_id, text, files: Vec::new() },
                    _ => AgentEvent::MessageDone { message_id, text },
                }
            })
            .collect();
        latest_exchange(Transcript::from_events(&events).items())
    }

    #[test]
    fn the_card_tells_the_newest_exchange_only() {
        assert_eq!(said(&[]), None);
        let e = said(&[("user", "old"), ("bot", "Old answer."), ("user", "turn on\n dark mode")])
            .unwrap();
        assert_eq!((e.asked.as_str(), e.answer.as_str(), e.more), ("turn on dark mode", "", false));
        let e = said(&[("user", "hi"), ("bot", "Opening Settings."), ("bot", "Dark mode is on.")])
            .unwrap();
        assert_eq!((e.answer.as_str(), e.more), ("Dark mode is on.", false));
    }

    #[test]
    fn long_answers_are_short_on_the_card_and_whole_in_the_chat() {
        let (short, more) = short_answer("<say>All three are done.</say>\n\n- a\n- b", true);
        assert_eq!((short.as_str(), more), ("All three are done.", true));
        assert_eq!(short_answer("<say>Done.</say>", true), ("Done.".into(), false));
        let long = "This is one sentence of eight words here. ".repeat(20);
        let (short, more) = short_answer(&long, true);
        assert!(more && spoken::word_count(&short) < 60, "{short}");
        // Still being written: short, and nothing offered yet.
        let (short, more) = short_answer(&long, false);
        assert!(!more && spoken::word_count(&short) <= CARD_WORDS, "{short}");
        assert_eq!(short_answer("", false), (String::new(), false));
    }
}
