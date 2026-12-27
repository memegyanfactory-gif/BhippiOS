//! The last step of following: every frame laid on exactly.
//!
//! A thing that moves is smeared while the shutter is open, and the mean of
//! smeared looks is no sharp one. So the look is worked out which, smeared as
//! each frame was, comes nearest to all of them (Landweber's way of reading
//! one sharp picture out of many blurred ones). Laid on frame by frame, each
//! time smeared as that frame is, it finds the middle of the movement.

use super::{Fit, How, Look, Part, Patch, Pose, Run, Step, laid, under};
use crate::geo::{P, long, mul, sub};
use crate::planes::shared;

/// How a film was taken: for which part of the time between two frames the
/// shutter is open, and whether movement leaves an even smear (0) or that many
/// pictures over each other, as in film whose frames were blended or drawn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Shutter {
    pub open: f64,
    pub ghosts: usize,
}

/// How a moving thing is smeared: which samples end up in one, and how much.
struct Smear(Vec<(i32, i32, f32)>);

impl Smear {
    /// Along a way counted in samples. Spread between samples by Catmull and
    /// Rom's cubic, which keeps the width of the smear exact.
    fn along(way: P, by: Shutter) -> Self {
        let way = mul(way, by.open);
        let far = long(way);
        if far < 0.3 {
            return Self(vec![(0, 0, 1.0)]);
        }
        let many =
            if by.ghosts > 1 { by.ghosts } else { (far * 3.0).ceil().clamp(5.0, 150.0) as usize };
        let mut all = std::collections::BTreeMap::<(i32, i32), f32>::new();
        for k in 0..many {
            let t = if by.ghosts > 1 {
                k as f64 / (many - 1) as f64
            } else {
                (k as f64 + 0.5) / many as f64
            } - 0.5;
            let [x, y] = way.map(|v| v * t);
            let (kx, ky) =
                (super::cubic((x - x.floor()) as f32), super::cubic((y - y.floor()) as f32));
            for (j, ky) in (0i32..).zip(ky) {
                for (i, kx) in (0i32..).zip(kx) {
                    *all.entry((x.floor() as i32 + i - 1, y.floor() as i32 + j - 1))
                        .or_default() += kx * ky / many as f32;
                }
            }
        }
        Self(
            all.into_iter().filter(|(_, k)| k.abs() > 0.001).map(|((x, y), k)| (x, y, k)).collect(),
        )
    }

    fn still(&self) -> bool {
        self.0.len() == 1
    }

    /// Smears one plane; beyond its edges its last samples go on.
    fn of(&self, c: &[f32], w: usize, h: usize) -> Vec<f32> {
        if self.still() {
            return c.to_vec();
        }
        let mut out = vec![0.0; c.len()];
        for (dx, dy, k) in &self.0 {
            let a = (-dx).clamp(0, w as i32) as usize;
            let b = (w as i32 - dx).clamp(a as i32, w as i32) as usize;
            for (y, o) in out.chunks_exact_mut(w).enumerate() {
                let row = &c[(y as i32 + dy).clamp(0, h as i32 - 1) as usize * w..][..w];
                o[..a].iter_mut().for_each(|o| *o += k * row[0]);
                o[b..].iter_mut().for_each(|o| *o += k * row[w - 1]);
                let from = (a as i32 + dx).max(0) as usize;
                o[a..b].iter_mut().zip(&row[from.min(w)..]).for_each(|(o, v)| *o += k * v);
            }
        }
        out
    }
}

/// How one frame shows the thing, in the light of the key frame.
struct Shown {
    c: [Vec<f32>; 3],
    seen: Vec<f32>,
    smear: Smear,
    counts: f32,
}

impl Patch {
    /// The same look with coarser samples, laid out like another patch.
    fn like(&self, o: &Self) -> Self {
        let mut out = o.clone();
        let many = (o.step / self.step).round().max(1.0) as usize;
        let middle = [self.w, self.h].map(|n| (n - 1) as f64 / 2.0);
        for (own, out) in self.c.iter().zip(&mut out.c) {
            for (i, v) in out.iter_mut().enumerate() {
                let p = o.place(i);
                let one = |k: usize| {
                    let off = [k % many, k / many]
                        .map(|v| ((v as f64 + 0.5) / many as f64 - 0.5) * o.step);
                    let [x, y] = [0, 1].map(|n| (p[n] + off[n]) / self.step + middle[n]);
                    crate::planes::between(own, self.w, self.h, x as f32, y as f32)
                };
                *v = (0..many * many).map(one).sum::<f32>() / (many * many) as f32;
            }
        }
        out
    }

    /// How this look lies on another one of the same layout, in own places.
    fn lies_on(&self, o: &Self, how: How) -> Pose {
        let k = f64::from(1 << self.level);
        let at = |n: usize| ((n - 1) as f64 / 2.0 + 0.5) * k - 0.5;
        let laid_out = Pose([
            [k / self.step, 0.0, at(self.w)],
            [0.0, k / self.step, at(self.h)],
            [0.0, 0.0, 1.0],
        ]);
        let mut p = crate::planes::Planes::new(o.w, o.h);
        p.c = o.c.clone();
        let is = Part { p: std::borrow::Cow::Owned(p), from: [0.0; 2] };
        let f = laid(&is, self, how, laid_out, 14);
        laid_out
            .back()
            .filter(|_| f.alike > 0.5)
            .map_or(Pose([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]), |b| b.of(&f.pose))
    }

    fn smeared(&self, by: &Smear) -> Self {
        let mut out = self.clone();
        if !by.still() {
            out.c = std::array::from_fn(|c| by.of(&self.c[c], self.w, self.h));
        }
        out
    }

    /// Without the places where a frame shows something else, and those right
    /// beside them. None when there are hardly any, or too many to go on.
    fn without_odd(&self, is: &Part, pose: &Pose) -> Option<Self> {
        const ROUND: usize = 2;
        const ODD: f32 = 0.1;
        let (c, seen) = under(is, pose, self);
        let light = self.light(&c, &seen);
        let (w, h) = (self.w, self.h);
        let mut odd = vec![false; w * h];
        let used: Vec<usize> = self
            .need
            .iter()
            .map(|i| *i as usize)
            .filter(|i| self.on[*i] > 0.05 && seen[*i])
            .collect();
        for (i, steep) in used.iter().zip(self.steep(&used)) {
            let e = (0..3)
                .map(|k| (c[k][*i] - light[0] * self.c[k][*i] - light[k + 1]).powi(2))
                .sum::<f32>()
                / 3.0;
            odd[*i] = e > 22.0 * 22.0 + (super::BESIDE * light[0] * steep).powi(2);
        }
        // Single samples are grain or a sharper edge, not another thing.
        let firm = |i: usize| {
            odd[i]
                && (!i.is_multiple_of(w) && i % w + 1 < w && i >= w && i + w < w * h)
                && [i - 1, i + 1, i - w, i + w].iter().filter(|j| odd[**j]).count() >= 3
        };
        let mut out = self.clone();
        let mut many = 0.0;
        for i in (0..w * h).filter(|i| firm(*i)) {
            many += self.on[i];
            let (x, y) = (i % w, i / w);
            for y in y.saturating_sub(ROUND + 1)..(y + ROUND + 2).min(h) {
                out.on[y * w + x.saturating_sub(ROUND + 1)..y * w + (x + ROUND + 2).min(w)]
                    .fill(0.0);
            }
        }
        let sum = |p: &Self| p.on.iter().sum::<f32>();
        (many > ODD * sum(self) && sum(&out) > 0.3 * sum(self)).then_some(out)
    }

    /// The gain, and what is added to each colour, that take this patch to
    /// another one seen in other light.
    pub(super) fn light(&self, to: &[Vec<f32>; 3], seen: &[bool]) -> [f32; 4] {
        let used: Vec<usize> = self
            .need
            .iter()
            .map(|i| *i as usize)
            .filter(|i| self.on[*i] > 0.0 && seen[*i])
            .collect();
        let mut firm: Vec<f32> = used.iter().map(|i| self.on[*i]).collect();
        let mut out = [1.0, 0.0, 0.0, 0.0];
        for _ in 0..5 {
            let sum: f32 = firm.iter().sum::<f32>().max(1e-6);
            let mean =
                |v: &[f32]| used.iter().zip(&firm).map(|(i, w)| w * v[*i]).sum::<f32>() / sum;
            let (a, b): ([f32; 3], [f32; 3]) =
                (std::array::from_fn(|c| mean(&self.c[c])), std::array::from_fn(|c| mean(&to[c])));
            let (mut ab, mut aa) = (0f32, 0f32);
            for (i, w) in used.iter().zip(&firm) {
                for c in 0..3 {
                    let d = self.c[c][*i] - a[c];
                    (ab, aa) = (ab + w * d * (to[c][*i] - b[c]), aa + w * d * d);
                }
            }
            let gain = (ab / aa.max(1.0)).clamp(0.4, 2.5);
            out = [gain, b[0] - gain * a[0], b[1] - gain * a[1], b[2] - gain * a[2]];
            for (i, w) in used.iter().zip(&mut firm) {
                let e = (0..3)
                    .map(|c| (to[c][*i] - gain * self.c[c][*i] - out[c + 1]).powi(2))
                    .sum::<f32>();
                *w = self.on[*i] / (1.0 + e / 300.0);
            }
        }
        out
    }
}

/// How far beside its place an edge usually lies: the square of the pixels.
const STEEP: f32 = 0.12;

/// How often a look is bettered.
const ROUNDS: usize = 14;

/// The look that, smeared as each frame was, comes nearest to all of them.
/// What differs from frame to frame does not belong to the thing and counts
/// less. Also says how much is left over in the mean.
fn sharpened(start: &Patch, on: &[f32], shown: &[Shown], rounds: usize) -> Option<(Patch, f32)> {
    let (w, h, n) = (start.w, start.h, start.w * start.h);
    let all: f32 = shown.iter().map(|s| s.counts).sum();
    if all <= 0.0 {
        return None;
    }
    let mut t = start.clone();
    let mut left = vec![0f32; n];
    for round in 0..=rounds {
        let last = round == rounds;
        let parts = shared(shown.len(), |j| -> ([Vec<f32>; 3], Vec<f32>, Vec<f32>) {
            let s = &shown[j];
            let mut back: [Vec<f32>; 3] = std::array::from_fn(|c| s.smear.of(&t.c[c], w, h));
            let mut firm = s.seen.clone();
            let mut odd = vec![0f32; if last { n } else { 0 }];
            for p in 0..n {
                let d: [f32; 3] = std::array::from_fn(|c| s.c[c][p] - back[c][p]);
                let e = d.iter().map(|v| v * v).sum::<f32>() / 3.0;
                if last {
                    odd[p] = e.min(4000.0) * firm[p];
                }
                // Something else lies there now and then.
                firm[p] /= 1.0 + e / 400.0;
                (0..3).for_each(|c| back[c][p] = d[c] * firm[p]);
            }
            if last {
                return (std::array::from_fn(|c| s.smear.of(&t.c[c], w, h)), s.seen.clone(), odd);
            }
            (std::array::from_fn(|c| s.smear.of(&back[c], w, h)), s.smear.of(&firm, w, h), odd)
        });
        let mut many = vec![0f32; n];
        parts
            .iter()
            .zip(shown)
            .for_each(|(p, s)| many.iter_mut().zip(&p.1).for_each(|(m, v)| *m += s.counts * v));
        if last {
            parts
                .iter()
                .zip(shown)
                .for_each(|(p, s)| left.iter_mut().zip(&p.2).for_each(|(m, v)| *m += s.counts * v));
            // An edge leaves more over than a plain place: a third of a pixel
            // beside, and it shows. That is no sign that it does not belong.
            let mut mean: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0f32; n]);
            for (p, s) in parts.iter().zip(shown) {
                for c in 0..3 {
                    mean[c].iter_mut().zip(&p.0[c]).for_each(|(m, v)| *m += s.counts / all * v);
                }
            }
            for p in 0..n {
                let (x, y) = (p % w, p / w);
                let (a, b) = (if x > 0 { p - 1 } else { p }, if x + 1 < w { p + 1 } else { p });
                let (u, v) = (if y > 0 { p - w } else { p }, if y + 1 < h { p + w } else { p });
                let steep = (0..3)
                    .map(|c| (mean[c][b] - mean[c][a]).powi(2) + (mean[c][v] - mean[c][u]).powi(2))
                    .sum::<f32>()
                    / 12.0;
                left[p] = left[p] / many[p].max(1e-6) / (1.0 + STEEP * steep / 10.0);
                t.on[p] = if many[p] > 0.04 * all { on[p] } else { 0.0 };
            }
            break;
        }
        for c in 0..3 {
            let mut step = vec![0f32; n];
            parts.iter().zip(shown).for_each(|(p, s)| {
                step.iter_mut().zip(&p.0[c]).for_each(|(m, v)| *m += s.counts * v)
            });
            for p in 0..n {
                if many[p] > 0.02 * all {
                    t.c[c][p] = (t.c[c][p] + 1.2 * step[p] / many[p]).clamp(-20.0, 275.0);
                }
            }
        }
    }
    let mut some: Vec<f32> = (0..n).filter(|p| t.on[*p] > 0.0).map(|p| left[p]).collect();
    if some.is_empty() {
        return None;
    }
    let mid = some.len() / 2;
    let usual = some.select_nth_unstable_by(mid, f32::total_cmp).1.max(10.0);
    t.on.iter_mut().zip(&left).for_each(|(o, s)| *o /= 1.0 + (s / (3.0 * usual)).powi(2));
    t.need = t.wanted();
    let (sum, on) = t.on.iter().zip(&left).fold((0f32, 0f32), |(a, b), (o, s)| (a + o * s, b + o));
    Some((t, sum / on.max(1e-6)))
}

impl Run<'_> {
    /// How far the thing moves from one frame to the next, in its own places:
    /// round each frame, up to it, and away from it.
    fn speeds(&self) -> Vec<[P; 3]> {
        let sure =
            |i: usize| self.steps.get(i).copied().flatten().filter(|s| s.sure).map(|s| s.pose);
        (0..self.steps.len())
            .map(|i| {
                let Some(back) = sure(i).and_then(|p| p.back()) else { return [[0.0; 2]; 3] };
                let at = |j: Option<usize>| j.and_then(sure).map(|p| back.put(p.put([0.0, 0.0])));
                match (at(i.checked_sub(1)), at(Some(i + 1))) {
                    (Some(a), Some(b)) => [mul(sub(b, a), 0.5), mul(a, -1.0), b],
                    (Some(a), None) => [mul(a, -1.0); 3],
                    (None, Some(b)) => [b; 3],
                    _ => [[0.0; 2]; 3],
                }
            })
            .collect()
    }

    /// A frame's part, read into the thing's own places and light.
    fn shown(&self, i: usize, t: &Patch, way: P, by: Shutter) -> Option<Shown> {
        self.read(i, &self.about(i)?, t, way, by)
    }

    fn read(&self, i: usize, is: &Part, t: &Patch, way: P, by: Shutter) -> Option<Shown> {
        let s = self.steps[i].filter(|s| s.sure)?;
        let mut all = t.clone();
        all.need = (0..t.w * t.h).map(|p| p as u32).collect();
        let (mut c, seen) = under(is, &s.pose, &all);
        let samples = way.map(|v| v / t.step);
        let smear = Smear::along(samples, by);
        let light = t.smeared(&smear).light(&c, &seen);
        for (k, c) in c.iter_mut().enumerate() {
            c.iter_mut().for_each(|v| *v = (*v - light[k + 1]) / light[0]);
        }
        let counts = (s.alike.max(0.0).powi(4) * s.seen
            / (1.0 + 0.06 * (by.open * long(samples)).powi(2))) as f32;
        Some(Shown {
            c,
            seen: seen.iter().map(|s| f32::from(u8::from(*s))).collect(),
            smear,
            counts,
        })
    }

    /// Lays every frame on once more, exactly.
    pub(super) fn polished(&mut self) -> Shutter {
        let base = self.looks[0].1.all[0].clone();
        let count = self.steps.len();
        let unit = long(sub(self.first.put([1.0, 0.0]), self.first.put([0.0, 0.0])));
        let large = base.w * base.h > 40_000;
        let mut by = Shutter::default();
        // The look of the whole film, and the looks of its stretches where the
        // thing looks clearly different, each with how it lies on the first.
        let mut look = base.clone();
        if large {
            // So much of it can be seen that a smear does no harm; only what
            // does not belong to it is left out.
            self.cleaned(&base);
            self.kept_to_keys(by);
            return by;
        }
        let mut near: Vec<Option<(Patch, Pose)>> = Vec::new();
        let stretch = if large { 24 } else { 8 };
        for round in 0..4 {
            let speeds = self.speeds();
            let speed = |i: usize| long(speeds[i][0]) * unit;
            let sure: Vec<usize> =
                (0..count).filter(|i| self.steps[*i].is_some_and(|s| s.sure)).collect();
            if round > 0 {
                // The clearest frame of each stretch.
                let most = if large { 24 } else { 60 };
                let each = sure.len().div_ceil(most).max(1);
                let worth = |i: usize| {
                    self.steps[i].map_or(0.0, |s| s.alike) / (1.0 + 0.1 * speed(i) * by.open)
                };
                let from: Vec<usize> = sure
                    .chunks(each)
                    .filter_map(|c| {
                        c.iter().copied().max_by(|a, b| worth(*a).total_cmp(&worth(*b)))
                    })
                    .collect();
                let shown: Vec<Shown> =
                    shared(from.len(), |k| self.shown(from[k], &look, speeds[from[k]][0], by))
                        .into_iter()
                        .flatten()
                        .collect();
                let better = if large { ROUNDS / 2 } else { ROUNDS };
                let mut rest = f32::MAX;
                if let Some((t, left)) = sharpened(&look, &base.on, &shown, better) {
                    (look, rest) = (t, left);
                }
                drop(shown);
                if round > 1 {
                    near = shared(count.div_ceil(stretch), |k| {
                        let middle = k * stretch + stretch / 2;
                        let step = if large { 6 } else { 2 };
                        let own: Vec<usize> = sure
                            .iter()
                            .copied()
                            .filter(|i| i.abs_diff(middle) <= 2 * stretch)
                            .step_by(step)
                            .collect();
                        let shown: Vec<Shown> = own
                            .iter()
                            .filter_map(|i| self.shown(*i, &look, speeds[*i][0], by))
                            .collect();
                        let (_, all) = sharpened(&look, &base.on, &shown, 0)?;
                        let (mut t, own) = sharpened(&look, &base.on, &shown, 4)?;
                        if all < 2.0 * rest || own > 0.5 * all {
                            return None;
                        }
                        // A look worked out of poses that are all a little
                        // off lies a little off too: that is taken out again.
                        let lies = t.lies_on(&look, self.how.plain());
                        t.c.iter_mut().flatten().for_each(|v| *v = v.clamp(0.0, 255.0));
                        Some((t, lies))
                    });
                }
            }
            let of = |i: usize| near.get(i / stretch).and_then(|t| t.as_ref());
            let made = |i: usize, way: P, by: Shutter| {
                of(i).map_or(&look, |t| &t.0).smeared(&Smear::along(mul(way, 1.0 / look.step), by))
            };
            if round < 3 {
                by = self.shutter(&speeds, unit, by, &made);
            }
            let fits = shared(count, |i| {
                let s = self.steps[i].filter(|s| s.sure)?;
                let is = self.about(i)?;
                let [even, back, on] = speeds[i];
                // Where the way turns, the smear follows one side of it.
                let mut ways = vec![even];
                ways.extend(
                    [back, on, [0.0; 2]]
                        .into_iter()
                        .filter(|w| long(sub(*w, even)) * unit * by.open > 1.5),
                );
                let lies = of(i).map(|t| t.1);
                let start = lies.map_or(s.pose, |l| s.pose.of(&l));
                let fits = ways.iter().map(|w| self.exact(&is, &made(i, *w, by), start));
                let mut f = fits.max_by(|a, b| a.alike.total_cmp(&b.alike))?;
                if let Some(back) = lies.and_then(|l| l.back()) {
                    f.pose = f.pose.of(&back);
                }
                let good = f.alike > 0.6 && self.apart(&f.pose, &s.pose) < 8.0 + 0.5 * speed(i);
                good.then(|| Step::found(f))
            });
            for (s, f) in self.steps.iter_mut().zip(fits) {
                if f.is_some() {
                    *s = f;
                }
            }
            if round > 0 && round < 3 {
                self.found_again(&look, by);
            }
            if round > 0 && round < 3 && self.how == How::Size {
                self.sized(
                    &|way| look.smeared(&Smear::along(mul(way, 1.0 / look.step), by)),
                    round == 2,
                );
            }
        }
        self.evened(&|way| look.smeared(&Smear::along(mul(way, 1.0 / look.step), by)));
        self.kept_to_keys(by);
        by
    }

    /// Finds which places of a large thing keep their look, and lays it on every
    /// frame by them alone.
    fn cleaned(&mut self, base: &Patch) {
        // Shadows and light that lie over it move on their own: only what is
        // drawn finely on it counts.
        let part = |i: usize| {
            self.about(i).map(|p| Part { p: std::borrow::Cow::Owned(p.p.fine(7)), from: p.from })
        };
        let mut base = base.clone();
        let key = self.looks[0].0;
        let Some((c, seen)) = part(key).map(|p| under(&p, &self.first, &base)) else { return };
        base.c = c;
        base.on.iter_mut().zip(&seen).for_each(|(o, s)| *o = if *s { *o } else { 0.0 });
        let base = &base;
        let sure: Vec<usize> =
            (0..self.steps.len()).filter(|i| self.steps[*i].is_some_and(|s| s.sure)).collect();
        let some: Vec<usize> =
            sure.iter().copied().step_by(sure.len().div_ceil(18).max(1)).collect();
        let shown: Vec<Shown> = shared(some.len(), |k| {
            self.read(some[k], &part(some[k])?, base, [0.0; 2], Shutter::default())
        })
        .into_iter()
        .flatten()
        .collect();
        let Some((clean, _)) = sharpened(base, &base.on, &shown, 0) else { return };
        let fits = shared(self.steps.len(), |i| {
            let s = self.steps[i].filter(|s| s.sure)?;
            let f = laid(&part(i)?, &clean, self.how.plain(), s.pose, 16);
            (f.alike > 0.6 && self.apart(&f.pose, &s.pose) < 4.0).then(|| Step::found(f))
        });
        for (s, f) in self.steps.iter_mut().zip(fits) {
            if f.is_some() {
                *s = f;
            }
        }
    }

    /// How large the thing is in each frame, evened out over the whole film. A
    /// single frame says little about it: the point of a cone moved along looks
    /// almost like growing. When it never changes clearly, it does not grow.
    fn sized(&mut self, made: &(dyn Fn(P) -> Patch + Sync), last: bool) {
        let speeds = self.speeds();
        let first = self.first;
        let all: Vec<Option<(f64, f64)>> = shared(self.steps.len(), |i| {
            let s = self.steps[i].filter(|s| s.sure)?;
            let f = laid(&self.about(i)?, &made(speeds[i][0]), How::Size, s.pose, 12);
            (f.alike > 0.6).then(|| (super::changed(&first, &f.pose).1, f.wide[1]))
        });
        let Some(size) = even(&all) else { return };
        let known: Vec<f64> =
            all.iter().zip(&size).filter(|(a, _)| a.is_some()).map(|(_, s)| *s).collect();
        let (lo, hi) = known.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let mut beside: Vec<f64> =
            all.iter().zip(&size).filter_map(|(a, s)| Some((a.as_ref()?.0 - s).abs())).collect();
        beside.sort_by(f64::total_cmp);
        let doubt = beside.get(beside.len() / 2).copied().unwrap_or(0.0);
        let still = last && self.thing.open && hi - lo < (4.0 * doubt).clamp(0.025, 0.05);
        if still {
            self.how = How::Turn;
        }
        for (s, size) in self.steps.iter_mut().zip(&size) {
            if let Some(s) = s.as_mut().filter(|s| s.sure) {
                let to = if still { 0.0 } else { *size };
                s.pose = s.pose.of(&Pose::small(&[
                    0.0,
                    0.0,
                    0.0,
                    to - super::changed(&first, &s.pose).1,
                ]));
            }
        }
    }

    /// Frames in which the thing is not found, or looks less like itself than
    /// it does elsewhere, are gone through again: now that its sharp look and
    /// the shutter are known, it is looked for as it is smeared there.
    fn found_again(&mut self, look: &Patch, by: Shutter) {
        let count = self.steps.len();
        let mut alike: Vec<f64> =
            self.steps.iter().flatten().filter(|s| s.sure).map(|s| s.alike).collect();
        if alike.len() < 5 {
            return;
        }
        alike.sort_by(f64::total_cmp);
        let usual = alike[alike.len() / 2];
        let spread = usual - alike[alike.len() / 4];
        let low = (usual - 0.015 - 4.0 * spread).max(0.5);
        let given: Vec<usize> = self.given.iter().map(|g| g.0).collect();
        // How much it turns and grows from frame to frame, at most.
        let swing = {
            let of = |i: usize| self.steps[i].filter(|s| s.sure).map(|s| s.pose);
            let all: Vec<(f64, f64)> =
                (1..count).filter_map(|i| Some(super::changed(&of(i - 1)?, &of(i)?))).collect();
            let most = |mut v: Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v.get(v.len() * 9 / 10).copied().unwrap_or(0.05)
            };
            [
                0.02 + 3.0 * most(all.iter().map(|c| c.0.abs()).collect()),
                0.02 + 3.0 * most(all.iter().map(|c| c.1.abs()).collect()),
            ]
        };
        let mut open: Vec<bool> = (0..count)
            .map(|i| {
                !self.hidden(i)
                    && !given.contains(&i)
                    && self.steps[i].is_none_or(|s| !s.sure || s.alike < low)
            })
            .collect();
        let levels: Vec<Patch> = self.looks[0]
            .1
            .all
            .iter()
            .enumerate()
            .map(|(l, t)| if l == 0 { look.clone() } else { look.like(t) })
            .collect();
        let whole = Look { all: levels };
        let how = self.how;
        for way in [1i64, -1] {
            let order: Vec<usize> =
                if way > 0 { (0..count).collect() } else { (0..count).rev().collect() };
            for i in order {
                if !open[i] {
                    continue;
                }
                let sure = |j: i64| {
                    usize::try_from(j)
                        .ok()
                        .filter(|j| *j < count && !open[*j])
                        .and_then(|j| self.steps[j])
                        .filter(|s| s.sure)
                        .map(|s| s.pose)
                };
                let at = i as i64;
                // The last frames that are known on this side, and the next on the other.
                let Some(gap) = (1..=6i64).find(|g| sure(at - way * g).is_some()) else { continue };
                let Some(was) = sure(at - way * gap) else { continue };
                let go = sure(at - way * (gap + 1))
                    .map_or([0.0; 2], |b| sub(was.put([0.0; 2]), b.put([0.0; 2])));
                let ahead = (1..=6i64).find_map(|g| sure(at + way * g).map(|p| (g, p)));
                let guess = match ahead {
                    Some((g, to)) => {
                        let t = gap as f64 / (gap + g) as f64;
                        let even = was.toward(&to, t);
                        // Its own speed counts for a part: things swing on.
                        let on =
                            sub(was.moved(mul(go, gap as f64)).put([0.0; 2]), even.put([0.0; 2]));
                        even.moved(mul(on, 0.3 * (1.0 - t)))
                    }
                    None => was.moved(mul(go, gap as f64)),
                };
                let Some(is) = (self.get)(i) else { continue };
                let per = |to: &Pose| -> P {
                    let Some(back) = to.back() else { return [0.0; 2] };
                    mul(back.put(was.put([0.0; 2])), -1.0 / gap as f64 * way as f64)
                };
                let reach = 16.0 + 0.7 * long(go) + 14.0 * gap as f64;
                let mut tries = vec![guess, was];
                tries.extend(self.steps[i].map(|s| s.pose));
                let guessed = per(&guess);
                let last = whole.all.len() - 1;
                let blurred = Look {
                    all: whole
                        .all
                        .iter()
                        .map(|t| t.smeared(&Smear::along(mul(guessed, 1.0 / t.step), by)))
                        .collect(),
                };
                tries.extend(blurred.looked(&is, &guess, reach, 6));
                for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    tries.push(guess.moved([x * 0.12 * reach, y * 0.12 * reach]));
                }
                let worth =
                    |f: &Fit| f.worth() - 0.05 * (self.apart(&f.pose, &guess) / reach).powi(2);
                let mut rough = shared(tries.len(), |k| {
                    blurred.laid(&is, how.plain(), tries[k], last, 1.min(last))
                });
                rough.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
                let mut few: Vec<Pose> = Vec::new();
                for f in &rough {
                    if few.len() < 4 && few.iter().all(|p| self.apart(p, &f.pose) > 1.0) {
                        few.push(f.pose);
                    }
                }
                let part = Part::whole(&is, whole.all[0].level);
                let found = shared(few.len(), |k| {
                    let t = whole.all[0]
                        .smeared(&Smear::along(mul(per(&few[k]), 1.0 / whole.all[0].step), by));
                    let f = self.exact(&part, &t, few[k]);
                    let t = whole.all[0]
                        .smeared(&Smear::along(mul(per(&f.pose), 1.0 / whole.all[0].step), by));
                    self.exact(&part, &t, f.pose)
                });
                let Some(best) = found.into_iter().max_by(|a, b| worth(a).total_cmp(&worth(b)))
                else {
                    continue;
                };
                let old = self.steps[i].filter(|s| s.sure);
                let was_so = old.map_or(0.0, |s| s.alike.max(0.0) * (0.35 + 0.65 * s.seen));
                // How far from the way between its neighbours it may lie.
                let free = 4.0 + 0.4 * long(go) * gap as f64;
                let fits = |f: &Pose, alike: f64| {
                    let (turn, size) = super::changed(&guess, f);
                    turn.abs() < swing[0] * gap as f64
                        && size.abs() < swing[1] * gap as f64
                        && alike > low - 0.25
                        && (alike > low || self.apart(f, &guess) < free)
                };
                if best.worth() > was_so + 0.003
                    && best.seen > 0.35
                    && best.told > super::TOLD
                    && fits(&best.pose, best.alike)
                {
                    self.steps[i] = Some(Step::found(best));
                    self.keep(i, &is);
                    open[i] = best.alike < low - 0.1;
                } else if old.is_some_and(|s| fits(&s.pose, s.alike)) {
                    open[i] = false;
                } else if old.is_some() && way < 0 {
                    // Neither place is right: only a guess is left.
                    self.steps[i] = Some(Step { alike: was_so, ..Step::guess(guess) });
                }
            }
        }
    }

    /// Turns and sizes evened out as far as they allow it themselves, and
    /// each frame laid on once more with them: a point far from what is seen
    /// of the thing trembles with every small mistake in its turn.
    fn evened(&mut self, made: &(dyn Fn(P) -> Patch + Sync)) {
        if !matches!(self.how, How::Turn | How::Size) {
            return;
        }
        if self.how == How::Size {
            self.sized(made, false);
        }
        let first = self.first;
        let ends = |p: &Pose| sub(p.put([0.5, 0.0]), p.put([-0.5, 0.0]));
        let base = ends(&first);
        let mut last = 0.0;
        let turns: Vec<Option<(f64, f64)>> = self
            .steps
            .iter()
            .map(|s| {
                let s = s.filter(|s| s.sure)?;
                let e = ends(&s.pose);
                let mut a = (base[0] * e[1] - base[1] * e[0]).atan2(crate::geo::dot(base, e));
                a += ((last - a) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
                last = a;
                Some((a, s.wide[0]))
            })
            .collect();
        let turned = even(&turns);
        let speeds = self.speeds();
        let fits = shared(self.steps.len(), |i| {
            let s = self.steps[i].filter(|s| s.sure)?;
            let turn = turned.as_ref().map_or(0.0, |t| t[i] - turns[i].map_or(t[i], |v| v.0));
            let pose = s.pose.of(&Pose::small(&[0.0, 0.0, turn]));
            let f = laid(&self.about(i)?, &made(speeds[i][0]), How::Move, pose, 12);
            (f.alike > s.alike - 0.02 && self.apart(&f.pose, &s.pose) < 4.0).then(|| Step {
                off: s.off,
                wide: s.wide,
                ..Step::found(f)
            })
        });
        for (s, f) in self.steps.iter_mut().zip(fits) {
            if f.is_some() {
                *s = f;
            }
        }
    }

    /// One look on one frame, from a pose that is nearly right.
    fn exact(&self, is: &Part, t: &Patch, start: Pose) -> Fit {
        let mut plain = laid(is, t, self.how.plain(), start, 16);
        let mut kept = None;
        for _ in 0..2 {
            // Something else is behind it or before it there: what lies close
            // by is mixed with it and would pull.
            let Some(clean) = t.without_odd(is, &plain.pose) else { break };
            plain = laid(is, &clean, self.how.plain(), plain.pose, 16);
            kept = Some(clean);
        }
        if let Some(clean) = &kept {
            let sum = |t: &Patch| f64::from(t.on.iter().sum::<f32>());
            plain.seen *= sum(clean) / sum(t).max(1e-9);
            let used: Vec<usize> =
                t.need.iter().map(|i| *i as usize).filter(|i| t.on[*i] > 0.0).collect();
            plain.told *= super::told(t, &used, &|i| f64::from(clean.on[i] / t.on[i]));
        }
        plain
    }

    /// How long the shutter is open: what fits the fastest frames best.
    fn shutter(
        &self,
        speeds: &[[P; 3]],
        unit: f64,
        was: Shutter,
        made: &(dyn Fn(usize, P, Shutter) -> Patch + Sync),
    ) -> Shutter {
        let speed = |i: usize| long(speeds[i][0]) * unit;
        let mut fast: Vec<usize> = (0..self.steps.len())
            .filter(|i| self.steps[*i].is_some_and(|s| s.sure && s.alike > 0.7) && speed(*i) > 3.0)
            .collect();
        fast.sort_by(|a, b| speed(*b).total_cmp(&speed(*a)));
        // Not the very fastest: they are the least sure ones.
        let fast: Vec<usize> = fast.iter().copied().skip(fast.len() / 12).take(24).collect();
        if fast.len() < 3 {
            return was;
        }
        let parts: Vec<Option<Part>> = shared(fast.len(), |k| self.about(fast[k]));
        let left = |by: Shutter| -> f64 {
            let own = shared(fast.len(), |k| {
                let (Some(is), Some(s)) = (&parts[k], &self.steps[fast[k]]) else { return 0.0 };
                1.0 - laid(is, &made(fast[k], speeds[fast[k]][0], by), self.how.plain(), s.pose, 8)
                    .alike
            });
            own.iter().sum()
        };
        let best = |tried: &[(Shutter, f64)]| {
            tried.iter().min_by(|a, b| a.1.total_cmp(&b.1)).copied().unwrap_or_default()
        };
        let nearer = |ghosts: usize, first: &[f64]| {
            let one = |open: f64| (Shutter { open, ghosts }, left(Shutter { open, ghosts }));
            let mut tried: Vec<(Shutter, f64)> = first.iter().map(|o| one(*o)).collect();
            for step in [0.1, 0.05, 0.025] {
                let at = best(&tried).0.open;
                tried.extend(
                    [at - step, at + step]
                        .into_iter()
                        .filter(|o| (0.0..=1.0).contains(o))
                        .map(one)
                        .collect::<Vec<_>>(),
                );
            }
            best(&tried)
        };
        let still = left(Shutter::default());
        let even = nearer(0, &[0.2, 0.4, 0.6, 0.8, 1.0]);
        if even.1 > 0.99 * still {
            return Shutter::default();
        }
        // An even smear of this length is as wide as pictures this far apart.
        let ghosts = [(2, 0.58), (3, 0.71)].map(|(n, k)| nearer(n, &[even.0.open * k]));
        let odd = best(&ghosts);
        if odd.1 < 0.9 * even.1 { odd.0 } else { even.0 }
    }

    /// The point lies on the key frames where it was said to lie; what the
    /// exact step moved there is taken back in all frames.
    fn kept_to_keys(&mut self, by: Shutter) {
        let mut fixes: Vec<(usize, Pose)> = Vec::new();
        for (frame, given) in &self.given {
            let Some(back) = self.steps[*frame].and_then(|s| s.pose.back()) else { continue };
            let fix = back.of(given);
            let more = self
                .own_place(*frame, given.put(self.point), by)
                .map_or([0.0; 2], |p| sub(p, fix.put(self.point)));
            fixes.push((
                *frame,
                Pose([[1.0, 0.0, more[0]], [0.0, 1.0, more[1]], [0.0, 0.0, 1.0]]).of(&fix),
            ));
        }
        fixes.sort_by_key(|f| f.0);
        let Some(last) = fixes.last().copied() else { return };
        for i in 0..self.steps.len() {
            let Some(s) = self.steps[i].filter(|s| s.sure) else { continue };
            let fix = match fixes.iter().position(|f| f.0 >= i) {
                Some(0) => fixes[0].1,
                None => last.1,
                Some(k) => {
                    let (a, b) = (&fixes[k - 1], &fixes[k]);
                    a.1.toward(&b.1, (i - a.0) as f64 / (b.0 - a.0) as f64)
                }
            };
            self.steps[i] = Some(Step { pose: s.pose.of(&fix), ..s });
        }
        // On the keys themselves nothing is left to chance.
        for (frame, given) in &self.given {
            if let Some(s) = &mut self.steps[*frame] {
                s.pose = s.pose.moved(sub(given.put(self.point), s.pose.put(self.point)));
            }
        }
    }

    /// Where on the thing the point lies. When it is far from what is followed,
    /// a tenth of a degree in one frame moves it by a pixel; so where it can be
    /// seen itself for some frames round the key, all of them are asked.
    fn own_place(&self, key: usize, at: P, by: Shutter) -> Option<P> {
        let away = crate::geo::pieces(&self.own, true)
            .map(|(a, b)| super::beside(self.point, a, b))
            .fold(f64::MAX, f64::min);
        if away < 0.3 || super::contains(&self.own, self.point) {
            return None;
        }
        let is = (self.get)(key)?;
        // What lies next to it, on the way to what is followed.
        let r = (is.0[0].w.max(is.0[0].h) as f64 / 70.0).clamp(10.0, 30.0);
        let to = {
            let d = sub(self.first.put([0.0; 2]), self.first.put(self.point));
            mul(d, 1.0 / long(d).max(1e-9))
        };
        let own = mul(to, -0.8);
        let small = |at: P| {
            let c = [at[0] - r * own[0], at[1] - r * own[1]];
            Pose([[r, 0.0, c[0]], [0.0, r, c[1]], [0.0, 0.0, 1.0]])
        };
        let strip = |p: P| {
            let (along, across) = (crate::geo::dot(p, to), p[1] * to[0] - p[0] * to[1]);
            if along.abs() < 1.0 && across.abs() < 0.5 { 1.0 } else { 0.0 }
        };
        let look = Look::new(&is, &small(at), [1.1; 2], r, own, &strip);
        let sure =
            |i: usize| self.steps.get(i).copied().flatten().filter(|s| s.sure).map(|s| s.pose);
        let there = sure(key)?;
        // Where the key's place on the thing lies in another frame, about.
        let lies = there.back()?.put(at);
        let mut all = vec![lies];
        for way in [1i64, -1] {
            let mut missed = 0;
            for n in 1..=24i64 {
                let Some(i) =
                    usize::try_from(key as i64 + way * n).ok().filter(|i| *i < self.steps.len())
                else {
                    break;
                };
                let Some(pose) = sure(i) else { break };
                let Some(is) = (self.get)(i) else { break };
                let q = pose.put(lies);
                let (a, b) = (
                    i.checked_sub(1).and_then(sure).unwrap_or(pose).put(lies),
                    sure(i + 1).unwrap_or(pose).put(lies),
                );
                let speed = mul(sub(b, a), if i > 0 && sure(i + 1).is_some() { 0.5 } else { 1.0 });
                let blurred = Look {
                    all: look
                        .all
                        .iter()
                        .map(|t| t.smeared(&Smear::along(mul(speed, 1.0 / (r * t.step)), by)))
                        .collect(),
                };
                let last = blurred.all.len() - 1;
                let rough = blurred.laid(&is, How::Move, small(q), last, 1.min(last));
                let f = blurred.exact(&is, How::Move, rough.pose);
                let to = f.pose.put(own);
                if f.alike < 0.75 || f.seen < 0.75 || crate::geo::far(to, q) > 0.75 * r {
                    missed += 1;
                    if missed > 1 {
                        break;
                    }
                    continue;
                }
                all.extend(pose.back().map(|p| p.put(to)));
            }
        }
        if all.len() < 3 {
            return None;
        }
        // The middle one of them, and the mean of those near it.
        let mid = |k: usize| {
            let mut v: Vec<f64> = all.iter().map(|p| p[k]).collect();
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let middle = [mid(0), mid(1)];
        let mut off: Vec<f64> = all.iter().map(|p| crate::geo::far(*p, middle)).collect();
        off.sort_by(f64::total_cmp);
        let near = 2.5 * off[off.len() / 2] + 1e-6;
        let kept: Vec<&P> = all.iter().filter(|p| crate::geo::far(**p, middle) <= near).collect();
        Some([0, 1].map(|k| kept.iter().map(|p| p[k]).sum::<f64>() / kept.len() as f64))
    }
}

/// Values measured frame by frame, each with its doubt, evened out as much as
/// they themselves allow: what moves smoothly is smoothed, what jerks is left
/// alone (Kalman's filter and Rauch's smoother, as strong as makes the
/// measured values likeliest).
fn even(v: &[Option<(f64, f64)>]) -> Option<Vec<f64>> {
    let mut wide: Vec<f64> =
        v.iter().flatten().map(|m| m.1).filter(|w| w.is_finite() && *w < 1e6).collect();
    if wide.len() < 8 {
        return None;
    }
    let mid = wide.len() / 2;
    let usual = *wide.select_nth_unstable_by(mid, f64::total_cmp).1;
    let doubt = |w: f64| (w / usual.max(1e-12)).clamp(0.3, 30.0).powi(2);
    type M = [[f64; 2]; 2];
    type State = ([f64; 2], M, [f64; 2], M);
    // One way through for a strength: how likely, and all the states.
    let go = |q: f64| -> (f64, Vec<State>) {
        let first = v.iter().flatten().next().map_or(0.0, |m| m.0);
        let (mut x, mut p): ([f64; 2], M) = ([first, 0.0], [[1e6, 0.0], [0.0, 1e6]]);
        let (mut sum, mut logs, mut n) = (0.0, 0.0, 0.0);
        let mut all = Vec::with_capacity(v.len());
        for (i, m) in v.iter().enumerate() {
            if i > 0 {
                x = [x[0] + x[1], x[1]];
                let a = p[0][0] + 2.0 * p[0][1] + p[1][1] + q / 3.0;
                let b = p[0][1] + p[1][1] + q / 2.0;
                p = [[a, b], [b, p[1][1] + q]];
            }
            let (ahead, wide) = (x, p);
            if let Some((z, w)) = m {
                let s = p[0][0] + doubt(*w);
                let e = z - x[0];
                let k = [p[0][0] / s, p[1][0] / s];
                x = [x[0] + k[0] * e, x[1] + k[1] * e];
                p = [
                    [p[0][0] - k[0] * p[0][0], p[0][1] - k[0] * p[0][1]],
                    [p[1][0] - k[1] * p[0][0], p[1][1] - k[1] * p[0][1]],
                ];
                if s < 1e5 {
                    (sum, logs, n) = (sum + e * e / s, logs + s.ln(), n + 1.0);
                }
            }
            all.push((x, p, ahead, wide));
        }
        let n: f64 = f64::max(n, 1.0);
        (-0.5 * (n * (sum / n).max(1e-18).ln() + logs), all)
    };
    let smooth = |q: f64| -> Option<Vec<f64>> {
        let all = go(q).1;
        let mut out = vec![0.0; v.len()];
        let mut next = all.last()?.0;
        out[v.len() - 1] = next[0];
        for i in (0..v.len() - 1).rev() {
            let (x, p, _, _) = all[i];
            let (_, _, ahead, wide) = all[i + 1];
            let det = wide[0][0] * wide[1][1] - wide[0][1] * wide[1][0];
            let back =
                [[wide[1][1] / det, -wide[0][1] / det], [-wide[1][0] / det, wide[0][0] / det]];
            // p · Fᵀ · back
            let pf = [[p[0][0] + p[0][1], p[0][1]], [p[1][0] + p[1][1], p[1][1]]];
            let g: M = std::array::from_fn(|r| {
                std::array::from_fn(|c| pf[r][0] * back[0][c] + pf[r][1] * back[1][c])
            });
            let d = [next[0] - ahead[0], next[1] - ahead[1]];
            next = [x[0] + g[0][0] * d[0] + g[0][1] * d[1], x[1] + g[1][0] * d[0] + g[1][1] * d[1]];
            out[i] = next[0];
        }
        Some(out)
    };
    let middle = |mut v: Vec<f64>| {
        let mid = v.len() / 2;
        if v.is_empty() { 0.0 } else { *v.select_nth_unstable_by(mid, f64::total_cmp).1 }
    };
    // How much the values tremble from one frame to the next: evening out may
    // take that away and no more. What jerks trembles little and jumps.
    let own = |i: usize| v[i].as_ref().map(|m| m.0);
    let trembles = middle(
        (1..v.len() - 1)
            .filter_map(|i| Some((own(i)? - 0.5 * (own(i - 1)? + own(i + 1)?)).abs()))
            .collect(),
    ) / 1.225;
    let mut q = (-32..=16)
        .map(|k| 10f64.powf(f64::from(k) / 4.0))
        .map(|q| (go(q).0, q))
        .max_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    loop {
        let out = smooth(q)?;
        let beside = middle(
            v.iter().zip(&out).filter_map(|(m, o)| Some((m.as_ref()?.0 - o).abs())).collect(),
        );
        if beside <= 1.5 * trembles || q > 1e9 {
            return Some(out);
        }
        q *= 3.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slow swing measured with mistakes comes out nearer to the truth; a
    /// jerk is not smoothed away.
    #[test]
    fn evens_what_is_smooth_and_leaves_what_jerks() {
        let mut seed = 7u64;
        let mut chance = || {
            (0..12)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    (seed >> 33) as f64 / f64::from(1u32 << 31)
                })
                .sum::<f64>()
                - 6.0
        };
        let truth: Vec<f64> = (0..150).map(|i| 0.05 * (0.21 * f64::from(i)).sin()).collect();
        let seen: Vec<Option<(f64, f64)>> = truth
            .iter()
            .enumerate()
            .map(|(i, t)| (i % 13 != 5).then(|| (t + 0.004 * chance(), 1.0)))
            .collect();
        let out = even(&seen).unwrap();
        let off = |v: &dyn Fn(usize) -> Option<f64>| {
            let e: Vec<f64> =
                (0..150).filter_map(|i| v(i).map(|v| (v - truth[i]).powi(2))).collect();
            (e.iter().sum::<f64>() / e.len() as f64).sqrt()
        };
        let (before, after) = (off(&|i| seen[i].map(|m| m.0)), off(&|i| Some(out[i])));
        assert!(after < 0.5 * before, "{after} after {before}");
        let jerky: Vec<Option<(f64, f64)>> = (0..80)
            .map(|i| Some((if (i / 7) % 2 == 0 { 0.0 } else { 1.0 } + 0.001 * chance(), 1.0)))
            .collect();
        let out = even(&jerky).unwrap();
        let worst =
            out.iter().zip(&jerky).map(|(o, j)| (o - j.unwrap().0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.1, "{worst}");
    }
}
