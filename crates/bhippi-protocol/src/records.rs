use serde::{Deserialize, Serialize};

use crate::{ChatStatus, PermissionMode};

/// A folder registered with Bhippi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// One conversation with one agent inside a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub project_id: String,
    pub planet_name: String,
    /// User-chosen title; the planet name is shown when absent.
    pub title: Option<String>,
    pub agent_id: String,
    /// Model chosen for this chat; `None` uses the agent's default.
    pub model: Option<String>,
    /// Reasoning effort chosen for this chat; `None` uses the model's default.
    pub effort: Option<String>,
    pub mode: PermissionMode,
    pub status: ChatStatus,
    /// Whether the chat works in the project folder or in its own git worktree.
    pub workspace: WorkspaceMode,
    /// The worktree's branch, e.g. `bhippi/sun`. `None` for shared chats.
    pub branch: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Where a chat's agent edits files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceMode {
    /// The project folder itself, shared with every other shared chat.
    #[default]
    Shared,
    /// A git worktree on its own branch, so parallel agents never overwrite each other.
    Worktree,
}

impl WorkspaceMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }

    /// Unknown values read back from storage fall back to `Shared`.
    pub fn parse(s: &str) -> Self {
        match s {
            "worktree" => Self::Worktree,
            _ => Self::Shared,
        }
    }
}

impl Chat {
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.planet_name)
    }
}
