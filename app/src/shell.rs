//! The OS shell: what you see when the app opens. A wallpaper, a slim menu
//! bar, a few quiet widgets and a dock; projects open as a window on top.

mod desktop;
mod dock;

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use bhippi_core::SharedStore;
use bhippi_protocol::{AgentEvent, ChatStatus};
use bhippi_services::{REFRESH_INTERVAL, WeatherConfig, WeatherReport, WeatherService};
use bhippi_ui::TextInput;
use bhippi_ui::theme::{FONT_UI, active_theme};
use chrono::{Local, TimeZone};
use gpui::{
    Animation, AnimationExt, Context, Entity, FontWeight, ObjectFit, Rgba, SharedString,
    StyledImage, Subscription, Window, div, ease_out_quint, img, prelude::*, px, rgba,
};

use crate::workspace::Workspace;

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

pub struct Shell {
    store: SharedStore,
    workspace: Entity<Workspace>,
    /// The projects window is on screen.
    window_open: bool,
    /// Bumped on every open so the opening animation plays again.
    opened: usize,
    maximized: bool,
    /// The wallpaper picker under the menu bar is open.
    picker_open: bool,
    assets: Option<PathBuf>,
    wallpaper: Option<PathBuf>,
    projects_root: PathBuf,
    arr: Option<String>,
    arr_input: Option<Entity<TextInput>>,
    new_project_input: Option<Entity<TextInput>>,
    today: TodayStats,
    weather: Arc<WeatherService>,
    /// Latest result: a report, or why there is none.
    weather_state: Option<Result<WeatherReport, String>>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        store: SharedStore,
        workspace: Entity<Workspace>,
        assets: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![cx.observe(&workspace, |this, _, cx| {
            this.refresh_today();
            cx.notify();
        })];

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

        let mut this = Self {
            store,
            workspace,
            window_open: false,
            opened: 0,
            maximized: false,
            picker_open: false,
            assets,
            wallpaper: None,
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
            _subscriptions: subscriptions,
        };
        this.load_settings();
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
            let default = self.assets.as_ref()?.join(DEFAULT_STILL);
            default.is_file().then_some(default)
        });
    }

    /// Sets the wallpaper to an image file and remembers it.
    pub fn set_wallpaper(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.save_setting(WALLPAPER_KEY, &path.to_string_lossy());
        self.wallpaper = Some(path);
        self.picker_open = false;
        cx.notify();
    }

    pub fn set_arr(&mut self, value: &str, cx: &mut Context<Self>) {
        let value = value.trim();
        self.save_setting(ARR_KEY, value);
        self.arr = (!value.is_empty()).then(|| value.to_string());
        self.arr_input = None;
        cx.notify();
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
        if !self.window_open {
            self.window_open = true;
            self.opened += 1;
        }
        cx.notify();
    }

    pub fn open_wallpaper_picker(&mut self, cx: &mut Context<Self>) {
        self.window_open = false;
        self.picker_open = true;
        cx.notify();
    }

    pub fn close_window(&mut self, cx: &mut Context<Self>) {
        self.window_open = false;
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
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the project a name.".into());
        }
        if name.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
            || name.ends_with('.')
        {
            return Err(
                "A project name cannot contain < > : \" / \\ | ? * or end with a dot.".into()
            );
        }
        let path = self.projects_root.join(name);
        if path.exists() {
            return Err(format!("{} already exists. Add it as a project instead.", path.display()));
        }
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("Could not create {}: {e}", path.display()))?;
        // A repository from the start, so parallel chats can get their own worktrees.
        let git = std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if !git.is_ok_and(|s| s.success()) {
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

    fn start_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let theme = active_theme(window, cx);
        let backdrop = match &self.wallpaper {
            Some(path) => img(path.clone())
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div().absolute().inset_0().bg(rgba(0x1c2430ff)).into_any_element(),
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
            .child(self.render_menu_bar(cx))
            .when(!self.window_open, |root| root.child(self.render_widgets(window, cx)))
            .when(self.window_open, |root| root.child(self.render_project_window(cx)))
            .child(self.render_dock(cx))
            .when(self.picker_open, |root| root.child(self.render_picker(cx)))
            .children(self.render_error(cx))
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
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Bhippi"))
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
                    cx.notify();
                },
            )))
            .child(div().flex_1())
            .when(running > 0, |bar| {
                bar.child(div().text_color(glass::muted()).child(format!("◐ {running} running")))
            })
            .when(waiting > 0, |bar| {
                bar.child(div().text_color(rgba(0xffcf70ff)).child(format!("● {waiting} need you")))
            })
            .when_some(self.menu_weather(), |bar, text| {
                bar.child(div().text_color(glass::muted()).child(text))
            })
            .child(div().child(now))
    }

    fn render_project_window(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (top, side, bottom) = if self.maximized { (30., 0., 0.) } else { (46., 28., 92.) };
        let radius = if self.maximized { 0. } else { 12. };
        let title_bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_3()
            .bg(rgba(0x232326ff))
            .border_b_1()
            .border_color(rgba(0xffffff12))
            .child(
                traffic_light("win-close", rgba(0xff5f57ff))
                    .on_click(cx.listener(|this, _, _, cx| this.close_window(cx))),
            )
            .child(
                traffic_light("win-hide", rgba(0xfebc2eff))
                    .on_click(cx.listener(|this, _, _, cx| this.close_window(cx))),
            )
            .child(traffic_light("win-zoom", rgba(0x28c840ff)).on_click(cx.listener(
                |this, _, _, cx| {
                    this.maximized = !this.maximized;
                    cx.notify();
                },
            )))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(glass::muted())
                    .child("Projects"),
            )
            .child(div().w(px(52.)));

        div()
            .absolute()
            .top(px(top))
            .left(px(side))
            .right(px(side))
            .bottom(px(bottom))
            .flex()
            .flex_col()
            .rounded(px(radius))
            .overflow_hidden()
            .border_1()
            .border_color(glass::edge())
            .shadow_2xl()
            .child(title_bar)
            .child(div().flex_1().min_h_0().child(self.workspace.clone()))
            .with_animation(
                ("project-window", self.opened),
                Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()),
                |window, t| window.opacity(t).mt(px((1. - t) * 24.)),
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
                    .child(div().text_color(glass::faint()).child("×"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    })),
            ),
        )
    }
}

impl Shell {
    /// Preset still images and the user's own file.
    fn render_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let stills: Vec<PathBuf> = self
            .assets
            .as_ref()
            .and_then(|a| std::fs::read_dir(a.join("wallpapers").join("still")).ok())
            .map(|dir| {
                let mut files: Vec<PathBuf> = dir
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "jpg" || x == "png"))
                    .collect();
                files.sort();
                files
            })
            .unwrap_or_default();

        let mut grid = div().flex().flex_wrap().gap_2();
        for (ix, path) in stills.into_iter().enumerate() {
            let selected = self.wallpaper.as_deref() == Some(path.as_path());
            let chosen = path.clone();
            grid = grid.child(
                div()
                    .id(("still", ix))
                    .w(px(132.))
                    .h(px(84.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .border_2()
                    .border_color(if selected { glass::text() } else { rgba(0x00000000) })
                    .cursor_pointer()
                    .child(img(path).size_full().object_fit(ObjectFit::Cover))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_wallpaper(chosen.clone(), cx)),
                    ),
            );
        }

        div()
            .id("wallpaper-picker")
            .absolute()
            .top(px(38.))
            .right(px(16.))
            .w(px(604.))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(px(14.))
            .bg(rgba(0x16161af2))
            .border_1()
            .border_color(glass::edge())
            .shadow_2xl()
            .child(div().text_size(px(11.)).text_color(glass::muted()).child("STILL"))
            .child(grid)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(glass::faint())
                    .child("Live wallpapers and your own video arrive with the video player."),
            )
            .child(
                div()
                    .id("wallpaper-file")
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff14)))
                    .child("Choose an image…")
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
            "{} {:.0}°",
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

fn traffic_light(id: &'static str, color: Rgba) -> gpui::Stateful<gpui::Div> {
    div().id(id).size(px(12.)).rounded_full().bg(color).cursor_pointer().hover(|s| s.opacity(0.8))
}
