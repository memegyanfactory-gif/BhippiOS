//! Cacti: ribbed columns with arms, balls, and flat pads one on the other.

use std::f64::consts::TAU;

use crate::grow::{Branch, Grown, Shoot, swayed};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::pic::{Picture, rows};
use crate::spec::*;

/// Its columns as branches; their tips are shoots, for flowers.
pub fn grow(s: &Spec) -> Result<Grown, String> {
    let c = s.cactus.as_ref().ok_or("the habit cactus needs `cactus`")?;
    let mut g = Grown { step: 0.05, ..Grown::default() };
    let mut rng = Rng::part(s.seed, 1);
    if c.pads > 0 {
        return Ok(g);
    }
    let r = s.trunk.r;
    let steps = 30;
    let mut b = Branch::default();
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let w = s.trunk.bend.to_radians() * s.height * 0.12;
        b.p.push(v(wave(t * 2.0, 3) * w * t, mix(-0.06, s.height, t), wave(t * 2.0, 8) * w * t));
        b.r.push(r * mix(0.84, 1.0, smooth(0.0, 0.35, t)) * mix(1.0, 0.86, smooth(0.5, 1.0, t)));
    }
    g.branches.push(b);
    for i in 0..c.arms {
        let at = (rng.from(0.34, 0.62) * steps as f64) as usize;
        let o = i as f64 * 2.399_963 + rng.near() * 0.5 + 0.4;
        let out = v(o.cos(), 0.0, o.sin());
        let r1 = r * rng.from(0.52, 0.72);
        let from = g.branches[0].p[at];
        let turn = r1 * rng.from(1.3, 1.9);
        let first = r + rng.from(0.02, 0.10);
        let up = (s.height - from.y) * rng.from(0.25, 0.85);
        let mut b = Branch { on: Some((0, at)), limb: rng.next(), ..Branch::default() };
        for k in 0..=6 {
            let t = k as f64 / 6.0;
            b.p.push(from + out * (first * t));
            b.r.push(r1 * mix(0.72, 0.84, t));
        }
        for k in 1..=8 {
            let a = k as f64 / 8.0 * std::f64::consts::FRAC_PI_2;
            b.p.push(from + out * (first + turn * a.sin()) + Y * (turn * (1.0 - a.cos())));
            b.r.push(r1 * mix(0.84, 1.0, k as f64 / 8.0));
        }
        let top = b.p[b.p.len() - 1];
        let w = rng.way() * 0.05;
        for k in 1..=12 {
            let t = k as f64 / 12.0;
            b.p.push(top + Y * (up * t) + v(w.x, 0.0, w.z) * (up * t * t));
            b.r.push(r1 * mix(1.0, 0.90, t));
        }
        g.branches.push(b);
    }
    for b in &g.branches {
        let last = b.p.len() - 1;
        let dir = (b.p[last] - b.p[last - 1]).unit();
        for k in 0..c.crown {
            let o = k as f64 * 2.399_963;
            let x = beside(dir);
            let out = x * o.cos() + dir.cross(x) * o.sin();
            let far = b.r[last] * 0.62 * ((k as f64 + 0.5) / c.crown as f64).sqrt();
            let at = b.p[last] + out * far - dir * (far * far / b.r[last] * 0.6);
            let dir = (dir + out * 0.7).unit();
            g.shoots.push(Shoot { at, dir, out, long: 0.05, seen: 1.0, ..Shoot::default() });
        }
    }
    swayed(&mut g.branches);
    g.branches.iter_mut().flat_map(|b| &mut b.sway).for_each(|w| *w *= 0.12);
    Ok(g)
}

fn spines(to: &mut Mesh, c: &Cactus, at: V, out: V, up: V, sway: Sway, rng: &mut Rng) {
    let side = out.cross(up).unit();
    let first = rng.next() * TAU;
    for i in 0..c.spines {
        let o = first + i as f64 / c.spines as f64 * TAU;
        let flat = if i == 0 { 0.25 } else { rng.from(0.7, 1.3) };
        let d = (out + (side * o.cos() + up * o.sin()) * flat).unit();
        let long = c.spine[0] * rng.from(0.6, 1.25) * if i == 0 { 1.4 } else { 1.0 };
        let across = d.cross(out).unit() * (c.spine[1] * 0.5);
        let n = d.cross(across).unit();
        let base = to.p.len() as u32;
        for (p, k) in [(at - across, 0.0), (at + across, 0.0)] {
            to.point(p, n, [k, 0.0], sway);
        }
        let end = at + d * long;
        for p in [end + across * 0.25, end - across * 0.25] {
            to.point(p, n, [0.0, 1.0], sway);
        }
        to.q.push([base, base + 1, base + 2, base + 3]);
        // They are seen from both sides.
        to.q.push([base + 3, base + 2, base + 1, base]);
    }
}

/// Its skin, and its spines.
pub fn mesh(s: &Spec, c: &Cactus, g: &Grown, far: bool) -> [Mesh; 2] {
    let (mut skin, mut thin) = (Mesh::default(), Mesh::default());
    let mut rng = Rng::part(s.seed, 4);
    if c.pads > 0 {
        pads(s, c, far, &mut skin, &mut thin, &mut rng);
        return [skin, thin];
    }
    for b in &g.branches {
        let mut far_at = vec![0.0];
        for k in 1..b.p.len() {
            far_at.push(far_at[k - 1] + (b.p[k] - b.p[k - 1]).len());
        }
        let long = far_at[far_at.len() - 1];
        let get = |d: f64| {
            let k = far_at.partition_point(|x| *x <= d).clamp(1, b.p.len() - 1);
            let t = (d - far_at[k - 1]) / (far_at[k] - far_at[k - 1]).max(1e-9);
            let at = b.p[k - 1].lerp(b.p[k], t);
            (at, mix(b.r[k - 1], b.r[k], t), mix(b.sway[k - 1], b.sway[k], t))
        };
        let top = get(long).1;
        let step = if far { 0.70 } else { 0.05_f64.min(long / 14.0) };
        let mut at = vec![0.0];
        while at[at.len() - 1] + step * 1.4 < long - top {
            at.push(at[at.len() - 1] + step);
        }
        // Its round end.
        let many = if far { 3 } else { 9 };
        for k in 0..=many {
            let a = k as f64 / many as f64 * std::f64::consts::FRAC_PI_2;
            at.push(long - top + top * a.sin() * 0.999);
        }
        let ribs =
            ((c.ribs as f64 * (b.r[b.r.len() / 2] / s.trunk.r).powf(0.6)).round() as usize).max(8);
        let each = if far { 2 } else { 4 };
        let n = ribs * each;
        let mut side: Option<V> = None;
        let mut all: Vec<Vec<V>> = Vec::new();
        for d in &at {
            let (p, r, _) = get(*d);
            let e = 0.02;
            let t = (get((d + e).min(long)).0 - get((d - e).max(0.0)).0).unit();
            let x = side.map_or_else(|| beside(t), |u| u.across(t).unit());
            side = Some(x);
            let y = t.cross(x);
            let end = ((d - (long - top)) / top).max(0.0);
            let round = (1.0 - end * end).max(0.0).sqrt().max(0.02);
            // The crown sinks in where the ribs meet.
            let sink = t * (-0.10 * top * smooth(0.75, 1.0, end));
            all.push(
                (0..n)
                    .map(|j| {
                        let o = j as f64 / n as f64 * TAU;
                        let w = [0.0, 0.60, 1.0, 0.60][(j % each) * (4 / each)];
                        let k = 1.0 - c.deep * w * (0.35 + 0.65 * round);
                        p + (x * o.cos() + y * o.sin()) * (r * round * k) + sink
                    })
                    .collect(),
            );
        }
        let sway = |k: usize| Sway { bough: get(at[k]).2, limb: b.limb, ..Sway::default() };
        let uv = |k: usize, j: usize| [j as f64 / n as f64 * ribs as f64 / 16.0, 1.0 - at[k]];
        skin.loft(&all, uv, sway);
        if far {
            continue;
        }
        // Spines on the ribs.
        for k in 0..at.len() - 2 {
            for i in 0..ribs {
                let row = i * each;
                let p = all[k][row];
                let q = all[k + 1][row];
                let c0 = get(at[k]).0;
                let up = (q - p).unit();
                let out = (p - c0).across(up).unit();
                let times = ((q - p).len() / c.gap).round().max(1.0) as usize;
                for m in 0..times {
                    if p.y < 0.03 {
                        continue;
                    }
                    let u = (m as f64 + 0.5) / times as f64;
                    spines(&mut thin, c, p.lerp(q, u), out, up, sway(k), &mut rng);
                }
            }
        }
    }
    [skin, thin]
}

/// Flat pads that grow on the rims of others.
fn pads(s: &Spec, c: &Cactus, far: bool, skin: &mut Mesh, thin: &mut Mesh, rng: &mut Rng) {
    struct Pad {
        at: V,
        up: V,
        face: V,
        size: [f64; 3],
        level: usize,
    }
    let mut todo: Vec<Pad> = Vec::new();
    for i in 0..3 {
        let o = i as f64 * 2.1 + rng.near() * 0.4;
        let out = v(o.cos(), 0.0, o.sin());
        let up = (Y + out * rng.from(0.15, 0.5)).unit();
        let face = turn(out, Y, rng.near() * 1.2).across(up).unit();
        let k = rng.from(0.9, 1.15);
        todo.push(Pad {
            at: out * 0.07 - Y * 0.03,
            up,
            face,
            size: [c.pad[0] * k, c.pad[1] * k * 0.85, c.pad[2] * 1.3],
            level: 0,
        });
    }
    let mut k = 0;
    while k < todo.len() {
        let Pad { at, up, face, size, level } = todo[k];
        k += 1;
        let side = up.cross(face);
        let (rowz, n) = if far { (5, 8) } else { (13, 20) };
        let form = |t: f64| {
            // Widest above its middle.
            let u = t.powf(0.80);
            (4.0 * u * (1.0 - u)).max(0.0).powf(0.46).max(0.10 * (1.0 - t))
        };
        let bow = rng.near() * 0.10;
        let all: Vec<Vec<V>> = (0..=rowz)
            .map(|k| {
                let t = (1.0 - (k as f64 / rowz as f64 * std::f64::consts::PI).cos()) * 0.5;
                let w = form(t);
                let c = at + up * (t * size[0]) + face * (bow * size[0] * (t * 3.1).sin());
                (0..n)
                    .map(|j| {
                        let o = j as f64 / n as f64 * TAU;
                        let thick = size[2] * 0.5 * w.powf(0.6) * (1.0 + 0.5 * (1.0 - t));
                        c + side * (o.cos() * w * size[1] * 0.5) + face * (o.sin() * thick)
                    })
                    .collect()
            })
            .collect();
        let sway =
            Sway { bough: 0.05 * level as f64, limb: hash(k as i64, 1, 1), ..Sway::default() };
        let own = rng.next();
        let uv = |k: usize, j: usize| [j as f64 / n as f64, own + k as f64 / rowz as f64 * 0.42];
        skin.loft(&all, uv, |_| sway);
        if !far {
            // Spines in slanting rows on both faces.
            for sign in [1.0, -1.0] {
                for a in 1..9 {
                    for b in -4..=4 {
                        let t = a as f64 / 9.0;
                        let x = (b as f64 + 0.5 * (a % 2) as f64) / 4.6;
                        let w = form(t);
                        if x.abs() > 0.96 {
                            continue;
                        }
                        let thick = size[2] * 0.5 * w.powf(0.6) * (1.0 + 0.5 * (1.0 - t));
                        let out = face * sign;
                        let p = at
                            + up * (t * size[0])
                            + side * (x * w * size[1] * 0.5)
                            + face * (bow * size[0] * (t * 3.1).sin())
                            + out * (thick * (1.0 - x * x).sqrt());
                        spines(thin, c, p, (out + side * (x * 0.8)).unit(), up, sway, rng);
                    }
                }
            }
        }
        if level >= 4 || todo.len() >= c.pads {
            continue;
        }
        let more = if level == 0 { 2 } else { 1 + (rng.next() < 0.62) as usize };
        for i in 0..more {
            let a = (i as f64 - (more as f64 - 1.0) * 0.5) * 1.1 + rng.near() * 0.45;
            let t = 0.5 + 0.47 * a.cos().max(0.3);
            let x = a.sin().clamp(-0.92, 0.92);
            let p = at + up * (t * size[0]) + side * (x * form(t) * size[1] * 0.48);
            let to = (up * a.cos() + side * a.sin() + Y * 0.55 + rng.way() * 0.15).unit();
            let face = turn(face.across(to).unit(), to, rng.near() * 0.9);
            let k = rng.from(0.78, 1.0);
            todo.push(Pad {
                at: p - to * (0.10 * size[1]),
                up: to,
                face,
                size: [size[0] * k, size[1] * k, size[2] * 0.88],
                level: level + 1,
            });
        }
    }
    let _ = s;
}

/// Its waxy skin: ribs lighter than furrows, felt where the spines sit.
pub fn paint(c: &Cactus, seed: u64) -> Result<[Picture; 2], String> {
    let (light, dark, felt) = (hex(&c.color)?, hex(&c.second)?, hex(&c.felt)?);
    let n = 1024;
    let seed = seed as i64;
    let place = |x: f64, y: f64| {
        // Across one rib from its ridge, and up from one tuft to the next.
        let (u, m) = if c.pads > 0 {
            let row = (y * 20.0).floor();
            let shift = 0.5 * (row as i64).rem_euclid(2) as f64;
            ((x * 16.0 + shift).fract() - 0.5, (y * 20.0).fract() - 0.5)
        } else {
            let u = (x * 16.0 + 0.5).fract() - 0.5;
            (u, (y / c.gap).fract() - 0.5)
        };
        (u, m)
    };
    let tuft = |x: f64, y: f64| {
        let (u, m) = place(x, y);
        let (a, b) = if c.pads > 0 { (u / 0.10, m / 0.10) } else { (u / 0.085, m / 0.20) };
        1.0 - smooth(0.6, 1.0, (a * a + b * b).sqrt())
    };
    let mut color = Picture::new(n, n);
    let at = |i: usize| (i as f64 + 0.5) / n as f64;
    rows(&mut color.px, n, |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            let (x, y) = (at(i), 1.0 - at(j));
            let (u, _) = place(x, y);
            let deep = if c.pads > 0 { 0.25 } else { smooth(0.10, 0.48, u.abs()) };
            let slow = noise(x * 9.0, y * 7.0, 9, 7, seed);
            let fine = noise(x * 210.0, y * 210.0, 210, 210, seed + 1);
            let mid = noise(x * 40.0, y * 40.0, 40, 40, seed + 2);
            let t = (deep + (slow - 0.5) * 0.7 + (mid - 0.5) * 0.35).clamp(0.0, 1.0);
            let mut p = [0, 1, 2].map(|k| mix(light[k], dark[k], t) * (0.86 + 0.28 * fine));
            // Bloom that rubs off, scars gone to cork.
            let wax = smooth(0.45, 0.75, noise(x * 5.0, y * 4.0, 5, 4, seed + 3)) * 0.22;
            p = p.map(|c| mix(c, 0.42, wax * (1.0 - deep)));
            let rag = 0.30 * (mid - 0.5) + 0.22 * (fine - 0.5);
            let scar = smooth(0.80, 0.88, noise(x * 17.0, y * 15.0, 17, 15, seed + 4) + rag);
            p = [0, 1, 2]
                .map(|k| mix(p[k], [0.24, 0.17, 0.10][k] * (0.7 + 0.6 * fine), scar * 0.8));
            let on = tuft(x, y);
            p = [0, 1, 2].map(|k| mix(p[k], felt[k] * (0.6 + 0.8 * fine), on));
            *o = p.map(|c| c as f32);
        }
    });
    let mut normal = Picture::new(n, n);
    rows(&mut normal.px, n, |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            let (x, y) = (at(i), 1.0 - at(j));
            let e = 1.0 / n as f64;
            let high = |x: f64, y: f64| {
                0.0030 * tuft(x, y) + 0.0005 * noise(x * 90.0, y * 90.0, 90, 90, seed + 6)
            };
            let q =
                v(high(x - e, y) - high(x + e, y), high(x, y - e) - high(x, y + e), 2.0 * e).unit();
            *o = [q.x, q.y, q.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    Ok([color, normal])
}
