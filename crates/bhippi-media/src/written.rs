//! What a point draws on a surface: its way on the surface with every movement
//! of the camera taken out, when it touched, and the marks it left.
//!
//! Whether a pen touched is read from its ink: a place it touched is never as
//! light again as it was before. The ink also says where the point really is:
//! the way is moved to where most ink lies under it.

use bhippi_draw::Pic;
use bhippi_draw::pic::Blend;
use serde_json::{Value, json};

use crate::canvas::{self, GROUND, MUTED, TEXT};
use crate::clip::Frames;
use crate::geo::{P, add, far, mul, sub};
use crate::planes::shared;
use crate::point::{Followed, Pose};
use crate::short;

/// Longest side of the straightened surface, in pixels.
const LONG: f64 = 1200.0;

pub struct Written {
    /// The way on the surface, in the pixels of its straightened picture.
    pub way: Vec<Option<P>>,
    /// Whether it touched; none when that cannot be seen.
    pub down: Vec<Option<bool>>,
    /// The part of the straightened surface where it drew: left, top, width, height.
    area: [f64; 4],
    /// That part as it looks when nothing covers it, at the end.
    left: Pic,
    /// Pixels of the straightened picture in one unit of the real size.
    unit: Option<f64>,
    /// From the straightened picture to the surface as on its first frame.
    back: Pose,
    /// How far beside the followed point the ink lies, in the film's pixels.
    pub beside: Option<P>,
}

/// The change of view that puts four corners onto four others.
pub fn corners_to(from: [P; 4], to: [P; 4]) -> Option<Pose> {
    let mut a = [[0f64; 9]; 8];
    for (i, (p, q)) in from.iter().zip(&to).enumerate() {
        a[2 * i] = [p[0], p[1], 1.0, 0.0, 0.0, 0.0, -p[0] * q[0], -p[1] * q[0], q[0]];
        a[2 * i + 1] = [0.0, 0.0, 0.0, p[0], p[1], 1.0, -p[0] * q[1], -p[1] * q[1], q[1]];
    }
    for i in 0..8 {
        let p = (i..8).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-12 {
            return None;
        }
        let row = a[i];
        for r in (0..8).filter(|r| *r != i) {
            let f = a[r][i] / row[i];
            (i..9).for_each(|c| a[r][c] -= f * row[c]);
        }
    }
    let h: [f64; 8] = std::array::from_fn(|i| a[i][8] / a[i][i]);
    Some(Pose([[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.0]]))
}

/// Of some values the one that this share of them stays under.
fn part(v: &mut [f32], t: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f64 * t).round() as usize;
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}

pub fn written(
    frames: &Frames,
    tip: &Followed,
    surface: &Followed,
    corners: &[P],
    real: Option<[f64; 2]>,
) -> Option<Written> {
    // From the surface as on its first frame to its straightened picture.
    let (straight, unit) = match (real, corners) {
        (Some([w, h]), [a, b, c, d, ..]) => {
            let k = LONG / w.max(h);
            (
                corners_to(
                    [*a, *b, *c, *d],
                    [[0.0, 0.0], [w * k, 0.0], [w * k, h * k], [0.0, h * k]],
                )?,
                Some(k),
            )
        }
        _ => (Pose([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]), None),
    };
    // From a frame to the straightened picture, and back.
    let n = frames.count;
    let first = surface.base();
    let onto: Vec<Option<(Pose, Pose)>> = (0..n)
        .map(|i| {
            let pose = surface.steps[i].filter(|s| s.sure)?.pose;
            let there = straight.of(&first).of(&pose.back()?);
            Some((there, there.back()?))
        })
        .collect();
    let tips: Vec<Option<P>> = (0..n).map(|i| tip.at(i)).collect();
    let known: Vec<usize> = (0..n).filter(|i| onto[*i].is_some() && tips[*i].is_some()).collect();
    if known.len() < 3 {
        return None;
    }
    let place = |i: usize, off: P| Some(onto[i].as_ref()?.0.put(add(tips[i]?, off)));
    let m = known.len();
    // The ground round each place on the way, in every frame: it is the
    // surface wherever nothing covers it.
    let ring = 9.0 * (frames.size[0].max(frames.size[1]) as f64 / 1280.0).max(0.6);
    const ROUND: usize = 12;
    let middle: Vec<P> = known.iter().map(|i| place(*i, [0.0; 2]).unwrap_or_default()).collect();
    let round: Vec<Vec<[f32; 3]>> = shared(n, |t| {
        let (Some((_, back)), Ok(p)) = (&onto[t], frames.get(t)) else {
            return vec![[f32::NAN; 3]; m];
        };
        middle
            .iter()
            .map(|s| {
                let c = back.put(*s);
                let some: Vec<[f32; 3]> = (0..ROUND)
                    .filter_map(|k| {
                        let (y, x) = (k as f64 / ROUND as f64 * std::f64::consts::TAU).sin_cos();
                        colour(&p, add(c, [ring * x, ring * y]))
                    })
                    .collect();
                if some.len() < ROUND * 2 / 3 { [f32::NAN; 3] } else { most(&some) }
            })
            .collect()
    });
    // What covers a place looks different from what is there most often.
    let ground: Vec<[f32; 3]> = {
        let mut all: Vec<[f32; 3]> = round
            .iter()
            .step_by((n / 40).max(1))
            .flatten()
            .copied()
            .filter(|c| c[0].is_finite())
            .collect();
        all.dedup();
        let whole =
            most(&all.iter().step_by((all.len() / 900).max(1)).copied().collect::<Vec<_>>());
        shared(m, |k| {
            let own: Vec<[f32; 3]> = round
                .iter()
                .map(|r| r[k])
                .filter(|c| c[0].is_finite() && apart(c, &whole) < 60.0)
                .collect();
            if own.len() < 4 { whole } else { most(&own) }
        })
    };
    let free =
        |t: usize, k: usize| round[t][k][0].is_finite() && apart(&round[t][k], &ground[k]) < 24.0;
    // Some frames shortly before the point came there and after it left.
    let away = |t: usize, k: usize| match (&onto[t], tips[t]) {
        (Some((_, back)), Some(tip)) => far(back.put(middle[k]), tip) > 1.5 * ring,
        _ => t.abs_diff(known[k]) > 2,
    };
    const EACH: usize = 9;
    let around: Vec<[Vec<usize>; 2]> = known
        .iter()
        .enumerate()
        .map(|(k, i)| {
            let open = |t: &usize| away(*t, k) && free(*t, k);
            [
                (0..*i).rev().filter(open).take(EACH).collect(),
                (i + 1..n).filter(open).take(EACH).collect(),
            ]
        })
        .collect();
    // How much the colour there changed, for some small moves of the way.
    const STEPS: i32 = 6;
    const STEP: f64 = 0.6;
    let side = (2 * STEPS + 1) as usize;
    let offs: Vec<P> = (0..side * side)
        .map(|k| [(k % side) as f64, (k / side) as f64].map(|v| (v - f64::from(STEPS)) * STEP))
        .collect();
    let zero = side * side / 2;
    let spots: Vec<Vec<P>> = offs
        .iter()
        .map(|o| known.iter().map(|i| place(*i, *o).unwrap_or_default()).collect())
        .collect();
    let mut asked: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (k, a) in around.iter().enumerate() {
        a.iter()
            .enumerate()
            .for_each(|(which, a)| a.iter().for_each(|t| asked[*t].push((k, which))));
    }
    let read: Vec<Vec<[f32; 3]>> = shared(n, |t| {
        let (Some((_, back)), Ok(p)) = (&onto[t], frames.get(t)) else { return Vec::new() };
        // Shade that lies over the place is taken out by the ground round it.
        let shade =
            |k: usize| -> [f32; 3] { std::array::from_fn(|c| ground[k][c] - round[t][k][c]) };
        asked[t]
            .iter()
            .flat_map(|(k, _)| {
                spots
                    .iter()
                    .map(|s| {
                        colour(&p, back.put(s[*k])).map_or([f32::NAN; 3], |c| plus(c, shade(*k)))
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    });
    let mut sums = vec![[[0f32; 4]; 2]; offs.len() * m];
    for (a, r) in asked.iter().zip(&read) {
        for ((k, which), r) in a.iter().zip(r.chunks(offs.len())) {
            for (o, c) in r.iter().enumerate().filter(|(_, c)| c[0].is_finite()) {
                let s = &mut sums[o * m + k][*which];
                (0..3).for_each(|j| s[j] += c[j]);
                s[3] += 1.0;
            }
        }
    }
    let change = |o: usize, k: usize| -> Option<[f32; 3]> {
        let [before, after] = &sums[o * m + k];
        if after[3] < 2.0 {
            return None;
        }
        let was =
            if before[3] < 2.0 { ground[k] } else { [0, 1, 2].map(|j| before[j] / before[3]) };
        Some([0, 1, 2].map(|j| after[j] / after[3] - was[j]))
    };
    // The ink's own colour against the surface: where most changed most.
    let ink_way = {
        let mut all: Vec<[f32; 3]> = (0..m).filter_map(|k| change(zero, k)).collect();
        all.sort_by(|a, b| size(b).total_cmp(&size(a)));
        all.truncate((all.len() / 3).max(1));
        let sum = all.iter().fold([0f32; 3], |s, c| plus(s, *c));
        let long = size(&sum).max(1e-6);
        sum.map(|v| v / long)
    };
    let drops: Vec<Vec<Option<f32>>> = (0..offs.len())
        .map(|o| {
            (0..m).map(|k| change(o, k).map(|c| (0..3).map(|j| c[j] * ink_way[j]).sum())).collect()
        })
        .collect();
    let mut strong: Vec<f32> = drops[zero].iter().flatten().copied().collect();
    let most_ink = part(&mut strong, 0.9).max(1.0);
    let sum =
        |d: &[Option<f32>]| d.iter().flatten().map(|v| v.clamp(0.0, 1.3 * most_ink)).sum::<f32>();
    let score: Vec<f32> = drops
        .iter()
        .zip(&offs)
        .map(|(d, o)| sum(d) * (1.0 - 0.012 * (o[0] * o[0] + o[1] * o[1]) as f32))
        .collect();
    let best = (0..offs.len()).max_by(|a, b| score[*a].total_cmp(&score[*b]))?;
    let mut strong: Vec<f32> = drops[best].iter().flatten().copied().collect();
    let ink = part(&mut strong, 0.8);
    // How far a place is from the ground round it before the point came there.
    let grain = {
        let along = |b: &[f32; 4], k: usize| {
            (0..3).map(|j| (b[j] / b[3] - ground[k][j]) * ink_way[j]).sum::<f32>().abs()
        };
        let mut v: Vec<f32> = (0..m)
            .filter_map(|k| {
                Some(&sums[best * m + k][0]).filter(|b| b[3] > 1.0).map(|b| along(b, k))
            })
            .collect();
        // Not once seen before: then by what changed least.
        if v.len() < 4 {
            part(&mut drops[best].iter().flatten().map(|v| v.abs()).collect::<Vec<_>>(), 0.15) * 1.5
        } else {
            part(&mut v, 0.5)
        }
    };
    let seen = ink > 12.0 && ink > 3.0 * grain;
    // Between the steps: the top of the hill over its neighbours.
    let beside = seen.then(|| {
        let (x, y) = (best % side, best / side);
        let top = |a: Option<f32>, b: f32, c: Option<f32>| match (a, c) {
            (Some(a), Some(c)) if a + c < 2.0 * b => {
                f64::from((a - c) / (2.0 * (a - 2.0 * b + c))).clamp(-0.5, 0.5)
            }
            _ => 0.0,
        };
        let at = |x: Option<usize>, y: Option<usize>| {
            x.zip(y).filter(|(x, y)| *x < side && *y < side).map(|(x, y)| score[y * side + x])
        };
        let dx = top(at(x.checked_sub(1), Some(y)), score[best], at(Some(x + 1), Some(y)));
        let dy = top(at(Some(x), y.checked_sub(1)), score[best], at(Some(x), Some(y + 1)));
        add(offs[best], [dx * STEP, dy * STEP])
    });
    let mut down: Vec<Option<bool>> = vec![None; n];
    if seen {
        for (k, i) in known.iter().enumerate() {
            // Going over an old line changes nothing: there the frames round
            // it decide.
            let was = &sums[best * m + k][0];
            let old = was[3] > 1.0
                && (0..3).map(|j| (was[j] / was[3] - ground[k][j]) * ink_way[j]).sum::<f32>()
                    > 0.42 * ink;
            down[*i] = drops[best][k].map(|v| v > 0.42 * ink).filter(|d| *d || !old);
        }
        settle(&mut down);
    }
    let off = beside.unwrap_or_default();
    let way: Vec<Option<P>> = (0..n).map(|i| place(i, off)).collect();
    // The part of the surface it drew on, with some room.
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (i, p) in way.iter().enumerate() {
        let (Some(p), true) = (p, !seen || down[i] == Some(true)) else { continue };
        (0..2).for_each(|j| (lo[j], hi[j]) = (lo[j].min(p[j]), hi[j].max(p[j])));
    }
    let room = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.08).max(14.0);
    let area = [lo[0] - room, lo[1] - room, hi[0] - lo[0] + 2.0 * room, hi[1] - lo[1] + 2.0 * room];
    let whole = most(&ground);
    let left = uncovered(frames, &onto, area, [whole, plus(whole, ink_way.map(|v| v * ink))]);
    Some(Written { way, down, area, left, unit, back: straight.back()?, beside })
}

/// Closes short gaps between touching frames, longer ones where it only went
/// over an old line; a gap with nothing known beside it stays unknown.
fn settle(down: &mut [Option<bool>]) {
    let n = down.len();
    let mut i = 0;
    while i < n {
        if down[i] == Some(true) {
            i += 1;
            continue;
        }
        let end = (i..n).find(|k| down[*k] == Some(true)).unwrap_or(n);
        let gap = &down[i..end];
        let off = gap.iter().filter(|d| **d == Some(false)).count();
        // Two touching frames on each side make a stroke that goes on.
        let on = |k: Option<usize>| k.is_some_and(|k| down.get(k).copied().flatten() == Some(true));
        let held =
            on(i.checked_sub(1)) && on(i.checked_sub(2)) && on(Some(end)) && on(Some(end + 1));
        if held && (off == 0 && gap.len() < 12 || gap.len() < 3) {
            down[i..end].fill(Some(true));
        } else if off > 0 {
            down[i..end].iter_mut().filter(|d| d.is_none()).for_each(|d| *d = Some(false));
        }
        i = end;
    }
}

/// The surface at the end of the film with nothing in front of it, as far as
/// it was ever seen: of the late frames what looks like the surface or its ink.
fn uncovered(
    frames: &Frames,
    onto: &[Option<(Pose, Pose)>],
    [x, y, w, h]: [f64; 4],
    [paper, ink]: [[f32; 3]; 2],
) -> Pic {
    let scale = (560.0 / w.max(h)).min(3.0);
    let (pw, ph) = (((w * scale) as usize).max(1), ((h * scale) as usize).max(1));
    let n = onto.len();
    let known: Vec<usize> = (0..n).rev().filter(|i| onto[*i].is_some()).collect();
    // The last ones all, the earlier ones more and more sparsely.
    let some: Vec<usize> =
        (0..36).map(|k| k + k * k / 9).map_while(|k| known.get(k).copied()).collect();
    let seen: Vec<Vec<[f32; 3]>> = shared(some.len(), |k| {
        let i = some[k];
        let (Some((_, back)), Ok(p)) = (&onto[i], frames.get(i)) else { return Vec::new() };
        (0..pw * ph)
            .map(|j| {
                let at = back.put([
                    x + ((j % pw) as f64 + 0.5) / scale,
                    y + ((j / pw) as f64 + 0.5) / scale,
                ]);
                colour(&p, at).unwrap_or([f32::NAN; 3])
            })
            .collect()
    });
    // How far a colour is from everything between the paper's and the ink's.
    let way = less(ink, paper);
    let long = way.iter().map(|v| v * v).sum::<f32>().max(1.0);
    let foreign = |c: &[f32; 3]| {
        let d = less(*c, paper);
        let t = ((0..3).map(|j| d[j] * way[j]).sum::<f32>() / long).clamp(0.0, 1.2);
        size(&less(d, way.map(|v| v * t)))
    };
    let mut out = canvas::blank(pw, ph, GROUND);
    let bright = |c: &[f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let mut v: Vec<([f32; 3], f32, f32)> = Vec::new();
    for (j, o) in out.px.iter_mut().enumerate() {
        v.clear();
        // The latest frames say most: that is how it looks in the end.
        v.extend(
            seen.iter()
                .enumerate()
                .filter_map(|(k, s)| Some((s.get(j)?, k)))
                .filter(|c| c.0[0].is_finite())
                .map(|(c, k)| (*c, foreign(c), 0.8f32.powi(k as i32))),
        );
        let Some(least) = v.iter().map(|c| c.1).min_by(f32::total_cmp) else { continue };
        v.iter_mut().for_each(|c| c.2 *= (-0.5 * ((c.1 - least) / 7.0).powi(2)).exp());
        v.sort_by(|a, b| bright(&a.0).total_cmp(&bright(&b.0)));
        let half = 0.5 * v.iter().map(|c| c.2).sum::<f32>();
        let mut sum = 0.0;
        let c = v
            .iter()
            .find(|c| {
                sum += c.2;
                sum >= half
            })
            .map_or(v[0].0, |c| c.0);
        *o = [c[0] as u8, c[1] as u8, c[2] as u8, 255];
    }
    out
}

fn plus(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn less(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn size(a: &[f32; 3]) -> f32 {
    a.iter().map(|v| v * v).sum::<f32>().sqrt()
}
fn apart(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    size(&less(*a, *b))
}

/// The colour at a place between pixels; none outside.
fn colour(p: &Pic, [x, y]: P) -> Option<[f32; 3]> {
    if !(x >= 0.0 && y >= 0.0 && x <= (p.w - 1) as f64 && y <= (p.h - 1) as f64) {
        return None;
    }
    let (i, k) = crate::planes::corners(p.w, p.h, x as f32, y as f32);
    Some(std::array::from_fn(|c| (0..4).map(|n| f32::from(p.px[i[n]][c]) * k[n]).sum()))
}

/// The colour that most of these are near to.
fn most(all: &[[f32; 3]]) -> [f32; 3] {
    let near = |c: &[f32; 3]| {
        all.iter()
            .filter(|o| apart(c, o) < 16.0)
            .fold(([0f32; 3], 0f32), |(s, n), o| (plus(s, *o), n + 1.0))
    };
    let (sum, n) =
        all.iter().map(near).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(([0.0; 3], 1.0));
    sum.map(|v| v / n.max(1.0))
}

impl Written {
    /// First and last frame of each stroke.
    pub fn strokes(&self) -> Vec<[usize; 2]> {
        let mut out: Vec<[usize; 2]> = Vec::new();
        for (i, d) in self.down.iter().enumerate() {
            if *d != Some(true) {
                continue;
            }
            match out.last_mut() {
                Some(l) if l[1] + 1 == i => l[1] = i,
                _ => out.push([i, i]),
            }
        }
        out
    }

    fn length(&self, from: usize, to: usize) -> f64 {
        (from + 1..=to).filter_map(|i| Some(far(self.way[i]?, self.way[i - 1]?))).sum()
    }

    pub fn told(&self, fps: Option<f64>, first: usize, unit_name: &str) -> Value {
        let strokes = self.strokes();
        let unit = self.unit.unwrap_or(1.0);
        let long: f64 = strokes.iter().map(|s| self.length(s[0], s[1])).sum();
        let seen = self.down.iter().any(Option::is_some);
        let mut out = json!({
            "touching_known": seen,
            "unit": if self.unit.is_some() { unit_name } else { "pixels of the surface as on its first frame" },
        });
        let Some(o) = out.as_object_mut() else { return out };
        if seen {
            let one = |s: &[usize; 2]| json!({ "frames": format!("{}-{}", s[0] + first, s[1] + first), "length": short(self.length(s[0], s[1]) / unit, 2) });
            // Of a long text the first ones; all are in the saved file.
            const SHOWN: usize = 40;
            o.insert("strokes".into(), strokes.iter().take(SHOWN).map(one).collect());
            if strokes.len() > SHOWN {
                o.insert("strokes_in_all".into(), strokes.len().into());
            }
            o.insert("length".into(), short(long / unit, 2));
            if let Some(f) = fps {
                let time: usize = strokes.iter().map(|s| s[1] - s[0]).sum();
                if time > 0 {
                    o.insert(
                        "mean_speed_each_second".into(),
                        short(long / unit / (time as f64 / f), 2),
                    );
                }
            }
            let open: Vec<usize> = (0..self.down.len())
                .filter(|i| self.way[*i].is_some() && self.down[*i].is_none())
                .collect();
            if !open.is_empty() {
                o.insert(
                    "touch_not_known_in".into(),
                    format!(
                        "{}: what it left there is not seen again",
                        crate::camera::runs(&open, first)
                    )
                    .into(),
                );
            }
            if let Some(b) = self.beside {
                o.insert("ink_lies_beside_the_point".into(), json!({ "px": [short(b[0], 2), short(b[1], 2)], "about": "the drawing is already moved onto the ink; for the point itself, move its key by this much" }));
            }
        } else {
            o.insert("why".into(), "No marks appear under the point (hidden, or it leaves none), so its whole way is shown.".into());
        }
        out
    }

    pub fn saved(&self, first: usize) -> Value {
        let unit = self.unit.unwrap_or(1.0);
        let rows: Vec<Value> = self
            .way
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let p = mul((*p)?, 1.0 / unit);
                Some(json!({ "frame": first + i, "x": short(p[0], 4), "y": short(p[1], 4), "touches": self.down[i] }))
            })
            .collect();
        json!({ "about": "the way on the surface itself, with the camera's movement taken out", "way": rows })
    }

    pub fn caption(&self, name: &str, on: &str) -> String {
        if self.down.iter().any(Option::is_some) {
            format!(
                "What {name} draws on {on}, from its way alone; beside it {on} itself at the end, for comparison"
            )
        } else {
            format!(
                "The way of {name} on {on}, dark to light in time; whether it touches cannot be seen"
            )
        }
    }

    /// The strokes up to a frame; the whole way when touching is not known.
    fn until(&self, i: usize) -> Vec<Vec<P>> {
        if self.down.iter().any(Option::is_some) {
            self.strokes()
                .into_iter()
                .filter(|s| s[0] <= i)
                .map(|s| (s[0]..=s[1].min(i)).filter_map(|j| self.way[j]).collect())
                .collect()
        } else {
            vec![self.way.iter().take(i + 1).flatten().copied().collect()]
        }
    }

    /// The same as smooth lines, in places of the surface on its first frame.
    pub fn lines(&self, i: usize) -> Vec<Vec<P>> {
        self.until(i)
            .iter()
            .map(|s| curved(s).into_iter().map(|p| self.back.put(p)).collect())
            .collect()
    }

    /// How long all strokes are up to a frame, and how many there are.
    pub fn so_far(&self, i: usize) -> (f64, usize) {
        let all = self.until(i);
        let long: f64 =
            all.iter().map(|s| s.windows(2).map(|w| far(w[0], w[1])).sum::<f64>()).sum();
        (long / self.unit.unwrap_or(1.0), all.len())
    }

    /// The place on the surface, in its own units.
    pub fn place(&self, i: usize) -> Option<P> {
        Some(mul((*self.way.get(i)?)?, 1.0 / self.unit.unwrap_or(1.0)))
    }

    /// The drawing up to a frame on a small white sheet.
    pub fn sheet(&self, i: usize, w: usize, h: usize) -> Pic {
        let mut out = canvas::blank(w, h, [250, 250, 248, 255]);
        let [x, y, aw, ah] = self.area;
        let k = (w as f64 / aw).min(h as f64 / ah);
        let off = [(w as f64 - k * aw) / 2.0, (h as f64 - k * ah) / 2.0];
        let wide = (h as f32 / 42.0).clamp(1.4, 4.0);
        for s in self.until(i) {
            let line: Vec<[f32; 2]> = curved(&s)
                .into_iter()
                .map(|p| [(off[0] + k * (p[0] - x)) as f32, (off[1] + k * (p[1] - y)) as f32])
                .collect();
            if let [one] = line[..] {
                canvas::dot(&mut out, one, wide, [24, 26, 32, 255]);
            }
            canvas::line(&mut out, &line, false, wide, [24, 26, 32, 255]);
        }
        out
    }

    /// What was drawn, and the surface itself.
    pub fn picture(&self) -> Pic {
        let [x, y, w, _] = self.area;
        let scale = self.left.w as f64 / w;
        let (pw, ph) = (self.left.w, self.left.h);
        let mut drawn = canvas::blank(pw, ph, [250, 250, 248, 255]);
        let put = |p: P| mul(sub(p, [x, y]), scale).map(|v| v as f32);
        let wide = (0.0045 * pw.max(ph) as f32).clamp(2.0, 4.5);
        let seen = self.down.iter().any(Option::is_some);
        if seen {
            for s in self.strokes() {
                let line: Vec<P> = (s[0]..=s[1]).filter_map(|i| self.way[i]).collect();
                let line: Vec<[f32; 2]> = curved(&line).into_iter().map(put).collect();
                if line.len() < 2 {
                    line.first()
                        .iter()
                        .for_each(|p| canvas::dot(&mut drawn, **p, wide, [24, 26, 32, 255]));
                }
                canvas::line(&mut drawn, &line, false, wide, [24, 26, 32, 255]);
            }
        } else {
            let line: Vec<P> = self.way.iter().flatten().copied().collect();
            let line = curved(&line);
            for (k, w) in line.windows(2).enumerate() {
                let t = 0.95 - 0.72 * k as f32 / line.len() as f32;
                canvas::line(
                    &mut drawn,
                    &[put(w[0]), put(w[1])],
                    false,
                    wide,
                    crate::chart::ramp(1.05 - t),
                );
            }
        }
        let head = 26i32;
        let mut out = canvas::blank(2 * pw + 14, ph + head as usize, GROUND);
        canvas::text(&mut out, [2.0, 17.0], 13.5, "from the followed way", TEXT);
        canvas::text(
            &mut out,
            [(pw + 16) as f32, 17.0],
            13.5,
            "the surface itself, late in the film",
            MUTED,
        );
        out.lay(&drawn, [0, head], 1.0, Blend::Normal);
        out.lay(&self.left, [pw as i32 + 14, head], 1.0, Blend::Normal);
        out
    }
}

/// A smooth line through all points (Catmull and Rom).
fn curved(p: &[P]) -> Vec<P> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let at = |i: i64| p[i.clamp(0, p.len() as i64 - 1) as usize];
    let mut out = Vec::new();
    for i in 0..p.len() as i64 - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 0..6 {
            let t = f64::from(k) / 6.0;
            out.push([0, 1].map(|j| {
                0.5 * (2.0 * b[j]
                    + (c[j] - a[j]) * t
                    + (2.0 * a[j] - 5.0 * b[j] + 4.0 * c[j] - d[j]) * t * t
                    + (3.0 * b[j] - a[j] - 3.0 * c[j] + d[j]) * t * t * t)
            }));
        }
    }
    out.push(p[p.len() - 1]);
    out
}
