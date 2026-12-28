//! How a chat with a model on this PC feels (`docs/local-models-plan.md`,
//! part 5; mockup `docs/local-models/index.html`), in the logo's green:
//!
//! - loading: a small infinity sign, one line of light running along it;
//! - ready: the sign flattens into the message box's edge, its light runs
//!   round it from both sides and the box glows once, like a breath;
//! - working: one soft light gliding along the box's edge.
//!
//! One line, one move at a time. Nothing at all otherwise, and for every
//! other provider. A few hundred small quads on the shared ~30 fps ticker
//! (the two seconds of the arrival at the display's rate); still when
//! Windows' animation effects are off.

use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, BoxShadow, Corners, Hsla, Pixels, SharedString, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use super::ChatView;
use crate::limits::{LocalModelState, LocalPhase};
use crate::motion::breathe;
use crate::status::{loop_phase, redraw_on_tick};
use crate::theme::{RADIUS_XL, SPACE_SM, TEXT_META, Theme};

/// Where something was drawn last.
pub(super) type Place = Rc<Cell<Bounds<Pixels>>>;

/// Seconds for the light once along the sign, and once round the box.
const LAP: f32 = 2.6;
const ORBIT: f32 = 6.5;
/// The part of the box's edge that is lit while the model works.
const TRAIL: f32 = 0.24;
/// The sign: half its width, its room, and the line under it with its gaps.
const SIGN_R: f32 = 27.;
const SIGN_TALL: f32 = 1.15;
const SIGN_H: f32 = 44.;
const SIGN_FOOT: f32 = 30.;
/// When the sign reaches the message box, how wide its line is by then to
/// each side, and when everything is calm again.
const TOUCH: f32 = 0.46;
const FLAT: f32 = 70.;
const ARRIVAL: f32 = 2.;
/// The message box's corners.
const CORNER: f32 = RADIUS_XL + 2.;

/// Seconds on the shared clock (it starts over once an hour).
fn clock() -> f32 {
    const HOUR: f32 = 3_600.;
    40. + loop_phase(Duration::from_secs(3_600)) * HOUR
}

/// Eases in and out between 0 and 1.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// Fast at first, slow at the end.
fn out(x: f32) -> f32 {
    1. - (1. - x.clamp(0., 1.)).powi(3)
}

/// Slow at both ends, with a strong middle.
fn swing(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x < 0.5 { 4. * x.powi(3) } else { 1. - (2. - 2. * x).powi(3) / 2. }
}

/// Off at once, then a long soft landing.
fn land(x: f32) -> f32 {
    if x >= 1. { 1. } else { 1. - (-10. * x.max(0.)).exp2() }
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// A point of the infinity sign at `t` (0..1), within -1..1 each way.
fn infinity(t: f32) -> (f32, f32) {
    let (sin, cos) = (t * TAU).sin_cos();
    let under = 1. + sin * sin;
    (cos / under, sin * cos / under)
}

/// The brush: the logo's green, on dark or light.
#[derive(Clone, Copy)]
struct Ink {
    dark: bool,
}

impl Ink {
    fn of(theme: &Theme) -> Self {
        Self { dark: theme.bg.r < 0.5 }
    }

    /// `hot`: 0 the green of the logo's dot, 1 nearly white.
    fn at(self, hot: f32, alpha: f32) -> Hsla {
        let alpha = alpha.clamp(0., 1.);
        if self.dark {
            gpui::hsla(142. / 360., 0.76 - 0.06 * hot, 0.56 + 0.30 * hot, alpha)
        } else {
            gpui::hsla(150. / 360., 0.88, 0.30 + 0.08 * hot, alpha)
        }
    }

    fn dot(self, window: &mut Window, (x, y): (f32, f32), r: f32, hot: f32, alpha: f32) {
        if alpha < 0.01 {
            return;
        }
        let at = Bounds::new(point(px(x - r), px(y - r)), size(px(2. * r), px(2. * r)));
        window.paint_quad(fill(at, self.at(hot, alpha)).corner_radii(px(r)));
    }

    /// A line of light through `n` points: a thin core over a soft bloom.
    /// `force` is its strength along the way, both from 0 to 1.
    fn line(
        self,
        window: &mut Window,
        n: usize,
        at: impl Fn(f32) -> (f32, f32),
        force: impl Fn(f32) -> f32,
    ) {
        let last = n.saturating_sub(1).max(1) as f32;
        for i in 0..n {
            let along = i as f32 / last;
            let force = force(along);
            if force < 0.01 {
                continue;
            }
            if i % 4 == 0 {
                self.dot(window, at(along), 5., 0., 0.055 * force);
            }
            self.dot(window, at(along), 0.85, 0.25 + 0.55 * force, force);
        }
    }

    /// A soft light that reaches `rx`, `ry` far.
    fn light(self, window: &mut Window, (x, y): (f32, f32), (rx, ry): (f32, f32), alpha: f32) {
        if alpha < 0.005 {
            return;
        }
        let blur = rx.min(ry) * 0.8;
        let (hx, hy) = (rx - blur, ry - blur);
        let core = Bounds::new(point(px(x - hx), px(y - hy)), size(px(2. * hx), px(2. * hy)));
        let shadow = BoxShadow {
            color: self.at(0., alpha),
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        };
        window.paint_shadows(core, Corners::all(px(hx.min(hy))), &[shadow]);
    }
}

/// `bounds` as plain numbers: left, top, width, height.
#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl From<Bounds<Pixels>> for Area {
    fn from(b: Bounds<Pixels>) -> Self {
        Self {
            x: b.origin.x.into(),
            y: b.origin.y.into(),
            w: b.size.width.into(),
            h: b.size.height.into(),
        }
    }
}

impl Area {
    /// About how long its edge is.
    fn around(self) -> f32 {
        2. * (self.w + self.h).max(1.)
    }

    /// A point on the rounded edge, `s` 0..1 clockwise from the middle of
    /// its top.
    fn rim(self, s: f32) -> (f32, f32) {
        let r = CORNER;
        let (w, h) = ((self.w - 2. * r).max(0.), (self.h - 2. * r).max(0.));
        let quarter = PI * r / 2.;
        let (left, right) = (self.x, self.x + self.w);
        let (top, bottom) = (self.y, self.y + self.h);
        let mut d = fract(s) * (2. * (w + h) + 4. * quarter);
        let corner = |cx: f32, cy: f32, d: f32, turn: f32| {
            let (sin, cos) = ((turn - 1.) * PI / 2. + d / r).sin_cos();
            (cx + cos * r, cy + sin * r)
        };
        let parts = [w / 2., quarter, h, quarter, w, quarter, h, quarter, w / 2.];
        for (i, length) in parts.into_iter().enumerate() {
            if d > length {
                d -= length;
                continue;
            }
            return match i {
                0 => (left + self.w / 2. + d, top),
                1 => corner(right - r, top + r, d, 0.),
                2 => (right, top + r + d),
                3 => corner(right - r, bottom - r, d, 1.),
                4 => (right - r - d, bottom),
                5 => corner(left + r, bottom - r, d, 2.),
                6 => (left, bottom - r - d),
                7 => corner(left + r, top + r, d, 3.),
                _ => (left + r + d, top),
            };
        }
        (left + self.w / 2., top)
    }
}

fn paint_sign(window: &mut Window, ink: Ink, (cx, cy): (f32, f32), time: f32) {
    let on = |t: f32| {
        let (x, y) = infinity(t);
        (cx + x * SIGN_R, cy + y * SIGN_R * SIGN_TALL)
    };
    let tail = fract(time / LAP);
    ink.light(window, on(tail + 0.55), (16., 16.), 0.3);
    ink.line(window, 150, on, |_| 0.13);
    ink.line(window, 90, |u| on(tail + u * 0.55), |u| u.powf(1.8));
}

/// Behind the chat: a soft light from below, breathing.
fn paint_under(window: &mut Window, ink: Ink, pane: Area, light: f32) {
    let reach = ((pane.w * 0.3).min(340.) + 140., (pane.h * 0.42).min(230.));
    let breath = breathe(fract(clock() / 5.), 0.65);
    let floor = (pane.x + pane.w / 2., pane.y + pane.h);
    ink.light(window, floor, reach, 0.2 * light * breath);
}

/// Working: one light glides along the message box's edge.
fn paint_glide(window: &mut Window, ink: Ink, bar: Area) {
    let head = fract(clock() / ORBIT);
    ink.light(window, bar.rim(head), (34., 34.), 0.28);
    let n = (bar.around() * TRAIL) as usize;
    ink.line(window, n, |u| bar.rim(head - TRAIL * (1. - u)), |u| u * u);
}

/// How lit the message box is, `t` seconds after the model got ready.
fn lit(t: f32) -> f32 {
    ease((t - TOUCH) / 0.3) * (1. - ease((t - 0.9) / 1.05))
}

/// The light around the message box, spreading from the middle. Behind the
/// chat: the box covers its inside.
fn paint_halo(window: &mut Window, ink: Ink, bar: Area, t: f32) {
    let lit = lit(t);
    if lit <= 0. {
        return;
    }
    let wide = bar.w * (0.2 + 0.8 * out((t - TOUCH) / 0.4));
    let at =
        Bounds::new(point(px(bar.x + (bar.w - wide) / 2.), px(bar.y)), size(px(wide), px(bar.h)));
    let shadow = BoxShadow {
        color: ink.at(0., 0.62 * lit),
        offset: point(px(0.), px(0.)),
        blur_radius: px(52.),
        spread_radius: px(0.),
    };
    window.paint_shadows(at, Corners::all(px(CORNER)), &[shadow]);
}

/// Over the chat, `t` seconds after the model got ready: the sign (last
/// seen around `from`) becomes the message box's edge.
fn paint_arrival(window: &mut Window, ink: Ink, from: (f32, f32), bar: Area, t: f32) {
    let (cx, cy) = from;
    // On an empty chat's page the sign is under the box.
    let above = cy < bar.y;
    let (edge, start) = if above { (bar.y, 0.) } else { (bar.y + bar.h, 0.5) };
    let middle = bar.x + bar.w / 2.;
    if t < TOUCH {
        let way = swing(t / TOUCH);
        let (x, y) = (cx + (middle - cx) * way, cy + (edge - cy) * way);
        let wide = SIGN_R + (FLAT - SIGN_R) * way;
        let tall = SIGN_R * SIGN_TALL * (1. - way);
        let on = 0.6 * (0.13 + 0.87 * ease(t / 0.2));
        let tail = fract(clock() / LAP);
        ink.light(window, (x, y), (40. + 40. * way, 30.), 0.3 * ease(t / 0.25));
        let at = |u: f32| {
            let (dx, dy) = infinity(tail + u);
            (x + dx * wide, y + dy * tall)
        };
        ink.line(window, 340, at, |u| on.max(0.8 * u.powf(1.8)));
        return;
    }
    let lit = lit(t);
    if lit > 0. {
        let shine = gpui::linear_gradient(
            if above { 180. } else { 0. },
            gpui::linear_color_stop(ink.at(0., 0.13 * lit), 0.),
            gpui::linear_color_stop(ink.at(0., 0.02 * lit), 1.),
        );
        let at = Bounds::new(point(px(bar.x), px(bar.y)), size(px(bar.w), px(bar.h)));
        window.paint_quad(fill(at, shine).corner_radii(px(CORNER)));
    }
    let around = bar.around();
    let first = (FLAT / around).min(0.5);
    let run = first + (0.5 - first) * land((t - TOUCH) / 0.75);
    let left = 1. - ease((t - 0.85) / 0.8);
    let n = ((run * around / 1.3) as usize).max(2);
    for side in [-1., 1.] {
        let at = |u: f32| bar.rim(start + side * run * u);
        ink.line(window, n, at, |u| left * (0.45 + 0.55 * u.powi(3)));
    }
}

/// A canvas over all of its parent.
fn layer(paint: impl FnOnce(Bounds<Pixels>, &mut Window) + 'static) -> AnyElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(bounds, window))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

/// The infinity sign with what is loading under it.
fn sign(name: &SharedString, place: Place, theme: &Theme) -> AnyElement {
    let ink = Ink::of(theme);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(px(SPACE_SM))
        .w_full()
        .pb(px(SPACE_SM))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    place.set(bounds);
                    let middle = bounds.center();
                    paint_sign(window, ink, (middle.x.into(), middle.y.into()), clock());
                },
            )
            .w(px(2. * SIGN_R + 26.))
            .h(px(SIGN_H)),
        )
        .child(
            div()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(format!("Loading {name}")),
        )
        .child(redraw_on_tick())
        .into_any_element()
}

/// The notice for a model that cannot be used, with what to do.
fn trouble(state: &LocalModelState) -> Option<String> {
    match &state.phase {
        LocalPhase::Missing => Some(format!(
            "{} is not on this PC yet. Get it in Settings › Providers › Open Models.",
            state.name
        )),
        LocalPhase::Downloading(mib) => Some(format!(
            "{} is being downloaded ({:.1} GB so far). It loads here as soon as it is complete.",
            state.name,
            *mib as f64 / 1024.
        )),
        LocalPhase::Failed(why) => Some(why.clone()),
        _ => None,
    }
}

impl ChatView {
    /// The chat's model on this PC, when it uses one.
    pub(super) fn local_model(&self) -> Option<&LocalModelState> {
        self.limits.local.as_ref()
    }

    /// Nothing can be sent yet: the picked model is still loading, or cannot.
    pub(super) fn waits_for_model(&self) -> bool {
        self.local_model().is_some_and(|m| !m.takes_messages())
    }

    /// Seconds since the model got ready, while that is being shown.
    fn arriving(&self) -> Option<f32> {
        let t = self.local_arrived?.elapsed().as_secs_f32();
        (t < ARRIVAL && self.local_model().is_some()).then_some(t)
    }

    /// The model went from loading to ready.
    pub(super) fn note_arrival(&mut self, cx: &gpui::App) {
        self.local_arrived = crate::status::motion(cx).then(std::time::Instant::now);
    }

    /// Behind the chat: while the model loads, arrives or works.
    pub(super) fn render_local_glow(&self, theme: &Theme) -> Option<AnyElement> {
        let loading = self.local_model()?.phase == LocalPhase::Loading;
        let arriving = self.arriving();
        let working = self.busy() && !loading;
        let light = match arriving {
            _ if loading => 1.,
            Some(t) => (1. - ease(t / 1.3)).max(if working { 0.7 } else { 0. }),
            None if working => 0.7,
            None => return None,
        };
        let (ink, bar) = (Ink::of(theme), self.composer_at.clone());
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(gpui::relative(0.62))
                .overflow_hidden()
                .child(layer(move |pane, window| {
                    let bar = bar.get().into();
                    paint_under(window, ink, pane.into(), light);
                    if let Some(t) = arriving {
                        paint_halo(window, ink, bar, t);
                    }
                }))
                .child(redraw_on_tick())
                .into_any_element(),
        )
    }

    /// Over the chat: the sign on its way into the message box, and the
    /// light round the box while the model works.
    pub(super) fn render_local_lights(&self, theme: &Theme) -> Option<AnyElement> {
        self.local_model()?;
        let arriving = self.arriving();
        let working = self.busy() && !self.waits_for_model();
        if arriving.is_none() && !working {
            return None;
        }
        let ink = Ink::of(theme);
        let (bar, sign) = (self.composer_at.clone(), self.sign_at.clone());
        Some(layer(move |_, window| {
            let bar = bar.get().into();
            if working {
                paint_glide(window, ink, bar);
            }
            if let Some(t) = arriving {
                let from = sign.get().center();
                paint_arrival(window, ink, (from.x.into(), from.y.into()), bar, t);
                window.request_animation_frame();
            }
        }))
    }

    /// Above the message box (at the bottom on an empty chat's page).
    pub(super) fn render_local_notice(&self, home: bool, theme: &Theme) -> Option<AnyElement> {
        let state = self.local_model()?;
        let notice = if state.phase == LocalPhase::Loading {
            sign(&state.name, self.sign_at.clone(), theme)
        } else if let Some(t) = self.arriving() {
            // Its room closes softly, so the chat does not jump.
            let open = 1. - ease((t - 0.9) / 0.5);
            div().flex_none().h(px((SIGN_H + SIGN_FOOT) * open)).into_any_element()
        } else {
            let why = trouble(state)?;
            let mark = crate::icons::icon(crate::icons::Icon::AlertTriangle);
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(SPACE_SM))
                .w_full()
                .px(px(SPACE_SM))
                .pb(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(mark.flex_none().size(px(13.)).text_color(theme.warn))
                .child(div().min_w_0().child(why))
                .into_any_element()
        };
        Some(if home {
            div().absolute().left_0().right_0().bottom(px(28.)).child(notice).into_any_element()
        } else {
            notice
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f32, f32), b: (f32, f32)) {
        assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01, "{a:?} {b:?}");
    }

    #[test]
    fn the_sign_is_a_closed_line_that_crosses_in_the_middle() {
        near(infinity(0.), (1., 0.));
        near(infinity(0.5), (-1., 0.));
        near(infinity(0.25), (0., 0.));
        near(infinity(0.75), (0., 0.));
        near(infinity(0.13), infinity(1.13));
    }

    #[test]
    fn the_lights_follow_the_whole_edge_of_the_box() {
        let bar = Area { x: 10., y: 20., w: 400., h: 90. };
        near(bar.rim(0.), (210., 20.));
        near(bar.rim(0.5), (210., 110.));
        near(bar.rim(1.25), bar.rim(0.25));
        near(bar.rim(0.25), (410., 65.));
        near(bar.rim(0.75), (10., 65.));
        // No jumps from one part to the next.
        for i in 0..1_000 {
            let (a, b) = (bar.rim(i as f32 / 1_000.), bar.rim((i + 1) as f32 / 1_000.));
            assert!((a.0 - b.0).hypot(a.1 - b.1) < 1.5, "{i}: {a:?} {b:?}");
        }
    }

    #[test]
    fn the_box_lights_up_at_the_touch_and_settles_before_the_end() {
        assert_eq!(lit(TOUCH), 0.);
        assert!(lit(0.85) > 0.9);
        assert_eq!(lit(ARRIVAL), 0.);
        assert_eq!((swing(0.), swing(1.), land(1.)), (0., 1., 1.));
    }

    #[test]
    fn only_a_model_that_cannot_be_used_explains_itself() {
        let state = |phase| LocalModelState { name: "Qwen4".into(), phase, ..Default::default() };
        assert!(trouble(&state(LocalPhase::Ready)).is_none());
        assert!(trouble(&state(LocalPhase::Loading)).is_none());
        assert!(trouble(&state(LocalPhase::Missing)).unwrap().contains("Settings"));
        assert!(!state(LocalPhase::Loading).takes_messages());
        assert!(state(LocalPhase::Off).takes_messages(), "loaded on the way");
    }
}
