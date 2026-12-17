//! Every keyboard shortcut: the ones that can be rebound (Settings ›
//! Keyboard: click one, press the new keys), the fixed ones, conflict
//! checks, the saved overrides, and applying them to GPUI's key bindings
//! while the app runs.

use std::collections::BTreeMap;

use bhippi_core::SharedStore;
use gpui::{App, Global, KeyBinding, Keystroke};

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
    pub const ALL: [Self; 5] =
        [Self::Everywhere, Self::ProjectWindow, Self::Chat, Self::Terminal, Self::Orchestrator];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Everywhere => "Everywhere",
            Self::ProjectWindow => "Project window",
            Self::Chat => "Chat",
            Self::Terminal => "Terminal",
            Self::Orchestrator => "Orchestrator",
        }
    }

    /// Whether the same keys in both scopes would fight: the same scope,
    /// or one of them works everywhere. (The chat composer and the terminal
    /// sit inside the project window, so those overlap it too.)
    pub fn overlaps(self, other: Self) -> bool {
        use Scope::*;
        self == other
            || self == Everywhere
            || other == Everywhere
            || matches!(
                (self, other),
                (ProjectWindow, Chat | Terminal) | (Chat | Terminal, ProjectWindow)
            )
    }
}

/// A shortcut that can be rebound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rebindable {
    /// Stable id, saved with the user's choice.
    pub id: &'static str,
    pub what: &'static str,
    pub scope: Scope,
    /// GPUI's keystroke syntax, e.g. `ctrl-shift-o`.
    pub default: &'static str,
}

pub const PALETTE: &str = "palette";
pub const SETTINGS: &str = "settings";
pub const HIDE: &str = "hide";
pub const QUIT: &str = "quit";
pub const MISSION_CONTROL: &str = "mission_control";
pub const SIDEBAR: &str = "sidebar";
pub const CLOSE_PANE: &str = "close_pane";
pub const NEXT_PANE: &str = "next_pane";
pub const FILL_PANEL: &str = "fill_panel";
pub const FIND_IN_DIFF: &str = "find_in_diff";
pub const STOP_AGENT: &str = "chat.stop";
pub const DICTATE: &str = "chat.dictate";
pub const TERMINAL_COPY: &str = "terminal.copy";
pub const TERMINAL_PASTE: &str = "terminal.paste";

pub const REBINDABLE: &[Rebindable] = &[
    Rebindable {
        id: PALETTE,
        what: "Open the command palette",
        scope: Scope::Everywhere,
        default: "ctrl-k",
    },
    Rebindable { id: SETTINGS, what: "Open Settings", scope: Scope::Everywhere, default: "ctrl-," },
    Rebindable { id: HIDE, what: "Hide Bhippi", scope: Scope::Everywhere, default: "ctrl-h" },
    Rebindable { id: QUIT, what: "Quit Bhippi", scope: Scope::Everywhere, default: "ctrl-q" },
    Rebindable {
        id: MISSION_CONTROL,
        what: "Mission Control",
        scope: Scope::ProjectWindow,
        default: "ctrl-shift-o",
    },
    Rebindable {
        id: SIDEBAR,
        what: "Change the sidebar (full, rail and panel, rail)",
        scope: Scope::ProjectWindow,
        default: "ctrl-b",
    },
    Rebindable {
        id: CLOSE_PANE,
        what: "Close the focused chat pane",
        scope: Scope::ProjectWindow,
        default: "ctrl-w",
    },
    Rebindable {
        id: NEXT_PANE,
        what: "Focus the next chat pane",
        scope: Scope::ProjectWindow,
        default: "ctrl-tab",
    },
    Rebindable {
        id: FILL_PANEL,
        what: "Fill the window with the panel under the pointer, or go back",
        scope: Scope::ProjectWindow,
        default: "ctrl-space",
    },
    Rebindable {
        id: FIND_IN_DIFF,
        what: "Search the diff (in the Diff pane)",
        scope: Scope::ProjectWindow,
        default: "ctrl-f",
    },
    Rebindable {
        id: STOP_AGENT,
        what: "Stop the agent while it runs",
        scope: Scope::Chat,
        default: "escape",
    },
    Rebindable {
        id: DICTATE,
        what: "Dictate into the chat composer (start or stop)",
        scope: Scope::Chat,
        default: "ctrl-m",
    },
    Rebindable {
        id: TERMINAL_COPY,
        what: "Copy the selection",
        scope: Scope::Terminal,
        default: "ctrl-shift-c",
    },
    Rebindable {
        id: TERMINAL_PASTE,
        what: "Paste",
        scope: Scope::Terminal,
        default: "ctrl-shift-v",
    },
];

/// Shortcuts that cannot be changed: shown keys, what, where, and the
/// GPUI keys they take (checked for conflicts; empty when handled another
/// way, like Esc closing whatever is open).
pub const FIXED: &[(&str, &str, Scope, &[&str])] = &[
    (
        "Ctrl, Ctrl",
        "Open or close the Orchestrator bubble (double-tap; in any app with Everywhere)",
        Scope::Everywhere,
        &[],
    ),
    (
        "Ctrl+Shift+Space",
        "Start or stop dictation (when on in Settings › Voice)",
        Scope::Everywhere,
        &["ctrl-shift-space"],
    ),
    ("Alt+F4", "Close the window (Bhippi keeps running when set)", Scope::Everywhere, &["alt-f4"]),
    ("Esc", "Close the open menu, dialog or palette", Scope::Everywhere, &[]),
    (
        "Tab / Shift+Tab",
        "Next or previous chat (in forms and Settings: move between controls)",
        Scope::Everywhere,
        &["tab", "shift-tab"],
    ),
    ("F6 / Shift+F6", "Move between controls", Scope::Everywhere, &["f6", "shift-f6"]),
    ("Enter", "Send (or a new line with \"Ctrl+Enter sends\")", Scope::Chat, &["enter"]),
    ("Ctrl+Enter", "Send (always)", Scope::Chat, &["ctrl-enter"]),
    ("Shift+Enter", "New line", Scope::Chat, &["shift-enter"]),
    ("/handoff", "Hand the chat off to another agent", Scope::Chat, &[]),
    ("Ctrl+C", "Copy the selection, else interrupt", Scope::Terminal, &["ctrl-c"]),
    (
        "Shift+PageUp / PageDown",
        "Scroll a page",
        Scope::Terminal,
        &["shift-pageup", "shift-pagedown"],
    ),
    (
        "Ctrl+Shift+Home / End",
        "Scroll to the top / bottom",
        Scope::Terminal,
        &["ctrl-shift-home", "ctrl-shift-end"],
    ),
    ("Esc", "Close the bubble (the run keeps going)", Scope::Orchestrator, &[]),
    ("Esc ×2 or move the mouse", "Take back control from computer use", Scope::Orchestrator, &[]),
];

pub fn rebindable(id: &str) -> Option<&'static Rebindable> {
    REBINDABLE.iter().find(|r| r.id == id)
}

/// A key with its modifiers, in one canonical form.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// GPUI's key name: `k`, `,`, `escape`, `f3`, `tab`, `pageup`.
    pub key: String,
}

impl KeyCombo {
    /// From GPUI's syntax (`ctrl-shift-o`).
    pub fn parse(text: &str) -> Option<Self> {
        let keystroke = Keystroke::parse(text.trim()).ok()?;
        Some(Self::from_keystroke(&keystroke))
    }

    pub fn from_keystroke(keystroke: &Keystroke) -> Self {
        let m = keystroke.modifiers;
        Self {
            ctrl: m.control,
            alt: m.alt,
            shift: m.shift,
            win: m.platform,
            key: keystroke.key.to_ascii_lowercase(),
        }
    }

    /// GPUI's syntax, modifiers in a fixed order.
    pub fn to_gpui(&self) -> String {
        let mut out = String::new();
        for (on, name) in
            [(self.ctrl, "ctrl-"), (self.alt, "alt-"), (self.shift, "shift-"), (self.win, "win-")]
        {
            if on {
                out.push_str(name);
            }
        }
        out.push_str(&self.key);
        out
    }

    /// What people read: `Ctrl+Shift+O`, `Esc`, `Ctrl+,`.
    pub fn display(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (on, name) in
            [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")]
        {
            if on {
                parts.push(name.into());
            }
        }
        parts.push(key_name(&self.key));
        parts.join("+")
    }

    /// The key alone is a modifier (Ctrl pressed and released, …).
    fn is_modifier_only(&self) -> bool {
        matches!(self.key.as_str(), "control" | "shift" | "alt" | "platform" | "function" | "")
    }

    /// Typing it would type a character or edit text.
    fn types_text(&self) -> bool {
        let plain = !self.ctrl && !self.alt && !self.win;
        let editing = matches!(
            self.key.as_str(),
            "enter"
                | "tab"
                | "backspace"
                | "delete"
                | "space"
                | "left"
                | "right"
                | "up"
                | "down"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
                | "insert"
        );
        plain && (self.key.chars().count() == 1 || editing)
    }
}

/// `escape` → `Esc`, `pageup` → `PageUp`, `k` → `K`.
fn key_name(key: &str) -> String {
    match key {
        "escape" => "Esc".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "backspace" => "Backspace".into(),
        "space" => "Space".into(),
        "enter" => "Enter".into(),
        "tab" => "Tab".into(),
        "delete" => "Delete".into(),
        "insert" => "Insert".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        k if k.len() > 1 && k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) => {
            k.to_uppercase()
        }
        k => {
            let mut chars = k.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

/// GPUI keys shown as people read them (`ctrl-shift-o` → `Ctrl+Shift+O`).
pub fn display(gpui_keys: &str) -> String {
    KeyCombo::parse(gpui_keys).map_or_else(|| gpui_keys.to_string(), |c| c.display())
}

/// Why new keys cannot be used for a shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Only a modifier was pressed; wait for the rest.
    Incomplete,
    /// It would type text or move the cursor.
    TypesText,
    /// Another shortcut uses it there: that one's description.
    Conflict(String),
}

impl Refusal {
    pub fn message(&self, combo: &KeyCombo) -> String {
        match self {
            Self::Incomplete => "Hold a modifier and press a key.".into(),
            Self::TypesText => format!(
                "{} types text; add Ctrl or Alt (plain Esc and F-keys are fine).",
                combo.display()
            ),
            Self::Conflict(what) => format!("{} is already used for \"{what}\".", combo.display()),
        }
    }
}

/// The user's changes: shortcut id → GPUI keys.
pub type Overrides = BTreeMap<String, String>;

pub const OVERRIDES_KEY: &str = "keyboard.bindings";

/// The keys a shortcut uses now.
pub fn effective(overrides: &Overrides, id: &str) -> String {
    let default = rebindable(id).map(|r| r.default).unwrap_or_default();
    overrides
        .get(id)
        .filter(|keys| KeyCombo::parse(keys).is_some())
        .cloned()
        .unwrap_or_else(|| default.to_string())
}

/// Whether `combo` may become shortcut `id`'s keys.
pub fn check(overrides: &Overrides, id: &str, combo: &KeyCombo) -> Result<(), Refusal> {
    if combo.is_modifier_only() {
        return Err(Refusal::Incomplete);
    }
    let Some(target) = rebindable(id) else { return Ok(()) };
    // Esc and F-keys alone are fine; other plain keys type.
    if combo.types_text() {
        return Err(Refusal::TypesText);
    }
    for other in REBINDABLE.iter().filter(|r| r.id != id) {
        if other.scope.overlaps(target.scope)
            && KeyCombo::parse(&effective(overrides, other.id)).as_ref() == Some(combo)
        {
            return Err(Refusal::Conflict(other.what.to_string()));
        }
    }
    for (_, what, scope, keys) in FIXED {
        if scope.overlaps(target.scope)
            && keys.iter().any(|k| KeyCombo::parse(k).as_ref() == Some(combo))
        {
            return Err(Refusal::Conflict((*what).to_string()));
        }
    }
    Ok(())
}

/// Records new keys for a shortcut (dropping the entry when they are the
/// default again).
pub fn set(overrides: &mut Overrides, id: &str, combo: &KeyCombo) {
    let keys = combo.to_gpui();
    if rebindable(id).is_some_and(|r| KeyCombo::parse(r.default).as_ref() == Some(combo)) {
        overrides.remove(id);
    } else {
        overrides.insert(id.to_string(), keys);
    }
}

pub fn load(store: &SharedStore) -> Overrides {
    let mut overrides: Overrides = crate::prefs::get(store, OVERRIDES_KEY)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    // Unknown ids and unreadable keys are dropped.
    overrides.retain(|id, keys| rebindable(id).is_some() && KeyCombo::parse(keys).is_some());
    overrides
}

pub fn save(store: &SharedStore, overrides: &Overrides) -> Result<(), String> {
    let json = serde_json::to_string(overrides).map_err(|e| e.to_string())?;
    crate::prefs::set(store, OVERRIDES_KEY, &json)
}

/// The keys in use, for whoever matches keys by hand (the palette and
/// Settings, caught by the shell's keystroke watcher) and for hints.
#[derive(Debug, Clone, Default)]
pub struct ActiveShortcuts(pub Overrides);

impl Global for ActiveShortcuts {}

impl ActiveShortcuts {
    pub fn keys(&self, id: &str) -> String {
        effective(&self.0, id)
    }

    /// Whether a pressed keystroke is shortcut `id`.
    pub fn matches(&self, id: &str, keystroke: &Keystroke) -> bool {
        KeyCombo::parse(&self.keys(id)).as_ref() == Some(&KeyCombo::from_keystroke(keystroke))
    }
}

/// The keys of shortcut `id` as people read them, with what is in use now.
pub fn display_for(cx: &App, id: &str) -> String {
    let keys = cx.try_global::<ActiveShortcuts>().map_or_else(
        || rebindable(id).map(|r| r.default.to_string()).unwrap_or_default(),
        |active| active.keys(id),
    );
    display(&keys)
}

/// Rebuilds every key binding with `overrides` applied. GPUI keeps one
/// keymap, so it is cleared and filled again; the old keys stop working
/// at once.
pub fn apply(cx: &mut App, overrides: &Overrides) {
    let keys = |id: &str| effective(overrides, id);
    cx.clear_key_bindings();
    bhippi_ui::bind_keys(cx, &keys(STOP_AGENT), &keys(DICTATE));
    bhippi_terminal::bind_keys(cx, &keys(TERMINAL_COPY), &keys(TERMINAL_PASTE));
    crate::workspace::bind_keys(cx, &keys);
    crate::shell::keys::bind_keys(cx, &keys(HIDE), &keys(QUIT));
    crate::shell::orchestrator::bind_keys(cx);
    // The code editor's keys (Backspace, Delete, arrows, Tab, Ctrl+Z, …).
    // Bound last: on a tie the later binding wins, so the editor's Tab
    // indents rather than moving focus and Ctrl+H replaces, not hides.
    bhippi_editor::keys::init(cx);
    cx.set_global(ActiveShortcuts(overrides.clone()));
}

/// Binds `action` to `keys`, or to `fallback` if `keys` does not parse
/// (GPUI panics on a keystroke it cannot read).
pub fn binding<A: gpui::Action>(
    keys: &str,
    fallback: &str,
    action: A,
    context: Option<&str>,
) -> KeyBinding {
    let keys = if Keystroke::parse(keys).is_ok() { keys } else { fallback };
    KeyBinding::new(keys, action, context)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(text: &str) -> KeyCombo {
        KeyCombo::parse(text).unwrap()
    }

    #[test]
    fn combos_parse_display_and_round_trip() {
        assert_eq!(combo("ctrl-shift-o").display(), "Ctrl+Shift+O");
        assert_eq!(combo("ctrl-,").display(), "Ctrl+,");
        assert_eq!(combo("escape").display(), "Esc");
        assert_eq!(combo("shift-f3").display(), "Shift+F3");
        assert_eq!(combo("alt-pageup").display(), "Alt+PageUp");
        // Modifier order does not matter.
        assert_eq!(combo("shift-ctrl-o"), combo("ctrl-shift-o"));
        for r in REBINDABLE {
            let c = combo(r.default);
            assert_eq!(KeyCombo::parse(&c.to_gpui()), Some(c));
        }
        assert_eq!(combo("ctrl--").key, "-");
    }

    #[test]
    fn defaults_have_no_conflicts() {
        let none = Overrides::new();
        for r in REBINDABLE {
            assert_eq!(check(&none, r.id, &combo(r.default)), Ok(()), "{}", r.id);
        }
    }

    #[test]
    fn conflicts_follow_scopes() {
        let none = Overrides::new();
        // Ctrl+W is Close pane in the project window: taken for Mission Control…
        assert_eq!(
            check(&none, MISSION_CONTROL, &combo("ctrl-w")),
            Err(Refusal::Conflict("Close the focused chat pane".into()))
        );
        // …and for a global shortcut, which works there too.
        assert!(matches!(check(&none, PALETTE, &combo("ctrl-w")), Err(Refusal::Conflict(_))));
        // A fixed key: Ctrl+C interrupts in the terminal.
        assert!(matches!(
            check(&none, TERMINAL_PASTE, &combo("ctrl-c")),
            Err(Refusal::Conflict(_))
        ));
        // Alt+F4 closes the window everywhere.
        assert!(matches!(check(&none, NEXT_PANE, &combo("alt-f4")), Err(Refusal::Conflict(_))));
        // Free keys are fine.
        assert_eq!(check(&none, PALETTE, &combo("ctrl-p")), Ok(()));
        // Ctrl+B is the sidebar's in the project window.
        assert_eq!(
            check(&none, CLOSE_PANE, &combo("ctrl-b")),
            Err(Refusal::Conflict("Change the sidebar (full, rail and panel, rail)".into()))
        );
        // The terminal and the orchestrator do not share keys.
        assert!(!Scope::Terminal.overlaps(Scope::Orchestrator));
        assert!(Scope::Chat.overlaps(Scope::ProjectWindow));
    }

    #[test]
    fn a_moved_shortcut_frees_its_old_keys() {
        let mut overrides = Overrides::new();
        set(&mut overrides, CLOSE_PANE, &combo("ctrl-shift-w"));
        assert_eq!(effective(&overrides, CLOSE_PANE), "ctrl-shift-w");
        assert_eq!(check(&overrides, MISSION_CONTROL, &combo("ctrl-w")), Ok(()));
        assert!(matches!(
            check(&overrides, MISSION_CONTROL, &combo("ctrl-shift-w")),
            Err(Refusal::Conflict(_))
        ));
        // Back to the default: the entry goes.
        set(&mut overrides, CLOSE_PANE, &combo("ctrl-w"));
        assert!(overrides.is_empty());
    }

    #[test]
    fn keys_that_type_or_are_half_pressed_are_refused() {
        let none = Overrides::new();
        assert_eq!(check(&none, PALETTE, &combo("k")), Err(Refusal::TypesText));
        assert_eq!(check(&none, PALETTE, &combo("shift-k")), Err(Refusal::TypesText));
        assert_eq!(check(&none, PALETTE, &combo("enter")), Err(Refusal::TypesText));
        assert_eq!(check(&none, PALETTE, &combo("control")), Err(Refusal::Incomplete));
        assert_eq!(check(&none, PALETTE, &combo("f2")), Ok(()));
        assert_eq!(check(&none, PALETTE, &combo("alt-k")), Ok(()));
    }

    #[test]
    fn bad_saved_keys_fall_back_to_the_default() {
        let mut overrides = Overrides::new();
        overrides.insert(PALETTE.into(), "ctrl-a-b".into());
        assert_eq!(effective(&overrides, PALETTE), "ctrl-k");
        assert_eq!(effective(&Overrides::new(), "nothing"), "");
    }

    #[test]
    fn palette_hint_reads_the_active_keys() {
        let mut overrides = Overrides::new();
        set(&mut overrides, MISSION_CONTROL, &combo("ctrl-alt-m"));
        let active = ActiveShortcuts(overrides);
        assert_eq!(display(&active.keys(MISSION_CONTROL)), "Ctrl+Alt+M");
        assert!(active.matches(MISSION_CONTROL, &Keystroke::parse("ctrl-alt-m").unwrap()));
        assert!(!active.matches(MISSION_CONTROL, &Keystroke::parse("ctrl-shift-o").unwrap()));
    }
}
