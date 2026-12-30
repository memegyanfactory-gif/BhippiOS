//! The chat column: header, virtualized transcript and composer, in the
//! Nexa layout (home screen, folded turns, live status line, queue and
//! steer) and Bhippi's colours.

mod attach;
mod chrome;
mod composer_height;
mod composer_menu;
mod demo;
pub mod dense;
mod dictation;
mod earlier;
mod file_cards;
mod harness_card;
pub use file_cards::{file_icon, path_icon};
mod image_demo;
mod image_thumbs;
mod landing;
mod limits_popover;
mod local_glow;
mod media;
pub mod message_actions;
mod picker;
pub mod picker_accounts;
pub mod picker_new_account;
pub mod plan_card;
pub mod plan_review;
pub mod qp;
pub mod question;
pub mod queue;
pub mod quiet;
pub mod status_line;
mod steps_view;
pub mod turns;
mod widget_card;

use crate::kit::Ellipsis as _;
use crate::limits::{LocalModelState, LocalPhase};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, PermissionMode, ToolKind,
};
use gpui::{
    AnyElement, AnyView, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, Hsla, KeyBinding, ListAlignment, ListOffset, ListState, MouseButton, Pixels,
    ScrollHandle, SharedString, Stateful, StyleRefinement, Subscription, Task, Window, actions,
    div, font, list, prelude::*, px, relative,
};

pub use self::attach::paste_dir;
pub use self::chrome::{ComposerFit, HOME_TITLE, float_button, is_busy, mark_image};
pub use self::composer_height::{COMPOSER_MAX_LINES, COMPOSER_MAX_SHARE, composer_lines};
/// The rich demo chat (every kind of markdown, live tasks), also shown by the
/// phone's demo so the two can be compared.
pub use self::demo::{QpShot, RICH_REPLY, rich_turns};
pub use self::dictation::LISTENING;
pub use self::message_actions::{ActionsDemo, CodeChange, CodeEffect, RewindChoice, RewindReport};
pub use self::picker::{chat_mark, provider_mark};
use self::queue::{ComposerAction, SendQueue};
use self::status_line::StatusLine;
use self::turns::{TurnClock, TurnSpan};
use crate::activity;
use crate::composer::{ComposerChoice, PickerState, ProviderOption, ProviderStatus};
use crate::glide::{Glide, glide_list};
use crate::icons::{Icon, icon};
use crate::markdown::{
    self, MarkdownStyle, StreamingMarkdown, render_markdown, render_markdown_block,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    BUTTON_H, FONT_UI, RADIUS, RADIUS_LG, RADIUS_SM, TEXT_META, TEXT_UI, Theme, active_theme,
    mono_font, ui_prefs,
};
use crate::transcript::{
    AccountChange, AccountNotice, Approval, ApprovalState, ErrorNotice, HandoffLink, HandoffReport,
    SubagentGroup, TaskInfo, TaskState, Transcript, TranscriptItem,
};

const KEY_CONTEXT: &str = "BhippiChatView";
/// Key context of the composer box (Tab steers inside it).
const COMPOSER_CONTEXT: &str = "BhippiComposer";
/// Width of the readable column inside the chat area.
pub const COLUMN_WIDTH: f32 = 760.;
/// Below this transcript width the reading column tightens (split panes).
const NARROW_TRANSCRIPT: f32 = 480.;
/// The composer's text while a turn runs.
pub const BUSY_PLACEHOLDER: &str = "Queue after current task · Tab to steer";
/// The composer's text while a turn runs, for an agent that reads messages
/// mid-turn: Enter sends into the running turn.
pub const STEER_PLACEHOLDER: &str = "Message the agent while it works · Alt+Enter to queue";
/// The same for an agent that only reads messages between turns.
pub const QUEUE_ONLY_PLACEHOLDER: &str =
    "This agent reads messages after its turn: Enter queues · Tab to steer";

actions!(
    bhippi_chat_view,
    [
        Stop,
        Steer,
        QueueMessage,
        SendNowMessage,
        ToggleDictation,
        FindInChat,
        RenameChat,
        PreviousTurn,
        NextTurn,
        EditLastMessage,
        ComposerMenuUp,
        ComposerMenuDown,
        ComposerMenuAccept,
        ComposerMenuComplete,
        ComposerMenuClose
    ]
);

/// Registers the chat view's key bindings (Escape stops a running agent; the
/// model picker's keys). Call after `text_input::init`.
/// The default key that stops a running agent.
pub const STOP_KEY: &str = "escape";
/// The default key that starts or stops dictating into the focused composer.
pub const DICTATE_KEY: &str = "ctrl-m";

pub fn init(cx: &mut App) {
    bind_keys(cx, STOP_KEY, DICTATE_KEY);
}

/// The chat's keys, with `stop` (GPUI syntax) for Stop and `dictate` for
/// the composer's mic; unreadable keys fall back to the defaults.
pub fn bind_keys(cx: &mut App, stop: &str, dictate: &str) {
    let stop = if gpui::Keystroke::parse(stop).is_ok() { stop } else { STOP_KEY };
    let dictate = if gpui::Keystroke::parse(dictate).is_ok() { dictate } else { DICTATE_KEY };
    cx.bind_keys([
        KeyBinding::new(stop, Stop, Some(KEY_CONTEXT)),
        KeyBinding::new(dictate, ToggleDictation, Some(COMPOSER_CONTEXT)),
        KeyBinding::new("ctrl-f", FindInChat, Some(KEY_CONTEXT)),
        KeyBinding::new("f2", RenameChat, Some(KEY_CONTEXT)),
        KeyBinding::new("alt-up", PreviousTurn, Some(KEY_CONTEXT)),
        KeyBinding::new("alt-down", NextTurn, Some(KEY_CONTEXT)),
    ]);
    picker::init(cx);
}

/// Tab in the composer steers a running turn. Bound after the focus keys so
/// it is tried before Tab's move-to-next-control (which it passes on to
/// when no turn runs).
pub fn bind_late_keys(cx: &mut App) {
    let context = format!("{COMPOSER_CONTEXT} > BhippiTextInput");
    cx.bind_keys([
        KeyBinding::new("tab", Steer, Some(&context)),
        KeyBinding::new("alt-enter", QueueMessage, Some(&context)),
        KeyBinding::new("ctrl-enter", SendNowMessage, Some(&context)),
        // Up in an empty composer edits the last message (else moves the caret).
        KeyBinding::new("up", EditLastMessage, Some(&context)),
        // The `/` menu and `@` picker take these first while open (bound
        // last, so they are tried first; passed on when no menu is open).
        KeyBinding::new("up", ComposerMenuUp, Some(&context)),
        KeyBinding::new("down", ComposerMenuDown, Some(&context)),
        KeyBinding::new("enter", ComposerMenuAccept, Some(&context)),
        KeyBinding::new("tab", ComposerMenuComplete, Some(&context)),
        KeyBinding::new("escape", ComposerMenuClose, Some(&context)),
    ]);
}

/// What the chat view asks of its host beyond the chat itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatRequest {
    /// Start a new chat (home's quick chip, the title menu).
    NewChat,
    /// Show the appearance choices.
    Appearance,
    /// Find and open another chat (`/resume`: the command palette).
    FindChat,
    /// Open the Terminal panel.
    Terminal,
    /// Open the Orchestrator (the floating logo button).
    Orchestrator,
    /// Restart the chat's agent session after it disconnected.
    Reconnect,
    /// The home view (no chat yet) was sent a message (and files): start a
    /// chat with it.
    StartChat(String, Vec<PathBuf>),
    /// Open the Usage panel, on this provider's tab when given.
    OpenUsage { agent_id: Option<String> },
    /// Open Settings › Voice (the composer's dictation hint).
    VoiceSettings,
    /// Let this chat use the computer again after the user stopped it
    /// (the "Stopped: …" notice's Allow again).
    AllowComputer,
    /// The picture under the playhead of the video beside the chat goes into
    /// the message box.
    VideoFrame,
    /// Pen, arrow and box over that picture.
    VideoDraw,
    /// The window that exports that video.
    VideoExport,
    /// Load the chat's model on this PC again: it did not load.
    LoadModel,
}

/// Made-up states for the smoke run's screenshots (in memory only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatDemo {
    /// The home screen (the chat emptied).
    Home,
    /// The home screen with a three-line draft in the composer.
    HomeDraft,
    /// A finished turn folded, then a turn editing a file.
    Working,
    /// A turn that failed after 46 s, with the error banner.
    Failed,
    /// Working, with two messages queued and one being typed.
    Queue,
    /// Working, with the usage-limits popover open on a Team plan's
    /// reading (the percentages captured from Claude Code).
    Limits,
    /// The agent asks two questions (one pick, one multi-select).
    Question,
    /// A question, option labels and descriptions far longer than a narrow
    /// pane is wide (they wrap inside the card).
    QuestionLong,
    /// Working, with a draft of some forty lines in the composer (it
    /// scrolls inside its capped height; the controls row stays).
    LongDraft,
    /// The composer with an image and a file attached.
    Attachments,
    /// A turn at work: replies between finished activity lines, and the
    /// live line on a running command ("Running the hook tests").
    Activity,
    /// The same turn finished and opened: its step rows, one command
    /// opened to its input and output.
    Steps,
    /// A running turn with its task list card.
    Tasks,
    /// Every kind of markdown, then a running turn with live tasks (the
    /// same turns as the phone's demo).
    Rich,
    /// Claude finished planning and asks to go ahead: the plan card.
    PlanCard,
    /// A long reply with tables streaming in about 30 pieces a second
    /// (the "sidebar flickers while the AI writes" check).
    StreamingTable,
    /// A finished reply with a wide table (long inline-code names).
    WideTable,
    /// A running turn with its live task list pinned above the composer,
    /// one task in progress with "1 subagent working" under it.
    PlanLive,
    /// The quality pass (the QP button) in one of its states.
    Qp(demo::QpShot),
    /// A failed landing check opened, Bhippi's follow-up and the passing
    /// check after it (smoke `chat-landing`).
    Landing,
    /// A Codex turn whose commands were asked about: answered once, always
    /// and by Bypass permissions, and one still waiting (smoke
    /// `chat-permissions`).
    Permissions,
    /// A finished turn that ran Blender headless and ImageMagick (made-up
    /// output), the Blender run opened.
    AppsHeadless,
    /// Computer use the user stopped by moving the mouse: the notice.
    ComputerStopped,
    /// What the harness did by itself (H1): a retry line, a loop line, a
    /// cut-off card and a running turn gone quiet (smoke `harness-notices`).
    HarnessNotices,
    /// Live widget cards: a running swim timer with laps, a sorted table
    /// and a checklist (smoke `chat-widgets`).
    Widgets,
    /// Only the swim timer turn (smoke `chat-widget-timer`).
    WidgetTimer,
    /// The same after the user pressed Allow again: the notice settled.
    ComputerAllowed,
    /// An image being made: the "Generating image" card, 38 s in.
    ImageGenerating,
    /// Four images asked for in one call: four tiles.
    ImagesGenerating,
    /// Two finished turns; the newest message's action row shown (as on hover).
    MessageActions,
    /// The same with its Rewind menu open.
    RewindMenu,
    /// The rewind confirm for "Restore both", with the files that change.
    RewindConfirm,
    /// The newest message being edited in place.
    EditMessage,
    /// A finished reply's actions and an "Interrupted" notice.
    ReplyActions,
    /// The composer's `/` menu open on a chat (smoke `composer-slash`).
    SlashMenu,
    /// The composer's `@` file picker open (smoke `composer-mention`).
    MentionPicker,
    /// A model on this PC (smoke `local-…`): loading on an empty chat.
    LocalHome,
    /// Loading in a chat with messages.
    LocalLoading,
    /// Loading, then ready after 1.5 s.
    LocalArriving,
    /// Working, with the context ring's panel open.
    LocalWorking,
    /// Not on this PC yet.
    LocalMissing,
}

/// What the header's menu asks the host to do with the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatMenuAction {
    /// Keep on top, or stop keeping it there.
    TogglePin,
    Archive,
    /// Ask first, then delete for good.
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatViewEvent {
    /// The user sent a message. The view does not add it to the transcript:
    /// the core echoes it back as `AgentEvent::UserMessage`.
    Send(String),
    /// A message typed while the turn runs, for the running turn: the
    /// agent reads it at its next step (the host sends it as a steer). Like
    /// `Send` when no turn runs by the time it arrives.
    SendNow {
        text: String,
        files: Vec<PathBuf>,
        /// "Send now" / Ctrl+Enter: the agent takes it at once rather than
        /// after its running steps.
        now: bool,
    },
    /// A message with files attached (images included). Like `Send`.
    SendFiles {
        text: String,
        files: Vec<PathBuf>,
    },
    Approve {
        approval_id: String,
        decision: ApprovalDecision,
    },
    /// The user answered (or skipped, `None`) a question card.
    Answer {
        question_id: String,
        answers: Option<Vec<bhippi_protocol::QuestionAnswer>>,
    },
    /// The user chose on a plan card. Approving also emits `ChooseMode`
    /// with the mode the chat goes on in.
    DecidePlan {
        approval_id: String,
        decision: bhippi_protocol::PlanDecision,
    },
    /// The user pressed Stop (or Escape) while the agent was running.
    Interrupt,
    /// The pane's close button was pressed (only shown when the view is closable).
    Close,
    /// The user clicked inside the view; the host may focus its pane.
    Activated,
    /// The user picked a model in the composer's picker (`model: None` is
    /// the CLI's default). The view shows it at once; the host may correct
    /// it with `set_choice`.
    ChooseModel {
        agent_id: String,
        model: Option<String>,
        effort: Option<String>,
        /// The account tile it was picked on (agents with several accounts).
        account: Option<String>,
    },
    /// The user picked a permission mode from the composer's mode control.
    ChooseMode(PermissionMode),
    /// The user starred or unstarred a model in the picker (the view shows
    /// it at once; the host saves it and passes it to every view).
    ToggleFavoriteModel {
        agent_id: String,
        model_id: String,
    },
    /// The header menu's actions on the chat itself (the host does them).
    Menu(ChatMenuAction),
    /// Add another account to this provider (the picker's "New account"
    /// form): its name if one was typed, and its API key for a provider
    /// that takes one (`None`: the provider's own sign-in follows).
    AddAccount {
        agent_id: String,
        label: Option<String>,
        key: Option<String>,
    },
    /// Install, sign in to, or update this provider.
    OpenProviderSetup {
        agent_id: String,
    },
    /// Look for this provider's CLI again now (the notice's "Check again"):
    /// the notice goes when the host finds it and sends new providers.
    CheckProviderAgain {
        agent_id: String,
    },
    /// A live widget card's button or edit (docs/chat-widgets-plan.md):
    /// the host applies `command` if the widget is still at `revision`,
    /// or calls [`ChatView::set_widget_error`].
    Widget {
        widget_id: String,
        revision: i64,
        command: bhippi_protocol::widgets::WidgetCommand,
    },
    /// A handoff card was clicked: show the other chat.
    OpenChat {
        chat_id: String,
    },
    /// The QP button: switch the quality pass on with this many passes, go
    /// on with one that stands still, or switch it off (`None`).
    SetQp(Option<u32>),
    /// The composer's mic was pressed (only when the host turned it on with
    /// [`ChatView::set_mic`]).
    Mic,
    /// A subagent was clicked: show what it did.
    OpenTask {
        task_id: String,
    },
    /// A file card (or an edit step) was clicked: show the file in the
    /// side view (its changes, for an edit).
    OpenFile(crate::file_cards::FileCard),
    RevealFile(String),
    /// Something the user asked for failed (a copy could not be saved): the
    /// host shows it as a notice.
    Notice(String),
    /// A thumbnail was clicked: the full-screen viewer over the app window
    /// on every image of the chat, at `index`.
    OpenImage {
        images: Vec<crate::images::ChatImage>,
        index: usize,
    },
    /// The user renamed the chat from its title menu.
    Rename(String),
    /// Dictation into this composer was stopped here (Enter, Esc, the mic):
    /// the host stops listening; with `cancel`, nothing more is written.
    StopDictation {
        cancel: bool,
    },
    /// Something for the host: a new chat, a panel, the Orchestrator, a reconnect.
    Request(ChatRequest),
    /// Take the chat back to before this message (after the user confirmed).
    /// The host answers with [`ChatView::rewind_done`].
    Rewind {
        message_id: String,
        choice: RewindChoice,
    },
    /// Which files a code restore to this message would change; the host
    /// answers with [`ChatView::set_code_preview`].
    PreviewCode {
        message_id: String,
    },
    /// Rewind the conversation to before this message and send this text
    /// instead (Edit; Retry sends the same text again).
    Resend {
        message_id: String,
        text: String,
        files: Vec<PathBuf>,
    },
    /// A new chat with the conversation up to this message's turn.
    Fork {
        message_id: String,
    },
    /// Take a code restore back.
    UndoRestore {
        undo_ref: String,
    },
    /// The user asked for the messages from before the last `/clear` (or
    /// for more of them); the host answers with [`ChatView::show_earlier`].
    ShowEarlier,
    /// One of Bhippi's own slash commands the host carries out (`/clear`,
    /// `/compact`, `/export`, `/add-dir`, `/resume`), with what followed it.
    Command {
        command: bhippi_protocol::BhippiCommand,
        args: String,
    },
}

/// One row of the transcript list: a whole item, one markdown block of a
/// live assistant message, or a line that belongs to a turn's user message
/// (the time divider above it, the folded summary under it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    item: usize,
    block: Option<usize>,
    extra: Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extra {
    None,
    /// Above the first message: "Show earlier messages".
    Earlier,
    /// A time divider (Unix ms).
    Divider(i64),
    /// "Worked for 46s ⌄".
    Summary,
    /// The files a finished turn created or changed, after its last item.
    Files,
    /// Under a finished turn's reply: its actions and notices.
    Footer,
}

/// What a row is, for the space above it ([`ChatView::row_top`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowKind {
    Divider,
    User,
    /// An assistant reply's text.
    Prose,
    /// An activity line (steps, a folded turn).
    Step,
    /// Anything else: cards and notices.
    Card,
}

/// How long new content takes to fade and rise in.
const APPEAR: Duration = Duration::from_millis(240);

/// The transcript list as a view of its own, drawn cached: the live status
/// line redraws without laying the transcript out again. It
/// redraws whenever the chat view itself changes.
struct TranscriptList {
    chat: gpui::WeakEntity<ChatView>,
    state: ListState,
    glide: Glide,
    user_scrolled: Rc<Cell<bool>>,
    _observe: Subscription,
}

impl TranscriptList {
    fn new(chat: Entity<ChatView>, view: &ChatView, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&chat, |_, _, cx| cx.notify());
        Self {
            chat: chat.downgrade(),
            state: view.list_state.clone(),
            glide: view.glide.clone(),
            user_scrolled: view.user_scrolled.clone(),
            _observe: observe,
        }
    }
}

impl Render for TranscriptList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::render_stats::count("transcript_list");
        let chat = self.chat.clone();
        let scrolled = self.user_scrolled.clone();
        div()
            .relative()
            .size_full()
            // Wheel notches glide instead of jumping.
            .child(glide_list(&self.state, &self.glide, move || scrolled.set(true)))
            .child(
                list(self.state.clone(), move |ix, window, cx| {
                    chat.update(cx, |this, cx| this.render_item(ix, window, cx))
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .size_full(),
            )
    }
}

pub struct ChatView {
    transcript: Transcript,
    chat_name: SharedString,
    project_name: SharedString,
    agent_name: SharedString,
    /// Git branch of the chat's worktree, shown in the header.
    branch: Option<SharedString>,
    /// Shows a close button in the header (for split panes).
    closable: bool,
    /// Marks the view as the focused pane with an accent line.
    highlighted: bool,
    /// Another chat beside this one has the focus (`quiet.rs`).
    quiet: bool,
    /// A tile out of focus: its background is a step darker (`quiet.rs`).
    dimmed: bool,
    /// "Keep on top" is on for this chat (the header menu's tick).
    pinned: bool,
    /// Dragging the header carries this chat (a host that docks panes sets it).
    header_drag: Option<crate::dock_drag::ChatDrag>,
    /// The header row (title, project, branch). Hosts whose title bar
    /// already names the chat hide it.
    show_header: bool,
    /// Replies may start with a spoken line (`<say>…</say>`, the
    /// Orchestrator): it shows as a quote above the answer, never the tags.
    spoken_captions: bool,
    /// A small host (the Orchestrator bubble): a one-line empty state, a
    /// composer without the attach button and the model and mode row.
    compact: bool,
    /// Messages offer "Fork into a new chat" (not the Orchestrator's).
    forks: bool,
    /// Bottom-left and bottom-right corner radii, so the background follows
    /// a rounded window frame.
    bottom_corners: (Pixels, Pixels),
    /// Top-left and top-right corner radii (inside a rounded surface).
    top_corners: (Pixels, Pixels),
    /// The view sits in the working surface's bottom-right corner, under
    /// the host's floating Orchestrator button: the composer keeps clear of it.
    float_gap: bool,
    /// The home screen's space under the header at the last paint (width,
    /// height): a short or narrow panel gets the smaller home.
    home_size: Rc<Cell<(f32, f32)>>,
    /// The composer box's width at the last paint (its controls collapse
    /// to fit).
    composer_w: Rc<Cell<f32>>,
    /// The composer block's height at the last paint, its margins included.
    composer_block_h: Rc<Cell<f32>>,
    /// The whole view's height at the last paint (the composer's text is
    /// capped to a share of it).
    pane_h: composer_height::PaneHeight,
    input: Entity<TextInput>,
    /// The transcript's list rows (see [`Row`]); the list is virtualized
    /// over these, so only rows on screen are laid out.
    list_state: ListState,
    /// The wheel's motion over the transcript.
    glide: Glide,
    rows: Vec<Row>,
    /// Index of each transcript item's first row.
    item_rows: Vec<usize>,
    /// Assistant messages that streamed in live; they are shown one
    /// markdown block per row, so a long reply growing at the bottom only
    /// lays out the blocks in view.
    split: HashSet<String>,
    /// Scrollbar drag in progress: where on the thumb it was grabbed (0–1).
    scrollbar_drag: Option<f32>,
    /// The scrollbar as last painted, measured after the list's layout of
    /// that frame (presses and drags use it).
    scrollbar: Rc<Cell<Option<ScrollbarMetrics>>>,
    /// The pointer is over the transcript (the scrollbar shows stronger).
    transcript_hovered: bool,
    /// The transcript's width at the last layout (0 before the first).
    transcript_w: f32,
    measured_width: Rc<Cell<f32>>,
    /// Where the message box and the loading sign were drawn last, and when
    /// a model on this PC got ready (`local_glow`).
    composer_at: local_glow::Place,
    sign_at: local_glow::Place,
    local_arrived: Option<Instant>,
    image_jobs: HashMap<String, media::Job>,
    /// Keep the newest content in view; cleared when the user scrolls up.
    following: bool,
    /// What was said before the last `/clear` (kept in the store).
    earlier: earlier::Earlier,
    user_scrolled: Rc<Cell<bool>>,
    /// Expanded thinking blocks, tool groups and tool cards, by key.
    expanded: HashSet<String>,
    /// Parsed markdown per assistant message; a streaming message re-parses
    /// only its unfinished tail.
    markdown: HashMap<String, StreamingMarkdown>,
    /// When each thinking block started and, once over, how long it took.
    /// Known only for blocks seen live.
    thinking_times: HashMap<String, (Instant, Option<Duration>)>,
    /// When items that arrived live were added (by index), so they fade in.
    born: HashMap<usize, Instant>,
    /// Bumped on every load, so fade-in ids never repeat across chats.
    born_epoch: u64,
    /// Redraws once a second while subagents run, for their elapsed times.
    ticker: Option<Task<()>>,
    /// The `chat-streaming-table` smoke demo streaming its reply.
    demo_stream: Option<Task<()>>,
    /// When each turn started and ended, and whether it failed.
    clock: TurnClock,
    /// The transcript cut into turns (refreshed with the rows).
    spans: Vec<TurnSpan>,
    /// The time divider above each turn, if any.
    dividers: Vec<Option<i64>>,
    /// Messages typed while a turn runs, sent when it ends.
    queue: SendQueue,
    /// The live line while a turn runs (its own view: it animates alone).
    status_line: Entity<StatusLine>,
    /// The live line shows background tasks (no turn runs): the task a
    /// click on it opens.
    live_task: Option<String>,
    /// The host says the chat's agent session may be alive (the chat was
    /// used since the app started): tasks its history left running may
    /// really be running, also in a view just loaded from the store.
    session_open: bool,
    /// The transcript list's cached view; made on the first draw.
    list_view: Option<Entity<TranscriptList>>,
    /// Shown as the home screen even with no chat behind it (the host
    /// handles `ChatRequest::StartChat`).
    home: bool,
    /// The agent's session is up (seen live since the view loaded).
    live: bool,
    /// The plan limits of the chat's account: the ring, its popover and
    /// the header's chips.
    limits: crate::limits::ChatLimits,
    limits_open: bool,
    /// Shows made-up limits (the smoke run): `set_limits` leaves them.
    limits_demo: bool,
    limits_focus: FocusHandle,
    file_menu: Option<(String, gpui::Point<gpui::Pixels>)>,
    title_menu_open: bool,
    attach_menu_open: bool,
    /// The title's rename box while renaming.
    rename: Option<Entity<TextInput>>,
    rename_subscription: Option<Subscription>,
    /// Live widget cards: why the host refused a card's last change.
    widget_errors: HashMap<String, String>,
    /// The next redraw of running timers on screen.
    widget_tick: Option<Task<()>>,
    /// A table cell or "add" box being typed into.
    widget_edit: Option<widget_card::WidgetEdit>,
    /// Which placeholder the composer shows (busy or not), to change it only
    /// when that flips.
    placeholder_busy: Option<(bool, bool)>,
    /// The chat's agent reads messages sent while its turn runs: Enter
    /// sends them into the turn instead of queuing them.
    can_steer: bool,
    /// The smoke run's demo pinned `can_steer` (the host does not change it).
    steer_demo: bool,
    /// The local time zone's offset from UTC, for divider times.
    utc_offset: i64,
    /// Providers, the current choice and the open picker's selection.
    picker: PickerState,
    picker_open: bool,
    mode_menu_open: bool,
    /// Highlighted row of the permission-mode menu.
    mode_highlight: usize,
    /// The picker's search box.
    search: Entity<TextInput>,
    picker_scroll: ScrollHandle,
    /// Agents that can take another account (`picker_accounts.rs`).
    account_adders: Vec<(SharedString, picker_new_account::AccountAdd)>,
    /// The picker's "New account" form while it is open.
    new_account: Option<picker_new_account::NewAccountForm>,
    /// Enter was pressed in that form: add the account at the next draw.
    submit_requested: bool,
    /// The host draws this chat as a small tile and shows only its message
    /// box (`dense.rs`).
    compose_only: bool,
    mode_focus: FocusHandle,
    /// The popover the current mouse-down closed from outside, if any.
    dismissed: Option<(picker::Popup, gpui::Point<gpui::Pixels>)>,
    /// The composer's mic: `None` while the host has no voice for it
    /// ("coming soon"), else whether it is listening.
    mic: Option<bool>,
    /// Dictating into this composer (when `mic` is `None`).
    dictation: dictation::Dictation,
    /// A view of what a subagent did: no composer.
    read_only: bool,
    /// Files attached to the next message.
    attachments: Vec<PathBuf>,
    /// The question card waiting for the user, if any.
    question_ui: Option<question::QuestionUi>,
    /// The plan card waiting for a go-ahead, if any.
    plan_ui: Option<plan_review::PlanUi>,
    /// Focus the composer at the next draw (a card was just answered).
    focus_input_next: bool,
    /// The quality pass: the composer's QP button and its menu.
    qp: qp::Quality,
    /// The task list pinned above the composer is folded to one line.
    plan_dock_folded: bool,
    /// The pinned task list's own scrolling, and the task it last followed.
    plan_dock_scroll: gpui::ScrollHandle,
    plan_dock_focus: std::cell::Cell<Option<usize>>,
    /// What the live task list animates (rows entering, checks popping,
    /// "Plan updated"); noted while it is drawn.
    /// One per list (keyed by its place in the transcript).
    plan_motion: std::cell::RefCell<HashMap<usize, plan_card::PlanMotion>>,
    /// The chat's working folder (its worktree, when it has one): file
    /// cards name folders relative to it.
    folder: Option<PathBuf>,
    player: Option<Entity<media::Player>>,
    cinema: bool,
    /// The files each finished turn touched, by the turn's message id
    /// (filled with the rows).
    turn_files: HashMap<String, Vec<crate::file_cards::FileCard>>,
    /// Message actions: hover rows, rewind, edit, find (see [`message_actions`]).
    actions: message_actions::MessageActions,
    /// The composer's `/` menu and `@` picker.
    menus: composer_menu::ComposerMenus,
    /// The videos beside this chat: who knows of them, and what was said last.
    videos: Option<AsksBeside>,
    beside: Option<crate::videos::Beside>,
    /// "Check again" was pressed and the host has not answered yet.
    provider_checking: bool,
    _subscriptions: Vec<Subscription>,
}

/// Says what is open beside a chat.
type AsksBeside = std::rc::Rc<dyn Fn(&gpui::App) -> Option<crate::videos::Beside>>;

impl EventEmitter<ChatViewEvent> for ChatView {}

impl Focusable for ChatView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl ChatView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Reply…", cx);
            input.set_image_paste(true);
            input.set_spell_check(true);
            input
        });
        let search = cx.new(|cx| {
            let mut search = TextInput::new(cx);
            search.set_placeholder("Search models…", cx);
            search.set_max_lines(1, cx);
            search
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                TextInputEvent::Submit(text) => this.submit(text, window, cx),
                TextInputEvent::Changed => {
                    this.sync_menus(cx);
                    this.sync_suggestion(cx);
                    cx.notify();
                }
                TextInputEvent::PasteImage { format, bytes } => {
                    if !this.compact && !this.read_only {
                        this.paste_image(*format, bytes, cx);
                    }
                }
            }),
            cx.subscribe(&search, |this, _, event, cx| {
                if *event == TextInputEvent::Changed {
                    this.search_changed(cx);
                }
            }),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
        ];

        let list_state = ListState::new(0, ListAlignment::Top, px(1000.));
        let user_scrolled = Rc::new(Cell::new(false));
        let flag = user_scrolled.clone();
        list_state.set_scroll_handler(move |_, _, _| flag.set(true));

        Self {
            transcript: Transcript::default(),
            earlier: earlier::Earlier::default(),
            chat_name: SharedString::default(),
            project_name: SharedString::default(),
            agent_name: SharedString::default(),
            branch: None,
            closable: false,
            highlighted: false,
            quiet: false,
            dimmed: false,
            pinned: false,
            header_drag: None,
            show_header: true,
            spoken_captions: false,
            compact: false,
            forks: true,
            bottom_corners: (px(0.), px(0.)),
            top_corners: (px(0.), px(0.)),
            float_gap: false,
            home_size: Rc::new(Cell::new((0., 0.))),
            composer_w: Rc::new(Cell::new(0.)),
            composer_block_h: Rc::new(Cell::new(0.)),
            pane_h: Rc::new(Cell::new(0.)),
            input,
            list_state,
            glide: Glide::default(),
            rows: Vec::new(),
            item_rows: Vec::new(),
            split: HashSet::new(),
            scrollbar_drag: None,
            scrollbar: Rc::new(Cell::new(None)),
            transcript_hovered: false,
            transcript_w: 0.,
            measured_width: Rc::new(Cell::new(0.)),
            composer_at: Default::default(),
            sign_at: Default::default(),
            local_arrived: None,
            image_jobs: HashMap::new(),
            following: true,
            user_scrolled,
            expanded: HashSet::new(),
            markdown: HashMap::new(),
            thinking_times: HashMap::new(),
            born: HashMap::new(),
            born_epoch: 0,
            ticker: None,
            demo_stream: None,
            clock: TurnClock::default(),
            spans: Vec::new(),
            dividers: Vec::new(),
            queue: SendQueue::default(),
            status_line: cx.new(|_| StatusLine::new()),
            live_task: None,
            session_open: false,
            list_view: None,
            home: false,
            live: false,
            limits: crate::limits::ChatLimits::default(),
            limits_open: false,
            limits_demo: false,
            limits_focus: cx.focus_handle(),
            file_menu: None,
            title_menu_open: false,
            attach_menu_open: false,
            rename: None,
            rename_subscription: None,
            widget_errors: HashMap::new(),
            widget_tick: None,
            widget_edit: None,
            placeholder_busy: None,
            can_steer: false,
            steer_demo: false,
            utc_offset: chrono::Local::now().offset().local_minus_utc() as i64,
            picker: PickerState::default(),
            picker_open: false,
            mode_menu_open: false,
            mode_highlight: 0,
            search,
            picker_scroll: ScrollHandle::new(),
            account_adders: Vec::new(),
            new_account: None,
            submit_requested: false,
            compose_only: false,
            mode_focus: cx.focus_handle(),
            dismissed: None,
            mic: None,
            dictation: dictation::Dictation::default(),
            read_only: false,
            attachments: Vec::new(),
            question_ui: None,
            plan_ui: None,
            focus_input_next: false,
            qp: qp::Quality::new(cx),
            plan_dock_folded: false,
            plan_dock_scroll: gpui::ScrollHandle::new(),
            plan_dock_focus: std::cell::Cell::new(None),
            plan_motion: std::cell::RefCell::default(),
            folder: None,
            player: None,
            cinema: false,
            turn_files: HashMap::new(),
            actions: message_actions::MessageActions::default(),
            menus: composer_menu::ComposerMenus::default(),
            videos: None,
            beside: None,
            provider_checking: false,
            _subscriptions: subscriptions,
        }
    }

    /// The agent CLIs the composer's model picker offers.
    pub fn set_providers(&mut self, providers: Vec<ProviderOption>, cx: &mut Context<Self>) {
        self.picker.set_providers(providers);
        // The host looked again (it sends the providers after every look).
        self.provider_checking = false;
        cx.notify();
    }

    /// The provider, model, effort and permission mode the composer shows.
    /// The model and mode controls appear once this is set.
    pub fn set_choice(&mut self, choice: ComposerChoice, cx: &mut Context<Self>) {
        self.picker.set_choice(choice);
        cx.notify();
    }

    /// The composer's current choice, if set.
    pub fn choice(&self) -> Option<&ComposerChoice> {
        self.picker.choice()
    }

    /// True once a chat has started. Every provider stays pickable; the
    /// picker notes that a new provider picks the chat up with a summary.
    /// Opens a local file link of a reply in the side view (like a file card).
    fn local_link_opener(cx: &mut Context<Self>) -> crate::markdown::LocalLinkFn {
        let view = cx.entity().downgrade();
        std::rc::Rc::new(move |url: String, position, cx: &mut App| {
            if let Some(position) = position {
                let _ = view.update(cx, |this, cx| {
                    this.file_menu = Some((url, position));
                    cx.notify();
                });
                return;
            }
            let card = Self::link_card(url);
            let _ = view.update(cx, |this, cx| {
                // InteractiveText also receives mouse-up on a context click.
                if this.file_menu.is_none() {
                    let path = crate::file_cards::resolve_path(&card.path, this.folder.as_deref());
                    if path.is_dir() && !bhippi_protocol::hands_tied() {
                        #[cfg(windows)]
                        let app = "explorer.exe";
                        #[cfg(target_os = "macos")]
                        let app = "open";
                        #[cfg(not(any(windows, target_os = "macos")))]
                        let app = "xdg-open";
                        if std::process::Command::new(app).arg(&path).spawn().is_ok() {
                            return;
                        }
                    }
                    cx.emit(ChatViewEvent::OpenFile(card));
                }
            });
        })
    }

    fn link_card(url: String) -> crate::file_cards::FileCard {
        crate::file_cards::FileCard {
            path: url,
            action: crate::file_cards::FileAction::Created,
            counts: None,
            lines: Vec::new(),
            proposed: false,
        }
    }

    fn file_link_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, position) = self.file_menu.as_ref()?;
        let hover = theme.bg_hover;
        let menu = div()
            .id("chat-file-menu")
            .flex()
            .flex_col()
            .w(px(180.))
            .p_1()
            .bg(theme.panel)
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.file_menu = None;
                cx.notify();
            }))
            .children(
                [
                    (Icon::FileText, "Open", 0),
                    (Icon::FolderOpen, "Show in Folder", 1),
                    (Icon::Download, "Save As…", 2),
                ]
                .into_iter()
                // A copy can only be made of a file that is on this PC.
                .filter(|(_, _, action)| {
                    *action != 2
                        || crate::file_cards::resolve_path(path, self.folder.as_deref()).is_file()
                })
                .map(|(symbol, label, action)| {
                    let reveal = action == 1;
                    let path = path.clone();
                    div()
                        .id(label)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .h(px(30.))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text)
                        .hover(move |s| s.bg(hover))
                        .child(icon(symbol).size(px(15.)).text_color(theme.text_muted))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.file_menu = None;
                            if action == 2 {
                                let full =
                                    crate::file_cards::resolve_path(&path, this.folder.as_deref());
                                let saving = crate::save_as::save_copy(full, cx);
                                cx.spawn(async move |this, cx| {
                                    if let Some(Err(why)) = saving.await {
                                        let _ = this.update(cx, |_, cx| {
                                            cx.emit(ChatViewEvent::Notice(why));
                                        });
                                    }
                                })
                                .detach();
                            } else if reveal {
                                // In full, from the folder this chat shows
                                // it from: the host finds the same file.
                                let full =
                                    crate::file_cards::resolve_path(&path, this.folder.as_deref());
                                cx.emit(ChatViewEvent::RevealFile(
                                    full.to_string_lossy().into_owned(),
                                ));
                            } else {
                                cx.emit(ChatViewEvent::OpenFile(Self::link_card(path.clone())));
                            }
                            cx.notify();
                        }))
                }),
            );
        Some(
            div()
                .absolute()
                .size_0()
                .child(
                    crate::layer(
                        gpui::anchored()
                            .position(*position)
                            .snap_to_window_with_margin(px(8.))
                            .child(menu),
                    )
                    .with_priority(4),
                )
                .into_any_element(),
        )
    }

    /// The user's favourite models (keys from [`crate::favorite_key`]),
    /// starred and listed first in the picker.
    pub fn set_favorite_models(&mut self, keys: Vec<String>, cx: &mut Context<Self>) {
        self.picker.set_favorites(keys);
        cx.notify();
    }

    pub fn set_chat_started(&mut self, started: bool, cx: &mut Context<Self>) {
        self.picker.set_started(started);
        cx.notify();
    }

    pub fn set_header(
        &mut self,
        chat_name: impl Into<SharedString>,
        project_name: impl Into<SharedString>,
        agent_name: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.chat_name = chat_name.into();
        self.project_name = project_name.into();
        self.agent_name = agent_name.into();
        cx.notify();
    }

    /// Shows or hides the header row. A host whose title bar already names
    /// the chat hides it; split panes show it to tell the chats apart.
    pub fn set_header_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.show_header != visible {
            self.show_header = visible;
            cx.notify();
        }
    }

    /// Replies' spoken lines (`<say>…</say>`) show as a caption quote above
    /// the answer (the Orchestrator's chat).
    pub fn set_spoken_captions(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.spoken_captions != on {
            self.spoken_captions = on;
            self.markdown.clear();
            cx.notify();
        }
    }

    /// The compact look for a small host (see the field).
    /// Hides the composer (a subagent's steps, which cannot be replied to).
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        self.sync_image_paste(cx);
        cx.notify();
    }

    /// Whether a message can be forked into a new chat.
    pub fn set_forks(&mut self, forks: bool, cx: &mut Context<Self>) {
        self.forks = forks;
        cx.notify();
    }

    pub fn set_compact(&mut self, compact: bool, cx: &mut Context<Self>) {
        if self.compact != compact {
            self.compact = compact;
            self.sync_image_paste(cx);
            cx.notify();
        }
    }

    /// Pasted pictures are attached only where the composer shows them.
    fn sync_image_paste(&mut self, cx: &mut Context<Self>) {
        let on = !self.compact && !self.read_only;
        self.input.update(cx, |input, _| input.set_image_paste(on));
    }

    /// Turns the composer's mic on (`Some(listening)`): pressing it emits
    /// [`ChatViewEvent::Mic`]. `None` shows it as coming soon.
    pub fn set_mic(&mut self, mic: Option<bool>, cx: &mut Context<Self>) {
        if self.mic != mic {
            self.mic = mic;
            cx.notify();
        }
    }

    /// Rounds the view's bottom corners to sit inside a rounded window frame.
    pub fn set_bottom_corners(&mut self, left: Pixels, right: Pixels, cx: &mut Context<Self>) {
        if self.bottom_corners != (left, right) {
            self.bottom_corners = (left, right);
            cx.notify();
        }
    }

    /// Rounds the view's top corners to sit inside the rounded working surface.
    pub fn set_top_corners(&mut self, left: Pixels, right: Pixels, cx: &mut Context<Self>) {
        if self.top_corners != (left, right) {
            self.top_corners = (left, right);
            cx.notify();
        }
    }

    /// Keeps the composer clear of the host's floating Orchestrator button
    /// (see the field).
    pub fn set_float_gap(&mut self, gap: bool, cx: &mut Context<Self>) {
        if self.float_gap != gap {
            self.float_gap = gap;
            cx.notify();
        }
    }

    /// Pane chrome for split layouts: a close button and a focus highlight.
    pub fn set_pane_chrome(&mut self, closable: bool, highlighted: bool, cx: &mut Context<Self>) {
        if (self.closable, self.highlighted) != (closable, highlighted) {
            self.closable = closable;
            self.highlighted = highlighted;
            cx.notify();
        }
    }

    /// Lets the header be dragged (to dock the pane elsewhere), carrying `drag`.
    pub fn set_header_drag(
        &mut self,
        drag: Option<crate::dock_drag::ChatDrag>,
        cx: &mut Context<Self>,
    ) {
        if self.header_drag != drag {
            self.header_drag = drag;
            cx.notify();
        }
    }

    /// The chat's working folder (its worktree, when it has one), so file
    /// cards name folders relative to it.
    pub fn set_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.folder != folder {
            self.folder = folder;
            cx.notify();
        }
    }

    /// The files the finished turns created or changed, oldest turn first.
    pub fn changed_files(&self) -> Vec<crate::file_cards::FileCard> {
        self.spans
            .iter()
            .filter_map(|span| self.turn_files.get(&span.message_id))
            .flatten()
            .cloned()
            .collect()
    }

    pub fn set_branch(&mut self, branch: Option<SharedString>, cx: &mut Context<Self>) {
        if self.branch != branch {
            self.branch = branch;
            cx.notify();
        }
    }

    /// Replaces the transcript, e.g. when switching chats.
    pub fn load(&mut self, events: Vec<AgentEvent>, cx: &mut Context<Self>) {
        self.load_timed(events.into_iter().map(|event| (event, None)).collect(), cx);
    }

    /// Replaces the transcript with events and the time each was stored
    /// (Unix ms), so turns show how long they took and time dividers.
    pub fn load_timed(&mut self, events: Vec<(AgentEvent, Option<i64>)>, cx: &mut Context<Self>) {
        self.player = None;
        self.cinema = false;
        self.image_jobs.clear();
        // What a rewind took back is not shown.
        let events = bhippi_protocol::visible_by(events, |(event, _)| event);
        // Nor what an agent cleared, until the user asks for it. The user's
        // own `/clear` left nothing to show.
        let erased = events.iter().rev().find_map(|(event, _)| match event {
            AgentEvent::ConversationCleared { erased } => Some(*erased),
            _ => None,
        });
        let erased = erased.unwrap_or(false);
        let said = events.len();
        let events = bhippi_protocol::since_last_clear_by(events, |(event, _)| event);
        self.earlier =
            earlier::Earlier { more: events.len() < said && !erased, ..Default::default() };
        self.queue.clear();
        self.qp.loaded();
        self.live = false;
        self.fill(events, cx);
    }

    /// Draws these events from scratch, at the end of the conversation.
    fn fill(&mut self, events: Vec<(AgentEvent, Option<i64>)>, cx: &mut Context<Self>) {
        self.clock = TurnClock::default();
        self.reset_actions();
        for (event, at) in &events {
            self.clock.apply(event, *at);
            self.track_image_job(event, *at);
            self.observe_actions(event, *at, cx);
        }
        self.transcript = Transcript::from_events(events.iter().map(|(event, _)| event));
        self.following = true;
        self.expanded.clear();
        self.markdown.clear();
        self.split.clear();
        // Stored times say how long each thinking block took.
        let now = Instant::now();
        self.thinking_times = turns::thinking_spans(&events)
            .into_iter()
            .map(|(id, ms)| (id, (now, Some(Duration::from_millis(ms)))))
            .collect();
        self.rows.clear();
        self.item_rows.clear();
        self.turn_files.clear();
        self.rebuild_rows(0);
        self.list_state.reset(self.rows.len());
        self.born.clear();
        self.born_epoch += 1;
        self.question_ui = None;
        self.sync_question(cx);
        self.plan_ui = None;
        self.sync_plan_review(cx);
        self.sync_ticker(cx);
        self.sync_live(cx);
        cx.notify();
    }

    /// Applies one live event.
    pub fn push(&mut self, event: &AgentEvent, cx: &mut Context<Self>) {
        self.apply_at(event, Some(bhippi_protocol::now_ms()), cx);
    }

    /// Applies one event seen at `at_ms` (Unix ms).
    fn apply_at(&mut self, event: &AgentEvent, at_ms: Option<i64>, cx: &mut Context<Self>) {
        // `/clear`: the chat empties. What an agent cleared can still be
        // shown again; the user's own `/clear` deleted it.
        if let AgentEvent::ConversationCleared { erased } = event {
            let more = !erased && (!self.transcript.is_empty() || self.earlier.more);
            self.load_timed(Vec::new(), cx);
            self.earlier.more = more;
            return;
        }
        let was_busy = self.busy();
        self.clock.apply(event, at_ms);
        self.track_image_job(event, at_ms);
        match event {
            AgentEvent::SessionReady { .. }
            | AgentEvent::Status {
                status: ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Done,
            } => self.live = true,
            AgentEvent::Status { status: ChatStatus::Error } => self.live = false,
            AgentEvent::Error { fatal: true, .. } => self.live = false,
            AgentEvent::UserMessage { .. } => self.queue.user_message_seen(),
            _ => {}
        }
        // A turn starting or ending folds or unfolds the last two turns.
        let turn_change = matches!(
            event,
            AgentEvent::UserMessage { .. } | AgentEvent::Status { .. } | AgentEvent::Error { .. }
        );
        let thought = self.track_thinking(event).map(|ix| self.anchor(ix));
        let mut first = thought.map(|ix| (ix, 0));
        if turn_change && let Some(ix) = self.spans.iter().rev().take(2).map(|s| s.user_ix).min() {
            first = Some(first.map_or((ix, 0), |f| f.min((ix, 0))));
        }
        if let AgentEvent::MessageDelta { message_id, .. } = event {
            crate::render_stats::count("delta");
            self.split.insert(message_id.clone());
        }
        let len_before = self.transcript.len();
        let applied = self.transcript.apply(event);
        // New items fade in; old entries are let go once they finished.
        if self.transcript.len() > len_before {
            let now = Instant::now();
            self.born.retain(|_, at| at.elapsed() < APPEAR);
            for ix in len_before..self.transcript.len() {
                self.born.insert(ix, now);
            }
        }
        // A step group that was hidden while it ran (the live line said
        // what it did) fades in as its summary when its step ends.
        let ended = match event {
            AgentEvent::ToolEnd { .. } => applied.map(|ix| self.anchor(ix)),
            _ => thought,
        };
        if let Some(start) = ended
            && let Some(group) = activity::group_at(self.transcript.items(), start)
            && !self.group_running(group)
            && group_key(self.transcript.items(), start)
                .is_some_and(|key| !self.expanded.contains(&key))
        {
            self.born.insert(start, Instant::now());
        }
        if let Some(changed) = applied {
            // A live message only changes from its unfinished tail on.
            let blocks = self.update_split_markdown(changed).unwrap_or(0);
            // A tool call changes its group's summary line, drawn at the group's start.
            let changed = match activity::group_at(self.transcript.items(), changed) {
                Some(group) => (group.start, 0),
                None => (changed, blocks),
            };
            first = Some(first.map_or(changed, |ended| ended.min(changed)));
        }
        if let Some((item, block)) = first {
            self.remeasure_from(item, block);
        }
        if matches!(event, AgentEvent::UserMessage { .. }) {
            self.following = true;
        }
        if matches!(
            event,
            AgentEvent::Status { .. }
                | AgentEvent::TaskStarted { .. }
                | AgentEvent::TaskEnded { .. }
        ) {
            self.sync_ticker(cx);
        }
        // The turn ended: the next queued message goes out by itself.
        if was_busy && !self.busy() {
            let ok = self.transcript.status() != ChatStatus::Error;
            if let Some(message) = self.queue.turn_ended(ok) {
                emit_send(message.text, message.files, cx);
            }
        }
        if matches!(
            event,
            AgentEvent::Question { .. }
                | AgentEvent::QuestionAnswered { .. }
                | AgentEvent::PlanApproval { .. }
                | AgentEvent::PlanDecided { .. }
                | AgentEvent::Status { .. }
                | AgentEvent::ToolEnd { .. }
        ) {
            self.sync_question(cx);
            self.sync_plan_review(cx);
        }
        self.observe_actions(event, at_ms, cx);
        self.sync_live(cx);
        cx.notify();
    }

    /// See the field: the host keeps this in step with the core.
    pub fn set_session_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.session_open != open {
            self.session_open = open;
            self.sync_live(cx);
            self.sync_ticker(cx);
            cx.notify();
        }
    }

    /// No turn runs but background tasks still do (the live line says so).
    pub fn background_working(&self) -> bool {
        self.live_task.is_some()
    }

    /// Whether a turn is under way (running, queued, or waiting for the user).
    pub fn busy(&self) -> bool {
        is_busy(self.transcript.status())
    }

    /// The live status line and the composer's placeholder follow the chat.
    fn sync_live(&mut self, cx: &mut Context<Self>) {
        let live =
            turns::live_status(self.transcript.items(), self.transcript.status()).map(|live| {
                // Claude's own label for the step; else what its task list
                // says it is doing ("Running the tests").
                turns::with_agent_words(
                    live,
                    self.transcript.activity().or(self.transcript.active_task()),
                    self.transcript.thinking_tokens(),
                )
            });
        // "Quality pass 2 of 6 · Detail · Editing hook.rs" while a pass runs.
        let live = live.map(|live| self.with_pass(live));
        // The turn's start; else the line's own (kept so the clock never
        // jumps); else now.
        let started = live.as_ref().map(|_| {
            self.clock
                .last()
                .filter(|t| !t.ended)
                .and_then(|t| t.start_ms)
                .or_else(|| self.status_line.read(cx).started_ms())
                .unwrap_or_else(bhippi_protocol::now_ms)
        });
        let mut tokens = self.transcript.usage().and_then(|u| u.total_tokens());
        let mut expandable = self.live_group().is_some();
        // No turn runs but background tasks still do (a build, a subagent):
        // the line says so and keeps moving, so the chat never looks idle.
        self.live_task = None;
        let (live, started) = match live {
            Some(live) => (Some(live), started),
            None if self.live || self.session_open => {
                let running = self
                    .transcript
                    .tasks()
                    .iter()
                    .filter(|t| t.state == TaskState::Running)
                    .map(|t| (t.task_id.as_str(), t.description.as_str(), t.started_at_ms));
                match turns::tasks_live(running) {
                    Some((live, at, task_id)) => {
                        self.live_task = Some(task_id);
                        tokens = None;
                        expandable = true;
                        let at = at
                            .or_else(|| self.status_line.read(cx).started_ms())
                            .unwrap_or_else(bhippi_protocol::now_ms);
                        (Some(live), Some(at))
                    }
                    None => (None, None),
                }
            }
            None => (None, None),
        };
        // Nor does it look idle between two quality passes.
        let (live, started) = match self.between_passes(live.as_ref()) {
            Some((passes, since)) if !self.busy() => {
                tokens = None;
                if self.qp.reviewer().is_some() {
                    self.live_task = None;
                    expandable = true;
                }
                (Some(passes), Some(since))
            }
            _ => (live, started),
        };
        self.status_line.update(cx, |line, cx| {
            line.set(live, started, tokens, cx);
            line.set_expandable(expandable, cx);
        });
        self.sync_placeholder(cx);
    }

    /// Fills the view with a made-up state for the smoke run's screenshots
    /// (in memory only: nothing is sent or stored).
    /// The smoke run's file-card turn (created `todo.md`, edited two files)
    /// on files in `dir`. In memory only: nothing is sent or stored.
    pub fn demo_files(&mut self, dir: &str, cx: &mut Context<Self>) {
        let events = demo::files_turn(bhippi_protocol::now_ms(), dir);
        self.load_timed(events.into_iter().map(|(e, at)| (e, Some(at))).collect(), cx);
    }

    /// The files [`Self::demo_files`] works on: path in the folder, the text
    /// before the turn (`None`: created by it) and after it.
    pub fn demo_file_texts() -> &'static [(&'static str, Option<&'static str>, &'static str)] {
        demo::FILES
    }

    pub fn demo(&mut self, demo: ChatDemo, window: &mut Window, cx: &mut Context<Self>) {
        use bhippi_protocol::{ToolKind as K, now_ms};
        let now = now_ms();
        let user = |id: &str, text: &str| AgentEvent::UserMessage {
            message_id: id.into(),
            text: text.into(),
            files: Vec::new(),
        };
        let status = |status| AgentEvent::Status { status };
        let tool = |id: &str, kind, title: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind,
            title: title.into(),
            input: None,
        };
        let done =
            |id: &str| AgentEvent::ToolEnd { tool_call_id: id.into(), ok: true, output: None };
        let min = 60_000;
        let earlier = vec![
            (user("d-u1", "Tidy up the settings page: group the rows into cards."), now - 42 * min),
            (status(ChatStatus::Running), now - 42 * min),
            (
                AgentEvent::ThinkingDelta {
                    message_id: "d-t1".into(),
                    text: "Looking at how the page is built.".into(),
                },
                now - 42 * min + 2_000,
            ),
            (tool("d-r1", K::Read, "app/src/shell/settings.rs"), now - 42 * min + 4_000),
            (done("d-r1"), now - 42 * min + 5_000),
            (tool("d-e1", K::Edit, "app/src/shell/settings.rs"), now - 42 * min + 9_000),
            (done("d-e1"), now - 42 * min + 20_000),
            (
                AgentEvent::MessageDone {
                    message_id: "d-a1".into(),
                    text: "Done. The rows now sit in **section cards** with a header card on top."
                        .into(),
                },
                now - 42 * min + 45_000,
            ),
            (status(ChatStatus::Done), now - 42 * min + 46_000),
        ];
        let mut events = Vec::new();
        match demo {
            ChatDemo::Home | ChatDemo::HomeDraft | ChatDemo::LocalHome => {}
            ChatDemo::QuestionLong => {
                events.extend(earlier);
                events.extend(demo::long_question(now));
            }
            ChatDemo::Question => {
                use bhippi_protocol::{Question, QuestionOption};
                let option = |label: &str, description: &str| QuestionOption {
                    label: label.into(),
                    description: description.into(),
                };
                events.extend(earlier);
                events.extend([
                    (user("d-u2", "Add date parsing to the importer."), now - 30_000),
                    (status(ChatStatus::Running), now - 30_000),
                    (tool("d-r2", K::Read, "crates/importer/Cargo.toml"), now - 26_000),
                    (done("d-r2"), now - 25_000),
                    (
                        AgentEvent::Question {
                            question_id: "d-q1".into(),
                            tool_call_id: None,
                            questions: vec![
                                Question {
                                    id: "lib".into(),
                                    header: "Library".into(),
                                    question: "Which library should parse the dates?".into(),
                                    options: vec![
                                        option("chrono", "Full-featured, time zones included"),
                                        option("time", "Smaller and faster to build"),
                                        option("jiff", "Newest, careful about time zones"),
                                    ],
                                    multi_select: false,
                                    allow_other: true,
                                },
                                Question {
                                    id: "checks".into(),
                                    header: "Checks".into(),
                                    question: "What should run when it is done?".into(),
                                    options: vec![
                                        option("Tests", "cargo test for the importer"),
                                        option("Lints", "cargo clippy, warnings as errors"),
                                    ],
                                    multi_select: true,
                                    allow_other: true,
                                },
                            ],
                        },
                        now - 20_000,
                    ),
                    (status(ChatStatus::Waiting), now - 20_000),
                ]);
            }
            ChatDemo::Attachments
            | ChatDemo::SlashMenu
            | ChatDemo::MentionPicker
            | ChatDemo::LocalLoading
            | ChatDemo::LocalArriving
            | ChatDemo::LocalMissing => events.extend(earlier),
            ChatDemo::Activity => {
                events.extend(earlier);
                events.extend(demo::running_turn(now));
            }
            ChatDemo::Steps => {
                events.extend(earlier);
                events.extend(demo::finished_turn(now));
            }
            ChatDemo::AppsHeadless => events.extend(demo::apps_turn(now)),
            ChatDemo::Permissions => events.extend(demo::permissions_turn(now)),
            ChatDemo::ComputerStopped => events.extend(demo::computer_stopped_turn(now)),
            ChatDemo::HarnessNotices => events.extend(demo::harness_turns(now)),
            ChatDemo::Widgets => events.extend(demo::widget_turns(now, false)),
            ChatDemo::WidgetTimer => events.extend(demo::widget_turns(now, true)),
            ChatDemo::ImageGenerating => events.extend(demo::image_turn(now, 1)),
            ChatDemo::ImagesGenerating => events.extend(demo::image_turn(now, 4)),
            ChatDemo::ComputerAllowed => {
                events.extend(demo::computer_stopped_turn(now));
                events.push((AgentEvent::ComputerAllowed, now));
            }
            ChatDemo::Tasks => {
                events.extend(earlier);
                events.extend(demo::tasks_turn(now));
            }
            ChatDemo::Rich => events.extend(demo::rich_turns(now)),
            ChatDemo::PlanCard => {
                events.extend(earlier);
                events.extend(demo::plan_turn(now));
            }
            ChatDemo::StreamingTable => {
                events.extend(earlier);
                events.extend([
                    (user("d-u2", "Which model sources can the loader read?"), now - 3_000),
                    (status(ChatStatus::Running), now - 3_000),
                ]);
            }
            ChatDemo::WideTable => {
                events.extend(earlier);
                events.extend([
                    (user("d-u2", "Which model files does the studio use?"), now - 60_000),
                    (status(ChatStatus::Running), now - 60_000),
                    (
                        AgentEvent::MessageDone {
                            message_id: "d-a2".into(),
                            text: demo::WIDE_TABLE_REPLY.into(),
                        },
                        now - 20_000,
                    ),
                    (status(ChatStatus::Done), now - 20_000),
                ]);
            }
            ChatDemo::PlanLive => events.extend(demo::plan_live_turn(now)),
            ChatDemo::Qp(shot) => events.extend(shot.turns(now)),
            ChatDemo::Landing => events.extend(demo::landing_turns(now)),
            ChatDemo::MessageActions
            | ChatDemo::RewindMenu
            | ChatDemo::RewindConfirm
            | ChatDemo::EditMessage
            | ChatDemo::ReplyActions => {
                events.extend(earlier);
                events.extend(demo::actions_turn(now, demo == ChatDemo::ReplyActions));
            }
            ChatDemo::Working
            | ChatDemo::Queue
            | ChatDemo::Limits
            | ChatDemo::LocalWorking
            | ChatDemo::LongDraft => {
                events.extend(earlier);
                events.extend([
                    (user("d-u2", "Now run the tests and fix anything that fails."), now - 46_000),
                    (status(ChatStatus::Running), now - 46_000),
                    (tool("d-b2", K::Bash, "cargo test -p bhippi-ui"), now - 40_000),
                    (done("d-b2"), now - 20_000),
                    (tool("d-e2", K::Edit, "crates/bhippi-ui/src/chat_view.rs"), now - 4_000),
                    (
                        AgentEvent::Usage {
                            input_tokens: Some(98_000),
                            output_tokens: Some(4_200),
                            cache_tokens: None,
                            cost_usd: None,
                            context_used: Some(102_000),
                            context_limit: Some(200_000),
                        },
                        now - 3_000,
                    ),
                ]);
            }
            ChatDemo::Failed => {
                events.extend(earlier);
                events.extend([
                    (user("d-u2", "HI"), now - 2 * min),
                    (status(ChatStatus::Running), now - 2 * min),
                    (
                        AgentEvent::Error {
                            message: "The agent's connection closed unexpectedly".into(),
                            fatal: true,
                        },
                        now - 2 * min + 45_000,
                    ),
                    (status(ChatStatus::Error), now - 2 * min + 46_000),
                ]);
            }
        }
        self.load_timed(events.into_iter().map(|(e, at)| (e, Some(at))).collect(), cx);
        let actions = match demo {
            ChatDemo::MessageActions => Some(ActionsDemo::Hover),
            ChatDemo::RewindMenu => Some(ActionsDemo::RewindMenu),
            ChatDemo::RewindConfirm => Some(ActionsDemo::Confirm),
            ChatDemo::EditMessage => Some(ActionsDemo::Edit),
            ChatDemo::ReplyActions => Some(ActionsDemo::Assistant),
            _ => None,
        };
        if let Some(actions) = actions {
            self.demo_actions(actions, window, cx);
        }
        if matches!(
            demo,
            ChatDemo::Working
                | ChatDemo::Queue
                | ChatDemo::Limits
                | ChatDemo::LocalWorking
                | ChatDemo::Question
                | ChatDemo::QuestionLong
                | ChatDemo::LongDraft
                | ChatDemo::Activity
                | ChatDemo::Tasks
                | ChatDemo::PlanCard
                | ChatDemo::PlanLive
                | ChatDemo::Qp(_)
        ) {
            self.live = true;
        }
        if let ChatDemo::Qp(shot) = demo {
            self.demo_qp(shot.view(now), cx);
            if shot == demo::QpShot::Menu {
                self.open_qp_menu(window, cx);
            }
        }
        if matches!(
            demo,
            ChatDemo::Activity | ChatDemo::Tasks | ChatDemo::PlanLive | ChatDemo::Qp(_)
        ) {
            // As with Claude Code: Enter goes into the running turn.
            self.can_steer = true;
            self.steer_demo = true;
            self.placeholder_busy = None;
        }
        if demo == ChatDemo::Permissions {
            // Answered the ways a user answers (the third by Bypass).
            self.transcript.resolve_approval("p-1", ApprovalDecision::AllowOnce);
            self.transcript.resolve_approval("p-2", ApprovalDecision::AllowAlways);
            self.rows.clear();
            self.item_rows.clear();
            self.rebuild_rows(0);
            self.list_state.reset(self.rows.len());
        }
        if demo == ChatDemo::Landing {
            // The failed check opened to its rows.
            if let Some(ix) = self
                .transcript
                .items()
                .iter()
                .position(|i| matches!(i, TranscriptItem::Landing(l) if !l.ok))
            {
                self.expanded.insert(format!("landing-{ix}"));
            }
            self.rows.clear();
            self.item_rows.clear();
            self.rebuild_rows(0);
            self.list_state.reset(self.rows.len());
        }
        if matches!(demo, ChatDemo::Steps | ChatDemo::AppsHeadless) {
            self.expanded.extend(if demo == ChatDemo::Steps {
                demo::finished_open_keys()
            } else {
                demo::apps_open_keys()
            });
            self.rows.clear();
            self.item_rows.clear();
            self.rebuild_rows(0);
            self.list_state.reset(self.rows.len());
        }
        if demo == ChatDemo::Question
            && let Some(ui) = self.question_ui.as_mut()
        {
            ui.picks.toggle(0, question::RowKind::Option(0));
            ui.picks.toggle(1, question::RowKind::Option(0));
            ui.picks.toggle(1, question::RowKind::Option(1));
            ui.picks.cursor = 1;
        }
        if demo == ChatDemo::HomeDraft {
            self.input.update(cx, |input, cx| {
                input.set_text(
                    concat!(
                        "Tidy up the settings page: group the rows into cards with a header ",
                        "card on top, keep every label on one line at narrow widths, then ",
                        "check the Terminal and Git pages still match the others.\n",
                        "Run the smoke screenshots for each page when you are done.\n",
                        "Then write a short summary of what changed.",
                    ),
                    cx,
                )
            });
        }
        if demo == ChatDemo::Attachments {
            self.attachments = demo_attachments();
            self.input.update(cx, |input, cx| {
                input.set_text("Here is the screenshot and the log from the failed run.", cx)
            });
        }
        let local = match demo {
            ChatDemo::LocalHome | ChatDemo::LocalLoading | ChatDemo::LocalArriving => {
                Some(LocalPhase::Loading)
            }
            ChatDemo::LocalWorking => Some(LocalPhase::Ready),
            ChatDemo::LocalMissing => Some(LocalPhase::Missing),
            _ => None,
        };
        if let Some(phase) = local {
            let works = phase == LocalPhase::Ready;
            self.limits_demo = true;
            self.limits = crate::limits::ChatLimits {
                local: Some(LocalModelState {
                    name: "Qwen4 35B".into(),
                    phase,
                    mode: works.then_some("Hybrid"),
                    context: Some(65_536),
                    used: works.then_some(12_400),
                    reading: works.then_some(312.),
                    writing: works.then_some(18.4),
                    gpu_mib: works.then_some(4_300),
                    size_mib: Some(34_400),
                    makes_room: false,
                    ours: true,
                }),
                ..Default::default()
            };
            if works {
                self.open_limits(window, cx);
            }
            if demo == ChatDemo::LocalArriving {
                self.demo_stream = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1_500)).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(local) = &mut this.limits.local {
                            local.phase = LocalPhase::Ready;
                        }
                        this.note_arrival(cx);
                        cx.notify();
                    });
                }));
            }
        }
        if demo == ChatDemo::Limits {
            let secs = now / 1000;
            let reading =
                |kind: &str, label: &str, pct: f64, resets_in: i64| bhippi_protocol::LimitWindow {
                    kind: kind.into(),
                    label: label.into(),
                    used_pct: pct,
                    resets_at: Some(secs + resets_in),
                };
            self.limits_demo = true;
            self.limits = crate::limits::ChatLimits {
                supported: true,
                snapshot: Some(bhippi_protocol::LimitsSnapshot {
                    agent_id: "claude".into(),
                    plan: Some("Team".into()),
                    windows: vec![
                        reading("five_hour", "5-hour limit", 4.0, 3 * 3600 + 20 * 60),
                        reading("seven_day", "Weekly · all models", 79.0, 31 * 3600),
                    ],
                    updated_at_ms: now - 2 * min,
                }),
                local: None,
                account: Some("Work \u{b7} w\u{2022}\u{2022}\u{2022}@example.com".into()),
            };
            self.sync_live(cx);
            self.open_limits(window, cx);
            cx.notify();
            return;
        }
        if demo == ChatDemo::StreamingTable {
            self.live = true;
            self.demo_stream = Some(cx.spawn(async move |this, cx| {
                // 6 characters every 33 ms: about 30 deltas a second, as a
                // fast agent streams (the reply takes about 12 s).
                let text = demo::STREAMED_TABLE_REPLY;
                let mut at = 0;
                while at < text.len() {
                    cx.background_executor().timer(Duration::from_millis(33)).await;
                    let mut end = (at + 6).min(text.len());
                    while !text.is_char_boundary(end) {
                        end += 1;
                    }
                    let delta = AgentEvent::MessageDelta {
                        message_id: "d-a2".into(),
                        text: text[at..end].to_string(),
                    };
                    at = end;
                    if this.update(cx, |this, cx| this.push(&delta, cx)).is_err() {
                        return;
                    }
                }
                let done = AgentEvent::MessageDone { message_id: "d-a2".into(), text: text.into() };
                this.update(cx, |this, cx| {
                    this.push(&done, cx);
                    this.push(&AgentEvent::Status { status: ChatStatus::Done }, cx);
                })
                .ok();
            }));
        }
        if demo == ChatDemo::LongDraft {
            self.input.update(cx, |input, cx| input.set_text(demo::long_draft(), cx));
        }
        if matches!(demo, ChatDemo::SlashMenu | ChatDemo::MentionPicker) {
            self.focus_input(window, cx);
            self.demo_menus(demo == ChatDemo::MentionPicker, cx);
        }
        if demo == ChatDemo::Queue {
            for text in ["Also update the user guide.", "Then commit it."] {
                self.queue.submit(text, Vec::new(), true);
            }
            self.input.update(cx, |input, cx| input.set_text("and bump the version", cx));
        }
        self.sync_live(cx);
        self.focus_input(window, cx);
        cx.notify();
    }

    /// Whether the chat's agent reads messages sent while its turn runs
    /// (Claude Code, Codex): then Enter sends into the running turn.
    pub fn set_can_steer(&mut self, can_steer: bool, cx: &mut Context<Self>) {
        // A smoke demo keeps the look it was given.
        if self.steer_demo {
            return;
        }
        if self.can_steer != can_steer {
            self.can_steer = can_steer;
            self.sync_placeholder(cx);
            cx.notify();
        }
    }

    /// Enter goes into the running turn (not the bubble's small composer).
    fn steers(&self) -> bool {
        self.can_steer && !self.compact
    }

    fn sync_placeholder(&mut self, cx: &mut Context<Self>) {
        let busy = self.busy();
        let key = (busy, self.steers());
        // Between two quality passes it stays: the next one starts in a moment.
        let near = !busy && self.qp.is_near() && self.live_task.is_none();
        if self.placeholder_busy == Some(key) || (near && self.placeholder_busy.is_some()) {
            return;
        }
        self.placeholder_busy = Some(key);
        let text = if busy && self.steers() {
            STEER_PLACEHOLDER
        } else if busy && !self.compact && self.picker.choice().is_some() {
            QUEUE_ONLY_PLACEHOLDER
        } else if busy {
            BUSY_PLACEHOLDER
        } else if self.is_home() {
            "Ask anything…"
        } else {
            "Reply…"
        };
        self.input.update(cx, |input, cx| input.set_placeholder(text, cx));
    }

    /// Times thinking blocks: one starts with its first delta and ends with
    /// the next event of another kind. Returns the index of a block that just
    /// ended, whose line changes from "Thinking…" to "Thought for Ns".
    fn track_thinking(&mut self, event: &AgentEvent) -> Option<usize> {
        match event {
            AgentEvent::ThinkingDelta { message_id, .. } => {
                self.thinking_times.entry(message_id.clone()).or_insert((Instant::now(), None));
                None
            }
            AgentEvent::Usage { .. }
            | AgentEvent::UsageLimits { .. }
            | AgentEvent::Activity { .. }
            | AgentEvent::ThinkingProgress { .. }
            | AgentEvent::CommandsAvailable { .. }
            | AgentEvent::MessageRead { .. } => None,
            _ => {
                let mut ended = Vec::new();
                for (id, (start, took)) in &mut self.thinking_times {
                    if took.is_none() {
                        *took = Some(start.elapsed());
                        ended.push(id.clone());
                    }
                }
                if ended.is_empty() {
                    return None;
                }
                self.transcript.items().iter().position(|item| {
                    matches!(item, TranscriptItem::Thinking(b) if ended.contains(&b.message_id))
                })
            }
        }
    }

    /// Starts or stops the once-a-second redraw that moves subagents'
    /// elapsed times (the turn's own clock is the status line's).
    fn sync_ticker(&mut self, cx: &mut Context<Self>) {
        let tasks = self.transcript.tasks().iter().any(|t| t.state == TaskState::Running);
        if tasks {
            if self.ticker.is_none() {
                self.ticker = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.ticker = None;
        }
    }

    /// Shows the start of the conversation and stops following new content.
    pub fn scroll_to_top(&mut self, cx: &mut Context<Self>) {
        self.glide.stop();
        self.following = false;
        self.list_state.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        cx.notify();
    }

    /// Scrolls the transcript by `distance` (negative is up) and stops
    /// following new content.
    pub fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        self.following = false;
        self.list_state.scroll_by(distance);
        cx.notify();
    }

    /// Where the transcript is on screen, and the row and pixels at its top
    /// (for the timing run).
    pub fn transcript_place(&self) -> (gpui::Bounds<Pixels>, usize, f32) {
        let top = self.list_state.logical_scroll_top();
        (self.list_state.viewport_bounds(), top.item_ix, f32::from(top.offset_in_item))
    }

    /// Jumps to the newest content and keeps following it.
    pub fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.glide.stop();
        self.following = true;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.load(Vec::new(), cx);
    }

    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    /// What is typed and not sent.
    pub fn draft(&self, cx: &App) -> crate::dictation::Draft {
        self.input.read(cx).draft()
    }

    pub fn set_draft(&mut self, draft: crate::dictation::Draft, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_draft(draft, cx));
    }

    /// A menu over the message box is open.
    pub fn has_popup(&self) -> bool {
        self.picker_open || self.mode_menu_open || self.limits_open || self.qp.menu_open()
    }

    /// Writes words at the caret of the message box, keeping what is there.
    pub fn insert_text(&mut self, words: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let mut draft = input.draft().commit(words);
            if !draft.text[draft.caret..].starts_with(char::is_whitespace) {
                draft.text.insert(draft.caret, ' ');
            }
            draft.caret += 1;
            input.set_draft(draft, cx);
        });
    }

    /// The perf run: selects the message box's text up to there.
    pub fn perf_select(&self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.perf_select(to, window, cx));
    }

    pub fn focus_input(&self, window: &mut Window, cx: &App) {
        window.focus(&self.input.focus_handle(cx));
    }

    /// Expands (or collapses) every finished turn, thinking block, tool
    /// group and tool card.
    pub fn set_all_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.expanded.clear();
        if expanded {
            let items = self.transcript.items();
            let mut keys: Vec<String> = items.iter().filter_map(expand_key).collect();
            keys.extend(
                activity::tool_groups(items)
                    .into_iter()
                    .filter_map(|group| group_key(items, group.start)),
            );
            self.expanded.extend(keys);
        } else {
            self.expanded.extend(self.spans.iter().map(turn_key));
        }
        self.rows.clear();
        self.item_rows.clear();
        self.rebuild_rows(0);
        self.list_state.reset(self.rows.len());
        cx.notify();
    }

    /// Enter (or the send button): runs a Bhippi command typed as
    /// `/name args`; else sends when no turn runs, or queues the message for
    /// after the turn.
    fn submit(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_dictating()
            && self.attachments.is_empty()
            && self.run_typed_command(text, window, cx)
        {
            return;
        }
        self.send_composed(text, window, cx);
    }

    /// Sends (or queues) `text` with the attachments and the files and
    /// folders its `@` mentions name.
    fn send_composed(&mut self, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        // The picked model is still loading: what was typed stays.
        if self.waits_for_model() && !self.busy() {
            return;
        }
        // Enter while dictating: what is shown is sent, and listening stops.
        let dictated;
        let text = if self.is_dictating() {
            self.stop_dictation(crate::dictation::DictationStop::Enter, cx);
            dictated = self.input.read(cx).text().to_string();
            dictated.as_str()
        } else {
            text
        };
        let files = self.outgoing_files(text);
        let typed = text.to_string();
        if !self.hand_over(text, files, cx) {
            return;
        }
        // How the user words things: the next drafts are finished from it.
        crate::suggest::learn(&typed);
        self.attachments.clear();
        self.input.update(cx, |input, cx| input.clear(cx));
    }

    /// Sends a message that was written in another place of the app (notes on
    /// a video). What stands in the message box stays there.
    pub fn send_for_user(&mut self, text: &str, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.hand_over(text, files, cx);
    }

    /// Sends this, or keeps it for after the running turn. False: there was
    /// nothing to send.
    fn hand_over(&mut self, text: &str, files: Vec<PathBuf>, cx: &mut Context<Self>) -> bool {
        match self.queue.submit_as(text, files, self.busy(), self.steers()) {
            ComposerAction::Nothing | ComposerAction::Steer(_) => return false,
            // One press is enough: the agent reads it at once, not after
            // its running steps (no second "Send now").
            ComposerAction::SendNow(text, files) => {
                cx.emit(ChatViewEvent::SendNow { text, files, now: true });
            }
            ComposerAction::Send(text, files) => {
                if self.home && self.transcript.is_empty() {
                    cx.emit(ChatViewEvent::Request(ChatRequest::StartChat(text, files)));
                } else {
                    emit_send(text, files, cx);
                }
            }
            ComposerAction::Queued(_) => {}
        }
        self.following = true;
        cx.notify();
        true
    }

    /// Alt+Enter: keeps the message for after the running turn (a chip
    /// above the composer); sends it when no turn runs.
    fn queue_message(&mut self, _: &QueueMessage, _: &mut Window, cx: &mut Context<Self>) {
        if self.waits_for_model() && !self.busy() {
            return;
        }
        let text = self.input.read(cx).text().to_string();
        let files = self.outgoing_files(&text);
        match self.queue.submit(&text, files, self.busy()) {
            ComposerAction::Nothing => return,
            ComposerAction::Send(text, files) => emit_send(text, files, cx),
            _ => {}
        }
        self.attachments.clear();
        self.input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Ctrl+Enter: into the running turn, to be read at once (the agent
    /// stops waiting for its running steps); a plain send when idle.
    fn send_now_message(&mut self, _: &SendNowMessage, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_string();
        let files = self.outgoing_files(&text);
        if (text.is_empty() && files.is_empty()) || (self.waits_for_model() && !self.busy()) {
            return;
        }
        if self.busy() && self.steers() {
            cx.emit(ChatViewEvent::SendNow { text, files, now: true });
        } else if self.busy() {
            self.queue.submit(&text, files, true);
        } else {
            emit_send(text, files, cx);
        }
        self.attachments.clear();
        self.input.update(cx, |input, cx| input.clear(cx));
        self.following = true;
        cx.notify();
    }

    /// The attachments, then the files and folders `text` mentions with `@`
    /// (so every agent gets them, and the bubble lists them).
    fn outgoing_files(&mut self, text: &str) -> Vec<PathBuf> {
        let mut files = self.attachments.clone();
        for path in self.mentioned(text) {
            if !files.contains(&path) {
                files.push(path);
            }
        }
        files
    }

    /// A queued message's "Send now": into the running turn at once.
    pub(super) fn send_queued_now(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(message) = self.queue.take(id) {
            if self.busy() {
                cx.emit(ChatViewEvent::SendNow {
                    text: message.text,
                    files: message.files,
                    now: true,
                });
            } else {
                emit_send(message.text, message.files, cx);
            }
            self.following = true;
            cx.notify();
        }
    }

    /// Offers the rest of what the user is typing (see [`crate::suggest`]):
    /// only with the caret at the end, and not under a `/` or `@` menu.
    fn sync_suggestion(&mut self, cx: &mut Context<Self>) {
        let draft = self.input.read(cx).draft();
        let wanted = !self.read_only
            && self.menus.kind.is_none()
            && !self.is_dictating()
            && draft.ghost.is_none()
            && draft.caret == draft.text.len();
        let completion = if wanted { crate::suggest::complete(&draft.text) } else { None };
        self.input.update(cx, |input, cx| input.set_completion(completion, cx));
    }

    /// Tab: takes the typing suggestion if one shows; else, while a turn
    /// runs, stops it and sends the text at once.
    fn steer(&mut self, _: &Steer, _: &mut Window, cx: &mut Context<Self>) {
        if self.input.update(cx, |input, cx| input.accept_completion(cx)) {
            return;
        }
        let text = self.input.read(cx).text().to_string();
        match self.queue.steer(&text, self.busy()) {
            ComposerAction::Steer(text) => {
                crate::suggest::learn(&text);
                cx.emit(ChatViewEvent::Interrupt);
                let files = self.take_attachments();
                emit_send(text, files, cx);
                self.input.update(cx, |input, cx| input.clear(cx));
                self.following = true;
                cx.notify();
            }
            _ => cx.propagate(),
        }
    }

    fn stop(&mut self, _: &Stop, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dictating() {
            // Esc drops the words being recognised and stops listening.
            self.stop_dictation(crate::dictation::DictationStop::Escape, cx);
        } else if self.rename.is_some() {
            self.rename = None;
            cx.notify();
        } else if self.question_ui.as_ref().is_some_and(|ui| ui.focus.is_focused(window))
            || self.plan_ui.as_ref().is_some_and(|ui| ui.has_focus(window, cx))
        {
            // Esc on a question or plan card goes back to the composer.
            self.focus_input(window, cx);
        } else if self.file_menu.take().is_some() {
            cx.notify();
        } else if self.menus.kind.is_some() {
            self.close_composer_menu(cx);
        } else if self.title_menu_open || self.attach_menu_open {
            self.title_menu_open = false;
            self.attach_menu_open = false;
            cx.notify();
        } else if self.actions_escape(window, cx) {
            // A rewind menu, confirm, edit box or find bar closed (or Esc Esc
            // opened the rewind menu).
        } else if self.busy() || self.qp.at_work() {
            cx.emit(ChatViewEvent::Interrupt);
        } else {
            cx.propagate();
        }
    }

    /// F2: the chat's name in the header, ready to type over.
    fn rename_chat(&mut self, _: &RenameChat, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || !self.show_header {
            return cx.propagate();
        }
        self.begin_rename(window, cx);
    }

    fn find_in_chat(&mut self, _: &FindInChat, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_home() {
            cx.propagate();
            return;
        }
        self.open_find(window, cx);
    }

    fn previous_turn(&mut self, _: &PreviousTurn, _: &mut Window, cx: &mut Context<Self>) {
        self.jump_turn(-1, cx);
    }

    fn next_turn(&mut self, _: &NextTurn, _: &mut Window, cx: &mut Context<Self>) {
        self.jump_turn(1, cx);
    }

    /// Up in an empty composer: edit the last message (as in Claude);
    /// otherwise the caret moves as usual.
    fn edit_last_message(
        &mut self,
        _: &EditLastMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let empty = self.input.read(cx).text().is_empty() && self.attachments.is_empty();
        if !(empty && !self.compact && self.edit_last(window, cx)) {
            cx.propagate();
        }
    }

    /// Restarts the agent's session (the banner's and composer's Reconnect).
    fn reconnect(&mut self, cx: &mut Context<Self>) {
        cx.emit(ChatViewEvent::Request(ChatRequest::Reconnect));
        cx.notify();
    }

    /// Sends the failed turn's prompt again: the failed turn is taken back
    /// first (as Retry under a reply does), so the agent answers it afresh.
    fn retry(&mut self, text: String, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let last =
            self.spans.last().and_then(|span| match self.transcript.items().get(span.user_ix) {
                Some(TranscriptItem::User(m)) if m.text == text => Some(m.clone()),
                _ => None,
            });
        match last {
            Some(message) => cx.emit(ChatViewEvent::Resend {
                message_id: message.message_id,
                text,
                files: message.files.iter().map(PathBuf::from).collect(),
            }),
            None => cx.emit(ChatViewEvent::Send(text)),
        }
        self.following = true;
        cx.notify();
    }

    /// The text of the newest user message (for Retry prompt).
    fn last_user_text(&self) -> Option<String> {
        self.transcript.items().iter().rev().find_map(|item| match item {
            TranscriptItem::User(message) if message.brief_from.is_none() => {
                Some(message.text.clone()).filter(|t| !t.trim().is_empty())
            }
            _ => None,
        })
    }

    /// The error the newest turn ended with, if it failed.
    fn latest_error(&self) -> Option<&ErrorNotice> {
        if self.busy() {
            return None;
        }
        let items = self.transcript.items();
        let (from, failed) = match self.spans.last() {
            Some(span) => (span.user_ix, span.failed),
            None => (0, self.transcript.status() == ChatStatus::Error),
        };
        if !failed {
            return None;
        }
        items[from.min(items.len())..].iter().rev().find_map(|item| match item {
            TranscriptItem::Error(error) => Some(error),
            _ => None,
        })
    }

    /// The agent's session dropped: the last turn failed on a fatal error.
    fn disconnected(&self) -> bool {
        !self.live && self.latest_error().is_some_and(|e| e.fatal)
    }

    /// Shown as the home screen (no messages yet).
    pub fn is_home(&self) -> bool {
        (self.home || self.transcript.is_empty()) && !self.compact && !self.read_only
    }

    /// Makes this view the home screen the host shows when no chat is open:
    /// sending starts a chat (`ChatRequest::StartChat`).
    pub fn set_home(&mut self, home: bool, cx: &mut Context<Self>) {
        if self.home != home {
            self.home = home;
            self.placeholder_busy = None;
            self.sync_placeholder(cx);
            cx.notify();
        }
    }

    /// The plan limits of the chat's account (the composer's ring and its
    /// popover, the header's chips). The host keeps it current.
    pub fn set_limits(&mut self, limits: crate::limits::ChatLimits, cx: &mut Context<Self>) {
        // The smoke run's made-up reading stays put.
        if !self.limits_demo && self.limits != limits {
            let phase = |l: &crate::limits::ChatLimits| l.local.as_ref().map(|m| m.phase.clone());
            if phase(&self.limits) == Some(LocalPhase::Loading)
                && phase(&limits) == Some(LocalPhase::Ready)
            {
                self.note_arrival(cx);
            }
            self.picker.local_name = limits.local.as_ref().map(|m| m.name.to_string());
            self.limits = limits;
            cx.notify();
        }
    }

    pub fn limits(&self) -> &crate::limits::ChatLimits {
        &self.limits
    }

    /// The messages queued for after the running turn.
    pub fn queued(&self) -> Vec<String> {
        self.queue.items().iter().map(|m| m.text.clone()).collect()
    }

    /// Swaps the title for a box to type a new name in.
    /// Puts the chat's name in the header into edit mode (the host's
    /// "Rename" in a chat menu).
    pub fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_header && self.rename.is_none() {
            self.start_rename(window, cx);
        }
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title_menu_open = false;
        let current = self.chat_name.to_string();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_max_lines(1, cx);
            input.set_text(current, cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, _, event, cx| {
            if let TextInputEvent::Submit(text) = event {
                let name = text.trim().to_string();
                this.rename = None;
                if !name.is_empty() && name != this.chat_name.as_ref() {
                    this.chat_name = name.clone().into();
                    cx.emit(ChatViewEvent::Rename(name));
                }
                cx.notify();
            }
        });
        self.rename_subscription = Some(subscription);
        window.focus(&input.focus_handle(cx));
        self.rename = Some(input);
        cx.notify();
    }

    /// Answers an approval as if its button was clicked: records the decision
    /// and emits `Approve`. Does nothing for unknown or answered approvals.
    pub fn resolve_approval(
        &mut self,
        approval_id: &str,
        decision: ApprovalDecision,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.transcript.resolve_approval(approval_id, decision) {
            self.remeasure_from(ix, 0);
            cx.emit(ChatViewEvent::Approve { approval_id: approval_id.to_string(), decision });
        }
        cx.notify();
    }

    /// Whether user message `ix`, sent while a turn ran, still waits for the
    /// agent to take it in: until it says so, while the turn runs, and
    /// after an interrupt (it goes in right after) as long as the session
    /// lives and the agent has said nothing since.
    fn awaits_reading(&self, ix: usize, message: &crate::transcript::UserMessage) -> bool {
        if !message.mid_turn || message.read || !self.transcript.in_current_turn(ix) {
            return false;
        }
        if self.busy() {
            return true;
        }
        self.live
            && !self.transcript.items()[ix + 1..].iter().any(|item| {
                matches!(
                    item,
                    TranscriptItem::Assistant(_)
                        | TranscriptItem::Tool(_)
                        | TranscriptItem::Thinking(_)
                        | TranscriptItem::Error(_)
                )
            })
    }

    /// The newest group of tool calls while one of them runs: its key and
    /// first item.
    fn live_group(&self) -> Option<(String, usize)> {
        let items = self.transcript.items();
        let last = items.iter().rposition(activity::is_step)?;
        let group = activity::group_at(items, last)?;
        self.group_running(group)
            .then(|| group_key(items, group.start).map(|key| (key, group.start)))
            .flatten()
    }

    /// The row that draws item `ix`: a step draws in its group's first row.
    fn anchor(&self, ix: usize) -> usize {
        activity::group_at(self.transcript.items(), ix).map_or(ix, |group| group.start)
    }

    /// Whether item `ix` draws anything of its own (empty replies and plans,
    /// and steps after the first of their group, take no row).
    fn has_row(&self, ix: usize) -> bool {
        let items = self.transcript.items();
        match items.get(ix) {
            Some(TranscriptItem::Assistant(message)) => !message.text.trim().is_empty(),
            // While its turn runs, the newest task list is pinned above
            // the composer instead.
            Some(TranscriptItem::Plan(plan)) => {
                !plan.is_empty() && self.pinned_plan_ix() != Some(ix)
            }
            Some(TranscriptItem::User(message)) => {
                !(message.text.is_empty() && message.files.is_empty())
            }
            Some(TranscriptItem::Subagents(group)) => {
                group.task_ids.iter().any(|id| self.transcript.task(id).is_some())
            }
            Some(item) if activity::is_step(item) => activity::group_at(items, ix)
                .is_some_and(|group| group.start == ix && self.group_visible(group)),
            Some(TranscriptItem::Approval(a))
                if self
                    .picker
                    .choice()
                    .is_some_and(|c| c.mode == bhippi_protocol::PermissionMode::FullAuto) =>
            {
                !matches!(
                    a.state,
                    ApprovalState::Decided(
                        ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways
                    )
                )
            }
            Some(_) => true,
            None => false,
        }
    }

    fn toggle(&mut self, key: &str, ix: usize, cx: &mut Context<Self>) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_string());
        }
        self.remeasure_from(ix, 0);
        cx.notify();
    }

    /// Re-parses a live (split) assistant message at item `ix`. Returns the
    /// first of its blocks that may have changed.
    fn update_split_markdown(&mut self, ix: usize) -> Option<usize> {
        let Some(TranscriptItem::Assistant(message)) = self.transcript.items().get(ix) else {
            return None;
        };
        if !self.split.contains(&message.message_id) {
            return None;
        }
        let text = shown_text(&message.text, self.spoken_captions);
        let parsed = self.markdown.entry(message.message_id.clone()).or_default();
        Some(parsed.update(&text, message.done).unwrap_or(parsed.block_count()))
    }

    /// How many list rows item `ix` takes: one per markdown block for a live
    /// assistant message, else one.
    fn row_count(&self, ix: usize) -> usize {
        match self.transcript.items().get(ix) {
            Some(TranscriptItem::Assistant(message))
                if self.split.contains(&message.message_id) =>
            {
                self.markdown.get(&message.message_id).map_or(1, |m| m.block_count().max(1))
            }
            _ => 1,
        }
    }

    /// Rebuilds the rows of items `first..` (rows before them stay). A
    /// turn's user message also carries its time divider and, once the turn
    /// is over, its folded summary; the work it folds takes no rows.
    ///
    /// Returns the item the rows were rebuilt from: earlier than `first`
    /// when a finished turn grew and its rows are redone
    /// ([`turns::rebuild_start`]).
    fn rebuild_rows(&mut self, first: usize) -> usize {
        let old = std::mem::take(&mut self.spans);
        self.spans = turns::turn_spans(self.transcript.items(), &self.clock, self.busy());
        self.dividers = turns::dividers(&self.spans);
        let first = turns::rebuild_start(&old, &self.spans, first.min(self.item_rows.len()));
        let start = self.item_rows.get(first).copied().unwrap_or(self.rows.len());
        self.rows.truncate(start);
        self.item_rows.truncate(first);
        for item in first..self.transcript.len() {
            self.item_rows.push(self.rows.len());
            if item == 0 && self.earlier.more {
                self.rows.push(Row { item, block: None, extra: Extra::Earlier });
            }
            let span = self.span_at(item);
            if let Some(span_ix) = span {
                let span = &self.spans[span_ix];
                if span.user_ix == item {
                    if let Some(Some(at)) = self.dividers.get(span_ix) {
                        self.rows.push(Row { item, block: None, extra: Extra::Divider(*at) });
                    }
                } else if self.is_folded(span)
                    && turns::is_activity(self.transcript.items(), item, span.answer_ix)
                {
                    self.push_turn_files(span_ix, item);
                    continue;
                }
            }
            let split = self.is_split(item);
            if self.has_row(item) {
                for block in 0..self.row_count(item) {
                    self.rows.push(Row { item, block: split.then_some(block), extra: Extra::None });
                }
            }
            if let Some(span) = span.map(|ix| &self.spans[ix])
                && span.user_ix == item
                && span.summary().is_some()
            {
                self.rows.push(Row { item, block: None, extra: Extra::Summary });
            }
            if let Some(span_ix) = span {
                self.push_turn_files(span_ix, item);
            }
            // Copy, Retry, time and notices under a finished turn's reply.
            if !self.read_only && self.footer_after(item).is_some() {
                self.rows.push(Row { item, block: None, extra: Extra::Footer });
            }
        }
        first
    }

    /// After a finished turn's last item: the row of the files it touched,
    /// when it touched any.
    fn push_turn_files(&mut self, span_ix: usize, item: usize) {
        let span = &self.spans[span_ix];
        if !turns::files_after(span, item) {
            return;
        }
        let cards = crate::file_cards::turn_files(&self.transcript, span.user_ix..span.end);
        let id = span.message_id.clone();
        if cards.is_empty() {
            self.turn_files.remove(&id);
        } else {
            self.turn_files.insert(id, cards);
            self.rows.push(Row { item, block: None, extra: Extra::Files });
        }
    }

    /// The turn item `ix` belongs to (an index into `spans`).
    fn span_at(&self, ix: usize) -> Option<usize> {
        let after = self.spans.partition_point(|span| span.user_ix <= ix);
        let span = after.checked_sub(1)?;
        self.spans[span].contains(ix).then_some(span)
    }

    /// A finished turn keeps all its replies and steps in view; the user can
    /// fold it to its prompt, summary and answer.
    fn is_folded(&self, span: &TurnSpan) -> bool {
        span.finished && span.summary().is_some() && self.expanded.contains(&turn_key(span))
    }

    fn is_split(&self, ix: usize) -> bool {
        matches!(self.transcript.items().get(ix),
            Some(TranscriptItem::Assistant(message)) if self.split.contains(&message.message_id))
    }

    /// Tells the list that everything from item `item`'s block `block` on
    /// changed, without moving the user's scroll position.
    fn remeasure_from(&mut self, item: usize, block: usize) {
        let old_len = self.rows.len();
        let old_item_rows = self.item_rows.len();
        let start = self.item_rows.get(item).copied().unwrap_or(old_len);
        let old_count = if item < old_item_rows {
            self.item_rows.get(item + 1).copied().unwrap_or(old_len) - start
        } else {
            0
        };
        let rebuilt = self.rebuild_rows(item);
        // A grown turn was redone from its message: the list changes from there.
        let (start, block) = if rebuilt < item {
            (self.item_rows.get(rebuilt).copied().unwrap_or(start), 0)
        } else {
            (start, block)
        };
        let new_len = self.rows.len();
        let first = (start + block.min(old_count)).min(old_len).min(new_len);
        let saved = self.list_state.logical_scroll_top();
        self.list_state.splice(first..old_len, new_len - first);
        if !self.following {
            self.list_state.scroll_to(saved);
        }
    }

    fn is_at_bottom(&self) -> bool {
        let max = self.list_state.max_offset_for_scrollbar().height;
        let current = -self.list_state.scroll_px_offset_for_scrollbar().y;
        current >= max - px(4.)
    }
}

/// Where the scrollbar's thumb sits, from the list's layout. Positions
/// count rows (with the share of the top row scrolled past), because a long
/// chat's off-screen rows are never measured.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ScrollbarMetrics {
    /// Top of the track in window coordinates, and its height.
    track_top: f32,
    track: f32,
    thumb_top: f32,
    thumb: f32,
    /// Rows that can be scrolled past (all rows minus the ones in view).
    scrollable: f32,
}

const MIN_THUMB: f32 = 28.;

/// Measures the scrollbar from the list's current layout. Only valid once
/// the list laid out this frame: right after a streamed delta the rows it
/// changed are not measured yet (the thumb used to shrink, jump to the top
/// of the live message or vanish for that frame), so it is called while
/// painting, after the list.
fn measure_scrollbar(state: &ListState) -> Option<ScrollbarMetrics> {
    let count = state.item_count();
    let viewport = state.viewport_bounds();
    let track = f32::from(viewport.size.height);
    if count == 0 || track <= MIN_THUMB {
        return None;
    }
    let (view_top, view_bottom) = (viewport.top(), viewport.bottom());
    let top = state.logical_scroll_top();
    let mut visible = 0.;
    let mut first_frac = 0.;
    for ix in top.item_ix..count.min(top.item_ix + 400) {
        let Some(bounds) = state.bounds_for_item(ix) else { break };
        if bounds.top() >= view_bottom {
            break;
        }
        let height = f32::from(bounds.size.height);
        if height <= 0. {
            continue;
        }
        let shown = f32::from(bounds.bottom().min(view_bottom) - bounds.top().max(view_top));
        visible += (shown / height).clamp(0., 1.);
        if ix == top.item_ix {
            first_frac = (f32::from(top.offset_in_item) / height).clamp(0., 1.);
        }
    }
    let scrollable = count as f32 - visible;
    if visible <= 0. || scrollable <= 0.01 {
        return None;
    }
    let thumb = (track * visible / count as f32).clamp(MIN_THUMB, track);
    let at = ((top.item_ix as f32 + first_frac) / scrollable).clamp(0., 1.);
    Some(ScrollbarMetrics {
        track_top: f32::from(view_top),
        track,
        thumb_top: (track - thumb) * at,
        thumb,
        scrollable,
    })
}

// The transcript's scrollbar.
impl ChatView {
    /// The scrollbar as last painted.
    fn scrollbar_metrics(&self) -> Option<ScrollbarMetrics> {
        self.scrollbar.get()
    }

    fn render_scrollbar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dragging = self.scrollbar_drag.is_some();
        let color: Hsla = theme.text_faint.into();
        let color = color.opacity(match (dragging, self.transcript_hovered) {
            (true, _) => 0.75,
            (false, true) => 0.5,
            (false, false) => 0.3,
        });
        let entity = cx.entity().downgrade();
        let (state, painted) = (self.list_state.clone(), self.scrollbar.clone());
        // Following a reply as it streams, the content only grows: the thumb
        // only shrinks (a tall block coming into view must not swell it).
        let streaming = self.following && self.busy();
        // Measured and drawn while painting: the list (an earlier sibling)
        // has laid out this frame's rows by then.
        let thumb = gpui::canvas(
            move |_, _, _| {
                let mut metrics = measure_scrollbar(&state);
                if streaming
                    && let (Some(new), Some(old)) = (metrics.as_mut(), painted.get())
                    && (new.track - old.track).abs() < 0.5
                    && new.thumb > old.thumb
                {
                    new.thumb = old.thumb;
                    new.thumb_top = new.track - new.thumb;
                }
                painted.set(metrics);
                metrics
            },
            move |bounds, metrics, window, _| {
                let Some(m) = metrics else { return };
                let thumb = gpui::Bounds::new(
                    gpui::point(bounds.right() - px(8.), px(m.track_top + m.thumb_top)),
                    gpui::size(px(6.), px(m.thumb)),
                );
                window.paint_quad(gpui::fill(thumb, color).corner_radii(px(3.)));
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        Some(
            div()
                .id("transcript-scrollbar")
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(12.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                        if this.scrollbar_metrics().is_some() {
                            cx.stop_propagation();
                            this.scrollbar_press(f32::from(event.position.y), cx);
                        }
                    }),
                )
                .child(thumb)
                // While dragging, follow the mouse anywhere in the window.
                .when(dragging, |bar| {
                    bar.child(
                        gpui::canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                let moved = entity.clone();
                                window.on_mouse_event(
                                    move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                        if phase == gpui::DispatchPhase::Bubble {
                                            let y = f32::from(event.position.y);
                                            moved
                                                .update(cx, |this, cx| {
                                                    this.scrollbar_drag_to(y, cx)
                                                })
                                                .ok();
                                        }
                                    },
                                );
                                let released = entity.clone();
                                window.on_mouse_event(
                                    move |_: &gpui::MouseUpEvent, phase, _, cx| {
                                        if phase == gpui::DispatchPhase::Bubble {
                                            released
                                                .update(cx, |this, cx| {
                                                    this.scrollbar_drag = None;
                                                    this.user_scrolled.set(true);
                                                    cx.notify();
                                                })
                                                .ok();
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .size_0(),
                    )
                })
                .into_any_element(),
        )
    }

    /// A press on the scrollbar: grabs the thumb, or jumps there and grabs it.
    fn scrollbar_press(&mut self, y: f32, cx: &mut Context<Self>) {
        self.glide.stop();
        let Some(metrics) = self.scrollbar_metrics() else { return };
        let local = y - metrics.track_top;
        let on_thumb = (metrics.thumb_top..=metrics.thumb_top + metrics.thumb).contains(&local);
        let grab = if on_thumb { local - metrics.thumb_top } else { metrics.thumb / 2. };
        self.scrollbar_drag = Some(grab);
        if !on_thumb {
            self.scrollbar_drag_to(y, cx);
        }
        cx.notify();
    }

    fn scrollbar_drag_to(&mut self, y: f32, cx: &mut Context<Self>) {
        let (Some(grab), Some(metrics)) = (self.scrollbar_drag, self.scrollbar_metrics()) else {
            return;
        };
        let room = (metrics.track - metrics.thumb).max(1.);
        let at = ((y - metrics.track_top - grab) / room).clamp(0., 1.);
        let position = at * metrics.scrollable;
        let item_ix = (position.floor() as usize).min(self.rows.len().saturating_sub(1));
        let height =
            self.list_state.bounds_for_item(item_ix).map_or(0., |b| f32::from(b.size.height));
        let offset_in_item = px(height * (position - item_ix as f32).clamp(0., 1.));
        self.list_state.scroll_to(ListOffset { item_ix, offset_in_item });
        self.following = at >= 0.999;
        cx.notify();
    }
}

fn expand_key(item: &TranscriptItem) -> Option<String> {
    match item {
        TranscriptItem::Thinking(block) => Some(format!("thinking:{}", block.message_id)),
        TranscriptItem::Tool(tool) => Some(format!("tool:{}", tool.tool_call_id)),
        _ => None,
    }
}

use self::steps_view::group_key;

/// The key that folds a finished turn. Turns are open until the user folds
/// them: folded by themselves, all that was left of a long turn were the
/// messages sent into it, and the replies between them looked deleted.
fn turn_key(span: &TurnSpan) -> String {
    format!("turn-folded:{}", span.message_id)
}

/// Height of the fade at the top of the transcript, under the header.
const TOP_FADE: f32 = 24.;

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::render_stats::count("chat_view");
        let theme = active_theme(window, cx);
        self.settle_new_account(window, cx);
        self.look_beside(cx);
        if self.compose_only {
            return self.render_compose_only(&theme, window, cx);
        }
        self.fit_composer(cx);
        self.transcript_w = f32::from(self.list_state.viewport_bounds().size.width);
        if self.user_scrolled.take() {
            self.following = self.is_at_bottom();
        }
        // A card was answered: typing goes back to the composer.
        if std::mem::take(&mut self.focus_input_next) {
            self.focus_input(window, cx);
        }
        let scrollbar = self.render_scrollbar(&theme, cx);
        if self.following {
            self.list_state
                .scroll_to(ListOffset { item_ix: self.rows.len(), offset_in_item: px(0.) });
        }
        self.sync_unseen();
        let list_view = match &self.list_view {
            Some(view) => view.clone(),
            None => {
                let chat = cx.entity();
                let view = cx.new(|cx| TranscriptList::new(chat, self, cx));
                self.list_view = Some(view.clone());
                view
            }
        };
        let home = self.is_home();
        // Beside the chat in focus: the composer is put away.
        let quiet = !self.read_only && self.composer_hidden(cx);

        let body =
            if self.transcript.is_empty() && self.compact {
                self.render_compact_empty(&theme)
            } else if home && quiet {
                self.render_quiet_home(&theme)
            } else if home {
                self.render_home(&theme, window, cx)
            } else {
                div()
                    .id("transcript")
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if this.transcript_hovered != *hovered {
                            this.transcript_hovered = *hovered;
                            cx.notify();
                        }
                    }))
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(div().flex().flex_col().flex_1().w_full().min_h_0().child(
                        AnyView::from(list_view).cached(StyleRefinement::default().size_full()),
                    ))
                    // Lines scrolled up under the header fade out instead of
                    // ending in a hard cut right under the project line.
                    .when(self.show_header, |t| {
                        let bg: Hsla = self.surface(&theme).into();
                        t.child(div().absolute().top_0().left_0().right_0().h(px(TOP_FADE)).bg(
                            gpui::linear_gradient(
                                180.,
                                gpui::linear_color_stop(bg, 0.3),
                                gpui::linear_color_stop(bg.opacity(0.), 1.),
                            ),
                        ))
                    })
                    .children(scrollbar)
                    .children(self.render_jump_button(&theme, cx))
                    .children(self.render_find_bar(&theme, cx))
                    .into_any_element()
            };
        let (bottom_left, bottom_right) = self.bottom_corners;
        let (top_left, top_right) = self.top_corners;
        let status_shown = !home && self.status_line.read(cx).is_shown();

        div()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::queue_message))
            .on_action(cx.listener(Self::send_now_message))
            .on_action(cx.listener(Self::find_in_chat))
            .on_action(cx.listener(Self::rename_chat))
            .on_action(cx.listener(Self::previous_turn))
            .on_action(cx.listener(Self::next_turn))
            .on_action(cx.listener(Self::edit_last_message))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.dismissed = None;
                    cx.emit(ChatViewEvent::Activated)
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(self.surface(&theme))
            .rounded_tl(top_left)
            .rounded_tr(top_right)
            .rounded_bl(bottom_left)
            .rounded_br(bottom_right)
            .overflow_hidden()
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .child(self.measure_pane(cx))
            .children(self.render_local_glow(&theme))
            .when(self.show_header, |view| view.child(self.render_header(&theme, window, cx)))
            .child(self.render_middle(home, status_shown, body, &theme, window, cx))
            .when(!quiet, |view| view.children(self.render_local_notice(home, &theme, cx)))
            .when(!self.read_only && !home && !quiet, |view| {
                view.child(self.render_composer(&theme, window, cx))
            })
            .when(quiet, |view| {
                view.child(self.render_quiet_line(status_shown, &theme, window, cx))
            })
            .children(self.render_local_arrival(&theme))
            .children(self.render_rewind_confirm(&theme, cx))
            .children(self.file_link_menu(&theme, cx))
            .children(self.cinema_view(window, cx))
            .into_any_element()
    }
}

impl ChatView {
    /// Everything between the header and the composer: the transcript, the
    /// pinned task list, the live status line and the notices. It takes the
    /// room the composer leaves and gives way first (the transcript, then
    /// the rest is clipped), so the composer stays pinned to the pane's
    /// bottom and never moves below it however tall things above it get.
    fn render_middle(
        &self,
        home: bool,
        status_shown: bool,
        body: AnyElement,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let _ = window;
        let theme = *theme;
        let theme = &theme;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .when(!home, |view| view.children(self.render_error_banner(theme, cx)))
            // Just cleared: nothing to scroll yet, so the way back sits here.
            .when(self.transcript.is_empty() && self.earlier.more, |view| {
                view.child(div().flex_none().pt(px(12.)).child(self.render_earlier(theme, cx)))
            })
            .child(body)
            // The running turn's task list, always in view.
            .when(!home, |view| view.children(self.render_pinned_plan(theme, cx)))
            .when(status_shown, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w_full()
                        .px(px(self.side_pad()))
                        .child(
                            div()
                                .id("live-status-row")
                                .w_full()
                                .max_w(px(COLUMN_WIDTH))
                                // The fresh reviewer has a chat of its own.
                                .when_some(self.qp.reviewer().map(str::to_owned), |row, chat_id| {
                                    row.cursor_pointer().on_click(cx.listener(
                                        move |_, _, _, cx| {
                                            let chat_id = chat_id.clone();
                                            cx.emit(ChatViewEvent::OpenChat { chat_id });
                                        },
                                    ))
                                })
                                .when(self.live_task.is_some(), |row| {
                                    row.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(task_id) = this.live_task.clone() {
                                            cx.emit(ChatViewEvent::OpenTask { task_id });
                                        }
                                    }))
                                })
                                .when(
                                    self.live_task.is_none()
                                        && self.qp.reviewer().is_none()
                                        && self.live_group().is_some(),
                                    |row| {
                                        row.cursor_pointer().on_click(cx.listener(
                                            |this, _, _, cx| {
                                                if let Some((key, ix)) = this.live_group() {
                                                    this.toggle(&key, ix, cx);
                                                }
                                            },
                                        ))
                                    },
                                )
                                .child(self.status_line.clone()),
                        ),
                )
            })
            .when(!self.read_only, |view| {
                view.children(self.render_provider_notice(theme, cx))
                    .when(!home, |view| view.children(self.render_actions_notice(theme, cx)))
            })
    }
}

// Notices.
impl ChatView {
    /// The chat's agent cannot run: not installed, signed out, broken, or not
    /// part of this build. Says so above the composer with the action that
    /// fixes it (an agent this build lacks: picking another provider).
    fn render_provider_notice(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let choice = self.picker.choice()?;
        let provider = self.picker.providers().iter().find(|p| p.id == choice.agent_id);
        let (message, action, setup) = match provider {
            Some(provider) => {
                let (message, action) = provider_notice(provider)?;
                (message, action, Some(provider.id.to_string()))
            }
            None => {
                let name = self.picker.chip().map(|c| c.provider_name).unwrap_or_default();
                (missing_agent_notice(&name), "Switch provider", None)
            }
        };
        let hover = theme.bg_hover;
        let check = setup.clone().map(|agent_id| {
            self.render_check_again(agent_id, provider.map(|p| p.name.clone()), theme, cx)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w_full()
                .px(px(self.side_pad()))
                .pb_2()
                .child(
                    div()
                        .flex()
                        // In a narrow pane the button drops under the text
                        // rather than squeezing it to a letter per line.
                        .flex_wrap()
                        .items_center()
                        .gap_x_3()
                        .gap_y_2()
                        .w_full()
                        .max_w(px(COLUMN_WIDTH))
                        .px_4()
                        .py_2p5()
                        .rounded(px(RADIUS_LG))
                        .bg(theme.warn_soft)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_UI))
                        .child(icon(Icon::Info).flex_none().size(px(16.)).text_color(theme.warn))
                        .child(div().flex_1().min_w(px(140.)).child(message))
                        .children(check)
                        .child(
                            div()
                                .id("provider-notice-action")
                                .flex_none()
                                .px_3()
                                .py_1()
                                .rounded(px(RADIUS_SM))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border)
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .child(action)
                                .on_click(cx.listener(move |this, _, window, cx| match &setup {
                                    Some(agent_id) => cx.emit(ChatViewEvent::OpenProviderSetup {
                                        agent_id: agent_id.clone(),
                                    }),
                                    None => this.open_model_picker(window, cx),
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl ChatView {
    /// The notice's "Check again": looks for the agent's CLI at once. While
    /// the host looks it shows as pressed, with "Checking…".
    fn render_check_again(
        &self,
        agent_id: String,
        name: Option<SharedString>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checking = self.provider_checking;
        let hover = theme.bg_hover;
        let tip = match name {
            Some(name) => format!("Look for {name} again now"),
            None => "Look for this agent again now".to_string(),
        };
        div()
            .id("provider-notice-check")
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .px_3()
            .py_1()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .font_weight(FontWeight::MEDIUM)
            .when(checking, |b| b.bg(hover).text_color(theme.text_muted))
            .when(!checking, |b| {
                b.bg(theme.bg_raised).cursor_pointer().hover(move |s| s.bg(hover)).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.provider_checking = true;
                        cx.emit(ChatViewEvent::CheckProviderAgain { agent_id: agent_id.clone() });
                        cx.notify();
                    }),
                )
            })
            .tooltip(crate::kit::tooltip(tip))
            .child(
                icon(if checking { Icon::Loader } else { Icon::Refresh })
                    .size(px(14.))
                    .text_color(theme.text_muted),
            )
            .child(if checking { "Checking…" } else { "Check again" })
            .into_any_element()
    }
}

// Transcript rows.
impl ChatView {
    fn render_item(
        &mut self,
        row_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        crate::render_stats::count("row");
        let theme = active_theme(window, cx);
        let last_row = row_ix + 1 == self.rows.len();
        let Some(Row { item: ix, block, extra }) = self.rows.get(row_ix).copied() else {
            return div().into_any_element();
        };
        let Some(item) = self.transcript.items().get(ix) else {
            return div().into_any_element();
        };
        let first_row = row_ix == 0;
        let mut top = self.row_top(row_ix);
        match extra {
            Extra::None => {}
            Extra::Earlier => {
                let content = self.render_earlier(&theme, cx);
                return self.column_row(content, 12., last_row);
            }
            Extra::Divider(at) => {
                let label = turns::clock_label(at, self.utc_offset);
                let line = time_divider(&label, &theme);
                return self.column_row(
                    line.into_any_element(),
                    if first_row { 20. } else { 24. },
                    last_row,
                );
            }
            Extra::Summary => {
                let Some(span) = self.span_at(ix).map(|s| self.spans[s].clone()) else {
                    return div().into_any_element();
                };
                let key = turn_key(&span);
                let open = !self.expanded.contains(&key);
                let note = self.transcript.turn_note(&span.message_id).cloned();
                let row = turn_summary(&span, note.as_ref(), open, &theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx)));
                return self.column_row(row.into_any_element(), top, last_row);
            }
            Extra::Files => {
                let Some(span) = self.span_at(ix).map(|s| self.spans[s].message_id.clone()) else {
                    return div().into_any_element();
                };
                let Some(cards) = self.turn_files.get(&span).cloned() else {
                    return div().into_any_element();
                };
                // Several files stay folded to one line: the chat stays clean.
                if cards.len() < 2 {
                    let content = self.file_cards(&format!("turn-{span}"), &cards, &theme, cx);
                    return self.column_row(content, top, last_row);
                }
                let key = format!("files:{span}");
                let open = self.expanded.contains(&key);
                let (line, list) =
                    self.turn_file_cards(&format!("turn-{span}"), &cards, open, &theme, cx);
                let line =
                    line.on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx)));
                let content = div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .w_full()
                    .child(line)
                    .children(list)
                    .into_any_element();
                return self.column_row(content, top, last_row);
            }
            Extra::Footer => {
                let Some(footer) =
                    self.span_at(ix).and_then(|s| self.render_turn_footer(s, &theme, cx))
                else {
                    return div().into_any_element();
                };
                return self.column_row(footer, top, last_row);
            }
        }
        // A quality pass the core sent: a compact chip, not its long text.
        if let TranscriptItem::User(message) = item
            && let Some(chip) = self.render_pass(&message.text, ix, &theme, cx)
        {
            let row = self.column_row(chip, top, last_row);
            return self.appear(ix, 0, row, cx);
        }
        // Bhippi's follow-up after a failed landing check: a compact chip.
        if let TranscriptItem::User(message) = item
            && let Some(chip) = landing::follow_up_chip(&message.text, &theme)
        {
            let row = self.column_row(chip, top, last_row);
            return self.appear(ix, 0, row, cx);
        }
        // A message another chat sent: who it is from, then what it said.
        if let TranscriptItem::User(message) = item
            && let Some(relayed) = bhippi_protocol::parse_relayed(&message.text)
        {
            let card = self.render_relayed(&relayed, ix, &theme, cx);
            let row = self.column_row(card, top, last_row);
            return self.appear(ix, 0, row, cx);
        }
        let content = match item {
            // One block of a live message.
            TranscriptItem::Assistant(message) if block.is_some() => {
                let block = block.unwrap_or(0);
                if block > 0 {
                    top = markdown::BLOCK_GAP;
                }
                let style = MarkdownStyle {
                    theme,
                    font: font(FONT_UI),
                    mono: mono_font(cx),
                    font_size: px(ui_prefs(cx).chat_text_size),
                    code_font_size: px(ui_prefs(cx).chat_text_size - 2.),
                    line_height: 1.55,
                    text_system: cx.text_system().clone(),
                    // Only the unfinished tail still changes.
                    streaming: !message.done
                        && self
                            .markdown
                            .get(&message.message_id)
                            .is_none_or(|m| block >= m.stable_count()),
                    on_local_link: Some(Self::local_link_opener(cx)),
                };
                let id = format!("md-{}-{}", cx.entity_id(), message.message_id);
                match self.markdown.get(&message.message_id).and_then(|m| m.block(block)) {
                    Some(parsed) => {
                        let mut gallery = media::Gallery::default();
                        if let Some(md) = self.markdown.get(&message.message_id)
                            && block + 1 == md.block_count()
                            && message.done
                        {
                            gallery.blocks(md.blocks(), self.folder.as_deref());
                        }
                        render_markdown_block(&id, block, parsed, &style)
                            .children(self.gallery(ix, gallery, &theme, cx))
                            .into_any_element()
                    }
                    None => return div().into_any_element(),
                }
            }
            TranscriptItem::User(message) => {
                if message.text.is_empty() && message.files.is_empty() {
                    return div().into_any_element();
                }
                match &message.brief_from {
                    // A handoff brief: a formatted card, not a bubble.
                    Some(from) => {
                        let key = format!("brief:{}", message.message_id);
                        let parsed = self.markdown.entry(key.clone()).or_default();
                        parsed.update(&message.text, true);
                        let style = MarkdownStyle {
                            theme,
                            font: font(FONT_UI),
                            mono: mono_font(cx),
                            font_size: px(ui_prefs(cx).chat_text_size - 1.),
                            code_font_size: px(ui_prefs(cx).chat_text_size - 3.),
                            line_height: 1.5,
                            text_system: cx.text_system().clone(),
                            streaming: false,
                            on_local_link: Some(Self::local_link_opener(cx)),
                        };
                        let body = render_markdown(
                            &format!("md-{}-{key}", cx.entity_id()),
                            parsed.blocks(),
                            &style,
                        );
                        brief_card(from, body, &theme).into_any_element()
                    }
                    None => {
                        // Sent while the agent works: grey until it reads it.
                        let waiting = self.awaits_reading(ix, message);
                        let agent = if self.agent_name.is_empty() {
                            "the agent".to_string()
                        } else {
                            self.agent_name.to_string()
                        };
                        let message = message.clone();
                        // The bubble with its hover row (time, Fork, Rewind,
                        // Edit, Copy): see `message_actions`.
                        self.render_user_message(ix, &message, waiting, &agent, &theme, cx)
                    }
                }
            }
            TranscriptItem::Assistant(message) => {
                if message.text.trim().is_empty() {
                    return div().into_any_element();
                }
                let progress = message.message_id.starts_with("codex-progress:")
                    && !message.text.contains('?')
                    && !message.text.contains("](");
                let summary = progress.then(|| {
                    let key = message.message_id.clone();
                    let open = self.expanded.contains(&key);
                    let preview: String =
                        message.text.lines().next().unwrap_or_default().chars().take(120).collect();
                    let row = steps_view::activity_line(
                        &key,
                        div()
                            .child(if open { "Progress".to_string() } else { preview })
                            .into_any_element(),
                        false,
                        open,
                        None,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx)));
                    (open, row)
                });
                if let Some((false, row)) = summary {
                    return self.column_row(row.into_any_element(), top, last_row);
                }
                let id = format!("md-{}-{}", cx.entity_id(), message.message_id);
                if !self.markdown.contains_key(&message.message_id) {
                    self.markdown.insert(message.message_id.clone(), StreamingMarkdown::default());
                }
                let text = shown_text(&message.text, self.spoken_captions);
                let Some(parsed) = self.markdown.get_mut(&message.message_id) else {
                    return div().into_any_element();
                };
                parsed.update(&text, message.done);
                let style = MarkdownStyle {
                    theme,
                    font: font(FONT_UI),
                    mono: mono_font(cx),
                    font_size: px(ui_prefs(cx).chat_text_size),
                    code_font_size: px(ui_prefs(cx).chat_text_size - 2.),
                    line_height: 1.55,
                    text_system: cx.text_system().clone(),
                    streaming: !message.done,
                    on_local_link: Some(Self::local_link_opener(cx)),
                };
                let mut gallery = media::Gallery::default();
                if message.done {
                    gallery.blocks(parsed.blocks(), self.folder.as_deref());
                }
                let body = render_markdown(&id, parsed.blocks(), &style)
                    .children(self.gallery(ix, gallery, &theme, cx))
                    .into_any_element();
                if let Some((_, row)) = summary {
                    div().flex().flex_col().gap_1().child(row).child(body).into_any_element()
                } else {
                    body
                }
            }
            // A run of steps: one activity line (opening into its steps),
            // drawn at the run's first item.
            TranscriptItem::Thinking(_) | TranscriptItem::Tool(_) => {
                let Some(group) = activity::group_at(self.transcript.items(), ix)
                    .filter(|group| group.start == ix)
                else {
                    return div().into_any_element();
                };
                match self.render_step_group(group, &theme, cx) {
                    Some(line) => line,
                    None => return div().into_any_element(),
                }
            }
            TranscriptItem::Approval(_) if activity::is_step(item) => {
                let Some(line) = activity::group_at(self.transcript.items(), ix)
                    .filter(|group| group.start == ix)
                    .and_then(|group| self.render_step_group(group, &theme, cx))
                else {
                    return div().into_any_element();
                };
                line
            }
            TranscriptItem::Approval(approval) => {
                // A file edit shows the file's card, never its text.
                let file = crate::file_cards::proposed_file(
                    approval.kind,
                    &approval.title,
                    approval.detail.as_deref(),
                )
                .map(|card| {
                    let id = format!("approval-{}", approval.approval_id);
                    self.file_cards(&id, std::slice::from_ref(&card), &theme, cx)
                });
                approval_card(approval, file, &theme, cx).into_any_element()
            }
            TranscriptItem::Question(card) => {
                let card = card.clone();
                self.render_question(&card, &theme, window, cx)
            }
            TranscriptItem::Plan(items) => {
                if items.is_empty() {
                    return div().into_any_element();
                }
                let items = items.clone();
                self.render_plan_item(&items, ix, &theme, cx)
            }
            TranscriptItem::PlanReview(review) => {
                let review = review.clone();
                self.render_plan_review(&review, ix, &theme, window, cx)
            }
            TranscriptItem::Error(error) => error_notice(error, &theme).into_any_element(),
            TranscriptItem::AccountNotice(notice) => {
                account_notice(notice, &theme).into_any_element()
            }
            TranscriptItem::AccountChange(change) => {
                account_change(change, &theme).into_any_element()
            }
            TranscriptItem::Handoff(link) => {
                let chat_id = link.chat_id.clone();
                handoff_card(link, ix, &theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ChatViewEvent::OpenChat { chat_id: chat_id.clone() });
                    }))
                    .into_any_element()
            }
            TranscriptItem::HandoffReport(report) => {
                let chat_id = report.chat_id.clone();
                report_card(report, ix, &theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ChatViewEvent::OpenChat { chat_id: chat_id.clone() });
                    }))
                    .into_any_element()
            }
            TranscriptItem::Subagents(group) => self.render_subagents(group, ix, &theme, cx),
            TranscriptItem::PeerEditing(peer) => {
                let chat_id = peer.chat_id.clone();
                div()
                    .id(("peer-editing", ix))
                    .cursor_pointer()
                    .child(notice(
                        Icon::Info,
                        format!(
                            "{} is also editing {}. Open it to compare, or tell this chat to \
                             leave the file alone.",
                            peer.chat_name, peer.path
                        ),
                        theme.warn,
                        theme.warn_soft,
                    ))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ChatViewEvent::OpenChat { chat_id: chat_id.clone() });
                    }))
                    .into_any_element()
            }
            TranscriptItem::ComputerStopped(stop) => {
                computer_stopped(stop, ix, &theme, cx).into_any_element()
            }
            TranscriptItem::Harness(notice) => {
                let notice = notice.clone();
                self.render_harness(&notice, ix, &theme, cx)
            }
            TranscriptItem::Landing(check) => {
                let check = check.clone();
                self.render_landing(&check, ix, &theme, cx)
            }
            TranscriptItem::Widget(card) => {
                let card = card.clone();
                self.render_widget(&card, ix, &theme, window, cx)
            }
        };
        // The find bar's current match is marked.
        let content = if self.find_current() == Some(ix) && block.unwrap_or(0) == 0 {
            div()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.focus_ring)
                .p(px(4.))
                .child(content)
                .into_any_element()
        } else {
            content
        };
        // Messages and cards are ledges the pet may stand on (pets plan SP4).
        let ledge = block.unwrap_or(0) == 0
            && matches!(
                self.transcript.items().get(ix),
                Some(
                    TranscriptItem::User(_)
                        | TranscriptItem::Assistant(_)
                        | TranscriptItem::Widget(_)
                )
            );
        let content = if ledge {
            div()
                .relative()
                .w_full()
                .child(content)
                .child(crate::pet_marks::mark(cx.entity_id().as_u64(), format!("row{ix}")))
                .into_any_element()
        } else {
            content
        };
        let row = self.column_row(content, top, last_row);
        self.appear(ix, block.unwrap_or(0), row, cx)
    }

    /// The space above row `row_ix`: one rhythm for the whole transcript.
    /// A new turn stands apart; a reply's activity lines sit close to the
    /// prose around them; blocks of one reply keep the markdown gap.
    fn row_top(&self, row_ix: usize) -> f32 {
        if row_ix == 0 {
            return 28.;
        }
        let Some(row) = self.rows.get(row_ix) else { return 16. };
        let prev = self.rows.get(row_ix - 1);
        if matches!(prev, Some(Row { extra: Extra::Divider(_), .. })) {
            return 12.;
        }
        if row.extra == Extra::Footer {
            return 2.;
        }
        let items = self.transcript.items();
        let kind = |row: &Row| match row.extra {
            Extra::Divider(_) | Extra::Earlier => RowKind::Divider,
            Extra::Summary => RowKind::Step,
            Extra::Files => RowKind::Card,
            Extra::Footer => RowKind::Card,
            Extra::None => match items.get(row.item) {
                Some(TranscriptItem::User(_)) => RowKind::User,
                Some(TranscriptItem::Assistant(_)) => RowKind::Prose,
                Some(TranscriptItem::Tool(_) | TranscriptItem::Thinking(_)) => RowKind::Step,
                _ => RowKind::Card,
            },
        };
        let prev = prev.map_or(RowKind::Divider, kind);
        match (prev, kind(row)) {
            (_, RowKind::Divider) => 24.,
            (_, RowKind::User) => 28.,
            (RowKind::User, RowKind::Step) => 14.,
            (RowKind::Step, RowKind::Step) => 4.,
            (_, RowKind::Step) => 10.,
            (RowKind::Step, RowKind::Prose) => 10.,
            (_, RowKind::Prose) => 14.,
            (_, RowKind::Card) => 12.,
        }
    }

    /// New content fades in and rises a few pixels into place (not with
    /// Windows' animation effects off, nor for history loaded at once).
    fn appear(&self, ix: usize, block: usize, row: AnyElement, cx: &App) -> AnyElement {
        use gpui::{Animation, AnimationExt as _, ease_out_quint};
        let Some(born) = self.born.get(&ix) else { return row };
        if !crate::status::motion(cx) || born.elapsed() > APPEAR {
            return row;
        }
        let id = SharedString::from(format!("appear-{}-{ix}-{block}", self.born_epoch));
        div()
            .relative()
            .child(row)
            .with_animation(id, Animation::new(APPEAR).with_easing(ease_out_quint()), |el, d| {
                el.opacity(d).top(px((1. - d) * 6.))
            })
            .into_any_element()
    }

    /// The transcript is narrow (a split pane): less side padding and wider
    /// bubbles, so text does not wrap a word per line. From the list's last
    /// layout (unknown before the first one).
    fn is_narrow(&self) -> bool {
        // Not read from the list here: rows are rendered while the list
        // lays out, with its state borrowed. `render` notes the width.
        let width = self.transcript_w;
        width > 0. && width < NARROW_TRANSCRIPT
    }

    /// The reading column's side padding (also the live line's and the
    /// composer's, so they stay lined up).
    pub(crate) fn side_pad(&self) -> f32 {
        if self.is_narrow() { 12. } else { 24. }
    }

    /// A row of the centred reading column.
    fn column_row(&self, content: AnyElement, top: f32, last_row: bool) -> AnyElement {
        let pad = self.side_pad();
        div()
            .flex()
            .justify_center()
            .w_full()
            .px(px(pad))
            .pt(px(top))
            .when(last_row, |row| row.pb(px(24.)))
            .child(div().w_full().max_w(px(COLUMN_WIDTH)).min_w_0().child(content))
            .into_any_element()
    }
}

/// "21:43 ───────": the time a turn started, after a long gap.
fn time_divider(label: &str, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .w_full()
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(label.to_string()),
        )
        .child(div().flex_1().h(px(1.)).bg(theme.border))
}

/// The row over a finished turn: "Worked for 46s" (or "Failed after 46s"
/// with a warning icon) and a chevron that folds the turn and opens it.
fn turn_summary(
    span: &TurnSpan,
    note: Option<&crate::transcript::TurnNote>,
    open: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let id = SharedString::from(format!("turn-{}", span.message_id));
    let hover = theme.bg_hover;
    let text = span.summary().unwrap_or_default();
    // The agent's own words about the turn, after the time.
    let detail = note.map(|n| n.detail.clone());
    let needs = note.and_then(|n| n.needs_action.clone());
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(32.))
        .px(px(8.))
        .ml(px(-8.))
        .mr(px(-8.))
        .rounded(px(RADIUS))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .when(span.failed, |row| {
            row.child(icon(Icon::AlertTriangle).size(px(14.)).text_color(theme.danger))
        })
        .child(
            div()
                .text_size(px(TEXT_UI))
                .font_weight(FontWeight::SEMIBOLD)
                .flex_none()
                .text_color(if span.failed { theme.text } else { theme.text_muted })
                .child(text),
        )
        .children(detail.map(|detail| {
            div()
                .flex_shrink()
                .min_w_0()
                .ellipsis()
                .text_size(px(TEXT_UI))
                .text_color(theme.text_faint)
                .child(format!("\u{b7} {detail}"))
        }))
        .children(needs.map(|needs| {
            div().flex_none().text_size(px(TEXT_META)).text_color(theme.warn).child(needs)
        }))
        .child(div().flex_1())
        .child(
            icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                .size(px(14.))
                .text_color(theme.text_faint)
                .group_hover(id, {
                    let color = theme.text;
                    move |s| s.text_color(color)
                }),
        )
}

impl ChatView {
    /// "2 subagents working ›" and, under it, one row per subagent on a
    /// rail of status dots (amber running, green done, red failed).
    fn render_subagents(
        &self,
        group: &SubagentGroup,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks: Vec<&TaskInfo> =
            group.task_ids.iter().filter_map(|id| self.transcript.task(id)).collect();
        if tasks.is_empty() {
            return div().into_any_element();
        }
        let now = bhippi_protocol::now_ms();
        let running = tasks.iter().filter(|t| t.state == TaskState::Running).count();
        let failed = tasks.iter().filter(|t| t.state == TaskState::Failed).count();
        let noun = if tasks.len() == 1 { "subagent" } else { "subagents" };
        let label = if running > 0 {
            format!("{running} {} working", if running == 1 { "subagent" } else { "subagents" })
        } else {
            format!("{} {noun} finished", tasks.len())
        };
        let hidden_key = format!("subagents-hidden:{}", group.task_ids[0]);
        let hidden = self.expanded.contains(&hidden_key);
        let (accent, tint) = (theme.accent, gpui::Rgba { a: 0.14, ..theme.accent });
        let header_id = SharedString::from(format!("subagents-{}", group.task_ids[0]));
        let header = div()
            .id(header_id.clone())
            .group(header_id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px(px(6.))
            .py(px(1.))
            .ml(px(-6.))
            .rounded(px(RADIUS_SM))
            .text_size(px(14.))
            .text_color(theme.text_muted)
            .cursor_pointer()
            .hover(move |s| s.bg(tint).text_color(accent))
            .child(label)
            .when(failed > 0 && running == 0, |h| {
                h.child(div().text_color(theme.danger).child(format!("· {failed} failed")))
            })
            .child(
                chevron(!hidden, theme.text_faint)
                    .group_hover(header_id, move |s| s.text_color(accent)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&hidden_key, ix, cx)));

        let last = tasks.len() - 1;
        let rail_color = gpui::Rgba { a: 0.45, ..theme.text_faint };
        let rows = tasks.iter().enumerate().map(|(i, task)| {
            let color = task_color(task.state, theme);
            let (files, added, removed) = task.changes();
            let elapsed = task.elapsed_ms(now).map(|ms| elapsed_label(ms / 1000));
            let task_id = task.task_id.clone();
            let hover = theme.bg_hover;
            let rail = div()
                .relative()
                .flex()
                .flex_none()
                .justify_center()
                .items_center()
                .w(px(12.))
                .h_full()
                .when(i > 0, |r| {
                    r.child(div().absolute().top_0().h(px(12.)).w(px(1.)).bg(rail_color))
                })
                .when(i < last, |r| {
                    r.child(div().absolute().bottom_0().h(px(12.)).w(px(1.)).bg(rail_color))
                })
                .child(div().size(px(8.)).rounded_full().bg(color));
            div()
                .id(SharedString::from(format!("subagent-{}", task.task_id)))
                .flex()
                .items_center()
                .gap_2()
                .h(px(32.))
                .px_2()
                .ml(px(-8.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(rail)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ellipsis()
                        .text_size(px(14.))
                        .text_color(theme.text)
                        .child(task.description.clone()),
                )
                .when(files > 0, |row| {
                    row.child(
                        div()
                            .flex()
                            .flex_none()
                            .gap_1()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(format!("{files} {}", if files == 1 { "file" } else { "files" }))
                            .when(added > 0, |d| {
                                d.child(div().text_color(theme.diff_add).child(format!("+{added}")))
                            })
                            .when(removed > 0, |d| {
                                d.child(
                                    div().text_color(theme.diff_del).child(format!("−{removed}")),
                                )
                            }),
                    )
                })
                .children(elapsed.map(|e| {
                    div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_faint).child(e)
                }))
                .child(icon(Icon::ChevronRight).size(px(14.)).text_color(theme.text_faint))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(ChatViewEvent::OpenTask { task_id: task_id.clone() });
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            // In a row, so the hover pill is only as wide as its text.
            .child(div().flex().child(header))
            .when(!hidden, |col| col.child(div().flex().flex_col().children(rows)))
            .into_any_element()
    }
}

/// Amber while it runs, green when done, red when it failed, grey when
/// stopped or when how it ended is unknown.
pub fn task_color(state: TaskState, theme: &Theme) -> gpui::Rgba {
    match state {
        TaskState::Running => theme.progress,
        TaskState::Completed => theme.success,
        TaskState::Failed => theme.danger,
        TaskState::Stopped | TaskState::Unknown => theme.text_faint,
    }
}

/// What the notice above the composer says for a provider that cannot run,
/// and its button; `None` when it is ready.
pub fn provider_notice(provider: &ProviderOption) -> Option<(String, &'static str)> {
    let name = &provider.name;
    match &provider.status {
        ProviderStatus::Ready => None,
        ProviderStatus::NotInstalled { .. } if provider.is_open_models() => {
            Some((crate::composer::OPEN_MODELS_NEED.to_string(), "Get OpenCode"))
        }
        ProviderStatus::NotInstalled { .. } => {
            Some((format!("{name} is not installed on this PC."), "Install"))
        }
        ProviderStatus::SignedOut => {
            Some((format!("You are signed out of {name}. Sign in to send messages."), "Sign in"))
        }
        ProviderStatus::Error(err) => Some((format!("{name} isn't working: {err}"), "Settings")),
    }
}

/// The notice for a chat whose agent this build does not have (an old
/// "demo" chat, or an agent that was removed).
pub fn missing_agent_notice(name: &str) -> String {
    format!(
        "{name} isn't available in this version of Bhippi. Pick another provider to continue this chat."
    )
}

fn chevron(open: bool, color: gpui::Rgba) -> gpui::Svg {
    icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).size(px(14.)).text_color(color)
}

fn approval_card(
    approval: &Approval,
    file: Option<AnyElement>,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> impl IntoElement {
    let mono = mono_font(cx);
    let (command, folder) = approval_parts(approval);
    if approval.state != ApprovalState::Pending {
        return approval_line(approval, &command, &mono, theme).into_any_element();
    }
    let warn: Hsla = theme.warn.into();
    // Header: what it asks, the tool, the folder; the answers on the right.
    let header = div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .child(icon(Icon::Shield).flex_none().size(px(14.)).text_color(theme.warn))
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_UI))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(approval_question(approval.kind)),
        )
        .child(kind_badge(approval.kind, theme))
        .children(folder.map(|folder| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(icon(Icon::Folder).flex_none().size(px(12.)))
                .child(div().min_w_0().truncate().child(folder))
        }));
    // A raised card with a hairline and an amber bar inside its left edge
    // while it waits: a rounded pill clear of the card's corners (a bar on the
    // edge itself sticks out past them, since corners do not clip children).
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .pl(px(14.))
        .pr_3()
        .py_2p5()
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .child(
            div()
                .absolute()
                .left(px(5.))
                .top(px(8.))
                .bottom(px(8.))
                .w(px(3.))
                .rounded_full()
                .bg(warn.opacity(0.85)),
        )
        .child(header);
    if let Some(file) = file {
        card = card.child(file);
    } else if !command.is_empty() {
        // All of it can be read before it is allowed, from its first line.
        let lines = command.lines().count();
        card = card
            .child(
                div()
                    .id(SharedString::from(format!("approval-text-{}", approval.approval_id)))
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .child(mono_block(&command, &mono, theme)),
            )
            .when(lines > 12, |card| {
                card.child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("{lines} lines, scroll to read them all")),
                )
            });
    }
    let choices = [
        ("deny", "Deny", ApprovalDecision::Deny),
        ("allow-always", "Always allow", ApprovalDecision::AllowAlways),
        ("allow-once", "Allow once", ApprovalDecision::AllowOnce),
    ];
    let mut buttons = div().flex().flex_wrap().justify_end().items_center().gap_1p5();
    for (id, label, decision) in choices {
        let approval_id = approval.approval_id.clone();
        let id = format!("{id}-{approval_id}");
        let button = match decision {
            ApprovalDecision::AllowOnce => pill_button(id, label, theme.text, theme.bg, None),
            ApprovalDecision::AllowAlways => {
                pill_button(id, label, theme.bg_raised, theme.text, Some(theme.border))
            }
            ApprovalDecision::Deny => {
                pill_button(id, label, gpui::transparent_black().into(), theme.danger, None)
            }
        };
        let tip = match decision {
            ApprovalDecision::AllowOnce => "Allow this once",
            ApprovalDecision::AllowAlways => {
                "Allow this and the same kind for the rest of the session"
            }
            ApprovalDecision::Deny => "Don't allow it; the agent is told",
        };
        buttons = buttons.child(
            button.h(px(26.)).text_size(px(TEXT_META)).tooltip(crate::kit::tooltip(tip)).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.resolve_approval(&approval_id, decision, cx)
                }),
            ),
        );
    }
    card.child(buttons).into_any_element()
}

/// "Run this command?" / "Make these edits?": the pending card's question.
fn approval_question(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Bash => "Run this command?",
        ToolKind::Edit => "Make this change?",
        _ => "Allow this?",
    }
}

/// What the card shows as the request (a command, a change's title, with
/// any detail that is not the folder) and the folder it runs in ("in X").
fn approval_parts(approval: &Approval) -> (String, Option<String>) {
    let detail = approval.detail.as_deref().map(str::trim).filter(|d| !d.is_empty());
    let folder = detail.and_then(|d| d.strip_prefix("in ")).filter(|d| !d.contains('\n'));
    let mut text = approval.title.trim().to_string();
    if let Some(detail) = detail.filter(|_| folder.is_none()) {
        text = if text.is_empty() { detail.to_string() } else { format!("{text}\n{detail}") };
    }
    (text, folder.map(str::to_string))
}

/// An answered request: one quiet line (how it was answered, the tool and
/// the request on one line; the whole request on hover).
fn approval_line(approval: &Approval, command: &str, mono: &gpui::Font, theme: &Theme) -> Div {
    let (glyph, label, color) = match approval.state {
        ApprovalState::Decided(ApprovalDecision::AllowOnce)
            if approval.rule.as_deref() == Some(bhippi_protocol::BYPASS_RULE) =>
        {
            (Icon::Zap, "Allowed · Bypass".to_string(), theme.success)
        }
        ApprovalState::Decided(ApprovalDecision::AllowOnce) if approval.rule.is_some() => (
            Icon::ShieldCheck,
            format!("Allowed by rule {}", approval.rule.clone().unwrap_or_default()),
            theme.success,
        ),
        ApprovalState::Decided(ApprovalDecision::AllowOnce) => {
            (Icon::Check, "Allowed once".to_string(), theme.success)
        }
        ApprovalState::Decided(ApprovalDecision::AllowAlways) => {
            (Icon::ShieldCheck, "Always allowed".to_string(), theme.success)
        }
        ApprovalState::Decided(ApprovalDecision::Deny) => {
            (Icon::Close, "Denied".to_string(), theme.danger)
        }
        _ => (Icon::Check, "Answered".to_string(), theme.text_muted),
    };
    let first = command.lines().next().unwrap_or_default().to_string();
    div()
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .min_w_0()
        .h(px(30.))
        .px_2p5()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .text_size(px(TEXT_META))
        .child(icon(glyph).flex_none().size(px(13.)).text_color(color))
        .child(div().flex_none().text_color(color).child(label))
        .child(kind_badge(approval.kind, theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(mono.family.clone())
                .text_color(theme.text_muted)
                .child(first),
        )
}

/// "Stopped: you moved the mouse", with Allow again (this chat's computer
/// use stays off until then).
fn computer_stopped(
    stop: &crate::transcript::ComputerStop,
    ix: usize,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> impl IntoElement {
    let reason = &stop.reason;
    let allowed = stop.allowed;
    div()
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(RADIUS))
        .bg(if allowed { theme.bg_raised } else { theme.warn_soft })
        .text_size(px(14.))
        .line_height(relative(1.5))
        .child(div().flex_none().child(if allowed {
            icon(Icon::Check).text_color(theme.text_muted)
        } else {
            icon(Icon::Stop).text_color(theme.warn)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(format!("Stopped: {reason}")),
                )
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(
                    if allowed {
                        "You allowed it again: this chat may use the mouse and keyboard."
                    } else {
                        "Computer use let go of the mouse and keyboard and stays off for this \
                         chat until you allow it again."
                    },
                )),
        )
        .when(!allowed, |card| {
            card.child(
                pill_button(
                    format!("computer-allow-{ix}"),
                    "Allow again",
                    theme.bg,
                    theme.text,
                    Some(theme.border),
                )
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(ChatViewEvent::Request(ChatRequest::AllowComputer));
                })),
            )
        })
}

fn error_notice(error: &ErrorNotice, theme: &Theme) -> impl IntoElement {
    let message =
        if error.fatal { format!("Fatal: {}", error.message) } else { error.message.clone() };
    notice(Icon::AlertCircle, message, theme.danger, theme.danger_soft)
}

fn account_notice(notice_data: &AccountNotice, theme: &Theme) -> impl IntoElement {
    let reason = match notice_data.reason {
        ExhaustedReason::UsageLimit => "Usage limit reached",
        ExhaustedReason::RateLimit => "Rate limited",
        ExhaustedReason::Quota => "Quota exhausted",
        ExhaustedReason::AuthExpired => "Sign-in expired",
    };
    let message = match notice_data.resets_at {
        Some(resets_at) => format!("{reason} on this account. {}.", resets_in(resets_at)),
        None => format!("{reason} on this account."),
    };
    notice(Icon::Info, message, theme.warn, theme.warn_soft)
}

fn reason_text(reason: ExhaustedReason) -> &'static str {
    match reason {
        ExhaustedReason::UsageLimit => "usage limit",
        ExhaustedReason::RateLimit => "rate limit",
        ExhaustedReason::Quota => "quota",
        ExhaustedReason::AuthExpired => "sign-in expired",
    }
}

fn account_change(change: &AccountChange, theme: &Theme) -> impl IntoElement {
    match change {
        AccountChange::Switched { from, to, reason, resets_at } => {
            let when = resets_at
                .map(|t| format!(" {from}: {}.", lowercase_first(&resets_in(t))))
                .unwrap_or_default();
            let message = format!(
                "Switched from {from} to {to} ({}). The conversation continues on {to}.{when}",
                reason_text(*reason)
            );
            notice(Icon::Switch, message, theme.accent, theme.bg_hover)
        }
        AccountChange::NoneAvailable { resets_at: Some(t) } => notice(
            Icon::Info,
            format!(
                "Every account for this agent is at its limit. {}. Your message is kept and goes \
                 out by itself then. To go on now, pick another account or agent in the model \
                 menu, or press Stop to cancel.",
                resets_in(*t)
            ),
            theme.warn,
            theme.warn_soft,
        ),
        AccountChange::NoneAvailable { resets_at: None } => notice(
            Icon::AlertCircle,
            "No account can run this chat. Sign in again, or enable or add an account in Settings."
                .to_string(),
            theme.danger,
            theme.danger_soft,
        ),
        AccountChange::Resumed { account } => notice(
            Icon::CircleCheck,
            format!("Continuing on {account}."),
            theme.success,
            theme.bg_hover,
        ),
    }
}

/// "Handed off to Venus ›" / "Continued from Mercury ›": a bordered card
/// that opens the other chat.
fn handoff_card(link: &HandoffLink, ix: usize, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let (lead, detail) = match link.direction {
        bhippi_protocol::HandoffDirection::To => {
            ("Handed off to", "It continues this work from the brief. Open it")
        }
        bhippi_protocol::HandoffDirection::From => {
            ("Continued from", "The brief below was written from that chat. Open it")
        }
    };
    let hover = theme.bg_hover;
    div()
        .id(SharedString::from(format!("handoff-{ix}")))
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .px_3()
        .py(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(RADIUS))
                .bg(theme.bg_active)
                .child(icon(Icon::Switch).text_color(theme.accent)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .text_size(px(14.))
                        .child(div().text_color(theme.text_muted).child(lead))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(link.chat_name.clone()),
                        ),
                )
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(detail)),
        )
        .child(icon(Icon::ChevronRight).text_color(theme.text_faint))
}

/// The brief a handoff started this chat with: a bordered card with a
/// "Handoff brief" header and the brief as formatted markdown.
impl ChatView {
    /// A message from another chat (see [`bhippi_protocol::relay_message`]):
    /// "Received message from Venus ›" (a click opens that chat) over a
    /// dashed card with the words, set apart from what the user wrote.
    fn render_relayed(
        &self,
        relayed: &bhippi_protocol::RelayedMessage,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chat_id = relayed.chat_id.clone();
        let hover = theme.text;
        let opens = !chat_id.is_empty();
        let from = div()
            .id(("relayed-from", ix))
            .group("relayed-from")
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(TEXT_UI))
            .text_color(theme.text_faint)
            .child("Received message from")
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .when(opens, |d| d.group_hover("relayed-from", move |s| s.text_color(hover)))
                    .child(relayed.chat_name.clone()),
            )
            .when(opens, |row| {
                row.cursor_pointer()
                    .child(icon(Icon::ChevronRight).size(px(12.)).text_color(theme.text_faint))
                    .tooltip(crate::kit::tooltip("Open that chat"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ChatViewEvent::OpenChat { chat_id: chat_id.clone() });
                    }))
            });
        let card = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w_full()
            .px(px(12.))
            .py(px(10.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_dashed()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(icon(Icon::Agent).flex_none().size(px(12.)).text_color(theme.text_faint))
                    .child(format!("Message from another chat \u{b7} From: {}", relayed.chat_name)),
            )
            .child(
                div()
                    .min_w_0()
                    .text_size(px(14.))
                    .line_height(gpui::relative(1.5))
                    .text_color(theme.text_muted)
                    .child(relayed.body.clone()),
            );
        div().flex().flex_col().gap(px(8.)).w_full().child(from).child(card).into_any_element()
    }
}

fn brief_card(from: &str, body: impl IntoElement, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py(px(8.))
                .border_b_1()
                .border_color(theme.border)
                .child(icon(Icon::File).flex_none().size(px(14.)).text_color(theme.accent))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_UI))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Handoff brief"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ellipsis()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("from {from} · the work continues here")),
                ),
        )
        .child(div().px_4().py_3().min_w_0().child(body))
}

/// "Venus finished: …" in a handoff's source chat; opens the other chat.
fn report_card(report: &HandoffReport, ix: usize, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    // A sub-chat's card carries the graph's green: it finished a branch.
    let (glyph, color) = match (report.ok, report.subchat) {
        (true, true) => (Icon::CircleCheck, theme.accent_green),
        (true, false) => (Icon::CircleCheck, theme.success),
        (false, _) => (Icon::AlertCircle, theme.danger),
    };
    let who = if report.subchat {
        format!("Sub-chat {}", report.chat_name)
    } else {
        report.chat_name.clone()
    };
    let title =
        if report.ok { format!("{who} finished") } else { format!("{who} stopped with an error") };
    let summary = report.summary.trim().to_string();
    let hover = theme.bg_hover;
    div()
        .id(SharedString::from(format!("handoff-report-{ix}")))
        .flex()
        .items_start()
        .gap_3()
        .w_full()
        .px_3()
        .py(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(RADIUS))
                .bg(theme.bg_active)
                .child(icon(glyph).text_color(color)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title),
                )
                .when(!summary.is_empty(), |col| {
                    col.child(
                        div()
                            .text_size(px(TEXT_UI))
                            .line_height(relative(1.45))
                            .text_color(theme.text_muted)
                            .child(summary),
                    )
                })
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("Report from the handoff · Open {}", report.chat_name)),
                ),
        )
        .child(icon(Icon::ChevronRight).text_color(theme.text_faint))
}

fn notice(glyph: Icon, message: String, color: gpui::Rgba, tint: gpui::Rgba) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(RADIUS))
        .bg(tint)
        .text_size(px(14.))
        .line_height(relative(1.5))
        .text_color(color)
        .child(div().flex_none().pt(px(2.5)).child(icon(glyph).text_color(color)))
        .child(div().flex_1().min_w_0().child(message))
}

fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

fn resets_in(resets_at: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let minutes = (resets_at - now).max(0) / 60;
    match minutes {
        0 => "Resets in under a minute".to_string(),
        1..60 => format!("Resets in {minutes}m"),
        _ => format!("Resets in {}h {}m", minutes / 60, minutes % 60),
    }
}

fn mono_block(text: &str, mono: &gpui::Font, theme: &Theme) -> Div {
    div()
        .w_full()
        .px_2p5()
        .py_2()
        .rounded(px(RADIUS_SM))
        .bg(theme.code_bg)
        .font(mono.clone())
        .text_size(px(TEXT_META))
        .line_height(relative(1.5))
        .text_color(theme.text)
        .child(text.trim_end().replace('\t', "    "))
}

fn kind_label(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Bash => "Bash",
        ToolKind::Edit => "Edit",
        ToolKind::Read => "Read",
        ToolKind::Search => "Search",
        ToolKind::Web => "Web",
        ToolKind::Mcp => "MCP",
        ToolKind::Other => "Tool",
    }
}

fn kind_icon(kind: ToolKind) -> Icon {
    match kind {
        ToolKind::Bash => Icon::Terminal,
        ToolKind::Edit => Icon::Diff,
        ToolKind::Read => Icon::File,
        ToolKind::Search => Icon::Search,
        ToolKind::Web => Icon::Globe,
        ToolKind::Mcp | ToolKind::Other => Icon::Grid,
    }
}

fn step_icon(tool: &crate::transcript::ToolCall) -> Icon {
    use crate::videos::{Counts, counts_as};
    match counts_as(tool) {
        None => kind_icon(tool.kind),
        Some(Counts::Look) => Icon::Eye,
        Some(Counts::Check) => Icon::ShieldCheck,
        Some(Counts::Read) => Icon::FileCode,
        Some(Counts::Find) => Icon::Search,
        Some(Counts::Other) => Icon::Film,
    }
}

fn kind_badge(kind: ToolKind, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_hover)
        .text_size(px(TEXT_META))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted)
        .child(kind_label(kind))
}

fn pill_button(
    id: String,
    label: &'static str,
    bg: gpui::Rgba,
    text: gpui::Rgba,
    border: Option<gpui::Rgba>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .h(px(BUTTON_H))
        .px_3()
        .rounded(px(RADIUS_SM))
        .bg(bg)
        .text_color(text)
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when_some(border, |button, border| button.border_1().border_color(border))
        .hover(|style| style.opacity(0.85))
        .child(label)
}

/// Emits a message to send: `Send` for text alone, else `SendFiles`.
fn emit_send(text: String, files: Vec<PathBuf>, cx: &mut Context<ChatView>) {
    if files.is_empty() {
        cx.emit(ChatViewEvent::Send(text));
    } else {
        cx.emit(ChatViewEvent::SendFiles { text, files });
    }
}

/// Two made-up attachments for the smoke run: a small screenshot (written
/// once to the temp folder) and a log file.
fn demo_attachments() -> Vec<PathBuf> {
    let dir = attach::paste_dir();
    let _ = std::fs::create_dir_all(&dir);
    let shot = dir.join("demo-screenshot.png");
    if !shot.exists() {
        let _ = std::fs::write(&shot, include_bytes!("../assets/brand/app/mark-3d-128.png"));
    }
    vec![shot, PathBuf::from("C:\\Projects\\demo\\logs\\failed-run.log")]
}

pub(crate) fn compact_number(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}K", n as f64 / 1_000.),
        _ => format!("{:.1}M", n as f64 / 1_000_000.),
    }
}

/// "17s", "6m 17s", "1h 02m".
pub fn elapsed_label(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// A reply as the chat shows it: with spoken captions on, its `<say>` line
/// becomes a quote above the answer (see `bhippi_protocol::spoken`).
fn shown_text(text: &str, spoken_captions: bool) -> std::borrow::Cow<'_, str> {
    if spoken_captions {
        bhippi_protocol::spoken::display_text(text)
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_notices_offer_the_fix() {
        let provider = |status| ProviderOption {
            usage: None,
            id: "codex".into(),
            name: "Codex".into(),
            status,
            update: None,
            models: Vec::new(),
            account: None,
        };
        assert_eq!(provider_notice(&provider(ProviderStatus::Ready)), None);
        let (text, action) = provider_notice(&provider(ProviderStatus::SignedOut)).unwrap();
        assert!(text.contains("signed out of Codex"), "{text}");
        assert_eq!(action, "Sign in");
        let missing = ProviderStatus::NotInstalled { install_page: "https://x".into() };
        assert_eq!(provider_notice(&provider(missing)).map(|n| n.1), Some("Install"));
        let missing = ProviderStatus::NotInstalled { install_page: "".into() };
        let local = ProviderOption { id: crate::composer::OPEN_MODELS.into(), ..provider(missing) };
        let (text, action) = provider_notice(&local).unwrap();
        assert!(text.contains("OpenCode"), "says what is really missing: {text}");
        assert_eq!(action, "Get OpenCode");
        let broken = ProviderStatus::Error("session/new timed out".into());
        let (text, action) = provider_notice(&provider(broken)).unwrap();
        assert_eq!(text, "Codex isn't working: session/new timed out");
        assert_eq!(action, "Settings");
    }

    #[test]
    fn compact_numbers() {
        assert_eq!(compact_number(999), "999");
        assert_eq!(compact_number(12_400), "12.4K");
        assert_eq!(compact_number(130_100), "130.1K");
        assert_eq!(compact_number(2_500_000), "2.5M");
    }

    #[test]
    fn elapsed_labels() {
        assert_eq!(elapsed_label(0), "0s");
        assert_eq!(elapsed_label(377), "6m 17s");
        assert_eq!(elapsed_label(3720), "1h 02m");
    }
}
