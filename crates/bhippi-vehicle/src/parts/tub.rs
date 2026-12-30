//! A tub that goes round the wheels: where a cab stands over its front axle,
//! the walls end on a box over each wheel and the floor runs between them.

use std::f64::consts::PI;

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::spec::Cabin;

/// The radius of a box's long edges, and how far below the floor its foot
/// goes, so that nothing shows between them.
const EDGE: f64 = 0.045;
const SINK: f64 = 0.012;

/// How high the box over a wheel stands at z: its back is round.
fn back([z0, y0, r, _]: &[f64; 4], z: f64) -> f64 {
    let d = r * r - (z - z0) * (z - z0);
    if d > 0.0 { y0 + d.sqrt() } else { f64::MIN }
}

/// Half of its length at a height; 0 above it.
fn reach([_, y0, r, _]: &[f64; 4], y: f64) -> f64 {
    let up = (y - y0).max(0.0);
    (r * r - up * up).max(0.0).sqrt()
}

/// What a wall stands on at z: the floor, or the box over a wheel.
pub(crate) fn foot(c: &Cabin, z: f64) -> f64 {
    c.wells.iter().map(|w| back(w, z)).fold(c.floor, f64::max)
}

/// The longest part of a stretch (front, rear) that no box reaches at this
/// height.
pub(crate) fn clear(c: &Cabin, y: f64, stretch: [f64; 2]) -> [f64; 2] {
    c.wells.iter().fold(stretch, |[a, b], w| {
        let h = reach(w, y);
        let (front, rear) = (w[0] + h + 0.01, w[0] - h - 0.01);
        if h <= 0.0 || rear >= a || front <= b {
            [a, b]
        } else if a - front >= rear - b {
            [a, front]
        } else {
            [rear, b]
        }
    })
}

/// Floor, walls and the boxes over the wheels; all of it looks inwards.
pub(crate) fn tub(c: &Cabin) -> Geo {
    let low = if c.style == "race" { Mat::RimDark } else { Mat::Carpet };
    let ([z0, z1], [half, belt], r) = (c.ends, c.belt, 0.10);
    // Down from the belt: heights, and how far in the wall stands there.
    let steps = [
        (belt, 0.0),
        (belt - 0.05, 0.035),
        (belt - 0.22, 0.05),
        (mix(c.floor, belt, 0.35), 0.10),
        (c.floor + 0.05, 0.13),
        (c.floor, 0.16),
    ];
    let lean = |y: f64| -> f64 {
        let k = (1..steps.len() - 1).find(|k| y >= steps[*k].0).unwrap_or(steps.len() - 1);
        let ((a, p), (b, q)) = (steps[k - 1], steps[k]);
        mix(p, q, ((a - y) / (a - b).max(1e-6)).clamp(0.0, 1.0))
    };
    // Once round at the belt: places, and which way each goes in.
    let corners = [(1.0, 1.0, 0.0), (-1.0, 1.0, 90.0), (-1.0, -1.0, 180.0), (1.0, -1.0, 270.0)];
    let corner = |i: usize, k: usize| -> (V, V) {
        let (sx, sz, from) = corners[i % 4];
        let a = f64::to_radians(from + 22.5 * k as f64);
        let z = if sz > 0.0 { z0 - r } else { z1 + r };
        (v(sx * (half - r) + r * a.cos(), 0.0, z + r * a.sin()), v(-sx, 0.0, -0.5 * sz))
    };
    // Where the front and the rear wall pass the side of a box, a column of
    // quads goes down on either side of it.
    let past = |w: &[f64; 4]| (w[3] + 0.015) / (1.0 - 0.16 / (half - r));
    let mut path: Vec<(V, V)> = Vec::new();
    for i in 0..4 {
        path.extend((0..4).map(|k| corner(i, k)));
        let (a, b) = (corner(i, 4), corner(i + 1, 0));
        let (long, step) = ((b.0 - a.0).len(), if i % 2 == 1 { 0.045 } else { 0.15 });
        let n = (long / step).ceil().max(1.0);
        // On either side of a box two columns close together.
        let near: Vec<f64> = (c.wells.iter().filter(|_| i % 2 == 0).map(past))
            .flat_map(|x| [-x - 0.02, -x, x, x + 0.02])
            .map(|x| 0.5 + x / long)
            .collect();
        let mut stops: Vec<f64> = (0..n as usize)
            .map(|k| k as f64 / n)
            .filter(|s| *s == 0.0 || near.iter().all(|t| (s - t).abs() * long > 0.03))
            .chain(near.iter().copied())
            .collect();
        stops.sort_by(f64::total_cmp);
        path.extend(stops.iter().map(|t| (a.0 + (b.0 - a.0) * *t, a.1 + (b.1 - a.1) * *t)));
    }
    let at = |(p, d): (V, V), y: f64| p + d * lean(y) + Y * y;
    // Each column of the walls ends on the floor or on a box.
    let feet: Vec<f64> = path
        .iter()
        .map(|p| {
            let mut y = c.floor;
            for _ in 0..8 {
                let q = at(*p, y);
                let beside = |w: &&[f64; 4]| p.0.x.abs() > past(w) + 0.01;
                let over = c.wells.iter().filter(beside).map(|w| back(w, q.z));
                y = over.fold(c.floor, f64::max).min(belt - 0.06);
            }
            y
        })
        .collect();
    let mut rows = vec![belt];
    for (w, n) in steps.windows(2).zip([1, 2, 2, 3, 1]) {
        rows.extend((1..=n).map(|k| mix(w[0].0, w[1].0, f64::from(k) / f64::from(n))));
    }
    let n = path.len();
    let mut walls = grid(n, rows.len() - 1, Mat::Trim, |i, j| {
        let i = i % n;
        let y = belt - (belt - rows[j]) * (belt - feet[i]) / (belt - c.floor);
        at(path[i], y)
    });
    for (q, m) in walls.m.iter_mut().enumerate() {
        if q / n >= 3 {
            *m = low;
        }
    }
    let mut g = walls.facing_first(v(-1.0, 0.0, -0.5));

    let mut wells = c.wells.clone();
    wells.sort_by(|a, b| b[0].total_cmp(&a[0]));
    let (front, rear, wide) = (z0 - 0.08, z1 + 0.08, half - 0.16);
    // The floor in rows across: its whole width, narrower between two boxes.
    let mut stops: Vec<f64> = [0.0, 0.012, 0.03, 0.06, r]
        .into_iter()
        .flat_map(|d| [front - d, rear + d])
        .chain((1..).map(|k| front - 0.14 * f64::from(k)).take_while(|z| *z > rear))
        .collect();
    stops.sort_by(|a, b| b.total_cmp(a));
    let mut sheet = |a: f64, b: f64, side: &dyn Fn(f64) -> [f64; 2], across: usize| {
        let mut z = vec![a];
        z.extend(stops.iter().copied().filter(|z| *z < a - 0.006 && *z > b + 0.006));
        z.push(b);
        let f = |i: usize, j: usize| {
            let [p, q] = side(z[j]);
            v(mix(p, q, i as f64 / across as f64), c.floor, z[j])
        };
        g.add(grid(across, z.len() - 1, low, f).looking(Y));
    };
    let whole = |z: f64| {
        let d = (front - z).min(z - rear).clamp(0.0, r);
        let x = wide - r + (r * r - (r - d) * (r - d)).sqrt();
        [-x, x]
    };
    let mut from = front;
    for w in &wells {
        let h = reach(w, c.floor);
        let (a, b, x) = ((w[0] + h).min(front), (w[0] - h).max(rear), w[3] + 0.02);
        if from - a > 0.01 {
            sheet(from, a, &whole, 12);
        }
        sheet(a, b, &|_| [-x, x], 8);
        // It goes a little way under the rounded feet of the box.
        for s in [-1.0, 1.0] {
            if a < front {
                sheet(a, a - 0.02, &|_| [s * x, s * wide], 4);
            }
            if b > rear {
                sheet(b + 0.02, b, &|_| [s * x, s * wide], 4);
            }
        }
        from = b;
    }
    if from - rear > 0.01 {
        sheet(from, rear, &whole, 12);
    }

    for w in &wells {
        let [zc, yc, big, inner] = *w;
        let sink = c.floor - SINK;
        // From the front foot over the back to the rear one, or as far as the
        // walls behind it and in front of it: z and height.
        let line = |r: f64| -> Vec<[f64; 2]> {
            let a = ((sink - yc) / r).clamp(0.0, 0.98).asin();
            let low = (yc - sink).max(0.0);
            let long = r * (PI - 2.0 * a) + 2.0 * low;
            let on = |s: f64| -> [f64; 2] {
                let b = a + (s - low) / r;
                match s {
                    s if s < low => [zc + r, sink + s],
                    s if s > long - low => [zc - r, sink + long - s],
                    _ => [zc + r * b.cos(), yc + r * b.sin()],
                }
            };
            let room = |s: &f64| {
                let ([z, y], k) = (on(*s), 0.5 * lean(on(*s)[1]) - 0.012);
                z <= z0 - k && z >= z1 + k || y >= belt
            };
            let all = (0..=400).map(|k| long * f64::from(k) / 400.0);
            let (from, to) =
                all.filter(room).fold((long, 0.0), |(a, b): (f64, f64), s| (a.min(s), b.max(s)));
            (0..=32).map(|k| on(mix(from, to, f64::from(k) / 32.0))).collect()
        };
        let (top, edge) = (line(big), line(big - EDGE));
        for s in [-1.0, 1.0] {
            // Over the wheel from the wall inwards, then round the edge.
            let shell = grid(top.len() - 1, 11, low, |i, j| {
                let [z, y] = top[i];
                if j <= 6 {
                    let wall = half - lean(y) + 0.006;
                    return v(s * mix(wall, inner + EDGE, j as f64 / 6.0), y, z);
                }
                let a = (j - 6) as f64 / 5.0 * PI / 2.0;
                let [p, q] = [0, 1].map(|k| mix(edge[i][k], top[i][k], a.cos()));
                v(s * (inner + EDGE * (1.0 - a.sin())), q, p)
            });
            g.add(shell.looking(v(-s, 1.0, 0.0)));
            // Its side, down to the floor.
            let mut rim: Vec<[f64; 2]> = Vec::new();
            for p in &edge {
                match rim.last_mut() {
                    Some(q) if (q[0] - p[0]).abs() < 1e-6 => q[1] = q[1].max(p[1]),
                    _ => rim.push(*p),
                }
            }
            let side = grid(rim.len() - 1, 4, low, |i, j| {
                let [z, y] = rim[i];
                v(s * inner, mix(y, sink - 0.02, j as f64 / 4.0), z)
            });
            g.add(side.looking(v(-s, 0.0, 0.0)));
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cab(floor: f64) -> Cabin {
        Cabin {
            style: "work".into(),
            floor,
            belt: [1.17, 1.25],
            ends: [4.11, 1.29],
            wells: vec![[2.85, 0.505, 0.62, 0.605]],
            ..Cabin::default()
        }
    }

    #[test]
    fn floor_and_walls_go_round_the_wheels() {
        // A floor above the axle, and one below it.
        for floor in [0.70, 0.42] {
            let g = tub(&cab(floor));
            for p in &g.p {
                let r = ((p.z - 2.85).powi(2) + (p.y - 0.505).powi(2)).sqrt();
                let out = r > 0.57 || p.x.abs() < 0.63 && (p.y - floor).abs() < 0.04;
                assert!(out || (p.x.abs() - 0.605).abs() < 1e-6, "{p:?} stands in the wheel");
            }
            for q in &g.q {
                let area = g.face_normal(*q).len();
                assert!(area > 1e-7, "no area at {:?}", q.map(|i| g.p[i as usize]));
            }
            // It looks inwards: up from the floor, to the middle from the walls.
            let up = g.q.iter().filter(|q| g.face_normal(**q).unit().y < -0.05).count();
            assert_eq!(up, 0, "something looks down");
        }
    }

    #[test]
    fn a_door_lining_keeps_clear_of_the_box() {
        let c = cab(0.70);
        let [a, b] = clear(&c, 0.85, [3.825, 2.92]);
        assert!(a == 3.825 && b > 3.35 && b < 3.40);
        let [a, b] = clear(&c, 0.85, [3.32, 1.58]);
        assert!(a > 2.30 && a < 2.35 && b == 1.58);
        // Above the box, and in a cabin without one, nothing changes.
        assert_eq!(clear(&c, 1.20, [3.8, 2.0]), [3.8, 2.0]);
        assert_eq!(clear(&Cabin::default(), 0.3, [0.6, -0.4]), [0.6, -0.4]);
        assert_eq!(foot(&c, 1.5), 0.70);
        assert!((foot(&c, 2.85) - 1.125).abs() < 1e-9);
    }
}
