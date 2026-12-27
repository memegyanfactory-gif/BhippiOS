//! Every empty state the app shows, in one place: which one a pane is in
//! (pure, tested), its words (short, sentence case), its picture (one made
//! of squares where a whole pane is empty, else a line icon) and its one
//! action. Drawn with [`bhippi_ui::empty::empty_view`] so they all look the
//! same; a project's narrow card has a smaller one ([`no_chats`]).

use bhippi_ui::empty::{EmptyVisual, Picture, empty_view, picture};
use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::theme::{BUTTON_H, SPACE_2XL, SPACE_LG, SPACE_XL, TEXT_UI, Theme};
use gpui::{AnyElement, App, ClickEvent, SharedString, Window, div, prelude::*, px};

use crate::workspace::start::primary_button;

/// The places that can be empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmptyKind {
    /// The Editor with no file open.
    NoFileOpen,
    /// The Editor on a folder with no files in it.
    NoFiles,
    /// The Git panel on a clean working tree.
    NoChanges,
    /// Background tasks with nothing running or finished.
    NoTasks,
    /// Usage before any chat finished a turn.
    NoUsage,
    /// Mission Control with no chats anywhere.
    NoMission,
    /// The browser with every tab closed.
    NoTabs,
    /// The browser on a blank tab of the user's.
    BlankTab,
    /// A search (the command palette, the sidebar's chat search)
    /// that found nothing.
    NoResults,
}

/// The picture above an empty state's title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// One made of squares, for a whole empty pane.
    Squares(Picture),
    /// A line icon, for small and plain places.
    Glyph(Icon),
}

/// An empty state's picture, words and action label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyCopy {
    pub art: Art,
    pub title: &'static str,
    pub detail: &'static str,
    pub action: &'static str,
}

impl EmptyKind {
    #[cfg(test)]
    pub const ALL: [Self; 9] = [
        Self::NoFileOpen,
        Self::NoFiles,
        Self::NoChanges,
        Self::NoTasks,
        Self::NoUsage,
        Self::NoMission,
        Self::NoTabs,
        Self::BlankTab,
        Self::NoResults,
    ];

    /// A stable name for element ids.
    pub const fn key(self) -> &'static str {
        match self {
            Self::NoFileOpen => "no-file-open",
            Self::NoFiles => "no-files",
            Self::NoChanges => "no-changes",
            Self::NoTasks => "no-tasks",
            Self::NoUsage => "no-usage",
            Self::NoMission => "no-mission",
            Self::NoTabs => "no-tabs",
            Self::BlankTab => "blank-tab",
            Self::NoResults => "no-results",
        }
    }

    pub const fn copy(self) -> EmptyCopy {
        let (art, title, detail, action) = match self {
            Self::NoFileOpen => (
                Art::Squares(Picture::Folder),
                "No file open",
                "Pick a file in the tree to read it here.",
                "Show in Explorer",
            ),
            Self::NoFiles => (
                Art::Squares(Picture::Folder),
                "No files yet",
                "This folder is empty.",
                "Show in Explorer",
            ),
            Self::NoChanges => (
                Art::Glyph(Icon::CircleCheck),
                "No changes yet",
                "Edits in this folder show up here.",
                "Refresh",
            ),
            Self::NoTasks => (
                Art::Glyph(Icon::ListTodo),
                "Nothing running",
                "Commands and subagents an agent starts show up here.",
                "Open terminal",
            ),
            Self::NoUsage => (
                Art::Glyph(Icon::Gauge),
                "No usage yet",
                "Tokens and costs show up here as chats finish turns.",
                "Open providers",
            ),
            Self::NoMission => (
                Art::Squares(Picture::Tiles),
                "No chats yet",
                "Chats from every project show up here.",
                "New chat",
            ),
            Self::NoTabs => (
                Art::Glyph(Icon::Globe),
                "No tabs open",
                "Open a tab, or ask an agent to open a site.",
                "New tab",
            ),
            Self::BlankTab => (
                Art::Glyph(Icon::Globe),
                "Blank tab",
                "Type an address or a search above.",
                "Type an address",
            ),
            Self::NoResults => {
                (Art::Glyph(Icon::Search), "No results", "Try other words.", "Clear search")
            }
        };
        EmptyCopy { art, title, detail, action }
    }
}

/// The Editor's empty state: the folder has no files, or no file is open.
pub fn files_empty(folder_listed_empty: bool) -> EmptyKind {
    if folder_listed_empty { EmptyKind::NoFiles } else { EmptyKind::NoFileOpen }
}

/// The browser's content area: no tab, a blank tab of the user's (an
/// agent's blank tab is about to load its page, so it stays), or a page.
/// `busy`: the tab is loading or has a failure or error to show.
pub fn browser_empty(tab_url: Option<&str>, users_tab: bool, busy: bool) -> Option<EmptyKind> {
    match tab_url {
        None => Some(EmptyKind::NoTabs),
        Some(url) if url == bhippi_browser::BLANK && users_tab && !busy => {
            Some(EmptyKind::BlankTab)
        }
        Some(_) => None,
    }
}

fn visual(art: Art) -> EmptyVisual {
    match art {
        Art::Squares(picture) => EmptyVisual::Picture(picture),
        Art::Glyph(glyph) => EmptyVisual::Icon(glyph),
    }
}

/// A project without chats, in its narrow card: a bubble, three words and
/// the way to the first chat.
pub fn no_chats(
    theme: &Theme,
    on_new: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .gap(px(SPACE_LG))
        .pt(px(SPACE_2XL))
        .pb(px(SPACE_XL))
        .child(picture(Picture::Chat, theme))
        .child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child("No chats yet"))
        .child(
            primary_button("empty-no-chats", Icon::Plus, "New chat", BUTTON_H, theme)
                .on_click(on_new),
        )
        .into_any_element()
}

/// Draws `kind` with its action calling `on_action`.
pub fn render(
    kind: EmptyKind,
    theme: &Theme,
    on_action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    render_with(kind, None, theme, on_action)
}

/// The same with another explanation line (a search's query, say).
pub fn render_with(
    kind: EmptyKind,
    detail: Option<String>,
    theme: &Theme,
    on_action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let copy = kind.copy();
    let id = SharedString::from(format!("empty-{}", kind.key()));
    let action = kit::outline_button(id, None, copy.action, theme).on_click(on_action);
    let detail = detail.unwrap_or_else(|| copy.detail.to_string());
    empty_view(visual(copy.art), copy.title, &detail, Some(action.into_any_element()), theme)
}

/// Agents whose work shows in Background tasks: every built-in one. Claude
/// Code (subagents, background commands), Codex (sub-agent threads, the
/// commands it runs) and ACP agents (the commands they run). Only unknown
/// custom agents may report nothing.
pub fn reports_tasks(agent_id: &str) -> bool {
    matches!(
        agent_id,
        "claude"
            | "codex"
            | "antigravity"
            | "opencode"
            | "grok"
            | "kimi"
            | "gemini"
            | crate::workspace::DEMO_AGENT
    )
}

/// The Background tasks empty state's explanation for a chat's agent:
/// `None` (the usual words) when the agent reports tasks, else that this
/// agent does not.
pub fn tasks_detail(agent_id: &str, agent_name: &str) -> Option<String> {
    (!reports_tasks(agent_id)).then(|| {
        format!(
            "Not reported by {agent_name}. Its subagents and background commands are not shared."
        )
    })
}

/// "Nothing matches “query”." for a search that found nothing.
pub fn no_results_detail(query: &str) -> String {
    format!("Nothing matches \u{201c}{}\u{201d}.", query.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_empty_state_has_short_sentence_case_copy_and_one_action() {
        let mut keys = std::collections::HashSet::new();
        for kind in EmptyKind::ALL {
            let copy = kind.copy();
            assert!(keys.insert(kind.key()), "{kind:?}: key used twice");
            for (what, text) in [("title", copy.title), ("action", copy.action)] {
                assert!(!text.is_empty(), "{kind:?}: no {what}");
                assert!(text.len() <= 24, "{kind:?}: {what} too long: {text}");
                assert!(!text.ends_with('.'), "{kind:?}: {what} ends with a full stop");
                let first = text.chars().next().unwrap();
                assert!(first.is_uppercase(), "{kind:?}: {what} starts lower case");
                // Sentence case: no capital after the first word, except
                // proper names.
                for word in text.split_whitespace().skip(1) {
                    let proper = ["Explorer"].contains(&word);
                    assert!(
                        proper || !word.starts_with(char::is_uppercase),
                        "{kind:?}: {what} is not sentence case: {text}"
                    );
                }
            }
            assert!(copy.detail.ends_with('.'), "{kind:?}: detail is not a sentence");
            assert!(copy.detail.len() <= 60, "{kind:?}: detail too long: {}", copy.detail);
        }
    }

    #[test]
    fn the_pictures_fit_their_places() {
        // One made of squares where a whole pane is empty; line icons for
        // tool panels and searches. (No project and no panels have their
        // own start screen: `workspace/start.rs`.)
        assert_eq!(EmptyKind::NoMission.copy().art, Art::Squares(Picture::Tiles));
        assert!(matches!(EmptyKind::NoResults.copy().art, Art::Glyph(_)));
        assert_eq!(EmptyKind::NoChanges.copy().title, "No changes yet");
    }

    #[test]
    fn panes_pick_the_right_empty_state() {
        assert_eq!(files_empty(true), EmptyKind::NoFiles);
        assert_eq!(files_empty(false), EmptyKind::NoFileOpen);

        let blank = bhippi_browser::BLANK;
        assert_eq!(browser_empty(None, true, false), Some(EmptyKind::NoTabs));
        assert_eq!(browser_empty(Some(blank), true, false), Some(EmptyKind::BlankTab));
        // An agent's blank tab is about to load; a loading tab shows the page.
        assert_eq!(browser_empty(Some(blank), false, false), None);
        assert_eq!(browser_empty(Some(blank), true, true), None);
        assert_eq!(browser_empty(Some("https://docs.rs/"), true, false), None);
    }

    #[test]
    fn searches_say_what_found_nothing() {
        assert_eq!(no_results_detail(" mer "), "Nothing matches \u{201c}mer\u{201d}.");
    }

    #[test]
    fn built_in_agents_report_tasks_and_unknown_ones_say_not() {
        assert_eq!(tasks_detail("claude", "Claude Code"), None);
        assert_eq!(tasks_detail("codex", "Codex"), None);
        assert_eq!(tasks_detail("antigravity", "Antigravity"), None);
        assert_eq!(tasks_detail("gemini", "Gemini"), None);
        let custom = tasks_detail("my-agent", "My agent").unwrap();
        assert!(custom.starts_with("Not reported by My agent."), "{custom}");
    }
}
