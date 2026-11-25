//! The built-in browser's UI: a tab strip, a navigation row with the address
//! field, and the page itself, which is a native WebView2 child window that
//! `bhippi-browser` moves over the content area each frame. The same view is
//! shown in the project window's Browser pane and in the full browser
//! window the dock opens; only one of them is on screen at a time.
//!
//! Also starts the browser engine and the MCP server that lets agents use it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use bhippi_browser::{BrowserHost, PhysRect, TabId, TabInfo, TabOwner};
use bhippi_core::{Core, SharedStore};
use bhippi_mcp::{
    AllTools, BrowserTools, ChatOps, ChatTools, ComputerTools, CoreChatOps, McpServer,
};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{Theme, active_theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, SharedString, Window,
    canvas, div, prelude::*, px,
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
pub fn start(
    data_dir: &Path,
    hwnd: isize,
    store: SharedStore,
    core: &Core,
    projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    computer: Option<bhippi_computer::Controller>,
) -> (Option<WebServices>, Option<Arc<McpServer>>) {
    let host = match BrowserHost::start(data_dir.join("browser-profile"), hwnd) {
        Ok(host) => Some(host),
        Err(err) => {
            eprintln!("the built-in browser is unavailable: {err}");
            None
        }
    };
    let mcp = start_mcp(data_dir, host.clone(), store, core, projects_root, computer);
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
fn start_mcp(
    data_dir: &Path,
    host: Option<BrowserHost>,
    store: SharedStore,
    core: &Core,
    projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    computer: Option<bhippi_computer::Controller>,
) -> Option<Arc<McpServer>> {
    let names_store = store.clone();
    let names = Arc::new(move |chat_id: &str| {
        let store = names_store.lock().unwrap_or_else(PoisonError::into_inner);
        store.chat(chat_id).ok().flatten().map(|c| c.planet_name)
    });
    let ops = Arc::new(CoreChatOps::new(core.hub(), orchestrator_dir(data_dir), projects_root));
    let browser_store = store.clone();
    let lead = ops.clone();
    let tools = Arc::new(AllTools {
        chats: ChatTools::new(ops),
        browser: host.map(|host| BrowserTools::new(Arc::new(host))),
        browser_enabled: Arc::new(move || agent_tools_enabled(&browser_store)),
        computer: computer.map(|controller| {
            let lead: Arc<dyn Fn(&str) -> bool + Send + Sync> =
                Arc::new(move |chat: &str| lead.is_orchestrator(chat));
            ComputerTools::new(Arc::new(controller), lead)
        }),
    });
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

pub struct BrowserView {
    host: BrowserHost,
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
        self.tabs = self.host.tabs();
        self.active = self.host.active();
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
        let content = match &active {
            None => {
                self.host.hide();
                empty_state(&theme)
            }
            Some(tab) if tab.error.is_some() => {
                self.host.hide();
                let detail = format!(
                    "{} WebView2 must be installed for the built-in browser.",
                    tab.error.clone().unwrap_or_default()
                );
                message_state(Icon::AlertCircle, "This tab could not start", &detail, &theme)
            }
            Some(tab) => {
                let (host, id, allowed) = (self.host.clone(), tab.id, self.allowed);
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
            .children(active.as_ref().and_then(|tab| self.render_banner(tab, &theme, cx)))
            .child(
                div().relative().flex().flex_col().flex_1().min_h_0().bg(theme.bg).child(content),
            )
    }
}

impl BrowserView {
    fn render_tab_strip(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut strip = div()
            .id("browser-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(36.))
            .px_2()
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
            let close = icon_button(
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
            icon_button("browser-new-tab", Icon::Plus, theme)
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
            icon_button(name, glyph, theme).when(!enabled, |b| b.opacity(0.4))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(40.))
            .px_2()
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
                    .h(px(28.))
                    .ml_1()
                    .px_2p5()
                    .rounded(px(7.))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(if focused { theme.focus_ring } else { theme.border })
                    .child(
                        icon(if loading { Icon::Loader } else { Icon::Globe })
                            .size(px(13.))
                            .text_color(theme.text_faint),
                    )
                    .child(
                        div().flex_1().min_w_0().text_size(px(13.)).child(self.url_input.clone()),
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
                .text_size(px(12.5))
        };
        if let Some(notice) = &tab.notice {
            return Some(
                row()
                    .bg(theme.warn_soft)
                    .child(icon(Icon::Info).size(px(14.)).text_color(theme.warn))
                    .child(div().flex_1().min_w_0().child(notice.clone()))
                    .child(
                        icon_button("browser-notice-close", Icon::Close, theme).on_click(
                            cx.listener(move |this, _, _, _| this.host.dismiss_notice(id)),
                        ),
                    )
                    .into_any_element(),
            );
        }
        let name = tab.owner.agent_name()?.to_string();
        Some(
            row()
                .bg(theme.bg_raised)
                .child(div().size(px(7.)).rounded_full().bg(theme.accent))
                .child(
                    div().flex_1().min_w_0().truncate().child(format!("{name} is using this tab")),
                )
                .child(
                    div()
                        .id("browser-take-over")
                        .px_2()
                        .py_0p5()
                        .rounded(px(6.))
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
        .h(px(26.))
        .max_w(px(200.))
        .pl_2()
        .pr_1()
        .rounded(px(6.))
        .text_size(px(12.5))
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
                    .rounded(px(4.))
                    .bg(theme.bg_hover)
                    .text_color(theme.accent)
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
        })
        .child(div().min_w_0().truncate().child(label))
}

fn icon_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let id = id.into();
    let (hover_bg, hover_text) = (theme.bg_active, theme.text);
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(
            icon(glyph)
                .size(px(15.))
                .text_color(theme.text_muted)
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}

fn message_state(glyph: Icon, title: &str, detail: &str, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .child(icon(glyph).size(px(28.)).text_color(theme.text_faint))
        .child(
            div()
                .mt_1()
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .child(title.to_string()),
        )
        .child(
            div()
                .max_w(px(320.))
                .text_size(px(13.))
                .text_color(theme.text_muted)
                .text_center()
                .child(detail.to_string()),
        )
        .into_any_element()
}

fn empty_state(theme: &Theme) -> AnyElement {
    message_state(
        Icon::Globe,
        "Browse with your agents",
        "Type a URL or ask the agent to open a site. It can read, click, and type.",
        theme,
    )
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
