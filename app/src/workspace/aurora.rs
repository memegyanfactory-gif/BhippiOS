//! The working indicator: a soft aurora instead of dashes. A few blurred
//! bands of light (Bhippi's green with a hint of teal, low contrast) drift
//! along a line at different speeds, each a soft-edged gradient blob over a
//! faint base line. It runs on the shared ~30 fps ticker
//! ([`status::loop_phase`] + [`status::redraw_on_tick`], never a per-frame
//! loop) and holds still when motion is off.
//!
//! Used for the guide line beside a working chat, the link line between
//! working projects and the glow around a working project's tile.

use std::time::Duration;

use bhippi_ui::status;
use bhippi_ui::theme::{Theme, mix, with_alpha};
use gpui::{
    AnyElement, Div, Rgba, div, linear_color_stop, linear_gradient, prelude::*, px, relative,
};

/// The teal mixed into the green.
const TEAL: Rgba = Rgba { r: 0.18, g: 0.83, b: 0.75, a: 1. };

/// One drifting band: its colour, how long one pass takes, where it starts
/// in the loop, how long it is (share of the line) and how bright.
struct Band {
    color: Rgba,
    period_ms: u64,
    offset: f32,
    length: f32,
    alpha: f32,
}

/// The three bands, each with its own colour and speed.
fn bands(theme: &Theme) -> [Band; 3] {
    let green = theme.accent_green;
    [
        Band { color: green, period_ms: 3400, offset: 0., length: 0.55, alpha: 0.55 },
        Band {
            color: mix(green, TEAL, 0.6),
            period_ms: 5200,
            offset: 0.37,
            length: 0.7,
            alpha: 0.4,
        },
        Band {
            color: mix(green, Rgba { r: 1., g: 1., b: 1., a: 1. }, 0.3),
            period_ms: 7600,
            offset: 0.71,
            length: 0.45,
            alpha: 0.3,
        },
    ]
}

/// Where a band's middle is along the line (0–1, it enters and leaves past
/// the ends), and how strong it is there (fading in and out).
fn band_at(band: &Band, motion: bool) -> (f32, f32) {
    let phase = if motion {
        (status::loop_phase(Duration::from_millis(band.period_ms)) + band.offset).fract()
    } else {
        // Still: spread out along the line.
        band.offset + 0.15
    };
    let centre = -band.length / 2. + phase * (1. + band.length);
    let fade = (phase * std::f32::consts::PI).sin().max(0.);
    (centre, fade)
}

/// A soft vertical blob: transparent at both ends, `color` at `alpha` in
/// the middle.
fn soft_blob_v(color: Rgba, alpha: f32) -> Div {
    let clear = with_alpha(color, 0.);
    let full = with_alpha(color, alpha);
    div()
        .flex()
        .flex_col()
        .rounded_full()
        .overflow_hidden()
        .child(div().w_full().h(relative(0.5)).bg(linear_gradient(
            180.,
            linear_color_stop(clear, 0.),
            linear_color_stop(full, 1.),
        )))
        .child(div().w_full().h(relative(0.5)).bg(linear_gradient(
            180.,
            linear_color_stop(full, 0.),
            linear_color_stop(clear, 1.),
        )))
}

/// The aurora along a vertical line `length` px long, centred on `x` (from
/// the parent's left), starting `top` px down. `glow`: how far the soft
/// halo spreads either side of the line.
pub(super) fn aurora_v(
    x: f32,
    top: f32,
    length: f32,
    glow: f32,
    motion: bool,
    theme: &Theme,
) -> AnyElement {
    let width = 2. * glow + 2.;
    let mut line = div()
        .absolute()
        .left(px(x - width / 2.))
        .top(px(top))
        .w(px(width))
        .h(px(length.max(1.)))
        .overflow_hidden()
        // The faint base line the light flows along.
        .child(
            div()
                .absolute()
                .left(px(width / 2. - 0.5))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(with_alpha(theme.accent_green, 0.22)),
        );
    for band in bands(theme) {
        let (centre, fade) = band_at(&band, motion);
        let h = (band.length * length).max(8.);
        let y = centre * length - h / 2.;
        let strength = band.alpha * (0.35 + 0.65 * fade);
        // A wide, faint halo and a narrow, brighter core.
        line = line
            .child(
                soft_blob_v(band.color, strength * 0.35)
                    .absolute()
                    .left_0()
                    .top(px(y))
                    .w(px(width))
                    .h(px(h)),
            )
            .child(
                soft_blob_v(band.color, strength)
                    .absolute()
                    .left(px(width / 2. - 1.))
                    .top(px(y + h * 0.15))
                    .w(px(2.))
                    .h(px(h * 0.7)),
            );
    }
    if motion {
        line = line.child(status::redraw_on_tick());
    }
    line.into_any_element()
}

/// A soft round glow (stacked translucent discs, brightest in the middle).
fn soft_disc(size: f32, color: Rgba, alpha: f32) -> Div {
    let mut disc = div().relative().size(px(size));
    for (scale, a) in [(1., 0.25), (0.66, 0.45), (0.36, 0.8)] {
        let s = size * scale;
        disc = disc.child(
            div()
                .absolute()
                .left(px((size - s) / 2.))
                .top(px((size - s) / 2.))
                .size(px(s))
                .rounded_full()
                .bg(with_alpha(color, alpha * a)),
        );
    }
    disc
}

/// The point `t` (0–1) of the way round a square of side `side`, clockwise
/// from the top-left corner.
fn round_square(t: f32, side: f32) -> (f32, f32) {
    let d = t.rem_euclid(1.) * 4.;
    let along = d.fract() * side;
    match d as u32 {
        0 => (along, 0.),
        1 => (side, along),
        2 => (side - along, side),
        _ => (0., side - along),
    }
}

/// A working project's tile: a faint rounded ring with soft lights drifting
/// round it at different speeds. `tile`: the tile's size, `radius` its
/// corner radius.
pub(super) fn aurora_ring(tile: f32, radius: f32, motion: bool, theme: &Theme) -> AnyElement {
    let pad = 3.;
    let side = tile + 2. * pad;
    let mut ring = div().absolute().top(px(-pad)).left(px(-pad)).size(px(side)).child(
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius + pad))
            .border_1()
            .border_color(with_alpha(theme.accent_green, 0.35)),
    );
    let glow = 12.;
    for band in bands(theme) {
        let t = if motion {
            (status::loop_phase(Duration::from_millis(band.period_ms + 1200)) + band.offset).fract()
        } else {
            band.offset
        };
        let (x, y) = round_square(t, side);
        ring = ring.child(
            soft_disc(glow, band.color, band.alpha)
                .absolute()
                .left(px(x - glow / 2.))
                .top(px(y - glow / 2.)),
        );
    }
    if motion {
        ring = ring.child(status::redraw_on_tick());
    }
    ring.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aurora_ring_path_walks_the_square() {
        assert_eq!(round_square(0., 10.), (0., 0.));
        assert_eq!(round_square(0.25, 10.), (10., 0.));
        assert_eq!(round_square(0.5, 10.), (10., 10.));
        assert_eq!(round_square(0.75, 10.), (0., 10.));
        assert_eq!(round_square(1., 10.), (0., 0.));
    }

    #[test]
    fn aurora_bands_stay_soft_and_still_without_motion() {
        let band = Band { color: TEAL, period_ms: 1000, offset: 0.2, length: 0.5, alpha: 0.4 };
        let (centre, fade) = band_at(&band, false);
        assert!((0. ..=1.).contains(&fade));
        assert!(centre > -0.25 && centre < 1.25);
        // Same answer twice: it does not move.
        assert_eq!(band_at(&band, false), (centre, fade));
    }
}
