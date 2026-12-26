//! The floating project bar's tree (the owner's mix, `docs/ui-mix-plan.md`
//! M1): with the sidebar as the bar, a click on a project's tile opens that
//! project's chats as a card beside it. The card floats over the chats, or
//! sits beside the bar as a column when pinned.
//!
//! The card shows the project's chats on their git lines, its terminals and
//! its archive, under a header with the project's menu, the pin and New chat,
//! and a line that counts what its chats are doing and has the view button
//! (which chats to list, by state or as one list).

use std::time::Instant;

use bhippi_protocol::{Chat, Project};
use bhippi_ui::icons::Icon;
use bhippi_ui::kit::{self, Ellipsis as _};
use bhippi_ui::status::Dot;
use bhippi_ui::theme::{
    PROJECT_TILE, RADIUS_SM, RADIUS_SURFACE, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
    TEXT_CAPS, TEXT_HEADING, TEXT_META, Theme,
};
use gpui::{AnyElement, Context, FontWeight, MouseButton, Rgba, Window, div, prelude::*, px};

use super::Workspace;
use super::avatar_ui::PopAt;
use super::sidebar_collapsed::{BottomMenu, MENU_REOPEN_GUARD, SidebarMode};

/// Settings key: the tree stays open as a column beside the bar ("on").
pub const TREE_PINNED_KEY: &str = "sidebar.tree_pinned";
/// Settings key: the sidebar was moved to the bar once ("on"), when the mix
/// became the app's look. After that the saved state is the owner's own.
pub const MIX_KEY: &str = "sidebar.mix";
/// The tree card's width.
pub(super) const TREE_W: f32 = 296.;
/// Space between the bar and the tree, and round a docked tree.
pub(super) const TREE_GAP: f32 = SPACE_MD;
/// The tallest a floating tree gets.
const TREE_MAX_H: f32 = 640.;

/// What a project's tile says under its icon: how many chats it has, and
/// the most pressing thing any of them is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectCount {
    /// Chats that are not archived; sub-chats count with their parent.
    pub chats: usize,
    /// Needs you, then failed, then working, then finished unseen.
    pub dot: Option<Dot>,
}

/// Counts a project's chats. Each item: the chat is a sub-chat, and its dot.
pub fn project_count(chats: impl IntoIterator<Item = (bool, Dot)>) -> ProjectCount {
    let rank = |d: Dot| match d {
        Dot::Waiting => 4,
        Dot::Failed => 3,
        Dot::Working => 2,
        Dot::Done => 1,
        Dot::Idle => 0,
    };
    let mut count = ProjectCount { chats: 0, dot: None };
    for (sub_chat, dot) in chats {
        if !sub_chat {
            count.chats += 1;
        }
        if rank(dot) > count.dot.map_or(0, rank) {
            count.dot = Some(dot);
        }
    }
    count
}

/// The tree's summary line: "2 working", "1 needs you", … for each state
/// that has chats, most pressing first. Empty when every chat rests.
pub fn tree_summary(dots: impl IntoIterator<Item = Dot>) -> Vec<(usize, &'static str, Dot)> {
    let mut counts = [0usize; 4];
    for dot in dots {
        match dot {
            Dot::Waiting => counts[0] += 1,
            Dot::Failed => counts[1] += 1,
            Dot::Working => counts[2] += 1,
            Dot::Done => counts[3] += 1,
            Dot::Idle => {}
        }
    }
    let label = |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
    [
        (counts[0], label(counts[0], "needs you", "need you"), Dot::Waiting),
        (counts[1], "failed", Dot::Failed),
        (counts[2], "working", Dot::Working),
        (counts[3], "finished", Dot::Done),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .collect()
}

/// The colour a state has on the bar and in the tree's summary. Working is
/// the neutral dot everywhere else; here it is text, so it stays readable.
fn state_color(dot: Dot, theme: &Theme) -> Rgba {
    dot.color(theme).unwrap_or(theme.text_muted)
}

impl Workspace {
    /// Reads the pin, and moves the sidebar to the bar the first time this
    /// version runs (the owner chose the bar as the app's look).
    pub(super) fn load_bar_prefs(&mut self) {
        self.tree_pinned =
            crate::prefs::get(&self.store, TREE_PINNED_KEY).is_some_and(|v| v == "on");
        if crate::prefs::get(&self.store, MIX_KEY).is_none() {
            self.sidebar_mode = SidebarMode::Rail;
            let _ = crate::prefs::set(
                &self.store,
                super::sidebar_collapsed::MODE_KEY,
                SidebarMode::Rail.key(),
            );
            let _ = crate::prefs::set(&self.store, MIX_KEY, "on");
        }
    }

    /// The sidebar is the bar, or on its way to it.
    pub(super) fn bar_shown(&self) -> bool {
        self.sidebar_mode == SidebarMode::Rail
    }

    /// The project whose tree shows beside the bar: the one clicked, or
    /// (pinned) the project of the chat in focus.
    pub(super) fn tree_project_id(&self) -> Option<String> {
        self.bar_shown().then(|| self.tree_project()).flatten()
    }

    /// The project of the tree pinned beside the bar. The labelled column has
    /// none, but the tree fades out with the bar when that opens.
    pub(super) fn docked_project(&self) -> Option<String> {
        self.tree_pinned.then(|| self.tree_project()).flatten()
    }

    fn tree_project(&self) -> Option<String> {
        let known = |id: &String| self.projects.iter().any(|p| &p.id == id);
        match &self.rail_tree {
            Some(id) if known(id) => Some(id.clone()),
            _ if self.tree_pinned => self.panel_project_id(),
            _ => None,
        }
    }

    pub fn tree_pinned(&self) -> bool {
        self.tree_pinned
    }

    /// A click on a project's tile in the bar: its tree opens, or closes
    /// when it was this project's. Pinned, the column shows this project.
    pub(super) fn toggle_rail_tree(&mut self, project_id: &str, cx: &mut Context<Self>) {
        self.project_menu = None;
        self.avatar_picker = None;
        self.chat_menu = None;
        self.bottom_menu = None;
        if self.tree_pinned {
            self.rail_tree = Some(project_id.to_string());
            self.show_in_panel(project_id, cx);
            cx.notify();
            return;
        }
        // The click outside that closed it was this very click.
        let just_closed = self
            .rail_tree_closed
            .as_ref()
            .is_some_and(|(id, at)| id == project_id && at.elapsed() < MENU_REOPEN_GUARD);
        if self.rail_tree.as_deref() == Some(project_id) || just_closed {
            self.rail_tree = None;
        } else {
            self.rail_tree = Some(project_id.to_string());
            self.show_in_panel(project_id, cx);
        }
        self.rail_tree_closed = None;
        cx.notify();
    }

    /// Closes a floating tree (a pinned one stays).
    pub(super) fn close_rail_tree(&mut self, cx: &mut Context<Self>) {
        if self.tree_pinned {
            return;
        }
        if let Some(id) = self.rail_tree.take() {
            // Its menus go with it, or they would show up in the sidebar.
            self.project_menu = None;
            self.chat_menu = None;
            self.bottom_menu = None;
            self.rail_tree_closed = Some((id, Instant::now()));
            cx.notify();
        }
    }

    /// A tree floats over the chats right now (native panes hide under it).
    pub fn is_tree_floating(&self) -> bool {
        !self.tree_pinned && self.tree_project_id().is_some()
    }

    /// Esc: closes a floating tree; says whether there was one.
    pub fn dismiss_rail_tree(&mut self, cx: &mut Context<Self>) -> bool {
        let open = !self.tree_pinned && self.rail_tree.is_some() && self.bar_shown();
        if open {
            self.close_rail_tree(cx);
        }
        open
    }

    /// Docks the tree beside the bar, or lets it float again; remembered.
    pub fn set_tree_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        if self.tree_pinned == pinned {
            return;
        }
        if pinned && self.rail_tree.is_none() {
            self.rail_tree = self.panel_project_id();
        }
        self.tree_pinned = pinned;
        let _ = crate::prefs::set(&self.store, TREE_PINNED_KEY, if pinned { "on" } else { "off" });
        cx.notify();
    }

    /// The smoke run: the bar with a project's tree open (floating or
    /// pinned), in memory only.
    pub fn demo_tree(&mut self, project: Option<usize>, pinned: bool, cx: &mut Context<Self>) {
        self.sidebar_mode = SidebarMode::Rail;
        self.sidebar_anim = None;
        self.tree_pinned = pinned;
        self.rail_tree = project.and_then(|ix| self.projects.get(ix)).map(|p| p.id.clone());
        cx.notify();
    }

    /// Over every project: how many chats wait for the owner, and how many
    /// work (the top bar's "2 need you · 5 working").
    pub fn attention_counts(&self) -> (usize, usize) {
        let mut counts = (0, 0);
        for chat in self.chats.iter().filter(|c| !c.archived) {
            match self.chat_dot(chat) {
                Dot::Waiting => counts.0 += 1,
                Dot::Working => counts.1 += 1,
                _ => {}
            }
        }
        counts
    }

    /// The count under a project's tile.
    pub(super) fn project_count(&self, project_id: &str) -> ProjectCount {
        project_count(
            self.chats
                .iter()
                .filter(|c| c.project_id == project_id && !c.archived)
                .map(|c| (c.parent_chat_id.is_some(), self.chat_dot(c))),
        )
    }

    /// The small count at the foot of a project's tile: a dot in the colour
    /// of the most pressing state, then the number of chats.
    pub(super) fn count_badge(
        &self,
        project_id: &str,
        on: Rgba,
        theme: &Theme,
    ) -> Option<AnyElement> {
        let count = self.project_count(project_id);
        (count.chats > 0).then(|| {
            div()
                .absolute()
                .bottom(px(-SPACE_2XS))
                .right(px(-SPACE_2XS))
                .flex()
                .items_center()
                .gap(px(3.))
                .h(px(14.))
                .px(px(3.))
                .rounded_full()
                .bg(on)
                .children(count.dot.map(|dot| {
                    div().flex_none().size(px(5.)).rounded_full().bg(state_color(dot, theme))
                }))
                .child(
                    div()
                        .text_size(px(TEXT_CAPS - 1.))
                        .line_height(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(count.chats.min(99).to_string()),
                )
                .into_any_element()
        })
    }

    /// The open project's tree beside its tile in the bar. It is the
    /// workspace's last child and no popover itself, so its own menus can
    /// be popovers.
    pub(super) fn render_floating_tree(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.tree_pinned {
            return None;
        }
        let id = self.tree_project_id()?;
        let project = self.projects.iter().find(|p| p.id == id)?;
        let tile = self.tree_tile.get()?;
        let beside = bhippi_ui::theme::RAIL_TILE + SPACE_SM + TREE_GAP;
        let at = gpui::point(tile.x + px(beside), tile.y - px(SPACE_LG));
        Some(
            gpui::anchored()
                .position(at)
                .snap_to_window_with_margin(px(SPACE_LG))
                .child(self.render_tree_card(project, false, theme, window, cx)),
        )
    }

    /// The project's tree as a card. `docked`: it is the column beside the
    /// bar (full height); else it floats and is as tall as its chats need.
    pub(super) fn render_tree_card(
        &self,
        project: &Project,
        docked: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chats: Vec<&Chat> = self.chats.iter().filter(|c| c.project_id == project.id).collect();
        let summary = tree_summary(chats.iter().filter(|c| !c.archived).map(|c| self.chat_dot(c)));
        let pinned = self.tree_pinned;
        let menu_open = self.project_menu_shown(&project.id, PopAt::Tree);
        let picker_open = self.avatar_picker_shown(&project.id, PopAt::Tree);
        let avatar = self.project_avatar(&project.id);
        let (icon_id, more_id, new_id, menu_id) =
            (project.id.clone(), project.id.clone(), project.id.clone(), project.id.clone());

        let tile = div()
            .id("tree-icon")
            .flex_none()
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .tooltip(kit::tooltip("Change icon"))
            .child(bhippi_ui::avatars::avatar(&avatar, PROJECT_TILE))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_avatar_picker(&icon_id, PopAt::Tree, cx);
            }));
        let more = div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button("tree-more", Icon::Ellipsis, menu_open, theme)
                    .when(!menu_open, |b| b.tooltip(kit::tooltip("Project menu")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_project_menu(&more_id, cx);
                    })),
            )
            .when(menu_open, |more| more.child(self.render_project_menu(project, theme, cx)));
        let pin = kit::icon_button("tree-pin", Icon::PanelLeft, pinned, theme)
            .tooltip(kit::tooltip(if pinned {
                "Let the chat list float"
            } else {
                "Keep the chat list open"
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_tree_pinned(!pinned, cx);
            }));
        let new_chat = kit::icon_button("tree-new-chat", Icon::Plus, false, theme)
            .tooltip(kit::tooltip("New chat in this project (Ctrl+click: beside)"))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                let mode = this.click_mode(event.modifiers().control);
                this.create_chat(&new_id, mode, window, cx);
                cx.notify();
            }));
        let header = div()
            .id("tree-header")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_2XS))
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(SPACE_MD))
                    .ellipsis()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text)
                    .child(project.name.clone()),
            )
            .child(more)
            .child(pin)
            .child(new_chat)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_project_menu(&menu_id, cx);
                }),
            )
            .when(picker_open, |d| {
                d.child(self.render_icon_picker(project, PROJECT_TILE + SPACE_SM, theme, cx))
            });

        // "2 working · 1 finished": only the states that have chats, else how
        // many chats there are. The view button ends the line.
        let total = chats.iter().filter(|c| !c.archived).count();
        let counts = (total > 0).then(|| {
            let mut line = div()
                .flex()
                .flex_1()
                .min_w_0()
                .flex_wrap()
                .items_center()
                .gap_x(px(SPACE_LG))
                .gap_y(px(SPACE_2XS));
            if summary.is_empty() {
                line = line.text_color(theme.text_faint).child(match total {
                    1 => "1 chat".to_string(),
                    n => format!("{n} chats"),
                });
            }
            for (n, label, dot) in summary {
                let color = state_color(dot, theme);
                line = line.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .child(div().flex_none().size(px(6.)).rounded_full().bg(color))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(n.to_string()),
                        )
                        .child(div().text_color(theme.text_muted).child(label)),
                );
            }
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_MD))
                .mt(px(SPACE_SM))
                .pl(px(SPACE_2XS))
                .text_size(px(TEXT_META))
                .child(line)
                .child(self.render_view_button(theme, cx))
        });

        let shown: Vec<&Chat> = chats.iter().copied().filter(|c| !c.archived).collect();
        let confirm = (self.confirm_remove.as_deref() == Some(project.id.as_str())).then(|| {
            self.render_remove_confirmation(project, chats.len(), theme, cx).into_any_element()
        });
        let archive = self.render_archived(&project.id, None, theme, cx);
        let mut body = div()
            .id("tree-chats")
            .flex()
            .flex_col()
            .min_h_0()
            .mt(px(SPACE_XS))
            .overflow_y_scroll()
            .track_scroll(&self.tree_scroll);
        if docked {
            body = body.flex_1();
        }
        if shown.is_empty() && archive.is_none() {
            let project_id = project.id.clone();
            body = body.child(div().flex().flex_none().child(crate::empty_states::render_with(
                crate::empty_states::chats_empty(false),
                None,
                theme,
                cx.listener(move |this, _, window, cx| {
                    this.create_chat(&project_id, this.click_mode(false), window, cx);
                    cx.notify();
                }),
            )));
        } else if !shown.is_empty() {
            body = body.children(self.render_chat_groups(&shown, false, theme, window, cx));
        }
        body = body.children(self.render_panel_terminals(&project.id, theme, cx));
        body = body.children(archive.map(|a| div().flex_none().mt(px(SPACE_SM)).child(a)));

        let max_h =
            (f32::from(window.viewport_size().height) - 2. * SPACE_LG).clamp(240., TREE_MAX_H);
        div()
            .id("project-tree")
            .occlude()
            .flex()
            .flex_col()
            .w(px(TREE_W))
            .p(px(SPACE_LG))
            .rounded(px(RADIUS_SURFACE))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .map(|card| {
                if docked {
                    card.h_full()
                } else {
                    card.max_h(px(max_h)).shadow_lg().on_mouse_down_out(cx.listener(
                        |this, _, _, cx| {
                            // A menu of the tree is open: this click closes
                            // that menu, the next one the tree.
                            let nested = this.project_menu.is_some()
                                || this.bottom_menu.is_some()
                                || this.chat_menu.is_some()
                                || this.avatar_picker.is_some();
                            if !nested {
                                this.close_rail_tree(cx);
                            }
                        },
                    ))
                }
            })
            .child(header)
            .children(counts)
            .children(confirm)
            .child(body)
            .into_any_element()
    }

    /// The button at the end of the tree's line: which chats it lists, and
    /// whether by state or as one list. Lit while that is not the usual.
    fn render_view_button(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.bottom_menu == Some(BottomMenu::Filter);
        let tip = match (self.panel_filter, self.panel_flat) {
            (Some(group), _) => format!("Showing {}", group.label()),
            (None, true) => "Showing one list".to_string(),
            (None, false) => "Choose which chats show".to_string(),
        };
        let lit = open || self.panel_filter.is_some() || self.panel_flat;
        div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button_sm("tree-view", Icon::Filter, theme)
                    .when(lit, |b| b.bg(theme.bg_active))
                    .when(!open, |b| b.tooltip(kit::tooltip(tip)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_bottom_menu(BottomMenu::Filter, cx);
                    })),
            )
            .when(open, |d| d.child(self.render_filter_menu(theme, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_counts_its_chats_and_shows_the_most_pressing_state() {
        // Two chats and a sub-chat: the sub-chat is not counted, but its
        // question still colours the tile.
        let count =
            project_count([(false, Dot::Working), (false, Dot::Idle), (true, Dot::Waiting)]);
        assert_eq!(count, ProjectCount { chats: 2, dot: Some(Dot::Waiting) });
        // Working beats finished; all resting shows no dot.
        assert_eq!(
            project_count([(false, Dot::Done), (false, Dot::Working)]).dot,
            Some(Dot::Working)
        );
        assert_eq!(
            project_count([(false, Dot::Failed), (false, Dot::Working)]).dot,
            Some(Dot::Failed)
        );
        assert_eq!(project_count([(false, Dot::Idle)]), ProjectCount { chats: 1, dot: None });
        assert_eq!(project_count([]), ProjectCount { chats: 0, dot: None });
    }

    #[test]
    fn the_tree_summary_lists_only_states_that_have_chats() {
        let line = tree_summary([Dot::Working, Dot::Working, Dot::Done, Dot::Idle, Dot::Idle]);
        assert_eq!(line, [(2, "working", Dot::Working), (1, "finished", Dot::Done)]);
        let line = tree_summary([Dot::Waiting, Dot::Working, Dot::Waiting, Dot::Failed]);
        assert_eq!(
            line,
            [
                (2, "need you", Dot::Waiting),
                (1, "failed", Dot::Failed),
                (1, "working", Dot::Working)
            ]
        );
        assert_eq!(tree_summary([Dot::Waiting])[0].1, "needs you");
        assert!(tree_summary([Dot::Idle, Dot::Idle]).is_empty());
    }
}
