//! What is cut to a shape or lies on a wall: hedges, clipped balls and cones,
//! ivy.

use crate::grow::{Grown, Nodes, Shoot, colonise, wooden};
use crate::math::*;
use crate::mesh::Sway;
use crate::spec::*;

/// One place on the outside of a shape, and where it looks.
fn on_box(b: &[f64; 6], rng: &mut Rng) -> (V, V) {
    let size = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
    // Its top, its two long sides, its two ends.
    let area = [
        size[0] * size[2],
        size[0] * size[1],
        size[0] * size[1],
        size[2] * size[1],
        size[2] * size[1],
    ];
    let mut at = rng.next() * area.iter().sum::<f64>();
    let mut side = 0;
    while side < 4 && at > area[side] {
        at -= area[side];
        side += 1;
    }
    let (x, y, z) = (rng.from(b[0], b[3]), rng.from(b[1], b[4]), rng.from(b[2], b[5]));
    match side {
        0 => (v(x, b[4], z), Y),
        1 => (v(x, y, b[5]), v(0.0, 0.0, 1.0)),
        2 => (v(x, y, b[2]), v(0.0, 0.0, -1.0)),
        3 => (v(b[3], y, z), v(1.0, 0.0, 0.0)),
        _ => (v(b[0], y, z), v(-1.0, 0.0, 0.0)),
    }
}

fn inside(b: &[f64; 6], p: V, less: f64) -> bool {
    p.x > b[0] + less
        && p.x < b[3] - less
        && p.y < b[4] - less
        && p.z > b[2] + less
        && p.z < b[5] - less
}

/// A closed green shape of `fill`.
pub fn fill(s: &Spec) -> Result<Grown, String> {
    let f = s.fill.as_ref().ok_or("the habit fill needs `fill`")?;
    let o = &s.leaf;
    let mut rng = Rng::part(s.seed, 1);
    let place = |rng: &mut Rng| -> (V, V) {
        if let Some([rx, ry, rz]) = f.ball {
            // Round, or a cone that comes to a point.
            let mid = ry * 0.94;
            loop {
                let d = rng.way();
                let (p, n) = if f.cone {
                    let t = 1.0 - rng.next().sqrt();
                    let a = rng.next() * std::f64::consts::TAU;
                    let k = 1.0 - t;
                    (
                        v(a.cos() * rx * k, ry * 2.0 * t, a.sin() * rz * k),
                        v(a.cos(), rx / (ry * 2.0), a.sin()).unit(),
                    )
                } else {
                    (v(d.x * rx, mid + d.y * ry, d.z * rz), v(d.x / rx, d.y / ry, d.z / rz).unit())
                };
                if p.y > 0.015 {
                    return (p, n);
                }
            }
        }
        let all: f64 = f
            .boxes
            .iter()
            .map(|b| (b[3] - b[0] + b[5] - b[2]) * (b[4] - b[1]) + (b[3] - b[0]) * (b[5] - b[2]))
            .sum();
        loop {
            let mut at = rng.next() * all;
            for b in &f.boxes {
                let a = (b[3] - b[0] + b[5] - b[2]) * (b[4] - b[1]) + (b[3] - b[0]) * (b[5] - b[2]);
                if at > a {
                    at -= a;
                    continue;
                }
                let (p, n) = on_box(b, rng);
                if !f.boxes.iter().any(|c| inside(c, p, 0.004)) {
                    return (p, n);
                }
                break;
            }
        }
    };
    let mut nodes = Nodes::default();
    // Stems from the ground, and twigs from them to the outside.
    let (lo, hi) = f.ball.map_or_else(
        || {
            let lo = f.boxes.iter().fold([f64::MAX; 2], |a, b| [a[0].min(b[0]), a[1].min(b[2])]);
            let hi = f.boxes.iter().fold([f64::MIN; 2], |a, b| [a[0].max(b[3]), a[1].max(b[5])]);
            (lo, hi)
        },
        |b| ([-b[0] * 0.3, -b[2] * 0.3], [b[0] * 0.3, b[2] * 0.3]),
    );
    let gap = f.gap.max(0.12);
    let (nx, nz) = (
        (((hi[0] - lo[0]) / gap).ceil() as usize).max(1),
        (((hi[1] - lo[1]) / gap).ceil() as usize).max(1),
    );
    for i in 0..nx {
        for j in 0..nz {
            let x = mix(lo[0], hi[0], (i as f64 + 0.5 + rng.near() * 0.25) / nx as f64);
            let z = mix(lo[1], hi[1], (j as f64 + 0.5 + rng.near() * 0.25) / nz as f64);
            let base = v(x, 0.0, z);
            if f.ball.is_none() && !f.boxes.iter().any(|b| inside(b, base + Y * 0.05, 0.06)) {
                continue;
            }
            nodes.add(base - Y * 0.04, usize::MAX, rng.next());
        }
    }
    let step = 0.055;
    let mut goals = Vec::new();
    for _ in 0..(nodes.p.len() * 90).clamp(300, 2600) {
        let (p, n) = place(&mut rng);
        goals.push(p - n * rng.from(0.03, 0.22));
    }
    colonise(
        &mut nodes,
        goals,
        step,
        step * 1.6,
        &Order { up: 0.25, gnarl: 0.5, ..Order::default() },
        Rng::part(s.seed, 4),
    );
    let mut g = wooden(s, &nodes, step);

    let wanted = (o.n as f64 * s.full / o.on_shoot()) as usize;
    let mut rng = Rng::part(s.seed, 7);
    for _ in 0..wanted {
        let (p, n) = place(&mut rng);
        let deep = rng.next().powf(1.6);
        let bump =
            noise(p.x * 3.1 + 50.0, p.y * 3.1 + p.z * 2.3 + 50.0, 999, 999, s.seed as i64) - 0.5;
        let p = p - n * (deep * f.deep) + n * (bump * f.rough);
        let dir = (n * 0.75 + rng.way() * 0.8 + Y * 0.3).unit();
        let long = o.shoot * rng.from(0.7, 1.2);
        g.shoots.push(Shoot {
            at: p - dir * (long * 0.85),
            dir,
            out: n,
            long,
            sway: Sway {
                bough: 0.10 + 0.15 * p.y / s.height,
                limb: hash((p.x * 3.0) as i64, (p.z * 3.0) as i64, 1),
                leaf: 0.0,
                own: rng.next(),
            },
            seen: 1.0 - deep,
            hangs: false,
        });
    }
    Ok(g)
}

/// Creeps up a wall that stands at z = 0 behind it.
pub fn climb(s: &Spec) -> Result<Grown, String> {
    let o = &s.leaf;
    let (wide, high) = (s.crown.width, s.height);
    let mut rng = Rng::part(s.seed, 1);
    let mut nodes = Nodes::default();
    for i in 0..s.trunk.stems.max(1) {
        let x = (i as f64 + 0.5) / s.trunk.stems.max(1) as f64 - 0.5;
        nodes.add(v(x * wide * 0.55 + rng.near() * 0.1, -0.03, 0.035), usize::MAX, rng.next());
    }
    let step = (high * 0.018).clamp(0.03, 0.09);
    let mut goals = Vec::new();
    let edge = |x: f64, y: f64| {
        // Lobes: tongues that run ahead of the rest.
        let a = noise(x * 2.2 + 40.0, 3.0, 999, 999, s.seed as i64);
        let b = noise(y * 1.7 + 40.0, 9.0, 999, 999, s.seed as i64 + 2);
        let c = noise(x * 5.0 + 40.0, y * 5.0 + 40.0, 999, 999, s.seed as i64 + 3);
        let up = y / high - (0.62 + 0.45 * a) - 0.16 * (c - 0.5);
        let side = x.abs() / (wide * 0.5) - (0.66 + 0.40 * b) - 0.2 * (c - 0.5);
        up.max(side)
    };
    let mut tries = 0;
    while goals.len() < 2400 && tries < 60_000 {
        tries += 1;
        let (x, y) = (rng.near() * wide * 0.5, rng.next() * high);
        if edge(x, y) < 0.0 {
            goals.push(v(x, y, rng.from(0.010, 0.050)));
        }
    }
    colonise(
        &mut nodes,
        goals,
        step,
        step * 1.5,
        &Order { up: 0.4, gnarl: 0.8, ..Order::default() },
        Rng::part(s.seed, 4),
    );
    nodes.p.iter_mut().for_each(|p| p.z = p.z.clamp(0.012, 0.07));
    let mut g = wooden(s, &nodes, step);
    let wanted = (o.n as f64 * s.full / o.on_shoot()) as usize;
    let mut places = Vec::new();
    let mut sum = 0.0;
    for b in &g.branches {
        for k in 1..b.p.len() {
            sum += (b.p[k] - b.p[k - 1]).len();
            places.push((b.p[k - 1], b.p[k], b.limb, b.sway[k], sum));
        }
    }
    let mut rng = Rng::part(s.seed, 7);
    let front = v(0.0, 0.0, 1.0);
    for i in 0..wanted {
        let at = (i as f64 + rng.next()) / wanted as f64 * sum;
        let (a, b, limb, bough, _) =
            places[places.partition_point(|p| p.4 < at).min(places.len() - 1)];
        let p = a.lerp(b, rng.next());
        let side = v(if rng.next() < 0.5 { -1.0 } else { 1.0 }, 0.0, 0.0);
        let dir = ((b - a).unit() * 0.5
            + side * rng.from(0.3, 1.0)
            + front * rng.from(0.35, 1.0)
            + Y * rng.from(-0.7, 0.4))
        .unit();
        g.shoots.push(Shoot {
            at: p,
            dir,
            out: (front + Y * 0.25 + rng.way() * 0.2).unit(),
            long: o.shoot * rng.from(0.6, 1.3),
            sway: Sway { bough: bough * 0.35, limb, leaf: 0.0, own: rng.next() },
            seen: rng.from(0.5, 1.0),
            hangs: false,
        });
    }
    Ok(g)
}
