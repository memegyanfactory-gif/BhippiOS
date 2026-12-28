//! What is in a film, as far as numbers can say it: where one shot ends and
//! the next begins, how much moves in each and where the camera goes, how
//! light and how sharp it is, and which part of it is best.
//!
//! Every picture is read once, from beginning to end and at a small size.
//! That is far less work than pulling single ones out of the file again and
//! again. A long film is gone through in several parts.

use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::copy::{Cache, Strip};
use crate::picture::{Planes, fitted};
use crate::reader::{Facts, Film, Kind, look};
use crate::ticks;
use bhippi_geom::CommandError;

/// The long side of the pictures that are compared, and of those in which it
/// is measured how sharp they are.
const SMALL: u32 = 96;
const FINE: u32 = 480;
/// Movement is what differs between pictures so far apart, in seconds.
const APART: f64 = 0.1;
/// Sharpness changes slowly.
const DUE: f64 = 0.2;
/// A shot that lasts less is a flash, not a shot.
const FLASH: f64 = 0.12;
/// The best part of a shot is so long, at least and at most.
const BEST: [f64; 2] = [1.0, 4.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Study {
    pub facts: Facts,
    /// One behind the other, without gaps.
    pub shots: Vec<Shot>,
    /// It was looked at up to here, in seconds.
    pub to: f64,
}

/// What lies between two cuts. Times are in seconds of the file, everything
/// else from 0 to 1 where nothing else is said.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub from: f64,
    pub to: f64,
    /// Sharp, steady and well lit: the part to use when nothing else counts.
    pub best: [f64; 2],
    /// How good that part is, to be compared within one film.
    pub good: f64,
    /// How much changes in a tenth of a second.
    pub moves: f64,
    /// How far the camera goes to the right and down, in widths of the
    /// picture, and how many times closer it gets: 1 when it does not.
    pub camera: [f64; 3],
    /// How unsteady it is held, in widths of the picture.
    pub shake: f64,
    pub light: f64,
    pub sharp: f64,
    /// From −1, blue, to 1, red.
    pub warm: f64,
}

impl Study {
    /// Whether nothing is left to be looked at.
    pub fn is_whole(&self) -> bool {
        self.to + 0.05 >= ticks::seconds(self.facts.end)
    }

    /// Goes on with what was found from there on. Whether there is a cut
    /// between the two is known to the second part: it began a little before.
    pub fn add(&mut self, next: Study, cut: bool) {
        let mut shots = next.shots.into_iter();
        if let (Some(last), false) = (self.shots.last_mut(), cut)
            && let Some(first) = shots.next()
        {
            last.join(&first);
        }
        self.shots.extend(shots);
        self.to = next.to;
    }
}

impl Shot {
    /// The same shot goes on.
    fn join(&mut self, o: &Self) {
        let (a, b) = (self.to - self.from, o.to - o.from);
        let k = if a + b > 0.0 { b / (a + b) } else { 0.0 };
        let mix = |x: &mut f64, y: f64| *x += (y - *x) * k;
        mix(&mut self.moves, o.moves);
        mix(&mut self.shake, o.shake);
        mix(&mut self.light, o.light);
        mix(&mut self.sharp, o.sharp);
        mix(&mut self.warm, o.warm);
        for i in 0..2 {
            self.camera[i] += o.camera[i];
        }
        self.camera[2] *= o.camera[2];
        if o.good > self.good {
            (self.good, self.best) = (o.good, o.best);
        }
        self.to = o.to;
    }
}

/// What was measured in one picture.
#[derive(Debug, Clone, Copy, Default)]
struct Look {
    /// In seconds.
    at: f64,
    /// How much it differs from the one before it, from 0 to 255.
    step: f64,
    /// How much the one three later differs from the one before it: little
    /// when this is only a flash.
    over: f64,
    /// How much it differs from what was seen shortly before that: little
    /// when a flash is over.
    home: f64,
    moves: f64,
    /// The camera since the beginning.
    camera: [f64; 3],
    light: f64,
    sharp: f64,
    warm: f64,
}

/// A file from this second on, until its end or until `stop` says so. Gives
/// also whether something else begins right there.
pub fn study(
    path: &Path,
    copies: &Path,
    from: f64,
    stop: &dyn Fn() -> bool,
) -> Result<(Study, bool), CommandError> {
    let facts = look(path)?;
    let end = ticks::seconds(facts.end);
    // From beyond its end there is nothing to look at.
    if facts.kind == Kind::Sound || from > 0.0 && from >= end {
        return Ok((Study { facts, shots: Vec::new(), to: end }, false));
    }
    let size = fitted(facts.size, SMALL);
    let fine = fitted(facts.size, FINE);
    let mut eyes = Eyes::new(size);
    // From a little before: whether there is a cut at `from`.
    let back = if from > 0.0 { from - 4.5 / facts.rate.max(1.0) } else { 0.0 };
    let mut due = f64::MIN;
    let mut see = |at: i64, planes: &dyn Fn([u32; 2]) -> Result<Planes, CommandError>| {
        let at = ticks::seconds(at);
        let sharp = if at >= due {
            due = at + DUE;
            Some(planes(fine)?)
        } else {
            None
        };
        let small = match &sharp {
            Some(p) => p.small(size),
            None => planes(size)?.small(size),
        };
        eyes.see(at, &small.bgra, sharp.map(|p| sharpness(&p)));
        Ok::<(), CommandError>(())
    };
    let strip = Cache::new(copies, u64::MAX).entry(path).ok();
    let strip = strip.and_then(|e| Strip::open(&e.pictures()).ok());
    let mut whole = true;
    let begin = ticks::from_seconds(back.max(0.0));
    if let Some(strip) = strip {
        // Its editing copy: each picture can be read by itself.
        for i in strip.shown(begin)..strip.count() {
            if stop() {
                whole = false;
                break;
            }
            let Some(p) = strip.picture(i) else { continue };
            see(strip.time(i), &|size| Ok(p.to(size)))?;
        }
    } else {
        let mut film = Film::open_for(path, &|f| fitted(f.size, FINE.max(size[0])))?;
        let mut next = if begin > 0 { film.held(begin, &|| false)? } else { film.pass()? };
        while let Some((at, held)) = next {
            if stop() {
                whole = false;
                break;
            }
            // One that is damaged is passed over.
            let _ = see(at, &|size| held.with(|p| p.planes(size)));
            next = if facts.kind == Kind::Still { None } else { film.pass()? };
        }
    }
    let gap = 1.0 / facts.rate.max(1.0);
    let mut looks = eyes.done();
    let to = if whole { end } else { looks.last().map_or(from, |l| l.at + gap) };
    let cut =
        from > 0.0 && cuts(&looks).into_iter().any(|i| (looks[i].at - from).abs() < 1.6 * gap);
    looks.retain(|l| l.at > from - gap * 0.6);
    let shots = if facts.kind == Kind::Still { one(&looks, end) } else { shots(&looks, from, to) };
    Ok((Study { facts, shots, to: to.max(from) }, cut))
}

/// A still is one shot, and all of it is as good.
fn one(looks: &[Look], end: f64) -> Vec<Shot> {
    let l = looks.first().copied().unwrap_or_default();
    let camera = [0.0, 0.0, 1.0];
    let (light, sharp, warm) = (l.light, l.sharp, l.warm);
    vec![Shot {
        to: end,
        best: [0.0, end],
        good: 1.0,
        camera,
        light,
        sharp,
        warm,
        ..Shot::default()
    }]
}

// ------------------------------------------------------------ one picture

/// Looks at one picture after the other.
struct Eyes {
    /// The last few, the newest in front.
    last: VecDeque<(f64, Vec<[u8; 3]>)>,
    camera: Camera,
    looks: Vec<Look>,
}

impl Eyes {
    fn new(size: [u32; 2]) -> Self {
        let size = size.map(|n| n.max(1) as usize);
        Self { last: VecDeque::new(), camera: Camera::new(size), looks: Vec::new() }
    }

    fn see(&mut self, at: f64, bgra: &[u8], sharp: Option<f64>) {
        let own: Vec<[u8; 3]> =
            bgra.as_chunks::<4>().0.iter().map(|p| [p[2], p[1], p[0]]).collect();
        let sum = own.iter().fold([0_u64; 3], |s, p| [0, 1, 2].map(|i| s[i] + u64::from(p[i])));
        let n = own.len().max(1) as f64;
        let [r, g, b] = sum.map(|s| s as f64 / n / 255.0);
        let step = self.last.front().map_or(0.0, |(_, o)| apart(o, &own));
        // The one that is a tenth of a second old, or the oldest of them.
        let old = self.last.iter().find(|(t, _)| at - t >= APART * 0.95).or(self.last.back());
        let moves = old.map_or(0.0, |(t, o)| {
            // Films with few pictures a second are measured over longer.
            apart(o, &own) / 255.0 * (APART / (at - t).max(APART * 0.5)).min(1.0)
        });
        // Whether what came three pictures ago is still there.
        if let (Some((_, before)), Some(i)) = (self.last.get(3), self.looks.len().checked_sub(3)) {
            self.looks[i].over = apart(before, &own);
        }
        let shortly = self.last.iter().skip(1).take(3);
        let home = shortly.map(|(_, o)| apart(o, &own)).fold(f64::MAX, f64::min);
        self.camera.see(&own, step > CUT[0]);
        let light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let sharp = sharp.or(self.looks.last().map(|l| l.sharp)).unwrap_or(0.0);
        let camera = self.camera.total();
        // Until three more are seen it counts as something else.
        let over = f64::MAX;
        self.looks.push(Look { at, step, over, home, moves, camera, light, sharp, warm: r - b });
        self.last.push_front((at, own));
        self.last.truncate(8);
    }

    fn done(self) -> Vec<Look> {
        self.looks
    }
}

/// How much two pictures differ, from 0 to 255.
fn apart(a: &[[u8; 3]], b: &[[u8; 3]]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| {
            let d = [0, 1, 2].map(|i| u32::from(a[i].abs_diff(b[i])));
            u64::from(d[0] + d[1] + d[2])
        })
        .sum();
    sum as f64 / (a.len().max(1) * 3) as f64
}

/// How fine the finest things in a picture are: near 0 when it is out of
/// focus, whatever is in it and however strong its contrast.
fn sharpness(p: &Planes) -> f64 {
    let [w, h] = p.size.map(|n| n as usize);
    if w < 20 || h < 20 {
        return 0.0;
    }
    let around = |d: usize| -> u64 {
        let mut sum = 0;
        for y in 8..h - 8 {
            let row = |y: usize| &p.y[y * w + 8..(y + 1) * w - 8];
            let (up, own, down) = (row(y - d), row(y), row(y + d));
            let sides = &p.y[y * w + 8 - d..];
            for x in 0..own.len() {
                let four = u32::from(up[x])
                    + u32::from(down[x])
                    + u32::from(sides[x])
                    + u32::from(sides[x + 2 * d]);
                sum += u64::from((u32::from(own[x]) * 4).abs_diff(four));
            }
        }
        sum
    };
    let (near, far) = (around(1) as f64, around(6) as f64);
    // Noise in a flat picture is not detail.
    let n = ((w - 16) * (h - 16)) as f64;
    near / (far + n * 6.0)
}

// ------------------------------------------------------------ the camera

/// Follows where the whole picture goes, whatever moves in it.
struct Camera {
    size: [usize; 2],
    /// What the present one is compared with.
    base: Vec<f32>,
    /// From there to here: across, down, closer.
    way: [f64; 3],
    /// All before that.
    before: [f64; 3],
}

const STILL: [f64; 3] = [0.0, 0.0, 1.0];

/// One way after another.
fn after(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] * b[2]]
}

impl Camera {
    fn new(size: [usize; 2]) -> Self {
        Self { size, base: Vec::new(), way: STILL, before: STILL }
    }

    fn total(&self) -> [f64; 3] {
        after(self.before, self.way)
    }

    fn see(&mut self, own: &[[u8; 3]], cut: bool) {
        let light = |p: &[u8; 3]| {
            f32::from(p[0]) * 0.299 + f32::from(p[1]) * 0.587 + f32::from(p[2]) * 0.114
        };
        let own: Vec<f32> = own.iter().map(light).collect();
        if self.base.is_empty() || cut {
            self.before = self.total();
            (self.way, self.base) = (STILL, own);
            return;
        }
        let (way, fits) = self.follow(&own);
        let far = way[0].abs().max(way[1].abs()) > 0.12 || !(0.9..=1.12).contains(&way[2]);
        if fits {
            self.way = way;
        }
        if far || !fits {
            self.before = self.total();
            (self.way, self.base) = (STILL, own);
        }
    }

    /// The way with which what was before looks most like what is now: found
    /// in small steps from the way until now, with what moves by itself
    /// counting little. And whether they fit at all.
    fn follow(&self, own: &[f32]) -> ([f64; 3], bool) {
        let [w, h] = self.size;
        let (cx, cy) = ((w - 1) as f64 / 2.0, (h - 1) as f64 / 2.0);
        let mut way = self.way;
        let mut fits = false;
        for _ in 0..5 {
            // Three unknowns, weighed least squares.
            let mut m = [[0.0; 3]; 3];
            let mut v = [0.0; 3];
            let (mut much, mut all, mut count) = (0.0, 0.0, 0);
            for y in (1..h.saturating_sub(1)).step_by(2) {
                for x in (1..w.saturating_sub(1)).step_by(2) {
                    let (px, py) = (x as f64 - cx, y as f64 - cy);
                    let to = [
                        cx + px * way[2] + way[0] * w as f64,
                        cy + py * way[2] + way[1] * w as f64,
                    ];
                    let Some([p, gx, gy]) = at(own, w, h, to) else { continue };
                    let r = p - f64::from(self.base[y * w + x]);
                    let k = 1.0 / (1.0 + (r / 12.0).powi(2));
                    let g = [gx * w as f64, gy * w as f64, gx * px + gy * py];
                    for i in 0..3 {
                        for j in 0..3 {
                            m[i][j] += k * g[i] * g[j];
                        }
                        v[i] -= k * g[i] * r;
                    }
                    much += r.abs().min(40.0);
                    all += 1.0;
                    count += 1;
                }
            }
            if count < 40 {
                break;
            }
            fits = much / all < 16.0;
            for (i, row) in m.iter_mut().enumerate() {
                // Where there is nothing to hold on to nothing moves.
                row[i] += if i == 2 { 40.0 * all } else { 4_000.0 * all };
            }
            let Some(d) = solved(m, v) else { break };
            way = [way[0] + d[0], way[1] + d[1], way[2] + d[2]];
            if d.iter().all(|d| d.abs() < 2e-5) {
                break;
            }
        }
        (way, fits)
    }
}

/// The brightness between four pixels, and how it changes across and down.
fn at(p: &[f32], w: usize, h: usize, [x, y]: [f64; 2]) -> Option<[f64; 3]> {
    let (x0, y0) = (x.floor(), y.floor());
    if x0 < 0.0 || y0 < 0.0 || x0 + 1.0 >= w as f64 || y0 + 1.0 >= h as f64 {
        return None;
    }
    let (fx, fy) = (x - x0, y - y0);
    let i = y0 as usize * w + x0 as usize;
    let [a, b, c, d] = [p[i], p[i + 1], p[i + w], p[i + w + 1]].map(f64::from);
    let (up, down) = (a + (b - a) * fx, c + (d - c) * fx);
    let gx = (b - a) * (1.0 - fy) + (d - c) * fy;
    Some([up + (down - up) * fy, gx, down - up])
}

fn solved(mut m: [[f64; 3]; 3], mut v: [f64; 3]) -> Option<[f64; 3]> {
    for i in 0..3 {
        let p = m[i][i];
        if p.abs() < 1e-9 {
            return None;
        }
        for j in i + 1..3 {
            let k = m[j][i] / p;
            for c in i..3 {
                m[j][c] -= k * m[i][c];
            }
            v[j] -= k * v[i];
        }
    }
    for i in (0..3).rev() {
        for c in i + 1..3 {
            v[i] -= m[i][c] * v[c];
        }
        v[i] /= m[i][i];
    }
    Some(v)
}

// ------------------------------------------------------------ shots

/// Two pictures of one shot hardly ever differ so much, when they are light
/// and when they are dark…
const CUT: [f64; 2] = [11.0, 5.0];
/// …and never so much, however fast it is.
const SURE: f64 = 45.0;

/// In the dark everything differs less.
fn least(light: f64) -> f64 {
    CUT[1] + (CUT[0] - CUT[1]) * (light * 4.0).min(1.0)
}

/// Which pictures begin a new shot: they differ from the one before far more
/// than their neighbours do from theirs, and neither comes back what was
/// there before nor is it what was there already.
fn cuts(looks: &[Look]) -> Vec<usize> {
    let is = |i: usize| {
        let l = &looks[i];
        if l.step < least(l.light.max(looks[i - 1].light)) || l.over.min(l.home) < l.step * 0.5 {
            return false;
        }
        let near = i.saturating_sub(5).max(1)..(i + 6).min(looks.len());
        let others = near.filter(|n| *n != i).map(|n| looks[n].step).fold(0.0, f64::max);
        l.step > others * 2.2 || l.step > SURE && l.step > others * 0.9
    };
    let mut out: Vec<usize> = Vec::new();
    for i in 1..looks.len() {
        if is(i) && out.last().is_none_or(|o| looks[i].at - looks[*o].at >= FLASH) {
            out.push(i);
        }
    }
    out
}

fn shots(looks: &[Look], from: f64, to: f64) -> Vec<Shot> {
    let mut ends: Vec<usize> = vec![0];
    ends.extend(cuts(looks).into_iter().filter(|i| looks[*i].at > from + FLASH));
    ends.push(looks.len());
    let time = |i: usize| match i {
        0 => from,
        i if i == looks.len() => to,
        i => looks[i].at,
    };
    let all = ends.windows(2).filter(|e| e[1] > e[0]);
    all.map(|e| shot(&looks[e[0]..e[1]], time(e[0]), time(e[1]))).collect()
}

fn shot(looks: &[Look], from: f64, to: f64) -> Shot {
    let n = looks.len() as f64;
    let mean = |f: &dyn Fn(&Look) -> f64| looks.iter().map(f).sum::<f64>() / n;
    let (first, last) = (looks[0], looks[looks.len() - 1]);
    let camera = [
        // What goes to the left has been left behind by a camera that goes
        // to the right.
        first.camera[0] - last.camera[0],
        first.camera[1] - last.camera[1],
        last.camera[2] / first.camera[2].max(1e-3),
    ];
    // The first ones still know the shot before.
    let own: Vec<&Look> = looks.iter().filter(|l| l.at - from > APART).collect();
    let moves = own.iter().map(|l| l.moves).sum::<f64>() / own.len().max(1) as f64;
    let shakes = shakes(looks);
    let shake = shakes.iter().sum::<f64>() / shakes.len().max(1) as f64;
    let (best, good) = best(looks, &shakes, from, to);
    Shot {
        from,
        to,
        best,
        good,
        moves,
        camera,
        shake,
        light: mean(&|l| l.light),
        sharp: mean(&|l| l.sharp),
        warm: mean(&|l| l.warm),
    }
}

/// How far the camera is off a smooth way, at every picture.
fn shakes(looks: &[Look]) -> Vec<f64> {
    let way = |i: usize| looks[i].camera;
    let one = |i: usize| {
        if i == 0 || i + 1 >= looks.len() {
            return 0.0;
        }
        let (a, b, c) = (way(i - 1), way(i), way(i + 1));
        (0..2).map(|d| (a[d] - 2.0 * b[d] + c[d]).abs()).sum::<f64>()
    };
    (0..looks.len()).map(one).collect()
}

/// The part of a shot that is sharpest, steadiest and best lit, away from
/// its ends; and how good that is.
fn best(looks: &[Look], shakes: &[f64], from: f64, to: f64) -> ([f64; 2], f64) {
    let long = to - from;
    let sharpest = looks.iter().map(|l| l.sharp).fold(1e-6, f64::max);
    let good = |i: usize| {
        let l = &looks[i];
        let lit = (l.light * 6.0).min((1.0 - l.light) * 6.0).clamp(0.0, 1.0);
        let steady = 1.0 - (shakes[i] * 60.0).min(1.0);
        0.5 * l.sharp / sharpest + 0.3 * steady + 0.2 * lit
    };
    // What came before each, to add up any part at once.
    let mut sums = vec![0.0];
    for i in 0..looks.len() {
        sums.push(sums[i] + good(i));
    }
    let mean = |a: usize, b: usize| (sums[b] - sums[a]) / (b - a).max(1) as f64;
    if long <= BEST[0] * 1.2 {
        return ([from, to], mean(0, looks.len()));
    }
    let edge = (long * 0.06).min(0.25);
    let most = (long * 0.7).clamp(BEST[0], BEST[1]).min(long - 2.0 * edge);
    let mut found = ([from, to], f64::MIN);
    for share in [1.0, 0.8, 0.6, 0.45, 0.3] {
        let want = (most * share).max(BEST[0]);
        for (i, l) in looks.iter().enumerate().filter(|(_, l)| l.at >= from + edge) {
            if l.at + want > to - edge + 1e-6 {
                break;
            }
            let j = looks.partition_point(|o| o.at < l.at + want);
            // Rather a longer one; of equal ones the one in the middle.
            let off = ((l.at + want / 2.0) - (from + to) / 2.0).abs() / long;
            let k = mean(i, j) - (1.0 - want / most) * 0.12 - off * 0.01;
            if k > found.1 {
                found = ([l.at, l.at + want], k);
            }
        }
    }
    if found.1 == f64::MIN { ([from, to], mean(0, looks.len())) } else { found }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(n: usize, step: f64, over: f64) -> Look {
        let camera = STILL;
        let at = n as f64 / 30.0;
        Look { at, step, over, home: step, camera, light: 0.4, sharp: 0.3, ..Look::default() }
    }

    fn film(steps: &[(usize, f64, f64)], count: usize) -> Vec<Look> {
        let mut all: Vec<Look> = (0..count).map(|n| look(n, 1.0, 3.0)).collect();
        for (n, step, over) in steps {
            (all[*n].step, all[*n].over, all[*n].home) = (*step, *over, *step);
        }
        all
    }

    #[test]
    fn a_cut_is_more_than_movement_and_no_flash() {
        // A cut, a flash of light, a wild movement, a quiet cut.
        let mut all = film(&[(30, 60.0, 62.0), (50, 80.0, 4.0), (51, 80.0, 82.0)], 150);
        all[51].home = 3.0;
        (70..90).for_each(|n| all[n] = look(n, 22.0, 40.0));
        (all[120].step, all[120].over, all[120].home) = (14.0, 15.0, 14.0);
        let found = cuts(&all);
        assert_eq!(found, [30, 120], "{found:?}");
        let shots = shots(&all, 0.0, 5.0);
        let ends: Vec<[f64; 2]> = shots.iter().map(|s| [s.from, s.to]).collect();
        assert_eq!(ends, [[0.0, 1.0], [1.0, 4.0], [4.0, 5.0]]);
        // The longest one has a best part of its own, inside.
        let [a, b] = shots[1].best;
        assert!(a > 1.1 && b < 3.9 && b - a > 2.0, "{a} {b}");
    }

    #[test]
    fn the_best_part_is_sharp_and_steady() {
        let mut all = film(&[], 180);
        // Out of focus in the beginning, held badly at the end.
        all[..60].iter_mut().for_each(|l| l.sharp = 0.08);
        for (n, l) in all.iter_mut().enumerate().skip(140) {
            l.camera[0] = if n % 2 == 0 { 0.02 } else { 0.0 };
        }
        let s = &shots(&all, 0.0, 6.0)[0];
        assert!(s.best[0] > 0.9 && s.best[1] < 5.2, "{:?}", s.best);
        assert!(s.shake > 0.001, "{}", s.shake);
    }

    /// Blobs that lie still while the camera goes over them.
    fn blobs([dx, dy]: [f64; 2], closer: f64) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..54 {
            for x in 0..96 {
                let (x, y) = (f64::from(x) - 47.5, f64::from(y) - 26.5);
                let (x, y) = ((x - dx * 96.0) / closer, (y - dy * 96.0) / closer);
                let v = (x * 0.21).sin() * (y * 0.27).cos() + (x * 0.11 + y * 0.17).sin();
                let v = (110.0 + v * 50.0) as u8;
                out.extend([v, v, v, 255]);
            }
        }
        out
    }

    #[test]
    fn it_is_known_where_the_camera_goes() {
        let mut pan = Eyes::new([96, 54]);
        // A quarter of the picture to the right in two seconds: what is seen
        // goes to the left.
        for n in 0..60 {
            pan.see(
                f64::from(n) / 30.0,
                &blobs([-0.25 * f64::from(n) / 59.0, 0.0], 1.0),
                Some(0.3),
            );
        }
        let s = &shots(&pan.done(), 0.0, 2.0)[0];
        assert!((s.camera[0] - 0.25).abs() < 0.03, "{:?}", s.camera);
        assert!(s.camera[1].abs() < 0.02 && (s.camera[2] - 1.0).abs() < 0.03, "{:?}", s.camera);
        let mut push = Eyes::new([96, 54]);
        for n in 0..90 {
            push.see(
                f64::from(n) / 30.0,
                &blobs([0.0, 0.0], 1.0 + 0.2 * f64::from(n) / 89.0),
                None,
            );
        }
        let s = &shots(&push.done(), 0.0, 3.0)[0];
        assert!((s.camera[2] - 1.2).abs() < 0.04, "{:?}", s.camera);
        assert!(s.camera[0].abs() < 0.02 && s.shake < 0.002, "{s:?}");
    }

    #[test]
    fn two_parts_are_one_shot_when_nothing_ends_between_them() {
        let facts = || Facts {
            kind: Kind::Film,
            size: [96, 54],
            rate: 30.0,
            uneven: false,
            pictures: None,
            end: ticks::from_seconds(6.0),
            codec: "H.264".into(),
            bits: 8,
            sound: None,
            by: crate::reader::By::Windows,
        };
        let part = |from: f64, to: f64, good: f64| Shot {
            from,
            to,
            best: [from, to],
            good,
            moves: from,
            camera: [0.1, 0.0, 1.1],
            ..Shot::default()
        };
        let first = Study { facts: facts(), shots: vec![part(0.0, 2.0, 0.4)], to: 2.0 };
        let next = || Study {
            facts: facts(),
            shots: vec![part(2.0, 4.0, 0.9), part(4.0, 6.0, 0.5)],
            to: 6.0,
        };
        assert!(!first.is_whole());
        let mut goes_on = first.clone();
        goes_on.add(next(), false);
        assert!(goes_on.is_whole());
        assert_eq!(goes_on.shots.len(), 2);
        let s = &goes_on.shots[0];
        assert_eq!((s.from, s.to, s.best), (0.0, 4.0, [2.0, 4.0]));
        assert!((s.moves - 1.0).abs() < 1e-9 && (s.camera[2] - 1.21).abs() < 1e-9);
        let mut cut = first;
        cut.add(next(), true);
        assert_eq!(cut.shots.len(), 3);
    }
}
