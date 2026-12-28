//! What a voice does: its pitch from moment to moment, faults inside words,
//! and how far it stands above the rest of a mix.

use std::borrow::Cow;
use std::f64::consts::PI;

use rayon::prelude::*;

use crate::hear::{Biquad, Fft, Heard, db, window};

/// Samples a second that are enough for what a voice does, about.
pub const SPOKEN: f64 = 16_000.0;

/// Brings a sound down to about so many samples a second. Nothing above that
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
    pub fn new(rate: f64, about: f64) -> Self {
        let every = (rate / about).round().max(1.0) as usize;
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

/// The same sound at another number of samples a second.
pub fn at_rate(v: &[f32], from: f64, to: f64) -> Cow<'_, [f32]> {
    const REACH: i64 = 12;
    if (from / to - 1.0).abs() < 1e-9 || v.is_empty() {
        return v.into();
    }
    // Nothing above what both can hold.
    let cut = (to / from).min(1.0);
    let many = (v.len() as f64 * to / from) as usize;
    let one = |i: usize| -> f32 {
        let at = i as f64 * from / to;
        let first = at.floor() as i64;
        let (mut sum, mut all) = (0.0, 0.0);
        for k in first - REACH + 1..=first + REACH {
            let x = k as f64 - at;
            let wave = if x.abs() < 1e-9 { cut } else { (PI * cut * x).sin() / (PI * x) };
            let w = wave * (0.5 + 0.5 * (PI * x / (REACH as f64 + 0.5)).cos());
            let s = usize::try_from(k).ok().and_then(|k| v.get(k)).copied().unwrap_or(0.0);
            (sum, all) = (sum + w * f64::from(s), all + w);
        }
        (sum / all) as f32
    };
    (0..many).into_par_iter().map(one).collect::<Vec<_>>().into()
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
        let mut c: Vec<[f32; 2]> =
            (0..size).map(|k| [0, 1].map(|j| two[j][k.min(size - k)])).collect();
        fft.run(&mut c);
        c
    };
    let mut two = [Vec::new(), Vec::new()];
    let full = {
        let ones = vec![1.0; size];
        fft.powers(&ones, &ones, &shape, &mut two);
        again(&two)
    };
    let (short, long) =
        ((rate / most).floor().max(2.0) as usize, ((rate / least).ceil() as usize).min(n * 3 / 4));
    let part = |step: usize| -> (Vec<f32>, f32) {
        let from = (step as f64 * hop * rate) as i64 - n as i64 / 2;
        let mut row: Vec<f32> = (0..n as i64)
            .map(|i| usize::try_from(from + i).ok().and_then(|i| v.get(i)).copied().unwrap_or(0.0))
            .collect();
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
            let fit = |lag: usize| {
                f64::from(c[lag][k] / own.max(1e-12) * full[0][k] / full[lag][k].max(1e-6))
            };
            let mut all: Vec<(f64, f64)> = Vec::new();
            if own > 1e-12 {
                for lag in short.max(1)..long {
                    let [x, y, z] = [fit(lag - 1), fit(lag), fit(lag + 1)];
                    if y > x && y >= z && y > 0.25 {
                        let off = ((x - z) / (2.0 * (x - 2.0 * y + z)).min(-1e-9)).clamp(-1.0, 1.0);
                        let hz = rate / (lag as f64 + off);
                        // Of two that fit alike the higher one is meant.
                        all.push((
                            hz,
                            (y - (x - z) * off / 4.0).min(1.0) - 0.015 * (most / hz).log2(),
                        ));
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
    let first = smoothest(&found, top, None);
    let mut heard: Vec<f64> = first.iter().copied().filter(|h| *h > 0.0).collect();
    if heard.len() < 12 {
        return Pitch { hop, hz: first };
    }
    // Once more, knowing the usual pitch: in a breathy voice what the mouth
    // makes loud sounds like a much higher one.
    heard.sort_by(f64::total_cmp);
    Pitch { hop, hz: smoothest(&found, top, Some(heard[heard.len() / 2])) }
}

/// The cheapest way through what is likely at each step; what lies nearly an
/// octave or more from the usual pitch has to be clearer.
fn smoothest(found: &[(f32, Vec<(f64, f64)>)], top: f32, usual: Option<f64>) -> Vec<f64> {
    let steps = found.len();
    let odd =
        |hz: f64| usual.map_or(0.0, |u| (0.5 * ((hz / u).log2().abs() - 0.9)).clamp(0.0, 0.3));
    // The last place of each step is "no pitch".
    let mut cost: Vec<Vec<(f64, usize)>> = Vec::with_capacity(steps);
    for (i, (level, all)) in found.iter().enumerate() {
        let quiet = f64::from((level / (top * 0.025)).min(1.0));
        let own =
            |j: usize| all.get(j).map_or(-0.45 - 0.6 * (1.0 - quiet), |c| (odd(c.0) - c.1) * quiet);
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
    let mut at = cost
        .last()
        .and_then(|r| (0..r.len()).min_by(|a, b| r[*a].0.total_cmp(&r[*b].0)))
        .unwrap_or(0);
    for i in (0..steps).rev() {
        hz[i] = found[i].1.get(at).map_or(0.0, |c| c.0);
        at = cost[i][at].1;
    }
    hz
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

/// A hill of loudness: a syllable, a "ha" of a laugh, a knock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hill {
    /// Its top, in seconds.
    pub at: f64,
    /// From where to where it lasts: until it has faded, or down to the dip
    /// before the next one.
    pub from: f64,
    pub to: f64,
    /// How far under the loudest one, in dB.
    pub under: f64,
    /// Whether it has a pitch.
    pub voiced: bool,
}

/// Seconds from one of the `levels` to the next.
const HOP: f64 = 0.01;
/// How far under the loudest a hill still counts, in dB.
const UNDER: f64 = 22.0;

/// How loud a sound is between 240 and 3200 Hz, where vowels are loud, in dB:
/// every hundredth of a second.
pub fn levels(v: &[f32], rate: f64) -> Vec<f64> {
    /// Seconds of one look.
    const LOOK: f64 = 0.032;
    let n = ((rate * LOOK) as usize).next_power_of_two();
    let (fft, shape) = (Fft::new(n), window(n));
    let steps = (v.len() as f64 / rate / HOP).ceil() as usize;
    let row = |step: usize| -> Vec<f32> {
        let from = (step as f64 * HOP * rate) as i64 - n as i64 / 2;
        let one = |i| usize::try_from(from + i).ok().and_then(|i| v.get(i)).copied();
        (0..n as i64).map(|i| one(i).unwrap_or(0.0)).collect()
    };
    let bins = [240.0, 3200.0].map(|hz| ((hz * n as f64 / rate) as usize).min(n / 2));
    let mut two = [Vec::new(), Vec::new()];
    let mut power: Vec<f64> = Vec::with_capacity(steps + 1);
    for step in (0..steps).step_by(2) {
        fft.powers(&row(step), &row(step + 1), &shape, &mut two);
        power.extend(
            two.iter().map(|t| t[bins[0]..=bins[1]].iter().map(|p| f64::from(*p)).sum::<f64>()),
        );
    }
    power.truncate(steps);
    // A little calmer, so that one odd look makes no hill.
    let near = |i: usize, k: i64| power[(i as i64 + k).clamp(0, steps as i64 - 1) as usize];
    (0..steps)
        .map(|i| db(0.664 * near(i, 0) + 0.166 * (near(i, -1) + near(i, 1))))
        .map(|l| l.max(-90.0))
        .collect()
}

/// The hills of the `levels` of a sound.
pub fn hills(level: &[f64], pitch: &Pitch) -> Vec<Hill> {
    /// How far it sinks between two of them, in dB. Tried on spoken texts
    /// whose syllables are known.
    const DIP: f64 = 2.0;
    /// Without a pitch only what is about as loud as the loudest: a breath
    /// before a word is no syllable, a whispered one is.
    const LOUD: f64 = 10.0;
    /// So far under its top it is over.
    const FADES: f64 = 18.0;
    let top = level.iter().copied().fold(-90.0, f64::max);
    if top < -80.0 {
        return Vec::new();
    }
    let mut tops: Vec<(usize, bool)> = Vec::new();
    let mut tell = |i: usize| {
        let voiced = pitch.hz.get(i.saturating_sub(3)..(i + 4).min(pitch.hz.len()));
        let voiced = voiced.is_some_and(|p| p.iter().any(|h| *h > 0.0));
        if top - level[i] < if voiced { UNDER } else { LOUD } {
            tops.push((i, voiced));
        }
    };
    // Up to a top, down by a dip, and up again.
    let (mut climbs, mut best, mut low) = (true, 0, level[0].min(-90.0));
    for (i, l) in level.iter().enumerate() {
        if climbs && *l > level[best] {
            best = i;
        } else if climbs && *l < level[best] - DIP {
            if level[best] - low >= DIP {
                tell(best);
            }
            (climbs, low) = (false, *l);
        } else if !climbs && *l < low {
            low = *l;
        } else if !climbs && *l > low + DIP {
            (climbs, best) = (true, i);
        }
    }
    // A sound that is cut off at its loudest ends on a hill too.
    if climbs && level[best] - low >= DIP {
        tell(best);
    }
    let one = |k: usize| {
        let (i, voiced) = tops[k];
        let first = k.checked_sub(1).map_or(0, |p| lowest(level, tops[p].0, i));
        let last = tops.get(k + 1).map_or(level.len() - 1, |n| lowest(level, i, n.0));
        let sounds = |j: &usize| level[*j] > level[i] - FADES;
        let from = (first..=i).rev().take_while(sounds).last().unwrap_or(i);
        let to = (i..=last).take_while(sounds).last().unwrap_or(i);
        Hill {
            at: i as f64 * HOP,
            from: from as f64 * HOP,
            to: to as f64 * HOP,
            under: top - level[i],
            voiced,
        }
    };
    (0..tops.len()).map(one).collect()
}

/// Where the sound is quietest from one place to another.
fn lowest(level: &[f64], from: usize, to: usize) -> usize {
    (from..=to).min_by(|i, j| level[*i].total_cmp(&level[*j])).unwrap_or(from)
}

/// How far a mouth is open that makes these hills, in every frame of a film
/// with so many a second: 0 shut, 1 wide. The frame in which a syllable is
/// loudest shows it at its widest, the one at the bottom of a dip at its
/// narrowest, however few frames there are.
pub fn mouth(level: &[f64], hills: &[Hill], fps: f64) -> Vec<f64> {
    /// A dip less deep than this only narrows it, in dB.
    const SHUT: f64 = 9.0;
    /// The quietest syllable that counts opens it so much less.
    const LESS: f64 = 0.6;
    let step = |t: f64| ((t / HOP).round() as usize).min(level.len() - 1);
    let mut open = vec![0.0f64; level.len()];
    for h in hills {
        let (from, top, to) = (step(h.from), step(h.at), step(h.to));
        let wide = 1.0 - LESS * h.under / UNDER;
        for (side, end) in [(from..=top, from), (top..=to, to)] {
            let deep = (level[top] - level[end]).max(SHUT);
            for i in side {
                let part = 1.0 - (level[top] - level[i]) / deep;
                open[i] = open[i].max(wide * part.clamp(0.0, 1.0));
            }
        }
    }
    let dips: Vec<usize> =
        hills.windows(2).map(|w| lowest(level, step(w[0].at), step(w[1].at))).collect();
    let frames = (level.len() as f64 * HOP * fps - 1e-6).ceil().max(0.0) as usize;
    (0..frames)
        .map(|f| {
            let from = step(f as f64 / fps);
            let to = step((f + 1) as f64 / fps).max(from + 1).min(level.len());
            let own = open.get(from..to).unwrap_or_default();
            if hills.iter().any(|h| (from..to).contains(&step(h.at))) {
                own.iter().copied().fold(0.0, f64::max)
            } else if dips.iter().any(|d| (from..to).contains(d)) {
                own.iter().copied().fold(1.0, f64::min)
            } else {
                own.iter().sum::<f64>() / own.len().max(1) as f64
            }
        })
        .collect()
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
        let before = mean(i - 9, i - 1);
        // Between two beats of a deep voice it is quiet too, but not dead,
        // and the sound sinks towards it.
        let dead = h.fine[i..end].iter().all(|f| f[1] - f[0] < 2e-4);
        let cut = level[i - 1].max(level[i - 2]) > before - 14.0;
        if (2..=60).contains(&(end - i))
            && before > top - 18.0
            && mean(end + 1, end + 9) > top - 18.0
            && (dead || (cut && end - i > 4))
        {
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
    const Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
    let mut a = [Biquad::high(300.0, Q, rate), Biquad::low(4000.0f64.min(rate * 0.45), Q, rate)];
    v.iter().map(|x| a.iter_mut().fold(f64::from(*x), |x, f| f.step(x)) as f32).collect()
}

/// By how many samples later a voice lies in a mix than in its own file, or
/// None when it is not in there. Both as [`Lower`] gives them.
pub fn laid(mix: &[f32], voice: &[f32], rate: f64) -> Option<i64> {
    let (m, v) = (words(mix, rate), words(voice, rate));
    let power = |x: &[f32]| x.iter().map(|x| f64::from(x * x)).sum::<f64>();
    // The loudest second and a half of the voice is looked for everywhere.
    let step = (rate / 10.0) as usize;
    let each: Vec<f64> = v.chunks(step).map(power).collect();
    let wide = 15.min(each.len());
    let loud = |i: usize| each[i..i + wide].iter().sum::<f64>();
    let first = (0..(each.len() + 1).checked_sub(wide)?)
        .max_by(|a, b| loud(*a).total_cmp(&loud(*b)))?
        * step;
    let own = &v[first..v.len().min(first + wide * step)];
    let strong = power(own);
    let long = own.len();
    if strong < 1e-9 || long < step || m.len() < step {
        return None;
    }
    // Half of it may lie outside of the mix.
    let over = long / 2;
    let n = (4 * long).next_power_of_two();
    let fast = Fft::new(n);
    let mut key: Vec<[f32; 2]> =
        own.iter().map(|x| [*x, 0.0]).chain(std::iter::repeat([0.0; 2])).take(n).collect();
    fast.run(&mut key);
    let at = |i: usize| i.checked_sub(over).and_then(|i| m.get(i)).copied().unwrap_or(0.0);
    let hop = n - long;
    let places = m.len() + 2 * over - long.min(m.len() + 2 * over) + 1;
    // Where the mix is as good as silent, chance would look like a find.
    let least = power(&m) / m.len() as f64 * long as f64 * 0.05;
    // Two stretches at once: one is the real, one the imaginary part.
    let blocks: Vec<usize> = (0..places).step_by(2 * hop).collect();
    // The best place in each stretch of 30 ms: how alike, and where.
    let near = (rate * 0.03) as usize;
    let mut found: Vec<(f64, usize)> = blocks
        .par_iter()
        .flat_map_iter(|from| {
            let mut x: Vec<[f32; 2]> = (0..n).map(|i| [at(from + i), at(from + hop + i)]).collect();
            fast.run(&mut x);
            // Turned over, so that the same transform leads back.
            x.iter_mut()
                .zip(&key)
                .for_each(|(x, k)| *x = [x[0] * k[0] + x[1] * k[1], -(x[1] * k[0] - x[0] * k[1])]);
            fast.run(&mut x);
            let mut best = Vec::new();
            for side in 0..2 {
                let begins = from + side * hop;
                let mut sum: f64 = (0..long).map(|i| f64::from(at(begins + i)).powi(2)).sum();
                let many = hop.min(places.saturating_sub(begins));
                for (i, x) in x.iter().enumerate().take(many) {
                    let alike =
                        f64::from(x[side]).abs() / n as f64 / (strong * sum.max(least)).sqrt();
                    if i % near == 0 {
                        best.push((0.0, 0));
                    }
                    if let Some(b) = best.last_mut().filter(|b| alike > b.0) {
                        *b = (alike, begins + i);
                    }
                    sum += f64::from(at(begins + i + long)).powi(2)
                        - f64::from(at(begins + i)).powi(2);
                }
            }
            best
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (alike, place) = *found.first()?;
    let next = found.iter().find(|f| f.1.abs_diff(place) > 2 * near).map_or(0.0, |f| f.0);
    // A voice that is in there is equally loud in it all along; one that fits
    // by chance does so for a moment.
    let part = (long / 8).max(1);
    let mut gains: Vec<f64> = own
        .chunks(part)
        .enumerate()
        .filter(|(k, c)| {
            power(c) > 0.02 * strong
                && (over..over + m.len()).contains(&(place + (k + 1) * part))
                && place + k * part >= over
        })
        .map(|(k, c)| {
            c.iter()
                .enumerate()
                .map(|(i, x)| f64::from(*x) * f64::from(at(place + k * part + i)))
                .sum::<f64>()
                / power(c)
        })
        .collect();
    gains.sort_by(f64::total_cmp);
    let usual = gains.get(gains.len() / 2)?;
    let even = gains.iter().filter(|g| (*g - usual).abs() < 0.5 * usual.abs()).count() * 5
        >= gains.len() * 3;
    // Chance fits nearly as well in many places.
    (even && (alike > 0.35 || (alike > 0.05 && alike > 1.5 * next)))
        .then_some(place as i64 - over as i64 - first as i64)
}

/// A sound read `part` of a sample further on, by a windowed sinc.
pub fn moved(v: &[f32], part: f64) -> Vec<f32> {
    const HALF: usize = 12;
    let tap = |k: usize| {
        let x = k as f64 - HALF as f64 - part;
        let bell =
            0.5 + 0.5 * (std::f64::consts::PI * (x / (HALF + 1) as f64).clamp(-1.0, 1.0)).cos();
        let turn = std::f64::consts::PI * x;
        (bell * if turn.abs() < 1e-9 { 1.0 } else { turn.sin() / turn }) as f32
    };
    let taps: Vec<f32> = (0..=2 * HALF).map(tap).collect();
    let at = |i: usize| i.checked_sub(HALF).and_then(|i| v.get(i)).copied().unwrap_or(0.0);
    (0..v.len()).map(|i| taps.iter().enumerate().map(|(k, t)| t * at(i + k)).sum()).collect()
}

/// By which part of a sample a voice lies later still than `m`, in which it
/// begins at the same sample: half a sample off, its high tones already count
/// as something else.
pub fn finer(m: &[f32], v: &[f32], rate: f64) -> f64 {
    // Its loudest second says it.
    let long = (rate as usize).min(v.len()).max(1);
    let power = |v: &[f32]| v.iter().map(|x| f64::from(x * x)).sum::<f64>();
    let from = (0..=v.len() - long)
        .step_by((long / 4).max(1))
        .max_by(|a, b| power(&v[*a..a + long]).total_cmp(&power(&v[*b..b + long])))
        .unwrap_or(0);
    let (m, v) = (&m[from..from + long], &v[from..from + long]);
    let fit: Vec<f64> = (-7..=7)
        .map(|k| {
            moved(m, f64::from(k) / 10.0)
                .iter()
                .zip(v)
                .map(|(a, b)| f64::from(a * b))
                .sum::<f64>()
                .abs()
        })
        .collect();
    let k = (1..14).max_by(|a, b| fit[*a].total_cmp(&fit[*b])).unwrap_or(7);
    let (a, b, c) = (fit[k - 1], fit[k], fit[k + 1]);
    let top = if a - 2.0 * b + c < 0.0 {
        ((a - c) / (2.0 * (a - 2.0 * b + c))).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    (k as f64 - 7.0 + top) / 10.0
}

/// How far a voice stands above the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Above {
    /// The part of a sample by which it lies later than `lag` says.
    pub part: f64,
    /// How loud it was laid into the mix, in dB against its own file.
    pub laid_in: Option<f64>,
    /// For each part, in dB; None where the voice is silent.
    pub db: Vec<Option<f64>>,
}

/// How far a voice stands above the rest of a mix in each part (in its own
/// seconds), in the band that carries words. `lag` as [`laid`] gives it; None
/// when the voice is no part of the mix, which then is the rest.
pub fn above(mix: &[f32], voice: &[f32], rate: f64, lag: Option<i64>, parts: &[[f64; 2]]) -> Above {
    let (m, v) = (words(mix, rate), words(voice, rate));
    let place = |t: f64| ((t * rate) as usize).min(v.len());
    let power = |x: &[f32]| x.iter().map(|x| f64::from(x * x)).sum::<f64>();
    // The stretch of the mix in which the voice lies, sample for sample.
    let mut m: Vec<f32> = (0..v.len())
        .map(|i| {
            usize::try_from(i as i64 + lag.unwrap_or(0))
                .ok()
                .and_then(|i| m.get(i))
                .copied()
                .unwrap_or(0.0)
        })
        .collect();
    let part = if lag.is_some() && !v.is_empty() { finer(&m, &v, rate) } else { 0.0 };
    if part.abs() > 0.01 {
        m = moved(&m, part);
    }
    let at = |i: usize| m.get(i).copied().map_or(0.0, f64::from);
    let step = (rate * 0.02) as usize;
    let mut loudest = (0.0, None);
    let db = parts
        .iter()
        .map(|p| {
            let (a, b) = (place(p[0]), place(p[1]));
            let v = v.get(a..b)?;
            let all = power(v);
            let loud = v.chunks(step).map(power).fold(0.0, f64::max);
            if loud < 1e-9 * step as f64 {
                return None;
            }
            // How loud it was laid into the mix here.
            let gain = if lag.is_some() {
                v.iter().enumerate().map(|(i, x)| f64::from(*x) * at(a + i)).sum::<f64>() / all
            } else {
                1.0
            };
            if lag.is_some() && all > loudest.0 {
                loudest = (all, Some(20.0 * gain.abs().max(1e-6).log10()));
            }
            let (mut own, mut rest) = (0.0, 0.0);
            for (k, part) in v.chunks(step).enumerate().filter(|(_, c)| power(c) > loud * 0.004) {
                for (i, x) in part.iter().enumerate() {
                    let (x, y) = (f64::from(*x) * gain, at(a + k * step + i));
                    own += x * x;
                    rest += if lag.is_some() { (y - x) * (y - x) } else { y * y };
                }
            }
            Some((db(own) - db(rest)).clamp(-60.0, 60.0))
        })
        .collect();
    Above { part, laid_in: loudest.1, db }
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
                if f <= 0.0 {
                    0.0
                } else {
                    (1..12).map(|k| (TAU * turn * f64::from(k)).sin() / f64::from(k)).sum::<f64>()
                        as f32
                        * 0.2
                }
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
        let of = |t: f64| {
            if t < 1.0 {
                120.0 * 2f64.powf(t)
            } else if t < 1.4 {
                0.0
            } else {
                300.0
            }
        };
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
            let mut l = Lower::new(48000.0, SPOKEN);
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
        let shape =
            |t: f64| ((t - 0.1) / 0.05).clamp(0.0, 1.0).min((1.8 - t) / 0.1).clamp(0.0, 1.0) as f32;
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
        let own = voice(3.0, rate, |t| {
            if (0.5..2.5).contains(&t) { 180.0 + 40.0 * (t * 3.0).sin() } else { 0.0 }
        });
        let rest = noise(own.len(), 0.12);
        let part = [[0.5, 2.5]];
        let level = |v: &[f32]| {
            db(words(v, rate)[8000..40000].iter().map(|x| f64::from(x * x)).sum::<f64>())
        };
        for (gain, late) in [(1.0f32, 0usize), (0.3, 160), (2.0, 0)] {
            let mix: Vec<f32> = (0..own.len())
                .map(|i| rest[i] + gain * i.checked_sub(late).map_or(0.0, |i| own[i]))
                .collect();
            let want = f64::from(gain).log10() * 20.0;
            let lag = laid(&mix, &own, rate);
            assert_eq!(lag, Some(late as i64));
            let a = above(&mix, &own, rate, lag, &part);
            assert!((a.laid_in.unwrap() - want).abs() < 0.3, "{a:?}");
            assert!((a.db[0].unwrap() - (level(&own) + want - level(&rest))).abs() < 1.0, "{a:?}");
        }
        // Between two samples, and loud: what is off must not count as rest.
        let mix: Vec<f32> = moved(&own, -0.4).iter().zip(&rest).map(|(v, r)| v + 0.1 * r).collect();
        let a = above(&mix, &own, rate, laid(&mix, &own, rate), &part);
        assert!((a.part - 0.4).abs() < 0.02 && a.laid_in.unwrap().abs() < 0.05, "{a:?}");
        assert!((a.db[0].unwrap() - (level(&own) + 20.0 - level(&rest))).abs() < 1.0, "{a:?}");
        assert_eq!(laid(&rest, &own, rate), None);
        let a = above(&rest, &own, rate, None, &part);
        assert!((a.db[0].unwrap() - (level(&own) - level(&rest))).abs() < 1.0, "{a:?}");
        // Where the voice is silent there is nothing to compare.
        assert_eq!(above(&rest, &own, rate, None, &[[0.0, 0.4]]).db, [None]);
    }

    #[test]
    fn a_line_is_found_wherever_it_lies() {
        let rate = 16000.0;
        // Four lines of a voice that also speaks two others like them.
        let line = |k: f64| {
            voice(1.4, rate, move |t| {
                if t > 0.1 {
                    150.0 + 40.0 * (t * (3.0 + k)).sin() + 15.0 * (t * 9.0 * (1.0 + k)).cos()
                } else {
                    0.0
                }
            })
        };
        let mut mix = noise(60 * 16000, 0.03);
        for (k, at) in [(0.0, 3.0), (0.7, 21.37), (1.3, 44.0)] {
            let from = (at * rate) as usize;
            line(k).iter().enumerate().for_each(|(i, x)| mix[from + i] += x * 0.4);
        }
        for (k, at) in [(0.0, 3.0), (0.7, 21.37), (1.3, 44.0)] {
            assert_eq!(laid(&mix, &line(k), rate), Some((at * rate) as i64), "{k}");
        }
        assert_eq!(laid(&mix, &line(2.1), rate), None);
        // One that began before the mix does.
        assert_eq!(
            laid(&mix[4 * 16000 / 5 * 4..], &line(0.0), rate),
            Some(3 * 16000 - 4 * 16000 / 5 * 4)
        );
    }
}
