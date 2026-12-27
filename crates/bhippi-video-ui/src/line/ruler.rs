//! The numbers over the timeline: how far they stand apart, and what they say.

use bhippi_video::Rate;

/// So wide a step is at least, so that its number fits.
const APART: f64 = 66.0;

/// A step of the ruler, in pictures, and into how many it is parted. The
/// steps are whole pictures, then whole seconds, then minutes and hours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// Pictures from one number to the next.
    pub each: f64,
    /// Small ticks part it into so many.
    pub parts: u32,
    /// Single pictures are told apart.
    pub fine: bool,
}

/// `wide` is how wide one picture is, in points.
pub fn step(rate: Rate, wide: f64) -> Step {
    let whole = rate.whole();
    // Steps below a second that go into it evenly.
    let small = [1, 2, 5, 10, 15, 12, 6, 30].into_iter().filter(|n| whole % n == 0 && *n < whole);
    let mut small: Vec<i64> = small.collect();
    small.sort_unstable();
    for n in small {
        if n as f64 * wide >= APART {
            let parts = if n >= 5 && n % 5 == 0 {
                5
            } else if n >= 5 {
                3
            } else {
                1
            };
            return Step { each: n as f64, parts, fine: true };
        }
    }
    const LONG: [(i64, u32); 12] = [
        (1, 5),
        (2, 4),
        (5, 5),
        (10, 5),
        (20, 4),
        (30, 6),
        (60, 6),
        (120, 4),
        (300, 5),
        (600, 5),
        (1_800, 6),
        (3_600, 6),
    ];
    // A second may have a broken number of pictures (29.97).
    let second = rate.per_second();
    let fits = |s: i64| s as f64 * second * wide >= APART;
    let (seconds, parts) = LONG.into_iter().find(|(s, _)| fits(*s)).unwrap_or_else(|| {
        let hours = (APART / (3_600.0 * second * wide)).ceil() as i64;
        (3_600 * hours, 4)
    });
    Step { each: seconds as f64 * second, parts, fine: false }
}

/// What stands at the number `i` of these steps.
pub fn label(rate: Rate, step: Step, i: i64) -> String {
    let at = i as f64 * step.each;
    if step.fine {
        return code(rate, at.round() as i64);
    }
    clock((at / rate.per_second()).round() as i64)
}

/// Minutes, seconds and single pictures.
pub fn code(rate: Rate, at: i64) -> String {
    let whole = rate.whole();
    format!("{}:{:02}", clock(at / whole), at % whole)
}

/// Seconds as people read them.
pub fn clock(seconds: i64) -> String {
    let (h, m, s) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_never_touch() {
        for rate in [24.0, 25.0, 29.97, 30.0, 50.0, 60.0, 120.0].map(|r| Rate::near(r).unwrap()) {
            let mut last = 0.0;
            for i in 0..400 {
                let wide = 30.0 / 1.05f64.powi(i);
                let s = step(rate, wide);
                assert!(s.each * wide >= APART - 1e-6, "{rate:?} {wide}: {s:?}");
                assert!(s.each >= last, "smaller pictures, longer steps");
                assert!(s.parts >= 1 && s.each / f64::from(s.parts) >= 0.99, "{s:?}");
                last = s.each;
            }
        }
    }

    #[test]
    fn they_say_when_it_is() {
        let rate = Rate::USUAL;
        let s = step(rate, 7.0);
        assert_eq!((s.each, s.fine), (10.0, true));
        assert_eq!(label(rate, s, 0), "0:00:00");
        assert_eq!(label(rate, s, 7), "0:02:10");
        let s = step(rate, 0.8);
        assert_eq!((s.each, s.fine), (150.0, false));
        assert_eq!([0, 1, 13].map(|i| label(rate, s, i)), ["0:00", "0:05", "1:05"]);
        assert_eq!(clock(3_725), "1:02:05");
        // 29.97 pictures a second: a number stands on whole seconds.
        let rate = Rate::near(29.97).unwrap();
        let s = step(rate, 0.8);
        assert_eq!(label(rate, s, 12), "1:00");
    }
}
