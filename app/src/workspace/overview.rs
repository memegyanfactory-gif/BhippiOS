//! Mission Control: every chat across every project at a glance.

use bhippi_protocol::{Chat, ChatStatus};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::status::Dot;
use bhippi_ui::theme::{RADIUS, TEXT_META, TEXT_UI, Theme};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::sidebar::status_dot;
use super::{OpenMode, Workspace};

impl Workspace {
    pub(super) fn render_overview(
        &self,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
            grid = grid.child(self.render_card(chat, theme, window, cx));
        }
        if self.chats.is_empty() {
            grid = grid.child(crate::empty_states::render(
                crate::empty_states::EmptyKind::NoMission,
                theme,
                cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)),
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

    fn render_card(
        &self,
        chat: &Chat,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
        let dot = self.chat_dot(chat);
        let avatar = self.project_avatar(&chat.project_id);
        // Sub-chats name their parent.
        let parent = chat
            .parent_chat_id
            .as_deref()
            .filter(|_| chat.origin.is_subchat())
            .and_then(|p| self.chats.iter().find(|c| c.id == p))
            .map(|p| p.display_name().to_string());

        div()
            .id(SharedString::from(format!("card-{}", chat.id)))
            .flex()
            .flex_col()
            .gap_2()
            .w(px(300.))
            .max_w_full()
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
                    .child(status_dot(dot, theme, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .font_weight(FontWeight::MEDIUM)
                            .child(chat.display_name().to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(if dot == Dot::Done {
                                theme.accent_green
                            } else {
                                theme.text_muted
                            })
                            .child(if dot == Dot::Done { "Done" } else { chat.status.label() }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .items_center()
                    .child(
                        div()
                            .flex_none()
                            .mr(px(2.))
                            .child(bhippi_ui::avatars::avatar(&avatar, 16.)),
                    )
                    .child(div().min_w_0().ellipsis().child(project))
                    .child("·")
                    .child(div().flex_none().child(self.agent_name(&chat.agent_id)))
                    .when_some(parent, |row, parent| {
                        row.child("·").child(
                            div()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    icon(Icon::Branch).size(px(12.)).text_color(theme.text_faint),
                                )
                                .child(div().min_w_0().ellipsis().child(format!("under {parent}"))),
                        )
                    }),
            )
            .child(
                div()
                    // Two lines of the last activity, then "…".
                    .text_ellipsis()
                    .line_clamp(2)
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
