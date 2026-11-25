//! The full browser window the dock's Browser icon opens: the same browser
//! view as the project window's Browser pane, framed like a window over the
//! desktop. Also decides, every frame, whether the page (a native child
//! window that GPUI cannot draw over) may be on screen at all.

use std::time::Instant;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::active_theme;
use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};

use super::motion::lerp;
use super::{Shell, TITLE_BAR_HEIGHT, WINDOW_RADIUS, window_control};
use crate::browser::WebServices;
use crate::workspace::PaneTab;

impl Shell {
    pub fn web(&self) -> Option<&WebServices> {
        self.web.as_ref()
    }

    /// Opens the browser window (the projects window steps aside).
    pub fn open_browser(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.window_open = false;
        self.browser_open = true;
        self.sync_video(cx);
        cx.notify();
    }

    pub fn close_browser(&mut self, cx: &mut Context<Self>) {
        self.browser_open = false;
        self.sync_video(cx);
        cx.notify();
    }

    /// Lets the page show only where nothing GPUI draws can cover it: its
    /// window is fully open (not moving) and no menu, picker, settings or
    /// intro is up.
    pub(super) fn place_browser(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(view) = self.browser_view.clone() else { return };
        let covered = self.settings_fx.is_visible(now)
            || self.picker_fx.is_visible(now)
            || self.menu_fx.is_visible(now)
            || self.orchestrator.fx.is_visible(now)
            || self.workspace.read(cx).is_handoff_open()
            || self.workspace.read(cx).is_bypass_confirm_open()
            || self.workspace.read(cx).is_remove_worktree_open()
            || self.palette.open
            || self.intro.is_some();
        let settled = |fx: &super::motion::Presence| fx.is_shown() && !fx.is_animating(now);
        let in_pane = self.window_open
            && settled(&self.window_fx)
            && self.workspace.read(cx).is_side_shown(PaneTab::Browser);
        let in_window = self.browser_open && settled(&self.browser_fx);
        let allowed = !covered && (in_pane || in_window);
        // The page's bottom corners follow the rounded corners they sit on:
        // both in the browser window, the bottom-right one in the pane when
        // the Browser pane is at the bottom of the side column.
        let corners = if in_window {
            let r = if self.maximized { 0. } else { (WINDOW_RADIUS - 1.).max(0.) };
            (r, r)
        } else {
            (0., self.workspace.read(cx).browser_corner_radius())
        };
        view.update(cx, |view, cx| {
            view.set_corner_radius(corners, cx);
            view.set_allowed(allowed, cx);
        });
    }

    pub(super) fn render_browser_window(
        &self,
        window: &mut Window,
        shown: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = active_theme(window, cx);
        let (top, side, bottom) = if self.maximized { (30., 0., 0.) } else { (46., 28., 92.) };
        let radius = if self.maximized { 0. } else { WINDOW_RADIUS };
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let (x, y, w, h) = (side, top, vw - 2. * side, vh - top - bottom);
        // Scales from 96% and fades, in place.
        let s = lerp(0.96, 1., shown);
        let (x, y, w, h) = (x + w * (1. - s) / 2., y + h * (1. - s) / 2., w * s, h * s);
        let opacity = shown;
        let body = match &self.browser_view {
            Some(view) => view.clone().into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(theme.text_muted)
                .child(icon(Icon::Globe).size(px(28.)).text_color(theme.text_faint))
                .child("The built-in browser needs WebView2, which could not start.")
                .into_any_element(),
        };
        let title_bar = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TITLE_BAR_HEIGHT))
            .pl_4()
            .gap_2()
            .bg(theme.bg_sidebar)
            .rounded_t(px((radius - 1.).max(0.)))
            .border_b_1()
            .border_color(theme.border)
            .child(icon(Icon::Globe).size(px(15.)).text_color(theme.text_muted))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Browser"))
            .child(div().flex_1())
            .child(
                window_control("browser-win-hide", Icon::Minimize, false, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.close_browser(cx))),
            )
            .child(
                window_control("browser-win-close", Icon::Close, true, &theme)
                    .when(!self.maximized, |b| b.rounded_tr(px((radius - 1.).max(0.))))
                    .on_click(cx.listener(|this, _, _, cx| this.close_browser(cx))),
            );

        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .opacity(opacity)
            .when(shown < 1., |frame| frame.overflow_hidden())
            .flex()
            .flex_col()
            .rounded(px(radius))
            .bg(theme.panel)
            .when(!self.maximized, |frame| frame.border_1().border_color(theme.window_border))
            .shadow_2xl()
            .child(title_bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .rounded_b(px((radius - 1.).max(0.)))
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }
}
