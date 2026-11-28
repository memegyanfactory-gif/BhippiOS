//! Thin overlay scrollbars for GPUI scroll containers, which draw none of
//! their own: a faint thumb at the right (or bottom) edge of the parent,
//! shown only when there is something to scroll. The thumb can be dragged,
//! and a press on the track jumps there.
//!
//! The bar is positioned absolutely, so its parent must be `relative()` and
//! must not be the scrolling element itself (the bar would scroll away).

use std::rc::Rc;

use gpui::{
    App, Bounds, ElementId, Hsla, MouseButton, MouseDownEvent, Pixels, ScrollHandle, SharedString,
    Window, div, point, prelude::*, px,
};

use crate::theme::Theme;

/// Which way a bar scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// Where a scrolled view is: how far it is scrolled (0 at the start), how
/// far it can scroll, and how much of it is in view (all in pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollModel {
    pub offset: f32,
    pub max: f32,
    pub viewport: f32,
}

/// Thickness of the hit area; the drawn thumb is thinner.
pub const BAR: f32 = 10.;
const THUMB: f32 = 6.;
const MIN_THUMB: f32 = 24.;

/// Thumb start and length along a track of `track` pixels, or `None` when
/// everything is in view.
pub fn thumb(model: ScrollModel, track: f32) -> Option<(f32, f32)> {
    if model.max <= 0.5 || model.viewport <= 0. || track <= MIN_THUMB {
        return None;
    }
    let total = model.max + model.viewport;
    let len = (track * model.viewport / total).clamp(MIN_THUMB.min(track), track);
    let at = (model.offset / model.max).clamp(0., 1.);
    Some(((track - len) * at, len))
}

/// The offset a thumb dragged so its start sits at `start` along the track
/// stands for.
pub fn offset_at(model: ScrollModel, track: f32, len: f32, start: f32) -> f32 {
    let room = (track - len).max(1.);
    (start / room).clamp(0., 1.) * model.max
}

#[derive(Default)]
struct BarState {
    /// Where on the thumb the drag grabbed it, while dragging.
    grab: Option<f32>,
    /// The track's last painted bounds, in window coordinates.
    bounds: Option<Bounds<Pixels>>,
}

type OnScroll = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// A bar for any scrolled view: `on_scroll` gets the new offset (0..=max).
pub fn scrollbar(
    id: impl Into<ElementId>,
    axis: Axis,
    model: ScrollModel,
    on_scroll: impl Fn(f32, &mut Window, &mut App) + 'static,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui::AnyElement> {
    let id: ElementId = id.into();
    let state = window.use_keyed_state(id.clone(), cx, |_, _| BarState::default());
    let (bounds, grab) = {
        let s = state.read(cx);
        (s.bounds, s.grab)
    };
    // Until the track has been painted once, size the thumb from the view.
    let track = bounds.map_or(model.viewport, |b| match axis {
        Axis::Vertical => f32::from(b.size.height),
        Axis::Horizontal => f32::from(b.size.width),
    });
    let (start, len) = thumb(model, track)?;
    let on_scroll: OnScroll = Rc::new(on_scroll);
    let color: Hsla = theme.text_faint.into();
    let dragging = grab.is_some();
    let along = move |b: Bounds<Pixels>, p: gpui::Point<Pixels>| match axis {
        Axis::Vertical => f32::from(p.y - b.top()),
        Axis::Horizontal => f32::from(p.x - b.left()),
    };

    let thumb_el = div()
        .absolute()
        .rounded_full()
        .bg(color.opacity(if dragging { 0.7 } else { 0.32 }))
        .hover(move |s| s.bg(color.opacity(0.55)));
    let thumb_el = match axis {
        Axis::Vertical => thumb_el.top(px(start)).right(px(2.)).w(px(THUMB)).h(px(len)),
        Axis::Horizontal => thumb_el.left(px(start)).bottom(px(2.)).h(px(THUMB)).w(px(len)),
    };

    let bar = div().id(id).absolute();
    let bar = match axis {
        Axis::Vertical => bar.top_0().bottom_0().right_0().w(px(BAR)),
        Axis::Horizontal => bar.left_0().right_0().bottom_0().h(px(BAR)),
    };
    let press_state = state.clone();
    let press_scroll = on_scroll.clone();
    let bounds_state = state.clone();
    Some(
        bar.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            let Some(b) = press_state.read(cx).bounds else { return };
            let at = along(b, event.position);
            let on_thumb = (start..=start + len).contains(&at);
            let grab = if on_thumb { at - start } else { len / 2. };
            press_state.update(cx, |s, _| s.grab = Some(grab));
            if !on_thumb {
                press_scroll(offset_at(model, track, len, at - grab), window, cx);
            }
            window.refresh();
        })
        .child(thumb_el)
        .child(
            gpui::canvas(
                move |bounds, _, cx| {
                    bounds_state.update(cx, |s, _| s.bounds = Some(bounds));
                },
                move |_, _, window, _| {
                    if !dragging {
                        return;
                    }
                    let moved = state.clone();
                    let scroll = on_scroll.clone();
                    window.on_mouse_event(
                        move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Bubble {
                                return;
                            }
                            let now = moved.read(cx);
                            let (Some(grab), Some(b)) = (now.grab, now.bounds) else {
                                return;
                            };
                            if !event.dragging() {
                                moved.update(cx, |s, _| s.grab = None);
                                window.refresh();
                                return;
                            }
                            scroll(
                                offset_at(model, track, len, along(b, event.position) - grab),
                                window,
                                cx,
                            );
                            window.refresh();
                        },
                    );
                    let released = state.clone();
                    window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, window, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            released.update(cx, |s, _| s.grab = None);
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
        .into_any_element(),
    )
}

/// A bar for an element scrolled with `track_scroll(handle)`, read from its
/// last layout.
pub fn for_handle(
    id: impl Into<ElementId>,
    axis: Axis,
    handle: &ScrollHandle,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui::AnyElement> {
    let (max, size, offset) = (handle.max_offset(), handle.bounds().size, handle.offset());
    let model = match axis {
        Axis::Vertical => ScrollModel {
            offset: -f32::from(offset.y),
            max: f32::from(max.height),
            viewport: f32::from(size.height),
        },
        Axis::Horizontal => ScrollModel {
            offset: -f32::from(offset.x),
            max: f32::from(max.width),
            viewport: f32::from(size.width),
        },
    };
    let handle = handle.clone();
    scrollbar(
        id,
        axis,
        model,
        move |to, window, _| {
            let now = handle.offset();
            handle.set_offset(match axis {
                Axis::Vertical => point(now.x, px(-to)),
                Axis::Horizontal => point(px(-to), now.y),
            });
            window.refresh();
        },
        theme,
        window,
        cx,
    )
}

/// A scroll handle kept with the element `key` across frames, for views
/// that keep no handle of their own.
pub fn keyed_handle(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> ScrollHandle {
    window.use_keyed_state(key, cx, |_, _| ScrollHandle::new()).read(cx).clone()
}

/// `scroller` (an element with `overflow_y_scroll()`) inside `frame`, with
/// a vertical bar over its right edge. `frame` takes the place the
/// scroller had in its parent.
pub fn vertical(
    key: &str,
    frame: gpui::Div,
    scroller: gpui::Stateful<gpui::Div>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    let handle = keyed_handle(SharedString::from(format!("{key}-handle")), window, cx);
    let bar = for_handle(
        SharedString::from(format!("{key}-vbar")),
        Axis::Vertical,
        &handle,
        theme,
        window,
        cx,
    );
    frame.relative().child(scroller.track_scroll(&handle)).children(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_thumb_when_everything_fits() {
        let model = ScrollModel { offset: 0., max: 0., viewport: 300. };
        assert_eq!(thumb(model, 300.), None);
    }

    #[test]
    fn thumb_tracks_the_offset() {
        let model = ScrollModel { offset: 0., max: 300., viewport: 300. };
        assert_eq!(thumb(model, 300.), Some((0., 150.)));
        let end = ScrollModel { offset: 300., ..model };
        assert_eq!(thumb(end, 300.), Some((150., 150.)));
        assert_eq!(offset_at(model, 300., 150., 75.), 150.);
        assert_eq!(offset_at(model, 300., 150., 999.), 300.);
        assert_eq!(offset_at(model, 300., 150., -5.), 0.);
    }

    #[test]
    fn long_views_keep_a_grabbable_thumb() {
        let model = ScrollModel { offset: 0., max: 100_000., viewport: 300. };
        let (_, len) = thumb(model, 300.).unwrap();
        assert_eq!(len, MIN_THUMB);
    }
}
