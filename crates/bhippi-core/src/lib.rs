//! Session runtime: starts agent sessions, persists their events, feeds the UI.
//!
//! Each chat gets one actor task on the core's Tokio runtime. The actor owns
//! the chat's adapter session, so everything that happens to a chat (user
//! messages, agent events, approvals) is handled in order. Every event is
//! written to the store before it is forwarded to the UI.
//!
//! A shared scheduler caps how many turns run at once (see
//! [`Core::set_max_running`]); chats beyond the cap are `Queued`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_channel::{Receiver, Sender};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, Install,
    ModelInfo, PermissionMode, SessionCommand, SessionHandle, StartOptions, UserInput,
};
use bhippi_store::Store;

mod scheduler;
mod worktree;

pub use scheduler::DEFAULT_MAX_RUNNING;
use scheduler::{Request, Scheduler};
pub use worktree::{
    ChatWorktree, WorktreeError, chat_cwd, pick_name, prepare_worktree, project_worktrees_dir,
    remove_chat_worktree, slug,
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
    Send(String, ChatTarget),
    Approve { approval_id: String, decision: ApprovalDecision },
    Interrupt,
    Close,
}

struct Inner {
    store: SharedStore,
    adapters: HashMap<String, Arc<dyn AgentAdapter>>,
    /// Adapter ids in the order they were registered, for listing.
    agent_order: Vec<String>,
    updates: Sender<CoreUpdate>,
    chats: Mutex<HashMap<String, Sender<ChatCommand>>>,
    scheduler: Mutex<Scheduler>,
}

pub struct Core {
    runtime: tokio::runtime::Runtime,
    inner: Arc<Inner>,
}

impl Core {
    /// Returns the core and the stream of updates for the UI.
    pub fn new(
        store: SharedStore,
        adapters: Vec<Arc<dyn AgentAdapter>>,
    ) -> std::io::Result<(Self, Receiver<CoreUpdate>)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("bhippi-core")
            .enable_all()
            .build()?;

        // Agents from a previous run are gone; their chats must not look busy.
        if let Err(err) = lock(&store).reset_active_statuses() {
            eprintln!("could not reset stale chat statuses: {err}");
        }

        let (updates, updates_rx) = async_channel::unbounded();
        let agent_order = adapters.iter().map(|a| a.id().to_string()).collect();
        let adapters = adapters.into_iter().map(|a| (a.id().to_string(), a)).collect();
        let inner = Arc::new(Inner {
            store,
            adapters,
            agent_order,
            updates,
            chats: Mutex::new(HashMap::new()),
            scheduler: Mutex::new(Scheduler::new(DEFAULT_MAX_RUNNING)),
        });
        Ok((Self { runtime, inner }, updates_rx))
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
            let agents: Vec<_> = inner.agents().collect();
            let mut found = Vec::new();
            for (mut info, adapter) in agents {
                info.install = adapter.detect().await;
                found.push(info);
            }
            let _ = tx.send(found).await;
        });
        rx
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
        let (tx, rx) = async_channel::bounded(1);
        let adapter = self.inner.adapters.get(agent_id).cloned();
        let agent_id = agent_id.to_string();
        self.runtime.spawn(async move {
            let result = match adapter {
                Some(adapter) => adapter.models(&[]).await.map_err(|e| e.to_string()),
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
        self.command(target.clone(), ChatCommand::Send(text, target));
    }

    pub fn approve(&self, chat_id: &str, approval_id: String, decision: ApprovalDecision) {
        self.command_existing(chat_id, ChatCommand::Approve { approval_id, decision });
    }

    /// Stops the current turn and drops the chat's messages that have not
    /// reached the agent yet. A queued chat leaves the queue and goes back to
    /// `Idle` without starting its agent. The chat stays usable.
    pub fn interrupt(&self, chat_id: &str) {
        self.command_existing(chat_id, ChatCommand::Interrupt);
    }

    /// Ends the chat's agent session, e.g. when the chat is archived. A queued
    /// chat leaves the queue. Its worktree, if any, is left alone.
    pub fn close_chat(&self, chat_id: &str) {
        let sender = lock(&self.inner.chats).remove(chat_id);
        if let Some(sender) = sender {
            lock(&self.inner.scheduler).dequeue(chat_id);
            let _ = sender.try_send(ChatCommand::Close);
        }
    }

    fn command(&self, target: ChatTarget, command: ChatCommand) {
        let mut chats = lock(&self.inner.chats);
        let sender = chats.entry(target.chat_id.clone()).or_insert_with(|| {
            let (tx, rx) = async_channel::unbounded();
            self.runtime.spawn(run_chat(self.inner.clone(), target, rx));
            tx
        });
        // Unbounded and owned by the map, so this only fails if the actor panicked.
        let _ = sender.try_send(command);
    }

    fn command_existing(&self, chat_id: &str, command: ChatCommand) {
        if let Some(sender) = lock(&self.inner.chats).get(chat_id) {
            let _ = sender.try_send(command);
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        for (_, sender) in lock(&self.inner.chats).drain() {
            let _ = sender.try_send(ChatCommand::Close);
        }
    }
}

/// A poisoned lock only means another thread panicked mid-call; the data
/// (a map, or SQLite's own transactional state) is still sound.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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

    /// Persists the event, applies its side effects, and forwards it to the UI.
    fn record(&self, chat_id: &str, event: AgentEvent) {
        let mut seq = None;
        {
            let mut store = lock(&self.store);
            // `MessageDone` carries the full text, so streaming deltas are not kept.
            if !matches!(event, AgentEvent::MessageDelta { .. }) {
                match store.append_event(chat_id, &event) {
                    Ok(n) => seq = Some(n),
                    Err(err) => eprintln!("could not save event for chat {chat_id}: {err}"),
                }
            }
            let side_effect = match &event {
                AgentEvent::Status { status } => store.set_chat_status(chat_id, *status),
                AgentEvent::SessionReady { native_session_id: Some(id) } => {
                    store.set_native_session_id(chat_id, Some(id))
                }
                _ => Ok(()),
            };
            if let Err(err) = side_effect {
                eprintln!("could not update chat {chat_id}: {err}");
            }
        }
        let _ = self.updates.try_send(CoreUpdate { chat_id: chat_id.to_string(), event, seq });
    }

    fn status(&self, chat_id: &str, status: ChatStatus) {
        self.record(chat_id, AgentEvent::Status { status });
    }

    fn fail(&self, chat_id: &str, message: String) {
        self.record(chat_id, AgentEvent::Error { message, fatal: true });
        self.status(chat_id, ChatStatus::Error);
    }

    async fn start_session(&self, target: &ChatTarget) -> Result<SessionHandle, String> {
        let adapter = self
            .adapters
            .get(&target.agent_id)
            .ok_or_else(|| format!("No agent named \"{}\" is set up.", target.agent_id))?;
        let resume_id = lock(&self.store).native_session_id(&target.chat_id).unwrap_or(None);
        let mut opts = StartOptions::new(target.cwd.clone());
        opts.resume_id = resume_id;
        opts.model = target.settings.model.clone();
        opts.reasoning_effort = target.settings.effort.clone();
        opts.mode = target.settings.mode;
        adapter.start(opts).await.map_err(|err| {
            if matches!(err, AdapterError::AuthRequired(_)) {
                // The same signal a mid-session sign-out gives, so account switching sees both.
                self.record(
                    &target.chat_id,
                    AgentEvent::AccountExhausted {
                        reason: ExhaustedReason::AuthExpired,
                        resets_at: None,
                    },
                );
            }
            err.to_string()
        })
    }
}

async fn next_event(session: &Option<SessionHandle>) -> Option<AgentEvent> {
    match session {
        Some(session) => session.events.recv().await.ok(),
        None => std::future::pending().await,
    }
}

/// One chat's state, owned by its actor task.
struct ChatActor {
    inner: Arc<Inner>,
    target: ChatTarget,
    session: Option<SessionHandle>,
    /// What the live session was started with or last switched to.
    session_target: Option<ChatTarget>,
    /// Messages already recorded but not yet handed to the agent, oldest first,
    /// each with the target it was sent with.
    pending: VecDeque<(String, ChatTarget)>,
    /// A turn is in flight (and holds a slot), from handing over a message until it ends.
    in_turn: bool,
    /// The ticket of the slot this chat is queued for.
    ticket: Option<u64>,
    /// The scheduler's way to hand this chat a slot.
    grants: Sender<u64>,
}

impl ChatActor {
    fn chat_id(&self) -> &str {
        &self.target.chat_id
    }

    fn release(&self) {
        lock(&self.inner.scheduler).release(self.chat_id());
    }

    async fn on_send(&mut self, text: String, target: ChatTarget) {
        self.inner.record(
            self.chat_id(),
            AgentEvent::UserMessage {
                message_id: uuid::Uuid::new_v4().to_string(),
                text: text.clone(),
            },
        );
        self.pending.push_back((text, target));
        self.pump().await;
    }

    /// Starts the next pending message if nothing else is in the way.
    async fn pump(&mut self) {
        while !self.in_turn && self.ticket.is_none() && !self.pending.is_empty() {
            let request = lock(&self.inner.scheduler).request(&self.target.chat_id, &self.grants);
            match request {
                Request::Granted => self.start_turn().await,
                Request::Queued(ticket) => {
                    self.ticket = Some(ticket);
                    self.inner.status(self.chat_id(), ChatStatus::Queued);
                }
            }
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
        let Some((text, target)) = self.pending.pop_front() else {
            self.release();
            return;
        };
        self.switch_to(&target).await;
        if self.session.is_none() {
            self.inner.status(self.chat_id(), ChatStatus::Running);
            match self.inner.start_session(&self.target).await {
                Ok(handle) => {
                    self.session = Some(handle);
                    self.session_target = Some(self.target.clone());
                }
                Err(message) => return self.turn_failed(message),
            }
        }
        let sent = match &self.session {
            Some(handle) => {
                handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.is_ok()
            }
            None => false,
        };
        if sent {
            self.in_turn = true;
        } else {
            self.session = None;
            self.turn_failed("The agent stopped before it could take the message.".into());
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
            let _ = lock(&self.inner.store).set_native_session_id(&target.chat_id, None);
        }
        let (Some(handle), Some(current)) = (&self.session, &self.session_target) else {
            return;
        };
        if agent_changed
            || current.cwd != target.cwd
            || current.settings.effort != target.settings.effort
        {
            let _ = handle.commands.send(SessionCommand::Dispose).await;
            self.session = None;
            self.session_target = None;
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
        self.in_turn = false;
        self.pending.clear();
        self.release();
        self.inner.fail(self.chat_id(), message);
    }

    async fn on_interrupt(&mut self) {
        self.pending.clear();
        if self.ticket.take().is_some() {
            lock(&self.inner.scheduler).forget(&self.target.chat_id);
            self.inner.status(self.chat_id(), ChatStatus::Idle);
        } else if self.in_turn
            && let Some(handle) = &self.session
        {
            let _ = handle.commands.send(SessionCommand::Interrupt).await;
        }
    }

    async fn on_event(&mut self, event: Option<AgentEvent>) {
        match event {
            Some(AgentEvent::Status { status })
                if self.in_turn
                    && matches!(
                        status,
                        ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error
                    ) =>
            {
                self.in_turn = false;
                if status == ChatStatus::Error {
                    self.pending.clear();
                }
                // Before recording, so whoever sees the turn end also sees the slot free.
                self.release();
                self.inner.status(self.chat_id(), status);
                self.pump().await;
            }
            Some(event) => self.inner.record(self.chat_id(), event),
            None => {
                // The adapter closed the stream: the CLI process is gone.
                self.session = None;
                self.session_target = None;
                if self.in_turn {
                    self.turn_failed("The agent stopped unexpectedly.".into());
                }
                // A clean exit between turns: the next message starts a new process.
                self.pump().await;
            }
        }
    }

    async fn shutdown(self) {
        if let Some(handle) = &self.session {
            let _ = handle.commands.send(SessionCommand::Dispose).await;
        }
        lock(&self.inner.scheduler).forget(&self.target.chat_id);
    }
}

async fn run_chat(inner: Arc<Inner>, target: ChatTarget, commands: Receiver<ChatCommand>) {
    let (grants, grants_rx) = async_channel::unbounded();
    let mut actor = ChatActor {
        inner,
        target,
        session: None,
        session_target: None,
        pending: VecDeque::new(),
        in_turn: false,
        ticket: None,
        grants,
    };

    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Err(_) | Ok(ChatCommand::Close) => break,
                Ok(ChatCommand::Send(text, target)) => actor.on_send(text, target).await,
                Ok(ChatCommand::Approve { approval_id, decision }) => {
                    if let Some(handle) = &actor.session {
                        let _ = handle.commands.send(SessionCommand::Approve { approval_id, decision }).await;
                    }
                }
                Ok(ChatCommand::Interrupt) => actor.on_interrupt().await,
            },
            // The actor holds a sender, so this channel never closes while it runs.
            Ok(ticket) = grants_rx.recv() => actor.on_grant(ticket).await,
            event = next_event(&actor.session) => actor.on_event(event).await,
        }
    }

    actor.shutdown().await;
}

#[cfg(test)]
mod tests;
