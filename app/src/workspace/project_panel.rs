//! The project panel beside the nav column (or the rail): one project at a
//! time, laid out like Nexa's.
//!
//! - « at the top hides the panel (the rail's » brings it back);
//! - the header card: the project's icon tile (a click opens the icon
//!   picker), its name in bold and a chevron; open, it shows two chips under
//!   it: the folder (opens in Explorer) and the checked-out branch;
//! - "+ New chat";
//! - the chats by state: Active, Needs you, Done, Idle (only groups with
//!   chats), each with a coloured dot, a count and a hairline, and its chats
//!   as rounded cards on a guide line, sub-chats on Bhippi's git-graph lines
//!   (`sidebar.rs` draws the rows). The bottom bar switches to one flat list
//!   and filters by state.

use bhippi_protocol::Chat;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{
    ICON_SM, PROJECT_TILE, RADIUS, RADIUS_SM, SIDEBAR_PANEL_PAD_L, SIDEBAR_PANEL_PAD_R,
    SIDEBAR_PANEL_W, SIDEBAR_ROW_H, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, STATUS_DOT,
    TEXT_HEADING, TEXT_META, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px,
};

use super::Workspace;
use super::avatar_ui::PopAt;
use super::sidebar_collapsed::{Anchor, SidebarMode, anchor_probe, group_color};
use super::tree::{self, ChatGroup, TreeRow};

/// Height of the panel's header card (the 28 px tile, 4 px round it).
pub(super) const HEADER_H: f32 = PROJECT_TILE + 2. * SPACE_XS + 2.;

impl Workspace {
    pub(super) fn render_project_panel(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hide = kit::icon_button_sm("panel-hide", Icon::ChevronsLeft, theme)
            .tooltip(kit::tooltip("Hide project panel"))
            .on_click(cx.listener(|this, _, _, cx| this.set_sidebar_mode(SidebarMode::Rail, cx)));
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(SIDEBAR_ROW_H))
            .mt(px(SPACE_MD))
            .mb(px(SPACE_MD))
            .child(hide);
        let panel = div()
            .flex()
            .flex_col()
            .w(px(SIDEBAR_PANEL_W))
            .h_full()
            .pl(px(SIDEBAR_PANEL_PAD_L))
            .pr(px(SIDEBAR_PANEL_PAD_R))
            .child(top);
        let project = self
            .panel_project_id()
            .and_then(|id| self.projects.iter().find(|p| p.id == id).cloned());
        let Some(project) = project else {
            return panel.child(self.render_sidebar_start(theme, window, cx));
        };
        let query = self.search_query(cx);
        let chats: Vec<&Chat> = self
            .chats
            .iter()
            .filter(|c| c.project_id == project.id)
            .filter(|c| {
                query.as_deref().is_none_or(|q| c.display_name().to_lowercase().contains(q))
            })
            .collect();
        let project_chats = self.chats.iter().filter(|c| c.project_id == project.id).count();

        let id_for_new = project.id.clone();
        let hover = theme.bg_hover;
        let hover_text = theme.text;
        let id_for_terminal = project.id.clone();
        // New chat and New terminal side by side, both in this project.
        let new_button = |id: &'static str, glyph: Icon, label: &'static str, tip: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(30.))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS))
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(move |s| s.bg(hover).text_color(hover_text))
                .tooltip(kit::tooltip(tip))
                .child(icon(glyph).flex_none().size(px(ICON_SM)).text_color(theme.text_muted))
                .child(div().min_w_0().truncate().child(label))
        };
        let new_chat = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_XS))
            .mt(px(SPACE_MD))
            .child(
                new_button(
                    "panel-new-chat",
                    Icon::Plus,
                    "New chat",
                    "New chat (Ctrl+click: beside)",
                )
                .on_click(cx.listener(
                    move |this, event: &gpui::ClickEvent, window, cx| {
                        let mode = this.click_mode(event.modifiers().control);
                        this.create_chat(&id_for_new, mode, window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                kit::icon_button_sm("panel-new-terminal", Icon::Terminal, theme)
                    .flex_none()
                    .tooltip(kit::tooltip("New terminal in this project's folder"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.new_project_terminal(&id_for_terminal, window, cx);
                        cx.notify();
                    })),
            );

        let confirm = if self.confirm_remove.as_deref() == Some(project.id.as_str()) {
            Some(
                self.render_remove_confirmation(&project, project_chats, theme, cx)
                    .into_any_element(),
            )
        } else {
            None
        };

        let mut body = div()
            .id("panel-chats")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .mt(px(SPACE_XS))
            .pb(px(SPACE_LG))
            .overflow_y_scroll();
        // A search that only finds archived chats lists those, below.
        let found_archived = query
            .as_deref()
            .is_some_and(|q| !self.archived_matches(&project.id, Some(q)).is_empty());
        if chats.is_empty() && !found_archived {
            let searching = query.is_some();
            let kind = crate::empty_states::chats_empty(searching);
            let detail = query.as_deref().map(crate::empty_states::no_results_detail);
            let project_id = project.id.clone();
            body = body.child(div().flex().flex_none().child(crate::empty_states::render_with(
                kind,
                detail,
                theme,
                cx.listener(move |this, _, window, cx| {
                    if searching {
                        this.search = None;
                    } else {
                        this.create_chat(&project_id, this.click_mode(false), window, cx);
                    }
                    cx.notify();
                }),
            )));
        } else {
            body =
                body.children(self.render_chat_groups(&chats, query.is_some(), theme, window, cx));
        }
        // The project's terminals, under its chats.
        body = body.children(self.render_panel_terminals(&project.id, theme, cx));
        body = body.children(self.render_archived(&project.id, query.as_deref(), theme, cx));
        // Focus one project off: every other project follows, each under a
        // header row (a click shows it on top) with its chats.
        if !self.focus_project && query.is_none() {
            for other in self.projects.iter().filter(|p| p.id != project.id) {
                body = body.child(self.render_other_project(other, theme, window, cx));
            }
        }

        panel
            .child(self.render_panel_header(&project, theme, cx))
            .child(new_chat)
            .children(confirm)
            .child(body)
    }

    /// Another project under the active one (Focus one project off): its
    /// header row, then its chats by state.
    fn render_other_project(
        &self,
        project: &bhippi_protocol::Project,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chats: Vec<&Chat> = self.chats.iter().filter(|c| c.project_id == project.id).collect();
        let shown = {
            let rows = tree::tree_rows(&chats);
            tree::grouped(&rows, |c| self.chat_dot(c))
                .iter()
                .any(|(group, _)| self.panel_filter.is_none_or(|f| f == *group))
        };
        let id = project.id.clone();
        let hover = theme.bg_hover;
        let header = div()
            .id(SharedString::from(format!("panel-other-{}", project.id)))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(SIDEBAR_ROW_H))
            .mt(px(SPACE_LG))
            .px(px(SPACE_XS))
            .rounded(px(RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(kit::tooltip("Show this project first"))
            .on_click(cx.listener(move |this, _, _, cx| this.show_in_panel(&id, cx)))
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
            .child(kit::count_pill(chats.len(), None, theme));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(header)
            .when(shown, |d| d.children(self.render_chat_groups(&chats, false, theme, window, cx)))
            .into_any_element()
    }

    /// The header card, its chips when open, and the icon picker under it.
    fn render_panel_header(
        &self,
        project: &bhippi_protocol::Project,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.panel_header_open;
        let menu_open = self.project_menu_shown(&project.id, PopAt::Header, cx);
        let picker_open = self.avatar_picker_shown(&project.id, PopAt::Header);
        let avatar = self.project_avatar(&project.id);
        let (icon_id, menu_id, more_id) =
            (project.id.clone(), project.id.clone(), project.id.clone());
        let hover = theme.bg_hover;

        let tile = div()
            .id("panel-icon")
            .flex_none()
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .tooltip(kit::tooltip("Change icon"))
            .child(bhippi_ui::avatars::avatar(&avatar, PROJECT_TILE))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_avatar_picker(&icon_id, PopAt::Header, cx);
            }));
        let more = div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button_sm("panel-project-more", Icon::Ellipsis, theme)
                    .when(!menu_open, |b| {
                        b.invisible().group_hover("panel-header", |s| s.visible())
                    })
                    .tooltip(kit::tooltip("More"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_project_menu(&more_id, cx);
                    })),
            )
            .when(menu_open, |more| more.child(self.render_project_menu(project, theme, cx)));
        let card = kit::card(theme)
            .id("panel-header")
            .group("panel-header")
            .relative()
            .flex_row()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(HEADER_H))
            .pl(px(SPACE_XS))
            .pr(px(SPACE_XS))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(anchor_probe(&self.connector, Anchor::Header))
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text)
                    .child(project.name.clone()),
            )
            .child(more)
            .child(
                icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(ICON_SM))
                    .mr(px(SPACE_XS))
                    .text_color(theme.text_muted),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.panel_header_open = !this.panel_header_open;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_project_menu(&menu_id, cx);
                }),
            );

        let chips = open.then(|| {
            let path = project.path.clone();
            let chip_hover = theme.bg_hover;
            let branch = self.branches.get(&project.id).cloned().flatten();
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(SPACE_SM))
                .mt(px(SPACE_MD))
                .child(
                    kit::chip(Some(Icon::Folder), project.path.clone(), theme)
                        .id("panel-path")
                        .w_full()
                        .cursor_pointer()
                        .hover(move |s| s.bg(chip_hover))
                        .tooltip(kit::tooltip(format!(
                            "{} (click to open in Explorer)",
                            project.path
                        )))
                        .on_click(move |_, _, _| {
                            crate::diagnostics::reveal(std::path::Path::new(&path))
                        }),
                )
                .children(branch.map(|branch| {
                    kit::chip(Some(Icon::Branch), branch.clone(), theme)
                        .id("panel-branch")
                        .max_w_full()
                        .tooltip(kit::tooltip(branch))
                }))
        });

        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .child(card)
            .children(chips)
            .when(picker_open, |d| {
                d.child(self.render_icon_picker(project, HEADER_H + SPACE_SM, theme, cx))
            })
    }

    /// The project's chats by state (or as one list), each block on its
    /// guide line.
    fn render_chat_groups(
        &self,
        chats: &[&Chat],
        searching: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // While searching, matches show flat (their parents may not match).
        let rows: Vec<TreeRow<'_>> = if searching {
            chats
                .iter()
                .map(|c| TreeRow { chat: c, depth: 0, children: 0, descendants: 0 })
                .collect()
        } else {
            tree::tree_rows(chats)
        };
        let groups: Vec<(ChatGroup, Vec<TreeRow<'_>>)> = tree::grouped(&rows, |c| self.chat_dot(c))
            .into_iter()
            .filter(|(group, _)| self.panel_filter.is_none_or(|f| f == *group))
            .collect();
        if groups.is_empty() {
            let label = self.panel_filter.map_or("chats", ChatGroup::label);
            let hover = theme.bg_hover;
            return vec![
                faint_note(format!("Nothing in {label}"), theme).into_any_element(),
                div()
                    .id("panel-clear-filter")
                    .flex_none()
                    .px(px(SPACE_MD))
                    .py(px(SPACE_XS))
                    .rounded(px(RADIUS_SM))
                    .text_size(px(TEXT_META))
                    .text_color(theme.link)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child("Show all chats")
                    .on_click(cx.listener(|this, _, _, cx| this.set_panel_filter(None, cx)))
                    .into_any_element(),
            ];
        }
        if self.panel_flat || searching {
            // One list in the project's order: the groups' trees merged back.
            let kept: std::collections::HashSet<&str> = groups
                .iter()
                .flat_map(|(_, rows)| rows.iter().map(|r| r.chat.id.as_str()))
                .collect();
            let flat: Vec<TreeRow<'_>> =
                rows.iter().filter(|r| kept.contains(r.chat.id.as_str())).copied().collect();
            let cards = self.render_tree_rows(&flat, theme, window, cx);
            return vec![guide_block(cards, theme).mt(px(SPACE_SM)).into_any_element()];
        }
        let mut out = Vec::new();
        for (group, rows) in groups {
            let color = group_color(group, theme);
            out.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(28.))
                    .mt(px(SPACE_SM))
                    .pl(px(SPACE_2XS))
                    .child(div().flex_none().size(px(STATUS_DOT)).rounded_full().bg(color))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(group.label()),
                    )
                    .child(kit::count_pill(tree::group_count(&rows), Some(color), theme))
                    .child(div().flex_1().h(px(1.)).bg(theme.border))
                    .into_any_element(),
            );
            let cards = self.render_tree_rows(&rows, theme, window, cx);
            out.push(guide_block(cards, theme).into_any_element());
        }
        out
    }
}

/// How strong the guide line's green is.
const GUIDE_ALPHA: f32 = 0.35;

/// Chat cards on a thin guide line down their left.
fn guide_block(cards: Vec<AnyElement>, theme: &Theme) -> gpui::Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .pl(px(SPACE_LG - SPACE_2XS))
        .child(
            div()
                .absolute()
                .left(px(SPACE_XS - 1.))
                .top(px(SPACE_XS))
                .bottom(px(SPACE_XS))
                .w(px(1.))
                // The accent green, dimmed: one of its small, steady touches.
                .bg(gpui::Rgba { a: GUIDE_ALPHA, ..theme.accent_green }),
        )
        .children(cards)
}

/// A quiet line of text in the panel ("No chats yet").
fn faint_note(text: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(30.))
        .px(px(SPACE_MD))
        .text_size(px(TEXT_UI))
        .text_color(theme.text_faint)
        .child(text.into())
}
