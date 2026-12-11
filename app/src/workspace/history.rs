//! The top bar's back and forward (the chats opened before and after the
//! one on screen) and its two layout modes (one chat, or several tiled).

use gpui::{Context, Window};

use super::{AUTO_PANES, OpenMode, Workspace};

/// Most chats remembered behind (and ahead of) the current one.
const MAX_HISTORY: usize = 50;

/// The chats opened one after another, like a browser's history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavHistory {
    back: Vec<String>,
    forward: Vec<String>,
    current: Option<String>,
}

impl NavHistory {
    /// `chat_id` came on screen: the one before goes on the back stack and
    /// the forward stack is dropped (unless it is already the current one).
    pub fn visit(&mut self, chat_id: &str) {
        if self.current.as_deref() == Some(chat_id) {
            return;
        }
        if let Some(previous) = self.current.replace(chat_id.to_string()) {
            self.back.push(previous);
            if self.back.len() > MAX_HISTORY {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }

    /// Steps back to the latest earlier chat that still `exists`.
    pub fn back(&mut self, exists: impl Fn(&str) -> bool) -> Option<String> {
        while let Some(previous) = self.back.pop() {
            if exists(&previous) {
                if let Some(current) = self.current.replace(previous.clone()) {
                    self.forward.push(current);
                }
                return Some(previous);
            }
        }
        None
    }

    /// Steps forward again to the next chat that still `exists`.
    pub fn forward(&mut self, exists: impl Fn(&str) -> bool) -> Option<String> {
        while let Some(next) = self.forward.pop() {
            if exists(&next) {
                if let Some(current) = self.current.replace(next.clone()) {
                    self.back.push(current);
                }
                return Some(next);
            }
        }
        None
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// The chats opened so far, the latest first.
    pub fn recent(&self) -> Vec<&str> {
        self.current.iter().chain(self.back.iter().rev()).map(String::as_str).collect()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

/// The layouts the top bar's layout menu offers: one chat, or several
/// tiled side by side ("Multi-chat").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    /// The focused chat alone (with its tools).
    Single,
    /// Every open chat tiled to fit the screen, scrolling past that.
    Multi,
}

impl LayoutPreset {
    pub const ALL: [Self; 2] = [Self::Single, Self::Multi];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Single => "One chat",
            Self::Multi => "Multi-chat",
        }
    }

    pub const fn detail(self) -> &'static str {
        match self {
            Self::Single => "The focused chat, with its tools",
            Self::Multi => {
                "Every chat you open, tiled to fit the screen; past that they scroll (Alt+wheel)"
            }
        }
    }

    pub const fn icon(self) -> bhippi_ui::icons::Icon {
        use bhippi_ui::icons::Icon;
        match self {
            Self::Single => Icon::Square,
            Self::Multi => Icon::Grid,
        }
    }

    /// The most chats it opens by itself (the user may open more).
    pub const fn panes(self) -> usize {
        match self {
            Self::Single => 1,
            Self::Multi => AUTO_PANES,
        }
    }

    /// The preset that matches `panes` chats on screen.
    pub fn of(panes: usize) -> Self {
        if panes <= 1 { Self::Single } else { Self::Multi }
    }
}

/// The chats a preset shows: the focused one first, then the others
/// already on screen; Multi-chat adds the `working` chats, then the most
/// `recent` ones (newest first) until at least two show, up to
/// [`AUTO_PANES`] (Multi-chat never closes chats the user opened beyond it).
pub fn layout_chats(
    preset: LayoutPreset,
    focused: Option<&str>,
    on_screen: &[String],
    working: &[String],
    recent: &[String],
) -> Vec<String> {
    let multi = preset == LayoutPreset::Multi;
    // Multi-chat keeps every chat already on screen, however many.
    let cap = if multi { preset.panes().max(on_screen.len()) } else { preset.panes() };
    let mut chosen: Vec<String> = Vec::new();
    let take = |id: &str, chosen: &mut Vec<String>, cap: usize| {
        if chosen.len() < cap && !chosen.iter().any(|c| c == id) {
            chosen.push(id.to_string());
        }
    };
    for id in focused.into_iter() {
        take(id, &mut chosen, cap);
    }
    let working: &[String] = if multi { working } else { &[] };
    for id in on_screen.iter().chain(working) {
        take(id, &mut chosen, cap);
    }
    let floor = if multi { 2 } else { 1 };
    for id in recent {
        take(id, &mut chosen, floor.min(cap));
    }
    chosen
}

impl Workspace {
    /// Records the focused chat in the back/forward history.
    pub(super) fn note_visit(&mut self) {
        if !self.navigating
            && let Some(id) = self.focused_chat_id()
        {
            self.history.visit(&id);
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    /// Opens the chat that was on screen before this one.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chats = &self.chats;
        let target = self.history.back(|id| chats.iter().any(|c| c.id == id));
        self.open_from_history(target, window, cx);
    }

    /// Opens the chat that was on screen after this one (after going back).
    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chats = &self.chats;
        let target = self.history.forward(|id| chats.iter().any(|c| c.id == id));
        self.open_from_history(target, window, cx);
    }

    fn open_from_history(
        &mut self,
        target: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = target {
            self.navigating = true;
            self.open_chat(&id, OpenMode::Replace, window, cx);
            self.navigating = false;
        }
        cx.notify();
    }

    /// The preset that matches the chats on screen.
    pub fn layout_preset(&self) -> LayoutPreset {
        LayoutPreset::of(self.panes.len())
    }

    /// Shows the chats `preset` asks for: closes the extra panes, or opens
    /// the working (then most recent) chats beside the focused one, tiled
    /// automatically.
    pub fn apply_layout(
        &mut self,
        preset: LayoutPreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_layout_mode(preset == LayoutPreset::Multi);
        self.clear_dock();
        let focused = self.focused_chat_id();
        let on_screen: Vec<String> = self.panes.iter().map(|p| p.chat_id.clone()).collect();
        let mut recent: Vec<&bhippi_protocol::Chat> = self.chats.iter().collect();
        recent.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
        let working: Vec<String> = recent
            .iter()
            .filter(|c| {
                matches!(
                    self.chat_dot(c),
                    bhippi_ui::status::Dot::Working | bhippi_ui::status::Dot::Waiting
                )
            })
            .map(|c| c.id.clone())
            .collect();
        let recent: Vec<String> = recent.into_iter().map(|c| c.id.clone()).collect();
        let wanted = layout_chats(preset, focused.as_deref(), &on_screen, &working, &recent);

        // Close the panes that are not wanted (the last pane always stays).
        while let Some(ix) = self.panes.iter().position(|p| !wanted.contains(&p.chat_id)) {
            if self.panes.len() <= 1 {
                break;
            }
            self.close_pane(ix, window, cx);
        }
        // Open the rest beside the others, then give focus back.
        self.navigating = true;
        for id in &wanted {
            if !self.panes.iter().any(|p| &p.chat_id == id) {
                self.open_chat(id, OpenMode::Split, window, cx);
            }
        }
        if let Some(focused) = focused
            && let Some(ix) = self.panes.iter().position(|p| p.chat_id == focused)
        {
            self.focus_pane(ix, window, cx);
        }
        self.navigating = false;
        self.refresh_pane_headers(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exists(_: &str) -> bool {
        true
    }

    #[test]
    fn back_and_forward_walk_the_visits() {
        let mut h = NavHistory::default();
        assert!(!h.can_go_back() && !h.can_go_forward());
        for id in ["a", "b", "c"] {
            h.visit(id);
        }
        // Visiting the current chat again changes nothing.
        h.visit("c");
        assert_eq!(h.back(exists).as_deref(), Some("b"));
        assert_eq!(h.back(exists).as_deref(), Some("a"));
        assert_eq!(h.back(exists), None);
        assert!(h.can_go_forward());
        assert_eq!(h.forward(exists).as_deref(), Some("b"));
        // A new visit drops what was ahead.
        h.visit("d");
        assert!(!h.can_go_forward());
        assert_eq!(h.back(exists).as_deref(), Some("b"));
    }

    #[test]
    fn archived_chats_are_skipped() {
        let mut h = NavHistory::default();
        for id in ["a", "gone", "c"] {
            h.visit(id);
        }
        assert_eq!(h.back(|id| id != "gone").as_deref(), Some("a"));
        assert_eq!(h.forward(|id| id != "gone").as_deref(), Some("c"));
    }

    #[test]
    fn history_is_bounded() {
        let mut h = NavHistory::default();
        for i in 0..(MAX_HISTORY + 20) {
            h.visit(&i.to_string());
        }
        let mut steps = 0;
        while h.back(exists).is_some() {
            steps += 1;
        }
        assert_eq!(steps, MAX_HISTORY);
    }

    #[test]
    fn presets_keep_the_focused_chat_and_fill_with_recent_ones() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let recent = s(&["r1", "f", "r2", "r3", "r4"]);
        let none: Vec<String> = Vec::new();
        let single =
            layout_chats(LayoutPreset::Single, Some("f"), &s(&["x", "f"]), &s(&["w"]), &recent);
        assert_eq!(single, ["f"]);
        // Multi-chat: on screen, then working, then recent only to reach two.
        let working = s(&["w1", "w2", "w3"]);
        let multi =
            layout_chats(LayoutPreset::Multi, Some("f"), &s(&["x", "f"]), &working, &recent);
        assert_eq!(multi, ["f", "x", "w1", "w2"]);
        let multi = layout_chats(LayoutPreset::Multi, Some("f"), &s(&["f"]), &none, &recent);
        assert_eq!(multi, ["f", "r1"]);
        let multi = layout_chats(LayoutPreset::Multi, Some("f"), &s(&["f"]), &s(&["w"]), &recent);
        assert_eq!(multi, ["f", "w"]);
        // Seven on screen (opened by the user): Multi-chat keeps them all.
        let seven = s(&["f", "a", "b", "c", "d", "e", "g"]);
        let multi = layout_chats(LayoutPreset::Multi, Some("f"), &seven, &working, &recent);
        assert_eq!(multi, seven);
        // Fewer chats than wanted: all of them.
        assert_eq!(layout_chats(LayoutPreset::Multi, None, &[], &none, &s(&["a"])), ["a"]);
        assert_eq!(LayoutPreset::of(3), LayoutPreset::Multi);
        assert_eq!(LayoutPreset::of(1), LayoutPreset::Single);
    }
}
