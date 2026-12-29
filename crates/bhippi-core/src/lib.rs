//! Session runtime: starts agent sessions, persists their events, feeds the UI.
//!
//! Each chat gets one actor task on the core's Tokio runtime. The actor owns
//! the chat's adapter session, so everything that happens to a chat (user
//! messages, agent events, approvals) is handled in order. Every event is
//! written to the store before it is forwarded to the UI.
//!
//! A shared scheduler caps how many turns run at once (see
//! [`Core::set_max_running`]); chats beyond the cap are `Queued`.
//!
//! # Accounts
//!
//! An agent may have several accounts (see [`accounts`]). An agent with none
//! runs on its CLI's own sign-in exactly as before. Otherwise every turn runs
//! on an account: the chat's own while it is usable, else one picked by the
//! switching strategy, passed to the CLI through `StartOptions::env`. When
//! the agent reports `AccountExhausted` mid-turn (or a start fails for want of
//! a sign-in) the account is marked, and with auto-switch on the turn moves to
//! the next usable account: an `AccountSwitched` notice is recorded, a new
//! session starts there and gets the interrupted request again. A different
//! profile cannot resume the old native session, so that session gets the
//! recent history first, framed as a continuation (in the same message,
//! ahead of the request). When no account is usable the chat records
//! `NoAccountAvailable`: with a known reset time it waits as `Queued` and
//! resumes by itself at that time (recording `AccountResumed`); without one
//! it ends in `Error`.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use async_channel::{Receiver, Sender};
use bhippi_protocol::{
    Account, AccountKind, AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus,
    ExhaustedReason, Install, McpServerRef, ModelInfo, PermissionMode, PlanDecision,
    SessionCommand, SessionHandle, StartOptions, SwitchStrategy, UserInput,
};
use bhippi_store::{NewAccount, Store};

/// Writes one line about something that went wrong to where the app keeps its
/// log (see [`set_log`]). Never a key, an account's label or a message's text.
macro_rules! log_line {
    ($($text:tt)*) => { $crate::log(&format!($($text)*)) };
}

pub mod accounts;
pub mod allow_rules;
mod ask;
pub use ask::ask_agent;

/// The setting that records the user's opt-in to Bypass permissions; the
/// app writes it ("on"), the core reads it when it starts a session.
pub const BYPASS_ALLOWED_SETTING: &str = "permissions.bypass_allowed";
/// Settings › Projects › "Agents plan multi-step work as a task list": on
/// unless set to "off". When on, sessions start with
/// [`bhippi_protocol::PLAN_GUIDANCE`] as their standing instructions.
pub const PLAN_TASKS_SETTING: &str = "chats.plan_tasks";

/// Whether agents are told to keep a task list (on by default).
pub fn plan_tasks_on(store: &bhippi_store::Store) -> bool {
    store.get_setting(PLAN_TASKS_SETTING).ok().flatten().is_none_or(|v| v != "off")
}
pub mod app_actions;
pub mod app_nav;
pub mod awareness;
pub mod brain;
pub mod brief;
pub mod chat_widgets;
pub mod checkpoints;
pub mod commands;
pub mod delete_chat;
pub mod env_snapshot;
pub mod landing;
pub mod notes;
pub mod report;
mod rewind;
pub mod robust;
pub mod screen;
pub use rewind::{ForkError, RewindOutcome, RewindScope};
mod hub;
mod lost_tasks;
pub mod orchestrator;
pub mod peers;
pub mod presence;
pub mod prices;
pub mod projects;
pub mod providers;
pub mod qp;
pub mod redact;
mod scheduler;
mod session_files;
pub mod subchats;
pub mod swarm;
pub mod vision;
mod worktree;

pub use hub::{
    AGENT_BRIEF_TIMEOUT, BriefDraft, ChatHub, HandoffOutcome, HandoffRequest, HubError, HubNotice,
    NewChat, PeerInfo, Placement, SubChatRequest, WaitOutcome, is_settled,
};

pub use accounts::{
    AccountError, AccountState, AccountStatus, AccountSupport, Clock, DEFAULT_COOLDOWN_SECS,
    KeyringSecrets, SecretStore, SignInCommand, SignInSpec, SystemClock, account_env,
    account_support, continuation_message, duplicate_of, sign_in_browser_dir,
};
pub use scheduler::DEFAULT_MAX_RUNNING;
use scheduler::{Priority, Request, Scheduler};
pub use worktree::{
    AttachOutcome, BRANCH_PREFIX_KEY, ChatWorktree, DEFAULT_BRANCH_PREFIX, OtherWorktree,
    RemoveOutcome, WorktreeCheck, WorktreeError, WorktreeState, attach_worktree,
    branch_name_prompt, branch_prefix, chat_cwd, check_chat_worktree, clean_branch_answer,
    has_placeholder_branch, match_worktree_request, missing_worktree, normalize_branch_prefix,
    other_worktrees, pick_name, placeholder_branch, prepare_worktree, project_worktrees_dir,
    recreate_chat_worktree, remove_chat_worktree, remove_chat_worktree_and_branch,
    rename_placeholder_branch, slug, task_branch_name, use_project_folder,
};

/// The store is shared with the UI thread, which reads lists and history from it.
pub type SharedStore = Arc<Mutex<Store>>;

/// Something the UI should show. Delivered in the order it was persisted.
#[derive(Debug, Clone, PartialEq)]
pub struct CoreUpdate {
    pub chat_id: String,
    pub event: AgentEvent,
    /// The event's sequence number in the chat's stored log, so a view that
    /// loaded history from the store can skip updates it already has. `None`
    /// for events that are not stored (`MessageDelta`) or failed to store.
    pub seq: Option<i64>,
}

/// An agent the app can talk to, and where its CLI was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInfo {
    pub id: String,
    pub display_name: String,
    /// `None` until [`Core::detect_agents`] finds it, or when it is not installed.
    pub install: Option<Install>,
}

/// The longest one agent's detection may take (its `--version` has a
/// shorter limit of its own; this also bounds a start that Windows holds
/// up, e.g. while it scans a large program right after sign-in).
const DETECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// What the core needs to know to run a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTarget {
    pub chat_id: String,
    pub agent_id: String,
    /// The folder the agent works in: the project folder, or the chat's worktree
    /// (see [`chat_cwd`]).
    pub cwd: PathBuf,
    /// Model, reasoning effort and permission mode for the message being sent.
    pub settings: ChatSettings,
}

/// What a message runs with. A live session is switched to new settings
/// before the next turn: model and mode in place, effort or agent by starting
/// the session again (resuming it when the agent stays the same).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatSettings {
    /// `None`: the agent's own default.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: PermissionMode,
}

enum ChatCommand {
    /// The text, the attached files and where to run it.
    Send(String, Vec<PathBuf>, ChatTarget),
    /// Like `Send`, but while a turn runs it goes into that turn at once
    /// (when the agent can take it; else it waits like `Send`).
    Steer(String, Vec<PathBuf>, ChatTarget, bool),
    Approve {
        approval_id: String,
        decision: ApprovalDecision,
    },
    Answer {
        question_id: String,
        answers: Option<Vec<bhippi_protocol::QuestionAnswer>>,
    },
    DecidePlan {
        approval_id: String,
        decision: PlanDecision,
    },
    Interrupt,
    /// Stop one background task of the running session.
    StopTask(String),
    /// Take the chat back to before a message (see [`Core::rewind`]).
    Rewind {
        message_id: String,
        scope: RewindScope,
        resend: Option<(String, Vec<PathBuf>)>,
        target: ChatTarget,
        reply: Sender<Result<RewindOutcome, String>>,
    },
    /// `/clear`, `/compact`, `/add-dir` (see [`commands`]).
    Action(bhippi_protocol::ChatAction, ChatTarget),
    /// The chat's agent, model, effort or mode was changed (see [`Core::retarget`]).
    Retarget(ChatTarget),
    /// The user picked another account for the chat (see [`Core::set_chat_account`]).
    AccountPicked(Account),
    /// An account of this agent was signed in again: a turn that stopped
    /// for its sign-in goes on (H1.6).
    SignedIn(String),
    Close,
}

/// What the core runs with besides the store and the adapters.
pub struct CoreOptions {
    /// Wall-clock time for exhaustion and reset times.
    pub clock: Arc<dyn Clock>,
    /// Where API keys of `api_key` accounts live.
    pub secrets: Arc<dyn SecretStore>,
    /// How long an account is held back when its CLI gives no reset time (seconds).
    pub default_cooldown_secs: i64,
}

impl Default for CoreOptions {
    fn default() -> Self {
        Self {
            clock: Arc::new(SystemClock),
            secrets: Arc::new(KeyringSecrets),
            default_cooldown_secs: DEFAULT_COOLDOWN_SECS,
        }
    }
}

/// The label of the account an agent's CLI signs in with by itself, added
/// when the agent gets its first extra account.
pub const DEFAULT_ACCOUNT_LABEL: &str = "Default sign-in";

/// How long a start that found no CLI keeps looking for it before it fails:
/// a CLI updating itself (Claude Code does, in the background) has no
/// program on disk for a few seconds while its package folder is replaced.
pub const MISSING_CLI_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// How long a message waits for its code checkpoint before it goes without.
const CHECKPOINT_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
/// How often the start looks again meanwhile (a path lookup per try: an
/// adapter answers `NotInstalled` before it starts anything).
const MISSING_CLI_POLL: std::time::Duration = std::time::Duration::from_millis(750);

/// What a chat shows while its start waits for the agent's CLI to come back.
pub fn waiting_for_cli_text(agent_name: &str) -> String {
    format!("{agent_name} is updating… waiting for it")
}

/// Says that the user pressed Stop, ahead of the `Interrupt` command in the
/// chat's queue: the actor reads no commands while it starts a CLI or asks
/// accounts for their limits, which can take half a minute.
#[derive(Default)]
struct StopSignal {
    requested: std::sync::atomic::AtomicU64,
    handled: std::sync::atomic::AtomicU64,
    notify: tokio::sync::Notify,
}

impl StopSignal {
    fn request(&self) {
        self.requested.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// The actor reached the `Interrupt` command that goes with a request.
    fn handled(&self) {
        self.handled.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn pending(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.requested.load(SeqCst) > self.handled.load(SeqCst)
    }

    /// `work`'s result, or `None` (dropping it) once the user pressed Stop.
    async fn unless_stopped<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let stopped = async {
            loop {
                // Created before the check, so no request slips in between.
                let next = self.notify.notified();
                if self.pending() {
                    return;
                }
                next.await;
            }
        };
        tokio::select! {
            biased;
            () = stopped => None,
            done = work => Some(done),
        }
    }
}

struct Inner {
    store: SharedStore,
    adapters: HashMap<String, Arc<dyn AgentAdapter>>,
    /// Adapter ids in the order they were registered, for listing.
    agent_order: Vec<String>,
    updates: Sender<CoreUpdate>,
    chats: Mutex<HashMap<String, Sender<ChatCommand>>>,
    /// Each open chat's Stop signal, made with its entry in `chats`.
    stops: Mutex<HashMap<String, Arc<StopSignal>>>,
    running_accounts: Mutex<HashMap<String, Account>>,
    scheduler: Mutex<Scheduler>,
    clock: Arc<dyn Clock>,
    secrets: Arc<dyn SecretStore>,
    cooldown_secs: i64,
    /// Agent ids whose accounts changed, for the UI.
    account_updates: (Sender<String>, Receiver<String>),
    /// Wakes the task that announces accounts coming back after a reset.
    accounts_changed: tokio::sync::Notify,
    /// The MCP servers each chat's agent is given (the app's own server).
    mcp: Mutex<Option<McpProvider>>,
    /// More standing guidance per chat (e.g. "you have Bhippi's computer-use tools").
    guidance: Mutex<Option<GuidanceProvider>>,
    /// Desktop control must end with its owning turn, including hidden lead chats.
    on_control_end: Mutex<Option<ControlEnd>>,
    /// Told when the user stops a chat or its agent's session ends.
    on_chat_stopped: Mutex<Vec<ControlEnd>>,
    control_turns: Arc<Mutex<std::collections::HashSet<String>>>,
    /// Keep concurrent spawn checks atomic until the new child is queued.
    spawn_gate: Mutex<()>,
    /// Run-local role labels, independent of user-edited chat titles.
    team_roles: Mutex<HashMap<String, &'static str>>,
    /// What chats and projects the hub changed, for the UI.
    notices: (Sender<HubNotice>, Receiver<HubNotice>),
    /// Where per-chat worktrees go, for chats the hub creates.
    worktrees_root: Mutex<Option<PathBuf>>,
    /// What the UI shows, for the Orchestrator's `app_state`.
    app_view: Mutex<app_nav::AppView>,
    /// Bumped on every status change, so `subchat_wait` can sleep until one.
    status_seq: (Mutex<u64>, Condvar),
    /// Parent chats with sub-chat results to hand to their agent.
    deliveries: (Sender<String>, Receiver<String>),
    /// Code checkpoints before each turn (see [`checkpoints`]); `None`: off.
    checkpoints: Mutex<Option<checkpoints::Checkpoints>>,
    /// Where the chats' files live (see [`Core::set_file_places`]).
    file_places: std::sync::OnceLock<commands::FilePlaces>,
    /// What each chat is doing now (folder, files this turn, activity), for
    /// `peers` and the "also editing" notice.
    live: Mutex<peers::LiveChats>,
    /// Project chats' messages end with the standing "what is open" line
    /// (plan U12.5); the app turns it on.
    awareness: std::sync::atomic::AtomicBool,
    /// How long a start waits for a missing CLI ([`MISSING_CLI_WAIT`]).
    missing_cli_wait: Mutex<std::time::Duration>,
    /// The first retry's wait after a temporary error ([`robust::DEFAULT_RETRY_BASE`]).
    retry_base: Mutex<std::time::Duration>,
    /// How long a message waits for its code checkpoint.
    checkpoint_wait: Mutex<std::time::Duration>,
    /// The chats' quality passes (QP).
    qp: qp::Qp,
}

/// Gives the MCP servers for a chat's session, by chat id.
pub type McpProvider = Arc<dyn Fn(&str) -> Vec<McpServerRef> + Send + Sync>;
/// Extra standing guidance for a chat's new session (asked per chat at start).
pub type GuidanceProvider = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

type LogSink = Box<dyn Fn(&str) + Send + Sync>;
static LOG: std::sync::OnceLock<LogSink> = std::sync::OnceLock::new();

/// Where this crate's error lines go, besides stderr (which an installed
/// Windows app does not have). Set once, at start.
pub fn set_log(sink: impl Fn(&str) + Send + Sync + 'static) {
    let _ = LOG.set(Box::new(sink));
}

pub(crate) fn log(line: &str) {
    eprintln!("{line}");
    if let Some(sink) = LOG.get() {
        sink(line);
    }
}

/// Told a chat's id.
pub type ControlEnd = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Core {
    runtime: tokio::runtime::Runtime,
    inner: Arc<Inner>,
}

impl Core {
    /// Returns the core and the stream of updates for the UI. Uses the system
    /// clock and Windows Credential Manager for API keys.
    pub fn new(
        store: SharedStore,
        adapters: Vec<Arc<dyn AgentAdapter>>,
    ) -> std::io::Result<(Self, Receiver<CoreUpdate>)> {
        Self::with_options(store, adapters, CoreOptions::default())
    }

    pub fn with_options(
        store: SharedStore,
        adapters: Vec<Arc<dyn AgentAdapter>>,
        options: CoreOptions,
    ) -> std::io::Result<(Self, Receiver<CoreUpdate>)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("bhippi-core")
            .enable_all()
            .build()?;

        // Agents from a previous run are gone; their chats must not look busy.
        if let Err(err) = lock(&store).reset_active_statuses() {
            log_line!("could not reset stale chat statuses: {err}");
        }
        // Their chats' logs must not end mid-turn either, or a reopened chat
        // looks busy and its next message waits on a turn that is gone.
        let stale = lock(&store).end_stale_turns();
        match stale {
            // Each was cut off: offer it again (H1.7).
            Ok(ended) => robust_cut_off(&mut lock(&store), &ended),
            Err(err) => log_line!("could not end the last run's turns: {err}"),
        }
        // So are the background tasks they ran: none may look running.
        if let Err(err) = lost_tasks::end_unended(&mut lock(&store)) {
            log_line!("could not end the last run's background tasks: {err}");
        }
        let qp = qp::Qp::load(&mut lock(&store));

        let (updates, updates_rx) = async_channel::unbounded();
        let agent_order = adapters.iter().map(|a| a.id().to_string()).collect();
        let adapters = adapters.into_iter().map(|a| (a.id().to_string(), a)).collect();
        let inner = Arc::new(Inner {
            store,
            adapters,
            agent_order,
            updates,
            chats: Mutex::new(HashMap::new()),
            stops: Mutex::new(HashMap::new()),
            running_accounts: Mutex::new(HashMap::new()),
            scheduler: Mutex::new(Scheduler::new(DEFAULT_MAX_RUNNING)),
            clock: options.clock,
            secrets: options.secrets,
            cooldown_secs: options.default_cooldown_secs.max(1),
            account_updates: async_channel::bounded(256),
            accounts_changed: tokio::sync::Notify::new(),
            mcp: Mutex::new(None),
            guidance: Mutex::new(None),
            on_control_end: Mutex::new(None),
            on_chat_stopped: Mutex::new(Vec::new()),
            control_turns: Default::default(),
            spawn_gate: Mutex::new(()),
            team_roles: Mutex::new(HashMap::new()),
            notices: async_channel::unbounded(),
            worktrees_root: Mutex::new(None),
            app_view: Mutex::new(app_nav::AppView::default()),
            awareness: std::sync::atomic::AtomicBool::new(false),
            status_seq: (Mutex::new(0), Condvar::new()),
            deliveries: async_channel::unbounded(),
            checkpoints: Mutex::new(None),
            file_places: std::sync::OnceLock::new(),
            live: Mutex::new(peers::LiveChats::default()),
            missing_cli_wait: Mutex::new(MISSING_CLI_WAIT),
            retry_base: Mutex::new(robust::DEFAULT_RETRY_BASE),
            checkpoint_wait: Mutex::new(CHECKPOINT_WAIT),
            qp,
        });
        runtime.spawn(announce_resets(inner.clone()));
        runtime.spawn(deliver_results(inner.clone(), runtime.handle().clone()));
        runtime.spawn(qp::work(inner.clone(), runtime.handle().clone()));
        Ok((Self { runtime, inner }, updates_rx))
    }

    /// Changes how long a start keeps looking for a CLI it did not find
    /// ([`MISSING_CLI_WAIT`] by default) before the chat shows the error.
    pub fn set_missing_cli_wait(&self, wait: std::time::Duration) {
        *lock(&self.inner.missing_cli_wait) = wait;
    }

    /// Changes the waits of the quality passes (for tests).
    pub fn set_qp_timing(&self, timing: qp::Timing) {
        self.inner.qp.set_timing(timing);
    }

    /// Changes the first retry's wait after a temporary error
    /// ([`robust::DEFAULT_RETRY_BASE`] by default; later ones grow from it).
    pub fn set_retry_backoff(&self, base: std::time::Duration) {
        *lock(&self.inner.retry_base) = base;
    }

    /// Where each agent's CLI is right now, by a path lookup alone (no
    /// program is started, so it is cheap enough to ask every few seconds).
    /// `None` for an agent whose CLI is not found, or whose adapter cannot
    /// tell without starting something. The answer arrives once.
    pub fn locate_agents(&self) -> Receiver<Vec<(String, Option<PathBuf>)>> {
        let (tx, rx) = async_channel::bounded(1);
        let inner = self.inner.clone();
        self.runtime.spawn_blocking(move || {
            let found =
                inner.agents().map(|(info, adapter)| (info.id, adapter.program_path())).collect();
            let _ = tx.send_blocking(found);
        });
        rx
    }

    /// Every registered agent, in registration order, without checking what is installed.
    pub fn agents(&self) -> Vec<AgentInfo> {
        self.inner.agents().map(|(info, _)| info).collect()
    }

    /// Looks for each agent's CLI on this machine. The result arrives once, on the returned channel.
    pub fn detect_agents(&self) -> Receiver<Vec<AgentInfo>> {
        let (tx, rx) = async_channel::bounded(1);
        let inner = self.inner.clone();
        self.runtime.spawn(async move {
            // All at once: each may run its CLI's `--version`, which can be slow.
            // A check that hangs or fails still reports its agent (as not
            // found this time), so one bad CLI cannot hold up or drop the rest.
            let checks: Vec<_> = inner
                .agents()
                .map(|(info, adapter)| {
                    let check = tokio::spawn(async move {
                        tokio::time::timeout(DETECT_TIMEOUT, adapter.detect()).await.ok().flatten()
                    });
                    (info, check)
                })
                .collect();
            let mut found = Vec::new();
            for (mut info, check) in checks {
                info.install = check.await.ok().flatten();
                found.push(info);
            }
            let _ = tx.send(found).await;
        });
        rx
    }

    /// A cloneable handle for starting chats, handoffs and projects from any thread.
    pub fn hub(&self) -> ChatHub {
        ChatHub { inner: self.inner.clone(), runtime: self.runtime.handle().clone() }
    }

    /// What the hub changed (new chats, new projects, a project to show).
    /// One receiver is shared, so only one consumer should read it.
    pub fn notices(&self) -> Receiver<HubNotice> {
        self.inner.notices.1.clone()
    }

    /// Where chats the hub creates get their worktrees.
    pub fn set_worktrees_root(&self, root: PathBuf) {
        *lock(&self.inner.worktrees_root) = Some(root);
    }

    /// Sets what MCP servers new sessions get (asked per chat when a session
    /// starts, so turning it off takes effect with the next session).
    pub fn set_mcp_provider(&self, provider: Option<McpProvider>) {
        *lock(&self.inner.mcp) = provider;
    }

    /// Whether project chats' messages end with the standing line saying
    /// who the chat is and which chats are open (plan U12.5). Off until the
    /// app turns it on, so tests see the messages as sent.
    pub fn set_chat_awareness(&self, on: bool) {
        self.inner.awareness.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Sets the extra standing guidance new sessions get (asked per chat
    /// when a session starts), after the plan guidance.
    pub fn set_guidance_provider(&self, provider: Option<GuidanceProvider>) {
        *lock(&self.inner.guidance) = provider;
    }

    /// Called after persisting a settled status, outside the store lock.
    pub fn set_control_end(&self, callback: ControlEnd) {
        *lock(&self.inner.on_control_end) = Some(callback);
    }

    /// Independent of persisted status, which can lag cancellation or a lost CLI.
    pub fn control_turn_guard(&self) -> impl Fn(&str) -> bool + Send + Sync + 'static {
        let turns = self.inner.control_turns.clone();
        move |id| lock(&turns).contains(id)
    }

    /// How many turns may run at once.
    pub fn max_running(&self) -> usize {
        lock(&self.inner.scheduler).max()
    }

    /// Changes how many turns may run at once (0 is treated as 1). Raising it
    /// starts queued turns right away; lowering it never stops a running turn,
    /// it only holds queued ones back until enough turns finish.
    ///
    /// A turn holds a slot from the moment its message is handed to the agent
    /// (including starting the agent's process) until the turn ends with
    /// `Idle`, `Done` or `Error`, or the session ends. A turn that is `Waiting`
    /// for the user's approval **keeps** its slot: the agent's process is still
    /// mid-turn and resumes the moment the user answers, so releasing the slot
    /// would let more than the limit run at once, and an approved turn would
    /// then have to wait in the queue behind chats that started later. An idle
    /// session's process may stay alive without a slot.
    pub fn set_max_running(&self, n: usize) {
        lock(&self.inner.scheduler).set_max(n);
    }

    /// How many turns hold a slot right now.
    pub fn running_turns(&self) -> usize {
        lock(&self.inner.scheduler).running()
    }

    /// How many chats are waiting for a slot.
    pub fn queued_chats(&self) -> usize {
        lock(&self.inner.scheduler).queued()
    }

    /// Asks an agent's CLI which models it offers. The answer arrives once on
    /// the returned channel; an unknown agent answers with an error.
    pub fn list_models(&self, agent_id: &str) -> Receiver<Result<Vec<ModelInfo>, String>> {
        self.models_of(agent_id, false)
    }

    /// Like [`Core::list_models`], but never answered from an adapter's cache
    /// (a Refresh or "Check again" button the user pressed).
    pub fn list_models_fresh(&self, agent_id: &str) -> Receiver<Result<Vec<ModelInfo>, String>> {
        self.models_of(agent_id, true)
    }

    fn models_of(&self, agent_id: &str, fresh: bool) -> Receiver<Result<Vec<ModelInfo>, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let adapter = self.inner.adapters.get(agent_id).cloned();
        // Asked through the account chats would use first, so a CLI whose
        // own sign-in is unused still lists what the signed-in account offers.
        let env = self.first_usable_env(agent_id);
        let agent_id = agent_id.to_string();
        self.runtime.spawn(async move {
            let result = match adapter {
                Some(adapter) if fresh => {
                    adapter.refresh_models(&env).await.map_err(|e| e.to_string())
                }
                Some(adapter) => adapter.models(&env).await.map_err(|e| e.to_string()),
                None => Err(format!("No agent named \"{agent_id}\" is set up.")),
            };
            let _ = tx.send(result).await;
        });
        rx
    }

    /// Sends the user's message to the chat's agent, starting the agent if needed.
    ///
    /// The message waits (and the chat shows `Queued`) when every slot is taken,
    /// and a message sent while the chat is queued or mid-turn waits behind that
    /// turn, so the agent always gets a chat's messages one turn at a time, in order.
    pub fn send_message(&self, target: ChatTarget, text: String) {
        self.send_message_with_files(target, text, Vec::new());
    }

    /// [`Core::send_message`] with files attached (images included); the
    /// agent gets them with the text, and the chat's log lists them.
    pub fn send_message_with_files(&self, target: ChatTarget, text: String, files: Vec<PathBuf>) {
        self.command(target.clone(), ChatCommand::Send(text, files, target));
    }

    /// Sends a message into the chat's running turn: the agent reads it at
    /// its next step and adjusts. It is recorded at once like any message.
    /// With no turn running, or for an agent that cannot take messages
    /// mid-turn ([`Core::can_steer`]), it behaves like
    /// [`Core::send_message_with_files`].
    /// `now`: the agent should take it at once ("Send now", Ctrl+Enter)
    /// instead of after its running steps.
    pub fn steer_message_with_files(
        &self,
        target: ChatTarget,
        text: String,
        files: Vec<PathBuf>,
        now: bool,
    ) {
        self.command(target.clone(), ChatCommand::Steer(text, files, target, now));
    }

    /// Whether this agent reads messages sent while its turn runs.
    pub fn can_steer(&self, agent_id: &str) -> bool {
        self.inner.adapters.get(agent_id).is_some_and(|a| a.capabilities().steer)
    }

    /// Answers a question the chat's agent asked (`None`: skipped). The
    /// answer is kept in the chat's log.
    pub fn answer_question(
        &self,
        chat_id: &str,
        question_id: String,
        answers: Option<Vec<bhippi_protocol::QuestionAnswer>>,
    ) {
        if question_id.starts_with("codex-async:") {
            // No outstanding RPC. The card sends the reply as normal user
            // input, and this receipt also works after a process restart.
            self.inner.record(chat_id, AgentEvent::QuestionAnswered { question_id, answers });
            return;
        }
        self.command_existing(chat_id, ChatCommand::Answer { question_id, answers });
    }

    pub fn approve(&self, chat_id: &str, approval_id: String, decision: ApprovalDecision) {
        self.command_existing(chat_id, ChatCommand::Approve { approval_id, decision });
    }

    /// Answers a plan card (Claude Code's `ExitPlanMode`). The choice is
    /// kept in the chat's log; approving moves the live session to the
    /// chosen mode (the caller stores it as the chat's mode).
    pub fn decide_plan(&self, chat_id: &str, approval_id: String, decision: PlanDecision) {
        self.command_existing(chat_id, ChatCommand::DecidePlan { approval_id, decision });
    }

    /// Stops the current turn. Messages sent while it ran go to the agent
    /// right after (the ones it had not read yet, and any waiting here for
    /// the turn to end). A queued chat leaves the queue, drops its message
    /// and goes back to `Idle` without starting its agent. The chat stays
    /// usable.
    pub fn interrupt(&self, chat_id: &str) {
        self.inner.interrupt(chat_id);
    }

    /// Stops one background task (a subagent or command) of the chat's
    /// session, when its agent can (`TaskStarted::stoppable`).
    pub fn stop_task(&self, chat_id: &str, task_id: &str) {
        self.command_existing(chat_id, ChatCommand::StopTask(task_id.to_string()));
    }

    /// Whether the chat has been used since the app started and not closed:
    /// its agent session (and what that session runs in the background) may
    /// be alive. False for a chat only loaded from history.
    pub fn is_open(&self, chat_id: &str) -> bool {
        lock(&self.inner.chats).contains_key(chat_id)
    }

    /// Ends the chat's agent session, e.g. when the chat is archived. A queued
    /// chat leaves the queue. Its worktree, if any, is left alone.
    pub fn close_chat(&self, chat_id: &str) {
        self.inner.close_chat(chat_id);
    }

    // ----- Accounts -----

    /// What kinds of account the agent's CLI supports, its variables and sign-in command.
    pub fn account_support(&self, agent_id: &str) -> AccountSupport {
        account_support(agent_id)
    }

    /// The agent's accounts in the user's order, with their live state. Empty
    /// when the agent uses only its CLI's own sign-in.
    pub fn accounts(&self, agent_id: &str) -> Vec<AccountStatus> {
        let now = self.inner.clock.now_secs();
        let accounts =
            lock(&self.inner.store).list_accounts(Some(agent_id)).unwrap_or_else(|err| {
                log_line!("could not read accounts: {err}");
                Vec::new()
            });
        accounts
            .into_iter()
            .map(|account| AccountStatus { state: AccountState::of(&account, now), account })
            .collect()
    }

    /// One account, if it exists.
    pub fn account_by_id(&self, account_id: &str) -> Option<Account> {
        self.account(account_id).ok()
    }

    /// Pins a chat to one of its agent's accounts (the composer's account
    /// choice): its next turn runs there, restarting a live session on
    /// another account with that account's environment (`CLAUDE_CONFIG_DIR`,
    /// `CODEX_HOME`, ...) and a summary of the conversation so far. `None`
    /// lets the switching strategy choose again.
    ///
    /// A pick is a request to ask the provider: what Bhippi remembers about
    /// the account's limit is dropped, so only the provider's own answer can
    /// say it is used up (auto-switch then moves on as usual). A chat that
    /// waits for an account tries again at once.
    pub fn set_chat_account(
        &self,
        chat_id: &str,
        account_id: Option<&str>,
    ) -> Result<(), AccountError> {
        let store = lock(&self.inner.store);
        let chat = store.chat(chat_id)?.ok_or_else(|| {
            AccountError::Store(bhippi_store::StoreError::UnknownChat(chat_id.to_string()))
        })?;
        let mut picked = None;
        if let Some(account_id) = account_id {
            let account = store
                .account(account_id)?
                .filter(|a| a.agent_id == chat.agent_id)
                .ok_or_else(|| AccountError::UnknownAccount(account_id.to_string()))?;
            if !account.enabled {
                return Err(AccountError::Disabled(account.id));
            }
            if account.exhausted_until.is_some() && !account.needs_login {
                store.clear_account_exhausted(&account.id)?;
            }
            picked = Some(account);
        }
        // The chat's native session lives in the folder of the account it
        // last ran on. Once the chat is on an account with another folder,
        // "the chat's account" no longer says where that session is, and
        // resuming its id there fails ("No conversation found"): forget the
        // id now, so the next turn starts fresh with a summary.
        let home_of = |id: Option<&str>| match id {
            None => Some(None),
            Some(id) => store
                .account(id)
                .ok()
                .flatten()
                .map(|a| accounts::session_home(Some(&a)).map(Path::to_path_buf)),
        };
        let previous = store.chat_account_id(chat_id)?;
        if previous.as_deref() != account_id && home_of(previous.as_deref()) != home_of(account_id)
        {
            store.set_native_session_id(chat_id, None)?;
        }
        store.pin_chat_account(chat_id, account_id)?;
        drop(store);
        self.inner.accounts_changed(&chat.agent_id);
        if let Some(account) = picked {
            self.command_existing(chat_id, ChatCommand::AccountPicked(account));
        }
        Ok(())
    }

    /// The account the chat's next turn would run on: its own while usable,
    /// else the switching strategy's pick. `None` for an agent without
    /// accounts, or when none can run now.
    pub fn next_account(&self, chat_id: &str, agent_id: &str) -> Option<Account> {
        match self.inner.route(chat_id, agent_id, &[]) {
            Route::Use(account) => Some(*account),
            Route::Unmanaged | Route::NoneAvailable(_) => None,
        }
    }

    /// Both terminal launchers must fail closed when a managed login is unavailable.
    pub fn terminal_account(
        &self,
        chat_id: &str,
        agent: &str,
    ) -> Receiver<Result<Option<Account>, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let route = self.inner.route(chat_id, agent, &[]);
        let inner = self.inner.clone();
        self.runtime.spawn(async move {
            let result = match route {
                Route::Unmanaged => Ok(None),
                Route::NoneAvailable(_) => Err("No account is available for this terminal.".into()),
                Route::Use(a) => {
                    if let Some(expected) = a.identity.as_ref().filter(|i| i.email.is_some())
                        && matches!(a.agent_id.as_str(), "claude" | "codex")
                        && a.kind != AccountKind::ApiKey
                        && inner.login_now(&a, expected).await != LoginNow::Same {
                        Err("Check the selected sign-in in Settings › Providers before opening the terminal.".into())
                    } else { Ok(Some(*a)) }
                }
            };
            let _ = tx.send(result).await;
        });
        rx
    }

    /// A picker change during a turn only affects the next message.
    pub fn running_account(&self, chat_id: &str) -> Option<Account> {
        lock(&self.inner.running_accounts).get(chat_id).cloned()
    }

    /// The stored choice, which can differ from the active turn.
    pub fn chat_account(&self, chat_id: &str) -> Option<AccountStatus> {
        let now = self.inner.clock.now_secs();
        let store = lock(&self.inner.store);
        let id = store.chat_account_id(chat_id).ok().flatten()?;
        let account = store.account(&id).ok().flatten()?;
        Some(AccountStatus { state: AccountState::of(&account, now), account })
    }

    /// Adds a profile account: makes `<profiles_root>/<agent>/<account id>`
    /// and records it as needing a sign-in. Run [`Core::sign_in_command`] in
    /// a terminal, then call [`Core::mark_account_signed_in`].
    pub fn create_profile_account(
        &self,
        agent_id: &str,
        label: &str,
        profiles_root: &Path,
    ) -> Result<Account, AccountError> {
        self.require_support(agent_id, AccountKind::Profile)?;
        let id = uuid::Uuid::new_v4().to_string();
        let dir = accounts::create_profile_dir(profiles_root, agent_id, &id)?;
        let new = NewAccount {
            id: Some(id),
            agent_id: agent_id.to_string(),
            label: label.to_string(),
            kind: AccountKind::Profile,
            profile_dir: Some(dir.clone()),
            needs_login: true,
        };
        let added = lock(&self.inner.store).add_account(new, DEFAULT_ACCOUNT_LABEL);
        match added {
            Ok(account) => {
                self.inner.accounts_changed(agent_id);
                Ok(account)
            }
            Err(err) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(err.into())
            }
        }
    }

    /// Adds an API-key account. The key goes to the OS credential store only.
    pub fn add_api_key_account(
        &self,
        agent_id: &str,
        label: &str,
        api_key: &str,
    ) -> Result<Account, AccountError> {
        self.require_support(agent_id, AccountKind::ApiKey)?;
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(AccountError::EmptyKey);
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.inner.secrets.set(&id, api_key)?;
        let new = NewAccount {
            id: Some(id.clone()),
            agent_id: agent_id.to_string(),
            label: label.to_string(),
            kind: AccountKind::ApiKey,
            profile_dir: None,
            needs_login: false,
        };
        let added = lock(&self.inner.store).add_account(new, DEFAULT_ACCOUNT_LABEL);
        match added {
            Ok(account) => {
                self.inner.accounts_changed(agent_id);
                Ok(account)
            }
            Err(err) => {
                let _ = self.inner.secrets.delete(&id);
                Err(err.into())
            }
        }
    }

    /// Replaces an API-key account's key, and makes it usable again.
    pub fn set_api_key(&self, account_id: &str, api_key: &str) -> Result<(), AccountError> {
        let account = self.account(account_id)?;
        if account.kind != AccountKind::ApiKey {
            return Err(AccountError::Unsupported {
                agent_id: account.agent_id,
                kind: AccountKind::ApiKey,
            });
        }
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(AccountError::EmptyKey);
        }
        self.inner.secrets.set(account_id, api_key)?;
        lock(&self.inner.store).clear_account_exhausted(account_id)?;
        self.inner.accounts_changed(&account.agent_id);
        Ok(())
    }

    pub fn rename_account(&self, account_id: &str, label: &str) -> Result<(), AccountError> {
        let account = self.account(account_id)?;
        lock(&self.inner.store).rename_account(account_id, label)?;
        self.inner.accounts_changed(&account.agent_id);
        Ok(())
    }

    /// Removes the account and its stored API key. A profile is signed out
    /// through its CLI (its login also lives outside the folder, in the OS
    /// credential store) and its folder and sign-in browser are deleted, in
    /// the background.
    pub fn remove_account(&self, account_id: &str) -> Result<Account, AccountError> {
        let account = self.account(account_id)?;
        if account.kind == AccountKind::ApiKey {
            self.inner.secrets.delete(account_id)?;
        }
        let removed = lock(&self.inner.store).remove_account(account_id)?;
        self.inner.accounts_changed(&account.agent_id);
        if account.kind == AccountKind::Profile {
            let adapter = self.inner.adapters.get(&account.agent_id).cloned();
            let gone = account.clone();
            self.runtime.spawn(async move {
                if let Err(err) = sign_out_profile(adapter, &gone).await {
                    // By id: a label may be an email address, which never goes to logs.
                    log_line!("could not sign out the removed account {}: {err}", gone.id);
                }
                if let Some(dir) = &gone.profile_dir {
                    accounts::remove_account_folder(&gone, dir);
                }
            });
        }
        Ok(removed)
    }

    /// Puts the agent's accounts in this order (first is tried first).
    pub fn reorder_accounts(
        &self,
        agent_id: &str,
        ordered_ids: &[String],
    ) -> Result<(), AccountError> {
        lock(&self.inner.store).reorder_accounts(agent_id, ordered_ids)?;
        self.inner.accounts_changed(agent_id);
        Ok(())
    }

    /// A disabled account is never picked; a chat on it moves at its next turn.
    pub fn set_account_enabled(&self, account_id: &str, enabled: bool) -> Result<(), AccountError> {
        let account = self.account(account_id)?;
        lock(&self.inner.store).set_account_enabled(account_id, enabled)?;
        self.inner.accounts_changed(&account.agent_id);
        Ok(())
    }

    /// The user signed the account in (e.g. the sign-in terminal closed):
    /// clears "needs sign-in". A start that fails for want of a sign-in sets it again.
    pub fn mark_account_signed_in(&self, account_id: &str) -> Result<(), AccountError> {
        let account = self.account(account_id)?;
        lock(&self.inner.store).set_account_needs_login(account_id, false)?;
        self.inner.accounts_changed(&account.agent_id);
        self.signed_in(&account.agent_id);
        Ok(())
    }

    /// Makes the account usable now: clears its exhaustion and "needs sign-in".
    pub fn reset_account(&self, account_id: &str) -> Result<(), AccountError> {
        let account = self.account(account_id)?;
        lock(&self.inner.store).clear_account_exhausted(account_id)?;
        self.inner.accounts_changed(&account.agent_id);
        Ok(())
    }

    /// The command that signs the account in, to run in a terminal tab with
    /// its `env` added (the profile's config-directory variable).
    pub fn sign_in_command(&self, account_id: &str) -> Result<SignInCommand, AccountError> {
        accounts::sign_in_command(&self.account(account_id)?)
    }

    /// Asks the account's CLI (with the account's own environment) whether it
    /// is signed in and as whom, and records the answer: the identity, and
    /// "needs sign-in" cleared or set. API-key accounts have nothing to ask.
    /// The result arrives once on the returned channel.
    pub fn check_account(
        &self,
        account_id: &str,
    ) -> Receiver<Result<bhippi_protocol::AccountStatusReport, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let account = match self.account(account_id) {
            Ok(account) => account,
            Err(err) => {
                let _ = tx.try_send(Err(err.to_string()));
                return rx;
            }
        };
        if account.kind == AccountKind::ApiKey {
            let _ = tx.try_send(Ok(bhippi_protocol::AccountStatusReport::default()));
            return rx;
        }
        let env = match accounts::account_env_with(&account, &*self.inner.secrets) {
            Ok(env) => env,
            Err(err) => {
                let _ = tx.try_send(Err(err.to_string()));
                return rx;
            }
        };
        let adapter = self.inner.adapters.get(&account.agent_id).cloned();
        let inner = self.inner.clone();
        self.runtime.spawn(async move {
            let result = match &adapter {
                Some(adapter) => adapter.account_status(&env).await.map_err(|e| e.to_string()),
                None => Err(format!("No agent named \"{}\" is set up.", account.agent_id)),
            };
            if let Ok(report) = &result {
                inner.keep_account_status(&account, report);
                if report.logged_in != Some(false)
                    && let Some(adapter) = &adapter
                {
                    match adapter.usage_limits(&env).await {
                        Ok(Some(limits)) if !limits.windows.is_empty() => {
                            let recovered = limits
                                .windows
                                .iter()
                                .all(|window| window.used_at(inner.clock.now_secs()) < 100.0);
                            let snapshot = bhippi_protocol::LimitsSnapshot {
                                agent_id: account.agent_id.clone(),
                                plan: limits.plan,
                                windows: limits.windows,
                                updated_at_ms: inner.clock.now_millis(),
                            };
                            if let Err(err) =
                                lock(&inner.store).set_usage_limits(&account.id, &snapshot)
                            {
                                log_line!(
                                    "could not save usage limits for account {}: {err}",
                                    account.id
                                );
                            } else {
                                if recovered
                                    && let Err(err) =
                                        lock(&inner.store).clear_account_exhausted(&account.id)
                                {
                                    log_line!(
                                        "could not clear recovered account {}: {err}",
                                        account.id
                                    );
                                }
                                inner.accounts_changed(&account.agent_id);
                            }
                        }
                        Ok(_) => {}
                        Err(err) => {
                            log_line!(
                                "could not refresh usage limits for account {}: {err}",
                                account.id
                            );
                        }
                    }
                }
            }
            let _ = tx.send(result).await;
        });
        rx
    }

    /// Signs a separate sign-in (profile) out through its CLI, with its own
    /// environment, so only that folder's login is removed; then forgets
    /// who it was and marks it as needing a sign-in. The CLI's own sign-in
    /// (the default account) is never signed out from here.
    pub fn sign_out_account(&self, account_id: &str) -> Receiver<Result<(), String>> {
        let (tx, rx) = async_channel::bounded(1);
        let account = match self.account(account_id) {
            Ok(account) if account.kind == AccountKind::Profile => account,
            Ok(account) => {
                let _ = tx.try_send(Err(format!(
                    "\"{}\" is not a separate sign-in; sign it out in its CLI",
                    account.label
                )));
                return rx;
            }
            Err(err) => {
                let _ = tx.try_send(Err(err.to_string()));
                return rx;
            }
        };
        let adapter = self.inner.adapters.get(&account.agent_id).cloned();
        let inner = self.inner.clone();
        self.runtime.spawn(async move {
            let result = sign_out_profile(adapter, &account).await;
            {
                let store = lock(&inner.store);
                let _ = store.set_account_identity(&account.id, None);
                let _ = store.clear_account_limits(&account);
                // The limit was that sign-in's; the next one may be another.
                let _ = store.clear_account_exhausted(&account.id);
                let _ = store.set_account_needs_login(&account.id, true);
            }
            inner.accounts_changed(&account.agent_id);
            let _ = tx.send(result).await;
        });
        rx
    }

    /// The environment of the account a new chat with `agent_id` would use
    /// first (none when the agent has no accounts or none is usable).
    fn first_usable_env(&self, agent_id: &str) -> Vec<(String, String)> {
        let now = self.inner.clock.now_secs();
        let store = lock(&self.inner.store);
        let all = store.list_accounts(Some(agent_id)).unwrap_or_default();
        let strategy = store.switch_strategy().unwrap_or_default();
        drop(store);
        let usable: Vec<&Account> = all.iter().filter(|a| a.is_usable(now)).collect();
        accounts::pick(strategy, &usable, &all)
            .and_then(|a| accounts::account_env_with(a, &*self.inner.secrets).ok())
            .unwrap_or_default()
    }

    /// Whether chats move to another account by themselves. Default on.
    pub fn auto_switch(&self) -> bool {
        lock(&self.inner.store).auto_switch().unwrap_or(true)
    }

    pub fn set_auto_switch(&self, on: bool) -> Result<(), AccountError> {
        lock(&self.inner.store).set_auto_switch(on)?;
        Ok(())
    }

    pub fn switch_strategy(&self) -> SwitchStrategy {
        lock(&self.inner.store).switch_strategy().unwrap_or_default()
    }

    pub fn set_switch_strategy(&self, strategy: SwitchStrategy) -> Result<(), AccountError> {
        lock(&self.inner.store).set_switch_strategy(strategy)?;
        Ok(())
    }

    /// Agent ids whose accounts changed: added, edited, exhausted, signed out,
    /// or back after their reset time. Re-read [`Core::accounts`] on each.
    /// One receiver is shared, so only one consumer should read it.
    pub fn account_updates(&self) -> Receiver<String> {
        self.inner.account_updates.1.clone()
    }

    fn account(&self, account_id: &str) -> Result<Account, AccountError> {
        lock(&self.inner.store)
            .account(account_id)?
            .ok_or_else(|| AccountError::UnknownAccount(account_id.to_string()))
    }

    fn require_support(&self, agent_id: &str, kind: AccountKind) -> Result<(), AccountError> {
        if account_support(agent_id).supports(kind) {
            Ok(())
        } else {
            Err(AccountError::Unsupported { agent_id: agent_id.to_string(), kind })
        }
    }

    fn command(&self, target: ChatTarget, command: ChatCommand) {
        dispatch(&self.inner, self.runtime.handle(), target, command);
    }

    /// The user picked another agent, model, effort or mode for a chat. An
    /// idle chat moves over now: the old agent's CLI is stopped and the new
    /// one started in the background, so the next message does not wait for
    /// a cold start (and goes on with a summary of the conversation, as
    /// before). A chat in a turn moves over at its next message.
    pub fn retarget(&self, target: ChatTarget) {
        self.command(target.clone(), ChatCommand::Retarget(target));
    }

    /// Tells every open chat that `agent_id` has a sign-in again.
    pub fn signed_in(&self, agent_id: &str) {
        for sender in lock(&self.inner.chats).values() {
            let _ = sender.try_send(ChatCommand::SignedIn(agent_id.to_owned()));
        }
    }

    fn command_existing(&self, chat_id: &str, command: ChatCommand) {
        if let Some(sender) = lock(&self.inner.chats).get(chat_id) {
            let _ = sender.try_send(command);
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.inner.qp.close();
        qp::keep_all(&self.inner);
        for (_, sender) in lock(&self.inner.chats).drain() {
            let _ = sender.try_send(ChatCommand::Close);
        }
    }
}

/// Hands a command to the chat's actor, starting the actor if needed.
pub(crate) fn dispatch(
    inner: &Arc<Inner>,
    runtime: &tokio::runtime::Handle,
    target: ChatTarget,
    command: ChatCommand,
) {
    lock(&inner.live).set_cwd(&target.chat_id, &target.cwd);
    let mut chats = lock(&inner.chats);
    // A worker can exit while its sender is still registered. Only retry
    // the command returned by the closed channel, never an accepted one.
    let command = match chats.get(&target.chat_id) {
        Some(sender) => match sender.try_send(command) {
            Ok(()) => return,
            Err(error) => {
                // A queued ticket targets the old worker's grant channel.
                // Let the replacement request its own slot.
                lock(&inner.scheduler).forget(&target.chat_id);
                error.into_inner()
            }
        },
        None => command,
    };
    let (tx, rx) = async_channel::unbounded();
    tx.try_send(command).expect("new unbounded channel with a live receiver");
    let stop = Arc::new(StopSignal::default());
    lock(&inner.stops).insert(target.chat_id.clone(), stop.clone());
    chats.insert(target.chat_id.clone(), tx);
    runtime.spawn(run_chat(inner.clone(), target, rx, stop));
}

/// A poisoned lock only means another thread panicked mid-call; the data
/// (a map, or SQLite's own transactional state) is still sound.
/// The report cards for handoffs `chat_id` has finished its first turn on:
/// (source chat id, event), with the first lines of its latest reply.
fn handoff_reports(
    store: &Store,
    chat_id: &str,
    pending: &[bhippi_protocol::Handoff],
    ok: bool,
) -> Vec<(String, AgentEvent)> {
    let Ok(Some(chat)) = store.chat(chat_id) else { return Vec::new() };
    let reply = store.events_of_type(chat_id, "message-done").ok().and_then(|events| {
        events.into_iter().rev().find_map(|e| match e {
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => Some(text),
            _ => None,
        })
    });
    let summary = reply.as_deref().map(brief::report_summary).unwrap_or_default();
    pending
        .iter()
        .filter_map(|handoff| {
            let source = handoff.from_chat_id.clone()?;
            let event = AgentEvent::HandoffReport {
                handoff_id: handoff.id.clone(),
                chat_id: chat.id.clone(),
                chat_name: chat.planet_name.clone(),
                summary: summary.clone(),
                ok,
            };
            Some((source, event))
        })
        .collect()
}

/// The environment of the chat's own account (its config folder or key),
/// as its turns use; empty for an agent without accounts.
pub(crate) fn chat_env(
    store: &Store,
    secrets: &dyn SecretStore,
    chat_id: &str,
) -> Result<Vec<(String, String)>, AccountError> {
    let Some(id) = store.chat_account_id(chat_id)? else {
        if store.chat_account_pinned(chat_id)? {
            return Err(AccountError::UnknownAccount(chat_id.to_string()));
        }
        return Ok(Vec::new());
    };
    let account = store.account(&id)?.ok_or(AccountError::UnknownAccount(id))?;
    if !account.enabled {
        return Err(AccountError::Disabled(account.id));
    }
    accounts::account_env_with(&account, secrets)
}

/// The brain's context for an Orchestrator turn, when its live session
/// does not have this version yet (a new session, or the memories, the
/// personality or the memory switch changed); `None` for other chats.
fn brain_prefix(
    inner: &Inner,
    chat_id: &str,
    sent: &mut Option<u64>,
    message: &str,
) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let store = lock(&inner.store);
    let chat = store.chat(chat_id).ok().flatten()?;
    if !store.is_hidden_project(&chat.project_id).unwrap_or(false) {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    brain::enabled(&store).hash(&mut hasher);
    let (style, notes) = brain::personality(&store);
    (style.as_str(), notes).hash(&mut hasher);
    for memory in store.list_memories().unwrap_or_default() {
        if !memory.kind.is_history() {
            (memory.id, memory.updated_at).hash(&mut hasher);
        }
    }
    let version = hasher.finish();
    if *sent == Some(version) {
        return None;
    }
    *sent = Some(version);
    Some(brain::context_block(&store, message, inner.clock.now_millis()))
}

/// The standing line a project chat's message ends with (plan U12.5): who
/// it is and which chats are open, read now. Sent again only when it
/// changed since this session last heard it, so a chat whose neighbours
/// are quiet pays for it once. Not for slash commands, whose text the
/// agent parses, nor the Orchestrator (it has `app_state`).
fn chats_suffix(
    inner: &Inner,
    chat_id: &str,
    sent: &mut Option<String>,
    text: &str,
) -> Option<String> {
    if !inner.awareness.load(std::sync::atomic::Ordering::Relaxed)
        || text.trim_start().starts_with('/')
    {
        return None;
    }
    let tools = lock(&inner.mcp).is_some();
    let line = awareness::overview(inner, Some(chat_id)).context_line(tools)?;
    if sent.as_deref() == Some(line.as_str()) {
        return None;
    }
    *sent = Some(line.clone());
    Some(line)
}

/// Standing guidance that changed during a session, as the next message's
/// opening (harness plan H4.3).
fn guidance_message(guidance: &str) -> String {
    format!(
        "<bhippi-instructions>\nUpdated instructions from Bhippi:\n{guidance}\n</bhippi-instructions>"
    )
}

/// The latest non-empty finished reply in the chat.
fn latest_reply(store: &Store, chat_id: &str) -> Option<String> {
    store.events_of_type(chat_id, "message-done").ok().and_then(|events| {
        events.into_iter().rev().find_map(|e| match e {
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => Some(text),
            _ => None,
        })
    })
}

/// A chat's status is about to become `status` (the store still has the old
/// one). When a sub-chat ends a turn: its parent's result card (parent id,
/// event), its result marked pending for the parent's agent, and the parent
/// when that agent should get it now. When a chat with pending sub-chat
/// results goes idle, the chat itself. Returns (cards, chats to deliver to).
/// `holds`: more quality passes come, so the result is not final yet.
fn subchat_turn_end(
    store: &Store,
    chat_id: &str,
    status: ChatStatus,
    holds: bool,
) -> (Vec<(String, AgentEvent)>, Vec<String>) {
    let (mut cards, mut deliver) = (Vec::new(), Vec::new());
    if !matches!(status, ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error) {
        return (cards, deliver);
    }
    let Ok(Some(chat)) = store.chat(chat_id) else { return (cards, deliver) };
    let was_working =
        matches!(chat.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting);
    // This chat may itself be a parent with results waiting for its turn to end.
    if status != ChatStatus::Error
        && !chat.archived
        && store
            .subchats_in_state(chat_id, bhippi_store::ResultState::Pending)
            .is_ok_and(|pending| !pending.is_empty())
    {
        deliver.push(chat_id.to_string());
    }
    if !was_working || holds {
        return (cards, deliver);
    }
    // Its report lacks parts: it is asked for them first (harness H3.2).
    if chat.origin.is_subchat()
        && status != ChatStatus::Error
        && report::needs_ask(store, chat_id).is_some()
    {
        return (cards, deliver);
    }
    let (result, parents) = subchat_result(store, &chat, status);
    cards.extend(result);
    deliver.extend(parents);
    (cards, deliver)
}

/// A sub-chat's result as it is now: the card for its parent, and the parent
/// when its agent should get the result at once. Nothing for other chats.
fn subchat_result(
    store: &Store,
    chat: &bhippi_protocol::Chat,
    status: ChatStatus,
) -> (Vec<(String, AgentEvent)>, Vec<String>) {
    let (mut cards, mut deliver) = (Vec::new(), Vec::new());
    let chat_id = chat.id.as_str();
    let Some(parent_id) = chat.parent_chat_id.as_deref().filter(|_| chat.origin.is_subchat())
    else {
        return (cards, deliver);
    };
    let Ok(Some(parent)) = store.chat(parent_id) else { return (cards, deliver) };
    let ok = status != ChatStatus::Error;
    let summary = latest_reply(store, chat_id).as_deref().map(brief::report_summary);
    cards.push((
        parent.id.clone(),
        AgentEvent::SubChatReport {
            chat_id: chat.id.clone(),
            chat_name: chat.planet_name.clone(),
            summary: summary.unwrap_or_default(),
            ok,
        },
    ));
    if chat.origin == bhippi_protocol::ChatOrigin::SubChat {
        let pending = Some(bhippi_store::ResultState::Pending);
        if let Err(err) = store.set_result_state(chat_id, pending) {
            log_line!("could not record {}'s result: {err}", chat.planet_name);
        }
        if subchats::delivery(chat.origin, parent.status, parent.archived, pending)
            == subchats::Delivery::Now
        {
            deliver.push(parent.id);
        }
    }
    (cards, deliver)
}

/// Hands sub-chat results to parent agents that are idle: one message per
/// parent with every result still pending (results the agent collected
/// itself meanwhile are left out).
async fn deliver_results(inner: Arc<Inner>, runtime: tokio::runtime::Handle) {
    let hub = ChatHub { inner: inner.clone(), runtime };
    while let Ok(parent_id) = inner.deliveries.1.recv().await {
        let found = {
            let store = lock(&inner.store);
            let Ok(Some(parent)) = store.chat(&parent_id) else { continue };
            let pending = store
                .subchats_in_state(&parent_id, bhippi_store::ResultState::Pending)
                .unwrap_or_default();
            let mut results = Vec::new();
            for id in pending {
                let Ok(Some(child)) = store.chat(&id) else { continue };
                let rule = subchats::delivery(
                    child.origin,
                    parent.status,
                    parent.archived,
                    Some(bhippi_store::ResultState::Pending),
                );
                if rule != subchats::Delivery::Now {
                    continue;
                }
                let _ = store.set_result_state(&id, Some(bhippi_store::ResultState::Delivered));
                let project = store.project(&child.project_id).ok().flatten();
                results.push((
                    subchats::SubChatResult {
                        reply: latest_reply(&store, &id),
                        ok: child.status != ChatStatus::Error,
                        id: child.id,
                        name: child.planet_name,
                        notes: Vec::new(),
                    },
                    project,
                ));
            }
            results
        };
        if found.is_empty() {
            continue;
        }
        // Checked by code outside the store's lock (it runs git).
        let results: Vec<subchats::SubChatResult> = found
            .into_iter()
            .map(|(mut result, project)| {
                if result.ok {
                    let cwd =
                        project.and_then(|p| worktree::chat_cwd(&inner.store, &result.id, &p).ok());
                    let parsed = report::parse(result.reply.as_deref().unwrap_or(""));
                    result.notes = report::notes(&parsed, cwd.as_deref());
                }
                result
            })
            .collect();
        let message = subchats::results_message(&results);
        if let Err(err) = hub.send(&parent_id, &message) {
            log_line!("could not hand sub-chat results to {parent_id}: {err}");
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A long read, such as a whole conversation, on a connection of its own: the
/// window needs the store all the time and must not wait for it. Reading a
/// chat of 28,000 events with the store locked stopped the app at every end of
/// a turn and at the press of QP.
pub(crate) fn read_long<T>(store: &Mutex<Store>, read: impl FnOnce(&Store) -> T) -> T {
    let own = lock(store).reader();
    match own {
        Some(own) => read(&own),
        None => read(&lock(store)),
    }
}

impl Inner {
    fn agents(&self) -> impl Iterator<Item = (AgentInfo, Arc<dyn AgentAdapter>)> + '_ {
        self.agent_order.iter().filter_map(|id| {
            let adapter = self.adapters.get(id)?;
            let info = AgentInfo {
                id: id.clone(),
                display_name: adapter.display_name().to_string(),
                install: None,
            };
            Some((info, adapter.clone()))
        })
    }

    /// Revoke permission before notifying the controller outside the lock.
    fn release_control(&self, chat_id: &str) {
        lock(&self.control_turns).remove(chat_id);
        let release = lock(&self.on_control_end).clone();
        if let Some(release) = release {
            release(chat_id);
        }
    }

    /// The user stopped the chat, or its agent's session ended: whatever
    /// still waits for the user on the agent's behalf is withdrawn.
    fn chat_stopped(&self, chat_id: &str) {
        let told = lock(&self.on_chat_stopped).clone();
        for tell in told {
            tell(chat_id);
        }
    }

    /// Persists the event, applies its side effects, and forwards it to the
    /// UI. Returns the stored sequence number.
    fn record(&self, chat_id: &str, event: AgentEvent) -> Option<i64> {
        self.record_from(chat_id, event, None)
    }

    fn record_from(
        &self,
        chat_id: &str,
        event: AgentEvent,
        source: Option<(&ChatTarget, Option<&Account>)>,
    ) -> Option<i64> {
        notes::observe(chat_id, &event);
        let seen = qp::observe(self, chat_id, &event);
        if matches!(
            event,
            AgentEvent::TurnInterrupted
                | AgentEvent::Status {
                    status: ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error
                }
        ) {
            self.release_control(chat_id);
        }
        let mut seq = None;
        // Another chat in the same folder edited the same file this turn.
        let overlaps = lock(&self.live).observe(chat_id, &event);
        // Handoffs this chat has now taken up, to report back to their source,
        // and the result card for its parent when it is a sub-chat.
        let mut reports = Vec::new();
        // Chats whose agent should now get its sub-chats' results.
        let mut deliver = Vec::new();
        // A turn just ended: (ok) for the brain.
        let mut turn_ended = None;
        {
            let mut store = lock(&self.store);
            if let AgentEvent::Status { status } = &event {
                let was = store.chat(chat_id).ok().flatten().map(|c| c.status);
                let working = matches!(
                    was,
                    Some(ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
                );
                if working && hub::is_settled(*status) {
                    turn_ended = Some(*status != ChatStatus::Error);
                }
                let (cards, parents) =
                    subchat_turn_end(&store, chat_id, *status, seen.holds_result);
                reports.extend(cards);
                deliver = parents;
            }
            // `MessageDone` carries the full text, so streaming deltas are not
            // kept; nor are the live "doing now" lines.
            if !matches!(
                event,
                AgentEvent::MessageDelta { .. }
                    | AgentEvent::Activity { .. }
                    | AgentEvent::ThinkingProgress { .. }
                    | AgentEvent::CommandsAvailable { .. }
            ) {
                match store.append_from(
                    chat_id,
                    &event,
                    source.map(|(t, a)| {
                        (t.agent_id.as_str(), t.settings.model.as_deref(), a.map(|a| a.id.as_str()))
                    }),
                ) {
                    Ok(n) => seq = Some(n),
                    Err(err) => log_line!("could not save event for chat {chat_id}: {err}"),
                }
            }
            let side_effect = match &event {
                AgentEvent::Status { status } => {
                    // A chat started by a handoff has taken it up once its first turn ends.
                    let finished = match status {
                        ChatStatus::Idle | ChatStatus::Done => {
                            Some(bhippi_protocol::HandoffStatus::Done)
                        }
                        ChatStatus::Error => Some(bhippi_protocol::HandoffStatus::Failed),
                        _ => None,
                    };
                    let handoff = match finished {
                        Some(done) => store.pending_handoffs_to(chat_id).and_then(|pending| {
                            if !pending.is_empty() {
                                let ok = done == bhippi_protocol::HandoffStatus::Done;
                                reports = handoff_reports(&store, chat_id, &pending, ok);
                            }
                            store.finish_handoffs_to(chat_id, done)
                        }),
                        None => Ok(()),
                    };
                    handoff.and_then(|()| store.set_chat_status(chat_id, *status))
                }
                AgentEvent::SessionReady { native_session_id: Some(id) } => {
                    store.set_native_session_id(chat_id, Some(id))
                }
                _ => Ok(()),
            };
            if let Err(err) = side_effect {
                log_line!("could not update chat {chat_id}: {err}");
            }
        }
        let is_status = matches!(event, AgentEvent::Status { .. });
        if matches!(event, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Done }) {
            self.name_branch_when_understood(chat_id);
        }
        if let Some(ok) = turn_ended.filter(|_| !seen.quiet) {
            let handed_from = reports.iter().find_map(|(source, report)| {
                matches!(report, AgentEvent::HandoffReport { .. }).then(|| source.clone())
            });
            self.brain_turn_end(chat_id, ok, handed_from.as_deref());
        }
        let _ = self.updates.try_send(CoreUpdate { chat_id: chat_id.to_string(), event, seq });
        // "Venus finished: …" in each source chat.
        for (source, report) in reports {
            self.record(&source, report);
        }
        if let Some(line) = seen.then {
            self.record(chat_id, line);
        }
        for parent in deliver {
            let _ = self.deliveries.0.try_send(parent);
        }
        for overlap in overlaps {
            self.tell_overlap(&overlap);
        }
        if is_status {
            let (seq_lock, changed) = &self.status_seq;
            *lock(seq_lock) += 1;
            changed.notify_all();
        }
        seq
    }

    /// "Venus is also editing src/app.rs" in both chats' transcripts.
    fn tell_overlap(&self, overlap: &peers::Overlap) {
        let name = |id: &str| {
            lock(&self.store).chat(id).ok().flatten().map(|c| c.planet_name).unwrap_or_default()
        };
        let (mine, theirs) = (name(&overlap.chat_id), name(&overlap.other_id));
        self.record(
            &overlap.chat_id,
            AgentEvent::PeerEditing {
                chat_id: overlap.other_id.clone(),
                chat_name: theirs,
                path: overlap.path.clone(),
            },
        );
        self.record(
            &overlap.other_id,
            AgentEvent::PeerEditing {
                chat_id: overlap.chat_id.clone(),
                chat_name: mine,
                path: overlap.other_path.clone(),
            },
        );
    }

    /// Once a chat's first turn is over (the agent has read the code and
    /// understood the task), names its placeholder worktree branch for the
    /// work, like Claude's and Codex's apps: a small fast model gets the
    /// request and the agent's own reply and answers `fix/hook-reads-file-path`.
    /// Without a model that answers, the name comes from the request's words.
    /// Runs in the background; does nothing for a branch already named.
    fn name_branch_when_understood(&self, chat_id: &str) {
        if !worktree::has_placeholder_branch(&self.store, chat_id) {
            return;
        }
        static NAMING: Mutex<Vec<String>> = Mutex::new(Vec::new());
        {
            let mut naming = lock(&NAMING);
            if naming.iter().any(|id| id == chat_id) {
                return;
            }
            naming.push(chat_id.to_string());
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            lock(&NAMING).retain(|id| id != chat_id);
            return;
        };
        let (request, understanding, agent, env) = {
            let store = lock(&self.store);
            let Ok(Some(chat)) = store.chat(chat_id) else {
                drop(store);
                lock(&NAMING).retain(|id| id != chat_id);
                return;
            };
            // The chat's own account (its config folder or key), as its turns use.
            let Ok(env) = chat_env(&store, &*self.secrets, chat_id) else {
                drop(store);
                lock(&NAMING).retain(|id| id != chat_id);
                return;
            };
            let request = store
                .events_of_type(chat_id, "user-message")
                .ok()
                .and_then(|events| {
                    events.into_iter().find_map(|e| match e {
                        AgentEvent::UserMessage { text, .. } if !text.trim().is_empty() => {
                            Some(text)
                        }
                        _ => None,
                    })
                })
                .unwrap_or_default();
            let reply = latest_reply(&store, chat_id).unwrap_or_default();
            (request, reply, (chat.agent_id, chat.model), env)
        };
        let store = self.store.clone();
        let notices = self.notices.0.clone();
        // The chat's own agent and model name it (Antigravity for an
        // Antigravity chat, and so on), on the chat's account. Offline
        // (`BHIPPI_OFFLINE`, smoke runs): no model call, the words decide.
        let (agent_id, model) = agent;
        let namer = if std::env::var_os("BHIPPI_OFFLINE").is_some() {
            None
        } else {
            self.adapters.get(&agent_id).cloned()
        };
        let chat_id = chat_id.to_string();
        runtime.spawn(async move {
            let asked = match (&namer, request.trim().is_empty()) {
                (Some(namer), false) => {
                    let prompt = worktree::branch_name_prompt(&request, &understanding);
                    match ask::ask_agent(namer, &prompt, model.as_deref(), &env).await {
                        Ok(answer) => worktree::clean_branch_answer(&answer),
                        Err(why) => {
                            log_line!("{agent_id} could not name the branch: {why}");
                            None
                        }
                    }
                }
                _ => None,
            };
            let base = asked.or_else(|| worktree::task_branch_name(&request));
            if let Some(base) = base {
                match worktree::rename_placeholder_branch(&store, &chat_id, &base) {
                    Ok(Some(_)) => {
                        let _ = notices.try_send(HubNotice::ChatsChanged);
                    }
                    Ok(None) => {}
                    Err(err) => log_line!("could not name the chat's branch: {err}"),
                }
            }
            lock(&NAMING).retain(|id| id != &chat_id);
        });
    }

    /// A turn ended (`ok`: not in an error). The Orchestrator learns from
    /// the exchange; any other chat's turn is recorded as activity ("Mercury
    /// in Atlas finished: ..."). Nothing happens while memory is off.
    fn brain_turn_end(&self, chat_id: &str, ok: bool, handed_from: Option<&str>) {
        let mut store = lock(&self.store);
        if !brain::enabled(&store) {
            return;
        }
        let Ok(Some(chat)) = store.chat(chat_id) else { return };
        if store.is_hidden_project(&chat.project_id).unwrap_or(false) {
            drop(store);
            if ok {
                self.learn_from_turn(chat_id);
            }
            return;
        }
        let name_of = |id: &str| store.chat(id).ok().flatten().map(|c| c.planet_name);
        let project = store.project(&chat.project_id).ok().flatten().map(|p| p.name);
        let subject =
            format!("{} in {}", chat.planet_name, project.as_deref().unwrap_or("a project"));
        let agent = self
            .adapters
            .get(&chat.agent_id)
            .map_or(chat.agent_id.clone(), |a| a.display_name().to_string());
        let mut how = vec![agent];
        if chat.origin.is_subchat()
            && let Some(parent) = chat.parent_chat_id.as_deref().and_then(name_of)
        {
            how.push(format!("sub-chat of {parent}"));
        }
        if let Some(from) = handed_from.and_then(name_of) {
            how.push(format!("handed off from {from}"));
        }
        let summary = latest_reply(&store, chat_id)
            .map(|r| brain::activity_summary(&r))
            .filter(|s| !s.is_empty());
        let how = how.join(", ");
        let text = match (ok, summary) {
            (true, Some(summary)) => format!("{subject} ({how}) finished: {summary}"),
            (true, None) => format!("{subject} ({how}) finished a turn"),
            (false, _) => format!("{subject} ({how}) stopped with an error"),
        };
        let now = self.clock.now_millis();
        if let Err(err) =
            brain::record_activity(&mut store, &subject, &text, Some(&chat.project_id), now)
        {
            log_line!("could not record activity: {err}");
        }
    }

    /// After an Orchestrator exchange: its own agent (model and account)
    /// says what to remember, as checked operations (see [`brain`]). One at
    /// a time; offline (`BHIPPI_OFFLINE`, smoke runs) nothing is asked.
    fn learn_from_turn(&self, chat_id: &str) {
        static LEARNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if std::env::var_os("BHIPPI_OFFLINE").is_some() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let (prompt, ids, agent_id, model, env) = {
            let store = lock(&self.store);
            let Ok(Some(chat)) = store.chat(chat_id) else { return };
            let user = store
                .events_of_type(chat_id, "user-message")
                .ok()
                .and_then(|events| {
                    events.into_iter().rev().find_map(|e| match e {
                        AgentEvent::UserMessage { text, .. } if !text.trim().is_empty() => {
                            Some(text)
                        }
                        _ => None,
                    })
                })
                .unwrap_or_default();
            // Sub-chat results handed to the Orchestrator are not the user talking.
            if user.trim().is_empty() || user.starts_with("[Bhippi]") {
                return;
            }
            let reply = latest_reply(&store, chat_id).unwrap_or_default();
            let memories = store.list_memories().unwrap_or_default();
            let (prompt, ids) =
                brain::learning_prompt(&user, &brain::reply_for_learning(&reply), &memories);
            let Ok(env) = chat_env(&store, &*self.secrets, chat_id) else { return };
            (prompt, ids, chat.agent_id, chat.model, env)
        };
        let Some(adapter) = self.adapters.get(&agent_id).cloned() else { return };
        if LEARNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let store = self.store.clone();
        runtime.spawn(async move {
            match ask::ask_agent(&adapter, &prompt, model.as_deref(), &env).await {
                Ok(answer) => match brain::parse_ops(&answer, &ids) {
                    Ok(ops) if !ops.is_empty() => {
                        if let Err(err) = brain::apply_ops(&mut lock(&store), &ops) {
                            log_line!("could not update the memory: {err}");
                        }
                    }
                    Ok(_) => {}
                    Err(why) => log_line!("{agent_id}'s memory answer was refused: {why}"),
                },
                Err(why) => log_line!("{agent_id} could not update the memory: {why}"),
            }
            LEARNING.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }

    /// Keeps an account's latest plan limits (under `key`, see
    /// [`bhippi_protocol::limits_key`]) and tells the UI. Not written to the
    /// chat's log: only the latest reading matters.
    fn keep_usage_limits(
        &self,
        chat_id: &str,
        key: &str,
        agent_id: String,
        plan: Option<String>,
        windows: Vec<bhippi_protocol::LimitWindow>,
    ) {
        let snapshot = bhippi_protocol::LimitsSnapshot {
            agent_id,
            plan: plan.clone(),
            windows: windows.clone(),
            updated_at_ms: self.clock.now_millis(),
        };
        if let Err(err) = lock(&self.store).set_usage_limits(key, &snapshot) {
            log_line!("could not save the usage limits of {key}: {err}");
        }
        let event = AgentEvent::UsageLimits { plan, windows };
        let _ =
            self.updates.try_send(CoreUpdate { chat_id: chat_id.to_string(), event, seq: None });
    }

    /// A live-only activity line for the chat (never kept in its log).
    fn live_activity(&self, chat_id: &str, text: Option<String>) {
        let event = AgentEvent::Activity { text };
        let _ =
            self.updates.try_send(CoreUpdate { chat_id: chat_id.to_string(), event, seq: None });
    }

    fn status(&self, chat_id: &str, status: ChatStatus) {
        self.record(chat_id, AgentEvent::Status { status });
    }

    /// Says that the chat works, unless it said so already.
    fn works(&self, chat_id: &str) {
        let chat = lock(&self.store).chat(chat_id).ok().flatten();
        if chat.is_none_or(|chat| chat.status != ChatStatus::Running) {
            self.status(chat_id, ChatStatus::Running);
        }
    }

    fn checkpoints(&self) -> Option<checkpoints::Checkpoints> {
        lock(&self.checkpoints).clone()
    }

    /// A forked chat's first start, when its agent can copy a session and
    /// the chat has none of its own yet.
    fn pending_fork(&self, chat_id: &str, agent_id: &str) -> Option<(String, Option<String>)> {
        let caps = self.adapters.get(agent_id)?.capabilities();
        if !(caps.fork && caps.rewind) {
            return None;
        }
        if lock(&self.store).native_session_id(chat_id).ok().flatten().is_some() {
            return None;
        }
        self.fork_source(chat_id)
    }

    fn fail(&self, chat_id: &str, message: String) {
        self.record(chat_id, AgentEvent::Error { message, fatal: true });
        self.status(chat_id, ChatStatus::Error);
    }

    /// The environment snapshot for a project chat's new session; `None`
    /// for the Orchestrator and for slash commands (their text is parsed).
    fn environment_block(&self, target: &ChatTarget, text: &str) -> Option<String> {
        if text.trim_start().starts_with('/') {
            return None;
        }
        let project_chat = {
            let store = lock(&self.store);
            store
                .chat(&target.chat_id)
                .ok()
                .flatten()
                .is_some_and(|c| !store.is_hidden_project(&c.project_id).unwrap_or(true))
        };
        // Claude Code puts the git status in its own context.
        let git = target.agent_id != "claude";
        project_chat.then(|| env_snapshot::block(&target.cwd, git)).flatten()
    }

    fn extra_guidance(&self, chat_id: &str) -> Option<String> {
        let provider = lock(&self.guidance).clone();
        provider.and_then(|get| get(chat_id))
    }

    /// Starts a session with `env` added to the CLI's environment. A missing
    /// sign-in is reported as `auth`, for account switching.
    async fn start_session(
        &self,
        target: &ChatTarget,
        env: Vec<(String, String)>,
    ) -> Result<(SessionHandle, Option<String>), StartError> {
        let adapter = self.adapters.get(&target.agent_id).ok_or_else(|| StartError {
            message: format!("No agent named \"{}\" is set up.", target.agent_id),
            auth: false,
        })?;
        let resume_id = lock(&self.store).native_session_id(&target.chat_id).unwrap_or(None);
        let mut opts = StartOptions::new(target.cwd.clone());
        if resume_id.is_none() {
            opts.fork_from =
                self.pending_fork(&target.chat_id, &target.agent_id).map(|(from, _)| from);
        }
        opts.resume_id = resume_id;
        opts.model = target.settings.model.clone();
        opts.reasoning_effort = target.settings.effort.clone();
        opts.mode = target.settings.mode;
        opts.env = env;
        opts.allowed_tools =
            self.allow_rules(&target.chat_id).into_iter().map(|r| r.text).collect();
        // Settings › Permissions › Allow Bypass permissions (the app's key).
        opts.allow_bypass = lock(&self.store)
            .get_setting(BYPASS_ALLOWED_SETTING)
            .ok()
            .flatten()
            .is_some_and(|v| v == "on");
        // Settings › Projects › "Agents plan multi-step work as a task list".
        let mut guidance = Vec::new();
        if plan_tasks_on(&lock(&self.store)) {
            guidance.push(bhippi_protocol::PLAN_GUIDANCE);
        }
        guidance.push(bhippi_protocol::INTENT_GUIDANCE);
        if cfg!(windows) && target.agent_id != "claude" {
            guidance.push(bhippi_protocol::LONG_COMMAND_GUIDANCE);
        }
        opts.add_dirs = self.chat_dirs(&target.chat_id);
        // The app's own extras (computer use, other apps), when attached.
        let extra = self.extra_guidance(&target.chat_id);
        let mcp = lock(&self.mcp).clone();
        if let Some(provider) = mcp {
            opts.mcp_servers = provider(&target.chat_id);
        }
        // Project chats (not the Orchestrator's hidden workspace) can ask
        // the Bhippi server who else works here; one line says when to.
        let project_chat = {
            let store = lock(&self.store);
            store
                .chat(&target.chat_id)
                .ok()
                .flatten()
                .is_some_and(|c| !store.is_hidden_project(&c.project_id).unwrap_or(true))
        };
        if project_chat && !opts.mcp_servers.is_empty() {
            guidance.push(peers::PEERS_GUIDANCE);
        }
        if let Some(extra) = extra.as_deref() {
            guidance.push(extra);
        }
        // The agent's own playbook (harness plan H5.1), empty until the
        // bench proves a change for that agent.
        let playbook = bhippi_protocol::playbook::playbook(&target.agent_id);
        if !playbook.is_empty() {
            guidance.push(&playbook);
        }
        opts.instructions = (!guidance.is_empty()).then(|| guidance.join("\n\n"));
        let mut started = adapter.start(opts.clone()).await;
        // Adapters resolve their CLI afresh on every start, so a CLI that is
        // being updated (its files replaced for a few seconds) is found again
        // a moment later: tell the UI to look for the agents again, show a
        // calm "updating" line and keep trying for a while before failing.
        if matches!(started, Err(AdapterError::NotInstalled(_))) {
            let _ = self.notices.0.try_send(HubNotice::AgentMissing(target.agent_id.clone()));
            let wait = *lock(&self.missing_cli_wait);
            let deadline = tokio::time::Instant::now() + wait;
            self.live_activity(&target.chat_id, Some(waiting_for_cli_text(adapter.display_name())));
            while matches!(started, Err(AdapterError::NotInstalled(_)))
                && tokio::time::Instant::now() < deadline
            {
                let left = deadline.saturating_duration_since(tokio::time::Instant::now());
                tokio::time::sleep(MISSING_CLI_POLL.min(left)).await;
                started = adapter.start(opts.clone()).await;
            }
            self.live_activity(&target.chat_id, None);
        }
        started.map(|handle| (handle, extra)).map_err(|err| StartError {
            auth: matches!(err, AdapterError::AuthRequired(_)),
            message: err.to_string(),
        })
    }

    /// The allow rules of the chat's project (Settings › Permissions).
    fn allow_rules(&self, chat_id: &str) -> Vec<allow_rules::AllowRule> {
        let store = lock(&self.store);
        let Some(project_id) = store.chat(chat_id).ok().flatten().map(|c| c.project_id) else {
            return Vec::new();
        };
        allow_rules::parse_all(&allow_rules::load(&store, &project_id)).0
    }

    /// The project rule that allows this approval request, if any.
    fn allowing_rule(&self, chat_id: &str, request: &allow_rules::Request<'_>) -> Option<String> {
        let rules = self.allow_rules(chat_id);
        allow_rules::first_match(&rules, request).map(|r| r.text.clone())
    }

    /// Records what the account's CLI said about its sign-in: who it is, and
    /// "needs sign-in" set or cleared (left alone when the CLI cannot tell).
    fn keep_account_status(
        &self,
        account: &Account,
        report: &bhippi_protocol::AccountStatusReport,
    ) {
        let store = lock(&self.store);
        let result = match report.logged_in {
            Some(true) => keep_identity(&store, &account.id, report.identity.as_ref())
                .and_then(|()| store.set_account_needs_login(&account.id, false)),
            Some(false) => store
                .clear_account_limits(account)
                .and_then(|()| store.set_account_identity(&account.id, None))
                .and_then(|()| store.set_account_needs_login(&account.id, true)),
            None => match &report.identity {
                Some(identity) => keep_identity(&store, &account.id, Some(identity)),
                None => Ok(()),
            },
        };
        drop(store);
        if let Err(err) = result {
            log_line!("could not record the sign-in of account {}: {err}", account.id);
        }
        self.accounts_changed(&account.agent_id);
    }

    /// See [`Core::close_chat`].
    fn close_chat(&self, chat_id: &str) {
        qp::closed(self, chat_id);
        let sender = lock(&self.chats).remove(chat_id);
        if let Some(sender) = sender {
            lock(&self.scheduler).dequeue(chat_id);
            let _ = sender.try_send(ChatCommand::Close);
        }
    }

    /// See [`Core::interrupt`]. The signal goes first: see [`StopSignal`].
    fn interrupt(&self, chat_id: &str) {
        let chats = lock(&self.chats);
        let Some(sender) = chats.get(chat_id) else { return };
        if let Some(stop) = lock(&self.stops).get(chat_id) {
            stop.request();
        }
        let _ = sender.try_send(ChatCommand::Interrupt);
    }

    /// Reads a used-up account's limits from its CLI and, when none is full
    /// any more, makes it usable again. Agents that report no limits keep
    /// their reset time.
    async fn refresh_exhausted(&self, account: &Account) {
        let Some(adapter) = self.adapters.get(&account.agent_id).cloned() else { return };
        let Ok(env) = accounts::account_env_with(account, &*self.secrets) else { return };
        let Ok(Some(limits)) = adapter.usage_limits(&env).await else { return };
        if limits.windows.is_empty() {
            return;
        }
        let now = self.clock.now_secs();
        let full = limits.windows.iter().any(|w| w.used_at(now) >= 100.0);
        let snapshot = bhippi_protocol::LimitsSnapshot {
            agent_id: account.agent_id.clone(),
            plan: limits.plan,
            windows: limits.windows,
            updated_at_ms: self.clock.now_millis(),
        };
        {
            let store = lock(&self.store);
            let saved = store.set_usage_limits(&account.id, &snapshot);
            if saved.is_ok() && !full {
                let _ = store.clear_account_exhausted(&account.id);
            }
        }
        self.accounts_changed(&account.agent_id);
    }

    /// Who the account's CLI is signed in as now, against who it was.
    async fn login_now(
        &self,
        account: &Account,
        expected: &bhippi_protocol::AccountIdentity,
    ) -> LoginNow {
        let Some(adapter) = self.adapters.get(&account.agent_id) else { return LoginNow::Unknown };
        let Ok(env) = accounts::account_env_with(account, &*self.secrets) else {
            return LoginNow::Unknown;
        };
        // Asked twice: on a busy PC the CLI may not answer in time.
        for _ in 0..2 {
            let Ok(report) = adapter.account_status(&env).await else { continue };
            if report.logged_in == Some(false) {
                return LoginNow::SignedOut;
            }
            if let Some(now) = &report.identity {
                return if expected.same_as(now) { LoginNow::Same } else { LoginNow::Other };
            }
        }
        LoginNow::Unknown
    }

    /// Asks the account's CLI who it is signed in as now and records it. The
    /// login can change outside Bhippi (`codex login` in a terminal), so what
    /// was stored may name someone else. `None`: the CLI could not tell.
    async fn current_identity(
        &self,
        account: &Account,
    ) -> Option<bhippi_protocol::AccountIdentity> {
        if account.kind == AccountKind::ApiKey {
            return None;
        }
        let adapter = self.adapters.get(&account.agent_id)?.clone();
        let env = accounts::account_env_with(account, &*self.secrets).ok()?;
        let identity = adapter.account_status(&env).await.ok()?.identity?;
        if account.identity.as_ref() != Some(&identity) {
            if let Err(err) = keep_identity(&lock(&self.store), &account.id, Some(&identity)) {
                log_line!("could not record who account {} is: {err}", account.id);
            }
            self.accounts_changed(&account.agent_id);
        }
        Some(identity)
    }

    /// Tells the UI the agent's accounts changed and re-arms the reset watcher.
    fn accounts_changed(&self, agent_id: &str) {
        let _ = self.account_updates.0.try_send(agent_id.to_string());
        self.accounts_changed.notify_one();
    }

    fn auto_switch(&self, chat_id: &str) -> bool {
        let store = lock(&self.store);
        !store.chat_account_pinned(chat_id).unwrap_or(true) && store.auto_switch().unwrap_or(false)
    }

    /// Which account the chat's next turn runs on. `exclude`: accounts that
    /// already failed this turn.
    fn route(&self, chat_id: &str, agent_id: &str, exclude: &[String]) -> Route {
        let store = lock(&self.store);
        let mut all = match store.list_accounts(Some(agent_id)) {
            Ok(all) => all,
            Err(err) => {
                log_line!("could not read accounts: {err}");
                return Route::NoneAvailable(None);
            }
        };
        let pinned = store.chat_account_pinned(chat_id).unwrap_or(true);
        if all.is_empty() {
            return if pinned { Route::NoneAvailable(None) } else { Route::Unmanaged };
        }
        let now = self.clock.now_secs();
        // A cooldown may outlive a provider reset while Bhippi is closed.
        // Reconcile it against the account's latest reported windows.
        for account in &mut all {
            // One that just failed this turn is used up, whatever it reported.
            if account.exhausted_until.is_none()
                || account.needs_login
                || exclude.contains(&account.id)
            {
                continue;
            }
            let recovered =
                store.usage_limits(&account.id).ok().flatten().is_some_and(|snapshot| {
                    !snapshot.windows.is_empty()
                        && snapshot.windows.iter().all(|window| window.used_at(now) < 100.0)
                });
            if recovered && store.clear_account_exhausted(&account.id).is_ok() {
                account.exhausted_until = None;
                account.exhausted_reason = None;
            }
        }
        let auto = store.auto_switch().unwrap_or(true);
        let strategy = store.switch_strategy().unwrap_or_default();
        let current = store.chat_account_id(chat_id).ok().flatten();
        let current = current.and_then(|id| all.iter().find(|a| a.id == id));
        if pinned {
            return match current {
                Some(a) if a.enabled && !exclude.contains(&a.id) => Route::Use(Box::new(a.clone())),
                _ => Route::NoneAvailable(None),
            };
        }
        let usable: Vec<&Account> =
            all.iter().filter(|a| a.is_usable(now) && !exclude.contains(&a.id)).collect();

        if let Some(current) = current {
            if usable.iter().any(|a| a.id == current.id) {
                return Route::Use(Box::new(current.clone()));
            }
            // Without auto-switch a chat stays on its account; its CLI reports why it fails.
            if !auto && current.enabled {
                return Route::Use(Box::new(current.clone()));
            }
        }
        if let Some(account) = accounts::pick(strategy, &usable, &all) {
            return Route::Use(Box::new(account.clone()));
        }
        if !auto && let Some(account) = all.iter().find(|a| a.enabled) {
            return Route::Use(Box::new(account.clone()));
        }
        let earliest = all
            .iter()
            .filter(|a| a.enabled && !a.needs_login)
            .filter_map(|a| a.exhausted_until)
            .filter(|until| *until > now)
            .min();
        Route::NoneAvailable(earliest)
    }

    /// Marks the account used up and returns until when (Unix seconds; `None`
    /// for an expired sign-in, which waits for the user instead).
    fn mark_exhausted(
        &self,
        account: &Account,
        reason: ExhaustedReason,
        resets_at: Option<i64>,
    ) -> Option<i64> {
        let now = self.clock.now_secs();
        let until = (reason != ExhaustedReason::AuthExpired)
            .then(|| resets_at.filter(|t| *t > now).unwrap_or(now + self.cooldown_secs));
        if let Err(err) = lock(&self.store).mark_account_exhausted(&account.id, reason, until) {
            log_line!("could not mark account {} as used up: {err}", account.id);
        }
        self.accounts_changed(&account.agent_id);
        until
    }

    /// Whether a session on `account` can resume the chat's native session:
    /// only when it keeps its sessions in the same folder as the account the
    /// chat last ran on.
    fn can_resume_on(&self, chat_id: &str, account: Option<&Account>) -> bool {
        let store = lock(&self.store);
        let previous_home = match store.chat_account_id(chat_id).ok().flatten() {
            None => Some(None),
            Some(id) => store
                .account(&id)
                .ok()
                .flatten()
                .map(|a| accounts::session_home(Some(&a)).map(Path::to_path_buf)),
        };
        previous_home == Some(accounts::session_home(account).map(Path::to_path_buf))
    }

    /// Copies the chat's native session from the account it last ran on to
    /// `account`, so the new account resumes it natively (the whole
    /// conversation, not a summary). `true` when it was copied.
    fn carry_session(&self, chat_id: &str, agent_id: &str, account: Option<&Account>) -> bool {
        let (session, from) = {
            let store = lock(&self.store);
            let Some(session) = store.native_session_id(chat_id).ok().flatten() else {
                return false;
            };
            let from = match store.chat_account_id(chat_id).ok().flatten() {
                None => None,
                Some(id) => match store.account(&id).ok().flatten() {
                    Some(a) if a.agent_id != agent_id => return false,
                    Some(a) => accounts::session_home(Some(&a)).map(Path::to_path_buf),
                    None => return false,
                },
            };
            (session, from)
        };
        let to = accounts::session_home(account);
        let carried = accounts::carry_session(agent_id, from.as_deref(), to, &session);
        if carried {
            log_line!("carried the chat's session to the new account: {chat_id}");
        }
        carried
    }

    /// A session started on `account`: the chat now runs on it.
    fn ran_on(&self, chat_id: &str, account: &Account) {
        let store = lock(&self.store);
        let mut changed = false;
        if let Err(err) = store.set_chat_account(chat_id, Some(&account.id)) {
            log_line!("could not record the chat's account: {err}");
        }
        if account.needs_login && store.set_account_needs_login(&account.id, false).is_ok() {
            changed = true;
        }
        drop(store);
        if changed {
            self.accounts_changed(&account.agent_id);
        }
    }
}

/// Signs a profile out with its own environment (only its folder's login),
/// then deletes its sign-in browser profile and any login file the CLI left.
async fn sign_out_profile(
    adapter: Option<Arc<dyn AgentAdapter>>,
    account: &Account,
) -> Result<(), String> {
    let env =
        accounts::account_env_with(account, &accounts::NoSecrets).map_err(|e| e.to_string())?;
    let result = match adapter {
        Some(adapter) => adapter.sign_out(&env).await.map_err(|e| e.to_string()),
        None => Err(format!("No agent named \"{}\" is set up.", account.agent_id)),
    };
    if let Some(dir) = &account.profile_dir {
        for file in [".credentials.json", "auth.json"] {
            let _ = std::fs::remove_file(dir.join(file));
        }
    }
    if let Some(browser) = accounts::sign_in_browser_dir(account) {
        accounts::remove_account_folder(account, &browser);
    }
    result
}

struct StartError {
    message: String,
    /// The CLI is not signed in (or the account's key is missing).
    auth: bool,
}

/// Which account a turn runs on.
enum Route {
    /// The agent has no accounts: its CLI's own sign-in, as always.
    Unmanaged,
    Use(Box<Account>),
    /// Nothing usable; the earliest time one becomes usable again, if known.
    NoneAvailable(Option<i64>),
}

/// Announces accounts coming back after their reset time, so the UI can show
/// them as ready without polling.
async fn announce_resets(inner: Arc<Inner>) {
    loop {
        let now = inner.clock.now_secs();
        let all = lock(&inner.store).list_accounts(None).unwrap_or_default();
        let next = all.iter().filter_map(|a| a.exhausted_until).filter(|until| *until > now).min();
        let sleep: accounts::BoxFuture = match next {
            Some(at) => inner.clock.sleep_until(at),
            None => Box::pin(std::future::pending()),
        };
        tokio::select! {
            () = sleep => {
                let then = now;
                let now = inner.clock.now_secs();
                let mut agents: Vec<&str> = all
                    .iter()
                    .filter(|a| a.exhausted_until.is_some_and(|u| u > then && u <= now))
                    .map(|a| a.agent_id.as_str())
                    .collect();
                agents.dedup();
                for agent in agents {
                    let _ = inner.account_updates.0.try_send(agent.to_string());
                }
            }
            () = inner.accounts_changed.notified() => {}
        }
    }
}

async fn next_event(session: &Option<SessionHandle>) -> Option<AgentEvent> {
    match session {
        Some(session) => session.events.recv().await.ok(),
        None => std::future::pending().await,
    }
}

/// A message already recorded but not yet handed to the agent.
struct Pending {
    text: String,
    files: Vec<PathBuf>,
    target: ChatTarget,
    /// The stored sequence number of its `UserMessage`, which bounds the
    /// history a continuation carries.
    seq: Option<i64>,
    /// Its recorded `UserMessage`'s id (checkpoints and rewinds name it).
    message_id: Option<String>,
    /// It did not start at once, so the chat shows it as unread until it does.
    waited: bool,
    /// An agent already worked on it: what it did is part of the history a
    /// fresh session is told.
    handed: bool,
    /// It was sent into a turn whose session ended before reading it.
    unread_steer: bool,
    /// It waits for a turn of its own (a message another chat queued, a
    /// `/compact`); others go into the running turn as soon as they can.
    own_turn: bool,
}

/// The message of the turn in flight (or waiting for an account).
struct Turn {
    text: String,
    files: Vec<PathBuf>,
    seq: Option<i64>,
    message_id: Option<String>,
    /// Accounts that failed this turn, never tried again for it.
    tried: Vec<String>,
    /// As in [`Pending`].
    handed: bool,
    unread_steer: bool,
}

/// Who an account's CLI is signed in as, against who it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoginNow {
    Same,
    SignedOut,
    /// Someone else signed in outside Bhippi.
    Other,
    /// The CLI did not say.
    Unknown,
}

/// Why a turn moved off an account.
struct Switch {
    from: Account,
    reason: ExhaustedReason,
    resets_at: Option<i64>,
}

/// One chat's state, owned by its actor task.
struct ChatActor {
    inner: Arc<Inner>,
    stop: Arc<StopSignal>,
    target: ChatTarget,
    session: Option<SessionHandle>,
    /// What the live session was started with or last switched to.
    session_target: Option<ChatTarget>,
    session_guidance: Option<String>,
    /// The account the live session runs on; `None` for an agent without accounts.
    account: Option<Account>,
    /// Messages already recorded but not yet handed to the agent, oldest first.
    pending: VecDeque<Pending>,
    /// The turn being run, from handing it over (or choosing its account) until it ends.
    turn: Option<Turn>,
    /// Messages sent into the running turn that the agent has not read yet.
    /// When its session goes away they are sent again.
    steered: Vec<Pending>,
    /// Messages the agent died without reading: the next one tells of them.
    undelivered: Vec<(String, Vec<PathBuf>)>,
    /// Why the chat last had no code checkpoint, said once per reason.
    no_checkpoint: Option<String>,
    /// A turn is in flight (and holds a slot), from handing over a message until it ends.
    in_turn: bool,
    /// The ticket of the slot this chat is queued for.
    ticket: Option<u64>,
    /// The scheduler's way to hand this chat a slot.
    grants: Sender<u64>,
    /// Every account is used up; the chat resumes by itself at this time (Unix seconds).
    waiting_until: Option<i64>,
    /// The next turn ends a wait for an account, which it announces.
    resuming: bool,
    /// Approvals answered by an allow rule whose `Waiting` status (sent by
    /// the adapter right after the request) is not passed on.
    auto_allowed: usize,
    /// Approvals waiting for the user, so a switch to Bypass permissions
    /// in the middle of a turn can answer them.
    open_approvals: Vec<String>,
    /// The Orchestrator's live session has the brain's context of this
    /// version (see [`brain_prefix`]); `None`: not yet.
    brain_sent: Option<u64>,
    /// The standing "what is open" line this session last heard (see
    /// [`chats_suffix`]); `None`: not yet.
    chats_sent: Option<String>,
    /// Commands that wait for the running turn to end (`/clear` sent mid-turn).
    deferred: Vec<bhippi_protocol::ChatAction>,
    /// The agent could not compact (see [`ChatActor::watch_compaction`]).
    no_summary: bool,
    /// The last context reading was past the automatic compaction size.
    over_context: bool,
    /// Folders added with `/add-dir` the agent has not been told about yet.
    dir_note: Vec<PathBuf>,
    /// The live session was started ahead of its first message (after a
    /// switch of agent): how that message must open it.
    warm: Option<Warm>,
    /// Background tasks the live session started and has not ended; they
    /// end as unknown when the session goes.
    open_tasks: lost_tasks::OpenTasks,
    /// Retries, watchdog and loop detection (H1, see [`robust`]).
    guard: robust::TurnGuard,
    /// The turn that stopped because its sign-in ran out; it goes on once
    /// the agent is signed in again (H1.6).
    sign_in_wait: Option<Pending>,
}

/// How the first message to a session started ahead of time opens it: as
/// [`ChatActor::run_turn`] would have decided when starting it then.
#[derive(Debug, Clone, Copy)]
struct Warm {
    /// The earlier session lived under another account: a continuation note.
    continuation: bool,
    /// Nothing to resume in a chat with history: a summary of it.
    fresh: bool,
}

impl ChatActor {
    fn chat_id(&self) -> &str {
        &self.target.chat_id
    }

    fn release(&self) {
        lock(&self.inner.running_accounts).remove(self.chat_id());
        lock(&self.inner.scheduler).release(self.chat_id());
    }

    /// `own_turn`: see [`Pending::own_turn`].
    async fn on_send(
        &mut self,
        text: String,
        files: Vec<PathBuf>,
        target: ChatTarget,
        own_turn: bool,
    ) {
        // The user moved on from a turn that waited for a sign-in.
        self.sign_in_wait = None;
        let message_id = uuid::Uuid::new_v4().to_string();
        let seq = self.inner.record(
            self.chat_id(),
            AgentEvent::UserMessage {
                message_id: message_id.clone(),
                text: text.clone(),
                files: files.iter().map(|f| f.to_string_lossy().into_owned()).collect(),
            },
        );
        let waits = self.waiting_until.is_some();
        self.pending.push_back(Pending {
            text,
            files,
            target: target.clone(),
            seq,
            message_id: Some(message_id.clone()),
            waited: waits,
            handed: false,
            unread_steer: false,
            own_turn,
        });
        if waits {
            // The user may have moved to another agent or account meanwhile,
            // or bought more usage: check before making this wait too.
            self.recheck_wait(Some(target)).await;
        } else {
            self.pump().await;
        }
        if let Some(left) =
            self.pending.iter_mut().find(|p| p.message_id.as_deref() == Some(&message_id))
        {
            left.waited = true;
        }
    }

    /// Drops the messages that wait here. They stay in the chat's history,
    /// no longer shown as about to be read.
    fn drop_pending(&mut self) {
        for dropped in std::mem::take(&mut self.pending) {
            if let Some(message_id) = dropped.message_id.filter(|_| dropped.waited) {
                self.inner.record(self.chat_id(), AgentEvent::MessageRead { message_id });
            }
        }
    }

    /// The session is gone (or going): messages it was given mid-turn and
    /// never read wait for the next session, ahead of later ones.
    fn reclaim_steered(&mut self) {
        for unread in std::mem::take(&mut self.steered).into_iter().rev() {
            self.pending.push_front(unread);
        }
    }

    /// The agent died: like what waits, its unread messages do not run by
    /// themselves, but the next message brings them along.
    fn keep_undelivered(&mut self) {
        for unread in std::mem::take(&mut self.steered) {
            if let Some(message_id) = unread.message_id {
                self.inner.record(self.chat_id(), AgentEvent::MessageRead { message_id });
            }
            self.undelivered.push((unread.text, unread.files));
        }
    }

    /// The turn's account is signed out: the same signal a mid-session
    /// sign-out gives. The switch when the turn may go on on another account.
    fn sign_in_ended(&mut self, account: Option<Account>) -> Option<Switch> {
        let reason = ExhaustedReason::AuthExpired;
        self.inner.record_from(
            self.chat_id(),
            AgentEvent::AccountExhausted { reason, resets_at: None },
            Some((&self.target, account.as_ref())),
        );
        let account = account?;
        self.inner.mark_exhausted(&account, reason, None);
        if !self.inner.auto_switch(self.chat_id()) {
            return None;
        }
        if let Some(turn) = &mut self.turn {
            turn.tried.push(account.id.clone());
        }
        Some(Switch { from: account, reason, resets_at: None })
    }

    /// The user pressed Stop before the turn reached the agent.
    fn turn_stopped(&mut self) {
        self.guard.ended();
        self.guard.retry_at = None;
        self.in_turn = false;
        self.turn = None;
        self.resuming = false;
        self.drop_pending();
        self.release();
        self.inner.live_activity(self.chat_id(), None);
        self.inner.record(self.chat_id(), AgentEvent::TurnInterrupted);
        self.inner.status(self.chat_id(), ChatStatus::Idle);
    }

    /// Snapshots the working folder as the checkpoint of the message about
    /// to start a turn (when checkpoints are on). A failure only means that
    /// message has no code restore.
    /// The agent only starts once this returns, so a snapshot that is not
    /// done by then is given up: it could already hold the agent's edits.
    async fn checkpoint(&mut self, message_id: &str) {
        let Some(checkpoints) = self.inner.checkpoints() else { return };
        /// Also when Stop drops this future.
        struct GiveUp(Arc<checkpoints::Gate>);
        impl Drop for GiveUp {
            fn drop(&mut self) {
                self.0.cancel();
            }
        }
        let gate = GiveUp(Arc::new(checkpoints::Gate::default()));
        let (cwd, chat, message) =
            (self.target.cwd.clone(), self.chat_id().to_string(), message_id.to_string());
        let theirs = gate.0.clone();
        let mut task = tokio::task::spawn_blocking(move || {
            checkpoints.snapshot_unless(&cwd, &chat, &message, &theirs)
        });
        let wait = *lock(&self.inner.checkpoint_wait);
        let done = match tokio::time::timeout(wait, &mut task).await {
            Ok(done) => done,
            Err(_) if gate.0.cancel() => {
                return self.say_no_checkpoint(format!("it took over {} s", wait.as_secs()));
            }
            // Complete, and being saved right now.
            Err(_) => task.await,
        };
        match done {
            Ok(Ok(_)) => self.no_checkpoint = None,
            Ok(Err(err)) => self.say_no_checkpoint(err.to_string()),
            Err(err) => self.say_no_checkpoint(err.to_string()),
        }
    }

    /// Without its checkpoint a message cannot offer "Restore code": the chat
    /// says so, once per reason.
    fn say_no_checkpoint(&mut self, why: String) {
        log_line!("chat {}: no code checkpoint: {why}", self.chat_id());
        if self.no_checkpoint.as_ref() == Some(&why) {
            return;
        }
        let message = format!(
            "The code was not saved before this message, so it cannot be restored to here: {why}."
        );
        self.no_checkpoint = Some(why);
        self.inner.record(self.chat_id(), AgentEvent::Error { message, fatal: false });
    }

    /// A message for the running turn: handed to the live session at once
    /// when its agent takes messages mid-turn; otherwise sent like any other.
    async fn on_steer(&mut self, text: String, files: Vec<PathBuf>, target: ChatTarget, now: bool) {
        if !self.steerable(&target) {
            return self.on_send(text, files, target, false).await;
        }
        // What the user sent before this one goes in before it. What waits
        // for a turn of its own stays, and holds nobody up: a `/compact`
        // behind a long turn once kept every later message for 94 minutes.
        self.hand_over_waiting().await;
        let message_id = uuid::Uuid::new_v4().to_string();
        let seq = self.inner.record(
            self.chat_id(),
            AgentEvent::UserMessage {
                message_id: message_id.clone(),
                text: text.clone(),
                files: files.iter().map(|f| f.to_string_lossy().into_owned()).collect(),
            },
        );
        let message = Pending {
            text,
            files,
            target,
            seq,
            message_id: Some(message_id),
            waited: true,
            handed: false,
            unread_steer: true,
            own_turn: false,
        };
        if let Some(message) = self.hand_over(message, now).await {
            // The session went away: the message runs as the next turn.
            self.pending.push_back(message);
            self.pump().await;
        }
    }

    /// Whether a message for `target` can go into the running turn. One for
    /// another agent or folder cannot: it waits for the turn to end and
    /// then switches.
    fn steerable(&self, target: &ChatTarget) -> bool {
        self.in_turn
            && target.agent_id == self.target.agent_id
            && target.cwd == self.target.cwd
            && lock(&self.inner.store)
                .chat_account_id(self.chat_id())
                .is_ok_and(|id| id.as_deref() == self.account.as_ref().map(|a| a.id.as_str()))
            && self.session.is_some()
            && self
                .inner
                .adapters
                .get(&self.target.agent_id)
                .is_some_and(|a| a.capabilities().steer)
    }

    /// Gives the live session a message for its running turn. The message
    /// comes back when the session is gone.
    async fn hand_over(&mut self, message: Pending, now: bool) -> Option<Pending> {
        let (Some(handle), Some(message_id)) = (&self.session, message.message_id.clone()) else {
            return Some(message);
        };
        // Lines attached from the editor go into the prompt itself.
        let (text, files) =
            bhippi_protocol::editor_context::inline_context(&message.text, &message.files);
        let input = UserInput { text, files, ..Default::default() };
        let command = SessionCommand::Steer { input, message_id, now };
        if handle.commands.send(command).await.is_err() {
            return Some(message);
        }
        self.steered.push(message);
        None
    }

    /// The user's messages that came while a turn was starting (or waited
    /// for an account) go into it now, not one by one after it.
    async fn hand_over_waiting(&mut self) {
        for mut message in std::mem::take(&mut self.pending) {
            if message.own_turn || !self.steerable(&message.target) {
                self.pending.push_back(message);
                continue;
            }
            message.waited = true;
            message.unread_steer = true;
            if let Some(message) = self.hand_over(message, false).await {
                self.pending.push_back(message);
            }
        }
    }

    /// Starts the next pending message if nothing else is in the way.
    async fn pump(&mut self) {
        while !self.in_turn
            && self.ticket.is_none()
            && self.waiting_until.is_none()
            && self.guard.retry_at.is_none()
            && !self.pending.is_empty()
        {
            let priority = self.priority();
            let request =
                lock(&self.inner.scheduler).request(&self.target.chat_id, priority, &self.grants);
            match request {
                Request::Granted => self.start_turn().await,
                Request::Queued(ticket) => {
                    self.ticket = Some(ticket);
                    self.inner.status(self.chat_id(), ChatStatus::Queued);
                }
            }
        }
        self.hand_over_waiting().await;
    }

    /// How urgently this chat's turn should run (see [`Priority`]).
    fn priority(&self) -> Priority {
        let store = lock(&self.inner.store);
        let Ok(Some(chat)) = store.chat(&self.target.chat_id) else { return Priority::User };
        if store.is_hidden_project(&chat.project_id).unwrap_or(false) {
            Priority::Lead
        } else if matches!(
            chat.origin,
            bhippi_protocol::ChatOrigin::User
                | bhippi_protocol::ChatOrigin::Handoff
                | bhippi_protocol::ChatOrigin::SubChatUser
        ) {
            Priority::User
        } else {
            Priority::Background
        }
    }

    async fn on_grant(&mut self, ticket: u64) {
        // A grant for a request the chat has since withdrawn was already given back.
        if self.ticket != Some(ticket) {
            return;
        }
        self.ticket = None;
        if self.pending.is_empty() {
            self.release();
        } else {
            self.start_turn().await;
        }
        self.pump().await;
    }

    /// Hands the oldest pending message to the agent. The caller holds a slot.
    async fn start_turn(&mut self) {
        let Some(next) = self.pending.pop_front() else {
            self.release();
            return;
        };
        // Said at once: the code snapshot, the account's check and the
        // agent's start take up to seconds, with nothing to see and no Stop.
        self.inner.works(self.chat_id());
        self.switch_to(&next.target).await;
        if let Some(message_id) = &next.message_id {
            if next.waited {
                let message_id = message_id.clone();
                self.inner.record(self.chat_id(), AgentEvent::MessageRead { message_id });
            }
            let stop = self.stop.clone();
            if stop.unless_stopped(self.checkpoint(message_id)).await.is_none() {
                return self.turn_stopped();
            }
        }
        self.turn = Some(Turn {
            text: next.text,
            files: next.files,
            seq: next.seq,
            message_id: next.message_id,
            tried: Vec::new(),
            handed: next.handed,
            unread_steer: next.unread_steer,
        });
        let limits = robust::limits(&lock(&self.inner.store));
        self.guard.new_turn(limits);
        self.run_turn(None).await;
    }

    /// Runs `self.turn` on the right account: picks it, (re)starts the
    /// session there when needed, and hands the message over. `switched`:
    /// the account the turn just ran out on, announced once the next is known.
    async fn run_turn(&mut self, mut switched: Option<Switch>) {
        // The CLI refused to resume the chat's session once already.
        let mut resume_refused = false;
        // The session was found gone when the message was handed over once already.
        let mut restarted = false;
        let stop = self.stop.clone();
        loop {
            let Some(turn) = &self.turn else {
                self.release();
                return;
            };
            let account = match self.inner.route(self.chat_id(), &self.target.agent_id, &turn.tried)
            {
                Route::Unmanaged => None,
                Route::Use(account) => Some(*account),
                Route::NoneAvailable(_resets_at) => {
                    let agent_id = self.target.agent_id.clone();
                    if stop
                        .unless_stopped(self.refresh_exhausted_accounts(&agent_id, &turn.tried))
                        .await
                        .is_none()
                    {
                        return self.turn_stopped();
                    }
                    let Some(turn) = &self.turn else { return self.release() };
                    match self.inner.route(self.chat_id(), &self.target.agent_id, &turn.tried) {
                        Route::Use(account) => Some(*account),
                        Route::Unmanaged => None,
                        Route::NoneAvailable(resets_at) => {
                            // H1.2: another agent may take the turn over.
                            if self.fall_back().await {
                                continue;
                            }
                            return self.wait_for_account(resets_at);
                        }
                    }
                }
            };
            if let Some(a) = &account {
                // A CLI login can change outside the application.
                if let Some(expected) = a.identity.as_ref().filter(|i| i.email.is_some())
                    && matches!(a.agent_id.as_str(), "claude" | "codex")
                    && a.kind != AccountKind::ApiKey
                {
                    let login = stop.unless_stopped(self.inner.login_now(a, expected)).await;
                    let Some(login) = login else { return self.turn_stopped() };
                    if login != LoginNow::Same {
                        self.end_session().await;
                    }
                    let label = &a.label;
                    match login {
                        LoginNow::Same => {}
                        // The next account takes over, as when one is used up.
                        LoginNow::SignedOut => {
                            let message = format!(
                                "The account \"{label}\" is signed out. Sign in again in \
                                 Settings › Providers, or pick another account."
                            );
                            match self.sign_in_ended(Some(a.clone())) {
                                Some(switch) => {
                                    switched = Some(switch);
                                    continue;
                                }
                                None => return self.turn_failed(message),
                            }
                        }
                        LoginNow::Other => {
                            return self.turn_failed(format!(
                                "\"{label}\" is signed in as someone else now, so nothing was \
                                 sent. Check the account in Settings › Providers."
                            ));
                        }
                        LoginNow::Unknown => {
                            return self.turn_failed(format!(
                                "\"{label}\" did not say in time whether it is signed in (the PC \
                                 may be busy). Try again, or check it in Settings › Providers."
                            ));
                        }
                    }
                }
                lock(&self.inner.running_accounts).insert(self.chat_id().to_owned(), a.clone());
            }
            let label = account.as_ref().map_or(DEFAULT_ACCOUNT_LABEL, |a| a.label.as_str());
            if let Some(switch) = switched.take() {
                let event = AgentEvent::AccountSwitched {
                    from: switch.from.label,
                    to: label.to_string(),
                    reason: switch.reason,
                    resets_at: switch.resets_at,
                };
                self.inner.record(self.chat_id(), event);
            }
            if std::mem::take(&mut self.resuming) {
                let event = AgentEvent::AccountResumed { account: label.to_string() };
                self.inner.record(self.chat_id(), event);
            }

            // A live session on another account cannot serve this turn.
            let account_id = account.as_ref().map(|a| a.id.as_str());
            if self.session.is_some()
                && (self.account.as_ref().map(|a| a.id.as_str()) != account_id
                    || self.account.as_ref().and_then(|a| a.identity.as_ref())
                        != account.as_ref().and_then(|a| a.identity.as_ref()))
            {
                self.end_session().await;
            }

            // Changed standing guidance (a game appeared, computer use was
            // switched on) goes into the next message once; the session, its
            // prompt cache and its thread are kept (harness plan H4.3). Tools
            // of Bhippi's server that were not listed when the session
            // started are reached through its `more_tools`, so no restart is
            // needed; only MCP servers added in Settings wait for the next
            // session.
            let mut guidance_note = None;
            let command = self.turn.as_ref().is_some_and(|t| bhippi_protocol::is_compact(&t.text));
            if self.session.is_some() && !command {
                let now = self.inner.extra_guidance(self.chat_id());
                if self.session_guidance != now {
                    guidance_note = now.as_deref().map(guidance_message);
                    self.session_guidance = now;
                }
            }

            let mut continuation = false;
            // A fresh session (nothing to resume) in a chat with an earlier
            // conversation: its first message carries a summary of it.
            let mut fresh = false;
            // A new native session (nothing resumed or copied): its first
            // message opens with the environment snapshot (H4.7).
            let mut new_session = false;
            // A session started ahead (after a switch of agent): its first
            // message opens it the way a start here would have.
            if self.session.is_some()
                && let Some(warm) = self.warm.take()
            {
                continuation = warm.continuation;
                fresh = warm.fresh;
                new_session = fresh || continuation;
            }
            if self.session.is_none() {
                self.warm = None;
                self.inner.works(self.chat_id());
                if !self.inner.can_resume_on(self.chat_id(), account.as_ref())
                    && !self.inner.carry_session(
                        self.chat_id(),
                        &self.target.agent_id,
                        account.as_ref(),
                    )
                {
                    // The native session lives under another account's
                    // profile and could not be copied to this one.
                    let store = lock(&self.inner.store);
                    continuation = store.native_session_id(self.chat_id()).ok().flatten().is_some();
                    let _ = store.set_native_session_id(self.chat_id(), None);
                }
                // A forked chat's first start copies the original session
                // (it already has the history: no summary): (copied
                // session, message to rewind the copy to).
                let fork = if continuation {
                    None
                } else {
                    self.inner.pending_fork(self.chat_id(), &self.target.agent_id)
                };
                fresh = !continuation
                    && fork.is_none()
                    && lock(&self.inner.store)
                        .native_session_id(self.chat_id())
                        .ok()
                        .flatten()
                        .is_none();
                let env = match &account {
                    None => Ok(Vec::new()),
                    Some(account) => accounts::account_env_with(account, &*self.inner.secrets)
                        .map_err(|err| StartError {
                            auth: matches!(err, AccountError::MissingKey(_)),
                            message: err.to_string(),
                        }),
                };
                let started = match env {
                    Ok(env) => {
                        stop.unless_stopped(self.inner.start_session(&self.target, env)).await
                    }
                    Err(err) => Some(Err(err)),
                };
                let Some(started) = started else { return self.turn_stopped() };
                match started {
                    Ok((handle, guidance)) => {
                        new_session = fresh || continuation;
                        self.session_guidance = guidance;
                        self.session = Some(handle);
                        self.session_target = Some(self.target.clone());
                        if let Some(account) = &account {
                            self.inner.ran_on(self.chat_id(), account);
                        }
                        self.account = account.clone();
                    }
                    Err(StartError { message, auth }) => {
                        // The CLI does not have the session we asked it to
                        // resume (it lives under another sign-in, or was
                        // deleted): start fresh, once, with a summary.
                        let resumed = || lock(&self.inner.store).native_session_id(self.chat_id());
                        if !auth
                            && !resume_refused
                            && is_resume_refusal(&message)
                            && resumed().ok().flatten().is_some()
                        {
                            resume_refused = true;
                            log_line!(
                                "chat {}: its session could not be resumed, starting a new one",
                                self.chat_id()
                            );
                            let _ =
                                lock(&self.inner.store).set_native_session_id(self.chat_id(), None);
                            continue;
                        }
                        if auth && let Some(switch) = self.sign_in_ended(account) {
                            switched = Some(switch);
                            continue;
                        }
                        return self.turn_failed(message);
                    }
                }
                if let Some((_, rewind_to)) = fork {
                    self.inner.forget_fork_source(self.chat_id());
                    // The copy holds the original's later turns too: take
                    // it back to the fork point. If that fails, start
                    // fresh with a summary instead.
                    if let Some(next) = rewind_to
                        && self.native_rewind(&next).await.is_err()
                    {
                        self.end_session().await;
                        let _ = lock(&self.inner.store).set_native_session_id(self.chat_id(), None);
                        continue;
                    }
                }
            }

            if let Some(account) = &account
                && let Err(err) = lock(&self.inner.store)
                    .touch_account(&account.id, self.inner.clock.now_millis())
            {
                log_line!("could not record the account's use: {err}");
            }
            let Some(turn) = &self.turn else { return };
            let history = || {
                let mut history = match turn.seq.filter(|_| !turn.handed) {
                    Some(seq) => {
                        read_long(&self.inner.store, |s| s.events_before(self.chat_id(), seq))
                    }
                    None => read_long(&self.inner.store, |s| s.conversation_events(self.chat_id())),
                };
                if turn.handed
                    && let Ok(events) = &mut history
                {
                    // The turn moved here half done: what the agent did and
                    // read meanwhile counts, but not the message itself nor
                    // the ones that still wait their turn.
                    events.retain(|event| match event {
                        AgentEvent::UserMessage { message_id, .. } => {
                            turn.message_id.as_ref() != Some(message_id)
                                && !self
                                    .pending
                                    .iter()
                                    .any(|p| p.message_id.as_ref() == Some(message_id))
                        }
                        _ => true,
                    });
                }
                // What a rewind took back is not part of it any more, nor
                // what came before a `/clear`.
                bhippi_protocol::since_last_clear(bhippi_protocol::visible_events(
                    history.unwrap_or_default(),
                ))
            };
            // An agent's own command goes alone; the notes wait for the
            // next message.
            let alone = command && !continuation && !fresh;
            let (text, extra) = if alone {
                (turn.text.clone(), Vec::new())
            } else {
                let text = if continuation {
                    continuation_message(&history(), &turn.text)
                } else if fresh {
                    brief::earlier_conversation_message(&history(), &turn.text)
                        .unwrap_or_else(|| turn.text.clone())
                } else {
                    turn.text.clone()
                };
                // Folders added with /add-dir since the agent last heard.
                let text = match commands::dir_note(&mut self.dir_note) {
                    Some(note) => format!("{note}\n\n{text}"),
                    None => text,
                };
                let text = match guidance_note {
                    Some(note) => format!("{note}\n\n{text}"),
                    None => text,
                };
                // A new session: the project's kind, commands, toolchains and git
                // state, so the agent need not look them up (H4.7).
                let text = match new_session
                    .then(|| self.inner.environment_block(&self.target, &turn.text))
                    .flatten()
                {
                    Some(env) => format!("{env}\n\n{text}"),
                    None => text,
                };
                // The Orchestrator: who it is, how to speak, what it remembers.
                let text = match brain_prefix(
                    &self.inner,
                    &self.target.chat_id,
                    &mut self.brain_sent,
                    &turn.text,
                ) {
                    Some(context) => format!("{context}\n\n{text}"),
                    None => text,
                };
                // A project chat: who it is and what is open, when that changed.
                let text = match chats_suffix(
                    &self.inner,
                    &self.target.chat_id,
                    &mut self.chats_sent,
                    &text,
                ) {
                    Some(line) => format!("{text}\n\n{line}"),
                    None => text,
                };
                // A long task's working notes, once per session (harness H3.1).
                let notes = notes::line_once(
                    &lock(&self.inner.store),
                    self.chat_id(),
                    fresh || continuation,
                );
                let text = match notes {
                    Some(line) => format!("{line}\n\n{text}"),
                    None => text,
                };
                // After a loop: one short nudge ahead of the message (H1.4).
                let text = match self.guard.nudge.take() {
                    Some(nudge) => format!("{nudge}\n\n{text}"),
                    None => text,
                };
                // Messages the agent died without reading.
                let (undelivered, extra) = undelivered_note(&self.undelivered);
                let text = match undelivered {
                    Some(note) => format!("{note}\n\n{text}"),
                    None => text,
                };
                (text, extra)
            };
            // A retry sends the request again under no id: the agent
            // already has one message with that id. So does one that was
            // sent it mid-turn.
            let id =
                turn.message_id.clone().filter(|_| self.guard.attempt == 0 && !turn.unread_steer);
            let sent = match &self.session {
                Some(handle) => {
                    // Lines attached from the editor go into the prompt itself.
                    let files: Vec<PathBuf> = turn.files.iter().cloned().chain(extra).collect();
                    let (text, files) =
                        bhippi_protocol::editor_context::inline_context(&text, &files);
                    let input = UserInput { text, files, id };
                    lock(&self.inner.control_turns).insert(self.chat_id().to_owned());
                    handle.commands.send(SessionCommand::Send(input)).await.is_ok()
                }
                None => false,
            };
            if sent {
                self.in_turn = true;
                self.guard.sent();
                if !alone {
                    self.undelivered.clear();
                }
                if let Some(turn) = &mut self.turn {
                    turn.handed = true;
                }
            } else {
                self.inner.release_control(self.chat_id());
                self.session = None;
                self.session_target = None;
                self.lose_open_tasks();
                self.brain_sent = None;
                self.chats_sent = None;
                self.warm = None;
                // The CLI exited between turns just as this message came,
                // before its exit reached us: the message was not taken, so
                // start the agent again (resuming its session), once.
                if !std::mem::replace(&mut restarted, true) {
                    continue;
                }
                self.turn_failed("The agent stopped before it could take the message.".into());
            }
            return;
        }
    }

    /// Asks the CLIs of `agent_id`'s used-up accounts for their limits now,
    /// before a turn is told to wait: the stored mark can outlive a reset,
    /// an upgrade or a new sign-in. All at once, each with its own sign-in.
    /// `tried`: accounts that failed this very turn; their marks are newer
    /// than any reading, so they stay.
    async fn refresh_exhausted_accounts(&self, agent_id: &str, tried: &[String]) {
        let accounts = lock(&self.inner.store)
            .list_accounts(Some(agent_id))
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.enabled && a.exhausted_until.is_some() && !a.needs_login)
            .filter(|a| !tried.contains(&a.id));
        let mut checks = tokio::task::JoinSet::new();
        for account in accounts {
            let inner = self.inner.clone();
            checks.spawn(async move { inner.refresh_exhausted(&account).await });
        }
        while checks.join_next().await.is_some() {}
    }

    /// The chat waits for an account: checks again now, for `target` when
    /// the user moved the chat (its waiting messages then go there), and
    /// goes on when an account can run it.
    async fn recheck_wait(&mut self, target: Option<ChatTarget>) {
        let Some(until) = self.waiting_until else { return };
        if let Some(target) = target {
            for waiting in &mut self.pending {
                waiting.target = target.clone();
            }
        }
        let Some(agent_id) = self.pending.front().map(|p| p.target.agent_id.clone()) else {
            self.waiting_until = None;
            return;
        };
        let mut route = self.inner.route(self.chat_id(), &agent_id, &[]);
        if matches!(route, Route::NoneAvailable(_)) {
            let stop = self.stop.clone();
            // Stopped: the `Interrupt` behind it ends the wait.
            if stop.unless_stopped(self.refresh_exhausted_accounts(&agent_id, &[])).await.is_none()
            {
                return;
            }
            route = self.inner.route(self.chat_id(), &agent_id, &[]);
        }
        match route {
            Route::NoneAvailable(Some(at)) => {
                if at != until {
                    self.waiting_until = Some(at);
                    let event = AgentEvent::NoAccountAvailable { resets_at: Some(at) };
                    self.inner.record(self.chat_id(), event);
                }
            }
            _ => self.on_wait_over().await,
        }
    }

    /// Two of Bhippi's accounts can be one sign-in (the same person signed in
    /// twice, or the CLI's own login changed in a terminal): they share one
    /// limit, so moving the turn from one to the other only fails again.
    /// Passes over those, and says so once.
    async fn skip_same_sign_ins(
        &mut self,
        used_up: &Account,
        reason: ExhaustedReason,
        until: Option<i64>,
    ) {
        let mut mine = None;
        loop {
            let Some(turn) = &self.turn else { return };
            let Route::Use(next) =
                self.inner.route(self.chat_id(), &self.target.agent_id, &turn.tried)
            else {
                return;
            };
            let (a, b) = tokio::join!(
                async {
                    match mine.take() {
                        Some(known) => Some(known),
                        None => self.inner.current_identity(used_up).await,
                    }
                },
                self.inner.current_identity(&next),
            );
            let (Some(a), Some(b)) = (a, b) else { return };
            if !a.same_as(&b) {
                return;
            }
            mine = Some(a);
            {
                let store = lock(&self.inner.store);
                let now = self.inner.clock.now_secs();
                // Only a reading that shows the limit: any other would undo
                // the mark below.
                if let Ok(Some(reading)) = store.usage_limits(&used_up.id)
                    && reading.windows.iter().any(|w| w.used_at(now) >= 100.0)
                {
                    let _ = store.set_usage_limits(&next.id, &reading);
                }
            }
            self.inner.mark_exhausted(&next, reason, until);
            if let Some(turn) = &mut self.turn {
                turn.tried.push(next.id.clone());
            }
            let message = format!(
                "\"{}\" and \"{}\" are signed in as the same account, so they share one limit. \
                 Sign in to one of them again with another account in Settings › Providers.",
                used_up.label, next.label
            );
            self.inner.record(self.chat_id(), AgentEvent::Error { message, fatal: false });
        }
    }

    /// No account can run the turn. With a reset time the chat waits for it
    /// (as `Queued`, without a slot) and keeps the turn; otherwise it fails.
    fn wait_for_account(&mut self, resets_at: Option<i64>) {
        self.inner.record(self.chat_id(), AgentEvent::NoAccountAvailable { resets_at });
        let Some(at) = resets_at else {
            let name = self
                .inner
                .adapters
                .get(&self.target.agent_id)
                .map_or(self.target.agent_id.as_str(), |a| a.display_name());
            return self.turn_failed(format!(
                "No {name} account can run this: sign in again, enable an account or add one."
            ));
        };
        if let Some(turn) = self.turn.take() {
            let target = self.target.clone();
            self.pending.push_front(Pending {
                text: turn.text,
                files: turn.files,
                target,
                seq: turn.seq,
                message_id: turn.message_id,
                // The agent had it once: it is not shown as unread.
                waited: false,
                handed: turn.handed,
                unread_steer: turn.unread_steer,
                own_turn: false,
            });
        }
        self.in_turn = false;
        self.guard.ended();
        self.waiting_until = Some(at);
        self.release();
        self.inner.status(self.chat_id(), ChatStatus::Queued);
    }

    /// The earliest reset time has come: try the waiting turn again.
    async fn on_wait_over(&mut self) {
        self.waiting_until = None;
        self.resuming = !self.pending.is_empty();
        self.pump().await;
    }

    async fn end_session(&mut self) {
        self.reclaim_steered();
        self.inner.release_control(self.chat_id());
        if let Some(handle) = self.session.take() {
            let _ = handle.commands.send(SessionCommand::Dispose).await;
        }
        self.lose_open_tasks();
        self.session_target = None;
        self.brain_sent = None;
        self.chats_sent = None;
        self.warm = None;
    }

    /// The session is gone: nobody will report how its background tasks
    /// end, so they end now, as unknown (never "Running" forever), and
    /// nobody waits for the user's answers any more.
    fn lose_open_tasks(&mut self) {
        self.open_approvals.clear();
        self.inner.chat_stopped(self.chat_id());
        for task_id in self.open_tasks.take() {
            self.inner.record(self.chat_id(), lost_tasks::lost(task_id, lost_tasks::SESSION_ENDED));
        }
    }

    /// Nothing runs, waits or is queued: the chat can move over right now.
    fn is_idle(&self) -> bool {
        !self.in_turn
            && self.turn.is_none()
            && self.pending.is_empty()
            && self.ticket.is_none()
            && self.waiting_until.is_none()
    }

    /// The picker changed the chat's agent, model, effort or mode. An idle
    /// chat moves its live session over now and, without one (another agent,
    /// say), starts the new one ahead of the next message. A busy chat
    /// moves over with its next message, as before.
    async fn on_retarget(&mut self, target: ChatTarget) {
        // It waits for an account of the agent it was on: go on with the
        // one the user moved it to.
        if self.waiting_until.is_some() {
            return self.recheck_wait(Some(target)).await;
        }
        if !self.is_idle() {
            self.mode_mid_turn(&target).await;
            return;
        }
        self.switch_to(&target).await;
        if !self.pending.is_empty() {
            // The old session had not read them yet.
            self.pump().await;
        } else if self.session.is_none() {
            self.warm_up().await;
        }
    }

    /// The permission mode the live session follows now (the chat's own
    /// before a session starts).
    fn live_mode(&self) -> PermissionMode {
        self.session_target.as_ref().unwrap_or(&self.target).settings.mode
    }

    /// The user changed the mode during a turn: the session gets it now
    /// (a CLI that can change mid-turn does; Codex takes it with its next
    /// turn), and a switch to Bypass permissions answers the approvals
    /// already waiting and every later one in this turn. Anything else in
    /// the change (agent, model, folder, effort) still waits for the next
    /// message.
    async fn mode_mid_turn(&mut self, target: &ChatTarget) {
        let mode = target.settings.mode;
        let Some(handle) = &self.session else { return };
        if self.live_mode() == mode {
            return;
        }
        let _ = handle.commands.send(SessionCommand::SetMode(mode)).await;
        if let Some(current) = self.session_target.as_mut() {
            current.settings.mode = mode;
        }
        self.target.settings.mode = mode;
        if mode != PermissionMode::FullAuto {
            return;
        }
        for id in std::mem::take(&mut self.open_approvals) {
            self.inner.record(
                self.chat_id(),
                AgentEvent::ApprovalAutoAllowed {
                    approval_id: id.clone(),
                    rule: bhippi_protocol::BYPASS_RULE.to_owned(),
                },
            );
            let approve =
                SessionCommand::Approve { approval_id: id, decision: ApprovalDecision::AllowOnce };
            let _ = handle.commands.send(approve).await;
        }
    }

    /// Starts the chat's session without a turn, deciding now what
    /// [`Self::run_turn`] would decide at the first message (a summary of an
    /// earlier conversation, a continuation note), which that message then
    /// uses. Any failure is left to that message to meet and report.
    async fn warm_up(&mut self) {
        // A forked chat's first start copies and rewinds the original:
        // that stays with the first message.
        if self.inner.pending_fork(self.chat_id(), &self.target.agent_id).is_some() {
            return;
        }
        let account = match self.inner.route(self.chat_id(), &self.target.agent_id, &[]) {
            Route::Unmanaged => None,
            Route::Use(account) => Some(*account),
            Route::NoneAvailable(_) => return,
        };
        let env = match &account {
            None => Vec::new(),
            Some(account) => match accounts::account_env_with(account, &*self.inner.secrets) {
                Ok(env) => env,
                Err(_) => return,
            },
        };
        let mut continuation = false;
        if !self.inner.can_resume_on(self.chat_id(), account.as_ref()) {
            let store = lock(&self.inner.store);
            continuation = store.native_session_id(self.chat_id()).ok().flatten().is_some();
            let _ = store.set_native_session_id(self.chat_id(), None);
        }
        let fresh = !continuation
            && lock(&self.inner.store).native_session_id(self.chat_id()).ok().flatten().is_none();
        let stop = self.stop.clone();
        let Some(started) = stop.unless_stopped(self.inner.start_session(&self.target, env)).await
        else {
            return;
        };
        match started {
            Ok((handle, guidance)) => {
                self.session_guidance = guidance;
                self.session = Some(handle);
                self.session_target = Some(self.target.clone());
                if let Some(account) = &account {
                    self.inner.ran_on(self.chat_id(), account);
                }
                self.account = account;
                self.brain_sent = None;
                self.chats_sent = None;
                self.warm = Some(Warm { continuation, fresh });
            }
            Err(StartError { message, .. }) => {
                log_line!("chat {}: could not start the agent ahead: {message}", self.chat_id());
            }
        }
    }

    /// Brings the live session in line with the target a message was sent
    /// with. Model and mode change in place; a different agent, folder or
    /// effort ends the session so the next start uses them (an agent change
    /// starts fresh, since another CLI cannot resume this one's session).
    async fn switch_to(&mut self, target: &ChatTarget) {
        let agent_changed = target.agent_id != self.target.agent_id;
        self.target = target.clone();
        if agent_changed {
            let store = lock(&self.inner.store);
            let _ = store.set_native_session_id(&target.chat_id, None);
            // The old agent's account goes; one already picked for the new
            // agent (its tile in the model picker) stays.
            let picked = store
                .chat_account_id(&target.chat_id)
                .ok()
                .flatten()
                .and_then(|id| store.account(&id).ok().flatten())
                .is_some_and(|a| a.agent_id == target.agent_id);
            if !picked {
                let _ = store.set_chat_account(&target.chat_id, None);
            }
        }
        let (Some(handle), Some(current)) = (&self.session, &self.session_target) else {
            return;
        };
        if agent_changed
            || current.cwd != target.cwd
            || current.settings.effort != target.settings.effort
        {
            // Everything tied to that session goes with it (the
            // Orchestrator's context is sent again to the new one).
            self.end_session().await;
            self.account = None;
            return;
        }
        if current.settings.model != target.settings.model
            && let Some(model) = &target.settings.model
        {
            let _ = handle.commands.send(SessionCommand::SetModel(model.clone())).await;
        }
        if current.settings.mode != target.settings.mode {
            let _ = handle.commands.send(SessionCommand::SetMode(target.settings.mode)).await;
        }
        self.session_target = Some(target.clone());
    }

    /// Frees the slot and drops what was waiting: a broken agent would only
    /// fail each of them in turn. They stay visible in the chat's history.
    fn turn_failed(&mut self, message: String) {
        self.guard.ended();
        self.guard.retry_at = None;
        self.in_turn = false;
        self.turn = None;
        self.drop_pending();
        self.release();
        self.inner.fail(self.chat_id(), message);
    }

    async fn on_interrupt(&mut self) {
        self.stop.handled();
        qp::stopped(&self.inner, self.chat_id());
        self.inner.chat_stopped(self.chat_id());
        // Stop while a failed turn waits to be sent again: it is not.
        if self.guard.retry_at.is_some() && !self.in_turn {
            return self.turn_stopped();
        }
        // A turn that stopped for its sign-in is not resumed after a Stop.
        self.sign_in_wait = None;
        // A running turn's later messages stay: they go right after it.
        if !self.in_turn {
            self.drop_pending();
        }
        if self.waiting_until.take().is_some() {
            self.resuming = false;
            self.inner.record(self.chat_id(), AgentEvent::TurnInterrupted);
            self.inner.status(self.chat_id(), ChatStatus::Idle);
        } else if self.ticket.take().is_some() {
            lock(&self.inner.scheduler).forget(&self.target.chat_id);
            self.inner.status(self.chat_id(), ChatStatus::Idle);
        } else if self.in_turn
            && let Some(handle) = &self.session
        {
            // An error or a used-up account already on its way must not
            // start the turn again.
            self.guard.stopped = true;
            self.inner.record(self.chat_id(), AgentEvent::TurnInterrupted);
            let _ = handle.commands.send(SessionCommand::Interrupt).await;
        } else if !std::mem::take(&mut self.open_approvals).is_empty()
            && let Some(handle) = &self.session
        {
            // Background work asks after its turn ended: the session says no.
            let _ = handle.commands.send(SessionCommand::Interrupt).await;
        }
    }

    /// The account the turn runs on ran out mid-turn: mark it, and with
    /// auto-switch move the turn to the next account.
    async fn on_exhausted(&mut self, reason: ExhaustedReason, resets_at: Option<i64>) {
        let Some(account) = self.account.clone() else {
            // The CLI's own sign-in: there is no other account, but another
            // agent may take the turn over (H1.2), as when all accounts are
            // used up.
            if self.in_turn
                && self.turn.is_some()
                && !self.guard.stopped
                && reason != ExhaustedReason::AuthExpired
                && self.fall_back().await
            {
                self.in_turn = false;
                self.run_turn(None).await;
            }
            return;
        };
        let until = self.inner.mark_exhausted(&account, reason, resets_at);
        if self.guard.stopped {
            return;
        }
        if !self.in_turn || self.turn.is_none() || !self.inner.auto_switch(self.chat_id()) {
            // The agent ends the turn with an error by itself.
            return;
        }
        self.end_session().await;
        self.in_turn = false;
        if let Some(turn) = &mut self.turn {
            turn.tried.push(account.id.clone());
        }
        if reason != ExhaustedReason::AuthExpired {
            let stop = self.stop.clone();
            if stop.unless_stopped(self.skip_same_sign_ins(&account, reason, until)).await.is_none()
            {
                return self.turn_stopped();
            }
        }
        self.run_turn(Some(Switch { from: account, reason, resets_at: until })).await;
    }

    fn agent_name(&self, agent_id: &str) -> String {
        self.inner.adapters.get(agent_id).map_or(agent_id, |a| a.display_name()).to_owned()
    }

    /// Records an error the agent sent (held back by [`Self::on_event`]).
    fn record_error(&self, message: String) {
        self.inner.record_from(
            self.chat_id(),
            AgentEvent::Error { message, fatal: false },
            Some((self.session_target.as_ref().unwrap_or(&self.target), self.account.as_ref())),
        );
    }

    /// H1.7: the turn of `message_id` was cut off; the chat offers it again.
    fn cut_off(&self, message_id: Option<String>) {
        let notice = bhippi_protocol::HarnessNotice::CutOff { message_id };
        self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
    }

    /// H1.1: the turn just failed with the held error. When that error may
    /// pass and retries are left, the turn waits (keeping its slot) and is
    /// sent again after a backoff; the error is not shown.
    fn retry_after_error(&mut self) -> bool {
        let Some(held) = &self.guard.held_error else { return false };
        if !robust::is_transient(held)
            || self.guard.attempt >= self.guard.limits.retry_max
            || self.guard.fatal
            || self.guard.stopped
            || self.turn.is_none()
            || self.session.is_none()
        {
            return false;
        }
        self.guard.attempt += 1;
        let delay = robust::backoff(*lock(&self.inner.retry_base), self.guard.attempt);
        let reason = robust::short_reason(held);
        self.guard.held_error = None;
        self.in_turn = false;
        self.guard.ended();
        self.guard.retry_at = Some(tokio::time::Instant::now() + delay);
        let notice = bhippi_protocol::HarnessNotice::Retrying {
            attempt: self.guard.attempt,
            max: self.guard.limits.retry_max,
            delay_secs: delay.as_millis().div_ceil(1000) as u64,
            reason,
        };
        self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
        true
    }

    /// A timer of the guard went off (see [`robust::TurnGuard::next_alarm`]).
    async fn on_alarm(&mut self, alarm: robust::Alarm) {
        match alarm {
            robust::Alarm::Retry => {
                self.guard.retry_at = None;
                if self.turn.is_some() {
                    self.run_turn(None).await;
                } else {
                    self.release();
                    self.pump().await;
                }
            }
            robust::Alarm::Silent => {
                self.guard.said_silent();
                if !self.in_turn {
                    return;
                }
                // The probe: is the agent's process still there?
                if self.session.as_ref().is_none_or(|h| h.commands.is_closed()) {
                    let message_id = self.turn.as_ref().and_then(|t| t.message_id.clone());
                    self.inner.release_control(self.chat_id());
                    self.session = None;
                    self.lose_open_tasks();
                    self.keep_undelivered();
                    self.turn_failed("The agent stopped unexpectedly.".into());
                    return self.cut_off(message_id);
                }
                let idle_secs = self.guard.silent_for().as_secs();
                let notice = bhippi_protocol::HarnessNotice::Stalled { idle_secs };
                self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
            }
            robust::Alarm::TimeLimit => {
                self.guard.said_limit();
                let Some(limit) = self.guard.limits.turn_limit else { return };
                if !self.in_turn {
                    return;
                }
                let notice =
                    bhippi_protocol::HarnessNotice::TimeLimit { limit_secs: limit.as_secs() };
                self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
                if let Some(handle) = &self.session {
                    self.guard.stopped = true;
                    self.inner.record(self.chat_id(), AgentEvent::TurnInterrupted);
                    let _ = handle.commands.send(SessionCommand::Interrupt).await;
                }
            }
        }
    }

    /// H1.6: the chat's agent has a sign-in again: the turn that stopped
    /// for it goes on.
    async fn on_signed_in(&mut self, agent_id: &str) {
        if self.sign_in_wait.as_ref().is_some_and(|w| w.target.agent_id == agent_id) {
            if let Some(waiting) = self.sign_in_wait.take() {
                self.pending.push_front(waiting);
            }
            self.pump().await;
        }
    }

    /// H1.2: every account of the chat's agent is used up. With a fallback
    /// list set, the turn moves to its first agent that can run it (the
    /// chat now uses that agent, and the new session gets a summary of the
    /// conversation). Without one, says once that the setting exists.
    async fn fall_back(&mut self) -> bool {
        let current = self.target.agent_id.clone();
        let list = {
            let store = lock(&self.inner.store);
            let mut agents: Vec<String> = self.inner.adapters.keys().cloned().collect();
            agents.sort();
            robust::fallbacks(&store, &current, &agents, &providers::off(&store))
        };
        if list.is_empty() {
            let first = {
                let store = lock(&self.inner.store);
                let asked =
                    store.get_setting(robust::FALLBACK_ASKED_SETTING).ok().flatten().is_some();
                if !asked {
                    let _ = store.set_setting(robust::FALLBACK_ASKED_SETTING, "1");
                }
                !asked
            };
            if first {
                let agent = self.agent_name(&current);
                let notice = bhippi_protocol::HarnessNotice::FallbackOffer { agent };
                self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
            }
            return false;
        }
        if !self.guard.fell_from.contains(&current) {
            self.guard.fell_from.push(current.clone());
        }
        for fallback in list {
            if self.guard.fell_from.contains(&fallback.agent_id)
                || !self.inner.adapters.contains_key(&fallback.agent_id)
                || matches!(
                    self.inner.route(self.chat_id(), &fallback.agent_id, &[]),
                    Route::NoneAvailable(_)
                )
            {
                continue;
            }
            let mut target = self.target.clone();
            target.agent_id = fallback.agent_id.clone();
            target.settings.model = fallback.model.clone();
            let notice = bhippi_protocol::HarnessNotice::FellBack {
                from: self.agent_name(&current),
                to: self.agent_name(&target.agent_id),
            };
            self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
            if let Err(err) = lock(&self.inner.store).set_chat_settings(
                self.chat_id(),
                &target.agent_id,
                target.settings.model.as_deref(),
                target.settings.effort.as_deref(),
                target.settings.mode,
            ) {
                log_line!("could not keep the fallback agent: {err}");
            }
            let _ = self.inner.notices.0.try_send(HubNotice::ChatsChanged);
            self.end_session().await;
            // The messages behind the turn go to the agent that takes it
            // over, not back to the one that is used up.
            for waiting in &mut self.pending {
                if waiting.target.agent_id == current {
                    waiting.target.agent_id = target.agent_id.clone();
                    waiting.target.settings.model = target.settings.model.clone();
                }
            }
            self.switch_to(&target).await;
            if let Some(turn) = &mut self.turn {
                turn.tried.clear();
            }
            return true;
        }
        false
    }

    async fn on_event(&mut self, event: Option<AgentEvent>) {
        if let Some(event) = &event {
            self.guard.touch(event);
            if self.in_turn
                && let Some(notice) = self.guard.loops.observe(event)
            {
                // H1.4: shown once, and the next message carries a nudge.
                self.guard.nudge = Some(robust::NUDGE.to_owned());
                self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
            }
        }
        match &event {
            // H1.1: an error is held until it is known whether the turn
            // is sent again (then the chat does not show it).
            Some(AgentEvent::Error { message, fatal: false }) if self.in_turn => {
                if let Some(earlier) = self.guard.held_error.replace(message.clone()) {
                    self.record_error(earlier);
                }
                return;
            }
            Some(AgentEvent::Error { fatal: true, .. }) if self.in_turn => self.guard.fatal = true,
            Some(AgentEvent::Status { status: ChatStatus::Error })
                if self.in_turn && self.retry_after_error() =>
            {
                return;
            }
            Some(AgentEvent::AccountExhausted { reason: ExhaustedReason::AuthExpired, .. })
                if self.in_turn
                    && !(self.account.is_some() && self.inner.auto_switch(self.chat_id())) =>
            {
                // H1.6: one clear card instead of the error and the notice;
                // the turn goes on after the sign-in.
                self.guard.held_error = None;
                self.guard.sign_in = true;
                if let Some(account) = self.account.clone() {
                    self.inner.mark_exhausted(&account, ExhaustedReason::AuthExpired, None);
                }
                let agent = self.agent_name(&self.target.agent_id.clone());
                let account = self.account.as_ref().map(|a| a.label.clone());
                let notice = bhippi_protocol::HarnessNotice::SignInNeeded { agent, account };
                self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
                return;
            }
            _ => {}
        }
        if let Some(earlier) = self.guard.held_error.take() {
            self.record_error(earlier);
        }
        match event {
            Some(AgentEvent::Status { status })
                if self.in_turn
                    && matches!(
                        status,
                        ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error
                    ) =>
            {
                self.in_turn = false;
                let ended = self.turn.take();
                let cut_off = std::mem::take(&mut self.guard.fatal);
                // The user stopped it: how it broke off is no error.
                let status = if std::mem::take(&mut self.guard.stopped) && !cut_off {
                    ChatStatus::Idle
                } else {
                    status
                };
                if cut_off {
                    self.keep_undelivered();
                } else if self.session.as_ref().is_none_or(|h| h.commands.is_closed()) {
                    self.reclaim_steered();
                }
                if status == ChatStatus::Error && std::mem::take(&mut self.guard.sign_in) {
                    self.sign_in_wait = ended.as_ref().map(|turn| Pending {
                        text: turn.text.clone(),
                        files: turn.files.clone(),
                        target: self.target.clone(),
                        seq: turn.seq,
                        message_id: turn.message_id.clone(),
                        waited: false,
                        handed: turn.handed,
                        unread_steer: turn.unread_steer,
                        own_turn: false,
                    });
                }
                self.guard.ended();
                self.auto_allowed = 0;
                if status == ChatStatus::Error {
                    self.drop_pending();
                }
                // Before recording, so whoever sees the turn end also sees the slot free.
                self.release();
                self.inner.status(self.chat_id(), status);
                let answered = ended.as_ref().map(|t| t.text.clone());
                if cut_off {
                    self.cut_off(ended.and_then(|t| t.message_id));
                }
                if status != ChatStatus::Error {
                    let mut checks = None;
                    if !self.inner.qp.is_reviewer(self.chat_id()) {
                        report::after_turn(self.inner.clone(), self.chat_id());
                        checks = landing::after_turn(
                            self.inner.clone(),
                            self.chat_id().to_string(),
                            self.target.cwd.clone(),
                        );
                    }
                    qp::after_turn(
                        &self.inner,
                        self.chat_id(),
                        answered.as_deref(),
                        &self.target.cwd,
                        checks,
                    );
                }
                self.run_deferred().await;
                self.pump().await;
            }
            // The agent went on by itself after a turn ended (messages sent
            // mid-turn that it read only after an interrupt): a turn of
            // ours until it ends, so new messages go into it.
            Some(AgentEvent::Status { status: ChatStatus::Running })
                if !self.in_turn
                    && self.session.is_some()
                    && self.warm.is_none()
                    && self.pending.is_empty() =>
            {
                self.in_turn = true;
                self.guard.stopped = false;
                self.inner.status(self.chat_id(), ChatStatus::Running);
            }
            Some(AgentEvent::ApprovalRequest {
                approval_id,
                tool_call_id,
                kind,
                title,
                detail,
            }) => {
                // For a command the title is the whole of it as it will run
                // (or marked as shortened), for a file its path. The detail
                // is often the agent's own words, which must not pass for it.
                use bhippi_protocol::ToolKind as K;
                let named = matches!(kind, K::Bash | K::Edit | K::Read | K::Search);
                let request = allow_rules::Request {
                    kind,
                    title: &title,
                    detail: detail.as_deref().filter(|_| !named),
                    cwd: Some(&self.target.cwd),
                };
                // Bypass permissions allows whatever the agent still asks
                // (a CLI that keeps its old rules until the turn ends, or one
                // that asks anyway); else a per-project allow rule may.
                let bypass = self.live_mode() == PermissionMode::FullAuto;
                let rule = if bypass {
                    Some(bhippi_protocol::BYPASS_RULE.to_owned())
                } else {
                    self.inner.allowing_rule(self.chat_id(), &request)
                };
                let id = approval_id.clone();
                if rule.is_none() {
                    self.open_approvals.push(id.clone());
                }
                self.inner.record(
                    self.chat_id(),
                    AgentEvent::ApprovalRequest { approval_id, tool_call_id, kind, title, detail },
                );
                if let (Some(rule), Some(handle)) = (rule, &self.session) {
                    self.inner.record(
                        self.chat_id(),
                        AgentEvent::ApprovalAutoAllowed { approval_id: id.clone(), rule },
                    );
                    let approve = SessionCommand::Approve {
                        approval_id: id,
                        decision: ApprovalDecision::AllowOnce,
                    };
                    if handle.commands.send(approve).await.is_ok() {
                        self.auto_allowed += 1;
                    }
                }
            }
            // The adapter's "waiting for you" after a request a rule answered.
            Some(AgentEvent::Status { status: ChatStatus::Waiting }) if self.auto_allowed > 0 => {
                self.auto_allowed -= 1;
            }
            Some(AgentEvent::AccountExhausted { reason, resets_at }) => {
                self.inner.record_from(
                    self.chat_id(),
                    AgentEvent::AccountExhausted { reason, resets_at },
                    Some((
                        self.session_target.as_ref().unwrap_or(&self.target),
                        self.account.as_ref(),
                    )),
                );
                self.on_exhausted(reason, resets_at).await;
            }
            Some(AgentEvent::CommandsAvailable { commands }) => {
                let agent_id =
                    self.session_target.as_ref().unwrap_or(&self.target).agent_id.clone();
                self.inner.keep_commands(self.chat_id(), &agent_id, commands);
            }
            Some(AgentEvent::UsageLimits { plan, windows }) => {
                let agent_id =
                    self.session_target.as_ref().unwrap_or(&self.target).agent_id.clone();
                let account = self.account.as_ref().map(|a| a.id.as_str());
                let key = bhippi_protocol::limits_key(&agent_id, account);
                self.inner.keep_usage_limits(self.chat_id(), &key, agent_id, plan, windows);
            }
            Some(event) => {
                if let AgentEvent::MessageRead { message_id } = &event {
                    self.steered.retain(|m| m.message_id.as_ref() != Some(message_id));
                }
                self.watch_context(&event);
                self.watch_compaction(&event);
                self.open_tasks.observe(&event);
                self.inner.record_from(
                    self.chat_id(),
                    event,
                    Some((
                        self.session_target.as_ref().unwrap_or(&self.target),
                        self.account.as_ref(),
                    )),
                );
            }
            None => {
                // The adapter closed the stream: the CLI process is gone.
                self.inner.release_control(self.chat_id());
                self.session = None;
                self.lose_open_tasks();
                self.session_target = None;
                // A new process has not heard the Orchestrator's context.
                self.brain_sent = None;
                self.chats_sent = None;
                self.warm = None;
                if self.in_turn {
                    self.keep_undelivered();
                    let message_id = self.turn.as_ref().and_then(|t| t.message_id.clone());
                    self.turn_failed("The agent stopped unexpectedly.".into());
                    self.cut_off(message_id);
                }
                // A clean exit between turns: the next message starts a new process.
                self.reclaim_steered();
                self.pump().await;
            }
        }
    }

    async fn shutdown(mut self) {
        self.inner.release_control(self.chat_id());
        if let Some(handle) = &self.session {
            let _ = handle.commands.send(SessionCommand::Dispose).await;
        }
        self.lose_open_tasks();
        lock(&self.inner.scheduler).forget(&self.target.chat_id);
        let unfinished = self.busy() || self.turn.is_some() || !self.pending.is_empty();
        // Closed and deleted: nothing left to say it to.
        let known = || lock(&self.inner.store).chat(self.chat_id()).ok().flatten().is_some();
        if !unfinished || !known() {
            return;
        }
        self.drop_pending();
        // The turn ends here. Without this the chat would stay "running"
        // when it is restored, with nothing that Stop could reach. A chat
        // already open again says by itself how it is.
        if !lock(&self.inner.chats).contains_key(self.chat_id()) {
            self.inner.record(self.chat_id(), AgentEvent::TurnInterrupted);
            self.inner.status(self.chat_id(), ChatStatus::Idle);
        }
    }
}

/// H1.7: chats whose turn the last run left unfinished get a "cut off"
/// notice naming the message that started it, so the chat offers it again.
fn robust_cut_off(store: &mut Store, chats: &[String]) {
    for chat_id in chats {
        let message_id = store.conversation_events(chat_id).ok().and_then(|events| {
            events.into_iter().rev().find_map(|e| match e {
                AgentEvent::UserMessage { message_id, .. } => Some(message_id),
                _ => None,
            })
        });
        let notice = bhippi_protocol::HarnessNotice::CutOff { message_id };
        if let Err(err) = store.append_event(chat_id, &AgentEvent::Harness { notice }) {
            log_line!("could not offer chat {chat_id}'s cut-off turn again: {err}");
        }
    }
}

/// Records who an account is signed in as. A used-up mark belongs to the
/// sign-in it was made for: another one starts without it.
fn keep_identity(
    store: &Store,
    account_id: &str,
    identity: Option<&bhippi_protocol::AccountIdentity>,
) -> bhippi_store::Result<()> {
    let before = store.account(account_id)?;
    store.set_account_identity(account_id, identity)?;
    if let (Some(before), Some(now)) = (before, identity)
        && let Some(was) = &before.identity
        && was.email.is_some()
        && now.email.is_some()
        && !was.same_as(now)
    {
        store.clear_account_limits(&before)?;
        store.clear_account_exhausted(account_id)?;
        store.set_account_needs_login(account_id, before.needs_login)?;
    }
    Ok(())
}

/// A start failed because the CLI has no session with the id it was told to
/// resume. Claude Code: "No conversation found with session ID: <id>"
/// (verified on 2.1.332); "no rollout found" is Codex's wording for a
/// missing thread (not tried against a real Codex here).
fn is_resume_refusal(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("no conversation found") || message.contains("no rollout found")
}

/// Opens the next message after the agent died with messages unread, and the
/// files attached to them.
fn undelivered_note(unread: &[(String, Vec<PathBuf>)]) -> (Option<String>, Vec<PathBuf>) {
    if unread.is_empty() {
        return (None, Vec::new());
    }
    let (texts, files): (Vec<String>, Vec<Vec<PathBuf>>) = unread.iter().cloned().unzip();
    let note = format!(
        "[Bhippi] The user also sent this while you were working, and it did not reach you:\n\n{}",
        texts.join("\n\n")
    );
    (Some(note), files.concat())
}

async fn run_chat(
    inner: Arc<Inner>,
    target: ChatTarget,
    commands: Receiver<ChatCommand>,
    stop: Arc<StopSignal>,
) {
    let (grants, grants_rx) = async_channel::unbounded();
    let mut actor = ChatActor {
        inner,
        stop,
        target,
        session: None,
        session_target: None,
        session_guidance: None,
        account: None,
        pending: VecDeque::new(),
        turn: None,
        steered: Vec::new(),
        undelivered: Vec::new(),
        no_checkpoint: None,
        in_turn: false,
        ticket: None,
        grants,
        waiting_until: None,
        resuming: false,
        auto_allowed: 0,
        open_approvals: Vec::new(),
        brain_sent: None,
        chats_sent: None,
        deferred: Vec::new(),
        no_summary: false,
        over_context: false,
        dir_note: Vec::new(),
        warm: None,
        open_tasks: lost_tasks::OpenTasks::default(),
        guard: robust::TurnGuard::default(),
        sign_in_wait: None,
    };

    loop {
        let wait: accounts::BoxFuture = match actor.waiting_until {
            Some(at) => actor.inner.clock.sleep_until(at),
            None => Box::pin(std::future::pending()),
        };
        let next_alarm = actor.guard.next_alarm();
        let alarm = async move {
            match next_alarm {
                Some((at, alarm)) => {
                    tokio::time::sleep_until(at).await;
                    alarm
                }
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            // Commands first: a Stop must reach the turn it was pressed on,
            // not the one that starts when that turn ends.
            biased;
            command = commands.recv() => match command {
                Err(_) | Ok(ChatCommand::Close) => break,
                Ok(ChatCommand::Send(text, files, target)) => {
                    actor.on_send(text, files, target, true).await;
                }
                Ok(ChatCommand::Steer(text, files, target, now)) => {
                    actor.on_steer(text, files, target, now).await;
                }
                Ok(ChatCommand::Answer { question_id, answers }) => {
                    actor.inner.record(
                        actor.chat_id(),
                        AgentEvent::QuestionAnswered {
                            question_id: question_id.clone(),
                            answers: answers.clone(),
                        },
                    );
                    if let Some(handle) = &actor.session {
                        let _ = handle.commands.send(SessionCommand::Answer { question_id, answers }).await;
                    }
                }
                Ok(ChatCommand::DecidePlan { approval_id, decision }) => {
                    actor.inner.record(
                        actor.chat_id(),
                        AgentEvent::PlanDecided {
                            approval_id: approval_id.clone(),
                            decision: decision.clone(),
                        },
                    );
                    // The session moves to the mode by itself (the answer
                    // carries it): the next message must not switch again.
                    if let PlanDecision::Approve { mode } = &decision
                        && let Some(target) = actor.session_target.as_mut()
                    {
                        target.settings.mode = *mode;
                    }
                    if let Some(handle) = &actor.session {
                        let _ = handle.commands.send(SessionCommand::DecidePlan { approval_id, decision }).await;
                    }
                }
                Ok(ChatCommand::Approve { approval_id, decision }) => {
                    actor.open_approvals.retain(|a| a != &approval_id);
                    if let Some(handle) = &actor.session {
                        let _ = handle.commands.send(SessionCommand::Approve { approval_id, decision }).await;
                    }
                }
                Ok(ChatCommand::Interrupt) => actor.on_interrupt().await,
                Ok(ChatCommand::Rewind { message_id, scope, resend, target, reply }) => {
                    actor.on_rewind(message_id, scope, resend, target, reply).await;
                }
                Ok(ChatCommand::Action(action, target)) => {
                    actor.on_action(action, target).await;
                }
                Ok(ChatCommand::Retarget(target)) => actor.on_retarget(target).await,
                Ok(ChatCommand::AccountPicked(account)) => {
                    // A pick for another agent comes with a `Retarget`.
                    if actor.pending.front().is_some_and(|p| p.target.agent_id == account.agent_id) {
                        actor.recheck_wait(None).await;
                    }
                }
                Ok(ChatCommand::SignedIn(agent_id)) => actor.on_signed_in(&agent_id).await,
                Ok(ChatCommand::StopTask(task_id)) => {
                    if let Some(handle) = &actor.session {
                        let _ = handle.commands.send(SessionCommand::StopTask(task_id)).await;
                    }
                }
            },
            // The actor holds a sender, so this channel never closes while it runs.
            Ok(ticket) = grants_rx.recv() => actor.on_grant(ticket).await,
            event = next_event(&actor.session) => actor.on_event(event).await,
            () = wait => actor.on_wait_over().await,
            alarm = alarm => actor.on_alarm(alarm).await,
        }
        // `/clear` and the like that waited for a turn which was stopped or
        // failed before it ran: now, or they would hit the next conversation.
        if !actor.deferred.is_empty() && actor.is_idle() {
            actor.run_deferred().await;
        }
    }

    actor.shutdown().await;
}

#[cfg(test)]
mod tests;
