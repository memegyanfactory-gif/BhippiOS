//! What flickers in a film: places that change though nothing moves there.
//! Each frame is compared with the one before and the one after it, both laid
//! onto it along their movement; what is left over in both is flicker. Shown
//! as a map of the whole clip in heat colours, with the worst places enlarged.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::Args;
use crate::canvas::{self, GROUND, View, YELLOW, blank};
use crate::chart::{ABOVE, BESIDE, BLUE, Plot, UNDER, heat};
use crate::clip::{Frames, small};
use crate::field::Field;
use crate::files::{png, store};
use crate::flow::{Flow, Ready};
use crate::motion::shots;
use crate::planes::{HANDS, Planes, between, mean_near, shared};
use crate::{Answer, Place, Problem, short};

/// How long it is looked for; what is left by then is said.
const TIME: Duration = Duration::from_secs(40);
/// Longest side at which it is looked for, of short films and of long ones;
/// the movement is found at half of that, if there is enough of it.
const LONG: [f64; 2] = [1920.0, 1280.0];
const FEW: usize = 48;
/// Levels of 255 that are shown as hot as can be.
const FULL: f32 = 12.0;

/// A frame made ready: whole, and smaller for its movement.
struct Seen {
    colours: Planes,
    small: Planes,
    ready: Ready,
}

impl Seen {
    fn new(p: &Pic) -> Self {
        let half = small(p, (p.w.max(p.h) as f64 / 2.0).max(960.0));
        Self {
            colours: Planes::of(p).calmed(),
            small: Planes::of(&half).calmed(),
            ready: Ready::new(&half),
        }
    }
}

/// What a frame leaves over against its neighbours.
struct Left {
    /// Levels of 255 at each place, the mean of its surroundings.
    v: Vec<f32>,
    ways: [Flow; 2],
}

/// The colour between pixels, sharper than a straight mean of the four next.
fn sharp(p: &Planes, x: f32, y: f32) -> [f32; 3] {
    let (x0, y0) = (x.floor(), y.floor());
    let weigh = |t: f32| {
        let (t2, t3) = (t * t, t * t * t);
        [
            -0.5 * t3 + t2 - 0.5 * t,
            1.5 * t3 - 2.5 * t2 + 1.0,
            -1.5 * t3 + 2.0 * t2 + 0.5 * t,
            0.5 * t3 - 0.5 * t2,
        ]
    };
    let (kx, ky) = (weigh(x - x0), weigh(y - y0));
    let (x0, y0) = (x0 as i64 - 1, y0 as i64 - 1);
    let mut out = [0f32; 3];
    for (j, ky) in ky.iter().enumerate() {
        let row = (y0 + j as i64).clamp(0, p.h as i64 - 1) as usize * p.w;
        for (i, kx) in kx.iter().enumerate() {
            let at = row + (x0 + i as i64).clamp(0, p.w as i64 - 1) as usize;
            let k = kx * ky;
            (0..3).for_each(|c| out[c] += p.c[c][at] * k);
        }
    }
    out
}

/// Where a frame's places lie in one of its neighbours.
struct Way {
    flow: Flow,
    /// Whether the same thing is seen there: 1, else 0.
    seen: Field,
}

impl Way {
    /// `to`: where each place of `is` lies in `other`; `back`: the other way.
    fn new(is: &Seen, other: &Seen, to: &Flow, back: &Flow) -> Self {
        let (w, h) = (to.w, to.h);
        let at = |i: usize, way: [f32; 2]| [(i % w) as f32 + way[0], (i / w) as f32 + way[1]];
        let good: Vec<f32> = (0..w * h)
            .map(|i| {
                let way = [to.x[i], to.y[i]];
                let [u, v] = at(i, way);
                let [x, y] = [&back.x, &back.y].map(|b| between(b, w, h, u, v));
                let off = (way[0] + x).hypot(way[1] + y);
                if off < 1.0 + 0.05 * way[0].hypot(way[1]) { 1.0 } else { 0.0 }
            })
            .collect();
        // How all moves round each place, and whether that is one movement.
        let far = (w.max(h) / 40).max(4);
        let sums: [Vec<f32>; 4] = std::array::from_fn(|k| {
            let v: Vec<f32> = match k {
                0 => good.clone(),
                1 => good.iter().zip(&to.x).map(|(g, x)| g * x).collect(),
                2 => good.iter().zip(&to.y).map(|(g, y)| g * y).collect(),
                _ => (0..w * h).map(|i| good[i] * (to.x[i].powi(2) + to.y[i].powi(2))).collect(),
            };
            mean_near(&v, w, h, far)
        });
        let error = |i: usize, way: [f32; 2]| {
            let [u, v] = at(i, way);
            let (own, c) = (is.small.px(i), sharp(&other.small, u, v));
            (0..3).map(|k| (own[k] - c[k]).abs()).sum::<f32>()
        };
        let (mut flow, mut seen) = (to.clone(), Field::new(w, h));
        for i in 0..w * h {
            let much = sums[0][i] + 1e-4;
            let mean = [sums[1][i] / much, sums[2][i] / much];
            let spread = sums[3][i] / much - mean[0].powi(2) - mean[1].powi(2);
            // Where all goes one way nothing can be covered: a place that is
            // not found again there has changed.
            let one = spread < 1.0 && much > 0.15;
            let own = [to.x[i], to.y[i]];
            if good[i] == 0.0 && error(i, mean) < error(i, own) {
                (flow.x[i], flow.y[i]) = (mean[0], mean[1]);
            }
            // What comes in or goes out at the rim is seen from one side only.
            let [u, v] = at(i, own);
            let inside = u >= 1.0 && v >= 1.0 && u <= w as f32 - 2.0 && v <= h as f32 - 2.0;
            let (x, y) = (i % w, i / w);
            let clear = || {
                (y.saturating_sub(1)..(y + 2).min(h))
                    .all(|y| (x.saturating_sub(1)..(x + 2).min(w)).all(|x| good[y * w + x] > 0.0))
            };
            seen.v[i] = if inside && (one || clear()) { 1.0 } else { 0.0 };
        }
        Self { flow, seen }
    }
}

/// `r`: how far the surroundings of a place reach.
fn left(is: &Seen, beside: [&Seen; 2], ways: [Way; 2], r: usize) -> Left {
    let (w, h) = (is.colours.w, is.colours.h);
    let small = [ways[0].flow.w as f32 / w as f32, ways[0].flow.h as f32 / h as f32];
    let seen: Vec<f32> = (0..w * h)
        .map(|i| {
            let x = (((i % w) as f32 + 0.5) * small[0]) as usize;
            let y = (((i / w) as f32 + 0.5) * small[1]) as usize;
            let i = y.min(ways[0].seen.h - 1) * ways[0].seen.w + x.min(ways[0].seen.w - 1);
            ways[0].seen.v[i] * ways[1].seen.v[i]
        })
        .collect();
    let ways = ways.map(|v| v.flow.sized(w, h));
    // Against the one before, the one after, and the mean of both.
    let mut off = [vec![0f32; w * h], vec![0f32; w * h], vec![0f32; w * h]];
    for i in (0..w * h).filter(|i| seen[*i] > 0.0) {
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let c = is.colours.px(i);
        let [a, b] = [0, 1].map(|k| sharp(&beside[k].colours, x + ways[k].x[i], y + ways[k].y[i]));
        for k in 0..3 {
            off[0][i] += (c[k] - a[k]).abs() / 3.0;
            off[1][i] += (c[k] - b[k]).abs() / 3.0;
            off[2][i] += (c[k] - (a[k] + b[k]) / 2.0).abs() / 3.0;
        }
    }
    let near = off.map(|v| mean_near(&v, w, h, r));
    let much = mean_near(&seen, w, h, r);
    let v = (0..w * h)
        .map(|i| {
            let [a, b, both] = [0, 1, 2].map(|k| near[k][i] / much[i].max(0.35));
            // It fits one of the two: the light changed for good.
            if a.min(b) < 0.5 * a.max(b) { a.min(b).min(both) } else { both }
        })
        .collect();
    Left { v, ways }
}

/// A place that flickers.
struct Spot {
    /// Counted from 0 among the frames at hand.
    frame: usize,
    levels: f32,
    at: [f64; 2],
    /// Where it lies in the frame before and after.
    ways: [[f64; 2]; 2],
}

/// The whole clip.
struct Found {
    size: [usize; 2],
    /// The most each place ever had, and in which frame.
    most: Vec<(f32, u32)>,
    /// Each frame that was looked at: its mean, its worst place and what half
    /// of its places stay under.
    each: Vec<(usize, f32, f32, f32)>,
    spots: Vec<Spot>,
}

/// The numbers up to `n`, evenly spread at first, then those between, so that
/// the clip is covered whenever time is up.
fn order(n: usize) -> Vec<usize> {
    let mut step = n.next_power_of_two();
    let mut out: Vec<usize> = Vec::with_capacity(n);
    let mut taken = vec![false; n];
    while step > 0 {
        for i in (step / 2..n).step_by(step) {
            if !std::mem::replace(&mut taken[i], true) {
                out.push(i);
            }
        }
        step /= 2;
    }
    out.extend((0..n).filter(|i| !taken[*i]));
    out
}

fn find(frames: &Frames, until: Instant) -> Result<(Found, usize), Problem> {
    let cuts: Vec<usize> = shots(frames)?.into_iter().map(|f| f - frames.first).collect();
    let whole: Vec<usize> = (1..frames.count.saturating_sub(1))
        .filter(|i| !cuts.contains(i) && !cuts.contains(&(i + 1)))
        .collect();
    if whole.is_empty() {
        return Err(Problem::new(
            "too_short",
            "There are no three frames in a row without a cut.",
            "Flicker shows from three frames on; give more of the film.",
        ));
    }
    let long = LONG[usize::from(whole.len() > FEW)];
    let get = |i: usize| frames.get(i).map(|p| small(&p, long));
    let first = get(whole[0])?;
    let size = [first.w, first.h];
    let r = (size[0].max(size[1]) as f64 / 120.0).round().max(2.0) as usize;
    let mut found = Found {
        size,
        most: vec![(0.0, 0); size[0] * size[1]],
        each: Vec::new(),
        spots: Vec::new(),
    };
    // A few in a row share the movement between them.
    let runs: Vec<&[usize]> = whole.chunks(HANDS).collect();
    let list = if whole.len() <= FEW { (0..runs.len()).collect() } else { order(runs.len()) };
    let mut seen: BTreeMap<usize, Seen> = BTreeMap::new();
    let mut flows: BTreeMap<(usize, usize), Flow> = BTreeMap::new();
    for some in list.into_iter().map(|i| runs[i]) {
        let need: BTreeSet<usize> = some.iter().flat_map(|i| [i - 1, *i, i + 1]).collect();
        seen.retain(|i, _| need.contains(i));
        let new: Vec<usize> = need.iter().copied().filter(|i| !seen.contains_key(i)).collect();
        for (i, one) in new.iter().zip(shared(new.len(), |k| get(new[k]).map(|p| Seen::new(&p)))) {
            seen.insert(*i, one?);
        }
        let pairs: BTreeSet<(usize, usize)> = some
            .iter()
            .flat_map(|i| [(*i, i - 1), (i - 1, *i), (*i, i + 1), (i + 1, *i)])
            .collect();
        flows.retain(|p, _| pairs.contains(p));
        let new: Vec<(usize, usize)> =
            pairs.into_iter().filter(|p| !flows.contains_key(p)).collect();
        let ways =
            shared(new.len(), |k| Flow::between(&seen[&new[k].0].ready, &seen[&new[k].1].ready));
        flows.extend(new.into_iter().zip(ways));
        let done = shared(some.len(), |k| {
            let i = some[k];
            let beside = [i - 1, i + 1];
            let ways =
                beside.map(|o| Way::new(&seen[&i], &seen[&o], &flows[&(i, o)], &flows[&(o, i)]));
            left(&seen[&i], beside.map(|o| &seen[&o]), ways, r)
        });
        for (i, l) in some.iter().zip(done) {
            found.take(*i, &l, r);
        }
        if Instant::now() > until {
            break;
        }
    }
    found.each.sort_by_key(|e| e.0);
    let all = whole.len();
    Ok((found, all))
}

impl Found {
    fn take(&mut self, frame: usize, l: &Left, r: usize) {
        let [w, h] = self.size;
        let (mut sum, mut worst) = (0f64, (0f32, 0usize));
        for (i, v) in l.v.iter().enumerate() {
            sum += f64::from(*v);
            if *v > worst.0 {
                worst = (*v, i);
            }
            if *v > self.most[i].0 {
                self.most[i] = (*v, frame as u32);
            }
        }
        let half = Field { w, h, v: l.v.clone() }.part(0.5);
        self.each.push((frame, (sum / l.v.len() as f64) as f32, worst.0, half));
        // The worst places of this frame, each some way from the others.
        let mut v = l.v.clone();
        for _ in 0..3 {
            let (at, levels) = v
                .iter()
                .enumerate()
                .fold((0, 0f32), |b, (i, v)| if *v > b.1 { (i, *v) } else { b });
            if levels < 0.3 {
                break;
            }
            let (x, y) = (at % w, at / w);
            let mean = |of: &[f32]| {
                let mut s = (0f64, 0f64);
                for b in y.saturating_sub(r)..(y + r + 1).min(h) {
                    for a in x.saturating_sub(r)..(x + r + 1).min(w) {
                        s = (s.0 + f64::from(of[b * w + a]), s.1 + 1.0);
                    }
                }
                s.0 / s.1
            };
            let here = [x as f64 + 0.5, y as f64 + 0.5];
            let ways = [0, 1].map(|k| [here[0] + mean(&l.ways[k].x), here[1] + mean(&l.ways[k].y)]);
            self.spots.push(Spot { frame, levels, at: here, ways });
            for b in y.saturating_sub(12 * r)..(y + 12 * r).min(h) {
                v[b * w + x.saturating_sub(12 * r)..b * w + (x + 12 * r).min(w)].fill(0.0);
            }
        }
        self.thin(24);
    }

    /// Keeps the worst places, one for each part of the picture.
    fn thin(&mut self, most: usize) {
        self.spots.sort_by(|a, b| b.levels.total_cmp(&a.levels));
        let far = [self.size[0] as f64 / 10.0, self.size[1] as f64 / 9.0];
        let mut out: Vec<Spot> = Vec::new();
        for s in self.spots.drain(..) {
            let near = |o: &Spot| (0..2).all(|k| (o.at[k] - s.at[k]).abs() < far[k]);
            if out.len() < most && !out.iter().any(near) {
                out.push(s);
            }
        }
        self.spots = out;
    }
}

pub fn look(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let until = Instant::now() + TIME;
    for (name, why) in
        [("with", "a second row"), ("track", "a thing to follow"), ("area", "a part")]
    {
        if a.has(name) {
            return Err(a.wrong(
                name,
                format!("view flicker looks at the whole picture, without {why}."),
                "Leave it out.",
            ));
        }
    }
    // Said now, not after the work.
    if let Some(save) = a.text("save") {
        place.write(save, &[".png"], a.flag("replace"))?;
    }
    let frames = Frames::timed(place, &a.texts("files"), a.number("from"), a.number("to"))?;
    let many = a.whole("frames", 1, 6, 3)?;
    let (mut found, all) = find(&frames, until)?;
    found.thin(many);
    let k = frames.size[0] as f64 / found.size[0] as f64;
    let n = found.each.len() as f64;
    let mean = found.each.iter().map(|e| f64::from(e.1)).sum::<f64>() / n;
    let worst = found.spots.first().map_or(0.0, |s| s.levels);
    let number = |i: usize| frames.first + i;

    let mut out = Answer::default();
    out.fact("frames", format!("{} to {}", number(0), number(frames.count - 1)));
    out.fact(
        "checked",
        if found.each.len() == all {
            format!("all {all} that have both neighbours without a cut")
        } else {
            format!(
                "{} of {all}, evenly spread: give from and to for a part to see every frame",
                found.each.len()
            )
        },
    );
    let half = found.each.iter().map(|e| f64::from(e.3)).sum::<f64>() / n;
    out.fact("flicker_mean", short(mean, 2));
    out.fact("half_of_all_places_under", short(half, 2));
    out.fact("flicker_worst", short(f64::from(worst), 1));
    out.fact("unit", "levels of 255 that are left when both neighbours are laid onto a frame along the movement. Calm: mean under 0.3 (0.5 on fine grass or leaves). A mean of 1, or 5 at one place, is seen at once");
    let at = |p: [f64; 2]| p.map(|v| short(v * k, 0));
    let spots: Vec<Value> = found
        .spots
        .iter()
        .map(|s| json!({ "frame": number(s.frame), "x": at(s.at)[0], "y": at(s.at)[1], "levels": short(f64::from(s.levels), 1) }))
        .collect();
    out.fact("worst_places", spots);

    let pic = drawn(&frames, &found, k)?;
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&pic)?)?;
        out.fact("saved", place.named(&path));
    }
    out.show("A frame, and where the clip flickers over all its frames. Below, the worst places in the frame before, in it and after it: what looks different there is the flicker.", pic);
    Ok(out)
}

/// The first frame and the map beside each other, then the worst places.
fn drawn(frames: &Frames, found: &Found, k: f64) -> Result<Pic, Problem> {
    let own = frames.size;
    let worst = found.spots.first();
    let shown = frames.get(worst.map_or(0, |s| s.frame))?;
    let wide = (canvas::LONGEST - canvas::BESIDE_WIDE as f64) / 2.0;
    let z = (wide / own[0] as f64).min(640.0 / own[1] as f64);
    let view = View::new(own, None, Some(own[0].max(own[1]) as f64 * z));
    let [w, h] = found.size;
    let warm = Pic { w, h, px: found.most.iter().map(|m| heat((m.0 / FULL).sqrt())).collect() };
    let [tw, th] = view.size();
    let map = canvas::resized(&warm, [0.0, 0.0, w as f64, h as f64], tw, th);
    let mut both = [view.of(&shown), map];
    for p in &mut both {
        for (i, s) in found.spots.iter().enumerate() {
            let at = view.put(s.at.map(|v| v * k));
            canvas::ring(p, at, 14.0, 1.5, YELLOW);
            canvas::label(p, [at[0] + 17.0, at[1] - 6.0], &format!("{}", i + 1), YELLOW);
        }
    }
    let ticks = [0.0, 1.0, 3.0, 6.0, FULL].map(|v| {
        let words = if v == FULL { format!("{v} levels") } else { v.to_string() };
        (f64::from((v / FULL).sqrt()), words)
    });
    let top = crate::chart::scaled(&canvas::beside(&both, &view, None), ["calm", ""], &ticks);

    // The worst places: before, in it, after, and what is left over.
    let line = 122;
    let rows = found.spots.len().max(1);
    let tall = (canvas::LONGEST as usize - 40).saturating_sub(top.h + line) / rows;
    let cw = ((top.w - 60) / 4).min(tall.saturating_sub(36) * 16 / 9).max(160);
    let size = [cw, cw * 9 / 16];
    let wide = (own[0] as f64 / 6.0).min(cw as f64).max(24.0);
    let zoom = found.size[0] as f64 / own[0] as f64;
    let mut tiles = Vec::new();
    for (i, s) in found.spots.iter().enumerate() {
        for (j, at) in [s.ways[0], s.at, s.ways[1]].iter().enumerate() {
            let f = s.frame + j - 1;
            let number = frames.first + f;
            let words = if j == 1 {
                let levels = crate::chart::said(f64::from(s.levels));
                format!("{}: frame {number}, {levels} levels", i + 1)
            } else {
                format!("frame {number}")
            };
            tiles.push((words, canvas::closer(&frames.get(f)?, at.map(|v| v * k), wide, size)));
        }
        let part = canvas::closer(&warm, s.at, wide * zoom, size);
        tiles.push(("the map there".into(), part));
    }
    let below = if tiles.is_empty() { blank(1, 1, GROUND) } else { canvas::sheet(&tiles, 4) };
    let over = if found.each.len() > 3 {
        over_time(frames, found, top.w.min(1100) as i32)
    } else {
        blank(1, 1, GROUND)
    };
    Ok(canvas::stacked(&[&top, &below, &over]))
}

/// The worst place of each frame.
fn over_time(frames: &Frames, found: &Found, wide: i32) -> Pic {
    const TALL: i32 = 122;
    let mut p = blank(wide as usize, TALL as usize, GROUND);
    let number = |i: usize| (frames.first + i) as f64;
    let most = found.each.iter().map(|e| e.2).fold(3.0, f32::max);
    let plot = Plot {
        at: [BESIDE, ABOVE, wide - BESIDE - 12, TALL - ABOVE - UNDER],
        x: [number(0), number(frames.count - 1)],
        y: [0.0, f64::from(most) * 1.08],
        kind: Default::default(),
    };
    plot.frame(&mut p, "The worst place of each frame, in levels", true);
    let line: Vec<[f64; 2]> = found.each.iter().map(|e| [number(e.0), f64::from(e.2)]).collect();
    plot.line(&mut p, &line, 2.0, BLUE);
    p
}
