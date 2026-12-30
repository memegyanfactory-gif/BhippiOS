//! A trunk near by: its large ridges stand in its shape, its foot runs out
//! into rounded roots that sink into the ground, and one picture of bark goes
//! once round it.

use std::f64::consts::TAU;

use crate::bark::Relief;
use crate::grow::{Grown, root_at, wrap};
use crate::joint::Joint;
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::spec::Spec;
use crate::wood::{Way, girth, lifts, sides};

/// How a trunk is meshed.
pub struct Fit<'a> {
    /// The ridges of its bark, and from one to the next, in metres.
    pub relief: Option<(&'a Relief, [f64; 2])>,
    /// Those of its first turn, where that has another bark.
    pub low: Option<&'a Relief>,
    /// How often one picture goes round it, and how much higher than wide it
    /// is.
    pub turn: f64,
    pub tall: f64,
    pub detail: f64,
}

/// One root at the foot, in shares of the trunk's radius.
struct Root {
    way: f64,
    /// How far it runs out at the ground, how high up the trunk it begins,
    /// half its width, and how it bends to the side.
    far: f64,
    high: f64,
    wide: f64,
    curl: f64,
}

fn roots(s: &Spec) -> Vec<Root> {
    let t = &s.trunk;
    if t.flare <= 0.0 || t.stems > 1 {
        return Vec::new();
    }
    let mut rng = Rng::part(s.seed, 5);
    (0..t.roots)
        .map(|i| {
            // Two or three strong ones, the others weaker.
            let strong = if i % 3 == 0 { rng.from(0.85, 1.20) } else { rng.from(0.35, 0.80) };
            Root {
                way: root_at(s, i),
                far: (0.40 + 1.45 * strong) * t.flare,
                high: (0.9 + 1.6 * strong) * (0.55 + 0.55 * t.flare),
                wide: rng.from(0.21, 0.29) * (0.7 + 0.4 * strong),
                curl: rng.near() * 0.45,
            }
        })
        .collect()
}

/// How far out the skin is at a height above the ground, in metres.
fn skin(s: &Spec, roots: &[Root], body: f64, r: f64, h: f64, round: f64) -> f64 {
    let t = &s.trunk;
    let x = (h / r).max(-0.35);
    let body = body
        * (1.0 + t.flare * (0.13 * (-x.max(0.0) / 1.7).exp() + 0.17 * (-x / 0.55).exp().min(1.6)));
    const P: i32 = 6;
    let mut all = body.powi(P);
    for q in roots {
        // Its back sinks steeply at first, then runs flat into the ground.
        let up = 1.0 - x / q.high;
        if up <= 0.0 {
            continue;
        }
        // Out there it lies on the ground like a rope and then dives.
        let nose = (1.0 - (x.max(0.0) / (0.10 * q.high)).min(1.0).powi(2)).sqrt();
        let out = 0.74 * up.powf(2.8) + 0.26 * nose;
        let far = r * (0.86 + q.far * out.min(1.35));
        let wide = (q.wide * r / (0.70 * far)).min(0.62) * (1.0 + 0.25 * (1.0 - out.min(1.0)));
        let off = wrap(round - q.way - q.curl * out.min(1.2)) / wide;
        if off.abs() < 1.0 {
            all += (far * (1.0 - off * off).sqrt()).powi(P);
        }
    }
    all.powf(1.0 / f64::from(P))
}

struct Ring {
    p: Vec<V>,
    n: Vec<V>,
    uv: Vec<[f64; 2]>,
    sway: f64,
    round: f64,
    /// How much of the ridges stands in the shape.
    ridges: f64,
}

/// The trunk into `out`; its first turn above the ground into `foot`.
pub fn mesh(
    g: &Grown,
    i: usize,
    s: &Spec,
    fit: &Fit<'_>,
    all: &[Joint],
    foot: &mut Mesh,
    out: &mut Mesh,
) {
    let b = &g.branches[i];
    let way = Way::new(b);
    let long = way.long();
    let r0 = s.trunk.r;
    let around = TAU * r0;
    let roots = roots(s);

    // How many quads round it: four to a ridge near by, a third of that above.
    let (mut wide, mut close, mut by) = (sides(r0 * 1.15, fit.detail), 0.0, 0.0);
    if fit.detail > 0.6 && r0 > 0.06 {
        wide = if r0 > 0.16 { 72 } else { 48 };
        by = (r0 * 0.45).max(0.05);
        close = r0 * 3.2;
    }
    if let Some((_, gap)) = fit.relief {
        let n = ((around / (gap[0] / 3.7) / 3.0).round() as usize * 3).clamp(60, 246);
        by = (gap[1] / 5.0).clamp(0.030, 0.055).max(around / n as f64);
        close = (s.height * s.trunk.fork - r0).min(2.9).min(around * 1.6).max(r0 * 3.0);
        wide = n;
    }
    let ground = |a: f64| way.get(a).0.y;
    let mut zero = 0.0;
    while ground(zero) < 0.0 && zero < long {
        zero += 0.004;
    }
    let mut at = vec![0.0, zero * 0.55, zero];
    let mut step = (0.030 * r0).max(0.008) / fit.detail.sqrt();
    let old = |r: f64, y: f64| {
        let k = (r * 2.3).clamp(g.step * 1.25, 0.5_f64.max(g.step * 1.25)) / fit.detail.sqrt();
        k.min(0.06 + 0.32 * y.max(0.0)).max(r0 * 0.16)
    };
    let mut last_close = 0;
    loop {
        let from = at[at.len() - 1];
        let (p, r, _) = way.get(from);
        let most = if p.y < close { by } else { old(r, p.y) };
        step = (step * 1.24).min(most);
        if p.y < close {
            last_close = at.len();
        } else if by > 0.0 && step < old(r, p.y) {
            step = old(r, p.y).min(step * 2.2);
        }
        if from + step * 1.35 >= long {
            break;
        }
        at.push(from + step);
    }
    at.push(long);
    let joints: Vec<&Joint> = all.iter().filter(|j| j.parent == i).collect();
    let mut lifts = lifts(g, i, &way);
    lifts.retain(|l| !joints.iter().any(|j| (l.2 - j.r / way.get(l.0).1).abs() < 0.12));
    let mut more: Vec<f64> = Vec::new();
    for j in &joints {
        let n = ((j.along[1] - j.along[0]) / (j.r * 0.40).max(0.030)).ceil() as usize;
        more.extend(
            (0..=n)
                .map(|k| mix(j.along[0], j.along[1], k as f64 / n as f64))
                .filter(|a| *a > at[last_close] && *a < long),
        );
    }
    for (s, _, _) in &lifts {
        let (p, r, _) = way.get(*s);
        if p.y > close {
            more.extend(
                [-1.5, -0.8, -0.2, 0.4, 1.0]
                    .map(|k| s + k * r)
                    .into_iter()
                    .filter(|a| *a > at[last_close] && *a < long),
            );
        }
    }
    if !more.is_empty() {
        let upper = at.split_off(last_close + 1);
        more.extend(upper);
        more.sort_by(f64::total_cmp);
        let least = joints.iter().fold(r0 * 0.30, |a, j| a.min((j.r * 0.28).max(0.022)));
        for a in more {
            if a >= long || a - at[at.len() - 1] > least {
                at.push(a);
            }
        }
        if at[at.len() - 1] < long {
            at.push(long);
        }
    }

    // The smooth skin.
    let mut rings: Vec<Ring> = Vec::with_capacity(at.len());
    let mut side: Option<V> = None;
    for (k, a) in at.iter().enumerate() {
        let (c, r, sway) = way.get(*a);
        let e = (long * 0.01).max(1e-4);
        let t = (way.get((a + e).min(long)).0 - way.get((a - e).max(0.0)).0).unit();
        // Its foot lies level.
        let t = Y.lerp(t, smooth(0.0, r0 * 3.0, c.y)).unit();
        let across = side.map_or_else(|| v(1.0, 0.0, 0.0).across(t).unit(), |u| u.across(t).unit());
        side = Some(across);
        let up = t.cross(across);
        let r = match () {
            () if k + 1 < at.len() || b.cut => r,
            () if b.torn => r * 0.8,
            () => r * 0.25,
        };
        let near = c.y < close && by > 0.0;
        let n = if near || k <= last_close && by > 0.0 {
            wide
        } else if by > 0.0 {
            wide / 3
        } else {
            wide
        };
        let far = |o: f64| {
            let way = across * o.cos() + up * o.sin();
            let lift: f64 = (lifts.iter())
                .map(|(at, d, k)| {
                    let up = (a - at) / (r * if a < at { 1.9 } else { 1.0 });
                    0.55 * k * (-up * up).exp() * way.dot(*d).max(0.0).powi(2)
                })
                .fold(0.0, f64::max);
            let body = r * (girth(s, true, way, c.y, r, o, *a) + lift);
            let round = way.z.atan2(way.x);
            (way, if c.y < r0 * 4.0 { skin(s, &roots, body, r0, c.y, round) } else { body })
        };
        // Low down points lie as far from one another along the outline.
        let low = smooth(r0 * 1.7, 0.0, c.y) * if roots.is_empty() { 0.0 } else { 0.85 };
        let mut turns: Vec<f64> = (0..=n).map(|j| j as f64 / n as f64 * TAU).collect();
        if low > 0.0 {
            let m = n * 4;
            let mut sum = vec![0.0];
            let mut before = far(0.0);
            for j in 1..=m {
                let now = far((j % m) as f64 / m as f64 * TAU);
                sum.push(sum[j - 1] + (now.0 * now.1 - before.0 * before.1).len());
                before = now;
            }
            let all = sum[m];
            let mut j = 0;
            for (q, o) in turns.iter_mut().enumerate().take(n).skip(1) {
                // Half by angle, half by length.
                let want = q as f64 / n as f64;
                let share = |j: usize| mix(j as f64 / m as f64, sum[j] / all, low);
                while j + 1 < m && share(j + 1) < want {
                    j += 1;
                }
                let t = ((want - share(j)) / (share(j + 1) - share(j)).max(1e-9)).clamp(0.0, 1.0);
                *o = (j as f64 + t) / m as f64 * TAU;
            }
        }
        turns[n] = 0.0;
        let p: Vec<V> = turns.iter().map(|o| far(*o)).map(|(way, x)| c + way * x).collect();
        let round: f64 = p.windows(2).map(|w| (w[1] - w[0]).len()).sum();
        rings.push(Ring {
            n: vec![Y; p.len()],
            uv: vec![[0.0; 2]; p.len()],
            p,
            sway,
            round,
            ridges: 0.0,
        });
    }
    let count = rings.len();
    for k in 0..count {
        let n = rings[k].p.len() - 1;
        for j in 0..=n {
            let get = |k: usize| {
                let m = rings[k].p.len() - 1;
                let x = j as f64 / n as f64 * m as f64;
                let q = (x.floor() as usize).min(m - 1);
                rings[k].p[q].lerp(rings[k].p[q + 1], x - q as f64)
            };
            let along = get((k + 1).min(count - 1)) - get(k.saturating_sub(1));
            let (l, r) = (if j == 0 { n - 1 } else { j - 1 }, if j == n { 1 } else { j + 1 });
            rings[k].n[j] = (rings[k].p[r] - rings[k].p[l]).cross(along).unit();
        }
    }
    // The picture: as long as wide everywhere, laid from a place above the
    // roots both ways.
    let first = rings
        .iter()
        .position(|q| q.p[0].y.min(q.p[q.p.len() / 2].y) > r0 * 2.2)
        .unwrap_or(1)
        .min(count - 1);
    let size = |k: usize| rings[k].round / fit.turn;
    let mut vs: Vec<Vec<f64>> = rings.iter().map(|q| vec![0.0; q.p.len()]).collect();
    let mid = |k: usize| {
        rings[k].p[..rings[k].p.len() - 1].iter().fold(V::default(), |a, p| a + *p)
            * (1.0 / (rings[k].p.len() - 1) as f64)
    };
    for k in first + 1..count {
        let by = (mid(k) - mid(k - 1)).len() / ((size(k) + size(k - 1)) * 0.5);
        let to = vs[k - 1][0] + by;
        vs[k].iter_mut().for_each(|x| *x = to);
    }
    for k in (0..first).rev() {
        for j in 0..rings[k].p.len() {
            let by = (rings[k + 1].p[j] - rings[k].p[j]).len() / ((size(k) + size(k + 1)) * 0.5);
            vs[k][j] = vs[k + 1][j] - by;
        }
    }
    for joint in &joints {
        for (k, a) in at.iter().enumerate() {
            if *a < joint.along[0] || *a > joint.along[1] {
                continue;
            }
            let q = &mut rings[k];
            for (p, n) in q.p.iter_mut().zip(&mut q.n) {
                (*p, *n) = joint.draw(s, false, *p, *n).unwrap_or((*p, *n));
            }
        }
    }
    // The ground lies where the picture begins.
    let level = at.iter().position(|a| *a >= zero).unwrap_or(0);
    let least = vs[level].iter().copied().fold(f64::MAX, f64::min);
    for q in &mut vs {
        q.iter_mut().for_each(|x| *x -= least);
    }
    for (k, q) in rings.iter_mut().enumerate() {
        let n = q.p.len() - 1;
        let y = q.p[0].y;
        q.ridges = if by > 0.0 && k <= last_close {
            smooth(0.0, 3.0, (last_close - k) as f64) * smooth(-0.02, 0.05, y).max(0.35)
        } else {
            0.0
        };
        for j in 0..=n {
            // The first turn is a picture of its own, so it keeps its place.
            q.uv[j] = [j as f64 / n as f64, vs[k][j]];
            if let (Some((relief, _)), true) = (fit.relief, q.ridges > 0.0) {
                let relief = fit.low.filter(|_| q.uv[0][1] <= fit.tall).unwrap_or(relief);
                let h =
                    relief.at(q.uv[j][0] * fit.turn, q.uv[j][1] / fit.tall) * q.ridges * q.round
                        / around;
                q.p[j] += q.n[j] * h;
            }
        }
    }

    let mut lay = |to: &mut Mesh, k: usize| -> Vec<u32> {
        let q = &rings[k];
        let sway = Sway { bough: q.sway, limb: b.limb, leaf: 0.0, own: 0.0 };
        (0..q.p.len())
            .map(|j| {
                // Below the ground the picture does not start again.
                let v = (1.0 - q.uv[j][1] / fit.tall).min(0.995);
                to.point(q.p[j], q.n[j], [q.uv[j][0] * fit.turn, v], sway)
            })
            .collect()
    };
    let split = (0..count).rfind(|k| vs[*k][0] <= fit.tall).unwrap_or(0).max(first);
    let mut below = lay(foot, 0);
    for k in 1..count {
        let to = if k <= split { &mut *foot } else { &mut *out };
        if k == split + 1 {
            below = lay(to, k - 1);
        }
        let above = lay(to, k);
        join(to, &below, &above);
        below = above;
    }
}

/// Quads between two rings; where the upper one has a third of the points,
/// four to each of its own.
fn join(to: &mut Mesh, a: &[u32], b: &[u32]) {
    if a.len() == b.len() {
        for j in 0..a.len() - 1 {
            to.q.push([a[j], a[j + 1], b[j + 1], b[j]]);
        }
        return;
    }
    let half = |to: &mut Mesh, low: u32, l: u32, r: u32, t: f64| {
        let (q, l, r) = (low as usize, l as usize, r as usize);
        let p = to.p[q].lerp(to.p[l].lerp(to.p[r], t), 0.5);
        let n = to.n[q].lerp(to.n[l].lerp(to.n[r], t), 0.5).unit();
        let uv = [0, 1].map(|i| mix(to.uv[q][i], mix(to.uv[l][i], to.uv[r][i], t), 0.5));
        let w = to.w[q];
        to.point(p, n, uv, w)
    };
    for c in 0..b.len() - 1 {
        let f = [a[c * 3], a[c * 3 + 1], a[c * 3 + 2], a[c * 3 + 3]];
        let (l, r) = (b[c], b[c + 1]);
        let x = half(to, f[1], l, r, 1.0 / 3.0);
        let y = half(to, f[2], l, r, 2.0 / 3.0);
        to.q.extend([[f[0], f[1], x, l], [f[1], f[2], y, x], [f[2], f[3], r, y], [x, y, r, l]]);
    }
}
