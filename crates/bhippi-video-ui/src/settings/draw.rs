//! How the settings look: a name and what it is of, and under it parts that
//! can be folded.

use bhippi_film::ticks;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, icon_button_sm, outline_button, pill_toggle, tooltip};
use bhippi_ui::scrollbar::{self, Axis};
use bhippi_ui::theme::{
    ICON, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_XS, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META,
    TEXT_UI, Theme, active_theme,
};
use bhippi_video::json::number;
use bhippi_video::table::{self, EFFECTS, EffectInfo, LOOKS, Named, SUBTITLES, Say, TITLES};
use bhippi_video::{Id, Kind, Rate};
use gpui::{
    AnyElement, BorderStyle, Corners, Div, FontWeight, IntoElement, MouseButton, PathBuilder, Rgba,
    Stateful, canvas, div, point, quad, rgb, transparent_black,
};

use super::fields::Of;
use super::rows::{Keys, Numbers, way};
use super::*;
use crate::desk::shapes::{SHAPES, shape_name, shape_tile};
use crate::line::shades::Shades;
use crate::parts::{lifted, pulling, slider, tip};
use crate::room::in_room;
use crate::tiles::Key;
use crate::words;

/// Room at the left and at the right, where there is the bar that shows how
/// far down it is.
const LEFT: f32 = 6.;
const RIGHT: f32 = 14.;
/// The columns of a number: its name, its value and its keyframe.
const NAME: f32 = 78.;
const VALUE: f32 = 46.;
const KEY: f32 = 16.;
const GAP: f32 = 6.;
const ROW: f32 = 27.;
const LETTERS: f32 = 12.5;
/// The button before an effect, and the one after it.
const EYE: f32 = 22.;
/// A small picture beside the name: as wide as the looks are for their height.
const SMALL: [f32; 2] = [42., 26.];
/// The colours for words that are one click away.
const INKS: [(&str, &str); 8] = [
    ("#ffffff", "White"),
    ("#ffd9a0", "Sand"),
    ("#ffb45e", "Amber"),
    ("#ff8d7a", "Coral"),
    ("#b9e6c9", "Mint"),
    ("#a9ccff", "Sky"),
    ("#d5c6ff", "Lilac"),
    ("#1a1a1a", "Black"),
];
/// Films and titles fade for at most so long, sounds longer, in seconds.
const FADES: f64 = 2.0;
const FADES_SOUND: f64 = 5.0;
/// Shapes that differ by less look alike.
const ALIKE: f64 = 0.02;

type Cx<'a, 'b> = &'a mut Context<'b, Settings>;

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tiles.update(cx, |t, cx| t.clear(window, cx));
        let theme = active_theme(window, cx);
        let about = self.about(cx);
        self.keep_fields(&about, window, cx);
        let view = cx.entity();
        let list = in_room(move |room, window, cx| {
            view.update(cx, |this, cx| this.list(&about, room.width.into(), window, cx))
        });
        let pull = self.pull.is_some().then(|| {
            let (view, done) = (cx.entity(), cx.entity());
            pulling(
                move |at, _, cx| view.update(cx, |this, cx| this.pulled(at.x.into(), cx)),
                move |_, cx| done.update(cx, |this, cx| this.pulled_enough(cx)),
            )
        });
        div()
            .id("video-settings")
            .size_full()
            .flex()
            .flex_col()
            .child(self.head(&theme, cx))
            .child(div().flex_1().min_h_0().child(list.size_full()))
            .children(pull)
    }
}

/// So many tiles beside each other in this width: how wide one is.
fn each(wide: f32, cols: usize) -> f32 {
    ((wide - GAP * (cols - 1) as f32) / cols as f32).floor()
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// A row with a name at the left.
fn named(label: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex_none()
        .h(px(ROW))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(SPACE_MD))
        .text_size(px(LETTERS))
        .child(div().flex_none().text_color(theme.text_muted).child(label.into()))
}

/// Something one only reads.
fn fact(label: &'static str, value: impl Into<SharedString>, theme: &Theme) -> AnyElement {
    named(label, theme)
        .child(div().min_w_0().ellipsis().text_color(theme.text).child(value.into()))
        .into_any_element()
}

/// The sign for a keyframe: an outline, or full where the playhead is on one.
fn diamond(ink: Rgba, full: bool) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            const FAR: f32 = 4.4;
            let (c, far) = (b.center(), px(FAR));
            let mut path = if full { PathBuilder::fill() } else { PathBuilder::stroke(px(1.2)) };
            path.move_to(point(c.x, c.y - far));
            path.line_to(point(c.x + far, c.y));
            path.line_to(point(c.x, c.y + far));
            path.line_to(point(c.x - far, c.y));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    )
}

/// The box around a text one can change.
fn boxed(theme: &Theme, lit: bool) -> Div {
    let edge = if theme.is_dark() { theme.bg_raised } else { theme.border };
    div()
        .flex_none()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS + 1.))
        .border_1()
        .border_color(if lit { theme.focus_ring } else { edge })
        .bg(theme.bg_raised)
}

impl Settings {
    fn head(&self, theme: &Theme, cx: Cx) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .h(px(34.))
            .pl(px(LEFT))
            .pr(px(RIGHT - 8.))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("Settings"),
            )
            .child(
                icon_button_sm("video-settings-close", Icon::Close, theme)
                    .tooltip(tooltip("Close"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open(false, cx);
                        cx.emit(SettingsEvent::Keys);
                    })),
            )
    }

    fn list(&mut self, about: &About, wide: f32, window: &mut Window, cx: Cx) -> AnyElement {
        let theme = active_theme(window, cx);
        let inner = wide - LEFT - RIGHT;
        let body = match about {
            About::Clip { id, more } => self.of_clip(id, *more, inner, &theme, window, cx),
            About::Way { id, between } => self.of_way(id, between, inner, &theme, window, cx),
            About::Comp(id) => self.of_comp(id, &theme, window, cx),
            About::Video => self.of_video(&theme, cx),
        };
        let handle = &self.scroll;
        // Only after the list was laid out it is known how far down it goes.
        let own = handle.clone();
        let bar = in_room(move |_, window, cx| {
            let id = "video-settings-bar";
            let bar = scrollbar::for_handle(id, Axis::Vertical, &own, &theme, window, cx);
            div().relative().size_full().children(bar)
        });
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("video-settings-list")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(handle)
                    .child(
                        div()
                            .w_full()
                            .pl(px(LEFT))
                            .pr(px(RIGHT))
                            .pb(px(SPACE_MD))
                            .flex()
                            .flex_col()
                            .children(body),
                    ),
            )
            .child(bar.absolute().inset_0())
            .into_any_element()
    }

    /// What all of it is about: a sign or a small picture, and its name.
    fn who(
        &self,
        sign: impl IntoElement,
        name: impl Into<SharedString>,
        more: usize,
        theme: &Theme,
    ) -> AnyElement {
        let more = (more > 0).then(|| {
            div()
                .flex_none()
                .px(px(SPACE_SM))
                .h(px(18.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(theme.bg_raised)
                .text_size(px(TEXT_META - 1.))
                .text_color(theme.text_muted)
                .child(format!("+{more}"))
        });
        div()
            .flex_none()
            .h(px(38.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(sign)
            .child(
                div()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(name.into()),
            )
            .children(more)
            .into_any_element()
    }

    /// The file of this source is not there, or cannot be used.
    fn gone(&self, source: &Id, theme: &Theme, cx: Cx) -> Option<AnyElement> {
        let film = self.cut.read(cx).footage(source).filter(|f| f.missing || f.why().is_some())?;
        let path = film.path.to_string_lossy().into_owned();
        let (text, act, more) = match film.why() {
            Some(why) if !film.missing => ("It cannot be used", "Use another", why.to_string()),
            _ => ("Its file is missing", "Find it", path),
        };
        let (id, hover) = (source.clone(), theme.bg_hover);
        let find = div()
            .id("video-find-file")
            .flex_none()
            .h(px(24.))
            .px(px(9.))
            .flex()
            .items_center()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .text_color(theme.text)
            .child(act)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Find(id.clone()))));
        let strip = div()
            .id("video-file-gone")
            .flex_none()
            .mb(px(SPACE_SM))
            .pl(px(10.))
            .pr(px(6.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(RADIUS))
            .bg(theme.warn_soft)
            .text_size(px(LETTERS))
            .child(icon(Icon::AlertTriangle).flex_none().size(px(14.)).text_color(theme.warn))
            .child(div().flex_1().min_w_0().text_color(theme.text).child(text))
            .child(find)
            .tooltip(tooltip(more));
        Some(strip.into_any_element())
    }

    /// One part with its name; a click on it folds it.
    fn part(
        &mut self,
        name: &'static str,
        theme: &Theme,
        cx: Cx,
        inside: impl FnOnce(&mut Self, Cx) -> Vec<AnyElement>,
    ) -> AnyElement {
        let folded = self.folded.contains(name);
        let rows = if folded { Vec::new() } else { inside(self, cx) };
        let lit = theme.text;
        let head = div()
            .id(name)
            .group(name)
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .cursor_pointer()
            .text_size(px(LETTERS))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(bhippi_ui::theme::mix(theme.text_muted, theme.text, 0.7))
            .hover(move |s| s.text_color(lit))
            .child(
                icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown })
                    .size(px(12.))
                    .text_color(theme.text_faint)
                    .group_hover(name, move |s| s.text_color(lit)),
            )
            .child(name)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.folded.remove(name) {
                    this.folded.insert(name);
                }
                cx.notify();
            }));
        div()
            .flex_none()
            .pt(px(SPACE_XS))
            .pb(px(if folded { SPACE_XS } else { 10. }))
            .flex()
            .flex_col()
            .child(head)
            .children(rows)
            .into_any_element()
    }

    // --------------------------------------------------------- a number

    /// A number: its name, a slider, its value and its keyframe.
    fn number(&mut self, row: &Row, name: f32, value: f32, theme: &Theme, cx: Cx) -> Div {
        let id = |of: &str| SharedString::from(format!("{of}-{:?}", row.what));
        let slide = self.slides.entry(row.what).or_default().clone();
        let lit = theme.text;
        let (pressed, view, own) = (row.clone(), cx.entity(), row.clone());
        let label = div()
            .id(id("name"))
            .flex_none()
            .w(px(name))
            .ellipsis()
            .cursor_ew_resize()
            .text_color(theme.text_muted)
            .hover(move |s| s.text_color(lit))
            .child(row.label)
            .tooltip(tooltip("Drag to change, double-click to reset"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.press(pressed.clone(), e, cx);
                    cx.stop_propagation();
                }),
            );
        let line = slider(&slide, row.part(row.now), theme, move |part, done, _, cx| {
            view.update(cx, |this, cx| {
                this.set(&own, own.at(part), done, cx);
                if done {
                    cx.emit(SettingsEvent::Keys);
                }
            });
        });
        let typed = self.typed.as_ref().filter(|t| t.row.what == row.what);
        let place = div().flex_none().w(px(value)).h(px(20.)).flex().items_center();
        let place = place.justify_end().rounded(px(RADIUS_XS)).text_size(px(TEXT_META));
        let number = match typed {
            Some(typed) => place
                .border_1()
                .border_color(theme.focus_ring)
                .bg(theme.bg_raised)
                .px(px(3.))
                .capture_action(cx.listener(|this, _: &bhippi_ui::text_input::Up, _, cx| {
                    cx.stop_propagation();
                    this.nudge(LITTLE, cx);
                }))
                .capture_action(cx.listener(|this, _: &bhippi_ui::text_input::Down, _, cx| {
                    cx.stop_propagation();
                    this.nudge(-LITTLE, cx);
                }))
                .capture_action(cx.listener(|this, _: &bhippi_ui::text_input::SelectUp, _, cx| {
                    cx.stop_propagation();
                    this.nudge(MUCH, cx);
                }))
                .capture_action(cx.listener(
                    |this, _: &bhippi_ui::text_input::SelectDown, _, cx| {
                        cx.stop_propagation();
                        this.nudge(-MUCH, cx);
                    },
                ))
                .child(typed.input.clone())
                .into_any_element(),
            None => {
                let (row, hover) = (row.clone(), theme.bg_hover);
                place
                    .id(id("value"))
                    .cursor_text()
                    .px(px(3.))
                    .whitespace_nowrap()
                    .text_color(theme.text)
                    .hover(move |s| s.bg(hover))
                    .child(row.how.write(row.now))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.type_number(row.clone(), window, cx);
                    }))
                    .into_any_element()
            }
        };
        div()
            .flex_none()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap(px(GAP))
            .text_size(px(LETTERS))
            .child(label)
            .child(line.flex_1().min_w_0().h(px(18.)))
            .child(number)
    }

    /// The same with its keyframe, as wide as all others.
    fn row(&mut self, row: &Row, theme: &Theme, cx: Cx) -> AnyElement {
        let key = row.keys.map(|keys| self.key_button(row, keys, theme, cx));
        let key = key.unwrap_or_else(|| div().flex_none().w(px(KEY)).into_any_element());
        self.number(row, NAME, VALUE, theme, cx).child(key).into_any_element()
    }

    fn rows(&mut self, rows: &[Row], theme: &Theme, cx: Cx) -> Vec<AnyElement> {
        rows.iter().map(|r| self.row(r, theme, cx)).collect()
    }

    fn key_button(&self, row: &Row, keys: Keys, theme: &Theme, cx: Cx) -> AnyElement {
        let amber = Shades::new(theme).key;
        let ink = if keys == Keys::None { lifted(theme, 0.32) } else { amber };
        let (row, hover) = (row.clone(), theme.bg_hover);
        let what = if keys == Keys::Here { "Remove this keyframe" } else { "Keyframe here" };
        div()
            .id(SharedString::from(format!("key-{:?}", row.what)))
            .flex_none()
            .w(px(KEY))
            .h(px(20.))
            .rounded(px(RADIUS_XS))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(diamond(ink, keys == Keys::Here).size_full())
            .tooltip(tooltip(what))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.key(&row, cx);
                cx.emit(SettingsEvent::Keys);
            }))
            .into_any_element()
    }

    /// Something that is on or off.
    fn switch(
        &self,
        label: &'static str,
        on: bool,
        theme: &Theme,
        cx: Cx,
        turn: impl Fn(&mut Self, bool, Cx) + 'static,
    ) -> AnyElement {
        named(label, theme)
            .child(pill_toggle(label, on, theme).on_click(cx.listener(move |this, _, _, cx| {
                turn(this, !on, cx);
                cx.emit(SettingsEvent::Keys);
            })))
            .into_any_element()
    }

    // ----------------------------------------------------------- the tiles

    /// Things to choose from, as small pictures. `on`: the one that is chosen.
    #[expect(clippy::too_many_arguments, reason = "what it shows and how large")]
    fn tiles(
        &mut self,
        all: &'static [Named],
        key: impl Fn(&'static str) -> Key,
        on: &str,
        cols: usize,
        [wide, high]: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: Cx,
        choose: impl Fn(&mut Self, &'static Named, Cx) + Clone + 'static,
    ) -> AnyElement {
        const ROUND: f32 = 6.;
        let scale = window.scale_factor();
        let w = each(wide, cols);
        let h = (w * high).round();
        let pixels = [w, h].map(|n| (n * scale).round() as u32);
        let mut tiles = Vec::new();
        for one in all {
            let (key, chosen) = (key(one.id), one.id == on);
            let (image, over) =
                self.tiles.update(cx, |t, cx| (t.tile(&key, pixels, cx), t.is_live(&key)));
            let ring = match (chosen, over) {
                (true, _) => Some(theme.text),
                (_, true) => Some(theme.text_faint),
                _ => None,
            };
            let seen = canvas(
                |_, _, _| (),
                move |b, (), window, _| {
                    if let Some(image) = image {
                        let _ = window.paint_image(b, Corners::all(px(ROUND)), image, 0, false);
                    }
                    let Some(ring) = ring else { return };
                    let (b, round) = (b.dilate(px(1.5)), px(ROUND + 1.5));
                    let edge =
                        quad(b, round, transparent_black(), px(1.5), ring, BorderStyle::Solid);
                    window.paint_layer(b.dilate(px(1.)), |window| window.paint_quad(edge));
                },
            );
            let (live, choose) = (key.clone(), choose.clone());
            let lit = chosen || over;
            tiles.push(
                div()
                    .id(SharedString::from(format!("choose-{key:?}")))
                    .w(px(w))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(ROUND))
                            .bg(theme.bg_raised)
                            .child(seen.size_full()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("name-{key:?}")))
                            .pt(px(4.))
                            .pl(px(1.))
                            .ellipsis()
                            .tooltip(tooltip(format!("{}: {}", one.name, one.about)))
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .text_color(if lit { theme.text } else { theme.text_muted })
                            .child(one.name),
                    )
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        this.tiles.update(cx, |t, cx| match on {
                            true => t.over(&live, None, cx),
                            false => t.off(&live, cx),
                        });
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        choose(this, one, cx);
                        cx.emit(SettingsEvent::Keys);
                    })),
            );
        }
        // Room for the ring around the first row.
        let grid = div().flex_none().pt(px(2.)).pb(px(SPACE_XS)).flex().flex_wrap();
        grid.gap_x(px(GAP)).gap_y(px(7.)).children(tiles).into_any_element()
    }

    /// Changes something of all clips that are meant.
    fn say_clips(&mut self, what: &str, cx: Cx) {
        if let Some((clips, _)) = self.meant(cx) {
            self.run(&format!("clip_set clip={clips} {what}"), cx);
        }
    }

    // -------------------------------------------------------------- a clip

    fn of_clip(
        &mut self,
        id: &Id,
        more: usize,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: Cx,
    ) -> Vec<AnyElement> {
        let video = self.video(cx);
        let comp = self.line.read(cx).comp().cloned();
        let Some(place) = video.place(comp.as_deref()) else { return Vec::new() };
        let Some((track, c)) = clip(place, id) else { return Vec::new() };
        let kind = track.id.kind;
        let n = self.numbers(c, &video, cx);
        let of = sort(kind, c);
        let look = c.say(Say::Look).unwrap_or("none");
        let sign = match of {
            Sort::Picture | Sort::Layer => self.small_picture(look, wide, theme, window, cx),
            _ => {
                let glyph = match of {
                    Sort::Sound => Icon::Wave,
                    Sort::Subtitle => Icon::Subtitles,
                    Sort::Code => Icon::Code,
                    _ => Icon::Type,
                };
                let ink = Shades::new(theme).of(kind).edge;
                icon(glyph).flex_none().size(px(ICON)).text_color(ink).into_any_element()
            }
        };
        let label = video.label(c);
        let mut all =
            vec![self.who(sign, label.lines().next().unwrap_or("").to_string(), more, theme)];
        all.extend(c.source().and_then(|s| self.gone(s, theme, cx)));
        let rate = video.rate;
        let fades = n.fades(rate.frames(if of == Sort::Sound { FADES_SOUND } else { FADES }));
        let moves = |c: &Clip| {
            let film = |s: &Id| video.source(s).is_none_or(|s| s.facts.seconds.is_some());
            c.comp().is_some() || c.source().is_some_and(film)
        };
        if let Some(comp) = c.comp() {
            all.push(self.comp_card(comp, id, &video, theme, window, cx));
        }
        match of {
            Sort::Picture => {
                let fit = self.other_shape(&video, c).then(|| c.say(Say::Fit).unwrap_or("fill"));
                all.push(self.part("Motion", theme, cx, |this, cx| {
                    let mut rows = this.rows(&n.motion(), theme, cx);
                    rows.extend(this.rows(&fades, theme, cx));
                    rows.extend(fit.map(|fit| this.fit(fit, theme, cx)));
                    rows
                }));
                if moves(c) {
                    let row = [n.speed()];
                    all.push(self.part("Speed", theme, cx, |this, cx| this.rows(&row, theme, cx)));
                }
                if video.is_heard(c) {
                    let rows = [n.volume(), n.side()];
                    all.push(self.part("Sound", theme, cx, |this, cx| this.rows(&rows, theme, cx)));
                }
                all.push(self.colour(&n, look, wide, theme, window, cx));
                all.push(self.effects(&n, false, theme, cx));
            }
            Sort::Layer => {
                all.push(
                    div()
                        .flex_none()
                        .pb(px(SPACE_XS))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(icon(Icon::Layers).size(px(13.)).text_color(theme.text_faint))
                        .child("Changes everything under it")
                        .into_any_element(),
                );
                let much = Row { label: "Amount", ..n.opacity() };
                all.push(self.part("Strength", theme, cx, |this, cx| {
                    let mut rows = vec![this.row(&much, theme, cx)];
                    rows.extend(this.rows(&fades, theme, cx));
                    rows
                }));
                all.push(self.colour(&n, look, wide, theme, window, cx));
                all.push(self.effects(&n, true, theme, cx));
            }
            Sort::Title => {
                let ink = c.say(Say::Colour).unwrap_or("#ffffff").to_string();
                all.push(self.part("Text", theme, cx, |this, cx| {
                    let mut rows = this.text_boxes(id, window, theme, cx);
                    rows.extend(this.rows(&n.letters(), theme, cx));
                    rows.push(this.inks(&ink, theme, cx));
                    rows
                }));
                let style = c.say(Say::Style).unwrap_or("fade").to_string();
                all.push(self.part("Movement", theme, cx, |this, cx| {
                    let size = [wide, 0.6];
                    let choose = Self::choose_style;
                    let mut rows = vec![this.tiles(
                        TITLES,
                        Key::Title,
                        &style,
                        3,
                        size,
                        theme,
                        window,
                        cx,
                        choose,
                    )];
                    rows.extend(this.rows(&n.spot(), theme, cx));
                    rows.push(this.row(&n.opacity(), theme, cx));
                    rows.extend(this.rows(&fades, theme, cx));
                    rows
                }));
            }
            Sort::Subtitle => {
                all.push(
                    self.part("Line", theme, cx, |this, cx| this.text_boxes(id, window, theme, cx)),
                );
                let style = video.subtitles.clone();
                all.push(self.part("Style of all lines", theme, cx, |this, cx| {
                    let choose = |this: &mut Self, one: &'static Named, cx: Cx| {
                        this.run(&format!("subtitles_style style={}", one.id), cx);
                    };
                    let size = [wide, 0.56];
                    vec![this.tiles(
                        SUBTITLES,
                        Key::Words,
                        &style,
                        2,
                        size,
                        theme,
                        window,
                        cx,
                        choose,
                    )]
                }));
            }
            Sort::Code => {
                all.push(self.part("Look", theme, cx, |this, cx| {
                    let mut rows = vec![this.row(&n.opacity(), theme, cx)];
                    rows.extend(this.rows(&fades, theme, cx));
                    rows
                }));
            }
            Sort::Sound => {
                let layer = track.id;
                let ducks = matches!(kind, Kind::Music | Kind::Effects);
                let ducked = is_ducked(place, layer);
                all.push(self.part("Sound", theme, cx, |this, cx| {
                    let mut rows = this.rows(&[n.volume(), n.side()], theme, cx);
                    rows.extend(this.rows(&fades, theme, cx));
                    let turn = move |this: &mut Self, on: bool, cx: Cx| {
                        let by = if on { "-9" } else { "0" };
                        let layer = crate::line::hold::layer(layer);
                        this.run(&format!("sound_duck track={layer} by={by}"), cx);
                    };
                    if ducks {
                        rows.push(this.switch("Quieter under the voice", ducked, theme, cx, turn));
                    }
                    rows
                }));
                let row = [n.speed()];
                all.push(self.part("Speed", theme, cx, |this, cx| this.rows(&row, theme, cx)));
                let words = (kind == Kind::Voice).then(|| words_of(place, c)).flatten();
                if let Some(words) = words {
                    let ink = theme.text;
                    all.push(self.part("Words", theme, cx, |_, _| {
                        let text = div().flex_none().text_size(px(LETTERS)).line_height(px(18.));
                        vec![text.text_color(ink).child(words).into_any_element()]
                    }));
                }
            }
        }
        let last = all.len();
        // A line between the parts, not over the first one.
        all.into_iter()
            .enumerate()
            .map(|(i, part)| {
                let first = i < 2 || last < 3 || (i == 2 && c.comp().is_some());
                let first = first || (i == 2 && of == Sort::Layer);
                if first { part } else { under_a_line(part, theme) }
            })
            .collect()
    }

    /// Its source has another shape than the video: what is cut off, or
    /// whether there is room beside it, can be chosen.
    fn other_shape(&self, video: &Video, c: &Clip) -> bool {
        let size = match (c.source().and_then(|s| video.source(s)), c.comp()) {
            (Some(s), _) => s.facts.picture,
            _ => None,
        };
        let shape = |[w, h]: [u32; 2]| f64::from(w) / f64::from(h.max(1));
        size.is_some_and(|s| (shape(s) / shape(video.size) - 1.0).abs() > ALIKE)
    }

    /// All of it is seen, or it fills the picture.
    fn fit(&self, now: &str, theme: &Theme, cx: Cx) -> AnyElement {
        let one = |fit: &'static Named, cx: Cx| {
            let on = fit.id == now;
            let lit = theme.text;
            div()
                .id(fit.id)
                .flex_1()
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_META))
                .text_color(if on { lit } else { theme.text_muted })
                .when(on, |d| d.bg(lifted(theme, 0.12)))
                .when(!on, |d| d.hover(move |s| s.text_color(lit)))
                .child(fit.name)
                .tooltip(tooltip(fit.about))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.say_clips(&format!("fit={}", fit.id), cx);
                    cx.emit(SettingsEvent::Keys);
                }))
        };
        let both: Vec<_> = table::FITS.iter().map(|f| one(f, cx)).collect();
        div()
            .flex_none()
            .h(px(ROW + 2.))
            .flex()
            .items_center()
            .gap(px(GAP))
            .text_size(px(LETTERS))
            .child(div().flex_none().w(px(NAME)).text_color(theme.text_muted).child("Shape"))
            .child(
                div()
                    .flex_1()
                    .p(px(1.))
                    .flex()
                    .rounded(px(RADIUS_SM + 2.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_raised)
                    .children(both),
            )
            .into_any_element()
    }

    /// The clip as it looks now, beside its name.
    fn small_picture(
        &mut self,
        look: &str,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: Cx,
    ) -> AnyElement {
        // As large as the looks are drawn, so that there is one picture.
        let w = each(wide, 4);
        let scale = window.scale_factor();
        let pixels = [w, (w * LOOK).round()].map(|n| (n * scale).round() as u32);
        let look = table::by_name(LOOKS, look).map_or("none", |l| l.id);
        let image = self.tiles.update(cx, |t, cx| t.tile(&Key::Look(look), pixels, cx));
        let seen = canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                if let Some(image) = image {
                    let _ = window.paint_image(b, Corners::all(px(5.)), image, 0, false);
                }
            },
        );
        let place = div().flex_none().w(px(SMALL[0])).h(px(SMALL[1])).rounded(px(5.));
        place.bg(theme.bg_raised).child(seen.size_full()).into_any_element()
    }

    fn colour(
        &mut self,
        n: &Numbers<'_>,
        look: &str,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: Cx,
    ) -> AnyElement {
        self.part("Colour", theme, cx, |this, cx| {
            let choose = |this: &mut Self, one: &'static Named, cx: Cx| {
                this.say_clips(&format!("look={}", one.id), cx);
            };
            let size = [wide, LOOK];
            let mut rows =
                vec![this.tiles(LOOKS, Key::Look, look, 4, size, theme, window, cx, choose)];
            rows.extend(this.rows(&n.colour(), theme, cx));
            rows
        })
    }

    // -------------------------------------------------------- its effects

    fn effects(&mut self, n: &Numbers<'_>, layer: bool, theme: &Theme, cx: Cx) -> AnyElement {
        self.part("Effects", theme, cx, |this, cx| {
            let mut rows = Vec::new();
            for e in &n.clip.effects {
                let info = EFFECTS.iter().find(|i| *i.id == *e.kind);
                rows.extend(match info {
                    Some(info) => this.effect(n, info, e.off, theme, cx),
                    // One that an agent has written.
                    None => vec![this.own_effect(&e.kind, e.off, theme, cx)],
                });
            }
            let what = if layer { "Add an effect to this layer" } else { "Add an effect" };
            let add = outline_button("video-add-effect", Some(Icon::Plus), "Add an effect", theme)
                .tooltip(tooltip(what))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(SettingsEvent::Effects);
                    cx.emit(SettingsEvent::Keys);
                }));
            rows.push(div().flex_none().pt(px(SPACE_SM)).flex().child(add).into_any_element());
            rows
        })
    }

    /// The buttons before and after an effect: on or off, and away with it.
    fn effect_buttons(
        &self,
        kind: &str,
        name: &str,
        off: bool,
        theme: &Theme,
        cx: Cx,
    ) -> [Stateful<Div>; 2] {
        let button = |id: &str, glyph, what: String| {
            let (hover, lit) = (theme.bg_hover, theme.text);
            let id = SharedString::from(format!("{id}-{kind}"));
            div()
                .id(id.clone())
                .group(id.clone())
                .flex_none()
                .size(px(EYE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(
                    icon(glyph)
                        .size(px(13.))
                        .text_color(theme.text_muted)
                        .group_hover(id, move |s| s.text_color(lit)),
                )
                .tooltip(tooltip(what))
        };
        let (glyph, what) = if off { (Icon::EyeOff, "Turn on") } else { (Icon::Eye, "Turn off") };
        let (on, gone) = (quoted(kind), quoted(kind));
        let eye = button("eye", glyph, what.into()).on_click(cx.listener(move |this, _, _, cx| {
            if let Some((clips, _)) = this.meant(cx) {
                this.run(&format!("effect_set clip={clips} kind={on} off={}", !off), cx);
            }
            cx.emit(SettingsEvent::Keys);
        }));
        let cross = button("cross", Icon::Close, format!("Remove {}", name.to_lowercase()));
        let cross = cross.on_click(cx.listener(move |this, _, _, cx| {
            if let Some((clips, _)) = this.meant(cx) {
                this.run(&format!("effect_remove clip={clips} kind={gone}"), cx);
            }
            cx.emit(SettingsEvent::Keys);
        }));
        [eye, cross]
    }

    /// One effect: the first of its numbers beside its name, the others under
    /// it.
    fn effect(
        &mut self,
        n: &Numbers<'_>,
        info: &'static EffectInfo,
        off: bool,
        theme: &Theme,
        cx: Cx,
    ) -> Vec<AnyElement> {
        // As wide as all others, with the two buttons at its sides.
        let (name, value) = (NAME - EYE + 14., VALUE - 2.);
        let rows = n.effect(info);
        let [eye, cross] = self.effect_buttons(info.id, info.name, off, theme, cx);
        let (mut eye, mut cross) = (Some(eye), Some(cross));
        let mut all = Vec::new();
        for row in &rows {
            let empty = || div().flex_none().w(px(EYE)).id("empty");
            let (eye, cross) = (eye.take().unwrap_or_else(empty), cross.take());
            let number = self.number(row, name, value, theme, cx).flex_1().min_w_0();
            all.push(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(eye)
                    .child(number.when(off, |d| d.opacity(0.4)))
                    .child(cross.unwrap_or_else(empty))
                    .into_any_element(),
            );
        }
        all
    }

    fn own_effect(&self, kind: &str, off: bool, theme: &Theme, cx: Cx) -> AnyElement {
        let name = kind.trim_start_matches("own:").to_string();
        let [eye, cross] = self.effect_buttons(kind, &name, off, theme, cx);
        let label = div().flex_1().min_w_0().ellipsis().text_size(px(LETTERS));
        div()
            .flex_none()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(eye)
            .child(label.text_color(theme.text_muted).when(off, |d| d.opacity(0.4)).child(name))
            .child(cross)
            .into_any_element()
    }

    // ---------------------------------------------------------- its words

    /// The words of a title or a subtitle, and the line under a title.
    fn text_boxes(&self, id: &Id, window: &Window, theme: &Theme, cx: Cx) -> Vec<AnyElement> {
        [Of::Words(id.clone()), Of::Second(id.clone())]
            .into_iter()
            .filter_map(|of| {
                let input = self.field(&of)?;
                let lit = input.focus_handle(cx).is_focused(window);
                let high = if matches!(of, Of::Words(_)) { 38. } else { 0. };
                let words = div().min_h(px(high)).child(input);
                Some(boxed(theme, lit).mb(px(SPACE_MD)).child(words).into_any_element())
            })
            .collect()
    }

    fn inks(&self, now: &str, theme: &Theme, cx: Cx) -> AnyElement {
        const DOT: f32 = 20.;
        let one = |(code, name): (&'static str, &'static str), cx: Cx| {
            let on = now.eq_ignore_ascii_case(code);
            let ink = rgb(u32::from_str_radix(&code[1..], 16).unwrap_or(0xffffff));
            let ring = if on { theme.text } else { gpui::rgba(0) };
            let edge = lifted(theme, 0.2);
            div()
                .id(code)
                .size(px(DOT + 6.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border(px(1.5))
                .border_color(ring)
                .cursor_pointer()
                .when(!on, |d| d.hover(move |s| s.border_color(edge)))
                .child(div().size(px(DOT)).rounded_full().bg(ink).border_1().border_color(edge))
                .tooltip(tooltip(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.say_clips(&format!("colour={code}"), cx);
                    cx.emit(SettingsEvent::Keys);
                }))
        };
        let dots: Vec<_> = INKS.into_iter().map(|i| one(i, cx)).collect();
        // The rings stand out to the left, the dots are in line with the rest.
        div()
            .flex_none()
            .pt(px(SPACE_XS))
            .ml(px(-3.))
            .flex()
            .justify_between()
            .children(dots)
            .into_any_element()
    }

    /// Another way for a title to come: letters as that way has them, and it
    /// is shown at once.
    fn choose_style(&mut self, style: &'static Named, cx: Cx) {
        self.say_clips(&format!("style={} weight=0 spacing=0", style.id), cx);
        if let Some(c) = self.lead(cx) {
            cx.emit(SettingsEvent::Play(c.at));
        }
    }

    // -------------------------------------------------------------- comps

    /// A comp that is used here: its name, and what can be done with it.
    fn comp_card(
        &self,
        comp: &Id,
        by: &Id,
        video: &Arc<Video>,
        theme: &Theme,
        window: &Window,
        cx: Cx,
    ) -> AnyElement {
        let Some(c) = video.comp(comp) else { return div().into_any_element() };
        let used = self.line.read(cx).uses(comp);
        let button = |id: &'static str, glyph, text: &str, key: &str| {
            icon_button_sm(id, glyph, theme).tooltip(tooltip(tip(text, key)))
        };
        let (into, own, apart) = (by.clone(), by.clone(), by.clone());
        let id = comp.clone();
        let open = button("video-comp-open", Icon::Pencil, "Open and change", "Ctrl+Down");
        let open = open.on_click(cx.listener(move |_, _, _, cx| {
            cx.emit(SettingsEvent::Comp { comp: id.clone(), by: into.clone() });
        }));
        let own = (used > 1).then(|| {
            button("video-comp-own", Icon::Fork, "Make this one its own", "").on_click(cx.listener(
                move |this, _, _, cx| {
                    this.run(&format!("comp_own clip={}", name(&own)), cx);
                    cx.emit(SettingsEvent::Keys);
                },
            ))
        });
        let apart = button("video-comp-apart", Icon::Scatter, "Take apart", "Ctrl+Shift+G")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.run(&format!("comp_unpack clip={}", name(&apart)), cx);
                cx.emit(SettingsEvent::Keys);
            }));
        let length = words::length(ticks::begin(c.place.end(), video.rate));
        let inside = format!("{} \u{b7} {length}", plural(c.place.count(), "clip"));
        let times = match used {
            0 | 1 => "Once".to_string(),
            n => format!("{n} times, a change shows in all"),
        };
        div()
            .flex_none()
            .mt(px(2.))
            .mb(px(SPACE_XS))
            .pl(px(10.))
            .pr(px(SPACE_SM))
            .pt(px(SPACE_SM))
            .pb(px(SPACE_XS))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(self.name_box(comp, theme, window, cx))
                    .child(open)
                    .children(own)
                    .child(apart),
            )
            .child(div().pr(px(SPACE_XS)).child(fact("Inside", inside, theme)))
            .child(div().pr(px(SPACE_XS)).child(fact("Used", times, theme)))
            .into_any_element()
    }

    /// The name of a comp, to be changed in place.
    fn name_box(&self, comp: &Id, theme: &Theme, window: &Window, cx: Cx) -> Div {
        let input = self.field(&Of::Comp(comp.clone()));
        let lit = input.as_ref().is_some_and(|i| i.focus_handle(cx).is_focused(window));
        let edge = lifted(theme, 0.14);
        div()
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .ml(px(-SPACE_SM))
            .px(px(SPACE_SM - 1.))
            .flex()
            .items_center()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if lit { theme.focus_ring } else { gpui::rgba(0) })
            .when(!lit, |d| d.hover(move |s| s.border_color(edge)))
            .children(input.map(|i| div().w_full().child(i)))
    }

    /// The comp that is open, when nothing in it is chosen.
    fn of_comp(&mut self, id: &Id, theme: &Theme, window: &Window, cx: Cx) -> Vec<AnyElement> {
        let video = self.video(cx);
        let Some(comp) = video.comp(id) else { return Vec::new() };
        let sign = icon(Icon::Comp).flex_none().size(px(ICON)).text_color(theme.text_muted);
        let used = self.line.read(cx).uses(id);
        let (place, rate) = (&comp.place, video.rate);
        let shape = format!("{}, as the video", shape_name(video.size));
        vec![
            self.who(sign, "This comp", 0, theme),
            self.part("About", theme, cx, |this, cx| {
                let input = this.field(&Of::Comp(id.clone()));
                let lit = input.as_ref().is_some_and(|i| i.focus_handle(cx).is_focused(window));
                let inside = place.clips().filter(|(_, c)| c.comp().is_some()).count();
                let layers = place.tracks.iter().filter(|t| !t.clips.is_empty()).count();
                let mut rows = vec![
                    boxed(theme, lit).mb(px(SPACE_SM)).children(input).into_any_element(),
                    fact("Length", words::length(ticks::begin(place.end(), rate)), theme),
                    fact("Layers", layers.to_string(), theme),
                    fact("Clips", place.count().to_string(), theme),
                ];
                if inside > 0 {
                    rows.push(fact("Comps in it", inside.to_string(), theme));
                }
                let used = if used == 0 { "Not yet".into() } else { plural(used, "time") };
                rows.push(fact("Used", used, theme));
                rows.push(fact("Shape", shape, theme));
                rows
            }),
        ]
    }

    // ------------------------------------------------------- a transition

    fn of_way(
        &mut self,
        id: &Id,
        between: &[Id; 2],
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: Cx,
    ) -> Vec<AnyElement> {
        let video = self.video(cx);
        let comp = self.line.read(cx).comp().cloned();
        let Some(place) = video.place(comp.as_deref()) else { return Vec::new() };
        let mut ways = place.tracks.iter().flat_map(|t| &t.transitions);
        let Some(t) = ways.find(|t| t.id == *id) else { return Vec::new() };
        let sign = icon(Icon::Transition).flex_none().size(px(ICON)).text_color(theme.text_muted);
        let long = way(t.length, room_for(place, between), video.rate);
        let kind = t.kind.to_string();
        let kinds = self.part("Kind", theme, cx, |this, cx| {
            let choose = |this: &mut Self, one: &'static Named, cx: Cx| {
                if let Some((before, _)) = this.meant(cx) {
                    this.run(&format!("transition_set after={before} kind={}", one.id), cx);
                }
            };
            let all = table::TRANSITIONS;
            vec![this.tiles(all, Key::Way, &kind, 3, [wide, 0.6], theme, window, cx, choose)]
        });
        let length = self.part("Length", theme, cx, |this, cx| vec![this.row(&long, theme, cx)]);
        vec![self.who(sign, "Transition", 0, theme), kinds, under_a_line(length, theme)]
    }

    // --------------------------------------------------------- the video

    /// Nothing is chosen: the video itself.
    fn of_video(&mut self, theme: &Theme, cx: Cx) -> Vec<AnyElement> {
        let video = self.video(cx);
        let sign = icon(Icon::Film).flex_none().size(px(ICON)).text_color(theme.text_muted);
        let steps = self.cut.read(cx).history().map_or(0, |h| h.path().count());
        let shape = self.part("Shape", theme, cx, |_, cx| {
            let now = shape_name(video.size);
            let tile = |i: usize, cx: Cx| {
                let shape = &SHAPES[i];
                shape_tile(shape, shape.0 == now, 18., theme).on_click(cx.listener(
                    move |_, _, _, cx| {
                        cx.emit(SettingsEvent::Shape(SHAPES[i].1));
                        cx.emit(SettingsEvent::Keys);
                    },
                ))
            };
            let row = |from: usize, cx: Cx| {
                let four: Vec<_> = (from..from + 4).map(|i| tile(i, cx)).collect();
                div()
                    .flex_none()
                    .mx(px(-SPACE_XS))
                    .pb(px(SPACE_XS))
                    .flex()
                    .gap(px(SPACE_XS))
                    .children(four)
            };
            let [w, h] = video.size;
            vec![
                row(0, cx).into_any_element(),
                row(4, cx).into_any_element(),
                fact("Size", format!("{w} \u{d7} {h}"), theme),
                fact("Frame rate", per_second(video.rate), theme),
            ]
        });
        let sound = self.part("Sound", theme, cx, |_, _| {
            let loud = match video.loudness {
                Some(l) => format!("{} LUFS", number(l)).replace('-', "\u{2212}"),
                None => "As it is".into(),
            };
            vec![fact("Target loudness", loud, theme), fact("Peaks below", "\u{2212}1 dB", theme)]
        });
        let about = self.part("About", theme, cx, |_, _| {
            let all = video.tally();
            let mut rows = vec![
                fact("Length", words::length(ticks::begin(video.end(), video.rate)), theme),
                fact("Layers", all.layers.to_string(), theme),
                fact("Clips", all.clips.to_string(), theme),
            ];
            if all.comps > 0 {
                rows.push(fact("Comps", all.comps.to_string(), theme));
            }
            rows.push(fact("Steps so far", steps.to_string(), theme));
            rows
        });
        vec![
            self.who(sign, "This video", 0, theme),
            shape,
            under_a_line(sound, theme),
            under_a_line(about, theme),
        ]
    }
}

/// How high the pictures of the looks are for their width.
const LOOK: f32 = 0.625;
/// With one press of a key, and with Shift: so much of the whole slider.
const LITTLE: f32 = 1. / 200.;
const MUCH: f32 = 1. / 20.;

/// Something that is quiet about where it ends.
fn under_a_line(part: AnyElement, theme: &Theme) -> AnyElement {
    let line = bhippi_ui::theme::mix(theme.bg, theme.border, 0.7);
    div().flex_none().border_t_1().border_color(line).child(part).into_any_element()
}

fn quoted(word: &str) -> String {
    name(word)
}

/// `30 fps`, `29.97 fps`.
fn per_second(rate: Rate) -> String {
    let n = (rate.per_second() * 100.0).round() / 100.0;
    format!("{} fps", number(n))
}
