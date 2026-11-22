use bhippi_protocol::{Chat, ChatStatus, Project};
use bhippi_store::Store;
use gpui::{
    AnyElement, Context, FontWeight, PathPromptOptions, Rgba, SharedString, Window, div,
    prelude::*, px,
};

use crate::theme::{FONT_SERIF, FONT_UI, Theme};

const DEFAULT_AGENT: &str = "claude";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneTab {
    Files,
    Terminal,
    Browser,
    Context,
}

impl PaneTab {
    const ALL: [Self; 4] = [Self::Files, Self::Terminal, Self::Browser, Self::Context];

    const fn label(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Terminal => "Terminal",
            Self::Browser => "Browser",
            Self::Context => "Context",
        }
    }
}

/// The project workspace: sidebar, chat area, side pane.
pub struct Workspace {
    store: Store,
    projects: Vec<Project>,
    chats: Vec<Chat>,
    active_chat: Option<String>,
    pane_tab: PaneTab,
    /// Project whose removal is awaiting confirmation.
    confirm_remove: Option<String>,
    error: Option<SharedString>,
}

impl Workspace {
    pub fn new(store: Store) -> Self {
        let mut this = Self {
            store,
            projects: Vec::new(),
            chats: Vec::new(),
            active_chat: None,
            pane_tab: PaneTab::Files,
            confirm_remove: None,
            error: None,
        };
        this.reload();
        this
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    pub fn chats(&self) -> &[Chat] {
        &self.chats
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|message| message.as_ref())
    }

    /// Records a failed action so the UI shows it instead of dropping it.
    fn attempt<T>(&mut self, result: bhippi_store::Result<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(err) => {
                self.error = Some(err.to_string().into());
                None
            }
        }
    }

    fn reload(&mut self) {
        let projects = self.store.list_projects();
        if let Some(projects) = self.attempt(projects) {
            self.projects = projects;
        }
        let chats = self.store.list_chats();
        if let Some(chats) = self.attempt(chats) {
            self.chats = chats;
        }
        let still_there =
            self.active_chat.as_ref().is_some_and(|id| self.chats.iter().any(|c| &c.id == id));
        if !still_there {
            self.active_chat = self.chats.last().map(|c| c.id.clone());
        }
    }

    pub fn add_project(&mut self, path: &str) -> Option<Project> {
        let result = self.store.add_project(path);
        let project = self.attempt(result);
        self.reload();
        project
    }

    pub fn create_chat(&mut self, project_id: &str) -> Option<Chat> {
        let result = self.store.create_chat(project_id, DEFAULT_AGENT);
        let chat = self.attempt(result);
        self.reload();
        if let Some(chat) = &chat {
            self.active_chat = Some(chat.id.clone());
        }
        chat
    }

    pub fn archive_chat(&mut self, chat_id: &str) {
        let result = self.store.archive_chat(chat_id);
        self.attempt(result);
        self.reload();
    }

    pub fn remove_project(&mut self, project_id: &str) {
        let result = self.store.remove_project(project_id);
        self.attempt(result);
        self.confirm_remove = None;
        self.reload();
    }

    fn prompt_add_project(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add project".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                this.add_project(&path.to_string_lossy());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());

        div()
            .relative()
            .flex()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .child(self.render_sidebar(&theme, cx))
            .child(self.render_chat_area(&theme))
            .child(self.render_side_pane(&theme, cx))
            .children(self.render_error(&theme, cx))
    }
}

impl Workspace {
    fn render_sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
                        .on_click(cx.listener(|this, _, _, cx| this.prompt_add_project(cx))),
                ),
            )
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
                cx.listener(move |this, _, _, cx| {
                    this.create_chat(&id_for_new);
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
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_project(&project_id);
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
        let active = self.active_chat.as_deref() == Some(chat.id.as_str());
        let group: SharedString = format!("chat-{}", chat.id).into();
        let id_for_select = chat.id.clone();
        let id_for_archive = chat.id.clone();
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
            .when(!active, |s| s.hover(move |s| s.bg(hover_bg)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_chat = Some(id_for_select.clone());
                cx.notify();
            }))
            .child(status_dot(chat.status, theme))
            .child(div().flex_1().min_w_0().truncate().child(chat.display_name().to_string()))
            .child(
                icon_button(format!("archive-{}", chat.id), "×", theme)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The row's own click handler must not also select the chat being archived.
                        cx.stop_propagation();
                        this.archive_chat(&id_for_archive);
                        cx.notify();
                    })),
            )
    }

    fn render_chat_area(&self, theme: &Theme) -> impl IntoElement {
        let chat = self.active_chat.as_ref().and_then(|id| self.chats.iter().find(|c| &c.id == id));
        let project = chat.and_then(|c| self.projects.iter().find(|p| p.id == c.project_id));

        let header = match chat {
            Some(chat) => div()
                .flex()
                .items_center()
                .gap_2()
                .child(status_dot(chat.status, theme))
                .child(div().font_weight(FontWeight::MEDIUM).child(chat.display_name().to_string()))
                .child(div().text_color(theme.text_faint).child("·"))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.text_muted)
                        .child(project.map(|p| p.name.clone()).unwrap_or_default()),
                ),
            None => div().text_size(px(13.)).text_color(theme.text_muted).child("No chat selected"),
        };

        let (title, hint) = match chat {
            Some(chat) => (
                chat.planet_name.clone(),
                "Agents are not connected yet. Chatting arrives in Phase 1.",
            ),
            None => (
                "Welcome to Bhippi OS".to_string(),
                "Add a project, then press + next to it to open a chat.",
            ),
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(48.))
                    .px_5()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(header),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .px_6()
                    .child(div().font_family(FONT_SERIF).text_size(px(24.)).child(title))
                    .child(div().text_color(theme.text_muted).child(hint)),
            )
            .child(
                div().flex_none().px_6().pb_5().child(
                    div()
                        .flex()
                        .items_center()
                        .mx_auto()
                        .max_w(px(768.))
                        .h(px(52.))
                        .px_4()
                        .rounded(px(14.))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border)
                        .text_color(theme.text_faint)
                        .child("Message an agent (available in Phase 1)"),
                ),
            )
    }

    fn render_side_pane(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(48.))
            .px_3()
            .border_b_1()
            .border_color(theme.border);

        for tab in PaneTab::ALL {
            let selected = self.pane_tab == tab;
            let hover_bg = theme.bg_hover;
            tabs = tabs.child(
                div()
                    .id(tab.label())
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px_2p5()
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(theme.bg_active))
                    .when(!selected, |s| {
                        s.text_color(theme.text_muted).hover(move |s| s.bg(hover_bg))
                    })
                    .child(tab.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pane_tab = tab;
                        cx.notify();
                    })),
            );
        }

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(320.))
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .child(tabs)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child(format!("{} pane arrives in Phase 5.", self.pane_tab.label())),
            )
    }

    fn render_error(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = self.error.clone()?;
        Some(
            div()
                .absolute()
                .bottom_4()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_2()
                        .rounded(px(10.))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .text_size(px(13.))
                        .child(div().text_color(theme.danger).child(message))
                        .child(icon_button("dismiss-error", "×", theme).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            },
                        ))),
                )
                .into_any_element(),
        )
    }
}

fn status_dot(status: ChatStatus, theme: &Theme) -> impl IntoElement {
    let color = match status {
        ChatStatus::Idle => theme.text_faint,
        ChatStatus::Running => theme.accent,
        ChatStatus::Waiting => theme.warn,
        ChatStatus::Error => theme.danger,
        ChatStatus::Done => theme.success,
    };
    div().flex_none().size(px(8.)).rounded_full().bg(color)
}

fn icon_button(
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
