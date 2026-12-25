//! The marking menu (as in Maya): press, and up to eight choices lie round
//! the pointer with a list below them. Flick towards one and let go, or
//! click once and choose at leisure. The directions never change, so a
//! known choice is one quick stroke.
//!
//! The menu is its own view and follows the mouse itself once open: moving
//! over it redraws only the menu. Put it last in the pane's root.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Bounds, Context, DispatchPhase, EventEmitter, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Render, SharedString, Window,
    anchored, canvas, div, point, prelude::*, px, size,
};

use crate::icons::{Icon, icon};
use crate::theme::{FONT_UI, RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, Theme, active_theme};

/// The places round the pointer, clockwise from the top.
pub const N: usize = 0;
pub const NE: usize = 1;
pub const E: usize = 2;
pub const SE: usize = 3;
pub const S: usize = 4;
pub const SW: usize = 5;
pub const W: usize = 6;
pub const NW: usize = 7;

/// Nearer than this to the press nothing is chosen.
const DEAD: f32 = 14.;
/// A press let go sooner than this, unmoved, leaves the menu open.
const TAP: Duration = Duration::from_millis(350);
/// Centres of the eight places from the middle: x is the near edge at the
/// sides, the centre at top and bottom.
const PLACES: [(f32, f32); 8] = [
    (0., -84.),
    (46., -50.),
    (72., 0.),
    (46., 50.),
    (0., 84.),
    (-46., 50.),
    (-72., 0.),
    (-46., -50.),
];
const PILL_H: f32 = 28.;
/// The room one place may take to the side.
const ROOM: f32 = 190.;
const LIST_TOP: f32 = 112.;
const LIST_W: f32 = 216.;
const ROW_H: f32 = 25.;
const LINE_H: f32 = 9.;
const PAD: f32 = 5.;
/// The box at the right end that asks for the options first.
const OPTIONS_W: f32 = 26.;

/// One choice.
#[derive(Clone, Debug)]
pub struct Mark {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Icon,
    pub key: Option<SharedString>,
    pub enabled: bool,
    pub checked: Option<bool>,
    /// Shows the box that chooses it with its options first.
    pub options: bool,
}

impl Mark {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, icon: Icon) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon,
            key: None,
            enabled: true,
            checked: None,
            options: false,
        }
    }

    /// The key that does the same, shown at the right.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn options(mut self) -> Self {
        self.options = true;
        self
    }

    pub fn off(self) -> Self {
        self.enabled(false)
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
}

#[derive(Clone, Debug)]
pub enum MarkRow {
    Item(Mark),
    Line,
    Sub { label: SharedString, icon: Icon, rows: Vec<Mark> },
}

impl From<Mark> for MarkRow {
    fn from(m: Mark) -> Self {
        Self::Item(m)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MarkMenu {
    /// What it acts on, over the list ("" for none).
    pub title: SharedString,
    pub ring: [Option<Mark>; 8],
    pub list: Vec<MarkRow>,
}

impl MarkMenu {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    pub fn at(mut self, place: usize, mark: Mark) -> Self {
        self.ring[place] = Some(mark);
        self
    }

    pub fn row(mut self, row: impl Into<MarkRow>) -> Self {
        self.list.push(row.into());
        self
    }

    pub fn line(self) -> Self {
        self.row(MarkRow::Line)
    }

    fn mark(&self, hit: Hit) -> Option<&Mark> {
        match hit {
            Hit::Ring(n) => self.ring[n].as_ref(),
            Hit::Row(n) => match self.list.get(n)? {
                MarkRow::Item(m) => Some(m),
                _ => None,
            },
            Hit::Sub(n, k) => match self.list.get(n)? {
                MarkRow::Sub { rows, .. } => rows.get(k),
                _ => None,
            },
        }
    }
}

/// A choice was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    pub id: SharedString,
    /// Its options were asked for.
    pub options: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Hit {
    Ring(usize),
    Row(usize),
    Sub(usize, usize),
}

struct Shown {
    menu: MarkMenu,
    /// Where the button went down: flicks count from here.
    from: Point<Pixels>,
    /// The middle of the ring: `from`, moved in where it would not fit.
    middle: Point<Pixels>,
    pointer: Point<Pixels>,
    within: Bounds<Pixels>,
    since: Instant,
    /// The button is still down since the press that opened it.
    held: bool,
    moved: bool,
    hit: Option<(Hit, bool)>,
    /// The list row whose own list is out.
    sub: Option<usize>,
    /// Where the list's card is.
    list: Bounds<Pixels>,
}

/// The eight places by direction; `None` in the dead middle.
fn direction(dx: f32, dy: f32) -> Option<usize> {
    if dx * dx + dy * dy < DEAD * DEAD {
        return None;
    }
    // Clockwise from the top, in eighths.
    let turn = dx.atan2(-dy) / std::f32::consts::FRAC_PI_4;
    Some((turn.round() as i32).rem_euclid(8) as usize)
}

fn list_height(menu: &MarkMenu) -> f32 {
    if menu.list.is_empty() {
        return 0.;
    }
    let rows: f32 =
        menu.list.iter().map(|r| if matches!(r, MarkRow::Line) { LINE_H } else { ROW_H }).sum();
    rows + 2. * PAD
}

/// Where the middle goes so that all of the menu is inside, if it fits.
#[cfg(test)]
fn middle_for(menu: &MarkMenu, at: Point<Pixels>, within: Bounds<Pixels>) -> Point<Pixels> {
    place_for(menu, at, within).0
}

/// Where the middle goes and where the list's card goes, all inside
/// `within`. The list hangs under the ring when there is room; else it
/// stands beside the ring (right, then left), its top level with the
/// ring's; with room nowhere it goes under the ring and scrolls.
fn place_for(
    menu: &MarkMenu,
    at: Point<Pixels>,
    within: Bounds<Pixels>,
) -> (Point<Pixels>, Bounds<Pixels>) {
    let list = list_height(menu);
    let side =
        |has: [usize; 3]| if has.iter().any(|n| menu.ring[*n].is_some()) { ROOM } else { 0. };
    let (ring_left, ring_right) = (side([SW, W, NW]), side([NE, E, SE]));
    let keep = |v: Pixels, low: f32, high: f32, from: Pixels, size: Pixels| {
        let (a, b) = (from + px(low), from + size - px(high));
        if a > b { (a + b) / 2. } else { v.clamp(a, b) }
    };
    let (top_y, bottom_y) = (within.origin.y, within.origin.y + within.size.height);
    let (left_x, right_x) = (within.origin.x, within.origin.x + within.size.width);
    let top = 84. + PILL_H / 2. + 6.;
    let ring_below = 84. + PILL_H / 2. + 6.;
    let y_between = |below: f32| {
        let (a, b) = (top_y + px(top), bottom_y - px(below));
        // The ring matters more than the end of the list.
        if a > b { a } else { at.y.clamp(a, b) }
    };
    let under = |x: Pixels, y: Pixels, height: f32| {
        Bounds::new(point(x - px(LIST_W / 2.), y + px(LIST_TOP)), size(px(LIST_W), px(height)))
    };
    let fits_under = list == 0. || f32::from(within.size.height) >= top + LIST_TOP + list + 6.;
    if fits_under {
        let x = keep(
            at.x,
            ring_left.max(LIST_W / 2.),
            ring_right.max(LIST_W / 2.),
            left_x,
            within.size.width,
        );
        let below = if list > 0. { LIST_TOP + list + 6. } else { ring_below };
        let y = y_between(below);
        return (point(x, y), under(x, y, list));
    }
    // Beside the ring: the middle keeps its own room, the list goes on.
    let x = keep(at.x, ring_left, ring_right, left_x, within.size.width);
    let y = y_between(ring_below);
    let height = list.min(f32::from(within.size.height) - 12.);
    // A list as tall as the pane: rounding may put its lowest place a hair
    // over its highest, which `clamp` does not take.
    let highest = top_y + px(6.);
    let lowest = (bottom_y - px(height + 6.)).max(highest);
    let list_top = (y - px(84. + PILL_H / 2.)).clamp(highest, lowest);
    let gap = 8.;
    let right = x + px(ring_right.max(LIST_W / 2.) + gap);
    if right + px(LIST_W + 6.) <= right_x {
        return (point(x, y), Bounds::new(point(right, list_top), size(px(LIST_W), px(height))));
    }
    let left = x - px(ring_left.max(LIST_W / 2.) + gap + LIST_W);
    if left >= left_x + px(6.) {
        return (point(x, y), Bounds::new(point(left, list_top), size(px(LIST_W), px(height))));
    }
    // No room anywhere: under the ring, as much as fits, scrolled.
    let x = keep(at.x, LIST_W / 2., LIST_W / 2., left_x, within.size.width);
    let room = f32::from(bottom_y - y) - LIST_TOP - 6.;
    (point(x, y), under(x, y, room.max(ROW_H * 3. + 2. * PAD).min(list)))
}

#[derive(Default)]
pub struct MarkingMenu {
    shown: Option<Shown>,
    places: Rc<RefCell<HashMap<Hit, Bounds<Pixels>>>>,
}

impl EventEmitter<Marked> for MarkingMenu {}

impl MarkingMenu {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    /// Opens under the pressed button, in window coordinates, kept inside
    /// `within`. From here the menu follows the mouse by itself.
    pub fn open(
        &mut self,
        menu: MarkMenu,
        at: Point<Pixels>,
        within: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.places.borrow_mut().clear();
        let (middle, list) = place_for(&menu, at, within);
        self.shown = Some(Shown {
            middle,
            list,
            menu,
            from: at,
            pointer: at,
            within,
            since: Instant::now(),
            held: true,
            moved: false,
            hit: None,
            sub: None,
        });
        cx.notify();
    }

    /// The button that opened it is already up: the menu stays to be clicked.
    pub fn let_go(&mut self) {
        if let Some(shown) = self.shown.as_mut() {
            shown.held = false;
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.shown.take().is_some() {
            cx.notify();
        }
    }

    fn hit(&self, at: Point<Pixels>) -> Option<(Hit, bool)> {
        let shown = self.shown.as_ref()?;
        // Rows scrolled out of the list's card do not count.
        let seen = |h: &Hit| !matches!(h, Hit::Row(_)) || shown.list.contains(&at);
        let on = self
            .places
            .borrow()
            .iter()
            .find(|(h, b)| b.contains(&at) && seen(h))
            .map(|(h, b)| (*h, *b));
        let hit = match on {
            Some((hit, b)) => {
                let options = shown.menu.mark(hit).is_some_and(|m| m.options)
                    && at.x > b.origin.x + b.size.width - px(OPTIONS_W);
                Some((hit, options))
            }
            None => {
                // After a tap only actual controls count, never the gaps between them.
                let from = shown.from;
                let (dx, dy) = (f32::from(at.x - from.x), f32::from(at.y - from.y));
                let near = Bounds::new(
                    shown.list.origin - point(px(20.), px(8.)),
                    shown.list.size + size(px(40.), px(16.)),
                );
                let listed = !shown.menu.list.is_empty() && near.contains(&at);
                let beside = shown.sub.is_some();
                if listed || !shown.held || beside {
                    None
                } else {
                    direction(dx, dy).map(|n| (Hit::Ring(n), false))
                }
            }
        };
        hit.filter(|(h, _)| {
            matches!(h, Hit::Row(n) if matches!(shown.menu.list.get(*n), Some(MarkRow::Sub { .. })))
                || shown.menu.mark(*h).is_some_and(|m| m.enabled)
        })
    }

    pub fn moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let hit = self.hit(at);
        let Some(shown) = self.shown.as_mut() else { return };
        shown.pointer = at;
        let (dx, dy) = (f32::from(at.x - shown.from.x), f32::from(at.y - shown.from.y));
        shown.moved |= dx.hypot(dy) >= DEAD;
        shown.hit = hit;
        match hit {
            Some((Hit::Row(n), _)) => {
                let sub = matches!(shown.menu.list[n], MarkRow::Sub { .. }).then_some(n);
                if shown.sub != sub {
                    shown.sub = sub;
                    self.places.borrow_mut().retain(|h, _| !matches!(h, Hit::Sub(..)));
                }
            }
            Some((Hit::Ring(_), _)) => shown.sub = None,
            _ => {}
        }
        cx.notify();
    }

    /// The button went up: chooses, or leaves the menu open after a tap.
    pub fn released(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.moved(at, cx);
        let Some(shown) = self.shown.as_mut() else { return };
        let tap = shown.held && !shown.moved && shown.since.elapsed() < TAP;
        shown.held = false;
        let hit = shown.hit;
        if tap {
            return;
        }
        if let Some((Hit::Row(n), _)) = hit
            && matches!(shown.menu.list[n], MarkRow::Sub { .. })
        {
            return;
        }
        let chosen = hit.and_then(|(h, options)| {
            shown.menu.mark(h).map(|m| Marked { id: m.id.clone(), options })
        });
        self.shown = None;
        cx.notify();
        if let Some(chosen) = chosen {
            cx.emit(chosen);
        }
    }

    fn pill(&self, hit: Hit, mark: &Mark, theme: &Theme, row: bool) -> gpui::Div {
        let lit = self.shown.as_ref().and_then(|s| s.hit).filter(|h| h.0 == hit);
        let options = lit.is_some_and(|h| h.1);
        let lit = lit.is_some();
        let places = self.places.clone();
        let ink = if !mark.enabled {
            theme.text_faint
        } else if lit {
            theme.bg
        } else {
            theme.text
        };
        let tint = if !mark.enabled {
            theme.text_faint
        } else if lit {
            theme.bg
        } else {
            theme.accent_green
        };
        div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(9.))
            .pr(px(if mark.options { 4. } else { 10. }))
            .text_color(ink)
            .when(row, |d| d.w_full().h(px(ROW_H)).rounded(px(RADIUS_SM)))
            .when(!row, |d| {
                d.h(px(PILL_H)).rounded(px(RADIUS)).bg(theme.popover).border_1().shadow_md()
            })
            .when(!row, |d| d.border_color(if lit { theme.accent_green } else { theme.border }))
            .when(lit, |d| d.bg(theme.accent_green))
            .child(
                canvas(
                    move |b, _, _| {
                        places.borrow_mut().insert(hit, b);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
                .top_0()
                .left_0(),
            )
            .child(match mark.checked {
                Some(true) => icon(Icon::Check).size(px(15.)).text_color(tint),
                _ => icon(mark.icon).size(px(15.)).text_color(tint),
            })
            .child(div().when(row, |d| d.flex_1()).whitespace_nowrap().child(mark.label.clone()))
            .children(mark.key.clone().map(|k| {
                div().text_size(px(TEXT_META)).whitespace_nowrap().child(k).text_color(if lit {
                    theme.bg
                } else {
                    theme.text_faint
                })
            }))
            .when(mark.options, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(OPTIONS_W - 8.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(options, |d| d.bg(gpui::Hsla::from(theme.bg).opacity(0.25)))
                        .child(icon(Icon::Square).size(px(10.)).text_color(if lit {
                            theme.bg
                        } else {
                            theme.text_faint
                        })),
                )
            })
    }

    fn card(theme: &Theme) -> gpui::Div {
        div()
            .absolute()
            .w(px(LIST_W))
            .p(px(PAD))
            .flex()
            .flex_col()
            .rounded(px(RADIUS))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
    }
}

impl Render for MarkingMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = &self.shown else { return div().into_any_element() };
        let theme = active_theme(window, cx);
        let (x, y) = (f32::from(shown.middle.x), f32::from(shown.middle.y));
        let mut all =
            div().size_full().font_family(FONT_UI).text_size(px(TEXT_UI)).line_height(px(18.));

        // The stroke from the middle to the pointer, and the mouse itself.
        let (from, to) = (shown.middle, shown.pointer);
        let ink = theme.accent_green;
        let me = cx.entity();
        all = all.child(
            canvas(
                |_, _, _| {},
                move |_, _, window, cx| {
                    if from != to {
                        let mut path = PathBuilder::stroke(px(1.5));
                        path.move_to(from);
                        path.line_to(to);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, ink);
                        }
                    }
                    let _ = cx;
                    let menu = me.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            menu.update(cx, |m, cx| m.moved(e.position, cx));
                            cx.stop_propagation();
                        }
                    });
                    let menu = me.clone();
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            menu.update(cx, |m, cx| m.released(e.position, cx));
                            cx.stop_propagation();
                        }
                    });
                    let menu = me.clone();
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            // Its release chooses, or closes when outside.
                            menu.update(cx, |m, cx| {
                                if e.button == MouseButton::Middle {
                                    m.close(cx);
                                } else {
                                    m.moved(e.position, cx);
                                    if let Some(s) = m.shown.as_mut() {
                                        s.moved = true;
                                        s.held = false;
                                    }
                                }
                            });
                            cx.stop_propagation();
                        }
                    });
                    let menu = me.clone();
                    window.on_key_event(move |e: &KeyDownEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.keystroke.key == "escape" {
                            menu.update(cx, |m, cx| m.close(cx));
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .size_full()
            .top_0()
            .left_0(),
        );
        all = all.child(
            div()
                .absolute()
                .left(px(x - 4.))
                .top(px(y - 4.))
                .size(px(8.))
                .rounded_full()
                .bg(theme.popover)
                .border_2()
                .border_color(ink),
        );

        for (n, (dx, dy)) in PLACES.iter().enumerate() {
            let Some(mark) = &shown.menu.ring[n] else { continue };
            let pill = self.pill(Hit::Ring(n), mark, &theme, false);
            let mut slot = div()
                .absolute()
                .top(px(y + dy - PILL_H / 2.))
                .w(px(320.))
                .h(px(PILL_H))
                .flex()
                .child(pill);
            slot = match n {
                N | S => slot.left(px(x - 160.)).justify_center(),
                NE | E | SE => slot.left(px(x + dx)),
                _ => slot.left(px(x + dx - 320.)).justify_end(),
            };
            all = all.child(slot);
        }

        if !shown.menu.list.is_empty() {
            let (list_x, list_y) = (f32::from(shown.list.origin.x), f32::from(shown.list.origin.y));
            let list_h = f32::from(shown.list.size.height);
            let scrolls = list_h + 0.5 < list_height(&shown.menu);
            let mut card = Self::card(&theme).left(px(list_x)).top(px(list_y));
            let mut sub_top = 0.;
            let mut at = list_y + PAD;
            for (n, row) in shown.menu.list.iter().enumerate() {
                if shown.sub == Some(n) {
                    sub_top = at;
                }
                at += if matches!(row, MarkRow::Line) { LINE_H } else { ROW_H };
                card = card.child(match row {
                    MarkRow::Line => div()
                        .h(px(LINE_H))
                        .flex_none()
                        .flex()
                        .items_center()
                        .child(div().w_full().h(px(1.)).bg(theme.border))
                        .into_any_element(),
                    MarkRow::Item(m) => self.pill(Hit::Row(n), m, &theme, true).into_any_element(),
                    MarkRow::Sub { label, icon: glyph, .. } => {
                        let m = Mark::new("", label.clone(), *glyph);
                        let lit = matches!(shown.hit, Some((Hit::Row(k), _)) if k == n);
                        self.pill(Hit::Row(n), &m, &theme, true)
                            .when(shown.sub == Some(n) && !lit, |d| d.bg(theme.bg_active))
                            .child(icon(Icon::ChevronRight).size(px(13.)).text_color(if lit {
                                theme.bg
                            } else {
                                theme.text_muted
                            }))
                            .into_any_element()
                    }
                });
            }
            all = all.child(if scrolls {
                // Rows past the bottom scroll into view.
                div()
                    .id("marking-list")
                    .absolute()
                    .left(px(list_x))
                    .top(px(list_y))
                    .h(px(list_h))
                    .w(px(LIST_W))
                    .overflow_y_scroll()
                    .child(card.left_0().top_0().relative())
                    .into_any_element()
            } else {
                card.into_any_element()
            });
            if let Some(n) = shown.sub
                && let Some(MarkRow::Sub { rows, .. }) = shown.menu.list.get(n)
            {
                let height = rows.len() as f32 * ROW_H + 2. * PAD;
                let end = f32::from(shown.within.origin.y + shown.within.size.height) - 6.;
                let right = list_x + 2. * LIST_W
                    < f32::from(shown.within.origin.x + shown.within.size.width);
                let left = if right { list_x + LIST_W - 2. } else { list_x - LIST_W + 2. };
                // Never out of the view: over the list's edge if need be.
                let (lo, hi) = (
                    f32::from(shown.within.origin.x) + 6.,
                    f32::from(shown.within.origin.x + shown.within.size.width) - LIST_W - 6.,
                );
                let left = if lo <= hi { left.clamp(lo, hi) } else { lo };
                let mut card =
                    Self::card(&theme).left(px(left)).top(px((sub_top - PAD).min(end - height)));
                for (k, m) in rows.iter().enumerate() {
                    card = card.child(self.pill(Hit::Sub(n, k), m, &theme, true));
                }
                all = all.child(card);
            }
        }
        let size = window.viewport_size();
        crate::layer(
            anchored()
                .position(point(px(0.), px(0.)))
                .child(div().w(size.width).h(size.height).occlude().child(all)),
        )
        .with_priority(3)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_name_the_eight_places() {
        assert_eq!(direction(3., 3.), None);
        for (n, (x, y)) in
            [(0., -1.), (1., -1.), (1., 0.), (1., 1.), (0., 1.), (-1., 1.), (-1., 0.), (-1., -1.)]
                .into_iter()
                .enumerate()
        {
            assert_eq!(direction(x * 40., y * 40.), Some(n));
        }
        // A little off is still the same stroke.
        assert_eq!(direction(40., -12.), Some(E));
    }

    /// A list as tall as the pane leaves one place for it, which rounding
    /// must not turn into none.
    #[test]
    fn a_list_as_tall_as_the_pane_has_a_place_at_any_size() {
        let mut menu = MarkMenu::new("");
        for n in 0..30 {
            menu = menu.row(Mark::new(format!("m{n}"), "Move", Icon::Cube));
        }
        for n in 0..4000 {
            let (top, tall) = (n as f32 * 0.3714 + 0.1, 150. + n as f32 * 0.0917);
            let within = Bounds::new(point(px(17.3), px(top)), size(px(700.), px(tall)));
            let (_, list) = place_for(&menu, within.center(), within);
            assert!(list.origin.y >= within.origin.y, "{top} {tall}");
        }
    }

    #[test]
    fn empty_space_only_chooses_during_a_stroke() {
        let at = point(px(300.), px(300.));
        let east = point(px(340.), px(300.));
        let mut menu = MarkingMenu {
            shown: Some(Shown {
                menu: MarkMenu::new("").at(E, Mark::new("rotate", "Rotate", Icon::Cube)),
                from: at,
                middle: at,
                pointer: at,
                within: Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.))),
                since: Instant::now(),
                held: true,
                moved: false,
                hit: None,
                sub: None,
                list: Bounds::default(),
            }),
            ..Default::default()
        };
        assert_eq!(menu.hit(east), Some((Hit::Ring(E), false)));
        menu.let_go();
        assert_eq!(menu.hit(east), None);
        menu.places.borrow_mut().insert(Hit::Ring(E), Bounds::new(east, size(px(70.), px(25.))));
        assert_eq!(menu.hit(point(px(350.), px(310.))), Some((Hit::Ring(E), false)));
    }

    #[test]
    fn the_menu_stays_inside() {
        let mark = || Mark::new("a", "A", Icon::Cube);
        let menu = MarkMenu::new("").at(E, mark()).at(W, mark()).row(mark());
        let pane = Bounds::new(point(px(100.), px(50.)), size(px(900.), px(600.)));
        let at = middle_for(&menu, point(px(990.), px(640.)), pane);
        assert_eq!(f32::from(at.x), 1000. - ROOM);
        assert!(f32::from(at.y) + LIST_TOP + list_height(&menu) < 650.);
        let free = point(px(500.), px(300.));
        assert_eq!(middle_for(&menu, free, pane), free);
        // Too small for all of it: the ring still shows.
        let tiny = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(150.)));
        let at = middle_for(&menu, point(px(0.), px(0.)), tiny);
        assert!(f32::from(at.y) >= 84.);
    }

    /// Found 2026-12-18: in a 1500×900 window the Edges menu's last rows
    /// ran under the editor's bottom bar. A list too long to hang under
    /// the ring stands beside it, inside; with no room there it scrolls.
    #[test]
    fn a_long_list_stands_beside_the_ring_or_scrolls() {
        let mark = || Mark::new("a", "A", Icon::Cube);
        let mut menu = MarkMenu::new("").at(E, mark()).at(W, mark()).at(S, mark());
        for _ in 0..14 {
            menu = menu.row(mark());
        }
        let list = list_height(&menu);
        let pane = Bounds::new(point(px(300.), px(80.)), size(px(1000.), px(560.)));
        let inside = |b: Bounds<Pixels>| {
            b.origin.x >= pane.origin.x
                && b.origin.y >= pane.origin.y
                && b.origin.x + b.size.width <= pane.origin.x + pane.size.width
                && b.origin.y + b.size.height <= pane.origin.y + pane.size.height
        };
        for at in [point(px(700.), px(500.)), point(px(1250.), px(600.)), point(px(320.), px(100.))]
        {
            let (middle, card) = place_for(&menu, at, pane);
            assert!(inside(card), "{at:?}: {card:?}");
            assert_eq!(f32::from(card.size.height), list, "all of it shows");
            // Clear of the ring's sides.
            let off = f32::from((card.origin.x + card.size.width / 2. - middle.x).abs());
            assert!(off >= ROOM, "{at:?}: {off}");
        }
        // Too narrow for a side: under the ring, cut to fit, scrolling.
        let narrow = Bounds::new(point(px(0.), px(0.)), size(px(500.), px(500.)));
        let (middle, card) = place_for(&menu, point(px(250.), px(250.)), narrow);
        assert!(f32::from(card.size.height) < list);
        assert!(card.origin.y + card.size.height <= px(500.));
        assert_eq!(card.origin.y, middle.y + px(LIST_TOP));
    }
}
