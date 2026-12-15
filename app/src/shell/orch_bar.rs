//! The Orchestrator's bar (plan `docs/orchestrator-plan.md`): the small
//! thing you talk to. An orb, one line to type in, the microphone, and
//! Send (Stop while it works); a card next to it with what it is doing and
//! its short answer. The full chat is one click away (see
//! [`super::orchestrator`]).

use bhippi_mcp::approvals::{ApprovalAnswer, ApprovalPrompt};
use bhippi_protocol::{BhippiCommand, ChatStatus, spoken};
use bhippi_ui::chat_view::turns::{LiveKind, live_status};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Ellipsis as _};
use bhippi_ui::theme::Theme;
use bhippi_ui::transcript::TranscriptItem;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, AppContext as _, Context, FontWeight, Rgba, SharedString, Window,
    WindowControlArea, div, prelude::*, px, rgba,
};

use super::Shell;
use super::bubble::shape;
use super::orchestrator::PANEL_WIDTH;

const BAR_HEIGHT: f32 = 48.;
const CARD_RADIUS: f32 = 16.;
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
        cx.subscribe_in(&input, window, |this, _, event, _, cx| match event {
            TextInputEvent::Submit(_) => this.send_bar(cx),
            TextInputEvent::Changed => cx.notify(),
            TextInputEvent::PasteImage { .. } => {}
        })
        .detach();
        self.orchestrator.bar_input = Some(input);
    }

    /// Sends what the bar holds. While a turn runs it redirects it.
    fn send_bar(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.orchestrator.bar_input.clone() else { return };
        let text = input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        input.update(cx, |input, cx| input.clear(cx));
        self.orchestrator.notice = None;
        let command = bhippi_protocol::parse_slash(&text)
            .and_then(|(name, args)| Some((BhippiCommand::parse(name)?, args.to_string())));
        match (command, self.orchestrator.chat_id.clone()) {
            (Some((command, args)), Some(chat)) => {
                self.run_orchestrator_command(&chat, command, &args, cx);
            }
            _ => self.send_to_orchestrator(&text, cx),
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

    /// The bar. `tint` and `glow` (0 to 1) are the run's state on the orb.
    pub(super) fn render_bar(
        &mut self,
        tint: Rgba,
        glow: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mic_on = self.orchestrator.listening;
        let status = self.run_status(cx);
        let busy = working(status);
        // Amber when it needs you, alive and green while it works.
        let tint = if self.voice.mic_live || self.voice.dictating {
            tint
        } else if status == ChatStatus::Waiting || self.run_prompt(cx).is_some() {
            theme.warn
        } else if busy {
            theme.accent_green
        } else {
            tint
        };
        let typed =
            self.orchestrator.bar_input.as_ref().is_some_and(|i| !i.read(cx).text().is_empty());
        if let Some(input) = &self.orchestrator.bar_input {
            let hint = if busy { HINT_WORKING } else { HINT };
            input.update(cx, |input, cx| input.set_placeholder(hint, cx));
        }
        let middle = if mic_on {
            div().flex_1().flex().justify_center().child(self.render_waveform()).into_any_element()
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
        let chat = kit::icon_button("orch-bar-chat", Icon::Message, false, theme)
            .occlude()
            .tooltip(kit::tooltip("Show the full chat"))
            .on_click(cx.listener(|this, _, window, cx| this.show_full_chat(true, window, cx)));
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
            .on_click(cx.listener(move |this, _, _, cx| {
                if !stop {
                    return this.send_bar(cx);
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
            .px(px(8.))
            .rounded_full()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.window_border)
            .text_color(theme.text)
            // Drag it anywhere; it stays there.
            .window_control_area(WindowControlArea::Drag)
            .child(orb(tint, glow))
            .child(middle)
            .child(mic)
            .child(chat)
            .child(act);
        shape(bar, f32::INFINITY, theme.popover).into_any_element()
    }

    /// The card by the bar: a review to answer, what is going on, or the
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
            .p(px(14.))
            .rounded(px(CARD_RADIUS))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.window_border)
            .text_color(theme.text);
        Some(shape(card, CARD_RADIUS, theme.popover).into_any_element())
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
        let deny = kit::outline_button("orch-deny", None, "Deny", theme).on_click(
            cx.listener(move |this, _, _, cx| this.answer_approval(id, ApprovalAnswer::Deny, cx)),
        );
        let allow = kit::outline_button("orch-allow", None, "Allow once", theme)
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

/// The orb: a lit ball in the run's colour with a soft ring that breathes
/// while it works.
fn orb(tint: Rgba, glow: f32) -> impl IntoElement {
    let with = |a: f32| Rgba { a, ..tint };
    let lift = |c: f32| c + (1. - c) * 0.55;
    let light = Rgba { r: lift(tint.r), g: lift(tint.g), b: lift(tint.b), a: 1. };
    let shine = div()
        .absolute()
        .top(px(4.))
        .left(px(5.))
        .w(px(8.))
        .h(px(5.))
        .rounded_full()
        .bg(rgba(0xffffff66));
    div()
        .flex_none()
        .size(px(32.))
        .mr_1()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(with(0.22 * glow))
        .child(
            div()
                .relative()
                .size(px(22.))
                .rounded_full()
                .bg(gpui::linear_gradient(
                    160.,
                    gpui::linear_color_stop(light, 0.),
                    gpui::linear_color_stop(with(1.), 0.85),
                ))
                .child(shine),
        )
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
