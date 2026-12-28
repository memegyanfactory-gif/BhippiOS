//! `motion_look`: a video or a row of pictures on one sheet, and how it moves
//! as numbers: jumps, cuts, held frames, the seam of a loop, what stands
//! still, and one thing followed from frame to frame.

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, YELLOW, resized};
use crate::chart::{ABOVE, BESIDE, BLUE, CRITICAL, Plot, UNDER, WARNING};
use crate::clip::{Frames, Row, Want, small};
use crate::field::Field;
use crate::files::{png, store};
use crate::geo::{self, P, add, far, mul, sub};
use crate::look::apart;
use crate::measure::follow;
use crate::planes::{Planes, shared};
use crate::{Answer, Place, Problem, short};

pub const TOOL: Tool = Tool {
    name: "motion_look",
    family: "film",
    about: "Shows a video, a folder of frames or pictures in a row on one numbered sheet, and measures how it moves: jumps, cuts, held frames, drift of the whole picture, the seam of a loop, what stands still. Follows one thing from frame to frame. With a second row (a reference): both together, moment by moment.",
    params: &[
        must(
            "files",
            Kind::Texts,
            "A video, a folder, a pattern such as walk/walk-*.png, or the pictures in order",
        ),
        may(
            "with",
            Kind::Texts,
            "A second row, such as a reference video or a pose guide's frames",
        ),
        may("from", Kind::Number, "Start: seconds of a video, or the number of a picture"),
        may("to", Kind::Number, "End, counted the same way"),
        may(
            "frames",
            Kind::Whole,
            "How many to show (16; 8 for onion; 72 for lips; 3 worst places for flicker)",
        ),
        may(
            "view",
            Kind::Word(&["sheet", "motion", "onion", "flicker", "lips"]),
            "sheet (default): the frames; motion: where it moves, laid over the first frame; onion: frames over each other, first blue, last orange; flicker: a heat map of what changes though nothing moves there, its worst places enlarged; lips: whether the mouth in `area` goes with the voice of the film, syllable by syllable",
        ),
        may(
            "track",
            Kind::Numbers,
            "A thing to follow: [left, top, width, height] in the first frame's own pixels; for lips something on the face that keeps its look, such as the nose, and `area` goes along with it",
        ),
        may("area", Kind::Numbers, "Look only at this part: [left, top, width, height]"),
        may("sound", Kind::Text, "For lips: the voice alone, when the film has music under it"),
        may("save", Kind::Text, "Also write the picture shown: a .png"),
        may("replace", Kind::Flag, "`save` may write over a file that is there"),
    ],
    run: look,
};

/// The most frames that are measured; more are thinned out evenly.
const MOST: usize = 160;
const LONG: f64 = 480.0;

/// How a row moves.
pub struct Moves {
    /// How much each frame differs from the one before, in percent.
    pub change: Vec<f64>,
    /// Places in `change` where the picture is another one altogether.
    pub cuts: Vec<usize>,
    /// Places where it moves much more than just before and after.
    pub jumps: Vec<usize>,
    /// Places where nothing moves.
    pub held: Vec<usize>,
    /// The usual change when something moves.
    pub usual: f64,
    /// Last to first against the usual change.
    pub seam: f64,
}

/// How much of a picture changes, in percent. The grain that lies on all of
/// it, also where nothing moves, does not count.
fn changed(f: &Field) -> f64 {
    let grain = (f.part(0.5) * 2.5).min(8.0);
    f.v.iter().map(|v| f64::from((v - grain).max(0.0))).sum::<f64>()
        / f.v.len().max(1) as f64
        / 2.55
}

fn middle(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// How far two pictures of one size are apart when one is moved over the other
/// as well as it goes (what only one of them shows counts too), and at which
/// share of the places that show something they show the same.
fn unlike(a: &[Planes; 2], b: &[Planes; 2]) -> (f32, f32) {
    let off = |a: &Planes, b: &Planes, [dx, dy]: [i32; 2]| {
        let (w, h) = (a.w as i32, a.h as i32);
        let (x0, x1, y0, y1) = (dx.max(0), w.min(w + dx), dy.max(0), h.min(h + dy));
        let part = ((x1 - x0).max(0) * (y1 - y0).max(0)) as f32 / (w * h) as f32;
        if part < 0.35 {
            return (f32::MAX, 0.0);
        }
        let n = part * (w * h) as f32;
        let row = |c: &[f32], y: i32, from: i32| {
            ((y * w + from) as usize)..((y * w + from + x1 - x0) as usize).min(c.len())
        };
        // Light that changes on all of it is no other picture.
        let light: [f32; 3] = std::array::from_fn(|k| {
            let sum: f32 = (y0..y1)
                .map(|y| {
                    let (p, q) = (&a.c[k], &b.c[k]);
                    p[row(p, y - dy, x0 - dx)].iter().sum::<f32>()
                        - q[row(q, y, x0)].iter().sum::<f32>()
                })
                .sum();
            sum / n * 0.7
        });
        let mut sum = 0.0;
        const SIDE: usize = 8;
        let across = (x1 - x0) as usize / SIDE;
        let (mut some, mut alike) = (0, 0);
        let mut place = vec![[0f32; 3]; across];
        for y in y0..y1 {
            let (i, j) = (((y - dy) * w + x0 - dx) as usize, (y * w + x0) as usize);
            for x in 0..(x1 - x0) as usize {
                let one: f32 =
                    (0..3).map(|k| (a.c[k][i + x] - b.c[k][j + x] - light[k]).abs()).sum();
                sum += one.min(180.0);
                if let Some(p) = place.get_mut(x / SIDE) {
                    let v: f32 = (0..3).map(|k| b.c[k][j + x]).sum();
                    *p = [p[0] + one, p[1] + v, p[2] + v * v];
                }
            }
            if (y - y0) as usize % SIDE == SIDE - 1 {
                for p in place.iter_mut() {
                    // How far it is off, against how much there is to see.
                    let m = p.map(|v| v / (SIDE * SIDE) as f32);
                    let own = (m[2] - m[1] * m[1]).max(0.0).sqrt();
                    if own > 11.0 {
                        some += 1;
                        alike += i32::from(m[0] < (own * 0.65).max(10.0));
                    }
                    *p = [0.0; 3];
                }
            }
        }
        (sum / n + 30.0 * (1.0 - part), if some > 4 { alike as f32 / some as f32 } else { 0.0 })
    };
    let (w, h) = (a[1].w as i32, a[1].h as i32);
    let mut best = (f32::MAX, [0; 2]);
    for dy in -h * 3 / 5..=h * 3 / 5 {
        for dx in -w * 3 / 5..=w * 3 / 5 {
            let v = off(&a[1], &b[1], [dx, dy]).0;
            if v < best.0 {
                best = (v, [dx, dy]);
            }
        }
    }
    let from = best.1.map(|v| v * 4);
    (0..81)
        .map(|i| off(&a[0], &b[0], [from[0] + i % 9 - 4, from[1] + i / 9 - 4]))
        .fold((f32::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a })
}

/// Where another picture altogether begins. A jolt of the camera changes as
/// much, but the picture before explains the one after when it is moved, or
/// one a little later does; so it is with a flash. A hand that sweeps through
/// leaves half of the picture as it was.
fn cuts(tiny: &[Pic], change: &[f64], usual: f64) -> Vec<usize> {
    const MOST: usize = 60;
    let mut much: Vec<usize> = (0..change.len())
        .filter(|i| change[*i] > usual.clamp(8.0, 20.0) && change.len() > 2)
        .collect();
    much.sort_by(|a, b| change[*b].total_cmp(&change[*a]));
    much.truncate(MOST);
    much.sort_unstable();
    let other = |n: usize| {
        let i = much[n];
        if (tiny[i].w, tiny[i].h) != (tiny[i + 1].w, tiny[i + 1].h) {
            return true;
        }
        let sizes = |i: usize| {
            let p = Planes::of(&tiny[i]);
            [p.smaller(4), p]
        };
        [(0, 1), (3, 4), (3, 1), (0, 4), (1, 2), (6, 1), (0, 7)].into_iter().all(|(a, b)| {
            let (a, b) = (i.saturating_sub(a), (i + b).min(tiny.len() - 1));
            if (tiny[a].w, tiny[a].h) != (tiny[b].w, tiny[b].h) {
                return true;
            }
            let [[small, a], [less, b]] = [sizes(a), sizes(b)];
            let (far, alike) = unlike(&[a, small], &[b, less]);
            far > 52.0 && alike < 0.12
        })
    };
    let other = shared(much.len(), other);
    much.into_iter().zip(other).filter_map(|(i, o)| o.then_some(i)).collect()
}

impl Moves {
    pub fn of(frames: &[Pic], video: bool) -> Self {
        let tiny: Vec<Pic> = frames.iter().map(|p| small(p, 160.0)).collect();
        let step =
            |a: &Pic, b: &Pic| if (a.w, a.h) == (b.w, b.h) { changed(&apart(a, b)) } else { 100.0 };
        let change: Vec<f64> = tiny.windows(2).map(|w| step(&w[0], &w[1])).collect();
        // A video never repeats a picture to the last bit.
        let mut sorted = change.clone();
        sorted.sort_by(f64::total_cmp);
        let much = sorted.get(sorted.len() * 4 / 5).copied().unwrap_or(0.0);
        let still = if video { (much * 0.08).clamp(0.002, 0.3) } else { 0.001 };
        let held: Vec<usize> = (0..change.len()).filter(|i| change[*i] <= still).collect();
        let mut moving: Vec<f64> = change.iter().copied().filter(|c| *c > still).collect();
        let usual = middle(&mut moving);
        let cuts = cuts(&tiny, &change, usual);
        // It stands out from the movement just before and just after: a fast
        // action takes more than one frame to begin and to end.
        let moves = |k: &usize| change[*k] > still && !cuts.contains(k);
        let much = (0..change.len()).filter(moves).map(|k| change[k]).collect::<Vec<_>>();
        let much = {
            let mut m = much;
            m.sort_by(f64::total_cmp);
            m.get(m.len() * 19 / 20).copied().unwrap_or(0.0)
        };
        let jumps = (0..change.len())
            .filter(|i| moves(i) && change[*i] > (usual * 1.5).max(much * 0.3))
            .filter(|i| {
                let before = (0..*i).rev().find(moves);
                let after = (i + 1..change.len()).find(moves);
                let most =
                    [before, after].into_iter().flatten().map(|k| change[k]).fold(0.0, f64::max);
                most > 0.0 && change[*i] > most * 1.8
            })
            .collect();
        let seam = match (tiny.first(), tiny.last()) {
            (Some(a), Some(b)) if tiny.len() > 2 && usual > 0.0 => step(b, a) / usual,
            _ => 0.0,
        };
        Self { change, cuts, jumps, held, usual, seam }
    }
}

/// What the camera does over the whole row, in the frames' own pixels.
fn filmed(frames: &[Pic], m: &Moves, own: [usize; 2]) -> Value {
    let tiny: Vec<Field> = frames.iter().map(|p| crate::measure::grey(&small(p, 200.0))).collect();
    let long = own[0].max(own[1]) as f64;
    let (mut steps, mut asked) = (Vec::new(), 0);
    let mut last = Camera::default();
    for (i, w) in tiny.windows(2).enumerate() {
        if m.cuts.contains(&i) || m.held.contains(&i) || (w[0].w, w[0].h) != (w[1].w, w[1].h) {
            continue;
        }
        asked += 1;
        if let Some(c) = camera(&w[0], &w[1], last) {
            last = c;
            steps.push(c);
        }
    }
    if asked == 0 {
        return json!("stands still");
    }
    if steps.len() * 3 < asked * 2 {
        return json!("cannot be told: the ground is too plain, or changes too much");
    }
    let way = steps.iter().fold([0.0; 2], |s, c| add(s, c.by));
    let grown = steps.iter().fold(1.0, |s, c| s * (1.0 + c.grown));
    let shake: Vec<f64> = steps.windows(2).map(|w| far(w[0].by, w[1].by)).collect();
    let shake = shake.iter().sum::<f64>() / shake.len().max(1) as f64 * long;
    let most = steps.iter().map(|c| far(c.by, [0.0; 2])).fold(0.0, f64::max) * long;
    if most < 0.0012 * long && (grown - 1.0).abs() < 0.004 {
        return json!("stands still");
    }
    json!({
        "ground_moves_px": [short(way[0] * long, 1), short(way[1] * long, 1)],
        "grows_percent": short((grown - 1.0) * 100.0, 1),
        "most_in_a_frame_px": short(most, 1),
        "unsteady_px": short(shake, 2),
    })
}

/// `3, 7-12`, or `every 5th from 2 to 117`.
pub(crate) fn listed(v: &[usize]) -> String {
    if v.len() > 4 && v[1] - v[0] > 1 && v.windows(2).all(|w| w[1] - w[0] == v[1] - v[0]) {
        let nth = match v[1] - v[0] {
            2 => "2nd".into(),
            3 => "3rd".into(),
            n => format!("{n}th"),
        };
        return format!("every {nth} from {} to {}", v[0], v[v.len() - 1]);
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        out.push(if i == j { v[i].to_string() } else { format!("{}-{}", v[i], v[j]) });
        i = j + 1;
    }
    out.join(", ")
}

fn load(a: &Args, place: &Place, name: &str) -> Result<Row, Problem> {
    let names = a.texts(name);
    let [from, to] = if name == "files" { [a.number("from"), a.number("to")] } else { [None; 2] };
    let moments = a.whole("frames", 1, 48, 16)?;
    Row::read(place, &names, Want { from, to, most: MOST, moments, long: LONG })
}

/// Where each pixel moves, 0 to 1, on frames of one size; cuts are left out.
fn heat(frames: &[Pic], m: &Moves) -> Field {
    let tiny: Vec<Pic> = frames.iter().map(|p| small(p, 240.0)).collect();
    let mut sum = Field::new(tiny[0].w, tiny[0].h);
    for (i, w) in tiny.windows(2).enumerate() {
        if m.cuts.contains(&i)
            || (w[0].w, w[0].h) != (sum.w, sum.h)
            || (w[1].w, w[1].h) != (sum.w, sum.h)
        {
            continue;
        }
        for (s, v) in sum.v.iter_mut().zip(apart(&w[0], &w[1]).v) {
            *s += (v - 6.0).max(0.0);
        }
    }
    let sum = sum.blurred(1.2);
    let top = sum.part(0.995).max(sum.v.iter().copied().fold(0.0, f32::max) * 0.3).max(1.0);
    Field { v: sum.v.iter().map(|v| (v / top).min(1.0)).collect(), ..sum }
}

/// How the ground moved from one frame to the next, as the camera makes it
/// move: a shift in shares of the longest side, and how much it grew.
#[derive(Debug, Clone, Copy, Default)]
struct Camera {
    by: P,
    grown: f64,
}

/// Follows marks near the rim, where the ground mostly is, and takes the one
/// movement on which at least half of them agree. None when there are too few
/// marks, as on a plain ground.
fn camera(a: &Field, b: &Field, before: Camera) -> Option<Camera> {
    const HALF: i32 = 9;
    const REACH: i32 = 12;
    let (w, h) = (a.w as i32, a.h as i32);
    let long = f64::from(w.max(h));
    let at = |f: &Field, x: i32, y: i32| f.v[(y * w + x) as usize];
    let guess = before.by.map(|v| (v * long).round() as i32);
    let edge = HALF + 1;
    if w.min(h) < 2 * edge + 1 {
        return None;
    }
    let (cols, rows) = if w >= h { (7, 5) } else { (5, 7) };
    let mut found: Vec<(P, P)> = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            if (1..rows - 1).contains(&r) && (1..cols - 1).contains(&c) {
                continue;
            }
            // The place in this part that can be told apart best both ways.
            let (bw, bh) = (w / cols, h / rows);
            let mut best = (0.0f32, [0i32; 2]);
            for k in 0..9 {
                let x = (c * bw + (k % 3 * 2 + 1) * bw / 6).clamp(edge, w - edge - 1);
                let y = (r * bh + (k / 3 * 2 + 1) * bh / 6).clamp(edge, h - edge - 1);
                let (mut xx, mut yy, mut xy) = (0.0f32, 0.0, 0.0);
                for v in y - HALF..=y + HALF {
                    for u in x - HALF..=x + HALF {
                        let dx = at(a, u + 1, v) - at(a, u - 1, v);
                        let dy = at(a, u, v + 1) - at(a, u, v - 1);
                        (xx, yy, xy) = (xx + dx * dx, yy + dy * dy, xy + dx * dy);
                    }
                }
                let least = (xx + yy) / 2.0 - ((xx - yy).powi(2) / 4.0 + xy * xy).sqrt();
                if least > best.0 {
                    best = (least, [x, y]);
                }
            }
            let n = ((2 * HALF + 1) * (2 * HALF + 1)) as f32;
            if best.0 / n < 14.0 {
                continue;
            }
            let [x, y] = best.1;
            let off = |dx: i32, dy: i32| -> f32 {
                let (cx, cy) = (x + dx, y + dy);
                if cx < HALF || cy < HALF || cx >= w - HALF || cy >= h - HALF {
                    return f32::MAX;
                }
                let mut sum = 0.0;
                for v in -HALF..=HALF {
                    for u in -HALF..=HALF {
                        sum += (at(a, x + u, y + v) - at(b, cx + u, cy + v)).abs();
                    }
                }
                sum / n
            };
            let mut low = (f32::MAX, [0i32; 2]);
            for dy in guess[1] - REACH..=guess[1] + REACH {
                for dx in guess[0] - REACH..=guess[0] + REACH {
                    let v = off(dx, dy);
                    if v < low.0 {
                        low = (v, [dx, dy]);
                    }
                }
            }
            let own = (best.0 / n).sqrt();
            if low.0 > own.max(6.0) {
                continue;
            }
            // Between the pixels: what is left, by how steep the picture is.
            let mut by = low.1.map(f64::from);
            for _ in 0..4 {
                let (mut m, mut r) = ([0f64; 3], [0f64; 2]);
                for v in y - HALF..=y + HALF {
                    for u in x - HALF..=x + HALF {
                        let dx = f64::from(at(a, u + 1, v) - at(a, u - 1, v)) / 2.0;
                        let dy = f64::from(at(a, u, v + 1) - at(a, u, v - 1)) / 2.0;
                        let there = b.at(f64::from(u) + 0.5 + by[0], f64::from(v) + 0.5 + by[1]);
                        let left = f64::from(at(a, u, v) - there);
                        m = [m[0] + dx * dx, m[1] + dx * dy, m[2] + dy * dy];
                        r = [r[0] + dx * left, r[1] + dy * left];
                    }
                }
                let all = m[0] * m[2] - m[1] * m[1];
                if all < 1e-6 {
                    break;
                }
                let step = [(m[2] * r[0] - m[1] * r[1]) / all, (m[0] * r[1] - m[1] * r[0]) / all];
                by = add(by, step.map(|s| s.clamp(-0.7, 0.7)));
            }
            if far(by, low.1.map(f64::from)) > 1.5 {
                continue;
            }
            found.push(([f64::from(x - w / 2), f64::from(y - h / 2)], by));
        }
    }
    if found.len() < 4 {
        return None;
    }
    let fit = |c: &Camera, (at, by): &(P, P)| far(add(c.by, mul(*at, c.grown)), *by) < 0.7;
    let mut best = (0, Camera::default());
    for (i, one) in found.iter().enumerate() {
        for two in &found[i + 1..] {
            let d = sub(two.0, one.0);
            let grown = geo::dot(sub(two.1, one.1), d) / geo::dot(d, d).max(1.0);
            for grown in [grown, 0.0] {
                let c = Camera { by: sub(one.1, mul(one.0, grown)), grown };
                let n = found.iter().filter(|f| fit(&c, f)).count();
                // Growing must win places to be believed.
                let n = n * 4 + usize::from(grown == 0.0) * 3;
                if n > best.0 {
                    best = (n, c);
                }
            }
        }
    }
    let held: Vec<&(P, P)> = found.iter().filter(|f| fit(&best.1, f)).collect();
    if held.len() < 4 || held.len() * 2 < found.len() {
        return None;
    }
    let n = held.len() as f64;
    let mean = |k: usize| {
        mul(held.iter().fold([0.0; 2], |s, f| add(s, if k == 0 { f.0 } else { f.1 })), 1.0 / n)
    };
    let (ma, mb) = (mean(0), mean(1));
    let grown = if best.1.grown == 0.0 {
        0.0
    } else {
        let (up, down) = held.iter().fold((0.0, 0.0), |s, f| {
            let d = sub(f.0, ma);
            (s.0 + geo::dot(sub(f.1, mb), d), s.1 + geo::dot(d, d))
        });
        up / down.max(1.0)
    };
    Some(Camera { by: mul(sub(mb, mul(ma, grown)), 1.0 / long), grown })
}

/// Boxes round what moves, largest first, as shares of the picture.
fn moving(h: &Field) -> Vec<[f64; 4]> {
    let mut on: Vec<bool> = h.v.iter().map(|v| *v > 0.08).collect();
    let mut out = Vec::new();
    for start in 0..on.len() {
        if !on[start] {
            continue;
        }
        let (mut todo, mut n) = (vec![start], 0);
        let (mut lo, mut hi) = ([usize::MAX; 2], [0; 2]);
        while let Some(i) = todo.pop() {
            if !std::mem::take(&mut on[i]) {
                continue;
            }
            n += 1;
            let (x, y) = (i % h.w, i / h.w);
            (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]);
            // Two steps far, so that small gaps do not part one thing.
            for dy in -2isize..=2 {
                for dx in -2isize..=2 {
                    let (x, y) = (x as isize + dx, y as isize + dy);
                    if x >= 0 && y >= 0 && x < h.w as isize && y < h.h as isize {
                        todo.push(y as usize * h.w + x as usize);
                    }
                }
            }
        }
        if n * 2000 > h.v.len() {
            let share = |v: usize, all: usize| v as f64 / all as f64;
            out.push((
                n,
                [
                    share(lo[0], h.w),
                    share(lo[1], h.h),
                    share(hi[0] + 1 - lo[0], h.w),
                    share(hi[1] + 1 - lo[1], h.h),
                ],
            ));
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.0));
    out.into_iter().take(5).map(|o| o.1).collect()
}

/// The change from frame to frame as bars.
fn bars(row: &Row, m: &Moves, wide: i32) -> Pic {
    let tall = 74;
    let mut p = canvas::blank(wide as usize, (tall + ABOVE + UNDER) as usize, canvas::GROUND);
    let top = m
        .change
        .iter()
        .enumerate()
        .filter(|(i, _)| !m.cuts.contains(i))
        .map(|c| *c.1)
        .fold(0.0, f64::max);
    let n = m.change.len();
    let first = row.number(1) as f64;
    let e = row.every as f64;
    let plot = Plot {
        at: [BESIDE, ABOVE, wide - BESIDE - 14, tall],
        x: [first - e / 2.0, first + (n as f64 - 0.5) * e],
        y: [0.0, (top * 1.15).max(0.1)],
        kind: Default::default(),
    };
    let title = "How much of the picture changes at each frame, in percent";
    plot.frame(&mut p, title, true);
    for (i, c) in m.change.iter().enumerate() {
        let color = if m.cuts.contains(&i) {
            CRITICAL
        } else if m.jumps.contains(&i) {
            WARNING
        } else {
            BLUE
        };
        let x = first + i as f64 * e;
        plot.bar(&mut p, x - e / 2.0, x + e / 2.0, *c, color);
    }
    // Named where there is room; all are in the numbers.
    let mut named: Vec<f32> = Vec::new();
    for (what, list) in
        [("cut", &m.cuts), (if row.every == 1 { "jump" } else { "change" }, &m.jumps)]
    {
        for i in list {
            let at = plot.put(first + *i as f64 * e, m.change[*i]);
            if named.iter().all(|x| (x - at[0]).abs() > 88.0) && at[0] < wide as f32 - 90.0 {
                named.push(at[0]);
                let y = at[1].max(ABOVE as f32 + 9.0);
                canvas::label(
                    &mut p,
                    [at[0] + 6.0, y],
                    &format!("{what} {}", row.number(i + 1)),
                    canvas::TEXT,
                );
            }
        }
    }
    p
}

fn onion(frames: &[&Pic]) -> Pic {
    let first = frames[0];
    // What most frames show at a place is the ground.
    let mut ground = first.clone();
    let mut v = Vec::with_capacity(frames.len());
    for i in 0..ground.px.len() {
        for k in 0..4 {
            v.clear();
            v.extend(frames.iter().filter(|f| f.px.len() == ground.px.len()).map(|f| f.px[i][k]));
            v.sort_unstable();
            ground.px[i][k] = v[v.len() / 2];
        }
    }
    let mut out = ground.clone();
    canvas::on_checks(&mut out);
    let last = (frames.len() - 1).max(1) as f32;
    for (n, f) in frames.iter().enumerate().filter(|(_, f)| f.px.len() == ground.px.len()) {
        let t = n as f32 / last;
        let tint = [0, 1, 2]
            .map(|k| f32::from(BLUE[k]) * (1.0 - t) + f32::from(crate::chart::ORANGE[k]) * t);
        let far = apart(f, &ground);
        for ((o, c), d) in out.px.iter_mut().zip(&f.px).zip(&far.v) {
            let a = ((d - 14.0) / 40.0).clamp(0.0, 1.0) * 0.62;
            if a > 0.0 {
                for k in 0..3 {
                    let own = f32::from(c[k]) * 0.45 + tint[k] * 0.55;
                    o[k] = (f32::from(o[k]) * (1.0 - a) + own * a) as u8;
                }
                o[3] = 255;
            }
        }
    }
    out
}

/// Follows a thing: its middle in each frame, in the frames' own pixels, and
/// how surely it was found.
fn followed(frames: &[Pic], at: [f64; 4], cuts: &[usize]) -> Vec<(P, f64)> {
    let mut one = Follower::new(&frames[0], at);
    let mut out = vec![(one.middle(), 1.0)];
    for (i, f) in frames.iter().enumerate().skip(1) {
        let sure = one.step(f, cuts.contains(&(i - 1)));
        out.push((one.middle(), sure));
    }
    out
}

/// One thing that is followed from frame to frame.
pub(crate) struct Follower {
    size: P,
    /// How it looked at first and just before, and what rounding these to
    /// whole pixels left out.
    first: (Pic, P),
    last: (Pic, P),
    now: P,
    speed: P,
}

impl Follower {
    /// `at`: left, top, width and height in the first frame.
    pub(crate) fn new(frame: &Pic, at: [f64; 4]) -> Self {
        let [x, y, w, h] = at;
        let first = Self::seen(frame, [x, y], [w, h]);
        Self { size: [w, h], last: first.clone(), first, now: [x, y], speed: [0.0; 2] }
    }

    fn seen(f: &Pic, at: P, size: P) -> (Pic, P) {
        let whole = at.map(f64::round);
        let size = size.map(|v| v.round().max(4.0) as usize);
        (f.cut(whole[0] as i32, whole[1] as i32, size[0], size[1]), sub(at, whole))
    }

    pub(crate) fn middle(&self) -> P {
        add(self.now, mul(self.size, 0.5))
    }

    /// Looks for it in the next frame and says how sure it is, 0 to 1; under
    /// 0.4 it is lost and stays where it was. `cut`: another shot begins.
    pub(crate) fn step(&mut self, f: &Pic, cut: bool) -> f64 {
        let [w, h] = self.size;
        let reach = (w.max(h) * 0.6).max(far(self.speed, [0.0; 2]) * 1.5).clamp(8.0, 90.0);
        let near = if cut { self.now } else { add(self.now, self.speed) };
        // As it looked just before; then as it looked at first, so that small
        // errors do not add up.
        let (last, left) = &self.last;
        let (a, good) = follow(f, last, sub(near, *left), reach);
        let a = add(a, *left);
        let (first, rest) = &self.first;
        let (b, also) = follow(f, first, sub(a, *rest), 3.0);
        let (place, sure) =
            if also > 0.8 || also > good { (add(b, *rest), also) } else { (a, good) };
        if sure < 0.4 {
            return sure.max(0.0);
        }
        self.speed = sub(place, self.now);
        self.now = place;
        self.last = Self::seen(f, place, self.size);
        sure
    }
}

fn look(a: &Args, place: &Place) -> Result<Answer, Problem> {
    match a.text("view") {
        Some("flicker") => return crate::flicker::look(a, place),
        Some("lips") => return crate::lips::look(a, place),
        _ => {}
    }
    let mut row = load(a, place, "files")?;
    let mut out = Answer::default();
    let own = row.size;
    out.fact("size", json!(own));
    if let Some(fps) = row.fps {
        out.fact("fps", short(fps, 3));
    }
    out.fact("frames", row.all);
    if row.moments {
        let far = row.every as f64 / row.fps.unwrap_or(24.0);
        out.fact("looked_at", format!("{} moments, {far:.1} s apart: too far to measure movement. Ask for a part of up to 40 s with from and to for that.", row.frames.len()));
    } else if row.every > 1 {
        out.fact("looked_at", format!("one frame in {}", row.every));
    }
    let k = row.frames[0].1.w as f64 / own[0].max(1) as f64;
    let area = a.area("area", own)?;
    if let Some([x, y, w, h]) = area.map(|r| r.map(|v| v * k)) {
        for (_, p) in &mut row.frames {
            *p = p.cut(
                x.round() as i32,
                y.round() as i32,
                (w.round() as usize).max(1),
                (h.round() as usize).max(1),
            );
        }
    }
    let from = area.map_or([0.0; 2], |r| [r[0], r[1]]);
    let frames: Vec<Pic> = row.frames.iter().map(|f| f.1.clone()).collect();
    let n = frames.len();
    let m = Moves::of(&frames, row.fps.is_some());
    let number = |i: usize| row.number(i);

    if n > 1 && !row.moments {
        out.fact("usual_change_percent", short(m.usual, 2));
        let at = |v: &[usize]| -> Vec<usize> { v.iter().map(|i| number(i + 1)).collect() };
        if !m.cuts.is_empty() {
            out.fact("cuts_at_frames", json!(at(&m.cuts)));
        }
        // Frames that were left out may have moved there in steps.
        let name = if row.every == 1 { "jumps_at_frames" } else { "large_changes_near_frames" };
        out.fact(name, json!(at(&m.jumps)));
        if row.every == 1 {
            let held = at(&m.held);
            if held.len() == n - 1 {
                out.say("note", "Nothing moves.");
            } else if !held.is_empty() {
                out.fact("same_as_the_frame_before", listed(&held));
                out.fact("new_pictures", n - held.len());
            }
        }
        out.fact("camera", filmed(&frames, &m, own));
        if n > 2 && m.cuts.is_empty() {
            out.fact(
                "loop_seam",
                format!(
                    "last to first changes {} times as much as usual{}",
                    crate::chart::said(m.seam),
                    match m.seam {
                        s if s < 1.6 => ": it can loop",
                        s if s < 2.2 => ": the loop shows a small jump",
                        _ => ": it does not loop",
                    }
                ),
            );
        }
    }

    let view = a.text("view").unwrap_or("sheet");
    let usual = if view == "onion" { 8 } else { 16 };
    let many = a.whole("frames", 1, 48, usual)?.min(n);
    // Evenly from the first to the last.
    let picked: Vec<usize> = (0..many)
        .map(|i| if many == 1 { 0 } else { (i * (n - 1) + (many - 1) / 2) / (many - 1) })
        .collect();
    let other = if a.has("with") { Some(load(a, place, "with")?) } else { None };

    let tracked = match a.numbers("track")[..] {
        [] => None,
        [x, y, w, h] if w >= 4.0 && h >= 4.0 => {
            let at = [x - from[0], y - from[1], w, h].map(|v| v * k);
            if at[0] < 0.0
                || at[1] < 0.0
                || at[0] + at[2] > frames[0].w as f64 + 1.0
                || at[1] + at[3] > frames[0].h as f64 + 1.0
            {
                return Err(a.wrong(
                    "track",
                    "It is not inside the first frame.",
                    "Look at the first frame and give its place there.",
                ));
            }
            Some(followed(&frames, at, &m.cuts))
        }
        _ => {
            return Err(a.wrong(
                "track",
                "It needs four numbers.",
                "Write [left, top, width, height].",
            ));
        }
    };
    if let Some(t) = &tracked {
        let real = |p: P| add(mul(p, 1.0 / k), from);
        out.say("note", "The place followed is its middle.");
        let one = |i: &usize| {
            let p = real(t[*i].0);
            json!([number(*i), short(p[0], 1), short(p[1], 1)])
        };
        out.fact("followed_frame_x_y", picked.iter().map(one).collect::<Vec<Value>>());
        let lost: Vec<usize> = (0..n).filter(|i| t[*i].1 < 0.4).map(number).collect();
        if !lost.is_empty() {
            out.fact("lost_in_frames", listed(&lost));
        }
        let steps: Vec<f64> = t.windows(2).map(|w| far(w[0].0, w[1].0) / k).collect();
        let most = (0..steps.len()).max_by(|a, b| steps[*a].total_cmp(&steps[*b]));
        out.fact("way_px", short(steps.iter().sum::<f64>(), 1));
        if let Some(i) = most {
            out.fact("largest_step", json!({ "px": short(steps[i], 1), "to_frame": number(i + 1), "usual_px": short(middle(&mut steps.clone()), 1) }));
        }
    }
    let path = |p: &mut Pic, k: f64| {
        let Some(t) = &tracked else { return };
        let line: Vec<[f32; 2]> = t.iter().map(|q| geo::slim(mul(q.0, k))).collect();
        canvas::line(p, &line, false, 2.0, YELLOW);
        for i in &picked {
            canvas::dot(p, line[*i], 3.2, YELLOW);
        }
        if let (Some(a), Some(b)) = (line.first(), line.last()) {
            canvas::label(p, [a[0] + 8.0, a[1] - 10.0], &number(0).to_string(), canvas::TEXT);
            canvas::label(p, [b[0] + 8.0, b[1] - 10.0], &number(n - 1).to_string(), canvas::TEXT);
        }
    };

    let (pic, said) = match view {
        "motion" | "onion" => {
            let mut p = if view == "onion" {
                onion(&picked.iter().map(|i| &frames[*i]).collect::<Vec<_>>())
            } else {
                frames[0].clone()
            };
            canvas::on_checks(&mut p);
            let up = (900.0 / p.w.max(p.h) as f64).max(1.0);
            let (w, h) = ((p.w as f64 * up) as usize, (p.h as f64 * up) as usize);
            let mut p = resized(&p, [0.0, 0.0, p.w as f64, p.h as f64], w, h);
            let mut said = format!(
                "Frames {}: the first blue, the last orange",
                listed(&picked.iter().map(|i| number(*i)).collect::<Vec<_>>())
            );
            if n > 1 && !row.moments {
                let hot = heat(&frames, &m);
                let still =
                    hot.v.iter().filter(|v| **v <= 0.08).count() as f64 / hot.v.len() as f64;
                out.fact("stands_still_percent", short(still * 100.0, 0));
                let boxes = moving(&hot);
                let real = |b: &[f64; 4]| {
                    let s = [frames[0].w as f64 / k, frames[0].h as f64 / k];
                    json!([
                        short(b[0] * s[0] + from[0], 0),
                        short(b[1] * s[1] + from[1], 0),
                        short(b[2] * s[0], 0),
                        short(b[3] * s[1], 0)
                    ])
                };
                out.fact("moving_boxes", boxes.iter().map(real).collect::<Vec<_>>());
                if view == "motion" {
                    said = "The first frame in grey; orange: where it moves, brighter where more"
                        .into();
                    for (i, c) in p.px.iter_mut().enumerate() {
                        let at = [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5];
                        let v = hot
                            .at(at[0] / w as f64 * hot.w as f64, at[1] / h as f64 * hot.h as f64);
                        let g = crate::field::bright(*c) * 0.55 + 14.0;
                        let v = (v * 1.15).min(1.0);
                        *c = [0, 1, 2, 3].map(|k| {
                            if k == 3 {
                                255
                            } else {
                                (g * (1.0 - v) + f32::from([255u8, 150, 46][k]) * v) as u8
                            }
                        });
                    }
                }
            }
            path(&mut p, up);
            (p, said)
        }
        _ => {
            let every = other.as_ref().map(|o| o.frames.len());
            let (tw, th) =
                (frames[0].w as f64, frames[0].h as f64 * if every.is_some() { 2.0 } else { 1.0 });
            let fit = |c: usize| {
                let rows = many.div_ceil(c) as f64;
                ((1400.0 / c as f64 - 12.0) / tw).min((1050.0 / rows - 36.0) / th)
            };
            let columns =
                (1..=many).max_by(|a, b| fit(*a).total_cmp(&fit(*b)).then(b.cmp(a))).unwrap_or(1);
            let z = fit(columns).clamp(0.05, 1.5);
            let fitted = |p: &Pic, w: f64, h: f64| {
                let z = (w / p.w as f64).min(h / p.h as f64);
                let size = [p.w, p.h].map(|v| ((v as f64 * z).round() as usize).max(1));
                let mut q = resized(p, [0.0, 0.0, p.w as f64, p.h as f64], size[0], size[1]);
                canvas::on_checks(&mut q);
                q
            };
            let tiles: Vec<(String, Pic)> = picked
                .iter()
                .enumerate()
                .map(|(j, &i)| {
                    let mut p = fitted(&frames[i], frames[0].w as f64 * z, frames[0].h as f64 * z);
                    if let Some(t) = &tracked {
                        canvas::ring(&mut p, geo::slim(mul(t[i].0, z)), 6.0, 2.0, YELLOW);
                    }
                    let mark = match i.checked_sub(1) {
                        _ if row.moments => "",
                        Some(c) if m.cuts.contains(&c) => "  cut",
                        Some(c) if m.jumps.contains(&c) && row.every == 1 => "  jump",
                        _ => "",
                    };
                    let time = if row.fps.is_some() {
                        format!("  {}", row.frames[i].0)
                    } else {
                        String::new()
                    };
                    if let Some(o) = &other {
                        let last = o.frames.len() - 1;
                        let q =
                            if many == 1 { 0 } else { (j * last + (many - 1) / 2) / (many - 1) };
                        let q = &o.frames[q].1;
                        let q = fitted(q, frames[0].w as f64 * z, frames[0].h as f64 * z);
                        p = canvas::stacked(&[&p, &q]);
                    }
                    (format!("{}{time}{mark}", number(i)), p)
                })
                .collect();
            let said = if other.is_some() {
                "Above: the row; below it: the second row at the same share of its way"
            } else {
                "The frames in order"
            };
            (canvas::sheet(&tiles, columns), said.to_string())
        }
    };
    let pic = if n > 2 && !row.moments {
        canvas::stacked(&[&pic, &bars(&row, &m, pic.w.clamp(420, 1400) as i32)])
    } else {
        pic
    };
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&pic)?)?;
        out.fact("saved", place.named(&path));
    }
    out.show(format!("{said}."), pic);
    Ok(out)
}
/// The number of the first frame of each shot.
pub fn shots(frames: &Frames) -> Result<Vec<usize>, Problem> {
    let tiny = shared(frames.count, |i| frames.get(i).map(|p| small(&p, 160.0)))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let cuts = Moves::of(&tiny, frames.fps.is_some()).cuts;
    Ok(std::iter::once(frames.first)
        .chain(cuts.into_iter().map(|c| frames.first + c + 1))
        .collect())
}
