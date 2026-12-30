//! Bars, tubes, boxes, mirrors, handles, wipers, wings, pipes, plates,
//! letters and the underside.

use std::collections::HashMap;
use std::f64::consts::TAU;

use crate::face as typeface;
use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::shop::{Shop, Tip};
use crate::spec::Side;

/// A material by its name. A lamp may say when its turn comes in a signal
/// that runs outwards: `lamp_turn@0.5`.
pub(crate) fn mat(name: &str) -> Result<Mat, String> {
    let name = name.split('@').next().unwrap_or(name);
    Mat::of(name).ok_or_else(|| {
        let all: Vec<&str> = Mat::ALL.iter().map(|m| m.name()).collect();
        format!("there is no material called {name}; there are: {}", all.join(", "))
    })
}

/// Turned over when its quads look inwards: works for closed bodies.
pub(crate) fn outward(g: Geo) -> Geo {
    // The signed volume, from a corner of the box round it.
    let o = g.p.first().copied().unwrap_or_default();
    let volume: f64 =
        g.q.iter()
            .map(|q| {
                let c = q.iter().fold(V::default(), |a, i| a + (g.p[*i as usize] - o)) * 0.25;
                c.dot(g.face_normal(*q))
            })
            .sum();
    if volume < 0.0 { g.flipped() } else { g }
}

/// A bar laid on a surface along part of a line.
#[allow(clippy::too_many_arguments)]
pub(crate) fn strip(
    shop: &Shop,
    c: &str,
    on: Option<&str>,
    span: [f64; 2],
    size: [f64; 2],
    off: f64,
    lift: f64,
    m: Mat,
) -> Result<Geo, String> {
    let d = shop.line(c)?;
    let master = shop.master(Some(on.unwrap_or(&d.on)))?;
    let long = d.line.length();
    // Round a closed outline it may start before its beginning.
    let part = if span[0] < 0.0 && d.closed {
        let mut p = d.line.part((1.0 + span[0]) * long, long).p;
        p.pop();
        p.extend(d.line.part(0.0, span[1] * long).p);
        Line::new(p)
    } else {
        d.line.part(span[0] * long, span[1] * long)
    };
    let round = d.closed && span[0] <= 0.0 && span[1] >= 1.0;
    // A broad one needs no more places than it is wide.
    let far = (0.03 * shop.coarse).max(size[0] * 1.3);
    let off_line = 0.00012 * shop.coarse;
    let mut pts: Vec<V> = part.stops(off_line, far, 0.0018).iter().map(|t| part.get(*t)).collect();
    if round {
        pts.pop();
    }
    let n = pts.len();
    let mut path = Vec::with_capacity(n);
    let mut ups = Vec::with_capacity(n);
    // Along the bottom of a groove the surface faces now this way, now that:
    // the bar turns as the surface does over a finger's width.
    let on: Vec<(V, V)> = pts.iter().map(|p| master.snap(*p)).collect();
    let facing = |i: usize| -> V {
        let mut sum = on[i].1;
        for go in [1, n - 1] {
            let (mut far, mut j) = (0.0, i);
            for _ in 0..n / 2 {
                let next = (j + go) % n;
                if !round && (go == 1 && next == 0 || go != 1 && next == n - 1) {
                    break;
                }
                far += (on[next].0 - on[j].0).len();
                if far > 0.036 {
                    break;
                }
                sum += on[next].1 * (1.0 - far / 0.036);
                j = next;
            }
        }
        sum.unit()
    };
    for i in 0..n {
        let (q, k) = (on[i].0, facing(i));
        let (a, b) = if round {
            (pts[(i + n - 1) % n], pts[(i + 1) % n])
        } else {
            (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)])
        };
        let side = k.cross((b - a).unit()).unit();
        path.push(q + side * off + k * lift);
        ups.push(k);
    }
    let section = bar_section(size[0], size[1], size[0].min(size[1]) * 0.35);
    let g =
        if round { hoop(&path, &ups, &section, m) } else { sweep(&path, Some(&ups), &section, m) };
    Ok(g.shaded(50.0))
}

/// The metal in the tip of a window, between its rounded corner and the
/// place where the two lines round it meet.
pub(crate) fn web(shop: &Shop, t: &Tip, wide: f64, m: Mat) -> Result<Geo, String> {
    let master = shop.master(Some(&t.on))?;
    let place = |s: f64| (t.ways[0].along(s), t.ways[1].along(s));
    let (mut lo, mut hi) = (0.0, t.ways[0].length().min(t.ways[1].length()));
    for _ in 0..30 {
        let s = (lo + hi) / 2.0;
        let (p, q) = place(s);
        if (p - q).len() < wide { lo = s } else { hi = s }
    }
    let rows = 6;
    let at = |i: usize, j: usize| {
        // It begins a little beyond the meeting and reaches under both sides.
        let s = hi * j as f64 / rows as f64;
        let (p, q) = place(s);
        let (a, b) = place(hi);
        let across = (b - a).unit();
        let ahead = (t.at - (a + b) * 0.5).unit();
        let x = i as f64 / 4.0;
        let e =
            p.lerp(q, x) + across * (0.004 * (2.0 * x - 1.0)) + ahead * (0.004 * (1.0 - s / hi));
        master.snap(e)
    };
    let mut g = grid(4, rows, m, |i, j| {
        let (p, k) = at(i, j);
        p - k * 0.0004
    });
    for j in 0..=rows {
        for i in 0..=4 {
            g.n.push(at(i, j).1);
        }
    }
    let q = g.q[g.q.len() / 2];
    let out = g.n[q[0] as usize];
    if g.face_normal(q).dot(out) < 0.0 {
        for q in &mut g.q {
            q.reverse();
        }
    }
    Ok(g)
}

/// Something dark that lies behind a shut line and follows the surface, so
/// that it does not come through at a sharp ledge.
/// `open`: one can look at it from behind as well.
pub(crate) fn backing(shop: &Shop, c: &str, span: [f64; 2], open: bool) -> Result<Geo, String> {
    let d = shop.line(c)?;
    let master = shop.master(Some(&d.on))?;
    let long = d.line.length();
    let mut g = behind(master, &d.line.part(span[0] * long, span[1] * long));
    if open {
        g.add(other_side(&g));
    }
    Ok(g)
}

/// A thin sheet as one sees it from behind.
pub(crate) fn other_side(g: &Geo) -> Geo {
    let mut other = g.clone().flipped();
    for (p, n) in other.p.iter_mut().zip(&other.n) {
        *p += *n * 0.0003;
    }
    other
}

/// Something dark behind a line on the surface.
pub(crate) fn behind(master: &Master, part: &Line) -> Geo {
    let n = ((part.length() / 0.04).ceil() as usize).clamp(2, 200);
    let pts = part.even(n);
    let place = |i: usize, j: usize| {
        let (q, k) = master.snap(pts[i]);
        let t = (pts[(i + 1).min(n)] - pts[i.saturating_sub(1)]).unit();
        master.snap(q + k.cross(t).unit() * ((j as f64 - 1.0) * 0.022))
    };
    let mut g = grid(n, 2, Mat::Dark, |i, j| {
        let (p, k) = place(i, j);
        p - k * 0.024
    });
    // Not where the shape is so thin that it would come out on its other
    // side, as at the edge of a spoiler.
    let outside = |p: V| {
        let (q, k) = master.snap(p);
        k.dot(p - q) > -0.002
    };
    let out: Vec<bool> = g.p.iter().map(|p| outside(*p)).collect();
    // Nor where a flat piece would bridge a valley between its corners.
    let bridges = |q: &[u32; 4]| {
        let [a, b, c, d] = q.map(|i| g.p[i as usize]);
        [(a, b), (b, c), (c, d), (d, a), (a, c), (b, d)]
            .iter()
            .any(|(e, f)| outside(e.lerp(*f, 0.5)))
    };
    let keep: Vec<bool> =
        g.q.iter().map(|q| !q.iter().any(|i| out[*i as usize]) && !bridges(q)).collect();
    let mut keep = keep.iter();
    g.q.retain(|_| *keep.next().unwrap_or(&true));
    g.m.truncate(g.q.len());
    let k = master.snap(pts[n / 2]).1;
    g.facing(k).shaded(50.0)
}

pub(crate) fn path(p: &[[f64; 3]], lin: bool) -> Vec<V> {
    if lin || p.len() < 3 { p.iter().map(|a| V::of(*a)).collect() } else { smooth_path(p, 6) }
}

/// Places along a line, and how what stands there is turned: see
/// `Part::Along`. `many`: how many, or how far apart.
pub(crate) fn stands(
    shop: &Shop,
    p: &[Vec<f64>],
    side: Option<Side>,
    on: Option<&str>,
    many: [f64; 2],
    lin: bool,
    up: [f64; 3],
) -> Result<Vec<(V, [V; 3])>, String> {
    let points: Vec<[f64; 3]> = p
        .iter()
        .map(|p| match (side, p.as_slice()) {
            (Some(_), [a, b]) => Ok([*a, *b, 0.0]),
            (None, [x, y, z]) => Ok([*x, *y, *z]),
            (Some(_), _) => Err("on a master a place is [a, b], as seen from its side"),
            _ => Err("a place in space is [x, y, z]"),
        })
        .collect::<Result<_, _>>()?;
    let line = match points.len() {
        0 => return Err("it needs a place to stand".into()),
        1 => Line::new(vec![V::of(points[0]); 2]),
        _ => Line::new(path(&points, lin)),
    };
    let long = line.length();
    let count = if many[0] >= 1.0 { many[0] } else { (long / many[1].max(1e-3)).round() + 1.0 };
    let count = if points.len() == 1 { 1 } else { count as usize };
    if count > 20_000 {
        return Err("more than 20,000 along one line".into());
    }
    let master = side.map(|_| shop.master(on)).transpose()?;
    let place = |i: usize| -> (V, [V; 3]) {
        let s = if count > 1 { long * i as f64 / (count - 1) as f64 } else { long * 0.5 };
        let q = line.along(s);
        let (Some(side), Some(master)) = (side, master) else {
            let y = V::of(up).unit();
            let x = if long > 1e-9 { line.tangent(s) } else { X };
            let x = (x - y * x.dot(y)).unit();
            return (q, [x, y, x.cross(y)]);
        };
        let (at, n) = master.seen(side, q.x, q.y);
        // On a deck it stands on the surface, on a wall it looks out of it.
        if n.y.abs() > 0.7 {
            let z = (Z - n * Z.dot(n)).unit();
            (at, [n.cross(z), n, z])
        } else {
            let y = (Y - n * Y.dot(n)).unit();
            (at, [y.cross(n), y, n])
        }
    };
    Ok((0..count).map(place).collect())
}

/// A box, its top smaller if wanted, turned and put in place.
pub(crate) fn boxed(at: V, size: [f64; 3], r: f64, rot: [f64; 3], top: [f64; 2], m: Mat) -> Geo {
    rbox(size, r, m)
        .moved(|p| {
            let t = (p.y / size[1] + 0.5).clamp(0.0, 1.0);
            let q = v(p.x * mix(1.0, top[0], t), p.y, p.z * mix(1.0, top[1], t));
            turned(q, rot) + at
        })
        .shaded(50.0)
}

/// A display: glass over black in a thin frame, a page of `readout` on it.
pub(crate) fn monitor(at: V, size: [f64; 2], rot: [f64; 3], px: [f64; 4], edge: f64) -> Geo {
    let [w, h] = size;
    let e = edge.clamp(0.002, 0.05);
    let mut g = rbox([w + e * 2.0, h + e * 2.0, 0.030], 0.006, Mat::Dark).at(v(0.0, 0.0, -0.016));
    let mut page = crate::mesh::grid(1, 1, Mat::Readout, |i, j| {
        v((i as f64 - 0.5) * w, (j as f64 - 0.5) * h, 0.0)
    });
    // The middle of the page when the display has another shape.
    let k = (w / h).max(1e-6) / (px[2] / px[3]);
    let (sx, sy) = if k > 1.0 { (1.0, (1.0 / k).max(0.4)) } else { (k.max(0.4), 1.0) };
    for j in 0..2 {
        for i in 0..2 {
            let x = px[0] + px[2] * (0.5 + (i as f64 - 0.5) * sx);
            // The page's head stays when its foot has to go.
            let y = px[1] + px[3] * sy * (1.0 - j as f64);
            page.uv[j * 2 + i] = [x / crate::flight::WIDE, y / crate::readout::TALL];
        }
    }
    g.add(page);
    g.moved(|p| turned(p, rot) + at).shaded(45.0)
}

/// Rounded rectangles from one to the next.
pub(crate) fn sections(
    s: &[Vec<f64>],
    along: &str,
    steps: usize,
    turn: usize,
    m: Mat,
) -> Result<Geo, String> {
    let turn = if turn == 0 { 3 } else { turn.min(24) };
    if s.len() < 2 || s.iter().any(|a| a.len() < 6) {
        return Err(
            "a loft needs two sections or more of 6 numbers: x y z width height corner".into()
        );
    }
    let list: Vec<Vec<f64>> = if steps > 1 && s.len() > 2 {
        let n = (s.len() - 1) * steps;
        (0..=n)
            .map(|i| {
                let t = i as f64 / steps as f64;
                (0..6)
                    .map(|k| {
                        let stops: Vec<(f64, f64)> =
                            s.iter().enumerate().map(|(j, a)| (j as f64, a[k])).collect();
                        through(&stops, t)
                    })
                    .collect()
            })
            .collect()
    } else {
        s.to_vec()
    };
    let rings: Vec<Vec<V>> = list
        .iter()
        .map(|a| {
            let (w, h) = (a[3] / 2.0, a[4] / 2.0);
            let r = a[5].min(w * 0.98).min(h * 0.98).max(1e-5);
            let mut ring = Vec::new();
            for (cx, cy, from) in [
                (w - r, h - r, 0.0),
                (-w + r, h - r, 90.0),
                (-w + r, -h + r, 180.0),
                (w - r, -h + r, 270.0),
            ] {
                for k in 0..=turn {
                    let t = f64::to_radians(from + 90.0 * k as f64 / turn as f64);
                    let (x, y) = (cx + r * t.cos(), cy + r * t.sin());
                    ring.push(
                        match along {
                            "x" => v(0.0, y, x),
                            "y" => v(x, 0.0, y),
                            _ => v(x, y, 0.0),
                        } + v(a[0], a[1], a[2]),
                    );
                }
            }
            ring
        })
        .collect();
    Ok(outward(loft(&rings, [true, true], m)).shaded(42.0))
}

/// A sheet between four corners, bulged in the middle.
pub(crate) fn sheet(p: &[[f64; 3]], thick: f64, bulge: f64, m: Mat) -> Result<Geo, String> {
    if p.len() != 4 {
        return Err("a sheet has four corners".into());
    }
    let c: Vec<V> = p.iter().map(|a| V::of(*a)).collect();
    let n = (c[2] - c[0]).cross(c[3] - c[1]).unit();
    let long = |a: V, b: V, c: V, d: V| (((b - a).len() + (d - c).len()) / 0.16).ceil() as usize;
    let nu = long(c[0], c[1], c[3], c[2]).clamp(1, 24);
    let nv = long(c[1], c[2], c[0], c[3]).clamp(1, 24);
    let at = |i: usize, j: usize, up: f64| {
        let (x, y) = (i as f64 / nu as f64, j as f64 / nv as f64);
        c[0].lerp(c[1], x).lerp(c[3].lerp(c[2], x), y)
            + n * (up + bulge * 16.0 * x * (1.0 - x) * y * (1.0 - y))
    };
    let mut g = grid(nu, nv, m, |i, j| at(i, j, thick / 2.0));
    g.add(grid(nu, nv, m, |i, j| at(i, j, -thick / 2.0)).flipped());
    let mut around: Vec<(usize, usize)> = Vec::new();
    around.extend((0..nu).map(|i| (i, 0)));
    around.extend((0..nv).map(|j| (nu, j)));
    around.extend((0..nu).map(|i| (nu - i, nv)));
    around.extend((0..nv).map(|j| (0, nv - j)));
    let k = around.len();
    g.add(grid(k, 1, m, |i, j| {
        let (a, b) = around[i % k];
        at(a, b, if j == 0 { -thick / 2.0 } else { thick / 2.0 })
    }));
    Ok(g.shaded(40.0))
}

/// A sheet through a net of points, `row` of them side by side.
pub(crate) fn net(p: &[[f64; 3]], row: usize, thick: f64, m: Mat) -> Result<Geo, String> {
    let rows = p.len() / row.max(1);
    if row < 2 || rows < 2 || rows * row != p.len() {
        return Err(format!(
            "a sheet with `row` {row} needs two full rows or more: it has {} points",
            p.len()
        ));
    }
    let (nu, nv) = (row - 1, rows - 1);
    let on = |i: usize, j: usize| V::of(p[j * row + i]);
    let at = |i: usize, j: usize, up: f64| {
        if up == 0.0 {
            return on(i, j);
        }
        let a = on((i + 1).min(nu), j) - on(i.saturating_sub(1), j);
        let b = on(i, (j + 1).min(nv)) - on(i, j.saturating_sub(1));
        on(i, j) + a.cross(b).unit() * up
    };
    let mut g = grid(nu, nv, m, |i, j| at(i, j, thick / 2.0));
    if thick > 0.0 {
        g.add(grid(nu, nv, m, |i, j| at(i, j, -thick / 2.0)).flipped());
        let mut around: Vec<(usize, usize)> = Vec::new();
        around.extend((0..nu).map(|i| (i, 0)));
        around.extend((0..nv).map(|j| (nu, j)));
        around.extend((0..nu).map(|i| (nu - i, nv)));
        around.extend((0..nv).map(|j| (0, nv - j)));
        let k = around.len();
        g.add(grid(k, 1, m, |i, j| {
            let (a, b) = around[i % k];
            at(a, b, if j == 0 { -thick / 2.0 } else { thick / 2.0 })
        }));
    }
    Ok(g.shaded(40.0))
}

/// A sheet whose corners are round and whose edges catch the light.
pub(crate) fn card(
    p: &[[f64; 3]],
    thick: f64,
    bulge: f64,
    round: f64,
    m: Mat,
) -> Result<Geo, String> {
    let [a, b, c, d] = p else { return Err("a sheet has four corners".into()) };
    let c = [a, b, c, d].map(|a| V::of(*a));
    let n = (c[2] - c[0]).cross(c[3] - c[1]).unit();
    // Each corner as an arc, cut in two halves at its middle.
    let arcs: [Vec<V>; 4] = std::array::from_fn(|k| {
        let (to, from) = (c[(k + 1) % 4] - c[k], c[(k + 3) % 4] - c[k]);
        let half = (to.unit().dot(from.unit()).clamp(-1.0, 1.0).acos() / 2.0).max(0.1);
        let far = (round / half.tan()).min(to.len().min(from.len()) * 0.48);
        let r = far * half.tan();
        let mid = c[k] + (to.unit() + from.unit()).unit() * (r / half.sin());
        let first = c[k] + from.unit() * far - mid;
        let last = c[k] + to.unit() * far - mid;
        let whole = first.unit().dot(last.unit()).clamp(-1.0, 1.0).acos();
        let side = (last - first.unit() * last.dot(first.unit())).unit();
        (0..=8)
            .map(|i| {
                let a = whole * i as f64 / 8.0;
                mid + first * a.cos() + side * (r * a.sin())
            })
            .collect()
    });
    // The sides run from the middle of one corner to the middle of the next.
    let count = |k: usize| (((c[(k + 1) % 4] - c[k]).len() / 0.12).ceil() as usize).clamp(1, 24);
    let (nu, nv) = (count(0).max(count(2)), count(1).max(count(3)));
    let sides: [Vec<V>; 4] = std::array::from_fn(|k| {
        let n = if k % 2 == 0 { nu } else { nv };
        let (from, to) = (&arcs[k][4..], &arcs[(k + 1) % 4][..=4]);
        let mut l = from.to_vec();
        l.extend((1..n).map(|i| from[4].lerp(to[0], i as f64 / n as f64)));
        l.extend_from_slice(to);
        l
    });
    let (nu, nv) = (nu + 8, nv + 8);
    let at = |i: usize, j: usize, up: f64, less: f64| -> V {
        let (x, y) = (i as f64 / nu as f64, j as f64 / nv as f64);
        let (low, high) = (sides[0][i], sides[2][nu - i]);
        let (left, right) = (sides[3][nv - j], sides[1][j]);
        let both = low.lerp(high, y) + left.lerp(right, x);
        let corners = sides[0][0].lerp(sides[0][nu], x).lerp(sides[2][nu].lerp(sides[2][0], x), y);
        let q = both - corners;
        let q = q + (((c[0] + c[1] + c[2] + c[3]) * 0.25) - q).unit() * less;
        q + n * (up + bulge * 16.0 * x * (1.0 - x) * y * (1.0 - y))
    };
    let cut = (thick * 0.3).min(0.0015);
    let edge = |i: usize, j: usize| i == 0 || j == 0 || i == nu || j == nv;
    let face = |up: f64| {
        grid(nu, nv, m, |i, j| at(i, j, up * thick / 2.0, if edge(i, j) { cut } else { 0.0 }))
    };
    let mut g = face(1.0);
    g.add(face(-1.0).flipped());
    let mut around: Vec<(usize, usize)> = Vec::new();
    around.extend((0..nu).map(|i| (i, 0)));
    around.extend((0..nv).map(|j| (nu, j)));
    around.extend((0..nu).map(|i| (nu - i, nv)));
    around.extend((0..nv).map(|j| (0, nv - j)));
    let k = around.len();
    let h = thick / 2.0;
    let steps = [(-h, cut), (-h + cut, 0.0), (h - cut, 0.0), (h, cut)];
    g.add(grid(k, 3, m, |i, j| {
        let (a, b) = around[i % k];
        at(a, b, steps[j].0, steps[j].1)
    }));
    Ok(g.shaded(50.0))
}

/// A door mirror on its arm; the glass looks back.
pub(crate) fn mirror(at: V, size: V, foot: V, slim: bool, m: Mat) -> Geo {
    let mut g = Geo::default();
    const POW: f64 = 3.2;
    let bent = |p: V, cut: f64| -> V {
        // Flat behind, and drawn in towards the front.
        let t = (p.z / size.z).clamp(-1.0, 1.0);
        let taper = 1.0 - 0.30 * smooth(0.0, 1.0, t);
        let z = if p.z < cut { cut + (p.z - cut) * 0.03 } else { p.z };
        v(p.x * taper - 0.10 * size.x * smooth(0.0, 1.0, t), p.y * taper, z)
    };
    let whole =
        |k: f64, m: Mat| -> Geo { blob([size.x * k, size.y * k, size.z * 2.0 * k], POW, 12, m) };
    let shell = |k: f64, cut: f64, m: Mat| -> Geo { whole(k, m).moved(|p| bent(p, cut)) };
    // Its surface at a height, in the direction of a point.
    let e = |x: f64| x.abs().powf(POW);
    let round = |dx: f64, dz: f64, y: f64| -> V {
        let r = ((1.0 - e(y / (size.y * 0.5))) / (e(dx / (size.x * 0.5)) + e(dz / size.z)))
            .powf(1.0 / POW);
        v(dx * r, y, dz * r)
    };
    let cut = -size.z * 0.35;
    let mut cap = whole(1.0, m);
    if !slim && matches!(m, Mat::Paint | Mat::Paint2) {
        // Its lower part is black, like the arm, with an even border.
        let level = -size.y * 0.27;
        let mut two = vec![[false; 2]; cap.p.len()];
        for (q, m) in cap.q.iter().zip(&mut cap.m) {
            let low = q.iter().map(|i| cap.p[*i as usize].y).sum::<f64>() / 4.0 < level;
            if low {
                *m = Mat::Gloss;
            }
            q.iter().for_each(|i| two[*i as usize][usize::from(low)] = true);
        }
        for (p, _) in cap.p.iter_mut().zip(two).filter(|(_, t)| *t == [true; 2]) {
            *p = round(p.x, p.z, level);
        }
    }
    let cap = cap.moved(|p| bent(p, cut));
    g.add(cap);
    g.add(shell(0.93, cut - 0.0015, Mat::Gloss));
    g.add(shell(0.86, cut - 0.003, Mat::Mirror));
    let mut g = g.at(at).shaded(40.0);
    let start = at + v(-size.x * 0.32, -size.y * 0.30, size.z * 0.1);
    let mid = foot.lerp(start, 0.55) + v(0.0, 0.012, 0.0);
    let arm = match (slim, size.x < 0.16) {
        (true, _) => [0.012, 0.03],
        // A motorcycle's.
        (false, true) => [0.013, 0.032],
        _ => [0.026, 0.055],
    };
    let line = spline(&[foot, mid, start], &[], false, 5);
    let ups = vec![Y; line.len()];
    g.add(
        sweep(
            &line,
            Some(&ups),
            &bar_section(arm[1], arm[0], arm[0] * 0.45),
            if slim { Mat::Carbon } else { Mat::Gloss },
        )
        .shaded(50.0),
    );
    if !slim {
        // The indicator: an even strip let into the shell, from its front
        // round to its outer end.
        let on = |a: f64, y: f64, out: f64| -> V {
            let (dx, dz) = (a.sin(), a.cos());
            bent(round(dx, dz, y), cut) + v(dx, 0.0, dz) * out
        };
        let (mid, half) = (-size.y * 0.115, 0.0042);
        // `flat`: how much of its width is full. The shell under it is made of
        // small flat faces: a steep side comes out of them in an even line.
        let strip = |half: f64, rise: f64, flat: f64, m: Mat, from: f64, to: f64| -> Geo {
            grid(28, 4, m, |i, j| {
                let s = i as f64 / 28.0;
                let across = [-1.0, -flat, 0.0, flat, 1.0][j];
                // Its ends are drawn in to a round.
                let end = (s.min(1.0 - s) * 28.0 / 1.5).min(1.0);
                let round = (1.0 - (1.0 - end).powi(2)).max(0.0).sqrt();
                let out = if j == 0 || j == 4 { -0.0025 } else { rise * round };
                at + on(mix(from, to, s), mid + across * half * mix(0.25, 1.0, round), out)
            })
        };
        let frame = strip(half + 0.0016, 0.0011, 0.97, Mat::Gloss, -0.02, 1.66);
        let mut light = strip(half, 0.0022, 0.80, Mat::LampTurn, 0.0, 1.64);
        for (k, uv) in light.uv.iter_mut().enumerate() {
            *uv = [(k % 29) as f64 / 28.0, 0.0];
        }
        g.add(frame.looking(v(0.6, 0.0, 0.8)).shaded(60.0));
        let light = light.looking(v(0.6, 0.0, 0.8)).shaded(60.0);
        g.add(light);
    }
    g
}

/// The outline of the hollow behind a door handle, seen from the side: its
/// place at an angle, as large as `size` says.
fn cup_at(at: [f64; 2], l: f64, size: f64, angle: f64) -> [f64; 2] {
    let e = |c: f64| c.signum() * c.abs().powf(0.62);
    let (w, h) = (l * 0.62 * size, 0.054 - (1.0 - size) * 0.050);
    [at[0] - e(angle.cos()) * w / 2.0, at[1] + e(angle.sin()) * h / 2.0]
}

/// The same as a line on the bodywork, to cut the door open along.
pub(crate) fn cup(master: &Master, at: [f64; 2], l: f64) -> Line {
    let n = 48;
    let place = |i: usize| {
        let [z, y] = cup_at(at, l, 1.0, (i % n) as f64 / n as f64 * TAU);
        master.seen(Side::S, z, y).0
    };
    Line::new((0..=n).map(place).collect())
}

/// A door handle at (z, y). `cut` says that the door has an opening for the
/// hollow behind it.
pub(crate) fn handle(
    shop: &Shop,
    at: [f64; 2],
    style: &str,
    l: f64,
    m: Mat,
    on: Option<&str>,
) -> Result<Geo, String> {
    let master = shop.master(on)?;
    let on_side = |t: f64, dy: f64| master.seen(Side::S, at[0] + l * (0.5 - t), at[1] + dy);
    let mut g = Geo::default();
    // Rings from the outline to the middle, each as deep under the skin.
    let hollow = |rings: &[(f64, f64)], place: &dyn Fn(f64, f64) -> [f64; 2], m: Mat| -> Geo {
        let n = 36;
        let ring = |size: f64, deep: f64| -> Vec<V> {
            (0..n)
                .map(|i| {
                    let [z, y] = place(size, i as f64 / n as f64 * TAU);
                    let (p, k) = master.seen(Side::S, z, y);
                    p - k * deep
                })
                .collect()
        };
        let rows: Vec<Vec<V>> = rings.iter().map(|(size, deep)| ring(*size, *deep)).collect();
        let mut g = loft(&rows, [false, false], m);
        let end = &rows[rows.len() - 1];
        g.add(cap_of(end, m));
        let out = on_side(0.5, 0.0).1;
        let mut done = Geo::default();
        // The walls and the floor each look out of the door.
        let c = on_side(0.5, 0.0).0 + out * 0.08;
        for k in 0..g.q.len() {
            let q = g.q[k];
            let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
            if g.face_normal(q).dot(c - mid) < 0.0 {
                g.q[k].reverse();
            }
        }
        done.add(g);
        done
    };
    let patch = |w: f64, h: f64| {
        move |size: f64, a: f64| -> [f64; 2] {
            let e = |c: f64| c.signum() * c.abs().powf(0.6);
            [at[0] - e(a.cos()) * w * size / 2.0, at[1] + e(a.sin()) * h * size / 2.0]
        }
    };
    match style {
        "flush" => {
            let flat = |lift: f64| [(1.0, -lift), (0.7, -lift), (0.35, -lift)];
            g.add(hollow(&flat(0.0004), &patch(l + 0.008, 0.034), Mat::Dark));
            g.add(hollow(&flat(0.0012), &patch(l, 0.026), m));
            return Ok(g.shaded(60.0));
        }
        "bar" => {
            for t in [0.08, 0.92] {
                let (p, k) = on_side(t, 0.0);
                g.add(tube(&[p, p + k * 0.045], 0.010, 8, m));
            }
        }
        _ if shop.cups.contains(&[at[0].to_bits(), at[1].to_bits()]) => {
            let deep = [
                (1.05, 0.0040),
                (1.0, 0.0085),
                (0.95, 0.0145),
                (0.86, 0.0195),
                (0.70, 0.0228),
                (0.45, 0.0245),
                (0.2, 0.0250),
            ];
            g.add(hollow(&deep, &|size, a| cup_at(at, l, size, a), m));
        }
        _ => {
            let flat = [(1.0, -0.0006), (0.75, -0.0006), (0.5, -0.0006), (0.25, -0.0006)];
            g.add(hollow(&flat, &patch(l * 0.62, 0.052), Mat::Dark));
        }
    }
    let mut line = Vec::new();
    let mut ups = Vec::new();
    let n = 24;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let (p, k) = on_side(t, 0.0);
        // Both feet stand in the door, the middle has room for a hand.
        let out = if style == "bar" {
            0.045
        } else {
            -0.005 + 0.038 * (1.0 - (2.0 * t - 1.0).abs().powi(5))
        };
        line.push(p + k * out);
        ups.push(k);
    }
    g.add(sweep(&line, Some(&ups), &bar_section(0.026, 0.013, 0.005), m));
    Ok(g.shaded(55.0))
}

/// A wiper on the glass: arm, blade and rubber.
pub(crate) fn wiper(
    shop: &Shop,
    foot: [f64; 2],
    tip: [f64; 2],
    blade: f64,
    on: Option<&str>,
) -> Result<Geo, String> {
    let master = shop.master(on)?;
    let on_glass = |x: f64, z: f64, up: f64| {
        let (p, k) = master.seen(Side::T, x, z);
        (p + k * up, k)
    };
    let mut g = Geo::default();
    let at = |t: f64| [mix(foot[0], tip[0], t), mix(foot[1], tip[1], t)];
    let mut line = Vec::new();
    let mut ups = Vec::new();
    let reach = 0.62;
    for i in 0..=8 {
        let t = i as f64 / 8.0;
        let a = at(t * reach);
        let (p, k) = on_glass(a[0], a[1], 0.022 + 0.018 * (t * std::f64::consts::PI).sin());
        line.push(p);
        ups.push(k);
    }
    g.add(sweep(&line, Some(&ups), &bar_section(0.013, 0.007, 0.002), Mat::Plastic));
    let (p, k) = on_glass(foot[0], foot[1], 0.0);
    g.add(tube(&[p, p + k * 0.030], 0.013, 10, Mat::Plastic));
    let long = if blade > 0.0 { blade } else { 0.55 };
    let dir = {
        let d = [tip[0] - foot[0], tip[1] - foot[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-6);
        [d[0] / l, d[1] / l]
    };
    let mid = at(reach);
    let mut line = Vec::new();
    let mut ups = Vec::new();
    for i in 0..=16 {
        let s = (i as f64 / 16.0 - 0.5) * long;
        let (p, k) = on_glass(mid[0] + dir[0] * s, mid[1] + dir[1] * s, 0.006);
        line.push(p);
        ups.push(k);
    }
    g.add(sweep(&line, Some(&ups), &bar_section(0.012, 0.011, 0.003), Mat::Plastic));
    Ok(g.shaded(50.0))
}

/// A wing section, chord 1, nose at 0: upper then lower side.
fn airfoil(n: usize, thick: f64) -> Vec<[f64; 2]> {
    let half = |x: f64| {
        5.0 * thick
            * (0.2969 * x.sqrt() - 0.126 * x - 0.3516 * x * x + 0.2843 * x.powi(3)
                - 0.1036 * x.powi(4))
    };
    let camber = |x: f64| -0.06 * 4.0 * x * (1.0 - x);
    let at = |i: usize| (1.0 - (i as f64 / n as f64 * std::f64::consts::PI).cos()) / 2.0;
    let mut p: Vec<[f64; 2]> =
        (0..=n).rev().map(|i| [at(i), camber(at(i)) + half(at(i)) + 0.002]).collect();
    p.extend((1..n).map(|i| [at(i), camber(at(i)) - half(at(i)) - 0.002]));
    p
}

pub(crate) struct WingShape {
    pub at: V,
    pub span: f64,
    pub chord: f64,
    pub angle: f64,
    pub thick: f64,
    pub sweep: f64,
    pub flap: bool,
    /// Its ends are round over so many metres.
    pub tip: f64,
}

/// A wing across the vehicle, its nose to the front.
/// How the last sections of an aerofoil go round its end: how far before the
/// end each stands, and its height and length as shares of the whole.
fn rounding(tip: f64, chord: f64) -> [(f64, f64, f64); 5] {
    [0.0f64, 28.0, 52.0, 70.0, 82.0].map(|a| {
        let (s, c) = a.to_radians().sin_cos();
        (tip * (1.0 - s), c, 1.0 - 2.0 * tip * (1.0 - c) / chord.max(1e-6))
    })
}

pub(crate) fn wing(w: &WingShape, m: Mat) -> Geo {
    let mut g = Geo::default();
    let one = |at: V, chord: f64, angle: f64, thick: f64| -> Geo {
        let foil = airfoil(8, thick / chord);
        let a = angle.to_radians();
        let half = w.span / 2.0;
        let tip = w.tip.min(half * 0.2).max(0.0);
        // Where the sections stand, and how high and long they are.
        let flat = (half - tip) / half;
        let mut all: Vec<(f64, f64, f64)> =
            (0..=18).map(|i| ((i as f64 / 9.0 - 1.0) * flat, 1.0, 1.0)).collect();
        if tip > 0.0 {
            for (off, high, long) in rounding(tip, chord).into_iter().skip(1) {
                let t = (half - off) / half;
                all.insert(0, (-t, high, long));
                all.push((t, high, long));
            }
        }
        let rings: Vec<Vec<V>> = (all.into_iter())
            .map(|(t, high, long)| {
                let drop = w.sweep * t.abs().powi(3);
                foil.iter()
                    .map(|q| {
                        let (z, y) = (-(q[0] - 0.5) * chord * long, q[1] * chord * high);
                        let (s, c) = a.sin_cos();
                        // Tail up.
                        at + v(t * w.span / 2.0, y * c - z * s + drop, z * c + y * s)
                    })
                    .collect()
            })
            .collect();
        outward(loft(&rings, [true, true], m)).shaded(40.0)
    };
    g.add(one(w.at, w.chord, w.angle, w.thick));
    if w.flap {
        let a = w.angle.to_radians();
        let back = w.at + v(0.0, a.sin() * w.chord * 0.5 + 0.035, -a.cos() * w.chord * 0.5 - 0.045);
        g.add(one(back, w.chord * 0.42, w.angle + 16.0, w.thick * 0.6));
    }
    g
}

/// An aerofoil carried along a line from the middle outwards; it leans with
/// the line, so that a wing's end may run up into its plate.
pub(crate) fn blade(s: &[Vec<f64>], m: Mat) -> Result<Geo, String> {
    if s.len() < 2 || s.iter().any(|a| a.len() < 6 || a[3] <= 0.0) {
        return Err(
            "a blade needs two sections or more of 6 numbers: x y z chord angle thickness".into()
        );
    }
    let stops: Vec<Vec<(f64, f64)>> =
        (0..6).map(|k| s.iter().enumerate().map(|(j, a)| (j as f64, a[k])).collect()).collect();
    let last = (s.len() - 1) as f64;
    let at =
        |t: f64| -> [f64; 6] { std::array::from_fn(|k| through(&stops[k], t.clamp(0.0, last))) };
    let long: f64 = s
        .windows(2)
        .map(|a| (V::of([a[1][0], a[1][1], a[1][2]]) - V::of([a[0][0], a[0][1], a[0][2]])).len())
        .sum();
    let n = ((long / 0.05).ceil() as usize).clamp(3 * (s.len() - 1), 80);
    // Its free ends are round.
    let end = |k: usize, step: &[f64]| {
        (s[k][5] * 0.5).min(step.iter().fold(0.0, |a, b| a + b * b).sqrt() * 0.2)
    };
    let apart = |a: usize, b: usize| std::array::from_fn::<f64, 3, _>(|k| s[a][k] - s[b][k]);
    let open = s[0][0].abs() > 1e-6;
    let tips = [
        if open { end(0, &apart(0, 1)) } else { 0.0 },
        end(s.len() - 1, &apart(s.len() - 1, s.len() - 2)),
    ];
    let per = [apart(0, 1), apart(s.len() - 1, s.len() - 2)]
        .map(|d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6));
    let (from, to) = (tips[0] / per[0], last - tips[1] / per[1]);
    let mut all: Vec<(f64, f64, f64)> =
        (0..=n).map(|i| (mix(from, to, i as f64 / n as f64), 1.0, 1.0)).collect();
    for (k, tip) in tips.into_iter().enumerate().filter(|t| t.1 > 0.0) {
        let chord = if k == 0 { s[0][3] } else { s[s.len() - 1][3] };
        for (off, high, long) in rounding(tip, chord).into_iter().skip(1) {
            let t = off / per[k];
            if k == 0 { all.insert(0, (t, high, long)) } else { all.push((last - t, high, long)) }
        }
    }
    let rings: Vec<Vec<V>> = (all.into_iter())
        .map(|(t, high, long)| {
            let (a, b, c) = (at(t), at(t - 0.02), at(t + 0.02));
            let way = v(c[0] - b[0], c[1] - b[1], 0.0).unit();
            let up = v(-way.y, way.x, 0.0);
            let (sin, cos) = a[4].to_radians().sin_cos();
            airfoil(8, a[5] / a[3])
                .iter()
                .map(|q| {
                    let (z, y) = (-(q[0] - 0.5) * a[3] * long, q[1] * a[3] * high);
                    v(a[0], a[1], a[2]) + up * (y * cos - z * sin) + Z * (z * cos + y * sin)
                })
                .collect()
        })
        .collect();
    Ok(outward(loft(&rings, [s[0][0].abs() > 1e-6, true], m)).shaded(40.0))
}

/// A pipe's end, open at the back, dark inside.
pub(crate) fn exhaust(
    at: V,
    r: f64,
    l: f64,
    wide: f64,
    rot: [f64; 3],
    m: Mat,
    skin: Option<f64>,
) -> Geo {
    let shape = |g: Geo| {
        g.moved(|p| {
            // The lathe's X axis points to the rear.
            let q = v(p.z * wide, p.y, -p.x);
            turned(q, rot) + at
        })
    };
    // Two walls of polished steel with a rolled lip between them.
    let k = (r / 0.045).min(1.2);
    let outer = [
        (-l, r * 0.90),
        (-l * 0.45, r * 0.955),
        (-0.016 * k, r * 0.992),
        (-0.008 * k, r + 0.0006),
        (-0.003 * k, r),
        (0.0, r - 0.0022 * k),
        (0.0006, r - 0.0045 * k),
        (-0.0012 * k, r - 0.0070 * k),
        (-0.006 * k, r - 0.0086 * k),
        (-0.030 * k, r - 0.0098 * k),
        (-0.034 * k, r - 0.0125 * k),
        (-0.033 * k, r - 0.0150 * k),
    ];
    let mut g = shape(lathe(&outer, 44, m));
    // Inside, the pipe itself: blue from heat, then soot.
    let pipe =
        [(-0.033 * k, r - 0.0150 * k), (-0.036 * k, r - 0.0165 * k), (-0.070 * k, r - 0.0180 * k)];
    g.add(shape(lathe(&pipe, 44, Mat::Hot)));
    let bore = [
        (-0.070 * k, r - 0.0180 * k),
        (-(l * 0.9).max(0.13), r * 0.52),
        (-(l * 0.9).max(0.13) - 0.002, 0.0005),
    ];
    g.add(shape(lathe(&bore, 32, Mat::Dark)));
    // Where it comes out of the bodywork, a collar with a dark gap.
    if let Some(far) = skin {
        let o = r * 1.0 + 0.012 * k;
        let collar = [
            (-far - 0.05, o + 0.0055),
            (-far + 0.0035, o + 0.0060),
            (-far + 0.0065, o + 0.0045),
            (-far + 0.0070, o + 0.0020),
            (-far + 0.0050, o),
            (-far - 0.0010, o - 0.0010),
        ];
        g.add(shape(lathe(&collar, 44, Mat::Gloss)));
        let gap = [(-far - 0.0010, o - 0.0010), (-far - 0.0012, r * 0.93)];
        g.add(shape(lathe(&gap, 44, Mat::Dark)));
    }
    g.shaded(40.0)
}

/// Raised letters: `put` places a point of the text (in heights) with the
/// height above the ground.
pub(crate) fn letters(
    text: &str,
    w: f64,
    k: f64,
    m: Mat,
    put: impl Fn([f64; 2], f64) -> V,
    face: V,
) -> Geo {
    // A ring or a dot is a bolt; it keeps its simple shape.
    let plain = text == "O";
    let (soft, fine) = if plain { (0.18, 0.5) } else { (0.24, 0.27) };
    typeface::set(text, w, k, if k < 0.9 { 0.13 } else { 0.21 })
        .raised(m, soft, fine, &put, face)
        .metred()
        .shaded(34.0)
}

/// Letters printed flat, for stencils and small print: cheap.
pub(crate) fn printed(
    text: &str,
    w: f64,
    k: f64,
    m: Mat,
    put: &dyn Fn([f64; 2]) -> V,
    face: V,
) -> Geo {
    typeface::set(text, w, k, if k < 0.9 { 0.13 } else { 0.21 })
        .printed(m, put, face)
        .metred()
        .shaded(34.0)
}

/// A disc, or a ring from the first radius to the second, whose points `put`
/// lays where they belong.
pub(crate) fn decal(r: [f64; 2], m: Mat, put: &dyn Fn([f64; 2]) -> V) -> Geo {
    // Fine enough to follow a crease that it lies over.
    let around = ((r[1] * TAU / 0.009).ceil() as usize).clamp(24, 200).next_multiple_of(4);
    if r[0] > 0.0 {
        let across = (((r[1] - r[0]) / 0.012).ceil() as usize).max(1);
        return grid(around, across, m, |i, j| {
            let (s, c) = (i as f64 / around as f64 * TAU).sin_cos();
            let far = mix(r[0], r[1], j as f64 / across as f64);
            put([c * far, s * far])
        });
    }
    let n = around / 4;
    grid(n, n, m, |i, j| {
        // A square drawn round.
        let [x, y] = [i, j].map(|k| (k as f64 / n as f64 - 0.5) * std::f64::consts::FRAC_PI_2);
        let (x, y) = (x.tan(), y.tan());
        put([x * (1.0 - y * y / 2.0).sqrt() * r[1], y * (1.0 - x * x / 2.0).sqrt() * r[1]])
    })
}

pub(crate) fn plate(at: V, rot: [f64; 3], text: &str, size: [f64; 2]) -> Geo {
    let mut g = boxed(
        v(0.0, 0.0, 0.0),
        [size[0] + 0.02, size[1] + 0.02, 0.008],
        0.004,
        [0.0; 3],
        [1.0, 1.0],
        Mat::Plastic,
    );
    g.add(boxed(
        v(0.0, 0.0, 0.004),
        [size[0], size[1], 0.005],
        0.002,
        [0.0; 3],
        [1.0, 1.0],
        Mat::Plate,
    ));
    // One line or, with a bar between them, two; as large as there is room.
    let lines: Vec<&str> = text.split('|').collect();
    let many = lines.len() as f64;
    for (k, line) in lines.iter().enumerate() {
        let flat = letters(line, 0.145, 0.62, Mat::PlateText, |q, up| v(q[0], q[1], up), Z);
        let wide = flat.p.iter().map(|p| p.x.abs()).fold(0.1, f64::max);
        let h = (size[1] * if many > 1.0 { 0.78 / many } else { 0.60 }).min(size[0] * 0.46 / wide);
        let y = size[1] * (0.5 - (k as f64 + 0.5) / many) * 0.90;
        g.add(flat.moved(|p| v(p.x * h, p.y * h + y, 0.0066 + p.z * 0.0012)).metred());
    }
    for x in [-0.42, 0.42] {
        let bolt = lathe(&[(0.0, 0.006), (0.002, 0.005), (0.0025, 0.0005)], 8, Mat::Steel)
            .moved(|p| v(p.z + size[0] * x * 0.95, p.y + size[1] * 0.36, p.x + 0.0068))
            .flipped();
        g.add(bolt.shaded(40.0));
    }
    g.turned(rot).at(at)
}

/// Where a number plate touches the body with nothing of the body in front of
/// it, and how deep the block behind it has to be.
pub(crate) fn on_the_body(
    body: &crate::master::Master,
    at: [f64; 3],
    rot: [f64; 3],
    size: [f64; 2],
) -> ([f64; 3], f64) {
    let [ex, ey, ez] = [X, Y, Z].map(|e| turned(e, rot));
    let from = if ez.z >= 0.0 { Side::F } else { Side::R };
    let at = V::of(at);
    let (mut near, mut far) = (f64::MIN, f64::MAX);
    for i in 0..=10 {
        for j in 0..=4 {
            let (x, y) = (f64::from(i) / 10.0 - 0.5, f64::from(j) / 4.0 - 0.5);
            let p = at + ex * (x * (size[0] + 0.02)) + ey * (y * (size[1] + 0.02));
            let d = (body.seen(from, p.x, p.y).0 - p).dot(ez);
            if d.abs() < 0.25 {
                (near, far) = (near.max(d), far.min(d));
            }
        }
    }
    if near < far {
        return ([at.x, at.y, at.z], 0.0);
    }
    let q = at + ez * (near + 0.0055);
    ([q.x, q.y, q.z], (near - far + 0.004).min(0.09))
}

/// The underside: it fills the body's lower edge, dips to `y` within, and
/// leaves the wheel wells open. `ends` are where its flat part starts and
/// stops, `x` its half width. With fins at the rear if wanted.
pub(crate) fn floor(
    body: &crate::master::Master,
    y: f64,
    ends: [f64; 2],
    x: f64,
    wells: &[(f64, f64, f64)],
    fins: usize,
) -> Geo {
    let brim = body.brim();
    if brim.p.len() < 8 {
        return Geo::default();
    }
    // Four sides: across the front, along the side, across the rear, and
    // the middle.
    let turn = |front: bool| -> f64 {
        let end = if front { brim.p[0].z } else { brim.p[brim.p.len() - 1].z };
        brim.p
            .iter()
            .zip(&brim.at)
            .map(|(p, s)| (*s, p.x - 0.75 * (p.z - end).abs()))
            .fold((0.0, f64::MIN), |a, b| if b.1 > a.1 { b } else { a })
            .0
    };
    let (f, r) = (turn(true), turn(false));
    let (front, side) = (brim.part(0.0, f), brim.part(f, r));
    let rear = brim.part(r, brim.length());
    let (nu, nv) = (16, ((side.length() / 0.055) as usize).clamp(24, 90));
    let place = |i: usize, j: usize| -> V {
        let (u, w) = (i as f64 / nu as f64, j as f64 / nv as f64);
        let (a, b) = (front.get(u), rear.get(1.0 - u));
        let (s, m) = (side.get(w), front.p[0].lerp(rear.p[rear.p.len() - 1], w));
        let q = a * (1.0 - w) + b * w + s * u + m * (1.0 - u)
            - (front.get(0.0) * ((1.0 - u) * (1.0 - w))
                + front.get(1.0) * (u * (1.0 - w))
                + rear.get(1.0) * ((1.0 - u) * w)
                + rear.get(0.0) * (u * w));
        // Away from the edge it lies at its own height.
        let edge = (side.nearest(q).1).min(front.nearest(q).1).min(rear.nearest(q).1);
        let t = smooth(0.0, 0.09, edge);
        // Up again at the ends, as a diffuser does.
        let run = smooth(0.0, 0.45, q.z - ends[1]).min(smooth(0.0, 0.25, ends[0] - q.z));
        let own = if q.x.abs() < x { mix(q.y.max(y), y, run) } else { y };
        // Its border stands up behind the panels' lower edges.
        let (x, z) = if edge < 1e-4 {
            let c = v(0.0, 0.0, (q.z).clamp(ends[1] + 0.3, ends[0] - 0.3));
            let to = (c - v(q.x, 0.0, q.z)).unit();
            (q.x + to.x * 0.020, q.z + to.z * 0.020)
        } else {
            (q.x, q.z)
        };
        let y = if edge < 1e-4 { q.y + 0.045 } else { mix(q.y + 0.004, own, t) };
        v(if i == 0 { 0.0 } else { x }, y, z)
    };
    let mut g = Geo::default();
    let sheet = grid(nu, nv, Mat::Dark, place);
    let mut kept = sheet.clone();
    kept.q.clear();
    kept.m.clear();
    let mut open: HashMap<u32, usize> = HashMap::new();
    for (q, m) in sheet.q.iter().zip(&sheet.m) {
        let c = q.iter().fold(V::default(), |a, i| a + sheet.p[*i as usize]) * 0.25;
        let well = wells.iter().position(|w| (c.z - w.0).abs() < w.1 + 0.010 && c.x > w.2);
        if let Some(well) = well {
            open.extend(q.iter().map(|i| (*i, well)));
        } else {
            kept.quad(*q, *m);
        }
    }
    // The opening's edge lies on the well's walls.
    for (i, well) in &open {
        let (w, p) = (wells[*well], &mut kept.p[*i as usize]);
        let end = w.0 + (w.1 + 0.008).copysign(p.z - w.0);
        if (p.z - end).abs() < (p.x - w.2).abs() {
            p.z = end;
        } else if p.x > 0.0 {
            p.x = w.2;
        }
    }
    if kept.q.is_empty() {
        return g;
    }
    // Looks down.
    let down: f64 = kept.q.iter().map(|q| kept.face_normal(*q).y).sum();
    g.add(if down < 0.0 { kept } else { kept.flipped() }.both());
    // Ribs along it, and a cover plate with its bolts.
    for rib in [0.16, 0.30, 0.42] {
        let (a, b) = (ends[0] - 0.55, ends[1] + 0.75);
        if a - b > 0.6 {
            g.add(
                rbox([0.022, 0.010, a - b], 0.003, Mat::Dark)
                    .at(v(rib, y - 0.003, (a + b) / 2.0))
                    .both(),
            );
        }
    }
    let mut g = g.shaded(30.0);
    for k in 0..fins {
        let t = if fins > 1 { k as f64 / (fins - 1) as f64 * 2.0 - 1.0 } else { 0.0 };
        g.add(boxed(
            v(t * x * 0.55, y + 0.05, ends[1] + 0.16),
            [0.008, 0.12, 0.34],
            0.003,
            [0.0; 3],
            [1.0, 1.0],
            Mat::Carbon,
        ));
    }
    g
}

/// How far in a wheel well goes.
pub(crate) fn well_wall(a: &crate::spec::Axle) -> f64 {
    let wall = a.x - a.w * if a.dual { 1.45 } else { 0.62 } - 0.05;
    let (s, c) = a.lock.to_radians().sin_cos();
    let turned = a.x - a.r * s - a.w * c / 2.0 - 0.018;
    wall.min(if a.lock > 0.0 { turned } else { wall }).max(0.25)
}

/// The inside of a wheel arch, from the body's skin inwards, with the
/// suspension that is seen in it. Left side.
pub(crate) fn well(shop: &Shop, a: &crate::spec::Axle, floor: f64) -> Result<Geo, String> {
    let body = shop.master(None)?;
    let (cy, r) = (a.r + a.arch_up, a.arch + 0.010);
    let inner = well_wall(a);
    // From the floor in front straight up, over the top, and down to the
    // floor behind.
    let e = 2.0 / a.square.max(0.5);
    let n = 30;
    let at = |i: usize| -> (f64, f64) {
        let bend = |x: f64| x.signum() * x.abs().powf(e);
        if floor > cy {
            // The floor of a lifted vehicle lies above the hub: only the
            // upper part of the arch is left.
            let from = ((floor + 0.002 - cy) / r).min(0.9).powf(1.0 / e).asin();
            let (s, c) = mix(from, std::f64::consts::PI - from, i as f64 / n as f64).sin_cos();
            return (a.z + r * bend(c), cy + r * bend(s));
        }
        if i < 4 {
            return (a.z + r, mix(floor + 0.002, cy, i as f64 / 4.0));
        }
        if i > n - 4 {
            return (a.z - r, mix(floor + 0.002, cy, (n - i) as f64 / 4.0));
        }
        let (s, c) = ((i - 4) as f64 / (n - 8) as f64 * std::f64::consts::PI).sin_cos();
        (a.z + r * bend(c), cy + r * bend(s.max(0.0)))
    };
    // Nowhere through a skin that is lower than the arch, nor through the
    // backing of its shut lines; but over the tyre wherever the skin is.
    let tyre = |z: f64| a.r + (a.r * a.r - (z - a.z).powi(2)).max(0.0).sqrt() + 0.012;
    let under = |p: V| {
        let mut low = p.y;
        for dx in [-0.03, 0.0, 0.03] {
            let (q, k) = body.seen(Side::T, p.x + dx, p.z);
            if k.y > 0.25 {
                low = low.min((q.y - 0.032).max(tyre(p.z).min(q.y - 0.007)));
            }
        }
        v(p.x, low, p.z)
    };
    let mut g = Geo::default();
    let place = |i: usize, j: usize| {
        let (z, y) = at(i);
        // From behind the skin's rolled edge.
        let (p, k) = body.seen(Side::S, z, y.max(floor + 0.03));
        let lip = p - k * 0.024;
        let t = j as f64 / 8.0;
        let q = v(
            mix(lip.x, inner, t),
            mix(lip.y.min(y), y, (t * 4.0).min(1.0)),
            mix(lip.z, z, (t * 4.0).min(1.0)),
        );
        if j == 0 { q } else { under(q) }
    };
    let shell = grid(n, 8, Mat::Dark, place);
    // Both its sides are seen: from the wheel and from below. They meet at
    // the edges, so that nobody looks in between.
    let other = grid(n, 8, Mat::Dark, |i, j| {
        let p = place(i, j);
        if i == 0 || i == n || j == 0 {
            return p;
        }
        let k = 1.0 + 0.003 / r;
        v(p.x, if p.y > cy { cy + (p.y - cy) * k } else { p.y }, a.z + (p.z - a.z) * k)
    });
    let hollow = shell.face_normal(shell.q[shell.q.len() / 2]).y < 0.0;
    let (shell, other) = if hollow { (shell, other.flipped()) } else { (shell.flipped(), other) };
    g.add(other);
    g.add(shell);
    let wall = grid(n, 3, Mat::Dark, |i, j| {
        let (z, y) = at(i);
        let k = j as f64 / 3.0;
        under(v(inner, mix(y, floor, k), mix(z, a.z, k * 0.6)))
    });
    let wall = wall.facing(X);
    g.add(wall.clone().flipped().moved(|p| p - X * 0.003));
    g.add(wall);
    let mut g = g.shaded(30.0);
    if a.beam {
        return Ok(g);
    }
    // A lower arm, a rod, and a damper inside its spring.
    let hub = v(a.x - a.w * 0.52, a.r, a.z);
    let foot = v((inner - 0.10).max(0.18), floor + 0.05, a.z);
    for dz in [-0.13, 0.13] {
        let p = [
            foot + v(0.0, 0.0, dz * 1.5),
            foot.lerp(hub, 0.55) + v(0.0, -0.05, dz * 0.7),
            hub + v(0.0, -0.11, 0.0),
        ];
        g.add(tube(&spline(&p, &[], false, 4), 0.014, 8, Mat::Steel).shaded(50.0));
    }
    // Beside the tyre, at full lock too: the wheel turns about its middle.
    let (ring, wire) = (0.036, 0.0055);
    let beside = a.w * 0.5 + 0.005 + ring + wire;
    let front = a.z > 0.0;
    let beside = if front { beside / 34.0f64.to_radians().cos() } else { beside };
    let (x, z) = (a.x - beside, if front { a.z } else { a.z - 0.03 });
    let top = v((inner + 0.02).min(x), (cy + r * 0.86).min(cy + r - 0.03), z);
    // The spring has to find room below a low skin as well.
    let top = [-0.05, 0.05]
        .iter()
        .fold(top, |t, dx| v(t.x, t.y.min(under(t + X * *dx + Y * 0.03).y - 0.03), t.z));
    let low = v((hub.x - 0.02).min(x + (x - top.x) * 1.5), hub.y - 0.07, z);
    let along = (top - low).unit();
    let put = |t: f64| low.lerp(top, t);
    g.add(tube(&[low - X * 0.012, v(hub.x, low.y, low.z)], 0.019, 10, Mat::Steel).shaded(50.0));
    g.add(tube(&[put(0.0), put(0.5)], 0.022, 12, Mat::Dark).shaded(50.0));
    g.add(tube(&[put(0.45), put(1.0)], 0.009, 10, Mat::Chrome).shaded(50.0));
    let (u, w) = {
        let u = along.cross(Z).unit();
        (u, along.cross(u))
    };
    let turns = 5.5;
    let steps = 66;
    let coil: Vec<V> = (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let (s, c) = (t * turns * std::f64::consts::TAU).sin_cos();
            put(mix(0.38, 0.97, t)) + u * (c * ring) + w * (s * ring)
        })
        .collect();
    g.add(tube(&coil, wire, 6, Mat::Caliper).shaded(60.0));
    Ok(g)
}
