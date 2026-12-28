//! Settings: a sheet over the window. On the left, the page list in groups
//! (with the scope, a search field and two cards at the bottom: Check for
//! updates and Reset all); on the right, the page: a header card, then
//! section cards of rows, all from the shared components in `bhippi_ui::kit`.

use bhippi_ui::kit::Ellipsis as _;
use std::path::PathBuf;

use bhippi_core::SharedStore;
use bhippi_ui::TextInput;
use bhippi_ui::focus::tab_stop;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::theme::{
    BUTTON_H, CARD_GAP, CARD_PAD, CONTENT_MAX_W, CONTROL_H, FONT_UI, ICON, ICON_SM, MENU_ROW_H,
    RADIUS, RADIUS_SM, RADIUS_XL, ROW_PAD_Y, SPACE_2XS, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XL, SPACE_XS, TEXT_CAPS, TEXT_HEADING, TEXT_META, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, Context, Entity, FontWeight, ScrollHandle, SharedString, Window, div, img,
    prelude::*, px, rgba,
};

use super::{Shell, glass};

// ---------------------------------------------------------------- pages

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Projects,
    ArchivedChats,
    Providers,
    McpServers,
    ComputerUse,
    Orchestrator,
    Memory,
    Voice,
    Phone,
    Pet,
    Browser,
    Mobile,
    Engine,
    Terminal,
    Git,
    Notifications,
    Permissions,
    Secrets,
    Rules,
    Shortcuts,
    Privacy,
    Feedback,
    About,
}

/// The page list's groups, top to bottom: a small-caps label (none for the
/// first and the last group) and its pages.
pub const NAV_GROUPS: [(Option<&str>, &[Section]); 4] = [
    (None, &[Section::General, Section::Projects, Section::ArchivedChats]),
    (
        Some("Workspace"),
        &[
            Section::Providers,
            Section::McpServers,
            Section::ComputerUse,
            Section::Orchestrator,
            Section::Memory,
            Section::Voice,
            Section::Phone,
            Section::Pet,
            Section::Browser,
            Section::Mobile,
            Section::Engine,
            Section::Terminal,
            Section::Git,
        ],
    ),
    (
        Some("System"),
        &[
            Section::Notifications,
            Section::Permissions,
            Section::Secrets,
            Section::Rules,
            Section::Shortcuts,
            Section::Privacy,
        ],
    ),
    (None, &[Section::Feedback, Section::About]),
];

impl Section {
    /// Every page, in the order the page list shows them.
    pub const ALL: [Self; 24] = [
        Self::General,
        Self::Projects,
        Self::ArchivedChats,
        Self::Providers,
        Self::McpServers,
        Self::ComputerUse,
        Self::Orchestrator,
        Self::Memory,
        Self::Voice,
        Self::Phone,
        Self::Pet,
        Self::Browser,
        Self::Mobile,
        Self::Engine,
        Self::Terminal,
        Self::Git,
        Self::Notifications,
        Self::Permissions,
        Self::Secrets,
        Self::Rules,
        Self::Shortcuts,
        Self::Privacy,
        Self::Feedback,
        Self::About,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Projects => "Projects",
            Self::ArchivedChats => "Archived chats",
            Self::Providers => "Providers",
            Self::McpServers => "MCP servers",
            Self::ComputerUse => "Computer use",
            Self::Orchestrator => "Orchestrator",
            Self::Memory => "Memory",
            Self::Voice => "Voice",
            Self::Phone => "Phone",
            Self::Pet => "Pet",
            Self::Browser => "Browser",
            Self::Mobile => "Mobile",
            Self::Engine => "3D & engine",
            Self::Terminal => "Terminal",
            Self::Git => "Git",
            Self::Notifications => "Notifications",
            Self::Permissions => "Permissions",
            Self::Secrets => "Secrets",
            Self::Rules => "Rules",
            Self::Shortcuts => "Shortcuts",
            Self::Privacy => "Privacy & Security",
            Self::Feedback => "Feedback",
            Self::About => "About",
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Settings,
            Self::Projects => Icon::Folder,
            Self::ArchivedChats => Icon::Archive,
            Self::Providers => Icon::Agent,
            Self::McpServers => Icon::Plug,
            Self::ComputerUse => Icon::Monitor,
            Self::Orchestrator => Icon::Layout,
            Self::Memory => Icon::Brain,
            Self::Voice => Icon::Mic,
            Self::Phone => Icon::Smartphone,
            Self::Pet => Icon::Palette,
            Self::Browser => Icon::Globe,
            Self::Mobile => Icon::Devices,
            Self::Engine => Icon::Cube,
            Self::Terminal => Icon::Terminal,
            Self::Git => Icon::Branch,
            Self::Notifications => Icon::Bell,
            Self::Permissions => Icon::Shield,
            Self::Secrets => Icon::Key,
            Self::Rules => Icon::ListTodo,
            Self::Shortcuts => Icon::Keyboard,
            Self::Privacy => Icon::Lock,
            Self::Feedback => Icon::Message,
            Self::About => Icon::Info,
        }
    }

    /// The line under the page's title in its header card.
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::General => "Appearance, typing, how Bhippi starts and the notification area.",
            Self::Projects => "Where projects live and how their chats share the work.",
            Self::ArchivedChats => "Chats put away, and when that happens on its own.",
            Self::Providers => "The agent CLIs Bhippi runs, their sign-ins, accounts and models.",
            Self::McpServers => "Extra tools every agent gets, next to Bhippi's own.",
            Self::ComputerUse => "Let agents operate this PC and use its other apps.",
            Self::Orchestrator => "The lead agent above every project.",
            Self::Memory => "What Bhippi remembers about you, kept on this PC.",
            Self::Voice => "Talk to the Orchestrator, a wake word and dictation.",
            Self::Phone => "Use Bhippi from your phone on the same Wi-Fi.",
            Self::Pet => "A pixel-art companion that walks on Bhippi's panels.",
            Self::Browser => "The built-in browser and what agents may do in it.",
            Self::Mobile => "Building phone apps: the Android phone in the Mobile pane.",
            Self::Engine => "The 3D viewer and the engine: how much of this PC they may use.",
            Self::Terminal => "The Terminal panel's shell, text and cursor.",
            Self::Git => "Worktrees, branch names and GitHub.",
            Self::Notifications => "Windows notifications when a chat needs you.",
            Self::Permissions => "How much agents may do without asking.",
            Self::Secrets => "API keys and tokens, kept in Windows Credential Manager.",
            Self::Rules => "Per project: tools and commands chats may use without asking.",
            Self::Shortcuts => "Keyboard shortcuts, and the keys you changed.",
            Self::Privacy => "What Bhippi keeps on this PC and how to clear it.",
            Self::Feedback => "Report a problem with what Bhippi knows about it.",
            Self::About => "Version, updates and licenses.",
        }
    }

    /// Words for the settings search besides the page's row titles: what
    /// people may call the things on it.
    pub const fn keywords(self) -> &'static str {
        match self {
            Self::General => {
                "theme appearance light dark system text size font send key enter ctrl launch startup \
                 tray notification area minimize close background quit"
            }
            Self::Projects => {
                "projects folder chats workspace worktree shared concurrency running at once limit queue \
                 sub-chats subchats nesting depth"
            }
            Self::ArchivedChats => "archive auto-archive archived chats old history",
            Self::Providers => {
                "agents claude codex gemini cli install update sign in login version models accounts \
                 api key priority auto-switch limits fallback default model effort reasoning \
                 connections terminal"
            }
            Self::McpServers => "mcp servers add remove command url tools",
            Self::ComputerUse => {
                "computer use allow list apps control screenshot blender headless launch any app downloads stop mouse esc"
            }
            Self::Orchestrator => "orchestrator agent model chats per run budget double-tap ctrl",
            Self::Memory => {
                "memory memories brain remember learn forget name preferences history activity \
                 personal facts"
            }
            Self::Voice => {
                "voice mic microphone speaker speech dictation wake word whisper model personality \
                 calm friendly playful tone stop phrase chamunda record custom words"
            }
            Self::Phone => {
                "phone mobile android iphone qr code pair paired devices remote trackpad mouse \
                 keyboard wifi lan control talk certificate"
            }
            Self::Pet => {
                "pet pets companion animal character dog cat dragon pixel roam screen size \n                 personality import sprite"
            }
            Self::Browser => {
                "homepage browser tools agents downloads folder allowed sites permission"
            }
            Self::Mobile => {
                "mobile android emulator phone tablet app expo flutter react native java sdk setup install folder agents tools device"
            }
            Self::Engine => {
                "3d engine viewer model fbx gltf load limit memory cpu gpu frame cap fps performance"
            }
            Self::Terminal => {
                "shell pwsh powershell cmd git bash font text size scrollback cursor block bar \
                 underline blink"
            }
            Self::Git => {
                "worktree location folder branch prefix github sign-in device flow oauth client id \
                 pull request"
            }
            Self::Notifications => "notifications toast chat finished approval update ready",
            Self::Permissions => "default mode auto manual accept edits plan bypass full-auto",
            Self::Secrets => {
                "secrets api keys tokens deepgram github personal access token pat update token \
                 credential manager"
            }
            Self::Rules => "allow rules always allowed tools commands project bash edit",
            Self::Shortcuts => "keyboard shortcuts keys hotkeys bindings rebind change reset",
            Self::Privacy => {
                "privacy security data folder logs clear browsing data cookies cache delete"
            }
            Self::Feedback => "feedback bug report diagnostics copy export logs problem",
            Self::About => {
                "about version updates channel beta check release notes install on quit licenses"
            }
        }
    }

    /// The page with this name (as `label` gives it).
    pub fn from_label(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.label() == name)
    }
}

// ---------------------------------------------------------------- rows

/// One row of a settings page, for the search and for Reset all: where it
/// is, its title, and the stored setting behind it (`*` matches any part of
/// a key, as in `agent.*.default_model`).
#[derive(Debug, Clone, Copy)]
pub struct RowInfo {
    pub section: Section,
    pub title: &'static str,
    pub key: Option<&'static str>,
    /// Reset all puts it back to its default. Off for what belongs to a
    /// project or an account (allow rules, the GitHub login).
    pub reset: bool,
}

const fn row(section: Section, title: &'static str) -> RowInfo {
    RowInfo { section, title, key: None, reset: false }
}

const fn keyed(section: Section, title: &'static str, key: &'static str) -> RowInfo {
    RowInfo { section, title, key: Some(key), reset: true }
}

const fn kept(section: Section, title: &'static str, key: &'static str) -> RowInfo {
    RowInfo { section, title, key: Some(key), reset: false }
}

/// Every row on every page. A test checks each title is drawn by a page and
/// that every stored setting has a row.
pub const ROWS: &[RowInfo] = {
    use Section as S;
    &[
        keyed(S::General, "Theme", "ui.theme"),
        keyed(S::General, "Chat text size", "ui.chat_text_size"),
        keyed(S::General, "Accent", "ui.accent"),
        keyed(S::General, "Send with", "ui.send_key"),
        keyed(S::General, "Spelling", "ui.spell_check"),
        keyed(S::General, "Autocorrect", "ui.autocorrect"),
        keyed(S::General, "Panels open by themselves", "ui.panels_open"),
        row(S::General, "Launch at sign-in"),
        keyed(S::General, "Minimize to the notification area", "tray.minimize"),
        keyed(S::General, "Keep running when closed", "tray.close"),
        keyed(S::Projects, "Projects folder", "projects_root"),
        keyed(S::Projects, "Default workspace", "chats.workspace_mode"),
        keyed(S::Projects, "Chats running at once", "max_running"),
        keyed(S::Projects, "Agents plan multi-step work as a task list", "chats.plan_tasks"),
        keyed(S::Projects, "Quality passes (QP)", "chats.qp_passes"),
        keyed(S::Projects, "Quality pass by itself after big tasks", "chats.auto_qp"),
        keyed(S::Projects, "Let chats start sub-chats", "subchats.enabled"),
        keyed(S::Projects, "Sub-chats per chat", "subchats.max_children"),
        keyed(S::Projects, "Nesting depth", "subchats.max_depth"),
        keyed(S::ArchivedChats, "Auto-archive", "chats.auto_archive_days"),
        row(S::ArchivedChats, "Archived chats"),
        keyed(S::Providers, "Connections", "providers.disabled"),
        keyed(S::Providers, "Switch accounts automatically", "accounts.auto_switch"),
        keyed(S::Providers, "Which account goes next", "accounts.strategy"),
        keyed(S::Providers, "Default model", "agent.*.default_model"),
        keyed(S::Providers, "Default effort", "agent.*.default_effort"),
        row(S::Providers, "Accounts"),
        keyed(S::Providers, "Retry temporary errors", "harness.retry_max"),
        keyed(S::Providers, "Quiet turn check", "harness.watchdog_secs"),
        keyed(S::Providers, "Longest turn", "harness.turn_limit_secs"),
        keyed(S::Providers, "Fallback agent", "harness.fallback_agents"),
        keyed(S::McpServers, "Servers", "mcp.servers"),
        row(S::McpServers, "Add a server"),
        keyed(S::ComputerUse, "Let the Orchestrator use this PC", "computer.enabled"),
        keyed(S::ComputerUse, "Apps it may act on", "computer.allow"),
        keyed(S::ComputerUse, "Chats can use computer use", "computer.chats"),
        keyed(S::ComputerUse, "Let agents launch apps", "apps.launch"),
        keyed(S::ComputerUse, "Prefer Blender when installed", "apps.prefer_blender"),
        keyed(S::ComputerUse, "Any app", "computer.any_app"),
        keyed(
            S::ComputerUse,
            "Refuse administrator windows, passwords and card numbers",
            "computer.refuse_sensitive",
        ),
        keyed(S::ComputerUse, "Allow downloads and running programs", "computer.downloads_run"),
        row(S::ComputerUse, "How you stop it"),
        keyed(S::Orchestrator, "Agent", "orchestrator.agent"),
        keyed(S::Orchestrator, "Model", "orchestrator.model"),
        keyed(S::Orchestrator, "Chats per run", "orchestrator.max_children"),
        keyed(S::Orchestrator, "Budget per run", "orchestrator.budget_cents"),
        keyed(S::Orchestrator, "Double-tap Ctrl", "orchestrator.double_ctrl"),
        keyed(S::Orchestrator, "Where", "orchestrator.double_ctrl_scope"),
        keyed(S::Memory, "Remember things about me", "memory.enabled"),
        row(S::Memory, "Memories"),
        row(S::Memory, "Add memory"),
        row(S::Memory, "Forget everything"),
        keyed(S::Voice, "Personality", "voice.personality"),
        keyed(S::Voice, "Your notes for its personality", "voice.personality_notes"),
        keyed(S::Voice, "Microphone", "voice.mic"),
        keyed(S::Voice, "Speaker", "voice.speaker"),
        keyed(S::Voice, "Voice input", "voice.input"),
        keyed(S::Voice, "Listen when the Orchestrator opens", "voice.listen_on_open"),
        keyed(S::Voice, "Speak replies", "voice.speak_replies"),
        keyed(S::Voice, "End my turn after a pause of", "voice.turn_pause_ms"),
        keyed(S::Voice, "Stop listening after", "voice.no_speech_s"),
        keyed(S::Voice, "Chime in", "voice.chime_in"),
        keyed(S::Voice, "Dictation pause", "voice.silence_ms"),
        keyed(S::Voice, "Speech recognition", "voice.engine*"),
        row(S::Voice, "Local Whisper voice model"),
        keyed(S::Voice, "Listen for the wake word", "voice.wake"),
        keyed(S::Voice, "Wake word", "voice.wake_word"),
        keyed(S::Voice, "Stop phrase", "voice.stop_phrase"),
        keyed(S::Voice, "Sensitivity", "voice.wake_sensitivity"),
        keyed(S::Voice, "Dictation", "voice.dictation"),
        keyed(S::Voice, "Shortcut Ctrl+Shift+Space", "voice.dictation_shortcut"),
        keyed(S::Phone, "Phone mode", "phone.enabled"),
        row(S::Phone, "Scan with your phone"),
        keyed(S::Phone, "Let phones control the mouse and keyboard", "phone.input"),
        keyed(S::Phone, "Port", "phone.port"),
        kept(S::Phone, "Paired phones", "phone.devices"),
        row(S::Phone, "Good to know"),
        keyed(S::Pet, "Show pet", "pet.show"),
        keyed(S::Pet, "Where it roams", "pet.roam"),
        keyed(S::Pet, "Size", "pet.size"),
        keyed(S::Pet, "Reacts to work", "pet.reacts"),
        keyed(S::Pet, "Personality", "pet.personality"),
        keyed(S::Pet, "Pick a pet", "pet.id"),
        row(S::Pet, "Your own"),
        keyed(S::Browser, "Homepage", "browser.homepage"),
        keyed(S::Browser, "Browser tools for agents", "browser.agent_tools"),
        keyed(S::Browser, "Downloads folder", "browser.downloads_dir"),
        keyed(S::Browser, "Allowed sites", "browser.allowed_sites"),
        row(S::Mobile, "Android on this PC"),
        keyed(S::Mobile, "Android folder", "mobile.home"),
        keyed(S::Mobile, "Real Android in the Mobile pane", "mobile.engine"),
        keyed(S::Mobile, "Phone tools for agents", "mobile.agent_tools"),
        keyed(S::Terminal, "Shell", "terminal.shell"),
        keyed(S::Terminal, "Text size", "terminal.font_size"),
        keyed(S::Terminal, "Cursor", "terminal.cursor_shape"),
        keyed(S::Terminal, "Blinking cursor", "terminal.cursor_blink"),
        keyed(S::Terminal, "Scrollback", "terminal.scrollback"),
        keyed(S::Git, "Worktree location", "git.worktrees_root"),
        keyed(S::Git, "Branch prefix", "git.branch_prefix"),
        kept(S::Git, "GitHub account", "github.login"),
        keyed(S::Git, "OAuth app client id", "github.client_id"),
        keyed(S::Notifications, "A chat finished", "notify.chat_done"),
        keyed(S::Notifications, "A chat needs your approval", "notify.approval"),
        keyed(S::Notifications, "An update is ready", "notify.update"),
        row(S::Notifications, "Try it"),
        keyed(S::Permissions, "Default mode for new chats", "default_mode"),
        keyed(S::Permissions, "Allow Bypass permissions", "permissions.bypass_allowed"),
        row(S::Secrets, "Deepgram API key"),
        row(S::Secrets, "GitHub token"),
        row(S::Secrets, "Update token"),
        kept(S::Rules, "Allow rules", "permissions.allow.*"),
        keyed(S::Shortcuts, "Changed shortcuts", "keyboard.bindings"),
        row(S::Privacy, "Data folder"),
        row(S::Privacy, "Logs"),
        row(S::Privacy, "Clear browsing data"),
        row(S::Privacy, "Network"),
        row(S::Feedback, "Copy diagnostics"),
        row(S::Feedback, "Save diagnostics"),
        row(S::Feedback, "Logs folder"),
        row(S::About, "Version"),
        keyed(S::About, "Channel", "updates.channel"),
        keyed(S::About, "Download updates automatically", "updates.auto_download"),
        keyed(S::About, "Install updates when Bhippi quits", "updates.install_on_quit"),
        row(S::About, "Last check"),
        row(S::About, "Licenses"),
    ]
};

/// Whether a stored key is the one a row's `pattern` names.
pub fn key_matches(pattern: &str, key: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == key,
        Some((head, tail)) => {
            key.len() >= head.len() + tail.len() && key.starts_with(head) && key.ends_with(tail)
        }
    }
}

/// The stored keys Reset all removes: those of rows that reset.
pub fn reset_keys(stored: &[String]) -> Vec<String> {
    stored
        .iter()
        .filter(|key| {
            ROWS.iter().any(|r| r.reset && r.key.is_some_and(|pattern| key_matches(pattern, key)))
        })
        .cloned()
        .collect()
}

/// Reset all: forgets every setting a page shows, so its default applies
/// again. Projects, chats, accounts, allow rules, saved secrets and window
/// state are kept. Returns how many settings were forgotten.
pub fn reset_settings(store: &SharedStore) -> Result<usize, String> {
    let store = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let stored: Vec<String> =
        store.list_settings().map_err(|e| e.to_string())?.into_iter().map(|(k, _)| k).collect();
    let keys = reset_keys(&stored);
    for key in &keys {
        store.delete_setting(key).map_err(|e| e.to_string())?;
    }
    Ok(keys.len())
}

// ---------------------------------------------------------------- search

/// True when every word of `query` appears in `text` (case-insensitive).
pub fn text_matches(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query.split_whitespace().all(|word| text.contains(&word.to_lowercase()))
}

/// Everything the search looks at for a page: its name, its keywords and
/// its rows' titles.
pub fn search_text(section: Section) -> String {
    let mut text = format!("{} {}", section.label(), section.keywords());
    for row in ROWS.iter().filter(|r| r.section == section) {
        text.push(' ');
        text.push_str(row.title);
    }
    text
}

/// The pages a settings search shows. An empty query shows them all.
pub fn matching_sections(query: &str) -> Vec<Section> {
    if query.trim().is_empty() {
        return Section::ALL.to_vec();
    }
    Section::ALL.into_iter().filter(|s| text_matches(query, &search_text(*s))).collect()
}

/// The page list's groups with only the pages in `shown` (empty groups
/// left out).
pub fn nav_groups(shown: &[Section]) -> Vec<(Option<&'static str>, Vec<Section>)> {
    NAV_GROUPS
        .iter()
        .map(|(label, pages)| {
            (*label, pages.iter().copied().filter(|p| shown.contains(p)).collect())
        })
        .filter(|(_, pages): &(Option<&str>, Vec<Section>)| !pages.is_empty())
        .collect()
}

thread_local! {
    /// The search while a page draws: rows that match are highlighted.
    static ROW_QUERY: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Whether a row with this title and detail matches the current search.
pub(super) fn row_matches(title: &str, detail: &str) -> bool {
    ROW_QUERY.with(|q| {
        q.borrow().as_deref().is_some_and(|query| text_matches(query, &format!("{title} {detail}")))
    })
}

// ---------------------------------------------------------------- state

/// Which text field of a settings page is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Homepage,
    BranchPrefix,
}

/// Settings › MCP servers' "Add server" form.
pub struct McpForm {
    pub name: Entity<TextInput>,
    pub target: Entity<TextInput>,
    pub error: Option<String>,
}

/// Settings window state kept by the shell.
pub struct SettingsState {
    pub section: Section,
    pub new_account: Option<super::accounts::NewAccount>,
    /// The page's scroll position.
    pub scroll: ScrollHandle,
    pub nav_scroll: ScrollHandle,
    /// The search box above the page list.
    pub search: Option<Entity<TextInput>>,
    /// The scope menu (only "This computer" for now) is open.
    pub scope_open: bool,
    /// A text field being edited, with its input.
    pub edit: Option<(Field, Entity<TextInput>)>,
    pub mcp_form: Option<McpForm>,
    /// Shells found on this PC (Settings › Terminal).
    pub shells: Vec<bhippi_terminal::ShellSpec>,
    /// A question waiting for an answer on the page.
    pub confirm: Option<Confirm>,
    /// What deleting the chat in question does to its folder, once known.
    pub chat_folder: Option<(String, bhippi_core::delete_chat::ChatFolder)>,
    /// Chats being deleted with their files (a big folder takes a while).
    pub deleting: std::collections::HashSet<String>,
    /// A one-line result ("Browsing data cleared", "Saved to …").
    pub notice: Option<(Section, String)>,
    /// Settings › Shortcuts waits for new keys for this shortcut.
    pub recording: Option<&'static str>,
    /// What happened to the last shortcut change (or why it was refused).
    pub shortcut_notice: Option<String>,
    /// Settings › Memory and Voice › Personality: what is being edited.
    pub memory: super::settings_memory::MemoryUi,
    /// Settings › Rules: the allow rule being typed, by project.
    pub rule_input: Option<(String, Entity<TextInput>)>,
    pub rule_error: Option<(String, String)>,
    /// Settings › Git › GitHub and Secrets › GitHub token.
    pub github: super::settings_extra::GitHubUi,
    /// Settings › Providers: the agent whose detail view is open.
    pub provider: Option<String>,
    /// Settings › Providers' "Add address" field.
    pub address_form: Option<AddressForm>,
    /// Settings › Providers: the open model whose deletion is being asked
    /// about, by id.
    pub removing_model: Option<&'static str>,
    /// Settings › Providers › Get models, while it is open.
    pub shop: Option<(Entity<super::model_shop::ModelShop>, gpui::Subscription)>,
    /// The detail view's terminal (install, sign in, the CLI itself), and
    /// the agent it was opened for.
    pub provider_terminal: Option<(String, Entity<bhippi_terminal::TerminalTabs>)>,
    /// Watches that terminal for sign-in pages and finished sign-ins.
    pub provider_terminal_events: Option<gpui::Subscription>,
    /// An account being signed in, in that terminal.
    pub sign_in: Option<super::accounts::SignInFlow>,
}

/// The address of another program's models, being typed.
pub struct AddressForm {
    pub input: Entity<TextInput>,
    /// What was wrong with it.
    pub wrong: Option<String>,
    /// Hears Enter.
    pub _enter: gpui::Subscription,
}

/// Questions settings pages ask before acting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    AllowBypass,
    ClearBrowsingData,
    ResetAll,
    /// Settings › Archived chats: delete this chat (by id) forever.
    DeleteChat(String),
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            section: Section::General,
            new_account: None,
            scroll: ScrollHandle::new(),
            nav_scroll: ScrollHandle::new(),
            search: None,
            scope_open: false,
            edit: None,
            mcp_form: None,
            shells: Vec::new(),
            confirm: None,
            chat_folder: None,
            deleting: std::collections::HashSet::new(),
            notice: None,
            recording: None,
            shortcut_notice: None,
            memory: super::settings_memory::MemoryUi::default(),
            rule_input: None,
            rule_error: None,
            github: super::settings_extra::GitHubUi::default(),
            provider: None,
            address_form: None,
            removing_model: None,
            shop: None,
            provider_terminal: None,
            provider_terminal_events: None,
            sign_in: None,
        }
    }
}

/// The sheet's largest size, its distance from the window's edges and the
/// page list's width.
const SHEET_MAX_W: f32 = 1400.;
const SHEET_MAX_H: f32 = 950.;
const SHEET_MARGIN: f32 = SPACE_3XL;
const NAV_W: f32 = 210.;

impl Shell {
    pub fn open_settings(&mut self, section: Section, cx: &mut Context<Self>) {
        self.settings_open = true;
        self.select_section(section, cx);
        self.palette.open = false;
        cx.notify();
    }

    /// Shows a page: from the top, with no question or form left open.
    pub(super) fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.settings.section = section;
        self.settings.scroll.set_offset(gpui::Point::default());
        self.settings.edit = None;
        self.settings.confirm = None;
        self.settings.notice = None;
        self.settings.scope_open = false;
        self.settings.provider = None;
        self.settings.address_form = None;
        self.settings.removing_model = None;
        self.settings.shop = None;
        self.reset_memory_ui();
        if section == Section::About {
            self.saw_update_settings();
        }
        if section == Section::ComputerUse {
            self.refresh_open_apps();
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.settings.edit = None;
        self.settings.mcp_form = None;
        self.settings.confirm = None;
        self.settings.recording = None;
        self.settings.rule_input = None;
        self.settings.scope_open = false;
        self.settings.address_form = None;
        self.settings.removing_model = None;
        self.settings.shop = None;
        self.settings.github.pat_input = None;
        self.settings.github.client_input = None;
        self.voice.key_input = None;
        self.close_update_inputs();
        self.reset_memory_ui();
        cx.notify();
    }

    /// Esc inside Settings: closes what is open on the page (a question, a
    /// form, the scope menu, a provider's detail view). False when nothing
    /// was, so Esc closes Settings.
    pub(super) fn settings_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let s = &mut self.settings;
        let open = s.edit.is_some()
            || s.confirm.is_some()
            || s.mcp_form.is_some()
            || s.rule_input.is_some()
            || s.scope_open
            || s.github.pat_input.is_some()
            || s.github.client_input.is_some()
            || s.new_account.is_some()
            || s.address_form.is_some()
            || s.removing_model.is_some()
            || self.voice.key_input.is_some()
            || self.updates.token_input.is_some();
        if open {
            s.edit = None;
            s.confirm = None;
            s.mcp_form = None;
            s.rule_input = None;
            s.rule_error = None;
            s.scope_open = false;
            s.github.pat_input = None;
            s.github.client_input = None;
            s.new_account = None;
            s.address_form = None;
            s.removing_model = None;
            self.voice.key_input = None;
            self.close_update_inputs();
        } else if s.shop.is_some() {
            s.shop = None;
        } else if s.provider.is_some() {
            s.provider = None;
        } else if !self.memory_escape() {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = glass::theme();
        let search = self.ensure_settings_search(cx);
        let query = search.read(cx).text().trim().to_string();
        let shown = matching_sections(&query);
        // The page on screen is always one the search shows.
        let current = if shown.contains(&self.settings.section) {
            self.settings.section
        } else {
            shown.first().copied().unwrap_or(self.settings.section)
        };
        if matches!(current, Section::Git | Section::Secrets)
            && self.settings.github.token_saved.is_none()
        {
            self.refresh_github();
        }
        if current != Section::Shortcuts {
            self.settings.recording = None;
        }
        ROW_QUERY.with(|q| *q.borrow_mut() = (!query.is_empty()).then(|| query.clone()));
        let body = self.render_page(current, window, cx);
        ROW_QUERY.with(|q| *q.borrow_mut() = None);

        let nav = self.render_settings_nav(&shown, current, &query, search, window, cx);
        let page_bar = bhippi_ui::scrollbar::for_handle(
            "settings-body-bar",
            bhippi_ui::scrollbar::Axis::Vertical,
            &self.settings.scroll,
            &theme,
            window,
            cx,
        );
        // Get models has two columns that scroll by themselves.
        let shop = self.settings.shop.as_ref().filter(|_| current == Section::Providers);
        let shop = shop.map(|(shop, _)| {
            div()
                .size_full()
                .px(px(SPACE_3XL))
                .pt(px(SPACE_LG))
                .pb(px(SPACE_3XL))
                .child(shop.clone())
                .into_any_element()
        });
        let page_bar = page_bar.filter(|_| shop.is_none());
        let page = || {
            div()
                .id("settings-body")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.settings.scroll)
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .px(px(SPACE_3XL * 2.))
                        .pt(px(SPACE_3XL * 2.))
                        .pb(px(SPACE_3XL * 2.))
                        .child(div().w_full().max_w(px(CONTENT_MAX_W)).child(body)),
                )
                .into_any_element()
        };
        let content = shop.unwrap_or_else(page);
        let close = kit::icon_button_sm("settings-close", Icon::Close, &theme)
            .tooltip(kit::tooltip("Close (Esc)"))
            .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)));
        let confirm_reset = (self.settings.confirm == Some(Confirm::ResetAll))
            .then(|| self.render_reset_confirm(&theme, cx));

        // A sheet centred over the window on a dimmed backdrop; a click on
        // the backdrop closes it.
        div()
            .id("settings-backdrop")
            .occlude()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(SHEET_MARGIN))
            .bg(rgba(0x00000066))
            .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)))
            .child(
                div()
                    .id("settings")
                    .relative()
                    .flex()
                    .w_full()
                    .max_w(px(SHEET_MAX_W))
                    .h_full()
                    .max_h(px(SHEET_MAX_H))
                    .rounded(px(RADIUS_XL))
                    .overflow_hidden()
                    // Keep the underlying chat from showing through the settings sheet.
                    .bg(bhippi_ui::theme::with_alpha(theme.bg, 1.))
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .font_family(FONT_UI)
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text)
                    // Clicks inside stay inside.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(nav)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(content)
                            .children(page_bar),
                    )
                    .child(div().absolute().top(px(SPACE_LG)).right(px(SPACE_LG)).child(close))
                    .children(confirm_reset),
            )
            .into_any_element()
    }

    fn render_page(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match section {
            Section::General => self.render_general(cx),
            Section::Projects => self.render_projects_settings(cx),
            Section::ArchivedChats => self.render_archived_settings(cx),
            Section::Providers => self.render_providers(window, cx),
            Section::McpServers => self.render_mcp_settings(cx),
            Section::ComputerUse => self.render_computer_settings(cx),
            Section::Orchestrator => self.render_orchestrator_settings(cx),
            Section::Memory => self.render_memory_settings(window, cx),
            Section::Phone => self.render_phone_settings(cx),
            Section::Voice => self.render_voice_settings(window, cx),
            Section::Pet => self.render_pet_settings(cx),
            Section::Browser => self.render_browser_settings(cx),
            Section::Mobile => self.render_mobile_settings(cx),
            Section::Engine => self.render_engine_settings(cx),
            Section::Terminal => self.render_terminal_settings(cx),
            Section::Git => self.render_git_settings(cx),
            Section::Notifications => self.render_notification_settings(cx),
            Section::Permissions => self.render_permissions_settings(cx),
            Section::Secrets => self.render_secrets(cx),
            Section::Rules => self.render_allow_rules(cx),
            Section::Shortcuts => self.render_keyboard_settings(cx),
            Section::Privacy => self.render_privacy_settings(cx),
            Section::Feedback => self.render_feedback(cx),
            Section::About => self.render_about(cx),
        }
    }

    /// The left column: logo and title, scope, search, the grouped page
    /// list, and the two cards at the bottom.
    fn render_settings_nav(
        &self,
        shown: &[Section],
        current: Section,
        query: &str,
        search: Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The sheet's own look (as in `render_settings`).
        let theme = &glass::theme();
        let update_dot = self.update_badge().is_some();
        let mut list = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .gap(px(SPACE_2XS))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.settings.nav_scroll)
            .px(px(SPACE_MD))
            .pb(px(SPACE_LG));
        if shown.is_empty() {
            list = list.child(
                div()
                    .px(px(SPACE_MD))
                    .py(px(SPACE_MD))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(format!("No settings match \"{query}\".")),
            );
        }
        for (ix, (label, pages)) in nav_groups(shown).into_iter().enumerate() {
            match label {
                Some(label) => {
                    list = list.child(
                        div()
                            .px(px(SPACE_MD))
                            .pt(px(SPACE_LG))
                            .pb(px(SPACE_XS))
                            .text_size(px(TEXT_CAPS))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_faint)
                            .child(label.to_uppercase()),
                    )
                }
                // Unlabelled groups after the first are set apart by a hairline.
                None if ix > 0 => {
                    list = list
                        .child(div().my(px(SPACE_MD)).mx(px(SPACE_MD)).h(px(1.)).bg(theme.border))
                }
                None => {}
            }
            for section in pages {
                list = list.child(self.nav_row(section, current == section, update_dot, theme, cx));
            }
        }

        let logo = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(52.))
            .px(px(SPACE_XL))
            .child(img(super::art::mark_for(&glass::theme())).flex_none().size(px(20.)))
            .child(
                div()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("Settings"),
            );

        let field = div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(BUTTON_H))
            .px(px(SPACE_MD))
            .rounded(px(RADIUS_SM))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border)
            .child(icon(Icon::Search).size(px(ICON_SM)).text_color(theme.text_muted))
            .child(div().flex_1().min_w_0().child(search));

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(NAV_W))
            .h_full()
            .bg(theme.bg_sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(logo)
            .child(self.render_scope(theme, cx))
            .child(div().px(px(SPACE_LG)).pb(px(SPACE_SM)).child(field))
            .child(div().relative().flex().flex_col().flex_1().min_h_0().child(list).children(
                bhippi_ui::scrollbar::for_handle(
                    "settings-nav-bar",
                    bhippi_ui::scrollbar::Axis::Vertical,
                    &self.settings.nav_scroll,
                    theme,
                    window,
                    cx,
                ),
            ))
            .child(self.render_nav_cards(theme, cx))
            .into_any_element()
    }

    fn nav_row(
        &self,
        section: Section,
        selected: bool,
        update_dot: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = theme.bg_hover;
        let item = div().id(SharedString::from(format!("settings-{}", section.label())));
        // A 30 px row; the selected one is filled, with a 2 px bar at its left.
        tab_stop(item, theme.focus_ring)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(MENU_ROW_H))
            .px(px(SPACE_MD))
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_UI))
            .cursor_pointer()
            .when(selected, |s| {
                s.bg(theme.bg_active).text_color(theme.text).child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px((MENU_ROW_H - 16.) / 2.))
                        .w(px(2.))
                        .h(px(16.))
                        .rounded_full()
                        .bg(theme.accent_green),
                )
            })
            .when(!selected, |s| s.text_color(theme.text_muted).hover(move |s| s.bg(hover)))
            .child(icon(section.icon()).size(px(ICON_SM)).text_color(if selected {
                theme.text
            } else {
                theme.text_muted
            }))
            .child(div().flex_1().min_w_0().ellipsis().child(section.label()))
            .when(section == Section::About && update_dot, |row| {
                row.child(div().size(px(6.)).rounded_full().bg(theme.accent))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.select_section(section, cx)))
            .into_any_element()
    }

    /// SCOPE: where these settings apply. Only this computer for now.
    fn render_scope(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let open = self.settings.scope_open;
        let hover = theme.bg_hover;
        let button = tab_stop(div().id("settings-scope"), theme.focus_ring)
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(BUTTON_H))
            .px(px(SPACE_MD))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .when(open, |b| b.bg(theme.bg_active))
            .when(!open, |b| b.bg(theme.bg).hover(move |s| s.bg(hover)))
            .cursor_pointer()
            .child(icon(Icon::Laptop).size(px(ICON_SM)).text_color(theme.text_muted))
            .child(div().flex_1().text_size(px(TEXT_UI)).child("This computer"))
            .child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_faint))
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings.scope_open = !this.settings.scope_open;
                cx.notify();
            }));
        let menu = open.then(|| {
            bhippi_ui::layer(
                kit::popover("settings-scope-menu", theme)
                    .absolute()
                    .top(px(BUTTON_H + SPACE_XS))
                    .left_0()
                    .right_0()
                    .child(kit::popover_title("Settings for", theme))
                    .child(
                        kit::menu_row(
                            "settings-scope-local",
                            Some(Icon::Laptop),
                            "This computer",
                            None,
                            true,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.scope_open = false;
                            cx.notify();
                        })),
                    ),
            )
            .with_priority(1)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .px(px(SPACE_LG))
            .pb(px(SPACE_MD))
            .child(
                div()
                    .px(px(SPACE_2XS))
                    .text_size(px(TEXT_CAPS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child("SCOPE"),
            )
            .child(div().relative().child(button).children(menu))
            .into_any_element()
    }

    /// The two outline cards at the bottom of the page list.
    fn render_nav_cards(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let card = |id: &'static str, glyph: Icon, title: &'static str, detail: String| {
            let hover = theme.bg_hover;
            tab_stop(div().id(id), theme.focus_ring)
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .px(px(SPACE_MD))
                .py(px(SPACE_SM))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_muted))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(TEXT_UI))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child(detail),
                        ),
                )
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(SPACE_SM))
            .p(px(SPACE_LG))
            .border_t_1()
            .border_color(theme.border)
            .child(
                card(
                    "settings-check-updates",
                    Icon::Refresh,
                    "Check for updates",
                    self.update_card_text(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.check_updates(true, cx))),
            )
            .child(
                card(
                    "settings-reset-all",
                    Icon::Trash,
                    "Reset all",
                    "Settings back to defaults".into(),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.confirm = Some(Confirm::ResetAll);
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    fn render_reset_confirm(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("settings-reset-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000066))
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings.confirm = None;
                cx.notify();
            }))
            .child(
                kit::card(theme)
                    .id("settings-reset-dialog")
                    .w(px(440.))
                    .p(px(CARD_PAD))
                    .gap(px(SPACE_LG))
                    .bg(theme.popover)
                    .shadow_lg()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(TEXT_HEADING))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Reset all settings?"),
                    )
                    .child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(
                        "Every setting on these pages goes back to its default: appearance, \
                         projects and chats options, providers, Orchestrator, voice, browser, \
                         terminal, Git, notifications, permissions, shortcuts and updates.",
                    ))
                    .child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(
                        "Kept: your projects and chats, accounts, allow rules, keys and tokens \
                         in Credential Manager, and the GitHub sign-in.",
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(SPACE_MD))
                            .child(button("settings-reset-cancel", "Cancel").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.settings.confirm = None;
                                    cx.notify();
                                },
                            )))
                            .child(danger_button("settings-reset-yes", "Reset all").on_click(
                                cx.listener(|this, _, window, cx| this.reset_all(window, cx)),
                            )),
                    ),
            )
            .into_any_element()
    }

    /// Reset all: forgets the settings, then applies the defaults to what is
    /// running (theme, terminal, shortcuts, Orchestrator, voice, browser…).
    /// Applies the saved settings that take effect live (looks, terminal,
    /// Orchestrator, voice, updates, pet, tray).
    fn apply_saved_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::apply_ui(&self.store, cx);
        self.apply_terminal_prefs(cx);
        self.sync_orchestrator_settings();
        self.sync_ctrl_hook(window, cx);
        self.apply_voice_settings();
        self.load_update_settings();
        self.reload_pet_settings();
        self.apply_tray_settings();
    }

    /// The Orchestrator saved a setting (`app_action` set_setting): apply
    /// it as the Settings page would. Settings read when a feature starts
    /// (the phone server, computer use) take effect when it next starts.
    pub(super) fn reapply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_saved_settings(window, cx);
        self.load_settings();
        let running = self.setting("max_running").and_then(|v| v.parse().ok());
        if let Some(n) = running {
            self.workspace.update(cx, |w, _| w.core().set_max_running(n));
        }
        if let Some(web) = &self.web {
            web.host.set_downloads_dir(crate::prefs::downloads_dir(&self.store));
        }
        cx.notify();
    }

    fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.confirm = None;
        let text = match reset_settings(&self.store) {
            Ok(0) => "Every setting was already at its default.".to_string(),
            Ok(n) => format!(
                "Reset {n} setting{} to {}.",
                if n == 1 { "" } else { "s" },
                if n == 1 { "its default" } else { "their defaults" }
            ),
            Err(err) => format!("Could not reset: {err}"),
        };
        self.apply_saved_settings(window, cx);
        cx.defer(|cx| crate::shortcuts::apply(cx, &crate::shortcuts::Overrides::default()));
        self.projects_root = PathBuf::from(super::DEFAULT_PROJECTS_ROOT);
        self.workspace.update(cx, |w, cx| {
            w.core().set_max_running(bhippi_core::DEFAULT_MAX_RUNNING);
            w.set_worktrees_root(None);
            w.providers_changed(cx);
        });
        if let Some(web) = &self.web {
            web.host.set_homepage(None);
            web.host.set_downloads_dir(crate::prefs::downloads_dir(&self.store));
            web.host.sites().set_always(Vec::new());
        }
        self.stop_computer(
            bhippi_computer::stop::StopCause::Other("Settings were reset".into()),
            cx,
        );
        let section = self.settings.section;
        self.settings.notice = Some((section, text));
        cx.notify();
    }

    /// The smoke run's Settings › Providers with an agent's detail view open.
    pub fn demo_provider_detail(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        self.open_settings(Section::Providers, cx);
        self.settings.provider = Some(agent_id.to_string());
    }

    /// The smoke run's Reset all question.
    pub fn demo_reset_confirm(&mut self) {
        self.settings.confirm = Some(Confirm::ResetAll);
    }

    fn import_wallpaper(&mut self, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Choose wallpaper".into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(source) = paths.into_iter().next() else { return };
            let Some(dir) = crate::diagnostics::data_dir() else { return };
            let _ = this.update(cx, |this, cx| {
                this.settings.notice = Some((Section::General, "Preparing wallpaper…".into()));
                cx.notify();
            });
            let result = cx
                .background_spawn(async move {
                    let mut reader = image::ImageReader::open(source)?.with_guessed_format()?;
                    let mut limits = image::Limits::default();
                    limits.max_alloc = Some(256 * 1024 * 1024);
                    limits.max_image_width = Some(16384);
                    limits.max_image_height = Some(16384);
                    reader.limits(limits);
                    let image = reader.decode()?.thumbnail(1280, 800).blur(10.);
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos();
                    let folder = dir.join("wallpapers");
                    std::fs::create_dir_all(&folder)?;
                    let path = folder.join(format!("glass-{stamp}.png"));
                    image.save(&path)?;
                    Ok::<_, anyhow::Error>(path)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let message = match result {
                    Ok(path) => {
                        this.save_setting(crate::prefs::WALLPAPER, &path.to_string_lossy());
                        this.save_setting(crate::prefs::THEME_KEY, "custom");
                        crate::prefs::apply_ui(&this.store, cx);
                        "Glass wallpaper applied."
                    }
                    Err(_) => "Could not import wallpaper. Try a PNG, JPEG or WebP image.",
                };
                this.settings.notice = Some((Section::General, message.into()));
                cx.notify();
            });
        })
        .detach();
    }

    fn render_general(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::prefs::{ACCENT_KEY, CHAT_TEXT_SIZE_KEY, SEND_KEY_KEY, THEME_KEY, ThemePref};
        use bhippi_ui::theme::Accent;
        let theme = crate::prefs::theme_pref(&self.store);
        let ui = crate::prefs::ui_prefs_from(&self.store);
        let launch = super::settings_pages::launch_at_signin();
        let tray_minimize = crate::prefs::minimize_to_tray(&self.store);
        let tray_close = crate::prefs::close_to_tray(&self.store);
        page(Section::General, None)
            .children(self.page_notice(Section::General))
            .child(section(
                "Appearance",
                [
                    setting_row(
                        "Theme",
                        "The window, chats, panels and dialogs.",
                        choices(
                            "theme",
                            ThemePref::ALL.map(|t| (t, t.label().to_string())),
                            theme,
                            cx,
                            |this, t, cx| {
                                this.save_setting(THEME_KEY, t.as_str());
                                crate::prefs::apply_ui(&this.store, cx);
                            },
                        ),
                    ),
                    setting_row("Glass tint","Picking a tint activates Glass.",choices("glass-tint",
                        [("sky","Sky"),("mint","Mint"),("rose","Rose"),("gold","Gold")].map(|(k,v)|(k,v.to_owned())),
                        match crate::prefs::get(&self.store,crate::prefs::GLASS_TINT).as_deref(){Some("mint")=>"mint",Some("rose")=>"rose",Some("gold")=>"gold",_=>"sky"},
                        cx,|this,value,cx|{
                            this.save_setting(crate::prefs::GLASS_TINT,value);
                            this.save_setting(THEME_KEY,"custom");
                            crate::prefs::apply_ui(&this.store,cx);
                        })),
                    setting_row("Glass opacity","Adjust how much wallpaper shows through.",choices("glass-depth",
                        [("clear","Clear"),("soft","Soft"),("dense","Dense")].map(|(k,v)|(k,v.to_owned())),
                        match crate::prefs::get(&self.store,crate::prefs::GLASS_DEPTH).as_deref(){Some("clear")=>"clear",Some("dense")=>"dense",_=>"soft"},
                        cx,|this,value,cx|{
                            this.save_setting(crate::prefs::GLASS_DEPTH,value);
                            this.save_setting(THEME_KEY,"custom");
                            crate::prefs::apply_ui(&this.store,cx);
                        })),
                    setting_row("Glass wallpaper","Frost a local PNG, JPEG or WebP image.",div().flex().gap(px(6.))
                        .child(icon_button("glass-import",Icon::Upload,"Choose image").on_click(cx.listener(|this,_,_,cx|this.import_wallpaper(cx))))
                        .child(icon_button("glass-clear",Icon::Trash,"Clear").on_click(cx.listener(|this,_,_,cx|{
                            this.save_setting(crate::prefs::WALLPAPER,"");
                            this.settings.notice=None;
                            crate::prefs::apply_ui(&this.store,cx);
                            cx.notify();
                        })))),
                    setting_row(
                        "Accent",
                        "Toxic green in small touches (lines, markers, meters, the send \
                         ring), or plain greys.",
                        choices(
                            "accent",
                            Accent::ALL.map(|a| (a, a.label().to_string())),
                            ui.accent,
                            cx,
                            |this, accent, cx| {
                                this.save_setting(ACCENT_KEY, accent.as_str());
                                crate::prefs::apply_ui(&this.store, cx);
                            },
                        ),
                    ),
                    setting_row(
                        "Chat text size",
                        "Agent replies and your messages, in points.",
                        choices(
                            "chat-size",
                            bhippi_ui::theme::UiPrefs::CHAT_TEXT_SIZES
                                .map(|s| (s as u32, format!("{s}"))),
                            ui.chat_text_size as u32,
                            cx,
                            |this, size, cx| {
                                this.save_setting(CHAT_TEXT_SIZE_KEY, &size.to_string());
                                crate::prefs::apply_ui(&this.store, cx);
                            },
                        ),
                    ),
                ],
            ))
            .child(section(
                "Typing and start-up",
                [
                    setting_row(
                        "Send with",
                        "Enter sends and Shift+Enter adds a line, or Ctrl+Enter sends and Enter \
                         adds a line.",
                        choices(
                            "send-key",
                            [(false, "Enter".to_string()), (true, "Ctrl+Enter".to_string())],
                            ui.ctrl_enter_sends,
                            cx,
                            |this, ctrl, cx| {
                                this.save_setting(
                                    SEND_KEY_KEY,
                                    if ctrl { "ctrl-enter" } else { "enter" },
                                );
                                crate::prefs::apply_ui(&this.store, cx);
                            },
                        ),
                    ),
                    setting_row(
                        "Spelling",
                        "Mark misspelt words in the chat box with a red wavy line. Right-click \
                         one for fixes.",
                        choices(
                            "spell-check",
                            [(true, "On".to_string()), (false, "Off".to_string())],
                            ui.spell_check,
                            cx,
                            |this, on, cx| {
                                this.save_setting(
                                    crate::prefs::SPELL_CHECK_KEY,
                                    if on { "on" } else { "off" },
                                );
                                crate::prefs::apply_ui(&this.store, cx);
                            },
                        ),
                    ),
                    setting_row(
                        "Autocorrect",
                        "Fix a common misspelling (teh → the) as soon as you type the next \
                         space.",
                        choices(
                            "autocorrect",
                            [(true, "On".to_string()), (false, "Off".to_string())],
                            ui.autocorrect,
                            cx,
                            |this, on, cx| {
                                this.save_setting(
                                    crate::prefs::AUTOCORRECT_KEY,
                                    if on { "on" } else { "off" },
                                );
                                crate::prefs::apply_ui(&this.store, cx);
                            },
                        ),
                    ),
                    setting_row(
                        "Panels open by themselves",
                        "What a chat works on is shown while it works: a video, a game, a phone \
                         app, a page. A panel you close stays closed until that work is done.",
                        choices(
                            "panels-open",
                            [(true, "On".to_string()), (false, "Off".to_string())],
                            crate::prefs::panels_open(&self.store),
                            cx,
                            |this, on, cx| {
                                this.save_setting(
                                    crate::prefs::PANELS_OPEN_KEY,
                                    if on { "on" } else { "off" },
                                );
                                cx.notify();
                            },
                        ),
                    ),
                    setting_row(
                        "Launch animation",
                        "The living light Bhippi opens with, and what it is loading. The app never waits for it.",
                        choices(
                            "launch-animation",
                            [(true, "On".to_string()), (false, "Off".to_string())],
                            crate::prefs::launch_animation(&self.store),
                            cx,
                            |this, on, _| {
                                this.save_setting(
                                    crate::prefs::LAUNCH_ANIMATION_KEY,
                                    if on { "on" } else { "off" },
                                );
                                this.remember_splash();
                            },
                        ),
                    ),
                    setting_row(
                        "Launch at sign-in",
                        "Start Bhippi when you sign in to Windows.",
                        toggle("launch-at-signin", launch).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Err(err) =
                                    super::settings_pages::set_launch_at_signin(!launch)
                                {
                                    this.error = Some(
                                        format!("Could not change sign-in start: {err}").into(),
                                    );
                                }
                                cx.notify();
                            },
                        )),
                    ),
                ],
            ))
            .child(section(
                "Notification area",
                [
                    setting_row(
                        "Minimize to the notification area",
                        "Off: a minimized Bhippi stays on the taskbar, shown as open. On: \
                         minimizing hides it from the taskbar; its icon by the clock brings it \
                         back.",
                        toggle("tray-minimize", tray_minimize).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.save_setting(
                                    crate::prefs::TRAY_MINIMIZE_KEY,
                                    if tray_minimize { "off" } else { "on" },
                                );
                                this.apply_tray_settings();
                                cx.notify();
                            },
                        )),
                    ),
                    setting_row(
                        "Keep running when closed",
                        "The close button hides Bhippi to the notification area: chats, the \
                         Orchestrator, voice and the pet keep working. Quit from the icon's menu \
                         or with Ctrl+Q.",
                        toggle("tray-close", tray_close).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.save_setting(
                                    crate::prefs::TRAY_CLOSE_KEY,
                                    if tray_close { "off" } else { "on" },
                                );
                                this.apply_tray_settings();
                                cx.notify();
                            },
                        )),
                    ),
                ],
            ))
            .into_any_element()
    }

    pub(super) fn pick_projects_root(&mut self, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Create new projects here".into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| this.save_projects_root(path, cx)).ok();
        })
        .detach();
    }

    /// A strip under a page's header with the result of the last action.
    pub(super) fn page_notice(&self, section: Section) -> Option<AnyElement> {
        let (at, text) = self.settings.notice.as_ref()?;
        (*at == section).then(|| {
            crate::diagnostics::log_notice("settings notice", text);
            notice_strip(text.clone())
        })
    }
}

// ---------------------------------------------------------------- building blocks

/// A page: its header card, then (added by the caller) section cards,
/// `CARD_GAP` apart.
pub(super) fn page(section: Section, action: Option<AnyElement>) -> gpui::Div {
    let theme = glass::theme();
    div().flex().flex_col().gap(px(CARD_GAP)).child(kit::header_card(
        section.icon(),
        section.label(),
        section.subtitle(),
        action,
        &theme,
    ))
}

/// A section card: a bold title, then rows with hairlines between them.
pub(super) fn section(
    title: impl Into<SharedString>,
    rows: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    kit::section_card(Some(title.into()), rows, &glass::theme())
        .overflow_hidden()
        .into_any_element()
}

/// A section card without a title.
pub(super) fn plain_section(rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    kit::section_card(None, rows, &glass::theme()).overflow_hidden().into_any_element()
}

/// One row: title and muted description on the left, the control on the
/// right. Highlighted when it matches the search.
pub(super) fn setting_row(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    let (title, detail): (SharedString, SharedString) = (title.into(), detail.into());
    let hit = row_matches(&title, &detail);
    let theme = glass::theme();
    kit::settings_row(title, detail, control, &theme)
        .when(hit, |r| r.bg(glass::tint(theme.accent, 0.08)))
        .into_any_element()
}

/// A row for content wider than a control (lists, forms): title and
/// description above, the content below.
pub(super) fn setting_block(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    content: impl IntoElement,
) -> AnyElement {
    let (title, detail): (SharedString, SharedString) = (title.into(), detail.into());
    let hit = row_matches(&title, &detail);
    let theme = glass::theme();
    div()
        .flex()
        .flex_col()
        .gap(px(SPACE_XS))
        .px(px(CARD_PAD))
        .py(px(ROW_PAD_Y))
        .when(hit, |r| r.bg(glass::tint(theme.accent, 0.08)))
        .child(
            div()
                .text_size(px(TEXT_UI))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
        .when(!detail.is_empty(), |d| {
            d.child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(detail))
        })
        .child(div().mt(px(SPACE_LG)).child(content))
        .into_any_element()
}

/// A muted paragraph inside a card.
pub(super) fn note_row(text: impl Into<SharedString>) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .px(px(CARD_PAD))
        .py(px(SPACE_XL))
        .text_size(px(TEXT_UI))
        .text_color(glass::muted())
        .child(text)
        .into_any_element()
}

/// Muted text for under or beside a control.
pub(super) fn note(text: impl Into<SharedString>) -> gpui::Div {
    let text: SharedString = text.into();
    div().text_size(px(TEXT_META)).text_color(glass::muted()).child(text)
}

/// A tinted strip with a result or a hint, as wide as the cards.
pub(super) fn notice_strip(text: impl Into<SharedString>) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .px(px(CARD_PAD))
        .py(px(SPACE_LG))
        .rounded(px(RADIUS))
        .bg(glass::tint(glass::accent(), 0.12))
        .border_1()
        .border_color(glass::tint(glass::accent(), 0.3))
        .text_size(px(TEXT_UI))
        .child(text)
        .into_any_element()
}

/// A one-line text field in a bordered box `width` wide.
pub(super) fn input_box(input: Entity<TextInput>, width: f32) -> gpui::Div {
    let theme = glass::theme();
    div()
        .flex()
        .items_center()
        .w(px(width))
        .h(px(CONTROL_H))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_sidebar)
        .border_1()
        .border_color(theme.border)
        .child(div().flex_1().min_w_0().child(input))
}

/// A segmented control (the shared one): the options in a well, the
/// current one on a filled segment.
pub(super) fn choices<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: impl IntoIterator<Item = (T, String)>,
    current: T,
    cx: &mut Context<Shell>,
    on_pick: impl Fn(&mut Shell, T, &mut Context<Shell>) + 'static,
) -> impl IntoElement {
    let (values, labels): (Vec<T>, Vec<String>) = options.into_iter().unzip();
    let selected = values.iter().position(|v| *v == current).unwrap_or(usize::MAX);
    kit::segmented(
        id,
        labels.into_iter().map(kit::Segment::label),
        selected,
        &glass::theme(),
        cx.listener(move |this, ix: &usize, _, cx| {
            if let Some(value) = values.get(*ix) {
                on_pick(this, *value, cx);
                cx.notify();
            }
        }),
    )
}

/// A plain button (the shared outline button, without an icon).
pub(super) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    kit::outline_button(id, None, label, &glass::theme())
}

/// The shared outline button with an icon.
pub(super) fn icon_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    kit::outline_button(id, Some(glyph), label, &glass::theme())
}

/// One of several buttons to pick from; the chosen one is filled and ringed.
pub(super) fn pick_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    chosen: bool,
) -> gpui::Stateful<gpui::Div> {
    let theme = glass::theme();
    button(id, label).border_1().border_color(theme.border).when(chosen, |b| {
        b.bg(gpui::Rgba { a: 0.18, ..theme.accent })
            .border_color(theme.accent)
            .text_color(theme.text)
    })
}

/// A button for an action that cannot be undone.
pub(super) fn danger_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    let theme = glass::theme();
    button(id, label).bg(theme.danger).text_color(gpui::white())
}

/// The shared pill toggle.
pub(super) fn toggle(id: impl Into<SharedString>, on: bool) -> gpui::Stateful<gpui::Div> {
    kit::pill_toggle(id, on, &glass::theme())
}

/// − value + : a number stepped by two buttons.
pub(super) fn stepper(
    id: &'static str,
    value: impl Into<SharedString>,
    width: f32,
    down: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    up: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let value: SharedString = value.into();
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .child(button(SharedString::from(format!("{id}-down")), "−").on_click(down))
        .child(
            div()
                .min_w(px(width))
                .flex()
                .justify_center()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
        .child(button(SharedString::from(format!("{id}-up")), "+").on_click(up))
}

/// A 6 px status dot in a colour.
pub(super) fn dot(color: gpui::Rgba) -> gpui::Div {
    div().flex_none().size(px(bhippi_ui::theme::STATUS_DOT)).rounded_full().bg(color)
}

/// A glyph at the size rows use.
pub(super) fn row_icon(glyph: Icon) -> gpui::Svg {
    icon(glyph).size(px(ICON)).text_color(glass::muted())
}

// ---------------------------------------------------------------- Orchestrator

impl Shell {
    /// Saves a change to the Orchestrator's settings and applies it.
    fn change_orchestrator_settings(
        &mut self,
        change: &dyn Fn(&mut bhippi_core::orchestrator::OrchestratorSettings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.clone();
        let store = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut settings = bhippi_core::orchestrator::OrchestratorSettings::load(&store);
        change(&mut settings);
        let saved = settings.save(&store);
        drop(store);
        if let Err(err) = saved {
            self.error = Some(format!("Could not save: {err}").into());
        }
        self.sync_orchestrator_settings();
        self.sync_ctrl_hook(window, cx);
        cx.notify();
    }

    /// Settings › Orchestrator: its agent and model, the spawn limit, the
    /// cost budget per run, and double-tap Ctrl (in Bhippi or everywhere).
    fn render_orchestrator_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        use bhippi_core::orchestrator::{MAX_BUDGET_CENTS, OrchestratorSettings, usd};
        let settings = OrchestratorSettings::load(
            &self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let workspace = self.workspace.read(cx);
        let save = |change: Box<dyn Fn(&mut OrchestratorSettings)>| {
            move |this: &mut Shell,
                  _: &gpui::ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<Shell>| {
                this.change_orchestrator_settings(&*change, window, cx)
            }
        };

        let mut agents = div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(420.));
        // Agents switched off for chats (Settings › Providers) are not offered.
        let off = crate::prefs::providers_off(&self.store);
        for agent in workspace
            .agents()
            .iter()
            .filter(|a| a.id == settings.agent || (a.install.is_some() && !off.contains(&a.id)))
        {
            let id = agent.id.clone();
            agents = agents.child(
                pick_button(
                    SharedString::from(format!("orch-agent-{}", agent.id)),
                    agent.display_name.clone(),
                    agent.id == settings.agent,
                )
                .on_click(cx.listener(save(Box::new(move |s| {
                    s.agent = id.clone();
                    s.model = None;
                    s.effort = None;
                })))),
            );
        }
        let mut models =
            div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(420.)).child(
                pick_button("orch-model-default", "Default", settings.model.is_none())
                    .on_click(cx.listener(save(Box::new(|s| (s.model, s.effort) = (None, None))))),
            );
        if let Some(Ok(list)) =
            workspace.agent_extras(&settings.agent).and_then(|e| e.models.as_ref())
        {
            for model in list.iter().filter(|m| !m.is_default).take(8) {
                let id = model.id.clone();
                models = models.child(
                    pick_button(
                        SharedString::from(format!("orch-model-{}", model.id)),
                        bhippi_ui::composer::model_label(model),
                        settings.model.as_deref() == Some(model.id.as_str()),
                    )
                    .on_click(cx.listener(save(Box::new(move |s| {
                        (s.model, s.effort) = (Some(id.clone()), None)
                    })))),
                );
            }
        }
        let limit = settings.max_children;
        let double = settings.double_ctrl;
        let everywhere = settings.double_ctrl_everywhere;
        let budget = settings.budget_cents;
        // $1 steps up to $20, then $5 steps; down to 0 (no limit).
        let budget_step = |cents: u32, up: bool| -> u32 {
            let step = if cents > 2_000 || (up && cents == 2_000) { 500 } else { 100 };
            if up {
                (cents / 100 * 100 + step).min(MAX_BUDGET_CENTS)
            } else {
                cents.saturating_sub(if cents.is_multiple_of(100) { step } else { cents % 100 })
            }
        };
        let budget_label =
            if budget == 0 { "No limit".to_string() } else { usd(f64::from(budget) / 100.) };
        let hook_note = match (&self.orchestrator.hook_error, everywhere && double) {
            (Some(err), _) => Some(err.clone()),
            (None, true) if !self.orchestrator.hook_allowed => {
                Some("Not in this session (the smoke run never installs the hook).".to_string())
            }
            _ => None,
        };
        let scope = kit::segmented(
            "orch-ctrl-scope",
            ["In Bhippi only", "Everywhere"].map(kit::Segment::label),
            usize::from(everywhere),
            &glass::theme(),
            cx.listener(|this, ix: &usize, window, cx| {
                let everywhere = *ix == 1;
                this.change_orchestrator_settings(
                    &|s| s.double_ctrl_everywhere = everywhere,
                    window,
                    cx,
                );
            }),
        );

        page(Section::Orchestrator, None)
            .child(section(
                "Lead agent",
                [
                    note_row(
                        "One lead agent above every project. Double-tap Ctrl to talk to it: a \
                         bar slides out of the top edge of the screen, over whatever you are \
                         doing, even with Bhippi minimised. It can create and open projects and start, check on and hand \
                         off chats with any agent. It works in its own folder, not in your \
                         projects.",
                    ),
                    setting_row(
                        "Agent",
                        "The lead agent for new Orchestrator runs (Claude by default).",
                        agents,
                    ),
                    setting_row("Model", "The CLI's default model, or a pick.", models),
                ],
            ))
            .child(section(
                "Limits",
                [
                    setting_row(
                        "Chats per run",
                        "The most chats one Orchestrator run may start (none by default). \
                         Each shows in its project's sidebar.",
                        stepper(
                            "orch-limit",
                            if limit == 0 { "No limit".to_string() } else { limit.to_string() },
                            72.,
                            cx.listener(save(Box::new(|s| {
                                s.max_children = s.max_children.saturating_sub(1)
                            }))),
                            cx.listener(save(Box::new(|s| {
                                s.max_children = (s.max_children + 1).min(50)
                            }))),
                        ),
                    ),
                    setting_row(
                        "Budget per run",
                        "Optional: what the chats one Orchestrator run starts may cost in total, \
                         from their usage reports (none by default). When a limit is reached, the \
                         run can no longer start or message chats until you raise it.",
                        stepper(
                            "orch-budget",
                            budget_label,
                            72.,
                            cx.listener(save(Box::new(move |s| {
                                s.budget_cents = budget_step(s.budget_cents, false)
                            }))),
                            cx.listener(save(Box::new(move |s| {
                                s.budget_cents = budget_step(s.budget_cents, true)
                            }))),
                        ),
                    ),
                ],
            ))
            .child(section(
                "Double-tap Ctrl",
                [
                    setting_row(
                        "Double-tap Ctrl",
                        "Two quick taps of Ctrl open or close the Orchestrator.",
                        toggle("orch-double-ctrl", double).on_click(
                            cx.listener(save(Box::new(|s| s.double_ctrl = !s.double_ctrl))),
                        ),
                    ),
                    setting_row(
                        "Where",
                        "Everywhere (the default) also works while another app is in front or \
                         Bhippi is minimised; the bar opens on top and Bhippi's window stays \
                         where it is. It needs a keyboard hook, which sees every key press; \
                         Bhippi only checks whether Ctrl went down or up alone, and never records \
                         or stores any key.",
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(SPACE_XS))
                            .child(div().when(!double, |row| row.opacity(0.5)).child(scope))
                            .children(hook_note.map(note)),
                    ),
                ],
            ))
            .into_any_element()
    }

    /// "Default mode for new chats": the five permission modes.
    pub(super) fn render_default_mode(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.workspace.read(cx).default_mode();
        let options =
            bhippi_ui::composer::MODES.iter().map(|(mode, label, _)| (*mode, label.to_string()));
        let choices = choices("default-mode", options, current, cx, |this, mode, cx| {
            let bypass = mode == bhippi_protocol::PermissionMode::FullAuto;
            if bypass && !crate::prefs::bypass_allowed(&this.store) {
                this.settings.confirm = Some(Confirm::AllowBypass);
            } else {
                this.workspace.update(cx, |w, _| w.set_default_mode(mode));
            }
            cx.notify();
        });
        let detail = if current == bhippi_protocol::PermissionMode::FullAuto {
            "Bypass permissions: agents run commands and change or delete files without asking."
        } else {
            "Each chat can still change its own mode under the composer."
        };
        // Wrapped so the pill hugs its options instead of filling the row.
        setting_block("Default mode for new chats", detail, div().flex().child(choices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_navigate_knows_every_settings_page() {
        for section in Section::ALL {
            let name = bhippi_core::app_nav::settings_section(section.label());
            assert_eq!(name, Some(section.label()), "{section:?}");
            assert_eq!(Section::from_label(section.label()), Some(section));
        }
        assert_eq!(bhippi_core::app_nav::SETTINGS_SECTIONS.len(), Section::ALL.len());
    }

    #[test]
    fn the_nav_groups_hold_every_page_once_in_order() {
        let flat: Vec<Section> =
            NAV_GROUPS.iter().flat_map(|(_, pages)| pages.iter().copied()).collect();
        assert_eq!(flat, Section::ALL);
        let labels: Vec<Option<&str>> = NAV_GROUPS.iter().map(|(label, _)| *label).collect();
        assert_eq!(labels, [None, Some("Workspace"), Some("System"), None]);
        assert_eq!(NAV_GROUPS[0].1, [Section::General, Section::Projects, Section::ArchivedChats]);
        assert_eq!(NAV_GROUPS[3].1, [Section::Feedback, Section::About]);
        assert!(NAV_GROUPS[1].1.contains(&Section::Providers));
        assert!(NAV_GROUPS[2].1.contains(&Section::Secrets));
        // Phone and Pet sit between Voice and Browser.
        let workspace = NAV_GROUPS[1].1;
        let voice = workspace.iter().position(|s| *s == Section::Voice).unwrap();
        assert_eq!(
            workspace[voice + 1..voice + 4],
            [Section::Phone, Section::Pet, Section::Browser]
        );
    }

    #[test]
    fn every_word_must_match() {
        assert!(text_matches("branch git", "Git: worktree location, branch prefix"));
        assert!(text_matches("  ", "anything"));
        assert!(!text_matches("branch svn", "Git: branch prefix"));
        assert!(text_matches("SCROLL", "Scrollback"));
    }

    #[test]
    fn search_narrows_the_pages_and_their_groups() {
        assert_eq!(matching_sections("").len(), Section::ALL.len());
        assert_eq!(matching_sections("scrollback"), [Section::Terminal]);
        assert_eq!(matching_sections("homepage"), [Section::Browser]);
        assert_eq!(matching_sections("companion"), [Section::Pet]);
        assert_eq!(matching_sections("mcp"), [Section::McpServers]);
        assert!(matching_sections("bypass").contains(&Section::Permissions));
        assert!(matching_sections("deepgram").contains(&Section::Secrets));
        assert!(matching_sections("zzzz").is_empty());
        // Page names and row titles match too.
        assert_eq!(matching_sections("shortcuts"), [Section::Shortcuts]);
        assert_eq!(matching_sections("nesting depth"), [Section::Projects]);
        assert!(matching_sections("accounts").contains(&Section::Providers));
        assert!(matching_sections("install on quit").contains(&Section::About));
        // Only the groups with a match stay, in order.
        let groups = nav_groups(&matching_sections("scrollback"));
        assert_eq!(groups, [(Some("Workspace"), vec![Section::Terminal])]);
        let groups = nav_groups(&matching_sections("default model"));
        assert!(groups.iter().any(|(_, pages)| pages.contains(&Section::Providers)));
        assert_eq!(nav_groups(&Section::ALL).len(), NAV_GROUPS.len());
    }

    #[test]
    fn rows_light_up_while_a_search_is_active() {
        ROW_QUERY.with(|q| *q.borrow_mut() = Some("scroll".into()));
        assert!(row_matches("Scrollback", "Lines kept above the screen"));
        assert!(!row_matches("Text size", "In points"));
        ROW_QUERY.with(|q| *q.borrow_mut() = None);
        assert!(!row_matches("Scrollback", ""));
    }

    /// Every setting Bhippi stored before Settings was rebuilt, by key.
    const STORED_KEYS: &[&str] = &[
        crate::prefs::THEME_KEY,
        crate::prefs::CHAT_TEXT_SIZE_KEY,
        crate::prefs::SEND_KEY_KEY,
        crate::prefs::ACCENT_KEY,
        crate::prefs::WORKSPACE_MODE_KEY,
        crate::prefs::AUTO_ARCHIVE_KEY,
        crate::prefs::PLAN_TASKS_KEY,
        crate::prefs::QP_PASSES_KEY,
        crate::prefs::AUTO_QP_KEY,
        crate::prefs::SPELL_CHECK_KEY,
        crate::prefs::AUTOCORRECT_KEY,
        crate::prefs::PANELS_OPEN_KEY,
        crate::prefs::BYPASS_ALLOWED_KEY,
        crate::prefs::TERMINAL_SHELL_KEY,
        crate::prefs::TERMINAL_FONT_KEY,
        crate::prefs::TERMINAL_SCROLLBACK_KEY,
        crate::prefs::TERMINAL_CURSOR_KEY,
        crate::prefs::TERMINAL_BLINK_KEY,
        crate::prefs::BROWSER_HOMEPAGE_KEY,
        crate::prefs::BROWSER_ALLOWED_SITES_KEY,
        crate::prefs::BROWSER_DOWNLOADS_DIR_KEY,
        crate::prefs::WORKTREES_ROOT_KEY,
        crate::prefs::MCP_SERVERS_KEY,
        crate::prefs::TRAY_MINIMIZE_KEY,
        crate::prefs::TRAY_CLOSE_KEY,
        crate::browser::AGENT_TOOLS_KEY,
        bhippi_core::BRANCH_PREFIX_KEY,
        bhippi_github::CLIENT_ID_KEY,
        bhippi_github::LOGIN_KEY,
        bhippi_computer::ENABLED_KEY,
        bhippi_computer::ALLOW_KEY,
        bhippi_computer::ANY_APP_KEY,
        bhippi_computer::REFUSE_SENSITIVE_KEY,
        bhippi_computer::DOWNLOADS_RUN_KEY,
        bhippi_computer::CHATS_KEY,
        bhippi_computer::APPS_KEY,
        bhippi_computer::PREFER_BLENDER_KEY,
        bhippi_core::orchestrator::AGENT_KEY,
        bhippi_core::orchestrator::MODEL_KEY,
        bhippi_core::orchestrator::MAX_CHILDREN_KEY,
        bhippi_core::orchestrator::DOUBLE_CTRL_KEY,
        bhippi_core::orchestrator::DOUBLE_CTRL_SCOPE_KEY,
        bhippi_core::orchestrator::BUDGET_KEY,
        bhippi_core::subchats::ENABLED_KEY,
        bhippi_core::subchats::MAX_CHILDREN_KEY,
        bhippi_core::subchats::MAX_DEPTH_KEY,
        crate::shortcuts::OVERRIDES_KEY,
        "projects_root",
        "max_running",
        "default_mode",
        "accounts.auto_switch",
        "accounts.strategy",
        "notify.chat_done",
        "notify.approval",
        "notify.update",
        "updates.channel",
        "updates.auto_download",
        "updates.install_on_quit",
        "voice.input",
        "voice.listen_on_open",
        "voice.speak_replies",
        "voice.wake",
        "voice.wake_sensitivity",
        "voice.dictation",
        "voice.dictation_shortcut",
        "voice.engine",
        "voice.engine_v2",
        "voice.silence_ms",
        "voice.turn_pause_ms",
        "voice.no_speech_s",
        "voice.chime_in",
        "voice.mic",
        "voice.speaker",
        "voice.wake_word",
        "voice.stop_phrase",
        bhippi_core::brain::ENABLED_KEY,
        bhippi_core::brain::PERSONALITY_KEY,
        bhippi_core::brain::PERSONALITY_NOTES_KEY,
        bhippi_phone::ENABLED_KEY,
        bhippi_phone::INPUT_KEY,
        bhippi_phone::PORT_KEY,
        bhippi_phone::DEVICES_KEY,
        crate::pets::SHOW_KEY,
        crate::pets::PET_KEY,
        crate::pets::ROAM_KEY,
        crate::pets::SIZE_KEY,
        crate::pets::REACTS_KEY,
        crate::pets::PERSONALITY_KEY,
        "agent.claude.default_model",
        "agent.codex.default_effort",
        "permissions.allow.p1",
    ];

    #[test]
    fn the_orchestrator_knows_every_setting_as_allowed_or_not() {
        use bhippi_core::app_actions::{NOT_FOR_AGENTS, SETTINGS};
        for key in ROWS.iter().filter_map(|r| r.key) {
            assert!(
                SETTINGS.contains(&key) ^ NOT_FOR_AGENTS.contains(&key),
                "{key}: put it in exactly one of app_actions::SETTINGS or NOT_FOR_AGENTS"
            );
        }
        for key in SETTINGS.iter().chain(&NOT_FOR_AGENTS) {
            assert!(ROWS.iter().any(|r| r.key == Some(key)), "{key} has no row");
        }
    }

    #[test]
    fn every_stored_setting_has_a_row() {
        for key in STORED_KEYS {
            assert!(
                ROWS.iter().any(|r| r.key.is_some_and(|pattern| key_matches(pattern, key))),
                "no settings row for {key}"
            );
        }
        for kind in crate::notify::NotifyKind::ALL {
            assert!(STORED_KEYS.contains(&kind.key()), "{}", kind.key());
        }
    }

    /// The page files, where every row title must be written out.
    const PAGE_SOURCES: &[&str] = &[
        include_str!("settings.rs"),
        include_str!("settings_pages.rs"),
        include_str!("settings_extra.rs"),
        include_str!("settings_harness.rs"),
        include_str!("providers.rs"),
        include_str!("accounts.rs"),
        include_str!("updates.rs"),
        include_str!("voice_ui.rs"),
        include_str!("voice_phrases.rs"),
        include_str!("computer.rs"),
        include_str!("phone.rs"),
        include_str!("settings_pet.rs"),
        include_str!("settings_memory.rs"),
        include_str!("../notify.rs"),
    ];

    #[test]
    fn every_row_is_drawn_by_a_page() {
        for row in ROWS {
            let literal = format!("\"{}\"", row.title);
            // The table above is in this file too, so the title must be
            // written at least twice here or once elsewhere.
            let count: usize = PAGE_SOURCES.iter().map(|s| s.matches(&literal).count()).sum();
            assert!(count >= 2, "no page draws the row {literal} ({:?})", row.section);
        }
        let mut titles: Vec<(Section, &str)> = ROWS.iter().map(|r| (r.section, r.title)).collect();
        titles.sort_by_key(|(s, t)| (s.label(), *t));
        let before = titles.len();
        titles.dedup();
        assert_eq!(titles.len(), before, "a row is listed twice");
    }

    #[test]
    fn row_keys_match_by_pattern() {
        assert!(key_matches("ui.theme", "ui.theme"));
        assert!(!key_matches("ui.theme", "ui.theme2"));
        assert!(key_matches("agent.*.default_model", "agent.codex.default_model"));
        assert!(!key_matches("agent.*.default_model", "agent.codex.default_effort"));
        assert!(key_matches("voice.engine*", "voice.engine_v2"));
        assert!(key_matches("permissions.allow.*", "permissions.allow.abc"));
        assert!(!key_matches("permissions.allow.*", "permissions.bypass_allowed"));
    }

    #[test]
    fn reset_keeps_rules_login_window_and_unknown_keys() {
        let stored: Vec<String> = [
            "ui.theme",
            "agent.claude.default_model",
            "permissions.allow.p1",
            "github.login",
            "window.bounds",
            "sidebar.mode",
            "updates.notes",
            "voice.engine_v2",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            reset_keys(&stored),
            ["ui.theme", "agent.claude.default_model", "voice.engine_v2"]
        );
    }

    #[test]
    fn reset_all_keeps_projects_and_chats() {
        let store: SharedStore = std::sync::Arc::new(std::sync::Mutex::new(
            bhippi_store::Store::open_in_memory().unwrap(),
        ));
        let (project, chat) = {
            let mut locked = store.lock().unwrap();
            let project = locked.add_project(r"D:\Projects\demo").unwrap();
            let chat = locked.create_chat(&project.id, "claude").unwrap();
            locked.set_setting("ui.theme", "light").unwrap();
            locked.set_setting("terminal.scrollback", "50000").unwrap();
            locked.set_setting("max_running", "2").unwrap();
            locked
                .set_setting(&bhippi_core::allow_rules::setting_key(&project.id), "[\"Read\"]")
                .unwrap();
            (project, chat)
        };
        assert_eq!(reset_settings(&store), Ok(3));
        let locked = store.lock().unwrap();
        assert_eq!(locked.get_setting("ui.theme").unwrap(), None);
        assert_eq!(locked.get_setting("max_running").unwrap(), None);
        assert!(
            locked
                .get_setting(&bhippi_core::allow_rules::setting_key(&project.id))
                .unwrap()
                .is_some()
        );
        assert_eq!(locked.list_projects().unwrap().len(), 1);
        assert_eq!(
            locked.list_chats().unwrap().iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
            [chat.id]
        );
        drop(locked);
        assert_eq!(reset_settings(&store), Ok(0));
    }
}
