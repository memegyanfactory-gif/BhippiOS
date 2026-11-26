//! The Organize popover (the top bar's tiles button): how many panels are
//! open, Auto-fit panels, and two tabs: Layout (the suggested layouts, each
//! with a thumbnail drawn from the real tiling rules for the panels open
//! now) and Workspace (this project's saved panel sets).

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Segment};
use bhippi_ui::theme::{
    ICON_SM, RADIUS_SM, RADIUS_XS, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPS,
    TEXT_HEADING, TEXT_META, TEXT_UI, THUMB_H, THUMB_W, Theme,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px, relative};

use super::Shell;
use crate::workspace::Arrangement;
use crate::workspace::panel_layout::{self as pl, Sizes};

/// Organize's two tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OrganizeTab {
    Layout,
    Workspace,
}

/// The icon a suggested layout shows in menus.
pub(crate) fn arrangement_icon(arrangement: Arrangement) -> Icon {
    match arrangement {
        Arrangement::FullFocus => Icon::Square,
        Arrangement::SideBySide => Icon::Columns,
        Arrangement::ChatTools => Icon::Tiles,
        Arrangement::StackNewest => Icon::PanelRight,
        Arrangement::Grid => Icon::Grid,
    }
}

/// A small picture of `arrangement` with `count` panels (at least two, so
/// every layout shows its shape), drawn from the tiling rules themselves.
pub(crate) fn thumbnail(
    arrangement: Arrangement,
    count: usize,
    current: bool,
    theme: &Theme,
) -> AnyElement {
    let n = if arrangement == Arrangement::FullFocus { 1 } else { count.clamp(2, 8) };
    let rects = pl::tree(n, arrangement, false)
        .map(|node| pl::layout(&node, n, &Sizes::new()).0)
        .unwrap_or_default();
    let fill = if current { theme.accent } else { theme.text_faint };
    let mut frame = div()
        .relative()
        .flex_none()
        .w(px(THUMB_W))
        .h(px(THUMB_H))
        .p(px(SPACE_2XS))
        .rounded(px(RADIUS_XS))
        .border_1()
        .border_color(if current { theme.accent } else { theme.border })
        .bg(theme.bg_sidebar);
    let mut inner = div().relative().size_full();
    for (ix, r) in rects.iter().enumerate() {
        // The main panel is drawn a little stronger.
        let alpha = if ix == 0 { 0.55 } else { 0.3 };
        inner = inner.child(
            div()
                .absolute()
                .left(relative(r.x))
                .top(relative(r.y))
                .w(relative(r.w))
                .h(relative(r.h))
                .p(px(1.))
                .child(div().size_full().rounded(px(2.)).bg(gpui::Rgba { a: alpha, ..fill })),
        );
    }
    frame = frame.child(inner);
    frame.into_any_element()
}

impl Shell {
    pub(super) fn render_organize(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let count = workspace.panel_count();
        let auto = workspace.auto_fit();
        let current = workspace.current_arrangement();
        let sets = workspace.panel_sets();
        let has_project = workspace.focused_project_id().is_some();
        let tab = self.organize_tab;

        let header = div()
            .flex()
            .items_baseline()
            .justify_between()
            .px(px(SPACE_MD))
            .pt(px(SPACE_XS))
            .child(
                div()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Organize"),
            )
            .child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(format!("{count} panel{}", if count == 1 { "" } else { "s" })),
            );

        let auto_row = div()
            .id("organize-auto")
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .mx(px(SPACE_XS))
            .px(px(SPACE_SM))
            .py(px(SPACE_MD))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_2XS))
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Auto-fit panels"),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child("Static panels always fit"),
                    ),
            )
            .child(kit::pill_toggle("organize-auto-toggle", auto, theme))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.workspace.update(cx, |w, cx| w.set_auto_fit(!auto, cx));
                cx.notify();
            }));

        let tabs = div().px(px(SPACE_XS)).child(kit::segmented(
            "organize-tabs",
            [Segment::label("Layout"), Segment::label("Workspace")],
            usize::from(tab == OrganizeTab::Workspace),
            theme,
            cx.listener(|this, ix: &usize, _, cx| {
                this.organize_tab =
                    if *ix == 0 { OrganizeTab::Layout } else { OrganizeTab::Workspace };
                cx.notify();
            }),
        ));

        let body = match tab {
            OrganizeTab::Layout => {
                let mut rows =
                    div().flex().flex_col().child(kit::popover_title("Suggested layouts", theme));
                for choice in Arrangement::ALL {
                    let is_current = choice == current;
                    let hover = theme.bg_hover;
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("organize-{}", choice.key())))
                            .flex()
                            .items_center()
                            .gap(px(SPACE_LG))
                            .px(px(SPACE_MD))
                            .py(px(SPACE_SM))
                            .rounded(px(RADIUS_SM))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .when(is_current, |r| r.bg(theme.bg_active))
                            .child(thumbnail(choice, count, is_current, theme))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(SPACE_2XS))
                                    .child(
                                        div()
                                            .text_size(px(TEXT_UI))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(choice.label()),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(TEXT_META))
                                            .text_color(theme.text_muted)
                                            .child(choice.detail()),
                                    ),
                            )
                            .when(is_current, |r| {
                                r.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(TEXT_CAPS))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.accent_green)
                                        .child("Current"),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.workspace.update(cx, |w, cx| w.set_arrangement(choice, cx));
                                cx.notify();
                            })),
                    );
                }
                rows
            }
            OrganizeTab::Workspace => {
                let mut rows =
                    div().flex().flex_col().child(kit::popover_title("Saved panel sets", theme));
                if sets.is_empty() {
                    rows = rows.child(
                        div()
                            .px(px(SPACE_MD))
                            .py(px(SPACE_SM))
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(if has_project {
                                "Save the panels on screen to bring them back later."
                            } else {
                                "Open a chat in a project to save its panels."
                            }),
                    );
                }
                for (ix, (name, saved)) in sets.iter().enumerate() {
                    let tools = saved.tools.len();
                    let detail = format!(
                        "{} · {tools} tool{}",
                        if saved.auto_fit { "Auto-fit" } else { saved.arrangement.label() },
                        if tools == 1 { "" } else { "s" }
                    );
                    let hover = theme.bg_hover;
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("organize-set-{ix}")))
                            .flex()
                            .items_center()
                            .gap(px(SPACE_MD))
                            .px(px(SPACE_MD))
                            .py(px(SPACE_SM))
                            .rounded(px(RADIUS_SM))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .child(
                                icon(arrangement_icon(saved.arrangement))
                                    .size(px(ICON_SM))
                                    .text_color(theme.text_muted),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div().truncate().text_size(px(TEXT_UI)).child(name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(TEXT_META))
                                            .text_color(theme.text_muted)
                                            .child(detail),
                                    ),
                            )
                            .child(
                                kit::icon_button_sm(
                                    SharedString::from(format!("organize-set-del-{ix}")),
                                    Icon::Trash,
                                    theme,
                                )
                                .tooltip(kit::tooltip("Remove"))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.workspace
                                            .update(cx, |w, cx| w.delete_panel_set(ix, cx));
                                    },
                                )),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.workspace
                                    .update(cx, |w, cx| w.restore_panel_set(ix, window, cx));
                                this.bar_menu = None;
                                this.show_workspace(cx);
                            })),
                    );
                }
                rows.child(
                    div().px(px(SPACE_XS)).pt(px(SPACE_SM)).child(
                        kit::outline_button(
                            "organize-save",
                            Some(Icon::Plus),
                            "Save current",
                            theme,
                        )
                        .w_full()
                        .when(!has_project, |b| b.opacity(0.5))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if has_project {
                                this.workspace.update(cx, |w, cx| w.save_panel_set(cx));
                            }
                        })),
                    ),
                )
            }
        };

        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_SM))
            .child(header)
            .child(auto_row)
            .child(tabs)
            .child(body)
            .into_any_element()
    }
}
