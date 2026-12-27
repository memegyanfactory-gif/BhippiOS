//! How wide and high the video is: the usual shapes, and any other one.

use bhippi_ui::kit::{outline_button, popover, tooltip};
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_ui::theme::{RADIUS, SPACE_MD, SPACE_XS, TEXT_META, Theme};
use gpui::{AnyElement, Context, IntoElement, Rgba, SharedString, Window, div, prelude::*, px};

use super::{Desk, Open};
use crate::parts::{Side, beside, lifted, tip};

/// The usual ones: how they are called, how large they are, and for what.
const SHAPES: [(&str, [u32; 2], &str); 8] = [
    ("16:9", [1920, 1080], "Wide"),
    ("9:16", [1080, 1920], "Phone"),
    ("1:1", [1080, 1080], "Square"),
    ("4:5", [1080, 1350], "Feed"),
    ("4:3", [1440, 1080], "Classic"),
    ("21:9", [2560, 1080], "Cinema"),
    ("2.39:1", [2580, 1080], "Scope"),
    ("3:4", [1080, 1440], "Portrait"),
];

/// `16:9`, `19:6`, `1.85:1`.
pub(super) fn shape_name([w, h]: [u32; 2]) -> String {
    let ratio = f64::from(w) / f64::from(h.max(1));
    let near =
        SHAPES.iter().find(|(_, [a, b], _)| (f64::from(*a) / f64::from(*b) - ratio).abs() < 0.004);
    if let Some((name, ..)) = near {
        return (*name).into();
    }
    let (mut a, mut b) = (w, h);
    while b > 0 {
        (a, b) = (b, a % b);
    }
    let (w, h) = (w / a.max(1), h / a.max(1));
    if w <= 64 && h <= 64 { format!("{w}:{h}") } else { format!("{ratio:.2}:1") }
}

/// What somebody typed: `19:6`, `1.85`, `1080x1920`. The shorter side of a
/// shape alone is 1080.
pub(super) fn read_shape(text: &str) -> Option<[u32; 2]> {
    let text: String = text.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let text = text.replace(',', ".");
    let even = |n: f64| ((n / 2.0).round() * 2.0) as u32;
    let two = |by: &[char]| {
        let (a, b) = text.split_once(by)?;
        Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))
    };
    if let Some((w, h)) = two(&['x', '\u{d7}', '*']) {
        let fine = |n: f64| (16.0..=8192.0).contains(&n);
        return (fine(w) && fine(h)).then(|| [even(w), even(h)]);
    }
    let ratio = match two(&[':', '/']) {
        Some((a, b)) => a / b,
        None => text.parse::<f64>().ok()?,
    };
    if !(ratio > 0.1 && ratio < 10.0) {
        return None;
    }
    Some(if ratio >= 1.0 { [even(1080.0 * ratio), 1080] } else { [1080, even(1080.0 / ratio)] })
}

/// A small outline of a shape, at most so large.
pub(super) fn outline([w, h]: [u32; 2], most: f32, ink: Rgba) -> gpui::Div {
    let shape = w as f32 / h.max(1) as f32;
    let [w, h] = if shape > 1. {
        [most, (most / shape).max(most * 0.26)]
    } else {
        [(most * shape).max(most * 0.3), most]
    };
    div().flex_none().w(px(w)).h(px(h)).rounded(px(2.5)).border(px(1.6)).border_color(ink)
}

impl Desk {
    pub(super) fn set_shape(&mut self, [w, h]: [u32; 2], cx: &mut Context<Self>) {
        self.close(cx);
        if self.cut.read(cx).video().size != [w, h] {
            self.line.update(cx, |line, cx| {
                line.run(&format!("frame_to shape={w}x{h}"), None, cx);
            });
        }
    }

    fn use_typed_shape(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.any_shape else { return };
        match read_shape(field.read(cx).text()) {
            Some(size) => self.set_shape(size, cx),
            None => {
                self.wrong_shape = true;
                cx.notify();
            }
        }
    }

    fn open_shapes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle(Open::Shapes, cx);
        (self.any_shape, self.wrong_shape) = (None, false);
        if self.open != Some(Open::Shapes) {
            return;
        }
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_placeholder("19:6", cx);
            field.set_max_lines(1, cx);
            field.set_compact(true);
            field
        });
        cx.subscribe(&field, |this, _, e: &TextInputEvent, cx| match e {
            TextInputEvent::Submit(_) => this.use_typed_shape(cx),
            _ => {
                this.wrong_shape = false;
                cx.notify();
            }
        })
        .detach();
        field.read(cx).focus(window);
        self.any_shape = Some(field);
    }

    /// The button that says which shape it has, and the menu.
    pub(super) fn shape_button(
        &self,
        named: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let size = self.cut.read(cx).video().size;
        let open = self.open == Some(Open::Shapes);
        let hover = theme.bg_hover;
        let button = div()
            .id("video-shape")
            .h(px(28.))
            .px(px(SPACE_MD))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(RADIUS))
            .cursor_pointer()
            .when(open, |d| d.bg(theme.bg_active))
            .hover(move |s| s.bg(hover))
            .text_size(px(13.))
            .whitespace_nowrap()
            .text_color(theme.text_muted)
            .child(outline(size, 14., theme.text_muted))
            .when(named, |d| d.child(shape_name(size)))
            .tooltip(tooltip(tip("Shape of the video", "")))
            .on_click(cx.listener(|this, _, window, cx| this.open_shapes(window, cx)));
        let card = open.then(|| beside(Side::Over, self.shape_menu(size, theme, cx)));
        div().relative().flex_none().child(button).children(card)
    }

    fn shape_menu(&self, now: [u32; 2], theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let name = shape_name(now);
        let (hover, held) = (lifted(theme, 0.06), lifted(theme, 0.12));
        let tile = |(shape, size, what): &(&'static str, [u32; 2], &'static str),
                    cx: &mut Context<Self>| {
            let (on, size) = (*shape == name, *size);
            let ink = if on { theme.text } else { theme.text_muted };
            div()
                .id(SharedString::from(format!("video-shape-{shape}")))
                .flex_1()
                .h(px(58.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(9.))
                .cursor_pointer()
                .when(on, |d| d.bg(held))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .text_size(px(11.5))
                .text_color(ink)
                .child(
                    div()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(outline(size, 20., ink)),
                )
                .child(*shape)
                .tooltip(tooltip(format!("{what}, {} \u{d7} {}", size[0], size[1])))
                .on_click(cx.listener(move |this, _, _, cx| this.set_shape(size, cx)))
        };
        let row = |shapes: &[(&'static str, [u32; 2], &'static str)], cx: &mut Context<Self>| {
            let tiles: Vec<_> = shapes.iter().map(|s| tile(s, cx)).collect();
            div().flex().gap(px(SPACE_XS)).children(tiles)
        };
        let edge = if self.wrong_shape { theme.danger } else { theme.border };
        let field = self.any_shape.clone().map(|f| {
            div()
                .w(px(76.))
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(edge)
                .bg(theme.bg_raised)
                .child(f)
        });
        let own = div()
            .pt(px(SPACE_XS))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .children(field)
            .child(
                div()
                    .flex_1()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("any shape or size"),
            )
            .child(
                outline_button("video-shape-use", None, "Use", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.use_typed_shape(cx))),
            );
        popover("video-shapes", theme)
            .w(px(258.))
            .p(px(SPACE_MD))
            .gap(px(SPACE_XS))
            .child(row(&SHAPES[..4], cx))
            .child(row(&SHAPES[4..], cx))
            .child(own)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.press_beside(cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_have_names() {
        let name = |w, h| shape_name([w, h]);
        assert_eq!(name(1920, 1080), "16:9");
        assert_eq!(name(3840, 2160), "16:9");
        assert_eq!(name(1080, 1920), "9:16");
        assert_eq!(name(2580, 1080), "2.39:1");
        assert_eq!(name(3420, 1080), "19:6");
        assert_eq!(name(1998, 1080), "37:20");
        assert_eq!(name(1371, 767), "1.79:1");
    }

    #[test]
    fn any_shape_can_be_typed() {
        assert_eq!(read_shape("19:6"), Some([3420, 1080]));
        assert_eq!(read_shape(" 9 / 16 "), Some([1080, 1920]));
        assert_eq!(read_shape("1.85"), Some([1998, 1080]));
        assert_eq!(read_shape("1,85"), Some([1998, 1080]));
        assert_eq!(read_shape("1081x1920"), Some([1082, 1920]));
        assert_eq!(read_shape("800 \u{d7} 600"), Some([800, 600]));
        for bad in ["", "x", "4:0", "0:4", "12:1", "9x9", "9000x100", "a:b", "-1:2", "nan"] {
            assert_eq!(read_shape(bad), None, "{bad}");
        }
    }
}
