//! A project's chats by state, as its tree lists them (`bar.rs`): Active,
//! Needs you, Done, Idle (only groups with chats), each with a coloured dot,
//! a count and a hairline, and its chats as rounded cards on a guide line,
//! sub-chats on Bhippi's git-graph lines (`sidebar.rs` draws the rows). The
//! tree's view button switches to one flat list and filters by state.
//!
//! (The project panel that stood beside the labelled column was removed on
//! 2026-12-26: the owner wants the bar and the labelled column, nothing else.)

use bhippi_protocol::Chat;
use bhippi_ui::kit;
use bhippi_ui::theme::{
    RADIUS_SM, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, STATUS_DOT, TEXT_META, TEXT_UI,
    Theme,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use super::Workspace;
use super::sidebar_collapsed::group_color;
use super::tree::{self, ChatGroup, TreeRow};

impl Workspace {
    /// The project's chats by state (or as one list), each block on its
    /// guide line.
    pub(super) fn render_chat_groups(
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
            .filter(|(group, _)| searching || self.panel_filter.is_none_or(|f| f == *group))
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

/// A quiet line of text in the list ("Nothing in Active").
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
