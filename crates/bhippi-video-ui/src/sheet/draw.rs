//! How the window for exports looks: the shapes at the left, what is chosen
//! about them at the right, and at the foot what will come out.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{
    Segment, icon_button, menu_separator, outline_button, popover, popover_title, segmented,
    tooltip,
};
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::status::motion;
use bhippi_ui::theme::{
    RADIUS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme,
};
use gpui::{
    AnyElement, Corner, Div, ExternalPaths, FontWeight, IntoElement, MouseButton, ObjectFit,
    Render, SharedString, Stateful, anchored, canvas, div, img, point, prelude::*, px, rgba,
};

use super::*;
use crate::desk::shapes::shape_name;
use crate::parts::{bar, lifted, main_button};
use crate::words;
use bhippi_ui::room::in_room;

/// It is no wider than this, and so far from the edges of its pane.
const WIDEST: f32 = 880.;
const AWAY: f32 = 16.;
const ROUND: f32 = 18.;
/// How wide the options are, and how far from the shapes.
const OPTIONS: f32 = 262.;
const GAP: f32 = 24.;
/// In a narrower window they are under the shapes.
const NARROW: f32 = 660.;
/// How high the picture of a shape is, and of one that is wide. None is wider
/// than the last.
const TALL: f32 = 148.;
const LOW: f32 = 118.;
const LONG: f32 = 280.;
const SIDES: f32 = 22.;
/// It comes in so long.
const COMES: f32 = 0.22;

/// How large the picture of a shape is.
pub(super) fn tile(size: [u32; 2]) -> [f32; 2] {
    let shape = size[0].max(1) as f32 / size[1].max(1) as f32;
    let wide = (if shape > 1.5 { LOW } else { TALL } * shape).min(LONG);
    [wide.max(2.), (wide / shape).max(2.)]
}

/// Kinds of files that are wanted less often, with what they are good for.
type Others = &'static [(Format, &'static str)];
const OTHERS: [(&str, Others); 3] = [
    (
        "Video",
        &[
            (Format::Mov, "For Apple's programs and other editors"),
            (Format::Mkv, "For VLC and media centres"),
            (Format::Webm, "For websites"),
            (Format::Av1, "The smallest, for new devices"),
            (Format::Avi, "For older players"),
            (Format::Wmv, "For older programs on Windows"),
            (Format::Mpg, "For DVDs and older devices"),
            (Format::Ts, "For television and streams"),
            (Format::Flv, "For older websites"),
            (Format::ProRes, "For other editors, very large"),
            (Format::Dnxhr, "For Avid and other editors, large"),
            (Format::Lossless, "Nothing is lost, very large"),
        ],
    ),
    (
        "Pictures",
        &[
            (Format::Webp, "Moves like a GIF, smaller and in all colours"),
            (Format::Apng, "Moves like a GIF, and nothing is lost"),
            (Format::Png, "Every picture as a file, nothing is lost"),
            (Format::Jpeg, "Every picture as a small file"),
        ],
    ),
    (
        "Sound",
        &[
            (Format::Mp3, "Plays everywhere"),
            (Format::Wav, "Nothing is lost, for other programs"),
            (Format::M4a, "Small, for phones and Apple"),
            (Format::Flac, "Nothing is lost, half as large as WAV"),
            (Format::Ogg, "For games and websites"),
            (Format::Opus, "The smallest, for voices and the web"),
            (Format::Aac, "Small, with nothing around it"),
            (Format::Aiff, "Nothing is lost, for Apple's programs"),
            (Format::Wma, "For older programs on Windows"),
        ],
    ),
];
/// So many of them lie beside each other, this high.
const BESIDE: u16 = 3;
const KIND: f32 = 30.;

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.old.drain(..) {
            cx.drop_image(image, Some(window));
        }
        if std::mem::take(&mut self.keys) {
            window.focus(&self.focus);
        }
        if self.scale != window.scale_factor() {
            self.scale = window.scale_factor();
            self.draw_all(cx);
        }
        let view = cx.entity();
        let all = in_room(move |room, window, cx| {
            let room = [room.width, room.height].map(f32::from);
            view.update(cx, |this, cx| this.all(room, window, cx))
        });
        div()
            .id("video-export")
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.shut = false))
            .on_key_down(cx.listener(Self::key))
            // Files are not for this.
            .on_drop(|_: &ExternalPaths, _, cx| cx.stop_propagation())
            .size_full()
            .child(all.size_full())
    }
}

impl Sheet {
    fn all(
        &mut self,
        [w, h]: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = active_theme(window, cx);
        let since = self.since.elapsed().as_secs_f32() / COMES;
        let there = if motion(cx) && since < 1. {
            window.request_animation_frame();
            ease_out_cubic(since)
        } else {
            1.
        };
        let wide = (w - AWAY * 2.).clamp(0., WIDEST);
        let below = wide < NARROW;
        let head = div()
            .flex_none()
            .flex()
            .items_center()
            .pt(px(16.))
            .pb(px(6.))
            .pl(px(SIDES))
            .pr(px(16.))
            .child(
                div().flex_1().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("Export"),
            )
            .child(
                icon_button("video-export-close", Icon::Close, false, &theme)
                    .tooltip(tooltip("Close (Esc)"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Close))),
            );
        let body = div()
            .flex()
            .when(below, |d| d.flex_col())
            .gap(px(GAP))
            .pt(px(8.))
            .pb(px(18.))
            .px(px(SIDES))
            .child(self.left(&theme, cx).when(!below, |d| d.flex_1()))
            .child(self.options(&theme, cx).flex_none().when(!below, |d| d.w(px(OPTIONS))));
        let list = div()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("video-export-list")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(body),
            )
            .child(bar("video-export-bar", &self.scroll));
        let ground = if theme.is_dark() { rgba(0x222222ff) } else { theme.bg_raised };
        let card = div()
            .id("video-export-card")
            .occlude()
            .w(px(wide))
            .max_h(px((h - AWAY * 2.).max(0.)))
            .relative()
            .top(px((1. - there) * 12.))
            .opacity(there)
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(ROUND))
            .bg(ground)
            .border_1()
            .border_color(theme.window_border)
            .shadow_2xl()
            .text_size(px(TEXT_UI))
            .text_color(theme.text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus);
                    cx.stop_propagation();
                }),
            )
            .child(head)
            .child(list)
            .child(self.foot(&theme, cx));
        let [left, right, below_right, below_left] = self.corners.map(px);
        div()
            .id("video-export-shade")
            .occlude()
            .size_full()
            .rounded_tl(left)
            .rounded_tr(right)
            .rounded_br(below_right)
            .rounded_bl(below_left)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.6 * there))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(SheetEvent::Close);
                }),
            )
            .child(card)
            .children(self.others.then(|| self.others_over(cx)))
    }

    /// The other kinds of files, over all the rest, under their button. It is
    /// known where that is as soon as the card was laid out.
    fn others_over(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, place) = (cx.entity(), self.kinds_at.clone());
        let list = in_room(move |_, window, cx| {
            let (theme, at) = (active_theme(window, cx), place.get());
            let list = view.update(cx, |this, cx| this.other_kinds(&theme, cx).into_any_element());
            anchored()
                .anchor(Corner::TopRight)
                .position(point(at.right(), at.bottom() + px(6.)))
                .snap_to_window_with_margin(px(8.))
                .child(list)
        });
        list.absolute().inset_0()
    }

    // ---------------------------------------------------------- the shapes

    fn left(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tiles: Vec<_> = (0..self.shapes.len()).map(|i| self.shape(i, theme, cx)).collect();
        let edge = if self.wrong { theme.danger } else { theme.border };
        let own = div()
            .pt(px(16.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(SPACE_MD))
            .child(field(&self.any, 76., theme).border_color(edge))
            .child(
                outline_button("video-export-add", Some(Icon::Plus), "Add a shape", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.add_shape(cx))),
            )
            .child(
                div()
                    .text_color(if self.wrong { theme.danger } else { theme.text_muted })
                    .child("Any ratio or size, such as 19:6 or 1080x1350"),
            );
        let off = !self.wish.format.has_picture();
        div()
            .relative()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(SPACE_LG))
                    .min_h(px(252.))
                    .children(tiles),
            )
            .child(own)
            .when(off, |d| d.opacity(0.38).child(div().absolute().inset_0().occlude()))
    }

    fn shape(&self, i: usize, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let shape = &self.shapes[i];
        let ([w, h], on) = (tile(shape.size), shape.on);
        let sized = shape.sized(self.side);
        let file = File { quality: self.wish.quality, ..File::new("", sized, self.wish.format) };
        let about = format!("{} \u{b7} {}", shape_name(sized), words::size(file.sized()));
        let id = SharedString::from(format!("video-export-shape-{i}"));
        let picture = shape
            .picture
            .clone()
            .map(|image| img(image).size_full().rounded(px(9.)).object_fit(ObjectFit::Fill));
        let ink = theme.text;
        div()
            .id(id.clone())
            .group(id.clone())
            .flex_none()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .child(
                        div()
                            .size_full()
                            .rounded(px(9.))
                            .bg(theme.bg_sidebar)
                            .when(!on, |d| d.opacity(0.45).group_hover(id, |s| s.opacity(0.8)))
                            .children(picture),
                    )
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset(px(-2.))
                                .rounded(px(11.))
                                .border_2()
                                .border_color(ink),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(px(6.))
                                .top(px(6.))
                                .size(px(18.))
                                .rounded_full()
                                .bg(ink)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(Icon::Check).size(px(11.)).text_color(theme.bg)),
                        )
                    }),
            )
            .child(div().pt(px(7.)).font_weight(FontWeight::SEMIBOLD).child(shape.name))
            .child(
                div()
                    .text_size(px(TEXT_META))
                    .line_height(px(18.))
                    .text_color(theme.text_faint)
                    .whitespace_nowrap()
                    .child(about),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.switch(i, cx)))
    }

    // --------------------------------------------------------- the options

    fn options(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let format = self.wish.format;
        let seen = format.has_picture();
        let video = self.cut.read(cx).video().clone();
        let mut all = Vec::new();

        if let Some(range) = self.range {
            let at = |frame: i64| words::length(bhippi_film::ticks::begin(frame, video.rate));
            let part = format!("{} to {}", at(range[0]), at(range[1]));
            let chosen = usize::from(self.wish.part.is_some());
            let segments = [Segment::label("Whole video"), Segment::label(part)];
            let change = cx.listener(move |this, i: &usize, _, cx| {
                this.set(|wish| wish.part = (*i == 1).then_some(range), cx);
            });
            let control = segmented("video-export-part", segments, chosen, theme, change);
            all.push(row("Part", control, false, theme));
        }

        let sides = sides(video.size[0].min(video.size[1]));
        let chosen = sides.iter().position(|s| *s == self.side).unwrap_or(0);
        let label = |s: &u32| match s {
            2160 => Segment::label("4K"),
            s => Segment::label(format!("{s}p")),
        };
        let segments: Vec<Segment> = sides.iter().map(label).collect();
        let change = cx.listener(move |this, i: &usize, _, cx| this.set_side(sides[*i], cx));
        let control = segmented("video-export-size", segments, chosen, theme, change);
        let small = format.most().is_some();
        all.push(row("Resolution", control, !seen || small, theme));

        let chosen = match self.wish.quality {
            Quality::Small => 0,
            Quality::Good | Quality::Rate(_) => 1,
            Quality::Best => 2,
            Quality::Under(_) => 3,
        };
        let segments = [
            Segment::label("Small"),
            Segment::label("Good"),
            Segment::label("Best"),
            Segment {
                hint: Some("Fit under a number of megabytes".into()),
                ..Segment::label("Limit")
            },
        ];
        let change = cx.listener(|this, i: &usize, window, cx| {
            let quality = match i {
                0 => Quality::Small,
                1 => Quality::Good,
                2 => Quality::Best,
                _ => {
                    this.limit.read(cx).focus(window);
                    this.limit.update(cx, |field, cx| field.pick_all(cx));
                    Quality::Under(this.typed_limit(cx))
                }
            };
            this.set_quality(quality, cx);
        });
        let control = segmented("video-export-quality", segments, chosen, theme, change);
        let limit = (chosen == 3).then(|| {
            let several = seen && self.sizes().len() > 1;
            div()
                .pt(px(2.))
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .text_color(theme.text_muted)
                .child("At most")
                .child(field(&self.limit, 64., theme))
                .child(if several { "MB each" } else { "MB" })
        });
        let same = !format.has_quality();
        all.push(row("Quality", control, same, theme).children(limit));
        all.push(self.kinds(theme, cx));

        let own = video.rate.parts();
        let mut rates: Vec<(u32, u32)> = vec![(24, 1), (30, 1), (60, 1)];
        if !rates.contains(&own) {
            rates.push(own);
            rates.sort_by(|a, b| (a.0 * b.1).cmp(&(b.0 * a.1)));
        }
        let now = self.wish.rate.map_or(own, |[a, b]| (a, b));
        let chosen = rates.iter().position(|r| *r == now);
        let chosen = chosen.or(rates.iter().position(|r| *r == own)).unwrap_or(1);
        let label = |(a, b): &(u32, u32)| {
            let n = f64::from(*a) / f64::from((*b).max(1));
            Segment::label(format!("{}", (n * 100.).round() / 100.))
        };
        let segments: Vec<Segment> = rates.iter().map(label).collect();
        let change = cx.listener(move |this, i: &usize, _, cx| {
            let (a, b) = rates[*i];
            this.set(|wish| wish.rate = ((a, b) != own).then_some([a, b]), cx);
        });
        let control = segmented("video-export-rate", segments, chosen, theme, change);
        all.push(row("Frame rate", control, !seen || small, theme));

        let kinds = [Subtitles::Picture, Subtitles::Beside, Subtitles::None];
        let chosen = kinds.iter().position(|k| *k == self.wish.subtitles).unwrap_or(0);
        let segments = ["In picture", "As a file", "None"].map(Segment::label);
        let change = cx.listener(move |this, i: &usize, _, cx| {
            this.set(|wish| wish.subtitles = kinds[*i], cx);
        });
        let control = segmented("video-export-words", segments, chosen, theme, change);
        let words = video.places().any(|(_, p)| {
            p.clips().any(|(track, _)| track.kind == bhippi_video::doc::Kind::Subtitles)
        });
        all.push(row("Subtitles", control, !seen || !words, theme));

        let louds = [None, Some(-14.), Some(-23.)];
        let chosen = louds.iter().position(|l| *l == self.wish.loudness).unwrap_or(0);
        let hint = |label: &'static str, hint: &'static str| Segment {
            hint: Some(hint.into()),
            ..Segment::label(label)
        };
        let segments = [
            hint("As it is", "As loud as it was mixed"),
            hint("Online", "-14 LUFS, as YouTube and most sites play it"),
            hint("TV", "-23 LUFS, as TV stations want it"),
        ];
        let change = cx.listener(move |this, i: &usize, _, cx| {
            this.set(|wish| wish.loudness = louds[*i], cx);
        });
        let control = segmented("video-export-loud", segments, chosen, theme, change);
        all.push(row("Loudness", control, !format.has_sound(), theme));
        div().flex().flex_col().gap(px(SPACE_LG)).children(all)
    }

    /// Which kind of file: the usual ones, and a list with all others.
    fn kinds(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        const USUAL: [Format; 3] = [Format::H264, Format::Hevc, Format::Gif];
        let format = self.wish.format;
        let chosen = USUAL.iter().position(|f| *f == format).unwrap_or(3);
        let hints = [
            "MP4 that plays everywhere",
            "MP4, as good at two thirds of the size, for newer devices",
            "For chats and pages, without sound",
        ];
        let usual = |(f, hint): (&Format, &str)| {
            let off = *f == Format::Hevc && self.can(*f).is_none();
            let hint = match (off, self.offers.is_some()) {
                (true, true) => "This PC cannot make it".to_string(),
                (true, false) => "Finding out what this PC can make".to_string(),
                _ => hint.to_string(),
            };
            Segment { hint: Some(hint.into()), off, ..Segment::label(f.name()) }
        };
        let mut segments: Vec<Segment> = USUAL.iter().zip(hints).map(usual).collect();
        let more = if chosen == 3 { exports::short(format) } else { "More\u{2026}" };
        segments.push(Segment::label(more));
        let change = cx.listener(|this, i: &usize, _, cx| match USUAL.get(*i) {
            Some(format) => this.set(|wish| wish.format = *format, cx),
            None => {
                this.others = !this.others && !this.shut;
                this.points = None;
                cx.notify();
            }
        });
        let control = segmented("video-export-kind", segments, chosen, theme, change);
        let place = self.kinds_at.clone();
        let place = canvas(move |b, _, _| place.set(b), |_, (), _, _| {}).absolute().inset_0();
        row("File", div().relative().child(control.w_full()).child(place), false, theme)
    }

    fn other_kinds(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let there = |f: Format| self.can(f).is_some();
        let groups: Vec<_> = OTHERS
            .iter()
            .filter(|(_, all)| all.iter().any(|(f, _)| there(*f)))
            .map(|(title, all)| {
                let all = all.iter().filter(|(f, _)| there(*f));
                let all: Vec<_> = all.map(|(f, _)| self.kind(*f, theme, cx)).collect();
                div().child(popover_title(*title, theme)).child(
                    div()
                        .px(px(SPACE_SM))
                        .pb(px(SPACE_SM))
                        .grid()
                        .grid_cols(BESIDE)
                        .gap(px(SPACE_XS))
                        .children(all),
                )
            })
            .collect();
        // What the one under the pointer is good for, or the chosen one.
        let about = |f: Format| {
            let mut all = OTHERS.iter().flat_map(|(_, all)| *all);
            all.find(|(o, _)| *o == f).map(|(_, about)| *about)
        };
        let some = self.offers.is_some() && !there(Format::Webm);
        let text = match self.points.or(Some(self.wish.format)).and_then(about) {
            _ if self.offers.is_none() => "Finding out what this PC can make",
            Some(about) => about,
            None if some => "MKV, WebM, MP3 and more need FFmpeg on this PC",
            None => "Point at one to see what it is good for",
        };
        popover("video-export-others", theme)
            .w(px(OPTIONS))
            .children(groups)
            .when(self.offers.is_some(), |d| d.child(menu_separator(theme)))
            .child(
                div()
                    .px(px(SPACE_MD))
                    .py(px(SPACE_SM))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(text),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                (this.others, this.shut) = (false, true);
                cx.notify();
            }))
    }

    /// One of the other kinds of files, by its name.
    fn kind(&self, format: Format, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = format == self.wish.format;
        let (hover, edge) = (theme.bg_hover, theme.window_border);
        div()
            .id(SharedString::from(format!("video-export-{}", format.word())))
            .h(px(KIND))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(if on { theme.text_muted } else { theme.border })
            .text_color(if on { theme.text } else { theme.text_muted })
            .when(on, |d| d.bg(theme.bg_active))
            .when(!on, |d| {
                let text = theme.text;
                d.hover(move |s| s.bg(hover).border_color(edge).text_color(text))
            })
            .cursor_pointer()
            .child(exports::short(format))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.points = Some(format);
                } else if this.points == Some(format) {
                    this.points = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.others = false;
                this.set(|wish| wish.format = format, cx);
            }))
    }

    // ------------------------------------------------------------ the foot

    fn foot(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let trouble = self.trouble(cx);
        let off = trouble.is_some();
        let said = match trouble {
            Some((text, wrong)) => div()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .text_color(if wrong { theme.warn } else { theme.text_muted })
                .children(wrong.then(|| {
                    icon(Icon::AlertTriangle).flex_none().size(px(15.)).text_color(theme.warn)
                }))
                .children(wrong.then(|| self.find(text.starts_with("1 "), theme, cx)).map(|find| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(SPACE_LG))
                        .child(text.clone())
                        .child(find)
                }))
                .children((!wrong).then_some(text)),
            None => div().text_color(theme.text_muted).child(self.about()),
        };
        let many = self.sizes().len();
        let label = match self.wish.format {
            f if many < 2 || !f.has_picture() => "Export".to_string(),
            Format::Gif => format!("Export {many} GIFs"),
            Format::Webp | Format::Apng => format!("Export {many} pictures"),
            f if f.is_folder() => format!("Export {many} folders"),
            _ => format!("Export {many} videos"),
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .py(px(14.))
            .px(px(SIDES))
            .border_t_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w_0().child(said))
            .child(
                main_button("video-export-start", label, off, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
            )
    }

    /// Goes and looks for what is missing.
    fn find(&self, one: bool, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = if one { "Find it" } else { "Find them" };
        outline_button("video-export-find", Some(Icon::Search), label, theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Find)))
    }

    /// `about 27 MB, ready in 8 s`, and what else there is to know.
    fn about(&self) -> String {
        let (weight, time) = self.guess;
        let mut said = format!("about {}", words::weight(weight));
        if let Some(time) = time {
            said += &format!(", ready in {}", exports::takes(time));
        }
        let format = self.wish.format;
        let mut notes = Vec::new();
        if format.most().is_some() {
            let file = File { quality: self.wish.quality, ..File::new("", [4_000, 4_000], format) };
            notes.push(format!("at most {} wide, without sound", file.sized()[0]));
        }
        if format.is_folder() {
            notes.push("every picture as a file, without sound".into());
        }
        if self.can(format).is_some_and(|o| !o.plays) && format == Format::Hevc {
            notes.push("Windows here cannot play HEVC, other devices can".into());
        }
        if self.in_comp {
            notes.push("the whole video, not only this comp".into());
        }
        for note in notes {
            said += &format!(" \u{b7} {note}");
        }
        said
    }
}

/// A field with one line, so wide.
fn field(input: &Entity<TextInput>, wide: f32, theme: &Theme) -> Div {
    div()
        .flex_none()
        .w(px(wide))
        .h(px(30.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(lifted(theme, 0.02))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(input.clone())
}

/// An option under its name. `off`: it means nothing for this kind of file.
fn row(label: &'static str, control: impl IntoElement, off: bool, theme: &Theme) -> Div {
    let label = div().text_size(px(12.5)).text_color(theme.text_muted).child(label);
    let over = || -> AnyElement { div().absolute().inset_0().occlude().into_any_element() };
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(label)
        .child(control)
        .when(off, |d| d.opacity(0.38).child(over()))
}
