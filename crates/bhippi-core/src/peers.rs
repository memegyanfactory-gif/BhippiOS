//! Chats aware of each other, cheaply. The core keeps, in memory, what each
//! running chat is doing: the folder it works in, the files it changed this
//! turn and its one-line activity. Nothing of it reaches an agent unless it
//! asks (the Bhippi MCP server's `peers` tool), and the only thing pushed is
//! a notice in both transcripts when two chats in the same folder edit the
//! same file in their current turns ("Venus is also editing src/app.rs").

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bhippi_protocol::{AgentEvent, ChatStatus};

/// The most files remembered per chat and turn.
const MAX_FILES: usize = 64;

/// What one chat is doing now.
#[derive(Debug, Default, Clone)]
struct Live {
    cwd: Option<PathBuf>,
    /// (comparison key, path as shown relative to `cwd`), in edit order.
    files: Vec<(String, String)>,
    /// A turn is running (files are this turn's); else they are the last turn's.
    working: bool,
    activity: Option<String>,
    /// The latest tool step, when the agent reports no activity line.
    last_step: Option<String>,
    /// (other chat, file key) pairs already told about, this turn.
    warned: HashSet<(String, String)>,
}

/// One chat's live state, for the `peers` tool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveView {
    /// Files changed in the current turn (or the last one, when idle),
    /// relative to the chat's folder.
    pub files: Vec<String>,
    /// What it is doing right now, one line.
    pub activity: Option<String>,
    pub working: bool,
}

/// Two chats in the same folder edited the same file in their current turns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlap {
    /// The chat whose edit was just seen, and the file as shown in its folder.
    pub chat_id: String,
    pub path: String,
    /// The other chat, and the file as shown in its folder.
    pub other_id: String,
    pub other_path: String,
}

/// The live state of every chat that ran since the app started.
#[derive(Debug, Default)]
pub struct LiveChats {
    chats: HashMap<String, Live>,
}

/// A path as compared: absolute, one kind of slash, no trailing slash,
/// lowercase on Windows.
fn key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.trim_end_matches('/');
    if cfg!(windows) { text.to_lowercase() } else { text.to_string() }
}

/// `path` relative to `cwd` when inside it, with forward slashes.
fn shown(path: &Path, cwd: Option<&Path>) -> String {
    let rel = cwd.and_then(|c| path.strip_prefix(c).ok()).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

fn one_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    if line.chars().count() > 90 {
        line.chars().take(89).collect::<String>() + "…"
    } else {
        line.to_string()
    }
}

impl LiveChats {
    /// The folder the chat's agent works in (known when a message is sent).
    pub fn set_cwd(&mut self, chat_id: &str, cwd: &Path) {
        self.chats.entry(chat_id.to_string()).or_default().cwd = Some(cwd.to_path_buf());
    }

    pub fn forget(&mut self, chat_id: &str) {
        self.chats.remove(chat_id);
    }

    /// Takes in one of the chat's events; returns the overlaps it revealed.
    pub fn observe(&mut self, chat_id: &str, event: &AgentEvent) -> Vec<Overlap> {
        match event {
            AgentEvent::Status { status } => {
                let live = self.chats.entry(chat_id.to_string()).or_default();
                let working = matches!(
                    status,
                    ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting
                );
                if working && !live.working {
                    live.files.clear();
                    live.warned.clear();
                    live.last_step = None;
                }
                if !working {
                    live.activity = None;
                    live.last_step = None;
                }
                live.working = working;
                Vec::new()
            }
            AgentEvent::Activity { text } => {
                let live = self.chats.entry(chat_id.to_string()).or_default();
                live.activity = text.as_deref().map(one_line).filter(|t| !t.is_empty());
                Vec::new()
            }
            AgentEvent::ToolStart { title, .. } => {
                let live = self.chats.entry(chat_id.to_string()).or_default();
                live.last_step = Some(one_line(title)).filter(|t| !t.is_empty());
                Vec::new()
            }
            AgentEvent::TaskEvent { event, .. } => self.observe(chat_id, event),
            AgentEvent::FileChanged { path, .. } => self.file_changed(chat_id, path),
            _ => Vec::new(),
        }
    }

    fn file_changed(&mut self, chat_id: &str, path: &str) -> Vec<Overlap> {
        let live = self.chats.entry(chat_id.to_string()).or_default();
        let raw = PathBuf::from(path);
        let abs = match (&live.cwd, raw.is_absolute()) {
            (Some(cwd), false) => cwd.join(&raw),
            _ => raw,
        };
        let file_key = key(&abs);
        let mine = shown(&abs, live.cwd.as_deref());
        if !live.files.iter().any(|(k, _)| *k == file_key) {
            if live.files.len() >= MAX_FILES {
                live.files.remove(0);
            }
            live.files.push((file_key.clone(), mine.clone()));
        }
        // An edit means a turn runs, whatever order the status came in.
        live.working = true;

        let mut found = Vec::new();
        for (other_id, other) in &self.chats {
            if other_id == chat_id || !other.working {
                continue;
            }
            let Some((_, theirs)) = other.files.iter().find(|(k, _)| *k == file_key) else {
                continue;
            };
            if other.warned.contains(&(chat_id.to_string(), file_key.clone())) {
                continue;
            }
            found.push(Overlap {
                chat_id: chat_id.to_string(),
                path: mine.clone(),
                other_id: other_id.clone(),
                other_path: theirs.clone(),
            });
        }
        for overlap in &found {
            if let Some(live) = self.chats.get_mut(chat_id) {
                live.warned.insert((overlap.other_id.clone(), file_key.clone()));
            }
            if let Some(other) = self.chats.get_mut(&overlap.other_id) {
                other.warned.insert((chat_id.to_string(), file_key.clone()));
            }
        }
        found
    }

    /// What the chat is doing, if it ran since the app started.
    pub fn view(&self, chat_id: &str) -> Option<LiveView> {
        let live = self.chats.get(chat_id)?;
        Some(LiveView {
            files: live.files.iter().map(|(_, shown)| shown.clone()).collect(),
            activity: live
                .activity
                .clone()
                .or_else(|| live.last_step.clone())
                .filter(|_| live.working),
            working: live.working,
        })
    }
}

/// What a project chat is told once, so it knows to look before stepping on
/// another chat's work.
pub const PEERS_GUIDANCE: &str = "Other chats may work in this project at the same time; call \
    the `peers` tool (Bhippi MCP server) before editing shared files or if a git conflict \
    appears. For any question about other chats or what Bhippi shows (how many, which are open, \
    what one is doing), call `chat_list`, `chat_status` or `app_state` first and answer from \
    that, not from memory; never say a chat does not exist without checking `chat_list`.";

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_protocol::FileChange;

    fn status(s: ChatStatus) -> AgentEvent {
        AgentEvent::Status { status: s }
    }

    fn edit(path: &str) -> AgentEvent {
        AgentEvent::FileChanged { path: path.into(), change: FileChange::Modified }
    }

    #[test]
    fn two_chats_editing_one_file_in_the_same_folder_are_told_once() {
        let dir = std::env::temp_dir().join("bhippi-peers-test");
        let mut live = LiveChats::default();
        live.set_cwd("mars", &dir);
        live.set_cwd("venus", &dir);
        live.observe("mars", &status(ChatStatus::Running));
        live.observe("venus", &status(ChatStatus::Running));
        assert!(live.observe("mars", &edit("src/app.rs")).is_empty());
        let abs = dir.join("src").join("app.rs");
        let found = live.observe("venus", &edit(abs.to_str().unwrap()));
        assert_eq!(
            found,
            [Overlap {
                chat_id: "venus".into(),
                path: "src/app.rs".into(),
                other_id: "mars".into(),
                other_path: "src/app.rs".into(),
            }]
        );
        // Not again for the same file this turn, from either side.
        assert!(live.observe("venus", &edit("src/app.rs")).is_empty());
        assert!(live.observe("mars", &edit("src/app.rs")).is_empty());
        // Another file is news.
        live.observe("mars", &edit("src/lib.rs"));
        assert_eq!(live.observe("venus", &edit("src/lib.rs")).len(), 1);
    }

    #[test]
    fn different_folders_or_a_finished_turn_are_not_overlaps() {
        let mut live = LiveChats::default();
        live.set_cwd("mars", Path::new("C:/wt/mars"));
        live.set_cwd("venus", Path::new("C:/wt/venus"));
        live.observe("mars", &status(ChatStatus::Running));
        live.observe("venus", &status(ChatStatus::Running));
        live.observe("mars", &edit("src/app.rs"));
        assert!(live.observe("venus", &edit("src/app.rs")).is_empty(), "separate worktrees");

        live.set_cwd("earth", Path::new("C:/wt/mars"));
        live.observe("mars", &status(ChatStatus::Idle));
        live.observe("earth", &status(ChatStatus::Running));
        assert!(live.observe("earth", &edit("src/app.rs")).is_empty(), "mars's turn is over");
        // Its last turn's files are still reported, without an activity line.
        let view = live.view("mars").unwrap();
        assert_eq!(view.files, ["src/app.rs"]);
        assert!(!view.working && view.activity.is_none());
        // A new turn starts afresh.
        live.observe("mars", &status(ChatStatus::Running));
        assert!(live.view("mars").unwrap().files.is_empty());
    }

    #[test]
    fn the_activity_line_is_the_agents_own_or_its_latest_step() {
        let mut live = LiveChats::default();
        live.observe("mars", &status(ChatStatus::Running));
        live.observe(
            "mars",
            &AgentEvent::ToolStart {
                tool_call_id: "t".into(),
                kind: bhippi_protocol::ToolKind::Bash,
                title: "cargo test".into(),
                input: None,
            },
        );
        assert_eq!(live.view("mars").unwrap().activity.as_deref(), Some("cargo test"));
        live.observe(
            "mars",
            &AgentEvent::Activity { text: Some("Running the tests\nmore".into()) },
        );
        assert_eq!(live.view("mars").unwrap().activity.as_deref(), Some("Running the tests"));
        live.observe("mars", &status(ChatStatus::Done));
        assert_eq!(live.view("mars").unwrap().activity, None);
    }
}
