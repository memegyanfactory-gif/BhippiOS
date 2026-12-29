use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatStatus {
    #[default]
    Idle,
    /// A message was sent but the turn is waiting for a free slot (too many chats running).
    Queued,
    Running,
    /// Blocked on the user: an approval or a question.
    Waiting,
    Error,
    Done,
}

impl ChatStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Error => "error",
            Self::Done => "done",
        }
    }

    /// Unknown values read back from storage fall back to `Idle`.
    pub fn parse(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "error" => Self::Error,
            "done" => Self::Done,
            _ => Self::Idle,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Queued => "Queued",
            Self::Running => "Running",
            Self::Waiting => "Waiting for you",
            Self::Error => "Error",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolKind {
    Bash,
    Edit,
    Read,
    Search,
    Web,
    Mcp,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    /// Always asks before changes. The safest mode and the fallback.
    #[default]
    Ask,
    /// The agent decides when to ask (Claude Code's "auto").
    Auto,
    AutoEdit,
    Plan,
    FullAuto,
}

impl PermissionMode {
    /// In menu order.
    pub const ALL: [Self; 5] = [Self::Auto, Self::Ask, Self::AutoEdit, Self::Plan, Self::FullAuto];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Auto => "auto",
            Self::AutoEdit => "auto-edit",
            Self::Plan => "plan",
            Self::FullAuto => "full-auto",
        }
    }

    /// Unknown values read back from storage fall back to `Ask`, the safest mode.
    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.as_str() == s).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalDecision {
    AllowOnce,
    AllowAlways,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanItemStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub content: String,
    pub status: PlanItemStatus,
    /// What the agent says while doing it, in the present tense ("Running
    /// the tests"; Claude's TodoWrite `activeForm`), when it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}

/// What the user chose on a plan card (Claude Code's `ExitPlanMode`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "kebab-case")]
pub enum PlanDecision {
    /// Go ahead with the plan, the chat now in `mode` (Auto, or Manual:
    /// edits approved one by one).
    Approve { mode: PermissionMode },
    /// Not yet: the agent keeps planning, told `feedback` (may be empty).
    KeepPlanning {
        #[serde(default)]
        feedback: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileChange {
    Created,
    Modified,
    Deleted,
}

/// Unix milliseconds now (0 if the clock is before 1970).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// What a background task is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskKind {
    /// A subagent working on part of the turn (Claude Code's Agent/Task tool).
    Agent,
    /// A shell command left running in the background.
    Command,
}

/// How a background task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatus {
    Completed,
    Failed,
    /// Stopped by the user or the agent.
    Stopped,
    /// The session that ran it ended (the CLI exited, the chat moved to
    /// another session, Bhippi closed) before it reported back: whether it
    /// finished, and how, is not known.
    Unknown,
}

/// Why an account can no longer serve a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExhaustedReason {
    UsageLimit,
    RateLimit,
    Quota,
    AuthExpired,
}

impl ExhaustedReason {
    pub const ALL: [Self; 4] = [Self::UsageLimit, Self::RateLimit, Self::Quota, Self::AuthExpired];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UsageLimit => "usage-limit",
            Self::RateLimit => "rate-limit",
            Self::Quota => "quota",
            Self::AuthExpired => "auth-expired",
        }
    }

    /// `None` for values this version does not know.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::UsageLimit => "usage limit",
            Self::RateLimit => "rate limit",
            Self::Quota => "quota used up",
            Self::AuthExpired => "sign-in expired",
        }
    }
}

/// The normalized event stream every adapter emits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum AgentEvent {
    /// What the user sent. Written by the core, never by an adapter.
    UserMessage {
        message_id: String,
        text: String,
        /// Files the user attached (absolute paths), images included.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
    },
    /// The CLI's session is up. Carries its own session id when it reports one,
    /// which is what a later resume needs.
    SessionReady {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        native_session_id: Option<String>,
    },
    MessageDelta {
        message_id: String,
        text: String,
    },
    MessageDone {
        message_id: String,
        text: String,
    },
    ThinkingDelta {
        message_id: String,
        text: String,
    },
    /// What the agent is doing right now, in its own present-tense words
    /// ("Pinging localhost 8 times"; Claude Code's `task_summary`). `None`
    /// clears it. Live only: not kept in the chat's log.
    Activity {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// How much the agent has thought so far in the current step (Claude
    /// Code's `thinking_tokens`, an estimate). Live only: not kept.
    ThinkingProgress {
        tokens: u64,
    },
    /// The agent took in a message the user sent while its turn ran
    /// (`SessionCommand::Steer`): until then the message shows as waiting.
    MessageRead {
        message_id: String,
    },
    /// The agent's one-line summary of the turn that just ended (Claude
    /// Code's `post_turn_summary`), e.g. "ping to 127.0.0.1: 8/8 received".
    /// `needs_action` says what the user has to do, when anything.
    TurnSummary {
        detail: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        needs_action: Option<String>,
    },
    ToolStart {
        tool_call_id: String,
        kind: ToolKind,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
    },
    ToolUpdate {
        tool_call_id: String,
        /// The tool's whole output so far. It replaces what was shown before; it is not an increment.
        output: String,
    },
    ToolEnd {
        tool_call_id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
    },
    ApprovalRequest {
        approval_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        kind: ToolKind,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// The agent asks the user one or more questions (Claude Code's
    /// AskUserQuestion, Codex's user-input request). Answered with
    /// `SessionCommand::Answer`; the chat waits meanwhile.
    Question {
        question_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        questions: Vec<Question>,
    },
    /// Written by the core: the user answered a question (`None`: skipped it).
    QuestionAnswered {
        question_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<Vec<QuestionAnswer>>,
    },
    /// The agent finished planning and asks to go ahead (Claude Code's
    /// `ExitPlanMode`): `plan` is the plan, in markdown. Answered with
    /// `SessionCommand::DecidePlan`; the chat waits meanwhile.
    PlanApproval {
        approval_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        plan: String,
    },
    /// Written by the core: what the user chose on a plan card.
    PlanDecided {
        approval_id: String,
        decision: PlanDecision,
    },
    /// Written by the core: the approval was answered "allow once" by
    /// itself because a per-project allow rule (Settings › Permissions)
    /// matched it, or because the chat is in Bypass permissions (`rule` is
    /// then [`BYPASS_RULE`]). `rule` is the rule as the user wrote it, e.g.
    /// `Bash(npm test)`.
    ApprovalAutoAllowed {
        approval_id: String,
        rule: String,
    },
    PlanUpdate {
        items: Vec<PlanItem>,
    },
    FileChanged {
        path: String,
        change: FileChange,
    },
    /// Every field is optional: adapters report only what their CLI reports.
    Usage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_used: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_limit: Option<u64>,
    },
    Status {
        status: ChatStatus,
    },
    AccountExhausted {
        reason: ExhaustedReason,
        /// Unix seconds, when the CLI reports a reset time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_at: Option<i64>,
    },
    /// The account's plan limits as the CLI last reported them: every
    /// window it tracks (5-hour, weekly, ...). Not kept in the chat's log:
    /// the core keeps the latest reading per account instead.
    UsageLimits {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plan: Option<String>,
        windows: Vec<crate::LimitWindow>,
    },
    /// Written by the core, never by an adapter: the chat's account ran out
    /// (`reason`) and the turn continues on another account of the same
    /// agent. `from` and `to` are the accounts' labels.
    AccountSwitched {
        from: String,
        to: String,
        reason: ExhaustedReason,
        /// Unix seconds when `from` is expected to be usable again, if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_at: Option<i64>,
    },
    /// Written by the core: every account of the chat's agent is used up, so
    /// the turn cannot run. With `resets_at` the chat waits (status `Queued`)
    /// and resumes by itself at that time (Unix seconds, the earliest reset);
    /// without it the user has to act (sign in, enable or add an account) and
    /// the chat is in `Error`.
    NoAccountAvailable {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_at: Option<i64>,
    },
    /// Written by the core: a chat that waited for an account to reset
    /// continues its turn on `account` (a label).
    AccountResumed {
        account: String,
    },
    /// Written by the core: work was handed from one chat to another. The
    /// source chat records `To` ("Handed off to Venus"), the new chat
    /// records `From` ("Continued from Mercury"), before the brief arrives.
    Handoff {
        handoff_id: String,
        direction: HandoffDirection,
        /// The other chat's id and planet name.
        chat_id: String,
        chat_name: String,
    },
    /// Written by the core in the source chat of a handoff once the chat
    /// it handed to finished its first turn: "Venus finished: …".
    HandoffReport {
        handoff_id: String,
        /// The chat that took the work over, and its planet name.
        chat_id: String,
        chat_name: String,
        /// The first lines of its reply (empty when it gave none).
        summary: String,
        /// False when its first turn ended in an error.
        ok: bool,
    },
    /// Written by the core in a chat when one of its sub-chats finished a
    /// turn: "Venus finished: …", or that it stopped with an error.
    SubChatReport {
        /// The sub-chat's id and planet name.
        chat_id: String,
        chat_name: String,
        /// The first lines of its reply (empty when it gave none).
        summary: String,
        /// False when its turn ended in an error.
        ok: bool,
    },
    /// Written by the core: another chat working in the same folder edited
    /// `path` (shown relative to this chat's folder), which this chat also
    /// edited in its current turn: "Venus is also editing src/app.rs".
    /// Shown to the user only; the agent never sees it.
    PeerEditing {
        /// The other chat's id and planet name.
        chat_id: String,
        chat_name: String,
        path: String,
    },
    /// A subagent or background command started. Sent again for the same
    /// `task_id` when more is known (its model, or that it can be stopped);
    /// later values replace earlier ones.
    TaskStarted {
        task_id: String,
        kind: TaskKind,
        description: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Unix milliseconds, for the live elapsed time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started_at_ms: Option<i64>,
        /// `SessionCommand::StopTask` works for it.
        #[serde(default)]
        stoppable: bool,
    },
    /// Something a subagent did: its own messages and tool calls, in the
    /// same events as the chat's.
    TaskEvent {
        task_id: String,
        event: Box<AgentEvent>,
        /// Unix milliseconds when it happened (step durations).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<i64>,
    },
    TaskEnded {
        task_id: String,
        status: TaskStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// The agent's one-line report, when the CLI gives one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    Error {
        message: String,
        #[serde(default)]
        fatal: bool,
    },
    /// The conversation was taken back to just before the user message
    /// `message_id`: that message and everything after it (up to this
    /// marker) are gone from the agent's context and from the transcript
    /// (see [`crate::visible_events`]); the store keeps them. Recorded by the
    /// core. An adapter emits it as its answer to
    /// `SessionCommand::RewindConversation`, with `error` when the agent
    /// could not (the core then falls back to a fresh session).
    ConversationRewound {
        message_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// The user stopped the running turn. Recorded by the core.
    TurnInterrupted,
    /// The commands and skills the agent offers now (Claude Code's
    /// `initialize` answer and `commands_changed`, ACP's
    /// `available_commands_update`). Live only: the core keeps the latest
    /// list per agent instead of in the chat's log.
    CommandsAvailable {
        commands: Vec<crate::AgentCommand>,
    },
    /// Written by the core (`/clear`): the agent starts a fresh session with
    /// no memory of what came before (see [`crate::since_last_clear`]); the
    /// chat shows only what comes after it.
    ConversationCleared {
        /// The user's own `/clear`: what came before is deleted for good.
        /// An agent's only hides it ("Show earlier messages").
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        erased: bool,
    },
    /// Written by the app: the user took the PC back while this chat used
    /// it ("you moved the mouse"); its computer use is off until the user
    /// allows it again.
    ComputerStopped {
        reason: String,
    },
    /// Written by the app: the user pressed Allow again, so this chat may
    /// use the PC again. Every "Stopped: …" notice before it is settled.
    ComputerAllowed,
    /// The agent compacted the conversation (Claude Code's
    /// `compact_boundary`): earlier messages now live on as a summary.
    Compacted {
        /// "manual" or "auto", when the agent says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger: Option<String>,
    },
    /// Written by the core: something the harness did by itself to keep
    /// the turn going (a retry, a fallback, a silent turn, a loop, ...).
    /// Shown to the user only; the agent never sees it.
    Harness {
        notice: crate::HarnessNotice,
    },
    /// Written by the core after a turn that edited files or claimed checks
    /// (harness plan H2): what Bhippi checked of the agent's claims, by
    /// code. Shown as a small pass/fail pill on the turn.
    LandingCheck {
        ok: bool,
        checks: Vec<LandingItem>,
    },
    /// Written by the core when a live widget is created or changed
    /// (docs/chat-widgets-plan.md). The first one for an id places its card
    /// in the transcript; later ones update that card in place.
    Widget {
        widget_id: String,
        revision: i64,
        widget: crate::widgets::Widget,
        /// Host time of this snapshot, in ms since the Unix epoch, so a
        /// client can count a running timer on from it.
        at_ms: u64,
    },
}

/// One check of a [`AgentEvent::LandingCheck`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingItem {
    pub kind: LandingKind,
    pub ok: bool,
    /// One short line: what passed, or what is wrong.
    pub detail: String,
}

/// What a landing check looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LandingKind {
    /// The files the reply says it made or changed exist.
    Files,
    /// `cargo check` on the Rust crates the turn touched.
    Build,
    /// Plan boxes ticked in the turn carry evidence.
    Plan,
    /// Screenshots and test runs the reply claims happened in its tool calls.
    Claims,
}

impl LandingKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Build => "Build",
            Self::Plan => "Plan boxes",
            Self::Claims => "Claims",
        }
    }
}

/// One question an agent asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// The agent's id for it (Codex), else its text.
    pub id: String,
    /// A short label ("Library", "Approach"); may be empty.
    #[serde(default)]
    pub header: String,
    pub question: String,
    /// The choices; empty when only free text is asked for.
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    /// More than one option may be picked.
    #[serde(default)]
    pub multi_select: bool,
    /// The user may type their own answer ("Other").
    #[serde(default)]
    pub allow_other: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// The user's answer to one [`Question`]: the options picked (their
/// labels) and, if typed, their own text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    #[serde(default)]
    pub selected: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
}

impl QuestionAnswer {
    /// The picked labels, then the typed text (trimmed, if any).
    pub fn values(&self) -> Vec<String> {
        let mut values = self.selected.clone();
        if let Some(other) = self.other.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
            values.push(other.to_owned());
        }
        values
    }

    /// One line, as Claude Code expects it: values joined by ", ".
    pub fn joined(&self) -> String {
        self.values().join(", ")
    }

    pub fn is_empty(&self) -> bool {
        self.values().is_empty()
    }
}

/// File extensions sent to agents as images.
/// The `rule` of an [`AgentEvent::ApprovalAutoAllowed`] answered because the
/// chat is in Bypass permissions (`PermissionMode::FullAuto`): whatever the
/// agent still asks is allowed, whenever the mode was switched on.
pub const BYPASS_RULE: &str = "Bypass permissions";

pub const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Every file extension Bhippi shows as a picture (UI fixes U14): the Files
/// viewer, chat file cards and thumbnails. Pictures outside
/// [`IMAGE_EXTENSIONS`] are converted to PNG before an agent gets them.
/// Keep in step with `bhippi_formats::picture::EXTENSIONS` (a test checks).
pub const PICTURE_EXTENSIONS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "ico", "cur", "tif",
    "tiff", "tga", "qoi", "pbm", "pgm", "ppm", "pnm", "pam", "avif", "heic", "heif", "exr", "hdr",
    "dds", "ktx", "ktx2", "basis", "bhdr", "svg", "psd",
];

/// Files with moving pictures, which the player and the Video panel open.
pub const FILM_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "qt", "mkv", "mk3d", "webm", "avi", "divx", "wmv", "asf", "mpg", "mpeg",
    "mpe", "m1v", "m2v", "vob", "m2ts", "m2t", "flv", "f4v", "3gp", "3g2", "ogv", "ogm", "mxf",
    "dv", "rm", "rmvb", "wtv", "nut", "ivf", "y4m", "h264", "264", "hevc", "265",
];

/// Files with nothing but sound, which they open as well.
pub const SOUND_EXTENSIONS: &[&str] = &[
    "mp3", "mp2", "wav", "wave", "w64", "ogg", "oga", "opus", "weba", "flac", "m4a", "m4b", "m4r",
    "aac", "mka", "wma", "aif", "aiff", "aifc", "au", "ac3", "eac3", "dts", "amr", "caf", "wv",
    "ape", "tta",
];

/// Whether Bhippi shows the file as a picture (by its extension).
pub fn is_picture_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether a file is sent as an image (by its extension).
pub fn is_image_path(path: &std::path::Path) -> bool {
    image_media_type(path).is_some()
}

/// The MIME type of an image file, by its extension.
pub fn image_media_type(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// Which side of a handoff a chat is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HandoffDirection {
    /// This chat handed its work to the other one.
    To,
    /// This chat continues work handed over by the other one.
    From,
}

impl AgentEvent {
    /// The tag stored in the `events.type` column.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::UserMessage { .. } => "user-message",
            Self::SessionReady { .. } => "session-ready",
            Self::MessageDelta { .. } => "message-delta",
            Self::MessageDone { .. } => "message-done",
            Self::ThinkingDelta { .. } => "thinking-delta",
            Self::Activity { .. } => "activity",
            Self::ThinkingProgress { .. } => "thinking-progress",
            Self::MessageRead { .. } => "message-read",
            Self::TurnSummary { .. } => "turn-summary",
            Self::ToolStart { .. } => "tool-start",
            Self::ToolUpdate { .. } => "tool-update",
            Self::ToolEnd { .. } => "tool-end",
            Self::ApprovalRequest { .. } => "approval-request",
            Self::ApprovalAutoAllowed { .. } => "approval-auto-allowed",
            Self::Question { .. } => "question",
            Self::QuestionAnswered { .. } => "question-answered",
            Self::PlanApproval { .. } => "plan-approval",
            Self::PlanDecided { .. } => "plan-decided",
            Self::PlanUpdate { .. } => "plan-update",
            Self::FileChanged { .. } => "file-changed",
            Self::Usage { .. } => "usage",
            Self::Status { .. } => "status",
            Self::AccountExhausted { .. } => "account-exhausted",
            Self::UsageLimits { .. } => "usage-limits",
            Self::AccountSwitched { .. } => "account-switched",
            Self::NoAccountAvailable { .. } => "no-account-available",
            Self::AccountResumed { .. } => "account-resumed",
            Self::Handoff { .. } => "handoff",
            Self::HandoffReport { .. } => "handoff-report",
            Self::SubChatReport { .. } => "sub-chat-report",
            Self::PeerEditing { .. } => "peer-editing",
            Self::TaskStarted { .. } => "task-started",
            Self::TaskEvent { .. } => "task-event",
            Self::TaskEnded { .. } => "task-ended",
            Self::Error { .. } => "error",
            Self::ConversationRewound { .. } => "conversation-rewound",
            Self::TurnInterrupted => "turn-interrupted",
            Self::ComputerStopped { .. } => "computer-stopped",
            Self::ComputerAllowed => "computer-allowed",
            Self::Compacted { .. } => "compacted",
            Self::Harness { .. } => "harness",
            Self::CommandsAvailable { .. } => "commands-available",
            Self::ConversationCleared { .. } => "conversation-cleared",
            Self::LandingCheck { .. } => "landing-check",
            Self::Widget { .. } => "widget",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_name_matches_the_serialized_tag() {
        let events = [
            AgentEvent::MessageDelta { message_id: "m".into(), text: "hi".into() },
            AgentEvent::ToolStart {
                tool_call_id: "t".into(),
                kind: ToolKind::Bash,
                title: "ls".into(),
                input: None,
            },
            AgentEvent::Status { status: ChatStatus::Waiting },
            AgentEvent::ConversationCleared { erased: false },
            AgentEvent::LandingCheck {
                ok: false,
                checks: vec![LandingItem {
                    kind: LandingKind::Files,
                    ok: false,
                    detail: "src/a.rs is missing".into(),
                }],
            },
            AgentEvent::CommandsAvailable { commands: Vec::new() },
            AgentEvent::AccountExhausted {
                reason: ExhaustedReason::UsageLimit,
                resets_at: Some(1),
            },
            AgentEvent::AccountSwitched {
                from: "Personal".into(),
                to: "Work".into(),
                reason: ExhaustedReason::RateLimit,
                resets_at: Some(2),
            },
            AgentEvent::NoAccountAvailable { resets_at: None },
            AgentEvent::UsageLimits {
                plan: Some("Team".into()),
                windows: vec![crate::LimitWindow {
                    kind: "five_hour".into(),
                    label: "5-hour limit".into(),
                    used_pct: 3.0,
                    resets_at: Some(1_795_805_400),
                }],
            },
            AgentEvent::AccountResumed { account: "Work".into() },
            AgentEvent::Handoff {
                handoff_id: "h".into(),
                direction: HandoffDirection::To,
                chat_id: "c".into(),
                chat_name: "Venus".into(),
            },
            AgentEvent::HandoffReport {
                handoff_id: "h".into(),
                chat_id: "c".into(),
                chat_name: "Venus".into(),
                summary: "Done.".into(),
                ok: true,
            },
            AgentEvent::TaskStarted {
                task_id: "toolu_1".into(),
                kind: TaskKind::Agent,
                description: "Find the bug".into(),
                subagent_type: Some("general-purpose".into()),
                model: None,
                started_at_ms: Some(1_700_000_000_000),
                stoppable: true,
            },
            AgentEvent::TaskEvent {
                task_id: "toolu_1".into(),
                event: Box::new(AgentEvent::MessageDone {
                    message_id: "m".into(),
                    text: "Looking".into(),
                }),
                at_ms: Some(5),
            },
            AgentEvent::TaskEnded {
                task_id: "toolu_1".into(),
                status: TaskStatus::Failed,
                duration_ms: Some(1200),
                summary: None,
            },
            AgentEvent::TaskEnded {
                task_id: "toolu_2".into(),
                status: TaskStatus::Unknown,
                duration_ms: None,
                summary: Some("Its session ended before it reported back.".into()),
            },
            AgentEvent::SubChatReport {
                chat_id: "c".into(),
                chat_name: "Venus".into(),
                summary: "Done.".into(),
                ok: true,
            },
            AgentEvent::ApprovalAutoAllowed {
                approval_id: "a1".into(),
                rule: "Bash(npm test)".into(),
            },
            AgentEvent::Question {
                question_id: "q1".into(),
                tool_call_id: Some("t1".into()),
                questions: vec![Question {
                    id: "Which?".into(),
                    header: "Pick".into(),
                    question: "Which?".into(),
                    options: vec![QuestionOption { label: "A".into(), description: "a".into() }],
                    multi_select: true,
                    allow_other: true,
                }],
            },
            AgentEvent::QuestionAnswered {
                question_id: "q1".into(),
                answers: Some(vec![QuestionAnswer {
                    selected: vec!["A".into()],
                    other: Some("mine".into()),
                }]),
            },
            AgentEvent::PlanApproval {
                approval_id: "p1".into(),
                tool_call_id: Some("t2".into()),
                plan: "# Plan
- one"
                    .into(),
            },
            AgentEvent::PlanDecided {
                approval_id: "p1".into(),
                decision: PlanDecision::Approve { mode: PermissionMode::Auto },
            },
            AgentEvent::PlanDecided {
                approval_id: "p1".into(),
                decision: PlanDecision::KeepPlanning { feedback: "smaller".into() },
            },
            AgentEvent::PlanUpdate {
                items: vec![PlanItem {
                    content: "Test".into(),
                    status: PlanItemStatus::InProgress,
                    active_form: Some("Testing".into()),
                }],
            },
            AgentEvent::UserMessage {
                message_id: "u".into(),
                text: "see".into(),
                files: vec!["C:\\a.png".into()],
            },
            AgentEvent::Error { message: "x".into(), fatal: false },
            AgentEvent::ConversationRewound { message_id: "u".into(), error: None },
            AgentEvent::ConversationRewound { message_id: "u".into(), error: Some("no".into()) },
            AgentEvent::TurnInterrupted,
            AgentEvent::ComputerStopped { reason: "you moved the mouse".into() },
            AgentEvent::ComputerAllowed,
            AgentEvent::Compacted { trigger: Some("auto".into()) },
        ];
        for event in events {
            let json = serde_json::to_value(&event).unwrap();
            assert_eq!(json["t"], event.type_name());
            let back: AgentEvent = serde_json::from_value(json).unwrap();
            assert_eq!(back, event);
        }
    }

    #[test]
    fn answers_join_labels_then_typed_text() {
        let answer =
            QuestionAnswer { selected: vec!["A".into(), "B".into()], other: Some(" c ".into()) };
        assert_eq!(answer.joined(), "A, B, c");
        assert!(QuestionAnswer { selected: vec![], other: Some("  ".into()) }.is_empty());
        assert!(is_image_path(std::path::Path::new("x/Shot.PNG")));
        assert!(!is_image_path(std::path::Path::new("x/a.rs")));
        assert_eq!(image_media_type(std::path::Path::new("a.jpeg")), Some("image/jpeg"));
    }

    #[test]
    fn exhausted_reason_round_trips_through_storage_strings() {
        for reason in ExhaustedReason::ALL {
            assert_eq!(ExhaustedReason::parse(reason.as_str()), Some(reason));
            let json = serde_json::to_value(reason).unwrap();
            assert_eq!(json, reason.as_str());
        }
        assert_eq!(ExhaustedReason::parse("nope"), None);
    }

    #[test]
    fn permission_mode_round_trips_and_falls_back_to_ask() {
        for mode in PermissionMode::ALL {
            assert_eq!(PermissionMode::parse(mode.as_str()), mode);
        }
        assert_eq!(PermissionMode::parse("yolo"), PermissionMode::Ask);
    }

    #[test]
    fn chat_status_round_trips_through_storage_strings() {
        for status in [
            ChatStatus::Idle,
            ChatStatus::Queued,
            ChatStatus::Running,
            ChatStatus::Waiting,
            ChatStatus::Error,
            ChatStatus::Done,
        ] {
            assert_eq!(ChatStatus::parse(status.as_str()), status);
        }
        assert_eq!(ChatStatus::parse("something-new"), ChatStatus::Idle);
    }
}
