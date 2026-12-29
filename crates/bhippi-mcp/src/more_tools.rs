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
pub const RULE: &str = "Via more_tools: panel (\"show me\"), terminal (the user's); video_frames; browser_extract (rows), browser_network; chat_timer, chat_table, chat_checklist (live); media_guide for exact work on pictures, drawings, film, sound.";

/// The `more_tools` definition. Its text never changes (H4.4).
pub fn definition() -> Value {
    tool_def(
        NAME,
        "Runs an unlisted tool (computer_*, mobile_*, app, game, media). Only `name`: its parameters, or tools for that need.",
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
    } else if tool == "browser_extract" {
        Some("rows")
    } else if tool == "browser_network" {
        Some("network")
    } else if tool.starts_with("computer_") {
        Some("computer")
    } else if tool.starts_with("mobile_") {
        Some("mobile")
    } else if matches!(tool, "apps_list" | "app_launch" | "app_run_headless") {
        Some("apps")
    } else if crate::widget_tools::NAMES.contains(&tool) {
        Some("widgets")
    } else {
        crate::media::family(tool).or_else(|| game_group(tool))
    }
}

/// The game tools beyond the core that a game's folder lists.
fn game_group(tool: &str) -> Option<&'static str> {
    match tool {
        "game_plan_set"
        | "game_plan_amend"
        | "game_blocker"
        | "game_phase_check"
        | "game_phase_complete"
        | "game_review"
        | "game_replay_record"
        | "game_replay"
        | "game_visual_round"
        | "asset_review" => Some("game-phases"),
        "scene_remove_entity" | "environment_set" | "lighting_bake" => Some("game-scenes"),
        "paint_run" | "asset_inspect" | "asset_render" | "character_make" | "draw_run"
        | "blender_run" | "reference_image" | "picture_check" | "picture_compare" => {
            Some("game-assets")
        }
        _ if tool.starts_with("library_") || tool.starts_with("graph_") => Some("game-assets"),
        _ => None,
    }
}

/// The groups that are remembered over a restart.
const GROUPS: [&str; 10] = [
    "computer",
    "mobile",
    "apps",
    "pictures",
    "film",
    "sound",
    VIDEOS,
    "game-phases",
    "game-scenes",
    "game-assets",
];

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
fn described(def: &Value) -> ToolOutput {
    ToolOutput::text(
        json!({
            "name": def["name"],
            "description": def["description"],
            "parameters": def["inputSchema"],
        })
        .to_string(),
    )
}

/// What `more_tools` says to a name alone: the tool and its parameters. One
/// that needs none says how to run it: a model read this answer four times
/// as the tool's own (Mistral 5 Nano, 2026-12-29).
pub fn describe(def: &Value) -> ToolOutput {
    let mut told = described(def);
    let schema = &def["inputSchema"];
    let needs = schema["required"].as_array().is_some_and(|r| !r.is_empty());
    if !needs && let Some(text) = told.content[0]["text"].as_str() {
        told.content[0]["text"] =
            format!("{text}\nNot run yet. To run it, send \"arguments\": {{}} too.").into();
    }
    told
}

/// Other words people and models use for what the tools call by one name.
const ALSO: [(&str, &str); 16] = [
    ("film", "video"),
    ("movie", "video"),
    ("phone", "mobile"),
    ("emulator", "mobile"),
    ("android", "mobile"),
    ("desktop", "computer"),
    ("image", "picture"),
    ("photo", "picture"),
    ("music", "sound"),
    ("audio", "sound"),
    ("show", "panel"),
    ("setting", "panel"),
    ("diff", "panel"),
    ("file", "panel"),
    ("shell", "terminal"),
    ("console", "terminal"),
];
/// Tools named for one question at most.
const MOST_FOUND: usize = 12;

/// `more_tools` with what a tool is for instead of its name ("edit a film"):
/// the tools whose name or description has those words, best first.
pub fn find<'a>(wish: &str, tools: impl Iterator<Item = &'a Value>) -> Option<ToolOutput> {
    let wish = wish.to_lowercase();
    let mut words: Vec<&str> = wish
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2 && !matches!(*w, "the" | "and" | "for" | "use" | "tool" | "with"))
        .collect();
    for (other, own) in ALSO {
        if words.iter().any(|w| w.trim_end_matches('s') == other) {
            words.push(own);
        }
    }
    // "animation" also finds "animate".
    let stems: Vec<String> = words.iter().map(|w| w.chars().take(5).collect()).collect();
    let mut found: Vec<(usize, &str, &str)> = tools
        .filter_map(|def| {
            let (name, about) = (def["name"].as_str()?, def["description"].as_str()?);
            let text = about.to_lowercase();
            let score = stems
                .iter()
                .map(|s| 3 * usize::from(name.contains(&**s)) + usize::from(text.contains(&**s)))
                .sum();
            (score > 0 && name != NAME).then_some((score, name, about))
        })
        .collect();
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|(score, ..)| std::cmp::Reverse(*score));
    let lines: Vec<String> = found
        .iter()
        .take(MOST_FOUND)
        .map(|(_, name, about)| {
            let end = about.find(". ").map_or(about.len(), |at| at + 1);
            let short: String = about[..end].chars().take(140).collect();
            format!("- {name}: {short}")
        })
        .collect();
    Some(ToolOutput::text(format!(
        "{}\nGive one of these names to see its parameters, then the name with arguments.",
        lines.join("\n")
    )))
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
    fn a_tool_that_needs_nothing_says_how_to_run_it() {
        let text = |required: Value| {
            let def = json!({ "name": "game_validate", "description": "Checks.",
                "inputSchema": { "type": "object", "properties": {}, "required": required } });
            describe(&def).content[0]["text"].as_str().unwrap().to_string()
        };
        assert!(text(json!([])).ends_with("To run it, send \"arguments\": {} too."));
        assert!(!text(json!(["path"])).contains("Not run yet"));
    }

    #[test]
    fn a_tool_is_found_by_what_it_is_for() {
        let tool = |name: &str, about: &str| json!({ "name": name, "description": about });
        let tools = [
            tool("video_status", "The timeline: its clips and tracks. Call it first."),
            tool("mobile_tap", "Taps the phone's screen."),
            tool("scene_animate", "Animates a thing."),
            tool(NAME, "Runs an unlisted tool: film, phone."),
        ];
        let found = |wish: &str| {
            find(wish, tools.iter()).map(|o| o.content[0]["text"].as_str().unwrap().to_string())
        };
        assert!(
            found("edit a film").unwrap().starts_with("- video_status: The timeline: its clips")
        );
        assert!(found("phone emulator").unwrap().starts_with("- mobile_tap"));
        assert!(found("animation").unwrap().contains("scene_animate"));
        assert!(found("nope").is_none() && found("").is_none());
    }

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
