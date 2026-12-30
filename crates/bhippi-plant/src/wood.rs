//! Trunk and branches as tubes of quads: fewer sides the thinner they are, a
//! collar where one grows out of another, a foot that spreads into roots.

use std::f64::consts::TAU;

use crate::bark::Relief;
use crate::grow::{Branch, Grown};
use crate::joint::{Joint, joints};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::spec::Spec;
use crate::trunk;

/// A smooth line through a branch's places.
pub struct Way<'a> {
    b: &'a Branch,
    pub at: Vec<f64>,
}

impl<'a> Way<'a> {
    pub fn new(b: &'a Branch) -> Way<'a> {
        let mut at = vec![0.0];
        for k in 1..b.p.len() {
            at.push(at[k - 1] + (b.p[k] - b.p[k - 1]).len().max(1e-6));
        }
        Way { b, at }
    }

    pub fn long(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// Place, thickness and sway.
    pub fn get(&self, s: f64) -> (V, f64, f64) {
        let last = self.b.p.len() - 1;
        let k = self.at.partition_point(|a| *a <= s).clamp(1, last) - 1;
        let t = ((s - self.at[k]) / (self.at[k + 1] - self.at[k])).clamp(0.0, 1.0);
        let p = |i: isize| self.b.p[(k as isize + i).clamp(0, last as isize) as usize];
        let (a, b, c, d) = (p(-1), p(0), p(1), p(2));
        let (t2, t3) = (t * t, t * t * t);
        let q = (b * 2.0
            + (c - a) * t
            + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t2
            + (b * 3.0 - a - c * 3.0 + d) * t3)
            * 0.5;
        let q = if self.b.wild > 0.0 {
            // Bent in the middle; its places stay where they are.
            let h = |i: i64| hash((b.x * 1e4) as i64, (b.z * 1e4) as i64, i) - 0.5;
            let x = (t * std::f64::consts::PI).sin().powi(2) * self.b.wild * (c - b).len() * 1.6;
            q + v(h(1), h(2), h(3)) * x
        } else {
            q
        };
        (q, mix(self.b.r[k], self.b.r[k + 1], t), mix(self.b.sway[k], self.b.sway[k + 1], t))
    }
}

/// How large the pictures of bark are, and where thin shoots begin.
pub struct Fit {
    /// The trunk's goes once round it; strong boughs have it too.
    pub strong: f64,
    /// That of the other boughs, in metres.
    pub wide: f64,
    pub thin: f64,
    /// 1 near by; less: fewer quads.
    pub detail: f64,
    /// How often the trunk's picture goes round it.
    pub turns: f64,
    pub tall: f64,
}

pub fn sides(r: f64, detail: f64) -> usize {
    let n = match r {
        r if r < 0.0045 => 3.0,
        r if r < 0.011 => 4.0,
        r if r < 0.020 => 5.0,
        r => 5.0 + 44.0 * r.powf(0.75),
    };
    ((n * detail).round() as usize).clamp(3, 40)
}

/// What the trunk's bark, the boughs' bark and thin shoots are on.
#[derive(Default)]
pub struct Wood {
    pub foot: Mesh,
    pub bark: Mesh,
    pub young: Mesh,
    pub thin: Mesh,
}

/// The ridges of the trunk's bark with their size, and those of its foot.
pub type Ridges<'a> = (Option<(&'a Relief, [f64; 2])>, Option<&'a Relief>);

pub fn mesh(g: &Grown, s: &Spec, fit: &Fit, (relief, low): Ridges<'_>, to: &mut Wood) {
    let all = if fit.detail > 0.6 { joints(g, s) } else { Vec::new() };
    for (i, b) in g.branches.iter().enumerate() {
        if b.p.len() < 2 {
            continue;
        }
        if b.on.is_none() && !b.root && s.trunk.stems <= 1 && s.trunk.r > 0.045 {
            let fit =
                trunk::Fit { relief, low, turn: fit.turns, tall: fit.tall, detail: fit.detail };
            trunk::mesh(g, i, s, &fit, &all, &mut to.foot, &mut to.bark);
            continue;
        }
        let r = b.r[b.r.len() / 4];
        let out = match () {
            () if s.habit == "fronds" || s.habit == "tuft" => &mut to.thin,
            () if b.r[0].max(r) < fit.thin && b.on.is_some() => &mut to.thin,
            () if b.r[0] >= fit.strong => &mut to.bark,
            () => &mut to.young,
        };
        tube(g, i, s, fit, &all, out);
    }
}

fn tube(g: &Grown, i: usize, s: &Spec, fit: &Fit, all: &[Joint], out: &mut Mesh) {
    let b = &g.branches[i];
    let way = Way::new(b);
    let long = way.long();
    let trunk = b.on.is_none() && !b.root;
    let strong = b.r[0] >= fit.strong;
    let body = way.get(long * if trunk { 0.12 } else { 0.25 }).1;
    let round = if trunk { sides(s.trunk.r * 1.15, fit.detail) } else { sides(body, fit.detail) };
    let own = all.iter().find(|j| j.child == i);
    let mine: Vec<&Joint> = all.iter().filter(|j| j.parent == i).collect();
    // More quads where skins flow into one another.
    let round = if own.is_some() || !mine.is_empty() { (round * 5 / 4).max(12) } else { round };
    // Where the rings are.
    let mut at: Vec<f64> = Vec::new();
    let parent = b.on.map(|(p, k)| (&g.branches[p], k));
    let first = (b.p[1] - b.p[0]).unit();
    let mut collar = 0;
    let mut start = 0.0;
    if let Some((p, k)) = parent {
        let along = tangent(p, k);
        // Where it comes out of the parent's skin.
        let mut leave = 0.0;
        while leave < long * 0.45 && (way.get(leave).0 - p.p[k]).across(along).len() < p.r[k] * 0.97
        {
            leave += (p.r[k] * 0.06).max(long * 0.002);
        }
        let r = way.get(leave).1;
        if let Some(j) = own {
            let to = j.out + j.soft;
            let n = (to / (j.r * 0.42).max(0.014)).ceil().max(2.0) as usize;
            at.extend((0..=n).map(|k| to * k as f64 / n as f64));
        } else if r > p.r[k] * 0.42 {
            at.push(0.0);
        } else if r > 0.013 && fit.detail > 0.6 {
            // The first ring lies on the parent's skin.
            collar = 3;
            start = leave;
            for x in [0.0, 0.42, 1.0, 1.9] {
                at.push(leave + r * x);
            }
        } else {
            at.push((leave - r * 1.2).max(0.0));
        }
    } else {
        at.push(0.0);
    }
    loop {
        let from = at.last().copied().unwrap_or(0.0);
        let (p, r, _) = way.get(from);
        let mut by = (r * 2.3).clamp(g.step * 1.25, 0.5_f64.max(g.step * 1.25)) / fit.detail.sqrt();
        if trunk {
            by = by.min(0.05 + 0.32 * (p.y + 0.12).max(0.0)).max(s.trunk.r * 0.16);
        }
        if b.root {
            by = long / 9.0;
        }
        if from + by * 1.35 >= long {
            break;
        }
        at.push(from + by);
    }
    at.push(long);
    // More of them where a strong limb leaves.
    let mut lifts = lifts(g, i, &way);
    lifts.retain(|l| !mine.iter().any(|j| (l.2 - j.r / way.get(l.0).1).abs() < 0.12));
    for j in &mine {
        let n = ((j.along[1] - j.along[0]) / (j.r * 0.45).max(0.016)).ceil() as usize;
        at.extend(
            (0..=n)
                .map(|k| mix(j.along[0], j.along[1], k as f64 / n as f64))
                .filter(|a| *a > 0.0 && *a < long),
        );
    }
    for (s, _, _) in &lifts {
        let r = way.get(*s).1;
        at.extend(
            [-1.5, -0.8, -0.2, 0.4, 1.0]
                .map(|k| s + k * r)
                .into_iter()
                .filter(|a| *a > 0.0 && *a < long),
        );
    }
    if !lifts.is_empty() || !mine.is_empty() {
        at.sort_by(f64::total_cmp);
        let mut last = f64::MIN;
        let least = mine.iter().fold(body * 0.35, |a, j| a.min((j.r * 0.30).max(0.011)));
        at.retain(|a| {
            let good = a - last > least || *a >= long;
            if good {
                last = *a;
            }
            good
        });
    }
    if b.wild > 0.0 && own.is_none() && mine.is_empty() && fit.detail > 0.6 {
        // One more where it bends, so that it has no corners.
        let mut more = Vec::new();
        for w in at.windows(2) {
            let half = (w[0] + w[1]) * 0.5;
            let [a, m, c] = [w[0], half, w[1]].map(|s| way.get(s).0);
            if (m - a).unit().dot((c - m).unit()) < 0.965 && way.get(half).1 > 0.0036 {
                more.push(half);
            }
        }
        if !more.is_empty() {
            at.extend(more);
            at.sort_by(f64::total_cmp);
        }
    }
    let rings = at.len();
    let r0 = way.get((start + long * 0.02).min(long)).1.max(1e-4);
    let around = if trunk { s.trunk.r } else { r0 };
    let times = if strong { fit.turns } else { (TAU * around / fit.wide).round().max(1.0) };
    let tile = TAU * around / times;

    let mut p: Vec<V> = Vec::with_capacity(rings * (round + 1));
    let mut w = Vec::with_capacity(rings);
    let mut u: Option<V> = None;
    for (k, a) in at.iter().enumerate() {
        let (c, r, sway) = way.get(*a);
        let e = (long * 0.01).max(1e-4);
        let t = (way.get((a + e).min(long)).0 - way.get((a - e).max(0.0)).0).unit();
        let across = u.map_or_else(|| beside(t), |u| u.across(t).unit());
        u = Some(across);
        let up = t.cross(across);
        let mut r = r;
        if k + 1 == rings {
            r *= if b.torn { 0.8 } else { 0.25 };
        }
        if let (true, Some((par, at))) = (collar > 0, parent) {
            // Never as wide as what it grows on.
            let most = (par.r[at] * 0.92 / r).max(1.02);
            r *= [1.75_f64, 1.32, 1.10, 1.0].get(k).copied().unwrap_or(1.0).min(most);
        }
        for j in 0..=round {
            let o = (j % round) as f64 / round as f64 * TAU;
            let way = across * o.cos() + up * o.sin();
            let lift: f64 = lifts
                .iter()
                .map(|(at, d, k)| {
                    let up = (a - at) / (r * if a < at { 1.9 } else { 1.0 });
                    0.55 * k * (-up * up).exp() * way.dot(*d).max(0.0).powi(2)
                })
                .fold(0.0, f64::max);
            // Its foot is as round as the joint takes it to be.
            let own = own.map_or(1.0, |j| smooth(j.out, j.out + 5.0 * j.r, *a));
            let form = 1.0 + (girth(s, trunk, way, c.y, r, o, *a) - 1.0) * own;
            let mut q = c + way * (r * (form + lift));
            if let (0, true, Some((par, at))) = (k, collar > 0, parent) {
                q = on_skin(par, at, q, first, r);
            }
            p.push(q);
        }
        w.push(sway);
    }
    let base = out.p.len() as u32;
    let wide = round + 1;
    let mut skin = Vec::with_capacity(p.len());
    for k in 0..rings {
        for j in 0..=round {
            let get = |k: usize, j: usize| p[k * wide + j];
            let along = get((k + 1).min(rings - 1), j) - get(k.saturating_sub(1), j);
            let (l, r) =
                (if j == 0 { round - 1 } else { j - 1 }, if j == round { 1 } else { j + 1 });
            let mut n = (get(k, r) - get(k, l)).cross(along).unit();
            if let (true, true, Some((par, at))) = (collar > 0, k < 2, parent) {
                let c = par.p[at];
                let skin = (get(k, j) - c).across(tangent(par, at)).unit();
                n = n.lerp(skin, if k == 0 { 0.92 } else { 0.35 }).unit();
            }
            skin.push((get(k, j), n));
        }
    }
    let joined = own.iter().map(|j| (*j, true)).chain(mine.iter().map(|j| (*j, false)));
    for (joint, limb) in joined {
        for (k, a) in at.iter().enumerate() {
            let near = if limb {
                *a < joint.out + joint.soft
            } else {
                *a > joint.along[0] && *a < joint.along[1]
            };
            for q in skin[k * wide..(k + 1) * wide].iter_mut().filter(|_| near) {
                *q = joint.draw(s, limb, q.0, q.1).unwrap_or(*q);
            }
        }
    }
    let start = [hash(i as i64, 1, s.seed as i64), hash(i as i64, 2, s.seed as i64)];
    for (k, a) in at.iter().enumerate() {
        for j in 0..=round {
            let x = j as f64 / round as f64 * times + start[0];
            let y = -(a / tile) / if strong { fit.tall } else { 1.0 } + start[1];
            let sway = Sway { bough: w[k], limb: b.limb, leaf: 0.0, own: 0.0 };
            let (q, n) = skin[k * wide + j];
            out.point(q, n, [x, y], sway);
        }
    }
    for k in 0..rings as u32 - 1 {
        for j in 0..round as u32 {
            let a = base + k * wide as u32 + j;
            let c = a + wide as u32;
            out.q.push([a, a + 1, c + 1, c]);
        }
    }
}

/// Strong limbs lift the wood round the place where they leave: where along
/// the branch, to which side, and how strong they are beside it.
pub fn lifts(g: &Grown, i: usize, way: &Way<'_>) -> Vec<(f64, V, f64)> {
    let b = &g.branches[i];
    let mut out = Vec::new();
    for c in g.branches.iter().filter(|c| c.p.len() > 2) {
        let Some((_, k)) = c.on.filter(|(on, _)| *on == i) else { continue };
        let r = c.r[1];
        if r > b.r[k] * 0.3 && r > 0.02 {
            let far = (c.p.len() - 1).min(3);
            let d = (c.p[far] - b.p[k]).across(tangent(b, k)).unit();
            out.push((way.at[k] + b.r[k] * 0.7, d, r / b.r[k]));
        }
    }
    out
}

fn tangent(b: &Branch, k: usize) -> V {
    (b.p[(k + 1).min(b.p.len() - 1)] - b.p[k.saturating_sub(1)]).unit()
}

/// The place on a parent's skin beside `q`, a little below it.
fn on_skin(b: &Branch, k: usize, q: V, way: V, r: f64) -> V {
    let along = tangent(b, k);
    let d = q - b.p[k];
    let far = d.dot(along).clamp(-r * 3.2, r * 3.2);
    let side = d.across(along);
    // Never round to the other side of a thin parent.
    let side = side.unit() + way.across(along).unit() * 0.35;
    let next = if far > 0.0 { (k + 1).min(b.p.len() - 1) } else { k.saturating_sub(1) };
    let gap = (b.p[next] - b.p[k]).len().max(1e-6);
    let thick = mix(b.r[k], b.r[next], (far.abs() / gap).min(1.0));
    let mid = b.p[k].lerp(b.p[next], (far.abs() / gap).min(1.0));
    mid + side.unit() * (thick.min(b.r[k]) * 0.88)
}

/// How much wider or narrower wood is on one side: roots at the foot, flutes,
/// a belly, and that nothing grown is quite round.
pub fn girth(s: &Spec, trunk: bool, way: V, y: f64, r: f64, o: f64, a: f64) -> f64 {
    let mut k = 1.0;
    if r > 0.03 {
        let x = a / (r * 5.0);
        let lump = wave(o * 1.6 + x, 11) * 0.6 + wave(-o * 1.1 + x * 1.7, 12) * 0.4;
        // The same at both ends of the round.
        let ends = smooth(0.0, 0.7, o) * smooth(TAU, TAU - 0.7, o);
        k += if trunk { 0.07 } else { 0.045 } * lump * ends;
    }
    if !trunk {
        return k;
    }
    let t = &s.trunk;
    let round = way.z.atan2(way.x);
    if t.belly > 0.0 {
        let share = (y / (s.height * t.fork)).clamp(0.0, 1.0);
        k *= 1.0 + t.belly * (share * std::f64::consts::PI).sin().max(0.0).powf(0.8);
    }
    if t.flutes > 0.0 {
        let turns = round * 5.0 + y / t.r * t.twist;
        k += t.flutes * (0.16 * turns.sin() + 0.09 * (round * 8.0 - y / t.r * t.twist * 1.3).sin());
    }
    k
}
