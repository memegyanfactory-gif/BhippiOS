//! What a sound is like, as numbers: how loud the ear hears it, its peaks,
//! which frequencies it has at which moment, where things begin, its beat, its
//! key, what it is made of. Read once from beginning to end, so a film of an
//! hour needs no more memory than its measurements.

use std::f64::consts::{PI, TAU};

use crate::decode::Sound;

/// Steps of the frequency picture: 100 a second.
pub const STEP: f64 = 0.01;
/// Rows of the frequency picture, in equal ratios from [`LOW`] to [`HIGH`].
pub const BANDS: usize = 128;
pub const LOW: f64 = 30.0;
pub const HIGH: f64 = 20_000.0;
/// The notes a sound is read into: seven octaves from C1 on.
pub const NOTES: usize = 84;
pub const NOTE_ONE: i32 = 24;
/// Samples of one long look, for exact frequencies.
const LOOK: usize = 8192;
/// What counts as silence.
const NOTHING: f64 = 1e-12;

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
            [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
            [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        );
        let k = (PI * 38.13547087602444 / rate).tan();
        let q = 0.5003270373238773;
        let a0 = 1.0 + k / q + k * k;
        let high = Self::new([1.0, -2.0, 1.0], [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0]);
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
    /// Power of each note from C1 (see [`NOTE_ONE`]), for every `notes_hop`
    /// seconds.
    pub notes: Vec<[f32; NOTES]>,
    pub notes_hop: f64,
    /// For each millisecond: lowest and highest sample, and power.
    pub fine: Vec<[f32; 3]>,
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
    /// Power left, right, and of both together.
    pub sides: [f64; 3],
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
        let begins = sound.begins;
        let reader = &mut sound.reader;
        let rate = f64::from(reader.rate);
        let first = ((from - begins).max(0.0) * rate).round() as u64;
        let last = to.map(|t| ((t - begins).max(0.0) * rate).round() as u64);
        let said = reader.said.unwrap_or(0);
        let mut at = 0u64;
        // Far ahead: go there rather than read all of it.
        if first as f64 > rate * 5.0 {
            at = reader.seek(first).unwrap_or(0);
        }
        let many = last.unwrap_or(said.max(first)).saturating_sub(first) as f64 / rate;
        // An hour is looked at in wider steps than a word.
        let hop = STEP * (many / 720.0).ceil().max(1.0);
        let mut e = Ears::new(rate, hop, many);
        'all: while let Some((samples, n)) = reader.next() {
            for frame in samples.chunks_exact(n) {
                if last.is_some_and(|l| at >= l) {
                    break 'all;
                }
                if at >= first {
                    e.hear(frame);
                    also(frame);
                }
                at += 1;
            }
        }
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
        let blocks: Vec<f64> = self.weighed.windows(n).map(|w| w.iter().sum::<f64>() / n as f64).collect();
        let mean = |least: f64| {
            let (s, n) = blocks.iter().filter(|b| lufs(**b) > least).fold((0.0, 0), |(s, n), b| (s + b, n + 1));
            (n > 0).then(|| s / f64::from(n))
        };
        mean((lufs(mean(-70.0)?) - 10.0).max(-70.0)).map(lufs)
    }

    /// How far quiet and loud parts lie apart, in LU.
    pub fn range(&self) -> Option<f64> {
        if self.weighed.len() < 60 {
            return None;
        }
        let power: Vec<f64> = self.weighed.windows(30).map(|w| w.iter().sum::<f64>() / 30.0).collect();
        let heard: Vec<f64> = power.into_iter().filter(|p| lufs(*p) > -70.0).collect();
        let mean = heard.iter().sum::<f64>() / heard.len().max(1) as f64;
        let mut v: Vec<f64> = heard.into_iter().map(lufs).filter(|l| *l > lufs(mean) - 20.0).collect();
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
            if out.last().is_none_or(|o| at - o.0 > 0.045) {
                out.push((at, news[i] / top));
            }
        }
        out
    }

    /// The millisecond near a moment at which the level rises most.
    fn exactly(&self, at: f64) -> f64 {
        let n = self.fine.len() as i64;
        let i = (at * 1000.0) as i64;
        let level = |i: i64| -> f64 {
            let (a, b) = (i.clamp(0, n), (i + 6).clamp(0, n));
            let s: f64 = self.fine[a as usize..b as usize].iter().map(|f| f64::from(f[2])).sum();
            (s / 6.0 + 1e-9).log10()
        };
        let best = (i - 35..=i + 25).max_by(|a, b| (level(*a) - level(a - 6)).total_cmp(&(level(*b) - level(b - 6))));
        best.unwrap_or(i).clamp(0, n) as f64 / 1000.0
    }

    /// Beats in a minute, how steady they are (0 to 1), and the first beat.
    pub fn tempo(&self) -> Option<(f64, f64, f64)> {
        if self.seconds < 4.0 {
            return None;
        }
        let news = self.news();
        let wide = (0.5 / self.hop) as usize;
        // What stands out from its surroundings.
        let mut sums = vec![0.0];
        for v in &news {
            sums.push(sums[sums.len() - 1] + v);
        }
        let v: Vec<f64> = (0..news.len())
            .map(|i| {
                let (a, b) = (i.saturating_sub(wide), (i + wide + 1).min(news.len()));
                (news[i] - (sums[b] - sums[a]) / (b - a) as f64).max(0.0)
            })
            .collect();
        let own = v.iter().map(|x| x * x).sum::<f64>();
        if own < 1e-6 {
            return None;
        }
        // How well it lies on itself, moved by a time.
        let again = |lag: f64| -> f64 {
            let (whole, part) = (lag.floor() as usize, lag.fract());
            let sum: f64 = (0..v.len().saturating_sub(whole + 1))
                .map(|i| v[i] * (v[i + whole] * (1.0 - part) + v[i + whole + 1] * part))
                .sum();
            sum / own * v.len() as f64 / (v.len().saturating_sub(whole)).max(1) as f64
        };
        let most = (v.len() as f64 * 0.6) as usize;
        let mut best = (0.0, 0.0);
        let mut bpm = 48.0;
        while bpm <= 220.0 {
            let lag = 60.0 / bpm / self.hop;
            let far: Vec<f64> = [1.0, 2.0, 3.0, 4.0].iter().map(|k| lag * k).filter(|l| *l < most as f64).collect();
            if !far.is_empty() {
                let fit = far.iter().map(|l| again(*l)).sum::<f64>() / far.len() as f64;
                // People tap along near two beats a second.
                let liked = (-0.5 * ((bpm / 115.0f64).log2() / 0.9).powi(2)).exp();
                if fit * liked > best.0 {
                    best = (fit * liked, bpm);
                }
            }
            bpm *= 1.004;
        }
        let steady = again(60.0 / best.1 / self.hop);
        if steady < 0.2 {
            return None;
        }
        // Many beats further a small error shows.
        let mut lag = 60.0 / best.1 / self.hop;
        for k in [2.0f64, 4.0, 8.0, 16.0, 32.0] {
            if lag * k > most as f64 {
                break;
            }
            let near = (-20..=20).map(|d| lag * k + f64::from(d) * 0.1);
            lag = near.max_by(|a, b| again(*a).total_cmp(&again(*b))).unwrap_or(lag * k) / k;
        }
        let sum = |first: f64| -> f64 {
            let mut at = first;
            let mut s = 0.0;
            while (at as usize) < v.len() {
                s += v[at as usize];
                at += lag;
            }
            s
        };
        let first = (0..lag.ceil() as usize).max_by(|a, b| sum(*a as f64).total_cmp(&sum(*b as f64)))?;
        Some((60.0 / (lag * self.hop), steady.min(1.0), self.exactly(first as f64 * self.hop)))
    }

    /// The middle of its frequencies by their power, as one hears how bright
    /// it is, and the share of power under 150, 2000, 8000 Hz and above.
    pub fn brightness(&self) -> (f64, [f64; 4]) {
        let (mut sum, mut at, mut parts) = (0.0, 0.0, [0.0; 4]);
        for (i, p) in self.spectrum.iter().enumerate().skip(1) {
            let hz = i as f64 * self.each;
            // By amplitude: quiet high parts are heard clearly.
            (sum, at) = (sum + p.sqrt(), at + p.sqrt() * hz);
            parts[[150.0, 2000.0, 8000.0].iter().filter(|l| hz >= **l).count()] += p;
        }
        let all = parts.iter().sum::<f64>().max(NOTHING);
        (at / sum.max(NOTHING), parts.map(|p| p / all))
    }

    /// The tones it is made of, strongest first.
    pub fn tones(&self, most: usize) -> Vec<Tone> {
        tones(&self.spectrum, self.each, most)
    }

    /// The key by its notes: name and how clear it is (0 to 1).
    pub fn key(&self) -> Option<(String, f64)> {
        let mut notes = [0f64; 12];
        for t in tones(&self.even, self.each, 60) {
            if (55.0..2100.0).contains(&t.hz) {
                notes[t.note().rem_euclid(12) as usize] += 10f64.powf(t.db / 20.0);
            }
        }
        if notes.iter().filter(|n| **n > 0.0).count() < 4 {
            return None;
        }
        // How much each step of a scale is used in music (Krumhansl).
        const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
        const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
        let alike = |of: &[f64; 12], from: usize| {
            let (ma, mb) = (notes.iter().sum::<f64>() / 12.0, of.iter().sum::<f64>() / 12.0);
            let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
            for i in 0..12 {
                let (a, b) = (notes[(i + from) % 12] - ma, of[i] - mb);
                (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
            }
            ab / (aa * bb).sqrt().max(1e-12)
        };
        let mut all: Vec<(f64, String)> = (0..12)
            .flat_map(|k| {
                [(alike(&MAJOR, k), format!("{} major", NAMES[k])), (alike(&MINOR, k), format!("{} minor", NAMES[k]))]
            })
            .collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let clear = ((all[0].0 - all[1].0) * 4.0).clamp(0.0, 1.0) * all[0].0.max(0.0);
        Some((all[0].1.clone(), clear))
    }

    /// How a band dies away after its loudest moment: seconds until it is 60
    /// dB quieter. None when it does not.
    pub fn fades(&self, hz: f64) -> Option<f64> {
        let i = ((hz / LOW).ln() / (HIGH / LOW).ln() * (BANDS - 1) as f64).round().clamp(0.0, (BANDS - 1) as f64) as usize;
        let row: Vec<f64> = self.bands.iter().map(|b| db(f64::from(b[i]))).collect();
        falls(&row, self.hop)
    }

    /// Power in a band of frequencies over time.
    pub fn along(&self, low: f64, high: f64) -> Vec<f64> {
        let of = |hz: f64| ((hz / LOW).ln() / (HIGH / LOW).ln() * (BANDS - 1) as f64).clamp(0.0, (BANDS - 1) as f64);
        let (a, b) = (of(low).round() as usize, of(high).round() as usize);
        self.bands.iter().map(|r| r[a..=b.max(a)].iter().map(|v| f64::from(*v)).sum::<f64>() / (b.max(a) - a + 1) as f64).collect()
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

/// The power of each note: every sharp top goes to the note next to it.
fn notes(power: &[f32], each: f64) -> [f32; NOTES] {
    let mut out = [0f32; NOTES];
    let least = power.iter().copied().fold(0f32, f32::max) * 1e-5;
    let last = ((note_hz(NOTE_ONE + NOTES as i32) / each) as usize).min(power.len() - 2);
    for i in (28.0 / each) as usize + 1..last {
        let [a, b, c] = [power[i - 1], power[i], power[i + 1]];
        if b <= least.max(1e-12) || b < a || b <= c {
            continue;
        }
        let [a, b, c] = [a, b, c].map(|v| f64::from(v.max(1e-30)).ln());
        let off = ((a - c) / (2.0 * (a - 2.0 * b + c)).min(-1e-9)).clamp(-0.5, 0.5);
        let note = note_of((i as f64 + off) * each).round() as i32 - NOTE_ONE;
        if let Some(o) = usize::try_from(note).ok().and_then(|n| out.get_mut(n)) {
            *o += (b - (a - c) * off / 4.0).exp() as f32;
        }
    }
    out
}

/// Tones stand out of the noise beside them as sharp tops.
fn tones(spectrum: &[f64], each: f64, most: usize) -> Vec<Tone> {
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
        near.extend((i.saturating_sub(wide)..(i + wide + 1).min(n)).filter(|k| k.abs_diff(i) > 3).map(|k| spectrum[k]));
        near.sort_by(f64::total_cmp);
        let ground = near.get(near.len() / 2).copied().unwrap_or(0.0);
        if p < ground * 12.0 {
            continue;
        }
        // The top of the curve through three points, in dB.
        let [a, b, c] = [spectrum[i - 1], p, spectrum[i + 1]].map(|v| v.max(1e-30).ln());
        let off = ((a - c) / (2.0 * (a - 2.0 * b + c)).min(-1e-9)).clamp(-0.5, 0.5);
        let power = (b - (a - c) * off / 4.0).exp();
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

/// Listens sample by sample.
struct Ears {
    out: Heard,
    ear: Vec<[Biquad; 2]>,
    /// Power as the ear weighs it, in this tenth of a second.
    sum: f64,
    held: usize,
    tenth: usize,
    /// The same in this hundredth.
    near: f64,
    near_held: usize,
    /// The present millisecond.
    now: [f32; 2],
    power: f64,
    n: usize,
    count: u64,
    /// The last twelve samples of each channel, for the wave between them.
    last: Vec<[f32; 12]>,
    taps: [[f32; 12]; 3],
    stuck: Vec<(f32, usize)>,
    /// The usual bend of the wave, for each channel.
    bend: Vec<f32>,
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
}

impl Ears {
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
                    let last = n / 2;
                    ((lo.ceil() as usize).min(last), (hi.floor() as usize).clamp(lo.ceil() as usize, last.max(lo.ceil() as usize)), 0.0)
                }
            })
            .collect();
        // Long looks overlap by half; an hour needs only some of them.
        let looks = many * rate / (LOOK / 2) as f64;
        Self {
            out: Heard { rate, hop, each: rate / LOOK as f64, ..Heard::default() },
            ear: Vec::new(),
            sum: 0.0,
            held: 0,
            tenth: (rate / 10.0).round() as usize,
            near: 0.0,
            near_held: 0,
            now: [f32::MAX, f32::MIN],
            power: 0.0,
            n: 0,
            count: 0,
            last: Vec::new(),
            taps: between(),
            stuck: Vec::new(),
            bend: Vec::new(),
            mono: vec![0.0; LOOK / 2],
            begins: 0,
            rows: 0,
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
            (self.last, self.stuck, self.bend) = (vec![[0.0; 12]; n], vec![(0.0, 0); n], vec![0.0; n]);
            self.out.channels = n;
        }
        let at = self.count as f64 / self.out.rate;
        let (mut mono, mut leap, mut flat) = (0.0, false, false);
        for c in 0..n {
            let x = if frame[c].is_finite() { frame[c] } else { 0.0 };
            mono += x / n as f32;
            let [a, b] = &mut self.ear[c];
            let y = b.step(a.step(f64::from(x)));
            self.sum += y * y;
            self.near += y * y;
            self.now = [self.now[0].min(x), self.now[1].max(x)];
            self.power += f64::from(x * x) / n as f64;
            self.out.peak = self.out.peak.max(f64::from(x.abs()));
            // The exact wave is only worth its work where it is high.
            let l = &mut self.last[c];
            l.rotate_left(1);
            l[11] = x;
            let high = l[5].abs().max(l[6].abs());
            if f64::from(high) > self.out.true_peak * 0.7 {
                let most = self.taps.iter().map(|t| t.iter().zip(l.iter()).map(|(t, v)| t * v).sum::<f32>().abs());
                self.out.true_peak = self.out.true_peak.max(f64::from(most.fold(high, f32::max)));
            }
            // Three and more samples alike at the top were cut off there.
            let (v, many) = &mut self.stuck[c];
            if x.abs() > 0.5 && (x - *v).abs() < 2e-4 {
                *many += 1;
                flat |= *many == 2;
            } else {
                (*v, *many) = (x, 0);
            }
            // A leap goes on neither before nor after; a sound that starts hard
            // goes on.
            let step = [l[9] - l[8], l[10] - l[9], l[11] - l[10]];
            let bent = (step[1] - step[0]).abs();
            let alone = bent.min((step[1] - step[2]).abs());
            leap |= step[1].abs() > 0.06 && alone > 0.06 && alone > self.bend[c] * 14.0;
            self.bend[c] = self.bend[c] * 0.997 + bent * 0.003;
        }
        if flat && f64::from(self.now[0].abs().max(self.now[1].abs())) > self.out.peak * 0.97 {
            self.out.flat_count += 1;
            if self.out.flat.len() < 40 {
                self.out.flat.push(at);
            }
        }
        if leap && self.out.leaps.last().is_none_or(|l| at - l > 0.02) && self.out.leaps.len() < 200 {
            self.out.leaps.push(at);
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
            self.out.fine.push([self.now[0], self.now[1], (self.power / self.n as f64) as f32]);
        }
        (self.now, self.power, self.n) = ([f32::MAX, f32::MIN], 0.0, 0);
    }

    /// Looks at the frequencies of what has come so far.
    fn look(&mut self, last: bool) {
        // Time 0 lies half a long look behind the first sample kept.
        const LEAD: usize = LOOK / 2;
        let end = self.begins + self.mono.len();
        let most = (self.count as f64 / self.out.rate / self.out.hop).ceil() as usize;
        let n = self.fft.len();
        let place = |row: usize| (row as f64 * self.out.hop * self.out.rate).round() as usize + LEAD - n / 2;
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
        let place = |look: usize| look * (LOOK / 2) * self.every;
        while place(self.looks + 1) + LOOK <= end || (last && place(self.looks) + LOOK / 2 < end) {
            let nothing = vec![0.0; LOOK];
            let of = |at: usize| self.mono.get(at - self.begins..at - self.begins + LOOK);
            let (a, b) = (of(place(self.looks)).unwrap_or(&nothing), of(place(self.looks + 1)).unwrap_or(&nothing));
            self.long.powers(a, b, &self.long_shape, &mut two);
            let out = &mut self.out;
            out.spectrum.resize(LOOK / 2 + 1, 0.0);
            out.even.resize(LOOK / 2 + 1, 0.0);
            for power in &two {
                let all: f64 = power.iter().map(|p| f64::from(*p)).sum();
                out.notes.push(notes(power, out.each));
                if all < 1e-9 {
                    continue;
                }
                self.looked += 1;
                for ((s, e), p) in out.spectrum.iter_mut().zip(&mut out.even).zip(power) {
                    *s += f64::from(*p);
                    *e += f64::from(*p) / all;
                }
            }
            self.looks += 2;
        }
        let keep = place(self.looks).min((self.rows as f64 * self.out.hop * self.out.rate) as usize + LEAD - n / 2);
        let drop = keep.saturating_sub(self.begins).min(self.mono.len());
        self.mono.drain(..drop);
        self.begins += drop;
    }

    fn finish(mut self) -> Heard {
        self.out.seconds = self.count as f64 / self.out.rate;
        self.end_of_millisecond();
        if self.held > 0 {
            // A short sound is as loud as what there is of it.
            if self.out.weighed.is_empty() {
                self.out.weighed.push(self.sum / self.held as f64);
            } else if self.held * 2 > self.tenth {
                self.out.weighed.push(self.sum / self.held as f64);
            }
        }
        self.mono.resize(self.mono.len() + LOOK * 2, 0.0);
        self.look(true);
        let n = self.count.max(1) as f64;
        self.out.sides = self.out.sides.map(|s| s / n);
        let looks = self.looked.max(1) as f64;
        self.out.spectrum.iter_mut().for_each(|p| *p /= looks);
        if self.near_held > 0 {
            self.out.close.push((self.near / self.near_held as f64) as f32);
        }
        self.out.notes_hop = (LOOK / 2 * self.every) as f64 / self.out.rate;
        let heard = (self.out.seconds / self.out.notes_hop).ceil() as usize;
        self.out.notes.truncate(heard.max(1));
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(seconds: f64, f: impl Fn(f64) -> f64) -> Heard {
        let v: Vec<[f32; 2]> = (0..(seconds * 48000.0) as usize).map(|i| [f(i as f64 / 48000.0) as f32; 2]).collect();
        Heard::samples(48000.0, &v)
    }

    fn sine(t: f64, hz: f64) -> f64 {
        (TAU * hz * t).sin()
    }

    #[test]
    fn a_tone_has_its_frequency_and_loudness() {
        for hz in [55.0, 440.0, 1234.5, 9876.5] {
            let h = made(2.0, |t| sine(t, hz) * 0.5);
            let tones = h.tones(3);
            assert!((tones[0].hz - hz).abs() < hz * 0.0008 + 0.15, "{hz}: {:?}", tones[0]);
            assert!(tones.len() == 1 || tones[1].db < -55.0, "one tone only: {tones:?}");
            // Its row in the picture is the brightest.
            let row = &h.bands[100];
            let best = (0..BANDS).max_by(|a, b| row[*a].total_cmp(&row[*b])).unwrap();
            assert!((band(best as f64) / hz).log2().abs() < if hz < 200.0 { 0.35 } else { 0.06 }, "{hz}: {}", band(best as f64));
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
    fn beginnings_beats_and_joins_are_found() {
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
        let (bpm, steady, first) = h.tempo().unwrap();
        assert!((bpm - 120.0).abs() < 0.3 && steady > 0.8, "{bpm} {steady}");
        assert!((first - 0.25).abs() < 0.006, "{first}");
        assert!(h.leaps.is_empty(), "{:?}", h.leaps);
        // The tone breaks off and goes on elsewhere at 1.0 s.
        let h = made(2.0, |t| if t < 1.0 { sine(t, 200.0) * 0.5 } else { sine(t + 0.00125, 200.0) * 0.5 });
        assert_eq!(h.leaps.len(), 1, "{:?}", h.leaps);
        assert!((h.leaps[0] - 1.0).abs() < 0.001);
        // Noise of the same loudness has no beat.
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
        assert_eq!(h.tempo().map(|t| t.1 > 0.5), None, "{:?}", h.tempo());
        assert!(h.tones(5).is_empty(), "{:?}", h.tones(5));
    }

    #[test]
    fn a_chord_has_its_key_and_a_bell_its_fading() {
        // A minor: A C E, then D F A, then E G B, then A C E.
        let chords = [[220.0, 261.63, 329.63], [293.66, 349.23, 440.0], [329.63, 392.0, 493.88], [220.0, 261.63, 329.63]];
        let h = made(8.0, |t| chords[(t / 2.0) as usize].iter().map(|hz| sine(t, *hz) + sine(t, hz * 2.0) * 0.3).sum::<f64>() * 0.15);
        assert_eq!(h.key().unwrap().0, "A minor", "{:?}", h.key());
        // 60 dB in 0.8 seconds.
        let h = made(1.5, |t| sine(t, 1500.0) * 0.8 * 10f64.powf(-3.0 * t / 0.8));
        assert!((h.fades(1500.0).unwrap() - 0.8).abs() < 0.05, "{:?}", h.fades(1500.0));
        assert_eq!(note_name(440.0), "A4");
        assert_eq!(note_name(446.0), "A4 +23");
        assert_eq!(note_name(261.63), "C4");
    }

    #[test]
    fn long_and_short_sounds_are_heard_whole() {
        for seconds in [0.003, 0.05, 0.4, 3.217] {
            let h = made(seconds, |t| sine(t, 700.0) * 0.4);
            assert!((h.seconds - seconds).abs() < 1e-4);
            assert_eq!(h.bands.len(), (h.seconds / STEP - 1e-9).ceil() as usize, "{seconds}");
            assert!(h.fine.len().abs_diff((seconds * 1000.0).round() as usize) <= 1, "{}", h.fine.len());
            assert!(h.loudness().is_some() && h.bands.iter().all(|r| r[60] > 0.0), "{seconds}");
        }
        assert_eq!(made(1.0, |_| 0.0).loudness(), None);
        assert!(made(1.0, |_| 0.0).sounding(0.2).is_empty());
        let h = made(3.0, |t| if (1.0..1.5).contains(&t) { sine(t, 700.0) } else { 0.0 });
        assert_eq!(h.sounding(0.2), [[1.0, 1.5]]);
    }
}
