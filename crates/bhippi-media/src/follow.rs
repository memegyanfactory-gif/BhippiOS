//! A shape through all frames of a film: laid exactly where it was drawn, and
//! followed from there to the frames before and after.

use std::collections::BTreeMap;
use std::time::Instant;

use bhippi_draw::Pic;

use crate::canvas;
use crate::field::Field;
use crate::geo::P;
use crate::layer::{Colours, Drift, Known, Sizes, drifts, patches, settled, told};
use crate::planes::{Planes, away, between, depth, mean_near, shared, spread};

/// The longest side of the pictures in which a shape is followed.
const LONG: usize = 640;
/// How far a layer's own movement may be off, in those pixels.
const REACH: i32 = 5;

/// How many times smaller the pictures are in which a shape is followed.
pub fn times(size: [usize; 2]) -> usize {
    size[0].max(size[1]).div_ceil(LONG).max(1)
}

/// The largest value within `r` pixels.
fn largest(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let line = |v: &[f32], n: usize, step: usize, i: usize| {
        let at = i / step % n;
        let first = i - at * step;
        (at.saturating_sub(r)..(at + r + 1).min(n))
            .map(|k| v[first + k * step])
            .fold(f32::MIN, f32::max)
    };
    let a: Vec<f32> = (0..v.len()).map(|i| line(v, w, 1, i)).collect();
    (0..v.len()).map(|i| line(&a, h, w, i)).collect()
}

/// The pixels under a stroke.
pub fn stroke(line: &[P], w: usize, h: usize) -> Vec<usize> {
    let mut mask = Pic::new(w, h);
    let line: Vec<[f32; 2]> = line.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
    match line[..] {
        [one] => canvas::dot(&mut mask, one, 1.6, [255; 4]),
        _ => canvas::line(&mut mask, &line, false, 2.4, [255; 4]),
    }
    (0..w * h).filter(|i| mask.px[*i][3] >= 128).collect()
}

/// The pixels of a closed line.
pub fn held(outline: &[P], w: usize, h: usize) -> Vec<bool> {
    let mut mask = Pic::new(w, h);
    let line: Vec<[f32; 2]> = outline.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
    canvas::fill(&mut mask, &line, [255; 4]);
    mask.px.iter().map(|c| c[3] >= 128).collect()
}

/// How deep each pixel lies, as how much is known of it: 1 inside, 0 outside,
/// between on the edge itself, whose pixels hold both colours. The thinnest
/// parts are known all the same.
fn split(deep: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (top, low) =
        (largest(deep, w, h, 1), largest(&deep.iter().map(|d| -d).collect::<Vec<_>>(), w, h, 1));
    (0..w * h)
        .map(|i| match deep[i] {
            d if d >= 1.0 || (d > 0.0 && top[i] < 1.0) => 1.0,
            d if d <= -1.0 || (d < 0.0 && low[i] < 1.0) => 0.0,
            _ => 0.5,
        })
        .collect()
}

/// Whether each pixel looks like the certain ground nearest to it.
fn ground_near(is: &Planes, known: &[f32]) -> Vec<bool> {
    let (w, h) = (is.w, is.h);
    let mut out = vec![false; w * h];
    let mut told = vec![false; w * h];
    for r in [24, 72] {
        let near = |f: &dyn Fn(usize) -> f32| {
            mean_near(
                &(0..w * h).map(|i| if known[i] == 0.0 { f(i) } else { 0.0 }).collect::<Vec<_>>(),
                w,
                h,
                r,
            )
        };
        let many = near(&|_| 1.0);
        let mean = [0, 1, 2].map(|c| near(&|i| is.px(i)[c]));
        for i in (0..w * h).filter(|i| many[*i] > 0.02) {
            if !std::mem::replace(&mut told[i], true) {
                out[i] = (0..3).all(|c| (is.px(i)[c] - mean[c][i] / many[i]).abs() < 30.0);
            }
        }
    }
    out
}

/// Which pixels of a shape that nobody spoke for (`doubt`) belong to the
/// ground after all: in the frames round this one they stay with it while the
/// thing goes its way. A spot behind it may have its very colours.
fn stays(is: &Sizes, known: &[f32], doubt: &[bool], others: &[Sizes]) -> Vec<bool> {
    /// A patch smaller than this shows no movement.
    const LEAST: usize = 16;
    let p = &is.0[0];
    let (w, h) = (p.w, p.h);
    let mut out = vec![false; w * h];
    let (own, many) = patches(doubt, w);
    let asked: Vec<usize> =
        (0..w * h).filter(|i| doubt[*i] && many[own[*i] as usize] >= LEAST).collect();
    if asked.is_empty() {
        return out;
    }
    let far =
        |a: [f32; 3], b: [f32; 3]| (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f32>().min(3000.0);
    let inside =
        |x: f32, y: f32| x >= 0.0 && y >= 0.0 && x <= w as f32 - 1.0 && y <= h as f32 - 1.0;
    for o in others {
        let [own, ground] = drifts(is, known, o, [None, None], false);
        let q = &o.0[0];
        // How badly a movement explains a place: what it holds should be
        // where it went, and what came there instead should be from here.
        let off = |d: &Drift, i: usize| -> f32 {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let (to, from) = (d.at(x, y), d.back(x, y));
            let there = if inside(x + to[0], y + to[1]) {
                far(p.px(i), q.at(x + to[0], y + to[1]))
            } else {
                0.0
            };
            let here = if inside(x - from[0], y - from[1]) {
                far(q.px(i), p.at(x - from[0], y - from[1]))
            } else {
                0.0
            };
            there.max(here)
        };
        let round = |d: &Drift, i: usize| -> f32 {
            let (x, y) = (i % w, i / w);
            let (mut sum, mut n) = (0.0, 0.0);
            for y in y.saturating_sub(2)..(y + 3).min(h) {
                for x in x.saturating_sub(2)..(x + 3).min(w) {
                    (sum, n) = (sum + off(d, y * w + x), n + 1.0);
                }
            }
            sum / n
        };
        let found = shared(asked.len(), |k| {
            let i = asked[k];
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let (a, b) = (own.at(x, y), ground.at(x, y));
            if (a[0] - b[0]).hypot(a[1] - b[1]) < 1.5 {
                return false;
            }
            let still = round(&ground, i);
            still < 350.0 && round(&own, i) > 4.0 * still + 250.0
        });
        asked.iter().zip(found).for_each(|(i, f)| out[*i] |= f);
    }
    // A plain patch shows it at its rims only; all of its colour goes along.
    let mut todo: Vec<(usize, [f32; 3])> =
        asked.iter().filter(|i| out[**i]).map(|i| (*i, p.px(*i))).collect();
    while let Some((i, like)) = todo.pop() {
        let x = i % w;
        for (ok, j) in [
            (x > 0, i.wrapping_sub(1)),
            (x + 1 < w, i + 1),
            (i >= w, i.wrapping_sub(w)),
            (i + w < w * h, i + w),
        ] {
            if ok && doubt[j] && !out[j] && (0..3).all(|c| (p.px(j)[c] - like[c]).abs() < 24.0) {
                out[j] = true;
                todo.push((j, like));
            }
        }
    }
    out
}

/// A roughly drawn shape, laid onto what it is drawn round: it may be off by
/// `band` pixels. `sure` says where it is certain, inside or outside;
/// `others` are frames round it that show what goes along with it.
pub fn keyed(
    is: &Sizes,
    on: &[bool],
    band: f32,
    sure: &[(usize, bool)],
    others: &dyn Fn() -> Vec<Sizes>,
) -> Vec<bool> {
    let p = &is.0[0];
    let found = laid(p, on, band, sure, None);
    // What it took on beyond the line, for its colours only.
    let deep = depth(on, p.w, p.h);
    let over = (0.3 * band).max(2.0);
    let doubt: Vec<bool> = (0..deep.len()).map(|i| found[i] && deep[i] < -over).collect();
    if doubt.iter().filter(|d| **d).count() * 8000 < deep.len() {
        return found;
    }
    let known: Vec<f32> = (0..deep.len())
        .map(|i| match deep[i] {
            d if d > over && found[i] => 1.0,
            d if d < -over && !found[i] => 0.0,
            _ => 0.5,
        })
        .collect();
    let ground = stays(is, &known, &doubt, &others());
    if ground.contains(&true) { laid(p, on, band, sure, Some(&ground)) } else { found }
}

/// What strokes claim, for the thing or for its ground: the pixels under them,
/// and all that hangs together with those and has their colours, as long as
/// these are much rarer on the other side.
fn claims(is: &Planes, known: &[f32], sure: &[(usize, bool)]) -> Vec<Option<bool>> {
    let (w, h) = (is.w, is.h);
    let mut out = vec![None; w * h];
    for on in [true, false] {
        let mut todo: Vec<usize> = sure.iter().filter(|s| s.1 == on).map(|s| s.0).collect();
        if todo.is_empty() {
            continue;
        }
        let other = f32::from(u8::from(!on));
        let mut both: Vec<f32> = known.iter().map(|k| if *k == other { *k } else { 0.5 }).collect();
        for i in &todo {
            (both[*i], out[*i]) = (1.0 - other, Some(on));
        }
        let told = Colours::of(is, &both).told(is);
        let like = |i: usize| if on { told[i] > 0.35 } else { told[i] < -0.35 };
        while let Some(i) = todo.pop() {
            let x = i % w;
            for (ok, j) in [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (i >= w, i.wrapping_sub(w)),
                (i + w < w * h, i + w),
            ] {
                if ok && out[j].is_none() && like(j) {
                    out[j] = Some(on);
                    todo.push(j);
                }
            }
        }
    }
    sure.iter().for_each(|(i, on)| out[*i] = Some(*on));
    out
}

fn laid(
    is: &Planes,
    on: &[bool],
    band: f32,
    sure: &[(usize, bool)],
    ground: Option<&[bool]>,
) -> Vec<bool> {
    let (w, h) = (is.w, is.h);
    let deep = depth(on, w, h);
    // A thin part is certain in its middle.
    let (top, low) = (
        largest(&deep, w, h, band as usize),
        largest(&deep.iter().map(|d| -d).collect::<Vec<_>>(), w, h, band as usize),
    );
    let mut known: Vec<f32> = (0..w * h)
        .map(|i| {
            if deep[i] > 0.0 && deep[i] >= band.min(top[i] * 0.6) {
                1.0
            } else if deep[i] < 0.0 && -deep[i] >= band.min(low[i] * 0.6) {
                0.0
            } else {
                0.5
            }
        })
        .collect();
    // What is inside but has the colours of the ground is no more certain:
    // skin between two locks, sky under an arm. It has to be open from the
    // edge on, and look like the ground right there: an eye or a shine in the
    // middle, a sleeve as light as a wall elsewhere are part of the thing.
    // Outside only near the line. What the thing's colours are says its
    // inmost part, where a rough line cannot be wrong.
    let far = 2.4 * band;
    let core = largest(&deep, w, h, far as usize);
    let pure: Vec<f32> = (0..w * h)
        .map(|i| if known[i] == 1.0 && deep[i] < far.min(core[i] * 0.7) { 0.5 } else { known[i] })
        .collect();
    let colour = Colours::of(is, &pure).told(is);
    let beside = ground_near(is, &known);
    let mut todo: Vec<usize> = (0..w * h).filter(|i| known[*i] != 1.0).collect();
    while let Some(i) = todo.pop() {
        let x = i % w;
        for (ok, j) in [
            (x > 0, i.wrapping_sub(1)),
            (x + 1 < w, i + 1),
            (i >= w, i.wrapping_sub(w)),
            (i + w < w * h, i + w),
        ] {
            if ok && known[j] == 1.0 && colour[j] < -0.4 && beside[j] {
                known[j] = 0.5;
                todo.push(j);
            }
        }
    }
    for i in (0..w * h).filter(|i| deep[*i] < 0.0 && deep[*i] > -2.5 * band && colour[*i] > 0.75) {
        known[i] = 0.5;
    }
    if let Some(g) = ground {
        known.iter_mut().zip(g).filter(|(_, g)| **g).for_each(|(k, _)| *k = 0.0);
    }
    // Round a stroke that says otherwise, all is asked again.
    const ROUND: f32 = 26.0;
    let claimed = claims(is, &known, sure);
    for on in [true, false].into_iter().filter(|on| claimed.contains(&Some(*on))) {
        let near = away(|i| claimed[i] == Some(on), w, h);
        let other = f32::from(u8::from(!on));
        known
            .iter_mut()
            .zip(near)
            .filter(|(k, d)| **k == other && *d <= ROUND)
            .for_each(|(k, _)| *k = 0.5);
    }
    claimed
        .iter()
        .zip(&mut known)
        .for_each(|(c, k)| *k = c.map_or(*k, |on| f32::from(u8::from(on))));
    let colour = if sure.is_empty() {
        colour
    } else {
        let now: Vec<f32> = (0..w * h)
            .map(|i| if claimed[i].is_some() || known[i] == 0.5 { known[i] } else { pure[i] })
            .collect();
        Colours::of(is, &now).told(is)
    };
    let zone: Vec<bool> = known.iter().map(|k| *k == 0.5).collect();
    let expected: Vec<f32> = (0..w * h)
        .map(|i| if zone[i] { (deep[i] / band).clamp(-1.0, 1.0) } else { known[i] * 2.0 - 1.0 })
        .collect();
    let one = Known {
        pic: is,
        on: &known,
        drift: [None, None],
        reach: (band * 1.6) as i32 + 3,
        pull: 40.0 / band,
        doubt: 0.0,
    };
    let [mut u, mut k, least] = told(is, &[one], &zone);
    // Nothing like it is near: its colour alone decides.
    for i in (0..w * h).filter(|i| zone[*i] && least[*i] > 1200.0) {
        (u[i], k[i]) = (colour[i], colour[i].abs() * 0.7);
    }
    settled(is, [&u, &k], &zone, &expected)
}

/// A frame in which the shape is known: what it says is true.
pub struct Key {
    pub frame: usize,
    pub on: Vec<bool>,
    is: Sizes,
    known: Vec<f32>,
    deep: Vec<f32>,
    colours: Colours,
}

impl Key {
    pub fn new(frame: usize, is: Sizes, on: Vec<bool>) -> Self {
        let p = &is.0[0];
        let deep = depth(&on, p.w, p.h);
        let mut known = split(&deep, p.w, p.h);
        let colours = Colours::of(p, &known);
        colours.doubted(p, &deep, &mut known);
        Self { colours, frame, on, known, deep, is }
    }

    /// The first step of a way that begins here.
    pub fn step(&self, keys: &[Key]) -> Step {
        let still = || Drift::still(&self.is.0[0]);
        let from =
            keys.iter().map(|k| (k.frame == self.frame).then(|| [still(), still()])).collect();
        Step { on: self.on.clone(), drift: None, from, sure: 1.0, odd: None }
    }
}

/// What is known of a shape in one frame.
#[derive(Clone)]
pub struct Step {
    pub on: Vec<bool>,
    /// How the thing and its ground moved since the frame before.
    pub drift: Option<[Drift; 2]>,
    /// How they moved since each key frame.
    from: Vec<Option<[Drift; 2]>>,
    /// How well the shape's edge is explained, 0 to 1.
    pub sure: f32,
    /// Something by the shape that was in no frame before: its middle, and how
    /// large it is as a share of the picture.
    pub odd: Option<([f32; 2], f32)>,
}

/// Follows a shape into the next frame. The frame before says most; the key
/// frames say it more surely, so mistakes do not add up. `later` gives frames
/// that come after it, to see whether something new goes along with it.
pub fn next(
    was: &Sizes,
    step: &Step,
    is: &Sizes,
    keys: &[Key],
    later: &dyn Fn() -> Vec<Sizes>,
) -> Step {
    let (a, b) = (&was.0[0], &is.0[0]);
    let (w, h) = (a.w, a.h);
    let off = |i: usize| (0..3).map(|c| (a.c[c][i] - b.c[c][i]).abs()).fold(0.0, f32::max);
    let other = (0..w * h).filter(|i| off(*i) > 6.0).count();
    if other * 20_000 < w * h {
        // The same drawing held for another frame.
        return Step { drift: None, odd: None, ..step.clone() };
    }
    let place = |i: usize| ((i % w) as f32, (i / w) as f32);
    let within = |x: f32, y: f32| x > -0.5 && y > -0.5 && x < w as f32 - 0.5 && y < h as f32 - 0.5;
    let deep = depth(&step.on, w, h);
    let mut known = split(&deep, w, h);
    keys.iter().for_each(|k| k.colours.doubted(a, &deep, &mut known));
    let guess = step.drift.as_ref();
    let [own, ground] =
        drifts(was, &known, is, [guess.map(|g| &g[0]), guess.map(|g| &g[1])], false);
    let from: Vec<[Drift; 2]> = keys
        .iter()
        .zip(&step.from)
        .map(|(k, f)| {
            let at = f.as_ref().map(|[a, b]| [a.then(&own), b.then(&ground)]);
            let at = at.as_ref();
            drifts(&k.is, &k.known, is, [at.map(|a| &a[0]), at.map(|a| &a[1])], at.is_some())
        })
        .collect();
    // Where each pixel would lie if the shape had only moved; nothing is known
    // of what came in from outside the picture, unless a key frame shows it.
    let mut expected: Vec<Option<f32>> = (0..w * h)
        .map(|i| {
            let (x, y) = place(i);
            let one = |deep: &[f32], d: &Drift| {
                let d = d.back(x, y);
                within(x - d[0], y - d[1]).then(|| between(deep, w, h, x - d[0], y - d[1]))
            };
            one(&deep, &own)
        })
        .collect();
    // How far off the picture is from what a frame says is there.
    let unlike = |p: &Planes, [own, ground]: [&Drift; 2], on: &dyn Fn(usize) -> f32| {
        let one = |i: usize| {
            let (x, y) = place(i);
            let d = if on(i) > 0.0 { own } else { ground }.back(x, y);
            if !within(x - d[0], y - d[1]) {
                return 6000.0;
            }
            let (v, u) = (p.at(x - d[0], y - d[1]), b.px(i));
            (0..3).map(|c| (v[c] - u[c]).powi(2)).sum::<f32>().min(6000.0)
        };
        mean_near(&(0..w * h).map(one).collect::<Vec<_>>(), w, h, 2)
    };
    let strange = unlike(a, [&own, &ground], &|i| expected[i].unwrap_or(0.0));
    let near = REACH as f32 + 3.0;
    let mut zone: Vec<bool> = (0..w * h)
        .map(|i| expected[i].is_none_or(|e| e.abs() <= near) || strange[i] > 700.0)
        .collect();
    // Where a key frame says otherwise, and shows it well, it is asked again.
    for (k, d) in keys.iter().zip(&from) {
        let says: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = place(i);
                let d = d[0].back(x, y);
                if within(x - d[0], y - d[1]) {
                    between(&k.deep, w, h, x - d[0], y - d[1])
                } else {
                    0.0
                }
            })
            .collect();
        let fit = unlike(&k.is.0[0], [&d[0], &d[1]], &|i| says[i]);
        for i in (0..w * h).filter(|i| says[*i].abs() > 1.5) {
            zone[i] |= fit[i] < 600.0 && expected[i].is_some_and(|e| e * says[i] < 0.0);
            if expected[i].is_none() && fit[i] < 400.0 {
                expected[i] = Some(says[i]);
            }
        }
    }
    let expected = expected;
    let mut all = vec![Known {
        pic: a,
        on: &known,
        drift: [Some(&own), Some(&ground)],
        reach: REACH,
        pull: 8.0,
        doubt: 30.0,
    }];
    for (k, d) in keys.iter().zip(&from) {
        all.push(Known {
            pic: &k.is.0[0],
            on: &k.known,
            drift: [Some(&d[0]), Some(&d[1])],
            reach: REACH,
            pull: 8.0,
            doubt: 0.0,
        });
    }
    let [mut u, mut k, least] = told(b, &all, &zone);
    // What came in from outside goes on as it is next to it, unless its colour
    // says otherwise.
    let mut beside: Vec<([f32; 1], f32)> = expected
        .iter()
        .map(|e| e.map_or(([0.0], 0.0), |e| ([(e / near).clamp(-1.0, 1.0)], 1.0)))
        .collect();
    if expected.iter().any(Option::is_none) {
        spread(&mut beside, w, h);
    }
    // Its colours say a little everywhere, and most of what there is to say
    // where nothing like it was seen before.
    let mut colour = vec![0f32; w * h];
    keys.iter().for_each(|k| {
        k.colours.told(b).iter().zip(&mut colour).for_each(|(c, o)| *o += c / keys.len() as f32)
    });
    for i in (0..w * h).filter(|i| zone[*i]) {
        let c = colour[i];
        if expected[i].is_none() && least[i] > 300.0 {
            let v = beside[i].0[0];
            (u[i], k[i]) = ((c * c.abs() + v).clamp(-1.0, 1.0), 0.4);
        } else if least[i] > 1500.0 {
            (u[i], k[i]) = (c, c.abs() * 0.6);
        } else {
            let v = 0.05 * c.abs();
            (u[i], k[i]) = ((u[i] * k[i] + c * v) / (k[i] + v + 1e-6), k[i] + v);
        }
    }
    let hoped: Vec<f32> = expected
        .iter()
        .zip(&beside)
        .map(|(e, b)| e.map_or(b.0[0].min(0.0), |e| e / near))
        .collect();
    let mut on = settled(b, [&u, &k], &zone, &hoped);
    // What it took on beyond where it should end.
    let doubt: Vec<bool> =
        (0..w * h).map(|i| on[i] && expected[i].is_some_and(|e| e < -2.5)).collect();
    if doubt.iter().filter(|d| **d).count() * 8000 >= w * h {
        let known: Vec<f32> = (0..w * h)
            .map(|i| {
                if doubt[i] || expected[i].is_none_or(|e| e.abs() < 2.0) {
                    0.5
                } else {
                    f32::from(u8::from(on[i]))
                }
            })
            .collect();
        let ground = stays(is, &known, &doubt, &later());
        if ground.contains(&true) {
            for i in (0..w * h).filter(|i| ground[*i]) {
                (zone[i], u[i], k[i]) = (true, -1.0, 1.0);
            }
            on = settled(b, [&u, &k], &zone, &hoped);
        }
    }
    tidied(&mut on, &expected, &colour, w);
    let edge: Vec<usize> =
        (0..w * h).filter(|i| expected[*i].is_some_and(|e| e.abs() <= 2.0)).collect();
    let sure = edge.iter().map(|i| k[*i]).sum::<f32>() / edge.len().max(1) as f32;
    let new: Vec<bool> = (0..w * h).map(|i| zone[i] && least[i] > 2500.0).collect();
    let odd = largest_of(&new, &depth(&on, w, h), w);
    Step {
        on,
        drift: Some([own, ground]),
        from: from.into_iter().map(Some).collect(),
        sure: sure.min(1.0),
        odd,
    }
}

/// Takes away loose pieces where the shape was not expected, and closes holes
/// where it was and nothing says that the ground shows through. Deep inside
/// none can come from one frame to the next, whatever its colour.
fn tidied(on: &mut [bool], expected: &[Option<f32>], colour: &[f32], w: usize) {
    let (own, many) = patches(on, w);
    const DEEP: f32 = 12.0;
    let mut sum = vec![[0f32; 3]; many.len()];
    let mut near = vec![f32::MAX; many.len()];
    for (i, p) in own.iter().enumerate() {
        let s = &mut sum[*p as usize];
        // How much of it was expected, its colour, and whether it is the shape.
        s[0] += f32::from(u8::from(expected[i].is_some_and(|e| (e > 0.0) == on[i])));
        s[1] += colour[i];
        s[2] = f32::from(u8::from(on[i]));
        near[*p as usize] = near[*p as usize].min(expected[i].unwrap_or(0.0));
    }
    let most = |yes: f32| {
        many.iter().zip(&sum).filter(|(_, s)| s[2] == yes).map(|(n, _)| *n).max().unwrap_or(0)
    };
    let (piece, ground) = (most(1.0), most(0.0));
    for (i, p) in own.iter().enumerate() {
        let (n, s) = (many[*p as usize], sum[*p as usize]);
        let (backed, colour) = (s[0] / n as f32, s[1] / n as f32);
        let loose = s[2] == 1.0 && n * 3 < piece && backed < 0.3;
        let hole = s[2] == 0.0
            && n * 12 < piece
            && n < ground
            && backed < 0.25
            && (colour > -0.2 || near[*p as usize] > DEEP);
        if loose || hole {
            on[i] = !on[i];
        }
    }
}

/// The middle and the share of the largest patch that touches the shape.
fn largest_of(on: &[bool], deep: &[f32], w: usize) -> Option<([f32; 2], f32)> {
    let (own, many) = patches(on, w);
    let first = (0..on.len())
        .filter(|i| on[*i] && deep[*i] > -4.0)
        .max_by_key(|i| many[own[*i] as usize])?;
    let n = many[own[first] as usize] as f32;
    let share = n / on.len() as f32;
    let mut sum = [0f32; 2];
    for i in (0..on.len()).filter(|i| own[*i] == own[first]) {
        sum = [sum[0] + (i % w) as f32, sum[1] + (i / w) as f32];
    }
    (share > 0.004).then(|| (sum.map(|v| v / n), share))
}

/// A shape's way through the frames from one key frame towards another.
#[derive(Default, Clone)]
pub struct Way(pub BTreeMap<usize, Step>);

impl Way {
    /// Goes on from the key frame numbered `at` until `to`, and stops at `until`.
    /// Says whether it is there.
    pub fn go(
        &mut self,
        get: &dyn Fn(usize) -> Sizes,
        keys: &[Key],
        at: usize,
        to: usize,
        until: Instant,
    ) -> bool {
        let start = keys[at].frame;
        let on = |f: usize| if to > start { f + 1 } else { f - 1 };
        self.0.entry(start).or_insert_with(|| keys[at].step(keys));
        let last = if to > start { self.0.keys().next_back() } else { self.0.keys().next() };
        let mut f = *last.unwrap_or(&start);
        let mut was = None;
        while f != to && (to > start) == (to > f) {
            if Instant::now() > until {
                return false;
            }
            let old = was.unwrap_or_else(|| get(f));
            let is = get(on(f));
            let later = || {
                let ahead = |k: usize| if to > start { on(f) + k } else { on(f).wrapping_sub(k) };
                [1, 3]
                    .map(ahead)
                    .into_iter()
                    .filter(|k| (start.min(to)..=start.max(to)).contains(k))
                    .map(get)
                    .collect()
            };
            let step = next(&old, &self.0[&f], &is, keys, &later);
            f = on(f);
            self.0.insert(f, step);
            was = Some(is);
        }
        true
    }
}

/// Two shapes as one: `k` of the way from the first to the second.
pub fn blended(a: &[bool], b: &[bool], w: usize, h: usize, k: f32) -> Vec<bool> {
    let (a, b) = (depth(a, w, h), depth(b, w, h));
    a.iter().zip(&b).map(|(a, b)| a * (1.0 - k) + b * k > 0.0).collect()
}

/// How deep each pixel of the full picture lies, from the small one.
pub fn enlarged(deep: &[f32], [w, h]: [usize; 2], times: usize, [fw, fh]: [usize; 2]) -> Field {
    let k = times as f32;
    let at = |v: usize| (v as f32 + 0.5) / k - 0.5;
    let one = |i: usize| between(deep, w, h, at(i % fw), at(i / fw)) * k;
    Field { w: fw, h: fh, v: (0..fw * fh).map(one).collect() }
}
