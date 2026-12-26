//! Message actions that change a chat's past: rewinding its conversation
//! and/or its code to before a message (Restore, Edit, Retry) and forking a
//! chat from a message.
//!
//! The conversation part uses the agent's own rewind when it has one
//! (Claude Code's `rewind_conversation`, by the message id Bhippi sends as
//! its `uuid`). Otherwise, or when that fails, the chat forgets its native
//! session: the next message starts a fresh one that gets the conversation
//! still visible as a summary. Either way a `ConversationRewound` marker is
//! recorded; stored events are never deleted.
//!
//! The code part restores Bhippi's own checkpoint ([`crate::checkpoints`]),
//! which saves the current files first so the restore can be undone.

use std::path::PathBuf;
use std::time::Duration;

use bhippi_protocol::{AgentEvent, Chat, ChatStatus, SessionCommand, visible_events};

use crate::checkpoints::{Checkpoints, RestoreOutcome};
use crate::{ChatActor, ChatCommand, ChatHub, ChatTarget, Core, Route, StartError, accounts, lock};

/// How long the agent gets to answer a rewind before the core falls back.
const NATIVE_REWIND_TIMEOUT: Duration = Duration::from_secs(30);

/// Settings key of a forked chat's first start: `<native session id>\n<message id to rewind to>`.
pub(crate) const FORK_KEY: &str = "fork-source:";

/// What to take back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewindScope {
    Conversation,
    Code,
    Both,
}

impl RewindScope {
    pub fn conversation(self) -> bool {
        matches!(self, Self::Conversation | Self::Both)
    }

    pub fn code(self) -> bool {
        matches!(self, Self::Code | Self::Both)
    }
}

/// What a rewind did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RewindOutcome {
    /// The conversation now ends before the message.
    pub conversation: bool,
    /// The agent rewound itself (else a fresh session will carry a summary).
    pub native: bool,
    /// The files restored, and how to undo it.
    pub code: Option<RestoreOutcome>,
    /// The message's text and files, for the composer (Claude puts the
    /// prompt back so it can be sent again or edited).
    pub prefill: Option<(String, Vec<PathBuf>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForkError {
    #[error("the chat is gone")]
    NoChat,
    #[error("that message is not in the chat")]
    NoMessage,
    #[error("{0}")]
    Store(String),
}

impl Core {
    /// Where code checkpoints are kept (`None`: none are taken). The app
    /// sets this to a folder in its data folder.
    pub fn set_checkpoints_root(&self, root: Option<PathBuf>) {
        *lock(&self.inner.checkpoints) = root.map(Checkpoints::new);
    }

    /// The checkpoints, for previews and undo (blocking calls: run them off
    /// the UI thread).
    pub fn checkpoints(&self) -> Option<Checkpoints> {
        lock(&self.inner.checkpoints).clone()
    }

    /// Takes the chat back to just before `message_id`: its conversation,
    /// its files (Bhippi's checkpoint), or both. Refused while a turn runs.
    /// With `resend`, that text and those files are then sent as a new
    /// message (Edit, Retry).
    pub fn rewind(
        &self,
        target: ChatTarget,
        message_id: String,
        scope: RewindScope,
        resend: Option<(String, Vec<PathBuf>)>,
    ) -> async_channel::Receiver<Result<RewindOutcome, String>> {
        let (reply, rx) = async_channel::bounded(1);
        let command =
            ChatCommand::Rewind { message_id, scope, resend, target: target.clone(), reply };
        self.command(target, command);
        rx
    }

    /// A new chat in the same project, with the same agent and settings,
    /// holding the conversation up to and including `message_id`'s turn. Its
    /// agent continues from a copy of this chat's session when it can
    /// (Claude: `--fork-session`), else from a summary. A long chat takes a
    /// while to copy: from the UI use [`ChatHub::fork_chat`] off its thread.
    pub fn fork_chat(&self, chat_id: &str, message_id: &str) -> Result<Chat, ForkError> {
        self.hub().fork_chat(chat_id, message_id)
    }
}

impl ChatHub {
    /// [`Core::fork_chat`], for a background thread.
    pub fn fork_chat(&self, chat_id: &str, message_id: &str) -> Result<Chat, ForkError> {
        let adapter_forks = |agent: &str| {
            self.inner.adapters.get(agent).is_some_and(|a| {
                let caps = a.capabilities();
                caps.fork && caps.rewind
            })
        };
        let store_err = |e: bhippi_store::StoreError| ForkError::Store(e.to_string());
        // What the chat shows, without the running tools' old reports (they
        // can be gigabytes). The store is free again while the copy is made.
        let (chat, stored) = {
            let store = lock(&self.inner.store);
            let chat = store.chat(chat_id).map_err(store_err)?.ok_or(ForkError::NoChat)?;
            (chat, store.list_events_timed_from(chat_id, 0).map_err(store_err)?)
        };
        let events: Vec<AgentEvent> = stored.into_iter().map(|(event, _)| event).collect();
        let events = visible_events(events);
        let (copy, next) = fork_events(&events, message_id).ok_or(ForkError::NoMessage)?;
        let mut store = lock(&self.inner.store);
        let new = store.create_chat(&chat.project_id, &chat.agent_id).map_err(store_err)?;
        store
            .set_chat_settings(
                &new.id,
                &chat.agent_id,
                chat.model.as_deref(),
                chat.effort.as_deref(),
                chat.mode,
            )
            .map_err(store_err)?;
        store
            .rename_chat(&new.id, &format!("{} (fork)", chat.display_name()))
            .map_err(store_err)?;
        store.share_workspace(&new.id, chat_id).map_err(store_err)?;
        let account = store.chat_account_id(chat_id).ok().flatten();
        let _ = store.set_chat_account(&new.id, account.as_deref());
        store.append_events(&new.id, &copy).map_err(store_err)?;
        if adapter_forks(&chat.agent_id)
            && let Some(native) = store.native_session_id(chat_id).ok().flatten()
        {
            let value = format!("{native}\n{}", next.unwrap_or_default());
            store.set_setting(&format!("{FORK_KEY}{}", new.id), &value).map_err(store_err)?;
        }
        store.chat(&new.id).map_err(store_err)?.ok_or(ForkError::NoChat)
    }
}

/// The events a fork of `message_id`'s turn copies (everything up to the
/// next message that starts a turn; not the session's own id) and that next
/// message's id, if any.
pub fn fork_events(
    events: &[AgentEvent],
    message_id: &str,
) -> Option<(Vec<AgentEvent>, Option<String>)> {
    let mut busy = false;
    let mut found = false;
    let mut copy = Vec::new();
    for event in events {
        match event {
            AgentEvent::UserMessage { message_id: id, .. } if !busy && found => {
                return Some((copy, Some(id.clone())));
            }
            AgentEvent::UserMessage { message_id: id, .. } if id == message_id => found = true,
            AgentEvent::Status { status } => {
                busy = matches!(
                    status,
                    ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting
                );
            }
            _ => {}
        }
        if !matches!(event, AgentEvent::SessionReady { .. }) {
            copy.push(event.clone());
        }
    }
    found.then_some((copy, None))
}

/// The text and files of a recorded user message.
fn message_input(events: &[AgentEvent], message_id: &str) -> Option<(String, Vec<PathBuf>)> {
    events.iter().rev().find_map(|e| match e {
        AgentEvent::UserMessage { message_id: id, text, files } if id == message_id => {
            Some((text.clone(), files.iter().map(PathBuf::from).collect()))
        }
        _ => None,
    })
}

impl crate::Inner {
    /// A forked chat's pending first start: (native session to copy, message
    /// to rewind the copy to).
    pub(crate) fn fork_source(&self, chat_id: &str) -> Option<(String, Option<String>)> {
        let value =
            lock(&self.store).get_setting(&format!("{FORK_KEY}{chat_id}")).ok().flatten()?;
        let (native, next) = value.split_once('\n').unwrap_or((value.as_str(), ""));
        let next = (!next.is_empty()).then(|| next.to_string());
        Some((native.to_string(), next))
    }

    pub(crate) fn forget_fork_source(&self, chat_id: &str) {
        let _ = lock(&self.store).delete_setting(&format!("{FORK_KEY}{chat_id}"));
    }
}

impl ChatActor {
    pub(crate) async fn on_rewind(
        &mut self,
        message_id: String,
        scope: RewindScope,
        resend: Option<(String, Vec<PathBuf>)>,
        target: ChatTarget,
        reply: async_channel::Sender<Result<RewindOutcome, String>>,
    ) {
        if self.in_turn || self.ticket.is_some() || self.waiting_until.is_some() {
            let _ = reply.try_send(Err("Stop the turn first.".to_string()));
            return;
        }
        self.switch_to(&target).await;
        let mut outcome = RewindOutcome::default();
        if scope.code() {
            let Some(checkpoints) = self.inner.checkpoints() else {
                let _ = reply.try_send(Err("Code checkpoints are off.".to_string()));
                return;
            };
            let (cwd, chat, message) =
                (self.target.cwd.clone(), self.chat_id().to_string(), message_id.clone());
            let restored =
                tokio::task::spawn_blocking(move || checkpoints.restore(&cwd, &chat, &message))
                    .await;
            match restored {
                Ok(Ok(restored)) => {
                    if !restored.failed.is_empty() {
                        // The rest is back and can be undone; say what is not.
                        let message = format!(
                            "The code was restored except {}: {}. Close what uses them and \
                             restore again.",
                            match restored.failed.len() {
                                1 => "1 file".to_owned(),
                                n => format!("{n} files"),
                            },
                            crate::checkpoints::shown_failures(&restored.failed)
                        );
                        let event = AgentEvent::Error { message, fatal: false };
                        self.inner.record(self.chat_id(), event);
                    }
                    outcome.code = Some(restored);
                }
                Ok(Err(err)) => {
                    let _ = reply.try_send(Err(format!("Could not restore the code: {err}")));
                    return;
                }
                Err(err) => {
                    let _ = reply.try_send(Err(format!("Could not restore the code: {err}")));
                    return;
                }
            }
        }
        if scope.conversation() {
            // Without the running tools' old reports: reading gigabytes of
            // them held the store, and the window waited for it.
            let stored = lock(&self.inner.store)
                .list_events_timed_from(self.chat_id(), 0)
                .unwrap_or_default();
            let events = stored.into_iter().map(|(event, _)| event);
            outcome.prefill = message_input(&visible_events(events), &message_id);
            outcome.native = self.rewind_conversation(&message_id).await;
            outcome.conversation = true;
        }
        let _ = reply.try_send(Ok(outcome));
        if let Some((text, files)) = resend {
            let target = self.target.clone();
            self.on_send(text, files, target, false).await;
        }
    }

    /// Takes the conversation back to before `message_id`; true when the
    /// agent did it itself.
    async fn rewind_conversation(&mut self, message_id: &str) -> bool {
        let can =
            self.inner.adapters.get(&self.target.agent_id).is_some_and(|a| a.capabilities().rewind);
        let has_native =
            lock(&self.inner.store).native_session_id(self.chat_id()).ok().flatten().is_some();
        let native = can
            && has_native
            && self.ensure_session().await
            && self.native_rewind(message_id).await.is_ok();
        if !native {
            // The next message starts a fresh session with what is still visible.
            self.end_session().await;
            let _ = lock(&self.inner.store).set_native_session_id(self.chat_id(), None);
        }
        self.inner.record(
            self.chat_id(),
            AgentEvent::ConversationRewound { message_id: message_id.to_string(), error: None },
        );
        native
    }

    /// Starts the chat's session (resuming it) without a turn, when none runs.
    async fn ensure_session(&mut self) -> bool {
        if self.session.is_some() {
            return true;
        }
        let account = match self.inner.route(self.chat_id(), &self.target.agent_id, &[]) {
            Route::Unmanaged => None,
            Route::Use(account) => Some(*account),
            Route::NoneAvailable(_) => return false,
        };
        if !self.inner.can_resume_on(self.chat_id(), account.as_ref()) {
            return false;
        }
        let env = match &account {
            None => Vec::new(),
            Some(account) => match accounts::account_env_with(account, &*self.inner.secrets) {
                Ok(env) => env,
                Err(_) => return false,
            },
        };
        match self.inner.start_session(&self.target, env).await {
            Ok((handle, guidance)) => {
                self.session_guidance = guidance;
                self.session = Some(handle);
                self.session_target = Some(self.target.clone());
                self.account = account;
                true
            }
            Err(StartError { message, .. }) => {
                log_line!("could not start the session to rewind it: {message}");
                false
            }
        }
    }

    /// Asks the live session to rewind and waits for its answer, recording
    /// whatever else it says meanwhile.
    pub(crate) async fn native_rewind(&mut self, message_id: &str) -> Result<(), String> {
        let Some(handle) = self.session.clone() else { return Err("no session".into()) };
        let command = SessionCommand::RewindConversation { message_id: message_id.to_string() };
        if handle.commands.send(command).await.is_err() {
            return Err("the session ended".into());
        }
        let deadline = tokio::time::Instant::now() + NATIVE_REWIND_TIMEOUT;
        loop {
            match tokio::time::timeout_at(deadline, handle.events.recv()).await {
                Ok(Ok(AgentEvent::ConversationRewound { message_id: id, error }))
                    if id == message_id =>
                {
                    return error.map_or(Ok(()), Err);
                }
                Ok(Ok(other)) => {
                    self.inner.record(self.chat_id(), other);
                }
                Ok(Err(_)) => {
                    self.session = None;
                    self.session_target = None;
                    return Err("the session ended".into());
                }
                Err(_) => return Err("the agent did not answer".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str) -> AgentEvent {
        AgentEvent::UserMessage {
            message_id: id.into(),
            text: format!("text {id}"),
            files: Vec::new(),
        }
    }

    fn status(status: ChatStatus) -> AgentEvent {
        AgentEvent::Status { status }
    }

    fn reply(text: &str) -> AgentEvent {
        AgentEvent::MessageDone { message_id: format!("a-{text}"), text: text.into() }
    }

    fn log() -> Vec<AgentEvent> {
        vec![
            AgentEvent::SessionReady { native_session_id: Some("s".into()) },
            user("u1"),
            status(ChatStatus::Running),
            reply("one"),
            // Sent mid-turn: part of u1's turn.
            user("mid"),
            reply("more"),
            status(ChatStatus::Idle),
            user("u2"),
            status(ChatStatus::Running),
            reply("two"),
            status(ChatStatus::Idle),
        ]
    }

    #[test]
    fn a_fork_copies_the_turn_and_names_the_next_message() {
        let (copy, next) = fork_events(&log(), "u1").unwrap();
        assert_eq!(next.as_deref(), Some("u2"));
        assert_eq!(copy.first(), Some(&user("u1")));
        assert!(copy.contains(&user("mid")));
        assert!(!copy.contains(&user("u2")));
        assert!(!copy.iter().any(|e| matches!(e, AgentEvent::SessionReady { .. })));
        assert_eq!(copy.last(), Some(&status(ChatStatus::Idle)));
    }

    #[test]
    fn a_fork_of_the_last_turn_copies_everything() {
        let (copy, next) = fork_events(&log(), "u2").unwrap();
        assert_eq!(next, None);
        assert_eq!(copy.len(), log().len() - 1);
        assert!(fork_events(&log(), "nope").is_none());
    }

    #[test]
    fn the_message_input_is_found_for_the_composer() {
        assert_eq!(message_input(&log(), "u2"), Some(("text u2".into(), Vec::new())));
        assert_eq!(message_input(&log(), "x"), None);
    }

    #[test]
    fn scopes() {
        assert!(RewindScope::Both.code() && RewindScope::Both.conversation());
        assert!(!RewindScope::Code.conversation());
        assert!(!RewindScope::Conversation.code());
    }
}
