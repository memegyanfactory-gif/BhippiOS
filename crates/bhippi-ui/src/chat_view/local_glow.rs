//! How a chat with a model on this PC feels (`docs/local-models-plan.md`,
//! part 5; mockup `docs/local-models/index.html`), in white:
//!
//! - loading: a small infinity sign, one line of light running along it;
//! - ready: the sign sinks into the message box and melts away, and the box
//!   glows softly once;
//! - working: a faint glow behind the chat and tiny square pixels in it that
//!   breathe slowly together, from the message box outward.
//!
//! Calm, one move at a time. Nothing at all otherwise, and for every
//! other provider. A few hundred small quads on the shared ~30 fps ticker
//! (the seconds of the arrival at the display's rate); still when
//! Windows' animation effects are off.

use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, BoxShadow, Context, Corners, Hsla, Pixels, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use super::{ChatRequest, ChatView, ChatViewEvent};
use crate::icons::{Icon, icon};
use crate::limits::{LocalModelState, LocalPhase};
use crate::status::{loop_phase, redraw_on_tick};
use crate::theme::{RADIUS_XL, SPACE_MD, SPACE_SM, TEXT_META, Theme};

/// Where something was drawn last.
pub(super) type Place = Rc<Cell<Bounds<Pixels>>>;

/// Seconds for the light once along the sign, and for one breath.
const LAP: f32 = 3.2;
const BREATH: f32 = 6.5;
const PIXELS: usize = 150;
/// The sign: half its width, its room, and the line under it with its gaps.
const SIGN_R: f32 = 27.;
const SIGN_TALL: f32 = 1.15;
const SIGN_H: f32 = 44.;
const SIGN_FOOT: f32 = 30.;
/// How long the model's arrival is shown.
const ARRIVAL: f32 = 3.4;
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

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// A point of the infinity sign at `t` (0..1), within -1..1 each way.
fn infinity(t: f32) -> (f32, f32) {
    let (sin, cos) = (t * TAU).sin_cos();
    let under = 1. + sin * sin;
    (cos / under, sin * cos / under)
}

/// A steady pseudo-random number in 0..1 for particle `i`.
fn noise(i: usize, salt: u32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65_535.
}

/// The breath at `time`, 0..1; `lag` is how much of it later it comes here.
fn pulse(time: f32, lag: f32) -> f32 {
    ease(0.5 - 0.5 * (fract(time / BREATH - lag) * TAU).cos())
}

/// The brush: white on dark, dark on light.
#[derive(Clone, Copy)]
struct Ink {
    dark: bool,
}

impl Ink {
    fn of(theme: &Theme) -> Self {
        Self { dark: theme.bg.r < 0.5 }
    }

    /// `hot`: how bright within the line, 0..1.
    fn at(self, hot: f32, alpha: f32) -> Hsla {
        let alpha = alpha.clamp(0., 1.) * 0.62;
        let light = if self.dark { 0.84 + 0.14 * hot } else { 0.30 - 0.12 * hot };
        gpui::hsla(0., 0., light, alpha)
    }

    /// A square of whole screen pixels, so it is sharp.
    fn pixel(self, window: &mut Window, (x, y): (f32, f32), points: f32, alpha: f32) {
        if alpha < 0.01 {
            return;
        }
        let scale = window.scale_factor().max(0.5);
        let snap = |v: f32| px((v * scale).round() / scale);
        let side = px((points * scale).round().max(1.) / scale);
        let at = Bounds::new(point(snap(x), snap(y)), size(side, side));
        window.paint_quad(fill(at, self.at(0.7, alpha)));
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

/// The sign around `(cx, cy)`, `scale` big and `left` strong.
fn paint_sign(window: &mut Window, ink: Ink, (cx, cy): (f32, f32), scale: f32, left: f32) {
    if left < 0.01 {
        return;
    }
    let on = |t: f32| {
        let (x, y) = infinity(t);
        (cx + x * SIGN_R * scale, cy + y * SIGN_R * SIGN_TALL * scale)
    };
    let tail = fract(clock() / LAP);
    ink.light(window, on(tail + 0.55), (16., 16.), 0.3 * left);
    ink.line(window, 150, on, |_| 0.13 * left);
    ink.line(window, 90, |u| on(tail + u * 0.55), |u| u.powf(1.8) * left);
}

/// Behind the chat: a faint light from below and tiny pixels in it. All
/// of it breathes as one: the pulse starts at the box and spreads outward.
fn paint_under(window: &mut Window, ink: Ink, pane: Area, light: f32) {
    let time = clock();
    let (middle, floor) = (pane.x + pane.w / 2., pane.y + pane.h);
    let breath = pulse(time, 0.);
    let reach = (
        ((pane.w * 0.32).min(380.) + 160.) * (0.92 + 0.08 * breath),
        (pane.h * 0.6).min(320.) * (0.88 + 0.12 * breath),
    );
    ink.light(window, (middle, floor), reach, (0.13 + 0.13 * breath) * light);
    let (wide, tall) = ((pane.w * 0.52).min(560.), (pane.h * 0.86).min(400.));
    for i in 0..PIXELS {
        let (sin, cos) = (PI * (0.03 + 0.94 * noise(i, 1))).sin_cos();
        let far = 0.12 + 0.88 * noise(i, 2).powf(0.75);
        let at = (middle + cos * far * wide, floor - sin * far * tall - 10.);
        let alpha = light
            * (1. - 0.8 * far * far)
            * (0.10 + 0.62 * pulse(time, far * 0.22))
            * (0.5 + 0.5 * noise(i, 6));
        // Most are one point, some two.
        ink.pixel(window, at, if noise(i, 8) > 0.82 { 2. } else { 1. }, alpha);
    }
}

/// How lit the message box is, `t` seconds after the model got ready.
fn lit(t: f32) -> f32 {
    ease((t - 0.75) / 1.05) * (1. - ease((t - 1.85) / 1.55))
}

/// The light around the message box. Behind the chat: the box covers its
/// inside.
fn paint_halo(window: &mut Window, ink: Ink, bar: Bounds<Pixels>, t: f32) {
    let shadow = BoxShadow {
        color: ink.at(0., 0.5 * lit(t)),
        offset: point(px(0.), px(0.)),
        blur_radius: px(64.),
        spread_radius: px(0.),
    };
    window.paint_shadows(bar, Corners::all(px(CORNER)), &[shadow]);
}

/// Over the chat, `t` seconds after the model got ready: the sign (last
/// seen around `from`) sinks into the message box and melts away.
fn paint_arrival(window: &mut Window, ink: Ink, from: (f32, f32), bar: Bounds<Pixels>, t: f32) {
    let (cx, cy) = from;
    let area = Area::from(bar);
    // On an empty chat's page the sign is under the box.
    let above = cy < area.y;
    let edge = if above { area.y } else { area.y + area.h };
    let lit = lit(t);
    if lit > 0. {
        let shine = gpui::linear_gradient(
            if above { 180. } else { 0. },
            gpui::linear_color_stop(ink.at(0., 0.11 * lit), 0.),
            gpui::linear_color_stop(ink.at(0., 0.02 * lit), 1.),
        );
        window.paint_quad(gpui::quad(
            bar,
            Corners::all(px(CORNER)),
            shine,
            px(1.),
            ink.at(0.2, 0.42 * lit),
            gpui::BorderStyle::default(),
        ));
    }
    let sunk = ease(t / 1.45);
    let y = cy + (edge - cy) * sunk;
    let glow = 0.26 * ease(t / 0.7) * (1. - ease((t - 1.05) / 0.9));
    ink.light(window, (cx, y), (60. + 70. * sunk, 34. + 10. * sunk), glow);
    paint_sign(window, ink, (cx, y), 1. - 0.25 * sunk, 1. - ease((t - 0.45) / 0.9));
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

/// The infinity sign with what is going on under it.
fn sign(state: &LocalModelState, place: Place, theme: &Theme) -> AnyElement {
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
                    paint_sign(window, ink, (middle.x.into(), middle.y.into()), 1., 1.);
                },
            )
            .w(px(2. * SIGN_R + 26.))
            .h(px(SIGN_H)),
        )
        .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(
            if state.makes_room {
                "Making room: another app needs the graphics card".to_string()
            } else {
                format!("Loading {}", state.name)
            },
        ))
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
            "{} is being downloaded ({}). It loads here as soon as it is complete.",
            state.name,
            crate::limits::download_text(*mib, state.size_mib)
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
            _ if loading => 0.75,
            Some(t) => (0.75 * (1. - ease(t / 1.9))).max(if working { 1. } else { 0. }),
            None if working => 1.,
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
                    paint_under(window, ink, pane.into(), light);
                    if let Some(t) = arriving {
                        paint_halo(window, ink, bar.get(), t);
                    }
                }))
                .child(redraw_on_tick())
                .into_any_element(),
        )
    }

    /// Over the chat: the sign on its way into the message box.
    pub(super) fn render_local_arrival(&self, theme: &Theme) -> Option<AnyElement> {
        let t = self.arriving()?;
        let (ink, bar, sign) = (Ink::of(theme), self.composer_at.get(), self.sign_at.get());
        Some(layer(move |_, window| {
            let from = sign.center();
            paint_arrival(window, ink, (from.x.into(), from.y.into()), bar, t);
            window.request_animation_frame();
        }))
    }

    /// Above the message box (at the bottom on an empty chat's page).
    pub(super) fn render_local_notice(
        &self,
        home: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.local_model()?;
        // What the models run through comes first, and has a notice of its
        // own in the same place.
        let agent = self.picker.choice()?.agent_id.clone();
        if self.picker.providers().iter().any(|p| p.id == agent && !p.status.is_ready()) {
            return None;
        }
        let notice = if state.phase == LocalPhase::Loading {
            sign(state, self.sign_at.clone(), theme)
        } else if let Some(t) = self.arriving() {
            // Its room closes softly, so the chat does not jump.
            let open = 1. - ease((t - 1.5) / 0.9);
            div().flex_none().h(px((SIGN_H + SIGN_FOOT) * open)).into_any_element()
        } else {
            let why = trouble(state)?;
            let again = state.can_retry().then(|| {
                crate::kit::outline_button("local-again", Some(Icon::Refresh), "Try again", theme)
                    .tooltip(crate::kit::tooltip("Load the model again"))
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(ChatViewEvent::Request(ChatRequest::LoadModel));
                    }))
            });
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(SPACE_MD))
                .w_full()
                .px(px(SPACE_SM))
                .pb(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(Icon::AlertTriangle).flex_none().size(px(13.)).text_color(theme.warn))
                .child(div().min_w_0().child(why))
                .children(again)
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
    fn the_box_glows_once_and_settles_before_the_end() {
        assert_eq!(lit(0.7), 0.);
        assert!(lit(1.83) > 0.95);
        assert_eq!(lit(ARRIVAL), 0.);
    }

    #[test]
    fn the_pulse_spreads_outward_and_starts_over_without_a_jump() {
        assert_eq!(pulse(0., 0.), 0.);
        assert!(pulse(BREATH / 2., 0.) > 0.99);
        assert!(pulse(BREATH / 4., 0.) > pulse(BREATH / 4., 0.2), "later further out");
        assert!((pulse(BREATH * 7. - 0.01, 0.) - pulse(BREATH * 7. + 0.01, 0.)).abs() < 0.01);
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
