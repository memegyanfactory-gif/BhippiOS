//! The launch splash's clockwork, apart from any window: when the living
//! form becomes the mark, when the mark rushes past, and how the app comes
//! out behind it. Pure maths, so it is unit-tested.
//!
//! Times are seconds since the splash's first frame. The start-up waits for
//! none of this: the form starts to become the mark when only the last step
//! is left, so by the time the app is ready the mark usually stands.

/// The form becomes the mark over this long.
pub const MORPH: f32 = 0.60;
/// It does not start to before this, however fast the app was: the eye
/// needs to see the living form first.
pub const EARLIEST_MORPH: f32 = 0.50;
/// The mark rushes past over this long.
pub const PASS: f32 = 0.62;
/// Meanwhile the card grows to the app window's size over this part of it …
const GROWN: f32 = 0.32;
/// … the app window comes out under it then …
pub const ASK_AT: f32 = 0.26;
/// … and its dark clears off the app between these parts.
const CLEAR: (f32, f32) = (0.36, 0.86);
/// A splash that must go at once (turned off, or no app to hand over to)
/// fades over this long.
pub const FADE: f32 = 0.20;
/// A failed start-up keeps its message up this long, then the app exits.
pub const FAILED_FOR: f32 = 9.;

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

pub fn ease_out(t: f32) -> f32 {
    1. - (1. - clamp01(t)).powi(4)
}

/// Smoothstep from `a` to `b`.
pub fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = clamp01((t - a) / (b - a));
    x * x * (3. - 2. * x)
}

/// When the form starts to become the mark, with only the last step left
/// since `last_step`.
pub fn morph_start(last_step: f32) -> f32 {
    last_step.max(EARLIEST_MORPH)
}

/// How far it is at `t`, for a morph that starts at `start`.
pub fn morph(t: f32, start: Option<f32>) -> f32 {
    start.map_or(0., |start| clamp01((t - start) / MORPH))
}

/// When the mark starts to rush past, for an app ready at `ready`: at once
/// if the mark stands, else as soon as it does.
pub fn pass_start(morph_start: f32, ready: f32) -> f32 {
    ready.max(morph_start + MORPH)
}

/// The card's size on its way to the app window's, 0 to 1, at `pass`.
pub fn grown(pass: f32) -> f32 {
    ease_out(pass / GROWN)
}

/// How much of the card's dark has cleared off the app at `pass`.
pub fn clear(pass: f32) -> f32 {
    smooth(CLEAR.0, CLEAR.1, pass)
}

/// The words leave as the mark starts to move.
pub fn words(t: f32, pass: f32) -> f32 {
    smooth(0.18, 0.55, t) * (1. - smooth(0., 0.22, pass))
}

/// The whole splash's opacity, `f` seconds into leaving at once.
pub fn fade(f: f32, motion: bool) -> f32 {
    if motion { 1. - smooth(0., FADE, f) } else { f32::from(f <= 0.) }
}

/// The waves of light the finished steps send through the form.
#[derive(Debug, Clone, Default)]
pub struct Waves(Vec<f32>);

impl Waves {
    /// A step finished at `at`. Several together make one wave.
    pub fn send(&mut self, at: f32) {
        if self.0.last().is_none_or(|&last| at - last > 0.16) {
            self.0.push(at);
        }
    }

    /// How long ago each wave that still runs at `t` started.
    pub fn running(&self, t: f32) -> Vec<f32> {
        self.0.iter().map(|at| t - at).filter(|&d| d > 0. && d < 0.8).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_after_ready_is_short() {
        // Usually only the last step is left for a while: the mark stands
        // when the app is ready, and it starts to pass at once.
        assert_eq!(pass_start(1.8, 2.5), 2.5);
        // The app is out from under the card within 0.2 s of that.
        const { assert!(ASK_AT * PASS < 0.2) };
        // Even with everything ready at once it is over in under 2 s.
        let start = pass_start(morph_start(0.1), 0.1);
        assert!(start + PASS < 1.8, "{start}");
    }

    #[test]
    fn the_mark_forms_only_when_the_last_step_is_left_and_never_jumps() {
        assert_eq!(morph(30., None), 0.);
        let start = morph_start(2.);
        assert_eq!(morph(start, Some(start)), 0.);
        let mut last = 0.;
        for i in 0..200 {
            let m = morph(1.9 + i as f32 * 0.005, Some(start));
            assert!(m >= last && m - last < 0.02, "{i}");
            last = m;
        }
        assert_eq!(last, 1.);
    }

    #[test]
    fn the_app_comes_out_only_when_the_card_covers_it() {
        assert!(grown(ASK_AT) > 0.98, "{}", grown(ASK_AT));
        assert_eq!(clear(ASK_AT), 0.);
        assert_eq!((grown(0.), clear(1.)), (0., 1.));
        // The words are gone before the dark starts to clear.
        assert_eq!(words(9., CLEAR.0), 0.);
        assert_eq!(words(9., 0.), 1.);
    }

    #[test]
    fn without_animation_effects_it_leaves_at_once() {
        assert_eq!(fade(0., false), 1.);
        assert_eq!(fade(0.01, false), 0.);
        assert_eq!(fade(0., true), 1.);
        assert_eq!(fade(FADE, true), 0.);
    }

    #[test]
    fn steps_that_finish_together_send_one_wave() {
        let mut waves = Waves::default();
        waves.send(1.);
        waves.send(1.05);
        waves.send(1.4);
        assert_eq!(waves.running(1.5).len(), 2);
        assert!(waves.running(1.).is_empty() && waves.running(9.).is_empty());
    }
}
