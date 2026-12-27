//! Time, counted in 1/705,600,000 s. That holds every usual rate exactly:
//! 24, 25, 30, 50, 60 and 120 pictures a second, their 1000/1001 versions
//! and 44.1 and 48 kHz (video plan, D3).

use bhippi_video::time::Rate;

/// One second.
pub const SECOND: i64 = 705_600_000;

/// `n` parts of a second cut into `per` of them.
pub fn of(n: i64, per: u32) -> i64 {
    (i128::from(n) * i128::from(SECOND) / i128::from(per.max(1))) as i64
}

/// How many whole parts of a second, cut into `per`, that is.
pub fn to(ticks: i64, per: u32) -> i64 {
    i128::from(ticks).saturating_mul(per.into()).div_euclid(SECOND.into()) as i64
}

pub fn seconds(ticks: i64) -> f64 {
    ticks as f64 / SECOND as f64
}

pub fn from_seconds(s: f64) -> i64 {
    (s * SECOND as f64).round() as i64
}

/// When this picture of a video begins: never a hair before it.
pub fn begin(picture: i64, rate: Rate) -> i64 {
    let (num, den) = rate.parts();
    let all = i128::from(picture) * i128::from(SECOND) * i128::from(den);
    -(-all).div_euclid(num.into()) as i64
}

/// Which picture of a video is seen then.
pub fn picture(ticks: i64, rate: Rate) -> i64 {
    let (num, den) = rate.parts();
    i128::from(ticks).saturating_mul(num.into()).div_euclid(i128::from(SECOND) * i128::from(den))
        as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usual_rates_are_exact() {
        for rate in [24, 25, 30, 48, 50, 60, 120, 240, 8_000, 44_100, 48_000, 96_000, 192_000] {
            assert_eq!(SECOND % rate, 0, "{rate}");
        }
        // 24, 30 and 60 pictures of television: 1001/30000 of a second each.
        for rate in [24_000, 30_000, 60_000] {
            assert_eq!(SECOND * 1001 % rate, 0, "{rate}");
        }
        assert_eq!(of(90_000 * 3_600 * 24, 90_000), SECOND * 3_600 * 24);
        assert_eq!(from_seconds(seconds(123_456_789)), 123_456_789);
        assert_eq!((to(of(77, 10_000_000), 10_000_000), to(SECOND, 10_000_000)), (76, 10_000_000));
        assert_eq!(to(-1, 1000), -1);
    }

    #[test]
    fn every_picture_of_a_video_is_found_again() {
        for rate in ["24", "25", "30", "29.97", "23.976", "60", "59.94", "12.5", "23.7", "240"] {
            let rate = Rate::read(rate).unwrap();
            let long = SECOND as f64 / rate.per_second();
            for f in (0..500).chain([-3, 1_000_003, 30 * 3_600 * 24]) {
                let at = begin(f, rate);
                assert_eq!((picture(at, rate), picture(at - 1, rate)), (f, f - 1), "{rate:?}");
                assert_eq!(picture(at + long as i64 - 1, rate), f, "{rate:?}");
            }
        }
    }
}
