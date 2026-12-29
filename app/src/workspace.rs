//! The main window: the sidebar and the working surface, where the chats
//! (one to four) and the tool panels tile themselves (`panels`).

pub mod accounts_ui;
pub mod agents;
pub mod archive_note;
mod aurora;
mod avatar_ui;
pub mod bar;
mod changes;
mod delete_chat_ui;
mod dense;
mod diff_model;
mod diff_pane;
mod diff_search;
mod dock;
pub(crate) mod draw_editor;
mod file_tree;
mod file_view;
mod files;
mod films;
mod game_content;
pub(crate) mod game_library;
pub(crate) mod game_pane;
mod game_sound;
mod handoff;
mod history;
mod image_overlay;
mod image_view;
pub(crate) mod manip;
mod message_actions;
mod mobile_pane;
mod model_view;
mod multi_panel;
mod named;
mod node_editor;
mod overview;
pub(crate) mod panel_layout;
mod panels;
mod picture_demo;
mod popout;
mod previews;
mod project_new;
mod project_panel;
pub mod pull_request;
mod reorder;
mod right_cards;
mod selection;
mod session_pane;
mod sidebar;
mod sidebar_collapsed;
mod splitter;
pub(crate) mod start;
mod studio;
mod subchat_ui;
mod switching;
mod tasks_all;
mod tasks_pane;
mod terminal_pane;
pub mod tree;
mod usage_data;
mod usage_pane;
mod usage_turns;
mod user_worktrees;
mod video_demo;
mod video_pane;
mod worktree_ui;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use async_channel::Receiver;
use bhippi_core::delete_chat::{
    ChatFilePlaces, ChatFolder, DeleteChatError, DeletedChat, chat_folder, delete_chat_and_files,
};
use bhippi_core::{
    AgentInfo, ChatHub, ChatSettings, ChatTarget, ChatWorktree, Core, CoreUpdate, HubNotice,
    SharedStore, WorktreeError, chat_cwd, prepare_worktree,
};
use bhippi_protocol::{AgentEvent, Chat, PermissionMode, Project, WorkspaceMode};
use bhippi_store::Store;
use bhippi_ui::theme::{FONT_UI, RADIUS_SURFACE, SURFACE_GAP, TEXT_META, Theme, active_theme};
use bhippi_ui::{
    ChatRequest, ChatView, ChatViewEvent, ComposerChoice, ProviderOption, ProviderStatus, TextInput,
};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, KeyBinding, SharedString, Subscription, Window,
    actions, div, prelude::*, px,
};

/// The scripted agent that ships next to the app; needs no account.
pub const DEMO_AGENT: &str = "demo";
const DEFAULT_AGENT_KEY: &str = "default_agent";
const MAX_RUNNING_KEY: &str = "max_running";
const DEFAULT_MODE_KEY: &str = "default_mode";
/// How many chats the Multi-chat preset (and the benchmark) open by
/// themselves. The user can open any number side by side (UI fixes U11).
pub const AUTO_PANES: usize = 4;
/// Most core updates applied in one go before the UI gets a turn.
const MAX_UPDATE_BATCH: usize = 1024;

actions!(
    workspace,
    [
        ToggleOverview,
        ToggleSidebar,
        ClosePane,
        FocusNextPane,
        FillPanel,
        NextChat,
        PreviousChat,
        FindInDiff,
        CloseDiffSearch,
        DiffSearchNext,
        DiffSearchPrev
    ]
);

pub fn init(cx: &mut gpui::App) {
    bind_keys(cx, &|id| {
        crate::shortcuts::rebindable(id).map(|r| r.default.to_string()).unwrap_or_default()
    });
}

const TAB_CHATS: &str = "Workspace && !BhippiTextInput && !BhippiTerminal && !KeepsTab";
const TAB_CHATS_TYPING: &str = "Workspace > BhippiComposer > BhippiTextInput";

/// The workspace's keys; `keys` gives a rebindable shortcut's keys by id.
pub fn bind_keys(cx: &mut gpui::App, keys: &dyn Fn(&str) -> String) {
    use crate::shortcuts::{self as s, binding};
    cx.bind_keys([
        binding(&keys(s::MISSION_CONTROL), "ctrl-shift-o", ToggleOverview, Some("Workspace")),
        binding(&keys(s::SIDEBAR), "ctrl-b", ToggleSidebar, Some("Workspace")),
        // Inside the Terminal pane the keys go to the shell (Ctrl+B is a
        // shell and tmux key), not to the sidebar.
        binding(
            &keys(s::SIDEBAR),
            "ctrl-b",
            gpui::NoAction,
            Some(bhippi_terminal::view::KEY_CONTEXT),
        ),
        binding(&keys(s::CLOSE_PANE), "ctrl-w", ClosePane, Some("Workspace")),
        binding(&keys(s::NEXT_PANE), "ctrl-tab", FocusNextPane, Some("Workspace")),
        binding(&keys(s::FILL_PANEL), "ctrl-space", FillPanel, Some("Workspace")),
        // Text boxes other than the message box, the terminal and a running
        // game keep Tab.
        KeyBinding::new("tab", NextChat, Some(TAB_CHATS)),
        KeyBinding::new("shift-tab", PreviousChat, Some(TAB_CHATS)),
        KeyBinding::new("tab", NextChat, Some(TAB_CHATS_TYPING)),
        KeyBinding::new("shift-tab", PreviousChat, Some(TAB_CHATS_TYPING)),
        binding(&keys(s::FIND_IN_DIFF), "ctrl-f", FindInDiff, Some("DiffPane")),
        KeyBinding::new("escape", CloseDiffSearch, Some("DiffPane")),
        KeyBinding::new("f3", DiffSearchNext, Some("DiffPane")),
        KeyBinding::new("shift-f3", DiffSearchPrev, Some("DiffPane")),
        KeyBinding::new("ctrl-s", file_view::SaveFile, Some(file_view::KEY_CONTEXT)),
    ]);
    game_pane::bind_stage_keys(cx);
}

pub use history::LayoutPreset;
pub(crate) use message_actions::earlier_page;
pub use panel_layout::Arrangement;
pub use panels::PanelKey;
pub use sidebar_collapsed::SidebarMode;

/// The file a chat's tool call works on, made absolute against that chat's
/// folder, with the lines or edited text the call names (plan SW16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SurfaceFile {
    pub path: std::path::PathBuf,
    pub lines: Option<std::ops::Range<usize>>,
    pub find: Option<String>,
}

/// The tool panels (besides the chats) the working surface can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneTab {
    /// The session overview: environment, context, changes, background tasks.
    Session,
    /// The focused chat's background tasks.
    Tasks,
    Diff,
    Files,
    Terminal,
    Browser,
    /// Token usage and its estimated API value, by provider, account and model.
    Usage,
    /// Every chat across every project at a glance.
    Mission,
    /// A phone or tablet beside the chat, for building mobile apps
    /// (docs/mobile-dev-plan.md). Not Phone mode.
    Mobile,
    /// The game of the project in front (engine plan §8).
    Game,
    /// The videos of the project in front and the desk they are edited on
    /// (docs/video-plan.md §14).
    Video,
}

impl PaneTab {
    /// The pane called `name` in [`bhippi_core::app_actions::PANES`].
    pub fn from_action_name(name: &str) -> Option<Self> {
        Some(match name {
            "session" => Self::Session,
            "tasks" => Self::Tasks,
            "diff" => Self::Diff,
            "files" => Self::Files,
            "terminal" => Self::Terminal,
            "browser" => Self::Browser,
            "usage" => Self::Usage,
            "mission control" => Self::Mission,
            "mobile" => Self::Mobile,
            "game" => Self::Game,
            "video" => Self::Video,
            _ => return None,
        })
    }

    pub const ALL: [Self; 11] = [
        Self::Session,
        Self::Tasks,
        Self::Diff,
        Self::Files,
        Self::Terminal,
        Self::Browser,
        Self::Usage,
        Self::Mission,
        Self::Mobile,
        Self::Game,
        Self::Video,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Tasks => "Background tasks",
            Self::Diff => "Diff",
            Self::Files => "Files",
            Self::Terminal => "Terminal",
            Self::Browser => "Browser",
            Self::Usage => "Usage",
            Self::Mission => "Mission Control",
            Self::Mobile => "Mobile",
            Self::Game => "Game",
            Self::Video => "Video",
        }
    }

    /// The name saved panel sets and the smoke run use.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Tasks => "tasks",
            Self::Diff => "diff",
            Self::Files => "files",
            Self::Terminal => "terminal",
            Self::Browser => "browser",
            Self::Usage => "usage",
            Self::Mission => "mission",
            Self::Mobile => "mobile",
            Self::Game => "game",
            Self::Video => "video",
        }
    }

    pub const fn icon(self) -> bhippi_ui::icons::Icon {
        use bhippi_ui::icons::Icon;
        match self {
            Self::Session => Icon::PanelRight,
            Self::Tasks => Icon::ListTodo,
            Self::Diff => Icon::Diff,
            Self::Files => Icon::Folder,
            Self::Terminal => Icon::Terminal,
            Self::Browser => Icon::Globe,
            Self::Usage => Icon::Gauge,
            Self::Mission => Icon::Grid,
            Self::Mobile => Icon::Devices,
            Self::Game => Icon::Gamepad,
            Self::Video => Icon::Film,
        }
    }

    /// The smoke run's and tests' name for a pane ("session", "diff", …).
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.key().eq_ignore_ascii_case(name) || t.label().eq_ignore_ascii_case(name))
            .or(match name {
                "context" | "overview" => Some(Self::Session),
                "editor" => Some(Self::Files),
                "git" => Some(Self::Diff),
                _ => None,
            })
    }
}

/// How to open a chat that is not already on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// Show it in the focused pane.
    Replace,
    /// Add a pane beside the others (or replace the focused one when all are in use).
    Split,
}

/// What the workspace asks of the shell around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceEvent {
    /// Bring the project window up on this project (the Orchestrator's `project_open`).
    ShowProject(String),
    /// Something the user may want a notification about.
    Notify {
        kind: crate::notify::NotifyKind,
        /// The chat's name and project, for the toast.
        title: String,
        body: String,
        /// The chat is in a pane on screen (not behind Mission Control).
        on_screen: bool,
        /// The chat a click on the notification opens.
        chat_id: String,
    },
    /// The sidebar asked for a new project (the New project dialog).
    NewProject,
    /// The start screen asked for a sample project or the intro tour.
    Start(start::StartAction),
    /// Light ↔ dark (the Orchestrator's `app_action`).
    SwitchTheme,
    /// The Orchestrator saved this setting: apply it now.
    SettingChanged(String),
    /// Show the plain projects window, Mission Control or a settings page
    /// (the Orchestrator's `app_navigate`, the sidebar's Bhippi OS menu).
    /// Projects and chats are opened here first, then arrive as `ShowProject`.
    Navigate(bhippi_core::app_nav::NavTarget),
    /// A chat view asked for something the shell owns (appearance, the
    /// Terminal panel, the Orchestrator).
    ChatRequest(ChatRequest),
    /// Show Settings › Providers › this agent (sign-in, or why it is not
    /// working), asked from a composer's provider panel.
    OpenProviderPage(String),
    /// Settings › Providers › Get models.
    GetOpenModels,
    /// Add an account to this agent (the picker's form): its name if one
    /// was typed, and its API key for an agent that takes one.
    AddAccount { agent_id: String, label: Option<String>, key: Option<String> },
    /// A chat composer's mic: dictate into it (the shell owns the voice).
    Dictate(Entity<ChatView>),
    /// Dictation into a composer was stopped there (Enter, Esc, the mic).
    StopDictation { cancel: bool },
    /// Let this chat use the computer again (its "Stopped: …" notice).
    AllowComputer(String),
}

/// One chat on screen, with its own live view.
struct Pane {
    /// Its panel's id: stays when another chat replaces this one.
    uid: u64,
    chat_id: String,
    view: Entity<ChatView>,
    /// Newest stored event the view was loaded with; older live updates are skipped.
    loaded_seq: i64,
    _subscription: Subscription,
}

/// What Mission Control shows for a chat besides its status.
#[derive(Debug, Clone, Default)]
struct Activity {
    /// The latest thing the agent said or did, one line.
    last_line: Option<String>,
}

pub struct Workspace {
    store: SharedStore,
    core: Core,
    /// Where per-chat git worktrees are created.
    worktrees_root: PathBuf,
    /// Folder each chat's agent works in, once known.
    cwds: HashMap<String, PathBuf>,
    /// Only opaque chat/call IDs and fixed, local action labels. Never retain tool input.
    /// Other chats' tool calls in flight: chat, call id, the pane it shows
    /// in, a short label, and the file (absolute) it works on when it names one.
    previews: previews::Previews,
    surface_work: Vec<(String, String, PaneTab, &'static str, Option<SurfaceFile>)>,
    /// Chats whose worktree is being created, with the messages sent meanwhile.
    preparing: HashMap<String, Vec<(String, Vec<PathBuf>)>>,
    /// Chats being copied into a new one (Fork).
    forking: HashSet<String>,
    /// Agent given to new chats.
    default_agent: String,
    /// True once the user has picked the default agent themselves.
    agent_chosen: bool,
    agents: Vec<AgentInfo>,
    /// When agents were last detected, for detecting again when the window
    /// comes back after a while.
    last_detect: std::time::Instant,
    /// How many looks in a row found a once-installed agent's CLI missing.
    detect_misses: HashMap<String, u8>,
    /// Agents installed on this PC this run or the last: looked for again
    /// while they are missing ([`agents::agents_to_watch`]).
    known_installed: HashSet<String>,
    /// When each installed agent's program file was last written, as of the
    /// last detection: a change means it was updated.
    stamps: HashMap<String, Option<std::time::SystemTime>>,
    /// A quick look ([`Workspace::recheck_agents`]) is running.
    rechecking: bool,
    /// When the last quick look started.
    last_recheck: std::time::Instant,
    /// The slow look for unavailable agents is running.
    watching: bool,
    /// A detection has finished since the app started: until then nothing
    /// is known to be missing.
    agents_detected: bool,
    /// What [`agents::INSTALLS_KEY`] holds (written only on a change).
    installs_saved: Option<String>,
    /// Chats on screen whose background tasks still run after their turn.
    background_working: std::collections::HashSet<String>,
    /// Chats whose quality passes go on by themselves (`HubNotice::QpChanged`):
    /// working too, also between two of their turns.
    passes_working: HashSet<String>,
    /// Of those, the ones whose "finished" waits for the last pass.
    held_news: crate::notify::HeldNews,
    /// What [`OPEN_CHATS_KEY`] holds now (so it is written only on a change).
    open_chats_saved: Option<String>,
    /// Models and update notices per agent, filled in after detection.
    extras: HashMap<String, agents::AgentExtras>,
    agent_menu_open: bool,
    /// The sidebar's Add project menu (Open folder… / New project…) is open.
    add_menu_open: bool,
    /// The menu above the sidebar's Bhippi OS row (Settings, About, Quit) is open.
    app_menu_open: bool,
    /// When a click outside last closed that menu (so the same click on its
    /// row does not open it again).
    app_menu_closed_at: Option<std::time::Instant>,
    projects: Vec<Project>,
    chats: Vec<Chat>,
    panes: Vec<Pane>,
    focused: usize,
    /// The id the next chat pane gets.
    next_pane_uid: u64,
    activity: HashMap<String, Activity>,
    /// The tool panels, their layout and its animation.
    panels: panels::Panels,
    changes: changes::ChangesState,
    browser: files::BrowserState,
    /// Session overview sections the user folded away.
    session_closed: HashSet<session_pane::Section>,
    /// The right card column's folded cards (remembered).
    right_folds: right_cards::Folds,
    /// The Usage panel's choices and the reports it read.
    usage: usage_pane::UsageState,
    /// A chat shown outside the panes (the Orchestrator bubble) whose
    /// subagent was opened in the Session pane, with its live view.
    external_task_view: Option<(String, Entity<ChatView>)>,
    /// Create PR, per chat (Session pane › Changes).
    pull_requests: HashMap<String, pull_request::PrState>,
    /// The Session pane's Background tasks, subagent and terminal views.
    tasks: tasks_pane::TasksState,
    /// The Diff pane's scroll position, so its file list can jump to a file.
    diff_scroll: gpui::ScrollHandle,
    diff_list_scroll: gpui::UniformListScrollHandle,
    /// Keyboard focus inside the Diff pane (Ctrl+F searches it).
    diff_focus: gpui::FocusHandle,
    /// Terminal tabs, created the first time the Terminal tab is opened.
    terminals: Option<Entity<bhippi_terminal::TerminalTabs>>,
    /// Terminals made from a project's **+**, with their project (U15.1).
    project_terminals: Vec<(bhippi_terminal::TabId, String)>,
    /// Terminals agents started; all others are the user's.
    agent_terminals: Vec<bhippi_terminal::TabId>,
    /// The project whose **+** menu is open, when it last closed, and the
    /// focus it takes (for Esc).
    new_menu: Option<String>,
    new_menu_closed_at: Option<std::time::Instant>,
    new_menu_focus: gpui::FocusHandle,
    /// The "/voice tap" hint over a terminal running Claude was closed.
    terminal_voice_hint_dismissed: bool,
    /// What is picked in Mission Control.
    mission: overview::MissionState,
    /// The built-in browser (the Browser pane).
    web: Option<Entity<crate::browser::BrowserView>>,
    /// The Mobile pane's view, made the first time the pane is shown.
    mobile: Option<Entity<mobile_pane::MobilePane>>,
    game: Option<Entity<game_pane::GamePane>>,
    /// The Video panel, one for each folder that was in front.
    video: video_pane::VideoPane,
    /// The panel with the window to itself (Ctrl+Space); see `filled`.
    filled: Option<PanelKey>,
    /// Takes the keys while a tool has the window and no chat is drawn.
    filled_focus: gpui::FocusHandle,
    /// What was typed and not sent in chats that left the screen.
    drafts: HashMap<String, (bhippi_ui::dictation::Draft, Vec<std::path::PathBuf>)>,
    /// Project whose removal is awaiting confirmation.
    confirm_remove: Option<String>,
    error: Option<SharedString>,
    error_timer: crate::notice::NoticeTimer,
    /// The sidebar's look: the labelled column or the bar (the title bar's
    /// button and Ctrl+B switch; remembered).
    sidebar_mode: sidebar_collapsed::SidebarMode,
    /// The sidebar on its way between the two: when it started and how open
    /// its labels were then.
    sidebar_anim: Option<(std::time::Instant, f32)>,
    /// The project picked in the sidebar (`None`: the focused chat's
    /// project, else the first one).
    panel_project: Option<String>,
    /// A project's tree lists its chats as one list instead of by state.
    panel_flat: bool,
    /// A project's tree shows only this group of chats.
    panel_filter: Option<tree::ChatGroup>,
    /// The open popover of the machine button or a tree's view button.
    ssh_program: usize,
    ssh_target: gpui::Entity<bhippi_ui::text_input::TextInput>,
    bottom_menu: Option<sidebar_collapsed::BottomMenu>,
    /// When a click outside last closed it (so that click on its button
    /// does not open it again).
    bottom_menu_closed_at: Option<std::time::Instant>,
    /// Each project's checked-out branch, once read (`None`: detached or
    /// not a repository).
    branches: HashMap<String, Option<String>>,
    /// What the title bar says about an update ("Update 0.2.0 ready"), set
    /// by the shell; the sidebar's version button shows it.
    update_note: Option<SharedString>,
    /// The sidebar's chat filter, while open.
    search: Option<Entity<TextInput>>,
    /// The chat whose "⋯" menu is open.
    chat_menu: Option<String>,
    /// Whether the chats were last told they are dense tiles (`dense.rs`).
    dense_synced: bool,
    /// The "Hand off…" dialog, while open.
    handoff: Option<handoff::HandoffDialog>,
    /// Views outside the panes that follow a chat (the Orchestrator bubble).
    attached: HashMap<String, Entity<ChatView>>,
    /// The Orchestrator's workspace folder.
    orchestrator_dir: PathBuf,
    /// The app's data folder (default home of worktrees).
    data_dir: PathBuf,
    /// Settings › Terminal, applied to the terminal tabs.
    terminal_prefs: bhippi_terminal::TerminalPrefs,
    /// The chat waiting for "Turn on Bypass permissions?" to be answered.
    confirm_bypass: Option<String>,
    /// Sidebar rows' hover backgrounds, fading in and out.
    hover_fx: bhippi_ui::hover::HoverFade,
    sidebar_view: Option<gpui::Entity<sidebar_collapsed::SidebarView>>,
    /// The "Remove worktree?" question, while open.
    remove_worktree: Option<worktree_ui::RemoveWorktree>,
    /// The open "Delete chat?" question.
    delete_chat: Option<delete_chat_ui::DeleteChatAsk>,
    /// The user's own worktrees per project ("Work in feature/x").
    user_worktrees: user_worktrees::UserWorktrees,
    /// Chat worktree folders deleted or moved outside Bhippi, and the question.
    missing: user_worktrees::MissingState,
    /// Archived chats, newest first (listed under their project's chats).
    archived: Vec<Chat>,
    /// Projects whose "Archived" list is open.
    archived_open: HashSet<String>,
    /// Chats whose last turn ended while the user was looking elsewhere
    /// (their dot is green until they are opened).
    unseen: HashSet<String>,
    /// Parents whose sub-chats are folded away (or folding), by chat id.
    folds: HashMap<String, bhippi_ui::graph::Fold>,
    /// Sub-chats that just appeared, so their branch draws itself in.
    born: HashMap<String, std::time::Instant>,
    /// Every chat id seen so far (`None` before the first load).
    known_chats: Option<HashSet<String>>,
    /// Each project's icon (the saved one or its default).
    avatars: HashMap<String, bhippi_ui::avatars::Avatar>,
    /// When the collapsed sidebar's Add project menu last closed by a click
    /// outside it (so that click on its button does not open it again).
    add_menu_closed_at: Option<std::time::Instant>,
    /// The nav column's project list (scrolled to a project when it is shown).
    nav_scroll: gpui::ScrollHandle,
    /// The rail's project tiles.
    rail_scroll: gpui::ScrollHandle,
    /// The project whose tree shows beside the bar (`bar.rs`).
    rail_tree: Option<String>,
    /// Where that project's tile is in the window, as last drawn.
    tree_tile: std::rc::Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>>,
    /// The tree a click outside just closed, and when.
    rail_tree_closed: Option<(String, std::time::Instant)>,
    /// The tree stays open as a column beside the bar.
    tree_pinned: bool,
    /// The tree's chats.
    tree_scroll: gpui::ScrollHandle,
    /// "Archived … · Undo", for a few seconds after an archive.
    archive_note: Option<archive_note::ArchiveNote>,
    /// The chat the Orchestrator is on right now (`named.rs`).
    named: Option<String>,
    /// The project whose ⋯ menu is open.
    project_menu: Option<String>,
    /// The icon picker, for this project.
    avatar_picker: Option<avatar_ui::AvatarPicker>,
    /// When a click outside last closed it.
    avatar_picker_closed_at: Option<std::time::Instant>,
    /// The "New sub-chat" dialog, while open.
    subchat: Option<subchat_ui::SubChatDialog>,
    /// The chats opened one after another (the top bar's back and forward).
    history: history::NavHistory,
    /// Back, forward or a layout preset is opening chats: not new visits.
    navigating: bool,
    /// The side view of files opened from chat file cards.
    file_views: file_view::FileViews,
    /// The full-screen image viewer, when open.
    image_overlay: image_overlay::ImageOverlay,
    /// Docked chat panes, the drop preview and the layout mode.
    dock: dock::DockState,
    /// Phone mode's server, fed every core update and hub notice.
    phone_taps: Vec<std::sync::mpsc::SyncSender<bhippi_phone::Tap>>,
}

impl EventEmitter<WorkspaceEvent> for Workspace {}

/// Where a chat's files live besides its worktree.
pub(crate) fn chat_file_places(
    store: &bhippi_core::SharedStore,
    checkpoints: Option<bhippi_core::checkpoints::Checkpoints>,
) -> ChatFilePlaces {
    let accounts = store
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .list_accounts(None)
        .unwrap_or_default();
    let mut agent_homes = bhippi_adapters::locate::default_homes();
    agent_homes.extend(accounts.into_iter().filter_map(|a| a.profile_dir));
    ChatFilePlaces {
        checkpoints,
        agent_homes,
        forget: Some(bhippi_adapters::delete_opencode_sessions),
        pasted: Some(bhippi_ui::chat_view::paste_dir()),
    }
}

impl Workspace {
    pub fn new(
        store: SharedStore,
        core: Core,
        updates: Receiver<CoreUpdate>,
        default_agent: String,
        data_dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let worktrees_root = crate::prefs::worktrees_root(&store, data_dir);
        core.set_worktrees_root(worktrees_root.clone());
        // Chats and projects made outside the UI (handoffs, the Orchestrator).
        let notices = core.notices();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(notice) = notices.recv().await {
                let handled =
                    this.update_in(cx, |this, window, cx| this.on_hub_notice(notice, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
        // Everything the agents do arrives here, already saved by the core.
        // Whatever queued up since the last wake-up is applied in one go, so
        // a burst of streamed text costs one update (and one frame), not one each.
        cx.spawn(async move |this, cx| {
            while let Ok(first) = updates.recv().await {
                let mut batch = vec![first];
                while batch.len() < MAX_UPDATE_BATCH
                    && let Ok(next) = updates.try_recv()
                {
                    batch.push(next);
                }
                if this.update(cx, |this, cx| this.on_core_updates(batch, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // What was installed last time is known at once (while its program
        // still exists); detection then confirms or corrects it.
        let mut agents = core.agents();
        let installs_saved = crate::prefs::get(&store, agents::INSTALLS_KEY);
        if let Some(saved) = &installs_saved {
            agents::restore_installs(&mut agents, saved);
        }
        let known_installed: HashSet<String> =
            agents.iter().filter(|a| a.install.is_some()).map(|a| a.id.clone()).collect();
        // Settings › Providers: program paths the user chose are tried first.
        crate::prefs::apply_agent_programs(&store, agents.iter().map(|a| a.id.as_str()));
        let diff_split = crate::prefs::get(&store, crate::prefs::DIFF_SPLIT_KEY);
        let diff_wrap = crate::prefs::get(&store, crate::prefs::DIFF_WRAP_KEY);
        // Long lines go on below unless somebody wants them whole.
        let (diff_split, diff_wrap) =
            (diff_split.as_deref() == Some("on"), diff_wrap.as_deref() != Some("off"));
        let hint_off = crate::prefs::get(&store, crate::prefs::TERMINAL_VOICE_HINT_KEY).as_deref()
            == Some("off");
        let detection = core.detect_agents();
        cx.spawn(async move |this, cx| {
            if let Ok(agents) = detection.recv().await {
                this.update(cx, |this, cx| this.on_agents_detected(agents, cx)).ok();
            }
        })
        .detach();

        cx.on_focus_lost(window, |this, window, cx| this.focus_lost(window, cx)).detach();
        if let Some(saved) = crate::prefs::get(&store, crate::local_models::SETTING) {
            crate::local_models::restore(&saved);
        }
        if let Some(saved) = crate::prefs::get(&store, crate::local_models::others::SETTING) {
            crate::local_models::others::restore(&saved);
        }
        Self::watch_local_models(cx);
        Self::watch_agents(cx);
        Self::watch_exports(cx);
        let mut this = Self {
            store,
            core,
            worktrees_root,
            cwds: HashMap::new(),
            previews: Default::default(),
            surface_work: Vec::new(),
            preparing: HashMap::new(),
            forking: HashSet::new(),
            default_agent,
            agent_chosen: false,
            agents,
            last_detect: std::time::Instant::now(),
            detect_misses: HashMap::new(),
            known_installed,
            stamps: HashMap::new(),
            rechecking: false,
            last_recheck: std::time::Instant::now(),
            watching: false,
            agents_detected: false,
            installs_saved,
            background_working: std::collections::HashSet::new(),
            passes_working: HashSet::new(),
            held_news: crate::notify::HeldNews::default(),
            open_chats_saved: None,
            extras: HashMap::new(),
            agent_menu_open: false,
            add_menu_open: false,
            app_menu_open: false,
            app_menu_closed_at: None,
            projects: Vec::new(),
            chats: Vec::new(),
            panes: Vec::new(),
            focused: 0,
            next_pane_uid: 0,
            activity: HashMap::new(),
            panels: panels::Panels::default(),
            changes: changes::ChangesState::viewed(diff_split, diff_wrap),
            browser: files::BrowserState::default(),
            session_closed: HashSet::new(),
            right_folds: right_cards::Folds::default(),
            usage: usage_pane::UsageState::default(),
            external_task_view: None,
            pull_requests: HashMap::new(),
            tasks: tasks_pane::TasksState::default(),
            diff_scroll: gpui::ScrollHandle::new(),
            diff_list_scroll: gpui::UniformListScrollHandle::new(),
            diff_focus: cx.focus_handle(),
            terminals: None,
            project_terminals: Vec::new(),
            agent_terminals: Vec::new(),
            new_menu: None,
            new_menu_closed_at: None,
            new_menu_focus: cx.focus_handle(),
            terminal_voice_hint_dismissed: hint_off,
            mission: Default::default(),
            web: None,
            mobile: None,
            game: None,
            video: Default::default(),
            filled: None,
            filled_focus: cx.focus_handle(),
            drafts: HashMap::new(),
            confirm_remove: None,
            error: None,
            error_timer: Default::default(),
            sidebar_mode: sidebar_collapsed::SidebarMode::Full,
            sidebar_anim: None,
            panel_project: None,
            panel_flat: false,
            panel_filter: None,
            ssh_program: 0,
            ssh_target: cx.new(|cx| {
                let mut field = bhippi_ui::text_input::TextInput::new(cx);
                field.set_placeholder("user@host:port or SSH alias", cx);
                field.set_max_lines(1, cx);
                field
            }),
            bottom_menu: None,
            bottom_menu_closed_at: None,
            branches: HashMap::new(),
            update_note: None,
            search: None,
            chat_menu: None,
            dense_synced: false,
            handoff: None,
            attached: HashMap::new(),
            orchestrator_dir: crate::browser::orchestrator_dir(data_dir),
            data_dir: data_dir.to_path_buf(),
            terminal_prefs: bhippi_terminal::TerminalPrefs::default(),
            confirm_bypass: None,
            hover_fx: bhippi_ui::hover::HoverFade::default(),
            sidebar_view: None,
            remove_worktree: None,
            delete_chat: None,
            user_worktrees: Default::default(),
            missing: Default::default(),
            archived: Vec::new(),
            archived_open: HashSet::new(),
            unseen: HashSet::new(),
            folds: HashMap::new(),
            born: HashMap::new(),
            known_chats: None,
            avatars: HashMap::new(),
            add_menu_closed_at: None,
            nav_scroll: gpui::ScrollHandle::new(),
            rail_scroll: gpui::ScrollHandle::new(),
            rail_tree: None,
            tree_tile: std::rc::Rc::default(),
            rail_tree_closed: None,
            tree_pinned: false,
            tree_scroll: gpui::ScrollHandle::new(),
            archive_note: None,
            named: None,
            project_menu: None,
            avatar_picker: None,
            avatar_picker_closed_at: None,
            subchat: None,
            history: history::NavHistory::default(),
            navigating: false,
            file_views: file_view::FileViews::default(),
            image_overlay: image_overlay::ImageOverlay::default(),
            dock: dock::DockState::default(),
            phone_taps: Vec::new(),
        };
        this.load_sidebar_prefs();
        this.load_bar_prefs();
        this.load_layout_mode();
        this.load_right_cards();
        this.load_film_prefs();
        if let Some(Some(saved)) = this.with_store(|store| store.get_setting(DEFAULT_AGENT_KEY))
            && this.agents.iter().any(|a| a.id == saved)
        {
            this.default_agent = saved;
            this.agent_chosen = true;
        }
        if let Some(Some(n)) = this.with_store(|store| store.get_setting(MAX_RUNNING_KEY))
            && let Ok(n) = n.parse::<usize>()
        {
            this.core.set_max_running(n);
        }
        this.reload(window, cx);
        this.auto_archive(window, cx);
        // Auto-archive also runs every few hours while the app stays open.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(6 * 3600)).await;
                if this.update_in(cx, |this, window, cx| this.auto_archive(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this.start_update_checks(cx);
        this.start_tidying_videos(cx);
        this.watch_accounts(cx);
        // A CLI may have been installed, moved or updated while Bhippi was in
        // the background: look again when its window comes back after a while.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.recheck_on_focus(cx);
            }
        })
        .detach();
        this
    }

    /// A handle for starting chats and handoffs off the UI thread.
    pub fn hub(&self) -> ChatHub {
        self.core.hub()
    }

    /// The Orchestrator's workspace folder (a hidden project).
    pub fn orchestrator_dir(&self) -> &Path {
        &self.orchestrator_dir
    }

    /// Lets a view outside the panes follow a chat's live updates.
    pub fn attach_view(&mut self, chat_id: &str, view: Entity<ChatView>) {
        self.attached.insert(chat_id.to_string(), view);
    }

    /// Hands every core update and hub notice to phone mode's server too.
    pub fn add_phone_tap(&mut self, tap: std::sync::mpsc::SyncSender<bhippi_phone::Tap>) {
        self.phone_taps.push(tap);
    }

    fn tap_phones(&mut self, tap: impl Fn() -> bhippi_phone::Tap) {
        use std::sync::mpsc::TrySendError;
        // A full queue drops the update (the phone refreshes on the next);
        // a stopped server's tap goes.
        self.phone_taps
            .retain(|t| !matches!(t.try_send(tap()), Err(TrySendError::Disconnected(_))));
    }

    fn on_hub_notice(&mut self, notice: HubNotice, window: &mut Window, cx: &mut Context<Self>) {
        // An agent's question changes nothing the phones show.
        if !matches!(notice, HubNotice::Ask(_)) && !self.phone_taps.is_empty() {
            self.tap_phones(|| bhippi_phone::Tap::Changed);
        }
        match notice {
            // A send found no CLI: look for the agents again (off the UI thread).
            HubNotice::AgentMissing(_) => self.redetect_agents(cx),
            HubNotice::ChatsChanged | HubNotice::ProjectsChanged => {
                self.reload(window, cx);
                cx.notify();
            }
            HubNotice::ShowProject(project_id) => {
                self.reload(window, cx);
                self.open_project(&project_id, window, cx);
                cx.emit(WorkspaceEvent::ShowProject(project_id));
            }
            HubNotice::QpChanged(chat_id) => self.show_qp(&chat_id, cx),
            HubNotice::Ask(call) => self.on_window_ask(call, window, cx),
            HubNotice::AppAction(action) => self.run_app_action(action, window, cx),
            HubNotice::Navigate(target) => {
                use bhippi_core::app_nav::NavTarget;
                self.reload(window, cx);
                match target {
                    NavTarget::Project(project_id) => {
                        self.open_project(&project_id, window, cx);
                        cx.emit(WorkspaceEvent::ShowProject(project_id));
                    }
                    NavTarget::Chat(chat_id) => {
                        let project = self.chats.iter().find(|c| c.id == chat_id);
                        let project_id = project.map(|c| c.project_id.clone()).unwrap_or_default();
                        self.open_chat(&chat_id, OpenMode::Replace, window, cx);
                        cx.emit(WorkspaceEvent::ShowProject(project_id));
                    }
                    NavTarget::MissionControl => {
                        self.set_overview(true, cx);
                        cx.emit(WorkspaceEvent::Navigate(NavTarget::MissionControl));
                    }
                    other => cx.emit(WorkspaceEvent::Navigate(other)),
                }
                cx.notify();
            }
        }
    }

    pub(crate) fn agent_name(&self, id: &str) -> String {
        self.agents
            .iter()
            .find(|a| a.id == id)
            .map_or_else(|| id.to_string(), |a| a.display_name.clone())
    }

    fn on_agents_detected(&mut self, agents: Vec<AgentInfo>, cx: &mut Context<Self>) {
        // The launch splash's line (nothing listens once it has gone).
        crate::splash::boot::agents(&agents);
        // A CLI found before and missing now is usually being updated (npm
        // replaces its files for a moment): it stays as it was while a few
        // more looks, seconds apart, confirm it is really gone.
        let (agents, look_again) = agents::keep_installed(
            &self.agents,
            agents,
            &mut self.detect_misses,
            &|path: &Path| path.is_file(),
        );
        self.agents = agents;
        self.agents_detected = true;
        // What is installed now, and when each program was written (an
        // update rewrites it: the next quick look then reads the version).
        self.stamps = self
            .agents
            .iter()
            .filter_map(|a| Some((a.id.clone(), agents::modified(&a.install.as_ref()?.path))))
            .collect();
        self.known_installed
            .extend(self.agents.iter().filter(|a| a.install.is_some()).map(|a| a.id.clone()));
        self.watch_unavailable(cx);
        // Remembered for the next launch, and written to the log when it
        // changes (so a wrong "not installed" can be traced).
        let installs = agents::installs_text(&self.agents);
        if self.installs_saved.as_deref() != Some(installs.as_str()) {
            let _ = crate::prefs::set(&self.store, agents::INSTALLS_KEY, &installs);
            crate::diagnostics::log(&agents::detection_summary(&self.agents));
            self.installs_saved = Some(installs);
        }
        if look_again {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(agents::MISSING_RECHECK).await;
                this.update(cx, |this, cx| this.redetect_agents(cx)).ok();
            })
            .detach();
        }
        self.refresh_agent_extras(cx);
        self.refresh_terminal_launchers(cx);
        // Until the user picks one, prefer a real installed agent over the demo agent.
        if !self.agent_chosen
            && let Some(real) =
                self.agents.iter().find(|a| a.install.is_some() && a.id != DEMO_AGENT)
        {
            self.default_agent = real.id.clone();
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// Shows one chat alone with the tool panels `tabs`, joined by `+`
    /// ("diff+terminal"), for screenshots and tests.
    pub fn show_alone_with_tab(
        &mut self,
        chat_id: &str,
        tabs: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_chat(chat_id, OpenMode::Replace, window, cx);
        while self.panes.len() > 1 {
            let other = usize::from(self.focused == 0);
            self.close_pane(other, window, cx);
        }
        for tab in self.panels.tools.clone() {
            self.shut_panel(tab, cx);
        }
        self.panels.auto_fit = true;
        for tab in tabs.split('+').filter_map(PaneTab::parse) {
            self.show_panel(tab, window, cx);
        }
    }

    /// Gives the Browser pane the browser view. An agent's site prompt or a
    /// download question brings the pane up so the user sees it.
    pub fn set_web(
        &mut self,
        web: Entity<crate::browser::BrowserView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(&web, window, |this, _, event, window, cx| match event {
            crate::browser::BrowserViewEvent::NeedsAttention => {
                if !this.is_panel_visible(PaneTab::Browser) {
                    this.show_panel(PaneTab::Browser, window, cx);
                }
            }
            // An agent is using the browser: the pane comes up so the user
            // watches it.
            crate::browser::BrowserViewEvent::AgentBrowsing => this.agent_browses(cx),
        })
        .detach();
        self.web = Some(web);
    }

    pub fn web(&self) -> Option<&Entity<crate::browser::BrowserView>> {
        self.web.as_ref()
    }

    /// Opens the agent drop-down in the sidebar.
    pub fn open_agent_menu(&mut self) {
        self.agent_menu_open = true;
    }

    /// The smoke run: the strip of agents, two of them not installed.
    pub fn demo_agent_strip(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_mode(SidebarMode::Full, cx);
        for agent in &mut self.agents {
            if matches!(agent.id.as_str(), "codex" | "opencode") {
                agent.install = None;
            }
        }
        self.agent_menu_open = true;
        cx.notify();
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

    /// Every known agent, in the order the app lists them.
    pub fn agents(&self) -> &[AgentInfo] {
        &self.agents
    }

    /// Models and update state for an agent, once known.
    pub fn agent_extras(&self, agent_id: &str) -> Option<&agents::AgentExtras> {
        self.extras.get(agent_id)
    }

    /// How many chat turns may run at once.
    /// The permission mode new chats start in (Auto unless the user chose another).
    pub fn default_mode(&self) -> PermissionMode {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_setting(DEFAULT_MODE_KEY)
            .ok()
            .flatten()
            .map_or(PermissionMode::Auto, |s| PermissionMode::parse(&s))
    }

    pub fn set_default_mode(&mut self, mode: PermissionMode) {
        self.with_store(|store| store.set_setting(DEFAULT_MODE_KEY, mode.as_str()));
    }

    pub fn max_running(&self) -> usize {
        self.core.max_running()
    }

    pub fn set_max_running(&mut self, n: usize) {
        self.core.set_max_running(n);
        self.with_store(|store| store.set_setting(MAX_RUNNING_KEY, &n.to_string()));
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    /// Shows a project: its most recently used chat, or a new chat if it has none.
    pub fn open_project(&mut self, project_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let latest = self
            .chats
            .iter()
            .filter(|c| c.project_id == project_id)
            .max_by_key(|c| c.updated_at)
            .map(|c| c.id.clone());
        match latest {
            Some(chat_id) => self.open_chat(&chat_id, OpenMode::Replace, window, cx),
            None => {
                self.create_chat(project_id, OpenMode::Replace, window, cx);
            }
        }
        cx.notify();
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|message| message.as_ref())
    }

    /// Closes the error toast.
    pub fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        if self.error.take().is_some() {
            cx.notify();
        }
    }

    /// The chat ids on screen, left to right, and which one is focused.
    pub fn open_chats(&self) -> (Vec<String>, Option<String>) {
        (self.panes.iter().map(|p| p.chat_id.clone()).collect(), self.focused_chat_id())
    }

    /// The live view of a chat that is on screen.
    pub fn chat_view(&self, chat_id: &str) -> Option<&Entity<ChatView>> {
        self.panes.iter().find(|p| p.chat_id == chat_id).map(|p| &p.view)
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

    /// Re-reads projects and chats, drops panes whose chat is gone, and makes
    /// sure something is on screen when there are chats.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(projects) = self.with_store(|store| store.list_projects()) {
            self.projects = projects;
        }
        if let Some(chats) = self.with_store(|store| store.list_chats()) {
            self.chats = chats;
        }
        self.apply_saved_order();
        self.note_new_chats(std::time::Instant::now());
        self.load_avatars();
        self.load_archived();
        self.refresh_panel_branch(cx);
        let was_focused = self.focused_chat_id();
        let chats = &self.chats;
        self.panes.retain(|pane| chats.iter().any(|c| c.id == pane.chat_id));
        self.focused = self.focused.min(self.panes.len().saturating_sub(1));
        if self.panes.is_empty() {
            // At launch: the chats that were on screen last time (also after
            // a crash or a forced stop), else the last one in the list.
            let (open, focused) = self.saved_open_chats();
            if open.is_empty() {
                if let Some(last) = self.chats.last().map(|c| c.id.clone()) {
                    self.open_chat(&last, OpenMode::Replace, window, cx);
                }
            } else {
                for (ix, chat_id) in open.iter().enumerate() {
                    let mode = if ix == 0 { OpenMode::Replace } else { OpenMode::Split };
                    self.open_chat(chat_id, mode, window, cx);
                }
                if let Some(ix) =
                    focused.and_then(|id| self.panes.iter().position(|p| p.chat_id == id))
                {
                    self.focused = ix;
                }
            }
            // The arrangement and sizes saved with the project (U15.5).
            self.restore_saved_layout();
        }
        // The focused pane's chat is gone: the panel shows what is focused now.
        if self.focused_chat_id() != was_focused {
            self.panel_follows_focus(cx);
            self.refresh_changes(cx);
        }
        self.refresh_pane_headers(cx);
    }

    pub(crate) fn focused_chat_id(&self) -> Option<String> {
        self.panes.get(self.focused).map(|p| p.chat_id.clone())
    }

    /// The chats that were on screen when the app last ran and still
    /// exist, and the focused one.
    fn saved_open_chats(&self) -> (Vec<String>, Option<String>) {
        let saved = crate::prefs::get(&self.store, OPEN_CHATS_KEY).unwrap_or_default();
        let (open, focused) = parse_open_chats(&saved);
        let exists = |id: &String| self.chats.iter().any(|c| &c.id == id);
        (open.into_iter().filter(exists).collect(), focused.filter(exists))
    }

    /// Remembers which chats are on screen (written only when it changes),
    /// so the next launch shows them again.
    fn remember_open_chats(&mut self) {
        if self.panes.is_empty() {
            return;
        }
        let (open, focused) = self.open_chats();
        let value = format_open_chats(&open, focused.as_deref());
        if self.open_chats_saved.as_deref() != Some(value.as_str()) {
            let _ = crate::prefs::set(&self.store, OPEN_CHATS_KEY, &value);
            self.open_chats_saved = Some(value);
        }
    }

    fn chat_and_project(&self, chat_id: &str) -> Option<(&Chat, &Project)> {
        let chat = self.chats.iter().find(|c| c.id == chat_id)?;
        let project = self.projects.iter().find(|p| p.id == chat.project_id)?;
        Some((chat, project))
    }

    /// A new live view for the chat, loaded with its saved history.
    fn new_pane(&mut self, chat_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Pane {
        // With their times: turns show how long they took, and time dividers.
        let (events, loaded_seq) = self.conversation_events(chat_id);
        let checkpoints = self.core.checkpoints().is_some();
        let view = cx.new(|cx| {
            let mut view = ChatView::new(window, cx);
            view.load_timed(events.into_iter().map(|(e, at)| (e, Some(at))).collect(), cx);
            view.set_code_checkpoints(checkpoints, cx);
            view
        });
        let id = chat_id.to_string();
        let (this, chat) = (cx.weak_entity(), id.clone());
        view.update(cx, |view, _| {
            view.set_videos(move |cx| this.upgrade()?.read(cx).beside(&chat, cx));
        });
        let subscription = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            this.on_chat_view_event(&id, event, window, cx);
        });
        let uid = self.next_pane_uid;
        self.next_pane_uid += 1;
        Pane { uid, chat_id: chat_id.to_string(), view, loaded_seq, _subscription: subscription }
    }

    /// Replaces the panes with these chats (up to [`AUTO_PANES`]), each loaded fresh
    /// from the store. The benchmark's way to lay out its chats.
    pub fn show_chats(&mut self, chat_ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        self.panes.clear();
        self.focused = 0;
        for id in chat_ids.iter().take(AUTO_PANES) {
            self.open_chat(id, OpenMode::Split, window, cx);
        }
        cx.notify();
    }

    /// How a chat the user clicked opens: beside the others in Multi-chat
    /// or with Ctrl, else in the focused pane.
    pub fn click_mode(&self, ctrl: bool) -> OpenMode {
        if ctrl || self.dock.multi { OpenMode::Split } else { OpenMode::Replace }
    }

    /// Follow a handoff, report or sender link, including archived chats.
    pub(crate) fn open_linked_chat(
        &mut self,
        chat_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A handoff or relay can arrive before the sidebar sees the new chat.
        if !self.chats.iter().any(|chat| chat.id == chat_id) {
            self.reload(window, cx);
        }
        if self.chats.iter().any(|chat| chat.id == chat_id) {
            self.open_chat(chat_id, OpenMode::Replace, window, cx);
        } else if self.archived.iter().any(|chat| chat.id == chat_id) {
            self.restore_chat(chat_id, true, window, cx);
        } else {
            self.error = Some("The linked chat is no longer available.".into());
            cx.notify();
        }
    }

    /// Shows a chat. If it is already on screen its pane is focused.
    pub fn open_chat(
        &mut self,
        chat_id: &str,
        mode: OpenMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.chats.iter().any(|c| c.id == chat_id) {
            return;
        }
        self.unseen.remove(chat_id);
        // A floating tree has done its job once a chat is picked from it.
        self.close_rail_tree(cx);
        if let Some(project) =
            self.chats.iter().find(|c| c.id == chat_id).map(|c| c.project_id.clone())
        {
            self.show_in_panel(&project, cx);
            if self.tree_pinned {
                self.rail_tree = Some(project);
            }
        }
        if let Some(ix) = self.panes.iter().position(|p| p.chat_id == chat_id) {
            self.focus_pane(ix, window, cx);
            self.keep_filled(cx);
            return;
        }
        let mut pane = self.new_pane(chat_id, window, cx);
        if self.panes.is_empty() {
            self.panes.push(pane);
            self.focused = 0;
        } else if mode == OpenMode::Split {
            self.panes.insert(self.focused + 1, pane);
            self.focused += 1;
        } else {
            // The new chat takes the replaced one's panel (no re-layout).
            pane.uid = self.panes[self.focused].uid;
            let old = std::mem::replace(&mut self.panes[self.focused], pane);
            self.keep_draft(old, cx);
        }
        if let Some((draft, files)) = self.drafts.remove(chat_id) {
            self.panes[self.focused].view.update(cx, |view, cx| {
                view.set_draft(draft, cx);
                view.add_attachments(files, cx);
            });
        }
        self.refresh_pane_headers(cx);
        self.focus_pane(self.focused, window, cx);
        self.keep_filled(cx);
    }

    fn focus_pane(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.panes.len() {
            return;
        }
        let changed = self.focused != ix;
        self.focused = ix;
        self.panels.focus = None;
        // When the panels scroll (more than fit), the focused one is
        // brought into view.
        self.panels.reveal = Some(panels::PanelKey::Chat(self.panes[ix].uid));
        self.note_visit();
        self.panel_follows_focus(cx);
        self.open_wanted(cx);
        // With several chats on screen a focus change never re-lays out
        // the window (another project's saved panels load only when its
        // chat is the one on screen).
        if self.panes.len() <= 1 {
            self.sync_project_panels(window, cx);
        }
        if changed {
            self.refresh_pane_headers(cx);
        }
        self.refresh_changes(cx);
        // The user's own worktrees of this project, and whether the chat's
        // worktree folder is still there (asked once when it is not).
        let chat_id = self.panes[ix].chat_id.clone();
        if let Some(project_id) =
            self.chats.iter().find(|c| c.id == chat_id).map(|c| c.project_id.clone())
        {
            self.refresh_user_worktrees(&project_id, cx);
        }
        self.check_missing_worktree(&chat_id, cx);
        let view = self.panes[ix].view.clone();
        view.update(cx, |view, cx| view.focus_input(window, cx));
        cx.notify();
    }

    /// What was typed and attached in a pane that goes waits for its chat to
    /// come back.
    fn keep_draft(&mut self, pane: Pane, cx: &gpui::App) {
        let view = pane.view.read(cx);
        let (draft, files) = (view.draft(cx), view.attachments().to_vec());
        if !draft.text.trim().is_empty() || !files.is_empty() {
            self.drafts.insert(pane.chat_id, (draft, files));
        }
    }

    pub fn close_pane(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The last pane stays: an empty chat area has nothing to offer.
        if self.panes.len() <= 1 || ix >= self.panes.len() {
            return;
        }
        let closed = self.panes.remove(ix);
        self.keep_draft(closed, cx);
        if self.focused >= ix && self.focused > 0 {
            self.focused -= 1;
        }
        self.refresh_pane_headers(cx);
        self.focus_pane(self.focused, window, cx);
    }

    /// Names, branch chips, close buttons, the focus highlight and the
    /// window-frame corners for every pane.
    fn refresh_pane_headers(&mut self, cx: &mut Context<Self>) {
        let split = self.panes.len() > 1;
        let (layout, _) = self.target_layout();
        for (ix, pane) in self.panes.iter().enumerate() {
            let folder = self.chat_folder(&pane.chat_id);
            // Which of the working surface's rounded corners the pane touches.
            let key = PanelKey::Chat(pane.uid);
            let rect = layout.iter().find(|(k, _)| *k == key).map(|(_, r)| *r);
            let [tl, tr, br, bl] = rect.map_or([false; 4], |r| self.surface_corners(r));
            // The floating Orchestrator button sits in the surface's
            // bottom-right corner: in the right column when it shows, else
            // over this pane, whose composer then keeps clear of it.
            let under_float = br && rect.is_some_and(|r| r.corners()[2]);
            let tiles = self.tiles_shown();
            let r = |on: bool| {
                px(if tiles {
                    panels::TILE_RADIUS - 1.
                } else if on {
                    surface_inner_radius()
                } else {
                    0.
                })
            };
            pane.view.update(cx, |view, cx| {
                // The chat's name, project and agent sit in its own header
                // (the top bar holds only icons).
                view.set_header_visible(true, cx);
                view.set_float_gap(under_float, cx);
                view.set_folder(folder.clone(), cx);
                view.set_top_corners(r(tl), r(tr), cx);
                view.set_bottom_corners(r(bl), r(br), cx);
            });
            let Some((chat, project)) = self.chat_and_project(&pane.chat_id) else { continue };
            let name = chat.display_name().to_string();
            let project_name = project.name.clone();
            let mut agent = self.agent_name(&chat.agent_id);
            // Name the account too once there is more than one to tell apart.
            if self.core.accounts(&chat.agent_id).len() > 1
                && let Some(account) = self
                    .core
                    .running_account(&chat.id)
                    .or_else(|| self.core.chat_account(&chat.id).map(|s| s.account))
            {
                agent = format!("{agent} · {}", account.shown_name());
            }
            let branch = chat.branch.clone().map(SharedString::from);
            let focused = split && ix == self.focused;
            let drag = bhippi_ui::dock_drag::ChatDrag::new(chat.id.clone(), name.clone(), true);
            pane.view.update(cx, |view, cx| {
                view.set_header_drag(Some(drag), cx);
                view.set_header(name, project_name, agent, cx);
                view.set_branch(branch, cx);
                view.set_pane_chrome(split, focused, cx);
            });
        }
        self.push_composer_state(cx);
    }

    /// Gives every pane's composer the providers it can offer and the chat's
    /// current choice. Called whenever either changes.
    pub(crate) fn push_composer_state(&mut self, cx: &mut Context<Self>) {
        let providers = self.provider_options();
        // Agents that can take another account: the picker offers "Account".
        use bhippi_protocol::AccountKind;
        use bhippi_ui::chat_view::picker_new_account::AccountAdd;
        let adders: Vec<(SharedString, AccountAdd)> = self
            .agents
            .iter()
            .filter(|a| a.install.is_some())
            .filter_map(|a| {
                // A separate sign-in where the CLI has one, else an API key.
                let support = bhippi_core::accounts::account_support(&a.id);
                let how = if support.supports(AccountKind::Profile) {
                    AccountAdd::SignIn
                } else if support.supports(AccountKind::ApiKey) {
                    AccountAdd::ApiKey
                } else {
                    return None;
                };
                Some((SharedString::from(a.id.clone()), how))
            })
            .collect();
        // Agents switched off in Settings › Providers are not offered, except
        // to a chat that already uses one.
        let off = crate::prefs::providers_off(&self.store);
        let favorites = crate::prefs::favorite_models(&self.store);

        for pane in &self.panes {
            let Some(chat) = self.chats.iter().find(|c| c.id == pane.chat_id) else { continue };
            let mut providers = providers.clone();
            providers.retain(|p| {
                p.id.as_ref() == chat.agent_id || !off.iter().any(|id| id == p.id.as_ref())
            });
            let choice = ComposerChoice {
                agent_id: chat.agent_id.clone().into(),
                model: chat.model.clone(),
                effort: chat.effort.clone(),
                mode: chat.mode,
                account: self.choice_account(&chat.id, &chat.agent_id),
            };
            let can_steer = self.core.can_steer(&chat.agent_id);
            let commands = self.core.agent_commands(&chat.agent_id);
            let qp = self.hub().qp(&chat.id);
            pane.view.update(cx, |view, cx| {
                view.set_qp(qp, cx);
                view.set_can_steer(can_steer, cx);
                view.set_agent_commands(commands, cx);
                // A chat that has started stays with its agent; models can still change.
                let started = !view.transcript().is_empty();
                view.set_providers(providers, cx);
                view.set_account_adders(adders.clone(), cx);
                view.set_choice(choice, cx);
                view.set_chat_started(started, cx);
                view.set_favorite_models(favorites.clone(), cx);
            });
        }
        self.push_limits(cx);
    }

    /// The plan limits of the account a chat runs on: its own account, else
    /// the agent's own sign-in. What its ring, popover and header show.
    fn chat_limits(&mut self, chat_id: &str, agent_id: &str) -> bhippi_ui::ChatLimits {
        let supported = bhippi_protocol::reports_usage_limits(agent_id);
        // The account the chat is on. While a turn runs, the one it last ran
        // on; between turns, if that one is used up or signed out (an
        // automatic switch is coming), the one the next turn will run on;
        // before its first turn, likewise the next one.
        let running = self.chats.iter().find(|c| c.id == chat_id).is_some_and(|c| {
            matches!(
                c.status,
                bhippi_protocol::ChatStatus::Running
                    | bhippi_protocol::ChatStatus::Queued
                    | bhippi_protocol::ChatStatus::Waiting
            )
        });
        let stored = self.core.chat_account(chat_id).filter(|s| s.account.agent_id == agent_id);
        let account =
            self.core.running_account(chat_id).filter(|a| a.agent_id == agent_id).or_else(|| {
                match stored {
                    Some(s) if running || s.state == bhippi_core::AccountState::Ready => {
                        Some(s.account)
                    }
                    Some(s) => self.core.next_account(chat_id, agent_id).or(Some(s.account)),
                    None => self.core.next_account(chat_id, agent_id),
                }
            });
        let snapshot = if supported {
            let own_sign_in = account
                .as_ref()
                .map(|a| (a.id.as_str(), a.kind == bhippi_protocol::AccountKind::Default));
            let keys = bhippi_protocol::limits_keys(agent_id, own_sign_in);
            // That account's reading only (the newest of its keys): a chat
            // moved to an account without one shows none.
            self.with_store(move |s| {
                let mut newest: Option<bhippi_protocol::LimitsSnapshot> = None;
                for key in &keys {
                    if let Some(found) = s.usage_limits(key)?
                        && newest.as_ref().is_none_or(|n| found.updated_at_ms > n.updated_at_ms)
                    {
                        newest = Some(found);
                    }
                }
                Ok(newest)
            })
            .flatten()
        } else {
            None
        };
        // The composer names the account when there is more than one to be on.
        let account = (self.core.accounts(agent_id).len() > 1)
            .then_some(account)
            .flatten()
            .map(|account| account.shown_name().into());
        let local = self.local_facts_of(chat_id);
        bhippi_ui::ChatLimits { supported, snapshot, account, local }
    }

    /// What is known about a chat's open model.
    pub(crate) fn local_facts_of(
        &self,
        chat_id: &str,
    ) -> Option<bhippi_ui::limits::LocalModelState> {
        self.local_model_of(chat_id)
            .map(crate::local_models::server::facts)
            .or_else(|| crate::local_models::others::facts(&self.other_model_of(chat_id)?))
    }

    /// The model on this PC a chat uses, when it uses one.
    fn local_model_of(&self, chat_id: &str) -> Option<&'static crate::local_models::LocalModel> {
        let chat = self.chats.iter().find(|c| c.id == chat_id)?;
        (chat.agent_id == crate::local_models::AGENT)
            .then(|| match &chat.model {
                Some(choice) => crate::local_models::chosen(choice),
                None => crate::local_models::chosen(&crate::local_models::default_choice()),
            })
            .flatten()
    }

    /// The choice of a chat whose model another program runs.
    fn other_model_of(&self, chat_id: &str) -> Option<String> {
        let chat = self.chats.iter().find(|c| c.id == chat_id)?;
        (chat.agent_id == crate::local_models::AGENT)
            .then(|| chat.model.clone().unwrap_or_else(crate::local_models::default_choice))
    }

    /// The models on this PC that open or working chats use.
    pub(crate) fn local_models_used(&self) -> Vec<&'static str> {
        use bhippi_protocol::ChatStatus::{Queued, Running, Waiting};
        self.chats
            .iter()
            .filter(|c| {
                matches!(c.status, Running | Queued | Waiting)
                    || self.panes.iter().any(|p| p.chat_id == c.id)
            })
            .filter_map(|c| self.local_model_of(&c.id))
            .map(|m| m.id)
            .collect()
    }

    /// A chat went from one model to another: the picked one is loaded at
    /// once, and the one it left is ejected unless another chat uses it.
    fn local_model_picked(
        &mut self,
        chat_id: &str,
        before: Option<&'static crate::local_models::LocalModel>,
    ) {
        use crate::local_models::server;
        let now = self.local_model_of(chat_id);
        let used = self.local_models_used();
        let left = before.filter(|m| !used.contains(&m.id));
        if left.is_none() && now.is_none() {
            return;
        }
        std::thread::spawn(move || {
            if let Some(model) = left {
                server::eject(model);
            }
            if let Some(model) = now {
                // A failure is shown in the chat (`LocalPhase::Failed`).
                let _ = server::load(model);
            }
        });
    }

    /// Shows what the models on this PC do, as it happens.
    fn watch_local_models(cx: &mut Context<Self>) {
        let changes = crate::local_models::server::changes();
        std::thread::spawn(|| {
            crate::local_models::models().into_iter().for_each(crate::local_models::server::look);
            crate::local_models::others::look_at_all();
        });
        cx.spawn(async move |this, cx| {
            let mut listed = 0;
            let mut here = Vec::new();
            while changes.recv().await.is_ok() {
                let version = crate::local_models::others::version();
                let relist = std::mem::replace(&mut listed, version) != version;
                let now_here = crate::local_models::offered();
                let moved = here != now_here;
                here = now_here;
                let shown = this.update(cx, |this, cx| {
                    this.push_limits(cx);
                    // Downloaded or deleted: the pickers follow.
                    if moved {
                        this.open_models_changed();
                        this.push_composer_state(cx);
                    }
                    // Another program offers other models now.
                    if relist {
                        this.refresh_agent_models(crate::local_models::AGENT, cx);
                    }
                    // Settings › Providers lists them too.
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Tells the open models' server whether a chat works with one, so the
    /// model is not loaded anew while the chat's tools run.
    fn note_local_work(&self) {
        let works = self.chats.iter().any(|c| {
            c.status == bhippi_protocol::ChatStatus::Running && self.local_model_of(&c.id).is_some()
        });
        crate::local_models::server::AT_WORK.store(works, std::sync::atomic::Ordering::Relaxed);
    }

    /// Gives every open chat view its account's latest plan limits.
    pub(super) fn push_limits(&mut self, cx: &mut Context<Self>) {
        let open: Vec<(Entity<ChatView>, String, String)> = self
            .panes
            .iter()
            .filter_map(|pane| {
                let chat = self.chats.iter().find(|c| c.id == pane.chat_id)?;
                Some((pane.view.clone(), chat.id.clone(), chat.agent_id.clone()))
            })
            .collect();
        crate::local_models::server::used(&self.local_models_used());
        self.note_local_work();
        let others = open.iter().filter_map(|(_, id, _)| self.other_model_of(id)).collect();
        crate::local_models::others::wait_for(others);
        for (view, chat_id, agent_id) in open {
            let limits = self.chat_limits(&chat_id, &agent_id);
            view.update(cx, |view, cx| view.set_limits(limits, cx));
        }
    }

    /// The providers a composer's model picker offers, with their status and models.
    pub fn provider_options(&self) -> Vec<ProviderOption> {
        let mut tiles = self.provider_tiles();
        for tile in &mut tiles {
            tile.usage = self.tile_usage(tile);
        }
        tiles
    }

    /// A tile's own plan-limits reading: its account's (the newest under
    /// its keys), never another account's.
    fn tile_usage(&self, tile: &ProviderOption) -> Option<bhippi_ui::TileUsage> {
        if !bhippi_protocol::reports_usage_limits(&tile.id) || !tile.status.is_ready() {
            return None;
        }
        let accounts = self.core.accounts(&tile.id);
        // A tile without an account of its own stands for the agent's only one.
        let account = match &tile.account {
            Some(own) => accounts.iter().find(|a| a.account.id == own.id.as_ref()),
            None => accounts.first(),
        }
        .map(|a| (a.account.id.as_str(), a.account.kind == bhippi_protocol::AccountKind::Default));
        let keys = bhippi_protocol::limits_keys(&tile.id, account);
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        keys.iter()
            .filter_map(|key| store.usage_limits(key).ok().flatten())
            .max_by_key(|found| found.updated_at_ms)
            .map(bhippi_ui::TileUsage)
    }

    fn provider_tiles(&self) -> Vec<ProviderOption> {
        self.agents
            .iter()
            .filter(|a| a.id != DEMO_AGENT || a.install.is_some())
            .flat_map(|agent| {
                let extras = self.extras.get(&agent.id);
                let status = match &agent.install {
                    // Not looked for yet: nothing says it is missing.
                    None if !self.agents_detected => ProviderStatus::Ready,
                    None => ProviderStatus::NotInstalled {
                        install_page: bhippi_services::cli_source(&agent.id)
                            .map(|s| s.install_page)
                            .unwrap_or_default()
                            .into(),
                    },
                    Some(install) if install.logged_in == Some(false) => ProviderStatus::SignedOut,
                    Some(_) => match extras.and_then(|e| e.models.as_ref()) {
                        Some(Err(message)) if agents::is_sign_in_error(message) => {
                            ProviderStatus::SignedOut
                        }
                        // Installed, but its handshake or model list failed:
                        // dimmed in the picker, with the reason.
                        Some(Err(message)) => ProviderStatus::Error(message.clone().into()),
                        _ => ProviderStatus::Ready,
                    },
                };
                let update = extras.and_then(|e| {
                    if e.updating {
                        Some("updating…".into())
                    } else {
                        e.update_available().map(|v| SharedString::from(v.to_string()))
                    }
                });
                let models = match extras.and_then(|e| e.models.as_ref()) {
                    // Known without asking OpenCode, also while it is asked.
                    None | Some(Ok(_)) if agent.id == crate::local_models::AGENT => {
                        crate::local_models::offered()
                    }
                    Some(Ok(models)) => models.clone(),
                    _ => Vec::new(),
                };
                let base = ProviderOption {
                    usage: None,
                    id: agent.id.clone().into(),
                    name: agent.display_name.clone().into(),
                    status,
                    update,
                    models,
                    account: None,
                };
                self.account_tiles(base)
            })
            .collect()
    }

    /// One tile per usable account when an agent has several (two Claude
    /// sign-ins show two Claude tiles, badged 1 and 2); else the agent's tile.
    fn account_tiles(&self, base: ProviderOption) -> Vec<ProviderOption> {
        let accounts: Vec<_> = self
            .core
            .accounts(&base.id)
            .into_iter()
            .filter(|a| a.state != bhippi_core::AccountState::Disabled)
            .collect();
        if accounts.len() < 2 || !base.status.is_ready() {
            return vec![base];
        }
        accounts
            .into_iter()
            .enumerate()
            .map(|(ix, status)| {
                let mut tile = base.clone();
                if status.state == bhippi_core::AccountState::NeedsLogin {
                    tile.status = ProviderStatus::SignedOut;
                }
                tile.account = Some(bhippi_ui::ProviderAccount {
                    id: status.account.id.clone().into(),
                    label: status.account.shown_name().into(),
                    badge: (ix + 1).to_string().into(),
                });
                tile
            })
            .collect()
    }

    /// The account a chat is on, when its agent shows several account tiles.
    pub(crate) fn choice_account(&self, chat_id: &str, agent_id: &str) -> Option<SharedString> {
        (self.core.accounts(agent_id).len() > 1)
            .then(|| self.core.chat_account(chat_id))
            .flatten()
            .map(|status| status.account.id.into())
    }

    /// Pins a chat to the account tile the user picked; the next turn runs
    /// there (with a summary when the session cannot carry over).
    pub(crate) fn pin_account(&mut self, chat_id: &str, account: Option<&str>) {
        if let Some(account) = account
            && let Err(err) = self.core.set_chat_account(chat_id, Some(account))
        {
            self.error = Some(format!("Could not switch account: {err}").into());
        }
    }

    /// Saves a chat's agent, model, effort or mode; the next message uses them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn choose(
        &mut self,
        chat_id: &str,
        agent_id: Option<&str>,
        model: Option<Option<String>>,
        effort: Option<Option<String>>,
        mode: Option<PermissionMode>,
        account: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.iter().find(|c| c.id == chat_id).cloned() else { return };
        let agent = agent_id.unwrap_or(&chat.agent_id).to_string();
        let mut model = model.unwrap_or(chat.model.clone());
        // An open model is always named: which one comes first changes with
        // every download.
        if agent == crate::local_models::AGENT {
            model = crate::local_models::keep_or_first(model);
        }
        // Picking the CLI's own default means "no explicit model".
        else if let Some(Ok(models)) = self.extras.get(&agent).and_then(|e| e.models.as_ref())
            && models.iter().any(|m| m.is_default && Some(&m.id) == model.as_ref())
        {
            model = None;
        }
        let effort = effort.unwrap_or(chat.effort.clone());
        let mode = mode.unwrap_or(chat.mode);
        // Another agent cannot resume this one's session (or account): the
        // next message starts fresh there, with a summary of the conversation.
        let agent_changed = agent != chat.agent_id;
        let local_before = self.local_model_of(chat_id);
        let picked_model = agent_changed || model != chat.model;
        let saved = self.with_store(|store| {
            store.set_chat_settings(chat_id, &agent, model.as_deref(), effort.as_deref(), mode)?;
            if agent_changed {
                store.set_native_session_id(chat_id, None)?;
                store.set_chat_account(chat_id, None)?;
            }
            Ok(())
        });
        if saved.is_some()
            && let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id)
        {
            chat.agent_id = agent;
            chat.model = model;
            chat.effort = effort;
            chat.mode = mode;
        }
        if saved.is_some() && (picked_model || agent_id.is_some()) {
            self.local_model_picked(chat_id, local_before);
        }
        // The picked account first: the move below looks for one to run on.
        if saved.is_some() {
            self.pin_account(chat_id, account);
        }
        // The core moves the chat over now: the old agent's CLI stops and a
        // new agent's starts in the background, so the next message is quick.
        // Another change reaches a chat the core already runs at once too.
        if saved.is_some()
            && (agent_changed || self.core.is_open(chat_id))
            && !self.is_preparing(chat_id)
            && let Some(target) = self.chat_target(chat_id)
        {
            self.core.retarget(target);
        }
        self.refresh_pane_headers(cx);
    }

    pub fn add_project(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Project> {
        let project = self.with_store(|store| store.add_project(path));
        self.reload(window, cx);
        project
    }

    /// Creates a chat with the default agent and shows it.
    pub fn create_chat(
        &mut self,
        project_id: &str,
        mode: OpenMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Chat> {
        self.create_chat_placed(project_id, mode, true, window, cx)
    }

    /// [`Self::create_chat`]; `isolate: false` skips the chat's own worktree
    /// (it is about to work in one of the user's).
    fn create_chat_placed(
        &mut self,
        project_id: &str,
        mode: OpenMode,
        isolate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Chat> {
        // A default agent switched off for chats (Settings › Providers) is
        // passed over for the first agent that is on.
        let agent = {
            let off = crate::prefs::providers_off(&self.store);
            if off.contains(&self.default_agent) {
                let ids: Vec<String> = self
                    .agents
                    .iter()
                    .filter(|a| a.install.is_some())
                    .map(|a| a.id.clone())
                    .collect();
                bhippi_core::providers::pick_agent(&self.default_agent, &[], &ids, &off)
            } else {
                self.default_agent.clone()
            }
        };
        let permission = self.default_mode();
        // Settings › Models & Keys: the agent's default model and effort.
        let (mut model, effort) = crate::prefs::agent_defaults(&self.store, &agent);
        if agent == crate::local_models::AGENT {
            model = crate::local_models::keep_or_first(model);
        }
        let chat = self.with_store(|store| {
            let mut chat = store.create_chat(project_id, &agent)?;
            store.set_chat_settings(
                &chat.id,
                &agent,
                model.as_deref(),
                effort.as_deref(),
                permission,
            )?;
            chat.mode = permission;
            chat.model = model.clone();
            chat.effort = effort.clone();
            Ok(chat)
        });
        self.reload(window, cx);
        if let Some(chat) = &chat {
            if isolate {
                self.isolate_if_shared(chat, cx);
            }
            self.open_chat(&chat.id, mode, window, cx);
        }
        chat
    }

    /// A second chat in the same git project gets its own worktree, so two
    /// agents never edit the same files. Git runs off the UI thread; messages
    /// sent meanwhile wait for it.
    fn isolate_if_shared(&mut self, chat: &Chat, cx: &mut Context<Self>) {
        let Some(project) = self.projects.iter().find(|p| p.id == chat.project_id).cloned() else {
            return;
        };
        let others =
            self.chats.iter().filter(|c| c.project_id == project.id && c.id != chat.id).count();
        let mode = crate::prefs::workspace_mode(&self.store);
        if !crate::prefs::should_isolate(mode, others, true) {
            return;
        }
        self.preparing.insert(chat.id.clone(), Vec::new());
        let (store, root, chat) = (self.store.clone(), self.worktrees_root.clone(), chat.clone());
        let chat_id = chat.id.clone();
        let task = cx.background_spawn(async move {
            // Not a git project: the chat works in the folder itself.
            bhippi_git::is_repo(std::path::Path::new(&project.path))
                .then(|| prepare_worktree(&store, &chat, &project, &root))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.on_worktree_ready(&chat_id, result, cx)).ok();
        })
        .detach();
    }

    fn on_worktree_ready(
        &mut self,
        chat_id: &str,
        result: Option<Result<ChatWorktree, WorktreeError>>,
        cx: &mut Context<Self>,
    ) {
        match result {
            None => {}
            Some(Ok(worktree)) => {
                self.cwds.insert(chat_id.to_string(), worktree.cwd);
                if let Some(chats) = self.with_store(|store| store.list_chats()) {
                    self.chats = chats;
                }
                self.refresh_pane_headers(cx);
            }
            Some(Err(err)) => {
                // The chat still works, in the shared project folder.
                self.error = Some(
                    format!("This chat shares the project folder (no separate worktree): {err}")
                        .into(),
                );
            }
        }
        // The first message named one of the user's worktrees meanwhile.
        if self.attach_pending_after_prepare(chat_id, cx) {
            cx.notify();
            return;
        }
        for (text, files) in self.preparing.remove(chat_id).unwrap_or_default() {
            self.send_message_with_files(chat_id, text, files);
        }
        cx.notify();
    }

    /// True while a chat's worktree is still being created.
    pub fn is_preparing(&self, chat_id: &str) -> bool {
        self.preparing.contains_key(chat_id)
    }

    /// The Orchestrator's `app_action` (deleting was already approved by
    /// the user on a Yes/No card).
    fn run_app_action(
        &mut self,
        action: bhippi_core::app_actions::AppAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use bhippi_core::app_actions::AppAction as A;
        self.reload(window, cx);
        match action {
            A::NewChat(project_id) => {
                self.open_project(&project_id, window, cx);
                self.create_chat(&project_id, self.click_mode(false), window, cx);
                cx.emit(WorkspaceEvent::ShowProject(project_id));
            }
            A::ArchiveChat(id) => self.archive_chat(&id, window, cx),
            A::RestoreChat(id) => {
                self.restore_chat(&id, false, window, cx);
            }
            A::DeleteChats(ids) => {
                // One at a time. Work never committed in a chat's folder is
                // not thrown away: the usual dialog opens for that chat so
                // the user can choose.
                for id in ids {
                    let work = self.delete_chat_forever(&id, false, window, cx);
                    cx.spawn(async move |this, cx| {
                        if work.await.is_err() {
                            let _ = this.update(cx, |this, cx| this.open_delete_chat(&id, cx));
                        }
                    })
                    .detach();
                }
            }
            A::ChatSettings { chat, agent, model, effort, mode } => {
                let (model, effort) = (model.map(Some), effort.map(Some));
                self.choose(&chat, agent.as_deref(), model, effort, mode, None, cx);
            }
            A::RemoveProject(id) => self.remove_project(&id, window, cx),
            A::DeleteProject(id) => self.delete_project_forever(&id, window, cx),
            A::SettingChanged(key) => cx.emit(WorkspaceEvent::SettingChanged(key)),
            A::TogglePane(name) => {
                if let Some(tab) = PaneTab::from_action_name(name) {
                    self.toggle_panel(tab, window, cx);
                }
            }
            A::ToggleSidebar => self.toggle_sidebar(cx),
            A::ResetLayout => self.reset_layout(window, cx),
            A::OpenBrowser(Some(url)) => self.open_in_browser(&url, window, cx),
            A::OpenBrowser(None) => self.show_panel(PaneTab::Browser, window, cx),
            A::SwitchTheme => cx.emit(WorkspaceEvent::SwitchTheme),
        }
        cx.notify();
    }

    pub fn archive_chat(&mut self, chat_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.note_archived(chat_id, cx);
        self.core.close_chat(chat_id);
        self.with_store(|store| store.archive_chat(chat_id));
        self.activity.remove(chat_id);
        self.reload(window, cx);
    }

    /// Opens the Usage panel, on this provider's tab when given ("See all"
    /// in a usage popover, here or in the Orchestrator bubble).
    pub fn open_usage(
        &mut self,
        agent_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.usage.tab = agent_id;
        self.show_panel(PaneTab::Usage, window, cx);
    }

    /// Brings an archived chat back into its project's list. With `open`, it
    /// is also shown. False when it could not be restored.
    pub fn restore_chat(
        &mut self,
        chat_id: &str,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.with_store(|store| store.unarchive_chat(chat_id)).is_none() {
            return false;
        }
        self.reload(window, cx);
        if open {
            self.open_chat(chat_id, OpenMode::Replace, window, cx);
        }
        cx.notify();
        true
    }

    /// What deleting this chat would do to its folder, for the question
    /// asked first (git runs in the background).
    pub fn look_at_chat_folder(&self, chat_id: &str, cx: &Context<Self>) -> gpui::Task<ChatFolder> {
        let (store, id) = (self.store.clone(), chat_id.to_string());
        cx.background_spawn(async move {
            chat_project(&store, &id)
                .map_or(ChatFolder::None, |project| chat_folder(&store, &id, &project))
        })
    }

    /// Deletes a chat and its history for good, with what it left on disk
    /// (its own worktree folder, checkpoints, agent session files, pasted
    /// images), in the background. `discard`: work in its folder that was
    /// never committed goes too; else the chat is kept when there is some.
    pub fn delete_chat_forever(
        &mut self,
        chat_id: &str,
        discard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<DeletedChat, DeleteChatError>> {
        self.core.close_chat(chat_id);
        let (store, id) = (self.store.clone(), chat_id.to_string());
        let checkpoints = self.core.checkpoints();
        let work = cx.background_spawn(async move {
            let project = chat_project(&store, &id)
                .ok_or_else(|| DeleteChatError::Folder("its project is not known".into()))?;
            let places = chat_file_places(&store, checkpoints);
            delete_chat_and_files(&store, &places, &id, &project, discard)
        });
        let id = chat_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            if result.is_ok() {
                this.update_in(cx, |this, window, cx| {
                    this.activity.remove(&id);
                    this.cwds.remove(&id);
                    this.reload(window, cx);
                    cx.notify();
                })
                .ok();
            }
            result
        })
    }

    /// Deletes a project and every chat in it (archived ones too) for good,
    /// with what the chats left on disk; the project's own folder stays.
    /// A chat with work never committed in its folder is kept, and so is the
    /// project then, with a message saying so.
    pub fn delete_project_forever(
        &mut self,
        project_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chats: Vec<String> = self
            .with_store(|store| {
                let mut chats = store.chats_in_project(project_id)?;
                let archived = store.archived_chats()?;
                chats.extend(archived.into_iter().filter(|c| c.project_id == project_id));
                Ok::<_, bhippi_store::StoreError>(chats)
            })
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.id)
            .collect();
        let work: Vec<_> =
            chats.iter().map(|id| self.delete_chat_forever(id, false, window, cx)).collect();
        let project = project_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let mut kept = 0;
            for task in work {
                if task.await.is_err() {
                    kept += 1;
                }
            }
            this.update_in(cx, |this, window, cx| {
                if kept == 0 {
                    this.with_store(|store| store.remove_project(&project));
                } else {
                    this.error = Some(
                        format!(
                            "The project was kept: {kept} of its chats have work that was never \
                             committed. Delete those chats from their menu first."
                        )
                        .into(),
                    );
                }
                this.reload(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes a project off the list. Nothing is deleted: adding its folder
    /// again brings it back with every chat.
    pub fn remove_project(
        &mut self,
        project_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for chat in self.chats.iter().filter(|c| c.project_id == project_id) {
            self.core.close_chat(&chat.id);
        }
        self.with_store(|store| store.put_project_away(project_id));
        self.confirm_remove = None;
        self.reload(window, cx);
    }

    /// Sends the text to a chat's agent, in the chat's own folder. False when
    /// the chat is unknown or its folder cannot be found.
    pub fn send_message(&mut self, chat_id: &str, text: String) -> bool {
        self.send_message_with_files(chat_id, text, Vec::new())
    }

    /// [`Self::send_message`] with files attached (images included).
    pub fn send_message_with_files(
        &mut self,
        chat_id: &str,
        text: String,
        files: Vec<PathBuf>,
    ) -> bool {
        self.deliver(chat_id, text, files, None)
    }

    /// Sends into the chat's running turn (the agent reads it at its next
    /// step); like [`Self::send_message_with_files`] when none runs.
    /// `now`: the agent takes it at once instead of after its running steps.
    pub fn steer_message(
        &mut self,
        chat_id: &str,
        text: String,
        files: Vec<PathBuf>,
        now: bool,
    ) -> bool {
        self.deliver(chat_id, text, files, Some(now))
    }

    /// `steer`: `None` sends normally, `Some(now)` into the running turn.
    fn deliver(
        &mut self,
        chat_id: &str,
        text: String,
        files: Vec<PathBuf>,
        steer: Option<bool>,
    ) -> bool {
        if let Some(waiting) = self.preparing.get_mut(chat_id) {
            waiting.push((text, files));
            return true;
        }
        let Some(target) = self.chat_target(chat_id) else { return false };
        self.note_wish(chat_id, &text);
        // An open model that was ejected may be loaded again for this.
        if let Some(model) = self.local_model_of(chat_id) {
            crate::local_models::server::wanted(model);
        }
        // Also a normal send: the chat may look idle while its turn is only
        // starting, and what the user says then belongs in that turn.
        self.core.steer_message_with_files(target, text, files, steer.unwrap_or(false));
        true
    }

    /// What the core needs to run the chat: its agent, settings and folder.
    /// `None` (with the error shown) when its worktree cannot be found.
    fn chat_target(&mut self, chat_id: &str) -> Option<ChatTarget> {
        // The Orchestrator's own chat is in no project's list.
        if self.attached.contains_key(chat_id) && self.chat_and_project(chat_id).is_none() {
            return match self.core.hub().chat_target(chat_id) {
                Ok(target) => Some(target),
                Err(err) => {
                    self.error = Some(err.to_string().into());
                    None
                }
            };
        }
        let (chat, _) = self.chat_and_project(chat_id)?;
        let agent_id = chat.agent_id.clone();
        let mut model = chat.model.clone();
        if agent_id == crate::local_models::AGENT {
            // Chats from before 0.1.46 may have none, or an online one.
            model = crate::local_models::keep_or_first(model);
            if model != chat.model {
                let (effort, mode) = (chat.effort.clone(), chat.mode);
                self.with_store(|store| {
                    store.set_chat_settings(
                        chat_id,
                        &agent_id,
                        model.as_deref(),
                        effort.as_deref(),
                        mode,
                    )
                });
                if let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) {
                    chat.model = model.clone();
                }
            }
        }
        let (chat, project) = self.chat_and_project(chat_id)?;
        let settings = ChatSettings { model, effort: chat.effort.clone(), mode: chat.mode };
        let cwd = match self.cwds.get(chat_id) {
            Some(cwd) => Ok(cwd.clone()),
            None if chat.workspace == WorkspaceMode::Worktree => {
                chat_cwd(&self.store, chat_id, project)
            }
            None => Ok(PathBuf::from(&project.path)),
        };
        let cwd = match cwd {
            Ok(cwd) => cwd,
            Err(err) => {
                self.error = Some(format!("Cannot find this chat's worktree: {err}").into());
                return None;
            }
        };
        self.cwds.insert(chat_id.to_string(), cwd.clone());
        Some(ChatTarget { chat_id: chat_id.to_string(), agent_id, cwd, settings })
    }

    fn on_chat_view_event(
        &mut self,
        chat_id: &str,
        event: &ChatViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // `/handoff` opens the dialog instead of reaching the agent.
            ChatViewEvent::Send(text) if text.trim().eq_ignore_ascii_case("/handoff") => {
                if let Some(view) = self.chat_view(chat_id).cloned() {
                    view.update(cx, |view, cx| view.input().update(cx, |i, cx| i.clear(cx)));
                }
                self.open_handoff(chat_id, window, cx);
            }
            ChatViewEvent::Send(text) if bhippi_core::subchats::parse_command(text).is_some() => {
                if let Some(view) = self.chat_view(chat_id).cloned() {
                    view.update(cx, |view, cx| view.input().update(cx, |i, cx| i.clear(cx)));
                }
                let brief = bhippi_core::subchats::parse_command(text).unwrap_or_default();
                self.open_subchat(chat_id, &brief, window, cx);
            }
            ChatViewEvent::Send(text) => {
                if !self.hold_or_route(chat_id, text, &[], cx) {
                    self.send_message(chat_id, text.clone());
                }
            }
            ChatViewEvent::SendFiles { text, files } => {
                if !self.hold_or_route(chat_id, text, files, cx) {
                    self.send_message_with_files(chat_id, text.clone(), files.clone());
                }
            }
            ChatViewEvent::SendNow { text, files, now } => {
                self.steer_message(chat_id, text.clone(), files.clone(), *now);
            }
            ChatViewEvent::Answer { question_id, answers } => {
                self.core.answer_question(chat_id, question_id.clone(), answers.clone());
            }
            // A go-ahead's mode arrives as `ChooseMode` right after.
            ChatViewEvent::DecidePlan { approval_id, decision } => {
                self.core.decide_plan(chat_id, approval_id.clone(), decision.clone());
            }
            ChatViewEvent::OpenChat { chat_id: other } => {
                self.open_linked_chat(other, window, cx);
            }
            ChatViewEvent::OpenTask { task_id } => {
                self.open_task(chat_id, task_id, window, cx);
            }
            ChatViewEvent::RevealFile(path) => self.reveal_chat_file(chat_id, path, cx),
            ChatViewEvent::Notice(why) => {
                self.error = Some(why.clone().into());
                cx.notify();
            }
            ChatViewEvent::OpenFile(card) => self.open_chat_file(chat_id, card.clone(), cx),
            ChatViewEvent::OpenImage { images, index } => {
                self.open_images(images.clone(), *index, window, cx);
            }
            ChatViewEvent::Approve { approval_id, decision } => {
                self.core.approve(chat_id, approval_id.clone(), *decision);
            }
            ChatViewEvent::Interrupt => self.core.interrupt(chat_id),
            // The core runs the passes, also for a chat on no screen.
            ChatViewEvent::SetQp(passes) => {
                self.hub().set_qp(chat_id, *passes);
                self.show_qp(chat_id, cx);
            }
            ChatViewEvent::Close => {
                if let Some(ix) = self.panes.iter().position(|p| p.chat_id == chat_id) {
                    self.close_pane(ix, window, cx);
                }
            }
            ChatViewEvent::ChooseModel { agent_id, model, effort, account } => {
                self.choose(
                    chat_id,
                    Some(agent_id),
                    Some(model.clone()),
                    Some(effort.clone()),
                    None,
                    account.as_deref(),
                    cx,
                );
                self.push_composer_state(cx);
            }
            ChatViewEvent::ToggleFavoriteModel { agent_id, model_id } => {
                crate::prefs::toggle_favorite_model(&self.store, agent_id, model_id);
                self.push_composer_state(cx);
            }
            ChatViewEvent::ChooseMode(mode) => {
                if *mode == PermissionMode::FullAuto && !crate::prefs::bypass_allowed(&self.store) {
                    // Opt-in first; the composer goes back to the chat's mode.
                    self.confirm_bypass = Some(chat_id.to_string());
                    self.push_composer_state(cx);
                } else {
                    self.choose(chat_id, None, None, None, Some(*mode), None, cx);
                }
            }
            ChatViewEvent::OpenProviderSetup { agent_id } => {
                self.open_provider_setup(agent_id, cx);
            }
            ChatViewEvent::Menu(action) => {
                use bhippi_ui::chat_view::ChatMenuAction;
                match action {
                    ChatMenuAction::TogglePin => {
                        let pinned = self.chats.iter().any(|c| c.id == chat_id && c.pinned);
                        let id = chat_id.to_string();
                        if self.with_store(|store| store.set_chat_pinned(&id, !pinned)).is_some() {
                            self.reload(window, cx);
                        }
                    }
                    ChatMenuAction::Archive => self.archive_chat(chat_id, window, cx),
                    ChatMenuAction::Delete => self.open_delete_chat(chat_id, cx),
                }
            }
            ChatViewEvent::AddAccount { agent_id, label, key } => {
                cx.emit(WorkspaceEvent::AddAccount {
                    agent_id: agent_id.clone(),
                    label: label.clone(),
                    key: key.clone(),
                });
            }
            ChatViewEvent::CheckProviderAgain { agent_id } => {
                self.check_agent_again(agent_id, cx);
            }
            // A click inside a chat moves the focus only: the layout, the
            // tool panels and the sidebar's project stay as they are.
            ChatViewEvent::Activated => self.activate_pane(chat_id, cx),
            // The composer's mic dictates into it; the shell has the voice.
            ChatViewEvent::Mic => {
                if let Some(view) = self.chat_view(chat_id).cloned() {
                    cx.emit(WorkspaceEvent::Dictate(view));
                }
            }
            ChatViewEvent::StopDictation { cancel } => {
                cx.emit(WorkspaceEvent::StopDictation { cancel: *cancel });
            }
            ChatViewEvent::Rename(title) => {
                let (id, title) = (chat_id.to_string(), title.clone());
                if self.with_store(|store| store.rename_chat(&id, &title)).is_some() {
                    self.reload(window, cx);
                }
            }
            // `/clear`, `/compact`, `/export`, `/add-dir`, `/resume`.
            ChatViewEvent::Command { command, args } => {
                self.run_chat_command(chat_id, *command, args, window, cx);
            }
            ChatViewEvent::ShowEarlier => self.show_earlier(chat_id, cx),
            // A live widget card's button: applied once, for every client.
            ChatViewEvent::Widget { widget_id, revision, command } => {
                let result =
                    self.hub().widget_command(chat_id, widget_id, command, Some(*revision));
                if let (Err(why), Some(view)) = (result, self.chat_view(chat_id).cloned()) {
                    view.update(cx, |view, cx| view.set_widget_error(widget_id, why, cx));
                }
            }
            // Rewind, edit, retry, fork and their previews: `message_actions`.
            ChatViewEvent::Rewind { .. }
            | ChatViewEvent::PreviewCode { .. }
            | ChatViewEvent::Resend { .. }
            | ChatViewEvent::Fork { .. }
            | ChatViewEvent::UndoRestore { .. } => {
                self.on_message_action(chat_id, event, window, cx);
            }
            ChatViewEvent::Request(request) => match request {
                ChatRequest::NewChat => self.new_chat_here(window, cx),
                // Ends the session; the next message starts the agent again.
                ChatRequest::Reconnect => self.core.close_chat(chat_id),
                ChatRequest::StartChat(text, files) => {
                    self.new_chat_here(window, cx);
                    if let Some(id) = self.focused_chat_id() {
                        self.send_message_with_files(&id, text.clone(), files.clone());
                    }
                }
                ChatRequest::Appearance
                | ChatRequest::FindChat
                | ChatRequest::Terminal
                | ChatRequest::Orchestrator
                | ChatRequest::VoiceSettings => {
                    cx.emit(WorkspaceEvent::ChatRequest(request.clone()));
                }
                ChatRequest::VideoFrame | ChatRequest::VideoDraw | ChatRequest::VideoExport => {
                    self.video_wanted(chat_id, request, window, cx);
                }
                // "See all" in the composer's usage popover: that provider's tab.
                ChatRequest::OpenUsage { agent_id } => {
                    self.open_usage(agent_id.clone(), window, cx);
                }
                // "Try again" after an open model could not be loaded.
                ChatRequest::LoadModel => {
                    if let Some(model) = self.local_model_of(chat_id) {
                        use crate::local_models::{files, server};
                        std::thread::spawn(move || {
                            // A failure is shown in the chat (`LocalPhase::Failed`).
                            if files(model).is_some() {
                                let _ = server::load(model);
                            } else {
                                server::download(model, move || {
                                    let _ = server::load(model);
                                });
                            }
                        });
                    }
                }
                // "Stopped: …" › Allow again: computer use belongs to the shell.
                ChatRequest::AllowComputer => {
                    cx.emit(WorkspaceEvent::AllowComputer(chat_id.to_string()));
                }
            },
        }
        cx.notify();
    }

    fn on_core_updates(&mut self, batch: Vec<CoreUpdate>, cx: &mut Context<Self>) {
        if !self.phone_taps.is_empty() {
            for update in &batch {
                self.tap_phones(|| bhippi_phone::Tap::Update(update.clone()));
            }
        }
        let mut changed = false;
        for update in coalesce_deltas(batch) {
            changed |= self.on_core_update(update, cx);
        }
        // Streamed text only redraws its own chat view; the sidebar, title
        // bar and Mission Control redraw when a status or last line changes.
        if changed {
            cx.notify();
        }
    }

    /// Applies one update; true when the workspace itself (not just a chat
    /// view) shows something new.
    fn on_core_update(&mut self, update: CoreUpdate, cx: &mut Context<Self>) -> bool {
        self.observe_surface_work(&update.chat_id, &update.event, cx);
        // Anything but streamed text or tool output may show outside the
        // chat view (status dots, context meter, Mission Control).
        let mut changed = !matches!(
            update.event,
            AgentEvent::MessageDelta { .. }
                | AgentEvent::ThinkingDelta { .. }
                | AgentEvent::ToolUpdate { .. }
        );
        if self.observe_named(&update.chat_id, &update.event) {
            self.sync_tiles(cx);
            changed = true;
        }
        if let AgentEvent::Status { status } = &update.event
            && let Some(chat) = self.chats.iter_mut().find(|c| c.id == update.chat_id)
        {
            let before = chat.status;
            chat.status = *status;
            changed |= before != *status;
            // A finished turn brings new usage reports to the Usage panel.
            if before == bhippi_protocol::ChatStatus::Running
                && *status != before
                && self.is_panel_open(PaneTab::Usage)
            {
                self.load_usage(cx);
            }
            self.note_local_work();
            self.note_turn_end(&update.chat_id, before, *status);
            self.follow_previews(&update.chat_id, before, *status, cx);
            self.notify_status(&update.chat_id, before, *status, cx);
        }
        // A new plan-limits reading: every chat on that account, and the
        // Usage panel's cards, show it. It is not part of any transcript.
        // The agent's slash commands changed: every composer on that agent.
        if let AgentEvent::CommandsAvailable { commands } = &update.event {
            let agent =
                self.chats.iter().find(|c| c.id == update.chat_id).map(|c| c.agent_id.clone());
            let views: Vec<Entity<ChatView>> = self
                .panes
                .iter()
                .filter(|p| {
                    self.chats
                        .iter()
                        .any(|c| c.id == p.chat_id && Some(&c.agent_id) == agent.as_ref())
                })
                .map(|p| p.view.clone())
                .collect();
            for view in views {
                let commands = commands.clone();
                view.update(cx, |view, cx| view.set_agent_commands(commands, cx));
            }
            return false;
        }
        if matches!(update.event, AgentEvent::UsageLimits { .. }) {
            self.push_limits(cx);
            if self.is_panel_open(PaneTab::Usage) {
                self.load_usage(cx);
            }
            return true;
        }
        if let Some(line) = activity_line(&update.event) {
            self.activity.entry(update.chat_id.clone()).or_default().last_line = Some(line);
            changed = true;
        }
        // A rewind hides part of the log: the chat is loaded again.
        if matches!(update.event, AgentEvent::ConversationRewound { .. }) {
            self.reload_chat_view(&update.chat_id, cx);
            return true;
        }
        if let Some(pane) = self.panes.iter().find(|p| p.chat_id == update.chat_id)
            // Skip what the view already loaded from the store.
            && update.seq.is_none_or(|seq| seq > pane.loaded_seq)
        {
            pane.view.update(cx, |view, cx| view.push(&update.event, cx));
        }
        if let Some(view) = self.attached.get(&update.chat_id) {
            view.update(cx, |view, cx| view.push(&update.event, cx));
        }
        // A file open in the side view follows the agent's edits to it.
        if let AgentEvent::FileChanged { path, .. } = &update.event {
            self.file_changed_on_disk(&update.chat_id, path, cx);
        }
        // The focused chat's edits show up in the Files tab as they happen;
        // so does whatever a turn (ended well or not) or a background
        // command changed without an edit tool (a build, a checkout).
        if self.focused_chat_id().as_deref() == Some(update.chat_id.as_str())
            && matches!(
                update.event,
                AgentEvent::FileChanged { .. }
                    | AgentEvent::TaskEnded { .. }
                    | AgentEvent::Status {
                        status: bhippi_protocol::ChatStatus::Idle
                            | bhippi_protocol::ChatStatus::Done
                            | bhippi_protocol::ChatStatus::Error
                    }
            )
        {
            self.refresh_changes(cx);
            changed = true;
        }
        // The first message locks the chat to its agent in the picker.
        if matches!(update.event, AgentEvent::UserMessage { .. }) {
            self.push_composer_state(cx);
            changed = true;
        }
        changed
    }

    /// The chat's quality pass moved on: its button, its live line and its
    /// dots show it.
    fn show_qp(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        use bhippi_protocol::qp::QpState;
        let qp = self.hub().qp(chat_id);
        if matches!(qp.state, QpState::Working | QpState::Reviewing) {
            self.passes_working.insert(chat_id.to_string());
        } else {
            self.passes_working.remove(chat_id);
        }
        if let Some(view) = self.chat_view(chat_id).cloned() {
            view.update(cx, |view, cx| view.set_qp(qp.clone(), cx));
        }
        // The last pass's turn is over (else its end tells): the chat is
        // finished now, not after the turn that made the first version.
        let turn_runs = self
            .chats
            .iter()
            .any(|c| c.id == chat_id && c.status == bhippi_protocol::ChatStatus::Running);
        if !turn_runs && let Some(after) = self.held_news.passes_at(chat_id, qp.state) {
            self.notify_status(chat_id, bhippi_protocol::ChatStatus::Running, after, cx);
        }
        cx.notify();
    }

    /// Tells the shell when a chat finished or started waiting for the user,
    /// so it can show a notification if nobody is looking.
    fn notify_status(
        &mut self,
        chat_id: &str,
        before: bhippi_protocol::ChatStatus,
        after: bhippi_protocol::ChatStatus,
        cx: &mut Context<Self>,
    ) {
        use bhippi_protocol::ChatStatus as S;

        use crate::notify::NotifyKind;
        let kind = match (before, after) {
            (S::Running, S::Idle | S::Done | S::Error) => NotifyKind::ChatDone,
            (b, S::Waiting) if b != S::Waiting => NotifyKind::Approval,
            _ => return,
        };
        let hub = self.hub();
        let (goes_on, passes) = (hub.qp_goes_on(chat_id), hub.qp(chat_id).is_on());
        if !self.held_news.tell(chat_id, kind, goes_on, passes) {
            return;
        }
        let Some((chat, project)) = self.chat_and_project(chat_id) else { return };
        let name = chat.display_name().to_string();
        let title = format!("{name} · {}", project.name);
        let body = match (kind, after) {
            (NotifyKind::Approval, _) => format!("{name} is waiting for your approval."),
            (_, S::Error) => format!("{name} stopped with an error."),
            _ => self
                .activity
                .get(chat_id)
                .and_then(|a| a.last_line.clone())
                .unwrap_or_else(|| format!("{name} finished.")),
        };
        let on_screen = self.is_chat_visible(chat_id);
        cx.emit(WorkspaceEvent::Notify {
            kind,
            title,
            body,
            on_screen,
            chat_id: chat_id.to_string(),
        });
    }

    /// Archives chats untouched for longer than Settings › Chats › Auto-archive.
    pub fn auto_archive(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let days = crate::prefs::auto_archive_days(&self.store);
        let now = chrono::Utc::now().timestamp_millis();
        let due = crate::prefs::archive_due(&self.chats, days, now);
        for chat_id in &due {
            self.core.close_chat(chat_id);
            self.with_store(|store| store.archive_chat(chat_id));
            self.activity.remove(chat_id);
        }
        if !due.is_empty() {
            self.reload(window, cx);
        }
        due.len()
    }

    /// Moves new worktrees to `root` (`None`: back to the data folder).
    pub fn set_worktrees_root(&mut self, root: Option<PathBuf>) {
        let value = root.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        self.with_store(|store| store.set_setting(crate::prefs::WORKTREES_ROOT_KEY, &value));
        self.worktrees_root = root.unwrap_or_else(|| self.data_dir.join("worktrees"));
        self.core.set_worktrees_root(self.worktrees_root.clone());
    }

    pub fn worktrees_root(&self) -> &Path {
        &self.worktrees_root
    }

    /// Applies Settings › Terminal to the terminal tabs (now and when created).
    pub fn set_terminal_prefs(
        &mut self,
        prefs: bhippi_terminal::TerminalPrefs,
        cx: &mut Context<Self>,
    ) {
        if let Some(tabs) = &self.terminals {
            let p = prefs.clone();
            tabs.update(cx, |tabs, cx| tabs.set_prefs(p, cx));
        }
        self.terminal_prefs = prefs;
    }

    /// The folder the focused chat works in (its worktree once known, else
    /// its project's folder): the top bar's Files button opens it.
    pub fn focused_project_path(&self) -> Option<PathBuf> {
        let chat_id = self.focused_chat_id()?;
        if let Some(cwd) = self.cwds.get(&chat_id) {
            return Some(cwd.clone());
        }
        let (_, project) = self.chat_and_project(&chat_id)?;
        Some(PathBuf::from(&project.path))
    }

    /// The project of the focused chat (the palette's "New chat").
    pub fn focused_project_id(&self) -> Option<String> {
        let chat = self.focused_chat_id()?;
        self.chats.iter().find(|c| c.id == chat).map(|c| c.project_id.clone())
    }

    /// The Bypass permissions question is open (Esc closes it).
    pub fn is_bypass_confirm_open(&self) -> bool {
        self.confirm_bypass.is_some()
    }

    pub fn close_bypass_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm_bypass = None;
        cx.notify();
    }

    /// The smoke run's first-start look: no projects or chats on screen
    /// (only in memory; nothing is removed).
    pub fn demo_no_projects(&mut self, cx: &mut Context<Self>) {
        self.projects.clear();
        self.chats.clear();
        self.panes.clear();
        self.panels.tools.clear();
        cx.notify();
    }

    /// The smoke run's `first-run-panels`: the projects stay, every panel
    /// is closed (only in memory).
    pub fn demo_no_panels(&mut self, cx: &mut Context<Self>) {
        self.panes.clear();
        self.panels.tools.clear();
        cx.notify();
    }

    /// The chat view whose composer has the keyboard focus, if any.
    pub fn focused_composer(&self, window: &Window, cx: &gpui::App) -> Option<Entity<ChatView>> {
        self.panes
            .iter()
            .map(|p| &p.view)
            .find(|v| v.read(cx).composer_focused(window, cx))
            .cloned()
    }

    /// The focused pane's chat view.
    pub fn focused_view(&self) -> Option<Entity<ChatView>> {
        self.focused_chat_id().and_then(|id| self.chat_view(&id).cloned())
    }

    /// The smoke run's error toast (nothing failed).
    pub fn demo_error(&mut self, cx: &mut Context<Self>) {
        self.error = Some("Could not start the terminal: the shell exited at once.".into());
        cx.notify();
    }

    /// The smoke run's approval card: a made-up request shown in the focused
    /// chat's view only (no agent is waiting on it).
    pub fn demo_approval(&mut self, command: &str, cx: &mut Context<Self>) {
        let Some(view) = self.focused_chat_id().and_then(|id| self.chat_view(&id).cloned()) else {
            return;
        };
        view.update(cx, |view, cx| {
            view.push(
                &bhippi_protocol::AgentEvent::ApprovalRequest {
                    approval_id: "demo-approval".into(),
                    tool_call_id: None,
                    kind: bhippi_protocol::ToolKind::Bash,
                    title: command.into(),
                    detail: Some("in the Mercury worktree".into()),
                },
                cx,
            )
        });
    }

    /// The smoke run's approval card answered by a made-up allow rule.
    pub fn demo_approval_rule(&mut self, cx: &mut Context<Self>) {
        self.demo_approval("Run cargo test --workspace", cx);
        let Some(view) = self.focused_chat_id().and_then(|id| self.chat_view(&id).cloned()) else {
            return;
        };
        view.update(cx, |view, cx| {
            view.push(
                &bhippi_protocol::AgentEvent::ApprovalAutoAllowed {
                    approval_id: "demo-approval".into(),
                    rule: "Bash(cargo test:*)".into(),
                },
                cx,
            )
        });
    }

    /// The smoke run's Session pane with a made-up pull request (nothing is
    /// pushed or opened).
    pub fn demo_pull_request(&mut self, cx: &mut Context<Self>) {
        if let Some(chat_id) = self.focused_chat_id() {
            self.pull_requests.insert(
                chat_id,
                pull_request::PrState::Opened {
                    url: "https://github.com/octo/demo-project/pull/42".into(),
                    number: 42,
                    existed: false,
                    note: None,
                },
            );
            cx.notify();
        }
    }

    /// The smoke run's view of the question.
    pub fn demo_bypass_confirm(&mut self) {
        self.confirm_bypass = self.focused_chat_id();
    }

    fn render_bypass_confirm(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let chat_id = self.confirm_bypass.clone()?;
        Some(
            dialog::backdrop()
                .child(
                    dialog::card("bypass-confirm", 440., theme)
                        .child(dialog::icon_title(
                            bhippi_ui::icons::Icon::AlertCircle,
                            "Turn on Bypass permissions?",
                            theme,
                        ))
                        .child(dialog::body(
                            "Agents in Bypass mode run commands and change or delete files \
                             without asking you first, including outside the project. Only use \
                             it in folders that are backed up or that you can afford to lose.",
                            theme,
                        ))
                        .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(
                            "This is asked once. Settings › Permissions can turn it off again.",
                        ))
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "bypass-cancel",
                                        "Cancel",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.close_bypass_confirm(cx)),
                                    ),
                                )
                                .child(
                                    dialog::button(
                                        "bypass-allow",
                                        "Turn on and use",
                                        ButtonKind::Danger,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.with_store(|s| {
                                                s.set_setting(
                                                    crate::prefs::BYPASS_ALLOWED_KEY,
                                                    "on",
                                                )
                                            });
                                            this.confirm_bypass = None;
                                            this.choose(
                                                &chat_id,
                                                None,
                                                None,
                                                None,
                                                Some(PermissionMode::FullAuto),
                                                None,
                                                cx,
                                            );
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Fills in Mission Control's "last line" for chats that have not reported
    /// anything since the app started. Read off the UI thread: with many
    /// chats it takes a while.
    pub(super) fn load_activity(&mut self, cx: &mut Context<Self>) {
        let missing: Vec<String> = self
            .chats
            .iter()
            .filter(|c| !self.activity.contains_key(&c.id))
            .map(|c| c.id.clone())
            .collect();
        if missing.is_empty() {
            return;
        }
        let store = self.store.clone();
        let read = cx.background_spawn(async move {
            let line = |chat_id: String| {
                // Let go of between chats, so that nothing else waits long.
                let events = store
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .recent_events(&chat_id, 200)
                    .unwrap_or_default();
                let last_line = events.iter().rev().find_map(activity_line);
                (chat_id, last_line)
            };
            missing.into_iter().map(line).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let lines = read.await;
            this.update(cx, |this, cx| {
                for (chat_id, last_line) in lines {
                    // Something newer may have come in meanwhile.
                    if this.chats.iter().any(|c| c.id == chat_id) {
                        this.activity.entry(chat_id).or_insert(Activity { last_line });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn prompt_add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Add project".into()),
            },
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| {
                this.add_project(&path.to_string_lossy(), window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_overview(&mut self, _: &ToggleOverview, _: &mut Window, cx: &mut Context<Self>) {
        self.set_overview(!self.is_overview(), cx);
    }

    fn close_focused_pane(&mut self, _: &ClosePane, window: &mut Window, cx: &mut Context<Self>) {
        self.close_pane(self.focused, window, cx);
    }

    fn focus_next_pane(&mut self, _: &FocusNextPane, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panes.is_empty() {
            self.focus_pane((self.focused + 1) % self.panes.len(), window, cx);
        }
    }
}

/// The project a chat belongs to (removed ones too).
fn chat_project(store: &SharedStore, chat_id: &str) -> Option<Project> {
    let store = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let chat = store.chat(chat_id).ok()??;
    store.project(&chat.project_id).ok()?
}

/// Joins each chat's consecutive text deltas for the same message into one,
/// keeping every chat's own order (chats may interleave freely).
fn coalesce_deltas(batch: Vec<CoreUpdate>) -> Vec<CoreUpdate> {
    let mut out: Vec<CoreUpdate> = Vec::with_capacity(batch.len());
    let mut last_of_chat: HashMap<String, usize> = HashMap::new();
    for update in batch {
        if let AgentEvent::MessageDelta { message_id, text } = &update.event
            && update.seq.is_none()
            && let Some(&ix) = last_of_chat.get(&update.chat_id)
            && let Some(CoreUpdate {
                event: AgentEvent::MessageDelta { message_id: last_id, text: last_text },
                seq: None,
                ..
            }) = out.get_mut(ix)
            && last_id == message_id
        {
            last_text.push_str(text);
            continue;
        }
        last_of_chat.insert(update.chat_id.clone(), out.len());
        out.push(update);
    }
    out
}

/// One line describing an event for Mission Control, if it is worth showing.
fn activity_line(event: &AgentEvent) -> Option<String> {
    let line = match event {
        // Claude's own words for what it is doing right now.
        AgentEvent::Activity { text: Some(text) } => text.clone(),
        // The turn's one-line summary (Claude), or what it needs from the user.
        AgentEvent::TurnSummary { detail, needs_action } => match needs_action {
            Some(need) if !need.trim().is_empty() => format!("Needs you: {need}"),
            _ => detail.clone(),
        },
        AgentEvent::UserMessage { text, .. } => format!("You: {text}"),
        AgentEvent::MessageDone { text, .. } => text.clone(),
        // A step in words ("Read src/hook.rs", a command's own description),
        // never the raw command line.
        AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
            let call = bhippi_ui::transcript::ToolCall {
                tool_call_id: tool_call_id.clone(),
                kind: *kind,
                title: title.clone(),
                input: input.clone(),
                output: String::new(),
                state: bhippi_ui::transcript::ToolState::Running,
            };
            if bhippi_ui::steps::is_task_list_update(&call) {
                return None;
            }
            bhippi_ui::steps::step_label(&call).plain()
        }
        AgentEvent::ApprovalRequest { title, .. } => format!("Needs approval: {title}"),
        AgentEvent::Question { questions, .. } => {
            format!("Asks: {}", questions.first().map_or("", |q| q.question.as_str()))
        }
        AgentEvent::PlanApproval { .. } => "Plan ready for your go-ahead".into(),
        AgentEvent::Error { message, .. } => format!("Error: {message}"),
        _ => return None,
    };
    let first = line.lines().map(str::trim).find(|l| !l.is_empty())?;
    let plain = plain_text(first);
    let plain = plain.trim();
    (!plain.is_empty()).then(|| plain.chars().take(140).collect())
}

/// A markdown line as plain text: no emphasis, code ticks, heading or list
/// markers; a link shows only its text (`[plan.md](file:///…)` → `plan.md`)
/// and bare file URLs are left out.
fn plain_text(line: &str) -> String {
    let line = line.trim_start_matches(['#', '>', ' ']);
    let line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(line);
    // [text](target) → text
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|close| {
            let target = &after[close + 2..];
            target.find(')').map(|end| (close, close + 2 + end + 1))
        });
        match link {
            Some((close, consumed)) => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..close]);
                rest = &after[consumed..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let words: Vec<&str> = out
        .split_whitespace()
        .filter(|w| {
            !w.trim_matches(|c| c == '(' || c == ')').to_ascii_lowercase().starts_with("file:")
        })
        .collect();
    words.join(" ").replace("**", "").replace("__", "").replace('`', "")
}

/// Settings key: the chats on screen, to show again at the next launch.
pub const OPEN_CHATS_KEY: &str = "open-chats";

/// "id1,id2|focused": the chats on screen, left to right, and the focused one.
pub fn format_open_chats(open: &[String], focused: Option<&str>) -> String {
    format!("{}|{}", open.join(","), focused.unwrap_or_default())
}

/// Reads [`format_open_chats`] back (anything unreadable is no chats).
pub fn parse_open_chats(saved: &str) -> (Vec<String>, Option<String>) {
    let (open, focused) = saved.split_once('|').unwrap_or((saved, ""));
    let mut ids: Vec<String> = Vec::new();
    for id in open.split(',').map(str::trim).filter(|id| !id.is_empty()) {
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_string());
        }
    }
    let focused = Some(focused.trim().to_string()).filter(|id| ids.contains(id));
    (ids, focused)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        bhippi_ui::render_stats::count("workspace");
        crate::pets::workspace_drawn();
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
        self.focus_something(window, cx);
        let theme = active_theme(window, cx);
        let now = std::time::Instant::now();
        if self.hover_fx.is_animating(now)
            || self.graph_animating(now, cx)
            || self.sidebar_animating(now)
            || self.right_animating(now)
        {
            window.request_animation_frame();
        }
        if self.is_panel_open(PaneTab::Files) {
            self.ensure_file_filter(cx);
            self.ensure_wall(cx);
        }
        self.remember_open_chats();
        // Each chat on screen learns whether its session may be alive, so a
        // chat reopened while its background tasks run still says so.
        for pane in &self.panes {
            let open = self.core.is_open(&pane.chat_id);
            pane.view.update(cx, |view, cx| view.set_session_open(open, cx));
        }
        self.settle_surface(now, cx);
        self.sync_tiles(cx);
        self.note_background_work(cx);
        self.sync_session_view(cx);
        self.sync_panels(now, window, cx);

        // The dense grid came or went (the window resized, a chat opened):
        // the chats learn whether they are tiles or full views.
        let dense = self.dense_shown();
        if dense != self.dense_synced {
            self.dense_synced = dense;
            if !dense {
                self.panels.shared_box_h.set(0.);
            }
            self.sync_tiles(cx);
        }

        // The one inset working surface: the chats and tool panels tiled,
        // inside a hairline with a rounded top-left corner, flush with the
        // window's right and bottom edges (`SURFACE_GAP`).
        let surface = div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .ml(px(SURFACE_GAP))
            .mr(px(SURFACE_GAP))
            .mb(px(SURFACE_GAP))
            // One panel: the framed surface. Several: each is a tile of its
            // own on the window's base (`panels.rs`).
            .when(!self.tiles_shown(), |d| {
                d.rounded(px(RADIUS_SURFACE)).bg(theme.bg).border_1().border_color(theme.border)
            })
            .child(if dense {
                // Small tiles over the one message box for the chat in focus.
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.render_panel_surface(&theme, window, cx))
                    .child(self.render_shared_box(&theme))
                    .into_any_element()
            } else {
                self.render_panel_surface(&theme, window, cx)
            })
            .children(self.render_file_view(&theme, window, cx))
            .children(self.render_archive_note(&theme, cx))
            .children(self.render_back_to_chats(&theme, cx))
            .children(if self.filled().is_some() {
                None
            } else {
                self.render_right_column(&theme, cx)
            })
            // One Orchestrator button for the whole surface, at its
            // bottom-right corner (chats there keep their composer clear).
            .when(self.filled().is_none(), |d| {
                d.child(bhippi_ui::chat_view::float_button(&theme).on_click(cx.listener(
                    |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(WorkspaceEvent::ChatRequest(ChatRequest::Orchestrator));
                    },
                )))
            });

        div()
            .key_context("Workspace")
            .on_action(cx.listener(Self::toggle_overview))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(Self::close_focused_pane))
            .on_action(cx.listener(Self::focus_next_pane))
            .on_action(cx.listener(Self::fill_panel))
            .on_action(cx.listener(Self::next_chat))
            .on_action(cx.listener(Self::previous_chat))
            .relative()
            .flex()
            .size_full()
            .bg(theme.bg_sidebar)
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .when(self.filled().is_none(), |d| d.child(self.sidebar_element(cx)))
            // No size, so a click never moves the focus here.
            .when(self.tool_filled(), |d| {
                d.child(div().absolute().size_0().track_focus(&self.filled_focus))
            })
            .child(surface)
            .when(self.filled().is_none(), |d| {
                d.children(self.render_floating_tree(&theme, window, cx))
            })
            .children(self.render_error(&theme, cx))
            .children(self.render_handoff(&theme, window, cx))
            .children(self.render_bypass_confirm(&theme, cx))
            .children(self.render_remove_worktree(&theme, cx))
            .children(self.render_delete_chat(&theme, cx))
            .children(self.render_missing_worktree(&theme, cx))
            .children(self.render_subchat_dialog(&theme, cx))
            .children(self.render_image_viewer())
    }
}

/// The radius of a pane's corner that sits in a corner of the working
/// surface (just inside its 1 px border).
pub(crate) fn surface_inner_radius() -> f32 {
    RADIUS_SURFACE - 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas_coalesce_per_chat_and_message() {
        let delta = |chat: &str, id: &str, text: &str| CoreUpdate {
            chat_id: chat.into(),
            event: AgentEvent::MessageDelta { message_id: id.into(), text: text.into() },
            seq: None,
        };
        let done = CoreUpdate {
            chat_id: "a".into(),
            event: AgentEvent::MessageDone { message_id: "m1".into(), text: "Hello!".into() },
            seq: Some(3),
        };
        let batch = vec![
            delta("a", "m1", "Hel"),
            delta("b", "x", "One"),
            delta("a", "m1", "lo"),
            delta("b", "x", " two"),
            delta("a", "m2", "other message"),
            done,
            delta("a", "m1", "late"),
        ];
        let out = coalesce_deltas(batch);
        let texts: Vec<(String, String)> = out
            .iter()
            .map(|u| {
                let text = match &u.event {
                    AgentEvent::MessageDelta { text, .. }
                    | AgentEvent::MessageDone { text, .. } => text.clone(),
                    _ => String::new(),
                };
                (u.chat_id.clone(), text)
            })
            .collect();
        let pairs: Vec<(&str, &str)> =
            texts.iter().map(|(c, t)| (c.as_str(), t.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("a", "Hello"),
                ("b", "One two"),
                ("a", "other message"),
                ("a", "Hello!"),
                ("a", "late")
            ]
        );
    }

    #[test]
    fn activity_lines_are_short_plain_text() {
        let done =
            |text: &str| AgentEvent::MessageDone { message_id: "m".into(), text: text.into() };
        assert_eq!(
            activity_line(&done(
                "
## Hello from the **fake** `agent`
- one"
            ))
            .as_deref(),
            Some("Hello from the fake agent")
        );
        assert_eq!(activity_line(&done("- first item")).as_deref(), Some("first item"));
        assert_eq!(
            activity_line(&done(
                "   
  "
            )),
            None
        );
        assert_eq!(
            activity_line(&AgentEvent::Status { status: bhippi_protocol::ChatStatus::Idle }),
            None
        );
        assert_eq!(activity_line(&done(&"x".repeat(500))).map(|l| l.len()), Some(140));
    }

    #[test]
    fn mission_control_lines_say_what_a_chat_does_in_words() {
        // A raw command becomes its step label (the command's own description).
        let bash = AgentEvent::ToolStart {
            tool_call_id: "t".into(),
            kind: bhippi_protocol::ToolKind::Bash,
            title: "cd \"/d/Projects/Page maker\" && cargo add -p pm-app pm-render".into(),
            input: Some(
                r#"{"command":"cd \"/d/Projects/Page maker\" && cargo add -p pm-app pm-render","description":"Add pm-render to the app"}"#
                    .into(),
            ),
        };
        let line = activity_line(&bash).unwrap();
        assert!(line.contains("Add pm-render to the app"), "{line}");
        assert!(!line.contains("cd \""), "{line}");
        // Links show their text; file URLs go.
        let done = AgentEvent::MessageDone {
            message_id: "m".into(),
            text: "Reviewed [youtube_improvement_plan.md](file:///C:/Users/a/plan.md) against types.rs".into(),
        };
        assert_eq!(
            activity_line(&done).as_deref(),
            Some("Reviewed youtube_improvement_plan.md against types.rs")
        );
        // Claude's live label and turn summary win when they come.
        let live = AgentEvent::Activity { text: Some("Adding the render crate".into()) };
        assert_eq!(activity_line(&live).as_deref(), Some("Adding the render crate"));
        let summary = AgentEvent::TurnSummary {
            detail: "pm-render added; builds".into(),
            needs_action: None,
        };
        assert_eq!(activity_line(&summary).as_deref(), Some("pm-render added; builds"));
        let needs = AgentEvent::TurnSummary {
            detail: "done".into(),
            needs_action: Some("approve the release build".into()),
        };
        assert_eq!(activity_line(&needs).as_deref(), Some("Needs you: approve the release build"));
    }

    #[test]
    fn pane_names_parse() {
        assert_eq!(PaneTab::parse("diff"), Some(PaneTab::Diff));
        assert_eq!(PaneTab::parse("Terminal"), Some(PaneTab::Terminal));
        // The chats on screen are remembered for the next launch.
        let open = vec!["a".to_string(), "b".to_string()];
        let saved = format_open_chats(&open, Some("b"));
        assert_eq!(parse_open_chats(&saved), (open.clone(), Some("b".to_string())));
        assert_eq!(parse_open_chats("a,a, b|gone"), (open, None));
        assert_eq!(parse_open_chats(""), (Vec::new(), None));
        assert_eq!(PaneTab::parse("context"), Some(PaneTab::Session));
        assert_eq!(PaneTab::parse("nope"), None);
        // Every panel's saved name reads back.
        for tab in PaneTab::ALL {
            assert_eq!(PaneTab::parse(tab.key()), Some(tab));
        }
    }
}
