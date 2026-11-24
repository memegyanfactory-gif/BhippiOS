//! The startup intro: on black, the Bhippi mark grows in with a soft glow,
//! a glint sweeps once around its ring, the word "Bhippi" fades in under
//! it, then the whole thing fades away over the desktop. Any key or click
//! skips straight to the fade.

use std::time::{Duration, Instant};

use bhippi_ui::theme::FONT_UI;
use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, Hsla, Window, div, hsla, img, point, prelude::*,
    px, rgba,
};

use super::Shell;
use super::motion::{ease_in_cubic, ease_in_out_cubic, ease_out_cubic, lerp, progress};

/// When the fade to the desktop begins, and how long it takes (seconds).
pub const FADE_AT: f32 = 1.5;
pub const FADE: f32 = 0.3;
/// Mark size on screen.
const MARK: f32 = 280.;

/// Everything the intro draws at one moment, worked out from the time alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntroFrame {
    /// The whole overlay's opacity (falls during the cross-fade).
    pub veil: f32,
    pub mark_opacity: f32,
    pub mark_scale: f32,
    pub glow: f32,
    /// Where the glint is along the ring (0â€“1 across the front, 1â€“2 back
    /// behind the planet), and how bright; `None` outside the sweep.
    pub glint: Option<(f32, f32)>,
    pub word_opacity: f32,
    /// Pixels the word still has to rise.
    pub word_rise: f32,
}

/// The intro at `t` seconds; `None` once it is over.
pub fn intro_frame(t: f32) -> Option<IntroFrame> {
    if t >= FADE_AT + FADE {
        return None;
    }
    let mark_in = ease_out_cubic(progress(t, 0.05, 0.75));
    let out = ease_in_cubic(progress(t, FADE_AT, FADE_AT + FADE));
    let sweep = progress(t, 0.45, 1.3);
    let glint = (t > 0.45 && t < 1.3).then(|| {
        // Brightest in the middle of the sweep, fading at both ends.
        let brightness = (sweep * std::f32::consts::PI).sin().powf(0.6);
        (ease_in_out_cubic(sweep) * 2., brightness)
    });
    let word = ease_out_cubic(progress(t, 0.6, 1.1));
    // The glow swells as the mark lands, then settles a little.
    let glow = mark_in * (0.75 + 0.25 * (1. - progress(t, 0.75, 1.4)));
    Some(IntroFrame {
        veil: 1. - out,
        mark_opacity: mark_in,
        mark_scale: lerp(0.92, 1., mark_in) + 0.03 * out,
        glow,
        glint,
        word_opacity: word,
        word_rise: (1. - word) * 8.,
    })
}

/// The point on the mark's ring (in the mark's 512-unit grid) for a glint
/// position: 0â€“1 runs along the front half left to right, 1â€“2 back along
/// the rear half, behind the planet.
pub fn ring_point(position: f32) -> (f32, f32, bool) {
    // The two cubic curves from bhippi-mark.svg.
    const FRONT: [(f32, f32); 4] = [(60., 300.), (60., 360.), (452., 300.), (452., 236.)];
    const BACK: [(f32, f32); 4] = [(452., 236.), (452., 180.), (60., 240.), (60., 300.)];
    let (curve, t, front) = if position <= 1. {
        (FRONT, position.clamp(0., 1.), true)
    } else {
        (BACK, (position - 1.).clamp(0., 1.), false)
    };
    let u = 1. - t;
    let [p0, p1, p2, p3] = curve;
    let x = u * u * u * p0.0 + 3. * u * u * t * p1.0 + 3. * u * t * t * p2.0 + t * t * t * p3.0;
    let y = u * u * u * p0.1 + 3. * u * u * t * p1.1 + 3. * u * t * t * p2.1 + t * t * t * p3.1;
    (x, y, front)
}

fn glow_colour(alpha: f32) -> Hsla {
    hsla(172. / 360., 0.62, 0.52, alpha)
}

impl Shell {
    /// Skips to the fade-out, if the intro is still showing the mark.
    pub(super) fn skip_intro(&mut self, cx: &mut Context<Self>) {
        let Some(start) = self.intro else { return };
        let now = Instant::now();
        if now.saturating_duration_since(start).as_secs_f32() < FADE_AT {
            self.intro = now.checked_sub(Duration::from_secs_f32(FADE_AT));
            cx.notify();
        }
    }

    pub(super) fn render_intro(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let start = self.intro?;
        let t = Instant::now().saturating_duration_since(start).as_secs_f32();
        let Some(frame) = intro_frame(t) else {
            self.intro = None;
            return None;
        };
        window.request_animation_frame();

        let size = MARK * frame.mark_scale;
        let unit = size / 512.;
        let glint = |front: bool| -> Option<AnyElement> {
            let (position, brightness) = frame.glint?;
            let (x, y, on_front) = ring_point(position);
            if on_front != front {
                return None;
            }
            let d = 10. * size / 280.;
            Some(
                div()
                    .absolute()
                    .left(px(x * unit - d / 2.))
                    .top(px(y * unit - d / 2.))
                    .size(px(d))
                    .rounded_full()
                    .bg(rgba(0xffffffff))
                    .opacity(brightness * frame.mark_opacity * if front { 1. } else { 0.7 })
                    .shadow(vec![
                        BoxShadow {
                            color: hsla(0., 0., 1., 0.9),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(10.),
                            spread_radius: px(2.),
                        },
                        BoxShadow {
                            color: glow_colour(0.8),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(26.),
                            spread_radius: px(4.),
                        },
                    ])
                    .into_any_element(),
            )
        };

        // The planet's glow: a soft halo behind its disc (r = 150 of 512).
        let halo = 300. * unit;
        let mark = div()
            .relative()
            .size(px(size))
            .child(
                div()
                    .absolute()
                    .left(px((size - halo) / 2.))
                    .top(px((size - halo) / 2.))
                    .size(px(halo))
                    .rounded_full()
                    .shadow(vec![
                        BoxShadow {
                            color: glow_colour(0.75 * frame.glow),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(70.),
                            spread_radius: px(6.),
                        },
                        BoxShadow {
                            color: glow_colour(0.3 * frame.glow),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(160.),
                            spread_radius: px(30.),
                        },
                    ]),
            )
            .children(glint(false))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(frame.mark_opacity)
                    .child(img(super::art::mark()).size_full()),
            )
            .children(glint(true));

        Some(
            div()
                .id("intro")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000ff))
                .opacity(frame.veil)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .font_family(FONT_UI)
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, _, _, cx| this.skip_intro(cx)))
                .on_any_mouse_down(cx.listener(|this, _, _, cx| this.skip_intro(cx)))
                // Keeps the mark centred while it grows.
                .child(div().size(px(MARK)).flex().items_center().justify_center().child(mark))
                .child(
                    div()
                        .mt(px(-28. + frame.word_rise))
                        .opacity(frame.word_opacity)
                        .text_size(px(34.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xf5f5f7ff))
                        .child("Bhippi"),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intro_runs_its_timeline_and_ends() {
        let start = intro_frame(0.).expect("showing");
        assert_eq!(start.veil, 1.);
        assert!(start.mark_opacity < 0.01);
        assert!((start.mark_scale - 0.92).abs() < 1e-3);
        assert!(start.glint.is_none());

        let mid = intro_frame(0.9).expect("showing");
        assert!(mid.mark_opacity > 0.99 && (mid.mark_scale - 1.).abs() < 1e-3);
        assert!(mid.glint.is_some());
        assert!(mid.word_opacity > 0.5);

        let fading = intro_frame(FADE_AT + FADE / 2.).expect("fading");
        assert!(fading.veil > 0. && fading.veil < 1.);
        assert!(intro_frame(FADE_AT + FADE).is_none());
    }

    #[test]
    fn glint_follows_the_ring_round() {
        assert_eq!(ring_point(0.), (60., 300., true));
        let (x, y, front) = ring_point(1.);
        assert!((x - 452.).abs() < 1e-3 && (y - 236.).abs() < 1e-3 && front);
        let (x, _, front) = ring_point(1.5);
        assert!(!front && x > 60. && x < 452.);
        let (x, y, _) = ring_point(2.);
        assert!((x - 60.).abs() < 1e-3 && (y - 300.).abs() < 1e-3);
    }
}
