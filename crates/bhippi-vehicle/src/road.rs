//! What traffic, frost and repairs leave of a road. Its wide and soft things
//! (clouds, the wheels' own ways, sand along the kerbs, oil) go into the
//! pictures of the wear. What has sharp edges (cracks that break round the
//! stones, crazed places, mended ones, bands of bitumen, worn paint) is part
//! of the surface itself: the faces that have some of it get a picture of
//! their own, drawn stone for stone as the tile that lies beside them, with
//! its colour, its roughness and its relief. All of it comes from the values
//! in `wear.road` and a seed.

use std::collections::HashMap;

use crate::bake::Picture;
use crate::math::*;
use crate::skins::{self, Px, Tile};
use crate::spec::RoadWear;

type C = [f64; 3];
type P = [f64; 2];

/// Surfaces that wear like this, and which of them is paint.
pub(crate) fn paved(skin: &str) -> Option<bool> {
    match skin.split(':').next()? {
        "asphalt" | "asphalt_fine" | "asphalt_coarse" => Some(false),
        "road_paint" => Some(true),
        _ => None,
    }
}

const TAR: C = [0.0125, 0.0125, 0.0130];
const DEEP: C = [0.0085, 0.0080, 0.0075];
const SAND: C = [0.155, 0.130, 0.098];
/// How far from the middle of a lane its wheels roll.
const TRACK: f64 = 0.78;
/// One square of the table that says what is near.
const CELL: f64 = 0.10;
/// How far beside a crack one still sees it.
const HALO: f64 = 0.055;

fn add(a: P, b: P, k: f64) -> P {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
fn dist(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}
fn left(t: P) -> P {
    [t[1], -t[0]]
}
fn turned(t: P, by: f64) -> P {
    let (s, c) = by.sin_cos();
    [t[0] * c - t[1] * s, t[0] * s + t[1] * c]
}
fn mix3(a: C, b: C, t: f64) -> C {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| mix(a[i], b[i], t))
}
/// Clouds of `f` waves a metre, 0 to 1.
fn cloud(p: P, f: f64, octaves: u32, seed: f64) -> f64 {
    clouds(v(p[0] * f + seed * 3.7, p[1] * f - seed * 1.9, seed), octaves, 0)
}

/// A line seen from above, by the metres along it.
struct Way {
    p: Vec<P>,
    s: Vec<f64>,
}

impl Way {
    fn new(p: &[P]) -> Way {
        let mut s = vec![0.0];
        for w in p.windows(2) {
            s.push(s[s.len() - 1] + dist(w[0], w[1]));
        }
        Way { p: p.to_vec(), s }
    }
    fn long(&self) -> f64 {
        self.s[self.s.len() - 1]
    }
    /// Whether it comes back to where it began.
    fn ring(&self) -> bool {
        dist(self.p[0], self.p[self.p.len() - 1]) < 0.05
    }
    /// The place `s` metres along, and which way it goes there.
    fn at(&self, s: f64) -> (P, P) {
        let i = self.s.windows(2).position(|w| s <= w[1]).unwrap_or(self.s.len().max(2) - 2);
        let (a, b) = (self.p[i], self.p[i + 1]);
        let l = dist(a, b).max(1e-9);
        let t = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        (add(a, t, s - self.s[i]), t)
    }
    /// How far along the nearest place is, and how far left of it `p` lies.
    fn near(&self, p: P) -> (f64, f64) {
        let mut best = (0.0, f64::MAX);
        for (i, w) in self.p.windows(2).enumerate() {
            let l = (self.s[i + 1] - self.s[i]).max(1e-9);
            let t = [(w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l];
            let q = [p[0] - w[0][0], p[1] - w[0][1]];
            let along = (q[0] * t[0] + q[1] * t[1]).clamp(0.0, l);
            let d = dist(p, add(w[0], t, along));
            if d < best.1.abs() {
                let side = q[0] * left(t)[0] + q[1] * left(t)[1];
                best = (self.s[i] + along, if side < 0.0 { -d } else { d });
            }
        }
        best
    }
}

/// A crack: its way in steps as small as stones, how wide it stands open, and
/// how wide the band of bitumen on it is.
struct Crack {
    p: Vec<P>,
    open: Vec<f64>,
    band: Vec<f64>,
}

/// A place where wheels broke the road into small pieces.
struct Crazed {
    at: P,
    along: P,
    half: P,
    seed: f64,
}

/// A mended place.
struct Patch {
    at: P,
    along: P,
    half: P,
    /// Coarser or finer than the road.
    coarse: bool,
    tone: f64,
    lift: f64,
    seal: f64,
    seed: f64,
}

pub(crate) struct Road {
    pub w: RoadWear,
    lanes: Vec<Way>,
    /// Whether the beginning and the end of a lane lie where the next piece
    /// goes on.
    open: Vec<[bool; 2]>,
    joints: Vec<Way>,
    edges: Vec<Way>,
    cracks: Vec<Crack>,
    crazed: Vec<Crazed>,
    patches: Vec<Patch>,
    cells: HashMap<[i32; 2], Vec<(u32, u32)>>,
    seed: f64,
    /// By how much its paint is less worn, for want of room.
    shy: f64,
}

/// A way from place to place as a crack goes: crooked at every scale, round
/// each single stone at the last.
fn crooked(ways: &[P], wild: f64, dice: &mut Chance) -> Vec<P> {
    let mut p = ways.to_vec();
    for _ in 0..12 {
        let mut out = Vec::with_capacity(p.len() * 2);
        let mut more = false;
        for w in p.windows(2) {
            out.push(w[0]);
            let l = dist(w[0], w[1]);
            if l < 0.0085 {
                continue;
            }
            more = true;
            let t = [(w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l];
            // Little ways bend more than great ones, but for a hand's.
            let k = mix(wild.max(0.30 * smooth(0.06, 0.10, wild)), wild, smooth(0.02, 0.30, l));
            let off = (dice.next() + dice.next() - 1.0) * k * l;
            let along = mix(0.36, 0.64, dice.next()) * l;
            out.push(add(add(w[0], t, along), left(t), off));
        }
        out.extend(p.last());
        p = out;
        if !more {
            break;
        }
    }
    p
}

impl Road {
    /// `reach`: the lowest and the highest corner of all the asphalt there
    /// is. Ways that end at the rim of the road go on as far as it does, so
    /// that a street may be made longer without drawing them again.
    pub fn new(w: &RoadWear, reach: [P; 2]) -> Result<Road, String> {
        let all = || w.lanes.iter().chain(&w.edges).chain(&w.joints).flatten();
        let far = |d: usize, k: f64| all().map(|p| p[d] * k).fold(f64::MIN, f64::max) - 0.05;
        let rim = [0, 1].map(|d| [far(d, 1.0), far(d, -1.0)]);
        let way = |a: P, b: P| {
            let l = dist(a, b).max(1e-9);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        // Whether a way that comes from `a` leaves the piece at `b`.
        let leaves = |a: P, b: P| {
            let t = way(a, b);
            (0..2).any(|d| t[d] > 0.7 && b[d] > rim[d][0] || t[d] < -0.7 && -b[d] > rim[d][1])
        };
        let out = |a: P, b: P| -> P {
            let t = way(a, b);
            let left = |d: usize| (if t[d] > 0.0 { reach[1][d] } else { reach[0][d] }) - b[d];
            let more = (0..2).filter(|d| t[*d].abs() > 0.7).map(|d| left(d) / t[d]);
            let more = more.fold(f64::MAX, f64::min);
            if leaves(a, b) && (0.3..1e3).contains(&more) { add(b, t, more) } else { b }
        };
        let ways = |what: &str, all: &[Vec<P>]| -> Result<Vec<Way>, String> {
            all.iter()
                .map(|p| {
                    let n = p.len();
                    if n < 2 {
                        return Err(format!("wear.road: a way of {what} needs two places"));
                    }
                    let mut q = p.clone();
                    (q[0], q[n - 1]) = (out(p[1], p[0]), out(p[n - 2], p[n - 1]));
                    Ok(Way::new(&q))
                })
                .collect()
        };
        let mut r = Road {
            lanes: ways("lanes", &w.lanes)?,
            open: Vec::new(),
            joints: ways("joints", &w.joints)?,
            edges: ways("edges", &w.edges)?,
            cracks: Vec::new(),
            crazed: Vec::new(),
            patches: Vec::new(),
            cells: HashMap::new(),
            seed: (w.seed * 5.77).rem_euclid(89.0),
            shy: 0.0,
            w: w.clone(),
        };
        let ends = |p: &[P]| [leaves(p[1], p[0]), leaves(p[p.len() - 2], p[p.len() - 1])];
        r.open = r.lanes.iter().map(|l| ends(&l.p)).collect();
        let mut dice = Chance(7_919 + (w.seed.abs() * 1009.0) as u64);
        r.mend(&mut dice);
        r.craze(&mut dice);
        r.split(&mut dice);
        r.table();
        Ok(r)
    }

    /// Which cracks are near which place.
    fn table(&mut self) {
        self.cells.clear();
        for (c, crack) in self.cracks.iter().enumerate() {
            for i in 0..crack.p.len().max(1) - 1 {
                let (a, b) = (crack.p[i], crack.p[i + 1]);
                let more = HALO + crack.open[i].max(crack.band[i]) / 2.0;
                let cell = |x: f64| (x / CELL).floor() as i32;
                for x in cell(a[0].min(b[0]) - more)..=cell(a[0].max(b[0]) + more) {
                    for y in cell(a[1].min(b[1]) - more)..=cell(a[1].max(b[1]) + more) {
                        self.cells.entry([x, y]).or_default().push((c as u32, i as u32));
                    }
                }
            }
        }
    }

    /// Lets the least of it go when there is no room for all: first a tenth of
    /// the cracks, the narrowest, then a crazed place, then a mended one.
    fn less(&mut self) -> bool {
        let wide = |c: &Crack| {
            let n = c.p.len().max(1) as f64;
            c.open.iter().zip(&c.band).map(|(a, b)| a + b).sum::<f64>() / n
        };
        let some = if self.cracks.len() > 6 {
            self.cracks.sort_by(|a, b| wide(b).total_cmp(&wide(a)));
            let keep = (self.cracks.len() * 9 / 10).min(self.cracks.len() - 1);
            self.cracks.truncate(keep);
            true
        } else {
            self.crazed.pop().is_some()
                || self.patches.pop().is_some()
                || self.cracks.pop().is_some()
        };
        self.table();
        some
    }

    /// How far the paint at a place is gone, but for what its stones add.
    fn bare(&self, p: P) -> f64 {
        let worn = self.w.age * (0.55 + 1.5 * self.rolled(p));
        (cloud(p, 1.9, 5, self.seed + 21.0) - 0.5) * 2.1 + worn - 1.08 - self.shy
    }

    /// Mended places: a trench along a lane or across it, or a square.
    fn mend(&mut self, dice: &mut Chance) {
        let all: f64 = self.lanes.iter().map(Way::long).sum();
        let mut left_over = self.w.patches * all / 13.0;
        let mut tries = 0;
        while left_over > 0.0 && tries < 40 && !self.lanes.is_empty() {
            tries += 1;
            if left_over < 1.0 && dice.next() > left_over {
                break;
            }
            let lane =
                &self.lanes[(dice.next() * self.lanes.len() as f64) as usize % self.lanes.len()];
            let kind = dice.next();
            let half = match kind {
                x if x < 0.40 => [mix(0.45, 0.95, dice.next()), mix(0.32, 0.75, dice.next())],
                x if x < 0.75 => [mix(1.0, 2.4, dice.next()), mix(0.24, 0.42, dice.next())],
                _ => [mix(0.26, 0.40, dice.next()), self.w.lane * 0.5 - 0.16],
            };
            let long = lane.long();
            if long < 2.0 * half[0] + 1.4 {
                left_over -= 0.5;
                continue;
            }
            let (at, t) = lane.at(mix(half[0] + 0.7, long - half[0] - 0.7, dice.next()));
            let room = (self.w.lane / 2.0 - 0.16 - half[1]).max(0.0);
            let at = add(at, left(t), (dice.next() * 2.0 - 1.0) * room);
            let far = |q: &Patch| dist(q.at, at) > q.half[0].max(q.half[1]) + half[0].max(half[1]);
            if !self.patches.iter().all(far) {
                continue;
            }
            self.patches.push(Patch {
                at,
                along: turned(t, (dice.next() - 0.5) * 0.09),
                half,
                coarse: dice.next() < 0.35,
                tone: match dice.next() {
                    x if x < 0.86 => mix(0.62, 0.86, x / 0.86),
                    x => mix(1.08, 1.18, (x - 0.86) / 0.14),
                },
                lift: mix(-0.004, 0.005, dice.next()),
                seal: smooth(0.62, 0.95, dice.next()),
                seed: dice.next() * 60.0,
            });
            left_over -= 1.0;
        }
    }

    /// Where wheels broke it: long fields in their ways.
    fn craze(&mut self, dice: &mut Chance) {
        for k in 0..self.lanes.len() {
            let long = self.lanes[k].long();
            let many = (self.w.cracks - 0.18).max(0.0) * long / 9.0;
            for _ in 0..(many + dice.next()) as usize {
                let half = [mix(0.7, 1.9, dice.next()), mix(0.26, 0.50, dice.next())];
                if long < 2.0 * half[0] + 1.0 {
                    continue;
                }
                let s = mix(half[0] + 0.5, long - half[0] - 0.5, dice.next());
                let (at, t) = self.lanes[k].at(s);
                // Near the edge the ground is softest.
                let side = if dice.next() < 0.72 { 1.0 } else { -1.0 };
                let out = self.outward(at, t) * side;
                let at = add(at, left(t), out * TRACK * mix(0.85, 1.15, dice.next()));
                let far = |q: &Patch| dist(q.at, at) > q.half[0].max(q.half[1]) + 0.6;
                if self.patches.iter().all(far) {
                    self.crazed.push(Crazed { at, along: t, half, seed: dice.next() * 60.0 });
                }
            }
        }
    }

    /// On which side of a way that goes along `t` the nearer edge is.
    fn outward(&self, p: P, t: P) -> f64 {
        let near = |q: P| self.edges.iter().map(|e| e.near(q).1.abs()).fold(f64::MAX, f64::min);
        if near(add(p, left(t), 0.5)) <= near(add(p, left(t), -0.5)) { 1.0 } else { -1.0 }
    }

    /// Long cracks: where two strips meet, across a lane, along the wheels.
    fn split(&mut self, dice: &mut Chance) {
        let k = self.w.cracks;
        if k <= 0.0 {
            return;
        }
        let w = self.w.lane;
        let sealed = self.w.sealed;
        type Line = (Vec<P>, f64, bool, f64, [bool; 2]);
        let mut all: Vec<Line> = Vec::new();
        for j in &self.joints {
            // It opens here and there along its whole length.
            let n = (j.long() / 0.7).ceil().max(1.0) as usize;
            let p = (0..=n)
                .map(|i| {
                    let (at, t) = j.at(j.long() * i as f64 / n as f64);
                    let end = if i == 0 || i == n { 0.0 } else { 0.018 };
                    add(at, left(t), (dice.next() * 2.0 - 1.0) * end)
                })
                .collect();
            all.push((p, mix(0.0020, 0.0065, k), dice.next() < sealed * 0.4, 0.11, [false; 2]));
        }
        for lane in &self.lanes {
            let long = lane.long();
            let mut s = mix(0.7, 3.5, dice.next());
            while s < long - 0.6 {
                let (at, t) = lane.at(s);
                let n = left(t);
                if dice.next() < 0.35 + 0.65 * k {
                    // Across: from the joint to the edge, or only part of it.
                    let full = dice.next() < 0.62;
                    let (a, b) = if full {
                        (-0.5 * w - 0.04, 0.5 * w + 0.25)
                    } else if dice.next() < 0.5 {
                        (-0.5 * w - 0.04, mix(-0.1, 0.35, dice.next()) * w)
                    } else {
                        (mix(-0.35, 0.1, dice.next()) * w, 0.5 * w + 0.25)
                    };
                    let lean = (dice.next() - 0.5) * 0.5;
                    let m = 5;
                    let p = (0..=m)
                        .map(|i| {
                            let u = mix(a, b, i as f64 / m as f64);
                            let off = lean * u + (dice.next() - 0.5) * 0.30;
                            add(add(at, n, u), t, off)
                        })
                        .collect();
                    let wide = mix(0.0020, 0.0080, k * dice.next().sqrt());
                    all.push((p, wide, dice.next() < sealed, 0.20, [!full; 2]));
                } else if dice.next() < k {
                    // Along one of the wheels.
                    let run = mix(1.2, 4.0, dice.next()).min(long - s - 0.4);
                    let side = if dice.next() < 0.5 { 1.0 } else { -1.0 };
                    let m = (run / 0.6).ceil().max(2.0) as usize;
                    let p = (0..=m)
                        .map(|i| {
                            let (at, t) = lane.at(s + run * i as f64 / m as f64);
                            let off = side * (TRACK + 0.22) + (dice.next() - 0.5) * 0.24;
                            add(at, left(t), off)
                        })
                        .collect();
                    let wide = mix(0.0016, 0.0056, k * dice.next().sqrt());
                    all.push((p, wide, dice.next() < sealed * 0.7, 0.20, [true; 2]));
                }
                s += mix(1.8, 5.5, dice.next()) / (0.45 + k);
            }
        }
        for (p, wide, sealed, wild, free) in all {
            self.crack(&p, wide, sealed, wild, free, dice, 0);
        }
    }

    /// Draws one, and those that leave it.
    #[allow(clippy::too_many_arguments)]
    fn crack(
        &mut self,
        ways: &[P],
        wide: f64,
        sealed: bool,
        wild: f64,
        free: [bool; 2],
        dice: &mut Chance,
        from: u32,
    ) {
        let p = crooked(ways, wild, dice);
        let way = Way::new(&p);
        let (long, seed) = (way.long(), dice.next() * 70.0);
        let n = |s: f64, f: f64, k: f64| clouds(v(s * f, seed + k, k * 3.1), 2, 0);
        let mut open = Vec::with_capacity(p.len());
        for s in &way.s {
            let ends = [(free[0], *s), (free[1], long - *s)]
                .iter()
                .map(|(f, d)| if *f { (d / 0.45).clamp(0.0, 1.0).powf(0.7) } else { 1.0 })
                .fold(1.0, f64::min);
            // It opens and closes, and here and there a stone is gone.
            let swing = 0.12 + 2.1 * smooth(0.30, 0.78, n(*s, 5.0, 1.0)).powf(1.2);
            let shut = smooth(0.27, 0.40, n(*s, 1.3, 2.0));
            let gone = 0.010 * smooth(0.70, 0.80, n(*s, 11.0, 3.0));
            let o = (wide * swing * shut + gone * shut * (wide / 0.004).min(1.0)) * ends;
            // Under bitumen it stays shut, but not all along.
            let torn = smooth(0.60, 0.70, n(*s, 1.7, 4.0));
            open.push(if sealed { o * 0.6 * torn } else { o });
        }
        if sealed {
            // A hand led the bitumen along it, not round every stone.
            let m = (long / 0.16).ceil().max(2.0) as usize;
            let line: Vec<P> = (0..=m).map(|i| way.at(long * i as f64 / m as f64).0).collect();
            let soft: Vec<P> = (0..=m)
                .map(|i| {
                    let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(m)]);
                    if i == 0 || i == m {
                        return line[i];
                    }
                    [0, 1].map(|d| line[i][d] * 0.5 + (a[d] + b[d]) * 0.25)
                })
                .collect();
            let p = crooked(&soft, 0.05, &mut Chance((seed * 1e6) as u64));
            let w = Way::new(&p);
            let band = (w.s.iter())
                .map(|s| {
                    let b =
                        0.052 + 0.040 * (n(*s, 1.1, 5.0) - 0.5) + 0.014 * (n(*s, 9.0, 6.0) - 0.5);
                    b * smooth(-0.03, 0.05, s.min(w.long() - *s)).sqrt()
                })
                .collect();
            self.cracks.push(Crack { open: vec![0.0; p.len()], p, band });
        }
        // Others leave it at a blunt angle and stop somewhere.
        if from < 2 {
            let mut s = mix(0.25, 1.2, dice.next());
            while s < long - 0.2 {
                if dice.next() < 0.22 + 0.55 * self.w.cracks {
                    let (at, _) = way.at(s);
                    let (a, b) = (way.at((s - 0.15).max(0.0)).0, way.at((s + 0.15).min(long)).0);
                    let l = dist(a, b).max(1e-6);
                    let t = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
                    let side = if dice.next() < 0.5 { 1.0 } else { -1.0 };
                    let t = turned(t, side * mix(0.75, 1.45, dice.next()));
                    let run = mix(0.12, 0.95, dice.next().powf(1.5)) / f64::from(from + 1);
                    let bend = (dice.next() - 0.5) * 0.5;
                    let mid = add(add(at, t, run * 0.5), left(t), run * bend * 0.4);
                    let end = add(add(at, t, run), left(t), run * bend);
                    self.crack(
                        &[at, mid, end],
                        wide * mix(0.45, 0.80, dice.next()),
                        sealed && dice.next() < 0.5,
                        0.22,
                        [false, true],
                        dice,
                        from + 1,
                    );
                }
                s += mix(0.35, 1.7, dice.next()) / (0.5 + self.w.cracks);
            }
        }
        self.cracks.push(Crack { band: vec![0.0; p.len()], p, open });
    }

    /// How far `p` is from the edge of the nearest crack that stands open
    /// (less than 0: in it), how wide that is, and the same for bitumen.
    fn near(&self, p: P) -> (f64, f64, f64) {
        let mut out = (1.0f64, 0.0f64, 1.0f64);
        let cell = [(p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32];
        for (c, i) in self.cells.get(&cell).into_iter().flatten() {
            let (c, i) = (&self.cracks[*c as usize], *i as usize);
            let (a, b) = (c.p[i], c.p[i + 1]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let q = [p[0] - a[0], p[1] - a[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).max(1e-12);
            let t = ((q[0] * d[0] + q[1] * d[1]) / l).clamp(0.0, 1.0);
            let far = dist(p, add(a, d, t));
            let open = mix(c.open[i], c.open[i + 1], t);
            if open > 2e-4 && far - open / 2.0 < out.0 {
                (out.0, out.1) = (far - open / 2.0, open);
            }
            let band = mix(c.band[i], c.band[i + 1], t);
            if band > 1e-3 {
                out.2 = out.2.min(far - band / 2.0);
            }
        }
        out
    }

    /// Cracks between the pieces of a crazed place: as `near`, then how far
    /// the piece has sunk, 0 to 1.
    fn broken(&self, f: &Crazed, p: P) -> Option<(f64, f64, f64)> {
        let q = [p[0] - f.at[0], p[1] - f.at[1]];
        let n = left(f.along);
        let q = [q[0] * f.along[0] + q[1] * f.along[1], q[0] * n[0] + q[1] * n[1]];
        let r = ((q[0] / f.half[0]).powi(2) + (q[1] / f.half[1]).powi(2)).sqrt();
        if r > 1.46 {
            return None;
        }
        let r = r + (cloud(p, 2.4, 2, f.seed) - 0.5) * 0.9;
        let k = 1.0 - smooth(0.45, 1.0, r);
        if k <= 0.0 {
            return None;
        }
        // The sides of the pieces are as crooked as all cracks are.
        let mut w = q;
        for (f_, by) in [(3.6, 0.050), (11.0, 0.017), (37.0, 0.0062), (105.0, 0.0030)] {
            for (d, w) in w.iter_mut().enumerate() {
                *w += (cloud(p, f_, 1, f.seed + 11.0 + d as f64 * 5.0) - 0.5) * 2.0 * by;
            }
        }
        let grain = [0.205, 0.150];
        let c = [(w[0] / grain[0]).floor(), (w[1] / grain[1]).floor()];
        let id = |x: f64, y: f64, k: f64| {
            lattice(x as i64, y as i64, (f.seed * 16.0) as i64 + k as i64 * 101)
        };
        let mid = |dx: f64, dy: f64| {
            let (x, y) = (c[0] + dx, c[1] + dy);
            let half = if (y as i64).rem_euclid(2) == 1 { 0.5 } else { 0.0 };
            [
                (x + half + mix(0.10, 0.90, id(x, y, 1.0)) - 0.25) * grain[0],
                (y + mix(0.10, 0.90, id(x, y, 2.0))) * grain[1],
            ]
        };
        let around = || (-2..=2).flat_map(|y| (-2..=2).map(move |x| (f64::from(x), f64::from(y))));
        let own =
            around().min_by(|a, b| dist(mid(a.0, a.1), w).total_cmp(&dist(mid(b.0, b.1), w)))?;
        let m = mid(own.0, own.1);
        let me = id(c[0] + own.0, c[1] + own.1, 3.0);
        let mut best = (1.0, 0.0);
        for (x, y) in around().filter(|o| *o != own) {
            let o = mid(x, y);
            let l = dist(o, m);
            let d = ((o[0] - m[0]) * ((o[0] + m[0]) / 2.0 - w[0])
                + (o[1] - m[1]) * ((o[1] + m[1]) / 2.0 - w[1]))
                / l.max(1e-9);
            // Towards the border of the field some are still whole.
            let pair = (me * 7.7 + id(c[0] + x, c[1] + y, 3.0) * 7.7).fract();
            if pair > 0.30 + 1.0 * k {
                continue;
            }
            let swing = 0.35 + 1.3 * cloud(p, 9.0, 2, f.seed + 31.0);
            let open = mix(0.0011, 0.0062, (pair * 5.3).fract()) * swing * (0.45 + 0.75 * k);
            if d - open / 2.0 < best.0 {
                best = (d - open / 2.0, open);
            }
        }
        Some((best.0, best.1, k * smooth(0.55, 1.0, me)))
    }

    /// How far over the edge of a mended place `p` is (less than 0: on it).
    fn over(&self, q: &Patch, p: P) -> f64 {
        let d = [p[0] - q.at[0], p[1] - q.at[1]];
        let n = left(q.along);
        let u = (d[0] * q.along[0] + d[1] * q.along[1]).abs() - q.half[0];
        let w = (d[0] * n[0] + d[1] * n[1]).abs() - q.half[1];
        let round = 0.07;
        let (a, b) = ((u + round).max(0.0), (w + round).max(0.0));
        (a * a + b * b).sqrt() + (u + round).max(w + round).min(0.0) - round
    }

    /// Where a lane ends inside a crossing its wheels part: 0 at such an end.
    /// In a ring everybody drives a little otherwise: half.
    fn goes_on(&self, lane: usize, s: f64) -> f64 {
        if self.lanes[lane].ring() {
            return 0.5;
        }
        let [a, b] = self.open[lane];
        let one = |open: bool, d: f64| if open { 1.0 } else { smooth(0.0, 2.2, d) };
        one(a, s) * one(b, self.lanes[lane].long() - s)
    }

    /// 0 where a lane leaves the piece, 1 from two metres before it: there
    /// the wheels go where they go in the next piece.
    fn within(&self, lane: usize, s: f64) -> f64 {
        let l = &self.lanes[lane];
        let [a, b] = self.open[lane].map(|o| o && !l.ring());
        let one = |open: bool, d: f64| if open { smooth(0.0, 2.0, d) } else { 1.0 };
        one(a, s).min(one(b, l.long() - s))
    }

    /// The nearest wheel's way: how much a place is in it, 0 to 1.
    fn rolled(&self, p: P) -> f64 {
        let mut most = 0.0f64;
        for (k, lane) in self.lanes.iter().enumerate() {
            let (s, off) = lane.near(p);
            if off.abs() > self.w.lane * 0.62 {
                continue;
            }
            let (there, within) = (self.goes_on(k, s), self.within(k, s));
            // By the place, not by the way, so that a ring closes.
            let far = if lane.ring() { 1.1 } else { 0.34 };
            for side in [-1.0, 1.0] {
                let own = self.seed + k as f64 * 5.0 + side;
                let sway = (clouds(v(p[0] * 0.22, p[1] * 0.22, own), 2, 0) - 0.5) * far * within;
                let g = (-((off - side * TRACK - sway) / 0.25).powi(2)).exp();
                let some = 0.55 + 0.8 * clouds(v(p[0] * 0.55, p[1] * 0.55, own + 4.0), 3, 0);
                most = most.max(g * there * mix(0.9, some.min(1.0), within));
            }
        }
        most
    }

    /// The wide and soft of it: what the colour of a place is multiplied by.
    pub fn tone(&self, p: P, paint: bool) -> C {
        let (age, dirt, s) = (self.w.age, self.w.dirt, self.seed);
        // At its ends every piece is alike, so that the next one goes on.
        let mut end = 1.0f64;
        for (l, open) in self.lanes.iter().zip(&self.open) {
            for (k, (at, t)) in [l.at(0.0), l.at(l.long())].into_iter().enumerate() {
                if !open[k] {
                    continue;
                }
                let t = if k == 0 { t } else { [-t[0], -t[1]] };
                let inside = (p[0] - at[0]) * t[0] + (p[1] - at[1]) * t[1];
                let beside = ((p[0] - at[0]) * t[1] - (p[1] - at[1]) * t[0]).abs();
                if beside < self.w.lane * 1.6 {
                    end = end.min(smooth(0.0, 1.6, inside));
                }
            }
        }
        let mut k = 1.0
            + age
                * end
                * (0.66 * (cloud(p, 0.21, 3, s + 1.0) - 0.5)
                    + 0.60 * (cloud(p, 0.85, 4, s + 2.0) - 0.5)
                    + 0.36 * (cloud(p, 3.7, 4, s + 3.0) - 0.5));
        // Water stood here for a while.
        let wet = smooth(0.60, 0.68, cloud(p, 0.62, 5, s + 5.0));
        k *= 1.0 - 0.17 * age * wet * end;
        // Each strip was laid on a day of its own.
        for (i, l) in self.lanes.iter().enumerate() {
            let (along, off) = l.near(p);
            let off = off.abs() - self.w.lane / 2.0;
            let own = (lattice(i as i64, (s * 9.0) as i64, 7) - 0.5) * self.goes_on(i, along);
            k *= 1.0 + (0.03 + 0.21 * age) * own * end * (1.0 - smooth(-0.03, 0.01, off));
        }
        let mut tint = [1.0; 3];
        let rolled = self.rolled(p);
        k *= 1.0 - (0.07 + 0.20 * age) * rolled;
        // Between the wheels everything drips.
        for (i, l) in self.lanes.iter().enumerate() {
            let (s_, off) = l.near(p);
            let some = clouds(v(s_ * 0.8, s, 3.0), 3, 0);
            let g = (-(off / 0.27).powi(2)).exp() * smooth(0.30, 0.70, some) * self.goes_on(i, s_);
            k *= 1.0 - 0.24 * age * g;
            let c = [(p[0] * 5.0).floor(), (p[1] * 5.0).floor()];
            let h = |n: i64| lattice(c[0] as i64, c[1] as i64, (s * 16.0) as i64 + n);
            if off.abs() < 0.42 && h(1) < 0.16 * age {
                let at =
                    [(c[0] + mix(0.25, 0.75, h(2))) / 5.0, (c[1] + mix(0.25, 0.75, h(3))) / 5.0];
                let r = mix(0.010, 0.034, h(4) * h(5));
                let d = dist(p, at) + (cloud(p, 40.0, 2, s) - 0.5) * r * 0.9;
                k *= 1.0 - 0.42 * (1.0 - smooth(r * 0.45, r, d)) * h(6).max(0.3);
            }
        }
        // Sand and dust lie where no wheel comes: along the kerbs.
        let far = self.edges.iter().map(|e| e.near(p).1.abs()).fold(9.0, f64::min);
        let heap = cloud(p, 5.0, 4, s + 8.0);
        let strip =
            (-far / 0.20).exp() * smooth(0.28, 0.62, heap + 0.25 * (1.0 - far / 0.5).max(0.0));
        let film = 0.42 * (-far / 0.95).exp() * smooth(0.35, 0.70, cloud(p, 1.3, 4, s + 9.0));
        let sand = (dirt * (strip + film) * (1.0 - rolled)).clamp(0.0, 1.0);
        for (t, c) in tint.iter_mut().zip([1.16, 1.09, 0.97]) {
            *t = mix(*t, c / k.max(0.5), sand);
        }
        // Dirt creeps out of the cracks.
        let near = self.near(p);
        let halo = (-(near.0.max(0.0)) / 0.018).exp() * smooth(0.0008, 0.004, near.1);
        k *= 1.0 - 0.13 * halo;
        if paint {
            // Tyres leave rubber on it.
            k *= 1.0 - 0.30 * age * rolled;
        }
        tint.map(|t| (t * k).clamp(0.02, 1.25))
    }

    /// Whether some of a square has more than its tile shows.
    fn wanted(&self, lo: P, hi: P, paint: bool) -> bool {
        if paint && self.w.age > 0.0 {
            let at = |d: usize, i: u32| mix(lo[d], hi[d], f64::from(i) / 6.0);
            if (0..49).any(|i| self.bare([at(0, i % 7), at(1, i / 7)]) > -1.25) {
                return true;
            }
        }
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let r = dist(lo, hi) / 2.0;
        if self.patches.iter().any(|q| self.over(q, mid) < r + 0.08) {
            return true;
        }
        let cell = |x: f64| (x / CELL).floor() as i32;
        for x in cell(lo[0])..=cell(hi[0]) {
            for y in cell(lo[1])..=cell(hi[1]) {
                for (c, i) in self.cells.get(&[x, y]).into_iter().flatten() {
                    let (c, i) = (&self.cracks[*c as usize], *i as usize);
                    let w = c.open[i].max(c.band[i]);
                    let m = w / 2.0 + 0.012;
                    let q = c.p[i];
                    if w > 4e-4 && (0..2).all(|d| q[d] > lo[d] - m && q[d] < hi[d] + m) {
                        return true;
                    }
                }
            }
        }
        self.crazed.iter().any(|f| {
            // Only where one of its cracks goes through.
            (0..=6).any(|i| {
                (0..=6).any(|j| {
                    let p = [
                        mix(lo[0], hi[0], f64::from(i) / 6.0),
                        mix(lo[1], hi[1], f64::from(j) / 6.0),
                    ];
                    self.broken(f, p).is_some_and(|b| b.0 < 0.05 || b.2 > 0.0)
                })
            })
        })
    }

    /// What is at `p`, where the tile has `was`. `others` are the finer and
    /// the coarser asphalt; `below` is what lies under paint.
    fn on(&self, p: P, was: Px, others: [Px; 2], below: Option<Px>) -> Px {
        let mut o = was;
        let s = self.seed;
        if let Some(b) = below {
            // Paint: gone first where wheels roll and where it cracks.
            let x =
                (b.h - 0.0016) / 0.0026 + (cloud(p, 60.0, 2, s + 23.0) - 0.5) * 1.1 + self.bare(p);
            let bare = smooth(0.0, 0.18, x);
            o.c = mix3(o.c, b.c, bare);
            o.h = mix(o.h, b.h, bare);
            o.r = mix(o.r, b.r, bare);
        }
        // How far a stone's middle lies from here: cracks go round stones.
        let stone = [p[0] + o.to[0], p[1] - o.to[1]];
        let whole = |f: &dyn Fn(P) -> f64| 0.42 * f(p) + 0.58 * f(stone);
        let mut mended = 1.0f64;
        for q in &self.patches {
            if self.over(q, p) > 0.12 {
                continue;
            }
            // Cut by hand and broken since: no side is straight for long.
            let torn = 0.050 * (cloud(p, 1.7, 2, q.seed + 2.0) - 0.5)
                + 0.026 * (cloud(p, 9.0, 3, q.seed) - 0.5)
                + 0.012 * (cloud(p, 62.0, 2, q.seed) - 0.5);
            let e = 0.5 * (self.over(q, p) + self.over(q, stone)) + torn;
            let on = 1.0 - smooth(-0.0012, 0.0012, e);
            mended = mended.min(e);
            if below.is_some() {
                continue;
            }
            if on > 0.0 {
                let new = others[usize::from(q.coarse)];
                let mild = 1.0 + 0.22 * (cloud(p, 1.9, 4, q.seed + 3.0) - 0.5);
                o.c = mix3(o.c, new.c.map(|c| c * q.tone * mild), on);
                o.r = mix(o.r, new.r, on);
                o.h = mix(o.h, new.h, on);
                o.to = if on > 0.5 { new.to } else { o.to };
            }
            // It was rolled in a little too high, or it sank.
            o.h += q.lift * (1.0 - smooth(-0.030, 0.0, e));
            let gap =
                (-(e / 0.0035).powi(2)).exp() * smooth(0.30, 0.62, cloud(p, 2.1, 3, q.seed + 4.0));
            o.h -= 0.0045 * gap;
            o.c = mix3(o.c, DEEP, 0.75 * gap);
            // Its joint was painted with bitumen by hand; much is worn off.
            let wide = q.seal * 0.030 * (0.25 + 1.2 * cloud(p, 2.6, 3, q.seed + 5.0));
            let edge = (e + 0.006 * (cloud(p, 3.1, 2, q.seed + 7.0) - 0.5)).abs() - wide / 2.0;
            let edge = edge + 0.010 * (cloud(p, 26.0, 3, q.seed + 9.0) - 0.5);
            let there = smooth(0.44, 0.60, cloud(p, 1.15, 3, q.seed + 13.0));
            if q.seal > 0.0 {
                self.tar(&mut o, p, edge + (1.0 - there) * 0.03);
            }
        }
        if mended < 0.004 {
            return o;
        }
        for f in &self.crazed {
            let Some((_, _, sunk)) = self.broken(f, p) else { continue };
            let n = 0.9 * self.broken(f, stone).map_or(0.05, |b| b.0);
            let (d, open, _) = self.broken(f, p).unwrap_or((1.0, 0.0, 0.0));
            o.h -= 0.0030 * sunk;
            o.c = o.c.map(|c| c * (1.0 - 0.10 * sunk));
            self.gape(&mut o, p, 0.55 * d + 0.45 * n, open);
        }
        let here = self.near(p);
        if here.2 < 0.03 {
            let e = whole(&|q| self.near(q).2) * 0.35 + here.2 * 0.65;
            self.tar(&mut o, p, e + 0.008 * (cloud(p, 30.0, 3, s + 15.0) - 0.5));
        }
        if here.0 < 0.03 {
            self.gape(&mut o, p, whole(&|q| self.near(q).0), here.1);
        }
        o
    }

    /// A crack at `d` metres beyond its edge that stands `open`.
    fn gape(&self, o: &mut Px, p: P, d: f64, open: f64) {
        let full = (open / 0.0013).clamp(0.0, 1.0);
        let on = (1.0 - smooth(-0.0009, 0.0009, d)) * full;
        // The rim is rounded and holds dirt.
        let rim = (-(d.max(0.0)) / 0.0045).exp() * full;
        o.h -= 0.0014 * rim;
        o.c = o.c.map(|c| c * (1.0 - 0.30 * rim));
        if on <= 0.0 {
            return;
        }
        // Sand has filled some of it.
        let full = self.w.dirt * smooth(0.50, 0.62, cloud(p, 3.3, 4, self.seed + 17.0));
        let c = mix3(DEEP, SAND, full * 0.62);
        o.c = mix3(o.c, c, on * 0.96);
        o.h -= on * mix((0.006 + open * 0.8).min(0.014), 0.0035, full);
        o.r = mix(o.r, 0.95, on);
    }

    /// Bitumen that was poured on it; `d` metres beyond its edge.
    fn tar(&self, o: &mut Px, p: P, d: f64) {
        let on = 1.0 - smooth(-0.0016, 0.0010, d);
        if on <= 0.0 {
            return;
        }
        // The stones below still show a little, and dust lies on it.
        let old = cloud(p, 7.0, 4, self.seed + 27.0);
        let grey = 0.35 + 0.65 * smooth(0.35, 0.70, old);
        let through = smooth(0.0022, 0.0036, o.h) * 0.45 * smooth(0.42, 0.62, old);
        let c = mix3(TAR, mix3(TAR, SAND, 0.16), grey * self.w.dirt.max(0.3));
        let on = on * (1.0 - through);
        o.c = mix3(o.c, c, on * 0.97);
        o.h = mix(o.h, o.h * 0.30 + 0.0012 + 0.0016 * smooth(0.0, -0.008, d), on);
        o.r = mix(o.r, 0.34 + 0.30 * grey, on);
    }
}

/// A face of the road that may get a picture of its own: which of the tiles
/// lies there, and its corners seen from above in metres (x, -z).
pub(crate) struct Face {
    pub tile: usize,
    pub lo: P,
    pub hi: P,
}

/// One of the materials that are asphalt or paint.
pub(crate) struct Lies {
    pub skin: &'static str,
    pub a: [f32; 3],
    pub b: Option<[f32; 3]>,
    pub paint: bool,
}

pub(crate) struct Drawn {
    pub color: Vec<u8>,
    pub rough: Vec<u8>,
    pub normal: Vec<u8>,
    /// For each face, if it has a picture: what its place in metres times the
    /// first number and plus the other two is in the picture.
    pub at: Vec<Option<[f64; 3]>>,
}

/// Places round a face that belong to it too, so that smaller copies of the
/// picture stay clean.
const ROUND: i64 = 5;

impl Road {
    /// Draws the pictures of the faces that need one, no larger than `most`.
    pub fn draw(
        &mut self,
        faces: &[Face],
        lies: &[Lies],
        most: usize,
    ) -> Result<Option<Drawn>, String> {
        let step = Tile::of_road(most);
        let want = loop {
            let want: Vec<usize> = (0..faces.len())
                .filter(|i| {
                    let f = &faces[*i];
                    // Seen from above x and z, not -z.
                    self.wanted([f.lo[0], -f.hi[1]], [f.hi[0], -f.lo[1]], lies[f.tile].paint)
                })
                .collect();
            let area = |only: bool| -> f64 {
                (want.iter())
                    .map(|i| &faces[*i])
                    .filter(|f| !only || lies[f.tile].paint)
                    .map(|f| {
                        let long =
                            |d: usize| ((f.hi[d] - f.lo[d]) / step).ceil() + 2.0 * ROUND as f64;
                        (long(0) + 1.0) * (long(1) + 1.0)
                    })
                    .sum()
            };
            // Rows of them never fill it whole.
            let room = 0.93 * (most * most) as f64;
            if area(false) < room {
                break want;
            }
            if area(true) > 0.40 * room && self.shy < 3.0 {
                self.shy += 0.08;
            } else if !self.less() {
                break want;
            }
        };
        if want.is_empty() {
            return Ok(None);
        }
        let tiles: Vec<Tile> =
            (lies.iter()).map(|l| Tile::new(l.skin, l.a, l.b, most)).collect::<Result<_, _>>()?;
        // What a mended place is made of, in the road's own colour.
        let own = lies.iter().find(|l| !l.paint).map_or([0.15; 3], |l| l.a);
        let mended = !self.patches.is_empty();
        let other = |name: &str| Tile::new(name, own, None, if mended { most } else { 64 });
        let others = [other("asphalt_fine")?, other("asphalt_coarse")?];
        let below =
            Tile::new("asphalt", own, None, if lies.iter().any(|l| l.paint) { most } else { 64 })?;
        // Rows of places, the highest first.
        struct Spot {
            face: usize,
            from: [i64; 2],
            size: [usize; 2],
            at: [usize; 2],
        }
        let mut all: Vec<Spot> = want
            .iter()
            .map(|i| {
                let f = &faces[*i];
                let from = f.lo.map(|c| (c / step).floor() as i64 - ROUND);
                let to = f.hi.map(|c| (c / step).ceil() as i64 + ROUND);
                let size = [0, 1].map(|d| (to[d] - from[d]) as usize);
                Spot { face: *i, from, size, at: [0; 2] }
            })
            .collect();
        all.sort_by_key(|s| std::cmp::Reverse((s.size[1], s.size[0])));
        let mut size = 512;
        let fits = loop {
            let (mut x, mut y, mut high) = (0, 0, 0);
            let mut n = 0;
            for s in &mut all {
                if x + s.size[0] > size {
                    (x, y, high) = (0, y + high, 0);
                }
                if y + s.size[1] > size {
                    break;
                }
                s.at = [x, y];
                x += s.size[0];
                high = high.max(s.size[1]);
                n += 1;
            }
            if n == all.len() || size >= most {
                break n;
            }
            size = (size + 512).min(most);
        };
        all.truncate(fits);
        // Each on its own, several at a time.
        type Three = Vec<[[f32; 4]; 3]>;
        let done: Vec<std::sync::Mutex<Three>> = all.iter().map(|_| Default::default()).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(s) = all.get(k) else { return };
                        let tile = faces[s.face].tile;
                        let (w, h) = (s.size[0] + 2, s.size[1] + 2);
                        let mut px = Vec::with_capacity(w * h);
                        for y in 0..h as i64 {
                            for x in 0..w as i64 {
                                let (i, j) = (s.from[0] + x - 1, s.from[1] + y - 1);
                                let p = [(i as f64 + 0.5) * step, -(j as f64 + 0.5) * step];
                                let paint = lies[tile].paint.then(|| below.at(i, j));
                                let two = [others[0].at(i, j), others[1].at(i, j)];
                                px.push(self.on(p, tiles[tile].at(i, j), two, paint));
                            }
                        }
                        let mut out: Three = Vec::with_capacity(s.size[0] * s.size[1]);
                        for y in 1..h - 1 {
                            for x in 1..w - 1 {
                                let at = |x: usize, y: usize| px[y * w + x].h;
                                let dx = (at(x + 1, y) - at(x - 1, y)) / (2.0 * step);
                                let dy = (at(x, y + 1) - at(x, y - 1)) / (2.0 * step);
                                let o = &px[y * w + x];
                                let [r, g, b] = o.c.map(|c| c.clamp(0.0, 1.0) as f32);
                                out.push([
                                    [r, g, b, 1.0],
                                    [1.0, o.r.clamp(0.03, 1.0) as f32, 0.0, 1.0],
                                    skins::leaning(dx, dy),
                                ]);
                            }
                        }
                        if let Ok(mut d) = done[k].lock() {
                            *d = out;
                        }
                    }
                });
            }
        });
        drop((tiles, others, below));
        let mut color = Picture::new(size);
        let mut rough = Picture::new(size);
        let mut normal = Picture::new(size);
        let mut at = vec![None; faces.len()];
        for (s, d) in all.iter().zip(&done) {
            let d = std::mem::take(&mut *d.lock().map_err(|_| "a picture of the road failed")?);
            for (i, o) in d.iter().enumerate() {
                let to = (s.at[1] + i / s.size[0]) * size + s.at[0] + i % s.size[0];
                (color.px[to], rough.px[to], normal.px[to]) = (o[0], o[1], o[2]);
            }
            let n = size as f64;
            let off = |d: usize| (s.at[d] as f64 - s.from[d] as f64) / n;
            at[s.face] = Some([1.0 / (step * n), off(0), off(1)]);
        }
        let grey = own.map(|c| c * 0.9);
        color.spread(1, grey);
        rough.spread(1, [1.0, 0.85, 0.0]);
        normal.spread(1, [0.5, 0.5, 1.0]);
        Ok(Some(Drawn {
            color: color.jpeg(true, 76)?,
            rough: rough.half().jpeg(false, 82)?,
            normal: normal.jpeg(false, 74)?,
            at,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn street(change: impl Fn(&mut RoadWear)) -> Road {
        let mut w = RoadWear {
            lanes: vec![vec![[1.5, 10.0], [1.5, -10.0]], vec![[-1.5, -10.0], [-1.5, 10.0]]],
            lane: 3.0,
            joints: vec![vec![[0.1, -10.0], [0.1, 10.0]]],
            edges: vec![vec![[3.0, -10.0], [3.0, 10.0]], vec![[-3.0, -10.0], [-3.0, 10.0]]],
            ..RoadWear::default()
        };
        change(&mut w);
        Road::new(&w, [[-3.2, -10.0], [3.2, 10.0]]).unwrap()
    }

    #[test]
    fn its_ways_go_as_far_as_the_asphalt() {
        let w = RoadWear {
            lanes: vec![vec![[1.5, 10.0], [1.5, -10.0]], vec![[-1.5, 2.0], [-1.5, 10.0]]],
            ..RoadWear::default()
        };
        let r = Road::new(&w, [[-3.0, -30.0], [3.0, 30.0]]).unwrap();
        assert_eq!(r.lanes[0].p, [[1.5, 30.0], [1.5, -30.0]]);
        // The end inside the road stays where it is.
        assert_eq!(r.lanes[1].p, [[-1.5, 2.0], [-1.5, 30.0]]);
        assert_eq!(r.open, [[true, true], [false, true]]);
    }

    #[test]
    fn a_new_road_has_nothing_on_it() {
        let r = street(|w| (w.age, w.cracks, w.patches, w.dirt) = (0.0, 0.0, 0.0, 0.0));
        assert!(r.cracks.is_empty() && r.patches.is_empty() && r.crazed.is_empty());
        for i in 0..200 {
            let p = [f64::from(i % 10) * 0.6 - 2.7, f64::from(i / 10) - 9.5];
            assert!(r.tone(p, false).iter().all(|t| (0.90..=1.02).contains(t)));
        }
    }

    #[test]
    fn a_crack_goes_in_steps_and_opens_and_shuts() {
        let r = street(|w| (w.age, w.cracks, w.sealed) = (0.8, 1.0, 0.0));
        assert!(r.cracks.len() > 6, "{}", r.cracks.len());
        let (mut bends, mut all, mut widest) = (0, 0, 0.0f64);
        for c in &r.cracks {
            assert_eq!(c.p.len(), c.open.len());
            widest = c.open.iter().fold(widest, |a, b| a.max(*b));
            for w in c.p.windows(3) {
                let way = |a: P, b: P| (b[1] - a[1]).atan2(b[0] - a[0]);
                let by = (way(w[1], w[2]) - way(w[0], w[1])).abs();
                all += 1;
                bends += usize::from(by.min(std::f64::consts::TAU - by) > 0.25);
            }
        }
        // Not a line somebody drew: it turns at every other stone.
        assert!(bends * 3 > all, "{bends} of {all}");
        assert!((0.003..0.03).contains(&widest), "{widest}");
        // Some of it is shut.
        assert!(r.cracks.iter().any(|c| c.open.iter().any(|o| *o < 0.0004)));
    }

    #[test]
    fn a_seed_is_a_road_and_all_go_on_in_the_next_one() {
        let [a, b, c] = [3.0, 3.0, 8.0].map(|seed| street(|w| (w.cracks, w.seed) = (0.6, seed)));
        assert_eq!(a.cracks.len(), b.cracks.len());
        assert!(a.cracks.iter().zip(&b.cracks).all(|(a, b)| a.p == b.p && a.open == b.open));
        assert!(a.cracks.len() != c.cracks.len() || a.cracks[0].p != c.cracks[0].p);
        // Away from kerbs and cracks the two are alike where they meet.
        for i in 0..40 {
            let p = [f64::from(i) * 0.1 - 1.95, 10.0];
            if a.near(p).0 > 0.05 && c.near(p).0 > 0.05 {
                let (s, t) = (a.tone(p, false), c.tone(p, false));
                assert!(s.iter().zip(&t).all(|(s, t)| (s - t).abs() < 0.13), "{p:?} {s:?} {t:?}");
            }
        }
    }

    #[test]
    fn wheels_leave_no_ring_where_a_lane_ends() {
        let r = street(|w| w.lanes = vec![vec![[1.5, 10.0], [1.5, 2.0]]]);
        assert!(r.open[0][0] && !r.open[0][1]);
        assert!((0..60).all(|i| r.rolled([f64::from(i) * 0.05, 1.0]) < 0.02));
        assert!((0..60).any(|i| r.rolled([f64::from(i) * 0.05, 8.0]) > 0.5));
    }
}
