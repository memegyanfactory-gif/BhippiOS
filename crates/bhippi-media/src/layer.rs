//! A thing and its ground as two layers, each with a movement of its own.
//! From a frame in which every pixel's layer is known the next frame is told
//! apart: first how each layer moves, then for each pixel which of the two
//! shows it better. Nothing is learned beforehand, so it takes drawn pictures
//! as well as filmed ones.

use crate::planes::{Planes, along, corners, shared, spread};

/// Pixels between two places at which a movement is measured.
const STEP: usize = 12;
/// A larger difference of colour says no more than this one.
const MOST: f32 = 3.0 * 70.0 * 70.0;
/// What grain alone makes two like pixels differ.
const GRAIN: f32 = 60.0;

/// A frame at four sizes, each half the one before.
#[derive(Debug, Clone)]
pub struct Sizes(pub [Planes; 4]);

impl Sizes {
    pub fn of(p: Planes) -> Self {
        let half = p.smaller(2);
        let quarter = half.smaller(2);
        let least = quarter.smaller(2);
        Self([p, half, quarter, least])
    }
}

/// How much there is to see in a place: how far its pixels are from their mean.
/// Drawn lines and grain are more than a soft shade.
fn marks(is: &Planes, places: &[(i32, i32, f32)]) -> f32 {
    let px = |p: &(i32, i32, f32)| is.px(p.1 as usize * is.w + p.0 as usize);
    let n = places.len().max(1) as f32;
    let mean = places.iter().fold([0f32; 3], |m, p| std::array::from_fn(|c| m[c] + px(p)[c] / n));
    places.iter().map(|p| (0..3).map(|c| (px(p)[c] - mean[c]).abs()).sum::<f32>()).sum::<f32>() / n
}

/// How a layer moves from one frame to the next.
#[derive(Debug, Clone)]
pub struct Drift {
    w: usize,
    h: usize,
    v: Vec<[f32; 2]>,
    /// What most of it does.
    whole: [f32; 2],
}

impl Drift {
    pub fn still(p: &Planes) -> Self {
        let (w, h) = (p.w.div_ceil(STEP).max(1), p.h.div_ceil(STEP).max(1));
        Self { w, h, v: vec![[0.0; 2]; w * h], whole: [0.0; 2] }
    }

    /// Where a place of the old frame goes.
    pub fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let to = |v: f32| (v + 0.5) / STEP as f32 - 0.5;
        let (i, k) = corners(self.w, self.h, to(x), to(y));
        [0, 1].map(|n| (0..4).map(|j| self.v[i[j]][n] * k[j]).sum())
    }

    /// Two movements, one after the other.
    pub fn then(&self, next: &Drift) -> Self {
        let mut out = self.clone();
        for (n, v) in out.v.iter_mut().enumerate() {
            let at = [n % self.w, n / self.w].map(|v| (v as f32 + 0.5) * STEP as f32 - 0.5);
            let more = next.at(at[0] + v[0], at[1] + v[1]);
            (0..2).for_each(|k| v[k] += more[k]);
        }
        out.whole = [0, 1].map(|k| self.whole[k] + next.whole[k]);
        out
    }

    /// How far a place of the new frame has come. After a great leap it is
    /// looked for where most of it was, not where it is now.
    pub fn back(&self, x: f32, y: f32) -> [f32; 2] {
        let mut d = self.whole;
        for _ in 0..3 {
            d = self.at(x - d[0], y - d[1]);
        }
        d
    }
}

/// The middle value where each counts by its weight.
fn middle(v: &mut [(f32, f32)]) -> f32 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = v.iter().map(|v| v.1).sum::<f32>() / 2.0;
    let mut sum = 0.0;
    v.iter()
        .find(|v| {
            sum += v.1;
            sum >= half
        })
        .map_or(0.0, |v| v.0)
}

/// The movement most clear places share: moved, turned, sized and sheared as
/// one piece. Places that do something else do not pull on it.
fn common(
    found: &[([f32; 2], f32)],
    across: usize,
    first: [f32; 2],
) -> impl Fn([f32; 2]) -> [f32; 2] + Sync + use<> {
    let place = |n: usize| [(n % across) as f32, (n / across) as f32];
    let all: f32 = found.iter().map(|f| f.1).sum::<f32>().max(1e-6);
    let mean: [f32; 2] = std::array::from_fn(|k| {
        found.iter().enumerate().map(|(n, f)| place(n)[k] * f.1).sum::<f32>() / all
    });
    let wide = found
        .iter()
        .enumerate()
        .map(|(n, f)| (0..2).map(|k| (place(n)[k] - mean[k]).powi(2)).sum::<f32>() * f.1)
        .sum::<f32>()
        / all;
    // Per direction: how far, and how much more per place across and down.
    let mut m = [[first[0], 0.0, 0.0], [first[1], 0.0, 0.0]];
    for far in [32.0f32, 24.0, 16.0, 12.0, 8.0, 8.0, 8.0] {
        let mut a = [[0f32; 3]; 3];
        let mut b = [[0f32; 3]; 2];
        for (n, (d, k)) in found.iter().enumerate().filter(|f| f.1.1 > 0.0) {
            let p = place(n);
            let x = [1.0, p[0] - mean[0], p[1] - mean[1]];
            let off: f32 =
                (0..2).map(|c| ((0..3).map(|i| m[c][i] * x[i]).sum::<f32>() - d[c]).powi(2)).sum();
            let k = k / (1.0 + off / (far * far)).powi(2);
            for i in 0..3 {
                (0..3).for_each(|j| a[i][j] += k * x[i] * x[j]);
                (0..2).for_each(|c| b[c][i] += k * x[i] * d[c]);
            }
        }
        // Without good reason nothing turns or grows, or leaves the way that
        // fits it as a whole.
        (1..3).for_each(|i| a[i][i] += 0.06 * a[0][0] * wide + 1e-4);
        let stay = 0.15 * all;
        a[0][0] += stay;
        (0..2).for_each(|c| b[c][0] += stay * first[c]);
        for c in 0..2 {
            if let Some(v) = crate::geo::solved(a, b[c]) {
                m[c] = v;
            }
        }
    }
    move |p| {
        std::array::from_fn(|c| m[c][0] + m[c][1] * (p[0] - mean[0]) + m[c][2] * (p[1] - mean[1]))
    }
}

/// How both layers move: the first where `on` is 1, the second where it is 0.
/// A shaken camera moves them together, so each believes a little in what the
/// other one sees.
pub fn drifts(
    was: &Sizes,
    on: &[f32],
    is: &Sizes,
    guess: [Option<&Drift>; 2],
    close: bool,
) -> [Drift; 2] {
    let rest: Vec<f32> = on.iter().map(|k| 1.0 - k).collect();
    let both = shared(2, |l| {
        let on = if l == 0 { on } else { &rest };
        drift(was, on, is, guess[l], close, Err(()))
    });
    type Way = (Drift, Vec<(f32, [i32; 2])>);
    let [a, b]: [Way; 2] = both.try_into().unwrap_or_else(|_| unreachable!("two layers"));
    if close || a.1.is_empty() || b.1.is_empty() {
        return [a.0, b.0];
    }
    // The two shifts that go best together.
    let least = |v: &[(f32, [i32; 2])]| v.first().map_or(1.0, |v| v.0).max(2.0);
    let (la, lb) = (least(&a.1), least(&b.1));
    let mut best = (f32::MAX, [0; 2], [0; 2]);
    for (ca, p) in a.1.iter().take_while(|v| v.0 < la * 2.5 + 8.0) {
        for (cb, q) in b.1.iter().take_while(|v| v.0 < lb * 2.5 + 8.0) {
            let apart = ((p[0] - q[0]) as f32).hypot((p[1] - q[1]) as f32);
            let c = ca / la + cb / lb + (apart * 0.12).min(0.9);
            if c < best.0 {
                best = (c, *p, *q);
            }
        }
    }
    let first = [best.1, best.2];
    let own = [a.1[0].1, b.1[0].1];
    let mut done = [Some(a.0), Some(b.0)];
    let again = shared(2, |l| {
        let far = (first[l][0] - own[l][0]).abs().max((first[l][1] - own[l][1]).abs());
        (far > 1).then(|| {
            drift(was, if l == 0 { on } else { &rest }, is, guess[l], close, Ok(first[l])).0
        })
    });
    let mut again = again.into_iter();
    std::array::from_fn(|l| {
        again.next().flatten().or_else(|| done[l].take()).unwrap_or_else(|| Drift::still(&was.0[0]))
    })
}

/// How the layer whose share of each pixel is `on` moves from one frame to
/// another: first as a whole, then place by place, from coarse to fine. A
/// `guess` is one more start; with `close` it is right but for a little. When
/// it is known how it moves as a whole (in eighths), `first` says so. Also
/// returns how well each shift as a whole fits, the best first.
fn drift(
    was: &Sizes,
    on: &[f32],
    is: &Sizes,
    guess: Option<&Drift>,
    close: bool,
    first: Result<[i32; 2], ()>,
) -> (Drift, Vec<(f32, [i32; 2])>) {
    let full = &was.0[0];
    let mut out = Drift::still(full);
    let half = |v: &[f32], w: usize, h: usize| {
        let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
        let get = |x: usize, y: usize| v[y.min(h - 1) * w + x.min(w - 1)];
        (0..hw * hh)
            .map(|i| {
                let (x, y) = (i % hw * 2, i / hw * 2);
                (get(x, y) + get(x + 1, y) + get(x, y + 1) + get(x + 1, y + 1)) / 4.0
            })
            .collect::<Vec<f32>>()
    };
    let on1 = half(on, full.w, full.h);
    let on2 = half(&on1, was.0[1].w, was.0[1].h);
    let on3 = half(&on2, was.0[2].w, was.0[2].h);
    let on = [on, &on1, &on2, &on3];
    // How much a place differs when the layer has moved by whole pixels. Light
    // often stays where it is while things move through it, so a difference
    // all pixels of the place share counts less.
    let cost = |l: usize, places: &[(i32, i32, f32)], d: [i32; 2]| {
        let (a, b) = (&was.0[l], &is.0[l]);
        let (w, h) = (a.w as i32, a.h as i32);
        let (mut shared, mut many) = ([0f32; 3], 0.0);
        let mut pairs = Vec::with_capacity(places.len());
        for (x, y, k) in places {
            let (tx, ty) = (x + d[0], y + d[1]);
            if tx < 0 || ty < 0 || tx >= w || ty >= h {
                continue;
            }
            let (i, j) = ((y * w + x) as usize, (ty * w + tx) as usize);
            let off: [f32; 3] = std::array::from_fn(|c| a.c[c][i] - b.c[c][j]);
            (0..3).for_each(|c| shared[c] += off[c] * k);
            many += k;
            pairs.push((off, *k));
        }
        let shared = shared.map(|v| v / f32::max(many, 1e-6));
        let sum: f32 = pairs
            .iter()
            .map(|(o, k)| (0..3).map(|c| (o[c] - shared[c]).abs()).sum::<f32>().min(110.0) * k)
            .sum();
        (sum / many.max(1e-6) + 0.35 * shared.iter().map(|v| v.abs()).sum::<f32>().min(90.0), many)
    };
    // As a whole: a shaken camera moves everything by half a picture.
    let (w, h) = (was.0[3].w, was.0[3].h);
    let all: Vec<usize> = (0..w * h).filter(|i| on[3][*i] > 0.9).collect();
    if all.is_empty() {
        return (out, Vec::new());
    }
    let some: Vec<(i32, i32, f32)> = all
        .iter()
        .step_by((all.len() / 700).max(1))
        .map(|i| ((i % w) as i32, (i / w) as i32, 1.0))
        .collect();
    let (fx, fy) = if close { (4, 4) } else { (w as i32 / 2, h as i32 / 2) };
    let from = guess.filter(|_| close).map_or([0; 2], |g| {
        let mut v = [Vec::new(), Vec::new()];
        for i in all.iter().step_by((all.len() / 200).max(1)) {
            let d = g.at((i % w) as f32 * 8.0 + 3.5, (i / w) as f32 * 8.0 + 3.5);
            (0..2).for_each(|k| v[k].push((d[k], 1.0)));
        }
        v.map(|mut v| (middle(&mut v) / 8.0).round() as i32)
    });
    let mut whole: Vec<(f32, [i32; 2])> =
        Vec::with_capacity(((2 * fx + 1) * (2 * fy + 1)) as usize);
    for dy in -fy..=fy {
        for dx in -fx..=fx {
            let [dx, dy] = [dx + from[0], dy + from[1]];
            let (c, many) = cost(3, &some, [dx, dy]);
            // Gone from the picture explains nothing.
            let out = 1.0 - many / some.len() as f32;
            if out < 0.6 {
                let far = ((dx - from[0]) as f32).hypot((dy - from[1]) as f32);
                whole.push((c * (1.0 + 0.5 * out) + 0.05 * far, [dx, dy]));
            }
        }
    }
    whole.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The best few that are not neighbours.
    let mut tops: Vec<[i32; 2]> = first.into_iter().collect();
    for (_, d) in &whole {
        if tops.iter().all(|t| (t[0] - d[0]).abs().max((t[1] - d[1]).abs()) > 1) {
            tops.push(*d);
        }
        if tops.len() == 3 {
            break;
        }
    }
    let tops: Vec<[f32; 2]> = tops.into_iter().map(|d| d.map(|v| v as f32 * 8.0)).collect();
    let nodes: Vec<usize> = (0..out.v.len()).collect();
    let first = tops.first().copied().unwrap_or_default();
    out.v.iter_mut().for_each(|v| *v = first);
    for (l, near, search) in [(2usize, 5i32, 3i32), (1, 6, 2), (0, 7, 1)] {
        let scale = 1 << l;
        let (w, h) = (was.0[l].w as i32, was.0[l].h as i32);
        let found = shared(nodes.len().div_ceil(16), |part| {
            nodes[part * 16..((part + 1) * 16).min(nodes.len())]
                .iter()
                .map(|n| {
                    let middle = [n % out.w, n / out.w]
                        .map(|v| ((v as f32 + 0.5) * STEP as f32 - 0.5) / scale as f32);
                    let (cx, cy) = (middle[0].round() as i32, middle[1].round() as i32);
                    let mut places = Vec::with_capacity(230);
                    for y in (cy - near).max(0)..=(cy + near).min(h - 1) {
                        for x in (cx - near).max(0)..=(cx + near).min(w - 1) {
                            let k = on[l][(y * w + x) as usize];
                            if k > 0.5 && (x + y) % 2 == 0 {
                                places.push((x, y, k));
                            }
                        }
                    }
                    if places.len() < 10 {
                        return ([0.0; 2], 0.0);
                    }
                    let now = out.v[*n].map(|v| v / scale as f32);
                    let mut starts = vec![now];
                    if l == 2 {
                        starts.push([0.0; 2]);
                        starts.extend(tops.iter().skip(1).map(|t| t.map(|v| v / scale as f32)));
                        starts.extend(guess.map(|g| g.v[*n].map(|v| v / scale as f32)));
                    }
                    let mut tried: Vec<([i32; 2], f32)> = Vec::with_capacity(150);
                    for s in starts {
                        for dy in -search..=search {
                            for dx in -search..=search {
                                let d = [s[0].round() as i32 + dx, s[1].round() as i32 + dy];
                                if tried.iter().any(|t| t.0 == d) {
                                    continue;
                                }
                                let (c, many) = cost(l, &places, d);
                                let off = (d[0] as f32 - now[0]).hypot(d[1] as f32 - now[1]);
                                if many >= places.len() as f32 * 0.4 {
                                    // One leaves the whole only for something better.
                                    tried.push((
                                        d,
                                        c + if l == 2 { (off * 0.4).min(4.0) } else { off },
                                    ));
                                }
                            }
                        }
                    }
                    let Some(best) = tried.iter().min_by(|a, b| a.1.total_cmp(&b.1)).copied()
                    else {
                        return ([0.0; 2], 0.0);
                    };
                    // Flat places fit almost anywhere: only what fits clearly
                    // worse elsewhere says where it went.
                    let apart = if l == 0 { 1 } else { 2 };
                    let other = tried
                        .iter()
                        .filter(|t| {
                            (t.0[0] - best.0[0]).abs().max((t.0[1] - best.0[1]).abs()) >= apart
                        })
                        .map(|t| t.1)
                        .fold(f32::MAX, f32::min);
                    let clear = ((other.min(300.0) - best.1) / (best.1 + 6.0)).max(0.001);
                    let clear = clear * (marks(&was.0[l], &places) / 18.0).powi(2).clamp(0.02, 1.0);
                    let mut d = best.0.map(|v| v as f32);
                    if l == 0 {
                        // Between the pixels: the lowest place of a bow through three.
                        for k in 0..2 {
                            let side = |s: i32| {
                                let mut d = best.0;
                                d[k] += s;
                                tried.iter().find(|t| t.0 == d).map(|t| t.1)
                            };
                            if let (Some(a), Some(b)) = (side(-1), side(1)) {
                                let bow = a + b - 2.0 * best.1;
                                if bow > 1e-3 {
                                    d[k] += ((a - b) / (2.0 * bow)).clamp(-0.5, 0.5);
                                }
                            }
                        }
                    }
                    (
                        d.map(|v| v * scale as f32),
                        clear * places.len() as f32 / (2 * near * (near + 1) + 1) as f32,
                    )
                })
                .collect::<Vec<_>>()
        })
        .concat();
        let mut found = found;
        if l == 2 {
            // A place leaves the common movement only when the picture clearly
            // says so.
            let common = common(&found, out.w, first);
            let own = shared(nodes.len().div_ceil(16), |part| {
                nodes[part * 16..((part + 1) * 16).min(nodes.len())]
                    .iter()
                    .map(|n| {
                        let (d, k) = found[*n];
                        let c = common([(n % out.w) as f32, (n / out.w) as f32]);
                        if k == 0.0 || (d[0] - c[0]).hypot(d[1] - c[1]) < 3.0 {
                            return (if k == 0.0 { c } else { d }, k);
                        }
                        let middle = [n % out.w, n / out.w]
                            .map(|v| ((v as f32 + 0.5) * STEP as f32 - 0.5) / scale as f32);
                        let (cx, cy) = (middle[0].round() as i32, middle[1].round() as i32);
                        let mut places = Vec::with_capacity(230);
                        for y in (cy - near).max(0)..=(cy + near).min(h - 1) {
                            for x in (cx - near).max(0)..=(cx + near).min(w - 1) {
                                let k = on[l][(y * w + x) as usize];
                                if k > 0.5 && (x + y) % 2 == 0 {
                                    places.push((x, y, k));
                                }
                            }
                        }
                        let at = |d: [f32; 2]| {
                            cost(l, &places, d.map(|v| (v / scale as f32).round() as i32))
                        };
                        let ((here, _), (there, many)) = (at(d), at(c));
                        // A plain place only shows a shade, and light can stay
                        // on the screen while things move through it.
                        let more = (26.0 - 2.0 * marks(&was.0[l], &places)).max(5.0);
                        if many < places.len() as f32 * 0.4 || there < here * 1.35 + more {
                            (c, k.min(0.05))
                        } else {
                            (d, k)
                        }
                    })
                    .collect::<Vec<_>>()
            });
            found = own.concat();
        }
        let found = found;
        // What most neighbours agree on; places that say nothing take it over.
        let mut calm: Vec<([f32; 2], f32)> = (0..found.len())
            .map(|n| {
                let (x, y) = ((n % out.w) as i32, (n / out.w) as i32);
                let mut near = [Vec::with_capacity(9), Vec::with_capacity(9)];
                for (dx, dy) in (0..9).map(|i| (i % 3 - 1, i / 3 - 1)) {
                    let (x, y) = (x + dx, y + dy);
                    if x >= 0 && y >= 0 && (x as usize) < out.w && (y as usize) < out.h {
                        let (d, k) = found[y as usize * out.w + x as usize];
                        let k = k * if dx == 0 && dy == 0 { 2.0 } else { 1.0 };
                        (0..2).for_each(|c| near[c].push((d[c], k)));
                    }
                }
                let sum: f32 = near[0].iter().map(|v| v.1).sum();
                let [a, b] = near;
                (([a, b]).map(|mut v| middle(&mut v)), if sum > 0.0 { 1.0 } else { 0.0 })
            })
            .collect();
        spread(&mut calm, out.w, out.h);
        out.v = calm.into_iter().map(|c| c.0).collect();
    }
    whole.truncate(400);
    // Places outside the layer took their neighbours' movement; they do not
    // count.
    let near = |n: usize| {
        let at = [n % out.w, n / out.w].map(|v| v * STEP + STEP / 2);
        on[0][at[1].min(full.h - 1) * full.w + at[0].min(full.w - 1)] > 0.5
    };
    let of = |k: usize| {
        middle(
            &mut (0..out.v.len())
                .filter(|n| near(*n))
                .map(|n| (out.v[n][k], 1.0))
                .collect::<Vec<_>>(),
        )
    };
    out.whole = [of(0), of(1)];
    (out, whole)
}

/// A frame whose layers are known.
pub struct Known<'a> {
    pub pic: &'a Planes,
    /// 1 in the thing, 0 in its ground, between where nobody knows.
    pub on: &'a [f32],
    /// How the thing and how the ground moved since.
    pub drift: [Option<&'a Drift>; 2],
    /// How far off a movement may be, in pixels.
    pub reach: i32,
    /// What it costs to be off by one pixel.
    pub pull: f32,
    /// What it costs to rely on this frame: its layers may be told wrongly.
    pub doubt: f32,
}

/// Which layer shows a pixel better, 1 the thing and -1 its ground, how
/// surely, and how badly even the better one fits; only where `zone` says so.
pub fn told(is: &Planes, known: &[Known], zone: &[bool]) -> [Vec<f32>; 3] {
    const T: usize = 32;
    const PAD: usize = 2;
    const A: usize = T + 2 * PAD;
    let (w, h) = (is.w, is.h);
    let (across, down) = (w.div_ceil(T), h.div_ceil(T));
    let tiles: Vec<[usize; 2]> = (0..across * down)
        .map(|i| [i % across * T, i / across * T])
        .filter(|[x, y]| {
            (*y..(y + T).min(h)).any(|y| zone[y * w + x..y * w + (x + T).min(w)].iter().any(|z| *z))
        })
        .collect();
    let done = shared(tiles.len(), |i| {
        let [x0, y0] = tiles[i].map(|v| v as i32 - PAD as i32);
        let mut here = [const { [0f32; A * A] }; 3];
        for (here, is) in here.iter_mut().zip(&is.c) {
            for (i, v) in here.iter_mut().enumerate() {
                let x = (x0 + (i % A) as i32).clamp(0, w as i32 - 1) as usize;
                let y = (y0 + (i / A) as i32).clamp(0, h as i32 - 1) as usize;
                *v = is[y * w + x];
            }
        }
        let mut best = [[MOST * 1.5; T * T]; 2];
        for k in known {
            let r = k.reach as usize;
            let b = A + 2 * r;
            for (layer, best) in best.iter_mut().enumerate() {
                // The known frame as this layer would show it now.
                let mut c = [const { Vec::new() }; 3].map(|_: Vec<f32>| vec![0f32; b * b]);
                let mut m = vec![0f32; b * b];
                let mut any = false;
                for i in 0..b * b {
                    let (x, y) = (
                        (x0 + (i % b) as i32 - k.reach) as f32,
                        (y0 + (i / b) as i32 - k.reach) as f32,
                    );
                    if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
                        continue;
                    }
                    let d = k.drift[layer].map_or([0.0; 2], |d| d.back(x, y));
                    let (x, y) = (x - d[0], y - d[1]);
                    if x < -0.5 || y < -0.5 || x > w as f32 - 0.5 || y > h as f32 - 0.5 {
                        continue;
                    }
                    // Whole pixels: between them thin parts would be lost.
                    let j = (y.round() as usize).min(h - 1) * w + (x.round() as usize).min(w - 1);
                    let on = if layer == 0 { k.on[j] } else { 1.0 - k.on[j] };
                    if on < 0.95 {
                        continue;
                    }
                    any = true;
                    m[i] = 1.0;
                    (0..3).for_each(|n| c[n][i] = k.pic.c[n][j]);
                }
                if !any {
                    continue;
                }
                let every = if k.reach > 7 { 2 } else { 1 };
                let mut off = [0f32; A * A];
                let mut rows = [0f32; A * T];
                let mut many = [0f32; A * T];
                for dy in (-k.reach..=k.reach).step_by(every) {
                    for dx in (-k.reach..=k.reach).step_by(every) {
                        let shift = (dy + k.reach) as usize * b + (dx + k.reach) as usize;
                        let mut some = 0.0;
                        for y in 0..A {
                            let at = shift + y * b;
                            let m = &m[at..at + A];
                            let [p, q, s] =
                                [&c[0][at..at + A], &c[1][at..at + A], &c[2][at..at + A]];
                            let [t, u, v] = [
                                &here[0][y * A..][..A],
                                &here[1][y * A..][..A],
                                &here[2][y * A..][..A],
                            ];
                            let o = &mut off[y * A..][..A];
                            for x in 0..A {
                                let (d, e, f) = (p[x] - t[x], q[x] - u[x], s[x] - v[x]);
                                o[x] = m[x] * (d * d + e * e + f * f).min(MOST);
                                some += m[x];
                            }
                            let sum = |v: &[f32], o: &mut [f32]| {
                                for x in 0..T {
                                    o[x] = v[x] + v[x + 1] + v[x + 2] + v[x + 3] + v[x + 4];
                                }
                            };
                            sum(o, &mut rows[y * T..][..T]);
                            sum(m, &mut many[y * T..][..T]);
                        }
                        if some < 1.0 {
                            continue;
                        }
                        let far = k.pull * (dx * dx + dy * dy) as f32;
                        for y in 0..T {
                            let at = shift + (y + PAD) * b + PAD;
                            let own = &m[at..at + T];
                            let best = &mut best[y * T..][..T];
                            for x in 0..T {
                                let i = y * T + x;
                                let sum = |v: &[f32; A * T]| {
                                    v[i] + v[i + T] + v[i + 2 * T] + v[i + 3 * T] + v[i + 4 * T]
                                };
                                let (n, m) = (sum(&many), sum(&rows));
                                // Few like neighbours say little.
                                let v = m / n.max(1.0)
                                    + far
                                    + k.doubt
                                    + (25.0 - n) * 3.0
                                    + (1.0 - own[x]) * 1e6;
                                best[x] = best[x].min(v);
                            }
                        }
                    }
                }
            }
        }
        best
    });
    let mut out = [vec![0f32; w * h], vec![0f32; w * h], vec![0f32; w * h]];
    for ([x0, y0], [a, b]) in tiles.into_iter().zip(done) {
        for i in 0..T * T {
            let (x, y) = (x0 + i % T, y0 + i / T);
            if x < w && y < h && zone[y * w + x] {
                let (a, b) = (a[i], b[i]);
                let j = y * w + x;
                out[0][j] = (b - a) / (a + b + GRAIN);
                out[1][j] = ((b - a).abs() / 260.0).min(1.0) * out[0][j].abs();
                out[2][j] = a.min(b);
            }
        }
    }
    out
}

/// Patches of like pixels that hang together: the number of each pixel's
/// patch, and how many pixels each has.
pub fn patches(on: &[bool], w: usize) -> (Vec<u32>, Vec<usize>) {
    let mut own = vec![u32::MAX; on.len()];
    let mut many = Vec::new();
    let mut todo = Vec::new();
    for start in 0..on.len() {
        if own[start] != u32::MAX {
            continue;
        }
        let id = many.len() as u32;
        own[start] = id;
        todo.push(start);
        let mut n = 0;
        while let Some(i) = todo.pop() {
            n += 1;
            let x = i % w;
            for (ok, j) in [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (i >= w, i.wrapping_sub(w)),
                (i + w < on.len(), i + w),
            ] {
                if ok && own[j] == u32::MAX && on[j] == on[i] {
                    own[j] = id;
                    todo.push(j);
                }
            }
        }
        many.push(n);
    }
    (own, many)
}

/// Makes one clean shape of what each pixel says on its own: like colours go
/// together, crumbs are gone, holes of a few pixels are closed.
pub fn settled(is: &Planes, said: [&[f32]; 2], zone: &[bool], expected: &[f32]) -> Vec<bool> {
    let mut said = said.map(<[f32]>::to_vec);
    let n = is.w * is.h;
    for i in 0..n {
        // Outside the zone it is known; inside, what was expected counts a little.
        let (u, k) =
            if zone[i] { (said[0][i], said[1][i] + 0.01) } else { (expected[i].signum(), 1.0) };
        let (e, l) = (expected[i].clamp(-1.0, 1.0), if zone[i] { 0.02 } else { 0.0 });
        said[0][i] = u * k + e * l;
        said[1][i] = k + l;
    }
    along(&mut said, is, 60.0, 7.0);
    let mut on: Vec<bool> = said[0].iter().map(|v| *v > 0.0).collect();
    let all = on.iter().filter(|v| **v).count();
    let (own, many) = patches(&on, is.w);
    let mut backed = vec![0usize; many.len()];
    (0..n).for_each(|i| backed[own[i] as usize] += usize::from((expected[i] > 0.0) == on[i]));
    for i in 0..n {
        let p = own[i] as usize;
        let least = if on[i] { (all / 400).max(12) } else { 14 };
        // Nothing of the shape was expected anywhere in it.
        let stray = on[i] && backed[p] * 50 < many[p];
        if stray || (many[p] < least && backed[p] * 2 < many[p].max(least)) {
            on[i] = !on[i];
        }
    }
    on
}

/// The colours of a thing and of its ground.
#[derive(Debug, Clone)]
pub struct Colours(Vec<f32>);

impl Colours {
    /// From a frame in which 1 is the thing and 0 its ground.
    pub fn of(is: &Planes, known: &[f32]) -> Self {
        let mut many = [vec![0f32; N * N * N], vec![0f32; N * N * N]];
        let mut all = [0f32; 2];
        for (i, k) in known.iter().enumerate().filter(|(_, k)| **k == 0.0 || **k == 1.0) {
            let l = usize::from(*k == 0.0);
            many[l][cell(is, i)] += 1.0;
            all[l] += 1.0;
        }
        // Neighbouring colours count a little too.
        for m in &mut many {
            for step in [N * N, N, 1] {
                let old = m.clone();
                for (i, v) in m.iter_mut().enumerate() {
                    let at = i / step % N;
                    let (a, b) = (
                        if at > 0 { old[i - step] } else { 0.0 },
                        if at + 1 < N { old[i + step] } else { 0.0 },
                    );
                    *v = old[i] * 0.5 + (a + b) * 0.25;
                }
            }
        }
        let part = |l: usize, c: usize| many[l][c] / all[l].max(1.0) + 2e-5;
        Self(
            (0..N * N * N)
                .map(|c| ((part(0, c) / part(1, c)).ln() / 3.0).clamp(-1.0, 1.0))
                .collect(),
        )
    }

    /// Pixels by the edge whose colour says that they are on its other side say
    /// nothing any more: a line that is a little off must not vouch for itself.
    pub fn doubted(&self, is: &Planes, deep: &[f32], known: &mut [f32]) {
        const NEAR: f32 = 7.0;
        let told = self.told(is);
        for (i, k) in known.iter_mut().enumerate() {
            if (deep[i] > 0.0 && deep[i] < NEAR && told[i] < -0.25)
                || (deep[i] < 0.0 && deep[i] > -NEAR && told[i] > 0.5)
            {
                *k = 0.5;
            }
        }
    }

    /// How much more common each pixel's colour is in the thing than in its
    /// ground (above 0) or the other way round, from -1 to 1.
    pub fn told(&self, is: &Planes) -> Vec<f32> {
        crate::planes::mean_near(
            &(0..is.w * is.h).map(|i| self.0[cell(is, i)]).collect::<Vec<_>>(),
            is.w,
            is.h,
            1,
        )
    }
}

/// Steps of each colour that are told apart.
const N: usize = 16;

fn cell(is: &Planes, i: usize) -> usize {
    let c = is.px(i).map(|v| (v as usize / (256 / N)).min(N - 1));
    c[0] * N * N + c[1] * N + c[2]
}
