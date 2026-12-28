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
pub const RULE: &str = "Via more_tools: video_frames; chat_timer, chat_table, chat_checklist (live); media_guide for exact work on pictures, drawings, film, sound.";

/// The `more_tools` definition. Its text never changes (H4.4).
pub fn definition() -> Value {
    tool_def(
        NAME,
        "Runs an unlisted tool (computer_*, mobile_*, app, game, media, screen_file). With only `name`, returns its parameters.",
        json!({ "name": { "type": "string" }, "arguments": { "type": "object" } }),
        &["name"],
    )
}

/// The tools with which videos are made, on a timeline.
pub const VIDEOS: &str = "timeline";

/// The group a tool belongs to, for the groups that are listed only once
/// a chat has used them.
pub fn group(tool: &str) -> Option<&'static str> {
    if tool == "video_frames" {
        Some("video")
    } else if tool.starts_with("video_") {
        Some(VIDEOS)
    } else if tool.starts_with("computer_") {
        Some("computer")
    } else if tool.starts_with("mobile_") {
        Some("mobile")
    } else if matches!(tool, "apps_list" | "app_launch" | "app_run_headless") {
        Some("apps")
    } else if crate::widget_tools::NAMES.contains(&tool) {
        Some("widgets")
    } else {
        crate::media::family(tool)
    }
}

/// The groups that are remembered over a restart.
const GROUPS: [&str; 7] = ["computer", "mobile", "apps", "pictures", "film", "sound", VIDEOS];

/// The settings key a chat's used groups are saved under.
pub fn setting_key(chat: &str) -> String {
    format!("tools.used:{chat}")
}

/// A saved list of groups ("computer,apps") back as known group names.
pub fn parse_saved(value: &str) -> HashSet<&'static str> {
    value.split(',').filter_map(|g| GROUPS.iter().copied().find(|k| *k == g.trim())).collect()
}

/// The groups each chat has used. Kept in memory and, through the chat
/// ops, saved per chat so a restart does not forget them: a chat's saved
/// groups are read once, the first time it is asked about.
#[derive(Default)]
pub struct UsedGroups(Mutex<HashMap<String, HashSet<&'static str>>>);

impl UsedGroups {
    /// Marks the tool's group used; `save` gets the chat's groups when
    /// that added one ("apps,computer", sorted).
    pub fn mark(
        &self,
        chat: &str,
        tool: &str,
        load: impl FnOnce() -> Option<String>,
        save: impl FnOnce(&str),
    ) {
        let Some(g) = group(tool) else { return };
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let groups = map
            .entry(chat.to_string())
            .or_insert_with(|| load().map(|v| parse_saved(&v)).unwrap_or_default());
        if groups.insert(g) {
            let mut names: Vec<&str> = groups.iter().copied().collect();
            names.sort_unstable();
            save(&names.join(","));
        }
    }

    pub fn has(&self, chat: &str, group: &str, load: impl FnOnce() -> Option<String>) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(chat.to_string())
            .or_insert_with(|| load().map(|v| parse_saved(&v)).unwrap_or_default())
            .contains(group)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn used_groups_are_read_once_and_saved_when_one_is_added() {
        let used = UsedGroups::default();
        let loads = RefCell::new(0);
        let saves = RefCell::new(Vec::<String>::new());
        let load = || {
            *loads.borrow_mut() += 1;
            Some("computer, nonsense".to_string())
        };
        assert!(used.has("c1", "computer", load));
        assert!(!used.has("c1", "apps", load));
        used.mark("c1", "apps_list", load, |g| saves.borrow_mut().push(g.into()));
        used.mark("c1", "app_launch", load, |g| saves.borrow_mut().push(g.into()));
        used.mark("c1", "peers", load, |g| saves.borrow_mut().push(g.into()));
        assert_eq!(*loads.borrow(), 1, "the saved groups are read once per chat");
        assert_eq!(*saves.borrow(), ["apps,computer"], "saved only when a group is new");
        assert!(used.has("c1", "apps", load));
        assert_eq!(parse_saved(""), HashSet::new());
    }
}
