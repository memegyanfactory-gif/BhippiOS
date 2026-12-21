//! What the Orchestrator's `app_action` tool can do in the app: the same
//! actions as the command palette and the chat menus, by name. The ones
//! that run in the UI reach it as [`crate::HubNotice::AppAction`]; the
//! rest (stopping or renaming a chat) the core does itself.
//!
//! Deleting a chat cannot be undone, so the tool asks the user with a
//! Yes/No card first ([`is_risky`]).

/// Something the app window does for the Orchestrator. Chats and projects
/// are given by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppAction {
    /// A new, empty chat in this project, shown.
    NewChat(String),
    ToggleSidebar,
    /// Opens or closes a side panel, by its name in [`PANES`].
    TogglePane(&'static str),
    /// Light ↔ dark.
    SwitchTheme,
    /// The panels back to the clean default.
    ResetLayout,
    /// The Browser panel, on this address when given.
    OpenBrowser(Option<String>),
    ArchiveChat(String),
    RestoreChat(String),
    /// For good, with its files (asked first).
    DeleteChat(String),
    /// A file in the side file view.
    OpenFile(String),
}

/// The side panels, by the names the tool takes.
pub const PANES: [&str; 10] = [
    "session",
    "tasks",
    "diff",
    "files",
    "terminal",
    "browser",
    "usage",
    "mission control",
    "mobile",
    "game",
];

/// The panel called `name` (any case; a few other words for the same).
pub fn pane(name: &str) -> Option<&'static str> {
    let wanted = name.trim().to_lowercase().replace(['-', '_'], " ");
    let wanted = match wanted.as_str() {
        "changes" | "git" => "diff",
        "file" | "file view" | "explorer" => "files",
        "background tasks" | "jobs" => "tasks",
        "overview" | "context" | "environment" => "session",
        "mission" => "mission control",
        "phone" | "device" => "mobile",
        "shell" | "console" => "terminal",
        other => other,
    };
    PANES.into_iter().find(|p| *p == wanted)
}

/// The actions, with what each needs, for the tool's description.
pub const ACTIONS: [(&str, &str); 12] = [
    ("new_chat", "project"),
    ("stop_chat", "chat"),
    ("rename_chat", "chat, value = new title"),
    ("archive_chat", "chat"),
    ("restore_chat", "chat (an archived one)"),
    ("delete_chat", "chat; asks the user Yes/No first"),
    ("open_file", "value = path (in the chat's or project's folder)"),
    ("toggle_pane", "value = pane"),
    ("toggle_sidebar", ""),
    ("switch_theme", ""),
    ("reset_layout", ""),
    ("open_browser", "value = address (optional)"),
];

/// Whether an action cannot be undone, so the user is asked first.
pub fn is_risky(action: &str) -> bool {
    action == "delete_chat"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_are_found_by_their_names_and_a_few_others() {
        assert_eq!(pane("Files"), Some("files"));
        assert_eq!(pane("changes"), Some("diff"));
        assert_eq!(pane("Mission-Control"), Some("mission control"));
        assert_eq!(pane("kitchen"), None);
        assert!(PANES.iter().all(|p| pane(p) == Some(*p)));
    }

    #[test]
    fn only_deleting_is_risky() {
        let risky: Vec<_> = ACTIONS.iter().map(|(a, _)| *a).filter(|a| is_risky(a)).collect();
        assert_eq!(risky, ["delete_chat"]);
    }
}
