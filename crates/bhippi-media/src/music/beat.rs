//! Beats and bars: where one would tap along, how many beats a bar has and
//! where it begins, and what lies between two beats.

use super::chord::Looks;
use super::{Spectra, round_about};

/// Steps of what begins: 100 a second.
pub const STEP: f64 = 0.01;

/// How much begins at each step: low, middle and high sounds, and all.
pub(crate) struct Begins {
    pub low: Vec<f32>,
    pub middle: Vec<f32>,
    pub high: Vec<f32>,
    pub all: Vec<f32>,
    /// How far the low sounds rise at each step, against how loud they are
    /// where the piece has most of them.
    pub struck: Vec<f32>,
}

impl Begins {
    pub fn of(x: &[f32], rate: f64) -> Self {
        let s = Spectra::of(x, rate, 0.046, STEP, 10_500.0);
        // Six bands to an octave, where the bins are that close.
        let mut bands: Vec<(usize, usize)> = Vec::new();
        let mut hz = 35.0;
        while hz < 10_000.0 {
            let next = hz * 2f64.powf(1.0 / 6.0);
            let (a, b) = ((hz / s.each).round() as usize, (next / s.each).round() as usize);
            let band = (a.max(1), b.max(a + 1).max(2).min(s.bins));
            if band.0 < band.1 && bands.last().is_none_or(|l| l.0 < band.0) {
                bands.push(band);
            }
            hz = next;
        }
        let rows = s.rows();
        let level = |r: usize| -> Vec<f32> {
            let row = s.row(r);
            bands.iter().map(|(a, b)| row[*a..*b].iter().copied().fold(0.0, f32::max)).collect()
        };
        let mut all: Vec<Vec<f32>> = (0..rows).map(level).collect();
        let deep = bands.iter().filter(|b| (b.0 + b.1) as f64 / 2.0 * s.each < 160.0).count();
        let low: Vec<f32> =
            all.iter().map(|r| r[..deep].iter().map(|v| v * v).sum::<f32>().sqrt()).collect();
        let most_low = super::tones::part_of(&mut low.clone(), 0.95).max(1e-9);
        let struck =
            (0..rows).map(|r| (low[r] - low[r.saturating_sub(3)]).max(0.0) / most_low).collect();
        let most = all.iter().flatten().copied().fold(1e-9f32, f32::max);
        all.iter_mut().flatten().for_each(|v| *v = (1.0 + 1000.0 * *v / most).log10());
        let place = |band: &(usize, usize)| match (band.0 + band.1) as f64 / 2.0 * s.each {
            h if h < 160.0 => 0,
            h if h < 2500.0 => 1,
            _ => 2,
        };
        let group: Vec<usize> = bands.iter().map(place).collect();
        let many: Vec<f32> =
            (0..3).map(|g| group.iter().filter(|k| **k == g).count().max(1) as f32).collect();
        let mut out = [vec![0f32; rows], vec![0f32; rows], vec![0f32; rows]];
        for r in 2..rows {
            for b in 0..bands.len() {
                // What only slides from one band to the next does not begin.
                let before = all[r - 2][b.saturating_sub(1)..(b + 2).min(bands.len())]
                    .iter()
                    .copied()
                    .fold(0.0, f32::max);
                out[group[b]][r] += (all[r][b] - before).max(0.0) / many[group[b]];
            }
        }
        let [low, middle, high] = out.map(|v| stands_out(&v));
        let all = (0..rows).map(|i| low[i] + 1.2 * middle[i] + 0.8 * high[i]).collect();
        Self { low, middle, high, all, struck }
    }

    /// The strongest beginning within some hundredths of a second.
    pub fn near(v: &[f32], at: f64, reach: f64) -> f32 {
        let (a, b) = (
            ((at - reach) / STEP).round().max(0.0) as usize,
            ((at + reach) / STEP).round().max(0.0) as usize,
        );
        v.get(a..(b + 1).min(v.len())).map_or(0.0, |p| p.iter().copied().fold(0.0, f32::max))
    }
}

/// What rises over its surroundings, measured by what is usual there.
fn stands_out(v: &[f32]) -> Vec<f32> {
    let usual = round_about(v, 40);
    let over: Vec<f32> = v.iter().zip(&usual).map(|(v, u)| (v - u).max(0.0)).collect();
    let square: Vec<f32> = over.iter().map(|v| v * v).collect();
    let whole = square.iter().sum::<f32>() / square.len().max(1) as f32;
    let near = round_about(&square, 400);
    over.iter()
        .zip(near)
        .map(|(v, n)| if whole <= 1e-12 { 0.0 } else { v / (n + 0.04 * whole).sqrt() })
        .collect()
}

/// Where one would tap along.
#[derive(Debug, Clone, Default)]
pub struct Pulse {
    /// Beats a minute, from all beats together.
    pub bpm: f64,
    pub beats: Vec<f64>,
    /// How surely, from 0 to 1, these are its beats.
    pub steady: f64,
    /// How much of what begins comes again beat after beat, from 0 to 1 (see
    /// [`super::Piece::has_beat`]).
    pub clear: f64,
    /// Twice or half as many beats a minute, when it can be counted so too,
    /// and how good that is against its own, from 0 to 1.
    pub also: Option<(f64, f64)>,
    pub per_bar: usize,
    /// Which beats begin a bar.
    pub bars: Vec<usize>,
    /// How clearly bars begin there, from 0 to 1.
    pub bar_sure: f64,
    pub between: Option<Between>,
}

/// What lies between two beats.
#[derive(Debug, Clone, Default)]
pub struct Between {
    /// Where the off-beat lies: 0.5 is straight, 0.667 a shuffle.
    pub offbeat: f64,
    /// How much begins at each 48th of a beat, 1 at the beat.
    pub shape: Vec<f32>,
}

fn soft(v: &[f32], reach: i64, wide: f32) -> Vec<f32> {
    let w: Vec<f32> = (-reach..=reach).map(|k| (-0.5 * (k as f32 / wide).powi(2)).exp()).collect();
    let sum: f32 = w.iter().sum();
    (0..v.len() as i64)
        .map(|i| {
            (-reach..=reach)
                .zip(&w)
                .map(|(k, w)| {
                    usize::try_from(i + k).ok().and_then(|j| v.get(j)).map_or(0.0, |v| v * w)
                })
                .sum::<f32>()
                / sum
        })
        .collect()
}

/// How well a row lies on itself when moved, for all moves up to `most` steps.
fn again(v: &[f32], most: usize) -> Vec<f32> {
    use rayon::prelude::*;
    let mean = v.iter().sum::<f32>() / v.len().max(1) as f32;
    let v: Vec<f32> = v.iter().map(|x| x - mean).collect();
    let own = v.iter().map(|x| x * x).sum::<f32>().max(1e-9);
    (0..most.min(v.len()))
        .into_par_iter()
        .map(|lag| {
            let s: f32 = v[..v.len() - lag].iter().zip(&v[lag..]).map(|(a, b)| a * b).sum();
            s / own * v.len() as f32 / (v.len() - lag) as f32
        })
        .collect()
}

fn at(v: &[f32], i: f64) -> f32 {
    let (k, f) = (i.floor() as usize, i.fract() as f32);
    match (v.get(k), v.get(k + 1)) {
        (Some(a), Some(b)) => a * (1.0 - f) + b * f,
        _ => 0.0,
    }
}

/// How people tap: near two beats a second.
fn liked(bpm: f64) -> f64 {
    (-0.5 * ((bpm / 118.0).log2() / 0.85).powi(2)).exp()
}

/// Where a piece's beats lie, not yet counted in bars.
pub(crate) fn beats(b: &Begins, given: Option<f64>) -> Pulse {
    let o = soft(&b.all, 3, 1.2);
    if o.len() < 200 || o.iter().all(|v| *v <= 0.0) {
        return Pulse::default();
    }
    let most = ((o.len() as f64 * 0.6) as usize).min(1300);
    let a = again(&o, most);
    let comb = |bpm: f64| -> f64 {
        let lag = 60.0 / bpm / STEP;
        let (mut s, mut w) = (0.0, 0.0);
        for (k, weigh) in [(1.0, 1.0), (2.0, 0.9), (3.0, 0.7), (4.0, 0.7), (8.0, 0.4)] {
            if lag * k < most as f64 - 2.0 {
                (s, w) = (s + weigh * f64::from(at(&a, lag * k)), w + weigh);
            }
        }
        if w > 0.0 { s / w } else { 0.0 }
    };
    let grid: Vec<f64> =
        (0..700).map(|i| 38.0 * 1.0028f64.powi(i)).filter(|b| *b < 250.0).collect();
    let fits: Vec<f64> = grid.iter().map(|b| comb(*b)).collect();
    let mut tried: Vec<(f64, f64)> = match given {
        Some(bpm) => vec![(1.0, bpm)],
        None => (1..grid.len() - 1)
            .filter(|i| fits[*i] > fits[i - 1] && fits[*i] >= fits[i + 1] && fits[*i] > 0.0)
            .map(|i| (fits[i] * liked(grid[i]), grid[i]))
            .collect(),
    };
    tried.sort_by(|a, b| b.0.total_cmp(&a.0));
    tried.truncate(8);
    let mut best: (f64, Vec<f64>, f64) = (f64::MIN, Vec::new(), 1.0);
    let mut scores: Vec<(f64, f64)> = Vec::new();
    for (_, bpm) in tried {
        let found = follow(&o, bpm);
        let again = comb(bpm) * lines(&o, bpm).powf(0.3);
        // Loud off-beats draw the beats onto them: those half a beat on are
        // tried too.
        let between: Vec<f64> =
            found.windows(2).map(|w| peak_near(&o, (w[0] + w[1]) / 2.0)).collect();
        for (found, own) in [(found, 1.0), (between, 0.9)] {
            let score = own
                * judge(b, &found, again, bpm)
                * (0.85 + 0.15 * (halves(&o, &found) / 0.15).min(1.0));
            scores.push((score, bpm));
            if score > best.0 {
                best = (score, found, bpm);
            }
        }
    }
    let (most, found, own) = best;
    let near = |k: f64| {
        scores
            .iter()
            .filter(move |(_, b)| (b / own / k - 1.0).abs() < 0.03)
            .map(|(s, _)| s / most)
            .fold(0.0, f64::max)
    };
    let also = [2.0, 0.5]
        .map(|k| (own * k, near(k)))
        .into_iter()
        .filter(|a| a.1 > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let mut beats = exactly(b, found);
    // Nobody counts on when nothing begins any more.
    let usual = b.all.iter().sum::<f32>() / b.all.len() as f32;
    let last = beats
        .iter()
        .rposition(|t| Begins::near(&b.all, *t, 0.05) > 1.5 * usual)
        .map_or(0, |i| i + 1);
    beats.truncate(last);
    Pulse { beats, clear: comb(own).clamp(0.0, 1.0), also, ..Pulse::default() }
}

/// How strongly what begins comes again so many times a minute, and with it
/// the two, three and four times as fast that a beat brings along.
fn lines(o: &[f32], bpm: f64) -> f64 {
    use rayon::prelude::*;
    let mean = o.iter().sum::<f32>() / o.len() as f32;
    let long = o.len() as f64 * STEP;
    // How high the line of a pace is, a little to each side of it: a played
    // piece is never quite even.
    let one = |bpm: f64| -> f64 {
        let wave = |k: i32| -> f64 {
            let turn = std::f64::consts::TAU * (bpm / 60.0 + f64::from(k) * 0.5 / long) * STEP;
            let (mut c, mut s) = (0.0, 0.0);
            for (i, v) in o.iter().enumerate() {
                let (sin, cos) = (i as f64 * turn).sin_cos();
                (c, s) = (c + f64::from(v - mean) * cos, s + f64::from(v - mean) * sin);
            }
            (c * c + s * s).sqrt()
        };
        (-3..=3).map(wave).fold(0.0, f64::max) / o.len() as f64
    };
    [(1.0, 1.0), (2.0, 0.86), (3.0, 0.43), (4.0, 0.45), (0.5, 0.22), (1.5, 0.17), (5.0, 0.2)]
        .par_iter()
        .map(|(k, w)| w * one(bpm * k))
        .sum()
}

/// How much begins half-way between beats against on them: where nothing
/// does, each second beat may be one too many.
fn halves(o: &[f32], beats: &[f64]) -> f64 {
    let (mut on, mut off) = (0.0, 0.0);
    for w in beats.windows(2) {
        let near = |k: i32| {
            f64::from(Begins::near(o, w[0] + (w[1] - w[0]) * (0.42 + 0.05 * f64::from(k)), 0.012))
        };
        on += f64::from(Begins::near(o, w[0], 0.03)).powf(1.8);
        off += (0..=6).map(near).fold(0.0, f64::max).powf(1.8);
    }
    off / f64::max(on, 1e-9)
}

/// Where most begins within some hundredths of a second.
fn peak_near(o: &[f32], t: f64) -> f64 {
    let i = (t / STEP).round() as i64;
    let own = |k: i64| usize::try_from(k).ok().and_then(|k| o.get(k)).copied().unwrap_or(0.0);
    let k = (i - 4..=i + 4).max_by(|a, b| own(*a).total_cmp(&own(*b))).unwrap_or(i);
    let [a, m, c] = [own(k - 1), own(k), own(k + 1)];
    let bend = a - 2.0 * m + c;
    if m <= 0.0 || m < a || m < c || bend > -1e-6 {
        return t;
    }
    (k as f64 + f64::from(((a - c) / (2.0 * bend)).clamp(-0.5, 0.5))) * STEP
}

/// How likely these are the beats one taps, and not each second one or the
/// half ones.
fn judge(b: &Begins, beats: &[f64], comb: f64, bpm: f64) -> f64 {
    if beats.len() < 4 {
        return f64::MIN;
    }
    let usual = f64::from(b.all.iter().sum::<f32>() / b.all.len() as f32).max(1e-9);
    let of = |v: &[f32]| -> Vec<f64> {
        beats.iter().map(|t| f64::from(Begins::near(v, *t, 0.03))).collect()
    };
    let (all, low) = (of(&b.all), of(&b.low));
    let high: Vec<f64> = of(&b.high).iter().zip(of(&b.middle)).map(|(a, b)| a + b).collect();
    let on = all.iter().sum::<f64>() / all.len() as f64 / usual;
    // Every second beat against those between, in stretches of 16 so that a
    // beat too many does not turn it over.
    let spread = |v: &[f64]| {
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt().max(1e-9)
    };
    let (wide_low, wide_high) = (spread(&low), spread(&high));
    let lean = |v: &[f64]| {
        v.iter().enumerate().map(|(i, x)| if i % 2 == 0 { *x } else { -x }).sum::<f64>() * 2.0
            / v.len() as f64
    };
    let (mut turns, mut weak, mut parts) = (0.0, 0.0, 0.0);
    for i in (0..beats.len()).step_by(16) {
        let part = i..(i + 16).min(beats.len());
        let part = if part.len() % 2 == 1 { part.start..part.end - 1 } else { part };
        if part.len() < 8 {
            continue;
        }
        // A low drum on one beat, a bright one on the next: they take turns.
        let (l, h) = (lean(&low[part.clone()]) / wide_low, lean(&high[part.clone()]) / wide_high);
        turns += (-l * h).max(0.0).sqrt();
        // All of it on each second beat: these are beats and half beats.
        let a = &all[part];
        weak += lean(a).abs() / (2.0 * a.iter().sum::<f64>() / a.len() as f64).max(1e-9);
        parts += 1.0;
    }
    let (turns, weak) = if parts > 0.0 { (turns / parts, weak / parts) } else { (0.0, 0.0) };
    // Low drums fall on beats; where many fall between them, two thirds of
    // the pace were taken for the whole.
    let (mut hit, mut every) = (0.0, 1e-9);
    let mut next = 0;
    for i in 1..b.low.len().saturating_sub(1) {
        let v = b.low[i];
        if v < 1.5 || v < b.low[i - 1] || v <= b.low[i + 1] {
            continue;
        }
        let t = i as f64 * STEP;
        while next + 1 < beats.len() && (beats[next + 1] - t).abs() <= (beats[next] - t).abs() {
            next += 1;
        }
        every += f64::from(v);
        if (beats[next] - t).abs() < 0.045 {
            hit += f64::from(v);
        }
    }
    let under = hit / every;
    comb * liked(bpm)
        * (0.5 + 0.5 * (on / 6.0).min(1.2))
        * (1.0 + 0.4 * turns.min(1.5))
        * (1.0 - 0.9 * weak.min(1.0))
        * (0.55 + 0.45 * under)
}

/// Goes through the piece from beat to beat: each on something that begins,
/// about as far from the last as the pace says.
fn follow(o: &[f32], bpm: f64) -> Vec<f64> {
    let first = 60.0 / bpm / STEP;
    // What a beat that comes too early or too late costs: enough to keep a
    // piece from going over to its off-beats.
    const TIGHT: f32 = 400.0;
    let pace = pace(o, first);
    let spread = (o.iter().map(|v| v * v).sum::<f32>() / o.len() as f32).sqrt().max(1e-9);
    let n = o.len();
    let mut sum = vec![0f32; n];
    let mut from = vec![usize::MAX; n];
    for i in 0..n {
        let p = f64::from(pace[i]);
        let (a, z) = ((p * 0.55) as usize, (p * 1.9) as usize);
        let mut best = (f32::MIN, usize::MAX);
        for d in a.max(1)..=z {
            let Some(j) = i.checked_sub(d) else { break };
            let off = (d as f64 / p).ln() as f32;
            let s = sum[j] - TIGHT * off * off;
            if s > best.0 {
                best = (s, j);
            }
        }
        let own = o[i] / spread;
        sum[i] = own;
        if best.1 != usize::MAX && best.0 > 0.0 {
            sum[i] += best.0;
            from[i] = best.1;
        }
    }
    let last = n.saturating_sub((first * 1.2) as usize);
    let Some(mut i) = (last..n).max_by(|a, b| sum[*a].total_cmp(&sum[*b])) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    loop {
        // The top of the curve through three steps.
        let own = |k: i64| {
            usize::try_from(i as i64 + k).ok().and_then(|k| o.get(k)).copied().unwrap_or(0.0)
        };
        let [a, b, c] = [own(-1), own(0), own(1)];
        let bend = a - 2.0 * b + c;
        let off = if bend < -1e-6 { ((a - c) / (2.0 * bend)).clamp(-0.5, 0.5) } else { 0.0 };
        out.push((i as f64 + f64::from(off)) * STEP);
        if from[i] == usize::MAX {
            break;
        }
        i = from[i];
    }
    out.reverse();
    out
}

/// Steps from beat to beat at each moment: a piece may hurry and drag.
fn pace(o: &[f32], first: f64) -> Vec<f32> {
    let n = o.len();
    let half = 500usize;
    let every = 100usize;
    let grid: Vec<f64> = (-12..=12).map(|k| first * 1.01f64.powi(k)).collect();
    let mut rows: Vec<Vec<f32>> = Vec::new();
    let mut at_row = 0;
    while at_row * every < n {
        let c = at_row * every;
        let part = &o[c.saturating_sub(half)..(c + half).min(n)];
        let a = again(part, (first * 4.6) as usize);
        rows.push(
            grid.iter()
                .map(|p| {
                    [(1.0, 1.0f32), (2.0, 0.9), (4.0, 0.8)]
                        .iter()
                        .map(|(k, w)| w * at(&a, p * k))
                        .sum::<f32>()
                })
                .collect(),
        );
        at_row += 1;
    }
    // The way through these that fits best and turns slowly.
    let m = grid.len();
    let mut sum = rows[0].clone();
    let mut back: Vec<Vec<u8>> = Vec::new();
    for row in &rows[1..] {
        let mut next = vec![0f32; m];
        let mut from = vec![0u8; m];
        for k in 0..m {
            let (v, j) = (k.saturating_sub(3)..(k + 4).min(m))
                .map(|j| (sum[j] - 0.06 * (j as f32 - k as f32).powi(2), j))
                .fold((f32::MIN, 0), |a, b| if b.0 > a.0 { b } else { a });
            next[k] = v + row[k];
            from[k] = j as u8;
        }
        sum = next;
        back.push(from);
    }
    let mut k = (0..m).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(m / 2);
    let mut way = vec![k; rows.len()];
    for r in (0..back.len()).rev() {
        k = back[r][k] as usize;
        way[r] = k;
    }
    (0..n)
        .map(|i| {
            let x = i as f64 / every as f64;
            let (a, f) = ((x as usize).min(way.len() - 1), x.fract());
            let b = (a + 1).min(way.len() - 1);
            (grid[way[a]] * (1.0 - f) + grid[way[b]] * f) as f32
        })
        .collect()
}

/// Beats lie on a line that bends slowly: each is put where its neighbours
/// and what begins there say together.
fn exactly(b: &Begins, beats: Vec<f64>) -> Vec<f64> {
    /// A window sees a beginning a little before its middle.
    const EARLY: f64 = 0.0;
    let n = beats.len();
    if n < 4 {
        return beats;
    }
    let weight: Vec<f64> =
        beats.iter().map(|t| f64::from(Begins::near(&b.all, *t, 0.02)).min(6.0) + 0.05).collect();
    let mut out = beats.clone();
    for (i, out) in out.iter_mut().enumerate() {
        let (a, z) = (i.saturating_sub(4), (i + 5).min(n));
        // A straight line through the beats round it, twice: what lies far
        // off the first one counts less in the second.
        let mut trust: Vec<f64> =
            (a..z).map(|k| weight[k] * (1.0 - (k as f64 - i as f64).abs() / 6.0)).collect();
        for round in 0..3 {
            let (mut w, mut x, mut y) = (0.0, 0.0, 0.0);
            for (t, k) in trust.iter().zip(a..z) {
                (w, x, y) = (w + t, x + t * k as f64, y + t * beats[k]);
            }
            let (x, y) = (x / w, y / w);
            let (mut xy, mut xx) = (0.0, 0.0);
            for (t, k) in trust.iter().zip(a..z) {
                (xy, xx) =
                    (xy + t * (k as f64 - x) * (beats[k] - y), xx + t * (k as f64 - x).powi(2));
            }
            let slope = xy / xx.max(1e-9);
            *out = y + slope * (i as f64 - x);
            if round < 2 {
                for (t, k) in trust.iter_mut().zip(a..z) {
                    let off = beats[k] - (y + slope * (k as f64 - x));
                    *t = weight[k] * (1.0 - (k as f64 - i as f64).abs() / 6.0)
                        / (1.0 + (off / 0.012).powi(2));
                }
            }
        }
    }
    out.iter().map(|t| (t + EARLY).max(0.0)).collect()
}

/// By how much each value lies above the usual, counted in usual spreads.
fn apart(v: &[f64]) -> Vec<f64> {
    let n = v.len().max(1) as f64;
    let m = v.iter().sum::<f64>() / n;
    let s = (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt();
    v.iter().map(|x| if s > 1e-9 { ((x - m) / s).clamp(-2.5, 3.5) } else { 0.0 }).collect()
}

impl Pulse {
    /// The middle of the way from beat to beat round a moment.
    pub fn beat(&self) -> f64 {
        60.0 / self.bpm.max(1e-9)
    }

    /// Where bars begin, and where the last one ends. What comes before the
    /// first one is part of one, too; without beats, every two seconds.
    pub(crate) fn edges(&self, seconds: f64) -> Vec<f64> {
        let mut out: Vec<f64> = self.bars.iter().map(|b| self.beats[*b]).collect();
        let long = self.beat() * self.per_bar as f64;
        let (Some(first), Some(last)) = (out.first().copied(), out.last().copied()) else {
            return (0..=(seconds / 2.0).ceil() as usize)
                .map(|i| (i as f64 * 2.0).min(seconds))
                .collect();
        };
        let before = (1..)
            .map(|k| first - f64::from(k) * long)
            .take_while(|t| *t > -0.6 * long)
            .map(|t| t.max(0.0));
        out.splice(0..0, before.collect::<Vec<_>>().into_iter().rev());
        out.push((last + long).min(seconds.max(last + 0.1)));
        out
    }

    /// Counts the bars and looks between the beats. `fits` tells how well
    /// chords go with bars between such edges.
    pub(crate) fn count(
        &mut self,
        b: &Begins,
        notes: &Looks,
        given: Option<usize>,
        fits: impl Fn(&[f64]) -> f64,
    ) {
        let n = self.beats.len();
        self.per_bar = given.unwrap_or(4);
        if n < 4 {
            *self = Self { per_bar: self.per_bar, ..Self::default() };
            return;
        }
        // A straight line through all beats gives the pace; a piece that
        // hurries has its middle one.
        let steps: Vec<f64> = self.beats.windows(2).map(|w| w[1] - w[0]).collect();
        self.bpm = 60.0 * (n - 1) as f64 / (self.beats[n - 1] - self.beats[0]);
        self.also =
            self.also.map(|a| (if a.0 > self.bpm { self.bpm * 2.0 } else { self.bpm / 2.0 }, a.1));
        let mean = steps.iter().sum::<f64>() / steps.len() as f64;
        let usual = f64::from(b.all.iter().sum::<f32>() / b.all.len() as f32).max(1e-9);
        let on = self
            .beats
            .iter()
            .filter(|t| f64::from(Begins::near(&b.all, **t, 0.03)) > 1.5 * usual)
            .count() as f64
            / n as f64;
        let even = 1.0
            - (steps.iter().map(|s| (s - mean).abs()).sum::<f64>() / steps.len() as f64 / mean
                * 8.0)
                .min(1.0);
        self.steady = (on * (0.4 + 0.6 * even)).clamp(0.0, 1.0);
        self.between = between(b, &self.beats);

        // What tells a bar's first beat: the harmony and the bass change
        // there, a low drum sounds, and the bright one does not.
        let new: Vec<f64> = (0..n).map(|i| notes.changes(&self.beats, i)).collect();
        let low: Vec<f64> =
            self.beats.iter().map(|t| f64::from(Begins::near(&b.low, *t, 0.03))).collect();
        let high: Vec<f64> = self
            .beats
            .iter()
            .map(|t| f64::from(Begins::near(&b.high, *t, 0.03) + Begins::near(&b.middle, *t, 0.03)))
            .collect();
        let (new, low, high) = (apart(&new), apart(&low), apart(&high));
        // The bright drum only says which of two beats it is, not which half.
        let bright = |i: usize| -> f64 {
            let near = [i.checked_sub(1), Some(i + 1)]
                .into_iter()
                .flatten()
                .filter_map(|k| high.get(k))
                .collect::<Vec<_>>();
            (high[i] - near.iter().copied().sum::<f64>() / near.len().max(1) as f64)
                .clamp(-1.0, 1.0)
        };
        let one: Vec<f64> = (0..n).map(|i| new[i] + 0.45 * low[i] - 0.35 * bright(i)).collect();
        let metres: Vec<usize> = given.map_or_else(|| vec![4, 3], |g| vec![g]);
        let mut best = (f64::MIN, 4, Vec::new(), 0.0);
        for m in metres {
            // Chords fit best when the bars are the right ones.
            let fits: Vec<f64> = (0..m)
                .map(|k| fits(&self.beats.iter().skip(k).step_by(m).copied().collect::<Vec<_>>()))
                .collect();
            let mean = fits.iter().sum::<f64>() / m as f64;
            let one: Vec<f64> =
                one.iter().enumerate().map(|(i, v)| v + 2.0 * (fits[i % m] - mean)).collect();
            let (sum, bars) = count(&one, m);
            // By chance the sum grows with the root of the number of bars.
            let clear = sum / (n as f64 / m as f64).sqrt() / (1.0 - 1.0 / m as f64).sqrt();
            let clear = if m == 4 { clear * 1.12 + 0.2 } else { clear }
                + 4.0 * fits.iter().copied().fold(f64::MIN, f64::max);
            if clear > best.0 {
                best = (clear, m, bars, sum / (n as f64 / m as f64));
            }
        }
        (self.per_bar, self.bars) = (best.1, best.2);
        self.bar_sure = (best.3 / 1.6).clamp(0.0, 1.0);
    }
}

/// Bars of `m` beats that begin where it speaks most for it. Now and then a
/// beat may be one too many or too few.
fn count(one: &[f64], m: usize) -> (f64, Vec<usize>) {
    const SLIP: f64 = 7.0;
    let n = one.len();
    let mut sum: Vec<f64> = (0..m).map(|k| if k == 0 { one[0] } else { 0.0 }).collect();
    let mut back: Vec<Vec<usize>> = Vec::new();
    for v in &one[1..] {
        let most = (0..m).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
        let mut next = vec![0.0; m];
        let mut from = vec![0; m];
        for k in 0..m {
            let usual = (k + m - 1) % m;
            let (s, f) = if sum[most] - SLIP > sum[usual] {
                (sum[most] - SLIP, most)
            } else {
                (sum[usual], usual)
            };
            next[k] = s + if k == 0 { *v } else { 0.0 };
            from[k] = f;
        }
        sum = next;
        back.push(from);
    }
    let mut k = (0..m).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
    let total = sum[k];
    let mut bars = Vec::new();
    for i in (0..n).rev() {
        if k == 0 {
            bars.push(i);
        }
        if i > 0 {
            k = back[i - 1][k];
        }
    }
    bars.reverse();
    (total, bars)
}

/// What begins at each 48th of a beat, over all beats, and the off-beat.
fn between(b: &Begins, beats: &[f64]) -> Option<Between> {
    const PARTS: usize = 48;
    let o = soft(&b.all, 2, 0.8);
    let mut shape = vec![0f32; PARTS];
    for w in beats.windows(2) {
        for (k, s) in shape.iter_mut().enumerate() {
            *s += at(&o, (w[0] + (w[1] - w[0]) * k as f64 / PARTS as f64) / STEP);
        }
    }
    let top = shape[0].max(shape[1]).max(shape[PARTS - 1]).max(1e-9);
    shape.iter_mut().for_each(|s| *s /= top);
    // From a little before the middle to just behind two thirds: three
    // quarters is a sixteenth, no off-beat.
    let mean = shape.iter().sum::<f32>() / PARTS as f32;
    // Where nothing else begins, a quiet hat is enough.
    let usual = super::tones::part_of(&mut shape[6..PARTS - 6].to_vec(), 0.5);
    let least = (mean * 1.15).max((4.0 * usual + 0.05).min(0.12));
    let tops = (PARTS * 42 / 100..=PARTS * 71 / 100)
        .filter(|i| shape[*i] >= shape[i - 1] && shape[*i] >= shape[i + 1] && shape[*i] > least);
    let Some(i) = tops.max_by(|a, b| shape[*a].total_cmp(&shape[*b])) else {
        return Some(Between { offbeat: 0.0, shape });
    };
    let [a, m, c] = [shape[i - 1], shape[i], shape[i + 1]];
    let off = ((a - c) / (2.0 * (a - 2.0 * m + c)).min(-1e-9)).clamp(-0.5, 0.5);
    Some(Between { offbeat: (i as f64 + f64::from(off)) / PARTS as f64, shape })
}
