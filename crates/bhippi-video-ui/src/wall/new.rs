//! A new video: the button on the wall, and the shapes to choose from.

use bhippi_ui::icons::Icon;
use bhippi_ui::kit::{icon_button, menu_row, menu_separator, outline_button, popover, tooltip};
use bhippi_ui::layer;
use bhippi_ui::theme::{SPACE_MD, SPACE_XS, Theme};
use gpui::{AnyElement, Context, IntoElement, MouseButton, div, prelude::*, px};

use super::{Wall, WallEvent};
use crate::desk::shapes::{SHAPES, shape_tile};

/// How wide the menu is.
const WIDE: f32 = 258.;

impl Wall {
    /// `short`: only its sign.
    pub(super) fn new_button(
        &self,
        short: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let press = cx.listener(|this: &mut Self, _: &gpui::ClickEvent, _, cx| {
            this.news = !this.news;
            cx.notify();
        });
        // The menu closes itself when pressed beside.
        let button: AnyElement = if short {
            icon_button("video-new", Icon::Plus, self.news, theme)
                .tooltip(tooltip("New video"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(press)
                .into_any_element()
        } else {
            outline_button("video-new", Some(Icon::Plus), "New video", theme)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(press)
                .into_any_element()
        };
        let menu = self.news.then(|| self.new_menu(theme, cx));
        div().relative().flex_none().child(button).children(menu)
    }

    fn new_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut rows = Vec::new();
        for shapes in SHAPES.chunks(4) {
            let mut row = div().flex().gap(px(SPACE_XS));
            for shape in shapes {
                let size = shape.1;
                let pick = cx.listener(move |this, _, _, cx| this.make(WallEvent::New(size), cx));
                row = row.child(shape_tile(shape, false, 20., theme).on_click(pick));
            }
            rows.push(row);
        }
        let ask = menu_row(
            "video-new-ask",
            Some(Icon::Sparkles),
            "Let the agents make one",
            None,
            false,
            theme,
        )
        .on_click(cx.listener(|this, _, _, cx| this.make(WallEvent::Ask, cx)));
        layer(
            div()
                .absolute()
                .top(px(36.))
                .right_0()
                .child(
                    popover("video-news", theme)
                        .w(px(WIDE))
                        .p(px(SPACE_MD))
                        .gap(px(SPACE_XS))
                        .children(rows)
                        .child(menu_separator(theme))
                        .child(ask),
                )
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.news = false;
                    cx.notify();
                })),
        )
    }

    fn make(&mut self, what: WallEvent, cx: &mut Context<Self>) {
        self.news = false;
        cx.emit(what);
        cx.notify();
    }
}
