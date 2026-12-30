//! The inside: tub, dashboard, console, seats, door linings, what hangs
//! under the roof, roll cage.

use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::soft::*;
use crate::parts::trim::{boxed, mat};
use crate::parts::{dash, doors, seats, tub};
use crate::spec::{Cabin, Look, Side};

const FLAT: [f64; 3] = [0.0; 3];
const SAME: [f64; 2] = [1.0, 1.0];

pub(crate) use crate::parts::seats::seat;

pub(crate) fn steering(at: V, tilt: f64, r: f64, race: bool, letter: &str) -> Geo {
    let style = if race { "race" } else { "sport" };
    dash::wheel(at, tilt, r, style, [Mat::Leather, Mat::Leather2], letter)
}

/// What the seats' middles and the doors' insets are made of.
fn middle(c: &Cabin, m2: Mat) -> Mat {
    match (c.style.as_str(), m2) {
        ("sport", Mat::Leather2) => Mat::Perf,
        ("lux", Mat::Leather2) => Mat::Quilt,
        _ => m2,
    }
}

/// What closes the gap between the room's edge and the bodywork, so that no
/// daylight comes in past the dashboard: from the middle along the foot of
/// the windscreen with the slot that keeps the glass clear, round under the
/// pillars' linings, and on along the doors as their window sills. `sill`
/// tells how high it goes at the side there; none where the side is open.
pub(crate) fn shelf(
    c: &Cabin,
    foot: &Line,
    skin: &Master,
    sill: &dyn Fn(f64) -> Option<f64>,
) -> Geo {
    let mut foot: Vec<V> = foot.even(32).iter().map(|p| v(p.x.abs(), p.y, p.z)).collect();
    if foot[0].x > foot[foot.len() - 1].x {
        foot.reverse();
    }
    let (n, end) = (foot.len() - 1, foot[foot.len() - 1]);
    let ([half, belt], [z0, z1], r) = (c.belt, c.ends, 0.10);
    // From the glass's corner along the skin to the sill in a hand's
    // breadth, then along it.
    let last = z1 + r;
    let from = (end.z - 0.12).max(last);
    let at = |z: f64| v(half + 0.05, sill(z).unwrap_or(belt), z);
    let corner = 5;
    foot.extend((1..corner).map(|k| end.lerp(at(from), k as f64 / corner as f64)));
    let foot: Vec<(V, V)> = foot.iter().map(|p| skin.snap(*p)).collect();
    // The room's upper edge, from the middle of the far wall outwards; see
    // the tub.
    let mut wall = vec![v(0.0, belt, z0)];
    wall.extend([90.0f64, 67.5, 45.0, 22.5, 0.0].map(|a| {
        let (s, c) = a.to_radians().sin_cos();
        v(half - r + r * c, belt, z0 - r + r * s)
    }));
    let wall = Line::new(wall).even(n);
    let beside = |z: f64| {
        let t = ((end.z - z) / (end.z - last).max(1e-3)).clamp(0.0, 1.0);
        v(half, belt, mix(z0 - r, last, t))
    };
    // How it runs from the one to the other; its last step goes up to the
    // glass, and in under the bodywork beside it.
    let rows = [0.0, 0.35, 0.70, 0.78, 0.86, 1.0];
    let glass = v(0.0, foot[0].0.y + 0.3, foot[0].0.z - 0.5);
    let under = |x: f64, z: f64| -> f64 {
        let (p, face) = skin.seen(Side::T, x, z);
        let there = (p.x - x).abs() < 0.01 && (p.z - z).abs() < 0.01 && face.y > 0.3;
        if there { p.y - 0.024 } else { f64::MAX }
    };
    // It hangs down behind the room's wall, whose corners are cut straight.
    let hem = |a: V| a - Y * 0.055;
    let mut ways: Vec<Vec<V>> = (0..foot.len())
        .map(|i| {
            let (p, face) = foot[i];
            let along = foot[(i + 1).min(foot.len() - 1)].0 - foot[i.saturating_sub(1)].0;
            let out = face.cross(along).unit();
            let out = if out.dot(p - glass) < 0.0 { -out } else { out };
            // Inside the glass's own edge, or in under the bodywork beside it.
            let (a, to, top) = if i <= n {
                let at = |back: f64, deep: f64| p - out * back - face * deep;
                (wall[i], at(0.0085, 0.022), at(0.0065, 0.0045))
            } else {
                (beside(p.z), p - face * 0.022, p + out * 0.014 - face * 0.007)
            };
            let mut way = vec![hem(a)];
            way.extend(rows.iter().map(|t| {
                // Hollow, so that it stays clear of a glass that bulges in, and
                // below the edges of the panels where it is under them.
                let q = a.lerp(to, *t);
                let y = q.y - 0.010 * (1.0 - (t * 2.0 - 1.0).powi(2));
                v(q.x, y.min(under(q.x, q.z)), q.z)
            }));
            way.push(top);
            way
        })
        .collect();
    // Along the side: level to the bodywork, then up behind its lining.
    let m = ((from - last) / 0.06).ceil().max(1.0) as usize;
    let on = |z: f64, y: f64, deep: f64| -> V {
        let (p, face) = skin.seen(Side::S, z, y);
        let near = (p.z - z).abs() < 0.03 && (p.y - y).abs() < 0.03 && p.x > half * 0.5;
        if near { p - face * deep } else { v(half + 0.02, y, z) }
    };
    let mut open = vec![false; ways.len()];
    if from > last {
        // On round the room's far corner, where a door may end behind it.
        for k in 0..=m + 2 {
            let round = k.saturating_sub(m) as f64;
            let z = mix(from, last, (k as f64 / m as f64).min(1.0)) - round * 0.055;
            let (sn, cs) = (round * 45.0).to_radians().sin_cos();
            let a = beside(z.max(last)) - v(r * (1.0 - cs), 0.0, r * sn);
            let top = sill(z);
            open.push(top.is_none());
            let mid = on(z, belt + 0.004, 0.016);
            let mid = v(mid.x.max(half + 0.001), mid.y, mid.z);
            let up = on(z, top.unwrap_or(belt).max(belt + 0.008), 0.010);
            let mut way = vec![hem(a)];
            way.extend(rows[..5].iter().map(|t| a.lerp(mid, t / rows[4])));
            way.extend([mid.lerp(up, 0.4), up]);
            ways.push(way);
        }
    }
    let race = c.style == "race";
    let (m, wide) = (if race { Mat::RimDark } else { Mat::Trim }, ways.len() - 1);
    let mut g = grid(wide, rows.len() + 1, m, |i, j| ways[i][j]);
    if !race {
        for i in n / 10..n * 3 / 4 {
            g.m[4 * wide + i] = Mat::Dark;
        }
    }
    let mut g = g.looking(Y);
    g.keep(|k| !open[k % wide] && !open[k % wide + 1]);
    let g = g.shaded(40.0);
    // At the corners the glass may end behind the far wall: it is seen from
    // below there.
    let mut below = g.clone();
    for (p, n) in below.p.iter_mut().zip(&g.n) {
        *p = *p - *n * 0.0008;
    }
    let mut g = g;
    g.add(below.flipped());
    g.both()
}

/// `over` tells the height of the roof's lining at x and z.
pub(crate) fn cabin(c: &Cabin, over: &dyn Fn(f64, f64) -> f64) -> Result<Geo, String> {
    let (m, m2) = (mat(&c.m)?, mat(&c.m2)?);
    let race = c.style == "race";
    let work = c.style == "work";
    let mut g = Geo::default();
    // The tub: walls facing in, floor facing up.
    let [z0, z1] = c.ends;
    let [half, belt] = c.belt;
    let ring = |shrink: f64, y: f64| -> Vec<V> {
        let (w, r) = (half - shrink, 0.10);
        let (front, rear) = (z0 - shrink * 0.5, z1 + shrink * 0.5);
        let mut p = Vec::new();
        for (cx, cz, from) in [
            (w - r, front - r, 0.0),
            (-w + r, front - r, 90.0),
            (-w + r, rear + r, 180.0),
            (w - r, rear + r, 270.0),
        ] {
            for k in 0..=2 {
                let a = f64::to_radians(from + 45.0 * k as f64);
                p.push(v(cx + r * a.cos(), y, cz + r * a.sin()));
            }
        }
        // Long sides in steps, so that light falls evenly on them.
        let l = Line::new({
            let mut q = p.clone();
            q.push(p[0]);
            q
        });
        let mut e = l.even(40);
        e.pop();
        e
    };
    let rings = [
        ring(0.0, belt),
        ring(0.035, belt - 0.05),
        ring(0.05, belt - 0.22),
        ring(0.10, mix(c.floor, belt, 0.35)),
        ring(0.13, c.floor + 0.05),
        ring(0.16, c.floor),
    ];
    let round_wheels = !c.wells.is_empty();
    let mut walls = loft(&rings, [false, false], Mat::Trim);
    for (q, x) in walls.m.iter_mut().enumerate() {
        if q / 40 >= 2 {
            *x = if race { Mat::RimDark } else { Mat::Carpet };
        }
    }
    let q = walls.q[0];
    let f = walls.face_normal(q);
    let p = walls.p[q[0] as usize];
    let inwards = f.dot(v(-p.x, 0.0, (z0 + z1) / 2.0 - p.z)) > 0.0;
    let bottom = cap_of(&rings[5], if race { Mat::RimDark } else { Mat::Carpet });
    if round_wheels {
        g.add(tub::tub(c));
    } else {
        g.add(if inwards { walls } else { walls.flipped() });
        g.add(if bottom.face_normal(bottom.q[0]).y > 0.0 { bottom } else { bottom.flipped() });
    }
    let mut g = g.shaded(40.0);
    let driver = dash::driver(c);
    let [dz, _, _] = c.dash;
    let mid = middle(c, m2);
    g.add(dash::dash(c, m, mid));
    let first = c.rows.first().map_or(-0.1, |r| r.0);
    let pair = c.rows.first().is_some_and(|r| r.1 == 2);
    if pair && !race {
        g.add(dash::console(c, m, m2));
    }
    if race {
        // A long lever to shift, and one for the rear brakes.
        let s = -driver.signum();
        let x = driver + s * (c.seat_x.min(0.36) * 0.86).max(0.24);
        for (z, high, lean, cap) in
            [(first + 0.42, 0.40, 0.05, Mat::Satin), (first + 0.30, 0.32, 0.08, Mat::Ruby)]
        {
            let foot = v(x, c.floor + 0.02, z);
            g.add(boxed(
                foot + v(0.0, 0.04, 0.0),
                [0.050, 0.090, 0.100],
                0.010,
                FLAT,
                [0.8, 0.8],
                Mat::Satin,
            ));
            let p = [
                foot + v(0.0, 0.06, 0.0),
                foot + v(0.0, high * 0.6, -lean * 0.4),
                foot + v(0.0, high, -lean),
            ];
            g.add(tube(&spline(&p, &[], false, 5), 0.0085, 10, Mat::RimDark).shaded(60.0));
            g.add(
                lathe(
                    &[
                        (0.0, 0.010),
                        (0.006, 0.017),
                        (0.05, 0.0175),
                        (0.062, 0.015),
                        (0.066, 0.0005),
                    ],
                    16,
                    cap,
                )
                .moved(|p| v(p.y, p.x, -p.z) + foot + v(0.0, high - 0.02, -lean))
                .shaded(45.0),
            );
        }
    }
    // Door linings, one beside each of the first two rows.
    if c.roof > 0.0 || c.style != "race" {
        for s in [-1.0, 1.0] {
            let mut z = dz + 0.015;
            for (k, r) in c.rows.iter().enumerate().take(2) {
                let end = r.0 - if k == 0 { 0.32 } else { 0.24 };
                let [from, end] = tub::clear(c, belt - 0.40, [z, end]);
                if from - end < 0.35 || end < z1 {
                    continue;
                }
                g.add(doors::door(c, s, [from, end], k == 0, m, mid));
                z = end - 0.055;
            }
        }
    }
    // Seats.
    let last = c.rows.len().saturating_sub(1);
    for (k, (z, count)) in c.rows.iter().enumerate() {
        let y = c.hip + if k > 0 { 0.02 } else { 0.0 };
        match (k, count) {
            (_, 0) => {}
            (0, 1) => g.add(seat(v(driver, y, *z), &c.style, c.low, m, m2)),
            (_, 1) => g.add(seat(v(0.0, y, *z), "bench", c.low, m, m2)),
            (0, 2) => {
                for s in [-1.0, 1.0] {
                    g.add(seat(v(s * c.seat_x, y, *z), &c.style, c.low, m, m2));
                }
            }
            (_, 2) if c.style == "lux" && k == last && k == 1 => {
                // Two seats of their own, with a rest for the arms between.
                for s in [-1.0, 1.0] {
                    g.add(seat(v(s * c.seat_x, y, *z), "lux", c.low, m, m2));
                }
                let w = (c.seat_x - 0.275) * 2.0;
                if w > 0.09 {
                    g.add(boxed(
                        v(0.0, y - 0.03, z + 0.14),
                        [w, 0.24, 0.62],
                        0.030,
                        FLAT,
                        [0.94, 0.96],
                        m,
                    ));
                    g.add(boxed(
                        v(0.0, y + 0.096, z + 0.24),
                        [w * 0.80, 0.012, 0.30],
                        0.005,
                        FLAT,
                        SAME,
                        dash::decor(c),
                    ));
                }
            }
            (_, n) => {
                let kind = (c.low, k == 0 && c.rows.len() > 1);
                g.add(seats::bench(v(0.0, y, *z), half - 0.155, *n, kind, m, mid));
            }
        }
    }
    // Pedals, drilled, and a rest for the left foot.
    let feet = v(driver, c.floor + 0.135, dz + 0.17);
    let pedals = [(-0.105, 0.050, 0.130, -0.015), (0.020, 0.074, 0.058, 0.010)];
    for (x, w, h, y) in pedals.into_iter().filter(|_| !c.alone) {
        let x = if driver > 0.0 { x } else { -x };
        let f = Face {
            at: feet + v(x, y, 0.0),
            right: v(-1.0, 0.0, 0.0),
            up: turned(Y, [34.0, 0.0, 0.0]),
        };
        let old = c.style == "classic";
        let pad = if old { Mat::Rubber } else { Mat::Satin };
        g.add(f.on(rbox([w, h, 0.007], 0.003, pad)).shaded(50.0));
        for i in 0..if old { 0 } else { 8 } {
            let (a, b) = (f64::from(i % 2) - 0.5, (f64::from(i / 2) - 1.5) / 4.0);
            g.add(
                lathe(&[(0.0030, 0.0056), (0.0052, 0.0050), (0.0054, 0.0005)], 10, Mat::Rubber)
                    .moved(|p| f.lathe(v(a * w * 0.52, b * h * 0.92, 0.0), p))
                    .shaded(40.0),
            );
        }
        g.add(
            tube(
                &[
                    f.put(v(0.0, h * 0.2, -0.004)),
                    f.put(v(0.0, h * 0.2 + 0.05, -0.05)),
                    f.put(v(0.0, 0.26, -0.06)),
                ],
                0.006,
                8,
                Mat::RimDark,
            )
            .shaded(60.0),
        );
    }
    // Mats with a bound edge.
    if !race {
        for s in [-1.0, 1.0] {
            let (mut a, mut b) = (dz + 0.02, first + 0.20);
            if c.wells.iter().any(|w| c.seat_x + 0.20 > w[3]) {
                [a, b] = tub::clear(c, c.floor, [a, b]);
            }
            if a - b > 0.25 {
                let at = v(s * c.seat_x, c.floor + 0.007, (a + b) / 2.0);
                g.add(boxed(at, [0.40, 0.012, a - b], 0.0055, FLAT, SAME, Mat::Leather));
                g.add(boxed(
                    at + v(0.0, 0.0014, 0.0),
                    [0.380, 0.012, a - b - 0.020],
                    0.0055,
                    FLAT,
                    SAME,
                    Mat::Carpet,
                ));
            }
        }
    }
    // Behind the last seats: a shelf under a sloping window, or the floor
    // for luggage.
    let back = c.rows.last().map_or(first, |r| r.0) - 0.30;
    if c.roof > 0.0 && !race && !work && back - z1 > 0.14 {
        let shelf = c.roof_ends[1] > z1 + 0.25;
        let y = if shelf { belt - 0.012 } else { c.hip - 0.10 };
        let w = half - if shelf { 0.020 } else { 0.060 };
        let sheet = grid(12, 6, if shelf { Mat::Trim } else { Mat::Carpet }, |i, j| {
            let (x, t) = (f64::from(i as u32) / 6.0 - 1.0, j as f64 / 6.0);
            v(
                x * w,
                y - if shelf { 0.03 * (1.0 - t).powi(6) } else { 0.0 },
                mix(back + 0.02, z1 + 0.012, t),
            )
        });
        g.add(sheet.facing(Y).shaded(50.0));
        if shelf {
            for s in [-1.0, 1.0] {
                let f = Face {
                    at: v(s * w * 0.58, y + 0.001, mix(back, z1, 0.52)),
                    right: v(-1.0, 0.0, 0.0),
                    up: Z,
                };
                g.add(speaker(&f, 0.066));
            }
        }
    }
    if c.roof > 0.0 {
        let [a, b] = c.roof_ends;
        if !race {
            // A mirror without a frame, hung from the windscreen.
            let y = over(0.0, a);
            let at = v(0.0, y - 0.085, a + 0.055);
            let lean = if driver > 0.0 { -9.0 } else { 9.0 };
            let f = Face::new(at, -6.0, -lean);
            let shell = if c.style == "classic" { Mat::Chrome } else { Mat::Gloss };
            g.add(f.on(rbox([0.232, 0.062, 0.018], 0.0085, shell)).shaded(50.0));
            g.add(
                f.on(rbox([0.226, 0.056, 0.003], 0.0014, Mat::Mirror).at(v(0.0, 0.0, 0.0092)))
                    .shaded(50.0),
            );
            g.add(
                tube(
                    &[
                        at + v(0.0, 0.0, 0.010),
                        at + v(0.0, 0.034, 0.024),
                        v(0.0, y - 0.012, a + 0.050),
                    ],
                    0.0075,
                    10,
                    Mat::Trim,
                )
                .shaded(60.0),
            );
            // Lamps and switches over it.
            let z = a - 0.105;
            let y = over(0.0, z);
            g.add(boxed(
                v(0.0, y - 0.010, z),
                [0.150, 0.026, 0.190],
                0.010,
                [-3.0, 0.0, 0.0],
                SAME,
                if work { Mat::Trim } else { Mat::Gloss },
            ));
            for s in [-1.0, 1.0] {
                g.add(boxed(
                    v(s * 0.042, y - 0.0225, z - 0.040),
                    [0.046, 0.004, 0.052],
                    0.0018,
                    [-3.0, 0.0, 0.0],
                    SAME,
                    Mat::Lens,
                ));
                g.add(boxed(
                    v(s * 0.042, y - 0.0205, z - 0.040),
                    [0.034, 0.003, 0.040],
                    0.0014,
                    [-3.0, 0.0, 0.0],
                    SAME,
                    Mat::Reflector,
                ));
                for i in 0..2 {
                    g.add(boxed(
                        v(s * (0.018 + 0.030 * f64::from(i)), y - 0.0228, z + 0.030),
                        [0.022, 0.005, 0.018],
                        0.0022,
                        [-3.0, 0.0, 0.0],
                        SAME,
                        Mat::Plastic,
                    ));
                }
            }
            // Visors against the sun; they lean with the roof to its side too.
            for s in [-1.0, 1.0] {
                let x = s * c.roof_x * 0.56;
                let ends = |z: f64| [over(x - 0.17, a + z), over(x + 0.17, a + z)];
                let (p, q) = (ends(-0.015), ends(-0.150));
                let lean = ((q[0] + q[1] - p[0] - p[1]) / 0.270).atan().to_degrees();
                let side = ((p[1] + q[1] - p[0] - q[0]) / 0.68).atan().to_degrees();
                let y = (p[0] + p[1] + q[0] + q[1]) / 4.0 - 0.013;
                g.add(boxed(
                    v(x, y, a - 0.085),
                    [0.360, 0.013, 0.150],
                    0.006,
                    [-lean, 0.0, side],
                    SAME,
                    Mat::Lining,
                ));
                g.add(
                    tube(
                        &[
                            v(x - 0.17, p[0] - 0.010, a - 0.018),
                            v(x + 0.17, p[1] - 0.010, a - 0.018),
                        ],
                        0.0042,
                        8,
                        Mat::Trim,
                    )
                    .shaded(60.0),
                );
            }
            // Handles over the doors.
            for (k, r) in c.rows.iter().enumerate().take(2) {
                for s in [-1.0, 1.0] {
                    if k == 0 && s == driver.signum() {
                        continue;
                    }
                    let z = r.0 + 0.02;
                    let x = s * (c.roof_x + 0.015);
                    if z + 0.09 > a || z - 0.09 < b {
                        continue;
                    }
                    let y = over(x, z) - 0.004;
                    let p = [
                        v(x, y, z + 0.092),
                        v(x - s * 0.026, y - 0.034, z + 0.070),
                        v(x - s * 0.032, y - 0.042, z),
                        v(x - s * 0.026, y - 0.034, z - 0.070),
                        v(x, y, z - 0.092),
                    ];
                    let line = spline(&p, &[], false, 5);
                    let ups = vec![v(-s, -0.8, 0.0).unit(); line.len()];
                    g.add(
                        sweep(&line, Some(&ups), &bar_section(0.021, 0.011, 0.005), Mat::Lining)
                            .shaded(55.0),
                    );
                }
            }
        } else {
            // A wide mirror.
            let y = over(0.0, a);
            let f = Face::new(v(0.0, y - 0.075, a + 0.03), -6.0, 0.0);
            g.add(f.on(rbox([0.30, 0.055, 0.014], 0.006, Mat::Carbon)).shaded(50.0));
            g.add(
                f.on(rbox([0.292, 0.047, 0.003], 0.0014, Mat::Mirror).at(v(0.0, 0.0, 0.0068)))
                    .shaded(50.0),
            );
        }
    }
    if c.cage {
        let (x, top) =
            (c.roof_x.min(half - 0.05), if c.roof > 0.0 { c.roof - 0.03 } else { belt + 0.42 });
        let z = first - 0.36;
        let a = c.roof_ends[0];
        // With room behind the hoop its stays go down to the walls.
        let long = z1 < z - 0.62;
        let stay = (z - 0.92).max(z1 + 0.16);
        let mut pipe =
            |p: &[V]| g.add(tube(&spline(p, &[], false, 6), 0.020, 10, Mat::RimDark).shaded(60.0));
        pipe(&[
            v(half - 0.08, c.floor, z),
            v(half - 0.06, belt, z),
            v(x, top - 0.05, z),
            v(x - 0.12, top, z),
            v(-x + 0.12, top, z),
            v(-x, top - 0.05, z),
            v(-half + 0.06, belt, z),
            v(-half + 0.08, c.floor, z),
        ]);
        for s in [-1.0, 1.0] {
            pipe(&[
                v(s * x, top - 0.02, z),
                v(s * x, top - 0.01, a),
                v(s * (half - 0.07), belt, dz + 0.16),
                v(s * (half - 0.08), c.floor, dz + 0.16),
            ]);
            pipe(&[
                v(s * (half - 0.09), c.floor + 0.34, z),
                v(s * (half - 0.09), c.floor + 0.14, dz + 0.12),
            ]);
            pipe(&[
                v(s * (half - 0.09), c.floor + 0.14, z),
                v(s * (half - 0.09), c.floor + 0.40, dz + 0.12),
            ]);
            if long {
                pipe(&[v(s * x, top - 0.03, z), v(s * (half - 0.055), belt - 0.24, stay)]);
            } else {
                pipe(&[v(s * x, top - 0.03, z), v(s * x * 0.9, belt - 0.05, z - 0.55)]);
            }
        }
        pipe(&[v(x, top - 0.02, z), v(-x + 0.1, c.floor + 0.2, z)]);
        pipe(&[v(x, top - 0.02, a), v(-x, top - 0.02, a)]);
        if long {
            // Bolted to the walls, and a cross between the two.
            pipe(&[v(x, top - 0.05, z - 0.02), v(-half + 0.075, belt - 0.24, stay + 0.03)]);
            for s in [-1.0, 1.0] {
                let at = v(s * (half - 0.050), belt - 0.24, stay);
                let foot = boxed(at, [0.010, 0.130, 0.130], 0.004, FLAT, SAME, Mat::RimDark);
                g.add(foot);
                for (y, z) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                    let head = [(0.0, 0.0095), (0.007, 0.0095), (0.0085, 0.008), (0.009, 0.0005)];
                    let head = lathe(&head, 6, Mat::Steel).shaded(30.0);
                    let head = if s > 0.0 { head.turned([0.0, 180.0, 0.0]) } else { head };
                    g.add(head.at(at + v(-s * 0.005, y * 0.047, z * 0.047)));
                }
            }
        }
    }
    Ok(g)
}

/// The driver's eye, and the hip point of every seat.
pub(crate) fn places(c: &Cabin) -> ([f32; 3], Vec<[f32; 3]>) {
    let driver = if c.right_hand { -c.seat_x } else { c.seat_x };
    let first = c.rows.first().map_or(-0.1, |r| r.0);
    let top = if c.roof > 0.0 { c.roof - 0.10 } else { f64::MAX };
    let eye = v(driver, (c.hip + 0.64).min(top), first - 0.10);
    let mut seats = Vec::new();
    for (k, (z, n)) in c.rows.iter().enumerate() {
        let y = c.hip + if k > 0 { 0.02 } else { 0.0 };
        match n {
            0 => {}
            1 => seats.push(v(driver, y, *z).f32()),
            2 => seats.extend([1.0, -1.0].map(|s| v(s * c.seat_x, y, *z).f32())),
            n => {
                let w = (c.belt[0] - 0.16) * 2.0 / *n as f64;
                let mid = (*n as f64 - 1.0) / 2.0;
                seats.extend((0..*n).map(|i| v((i as f64 - mid) * w, y, *z).f32()));
            }
        }
    }
    (eye.f32(), seats)
}

/// Places to look from, one for each row and side that shows something else:
/// the driver's eyes over the wheel, the passenger's, one seat of every row
/// behind. All look ahead, a little down and to the middle. `over` tells the
/// height of the roof's lining at x and z.
pub(crate) fn views(c: &Cabin, over: &dyn Fn(f64, f64) -> f64) -> Vec<Look> {
    let (eye, seats) = places(c);
    let look = |n: &str, at: V, turn: f64| -> Look {
        let side = if at.x.abs() < 0.0625 { 0.0 } else { at.x.signum() };
        let (yaw, down) = ((side * turn).to_radians(), 9f64.to_radians());
        let to = at + v(-yaw.sin() * down.cos(), -down.sin(), yaw.cos() * down.cos()) * 2.0;
        let round = |p: V| [p.x, p.y, p.z].map(|x| (x * 1e4).round() / 1e4);
        Look { n: n.into(), at: round(at), to: round(to) }
    };
    let eye = V::of(eye.map(f64::from));
    let mut out = vec![look("Driver", eye, 7.0)];
    // On the other side from the driver there is more to see.
    let away = -if eye.x == 0.0 { 1.0 } else { eye.x.signum() };
    let mut first = 0;
    for (k, (_, n)) in c.rows.iter().enumerate() {
        let row = seats[first..first + n].iter().map(|p| V::of(p.map(f64::from)));
        first += n;
        let Some(p) = row.max_by(|a, b| (a.x * away).total_cmp(&(b.x * away))) else { continue };
        let mut at = p + v(0.0, 0.64, -0.10);
        if c.roof > 0.0 {
            at.y = at.y.min(over(at.x, at.z) - 0.10);
        }
        match k {
            0 if *n > 1 => out.push(look("Passenger", at, 7.0)),
            0 => {}
            1 => out.push(look("Rear seat", at, 15.0)),
            2 => out.push(look("Third row", at, 15.0)),
            k => out.push(look(&format!("Row {}", k + 1), at, 15.0)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_a_place_to_look_from_under_the_roof() {
        let rows = vec![(-0.1, 2), (-1.0, 3), (-1.7, 2)];
        let c = Cabin { rows, roof: 1.3, ..Cabin::default() };
        // A roof that falls away over the last row.
        let over = |_: f64, z: f64| if z < -1.5 { 0.98 } else { 1.3 };
        let all = views(&c, &over);
        let names: Vec<&str> = all.iter().map(|w| w.n.as_str()).collect();
        assert_eq!(names, ["Driver", "Passenger", "Rear seat", "Third row"]);
        assert!(all[0].at[0] > 0.0 && all[1..].iter().all(|w| w.at[0] < 0.0));
        for w in &all {
            assert!(w.at[1] < over(0.0, w.at[2]) - 0.09, "{} looks through the roof", w.n);
            // Ahead, a little down and to the middle.
            assert!(w.to[2] > w.at[2] + 1.5 && w.to[1] < w.at[1], "{}", w.n);
            assert!(w.to[0].abs() < w.at[0].abs(), "{}", w.n);
        }
        // The wheel on the right; one seat alone has no passenger.
        let right = views(&Cabin { right_hand: true, ..c }, &over);
        assert!(right[0].at[0] < 0.0 && right[1].at[0] > 0.0);
        let one = views(&Cabin { rows: vec![(-0.1, 1)], ..Cabin::default() }, &over);
        assert_eq!(one.len(), 1);
    }

    /// Tells where daylight comes in, and beside what: `IDS` as below.
    /// `cargo test daylight_places -- --ignored --nocapture`
    #[test]
    #[ignore = "a list for the maker of the vehicles"]
    fn daylight_places() {
        let ids = std::env::var("IDS").unwrap_or_default();
        for id in ids.split_whitespace() {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vehicles");
            let spec = crate::load(&dir.join(format!("{id}{}", crate::FILE))).unwrap();
            let spec = crate::air::expanded(&crate::warp::stretched(&spec)).unwrap();
            let (shop, pieces) = crate::pieces(&spec, false).unwrap();
            let (mut tris, mut mats) = (Vec::new(), Vec::new());
            for p in &pieces {
                for (q, m) in p.geo.q.iter().zip(&p.geo.m) {
                    let [a, b, c, d] = q.map(|i| p.geo.p[i as usize] + p.at);
                    tris.extend([[a, b, c], [a, c, d]]);
                    mats.extend([*m, *m]);
                }
            }
            let tree = crate::tree::Tree::new(tris.clone());
            let c = spec.cabin.as_ref().unwrap();
            let eyes: Vec<_> = views(c, &crate::roof_over(&shop, c));
            let mut told: std::collections::BTreeMap<_, (usize, V)> = Default::default();
            for (n, left, up) in daylight(id, 0.5) {
                let w = eyes.iter().find(|w| n.starts_with(w.n.as_str())).unwrap();
                let side = if n.ends_with("other side") { -1.0 } else { 1.0 };
                let eye = v(w.at[0] * side, w.at[1], w.at[2]);
                let ((s, c), (h, r)) = (left.to_radians().sin_cos(), up.to_radians().sin_cos());
                let way = v(s * r, h, c * r);
                // Where the ray passes closest to anything.
                let mut best = (1.0, V::default(), 0u32);
                let mut t = 0.3;
                while t < 4.0 {
                    let at = eye + way * t;
                    if let Some(h) = tree.nearest(at) {
                        let d = h.t;
                        if d < best.0 {
                            best = (d, at, h.tri);
                        }
                        t += (d * 0.5).clamp(0.0004, 0.05);
                    } else {
                        t += 0.05;
                    }
                }
                let at = best.1;
                let cell = [at.x.abs(), at.y, at.z].map(|a| (a * 10.0).round() as i32);
                let e = told.entry((mats[best.2 as usize].name(), cell)).or_insert_with(|| {
                    // What the first of them goes through.
                    let mut way_out = String::new();
                    let mut t = 0.0;
                    while let Some(h) = tree.ray(eye + way * t, way, 50.0) {
                        t += h.t + 1e-5;
                        let [a, b, c] = tris[h.tri as usize];
                        let back = (b - a).cross(c - a).dot(way) > 0.0;
                        let m = mats[h.tri as usize].name();
                        way_out += &format!(" {m}{} {t:.3}", if back { "'s back" } else { "" });
                    }
                    println!("{id} {n} {left} {up}:{way_out}");
                    if std::env::var_os("NEAR").is_some() {
                        let first = tree.ray(eye, way, 50.0).unwrap().t;
                        let hit = eye + way * first;
                        println!("   at {:.4} {:.4} {:.4} going {way:.3?}", hit.x, hit.y, hit.z);
                        for (k, t) in tris.iter().enumerate() {
                            let mid = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
                            let o = (mid - hit).len();
                            if o < 0.011 {
                                let up = (t[1] - t[0]).cross(t[2] - t[0]).unit();
                                let from = (hit - t[0]).dot(up) * 1000.0;
                                let size = (t[1] - t[0]).len().max((t[2] - t[1]).len()) * 1000.0;
                                println!(
                                    "      {:8} {:5.1} mm away, {size:5.1} mm big, plane {from:6.2} mm, faces {:.2} {:.2} {:.2}",
                                    mats[k].name(), o * 1000.0, up.x, up.y, up.z
                                );
                            }
                        }
                    }
                    (0, at)
                });
                e.0 += 1;
            }
            let mut told: Vec<_> = told.into_iter().collect();
            told.sort_by_key(|t| std::cmp::Reverse(t.1.0));
            for ((name, _), (many, at)) in told.iter().take(26) {
                println!("{id}: {many:4} {name:10} at {:.3} {:.3} {:.3}", at.x, at.y, at.z);
            }
        }
    }

    /// Which of the rays from every seat, to both sides and ahead, get out of
    /// the vehicle with no window before them: the seat, and how far to the
    /// left and up, in degrees.
    fn daylight(id: &str, step: f64) -> Vec<(String, f64, f64)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vehicles");
        let spec = crate::load(&dir.join(format!("{id}{}", crate::FILE))).unwrap();
        let spec = crate::air::expanded(&crate::warp::stretched(&spec)).unwrap();
        let (shop, pieces) = crate::pieces(&spec, false).unwrap();
        let (mut tris, mut mats) = (Vec::new(), Vec::new());
        for p in &pieces {
            for (q, m) in p.geo.q.iter().zip(&p.geo.m) {
                // A hair towards where it is seen from: of two sheets back to
                // back a ray meets the one that looks at it first.
                let up = p.geo.face_normal(*q).unit() * 5e-5;
                let [a, b, c, d] = q.map(|i| p.geo.p[i as usize] + p.at + up);
                tris.extend([[a, b, c], [a, c, d]]);
                mats.extend([*m, *m]);
            }
        }
        let tree = crate::tree::Tree::new(tris.clone());
        let clear = |m: Mat| matches!(m, Mat::Glass | Mat::Privacy | Mat::Lens | Mat::LensRed);
        let gets_out = |mut from: V, way: V| loop {
            let Some(h) = tree.ray(from, way, 50.0) else { return true };
            let [a, b, c] = tris[h.tri as usize];
            // The back of a surface is not drawn.
            if (b - a).cross(c - a).dot(way) < 0.0 || clear(mats[h.tri as usize]) {
                return false;
            }
            from += way * (h.t + 1e-5);
        };
        let c = spec.cabin.as_ref().unwrap();
        let mut out = Vec::new();
        for w in views(c, &crate::roof_over(&shop, c)) {
            for (side, n) in [(1.0, w.n.clone()), (-1.0, format!("{}, other side", w.n))] {
                let eye = v(w.at[0] * side, w.at[1], w.at[2]);
                let many = |wide: f64| (wide / step) as usize;
                for (i, j) in (0..=many(170.0)).flat_map(|i| (0..=many(44.0)).map(move |j| (i, j)))
                {
                    let (left, up) = (i as f64 * step - 85.0, j as f64 * step - 32.0);
                    let ((s, c), (h, r)) = (left.to_radians().sin_cos(), up.to_radians().sin_cos());
                    if gets_out(eye, v(s * r, h, c * r)) {
                        out.push((n.clone(), left, up));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn no_daylight_comes_in_past_the_dashboard() {
        std::thread::scope(|s| {
            for id in ["sedan-sport", "car-1950s", "offroad-tiny"] {
                s.spawn(move || {
                    let out = daylight(id, 1.5);
                    assert!(out.len() < 12, "{id}: {} rays: {out:?}", out.len());
                });
            }
        });
    }

    /// `IDS="sedan-sport muscle" cargo test daylight_list -- --ignored --nocapture`
    #[test]
    #[ignore = "a list for the maker of the vehicles"]
    fn daylight_list() {
        let ids = std::env::var("IDS").unwrap_or_default();
        std::thread::scope(|s| {
            for id in ids.split_whitespace() {
                s.spawn(move || {
                    let out = daylight(id, 0.5);
                    let some: Vec<_> = out.iter().step_by(out.len() / 12 + 1).collect();
                    println!("{id}: {} rays {some:?}", out.len());
                });
            }
        });
    }
}
