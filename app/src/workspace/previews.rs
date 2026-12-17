//! What an agent made is shown where it runs: a game in the Game pane, a
//! phone app in the Mobile pane, an app with a game in it in both. Looked at
//! when a turn ends; a pane opens once for each folder, so one the user
//! closed stays closed until something new is made.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bhippi_protocol::ChatStatus;
use gpui::{AppContext as _, Context};

use super::{PaneTab, Workspace};

/// What a project folder holds that can be run in a pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Made {
    pub game: bool,
    pub app: bool,
}

impl Made {
    fn of(folder: &Path) -> Self {
        let games = bhippi_game::find::games(folder);
        Self {
            game: !games.is_empty(),
            app: bhippi_mobile::project_in(folder).is_some_and(|p| p.is_phone_app()),
        }
    }
}

/// The panes to open after a turn: `before` is what there was when it began
/// (`None`: not known), `used` whether the agent worked with that pane's
/// tools, `shown` whether the panes were opened for this folder already.
fn to_open(before: Option<Made>, now: Made, used: Made, shown: bool) -> Vec<PaneTab> {
    let new = |was: fn(&Made) -> bool| was(&now) && before.is_some_and(|b| !was(&b));
    let made = new(|m| m.game) || new(|m| m.app);
    let worked = (used.game && now.game) || (used.app && now.app);
    if !made && (shown || !worked) {
        return Vec::new();
    }
    let panes = [(now.game, PaneTab::Game), (now.app, PaneTab::Mobile)];
    panes.into_iter().filter(|(is, _)| *is).map(|(_, tab)| tab).collect()
}

#[derive(Default)]
pub(super) struct Previews {
    /// What each chat's folder held when its turn began.
    before: HashMap<String, Made>,
    /// The tools its agent used since.
    used: HashMap<String, Made>,
    /// Folders whose panes were opened.
    shown: HashSet<PathBuf>,
    /// Panes of chats that were not in front when their turn ended.
    due: HashMap<String, Vec<PaneTab>>,
}

impl Workspace {
    /// The agent of `chat` used a tool of the Game or the Mobile pane.
    pub(super) fn note_pane_tool(&mut self, chat: &str, tab: PaneTab) {
        let used = self.previews.used.entry(chat.to_string()).or_default();
        used.game |= tab == PaneTab::Game;
        used.app |= tab == PaneTab::Mobile;
    }

    /// A turn began or ended: the folder is looked at away from the
    /// interface, and what is new in it opens.
    pub(super) fn follow_previews(
        &mut self,
        chat: &str,
        before: ChatStatus,
        after: ChatStatus,
        cx: &mut Context<Self>,
    ) {
        let working =
            |s| matches!(s, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting);
        if working(before) == working(after) {
            return;
        }
        let Some(folder) = self.chat_folder(chat) else { return };
        let (chat, began) = (chat.to_string(), working(after));
        cx.spawn(async move |this, cx| {
            let at = folder.clone();
            let now = cx.background_spawn(async move { Made::of(&at) }).await;
            let _ = this.update(cx, |this, cx| {
                if began {
                    this.previews.before.insert(chat, now);
                    return;
                }
                let was = this.previews.before.remove(&chat);
                let used = this.previews.used.remove(&chat).unwrap_or_default();
                let shown = this.previews.shown.contains(&folder);
                let panes = to_open(was, now, used, shown);
                if panes.is_empty() {
                    return;
                }
                this.previews.shown.insert(folder);
                this.previews.due.insert(chat, panes);
                this.open_due_previews(cx);
            });
        })
        .detach();
    }

    /// Opens what waits for the chat in front. The panes show the project of
    /// that chat, so another chat's wait until it is.
    pub(super) fn open_due_previews(&mut self, cx: &mut Context<Self>) {
        let Some(panes) = self.focused_chat_id().and_then(|id| self.previews.due.remove(&id))
        else {
            return;
        };
        for tab in panes {
            if !self.panels.tools.contains(&tab) {
                self.panels.tools.push(tab);
            }
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_made_opens_where_it_runs() {
        let none = Made::default();
        let game = Made { game: true, app: false };
        let app = Made { game: false, app: true };
        let both = Made { game: true, app: true };
        use PaneTab::{Game, Mobile};
        assert_eq!(to_open(Some(none), game, none, false), vec![Game]);
        assert_eq!(to_open(Some(none), app, none, false), vec![Mobile]);
        assert_eq!(to_open(Some(none), both, none, false), vec![Game, Mobile]);
        // A game added to an app: both run from the folder now.
        assert_eq!(to_open(Some(app), both, none, true), vec![Game, Mobile]);
        // Worked on with the engine's tools: once, then the user's choice.
        assert_eq!(to_open(Some(game), game, game, false), vec![Game]);
        assert!(to_open(Some(game), game, game, true).is_empty());
        // Nothing to do with either, or nothing known of before.
        assert!(to_open(Some(game), game, none, false).is_empty());
        assert!(to_open(None, game, none, false).is_empty());
        assert!(to_open(Some(none), none, game, false).is_empty());
    }
}
