//! Whether a mouth goes with the voice of its film: `motion_look`, view
//! `lips`. How far it is open in every frame, drawn or filmed, against how
//! loud the voice is then, syllable by syllable.

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::Args;
use crate::canvas::{self, resized};
use crate::chart::{ABOVE, BESIDE, BLUE, ORANGE, Plot, UNDER};
use crate::clip::Frames;
use crate::files::{png, store};
use crate::motion::{Follower, listed};
use crate::planes::shared;
use crate::voice::{self, Hill, Lower};
use crate::{Answer, Place, Problem, decode, short};

/// Ways to look at colours, as shares of red, green and blue: each of them,
/// how light, and each against another one.
const WAYS: [[f32; 3]; 7] = [
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.577, 0.577, 0.577],
    [0.707, -0.707, 0.0],
    [0.0, 0.707, -0.707],
    [0.707, 0.0, -0.707],
];
/// The colours of a picture are put in order and read at so many places.
const PLACES: usize = 200;
/// So many levels a colour may be off by the grain of a film, or by paint of
/// another day. And from `FULL` on it is simply another thing: how much of the
/// picture it takes counts, not how dark it is, or teeth would weigh nothing.
const GRAIN: f32 = 10.0;
const FULL: f32 = 30.0;
/// Frames by which the mouth may come later or earlier.
const REACH: i64 = 12;
/// Pixels along the longer side that are enough to measure with.
const LONG: f64 = 240.0;
/// From here on a mouth counts as open: a narrow one that shows its teeth is
/// at 0.1 to 0.5, a shut one below 0.05.
const OPEN: f64 = 0.12;
/// Less than this is new in the picture when nothing in it moves.
const STILL: f64 = 0.4;
/// Mouth and voice have to be so alike (`Read::worth`) before it can be said
/// when one comes after the other. In spoken shots of an anime: 0.5 to 0.6
/// where they go together, up to 0.4 where the mouth only flaps, trembles or
/// stays open.
const GOES: f64 = 0.45;
/// So many shut frames on either side say how it looks when it is shut.
const NEAR: usize = 5;

/// What is measured of a mouth's picture.
struct Look {
    /// Its colours in order, in each of the `WAYS`.
    colours: Vec<f32>,
    /// How much of it is not skin.
    beside: f64,
}

impl Look {
    fn of(p: &Pic) -> Self {
        Self { colours: colours(p), beside: beside_skin(p) }
    }
}

/// How much each row or column counts: what lies in the middle most, as hair,
/// a collar or the ground come in from the sides.
fn weights(n: usize) -> Vec<f32> {
    let off = |i: usize| ((i as f32 + 0.5) / n as f32 * 2.0 - 1.0).abs();
    (0..n).map(|i| 1.0 - 0.8 * ((off(i) - 0.5) * 2.0).clamp(0.0, 1.0)).collect()
}

/// The colours of a picture in order. Where in it something is does not matter
/// then, so a head may move.
fn colours(p: &Pic) -> Vec<f32> {
    const STEPS: usize = 512;
    // From -256 to 444, in steps of a little over one level.
    const LOW: f32 = -256.0;
    const STEP: f32 = 700.0 / STEPS as f32;
    let (across, down) = (weights(p.w), weights(p.h));
    let mut out = Vec::with_capacity(WAYS.len() * PLACES);
    for way in WAYS {
        let mut many = [0f32; STEPS];
        for (row, down) in p.px.chunks_exact(p.w.max(1)).zip(&down) {
            for (c, across) in row.iter().zip(&across) {
                let v: f32 = (0..3).map(|k| f32::from(c[k]) * way[k]).sum();
                many[(((v - LOW) / STEP) as usize).min(STEPS - 1)] += down * across;
            }
        }
        let all: f32 = many.iter().sum();
        let (mut at, mut before) = (0, 0.0);
        for k in 0..PLACES {
            let share = (k as f32 + 0.5) / PLACES as f32 * all;
            while at + 1 < STEPS && before + many[at] < share {
                before += many[at];
                at += 1;
            }
            let part = ((share - before) / many[at].max(1e-9)).clamp(0.0, 1.0);
            out.push(LOW + (at as f32 + part) * STEP);
        }
    }
    out
}

/// How much of a picture is not skin, in levels of 255 over all of it. What
/// lies along its rim, around the mouth, is taken for skin.
fn beside_skin(p: &Pic) -> f64 {
    let (w, h) = (p.w, p.h);
    let rim = |i: &usize| {
        let (x, y) = (i % w, i / w);
        x.min(y).min(w - 1 - x).min(h - 1 - y) * 12 < w.min(h)
    };
    let skin = [0, 1, 2].map(|k| {
        let mut all: Vec<u8> = (0..w * h).filter(rim).map(|i| p.px[i][k]).collect();
        all.sort_unstable();
        f32::from(all[all.len() / 2])
    });
    let (across, down) = (weights(w), weights(h));
    let (mut sum, mut all) = (0.0f64, 0.0f64);
    for (row, down) in p.px.chunks_exact(w).zip(&down) {
        for (c, across) in row.iter().zip(&across) {
            let off = |k: usize| (f32::from(c[k]) - skin[k]).abs();
            let off = off(0).max(off(1)).max(off(2));
            sum += f64::from(down * across * (off - GRAIN).clamp(0.0, FULL));
            all += f64::from(down * across);
        }
    }
    sum / all.max(1e-9)
}

/// The middle one.
fn middle(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// How loud the voice is at its loudest in this frame and the three on either
/// side: under 0.05 nobody speaks.
fn near(heard: &[f64], i: usize) -> f64 {
    heard[i.saturating_sub(3)..(i + 4).min(heard.len())].iter().copied().fold(0.0, f64::max)
}

/// The frames in which no voice is heard, nor just before or after; in order.
fn quiet(heard: &[f64]) -> Vec<usize> {
    let n = heard.len();
    let near = |i: usize| near(heard, i);
    let all: Vec<usize> = (0..n).filter(|i| near(*i) < 0.05).collect();
    if all.len() >= 3 {
        return all;
    }
    // It is never silent for long: the quietest fifth, with what is around.
    let mut by: Vec<usize> = (0..n).collect();
    by.sort_by(|a, b| near(*a).total_cmp(&near(*b)));
    by.truncate((n / 5).max(1));
    by.sort_unstable();
    by
}

/// The shut frames just before and just after this one, and how far it lies
/// between them, 0 to 1. A camera that moves in brings other things along, so
/// each frame is held against these.
fn beside_it(shut: &[usize], i: usize) -> (&[usize], &[usize], f64) {
    let next = shut.partition_point(|q| *q <= i);
    let before = &shut[next.saturating_sub(NEAR)..next];
    let after = &shut[next..(next + NEAR).min(shut.len())];
    if before.is_empty() || after.is_empty() {
        let one = if before.is_empty() { after } else { before };
        return (one, one, 0.0);
    }
    let time = |v: &[usize]| v.iter().sum::<usize>() as f64 / v.len() as f64;
    let part = (i as f64 - time(before)) / (time(after) - time(before));
    (before, after, part.clamp(0.0, 1.0))
}

/// The value under which so many of a hundred lie.
fn place(all: &[f64], percent: usize) -> f64 {
    let mut all = all.to_vec();
    all.sort_by(f64::total_cmp);
    all[(all.len() * percent / 100).min(all.len() - 1)]
}

/// These from 0 to 1, the widest at 1, and how much that is.
fn parts(new: &[f64], zero: f64) -> (Vec<f64>, f64) {
    let wide = place(new, 97) - zero;
    (new.iter().map(|v| ((v - zero) / wide.max(1e-9)).clamp(0.0, 1.0)).collect(), wide)
}

/// First guess: it is shut while nobody speaks, and open is what looks unlike
/// that.
fn unlike_quiet(all: &[Look], quiet: &[usize]) -> (Vec<f64>, f64) {
    let usual = |of: &[usize]| -> Vec<f32> {
        let middle = |place: usize| {
            let mut v: Vec<f32> = of.iter().map(|q| all[*q].colours[place]).collect();
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        };
        (0..WAYS.len() * PLACES).map(middle).collect()
    };
    let unlike = |is: &Look, usual: &[f32]| -> f64 {
        /// So many levels lighter or darker all of it is only the light.
        const LIGHT: f32 = 30.0;
        let ways = is.colours.as_chunks::<PLACES>().0.iter().zip(usual.as_chunks::<PLACES>().0);
        let off = ways.map(|(h, u)| {
            let light = (h[PLACES / 2] - u[PLACES / 2]).clamp(-LIGHT, LIGHT);
            let off = |(a, b): (&f32, &f32)| ((a - b - light).abs() - GRAIN).clamp(0.0, FULL);
            h.iter().zip(u).map(off).sum::<f32>()
        });
        f64::from(off.sum::<f32>()) / (WAYS.len() * PLACES) as f64
    };
    let shut_at =
        |new: &[f64], shut: &[usize]| middle(&mut shut.iter().map(|q| new[*q]).collect::<Vec<_>>());
    // Somebody may keep it open in a pause: only what is like most of them.
    let same = usual(quiet);
    let first: Vec<f64> = all.iter().map(|is| unlike(is, &same)).collect();
    let (first, _) = parts(&first, shut_at(&first, quiet));
    let shut: Vec<usize> = quiet.iter().copied().filter(|q| first[*q] < 0.35).collect();
    let new = |i: usize| {
        let (before, after, part) = beside_it(&shut, i);
        let both = usual(before).into_iter().zip(usual(after));
        let looks: Vec<f32> = both.map(|(b, a)| b + (a - b) * part as f32).collect();
        unlike(&all[i], &looks)
    };
    let new: Vec<f64> = (0..all.len()).map(new).collect();
    let zero = shut_at(&new, &shut);
    parts(&new, zero)
}

/// Second guess: it is shut where the least besides skin is seen, or little in
/// a frame in which nobody speaks.
fn least_beside(all: &[Look], quiet: &[usize]) -> Vec<f64> {
    let beside: Vec<f64> = all.iter().map(|l| l.beside).collect();
    let (first, _) = parts(&beside, place(&beside, 3));
    let shut = |i: &usize| first[*i] < 0.08 || first[*i] < 0.35 && quiet.contains(i);
    let shut: Vec<usize> = (0..all.len()).filter(shut).collect();
    let much = |v: &[usize]| middle(&mut v.iter().map(|q| beside[*q]).collect::<Vec<_>>());
    let new = |i: usize| {
        let (before, after, part) = beside_it(&shut, i);
        beside[i] - much(before) * (1.0 - part) - much(after) * part
    };
    parts(&(0..all.len()).map(new).collect::<Vec<_>>(), 0.0).0
}

/// How far the mouth is open in each frame, 0 to 1, by how many frames it comes
/// after the voice (below 0: before it), and how alike the two are then.
struct Read {
    open: Vec<f64>,
    lag: i64,
    alike: f64,
    /// Nothing in the picture moves.
    still: bool,
}

impl Read {
    fn new(open: Vec<f64>, heard: &[f64]) -> Self {
        let (lag, alike) = late(&open, heard);
        Self { open, lag, alike, still: false }
    }

    /// Whether this mouth goes with this voice.
    fn goes(&self) -> bool {
        worth(self.lag, self.alike) >= GOES
    }
}

/// Which frames show the mouth shut can only be guessed, in two ways. The voice
/// says which guess is right: a wrong one hardly goes with it. Where neither
/// does, the second one is likelier, as it does not lean on the voice.
fn read(all: &[Look], heard: &[f64]) -> Read {
    let quiet = quiet(heard);
    let (first, wide) = unlike_quiet(all, &quiet);
    if wide < STILL {
        return Read { open: vec![0.0; all.len()], lag: 0, alike: 0.0, still: true };
    }
    let first = Read::new(first, heard);
    let second = Read::new(least_beside(all, &quiet), heard);
    let likelier = if first.goes() { 0.0 } else { 0.2 };
    let [a, b] = [&first, &second].map(|r| worth(r.lag, r.alike));
    if b + likelier > a { second } else { first }
}

/// How alike two rows of numbers rise and fall: 1 the same, 0 not at all.
fn alike(pairs: &[(f64, f64)]) -> f64 {
    let n = pairs.len().max(1) as f64;
    let mean = |of: fn(&(f64, f64)) -> f64| pairs.iter().map(of).sum::<f64>() / n;
    let (a, b) = (mean(|p| p.0), mean(|p| p.1));
    let [mut ab, mut aa, mut bb] = [0.0; 3];
    for (x, y) in pairs {
        ab += (x - a) * (y - b);
        aa += (x - a).powi(2);
        bb += (y - b).powi(2);
    }
    if aa * bb > 0.0 { ab / (aa * bb).sqrt() } else { 0.0 }
}

/// How alike they are, less the further one comes after the other: a laugh is
/// nearly as alike one "ha" further on, and the nearer one is meant.
fn worth(lag: i64, alike: f64) -> f64 {
    alike - 0.015 * lag.abs() as f64
}

/// By how many frames what is seen comes after what is heard (below 0: before
/// it), and how alike both are then. Only while somebody speaks: a mouth that is
/// held open after the last word says nothing of that.
fn late(seen: &[f64], heard: &[f64]) -> (i64, f64) {
    let reach = REACH.min(seen.len() as i64 / 3);
    let spoken: Vec<usize> = (0..heard.len()).filter(|i| near(heard, *i) >= 0.05).collect();
    let at = |lag: i64| {
        let seen = |i: usize| seen.get(usize::try_from(i as i64 + lag).ok()?);
        let pairs = spoken.iter().filter_map(|i| Some((*seen(*i)?, heard[*i])));
        let pairs: Vec<(f64, f64)> = pairs.collect();
        // The few that are left at an edge may be alike by chance.
        if pairs.len() * 3 < spoken.len() * 2 { 0.0 } else { alike(&pairs) }
    };
    let all = (-reach..=reach).map(|lag| (lag, at(lag)));
    all.max_by(|a, b| worth(a.0, a.1).total_cmp(&worth(b.0, b.1))).unwrap_or((0, 0.0))
}

/// A syllable and the mouth that goes with it.
struct Met {
    /// When it is loudest, in frames from the first one's beginning.
    top: f64,
    /// The frame in which the mouth is widest.
    frame: usize,
    open: f64,
    /// How far it closes before it, and whether the voice does too.
    before: Option<(f64, bool)>,
}

impl Met {
    /// How many frames the mouth comes after the voice.
    fn after(&self) -> f64 {
        self.frame as f64 + 0.5 - self.top
    }
}

fn met(hills: &[Hill], seen: &[f64], heard: &[f64], fps: f64, lag: i64) -> Vec<Met> {
    let tops: Vec<f64> = hills.iter().map(|h| h.at * fps).collect();
    let last = seen.len() - 1;
    let low = |v: &[f64], a: usize, b: usize| {
        v[a.min(b)..=b.max(a).min(last)].iter().copied().fold(1.0, f64::min)
    };
    let mut out: Vec<Met> = Vec::new();
    // Whoever speaks does not shut the mouth after each syllable; where the
    // voice rests for a twelfth of a second it has the time.
    let rests = |a: usize, b: usize| {
        let long = (fps * 0.08).ceil() as usize;
        heard[a.min(b)..=b.max(a).min(last)].windows(long).any(|w| w.iter().all(|v| *v < 0.05))
    };
    for (k, top) in tops.iter().enumerate() {
        // Half way to its neighbours, there where the mouth is.
        let from = k.checked_sub(1).map_or(top - 6.0, |j| (tops[j] + top) / 2.0) + lag as f64;
        let to = tops.get(k + 1).map_or(top + 6.0, |t| (t + top) / 2.0) + lag as f64;
        let place = |v: f64| (v.max(0.0) as usize).min(last);
        let (from, to) = (place(from), place(to));
        let open = seen[from..=to].iter().copied().fold(0.0, f64::max);
        // Held open for long, the frame nearest to the loudest moment counts.
        let far = |f: &usize| (*f as f64 + 0.5 - top - lag as f64).abs();
        let widest = (from..=to).filter(|f| seen[*f] >= open - 0.06);
        let frame = widest.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(from);
        let before =
            out.last().map(|b: &Met| (low(seen, b.frame, frame), rests(place(b.top), place(*top))));
        out.push(Met { top: *top, frame, open, before });
    }
    out
}

/// Runs of frames in which the mouth is open and no voice near.
fn alone(seen: &[f64], heard: &[f64], lag: i64) -> Vec<[usize; 2]> {
    let wide = lag.unsigned_abs() as usize + 2;
    let silent = |i: usize| {
        heard[i.saturating_sub(wide)..(i + wide + 1).min(heard.len())].iter().all(|v| *v < 0.05)
    };
    let mut out: Vec<[usize; 2]> = Vec::new();
    for i in (0..seen.len()).filter(|i| seen[*i] > 0.4 && silent(*i)) {
        match out.last_mut() {
            Some(run) if run[1] + 1 == i => run[1] = i,
            _ => out.push([i, i]),
        }
    }
    out.retain(|r| r[1] > r[0]);
    out
}

/// What there is to say of it. `first`: the number of the first frame.
fn said(all: &[Met], is: &Read, runs: &[[usize; 2]], fps: f64, first: usize) -> Value {
    let begins = (first as f64 - 1.0) / fps;
    let second = |top: f64| short(begins + top / fps, 2);
    let on: Vec<&Met> = all.iter().filter(|m| m.open >= OPEN).collect();
    let mut v = json!({
        "opens_on": format!("{} of {} syllables", on.len(), all.len()),
        "alike": short(is.alike, 2),
        "each": "second in which it is loudest, frame in which the mouth is widest, how wide (0 as shut as it gets here, 1 its widest), ms it comes after that second (below 0: before)",
        "all": all.iter().map(|m| {
            json!([second(m.top), first + m.frame, short(m.open, 2), short(m.after() / fps * 1000.0, 0)])
        }).collect::<Vec<_>>(),
    });
    if !on.is_empty() && is.goes() {
        let mean = on.iter().map(|m| m.after()).sum::<f64>() / on.len() as f64;
        let ms = mean / fps * 1000.0;
        let how = format!("{} frames ({} ms)", short(mean.abs(), 1), short(ms.abs(), 0));
        v["comes"] = match mean {
            m if m.abs() < 0.5 => format!("with the voice, within {how}"),
            m if m < 0.0 => format!("{how} before the voice"),
            _ => format!("{how} after the voice"),
        }
        .into();
        v["notice"] = "People notice a mouth that comes over about 45 ms after its sound, or 125 ms before it.".into();
    }
    let shut: Vec<Value> = all.iter().filter(|m| m.open < OPEN).map(|m| second(m.top)).collect();
    if !shut.is_empty() {
        v["does_not_open_at_seconds"] = json!(shut);
    }
    let held = |m: &&Met| m.before.is_some_and(|(seen, pause)| pause && seen > 0.5);
    let held: Vec<Value> = all.iter().filter(held).map(|m| second(m.top)).collect();
    if !held.is_empty() {
        v["not_closed_before_seconds"] = json!(held);
    }
    if !runs.is_empty() {
        let run = |r: &[usize; 2]| format!("{}-{}", first + r[0], first + r[1]);
        v["open_without_a_voice_in_frames"] =
            runs.iter().take(12).map(run).collect::<Vec<_>>().join(", ").into();
    }
    v
}

/// The mouth in each frame with a bar as long as the voice is loud, and both
/// as lines under them.
fn drawn(all: &[Pic], from: usize, [seen, heard]: [&[f64]; 2], tops: &[f64], first: usize) -> Pic {
    const TALL: i32 = 8;
    let n = all.len();
    let [w, h] = [all[0].w as f64, all[0].h as f64];
    let fit = |c: usize| {
        let rows = n.div_ceil(c) as f64;
        ((1400.0 / c as f64 - 12.0) / w).min((900.0 / rows - 48.0) / h)
    };
    let columns = (1..=n).max_by(|a, b| fit(*a).total_cmp(&fit(*b))).unwrap_or(1);
    let z = fit(columns).clamp(0.02, 4.0);
    let size = [w, h].map(|v| ((v * z).round() as usize).max(1));
    let top_in = |i: usize| tops.iter().any(|t| (*t).max(0.0) as usize == i);
    let tiles: Vec<(String, Pic)> = all
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let i = from + k;
            let mut out = canvas::blank(size[0], size[1] + TALL as usize + 3, canvas::GROUND);
            let p = resized(p, [0.0, 0.0, w, h], size[0], size[1]);
            out.lay(&p, [0, 0], 1.0, Default::default());
            let (y, long) = (size[1] as i32 + 3, size[0] as f64);
            canvas::bar(&mut out, 0, y, size[0] as i32, TALL, [52, 56, 62, 255]);
            canvas::bar(&mut out, 0, y, (long * heard[i]).round() as i32, TALL, BLUE);
            let mark = if top_in(i) { "  loudest" } else { "" };
            (format!("{}{mark}", first + i), out)
        })
        .collect();
    let sheet = canvas::sheet(&tiles, columns);
    let (wide, tall) = (sheet.w.clamp(640, 1400) as i32, 110);
    let mut p = canvas::blank(wide as usize, (tall + ABOVE + UNDER) as usize, canvas::GROUND);
    let x = |i: f64| first as f64 + i;
    let plot = Plot {
        at: [BESIDE, ABOVE, wide - BESIDE - 14, tall],
        x: [x(from as f64) - 0.5, x((from + n) as f64) - 0.5],
        y: [0.0, 1.05],
        kind: Default::default(),
    };
    plot.frame(
        &mut p,
        "Blue: how loud the voice is. Orange: how far the mouth is open. Upright: each syllable at its loudest",
        true,
    );
    let shown = |t: &&f64| (from as f64..(from + n) as f64).contains(*t);
    for t in tops.iter().filter(shown) {
        plot.moment(&mut p, x(t - 0.5), "", [104, 110, 118, 255]);
    }
    for (row, colour) in [(heard, BLUE), (seen, ORANGE)] {
        let points: Vec<[f64; 2]> = (from..from + n).map(|i| [x(i as f64), row[i]]).collect();
        plot.line(&mut p, &points, 2.2, colour);
    }
    canvas::stacked(&[&sheet, &p])
}

/// How far the mouth has gone in each frame, along with what is followed, and
/// the frames in which that is not found.
fn gone(a: &Args, frames: &Frames) -> Result<(Vec<[f64; 2]>, Vec<usize>), Problem> {
    /// Pixels along its longer side that are enough to follow it.
    const ENOUGH: f64 = 48.0;
    let [w, h] = frames.size.map(|v| v as f64);
    let at = match a.numbers("track")[..] {
        [] => return Ok((vec![[0.0; 2]; frames.count], Vec::new())),
        [x, y, a, b] if a.min(b) >= 8.0 && x.min(y) >= 0.0 && x + a <= w && y + b <= h => {
            [x, y, a, b]
        }
        _ => {
            return Err(a.wrong(
                "track",
                "It needs a place inside the first frame: [left, top, width, height].",
                "Look at that frame, then give something on the face that keeps its look, such as the nose.",
            ));
        }
    };
    let k = (ENOUGH / at[2].max(at[3])).max(480.0 / w.max(h)).min(1.0);
    let small = [w, h].map(|v| ((v * k).round() as usize).max(1));
    let get = |i: usize| {
        frames.get(i).map(|p| match k < 1.0 {
            true => resized(&p, [0.0, 0.0, w, h], small[0], small[1]),
            false => p,
        })
    };
    let mut one = Follower::new(&get(0)?, at.map(|v| v * k));
    let from = one.middle();
    let (mut way, mut lost) = (vec![[0.0; 2]], Vec::new());
    for i in 1..frames.count {
        if one.step(&get(i)?, false) < 0.4 {
            lost.push(frames.first + i);
        }
        let now = one.middle();
        way.push([0, 1].map(|c| (now[c] - from[c]) / k));
    }
    Ok((way, lost))
}

pub fn look(a: &Args, place: &Place) -> Result<Answer, Problem> {
    if a.has("with") {
        let m = "view lips looks at a mouth alone, without a second row.";
        return Err(a.wrong("with", m, "Leave it out."));
    }
    let films = a.texts("files");
    if !matches!(films[..], [one] if crate::clip::is_video(one)) {
        return Err(a.wrong(
            "files",
            "view lips needs one film; single pictures have no time of their own.",
            "Write them as a film first, with `export` of draw_run or with FFmpeg.",
        ));
    }
    // Said now, not after the work.
    if let Some(save) = a.text("save") {
        place.write(save, &[".png"], a.flag("replace"))?;
    }
    let frames = Frames::timed(place, &films, a.number("from"), a.number("to"))?;
    let Some([left, top, w, h]) = a.area("area", frames.size)? else {
        return Err(a.wrong(
            "area",
            "view lips needs the place of the mouth, [left, top, width, height].",
            "Look at a frame first, then give a box in which the mouth stays in every frame, with a little skin around it. If the head moves far, give its place in the first frame and follow the nose with `track`.",
        ));
    };
    let (n, fps) = (frames.count, frames.fps.unwrap_or(24.0));
    let begins = (frames.first as f64 - 1.0) / fps;
    let ends = begins + n as f64 / fps;

    let path = place.read(a.text("sound").unwrap_or(films[0]))?;
    let mut sound = decode::open(&path, begins, Some(ends))?;
    let mut low = Lower::new(f64::from(sound.reader.rate), 16_000.0);
    sound.each(begins, Some(ends), |s| low.hear(s.iter().sum::<f32>() / s.len().max(1) as f32));
    let rate = low.rate;
    let low = low.done();
    let level = voice::levels(&low, rate);
    let hills = match level.is_empty() {
        true => Vec::new(),
        false => voice::hills(&level, &voice::pitch(&low, rate, 60.0, 900.0)),
    };
    if n < 4 || hills.is_empty() {
        return Err(a.wrong(
            "sound",
            "No syllable is heard while these frames are seen.",
            "Give another part with from and to, or the voice alone as `sound`.",
        ));
    }
    let mut heard = voice::mouth(&level, &hills, fps);
    heard.resize(n, 0.0);

    let (way, lost) = gone(a, &frames)?;
    let most = [frames.size[0] as f64 - w, frames.size[1] as f64 - h];
    let part = |i: usize| -> Result<Pic, Problem> {
        let at = |c: usize| ([left, top][c] + way[i][c]).clamp(0.0, most[c].max(0.0)).round();
        Ok(frames.get(i)?.cut(at(0) as i32, at(1) as i32, w as usize, h as usize))
    };
    let k = (LONG / w.max(h)).min(1.0);
    let small = [w, h].map(|v| ((v * k).round() as usize).max(1));
    let measured = shared(n, |i| {
        part(i).map(|p| Look::of(&resized(&p, [0.0, 0.0, w, h], small[0], small[1])))
    });
    let measured = measured.into_iter().collect::<Result<Vec<_>, _>>()?;
    let is = read(&measured, &heard);

    let mut out = Answer::default();
    out.fact("frames", format!("{} to {}", frames.first, frames.first + n - 1));
    out.fact("fps", short(fps, 3));
    if !lost.is_empty() {
        out.fact("lost_in_frames", listed(&lost));
    }
    let note = if is.still {
        "Nothing opens in this area. Either it is not the place of the mouth (a box close around it), or the mouth stays as it is all the time; the picture shows which."
    } else if !is.goes() {
        "What moves in this area hardly goes with the voice, so it cannot be said when it comes. See in the picture whether the mouth moves with the words at all, whether it stays in the area, and whether it is the one who speaks; if music or others are heard too, give the voice alone as `sound`."
    } else {
        ""
    };
    if !note.is_empty() {
        out.say("note", note);
    }
    let all = met(&hills, &is.open, &heard, fps, is.lag);
    let runs = alone(&is.open, &heard, is.lag);
    out.fact("mouth", said(&all, &is, &runs, fps, frames.first));
    if n <= 150 {
        out.fact("open", is.open.iter().map(|v| short(*v, 2)).collect::<Vec<_>>());
    }

    let many = a.whole("frames", 1, 96, 72)?.min(n);
    // Every frame counts here: a run of them from the first syllable on.
    let start = (hills[0].at * fps - 6.0).max(0.0) as usize;
    let from = start.min(n - many);
    let shown = (from..from + many).map(part).collect::<Result<Vec<_>, _>>()?;
    let tops: Vec<f64> = hills.iter().map(|h| h.at * fps).collect();
    let pic = drawn(&shown, from, [&is.open, &heard], &tops, frames.first);
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&pic)?)?;
        out.fact("saved", place.named(&path));
    }
    let which = match many == n {
        true => "Every frame".to_string(),
        false => format!(
            "Frames {} to {} (from and to choose others)",
            frames.first + from,
            frames.first + from + many - 1
        ),
    };
    out.show(
        format!("{which}, the area alone; the bar under each is as long as the voice is loud."),
        pic,
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use bhippi_draw::DrawDoc;

    use super::*;

    /// A face whose mouth is open by these amounts, while the head goes up
    /// and down and a strand of hair hangs into the picture.
    fn faces(open: &[f64]) -> Vec<Pic> {
        let amounts: Vec<String> = open.iter().map(|v| format!("{v:.2}")).collect();
        let nods: Vec<String> = (0..open.len()).map(|i| format!("0, {}", (i * 5) % 9)).collect();
        let text = format!(
            "canvas size=[160, 120] kind=vector\nlayer_add name=face\nrect at=[-40, -40] size=[240, 200] color=#ffe3cf\npath d=\"M 0 0 L 40 0 L 18 46 Z\" color=#262a3f\nlayer_add name=mouth\npath d=\"M 50 50 C 60 54 100 54 110 50 C 100 56 60 56 50 50 Z\" color=#7d1f33 stroke=#1b1626 width=3\nlayer_add name=wide\npath d=\"M 50 46 C 60 54 100 54 110 46 C 108 100 52 100 50 46 Z\" color=#7d1f33 stroke=#1b1626 width=3\npart layer=face joint=[80, 100]\npart layer=mouth joint=[80, 50] on=face\nframe_add count={} copy=0\nmorph layer=mouth to=wide amounts=[{}] step=1\nposes layer=face by=[{}] step=1",
            open.len() - 1,
            amounts.join(", "),
            nods.join(", ")
        );
        let doc = DrawDoc::from_text(&text, None).unwrap();
        (0..open.len()).map(|f| doc.frame(f, 1.0)).collect()
    }

    /// Three syllables with a pause after the second one.
    const OPENS: [f64; 24] = [
        0.0, 0.0, 0.0, 0.0, 0.3, 0.9, 1.0, 0.5, 0.1, 0.6, 0.8, 0.3, 0.0, 0.0, 0.0, 0.0, 0.4, 0.9,
        0.9, 0.4, 0.1, 0.0, 0.0, 0.0,
    ];

    #[test]
    fn a_mouth_is_measured_while_the_head_moves() {
        let mut all = faces(&OPENS);
        // Every other frame is a shade darker, as if drawn on another day.
        for p in all.iter_mut().step_by(2) {
            p.px.iter_mut().for_each(|c| (0..3).for_each(|k| c[k] = c[k].saturating_sub(6)));
        }
        let all: Vec<Look> = all.iter().map(Look::of).collect();
        let is = read(&all, &OPENS);
        assert!(!is.still && is.lag == 0, "{}", is.lag);
        let near: Vec<(f64, f64)> = is.open.iter().copied().zip(OPENS).collect();
        assert!(alike(&near) > 0.98, "{near:.2?}");
        assert!(near.iter().all(|(a, b)| (a - b).abs() < 0.16), "{near:.2?}");
    }

    /// Mouths as an anime has them: 0 shut, 1 narrow with its teeth in sight, 2
    /// wide open; the camera moves in and brings a nose along.
    fn mouths(states: &str) -> (Vec<u8>, Vec<Look>) {
        let states: Vec<u8> = states.bytes().map(|b| b - b'0').collect();
        let face = |(i, state): (usize, &u8)| {
            let mut p = canvas::blank(160, 110, [236, 208, 186, 255]);
            let grow = 1.0 + i as f64 / 160.0;
            for (k, c) in p.px.iter_mut().enumerate() {
                let [x, y] = [(k % 160) as f64 - 80.0, (k / 160) as f64 - 60.0].map(|v| v / grow);
                let mouth = |w: f64, h: f64| (x / w).powi(2) + (y / h).powi(2) < 1.0;
                // The nose comes in from above, brown as its shadow.
                if y < -58.0 + i as f64 * 0.6 && x.abs() < 7.0 {
                    *c = [150, 124, 128, 255];
                }
                match state {
                    0 if x.abs() < 26.0 && y.abs() < 1.5 => *c = [40, 30, 34, 255],
                    1 if mouth(24.0, 7.0) => *c = [226, 226, 220, 255],
                    1 if mouth(27.0, 9.5) => *c = [40, 30, 34, 255],
                    2 if mouth(33.0, 16.0) => *c = [110, 40, 44, 255],
                    2 if mouth(35.0, 18.0) => *c = [40, 30, 34, 255],
                    _ => {}
                }
            }
            Look::of(&p)
        };
        let all = states.iter().enumerate().map(face).collect();
        (states, all)
    }

    fn fits(states: &[u8], seen: &[f64]) {
        for (i, (v, state)) in seen.iter().zip(states).enumerate() {
            // How large it is here beside the last frame, as the camera moves in.
            let part = ((160 + i) as f64 / (159 + seen.len()) as f64).powi(2);
            let fits = match state {
                0 => *v < 0.08,
                1 => (OPEN..0.45).contains(v),
                _ => *v > 0.9 * part,
            };
            assert!(fits, "frame {i}, {state}: {v:.2} in {seen:.2?}");
        }
    }

    #[test]
    fn a_narrow_mouth_counts_a_little_and_a_camera_that_moves_in_does_not() {
        let (states, all) = mouths("000000011220011222110000000112211220000000");
        let mut quiet: Vec<usize> = (0..states.len()).filter(|i| states[*i] == 0).collect();
        fits(&states, &unlike_quiet(&all, &quiet).0);
        fits(&states, &least_beside(&all, &quiet));
        // One pause in which it stays open does not turn it round.
        quiet.extend([8, 9, 10]);
        quiet.sort_unstable();
        fits(&states, &unlike_quiet(&all, &quiet).0);
        fits(&states, &least_beside(&all, &quiet));
    }

    #[test]
    fn a_mouth_held_open_after_the_last_word_is_not_taken_for_a_shut_one() {
        let (states, all) = mouths("00001110121011110021000012211100012221100222222");
        let mut heard: Vec<f64> = states.iter().map(|s| f64::from(*s) / 2.0).collect();
        heard[41..].fill(0.0);
        // Nearly all that is seen while nobody speaks is an open mouth.
        assert_eq!(quiet(&heard), [0, 42, 43, 44, 45, 46]);
        let is = read(&all, &heard);
        fits(&states, &is.open);
        assert!(is.lag == 0 && is.goes(), "{} {}", is.lag, is.alike);
        assert_eq!(alone(&is.open, &heard, is.lag), [[41, 46]]);
    }

    #[test]
    fn a_mouth_that_hardly_goes_with_the_voice_is_not_turned_round() {
        // It opens once and stays so, while somebody goes on speaking.
        let (states, all) = mouths("000000000022222222222222222222222222");
        let heard: Vec<f64> = (0..states.len()).map(|i| [0.2, 0.7, 1.0, 0.6][i % 4]).collect();
        let is = read(&all, &heard);
        fits(&states, &is.open);
        assert!(!is.still && !is.goes(), "{}", is.alike);
        // A face that stays as it is says nothing, however loud the voice is.
        let still: Vec<Look> = heard.iter().map(|_| mouths("0").1.remove(0)).collect();
        let is = read(&still, &heard);
        assert!(is.still && is.open.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_mouth_that_comes_late_is_told_by_how_much() {
        for lag in [-4i64, -1, 0, 2, 5] {
            let seen: Vec<f64> = (0..24)
                .map(|i| usize::try_from(i - lag).ok().and_then(|i| OPENS.get(i)).copied())
                .map(|v| v.unwrap_or(0.0))
                .collect();
            let (found, near) = late(&seen, &OPENS);
            assert!(found == lag && near > 0.97, "{lag}: {found}, {near}");
            let hill =
                |at: f64| Hill { at, from: at - 0.1, to: at + 0.1, under: 0.0, voiced: true };
            let hills = [6.5, 10.5, 17.9].map(|f| hill(f / 24.0));
            let all = met(&hills, &seen, &OPENS, 24.0, found);
            for m in &all {
                assert!(
                    (m.after() - lag as f64).abs() < 0.95 && m.open > 0.7,
                    "{lag}: {}",
                    m.after()
                );
            }
            let rests: Vec<bool> = all.iter().filter_map(|m| m.before).map(|b| b.1).collect();
            assert_eq!(rests, [false, true], "the voice rests before the third one alone");
        }
    }

    #[test]
    fn a_mouth_that_moves_alone_is_named() {
        let mut heard = OPENS;
        heard[14..].fill(0.0);
        assert_eq!(alone(&OPENS, &heard, 0), [[17, 18]]);
        assert!(alone(&OPENS, &OPENS, 0).is_empty());
    }
}
