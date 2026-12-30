//! Door linings: pads with seams, trims, an armrest to grip, switches, a
//! loudspeaker and a pocket. Also what lines the roof and the pillars.

use std::collections::HashMap;

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::classic;
use crate::parts::soft::*;
use crate::parts::trim::boxed;
use crate::parts::tub;
use crate::spec::Cabin;

const FLAT: [f64; 3] = [0.0; 3];
const SAME: [f64; 2] = [1.0, 1.0];

/// The lining's side view from the window down: height from the belt, how
/// far in it stands, how much further the armrest does, and how much it
/// rises towards the front.
const UP: [[f64; 4]; 26] = [
    [0.006, 0.006, 0.000, 0.0],
    [0.014, 0.018, 0.000, 0.0],
    [0.014, 0.040, 0.000, 0.0],
    [0.004, 0.054, 0.000, 0.0],
    [-0.030, 0.061, 0.000, 0.0],
    [-0.066, 0.065, 0.000, 0.0],
    [-0.0720, 0.061, 0.000, 0.0],
    [-0.0745, 0.066, 0.000, 0.0],
    [-0.0800, 0.066, 0.000, 0.0],
    [-0.0825, 0.062, 0.000, 0.0],
    [-0.0860, 0.066, 0.000, 0.0],
    [-0.1060, 0.069, 0.000, 0.0],
    [-0.1260, 0.069, 0.000, 0.0],
    [-0.1300, 0.065, 0.000, 0.0],
    [-0.1330, 0.067, 0.000, 0.0],
    [-0.1380, 0.068, 0.000, 0.0],
    [-0.1700, 0.070, 0.002, 0.3],
    [-0.2050, 0.072, 0.008, 0.6],
    [-0.2260, 0.074, 0.022, 1.0],
    [-0.2340, 0.075, 0.048, 1.0],
    [-0.2370, 0.076, 0.066, 1.0],
    [-0.2460, 0.077, 0.074, 1.0],
    [-0.2620, 0.079, 0.074, 1.0],
    [-0.2820, 0.081, 0.058, 1.0],
    [-0.3000, 0.084, 0.028, 1.0],
    [-0.3300, 0.088, 0.006, 0.5],
];
/// Below that: share of the way to the floor, how far in.
const DOWN: [[f64; 2]; 5] =
    [[0.18, 0.096], [0.40, 0.108], [0.75, 0.124], [1.0, 0.142], [1.08, 0.166]];

pub(crate) fn door(c: &Cabin, s: f64, z: [f64; 2], first: bool, m: Mat, m2: Mat) -> Geo {
    let [half, belt] = c.belt;
    let long = z[0] - z[1];
    let race = c.style == "race";
    // A place on it: along from the front, and down its side view.
    let on = |t: f64, k: f64| -> V {
        let low = tub::foot(c, z[0] - long * t) + 0.050 - belt;
        let i = (k.max(0.0).floor() as usize).min(UP.len() + DOWN.len() - 2);
        let row = |i: usize| -> [f64; 4] {
            if let Some(r) = UP.get(i) {
                return *r;
            }
            let d = DOWN[i - UP.len()];
            [mix(UP[UP.len() - 1][0], low, d[0]), d[1], 0.0, 0.0]
        };
        let (a, b, f) = (row(i), row(i + 1), k - i as f64);
        let q = [0, 1, 2, 3].map(|j| mix(a[j], b[j], f));
        let rest = smooth(0.12, 0.27, t) * (1.0 - 0.8 * smooth(0.80, 0.94, t));
        let rise = 0.045 * (1.0 - smooth(0.08, 0.46, t));
        let off = if race { 0.060 + 0.4 * (q[1] - 0.06).max(0.0) } else { q[1] + q[2] * rest };
        // Both ends run into the wall.
        let end = smooth(-0.004, 0.012, t) * (1.0 - smooth(0.988, 1.004, t));
        v(s * (half - off * mix(0.1, 1.0, end)), belt + q[0] + q[3] * rise, z[0] - long * t)
    };
    let mut stops: Vec<f64> = vec![-0.004, 0.003, 0.012];
    let n = ((long / 0.040).round() as usize).clamp(8, 30);
    stops.extend((1..n).map(|i| mix(0.012, 0.988, i as f64 / n as f64)));
    stops.extend([0.988, 0.997, 1.004]);
    let (nu, nv) = (stops.len() - 1, UP.len() + DOWN.len() - 1);
    let mut card = grid(nu, nv, Mat::Trim, |i, j| on(stops[i], j as f64));
    let trims = crate::parts::dash::decor(c);
    let plain = race || c.style == "work";
    let old = c.style == "classic";
    for (q, x) in card.m.iter_mut().enumerate() {
        *x = if race {
            if q / nu < 4 { Mat::Dark } else { Mat::Carbon }
        } else {
            match q / nu {
                0..=4 => {
                    if plain {
                        Mat::Trim
                    } else {
                        m
                    }
                }
                5 | 8 | 12 | 13 => Mat::Dark,
                6 | 7 => {
                    if old {
                        Mat::Chrome
                    } else if plain {
                        Mat::Dark
                    } else {
                        Mat::Satin
                    }
                }
                9..=11 => trims,
                14 => {
                    if plain || old {
                        Mat::Dark
                    } else {
                        Mat::Glow
                    }
                }
                15 | 16 => m2,
                17..=23 => m,
                _ => Mat::Trim,
            }
        };
    }
    let mut g = card.looking(v(-s, 0.35, 0.0)).shaded(38.0);
    let inward = v(-s, 0.0, 0.0);
    if race {
        // A strap to pull it shut, and the bolts that hold it.
        let p = [on(0.30, 10.0), on(0.40, 10.0) + inward * 0.030, on(0.50, 10.0)];
        let line = spline(&p, &[], false, 6);
        let ups = vec![inward; line.len()];
        g.add(sweep(&line, Some(&ups), &bar_section(0.026, 0.003, 0.001), Mat::Ruby).shaded(50.0));
        for (t, k) in
            [(0.05, 6.0), (0.5, 5.0), (0.95, 6.0), (0.05, 27.0), (0.5, 28.0), (0.95, 27.0)]
        {
            let f = Face { at: on(t, k), right: Z * s, up: Y };
            let bolt = [(0.0, 0.009), (0.0025, 0.0085), (0.0035, 0.0065), (0.0035, 0.0005)];
            g.add(lathe(&bolt, 10, Mat::Satin).moved(|p| f.lathe(V::default(), p)).shaded(40.0));
        }
        return g;
    }
    // Seams.
    let run = |k: f64, a: f64, b: f64, n: usize| -> (Vec<V>, Vec<V>) {
        (0..=n)
            .map(|i| {
                let t = mix(a, b, i as f64 / n as f64);
                let (du, dw) =
                    (on(t + 0.004, k) - on(t - 0.004, k), on(t, k + 0.12) - on(t, k - 0.12));
                let up = du.cross(dw).unit();
                (on(t, k), if up.dot(v(-s, 0.35, 0.0)) < 0.0 { up * -1.0 } else { up })
            })
            .unzip()
    };
    if c.style != "work" {
        for (k, a, b) in [(4.62, 0.02, 0.98), (15.4, 0.02, 0.98), (21.6, 0.20, 0.90)] {
            let (p, up) = run(k, a, b, 34);
            g.add(seam(&p, &up, 0.0038));
        }
    }
    // The lever that opens it, in its bowl.
    let q = on(0.155, 11.0);
    g.add(boxed(q + inward * -0.003, [0.012, 0.031, 0.118], 0.005, FLAT, SAME, Mat::Gloss));
    let lever = [
        q + v(0.0, 0.001, 0.046) + inward * 0.004,
        q + v(0.0, 0.001, 0.010) + inward * 0.013,
        q + v(0.0, 0.0, -0.042) + inward * 0.018,
    ];
    g.add(
        sweep(
            &spline(&lever, &[], false, 5),
            Some(&[inward; 11]),
            &bar_section(0.017, 0.006, 0.0025),
            Mat::Satin,
        )
        .shaded(50.0),
    );
    // A grip that grows out of the armrest.
    let p = [
        on(0.150, 15.3) + inward * 0.001,
        on(0.166, 16.8) + inward * 0.021,
        on(0.205, 18.3) + inward * 0.027,
        on(0.262, 19.6) + inward * 0.012,
        on(0.300, 20.2) - inward * 0.004,
    ];
    let line = spline(&p, &[], false, 6);
    let ups: Vec<V> = line.iter().map(|_| v(-s, 0.45, 0.0).unit()).collect();
    let k = if c.style == "work" { Mat::Trim } else { Mat::Gloss };
    g.add(sweep(&line, Some(&ups), &bar_section(0.0185, 0.0115, 0.0050), k).shaded(50.0));
    if c.style != "work" {
        // A thin line of metal lies along it.
        let on_top: Vec<V> = line.iter().zip(&ups).map(|(p, u)| *p + *u * 0.0112).collect();
        let n = on_top.len();
        g.add(
            sweep(
                &on_top[2..n - 2],
                Some(&ups[2..n - 2]),
                &bar_section(0.0050, 0.0012, 0.0005),
                Mat::Satin,
            )
            .shaded(50.0),
        );
    }
    // Switches on the armrest, or a crank on the lining.
    let plate = on(0.42, 19.55);
    let tabs = match first {
        _ if old => 0,
        true => 4,
        false => 1,
    };
    if old {
        let (at, k) = (0.40, UP.len() as f64 + 0.20);
        let up = (on(at, k - 0.3) - on(at, k + 0.3)).unit();
        g.add(classic::crank(&Face { at: on(at, k), right: Z * s, up }));
    } else {
        g.add(boxed(
            plate + v(0.0, 0.0012, 0.0),
            [0.050, 0.006, if first { 0.112 } else { 0.056 }],
            0.0026,
            FLAT,
            SAME,
            Mat::Gloss,
        ));
    }
    for i in 0..tabs {
        let (a, b) = (f64::from(i % 2) - 0.5, f64::from(i / 2));
        let at = plate
            + v(
                a * 0.023 * f64::from((tabs > 1) as u8),
                0.0056,
                if first { 0.026 - b * 0.040 } else { 0.0 },
            );
        g.add(boxed(at, [0.017, 0.007, 0.029], 0.003, [-7.0, 0.0, 0.0], [0.92, 0.9], Mat::Plastic));
        g.add(boxed(
            at + v(0.0, 0.0036, 0.004),
            [0.007, 0.0008, 0.0014],
            0.0003,
            [-7.0, 0.0, 0.0],
            SAME,
            Mat::Letter,
        ));
    }
    // A loudspeaker behind a sheet of holes, and one for the high notes.
    let r = if first { 0.078 } else { 0.058 };
    let k = UP.len() as f64 + 0.62;
    let at = on(0.045 + r * 1.25 / long, k);
    let under = [-r, 0.0, r].map(|d| tub::foot(c, at.z + d)).into_iter().fold(c.floor, f64::max);
    if !old && at.y - r > under + 0.045 {
        let lean = (on(0.3, k + 0.8) - on(0.3, k - 0.6)).unit() * -1.0;
        g.add(speaker(&Face { at: at + inward * 0.0045, right: Z * s, up: lean }, r));
    }
    // The pocket along its foot.
    let (mut a, mut b) = (0.10 + r * 2.4 / long, 0.955);
    let box_at = |t: f64| tub::foot(c, z[0] - long * t) > c.floor;
    while a < b && box_at(a) {
        a += 0.01;
    }
    while b > a && box_at(b) {
        b -= 0.01;
    }
    if (b - a) * long > 0.15 {
        let rows: [(f64, f64); 7] = [
            (0.012, 0.0),
            (0.020, 0.036),
            (0.060, 0.044),
            (0.112, 0.047),
            (0.120, 0.044),
            (0.119, 0.037),
            (0.070, 0.030),
        ];
        let n = 16;
        let mut pocket = grid(n, rows.len() - 1, Mat::Trim, |i, j| {
            let t = i as f64 / n as f64;
            let end = smooth(0.0, 0.10, t) * (1.0 - smooth(0.92, 1.0, t));
            let (y, off) = rows[j];
            let y = c.floor + 0.050 + y;
            // On the lower panel at this height.
            let (mut lo, mut hi) = (UP.len() as f64 - 1.0, (UP.len() + DOWN.len() - 1) as f64);
            let along = mix(a, b, t);
            for _ in 0..18 {
                let k = (lo + hi) / 2.0;
                if on(along, k).y > y { lo = k } else { hi = k }
            }
            on(along, lo) + inward * (off * end + 0.0006) + Y * (y - on(along, lo).y)
        });
        for (q, x) in pocket.m.iter_mut().enumerate() {
            if (2..=4).contains(&(q / n)) && c.style != "work" {
                *x = m;
            }
        }
        let mut both = pocket.clone();
        both.add(pocket.flipped().moved(|p| p - inward * 0.0012));
        g.add(both.shaded(40.0));
    }
    g
}

/// What of a mesh lies within limits, cut off in straight lines, in quads. A
/// limit is a way and how far along it the mesh begins.
fn trimmed(mut g: Geo, limits: &[(V, f64)]) -> Geo {
    let all: Vec<([u32; 4], Mat)> = g.q.drain(..).zip(g.m.drain(..)).collect();
    // Both quads at an edge cut it at the same point.
    let mut made: HashMap<(u32, u32, usize), u32> = HashMap::new();
    let mut mix_of = |g: &mut Geo, a: u32, b: u32, t: f64, which: usize| -> u32 {
        let (a, b, t) = if a < b { (a, b, t) } else { (b, a, 1.0 - t) };
        *made.entry((a, b, which)).or_insert_with(|| {
            let (i, k) = (a as usize, b as usize);
            let uv = [0, 1].map(|c| g.uv[i][c] + (g.uv[k][c] - g.uv[i][c]) * t);
            let (p, n) = (g.p[i].lerp(g.p[k], t), g.n[i].lerp(g.n[k], t).unit());
            let id = g.vert(p, uv, g.isl[i]);
            g.n.push(n);
            id
        })
    };
    for (q, m) in all {
        let mut parts = vec![q];
        for (which, (way, far)) in limits.iter().copied().enumerate() {
            let mut left = Vec::new();
            for q in parts {
                let d = q.map(|i| {
                    let d = g.p[i as usize].dot(way) - far;
                    if d.abs() < 0.002 { 0.0 } else { d }
                });
                if d.iter().all(|d| *d >= 0.0) {
                    left.push(q);
                    continue;
                }
                if d.iter().all(|d| *d <= 0.0) {
                    continue;
                }
                // The corners of what is left, and which lie on the cut.
                let mut l: Vec<(u32, bool)> = Vec::new();
                for i in 0..4 {
                    let k = (i + 1) % 4;
                    if d[i] >= 0.0 {
                        l.push((q[i], d[i] == 0.0));
                    }
                    if d[i] * d[k] < 0.0 {
                        let t = d[i] / (d[i] - d[k]);
                        l.push((mix_of(&mut g, q[i], q[k], t, which), true));
                    }
                }
                let n = l.len();
                let cut = (0..n).find(|i| l[*i].1 && l[(i + 1) % n].1);
                let at = |i: usize| l[i % n].0;
                match (n, cut) {
                    (4, _) => left.push([at(0), at(1), at(2), at(3)]),
                    (3 | 5, Some(c)) => {
                        let half = mix_of(&mut g, at(c), at(c + 1), 0.5, 100 + which);
                        left.push([half, at(c + 1), at(c + 2), at(c + 3)]);
                        if n == 5 {
                            left.push([at(c + 3), at(c + 4), at(c), half]);
                        }
                    }
                    _ => {}
                }
            }
            parts = left;
        }
        parts.into_iter().for_each(|q| g.quad(q, m));
    }
    g
}

/// The inner side of the bodywork: roof and pillars, `deep` below the skin,
/// closed at its edges with a black seal. `g` is the skin moved in already;
/// `limits` tell where the lining ends.
pub(crate) fn lining(g: Geo, limits: &[(V, f64)], deep: f64, m: Mat) -> Geo {
    let out = trimmed(g, limits);
    if out.q.is_empty() {
        return Geo::default();
    }
    // Edges that only one quad has.
    let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 5_000.0).round() as i64);
    type Ends = ([i64; 3], [i64; 3]);
    let mut edges: HashMap<Ends, (u32, u32, u32)> = HashMap::new();
    for q in &out.q {
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let (ka, kb) = (key(out.p[a as usize]), key(out.p[b as usize]));
            if ka == kb {
                continue;
            }
            let e = edges.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_insert((a, b, 0));
            e.2 += 1;
        }
    }
    let mut open: Vec<(u32, u32)> =
        edges.values().filter(|e| e.2 == 1).map(|e| (e.0, e.1)).collect();
    open.sort_unstable();
    let mut seal = Geo::default();
    for (a, b) in open {
        let (pa, pb) = (out.p[a as usize], out.p[b as usize]);
        let (na, nb) = (out.n[a as usize], out.n[b as usize]);
        let isl = seal.islands();
        let l = (pb - pa).len();
        // Seen from the opening: out of the skin's own surface.
        let ids = [
            seal.vert(pb, [l, 0.0], isl),
            seal.vert(pa, [0.0, 0.0], isl),
            seal.vert(pa + na * deep, [0.0, deep], isl),
            seal.vert(pb + nb * deep, [l, deep], isl),
        ];
        seal.quad(ids, Mat::Rubber);
        // Its other side is seen too, from within.
        let back = ids.map(|i| seal.p[i as usize]);
        let isl = seal.islands();
        let ids = [3, 2, 1, 0].map(|k| {
            let uv = [if k == 0 || k == 3 { l } else { 0.0 }, if k > 1 { deep } else { 0.0 }];
            seal.vert(back[k], uv, isl)
        });
        seal.quad(ids, Mat::Rubber);
    }
    let mut done = out.flipped().painted(m);
    done.add(seal.shaded(30.0));
    done
}
