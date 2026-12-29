//! Aircraft (their settings are in `crate::air`): what the pieces look like.

pub(crate) mod foil;
pub(crate) mod gear;
mod hold;
pub(crate) mod jet;
mod pit;
mod skin;
mod store;
mod turn;

use crate::air::Air;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::shop::Shop;

/// Both sides; the light that is red on the left is green on the right.
fn sides(g: Geo, both: bool) -> Geo {
    if !both {
        return g;
    }
    let mut r = g.mirrored();
    r.m.iter_mut().filter(|m| **m == Mat::NavRed).for_each(|m| *m = Mat::NavGreen);
    r.add(g);
    r
}

pub(crate) fn air(shop: &Shop, a: &Air) -> Result<Geo, String> {
    Ok(match a {
        Air::Foil(f) => sides(foil::foil(shop, f)?, f.both),
        Air::Flap(f) => foil::flap(&f.of, f.k)?,
        Air::Cover(c) => {
            let (at, axis) = foil::hangs(&c.of, c.k)?;
            swung(foil::cover(&c.of, c.k)?, at, axis, c.of.lids[c.k].open)
        }
        Air::Turning(p) => turn::prop(p)?,
        Air::Rotor(r) => sides(turn::mast(r)?, r.both),
        Air::Blades(r) => turn::rotor(r)?,
        Air::Fan(f) => sides(jet::housing(f)?, f.both),
        Air::Whirl(f) => jet::fan(f)?,
        Air::Nacelle(n) => sides(jet::nacelle(n)?, n.both),
        Air::Nozzle(n) => sides(jet::nozzle(n)?, n.both),
        Air::Duct(d) => sides(jet::duct(shop, d)?, d.both),
        Air::Leg(l) => gear::leg(&l.of)?,
        Air::Link(l) => gear::stay(l)?,
        Air::Wheel(w) => gear::tyre(w)?,
        Air::Pit(p) => pit::pit(shop, p)?,
        Air::Seat(s) => pit::seat(s)?,
        Air::Cabin(c) => hold::cabin(shop, c)?,
        Air::Walls(w) => hold::walls(shop, w)?,
        Air::Shelf(s) => hold::shelf(shop, s)?,
        Air::Store(s) => sides(store::store(s)?, s.both),
        Air::Light(l) => sides(skin::light(l)?, l.both),
        Air::Aerial(a) => sides(skin::aerial(shop, a)?, a.both),
        Air::Pane(p) => sides(skin::pane(shop, p)?, p.both),
        Air::Reveal(r) => skin::reveal(shop, r)?,
        // It is drawn as it stands: open already, if it says so.
        Air::Door(d) => swung(skin::door(shop, d)?, V::of(d.at), V::of(d.axis), d.of.open),
        Air::Bay(b) => sides(skin::bay(shop, b)?, b.both),
        Air::End(e) => skin::end(shop, e)?,
        Air::Hull(_)
        | Air::Row(_)
        | Air::Lid(_)
        | Air::Vent(_)
        | Air::Canopy(_)
        | Air::Prop(_)
        | Air::Gear(_)
        | Air::Lining(_) => {
            return Err("this piece belongs into the list `air`".into());
        }
    })
}

/// Turned about an axis through `at`, in degrees.
fn swung(mut g: Geo, at: V, axis: V, deg: f64) -> Geo {
    if deg == 0.0 {
        return g;
    }
    let (axis, a) = (axis.unit(), deg.to_radians());
    g.p.iter_mut().for_each(|p| *p = at + turn(*p - at, axis, a));
    g.n.iter_mut().for_each(|n| *n = turn(*n, axis, a));
    g
}

/// Turned about Z: (z, radius, what the stretch that begins there is made
/// of). Looks out where z grows, and in where it falls.
fn spun(p: &[(f64, f64, Mat)], n: usize, sharp: f64) -> Geo {
    wheel(p, n).turned([0.0, -90.0, 0.0]).shaded(sharp)
}

/// The same about X, not shaded yet.
fn wheel(p: &[(f64, f64, Mat)], n: usize) -> Geo {
    let l: Vec<(f64, f64)> = p.iter().map(|q| (q.0, q.1.max(0.0004))).collect();
    let mut g = lathe(&l, n, p[0].2);
    for (j, q) in p.iter().enumerate().take(p.len() - 1) {
        g.m[j * n..(j + 1) * n].fill(q.2);
    }
    g
}

/// Turned about the line from `a` to `b`: (metres from a, radius, stuff).
fn rod(a: V, b: V, p: &[(f64, f64, Mat)], n: usize) -> Geo {
    let t = (b - a).unit();
    let u = if t.y.abs() < 0.9 { Y.cross(t).unit() } else { X.cross(t).unit() };
    let w = t.cross(u);
    wheel(p, n).moved(|q| a + t * q.x + u * q.y + w * q.z).shaded(42.0)
}

/// A plain round bar with chamfered ends.
fn stick(a: V, b: V, r: f64, n: usize, m: Mat) -> Geo {
    let l = (b - a).len();
    let c = (r * 0.25).min(l * 0.2);
    rod(a, b, &[(0.0, 0.0, m), (0.0, r - c, m), (c, r, m), (l - c, r, m), (l, r - c, m), (l, 0.0, m)], n)
}

/// A round bar with a collar at each end: a brace, a jack.
fn brace(a: V, b: V, r: f64, m: Mat) -> Geo {
    let l = (b - a).len();
    let e = (r * 2.2).min(l * 0.2);
    let mut g = rod(
        a,
        b,
        &[
            (0.0, 0.0, m),
            (0.0, r * 0.9, m),
            (e * 0.3, r * 1.25, m),
            (e, r * 1.25, m),
            (e * 1.1, r, m),
            (l - e * 1.1, r, m),
            (l - e, r * 1.25, m),
            (l - e * 0.3, r * 1.25, m),
            (l, r * 0.9, m),
            (l, 0.0, m),
        ],
        12,
    );
    // Eyes with their bolts.
    let t = (b - a).unit();
    let u = if t.y.abs() < 0.9 { Y.cross(t).unit() } else { X.cross(t).unit() };
    for q in [a, b] {
        g.add(stick(q - u * (r * 1.5), q + u * (r * 1.5), r * 0.8, 10, Mat::Steel));
    }
    g
}

/// Small heads in a ring about an axis: bolts.
fn bolts(at: V, axis: V, ring: f64, n: usize, r: f64, m: Mat) -> Geo {
    let u = if axis.y.abs() < 0.9 { Y.cross(axis).unit() } else { X.cross(axis).unit() };
    let mut g = Geo::default();
    for k in 0..n {
        let p = at + math_turn(u, axis, k as f64 / n as f64 * std::f64::consts::TAU) * ring;
        g.add(rod(p, p + axis, &[(0.0, r, m), (r * 0.8, r * 0.9, m), (r, 0.0, m)], 6));
    }
    g
}

fn math_turn(p: V, axis: V, a: f64) -> V {
    crate::math::turn(p, axis, a)
}

/// A flat plate with rounded edges whose outline is given in a plane:
/// `o` its origin, `u` and `w` its ways, `thick` across.
fn slab(p: &[[f64; 2]], o: V, u: V, w: V, thick: f64, m: Mat) -> Geo {
    let up = u.cross(w).unit();
    let ring = |h: f64, k: f64| -> Vec<V> {
        let n = p.len() as f64;
        let c = p.iter().fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
        p.iter()
            .map(|q| {
                let d = [q[0] - c[0], q[1] - c[1]];
                let l = d[0].hypot(d[1]).max(1e-9);
                let k = (l - k).max(l * 0.5) / l;
                o + u * (c[0] + d[0] * k) + w * (c[1] + d[1] * k) + up * h
            })
            .collect()
    };
    let e = (thick * 0.2).min(0.004);
    let h = thick / 2.0;
    let rings = [ring(-h, e), ring(-h + e, 0.0), ring(h - e, 0.0), ring(h, e)];
    crate::parts::trim::outward(loft(&rings, [true, true], m)).shaded(40.0)
}

/// A rectangle's outline with rounded corners, an even number of points.
fn round_box(w: f64, h: f64, r: f64, n: usize) -> Vec<[f64; 2]> {
    let r = r.min(w / 2.0 * 0.999).min(h / 2.0 * 0.999);
    let mut p = Vec::new();
    for (k, (x, y)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        for i in 0..=n {
            let a = (k as f64 + i as f64 / n as f64) * std::f64::consts::FRAC_PI_2;
            p.push([x * (w / 2.0 - r) + r * a.cos(), y * (h / 2.0 - r) + r * a.sin()]);
        }
    }
    p
}
