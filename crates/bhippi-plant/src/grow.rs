//! Grows the wood: a trunk, limbs, and what fills the crown between them, and
//! says where shoots stand. Trees with a round crown grow as real ones do:
//! towards the light that is left (space colonisation), so that no two boughs
//! want the same place and no place stays bare.

use std::f64::consts::{PI, TAU};

use crate::math::*;
use crate::mesh::Sway;
use crate::spec::*;

/// A piece of wood from where it leaves its parent's middle to its tip.
#[derive(Clone, Debug, Default)]
pub struct Branch {
    pub p: Vec<V>,
    pub r: Vec<f64>,
    /// How far each place goes with the wind.
    pub sway: Vec<f64>,
    /// What it grows on, and at which of its places.
    pub on: Option<(usize, usize)>,
    pub limb: f64,
    /// Runs along the ground.
    pub root: bool,
    /// Ends as a torn stub.
    pub torn: bool,
    /// Ends as wide as it is: a cut face closes it.
    pub cut: bool,
    /// How crooked it is between its places, as a share of their distance.
    pub wild: f64,
}

/// A place where leaves stand.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shoot {
    pub at: V,
    pub dir: V,
    /// Away from the crown's middle.
    pub out: V,
    pub long: f64,
    pub sway: Sway,
    /// 0 in the crown's middle, 1 on its outside.
    pub seen: f64,
    /// It hangs, and is this far from its upper end (long ones).
    pub hangs: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Grown {
    pub branches: Vec<Branch>,
    pub shoots: Vec<Shoot>,
    /// How far one fork is from the next.
    pub step: f64,
}

/// The outline a crown keeps to.
pub struct Crown {
    at: V,
    low: f64,
    high: f64,
    r: f64,
    /// Widest here, how round it is below and above, how wide its foot is,
    /// and how straight its sides are.
    form: [f64; 5],
    /// How far its outline goes in and out, and by which chance.
    rough: f64,
    seed: i64,
    /// The billows its leaves gather in: middle and radius.
    pub billows: Vec<(V, f64)>,
}

impl Crown {
    pub fn new(s: &Spec) -> Result<Crown, String> {
        let form = match s.crown.shape.as_str() {
            "dome" => [0.34, 2.0, 1.75, 0.36, 0.56],
            "ball" => [0.50, 2.0, 2.0, 0.0, 0.5],
            "egg" => [0.33, 2.0, 1.5, 0.25, 0.68],
            "cone" => [0.07, 2.0, 1.06, 0.62, 1.0],
            "spire" => [0.10, 2.0, 1.4, 0.6, 1.0],
            "column" => [0.40, 1.5, 1.8, 0.30, 0.62],
            "vase" => [0.68, 1.15, 2.4, 0.10, 0.6],
            "umbrella" => [0.42, 1.1, 3.6, 0.0, 0.5],
            "weep" => [0.52, 3.0, 2.1, 0.80, 0.5],
            "flat" => [0.15, 2.0, 4.0, 0.7, 0.5],
            o => {
                return Err(format!(
                    "no crown is called {o}; there are dome ball egg cone spire column vase umbrella weep flat"
                ));
            }
        };
        Ok(Crown {
            at: v(s.crown.shift[0], 0.0, s.crown.shift[1]),
            low: s.height * s.crown.from,
            high: s.height,
            r: s.crown.width / 2.0,
            form,
            rough: 0.28 * s.crown.lumps,
            seed: s.seed as i64 * 7 + 300,
            billows: Vec::new(),
        })
    }

    /// How wide it is at a share of its height, 0 to 1.
    pub fn wide(&self, t: f64) -> f64 {
        let [a, lo, hi, foot, pw] = self.form;
        if t < a {
            let u = ((a - t) / a).clamp(0.0, 1.0);
            foot + (1.0 - foot) * (1.0 - u.powf(lo)).max(0.0).powf(0.5)
        } else {
            let u = ((t - a) / (1.0 - a)).clamp(0.0, 1.0);
            (1.0 - u.powf(hi)).max(0.0).powf(pw)
        }
    }

    fn axis(&self, y: f64) -> V {
        let t = ((y - self.low * 0.5) / (self.high - self.low * 0.5)).clamp(0.0, 1.0);
        v(self.at.x * t, y, self.at.z * t)
    }

    /// 0 in its middle, 1 on its outside, more beyond.
    pub fn out(&self, p: V) -> f64 {
        let t = (p.y - self.low) / (self.high - self.low);
        let c = self.axis(p.y);
        let (x, z) = (p.x - c.x, p.z - c.z);
        let d = (x * x + z * z).sqrt();
        // In and out, the same at both ends of the round.
        let o = z.atan2(x);
        let way = v(o.cos() * 1.3, t * 2.6, o.sin() * 1.3);
        let bump = wave(way.x + way.y, self.seed)
            + wave(way.z + way.y * 0.7, self.seed + 1)
            + wave(way.x - way.z + 0.4 * way.y, self.seed + 2);
        let d = d / (1.0 + self.rough * bump * 0.6);
        if t < 0.0 {
            return 1.0 - t * 3.0 + d / self.r * 0.2;
        }
        if t > 1.0 {
            return t * 1.5;
        }
        d / (self.r * self.wide(t)).max(1e-6)
    }

    /// How much a place wants leaves: most on a billow's upper and outer side.
    /// Where a place looks: away from the billow it is in, and from the
    /// crown's middle.
    fn looks(&self, p: V, lumps: f64) -> V {
        let d = (p - self.middle()).unit();
        let near = |(c, r): &(V, f64)| (p - *c).len() / r;
        let one = self.billows.iter().min_by(|a, b| near(a).total_cmp(&near(b)));
        one.map_or(d, |(c, _)| (d + (p - *c).unit() * (1.3 * lumps) + Y * 0.15).unit())
    }

    fn bears(&self, p: V, lumps: f64) -> f64 {
        let mid = self.middle();
        let best = self.billows.iter().fold(0.0f64, |a, (c, r)| {
            let d = p - *c;
            let far = d.len() / r;
            let up = d.unit().dot((Y * 0.7 + (*c - mid).unit()).unit());
            a.max(smooth(1.25, 0.95, far) * smooth(0.15, 0.75, far) * (0.62 + 0.38 * up))
        });
        mix(1.0, 0.08 + best, lumps)
    }

    pub fn middle(&self) -> V {
        let y = mix(self.low, self.high, 0.35);
        self.axis(y)
    }
}

#[derive(Default)]
pub struct Nodes {
    pub p: Vec<V>,
    up: Vec<usize>,
    kids: Vec<u8>,
    limb: Vec<f64>,
}

impl Nodes {
    pub fn add(&mut self, p: V, up: usize, limb: f64) -> usize {
        self.p.push(p);
        self.up.push(up);
        self.kids.push(0);
        self.limb.push(limb);
        let i = self.p.len() - 1;
        if up < i {
            self.kids[up] += 1;
        }
        i
    }
}

/// Soft bends along a line: two waves that never repeat together.
fn wander(t: f64, seed: i64) -> V {
    v(wave(t, seed), wave(t, seed + 1), wave(t, seed + 2))
        + v(wave(t * 2.7, seed + 3), wave(t * 2.7, seed + 4), wave(t * 2.7, seed + 5)) * 0.4
}

pub fn spread(s: &Spec) -> Result<Grown, String> {
    let mut crown = Crown::new(s)?;
    let seed = s.seed;
    let wide = s.crown.width.max(s.height * 0.35);
    let limbs = s.branches.first().cloned().unwrap_or_default();
    let boughs = s.branches.get(1).cloned().unwrap_or_default();
    let fine = s.branches.get(2).cloned().unwrap_or_default();
    let step = if fine.step > 0.0 { fine.step } else { (wide * 0.020).clamp(0.02, 0.34) };
    let mut n = Nodes { p: vec![], up: vec![], kids: vec![], limb: vec![] };
    let mut rng = Rng::part(seed, 1);
    let stems = s.trunk.stems.max(1);
    let mut starts: Vec<Vec<usize>> = Vec::new();
    for k in 0..stems {
        // The trunk, to where it parts.
        let round = k as f64 / stems as f64 * TAU + rng.from(-0.35, 0.35) + seed as f64;
        let own = if stems > 1 { (k as f64 + 0.6) / stems as f64 } else { 0.0 };
        let lean =
            if stems > 1 { s.trunk.apart * own.sqrt() * rng.from(0.75, 1.2) } else { s.trunk.lean }
                .to_radians();
        let side = v(round.cos(), 0.0, round.sin());
        let foot = if stems > 1 { side * (s.trunk.r * 1.6 * own.sqrt()) } else { V::default() };
        let mut d = (Y * lean.cos() + side * lean.sin()).unit();
        let mut p = foot - Y * (0.35 * s.trunk.r + 0.06);
        let limb = if stems > 1 { rng.next() } else { 0.0 };
        let mut at = n.add(p, usize::MAX, limb);
        let mut line = vec![at];
        let end =
            s.height * s.trunk.fork.min(0.97) * if stems > 1 { rng.from(0.8, 1.1) } else { 1.0 };
        let tall = step.min(end / 5.0);
        let mut far = 0.0;
        while p.y < end && line.len() < 400 {
            far += tall;
            let w = wander(far / (s.height * 0.16), seed as i64 * 31 + k as i64 * 7);
            let bend = s.trunk.bend.to_radians() * (tall / (s.height * 0.10)).min(1.0);
            // It rights itself, and leads to the crown's middle.
            let to = (crown.axis(p.y + s.height * 0.3) + foot * 2.0 - p).unit();
            let rights = if stems > 1 { limbs.up * 0.03 } else { 0.05 };
            d = (d + v(w.x, 0.0, w.z) * bend + to * rights).unit();
            p += d * tall;
            at = n.add(p, at, limb);
            line.push(at);
        }
        starts.push(line);
    }

    // The main limbs.
    let count = limbs.n;
    let mut rng = Rng::part(seed, 2);
    // Walks from a place until it is as far out as it shall get.
    let walk = |n: &mut Nodes,
                at: usize,
                mut d: V,
                o: &Order,
                limb: f64,
                reach: f64,
                most: usize,
                own: i64| {
        let (mut p, mut last, mut far) = (n.p[at], at, 0.0);
        let mut line = Vec::new();
        // It keeps its side of the tree, however crooked it is.
        let home = v(d.x, 0.0, d.z) * (1.0 / v(d.x, 0.0, d.z).len().max(1e-6));
        for _ in 0..most {
            far += step;
            let w = wander(far / (wide * 0.055), own);
            let k = (step / (wide * 0.02)).min(1.5);
            d = (d + w * (o.gnarl * 0.34 * k) + Y * (o.up * 0.075 * k) + home * (0.05 * k)).unit();
            let on = d.dot(home);
            if on < 0.12 {
                d = (d + home * (0.12 - on)).unit();
            }
            if p.y < crown.low + 0.06 * (crown.high - crown.low)
                && d.y < if s.crown.from < 0.35 { 0.5 } else { 0.05 }
            {
                // Below the crown they rise into it.
                d = (d + Y * 0.16).unit();
            }
            if o.up >= 0.0 && d.y < -0.12 {
                // Living boughs do not dive.
                d = (d + Y * (-0.12 - d.y) * 0.7).unit();
            }
            p += d * step;
            let out = crown.out(p);
            let off = p - crown.axis(p.y);
            let beyond = v(off.x, 0.0, off.z).len() > crown.r * reach;
            let over = p.y > crown.high * 0.97 || p.y < 0.05 * s.height;
            if over || beyond || (p.y > crown.low && out > reach) {
                break;
            }
            last = n.add(p, last, limb);
            line.push(last);
        }
        line
    };
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for i in 0..count {
        let line = &starts[i % stems];
        let t = if count > 1 { i as f64 / (count - 1) as f64 } else { 1.0 };
        let from = (s.crown.from * 0.92).min(s.trunk.fork * 0.96);
        let h = s.height * mix(from, s.trunk.fork.min(0.95), t.powf(0.85));
        let near =
            |a: &&usize, b: &&usize| (n.p[**a].y - h).abs().total_cmp(&(n.p[**b].y - h).abs());
        let Some(at) = line.iter().min_by(near).copied() else { continue };
        let round = i as f64 * 2.399_963 + rng.from(-0.35, 0.35) + seed as f64 * 1.7;
        let angle = mix(limbs.angle[1], limbs.angle[0], t) + rng.near() * 9.0;
        let (sin, cos) = angle.to_radians().sin_cos();
        let d = v(round.cos() * sin, cos, round.sin() * sin);
        let limb = if stems > 1 { n.limb[at] } else { rng.next() };
        let reach = limbs.length * rng.from(0.82, 1.12);
        let own = seed as i64 * 97 + i as i64 * 13;
        lines.push(walk(&mut n, at, d, &limbs, limb, reach, 160, own));
    }
    // What leaves them, now to one side and now to the other.
    for (i, line) in lines.iter().enumerate().filter(|(_, l)| l.len() > 4) {
        let many = ((boughs.n as f64) * (line.len() as f64 * step / (wide * 0.42)).clamp(0.4, 1.3))
            .round();
        for k in 0..many as usize {
            let t = 0.22 + 0.74 * (k as f64 + rng.from(0.2, 0.8)) / many;
            let j = ((t * line.len() as f64) as usize).clamp(1, line.len() - 1);
            let at = line[j];
            let along = (n.p[at] - n.p[line[j - 1]]).unit();
            let flat = along.cross(Y).unit() * if k % 2 == 0 { 1.0 } else { -1.0 };
            let side =
                turn(flat, along, rng.near() * 0.9 + 0.25 * if k % 2 == 0 { 1.0 } else { -1.0 });
            let a = mix(boughs.angle[0], boughs.angle[1], rng.next()).to_radians();
            let d = (along * a.cos() + side * a.sin()).unit();
            let left = (line.len() - j) as f64;
            let most = ((left * 0.55 + line.len() as f64 * 0.30)
                * boughs.length
                * 1.4
                * rng.from(0.75, 1.2)) as usize;
            let own = seed as i64 * 131 + i as i64 * 17 + k as i64 * 5 + 3;
            let limb = n.limb[at];
            walk(&mut n, at, d, &boughs, limb, (limbs.length + 0.08).min(0.96), most.max(2), own);
        }
    }

    // The light that is left: places in the crown, more of them outside, in
    // billows with gaps between.
    let mut g = Rng::part(seed, 3);
    let kill = step * mix(3.1, 1.9, s.crown.full.clamp(0.0, 1.0));
    let tall = crown.high - crown.low;
    let mut billows: Vec<(V, f64)> = Vec::new();
    let has = s.crown.lumps > 0.0;
    let many = s.crown.billows.max(1);
    for i in 0..many {
        let t = ((i as f64 + 0.5) / many as f64).powf(0.8);
        let round = i as f64 * 2.399_963 + g.from(-0.3, 0.3);
        let r = crown.r * crown.wide(t) * g.from(0.60, 0.88);
        let y = crown.low + tall * (0.10 + 0.80 * t);
        let c = crown.axis(y) + v(round.cos() * r, 0.0, round.sin() * r);
        let size = (crown.r * tall * 0.5).sqrt() * 1.18 / (many as f64).sqrt() * g.from(0.80, 1.25);
        billows.push((c, size));
    }
    if has {
        crown.billows.clone_from(&billows);
    }
    let volume = crown.r * crown.r * 2.2 * tall;
    let wanted = ((volume / (kill * 0.62).powi(3)) as usize).clamp(1200, 16_000);
    let mut goals: Vec<V> = Vec::with_capacity(wanted);
    let mut tries = 0;
    while goals.len() < wanted && tries < wanted * 60 {
        tries += 1;
        let q = v(
            g.from(-1.1, 1.1) * crown.r,
            crown.low + g.next() * tall,
            g.from(-1.1, 1.1) * crown.r,
        );
        let q = q + v(crown.axis(q.y).x, 0.0, crown.axis(q.y).z);
        let out = crown.out(q);
        if out > 1.02 || out < 1.0 - (s.crown.shell * 1.5).min(1.0) * g.next().powf(0.7) {
            continue;
        }
        let in_one = billows.iter().any(|(c, r)| {
            let d = q - *c;
            (d.x * d.x + d.z * d.z + d.y * d.y * 1.7).sqrt() < *r
        });
        if !in_one && g.next() < s.crown.lumps {
            continue;
        }
        goals.push(q);
    }
    colonise(&mut n, goals, step, kill, &fine, Rng::part(seed, 4));
    let mut g = wooden(s, &n, step);
    hang(s, &mut g, &crown);
    shoots(s, &mut g, &crown);
    Ok(g)
}

pub fn colonise(n: &mut Nodes, mut goals: Vec<V>, step: f64, kill: f64, o: &Order, mut rng: Rng) {
    let reach = kill * 7.0;
    let mut near: Vec<(usize, f64)> = vec![(0, f64::MAX); goals.len()];
    let mut from = 0;
    for turn in 0..260 {
        for (g, near) in goals.iter().zip(&mut near) {
            for (i, p) in n.p.iter().enumerate().skip(from) {
                let d = *g - *p;
                let d = d.dot(d);
                if d < near.1 {
                    *near = (i, d);
                }
            }
        }
        from = n.p.len();
        let mut k = 0;
        while k < goals.len() {
            if near[k].1 < kill * kill {
                goals.swap_remove(k);
                near.swap_remove(k);
            } else {
                k += 1;
            }
        }
        let mut pull: Vec<(V, u32)> = vec![(V::default(), 0); from];
        // The first ones reach as far as they must.
        let reach = if turn < 12 { reach * 2.0 } else { reach };
        for (g, (i, d)) in goals.iter().zip(&near) {
            if *d < reach * reach {
                pull[*i].0 += (*g - n.p[*i]).unit();
                pull[*i].1 += 1;
            }
        }
        let mut grew = false;
        for (i, (sum, count)) in pull.into_iter().enumerate() {
            if count == 0 || n.kids[i] >= 3 {
                continue;
            }
            let p = n.p[i];
            let along = if n.up[i] < i { (p - n.p[n.up[i]]).unit() } else { Y };
            let d = (sum.unit() + along * 0.35 + Y * (o.up * 0.30) + rng.way() * (o.gnarl * 0.55))
                .unit();
            let q = p + d * step;
            // Not where one of its own stands already.
            if (i + 1..n.p.len()).any(|k| n.up[k] == i && (n.p[k] - q).len() < step * 0.55) {
                continue;
            }
            let limb = if n.limb[i] == 0.0 { rng.next() } else { n.limb[i] };
            n.add(q, i, limb);
            grew = true;
        }
        if !grew || goals.is_empty() || n.p.len() > 30_000 {
            break;
        }
    }
}

/// Conifers: one trunk to the top, boughs in rounds, each a fan of side
/// twigs.
pub fn tiers(s: &Spec) -> Result<Grown, String> {
    let crown = Crown::new(s)?;
    let bough = s.branches.first().cloned().unwrap_or_default();
    let side = s.branches.get(1).cloned().unwrap_or_default();
    let mut rng = Rng::part(s.seed, 1);
    let mut g =
        Grown { branches: vec![], shoots: vec![], step: (s.height * 0.012).clamp(0.05, 0.3) };
    let steps = 40;
    let lean = s.trunk.lean.to_radians() * 0.5;
    let round = rng.next() * TAU;
    let bend = s.trunk.bend.to_radians() * s.height * 0.05;
    let low = -(0.35 * s.trunk.r + 0.06);
    let line = |y: f64| {
        let t = y / s.height;
        let to = v(round.cos(), 0.0, round.sin()) * (lean.tan() * y * (1.0 - 0.6 * t));
        let w = v(wave(t * 6.0, s.seed as i64), 0.0, wave(t * 6.0, s.seed as i64 + 9));
        let at = crown.axis(y);
        to + w * (bend * smooth(0.0, 0.2, t)) + v(at.x, y, at.z)
    };
    let thick = |y: f64| {
        let t = (y.max(0.0) / s.height).min(1.0);
        s.trunk.r * (1.0 - t).max(0.0).powf(0.55 + 0.6 * s.trunk.taper) + 0.006
    };
    let mut trunk = Branch::default();
    for k in 0..=steps {
        let y = mix(low, s.height * 0.99, k as f64 / steps as f64);
        trunk.p.push(line(y));
        trunk.r.push(thick(y));
    }
    g.branches.push(trunk);
    let gap = if bough.step > 0.0 { bough.step } else { s.height * 0.030 };
    let mut y = s.height * s.crown.from;
    let mut first = rng.next() * TAU;
    while y < s.height * 0.965 {
        let t = ((y - crown.low) / (crown.high - crown.low)).clamp(0.0, 1.0);
        first += 0.6 + rng.near() * 0.4;
        // Rounds of strong ones, and a few weak ones between.
        let weak = bough.n / 2;
        for i in 0..bough.n + weak {
            let strong = i < bough.n;
            if rng.next() > if strong { 0.55 + 0.45 * s.crown.full } else { 0.8 } {
                continue;
            }
            let o = first + i as f64 / bough.n as f64 * TAU + rng.near() * 0.25;
            let at_y = y + gap * if strong { 0.10 * rng.near() } else { rng.from(0.25, 0.8) };
            let reach = crown.r
                * crown.wide(t)
                * bough.length
                * rng.from(0.80, 1.10)
                * if strong { 1.0 } else { 0.55 };
            if reach < 0.08 {
                continue;
            }
            let a = mix(bough.angle[1], bough.angle[0], t) + rng.near() * 6.0;
            let (sin, cos) = a.to_radians().sin_cos();
            let mut d = v(o.cos() * sin, cos, o.sin() * sin);
            let at = ((at_y - low) / (s.height * 0.99 - low) * steps as f64)
                .round()
                .clamp(1.0, steps as f64 - 1.0) as usize;
            let start = g.branches[0].p[at];
            let trunk = g.branches[0].r[at];
            let many = ((reach / 0.30) as usize).clamp(3, 14);
            let one = reach / many as f64;
            let r = (trunk * 0.40).min(0.007 + reach * 0.0105);
            let limb = rng.next();
            let mut b = Branch { on: Some((0, at)), limb, ..Branch::default() };
            let mut p = start;
            for k in 0..=many {
                let u = k as f64 / many as f64;
                b.p.push(p);
                b.r.push(r * (1.0 - 0.86 * u));
                // Its own weight takes it down, light draws its end up.
                d = (d
                    + Y * (bough.up * 0.55 / many as f64 * (u * 2.4 - 0.7))
                    + rng.way() * (bough.gnarl * 0.13))
                    .unit();
                p += d * one;
            }
            let own = g.branches.len();
            let fan = if side.step > 0.0 { side.step } else { 0.20 };
            let twigs = ((reach * 0.92 / fan) as usize).max(2);
            let mut later = Vec::new();
            for j in 0..twigs {
                let u = 0.10 + 0.86 * (j as f64 + rng.next() * 0.7) / twigs as f64;
                let k = ((u * many as f64).round() as usize).clamp(1, many);
                let along = (b.p[k] - b.p[k - 1]).unit();
                let flat = along.cross(Y).unit() * if j % 2 == 0 { 1.0 } else { -1.0 };
                let a = (side.angle[0] + rng.near() * 8.0).to_radians();
                let long = (reach * (1.0 - u) * 0.62 + reach * 0.09).min(reach * 0.45)
                    * side.length
                    * rng.from(0.75, 1.2);
                if long < 0.05 {
                    continue;
                }
                let mut d = (along * a.cos() + flat * a.sin() + Y * (side.up * 0.5)).unit();
                let many = ((long / 0.22) as usize).clamp(2, 6);
                let mut w = Branch { on: Some((own, k)), limb, ..Branch::default() };
                let mut q = b.p[k];
                let r = (b.r[k] * 0.6).min(0.0035 + long * 0.006);
                for m in 0..=many {
                    let u = m as f64 / many as f64;
                    w.p.push(q);
                    w.r.push(r * (1.0 - 0.7 * u));
                    d = (d
                        + Y * (side.up * 0.45 / many as f64)
                        + along * (0.10 / many as f64)
                        + rng.way() * 0.07)
                        .unit();
                    q += d * (long / many as f64);
                }
                later.push(w);
            }
            g.branches.push(b);
            g.branches.extend(later);
        }
        y += gap * rng.from(0.8, 1.2) * mix(1.15, 0.75, t);
    }
    swayed(&mut g.branches);
    shoots(s, &mut g, &crown);
    Ok(g)
}

/// Thickness, and branches one after the other.
pub fn wooden(s: &Spec, n: &Nodes, step: f64) -> Grown {
    let count = n.p.len();
    let stems = n.up.iter().filter(|u| **u == usize::MAX).count().max(1);
    let mut tips = vec![0.0f64; count];
    for i in (0..count).rev() {
        if tips[i] == 0.0 {
            tips[i] = 1.0;
        }
        if n.up[i] < i {
            tips[n.up[i]] += tips[i];
        }
    }
    // A bough is as thick as what it carries needs: the law that holds for
    // most trees, with the power that gives this trunk.
    let all = tips.iter().zip(&n.up).filter(|(_, u)| **u == usize::MAX).map(|(t, _)| *t);
    let most = all.fold(1.0, f64::max);
    let tip = (s.trunk.r * 0.011).clamp(0.0015, 0.0055);
    let trunk = s.trunk.r / if stems > 1 { 1.0 } else { 1.02 };
    let power = ((trunk / tip).ln() / most.ln()).clamp(0.25, 0.85);
    let k = trunk / most.powf(power);
    let r: Vec<f64> = tips.iter().map(|t| (t.powf(power) * k).max(tip * 0.8)).collect();

    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut todo: Vec<(usize, Option<(usize, usize)>)> = Vec::new();
    for i in 0..count {
        if n.up[i] < i { kids[n.up[i]].push(i) } else { todo.push((i, None)) }
    }
    todo.reverse();
    let mut out: Vec<Branch> = Vec::new();
    while let Some((first, on)) = todo.pop() {
        let wild = if on.is_some() { 0.075 } else { 0.0 };
        let mut b = Branch { on, limb: n.limb[first], wild, ..Branch::default() };
        if let Some((parent, at)) = on {
            let par = &out[parent];
            if at > 1 && r[first] > par.r[at] * 0.42 {
                // A strong limb parts from its trunk slowly.
                b.p.push(par.p[at - 1]);
                b.r.push(r[first].min(par.r[at] * 0.8));
                b.on = Some((parent, at - 1));
            }
            b.p.push(par.p[at]);
            b.r.push(r[first].min(par.r[at] * 0.8));
        }
        let own = out.len();
        let mut i = first;
        let mut later = Vec::new();
        loop {
            b.p.push(n.p[i]);
            b.r.push(r[i].min(b.r.last().copied().unwrap_or(f64::MAX)));
            let next = kids[i].iter().copied().max_by(|a, b| {
                let straight = |k: usize| {
                    let d = (n.p[k] - n.p[i]).unit();
                    let was = if n.up[i] < i { (n.p[i] - n.p[n.up[i]]).unit() } else { Y };
                    r[k] * (1.0 + 0.5 * d.dot(was).max(0.0))
                };
                straight(*a).total_cmp(&straight(*b))
            });
            for k in kids[i].iter().copied().filter(|k| Some(*k) != next) {
                later.push((k, Some((own, b.p.len() - 1))));
            }
            let Some(next) = next else { break };
            i = next;
        }
        // Forks make corners; wood does not.
        for _ in 0..2 {
            let p = b.p.clone();
            for k in 1..p.len().saturating_sub(1) {
                b.p[k] = p[k] * 0.5 + (p[k - 1] + p[k + 1]) * 0.25;
            }
            let was = b.r.clone();
            for k in 1..was.len().saturating_sub(1) {
                b.r[k] = was[k] * 0.5 + (was[k - 1] + was[k + 1]) * 0.25;
            }
        }
        if let Some((parent, at)) = on {
            // A limb begins at the skin on its own side, not in the middle, so
            // that where a trunk parts the limbs go on from its outline.
            let (par, r0) = (&out[parent], b.r[0]);
            // As thick as the trunk is a little below.
            let mut low = at;
            while low > 0 && (par.p[at] - par.p[low]).len() < par.r[low] * 0.9 {
                low -= 1;
            }
            let thick = par.r[low];
            if par.on.is_none() && r0 > thick * 0.16 && at > 1 {
                let along = (par.p[at] - par.p[at - 1]).unit();
                let k =
                    b.p.iter()
                        .position(|p| (*p - b.p[0]).len() > thick * 2.2)
                        .unwrap_or(b.p.len() - 1);
                let side = (b.p[k] - b.p[0]).across(along).unit();
                let far = (thick * 0.96 - r0).max(0.0);
                let from = b.p[0];
                for p in &mut b.p {
                    let gone = (*p - from).len() / (thick * 2.4);
                    *p += side * (far * smooth(1.0, 0.0, gone));
                }
                // It comes up out of the trunk along its skin.
                let start = par.p[low] + side * (far * 0.92);
                if (b.p[0] - start).dot(along) > thick * 0.15 {
                    b.p.insert(0, start);
                    b.r.insert(0, r0 * 0.96);
                    b.on = Some((parent, low));
                }
            }
        }
        // It gets thinner on the way even where nothing leaves it.
        let last = b.p.len() as f64 - 1.0;
        if on.is_none() && s.trunk.fork < 0.9 {
            // A trunk that parts gets thinner towards that place, soon where it
            // is thick.
            let low = s.height * s.trunk.fork;
            for (p, r) in b.p.iter().zip(&mut b.r) {
                *r *= 1.0 - 0.30 * s.trunk.taper * smooth(0.25, 1.0, p.y / low);
            }
        }
        let more = s.branches.first().map_or(1.0, |o| o.thick) - 1.0;
        if on.is_some() && more > 0.0 {
            for r in &mut b.r {
                *r *= 1.0 + more * smooth(0.02, 0.22, *r / s.trunk.r);
            }
        }
        if on.is_some() || s.trunk.fork > 0.9 {
            let thin = s.trunk.taper * 0.35;
            for (k, r) in b.r.iter_mut().enumerate() {
                *r *= 1.0 - thin * (k as f64 / last.max(1.0));
            }
        }
        out.push(b);
        later.reverse();
        todo.extend(later);
    }
    swayed(&mut out);
    Grown { branches: out, shoots: Vec::new(), step }
}

/// How far each place goes with the wind: thin wood more than thick.
pub fn swayed(all: &mut [Branch]) {
    for i in 0..all.len() {
        let mut w = all[i].on.map_or(0.0, |(b, k)| all[b].sway[k]);
        let b = &mut all[i];
        b.sway.clear();
        for k in 0..b.p.len() {
            if k > 0 && !b.root {
                w += (b.p[k] - b.p[k - 1]).len() / (1.0 + b.r[k] * 70.0);
            }
            b.sway.push(w);
        }
    }
    let most = all.iter().flat_map(|b| &b.sway).fold(1e-6f64, |a, w| a.max(*w));
    all.iter_mut().flat_map(|b| &mut b.sway).for_each(|w| *w = (*w / most).powf(0.9));
}

/// Where the root with this number leaves the trunk.
pub fn root_at(s: &Spec, i: usize) -> f64 {
    let n = s.trunk.roots.max(1);
    (i as f64 + 0.6 * hash(i as i64, s.seed as i64, 5) - 0.3) / n as f64 * TAU + s.seed as f64
}

/// Long thin shoots that hang from the outside of the crown.
fn hang(s: &Spec, g: &mut Grown, crown: &Crown) {
    let l = &s.leaf;
    if l.hangs == 0 || l.hang <= 0.0 {
        return;
    }
    let mut rng = Rng::part(s.seed, 6);
    let mut places: Vec<(usize, usize)> = Vec::new();
    for (i, b) in g.branches.iter().enumerate().filter(|(_, b)| !b.root) {
        for k in 1..b.p.len() {
            if b.r[k] < 0.035 && crown.out(b.p[k]) > 0.5 && b.p[k].y > l.hang * 0.35 {
                places.push((i, k));
            }
        }
    }
    if places.is_empty() {
        return;
    }
    for i in 0..l.hangs {
        let (on, at) =
            places[(i * places.len() / l.hangs + (rng.next() * 3.0) as usize) % places.len()];
        let b = &g.branches[on];
        let (mut p, limb, base) = (b.p[at], b.limb, b.sway[at]);
        let out = (p - crown.axis(p.y)).unit();
        let mut d = (out * 0.8 + rng.way() * 0.5 + Y * 0.35).unit();
        let long = (l.hang * rng.from(0.55, 1.15)).min((p.y - 0.25).max(0.2) * 1.02);
        let steps = ((long / l.shoot).round() as usize).clamp(4, 24);
        let one = long / steps as f64;
        let r = 0.0042;
        let mut w = Branch { on: Some((on, at)), limb, ..Branch::default() };
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            w.p.push(p);
            w.r.push(r * (1.0 - 0.7 * t));
            w.sway.push((base + t * 0.6).min(1.0));
            d = (d - Y * 0.42 + rng.way() * 0.06).unit();
            p += d * one;
        }
        let own = g.branches.len();
        for k in 1..=steps {
            let t = k as f64 / steps as f64;
            let d = (w.p[k] - w.p[k - 1]).unit();
            g.shoots.push(Shoot {
                at: w.p[k - 1],
                dir: d,
                out,
                long: one,
                sway: Sway { bough: (base + t * 0.6).min(1.0), limb, leaf: 0.0, own: rng.next() },
                seen: 1.0,
                hangs: true,
            });
        }
        let _ = own;
        g.branches.push(w);
    }
}

/// Spreads the shoots over the thin wood of the crown's outer part.
fn shoots(s: &Spec, g: &mut Grown, crown: &Crown) {
    let l = &s.leaf;
    let wanted = (l.n as f64 * s.full / l.on_shoot()) as usize;
    let have = g.shoots.len();
    if wanted <= have || l.kind.is_empty() {
        return;
    }
    let mut rng = Rng::part(s.seed, 7);
    let thin = (s.trunk.r * 0.10).clamp(0.008, 0.032);
    let inner = 1.0 - s.crown.shell * 1.25;
    // Pieces of wood that bear, by length; ends bear most.
    let mut bears: Vec<(usize, usize, f64)> = Vec::new();
    let mut sum = 0.0;
    for (i, b) in g.branches.iter().enumerate().filter(|(_, b)| !b.root) {
        for k in 1..b.p.len() {
            let out = crown.out(b.p[k]);
            if b.r[k] > thin
                || out < inner
                || b.p[k].y < crown.low - 0.05 * (crown.high - crown.low)
            {
                continue;
            }
            let end = if k + 1 == b.p.len() { 2.2 } else { 1.0 };
            let wants = crown.bears(b.p[k], s.crown.lumps);
            sum +=
                (b.p[k] - b.p[k - 1]).len() * end * smooth(inner - 0.1, inner + 0.35, out) * wants;
            bears.push((i, k, sum));
        }
    }
    if bears.is_empty() {
        return;
    }
    let flat = s.habit == "tiers";
    let need = wanted - have;
    let mut used: Vec<usize> = g.branches.iter().map(|_| 0).collect();
    for i in 0..need {
        let at = (i as f64 + rng.next()) / need as f64 * sum;
        let j = bears.partition_point(|b| b.2 < at).min(bears.len() - 1);
        let (on, k, _) = bears[j];
        used[on] = used[on].max(k);
        let b = &g.branches[on];
        let along = (b.p[k] - b.p[k - 1]).unit();
        let last = k + 1 == b.p.len();
        let t = rng.next();
        let p = b.p[k - 1].lerp(b.p[k], if last { t.sqrt() } else { t });
        let out = crown.looks(p, s.crown.lumps);
        let side = if flat {
            // Boughs of conifers are fans that lie level.
            along.cross(Y).unit() * if i % 2 == 0 { 1.0 } else { -1.0 } + rng.way() * 0.35
                - Y * (l.droop * 0.5)
        } else {
            turn(beside(along), along, rng.next() * TAU) + out * 0.55 + Y * 0.25
        };
        let side = side.across(along).unit();
        let a = if last && t > 0.6 { rng.from(0.0, 0.5) } else { rng.from(0.55, 1.15) };
        let dir = (along * a.cos() + side * a.sin()).unit();
        g.shoots.push(Shoot {
            at: p,
            dir,
            out,
            long: l.shoot * rng.from(0.7, 1.3),
            sway: Sway { bough: b.sway[k], limb: b.limb, leaf: 0.0, own: rng.next() },
            seen: crown.out(p).min(1.0),
            hangs: false,
        });
    }
    bare(g, &used, thin);
}

/// Where flowers stand: at the ends of the outermost shoots.
pub fn flowering(s: &Spec, o: &Leaves, g: &Grown) -> Vec<Shoot> {
    let wanted = ((o.n as f64 / o.on_shoot()).round() as usize).max(1);
    let score = |sh: &Shoot| {
        let own =
            hash((sh.at.x * 911.0) as i64, (sh.at.y * 911.0) as i64, (sh.at.z * 911.0) as i64);
        sh.seen + 0.35 * sh.out.y * o.stand.max(0.0) + 0.55 * own
    };
    let mut all: Vec<&Shoot> = g.shoots.iter().collect();
    all.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let mut rng = Rng::part(s.seed, 9);
    all.into_iter()
        .take(wanted)
        .map(|sh| {
            let dir =
                (sh.dir * (1.0 - o.stand.abs()) + Y * o.stand + sh.out * 0.35 + rng.way() * 0.15)
                    .unit();
            Shoot {
                at: sh.at + sh.dir * (sh.long * rng.from(0.55, 0.95)),
                dir,
                long: o.shoot * rng.from(0.8, 1.2),
                hangs: false,
                ..*sh
            }
        })
        .collect()
}

/// Takes away thin wood that bears nothing: in the shade twigs die and fall.
fn bare(g: &mut Grown, used: &[usize], thin: f64) {
    let mut need = used.to_vec();
    let mut stays = vec![true; need.len()];
    for i in (0..need.len()).rev() {
        let b = &mut g.branches[i];
        if b.root || b.on.is_none() || g.shoots.is_empty() {
            continue;
        }
        let last = b.p.len() - 1;
        if b.r[last] < thin {
            // Its thick part stays, its thin part only as far as it bears.
            let thick = b.r.iter().rposition(|r| *r > thin * 1.6).unwrap_or(0);
            let keep = need[i].max(thick);
            if keep == 0 {
                stays[i] = false;
                continue;
            }
            let keep = (keep + 1).min(last + 1).max(2);
            b.p.truncate(keep);
            b.r.truncate(keep);
            b.sway.truncate(keep);
        }
        if let Some((on, at)) = b.on {
            need[on] = need[on].max(at + 1);
        }
    }
    kept(g, &stays);
}

/// Keeps some of the wood; what stays grows on what stays.
fn kept(g: &mut Grown, stays: &[bool]) {
    let mut new = vec![0usize; stays.len()];
    let mut n = 0;
    for (i, s) in stays.iter().enumerate() {
        new[i] = n;
        n += usize::from(*s);
    }
    let mut k = 0;
    g.branches.retain(|_| {
        k += 1;
        stays[k - 1]
    });
    for b in &mut g.branches {
        if let Some((on, at)) = b.on {
            b.on = Some((new[on], at));
        }
    }
}

/// Stems with only a foot, a middle and an end.
pub fn coarse(g: &mut Grown) {
    for b in &mut g.branches {
        let last = b.p.len() - 1;
        if last < 3 {
            continue;
        }
        let keep = [0, last / 2, last];
        b.p = keep.map(|k| b.p[k]).to_vec();
        b.r = keep.map(|k| b.r[k]).to_vec();
        b.sway = keep.map(|k| b.sway[k]).to_vec();
    }
}

/// Keeps the strongest `most` boughs, and none of the roots.
pub fn thinned(g: &mut Grown, most: usize) {
    let mut order: Vec<f64> = g.branches.iter().map(|b| b.r[0].max(b.r[b.r.len() / 4])).collect();
    order.sort_by(|a, b| b.total_cmp(a));
    let edge = order.get(most).copied().unwrap_or(0.0);
    let mut stays: Vec<bool> = Vec::with_capacity(g.branches.len());
    for b in &g.branches {
        let own = b.r[0].max(b.r[b.r.len() / 4]) > edge && !b.root;
        stays.push(own && b.on.is_none_or(|(on, _)| stays[on]));
    }
    kept(g, &stays);
}

/// Limbs broken off, as on a tree that has been dead for years: `share` of
/// them, and most of its twigs.
pub fn broken(g: &mut Grown, share: f64, seed: u64) {
    let mut rng = Rng::part(seed, 12);
    let r0 = g.branches.first().map_or(0.1, |b| b.r[0]);
    let mut stays: Vec<bool> = Vec::with_capacity(g.branches.len());
    let mut ends: Vec<usize> = Vec::with_capacity(g.branches.len());
    for b in &mut g.branches {
        let (a, c) = (rng.next(), rng.next());
        let long = b.p.len();
        let there = b.on.is_none_or(|(on, at)| stays[on] && at < ends[on]);
        let thin = b.r[0] < r0 * 0.045;
        let stay = there && !(thin && a < 0.86 + 0.14 * share);
        let mut end = long;
        if stay && a < share || b.on.is_none() && share > 0.3 {
            let part = if b.on.is_none() { mix(0.75, 0.90, c) } else { mix(0.16, 0.80, c * c) };
            end = ((part * long as f64) as usize).clamp(3, long);
            b.torn = end < long;
            b.p.truncate(end);
            b.r.truncate(end);
            b.sway.truncate(end);
        }
        stays.push(stay && b.p.len() > 2);
        ends.push(end.saturating_sub(1));
    }
    kept(g, &stays);
    g.shoots.clear();
}

/// An angle between -PI and PI.
pub fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
