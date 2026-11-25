//! Mission Control: every chat across every project at a glance.

use bhippi_protocol::{Chat, ChatStatus};
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::{RADIUS, TEXT_META, TEXT_UI, Theme};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::sidebar::status_dot;
use super::{OpenMode, Workspace};

impl Workspace {
    pub(super) fn render_overview(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        // Chats that need the user first, then running, then the rest; newest first within each.
        let mut chats: Vec<&Chat> = self.chats.iter().collect();
        chats.sort_by_key(|c| (rank(c.status), std::cmp::Reverse(c.updated_at)));

        let running = self.chats.iter().filter(|c| c.status == ChatStatus::Running).count();
        let queued = self.chats.iter().filter(|c| c.status == ChatStatus::Queued).count();
        let waiting = self.chats.iter().filter(|c| c.status == ChatStatus::Waiting).count();
        let summary = format!(
            "{} chats across {} projects · {running} running · {queued} queued · {waiting} waiting for you",
            self.chats.len(),
            self.projects.len()
        );

        let mut grid = div().flex().flex_wrap().gap_3();
        for chat in chats {
            grid = grid.child(self.render_card(chat, theme, cx));
        }
        if self.chats.is_empty() {
            grid = grid.child(super::diff_pane::empty_state(
                Icon::Grid,
                "No chats yet",
                "Press New in the sidebar to start one.",
                theme,
            ));
        }

        div()
            .id("mission-control")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px_8()
            .py_6()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Mission Control"),
                    )
                    .child(
                        div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(summary),
                    ),
            )
            .child(grid)
            .into_any_element()
    }

    fn render_card(&self, chat: &Chat, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let project = self
            .projects
            .iter()
            .find(|p| p.id == chat.project_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let line = self
            .activity
            .get(&chat.id)
            .and_then(|a| a.last_line.clone())
            .unwrap_or_else(|| "Nothing yet".to_string());
        let id = chat.id.clone();
        let hover_border = theme.text_faint;
        let needs_you = chat.status == ChatStatus::Waiting;

        div()
            .id(SharedString::from(format!("card-{}", chat.id)))
            .flex()
            .flex_col()
            .gap_2()
            .w(px(300.))
            .p_4()
            .rounded(px(RADIUS))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(if needs_you { theme.warn } else { theme.border })
            .cursor_pointer()
            .hover(move |s| s.border_color(hover_border))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode =
                    if event.modifiers().control { OpenMode::Split } else { OpenMode::Replace };
                this.open_chat(&id, mode, window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(status_dot(chat.status, theme))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(chat.display_name().to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(chat.status.label()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(div().min_w_0().truncate().child(project))
                    .child("·")
                    .child(div().flex_none().child(self.agent_name(&chat.agent_id))),
            )
            .child(
                div()
                    // Two lines of the last activity.
                    .h(px(40.))
                    .overflow_hidden()
                    .text_size(px(TEXT_UI))
                    .line_height(px(20.))
                    .text_color(theme.text)
                    .child(line),
            )
    }
}

fn rank(status: ChatStatus) -> u8 {
    match status {
        ChatStatus::Waiting => 0,
        ChatStatus::Error => 1,
        ChatStatus::Running => 2,
        ChatStatus::Queued => 3,
        ChatStatus::Done => 4,
        ChatStatus::Idle => 5,
    }
}
