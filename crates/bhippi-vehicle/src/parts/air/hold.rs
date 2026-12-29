//! What is inside a fuselage: floors, rows of seats, bins, light, galleys,
//! walls along the skin, benches for troops, freight.

use std::f64::consts::PI;

use super::{rod, round_box, slab, stick};
use crate::air::{Rows, Walls};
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
            q: Some(w.q.max(0.05)),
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
        side.keep(|k| mid[k].y > w.floor - 0.12 && mid[k].z < a + 0.02 && mid[k].z > b - 0.02);
        g.add(side);
    }
    Ok(g)
}

/// A pillow: few quads, smooth.
fn pillow(at: V, size: [f64; 3], lean: f64, m: Mat) -> Geo {
    blob(size, 4.0, 3, m).shaded(70.0).turned([lean, 0.0, 0.0]).at(at)
}

/// One seat of an airliner, its hip point at the origin.
fn place(m: Mat, m2: Mat, wide: f64, business: bool, screen: usize) -> Geo {
    let mut g = Geo::default();
    let w = wide - 0.04;
    if business {
        // A shell round it, a console beside it, a rest for the feet.
        g.add(pillow(v(0.0, -0.060, 0.080), [w * 0.84, 0.150, 0.540], 0.0, m));
        g.add(pillow(v(0.0, 0.290, -0.205), [w * 0.82, 0.640, 0.150], -14.0, m));
        g.add(pillow(v(0.0, 0.640, -0.260), [w * 0.52, 0.190, 0.110], -12.0, m2));
        let p = [[-0.46, -0.42], [0.42, -0.42], [0.42, 0.12], [0.10, 0.20], [-0.16, 0.66], [-0.30, 0.82], [-0.46, 0.82], [-0.50, 0.40]];
        for s in [1.0, -1.0] {
            g.add(slab(&p, v(s * w * 0.50, 0.0, 0.0), Z, Y, 0.030, Mat::Tone1));
            g.add(rbox([0.070, 0.050, 0.380], 0.016, m2).at(v(s * w * 0.42, 0.115, 0.05)).shaded(50.0));
        }
        g.add(slab(&round_box(w, 1.24, 0.06, 3), v(0.0, 0.20, -0.475), X, Y, 0.026, Mat::Tone1));
        let o = v(0.0, 0.42, -0.4905);
        g.add(slab(&round_box(0.40, 0.25, 0.012, 2), o, -X, Y, 0.010, Mat::Gloss));
        g.add(page([0.37, 0.215], o - Z * 0.0062, screen));
        g.add(rbox([0.42, 0.10, 0.34], 0.03, m).at(v(0.0, -0.14, 0.62)).shaded(50.0));
        return g;
    }
    g.add(pillow(v(0.0, -0.055, 0.060), [w, 0.115, 0.460], 4.0, m));
    g.add(pillow(v(0.0, 0.265, -0.170), [w * 0.98, 0.560, 0.105], -13.0, m));
    g.add(pillow(v(0.0, 0.610, -0.236), [w * 0.72, 0.170, 0.085], -11.0, m2));
    // The shell on its back with the table, the pocket and a screen.
    let lean = |g: Geo| g.turned([-13.0, 0.0, 0.0]).at(v(0.0, 0.265, -0.170));
    let back = Z * -0.052;
    g.add(lean(slab(&round_box(w * 0.96, 0.760, 0.05, 2), back + Y * 0.06, -X, Y, 0.022, Mat::Tone1)));
    g.add(lean(slab(&round_box(w * 0.84, 0.235, 0.012, 1), back + v(0.0, 0.085, -0.018), -X, Y, 0.014, Mat::Tone1)));
    g.add(lean(slab(&round_box(w * 0.80, 0.150, 0.012, 1), back + v(0.0, -0.165, -0.016), -X, Y, 0.012, m2)));
    g.add(lean(slab(&round_box(0.235, 0.150, 0.008, 1), back + v(0.0, 0.330, -0.014), -X, Y, 0.012, Mat::Gloss)));
    g.add(lean(page([0.210, 0.122], back + v(0.0, 0.330, -0.0206), screen)));
    // Its belt.
    for s in [1.0, -1.0] {
        let p = [v(s * w * 0.48, -0.03, -0.09), v(s * w * 0.32, 0.026, 0.02), v(0.01 * s, 0.022, 0.09)];
        let ups = [v(s, 0.4, 0.0).unit(), Y, Y];
        g.add(outward(sweep(&p, Some(&ups), &bar_section(0.045, 0.004, 0.001), Mat::Belt)).shaded(60.0));
    }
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
        g.add(place(m, m2, wide, business, k).at(X * ((k as f64 - half) * wide)));
    }
    if business {
        g.add(rbox([n as f64 * wide, 0.05, 0.60], 0.01, Mat::Tone2).at(v(0.0, -hip + 0.05, 0.0)).shaded(45.0));
        return g;
    }
    for k in 0..=n {
        let x = (k as f64 - n as f64 / 2.0) * wide;
        g.add(slab(&round_box(0.340, 0.036, 0.014, 2), v(x, 0.165, -0.015), Z, Y, 0.042, Mat::Leather));
        g.add(slab(&[[-0.06, 0.0], [0.03, 0.0], [0.02, 0.19], [-0.05, 0.19]], v(x, -0.035, -0.115), Z, Y, 0.022, Mat::Tone1));
    }
    let end = n as f64 * wide / 2.0 - 0.12;
    for z in [0.170, -0.085] {
        g.add(stick(v(-end - 0.08, -0.115, z), v(end + 0.08, -0.115, z), 0.018, 8, Mat::Satin));
    }
    for x in [end, -end] {
        let p = [[-0.115, 0.0], [0.200, 0.0], [0.190, 0.03], [0.020, 0.06], [-0.060, hip - 0.12], [-0.115, hip - 0.12]];
        g.add(slab(&p, v(x, -hip, 0.0), Z, Y, 0.016, Mat::Satin));
    }
    g
}

/// How far out the skin lies at z and y, from inside.
struct Room<'a> {
    m: &'a Master,
    deep: f64,
}

impl Room<'_> {
    fn half(&self, z: f64, y: f64) -> f64 {
        let (p, _) = self.m.seen(Side::S, z, y);
        if (p.z - z).abs() < 0.05 && (p.y - y).abs() < 0.05 { (p.x - self.deep).max(0.05) } else { 0.05 }
    }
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
    for (z, s) in [(z0, -1.0), (z1, 1.0)] {
        if !c.open.contains(&if s < 0.0 { "front".to_string() } else { "rear".into() }) {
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
                let groups: Vec<usize> = c.across.iter().map(|n| if business { n.div_ceil(2).max(1) } else { *n }).collect();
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
                let one = freight(w, (c.ceiling * 0.90).min(2.4), step - 0.10, m2);
                for r in 0..rows {
                    g.add(one.clone().at(v(0.0, y0, z - step * r as f64)));
                }
            }
            4 => {
                // Litters, one above the other, on one side.
                for s in [1.0, -1.0] {
                    for r in 0..rows {
                        let z = z - step * r as f64;
                        for h in 0..2 {
                            g.add(litter(m).at(v(s * (half(z) - 0.36), y0 + 0.42 + 0.72 * f64::from(h), z)));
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
            g.add(exit(v(0.0, top - 0.075, z - s * 0.02), s));
        }
    }
    // Kitchens and washrooms.
    for [z, long, side] in &c.blocks_wc {
        let sides: &[f64] = if *side > 0.0 { &[1.0] } else if *side < 0.0 { &[-1.0] } else { &[1.0, -1.0] };
        for s in sides {
            monument(&mut g, &room, c, *z, *long, *s, wall, top);
        }
    }
    Ok(g)
}

/// A wall across the cabin, with a way through of some width.
fn across(room: &Room<'_>, c: &Rows, z: f64, s: f64, way: f64, m: Mat) -> Geo {
    let y0 = c.floor;
    let (nv, nu) = (12, 5);
    let edge = |y: f64| room.half(z, y) + 0.01;
    let top = y0 + c.ceiling;
    let mut g = Geo::default();
    for side in [1.0, -1.0] {
        let half = grid(nu, nv, m, |i, j| {
            let y = mix(y0, top, j as f64 / nv as f64);
            let x = mix(way / 2.0, edge(y).max(way / 2.0 + 0.01), i as f64 / nu as f64);
            v(side * x, y, z)
        });
        g.add(half.facing(Z * s).shaded(30.0));
        if way > 0.0 {
            g.add(rbox([0.022, c.ceiling, 0.05], 0.006, Mat::Satin).at(v(side * way / 2.0, (y0 + top) / 2.0, z)).shaded(45.0));
        }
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
    let taken = |z: f64| c.blocks_wc.iter().any(|b| z < b[0] + 0.05 && z > b[0] - b[1] - 0.05);
    let count = ((z0 - z1) / 1.02).floor().max(1.0) as usize;
    let long = (z0 - z1) / count as f64;
    let inner = c.aisle / 2.0 + 0.24;
    for k in 0..count {
        let (a, b) = (z0 - long * k as f64 - 0.004, z0 - long * (k as f64 + 1.0) + 0.004);
        let mid = (a + b) / 2.0;
        if taken(mid) || c.walls.iter().any(|w| (w - mid).abs() < long * 0.5) {
            continue;
        }
        let out = room.half(mid, low).min(room.half(mid, top - 0.06));
        let out_top = room.half(mid, top - 0.02).max(inner + 0.05);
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
            g.add(outward(loft(&[ring(a, 0.985), ring(a - e, 1.0), ring(mid, 1.0), ring(b + e, 1.0), ring(b, 0.985)], [true, true], Mat::Lining)).shaded(38.0));
            // Its latch, and the seam of its door.
            g.add(rbox([0.010, 0.022, 0.12], 0.004, Mat::Satin).at(v(s * (inner + 0.006), low + 0.075, mid)).shaded(45.0));
            // Lamps, air and the signs over the row.
            let u = s * (inner + (out - inner) * 0.62);
            g.add(rbox([0.34, 0.014, 0.30], 0.005, Mat::Tone1).at(v(u, low - 0.012, mid)).shaded(45.0));
            for i in 0..3 {
                let x = u + (f64::from(i) - 1.0) * 0.095;
                let o = v(x, low - 0.019, mid - 0.07);
                g.add(rod(o, o - Y, &[(0.0, 0.018, Mat::Satin), (0.006, 0.016, Mat::Satin), (0.004, 0.012, Mat::Dark), (0.004, 0.0, Mat::Dark)], 10));
                let o = v(x, low - 0.019, mid + 0.03);
                g.add(rod(o, o - Y, &[(0.0, 0.015, Mat::Satin), (0.004, 0.014, Mat::Satin), (0.002, 0.011, Mat::LedWhite), (0.002, 0.0, Mat::LedWhite)], 10));
            }
            g.add(slab(&round_box(0.075, 0.022, 0.004, 1), v(u, low - 0.0205, mid + 0.10), X, Z, 0.003, Mat::LedAmber));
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
        let p = [v(s * (inner + 0.012), top + 0.004, z0 - 0.02), v(s * (inner + 0.012), top + 0.004, z1 + 0.02)];
        let ups = [-Y; 2];
        g.add(outward(sweep(&p, Some(&ups), &bar_section(0.040, 0.012, 0.004), Mat::LedWhite)).shaded(50.0));
        // Light under the bins along the windows.
        let steps = 24;
        let p: Vec<V> = (0..=steps)
            .map(|k| {
                let z = mix(z0 - 0.05, z1 + 0.05, f64::from(k) / f64::from(steps));
                v(s * (room.half(z, low - 0.03) - 0.018), low - 0.024, z)
            })
            .collect();
        let ups = vec![-Y; p.len()];
        g.add(outward(sweep(&p, Some(&ups), &bar_section(0.026, 0.010, 0.003), Mat::Glow)).shaded(50.0));
    }
}

/// A kitchen or a washroom: a box from the floor to the ceiling, its doors
/// towards the aisle and towards the ends.
fn monument(g: &mut Geo, room: &Room<'_>, c: &Rows, z: f64, long: f64, s: f64, m: Mat, top: f64) {
    let y0 = c.floor;
    let x0 = c.aisle / 2.0 + 0.04;
    let mid = z - long / 2.0;
    let n = 8;
    let ring = |z: f64| -> Vec<V> {
        let mut p: Vec<V> = (0..=n)
            .map(|k| {
                let y = mix(y0, top, f64::from(k) / f64::from(n));
                v(s * (room.half(z, y) + 0.008).max(x0 + 0.05), y, z)
            })
            .collect();
        p.extend((0..=n).rev().map(|k| v(s * x0, mix(y0, top, f64::from(k) / f64::from(n)), z)));
        p
    };
    g.add(outward(loft(&[ring(z), ring(mid), ring(z - long)], [true, true], m)).shaded(30.0));
    // A folding door in the side, with its handle and a sign.
    let w = (long * 0.62).min(0.62);
    let o = v(s * (x0 - 0.006), y0 + 0.98, mid);
    for k in [-0.25, 0.25] {
        g.add(slab(&round_box(w * 0.48, 1.84, 0.02, 2), o + Z * (k * w), Z, Y, 0.012, Mat::Tone1));
    }
    g.add(rbox([0.018, 0.10, 0.030], 0.006, Mat::Satin).at(o + v(-s * 0.012, 0.04, w * 0.10)).shaded(45.0));
    g.add(slab(&round_box(0.13, 0.05, 0.008, 1), v(s * (x0 - 0.010), y0 + 1.96, mid), Z, Y, 0.012, Mat::Glow));
    // Ovens, boxes and carts towards the front.
    let wide = room.half(z, y0 + 0.9) - x0;
    if wide > 0.45 {
        let face = z + 0.004;
        let cols = ((wide / 0.33) as usize).clamp(1, 4);
        let step = wide / cols as f64;
        for i in 0..cols {
            let x = s * (x0 + step * (i as f64 + 0.5));
            for (y, h, m) in [(0.53, 0.98, Mat::Satin), (1.30, 0.30, Mat::Satin), (1.64, 0.32, Mat::Tone1)] {
                g.add(slab(&round_box(step * 0.90, h, 0.015, 1), v(x, y0 + y, face), X, Y, 0.014, m));
                g.add(rbox([step * 0.36, 0.018, 0.018], 0.005, Mat::Tone4).at(v(x, y0 + y + h * 0.40, face + 0.014)).shaded(45.0));
            }
        }
        g.add(rbox([wide * 0.96, 0.030, 0.10], 0.006, Mat::Satin).at(v(s * (x0 + wide / 2.0), y0 + 1.06, face + 0.03)).shaded(45.0));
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
        v((a - 0.5) * (wide - 0.05), 0.012 - 0.05 * (PI * b).sin() * (0.4 + 0.6 * (PI * a).sin()), 0.02 + 0.40 * b)
    });
    g.add(seat.clone().facing(Y).shaded(60.0));
    g.add(seat.at(-Y * 0.006).facing(-Y).shaded(60.0));
    for k in 0..4 {
        let x = (f64::from(k) - 1.5) * (wide * 0.24);
        let p = [v(x, 0.93, -0.045), v(x, 0.5, -0.060), v(x, 0.05, 0.0)];
        g.add(outward(sweep(&p, Some(&[Z; 3]), &bar_section(0.045, 0.004, 0.001), Mat::Belt)).shaded(60.0));
    }
    for y in [0.25, 0.48, 0.70] {
        let p = [v(-w + 0.03, y, -0.050), v(w - 0.03, y, -0.050)];
        g.add(outward(sweep(&p, Some(&[Z; 2]), &bar_section(0.045, 0.004, 0.001), Mat::Belt)).shaded(60.0));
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
        let p = [v(-0.28, 0.01, z), v(-0.24, 0.105, z), v(0.0, 0.112, z), v(0.24, 0.105, z), v(0.28, 0.01, z)];
        let ups = [-X, Y, Y, Y, X];
        g.add(outward(sweep(&p, Some(&ups), &bar_section(0.05, 0.004, 0.001), Mat::Belt)).shaded(60.0));
    }
    g
}

/// Freight on a pallet, under a net.
fn freight(w: f64, h: f64, l: f64, m: Mat) -> Geo {
    let mut g = rbox([w, 0.06, l], 0.012, Mat::Satin).at(Y * 0.03).shaded(45.0);
    // The box is narrower at its top, like the hull.
    let ring = |z: f64, k: f64| -> Vec<V> {
        let a = w * 0.485 * k;
        [(-a, 0.07), (-a, h * 0.66), (-a * 0.70, h), (a * 0.70, h), (a, h * 0.66), (a, 0.07)]
            .iter()
            .map(|(x, y)| v(*x, *y, z))
            .collect()
    };
    let e = l / 2.0 - 0.02;
    g.add(outward(loft(&[ring(e, 0.985), ring(e - 0.03, 1.0), ring(-e + 0.03, 1.0), ring(-e, 0.985)], [true, true], m)).shaded(30.0));
    let over = |z: f64| -> Vec<V> {
        ring(z, 1.004).into_iter().map(|p| v(p.x, p.y + if p.y > h * 0.8 { 0.008 } else { 0.0 }, p.z)).collect()
    };
    for k in 0..5 {
        let z = (f64::from(k) - 2.0) * l * 0.22;
        g.add(tube(&over(z), 0.012, 6, Mat::Belt).shaded(60.0));
    }
    for i in 0..6 {
        let (a, b) = (over(e)[i], over(-e)[i]);
        g.add(stick(a, b, 0.012, 6, Mat::Belt));
    }
    g
}

/// The word over a way out, lit.
fn exit(at: V, s: f64) -> Geo {
    let mut g = rbox([0.26, 0.09, 0.03], 0.01, Mat::Tone1).at(at).shaded(45.0);
    let f = |q: [f64; 2], up: f64| at + v(-s * q[0] * 0.05, (q[1] - 0.5) * 0.05, s * (0.0158 + up * 0.002));
    g.add(letters("EXIT", 0.17, 1.0, Mat::LedRed, f, Z * s));
    g
}
