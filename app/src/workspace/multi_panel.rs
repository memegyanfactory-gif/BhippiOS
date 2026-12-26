//! The chats under each project's row in the labelled column. Within a
//! project the chats on screen and the busy ones (working, waiting, finished
//! unseen, failed) come first; idle ones fold under an "N more" row. While
//! searching, every chat that matches shows. A click on a chat shows it (in
//! Multi-chat as a pane beside the others) and puts the cursor in its
//! composer; rows drag onto panes to dock them; a right-click opens the
//! chat's menu. (The separate "Working projects" panel beside the icon rail
//! was removed on 2026-12-10, the project panel beside this column on
//! 2026-12-26.)

use bhippi_protocol::Chat;
use bhippi_ui::dock_drag::{ChatDrag, DragGhost};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON_XS, PROJECT_TILE, RADIUS, SIDEBAR_ROW_H, SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS,
    TEXT_META, TEXT_UI, Theme, with_alpha,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px,
};

use super::Workspace;
use super::sidebar::sidebar_text;

/// Height of a chat row in the list.
const ROW_H: f32 = SIDEBAR_ROW_H - 4.;
/// The box a chat's menu hangs from, as big as the ⋯ of a tree's row.
const MENU_ANCHOR: f32 = 20.;

/// How a chat ranks in the list: on screen, working, waiting, needing a
/// look (finished unseen, failed), idle.
pub fn rank(on_screen: bool, dot: Dot) -> u8 {
    if on_screen {
        return 0;
    }
    match dot {
        Dot::Working => 1,
        Dot::Waiting => 2,
        Dot::Done | Dot::Failed => 3,
        Dot::Idle => 4,
    }
}

/// One project in the list: its busy chats (best rank first) and its idle
/// ones (folded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectChats {
    pub project_id: String,
    pub active: Vec<String>,
    pub idle: Vec<String>,
}

/// The list: `projects` in order, each with its `chats` (`(chat, project,
/// rank)`); projects with nothing busy are left out, except `shown` (the
/// project picked in the nav column).
pub fn multi_list(
    projects: &[String],
    chats: &[(String, String, u8)],
    shown: Option<&str>,
) -> Vec<ProjectChats> {
    projects
        .iter()
        .filter_map(|project| {
            let mut mine: Vec<&(String, String, u8)> =
                chats.iter().filter(|(_, p, _)| p == project).collect();
            mine.sort_by_key(|(_, _, r)| *r);
            let (active, idle): (Vec<_>, Vec<_>) = mine.into_iter().partition(|(_, _, r)| *r < 4);
            let keep = !active.is_empty() || shown == Some(project.as_str());
            keep.then(|| ProjectChats {
                project_id: project.clone(),
                active: active.into_iter().map(|(c, _, _)| c.clone()).collect(),
                idle: idle.into_iter().map(|(c, _, _)| c.clone()).collect(),
            })
        })
        .collect()
}

impl Workspace {
    /// The project's chats whose name has `query` (lower case) in it.
    pub(super) fn chats_matching<'a>(
        &'a self,
        project_id: &'a str,
        query: &'a str,
    ) -> impl Iterator<Item = &'a Chat> {
        self.chats
            .iter()
            .filter(move |c| c.project_id == project_id)
            .filter(move |c| c.display_name().to_lowercase().contains(query))
    }

    /// The list now.
    fn multi_groups(&self) -> Vec<ProjectChats> {
        let (open, _) = self.open_chats();
        let projects: Vec<String> = self.projects.iter().map(|p| p.id.clone()).collect();
        let chats: Vec<(String, String, u8)> = self
            .chats
            .iter()
            .map(|c| {
                (c.id.clone(), c.project_id.clone(), rank(open.contains(&c.id), self.chat_dot(c)))
            })
            .collect();
        multi_list(&projects, &chats, self.panel_project_id().as_deref())
    }

    /// A project's chats, shown under its row: busy chats first, idle ones
    /// folded under "N more" (while searching: those that match, none
    /// folded). A short green guide line runs down from the project's tile.
    pub(super) fn render_inline_chats(
        &self,
        project_id: &str,
        query: Option<&str>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let group = match query {
            Some(query) => ProjectChats {
                project_id: project_id.to_string(),
                active: self.chats_matching(project_id, query).map(|c| c.id.clone()).collect(),
                idle: Vec::new(),
            },
            None => self.multi_groups().into_iter().find(|g| g.project_id == project_id)?,
        };
        if group.active.is_empty() && group.idle.is_empty() {
            return None;
        }
        // Under the row: the guide line on the tile's centre, the chat names
        // lined up with the project's name.
        let tile_x = SPACE_XS + 1. + PROJECT_TILE / 2.;
        let name_x = SPACE_XS + 1. + PROJECT_TILE + SPACE_MD + SPACE_2XS;
        let indent = name_x - SPACE_MD;
        let line_x = tile_x - indent;
        let motion = status::motion(cx);
        let mut rows = div().relative().flex().flex_col().flex_none().pl(px(indent)).child(
            div()
                .absolute()
                .left(px(tile_x - 0.5))
                .top_0()
                .bottom(px(ROW_H / 2.))
                .w(px(1.))
                .bg(with_alpha(theme.accent_green, 0.25)),
        );
        for chat_id in &group.active {
            rows = rows.child(self.render_multi_row(chat_id, line_x, motion, theme, window, cx));
        }
        if !group.idle.is_empty() {
            let open = self.dock.more_open.contains(project_id);
            rows =
                rows.child(self.render_more_toggle(project_id, group.idle.len(), open, theme, cx));
            if open {
                for chat_id in &group.idle {
                    rows = rows
                        .child(self.render_multi_row(chat_id, line_x, motion, theme, window, cx));
                }
            }
        }
        Some(rows.into_any_element())
    }

    /// The "› N more" / "Fewer" row under a project's busy chats.
    fn render_more_toggle(
        &self,
        project_id: &str,
        idle: usize,
        open: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle_id = project_id.to_string();
        let hover = theme.bg_hover;
        div()
            .id(SharedString::from(format!("multi-more-{project_id}")))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_XS))
            .h(px(ROW_H))
            .px(px(SPACE_MD))
            .rounded(px(RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_META))
            .text_color(theme.text_faint)
            .child(
                icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                    .size(px(ICON_XS))
                    .text_color(theme.text_faint),
            )
            .child(if open { "Fewer".to_string() } else { format!("{idle} more") })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.dock.more_open.remove(&toggle_id) {
                    this.dock.more_open.insert(toggle_id.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// Shows a chat from the list (in Multi-chat, or with `beside`, as a pane
    /// beside the others) and focuses its composer.
    fn open_from_list(
        &mut self,
        chat_id: &str,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat_menu = None;
        self.open_chat(chat_id, self.click_mode(beside), window, cx);
        if let Some(view) = self.chat_view(chat_id).cloned() {
            view.update(cx, |view, cx| view.focus_input(window, cx));
        }
        cx.notify();
    }

    /// One chat in the list. `line_x`: where the guide line runs, from the
    /// row's left edge (it carries the working light). Its buttons show, and
    /// take their room, under the pointer.
    fn render_multi_row(
        &self,
        chat_id: &str,
        line_x: f32,
        motion: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(chat) = self.chats.iter().find(|c| c.id == chat_id) else {
            return div().into_any_element();
        };
        let (open, focused) = self.open_chats();
        let on_screen = open.contains(&chat.id);
        let active = focused.as_deref() == Some(chat.id.as_str());
        let dot = self.chat_dot(chat);
        let name = chat.display_name().to_string();
        let drag = ChatDrag::new(chat.id.clone(), name.clone(), false);
        let ghost_theme = *theme;
        let id = chat.id.clone();
        let archive_id = chat.id.clone();
        let menu_id = chat.id.clone();
        let menu_open = self.chat_menu.as_deref() == Some(chat.id.as_str());
        let key = SharedString::from(format!("multi-chat-{}", chat.id));
        let buttons = menu_open || self.hover_fx.is_hovered(&key);
        // Shown on hover: puts the chat away under the project's "Archived"
        // (where a click brings it back). It deletes nothing, so no bin.
        let archive =
            kit::icon_button_sm(format!("multi-archive-{}", chat.id), Icon::Archive, theme)
                .tooltip(kit::tooltip("Archive: moves to Archived below, nothing is deleted"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // The row's own click must not also open the chat.
                    cx.stop_propagation();
                    this.archive_chat(&archive_id, window, cx);
                    cx.notify();
                }));
        // Also on hover: deletes the chat for good; a dialog asks first.
        let delete_id = chat.id.clone();
        let delete = kit::icon_button_sm(format!("multi-delete-{}", chat.id), Icon::Trash, theme)
            .tooltip(kit::tooltip(
                "Delete: the chat, its history and its files, for good (asks first)",
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_delete_chat(&delete_id, cx);
            }));
        let tip = if on_screen {
            "On screen"
        } else if self.multi_chat() {
            "Open as a pane"
        } else {
            "Open (Ctrl+click: beside)"
        };
        // The chat's menu, under the right end of its row.
        let menu = menu_open.then(|| {
            div()
                .absolute()
                .top(px((ROW_H - MENU_ANCHOR) / 2. - 1.))
                .right(px(SPACE_2XS))
                .size(px(MENU_ANCHOR))
                .child(self.render_chat_menu(chat, theme, cx))
        });
        let card = div()
            .id(key.clone())
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(ROW_H - 2.))
            .pl(px(SPACE_MD))
            .pr(px(if buttons { SPACE_2XS } else { SPACE_MD }))
            .rounded(px(RADIUS))
            .border_1()
            .cursor_pointer()
            .text_size(px(TEXT_UI))
            .when(active, |s| s.bg(theme.bg_active).border_color(theme.window_border))
            .when(!active, |s| s.border_color(gpui::transparent_black()));
        let card = self
            .hover_fade(card, key, !active, theme, cx)
            .when(!menu_open, |c| c.tooltip(kit::tooltip(tip)))
            .on_drag(drag, move |drag, _, _, cx| {
                cx.new(|_| DragGhost::new(drag.label.clone(), &ghost_theme))
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                this.open_from_list(&id, event.modifiers().control, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.chat_menu = Some(menu_id.clone());
                    cx.notify();
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active || on_screen { theme.text } else { sidebar_text(theme) })
                    .child(name),
            )
            .when(on_screen && !active, |c| {
                c.child(icon(Icon::Square).size(px(ICON_XS)).text_color(theme.text_faint))
            })
            .when(dot != Dot::Idle, |c| c.child(kit::status_dot(dot, theme, window, cx)))
            .when(buttons, |c| c.child(archive).child(delete))
            .children(menu);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW_H))
            .when(dot == Dot::Working, |row| {
                row.child(super::aurora::aurora_v(line_x, 0., ROW_H, 3., motion, theme))
            })
            .child(card)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, p: &str, r: u8) -> (String, String, u8) {
        (id.to_string(), p.to_string(), r)
    }

    #[test]
    fn multi_list_puts_busy_chats_first_and_folds_idle() {
        let projects = vec!["manga".to_string(), "page".to_string(), "quiet".to_string()];
        let chats = vec![
            c("earth", "manga", 4),
            c("sun", "manga", 1),
            c("mercury", "manga", 0),
            c("venus", "manga", 4),
            c("saturn", "page", 2),
            c("pluto", "quiet", 4),
        ];
        let list = multi_list(&projects, &chats, None);
        assert_eq!(list.len(), 2, "a project with nothing busy is left out");
        // Unless it was picked in the nav column.
        let picked = multi_list(&projects, &chats, Some("quiet"));
        assert_eq!(picked.len(), 3);
        assert_eq!(picked[2].idle, vec!["pluto"]);
        assert_eq!(list[0].active, vec!["mercury", "sun"]);
        assert_eq!(list[0].idle, vec!["earth", "venus"]);
        assert_eq!(list[1].project_id, "page");
        assert!(list[1].idle.is_empty());
    }

    #[test]
    fn multi_list_ranks() {
        assert_eq!(rank(true, Dot::Idle), 0);
        assert_eq!(rank(false, Dot::Working), 1);
        assert_eq!(rank(false, Dot::Waiting), 2);
        assert_eq!(rank(false, Dot::Failed), 3);
        assert_eq!(rank(false, Dot::Idle), 4);
    }
}
