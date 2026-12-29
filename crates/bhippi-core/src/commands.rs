//! What slash commands do to a chat: `/clear`, `/compact` and `/add-dir`
//! ([`ChatAction`]), `/export`, and the agent's own command list.
//!
//! - **Clear** ends the agent's session and forgets its native id; a
//!   `ConversationCleared` marker is recorded. The next message starts a
//!   fresh session that hears nothing of what came before the marker
//!   ([`bhippi_protocol::since_last_clear`]) and the chat shows only what
//!   comes after it. An agent's clear only hides the rest.
//! - **Erase** is the user's own `/clear`: a clear that also deletes, for
//!   good, all that was said before it, the agent's session files, the
//!   pasted images and the working notes. What was used stays counted.
//! - **Compact** is sent to the agent as `/compact …` when the agent has
//!   that command (Claude Code) and a session to compact. Otherwise the chat
//!   forgets its native session and records `Compacted`: the next message
//!   starts a fresh session with a summary of the conversation (the same
//!   path a provider switch takes). So it does when the agent's model could
//!   not write a summary (small local models).
//! - **Add dir** keeps the folder with the chat (passed as `--add-dir` to
//!   Claude, which restarts its session to take it) and names it in the
//!   next message for every agent.
//!
//! An action asked for while a turn runs waits for the turn to end (the
//! Orchestrator may clear its own conversation from inside its turn).

use std::path::{Path, PathBuf};

use bhippi_protocol::{
    AgentCommand, AgentEvent, ChatAction, CompactState, HarnessNotice, agent_commands_key,
    visible_events,
};

use crate::{ChatActor, ChatCommand, ChatTarget, Core, lock, read_long};

/// Settings key of a chat's added folders (one per line).
const DIRS_KEY: &str = "chat-dirs:";

/// Says where the chats' files are now (accounts come and go).
pub type FilePlaces = Box<dyn Fn() -> crate::delete_chat::ChatFilePlaces + Send + Sync>;

impl Core {
    /// Tells the core where agents keep their session files and where pasted
    /// images are, so the user's `/clear` deletes them too. Once, at start.
    pub fn set_file_places(&self, places: FilePlaces) {
        let _ = self.inner.file_places.set(places);
    }

    /// The agent's commands and skills as its last session reported them;
    /// before any session did, Claude Code's known stream-json commands.
    pub fn agent_commands(&self, agent_id: &str) -> Vec<AgentCommand> {
        self.inner.agent_commands(agent_id)
    }

    /// Runs `/clear`, `/compact` or `/add-dir` on the chat (after its
    /// running turn, if one runs).
    pub fn chat_action(&self, target: ChatTarget, action: ChatAction) {
        self.command(target.clone(), ChatCommand::Action(action, target));
    }

    /// The folders added to the chat with `/add-dir`.
    pub fn chat_dirs(&self, chat_id: &str) -> Vec<PathBuf> {
        self.inner.chat_dirs(chat_id)
    }

    /// Writes the chat's conversation as Markdown to `path` (default: the
    /// "Bhippi exports" folder in Documents) and returns where.
    pub fn export_chat(&self, chat_id: &str, path: Option<PathBuf>) -> Result<PathBuf, String> {
        export_chat(&self.inner.store, chat_id, path)
    }
}

/// See [`Core::export_chat`].
pub(crate) fn export_chat(
    store: &std::sync::Mutex<bhippi_store::Store>,
    chat_id: &str,
    path: Option<PathBuf>,
) -> Result<PathBuf, String> {
    let chat = lock(store).chat(chat_id).map_err(|e| e.to_string())?.ok_or("the chat is gone")?;
    let events = read_long(store, |s| s.conversation_events(chat_id)).map_err(|e| e.to_string())?;
    let (title, events) = (chat.display_name().to_string(), visible_events(events));
    let path = path.unwrap_or_else(|| default_export_path(&title));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    std::fs::write(&path, transcript_markdown(&title, &events))
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    Ok(path)
}

/// `Documents\Bhippi exports\<chat> <date time>.md`.
pub fn default_export_path(title: &str) -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map_or_else(std::env::temp_dir, PathBuf::from);
    home.join("Documents").join("Bhippi exports").join(export_file_name(title))
}

/// A file name for an export of `title`: safe characters and the time.
pub fn export_file_name(title: &str) -> String {
    let safe: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '-' })
        .collect();
    let safe = safe.trim();
    let safe = if safe.is_empty() { "chat" } else { safe };
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M");
    format!("{safe} {stamp}.md")
}

/// The conversation as Markdown: each message under a heading, tools as
/// one line each, markers (cleared, compacted, interrupted) in italics.
pub fn transcript_markdown(title: &str, events: &[AgentEvent]) -> String {
    let mut out = format!("# {title}\n");
    let mut tools: Vec<String> = Vec::new();
    let flush = |out: &mut String, tools: &mut Vec<String>| {
        if !tools.is_empty() {
            out.push('\n');
            for tool in tools.drain(..) {
                out.push_str(&format!("- {tool}\n"));
            }
        }
    };
    for event in events {
        match event {
            AgentEvent::UserMessage { text, files, .. } => {
                flush(&mut out, &mut tools);
                out.push_str(&format!("\n## You\n\n{}\n", text.trim()));
                for file in files {
                    out.push_str(&format!("\n- Attached: `{file}`"));
                }
                if !files.is_empty() {
                    out.push('\n');
                }
            }
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => {
                flush(&mut out, &mut tools);
                out.push_str(&format!("\n## Agent\n\n{}\n", text.trim()));
            }
            AgentEvent::ToolStart { title, .. } => tools.push(title.clone()),
            AgentEvent::ConversationCleared { .. } => {
                flush(&mut out, &mut tools);
                out.push_str("\n---\n\n*Conversation cleared: the agent started fresh here.*\n");
            }
            AgentEvent::Compacted { .. } => {
                flush(&mut out, &mut tools);
                out.push_str("\n*Conversation compacted.*\n");
            }
            AgentEvent::TurnInterrupted => {
                flush(&mut out, &mut tools);
                out.push_str("\n*Interrupted.*\n");
            }
            AgentEvent::Error { message, .. } => {
                flush(&mut out, &mut tools);
                out.push_str(&format!("\n> Error: {}\n", message.trim()));
            }
            _ => {}
        }
    }
    flush(&mut out, &mut tools);
    out
}

impl crate::Inner {
    pub(crate) fn agent_commands(&self, agent_id: &str) -> Vec<AgentCommand> {
        let saved = lock(&self.store)
            .get_setting(&agent_commands_key(agent_id))
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<Vec<AgentCommand>>(&json).ok());
        match saved {
            Some(commands) => commands,
            None if agent_id == "claude" => bhippi_protocol::claude_fallback_commands(),
            None => Vec::new(),
        }
    }

    /// Keeps the agent's latest command list and passes it to the UI (not
    /// into the chat's log).
    pub(crate) fn keep_commands(&self, chat_id: &str, agent_id: &str, commands: Vec<AgentCommand>) {
        if let Ok(json) = serde_json::to_string(&commands)
            && let Err(err) = lock(&self.store).set_setting(&agent_commands_key(agent_id), &json)
        {
            log_line!("could not save {agent_id}'s commands: {err}");
        }
        let event = AgentEvent::CommandsAvailable { commands };
        let _ = self.updates.try_send(crate::CoreUpdate {
            chat_id: chat_id.to_string(),
            event,
            seq: None,
        });
    }

    pub(crate) fn chat_dirs(&self, chat_id: &str) -> Vec<PathBuf> {
        lock(&self.store)
            .get_setting(&format!("{DIRS_KEY}{chat_id}"))
            .ok()
            .flatten()
            .map(|v| v.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect())
            .unwrap_or_default()
    }

    /// Adds `dir` to the chat's folders; false when it was already there.
    fn add_chat_dir(&self, chat_id: &str, dir: &Path) -> bool {
        let mut dirs = self.chat_dirs(chat_id);
        if dirs.iter().any(|d| d == dir) {
            return false;
        }
        dirs.push(dir.to_path_buf());
        let value: Vec<String> = dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect();
        let _ = lock(&self.store).set_setting(&format!("{DIRS_KEY}{chat_id}"), &value.join("\n"));
        true
    }
}

impl ChatActor {
    pub(crate) fn busy(&self) -> bool {
        self.in_turn || self.ticket.is_some() || self.waiting_until.is_some()
    }

    pub(crate) async fn on_action(&mut self, action: ChatAction, target: ChatTarget) {
        if self.busy() {
            if matches!(action, ChatAction::Compact { .. }) {
                // Once is enough, with what was asked for last. Said in the
                // chat: a local model's turn can take an hour.
                self.deferred.retain(|a| !matches!(a, ChatAction::Compact { .. }));
                let notice = HarnessNotice::Compact { state: CompactState::Waits };
                self.inner.record(self.chat_id(), AgentEvent::Harness { notice });
            }
            self.deferred.push(action);
            return;
        }
        self.switch_to(&target).await;
        self.apply_action(action).await;
    }

    /// A turn nearly filled its model's context ([`bhippi_protocol::compact_at`]):
    /// compact it when the turn ends. Once per crossing, so an agent that
    /// cannot get below the size is not asked again and again. Claude Code and
    /// Codex compact by themselves in the middle of a turn; this is for every other agent.
    pub(crate) fn watch_context(&mut self, event: &AgentEvent) {
        let AgentEvent::Usage { context_used: Some(used), context_limit, .. } = event else {
            return;
        };
        let target = self.session_target.as_ref().unwrap_or(&self.target);
        // Theirs is enough: a `/compact` of ours on top came after nearly
        // every turn of a long chat.
        if matches!(target.agent_id.as_str(), "claude" | "codex") {
            return;
        }
        let model = target.settings.model.as_deref();
        let over = *used >= bhippi_protocol::compact_at(&target.agent_id, model, *context_limit);
        let asked = self.deferred.iter().any(|a| matches!(a, ChatAction::Compact { .. }));
        if over && !self.over_context && !asked {
            self.deferred.push(ChatAction::Compact { instructions: None });
        }
        self.over_context = over;
    }

    /// The agent tried to compact and got no summary from its model: the
    /// conversation goes on in a new session, with a record of it, once the
    /// turn is over.
    pub(crate) fn watch_compaction(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::Compacted { .. } => self.no_summary = false,
            AgentEvent::Harness {
                notice: HarnessNotice::Compact { state: CompactState::NoSummary },
            } => self.no_summary = true,
            _ => {}
        }
    }

    /// Runs the actions that waited for the turn to end.
    pub(crate) async fn run_deferred(&mut self) {
        if std::mem::take(&mut self.no_summary) {
            self.deferred.retain(|a| !matches!(a, ChatAction::Compact { .. }));
            self.summary_hand_over().await;
        }
        for action in std::mem::take(&mut self.deferred) {
            self.apply_action(action).await;
        }
    }

    async fn apply_action(&mut self, action: ChatAction) {
        match action {
            ChatAction::Clear => {
                self.forget_session().await;
                self.dir_note = self.inner.chat_dirs(self.chat_id());
                self.inner
                    .record(self.chat_id(), AgentEvent::ConversationCleared { erased: false });
            }
            ChatAction::Erase => self.erase().await,
            ChatAction::Compact { instructions } => {
                let has_native = lock(&self.inner.store)
                    .native_session_id(self.chat_id())
                    .ok()
                    .flatten()
                    .is_some();
                let agent_compacts = self
                    .inner
                    .agent_commands(&self.target.agent_id)
                    .iter()
                    .any(|c| c.answers_to("compact"));
                if has_native && agent_compacts {
                    let text = match instructions.as_deref().map(str::trim) {
                        Some(more) if !more.is_empty() => format!("/compact {more}"),
                        _ => "/compact".to_string(),
                    };
                    let target = self.target.clone();
                    self.on_send(text, Vec::new(), target, true).await;
                } else {
                    self.summary_hand_over().await;
                }
            }
            ChatAction::AddDir { path } => {
                let dir = PathBuf::from(path.trim());
                if !dir.is_dir() {
                    self.inner.record(
                        self.chat_id(),
                        AgentEvent::Error {
                            message: format!("/add-dir: {} is not a folder.", dir.display()),
                            fatal: false,
                        },
                    );
                    return;
                }
                if self.inner.add_chat_dir(self.chat_id(), &dir) {
                    self.dir_note.push(dir);
                    // Claude takes the folder at launch (`--add-dir`): the
                    // next message resumes the session with it.
                    self.end_session().await;
                }
            }
        }
    }

    /// The next session starts fresh with a summary of what is visible.
    async fn summary_hand_over(&mut self) {
        self.forget_session().await;
        self.dir_note = self.inner.chat_dirs(self.chat_id());
        let event = AgentEvent::Compacted { trigger: Some("summary".into()) };
        self.inner.record(self.chat_id(), event);
    }

    async fn erase(&mut self) {
        /// A long chat has hundreds of thousands of events: a bit at a time,
        /// so the window never waits for the store.
        const AT_ONCE: usize = 2_000;
        self.forget_session().await;
        self.dir_note = self.inner.chat_dirs(self.chat_id());
        let (inner, id) = (self.inner.clone(), self.chat_id().to_string());
        // Written after the /clear, while it waited for the turn to end: it
        // belongs to the new conversation.
        let waiting: Vec<String> =
            self.pending.iter().filter_map(|m| m.message_id.clone()).collect();
        let work = tokio::task::spawn_blocking(move || {
            // Its turns count in the usage page, seen there yet or not.
            if let Err(err) = lock(&inner.store).refresh_turn_metrics() {
                log_line!("could not count the turns of {id}: {err}");
            }
            let mut newer =
                lock(&inner.store).events_of_type(&id, "user-message").unwrap_or_default();
            newer.retain(|e| {
                matches!(e, AgentEvent::UserMessage { message_id, .. } if waiting.contains(message_id))
            });
            let needed: Vec<PathBuf> = newer
                .iter()
                .flat_map(|e| match e {
                    AgentEvent::UserMessage { files, .. } => files.as_slice(),
                    _ => &[],
                })
                .map(PathBuf::from)
                .collect();
            let places = inner.file_places.get().map(|places| places());
            let mut files = places
                .as_ref()
                .map(|places| crate::delete_chat::conversation_files(&inner.store, places, &id))
                .unwrap_or_default();
            files.retain(|file| !needed.contains(file));
            let sessions = places
                .as_ref()
                .and_then(|_| crate::delete_chat::own_sessions(&inner.store, &id).ok())
                .unwrap_or_default();
            crate::notes::start_over(&lock(&inner.store), &id);
            let erase = |before: i64| loop {
                let gone = lock(&inner.store).erase_events(&id, before, AT_ONCE);
                match gone {
                    Ok(0) => break,
                    Ok(_) => std::thread::yield_now(),
                    Err(err) => {
                        log_line!("could not erase the conversation of {id}: {err}");
                        break;
                    }
                }
            };
            // Gone before anyone hears of it. The last event goes after the
            // marker: the numbers of a chat's events never start over.
            let last = lock(&inner.store).last_event_seq(&id).unwrap_or(0);
            erase(last);
            if let Some(marker) =
                inner.record(&id, AgentEvent::ConversationCleared { erased: true })
            {
                erase(marker);
            }
            let newer: Vec<(String, Option<i64>)> = newer
                .into_iter()
                .filter_map(|event| match &event {
                    AgentEvent::UserMessage { message_id, .. } => {
                        let message_id = message_id.clone();
                        Some((message_id, inner.record(&id, event)))
                    }
                    _ => None,
                })
                .collect();
            for file in files {
                let gone = if file.is_dir() {
                    std::fs::remove_dir_all(&file)
                } else {
                    std::fs::remove_file(&file)
                };
                if let Err(err) = gone {
                    log_line!("could not delete {}: {err}", file.display());
                }
            }
            // Takes seconds, and nobody has to wait for it.
            if let Some(places) = places {
                std::thread::spawn(move || places.forget_sessions(&sessions));
            }
            newer
        });
        match work.await {
            Ok(newer) => {
                for message in &mut self.pending {
                    let id = message.message_id.as_ref();
                    if let Some((_, seq)) = newer.iter().find(|(m, _)| Some(m) == id) {
                        message.seq = *seq;
                    }
                }
            }
            Err(err) => log_line!("could not clear a chat: {err}"),
        }
    }

    async fn forget_session(&mut self) {
        self.end_session().await;
        let _ = lock(&self.inner.store).set_native_session_id(self.chat_id(), None);
        // A fork that has not begun yet would start with its original's words.
        self.inner.forget_fork_source(self.chat_id());
    }
}

/// The next message's note about folders added with `/add-dir` (taken, so
/// it is said once).
pub(crate) fn dir_note(dirs: &mut Vec<PathBuf>) -> Option<String> {
    if dirs.is_empty() {
        return None;
    }
    let lines: Vec<String> =
        std::mem::take(dirs).iter().map(|d| format!("- {}", d.display())).collect();
    Some(format!(
        "[Bhippi] The user added these folders to this chat; you may read and edit files there \
         too:\n{}",
        lines.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transcript_exports_as_markdown() {
        let events = vec![
            AgentEvent::UserMessage {
                message_id: "u1".into(),
                text: "Fix the parser".into(),
                files: vec!["src/parse.rs".into()],
            },
            AgentEvent::ToolStart {
                tool_call_id: "t".into(),
                kind: bhippi_protocol::ToolKind::Edit,
                title: "Edit parse.rs".into(),
                input: None,
            },
            AgentEvent::MessageDone { message_id: "a1".into(), text: "Fixed it.".into() },
            AgentEvent::ConversationCleared { erased: false },
        ];
        let md = transcript_markdown("Mercury", &events);
        assert!(md.starts_with("# Mercury\n"));
        assert!(md.contains("## You\n\nFix the parser"));
        assert!(md.contains("Attached: `src/parse.rs`"));
        assert!(md.contains("- Edit parse.rs"));
        assert!(md.find("- Edit parse.rs").unwrap() < md.find("## Agent").unwrap());
        assert!(md.contains("Conversation cleared"));
    }

    #[test]
    fn export_names_are_safe() {
        let name = export_file_name("Fix: a/b?");
        assert!(name.starts_with("Fix- a-b-"));
        assert!(name.ends_with(".md"));
        assert!(export_file_name("::").starts_with("--"));
        assert!(export_file_name("").starts_with("chat "));
    }
}
