//! What is inside a fuselage: floors, rows of seats, bins, light, galleys,
//! walls along the skin, benches for troops, freight.

use std::f64::consts::PI;

use super::{rod, round_box, slab, stick};
use crate::air::{Rows, Shelf, Walls};
use crate::flight;
use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{letters, mat, outward};
use crate::shop::Shop;
use crate::spec::{HoleSpec, Panel, Side, Spec};

/// The skin from inside: its panels once more, with their windows, further
/// in.
pub(crate) fn walls(shop: &Shop, w: &Walls) -> Result<Geo, String> {
    let mut g = Geo::default();
    let spec = Spec::default();
    for p in &w.panels {
        let copy = Panel {
            m: w.m.clone(),
            e: "jjjj".into(),
            guides: Vec::new(),
            holes: p
                .holes
                .iter()
                .map(|h| HoleSpec { roll: [0.0004, 0.0012], deep: 0.0, ..h.clone() })
                .collect(),
            // As fine as the skin where it has windows.
            q: Some(p.q.filter(|_| !p.holes.is_empty()).map_or(w.q, |q| q.min(w.q)).max(0.04)),
            rim: None,
            lift: -w.deep,
            back: None,
            gap: Some(0.0),
            roll: Some([0.0004, 0.0008]),
            ..p.clone()
        };
        let sides = crate::sides(shop, &copy).map_err(|e| format!("wall {}: {e}", p.n))?;
        let skin = crate::panel(shop, &spec, &copy, sides, &mut Vec::new())
            .map_err(|e| format!("wall {}: {e}", p.n))?;
        let mut side = skin.both().flipped();
        // Nothing of it under the floor or in front of its ends.
        let mid: Vec<V> = (side.q.iter())
            .map(|q| q.iter().fold(V::default(), |a, i| a + side.p[*i as usize]) * 0.25)
            .collect();
        let [a, b] = w.ends;
        // Nor the narrow rows its edges are rolled with: frames cover them.
        let wide: Vec<bool> = (side.q.iter())
            .map(|q| {
                (0..4).all(|i| {
                    (side.p[q[i] as usize] - side.p[q[(i + 1) % 4] as usize]).len() > 0.002
                })
            })
            .collect();
        side.keep(|k| {
            wide[k] && mid[k].y > w.floor - 0.12 && mid[k].z < a + 0.02 && mid[k].z > b - 0.02
        });
        g.add(side);
    }
    Ok(g)
}

/// A pillow: few quads, smooth.
fn pillow(at: V, size: [f64; 3], lean: f64, m: Mat) -> Geo {
    blob(size, 4.0, 3, m).shaded(70.0).turned([lean, 0.0, 0.0]).at(at)
}

/// A wide seat with a shell round it, consoles beside it, a rest for the feet.
fn lounge(m: Mat, m2: Mat, wide: f64, screen: usize) -> Geo {
    let mut g = Geo::default();
    let w = wide - 0.04;
    {
        g.add(pillow(v(0.0, -0.060, 0.080), [w * 0.84, 0.150, 0.540], 0.0, m));
        g.add(pillow(v(0.0, 0.290, -0.205), [w * 0.82, 0.640, 0.150], -14.0, m));
        g.add(pillow(v(0.0, 0.640, -0.260), [w * 0.52, 0.190, 0.110], -12.0, m2));
        let p = [
            [-0.46, -0.42],
            [0.42, -0.42],
            [0.42, 0.12],
            [0.10, 0.20],
            [-0.16, 0.66],
            [-0.30, 0.82],
            [-0.46, 0.82],
            [-0.50, 0.40],
        ];
        for s in [1.0, -1.0] {
            g.add(slab(&p, v(s * w * 0.50, 0.0, 0.0), Z, Y, 0.030, Mat::Tone1));
            g.add(
                rbox([0.070, 0.050, 0.380], 0.016, m2)
                    .at(v(s * w * 0.42, 0.115, 0.05))
                    .shaded(50.0),
            );
        }
        g.add(slab(&round_box(w, 1.24, 0.06, 3), v(0.0, 0.20, -0.475), X, Y, 0.026, Mat::Tone1));
        let o = v(0.0, 0.42, -0.4905);
        g.add(slab(&round_box(0.40, 0.25, 0.012, 2), o, -X, Y, 0.010, Mat::Gloss));
        g.add(page([0.37, 0.215], o - Z * 0.0062, screen));
        g.add(rbox([0.42, 0.10, 0.34], 0.03, m).at(v(0.0, -0.14, 0.62)).shaded(50.0));
    }
    g
}
/// A plate with a bevelled edge, lying on a plane: nine quads.
fn tile(o: V, u: V, w: V, size: [f64; 2], thick: f64, m: Mat) -> Geo {
    let up = u.cross(w).unit();
    let e = (thick * 0.6).min(0.006);
    let ring = |h: f64, k: f64| -> Vec<V> {
        [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .iter()
            .map(|(a, b)| {
                o + u * (a * (size[0] / 2.0 - k)) + w * (b * (size[1] / 2.0 - k)) + up * h
            })
            .collect()
    };
    outward(loft(&[ring(0.0, 0.0), ring(thick - e, 0.0), ring(thick, e)], [false, true], m))
        .shaded(30.0)
}

/// One seat of an airliner's many, its hip point at the origin: cushion and
/// back in one line, a shell behind it with its table, pocket and screen.
fn place(m: Mat, m2: Mat, wide: f64, screen: usize) -> Geo {
    let mut g = Geo::default();
    let w = wide / 2.0 - 0.016;
    // Two sides of it from the front edge to the top: below and behind, above
    // and in front.
    let low = [
        [0.306, -0.100],
        [0.250, -0.118],
        [0.110, -0.120],
        [-0.060, -0.116],
        [-0.180, -0.085],
        [-0.222, 0.040],
        [-0.246, 0.220],
        [-0.288, 0.460],
        [-0.322, 0.660],
        [-0.322, 0.728],
    ];
    let high = [
        [0.314, -0.056],
        [0.262, -0.030],
        [0.110, -0.016],
        [-0.040, -0.026],
        [-0.122, 0.000],
        [-0.148, 0.090],
        [-0.170, 0.250],
        [-0.212, 0.470],
        [-0.250, 0.640],
        [-0.278, 0.724],
    ];
    let n = low.len();
    let ring = |x: f64, inset: f64, sink: f64| -> Vec<V> {
        let mid = |k: usize| [(low[k][0] + high[k][0]) / 2.0, (low[k][1] + high[k][1]) / 2.0];
        let put = |p: [f64; 2], c: [f64; 2], sink: f64| {
            let d = [p[0] - c[0], p[1] - c[1]];
            let l = d[0].hypot(d[1]).max(1e-6);
            let k = (l - inset - sink) / l;
            v(x * w, c[1] + d[1] * k, c[0] + d[0] * k)
        };
        let below = (0..n).map(|k| put(low[k], mid(k), 0.0));
        let above = (0..n).rev().map(|k| {
            // Hollow where one sits and leans.
            let t = k as f64 / (n - 1) as f64;
            put(high[k], mid(k), sink * (PI * t).sin())
        });
        below.chain(above).collect()
    };
    let rings = [
        ring(1.0, 0.012, 0.0),
        ring(0.90, 0.0, 0.0),
        ring(0.0, 0.0, 0.017),
        ring(-0.90, 0.0, 0.0),
        ring(-1.0, 0.012, 0.0),
    ];
    g.add(outward(loft(&rings, [false, false], m)).shaded(50.0));
    for (r, s) in [(&rings[0], 1.0), (&rings[4], -1.0)] {
        let side = grid(n - 1, 1, m, |i, j| if j == 0 { r[i] } else { r[2 * n - 1 - i] });
        g.add(side.facing(X * s).shaded(30.0));
    }
    // What the head leans on, with ears at both sides.
    let head = |x: f64, fwd: f64| -> Vec<V> {
        [
            [-0.012, -0.085],
            [0.010, -0.092],
            [0.034, -0.070],
            [0.040, 0.0],
            [0.034, 0.062],
            [0.008, 0.084],
            [-0.016, 0.078],
            [-0.016, 0.0],
        ]
        .iter()
        .map(|p| v(x * w, 0.618 + p[1] * (1.0 - 0.25 * x * x), -0.246 - p[1] * 0.22 + p[0] + fwd))
        .collect()
    };
    let rings = [
        head(0.84, 0.040),
        head(0.62, 0.006),
        head(0.0, 0.0),
        head(-0.62, 0.006),
        head(-0.84, 0.040),
    ];
    g.add(outward(loft(&rings, [true, true], m2)).shaded(50.0));
    // The shell on its back.
    let back = |t: f64| {
        let k = t * 4.0;
        let i = (k.floor() as usize).min(3);
        let f = k - i as f64;
        let (a, b) = (low[5 + i], low[6 + i]);
        [mix(a[0], b[0], f) - 0.004, mix(a[1], b[1], f)]
    };
    let shell = grid(5, 5, Mat::Tone1, |i, j| {
        let p = back(j as f64 / 5.0 * 0.985);
        let (x, z) =
            [(-1.004, 0.020), (-0.985, 0.0), (-0.4, 0.0), (0.4, 0.0), (0.985, 0.0), (1.004, 0.020)]
                [i];
        v(x * w, p[1], p[0] + z)
    });
    g.add(shell.facing(-Z).shaded(40.0));
    let on = |y: f64, out: f64| {
        let t = ((y - 0.040) / 0.688 * 4.0).clamp(0.0, 3.999);
        let i = t.floor() as usize;
        let (a, b) = (low[5 + i], low[6 + i]);
        let f = (y - a[1]) / (b[1] - a[1]);
        v(0.0, y, mix(a[0], b[0], f) - 0.004 - out)
    };
    // Leaning like the back between two heights.
    let lie = |y: f64, h: f64| (on(y + h / 2.0, 0.0) - on(y - h / 2.0, 0.0)).unit();
    for (y, size, thick, m) in [
        (0.405, [w * 1.72, 0.235], 0.016, Mat::Tone1),
        (0.170, [w * 1.66, 0.165], 0.012, m2),
        (0.600, [0.240, 0.152], 0.012, Mat::Gloss),
    ] {
        g.add(tile(on(y, 0.0), -X, lie(y, size[1]), size, thick, m));
    }
    g.add(tile(on(0.505, 0.016), -X, lie(0.5, 0.05), [0.050, 0.018], 0.006, Mat::Satin));
    let up = lie(0.600, 0.152);
    let mut lit = page([0.212, 0.124], V::default(), screen);
    lit.p.iter_mut().for_each(|p| *p = on(0.600, 0.0128) + X * p.x + up * p.y);
    g.add(lit);
    // Its belt.
    for s in [1.0, -1.0] {
        let p = [
            v(s * w * 0.99, -0.020, -0.075),
            v(s * w * 0.45, 0.004, 0.0),
            v(0.012 * s, -0.004, 0.085),
        ];
        let strap = grid(2, 1, Mat::Belt, |i, j| p[i] + Z * (0.045 * j as f64) + Y * 0.004);
        g.add(strap.facing(Y).shaded(60.0));
    }
    g.add(tile(v(0.0, 0.002, 0.108), X, -Z, [0.055, 0.050], 0.010, Mat::Satin));
    g
}

/// A page of the instruments' picture that looks to the rear.
fn page(size: [f64; 2], at: V, k: usize) -> Geo {
    let px = [flight::ND, flight::TERRAIN][k % 2];
    let mut g = grid(1, 1, Mat::Avionics, |i, j| {
        at - X * ((i as f64 - 0.5) * size[0]) + Y * ((j as f64 - 0.5) * size[1])
    });
    for j in 0..2 {
        for i in 0..2 {
            // A wide part from the page's middle.
            let y = px[1] + px[3] * (0.80 - 0.60 * j as f64);
            g.uv[j * 2 + i] = [(px[0] + px[2] * i as f64) / flight::WIDE, y / flight::HIGH];
        }
    }
    g.shaded(30.0)
}

/// Seats side by side with their arms and legs, the middle at the origin.
fn bank(n: usize, wide: f64, m: Mat, m2: Mat, business: bool, hip: f64) -> Geo {
    let mut g = Geo::default();
    let half = (n as f64 - 1.0) / 2.0;
    for k in 0..n {
        let one = if business { lounge(m, m2, wide, k) } else { place(m, m2, wide, k) };
        g.add(one.at(X * ((k as f64 - half) * wide)));
    }
    if business {
        g.add(
            rbox([n as f64 * wide, 0.05, 0.60], 0.01, Mat::Tone2)
                .at(v(0.0, -hip + 0.05, 0.0))
                .shaded(45.0),
        );
        return g;
    }
    for k in 0..=n {
        let x = (k as f64 - n as f64 / 2.0) * wide;
        let arm = |z: f64, k: f64| -> Vec<V> {
            [
                (0.018, 0.004),
                (0.010, 0.018),
                (-0.010, 0.018),
                (-0.018, 0.004),
                (-0.018, -0.016),
                (0.018, -0.016),
            ]
            .iter()
            .map(|(a, b)| v(x + a * k, 0.165 + b * k, z))
            .collect()
        };
        let rings = [arm(0.158, 0.6), arm(0.145, 1.0), arm(-0.180, 1.0), arm(-0.190, 0.8)];
        g.add(outward(loft(&rings, [true, true], Mat::Leather)).shaded(50.0));
        let post = |y: f64, a: f64, b: f64| -> Vec<V> {
            [(0.011, a), (-0.011, a), (-0.011, b), (0.011, b)]
                .iter()
                .map(|(q, z)| v(x + q, y, *z))
                .collect()
        };
        g.add(
            outward(loft(
                &[post(-0.035, -0.085, -0.175), post(0.152, -0.095, -0.165)],
                [false, false],
                Mat::Tone1,
            ))
            .shaded(30.0),
        );
    }
    let end = n as f64 * wide / 2.0 - 0.12;
    for z in [0.170, -0.085] {
        g.add(stick(v(-end - 0.08, -0.115, z), v(end + 0.08, -0.115, z), 0.018, 8, Mat::Satin));
    }
    for x in [end, -end] {
        let p = [
            [-0.115, 0.0],
            [0.200, 0.0],
            [0.190, 0.03],
            [0.020, 0.06],
            [-0.060, hip - 0.12],
            [-0.115, hip - 0.12],
        ];
        g.add(slab(&p, v(x, -hip, 0.0), Z, Y, 0.016, Mat::Satin));
    }
    g
}

/// How far out the skin lies at z and y, from inside.
pub(super) struct Room<'a> {
    pub(super) m: &'a Master,
    pub(super) deep: f64,
}

impl Room<'_> {
    pub(super) fn half(&self, z: f64, y: f64) -> f64 {
        let (p, _) = self.m.seen(Side::S, z, y);
        if (p.z - z).abs() < 0.05 && (p.y - y).abs() < 0.05 {
            (p.x - self.deep).max(0.05)
        } else {
            0.05
        }
    }
}

pub(crate) fn shelf(shop: &Shop, s: &Shelf) -> Result<Geo, String> {
    let room = Room { m: shop.master(Some(&s.on))?, deep: s.deep };
    let (nu, nv) = (14, (((s.ends[0] - s.ends[1]).abs() / 0.08).ceil() as usize).max(2));
    let top = grid(nu, nv, mat(&s.m)?, |i, j| {
        let t = j as f64 / nv as f64;
        let (z, y) = (mix(s.ends[0], s.ends[1], t), mix(s.y[0], s.y[1], t));
        let u = i as f64 / nu as f64 * 2.0 - 1.0;
        v(u * room.half(z, y), y + 0.012 * (1.0 - u * u), z)
    });
    // Its rear edge rolls down.
    let (z, y) = (s.ends[1].min(s.ends[0]), s.y[if s.ends[1] < s.ends[0] { 1 } else { 0 }]);
    let lip = grid(nu, 5, mat(&s.m)?, |i, j| {
        let a = (j as f64 / 4.0).min(1.0) * std::f64::consts::FRAC_PI_2;
        let down = if j == 5 { 0.045 } else { 0.014 * (1.0 - a.cos()) };
        let u = i as f64 / nu as f64 * 2.0 - 1.0;
        v(u * room.half(z, y), y + 0.012 * (1.0 - u * u) - down, z - 0.014 * a.sin())
    });
    let mut g = top.facing(Y).shaded(50.0);
    g.add(lip.facing(-Z).shaded(50.0));
    Ok(g)
}

/// A wall right across, up to the crown, seen from both sides, with a door
/// in it: the way to the cockpit.
fn bulkhead(room: &Room<'_>, c: &Rows, z: f64, m: Mat) -> Geo {
    let y0 = c.floor;
    let (way, high) = (0.64, 1.93);
    let mut peak = y0 + c.ceiling;
    while room.half(z, peak + 0.02) > 0.08 {
        peak += 0.02;
    }
    let mut g = Geo::default();
    let (nu, nv) = (5, 16);
    for s in [1.0, -1.0] {
        let z = z + s * 0.016;
        for side in [1.0, -1.0] {
            let half = grid(nu, nv, m, |i, j| {
                let y = mix(y0, peak, (j as f64 / nv as f64).powf(0.8));
                let edge = room.half(z, y) + 0.012;
                v(side * mix(edge.min(way / 2.0), edge, i as f64 / nu as f64), y, z)
            });
            g.add(half.facing(Z * s).shaded(30.0));
        }
        // Under the crown the cabin is narrower than the door.
        let head = grid(4, 3, m, |i, j| {
            let y = mix(y0 + high, peak, j as f64 / 3.0);
            v((i as f64 / 2.0 - 1.0) * (room.half(z, y) + 0.012).min(way / 2.0), y, z)
        });
        g.add(head.facing(Z * s).shaded(30.0));
    }
    // Its frame, the door with a spyhole, a handle, a keypad beside it.
    for x in [1.0, -1.0] {
        g.add(
            rbox([0.030, high, 0.060], 0.006, Mat::Satin)
                .at(v(x * way / 2.0, y0 + high / 2.0, z))
                .shaded(45.0),
        );
    }
    g.add(
        rbox([way + 0.03, 0.030, 0.060], 0.006, Mat::Satin).at(v(0.0, y0 + high, z)).shaded(45.0),
    );
    for s in [1.0, -1.0] {
        let (u, face) = (X * s, z + s * 0.010);
        g.add(tile(
            v(0.0, y0 + high / 2.0, face),
            u,
            Y,
            [way - 0.036, high - 0.036],
            0.010,
            Mat::Tone1,
        ));
        g.add(tile(
            v(0.0, y0 + 0.30, face + s * 0.010),
            u,
            Y,
            [way * 0.78, 0.36],
            0.004,
            Mat::Satin,
        ));
        let o = v(0.0, y0 + 1.56, face + s * 0.010);
        g.add(rod(
            o,
            o + Z * s,
            &[(0.0, 0.016, Mat::Satin), (0.006, 0.013, Mat::Satin), (0.004, 0.0, Mat::Gloss)],
            12,
        ));
        g.add(
            rbox([0.13, 0.026, 0.022], 0.008, Mat::Satin)
                .at(v(-0.21, y0 + 1.02, z + s * 0.042))
                .shaded(45.0),
        );
        g.add(tile(v(-0.255, y0 + 1.02, face + s * 0.010), u, Y, [0.045, 0.11], 0.010, Mat::Satin));
    }
    let o = v(way / 2.0 + 0.075, y0 + 1.22, z - 0.016);
    g.add(tile(o, -X, Y, [0.075, 0.115], 0.012, Mat::Tone2));
    for k in 0..12 {
        let q = o + v(0.022 - 0.022 * f64::from(k % 3), 0.034 - 0.022 * f64::from(k / 3), -0.012);
        g.add(tile(q, -X, Y, [0.016, 0.016], 0.003, Mat::Tone1));
    }
    let f =
        |q: [f64; 2], up: f64| v(-q[0] * 0.034, y0 + 1.70 + q[1] * 0.034, z - 0.0205 - up * 0.001);
    g.add(letters("CREW ONLY", 0.17, 1.0, Mat::Tone2, f, -Z));
    g
}

/// The cabin itself; the walls along the skin are made apart from it.
pub(crate) fn cabin(shop: &Shop, c: &Rows) -> Result<Geo, String> {
    let room = Room { m: shop.master(Some(&c.on))?, deep: c.deep };
    let (m, m2, wall, floor_m) = (mat(&c.m)?, mat(&c.m2)?, mat(&c.wall_m)?, mat(&c.floor_m)?);
    let [z0, z1] = c.ends;
    let y0 = c.floor;
    let mut g = Geo::default();
    let n = ((z0 - z1) / 0.35).ceil().max(2.0) as usize;
    // The floor, with the rails that hold the seats.
    let floor = grid(10, n, floor_m, |i, j| {
        let z = mix(z0, z1, j as f64 / n as f64);
        v((i as f64 / 5.0 - 1.0) * (room.half(z, y0) + 0.012), y0, z)
    });
    g.add(floor.facing(Y).shaded(30.0));
    let hip = 0.47;
    let top = y0 + c.ceiling;
    let half = |z: f64| room.half(z, y0 + 0.9);
    // Walls at both ends.
    let says = |word: &str| c.open.iter().any(|o| o == word);
    if says("door") {
        g.add(bulkhead(&room, c, z0, wall));
    }
    for (z, s, open) in [(z0, -1.0, says("front") || says("door")), (z1, 1.0, says("rear"))] {
        if !open {
            g.add(across(&room, c, z, s, 0.0, wall));
        }
    }
    for z in &c.walls {
        for s in [1.0, -1.0] {
            g.add(across(&room, c, z - s * 0.02, s, c.aisle.max(0.5), wall));
        }
    }
    let seats: usize = c.across.iter().sum();
    let gaps = c.across.len().saturating_sub(1) as f64;
    for [z, rows, step, kind] in &c.blocks {
        let rows = *rows as usize;
        match *kind as i64 {
            0 | 1 => {
                let business = *kind as i64 == 1;
                // Business seats are wider: fewer of them in each group.
                let groups: Vec<usize> = c
                    .across
                    .iter()
                    .map(|n| if business { n.div_ceil(2).max(1) } else { *n })
                    .collect();
                let count: usize = groups.iter().sum();
                let total = seats as f64 * c.seat + gaps * c.aisle;
                let wide = if business { (total - gaps * c.aisle) / count as f64 } else { c.seat };
                let mut x = total / 2.0;
                for n in &groups {
                    let w = *n as f64 * wide;
                    let one = bank(*n, wide, m, m2, business, hip);
                    for r in 0..rows {
                        let z = z - step * r as f64;
                        g.add(one.clone().at(v(x - w / 2.0, y0 + hip, z)));
                    }
                    x -= w + c.aisle;
                }
            }
            2 => {
                // Benches of webbing along the walls.
                for s in [1.0, -1.0] {
                    for r in 0..rows {
                        let z = z - step * r as f64;
                        let x = s * (half(z) - 0.10);
                        g.add(bench(m, *step).turned([0.0, -s * 90.0, 0.0]).at(v(x, y0 + 0.44, z)));
                    }
                }
            }
            3 => {
                // Freight: boxes with nets on their pallets.
                let w = (half(*z) * 1.62).min(3.1);
                for r in 0..rows {
                    let one = freight(w, (c.ceiling * 0.90).min(2.4), step - 0.10, m2, r);
                    g.add(one.at(v(0.0, y0, z - step * r as f64)));
                }
            }
            4 => {
                // Litters, one above the other, on one side.
                for s in [1.0, -1.0] {
                    for r in 0..rows {
                        let z = z - step * r as f64;
                        for h in 0..2 {
                            g.add(litter(m).at(v(
                                s * (half(z) - 0.36),
                                y0 + 0.42 + 0.72 * f64::from(h),
                                z,
                            )));
                        }
                    }
                }
            }
            k => return Err(format!("there is no block of seats {k}; there are 0 to 4")),
        }
    }
    if c.bins > 0.0 {
        bins(&mut g, c, &room, top);
    }
    for z in &c.exits {
        for s in [1.0, -1.0] {
            g.add(exit(v(aisle(c), top - 0.075, z - s * 0.02), s));
            if aisle(c) > 0.0 {
                g.add(exit(v(-aisle(c), top - 0.075, z - s * 0.02), s));
            }
        }
    }
    // Kitchens and washrooms.
    for [z, long, side] in &c.blocks_wc {
        let sides: &[f64] = if *side > 0.0 {
            &[1.0]
        } else if *side < 0.0 {
            &[-1.0]
        } else {
            &[1.0, -1.0]
        };
        for s in sides {
            monument(&mut g, &room, c, *z, *long, *s, wall, top);
        }
        if *side == 0.0 && aisle(c) > 0.0 {
            between(&mut g, c, *z, *long, wall, top);
        }
    }
    Ok(g)
}

/// How far from the middle the aisles lie: two of them beside a group of
/// seats, or one in the middle.
pub(crate) fn aisle(c: &Rows) -> f64 {
    if c.across.len() > 2 { c.across[1] as f64 * c.seat / 2.0 + c.aisle / 2.0 } else { 0.0 }
}

/// A wall across the cabin, with a way through of some width in each aisle.
fn across(room: &Room<'_>, c: &Rows, z: f64, s: f64, way: f64, m: Mat) -> Geo {
    let y0 = c.floor;
    let (nv, nu) = (12, 5);
    let edge = |y: f64| room.half(z, y) + 0.01;
    let mut top = y0 + c.ceiling;
    // Without a way through it closes the cabin up to the crown.
    while way == 0.0 && room.half(z, top + 0.02) > 0.08 {
        top += 0.02;
    }
    let mut g = Geo::default();
    let mid = if way > 0.0 { aisle(c) } else { 0.0 };
    let (inner, outer) = (mid - way / 2.0, mid + way / 2.0);
    for side in [1.0, -1.0] {
        let half = grid(nu, nv, m, |i, j| {
            let y = mix(y0, top, j as f64 / nv as f64);
            let x = mix(outer, edge(y).max(outer + 0.01), i as f64 / nu as f64);
            v(side * x, y, z)
        });
        g.add(half.facing(Z * s).shaded(30.0));
        let mut post = |x: f64| {
            g.add(
                rbox([0.022, c.ceiling, 0.05], 0.006, Mat::Satin)
                    .at(v(side * x, (y0 + top) / 2.0, z))
                    .shaded(45.0),
            );
        };
        if way > 0.0 {
            post(outer);
        }
        if mid > 0.0 {
            post(inner);
        }
    }
    if mid > 0.0 {
        let part = grid(4, nv, m, |i, j| {
            v((i as f64 / 2.0 - 1.0) * inner, mix(y0, top, j as f64 / nv as f64), z)
        });
        g.add(part.facing(Z * s).shaded(30.0));
    }
    g
}

/// Bins over the seats, the ceiling between them, light, what is over each
/// row.
fn bins(g: &mut Geo, c: &Rows, room: &Room<'_>, top: f64) {
    let [z0, z1] = c.ends;
    let y0 = c.floor;
    let size = c.bins;
    let low = y0 + 1.62;
    // Not where a kitchen or washroom stands (from `front` to `rear`).
    let taken = |front: f64, rear: f64| {
        c.blocks_wc.iter().any(|b| {
            let (a, e) = (b[0].max(b[0] - b[1]), b[0].min(b[0] - b[1]));
            rear < a - 0.02 && front > e + 0.02
        })
    };
    let count = ((z0 - z1) / 1.02).floor().max(1.0) as usize;
    let long = (z0 - z1) / count as f64;
    let mid_aisle = aisle(c);
    let inner = mid_aisle + c.aisle / 2.0 + 0.24;
    // Bins over the seats between two aisles.
    let centre = mid_aisle - c.aisle / 2.0 - 0.24;
    for k in 0..count {
        let (a, b) = (z0 - long * k as f64 - 0.004, z0 - long * (k as f64 + 1.0) + 0.004);
        let mid = (a + b) / 2.0;
        if taken(a, b) || c.walls.iter().any(|w| (w - mid).abs() < long * 0.5) {
            // No bins here: the ceiling goes on to the wall.
            for s in [1.0, -1.0] {
                let side = grid(3, 4, Mat::Lining, |i, j| {
                    let z = mix(a + 0.004, b - 0.004, j as f64 / 4.0);
                    let edge = (room.half(z, top) + 0.012).max(inner + 0.02);
                    v(s * mix(inner - 0.02, edge, i as f64 / 3.0), top, z)
                });
                g.add(side.facing(-Y).shaded(30.0));
            }
            continue;
        }
        if centre > 0.25 {
            let h = top - low;
            let mut q: Vec<[f64; 2]> = vec![
                [centre - 0.10 * size, low - 0.012],
                [centre - 0.035, low + 0.018],
                [centre + 0.030, low + h * 0.30],
                [centre + 0.040, low + h * 0.60],
                [centre + 0.010, low + h * 0.90],
                [centre - 0.03, top],
            ];
            let other: Vec<[f64; 2]> = q.iter().rev().map(|p| [-p[0], p[1]]).collect();
            q.extend(other);
            let ring = |z: f64, k: f64| -> Vec<V> {
                let cy = (low + top) / 2.0;
                q.iter().map(|p| v(p[0] * k, cy + (p[1] - cy) * k, z)).collect()
            };
            let e = 0.006;
            g.add(
                outward(loft(
                    &[
                        ring(a, 0.985),
                        ring(a - e, 1.0),
                        ring(mid, 1.0),
                        ring(b + e, 1.0),
                        ring(b, 0.985),
                    ],
                    [true, true],
                    Mat::Lining,
                ))
                .shaded(38.0),
            );
            for s in [1.0, -1.0] {
                g.add(tile(
                    v(s * (centre + 0.002), low + 0.075, mid),
                    Z * -s,
                    Y,
                    [0.12, 0.022],
                    0.010,
                    Mat::Satin,
                ));
            }
            g.add(tile(v(0.0, low - 0.010, mid), X, Z, [centre * 1.5, 0.26], 0.012, Mat::Tone1));
            for i in 0..3 {
                let o = v((f64::from(i) - 1.0) * centre * 0.46, low - 0.022, mid);
                g.add(rod(
                    o,
                    o - Y,
                    &[
                        (0.0, 0.016, Mat::Satin),
                        (0.006, 0.014, Mat::Satin),
                        (0.003, 0.0, Mat::LedWhite),
                    ],
                    8,
                ));
            }
        }
        // As wide as the narrower of its two ends allows.
        let half = |y: f64| room.half(a, y).min(room.half(b, y));
        let out = half(low).min(half(top - 0.06));
        let out_top = half(top - 0.02).max(inner + 0.05);
        if out < inner + 0.20 {
            continue;
        }
        // A section: under it flat, its door bulging towards the aisle.
        let h = top - low;
        let q = [
            [out, low + 0.02],
            [out - 0.02, low],
            [inner + 0.10 * size, low - 0.012],
            [inner + 0.035, low + 0.018],
            [inner - 0.030, low + h * 0.30],
            [inner - 0.040, low + h * 0.60],
            [inner - 0.010, low + h * 0.90],
            [inner + 0.03, top],
            [out_top, top],
            [out_top.max(out), low + h * 0.5],
        ];
        for s in [1.0, -1.0] {
            let ring = |z: f64, k: f64| -> Vec<V> {
                let cx = (inner + out) / 2.0;
                let cy = (low + top) / 2.0;
                q.iter().map(|p| v(s * (cx + (p[0] - cx) * k), cy + (p[1] - cy) * k, z)).collect()
            };
            let e = 0.006;
            g.add(
                outward(loft(
                    &[
                        ring(a, 0.985),
                        ring(a - e, 1.0),
                        ring(mid, 1.0),
                        ring(b + e, 1.0),
                        ring(b, 0.985),
                    ],
                    [true, true],
                    Mat::Lining,
                ))
                .shaded(38.0),
            );
            // Its latch, and the seam of its door.
            g.add(tile(
                v(s * (inner - 0.002), low + 0.075, mid),
                Z * s,
                Y,
                [0.12, 0.022],
                0.010,
                Mat::Satin,
            ));
            // Lamps, air and the signs over the row.
            let u = s * (inner + (out - inner) * 0.62);
            g.add(tile(v(u, low - 0.004, mid), X, Z, [0.34, 0.30], 0.015, Mat::Tone1));
            for i in 0..3 {
                let x = u + (f64::from(i) - 1.0) * 0.095;
                let o = v(x, low - 0.019, mid - 0.07);
                g.add(rod(
                    o,
                    o - Y,
                    &[
                        (0.0, 0.018, Mat::Satin),
                        (0.007, 0.015, Mat::Satin),
                        (0.004, 0.0, Mat::Dark),
                    ],
                    8,
                ));
                let o = v(x, low - 0.019, mid + 0.03);
                g.add(rod(
                    o,
                    o - Y,
                    &[
                        (0.0, 0.015, Mat::Satin),
                        (0.006, 0.013, Mat::Satin),
                        (0.003, 0.0, Mat::LedWhite),
                    ],
                    8,
                ));
            }
            g.add(tile(v(u, low - 0.019, mid + 0.10), X, Z, [0.075, 0.022], 0.003, Mat::LedAmber));
        }
    }
    // The ceiling, raised in the middle, a line of light on both sides.
    let n = count * 2;
    let ceiling = grid(8, n, Mat::Lining, |i, j| {
        let t = i as f64 / 4.0 - 1.0;
        let x = t * (inner + 0.06);
        v(x, top + 0.055 * (1.0 - t * t) - 0.004, mix(z0, z1, j as f64 / n as f64))
    });
    g.add(ceiling.facing(-Y).shaded(50.0));
    for s in [1.0, -1.0] {
        let line = |x: f64| {
            let p = [v(s * x, top + 0.004, z0 - 0.02), v(s * x, top + 0.004, z1 + 0.02)];
            let ups = [-Y; 2];
            outward(sweep(&p, Some(&ups), &bar_section(0.040, 0.012, 0.004), Mat::LedWhite))
                .shaded(50.0)
        };
        g.add(line(inner + 0.012));
        if centre > 0.25 {
            g.add(line(centre + 0.030));
        }
        // Light under the bins along the windows.
        let steps = 24;
        let p: Vec<V> = (0..=steps)
            .map(|k| {
                let z = mix(z0 - 0.05, z1 + 0.05, f64::from(k) / f64::from(steps));
                v(s * (room.half(z, low - 0.03) - 0.018), low - 0.024, z)
            })
            .collect();
        let ups = vec![-Y; p.len()];
        g.add(
            outward(sweep(&p, Some(&ups), &bar_section(0.026, 0.010, 0.003), Mat::Glow))
                .shaded(50.0),
        );
    }
}

/// A kitchen between two aisles: carts and ovens on both of its ends.
fn between(g: &mut Geo, c: &Rows, z: f64, long: f64, m: Mat, top: f64) {
    let y0 = c.floor;
    let (z, long) = (z - long.min(0.0), long.abs());
    let half = aisle(c) - c.aisle / 2.0 - 0.04;
    let mid = z - long / 2.0;
    g.add(slab(
        &round_box(half * 2.0, top - y0, 0.02, 2),
        v(0.0, (y0 + top) / 2.0, mid),
        X,
        Y,
        long,
        m,
    ));
    let cols = ((half * 2.0 / 0.33) as usize).clamp(1, 6);
    let step = half * 2.0 / cols as f64;
    for (face, way) in [(z + 0.004, 1.0), (z - long - 0.004, -1.0)] {
        for i in 0..cols {
            let x = (i as f64 + 0.5) * step - half;
            for (y, h, m) in
                [(0.53, 0.98, Mat::Satin), (1.30, 0.30, Mat::Satin), (1.64, 0.32, Mat::Tone1)]
            {
                g.add(slab(
                    &round_box(step * 0.90, h, 0.015, 1),
                    v(x, y0 + y, face),
                    X,
                    Y,
                    0.014,
                    m,
                ));
                g.add(
                    rbox([step * 0.36, 0.018, 0.018], 0.005, Mat::Tone4)
                        .at(v(x, y0 + y + h * 0.40, face + way * 0.014))
                        .shaded(45.0),
                );
            }
        }
        g.add(
            rbox([half * 1.92, 0.030, 0.10], 0.006, Mat::Satin)
                .at(v(0.0, y0 + 1.06, face + way * 0.03))
                .shaded(45.0),
        );
    }
}

/// A kitchen or a washroom: a box from the floor to the ceiling, its doors
/// towards the aisle and towards the ends.
#[allow(clippy::too_many_arguments)]
fn monument(g: &mut Geo, room: &Room<'_>, c: &Rows, z: f64, long: f64, s: f64, m: Mat, top: f64) {
    let y0 = c.floor;
    let x0 = aisle(c) + c.aisle / 2.0 + 0.04;
    // Which way its ovens look, and its own front end.
    let ahead = if long < 0.0 { -1.0 } else { 1.0 };
    let (z, long) = (z - long.min(0.0), long.abs());
    let mid = z - long / 2.0;
    let n = 8;
    let ring = |z: f64| -> Vec<V> {
        let mut p: Vec<V> = (0..=n)
            .map(|k| {
                let y = mix(y0, top, k as f64 / n as f64);
                v(s * (room.half(z, y) + 0.008).max(x0 + 0.05), y, z)
            })
            .collect();
        p.extend((0..=n).rev().map(|k| v(s * x0, mix(y0, top, k as f64 / n as f64), z)));
        p
    };
    g.add(outward(loft(&[ring(z), ring(mid), ring(z - long)], [false, false], m)).shaded(30.0));
    // Its ends row by row: never wider than the cabin is at that height.
    for (z, way) in [(z, 1.0), (z - long, -1.0)] {
        let p = ring(z);
        let end = grid(3, n, m, |i, j| p[j].lerp(p[2 * n + 1 - j], i as f64 / 3.0));
        g.add(end.facing(Z * way).shaded(30.0));
    }
    // A folding door in the side, with its handle and a sign.
    let w = (long * 0.62).min(0.62);
    let o = v(s * (x0 - 0.006), y0 + 0.98, mid);
    for k in [-0.25, 0.25] {
        g.add(slab(&round_box(w * 0.48, 1.84, 0.02, 2), o + Z * (k * w), Z, Y, 0.012, Mat::Tone1));
    }
    g.add(
        rbox([0.018, 0.10, 0.030], 0.006, Mat::Satin)
            .at(o + v(-s * 0.012, 0.04, w * 0.10))
            .shaded(45.0),
    );
    g.add(slab(
        &round_box(0.13, 0.05, 0.008, 1),
        v(s * (x0 - 0.010), y0 + 1.96, mid),
        Z,
        Y,
        0.012,
        Mat::Glow,
    ));
    // Ovens, boxes and carts towards the front.
    let wide = room.half(z, y0 + 0.9) - x0;
    if wide > 0.45 {
        let face = if ahead > 0.0 { z + 0.004 } else { z - long - 0.004 };
        let cols = ((wide / 0.33) as usize).clamp(1, 4);
        let step = wide / cols as f64;
        // Each row of doors ends where the round wall is at its own height.
        let limit =
            |low: f64, high: f64| room.half(face, y0 + low).min(room.half(face, y0 + high)) - 0.012;
        for i in 0..cols {
            for (y, h, m) in
                [(0.53, 0.98, Mat::Satin), (1.30, 0.30, Mat::Satin), (1.64, 0.32, Mat::Tone1)]
            {
                let a = x0 + step * i as f64;
                let b = (a + step).min(limit(y - h / 2.0, y + h / 2.0));
                if b - a < 0.10 {
                    continue;
                }
                let (x, w) = (s * (a + b) / 2.0, b - a);
                g.add(slab(&round_box(w * 0.90, h, 0.015, 1), v(x, y0 + y, face), X, Y, 0.014, m));
                g.add(
                    rbox([w * 0.36, 0.018, 0.018], 0.005, Mat::Tone4)
                        .at(v(x, y0 + y + h * 0.40, face + ahead * 0.014))
                        .shaded(45.0),
                );
            }
        }
        let shelf = limit(1.04, 1.08).min(x0 + wide) - x0;
        g.add(
            rbox([shelf * 0.96, 0.030, 0.10], 0.006, Mat::Satin)
                .at(v(s * (x0 + shelf / 2.0), y0 + 1.06, face + ahead * 0.03))
                .shaded(45.0),
        );
    }
}

/// A place on a bench of webbing: tubes, red straps, a back of net.
fn bench(m: Mat, wide: f64) -> Geo {
    let mut g = Geo::default();
    let w = wide / 2.0;
    g.add(stick(v(-w, 0.0, 0.42), v(w, 0.0, 0.42), 0.015, 8, Mat::Satin));
    g.add(stick(v(-w, 0.0, 0.02), v(w, 0.0, 0.02), 0.015, 8, Mat::Satin));
    g.add(stick(v(-w, 0.92, -0.05), v(w, 0.92, -0.05), 0.013, 8, Mat::Satin));
    g.add(stick(v(-w, 0.0, 0.42), v(-w, -0.42, 0.34), 0.012, 8, Mat::Satin));
    let seat = grid(5, 5, m, |i, j| {
        let (a, b) = (i as f64 / 5.0, j as f64 / 5.0);
        v(
            (a - 0.5) * (wide - 0.05),
            0.012 - 0.05 * (PI * b).sin() * (0.4 + 0.6 * (PI * a).sin()),
            0.02 + 0.40 * b,
        )
    });
    g.add(seat.clone().facing(Y).shaded(60.0));
    g.add(seat.at(-Y * 0.006).facing(-Y).shaded(60.0));
    for k in 0..4 {
        let x = (f64::from(k) - 1.5) * (wide * 0.24);
        let p = [v(x, 0.93, -0.045), v(x, 0.5, -0.060), v(x, 0.05, 0.0)];
        g.add(
            outward(sweep(&p, Some(&[Z; 3]), &bar_section(0.045, 0.004, 0.001), Mat::Belt))
                .shaded(60.0),
        );
    }
    for y in [0.25, 0.48, 0.70] {
        let p = [v(-w + 0.03, y, -0.050), v(w - 0.03, y, -0.050)];
        g.add(
            outward(sweep(&p, Some(&[Z; 2]), &bar_section(0.045, 0.004, 0.001), Mat::Belt))
                .shaded(60.0),
        );
    }
    g
}

/// A stretcher with its mattress and straps.
fn litter(m: Mat) -> Geo {
    let mut g = Geo::default();
    for x in [0.27, -0.27] {
        g.add(stick(v(x, 0.0, -1.05), v(x, 0.0, 1.05), 0.018, 10, Mat::Satin));
    }
    for z in [-0.80, 0.0, 0.80] {
        g.add(stick(v(-0.27, 0.0, z), v(0.27, 0.0, z), 0.013, 8, Mat::Satin));
    }
    g.add(blob([0.52, 0.09, 1.86], 6.0, 4, m).shaded(60.0).at(v(0.0, 0.055, 0.0)));
    g.add(blob([0.40, 0.10, 0.30], 3.0, 3, Mat::Plate).shaded(60.0).at(v(0.0, 0.125, 0.72)));
    for z in [-0.45, 0.25] {
        let p = [
            v(-0.28, 0.01, z),
            v(-0.24, 0.105, z),
            v(0.0, 0.112, z),
            v(0.24, 0.105, z),
            v(0.28, 0.01, z),
        ];
        let ups = [-X, Y, Y, Y, X];
        g.add(
            outward(sweep(&p, Some(&ups), &bar_section(0.05, 0.004, 0.001), Mat::Belt))
                .shaded(60.0),
        );
    }
    g
}

/// Freight on a pallet, under a net: crates and boxes in layers, each load
/// another one.
fn freight(w: f64, h: f64, l: f64, m: Mat, k: usize) -> Geo {
    let mut g = rbox([w, 0.055, l], 0.012, Mat::Satin).at(Y * 0.0275).shaded(45.0);
    let mut seed = k as u32 * 7919 + 17;
    let mut dice = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed >> 16) / 65536.0
    };
    // The load gets narrower to its top, like the hull.
    let (wide, long) = (w - 0.20, l - 0.16);
    let layers = [0.40, 0.33, 0.27];
    let mut base = 0.06;
    let mut tops: Vec<f64> = Vec::new();
    for (n, share) in layers.iter().enumerate() {
        let tall = (h - 0.06) * share;
        let wide = wide * [1.0, 0.97, 0.72][n];
        let (a, b) = [(2, 2), (3, 2), (2, 3)][(k + n) % 3];
        for i in 0..a {
            for j in 0..b {
                let size = [wide / a as f64, tall, long / b as f64];
                let (t, gap) =
                    (1.0 - 0.16 * dice() * f64::from(u8::from(n == 2)), 0.012 + 0.02 * dice());
                let at = v(
                    (i as f64 + 0.5 - a as f64 / 2.0) * size[0],
                    base + tall * t / 2.0,
                    (j as f64 + 0.5 - b as f64 / 2.0) * size[2],
                );
                let kind = dice();
                let one = [size[0] - gap, tall * t - 0.006, size[2] - gap];
                if kind < 0.45 {
                    // Cardboard, taped shut.
                    g.add(rbox(one, 0.012, m).shaded(45.0).at(at));
                    let top = at + Y * (one[1] / 2.0 + 0.0008);
                    g.add(
                        rbox([0.07, 0.0016, one[2] * 0.995], 0.0, Mat::Belt).shaded(45.0).at(top),
                    );
                } else if kind < 0.75 {
                    // A crate of boards.
                    g.add(
                        rbox([one[0] - 0.03, one[1] - 0.02, one[2] - 0.03], 0.0, Mat::Wood)
                            .shaded(45.0)
                            .at(at),
                    );
                    for s in [1.0, -1.0] {
                        for q in [1.0, -1.0] {
                            let x = one[0] / 2.0 - 0.045;
                            let z = one[2] / 2.0 - 0.045;
                            g.add(
                                rbox([0.09, one[1], 0.024], 0.004, Mat::Wood)
                                    .shaded(45.0)
                                    .at(at + v(s * x, 0.0, q * (one[2] / 2.0 - 0.012))),
                            );
                            g.add(
                                rbox([0.024, one[1], 0.09], 0.004, Mat::Wood)
                                    .shaded(45.0)
                                    .at(at + v(s * (one[0] / 2.0 - 0.012), 0.0, q * z)),
                            );
                        }
                        for y in [-0.42, 0.42] {
                            g.add(
                                rbox([one[0], 0.09, 0.022], 0.004, Mat::Wood)
                                    .shaded(45.0)
                                    .at(at
                                        + v(0.0, y * (one[1] - 0.10), s * (one[2] / 2.0 - 0.011))),
                            );
                            g.add(
                                rbox([0.022, 0.09, one[2]], 0.004, Mat::Wood)
                                    .shaded(45.0)
                                    .at(at
                                        + v(s * (one[0] / 2.0 - 0.011), y * (one[1] - 0.10), 0.0)),
                            );
                        }
                    }
                } else {
                    // A case of plastic with corners and handles.
                    g.add(rbox(one, 0.03, Mat::Tone5).shaded(45.0).at(at));
                    for s in [1.0, -1.0] {
                        let o = at + v(s * one[0] / 2.0, one[1] * 0.18, 0.0);
                        g.add(rbox([0.016, 0.10, 0.20], 0.006, Mat::Tone2).at(o).shaded(45.0));
                    }
                }
            }
        }
        base += tall;
        tops.push(base);
    }
    // The net over it: straps both ways, hooked into the pallet.
    let e = w / 2.0 - 0.03;
    let over = |half: f64, up: f64| -> Vec<[f64; 2]> {
        vec![
            [e.max(half), 0.05],
            [half + 0.016, tops[0] * 0.72],
            [half + 0.012, tops[1]],
            [half * 0.80, tops[2] + up],
            [0.0, tops[2] + up + 0.01],
            [-half * 0.80, tops[2] + up],
            [-half - 0.012, tops[1]],
            [-half - 0.016, tops[0] * 0.72],
            [-e.max(half), 0.05],
        ]
    };
    let strap = |p: Vec<V>, ups: Vec<V>, g: &mut Geo| {
        g.add(
            outward(sweep(&p, Some(&ups), &bar_section(0.042, 0.005, 0.001), Mat::Belt))
                .shaded(60.0),
        );
    };
    let out = |x: f64, k: usize| {
        if k == 4 {
            Y
        } else if k == 3 || k == 5 {
            (Y + X * x.signum() * 0.6).unit()
        } else {
            X * x.signum()
        }
    };
    for i in 0..5 {
        let z = (f64::from(i) - 2.0) * long * 0.235;
        let p = over(wide / 2.0, 0.012);
        strap(
            p.iter().map(|q| v(q[0], q[1], z)).collect(),
            p.iter().enumerate().map(|(k, q)| out(q[0], k)).collect(),
            &mut g,
        );
    }
    for i in 0..4 {
        let x = (f64::from(i) - 1.5) * wide * 0.22;
        let p = over(long / 2.0, 0.017);
        let turn = |q: V| v(0.0, q.y, q.x);
        strap(
            p.iter().map(|q| v(x, q[1], q[0].clamp(-l / 2.0 + 0.03, l / 2.0 - 0.03))).collect(),
            p.iter().enumerate().map(|(k, q)| turn(out(q[0], k))).collect(),
            &mut g,
        );
    }
    for y in [tops[0] * 0.72, tops[1] - 0.05] {
        let (a, b) = (wide / 2.0 + 0.020, long / 2.0 + 0.020);
        for s in [1.0, -1.0] {
            strap(vec![v(s * a, y, b), v(s * a, y, -b)], vec![X * s; 2], &mut g);
            strap(vec![v(a, y, s * b), v(-a, y, s * b)], vec![Z * s; 2], &mut g);
        }
    }
    g
}

/// The word over a way out, lit.
fn exit(at: V, s: f64) -> Geo {
    let mut g = rbox([0.26, 0.09, 0.03], 0.01, Mat::Tone1).at(at).shaded(45.0);
    let f = |q: [f64; 2], up: f64| at + v(s * q[0] * 0.05, q[1] * 0.05, s * (0.0158 + up * 0.002));
    g.add(letters("EXIT", 0.17, 1.0, Mat::LedRed, f, Z * s));
    g
}
