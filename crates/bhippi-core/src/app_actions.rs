//! What the Orchestrator's `app_action` tool can do in the app: the same
//! actions as the command palette, the chat and project menus, Settings and
//! the Archived list, by name. The ones that run in the UI reach it as
//! [`crate::HubNotice::AppAction`]; the rest (stopping or renaming a chat,
//! reading and saving settings) the core does itself.
//!
//! What cannot be undone, or loosens what agents may do, waits for the
//! user's Yes on a card first ([`is_risky`], [`risky_setting`]).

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
    /// For good, with their files (asked first).
    DeleteChats(Vec<String>),
    /// A file in the side file view.
    OpenFile(String),
    /// A chat's agent, model, effort or permission mode, from its next
    /// message on (`None`: unchanged).
    ChatSettings {
        chat: String,
        agent: Option<String>,
        model: Option<String>,
        effort: Option<String>,
        mode: Option<bhippi_protocol::PermissionMode>,
    },
    /// Off the projects list; its chats come back when its folder is added
    /// again (the sidebar's Remove project).
    RemoveProject(String),
    /// The project, its chats and their files, for good (asked first). The
    /// project's own folder on disk stays.
    DeleteProject(String),
    /// A setting was saved: apply what it changes now.
    SettingChanged(String),
}

/// The side panels, by the names the tool takes.
pub const PANES: [&str; 11] = [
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
    "video",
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
        "timeline" | "videos" | "video editor" => "video",
        "shell" | "console" => "terminal",
        other => other,
    };
    PANES.into_iter().find(|p| *p == wanted)
}

/// The actions, with what each needs, for the tool's description.
pub const ACTIONS: [(&str, &str); 26] = [
    ("new_chat", "project"),
    ("stop_chat", "chat"),
    ("rename_chat", "chat, value = new title"),
    ("set_chat", "chat and any of agent, model, effort, mode (ask|auto|auto-edit|plan|full-auto)"),
    ("archive_chat", "chat"),
    ("restore_chat", "chat (an archived one)"),
    ("delete_chat", "chat; asks the user Yes/No first"),
    ("list_archived", ""),
    ("delete_archived", "value = all, or chat names separated by commas; one Yes/No card"),
    ("create_project", "value = name"),
    ("open_project", "project"),
    ("remove_project", "project; off the list, chats kept"),
    ("delete_project", "project; its chats go for good; asks Yes/No first"),
    ("list_settings", ""),
    ("get_setting", "value = key"),
    ("set_setting", "value = key, setting = new value; a card first for ones that loosen safety"),
    ("open_file", "value = path (in the chat's or project's folder)"),
    ("toggle_pane", "value = pane"),
    ("toggle_sidebar", ""),
    ("switch_theme", ""),
    ("reset_layout", ""),
    ("open_browser", "value = address (optional)"),
    ("mission_control", ""),
    ("show_settings", "value = page (optional)"),
    ("phone_status", ""),
    ("show_phone_pairing", "Settings › Phone with its QR code"),
];

/// Whether an action cannot be undone, so the user is asked first.
pub fn is_risky(action: &str) -> bool {
    matches!(action, "delete_chat" | "delete_archived" | "delete_project")
}

/// Settings the Orchestrator may read and change, as Settings stores them.
/// A test in the app checks every stored setting is here or in
/// [`NOT_FOR_AGENTS`].
pub const SETTINGS: [&str; 77] = [
    "ui.theme",
    "ui.chat_text_size",
    "ui.accent",
    "ui.send_key",
    "ui.spell_check",
    "ui.autocorrect",
    "ui.panels_open",
    "tray.minimize",
    "tray.close",
    "projects_root",
    "chats.workspace_mode",
    "max_running",
    "chats.plan_tasks",
    "chats.qp_passes",
    "chats.auto_qp",
    "subchats.enabled",
    "subchats.max_children",
    "subchats.max_depth",
    "chats.auto_archive_days",
    "accounts.auto_switch",
    "accounts.strategy",
    "harness.retry_max",
    "harness.watchdog_secs",
    "harness.turn_limit_secs",
    "harness.fallback_agents",
    "computer.enabled",
    "computer.allow",
    "computer.chats",
    "apps.launch",
    "apps.prefer_blender",
    "computer.any_app",
    "computer.downloads_run",
    "orchestrator.agent",
    "orchestrator.model",
    "orchestrator.max_children",
    "orchestrator.budget_cents",
    "orchestrator.double_ctrl",
    "orchestrator.double_ctrl_scope",
    "memory.enabled",
    "voice.personality",
    "voice.personality_notes",
    "voice.mic",
    "voice.speaker",
    "voice.input",
    "voice.listen_on_open",
    "voice.speak_replies",
    "voice.turn_pause_ms",
    "voice.no_speech_s",
    "voice.chime_in",
    "voice.silence_ms",
    "voice.wake",
    "voice.wake_word",
    "voice.stop_phrase",
    "voice.wake_sensitivity",
    "voice.dictation",
    "voice.dictation_shortcut",
    "phone.enabled",
    "phone.input",
    "phone.port",
    "pet.show",
    "pet.roam",
    "pet.size",
    "pet.reacts",
    "pet.personality",
    "pet.id",
    "browser.homepage",
    "browser.agent_tools",
    "browser.downloads_dir",
    "mobile.agent_tools",
    "terminal.shell",
    "terminal.font_size",
    "terminal.cursor_shape",
    "terminal.cursor_blink",
    "terminal.scrollback",
    "notify.chat_done",
    "notify.approval",
    "notify.update",
];

/// Settings the Orchestrator never changes: what lets agents run anything
/// without asking, sign-ins and keys, the user's own lists and paths of
/// trust, and updates. The user changes these in Settings.
pub const NOT_FOR_AGENTS: [&str; 21] = [
    "default_mode",
    // Off lets computer use act on sensitive screens.
    "computer.refuse_sensitive",
    "permissions.bypass_allowed",
    "providers.disabled",
    "mcp.servers",
    "browser.allowed_sites",
    "keyboard.bindings",
    "github.client_id",
    "git.worktrees_root",
    "git.branch_prefix",
    "mobile.home",
    "mobile.engine",
    "updates.channel",
    "updates.auto_download",
    "updates.install_on_quit",
    // Per-agent or per-device rows, and sign-ins.
    "agent.*.default_model",
    "agent.*.default_effort",
    "voice.engine*",
    "phone.devices",
    "github.login",
    "permissions.allow.*",
];

/// Whether saving `key` as `value` gives agents or phones more reach (or
/// stops a safety net), so the user is asked first.
pub fn risky_setting(key: &str, value: &str) -> bool {
    let on = matches!(value.trim().to_lowercase().as_str(), "on" | "true" | "1" | "yes");
    match key {
        // Switching these on lets agents or phones do more.
        "computer.enabled"
        | "computer.chats"
        | "computer.any_app"
        | "computer.downloads_run"
        | "apps.launch"
        | "browser.agent_tools"
        | "mobile.agent_tools"
        | "phone.enabled"
        | "phone.input"
        | "subchats.enabled" => on,
        // Which apps computer use may touch, where projects go, and memory.
        "computer.allow"
        | "projects_root"
        | "memory.enabled"
        | "orchestrator.budget_cents"
        | "chats.auto_archive_days" => true,
        _ => false,
    }
}

/// Whether `value` has the same kind as the stored `current` one (on/off,
/// a number, or free text), so a setting is not saved as something its
/// page cannot read.
pub fn same_kind(current: Option<&str>, value: &str) -> bool {
    let switch = |v: &str| matches!(v, "on" | "off" | "true" | "false");
    let number = |v: &str| v.trim().parse::<f64>().is_ok();
    match current {
        Some(c) if switch(c) => switch(value),
        Some(c) if number(c) => number(value),
        _ => true,
    }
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
    fn deleting_is_risky() {
        let risky: Vec<_> = ACTIONS.iter().map(|(a, _)| *a).filter(|a| is_risky(a)).collect();
        assert_eq!(risky, ["delete_chat", "delete_archived", "delete_project"]);
    }

    #[test]
    fn settings_that_give_more_reach_are_asked_and_others_are_not() {
        assert!(risky_setting("computer.enabled", "on"));
        assert!(!risky_setting("computer.enabled", "off"), "switching off is safe");
        assert!(risky_setting("projects_root", "D:/x"));
        assert!(!risky_setting("ui.theme", "dark"));
        assert!(SETTINGS.iter().all(|k| !NOT_FOR_AGENTS.contains(k)));
        assert!(same_kind(Some("on"), "off") && !same_kind(Some("on"), "maybe"));
        assert!(same_kind(Some("1600"), "800") && !same_kind(Some("1600"), "fast"));
        assert!(same_kind(None, "anything") && same_kind(Some("dark"), "light"));
    }
}
