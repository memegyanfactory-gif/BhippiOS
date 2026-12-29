//! What the harness did by itself (docs/harness-plan.md H1), in the chat.
//!
//! Most notices are one quiet line (a retry, a fallback, a loop). Three ask
//! the user for something and are a small card with icon buttons in one
//! pill: a silent turn (Stop / Resend), a sign-in that ran out (Resume) and
//! a turn cut off by a crash (Run again).

use bhippi_protocol::HarnessNotice;
use bhippi_protocol::qp::QpEnd;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px, relative};

use super::{ChatView, ChatViewEvent, emit_send};
use crate::icons::{Icon, icon};
use crate::kit::{icon_button_sm, tooltip};
use crate::theme::{RADIUS, RADIUS_LG, TEXT_META, Theme};
use crate::transcript::TranscriptItem;

/// What a card's button does.
#[derive(Clone, Copy)]
enum Action {
    Stop,
    Resend,
    RunAgain,
}

impl ChatView {
    pub(super) fn render_harness(
        &self,
        notice: &HarnessNotice,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Old cards (a later request was sent since) keep no buttons.
        let latest = !self
            .transcript
            .items()
            .iter()
            .skip(ix + 1)
            .any(|item| matches!(item, TranscriptItem::User(_)));
        let busy = self.busy() || !latest;
        let (glyph, title, actions): (Icon, &str, Vec<(Action, Icon, &str)>) = match notice {
            HarnessNotice::Stalled { .. } if self.busy() && latest => (
                Icon::Pause,
                "The agent has gone quiet",
                vec![
                    (Action::Stop, Icon::Stop, "Stop the turn"),
                    (Action::Resend, Icon::Refresh, "Stop and send the request again"),
                ],
            ),
            HarnessNotice::SignInNeeded { .. } => (
                Icon::Key,
                "Sign-in needed",
                if busy {
                    Vec::new()
                } else {
                    vec![(Action::RunAgain, Icon::Play, "Resume: send the request again")]
                },
            ),
            HarnessNotice::CutOff { .. } => (
                Icon::AlertTriangle,
                "Turn cut off",
                if busy {
                    Vec::new()
                } else {
                    vec![(Action::RunAgain, Icon::Refresh, "Run this request again")]
                },
            ),
            _ => return quiet_line(notice, theme).into_any_element(),
        };
        let has_actions = !actions.is_empty();
        let mut pill = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg);
        for (n, (action, glyph, tip)) in actions.into_iter().enumerate() {
            let message_id = match notice {
                HarnessNotice::CutOff { message_id } => message_id.clone(),
                _ => None,
            };
            pill = pill.child(
                icon_button_sm(SharedString::from(format!("harness-{ix}-{n}")), glyph, theme)
                    .tooltip(tooltip(tip))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.harness_action(action, message_id.as_deref(), cx);
                    })),
            );
        }
        div()
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .px_3()
            .py_2()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .text_size(px(14.))
            .line_height(relative(1.5))
            .child(div().flex_none().child(icon(glyph).text_color(theme.warn)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(title.to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(notice.text()),
                    ),
            )
            .when(has_actions, |card| card.child(pill))
            .into_any_element()
    }

    fn harness_action(&mut self, action: Action, message_id: Option<&str>, cx: &mut Context<Self>) {
        match action {
            Action::Stop => cx.emit(ChatViewEvent::Interrupt),
            Action::Resend => {
                // The stopped turn's request goes again right after it ends.
                if let Some(text) = self.last_user_text() {
                    cx.emit(ChatViewEvent::Interrupt);
                    emit_send(text, Vec::new(), cx);
                    self.following = true;
                }
            }
            Action::RunAgain => {
                let named = message_id.and_then(|id| {
                    self.transcript.items().iter().find_map(|item| match item {
                        TranscriptItem::User(m) if m.message_id == id => Some(m.text.clone()),
                        _ => None,
                    })
                });
                if let Some(text) = named.or_else(|| self.last_user_text()) {
                    self.retry(text, cx);
                }
            }
        }
        cx.notify();
    }
}

/// One muted line with a small icon: the harness kept the turn going.
fn quiet_line(notice: &HarnessNotice, theme: &Theme) -> impl IntoElement {
    let glyph = match notice {
        HarnessNotice::Retrying { .. } => Icon::Refresh,
        HarnessNotice::FellBack { .. } => Icon::Switch,
        HarnessNotice::Loop { .. } => Icon::Rotate,
        HarnessNotice::TimeLimit { .. } => Icon::Stop,
        HarnessNotice::QualityPass { end: QpEnd::Finished | QpEnd::Met, .. } => Icon::CircleCheck,
        HarnessNotice::QualityPass { .. } => Icon::Pause,
        HarnessNotice::Compact { .. } => Icon::FoldVertical,
        _ => Icon::Info,
    };
    div()
        .flex()
        .items_start()
        .gap_2()
        .w_full()
        .px_3()
        .py(px(4.))
        .text_size(px(TEXT_META))
        .line_height(relative(1.5))
        .text_color(theme.text_muted)
        .child(div().flex_none().pt(px(1.)).child(icon(glyph).text_color(theme.text_faint)))
        .child(div().flex_1().min_w_0().child(notice.text()))
}
