//! The chords of whole and half bars, by what the bass plays first and by
//! what sounds above it. A chord that comes again speaks for itself: what all
//! its bars have in common decides its kind.

use super::chord::Chord;
use super::tones::{Row, Tones, part_of};
use crate::hear::NAMES;

/// What a stretch holds: the notes of its bass, and of what lies above.
#[derive(Clone)]
struct Part {
    from: f64,
    to: f64,
    bass: [f32; 12],
    above: [f32; 12],
}

fn most(v: &[f32; 12]) -> (usize, f32) {
    (0..12).map(|k| (k, v[k])).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0))
}

/// A piece's harmony, half a bar at a time.
struct Halves<'a> {
    t: &'a Tones,
    bass: &'a [u8],
    /// What counts as a loud tone.
    scale: f32,
    parts: Vec<Part>,
    roots: Vec<usize>,
    /// How well the roots fit, on average.
    fit: f32,
}

impl<'a> Halves<'a> {
    fn of(t: &'a Tones, bass: &'a [u8], edges: &[f64]) -> Self {
        let mut tops: Vec<f32> =
            t.all.iter().map(|r| r[45..68].iter().copied().fold(0.0, f32::max)).collect();
        let mut out = Self {
            t,
            bass,
            scale: part_of(&mut tops, 0.8).max(1e-6),
            parts: Vec::new(),
            roots: Vec::new(),
            fit: 0.0,
        };
        let halves = edges
            .windows(2)
            .flat_map(|w| [(w[0], (w[0] + w[1]) / 2.0), ((w[0] + w[1]) / 2.0, w[1])]);
        out.parts = halves.map(|(a, b)| out.look(a, b)).collect();
        out.way();
        out
    }

    fn place(&self, s: f64) -> usize {
        ((s / self.t.hop).round() as usize).min(self.t.all.len())
    }

    /// How strongly each note sounds over a stretch; loud tones do not
    /// outweigh the rest.
    fn mean(&self, from: f64, to: f64) -> Row {
        let (i, j) = (self.place(from), self.place(to));
        let mut out = [0f32; 128];
        for k in i..j {
            let (all, tight) = (&self.t.all[k], &self.t.tight[k]);
            for (n, o) in out.iter_mut().enumerate() {
                *o += ((0.22 * all[n] + 0.78 * tight[n]) / self.scale * 3.2).min(1.0);
            }
        }
        out.map(|v| v / (j - i).max(1) as f32)
    }

    fn look(&self, from: f64, to: f64) -> Part {
        let (i, j) = (self.place(from), self.place(to));
        let mut low = [0f32; 12];
        for k in i..j {
            // The first note of a bar names its chord.
            if self.bass[k] > 0 {
                low[usize::from(self.bass[k]) % 12] +=
                    0.47 + 2.0 * (-5.0 * (k - i) as f32 / (j - i) as f32).exp();
            }
        }
        let all = low.iter().sum::<f32>().max(0.35 * (j - i) as f32).max(1e-6);
        let a = self.mean(from, to);
        let above = std::array::from_fn(|k| {
            a[48 + k] + 0.55 * a[60 + k] + 0.16 * a[72 + k] + 0.23 * a[36 + k]
        });
        Part { from, to, bass: low.map(|v| v / all), above }
    }

    /// The root of each half: one that changes on a bar line is usual, one
    /// that changes within a bar must be clear.
    fn way(&mut self) {
        const WITHIN: f32 = 1.1;
        const OVER: f32 = 0.1;
        let mut sum = [0f32; 12];
        let mut back: Vec<[usize; 12]> = Vec::new();
        for (i, p) in self.parts.iter().enumerate() {
            let cost = if i % 2 == 1 { WITHIN } else { OVER };
            let best = most(&sum);
            let from: [usize; 12] =
                std::array::from_fn(|k| if sum[k] >= best.1 - cost { k } else { best.0 });
            let own = p.rate(i % 2 == 1);
            sum =
                std::array::from_fn(|k| own[k] + if from[k] == k { sum[k] } else { best.1 - cost });
            back.push(from);
        }
        let (mut at, sum) = most(&sum);
        self.fit = sum / self.parts.len().max(1) as f32;
        self.roots = vec![0; self.parts.len()];
        for i in (0..self.parts.len()).rev() {
            self.roots[i] = at;
            at = back[i][at];
        }
    }
}

impl Part {
    /// How well each root goes with it. The bass names the chord at the start
    /// of a bar; in its second half it may walk on.
    fn rate(&self, second: bool) -> [f32; 12] {
        let says = if second { 0.7 } else { 1.36 };
        let top = most(&self.above).1 + 1e-8;
        let f = |k: usize| self.above[k % 12] / top;
        std::array::from_fn(|k| {
            says * self.bass[k] + 0.69 * f(k) + 0.54 * f(k + 7) + 0.34 * f(k + 3).max(f(k + 4))
        })
    }
}

fn alike(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let dot = |a: &[f32; 12], b: &[f32; 12]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    dot(a, b) / ((dot(a, a) * dot(b, b)).sqrt() + 1e-9)
}

/// How well chords go with bars between such edges.
pub(crate) fn fits(t: &Tones, bass: &[u8], edges: &[f64]) -> f64 {
    f64::from(Halves::of(t, bass, edges).fit)
}

/// The chords between the edges of bars; `bass` is the note it plays in each
/// look.
pub(crate) fn chords(t: &Tones, bass: &[u8], edges: &[f64]) -> Vec<Chord> {
    let h = Halves::of(t, bass, edges);
    let mean = |a: f64, b: f64| h.mean(a, b);
    // Two alike halves are one bar.
    let (mut parts, mut roots): (Vec<Part>, Vec<usize>) = (Vec::new(), Vec::new());
    for (i, w) in edges.windows(2).enumerate() {
        let (a, b) = (h.roots[2 * i], h.roots[2 * i + 1]);
        if a == b && alike(&h.parts[2 * i].above, &h.parts[2 * i + 1].above) > 0.6 {
            parts.push(h.look(w[0], w[1]));
            roots.push(a);
        } else {
            parts.extend([h.parts[2 * i].clone(), h.parts[2 * i + 1].clone()]);
            roots.extend([a, b]);
        }
    }
    let voiced: Vec<Row> = parts.iter().map(|p| mean(p.from, p.to)).collect();
    let quarter = |p: &Part| -> Row {
        let all: Vec<Row> = (0..4)
            .map(|q| {
                mean(
                    p.from + (p.to - p.from) * f64::from(q) / 4.0,
                    p.from + (p.to - p.from) * f64::from(q + 1) / 4.0,
                )
            })
            .collect();
        std::array::from_fn(|n| all.iter().map(|r| r[n]).fold(f32::MAX, f32::min))
    };
    let kept: Vec<Row> = parts.iter().map(quarter).collect();
    // A piece of power chords has no thirds anywhere.
    let mut thirds: Vec<f32> =
        voiced.iter().zip(&roots).map(|(a, r)| a[51 + r].max(a[52 + r])).collect();
    let mut steady: Vec<f32> = parts.iter().map(|p| most(&p.bass).1).collect();
    let bare =
        !parts.is_empty() && part_of(&mut thirds, 0.5) < 0.28 && part_of(&mut steady, 0.5) > 0.84;
    let mut out: Vec<Chord> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let r = roots[i];
        let own: Vec<usize> = (0..parts.len()).filter(|j| roots[*j] == r).collect();
        let place = |k: usize| if 48 + r + k > 64 { 36 + r + k } else { 48 + r + k };
        let pooled = |n: usize| own.iter().map(|j| voiced[*j][n]).sum::<f32>() / own.len() as f32;
        let a = |n: usize| 0.56 * voiced[i][n] + 0.44 * pooled(n);
        let always =
            |n: usize| part_of(&mut own.iter().map(|j| voiced[*j][n]).collect::<Vec<f32>>(), 0.3);
        // A note an octave higher counts when each bar of this chord holds it
        // from its first half into its second: a tune moves on.
        let held =
            |n: usize| part_of(&mut own.iter().map(|j| kept[*j][n]).collect::<Vec<f32>>(), 0.3);
        let val: [f32; 12] = std::array::from_fn(|k| {
            let own = a(place(k)) + 0.22 * a(place(k) + 12) + 0.12 * a(place(k) - 12);
            if parts.len() > 3 && roots.iter().filter(|x| **x == r).count() > 2 {
                own.max(0.9 * held(place(k) + 12))
            } else {
                own
            }
        });
        let low = |k: usize| always(place(k));
        let small = (val[3] > 0.28 && val[3] > 0.73 * val[4]) || val[3] > val[4];
        let third = if small { val[3] } else { val[4] };
        let kind = if bare && low(3).max(low(4)) < 0.205 && val[7] > 0.38 && own.len() >= 3 {
            if low(2).max(low(5)) <= 0.28 {
                "5"
            } else if val[2] > val[5] {
                "sus2"
            } else {
                "sus4"
            }
        } else if val[5].max(val[2]) > 0.45 && val[5].max(val[2]) > 2.0 * third {
            if val[5] > val[2] { "sus4" } else { "sus2" }
        } else if small && val[6] > 0.36 && val[7] < 0.18 {
            "dim"
        } else if val[10] > 0.3 && val[10] > 0.62 * third {
            if small { "m7" } else { "7" }
        } else if !small && val[11] > 0.42 && val[11] > 0.6 * third {
            "maj7"
        } else if small {
            "m"
        } else {
            ""
        };
        let top = most(&p.above).1;
        let heard = top > 0.035
            && (most(&p.bass).1 > 0.2
                || val[7] > 0.18
                || top > 2.2 * p.above.iter().sum::<f32>() / 12.0);
        let name = if heard { format!("{}{kind}", NAMES[r]) } else { String::new() };
        // Against the best chord with another root.
        let all = p.rate(false);
        let other = (0..12).filter(|k| *k != r).map(|k| all[k]).fold(0.0, f32::max);
        let sure = f64::from((all[r] - other).clamp(0.0, 1.0));
        match out.last_mut() {
            Some(l) if l.name == name => {
                l.sure =
                    (l.sure * (l.to - l.from) + sure * (p.to - p.from)) / (p.to - l.from).max(1e-9);
                l.to = p.to;
            }
            _ => out.push(Chord { from: p.from, to: p.to, name, sure }),
        }
    }
    out
}
