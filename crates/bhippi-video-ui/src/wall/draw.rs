//! How the wall is drawn: a search field, the order and the button for a new
//! video above it, the rows, and under every picture its name and what it is.

use bhippi_ui::empty::{EmptyVisual, empty_view};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{
    Ellipsis as _, icon_button, icon_button_sm, menu_row, menu_separator, popover, tooltip,
};
use bhippi_ui::layer;
use bhippi_ui::status::motion;
use bhippi_ui::text_input::Down;
use bhippi_ui::theme::{
    ICON_SM, MENU_ROW_H, RADIUS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_META,
    TEXT_UI, Theme, active_theme, with_alpha,
};
use gpui::{
    AnyElement, BorderStyle, ClickEvent, Corners, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, Stateful, canvas, div, quad, rgb, transparent_black,
};

use super::rows::Cell;
use super::*;
use crate::agents::Stands;
use crate::desk::mates::draw as pointer;
use crate::line::brush::Brush;
use crate::parts::bar;
use crate::words;
use bhippi_ui::room::in_room;

/// Under each picture: its name, what it is, and the gap to the next row.
pub(super) const BELOW: f32 = 62.;
/// What stands over the rows of a group.
pub(super) const HEADING: f32 = 32.;
pub(crate) const HEAD: f32 = 54.;
/// In less room the button for a new video is only its sign.
const SHORT: f32 = 430.;
const SIDES: f32 = SPACE_XL;
const ROUND: f32 = 10.;
/// So long a picture takes to appear.
const APPEARS: f32 = 0.16;
/// A card narrower than this says less, and one that is narrower still only
/// its shape.
const NARROW: [f32; 2] = [200., 132.];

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
            self.nothing(&theme, cx)
        } else {
            let view = cx.entity();
            let rows = in_room(move |room, window, cx| {
                view.update(cx, |this, cx| this.all_rows(f32::from(room.width), window, cx))
            });
            rows.size_full().into_any_element()
        };
        let view = cx.entity();
        let head = in_room(move |room, window, cx| {
            view.update(cx, |this, cx| this.head(f32::from(room.width), window, cx))
        });
        div()
            .id("video-wall")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| window.focus(&this.focus)),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .when(!self.cards.is_empty(), |d| d.child(head.flex_none().w_full().h(px(HEAD))))
            .child(div().flex_1().min_h_0().child(body))
            .children(self.said_card(&theme))
            .children(self.card_menu(&theme, cx))
    }
}

impl Wall {
    fn nothing(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if !self.found {
            // Most folders are gone through before anybody could read it.
            return div().into_any_element();
        }
        empty_view(
            EmptyVisual::Icon(Icon::Film),
            "No videos yet",
            "Videos in this folder show up here, also those your agents make.",
            Some(self.new_button(false, theme, cx).into_any_element()),
            theme,
        )
    }

    fn head(
        &mut self,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // What is counted here is found out there.
        self.lay(wide - SIDES * 2., cx);
        self.find_marked(window);
        let theme = &active_theme(window, cx);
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
            .capture_action(cx.listener(|this, _: &Down, window, cx| this.leave_search(window, cx)))
            .child(icon(Icon::Search).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
            .child(div().flex_1().min_w_0().child(self.search.clone()));
        div()
            .size_full()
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
            .child(self.new_button(wide < SHORT, theme, cx))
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
            let list = popover("video-orders", theme)
                .w(px(188.))
                .children(rows)
                .child(menu_separator(theme))
                .child(self.takes(theme, cx));
            layer(div().absolute().top(px(34.)).right_0().child(list).on_mouse_down_out(
                cx.listener(|this, _, _, cx| {
                    this.ordering = false;
                    cx.notify();
                }),
            ))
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
                        if this.ordering {
                            this.weigh(false, cx);
                        }
                        cx.notify();
                    })),
            )
            .children(list)
    }

    /// What previews take on the disk, and away with them.
    fn takes(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fact = div()
            .flex_1()
            .min_w_0()
            .flex()
            .gap(px(SPACE_SM))
            .text_size(px(TEXT_META))
            .child(div().text_color(theme.text_faint).child("Previews"))
            .children(self.takes.map(|n| {
                let n = if n == 0 { "none".to_string() } else { words::weight(n) };
                div().text_color(theme.text_muted).child(n)
            }));
        let clear = self.takes.is_some_and(|n| n > 0).then(|| {
            icon_button_sm("video-previews-clear", Icon::Trash, theme)
                .tooltip(tooltip("Delete them. They are made again when needed."))
                .on_click(cx.listener(|this, _, _, cx| this.weigh(true, cx)))
        });
        div()
            .h(px(MENU_ROW_H))
            .pl(px(SPACE_MD))
            .pr(px(SPACE_XS))
            .flex()
            .items_center()
            .child(fact)
            .children(clear)
    }

    /// Counts what previews take, after deleting them when asked to.
    fn weigh(&mut self, clear: bool, cx: &mut Context<Self>) {
        let folder = self.copies.clone();
        let count = cx.background_spawn(async move {
            if clear {
                copies::clear(&folder);
            }
            copies::takes(&folder)
        });
        cx.spawn(async move |this, cx| {
            let takes = count.await;
            let _ = this.update(cx, |this, cx| {
                this.takes = Some(takes);
                cx.notify();
            });
        })
        .detach();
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
        let heads = self.heads.iter().map(|(top, text)| {
            div()
                .absolute()
                .left(px(SIDES + 2.))
                .top(px(*top))
                .h(px(HEADING - 8.))
                .flex()
                .items_center()
                .text_size(px(TEXT_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .child(*text)
        });
        let heads: Vec<_> = heads.collect();
        let mut cards = Vec::new();
        for row in &self.rows[self.in_view(0.1)] {
            for cell in &row.cells {
                cards.push(self.card(row, cell, chosen == Some(cell.film), &theme, cx));
            }
        }
        let high = self.rows.last().map_or(0.0, |r| r.top + r.high + BELOW);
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
                    .child(div().relative().w_full().h(px(high)).children(heads).children(cards)),
            )
            .child(bar("video-wall-bar", &self.scroll))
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
        let touched = peek.is_some() || self.menu_of().is_some_and(|p| p == film);
        let ring = match (chosen, touched) {
            (true, _) => Some(theme.focus_ring),
            (_, true) => Some(theme.text_faint),
            _ => None,
        };
        let (still, since) = match &card.picture {
            Some((image, since)) => (Some(image.clone()), since.elapsed().as_secs_f32()),
            None => (None, 0.0),
        };
        let image = peek.and_then(|p| p.at(end)).or(still);
        let there = if motion(cx) { (since / APPEARS).min(1.0) } else { 1.0 };
        let bare = image.is_none() && matches!(card.stand, Stand::Never | Stand::Empty);
        let sign = if card.stand == Stand::Never { Icon::AlertTriangle } else { Icon::Film };
        let part = peek.filter(|_| end > 0).map(|p| p.part);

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
        let works = agents::on_card(&film, cx);
        let pointers = (!works.is_empty()).then(|| {
            let (works, theme, moves) = (works.clone(), *theme, motion(cx));
            let paint = move |b, (), window: &mut Window, cx: &mut App| {
                let now = Instant::now();
                let mut brush = Brush::new(b, window, cx);
                let [wide, high] = [brush.wide(), brush.high()];
                for (who, at) in &works {
                    let [x, y] = if moves { at.now(now) } else { at.to };
                    pointer::on_card(&mut brush, [x * wide, y * high], who, &theme);
                }
                if moves && works.iter().any(|(_, at)| at.moves(now)) {
                    window.request_animation_frame();
                }
            };
            canvas(|_, _, _| {}, paint).absolute().inset_0()
        });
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
        let (on, off, open, menu) = (film.clone(), film.clone(), film.clone(), film.clone());
        let frame = div()
            .id("picture")
            .relative()
            .w_full()
            .h(px(row.high))
            .rounded(px(ROUND))
            .bg(theme.bg_raised)
            .cursor_pointer()
            .child(div().size_full().opacity(there).child(picture.size_full()))
            .when(bare, |d| {
                d.flex().items_center().justify_center().child(
                    div().absolute().child(icon(sign).size(px(22.)).text_color(theme.text_faint)),
                )
            })
            .children(length)
            .children(pointers)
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
        let (mut about, trouble) = card.about(wide);
        let ink = if trouble { theme.warn } else { theme.text_faint };
        let warns = trouble.then(|| icon(Icon::AlertTriangle).size(px(12.)).text_color(ink));
        let busy = working(&works, wide).filter(|_| !trouble);
        let dot = busy.is_some().then(|| div().size(px(6.)).rounded_full().bg(theme.accent_green));
        if let Some(busy) = busy {
            about = busy;
        }
        let below = div()
            .pt(px(1.))
            .flex()
            .items_center()
            .gap(px(SPACE_XS + 1.))
            .text_size(px(TEXT_META))
            .text_color(ink)
            .children(warns.map(|w| w.flex_none()))
            .children(dot.map(|d| d.flex_none()))
            .child(div().min_w_0().ellipsis().child(about));
        let words = match self.name_field(&film, theme) {
            Some(field) => {
                div().pt(px(SPACE_MD - 1.)).child(field).child(below.px(px(2.))).into_any_element()
            }
            None => div()
                .id("name")
                .pt(px(SPACE_MD))
                .px(px(2.))
                .cursor_pointer()
                .tooltip(tooltip(card.whole_place()))
                .child(
                    div()
                        .ellipsis()
                        .text_size(px(TEXT_UI))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(card.name.clone()),
                )
                .child(below)
                .into_any_element(),
        };
        div()
            .id(("video", cell.film))
            .absolute()
            .left(left)
            .top(px(row.top))
            .w(px(wide))
            .child(frame)
            .child(words)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.open_menu(e.position, menu.clone(), cx);
                }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(&open, cx)))
    }
}

/// Who works on it right now, in place of what it is.
fn working(who: &[(Who, Stands)], wide: f32) -> Option<String> {
    let name = |i: usize| &*who[i].0.name;
    Some(match who.len() {
        0 => return None,
        _ if wide < NARROW[1] => "Working".into(),
        1 => format!("{} working", name(0)),
        2 if wide >= NARROW[0] => format!("{} and {} working", name(0), name(1)),
        n => format!("{n} agents working"),
    })
}

impl Card {
    /// `1920 × 1080 · 48 MB`, or `16:9 · Today · Mercury` of a video that can
    /// be edited; less where there is no room. And whether it is something
    /// that is wrong with it.
    fn about(&self, wide: f32) -> (String, bool) {
        let made = self.group == Group::Made;
        if self.stand == Stand::Never {
            let why = if made { "A mistake in its text" } else { "Cannot be shown" };
            return (why.into(), true);
        }
        match self.known.as_ref().map_or(0, Known::missing) {
            0 => {}
            1 => return ("1 file missing".into(), true),
            n => return (format!("{n} files missing"), true),
        }
        let size = self.facts().map(|f| f.size);
        if let Some(size) = size.filter(|_| wide < NARROW[1]) {
            return (words::shape(size), false);
        }
        let mut all: Vec<String> = Vec::new();
        if made {
            if self.stand == Stand::Empty {
                all.push("Empty".into());
            }
            all.extend(size.map(words::shape));
            all.push(words::day(self.found.changed, crate::cut::now() / 1_000));
            let by = self.known.as_ref().and_then(|k| k.name.as_ref()?.by.clone());
            all.extend(by.filter(|_| wide >= NARROW[0]));
        } else {
            all.extend(size.map(words::size));
            all.push(words::weight(self.found.weight));
        }
        (all.join(" · "), false)
    }

    /// Its name, and where it lies.
    fn whole_place(&self) -> String {
        let place = &self.found.place;
        let file = self.found.path.file_name().unwrap_or_default().to_string_lossy();
        let file = if place.is_empty() { file.into_owned() } else { format!("{place}/{file}") };
        if self.group == Group::Made { format!("{}\n{file}", self.name) } else { file }
    }
}

impl Peek {
    /// What the video shows where the mouse is.
    fn at(&self, end: i64) -> Option<Arc<RenderImage>> {
        let pictures = match &self.of {
            Looks::Film(pictures) => pictures,
            Looks::Made { last, .. } => return last.clone(),
        };
        let at = (f64::from(self.part) * end as f64) as i64;
        let i = pictures.partition_point(|(from, _)| *from <= at).saturating_sub(1);
        pictures.get(i).map(|(_, image)| image.clone())
    }
}
