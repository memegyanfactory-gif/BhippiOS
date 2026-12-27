//! How loud a film is, measured as television and the large websites do it
//! (EBU R 128, ITU-R BS.1770), and made as loud as it is to be.
//!
//! The ear hears high tones better than low ones, so both are weighted first.
//! Then the sound is taken in pieces of 0.4 seconds; quiet ones do not
//! count, or a film with long silences would be made far too loud.

use std::collections::VecDeque;

use crate::sound::Stereo;

/// Samples of a tenth of a second. Four of them are one piece.
const TENTH: usize = 4_800;
/// Below this it is silence, and so much below the rest it does not count.
const SILENCE: f64 = -70.0;
const BELOW: f64 = -10.0;
/// No peak is higher, not even between two samples: 1 dB below the most.
pub const PEAK: f32 = 0.891_25;
/// The limiter knows so many samples that come (5 ms), and needs so many to
/// let go again (about 0.1 s).
const AHEAD: usize = 240;
const AGAIN: f32 = 1.0 / 4_800.0;
/// More than this nothing is made louder: that would only be noise.
const MOST: f64 = 24.0;

/// One of the two weights, at 48,000 samples a second.
#[derive(Clone, Copy)]
struct Weight {
    b: [f64; 3],
    a: [f64; 2],
}

/// The numbers the standard gives.
const HIGH: Weight = Weight {
    b: [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85],
    a: [-1.690_659_293_182_41, 0.732_480_774_215_85],
};
const LOW: Weight =
    Weight { b: [1.0, -2.0, 1.0], a: [-1.990_047_454_833_98, 0.990_072_250_366_21] };

impl Weight {
    fn next(&self, kept: &mut [f64; 2], x: f64) -> f64 {
        let y = self.b[0] * x + kept[0];
        kept[0] = self.b[1] * x - self.a[0] * y + kept[1];
        kept[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Listens and tells how loud it was.
#[derive(Default)]
pub struct Meter {
    kept: [[[f64; 2]; 2]; 2],
    /// The present tenth: its sum, and how many samples it has.
    sum: f64,
    count: usize,
    tenths: Vec<f64>,
    between: Between,
    /// The highest peak, between samples as well.
    pub peak: f32,
}

impl Meter {
    pub fn hear(&mut self, all: &[Stereo]) {
        for s in all {
            for (side, v) in s.iter().enumerate() {
                let kept = &mut self.kept[side];
                let v = HIGH.next(&mut kept[0], f64::from(*v));
                let v = LOW.next(&mut kept[1], v);
                self.sum += v * v;
            }
            self.count += 1;
            if self.count == TENTH {
                self.tenths.push(self.sum / TENTH as f64);
                (self.sum, self.count) = (0.0, 0);
            }
            self.peak = self.peak.max(self.between.next(*s));
        }
    }

    /// In LUFS. None: there is only silence.
    pub fn loudness(&self) -> Option<f64> {
        // Something shorter than one piece is one all the same.
        let pieces: Vec<f64> = if self.tenths.len() < 4 {
            let all = self.tenths.iter().sum::<f64>() * TENTH as f64 + self.sum;
            vec![all / (self.tenths.len() * TENTH + self.count).max(1) as f64]
        } else {
            self.tenths.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect()
        };
        let over = |least: f64| {
            let some = pieces.iter().filter(|p| loud(**p) > least);
            let (sum, n) = some.fold((0.0, 0), |(sum, n), p| (sum + p, n + 1));
            (n > 0).then(|| sum / f64::from(n))
        };
        let first = over(SILENCE)?;
        over((loud(first) + BELOW).max(SILENCE)).map(loud)
    }
}

/// Power as LUFS.
fn loud(power: f64) -> f64 {
    -0.691 + 10.0 * power.max(1e-20).log10()
}

/// Finds peaks between two samples: three more points for each, as the
/// standard asks for.
struct Between {
    last: [[f32; TAPS]; 2],
    at: usize,
}

const TAPS: usize = 12;

/// Halfway, a quarter and three quarters of the way: what a perfect filter
/// gives, softened towards its ends.
fn points() -> &'static [[f32; TAPS]; 3] {
    static POINTS: std::sync::OnceLock<[[f32; TAPS]; 3]> = std::sync::OnceLock::new();
    POINTS.get_or_init(|| {
        [0.25f64, 0.5, 0.75].map(|part| {
            let one = |i: usize| {
                let x = i as f64 - (TAPS / 2 - 1) as f64 - part;
                let sinc = (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x);
                let edge = (std::f64::consts::PI * x / TAPS as f64).cos().powi(2);
                sinc * edge
            };
            let all: [f64; TAPS] = std::array::from_fn(one);
            let sum: f64 = all.iter().sum();
            all.map(|v| (v / sum) as f32)
        })
    })
}

impl Default for Between {
    fn default() -> Self {
        Self { last: [[0.0; TAPS]; 2], at: 0 }
    }
}

impl Between {
    /// The highest point around here, for one more sample.
    fn next(&mut self, s: Stereo) -> f32 {
        self.at = (self.at + 1) % TAPS;
        let mut most = 0f32;
        for (last, v) in self.last.iter_mut().zip(s) {
            last[self.at] = v;
            most = most.max(v.abs());
            // Far from the top nothing between can matter.
            if last.iter().fold(0f32, |m, v| m.max(v.abs())) < 0.35 {
                continue;
            }
            for p in points() {
                let sum = (0..TAPS).map(|i| p[i] * last[(self.at + 1 + i) % TAPS]).sum::<f32>();
                most = most.max(sum.abs());
            }
        }
        most
    }
}

/// How much louder it has to become, as a factor.
pub fn gain(is: Option<f64>, wanted: f64) -> f64 {
    let by = is.map_or(0.0, |is| (wanted - is).min(MOST));
    10f64.powf(by / 20.0)
}

/// Makes everything louder or quieter by the same, and takes back what would
/// be too loud for a moment, before it is heard.
///
/// The lowest limit of the samples that come, evened out over as many: so it
/// goes down in a straight line and is there in time. Up again it goes
/// slowly.
pub struct Level {
    by: f32,
    between: Between,
    waits: VecDeque<Stereo>,
    /// How much may be heard, with its slow way up.
    may: f32,
    /// The lowest of the last ones, kept so that the next is found at once:
    /// each with its number, rising.
    low: VecDeque<(u64, f32)>,
    even: VecDeque<f32>,
    sum: f64,
    count: u64,
}

/// A peak between samples is known only so many later.
const REACH: usize = AHEAD + TAPS;

impl Level {
    /// How much later things come out than they went in.
    pub const LATE: usize = REACH - 1;

    pub fn new(by: f64) -> Self {
        Self {
            by: by as f32,
            between: Between::default(),
            waits: VecDeque::from(vec![[0.0; 2]; Self::LATE]),
            may: 1.0,
            low: VecDeque::new(),
            even: VecDeque::from(vec![1.0; AHEAD]),
            sum: AHEAD as f64,
            count: 0,
        }
    }

    /// One in, one out.
    pub fn on(&mut self, all: &mut [Stereo]) {
        for s in all {
            let new = s.map(|v| v * self.by);
            let peak = self.between.next(new);
            let may = if peak > PEAK { PEAK / peak } else { 1.0 };
            self.may = may.min(self.may + (1.0 - self.may) * AGAIN);
            while self.low.back().is_some_and(|l| l.1 >= self.may) {
                self.low.pop_back();
            }
            self.low.push_back((self.count, self.may));
            self.count += 1;
            while self.low.front().is_some_and(|l| l.0 + (REACH as u64) < self.count) {
                self.low.pop_front();
            }
            let low = self.low.front().map_or(1.0, |l| l.1);
            self.even.push_back(low);
            self.sum += f64::from(low) - f64::from(self.even.pop_front().unwrap_or(1.0));
            let much = (self.sum / AHEAD as f64) as f32;
            self.waits.push_back(new);
            *s = self.waits.pop_front().unwrap_or_default().map(|v| v * much);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

    use super::*;

    fn tone(hertz: f32, much: f32, seconds: f32) -> Vec<Stereo> {
        let n = (seconds * 48_000.0) as usize;
        let one = |i: usize| (i as f32 * std::f32::consts::TAU * hertz / 48_000.0).sin() * much;
        (0..n).map(|i| [one(i); 2]).collect()
    }

    fn loudness(all: &[Stereo]) -> Option<f64> {
        let mut m = Meter::default();
        all.chunks(1_000).for_each(|c| m.hear(c));
        m.loudness()
    }

    /// The test signals of EBU Tech 3341.
    #[test]
    fn it_measures_as_television_does() {
        let at = |db: f32| 10f32.powf(db / 20.0);
        let near = |is: Option<f64>, want: f64| {
            let is = is.unwrap();
            assert!((is - want).abs() < 0.1, "{is} instead of {want}");
        };
        near(loudness(&tone(1_000.0, at(-23.0), 20.0)), -23.0);
        near(loudness(&tone(1_000.0, at(-33.0), 20.0)), -33.0);
        // Quiet parts do not count.
        let parts = |all: &[(f32, f32)]| -> Vec<Stereo> {
            all.iter().flat_map(|(db, s)| tone(1_000.0, at(*db), *s)).collect()
        };
        near(loudness(&parts(&[(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)])), -23.0);
        near(
            loudness(&parts(&[
                (-72.0, 10.0),
                (-36.0, 10.0),
                (-23.0, 60.0),
                (-36.0, 10.0),
                (-72.0, 10.0),
            ])),
            -23.0,
        );
        near(loudness(&parts(&[(-26.0, 20.0), (-20.0, 20.1), (-26.0, 20.0)])), -23.0);
        assert_eq!(loudness(&vec![[0.0; 2]; 100_000]), None);
        assert_eq!((gain(None, -14.0), gain(Some(-14.0), -14.0)), (1.0, 1.0));
        assert!((gain(Some(-20.0), -14.0) - 1.995).abs() < 0.01);
    }

    #[test]
    fn a_peak_between_two_samples_is_found() {
        // A tone at a quarter of the rate, always read beside its tops.
        let one = |i: usize| (i as f32 * FRAC_PI_2 + FRAC_PI_4).sin() * 0.9;
        let all: Vec<Stereo> = (0..4_800).map(|i| [one(i); 2]).collect();
        let mut m = Meter::default();
        m.hear(&all);
        assert!((m.peak - 0.9).abs() < 0.03, "{}", m.peak);
        assert!(all.iter().all(|s| s[0].abs() < 0.64));
    }

    #[test]
    fn nothing_gets_too_loud() {
        // Quiet, then a knock, then loud.
        let mut all = tone(300.0, 0.05, 0.5);
        all.extend(tone(5_000.0, 0.9, 0.01));
        all.extend(tone(300.0, 0.05, 0.5));
        all.extend(tone(200.0, 0.5, 0.5));
        let mut level = Level::new(4.0);
        let mut out = all.clone();
        out.extend([[0.0; 2]; Level::LATE]);
        out.chunks_mut(777).for_each(|c| level.on(c));
        let out = &out[Level::LATE..];
        let mut m = Meter::default();
        m.hear(out);
        assert!(m.peak <= PEAK * 1.03, "{}", m.peak);
        // Where nothing is too loud it is only louder.
        for i in 0..20_000 {
            assert!((out[i][0] - all[i][0] * 4.0).abs() < 1e-4, "{i}");
        }
        // It comes back after the knock, and nowhere does it jump.
        let i = 24_000 + 480 + 20_000;
        assert!((out[i][0] - all[i][0] * 4.0).abs() < 0.01);
    }
}
