//! Which chat is on screen for which project: picking a project shows one of
//! its chats, the project panel follows the focused pane, and every pane is
//! one chat (its header, transcript and composer all come from the pane's
//! chat id). [`pane_faults`] is the rule in checkable form.

use gpui::{Context, Window};

use super::{OpenMode, Workspace};

/// A chat as selection sees it: (id, project id, last used).
pub(super) type ChatRef<'a> = (&'a str, &'a str, i64);

/// The chat a project shows when the user picks it: the focused pane's chat
/// if it is the project's, else one of its chats already on screen, else
/// the one opened last, else its most recently used. `None`: it has no chat.
pub(super) fn chat_for_project<'a>(
    chats: &[ChatRef<'a>],
    project_id: &str,
    open: &[&str],
    focused: Option<&str>,
    visited: &[&str],
) -> Option<&'a str> {
    let own = |id: &str| chats.iter().find(|(c, p, _)| *c == id && *p == project_id).map(|c| c.0);
    focused
        .and_then(own)
        .or_else(|| open.iter().find_map(|id| own(id)))
        .or_else(|| visited.iter().find_map(|id| own(id)))
        .or_else(|| {
            chats.iter().filter(|(_, p, _)| *p == project_id).max_by_key(|c| c.2).map(|c| c.0)
        })
}

/// What is wrong with the panes, in words (empty: nothing). `panes`: each
/// pane's (uid, chat id), left to right; `panel`: the project the project
/// panel shows.
pub(super) fn pane_faults(
    chats: &[ChatRef<'_>],
    panes: &[(u64, &str)],
    focused: usize,
    panel: Option<&str>,
) -> Vec<String> {
    let mut faults = Vec::new();
    for (ix, (uid, chat)) in panes.iter().enumerate() {
        if !chats.iter().any(|c| c.0 == *chat) {
            faults.push(format!("pane {ix} shows a chat that does not exist"));
        }
        if panes[..ix].iter().any(|(other, _)| other == uid) {
            faults.push(format!("pane {ix} shares its panel with another pane"));
        }
        if panes[..ix].iter().any(|(_, other)| other == chat) {
            faults.push(format!("pane {ix} shows a chat that is already on screen"));
        }
    }
    if !panes.is_empty() && focused >= panes.len() {
        faults.push("the focused pane does not exist".into());
    }
    // The panel's project has a chat, yet the focused pane shows another
    // project's (an empty project has nothing to show).
    let focused_project =
        panes.get(focused).and_then(|(_, chat)| chats.iter().find(|c| c.0 == *chat)).map(|c| c.1);
    if let (Some(panel), Some(shown)) = (panel, focused_project)
        && panel != shown
        && chats.iter().any(|c| c.1 == panel)
    {
        faults
            .push("the focused pane shows a chat of another project than the selected one".into());
    }
    faults
}

impl Workspace {
    fn chat_refs(&self) -> Vec<ChatRef<'_>> {
        self.chats.iter().map(|c| (c.id.as_str(), c.project_id.as_str(), c.updated_at)).collect()
    }

    /// A click on a project's tile or row: the panel shows the project and
    /// the focused pane one of its chats (see [`chat_for_project`]). A
    /// project without chats only shows in the panel, with its New chat row.
    pub fn pick_project(&mut self, project_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.select_project(project_id, cx);
        let open: Vec<&str> = self.panes.iter().map(|p| p.chat_id.as_str()).collect();
        let focused = self.panes.get(self.focused).map(|p| p.chat_id.as_str());
        let visited = self.history.recent();
        let chat = chat_for_project(&self.chat_refs(), project_id, &open, focused, &visited)
            .map(str::to_string);
        if let Some(chat) = chat {
            self.open_chat(&chat, OpenMode::Replace, window, cx);
        }
    }

    /// The project panel follows the focused pane's project.
    pub(super) fn panel_follows_focus(&mut self, cx: &mut Context<Self>) {
        if let Some(project) = self.focused_project_id() {
            self.show_in_panel(&project, cx);
        }
    }

    /// What is wrong with the panes right now (empty: nothing); the smoke
    /// run fails on any.
    pub fn pane_faults(&self) -> Vec<String> {
        let panes: Vec<(u64, &str)> =
            self.panes.iter().map(|p| (p.uid, p.chat_id.as_str())).collect();
        let panel = self.panel_project_id();
        pane_faults(&self.chat_refs(), &panes, self.focused, panel.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHATS: [ChatRef<'static>; 5] =
        [("a1", "A", 10), ("a2", "A", 30), ("a3", "A", 20), ("b1", "B", 40), ("b2", "B", 5)];

    #[test]
    fn a_picked_project_always_shows_one_of_its_own_chats() {
        let ids: Vec<&str> = CHATS.iter().map(|c| c.0).collect();
        // Every project, with every chat focused, every pair on screen and
        // every chat as the last one visited.
        for project in ["A", "B"] {
            for focused in ids.iter().map(|id| Some(*id)).chain([None]) {
                for first in &ids {
                    for second in &ids {
                        for visited in &ids {
                            let open = [*first, *second];
                            let got =
                                chat_for_project(&CHATS, project, &open, focused, &[*visited]);
                            let chat = got.expect("both projects have chats");
                            let owner = CHATS.iter().find(|c| c.0 == chat).unwrap().1;
                            assert_eq!(owner, project, "{project} {focused:?} {open:?}");
                        }
                    }
                }
            }
        }
        assert_eq!(chat_for_project(&CHATS, "C", &["a1"], Some("a1"), &["b1"]), None);
    }

    #[test]
    fn the_chat_on_screen_wins_then_the_last_opened_then_the_latest() {
        // The focused pane already shows the project: nothing moves.
        assert_eq!(chat_for_project(&CHATS, "A", &["b1", "a1"], Some("a1"), &["a3"]), Some("a1"));
        // Another pane shows it: that pane gets the focus.
        assert_eq!(chat_for_project(&CHATS, "A", &["b1", "a3"], Some("b1"), &["a1"]), Some("a3"));
        // Not on screen: the one opened last, else the most recently used.
        assert_eq!(chat_for_project(&CHATS, "A", &["b1"], Some("b1"), &["b2", "a1"]), Some("a1"));
        assert_eq!(chat_for_project(&CHATS, "A", &["b1"], Some("b1"), &[]), Some("a2"));
        // A visited chat that is gone (archived) is passed over.
        assert_eq!(chat_for_project(&CHATS, "B", &[], None, &["gone", "b2"]), Some("b2"));
    }

    #[test]
    fn pane_faults_name_what_is_wrong() {
        assert!(pane_faults(&CHATS, &[(1, "a1"), (2, "b1")], 0, Some("A")).is_empty());
        assert!(pane_faults(&CHATS, &[], 0, None).is_empty());
        // An empty project in the panel has no chat to show.
        assert!(pane_faults(&CHATS, &[(1, "a1")], 0, Some("C")).is_empty());
        let wrong_project = pane_faults(&CHATS, &[(1, "a1"), (2, "b1")], 1, Some("A"));
        assert_eq!(wrong_project.len(), 1, "{wrong_project:?}");
        assert!(wrong_project[0].contains("another project"));
        assert_eq!(pane_faults(&CHATS, &[(1, "a1"), (1, "a2")], 0, None).len(), 1);
        assert_eq!(pane_faults(&CHATS, &[(1, "a1"), (2, "a1")], 0, None).len(), 1);
        assert_eq!(pane_faults(&CHATS, &[(1, "nope")], 0, None).len(), 1);
        assert_eq!(pane_faults(&CHATS, &[(1, "a1")], 3, None).len(), 1);
    }
}
