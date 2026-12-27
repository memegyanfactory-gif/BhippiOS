//! How the shelves look: a name and a field to search in, and under them
//! tiles, sounds or lines. Only what is in view is made.

use std::path::PathBuf;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, icon_button_sm, menu_row, menu_separator, popover, tooltip};
use bhippi_ui::layer;
use bhippi_ui::scrollbar::{self, Axis};
use bhippi_ui::theme::{
    ICON_SM, RADIUS, SPACE_MD, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme, with_alpha,
};
use bhippi_video::json::quote;
use gpui::{
    AnyElement, BorderStyle, BoxShadow, ClickEvent, Corners, Div, FontWeight, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, PathPromptOptions, Rgba, Stateful, anchored,
    canvas, div, fill, point, quad, rgb, rgba, size, transparent_black,
};

use super::files::Seen;
use super::rows::{BESIDE, Row, What as In, picture};
use super::*;
use crate::line::shades::{Shades, part};
use crate::parts::lifted;
use crate::room::in_room;

/// The list has so much room at its sides: at the right there is the bar that
/// shows how far down it is.
const SIDE: f32 = 4.;
const BAR: f32 = 10.;
const ROUND: f32 = 8.;
/// What lies on a picture: how long it is.
const ON_PICTURE: u32 = 0x000000;

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.old.drain(..) {
            cx.drop_image(image, Some(window));
        }
        self.tiles.update(cx, |t, cx| t.clear(window, cx));
        let Some(shelf) = self.shown else { return div().into_any_element() };
        let theme = active_theme(window, cx);
        let view = cx.entity();
        let list = in_room(move |room, window, cx| {
            let room = [room.width, room.height].map(f32::from);
            view.update(cx, |this, cx| this.list(room, window, cx))
        });
        div()
            .id("video-library")
            .size_full()
            .flex()
            .flex_col()
            .child(self.head(shelf, &theme, cx))
            .child(self.search_field(&theme, window, cx))
            .child(div().flex_1().min_h_0().child(list.size_full()))
            .children(self.comp_menu(&theme, cx))
            .into_any_element()
    }
}

impl Library {
    fn head(&self, shelf: Shelf, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let files = matches!(shelf, Shelf::Media | Shelf::Sound).then(|| {
            icon_button_sm("video-shelf-files", Icon::FolderOpen, theme)
                .tooltip(tooltip("Add files from this PC"))
                .on_click(cx.listener(|this, _, _, cx| this.ask_for_files(cx)))
        });
        div()
            .flex_none()
            .h(px(34.))
            .pl(px(SIDE + 2.))
            .pr(px(BAR - 4.))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(shelf.name()),
            )
            .children(files)
            .child(
                icon_button_sm("video-shelf-close", Icon::Close, theme)
                    .tooltip(tooltip("Close"))
                    .on_click(cx.listener(|this, _, _, cx| this.open(None, cx))),
            )
    }

    fn search_field(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let focused = self.search.focus_handle(cx).is_focused(window);
        let some = !self.search.read(cx).text().is_empty();
        let clear = some.then(|| {
            icon_button_sm("video-shelf-all", Icon::Close, theme)
                .mr(px(-6.))
                .tooltip(tooltip("Show all"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_all(cx);
                    cx.emit(LibraryEvent::Keys);
                }))
        });
        div().flex_none().pl(px(SIDE)).pr(px(BAR)).pb(px(SPACE_MD)).child(
            div()
                .h(px(30.))
                .px(px(SPACE_MD + 1.))
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .rounded(px(RADIUS))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(if focused { theme.focus_ring } else { edge(theme) })
                .child(
                    icon(Icon::Search).flex_none().size(px(ICON_SM)).text_color(theme.text_faint),
                )
                .child(div().flex_1().min_w_0().child(self.search.clone()))
                .children(clear),
        )
    }

    fn list(
        &mut self,
        [w, h]: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = active_theme(window, cx);
        let wide = w - SIDE - BAR;
        let font = window.text_style().font();
        self.lay(wide, &font, window, cx);
        let top = -f32::from(self.scroll().offset().y);
        let seen = self.laid.rows.seen(top - 40., top + h + 40.);
        let rows: Vec<Row> = self.laid.rows.all[seen].to_vec();
        self.fetch_seen(&rows, cx);
        let rows: Vec<AnyElement> =
            rows.iter().flat_map(|r| self.row(r, wide, &theme, window, cx)).collect();
        let high = self.laid.rows.high + 14.;
        let bar = scrollbar::for_handle(
            "video-shelf-bar",
            Axis::Vertical,
            self.scroll(),
            &theme,
            window,
            cx,
        );
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("video-shelf")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(self.scroll())
                    // Room for the ring around the first ones.
                    .pt(px(2.))
                    .pl(px(SIDE))
                    .pr(px(BAR))
                    .child(div().relative().w_full().h(px(high)).children(rows)),
            )
            .children(bar)
            .into_any_element()
    }

    /// Fetches the pictures and waves of the files in these rows.
    fn fetch_seen(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        let items = rows.iter().flat_map(|r| match &r.what {
            In::Tiles(all) => all.clone(),
            In::Sound(i) => *i..*i + 1,
            _ => 0..0,
        });
        let files = items.filter_map(|i| match &self.laid.items[i].what {
            What::File(file) => self.file(*file).map(|f| f.found.clone()),
            _ => None,
        });
        let files: Vec<_> = files.collect();
        if !files.is_empty() {
            self.fetch(&files, cx);
        }
    }

    fn row(
        &mut self,
        row: &Row,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let at = || div().absolute().top(px(row.top)).left_0().w(px(wide)).h(px(row.high));
        let one = match &row.what {
            In::Group(i) => self.group(at(), *i, theme, cx).into_any_element(),
            In::Hint(i) => at()
                .px(px(2.))
                .text_size(px(TEXT_META))
                .line_height(px(17.))
                .text_color(theme.text_faint)
                .child(self.laid.hints[*i].clone())
                .into_any_element(),
            In::Switch => at().child(self.switch(theme, cx)).into_any_element(),
            In::Tiles(all) => {
                let size = picture(wide);
                let left = |k: usize| k as f32 * (size[0] + BESIDE);
                let all = all.clone().enumerate();
                return all
                    .map(|(k, i)| self.tile_box(i, [left(k), row.top], size, theme, window, cx))
                    .collect();
            }
            In::Sound(i) => self.sound_row(at(), *i, theme, cx).into_any_element(),
            In::Line(i) => self.line_row(at(), *i, theme, cx).into_any_element(),
        };
        vec![one]
    }

    fn group(&self, at: Div, i: usize, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let group = &self.laid.groups[i];
        let small = |id: &'static str, glyph, text: &'static str| {
            icon_button_sm(id, glyph, theme).tooltip(tooltip(text))
        };
        let more = match group.more {
            Some(More::NewComp) => vec![
                small("video-new-comp", Icon::Plus, "New comp")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LibraryEvent::NewComp))),
            ],
            Some(More::Lines) => vec![
                small("video-lines-file", Icon::FolderOpen, "Read them from a file (.srt, .vtt)")
                    .on_click(cx.listener(|this, _, _, cx| this.ask_for_subtitles(cx))),
                small("video-new-line", Icon::Plus, "Add a line at the playhead")
                    .on_click(cx.listener(|this, _, window, cx| this.new_line(window, cx))),
            ],
            None => Vec::new(),
        };
        at.pl(px(2.))
            // The buttons are higher than the name.
            .pb(px(6.))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(group.name.clone()),
            )
            .children(more)
    }

    /// Effects go onto the clip, or lie over everything under them.
    fn switch(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let one = |id: &'static str, glyph, text: &'static str, about: &'static str, over: bool| {
            let on = self.over_all == over;
            let (ink, lit) = (theme.text_muted, theme.text);
            div()
                .id(id)
                .flex_1()
                .h(px(25.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(RADIUS - 1.))
                .cursor_pointer()
                .text_size(px(TEXT_META))
                .text_color(if on { lit } else { ink })
                .when(on, |d| d.bg(lifted(theme, 0.1)))
                .when(!on, |d| d.hover(move |s| s.text_color(lit)))
                .child(icon(glyph).size(px(13.)).text_color(if on { lit } else { ink }))
                .child(text)
                .tooltip(tooltip(about))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.over_all = over;
                    cx.notify();
                }))
        };
        div()
            .mt(px(1.))
            .p(px(1.))
            .flex()
            .gap(px(2.))
            .rounded(px(RADIUS + 1.))
            .border_1()
            .border_color(edge(theme))
            .bg(theme.bg_raised)
            .child(one(
                "video-on-clip",
                Icon::Film,
                "On the clip",
                "Goes onto the selected clip, or the one at the playhead",
                false,
            ))
            .child(one(
                "video-as-layer",
                Icon::Layers,
                "As a layer",
                "Lies over everything and changes all that is under it",
                true,
            ))
    }

    // ---------------------------------------------------------- the tiles

    fn tile_box(
        &mut self,
        i: usize,
        [left, top]: [f32; 2],
        [w, h]: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = window.scale_factor();
        let pixels = [w, h].map(|n| (n * scale).round() as u32);
        let item = &self.laid.items[i];
        let (name, about) = (item.name.clone(), item.about.clone());
        let key = match &item.what {
            What::Drawn(key, _) => Some(key.clone()),
            What::Style(style) => Some(Key::Words(style.id)),
            What::File(_) => None,
        };
        let chosen = matches!(&item.what, What::Style(s) if *s.id == *self.video.subtitles);
        let comp = match &key {
            Some(Key::Comp(id)) => Some(id.clone()),
            _ => None,
        };
        let path = match &item.what {
            What::File(file) => self.file(*file).map(|f| f.found.path.clone()),
            _ => None,
        };
        let thing = self.thing(i);

        // What it shows, how far along it the mouse is, how long it is.
        let mut sign = None;
        let (image, along, tag) = match (&key, &path) {
            (Some(key), _) => {
                let end = comp.as_ref().and_then(|c| self.video.comp(c)).map(|c| c.place.end());
                let rate = self.video.rate;
                let tag = end.map(|end| match end {
                    0 => SharedString::from("empty"),
                    end => words::length(ticks::begin(end, rate)).into(),
                });
                // Of what is only heard there is no picture.
                let heard = comp.as_ref().is_some_and(|c| !self.video.comp_is_seen(c));
                sign = heard.then_some(if end == Some(0) { Icon::Comp } else { Icon::Wave });
                self.tiles.update(cx, |t, cx| {
                    let image = if heard { None } else { t.tile(key, pixels, cx) };
                    (image, t.along(key), tag)
                })
            }
            (None, Some(path)) => {
                let about = self.files.about(path);
                let still = about.and_then(|a| match &a.seen {
                    Seen::Picture(image) => Some(image.clone()),
                    _ => None,
                });
                if about.is_some_and(|a| matches!(a.seen, Seen::Never)) {
                    sign = Some(Icon::Film);
                }
                let peek = self.files.peek(path);
                let end = about.map_or(0, |a| a.end);
                let along = peek.as_ref().map(|p| p.0).filter(|_| end > 0);
                let tag = (end > 0).then(|| SharedString::from(words::length(end)));
                (peek.and_then(|p| p.1).or(still), along, tag)
            }
            _ => (None, None, None),
        };
        let over = self.hover == Some(i);
        let ring = match (chosen, over) {
            (true, _) => Some(theme.text),
            (_, true) => Some(theme.text_faint),
            _ => None,
        };
        let ghost = image.clone();
        let seen = canvas(
            |_, _, _| {},
            move |b, (), window, _| {
                if let Some(image) = image {
                    let _ = window.paint_image(b, Corners::all(px(ROUND)), image, 0, false);
                }
                window.paint_layer(b.dilate(px(2.)), |window| frame(b, ring, along, window));
            },
        );
        let pencil = comp.clone().filter(|_| over).map(|id| {
            div()
                .id("change")
                .absolute()
                .right(px(4.))
                .top(px(4.))
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .bg(with_alpha(rgb(ON_PICTURE), 0.66))
                .hover(|s| s.bg(with_alpha(rgb(ON_PICTURE), 0.85)))
                .child(icon(Icon::Pencil).size(px(12.)).text_color(rgb(0xe8e8e8)))
                .tooltip(tooltip("Open and change"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(LibraryEvent::Open(id.clone()));
                }))
        });
        let tag = tag.map(|text| {
            on_picture(text).absolute().right(px(5.)).bottom(px(5.)).into_any_element()
        });
        let picture = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .rounded(px(ROUND))
            .bg(theme.bg_raised)
            .child(seen.size_full())
            .children(sign.map(|glyph| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(glyph).size(px(20.)).text_color(theme.text_faint))
            }))
            .children(tag)
            .children(pencil);
        // Comps and films are looked through by moving over them.
        let scrubs = comp.is_some() || path.is_some();
        let (on_key, on_path) = (key.clone(), path.clone());
        let begins = SIDE + left;
        let tile = div()
            .id(("video-tile", i))
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .cursor_pointer()
            .child(picture)
            .child(
                // What it is stands at the name: over the picture it would
                // cover what is shown there.
                div()
                    .id("name")
                    .pt(px(5.))
                    .px(px(2.))
                    .ellipsis()
                    .text_size(px(TEXT_META))
                    .text_color(if over || chosen { theme.text } else { theme.text_muted })
                    .child(name.clone())
                    .when(!about.is_empty(), |d| d.tooltip(tooltip(about))),
            )
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                this.hovers(i, *on, key.as_ref(), path.as_deref(), cx);
            }))
            .when(scrubs, |d| {
                d.on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                    let from = this.scroll().bounds().left() + px(begins);
                    let part = (f32::from(e.position.x - from) / w).clamp(0., 1.);
                    match (&on_key, &on_path) {
                        (Some(key), _) => {
                            this.tiles.update(cx, |t, cx| t.over(key, Some(part), cx));
                        }
                        (_, Some(path)) => this.peek(path, part, cx),
                        _ => {}
                    }
                }))
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                // The second click of two is not meant to do it once more.
                if e.click_count() == 1 {
                    this.use_it(i, cx);
                }
            }));
        let tile = match comp {
            Some(id) => tile.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.menu = Some((e.position, id.clone()));
                    cx.stop_propagation();
                    cx.notify();
                }),
            ),
            None => tile,
        };
        pulled(tile, thing, name, ghost).into_any_element()
    }

    /// What is put into the video by this item.
    fn thing(&self, i: usize) -> Option<Thing> {
        match &self.laid.items.get(i)?.what {
            What::Drawn(_, thing) => Some(thing.clone()),
            What::Style(_) => None,
            What::File(file) => {
                let path: PathBuf = self.file(*file)?.found.path.clone();
                Some(Thing::Files([path].into()))
            }
        }
    }

    /// A click: it goes where the playhead is.
    fn use_it(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(thing) = self.thing(i) {
            let over = self.over_all;
            self.line.update(cx, |line, cx| line.put(thing, over, cx));
        } else if let Some(What::Style(style)) = self.laid.items.get(i).map(|i| &i.what) {
            let text = format!("subtitles_style style={}", style.id);
            self.line.update(cx, |line, cx| line.run(&text, None, cx));
        }
        cx.emit(LibraryEvent::Keys);
    }

    fn hovers(
        &mut self,
        i: usize,
        on: bool,
        key: Option<&Key>,
        path: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) {
        if on {
            self.hover = Some(i);
        } else if self.hover == Some(i) {
            self.hover = None;
        }
        match (key, path) {
            // It is told where the mouse is with the first move.
            (Some(Key::Comp(_)), _) if on => {}
            (Some(key), _) if on => self.tiles.update(cx, |t, cx| t.over(key, None, cx)),
            (Some(key), _) => self.tiles.update(cx, |t, cx| t.off(key, cx)),
            (_, Some(path)) if !on => self.peek_away(path, cx),
            _ => {}
        }
        cx.notify();
    }

    // ---------------------------------------------------------- the sounds

    fn sound_row(
        &self,
        at: Div,
        i: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let item = &self.laid.items[i];
        let (name, about) = (item.name.clone(), item.about.clone());
        let What::File(file) = item.what else { return at.into_any_element() };
        let Some(path) = self.file(file).map(|f| f.found.path.clone()) else {
            return at.into_any_element();
        };
        let kind = match file.0 {
            Kind::Sound(0) => bhippi_video::Kind::Music,
            Kind::Sound(1) => bhippi_video::Kind::Voice,
            _ => bhippi_video::Kind::Effects,
        };
        let seen = self.files.about(&path);
        let end = seen.map_or(0, |a| a.end);
        let bars = seen.and_then(|a| match &a.seen {
            Seen::Wave(bars) => Some(bars.clone()),
            _ => None,
        });
        let never = seen.is_some_and(|a| matches!(a.seen, Seen::Never));
        let heard = self.heard(&path);
        let (plays, done) = heard.map_or((false, None), |(plays, at)| {
            (plays, (end > 0).then(|| at as f32 / end as f32))
        });
        let ink = Shades::new(theme).of(kind).wave;
        let wave = canvas(
            |_, _, _| {},
            move |b, (), window, _| {
                if let Some(bars) = bars {
                    paint_wave(b, &bars, done, ink, window);
                }
            },
        );
        let listen = path.clone();
        let button = div()
            .id("listen")
            .flex_none()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(lifted(theme, 0.07))
            .hover({
                let over = lifted(theme, 0.16);
                move |s| s.bg(over)
            })
            .child(
                icon(if plays { Icon::PauseFilled } else { Icon::PlayFilled })
                    .size(px(12.))
                    .text_color(theme.text),
            )
            .tooltip(tooltip(if plays { "Stop" } else { "Listen" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.listen(&listen, cx);
            }));
        let length = match (never, end) {
            (true, _) => SharedString::from("Cannot be read"),
            (_, 0) => SharedString::default(),
            (_, end) => words::length(end).into(),
        };
        let hover = theme.bg_hover;
        let row = at
            .id(("video-sound", i))
            .pl(px(4.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(RADIUS + 1.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(button)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_MD))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .ellipsis()
                                    .text_size(px(12.5))
                                    .text_color(theme.text)
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_faint)
                                    .child(length),
                            ),
                    )
                    .child(wave.w_full().h(px(22.))),
            )
            .tooltip(tooltip(about))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                if e.click_count() == 1 {
                    this.use_it(i, cx);
                }
            }));
        pulled(row, Some(Thing::Files([path].into())), name, None).into_any_element()
    }

    /// Files from anywhere on this PC, by a window of the system.
    fn ask_for_files(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add".into()),
        };
        let picked = bhippi_ui::outside::prompt_for_paths(cx, options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update(cx, |this, cx| {
                let thing = Thing::Files(paths.into());
                this.line.update(cx, |line, cx| line.put(thing, false, cx));
            });
        })
        .detach();
    }

    fn ask_for_subtitles(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Read".into()),
        };
        let picked = bhippi_ui::outside::prompt_for_paths(cx, options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let mut text = String::from("subtitles_import file=");
            quote(&mut text, &path.to_string_lossy().replace('\\', "/"));
            let _ = this.update(cx, |this, cx| {
                this.line.update(cx, |line, cx| line.run(&text, None, cx));
            });
        })
        .detach();
    }

    // ----------------------------------------------------------- the lines

    fn line_row(&self, at: Div, i: usize, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let line = &self.lines.all[i];
        let lit = self.is_lit(i);
        let hover = theme.bg_hover;
        let moment = line.at;
        let time = div()
            .id("time")
            .absolute()
            .left(px(6.))
            .top(px(lines::AROUND / 2.))
            .h(px(lines::ROW))
            .w(px(lines::TIME - 12.))
            .flex()
            .items_center()
            .text_size(px(11.5))
            .text_color(if lit { theme.text_muted } else { theme.text_faint })
            .cursor_pointer()
            .child(lines::said_at(self.video.rate.seconds(line.at)))
            .tooltip(tooltip("Go there"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.line.update(cx, |line, cx| line.show_at(moment, cx));
                cx.emit(LibraryEvent::Keys);
            }));
        let words = div()
            .absolute()
            .left(px(lines::TIME))
            .right(px(8.))
            .top(px(lines::AROUND / 2.))
            .text_size(px(lines::LETTERS))
            .line_height(px(lines::ROW))
            .text_color(theme.text);
        let id = line.id.clone();
        let field = self.writes(&line.id).cloned();
        let writes = field.is_some();
        let words = match field {
            Some(field) => words.child(field),
            None => words.child(line.text.clone()),
        };
        at.id(("video-line", i))
            .rounded(px(RADIUS + 1.))
            .cursor_text()
            .border_1()
            .border_color(if writes { theme.focus_ring } else { gpui::transparent_black().into() })
            .when(lit, |d| d.bg(theme.bg_active))
            .when(!lit && !writes, |d| d.hover(move |s| s.bg(hover)))
            .when(!writes, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        // Or the pane takes the keys away again.
                        window.prevent_default();
                        this.write(&id, window, cx);
                    }),
                )
            })
            .child(time)
            .child(words)
    }

    // ----------------------------------------------- a comp's own buttons

    fn comp_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, id) = self.menu.clone()?;
        let comp = self.video.comp(&id)?;
        let uses = self.video.places().flat_map(|(_, p)| p.clips());
        let uses = uses.filter(|(_, c)| c.comp() == Some(&id)).count();
        type Act = fn(&mut Library, Id, &mut Context<Library>);
        let row = |glyph, label: String, act: Act, cx: &mut Context<Self>| {
            let id = id.clone();
            menu_row(format!("video-shelf-comp-{label}"), Some(glyph), label, None, false, theme)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    act(this, id.clone(), cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let mut rows = vec![row(
            Icon::Pencil,
            "Open and change".into(),
            |_, id, cx| cx.emit(LibraryEvent::Open(id)),
            cx,
        )];
        if !comp.place.is_empty() {
            rows.push(row(
                Icon::Plus,
                "Put it at the playhead".into(),
                |this, id, cx| {
                    this.line.update(cx, |line, cx| line.put(Thing::Comp(id), false, cx));
                },
                cx,
            ));
        }
        if uses > 0 {
            rows.push(row(
                Icon::Target,
                "Show where it is used".into(),
                |_, id, cx| cx.emit(LibraryEvent::Use(id)),
                cx,
            ));
        }
        rows.push(menu_separator(theme).into_any_element());
        let label = match uses {
            0 => "Remove".into(),
            1 => "Remove, with its clip".into(),
            n => format!("Remove, with its {n} clips"),
        };
        rows.push(row(
            Icon::Trash,
            label,
            |this, id, cx| {
                this.line.update(cx, |line, cx| line.run(&format!("comp_remove {id}"), None, cx));
            },
            cx,
        ));
        let card = popover("video-shelf-comp", theme).w(px(230.)).children(rows);
        let card = card.on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.menu = None;
            cx.notify();
        }));
        let card = anchored().position(at).snap_to_window_with_margin(px(8.)).child(card);
        Some(layer(card).into_any_element())
    }
}

/// Around something raised: on white one would not see where it ends.
fn edge(theme: &Theme) -> Rgba {
    if theme.is_dark() { theme.bg_raised } else { theme.border }
}

/// A few letters on a picture.
fn on_picture(text: SharedString) -> Div {
    div()
        .h(px(16.))
        .px(px(5.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(with_alpha(rgb(ON_PICTURE), 0.66))
        .text_size(px(10.5))
        .text_color(rgb(0xeeeeee))
        .child(text)
}

/// The ring around a tile, and how far along it the mouse is.
fn frame(b: gpui::Bounds<Pixels>, ring: Option<Rgba>, along: Option<f32>, window: &mut Window) {
    let none = transparent_black();
    if let Some(ring) = ring {
        let b = b.dilate(px(1.5));
        window.paint_quad(quad(b, px(ROUND + 1.5), none, px(1.5), ring, BorderStyle::Solid));
    }
    if let Some(along) = along {
        let from = b.left() + px(6.);
        let long = (b.size.width - px(12.)) * along;
        let line =
            gpui::Bounds { origin: point(from, b.bottom() - px(4.)), size: size(long, px(2.)) };
        window.paint_quad(fill(line, rgb(0xf2f2f2)).corner_radii(px(1.)));
    }
}

fn paint_wave(
    b: gpui::Bounds<Pixels>,
    bars: &[f32],
    done: Option<f32>,
    ink: Rgba,
    window: &mut Window,
) {
    let each = b.size.width / bars.len().max(1) as f32;
    let (wide, middle) = (each * 0.6, b.top() + b.size.height / 2.);
    for (i, tall) in bars.iter().enumerate() {
        let high = (b.size.height * *tall).max(px(1.5));
        let place = gpui::Bounds {
            origin: point(b.left() + each * i as f32, middle - high / 2.),
            size: size(wide, high),
        };
        let gone = done.is_none_or(|d| (i as f32) < d * bars.len() as f32);
        let ink = part(ink, if gone { 1. } else { 0.42 });
        window.paint_quad(fill(place, ink).corner_radii(wide / 2.));
    }
}

/// It can be pulled away from the shelf. A small picture of it follows the
/// mouse.
fn pulled(
    of: Stateful<Div>,
    thing: Option<Thing>,
    name: SharedString,
    image: Option<Arc<RenderImage>>,
) -> Stateful<Div> {
    let Some(thing) = thing else { return of };
    of.on_drag(thing, move |_, at, _, cx| {
        cx.stop_propagation();
        let (name, image) = (name.clone(), image.clone());
        cx.new(|_| Ghost { at, name, image })
    })
}

/// What follows the mouse.
struct Ghost {
    /// Where the mouse took it.
    at: Point<Pixels>,
    name: SharedString,
    image: Option<Arc<RenderImage>>,
}

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let image = self.image.clone().map(|image| {
            let seen = canvas(
                |_, _, _| {},
                move |b, (), window, _| {
                    let _ = window.paint_image(b, Corners::all(px(5.)), image, 0, false);
                },
            );
            seen.w(px(57.)).h(px(32.))
        });
        div().pl(self.at.x + px(12.)).pt(self.at.y + px(12.)).child(
            div()
                .p(px(3.))
                .flex()
                .items_center()
                .rounded(px(RADIUS))
                .bg(theme.popover)
                .border_1()
                .border_color(theme.window_border)
                .shadow(vec![BoxShadow {
                    color: rgba(0x00000066).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(0.),
                }])
                .children(image)
                .child(
                    div()
                        .px(px(7.))
                        .py(px(3.))
                        .max_w(px(190.))
                        .ellipsis()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text)
                        .child(self.name.clone()),
                ),
        )
    }
}
