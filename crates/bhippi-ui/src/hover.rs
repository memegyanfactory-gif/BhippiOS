//! Hover backgrounds that fade in and out instead of switching.
//!
//! A view keeps one [`HoverFade`], records hover changes from `on_hover`,
//! paints each row's background with [`HoverFade::tint`], and asks for
//! another frame while [`HoverFade::is_animating`].

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{Rgba, SharedString};

/// Fade-in time: quick, so the pointer never waits for the highlight.
pub const FADE_IN: Duration = Duration::from_millis(90);
/// Fade-out time: a little slower, so moving down a list leaves a soft trail.
pub const FADE_OUT: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, Copy)]
struct Fade {
    hovered: bool,
    since: Instant,
    /// Opacity when the change happened, so a reversed fade starts where it was.
    from: f32,
}

#[derive(Debug, Default)]
pub struct HoverFade {
    fades: HashMap<SharedString, Fade>,
}

impl HoverFade {
    /// Records that `id` became hovered or not.
    pub fn set(&mut self, id: impl Into<SharedString>, hovered: bool, now: Instant) {
        let id = id.into();
        let from = self.opacity(&id, now);
        self.fades.insert(id, Fade { hovered, since: now, from });
        // Rows that faded out completely are forgotten.
        self.fades.retain(|_, f| f.hovered || now.duration_since(f.since) < FADE_OUT);
    }

    /// How much of the hover colour `id` shows now, 0–1.
    pub fn opacity(&self, id: &str, now: Instant) -> f32 {
        let Some(fade) = self.fades.get(id) else { return 0. };
        let elapsed = now.duration_since(fade.since).as_secs_f32();
        if fade.hovered {
            let t = (elapsed / FADE_IN.as_secs_f32()).min(1.);
            fade.from + (1. - fade.from) * ease_out(t)
        } else {
            let t = (elapsed / FADE_OUT.as_secs_f32()).min(1.);
            fade.from * (1. - ease_out(t))
        }
    }

    /// The pointer is on `id` now (its buttons show and take their room).
    pub fn is_hovered(&self, id: &str) -> bool {
        self.fades.get(id).is_some_and(|f| f.hovered)
    }

    /// `color` with its alpha scaled by the row's hover opacity.
    pub fn tint(&self, id: &str, color: Rgba, now: Instant) -> Rgba {
        Rgba { a: color.a * self.opacity(id, now), ..color }
    }

    /// True while any row is still fading (the view should redraw next frame).
    pub fn is_animating(&self, now: Instant) -> bool {
        self.fades.values().any(|f| {
            let length = if f.hovered { FADE_IN } else { FADE_OUT };
            now.duration_since(f.since) < length
        })
    }
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t) * (1. - t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_in_then_out_from_where_it_was() {
        let mut fx = HoverFade::default();
        let t0 = Instant::now();
        assert_eq!(fx.opacity("row", t0), 0.);
        fx.set("row", true, t0);
        assert!(fx.is_animating(t0));
        assert_eq!(fx.opacity("row", t0), 0.);
        let done = t0 + FADE_IN;
        assert!((fx.opacity("row", done) - 1.).abs() < 1e-6);
        assert!(!fx.is_animating(done + Duration::from_millis(1)));

        // Leaving halfway through a fade-in starts the fade-out from there.
        let mut fx = HoverFade::default();
        fx.set("row", true, t0);
        let half = t0 + FADE_IN / 2;
        let at = fx.opacity("row", half);
        assert!(at > 0. && at < 1.);
        fx.set("row", false, half);
        assert!((fx.opacity("row", half) - at).abs() < 1e-6);
        assert_eq!(fx.opacity("row", half + FADE_OUT), 0.);
        let tinted = fx.tint("row", gpui::rgba(0xffffff80), half);
        assert!((tinted.a - 0.5 * at).abs() < 0.01);
    }
}
