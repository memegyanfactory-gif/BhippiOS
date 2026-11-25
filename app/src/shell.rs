//! The OS shell: what you see when the app opens. A wallpaper, a slim menu
//! bar, a few quiet widgets and a dock; projects open as a window on top.

mod accounts;
mod apps;
pub mod art;
mod browser_window;
pub mod computer;
mod desktop;
mod dock;
pub mod double_tap;
pub mod global_ctrl;
mod intro;
pub mod menu;
mod motion;
pub mod orchestrator;
mod palette;
pub mod settings;
mod settings_pages;
mod updates;
pub mod voice;
mod voice_ui;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_media::{
    IMAGE_EXTENSIONS, PlayerOptions, VIDEO_EXTENSIONS, VideoWallpaper, WallpaperEvent,
    is_video_path, thumbnail, to_render_image,
};
use bhippi_protocol::{AgentEvent, ChatStatus};
use bhippi_services::{REFRESH_INTERVAL, WeatherConfig, WeatherReport, WeatherService};
use bhippi_ui::TextInput;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{FONT_UI, Theme, active_theme};
use chrono::{Local, TimeZone};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, MouseButton, ObjectFit, RenderImage,
    Rgba, SharedString, StyledImage, Subscription, Window, div, img, prelude::*, px, rgba,
};

use self::dock::{DockKey, DockState};
use self::motion::{Presence, lerp};
use crate::browser::{BrowserView, WebServices};
use crate::workspace::{PaneTab, Workspace, WorkspaceEvent};

const WALLPAPER_KEY: &str = "wallpaper";
const ARR_KEY: &str = "arr.watchfiwn";
const PROJECTS_ROOT_KEY: &str = "projects_root";
const WEATHER_CITY_KEY: &str = "weather.city";
const WEATHER_DEVICE_KEY: &str = "weather.use_device_location";
/// The weather city until the user picks another.
pub const DEFAULT_CITY: &str = "Delhi, India";
/// Where new projects are created unless the user picks another folder.
pub const DEFAULT_PROJECTS_ROOT: &str = r"D:\Projects";
/// Shown until the user picks one: calm and readable behind white text.
const DEFAULT_STILL: &str = "wallpapers/still/07-sunset-cloudscape.jpg";
/// The live wallpaper a fresh install starts with.
const WALLPAPER_FPS: u32 = 24;
const DEFAULT_LIVE: &str = "wallpapers/live/01-misty-lake-trees.mp4";
/// Picker thumbnail size, in pixels.
const THUMB: (u32, u32) = (264, 168);
/// Corner radius of the floating project window (Windows 11 style).
const WINDOW_RADIUS: f32 = 8.;
/// Height of the project window's title bar.
const TITLE_BAR_HEIGHT: f32 = 44.;

/// The Projects folder: the saved setting, else [`DEFAULT_PROJECTS_ROOT`].
pub fn projects_root(store: &SharedStore) -> PathBuf {
    let saved = store.lock().unwrap_or_else(PoisonError::into_inner).get_setting(PROJECTS_ROOT_KEY);
    saved.ok().flatten().map_or_else(|| PathBuf::from(DEFAULT_PROJECTS_ROOT), PathBuf::from)
}

/// Translucent surfaces over the wallpaper. Fixed, not themed: the wallpaper
/// decides the backdrop, so these stay dark glass with light text.
pub(crate) mod glass {
    use gpui::{Rgba, rgba};
    pub fn bar() -> Rgba {
        rgba(0x10101266)
    }
    pub fn card() -> Rgba {
        rgba(0x16161a8c)
    }
    pub fn edge() -> Rgba {
        rgba(0xffffff1f)
    }
    pub fn text() -> Rgba {
        rgba(0xf5f5f7ff)
    }
    pub fn muted() -> Rgba {
        rgba(0xf5f5f7a6)
    }
    pub fn faint() -> Rgba {
        rgba(0xf5f5f766)
    }
}

/// What the "Today" widget shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TodayStats {
    pub chats: usize,
    pub messages: usize,
    pub tokens: u64,
    pub cost_usd: f64,
}

/// How the projects window comes and goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum WindowMotion {
    /// Scales from 96% and fades, in place.
    Scale,
    /// Grows out of (or shrinks into) the dock icon centred here.
    Dock(f32, f32),
}

pub struct Shell {
    store: SharedStore,
    workspace: Entity<Workspace>,
    /// The projects window is on screen.
    window_open: bool,
    /// The full browser window (from the dock) is on screen.
    browser_open: bool,
    browser_fx: Presence,
    /// The browser engine, when WebView2 started.
    web: Option<WebServices>,
    /// Bhippi's MCP server (chat, handoff, orchestration and browser tools).
    mcp: Option<Arc<bhippi_mcp::McpServer>>,
    browser_view: Option<Entity<BrowserView>>,
    maximized: bool,
    /// The startup intro's start, while it plays.
    intro: Option<Instant>,
    /// Takes the keyboard during the intro so any key skips it.
    focus: FocusHandle,
    /// The menu bar's "Bhippi" menu is open.
    menu_open: bool,
    menu_closed_at: Option<Instant>,
    dock: DockState,
    /// How the next open or close of the projects window should move.
    pending_motion: Option<WindowMotion>,
    window_motion: WindowMotion,
    window_fx: Presence,
    picker_fx: Presence,
    settings_fx: Presence,
    menu_fx: Presence,
    /// The wallpaper picker under the menu bar is open.
    picker_open: bool,
    /// The Bhippi window is the active window.
    app_active: bool,
    /// The Settings window is on screen.
    settings_open: bool,
    settings: settings::SettingsState,
    assets: Option<PathBuf>,
    wallpaper: Option<PathBuf>,
    /// The playing video when the wallpaper is a video.
    video: Option<Entity<VideoWallpaper>>,
    /// Picker thumbnails, made once in the background.
    thumbs: HashMap<PathBuf, Arc<RenderImage>>,
    thumbs_started: bool,
    projects_root: PathBuf,
    arr: Option<String>,
    arr_input: Option<Entity<TextInput>>,
    new_project_input: Option<Entity<TextInput>>,
    today: TodayStats,
    weather: Arc<WeatherService>,
    /// Latest result: a report, or why there is none.
    weather_state: Option<Result<WeatherReport, String>>,
    error: Option<SharedString>,
    /// The Orchestrator bubble (double-tap Ctrl).
    orchestrator: orchestrator::OrchestratorState,
    /// Voice: the mic, wake word and dictation (Settings › Voice).
    voice: voice_ui::VoiceState,
    /// Windows apps in the dock and the launcher.
    apps: apps::AppsState,
    /// Bhippi's own updates (Settings › Updates).
    updates: updates::UpdatesState,
    /// The Orchestrator's computer use.
    computer: computer::ComputerState,
    /// The command palette (Ctrl+K).
    palette: palette::PaletteState,
    /// No notifications (the smoke run).
    quiet: bool,
    /// The benchmark keeps the wallpaper playing behind the projects window.
    keep_wallpaper: bool,
    /// Today's counts are due to be refreshed.
    today_pending: bool,
    /// The window is borderless full screen (not the smoke run's framed one).
    full_screen: bool,
    /// The monitor the full-screen window was last fitted to.
    monitor: Option<bhippi_computer::monitor::Monitor>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        store: SharedStore,
        workspace: Entity<Workspace>,
        assets: Option<PathBuf>,
        web: Option<WebServices>,
        show_intro: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            // Nobody is looking at the wallpaper while another app is in front.
            cx.observe_window_activation(window, |this, window, cx| {
                this.app_active = window.is_window_active();
                this.sync_video(cx);
            }),
            // Today's counts read the store, so a burst of chat activity
            // refreshes them once, a moment later, not on every change.
            cx.observe(&workspace, |this, _, cx| this.schedule_today(cx)),
            // The Orchestrator's project_open brings the project window up.
            cx.subscribe_in(&workspace, window, |this, _, event: &WorkspaceEvent, window, cx| {
                match event {
                    WorkspaceEvent::ShowProject(_) => this.open_window(cx),
                    WorkspaceEvent::Navigate(target) => this.navigate(target.clone(), cx),
                    WorkspaceEvent::NewProject => {
                        this.close_window(cx);
                        this.start_new_project(window, cx);
                    }
                    WorkspaceEvent::Notify { kind, title, body, on_screen } => {
                        this.notify(*kind, title, body, *on_screen);
                    }
                }
            }),
            Self::watch_double_ctrl(cx),
            // Moved to another monitor (Win+Shift+Arrow), the full-screen window fills it.
            cx.observe_window_bounds(window, |this, window, _| this.follow_monitor(window)),
        ];

        // The clock in the menu bar and the widgets' numbers move on their own.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(20)).await;
                if this
                    .update(cx, |this, cx| {
                        this.refresh_today();
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        // One browser view serves the Browser pane and the dock's browser window.
        let browser_view = web.as_ref().map(|web| {
            let host = web.host.clone();
            cx.new(|cx| BrowserView::new(host, window, cx))
        });
        if let Some(view) = &browser_view {
            let view = view.clone();
            workspace.update(cx, |w, cx| w.set_web(view, window, cx));
        }
        // The workspace's bottom corners sit just inside the window's 1 px frame.
        workspace.update(cx, |w, cx| w.set_frame_radius(WINDOW_RADIUS - 1., cx));
        // The taskbar's name for the borderless window.
        window.set_window_title("Bhippi OS");
        Self::register_ctrl_taps(window, cx);
        let focus = cx.focus_handle();
        if show_intro {
            window.focus(&focus);
        }
        let ms = Duration::from_millis;
        let mut this = Self {
            store,
            workspace,
            window_open: false,
            browser_open: false,
            browser_fx: Presence::new(false, ms(300), ms(260)),
            web,
            mcp: None,
            browser_view,
            maximized: false,
            intro: show_intro.then(Instant::now),
            focus,
            menu_open: false,
            menu_closed_at: None,
            dock: DockState::default(),
            pending_motion: None,
            window_motion: WindowMotion::Scale,
            window_fx: Presence::new(false, ms(300), ms(260)),
            picker_fx: Presence::new(false, ms(200), ms(160)),
            settings_fx: Presence::new(false, ms(240), ms(180)),
            menu_fx: Presence::new(false, ms(150), ms(120)),
            picker_open: false,
            app_active: true,
            settings_open: false,
            settings: settings::SettingsState::default(),
            assets,
            wallpaper: None,
            video: None,
            thumbs: HashMap::new(),
            thumbs_started: false,
            projects_root: PathBuf::from(DEFAULT_PROJECTS_ROOT),
            arr: None,
            arr_input: None,
            new_project_input: None,
            today: TodayStats::default(),
            weather: Arc::new(WeatherService::new(WeatherConfig {
                city: DEFAULT_CITY.into(),
                use_device_location: true,
            })),
            weather_state: None,
            error: None,
            orchestrator: orchestrator::OrchestratorState::default(),
            voice: voice_ui::VoiceState::default(),
            apps: apps::AppsState::default(),
            computer: computer::ComputerState::default(),
            updates: updates::UpdatesState::default(),
            palette: palette::PaletteState::default(),
            quiet: false,
            keep_wallpaper: false,
            today_pending: false,
            full_screen: show_intro,
            monitor: show_intro
                .then(|| bhippi_computer::monitor::of_window(crate::browser::window_hwnd(window)))
                .flatten(),
            _subscriptions: subscriptions,
        };
        this.load_settings();
        // Settings › General, Terminal and Browser take effect at once.
        crate::prefs::apply_ui(&this.store, cx);
        this.settings.shells = bhippi_terminal::detect_shells();
        this.apply_terminal_prefs(cx);
        if let Some(web) = &this.web {
            web.host.set_homepage(crate::prefs::homepage(&this.store));
        }
        this.apply_wallpaper(cx);
        this.refresh_today();
        this.start_weather(cx);
        this
    }

    /// Fetches the weather now and then every [`REFRESH_INTERVAL`], off the UI thread.
    fn start_weather(&mut self, cx: &mut Context<Self>) {
        // CI and offline runs set this so no request leaves the machine.
        if std::env::var_os("BHIPPI_OFFLINE").is_some() {
            return;
        }
        let service = self.weather.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let svc = service.clone();
                let result = cx.background_spawn(async move { svc.refresh() }).await;
                let state = result.map_err(|e| e.to_string());
                if this
                    .update(cx, |this, cx| {
                        this.weather_state = Some(state);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(REFRESH_INTERVAL).await;
            }
        })
        .detach();
    }

    pub fn weather_report(&self) -> Option<&Result<WeatherReport, String>> {
        self.weather_state.as_ref()
    }

    pub fn workspace(&self) -> &Entity<Workspace> {
        &self.workspace
    }

    pub fn is_window_open(&self) -> bool {
        self.window_open
    }

    pub fn today(&self) -> &TodayStats {
        &self.today
    }

    pub fn wallpaper(&self) -> Option<&Path> {
        self.wallpaper.as_deref()
    }

    /// Gives the shell the MCP server (for the smoke run's checks).
    pub fn set_mcp(&mut self, mcp: Option<Arc<bhippi_mcp::McpServer>>) {
        self.mcp = mcp;
    }

    /// The MCP server agents reach Bhippi's tools through.
    pub fn mcp(&self) -> Option<&Arc<bhippi_mcp::McpServer>> {
        self.mcp.as_ref()
    }

    /// No notifications from this run (the smoke run).
    pub fn set_quiet(&mut self, quiet: bool) {
        self.quiet = quiet;
    }

    /// Shows a Windows notification unless it is off or the user is
    /// already looking at what it is about.
    fn notify(
        &mut self,
        kind: crate::notify::NotifyKind,
        title: &str,
        body: &str,
        on_screen: bool,
    ) {
        let seen = crate::notify::Visibility {
            app_active: self.app_active,
            window_open: self.window_open,
            chat_on_screen: on_screen,
        };
        let enabled = crate::notify::enabled(&self.store, kind);
        if !crate::notify::should_notify(kind, enabled, seen) {
            return;
        }
        crate::diagnostics::log(&format!("notification ({kind:?}): {title}"));
        if !self.quiet {
            crate::notify::show_toast(title.to_string(), body.to_string());
        }
    }

    /// Where new projects are created, for this run only (not saved).
    pub fn set_projects_root(&mut self, root: PathBuf) {
        self.projects_root = root;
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
        self.arr = self.setting(ARR_KEY).filter(|v| !v.trim().is_empty());
        let city = self.setting(WEATHER_CITY_KEY).filter(|c| !c.trim().is_empty());
        let device = self.setting(WEATHER_DEVICE_KEY).map(|v| v != "false");
        self.weather.set_config(WeatherConfig {
            city: city.unwrap_or_else(|| DEFAULT_CITY.into()),
            use_device_location: device.unwrap_or(true),
        });
        let saved = self.setting(WALLPAPER_KEY).map(PathBuf::from).filter(|p| p.is_file());
        self.wallpaper = saved.or_else(|| {
            let assets = self.assets.as_ref()?;
            [DEFAULT_LIVE, DEFAULT_STILL].iter().map(|p| assets.join(p)).find(|p| p.is_file())
        });
    }

    /// Sets the wallpaper to an image or a video file and remembers it.
    pub fn set_wallpaper(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.save_setting(WALLPAPER_KEY, &path.to_string_lossy());
        self.wallpaper = Some(path);
        self.picker_open = false;
        self.apply_wallpaper(cx);
        cx.notify();
    }

    /// Starts a video player for a video wallpaper (stopping any previous one),
    /// with a preset still to fall back on if the video cannot play.
    fn apply_wallpaper(&mut self, cx: &mut Context<Self>) {
        self.video = None;
        let Some(path) = self.wallpaper.clone().filter(|p| is_video_path(p)) else { return };
        let fallback = self.assets.as_ref().map(|a| a.join(DEFAULT_STILL));
        let video = cx.new(|cx| {
            // 24 fps looks as smooth for slow scenery and costs the GPU less than 30.
            let options = PlayerOptions { max_fps: WALLPAPER_FPS, ..PlayerOptions::default() };
            let video = VideoWallpaper::new(path, options, cx);
            match fallback {
                Some(still) if still.is_file() => video.with_fallback(still),
                _ => video,
            }
        });
        let shown = self.desktop_visible();
        video.update(cx, |v, _| v.set_visible(shown));
        cx.subscribe(&video, |this, _, event: &WallpaperEvent, cx| {
            let WallpaperEvent::VideoFailed(message) = event;
            this.error = Some(format!("The live wallpaper could not play: {message}").into());
            cx.notify();
        })
        .detach();
        self.video = Some(video);
    }

    /// The desktop is mostly hidden while the projects window is open, so the
    /// video pauses then and costs nothing.
    fn desktop_visible(&self) -> bool {
        self.keep_wallpaper
            || (self.app_active && !self.window_open && !self.browser_open && !self.settings_open)
    }

    fn sync_video(&mut self, cx: &mut Context<Self>) {
        let shown = self.desktop_visible();
        if let Some(video) = &self.video {
            video.update(cx, |v, _| v.set_visible(shown));
        }
    }

    /// Keeps the video wallpaper playing even behind the projects window (--perf).
    pub fn keep_wallpaper_playing(&mut self, cx: &mut Context<Self>) {
        self.keep_wallpaper = true;
        self.sync_video(cx);
    }

    /// Whether the Bhippi window is the active window.
    pub fn is_app_active(&self) -> bool {
        self.app_active
    }

    /// Whether a video wallpaper is playing right now.
    pub fn video_playing(&self, cx: &gpui::App) -> bool {
        self.video.as_ref().is_some_and(|v| v.read(cx).is_visible() && v.read(cx).error().is_none())
    }

    /// Changes the weather city and/or whether to use the device location,
    /// saves them, and fetches the weather again.
    pub fn set_weather(
        &mut self,
        city: Option<String>,
        use_device: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.weather.config();
        if let Some(city) = city {
            self.save_setting(WEATHER_CITY_KEY, &city);
            config.city = city;
        }
        if let Some(device) = use_device {
            self.save_setting(WEATHER_DEVICE_KEY, if device { "true" } else { "false" });
            config.use_device_location = device;
        }
        self.weather.set_config(config);
        self.refresh_weather_now(cx);
        cx.notify();
    }

    fn refresh_weather_now(&mut self, cx: &mut Context<Self>) {
        if std::env::var_os("BHIPPI_OFFLINE").is_some() {
            return;
        }
        let service = self.weather.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { service.refresh() }).await;
            this.update(cx, |this, cx| {
                this.weather_state = Some(result.map_err(|e| e.to_string()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Where new projects are created, saved for next time.
    pub fn save_projects_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.save_setting(PROJECTS_ROOT_KEY, &root.to_string_lossy());
        self.projects_root = root;
        cx.notify();
    }

    pub fn set_arr(&mut self, value: &str, cx: &mut Context<Self>) {
        let value = value.trim();
        self.save_setting(ARR_KEY, value);
        self.arr = (!value.is_empty()).then(|| value.to_string());
        self.arr_input = None;
        cx.notify();
    }

    /// Keeps the borderless full-screen window covering whichever monitor it
    /// is on. The smoke and benchmark runs keep their fixed-size framed window.
    fn follow_monitor(&mut self, window: &mut Window) {
        if !self.full_screen {
            return;
        }
        let hwnd = crate::browser::window_hwnd(window);
        let Some(monitor) = bhippi_computer::monitor::of_window(hwnd) else { return };
        if self.monitor != Some(monitor) {
            self.monitor = Some(monitor);
            bhippi_computer::monitor::fill(hwnd, monitor);
        }
    }

    /// Refreshes Today's counts in half a second, once for any number of calls meanwhile.
    fn schedule_today(&mut self, cx: &mut Context<Self>) {
        if self.today_pending {
            return;
        }
        self.today_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            this.update(cx, |this, cx| {
                this.today_pending = false;
                this.refresh_today();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Counts today's activity (since local midnight) from the store.
    fn refresh_today(&mut self) {
        let midnight = Local::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|t| Local.from_local_datetime(&t).earliest())
            .map_or(0, |t| t.timestamp_millis());
        let events = self
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .events_since(midnight, &["user-message", "usage"])
            .unwrap_or_default();
        let mut stats = TodayStats::default();
        let mut chats = std::collections::HashSet::new();
        for (chat_id, event) in &events {
            chats.insert(chat_id.as_str());
            match event {
                AgentEvent::UserMessage { .. } => stats.messages += 1,
                AgentEvent::Usage { input_tokens, output_tokens, cost_usd, .. } => {
                    stats.tokens += input_tokens.unwrap_or(0) + output_tokens.unwrap_or(0);
                    stats.cost_usd += cost_usd.unwrap_or(0.0);
                }
                _ => {}
            }
        }
        stats.chats = chats.len();
        self.today = stats;
    }

    pub fn open_window(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.browser_open = false;
        self.window_open = true;
        self.sync_video(cx);
        cx.notify();
    }

    pub fn open_wallpaper_picker(&mut self, cx: &mut Context<Self>) {
        self.window_open = false;
        self.picker_open = true;
        self.sync_video(cx);
        self.load_thumbnails(cx);
        cx.notify();
    }

    /// Minimises the projects window into its dock icon.
    pub fn close_window(&mut self, cx: &mut Context<Self>) {
        if self.window_open {
            self.pending_motion =
                self.dock.icon_centre(&DockKey::Projects).map(|(x, y)| WindowMotion::Dock(x, y));
        }
        self.window_open = false;
        self.sync_video(cx);
        cx.notify();
    }

    /// Opens the projects window on a project's latest chat (or a new one).
    pub fn open_project(&mut self, project_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = project_id.to_string();
        self.workspace.update(cx, |w, cx| w.open_project(&id, window, cx));
        self.open_window(cx);
    }

    /// Opens the projects window showing Mission Control.
    pub fn open_mission_control(&mut self, cx: &mut Context<Self>) {
        self.workspace.update(cx, |w, cx| w.set_overview(true, cx));
        self.open_window(cx);
    }

    /// Creates `<projects root>\<name>`, makes it a git repository, adds it as
    /// a project and opens a first chat in it.
    pub fn create_project(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<PathBuf, String> {
        // A repository from the start, so parallel chats can get their own worktrees.
        let created = bhippi_core::projects::create_project_folder(&self.projects_root, name)?;
        let path = created.path;
        if !created.git {
            self.error = Some("The project was created, but git init failed.".into());
        }

        let path_text = path.to_string_lossy().to_string();
        let project = self.workspace.update(cx, |w, cx| w.add_project(&path_text, window, cx));
        let Some(project) = project else {
            return Err("The folder was created but could not be added as a project.".into());
        };
        self.new_project_input = None;
        self.open_project(&project.id, window, cx);
        Ok(path)
    }

    pub(crate) fn start_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Project name", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let bhippi_ui::TextInputEvent::Submit(name) = event {
                if let Err(message) = this.create_project(name, window, cx) {
                    this.error = Some(message.into());
                }
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.new_project_input = Some(input);
        cx.notify();
    }

    fn start_arr_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.arr.clone().unwrap_or_default();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("e.g. $48,200", cx);
            input.set_max_lines(1, cx);
            input.set_text(current, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if let bhippi_ui::TextInputEvent::Submit(value) = event {
                this.set_arr(value, cx);
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.arr_input = Some(input);
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let perf = crate::perf::enabled();
        if perf {
            crate::perf::render_started();
        }
        let now = Instant::now();
        self.sync_motion(now);
        self.publish_app_view(cx);
        let fx = [
            &self.window_fx,
            &self.browser_fx,
            &self.picker_fx,
            &self.settings_fx,
            &self.menu_fx,
            &self.orchestrator.fx,
        ];
        if fx.iter().any(|p| p.is_animating(now)) {
            window.request_animation_frame();
        }
        let settings = self.settings_fx.value(now);
        let settings_window = if self.settings_fx.is_visible(now) {
            // Fades in while rising a few pixels.
            Some(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .top(px((1. - settings) * 8.))
                    .opacity(settings)
                    .child(self.render_settings(window, cx)),
            )
        } else {
            None
        };
        let picker = self.picker_fx.value(now);
        let picker_panel = self.picker_fx.is_visible(now).then(|| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .top(px((picker - 1.) * 4.))
                .opacity(picker)
                .child(self.render_picker(cx))
        });
        let menu = self.menu_fx.value(now);
        let menu_panel = self.menu_fx.is_visible(now).then(|| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px((menu - 1.) * 4.))
                .opacity(menu)
                .child(self.render_bhippi_menu(cx))
        });
        let project_window = self
            .window_fx
            .is_visible(now)
            .then(|| self.render_project_window(window, self.window_fx.value(now), cx));
        let browser_window = self
            .browser_fx
            .is_visible(now)
            .then(|| self.render_browser_window(window, self.browser_fx.value(now), cx));
        self.place_browser(now, cx);
        let dock = self.render_dock(window, cx);
        let launcher = self.render_launcher(cx);
        let app_menu = self.render_app_menu(window, cx);
        let computer_strip = self.render_computer_strip(cx);
        let orchestrator = self.render_orchestrator(window, cx);
        let intro = self.render_intro(window, cx);
        let palette = self.render_palette(window, cx);
        let theme = active_theme(window, cx);
        let backdrop = match (&self.video, &self.wallpaper) {
            (Some(video), _) => div().absolute().inset_0().child(video.clone()).into_any_element(),
            (None, Some(path)) => img(path.clone())
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            (None, None) => div().absolute().inset_0().bg(rgba(0x1c2430ff)).into_any_element(),
        };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(theme.bg)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .text_color(glass::text())
            .child(backdrop)
            // A light veil keeps white text readable on bright wallpapers.
            .child(div().absolute().inset_0().bg(rgba(0x00000026)))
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
            .when(!self.window_open && !self.browser_open && !self.apps.launcher_open, |root| {
                root.child(self.render_widgets(window, cx))
            })
            .children(project_window)
            .children(browser_window)
            .children(launcher)
            .child(dock)
            .children(app_menu)
            .child(self.render_menu_bar(cx))
            .children(picker_panel)
            .children(settings_window)
            .children(menu_panel)
            .children(self.render_error(cx))
            .children(orchestrator)
            .children(computer_strip)
            .children(palette)
            .children(intro)
            .when(perf, |root| root.child(crate::perf::probe()))
    }
}

impl Shell {
    /// Starts the show/hide transitions for whatever changed since the last frame.
    fn sync_motion(&mut self, now: Instant) {
        if self.window_fx.is_shown() != self.window_open {
            self.window_motion = self.pending_motion.unwrap_or(WindowMotion::Scale);
            self.window_fx.set(self.window_open, now);
        }
        self.pending_motion = None;
        self.browser_fx.set(self.browser_open, now);
        self.picker_fx.set(self.picker_open, now);
        self.settings_fx.set(self.settings_open, now);
        self.menu_fx.set(self.menu_open, now);
        self.orchestrator.fx.set(self.orchestrator.open, now);
    }
}

impl Shell {
    fn render_menu_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chats = self.workspace.read(cx).chats();
        let running = chats
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count();
        let waiting = chats.iter().filter(|c| c.status == ChatStatus::Waiting).count();
        let now = Local::now().format("%a %-d %b  %-I:%M %p").to_string();

        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(30.))
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .bg(glass::bar())
            .border_b_1()
            .border_color(glass::edge())
            .text_size(px(13.))
            .child(
                div()
                    .id("menu-bhippi")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .ml(px(-6.))
                    .px_2()
                    .py_0p5()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(self.menu_open, |item| item.bg(rgba(0xffffff2e)))
                    .hover(|s| s.bg(rgba(0xffffff1f)))
                    .child(img(art::mark()).size(px(16.)))
                    .child(div().font_weight(FontWeight::BOLD).child("Bhippi"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.toggle_bhippi_menu(cx)),
                    ),
            )
            .child(
                menu_item("menu-projects", "Projects")
                    .on_click(cx.listener(|this, _, _, cx| this.open_window(cx))),
            )
            .child(
                menu_item("menu-mission", "Mission Control")
                    .on_click(cx.listener(|this, _, _, cx| this.open_mission_control(cx))),
            )
            .child(menu_item("menu-wallpaper", "Wallpaper").on_click(cx.listener(
                |this, _, _, cx| {
                    this.picker_open = !this.picker_open;
                    this.load_thumbnails(cx);
                    cx.notify();
                },
            )))
            .child(menu_item("menu-settings", "Settings").on_click(
                cx.listener(|this, _, _, cx| this.open_settings(settings::Section::General, cx)),
            ))
            .child(div().flex_1())
            .children(self.render_mic_indicator(cx))
            .children(self.render_update_badge(cx))
            .when(running > 0, |bar| {
                bar.child(div().text_color(glass::muted()).child(format!("● {running} running")))
            })
            .when(waiting > 0, |bar| {
                bar.child(div().text_color(rgba(0xffcf70ff)).child(format!("● {waiting} need you")))
            })
            .when_some(self.menu_weather(), |bar, text| {
                bar.child(div().text_color(glass::muted()).child(text))
            })
            .child(div().child(now))
    }

    fn set_maximized(&mut self, maximized: bool, cx: &mut Context<Self>) {
        self.maximized = maximized;
        let radius = if maximized { 0. } else { WINDOW_RADIUS - 1. };
        self.workspace.update(cx, |w, cx| w.set_frame_radius(radius, cx));
        cx.notify();
    }

    /// The project window: a title bar over the workspace, in a rounded
    /// frame with a 1 px border and a soft shadow. Everything inside sits
    /// flush; only the corners that touch the frame are rounded.
    ///
    /// `shown` (0–1) is how far it has come in: it scales up from 96% as it
    /// fades in, or grows out of / shrinks into its dock icon.
    fn render_project_window(
        &self,
        window: &mut Window,
        shown: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = active_theme(window, cx);
        let theme = &theme;
        let (top, side, bottom) = if self.maximized { (30., 0., 0.) } else { (46., 28., 92.) };
        let radius = if self.maximized { 0. } else { WINDOW_RADIUS };
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let (x, y, w, h) = (side, top, vw - 2. * side, vh - top - bottom);
        let ((x, y, w, h), opacity) = match self.window_motion {
            WindowMotion::Scale => {
                let s = lerp(0.96, 1., shown);
                ((x + w * (1. - s) / 2., y + h * (1. - s) / 2., w * s, h * s), shown)
            }
            WindowMotion::Dock(cx_, cy_) => {
                let icon = dock::ICON;
                let rect = (
                    lerp(cx_ - icon / 2., x, shown),
                    lerp(cy_ - icon / 2., y, shown),
                    lerp(icon, w, shown),
                    lerp(icon, h, shown),
                );
                (rect, (shown * 1.6).min(1.))
            }
        };
        let moving = shown < 1.;

        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .opacity(opacity)
            .when(moving, |frame| frame.overflow_hidden())
            .flex()
            .flex_col()
            .rounded(px(radius))
            .bg(theme.bg_sidebar)
            .when(!self.maximized, |frame| frame.border_1().border_color(theme.window_border))
            .shadow_2xl()
            .child(self.render_title_bar(theme, (radius - 1.).max(0.), cx))
            // Cached: wallpaper frames and the clock redraw the shell, not the workspace.
            .child(
                div().flex_1().min_h_0().child(
                    gpui::AnyView::from(self.workspace.clone())
                        .cached(gpui::StyleRefinement::default().size_full()),
                ),
            )
            .into_any_element()
    }

    /// ≡ ⊟ ‹ › [chats | grid]  Title ⌄  ……  ◔ ›_ ⊕ 🗀 ⋯  – ☐ ×
    fn render_title_bar(
        &self,
        theme: &Theme,
        radius: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

        let maximize_glyph = if self.maximized { Icon::Restore } else { Icon::Maximize };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TITLE_BAR_HEIGHT))
            .pl_2()
            .bg(theme.bg_sidebar)
            .rounded_t(px(radius))
            .border_b_1()
            .border_color(theme.border)
            .text_color(theme.text)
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
                    .id("chat-title")
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .ml_3()
                    .h(px(28.))
                    .px_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.bg_hover))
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
                window_control("win-hide", Icon::Minimize, false, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.close_window(cx))),
            )
            .child(window_control("win-zoom", maximize_glyph, false, theme).on_click(cx.listener(
                |this, _, _, cx| {
                    let maximized = !this.maximized;
                    this.set_maximized(maximized, cx);
                },
            )))
            .child(
                window_control("win-close", Icon::Close, true, theme)
                    .when(!self.maximized, |b| b.rounded_tr(px(radius)))
                    .on_click(cx.listener(|this, _, _, cx| this.close_window(cx))),
            )
    }

    fn render_error(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let message = self.error.clone()?;
        Some(
            div().absolute().top(px(40.)).left_0().right_0().flex().justify_center().child(
                div()
                    .id("shell-error")
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .rounded(px(10.))
                    .bg(glass::card())
                    .border_1()
                    .border_color(glass::edge())
                    .text_size(px(13.))
                    .cursor_pointer()
                    .child(div().text_color(rgba(0xff8a80ff)).child(message))
                    .child(icon(Icon::Close).size(px(14.)).text_color(glass::faint()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    })),
            ),
        )
    }
}

impl Shell {
    /// The preset files of one kind (`live` or `still`), sorted by name.
    fn presets(&self, kind: &str) -> Vec<PathBuf> {
        let Some(dir) = self
            .assets
            .as_ref()
            .and_then(|a| std::fs::read_dir(a.join("wallpapers").join(kind)).ok())
        else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = dir
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                let ext = p.extension().and_then(|x| x.to_str()).unwrap_or_default().to_lowercase();
                VIDEO_EXTENSIONS.contains(&ext.as_str()) || IMAGE_EXTENSIONS.contains(&ext.as_str())
            })
            .collect();
        files.sort();
        files
    }

    /// Makes the picker's thumbnails once, one at a time off the UI thread.
    /// Video thumbnails need a decoder each, so they appear as they are ready.
    fn load_thumbnails(&mut self, cx: &mut Context<Self>) {
        if self.thumbs_started {
            return;
        }
        self.thumbs_started = true;
        let paths: Vec<PathBuf> =
            self.presets("live").into_iter().chain(self.presets("still")).collect();
        cx.spawn(async move |this, cx| {
            for path in paths {
                let source = path.clone();
                let made = cx
                    .background_spawn(
                        async move { thumbnail(&source, THUMB).ok().map(to_render_image) },
                    )
                    .await;
                let Some(image) = made else { continue };
                let alive = this.update(cx, |this, cx| {
                    this.thumbs.insert(path, image);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Live and still presets, and the user's own file.
    fn render_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let section = |title: &'static str, files: Vec<PathBuf>, cx: &mut Context<Self>| {
            let mut grid = div().flex().flex_wrap().gap_2();
            for path in files {
                let selected = self.wallpaper.as_deref() == Some(path.as_path());
                let live = is_video_path(&path);
                let chosen = path.clone();
                let picture = match self.thumbs.get(&path) {
                    Some(thumb) => img(thumb.clone()).size_full().into_any_element(),
                    None => div().size_full().bg(rgba(0xffffff0f)).into_any_element(),
                };
                grid = grid.child(
                    div()
                        .id(SharedString::from(format!("wp-{}", path.display())))
                        .relative()
                        .w(px(132.))
                        .h(px(84.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .border_2()
                        .border_color(if selected { glass::text() } else { rgba(0x00000000) })
                        .cursor_pointer()
                        .child(picture)
                        .when(live, |tile| {
                            tile.child(
                                div()
                                    .absolute()
                                    .bottom(px(4.))
                                    .left(px(4.))
                                    .px_1()
                                    .rounded(px(4.))
                                    .bg(rgba(0x000000a0))
                                    .text_size(px(10.))
                                    .child("LIVE"),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_wallpaper(chosen.clone(), cx)
                        })),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(11.)).text_color(glass::muted()).child(title))
                .child(grid)
        };
        let live = section("LIVE", self.presets("live"), cx);
        let still = section("STILL", self.presets("still"), cx);

        div()
            .id("wallpaper-picker")
            .absolute()
            .top(px(38.))
            .right(px(16.))
            .bottom(px(100.))
            .w(px(604.))
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .overflow_y_scroll()
            .rounded(px(14.))
            .bg(rgba(0x16161af2))
            .border_1()
            .border_color(glass::edge())
            .shadow_2xl()
            .child(live)
            .child(still)
            .child(
                div()
                    .id("wallpaper-file")
                    .flex_none()
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff14)))
                    .child("Choose your own video or image…")
                    .on_click(cx.listener(|this, _, _, cx| this.pick_wallpaper_file(cx))),
            )
    }

    fn pick_wallpaper_file(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use as wallpaper".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| this.set_wallpaper(path, cx)).ok();
        })
        .detach();
    }
}

impl Shell {
    fn menu_weather(&self) -> Option<String> {
        let report = self.weather_state.as_ref()?.as_ref().ok()?;
        Some(format!(
            "{} {:.0}Â°",
            desktop::icon_glyph(report.weather.icon, report.weather.is_day),
            report.weather.temperature_c
        ))
    }
}

fn menu_item(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_2()
        .py_0p5()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff1f)))
        .child(label)
}

/// A 32×28 title-bar icon button; `active` gives it the subtle filled square.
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
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h_full()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(
            icon(glyph)
                .size(px(15.))
                .text_color(theme.text_muted)
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}
