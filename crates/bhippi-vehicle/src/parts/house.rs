//! Deckhouses, bridges, cabins: walls round a plan, storeys, rows of
//! windows and doors, a roof and the railing round it.

use super::deck;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::{self, Geo};
use crate::spec::{House, Row};

type Mats<'a> = &'a dyn Fn(&str) -> Result<Mat, String>;

/// The corners with every wall moved out by `shift` of the way it looks, and
/// the points of the round ones.
fn outline(corners: &[[f64; 3]], shift: &dyn Fn([f64; 2]) -> f64) -> Vec<V> {
    let n = corners.len();
    let edge = |i: usize| -> ([f64; 2], [f64; 2]) {
        let (a, b) = (corners[i % n], corners[(i + 1) % n]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dz * dz).sqrt().max(1e-9);
        // It runs from the front round the left side to the rear: outwards
        // is to the left of the way.
        ([dx / l, dz / l], [-dz / l, dx / l])
    };
    // Where two moved walls meet, and by how much the way turns there.
    let moved: Vec<([f64; 2], f64)> = (0..n)
        .map(|i| {
            let (c, (d0, n0), (d1, n1)) = (corners[i], edge(i + n - 1), edge(i));
            let (s0, s1) = (shift(n0), shift(n1));
            let cross = d0[0] * d1[1] - d0[1] * d1[0];
            let a = [c[0] + n0[0] * s0, c[1] + n0[1] * s0];
            if cross.abs() < 1e-6 {
                return (a, 0.0);
            }
            let b = [c[0] + n1[0] * s1, c[1] + n1[1] * s1];
            let t = ((b[0] - a[0]) * d1[1] - (b[1] - a[1]) * d1[0]) / cross;
            let turn = cross.atan2(d0[0] * d1[0] + d0[1] * d1[1]);
            ([a[0] + d0[0] * t, a[1] + d0[1] * t], turn)
        })
        .collect();
    let long = |i: usize| -> f64 {
        let (a, b) = (moved[i % n].0, moved[(i + 1) % n].0);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    let mut out = Vec::new();
    for (i, c) in corners.iter().enumerate() {
        let (p, turn) = moved[i];
        if c[2] <= 0.0 || turn == 0.0 {
            out.push(v(p[0], 0.0, p[1]));
            continue;
        }
        // The round touches both walls; on a short one two of them have room.
        let half = (turn.abs() / 2.0).tan().max(1e-3);
        let r = c[2].min(long(i + n - 1).min(long(i)) * 0.45 / half);
        let d0 = edge(i + n - 1).0;
        let a = [p[0] - d0[0] * r * half, p[1] - d0[1] * r * half];
        let side = turn.signum();
        let mid = [a[0] - d0[1] * r * side, a[1] + d0[0] * r * side];
        // As many points whatever the storey, so that walls join up.
        let steps = ((turn.abs() / 0.27).ceil() as usize).max(2);
        for k in 0..=steps {
            let f = turn * k as f64 / steps as f64;
            let (s, co) = f.sin_cos();
            let r = [a[0] - mid[0], a[1] - mid[1]];
            out.push(v(mid[0] + r[0] * co - r[1] * s, 0.0, mid[1] + r[0] * s + r[1] * co));
        }
    }
    out
}

/// The whole way round, from the settings' left half or all of it.
fn corners(s: &House) -> Result<Vec<[f64; 3]>, String> {
    let half: Vec<[f64; 3]> = (s.plan.iter())
        .map(|p| match p.as_slice() {
            [x, z] => Ok([*x, *z, 0.0]),
            [x, z, r] => Ok([*x, *z, *r]),
            _ => Err("a corner of a house is [x, z] or [x, z, radius]".to_string()),
        })
        .collect::<Result<_, _>>()?;
    let mut all = half.clone();
    if !s.whole {
        all.extend(half.iter().rev().filter(|c| c[0].abs() > 1e-6).map(|c| [-c[0], c[1], c[2]]));
        // Points on the middle that only cut a straight wall go.
        let n = all.len();
        let keep: Vec<bool> = (0..n)
            .map(|i| {
                let (a, b, c) = (all[(i + n - 1) % n], all[i], all[(i + 1) % n]);
                let k = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
                k.abs() > 1e-9
            })
            .collect();
        let mut k = keep.iter();
        all.retain(|_| *k.next().unwrap_or(&true));
    }
    if all.len() < 3 {
        return Err("a house needs a plan of three corners or more".into());
    }
    // Front, left side, rear: the way round that `outline` counts on.
    let area: f64 = (0..all.len())
        .map(|i| {
            let (a, b) = (all[i], all[(i + 1) % all.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area > 0.0 {
        all.reverse();
    }
    Ok(all)
}

/// A straight piece of wall, from its lower left corner as seen from
/// outside.
struct Wall {
    at: V,
    along: V,
    up: V,
    out: V,
    long: f64,
    /// How far its upper corners lie along it past the lower ones: walls that
    /// lean out are wider at the top.
    skew: [f64; 2],
}

/// A window in a frame that stands on the wall: x along it, y up, z out.
fn window(r: &Row, m: Mat, frame: Mat) -> Geo {
    let (w, h, f) = (r.w / 2.0, r.h / 2.0, r.frame);
    let round = if r.round { w.min(h) } else { r.r.min(w.min(h)) };
    let ring = |grow: f64, z: f64| -> Vec<V> {
        let (w, h, k) = (w + grow, h + grow, (round + grow).max(0.0));
        if round <= 0.001 {
            return [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| v(x * w, y * h, z))
                .to_vec();
        }
        let per = if r.round { 4 } else { 3 };
        (0..4)
            .flat_map(|q| {
                let (cx, cy) =
                    ([-1.0, 1.0, 1.0, -1.0][q] * (w - k), [-1.0, -1.0, 1.0, 1.0][q] * (h - k));
                (0..=per).filter(move |i| !(r.round && *i == per)).map(move |i| {
                    let a =
                        (180.0 + 90.0 * (q as f64 + f64::from(i) / f64::from(per))).to_radians();
                    v(cx + k * a.cos(), cy + k * a.sin(), z)
                })
            })
            .collect()
    };
    let deep = r.deep.max(0.004);
    let mut g = Geo::default();
    if f > 0.0 {
        let rings = [ring(f, 0.0), ring(f, deep), ring(0.0, deep), ring(0.0, 0.004)];
        // Out, across the front and in again: one sheet.
        let outer = mesh::loft(&rings, [false; 2], frame);
        g.add(outer.facing_first(v(0.0, -1.0, 0.0)).shaded(35.0));
    }
    g.add(mesh::cap_of(&ring(0.0, 0.0045), m).facing(Z).shaded(35.0));
    g
}

/// A steel door with rounded corners, a frame, handle and hinges.
fn door(w: f64, h: f64, m: Mat) -> Geo {
    let shape = Row { w, h, r: 0.12, frame: 0.05, deep: 0.03, ..Row::default() };
    let mut g = window(&shape, m, m);
    let leaf = Row { w: w - 0.03, h: h - 0.03, r: 0.11, frame: 0.0, ..Row::default() };
    g.add(window(&leaf, m, m).at(v(0.0, 0.0, 0.016)));
    let bit = |size: [f64; 3], m: Mat, at: V| mesh::rbox(size, 0.006, m).shaded(50.0).at(at);
    g.add(bit([0.03, 0.22, 0.05], Mat::Steel, v(w * 0.34, 0.0, 0.045)));
    for y in [-0.33, 0.33] {
        g.add(bit([0.10, 0.06, 0.03], m, v(-w * 0.5, h * y, 0.04)));
    }
    if h > 1.6 {
        let port = Row { w: 0.26, h: 0.26, round: true, frame: 0.03, deep: 0.02, ..Row::default() };
        g.add(window(&port, Mat::Privacy, Mat::Steel).at(v(0.0, h * 0.27, 0.02)));
    }
    g
}

/// The house, and by itself what is indoors: linings, floors and ceilings of
/// rooms one can look into.
pub(crate) fn house(s: &House, mat: Mats<'_>) -> Result<(Geo, Geo), String> {
    let c = corners(s)?;
    let mut g = Geo::default();
    let mut rooms = Geo::default();
    // Things that are there many times share their place in the unwrap.
    let mut known: Vec<Option<u32>> = vec![None; s.rows.len()];
    let levels = s.levels.max(1);
    if levels > 40 {
        return Err("a house of more than 40 storeys".into());
    }
    for level in 0..levels {
        let last = level + 1 == levels;
        let one = storey(s, &c, level, last, [&mut g, &mut rooms], &mut known, mat)?;
        g.add(one);
    }
    let put = |g: Geo| g.turned(s.rot).at(V::of(s.at));
    Ok((put(g), put(rooms)))
}

fn storey(
    s: &House,
    c: &[[f64; 3]],
    level: usize,
    top_one: bool,
    [out, rooms]: [&mut Geo; 2],
    known: &mut [Option<u32>],
    mat: Mats<'_>,
) -> Result<Geo, String> {
    let share = |n: [f64; 2], by: [f64; 3]| {
        let (x, z) = (n[0] * n[0], n[1] * n[1]);
        x * by[1] + z * if n[1] > 0.0 { by[0] } else { by[2] }
    };
    let high = s.over[1].max(0.01);
    let floor = level as f64 * (s.h + high);
    let step = move |n: [f64; 2]| -share(n, s.back) * level as f64;
    let lean = move |n: [f64; 2]| step(n) - share(n, s.lean);
    let base: Vec<V> = outline(c, &step).iter().map(|p| *p + Y * floor).collect();
    let top: Vec<V> = outline(c, &lean).iter().map(|p| *p + Y * (floor + s.h)).collect();
    if base.len() != top.len() {
        return Err("a house leans in so far that its corners meet".into());
    }
    let n = base.len();
    let mid = {
        let m = base.iter().fold(V::default(), |a, p| a + *p) * (1.0 / n as f64);
        m + Y * (s.h / 2.0)
    };
    let m = mat(&s.m)?;
    let mut g = Geo::default();
    // Straight pieces of wall for windows and doors.
    let walls: Vec<Wall> = (0..n)
        .filter_map(|i| {
            // Seen from outside the wall runs to the right.
            let (a, b) = (base[i], base[(i + 1) % n]);
            let (c, d) = (top[i], top[(i + 1) % n]);
            let long = (b - a).len();
            if long < 0.2 {
                return None;
            }
            let along = (b - a) * (1.0 / long);
            let up = (c + d) * 0.5 - (a + b) * 0.5;
            let up = (up - along * up.dot(along)).unit();
            let skew = [(c - a).dot(along), (d - b).dot(along)];
            Some(Wall { at: a, along, up, out: along.cross(up).unit(), long, skew })
        })
        .collect();
    let faces = |on: &str, w: &Wall| -> bool {
        on.is_empty()
            || on.split_whitespace().any(|o| match o {
                "front" => w.out.z > 0.5,
                "rear" => w.out.z < -0.5,
                // A slanted wall between the two belongs to the front.
                "side" => w.out.x.abs() > 0.6 && w.out.z.abs() <= 0.5,
                "left" => w.out.x > 0.6,
                "right" => w.out.x < -0.6,
                _ => false,
            })
    };
    // Openings one can look through: from, to along each wall, and heights.
    type Hole<'a> = ([f64; 2], [f64; 2], &'a Row);
    let mut open: Vec<Vec<Hole<'_>>> = walls.iter().map(|_| Vec::new()).collect();
    for (r, known) in s.rows.iter().zip(known) {
        let first = r.levels.first().copied().unwrap_or(0);
        let last = r.levels.get(1).copied().unwrap_or(if r.levels.is_empty() { 99 } else { first });
        if level < first || level > last {
            continue;
        }
        let hole = r.m == "none";
        let pane = if hole { Mat::Dark } else { mat(&r.m)? };
        let one = window(r, pane, mat(&r.fm)?);
        // At night not every room has its light on.
        let off = if pane == Mat::Window { r.dark } else { 0.0 };
        let unlit = window(r, Mat::Gloss, mat(&r.fm)?);
        // Places of their own, each on the wall it is nearest to.
        let mut own: Vec<Vec<f64>> = vec![Vec::new(); walls.len()];
        for p in &r.at {
            let q = v(p[0], floor, p[1]);
            let along = |w: &Wall| (q - w.at).dot(w.along);
            let far = |w: &Wall| (w.at + w.along * along(w).clamp(0.0, w.long) - q).len();
            let near = (0..walls.len())
                .filter(|i| faces(&r.on, &walls[*i]) && walls[*i].long > r.w + 0.1)
                .min_by(|a, b| far(&walls[*a]).total_cmp(&far(&walls[*b])))
                .ok_or_else(|| format!("no wall takes a window {} wide at {p:?}", r.w))?;
            // Within the wall at its upper edge too, where it may be narrower.
            let (w, room) = (&walls[near], r.w / 2.0 + 0.05);
            let up = ((r.y + r.h / 2.0 + r.frame) / s.h).clamp(0.0, 1.0);
            let ends = [w.skew[0].max(0.0) * up + room, w.long + w.skew[1].min(0.0) * up - room];
            own[near].push(along(w).clamp(ends[0], ends[1].max(ends[0])));
        }
        for ((w, holes), own) in
            walls.iter().zip(&mut open).zip(own).filter(|((w, _), _)| faces(&r.on, w))
        {
            // A wall that leans in is narrower where its windows end.
            let up = ((r.y + r.h / 2.0 + r.frame) / s.h).clamp(0.0, 1.0);
            let ends = [w.skew[0].max(0.0) * up, w.long + w.skew[1].min(0.0) * up];
            let from = (r.from.max(0.0) * w.long).max(ends[0]);
            let to = (r.to.min(1.0) * w.long).min(ends[1]);
            let step = r.step.max(r.w + 2.0 * r.frame);
            let count = ((to - from - r.w - 2.0 * r.margin) / step + 1.0 + 1e-6).floor().max(0.0);
            let places = if r.at.is_empty() {
                let mid = (from + to) / 2.0;
                (0..count as usize).map(|k| mid + (k as f64 - (count - 1.0) / 2.0) * step).collect()
            } else {
                own
            };
            for x in places {
                if r.open || hole {
                    let (a, b) =
                        ([x - r.w / 2.0, x + r.w / 2.0], [r.y - r.h / 2.0, r.y + r.h / 2.0]);
                    holes.push((a, b, r));
                    continue;
                }
                let at = w.at + w.along * x + w.up * r.y;
                let chance = (at.dot(v(12.9898, 78.233, 37.719)).sin() * 43758.5453).fract().abs();
                let room = if count > 5.5 && chance < off { &unlit } else { &one };
                let put = room.clone().framed(at, [w.along, w.up, w.out]);
                match known {
                    Some(at) => out.add_alike(put, *at),
                    None => {
                        *known = Some(out.islands());
                        out.add(put);
                    }
                }
            }
        }
    }
    for d in s.doors.iter().filter(|d| d.get(4).map_or(0, |l| *l as usize) == level) {
        let get = |i: usize, other: f64| d.get(i).copied().unwrap_or(other);
        let (q, wide, tall) = (v(get(0, 0.0), floor, get(1, 0.0)), get(2, 0.8), get(3, 1.95));
        let near = walls.iter().min_by(|a, b| {
            let far = |w: &Wall| {
                let t = (q - w.at).dot(w.along).clamp(0.0, w.long);
                (w.at + w.along * t - q).len()
            };
            far(a).total_cmp(&far(b))
        });
        let Some(w) = near else { continue };
        let room = wide * 0.6;
        let t = (q - w.at).dot(w.along).clamp(room, (w.long - room).max(room));
        let at = w.at + w.along * t + w.up * (tall / 2.0 + 0.18);
        g.add(door(wide, tall, mat(&s.door_m)?).framed(at, [w.along, w.up, w.out]));
    }
    // The walls: whole, or built up of pieces where they are open. In quads
    // small enough to be shaded by what stands before them.
    let cut: Vec<bool> = (0..n)
        .map(|i| {
            let a = base[i];
            walls.iter().zip(&open).any(|(w, o)| !o.is_empty() && (w.at - a).len() < 1e-9)
        })
        .collect();
    let mut parts: Vec<(usize, f64)> = Vec::new();
    for i in 0..n {
        let k = pieces((base[(i + 1) % n] - base[i]).len());
        parts.extend((0..k).map(|j| (i, j as f64 / k as f64)));
    }
    let round = parts.len();
    let on = |ring: &[V], i: usize| {
        let (i, t) = parts[i % round];
        ring[i].lerp(ring[(i + 1) % n], t)
    };
    let high_n = pieces(s.h);
    let whole = |m: Mat, thick: f64| {
        mesh::grid(round, high_n, m, |i, j| {
            let p = on(&base, i).lerp(on(&top, i), j as f64 / high_n as f64);
            let d = v(mid.x - p.x, 0.0, mid.z - p.z);
            p + d * (thick / d.len().max(1e-6))
        })
        .facing_out(mid)
    };
    let mut skin = whole(m, 0.0);
    skin.keep(|i| !cut[parts[i % round].0]);
    if !skin.q.is_empty() {
        g.add(skin.shaded(25.0));
    }
    if s.base && level == 0 {
        g.add(flat(&base, m).facing(-Y).shaded(25.0));
    }
    if cut.contains(&true) {
        let lining = mat(if s.lining.is_empty() { &s.m } else { &s.lining })?;
        for (w, holes) in walls.iter().zip(&open).filter(|(_, o)| !o.is_empty()) {
            let (wall, inner) = pierced(w, s.h, holes, [m, lining], s.thick, mat)?;
            g.add(wall);
            rooms.add(inner);
        }
        let mut lined = whole(lining, s.thick);
        lined.keep(|i| !cut[parts[i % round].0]);
        if !lined.q.is_empty() {
            rooms.add(lined.flipped().shaded(25.0));
        }
        // An open wall's lining stands square to it, a plain one's lies towards
        // the middle: in long rooms the two end apart, and one saw through.
        let of = |k: usize| {
            let on = |w: &&Wall| (w.at - base[k]).len() < 1e-9;
            walls.iter().find(on).filter(|_| cut[k])
        };
        for k in 0..n {
            // The corner between two pieces of wall.
            let (before, after) = (of((k + n - 1) % n), of(k));
            let apart = match (before, after) {
                (Some(a), Some(b)) => a.out.dot(b.along) > 1e-3,
                (a, b) => a.is_some() || b.is_some(),
            };
            if !apart {
                continue;
            }
            let edge = |w: Option<&Wall>, p: V| match w {
                Some(w) => p - w.out * s.thick,
                None => {
                    let d = v(mid.x - p.x, 0.0, mid.z - p.z);
                    p + d * (s.thick / d.len().max(1e-6))
                }
            };
            if (edge(before, base[k]) - edge(after, base[k])).len() < 1e-3 {
                continue;
            }
            let strip = mesh::grid(1, high_n, lining, |i, j| {
                let p = base[k].lerp(top[k], j as f64 / high_n as f64);
                edge(if i == 0 { before } else { after }, p)
            });
            let into = v(mid.x - base[k].x, 0.0, mid.z - base[k].z);
            rooms.add(strip.facing(into).shaded(25.0));
        }
        // Floor and ceiling end within the walls: what lies outside is lit.
        let within = |ring: &[V]| -> Vec<V> {
            let mid = ring.iter().fold(V::default(), |a, p| a + *p) * (1.0 / n as f64);
            ring.iter()
                .map(|p| {
                    let d = v(mid.x - p.x, 0.0, mid.z - p.z);
                    *p + d * (s.thick * 0.75 / d.len().max(1e-6))
                })
                .collect()
        };
        if s.floor != "none" {
            let under = flat(&within(&base), mat(&s.floor)?).facing(Y);
            rooms.add(under.shaded(25.0).at(Y * 0.012));
        }
        if s.roof != "open" {
            let over = if s.ceiling.is_empty() { lining } else { mat(&s.ceiling)? };
            rooms.add(flat(&within(&top), over).facing(-Y).shaded(25.0).at(Y * -0.02));
        }
    }
    // The roof: a slab that may stick out, its edge a little round.
    if s.roof == "none" || s.roof == "open" {
        return Ok(g);
    }
    let roof = mat(if s.roof.is_empty() { &s.m } else { &s.roof })?;
    let over = s.over[0];
    let e = s.edge.min(high * 0.45).max(0.002);
    let ring = |grow: f64, y: f64| -> Vec<V> {
        outline(c, &|k| lean(k) + grow).iter().map(|p| *p + Y * (floor + s.h + y)).collect()
    };
    let rings = [ring(over, 0.0), ring(over, high - e), ring(over - e, high)];
    if rings.iter().any(|r| r.len() != n) {
        return Err("the roof's edge is too large for this house".into());
    }
    let slab = mesh::grid(round, 2, m, |i, j| on(&rings[j], i));
    g.add(slab.facing_out(mid + Y * (s.h / 2.0)).shaded(50.0));
    g.add(flat(&rings[2], roof).facing(Y).shaded(25.0));
    if over > 0.02 {
        // What sticks out is seen from below.
        let wide = pieces(over);
        let under = mesh::grid(round, wide, m, |i, j| {
            on(&top, i).lerp(on(&rings[0], i), j as f64 / wide as f64)
        });
        g.add(under.facing(-Y).shaded(25.0));
    }
    if s.rail > 0.0 && (top_one || s.back.iter().any(|b| *b > 0.6) || over > 0.6) {
        let mut p: Vec<[f64; 3]> =
            ring(over - 0.06, high).iter().map(|p| [p.x, p.y, p.z]).collect();
        p.push(p[0]);
        g.add(deck::rail(&p, true, [s.rail, 0.016, 1.6], 3, Y, mat(&s.rail_m)?)?);
    }
    Ok(g)
}

/// How many quads a length gets.
fn pieces(long: f64) -> usize {
    // Shade under a ledge needs points close by it.
    ((long / if long < 24.0 { 0.85 } else { 1.3 }).ceil() as usize).clamp(1, 60)
}

/// A flat place with quads fine enough to be shaded by what stands on it:
/// rows across it from front to rear.
fn flat(ring: &[V], m: Mat) -> Geo {
    let (ring, mut g) = tipped(ring, m);
    let (n, y) = (ring.len(), ring[0].y);
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            (a.x * b.z - b.x * a.z) / 2.0
        })
        .sum::<f64>()
        .abs();
    // The rows that go through a corner: the front edge itself, however it
    // leans, then straight across, then the rear edge.
    let end = |sign: f64| -> [V; 2] {
        let far = |i: &usize| (ring[*i].z + ring[(*i + 1) % n].z) * sign;
        let flat = |i: &usize| {
            let d = ring[(*i + 1) % n] - ring[*i];
            d.z.abs() <= d.x.abs() * LEAN + 1e-9
        };
        let i = (0..n).filter(flat).max_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0);
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if a.x < b.x { [a, b] } else { [b, a] }
    };
    let (front, rear) = (end(1.0), end(-1.0));
    let (from, to) = (front[0].z.min(front[1].z), rear[0].z.max(rear[1].z));
    let mut zs: Vec<f64> =
        ring.iter().map(|p| p.z).filter(|z| *z < from - 0.011 && *z > to + 0.011).collect();
    zs.sort_by(|a, b| b.total_cmp(a));
    zs.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let mut keys = vec![front];
    keys.extend(zs.iter().filter_map(|z| {
        let on = crossings(&ring, *z);
        Some([v(on.first()?[0], y, *z), v(on.last()?[1], y, *z)])
    }));
    keys.push(rear);
    let quad = |a: &[V; 2], b: &[V; 2]| {
        let c = [a[0], a[1], b[1], b[0]];
        (0..4).map(|i| (c[i].x * c[(i + 1) % 4].z - c[(i + 1) % 4].x * c[i].z) / 2.0).sum::<f64>()
    };
    let bands: Vec<f64> = keys.windows(2).map(|w| quad(&w[0], &w[1])).collect();
    let even = bands.iter().all(|b| b.abs() < 1e-9 || b.signum() == bands[0].signum());
    let whole = even && (bands.iter().sum::<f64>().abs() - area).abs() < area * 0.004;
    if !whole {
        g.add(strips(&ring, m));
        return g;
    }
    let mut at: Vec<[V; 2]> = Vec::new();
    for w in keys.windows(2) {
        let long = [0, 1].map(|k| (w[1][k].z - w[0][k].z).abs());
        let k = pieces(long[0].max(long[1]));
        at.extend((0..k).map(|i| [0, 1].map(|s| w[0][s].lerp(w[1][s], i as f64 / k as f64))));
    }
    at.push(rear);
    let most = at.iter().map(|r| r[1].x - r[0].x).fold(0.0f64, f64::max);
    let n = pieces(most).max(2);
    g.add(mesh::grid(n, at.len() - 1, m, |i, j| at[j][0].lerp(at[j][1], i as f64 / n as f64)));
    g
}

/// So much an edge may run to the rear, for each metre across, and still be
/// the first row of a flat place.
const LEAN: f64 = 0.35;

/// Where the place lies at one z, from left to right: one stretch, or several
/// where it turns back on itself.
fn crossings(ring: &[V], z: f64) -> Vec<[f64; 2]> {
    // A corner counts to the side before it and to the one behind it alike.
    let cut = |z: f64| -> Vec<f64> {
        let mut l: Vec<f64> = (0..ring.len())
            .filter_map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                ((a.z > z) != (b.z > z)).then(|| mix(a.x, b.x, (z - a.z) / (b.z - a.z)))
            })
            .collect();
        l.sort_by(f64::total_cmp);
        l
    };
    let mut all: Vec<[f64; 2]> =
        [z + 1e-6, z - 1e-6].iter().flat_map(|z| cut(*z).as_chunks::<2>().0.to_vec()).collect();
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<[f64; 2]> = Vec::new();
    for s in all {
        match out.last_mut() {
            Some(l) if s[0] <= l[1] + 1e-3 => l[1] = l[1].max(s[1]),
            _ => out.push(s),
        }
    }
    out
}

/// A place that turns back on itself: between two corners' rows it is one
/// stretch or several, and each is filled by itself.
fn strips(ring: &[V], m: Mat) -> Geo {
    let y = ring[0].y;
    let mut zs: Vec<f64> = ring.iter().map(|p| p.z).collect();
    zs.sort_by(f64::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let mut g = Geo::default();
    for w in zs.windows(2) {
        let e = (w[1] - w[0]) * 1e-3;
        let cut = |z: f64| -> Vec<f64> {
            let mut l: Vec<f64> = (0..ring.len())
                .filter_map(|i| {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    ((a.z > z) != (b.z > z)).then(|| mix(a.x, b.x, (z - a.z) / (b.z - a.z)))
                })
                .collect();
            l.sort_by(f64::total_cmp);
            l
        };
        let (a, b) = (cut(w[0] + e), cut(w[1] - e));
        for (p, q) in a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0) {
            let n = pieces((p[1] - p[0]).max(q[1] - q[0]));
            let k = pieces(w[1] - w[0]);
            g.add(mesh::grid(n, k, m, |i, j| {
                let (s, t) = (i as f64 / n as f64, j as f64 / k as f64);
                v(mix(mix(p[0], p[1], s), mix(q[0], q[1], s), t), y, mix(w[0], w[1], t))
            }));
        }
    }
    g
}

/// A front or a rear that comes to a point gets a tip of a hand's width, so
/// that the first row across has a length: the ring without the tips, and the
/// tips.
fn tipped(ring: &[V], m: Mat) -> (Vec<V>, Geo) {
    let (mut r, mut g) = (ring.to_vec(), Geo::default());
    for sign in [1.0, -1.0] {
        let n = r.len();
        let i = (0..n).max_by(|a, b| (r[*a].z * sign).total_cmp(&(r[*b].z * sign))).unwrap_or(0);
        let (a, p, b) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
        let flat = |q: V| (q.z - p.z).abs() <= (q.x - p.x).abs() * LEAN + 1e-9;
        // An edge across is there already, unless both of a wide point are.
        if flat(a) != flat(b)
            || (flat(a) && ((p.z - a.z).abs() < 0.011 || (p.z - b.z).abs() < 0.011))
        {
            continue;
        }
        let cut = |q: V| p.lerp(q, (0.07 / (q - p).len().max(1e-9)).min(0.4));
        let (ca, cb) = (cut(a), cut(b));
        let start = g.p.len() as u32;
        for q in [p, ca, (ca + cb) * 0.5, cb] {
            g.vert(q, [q.x, q.z], 0);
        }
        g.quad([start, start + 1, start + 2, start + 3], m);
        r.splice(i..=i, [ca, cb]);
    }
    (r, g)
}

/// A wall with openings: outer and inner side, the reveals, frames and glass.
fn pierced(
    w: &Wall,
    high: f64,
    holes: &[([f64; 2], [f64; 2], &Row)],
    [m, lining]: [Mat; 2],
    thick: f64,
    mat: Mats<'_>,
) -> Result<(Geo, Geo), String> {
    let sorted = |mut l: Vec<f64>| {
        l.sort_by(f64::total_cmp);
        l.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        l
    };
    let high = high / w.up.y.max(0.2);
    let more = |l: Vec<f64>| {
        let mut all = vec![l[0]];
        for w in l.windows(2) {
            let k = pieces(w[1] - w[0]);
            all.extend((1..=k).map(|i| mix(w[0], w[1], i as f64 / k as f64)));
        }
        all
    };
    let xs = more(sorted(holes.iter().flat_map(|h| h.0).chain([0.0, w.long]).collect()));
    let ys = more(sorted(holes.iter().flat_map(|h| h.1).chain([0.0, high]).collect()));
    // The ends follow the corners; the windows between them stay upright, and
    // above them the wall closes up to its upper edge.
    let lo = holes.iter().map(|h| h.0[0]).fold(w.long, f64::min).max(1e-6);
    let hi = holes.iter().map(|h| h.0[1]).fold(0.0, f64::max).min(w.long - 1e-6);
    let over = holes.iter().map(|h| h.1[1]).fold(0.0, f64::max).min(high - 1e-6);
    let at = |x: f64, y: f64, deep: f64| {
        let ends = |y: f64| [w.skew[0] * y / high, w.long + w.skew[1] * y / high];
        let within = |x: f64| {
            let top = ends(high);
            let shut = ((y - over) / (high - over)).clamp(0.0, 1.0);
            mix(x, top[0] + (top[1] - top[0]) * x / w.long, shut)
        };
        let x = if x < lo {
            mix(ends(y)[0], within(lo), x / lo)
        } else if x > hi {
            mix(within(hi), ends(y)[1], (x - hi) / (w.long - hi))
        } else {
            within(x)
        };
        w.at + w.along * x + w.up * y - w.out * deep
    };
    let free = |i: usize, j: usize| {
        let (x, y) = ((xs[i] + xs[i + 1]) / 2.0, (ys[j] + ys[j + 1]) / 2.0);
        holes.iter().any(|(a, b, _)| x > a[0] && x < a[1] && y > b[0] && y < b[1])
    };
    let wide = xs.len() - 1;
    let side = |deep: f64, m: Mat, d: V| {
        let mut side = mesh::grid(wide, ys.len() - 1, m, |i, j| at(xs[i], ys[j], deep));
        side.keep(|k| !free(k % wide, k / wide));
        side.facing(d).shaded(20.0)
    };
    let mut g = side(0.0, m, w.out);
    let inner = side(thick, lining, -w.out);
    for (a, b, r) in holes {
        let ring = |deep: f64, in_: f64| {
            let [x0, x1] = [a[0] + in_, a[1] - in_];
            let [y0, y1] = [b[0] + in_, b[1] - in_];
            vec![at(x0, y0, deep), at(x1, y0, deep), at(x1, y1, deep), at(x0, y1, deep)]
        };
        let below = -w.up;
        let reveal = mesh::loft(&[ring(0.0, 0.0), ring(thick, 0.0)], [false; 2], mat(&r.fm)?);
        g.add(reveal.facing_first(-below).shaded(20.0));
        if r.m == "none" {
            continue;
        }
        // A slim frame that holds the pane: its front, its inner side, its
        // back.
        let f = r.frame.max(0.02);
        let hold = [
            ring(thick * 0.30, 0.0),
            ring(thick * 0.30, f),
            ring(thick * 0.62, f),
            ring(thick * 0.62, 0.0),
        ];
        g.add(mesh::loft(&hold, [false; 2], mat(&r.fm)?).facing_first(w.out).shaded(20.0));
        let pane = mesh::cap_of(&ring(thick * 0.46, f * 0.5), mat(&r.m)?);
        g.add(pane.facing(w.out).shaded(20.0));
    }
    Ok((g, inner))
}
