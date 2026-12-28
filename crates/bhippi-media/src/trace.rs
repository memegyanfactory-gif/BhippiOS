//! `picture_trace`: the exact outline of a thing in a picture. An agent gives
//! a rough line or a point inside; the line is drawn onto the edge itself, to
//! a part of a pixel, and comes back as points, as path data for a drawing
//! and as numbers that say how far off the rough line was.

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, CYAN, GREEN, RED, View, YELLOW, with_rulers};
use crate::field::{Edges, Field, bright};
use crate::files::{picture, png, store};
use crate::follow::held;
use crate::geo::{self, P, add, far, from_line, mul, side, slim, stepped, sub, unit};
use crate::planes::{depth, shared};
use crate::{Answer, Place, Problem, short};

const FOLLOW: &[&str] = &["edge", "dark_line", "light_line"];

pub const TOOL: Tool = Tool {
    name: "picture_trace",
    family: "pictures",
    about: "Finds the exact outline of a thing in a picture. Give a rough line (`points`) and it is laid onto the edge it runs along, or a point inside (`at`) for a patch of one colour. Returns the outline as points and as a `path` for draw_run, how far off the rough line was, and a picture of both.",
    params: &[
        must("file", Kind::Text, "The picture"),
        may(
            "points",
            Kind::Numbers,
            "The rough line: [x, y, x, y, …] in the picture's own pixels, 6 to 40 points",
        ),
        may("closed", Kind::Flag, "false for a line that does not come back to its start (true)"),
        may(
            "reach",
            Kind::Number,
            "How far from the rough line to look, in pixels (found from the size of the thing)",
        ),
        may(
            "follow",
            Kind::Word(FOLLOW),
            "edge: where two colours meet (default); dark_line or light_line: the middle of a drawn line",
        ),
        may("at", Kind::Numbers, "Instead of points: [x, y] inside a patch of one colour"),
        may("tolerance", Kind::Number, "With `at`: how far colours may differ, 0 to 100 (10)"),
        may("check", Kind::Flag, "Only say how far the given line is off, and where (false)"),
        may(
            "detail",
            Kind::Number,
            "How far the result may stray from the edge to stay simple, in pixels (0.5)",
        ),
        may("save", Kind::Text, "Also write the picture with the line on it, at full size: a .png"),
        may("color", Kind::Text, "Colour of the line in `save` (#ffd400)"),
        may("width", Kind::Number, "Width of the line in `save`, in pixels (3)"),
        may(
            "cut",
            Kind::Text,
            "Also write only what the outline holds, on an empty ground: a .png",
        ),
        may("replace", Kind::Flag, "`save` and `cut` may write over files that are there"),
    ],
    run: trace,
};

/// What a line can lie on: an edge, or the middle of a drawn line.
enum Ground {
    Edge(Edges),
    /// Brightness, and 1 for dark lines, -1 for light ones.
    Line(Field, [usize; 2], f32),
}

impl Ground {
    fn new(p: &Pic, area: [usize; 4], follow: &str) -> Self {
        if follow == "edge" {
            return Self::Edge(Edges::of(p, area, 1.0));
        }
        let [x, y, w, h] = area;
        let part = p.cut(x as i32, y as i32, w, h);
        let f = Field::of(&part, |c| bright(c) * f32::from(c[3]) / 255.0).blurred(1.0);
        Self::Line(f, [x, y], if follow == "dark_line" { 1.0 } else { -1.0 })
    }

    /// How much there is to lie on at a point, for a line that runs across `n`.
    fn strength(&self, at: P, n: P) -> f32 {
        match self {
            Self::Edge(e) => e.across(at, n),
            Self::Line(f, from, sign) => {
                let get = |k: f64| {
                    f.at(at[0] + n[0] * k - from[0] as f64, at[1] + n[1] * k - from[1] as f64)
                };
                let middle = get(0.0);
                // Thin and thick lines: the better of two widths.
                [2.0, 4.0]
                    .map(|k| {
                        // Both sides must differ, or it is only an edge.
                        let (a, b) = ((get(k) - middle) * sign, (get(-k) - middle) * sign);
                        a.min(b)
                    })
                    .into_iter()
                    .fold(0.0, f32::max)
            }
        }
    }
}

/// What tells the outline of a thing from other edges near it. Outside of it
/// lies the ground as it looks further out. In a drawing a dark line runs along
/// it, and the outline is that line's outer side; a shadow has none. Of two
/// edges that are as good the outer one counts.
struct Cues {
    from: P,
    light: Field,
    /// For each stretch of the line: its middle, where its part of the picture
    /// begins, and how well the ground near there explains each place, 0 to 1.
    parts: Vec<(P, P, Field)>,
    /// Pixels of the picture for one place of these.
    step: f64,
    /// 1 when the way across the line points into the thing, else -1.
    into: f64,
    reach: f64,
}

impl Cues {
    fn of(p: &Pic, rough: &[P], reach: f64, [x, y, w, h]: [usize; 4]) -> Self {
        // How much one colour says for another, by the square of their distance.
        let alike: Vec<f32> = (0..256u16).map(|i| (-(f32::from(i) + 0.5) / 32.0).exp()).collect();
        let step = (reach / 24.0).round().max(1.0);
        let long = (2.0 * reach).max(30.0);
        let close = long / 2.0 + reach + 8.0;
        let round = close + 40.0;
        let middles = stepped(rough, true, long);
        let parts = shared(middles.len(), |k| {
            let c = middles[k];
            let lo = c.map(|v| (v - round).floor().max(0.0));
            let hi = [(c[0] + round).ceil().min(p.w as f64), (c[1] + round).ceil().min(p.h as f64)];
            let (w, h) = [0, 1].map(|k| ((hi[k] - lo[k]) / step).ceil().max(1.0) as usize).into();
            let own: Vec<P> = rough.iter().map(|q| mul(sub(*q, lo), 1.0 / step)).collect();
            let deep = depth(&held(&own, w, h), w, h);
            let at =
                |i: usize| add(lo, [((i % w) as f64 + 0.5) * step, ((i / w) as f64 + 0.5) * step]);
            let colour = |i: usize| -> [f32; 4] {
                let q = at(i);
                let c = p.px[(q[1] as usize).min(p.h - 1) * p.w + (q[0] as usize).min(p.w - 1)]
                    .map(f32::from);
                [c[0] * c[3] / 255.0, c[1] * c[3] / 255.0, c[2] * c[3] / 255.0, c[3]]
            };
            let sure: Vec<usize> =
                (0..w * h).filter(|i| f64::from(deep[*i]) * step < -reach).collect();
            let some: Vec<([f32; 4], f32)> = sure
                .iter()
                .step_by(sure.len().div_ceil(500).max(1))
                .map(|i| (colour(*i), (-far(at(*i), c).powi(2) / (2.0 * 35.0 * 35.0)).exp() as f32))
                .collect();
            let all: f32 = some.iter().map(|s| s.1).sum();
            let one = |i: usize| {
                let q = sub(at(i), c);
                if f64::from(deep[i].abs()) * step > reach + 8.0
                    || q[0].abs().max(q[1].abs()) > close
                {
                    return 0.0;
                }
                if some.len() < 20 {
                    return 0.5;
                }
                let own = colour(i);
                let sum: f32 = some
                    .iter()
                    .map(|(c, k)| {
                        alike
                            .get(
                                ((0..4).map(|n| (c[n] - own[n]).powi(2)).sum::<f32>() / 16.0)
                                    as usize,
                            )
                            .map_or(0.0, |a| a * k)
                    })
                    .sum();
                // An eighth of what lies there is enough to be a part of it.
                (sum / all / 0.12).min(1.0)
            };
            (c, lo, Field { w, h, v: (0..w * h).map(one).collect() })
        });
        // The outline runs one way or the other round the thing.
        let into = if geo::surface(rough) > 0.0 { 1.0 } else { -1.0 };
        let light =
            Field::of(&p.cut(x as i32, y as i32, w, h), |c| bright(c) * f32::from(c[3]) / 255.0)
                .blurred(0.6);
        Self { from: [x as f64, y as f64], light, parts, step, into, reach }
    }

    /// How good each place across the line is, about 1 for a clear edge; from
    /// how strong the edges are there. `line`: its points, and the way across
    /// it at each. `near`: it lies on the outline already, and only its own
    /// edge and the drawn line count.
    fn weighed(
        &self,
        [p, across]: [&[P]; 2],
        s: &[f32],
        usual: f32,
        many: usize,
        fine: f64,
        near: bool,
    ) -> Vec<f32> {
        let half = (many / 2) as isize;
        let of = |px: f64| (px / fine).round() as isize;
        let (room, into) = (of(8.0), self.into as isize);
        // The middle of a dark line 1 to 3 pixels inside of each place.
        let lines: Vec<f32> = p
            .iter()
            .zip(across)
            .flat_map(|(p, n)| {
                let light: Vec<f32> = (-half - room..=half + room)
                    .map(|k| {
                        let q = sub(add(*p, mul(*n, k as f64 * fine)), self.from);
                        self.light.at(q[0], q[1])
                    })
                    .collect();
                let dark = |k: isize| {
                    let get =
                        |k: isize| usize::try_from(k + half + room).ok().and_then(|k| light.get(k));
                    [3.0, 4.5]
                        .iter()
                        .filter_map(|w| {
                            // Both sides must be lighter, or it is only an edge.
                            let (a, b, c) = (get(k - of(*w))?, get(k)?, get(k + of(*w))?);
                            Some((a.min(*c) - b) / (a.min(*c) + 20.0))
                        })
                        .fold(0.0, f32::max)
                };
                (-half..=half)
                    .map(|k| (of(1.0)..=of(3.0)).map(|d| dark(k + into * d)).fold(0.0, f32::max))
                    .collect::<Vec<_>>()
            })
            .zip(s)
            .map(|(line, s)| (line / 0.25).min(1.0) * (s / usual / 0.2).min(1.0))
            .collect();
        // It is a drawing when such a line runs along most of the outline.
        let share = lines.chunks(many).filter(|l| l.iter().any(|v| *v > 0.5)).count() as f32
            / p.len() as f32;
        let drawn = ((share - 0.4) / 0.3).clamp(0.0, 1.0);
        let mut out = Vec::with_capacity(s.len());
        for (i, (p, n)) in p.iter().zip(across).enumerate() {
            let part = self.parts.iter().min_by(|a, b| far(a.0, *p).total_cmp(&far(b.0, *p)));
            let ground = |o: f64| {
                part.map_or(0.5, |(_, from, like)| {
                    let q = mul(sub(add(*p, mul(*n, o)), *from), 1.0 / self.step);
                    like.at(q[0], q[1])
                })
            };
            for k in 0..many {
                let (o, k) = ((k as isize - half) as f64 * fine, i * many + k);
                let [inside, outside] = [self.into, -self.into]
                    .map(|w| (ground(o + 2.0 * w) + ground(o + 4.0 * w)) / 2.0);
                // A drawn line counts in full where the ground begins beyond it.
                let line = 1.2 * drawn * lines[k] * (2.0 * outside).clamp(0.25, 1.0);
                let edge = s[k] / usual;
                let first = edge.min(0.7) + 0.5 * outside
                    - 0.3 * inside
                    - 0.3 * (o * self.into / self.reach) as f32;
                out.push(line + if near { edge.min(1.25) } else { first });
            }
        }
        out
    }
}

/// The way across a line at each of its points.
fn normals(p: &[P], closed: bool) -> Vec<P> {
    let n = p.len() as isize;
    let get = |i: isize| {
        if closed { p[i.rem_euclid(n) as usize] } else { p[i.clamp(0, n - 1) as usize] }
    };
    (0..n).map(|i| side(unit(sub(get(i + 2), get(i - 2))))).collect()
}

/// Moves a line onto the strongest edge near it, all along at once: each
/// point may move only a little more than the one before (dynamic
/// programming); `near` as in [`Cues::weighed`]. Returns the moved points and
/// how strong the edge is there against the usual one.
fn settle(
    ground: &Ground,
    cues: Option<&Cues>,
    near: bool,
    p: &[P],
    closed: bool,
    reach: f64,
) -> Vec<(P, f32)> {
    let n = p.len();
    let fine = if reach <= 16.0 { 0.5 } else { 1.0 };
    let half = (reach / fine).ceil() as isize;
    let many = (half * 2 + 1) as usize;
    let across = normals(p, closed);
    let mut s = vec![0f32; n * many];
    for i in 0..n {
        for k in 0..many {
            let o = (k as isize - half) as f64 * fine;
            s[i * many + k] = ground.strength(add(p[i], mul(across[i], o)), across[i]);
        }
    }
    // What a clear edge is here: the usual best of a point.
    let mut best: Vec<f32> =
        s.chunks(many).map(|c| c.iter().copied().fold(0.0, f32::max)).collect();
    best.sort_by(f32::total_cmp);
    let usual = best[n / 2].max(1.0);
    let good = match cues {
        Some(cues) => cues.weighed([p, &across], &s, usual, many, fine, near),
        None => s.iter().map(|s| (s / usual).min(1.25)).collect(),
    };
    // At first it does not jump to and fro between two edges side by side;
    // then it bends into the corners.
    let stiff = if cues.is_some() && !near { 1.0 } else { 0.2 };
    let step = far(p[0], p[1.min(n - 1)]).max(0.5);
    let free = ((step * 0.9 / fine).round() as isize).max(1);
    // A closed line is gone round twice, so that its ends agree.
    let rounds = if closed { 2 * n } else { n };
    let mut cost = vec![0f32; many];
    let mut from = vec![0i8; rounds * many];
    for r in 0..rounds {
        let i = r % n;
        let before = cost.clone();
        for k in 0..many {
            let o = (k as isize - half) as f64 * fine / reach;
            let here = 0.3 * (o * o) as f32 - good[i * many + k];
            let mut least = (f32::MAX, 0);
            for d in -free..=free {
                let k = k as isize + d;
                if (0..many as isize).contains(&k) {
                    let bend = stiff * (d as f64 * fine / step).powi(2) as f32;
                    let c = before[k as usize] + bend;
                    if c < least.0 || (c == least.0 && d == 0) {
                        least = (c, d);
                    }
                }
            }
            cost[k] = least.0 + here;
            from[r * many + k] = least.1 as i8;
        }
        // Kept small, so that long lines stay exact.
        let low = cost.iter().copied().fold(f32::MAX, f32::min);
        cost.iter_mut().for_each(|c| *c -= low);
    }
    let mut k = (0..many).min_by(|a, b| cost[*a].total_cmp(&cost[*b])).unwrap_or(0);
    let mut place = vec![0usize; rounds];
    for r in (0..rounds).rev() {
        place[r] = k;
        k = (k as isize + isize::from(from[r * many + k])) as usize;
    }
    let first = if closed { n / 2 } else { 0 };
    let mut out = vec![([0.0; 2], 0.0); n];
    for (r, k) in place.iter().enumerate().skip(first).take(n) {
        let i = r % n;
        let o = (*k as isize - half) as f64 * fine;
        out[i] = (add(p[i], mul(across[i], o)), s[i * many + k] / usual);
    }
    out
}

/// At a corner that the rough line missed, some points have no edge to lie
/// on. Such a short run is left out, and the sides beside it go on until they
/// meet: the sharper they turn, the longer it may be.
fn bridged(moved: &[(P, f32)], closed: bool, reach: f64, step: f64) -> Vec<P> {
    let n = moved.len();
    let mut lost: Vec<bool> = moved.iter().map(|m| m.1 < 0.35).collect();
    let Some(start) = (0..n).find(|i| !lost[*i]) else {
        return moved.iter().map(|m| m.0).collect();
    };
    let start = if closed { start } else { 0 };
    let id = |k: usize| (start + k) % n;
    // One or two on an edge between lost ones lie on some other edge.
    let mut since = None;
    for k in 0..n {
        if lost[id(k)] {
            if let Some(s) = since.filter(|s| k - s <= 3) {
                (s..k).for_each(|k| lost[id(k)] = true);
            }
            since = Some(k);
        }
    }
    let few = (8.0 / step).round().max(3.0) as usize;
    let mut out: Vec<P> = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if !lost[id(i)] {
            out.push(moved[id(i)].0);
            i += 1;
            continue;
        }
        let end = (i..n).find(|k| !lost[id(*k)]).unwrap_or(n);
        let side_of = |k: Vec<usize>| -> Vec<P> {
            k.into_iter().map(id).take_while(|k| !lost[*k]).map(|k| moved[k].0).collect()
        };
        let before = side_of((1..=few).filter(|k| closed || *k <= i).map(|k| i + n - k).collect());
        let after = side_of((end..end + few).filter(|k| closed || *k < n).collect());
        let long = (end - i + 1) as f64 * step;
        let corner = meet(&before, &after).filter(|(c, turn)| {
            let way = far(*c, before[0]) + far(*c, after[0]);
            long < reach * (1.5 + 7.0 * ((turn - 40.0) / 50.0).clamp(0.0, 1.0))
                && way < 1.3 * long + 2.0 * step
        });
        match corner {
            Some((c, _)) if (end - i) * 3 <= n => out.push(c),
            _ => out.extend((i..end).map(|k| moved[id(k)].0)),
        }
        i = end;
    }
    out
}

/// Where two sides of a corner meet when they go on, and by how many degrees
/// the line turns there. The points of each side are counted from the corner.
fn meet(before: &[P], after: &[P]) -> Option<(P, f64)> {
    if before.len() < 3 || after.len() < 3 {
        return None;
    }
    let (p, u) = geo::straightest(before);
    let (q, v) = geo::straightest(after);
    let along = |u: P, way: P| if geo::dot(u, way) < 0.0 { mul(u, -1.0) } else { u };
    let u = along(u, sub(before[0], before[before.len() - 1]));
    let v = along(v, sub(after[after.len() - 1], after[0]));
    let k = u[0] * v[1] - u[1] * v[0];
    if k.abs() < 0.2 {
        return None;
    }
    let d = sub(q, p);
    let c = add(p, mul(u, (d[0] * v[1] - d[1] * v[0]) / k));
    // Ahead of the one side, and the other goes on from it.
    let is_ahead = geo::dot(sub(c, before[0]), u) > -2.0 && geo::dot(sub(after[0], c), v) > -2.0;
    is_ahead.then(|| (c, geo::dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()))
}

/// Without small loops: where a line crosses itself soon after, it goes on
/// from the crossing.
fn uncrossed(p: &[P], most: usize) -> Vec<P> {
    let cross = |a: P, b: P| a[0] * b[1] - a[1] * b[0];
    let mut out = Vec::with_capacity(p.len());
    let mut i = 0;
    while i < p.len() {
        out.push(p[i]);
        let Some(next) = p.get(i + 1) else { break };
        let (a, u) = (p[i], sub(*next, p[i]));
        // The farthest crossing takes all loops at once.
        let hit = (i + 2..(i + most).min(p.len() - 1)).rev().find_map(|j| {
            let (b, v) = (p[j], sub(p[j + 1], p[j]));
            let k = cross(u, v);
            let (s, t) = (cross(sub(b, a), v) / k, cross(sub(b, a), u) / k);
            (k.abs() > 1e-9 && (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t))
                .then(|| (j, add(a, mul(u, s))))
        });
        match hit {
            Some((j, c)) => {
                out.push(c);
                i = j + 1;
            }
            None => i += 1,
        }
    }
    out
}

/// Without points where the moved line runs back on itself or round a small
/// loop.
fn unfolded(p: &[P], closed: bool, step: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::with_capacity(p.len());
    for q in p {
        while let [.., a, b] = out[..]
            && geo::dot(sub(b, a), sub(*q, b)) < -0.5 * far(a, b) * far(b, *q)
        {
            out.pop();
        }
        out.push(*q);
    }
    // A closed line twice, so that a loop at its seam is seen too.
    for _ in 0..if closed { 2 } else { 1 } {
        out = uncrossed(&out, (40.0 / step) as usize);
        if closed {
            let half = out.len() / 2;
            out.rotate_left(half);
        }
    }
    stepped(&out, closed, step)
}

/// A line traced onto the edge it runs along.
pub struct Traced {
    pub line: Vec<P>,
    /// How strong the edge is at each point, against the usual one here.
    pub clear: Vec<f32>,
}

/// Lays a rough line onto an edge.
pub fn onto_edge(p: &Pic, rough: &[P], closed: bool, reach: f64, follow: &str) -> Traced {
    let size = [p.w as f64, p.h as f64];
    let more = reach * 2.0 + 6.0;
    let box_ = |k: usize| {
        let lo = rough.iter().map(|q| q[k]).fold(f64::MAX, f64::min) - more;
        let hi = rough.iter().map(|q| q[k]).fold(f64::MIN, f64::max) + more;
        let lo = lo.floor().clamp(0.0, size[k] - 1.0);
        (lo as usize, (hi.ceil().clamp(lo + 1.0, size[k]) - lo) as usize)
    };
    let ((x, w), (y, h)) = (box_(0), box_(1));
    let ground = Ground::new(p, [x, y, w, h], follow);
    let step = (geo::length(rough, closed) / 900.0).clamp(1.5, 4.0);
    let mut line = stepped(rough, closed, step);
    let cues = (closed && follow == "edge" && reach > 2.0)
        .then(|| Cues::of(p, rough, reach, [x, y, w, h]));
    let mut r = reach;
    for k in 0..4 {
        let moved = settle(&ground, cues.as_ref(), k > 1, &line, closed, r);
        line = unfolded(&bridged(&moved, closed, r, step), closed, step);
        r = (r / 2.0).max(2.0);
    }
    // To a part of a pixel: the middle of the hill of the edge's strength.
    let across = normals(&line, closed);
    let mut clear = Vec::with_capacity(line.len());
    let moves: Vec<f64> = line
        .iter()
        .zip(&across)
        .map(|(q, n)| {
            let v: Vec<f32> = (-6..=6)
                .map(|i| ground.strength(add(*q, mul(*n, f64::from(i) * 0.25)), *n))
                .collect();
            // Up the hill it stands on; a higher one beside it does not count.
            let mut at = 6usize;
            while let Some(next) = [at.wrapping_sub(1), at + 1]
                .into_iter()
                .find(|i| v.get(*i).is_some_and(|o| *o > v[at]))
            {
                at = next;
            }
            let on = |i: &usize| v[*i] > 0.6 * v[at];
            let (mut sum, mut mean) = (0.0, 0.0);
            for i in (0..at).rev().take_while(on).chain((at..v.len()).take_while(on)) {
                let k = f64::from(v[i]).powi(4);
                (sum, mean) = (sum + k, mean + k * (i as f64 * 0.25 - 1.5));
            }
            clear.push(v[at]);
            if sum > 0.0 { mean / sum } else { 0.0 }
        })
        .collect();
    let n = line.len();
    let calm = |i: usize| {
        // The middle one of five: single points do not stand out.
        let mut near: Vec<f64> = (0..5)
            .map(|k| {
                let k = i as isize + k - 2;
                let k = if closed { k.rem_euclid(n as isize) } else { k.clamp(0, n as isize - 1) };
                moves[k as usize]
            })
            .collect();
        near.sort_by(f64::total_cmp);
        near[2]
    };
    let line: Vec<P> = (0..n).map(|i| add(line[i], mul(across[i], calm(i)))).collect();
    // A blunt tip stays blunt: a corner moves only where the picture goes on
    // with it. A third of the way there it must look like the side it comes
    // from, not like the side it goes to.
    let look = |q: P| p.sample(q[0] as f32, q[1] as f32);
    let fits = |was: P, new: P| {
        let way = sub(new, was);
        let here = look(add(was, mul(way, 1.0 / 3.0)));
        let ahead = mul(unit(way), 3.0);
        let (own, other) = (look(sub(was, ahead)), look(add(new, ahead)));
        let apart = |a: [f32; 4], b: [f32; 4]| (0..4).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>();
        far(was, new) < 1.0 || apart(here, own) <= apart(here, other)
    };
    let line = geo::sharpened(&line, closed, step, fits);
    let mut usual = clear.clone();
    usual.sort_by(f32::total_cmp);
    let usual = usual[n / 2].max(1.0);
    Traced { line, clear: clear.into_iter().map(|c| c / usual).collect() }
}

/// The patch of like colour that holds a point, without holes: its outline
/// along the pixels' borders, how many pixels, and whether it meets the
/// picture's own border.
fn patch(p: &Pic, at: P, tolerance: f64) -> (Vec<P>, usize, bool) {
    let (w, h) = (p.w as i32, p.h as i32);
    let at = [at[0].floor() as i32, at[1].floor() as i32];
    // The usual colour round the point, not one grain of it.
    let mut near: Vec<[u8; 4]> =
        (0..9).filter_map(|i| p.get(at[0] + i % 3 - 1, at[1] + i / 3 - 1)).collect();
    let like = [0, 1, 2, 3].map(|k| {
        near.sort_unstable_by_key(|c| c[k]);
        i32::from(near[near.len() / 2][k])
    });
    let most = (tolerance * 2.55).round() as i32;
    let fits = |c: [u8; 4]| {
        if c[3] < 8 && like[3] < 8 {
            return true;
        }
        (0..4).all(|k| (i32::from(c[k]) - like[k]).abs() <= most)
    };
    let mut on = vec![false; p.px.len()];
    let mut todo = vec![at];
    let i = |x: i32, y: i32| y as usize * p.w + x as usize;
    while let Some([x, y]) = todo.pop() {
        if x < 0
            || y < 0
            || x >= w
            || y >= h
            || on[i(x, y)]
            || !(fits(p.px[i(x, y)]) || [x, y] == at)
        {
            continue;
        }
        on[i(x, y)] = true;
        todo.extend([[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]]);
    }
    let many = on.iter().filter(|v| **v).count();
    let has = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && on[i(x, y)];
    let border =
        (0..w).any(|x| has(x, 0) || has(x, h - 1)) || (0..h).any(|y| has(0, y) || has(w - 1, y));
    // Round the outside with the patch on the right hand.
    let first = on.iter().position(|v| *v).unwrap_or(0);
    let start = [(first % p.w) as i32, (first / p.w) as i32];
    let (mut q, mut way) = (start, [1, 0]);
    let mut line = Vec::new();
    loop {
        line.push([f64::from(q[0]), f64::from(q[1])]);
        q = [q[0] + way[0], q[1] + way[1]];
        // The cells ahead, to the right and to the left of the way.
        let cell = |side: i32| {
            let x = q[0] * 2 + way[0] - way[1] * side;
            let y = q[1] * 2 + way[1] + way[0] * side;
            has((x - 1).div_euclid(2), (y - 1).div_euclid(2))
        };
        way = match (cell(1), cell(-1)) {
            (false, _) => [-way[1], way[0]],
            (true, false) => way,
            (true, true) => [way[1], -way[0]],
        };
        if (q == start && way == [1, 0]) || line.len() > on.len() * 4 {
            break;
        }
    }
    (line, many, border)
}

/// How far each point of a line is from another line.
fn offs(line: &[P], onto: &[P], closed: bool) -> Vec<f64> {
    line.iter().map(|q| from_line(*q, onto, closed).0).collect()
}

fn tell_off(name: &str, line: &[P], off: &[f64], out: &mut Answer) {
    let n = off.len().max(1) as f64;
    let mean = off.iter().sum::<f64>() / n;
    let worst = off.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
    let (i, worst) = worst.map_or((0, 0.0), |(i, v)| (i, *v));
    let over = off.iter().filter(|v| **v > 3.0).count() as f64 / n * 100.0;
    out.fact(
        name,
        json!({
            "mean": short(mean, 2), "worst": short(worst, 1),
            "worst_at": line.get(i).map(|q| q.map(|v| short(v, 0))),
            "more_than_3_percent": short(over, 0),
        }),
    );
}

fn colour(a: &Args, or: [u8; 4]) -> Result<[u8; 4], Problem> {
    let Some(c) = a.text("color") else { return Ok(or) };
    bhippi_draw::args::hex(c)
        .ok_or_else(|| a.wrong("color", format!("{c} is no colour."), "Write it as #ffd400."))
}

fn trace(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let file = a.text("file").unwrap_or_default();
    let p = picture(&place.read(file)?)?;
    let size = [p.w, p.h];
    let mut out = Answer::default();
    out.fact("size", json!(size));
    let detail = a.within("detail", 0.1, 50.0, 0.5)?;
    let long = p.w.max(p.h) as f64;
    let (given, at) = (a.points("points")?, a.points("at")?);
    let inside = |q: &P| q[0] >= 0.0 && q[1] >= 0.0 && q[0] <= p.w as f64 && q[1] <= p.h as f64;
    let closed = !a.has("closed") || a.flag("closed");
    let check = a.flag("check");

    let (rough, traced) = if let [at] = at[..] {
        if !given.is_empty() {
            let fix = "Give points for a rough outline, or at for a patch of one colour.";
            return Err(a.wrong("at", "It cannot go with `points`.", fix));
        }
        if !inside(&at) || at[0] >= p.w as f64 || at[1] >= p.h as f64 {
            let m = format!("The picture is {} by {} pixels.", p.w, p.h);
            return Err(a.wrong("at", m, "Give a point inside it."));
        }
        let (line, many, border) = patch(&p, at, a.within("tolerance", 0.0, 100.0, 10.0)?);
        out.fact("pixels", many);
        if border {
            out.fact("note", "The patch reaches the picture's border; with a smaller tolerance it may stop before.");
        }
        let t = if line.len() < 12 {
            Traced { clear: vec![1.0; line.len()], line }
        } else {
            onto_edge(&p, &rounded(&line), true, 2.0, "edge")
        };
        (None, t)
    } else {
        let need = if closed { 3 } else { 2 };
        if given.len() < need {
            let m = format!("{} points are too few.", given.len());
            return Err(a.wrong("points", m, "Give the rough line as [x, y, x, y, …], or `at`."));
        }
        if let Some(q) = given.iter().find(|q| !inside(q)) {
            let m = format!("[{}, {}] is outside the picture of {} by {}.", q[0], q[1], p.w, p.h);
            return Err(a.wrong(
                "points",
                m,
                "Use the picture's own pixels, as picture_look's rulers show them.",
            ));
        }
        if geo::length(&given, closed) < 8.0 {
            return Err(a.wrong(
                "points",
                "The line is shorter than 8 pixels.",
                "Give a longer one.",
            ));
        }
        // As far as a careful guess is off: by the size of the thing too.
        let (lo, hi) = bounds(&given);
        let usual = (long * 0.015).min(far(lo, hi) * 0.07).clamp(4.0, 60.0);
        let reach = a.within("reach", 1.0, 200.0, usual)?;
        out.fact("reach", short(reach, 1));
        let t = onto_edge(&p, &given, closed, reach, a.text("follow").unwrap_or("edge"));
        (Some(given), t)
    };
    let closed = rough.is_none() || closed;

    let (start, bends) = geo::smooth(&traced.line, closed, detail);
    let fine = geo::along(start, &bends, 1.0);
    let clear = traced.clear.iter().filter(|c| **c > 0.35).count() as f64;
    let clear = clear / traced.clear.len().max(1) as f64 * 100.0;
    out.fact("on_a_clear_edge_percent", short(clear, 0));
    let stations = rough.as_ref().map(|r| stepped(r, closed, 2.0));
    let off = stations.as_ref().map(|s| offs(s, &fine, closed));
    if let (Some(s), Some(o)) = (&stations, &off) {
        tell_off("given_line_off_by_pixels", s, o, &mut out);
    }
    let (lo, hi) = bounds(&fine);
    if !check {
        let simple = geo::simpler(&fine, closed, detail);
        let round = |q: &P| q.map(|v| short(v, 1));
        let shown: Vec<[Value; 2]> = simple.iter().take(240).map(round).collect();
        out.fact("path", geo::path_data(start, &bends, closed));
        out.fact("points", json!(shown.concat()));
        if simple.len() > 240 {
            out.fact("points_left_out", simple.len() - 240);
        }
        out.fact("box", json!([round(&lo), round(&sub(hi, lo))].concat()));
        out.fact("length", short(geo::length(&fine, closed), 0));
        if closed {
            out.fact("holds_pixels", short(geo::surface(&fine).abs(), 0));
        }
    }

    // The picture: near the line, the given one coloured by how far off it is.
    let all = rough.iter().flatten().chain(&fine).copied().collect::<Vec<P>>();
    let (lo, hi) = bounds(&all);
    let room = (far(lo, hi) * 0.08).max(12.0);
    let near = [lo[0] - room, lo[1] - room, hi[0] - lo[0] + room * 2.0, hi[1] - lo[1] + room * 2.0];
    let near = cut_to(near, size);
    let view = View::new(size, Some(near), None);
    let mut shown = view.of(&p);
    let put = |line: &[P]| line.iter().map(|q| view.put(*q)).collect::<Vec<_>>();
    if check {
        if let (Some(s), Some(o)) = (&stations, &off) {
            for (i, (q, r)) in geo::pieces(s, closed).enumerate() {
                let c = match o[i] {
                    d if d <= 1.5 => GREEN,
                    d if d <= 3.0 => YELLOW,
                    _ => RED,
                };
                canvas::line(&mut shown, &[view.put(q), view.put(r)], false, 2.6, c);
            }
            let worst = (0..o.len()).max_by(|a, b| o[*a].total_cmp(&o[*b])).unwrap_or(0);
            if o[worst] > 1.5 {
                let [x, y] = view.put(s[worst]);
                canvas::ring(&mut shown, [x, y], 9.0, 2.0, RED);
                canvas::label(&mut shown, [x + 14.0, y], &format!("{:.1} px off", o[worst]), RED);
            }
        }
    } else {
        if let Some(r) = &rough {
            canvas::line(&mut shown, &put(r), closed, 1.4, CYAN);
        }
        canvas::line(&mut shown, &put(&fine), closed, 2.2, YELLOW);
    }
    let what = match (check, &rough) {
        (true, _) => {
            "the given line: green within 1.5 pixels of the edge, yellow within 3, red further"
        }
        (_, Some(_)) => "yellow: the outline found; thin blue: the line as given",
        _ => "yellow: the outline found",
    };
    out.show(format!("{what}. {}", view.said(size)), with_rulers(&shown, &view, None));

    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        let mut full = p.clone();
        let line: Vec<[f32; 2]> = if check { rough.as_ref().unwrap_or(&fine) } else { &fine }
            .iter()
            .map(|q| slim(*q))
            .collect();
        let width = a.within("width", 0.5, 200.0, 3.0)? as f32;
        canvas::line(&mut full, &line, closed, width, colour(a, YELLOW)?);
        store(&path, &png(&full)?)?;
        out.fact("saved", place.named(&path));
    }
    if let Some(cut) = a.text("cut") {
        if !closed {
            return Err(a.wrong("cut", "An open line holds nothing.", "Trace a closed outline."));
        }
        let path = place.write(cut, &[".png"], a.flag("replace"))?;
        store(&path, &png(&cut_out(&p, &fine))?)?;
        out.fact("cut", place.named(&path));
    }
    Ok(out)
}

/// Stairs of pixels made round before they are laid onto the edge.
fn rounded(line: &[P]) -> Vec<P> {
    let line = stepped(line, true, 1.0);
    let n = line.len();
    (0..n)
        .map(|i| {
            let near = (0..5).map(|k| line[(i + n + k - 2) % n]);
            mul(near.fold([0.0; 2], add), 0.2)
        })
        .collect()
}

fn bounds(p: &[P]) -> (P, P) {
    p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| {
        ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])])
    })
}

/// An area cut to a picture, in whole pixels.
pub fn cut_to([x, y, w, h]: [f64; 4], size: [usize; 2]) -> [f64; 4] {
    let (x0, y0) = (x.floor().max(0.0), y.floor().max(0.0));
    let x1 = (x + w).ceil().min(size[0] as f64).max(x0 + 1.0);
    let y1 = (y + h).ceil().min(size[1] as f64).max(y0 + 1.0);
    [x0, y0, x1 - x0, y1 - y0]
}

/// Only what an outline holds; its edge is soft.
fn cut_out(p: &Pic, line: &[P]) -> Pic {
    let mut mask = Pic::new(p.w, p.h);
    let line: Vec<[f32; 2]> = line.iter().map(|q| slim(*q)).collect();
    canvas::fill(&mut mask, &line, [255; 4]);
    let one = |(c, m): (&[u8; 4], &[u8; 4])| {
        let a = (u32::from(c[3]) * u32::from(m[3]) + 127) / 255;
        if a == 0 { [0; 4] } else { [c[0], c[1], c[2], a as u8] }
    };
    Pic { w: p.w, h: p.h, px: p.px.iter().zip(&mask.px).map(one).collect() }
}
