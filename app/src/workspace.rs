use std::path::PathBuf;
use std::sync::PoisonError;

use async_channel::Receiver;
use bhippi_core::{AgentInfo, ChatTarget, Core, CoreUpdate, SharedStore};
use bhippi_protocol::{AgentEvent, Chat, ChatStatus, Project};
use bhippi_store::Store;
use bhippi_ui::theme::{FONT_SERIF, FONT_UI, Theme, active_theme};
use bhippi_ui::{ChatView, ChatViewEvent};
use gpui::{
    AnyElement, Context, Entity, FontWeight, PathPromptOptions, Rgba, SharedString, Subscription,
    Window, div, prelude::*, px,
};

/// The scripted agent that ships next to the app; needs no account.
pub const DEMO_AGENT: &str = "demo";
const DEFAULT_AGENT_KEY: &str = "default_agent";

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
    store: SharedStore,
    core: Core,
    /// Agent given to new chats.
    default_agent: String,
    /// True once the user has picked the default agent themselves.
    agent_chosen: bool,
    agents: Vec<AgentInfo>,
    agent_menu_open: bool,
    /// Shows whichever chat is active; reloaded from the store on every switch.
    chat_view: Entity<ChatView>,
    projects: Vec<Project>,
    chats: Vec<Chat>,
    active_chat: Option<String>,
    pane_tab: PaneTab,
    /// Project whose removal is awaiting confirmation.
    confirm_remove: Option<String>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        store: SharedStore,
        core: Core,
        updates: Receiver<CoreUpdate>,
        default_agent: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let chat_view = cx.new(|cx| ChatView::new(window, cx));
        let subscription = cx.subscribe(&chat_view, |this, _, event: &ChatViewEvent, cx| {
            this.on_chat_view_event(event, cx);
        });

        // Everything the agents do arrives here, already saved by the core.
        cx.spawn(async move |this, cx| {
            while let Ok(update) = updates.recv().await {
                if this.update(cx, |this, cx| this.on_core_update(update, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let agents = core.agents();
        let detection = core.detect_agents();
        cx.spawn(async move |this, cx| {
            if let Ok(agents) = detection.recv().await {
                this.update(cx, |this, cx| this.on_agents_detected(agents, cx)).ok();
            }
        })
        .detach();

        let mut this = Self {
            store,
            core,
            default_agent,
            agent_chosen: false,
            agents,
            agent_menu_open: false,
            chat_view,
            projects: Vec::new(),
            chats: Vec::new(),
            active_chat: None,
            pane_tab: PaneTab::Files,
            confirm_remove: None,
            error: None,
            _subscriptions: vec![subscription],
        };
        if let Some(Some(saved)) = this.with_store(|store| store.get_setting(DEFAULT_AGENT_KEY))
            && this.agents.iter().any(|a| a.id == saved)
        {
            this.default_agent = saved;
            this.agent_chosen = true;
        }
        this.reload();
        this.show_active_chat(cx);
        this
    }

    fn agent_name(&self, id: &str) -> String {
        self.agents
            .iter()
            .find(|a| a.id == id)
            .map_or_else(|| id.to_string(), |a| a.display_name.clone())
    }

    fn on_agents_detected(&mut self, agents: Vec<AgentInfo>, cx: &mut Context<Self>) {
        self.agents = agents;
        // Until the user picks one, prefer a real installed agent over the demo agent.
        if !self.agent_chosen
            && let Some(real) =
                self.agents.iter().find(|a| a.install.is_some() && a.id != DEMO_AGENT)
        {
            self.default_agent = real.id.clone();
        }
        cx.notify();
    }

    /// Opens the agent drop-down in the sidebar.
    pub fn open_agent_menu(&mut self) {
        self.agent_menu_open = true;
    }

    /// Sets the agent new chats get, and remembers it.
    pub fn set_default_agent(&mut self, agent_id: &str) {
        if !self.agents.iter().any(|a| a.id == agent_id) {
            return;
        }
        self.default_agent = agent_id.to_string();
        self.agent_chosen = true;
        self.agent_menu_open = false;
        self.with_store(|store| store.set_setting(DEFAULT_AGENT_KEY, agent_id));
    }

    pub fn chats(&self) -> &[Chat] {
        &self.chats
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|message| message.as_ref())
    }

    pub fn chat_view(&self) -> &Entity<ChatView> {
        &self.chat_view
    }

    /// Runs a store call; a failure is shown in the UI instead of being dropped.
    fn with_store<T>(
        &mut self,
        call: impl FnOnce(&mut Store) -> bhippi_store::Result<T>,
    ) -> Option<T> {
        let result = call(&mut self.store.lock().unwrap_or_else(PoisonError::into_inner));
        match result {
            Ok(value) => Some(value),
            Err(err) => {
                self.error = Some(err.to_string().into());
                None
            }
        }
    }

    fn reload(&mut self) {
        if let Some(projects) = self.with_store(|store| store.list_projects()) {
            self.projects = projects;
        }
        if let Some(chats) = self.with_store(|store| store.list_chats()) {
            self.chats = chats;
        }
        let still_there =
            self.active_chat.as_ref().is_some_and(|id| self.chats.iter().any(|c| &c.id == id));
        if !still_there {
            self.active_chat = self.chats.last().map(|c| c.id.clone());
        }
    }

    fn active(&self) -> Option<(&Chat, &Project)> {
        let chat = self.chats.iter().find(|c| Some(&c.id) == self.active_chat.as_ref())?;
        let project = self.projects.iter().find(|p| p.id == chat.project_id)?;
        Some((chat, project))
    }

    /// Points the chat view at the active chat and loads its saved history.
    fn show_active_chat(&mut self, cx: &mut Context<Self>) {
        let Some((chat, project)) = self.active() else {
            self.chat_view.update(cx, |view, cx| view.clear(cx));
            return;
        };
        let (chat_id, name, project_name, agent) = (
            chat.id.clone(),
            chat.display_name().to_string(),
            project.name.clone(),
            self.agent_name(&chat.agent_id),
        );
        let events = self.with_store(|store| store.list_events(&chat_id)).unwrap_or_default();
        self.chat_view.update(cx, |view, cx| {
            view.set_header(name, project_name, agent, cx);
            view.load(events, cx);
        });
    }

    pub fn add_project(&mut self, path: &str) -> Option<Project> {
        let project = self.with_store(|store| store.add_project(path));
        self.reload();
        project
    }

    pub fn create_chat(&mut self, project_id: &str, cx: &mut Context<Self>) -> Option<Chat> {
        let agent = self.default_agent.clone();
        let chat = self.with_store(|store| store.create_chat(project_id, &agent));
        self.reload();
        if let Some(chat) = &chat {
            self.active_chat = Some(chat.id.clone());
        }
        self.show_active_chat(cx);
        chat
    }

    fn select_chat(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if self.active_chat.as_deref() != Some(chat_id) {
            self.active_chat = Some(chat_id.to_string());
            self.show_active_chat(cx);
        }
    }

    pub fn archive_chat(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.core.close_chat(chat_id);
        self.with_store(|store| store.archive_chat(chat_id));
        self.reload();
        self.show_active_chat(cx);
    }

    pub fn remove_project(&mut self, project_id: &str, cx: &mut Context<Self>) {
        for chat in self.chats.iter().filter(|c| c.project_id == project_id) {
            self.core.close_chat(&chat.id);
        }
        self.with_store(|store| store.remove_project(project_id));
        self.confirm_remove = None;
        self.reload();
        self.show_active_chat(cx);
    }

    /// Sends the text to the active chat's agent. False when no chat is active.
    pub fn send_message(&mut self, text: String) -> bool {
        let Some((chat, project)) = self.active() else { return false };
        let target = ChatTarget {
            chat_id: chat.id.clone(),
            agent_id: chat.agent_id.clone(),
            cwd: PathBuf::from(&project.path),
        };
        self.core.send_message(target, text);
        true
    }

    fn on_chat_view_event(&mut self, event: &ChatViewEvent, cx: &mut Context<Self>) {
        match event {
            ChatViewEvent::Send(text) => {
                self.send_message(text.clone());
            }
            ChatViewEvent::Approve { approval_id, decision } => {
                if let Some(chat_id) = &self.active_chat {
                    self.core.approve(chat_id, approval_id.clone(), *decision);
                }
            }
            ChatViewEvent::Interrupt => {
                if let Some(chat_id) = &self.active_chat {
                    self.core.interrupt(chat_id);
                }
            }
        }
        cx.notify();
    }

    fn on_core_update(&mut self, update: CoreUpdate, cx: &mut Context<Self>) {
        if let AgentEvent::Status { status } = &update.event
            && let Some(chat) = self.chats.iter_mut().find(|c| c.id == update.chat_id)
        {
            chat.status = *status;
        }
        if self.active_chat.as_deref() == Some(update.chat_id.as_str()) {
            self.chat_view.update(cx, |view, cx| view.push(&update.event, cx));
        }
        cx.notify();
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
        let theme = active_theme(window, cx);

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
                cx.listener(move |this, _, _, cx| {
                    this.create_chat(&id_for_new, cx);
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
                            this.remove_project(&project_id, cx);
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
                this.select_chat(&id_for_select, cx);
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
                        this.archive_chat(&id_for_archive, cx);
                        cx.notify();
                    })),
            )
    }

    fn render_chat_area(&self, theme: &Theme) -> AnyElement {
        let column = div().flex().flex_col().flex_1().min_w_0().h_full();
        if self.active().is_some() {
            return column.child(self.chat_view.clone()).into_any_element();
        }
        column
            .items_center()
            .justify_center()
            .gap_2()
            .px_6()
            .child(div().font_family(FONT_SERIF).text_size(px(24.)).child("Welcome to Bhippi OS"))
            .child(
                div()
                    .text_color(theme.text_muted)
                    .child("Add a project, then press + next to it to open a chat."),
            )
            .into_any_element()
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
        ChatStatus::Queued => theme.text_muted,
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
