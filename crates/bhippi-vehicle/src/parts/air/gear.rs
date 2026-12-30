//! Landing gear: legs with their pistons, torque links, braces and hoses,
//! wheels with brakes, spats.

use std::f64::consts::TAU;

use super::foil::half;
use super::{bolts, brace, rod, round_box, slab, stick};
use crate::air::{Gear, Link, Tyre};
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{mat, outward};

/// A wheel on an axle along X; `side`: where its outer face looks.
pub(crate) fn tyre(w: &Tyre) -> Result<Geo, String> {
    let rim_m = mat(if w.m.is_empty() { "tone1" } else { &w.m })?;
    let [r, wide, rim] = w.size;
    let h = wide / 2.0;
    let mut g = Geo::default();
    // The tyre, with grooves all round and no blocks.
    let t = Mat::Tire;
    let mut p = vec![
        (-h * 0.70, rim * 0.99, t),
        (-h * 0.80, rim * 1.02, t),
        (-h * 0.93, mix(rim, r, 0.22), t),
        (-h, mix(rim, r, 0.48), t),
        (-h * 0.985, mix(rim, r, 0.68), t),
        (-h * 0.90, mix(rim, r, 0.86), t),
        (-h * 0.76, mix(rim, r, 0.955), t),
        (-h * 0.60, r * 0.994, t),
    ];
    let grooves = if wide > 0.30 { 5 } else { 4 };
    let (gw, gd) = ((wide * 0.030).min(0.012), (r * 0.022).min(0.011));
    let crown = |x: f64| r - r * 0.006 * (x / (h * 0.6)).powi(2);
    for k in 0..grooves {
        let x = mix(-h * 0.44, h * 0.44, f64::from(k) / f64::from(grooves - 1));
        p.extend([
            (x - gw * 0.55, crown(x), t),
            (x - gw * 0.42, crown(x) - gd, Mat::Dark),
            (x + gw * 0.42, crown(x) - gd, t),
            (x + gw * 0.55, crown(x), t),
        ]);
    }
    let left: Vec<(f64, f64, Mat)> = p.iter().take(8).rev().map(|q| (-q.0, q.1, t)).collect();
    p.extend(left);
    g.add(super::wheel(&p, if r < 0.25 { 36 } else { 40 }).shaded(38.0));
    // The rim's outer face: flange, bowl, web, hub; the inner one with the
    // brake in it.
    let m = rim_m;
    let face = [
        (h * 0.70, rim * 0.985, m),
        (h * 0.815, rim * 1.045, m),
        (h * 0.850, rim * 1.03, m),
        (h * 0.835, rim * 0.955, m),
        (h * 0.62, rim * 0.90, m),
        (h * 0.50, rim * 0.86, m),
        (h * 0.46, rim * 0.80, m),
        (h * 0.50, rim * 0.44, m),
        (h * 0.62, rim * 0.40, m),
        (h * 0.86, rim * 0.36, Mat::Satin),
        (h * 0.90, rim * 0.33, Mat::Satin),
        (h * 0.94, rim * 0.18, Mat::Satin),
        (h * 0.95, 0.0, Mat::Satin),
    ];
    let mut out = super::wheel(&face, 32).shaded(34.0);
    let holes = 9;
    for k in 0..holes {
        let a = TAU * (f64::from(k) + 0.5) / f64::from(holes);
        let d = v(0.0, a.cos(), a.sin()) * (rim * 0.62);
        let s = rim * 0.105;
        let x = h * 0.482;
        out.add(rod(
            d + X * (x - s * 0.1),
            d + X * (x + 1.0),
            &[
                (0.0, s * 1.22, m),
                (s * 0.20, s * 1.16, m),
                (s * 0.22, s * 1.02, m),
                (s * 0.12, s * 0.98, Mat::Dark),
                (s * 0.12, 0.0, Mat::Dark),
            ],
            10,
        ));
    }
    out.add(bolts(X * (h * 0.468), X, rim * 0.79, 12, rim * 0.030, Mat::Steel));
    out.add(bolts(X * (h * 0.90), X, rim * 0.27, 6, rim * 0.024, Mat::Steel));
    let mut back = super::wheel(
        &[
            (h * 0.70, rim * 0.985, m),
            (h * 0.815, rim * 1.045, m),
            (h * 0.850, rim * 1.03, m),
            (h * 0.835, rim * 0.955, m),
            (h * 0.30, rim * 0.88, Mat::Dark),
            (h * 0.28, rim * 0.80, Mat::Steel),
            (h * 0.66, rim * 0.79, Mat::Steel),
            (h * 0.70, rim * 0.76, Mat::Tone2),
            (h * 0.72, rim * 0.42, Mat::Tone2),
            (h * 0.80, rim * 0.38, Mat::Steel),
            (h * 0.92, rim * 0.34, Mat::Steel),
            (h * 0.92, 0.0, Mat::Steel),
        ],
        28,
    )
    .shaded(34.0);
    for k in 0..6 {
        // Pistons that press the discs together.
        let a = TAU * f64::from(k) / 6.0;
        let d = v(0.0, a.cos(), a.sin()) * (rim * 0.59);
        back.add(stick(d + X * (h * 0.70), d + X * (h * 0.86), rim * 0.085, 8, Mat::Satin));
    }
    if w.side >= 0.0 {
        g.add(out);
        g.add(back.turned([0.0, 180.0, 0.0]));
    } else {
        g.add(out.turned([0.0, 180.0, 0.0]));
        g.add(back);
    }
    Ok(g.at(V::of(w.at)))
}

/// A bar with an aerofoil's section, thin across the wind.
fn faired(a: V, b: V, chord: f64, thick: f64, m: Mat) -> Geo {
    let t = (b - a).unit();
    let back = (-Z - t * (-Z).dot(t)).unit();
    let side = t.cross(back).unit();
    let n = 7;
    let ring = |o: V| -> Vec<V> {
        (0..n * 2)
            .map(|i| {
                let (x, k) = if i <= n {
                    (i as f64 / n as f64, 1.0)
                } else {
                    (2.0 - i as f64 / n as f64, -1.0)
                };
                let s = 1.0 - (x * std::f64::consts::FRAC_PI_2).cos();
                o + back * ((s - 0.4) * chord) + side * (k * half("sym", s) * thick)
            })
            .collect()
    };
    let rings: Vec<Vec<V>> = (0..=4).map(|j| ring(a.lerp(b, f64::from(j) / 4.0))).collect();
    outward(loft(&rings, [true, true], m)).shaded(42.0)
}

/// One of the two arms that keep the piston from turning.
fn link(a: V, b: V, across: V, wide: [f64; 2], thick: f64, m: Mat) -> Geo {
    let l = (b - a).len();
    let way = (b - a).unit();
    let (p, q) = (wide[0] / 2.0, wide[1] / 2.0);
    // Two legs that run together, with room between them.
    let mut g = Geo::default();
    for s in [1.0, -1.0] {
        let leg = [
            [s * p, 0.0],
            [s * p, l * 0.06],
            [s * q, l * 0.98],
            [s * q * 0.1, l * 0.98],
            [s * q * 0.1, l * 0.72],
            [s * (p - thick * 1.1), 0.0],
        ];
        g.add(slab(&leg, a, across, way, thick, m));
    }
    let web =
        [[p * 0.82, l * 0.10], [q * 0.9, l * 0.94], [-q * 0.9, l * 0.94], [-p * 0.82, l * 0.10]];
    g.add(slab(&web, a, across, way, thick * 0.35, m));
    g.add(stick(a - across * (p * 1.12), a + across * (p * 1.12), thick * 0.75, 12, Mat::Steel));
    g.add(stick(b - across * (q * 1.3), b + across * (q * 1.3), thick * 0.70, 12, Mat::Steel));
    g
}

/// The room between a tyre and what stands beside it.
fn room(g: &Gear) -> f64 {
    (g.tyre[0] * 0.10).clamp(0.020, 0.034)
}

/// How far the middles of a pair of wheels are apart: the leg passes between
/// their tyres.
pub(crate) fn apart(g: &Gear) -> f64 {
    if g.wheels < 2 { 0.0 } else { g.apart.max(g.tyre[1] + (g.r * 0.85 + room(g)) * 2.0) }
}

/// The leg's radius where it passes a pair of tyres.
fn slim(g: &Gear) -> f64 {
    if g.wheels < 2 {
        return g.r;
    }
    let wide = if g.axles > 1 { 1.50 } else { 1.14 };
    g.r.min(((apart(g) - g.tyre[1]) / 2.0 - room(g)) / wide)
}

/// Where the leg meets the axle.
pub(crate) fn foot(g: &Gear) -> V {
    let (to, r) = (V::of(g.to), g.r);
    let [big, wide, _] = g.tyre;
    let up = if g.axles > 1 { Y * (slim(g) * 1.5) } else { V::default() };
    if g.kind == "fork" {
        to + Y * (big * 1.10 + r)
    } else if g.wheels <= 1 {
        let half = if g.axles > 1 { 1.30 } else { 1.14 };
        to - X * (wide * 0.5 + room(g) + r * half) + up
    } else {
        to + up
    }
}

/// Where its cylinder begins. Beside a single wheel it comes down on the
/// inside of the tyre, on a crank when it hangs over that.
pub(crate) fn head(g: &Gear) -> V {
    let (at, foot) = (V::of(g.at), foot(g));
    if g.kind == "oleo" && g.wheels <= 1 { v(at.x.min(foot.x), at.y, at.z) } else { at }
}

/// Where the leg with a trailing arm has its joint: ahead of the tyre.
fn knee(g: &Gear) -> V {
    let big = g.tyre[0];
    v(foot(g).x, g.to[1] + big * 0.30, g.to[2] + big * 1.15)
}

/// Half of a brace that folds: an eye at one end, a fork at the other.
pub(crate) fn stay(l: &Link) -> Result<Geo, String> {
    let (a, b, m) = (V::of(l.a), V::of(l.b), mat(&l.m)?);
    let mut out = brace(a, b, l.r, m);
    let way = (b - a).unit();
    let u = if way.y.abs() < 0.9 { Y.cross(way).unit() } else { X.cross(way).unit() };
    let w = way.cross(u);
    for s in [1.0, -1.0] {
        let o = u * (s * l.r * 1.7);
        out.add(stick(b - way * (l.r * 4.0) + o, b + way * (l.r * 0.4) + o, l.r * 0.55, 8, m));
    }
    out.add(stick(b - u * (l.r * 2.6), b + u * (l.r * 2.6), l.r * 0.6, 10, Mat::Steel));
    // A spring that pulls it straight.
    let c = a.lerp(b, 0.30) + w * (l.r * 1.9);
    out.add(stick(c, a.lerp(b, 0.72) + w * (l.r * 1.9), l.r * 0.5, 8, Mat::Steel));
    Ok(out)
}

/// The leg with all that hangs on it; `truck`: only its bogie, or all but
/// that.
pub(crate) fn leg(g: &Gear, truck: Option<bool>) -> Result<Geo, String> {
    let m = mat(&g.m)?;
    let (hinge, at, to) = (V::of(g.at), head(g), V::of(g.to));
    let [big, wide, _] = g.tyre;
    let r = g.r;
    let thin = slim(g);
    let single = g.wheels <= 1;
    let fork = g.kind == "fork";
    let foot = foot(g);
    let mut out = Geo::default();
    let d = (foot - at).unit();
    let long = (foot - at).len();
    let axis = V::of(g.axis).unit();
    let back = (-Z + d * Z.dot(d)).unit();
    let bogie = |out: &mut Geo| {
        let half = apart(g) * (g.wheels.max(1) as f64 - 1.0) / 2.0;
        // Beside single wheels, or between pairs.
        let mid = if single { v(foot.x, to.y, to.z) } else { to };
        let r = thin;
        let axles = g.axles.max(1);
        for k in 0..axles {
            let z = (k as f64 - (axles as f64 - 1.0) / 2.0) * -g.pace;
            let o = to + Z * z;
            let e = X * (half + wide * 0.55);
            let from = if single { V::of([foot.x, o.y, o.z]) } else { o - e };
            out.add(stick(from, o + e, (r * 0.62).max(0.012), 16, Mat::Steel));
        }
        if axles < 2 {
            return;
        }
        // The beam, its middle joint, and the rods along it.
        let l = g.pace * (axles as f64 - 1.0) / 2.0;
        let mut rings = Vec::new();
        for (t, k) in [
            (-1.10, 0.75),
            (-1.0, 1.0),
            (-0.3, 0.92),
            (0.0, 1.15),
            (0.3, 0.92),
            (1.0, 1.0),
            (1.10, 0.75),
        ] {
            let o = mid + Z * (l * t);
            rings.push(
                round_box(r * 1.9 * k, r * 1.9 * k, r * 0.7, 3)
                    .iter()
                    .map(|q| o + X * q[0] + Y * q[1])
                    .collect::<Vec<V>>(),
            );
        }
        out.add(outward(loft(&rings, [true, true], m)).shaded(42.0));
        out.add(stick(mid - X * (r * 1.5), mid + X * (r * 1.5), r * 0.62, 16, Mat::Steel));
        for s in [1.0, -1.0] {
            let o = mid + X * (s * r * 1.05) - Y * (r * 0.95);
            out.add(brace(o + Z * (l * 0.92), o - Z * (l * 0.92), r * 0.20, Mat::Steel));
        }
    };
    if truck == Some(true) {
        bogie(&mut out);
        return Ok(out);
    }
    match g.kind.as_str() {
        "oleo" | "fork" => {
            // Between a pair of tyres it is as thin as it has to be.
            let low = long - (big * 1.04 + r * 0.5);
            let slimmed = |p: &[(f64, f64, Mat)]| -> Vec<(f64, f64, Mat)> {
                let k = thin / r;
                p.iter().map(|q| (q.0, if q.0 > low { q.1 * k } else { q.1 }, q.2)).collect()
            };
            out.add(rod(
                at,
                foot,
                &slimmed(&[
                    (-r * 0.9, 0.0, m),
                    (-r * 0.9, r * 0.85, m),
                    (-r * 0.6, r * 1.12, m),
                    (long * 0.06, r * 1.12, m),
                    (long * 0.08, r, m),
                    (long * 0.30, r, m),
                    (long * 0.305, r * 1.10, m),
                    (long * 0.335, r * 1.10, m),
                    (long * 0.34, r, m),
                    (long * 0.50, r, m),
                    (long * 0.505, r * 1.18, Mat::Steel),
                    (long * 0.56, r * 1.18, Mat::Steel),
                    (long * 0.565, r * 0.80, Mat::Dark),
                    (long * 0.57, r * 0.70, Mat::Chrome),
                    (low.clamp(long * 0.571, long - r), r * 0.70, Mat::Chrome),
                    (long - r * 0.9, r * 0.70, m),
                ]),
                24,
            ));
            out.add(rod(
                foot - d * (thin * 1.25),
                foot + d,
                &[
                    (0.0, 0.0, m),
                    (0.0, thin * 0.86, m),
                    (thin * 0.3, thin * 1.05, m),
                    (thin * 1.9, thin * 1.02, m),
                    (thin * 2.2, thin * 0.8, m),
                    (thin * 2.25, 0.0, m),
                ],
                20,
            ));
            // Torque links behind the piston.
            let a = at + d * (long * 0.535) + back * (r * 1.15);
            let b = foot - d * (thin * 0.7) + back * thin;
            let apex = a.lerp(b, 0.5) + back * ((b - a).len() * 0.40);
            let side = d.cross(back).unit();
            let wide = [thin * 2.0, thin * 0.85];
            out.add(link(a, apex, side, wide, r * 0.30, m));
            out.add(link(b, apex, side, wide, r * 0.30, m));
            // The bearing it folds in, out to its hinge; a crank where it
            // folds to the side.
            let off = hinge - at;
            let cross = off.len() > 1e-6 && axis.x.abs() < 0.7;
            let mid = if cross { hinge } else { at };
            if cross {
                let l = off.len();
                out.add(rod(
                    at,
                    hinge,
                    &[
                        (-r * 1.05, 0.0, m),
                        (-r * 1.05, r * 0.80, m),
                        (-r * 0.8, r * 1.0, m),
                        (l + r * 0.8, r * 1.0, m),
                        (l + r * 1.05, r * 0.80, m),
                        (l + r * 1.05, 0.0, m),
                    ],
                    20,
                ));
            }
            let arm = |k: f64| {
                let more = if cross { 0.0 } else { (off.dot(axis) * k).max(0.0) };
                rod(
                    mid + axis * (r * 0.9 * k),
                    mid + axis * (r * 2.6 * k),
                    &[
                        (0.0, r * 0.80, m),
                        (r * 0.9 + more, r * 0.66, m),
                        (r * 1.0 + more, r * 0.78, Mat::Steel),
                        (r * 1.55 + more, r * 0.78, Mat::Steel),
                        (r * 1.6 + more, r * 0.5, Mat::Steel),
                        (r * 1.7 + more, 0.0, Mat::Steel),
                    ],
                    16,
                )
            };
            out.add(arm(1.0));
            out.add(arm(-1.0));
        }
        "lever" => {
            let ahead = knee(g);
            let d = (ahead - at).unit();
            let l = (ahead - at).len();
            out.add(rod(
                at,
                ahead,
                &[
                    (-r * 0.8, 0.0, m),
                    (-r * 0.8, r, m),
                    (l * 0.10, r * 1.1, m),
                    (l * 0.12, r * 0.92, m),
                    (l * 0.80, r * 0.92, m),
                    (l * 0.84, r * 1.1, m),
                    (l + r * 0.6, r * 1.1, m),
                    (l + r * 0.9, 0.0, m),
                ],
                20,
            ));
            out.add(stick(ahead - X * (r * 1.7), ahead + X * (r * 1.7), r * 0.55, 14, Mat::Steel));
            // The arm back to the axle, and the damper over it.
            let mut arm = Vec::new();
            for (t, w, h) in [
                (-0.06, 1.7, 1.9),
                (0.1, 1.75, 2.1),
                (0.5, 1.45, 1.9),
                (0.92, 1.5, 1.8),
                (1.06, 1.3, 1.5),
            ] {
                let o = ahead.lerp(foot, t);
                arm.push(
                    round_box(w * r, h * r, r * 0.45, 3)
                        .iter()
                        .map(|q| o + X * q[0] + Y * q[1])
                        .collect::<Vec<V>>(),
                );
            }
            out.add(outward(loft(&arm, [true, true], m)).shaded(42.0));
            let (a, b) = (at + d * (l * 0.22) + back * r, ahead.lerp(foot, 0.62) + Y * (r * 0.8));
            let k = (b - a).len();
            out.add(rod(
                a,
                b,
                &[
                    (0.0, 0.0, Mat::Steel),
                    (0.0, r * 0.62, m),
                    (k * 0.58, r * 0.66, m),
                    (k * 0.59, r * 0.42, Mat::Chrome),
                    (k, r * 0.42, Mat::Steel),
                    (k, 0.0, Mat::Steel),
                ],
                18,
            ));
            for q in [a, b] {
                out.add(stick(q - X * (r * 1.0), q + X * (r * 1.0), r * 0.35, 12, Mat::Steel));
            }
        }
        "spring" => {
            // A leaf of steel, broad at the fuselage.
            let mid = at.lerp(foot, 0.52) + Y * ((at - foot).len() * 0.10);
            let line = Line::new(spline(&[at, mid, foot], &[], false, 9));
            let n = 14;
            let rings: Vec<Vec<V>> = (0..=n)
                .map(|j| {
                    let t = f64::from(j) / f64::from(n);
                    let o = line.get(t);
                    let way = line.tangent(t * line.length());
                    let up = way.cross(Z).unit();
                    round_box(mix(r * 3.4, r * 1.9, t), mix(r * 0.62, r * 0.42, t), r * 0.18, 2)
                        .iter()
                        .map(|q| o + Z * q[0] + up * q[1])
                        .collect()
                })
                .collect();
            out.add(outward(loft(&rings, [true, true], m)).shaded(40.0));
            out.add(slab(
                &round_box(r * 3.6, r * 3.2, r * 0.6, 3),
                foot + X * (r * 0.2),
                Z,
                Y,
                r * 0.5,
                Mat::Steel,
            ));
        }
        "strut" => {
            out.add(faired(at, foot, r * 3.4, r * 1.2, m));
        }
        k => {
            return Err(format!(
                "there is no leg {k}; there are: oleo, fork, lever, spring, strut"
            ));
        }
    }
    // The axle, or the beam with several.
    if fork {
        let crown = foot;
        let w = wide * 0.5 + (r * 0.9).max(room(g) + r * 0.4);
        out.add(slab(&round_box(w * 2.0 + r, r * 2.4, r * 0.8, 3), crown, X, -Z, r * 1.1, m));
        for s in [1.0, -1.0] {
            let (a, b) = (crown + X * (s * w), to + X * (s * w));
            let mut rings = Vec::new();
            for (t, k) in [(0.0, 1.0), (0.12, 1.0), (0.6, 0.85), (1.0, 0.95), (1.12, 0.6)] {
                let o = a.lerp(b, t);
                rings.push(
                    round_box(r * 0.8 * k, r * 2.0 * k, r * 0.3, 3)
                        .iter()
                        .map(|q| o + X * q[0] + Z * q[1])
                        .collect::<Vec<V>>(),
                );
            }
            out.add(outward(loft(&rings, [true, true], m)).shaded(40.0));
        }
        let e = X * (w + r * 0.6);
        out.add(stick(to - e, to + e, r * 0.42, 14, Mat::Steel));
    } else if truck.is_none() {
        bogie(&mut out);
    }
    for b in &g.braces {
        let from = at + d * (long * b[0]) - d.cross(axis) * 0.0;
        let end = v(b[1], b[2], b[3]);
        if g.kind == "strut" {
            out.add(faired(from, end, r * 3.0, r * 1.05, m));
            continue;
        }
        out.add(brace(from, end, r * 0.42, m));
        // It folds in its middle.
        let mid = from.lerp(end, 0.5);
        let way = (end - from).unit();
        let u = if way.dot(axis).abs() < 0.9 { axis } else { X };
        let u = (u - way * u.dot(way)).unit();
        out.add(stick(mid - u * (r * 0.8), mid + u * (r * 0.8), r * 0.62, 12, m));
        out.add(stick(mid - u * (r * 0.95), mid + u * (r * 0.95), r * 0.26, 10, Mat::Steel));
    }
    // Hoses down to the brake, held by clips.
    if !matches!(g.kind.as_str(), "strut") {
        // Beside a single wheel both keep to the side away from its tyre.
        let way = d;
        let sides = if single && !fork { [-0.30, -1.0] } else { [1.0, -1.0] };
        let e = (r * 0.13).clamp(0.003, 0.012);
        for (k, s) in sides.into_iter().enumerate() {
            let more = 0.25 * k as f64;
            let (d, p, clips);
            if g.kind == "lever" {
                // Down the leg, then along its arm.
                let joint = knee(g);
                let l = (joint - at).len();
                d = (joint - at).unit();
                let back = (-Z + d * Z.dot(d)).unit();
                let o = |t: f64, b: f64| at + d * (l * t) + back * (r * b) + X * (r * s);
                let arm = |t: f64, h: f64| joint.lerp(foot, t) + Y * (r * h) + X * (r * s);
                p = vec![
                    o(0.06, 1.02),
                    o(0.34, 0.95),
                    o(0.66, 1.0),
                    o(0.88, 1.25 + more),
                    arm(0.22, 1.35 + more),
                    arm(0.55, 1.12),
                    arm(0.94, 0.95),
                ];
                clips = [o(0.20, 0.97), o(0.50, 0.95)];
            } else {
                let side = way.cross(back).unit();
                d = way;
                let low = long - (big * 1.04 + r * 0.5);
                let o = |t: f64, b: f64, w: f64| {
                    let r2 = if long * t > low { thin } else { r };
                    at + d * (long * t) + back * (r * b) + side * (r2 * s * w)
                };
                p = vec![
                    o(0.05, 0.9, 0.75),
                    o(0.30, 0.95, 0.80),
                    o(0.50, 1.05, 0.95),
                    o(0.68, 1.75 + more, 1.0),
                    o(0.86, 1.35, 0.95),
                    o(0.985, 0.7, 0.9),
                ];
                clips = [o(0.18, 0.92, 0.78), o(0.42, 0.92, 0.78)];
            }
            out.add(tube(&spline(&p, &[], false, 7), e, 7, Mat::Rubber).shaded(60.0));
            for c in clips {
                out.add(stick(c - d * (e * 1.6), c + d * (e * 1.6), e * 1.7, 8, Mat::Steel));
            }
        }
    }
    if g.lamp {
        // A landing light in front of the cylinder, on a bracket.
        let c = at + d * (long * 0.36) - back * (r * 1.9);
        let s = (r * 0.95).clamp(0.035, 0.09);
        out.add(stick(at + d * (long * 0.36), c, s * 0.22, 8, m));
        out.add(rod(
            c,
            c + Z,
            &[
                (-s * 0.55, 0.0, Mat::Tone2),
                (-s * 0.5, s * 0.5, Mat::Tone2),
                (0.0, s * 0.96, Mat::Tone2),
                (s * 0.30, s * 1.05, Mat::Satin),
                (s * 0.42, s * 1.05, Mat::Satin),
                (s * 0.42, s * 0.92, Mat::Reflector),
                (s * 0.05, s * 0.55, Mat::Reflector),
                (s * 0.0, 0.0, Mat::Reflector),
            ],
            24,
        ));
        out.add(
            blob([s * 0.7, s * 0.7, s * 0.4], 2.0, 5, Mat::LampBeam)
                .shaded(60.0)
                .at(c + Z * (s * 0.12)),
        );
        out.add(rod(
            c + Z * (s * 0.34),
            c + Z,
            &[
                (0.0, s * 0.93, Mat::Lens),
                (s * 0.06, s * 0.6, Mat::Lens),
                (s * 0.09, 0.0, Mat::Lens),
            ],
            24,
        ));
    }
    if let Some([w, l, down]) = g.door {
        // A door that the leg carries along: skin outside, ribs inside.
        let x = at.x.max(to.x) + r * 1.75;
        let c = v(x, at.y - down - l / 2.0, at.z + (to.z - at.z) * 0.4);
        let p = round_box(w, l, w * 0.14, 4);
        out.add(slab(&p, c, Z, Y, 0.016, Mat::Paint));
        for k in 0..3 {
            let y = (f64::from(k) - 1.0) * l * 0.30;
            out.add(
                rbox([0.018, 0.022, w * 0.84], 0.005, m).shaded(45.0).at(c + v(-0.016, y, 0.0)),
            );
        }
        for k in [-1.0, 1.0] {
            let z = k * w * 0.36;
            out.add(
                rbox([0.018, l * 0.84, 0.022], 0.005, m).shaded(45.0).at(c + v(-0.016, 0.0, z)),
            );
        }
        for t in [0.30, 0.62] {
            let p = at + d * (long * t);
            if p.y < c.y + l / 2.0 && p.y > c.y - l / 2.0 {
                out.add(stick(p, v(c.x - 0.01, p.y, p.z), r * 0.26, 10, Mat::Steel));
            }
        }
    }
    if let Some(name) = &g.spat {
        out.add(spat(g, mat(name)?));
    }
    Ok(out)
}

/// A streamlined cover over a wheel: a thin shell like a drop, level below,
/// with a slot there that the tyre comes out of.
fn spat(g: &Gear, m: Mat) -> Geo {
    let at = V::of(g.to);
    let [r, w, _] = g.tyre;
    let (long, high, deep) = (r * 3.3, r * 1.12, r * 0.52);
    let gap = room(g) * 0.75;
    let wide = w * 0.5 + (r * 0.20).max(gap * 1.6 + 0.010);
    let slot = w * 0.5 + gap * 0.8;
    // How far the tyre reaches where the cover ends below.
    let reach = ((r + gap).powi(2) - (deep * 0.94).powi(2)).max(0.0).sqrt() + gap * 0.3;
    let at_nose = 0.40 * long;
    // Where the rings stand: closer at the nose, and on the slot's ends, which
    // are rounded by the last three.
    let corner = slot * 0.6;
    let ends: Vec<(f64, f64)> = [1.0, -1.0]
        .iter()
        .flat_map(|d| {
            [0.0, 0.07, 0.30, 1.0].map(|f| {
                (d * (reach - corner * f), slot * (1.0 - (1.0 - f) * (1.0 - f)).max(0.0).sqrt())
            })
        })
        .collect();
    let n = 26;
    let mut stands: Vec<(f64, f64)> = (0..=n)
        .map(|j| {
            let s = f64::from(j) / f64::from(n);
            let s = mix(1.0 - (s * std::f64::consts::FRAC_PI_2).cos(), s, 0.55);
            let z = at_nose - long * s;
            (z, if z.abs() < reach { slot } else { 0.0 })
        })
        .filter(|(z, _)| ends.iter().all(|e| (e.0 - z).abs() > r * 0.05))
        .collect();
    stands.extend(ends);
    stands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let rings: Vec<Vec<V>> = (stands.iter())
        .map(|&(z, open)| {
            let s = ((at_nose - z) / long).clamp(0.0, 1.0);
            let fat = (2.05 * half("sym", s)).clamp(0.015, 1.05);
            // Fuller below and to the sides: level where the tyre comes out.
            let full = |e: f64| (1.0 - (1.0 - fat).max(0.0).powf(e)).max(0.03);
            let y = at.y + r * 0.10 * s;
            let arc = |thick: f64| -> Vec<V> {
                let less = |a: f64| (a - thick).max(a * 0.5);
                let (a, up) = (less(wide * full(1.9)), less(high * fat));
                let down = less(deep * full(1.6));
                let on = |x: f64, e: f64| x.signum() * x.abs().powf(e);
                let round = |t: f64| {
                    let (c, q) = (t.sin(), -t.cos());
                    let (e, b) = if q < 0.0 { (0.46, down) } else { (0.92, up) };
                    v(at.x + on(c, e) * a, y + on(q, e) * b, at.z + z)
                };
                // The underside is level from the slot's edge, or the middle,
                // to where it turns up; from there on every ring is alike.
                let turn = 0.80f64.powf(1.0 / 0.46).asin();
                let foot = |side: f64| -> Vec<V> {
                    let end = round(if side > 0.0 { turn } else { TAU - turn });
                    let from = v(at.x + side * open.min(a * 0.74), end.y, end.z);
                    let sag = down * (1.0 - open / (a * 0.74)).max(0.0) * 0.04;
                    (0..3).map(|i| from.lerp(end, f64::from(i) / 3.0) - Y * sag).collect()
                };
                let over = (0..=200)
                    .map(|i| round(mix(turn, TAU - turn, f64::from(i) / 200.0)))
                    .collect();
                let mut p = foot(1.0);
                p.extend(Line::new(over).even(24));
                p.extend(foot(-1.0).into_iter().rev());
                p
            };
            let mut ring = arc(0.0);
            ring.extend(arc(0.005).into_iter().rev());
            ring
        })
        .collect();
    outward(loft(&rings, [true, true], m)).shaded(48.0)
}
