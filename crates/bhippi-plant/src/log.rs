//! Dead wood: a stump with its rings, a trunk that lies on the ground.

use std::f64::consts::{PI, TAU};

use crate::bark::Relief;
use crate::flowers::turned;
use crate::grow::{Branch, Grown, Shoot, swayed};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::pic::{Picture, rows};
use crate::spec::*;

/// The trunk, and as shoots the places where fungi sit.
pub fn grow(s: &Spec) -> Result<Grown, String> {
    let l = s.log.as_ref().ok_or("the habit log needs `log`")?;
    let mut g = Grown { step: 0.05, ..Grown::default() };
    let mut rng = Rng::part(s.seed, 1);
    let r = s.trunk.r;
    let mut b = Branch { cut: true, ..Branch::default() };
    let steps = 24;
    let lies = l.long > 0.0;
    let bend = s.trunk.bend.to_radians() * if lies { l.long * 0.25 } else { s.height * 0.2 };
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let w = wave(t * 1.7 + 3.0, s.seed as i64);
        let thick = r * mix(1.0, l.thin, t);
        let p = if lies {
            v((t - 0.5) * l.long, thick * 0.84, w * bend)
        } else {
            v(w * bend * t, mix(-(0.35 * r + 0.06), s.height, t), 0.0)
        };
        b.p.push(p);
        b.r.push(if lies {
            thick * (1.0 + 0.05 * wave(t * 5.0, s.seed as i64 + 3))
        } else {
            thick
        });
    }
    g.branches.push(b);
    let n = s.fruit.as_ref().map_or(0, |f| f.n.div_ceil(f.bunch.max(1)));
    for _ in 0..n {
        let t = rng.from(0.12, 0.88);
        let (at, out) = if lies {
            let side = if rng.next() < 0.5 { 1.0 } else { -1.0 };
            let a = rng.from(-0.1, 0.8);
            let out = v(0.0, a.sin(), side * a.cos());
            let k = (t * steps as f64) as usize;
            (g.branches[0].p[k] + out * g.branches[0].r[k], out)
        } else {
            let a = rng.next() * TAU;
            let out = v(a.cos(), 0.0, a.sin());
            (out * (r * 1.02) + Y * (s.height * mix(0.25, 0.85, t)), out)
        };
        g.shoots.push(Shoot { at, dir: out, out, long: 0.05, seen: 1.0, ..Shoot::default() });
    }
    swayed(&mut g.branches);
    g.branches.iter_mut().flat_map(|b| &mut b.sway).for_each(|w| *w = 0.0);
    Ok(g)
}

/// Where the bark has come off: above 0.
fn off(l: &Log, along: f64, round: f64, seed: u64) -> f64 {
    let n = noise(along * 1.5 + 50.0, round / TAU * 3.0, 9999, 3, seed as i64) * 0.65
        + noise(along * 5.0 + 50.0, round / TAU * 9.0, 9999, 9, seed as i64 + 1) * 0.25
        + noise(along * 17.0 + 50.0, round / TAU * 28.0, 9999, 28, seed as i64 + 2) * 0.12;
    n - (0.80 - 0.62 * l.bare)
}

/// Splinters of a broken end, in metres along the trunk.
fn jag(round: f64, deep: f64, r: f64, seed: i64) -> f64 {
    // The break runs up one side of the trunk, splinters stand along it.
    let slope = 0.5 + 0.5 * (round + hash(seed, 5, 1) * TAU).cos();
    let one = |n: f64, k: i64| {
        let x = round / TAU * n + deep * 1.7;
        let own = hash((x.floor() as i64).rem_euclid(n as i64), (deep * 9.0) as i64, seed + k);
        // Flat on one side, steep on the other.
        let f = x.fract();
        let edge = (f / 0.72).min((1.0 - f) / 0.28);
        own * own * edge.powf(0.7)
    };
    let n = slope * 0.55
        + one(13.0, 1) * 0.55
        + one(31.0, 2) * 0.35
        + noise(round / TAU * 7.0, deep * 4.0 + 9.0, 7, 999, seed) * 0.35;
    (n - 0.55) * r * 1.35 * (1.0 - 0.45 * deep)
}

/// Makes the lying trunk: its bark, what is bare, and the outlines of both
/// ends.
pub fn lie(
    s: &Spec,
    l: &Log,
    g: &Grown,
    (relief, wide, turns, tall): (&Relief, f64, f64, f64),
    detail: f64,
    [bark, bare, stubs]: [&mut Mesh; 3],
) -> Vec<(Vec<V>, V, bool)> {
    let b = &g.branches[0];
    let last = b.p.len() - 1;
    let near = detail > 0.6;
    let n = if near { 108 } else { 18 };
    let steps = ((l.long / if near { 0.042 } else { 0.30 }) as usize).max(3);
    let mut all: Vec<Vec<V>> = Vec::new();
    let mut far = Vec::new();
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let x = (t * last as f64).min(last as f64 - 1e-6);
        let i = x as usize;
        let c = b.p[i].lerp(b.p[i + 1], x - i as f64);
        let r = mix(b.r[i], b.r[i + 1], x - i as f64);
        let along = t * l.long;
        far.push(along);
        let row = (0..n).map(|j| {
            let o = j as f64 / n as f64 * TAU;
            // The middle of the picture, the damp side, looks up.
            let way = Y * -o.cos() + v(0.0, 0.0, o.sin());
            let mut h = 0.0;
            if near {
                let u = j as f64 / n as f64 * turns;
                h = relief.at(u, along / (wide * tall))
                    - 0.012 * smooth(0.0, 0.05, off(l, along, o, s.seed));
            }
            let form = 1.0 + 0.035 * (o * 2.0 + 1.0).cos() + 0.02 * wave(along * 1.3 + o.sin(), 4);
            let torn = [(l.torn[0], 1.0 - t, -1.0), (l.torn[1], t, 1.0)]
                .iter()
                .map(|(on, t, way)| {
                    if *on {
                        way * jag(o, 0.0, r, s.seed as i64)
                            * smooth(1.0 - 2.5 / steps as f64, 1.0, *t)
                    } else {
                        0.0
                    }
                })
                .sum::<f64>();
            c + way * (r * form + h) + v(torn, 0.0, 0.0)
        });
        all.push(row.collect());
    }
    let uv = |k: usize, j: usize| [j as f64 / n as f64 * turns, 1.0 - far[k] / (wide * tall)];
    bark.loft(&all, uv, |_| Sway::default());
    if l.bare > 0.0 && near {
        let half = l.long * 0.5;
        let out = bark.split(|p| {
            let c = ((p.x + half) / l.long * last as f64).clamp(0.0, last as f64) as usize;
            let d = p - b.p[c];
            off(l, p.x + half, d.z.atan2(-d.y).rem_euclid(TAU), s.seed) > 0.02
        });
        bare.join(out);
    }
    // What is left of its limbs.
    let mut rng = Rng::part(s.seed, 6);
    for _ in 0..l.stubs {
        let k = ((rng.from(0.25, 0.95)) * last as f64) as usize;
        let a = rng.from(-0.9, 0.9);
        let out = (v(0.0, a.cos(), a.sin()) + v(rng.from(0.2, 0.7), 0.0, 0.0)).unit();
        let (r, long) = (b.r[k] * rng.from(0.14, 0.26), rng.from(0.08, 0.42));
        let end = long + r * 2.0;
        let line = [
            [r * 1.9, 0.0],
            [r * 1.25, r * 0.9],
            [r, r * 2.4],
            [r * 0.92, end],
            [r * 0.62, end + r * 0.5],
            [r * 0.36, end + r * 1.5],
            [r * 0.05, end + r * 2.1],
        ];
        let from = b.p[k] + out * (b.r[k] * 0.90);
        let base = stubs.p.len();
        let uv = |x: f64, y: f64| [x, y * (long + r * 3.0) / (TAU * r).max(0.05)];
        turned(stubs, &line, from, out, 1.0, if near { 12 } else { 5 }, uv, Sway::default());
        // They broke, so no end is like another.
        let lean = rng.way().across(out) * r;
        for i in base..stubs.p.len() {
            let far = ((stubs.p[i] - from).dot(out) - end * 0.96) / (r * 2.0);
            if far > 0.0 {
                let p = stubs.p[i];
                let n =
                    noise(p.x * 0.9 / r + 60.0, p.z * 0.9 / r + 60.0, 9999, 9999, i as i64 / 40);
                stubs.p[i] += lean * (far * 0.9) + out * ((n - 0.6) * r * 1.6 * (1.0 - far * 0.5));
            }
        }
    }
    vec![
        (all[0].clone(), v(-1.0, 0.0, 0.0), l.torn[0]),
        (all[steps].clone(), v(1.0, 0.0, 0.0), l.torn[1]),
    ]
}

/// The outline a trunk's mesh ends with; torn along the break if it broke off
/// (`torn`: its radius there).
pub fn end_of(m: &mut Mesh, torn: Option<f64>, seed: i64) -> Vec<V> {
    let last = m.p.len() - 1;
    let mut k = last;
    while k > 0 && m.uv[k - 1][0] < m.uv[k][0] && (m.p[k - 1] - m.p[k]).len() < 0.5 {
        k -= 1;
    }
    if let Some(r) = torn {
        let n = (last - k) as f64;
        for (i, p) in m.p[k..=last].iter_mut().enumerate() {
            let o = if k + i == last { 0.0 } else { (i as f64 / n * TAU).rem_euclid(TAU) };
            *p += Y * jag(o, 0.0, r, seed);
        }
    }
    m.p[k..last].to_vec()
}

/// Closes an end: rings of quads towards the middle.
pub fn cap(to: &mut Mesh, ring: &[V], axis: V, torn: bool, seed: i64) {
    let n = ring.len() / 2 * 2;
    if n < 4 {
        return;
    }
    let c = ring.iter().fold(V::default(), |a, p| a + *p) * (1.0 / ring.len() as f64);
    let r = ring.iter().map(|p| (*p - c).len()).sum::<f64>() / ring.len() as f64;
    let (base, first) = (to.p.len(), to.q.len());
    let form: &[f64] =
        if n < 20 { &[1.0, 0.5] } else { &[1.0, 0.955, 0.86, 0.72, 0.56, 0.40, 0.24, 0.12] };
    for (k, f) in form.iter().enumerate() {
        for (j, rim) in ring.iter().take(n).enumerate() {
            let o = j as f64 / n as f64 * TAU;
            let h = match () {
                () if k == 0 => 0.0,
                () if torn => jag(o, 1.0 - f, r, seed) - jag(o, 0.0, r, seed) * f.powi(4),
                () => {
                    -0.004
                        + 0.003
                            * noise(f * o.cos() * 4.0 + 9.0, f * o.sin() * 4.0 + 9.0, 99, 99, seed)
                }
            };
            let p = c + (*rim - c) * *f + axis * h;
            let uv = [0.5 + 0.48 * f * o.cos(), 0.5 + 0.48 * f * o.sin()];
            to.point(p, V::default(), uv, Sway::default());
        }
    }
    let id = |k: usize, j: usize| (base + k * n + j % n) as u32;
    for k in 0..form.len() - 1 {
        for j in 0..n {
            to.q.push([id(k, j), id(k, j + 1), id(k + 1, j + 1), id(k + 1, j)]);
        }
    }
    let k = form.len() - 1;
    for j in 0..n / 2 - 1 {
        to.q.push([id(k, j), id(k, j + 1), id(k, n - j - 1), id(k, n - j)]);
    }
    to.lit(base, first, Some(axis));
}

/// Cut wood seen from its end: rings, cracks from the middle, the bark's rim.
pub fn cut(l: &Log, r: f64, seed: u64) -> Result<[Picture; 2], String> {
    let (wood, heart) = (hex(&l.wood)?, hex(&l.heart)?);
    let grey = [0.20, 0.185, 0.165];
    let n = 768;
    let seed = seed as i64;
    let cracks: Vec<[f64; 3]> = (0..l.cracks)
        .map(|i| {
            let h = |k: i64| hash(i as i64, k, seed);
            [h(1) * TAU, 0.05 + 0.5 * h(2) * h(3), 0.4 + 0.6 * h(4)]
        })
        .collect();
    let many = (r / 0.0042).clamp(12.0, 90.0);
    let place = |x: f64, y: f64| {
        let a = y.atan2(x);
        let raw = (x * x + y * y).sqrt() / 0.96;
        let bent = noise(x * 2.2 + 20.0, y * 2.2 + 20.0, 99, 99, seed) - 0.5;
        let rr = (raw + bent * 0.10 * raw.min(1.0 - raw).max(0.0) * 2.0).max(0.0);
        // Wide years and narrow ones.
        let k = rr * many + 2.2 * noise(rr * many * 0.21 + 9.0, 3.0, 999, 999, seed + 1);
        let f = k.fract();
        let late = smooth(0.45, 0.92, f) * (1.0 - smooth(0.93, 1.0, f));
        let mut split = 0.0_f64;
        for [at, from, w] in &cracks {
            let off =
                wrap(a - at - 0.10 * (noise(rr * 5.0 + 9.0, *at * 9.0, 99, 99, seed + 2) - 0.5));
            let wide = w * 0.030 * smooth(*from, 1.0, rr) + 0.0015;
            if rr > *from {
                split = split.max(1.0 - smooth(wide * 0.6, wide, off.abs() * rr));
            }
        }
        (rr, late, split)
    };
    let at = |i: usize, n: usize| (i as f64 + 0.5) / n as f64 * 2.0 - 1.0;
    let mut color = Picture::new(n, n);
    rows(&mut color.px, n, |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            let (x, y) = (at(i, n) / 0.96, -at(j, n) / 0.96);
            let (rr, late, split) = place(x, y);
            let slow = noise(x * 3.0 + 40.0, y * 3.0 + 40.0, 999, 999, seed + 5);
            let fine = noise(x * 90.0 + 400.0, y * 90.0 + 400.0, 9999, 9999, seed + 6);
            let inner = 1.0 - smooth(0.44, 0.52, rr + (slow - 0.5) * 0.16);
            let mut c = [0, 1, 2].map(|k| mix(wood[k], heart[k], inner));
            c = c.map(|c| c * (1.0 - 0.42 * late) * (0.84 + 0.32 * fine));
            let old = l.weather * (0.55 + 0.9 * (slow - 0.3)).clamp(0.0, 1.0);
            c = [0, 1, 2]
                .map(|k| mix(c[k], grey[k] * (1.0 - 0.35 * late) * (0.8 + 0.4 * fine), old));
            let rot = smooth(0.62, 0.80, noise(x * 4.0 + 70.0, y * 4.0 + 70.0, 999, 999, seed + 7));
            c = c.map(|c| c * (1.0 - 0.45 * rot * l.weather));
            c = c.map(|c| c * (1.0 - 0.88 * split));
            if rr > 0.945 {
                let t = smooth(0.945, 0.955, rr);
                let layers = noise(rr * 160.0, (y.atan2(x) + 4.0) * 7.0, 9999, 9999, seed + 8);
                let bark = [0.075, 0.050, 0.034].map(|c| c * (0.6 + 0.9 * layers));
                c = [0, 1, 2].map(|k| mix(c[k], bark[k], t));
            }
            *o = c.map(|c| c as f32);
        }
    });
    let mut normal = Picture::new(n, n);
    rows(&mut normal.px, n, |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            let e = 2.0 / n as f64;
            let high = |x: f64, y: f64| {
                let (rr, late, split) = place(x, y);
                let saw = ((x * 0.8 + y * 0.6) * 90.0).sin() * 0.00035;
                late * 0.0009 + saw - split * 0.010 + if rr > 0.95 { 0.002 } else { 0.0 }
            };
            let (x, y) = (at(i, n) / 0.96, -at(j, n) / 0.96);
            let m = 2.0 * e * r.max(0.05);
            let dx = (high(x + e, y) - high(x - e, y)) / m;
            let dy = (high(x, y + e) - high(x, y - e)) / m;
            let q = v(-dx, -dy, 1.0).unit();
            *o = [q.x, q.y, q.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    Ok([color, normal])
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
