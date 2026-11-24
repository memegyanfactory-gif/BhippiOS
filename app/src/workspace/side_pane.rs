//! The side pane (Files, Terminal, Browser, Context) and the error toast.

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
            .h(px(48.))
            .px_3()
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pane_tab = tab;
                        cx.notify();
                    })),
            );
        }

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(320.))
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .child(tabs)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child(format!("{} pane arrives in Phase 5.", self.pane_tab.label())),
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
                        .px_4()
                        .py_2()
                        .rounded(px(10.))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .text_size(px(13.))
                        .child(div().text_color(theme.danger).child(message))
                        .child(icon_button("dismiss-error", "×", theme).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            },
                        ))),
                )
                .into_any_element(),
        )
    }
}
