//! How a chat with a model on this PC feels (`docs/local-models-plan.md`,
//! part 5): while the model loads, an infinity sign of flowing particles
//! over a breathing glow; while it works, only the glow and a few drifting
//! specks. Nothing at all otherwise, and for every other provider.
//!
//! Drawn on the shared ~30 fps ticker, with some two hundred small quads, and
//! still when Windows' animation effects are off.

use std::f32::consts::TAU;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, BoxShadow, Corners, Hsla, Pixels, SharedString, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use super::ChatView;
use crate::limits::{LocalModelState, LocalPhase};
use crate::motion::breathe;
use crate::status::{loop_phase, redraw_on_tick};
use crate::theme::{SPACE_SM, TEXT_META, Theme};

/// One breath of the glow.
const BREATH: Duration = Duration::from_millis(4_800);
/// The particles' way once around the sign.
const LAP: Duration = Duration::from_millis(5_200);
/// The specks' slowest way up.
const DRIFT: Duration = Duration::from_secs(48);
const PARTICLES: usize = 220;
const SPECKS: usize = 44;
/// The sign's room, and its half width.
const SIGN_H: f32 = 84.;
const SIGN_R: f32 = 74.;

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

/// Deep blue with a breath of the logo's teal.
fn tint(theme: &Theme) -> Hsla {
    let dark = theme.bg.r < 0.5;
    gpui::hsla(0.565, 0.62, if dark { 0.5 } else { 0.55 }, 1.)
}

fn dot(window: &mut Window, x: Pixels, y: Pixels, r: f32, color: Hsla) {
    let at = Bounds::new(point(x - px(r), y - px(r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(fill(at, color).corner_radii(px(r)));
}

/// Paints a soft round light around the bottom middle of `bounds`.
fn light(window: &mut Window, bounds: Bounds<Pixels>, color: Hsla, strength: f32) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (half, tall) = ((w * 0.22).min(260.), h * 0.16);
    let core = Bounds::new(
        point(bounds.center().x - px(half), bounds.bottom() - px(tall)),
        size(px(2. * half), px(2. * tall)),
    );
    let shadow = BoxShadow {
        color: color.opacity(strength),
        offset: point(px(0.), px(0.)),
        blur_radius: px((h * 0.42).min(190.)),
        spread_radius: px(0.),
    };
    window.paint_shadows(core, Corners::all(px(tall)), &[shadow]);
}

fn specks(window: &mut Window, bounds: Bounds<Pixels>, color: Hsla, strength: f32) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let drift = loop_phase(DRIFT);
    for i in 0..SPECKS {
        // Whole laps only, so nothing jumps when the clock starts over.
        let laps = 1. + (noise(i, 3) * 2.).floor();
        let up = (noise(i, 1) + drift * laps).fract();
        let sway = ((drift * 4. + noise(i, 4)) * TAU).sin() * 5.;
        let x = bounds.left() + px(noise(i, 2) * w + sway);
        let y = bounds.bottom() - px(up * h);
        // In at the bottom, gone before the top; each twinkles on its own.
        let fade = (up * 8.).min(1.) * (1. - up).powf(1.4);
        let twinkle = 0.55 + 0.45 * ((drift * 12. + noise(i, 5)) * TAU).sin();
        let r = 0.6 + noise(i, 6) * 0.7;
        dot(window, x, y, r, color.opacity(strength * fade * twinkle));
    }
}

/// The glow and specks, behind everything in the pane's lower half.
fn glow(theme: &Theme, strength: f32) -> AnyElement {
    let color = tint(theme);
    let speck = if theme.bg.r < 0.5 { gpui::hsla(0.55, 0.5, 0.86, 1.) } else { color };
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(gpui::relative(0.55))
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let breath = breathe(loop_phase(BREATH), 0.6);
                    light(window, bounds, color, 0.62 * strength * breath);
                    specks(window, bounds, speck, 0.9 * strength);
                },
            )
            .size_full(),
        )
        .child(redraw_on_tick())
        .into_any_element()
}

/// The infinity sign with what is loading under it.
fn sign(name: &SharedString, theme: &Theme) -> AnyElement {
    let color = tint(theme);
    let bright =
        if theme.bg.r < 0.5 { gpui::hsla(0.52, 0.7, 0.82, 1.) } else { color.opacity(0.95) };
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
                    let middle = bounds.center();
                    let lap = loop_phase(LAP);
                    let breath = breathe(loop_phase(BREATH), 0.75);
                    let r = SIGN_R * (0.94 + 0.06 * breath);
                    for i in 0..PARTICLES {
                        let along = i as f32 / PARTICLES as f32;
                        let (x, y) = infinity(along + lap);
                        // Close to the line, a few of them further out.
                        let loose = 1.2 + 9.6 * noise(i, 9).powi(2);
                        let off = |salt| (noise(i, salt) - 0.5) * loose;
                        // Two comets, half a lap apart.
                        let near = (along * 2.).fract();
                        let alpha = 0.30 + 0.70 * near.powi(3);
                        let ink = if near > 0.8 { bright } else { color };
                        dot(
                            window,
                            middle.x + px(x * r + off(7)),
                            middle.y + px(y * r * 1.05 + off(8)),
                            0.75 + 1.35 * near.powi(2),
                            ink.opacity(alpha * breath),
                        );
                    }
                },
            )
            .w(px(2. * SIGN_R + 24.))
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

    /// Behind the chat: while the model loads or works.
    pub(super) fn render_local_glow(&self, theme: &Theme) -> Option<AnyElement> {
        let loading = self.local_model()?.phase == LocalPhase::Loading;
        (loading || self.busy()).then(|| glow(theme, if loading { 1. } else { 0.7 }))
    }

    /// Above the message box (at the bottom on an empty chat's page).
    pub(super) fn render_local_notice(&self, home: bool, theme: &Theme) -> Option<AnyElement> {
        let state = self.local_model()?;
        let notice = if state.phase == LocalPhase::Loading {
            sign(&state.name, theme)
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

    #[test]
    fn the_sign_is_a_closed_line_that_crosses_in_the_middle() {
        let near = |a: (f32, f32), b: (f32, f32)| {
            assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} {b:?}");
        };
        near(infinity(0.), (1., 0.));
        near(infinity(0.5), (-1., 0.));
        near(infinity(0.25), (0., 0.));
        near(infinity(0.75), (0., 0.));
        near(infinity(0.13), infinity(1.13));
    }

    #[test]
    fn particles_are_spread_and_stay_where_they_are() {
        let all: Vec<f32> = (0..SPECKS).map(|i| noise(i, 2)).collect();
        assert!(all.iter().all(|x| (0. ..=1.).contains(x)));
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        assert!((0.3..0.7).contains(&mean), "{mean}");
        assert_eq!(noise(5, 2), noise(5, 2));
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
