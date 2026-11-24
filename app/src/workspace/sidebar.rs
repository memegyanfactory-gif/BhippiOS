//! Sidebar: projects, chats, the agent picker.

use bhippi_protocol::{Chat, ChatStatus, Project};
use bhippi_ui::theme::Theme;
use gpui::{Context, FontWeight, Rgba, SharedString, div, prelude::*, px};

use super::{OpenMode, Workspace};

impl Workspace {
    pub(super) fn render_sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut nav = div().id("project-nav").flex_1().min_h_0().overflow_y_scroll().px_2().pb_2();

        if self.projects.is_empty() {
            nav = nav.child(
                div()
                    .px_2()
                    .py_6()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child("Add a project folder to start your first chat."),
            );
        }
        for project in &self.projects {
            nav = nav.child(self.render_project(project, theme, cx));
        }

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(256.))
            .h_full()
            .bg(theme.bg_sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(48.))
                    .px_4()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Bhippi OS"),
            )
            .child(
                div().px_3().pb_2().child(
                    div()
                        .id("add-project")
                        .flex()
                        .items_center()
                        .h(px(32.))
                        .px_3()
                        .rounded(px(6.))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .child("Add project")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.prompt_add_project(window, cx)),
                        ),
                ),
            )
            .child(self.render_overview_button(theme, cx))
            .child(self.render_agent_picker(theme, cx))
            .child(nav)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(44.))
                    .px_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(px(12.))
                    .text_color(theme.text_faint)
                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
            )
    }

    /// Opens Mission Control: every chat across every project at a glance.
    fn render_overview_button(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self
            .chats
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count();
        let waiting = self.chats.iter().filter(|c| c.status == ChatStatus::Waiting).count();
        let hover_bg = theme.bg_hover;
        let on = self.overview;
        div().px_3().pb_1().child(
            div()
                .id("overview")
                .flex()
                .items_center()
                .gap_2()
                .h(px(30.))
                .px_2()
                .rounded(px(6.))
                .text_size(px(13.))
                .cursor_pointer()
                .when(on, |s| s.bg(theme.bg_active))
                .when(!on, |s| s.hover(move |s| s.bg(hover_bg)))
                .child(div().flex_1().child("Mission Control"))
                .when(busy > 0, |s| {
                    s.child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.accent)
                            .child(format!("{busy} running")),
                    )
                })
                .when(waiting > 0, |s| {
                    s.child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.warn)
                            .child(format!("{waiting} need you")),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.set_overview(!on, cx))),
        )
    }

    /// "New chats use: <agent>" with a drop-down of every known agent.
    fn render_agent_picker(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let hover_bg = theme.bg_hover;
        let mut picker = div().px_3().pb_2().child(
            div()
                .id("agent-picker")
                .flex()
                .items_center()
                .gap_1()
                .h(px(28.))
                .px_2()
                .rounded(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .child(div().text_color(theme.text_faint).child("New chats use"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(self.agent_name(&self.default_agent)),
                )
                .child(div().text_color(theme.text_faint).child(if self.agent_menu_open {
                    "▴"
                } else {
                    "▾"
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.agent_menu_open = !this.agent_menu_open;
                    cx.notify();
                })),
        );

        if self.agent_menu_open {
            let mut menu = div()
                .mt_1()
                .p_1()
                .rounded(px(6.))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border)
                .text_size(px(12.));
            for agent in &self.agents {
                let installed = agent.install.is_some();
                let selected = agent.id == self.default_agent;
                let id = agent.id.clone();
                let note = match &agent.install {
                    Some(install) => install.version.clone().unwrap_or_default(),
                    None => "not installed".to_string(),
                };
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("agent-{}", agent.id)))
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(28.))
                        .px_2()
                        .rounded(px(4.))
                        .when(selected, |s| s.bg(theme.bg_active))
                        .when(installed, |s| {
                            s.cursor_pointer().hover(move |s| s.bg(hover_bg)).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.set_default_agent(&id);
                                    cx.notify();
                                },
                            ))
                        })
                        .when(!installed, |s| s.text_color(theme.text_faint))
                        .child(
                            div().flex_1().min_w_0().truncate().child(agent.display_name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(96.))
                                .truncate()
                                .text_color(theme.text_faint)
                                .child(note),
                        ),
                );
            }
            picker = picker.child(menu);
        }
        picker
    }

    fn render_project(
        &self,
        project: &Project,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let chats: Vec<&Chat> = self.chats.iter().filter(|c| c.project_id == project.id).collect();
        let group: SharedString = format!("project-{}", project.id).into();
        let id_for_new = project.id.clone();
        let id_for_remove = project.id.clone();

        let header = div()
            .group(group.clone())
            .flex()
            .items_center()
            .gap_1()
            .h(px(28.))
            .px_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child(project.name.to_uppercase()),
            )
            .child(
                icon_button(format!("remove-{}", project.id), "×", theme)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.confirm_remove = Some(id_for_remove.clone());
                        cx.notify();
                    })),
            )
            .child(icon_button(format!("new-chat-{}", project.id), "+", theme).on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    let mode =
                        if event.modifiers().control { OpenMode::Split } else { OpenMode::Replace };
                    this.create_chat(&id_for_new, mode, window, cx);
                    cx.notify();
                }),
            ));

        let mut section = div().mt_3().child(header);

        if self.confirm_remove.as_deref() == Some(project.id.as_str()) {
            section =
                section.child(self.render_remove_confirmation(project, chats.len(), theme, cx));
        }
        if chats.is_empty() {
            section = section.child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(theme.text_faint)
                    .child("No chats yet"),
            );
        }
        for chat in chats {
            section = section.child(self.render_chat_row(chat, theme, cx));
        }
        section
    }

    fn render_remove_confirmation(
        &self,
        project: &Project,
        chat_count: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let project_id = project.id.clone();
        let plural = if chat_count == 1 { "" } else { "s" };

        div()
            .mx_2()
            .mb_1()
            .p_2()
            .rounded(px(6.))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .child(div().text_color(theme.text_muted).child(format!(
                "Remove this project and its {chat_count} chat{plural} from Bhippi? Files on disk are not touched."
            )))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_1p5()
                    .mt_2()
                    .child(
                        small_button(format!("cancel-remove-{}", project.id), "Cancel", theme.text, theme)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_remove = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        small_button(
                            format!("confirm-remove-{}", project.id),
                            "Remove",
                            theme.danger,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.remove_project(&project_id, window, cx);
                            cx.notify();
                        })),
                    ),
            )
    }

    fn render_chat_row(
        &self,
        chat: &Chat,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (open, focused) = self.open_chats();
        let on_screen = open.contains(&chat.id);
        let active = focused.as_deref() == Some(chat.id.as_str());
        let group: SharedString = format!("chat-{}", chat.id).into();
        let id_for_select = chat.id.clone();
        let id_for_archive = chat.id.clone();
        let id_for_split = chat.id.clone();
        let hover_bg = theme.bg_hover;

        div()
            .id(SharedString::from(format!("chat-row-{}", chat.id)))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.))
            .pl_2()
            .pr_1()
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(px(13.))
            .when(active, |s| s.bg(theme.bg_active))
            .when(on_screen && !active, |s| s.bg(theme.bg_hover))
            .when(!on_screen, |s| s.hover(move |s| s.bg(hover_bg)))
            // Click shows the chat; Ctrl+click opens it beside the others.
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode =
                    if event.modifiers().control { OpenMode::Split } else { OpenMode::Replace };
                this.open_chat(&id_for_select, mode, window, cx);
                cx.notify();
            }))
            .child(status_dot(chat.status, theme))
            .child(div().flex_1().min_w_0().truncate().child(chat.display_name().to_string()))
            .when(chat.status == ChatStatus::Waiting, |row| {
                row.child(
                    div().flex_none().text_size(px(11.)).text_color(theme.warn).child("needs you"),
                )
            })
            .child(
                icon_button(format!("split-{}", chat.id), "⊞", theme)
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_chat(&id_for_split, OpenMode::Split, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                icon_button(format!("archive-{}", chat.id), "×", theme)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // The row's own click handler must not also open the chat being archived.
                        cx.stop_propagation();
                        this.archive_chat(&id_for_archive, window, cx);
                        cx.notify();
                    })),
            )
    }
}

pub(super) fn status_dot(status: ChatStatus, theme: &Theme) -> impl IntoElement {
    let color = match status {
        ChatStatus::Idle => theme.text_faint,
        ChatStatus::Queued => theme.text_muted,
        ChatStatus::Running => theme.accent,
        ChatStatus::Waiting => theme.warn,
        ChatStatus::Error => theme.danger,
        ChatStatus::Done => theme.success,
    };
    div().flex_none().size(px(8.)).rounded_full().bg(color)
}

pub(super) fn icon_button(
    id: impl Into<SharedString>,
    glyph: &'static str,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_bg = theme.bg_active;
    let hover_text = theme.text;
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(6.))
        .text_size(px(15.))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(hover_text))
        .child(glyph)
}

fn small_button(
    id: impl Into<SharedString>,
    label: &'static str,
    color: Rgba,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_bg = theme.bg_hover;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .h(px(24.))
        .px_2()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .text_color(color)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(label)
}
