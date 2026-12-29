//! What drives: cylinders with fins, covers with screws, pipes, silencers,
//! coolers.

use std::f64::consts::TAU;

use super::frame::path;
use super::*;
use crate::font;
use crate::parts::trim::mat;

/// Flat rings one over the other: each an outline and its height.
fn stack(rings: &[(f64, f64, f64, f64)], per: usize, caps: [bool; 2], m: Mat) -> Geo {
    // (height, width, depth, corner); drawn along +X, width along Z.
    let r: Vec<Vec<V>> = rings
        .iter()
        .map(|(x, w, d, c)| plate(*w, *d, *c, per).iter().map(|q| v(*x, q[1], q[0])).collect())
        .collect();
    loft(&r, caps, m)
}

pub(super) fn cylinder(c: &Cylinder) -> Result<Geo, String> {
    let (m, edge, m2) = (mat(&c.m)?, mat(&c.edge)?, mat(&c.m2)?);
    let mut g = Geo::default();
    let [hb, hh, hc] = c.h;
    // The bodies between the fins.
    let core = 0.72;
    let body = |x0: f64, x1: f64, w: f64, d: f64| {
        stack(&[(x0, w, d, c.corner), (x1, w, d, c.corner)], 5, [true, true], m)
    };
    g.add(outward(body(0.0, hb, c.w * core, c.d * core)));
    g.add(outward(body(hb, hb + hh, c.w * core * 1.06, c.d * core * 1.06)));
    // Fins: a thin plate each, its edge turned bright.
    let fin = |x: f64, w: f64, d: f64, t: f64| -> Geo {
        let r = c.corner * 1.05;
        let inner = 0.66;
        let rows = [
            (x, w * inner, d * inner, c.corner * 0.8),
            (x + t * 0.12, w - 0.0012, d - 0.0012, r),
            (x + t * 0.30, w, d, r),
            (x + t * 0.70, w, d, r),
            (x + t * 0.88, w - 0.0012, d - 0.0012, r),
            (x + t, w * inner, d * inner, c.corner * 0.8),
        ];
        let mut f = stack(&rows, 5, [false, false], m);
        let n = f.q.len() / 5;
        for (k, m) in f.m.iter_mut().enumerate() {
            if (1..4).contains(&(k / n)) {
                *m = edge;
            }
        }
        let q = f.q[n * 2];
        let mid = q.iter().fold(V::default(), |a, i| a + f.p[*i as usize]) * 0.25;
        if f.face_normal(q).dot(v(0.0, mid.y, mid.z)) < 0.0 { f.flipped() } else { f }
    };
    let first = g.islands();
    let nb = c.fins[0].max(1);
    for k in 0..nb {
        let t = (k as f64 + 0.55) / nb as f64;
        // A little smaller at the foot.
        let s = mix(0.94, 1.0, smooth(0.0, 0.5, t));
        alike(&mut g, fin(t * hb - c.thick / 2.0, c.w * s, c.d * s, c.thick), first);
    }
    let nh = c.fins[1];
    for k in 0..nh {
        let t = (k as f64 + 0.5) / nh as f64;
        let s = mix(1.05, 0.98, t);
        let x = hb + 0.004 + t * (hh - 0.006) - c.thick / 2.0;
        alike(&mut g, fin(x, c.w * s, c.d * s, c.thick * 1.1), first);
    }
    // The flange at its foot with its nuts, the joint under the head.
    let foot = stack(
        &[(-0.004, c.w * 0.98, c.d * 0.98, c.corner), (0.007, c.w * 0.98, c.d * 0.98, c.corner)],
        5,
        [true, true],
        m,
    );
    g.add(outward(foot));
    // A place `e` within the edge at a corner of a plate w by d.
    let corner = |x: f64, a: f64, b: f64, w: f64, d: f64, e: f64| {
        let off = c.corner - (c.corner - e).max(0.0) * std::f64::consts::FRAC_1_SQRT_2;
        v(x, b * (d / 2.0 - off), a * (w / 2.0 - off))
    };
    let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
    for (a, b) in corners {
        let at = corner(0.007, a, b, c.w * 0.98, c.d * 0.98, 0.0085);
        g.add(set(nut(0.0062, Mat::Steel), at, X, Y));
    }
    // The cover.
    let top = hb + hh;
    let (w, d, r) = (c.w * 0.92, c.d * 0.90, c.corner);
    match c.cover.as_str() {
        "rocker" => {
            let rows = [
                (top - 0.002, w, d, r),
                (top + 0.009, w, d, r),
                (top + 0.010, w * 0.93, d * 0.92, r * 0.9),
                (top + hc * 0.55, w * 0.90, d * 0.88, r * 0.9),
                (top + hc * 0.82, w * 0.80, d * 0.76, r * 0.95),
                (top + hc * 0.96, w * 0.60, d * 0.54, r * 0.9),
                (top + hc, w * 0.34, d * 0.30, r * 0.5),
            ];
            g.add(outward(stack(&rows, 6, [true, true], m2)));
            for k in -1..=1 {
                let z = f64::from(k) * w * 0.17;
                let rib: Vec<V> = (0..=10)
                    .map(|i| {
                        let t = f64::from(i) / 5.0 - 1.0;
                        let x = top + hc * (1.0 - 0.42 * t.abs().powf(2.6)) - 0.001;
                        v(x, t * d * 0.40, z)
                    })
                    .collect();
                g.add(swept(&rib, X, |_| plate(0.0055, 0.0070, 0.0020, 2), m2));
            }
        }
        "cam" => {
            // A box with a round end for each camshaft.
            let rows = [
                (top - 0.002, w, d, r),
                (top + 0.008, w, d, r),
                (top + 0.009, w * 0.95, d * 0.94, r * 0.9),
                (top + hc * 0.72, w * 0.93, d * 0.91, r * 0.9),
                (top + hc * 0.92, w * 0.86, d * 0.82, r * 0.8),
                (top + hc, w * 0.72, d * 0.68, r * 0.6),
            ];
            g.add(outward(stack(&rows, 6, [true, true], m2)));
            for (y, z) in [(0.27, 1.0), (-0.27, 1.0), (0.27, -1.0), (-0.27, -1.0)] {
                let q = hc * 0.40;
                let p =
                    [(0.0, q), (0.006, q), (0.008, q * 0.92), (0.008, q * 0.5), (0.0065, 0.0002)];
                let at = v(top + hc * 0.48, y * d, z * (w * 0.465 - 0.002));
                g.add(set(lathe(&p, 26, m2), at, Z * z, X));
            }
        }
        "flat" => {
            let rows = [
                (top - 0.002, w, d, r),
                (top + hc * 0.70, w, d, r),
                (top + hc * 0.94, w * 0.95, d * 0.94, r * 0.9),
                (top + hc, w * 0.88, d * 0.86, r * 0.8),
            ];
            g.add(outward(stack(&rows, 6, [true, true], m2)));
        }
        other => return Err(format!("no cover {other}; there are: rocker, cam, flat")),
    }
    // Its screws, on the rim that stands out below it.
    let x = top + 0.0085;
    let mut screws = corners.map(|(a, b)| corner(x, a, b, w, d, 0.0060)).to_vec();
    screws.extend([1.0, -1.0].map(|b| v(x, b * (d / 2.0 - 0.0055), 0.0)));
    for p in screws {
        g.add(set(allen(0.0046, Mat::Steel), p, X, Y));
    }
    if c.plug != 0.0 {
        let s = c.plug.signum();
        let at = v(hb + hh * 0.52, 0.0, s * c.w * 0.40);
        let way = v(0.55, 0.0, s).unit();
        let hex = [(0.0, 0.0125), (0.010, 0.0125), (0.011, 0.0100)];
        g.add(set(lathe(&hex, 6, Mat::Steel), at + way * 0.012, way, X));
        let boot = [
            (0.020, 0.0100),
            (0.024, 0.0118),
            (0.050, 0.0105),
            (0.058, 0.0120),
            (0.074, 0.0115),
            (0.078, 0.0080),
            (0.078, 0.0002),
        ];
        g.add(set(lathe(&boot, 20, Mat::Rubber), at, way, X));
    }
    // Drawn along +X with its width along Z; put up along `dir`, its width
    // across the vehicle.
    let dir = V::of(c.dir).unit();
    let across = (X - dir * X.dot(dir)).unit();
    let third = across.cross(dir);
    let at = V::of(c.at);
    Ok(g.moved(|p| at + dir * p.x + third * p.y + across * p.z).shaded(36.0))
}

pub(super) fn cover(c: &Cover) -> Result<Geo, String> {
    let m = mat(&c.m)?;
    let m2 = if c.m2.is_empty() { m } else { mat(&c.m2)? };
    let (r, h) = (c.r, c.h);
    let mut g = Geo::default();
    // Drawn out: one half goes one way, the other half the other way.
    let slide = |p: V| if p.y >= 0.0 { p + Y * (c.long / 2.0) } else { p - Y * (c.long / 2.0) };
    let mut put = |p: &[(f64, f64)], n: usize, m: Mat| {
        // An even count that has a point just above and below the middle.
        let half = lathe(p, n, m);
        g.add(half);
    };
    // Its back is shut too: it may stand out over what it sits on.
    let edge = [(0.0, 0.0002), (0.0, r), (0.0062, r), (0.0072, r - 0.0010), (0.0072, r * 0.86)];
    put(&edge, 48, m);
    match c.style.as_str() {
        "dome" => put(
            &[
                (0.0072, r * 0.86),
                (0.0100, r * 0.835),
                (0.0072 + (h - 0.0072) * 0.45, r * 0.74),
                (0.0072 + (h - 0.0072) * 0.78, r * 0.54),
                (0.0072 + (h - 0.0072) * 0.95, r * 0.28),
                (h, 0.0002),
            ],
            48,
            m2,
        ),
        "flat" => {
            put(&[(0.0072, r * 0.86), (h - 0.0015, r * 0.83), (h, r * 0.80), (h, 0.0002)], 48, m2)
        }
        "step" => put(
            &[
                (0.0072, r * 0.86),
                (h * 0.62, r * 0.82),
                (h * 0.68, r * 0.79),
                (h * 0.68, r * 0.66),
                (h * 0.96, r * 0.62),
                (h, r * 0.59),
                (h, r * 0.30),
                (h * 0.90, r * 0.27),
                (h * 0.90, 0.0002),
            ],
            48,
            m2,
        ),
        "ribs" => {
            put(
                &[
                    (0.0072, r * 0.86),
                    (h * 0.70, r * 0.81),
                    (h * 0.76, r * 0.76),
                    (h * 0.76, r * 0.24),
                    (h, r * 0.21),
                    (h, 0.0002),
                ],
                48,
                m2,
            );
            for k in 0..12 {
                let a = f64::from(k) / 12.0 * TAU;
                let rib = rbox([h * 0.24, r * 0.50, 0.0042], 0.0014, m2);
                let rib = rib.at(v(h * 0.84, r * 0.49, 0.0)).moved(|p| turn(p, X, a));
                g.add(rib);
            }
        }
        other => return Err(format!("no cover {other}; there are: dome, flat, step, ribs")),
    }
    for k in 0..c.n {
        let a = (k as f64 + 0.5) / c.n as f64 * TAU;
        let boss = [
            (0.0, 0.0002),
            (0.0, c.screw * 1.75),
            (0.0078, c.screw * 1.75),
            (0.0084, c.screw * 1.55),
            (0.0084, 0.0002),
        ];
        let at = v(0.0, (r - c.screw * 0.4) * a.cos(), (r - c.screw * 0.4) * a.sin());
        g.add(lathe(&boss, 16, m).at(at));
        g.add(allen(c.screw, Mat::Steel).at(at + X * 0.0084));
    }
    if !c.text.is_empty() {
        let (ribbons, long) = font::ribbons(&c.text, 0.17, 0.0);
        let high = r * 0.17;
        let mid = r * 0.70;
        for l in ribbons.iter().filter(|l| l.len() > 1) {
            let s = grid(l.len() - 1, 1, Mat::Satin, |i, j| {
                let q = l[i][j];
                let rr = mid + q[1] * high;
                // Round the top, read from outside.
                let a = (q[0] - long / 2.0) * high / (mid + high / 2.0);
                v(h * 0.68 + 0.0006, rr * a.cos(), -rr * a.sin())
            });
            g.add(s.facing(X));
        }
    }
    let g = if c.long > 0.0 { g.moved(slide) } else { g };
    let g = g.moved(|p| turn(p, X, c.turn.to_radians()));
    let g = set(g, V::of(c.at), V::of(c.dir), Y);
    Ok(pair(g.shaded(36.0), c.both))
}

pub(super) fn pipe(p: &Pipe) -> Result<Geo, String> {
    if p.p.len() < 2 || p.r.is_empty() {
        return Err("a pipe needs two points or more and a radius".into());
    }
    let (m, cm) = (mat(&p.m)?, mat(&p.clamp_m)?);
    let line = Line::new(path(&p.p, p.lin, 8));
    let long = line.length();
    // The radii are given at the points.
    let marks: Vec<f64> = p.p.iter().map(|a| line.nearest(V::of(*a)).0).collect();
    let stops: Vec<(f64, f64)> =
        (marks.iter().enumerate()).map(|(i, s)| (*s, p.r[i.min(p.r.len() - 1)])).collect();
    let r = |s: f64| through(&stops, s);
    let mut at: Vec<f64> = line.stops(0.0005, 0.06, 0.010).iter().map(|t| t * long).collect();
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let pts: Vec<V> = at.iter().map(|s| line.along(*s)).collect();
    // Turned as little as it can be along the way.
    let mut up = {
        let t = line.tangent(0.0);
        if t.y.abs() < 0.9 { Y } else { Z }
    };
    let mut ways = Vec::new();
    for s in &at {
        let t = line.tangent(*s);
        let side = up.cross(t).unit();
        up = t.cross(side).unit();
        ways.push((side, up));
    }
    let n = p.n.max(8);
    let rings: Vec<Vec<V>> = (0..at.len())
        .map(|k| {
            let q = r(at[k]);
            (0..n)
                .map(|i| {
                    let a = i as f64 / n as f64 * TAU;
                    pts[k] + ways[k].0 * (q * a.cos()) + ways[k].1 * (q * a.sin())
                })
                .collect()
        })
        .collect();
    let mut g = outward(loft(&rings, [!p.flange, !p.open], m));
    let along = |s: f64, g: Geo| set(g, line.along(s), line.tangent(s), Y);
    if p.open {
        let q = r(long);
        let lip = [(0.0, q), (0.0008, q - 0.0006), (0.0, q - 0.0016), (-q * 2.4, q - 0.0018)];
        g.add(along(long, lathe(&lip, n, m)));
        let deep = [(-q * 2.4, q - 0.0017), (-q * 2.42, 0.0002)];
        g.add(along(long, lathe(&deep, n, Mat::Dark).facing(X)));
    }
    if p.flange {
        let q = r(0.0);
        let f = [
            (0.0, 0.0002),
            (0.0, q * 1.30),
            (0.0080, q * 1.30),
            (0.0095, q * 1.22),
            (0.0095, q * 1.02),
        ];
        g.add(along(0.0, lathe(&f, 32, cm)));
        for s in [1.0, -1.0] {
            let one = rbox([0.0085, 0.020, 0.018], 0.004, cm).at(v(0.0046, 0.0, s * q * 1.42));
            g.add(along(0.0, one));
            g.add(along(0.0, nut(0.0050, Mat::Steel).at(v(0.0088, 0.0, s * q * 1.46))));
        }
    }
    for t in &p.clamps {
        let q = r(t * long);
        let b = [
            (-0.0085, q + 0.0002),
            (-0.0085, q + 0.0014),
            (-0.0070, q + 0.0022),
            (0.0070, q + 0.0022),
            (0.0085, q + 0.0014),
            (0.0085, q + 0.0002),
        ];
        g.add(along(t * long, lathe(&b, n, cm)));
        for s in [1.0, -1.0] {
            let one = rbox([0.015, 0.009, 0.0028], 0.0010, cm).at(v(0.0, -q - 0.0055, s * 0.0035));
            g.add(along(t * long, one));
        }
        let bolt = set(allen(0.0032, Mat::Steel), v(0.0, -q - 0.0060, 0.0049), Z, X);
        g.add(along(t * long, bolt));
    }
    Ok(pair(g.shaded(36.0), p.both))
}

pub(super) fn can(c: &Can) -> Result<Geo, String> {
    let (m, m2) = (mat(&c.m)?, mat(&c.m2)?);
    let (a, b) = (V::of(c.a), V::of(c.b));
    let long = (b - a).len();
    if long < 0.05 {
        return Err("a silencer's two ends lie too close together".into());
    }
    let dir = (b - a).unit();
    let up = V::of(c.up);
    // The far end may be cut on the slant.
    let slant = if c.tip == "slash" { 0.62 } else { 0.0 };
    let ring = |x: f64, w: f64, h: f64, pow: f64, cut: f64| -> Vec<V> {
        oval(w, h, pow, 44).iter().map(|q| v(x + cut * q[1], q[1], q[0])).collect()
    };
    // (share along, size from the pipe's to the full one, shrink)
    let rings = |rows: &[(f64, f64, f64)], cut: f64| -> Vec<Vec<V>> {
        rows.iter()
            .map(|(x, full, k)| {
                let w = mix(c.r[0] * 2.0, c.w, *full) * k;
                let h = mix(c.r[0] * 2.0, c.h, *full) * k;
                ring(x * long, w, h, mix(2.0, c.pow, *full), cut * smooth(0.6, 1.0, *x))
            })
            .collect()
    };
    let skin = |rings: &[Vec<V>], m: Mat| -> Geo {
        let g = loft(rings, [false, false], m);
        // All of its faces are asked: a step or a cap has none that say it.
        let out: f64 = (g.q.iter())
            .map(|q| {
                let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
                g.face_normal(*q).dot(v(0.0, mid.y, mid.z))
            })
            .sum();
        if out < 0.0 { g.flipped() } else { g }
    };
    let body = |rows: &[(f64, f64, f64)], cut: f64, m: Mat| skin(&rings(rows, cut), m);
    let (e0, e1) = (c.ends[0], 1.0 - c.ends[1]);
    let mut g = body(
        &[
            (0.0, 0.0, 1.0),
            (e0 * 0.22, 0.06, 1.0),
            (e0 * 0.55, 0.52, 1.0),
            (e0 * 0.86, 0.92, 1.0),
            (e0, 0.985, 1.0),
        ],
        0.0,
        m2,
    );
    g.add(body(
        &[
            (e0, 0.985, 0.992),
            (e0, 1.0, 1.0),
            (e0 + 0.004, 1.0, 1.004),
            (0.5, 1.0, 1.004),
            (e1, 1.0, 1.004),
        ],
        slant,
        m,
    ));
    // Bands at both ends, with their rivets.
    for x in [e0 + 0.018 / long, e1 - 0.018 / long] {
        let w = 0.011 / long;
        g.add(body(
            &[(x - w, 1.0, 1.006), (x - w, 1.0, 1.018), (x + w, 1.0, 1.018), (x + w, 1.0, 1.006)],
            slant,
            Mat::Satin,
        ));
        for k in 0..12 {
            let i = (k * 44 / 12) % 44;
            let q = oval(c.w * 1.018, c.h * 1.018, c.pow, 44)[i];
            let at = v(x * long + slant * smooth(0.6, 1.0, x) * q[1], q[1], q[0]);
            let n = v(0.0, q[1] / c.h, q[0] / c.w).unit();
            g.add(set(dome(0.0026, Mat::Satin), at, n, X));
        }
    }
    // The cap behind, drawn in to the opening.
    let q = c.r[1];
    let face = |x: f64, k: f64| (x, 1.0, k);
    let wide = (q * 2.0 / c.w.min(c.h)).min(0.92);
    match c.tip.as_str() {
        "twin" => {
            g.add(body(
                &[
                    face(e1, 1.0),
                    face(e1, 1.012),
                    face(mix(e1, 1.0, 0.55), 0.985),
                    face(mix(e1, 1.0, 0.85), 0.93),
                    face(1.0, 0.84),
                    face(1.0, 0.10),
                ],
                slant,
                m2,
            ));
            for s in [1.0, -1.0] {
                g.add(mouth(q * 0.62, m).at(v(long, 0.0, s * q * 0.80)));
            }
        }
        _ => {
            let mut end = rings(
                &[
                    face(e1, 1.0),
                    face(e1, 1.012),
                    face(mix(e1, 1.0, 0.45), 0.985),
                    face(mix(e1, 1.0, 0.80), 0.90),
                    face(1.0, mix(wide, 0.86, 0.4)),
                ],
                slant,
            );
            // Whatever shape it has, it meets the round pipe.
            end.push(ring(long - 0.002, q * 1.94, q * 1.94, 2.0, slant));
            g.add(skin(&end, m2));
            let open = mouth(q, m).moved(|p| v(p.x + slant * p.y, p.y, p.z));
            g.add(open.at(X * long));
        }
    }
    if c.band {
        // The strap it hangs on.
        let x = mix(e0, e1, 0.42);
        let w = 0.012 / long;
        g.add(body(
            &[(x - w, 1.0, 1.004), (x - w, 1.0, 1.030), (x + w, 1.0, 1.030), (x + w, 1.0, 1.004)],
            0.0,
            Mat::Gloss,
        ));
    }
    let mut g = set(g, a, dir, up);
    if !c.text.is_empty() {
        let (ribbons, wide) = font::ribbons(&c.text, 0.16, 0.12);
        let high = c.h * 0.20;
        let s = if a.x >= 0.0 { 1.0 } else { -1.0 };
        for l in ribbons.iter().filter(|l| l.len() > 1) {
            let one = grid(l.len() - 1, 1, Mat::Plate, |i, j| {
                let q = l[i][j];
                let y = (q[1] - 0.5) * high;
                // On the outer side, level with its middle.
                let k = (1.0 - (2.0 * y.abs() / c.h).powf(c.pow)).max(0.0).powf(1.0 / c.pow);
                v(long * 0.60 + (q[0] - wide / 2.0) * high, y, c.w / 2.0 * k * 1.010 + 0.0004)
            });
            let x = dir;
            let z = x.cross(up).unit();
            let y = z.cross(x);
            let way = if z.x * s > 0.0 { 1.0 } else { -1.0 };
            // Along its length as it is read from outside.
            let read = if (x.z * s) < 0.0 { 1.0 } else { -1.0 };
            let one = one.moved(|p| {
                let along = long * 0.60 + (p.x - long * 0.60) * read;
                a + x * along + y * p.y + z * (p.z * way)
            });
            g.add(one.facing(X * s));
        }
    }
    Ok(pair(g.shaded(34.0), c.both))
}

/// An open pipe's end along +X with a sieve deep inside.
fn mouth(q: f64, m: Mat) -> Geo {
    let p = [
        (-0.030, q * 0.99),
        (0.004, q * 0.99),
        (0.0058, q * 0.96),
        (0.0050, q * 0.90),
        (-0.060, q * 0.88),
        (-0.100, q * 0.62),
    ];
    let mut g = lathe(&p, 36, m);
    g.add(lathe(&[(-0.100, q * 0.62), (-0.102, 0.0002)], 24, Mat::Dark).facing(X));
    g
}

pub(super) fn radiator(r: &Radiator) -> Result<Geo, String> {
    let (m, core) = (mat(&r.m)?, mat(&r.core)?);
    let mut g = Geo::default();
    let (w, h, d) = (r.w, r.h, r.d);
    // Drawn with its face along +X, its width along Z.
    let bend = |p: V| v(p.x + r.bend * ((2.0 * p.z / w).powi(2) - 1.0).min(0.0), p.y, p.z);
    let tank = 0.026;
    let inner = w - tank * 2.0;
    // What lies between the tanks reaches a little into them.
    let within = inner / 2.0 + 0.009;
    // Tubes across, and the thin folded sheet between them.
    let rows = (h / 0.0105).round().max(4.0) as usize;
    let nz = 14;
    for k in 0..=rows {
        let y = mix(-h / 2.0 + 0.004, h / 2.0 - 0.004, k as f64 / rows as f64);
        let one = grid(nz, 4, m, |i, j| {
            let z = mix(-within, within, i as f64 / nz as f64);
            let q = d * 0.46;
            let (x, dy) = [(-q, 0.0011), (q, 0.0011), (q, -0.0011), (-q, -0.0011), (-q, 0.0011)][j];
            v(x, y + dy, z)
        });
        let up = one.face_normal(one.q[0]).y > 0.0;
        g.add(if up { one } else { one.flipped() });
    }
    let folds = (inner / 0.0055).round() as usize;
    let fins = grid(folds, rows, core, |i, j| {
        let z = mix(-within, within, i as f64 / folds as f64);
        let y = mix(-h / 2.0 + 0.004, h / 2.0 - 0.004, j as f64 / rows as f64);
        v(if i % 2 == 0 { d * 0.40 } else { d * 0.10 }, y, z)
    });
    g.add(fins.clone().facing(X));
    g.add(fins.moved(|p| v(-p.x, p.y, p.z)).facing(-X));
    // The two tanks at its sides, rails above and below.
    for s in [1.0, -1.0] {
        let t = rbox([d * 1.25, h + 0.022, tank], 0.009, m);
        let t = t.at(v(0.0, 0.0, s * (w - tank) / 2.0));
        g.add(t);
    }
    for s in [1.0, -1.0] {
        let bar = grid(nz, 4, m, |i, j| {
            let z = mix(-within, within, i as f64 / nz as f64);
            let q = [(-0.5, -1.0), (0.54, -1.0), (0.54, 1.0), (-0.5, 1.0), (-0.5, -1.0)][j];
            v(d * q.0, s * (h / 2.0 + 0.001) + q.1 * 0.0032, z)
        });
        g.add(outward(bar));
    }
    if r.cap {
        let p = [
            (0.0, 0.015),
            (0.010, 0.015),
            (0.011, 0.020),
            (0.018, 0.020),
            (0.020, 0.017),
            (0.0205, 0.0002),
        ];
        let at = v(0.0, h / 2.0 + 0.010, (w - tank) / 2.0);
        g.add(set(lathe(&p, 24, Mat::Satin), at, Y, X));
    }
    let hose = [(0.0, 0.012), (0.030, 0.012), (0.031, 0.0145), (0.040, 0.0145), (0.041, 0.0125)];
    let at = v(-d * 0.55, -h * 0.40, (w - tank) / 2.0);
    g.add(set(lathe(&hose, 20, m), at, -X, Y));
    let g = if r.bend != 0.0 { g.moved(bend) } else { g };
    Ok(set(g, V::of(r.at), V::of(r.dir), Y).shaded(36.0))
}

pub(super) fn bolts(b: &Bolts) -> Result<Geo, String> {
    let m = mat(&b.m)?;
    let mut g = Geo::default();
    for p in &b.p {
        let one = match b.style.as_str() {
            "allen" => allen(b.r, m),
            "hex" => nut(b.r, m),
            "dome" => dome(b.r, m),
            other => return Err(format!("no screw {other}; there are: allen, hex, dome")),
        };
        alike(&mut g, set(one, V::of(*p), V::of(b.dir), Y), 0);
    }
    Ok(pair(g.shaded(34.0), b.both))
}
