//! The parts of a piece: where it changes, and which parts are alike.

use rayon::prelude::*;

use super::beat::{Begins, Pulse, STEP};
use super::{Spectra, round_about};

/// A part of a piece.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub from: f64,
    pub to: f64,
    /// Parts that are alike have the same letter.
    pub name: String,
    pub bars: usize,
    /// How loud its low, middle and high sounds are against the whole piece,
    /// in dB.
    pub against: [f64; 3],
    /// How much begins in it against the whole piece; 1 is as usual.
    pub busy: f64,
    /// The share of its beats on which a low sound strikes: a bass drum, or a
    /// bass that begins anew.
    pub struck: f64,
}

/// Bands of the sound, in thirds of what a bar is like.
const COLOURS: usize = 12;
/// A bar's drums and notes are looked at in so many steps.
const STEPS: usize = 8;
/// A low sound that rises by this much of a loud one within three hundredths
/// of a second strikes.
const STRIKES: f32 = 0.3;
/// Fewer bars than this are no part.
const SHORTEST: usize = 3;

/// What each bar is like: its colours in dB, how much begins, and where in
/// the bar low and bright sounds begin.
fn bars_like(s: &Spectra, b: &Begins, cuts: &[f64], bar: f64, seconds: f64) -> Vec<Vec<f64>> {
    let edge = |k: usize| 45.0 * (10_000.0f64 / 45.0).powf(k as f64 / COLOURS as f64);
    (0..cuts.len())
        .into_par_iter()
        .map(|i| {
            let (from, to) =
                (cuts[i], cuts.get(i + 1).copied().unwrap_or((cuts[i] + bar).min(seconds)));
            let mut v: Vec<f64> =
                (0..COLOURS).map(|k| level(s, from, to, edge(k), edge(k + 1))).collect();
            let mean = |v: &[f32], a: f64, z: f64| -> f64 {
                let (a, z) = ((a / STEP) as usize, ((z / STEP) as usize).min(v.len()));
                v.get(a..z)
                    .filter(|p| !p.is_empty())
                    .map_or(0.0, |p| f64::from(p.iter().sum::<f32>()) / p.len() as f64)
            };
            // How much begins, as a ratio.
            v.extend([&b.low, &b.middle, &b.high].map(|w| 6.0 * (mean(w, from, to) + 0.05).log2()));
            for w in [&b.low, &b.high] {
                for k in 0..STEPS {
                    let at = from + (to - from) * k as f64 / STEPS as f64;
                    v.push(4.0 * f64::from(Begins::near(w, at, 0.03)).min(4.0) / 4.0);
                }
            }
            v
        })
        .collect()
}

/// Loudness of a band over a stretch, in dB.
fn level(s: &Spectra, from: f64, to: f64, lo: f64, hi: f64) -> f64 {
    let last = s.rows().saturating_sub(1);
    let (a, z) = (((from / s.hop) as usize).min(last), ((to / s.hop) as usize).min(last));
    let p = ((lo / s.each).round() as usize).clamp(1, s.bins - 1);
    let q = ((hi / s.each).round() as usize).clamp(p + 1, s.bins);
    let sum: f64 =
        (a..=z.max(a)).map(|r| s.row(r)[p..q].iter().map(|v| f64::from(v * v)).sum::<f64>()).sum();
    (10.0 * (sum / (z.max(a) - a + 1) as f64 + 1e-10).log10()).max(-70.0)
}

/// Bars in a row, summed up so that the spread of any stretch is quick to
/// tell.
struct Rows {
    sums: Vec<Vec<f64>>,
    squares: Vec<f64>,
}

impl Rows {
    fn of(v: &[Vec<f64>]) -> Self {
        let many = v.first().map_or(0, Vec::len);
        let (mut sums, mut squares) = (vec![vec![0.0; many]], vec![0.0]);
        for row in v {
            let last = &sums[sums.len() - 1];
            let next = last.iter().zip(row).map(|(a, b)| a + b).collect();
            sums.push(next);
            squares.push(squares[squares.len() - 1] + row.iter().map(|x| x * x).sum::<f64>());
        }
        Self { sums, squares }
    }

    /// Sum, squares and count of a stretch.
    fn part(&self, a: usize, z: usize) -> Group {
        Group {
            sum: self.sums[z].iter().zip(&self.sums[a]).map(|(z, a)| z - a).collect(),
            square: self.squares[z] - self.squares[a],
            n: (z - a) as f64,
        }
    }
}

#[derive(Clone)]
struct Group {
    sum: Vec<f64>,
    square: f64,
    n: f64,
}

impl Group {
    /// How far its bars lie from their mean, all together.
    fn spread(&self) -> f64 {
        (self.square - self.sum.iter().map(|s| s * s).sum::<f64>() / self.n.max(1.0)).max(0.0)
    }

    fn with(&self, other: &Self) -> Self {
        Self {
            sum: self.sum.iter().zip(&other.sum).map(|(a, b)| a + b).collect(),
            square: self.square + other.square,
            n: self.n + other.n,
        }
    }
}

/// The parts, at bars; none when there are too few bars.
pub(crate) fn parts(x: &[f32], rate: f64, b: &Begins, pulse: &Pulse, seconds: f64) -> Vec<Part> {
    let mut cuts: Vec<f64> = pulse.bars.iter().map(|i| pulse.beats[*i]).collect();
    if cuts.len() < 2 * SHORTEST {
        return Vec::new();
    }
    let bar = pulse.beat() * pulse.per_bar as f64;
    if cuts[0] > bar * 0.6 {
        cuts.insert(0, 0.0);
    }
    let s = Spectra::of(x, rate, 0.046, 0.05, 10_500.0);
    // What only fades away at the end belongs to the part before it.
    let whole = level(&s, cuts[0], seconds, 45.0, 10_000.0);
    while cuts.len() > 2 * SHORTEST {
        let last = cuts[cuts.len() - 1];
        if seconds - last > bar * 0.8
            && level(&s, last, (last + bar).min(seconds), 45.0, 10_000.0) > whole - 12.0
        {
            break;
        }
        cuts.pop();
    }
    let n = cuts.len();
    let mut like = bars_like(&s, b, &cuts, bar, seconds);
    let many = like[0].len();
    // Each property is measured by how much it changes from bar to bar
    // anyway; what a bar has in colours, drums and fullness counts alike.
    for k in 0..many {
        let mut steps: Vec<f64> = like.windows(2).map(|w| (w[1][k] - w[0][k]).abs()).collect();
        let half = steps.len() / 2;
        let noise = *steps.select_nth_unstable_by(half, f64::total_cmp).1 / 0.6745 / 2f64.sqrt();
        let weigh = if k < COLOURS + 3 { 1.0 } else { 0.5 };
        like.iter_mut().for_each(|r| r[k] *= weigh / noise.max(0.8));
    }
    let rows = Rows::of(&like);

    // The cuts that leave the bars of each stretch most alike, for a price
    // for each new stretch.
    let price = 0.6 * many as f64 * (n as f64).ln();
    let mut best = vec![f64::INFINITY; n + 1];
    let mut from = vec![0usize; n + 1];
    best[0] = 0.0;
    for z in SHORTEST..=n {
        for a in 0..=z - SHORTEST {
            if best[a].is_finite() {
                // Parts are mostly 4, 8 or 16 bars long.
                let odd = if z == n || a == 0 { 0.0 } else { [0.0, 0.25, 0.12, 0.25][(z - a) % 4] };
                let v = best[a] + rows.part(a, z).spread() + price * (1.0 + odd);
                if v < best[z] {
                    (best[z], from[z]) = (v, a);
                }
            }
        }
    }
    let mut ends = vec![n];
    while ends[ends.len() - 1] > 0 {
        ends.push(from[ends[ends.len() - 1]]);
    }
    ends.reverse();
    let stretches: Vec<(usize, usize)> = ends.windows(2).map(|w| (w[0], w[1])).collect();

    // Stretches that are alike belong together: the two nearest are joined
    // as long as that costs less than having one kind more.
    let mut kinds: Vec<(Group, Vec<usize>)> =
        stretches.iter().enumerate().map(|(i, (a, z))| (rows.part(*a, *z), vec![i])).collect();
    let dear = 0.8 * many as f64 * (n as f64).ln();
    while kinds.len() > 1 {
        let mut nearest = (f64::INFINITY, 0, 0);
        for i in 0..kinds.len() {
            for j in i + 1..kinds.len() {
                let more = kinds[i].0.with(&kinds[j].0).spread()
                    - kinds[i].0.spread()
                    - kinds[j].0.spread();
                // By how much two bars of them differ, whatever their number.
                let each = more * (1.0 / kinds[i].0.n + 1.0 / kinds[j].0.n) * 4.0;
                if each < nearest.0 {
                    nearest = (each, i, j);
                }
            }
        }
        if nearest.0 > dear {
            break;
        }
        let (group, members) = kinds.remove(nearest.2);
        kinds[nearest.1].0 = kinds[nearest.1].0.with(&group);
        kinds[nearest.1].1.extend(members);
    }
    let kind = |i: usize| kinds.iter().position(|k| k.1.contains(&i)).unwrap_or(0);

    // Neighbours of one kind are one part; letters in the order they come.
    let mut order: Vec<usize> = Vec::new();
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for (i, (a, z)) in stretches.iter().enumerate() {
        let k = kind(i);
        let letter = order.iter().position(|o| *o == k).unwrap_or_else(|| {
            order.push(k);
            order.len() - 1
        });
        match out.last_mut() {
            Some(last) if last.2 == letter => last.1 = *z,
            _ => out.push((*a, *z, letter)),
        }
    }
    let bands = [[30.0, 160.0], [160.0, 2500.0], [2500.0, 10_000.0]];
    let whole = bands.map(|[lo, hi]| level(&s, 0.0, seconds, lo, hi));
    let news = round_about(&b.all, 0);
    let usual = news.iter().sum::<f32>() / news.len().max(1) as f32;
    out.iter()
        .map(|(a, z, letter)| {
            let (from, to) =
                (if *a == 0 { 0.0 } else { cuts[*a] }, if *z == n { seconds } else { cuts[*z] });
            let (i, j) = ((from / STEP) as usize, ((to / STEP) as usize).min(news.len()));
            let own = news.get(i..j).map_or(0.0, |v| v.iter().sum::<f32>() / v.len().max(1) as f32);
            Part {
                from,
                to,
                name: char::from(b'A' + (letter % 26) as u8).to_string(),
                bars: z - a,
                against: [0, 1, 2]
                    .map(|g| level(&s, from, to, bands[g][0], bands[g][1]) - whole[g]),
                busy: f64::from(own / usual.max(1e-9)),
                struck: {
                    let beats: Vec<f64> = pulse
                        .beats
                        .iter()
                        .copied()
                        .filter(|t| (from - 0.05..to - 0.05).contains(t))
                        .collect();
                    beats.iter().filter(|t| Begins::near(&b.struck, **t, 0.03) > STRIKES).count()
                        as f64
                        / beats.len().max(1) as f64
                },
            }
        })
        .collect()
}
