//! What a sound is like, as numbers: how loud the ear hears it, its peaks,
//! which frequencies it has at which moment, where things begin, what it is
//! made of. Read once from beginning to end, so a film of an hour needs no
//! more memory than its measurements.

use std::f64::consts::{PI, TAU};

use crate::decode::Sound;

/// Steps of the frequency picture: 100 a second.
pub const STEP: f64 = 0.01;
/// Rows of the frequency picture, in equal ratios from [`LOW`] to [`HIGH`].
pub const BANDS: usize = 128;
pub const LOW: f64 = 30.0;
pub const HIGH: f64 = 20_000.0;
/// Samples of one long look, for exact frequencies.
const LOOK: usize = 8192;
/// What counts as silence.
const NOTHING: f64 = 1e-12;
/// Up to this frequency a hum is looked for.
const HUMS: f64 = 400.0;

pub fn db(power: f64) -> f64 {
    10.0 * power.max(NOTHING).log10()
}

/// The middle frequency of a row.
pub fn band(i: f64) -> f64 {
    LOW * (HIGH / LOW).powf(i / (BANDS - 1) as f64)
}

/// Fast Fourier transform for one length, a power of two.
pub struct Fft {
    turns: Vec<[f32; 2]>,
    order: Vec<u32>,
}

impl Fft {
    pub fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let turn = |i: usize| {
            let (s, c) = (-TAU * i as f64 / n as f64).sin_cos();
            [c as f32, s as f32]
        };
        Self {
            turns: (0..n / 2).map(turn).collect(),
            order: (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn run(&self, v: &mut [[f32; 2]]) {
        let n = self.order.len();
        for (i, j) in self.order.iter().enumerate() {
            if i < *j as usize {
                v.swap(i, *j as usize);
            }
        }
        let mut half = 1;
        while half < n {
            let step = n / (2 * half);
            for part in v.chunks_exact_mut(2 * half) {
                let (a, b) = part.split_at_mut(half);
                for (k, (a, b)) in a.iter_mut().zip(b).enumerate() {
                    let [c, s] = self.turns[k * step];
                    let t = [b[0] * c - b[1] * s, b[0] * s + b[1] * c];
                    *b = [a[0] - t[0], a[1] - t[1]];
                    *a = [a[0] + t[0], a[1] + t[1]];
                }
            }
            half *= 2;
        }
    }

    /// The power at each frequency of two rows of samples at once, scaled so
    /// that a full tone (1.0 high) has the power 0.5, as its samples have.
    pub fn powers(&self, a: &[f32], b: &[f32], window: &[f32], out: &mut [Vec<f32>; 2]) {
        let n = self.len();
        let mut v: Vec<[f32; 2]> = (0..n).map(|i| [a[i] * window[i], b[i] * window[i]]).collect();
        self.run(&mut v);
        let sum: f32 = window.iter().sum();
        let scale = 2.0 / (sum * sum);
        for o in out.iter_mut() {
            o.resize(n / 2 + 1, 0.0);
        }
        for k in 0..=n / 2 {
            let (p, q) = (v[k], v[(n - k) % n]);
            let (ar, ai) = ((p[0] + q[0]) / 2.0, (p[1] - q[1]) / 2.0);
            let (br, bi) = ((p[1] + q[1]) / 2.0, (q[0] - p[0]) / 2.0);
            out[0][k] = (ar * ar + ai * ai) * scale;
            out[1][k] = (br * br + bi * bi) * scale;
        }
    }
}

/// A soft window, so that a tone does not smear over its neighbours.
pub fn window(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 - 0.5 * (TAU * (i as f64 + 0.5) / n as f64).cos()) as f32).collect()
}

/// One step of a filter: two poles, two zeros.
#[derive(Debug, Clone, Copy, Default)]
pub struct Biquad {
    pub b: [f64; 3],
    pub a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    pub fn new(b: [f64; 3], a: [f64; 2]) -> Self {
        Self { b, a, z: [0.0; 2] }
    }

    pub fn step(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    /// The usual filters by frequency and width `q` (Bristow-Johnson's).
    fn turned(hz: f64, q: f64, rate: f64) -> (f64, f64) {
        let w = TAU * hz.clamp(1.0, rate * 0.49) / rate;
        (w.cos(), w.sin() / (2.0 * q.max(0.01)))
    }

    fn over(b: [f64; 3], a: [f64; 3]) -> Self {
        Self::new(b.map(|v| v / a[0]), [a[1] / a[0], a[2] / a[0]])
    }

    /// Lets the lows through.
    pub fn low(hz: f64, q: f64, rate: f64) -> Self {
        let (c, s) = Self::turned(hz, q, rate);
        Self::over([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + s, -2.0 * c, 1.0 - s])
    }

    /// Lets the highs through.
    pub fn high(hz: f64, q: f64, rate: f64) -> Self {
        let (c, s) = Self::turned(hz, q, rate);
        Self::over([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + s, -2.0 * c, 1.0 - s])
    }

    /// Lets one band through, its middle as loud as before.
    pub fn band(hz: f64, q: f64, rate: f64) -> Self {
        let (c, s) = Self::turned(hz, q, rate);
        Self::over([s, 0.0, -s], [1.0 + s, -2.0 * c, 1.0 - s])
    }

    /// Takes one frequency out.
    pub fn notch(hz: f64, q: f64, rate: f64) -> Self {
        let (c, s) = Self::turned(hz, q, rate);
        Self::over([1.0, -2.0 * c, 1.0], [1.0 + s, -2.0 * c, 1.0 - s])
    }

    /// Lifts or lowers the neighbourhood of a frequency by so many dB.
    pub fn bell(hz: f64, q: f64, up: f64, rate: f64) -> Self {
        let (c, s) = Self::turned(hz, q, rate);
        let a = 10f64.powf(up / 40.0);
        Self::over([1.0 + s * a, -2.0 * c, 1.0 - s * a], [1.0 + s / a, -2.0 * c, 1.0 - s / a])
    }

    /// The same work with other numbers, for a filter that moves.
    pub fn turn_to(&mut self, to: Self) {
        (self.b, self.a) = (to.b, to.a);
    }

    /// The two filters that weigh a sound as the ear does (ITU-R BS.1770).
    pub fn ear(rate: f64) -> [Self; 2] {
        let k = (PI * 1681.974450955533 / rate).tan();
        let (q, vh) = (0.7071752369554196, 10f64.powf(3.999843853973347 / 20.0));
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let shelf = Self::new(
            [
                (vh + vb * k / q + k * k) / a0,
                2.0 * (k * k - vh) / a0,
                (vh - vb * k / q + k * k) / a0,
            ],
            [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        );
        let k = (PI * 38.13547087602444 / rate).tan();
        let q = 0.5003270373238773;
        let a0 = 1.0 + k / q + k * k;
        let high =
            Self::new([1.0, -2.0, 1.0], [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0]);
        [shelf, high]
    }
}

/// Everything measured of a sound.
#[derive(Debug, Clone, Default)]
pub struct Heard {
    pub rate: f64,
    pub channels: usize,
    /// Where the part begins in the file, and how long it is, in seconds.
    pub from: f64,
    pub seconds: f64,
    /// Power as the ear weighs it, for each tenth of a second, and for each
    /// hundredth.
    pub weighed: Vec<f64>,
    pub close: Vec<f32>,
    /// For each millisecond: lowest and highest sample, power, and the power
    /// of its changes, which a slow deep wave hardly has.
    pub fine: Vec<[f32; 4]>,
    /// For each [`STEP`] (or longer, see `hop`): power in each band.
    pub bands: Vec<[f32; BANDS]>,
    /// Seconds between two rows of `bands`.
    pub hop: f64,
    /// The highest sample and the highest point between samples.
    pub peak: f64,
    pub true_peak: f64,
    /// Runs of samples stuck at the top: where, in seconds.
    pub flat: Vec<f64>,
    pub flat_count: usize,
    /// The wave leaps from one sample to the next: a click or a hard cut.
    pub leaps: Vec<f64>,
    /// The mean power at each frequency; `each` Hz apart. Also with every
    /// moment weighed alike, however loud it was.
    pub spectrum: Vec<f64>,
    pub even: Vec<f64>,
    pub each: f64,
    /// The sum over the looks that lie wholly in the sound: there a tone is as
    /// narrow as it can be, and says its frequency to a hundredth of a step.
    whole: Vec<f64>,
    /// Of each look the middle of its frequencies, and how loud it is.
    middles: Vec<(f32, f32)>,
    /// Power left, right, and of both together.
    pub sides: [f64; 3],
    /// How far the wave's middle lies from zero.
    pub offset: f64,
    /// The lowest frequencies of each long look, up to [`HUMS`].
    low: Vec<Vec<f32>>,
}

/// Between two samples a wave can rise higher than both: values of the exact
/// wave at a quarter, a half and three quarters.
fn between() -> [[f32; 12]; 3] {
    [1, 2, 3].map(|q| {
        let at = f64::from(q) / 4.0;
        let mut taps = [0f64; 12];
        for (i, t) in taps.iter_mut().enumerate() {
            let x = i as f64 - 5.0 - at;
            let w = 0.5 + 0.5 * (PI * x / 6.5).cos();
            *t = if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) * w };
        }
        let sum: f64 = taps.iter().sum();
        taps.map(|t| (t / sum) as f32)
    })
}

impl Heard {
    /// Listens to a sound from a moment to a moment of its file. Each frame of
    /// samples goes to `also` too, so that one reading is enough for all.
    pub fn of(sound: &mut Sound, from: f64, to: Option<f64>, mut also: impl FnMut(&[f32])) -> Self {
        let rate = f64::from(sound.reader.rate);
        let all = sound.reader.said.unwrap_or(0) as f64 / rate + sound.begins;
        let many = (to.unwrap_or(all).min(all.max(from)) - from).max(0.0);
        // An hour is looked at in wider steps than a word.
        let hop = STEP * (many / 720.0).ceil().max(1.0);
        let mut e = Ears::new(rate, hop, many);
        e.cut = [from > 0.0, to.is_some_and(|t| all <= sound.begins || t < all - 1e-3)];
        sound.each(from, to, |frame| {
            e.hear(frame);
            also(frame);
        });
        let mut out = e.finish();
        out.from = from;
        out
    }

    /// The same for samples that are already here: left and right.
    pub fn samples(rate: f64, both: &[[f32; 2]]) -> Self {
        let many = both.len() as f64 / rate;
        let mut e = Ears::new(rate, STEP * (many / 720.0).ceil().max(1.0), many);
        both.iter().for_each(|f| e.hear(f));
        e.finish()
    }

    /// Loudness of each window of so many tenths of a second, in LUFS.
    pub fn over(&self, tenths: usize) -> Vec<f64> {
        let n = tenths.min(self.weighed.len()).max(1);
        self.weighed.windows(n).map(|w| lufs(w.iter().sum::<f64>() / n as f64)).collect()
    }

    /// Loudness of the whole, as the ear hears it: quiet stretches do not
    /// count (EBU R 128). None for silence.
    pub fn loudness(&self) -> Option<f64> {
        let n = 4.min(self.weighed.len()).max(1);
        let blocks: Vec<f64> =
            self.weighed.windows(n).map(|w| w.iter().sum::<f64>() / n as f64).collect();
        let mean = |least: f64| {
            let (s, n) = blocks
                .iter()
                .filter(|b| lufs(**b) > least)
                .fold((0.0, 0), |(s, n), b| (s + b, n + 1));
            (n > 0).then(|| s / f64::from(n))
        };
        mean((lufs(mean(-70.0)?) - 10.0).max(-70.0)).map(lufs)
    }

    /// How far quiet and loud parts lie apart, in LU.
    pub fn range(&self) -> Option<f64> {
        if self.weighed.len() < 60 {
            return None;
        }
        let power: Vec<f64> =
            self.weighed.windows(30).map(|w| w.iter().sum::<f64>() / 30.0).collect();
        let heard: Vec<f64> = power.into_iter().filter(|p| lufs(*p) > -70.0).collect();
        let mean = heard.iter().sum::<f64>() / heard.len().max(1) as f64;
        let mut v: Vec<f64> =
            heard.into_iter().map(lufs).filter(|l| *l > lufs(mean) - 20.0).collect();
        v.sort_by(f64::total_cmp);
        let part = |k: f64| v[((v.len() - 1) as f64 * k).round() as usize];
        (v.len() > 1).then(|| part(0.95) - part(0.1))
    }

    /// Where something sounds: stretches parted by at least `gap` seconds in
    /// which nothing is louder than 50 dB under the peak or -60 dB.
    pub fn sounding(&self, gap: f64) -> Vec<[f64; 2]> {
        let least = ((self.peak * self.peak) * 1e-5).max(1e-6) as f32;
        let gap = (gap * 1000.0) as usize;
        let mut out: Vec<[usize; 2]> = Vec::new();
        for (i, f) in self.fine.iter().enumerate() {
            if f[0].abs().max(f[1].abs()).powi(2) < least {
                continue;
            }
            match out.last_mut() {
                Some(l) if i - l[1] <= gap => l[1] = i + 1,
                _ => out.push([i, i + 1]),
            }
        }
        out.into_iter().map(|s| s.map(|v| (v as f64 / 1000.0).min(self.seconds))).collect()
    }

    /// How much new sound begins at each step.
    pub fn news(&self) -> Vec<f64> {
        let top = self.bands.iter().flatten().copied().fold(0f32, f32::max).max(1e-9);
        let level = |p: f32| f64::from((p / top + 1e-6).log10()) + 6.0;
        let mut before = [0.0; BANDS];
        self.bands
            .iter()
            .map(|row| {
                let mut sum = 0.0;
                for (b, p) in before.iter_mut().zip(row) {
                    let l = level(*p);
                    sum += (l - *b).max(0.0);
                    *b = l;
                }
                sum / BANDS as f64
            })
            .collect()
    }

    /// The moments at which something begins, in seconds of the part, with
    /// how strongly, from 0 to 1.
    pub fn starts(&self) -> Vec<(f64, f64)> {
        let news = self.news();
        let top = news.iter().copied().fold(0.0, f64::max);
        if top < 0.03 {
            return Vec::new();
        }
        let steps = |s: f64| ((s / self.hop).round() as usize).max(1);
        let (wide, close) = (steps(0.4), steps(0.04));
        let mut out: Vec<(f64, f64)> = Vec::new();
        for i in 0..news.len() {
            let part = |r: usize| i.saturating_sub(r)..(i + r + 1).min(news.len());
            let most = news[part(close)].iter().copied().fold(0.0, f64::max);
            let mut near = news[part(wide)].to_vec();
            near.sort_by(f64::total_cmp);
            let usual = near[near.len() / 2];
            if news[i] < most || news[i] < usual * 2.0 + top * 0.12 || news[i] < 0.03 {
                continue;
            }
            let at = self.exactly(i as f64 * self.hop);
            // What ends hard does not begin: it is no louder than before.
            let near_end = i as f64 * self.hop > self.seconds - 0.03;
            if (at > self.seconds - 0.01 || near_end && !self.rises(at)) && self.seconds > 0.02 {
                continue;
            }
            if out.last().is_none_or(|o| at - o.0 > 0.045) {
                out.push((at, news[i] / top));
            }
        }
        out
    }

    /// Is it at least twice as loud after a moment as in the 40 thousandths of
    /// a second before?
    fn rises(&self, at: f64) -> bool {
        let k = ((at * 1000.0) as usize).min(self.fine.len());
        let (before, after) = self.fine.split_at(k);
        let mean =
            |f: &[[f32; 4]]| f.iter().map(|v| f64::from(v[2])).sum::<f64>() / f.len().max(1) as f64;
        mean(after) > 2.0 * mean(&before[k.saturating_sub(40)..])
    }

    /// The millisecond near a moment at which the quick part of the wave rises
    /// most.
    fn exactly(&self, at: f64) -> f64 {
        let n = self.fine.len() as i64;
        let i = (at * 1000.0) as i64;
        let level = |i: i64| -> f64 {
            let (a, b) = (i.clamp(0, n), (i + 6).clamp(0, n));
            let s: f64 = self.fine[a as usize..b as usize].iter().map(|f| f64::from(f[3])).sum();
            (s / 6.0 + 1e-10).log10()
        };
        let best = (i - 35..=i + 25)
            .max_by(|a, b| (level(*a) - level(a - 6)).total_cmp(&(level(*b) - level(b - 6))));
        best.unwrap_or(i).clamp(0, n) as f64 / 1000.0
    }

    /// How bright one hears it: the middle of its frequencies that half of it
    /// lies above and half below, by loudness, and the share of power under
    /// 150, 2000, 8000 Hz and above.
    pub fn brightness(&self) -> (f64, [f64; 4]) {
        let mut parts = [0.0; 4];
        for (i, p) in self.spectrum.iter().enumerate().skip(1) {
            let hz = i as f64 * self.each;
            parts[[150.0, 2000.0, 8000.0].iter().filter(|l| hz >= **l).count()] += p;
        }
        let all = parts.iter().sum::<f64>().max(NOTHING);
        let mut looks = self.middles.clone();
        looks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = looks.iter().map(|l| f64::from(l.1)).sum::<f64>() / 2.0;
        let mut sum = 0.0;
        let middle = looks.iter().find(|l| {
            sum += f64::from(l.1);
            sum >= half
        });
        (middle.map_or(0.0, |l| f64::from(l.0)), parts.map(|p| p / all))
    }

    /// The tones it is made of, strongest first.
    pub fn tones(&self, most: usize) -> Vec<Tone> {
        tones(&self.spectrum, &self.whole, self.each, most)
    }

    /// The level of its quietest tenths of a second: its noise, where there
    /// are pauses. Stretches without any sample but zero do not count.
    pub fn quiet(&self) -> Option<f64> {
        let tenth =
            |f: &[[f32; 4]]| f.iter().map(|v| f64::from(v[2])).sum::<f64>() / f.len() as f64;
        let mut v: Vec<f64> = self
            .fine
            .chunks(100)
            .filter(|f| f.len() > 50)
            .map(tenth)
            .filter(|p| *p > 1e-10)
            .collect();
        v.sort_by(f64::total_cmp);
        (v.len() > 9).then(|| v[v.len() / 20])
    }

    /// The hum of the mains: 50 or 60 Hz and its power, when it goes on
    /// beneath everything, with its overtones.
    pub fn hum(&self) -> Option<(f64, f64)> {
        let n = self.low.first()?.len();
        if self.low.len() < 8 {
            return None;
        }
        // What each frequency does not fall below for long.
        let still: Vec<f64> = (0..n)
            .map(|i| {
                let mut v: Vec<f32> = self.low.iter().map(|r| r[i]).collect();
                let k = v.len() / 10;
                f64::from(*v.select_nth_unstable_by(k, f32::total_cmp).1)
            })
            .collect();
        let found = tones(&still, &[], self.each, 20);
        let of = |hz: f64| {
            let own = |k: u32| {
                found
                    .iter()
                    .find(|t| (t.hz - hz * f64::from(k)).abs() < self.each * 0.35)
                    .map(|t| t.power)
            };
            let there: Vec<f64> = (1..=5).filter_map(own).collect();
            (there.len() > 1).then(|| (hz, there.iter().sum::<f64>()))
        };
        [50.0, 60.0]
            .into_iter()
            .filter_map(of)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|h| h.1 > 1e-9)
    }

    /// The frequency above which there is nothing more, when it ends there as
    /// if cut off, as MP3 does it, or a sound brought up from a lower rate.
    pub fn cut_off(&self) -> Option<f64> {
        let part = (200.0 / self.each).ceil() as usize;
        let v: Vec<f64> = self
            .spectrum
            .chunks(part)
            .map(|p| db(p.iter().sum::<f64>() / p.len() as f64))
            .collect();
        // Every sound ends at half its rate.
        let last = ((self.rate * 0.48 / self.each) as usize / part).min(v.len());
        let mut above = f64::MIN;
        let mut best = (30.0, None);
        for i in (4..last.saturating_sub(3)).rev() {
            above = v[i + 3].max(above);
            let falls = v[i - 4..i].iter().sum::<f64>() / 4.0 - above;
            if falls > best.0 {
                best = (falls, Some(i as f64 * part as f64 * self.each));
            }
        }
        best.1
    }

    /// Seconds in which a sound dies away by 60 dB when it stops, as a room
    /// lets it ring: the usual one of at least three.
    pub fn rings(&self) -> Option<f64> {
        // Five hundredths of a second at a time: what rings trembles.
        let v: Vec<f64> = self
            .close
            .windows(5)
            .map(|w| lufs(w.iter().map(|p| f64::from(*p)).sum::<f64>() / 5.0))
            .collect();
        let loud = self.loudness()? - 8.0;
        let mut all = Vec::new();
        let mut i = 5;
        while i + 5 < v.len() {
            if v[i] < loud || v[i - 5..i + 5].iter().any(|x| *x > v[i]) {
                i += 1;
                continue;
            }
            // Down from here for as long as nothing new begins.
            let (mut least, mut k) = (v[i], i + 1);
            let mut fell: [Option<usize>; 2] = [None; 2];
            while k < v.len() && v[k] < least + 4.0 && fell[1].is_none() {
                least = least.min(v[k]);
                for (f, by) in fell.iter_mut().zip([5.0, 25.0]) {
                    if f.is_none() && v[k] < v[i] - by {
                        *f = Some(k);
                    }
                }
                k += 1;
            }
            if let [Some(a), Some(b)] = fell {
                all.push((b - a).max(1) as f64 * 0.01 * 3.0);
            }
            i = k.max(i + 1);
        }
        all.sort_by(f64::total_cmp);
        (all.len() > 2).then(|| all[all.len() / 2])
    }

    /// How a band dies away after its loudest moment: seconds until it is 60
    /// dB quieter. None when it does not.
    pub fn fades(&self, hz: f64) -> Option<f64> {
        let i = ((hz / LOW).ln() / (HIGH / LOW).ln() * (BANDS - 1) as f64)
            .round()
            .clamp(0.0, (BANDS - 1) as f64) as usize;
        let row: Vec<f64> = self.bands.iter().map(|b| db(f64::from(b[i]))).collect();
        falls(&row, self.hop)
    }

    /// Power in a band of frequencies over time.
    pub fn along(&self, low: f64, high: f64) -> Vec<f64> {
        let of = |hz: f64| {
            ((hz / LOW).ln() / (HIGH / LOW).ln() * (BANDS - 1) as f64)
                .clamp(0.0, (BANDS - 1) as f64)
        };
        let (a, b) = (of(low).round() as usize, of(high).round() as usize);
        self.bands
            .iter()
            .map(|r| {
                r[a..=b.max(a)].iter().map(|v| f64::from(*v)).sum::<f64>()
                    / (b.max(a) - a + 1) as f64
            })
            .collect()
    }
}

/// Seconds a row of levels in dB needs to fall by 60 dB after its top, by the
/// slope of its first 30 dB.
pub fn falls(row: &[f64], hop: f64) -> Option<f64> {
    let top = (0..row.len()).max_by(|a, b| row[*a].total_cmp(&row[*b]))?;
    let end = (top..row.len()).find(|i| row[*i] < row[top] - 30.0).unwrap_or(row.len() - 1);
    let n = end - top;
    if n < 2 || row[top] - row[end] < 6.0 {
        return None;
    }
    // A straight line through these points.
    let (mx, my) = (n as f64 / 2.0, row[top..=end].iter().sum::<f64>() / (n + 1) as f64);
    let (mut xy, mut xx) = (0.0, 0.0);
    for (k, v) in row[top..=end].iter().enumerate() {
        let x = k as f64 - mx;
        (xy, xx) = (xy + x * (v - my), xx + x * x);
    }
    let slope = xy / xx.max(1e-9) / hop;
    (slope < -0.1).then(|| -60.0 / slope)
}

pub const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// A tone in a sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub hz: f64,
    /// Level against the strongest.
    pub db: f64,
    pub power: f64,
}

/// Half tones above C-1, as MIDI counts them, with a rest.
pub fn note_of(hz: f64) -> f64 {
    69.0 + 12.0 * (hz.max(1e-3) / 440.0).log2()
}

/// The frequency of a note as MIDI counts them.
pub fn note_hz(note: i32) -> f64 {
    440.0 * 2f64.powf(f64::from(note - 69) / 12.0)
}

/// `A4`.
pub fn note_word(note: i32) -> String {
    format!("{}{}", NAMES[note.rem_euclid(12) as usize], note.div_euclid(12) - 1)
}

/// `A4`, `A4 +12` (hundredths of a half tone).
pub fn note_name(hz: f64) -> String {
    let n = note_of(hz);
    let whole = n.round();
    let off = ((n - whole) * 100.0).round() as i32;
    let name = note_word(whole as i32);
    if off.abs() < 3 { name } else { format!("{name} {off:+}") }
}

impl Tone {
    pub fn note(&self) -> i32 {
        note_of(self.hz).round() as i32
    }
}

/// How far from its middle step the top of three lies, and its power there. A
/// tone that goes on evenly is as sharp as the window makes it, and these three
/// say both exactly; a wider top is a curve through three points in dB.
fn top_of(three: [f64; 3]) -> (f64, f64) {
    let [a, b, c] = three.map(|v| v.max(1e-30).sqrt());
    let even = (2.0 * (c - a) / (a + 2.0 * b + c)).clamp(-0.5, 0.5);
    let lost = if even.abs() < 1e-6 { 1.0 } else { (PI * even).sin() / (PI * even) };
    let even_power = three[1] * ((1.0 - even * even) / lost).powi(2);
    let [a, b, c] = [a, b, c].map(|v| 2.0 * v.ln());
    let bend = (a - 2.0 * b + c).min(-1e-9);
    let curve = ((a - c) / (2.0 * bend)).clamp(-0.5, 0.5);
    let curve_power = (b - (a - c) * curve / 4.0).exp();
    let sharpest = 2.0 * ((1.0 - even * even) / (4.0 - even * even)).ln();
    let how = ((bend / sharpest - 0.75) * 5.0).clamp(0.0, 1.0);
    let mix = |a: f64, b: f64| a * how + b * (1.0 - how);
    (mix(even, curve), mix(even_power, curve_power))
}

/// Tones stand out of the noise beside them as sharp tops. `whole` is the part
/// of the spectrum that shows them sharpest, where there is one.
fn tones(spectrum: &[f64], whole: &[f64], each: f64, most: usize) -> Vec<Tone> {
    let n = spectrum.len();
    let top = spectrum.iter().skip(2).copied().fold(0.0, f64::max);
    if top < NOTHING || n < 16 {
        return Vec::new();
    }
    let mut out: Vec<Tone> = Vec::new();
    let mut near = Vec::new();
    for i in 3..n - 3 {
        let p = spectrum[i];
        if p < top * 10f64.powf(-5.0) || p < spectrum[i - 1] || p <= spectrum[i + 1] {
            continue;
        }
        let wide = (i / 12).clamp(8, 200);
        near.clear();
        near.extend(
            (i.saturating_sub(wide)..(i + wide + 1).min(n))
                .filter(|k| k.abs_diff(i) > 3)
                .map(|k| spectrum[k]),
        );
        near.sort_by(f64::total_cmp);
        let ground = near.get(near.len() / 2).copied().unwrap_or(0.0);
        if p < ground * 12.0 {
            continue;
        }
        let (mut off, power) = top_of([spectrum[i - 1], p, spectrum[i + 1]]);
        if let Some(&[a, b, c]) = whole.get(i - 1..i + 2)
            && b > p * 0.3
            && b >= a.max(c) * 0.99
        {
            off = top_of([a, b, c]).0;
        }
        out.push(Tone { hz: (i as f64 + off) * each, db: 0.0, power });
    }
    out.sort_by(|a, b| b.power.total_cmp(&a.power));
    out.truncate(most);
    let first = out.first().map_or(1.0, |t| t.power);
    out.iter_mut().for_each(|t| t.db = db(t.power / first));
    out
}

pub fn lufs(power: f64) -> f64 {
    -0.691 + db(power)
}

/// A wave that stays where it is: at which height, for how many samples, how
/// it came there, and how much it still moves.
#[derive(Debug, Clone, Copy, Default)]
struct Stuck {
    at: f32,
    many: usize,
    came: f32,
    moves: f32,
}

/// A leap of the wave: is it a click? How rough the wave was before it, and
/// the sum of how rough it is after it.
#[derive(Debug, Clone, Copy)]
struct Wait {
    begin: u64,
    channel: usize,
    before: f32,
    sum: f32,
    n: u32,
}

impl Wait {
    fn is_click(&self) -> bool {
        self.n > 0 && self.sum / (self.n as f32) < 2.0 * self.before + 1e-4
    }
}

/// Listens sample by sample.
struct Ears {
    out: Heard,
    ear: Vec<[Biquad; 2]>,
    /// The sum of all samples.
    middle: f64,
    /// Power as the ear weighs it, in this tenth of a second.
    sum: f64,
    held: usize,
    tenth: usize,
    /// The same in this hundredth.
    near: f64,
    near_held: usize,
    /// The present millisecond.
    now: [f32; 2],
    power: [f64; 2],
    n: usize,
    count: u64,
    /// The last twelve samples of each channel, for the wave between them.
    last: Vec<[f32; 12]>,
    taps: [[f32; 12]; 3],
    stuck: Vec<Stuck>,
    /// The usual bend of the wave, for each channel, and what it was at the
    /// end of each of the last eight thousandths of a second.
    bend: Vec<f32>,
    calm: Vec<[f32; 8]>,
    waits: Vec<Wait>,
    mono: Vec<f32>,
    /// The first sample of `mono`, counted from half a window before the sound.
    begins: usize,
    rows: usize,
    fft: Fft,
    shape: Vec<f32>,
    long: Fft,
    long_shape: Vec<f32>,
    looks: usize,
    looked: usize,
    every: usize,
    map: Vec<(usize, usize, f32)>,
    /// Is the beginning, is the end a cut made for this look only?
    cut: [bool; 2],
}

impl Ears {
    /// Follows each leap for a hundredth of a second. After a click the wave
    /// is as smooth as before; where a drum begins it is far rougher.
    fn judge(&mut self, channel: usize, bent: f32) {
        let (from, to) = ((self.out.rate * 0.002) as u64, (self.out.rate * 0.012) as u64);
        let mut heard = Vec::new();
        self.waits.retain_mut(|w| {
            let age = self.count - w.begin;
            if w.channel != channel || age < from {
                return true;
            }
            (w.sum, w.n) = (w.sum + bent, w.n + 1);
            if age >= to && w.is_click() {
                heard.push(w.begin);
            }
            age < to
        });
        heard.into_iter().for_each(|b| self.click(b));
    }

    fn click(&mut self, begin: u64) {
        let at = begin as f64 / self.out.rate;
        let far = |l: &f64| (at - l).abs() > 0.02;
        if at > 0.002 && self.out.leaps.len() < 200 && self.out.leaps.iter().all(far) {
            self.out.leaps.push(at);
        }
    }

    fn new(rate: f64, hop: f64, many: f64) -> Self {
        // About 43 thousandths of a second, whatever the rate.
        let n = (rate * 0.036).max(64.0) as usize;
        let n = n.next_power_of_two();
        let each = rate / n as f64;
        let map = (0..BANDS)
            .map(|i| {
                let (lo, hi) = (band(i as f64 - 0.5) / each, band(i as f64 + 0.5) / each);
                if hi - lo < 1.0 {
                    let at = (band(i as f64) / each).min(n as f64 / 2.0 - 1.001);
                    (at as usize, 0, at.fract() as f32)
                } else {
                    // Rows above half the rate show its last frequency.
                    let (last, from) = (n / 2, (lo.ceil() as usize).min(n / 2));
                    (from, (hi.floor() as usize).clamp(from, last), 0.0)
                }
            })
            .collect();
        // Long looks overlap by half; an hour needs only some of them.
        let looks = many * rate / (LOOK / 2) as f64;
        Self {
            out: Heard { rate, hop, each: rate / LOOK as f64, ..Heard::default() },
            ear: Vec::new(),
            middle: 0.0,
            sum: 0.0,
            held: 0,
            tenth: (rate / 10.0).round() as usize,
            near: 0.0,
            near_held: 0,
            now: [f32::MAX, f32::MIN],
            power: [0.0; 2],
            n: 0,
            count: 0,
            last: Vec::new(),
            taps: between(),
            stuck: Vec::new(),
            bend: Vec::new(),
            calm: Vec::new(),
            waits: Vec::new(),
            mono: vec![0.0; LOOK / 2],
            begins: 0,
            rows: 0,
            cut: [false; 2],
            shape: window(n),
            fft: Fft::new(n),
            long_shape: window(LOOK),
            long: Fft::new(LOOK),
            looks: 0,
            looked: 0,
            every: ((looks / 2400.0).ceil() as usize).max(1),
            map,
        }
    }

    fn hear(&mut self, frame: &[f32]) {
        let n = frame.len().clamp(1, 8);
        if self.ear.is_empty() {
            self.ear = vec![Biquad::ear(self.out.rate); n];
            (self.last, self.stuck, self.bend) =
                (vec![[0.0; 12]; n], vec![Stuck::default(); n], vec![0.0; n]);
            self.calm = vec![[0.0; 8]; n];
            self.out.channels = n;
        }
        let at = self.count as f64 / self.out.rate;
        let (mut mono, mut flat) = (0.0, false);
        for c in 0..n {
            let x = if frame[c].is_finite() { frame[c] } else { 0.0 };
            mono += x / n as f32;
            let [a, b] = &mut self.ear[c];
            let y = b.step(a.step(f64::from(x)));
            self.sum += y * y;
            self.near += y * y;
            self.now = [self.now[0].min(x), self.now[1].max(x)];
            self.out.peak = self.out.peak.max(f64::from(x.abs()));
            // The exact wave is only worth its work where it is high.
            let l = &mut self.last[c];
            l.rotate_left(1);
            l[11] = x;
            let change = l[11] - l[10];
            self.power[0] += f64::from(x * x) / n as f64;
            self.power[1] += f64::from(change * change) / n as f64;
            let high = l[5].abs().max(l[6].abs());
            if f64::from(high) > self.out.true_peak * 0.7 {
                let most = self
                    .taps
                    .iter()
                    .map(|t| t.iter().zip(l.iter()).map(|(t, v)| t * v).sum::<f32>().abs());
                self.out.true_peak = self.out.true_peak.max(f64::from(most.fold(high, f32::max)));
            }
            // Samples that stay alike at the top were cut off there, when the
            // wave came straight up to it; one that slows down has its top.
            let s = &mut self.stuck[c];
            if x.abs() > 0.3 && (x - s.at).abs() < 2e-4 {
                (s.many, s.moves) = (s.many + 1, s.moves.max(change.abs()));
            } else {
                let straight = s.came.min(change.abs());
                flat |= s.many >= 2
                    && straight > 10.0 * s.moves.max(3.1e-5)
                    && f64::from(s.at.abs()) > self.out.peak * 0.97;
                *s = Stuck { at: x, many: 0, came: change.abs(), moves: 0.0 };
            }
            // A leap goes on neither before nor after; a sound that starts hard
            // goes on.
            let step = [l[9] - l[8], l[10] - l[9], l[11] - l[10]];
            let bent = (step[1] - step[0]).abs();
            let alone = bent.min((step[1] - step[2]).abs());
            if !self.waits.is_empty() {
                self.judge(c, bent);
            }
            if step[1].abs() > 0.06
                && alone > 0.06
                && alone > self.bend[c] * 14.0
                && self.waits.len() < 64
            {
                // A drum may have begun a moment ago.
                let before = self.calm[c].iter().copied().fold(self.bend[c], f32::min);
                self.waits.push(Wait { begin: self.count, channel: c, before, sum: 0.0, n: 0 });
            }
            self.bend[c] = self.bend[c] * 0.997 + bent * 0.003;
        }
        self.middle += f64::from(mono);
        if flat {
            self.out.flat_count += 1;
            if self.out.flat.len() < 40 {
                self.out.flat.push(at);
            }
        }
        let (l, r) = (f64::from(frame[0]), f64::from(frame[n.min(2) - 1]));
        let s = &mut self.out.sides;
        *s = [s[0] + l * l, s[1] + r * r, s[2] + l * r];
        self.held += 1;
        if self.held == self.tenth {
            self.out.weighed.push(self.sum / self.held as f64);
            (self.sum, self.held) = (0.0, 0);
        }
        self.n += 1;
        self.count += 1;
        self.near_held += 1;
        if self.count as f64 * 100.0 / self.out.rate >= (self.out.close.len() + 1) as f64 {
            self.out.close.push((self.near / self.near_held as f64) as f32);
            (self.near, self.near_held) = (0.0, 0);
        }
        if self.count as f64 * 1000.0 / self.out.rate >= (self.out.fine.len() + 1) as f64 {
            self.end_of_millisecond();
        }
        self.mono.push(mono);
        if self.mono.len() > 1 << 17 {
            self.look(false);
        }
    }

    fn end_of_millisecond(&mut self) {
        if self.n > 0 {
            let [own, quick] = self.power.map(|p| (p / self.n as f64) as f32);
            self.out.fine.push([self.now[0], self.now[1], own, quick]);
            for (c, b) in self.calm.iter_mut().zip(&self.bend) {
                c.rotate_left(1);
                c[7] = *b;
            }
        }
        (self.now, self.power, self.n) = ([f32::MAX, f32::MIN], [0.0; 2], 0);
    }

    /// The samples of a long look. A cut made for this look only is made soft
    /// in it: a hard edge would sound of every frequency there is.
    fn long_look(&self, at: usize, last: bool) -> Vec<f32> {
        let from = at - self.begins;
        let mut v = self.mono.get(from..from + LOOK).map_or(vec![0.0; LOOK], <[f32]>::to_vec);
        let (soft, count) = ((self.out.rate * 0.005) as usize, self.count as usize);
        if count < soft * 4 {
            return v;
        }
        for k in 0..soft {
            let by = (0.5 - 0.5 * (PI * (k as f64 + 0.5) / soft as f64).cos()) as f32;
            let begin = self.cut[0].then_some(LOOK / 2 + k);
            let end = (self.cut[1] && last).then_some(LOOK / 2 + count - 1 - k);
            for i in [begin, end].into_iter().flatten() {
                if let Some(s) = i.checked_sub(at).and_then(|i| v.get_mut(i)) {
                    *s *= by;
                }
            }
        }
        v
    }

    /// Adds what a long look has found to the whole.
    fn add(&mut self, power: &[f32], at: usize) {
        let out = &mut self.out;
        let all: f64 = power.iter().map(|p| f64::from(*p)).sum();
        out.low.push(power[..((HUMS / out.each) as usize + 2).min(power.len())].to_vec());
        if all < 1e-9 {
            return;
        }
        self.looked += 1;
        for ((s, e), p) in out.spectrum.iter_mut().zip(&mut out.even).zip(power) {
            *s += f64::from(*p);
            *e += f64::from(*p) / all;
        }
        if at >= LOOK / 2 && at + LOOK / 2 <= self.count as usize {
            out.whole.iter_mut().zip(power).for_each(|(s, p)| *s += f64::from(*p));
        }
        // By amplitude: quiet high parts are heard clearly. What lies 90 dB
        // under its strongest tone is not heard beside it.
        let least = power.iter().skip(1).copied().fold(0.0, f32::max) * 1e-9;
        let (mut sum, mut middle) = (0.0, 0.0);
        for (i, p) in power.iter().enumerate().skip(1).filter(|(_, p)| **p > least) {
            let p = f64::from(*p).sqrt();
            (sum, middle) = (sum + p, middle + p * i as f64);
        }
        if sum > 0.0 {
            out.middles.push(((middle / sum * out.each) as f32, all.sqrt() as f32));
        }
    }

    /// Looks at the frequencies of what has come so far.
    fn look(&mut self, last: bool) {
        // Time 0 lies half a long look behind the first sample kept.
        const LEAD: usize = LOOK / 2;
        let end = self.begins + self.mono.len();
        let most = (self.count as f64 / self.out.rate / self.out.hop).ceil() as usize;
        let n = self.fft.len();
        let place = |row: usize| {
            (row as f64 * self.out.hop * self.out.rate).round() as usize + LEAD - n / 2
        };
        let mut two: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
        while if last { self.rows < most } else { place(self.rows + 1) + n <= end } {
            let (a, b) = (place(self.rows) - self.begins, place(self.rows + 1) - self.begins);
            let of = |at: usize| self.mono.get(at..at + n);
            let nothing = vec![0.0; n];
            let (a, b) = (of(a).unwrap_or(&nothing), of(b).unwrap_or(&nothing));
            self.fft.powers(a, b, &self.shape, &mut two);
            for power in two.iter().take(if last { most - self.rows } else { 2 }) {
                let mut row = [0f32; BANDS];
                for (o, (from, to, part)) in row.iter_mut().zip(&self.map) {
                    *o = if *to == 0 {
                        power[*from] * (1.0 - part) + power[from + 1] * part
                    } else {
                        power[*from..=*to].iter().copied().fold(0.0, f32::max)
                    };
                }
                self.out.bands.push(row);
            }
            self.rows = self.out.bands.len();
        }
        // The long looks, two at once.
        let every = self.every;
        let place = |look: usize| look * (LOOK / 2) * every;
        while place(self.looks + 1) + LOOK <= end || (last && place(self.looks) + LOOK / 2 < end) {
            let at = [place(self.looks), place(self.looks + 1)];
            let [a, b] = at.map(|at| self.long_look(at, last));
            self.long.powers(&a, &b, &self.long_shape, &mut two);
            let out = &mut self.out;
            [&mut out.spectrum, &mut out.even, &mut out.whole]
                .into_iter()
                .for_each(|s| s.resize(LOOK / 2 + 1, 0.0));
            two.iter().zip(at).for_each(|(power, at)| self.add(power, at));
            self.looks += 2;
        }
        let keep = place(self.looks)
            .min((self.rows as f64 * self.out.hop * self.out.rate) as usize + LEAD - n / 2);
        let drop = keep.saturating_sub(self.begins).min(self.mono.len());
        self.mono.drain(..drop);
        self.begins += drop;
    }

    fn finish(mut self) -> Heard {
        self.out.seconds = self.count as f64 / self.out.rate;
        self.end_of_millisecond();
        if self.held > 0 {
            // A short sound is as loud as what there is of it.
            if self.out.weighed.is_empty() || self.held * 2 > self.tenth {
                self.out.weighed.push(self.sum / self.held as f64);
            }
        }
        self.mono.resize(self.mono.len() + LOOK * 2, 0.0);
        self.look(true);
        let late: Vec<u64> = self.waits.drain(..).filter(Wait::is_click).map(|w| w.begin).collect();
        late.into_iter().for_each(|b| self.click(b));
        self.out.leaps.sort_by(f64::total_cmp);
        let n = self.count.max(1) as f64;
        self.out.sides = self.out.sides.map(|s| s / n);
        self.out.offset = self.middle / n;
        let looks = self.looked.max(1) as f64;
        self.out.spectrum.iter_mut().chain(&mut self.out.whole).for_each(|p| *p /= looks);
        if self.near_held > 0 {
            self.out.close.push((self.near / self.near_held as f64) as f32);
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(seconds: f64, f: impl Fn(f64) -> f64) -> Heard {
        let v: Vec<[f32; 2]> =
            (0..(seconds * 48000.0) as usize).map(|i| [f(i as f64 / 48000.0) as f32; 2]).collect();
        Heard::samples(48000.0, &v)
    }

    fn sine(t: f64, hz: f64) -> f64 {
        (TAU * hz * t).sin()
    }

    #[test]
    fn a_tone_has_its_frequency_and_loudness() {
        for hz in [27.5, 55.0, 440.0, 441.7, 1234.5, 9876.5] {
            let h = made(2.0, |t| sine(t, hz) * 0.5);
            let tones = h.tones(3);
            assert!((tones[0].hz - hz).abs() < 0.005, "{hz}: {:?}", tones[0]);
            assert!(tones.len() == 1 || tones[1].db < -55.0, "one tone only: {tones:?}");
            // That it begins and ends hard makes it no brighter, and nothing
            // begins at its end.
            let middle = h.brightness().0;
            assert!((middle - hz).abs() < 0.5, "{hz}: {middle}");
            assert!(h.starts().iter().all(|s| s.0 < 0.01), "{hz}: {:?}", h.starts());
            // Its row in the picture is the brightest.
            let row = &h.bands[100];
            let best = (0..BANDS).max_by(|a, b| row[*a].total_cmp(&row[*b])).unwrap();
            assert!(
                (band(best as f64) / hz).log2().abs() < if hz < 200.0 { 0.35 } else { 0.06 },
                "{hz}: {}",
                band(best as f64)
            );
        }
        // 1 kHz at -23 dB in both ears is -23 LUFS (EBU Tech 3341, test 1).
        let h = made(6.0, |t| sine(t, 1000.0) * 10f64.powf(-23.0 / 20.0));
        assert!((h.loudness().unwrap() + 23.0).abs() < 0.1, "{:?}", h.loudness());
        // Quiet stretches do not count (test 3): -36, -23, -36.
        let level = |t: f64| if (2.0..14.0).contains(&t) { -23.0 } else { -36.0 };
        let h = made(16.0, |t| sine(t, 1000.0) * 10f64.powf(level(t) / 20.0));
        assert!((h.loudness().unwrap() + 23.0).abs() < 0.1, "{:?}", h.loudness());
    }

    #[test]
    fn peaks_between_samples_are_seen() {
        // A quarter of the rate, half a step off: no sample is at the top.
        let h = made(0.5, |t| (TAU * 12000.0 * t + PI / 4.0).sin() * 0.5);
        assert!((h.peak - 0.3536).abs() < 0.001, "{}", h.peak);
        assert!((h.true_peak - 0.5).abs() < 0.02, "{}", h.true_peak);
        let h = made(0.5, |t| (sine(t, 300.0) * 1.4).clamp(-0.9, 0.9));
        assert!(h.flat_count > 250, "each top is cut off: {}", h.flat_count);
        assert_eq!(made(0.5, |t| sine(t, 300.0) * 0.9).flat_count, 0);
    }

    #[test]
    fn beginnings_and_joins_are_found() {
        // A tick every half second, 120 in a minute, from 0.25 s on.
        let tick = |t: f64| {
            let on = (t - 0.25).rem_euclid(0.5);
            if t < 0.25 { 0.0 } else { sine(on, 900.0) * (-on * 60.0).exp() * 0.6 }
        };
        let h = made(12.0, tick);
        let starts = h.starts();
        assert_eq!(starts.len(), 24, "{starts:?}");
        for (i, (at, _)) in starts.iter().enumerate() {
            let want = 0.25 + i as f64 * 0.5;
            assert!((at - want).abs() < 0.004, "{at} should be {want}");
        }
        assert!(h.leaps.is_empty(), "{:?}", h.leaps);
        // The tone breaks off and goes on elsewhere at 1.0 s.
        let h =
            made(
                2.0,
                |t| if t < 1.0 { sine(t, 200.0) * 0.5 } else { sine(t + 0.00125, 200.0) * 0.5 },
            );
        assert_eq!(h.leaps.len(), 1, "{:?}", h.leaps);
        assert!((h.leaps[0] - 1.0).abs() < 0.001);
        // Noise is made of no tones.
        let mut seed = 9u32;
        let v: Vec<[f32; 2]> = (0..48000 * 8)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                [(seed as f32 / u32::MAX as f32 - 0.5) * 0.4; 2]
            })
            .collect();
        let h = Heard::samples(48000.0, &v);
        assert!(h.tones(5).is_empty(), "{:?}", h.tones(5));
    }

    #[test]
    fn a_bell_has_its_fading_and_a_tone_its_name() {
        // 60 dB in 0.8 seconds.
        let h = made(1.5, |t| sine(t, 1500.0) * 0.8 * 10f64.powf(-3.0 * t / 0.8));
        assert!((h.fades(1500.0).unwrap() - 0.8).abs() < 0.05, "{:?}", h.fades(1500.0));
        assert_eq!(note_name(440.0), "A4");
        assert_eq!(note_name(446.0), "A4 +23");
        assert_eq!(note_name(261.63), "C4");
    }

    #[test]
    fn every_rate_is_heard() {
        for rate in [8000.0, 11_025.0, 16_000.0, 22_050.0, 32_000.0, 44_100.0, 96_000.0] {
            let v: Vec<[f32; 2]> = (0..rate as usize)
                .map(|i| [(sine(i as f64 / rate, 1000.0) * 0.5) as f32; 2])
                .collect();
            let h = Heard::samples(rate, &v);
            assert!((h.tones(1)[0].hz - 1000.0).abs() < 1.0, "{rate}: {:?}", h.tones(1));
            assert!((h.loudness().unwrap() + 6.0).abs() < 0.15, "{rate}: {:?}", h.loudness());
            let row = &h.bands[50];
            let best = (0..BANDS).max_by(|a, b| row[*a].total_cmp(&row[*b])).unwrap();
            assert!(
                (band(best as f64) / 1000.0).log2().abs() < 0.06,
                "{rate}: {}",
                band(best as f64)
            );
        }
    }

    #[test]
    fn a_click_is_no_drum() {
        // A tone with one sample beside its way, then with a hard hit: noise
        // that begins at once and dies away.
        let mut seed = 5u32;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0
        };
        let hits = [0.5, 1.1, 1.7];
        let v: Vec<[f32; 2]> = (0..48_000 * 5 / 2)
            .map(|i| {
                let t = f64::from(i) / 48000.0;
                let hit: f64 = hits
                    .iter()
                    .filter(|h| t >= **h)
                    .map(|h| (-(t - h) * 90.0).exp() * 0.5)
                    .sum::<f64>()
                    * noise();
                let click = if i == 48_000 * 2 { 0.3 } else { 0.0 };
                [(sine(t, 220.0) * 0.3 + hit + click) as f32; 2]
            })
            .collect();
        let h = Heard::samples(48000.0, &v);
        assert_eq!(h.leaps.len(), 1, "{:?}", h.leaps);
        assert!((h.leaps[0] - 2.0).abs() < 0.0005, "{:?}", h.leaps);
    }

    #[test]
    fn hum_noise_and_the_ring_of_a_room_are_measured() {
        let mut seed = 11u32;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0
        };
        // Tones of half a second with pauses; the room lets them ring.
        let ring = 0.8;
        let level = |t: f64| {
            let t = t.rem_euclid(1.5);
            if t < 0.5 { 1.0 } else { 10f64.powf(-3.0 * (t - 0.5) / ring) }
        };
        let mut make = |hum: f64, hiss: f64| -> Heard {
            let v: Vec<[f32; 2]> = (0..48_000 * 12)
                .map(|i| {
                    let t = f64::from(i) / 48000.0;
                    let own =
                        (1..12).map(|k| sine(t, 170.0 * f64::from(k)) / f64::from(k)).sum::<f64>()
                            * 0.2
                            * level(t);
                    let hums = (sine(t, 50.0) + 0.6 * sine(t, 100.0) + 0.3 * sine(t, 150.0)) * hum;
                    [(own + hums + noise() * hiss) as f32; 2]
                })
                .collect();
            Heard::samples(48000.0, &v)
        };
        let clean = make(0.0, 1e-4);
        assert!((clean.rings().unwrap() - ring).abs() < 0.08, "{:?}", clean.rings());
        assert_eq!(clean.hum(), None);
        assert!(clean.offset.abs() < 1e-3);
        let hums = make(0.004, 1e-4);
        let (hz, power) = hums.hum().unwrap();
        // 0.004 high: half of its square, and its overtones.
        assert!(
            hz == 50.0 && (db(power) - db(0.004f64.powi(2) / 2.0 * 1.45)).abs() < 1.5,
            "{hz} {}",
            db(power)
        );
        // Noise 0.01 high to each side has a power of a third of its square.
        let hiss = make(0.0, 0.01);
        assert!(
            (db(hiss.quiet().unwrap()) - db(1e-4 / 3.0)).abs() < 1.0,
            "{}",
            db(hiss.quiet().unwrap())
        );
    }

    #[test]
    fn the_end_of_the_frequencies_is_found() {
        // Tones up to 11 kHz, and up to the top.
        let of = |top: u32| {
            made(2.0, |t| {
                (1..top)
                    .map(|k| sine(t + f64::from(k * k) * 0.13, 97.0 * f64::from(k)))
                    .sum::<f64>()
                    * 0.02
            })
        };
        let cut = of(114).cut_off().unwrap();
        assert!((cut - 11_000.0).abs() < 300.0, "{cut}");
        assert_eq!(of(240).cut_off(), None);
    }

    #[test]
    fn long_and_short_sounds_are_heard_whole() {
        for seconds in [0.003, 0.05, 0.4, 3.217] {
            let h = made(seconds, |t| sine(t, 700.0) * 0.4);
            assert!((h.seconds - seconds).abs() < 1e-4);
            assert_eq!(h.bands.len(), (h.seconds / STEP - 1e-9).ceil() as usize, "{seconds}");
            assert!(
                h.fine.len().abs_diff((seconds * 1000.0).round() as usize) <= 1,
                "{}",
                h.fine.len()
            );
            assert!(h.loudness().is_some() && h.bands.iter().all(|r| r[60] > 0.0), "{seconds}");
        }
        assert_eq!(made(1.0, |_| 0.0).loudness(), None);
        assert!(made(1.0, |_| 0.0).sounding(0.2).is_empty());
        let h = made(3.0, |t| if (1.0..1.5).contains(&t) { sine(t, 700.0) } else { 0.0 });
        assert_eq!(h.sounding(0.2), [[1.0, 1.5]]);
    }
}
