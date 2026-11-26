//! The app's root view: a normal Windows window whose title bar sits over
//! the project workspace, with Settings, the command palette, the New
//! project dialog and (when maximised from its bubble) the Orchestrator
//! drawn over it. The Orchestrator's bubble has its own window
//! ([`bubble`]), but its state lives here.

mod accounts;
pub mod art;
pub mod bubble;
pub mod computer;
pub mod double_tap;
pub mod global_ctrl;
pub mod keys;
mod motion;
mod new_project;
pub mod orchestrator;
mod palette;
pub mod settings;
mod settings_extra;
mod settings_pages;
mod settings_pet;
mod updates;
pub mod voice;
mod voice_ui;
pub mod window_state;

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_core::app_nav::NavTarget;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{FONT_UI, RADIUS, TEXT_UI, Theme, active_theme};
use gpui::{
    AnyWindowHandle, Context, Entity, FontWeight, Rgba, SharedString, Subscription, Window,
    WindowBounds, WindowControlArea, div, prelude::*, px, rgba,
};

use self::motion::Presence;
use crate::browser::{BrowserView, WebServices};
use crate::workspace::{PaneTab, Workspace, WorkspaceEvent};

const PROJECTS_ROOT_KEY: &str = "projects_root";
/// Where new projects are created unless the user picks another folder.
pub const DEFAULT_PROJECTS_ROOT: &str = r"D:\Projects";
/// Windows 11 rounds a window's corners by this much; the workspace's
/// bottom corners follow (square when maximised).
const WINDOW_RADIUS: f32 = 8.;
/// Height of the title bar.
pub(crate) const TITLE_BAR_HEIGHT: f32 = 44.;

/// The Projects folder: the saved setting, else [`DEFAULT_PROJECTS_ROOT`].
pub fn projects_root(store: &SharedStore) -> PathBuf {
    let saved = store.lock().unwrap_or_else(PoisonError::into_inner).get_setting(PROJECTS_ROOT_KEY);
    saved.ok().flatten().map_or_else(|| PathBuf::from(DEFAULT_PROJECTS_ROOT), PathBuf::from)
}

/// The surfaces Settings, dialogs and notices are drawn with, taken from the
/// current theme (set at the start of each frame), so every page follows
/// Light / Dark like the rest of the app. Named by role, not colour.
pub(crate) mod glass {
    use std::cell::Cell;

    use bhippi_ui::theme::Theme;
    use gpui::Rgba;

    thread_local! {
        static THEME: Cell<Theme> = Cell::new(Theme::dark());
    }

    /// The theme for this frame.
    pub fn set(theme: Theme) {
        THEME.set(theme);
    }

    fn t() -> Theme {
        THEME.get()
    }
    /// Sheets and dialogs.
    pub fn surface() -> Rgba {
        t().bg
    }
    /// Menus, notices and cards that float.
    pub fn card() -> Rgba {
        t().popover
    }
    /// Hairlines and control edges.
    pub fn edge() -> Rgba {
        t().border
    }
    pub fn text() -> Rgba {
        t().text
    }
    pub fn muted() -> Rgba {
        t().text_muted
    }
    pub fn faint() -> Rgba {
        t().text_faint
    }
    /// A settings row (a card on the sheet).
    pub fn row() -> Rgba {
        t().bg_raised
    }
    /// A button's resting fill.
    pub fn control() -> Rgba {
        t().bg_hover
    }
    /// A button under the pointer, and the selected item of a list.
    pub fn control_hover() -> Rgba {
        t().bg_active
    }
    /// The chosen option among several.
    pub fn selected() -> Rgba {
        t().bg_active
    }
    /// The well a segmented control's options sit in.
    pub fn well() -> Rgba {
        t().bg_sidebar
    }
    pub fn accent() -> Rgba {
        t().accent
    }
    /// Error text.
    pub fn danger() -> Rgba {
        t().danger
    }
    pub fn success() -> Rgba {
        t().success
    }
    pub fn warn() -> Rgba {
        t().warn
    }
    /// `colour` at `alpha` opacity, for soft tints behind notices.
    pub fn tint(colour: Rgba, alpha: f32) -> Rgba {
        Rgba { a: alpha, ..colour }
    }
    pub fn focus_ring() -> Rgba {
        t().focus_ring
    }
}

pub struct Shell {
    store: SharedStore,
    workspace: Entity<Workspace>,
    /// The browser engine, when WebView2 started.
    web: Option<WebServices>,
    /// Bhippi's MCP server (chat, handoff, orchestration and browser tools).
    mcp: Option<Arc<bhippi_mcp::McpServer>>,
    browser_view: Option<Entity<BrowserView>>,
    /// The app window, and its native handle.
    main_window: AnyWindowHandle,
    hwnd: isize,
    /// The Bhippi window is the active window.
    app_active: bool,
    /// Settings are open over the workspace.
    settings_open: bool,
    settings_fx: Presence,
    settings: settings::SettingsState,
    projects_root: PathBuf,
    /// The New project dialog, while open.
    new_project: Option<new_project::NewProjectDialog>,
    error: Option<SharedString>,
    /// The Orchestrator bubble (double-tap Ctrl).
    orchestrator: orchestrator::OrchestratorState,
    /// Voice: the mic, wake word and dictation (Settings › Voice).
    voice: voice_ui::VoiceState,
    /// Bhippi's own updates (Settings › Updates).
    updates: updates::UpdatesState,
    /// The Orchestrator's computer use.
    computer: computer::ComputerState,
    /// The command palette (Ctrl+K).
    palette: palette::PaletteState,
    /// The pet (Settings › Pet).
    pet: settings_pet::PetState,
    /// No notifications (the smoke run).
    quiet: bool,
    /// Where the window last was while not minimised, saved on quit (not in
    /// the smoke and benchmark runs).
    bounds: Option<WindowBounds>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        store: SharedStore,
        workspace: Entity<Workspace>,
        web: Option<WebServices>,
        remember_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe_window_activation(window, |this, window, cx| {
                this.app_active = window.is_window_active();
                cx.notify();
            }),
            cx.subscribe_in(&workspace, window, |this, _, event: &WorkspaceEvent, window, cx| {
                match event {
                    // The Orchestrator's project_open: nothing may cover the project.
                    WorkspaceEvent::ShowProject(_) => this.show_workspace(cx),
                    WorkspaceEvent::Navigate(target) => this.navigate(target.clone(), cx),
                    WorkspaceEvent::NewProject => this.start_new_project(window, cx),
                    WorkspaceEvent::Notify { kind, title, body, on_screen, chat_id } => {
                        this.notify(*kind, title, body, *on_screen, Some(chat_id.clone()));
                    }
                }
            }),
            Self::watch_double_ctrl(cx),
            // Typing makes the pet sit and watch.
            cx.observe_keystrokes(|this, _, _, _| this.pet_saw_typing()),
            // Maximised or restored: the corners follow; remembered for next time.
            cx.observe_window_bounds(window, |this, window, cx| this.on_bounds(window, cx)),
        ];

        // One browser view serves the Browser pane.
        let browser_view = web.as_ref().map(|web| {
            let host = web.host.clone();
            cx.new(|cx| BrowserView::new(host, window, cx))
        });
        if let Some(view) = &browser_view {
            let view = view.clone();
            workspace.update(cx, |w, cx| w.set_web(view, window, cx));
        }
        window.set_window_title("Bhippi OS");
        Self::register_ctrl_taps(window, cx);
        if remember_window {
            // Ctrl+Q and Alt+F4 quit; the close button closes the window
            // (which then quits). Either way the window's place is saved.
            cx.on_app_quit(|this, _| {
                this.save_places();
                async {}
            })
            .detach();
            let shell = cx.entity().downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                shell.update(cx, |this, _| this.save_places()).ok();
                true
            });
        }
        // Settings › Updates › Install updates when Bhippi quits.
        cx.on_app_quit(|this, _| {
            this.install_update_on_quit();
            async {}
        })
        .detach();
        // Windows 11 draws a 1 px border round the window; inside Bhippi's own
        // frame it reads as a stray line beside the sidebar, so it is off.
        hide_window_border(crate::browser::window_hwnd(window));
        let ms = Duration::from_millis;
        let mut this = Self {
            store,
            workspace,
            web,
            mcp: None,
            browser_view,
            main_window: window.window_handle(),
            hwnd: crate::browser::window_hwnd(window),
            app_active: true,
            settings_open: false,
            settings_fx: Presence::new(false, ms(200), ms(160)),
            settings: settings::SettingsState::default(),
            projects_root: PathBuf::from(DEFAULT_PROJECTS_ROOT),
            new_project: None,
            error: None,
            orchestrator: orchestrator::OrchestratorState::default(),
            voice: voice_ui::VoiceState::default(),
            computer: computer::ComputerState::default(),
            updates: updates::UpdatesState::default(),
            palette: palette::PaletteState::default(),
            pet: settings_pet::PetState::default(),
            quiet: false,
            bounds: None,
            _subscriptions: subscriptions,
        };
        if remember_window {
            this.bounds = Some(window.window_bounds());
        }
        this.load_settings();
        this.sync_frame(window, cx);
        // Settings › General, Terminal and Browser take effect at once.
        crate::prefs::apply_ui(&this.store, cx);
        this.settings.shells = bhippi_terminal::detect_shells();
        this.apply_terminal_prefs(cx);
        if let Some(web) = &this.web {
            web.host.set_homepage(crate::prefs::homepage(&this.store));
        }
        this
    }

    pub fn workspace(&self) -> &Entity<Workspace> {
        &self.workspace
    }

    /// Gives the shell the MCP server (for the smoke run's checks).
    pub fn set_mcp(&mut self, mcp: Option<Arc<bhippi_mcp::McpServer>>) {
        self.mcp = mcp;
    }

    /// The MCP server agents reach Bhippi's tools through.
    pub fn mcp(&self) -> Option<&Arc<bhippi_mcp::McpServer>> {
        self.mcp.as_ref()
    }

    pub fn web(&self) -> Option<&WebServices> {
        self.web.as_ref()
    }

    /// No notifications from this run (the smoke run).
    pub fn set_quiet(&mut self, quiet: bool) {
        self.quiet = quiet;
    }

    /// Saves where the app window and the Orchestrator's bubble are.
    fn save_places(&self) {
        if let Some(bounds) = &self.bounds {
            window_state::save(&self.store, bounds);
        }
        self.save_bubble_anchor();
    }

    /// The window moved, was resized, maximised or restored.
    fn on_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_frame(window, cx);
        // A minimised window reports where it will come back, but not
        // whether it was maximised; keep what was known before.
        if self.bounds.is_some() && !is_minimized(self.hwnd) {
            self.bounds = Some(window.window_bounds());
        }
    }

    /// Square corners when maximised, Windows 11's rounded ones otherwise.
    fn sync_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let radius = if window.is_maximized() { 0. } else { WINDOW_RADIUS - 1. };
        self.workspace.update(cx, |w, cx| w.set_frame_radius(radius, cx));
        cx.notify();
    }

    /// Shows a Windows notification unless it is off or the user is
    /// already looking at what it is about.
    fn notify(
        &mut self,
        kind: crate::notify::NotifyKind,
        title: &str,
        body: &str,
        on_screen: bool,
        chat_id: Option<String>,
    ) {
        let seen = crate::notify::Visibility {
            app_active: self.app_active,
            chats_shown: !is_minimized(self.hwnd) && !self.settings_open,
            chat_on_screen: on_screen,
        };
        let enabled = crate::notify::enabled(&self.store, kind);
        if !crate::notify::should_notify(kind, enabled, seen) {
            return;
        }
        crate::diagnostics::log(&format!("notification ({kind:?}): {title}"));
        if !self.quiet {
            crate::notify::show_toast(title.to_string(), body.to_string(), chat_id);
        }
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner).get_setting(key).ok().flatten()
    }

    fn save_setting(&mut self, key: &str, value: &str) {
        let result =
            self.store.lock().unwrap_or_else(PoisonError::into_inner).set_setting(key, value);
        if let Err(err) = result {
            self.error = Some(format!("Could not save: {err}").into());
        }
    }

    fn load_settings(&mut self) {
        self.sync_orchestrator_settings();
        if let Some(root) = self.setting(PROJECTS_ROOT_KEY) {
            self.projects_root = PathBuf::from(root);
        }
    }

    /// Where new projects are created, saved for next time.
    pub fn save_projects_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.save_setting(PROJECTS_ROOT_KEY, &root.to_string_lossy());
        self.projects_root = root;
        cx.notify();
    }

    /// Another launch (a clicked notification) asked for something: come
    /// forward (restoring a minimised window) and open the chat it names.
    pub fn on_activation(
        &mut self,
        activation: crate::instance::Activation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        restore_window(self.hwnd);
        window.activate_window();
        if let crate::instance::Activation::OpenChat(chat_id) = activation {
            let known = self.workspace.read(cx).chats().iter().any(|c| c.id == chat_id);
            if known {
                self.show_workspace(cx);
                self.workspace.update(cx, |w, cx| {
                    w.open_chat(&chat_id, crate::workspace::OpenMode::Replace, window, cx)
                });
            }
        }
        cx.notify();
    }

    /// Closes what covers the workspace (Settings), so a project or chat
    /// just opened is in view.
    pub fn show_workspace(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings(cx);
        }
        cx.notify();
    }

    /// Opens a project's latest chat (or a new one).
    pub fn open_project(&mut self, project_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = project_id.to_string();
        self.workspace.update(cx, |w, cx| w.open_project(&id, window, cx));
        self.show_workspace(cx);
    }

    /// Shows Mission Control.
    pub fn open_mission_control(&mut self, cx: &mut Context<Self>) {
        self.workspace.update(cx, |w, cx| w.set_overview(true, cx));
        self.show_workspace(cx);
    }

    /// The Orchestrator's `app_navigate` for what the workspace does not
    /// show itself: the plain projects window, Mission Control, a settings page.
    pub(super) fn navigate(&mut self, target: NavTarget, cx: &mut Context<Self>) {
        match target {
            NavTarget::Home => {
                self.workspace.update(cx, |w, cx| w.set_overview(false, cx));
                self.show_workspace(cx);
            }
            NavTarget::MissionControl => self.open_mission_control(cx),
            NavTarget::Settings(section) => {
                let current = self.settings.section;
                let section = section
                    .and_then(|name| settings::Section::ALL.into_iter().find(|s| s.label() == name))
                    .unwrap_or(current);
                self.open_settings(section, cx);
            }
            // Opened by the workspace, which then asks for the window.
            NavTarget::Project(_) | NavTarget::Chat(_) => self.show_workspace(cx),
        }
        cx.notify();
    }

    /// Lets the page show only where nothing GPUI draws can cover it: the
    /// Browser pane is open and no dialog, palette, Settings or bubble is up.
    fn place_browser(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(view) = self.browser_view.clone() else { return };
        let workspace = self.workspace.read(cx);
        let covered = self.settings_fx.is_visible(now)
            || self.orchestrator.docked
            || workspace.is_handoff_open()
            || workspace.is_bypass_confirm_open()
            || workspace.is_remove_worktree_open()
            || workspace.is_subchat_open()
            || workspace.is_avatar_picker_open()
            || self.palette.open
            || self.new_project.is_some();
        let allowed = !covered && workspace.is_side_shown(PaneTab::Browser);
        // The page's bottom-right corner follows the window's when the
        // Browser pane is at the bottom of the side column.
        let corners = (0., workspace.browser_corner_radius());
        view.update(cx, |view, cx| {
            view.set_corner_radius(corners, cx);
            view.set_allowed(allowed, cx);
        });
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let perf = crate::perf::enabled();
        if perf {
            crate::perf::render_started();
        }
        let now = Instant::now();
        glass::set(active_theme(window, cx));
        self.settings_fx.set(self.settings_open, now);
        self.publish_app_view(cx);
        self.sync_pet(cx);
        // The bubble's window speaks replies too; this covers it being closed.
        self.tick_orchestrator(cx);
        if self.settings_fx.is_animating(now) {
            window.request_animation_frame();
        }
        let settings_sheet = self.settings_fx.is_visible(now).then(|| {
            // Fades in while rising a few pixels.
            let shown = self.settings_fx.value(now);
            div()
                .absolute()
                .top(px(TITLE_BAR_HEIGHT + (1. - shown) * 8.))
                .left_0()
                .right_0()
                .bottom_0()
                .opacity(shown)
                .child(self.render_settings(window, cx))
        });
        self.place_browser(now, cx);
        let theme = active_theme(window, cx);
        let title_bar = self.render_title_bar(&theme, window, cx);
        let new_project = self.render_new_project(&theme, cx);
        let computer_strip = self.render_computer_strip(cx);
        let orchestrator = self.render_docked_orchestrator(window, cx);
        let palette = self.render_palette(window, cx);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.bg_sidebar)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .text_color(theme.text)
            // Tab and Shift+Tab move between controls; a click hides the focus rings.
            .key_context("BhippiShell")
            .on_action(|_: &bhippi_ui::focus::FocusNext, window, cx| {
                bhippi_ui::focus::move_focus(true, window, cx)
            })
            .on_action(|_: &bhippi_ui::focus::FocusPrev, window, cx| {
                bhippi_ui::focus::move_focus(false, window, cx)
            })
            // A click on the app's own UI takes keyboard focus back from a web page.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                bhippi_ui::focus::set_keyboard_active(false, cx);
                if let Some(web) = &this.web {
                    bhippi_browser::reclaim_focus(web.hwnd);
                }
            }))
            .child(title_bar)
            // Cached: the bubble, Settings and the title bar redraw the shell, not the workspace.
            .child(
                div().flex_1().min_h_0().child(
                    gpui::AnyView::from(self.workspace.clone())
                        .cached(gpui::StyleRefinement::default().size_full()),
                ),
            )
            .children(orchestrator)
            .children(settings_sheet)
            .children(new_project)
            .children(self.render_error(cx))
            .children(computer_strip)
            .children(palette)
            .when(perf, |root| root.child(crate::perf::probe()))
    }
}

impl Shell {
    /// ≡ ⊟ ‹ › [chats | grid]  Title  ……  ● Mic  ● Update  ◔ ›_ ⊕ 🗀 ⋯  – ☐ ×
    ///
    /// Empty parts of the bar move the window (and double-click maximises);
    /// the last three buttons are the real window's.
    fn render_title_bar(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let workspace = self.workspace.read(cx);
        let overview = workspace.is_overview();
        let sidebar_open = workspace.is_sidebar_open();
        let shown: Vec<PaneTab> =
            PaneTab::ALL.into_iter().filter(|t| workspace.is_side_shown(*t)).collect();
        let title = if overview {
            "Mission Control".to_string()
        } else {
            workspace.focused_chat_title().unwrap_or_else(|| "Bhippi OS".to_string())
        };

        let mode_pill = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(theme.bg_hover)
            .child(
                bar_button("mode-chats", Icon::Message, !overview, theme)
                    .w(px(30.))
                    .h(px(24.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workspace.update(cx, |w, cx| w.set_overview(false, cx));
                    })),
            )
            .child(
                bar_button("mode-overview", Icon::Grid, overview, theme)
                    .w(px(30.))
                    .h(px(24.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workspace.update(cx, |w, cx| w.set_overview(true, cx));
                    })),
            );

        let pane_toggle = |tab: PaneTab, glyph: Icon, cx: &mut Context<Self>| {
            bar_button(tab.label(), glyph, shown.contains(&tab), theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.workspace.update(cx, |w, cx| w.toggle_side_tab(tab, window, cx));
                },
            ))
        };

        let maximize_glyph = if window.is_maximized() { Icon::Restore } else { Icon::Maximize };
        div()
            .id("title-bar")
            .flex()
            .flex_none()
            .items_center()
            .h(px(TITLE_BAR_HEIGHT))
            .pl_2()
            .bg(theme.bg_sidebar)
            .border_b_1()
            .border_color(theme.border)
            .text_color(theme.text)
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .child(bar_button("menu", Icon::Menu, false, theme).on_click(cx.listener(
                        |this, _, _, cx| this.open_settings(settings::Section::General, cx),
                    )))
                    .child(
                        bar_button("toggle-sidebar", Icon::PanelLeft, false, theme)
                            .when(!sidebar_open, |b| b.bg(theme.bg_active))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace.update(cx, |w, cx| w.toggle_sidebar(cx));
                            })),
                    )
                    .child(bar_button("back", Icon::ChevronLeft, false, theme).opacity(0.5))
                    .child(bar_button("forward", Icon::ChevronRight, false, theme).opacity(0.5))
                    .child(div().w(px(6.)))
                    .child(mode_pill),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .ml_3()
                    .h(px(28.))
                    .px_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(icon(Icon::ChevronDown).size(px(14.)).text_color(theme.text_faint)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .pr_2()
                    .children(self.render_mic_indicator(theme, cx))
                    .children(self.render_update_badge(theme, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .pr_2()
                    .child(pane_toggle(PaneTab::Session, Icon::PanelRight, cx))
                    .child(pane_toggle(PaneTab::Terminal, Icon::Terminal, cx))
                    .child(pane_toggle(PaneTab::Diff, Icon::Diff, cx))
                    .child(pane_toggle(PaneTab::Browser, Icon::Globe, cx))
                    .child(pane_toggle(PaneTab::Files, Icon::Folder, cx))
                    .child(bar_button("more", Icon::Ellipsis, false, theme)),
            )
            .child(
                window_control("win-min", Icon::Minimize, false, theme)
                    .window_control_area(WindowControlArea::Min),
            )
            .child(
                window_control("win-max", maximize_glyph, false, theme)
                    .window_control_area(WindowControlArea::Max),
            )
            .child(
                window_control("win-close", Icon::Close, true, theme)
                    .window_control_area(WindowControlArea::Close),
            )
            .into_any_element()
    }

    fn render_error(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let message = self.error.clone()?;
        Some(
            div()
                .absolute()
                .top(px(TITLE_BAR_HEIGHT + 8.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("shell-error")
                        .occlude()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_2()
                        .rounded(px(RADIUS))
                        .bg(glass::card())
                        .border_1()
                        .border_color(glass::edge())
                        .shadow_lg()
                        .text_size(px(TEXT_UI))
                        .cursor_pointer()
                        .child(div().text_color(glass::danger()).child(message))
                        .child(icon(Icon::Close).size(px(14.)).text_color(glass::faint()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.error = None;
                            cx.notify();
                        })),
                ),
        )
    }
}

/// Whether the window is minimised to the taskbar.
#[cfg(windows)]
fn is_minimized(hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    // SAFETY: a plain query on this app's own window handle.
    unsafe { IsIconic(HWND(hwnd as *mut _)).as_bool() }
}

#[cfg(not(windows))]
fn is_minimized(_: isize) -> bool {
    false
}

/// Turns off the 1 px border Windows 11 draws round the window (the
/// rounded corners and the shadow stay). Older Windows ignores it.
fn hide_window_border(hwnd: isize) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
        /// `DWMWA_COLOR_NONE`: no border.
        const COLOR_NONE: u32 = 0xFFFF_FFFE;
        // SAFETY: sets a DWM attribute on this app's own window from a u32 that lives
        // for the call.
        unsafe {
            let _ = DwmSetWindowAttribute(
                HWND(hwnd as *mut _),
                DWMWA_BORDER_COLOR,
                (&COLOR_NONE as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Brings a minimised window back to where it was.
fn restore_window(hwnd: isize) {
    #[cfg(windows)]
    if is_minimized(hwnd) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, ShowWindow};
        // SAFETY: ShowWindow on this app's own window.
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_RESTORE);
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// A 32×28 title-bar icon button; `active` gives it the subtle filled square.
/// It takes the mouse from the title bar's drag area under it.
fn bar_button(
    id: &'static str,
    glyph: Icon,
    active: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let (hover_bg, hover_text) = (theme.bg_hover, theme.text);
    div()
        .id(id)
        .group(id)
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(32.))
        .h(px(28.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(active, |b| b.bg(theme.bg_active))
        .when(!active, |b| b.hover(move |s| s.bg(hover_bg)))
        .child(
            icon(glyph)
                .text_color(if active { theme.text } else { theme.text_muted })
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}

/// Minimize / maximize / close, Windows 11 style: 46 px wide, full height.
/// Windows itself handles them (the caller gives each its control area).
fn window_control(
    id: &'static str,
    glyph: Icon,
    close: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_bg: Rgba = if close { rgba(0xc42b1cff) } else { theme.bg_hover };
    let hover_text: Rgba = if close { rgba(0xffffffff) } else { theme.text };
    div()
        .id(id)
        .group(id)
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h_full()
        .hover(move |s| s.bg(hover_bg))
        .child(
            icon(glyph)
                .size(px(15.))
                .text_color(theme.text_muted)
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}
