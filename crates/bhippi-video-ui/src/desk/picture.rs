//! The picture with what lies over it: guides, what is said for a moment,
//! what went wrong.

use std::time::Instant;

use bhippi_ui::empty::{EmptyVisual, empty_view};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::outside;
use bhippi_ui::status::motion;
use bhippi_ui::theme::{
    RADIUS_SURFACE, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, TEXT_HEADING, TEXT_UI,
    Theme, with_alpha,
};
use gpui::{
    AnyElement, Bounds, BoxShadow, Context, Corners, CursorStyle, DevicePixels, Div, ExternalPaths,
    FontWeight, IntoElement, MouseButton, MouseDownEvent, Pixels, RenderImage, Rgba, SharedString,
    Size, Window, canvas, div, fill, pattern_slash, point, prelude::*, px, relative, rgb, rgba,
    size,
};

use super::Desk;
use super::notes::EDGE;
use crate::cut::FileTrouble;
use crate::film_view::draw::{action, checks, fitted};
use crate::library::Shelf;
use crate::parts::lifted;
use crate::thing::Thing;

/// Over and under the picture together.
const OVER: f32 = 30.;
pub(super) const ROUND: f32 = 5.;
/// Another shape comes in so long, in seconds.
const MORPHS: f32 = 0.36;

/// Which part of an image fills a frame of this shape without being pulled
/// out of shape.
pub(super) fn covering(image: Size<DevicePixels>, frame: Size<Pixels>) -> Bounds<DevicePixels> {
    let [w, h] = [image.width.0, image.height.0].map(|n| n.max(1) as f32);
    let shape = f32::from(frame.width) / f32::from(frame.height).max(1.);
    let (own, all) =
        (w / h, Bounds { origin: point(DevicePixels(0), DevicePixels(0)), size: image });
    // As good as the same: all of it.
    if (own / shape - 1.).abs() < 0.012 {
        return all;
    }
    let [part_w, part_h] = if own > shape { [h * shape, h] } else { [w, w / shape] };
    let whole = |n: f32| DevicePixels(n.round() as i32);
    Bounds {
        origin: point(whole((w - part_w) / 2.), whole((h - part_h) / 2.)),
        size: size(whole(part_w.max(1.)), whole(part_h.max(1.))),
    }
}

impl Desk {
    /// The picture on a ground of this size. `inner`: from where on it may be
    /// from the left, and how wide.
    pub(super) fn stage(
        &mut self,
        [wide, h]: [f32; 2],
        inner: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.cut.read(cx).is_open();
        let empty = open && self.line.read(cx).place().is_empty();
        let lit = lifted(theme, 0.02);
        let ground = div()
            .id("video-stage")
            .relative()
            .size_full()
            .rounded(px(RADIUS_SURFACE - 2.))
            .drag_over::<Thing>(move |s, _, _, _| s.bg(lit))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(lit))
            .on_drop(cx.listener(|this, thing: &Thing, _, cx| this.put(thing.clone(), cx)));
        let mistake = self.cut.read(cx).unread().filter(|_| empty).map(|u| u.why.clone());
        if let Some(why) = mistake.filter(|_| self.cut.read(cx).is_blank()) {
            let (text, why) = (why.to_string(), FileTrouble::Mistake(why));
            let show = action("video-show-mistake", Icon::Code, "Show the mistake", theme)
                .on_click(cx.listener(move |this, _, w, cx| this.help_file(&why, w, cx)))
                .into_any_element();
            let title = "The text of this video has a mistake";
            let card = card(title, format!("{text}."), Some(show), [inner[0], inner[1], h], theme);
            return ground.child(card).children(self.pill(theme)).into_any_element();
        }
        if empty && !self.line.read(cx).is_held() {
            let (title, text) = if self.line.read(cx).comp().is_some() {
                ("Nothing in this comp yet", "Whatever you put on the timeline now goes into it.")
            } else {
                (
                    "Nothing in this video yet",
                    "Say in the chat what it should be, or begin with your own files.",
                )
            };
            let shut = self.library.read(cx).shelf().is_none();
            let open = shut.then(|| {
                action("video-open-media", Icon::Plus, "Add media", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.open_shelf(Shelf::Media, cx)))
                    .into_any_element()
            });
            let empty = empty_view(EmptyVisual::Icon(Icon::Film), title, text, open, theme);
            let falls = self.falling(Some(self.frame.get()), window);
            let [left, right] = [inner[0], wide - inner[0] - inner[1]].map(|n| px(n.max(0.)));
            let empty =
                div().size_full().pl(left).pr(right).opacity(self.falls.after()).child(empty);
            return ground
                .child(empty)
                .children(falls)
                .children(self.pill(theme))
                .into_any_element();
        }
        let over = if self.full { 0. } else { OVER };
        let [fw, fh] = self.frame_now([inner[1], h - over], window, cx);
        let [left, top] = [inner[0] + (inner[1] - fw) / 2., (h - fh) / 2.];
        let place = [left, top, fw, fh];
        let touch = open.then(|| self.touch_layer(place, [wide, h], cx));
        // A card does not stand on the buttons at the left.
        let from = (inner[0] - 10.).max(EDGE);
        let room = [from, EDGE, wide - EDGE, h - EDGE];
        let notes = open.then(|| self.notes_layer(place, room, theme, window, cx));
        let falls = self.falling(None, window);
        let frame = open.then(|| {
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(fw))
                .h(px(fh))
                .rounded(px(if self.full { 0. } else { ROUND }))
                .when(!self.full, |d| {
                    d.shadow(vec![BoxShadow {
                        color: rgba(if theme.is_dark() { 0x00000070 } else { 0x00000038 }).into(),
                        offset: point(px(0.), px(10.)),
                        blur_radius: px(40.),
                        spread_radius: px(0.),
                    }])
                })
                .child(self.picture(theme, cx).size_full())
                .children(falls)
                .when(self.guides, |d| d.children(guides(fw / fh)))
        });
        let speed = self.speed();
        let tag = (self.plays() && speed != 1.0).then(|| {
            let sign = if speed < 0.0 { "\u{2212}" } else { "" };
            div()
                .h(px(24.))
                .px(px(9.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(rgba(0x000000aa))
                .text_size(px(11.5))
                .text_color(rgb(0xdddddd))
                .child(format!("{sign}{}\u{d7}", speed.abs()))
        });
        let follows = self.follow_tag(theme, cx);
        let tags = (tag.is_some() || follows.is_some()).then(|| {
            div()
                .absolute()
                .right(px(10.))
                .bottom(px(10.))
                .flex()
                .gap(px(6.))
                .children(tag)
                .children(follows)
        });
        let trouble = self.player.trouble.clone().map(|t| {
            let text = format!("{} {}", t.message, t.fix).trim().to_string();
            let again = action("video-again", Icon::Refresh, "Try again", theme)
                .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
            let room = [inner[0], inner[1], h];
            card("This video cannot be shown", text, Some(again.into_any_element()), room, theme)
        });
        let hole = (open && trouble.is_none() && !self.draws())
            .then(|| self.hole([inner[0], inner[1], h], theme, cx))
            .flatten();
        ground
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| this.touch_down(e, cx)),
            )
            .on_mouse_move(cx.listener(|this, e, _, cx| this.touch_over(e, cx)))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over {
                    this.touch_left(cx);
                }
            }))
            .on_click(cx.listener(|this, e, _, cx| this.touch_click(e, cx)))
            .when_some(self.touch.cursor(), |d, cursor| d.cursor(cursor))
            .children(frame)
            .children(touch.into_iter().flatten())
            .children(notes.into_iter().flatten())
            .children(tags)
            .children(trouble)
            .children(hole)
            .children(self.pill(theme))
            .into_any_element()
    }

    /// How large the picture is now, in points: as large as there is room, and
    /// on its way there when the video has just got another shape.
    fn frame_now(
        &mut self,
        inner: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [f32; 2] {
        let scale = window.scale_factor();
        let shape = self.cut.read(cx).video().size;
        let room = inner.map(|n| (n.max(40.) * scale).floor());
        let want = fitted(shape, room).map(|n| n / scale);
        let (was, last) = self.shape;
        if was != shape {
            self.morph = (was != [0; 2] && motion(cx)).then(|| (last, Instant::now()));
        }
        let now = match self.morph {
            Some((from, since)) if since.elapsed().as_secs_f32() < MORPHS => {
                window.request_animation_frame();
                let t = ease_out_cubic(since.elapsed().as_secs_f32() / MORPHS);
                [0, 1].map(|i| from[i] + (want[i] - from[i]) * t)
            }
            _ => {
                self.morph = None;
                want
            }
        };
        self.shape = (shape, now);
        self.placed(want, window, cx);
        now
    }

    fn picture(&self, theme: &Theme, _: &mut Context<Self>) -> gpui::Canvas<()> {
        let (seen, frame) = (self.player.seen.clone(), self.frame.clone());
        let image = self.player.painted.clone();
        let round = if self.full { px(0.) } else { px(ROUND) };
        let squares: Option<[Rgba; 2]> = self.player.clear.then(|| {
            let pair = if theme.is_dark() { [0x2b2b2b, 0x353535] } else { [0xffffff, 0xe6e6e6] };
            pair.map(rgb)
        });
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                seen.see();
                // On whole pixels: a line stays a line.
                let scale = window.scale_factor();
                let whole = |n: Pixels| px((f32::from(n) * scale).round() / scale);
                let place = Bounds {
                    origin: point(whole(b.left()), whole(b.top())),
                    size: size(whole(b.size.width), whole(b.size.height)),
                };
                frame.set(place);
                let Some(image) = image else {
                    window.paint_quad(fill(place, rgb(0x000000)).corner_radii(round));
                    return;
                };
                if let Some(squares) = squares {
                    checks(place, squares, window);
                }
                paint(place, round, image, window);
            },
        )
    }

    /// What is said for a moment.
    fn pill(&self, theme: &Theme) -> Option<Div> {
        let text = self.said.clone()?;
        let pill = div()
            .max_w(relative(0.9))
            .px(px(SPACE_LG))
            .py(px(7.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_md()
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(text);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(SPACE_LG))
                .flex()
                .justify_center()
                .child(pill),
        )
    }

    pub(super) fn cannot_open(
        &self,
        why: SharedString,
        [wide, high]: [f32; 2],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = self.cut.read(cx).path().to_path_buf();
        let show = action("video-in-folder", Icon::FolderOpen, "Show in folder", theme)
            .on_click(move |_, _, cx| outside::reveal(cx, &path));
        let card = card(
            "This video cannot be opened",
            why.to_string(),
            Some(show.into_any_element()),
            [0., wide, high],
            theme,
        );
        div().relative().size_full().child(card).into_any_element()
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        self.player.start_over();
        cx.notify();
    }

    // ------------------------------------------------------- full screen

    /// Nothing but the picture, and the bar while the mouse moves.
    pub(super) fn over_all(
        &mut self,
        room: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stage = self.stage(room, [0., room[0]], theme, window, cx);
        let bar = (!self.rests).then(|| {
            let wide = (room[0] - SPACE_XL * 2.).min(1_120.);
            let card = div()
                .occlude()
                .w(px(wide))
                .flex()
                .flex_col()
                .pt(px(SPACE_SM))
                .rounded(px(RADIUS_SURFACE))
                .border_1()
                .border_color(with_alpha(theme.border, 0.7))
                .bg(with_alpha(theme.bg, 0.94))
                .shadow_lg()
                .child(
                    div().h(px(super::short::HIGH)).mx(px(10.)).child(self.short_line(theme, cx)),
                )
                .child(self.bar(wide, theme, window, cx));
            div()
                .absolute()
                .bottom(px(SPACE_XL))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(card)
        });
        div()
            .id("video-full-screen")
            .relative()
            .size_full()
            .bg(rgb(0x000000))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.stir(cx)))
            .when(self.rests, |d| d.cursor(CursorStyle::None))
            .child(stage)
            .children(bar)
            .into_any_element()
    }
}

fn paint(
    place: Bounds<Pixels>,
    round: Pixels,
    image: std::sync::Arc<RenderImage>,
    window: &mut Window,
) {
    let part = covering(image.size(0), place.size);
    let _ = window.paint_image_part(place, Corners::all(round), image, part);
}

/// Something is wrong, and what can be done. In the middle of this room: from
/// where on it is free from the left, how wide and how high. What is needed
/// least is left out when that is little.
pub(super) fn card(
    title: &str,
    text: String,
    act: Option<AnyElement>,
    [left, wide, high]: [f32; 3],
    theme: &Theme,
) -> Div {
    let sign = div()
        .flex_none()
        .size(px(40.))
        .rounded_full()
        .bg(theme.warn_soft)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::AlertTriangle).size(px(18.)).text_color(theme.warn));
    // Texts are only as high as they need to be when their width is known.
    let small = high < 170.;
    let (around, inside) = if small { (SPACE_SM, SPACE_LG) } else { (SPACE_XL, SPACE_XL) };
    let own = (wide - 2. * around).min(360.);
    let texts = px((own - 2. * inside - 2.).max(0.));
    let card = div()
        .occlude()
        .w(px(own))
        .p(px(inside))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(SPACE_MD))
        .rounded(px(RADIUS_SURFACE))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .when(high >= 230., |d| d.child(sign))
        .child(
            div()
                .w(texts)
                .text_center()
                .text_size(px(TEXT_HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title.to_string()),
        )
        .when(!small, |d| {
            d.child(
                div()
                    .w(texts)
                    .text_center()
                    .text_size(px(TEXT_UI))
                    .line_height(relative(1.45))
                    .text_color(theme.text_muted)
                    .child(text),
            )
        })
        .children(act.map(|a| div().pt(px(SPACE_SM)).child(a)));
    div()
        .absolute()
        .left(px(left))
        .w(px(wide))
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .justify_center()
        .child(card)
}

/// Thirds and the safe area. On a phone's shape, also where its apps put
/// their own buttons and texts.
fn guides(shape: f32) -> Vec<AnyElement> {
    let white = |alpha: f32| with_alpha(rgb(0xffffff), alpha);
    let phone = shape < 0.7;
    let mut all = Vec::new();
    if phone {
        let zone = || {
            div().absolute().rounded(px(RADIUS_XS - 1.)).bg(pattern_slash(
                white(0.13).into(),
                5.,
                7.,
            ))
        };
        all.push(zone().left_0().right_0().top_0().h(relative(0.08)).into_any_element());
        all.push(zone().left_0().right_0().bottom_0().h(relative(0.17)).into_any_element());
        let side = zone().right_0().w(relative(0.15)).top(relative(0.44)).bottom(relative(0.17));
        all.push(side.into_any_element());
    } else {
        for part in [1. / 3., 2. / 3.] {
            let line = || div().absolute().bg(white(0.33));
            all.push(line().top_0().bottom_0().w(px(1.)).left(relative(part)).into_any_element());
            all.push(line().left_0().right_0().h(px(1.)).top(relative(part)).into_any_element());
        }
    }
    let [l, r, t, b] = if phone { [0.05, 0.15, 0.08, 0.17] } else { [0.05; 4] };
    all.push(
        div()
            .absolute()
            .left(relative(l))
            .right(relative(r))
            .top(relative(t))
            .bottom(relative(b))
            .rounded(px(RADIUS_XS))
            .border_1()
            .border_dashed()
            .border_color(white(0.34))
            .into_any_element(),
    );
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(image: [i32; 2], frame: [f32; 2]) -> [i32; 4] {
        let image = size(DevicePixels(image[0]), DevicePixels(image[1]));
        let b = covering(image, size(px(frame[0]), px(frame[1])));
        [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
    }

    #[test]
    fn a_picture_is_never_pulled_out_of_shape() {
        assert_eq!(part([1920, 1080], [960., 540.]), [0, 0, 1920, 1080]);
        // Off by a pixel through rounding: still all of it.
        assert_eq!(part([1366, 768], [640., 360.]), [0, 0, 1366, 768]);
        assert_eq!(part([1920, 1080], [540., 540.]), [420, 0, 1080, 1080]);
        assert_eq!(part([1080, 1920], [960., 540.]), [0, 656, 1080, 608]);
        assert_eq!(part([1, 1], [900., 10.]), [0, 0, 1, 1]);
    }
}
