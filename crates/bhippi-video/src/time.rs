//! Pictures a second, and times as people write them. In a video every time
//! is a whole number of its pictures ("frames"); seconds are only for reading
//! and writing.

/// Pictures a second as a fraction, so 29.97 is exactly 30000/1001.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    num: u32,
    den: u32,
}

impl Rate {
    pub const FILM: Rate = Rate { num: 24, den: 1 };
    pub const USUAL: Rate = Rate { num: 30, den: 1 };

    /// From 1 to 240 pictures a second.
    pub fn new(num: u32, den: u32) -> Option<Self> {
        if den == 0 || num < den || u64::from(num) > 240 * u64::from(den) {
            return None;
        }
        let g = gcd(num, den);
        Some(Self { num: num / g, den: den / g })
    }

    /// `30`, `29.97`, `23.976`, `12.5`, `30000/1001`.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some((a, b)) = text.split_once('/') {
            return Self::new(a.trim().parse().ok()?, b.trim().parse().ok()?);
        }
        Self::near(text.parse().ok()?)
    }

    /// The fraction somebody means by a number: the television rates are
    /// 1000/1001 of a whole one.
    pub fn near(fps: f64) -> Option<Self> {
        if !(1.0..=240.0).contains(&fps) {
            return None;
        }
        let whole = fps.round();
        if (fps - whole).abs() < 1e-6 {
            return Self::new(whole as u32, 1);
        }
        let up = fps.ceil();
        if (fps - up / 1.001).abs() < 0.006 {
            return Self::new(up as u32 * 1000, 1001);
        }
        Self::new((fps * 1000.0).round() as u32, 1000)
    }

    pub fn parts(self) -> (u32, u32) {
        (self.num, self.den)
    }

    pub fn per_second(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// The nearest whole picture.
    pub fn frames(self, seconds: f64) -> i64 {
        (seconds * self.per_second()).round() as i64
    }

    pub fn seconds(self, frames: i64) -> f64 {
        frames as f64 * f64::from(self.den) / f64::from(self.num)
    }

    /// 30 for 29.97: what a time code counts to.
    pub fn whole(self) -> i64 {
        self.per_second().round() as i64
    }

    /// `0:12.4`: minutes and seconds, exact enough to find the same picture again.
    pub fn short(self, frames: i64) -> String {
        let sign = if frames < 0 { "-" } else { "" };
        let s = self.seconds(frames.abs());
        let digits = if self.per_second() > 90.0 { 3 } else { 2 };
        let step = 10f64.powi(digits);
        let s = (s * step).round() / step;
        let minutes = (s / 60.0).floor();
        let rest = s - minutes * 60.0;
        let mut out = if minutes >= 60.0 {
            let hours = (minutes / 60.0).floor();
            format!("{sign}{hours}:{:02}:", minutes - hours * 60.0)
        } else {
            format!("{sign}{minutes}:")
        };
        let mut text = format!("{rest:0w$.p$}", w = 3 + digits as usize, p = digits as usize);
        while text.ends_with('0') {
            text.pop();
        }
        out.push_str(text.trim_end_matches('.'));
        out
    }

    /// `00:00:12:12`: hours, minutes, seconds, pictures.
    pub fn code(self, frames: i64) -> String {
        let n = frames.max(0);
        let w = self.whole().max(1);
        let s = n / w;
        format!("{:02}:{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60, n % w)
    }

    /// Seconds of a time with colons: `0:12.4`, `1:02:03.5`, `00:00:12:12`.
    pub(crate) fn colons(self, text: &str) -> Option<f64> {
        let parts: Vec<&str> = text.split(':').collect();
        let number = |t: &str| -> Option<f64> {
            (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.'))
                .then(|| t.parse::<f64>().ok())
                .flatten()
        };
        match parts[..] {
            [m, s] => Some(number(m)? * 60.0 + number(s)?),
            [h, m, s] => Some(number(h)? * 3600.0 + number(m)? * 60.0 + number(s)?),
            [h, m, s, f] => {
                let whole = self.whole() as f64;
                let seconds = number(h)? * 3600.0 + number(m)? * 60.0 + number(s)?;
                let frames = number(f)?;
                (frames < whole).then(|| self.seconds((seconds * whole + frames).round() as i64))
            }
            _ => None,
        }
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_as_people_write_them() {
        assert_eq!(Rate::read("29.97").unwrap().parts(), (30000, 1001));
        assert_eq!(Rate::read("23.976").unwrap().parts(), (24000, 1001));
        assert_eq!(Rate::read("59.94").unwrap().parts(), (60000, 1001));
        assert_eq!(Rate::read("30").unwrap().parts(), (30, 1));
        assert_eq!(Rate::read("30000/1001").unwrap().parts(), (30000, 1001));
        assert_eq!(Rate::read("12.5").unwrap().parts(), (25, 2));
        for bad in ["0", "-5", "241", "x", "1/0", ""] {
            assert!(Rate::read(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_short_time_finds_the_same_picture_again() {
        for rate in ["23.976", "24", "25", "29.97", "30", "50", "60", "120", "240"] {
            let rate = Rate::read(rate).unwrap();
            for f in [0, 1, 7, 29, 30, 31, 372, 1799, 1800, 1801, 53_946, 107_999, 400_001] {
                let text = rate.short(f);
                let s = rate.colons(&text).unwrap_or_else(|| panic!("{text}"));
                assert_eq!(rate.frames(s), f, "{text} at {rate:?}");
            }
        }
        assert_eq!(Rate::USUAL.short(372), "0:12.4");
        assert_eq!(Rate::USUAL.short(30), "0:01");
        assert_eq!(Rate::USUAL.short(-15), "-0:00.5");
        assert_eq!(Rate::USUAL.code(372), "00:00:12:12");
        assert_eq!(Rate::USUAL.colons("00:00:12:12").map(|s| Rate::USUAL.frames(s)), Some(372));
        assert_eq!(Rate::USUAL.colons("00:00:12:30"), None);
    }
}
