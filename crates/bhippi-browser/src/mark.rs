//! An agent's marker on a page (plan SW15): a ring around the element it is
//! clicking or typing into, and a label pill saying who and what. Drawn by
//! the host in its own click-through window above the tab, never inside the
//! page's DOM. This module is the pure geometry; the engine draws it.

use crate::PhysRect;

/// Where an agent is acting on a page: the element's box in CSS pixels of
/// the page's viewport, the page's `devicePixelRatio`, and the host's label.
#[derive(Debug, Clone, PartialEq)]
pub struct PageMark {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub dpr: f64,
    /// Set by the host from the chat's name and the action, e.g.
    /// "Mercury · Clicking". Never text from the page.
    pub label: String,
    /// How long the marker stays after it is set.
    pub hold_ms: u32,
}

/// `left, top, right, bottom` (right and bottom exclusive).
pub type Ltrb = (i32, i32, i32, i32);

/// The marker window and what it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkLayout {
    /// The window, in the parent's client area (physical pixels).
    pub window: Ltrb,
    /// The ring, in the window's own pixels.
    pub ring: Ltrb,
    /// The label pill, in the window's own pixels.
    pub pill: Ltrb,
}

/// The ring's gap round the element and the pill's gap from the ring, at 100 %.
const RING_PAD: f64 = 3.;
const PILL_GAP: f64 = 6.;
/// Room for the ring's stroke outside its box.
const STROKE: i32 = 2;

/// Lays the marker out over `view` (the tab's rectangle in the parent's client
/// area). `pill` is the label pill's measured size. `None` when the element is
/// outside the visible page or the view is empty.
pub fn layout(view: PhysRect, mark: &PageMark, pill: (i32, i32)) -> Option<MarkLayout> {
    if view.width <= 0 || view.height <= 0 || !(mark.dpr.is_finite() && mark.dpr > 0.) {
        return None;
    }
    let vals = [mark.left, mark.top, mark.width, mark.height];
    if vals.iter().any(|v| !v.is_finite()) || mark.width < 0. || mark.height < 0. {
        return None;
    }
    let d = mark.dpr;
    let (vl, vt) = (view.x, view.y);
    let (vr, vb) = (view.x + view.width, view.y + view.height);
    let pad = RING_PAD * d;
    let clamp = |v: f64| v.round().clamp(-1e7, 1e7) as i32;
    let ring = (
        clamp(f64::from(vl) + mark.left * d - pad).max(vl + STROKE),
        clamp(f64::from(vt) + mark.top * d - pad).max(vt + STROKE),
        clamp(f64::from(vl) + (mark.left + mark.width) * d + pad).min(vr - STROKE),
        clamp(f64::from(vt) + (mark.top + mark.height) * d + pad).min(vb - STROKE),
    );
    if ring.2 - ring.0 < 2 || ring.3 - ring.1 < 2 {
        return None;
    }
    let (pw, ph) = (pill.0.clamp(1, view.width), pill.1.clamp(1, view.height));
    let gap = clamp(PILL_GAP * d);
    let above = ring.1 - gap - ph;
    let below = ring.3 + gap;
    let py = if above >= vt {
        above
    } else if below + ph <= vb {
        below
    } else {
        (ring.1 + gap).min(vb - ph)
    };
    let px = ring.0.clamp(vl, (vr - pw).max(vl));
    let pill = (px, py, px + pw, py + ph);
    let window = (
        (ring.0 - STROKE).min(pill.0),
        (ring.1 - STROKE).min(pill.1),
        (ring.2 + STROKE).max(pill.2),
        (ring.3 + STROKE).max(pill.3),
    );
    let local = |r: Ltrb| (r.0 - window.0, r.1 - window.1, r.2 - window.0, r.3 - window.1);
    Some(MarkLayout { window, ring: local(ring), pill: local(pill) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> PhysRect {
        PhysRect { x: 100, y: 50, width: 800, height: 600, ..Default::default() }
    }

    fn mark(left: f64, top: f64, w: f64, h: f64, dpr: f64) -> PageMark {
        PageMark {
            left,
            top,
            width: w,
            height: h,
            dpr,
            label: "Mercury · Clicking".into(),
            hold_ms: 1200,
        }
    }

    fn inside(outer: Ltrb, inner: Ltrb) -> bool {
        inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3
    }

    #[test]
    fn the_ring_surrounds_the_element_and_the_pill_sits_above() {
        let l = layout(view(), &mark(200., 300., 120., 40., 1.), (150, 24)).unwrap();
        let ring = (
            l.ring.0 + l.window.0,
            l.ring.1 + l.window.1,
            l.ring.2 + l.window.0,
            l.ring.3 + l.window.1,
        );
        // The element is at (300, 350)-(420, 390) in the client area.
        assert_eq!(ring, (297, 347, 423, 393));
        let pill_y = l.pill.1 + l.window.1;
        assert_eq!(pill_y, 347 - 6 - 24, "above the ring with a gap");
        let size = (l.window.2 - l.window.0, l.window.3 - l.window.1);
        assert!(inside((0, 0, size.0, size.1), l.ring) && inside((0, 0, size.0, size.1), l.pill));
    }

    #[test]
    fn the_pill_drops_below_near_the_top_and_stays_in_the_view() {
        let l = layout(view(), &mark(760., 2., 30., 20., 1.), (150, 24)).unwrap();
        let pill = (
            l.pill.0 + l.window.0,
            l.pill.1 + l.window.1,
            l.pill.2 + l.window.0,
            l.pill.3 + l.window.1,
        );
        let ring_bottom = l.ring.3 + l.window.1;
        assert!(pill.1 >= ring_bottom, "below the ring: {pill:?}");
        assert!(pill.2 <= 900, "kept inside the view's right edge: {pill:?}");
    }

    #[test]
    fn device_pixel_ratio_scales_the_page_box() {
        let one = layout(view(), &mark(100., 100., 50., 20., 1.), (100, 24)).unwrap();
        let two = layout(view(), &mark(100., 100., 50., 20., 2.), (100, 24)).unwrap();
        let w = |l: MarkLayout| l.ring.2 - l.ring.0;
        assert_eq!(w(one), 56);
        assert_eq!(w(two), 112);
    }

    #[test]
    fn nothing_is_drawn_for_off_page_or_bad_input() {
        assert_eq!(
            layout(view(), &mark(900., 100., 50., 20., 1.), (100, 24)),
            None,
            "right of the view"
        );
        assert_eq!(
            layout(view(), &mark(10., -200., 50., 20., 1.), (100, 24)),
            None,
            "scrolled away"
        );
        assert_eq!(layout(view(), &mark(10., 10., f64::NAN, 20., 1.), (100, 24)), None);
        assert_eq!(layout(view(), &mark(10., 10., 5., 5., 0.), (100, 24)), None);
        let empty = PhysRect::default();
        assert_eq!(layout(empty, &mark(10., 10., 5., 5., 1.), (100, 24)), None);
    }

    #[test]
    fn a_huge_element_is_clipped_to_the_view() {
        let l = layout(view(), &mark(-50., -50., 5000., 5000., 1.), (100, 24)).unwrap();
        let ring = (
            l.ring.0 + l.window.0,
            l.ring.1 + l.window.1,
            l.ring.2 + l.window.0,
            l.ring.3 + l.window.1,
        );
        assert!(inside((100, 50, 900, 650), ring), "{ring:?}");
    }
}
