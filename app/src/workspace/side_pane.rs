//! The right-hand side column: one or two tool panes (Session, Diff, Files,
//! Terminal, Browser) stacked top and bottom with a drag handle between
//! them, a drag handle on its left edge for its width, and the error toast.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{BUTTON_H, PANE_HEADER_H, RADIUS, RADIUS_SM, TEXT_UI, Theme};
use gpui::{
    AnyElement, AppContext as _, Context, CursorStyle, DragMoveEvent, FontWeight, Window, div,
    prelude::*, px, relative,
};

use super::{PaneTab, Workspace};

/// Narrowest and widest the side column can be dragged.
const MIN_WIDTH: f32 = 260.;
const MAX_WIDTH: f32 = 960.;
/// Room the chat column keeps when the side column is dragged wider.
const CHAT_MIN_WIDTH: f32 = 360.;

/// Dragging the handle between two stacked panes.
#[derive(Debug, Clone, Copy)]
pub struct SplitDrag;

/// Dragging the side column's left edge.
#[derive(Debug, Clone, Copy)]
pub struct WidthDrag;

/// What follows the mouse while dragging a handle: nothing.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Workspace {
    /// The side column's width: the user's, else 300 px for the session
    /// overview alone and 540 px when a tool pane is shown.
    pub(super) fn side_width(&self) -> f32 {
        self.side_width.unwrap_or_else(|| {
            if self.side.iter().all(|t| *t == PaneTab::Session) { 300. } else { 540. }
        })
    }

    pub(super) fn render_side_pane(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = self.side_width();
        let mut stack = div().flex().flex_col().size_full().on_drag_move(cx.listener(
            |this, event: &DragMoveEvent<SplitDrag>, _, cx| {
                let bounds = event.bounds;
                let height = f32::from(bounds.size.height);
                if height > 0. {
                    let y = f32::from(event.event.position.y - bounds.top());
                    this.side_split = (y / height).clamp(0.15, 0.85);
                    cx.notify();
                }
            },
        ));

        let count = self.side.len();
        for (ix, tab) in self.side.clone().into_iter().enumerate() {
            let pane = self.render_tool_pane(tab, ix, count, theme, window, cx);
            if ix == 0 && count > 1 {
                stack = stack
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w_full()
                            .h(relative(self.side_split))
                            .min_h_0()
                            .overflow_hidden()
                            .child(pane),
                    )
                    .child(split_handle(theme));
            } else {
                stack = stack.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .overflow_hidden()
                        .child(pane),
                );
            }
        }

        let max_width =
            (f32::from(window.viewport_size().width) - CHAT_MIN_WIDTH - self.sidebar_width())
                .max(MIN_WIDTH);
        let focus_ring = theme.focus_ring;
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width.min(max_width)))
            .h_full()
            .bg(theme.panel)
            .rounded_tr(px(super::surface_inner_radius()))
            .rounded_br(px(super::surface_inner_radius()))
            .border_l_1()
            .border_color(theme.border)
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<WidthDrag>, _, cx| {
                let width = f32::from(event.bounds.right() - event.event.position.x);
                this.side_width = Some(width.clamp(MIN_WIDTH, MAX_WIDTH.min(max_width)));
                cx.notify();
            }))
            .child(stack)
            .child(
                div()
                    .id("side-width-handle")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-3.))
                    .w(px(6.))
                    .cursor(CursorStyle::ResizeColumn)
                    .hover(move |s| s.bg(gpui::Rgba { a: 0.5, ..focus_ring }))
                    .on_drag(WidthDrag, |_, _, _, cx| cx.new(|_| NoGhost)),
            )
    }

    /// One pane: a header strip (its title as a tab, its own buttons, swap
    /// and close) over its content.
    fn render_tool_pane(
        &self,
        tab: PaneTab,
        ix: usize,
        count: usize,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (glyph, title) = match tab {
            PaneTab::Diff => (Icon::Branch, self.diff_title()),
            other => (other.icon(), other.label().to_string()),
        };
        let actions = match tab {
            PaneTab::Diff => Some(self.diff_header_actions(theme, cx)),
            PaneTab::Files => Some(self.files_header_actions(theme, cx)),
            PaneTab::Terminal => Some(self.terminal_header_actions(theme, cx)),
            PaneTab::Browser => self.web.clone().map(|web| {
                bhippi_ui::kit::icon_button_sm("browser-pane-new-tab", Icon::Plus, theme)
                    .tooltip(bhippi_ui::kit::tooltip("New tab"))
                    .on_click(move |_, window, cx| {
                        web.update(cx, |web, cx| web.new_tab(None, window, cx));
                    })
                    .into_any_element()
            }),
            _ => None,
        };

        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(PANE_HEADER_H))
            .pl_2()
            .pr_1p5()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_1p5()
                    .h(px(BUTTON_H))
                    .px_2p5()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.bg_active)
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(glyph).size(px(14.)).text_color(theme.text_muted))
                    .child(div().min_w_0().truncate().child(title)),
            )
            .child(div().flex_1())
            .children(actions)
            .when(count > 1, |h| {
                h.child(
                    bhippi_ui::kit::icon_button_sm(format!("side-swap-{ix}"), Icon::Switch, theme)
                        .tooltip(bhippi_ui::kit::tooltip(if ix == 0 {
                            "Move to bottom"
                        } else {
                            "Move to top"
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.side.reverse();
                            this.side_split = 1. - this.side_split;
                            cx.notify();
                        })),
                )
            })
            .child(
                bhippi_ui::kit::icon_button_sm(format!("side-close-{ix}"), Icon::Close, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Close"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_side_tab(tab, window, cx);
                    })),
            );

        let body = match tab {
            PaneTab::Session => self.render_session(theme, window, cx),
            PaneTab::Diff => self.render_diff(theme, window, cx),
            PaneTab::Files => self.render_files(theme, window, cx),
            PaneTab::Terminal => self.render_terminal(theme, cx),
            PaneTab::Browser => match &self.web {
                Some(web) => web.clone().into_any_element(),
                None => super::diff_pane::empty_state(
                    Icon::Globe,
                    "The browser is unavailable",
                    "WebView2 could not start on this PC, so the built-in browser is off.",
                    theme,
                ),
            },
            // Filled in by the usage step; one line until then.
            PaneTab::Usage => {
                bhippi_ui::empty::empty_state(Icon::Gauge, "No usage to show yet", "", theme)
            }
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    pub(super) fn render_error(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = self.error.clone()?;
        Some(
            div()
                .absolute()
                // At the top like the shell's toast, so it never covers the
                // composer.
                .top(px(8.))
                .left_0()
                // Over the chats, clear of the side column: the browser's page
                // is a native window that would hide a toast drawn under it.
                .right(px(if self.side_pane_shown() { self.side_width() } else { 0. }))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .pl_4()
                        .pr_2()
                        .py_2()
                        .rounded(px(RADIUS))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .text_size(px(TEXT_UI))
                        .child(div().text_color(theme.danger).child(message))
                        .child(
                            bhippi_ui::kit::icon_button_sm("dismiss-error", Icon::Close, theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.error = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// The 1 px line between stacked panes, with a taller invisible grip.
fn split_handle(theme: &Theme) -> impl IntoElement {
    let focus_ring = theme.focus_ring;
    div().relative().flex_none().h(px(1.)).w_full().bg(theme.border).child(
        div()
            .id("side-split-handle")
            .absolute()
            .left_0()
            .right_0()
            .top(px(-3.))
            .h(px(7.))
            .cursor(CursorStyle::ResizeRow)
            .hover(move |s| s.bg(gpui::Rgba { a: 0.5, ..focus_ring }))
            .on_drag(SplitDrag, |_, _, _, cx| cx.new(|_| NoGhost)),
    )
}
