//! Settings keys and the pure rules behind them (Settings › General, Chats,
//! Permissions, Terminal, Browser, Git, MCP servers). Values live in the
//! store's settings table; this module parses them and applies the ones the
//! UI reads while drawing.

use std::path::PathBuf;
use std::sync::PoisonError;

use bhippi_core::SharedStore;
use bhippi_protocol::{Chat, ChatStatus, McpServerRef, StdioServer};
use bhippi_terminal::{ShellKind, ShellSpec, TerminalPrefs};
use bhippi_ui::theme::{Accent, Theme, UiPrefs, set_theme_override, set_ui_prefs};
use serde::{Deserialize, Serialize};

pub const THEME_KEY: &str = "ui.theme";
pub const CHAT_TEXT_SIZE_KEY: &str = "ui.chat_text_size";
pub const SEND_KEY_KEY: &str = "ui.send_key";
/// Settings › General › Accent: "toxic-green" (the default) or "neutral".
pub const ACCENT_KEY: &str = "ui.accent";
/// Settings › General › Launch animation: "on" (the default) or "off".
pub const LAUNCH_ANIMATION_KEY: &str = "ui.launch_animation";
pub const WORKSPACE_MODE_KEY: &str = "chats.workspace_mode";
pub const AUTO_ARCHIVE_KEY: &str = "chats.auto_archive_days";
/// Settings › Projects › "Agents plan multi-step work as a task list":
/// "on" (the default) or "off"; read by the core when a session starts.
pub const PLAN_TASKS_KEY: &str = bhippi_core::PLAN_TASKS_SETTING;
/// Settings › Projects › QA passes: 1–3 (default 2).
pub const QA_PASSES_KEY: &str = "chats.qa_passes";
/// Settings › Projects › "Run QA passes automatically after big tasks": "on" or "off" (default).
pub const AUTO_QA_KEY: &str = "chats.auto_qa";
/// Settings › General › Spelling: "on" (the default) or "off".
pub const SPELL_CHECK_KEY: &str = "ui.spell_check";
/// Settings › General › Autocorrect: "on" (the default) or "off".
pub const AUTOCORRECT_KEY: &str = "ui.autocorrect";
pub const BYPASS_ALLOWED_KEY: &str = bhippi_core::BYPASS_ALLOWED_SETTING;
pub const TERMINAL_SHELL_KEY: &str = "terminal.shell";
pub const TERMINAL_FONT_KEY: &str = "terminal.font_size";
pub const TERMINAL_SCROLLBACK_KEY: &str = "terminal.scrollback";
pub const TERMINAL_CURSOR_KEY: &str = "terminal.cursor_shape";
pub const TERMINAL_BLINK_KEY: &str = "terminal.cursor_blink";
pub const BROWSER_HOMEPAGE_KEY: &str = "browser.homepage";
pub const BROWSER_ALLOWED_SITES_KEY: &str = "browser.allowed_sites";
pub const BROWSER_DOWNLOADS_DIR_KEY: &str = "browser.downloads_dir";
pub const WORKTREES_ROOT_KEY: &str = "git.worktrees_root";
/// The Mobile pane: the model shown (a catalogue id, or "custom"), the
/// starred models (ids joined by commas), the typed size ("800x1280@2")
/// and the zoom ("fit" or a percentage).
pub const MOBILE_DEVICE_KEY: &str = "mobile.device";
pub const MOBILE_FAVORITES_KEY: &str = "mobile.favorites";
pub const MOBILE_CUSTOM_KEY: &str = "mobile.custom";
pub const MOBILE_ZOOM_KEY: &str = "mobile.zoom";
/// The Mobile pane: "android" (the default: Android models run as real
/// Android in the emulator, once it is set up) or "test" (the drawn test
/// screen); and the folder Android is kept in, when the user chose one.
pub const MOBILE_ENGINE_KEY: &str = "mobile.engine";
pub const MOBILE_HOME_KEY: &str = "mobile.home";
/// The address the Mobile pane's layout preview last showed.
pub const MOBILE_PREVIEW_URL_KEY: &str = "mobile.preview_url";
/// The folder the last screenshot or recording was saved in.
pub const MOBILE_SAVE_DIR_KEY: &str = "mobile.save_dir";
/// Set once the Mobile pane has been opened: from then on chats get the
/// phone tools, unless `mobile.agent_tools` is "off".
pub const MOBILE_USED_KEY: &str = "mobile.used";
pub const MOBILE_AGENT_TOOLS_KEY: &str = "mobile.agent_tools";
/// The id of Google's Android licence, once the user (never Bhippi or an
/// agent) has pressed Accept on its text.
pub const MOBILE_LICENSE_KEY: &str = "mobile.license_accepted";
pub const MCP_SERVERS_KEY: &str = "mcp.servers";
/// The Diff pane: side by side ("on") or unified, and wrapped long lines.
pub const DIFF_SPLIT_KEY: &str = "diff.split";
pub const DIFF_WRAP_KEY: &str = "diff.wrap";

/// Choices for auto-archive, in days (0 = never).
pub const AUTO_ARCHIVE_CHOICES: [u32; 5] = [0, 7, 14, 30, 90];
/// Choices for the terminal's scrollback, in lines.
pub const SCROLLBACK_CHOICES: [usize; 4] = [1_000, 5_000, 10_000, 50_000];
/// Choices for the terminal's text size.
pub const TERMINAL_FONT_CHOICES: [f32; 5] = [11., 12., 13., 14., 16.];

pub fn get(store: &SharedStore, key: &str) -> Option<String> {
    store.lock().unwrap_or_else(PoisonError::into_inner).get_setting(key).ok().flatten()
}

pub fn set(store: &SharedStore, key: &str, value: &str) -> Result<(), String> {
    store
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .set_setting(key, value)
        .map_err(|e| e.to_string())
}

/// The code editor's ⋯ menu: auto save ("on" / "off", off by default) and
/// whether its one-time hint was dismissed.
pub const EDITOR_AUTO_SAVE_KEY: &str = "editor.auto_save";
pub const EDITOR_AUTO_SAVE_HINT_KEY: &str = "editor.auto_save_hint_seen";

/// Loads the editor's settings into its global and saves them whenever
/// they change.
pub fn init_editor(store: &SharedStore, cx: &mut gpui::App) {
    use bhippi_editor::EditorSettings;
    let on = |key: &str| get(store, key).is_some_and(|v| v == "on");
    let loaded = EditorSettings {
        auto_save: on(EDITOR_AUTO_SAVE_KEY),
        auto_save_hint_seen: on(EDITOR_AUTO_SAVE_HINT_KEY),
    };
    loaded.set(cx);
    let store = store.clone();
    let mut last = loaded;
    cx.observe_global::<EditorSettings>(move |cx| {
        let now = EditorSettings::get(cx);
        if now == last {
            return;
        }
        let word = |b: bool| if b { "on" } else { "off" };
        if now.auto_save != last.auto_save {
            set(&store, EDITOR_AUTO_SAVE_KEY, word(now.auto_save)).ok();
        }
        if now.auto_save_hint_seen != last.auto_save_hint_seen {
            set(&store, EDITOR_AUTO_SAVE_HINT_KEY, word(now.auto_save_hint_seen)).ok();
        }
        last = now;
    })
    .detach();
}

/// Settings › Projects › Focus one project: the sidebar's project panel
/// shows only the active project's chats; the other projects stay as their
/// rows in the nav column (or tiles in the rail). Off: the panel lists every
/// project with its chats, the active one first. On unless turned off.
pub const FOCUS_PROJECT_KEY: &str = "sidebar.rail_focus";

pub fn focus_one_project(store: &SharedStore) -> bool {
    get(store, FOCUS_PROJECT_KEY).is_none_or(|v| v != "off")
}

/// Whether a cold start plays the launch splash (on unless turned off).
pub fn launch_animation(store: &SharedStore) -> bool {
    get(store, LAUNCH_ANIMATION_KEY).as_deref() != Some("off")
}

/// Settings › General › Minimize to the notification area: "on" or "off"
/// (the default: a minimised Bhippi stays on the taskbar, shown as open).
pub const TRAY_MINIMIZE_KEY: &str = "tray.minimize";
/// Settings › General › Keep running when closed: "on" (the default) or "off".
pub const TRAY_CLOSE_KEY: &str = "tray.close";
/// Set once the "still running in the notification area" hint was shown.
pub const TRAY_HINT_KEY: &str = "tray.hint_shown";

/// Minimising hides Bhippi from the taskbar, to the notification area (off
/// unless turned on).
pub fn minimize_to_tray(store: &SharedStore) -> bool {
    get(store, TRAY_MINIMIZE_KEY).as_deref() == Some("on")
}

/// The close button hides Bhippi to the notification area (on unless
/// turned off).
pub fn close_to_tray(store: &SharedStore) -> bool {
    get(store, TRAY_CLOSE_KEY).as_deref() != Some("off")
}

/// True the first time it is asked (then remembered): whether to show the
/// "still running" hint.
pub fn take_tray_hint(store: &SharedStore) -> bool {
    if get(store, TRAY_HINT_KEY).as_deref() == Some("1") {
        return false;
    }
    let _ = set(store, TRAY_HINT_KEY, "1");
    true
}

/// Settings › Providers: agents switched off for chats, by id, one per line.
pub const PROVIDERS_OFF_KEY: &str = bhippi_core::providers::PROVIDERS_OFF_KEY;

/// Agents switched off for chats (their toggle on Settings › Providers).
/// The user's favourite models (`agent::model`), starred in the model picker.
pub const FAVORITE_MODELS_KEY: &str = "models.favorites";

/// The favourite models, as `bhippi_ui::favorite_key` strings.
pub fn favorite_models(store: &SharedStore) -> Vec<String> {
    get(store, FAVORITE_MODELS_KEY)
        .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
        .unwrap_or_default()
}

/// Stars or unstars a model; returns the new list.
pub fn toggle_favorite_model(store: &SharedStore, agent_id: &str, model_id: &str) -> Vec<String> {
    let key = bhippi_ui::favorite_key(agent_id, model_id);
    let mut favorites = favorite_models(store);
    if let Some(at) = favorites.iter().position(|k| *k == key) {
        favorites.remove(at);
    } else {
        favorites.push(key);
    }
    if let Ok(json) = serde_json::to_string(&favorites) {
        let _ = set(store, FAVORITE_MODELS_KEY, &json);
    }
    favorites
}

pub fn providers_off(store: &SharedStore) -> Vec<String> {
    parse_providers_off(get(store, PROVIDERS_OFF_KEY).as_deref().unwrap_or(""))
}

fn parse_providers_off(text: &str) -> Vec<String> {
    bhippi_core::providers::parse_off(text)
}

/// Whether chats may use the agent (on unless switched off).
pub fn provider_on(store: &SharedStore, agent_id: &str) -> bool {
    !providers_off(store).iter().any(|id| id == agent_id)
}

/// Switches an agent on or off for chats.
pub fn set_provider_on(store: &SharedStore, agent_id: &str, on: bool) -> Result<(), String> {
    let mut off = providers_off(store);
    off.retain(|id| id != agent_id);
    if !on {
        off.push(agent_id.to_string());
        off.sort();
    }
    set(store, PROVIDERS_OFF_KEY, &off.join("\n"))
}

/// Light, dark, or whatever Windows uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
    Lagoon,
    Iris,
    Custom,
}

impl ThemePref {
    pub const ALL: [Self; 6] =
        [Self::System, Self::Light, Self::Dark, Self::Lagoon, Self::Iris, Self::Custom];

    pub fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "dark" => Self::Dark,
            "lagoon" => Self::Lagoon,
            "iris" => Self::Iris,
            "custom" => Self::Custom,
            _ => Self::System,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Lagoon => "lagoon",
            Self::Iris => "iris",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Lagoon => "Lagoon",
            Self::Iris => "Iris",
            Self::Custom => "Glass",
        }
    }

    /// The next one in System → Light → Dark order (the palette's "Switch theme").
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark | Self::Custom => Self::System,
            Self::Lagoon => Self::Iris,
            Self::Iris => Self::Custom,
        }
    }

    fn theme(self) -> Option<Theme> {
        match self {
            Self::System => None,
            Self::Light => Some(Theme::light()),
            Self::Dark => Some(Theme::dark()),
            Self::Lagoon => Some(glass_theme(0x51e2cd, 0.76)),
            Self::Iris => Some(glass_theme(0xc3a0ff, 0.76)),
            Self::Custom => Some(glass_theme(0x86bdff, 0.68)),
        }
    }
}

pub const WALLPAPER: &str = "ui.wallpaper";
pub const GLASS_TINT: &str = "ui.glass_tint";
pub const GLASS_DEPTH: &str = "ui.glass_depth";

pub struct Backdrop(pub Option<std::path::PathBuf>);
impl gpui::Global for Backdrop {}

fn glass_theme(tint: u32, opacity: f32) -> Theme {
    use bhippi_ui::theme::{mix, with_alpha};
    let mut t = Theme::dark();
    let color = gpui::rgb(tint);
    let surface = |amount| mix(gpui::rgb(0x080d18), color, amount);
    t.bg = with_alpha(surface(0.075), opacity);
    t.bg_sidebar = with_alpha(surface(0.045), opacity);
    t.bg_raised = with_alpha(surface(0.14), 0.94);
    t.panel = with_alpha(surface(0.095), opacity);
    t.popover = with_alpha(surface(0.12), 0.97);
    t.window_border = with_alpha(color, 0.32);
    t.focus_ring = color;
    t.selection = with_alpha(color, 0.26);
    t.link = color;
    t.progress = color;
    t.bg_hover = surface(0.19);
    t.bg_active = surface(0.25);
    t.border = with_alpha(color, 0.23);
    t.text_muted = gpui::rgb(0xc2ccdf);
    t.user_bubble = surface(0.16);
    t.code_bg = surface(0.055);
    t.accent = color;
    t.accent_green = color;
    t
}

pub fn theme_pref(store: &SharedStore) -> ThemePref {
    get(store, THEME_KEY).map_or(ThemePref::System, |v| ThemePref::parse(&v))
}

pub fn ui_prefs_from(store: &SharedStore) -> UiPrefs {
    let size = get(store, CHAT_TEXT_SIZE_KEY)
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|s| (10. ..=24.).contains(s))
        .unwrap_or(UiPrefs::CHAT_TEXT_SIZE);
    UiPrefs {
        chat_text_size: size,
        ctrl_enter_sends: get(store, SEND_KEY_KEY).as_deref() == Some("ctrl-enter"),
        accent: Accent::parse(get(store, ACCENT_KEY).as_deref()),
        qa_passes: qa_passes(get(store, QA_PASSES_KEY).as_deref()),
        auto_qa: get(store, AUTO_QA_KEY).as_deref() == Some("on"),
        spell_check: get(store, SPELL_CHECK_KEY).as_deref() != Some("off"),
        autocorrect: get(store, AUTOCORRECT_KEY).as_deref() != Some("off"),
    }
}

/// The stored QA pass count, kept within 1–3 (default 2).
pub fn qa_passes(value: Option<&str>) -> u8 {
    value
        .and_then(|v| v.trim().parse::<u8>().ok())
        .map_or(UiPrefs::QA_PASSES, |n| n.clamp(1, UiPrefs::QA_PASSES_MAX))
}

/// Applies the theme and UI preferences to every window.
pub fn apply_ui(store: &SharedStore, cx: &mut gpui::App) {
    // The composer's menu changes spelling choices itself; keep them.
    let saver = store.clone();
    cx.set_global(bhippi_ui::theme::UiPrefsSaver(std::rc::Rc::new(move |p: UiPrefs, _| {
        let on = |b: bool| if b { "on" } else { "off" };
        let _ = set(&saver, SPELL_CHECK_KEY, on(p.spell_check));
        let _ = set(&saver, AUTOCORRECT_KEY, on(p.autocorrect));
    })));
    let pref = theme_pref(store);
    let mut theme = pref.theme();
    let mut file = None;
    if pref == ThemePref::Custom {
        let tint = match get(store, GLASS_TINT).as_deref() {
            Some("rose") => 0xff99ba,
            Some("mint") => 0x7ce7ba,
            Some("gold") => 0xffce85,
            _ => 0x86bdff,
        };
        let opacity = match get(store, GLASS_DEPTH).as_deref() {
            Some("clear") => 0.48,
            Some("dense") => 0.86,
            _ => 0.65,
        };
        theme = Some(glass_theme(tint, opacity));
        file = get(store, WALLPAPER)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_file());
    }
    cx.set_global(Backdrop(file));
    set_theme_override(theme, cx);
    set_ui_prefs(ui_prefs_from(store), cx);
}

/// Where a chat works when it is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceModePref {
    /// The first chat in a project shares its folder; later ones get worktrees.
    #[default]
    Auto,
    /// Every chat works in the project folder.
    Shared,
    /// Every chat gets its own worktree (git projects only).
    Worktree,
}

impl WorkspaceModePref {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Shared, Self::Worktree];

    pub fn parse(value: &str) -> Self {
        match value {
            "shared" => Self::Shared,
            "worktree" => Self::Worktree,
            _ => Self::Auto,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Shared => "Shared folder",
            Self::Worktree => "Own worktree",
        }
    }
}

pub fn workspace_mode(store: &SharedStore) -> WorkspaceModePref {
    get(store, WORKSPACE_MODE_KEY)
        .map_or_else(WorkspaceModePref::default, |v| WorkspaceModePref::parse(&v))
}

/// Whether a new chat should get its own worktree, given how many other
/// chats the project has and whether it is a git repository.
pub fn should_isolate(mode: WorkspaceModePref, other_chats: usize, is_repo: bool) -> bool {
    is_repo
        && match mode {
            WorkspaceModePref::Auto => other_chats > 0,
            WorkspaceModePref::Shared => false,
            WorkspaceModePref::Worktree => true,
        }
}

pub fn auto_archive_days(store: &SharedStore) -> u32 {
    get(store, AUTO_ARCHIVE_KEY).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Chats untouched for `days` (by `updated_at`, in ms) that may be archived:
/// not pinned, not already archived, and not running, queued or waiting.
pub fn archive_due(chats: &[Chat], days: u32, now_ms: i64) -> Vec<String> {
    if days == 0 {
        return Vec::new();
    }
    let cutoff = now_ms - i64::from(days) * 86_400_000;
    chats
        .iter()
        .filter(|c| !c.archived && !c.pinned && c.updated_at < cutoff)
        .filter(|c| {
            !matches!(c.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
        })
        .map(|c| c.id.clone())
        .collect()
}

/// The setting with an agent's default model for new chats.
pub fn agent_model_key(agent_id: &str) -> String {
    format!("agent.{agent_id}.default_model")
}

/// The setting with an agent's default reasoning effort for new chats.
pub fn agent_effort_key(agent_id: &str) -> String {
    format!("agent.{agent_id}.default_effort")
}

/// Settings › Models & Keys: the model and effort new chats with this agent
/// start with (`None`: the CLI's own default).
pub fn agent_defaults(store: &SharedStore, agent_id: &str) -> (Option<String>, Option<String>) {
    let read =
        |key: String| get(store, &key).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    (read(agent_model_key(agent_id)), read(agent_effort_key(agent_id)))
}

/// Saves an agent's defaults; `None` clears them. A new model clears the
/// effort when that model does not offer it.
pub fn save_agent_defaults(
    store: &SharedStore,
    agent_id: &str,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<(), String> {
    set(store, &agent_model_key(agent_id), model.unwrap_or(""))?;
    set(store, &agent_effort_key(agent_id), effort.unwrap_or(""))
}

/// The setting with the program an agent runs, when the user chose one
/// (Settings › Providers › agent › Program path).
pub fn agent_program_key(agent_id: &str) -> String {
    format!("agent.{agent_id}.program")
}

/// The program path the user set for an agent, if any.
pub fn agent_program(store: &SharedStore, agent_id: &str) -> Option<PathBuf> {
    get(store, &agent_program_key(agent_id))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Saves (or with `None`, clears) an agent's program path and hands it to
/// the adapters, which try it first from the next detection or session on.
pub fn save_agent_program(
    store: &SharedStore,
    agent_id: &str,
    path: Option<&std::path::Path>,
) -> Result<(), String> {
    let value = path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    set(store, &agent_program_key(agent_id), &value)?;
    bhippi_adapters::locate::set_program_override(agent_id, path.map(PathBuf::from));
    Ok(())
}

/// Hands every saved program path to the adapters (at startup).
pub fn apply_agent_programs<'a>(store: &SharedStore, agent_ids: impl IntoIterator<Item = &'a str>) {
    for id in agent_ids {
        bhippi_adapters::locate::set_program_override(id, agent_program(store, id));
    }
}

/// The effort to keep when the model changes: the old one if the new model
/// offers it, else none.
pub fn effort_for_model(efforts: &[String], current: Option<&str>) -> Option<String> {
    current.filter(|e| bhippi_protocol::effort_offered(efforts, e)).map(str::to_string)
}

/// Bypass permissions is off until the user confirms it once.
pub fn bypass_allowed(store: &SharedStore) -> bool {
    get(store, BYPASS_ALLOWED_KEY).as_deref() == Some("on")
}

/// Settings › Terminal, with the saved shell resolved against what is installed.
pub fn terminal_prefs(store: &SharedStore, installed: &[ShellSpec]) -> TerminalPrefs {
    let saved = get(store, TERMINAL_SHELL_KEY).and_then(|v| ShellKind::parse(&v));
    let font = get(store, TERMINAL_FONT_KEY)
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|s| (8. ..=28.).contains(s))
        .unwrap_or(TerminalPrefs::FONT_SIZE);
    let scrollback = get(store, TERMINAL_SCROLLBACK_KEY)
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| (100..=200_000).contains(n))
        .unwrap_or(bhippi_terminal::terminal::DEFAULT_SCROLLBACK);
    let cursor = bhippi_terminal::CursorPrefs {
        shape: bhippi_terminal::CursorShapePref::parse(
            &get(store, TERMINAL_CURSOR_KEY).unwrap_or_default(),
        ),
        // Blinks unless turned off.
        blink: get(store, TERMINAL_BLINK_KEY).is_none_or(|v| v != "off"),
    };
    TerminalPrefs {
        shell: bhippi_terminal::shells::pick(saved, installed),
        font_size: font,
        scrollback,
        cursor,
    }
}

/// The browser's homepage as typed (normalised by the browser), if any.
pub fn homepage(store: &SharedStore) -> Option<String> {
    get(store, BROWSER_HOMEPAGE_KEY).filter(|h| !h.trim().is_empty())
}

/// Sites every agent may use without asking (Settings › Browser › Allowed sites).
pub fn allowed_sites(store: &SharedStore) -> Vec<String> {
    get(store, BROWSER_ALLOWED_SITES_KEY)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

pub fn save_allowed_sites(store: &SharedStore, sites: &[String]) {
    if let Ok(json) = serde_json::to_string(sites) {
        let _ = set(store, BROWSER_ALLOWED_SITES_KEY, &json);
    }
}

/// Where the browser saves downloads: the chosen folder, else the user's Downloads.
pub fn downloads_dir(store: &SharedStore) -> PathBuf {
    get(store, BROWSER_DOWNLOADS_DIR_KEY)
        .filter(|p| !p.trim().is_empty())
        .map_or_else(bhippi_browser::default_downloads_dir, PathBuf::from)
}

/// Where chat worktrees go: the saved folder, else `<data>/worktrees`.
pub fn worktrees_root(store: &SharedStore, data_dir: &std::path::Path) -> PathBuf {
    get(store, WORKTREES_ROOT_KEY)
        .filter(|p| !p.trim().is_empty())
        .map_or_else(|| data_dir.join("worktrees"), PathBuf::from)
}

/// An MCP server the user added (Settings › MCP servers): a command the
/// agent starts, or an HTTP URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraMcpServer {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
}

impl ExtraMcpServer {
    /// What the agents get: HTTP when there is a URL, else a command.
    pub fn to_ref(&self) -> McpServerRef {
        McpServerRef {
            name: self.name.clone(),
            url: self.url.clone(),
            headers: Vec::new(),
            stdio: (self.url.is_empty() && !self.command.is_empty()).then(|| StdioServer {
                command: self.command.clone(),
                args: self.args.clone(),
                env: Vec::new(),
            }),
        }
    }

    /// One line for the list: the URL, or the command and its arguments.
    pub fn target(&self) -> String {
        if !self.url.is_empty() {
            return self.url.clone();
        }
        let mut parts = vec![quote(&self.command)];
        parts.extend(self.args.iter().map(|a| quote(a)));
        parts.join(" ")
    }
}

fn quote(part: &str) -> String {
    if part.contains(' ') { format!("\"{part}\"") } else { part.to_string() }
}

pub fn mcp_servers(store: &SharedStore) -> Vec<ExtraMcpServer> {
    get(store, MCP_SERVERS_KEY)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

pub fn save_mcp_servers(store: &SharedStore, servers: &[ExtraMcpServer]) -> Result<(), String> {
    let json = serde_json::to_string(servers).map_err(|e| e.to_string())?;
    set(store, MCP_SERVERS_KEY, &json)
}

/// Splits a command line on spaces, keeping "quoted parts" together.
pub fn split_command_line(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for ch in line.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    parts.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        parts.push(current);
    }
    parts
}

/// A new server from the form's two fields, or why it cannot be added.
/// `target` is an `http(s)://` URL or a command line.
pub fn parse_mcp_server(
    name: &str,
    target: &str,
    existing: &[ExtraMcpServer],
) -> Result<ExtraMcpServer, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the server a name.".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("Use letters, digits, - and _ in the name.".into());
    }
    if name.eq_ignore_ascii_case("bhippi") {
        return Err("\"bhippi\" is Bhippi's own server; pick another name.".into());
    }
    if existing.iter().any(|s| s.name.eq_ignore_ascii_case(name)) {
        return Err(format!("A server named \"{name}\" is already in the list."));
    }
    let target = target.trim();
    if target.is_empty() {
        return Err("Enter a command (e.g. npx -y @scope/server) or an http(s) URL.".into());
    }
    let lower = target.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        if target.contains(' ') {
            return Err("A URL cannot contain spaces.".into());
        }
        return Ok(ExtraMcpServer {
            name: name.into(),
            command: String::new(),
            args: Vec::new(),
            url: target.into(),
        });
    }
    let mut parts = split_command_line(target).into_iter();
    let command = parts.next().unwrap_or_default();
    Ok(ExtraMcpServer { name: name.into(), command, args: parts.collect(), url: String::new() })
}

// ---------------------------------------------------------------- 3D & engine

/// Settings › 3D & engine › Load limit: how much of this PC the 3D viewer
/// and engine processes may use (percent; engine plan §9 / R13).
pub const ENGINE_LOAD_LIMIT_KEY: &str = "engine.load_limit";
/// The 3D viewer's frame cap while it moves (frames per second).
pub const ENGINE_FRAME_CAP_KEY: &str = "engine.frame_cap";
pub const ENGINE_LOAD_LIMIT_DEFAULT: u32 = 80;
pub const ENGINE_LOAD_LIMIT_CHOICES: [u32; 7] = [50, 60, 70, 75, 80, 85, 90];
pub const ENGINE_FRAME_CAP_DEFAULT: u32 = 60;
pub const ENGINE_FRAME_CAP_CHOICES: [u32; 3] = [30, 60, 120];
/// Settings › 3D & engine › Game QA level (engine plan §7.6): 0 gate only,
/// 1 standard (the default), 2 thorough (a fresh-context reviewer too).
pub const GAME_QA_LEVEL_KEY: &str = "game.qa_level";
pub const GAME_QA_LEVEL_DEFAULT: u32 = 1;
pub const GAME_QA_LEVEL_CHOICES: [u32; 4] = [0, 1, 2, 3];

static LOAD_LIMIT: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(ENGINE_LOAD_LIMIT_DEFAULT);
static FRAME_CAP: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(ENGINE_FRAME_CAP_DEFAULT);
static QA_LEVEL: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(GAME_QA_LEVEL_DEFAULT);

/// Reads the engine settings into the values the viewer uses (at start and
/// after a change).
pub fn load_engine_prefs(store: &SharedStore) {
    let pick = |key: &str, choices: &[u32], default: u32| {
        get(store, key)
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| choices.contains(v))
            .unwrap_or(default)
    };
    LOAD_LIMIT.store(
        pick(ENGINE_LOAD_LIMIT_KEY, &ENGINE_LOAD_LIMIT_CHOICES, ENGINE_LOAD_LIMIT_DEFAULT),
        std::sync::atomic::Ordering::Relaxed,
    );
    bhippi_governor::set_limit(engine_load_limit());
    FRAME_CAP.store(
        pick(ENGINE_FRAME_CAP_KEY, &ENGINE_FRAME_CAP_CHOICES, ENGINE_FRAME_CAP_DEFAULT),
        std::sync::atomic::Ordering::Relaxed,
    );
    QA_LEVEL.store(
        pick(GAME_QA_LEVEL_KEY, &GAME_QA_LEVEL_CHOICES, GAME_QA_LEVEL_DEFAULT),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Chats whose composer QA button is on (their QA passes run): their game
/// gate is Thorough (engine plan G2.20, §7.6).
static QA_BUTTON_CHATS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A message was sent in `chat`: a QA pass turns the chat's QA button on,
/// any other message the user sends turns it off.
pub fn note_chat_message(chat: &str, text: &str) {
    let on = bhippi_ui::chat_view::qa::parse(text).is_some();
    let Ok(mut chats) = QA_BUTTON_CHATS.lock() else { return };
    chats.retain(|c| c != chat);
    if on {
        chats.push(chat.to_string());
    }
}

/// The chat's composer QA button is on.
pub fn chat_qa_on(chat: &str) -> bool {
    QA_BUTTON_CHATS.lock().is_ok_and(|chats| chats.iter().any(|c| c == chat))
}

/// The game QA level (0–2).
pub fn game_qa_level() -> u32 {
    QA_LEVEL.load(std::sync::atomic::Ordering::Relaxed)
}

/// The load limit in percent.
pub fn engine_load_limit() -> u32 {
    LOAD_LIMIT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The viewer's frame cap in frames per second.
pub fn engine_frame_cap() -> u32 {
    FRAME_CAP.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_qa_pass_turns_the_chats_qa_button_on_until_another_message() {
        let chat = "qa-button-test-chat";
        assert!(!chat_qa_on(chat));
        note_chat_message(chat, &bhippi_ui::chat_view::qa::prompt(1, 2, "make the game"));
        assert!(chat_qa_on(chat));
        assert!(!chat_qa_on("another-chat"));
        note_chat_message(chat, "now add a score");
        assert!(!chat_qa_on(chat));
    }
    use bhippi_protocol::{ChatOrigin, PermissionMode, WorkspaceMode};

    use super::*;

    #[test]
    fn qa_passes_stay_between_one_and_three() {
        assert_eq!(qa_passes(None), 2);
        assert_eq!(qa_passes(Some("1")), 1);
        assert_eq!(qa_passes(Some("3")), 3);
        assert_eq!(qa_passes(Some("9")), 3);
        assert_eq!(qa_passes(Some("0")), 1);
        assert_eq!(qa_passes(Some("x")), 2);
    }

    fn chat(id: &str, updated_at: i64, status: ChatStatus, pinned: bool) -> Chat {
        Chat {
            id: id.into(),
            project_id: "p".into(),
            planet_name: "Sun".into(),
            title: None,
            agent_id: "demo".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Auto,
            status,
            workspace: WorkspaceMode::Shared,
            branch: None,
            pinned,
            archived: false,
            created_at: 0,
            updated_at,
            parent_chat_id: None,
            origin: ChatOrigin::default(),
        }
    }

    fn memory_store() -> SharedStore {
        std::sync::Arc::new(std::sync::Mutex::new(bhippi_store::Store::open_in_memory().unwrap()))
    }

    #[test]
    fn closing_hides_by_default_minimising_does_not_and_hints_once() {
        let store = memory_store();
        assert!(!minimize_to_tray(&store));
        assert!(close_to_tray(&store));
        set(&store, TRAY_MINIMIZE_KEY, "on").unwrap();
        assert!(minimize_to_tray(&store));
        set(&store, TRAY_MINIMIZE_KEY, "off").unwrap();
        set(&store, TRAY_CLOSE_KEY, "off").unwrap();
        assert!(!minimize_to_tray(&store));
        assert!(!close_to_tray(&store));
        set(&store, TRAY_CLOSE_KEY, "on").unwrap();
        assert!(close_to_tray(&store));
        assert!(take_tray_hint(&store));
        assert!(!take_tray_hint(&store));
    }

    #[test]
    fn providers_switch_off_and_on_for_chats() {
        let store = memory_store();
        assert!(provider_on(&store, "codex"));
        set_provider_on(&store, "codex", false).unwrap();
        set_provider_on(&store, "gemini", false).unwrap();
        set_provider_on(&store, "codex", false).unwrap();
        assert_eq!(providers_off(&store), ["codex", "gemini"]);
        assert!(!provider_on(&store, "codex") && provider_on(&store, "claude"));
        set_provider_on(&store, "codex", true).unwrap();
        assert_eq!(providers_off(&store), ["gemini"]);
        assert_eq!(parse_providers_off(" a,\n\nb , a"), ["a", "b"]);
    }

    #[test]
    fn agent_defaults_round_trip_and_clear() {
        let store = memory_store();
        assert_eq!(agent_defaults(&store, "claude"), (None, None));
        save_agent_defaults(&store, "claude", Some("opus"), Some("high")).unwrap();
        assert_eq!(agent_defaults(&store, "claude"), (Some("opus".into()), Some("high".into())));
        assert_eq!(agent_defaults(&store, "codex"), (None, None));
        save_agent_defaults(&store, "claude", None, None).unwrap();
        assert_eq!(agent_defaults(&store, "claude"), (None, None));
        let efforts = vec!["low".to_string(), "high".to_string()];
        assert_eq!(effort_for_model(&efforts, Some("high")), Some("high".into()));
        assert_eq!(effort_for_model(&efforts, Some("max")), None);
        assert_eq!(effort_for_model(&[], None), None);
    }

    #[test]
    fn terminal_cursor_defaults_to_a_blinking_block() {
        let store = memory_store();
        let prefs = terminal_prefs(&store, &[]);
        assert_eq!(prefs.cursor.shape, bhippi_terminal::CursorShapePref::Block);
        assert!(prefs.cursor.blink);
        set(&store, TERMINAL_CURSOR_KEY, "bar").unwrap();
        set(&store, TERMINAL_BLINK_KEY, "off").unwrap();
        let prefs = terminal_prefs(&store, &[]);
        assert_eq!(prefs.cursor.shape, bhippi_terminal::CursorShapePref::Bar);
        assert!(!prefs.cursor.blink);
    }

    #[test]
    fn isolation_follows_the_mode() {
        use WorkspaceModePref::*;
        assert!(!should_isolate(Auto, 0, true));
        assert!(should_isolate(Auto, 1, true));
        assert!(!should_isolate(Shared, 3, true));
        assert!(should_isolate(Worktree, 0, true));
        assert!(!should_isolate(Worktree, 0, false));
        assert_eq!(WorkspaceModePref::parse("nonsense"), Auto);
    }

    #[test]
    fn auto_archive_skips_recent_pinned_and_busy_chats() {
        let day = 86_400_000;
        let now = 100 * day;
        let chats = [
            chat("old", now - 40 * day, ChatStatus::Idle, false),
            chat("recent", now - 2 * day, ChatStatus::Done, false),
            chat("pinned", now - 40 * day, ChatStatus::Idle, true),
            chat("waiting", now - 40 * day, ChatStatus::Waiting, false),
            chat("errored", now - 31 * day, ChatStatus::Error, false),
        ];
        assert_eq!(archive_due(&chats, 30, now), ["old", "errored"]);
        assert!(archive_due(&chats, 0, now).is_empty());
    }

    #[test]
    fn mcp_servers_parse_commands_and_urls() {
        let server =
            parse_mcp_server("files", r#"npx -y "@scope/server files" D:\x"#, &[]).unwrap();
        assert_eq!(server.command, "npx");
        assert_eq!(server.args, ["-y", "@scope/server files", r"D:\x"]);
        let reference = server.to_ref();
        assert!(reference.url.is_empty());
        assert_eq!(reference.stdio.as_ref().map(|s| s.command.as_str()), Some("npx"));
        assert_eq!(server.target(), r#"npx -y "@scope/server files" D:\x"#);

        let web = parse_mcp_server("docs", "https://example.com/mcp", &[]).unwrap();
        assert_eq!(web.to_ref().url, "https://example.com/mcp");
        assert!(web.to_ref().stdio.is_none());

        assert!(parse_mcp_server("", "npx x", &[]).is_err());
        assert!(parse_mcp_server("bad name", "npx x", &[]).is_err());
        assert!(parse_mcp_server("bhippi", "npx x", &[]).is_err());
        assert!(parse_mcp_server("Files", "npx y", std::slice::from_ref(&server)).is_err());
        assert!(parse_mcp_server("x", "   ", &[]).is_err());

        let json = serde_json::to_string(&[server.clone(), web.clone()]).unwrap();
        let back: Vec<ExtraMcpServer> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, [server, web]);
    }

    #[test]
    fn glass_presets_round_trip() {
        for pref in ThemePref::ALL {
            assert_eq!(ThemePref::parse(pref.as_str()), pref);
        }
        for pref in [ThemePref::Lagoon, ThemePref::Iris, ThemePref::Custom] {
            let theme = pref.theme().unwrap();
            assert!(theme.is_dark());
            assert!(theme.bg.a < theme.popover.a);
            assert!(theme.panel.a < theme.bg_raised.a);
        }
    }

    #[test]
    fn theme_and_command_lines() {
        assert_eq!(ThemePref::parse("dark"), ThemePref::Dark);
        assert_eq!(ThemePref::Dark.next(), ThemePref::System);
        assert_eq!(split_command_line("  a  \"b c\" d "), ["a", "b c", "d"]);
        assert_eq!(split_command_line("\"\""), [""]);
    }
}
