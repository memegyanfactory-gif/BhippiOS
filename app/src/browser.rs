//! The built-in browser's UI: a tab strip, a navigation row with the address
//! field, and the page itself, which is a native WebView2 child window that
//! `bhippi-browser` moves over the content area each frame. It is shown in
//! the project window's Browser pane.
//!
//! Also starts the browser engine and the MCP server that lets agents use it.

use bhippi_ui::kit::Ellipsis as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use bhippi_browser::{
    BrowserHost, DownloadInfo, DownloadState, PhysRect, SiteDecision, SitePrompt, TabId, TabInfo,
    TabOwner,
};
use bhippi_core::{Core, SharedStore};
use bhippi_mcp::{
    AllTools, BrowserTools, ChatOps, ChatTools, ComputerTools, CoreChatOps, McpServer,
};
use bhippi_ui::empty::empty_state as message_state;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    BUTTON_H, RADIUS_SM, TAB_H, TEXT_META, TEXT_UI, TOOLBAR_H, Theme, active_theme,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    SharedString, Window, canvas, div, prelude::*, px, relative,
};

/// Setting that turns the agents' browser tools off ("off"); on by default.
pub const AGENT_TOOLS_KEY: &str = "browser.agent_tools";

/// The browser engine.
#[derive(Clone)]
pub struct WebServices {
    pub host: BrowserHost,
    /// The app window, the tabs' parent.
    pub hwnd: isize,
}

/// Whether agents get the browser tools (read per session start).
pub fn agent_tools_enabled(store: &SharedStore) -> bool {
    store
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_setting(AGENT_TOOLS_KEY)
        .ok()
        .flatten()
        .is_none_or(|v| v != "off")
}

/// The window's native handle (an HWND on Windows), 0 if there is none.
pub fn window_hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

/// Starts the browser thread (logins kept in `<data>/browser-profile`) and
/// the MCP server, and gives every new agent session the server.
#[allow(clippy::too_many_arguments)]
pub fn start(
    data_dir: &Path,
    hwnd: isize,
    store: SharedStore,
    core: &Core,
    projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    computer: Option<bhippi_computer::Controller>,
    approvals: Arc<bhippi_mcp::Approvals>,
    videos: Arc<dyn bhippi_video_ui::agents::Videos>,
) -> (Option<WebServices>, Option<Arc<McpServer>>) {
    let host = match BrowserHost::start(data_dir.join("browser-profile"), hwnd) {
        Ok(host) => {
            // Sites agents may always use, saved whenever "Always allow" adds one.
            host.sites().set_always(crate::prefs::allowed_sites(&store));
            let sites_store = store.clone();
            host.sites().set_persist(move |sites| {
                crate::prefs::save_allowed_sites(&sites_store, &sites);
            });
            host.set_downloads_dir(crate::prefs::downloads_dir(&store));
            Some(host)
        }
        Err(err) => {
            eprintln!("the built-in browser is unavailable: {err}");
            None
        }
    };
    // The Mobile pane's layout preview is a page of this browser.
    if let Some(host) = &host {
        crate::mobile::set_browser(host.clone());
    }
    let mcp =
        start_mcp(data_dir, host.clone(), store, core, projects_root, computer, approvals, videos);
    let web = host.map(|host| {
        if let Some(server) = &mcp {
            host.block_internal(server.host_port());
        }
        WebServices { host, hwnd }
    });
    (web, mcp)
}

/// The Orchestrator's workspace folder.
pub fn orchestrator_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("orchestrator")
}

/// Starts Bhippi's MCP server (chat and handoff tools always, browser tools
/// when the browser started and the user allows them) and gives every new
/// agent session its own path on it.
#[allow(clippy::too_many_arguments)]
fn start_mcp(
    data_dir: &Path,
    host: Option<BrowserHost>,
    store: SharedStore,
    core: &Core,
    projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    computer: Option<bhippi_computer::Controller>,
    approvals: Arc<bhippi_mcp::Approvals>,
    videos: Arc<dyn bhippi_video_ui::agents::Videos>,
) -> Option<Arc<McpServer>> {
    let names_store = store.clone();
    let names = Arc::new(move |chat_id: &str| {
        let store = names_store.lock().unwrap_or_else(PoisonError::into_inner);
        store.chat(chat_id).ok().flatten().map(|c| c.planet_name)
    });
    let roots = projects_root.clone();
    let ops = Arc::new(CoreChatOps::new(core.hub(), orchestrator_dir(data_dir), roots));
    let browser_store = store.clone();
    let lead = ops.clone();
    let review_ops = ops.clone();
    let chats_store = store.clone();
    let apps_store = store.clone();
    let blender_store = store.clone();
    let hub = core.hub();
    let vision_hub = core.hub();
    let computer_approvals = approvals.clone();
    let round_cards = approvals.clone();
    // Other apps: listed, started, and run headless (asking first unless
    // the chat is in Bypass).
    let apps = bhippi_mcp::SystemApps::new(
        Arc::new(move || crate::shell::computer::apps_allowed(&apps_store)),
        Arc::new(move |chat: &str| {
            hub.chat(chat).is_ok_and(|c| c.mode == bhippi_protocol::PermissionMode::FullAuto)
        }),
        data_dir.join("app-runs"),
    )
    .prefer_blender(Arc::new(move || crate::shell::computer::blender_preferred(&blender_store)));
    let apps = bhippi_mcp::AppTools::new(Arc::new(apps), Some(approvals.clone()));
    // The Mobile pane's phone, for chats, whether the pane is open or not.
    let mobile = {
        let (bypass_hub, sees_hub) = (core.hub(), core.hub());
        bhippi_mcp::MobileTools::new(
            Arc::new(crate::mobile::shared(&store)),
            Some(approvals.clone()),
        )
        .with_bypass(Arc::new(move |chat: &str| {
            bypass_hub.chat(chat).is_ok_and(|c| c.mode == bhippi_protocol::PermissionMode::FullAuto)
        }))
        .with_vision(Arc::new(move |chat: &str| sees_hub.chat_has_vision(chat)))
    };
    let media = bhippi_mcp::MediaTools::for_chats(core.hub(), ops.clone());
    let panels = bhippi_mcp::PanelTools::new(Arc::new(core.hub()), Some(approvals.clone()));
    let videos = crate::videos::tools(core.hub(), ops.clone(), projects_root, videos);
    let tools = Arc::new(AllTools {
        chats: ChatTools::new(ops).with_approvals(approvals.clone()),
        browser: host.map(|host| {
            let hub = core.hub();
            BrowserTools::new(Arc::new(host))
                .with_bypass(Arc::new(move |chat| {
                    hub.chat(chat)
                        .is_ok_and(|c| c.mode == bhippi_protocol::PermissionMode::FullAuto)
                }))
                .with_vision({
                    let hub = core.hub();
                    Arc::new(move |chat: &str| hub.chat_has_vision(chat))
                })
        }),
        browser_enabled: Arc::new(move || agent_tools_enabled(&browser_store)),
        computer: computer.map(|controller| {
            let lead: Arc<dyn Fn(&str) -> bool + Send + Sync> =
                Arc::new(move |chat: &str| lead.is_orchestrator(chat));
            ComputerTools::new(
                Arc::new(controller),
                lead,
                Arc::new(move || crate::shell::computer::chats_allowed(&chats_store)),
                Some(computer_approvals),
            )
            // Only models that can see the screen get computer use, on
            // every agent, provider and account alike.
            .with_vision(Arc::new(move |chat: &str| vision_hub.chat_has_vision(chat)))
        }),
        apps: Some(apps.clone()),
        mobile: Some(mobile),
        // The picture and film tools, the timeline's, the panels' and
        // terminals', then the game engine's (G2.18), all on the folder of
        // the chat calling.
        extra: vec![Arc::new(media), Arc::new(videos), Arc::new(panels), {
            let game_store = store.clone();
            Arc::new(
                bhippi_game::agent::GameTools::new(
                    Arc::new(move |chat: &str| crate::mobile::chat_dir(&game_store, chat)),
                    Arc::new(|| {
                        let exe =
                            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bhippi.exe"));
                        let mut options = bhippi_game::PlayerOptions::new(
                            exe,
                            bhippi_engine::control::Mode::Headless,
                        );
                        options.prefix = vec!["--player".into()];
                        options
                    }),
                )
                .with_vision({
                    let hub = core.hub();
                    Arc::new(move |chat: &str| hub.chat_has_vision(chat))
                })
                .with_blender(apps)
                .with_library(crate::workspace::game_library::own_library())
                .with_qa_level(Arc::new(crate::prefs::game_qa_level))
                .with_chat_qp({
                    let hub = core.hub();
                    Arc::new(move |chat: &str| hub.qp(chat).is_on())
                })
                .with_ask_round({
                    let (cards, names) = (round_cards, names.clone());
                    Arc::new(move |chat: &str, ask: bhippi_game::rounds::RoundAsk| {
                        let (answer, words) = cards.show(
                            bhippi_mcp::approvals::ApprovalPrompt {
                                id: 0,
                                chat_id: chat.into(),
                                chat_name: names(chat).unwrap_or_default(),
                                kind: bhippi_mcp::approvals::VISUAL_ROUND.into(),
                                title: ask.title,
                                detail: ask.note,
                                pictures: ask.pictures,
                            },
                            bhippi_mcp::approvals::ASK_TIMEOUT,
                        )?;
                        Some(bhippi_game::rounds::RoundAnswer {
                            good: answer != bhippi_mcp::approvals::ApprovalAnswer::Deny,
                            words,
                        })
                    })
                })
                .with_reviewer({
                    let ops = review_ops.clone();
                    Arc::new(move |parent: &str, brief: String| {
                        use bhippi_mcp::ChatOps as _;
                        ops.spawn_subchat(
                            parent,
                            bhippi_mcp::chats::SubChatArgs {
                                brief,
                                agent: None,
                                model: None,
                                effort: None,
                                mode: Some(bhippi_protocol::PermissionMode::Plan),
                                workspace: Default::default(),
                                account: None,
                            },
                        )
                        .map(|c| c.id)
                    })
                })
                // Reference pictures (G3.39): a sub-chat on a provider whose
                // agent has an image tool. A chat would start even when the
                // provider cannot answer, so that is asked first.
                .with_image_maker({
                    let ops = review_ops.clone();
                    let (hub, store) = (core.hub(), store.clone());
                    Arc::new(move |parent: &str, provider: &str, brief: String| {
                        use bhippi_mcp::ChatOps as _;
                        if !crate::prefs::provider_on(&store, provider) {
                            return Err("switched off in Settings › Providers".into());
                        }
                        match hub.find_agent(provider) {
                            None => return Err("not installed".into()),
                            Some(i) if i.logged_in == Some(false) => {
                                return Err("not signed in".into());
                            }
                            Some(_) => {}
                        }
                        ops.spawn_subchat(
                            parent,
                            bhippi_mcp::chats::SubChatArgs {
                                brief,
                                agent: Some(provider.to_string()),
                                model: None,
                                effort: None,
                                mode: None,
                                workspace: Default::default(),
                                account: None,
                            },
                        )
                        .map(|c| c.id)
                    })
                }),
            ) as Arc<dyn bhippi_mcp::ToolSet>
        }],
        used: Default::default(),
    });
    // New sessions are told which of these tools they have, so an agent
    // never sends the user to another app for computer use.
    let guided = tools.clone();
    core.set_guidance_provider(Some(Arc::new(move |chat: &str| guided.standing_guidance(chat))));
    let server = match McpServer::start(tools, names) {
        Ok(server) => Arc::new(server),
        Err(err) => {
            eprintln!("the Bhippi MCP server could not start: {err}");
            return None;
        }
    };
    let provided = server.clone();
    let bridge = std::env::current_exe().ok();
    let extra_store = store.clone();
    core.set_mcp_provider(Some(Arc::new(move |chat_id: &str| {
        // Bhippi's own server, then the ones added in Settings › MCP servers.
        let mut servers = vec![provided.server_ref(chat_id, bridge.as_deref())];
        servers.extend(crate::prefs::mcp_servers(&extra_store).iter().map(|s| s.to_ref()));
        servers
    })));
    Some(server)
}

/// What the browser view asks of the window around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserViewEvent {
    /// An agent's site prompt or a download is waiting: show the browser.
    NeedsAttention,
    /// An agent opened a tab or went to another page: show the browser, so
    /// the user sees what it does there.
    AgentBrowsing,
}

/// Whether an agent opened a tab or moved one of its tabs to another page
/// since `before` (each tab's id and address then). Blank pages do not count.
fn agent_moved(before: &[(bhippi_browser::TabId, String)], now: &[TabInfo]) -> bool {
    now.iter().any(|tab| {
        matches!(tab.owner, bhippi_browser::TabOwner::Agent { .. })
            && !tab.url.is_empty()
            && !tab.url.starts_with("about:")
            && before.iter().find(|(id, _)| *id == tab.id).is_none_or(|(_, url)| *url != tab.url)
    })
}

pub struct BrowserView {
    host: BrowserHost,
    /// Agents' questions about sites, oldest first.
    prompts: Vec<SitePrompt>,
    /// Downloads asking, saving or just finished.
    downloads: Vec<DownloadInfo>,
    /// Radii of the window corners the page's bottom-left and bottom-right
    /// corners sit on (logical px).
    corner_radius: (f32, f32),
    url_input: Entity<TextInput>,
    tabs: Vec<TabInfo>,
    active: Option<TabId>,
    /// The URL the address field last showed for the active tab.
    shown_url: Option<(TabId, String)>,
    /// The shell allows the page on screen this frame (nothing covers it).
    allowed: bool,
    /// The address field had keyboard focus when last drawn.
    input_focused: bool,
    focus: FocusHandle,
}

impl BrowserView {
    pub fn new(host: BrowserHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url_input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Type a URL or search", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe_in(&url_input, window, |this, _, event, _, cx| {
            if let TextInputEvent::Submit(text) = event {
                this.go(text, cx);
            }
        })
        .detach();
        let changes = host.changes();
        cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            host,
            prompts: Vec::new(),
            downloads: Vec::new(),
            corner_radius: (0., 0.),
            url_input,
            tabs: Vec::new(),
            active: None,
            shown_url: None,
            allowed: false,
            input_focused: false,
            focus: cx.focus_handle(),
        };
        this.refresh(cx);
        this
    }

    pub fn host(&self) -> &BrowserHost {
        &self.host
    }

    /// Rounds the page's bottom-left and bottom-right corners (logical px;
    /// 0 for square) where they touch the window's rounded corners.
    pub fn set_corner_radius(&mut self, radius: (f32, f32), cx: &mut Context<Self>) {
        if self.corner_radius != radius {
            self.corner_radius = radius;
            cx.notify();
        }
    }

    /// Set by the shell each frame: whether the page may be on screen.
    /// Hides it at once when not.
    pub fn set_allowed(&mut self, allowed: bool, cx: &mut Context<Self>) {
        if !allowed {
            self.host.hide();
        }
        // The view may sit in a cached parent: redraw it so the page is placed again.
        if self.allowed != allowed {
            self.allowed = allowed;
            cx.notify();
        }
    }

    fn active_tab(&self) -> Option<&TabInfo> {
        self.active.and_then(|id| self.tabs.iter().find(|t| t.id == id))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let before: Vec<_> = self.tabs.iter().map(|t| (t.id, t.url.clone())).collect();
        self.tabs = self.host.tabs();
        if agent_moved(&before, &self.tabs) {
            cx.emit(BrowserViewEvent::AgentBrowsing);
        }
        self.active = self.host.active();
        let asked_before = self.attention_ids();
        self.prompts = self.host.sites().prompts();
        self.downloads = self.host.downloads();
        if self.attention_ids().iter().any(|id| !asked_before.contains(id)) {
            cx.emit(BrowserViewEvent::NeedsAttention);
        }
        // The address field follows the page, except while the user is typing in it.
        let current = self.active_tab().map(|t| (t.id, t.url.clone()));
        if current != self.shown_url {
            let text = current.as_ref().map(|(_, url)| address_text(url)).unwrap_or_default();
            let tab_changed = current.as_ref().map(|c| c.0) != self.shown_url.as_ref().map(|s| s.0);
            if tab_changed || !self.input_focused {
                self.url_input.update(cx, |input, cx| input.set_text(text, cx));
            }
            self.shown_url = current;
        }
        cx.notify();
    }

    /// Opens `input` in the active tab, or in a new tab when none is open.
    pub fn go(&mut self, input: &str, cx: &mut Context<Self>) {
        let result = match self.active {
            Some(id) => self.host.navigate(id, input).map(|_| ()),
            None => self.host.open_tab(Some(input), TabOwner::User).map(|_| ()),
        };
        if let Err(blocked) = result {
            if self.active.is_none() {
                // No tab to show the notice in: open one that says why.
                if let Ok(id) = self.host.open_tab(None, TabOwner::User) {
                    let _ = self.host.navigate(id, input);
                }
            }
            eprintln!("browser: {blocked}");
        }
        self.refresh(cx);
    }

    /// A new tab on `url` in its own, separate browser profile (kept in
    /// `profile_dir`), e.g. to sign an agent account in as another person.
    pub fn new_tab_in_profile(&mut self, url: &str, profile_dir: PathBuf, cx: &mut Context<Self>) {
        if let Err(blocked) = self.host.open_tab_in_profile(url, TabOwner::User, profile_dir) {
            eprintln!("browser: {blocked}");
        }
        self.refresh(cx);
    }

    /// A new tab, on `input` or blank, with the address field ready for typing.
    pub fn new_tab(&mut self, input: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.host.open_tab(input, TabOwner::User);
        self.refresh(cx);
        if input.is_none() {
            self.url_input.update(cx, |i, _| i.focus(window));
        }
    }

    fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.host.close_tab(id);
        self.refresh(cx);
    }

    fn select(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.host.activate(id);
        self.refresh(cx);
    }
}

impl EventEmitter<BrowserViewEvent> for BrowserView {}

impl BrowserView {
    /// Ids of what currently waits on the user, to notice new questions.
    fn attention_ids(&self) -> Vec<String> {
        let prompts = self.prompts.iter().map(|p| format!("site-{}", p.id));
        let downloads = self
            .downloads
            .iter()
            .filter(|d| d.state == DownloadState::Asking)
            .map(|d| format!("download-{}", d.id));
        prompts.chain(downloads).collect()
    }

    fn answer_site(&mut self, id: u64, decision: SiteDecision, cx: &mut Context<Self>) {
        self.host.sites().answer(id, decision);
        self.refresh(cx);
    }
}

impl Focusable for BrowserView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        self.input_focused = self.url_input.focus_handle(cx).is_focused(window);
        let active = self.active_tab().cloned();
        let empty = crate::empty_states::browser_empty(
            active.as_ref().map(|tab| tab.url.as_str()),
            active.as_ref().is_some_and(|tab| matches!(tab.owner, TabOwner::User)),
            active
                .as_ref()
                .is_some_and(|tab| tab.loading || tab.failed.is_some() || tab.error.is_some()),
        );
        let content = match (&active, empty) {
            (_, Some(kind)) => {
                self.host.hide();
                self.render_empty(kind, &theme, cx)
            }
            (None, None) => {
                self.host.hide();
                div().into_any_element()
            }
            (Some(tab), None) if tab.error.is_some() => {
                self.host.hide();
                let detail = format!(
                    "{} WebView2 must be installed for the built-in browser.",
                    tab.error.clone().unwrap_or_default()
                );
                message_state(Icon::AlertCircle, "This tab could not start", &detail, &theme)
            }
            (Some(tab), None) => {
                let (host, id, allowed) = (self.host.clone(), tab.id, self.allowed);
                let corner = self.corner_radius;
                // The page is a native window: place it over this area once laid out.
                canvas(
                    move |bounds, window, _| {
                        if !allowed {
                            host.hide();
                            return;
                        }
                        let scale = window.scale_factor();
                        let rect = PhysRect {
                            x: (f32::from(bounds.origin.x) * scale).round() as i32,
                            y: (f32::from(bounds.origin.y) * scale).round() as i32,
                            width: (f32::from(bounds.size.width) * scale).round() as i32,
                            height: (f32::from(bounds.size.height) * scale).round() as i32,
                            radius_bottom_left: (corner.0 * scale).round() as i32,
                            radius_bottom_right: (corner.1 * scale).round() as i32,
                        };
                        if rect.width > 0 && rect.height > 0 {
                            host.show(id, rect);
                        } else {
                            host.hide();
                        }
                    },
                    |_, _, _, _| {},
                )
                .size_full()
                .into_any_element()
            }
        };

        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(theme.panel)
            .child(self.render_tab_strip(&theme, cx))
            .child(self.render_nav_row(active.as_ref(), &theme, window, cx))
            .children(self.render_site_prompts(&theme, cx))
            .children(self.render_downloads(&theme))
            .children(active.as_ref().and_then(|tab| self.render_banner(tab, &theme, cx)))
            .child(
                div().relative().flex().flex_col().flex_1().min_h_0().bg(theme.bg).child(content),
            )
    }
}

impl BrowserView {
    /// No tab, or a blank tab of the user's: the shared empty state, with
    /// a new tab or the address field.
    fn render_empty(
        &self,
        kind: crate::empty_states::EmptyKind,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let no_tabs = kind == crate::empty_states::EmptyKind::NoTabs;
        crate::empty_states::render(
            kind,
            theme,
            cx.listener(move |this, _, window, cx| {
                if no_tabs {
                    this.new_tab(None, window, cx);
                } else {
                    this.url_input.update(cx, |i, _| i.focus(window));
                }
            }),
        )
    }

    fn render_tab_strip(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut strip = div()
            .id("browser-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_H))
            .px_1p5()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.border);
        if self.tabs.is_empty() {
            strip = strip.child(tab_chip(
                "browser-tab-new".into(),
                "New tab".into(),
                None,
                true,
                false,
                theme,
            ));
        }
        for tab in &self.tabs {
            let id = tab.id;
            let selected = Some(id) == self.active;
            let agent = tab.owner.agent_name().map(|n| SharedString::from(n.to_string()));
            let close = bhippi_ui::kit::icon_button_sm(
                SharedString::from(format!("browser-tab-close-{id}")),
                Icon::Close,
                theme,
            )
            .size(px(18.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.close_tab(id, cx);
            }));
            strip = strip.child(
                tab_chip(
                    SharedString::from(format!("browser-tab-{id}")),
                    tab.label().into(),
                    agent,
                    selected,
                    tab.loading,
                    theme,
                )
                .child(close)
                .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx))),
            );
        }
        strip.child(
            bhippi_ui::kit::icon_button_sm("browser-new-tab", Icon::Plus, theme)
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(None, window, cx))),
        )
    }

    fn render_nav_row(
        &self,
        tab: Option<&TabInfo>,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (back, forward) = tab.map_or((false, false), |t| (t.can_go_back, t.can_go_forward));
        let loading = tab.is_some_and(|t| t.loading);
        let id = tab.map(|t| t.id);
        let focused = self.url_input.focus_handle(cx).is_focused(window);
        let nav = |name: &'static str, glyph: Icon, enabled: bool| {
            bhippi_ui::kit::icon_button_sm(name, glyph, theme).when(!enabled, |b| b.opacity(0.4))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_H))
            .px_1p5()
            .border_b_1()
            .border_color(theme.border)
            .child(nav("browser-back", Icon::ChevronLeft, back).on_click(cx.listener(
                move |this, _, _, _| {
                    if let Some(id) = id {
                        this.host.back(id);
                    }
                },
            )))
            .child(nav("browser-forward", Icon::ChevronRight, forward).on_click(cx.listener(
                move |this, _, _, _| {
                    if let Some(id) = id {
                        this.host.forward(id);
                    }
                },
            )))
            .child(
                nav(
                    "browser-reload",
                    if loading { Icon::Close } else { Icon::Refresh },
                    id.is_some(),
                )
                .on_click(cx.listener(move |this, _, _, _| {
                    if let Some(id) = id {
                        if loading { this.host.stop(id) } else { this.host.reload(id) }
                    }
                })),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .h(px(BUTTON_H))
                    .ml_1()
                    .px_2p5()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(if focused { theme.focus_ring } else { theme.border })
                    .child(
                        icon(if loading { Icon::Loader } else { Icon::Globe })
                            .size(px(14.))
                            .text_color(theme.text_faint),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(TEXT_UI))
                            .child(self.url_input.clone()),
                    ),
            )
    }

    /// "Saturn is using this tab" with Take over, or the tab's last notice.
    fn render_banner(
        &self,
        tab: &TabInfo,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = tab.id;
        let row = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .min_h(px(32.))
                .px_3()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .text_size(px(TEXT_META))
        };
        if let Some(notice) = &tab.notice {
            return Some(
                row()
                    .bg(theme.warn_soft)
                    .child(icon(Icon::Info).size(px(14.)).text_color(theme.warn))
                    .child(div().flex_1().min_w_0().child(notice.clone()))
                    .child(
                        bhippi_ui::kit::icon_button_sm("browser-notice-close", Icon::Close, theme)
                            .on_click(
                                cx.listener(move |this, _, _, _| this.host.dismiss_notice(id)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let name = tab.owner.agent_name()?.to_string();
        let activity = self
            .host
            .activity(tab)
            .or_else(|| tab.loading.then_some(bhippi_browser::BrowserAction::Navigate));
        Some(
            row()
                .bg(theme.bg_raised)
                .child(icon(Icon::Agent).size(px(14.)).text_color(theme.accent))
                .child(div().flex_1().min_w_0().ellipsis().child(name))
                .children(activity.map(|action| {
                    div()
                        .flex_none()
                        .px_2()
                        .py_0p5()
                        .rounded(px(RADIUS_SM))
                        .bg(gpui::rgba(0x3be47aff))
                        .text_color(gpui::rgba(0x071a10ff))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(action.label())
                }))
                .child(
                    div()
                        .id("browser-take-over")
                        .px_2()
                        .py_0p5()
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .child("Take over")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.host.take_over(id);
                            this.refresh(cx);
                        })),
                )
                .into_any_element(),
        )
    }
}

impl BrowserView {
    /// "Mercury wants to use example.com" with Allow once / Always allow / Deny.
    fn render_site_prompts(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.prompts
            .iter()
            .map(|prompt| {
                let id = prompt.id;
                let answer = |label: &'static str, decision: SiteDecision, primary: bool| {
                    bar_button(
                        SharedString::from(format!("site-{id}-{label}")),
                        label,
                        primary,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.answer_site(id, decision, cx);
                    }))
                };
                bar_row(theme)
                    .bg(theme.bg_raised)
                    .child(icon(Icon::Globe).size(px(14.)).text_color(theme.accent))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .flex_1()
                            .min_w_0()
                            .gap_x_1()
                            .child(
                                div().font_weight(FontWeight::SEMIBOLD).child(prompt.agent.clone()),
                            )
                            .child(div().text_color(theme.text_muted).child("wants to use"))
                            .child(
                                div().font_weight(FontWeight::SEMIBOLD).child(prompt.site.clone()),
                            ),
                    )
                    .child(answer("Allow once", SiteDecision::AllowOnce, false))
                    .child(answer("Always allow", SiteDecision::AlwaysAllow, true))
                    .child(answer("Deny", SiteDecision::Deny, false))
                    .into_any_element()
            })
            .collect()
    }

    /// "Save file.zip (12 MB) from host?" Save / Cancel, then progress and
    /// "Show in folder".
    fn render_downloads(&self, theme: &Theme) -> Vec<AnyElement> {
        self.downloads
            .iter()
            .map(|download| {
                let id = download.id;
                let host = self.host.clone();
                let row = bar_row(theme).bg(theme.bg_raised).child(
                    icon(if download.is_finished() { Icon::CircleCheck } else { Icon::File })
                        .size(px(14.))
                        .text_color(match &download.state {
                            DownloadState::Done(_) => theme.success,
                            DownloadState::Failed(_) => theme.danger,
                            _ => theme.text_muted,
                        }),
                );
                let text = |t: String| div().flex_1().min_w_0().ellipsis().child(t);
                let close = || {
                    let host = host.clone();
                    bhippi_ui::kit::icon_button_sm(
                        SharedString::from(format!("download-close-{id}")),
                        Icon::Close,
                        theme,
                    )
                    .on_click(move |_, _, _| host.dismiss_download(id))
                };
                match &download.state {
                    DownloadState::Asking => row
                        .child(text(download.question()))
                        .child({
                            let host = host.clone();
                            bar_button(
                                SharedString::from(format!("download-save-{id}")),
                                "Save",
                                true,
                                theme,
                            )
                            .on_click(move |_, _, _| host.save_download(id))
                        })
                        .child({
                            let host = host.clone();
                            bar_button(
                                SharedString::from(format!("download-cancel-{id}")),
                                "Cancel",
                                false,
                                theme,
                            )
                            .on_click(move |_, _, _| host.cancel_download(id))
                        }),
                    DownloadState::Saving { received } => {
                        let progress = download.progress();
                        let label = match (progress, download.total) {
                            (Some(p), _) => {
                                format!("Saving {}… {}%", download.file_name, (p * 100.).round())
                            }
                            (None, _) => format!(
                                "Saving {}… {}",
                                download.file_name,
                                bhippi_browser::human_size(*received)
                            ),
                        };
                        row.child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(div().truncate().child(label))
                                .child(
                                    div()
                                        .h(px(3.))
                                        .w_full()
                                        .rounded_full()
                                        .bg(theme.bg_active)
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(theme.accent_green)
                                                .w(relative(progress.unwrap_or(0.05))),
                                        ),
                                ),
                        )
                        .child({
                            let host = host.clone();
                            bar_button(
                                SharedString::from(format!("download-stop-{id}")),
                                "Cancel",
                                false,
                                theme,
                            )
                            .on_click(move |_, _, _| host.cancel_download(id))
                        })
                    }
                    DownloadState::Done(path) => {
                        let path = path.clone();
                        row.child(text(format!("Saved {}", download.file_name)))
                            .child(
                                bar_button(
                                    SharedString::from(format!("download-show-{id}")),
                                    "Show in folder",
                                    false,
                                    theme,
                                )
                                .on_click(move |_, _, _| show_in_folder(&path)),
                            )
                            .child(close())
                    }
                    DownloadState::Cancelled => {
                        row.child(text(format!("Cancelled {}", download.file_name))).child(close())
                    }
                    DownloadState::Failed(why) => row
                        .child(text(format!("{} was not saved. {why}", download.file_name)))
                        .child(close()),
                }
                .into_any_element()
            })
            .collect()
    }
}

/// Opens Explorer with the file selected.
fn show_in_folder(path: &Path) {
    if bhippi_protocol::hands_tied() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// A strip across the browser pane for prompts and downloads.
fn bar_row(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .min_h(px(38.))
        .px_3()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(TEXT_META))
}

fn bar_button(
    id: SharedString,
    label: &'static str,
    primary: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = if primary { theme.accent } else { theme.bg_hover };
    div()
        .id(id)
        .flex_none()
        .px_2p5()
        .py_1()
        .rounded(px(RADIUS_SM))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(primary, |b| b.bg(theme.accent).text_color(gpui::white()))
        .when(!primary, |b| b.border_1().border_color(theme.border).bg(theme.bg))
        .hover(move |s| s.bg(hover).opacity(0.92))
        .child(label)
}

fn tab_chip(
    id: SharedString,
    label: SharedString,
    agent: Option<SharedString>,
    selected: bool,
    loading: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .h(px(TAB_H))
        .max_w(px(200.))
        .pl_2()
        .pr_1()
        .rounded(px(RADIUS_SM))
        .text_size(px(TEXT_UI))
        .cursor_pointer()
        .text_color(if selected { theme.text } else { theme.text_muted })
        .when(selected, |c| c.bg(theme.bg_active))
        .when(!selected, |c| c.hover(move |s| s.bg(hover)))
        .child(
            icon(if loading { Icon::Loader } else { Icon::Globe })
                .size(px(12.))
                .text_color(theme.text_faint),
        )
        .when_some(agent, |c, name| {
            c.child(
                div()
                    .flex_none()
                    .px_1()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.bg_hover)
                    .text_color(theme.link)
                    .text_size(px(TEXT_META))
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
        })
        .child(div().flex_1().min_w_0().ellipsis().child(label))
}

/// What the address field shows for a URL: nothing for a blank tab or a
/// local `data:` page (whose URL is the whole page), else the URL.
fn address_text(url: &str) -> String {
    if url == bhippi_browser::BLANK || url.starts_with("data:") {
        String::new()
    } else {
        url.to_string()
    }
}

#[cfg(test)]
mod agent_moved_tests {
    use super::*;
    use bhippi_browser::TabOwner;

    fn tab(id: TabId, owner: TabOwner, url: &str) -> TabInfo {
        TabInfo {
            id,
            owner,
            title: String::new(),
            url: url.to_string(),
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            loads: 0,
            notice: None,
            error: None,
            failed: None,
            hidden: false,
        }
    }

    fn agent() -> TabOwner {
        TabOwner::Agent { chat_id: "c1".into(), name: "Mercury".into() }
    }

    #[test]
    fn the_browser_comes_up_when_an_agent_opens_or_changes_a_page() {
        let page = "file:///C:/demo/index.html";
        // A new agent tab on a page.
        assert!(agent_moved(&[], &[tab(1, agent(), page)]));
        // The same tab on the same page (a reload, a title change): no.
        assert!(!agent_moved(&[(1, page.into())], &[tab(1, agent(), page)]));
        // The agent went to another page in its tab.
        assert!(agent_moved(&[(1, page.into())], &[tab(1, agent(), "https://example.com/")]));
        // A blank tab, and anything the user does, never brings the pane up.
        assert!(!agent_moved(&[], &[tab(1, agent(), "about:blank")]));
        assert!(!agent_moved(&[], &[tab(1, agent(), "")]));
        assert!(!agent_moved(&[], &[tab(2, TabOwner::User, page)]));
    }
}
