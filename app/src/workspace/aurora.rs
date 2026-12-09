//! The working indicators, kept calm: nothing travels or spins. A working
//! project's tile gets a thin green ring with a faint halo, and a working
//! chat's guide line a solid green line; both only breathe (a slow rise
//! and fall in brightness). They run on the shared ~30 fps ticker
//! ([`status::loop_phase`] + [`status::redraw_on_tick`], never a per-frame
//! loop) and hold still when motion is off.
//!
//! Used for the guide line beside a working chat and the ring around a
//! working project's tile.

use std::time::Duration;

use bhippi_ui::status;
use bhippi_ui::theme::{Theme, with_alpha};
use gpui::{AnyElement, div, prelude::*, px};

/// One breath: slow enough to read as "alive", never as blinking.
const BREATH: Duration = Duration::from_millis(2600);

/// How bright the indicator is now, between `low` and `high`: a smooth
/// rise and fall over [`BREATH`]; the middle of the range when still.
fn breathe(low: f32, high: f32, motion: bool) -> f32 {
    let wave = if motion {
        let phase = status::loop_phase(BREATH);
        0.5 - 0.5 * (phase * std::f32::consts::TAU).cos()
    } else {
        0.5
    };
    low + (high - low) * wave
}

/// A working chat's guide line: a solid green line `length` px long,
/// centred on `x` (from the parent's left), starting `top` px down, with a
/// faint halo `glow` px either side.
pub(super) fn aurora_v(
    x: f32,
    top: f32,
    length: f32,
    glow: f32,
    motion: bool,
    theme: &Theme,
) -> AnyElement {
    let width = 2. * glow + 2.;
    let strength = breathe(0.55, 0.95, motion);
    let green = theme.accent_green;
    let mut line = div()
        .absolute()
        .left(px(x - width / 2.))
        .top(px(top))
        .w(px(width))
        .h(px(length.max(1.)))
        // Halo.
        .child(
            div()
                .absolute()
                .left(px(width / 2. - 1.5))
                .top_0()
                .bottom_0()
                .w(px(3.))
                .rounded_full()
                .bg(with_alpha(green, 0.18 * strength)),
        )
        // Line.
        .child(
            div()
                .absolute()
                .left(px(width / 2. - 0.5))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(with_alpha(green, strength)),
        );
    if motion {
        line = line.child(status::redraw_on_tick());
    }
    line.into_any_element()
}

/// A working project's tile: a thin green ring a little outside it, with a
/// faint halo, breathing slowly. `tile`: the tile's size, `radius` its
/// corner radius.
pub(super) fn aurora_ring(tile: f32, radius: f32, motion: bool, theme: &Theme) -> AnyElement {
    let pad = 2.5;
    let side = tile + 2. * pad;
    let strength = breathe(0.45, 0.9, motion);
    let green = theme.accent_green;
    let mut ring = div()
        .absolute()
        .top(px(-pad))
        .left(px(-pad))
        .size(px(side))
        // Halo: one step further out, very faint.
        .child(
            div()
                .absolute()
                .top(px(-1.5))
                .left(px(-1.5))
                .size(px(side + 3.))
                .rounded(px(radius + pad + 1.5))
                .border_1()
                .border_color(with_alpha(green, 0.16 * strength)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius + pad))
                .border_1()
                .border_color(with_alpha(green, strength)),
        );
    if motion {
        ring = ring.child(status::redraw_on_tick());
    }
    ring.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_indicators_sit_mid_range_and_never_leave_it() {
        assert!((breathe(0.4, 0.8, false) - 0.6).abs() < 1e-6);
        for _ in 0..50 {
            let v = breathe(0.4, 0.8, true);
            assert!((0.4..=0.8).contains(&v));
        }
    }
}
