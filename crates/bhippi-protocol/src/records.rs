use serde::{Deserialize, Serialize};

use crate::ChatStatus;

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
    pub status: ChatStatus,
    pub pinned: bool,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Chat {
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.planet_name)
    }
}
