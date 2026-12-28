//! How a film is drawn: its picture, the bar, the strip, the facts.

use bhippi_film::copy::Waves;
use bhippi_film::reader::is_sound;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, icon_button, popover, tooltip};
use bhippi_ui::theme::{
    ICON_SM, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_XS, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XL, TEXT_HEADING, TEXT_META, TEXT_UI, Theme, active_theme, mix, with_alpha,
};
use bhippi_ui::{layer, outside};
use gpui::{
    App, BorderStyle, Canvas, ClickEvent, Corners, CursorStyle, DispatchPhase, Div, Entity,
    FontWeight, Hitbox, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Rgba, ScrollWheelEvent, Stateful, anchored, canvas, div, fill, img, point, px, quad, relative,
    rgb, size,
};

use super::*;
use crate::parts::not_the_second;
use bhippi_ui::room::in_room;

/// The strip: its pictures, and the wave below them, in points.
pub(super) const PICTURES: f32 = 52.;
const WAVE: f32 = 24.;
/// Around the picture.
pub(super) const GROUND: f32 = 12.;
/// The most room for the picture above the strip, in points and pixels.
pub(super) const NEAR_ROOM: [u32; 2] = [176, 112];
/// From this width on the facts stand beside the picture.
const SIDE_FROM: f32 = 720.;
const SIDE_W: f32 = 232.;
const BAR_H: f32 = 40.;
const PLAY: f32 = 38.;
const LOUD_W: f32 = 84.;
/// Narrower than this the bar shows only what is needed most.
const BAR_FULL: f32 = 470.;
const SPEEDS: [f64; 7] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// Squares behind what can be seen through.
const CHECK: f32 = 10.;
/// One bar of a sound from close by with its gap, in points, and how long
/// that is.
const CLOSE_BAR: f32 = 5.;
const CLOSE_LONG: f64 = SECOND as f64 / 20.0;

/// The sound's blue, as in the timeline.
fn wave_colour(theme: &Theme) -> Rgba {
    if theme.is_dark() { rgb(0x7fa9cf) } else { rgb(0x4d7ba6) }
}

/// A step darker than the pane: where pictures lie.
pub(crate) fn ground(theme: &Theme) -> Rgba {
    mix(theme.bg, rgb(0x000000), if theme.is_dark() { 0.26 } else { 0.05 })
}

/// The picture as large as it fits into this room, in whole pixels.
pub(crate) fn fitted(film: [u32; 2], room: [f32; 2]) -> [f32; 2] {
    let [w, h] = film.map(|n| n.max(1) as f32);
    let k = (room[0] / w).min(room[1] / h);
    [(w * k).round().max(1.0), (h * k).round().max(1.0)]
}

impl Render for FilmView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.old.drain(..) {
            cx.drop_image(image, Some(window));
        }
        if std::mem::take(&mut self.keys) {
            window.focus(&self.focus);
        }
        if self.playing {
            crate::exports::make_way();
        }
        let view = cx.entity();
        let all = in_room(move |room, window, cx| {
            let theme = active_theme(window, cx);
            view.update(cx, |this, cx| {
                if this.full {
                    this.over_all(&theme, cx)
                } else {
                    this.in_pane(f32::from(room.width), &theme, cx)
                }
            })
        });
        let film = div()
            .id("film")
            .track_focus(&self.focus)
            .capture_any_mouse_down(not_the_second(self.born))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| window.focus(&this.focus)),
            )
            .child(all.size_full());
        if !self.full {
            return film.size_full().into_any_element();
        }
        // Over everything else in the window, wherever its pane is.
        let room = window.viewport_size();
        let film = film.w(room.width).h(room.height).occlude();
        let over = layer(anchored().position(point(px(0.), px(0.))).child(film)).with_priority(90);
        div().size_full().child(over).into_any_element()
    }
}

impl FilmView {
    fn in_pane(&self, wide: f32, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let side = wide >= SIDE_FROM;
        let facts = side.then(|| {
            div()
                .id("film-side")
                .flex_none()
                .w(px(SIDE_W))
                .h_full()
                .overflow_y_scroll()
                .child(self.facts(theme, cx))
        });
        let above = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(px(SPACE_XL))
            .child(self.stage(theme, cx))
            .children(facts);
        div()
            .id("film-pane")
            .size_full()
            .flex()
            .flex_col()
            .p(px(SPACE_LG))
            .child(above)
            .child(self.bar(wide - SPACE_LG * 2.0, side, theme, cx))
            .child(self.strip(theme, cx))
    }

    /// Nothing but the picture, and the bar while the mouse moves.
    fn over_all(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let bar = (!self.rests).then(|| {
            let card = div()
                .occlude()
                .w_full()
                .max_w(px(1_180.))
                .flex()
                .flex_col()
                .px(px(SPACE_LG))
                .pb(px(SPACE_LG))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(with_alpha(theme.border, 0.7))
                .bg(with_alpha(theme.bg, 0.92))
                .shadow_lg()
                .child(self.bar(1_000., false, theme, cx))
                .child(self.strip(theme, cx));
            div()
                .absolute()
                .bottom(px(SPACE_XL))
                .left_0()
                .right_0()
                .px(px(SPACE_XL))
                .flex()
                .justify_center()
                .child(card)
        });
        div()
            .id("film-full-screen")
            .relative()
            .flex()
            .size_full()
            .bg(rgb(0x000000))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.stir(cx)))
            .when(self.rests, |d| d.cursor(CursorStyle::None))
            .child(self.stage(theme, cx))
            .children(bar)
    }
}

// ------------------------------------------------------------- the picture

impl FilmView {
    fn stage(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let film = self.facts.as_ref().map(|f| f.size);
        // What went wrong is said on an empty ground.
        let said = self.trouble.is_some() && !self.changing;
        let image = self.painted.clone().filter(|_| !said);
        let (seen, full) = (self.seen.clone(), self.full);
        let clear = self.clear.then(|| {
            let [a, b] = if theme.is_dark() { [0x2b2b2b, 0x353535] } else { [0xffffff, 0xe6e6e6] };
            [rgb(a), rgb(b)]
        });
        let picture = canvas(
            move |b, window, cx| view.update(cx, |this, cx| this.placed(b, window, cx)),
            move |b, (), window, _| {
                seen.see();
                let Some(image) = image else { return };
                let scale = window.scale_factor();
                let gap = if full { 0.0 } else { GROUND * 2.0 };
                let room = [b.size.width, b.size.height]
                    .map(|n| ((f32::from(n) - gap) * scale).floor().max(1.0));
                let own = image.size(0);
                let own = [own.width.0 as u32, own.height.0 as u32];
                let [w, h] = fitted(film.filter(|f| f[0] > 0).unwrap_or(own), room);
                // On whole pixels: a line stays a line.
                let at = |from: Pixels, long: Pixels, n: f32| {
                    let from = f32::from(from) * scale;
                    px((from + ((f32::from(long) * scale - n) / 2.0)).round() / scale)
                };
                let place = Bounds {
                    origin: point(at(b.left(), b.size.width, w), at(b.top(), b.size.height, h)),
                    size: size(px(w / scale), px(h / scale)),
                };
                if let Some(colours) = clear {
                    checks(place, colours, window);
                }
                let round = if full { px(0.) } else { px(RADIUS_XS) };
                let _ = window.paint_image(place, Corners::all(round), image, 0, false);
            },
        );
        let empty = self.painted.is_none() && self.trouble.is_none();
        div()
            .id("film-stage")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(!self.full, |d| d.rounded(px(RADIUS_LG)).bg(ground(theme)))
            .child(picture.size_full())
            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| match e.click_count() {
                1 => this.play(!this.playing, cx),
                2 => {
                    // The first of the two had started or stopped it.
                    this.play(!this.playing, cx);
                    this.fill(!this.full, window, cx);
                }
                _ => {}
            }))
            .when_some(self.reel.waves.clone().filter(|_| empty && self.is_sound()), |d, waves| {
                d.child(self.close_up(waves, theme).absolute().inset_0())
            })
            // A file that is written right now cannot be read for a while.
            .when_some(self.trouble.as_ref().filter(|_| !self.changing), |d, t| {
                d.child(centred(self.trouble(t, theme, cx)))
            })
            .when(self.changing, |d| d.child(being_written(self.painted.is_some(), theme)))
            .when_some(self.saved.as_ref(), |d, s| d.child(self.saved(s, theme, cx)))
            .when(self.open == Some(Open::Facts), |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(SPACE_MD))
                        .bottom(px(SPACE_MD))
                        .child(
                            popover("film-facts", theme)
                                .w(px(248.))
                                .p(px(SPACE_LG))
                                .child(self.facts(theme, cx)),
                        )
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.open = None;
                            cx.notify();
                        })),
                )
            })
    }

    fn is_sound(&self) -> bool {
        self.facts.as_ref().is_some_and(|f| f.kind == Kind::Sound)
    }

    /// In place of a picture: the wave of a sound from close by. It goes by
    /// under a line that says where it is.
    fn close_up(&self, waves: Arc<Waves>, theme: &Theme) -> Canvas<()> {
        let (at, end, playing) = (self.at as f64, self.end() as f64, self.playing);
        let blue = wave_colour(theme);
        let line = if self.full { rgb(0xffffff) } else { theme.text };
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let scale = window.scale_factor();
                let whole = |x: f32| (x * scale).round() / scale;
                let room = f32::from(b.size.height);
                let high = (room * 0.56).min(260.);
                let (left, wide) = (f32::from(b.left()), f32::from(b.size.width));
                let (centre, middle) = (whole(left + wide / 2.), b.top() + b.size.height / 2.);
                let up = strip::lift(&waves);
                let half = f64::from(wide / 2. / CLOSE_BAR) + 1.0;
                let now = at / CLOSE_LONG;
                for i in (now - half).floor().max(0.0) as i64..(now + half).ceil() as i64 {
                    let from = i as f64 * CLOSE_LONG;
                    if from >= end {
                        break;
                    }
                    let x = centre + (i as f64 - now) as f32 * CLOSE_BAR;
                    // It glides while it plays, and lies on whole pixels when
                    // it rests.
                    let x = if playing { x } else { whole(x) };
                    // Towards the edges it fades.
                    let far = ((x - centre).abs() / (wide / 2.)).min(1.);
                    let fade = 1.0 - far.powi(3) * 0.85;
                    let alpha = if x < centre { 1.0 } else { 0.45 };
                    let tall = (strip::tall(&waves, up, from, CLOSE_LONG) * high).max(3.);
                    let place = Bounds {
                        origin: point(px(x + 1.), middle - px(tall / 2.)),
                        size: size(px(CLOSE_BAR - 2.), px(tall)),
                    };
                    let ink = with_alpha(blue, alpha * fade);
                    window.paint_quad(quad(
                        place,
                        px((CLOSE_BAR - 2.) / 2.),
                        ink,
                        px(0.),
                        ink,
                        BorderStyle::default(),
                    ));
                }
                let long = (high + 40.).min(room - 24.).max(0.);
                let place = Bounds {
                    origin: point(px(centre - 1.), middle - px(long / 2.)),
                    size: size(px(2.), px(long)),
                };
                window.paint_quad(quad(place, px(1.), line, px(0.), line, BorderStyle::default()));
            },
        )
    }

    fn trouble(&self, t: &Trouble, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let path = self.path.clone();
        let title = if is_sound(&path) {
            "This sound cannot be played"
        } else {
            "This video cannot be shown"
        };
        div()
            .max_w(px(380.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(SPACE_MD))
            .child(
                div()
                    .flex_none()
                    .size(px(40.))
                    .rounded_full()
                    .bg(theme.warn_soft)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(Icon::AlertTriangle).size(px(18.)).text_color(theme.warn)),
            )
            .child(
                div()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(title),
            )
            .child(
                div()
                    .text_center()
                    .text_size(px(TEXT_UI))
                    .line_height(relative(1.45))
                    .text_color(theme.text_muted)
                    .child(format!("{} {}", t.message, t.fix).trim().to_string()),
            )
            .child(
                div()
                    .occlude()
                    .flex()
                    .gap(px(SPACE_MD))
                    .pt(px(SPACE_SM))
                    .child(
                        action("film-again", Icon::Refresh, "Try again", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.try_again(cx))),
                    )
                    .child(
                        action("film-outside", Icon::ExternalLink, "Open outside", theme)
                            .on_click(move |_, _, cx| cx.open_with_system(&path)),
                    ),
            )
    }

    /// Says for a moment what became of a saved picture.
    fn saved(&self, saved: &Saved, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (glyph, colour, text, tip) = match saved {
            Saved::Under(to) => (
                Icon::Check,
                theme.accent_green,
                to.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                "Show in folder",
            ),
            Saved::Not(why) => (Icon::AlertTriangle, theme.warn, why.clone(), "Close"),
        };
        let to = if let Saved::Under(to) = saved { Some(to.clone()) } else { None };
        div().absolute().bottom(px(SPACE_LG)).left_0().right_0().flex().justify_center().child(
            div()
                .id("film-saved")
                .occlude()
                .max_w(relative(0.86))
                .h(px(34.))
                .px(px(SPACE_LG))
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_md()
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .child(icon(glyph).size(px(ICON_SM)).text_color(colour))
                .child(
                    div()
                        .min_w_0()
                        .ellipsis()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text)
                        .child(text),
                )
                .tooltip(tooltip(tip))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(to) = &to {
                        outside::reveal(cx, to);
                    }
                    this.saved = None;
                    cx.notify();
                })),
        )
    }
}

/// Somebody makes the film, or makes it once more.
fn being_written(again: bool, theme: &Theme) -> Div {
    let text = if again { "New version coming" } else { "Still being written" };
    div().absolute().top(px(SPACE_LG)).left_0().right_0().flex().justify_center().child(
        div()
            .h(px(30.))
            .px(px(SPACE_LG))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_md()
            .child(div().size(px(6.)).rounded_full().bg(theme.accent_green))
            .child(div().text_size(px(TEXT_META)).text_color(theme.text).child(text)),
    )
}

fn centred(what: Div) -> Div {
    div()
        .absolute()
        .size_full()
        .top_0()
        .left_0()
        .flex()
        .items_center()
        .justify_center()
        .p(px(SPACE_XL))
        .child(what)
}

/// Squares behind what can be seen through.
pub(crate) fn checks(place: Bounds<Pixels>, [a, b]: [Rgba; 2], window: &mut Window) {
    window.paint_quad(fill(place, a));
    let (w, h) = (f32::from(place.size.width), f32::from(place.size.height));
    for y in 0..(h / CHECK).ceil() as u32 {
        for x in (y % 2..(w / CHECK).ceil() as u32).step_by(2) {
            let from = [x, y].map(|n| n as f32 * CHECK);
            let long = size(px(CHECK.min(w - from[0])), px(CHECK.min(h - from[1])));
            let from = place.origin + point(px(from[0]), px(from[1]));
            window.paint_quad(fill(Bounds { origin: from, size: long }, b));
        }
    }
}

// ---------------------------------------------------------------- the bar

impl FilmView {
    /// `side`: the facts stand beside the picture already.
    fn bar(
        &self,
        wide: f32,
        side: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all = wide >= BAR_FULL;
        div()
            .relative()
            .flex_none()
            .h(px(BAR_H + SPACE_LG))
            .flex()
            .items_center()
            .child(self.time(all, theme))
            .child(self.play_button(theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(SPACE_2XS))
                    .child(self.loudness(wide >= SIDE_FROM - SPACE_LG * 2.0, theme, cx))
                    .when(all, |d| {
                        d.child(
                            icon_button("film-back", Icon::ChevronLeft, false, theme)
                                .tooltip(tooltip("One frame back (\u{2190})"))
                                .on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))),
                        )
                        .child(
                            icon_button("film-on", Icon::ChevronRight, false, theme)
                                .tooltip(tooltip("One frame on (\u{2192})"))
                                .on_click(cx.listener(|this, _, _, cx| this.step(1, cx))),
                        )
                        .child(self.speeds(theme, cx))
                        .child(
                            icon_button("film-round", Icon::Repeat, self.round, theme)
                                .tooltip(tooltip("Over and over (R)"))
                                .on_click(cx.listener(|this, _, _, cx| this.go_round(cx))),
                        )
                    })
                    .when(!side && !self.full, |d| {
                        let open = self.open == Some(Open::Facts);
                        d.child(
                            icon_button("film-info", Icon::Info, open, theme)
                                .tooltip(tooltip("About this file"))
                                // The card closes itself when pressed beside.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.toggle(Open::Facts, cx)),
                                ),
                        )
                    })
                    .child({
                        let (glyph, tip) = if self.full {
                            (Icon::Shrink, "Back to the window (Esc)")
                        } else {
                            (Icon::FitScreen, "Full screen (F)")
                        };
                        icon_button("film-full", glyph, false, theme)
                            .tooltip(tooltip(tip))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.fill(!this.full, window, cx);
                            }))
                    }),
            )
    }

    fn time(&self, all: bool, theme: &Theme) -> impl IntoElement + use<> {
        let known = self.facts.as_ref();
        let (now, now_rest) =
            known.map_or(("00:00".into(), ":00".into()), |f| words::place_parts(self.at, f));
        let end = known.map(|f| words::place_parts(f.end, f));
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(TEXT_UI))
            .child(div().text_color(theme.text).child(now))
            .child(div().text_color(theme.text_muted).child(now_rest))
            .when_some(end.filter(|_| all), |d, (end, end_rest)| {
                d.child(div().px(px(5.)).text_color(theme.text_faint).child("/"))
                    .child(div().text_color(theme.text_muted).child(end))
                    .child(div().text_color(theme.text_faint).child(end_rest))
            })
    }

    fn play_button(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (glyph, tip) = if self.playing {
            (Icon::PauseFilled, "Pause (Space)")
        } else {
            (Icon::PlayFilled, "Play (Space)")
        };
        let (paper, ink) = (theme.text, theme.bg);
        let hover = mix(paper, ink, 0.12);
        div()
            .id("film-play")
            .flex_none()
            .size(px(PLAY))
            .rounded_full()
            .bg(paper)
            .hover(move |s| s.bg(hover))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .when(self.trouble.is_some(), |d| d.opacity(0.4))
            .child(icon(glyph).size(px(15.)).text_color(ink))
            .tooltip(tooltip(tip))
            .on_click(cx.listener(|this, _, _, cx| this.play(!this.playing, cx)))
    }

    /// The button is quiet or not; beside it, while the mouse is there, how
    /// loud.
    fn loudness(&self, room: bool, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let (loud, quiet) = loud::loudness();
        let glyph = match (quiet, loud) {
            (true, _) => Icon::VolumeOff,
            (_, l) if l < 0.5 => Icon::VolumeDown,
            _ => Icon::VolumeUp,
        };
        let shown = loud::shown();
        let tip = if quiet {
            "Sound on (M)".to_string()
        } else {
            format!("Sound off (M) · {:.0}%", loud * 100.0)
        };
        let open = (self.loud || self.loud_drag) && room;
        div()
            .id("film-loud")
            .relative()
            .flex()
            .items_center()
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.loud = *on;
                cx.notify();
            }))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| {
                let by = f32::from(e.delta.pixel_delta(px(16.)).y).signum() * 0.05;
                this.set_loud(loud::loudness().0 + by, cx);
                cx.stop_propagation();
            }))
            .when(open, |d| d.child(self.loud_line(shown, theme, cx)))
            .child(
                icon_button("film-hush", glyph, false, theme)
                    .tooltip(tooltip(tip))
                    .on_click(cx.listener(|this, _, _, cx| this.hush(cx))),
            )
    }

    fn loud_line(&self, loud: f32, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (view, cell, drag) = (cx.entity(), self.loud_at.clone(), self.loud_drag);
        let (line, done, knob) = (theme.bg_active, theme.text_muted, theme.text);
        let set = |view: &Entity<Self>, cell: &Cell<Bounds<Pixels>>, x: Pixels, cx: &mut App| {
            let b = cell.get();
            let part = f32::from(x - b.left()) / f32::from(b.size.width).max(1.0);
            view.update(cx, |this, cx| this.set_loud(part, cx));
        };
        canvas(
            move |b, window, _| {
                let b = Bounds {
                    origin: b.origin + point(px(6.), px(0.)),
                    size: size(b.size.width - px(12.), b.size.height),
                };
                cell.set(b);
                (b, cell, window.insert_hitbox(b, HitboxBehavior::Normal))
            },
            move |_, (b, cell, hitbox), window, _| {
                let middle = b.top() + b.size.height / 2.;
                let row = |wide: Pixels, colour: Rgba| {
                    let place = Bounds {
                        origin: point(b.left(), middle - px(1.5)),
                        size: size(wide, px(3.)),
                    };
                    quad(place, px(1.5), colour, px(0.), colour, BorderStyle::default())
                };
                window.paint_quad(row(b.size.width, line));
                window.paint_quad(row(b.size.width * loud, done));
                let at = point(b.left() + b.size.width * loud, middle) - point(px(5.), px(5.));
                let place = Bounds { origin: at, size: size(px(10.), px(10.)) };
                window.paint_quad(quad(place, px(5.), knob, px(0.), knob, BorderStyle::default()));
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                let (v, c) = (view.clone(), cell.clone());
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && e.button == MouseButton::Left && hitbox.is_hovered(window)
                    {
                        v.update(cx, |this, _| this.loud_drag = true);
                        set(&v, &c, e.position.x, cx);
                        cx.stop_propagation();
                    }
                });
                if drag {
                    let (v, c) = (view.clone(), cell.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.dragging() {
                            set(&v, &c, e.position.x, cx);
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            view.update(cx, |this, cx| {
                                this.loud_drag = false;
                                cx.emit(FilmEvent::Loud);
                                cx.notify();
                            });
                        }
                    });
                }
            },
        )
        .w(px(LOUD_W + 12.))
        .h(px(28.))
    }

    fn speeds(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.open == Some(Open::Speeds);
        let usual = self.speed == 1.0;
        let hover = theme.bg_hover;
        div()
            .relative()
            .child(
                div()
                    .id("film-speed")
                    .h(px(28.))
                    .min_w(px(36.))
                    .px(px(SPACE_SM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .when(open, |d| d.bg(theme.bg_active))
                    .text_size(px(TEXT_META))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if usual && !open { theme.text_muted } else { theme.text })
                    .child(words::speed(self.speed))
                    .tooltip(tooltip("Speed (J K L)"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(Open::Speeds, cx))),
            )
            .when(open, |d| {
                let rows = SPEEDS.iter().rev().map(|speed| {
                    let (speed, on) = (*speed, *speed == self.pace);
                    div()
                        .id(SharedString::from(format!("film-speed-{speed}")))
                        .h(px(26.))
                        .px(px(SPACE_MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .when(on, |d| d.bg(theme.bg_active).font_weight(FontWeight::SEMIBOLD))
                        .child(words::speed(speed))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_pace(speed, cx)))
                });
                d.child(layer(
                    div()
                        .absolute()
                        .bottom(px(34.))
                        .left(px(-14.))
                        .child(popover("film-speeds", theme).w(px(66.)).children(rows))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.open = None;
                            cx.notify();
                        })),
                ))
            })
    }
}

// -------------------------------------------------------------- the strip

impl FilmView {
    fn strip(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let part = self.at as f32 / self.end() as f32;
        let (image, bars, cell) =
            (self.row.image.clone(), self.row.bars.clone(), self.strip_at.clone());
        let hover = self.hover.as_ref().map(|h| h.x);
        let held = self.drag.is_some();
        let sounds = self.facts.as_ref().is_some_and(|f| f.sound.is_some());
        let only_sound = self.is_sound();
        let pictures = if only_sound { 0. } else { PICTURES };
        let wave = if only_sound {
            PICTURES + WAVE
        } else if sounds {
            WAVE
        } else {
            0.
        };
        let (blue, white, copying) = (wave_colour(theme), theme.text, self.copying);
        let (green, dark) = (theme.accent_green, theme.is_dark());
        let canvas = canvas(
            move |b, window, cx| {
                cell.set(b);
                let scale = window.scale_factor();
                view.update(cx, |this, cx| this.strip_is(b, scale, cx));
                (view, window.insert_hitbox(b, HitboxBehavior::Normal))
            },
            move |b, (view, hitbox), window, _| {
                if let Some(image) = image.filter(|_| !only_sound) {
                    let place = Bounds { origin: b.origin, size: size(b.size.width, px(PICTURES)) };
                    let below = if wave > 0. { px(0.) } else { px(RADIUS) };
                    let round = Corners {
                        top_left: px(RADIUS),
                        top_right: px(RADIUS),
                        bottom_left: below,
                        bottom_right: below,
                    };
                    let _ = window.paint_image(place, round, image, 0, false);
                }
                let low = b.top() + px(pictures);
                paint_bars(&bars, b.left(), low, wave, part, blue, dark, window);
                let line = |x: Pixels, wide: f32, colour: Rgba, window: &mut Window| {
                    let x = x.clamp(b.left(), b.right() - px(wide));
                    let long = size(px(wide), b.size.height);
                    window
                        .paint_quad(fill(Bounds { origin: point(x, b.top()), size: long }, colour));
                };
                if let Some(x) = hover.filter(|_| !held) {
                    line(x, 1., with_alpha(white, 0.45), window);
                }
                let at = b.left() + b.size.width * part;
                line(at - px(2.), 4., with_alpha(rgb(0x000000), 0.35), window);
                line(at - px(1.), 2., rgb(0xffffff), window);
                if let Some(part) = copying {
                    let long = size(b.size.width * part, px(2.));
                    let from = point(b.left(), b.bottom() - px(2.));
                    window.paint_quad(fill(
                        Bounds { origin: from, size: long },
                        with_alpha(green, 0.8),
                    ));
                }
                hear_mouse(&view, hitbox, held, window);
            },
        );
        div()
            .relative()
            .flex_none()
            .h(px(pictures + wave))
            .child(
                div()
                    .id("film-strip")
                    .size_full()
                    .rounded(px(RADIUS))
                    .overflow_hidden()
                    .bg(ground(theme))
                    .child(canvas.size_full()),
            )
            .when_some(self.hover.as_ref(), |d, h| d.child(self.near_card(h, theme)))
    }

    /// The picture of the moment the mouse is at, above it.
    fn near_card(&self, h: &Hover, theme: &Theme) -> impl IntoElement + use<> {
        let b = self.strip_at.get();
        let size = h.image.as_ref().map(|i| {
            let s = i.size(0);
            [s.width.0 as f32, s.height.0 as f32]
        });
        let [w, high] = size.unwrap_or([64., 0.]);
        let wide = w.max(64.) + 8.;
        let left = f32::from(h.x - b.left()) - wide / 2.;
        let left = left.clamp(0., (f32::from(b.size.width) - wide).max(0.));
        let place = self.facts.as_ref().map_or(String::new(), |f| words::place(h.at, f));
        layer(
            div()
                .absolute()
                .left(px(left))
                .bottom(relative(1.))
                .mb(px(SPACE_MD))
                .w(px(wide))
                .p(px(3.))
                .rounded(px(RADIUS_SM + 1.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_md()
                .flex()
                .flex_col()
                .items_center()
                .when_some(h.image.clone(), |d, image| {
                    d.child(img(image).w(px(w)).h(px(high)).rounded(px(RADIUS_XS)))
                })
                .child(
                    div()
                        .py(px(SPACE_2XS))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text)
                        .child(place),
                ),
        )
    }
}

/// What was heard already is a little brighter than what comes.
#[allow(clippy::too_many_arguments)]
fn paint_bars(
    bars: &[f32],
    left: Pixels,
    top: Pixels,
    high: f32,
    part: f32,
    colour: Rgba,
    dark: bool,
    window: &mut Window,
) {
    let now = (bars.len() as f32 * part) as usize;
    for (i, loud) in bars.iter().enumerate() {
        let tall = (loud * (high - 6.)).max(1.);
        let from = point(left + px(i as f32 * BAR), top + px((high - tall) / 2.));
        let alpha = if i < now {
            1.0
        } else if dark {
            0.5
        } else {
            0.55
        };
        let place = Bounds { origin: from, size: size(px(2.), px(tall)) };
        window.paint_quad(fill(place, with_alpha(colour, alpha)));
    }
}

/// The mouse on the strip, and beyond it while it holds the film.
fn hear_mouse(view: &Entity<FilmView>, hitbox: Hitbox, held: bool, window: &mut Window) {
    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
    let (v, h) = (view.clone(), hitbox.clone());
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
        if phase.bubble() && e.button == MouseButton::Left && h.is_hovered(window) {
            v.update(cx, |this, cx| this.hold(e.position.x, cx));
        }
    });
    let v = view.clone();
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let over = hitbox.is_hovered(window);
        v.update(cx, |this, cx| {
            if held && e.dragging() {
                this.hold(e.position.x, cx);
            } else if held {
                // Let go of outside the window.
                this.let_go(cx);
            } else if over && !cx.has_active_drag() {
                this.point_at(e.position.x, cx);
            } else {
                this.point_away(cx);
            }
        });
    });
    if held {
        let v = view.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                v.update(cx, |this, cx| this.let_go(cx));
            }
        });
    }
}

// -------------------------------------------------------------- the facts

impl FilmView {
    fn facts(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let row = |what: &'static str, is: String| {
            div()
                .flex()
                .items_center()
                .h(px(27.))
                .gap(px(SPACE_LG))
                .text_size(px(TEXT_UI))
                .child(div().flex_none().text_color(theme.text_muted).child(what))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .child(div().ellipsis().text_color(theme.text).child(is)),
                )
        };
        let f = self.facts.as_ref();
        let seen = f.filter(|f| f.kind != Kind::Sound);
        let rows = [
            seen.map(|f| ("Size", words::size(f.size))),
            seen.map(|f| ("Shape", words::shape(f.size))),
            f.filter(|f| f.kind != Kind::Still).map(|f| ("Length", words::length(f.end))),
            f.and_then(words::rate).map(|r| ("Frame rate", r)),
            f.and_then(words::picture).map(|p| ("Picture", p)),
            f.filter(|f| f.kind != Kind::Still).map(|f| ("Sound", words::sound(f.sound.as_ref()))),
            f.filter(|f| f.kind == Kind::Sound)
                .and_then(|f| f.sound.as_ref())
                .map(|s| ("Sample rate", words::samples(s.rate))),
            self.stamp.map(|(weight, _)| ("File", words::weight(weight))),
        ];
        let path = self.path.clone();
        let named = self.name.clone();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("film-name")
                    .pb(px(SPACE_SM))
                    .ellipsis()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(self.name.clone())
                    .tooltip(tooltip(named)),
            )
            .children(rows.into_iter().flatten().map(|(what, is)| row(what, is)))
            .when_some(self.copying, |d, part| {
                d.child(
                    row("Smooth scrubbing", format!("{:.0}%", part * 100.0))
                        .id("film-copy")
                        .tooltip(tooltip(
                            "A small copy is being made. With it every frame is there at once.",
                        )),
                )
            })
            .child(
                div()
                    .pt(px(SPACE_LG))
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_SM))
                    .when(seen.is_some(), |d| {
                        d.child(
                            action("film-save", Icon::Camera, "Save this frame", theme)
                                .tooltip(tooltip("A picture beside the video, at full size"))
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        )
                    })
                    .child(
                        action("film-folder", Icon::Folder, "Show in folder", theme)
                            .on_click(move |_, _, cx| outside::reveal(cx, &path)),
                    )
                    .child(
                        action("film-ask", Icon::Message, "Ask about this", theme)
                            .tooltip(tooltip("Puts this file and moment into the chat"))
                            .on_click(cx.listener(|this, _, w, cx| this.ask_about(w, cx))),
                    ),
            )
    }
}

/// A wide, quiet button: icon and label at its left.
pub(crate) fn action(
    id: &'static str,
    glyph: Icon,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex_none()
        .h(px(30.))
        .px(px(SPACE_LG))
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .text_size(px(TEXT_UI))
        .text_color(theme.text)
        .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_fills_its_room_in_its_own_shape() {
        assert_eq!(fitted([1920, 1080], [960., 960.]), [960., 540.]);
        assert_eq!(fitted([1080, 1920], [960., 960.]), [540., 960.]);
        // A small one is made larger.
        assert_eq!(fitted([320, 180], [960., 960.]), [960., 540.]);
        assert_eq!(fitted([0, 0], [10., 10.]), [10., 10.]);
    }
}
