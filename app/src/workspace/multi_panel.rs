//! The side panel in Multi-chat: every working project (its icon and
//! name) with its chats underneath, scrollable. Within a project the chats
//! on screen and the busy ones (working, waiting, finished unseen, failed)
//! come first; idle ones fold under an "N more" row. Clicking a chat shows
//! it as a pane (beside the others while fewer than four are open) and
//! puts the cursor in its composer; rows drag onto panes to dock them.

use bhippi_ui::dock_drag::{ChatDrag, DragGhost};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON_SM, ICON_XS, PROJECT_TILE, RADIUS, SIDEBAR_ROW_H, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XS, TEXT_CAPS, TEXT_META, TEXT_UI, Theme, with_alpha,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use super::sidebar_collapsed::{Anchor, LinkEnd, anchor_probe, link_probe};
use super::{OpenMode, Workspace};

/// Height of a chat row in the list.
const ROW_H: f32 = SIDEBAR_ROW_H - 4.;
/// Where the guide line runs, from the rows' left edge.
const LINE_X: f32 = SPACE_XS + 2.;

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
    /// The list for the panel now.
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
        multi_list(&projects, &chats, self.panel_project.as_deref())
    }

    /// The panel shows the Multi-chat list (not one project's chats). Only
    /// beside the icon rail: with the labelled nav column the list sits
    /// under each project's row instead ([`Self::multi_inline`]).
    pub(super) fn multi_panel_shown(&self, cx: &gpui::App) -> bool {
        self.multi_list_wanted(cx) && !self.multi_inline(cx)
    }

    /// Multi-chat with projects and no search: the working list is wanted.
    fn multi_list_wanted(&self, cx: &gpui::App) -> bool {
        self.multi_chat() && !self.projects.is_empty() && self.search_query(cx).is_none()
    }

    /// Multi-chat with the labelled nav column: each project's working
    /// chats sit under its row, and no separate panel takes width.
    pub(super) fn multi_inline(&self, cx: &gpui::App) -> bool {
        self.multi_list_wanted(cx)
            && self.sidebar_mode == super::sidebar_collapsed::SidebarMode::Full
    }

    /// A project's working chats, shown under its row in the nav column
    /// (Multi-chat): busy chats first, idle ones folded under "N more". A
    /// short green guide line runs down from the project's tile.
    pub(super) fn render_inline_chats(
        &self,
        project_id: &str,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let group = self.multi_groups().into_iter().find(|g| g.project_id == project_id)?;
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

    /// The projects in the list, in order, and whether each has a chat
    /// working: one line runs from each one's tile to its group.
    pub(super) fn multi_links(&self) -> Vec<(String, bool)> {
        self.multi_groups()
            .into_iter()
            .map(|g| {
                let live = self.project_working(&g.project_id) > 0;
                (g.project_id, live)
            })
            .collect()
    }

    /// Shows a chat from the list as a pane and focuses its composer.
    fn open_from_multi(&mut self, chat_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_chat(chat_id, OpenMode::Split, window, cx);
        if let Some(view) = self.chat_view(chat_id).cloned() {
            view.update(cx, |view, cx| view.focus_input(window, cx));
        }
        cx.notify();
    }

    /// The panel's body in Multi-chat.
    pub(super) fn render_multi_panel(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let groups = self.multi_groups();
        let mut list = div()
            .id("multi-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .pb(px(SPACE_LG))
            .overflow_y_scroll();
        list = list.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(28.))
                .pl(px(SPACE_2XS))
                .text_size(px(TEXT_META))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child("Working projects")
                .child(kit::count_pill(groups.len(), None, theme))
                .child(div().flex_1().h(px(1.)).bg(theme.border)),
        );
        if groups.is_empty() {
            list = list.child(
                div()
                    .px(px(SPACE_MD))
                    .py(px(SPACE_SM))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_faint)
                    .child("Nothing is working. Open chats from the project list."),
            );
        }
        for group in &groups {
            list = list.child(self.render_multi_project(group, theme, window, cx));
        }
        // The list's visible area: a group scrolled out of it gets no line.
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(anchor_probe(&self.connector, Anchor::Panel))
            .child(list)
            .into_any_element()
    }

    fn render_multi_project(
        &self,
        group: &ProjectChats,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(project) = self.projects.iter().find(|p| p.id == group.project_id) else {
            return div().into_any_element();
        };
        let working = self.project_working(&project.id);
        let new_id = project.id.clone();
        let header = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(SIDEBAR_ROW_H))
            .mt(px(SPACE_SM))
            .px(px(SPACE_XS))
            .child(link_probe(&self.connector, LinkEnd::Head, &project.id))
            .child(bhippi_ui::avatars::avatar(
                &self.project_avatar(&project.id),
                ICON_SM + SPACE_SM,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(project.name.clone()),
            )
            .when(working > 0, |h| {
                h.child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_CAPS))
                        .text_color(theme.accent_green)
                        .child(format!("{working} working")),
                )
            })
            .child(
                kit::icon_button_sm(format!("multi-new-{}", project.id), Icon::Plus, theme)
                    .tooltip(kit::tooltip("New chat beside the others"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.create_chat(&new_id, OpenMode::Split, window, cx);
                        cx.notify();
                    })),
            );
        let motion = status::motion(cx);
        let mut rows =
            div().relative().flex().flex_col().flex_none().pl(px(SPACE_LG - SPACE_2XS)).child(
                div()
                    .absolute()
                    .left(px(LINE_X))
                    .top(px(SPACE_XS))
                    .bottom(px(SPACE_XS))
                    .w(px(1.))
                    .bg(with_alpha(theme.accent_green, 0.2)),
            );
        let line_x = LINE_X + 0.5 - (SPACE_LG - SPACE_2XS);
        for chat_id in &group.active {
            rows = rows.child(self.render_multi_row(chat_id, line_x, motion, theme, window, cx));
        }
        let open = self.dock.more_open.contains(&project.id);
        if !group.idle.is_empty() {
            rows =
                rows.child(self.render_more_toggle(&project.id, group.idle.len(), open, theme, cx));
            if open {
                for chat_id in &group.idle {
                    rows = rows
                        .child(self.render_multi_row(chat_id, line_x, motion, theme, window, cx));
                }
            }
        }
        div().flex().flex_col().flex_none().child(header).child(rows).into_any_element()
    }

    /// One chat in a Multi-chat list. `line_x`: where the guide line runs,
    /// from the row's left edge (it carries the working light).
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
        let delete_id = chat.id.clone();
        let hover = theme.bg_hover;
        let group = SharedString::from(format!("multi-chat-{}", chat.id));
        // Shown on hover: takes the chat out of the lists (it is kept in
        // Settings › Archived chats, to restore or delete for good).
        let delete = kit::icon_button_sm(format!("multi-delete-{}", chat.id), Icon::Trash, theme)
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .tooltip(kit::tooltip("Delete chat (kept in Settings › Archived chats)"))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The row's own click must not also open the chat.
                cx.stop_propagation();
                this.archive_chat(&delete_id, window, cx);
                cx.notify();
            }));
        let card = div()
            .id(group.clone())
            .group(group)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(ROW_H - 2.))
            .pl(px(SPACE_MD))
            .pr(px(SPACE_2XS))
            .rounded(px(RADIUS))
            .border_1()
            .cursor_pointer()
            .text_size(px(TEXT_UI))
            .when(active, |s| s.bg(theme.bg_active).border_color(theme.window_border))
            .when(!active, |s| {
                s.border_color(gpui::transparent_black()).hover(move |s| s.bg(hover))
            })
            .tooltip(kit::tooltip(if on_screen { "On screen" } else { "Open as a pane" }))
            .on_drag(drag, move |drag, _, _, cx| {
                cx.new(|_| DragGhost::new(drag.label.clone(), &ghost_theme))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open_from_multi(&id, window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active || on_screen { theme.text } else { theme.text_muted })
                    .child(name),
            )
            .when(on_screen && !active, |c| {
                c.child(icon(Icon::Square).size(px(ICON_XS)).text_color(theme.text_faint))
            })
            .when(dot != Dot::Idle, |c| c.child(kit::status_dot(dot, theme, window, cx)))
            .child(delete);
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
