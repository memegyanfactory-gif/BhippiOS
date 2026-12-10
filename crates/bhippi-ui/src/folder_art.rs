//! The first-run folder, drawn live (UI fixes plan U9.1): a folder with a
//! tab, three papers peeking out and a front flap. Hovered, the flap tilts
//! towards you and the papers rise and fan out; the front paper carries a
//! small git graph with the green start node, as in the Branch B logo.
//!
//! Inspired by reactbits.dev's Folder, built natively: paths and quads on a
//! canvas, no images. It animates only while opening or closing (about
//! 0.3 s, eased) and is still otherwise; with motion off it jumps.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ElementId, Hsla, PathBuilder, Pixels, Rgba, Window, canvas, div,
    linear_color_stop, linear_gradient, point, prelude::*, px,
};

use crate::theme::{Theme, mix, with_alpha};

/// How long the folder takes to open or close.
pub const OPEN_TIME: Duration = Duration::from_millis(320);

/// Height of the folder's box for a `width`: room above the body for the
/// papers to rise into.
pub fn height_for(width: f32) -> f32 {
    width * 0.92
}

/// Ease out (cubic) then settle, for 0..1.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// How open the folder is: moving from `from` towards `to` (0 closed, 1
/// open), `elapsed` after the hover changed.
pub fn open_amount(from: f32, to: f32, elapsed: Duration) -> f32 {
    let t = elapsed.as_secs_f32() / OPEN_TIME.as_secs_f32();
    from + (to - from) * ease(t)
}

/// The hover animation's state, kept per folder across frames.
#[derive(Debug, Clone, Copy)]
struct Opening {
    /// Where the last change started from.
    from: f32,
    /// Open (1) or closed (0).
    to: f32,
    since: Option<Instant>,
}

impl Default for Opening {
    fn default() -> Self {
        Self { from: 0., to: 0., since: None }
    }
}

impl Opening {
    fn value(&self, now: Instant, motion: bool) -> f32 {
        match self.since {
            Some(since) if motion => open_amount(self.from, self.to, now - since),
            _ => self.to,
        }
    }

    fn moving(&self, now: Instant, motion: bool) -> bool {
        motion && self.since.is_some_and(|since| now - since < OPEN_TIME)
    }
}

/// The folder's colours, from the theme: graphite in the dark theme, soft
/// grey in the light one, near-white papers and the accent green once.
#[derive(Debug, Clone, Copy)]
struct Palette {
    back: Rgba,
    front_top: Rgba,
    front_bottom: Rgba,
    edge: Rgba,
    paper: [Rgba; 3],
    ink: Rgba,
    node: Rgba,
    green: Rgba,
    shadow: Rgba,
}

impl Palette {
    fn of(theme: &Theme) -> Self {
        if theme.is_dark() {
            Self {
                back: mix(theme.bg, theme.text, 0.16),
                front_top: mix(theme.bg, theme.text, 0.30),
                front_bottom: mix(theme.bg, theme.text, 0.22),
                edge: with_alpha(theme.text, 0.22),
                paper: [
                    mix(theme.text, theme.bg, 0.30),
                    mix(theme.text, theme.bg, 0.18),
                    mix(theme.text, theme.bg, 0.06),
                ],
                ink: mix(theme.text, theme.bg, 0.62),
                node: mix(theme.text, theme.bg, 0.45),
                green: theme.accent_green,
                shadow: with_alpha(gpui::black().into(), 0.35),
            }
        } else {
            Self {
                back: mix(theme.bg, theme.text, 0.20),
                front_top: mix(theme.bg, theme.text, 0.10),
                front_bottom: mix(theme.bg, theme.text, 0.15),
                edge: with_alpha(gpui::white().into(), 0.7),
                paper: [
                    mix(theme.bg, theme.text, 0.06),
                    mix(theme.bg, theme.text, 0.03),
                    gpui::white().into(),
                ],
                ink: mix(theme.bg, theme.text, 0.25),
                node: mix(theme.bg, theme.text, 0.40),
                green: theme.accent_green,
                shadow: with_alpha(gpui::black().into(), 0.12),
            }
        }
    }
}

/// The folder, `width` px wide, opening while the pointer is over it.
/// `forced`: show it at this openness instead (screenshots, the tour).
pub fn folder(
    id: impl Into<ElementId>,
    width: f32,
    forced: Option<f32>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id: ElementId = id.into();
    let motion = crate::status::motion(cx);
    let state = window.use_keyed_state(id.clone(), cx, |_, _| Opening::default());
    let now = Instant::now();
    let opening = *state.read(cx);
    let open = forced.unwrap_or_else(|| opening.value(now, motion));
    if forced.is_none() && opening.moving(now, motion) {
        window.request_animation_frame();
    }
    let palette = Palette::of(theme);
    let height = height_for(width);
    div()
        .id(id)
        .flex_none()
        .w(px(width))
        .h(px(height))
        .on_hover(move |hovered, _, cx| {
            let now = Instant::now();
            let motion = crate::status::motion(cx);
            state.update(cx, |s, cx| {
                let to = if *hovered { 1. } else { 0. };
                if s.to != to {
                    *s = Opening { from: s.value(now, motion), to, since: Some(now) };
                    cx.notify();
                }
            });
        })
        .child(
            canvas(|_, _, _| {}, move |bounds, _, window, _| paint(bounds, open, palette, window))
                .size_full(),
        )
        .into_any_element()
}

/// A point turned by `angle` (radians) round `centre`.
fn turn(p: (f32, f32), centre: (f32, f32), angle: f32) -> (f32, f32) {
    let (s, c) = angle.sin_cos();
    let (dx, dy) = (p.0 - centre.0, p.1 - centre.1);
    (centre.0 + dx * c - dy * s, centre.1 + dx * s + dy * c)
}

/// A filled rounded rectangle turned by `angle` round its centre.
fn rounded_rect(
    origin: Bounds<Pixels>,
    (x, y, w, h): (f32, f32, f32, f32),
    r: f32,
    angle: f32,
) -> Option<gpui::Path<Pixels>> {
    let centre = (x + w / 2., y + h / 2.);
    let at = |p: (f32, f32)| {
        let (px_, py_) = turn(p, centre, angle);
        point(origin.origin.x + px(px_), origin.origin.y + px(py_))
    };
    let r = r.min(w / 2.).min(h / 2.);
    let mut path = PathBuilder::fill();
    path.move_to(at((x + r, y)));
    path.line_to(at((x + w - r, y)));
    path.curve_to(at((x + w, y + r)), at((x + w, y)));
    path.line_to(at((x + w, y + h - r)));
    path.curve_to(at((x + w - r, y + h)), at((x + w, y + h)));
    path.line_to(at((x + r, y + h)));
    path.curve_to(at((x, y + h - r)), at((x, y + h)));
    path.line_to(at((x, y + r)));
    path.curve_to(at((x + r, y)), at((x, y)));
    path.close();
    path.build().ok()
}

/// A stroked polyline in the box's own coordinates, turned like its paper.
fn stroke(
    origin: Bounds<Pixels>,
    points: &[(f32, f32)],
    width: f32,
    turn_by: ((f32, f32), f32),
) -> Option<gpui::Path<Pixels>> {
    let (centre, angle) = turn_by;
    let at = |p: (f32, f32)| {
        let (x, y) = turn(p, centre, angle);
        point(origin.origin.x + px(x), origin.origin.y + px(y))
    };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(at(*points.first()?));
    for p in &points[1..] {
        path.line_to(at(*p));
    }
    path.build().ok()
}

/// Draws the folder into `bounds`, `open` 0..1.
fn paint(bounds: Bounds<Pixels>, open: f32, c: Palette, window: &mut Window) {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let open = open.clamp(0., 1.);
    // The body: the bottom 70 % of the box.
    let body_h = w * 0.62;
    let body_top = h - body_h - w * 0.03;
    let body_left = w * 0.04;
    let body_w = w * 0.92;
    let r = w * 0.07;

    // Soft shadow under the folder, a touch wider when open.
    let shadow_w = body_w * (0.86 + 0.06 * open);
    if let Some(path) =
        rounded_rect(bounds, ((w - shadow_w) / 2., h - w * 0.05, shadow_w, w * 0.05), w * 0.025, 0.)
    {
        window.paint_path(path, c.shadow);
    }

    // The back with its tab (a rounded trapezoid on the top left).
    let tab_w = body_w * 0.40;
    let tab_h = w * 0.08;
    let mut tab = PathBuilder::fill();
    let o = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
    let tr = w * 0.035;
    tab.move_to(o(body_left, body_top + r));
    tab.line_to(o(body_left, body_top - tab_h + tr));
    tab.curve_to(o(body_left + tr, body_top - tab_h), o(body_left, body_top - tab_h));
    tab.line_to(o(body_left + tab_w - tab_h * 0.9, body_top - tab_h));
    tab.curve_to(
        o(body_left + tab_w, body_top),
        o(body_left + tab_w - tab_h * 0.2, body_top - tab_h),
    );
    tab.line_to(o(body_left + tab_w, body_top + r));
    tab.close();
    if let Ok(path) = tab.build() {
        window.paint_path(path, c.back);
    }
    if let Some(path) = rounded_rect(bounds, (body_left, body_top, body_w, body_h), r, 0.) {
        window.paint_path(path, c.back);
    }

    // Three papers: peeking when closed, rising and fanning out when open.
    let papers = [
        // (width share, rest top below body top, lift, sideways, angle)
        (0.64, 0.03, 0.15, -0.15, -0.24),
        (0.70, 0.06, 0.17, 0.15, 0.21),
        (0.80, 0.10, 0.23, 0.0, -0.03),
    ];
    for (ix, (share, rest, lift, side, angle)) in papers.into_iter().enumerate() {
        let pw = body_w * share;
        let ph = body_h * 0.78;
        let x = body_left + (body_w - pw) / 2. + w * side * open;
        let y = body_top + w * rest - w * lift * open;
        let a = angle * open;
        let centre = (x + pw / 2., y + ph / 2.);
        if let Some(path) = rounded_rect(bounds, (x, y, pw, ph), w * 0.03, a) {
            window.paint_path(path, c.paper[ix]);
        }
        // Lines of text on the back papers, a git graph on the front one.
        let line = (w * 0.012).max(1.);
        if ix < 2 {
            for (k, len) in [0.55, 0.75, 0.4].into_iter().enumerate() {
                let ly = y + ph * 0.18 + k as f32 * w * 0.05;
                let lx = x + pw * 0.14;
                if let Some(path) =
                    stroke(bounds, &[(lx, ly), (lx + pw * 0.72 * len, ly)], line, (centre, a))
                {
                    window.paint_path(path, c.ink);
                }
            }
        } else {
            paint_graph(bounds, (x, y, pw, ph), (centre, a), w, c, window);
        }
    }

    // The front flap: tilts towards you as it opens (its top edge drops
    // and widens, as in perspective), bottom edge fixed.
    let front_top_closed = body_top + w * 0.15;
    let drop = w * 0.16 * open;
    let spread = w * 0.04 * open;
    let top = front_top_closed + drop;
    let bottom = body_top + body_h;
    let (l, rgt) = (body_left - spread, body_left + body_w + spread);
    let fr = r * (1. - 0.3 * open);
    let mut front = PathBuilder::fill();
    front.move_to(o(l + fr, top));
    front.line_to(o(rgt - fr, top));
    front.curve_to(o(rgt, top + fr), o(rgt, top));
    front.line_to(o(body_left + body_w, bottom - r));
    front.curve_to(o(body_left + body_w - r, bottom), o(body_left + body_w, bottom));
    front.line_to(o(body_left + r, bottom));
    front.curve_to(o(body_left, bottom - r), o(body_left, bottom));
    front.line_to(o(l, top + fr));
    front.curve_to(o(l + fr, top), o(l, top));
    front.close();
    if let Ok(path) = front.build() {
        let fill = linear_gradient(
            180.,
            linear_color_stop(Hsla::from(c.front_top), 0.),
            linear_color_stop(Hsla::from(c.front_bottom), 1.),
        );
        window.paint_path(path, fill);
    }
    // A hairline catching the light along the flap's top edge, turning a
    // faint green as it opens.
    let edge = mix(c.edge, with_alpha(c.green, 0.55), open * 0.8);
    if let Some(path) =
        stroke(bounds, &[(l + fr, top + 0.5), (rgt - fr, top + 0.5)], 1., ((0., 0.), 0.))
    {
        window.paint_path(path, edge);
    }
}

/// The front paper's git graph: a trunk with three commits, a branch
/// curving off and back, the first commit in the accent green.
fn paint_graph(
    bounds: Bounds<Pixels>,
    (x, y, pw, ph): (f32, f32, f32, f32),
    turn_by: ((f32, f32), f32),
    w: f32,
    c: Palette,
    window: &mut Window,
) {
    let line = (w * 0.014).max(1.);
    let trunk_x = x + pw * 0.22;
    let (y0, y1, y2) = (y + ph * 0.20, y + ph * 0.42, y + ph * 0.64);
    let branch_x = x + pw * 0.40;
    if let Some(path) = stroke(bounds, &[(trunk_x, y0), (trunk_x, y2)], line, turn_by) {
        window.paint_path(path, c.node);
    }
    if let Some(path) = stroke(
        bounds,
        &[
            (trunk_x, y0 + ph * 0.06),
            (branch_x, y0 + ph * 0.14),
            (branch_x, y1 + ph * 0.06),
            (trunk_x, y2 - ph * 0.04),
        ],
        line,
        turn_by,
    ) {
        window.paint_path(path, c.node);
    }
    let dot = w * 0.034;
    for (cx_, cy, colour) in [
        (trunk_x, y0, c.green),
        (trunk_x, y1, c.node),
        (trunk_x, y2, c.node),
        (branch_x, (y0 + y1) / 2. + ph * 0.05, c.node),
    ] {
        if let Some(path) = rounded_rect_turned(bounds, (cx_, cy), dot, turn_by) {
            window.paint_path(path, colour);
        }
    }
    // Two short lines of text beside the graph.
    for (k, len) in [0.42, 0.30].into_iter().enumerate() {
        let ly = y1 - ph * 0.04 + k as f32 * w * 0.05;
        let lx = x + pw * 0.52;
        if let Some(path) = stroke(bounds, &[(lx, ly), (lx + pw * len, ly)], line, turn_by) {
            window.paint_path(path, c.ink);
        }
    }
}

/// A round dot of `side` px at `centre`, moved with its paper.
fn rounded_rect_turned(
    bounds: Bounds<Pixels>,
    centre: (f32, f32),
    side: f32,
    (pivot, angle): ((f32, f32), f32),
) -> Option<gpui::Path<Pixels>> {
    let (cx_, cy) = turn(centre, pivot, angle);
    rounded_rect(bounds, (cx_ - side / 2., cy - side / 2., side, side), side / 2., 0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_opens_smoothly_and_settles() {
        let at = |ms: u64| open_amount(0., 1., Duration::from_millis(ms));
        assert_eq!(at(0), 0.);
        assert!((at(OPEN_TIME.as_millis() as u64) - 1.).abs() < 1e-6, "open at the end");
        assert_eq!(at(5_000), 1., "and stays open");
        // Eased out: fast first, never past the end, no jumps.
        assert!(at(80) > 0.4, "{}", at(80));
        let mut last = 0.;
        for ms in (0..400).step_by(8) {
            let now = at(ms);
            assert!((0. ..=1.).contains(&now));
            assert!(now >= last && now - last < 0.12, "jump at {ms} ms");
            last = now;
        }
        // Closing half-way through opening starts from where it was.
        let mid = at(100);
        assert_eq!(open_amount(mid, 0., Duration::ZERO), mid);
        assert_eq!(open_amount(mid, 0., OPEN_TIME), 0.);
    }

    #[test]
    fn with_motion_off_it_jumps_and_never_asks_for_frames() {
        let s = Opening { from: 0., to: 1., since: Some(Instant::now()) };
        assert_eq!(s.value(Instant::now(), false), 1.);
        assert!(!s.moving(Instant::now(), false));
        assert!(s.moving(Instant::now(), true));
        let idle = Opening::default();
        assert!(!idle.moving(Instant::now(), true), "still when idle");
    }
}
