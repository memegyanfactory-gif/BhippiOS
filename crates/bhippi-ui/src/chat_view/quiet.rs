//! A chat tile that is not in focus (the owner's mix, `docs/ui-mix-plan.md`
//! M2): beside other chats, only the chat in focus keeps its composer. The
//! others end in one quiet line that says how the chat stands ("Finished",
//! "Needs you") and when it last did something. A click anywhere on the
//! tile focuses it and brings the composer back.
//!
//! While a turn runs the live status line already says what the agent is
//! doing, so the quiet line only shows when that one does not.

use bhippi_protocol::ChatStatus;
use gpui::{Context, FontWeight, IntoElement, Rgba, Window, div, prelude::*, px};

use super::message_actions::relative_time;
use super::{COLUMN_WIDTH, ChatView};
use crate::status::Dot;
use crate::theme::{SPACE_MD, SPACE_SM, SPACE_XL, TEXT_META, Theme};

/// Height of the quiet line with the space under it.
pub const QUIET_LINE_H: f32 = 36.;

/// What the quiet line says for a chat in this state, and its dot. `empty`:
/// nothing was ever said in the chat.
pub fn quiet_words(status: ChatStatus, empty: bool) -> (Dot, &'static str) {
    match status {
        ChatStatus::Waiting => (Dot::Waiting, "Needs you"),
        ChatStatus::Error => (Dot::Failed, "Stopped with an error"),
        ChatStatus::Running | ChatStatus::Queued => (Dot::Working, "Working"),
        ChatStatus::Done | ChatStatus::Idle if empty => (Dot::Idle, "New chat"),
        ChatStatus::Done | ChatStatus::Idle => (Dot::Idle, "Finished"),
    }
}

impl ChatView {
    /// Another chat beside this one has the focus: the composer gives way
    /// to the quiet line (unless something typed here still waits).
    pub fn set_quiet(&mut self, quiet: bool, cx: &mut Context<Self>) {
        if self.quiet != quiet {
            self.quiet = quiet;
            cx.notify();
        }
    }

    /// A tile out of focus beside others: its background steps back.
    pub fn set_dimmed(&mut self, dimmed: bool, cx: &mut Context<Self>) {
        if self.dimmed != dimmed {
            self.dimmed = dimmed;
            cx.notify();
        }
    }

    /// Whether the chat is kept on top (the header menu shows it).
    pub fn set_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        if self.pinned != pinned {
            self.pinned = pinned;
            cx.notify();
        }
    }

    /// The view's background.
    pub(crate) fn surface(&self, theme: &Theme) -> Rgba {
        if self.dimmed { crate::theme::tile_rest(theme) } else { theme.bg }
    }

    /// The composer is put away right now: quiet, and nothing of the user's
    /// is in it (a draft, files, a dictation under way).
    pub fn composer_hidden(&self, cx: &gpui::App) -> bool {
        self.quiet
            && !self.picker_open
            && !self.mode_menu_open
            && !self.qp.menu_open()
            && !self.is_dictating()
            && self.attachments().is_empty()
            && self.input.read(cx).text().trim().is_empty()
    }

    /// A chat nobody has written in yet, beside the chat in focus: a calm
    /// placeholder instead of the whole home screen. A click brings the
    /// tile into focus, and the home screen with its message box comes back.
    pub(super) fn render_quiet_home(&self, theme: &Theme) -> gpui::AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(SPACE_SM))
            .px(px(SPACE_XL))
            .child(
                crate::icons::icon(crate::icons::Icon::Message)
                    .size(px(20.))
                    .text_color(theme.text_faint),
            )
            .child(
                div()
                    .text_size(px(crate::theme::TEXT_UI))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child("Empty chat"),
            )
            .child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child("Click to write the first message"),
            )
            .into_any_element()
    }

    /// The quiet line: the chat's state at the left, when it last did
    /// something at the right. `live_shown`: the live status line is on
    /// screen and already says it, so this is only the space under it.
    pub(super) fn render_quiet_line(
        &self,
        live_shown: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let row = div().flex().flex_none().justify_center().w_full().px(px(self.side_pad()));
        if live_shown {
            return row.h(px(SPACE_MD));
        }
        let (dot, words) = quiet_words(self.transcript.status(), self.transcript.is_empty());
        // What it waits for, so the question can be read without opening it.
        let asks = (dot == Dot::Waiting)
            .then(|| self.tile_state().ask)
            .flatten()
            .map(|ask| format!("Needs you: {}", ask.words));
        let color = dot.color(theme);
        let when = self
            .actions
            .last_at()
            .map(|at| relative_time(at, bhippi_protocol::now_ms(), self.utc_offset));
        row.h(px(QUIET_LINE_H)).pb(px(SPACE_SM)).child(
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .w_full()
                .max_w(px(COLUMN_WIDTH))
                .text_size(px(TEXT_META))
                .when(color.is_some(), |line| {
                    line.child(crate::status::dot(dot, 6., false, theme, window, cx))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(dot == Dot::Waiting, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .text_color(match dot {
                            Dot::Waiting | Dot::Failed => color.unwrap_or(theme.text_muted),
                            _ => theme.text_muted,
                        })
                        .child(asks.unwrap_or_else(|| words.to_string())),
                )
                .child(div().flex_1())
                .children(
                    when.map(|when| div().flex_none().text_color(theme.text_faint).child(when)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quiet_line_says_how_the_chat_stands() {
        assert_eq!(quiet_words(ChatStatus::Waiting, false), (Dot::Waiting, "Needs you"));
        assert_eq!(quiet_words(ChatStatus::Error, false), (Dot::Failed, "Stopped with an error"));
        assert_eq!(quiet_words(ChatStatus::Idle, false), (Dot::Idle, "Finished"));
        assert_eq!(quiet_words(ChatStatus::Done, false), (Dot::Idle, "Finished"));
        assert_eq!(quiet_words(ChatStatus::Idle, true), (Dot::Idle, "New chat"));
        assert_eq!(quiet_words(ChatStatus::Running, false).1, "Working");
    }
}
