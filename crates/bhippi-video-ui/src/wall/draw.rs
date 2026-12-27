//! How the wall is drawn: a search field and the order above it, the rows,
//! and under every picture its name and what it is.

use bhippi_ui::empty::{EmptyVisual, empty_view};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, icon_button, menu_row, popover, tooltip};
use bhippi_ui::layer;
use bhippi_ui::scrollbar::{self, Axis};
use bhippi_ui::status::motion;
use bhippi_ui::theme::{
    ICON_SM, RADIUS, SPACE_LG, SPACE_MD, SPACE_XL, TEXT_META, TEXT_UI, Theme, active_theme,
    with_alpha,
};
use gpui::{
    AnyElement, BorderStyle, ClickEvent, Corners, FontWeight, MouseButton, MouseMoveEvent,
    Stateful, canvas, div, quad, rgb, transparent_black,
};

use super::rows::Cell;
use super::*;
use crate::room::in_room;
use crate::words;

/// Under each picture: its name, what it is, and the gap to the next row.
pub(super) const BELOW: f32 = 62.;
const HEAD: f32 = 54.;
const SIDES: f32 = SPACE_XL;
const ROUND: f32 = 10.;
/// So long a picture takes to appear.
const APPEARS: f32 = 0.16;
/// A card narrower than this says less.
const NARROW: f32 = 150.;

impl Render for Wall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for image in self.old.drain(..) {
            cx.drop_image(image, Some(window));
        }
        if std::mem::take(&mut self.keys) {
            window.focus(&self.focus);
        }
        let body = if self.cards.is_empty() {
            self.nothing(&theme)
        } else {
            let view = cx.entity();
            let rows = in_room(move |room, window, cx| {
                view.update(cx, |this, cx| this.all_rows(f32::from(room.width), window, cx))
            });
            rows.size_full().into_any_element()
        };
        div()
            .id("video-wall")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| window.focus(&this.focus)),
            )
            .size_full()
            .flex()
            .flex_col()
            .when(!self.cards.is_empty(), |d| d.child(self.head(&theme, window, cx)))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl Wall {
    fn nothing(&self, theme: &Theme) -> AnyElement {
        if !self.found {
            // Most folders are gone through before anybody could read it.
            return div().into_any_element();
        }
        empty_view(
            EmptyVisual::Icon(Icon::Film),
            "No videos yet",
            "Videos in this folder show up here, also those your agents make.",
            None,
            theme,
        )
    }

    fn head(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.search.focus_handle(cx).is_focused(window);
        let (all, some) = (self.cards.len(), self.shown.len());
        let count = match (all, some) {
            (1, 1) => "1 video".to_string(),
            (a, s) if a == s => format!("{a} videos"),
            (a, s) => format!("{s} of {a}"),
        };
        let search = div()
            .flex_1()
            .max_w(px(220.))
            .min_w(px(96.))
            .h(px(30.))
            .px(px(SPACE_MD + 1.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(RADIUS))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(if focused { theme.focus_ring } else { theme.bg_raised })
            // Pressed here, the keys go into the field.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(icon(Icon::Search).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
            .child(div().flex_1().min_w_0().child(self.search.clone()));
        div()
            .flex_none()
            .h(px(HEAD))
            .px(px(SIDES))
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .child(search)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(count),
            )
            .child(self.orders(theme, cx))
    }

    fn orders(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let now = Order::ALL.iter().find(|(o, _)| *o == self.order).map_or("", |(_, name)| name);
        let list = self.ordering.then(|| {
            let rows = Order::ALL.iter().map(|(order, name)| {
                let (order, on) = (*order, *order == self.order);
                menu_row(format!("video-order-{name}"), None, *name, None, on, theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_order(order, cx)))
            });
            let rows: Vec<_> = rows.collect();
            layer(
                div()
                    .absolute()
                    .top(px(34.))
                    .right_0()
                    .child(popover("video-orders", theme).w(px(168.)).children(rows))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.ordering = false;
                        cx.notify();
                    })),
            )
        });
        div()
            .relative()
            .flex_none()
            .child(
                icon_button("video-order", Icon::Order, self.ordering, theme)
                    .tooltip(tooltip(now))
                    // The list closes itself when pressed beside.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ordering = !this.ordering;
                        cx.notify();
                    })),
            )
            .children(list)
    }

    fn all_rows(
        &mut self,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = active_theme(window, cx);
        self.lay(wide - SIDES * 2.0, cx);
        self.fetch(cx);
        if self.shown.is_empty() {
            return div()
                .px(px(SIDES))
                .pt(px(SPACE_XL))
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child("Nothing with that name")
                .into_any_element();
        }
        let chosen = self.chosen.filter(|_| self.focus.is_focused(window));
        let mut cards = Vec::new();
        for row in &self.rows[self.in_view(0.1)] {
            for cell in &row.cells {
                cards.push(self.card(row, cell, chosen == Some(cell.film), &theme, cx));
            }
        }
        let high = self.rows.last().map_or(0.0, |r| r.top + r.high + BELOW);
        let bar = scrollbar::for_handle(
            "video-wall-bar",
            Axis::Vertical,
            &self.scroll,
            &theme,
            window,
            cx,
        );
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("video-wall-rows")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    // A little room, or the ring of the first row is cut off.
                    .pt(px(2.))
                    .child(div().relative().w_full().h(px(high)).children(cards)),
            )
            .children(bar)
            .into_any_element()
    }

    fn card(
        &self,
        row: &Row,
        cell: &Cell,
        chosen: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let card = &self.cards[self.shown[cell.film]];
        let film = card.found.path.clone();
        let peek = self.peek.as_ref().filter(|p| p.film == film);
        let end = card.facts().map_or(0, |f| f.end);
        let ring = match (chosen, peek) {
            (true, _) => Some(theme.focus_ring),
            (_, Some(_)) => Some(theme.text_faint),
            _ => None,
        };
        let (still, since) = match &card.picture {
            Picture::Here(image, since) => (Some(image.clone()), since.elapsed().as_secs_f32()),
            _ => (None, 0.0),
        };
        let image = peek.and_then(|p| p.at(end)).or(still);
        let there = if motion(cx) { (since / APPEARS).min(1.0) } else { 1.0 };
        let never = matches!(card.picture, Picture::Never);
        let part = peek.map(|p| p.part);

        let picture = canvas(
            |_, _, _| {},
            move |b, (), window, _| {
                if let Some(image) = image {
                    let _ = window.paint_image(b, Corners::all(px(ROUND)), image, 0, false);
                    if there < 1.0 {
                        window.request_animation_frame();
                    }
                }
            },
        );
        let over = canvas(
            |_, _, _| {},
            move |b, (), window, _| {
                if let Some(ring) = ring {
                    window.paint_quad(quad(
                        b.dilate(px(2.)),
                        px(ROUND + 2.),
                        transparent_black(),
                        px(2.),
                        ring,
                        BorderStyle::default(),
                    ));
                }
                if let Some(part) = part {
                    // Between the round corners.
                    let from = b.left() + px(6.);
                    let long = (b.size.width - px(12.)) * part;
                    let line = gpui::Bounds {
                        origin: point(from, b.bottom() - px(4.)),
                        size: gpui::size(long, px(2.5)),
                    };
                    window.paint_quad(quad(
                        line,
                        px(1.25),
                        rgb(0xf2f2f2),
                        px(0.),
                        transparent_black(),
                        BorderStyle::default(),
                    ));
                }
            },
        );
        let length = card.facts().filter(|f| f.end > 0).map(|f| {
            div()
                .absolute()
                .right(px(8.))
                .bottom(px(8.))
                .h(px(18.))
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(with_alpha(rgb(0x000000), 0.66))
                .text_size(px(11.))
                .text_color(rgb(0xf2f2f2))
                .child(words::length(f.end))
        });
        let (left, wide) = (px(SIDES + cell.left), cell.wide);
        let (on, off, open) = (film.clone(), film.clone(), film);
        let frame = div()
            .id("picture")
            .relative()
            .w_full()
            .h(px(row.high))
            .rounded(px(ROUND))
            .bg(theme.bg_raised)
            .cursor_pointer()
            .child(div().size_full().opacity(there).child(picture.size_full()))
            .when(never, |d| {
                d.flex().items_center().justify_center().child(
                    div()
                        .absolute()
                        .child(icon(Icon::Film).size(px(22.)).text_color(theme.text_faint)),
                )
            })
            .children(length)
            .child(over.absolute().top_0().left_0().size_full())
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let from = this.scroll.bounds().left() + left;
                this.peek(&on, along(e.position.x, from, wide), cx);
            }))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if !over {
                    this.peek_away(&off, cx);
                }
            }));
        let place = &card.found.place;
        let whole =
            if place.is_empty() { card.name.to_string() } else { format!("{place}/{}", card.name) };
        div()
            .id(("video", cell.film))
            .absolute()
            .left(left)
            .top(px(row.top))
            .w(px(wide))
            .child(frame)
            .child(
                div()
                    .id("name")
                    .pt(px(SPACE_MD))
                    .px(px(2.))
                    .cursor_pointer()
                    .tooltip(tooltip(whole))
                    .child(
                        div()
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(card.name.clone()),
                    )
                    .child(
                        div()
                            .pt(px(1.))
                            .ellipsis()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(card.about(wide)),
                    ),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(&open, cx)))
    }
}

impl Card {
    /// `1920 × 1080 · 48 MB`, or less where there is no room.
    fn about(&self, wide: f32) -> String {
        let weight = words::weight(self.found.weight);
        match self.facts() {
            _ if matches!(self.picture, Picture::Never) => "Cannot be shown".into(),
            None => weight,
            Some(f) if wide < NARROW => words::shape(f.size),
            Some(f) => format!("{} · {weight}", words::size(f.size)),
        }
    }
}

impl Peek {
    /// What the film shows where the mouse is.
    fn at(&self, end: i64) -> Option<Arc<RenderImage>> {
        let at = (f64::from(self.part) * end as f64) as i64;
        let i = self.pictures.partition_point(|(from, _)| *from <= at).saturating_sub(1);
        self.pictures.get(i).map(|(_, image)| image.clone())
    }
}
