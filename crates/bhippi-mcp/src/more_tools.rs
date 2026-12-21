//! Tools by relevance (harness plan H4.1). A project chat lists only the
//! tools it is likely to need; the rest of what it may use stays callable
//! through one `more_tools` entry, so a plain coding chat does not pay for
//! dozens of schemas on every request. Using a group through `more_tools`
//! "turns it on": the chat's next session lists it directly.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::rpc::{ToolOutput, tool_def};

/// The dispatcher's name.
pub const NAME: &str = "more_tools";

/// The one line of server instructions while anything is unlisted.
pub const RULE: &str = "Call unlisted tools via more_tools(name, arguments). Name alone gives parameters. Use video_frames for videos; chat_timer, chat_table, chat_checklist for live widgets in the chat.";

/// The `more_tools` definition. Its text never changes (H4.4).
pub fn definition() -> Value {
    tool_def(
        NAME,
        "Run unlisted tools including video_frames. Name alone shows parameters.",
        json!({ "name": { "type": "string" }, "arguments": { "type": "object" } }),
        &["name"],
    )
}

/// The group a tool belongs to, for the groups that are listed only once
/// a chat has used them.
pub fn group(tool: &str) -> Option<&'static str> {
    if tool == "video_frames" {
        Some("video")
    } else if tool.starts_with("computer_") {
        Some("computer")
    } else if tool.starts_with("mobile_") {
        Some("mobile")
    } else if matches!(tool, "apps_list" | "app_launch" | "app_run_headless") {
        Some("apps")
    } else if crate::widget_tools::NAMES.contains(&tool) {
        Some("widgets")
    } else {
        None
    }
}

/// The groups each chat has used (kept while the app runs).
#[derive(Default)]
pub struct UsedGroups(Mutex<HashMap<String, HashSet<&'static str>>>);

impl UsedGroups {
    pub fn mark(&self, chat: &str, tool: &str) {
        if let Some(g) = group(tool) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(chat.to_string())
                .or_default()
                .insert(g);
        }
    }

    pub fn has(&self, chat: &str, group: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(chat)
            .is_some_and(|g| g.contains(group))
    }
}

/// `more_tools` with only a name: the tool's description and parameters.
pub fn describe(def: &Value) -> ToolOutput {
    ToolOutput::text(
        json!({
            "name": def["name"],
            "description": def["description"],
            "parameters": def["inputSchema"],
        })
        .to_string(),
    )
}

/// `more_tools` with a name nothing answers to.
pub fn unknown(name: &str, hidden: &[Value]) -> ToolOutput {
    let names: Vec<&str> = hidden.iter().filter_map(|d| d["name"].as_str()).collect();
    ToolOutput::error(format!(
        "There is no Bhippi tool named \"{name}\" for this chat. Unlisted tools: {}.",
        if names.is_empty() { "none".to_string() } else { names.join(", ") }
    ))
}
