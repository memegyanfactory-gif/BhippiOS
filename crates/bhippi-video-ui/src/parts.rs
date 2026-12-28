//! Controls the video pane has in several places: groups of buttons, a
//! slider, a knob for numbers.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::scrollbar::{self, Axis};
use bhippi_ui::theme::{RADIUS, SPACE_2XS, TEXT_UI, Theme, active_theme, mix};
use bhippi_ui::{Layer, layer};
use gpui::{
    AnyElement, App, BorderStyle, Bounds, Canvas, Corner, CursorStyle, DispatchPhase, Div,
    FontWeight, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Rgba, ScrollHandle, SharedString, Stateful, Window, anchored, canvas, div, point,
    prelude::*, px, quad, size,
};

use crate::words;
use bhippi_ui::room::in_room;

/// A button in a group, in points.
const TOOL: [f32; 2] = [27., 26.];
/// The second press of a double click comes in this time.
const DOUBLE: Duration = Duration::from_millis(500);

/// For `capture_any_mouse_down` of something that came at `since`: the second
/// press of the double click that brought it here was meant for what stood
/// there before.
pub(crate) fn not_the_second(
    since: Instant,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |e, _, cx| {
        if e.click_count > 1 && since.elapsed() < DOUBLE {
            cx.stop_propagation();
        }
    }
}

/// Buttons that belong together, on one raised ground.
pub(crate) fn pill(theme: &Theme) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(SPACE_2XS))
        .p(px(SPACE_2XS))
        .rounded(px(RADIUS + 2.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
}

/// A step away from the ground, darker in light mode.
pub(crate) fn lifted(theme: &Theme, by: f32) -> Rgba {
    mix(theme.bg_raised, theme.text, by)
}

/// One button of a group. `on`: it is pressed.
pub(crate) fn tool(
    id: impl Into<SharedString>,
    glyph: Icon,
    on: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let (hover, held) = (lifted(theme, 0.06), lifted(theme, 0.12));
    let (ink, lit) = (theme.text_muted, theme.text);
    let id = id.into();
    div()
        .id(id.clone())
        .group(id.clone())
        .flex_none()
        .w(px(TOOL[0]))
        .h(px(TOOL[1]))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS - 1.))
        .cursor_pointer()
        .when(on, |d| d.bg(held))
        .when(!on, |d| d.hover(move |s| s.bg(hover)))
        .child(
            icon(glyph)
                .size(px(15.))
                .text_color(if on { lit } else { ink })
                .group_hover(id, move |s| s.text_color(lit)),
        )
}

/// A button that cannot do anything now.
pub(crate) fn dim(button: Stateful<Div>, off: bool) -> Stateful<Div> {
    button.when(off, |d| d.opacity(0.38).cursor_default())
}

/// Between two buttons of a group.
pub(crate) fn between(theme: &Theme) -> Div {
    div().flex_none().w(px(1.)).h(px(14.)).mx(px(4.)).bg(lifted(theme, 0.12))
}

/// What a slider remembers from one picture to the next: where it is, and
/// whether the mouse holds it.
#[derive(Clone, Default)]
pub(crate) struct Slide(Rc<Cell<(Bounds<Pixels>, bool)>>);

impl Slide {
    pub fn is_held(&self) -> bool {
        self.0.get().1
    }
}

/// What a slider tells: the value from 0 to 1, and whether the hand let go.
type Told = Rc<dyn Fn(f32, bool, &mut Window, &mut App)>;

/// A line with a knob. It is as wide as it is made.
pub(crate) fn slider(
    slide: &Slide,
    value: f32,
    theme: &Theme,
    told: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> Canvas<(Bounds<Pixels>, gpui::Hitbox)> {
    const KNOB: f32 = 12.;
    let (slide, told): (Slide, Told) = (slide.clone(), Rc::new(told));
    let (line, done, knob) = (lifted(theme, 0.16), theme.text_muted, theme.text);
    let value = value.clamp(0., 1.);
    let seen = slide.clone();
    canvas(
        move |b, window, _| {
            let from = b.origin + point(px(KNOB / 2.), px(0.));
            let inner = Bounds { origin: from, size: size(b.size.width - px(KNOB), b.size.height) };
            seen.0.set((inner, seen.0.get().1));
            (inner, window.insert_hitbox(b, HitboxBehavior::Normal))
        },
        move |_, (b, hitbox), window, _| {
            let middle = b.top() + b.size.height / 2.;
            let row = |wide: Pixels, colour: Rgba| {
                let place =
                    Bounds { origin: point(b.left(), middle - px(1.5)), size: size(wide, px(3.)) };
                quad(place, px(1.5), colour, px(0.), colour, BorderStyle::default())
            };
            window.paint_quad(row(b.size.width, line));
            window.paint_quad(row(b.size.width * value, done));
            let half = px(KNOB / 2.);
            let at = point(b.left() + b.size.width * value - half, middle - half);
            let place = Bounds { origin: at, size: size(px(KNOB), px(KNOB)) };
            window.paint_quad(quad(place, half, knob, px(0.), knob, BorderStyle::default()));
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);

            let part = move |x: Pixels| {
                (f32::from(x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 1.)
            };
            let (own, tell) = (slide.clone(), told.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && e.button == MouseButton::Left && hitbox.is_hovered(window) {
                    own.0.set((b, true));
                    tell(part(e.position.x), false, window, cx);
                    cx.stop_propagation();
                }
            });
            if !slide.is_held() {
                return;
            }
            let tell = told.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && e.dragging() {
                    tell(part(e.position.x), false, window, cx);
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && slide.is_held() {
                    slide.0.set((b, false));
                    told(part(e.position.x), true, window, cx);
                }
            });
        },
    )
}

/// What a button does, with the keys that do the same: `Split here (S)`.
pub(crate) fn tip(text: &str, key: &str) -> SharedString {
    if key.is_empty() {
        return SharedString::from(text.to_string());
    }
    format!("{text} ({})", words::keys(key)).into()
}

/// Where something opens, seen from its button: over or under it. Their right
/// sides are in one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Over,
    Under,
}

/// Opens a card beside a button. Both lie in one box that is `relative`.
/// The card stays inside the window.
pub(crate) fn beside(side: Side, card: impl IntoElement) -> Layer {
    const GAP: f32 = 6.;
    let spot = div().absolute().right_0();
    let (spot, corner) = match side {
        Side::Over => (spot.top(px(-GAP)), Corner::BottomRight),
        Side::Under => (spot.bottom(px(-GAP)), Corner::TopRight),
    };
    layer(spot.child(anchored().anchor(corner).snap_to_window_with_margin(px(8.)).child(card)))
}

/// The bar beside a list, laid over all of it. Only after the list was laid
/// out it is known how far down it goes, so it has to come after the list.
pub(crate) fn bar(id: &'static str, scroll: &ScrollHandle) -> Canvas<AnyElement> {
    let scroll = scroll.clone();
    in_room(move |_, window, cx| {
        let theme = active_theme(window, cx);
        let bar = scrollbar::for_handle(id, Axis::Vertical, &scroll, &theme, window, cx);
        div().relative().size_full().children(bar)
    })
    .absolute()
    .inset_0()
}

/// The one button that does what a card is there for.
pub(crate) fn main_button(
    id: &'static str,
    label: impl Into<SharedString>,
    off: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = mix(theme.text, theme.bg, 0.14);
    dim(div().id(id).cursor_pointer(), off)
        .flex_none()
        .h(px(30.))
        .px(px(13.))
        .flex()
        .items_center()
        .rounded(px(RADIUS))
        .bg(theme.text)
        .when(!off, |d| d.hover(move |s| s.bg(hover)))
        .text_size(px(TEXT_UI))
        .text_color(theme.bg)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label.into())
}

/// While something is pulled the whole window listens: where the mouse is,
/// and when it lets go.
pub(crate) fn pulling(
    moved: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    done: impl Fn(&mut Window, &mut App) + 'static,
) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && e.dragging() {
                    moved(e.position, window, cx);
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    done(window, cx);
                }
            });
        },
    )
    .absolute()
}
