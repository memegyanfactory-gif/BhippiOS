//! Getting around with the keyboard: Tab goes to the next chat, and
//! Ctrl+Space fills the window with the panel under the pointer (as in
//! Maya), or brings the others back.

use super::panel_layout::Rect;
use super::*;

/// A panel's name and the middle of it in the window.
pub(crate) type PanelPlace = (String, (f32, f32));

/// What Tab goes through, as it is now.
struct Order {
    ids: Vec<String>,
    at: Option<usize>,
}

impl Order {
    fn step(&self, forward: bool) -> Option<&String> {
        let n = self.ids.len();
        let to = match self.at {
            Some(at) if forward => (at + 1) % n,
            Some(at) => (at + n - 1) % n,
            None if forward => 0,
            None => n.checked_sub(1)?,
        };
        self.ids.get(to).filter(|_| self.at != Some(to))
    }
}

/// The panel at `at`, a place on the panels laid out over `size`.
fn panel_at(layout: &[(PanelKey, Rect)], size: (f32, f32), at: (f32, f32)) -> Option<PanelKey> {
    let (x, y) = (at.0 / size.0.max(1.), at.1 / size.1.max(1.));
    let inside = |r: &Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.bottom();
    layout.iter().find(|(_, r)| inside(r)).map(|(k, _)| k.clone())
}

impl Workspace {
    /// With nothing focused no key works: the chat in front takes them, as
    /// when the app has just opened.
    pub(super) fn focus_something(&self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_some() || self.dialog_open() {
            return;
        }
        if self.tool_filled() {
            // The chats are not drawn, so they cannot take keys.
            let focus = self.filled_focus.clone();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&focus);
                }
            });
        } else if let Some(pane) = self.panes.get(self.focused) {
            let view = pane.view.clone();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    view.update(cx, |view, cx| view.focus_input(window, cx));
                }
            });
        }
    }

    /// What was focused is gone (a panel was folded, a menu closed): the
    /// panel being worked in gets the keys, so shortcuts go on working.
    pub(super) fn focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open() {
            return;
        }
        let key = self.filled().or_else(|| self.under_pointer(window));
        match (key, &self.game) {
            (Some(PanelKey::Tool(PaneTab::Game)), Some(pane)) => pane.read(cx).take_keys(window),
            (Some(PanelKey::Tool(PaneTab::Video)), _) => self.video_takes_keys(cx),
            _ => {
                window.blur();
                self.focus_something(window, cx);
            }
        }
    }

    fn under_pointer(&self, window: &Window) -> Option<PanelKey> {
        let mouse = window.mouse_position();
        let (ox, oy) = self.panels.origin.get();
        let (w, h) = self.panels.surface_size();
        let at = (f32::from(mouse.x) - ox, f32::from(mouse.y) - oy + self.panels.scroll_y.get());
        panel_at(&self.target_layout().0, (w, h * self.surface_scale()), at)
    }

    fn dialog_open(&self) -> bool {
        self.handoff.is_some()
            || self.remove_worktree.is_some()
            || self.is_bypass_confirm_open()
            || self.subchat.is_some()
            || self.delete_chat.is_some()
            || self.missing.open.is_some()
    }

    // ------------------------------------------------------- fill the window

    /// The panel that has the window to itself, while it is there.
    pub(super) fn filled(&self) -> Option<PanelKey> {
        self.filled.clone().filter(|k| self.panel_keys().contains(k))
    }

    pub(super) fn tool_filled(&self) -> bool {
        matches!(self.filled(), Some(PanelKey::Tool(_)))
    }

    pub(super) fn set_filled(&mut self, key: Option<PanelKey>, cx: &mut Context<Self>) {
        if self.filled == key {
            return;
        }
        let game = PanelKey::Tool(PaneTab::Game);
        let full = key.as_ref() == Some(&game);
        if full != (self.filled.as_ref() == Some(&game))
            && let Some(pane) = &self.game
        {
            pane.update(cx, |pane, cx| pane.set_full(full, cx));
        }
        if let Some(key @ PanelKey::Tool(_)) = &key {
            self.panels.focus = Some(key.clone());
        }
        self.filled = key;
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// A chat was opened: it takes the window over from another chat, and
    /// ends a tool's having it.
    pub(super) fn keep_filled(&mut self, cx: &mut Context<Self>) {
        let key = match &self.filled {
            Some(PanelKey::Chat(_)) => self.panes.get(self.focused).map(|p| PanelKey::Chat(p.uid)),
            _ => None,
        };
        self.set_filled(key, cx);
    }

    pub fn fill_panel(&mut self, _: &FillPanel, window: &mut Window, cx: &mut Context<Self>) {
        if self.filled().is_some() {
            return self.set_filled(None, cx);
        }
        let key = self.under_pointer(window).or_else(|| self.focused_panel());
        if let Some(PanelKey::Chat(uid)) = &key
            && let Some(ix) = self.panes.iter().position(|p| p.uid == *uid)
            && ix != self.focused
        {
            self.focus_pane(ix, window, cx);
        }
        self.set_filled(key, cx);
    }

    /// The smoke run's look at the panels: each one's name and the middle of
    /// it in the window, the panel with the window to itself, and the chat
    /// in front.
    pub(crate) fn smoke_panels(&self) -> (Vec<PanelPlace>, Option<String>, String) {
        let (ox, oy) = self.panels.origin.get();
        let (w, h) = self.panels.surface_size();
        let h = h * self.surface_scale();
        let top = oy - self.panels.scroll_y.get();
        let places = self.target_layout().0.into_iter().map(|(key, r)| {
            (format!("{key:?}"), (ox + (r.x + r.w / 2.) * w, top + (r.y + r.h / 2.) * h))
        });
        let filled = self.filled().map(|k| format!("{k:?}"));
        (places.collect(), filled, self.focused_chat_id().unwrap_or_default())
    }

    // -------------------------------------------------------------- Tab

    /// With several chats on screen, those; else the project's chats as the
    /// sidebar lists them.
    fn chat_order(&self) -> Order {
        let focused = self.focused_chat_id();
        let ids: Vec<String> = if self.panes.len() > 1 {
            self.panes.iter().map(|p| p.chat_id.clone()).collect()
        } else {
            let project = focused
                .as_ref()
                .and_then(|id| self.chats.iter().find(|c| &c.id == id))
                .map(|c| c.project_id.clone())
                .or_else(|| self.panel_project_id());
            let chats: Vec<&Chat> =
                self.chats.iter().filter(|c| Some(&c.project_id) == project.as_ref()).collect();
            let open = |id: &str| self.folds.get(id).is_none_or(|f| f.open);
            tree::visible(&tree::tree_rows(&chats), open)
                .iter()
                .map(|r| r.chat.id.clone())
                .collect()
        };
        let at = ids.iter().position(|id| Some(id) == focused.as_ref());
        Order { ids, at }
    }

    pub fn next_chat(&mut self, _: &NextChat, window: &mut Window, cx: &mut Context<Self>) {
        self.step_chat(true, window, cx);
    }

    pub fn previous_chat(&mut self, _: &PreviousChat, window: &mut Window, cx: &mut Context<Self>) {
        self.step_chat(false, window, cx);
    }

    fn step_chat(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A dialog or a chat's open menu keeps Tab for its own controls.
        let menu = self.panes.get(self.focused).is_some_and(|p| p.view.read(cx).has_popup());
        if menu || self.dialog_open() || self.tool_filled() {
            return cx.propagate();
        }
        if let Some(id) = self.chat_order().step(forward).cloned() {
            self.open_chat(&id, OpenMode::Replace, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_round_the_chats() {
        let order = |at| Order { ids: ["a", "b", "c"].map(String::from).to_vec(), at };
        let to = |at, forward| order(at).step(forward).cloned();
        assert_eq!(to(Some(0), true).as_deref(), Some("b"));
        assert_eq!(to(Some(2), true).as_deref(), Some("a"));
        assert_eq!(to(Some(0), false).as_deref(), Some("c"));
        assert_eq!(to(None, true).as_deref(), Some("a"));
        assert_eq!(to(None, false).as_deref(), Some("c"));
        // One chat, or none: there is nowhere to go.
        assert_eq!(Order { ids: vec!["a".into()], at: Some(0) }.step(true), None);
        assert_eq!(Order { ids: Vec::new(), at: None }.step(true), None);
        assert_eq!(Order { ids: Vec::new(), at: None }.step(false), None);
    }

    #[test]
    fn the_panel_under_the_pointer_is_found() {
        let half = |x| Rect { x, y: 0., w: 0.5, h: 1. };
        let game = PanelKey::Tool(PaneTab::Game);
        let layout = [(PanelKey::Chat(1), half(0.)), (game.clone(), half(0.5))];
        let at = |x, y| panel_at(&layout, (1000., 600.), (x, y));
        assert_eq!(at(100., 300.), Some(PanelKey::Chat(1)));
        assert_eq!(at(700., 10.), Some(game));
        assert_eq!(at(-5., 10.), None);
        assert_eq!(at(700., 700.), None);
    }
}
