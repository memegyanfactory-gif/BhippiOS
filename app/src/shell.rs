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
pub mod load_card;
mod model_shop;
mod motion;
mod new_project;
mod notch;
mod orb;
mod orch_bar;
pub mod orchestrator;
mod organize;
mod palette;
pub mod phone;
mod phone_host;
mod providers;
pub mod settings;
mod settings_extra;
mod settings_harness;
mod settings_memory;
mod settings_pages;
mod settings_pet;
pub(crate) mod top_bar;
mod tour;
mod tray_ui;
mod updates;
pub mod voice;
mod voice_compose;
mod voice_phrases;
pub mod voice_talk;
mod voice_ui;
mod welcome;
pub mod window_state;

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_core::app_nav::NavTarget;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{FONT_UI, RADIUS, TEXT_UI, Theme, active_theme};
use gpui::{
    AnyElement, AnyWindowHandle, Context, Entity, FocusHandle, SharedString, Subscription, Window,
    WindowBounds, div, prelude::*, px,
};

use self::motion::Presence;
use crate::browser::{BrowserView, WebServices};
use crate::workspace::{PaneTab, Workspace, WorkspaceEvent};

const PROJECTS_ROOT_KEY: &str = "projects_root";
/// Where new projects are created unless the user picks another folder.
pub const DEFAULT_PROJECTS_ROOT: &str = r"D:\Projects";
/// Height of the top bar.
pub(crate) const TITLE_BAR_HEIGHT: f32 = bhippi_ui::theme::TOP_BAR_H;

/// The Projects folder: the saved setting, else [`DEFAULT_PROJECTS_ROOT`].
pub fn projects_root(store: &SharedStore) -> PathBuf {
    let saved = store.lock().unwrap_or_else(PoisonError::into_inner).get_setting(PROJECTS_ROOT_KEY);
    saved.ok().flatten().map_or_else(|| PathBuf::from(DEFAULT_PROJECTS_ROOT), PathBuf::from)
}

/// The surfaces Settings, dialogs and notices are drawn with, taken from the
/// current theme (set at the start of each frame), so every page follows
/// Light / Dark like the rest of the app. Named by role, not colour. Settings
/// now builds on `bhippi_ui::kit` (new pages take [`glass::theme`] and the
/// kit's components); these are the roles its pages still read.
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

    /// The whole theme for this frame (for the shared components).
    pub fn theme() -> Theme {
        THEME.get()
    }

    fn t() -> Theme {
        THEME.get()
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
        bhippi_ui::theme::with_alpha(colour, alpha)
    }
}

/// What quitting leads to, once unsaved files are dealt with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitTo {
    Close,
    /// Swap in the downloaded update and restart into it.
    Update,
}

/// The question before quitting with unsaved files, or while a video is
/// still being exported.
struct QuitAsk {
    to: QuitTo,
    files: Vec<String>,
    exports: bool,
    /// Save was chosen and is on its way (it may ask where new files go).
    saving: bool,
    /// Save could not save these.
    failed: bool,
    /// Keys go here meanwhile, not into the text behind it.
    focus: FocusHandle,
    /// What had the focus before, for Cancel.
    back: Option<FocusHandle>,
}

/// "a.rs", "a.rs and b.rs", "a.rs, b.rs and 3 more".
fn file_list(files: &[String]) -> String {
    match files {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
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
    /// Long work and the load limit (engine plan G3.23).
    pub load_card: Entity<load_card::LoadCard>,
    /// What the user writes on a visual round's card, with the card's id.
    round_note: Option<(u64, Entity<bhippi_ui::TextInput>)>,
    settings: settings::SettingsState,
    projects_root: PathBuf,
    /// The New project dialog, while open.
    new_project: Option<new_project::NewProjectDialog>,
    error: Option<SharedString>,
    error_timer: crate::notice::NoticeTimer,
    /// The Orchestrator bubble (double-tap Ctrl).
    orchestrator: orchestrator::OrchestratorState,
    /// Voice: the mic, wake word and dictation (Settings › Voice).
    voice: voice_ui::VoiceState,
    /// Bhippi's own updates (Settings › Updates).
    updates: updates::UpdatesState,
    /// The Orchestrator's computer use.
    computer: computer::ComputerState,
    /// Phone mode (Settings › Phone).
    phone: phone::PhoneState,
    /// The command palette (Ctrl+K).
    palette: palette::PaletteState,
    /// The pet (Settings › Pet).
    pet: settings_pet::PetState,
    /// No notifications (the smoke run).
    quiet: bool,
    /// Where the window last was while not minimised, saved on quit (not in
    /// the smoke and benchmark runs).
    bounds: Option<WindowBounds>,
    /// The top bar's open drop-down menu.
    bar_menu: Option<top_bar::BarMenu>,
    /// When a click outside last closed that menu.
    bar_menu_closed_at: Option<Instant>,
    /// Organize's open tab (Layout or Workspace).
    organize_tab: organize::OrganizeTab,
    /// The shared components' gallery (the smoke run's `primitives`).
    gallery: bool,
    /// The first-run welcome screen covers the window (until Get started).
    welcome: bool,
    /// The intro tour, while it is open.
    tour: Option<tour::TourState>,
    /// Quitting waits for Save, Discard or Cancel.
    quit_ask: Option<QuitAsk>,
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
                    WorkspaceEvent::SwitchTheme => {
                        this.run_palette_action(palette::PaletteAction::SwitchTheme, window, cx);
                    }
                    WorkspaceEvent::SettingChanged(_) => this.reapply_settings(window, cx),
                    WorkspaceEvent::Start(action) => match action {
                        crate::workspace::start::StartAction::TrySample => {
                            this.try_sample(window, cx);
                        }
                        crate::workspace::start::StartAction::Tour => {
                            this.open_tour(None, window, cx);
                        }
                    },
                    WorkspaceEvent::Notify { kind, title, body, on_screen, chat_id } => {
                        this.pet_heard(*kind, title, body);
                        this.notify(*kind, title, body, *on_screen, Some(chat_id.clone()));
                    }
                    WorkspaceEvent::ChatRequest(request) => {
                        this.on_chat_request(request, window, cx);
                    }
                    WorkspaceEvent::GetOpenModels => this.get_open_models(cx),
                    WorkspaceEvent::OpenProviderPage(agent_id) => {
                        this.open_provider_page(agent_id, cx);
                    }
                    WorkspaceEvent::AddAccount { agent_id, label, key } => {
                        this.add_account_from_picker(
                            agent_id,
                            label.as_deref(),
                            key.as_deref(),
                            window,
                            cx,
                        );
                    }
                    WorkspaceEvent::Dictate(view) => this.dictate_into(view.clone(), cx),
                    WorkspaceEvent::StopDictation { cancel } => this.stop_dictating(*cancel),
                    WorkspaceEvent::AllowComputer(chat_id) => this.allow_computer(chat_id, cx),
                }
            }),
            Self::watch_double_ctrl(cx),
            Self::watch_quit_escape(cx),
            // Typing makes the pet sit and watch, and no panel opens then.
            cx.observe_keystrokes(|this, _, _, cx| {
                this.pet_saw_typing();
                this.workspace.update(cx, |workspace, _| workspace.typed());
            }),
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
            // Ctrl+Q quits; the close button (and Alt+F4) hides the window to
            // the notification area, or closes it (which then quits). Either
            // way the window's place is saved.
            cx.on_app_quit(|this, _| {
                this.save_places();
                async {}
            })
            .detach();
        }
        let shell = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            if remember_window {
                shell.update(cx, |this, _| this.save_places()).ok();
            }
            // Settings › General › Keep running when closed (only while the
            // icon is there to bring it back).
            if crate::tray::close_hides() {
                crate::tray::hide_main();
                shell.update(cx, |this, _| this.hidden_to_tray()).ok();
                return false;
            }
            // Closing quits (`open_main`): unsaved files are asked about first.
            shell
                .update(cx, |this, cx| !this.ask_before_quit(QuitTo::Close, window, cx))
                .unwrap_or(true)
        });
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
            load_card: cx.new(load_card::LoadCard::new),
            round_note: None,
            settings: settings::SettingsState::default(),
            projects_root: PathBuf::from(DEFAULT_PROJECTS_ROOT),
            new_project: None,
            error: None,
            error_timer: Default::default(),
            orchestrator: orchestrator::OrchestratorState::default(),
            voice: voice_ui::VoiceState::default(),
            computer: computer::ComputerState::default(),
            phone: phone::PhoneState::default(),
            updates: updates::UpdatesState::default(),
            palette: palette::PaletteState::default(),
            pet: settings_pet::PetState::default(),
            quiet: false,
            bounds: None,
            bar_menu: None,
            bar_menu_closed_at: None,
            organize_tab: organize::OrganizeTab::Layout,
            gallery: false,
            welcome: false,
            tour: None,
            quit_ask: None,
            _subscriptions: subscriptions,
        };
        if remember_window {
            this.bounds = Some(window.window_bounds());
            // Never in the smoke and benchmark runs (their `welcome` screen
            // forces it).
            this.welcome =
                welcome::should_show(&this.store.lock().unwrap_or_else(PoisonError::into_inner));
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

    /// Saves where the app window is.
    fn save_places(&self) {
        if let Some(bounds) = &self.bounds {
            window_state::save(&self.store, bounds);
        }
        self.remember_splash();
    }

    /// What the next start's splash must know before the database is open.
    fn remember_splash(&self) {
        if let Some(dir) = crate::diagnostics::data_dir() {
            crate::splash::remember(
                &dir,
                crate::prefs::launch_animation(&self.store),
                Some(self.hwnd),
            );
        }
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

    /// Maximised or restored: the maximise button's glyph follows. (The
    /// working surface is inset, so the window's own corners need nothing.)
    fn sync_frame(&mut self, _: &Window, cx: &mut Context<Self>) {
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
        match activation {
            crate::instance::Activation::Stay => return,
            // `bhippi.exe --quit` (the installer): really quit, as Ctrl+Q
            // does (the icon is removed as the app quits). With unsaved files
            // it asks; the installer says Bhippi is still open and can retry.
            crate::instance::Activation::Quit => {
                self.request_quit(QuitTo::Close, window, cx);
                return;
            }
            crate::instance::Activation::SignInUrl { account_id, url } => {
                self.bring_back(window);
                self.on_sign_in_url(&account_id, url, cx);
                return;
            }
            _ => {}
        }
        self.bring_back(window);
        if let crate::instance::Activation::OpenChat(chat_id) = activation {
            let known = self.workspace.read(cx).chats().iter().any(|c| c.id == chat_id);
            if known {
                self.show_workspace(cx);
                self.workspace
                    .update(cx, |w, cx| w.open_chat(&chat_id, w.click_mode(false), window, cx));
            }
        }
        cx.notify();
    }

    /// Quits (or updates), after asking about files with unsaved changes.
    pub fn request_quit(&mut self, to: QuitTo, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ask_before_quit(to, window, cx) {
            self.finish_quit(to, cx);
        }
    }

    /// Opens the Save / Discard / Cancel question when files have unsaved
    /// changes or an export runs. False: neither is so, nothing to ask.
    fn ask_before_quit(&mut self, to: QuitTo, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let files = self.workspace.read(cx).unsaved_files(cx);
        let exports = bhippi_video_ui::exports::is_busy();
        if files.is_empty() && !exports {
            return false;
        }
        // The window may be hidden or minimised: the question must be seen.
        self.bring_back(window);
        // Asked again while it is open (the installer, Ctrl+Q twice).
        if self.quit_ask.is_none() {
            let (focus, back) = (cx.focus_handle(), window.focused(cx));
            window.focus(&focus);
            let (saving, failed) = (false, false);
            self.quit_ask = Some(QuitAsk { to, files, exports, saving, failed, focus, back });
        }
        cx.notify();
        true
    }

    fn finish_quit(&mut self, to: QuitTo, cx: &mut Context<Self>) {
        self.quit_ask = None;
        cx.notify();
        if bhippi_protocol::hands_tied() {
            return;
        }
        match to {
            QuitTo::Close => cx.quit(),
            QuitTo::Update => self.update_and_restart(cx),
        }
    }

    fn cancel_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.quit_ask.take().and_then(|ask| ask.back) {
            window.focus(&back);
        }
        cx.notify();
    }

    /// Esc is the question's Cancel. (An interceptor: the shell's own one
    /// takes Esc before a focused element would get it.)
    fn watch_quit_escape(cx: &mut Context<Self>) -> Subscription {
        let shell = cx.entity().downgrade();
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
                return;
            }
            shell
                .update(cx, |this, cx| {
                    if this.quit_ask.is_some() && window.window_handle() == this.main_window {
                        this.cancel_quit(window, cx);
                        cx.stop_propagation();
                    }
                })
                .ok();
        })
    }

    /// The question's Save: quits when everything was saved, else says what
    /// was not.
    fn save_and_quit(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.quit_ask.as_mut().filter(|a| !a.saving) else { return };
        ask.saving = true;
        let to = ask.to;
        cx.notify();
        let saving = self.workspace.update(cx, |w, cx| w.save_unsaved_files(cx));
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            this.update(cx, |this, cx| {
                let files = this.workspace.read(cx).unsaved_files(cx);
                // Cancelled while it saved: stay open.
                let Some(ask) = this.quit_ask.as_mut() else { return };
                if saved {
                    return this.finish_quit(to, cx);
                }
                ask.saving = false;
                ask.failed = true;
                ask.files = files;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The question before quitting with unsaved files, or with an export
    /// that is not ready.
    fn render_quit_ask(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let ask = self.quit_ask.as_ref()?;
        let saves = !ask.files.is_empty();
        let title = match (saves, ask.to) {
            (true, QuitTo::Close) => "Save your changes before quitting?",
            (true, QuitTo::Update) => "Save your changes before updating?",
            (false, QuitTo::Close) => "Quit while a video is being exported?",
            (false, QuitTo::Update) => "Update while a video is being exported?",
        };
        let leave = match (saves, ask.to) {
            (true, _) => "Discard",
            (false, QuitTo::Close) => "Quit anyway",
            (false, QuitTo::Update) => "Update anyway",
        };
        let verb = if ask.files.len() == 1 { "has" } else { "have" };
        let changes = saves.then(|| format!("{} {verb} unsaved changes.", file_list(&ask.files)));
        let exports = ask.exports.then_some(
            "The export stops. When you start it again later it goes on from what is done.",
        );
        let failed = ask.failed.then(|| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .text_color(theme.danger)
                .child(icon(Icon::AlertCircle).size(px(14.)).mt(px(2.)).flex_none())
                .child(div().flex_1().min_w_0().child(
                    "Not everything was saved: a file changed on disk or could not be written, \
                     or a new file was given no name. Cancel to look at it.",
                ))
        });
        Some(
            dialog::backdrop()
                .occlude()
                .track_focus(&ask.focus)
                .child(
                    dialog::card("quit-ask", 440., theme)
                        .child(dialog::icon_title(Icon::AlertCircle, title, theme))
                        .children(changes.map(|text| dialog::body(text, theme)))
                        .children(exports.map(|text| dialog::body(text, theme)))
                        .children(failed)
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "quit-cancel",
                                        "Cancel",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.cancel_quit(window, cx),
                                    )),
                                )
                                .child(
                                    dialog::button(
                                        "quit-discard",
                                        leave,
                                        ButtonKind::Danger,
                                        theme,
                                    )
                                    .when(ask.saving, |b| b.opacity(0.45).cursor_default())
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            if let Some(ask) =
                                                this.quit_ask.as_ref().filter(|a| !a.saving)
                                            {
                                                this.finish_quit(ask.to, cx);
                                            }
                                        },
                                    )),
                                )
                                .children(saves.then(|| {
                                    dialog::button(
                                        "quit-save",
                                        if ask.saving { "Saving…" } else { "Save" },
                                        ButtonKind::Primary,
                                        theme,
                                    )
                                    .when(ask.saving, |b| b.opacity(0.45).cursor_default())
                                    .on_click(cx.listener(|this, _, _, cx| this.save_and_quit(cx)))
                                })),
                        ),
                )
                .into_any_element(),
        )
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
                    .and_then(|name| bhippi_core::app_nav::settings_section(&name))
                    .and_then(settings::Section::from_label)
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
            || workspace.is_delete_chat_open()
            || workspace.is_missing_worktree_open()
            || workspace.is_subchat_open()
            || workspace.is_avatar_picker_open()
            || workspace.is_tree_floating()
            // The full-screen image viewer goes over every panel, and so
            // does a video on the whole screen.
            || workspace.is_image_viewer_open()
            || workspace.is_film_full(cx)
            || self.palette.open
            || self.new_project.is_some()
            // The top bar's menus open over the panels.
            || self.bar_menu.is_some()
            || self.welcome
            || self.quit_ask.is_some()
            || self.is_tour_open();
        let allowed = !covered && workspace.is_panel_visible(PaneTab::Browser);
        // The page's bottom corners follow the surface's where the Browser
        // panel touches them.
        let corners = workspace.browser_corner_radius();
        view.update(cx, |view, cx| {
            view.set_corner_radius(corners, cx);
            view.set_allowed(allowed, cx);
        });
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        bhippi_ui::render_stats::count("shell");
        // A new error notice leaves by itself after a few seconds.
        if let Some((generation, stay)) = self.error_timer.track(self.error.as_ref()) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(stay).await;
                this.update(cx, |this, cx| {
                    if this.error_timer.is_current(generation) {
                        this.error = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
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
                // The pet walks on Settings while it is open.
                .child(crate::pets::track(crate::pets::SETTINGS_KEY))
        });
        self.place_browser(now, cx);
        // The sidebar's version button shows the same update note as Settings.
        let update_note = self.update_badge();
        self.workspace.update(cx, |w, cx| w.set_update_note(update_note, cx));
        let theme = active_theme(window, cx);
        if self.welcome {
            return div()
                .relative()
                .size_full()
                .overflow_hidden()
                .bg(theme.bg)
                .font_family(FONT_UI)
                .text_color(theme.text)
                .key_context("BhippiShell")
                .on_action(|_: &bhippi_ui::focus::FocusNext, window, cx| {
                    bhippi_ui::focus::move_focus(true, window, cx)
                })
                .on_action(|_: &bhippi_ui::focus::FocusPrev, window, cx| {
                    bhippi_ui::focus::move_focus(false, window, cx)
                })
                .child(self.render_welcome(&theme, cx))
                .children(self.render_error(cx))
                .children(self.render_quit_ask(&theme, cx))
                .into_any_element();
        }
        let phone_request = self.render_phone_request(cx);
        self.make_round_note(cx);
        let approval_card = self.render_approval_card(cx);
        let title_bar = self.render_top_bar(&theme, window, cx);
        let new_project = self.render_new_project(&theme, cx);
        let computer_strip = self.render_computer_strip(window, cx);
        let orchestrator = self.render_docked_orchestrator(window, cx);
        let palette = self.render_palette(window, cx);
        let tour = self.render_tour(&theme, window, cx);
        let quit_ask = self.render_quit_ask(&theme, cx);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(gpui::rgb(0x090f1b))
            .when_some(
                cx.try_global::<crate::prefs::Backdrop>().and_then(|b| b.0.clone()),
                |root, path| {
                    use gpui::StyledImage;
                    root.child(
                        gpui::img(path).absolute().size_full().object_fit(gpui::ObjectFit::Cover),
                    )
                },
            )
            .child(div().absolute().size_full().bg(theme.bg_sidebar))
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
            .when(self.gallery, |root| {
                root.child(
                    div()
                        .absolute()
                        .top(px(TITLE_BAR_HEIGHT))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .child(bhippi_ui::kit::gallery(&theme, window, cx)),
                )
            })
            .children(orchestrator)
            .children(settings_sheet)
            .children(new_project)
            .children(self.render_error(cx))
            .children(computer_strip)
            // Long work: above the mascot's corner.
            .child(div().absolute().right_0().bottom(px(64.)).child(self.load_card.clone()))
            .children(palette)
            .children(approval_card)
            .children(phone_request)
            .children(tour)
            .children(quit_ask)
            .when(perf, |root| root.child(crate::perf::probe()))
            // Painted last: when a panel or message moved this frame, one
            // more frame tells the pet the final layout.
            .when(self.pet.is_running(), |root| {
                root.child(
                    gpui::canvas(
                        |_, _, _| {},
                        |_, _, window, _| {
                            if crate::pets::layout_moved(&bhippi_ui::pet_marks::painted()) {
                                window.refresh();
                            }
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }
}

impl Shell {
    fn render_error(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let message = self.error.clone()?;
        crate::diagnostics::log_notice("error toast", &message);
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
                        .child(icon(Icon::AlertCircle).size(px(15.)).text_color(glass::danger()))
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

/// Brings a minimised window back to where it was, and a window hidden to
/// the notification area back on screen. (A window never shown yet, in a
/// background start, is placed and shown by `activate_window`.)
fn restore_window(hwnd: isize) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsWindowVisible, SW_RESTORE, SW_SHOW, ShowWindow,
        };
        let handle = HWND(hwnd as *mut _);
        // SAFETY: ShowWindow on this app's own window.
        unsafe {
            if is_minimized(hwnd) {
                // Also shows it when it was hidden while minimised.
                let _ = ShowWindow(handle, SW_RESTORE);
            } else if !IsWindowVisible(handle).as_bool() && crate::tray::was_shown() {
                let _ = ShowWindow(handle, SW_SHOW);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

#[cfg(test)]
mod tests {
    use super::file_list;

    #[test]
    fn unsaved_files_are_named_and_counted() {
        let files = ["a.rs", "b.rs", "c.rs", "d.rs"].map(String::from);
        assert_eq!(file_list(&files[..1]), "a.rs");
        assert_eq!(file_list(&files[..2]), "a.rs and b.rs");
        assert_eq!(file_list(&files), "a.rs, b.rs and 2 more");
    }
}
