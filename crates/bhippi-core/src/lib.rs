//! Session runtime: starts agent sessions, persists their events, feeds the UI.
//!
//! Each chat gets one actor task on the core's Tokio runtime. The actor owns
//! the chat's adapter session, so everything that happens to a chat (user
//! messages, agent events, approvals) is handled in order. Every event is
//! written to the store before it is forwarded to the UI.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_channel::{Receiver, Sender};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, Install,
    SessionCommand, SessionHandle, StartOptions, UserInput,
};
use bhippi_store::Store;

/// The store is shared with the UI thread, which reads lists and history from it.
pub type SharedStore = Arc<Mutex<Store>>;

/// Something the UI should show. Delivered in the order it was persisted.
#[derive(Debug, Clone, PartialEq)]
pub struct CoreUpdate {
    pub chat_id: String,
    pub event: AgentEvent,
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
    /// The project folder the agent works in.
    pub cwd: PathBuf,
}

enum ChatCommand {
    Send(String),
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

    /// Sends the user's message to the chat's agent, starting the agent if needed.
    pub fn send_message(&self, target: ChatTarget, text: String) {
        self.command(target, ChatCommand::Send(text));
    }

    pub fn approve(&self, chat_id: &str, approval_id: String, decision: ApprovalDecision) {
        self.command_existing(chat_id, ChatCommand::Approve { approval_id, decision });
    }

    /// Stops the current turn. The chat stays usable.
    pub fn interrupt(&self, chat_id: &str) {
        self.command_existing(chat_id, ChatCommand::Interrupt);
    }

    /// Ends the chat's agent session, e.g. when the chat is archived.
    pub fn close_chat(&self, chat_id: &str) {
        let sender = lock(&self.inner.chats).remove(chat_id);
        if let Some(sender) = sender {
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
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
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
        {
            let mut store = lock(&self.store);
            // `MessageDone` carries the full text, so streaming deltas are not kept.
            if !matches!(event, AgentEvent::MessageDelta { .. })
                && let Err(err) = store.append_event(chat_id, &event)
            {
                eprintln!("could not save event for chat {chat_id}: {err}");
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
        let _ = self.updates.try_send(CoreUpdate { chat_id: chat_id.to_string(), event });
    }

    fn fail(&self, chat_id: &str, message: String) {
        self.record(chat_id, AgentEvent::Error { message, fatal: true });
        self.record(chat_id, AgentEvent::Status { status: ChatStatus::Error });
    }

    async fn start_session(&self, target: &ChatTarget) -> Result<SessionHandle, String> {
        let adapter = self
            .adapters
            .get(&target.agent_id)
            .ok_or_else(|| format!("No agent named \"{}\" is set up.", target.agent_id))?;
        let resume_id = lock(&self.store).native_session_id(&target.chat_id).unwrap_or(None);
        let mut opts = StartOptions::new(target.cwd.clone());
        opts.resume_id = resume_id;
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

async fn run_chat(inner: Arc<Inner>, target: ChatTarget, commands: Receiver<ChatCommand>) {
    let chat_id = target.chat_id.as_str();
    let mut session: Option<SessionHandle> = None;
    // Whether a turn is in flight, so a session that ends silently mid-turn is reported.
    let mut busy = false;

    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Err(_) | Ok(ChatCommand::Close) => break,
                Ok(ChatCommand::Send(text)) => {
                    inner.record(chat_id, AgentEvent::UserMessage {
                        message_id: uuid::Uuid::new_v4().to_string(),
                        text: text.clone(),
                    });
                    if session.is_none() {
                        inner.record(chat_id, AgentEvent::Status { status: ChatStatus::Running });
                        match inner.start_session(&target).await {
                            Ok(handle) => session = Some(handle),
                            Err(message) => {
                                inner.fail(chat_id, message);
                                continue;
                            }
                        }
                    }
                    let sent = match &session {
                        Some(handle) => {
                            handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.is_ok()
                        }
                        None => false,
                    };
                    if sent {
                        busy = true;
                    } else {
                        session = None;
                        inner.fail(chat_id, "The agent stopped before it could take the message.".into());
                    }
                }
                Ok(ChatCommand::Approve { approval_id, decision }) => {
                    if let Some(handle) = &session {
                        let _ = handle.commands.send(SessionCommand::Approve { approval_id, decision }).await;
                    }
                }
                Ok(ChatCommand::Interrupt) => {
                    if let Some(handle) = &session {
                        let _ = handle.commands.send(SessionCommand::Interrupt).await;
                    }
                }
            },
            event = next_event(&session) => match event {
                Some(event) => {
                    if let AgentEvent::Status { status } = &event {
                        busy = matches!(
                            status,
                            ChatStatus::Queued | ChatStatus::Running | ChatStatus::Waiting
                        );
                    }
                    inner.record(chat_id, event);
                }
                None => {
                    // The adapter closed the stream: the CLI process is gone.
                    session = None;
                    if busy {
                        busy = false;
                        inner.fail(chat_id, "The agent stopped unexpectedly.".into());
                    }
                }
            },
        }
    }

    if let Some(handle) = session {
        let _ = handle.commands.send(SessionCommand::Dispose).await;
    }
}

#[cfg(test)]
mod tests;
