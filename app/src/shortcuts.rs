//! Every keyboard shortcut, for Settings › Keyboard and the palette's hints.
//! Rebinding is not supported yet; this is the list the bindings follow.

/// Where a shortcut works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Everywhere,
    ProjectWindow,
    Chat,
    Terminal,
    Orchestrator,
}

impl Scope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Everywhere => "Everywhere",
            Self::ProjectWindow => "Project window",
            Self::Chat => "Chat",
            Self::Terminal => "Terminal",
            Self::Orchestrator => "Orchestrator",
        }
    }
}

/// Keys, what they do, and where.
pub const SHORTCUTS: &[(&str, &str, Scope)] = &[
    ("Ctrl+K", "Open the command palette", Scope::Everywhere),
    ("Ctrl+,", "Open Settings", Scope::Everywhere),
    (
        "Ctrl, Ctrl",
        "Open or close the Orchestrator bubble (double-tap; in any app with Everywhere)",
        Scope::Everywhere,
    ),
    (
        "Ctrl+Shift+Space",
        "Start or stop dictation (when on in Settings › Voice)",
        Scope::Everywhere,
    ),
    ("Ctrl+H", "Hide Bhippi", Scope::Everywhere),
    ("Ctrl+Q", "Quit Bhippi", Scope::Everywhere),
    ("Alt+F4", "Quit Bhippi", Scope::Everywhere),
    ("Esc", "Close the open menu, dialog or palette", Scope::Everywhere),
    ("Ctrl+Shift+O", "Mission Control", Scope::ProjectWindow),
    ("Ctrl+W", "Close the focused chat pane", Scope::ProjectWindow),
    ("Ctrl+Tab", "Focus the next chat pane", Scope::ProjectWindow),
    ("Enter", "Send (or a new line with \"Ctrl+Enter sends\")", Scope::Chat),
    ("Ctrl+Enter", "Send (always)", Scope::Chat),
    ("Shift+Enter", "New line", Scope::Chat),
    ("Esc", "Stop the agent while it runs", Scope::Chat),
    ("/handoff", "Hand the chat off to another agent", Scope::Chat),
    ("Ctrl+Shift+C / Ctrl+Shift+V", "Copy / paste", Scope::Terminal),
    ("Ctrl+C", "Copy the selection, else interrupt", Scope::Terminal),
    ("Shift+PageUp / PageDown", "Scroll a page", Scope::Terminal),
    ("Ctrl+Shift+Home / End", "Scroll to the top / bottom", Scope::Terminal),
    ("Esc", "Close the bubble (the run keeps going)", Scope::Orchestrator),
    ("Esc ×3", "Take back control from computer use", Scope::Orchestrator),
];

/// The keys for an action, by its description (for hints in the palette).
pub fn keys_for(action: &str) -> Option<&'static str> {
    SHORTCUTS.iter().find(|(_, what, _)| *what == action).map(|(keys, _, _)| *keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_and_mission_control_have_keys() {
        assert_eq!(keys_for("Open the command palette"), Some("Ctrl+K"));
        assert_eq!(keys_for("Mission Control"), Some("Ctrl+Shift+O"));
        assert_eq!(keys_for("nothing"), None);
    }
}
