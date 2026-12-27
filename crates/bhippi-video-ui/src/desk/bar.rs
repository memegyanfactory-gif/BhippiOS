//! The bar under the picture: where it is, playing, how loud, which shape,
//! and what is shown.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{icon_button, tooltip};
use bhippi_ui::layer;
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_ui::theme::{RADIUS_SM, SPACE_MD, SPACE_XS, TEXT_META, Theme, mix};
use bhippi_video::Rate;
use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Corner, Div, Focusable as _, FontWeight, IntoElement,
    Rgba, Window, anchored, canvas, div, fill, point, prelude::*, px, quad, rgb, size,
};

use super::shapes::shape_name;
use super::{BAR, Desk, DeskEvent};
use crate::loud;
use crate::parts::{dim, lifted, pill, slider, tip};

const PLAY: f32 = 42.;
const BUTTON: f32 = 28.;
/// Left and right of the bar.
const EDGES: [f32; 2] = [12., 14.];
/// Between the buttons on the right.
const GAP: f32 = 2.;
/// The line that says how loud, while the mouse is there.
const LOUD: f32 = 78.;
/// The two bars that show what is heard, and what is between them and their
/// button.
const LEVELS: [f32; 2] = [34., 8.];

/// What there is room for beside the play button, which stays in the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fits {
    /// What is heard, as two bars.
    levels: bool,
    /// Round and round, and the guides.
    more: bool,
    /// From cut to cut.
    jumps: bool,
    pencil: bool,
    /// How long it is.
    end: bool,
    sound: bool,
    /// One picture back, and one on.
    steps: bool,
    /// The name of the shape beside its outline.
    name: bool,
    /// How loud: in the row. Without room for that it opens over its button.
    line: bool,
}

/// How wide the things are that depend on the video.
#[derive(Debug, Clone, Copy)]
struct Wide {
    /// The time, and how long it is.
    time: [f32; 2],
    /// The name of its shape.
    name: f32,
    /// There is nothing to hide in full screen.
    full: bool,
}

impl Fits {
    /// What is needed least goes first.
    fn new(wide: f32, of: Wide) -> Self {
        let mut all = Self {
            levels: true,
            more: true,
            jumps: true,
            pencil: true,
            end: true,
            sound: true,
            steps: true,
            name: true,
            line: false,
        };
        type Drop = (Option<usize>, fn(&mut Fits));
        // On which side it makes room; none: on both.
        let drops: [Drop; 8] = [
            (Some(1), |f| f.levels = false),
            (Some(1), |f| f.more = false),
            (None, |f| f.jumps = false),
            (Some(1), |f| f.pencil = false),
            (Some(0), |f| f.end = false),
            (Some(1), |f| f.sound = false),
            (None, |f| f.steps = false),
            (Some(1), |f| f.name = false),
        ];
        for (side, drop) in drops {
            let room = all.room(wide, of);
            if side.map_or(room[0].min(room[1]), |s| room[s]) < 0. {
                drop(&mut all);
            }
        }
        all.line = all.room(wide, of)[1] >= LOUD;
        all
    }

    /// What is left on both sides.
    fn room(&self, wide: f32, of: Wide) -> [f32; 2] {
        let some = |on: bool, many: usize| if on { many } else { 0 };
        let beside = some(self.steps, 1) + some(self.jumps, 1);
        let middle = PLAY / 2. + PLAYS + beside as f32 * (BUTTON + SPACE_XS);
        let side = wide / 2. - middle - 8.;
        let left = EDGES[0] + of.time[0] + if self.end { GAP + of.time[1] } else { 0. };
        let buttons =
            1 + some(!of.full, 1) + some(self.pencil, 1) + some(self.more, 2) + some(self.sound, 1);
        let shape = SHAPE + if self.name { of.name } else { 0. };
        let levels = if self.levels { LEVELS[0] + LEVELS[1] } else { 0. };
        let right = EDGES[1] + shape + buttons as f32 * (BUTTON + GAP) + levels;
        [side - left, side - right]
    }
}

/// Left and right of the play button.
const PLAYS: f32 = 7.;
/// The button for the shape without its name.
const SHAPE: f32 = 32.;

/// `02:12:05`: minutes, seconds and pictures; hours before them when the
/// video is that long.
pub(super) fn time_text(rate: Rate, at: i64, end: i64) -> String {
    let code = rate.code(at);
    if rate.code(end).starts_with("00:") { code[3..].into() } else { code }
}

/// What somebody typed: `12f`, `4.5`, `1:30`, `0:12:05` with pictures at the
/// end, `+2` and `-12f` from where it is.
fn read_time(text: &str, rate: Rate, now: i64) -> Option<i64> {
    let text = text.trim().replace(',', ".").to_lowercase();
    let (way, rest) = match text.chars().next()? {
        '+' => (1, &text[1..]),
        '-' => (-1, &text[1..]),
        _ => (0, &text[..]),
    };
    let rest = rest.trim();
    let at = if let Some(pictures) = rest.strip_suffix('f') {
        i64::from(pictures.trim().parse::<u32>().ok()?)
    } else {
        let one = |p: &str| p.trim().parse::<f64>().ok().filter(|n| (0.0..1e6).contains(n));
        let parts: Vec<f64> = rest.split(':').map(one).collect::<Option<_>>()?;
        let code = |h: f64, m: f64, s: f64, f: f64| {
            let whole = rate.whole() as f64;
            ((h * 3600.0 + m * 60.0 + s) * whole + f).round() as i64
        };
        match parts[..] {
            [s] => rate.frames(s),
            [m, s] => rate.frames(m * 60.0 + s),
            [m, s, f] => code(0.0, m, s, f),
            [h, m, s, f] => code(h, m, s, f),
            _ => return None,
        }
    };
    Some(if way == 0 { at } else { now + way * at })
}

impl Desk {
    pub(super) fn bar(
        &mut self,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.draws() {
            return self.draw_bar(wide, theme, window, cx);
        }
        let end = self.line.read(cx).end();
        let empty = end == 0;
        let hours = !self.rate(cx).code(end).starts_with("00:");
        let name = shape_name(self.cut.read(cx).video().size).chars().count();
        let of = Wide {
            time: if hours { [112., 86.] } else { [86., 64.] },
            name: SPACE_MD + name as f32 * 6.8,
            full: self.full,
        };
        let fits = Fits::new(wide, of);
        let time = self.time(of.time[0], fits.end, theme, cx);
        let left = div().flex_1().min_w_0().flex().items_center().overflow_hidden().child(time);
        let play = self.play_button(empty, theme, cx);
        let button = |id: &'static str, glyph, text: &str, key: &str| {
            dim(icon_button(id, glyph, false, theme), empty).tooltip(tooltip(tip(text, key)))
        };
        let jump = |on: bool| {
            cx.listener(move |this, _, _, cx| {
                this.play(false, cx);
                this.line.update(cx, |line, cx| line.jump(on, cx));
            })
        };
        let step = |by: i64| cx.listener(move |this, _, _, cx| this.step(by, false, cx));
        let middle = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .when(fits.jumps, |d| {
                d.child(
                    button("video-cut-before", Icon::PreviousCut, "Previous cut", "\u{2191}")
                        .on_click(jump(false)),
                )
            })
            .when(fits.steps, |d| {
                d.child(
                    button("video-back", Icon::ChevronLeft, "One frame back", "\u{2190}")
                        .on_click(step(-1)),
                )
            })
            .child(play)
            .when(fits.steps, |d| {
                d.child(
                    button("video-on", Icon::ChevronRight, "One frame on", "\u{2192}")
                        .on_click(step(1)),
                )
            })
            .when(fits.jumps, |d| {
                d.child(
                    button("video-cut-after", Icon::NextCut, "Next cut", "\u{2193}")
                        .on_click(jump(true)),
                )
            });
        let toggle = |id: &'static str, glyph, on, text: &str, key: &str| {
            icon_button(id, glyph, on, theme).tooltip(tooltip(tip(text, key)))
        };
        let shown = self.low.is_shown();
        let away = match (shown, self.low.is_by_itself()) {
            (true, _) => "Hide the timeline",
            (false, true) => "Show the timeline. It is hidden because the window is low",
            (false, false) => "Show the timeline",
        };
        let full = if self.full { "Back to the window" } else { "Full screen" };
        let glyph = if self.full { Icon::Shrink } else { Icon::FitScreen };
        let right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(GAP))
            .when(fits.sound, |d| d.child(self.sound(fits, theme, cx)))
            .when(fits.more, |d| {
                d.child(
                    toggle("video-loop", Icon::Repeat, self.player.round, "Loop", "R")
                        .on_click(cx.listener(|this, _, _, cx| this.go_round(cx))),
                )
                .child(
                    toggle("video-guides", Icon::Guides, self.guides, "Guides and safe area", "")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.guides = !this.guides;
                            cx.notify();
                        })),
                )
            })
            .when(fits.pencil, |d| {
                d.child(
                    dim(
                        toggle("video-draw", Icon::Pencil, false, "Draw on the picture", "D"),
                        empty,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.draw(true, cx))),
                )
            })
            .child(self.shape_button(fits.name, theme, cx))
            .when(!self.full, |d| {
                d.child(
                    toggle("video-low", Icon::PanelBottom, shown, away, "H")
                        .on_click(cx.listener(|this, _, _, cx| this.switch_low(cx))),
                )
            })
            .child(
                toggle("video-full", glyph, false, full, "F")
                    .on_click(cx.listener(|this, _, window, cx| this.fill(!this.full, window, cx))),
            );
        div()
            .flex_none()
            .w_full()
            .h(px(BAR))
            .pl(px(EDGES[0]))
            .pr(px(EDGES[1]))
            .flex()
            .items_center()
            .child(left)
            .child(middle)
            .child(right)
            .into_any_element()
    }

    // ------------------------------------------------------------- the time

    /// Where it is and how long it is. A click types another place.
    fn time(
        &self,
        wide: f32,
        all: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (rate, end) = (self.rate(cx), self.line.read(cx).end());
        let at = self.player.peek.unwrap_or_else(|| self.at(cx));
        // Typed or shown: the numbers stay where they are.
        let place = div()
            .flex_none()
            .w(px(wide))
            .h(px(28.))
            .px(px(5.))
            .flex()
            .items_center()
            .rounded(px(RADIUS_SM))
            .border_1()
            .font_weight(FontWeight::SEMIBOLD);
        let hover = theme.bg_hover;
        let now = match &self.typed {
            Some((field, _)) => place
                .bg(theme.bg_raised)
                .border_color(theme.text_faint)
                .child(field.clone())
                .into_any_element(),
            None => place
                .id("video-time")
                .border_color(gpui::transparent_black())
                .cursor_text()
                .whitespace_nowrap()
                .text_size(px(17.))
                .text_color(theme.text)
                .hover(move |s| s.bg(hover))
                .child(time_text(rate, at, end))
                .tooltip(tooltip("Click to type a time"))
                .on_click(cx.listener(|this, _, window, cx| this.type_time(window, cx)))
                .into_any_element(),
        };
        div().flex().items_center().gap(px(2.)).child(now).when(all, |d| {
            d.child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(12.5))
                    .text_color(theme.text_faint)
                    .child(format!("/ {}", time_text(rate, end, end))),
            )
        })
    }

    fn type_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.play(false, cx);
        let (rate, end, at) = (self.rate(cx), self.line.read(cx).end(), self.at(cx));
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_max_lines(1, cx);
            field.set_letters(17., 22.);
            field.set_text(time_text(rate, at, end), cx);
            field.pick_all(cx);
            field
        });
        let handle = field.focus_handle(cx);
        let done = cx.subscribe(&field, |this, field, e: &TextInputEvent, cx| {
            if let TextInputEvent::Submit(text) = e {
                let at = read_time(text, this.rate(cx), this.at(cx));
                match at {
                    Some(at) => {
                        this.typed = None;
                        this.keys = true;
                        this.go_to(at, false, cx);
                        this.line.update(cx, |line, cx| line.reveal(cx));
                    }
                    // Nothing that can be read: it is typed once more.
                    None => field.update(cx, |field, cx| field.pick_all(cx)),
                }
            }
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| {
            this.typed = None;
            cx.notify();
        });
        window.focus(&handle);
        self.typed = Some((field, [done, left]));
        cx.notify();
    }

    // ------------------------------------------------------------ playing

    fn play_button(
        &self,
        empty: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let plays = self.player.plays;
        let (glyph, what) =
            if plays { (Icon::PauseFilled, "Pause") } else { (Icon::PlayFilled, "Play") };
        // White on dark, and dark on white: the one thing to press.
        let (paper, ink) = (theme.text, theme.bg);
        let hover = mix(paper, ink, 0.12);
        div()
            .id("video-play")
            .flex_none()
            .size(px(PLAY))
            .mx(px(PLAYS))
            .rounded_full()
            .bg(paper)
            .hover(move |s| s.bg(hover))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .when(self.player.trouble.is_some() || empty, |d| d.opacity(0.4))
            .child(icon(glyph).size(px(17.)).text_color(ink))
            .tooltip(tooltip(tip(what, "Space")))
            .on_click(cx.listener(|this, _, _, cx| {
                this.keys = true;
                this.play(!this.player.plays, cx);
            }))
    }

    // -------------------------------------------------------------- sound

    /// What is heard as two bars, and how loud it is.
    fn sound(
        &mut self,
        fits: Fits,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (loud, quiet) = loud::loudness();
        let glyph = match (quiet, loud) {
            (true, _) => Icon::VolumeOff,
            (_, l) if l < 0.5 => Icon::VolumeDown,
            _ => Icon::VolumeUp,
        };
        let open = self.over_loud.contains(&true) || self.loud.is_held();
        let mut line = open.then(|| {
            let view = cx.entity();
            let told = move |loud: f32, done: bool, _: &mut Window, cx: &mut gpui::App| {
                view.update(cx, |this, cx| {
                    loud::turn(loud);
                    this.say_loud();
                    if done {
                        cx.emit(DeskEvent::Loud);
                    }
                    cx.notify();
                });
            };
            slider(&self.loud, loud::shown(), theme, told).w(px(LOUD)).h(px(28.))
        });
        let over = |i: usize| {
            cx.listener(move |this, over: &bool, _, cx| {
                this.over_loud[i] = *over;
                cx.notify();
            })
        };
        // It reaches down to its button: on the way there the mouse stays on it.
        let card = line.take_if(|_| !fits.line).map(|line| {
            let card = pill(theme).px(px(SPACE_MD)).shadow_md().child(line);
            let card = div().id("video-loud-card").occlude().pb(px(6.)).child(card);
            let place = anchored().anchor(Corner::BottomRight);
            let place = place.snap_to_window_with_margin(px(8.)).child(card.on_hover(over(1)));
            layer(div().absolute().right_0().top_0().child(place))
        });
        let levels = fits.levels.then(|| levels(self.player.levels(), theme).mr(px(LEVELS[1])));
        let what = if quiet { "Sound on" } else { "Sound off" };
        div()
            .id("video-sound")
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .on_hover(over(0))
            .children(levels)
            .children(line)
            .children(card)
            .child(
                icon_button("video-loud", glyph, false, theme)
                    .tooltip(tooltip(what))
                    .on_click(cx.listener(|this, _, _, cx| this.hush(cx))),
            )
    }

    pub(super) fn hush(&mut self, cx: &mut Context<Self>) {
        loud::hush();
        self.say_loud();
        cx.emit(DeskEvent::Loud);
        cx.notify();
    }
}

/// Left and right, green up to 70 %, then amber, and red at the top.
fn levels([left, right]: [f32; 2], theme: &Theme) -> Div {
    let ground = lifted(theme, if theme.is_dark() { 0.09 } else { 0.12 });
    let inks: [(f32, Rgba); 3] = if theme.is_dark() {
        [(0.7, theme.accent_green), (0.88, rgb(0xe0b64a)), (1., rgb(0xe5605a))]
    } else {
        [(0.7, theme.accent_green), (0.88, rgb(0xb9861c)), (1., rgb(0xc8372f))]
    };
    let bars = canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            for (i, level) in [left, right].into_iter().enumerate() {
                let row = Bounds {
                    origin: b.origin + point(px(0.), px(i as f32 * 5.)),
                    size: size(b.size.width, px(3.)),
                };
                let round = px(1.5);
                window.paint_quad(quad(row, round, ground, px(0.), ground, BorderStyle::default()));
                let mut from = 0.;
                for (to, ink) in inks {
                    let part = [from, level.min(to)];
                    from = to;
                    if part[1] - part[0] < 0.01 {
                        break;
                    }
                    let place = Bounds {
                        origin: row.origin + point(row.size.width * part[0], px(0.)),
                        size: size(row.size.width * (part[1] - part[0]), px(3.)),
                    };
                    window.paint_quad(fill(place, ink));
                }
            }
        },
    );
    div().flex_none().w(px(LEVELS[0])).h(px(8.)).text_size(px(TEXT_META)).child(bars.size_full())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_lies_on_the_play_button() {
        for (time, name, full) in [([86., 64.], 34., false), ([112., 86.], 48., true)] {
            let of = Wide { time, name, full };
            let count = |f: &Fits| {
                [f.levels, f.more, f.jumps, f.pencil, f.end, f.sound, f.steps, f.name]
                    .iter()
                    .filter(|on| **on)
                    .count()
            };
            let mut before = 0;
            for wide in 330..1_600 {
                let fits = Fits::new(wide as f32, of);
                let room = fits.room(wide as f32, of);
                assert!(room[0] >= 0. && room[1] >= 0., "{wide}: {room:?} {fits:?}");
                assert!(!fits.line || room[1] >= LOUD);
                // More room never takes something away.
                assert!(count(&fits) >= before, "{wide}: {fits:?}");
                before = count(&fits);
            }
            assert_eq!(before, 8);
        }
    }

    #[test]
    fn times_as_they_are_read_and_typed() {
        let rate = Rate::USUAL;
        assert_eq!(time_text(rate, 72, 1080), "00:02:12");
        assert_eq!(time_text(rate, 1080, 1080), "00:36:00");
        assert_eq!(time_text(rate, 72, 30 * 3600), "00:00:02:12");
        let read = |text: &str| read_time(text, rate, 100);
        assert_eq!(read("00:02:12"), Some(72));
        assert_eq!(read("00:00:02:12"), Some(72));
        assert_eq!(read("12f"), Some(12));
        assert_eq!(read("4.5"), Some(135));
        assert_eq!(read(" 4,5 "), Some(135));
        assert_eq!(read("1:30"), Some(2700));
        assert_eq!(read("+2"), Some(160));
        assert_eq!(read("-12f"), Some(88));
        for bad in ["", "abc", "1:2:3:4:5", "1::2", "f", "-", "+", "nan", "inf"] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_time_can_be_typed_back() {
        for rate in [Rate::FILM, Rate::USUAL, Rate::near(29.97).expect("a rate")] {
            for at in [0, 1, 29, 1_799, 1_800, 17_982] {
                let text = time_text(rate, at, 20_000);
                assert_eq!(read_time(&text, rate, 0), Some(at), "{text}");
            }
        }
    }
}
