//! What the app is showing ([`AppView`], kept up to date by the UI for the
//! Orchestrator's `app_state`) and where `app_navigate` can take the user
//! ([`NavTarget`]).

/// Settings pages, by the name Settings shows.
pub const SETTINGS_SECTIONS: [&str; 24] = [
    "General",
    "Projects",
    "Archived chats",
    "Providers",
    "MCP servers",
    "Computer use",
    "Orchestrator",
    "Memory",
    "Voice",
    "Phone",
    "Pet",
    "Browser",
    "Mobile",
    "3D & engine",
    "Terminal",
    "Git",
    "Notifications",
    "Permissions",
    "Secrets",
    "Rules",
    "Shortcuts",
    "Privacy & Security",
    "Feedback",
    "About",
];

/// The settings page called `name` (any case, `-`/`_` as spaces; "mcp" for
/// "MCP servers"; the names of pages that were merged, like "Agents" or
/// "Updates", for the page they are on now), by its proper name.
pub fn settings_section(name: &str) -> Option<&'static str> {
    let wanted: String = name
        .trim()
        .chars()
        .map(|c| if c == '-' || c == '_' { ' ' } else { c.to_ascii_lowercase() })
        .collect();
    let wanted = wanted.split_whitespace().collect::<Vec<_>>().join(" ");
    let wanted = match wanted.as_str() {
        "mcp" => "mcp servers",
        "computer" => "computer use",
        "pets" | "companion" => "pet",
        "memories" | "brain" | "remember" => "memory",
        "update" | "updates" | "version" => "about",
        "agents" | "agent" | "accounts" | "account" | "models" | "models & keys"
        | "models and keys" | "models keys" | "provider" => "providers",
        "keys" | "api keys" | "tokens" | "secret" => "secrets",
        "keyboard" | "keys and shortcuts" | "shortcut" => "shortcuts",
        "chats" | "project" => "projects",
        "archive" | "archived" => "archived chats",
        "allow rules" | "rule" => "rules",
        "privacy" | "security" | "privacy and security" => "privacy & security",
        other => other,
    };
    SETTINGS_SECTIONS.into_iter().find(|s| s.eq_ignore_ascii_case(wanted))
}

/// Where `app_navigate` goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavTarget {
    /// The projects window with nothing over it (Settings and Mission Control closed).
    Home,
    /// Every chat at a glance.
    MissionControl,
    /// Settings, on a page (its proper name) or where it was.
    Settings(Option<String>),
    /// A project, by name (or, once resolved, by id).
    Project(String),
    /// A chat, by planet name, title or id.
    Chat(String),
}

/// Reads an `app_navigate` target: `home`, `mission control`,
/// `settings`, `settings voice` (or `settings:voice`, `settings › Voice`,
/// `settings/voice`), `project Shop` (or `project:Shop`), `chat Venus`.
pub fn parse_nav_target(target: &str) -> Result<NavTarget, String> {
    let text = target.trim();
    let lower = text.to_ascii_lowercase();
    let simple = lower.replace(['-', '_'], " ");
    match simple.split_whitespace().collect::<Vec<_>>().join(" ").as_str() {
        "" => return Err(NAV_HELP.into()),
        "home" | "projects" | "projects window" | "chats" => return Ok(NavTarget::Home),
        "mission control" | "missioncontrol" | "overview" => return Ok(NavTarget::MissionControl),
        "settings" => return Ok(NavTarget::Settings(None)),
        _ => {}
    }
    // "<kind><separator><name>": a space, ':', '/', '>' or '›' between them.
    let (kind, rest) = match text.find(|c: char| c.is_whitespace() || ":/>›".contains(c)) {
        Some(at) => (&text[..at], &text[at..]),
        None => return Err(format!("Unknown target \"{text}\". {NAV_HELP}")),
    };
    let name = rest.trim_start_matches(|c: char| c.is_whitespace() || ":/>›".contains(c)).trim();
    if name.is_empty() {
        return Err(format!("\"{text}\" needs a name. {NAV_HELP}"));
    }
    match kind.to_ascii_lowercase().as_str() {
        "settings" | "setting" => match settings_section(name) {
            Some(section) => Ok(NavTarget::Settings(Some(section.to_string()))),
            None => Err(format!(
                "There is no settings page \"{name}\". Pages: {}.",
                SETTINGS_SECTIONS.join(", ")
            )),
        },
        "project" => Ok(NavTarget::Project(name.to_string())),
        "chat" => Ok(NavTarget::Chat(name.to_string())),
        _ => Err(format!("Unknown target \"{text}\". {NAV_HELP}")),
    }
}

const NAV_HELP: &str = "Targets: \"home\", \"mission control\", \"settings\", \"settings \
<page>\", \"project <name>\", \"chat <name>\".";

/// Read-only terminal metadata, seen by every chat of every project. Never
/// include shell output or command lines: those are read with the `terminal`
/// tool (`bhippi_mcp::panel_tools`), by chats of the tab's own project only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalInfo {
    pub id: u64,
    pub project_id: Option<String>,
    pub project: Option<String>,
    pub selected: bool,
    pub kind: String,
    pub state: String,
}

/// Resolve a launch folder without filesystem access or relying on current focus.
/// Worktrees can live outside the repository. A nested project wins over its parent.
pub fn terminal_owner<'a>(
    dir: &std::path::Path,
    roots: impl Iterator<Item = (&'a std::path::Path, &'a str)>,
) -> Option<&'a str> {
    roots
        .filter(|(root, _)| root.is_absolute() && dir.starts_with(root))
        .max_by_key(|(root, _)| root.components().count())
        .map(|(_, id)| id)
}

#[test]
fn terminal_ownership_uses_project_and_worktree_boundaries() {
    let base = std::env::temp_dir();
    let repo = base.join("repo");
    let nested = repo.join("nested");
    let tree = base.join("worktrees").join("europa");
    let roots = [(repo.as_path(), "main"), (nested.as_path(), "inner"), (tree.as_path(), "main")];
    assert_eq!(terminal_owner(&nested.join("src"), roots.into_iter()), Some("inner"));
    assert_eq!(terminal_owner(&tree.join("src"), roots.into_iter()), Some("main"));
    assert_eq!(terminal_owner(&base.join("repo-other"), roots.into_iter()), None);
}

impl TerminalInfo {
    pub fn line(&self) -> String {
        format!(
            "Terminal #{} in {} \u{b7} {} \u{b7} {}{}",
            self.id,
            self.project.as_deref().unwrap_or("unassigned"),
            self.kind,
            self.state,
            if self.selected { " \u{b7} selected" } else { "" }
        )
    }
}

/// What the user is looking at, as the UI last reported it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppView {
    /// Bhippi is the active window.
    pub active: bool,
    /// "projects window", "mission control" or "settings".
    pub screen: String,
    /// The settings page, while settings are open.
    pub settings_section: Option<String>,
    /// The projects window's focused chat and its project.
    pub project: Option<String>,
    pub chat: Option<String>,
    /// The focused chat's id.
    pub chat_id: Option<String>,
    /// Chats side by side in the projects window, left to right.
    pub panes: Vec<String>,
    /// The same chats' ids.
    pub pane_ids: Vec<String>,
    /// Side panes (Session, Diff, Files, Terminal, Browser), top to bottom.
    pub side_panes: Vec<String>,
    pub terminals: Vec<TerminalInfo>,
    /// The Orchestrator bubble is open.
    pub orchestrator_open: bool,
    /// Phone mode in a few words ("off", "on at https://…; 1 phone
    /// connected"); `None` before the UI said.
    pub phone: Option<String>,
}

impl AppView {
    /// The lines `app_state` starts with.
    pub fn describe(&self) -> String {
        let mut lines = Vec::new();
        let screen = if self.screen.is_empty() { "projects window" } else { self.screen.as_str() };
        let mut first = format!("Showing: {screen}");
        if let Some(section) = &self.settings_section {
            first.push_str(&format!(" › {section}"));
        }
        if !self.active {
            first.push_str(" (Bhippi is not the active window)");
        }
        lines.push(first);
        if let Some(chat) = &self.chat {
            let project = self.project.as_deref().unwrap_or("?");
            lines.push(format!("Focused chat: {chat} in {project}"));
        }
        if !self.panes.is_empty() {
            lines.push(format!("Chats on screen: {}", self.panes.join(", ")));
        }
        if !self.terminals.is_empty() {
            lines.push(format!("Open terminal tabs: {}", self.terminals.len()));
        }
        lines.extend(self.terminals.iter().map(TerminalInfo::line));
        if !self.side_panes.is_empty() {
            lines.push(format!("Side panes: {}", self.side_panes.join(", ")));
        }
        lines.push(format!(
            "Orchestrator bubble: {}",
            if self.orchestrator_open { "open" } else { "closed" }
        ));
        if let Some(phone) = &self.phone {
            lines.push(format!("Phone mode: {phone}"));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_targets() {
        assert_eq!(parse_nav_target(" Home "), Ok(NavTarget::Home));
        assert_eq!(parse_nav_target("projects-window"), Ok(NavTarget::Home));
        // The desktop is gone; asking for it explains the targets there are.
        assert!(parse_nav_target("desktop").unwrap_err().contains("Targets:"));
        assert_eq!(parse_nav_target("mission control"), Ok(NavTarget::MissionControl));
        assert_eq!(parse_nav_target("Mission-Control"), Ok(NavTarget::MissionControl));
        assert_eq!(parse_nav_target("settings"), Ok(NavTarget::Settings(None)));
    }

    #[test]
    fn settings_pages_by_any_spelling() {
        let page = |p: &str| Ok(NavTarget::Settings(Some(p.to_string())));
        assert_eq!(parse_nav_target("settings voice"), page("Voice"));
        assert_eq!(parse_nav_target("settings:computer-use"), page("Computer use"));
        assert_eq!(parse_nav_target("Settings › MCP servers"), page("MCP servers"));
        assert_eq!(parse_nav_target("settings/mcp"), page("MCP servers"));
        assert_eq!(parse_nav_target("settings > orchestrator"), page("Orchestrator"));
        assert_eq!(parse_nav_target("settings pets"), page("Pet"));
        assert_eq!(parse_nav_target("settings companion"), page("Pet"));
        let err = parse_nav_target("settings wallpaper").unwrap_err();
        assert!(err.contains("no settings page \"wallpaper\"") && err.contains("Voice"), "{err}");
        for name in SETTINGS_SECTIONS {
            assert_eq!(settings_section(name), Some(name));
        }
    }

    #[test]
    fn old_page_names_reach_their_new_pages() {
        for (old, new) in [
            ("agents", "Providers"),
            ("Accounts", "Providers"),
            ("Models & Keys", "Providers"),
            ("models", "Providers"),
            ("keyboard", "Shortcuts"),
            ("Updates", "About"),
            ("update", "About"),
            ("chats", "Projects"),
            ("api keys", "Secrets"),
            ("tokens", "Secrets"),
            ("allow rules", "Rules"),
            ("privacy", "Privacy & Security"),
            ("security", "Privacy & Security"),
            ("archive", "Archived chats"),
        ] {
            assert_eq!(settings_section(old), Some(new), "{old}");
        }
    }

    #[test]
    fn projects_and_chats_keep_their_names() {
        assert_eq!(
            parse_nav_target("project Invoice Tracker"),
            Ok(NavTarget::Project("Invoice Tracker".into()))
        );
        assert_eq!(parse_nav_target("project: Shop"), Ok(NavTarget::Project("Shop".into())));
        assert_eq!(parse_nav_target("chat Venus"), Ok(NavTarget::Chat("Venus".into())));
        assert_eq!(parse_nav_target("CHAT:venus"), Ok(NavTarget::Chat("venus".into())));
    }

    #[test]
    fn bad_targets_explain_themselves() {
        for bad in ["", "kitchen", "project", "chat:  ", "window Shop"] {
            let err = parse_nav_target(bad).unwrap_err();
            assert!(err.contains("Targets:") || err.contains("needs a name"), "{bad:?}: {err}");
        }
    }

    #[test]
    fn the_view_reads_as_lines() {
        let view = AppView {
            active: false,
            screen: "projects window".into(),
            settings_section: None,
            project: Some("Shop".into()),
            chat: Some("Venus".into()),
            panes: vec!["Venus".into(), "Mars".into()],
            side_panes: vec!["Diff".into()],
            orchestrator_open: true,
            phone: None,
            ..Default::default()
        };
        assert_eq!(
            view.describe(),
            "Showing: projects window (Bhippi is not the active window)\nFocused chat: Venus in \
             Shop\nChats on screen: Venus, Mars\nSide panes: Diff\nOrchestrator bubble: open"
        );
        assert!(AppView::default().describe().starts_with("Showing: projects window (Bhippi"));
    }
}
