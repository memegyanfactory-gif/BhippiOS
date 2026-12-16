//! The contract between the core runtime and every agent adapter.
//!
//! An adapter wraps one CLI. `start` launches a session and returns two
//! channels: commands in, normalized [`AgentEvent`]s out. Channels are
//! `async-channel`, so either side may live on any executor.

use std::path::PathBuf;

use async_trait::async_trait;

use crate::{AgentEvent, ApprovalDecision, PermissionMode, QuestionAnswer};

/// A CLI found on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub path: PathBuf,
    pub version: Option<String>,
    /// `None` when the adapter cannot tell without starting a session.
    pub logged_in: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub images: bool,
    pub resume: bool,
    pub mcp: bool,
    pub usage: bool,
    pub plan: bool,
    /// A message sent while a turn runs reaches that turn (`SessionCommand::Steer`):
    /// the agent reads it at its next step. Without it the message waits for
    /// the turn to end.
    pub steer: bool,
    /// The agent can take its own conversation back to before a user message
    /// (`SessionCommand::RewindConversation`, by the id sent as
    /// [`UserInput::id`]). Without it the core rewinds by starting a fresh
    /// session that gets the conversation still visible as a summary.
    pub rewind: bool,
    /// A session can start as a copy of another one
    /// ([`StartOptions::fork_from`]). Without it a forked chat starts fresh
    /// with a summary.
    pub fork: bool,
    /// [`SessionCommand::Pause`] takes effect before the agent's next change
    /// (edit, command, write) instead of only at the end of the turn.
    pub pause_at_step: bool,
}

/// A model an agent offers, as its CLI reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// What to pass back as `StartOptions::model` / `SetModel`.
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    /// The CLI's own default when no model is chosen.
    pub is_default: bool,
    /// Reasoning effort levels the model accepts (e.g. "low", "medium", "high"), if any.
    pub reasoning_efforts: Vec<String>,
    /// The effort the model uses when none is chosen, when the CLI says
    /// (Codex does; Claude Code 2.1.331 does not).
    pub default_effort: Option<String>,
}

/// An MCP server the session should connect to (ours runs on localhost).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerRef {
    pub name: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// The same server as a stdio command, for agents that cannot connect to
    /// HTTP servers (a bridge that forwards to `url`).
    pub stdio: Option<StdioServer>,
}

/// A stdio MCP server: a command the agent starts itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdioServer {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartOptions {
    /// The project folder (or worktree) the agent works in.
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub mode: PermissionMode,
    pub mcp_servers: Vec<McpServerRef>,
    /// The CLI's own session id, to continue a previous conversation.
    pub resume_id: Option<String>,
    /// Reasoning effort for models that take one (e.g. "low", "high"); `None` for the default.
    pub reasoning_effort: Option<String>,
    /// Extra environment, e.g. the config-dir variable that selects an account profile.
    pub env: Vec<(String, String)>,
    /// Always-allowed tool patterns from the project's allow rules
    /// (Settings › Permissions), in Claude Code's syntax: `Bash(npm test)`,
    /// `Edit(src/**)`, `WebFetch`. Adapters whose CLI takes such a list pass
    /// it on (Claude: `--allowedTools`); the core also answers matching
    /// approval requests from any agent.
    pub allowed_tools: Vec<String>,
    /// The user opted in to Bypass permissions (Settings › Permissions):
    /// the session may be switched into it later. Claude refuses a live
    /// switch to bypass unless it was launched allowing it.
    pub allow_bypass: bool,
    /// Standing guidance for the agent from the app (Settings › Projects ›
    /// "Agents plan multi-step work as a task list": [`PLAN_GUIDANCE`]).
    /// Claude gets it with `--append-system-prompt`; ACP agents get it once,
    /// ahead of a new session's first prompt; Codex adapts PLAN_GUIDANCE and forwards
    /// the rest on thread start and resume.
    pub instructions: Option<String>,
    /// Start as a copy of this native session (a forked chat's first start;
    /// only for agents with [`Capabilities::fork`]). `resume_id` is `None`
    /// then; the copy gets a session id of its own.
    pub fork_from: Option<String>,
    /// More folders the agent may work in besides `cwd` (`/add-dir`).
    /// Claude gets `--add-dir` for each; the core also names them in the
    /// next message for agents without such a flag.
    pub add_dirs: Vec<PathBuf>,
}

/// What every agent is told when "Agents plan multi-step work as a task
/// list" is on (the default): keep a live task list, like Claude Code does.
pub const PLAN_GUIDANCE: &str = "For requests with more than one step, start by writing a task \
    list with your task tools (TodoWrite, or TaskCreate/TaskUpdate) before doing the work: short \
    steps in the order you will do them, one task in progress at a time, each marked done as soon \
    as it is. The list is a live plan the user watches: whenever the plan changes (a step turns \
    out to be unnecessary, new steps appear, or the user redirects you), rewrite the list at once \
    so it always matches what you will actually do.";

/// What every agent started by the app is told, whatever the settings: the
/// user's request and the limits they set decide the work, not the tools the
/// app happens to offer. Sent after [`PLAN_GUIDANCE`] (Codex looks for that
/// one at the start).
pub const INTENT_GUIDANCE: &str = "Do what the user asked, the way they asked. When they ask you \
    to run, use or produce something, do it with what already exists; change code only when they \
    ask for that or when the result cannot be produced otherwise, and say why before you do. A \
    limit they set (\"do not open the app\", \"do not code\", \"just run it\") holds for the rest \
    of the chat until they lift it. A message sent while you work is a change of direction: \
    follow it at once, and make your plan match what they want, not what you were doing.";

/// What agents on Windows are told when Bhippi cannot shorten their
/// commands itself (it does for Claude): the system's limit on a command.
pub const LONG_COMMAND_GUIDANCE: &str = "On Windows one shell command can hold about 30,000 \
    characters, less with many quotes. Write a long script or long file contents to a file with \
    your file editing tool, then run it with a short command.";

impl StartOptions {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            model: None,
            mode: PermissionMode::default(),
            mcp_servers: Vec::new(),
            resume_id: None,
            reasoning_effort: None,
            env: Vec::new(),
            allowed_tools: Vec::new(),
            allow_bypass: false,
            instructions: None,
            fork_from: None,
            add_dirs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserInput {
    pub text: String,
    /// Files the user attached or mentioned with `@`. Images among them
    /// ([`crate::is_image_path`]) go as images to agents that take them.
    pub files: Vec<PathBuf>,
    /// The recorded `UserMessage`'s id, for agents that name messages
    /// (Claude Code's `uuid`): a later rewind names the message by it.
    pub id: Option<String>,
}

impl UserInput {
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// The text and files, with no id.
    pub fn new(text: impl Into<String>, files: Vec<PathBuf>) -> Self {
        Self { text: text.into(), files, id: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCommand {
    /// Start a turn. The adapter answers with events ending in `Status(Idle | Done | Error)`.
    Send(UserInput),
    /// A message for the turn that is running: the agent reads it at its
    /// next step and adjusts (Claude Code reads extra stdin messages
    /// mid-turn; Codex takes `turn/steer`). With no turn running it starts
    /// one, like `Send`. Adapters without [`Capabilities::steer`] treat it
    /// as `Send` (it waits for the turn to end). `message_id` is the
    /// recorded `UserMessage`'s id: the adapter reports `MessageRead` with it
    /// once the agent took the message in. `now`: the agent should take it
    /// at once (Claude's priority "now") rather than after its running steps.
    Steer {
        input: UserInput,
        message_id: String,
        now: bool,
    },
    /// Answer an `ApprovalRequest`.
    Approve {
        approval_id: String,
        decision: ApprovalDecision,
    },
    /// Answer a `Question`: one answer per question, in order. `None`
    /// skips it (the agent is told the user did not answer).
    Answer {
        question_id: String,
        answers: Option<Vec<QuestionAnswer>>,
    },
    /// Answer a `PlanApproval`: go ahead in a mode, or keep planning.
    DecidePlan {
        approval_id: String,
        decision: crate::PlanDecision,
    },
    /// Stop the current turn; the session stays usable. Messages sent
    /// mid-turn that the agent has not taken in yet stay with it: it
    /// reads them right after, as a turn of their own.
    Interrupt,
    /// Stop one background task (a subagent or command) whose `TaskStarted`
    /// said it is stoppable. Adapters that cannot ignore it.
    StopTask(String),
    /// Take the conversation back to just before the user message
    /// `message_id` (sent earlier with that [`UserInput::id`]): it and
    /// everything after it leave the agent's context. Only between turns.
    /// Answered with `AgentEvent::ConversationRewound` (with `error` when it
    /// could not). Adapters without [`Capabilities::rewind`] answer with an
    /// error at once.
    RewindConversation {
        message_id: String,
    },
    SetModel(String),
    SetMode(PermissionMode),
    /// Hold the agent before its next change (adapters with
    /// [`Capabilities::pause_at_step`]): permission requests are held, not
    /// shown, and nothing is approved. Others ignore it; the core then simply
    /// starts no new turn.
    Pause,
    /// End a [`SessionCommand::Pause`]: restore the real permission mode and
    /// answer each held request as that mode would (allow, or ask the user).
    Resume,
    /// End the session and the CLI process. Dropping the sender does the same.
    Dispose,
}

/// A live session. Closing `commands` (or sending `Dispose`) ends it; the
/// adapter closes `events` once the CLI process has exited.
#[derive(Debug, Clone)]
pub struct SessionHandle {
    pub commands: async_channel::Sender<SessionCommand>,
    pub events: async_channel::Receiver<AgentEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdapterError {
    /// The CLI was not found anywhere Bhippi looks (the display name).
    #[error(
        "{0} wasn't found in PATH or its usual install folders. Install it or set its path in Settings › Providers."
    )]
    NotInstalled(String),
    /// The CLI is installed but its account is not signed in (or the sign-in expired).
    #[error("the agent needs you to sign in: {0}")]
    AuthRequired(String),
    #[error("could not start the agent: {0}")]
    Spawn(String),
    #[error("the agent did not follow its protocol: {0}")]
    Protocol(String),
}

/// Whether an error's text (as [`AdapterError`] displays it) says the CLI was
/// not found: for callers that only have the message, such as a failed
/// model list.
pub fn is_not_installed_message(message: &str) -> bool {
    message.contains("wasn't found in PATH or its usual install folders")
}

/// One per CLI. Implementations must be cheap to keep around: no process is
/// started until [`AgentAdapter::start`].
///
/// `start` is called from inside a Tokio runtime and may use `tokio::spawn`.
/// After the session ends for any reason the adapter must close the event
/// channel; a process that dies mid-turn is reported as `Error { fatal: true }`
/// followed by `Status(Error)` before closing.
#[async_trait]
pub trait AgentAdapter: Send + Sync {
    /// Stable id stored with each chat, e.g. `"claude"`.
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    fn capabilities(&self) -> Capabilities;
    async fn detect(&self) -> Option<Install>;

    /// Where the CLI's program is right now, found by a path lookup alone:
    /// never starts a process, so it is cheap enough to ask every few
    /// seconds while the CLI is missing (an update replacing its files).
    /// `None`: not found, or (the default) this adapter cannot tell without
    /// starting something.
    fn program_path(&self) -> Option<std::path::PathBuf> {
        None
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError>;

    /// The models this agent offers, asked from the CLI itself where it can say
    /// (this may start the CLI briefly, but never sends a prompt). `env` selects
    /// an account profile, like `StartOptions::env`. Agents that cannot list
    /// their models return an empty list; the user can still type a model id.
    async fn models(&self, env: &[(String, String)]) -> Result<Vec<ModelInfo>, AdapterError> {
        let _ = env;
        Ok(Vec::new())
    }

    /// Like [`AgentAdapter::models`], but never answered from a cache: for a
    /// "Refresh models" button. Adapters that do not cache just call `models`.
    async fn refresh_models(
        &self,
        env: &[(String, String)],
    ) -> Result<Vec<ModelInfo>, AdapterError> {
        self.models(env).await
    }

    /// A fast route for one short answer with `model` (`None`: the CLI's
    /// default) and no tools or saved session, e.g. naming a branch once a
    /// chat's work is understood. `None` (the default): the agent has no such
    /// route and the core asks through a short session of its own instead.
    async fn quick_answer(
        &self,
        prompt: &str,
        model: Option<&str>,
        env: &[(String, String)],
    ) -> Option<Result<String, AdapterError>> {
        let _ = (prompt, model, env);
        None
    }

    /// Whether the account `env` selects is signed in, and as whom, as the
    /// CLI itself reports it (never starts a session or sends a prompt).
    /// Agents that cannot tell return [`AccountStatusReport::default`].
    async fn account_status(
        &self,
        env: &[(String, String)],
    ) -> Result<AccountStatusReport, AdapterError> {
        let _ = env;
        Ok(AccountStatusReport::default())
    }

    /// Reads account-level plan limits without starting a chat turn, when the
    /// provider exposes such an endpoint. `None` means the provider only
    /// reports limits during ordinary sessions.
    async fn usage_limits(
        &self,
        env: &[(String, String)],
    ) -> Result<Option<AccountUsageLimits>, AdapterError> {
        let _ = env;
        Ok(None)
    }

    /// Signs out the account `env` selects, and only that one. Agents that
    /// cannot return `Spawn` with the reason.
    async fn sign_out(&self, env: &[(String, String)]) -> Result<(), AdapterError> {
        let _ = env;
        Err(AdapterError::Spawn(format!("{} cannot sign out from Bhippi", self.display_name())))
    }
}

/// What [`AgentAdapter::account_status`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountStatusReport {
    /// `None`: the CLI cannot say.
    pub logged_in: Option<bool>,
    pub identity: Option<crate::AccountIdentity>,
}

/// Plan usage limits read directly for one account.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccountUsageLimits {
    pub plan: Option<String>,
    pub windows: Vec<crate::LimitWindow>,
}
