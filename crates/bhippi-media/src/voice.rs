//! What a voice does: its pitch from moment to moment, faults inside words,
//! and how far it stands above the rest of a mix.

use std::f64::consts::PI;

use crate::hear::{Biquad, Fft, Heard, db, window};

/// Brings a sound down to about 16,000 samples a second. Nothing above that
/// is folded back into it.
pub struct Lower {
    every: usize,
    taps: Vec<f32>,
    last: Vec<f32>,
    at: usize,
    n: usize,
    pub rate: f64,
    pub out: Vec<f32>,
}

impl Lower {
    pub fn new(rate: f64) -> Self {
        let every = (rate / 16_000.0).round().max(1.0) as usize;
        let long = if every == 1 { 1 } else { 24 * every + 1 };
        let middle = (long / 2) as f64;
        let cut = 0.45 / every as f64;
        let mut taps: Vec<f64> = (0..long)
            .map(|i| {
                let x = i as f64 - middle;
                let s = if x == 0.0 { 2.0 * cut } else { (2.0 * PI * cut * x).sin() / (PI * x) };
                s * (0.5 + 0.5 * (PI * x / (middle + 1.0)).cos())
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        let taps: Vec<f32> = taps.into_iter().map(|t| t as f32).collect();
        let last = vec![0.0; taps.len()];
        Self { every, last, taps, at: 0, n: 0, rate: rate / every as f64, out: Vec::new() }
    }

    pub fn hear(&mut self, v: f32) {
        self.last[self.at] = v;
        self.at = (self.at + 1) % self.last.len();
        if self.n.is_multiple_of(self.every) {
            let (b, a) = self.last.split_at(self.at);
            let sum = a.iter().chain(b).zip(&self.taps).map(|(v, t)| v * t).sum();
            self.out.push(sum);
        }
        self.n += 1;
    }

    /// The sound, without the time the filter took.
    pub fn done(mut self) -> Vec<f32> {
        let late = self.taps.len() / 2 / self.every;
        (0..late * self.every).for_each(|_| self.hear(0.0));
        self.out.drain(..late.min(self.out.len()));
        self.out
    }
}

/// The pitch of a voice or a single instrument, step by step.
#[derive(Debug, Clone, Default)]
pub struct Pitch {
    /// Seconds from one step to the next.
    pub hop: f64,
    /// Hz; 0 where nothing has a pitch.
    pub hz: Vec<f64>,
}

/// Follows a pitch between two frequencies: how well the sound lies on itself
/// when moved by one wave (Boersma's way), then the smoothest line through
/// what is likely at each step.
pub fn pitch(v: &[f32], rate: f64, least: f64, most: f64) -> Pitch {
    const LIKELY: usize = 6;
    let hop = 0.01;
    let n = ((rate * (2.6 / least).clamp(0.03, 0.06)) as usize).max(64);
    let size = (n * 2).next_power_of_two();
    let steps = (v.len() as f64 / rate / hop).ceil() as usize;
    let fft = Fft::new(size);
    let mut shape = window(n);
    shape.resize(size, 0.0);
    // How well two rows lie on themselves, for each shift: the transform of
    // their powers.
    let again = |two: &[Vec<f32>; 2]| -> Vec<[f32; 2]> {
        let mut c: Vec<[f32; 2]> = (0..size).map(|k| [0, 1].map(|j| two[j][k.min(size - k)])).collect();
        fft.run(&mut c);
        c
    };
    let mut two = [Vec::new(), Vec::new()];
    let full = {
        let ones = vec![1.0; size];
        fft.powers(&ones, &ones, &shape, &mut two);
        again(&two)
    };
    let (short, long) = ((rate / most).floor().max(2.0) as usize, ((rate / least).ceil() as usize).min(n * 3 / 4));
    let part = |step: usize| -> (Vec<f32>, f32) {
        let from = (step as f64 * hop * rate) as i64 - n as i64 / 2;
        let mut row: Vec<f32> = (0..n as i64).map(|i| usize::try_from(from + i).ok().and_then(|i| v.get(i)).copied().unwrap_or(0.0)).collect();
        let mean = row.iter().sum::<f32>() / n as f32;
        row.iter_mut().for_each(|x| *x -= mean);
        let level = (row.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
        row.resize(size, 0.0);
        (row, level)
    };
    // For each step: how loud, and the likely pitches with how clear each is.
    let mut found: Vec<(f32, Vec<(f64, f64)>)> = Vec::with_capacity(steps + 1);
    for step in (0..steps).step_by(2) {
        let (a, b) = (part(step), part(step + 1));
        fft.powers(&a.0, &b.0, &shape, &mut two);
        let c = again(&two);
        for (k, level) in [a.1, b.1].into_iter().enumerate() {
            let own = c[0][k];
            let fit = |lag: usize| f64::from(c[lag][k] / own.max(1e-12) * full[0][k] / full[lag][k].max(1e-6));
            let mut all: Vec<(f64, f64)> = Vec::new();
            if own > 1e-12 {
                for lag in short.max(1)..long {
                    let [x, y, z] = [fit(lag - 1), fit(lag), fit(lag + 1)];
                    if y > x && y >= z && y > 0.25 {
                        let off = ((x - z) / (2.0 * (x - 2.0 * y + z)).min(-1e-9)).clamp(-1.0, 1.0);
                        let hz = rate / (lag as f64 + off);
                        // Of two that fit alike the higher one is meant.
                        all.push((hz, (y - (x - z) * off / 4.0).min(1.0) - 0.015 * (most / hz).log2()));
                    }
                }
            }
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
            all.truncate(LIKELY);
            found.push((level, all));
        }
    }
    found.truncate(steps);
    let top = found.iter().map(|f| f.0).fold(0f32, f32::max);
    if top < 1e-5 {
        return Pitch { hop, hz: vec![0.0; steps] };
    }
    // The cheapest way through; the last place of each step is "no pitch".
    let mut cost: Vec<Vec<(f64, usize)>> = Vec::with_capacity(steps);
    for (i, (level, all)) in found.iter().enumerate() {
        let quiet = f64::from((level / (top * 0.025)).min(1.0));
        let own = |j: usize| all.get(j).map_or(-0.45 - 0.6 * (1.0 - quiet), |c| -c.1 * quiet);
        let row = (0..=all.len())
            .map(|j| {
                if i == 0 {
                    return (own(j), 0);
                }
                let before = &found[i - 1].1;
                let best = cost[i - 1]
                    .iter()
                    .enumerate()
                    .map(|(k, c)| {
                        let step = match (before.get(k), all.get(j)) {
                            (Some(a), Some(b)) => 0.45 * (a.0 / b.0).log2().abs(),
                            (None, None) => 0.0,
                            _ => 0.14,
                        };
                        (c.0 + step, k)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap_or((0.0, 0));
                (best.0 + own(j), best.1)
            })
            .collect();
        cost.push(row);
    }
    let mut hz = vec![0.0; steps];
    let mut at = cost.last().and_then(|r| (0..r.len()).min_by(|a, b| r[*a].0.total_cmp(&r[*b].0))).unwrap_or(0);
    for i in (0..steps).rev() {
        hz[i] = found[i].1.get(at).map_or(0.0, |c| c.0);
        at = cost[i][at].1;
    }
    Pitch { hop, hz }
}

impl Pitch {
    /// Its middle, its lowest and highest tenth in Hz, and the seconds in
    /// which there is a pitch.
    pub fn said(&self) -> Option<([f64; 3], f64)> {
        let mut v: Vec<f64> = self.hz.iter().copied().filter(|h| *h > 0.0).collect();
        if v.len() < 6 {
            return None;
        }
        v.sort_by(f64::total_cmp);
        let part = |k: f64| v[((v.len() - 1) as f64 * k).round() as usize];
        Some(([part(0.5), part(0.1), part(0.9)], v.len() as f64 * self.hop))
    }
}

/// What is broken in a recording of words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Faults {
    /// Sudden silence inside a sound: when, and for how many thousandths of a
    /// second.
    pub holes: Vec<(f64, usize)>,
    /// It begins, or ends, in the middle of a sound: how many dB under its
    /// loud parts.
    pub cut_start: Option<f64>,
    pub cut_end: Option<f64>,
}

pub fn faults(h: &Heard) -> Faults {
    let level: Vec<f64> = h.fine.iter().map(|f| db(f64::from(f[2]))).collect();
    let n = level.len();
    let mut loud: Vec<f64> = level.iter().copied().filter(|l| *l > -70.0).collect();
    if n < 60 || loud.is_empty() {
        return Faults::default();
    }
    loud.sort_by(f64::total_cmp);
    let top = loud[(loud.len() - 1) * 19 / 20];
    let mean = |a: usize, b: usize| {
        let part = &h.fine[a.min(n)..b.min(n)];
        db(part.iter().map(|f| f64::from(f[2])).sum::<f64>() / part.len().max(1) as f64)
    };
    let mut out = Faults::default();
    let still = |i: usize| level[i] < top - 45.0;
    let mut i = 12;
    while i + 12 < n {
        if !still(i) {
            i += 1;
            continue;
        }
        let end = (i..n).find(|j| !still(*j)).unwrap_or(n);
        // Words fade; a hole has full sound right before and right after it.
        if (2..=60).contains(&(end - i)) && mean(i - 9, i - 1) > top - 18.0 && mean(end + 1, end + 9) > top - 18.0 {
            out.holes.push((i as f64 / 1000.0, end - i));
        }
        i = end + 1;
    }
    let (first, last) = (mean(0, 8) - top, mean(n.saturating_sub(9), n.saturating_sub(1)) - top);
    out.cut_start = (first > -16.0).then_some(first);
    out.cut_end = (last > -22.0).then_some(last);
    out
}

/// Only what carries words: 300 to 4000 Hz.
fn words(v: &[f32], rate: f64) -> Vec<f32> {
    let mut a = [Biquad::high(300.0, 0.7071, rate), Biquad::low(4000.0f64.min(rate * 0.45), 0.7071, rate)];
    v.iter().map(|x| a.iter_mut().fold(f64::from(*x), |x, f| f.step(x)) as f32).collect()
}

/// How far a voice stands above the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Above {
    /// The mix has this voice in it; else the whole of it is the rest.
    pub inside: bool,
    /// Seconds the voice begins later in the mix than in its own file.
    pub later: f64,
    /// For each part, in dB.
    pub db: Vec<f64>,
}

/// How far the voice stands above the rest of a mix in each part, where it
/// sounds, in the band that carries words. Both as [`Lower`] gives them.
pub fn above(mix: &[f32], voice: &[f32], rate: f64, parts: &[[f64; 2]]) -> Above {
    let (m, v) = (words(mix, rate), words(voice, rate));
    let place = |t: f64| ((t * rate) as usize).min(v.len());
    let power = |x: &[f32]| x.iter().map(|x| f64::from(x * x)).sum::<f64>();
    let at = |i: usize, lag: i64| usize::try_from(i as i64 + lag).ok().and_then(|i| m.get(i)).copied().unwrap_or(0.0);
    // Where in the mix it is, by the loudest second of the loudest part.
    let loudest = parts.iter().max_by(|a, b| {
        let of = |p: &[f64; 2]| power(&v[place(p[0])..place(p[1].min(p[0] + 3.0))]);
        of(a).total_cmp(&of(b))
    });
    let together = |a: usize, b: usize, lag: i64| -> f64 { (a..b).map(|i| f64::from(v[i] * at(i, lag))).sum() };
    let (mut lag, mut inside) = (0i64, false);
    if let Some(p) = loudest {
        let (a, b) = (place(p[0]), place(p[1].min(p[0] + 1.5)));
        let most = (rate * 0.06) as i64;
        if let Some((l, fit)) = (-most..=most).map(|l| (l, together(a, b, l))).max_by(|a, b| a.1.total_cmp(&b.1)) {
            let other: f64 = (a..b).map(|i| f64::from(at(i, l)).powi(2)).sum();
            inside = fit / (power(&v[a..b]) * other).sqrt().max(1e-12) > 0.06;
            lag = if inside { l } else { 0 };
        }
    }
    let step = (rate * 0.02) as usize;
    let out = parts
        .iter()
        .map(|p| {
            let (a, b) = (place(p[0]), place(p[1]));
            let loud = v[a..b].chunks(step).map(power).fold(0.0, f64::max);
            // How loud it was laid into the mix.
            let gain = if inside { together(a, b, lag) / power(&v[a..b]).max(1e-12) } else { 1.0 };
            let (mut own, mut rest) = (0.0, 0.0);
            for (k, part) in v[a..b].chunks(step).enumerate().filter(|(_, c)| power(c) > loud * 0.004) {
                for (i, x) in part.iter().enumerate() {
                    let (x, y) = (f64::from(*x) * gain, f64::from(at(a + k * step + i, lag)));
                    own += x * x;
                    rest += if inside { (y - x) * (y - x) } else { y * y };
                }
            }
            (db(own) - db(rest)).clamp(-60.0, 60.0)
        })
        .collect();
    Above { inside, later: lag as f64 / rate, db: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// A buzzing voice whose pitch goes as `hz` says.
    fn voice(seconds: f64, rate: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
        let mut turn = 0.0;
        (0..(seconds * rate) as usize)
            .map(|i| {
                let f = hz(i as f64 / rate);
                turn += f / rate;
                if f <= 0.0 { 0.0 } else { (1..12).map(|k| (TAU * turn * f64::from(k)).sin() / f64::from(k)).sum::<f64>() as f32 * 0.2 }
            })
            .collect()
    }

    fn noise(n: usize, high: f32) -> Vec<f32> {
        let mut s = 77u32;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s as f32 / u32::MAX as f32 - 0.5) * 2.0 * high
            })
            .collect()
    }

    #[test]
    fn a_voice_is_followed_and_silence_has_no_pitch() {
        // From 120 up to 240 Hz, then a pause, then 300 Hz.
        let of = |t: f64| if t < 1.0 { 120.0 * 2f64.powf(t) } else if t < 1.4 { 0.0 } else { 300.0 };
        let mut v = voice(2.0, 16000.0, of);
        v.iter_mut().zip(noise(32000, 0.004)).for_each(|(a, b)| *a += b);
        let p = pitch(&v, 16000.0, 60.0, 900.0);
        assert_eq!(p.hz.len(), 200);
        for (i, hz) in p.hz.iter().enumerate() {
            let t = i as f64 * p.hop;
            if (0.03..0.97).contains(&t) || (1.43..1.97).contains(&t) {
                assert!((hz / of(t) - 1.0).abs() < 0.015, "{t}: {hz} for {}", of(t));
            } else if (1.05..1.35).contains(&t) {
                assert_eq!(*hz, 0.0, "{t}");
            }
        }
    }

    #[test]
    fn lower_keeps_what_it_can_carry() {
        for (hz, kept) in [(1000.0, 1.0), (6000.0, 1.0), (11000.0, 0.0)] {
            let mut l = Lower::new(48000.0);
            (0..48000).for_each(|i| l.hear((TAU * hz * f64::from(i) / 48000.0).sin() as f32));
            assert_eq!(l.rate, 16000.0);
            let v = l.done();
            assert_eq!(v.len(), 16000);
            let level = (v[2000..14000].iter().map(|x| x * x).sum::<f32>() / 6000.0).sqrt();
            assert!((level - kept).abs() < 0.03, "{hz}: {level}");
            // In time with the first one.
            if hz == 1000.0 {
                let want = (TAU * 1000.0 * 5004.0 / 16000.0).sin() as f32;
                assert!((v[5004] - want).abs() < 0.03, "{} {want}", v[5004]);
            }
        }
    }

    #[test]
    fn holes_and_cut_ends_are_found_and_pauses_are_not() {
        let both = |v: &[f32]| -> Vec<[f32; 2]> { v.iter().map(|x| [*x; 2]).collect() };
        let shape = |t: f64| ((t - 0.1) / 0.05).clamp(0.0, 1.0).min((1.8 - t) / 0.1).clamp(0.0, 1.0) as f32;
        let mut v = voice(2.0, 48000.0, |_| 200.0);
        v.iter_mut().enumerate().for_each(|(i, x)| *x *= shape(i as f64 / 48000.0));
        assert_eq!(faults(&Heard::samples(48000.0, &both(&v))), Faults::default());
        v[48000..48000 + 480].fill(0.0);
        let f = faults(&Heard::samples(48000.0, &both(&v)));
        assert_eq!(f.holes.len(), 1, "{f:?}");
        assert!((f.holes[0].0 - 1.0).abs() < 0.002 && f.holes[0].1.abs_diff(10) <= 1, "{f:?}");
        let f = faults(&Heard::samples(48000.0, &both(&v[..48000 + 24000])));
        assert!(f.cut_end.is_some() && f.cut_start.is_none(), "{f:?}");
    }

    #[test]
    fn a_voice_is_measured_against_the_rest() {
        let rate = 16000.0;
        let own = voice(3.0, rate, |t| if (0.5..2.5).contains(&t) { 180.0 + 40.0 * (t * 3.0).sin() } else { 0.0 });
        let rest = noise(own.len(), 0.12);
        let part = [[0.5, 2.5]];
        let level = |v: &[f32]| db(words(v, rate)[8000..40000].iter().map(|x| f64::from(x * x)).sum::<f64>());
        for (gain, late) in [(1.0f32, 0usize), (0.3, 160), (2.0, 0)] {
            let mix: Vec<f32> = (0..own.len()).map(|i| rest[i] + gain * i.checked_sub(late).map_or(0.0, |i| own[i])).collect();
            let want = level(&own) + 20.0 * f64::from(gain).log10() - level(&rest);
            let a = above(&mix, &own, rate, &part);
            assert!(a.inside && (a.later - late as f64 / rate).abs() < 1e-3, "{a:?}");
            assert!((a.db[0] - want).abs() < 1.0, "{a:?} should be {want}");
        }
        let a = above(&rest, &own, rate, &part);
        assert!(!a.inside && (a.db[0] - (level(&own) - level(&rest))).abs() < 1.0, "{a:?}");
    }
}
