//! The side pane (Files, Terminal, Browser, Context) and the error toast.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::Theme;
use gpui::{AnyElement, Context, div, prelude::*, px};

use super::sidebar::icon_button;
use super::{PaneTab, Workspace};

impl Workspace {
    pub(super) fn render_side_pane(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut tabs = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(44.))
            .pl_2()
            .pr_1p5()
            .border_b_1()
            .border_color(theme.border);

        for tab in PaneTab::ALL {
            let selected = self.pane_tab == tab;
            let hover_bg = theme.bg_hover;
            tabs = tabs.child(
                div()
                    .id(tab.label())
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px_2p5()
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(theme.bg_active))
                    .when(!selected, |s| {
                        s.text_color(theme.text_muted).hover(move |s| s.bg(hover_bg))
                    })
                    .child(tab.label())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_side_tab(tab, window, cx);
                    })),
            );
        }
        tabs = tabs.child(div().flex_1()).child(
            icon_button("close-side-pane", Icon::Close, theme).on_click(cx.listener(
                |this, _, window, cx| {
                    let tab = this.pane_tab;
                    this.toggle_side_tab(tab, window, cx);
                },
            )),
        );

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(if self.pane_tab == PaneTab::Terminal { 520. } else { 340. }))
            .h_full()
            .bg(theme.panel)
            .rounded_br(px(self.frame_radius))
            .border_l_1()
            .border_color(theme.border)
            .child(tabs)
            .child(
                div().flex().flex_col().flex_1().min_h_0().child(match self.pane_tab {
                    PaneTab::Files => self.render_files(theme, cx),
                    PaneTab::Context => self.render_context(theme, cx),
                    PaneTab::Terminal => self.render_terminal(theme, cx),
                    PaneTab::Browser => div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .p_6()
                        .child(icon(Icon::Globe).size(px(28.)).text_color(theme.text_faint))
                        .child(div().text_size(px(14.)).child("Browse with your agents"))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(theme.text_muted)
                                .text_center()
                                .child("The browser pane is being built."),
                        )
                        .into_any_element(),
                }),
            )
    }

    pub(super) fn render_error(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = self.error.clone()?;
        Some(
            div()
                .absolute()
                .bottom_4()
                .left_0()
                .right_0()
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
                        .rounded(px(10.))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .text_size(px(13.))
                        .child(div().text_color(theme.danger).child(message))
                        .child(icon_button("dismiss-error", Icon::Close, theme).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            }),
                        )),
                )
                .into_any_element(),
        )
    }
}
