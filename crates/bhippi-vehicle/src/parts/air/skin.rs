//! What lies in an aircraft's skin: panes, doors with their frames, the
//! rooms behind them, closed ends, lights, aerials and probes.

use std::f64::consts::{PI, TAU};

use super::foil::half;
use super::{rod, round_box, slab, stick};
use crate::air::{Aerial, Bay, Door, End, Light, Pane, Reveal, Stowed};
use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::panel::{End as Edge, Hole, Net};
use crate::parts::trim::{mat, outward};
use crate::shop::{Cloth, Drawn, Shop, quarters};

/// Which way an outline looks: the mean of the skin's own way.
fn facing(d: &Drawn, m: &Master) -> V {
    let n = 16;
    (0..n)
        .map(|k| m.snap(d.line.get(k as f64 / n as f64)).1)
        .fold(V::default(), |a, b| a + b)
        .unit()
}

/// The nearest of the ways a thing is drawn from.
fn straight(d: V) -> V {
    let a = [d.x.abs(), d.y.abs(), d.z.abs()];
    if a[0] >= a[1] && a[0] >= a[2] {
        X * d.x.signum()
    } else if a[1] >= a[2] {
        Y * d.y.signum()
    } else {
        Z * d.z.signum()
    }
}

/// A pane that fills an outline, `back` behind the skin, a little larger.
fn filled(d: &Drawn, m: &Master, back: f64, m_: Mat, grow: f64) -> Result<Geo, String> {
    let dir = straight(facing(d, m));
    let sides = quarters(d, m, dir)?;
    let c = Cloth::new(&sides, m);
    let far = |w: f64| ((w / 0.07).ceil() as usize).clamp(4, 40);
    let (nu, nv) = (far(c.size[0]), far(c.size[1]));
    let mid = c.at(0.5, 0.5).0;
    let least = c.size[0].min(c.size[1]).max(1e-6);
    let k = 1.0 + 2.0 * grow / least;
    let g = grid(nu, nv, m_, |i, j| {
        let (p, n) = c.at(i as f64 / nu as f64, j as f64 / nv as f64);
        let o = p - mid;
        mid + o * k - n * back
    });
    Ok(g.facing(dir).shaded(60.0))
}

pub(crate) fn pane(shop: &Shop, p: &Pane) -> Result<Geo, String> {
    let d = shop.line(&p.c)?;
    let m = shop.master(Some(&p.on))?;
    // Its corners are cut: under a border it reaches further out.
    let more = if p.frame.is_some() { 0.013 } else { 0.005 };
    let mut g = filled(d, m, p.back, mat(&p.m)?, more)?;
    if let Some(stuff) = &p.frame {
        // A smooth border over the edge of its opening, whose corners are cut.
        let rows =
            [(0.014, 0.0008), (-0.007, -0.0020), (-0.0150, 0.0015), (-0.0165, p.back + 0.003)];
        g.add(hem(d, m, &rows, 44, mat(stuff)?, 0).shaded(50.0));
    }
    if d.closed && d.line.length() > 1.5 {
        g.add(ring(d, m, p.back - 0.001, [0.014, 0.006], Mat::Rubber));
    }
    Ok(g)
}

/// A bar round an outline, behind the skin.
/// A border along a closed outline: rows of (metres outwards, metres below
/// the skin). Its row number `flat` looks out of the skin.
fn hem(d: &Drawn, m: &Master, rows: &[(f64, f64)], n: usize, stuff: Mat, flat: usize) -> Geo {
    let even = d.line.even(24);
    let mid = even[1..].iter().fold(V::default(), |a, q| a + *q) * (1.0 / 24.0);
    // Close steps round its corners, long ones between them.
    let round = d.line.length() / n as f64;
    let mut placed: Vec<(V, V)> = (d.line.stops(0.0004, round * 7.0, round * 0.5).iter())
        .map(|t| m.snap(d.line.get(*t)))
        .collect();
    placed.pop();
    let ways = inwards(&placed, mid);
    let rings: Vec<Vec<V>> = rows
        .iter()
        .map(|(out, deep)| {
            placed.iter().zip(&ways).map(|((q, n), into)| *q - *n * *deep - *into * *out).collect()
        })
        .collect();
    let g = loft(&rings, [false, false], stuff);
    if g.face_normal(g.q[flat * placed.len()]).dot(placed[0].1) < 0.0 { g.flipped() } else { g }
}

/// The way from each place of a closed outline to its inside, along the skin
/// and square to the line.
fn inwards(placed: &[(V, V)], mid: V) -> Vec<V> {
    let n = placed.len();
    let ways: Vec<V> = (0..n)
        .map(|k| {
            let along = placed[(k + 1) % n].0 - placed[(k + n - 1) % n].0;
            placed[k].1.cross(along).unit()
        })
        .collect();
    let to = |k: usize| (mid - placed[k].0).dot(ways[k]);
    let sum: f64 = (0..n).map(|k| to(k).signum()).sum();
    if sum < 0.0 { ways.iter().map(|w| *w * -1.0).collect() } else { ways }
}
pub(crate) fn reveal(shop: &Shop, r: &Reveal) -> Result<Geo, String> {
    let d = shop.line(&r.c)?;
    let m = shop.master(Some(&r.on))?;
    let stuff = mat(&r.m)?;
    let mut line = d.line.even(30);
    line.pop();
    let mid = line.iter().fold(V::default(), |a, q| a + *q) * (1.0 / line.len() as f64);
    let out = m.snap(mid).1;
    // A funnel, a flange over the edge of the wall, and back behind it.
    let rows = [
        (-0.0185, r.back + 0.003),
        (0.008, r.deep - 0.002),
        (0.021, r.deep + 0.008),
        (0.034, r.deep + 0.002),
    ];
    let frame = hem(d, m, &rows, 44, stuff, 2).flipped().shaded(50.0);
    let tall = line.iter().map(|q| (q.y - mid.y).abs()).fold(0.0, f64::max) + 0.006;
    let wide = line.iter().map(|q| (q.z - mid.z).abs()).fold(0.0, f64::max) + 0.006;
    let mut g = Geo::default();
    for (side, share) in r.shade.iter().enumerate() {
        let mut one = frame.clone();
        if *share > 0.0 {
            let low = tall * (1.0 - 2.0 * share);
            let sheet = |back: f64| {
                grid(2, 3, Mat::Tone1, |i, j| {
                    let up = mix(low, tall, j as f64 / 3.0);
                    let (q, n) = m.snap(mid + Z * (wide * (i as f64 - 1.0)) + Y * up);
                    q - n * (r.back + back)
                })
            };
            one.add(sheet(0.016).facing(out).shaded(40.0));
            one.add(sheet(0.021).facing(out * -1.0).shaded(40.0));
            let (q, n) = m.snap(mid + Y * low);
            one.add(slab(
                &round_box(wide * 1.7, 0.014, 0.004, 1),
                q - n * (r.back + 0.020),
                Z,
                Y,
                0.010,
                Mat::Tone1,
            ));
        }
        g.add(if side == 0 { one } else { one.mirrored() });
    }
    Ok(g)
}
fn ring(d: &Drawn, m: &Master, back: f64, size: [f64; 2], stuff: Mat) -> Geo {
    let line = &d.line;
    let mut p: Vec<V> = line.stops(0.0008, 0.09, 0.008).iter().map(|t| line.get(*t)).collect();
    p.pop();
    let placed: Vec<(V, V)> = p.iter().map(|q| m.snap(*q)).collect();
    let mid = p.iter().fold(V::default(), |a, q| a + *q) * (1.0 / p.len() as f64);
    let ways = inwards(&placed, mid);
    let path: Vec<V> = placed
        .iter()
        .zip(&ways)
        .map(|((q, n), into)| *q - *n * back + *into * (size[0] * 0.35))
        .collect();
    let ups: Vec<V> = placed.iter().map(|q| q.1).collect();
    outward(hoop(&path, &ups, &bar_section(size[0], size[1], size[1] * 0.4), stuff)).shaded(50.0)
}

/// A piece of the skin that opens: its own rolled edge, a pressed inner
/// skin, a window if it has one, hinges.
pub(crate) fn door(shop: &Shop, d: &Door) -> Result<Geo, String> {
    let l = &d.of;
    let c = shop.line(&l.n)?;
    let on = shop.master(Some(&d.on))?;
    let m = mat(&l.m)?;
    let inner = mat(&l.back)?;
    let dir = straight(facing(c, on));
    let sides = quarters(c, on, dir)?;
    let glass = match &l.pane {
        Some(_) => Some(shop.line(&format!("{}_w", l.n))?),
        None => None,
    };
    let panes: Vec<&Drawn> = (0..l.panes.len())
        .map(|k| shop.line(&format!("{}_w{k}", l.n)))
        .collect::<Result<_, _>>()?;
    let whole = !c.closed && l.hinge != "x";
    // One that lies in the middle is drawn as a half; its middle side is
    // the one along x 0.
    let ends: [Edge; 4] = std::array::from_fn(|k| {
        let middle = !c.closed && sides[k].p.iter().all(|p| p.x.abs() < 1e-6);
        if middle && whole { Edge::Middle } else { Edge::Gap }
    });
    let net = |lift: f64, gap: f64, roll: [f64; 2], m: Mat, size: f64| Net {
        on,
        sides: sides.clone(),
        ends,
        holes: glass
            .iter()
            .chain(&panes)
            .map(|g| Hole { line: g.line.p.clone(), roll: [0.0015, 0.006], liner: None })
            .collect(),
        size,
        rim: None,
        mat: m,
        gap,
        roll,
        lift,
        guides: Vec::new(),
        soft: Vec::new(),
        rows: false,
        turns: Default::default(),
        joined: Default::default(),
        back: None,
    };
    let long = sides[0].length().max(sides[1].length());
    let plain = l.name.is_empty() && l.pane.is_none() && panes.is_empty();
    let size = if plain {
        0.058
    } else if panes.is_empty() {
        (long / 22.0).clamp(0.022, 0.10)
    } else {
        (long / 30.0).clamp(0.022, 0.055)
    };
    let t = l.thick;
    let mut g = net(0.0, l.gap * 2.0, [0.0016, t], m, size).build()?;
    // What one sees of it from inside.
    let mut within = Geo::default();
    if plain {
        // A plate that is screwed on: nobody sees its inner side.
        g.add(screws(c, on, m, l.gap + 0.013));
        return Ok(if whole { g.both() } else { g });
    }
    // Inside: a frame round pressed fields.
    let cloth = Cloth::new(&sides, on);
    let [w, h] = cloth.size;
    let (cu, cv) =
        (((w / 0.42).round() as usize).clamp(1, 7), ((h / 0.42).round() as usize).clamp(1, 7));
    let edge = 0.035f64.min(w * 0.12).min(h * 0.12);
    let stops = |n: usize, size: f64| -> Vec<(f64, f64)> {
        // Place, and how deep the field is there.
        let mut s = vec![((l.gap + 0.001) / size, 0.0)];
        for k in 0..n {
            let (a, b) = (k as f64 / n as f64 * size, (k + 1) as f64 / n as f64 * size);
            let (a, b) = (
                a + edge * if k == 0 { 1.0 } else { 0.5 },
                b - edge * if k + 1 == n { 1.0 } else { 0.5 },
            );
            let e = 0.010f64.min((b - a) * 0.2);
            s.push((a / size, 0.0));
            s.push(((a + e) / size, 1.0));
            s.push((mix(a, b, 0.5) / size, 1.0));
            s.push(((b - e) / size, 1.0));
            s.push((b / size, 0.0));
        }
        s.push((1.0 - (l.gap + 0.001) / size, 0.0));
        s
    };
    let (su, sv) = (stops(cu, w), stops(cv, h));
    // Half a door reaches the middle.
    let mid_side = (0..4).find(|k| ends[*k] == Edge::Middle);
    let place = |i: usize, j: usize| -> V {
        let (mut u, mut q) = (su[i].0, sv[j].0);
        match mid_side {
            Some(1) if i + 1 == su.len() => u = 1.0,
            Some(3) if i == 0 => u = 0.0,
            Some(0) if j == 0 => q = 0.0,
            Some(2) if j + 1 == sv.len() => q = 1.0,
            _ => {}
        }
        let (p, n) = cloth.at(u, q);
        let field = su[i].1 * sv[j].1;
        let mut p = p - n * (t - field * (t * 0.55).min(0.03));
        if mid_side == Some(1) && i + 1 == su.len() || mid_side == Some(3) && i == 0 {
            p.x = 0.0;
        }
        p
    };
    let look = -cloth.at(0.5, 0.5).1;
    let mut pan = grid(su.len() - 1, sv.len() - 1, inner, place);
    if !panes.is_empty() {
        // With windows of any shape its inner skin is cut like the outer one,
        // and pressed in between them.
        pan = net(-t, l.gap * 2.0 + 0.002, [0.0008, 0.0012], inner, size.min(0.05)).build()?;
        pan.n.clear();
        for p in &mut pan.p {
            let (_, n) = on.snap(*p);
            let q = *p + n * t;
            let far =
                panes.iter().chain([&c]).map(|d| d.line.nearest(q).1).fold(f64::MAX, f64::min);
            let s = ((far - 0.045) / 0.022).clamp(0.0, 1.0);
            *p += n * (s * s * (3.0 - 2.0 * s) * (t * 0.5).min(0.014));
        }
        for d in &panes {
            within.add(ring(d, on, t + 0.002, [0.05, 0.014], inner));
            g.add(filled(d, on, 0.008, Mat::Glass, 0.004)?);
            // Its seal outside.
            let rows = [(0.013, 0.0004), (0.004, -0.0022), (-0.007, -0.0012), (-0.009, 0.010)];
            g.add(hem(d, on, &rows, 60, Mat::Rubber, 0).shaded(50.0));
        }
    }
    if let Some(d) = glass {
        // It stays clear of the window.
        let mid = d.line.p.iter().fold(V::default(), |a, q| a + *q) * (1.0 / d.line.p.len() as f64);
        let far = d.line.p.iter().map(|q| (*q - mid).len()).fold(0.0, f64::max);
        let keep: Vec<bool> = (pan.q.iter())
            .map(|q| {
                let c = q.iter().fold(V::default(), |a, i| a + pan.p[*i as usize]) * 0.25;
                (c - mid).len() > far * 1.05
            })
            .collect();
        let mut k = keep.iter();
        pan.q.retain(|_| *k.next().unwrap_or(&true));
        let mut k = keep.iter();
        pan.m.retain(|_| *k.next().unwrap_or(&true));
        // Its frame inside, and the pane.
        within.add(ring(d, on, t + 0.002, [0.05, 0.014], inner));
        g.add(filled(d, on, 0.008, Mat::Glass, 0.004)?);
    }
    within.add(pan.facing(look).shaded(32.0));
    // Hinges along the side it hangs on.
    if !l.name.is_empty() && l.slide.is_none() {
        let axis = V::of(d.axis).unit();
        let at = V::of(d.at);
        let span: Vec<f64> = c.line.p.iter().map(|p| (*p - at).dot(axis)).collect();
        let (lo, hi) = (
            span.iter().fold(f64::MAX, |a, b| a.min(*b)),
            span.iter().fold(f64::MIN, |a, b| a.max(*b)),
        );
        let n = (((hi - lo) / 0.55).round() as usize).clamp(2, 6);
        let mid = cloth.at(0.5, 0.5).0;
        for k in 0..n {
            let s = mix(lo, hi, (k as f64 + 0.5) / n as f64);
            let p = at + axis * s;
            let into = (mid - p) - axis * (mid - p).dot(axis);
            let q = p + into.unit() * 0.012 + look * (t * 0.75);
            let r = 0.007f64.max(t * 0.18);
            let e = axis * (r * 3.0);
            within.add(stick(q - e, q + e, r, 10, Mat::Steel));
            let arm = q + into.unit() * (r * 7.0);
            within.add(slab(
                &round_box(r * 3.0, r * 7.0, r, 2),
                q.lerp(arm, 0.5) + look * (r * 0.4),
                axis,
                into.unit(),
                r * 0.8,
                Mat::Steel,
            ));
        }
    }
    let g = match d.part.as_str() {
        "out" => g,
        "in" => within,
        _ => {
            g.add(within);
            g
        }
    };
    Ok(if whole { g.both() } else { g })
}

/// Flush screws along an outline, this far inside of it.
fn screws(d: &Drawn, m: &Master, stuff: Mat, into: f64) -> Geo {
    let mut g = Geo::default();
    let line = &d.line;
    let long = line.length();
    if long < 0.3 {
        return g;
    }
    let n = ((long / 0.085).round() as usize).max(6);
    let mid = line.even(24).iter().fold(V::default(), |a, q| a + *q) * (1.0 / 25.0);
    for k in 0..n {
        let s = (k as f64 + 0.5) / n as f64 * long;
        let (q, out) = m.snap(line.along(s));
        let way = line.tangent(s);
        let mut side = out.cross(way).unit();
        if side.dot(mid - q) < 0.0 {
            side = -side;
        }
        let (q, out) = m.snap(q + side * into);
        if q.x < 0.004 {
            continue;
        }
        // A dark ring round a flat head.
        let (a, b) = (side, out.cross(side));
        let mut ids = [[0u32; 8]; 2];
        for (j, r) in [0.0062, 0.0045].into_iter().enumerate() {
            for (i, id) in ids[j].iter_mut().enumerate() {
                let (s, c) = (i as f64 / 8.0 * std::f64::consts::TAU).sin_cos();
                let p = q + a * (c * r) + b * (s * r) + out * (0.0004 + 0.0002 * j as f64);
                *id = g.vert(p, [c * r, s * r], 0);
            }
        }
        let [o, n] = ids;
        for i in 0..8 {
            let k = (i + 1) % 8;
            g.quad([o[i], o[k], n[k], n[i]], Mat::Dark);
        }
        for c in [[0, 1, 2, 3], [0, 3, 4, 7], [4, 5, 6, 7]] {
            g.quad(c.map(|i| n[i]), stuff);
        }
    }
    g.shaded(40.0)
}

/// The room behind an opening, with ribs, stringers and pipes.
pub(crate) fn bay(shop: &Shop, b: &Bay) -> Result<Geo, String> {
    let c = shop.line(&b.c)?;
    let on = shop.master(Some(&b.on))?;
    let m = mat(&b.m)?;
    let dir = V::of(b.dir).unit();
    let look = -straight(dir);
    let sides = quarters(c, on, look)?;
    let cloth = Cloth::new(&sides, on);
    let n = 64;
    let mid = cloth.at(0.5, 0.5).0;
    // Its measures: `u` along the longer way.
    let (mut u, mut w) = (Z - dir * Z.dot(dir), dir.cross(Z));
    if u.len() < 0.3 {
        (u, w) = (X, Y);
    }
    let (u, w) = (u.unit(), w.unit());
    let inside = |a: f64, b: f64| -> bool {
        // Within the outline, as it is seen.
        let mut hit = false;
        let l = &c.line.p;
        let seen: Vec<[f64; 2]> =
            l.iter().map(|q| [(*q - mid).dot(u), (*q - mid).dot(w)]).collect();
        for k in 0..seen.len() {
            let (p, q) = (seen[k], seen[(k + 1) % seen.len()]);
            if (p[1] > b) != (q[1] > b) && a < (q[0] - p[0]) * (b - p[1]) / (q[1] - p[1]) + p[0] {
                hit = !hit;
            }
        }
        hit
    };
    // Deep enough for what folds into it.
    let need = |s: &Stowed| {
        let (a, b) = (V::of(s.a), V::of(s.b));
        let lean = (b - a).unit().dot(dir);
        let up = s.r * (1.0 - lean * lean).max(0.0).sqrt() + 0.02;
        let over = |p: &V| inside((*p - mid).dot(u), (*p - mid).dot(w));
        let ends = [a, a.lerp(b, 0.5), b].into_iter().filter(over);
        ends.map(|p| (p - mid).dot(dir) + up).fold(0.0, f64::max)
    };
    let deep = b.stowed.iter().map(need).fold(b.deep, f64::max).min(b.deep * 1.35);
    let mut p: Vec<V> = (0..=n).map(|k| c.line.get(k as f64 / n as f64)).collect();
    if c.closed {
        p.pop();
    }
    // The floor of it is flat: as deep as wanted below the middle.
    // Nowhere does it come out of the skin above it.
    let end = |q: V| {
        let mut k = (mid - q).dot(dir) + deep;
        if dir.y > 0.9 {
            let (top, out) = on.seen(crate::spec::Side::T, q.x, q.z);
            if out.y > 0.05 && top.y > q.y {
                k = k.min(top.y - q.y - 0.05);
            }
        }
        q + dir * k.max(0.02)
    };
    let mut g = Geo::default();
    let count = n;
    let wall = grid(count, 5, m, |i, j| {
        let q = p[i % p.len()];
        let into = (mid - q) - dir * (mid - q).dot(dir);
        let s = q - into.unit() * 0.004;
        s.lerp(end(s), j as f64 / 5.0)
    });
    let k = count / 3;
    let q = wall.q[2 * count + k];
    let toward = {
        let c = q.iter().fold(V::default(), |a, i| a + wall.p[*i as usize]) * 0.25;
        (mid - c) - dir * (mid - c).dot(dir)
    };
    let wall = if wall.face_normal(q).dot(toward) < 0.0 { wall.flipped() } else { wall };
    g.add(wall.shaded(40.0));
    let (nu, nv) = (12, 8);
    let roof = grid(nu, nv, m, |i, j| {
        let q = cloth.at(i as f64 / nu as f64, j as f64 / nv as f64).0;
        let o = (q - mid) - dir * (q - mid).dot(dir);
        end(q + o.unit() * 0.004)
    });
    g.add(roof.facing(-dir).shaded(40.0));
    let ext = |d: V| {
        let s: Vec<f64> = c.line.p.iter().map(|q| (*q - mid).dot(d)).collect();
        (s.iter().fold(f64::MAX, |a, b| a.min(*b)), s.iter().fold(f64::MIN, |a, b| a.max(*b)))
    };
    let ((u0, u1), (w0, w1)) = (ext(u), ext(w));
    let at = |a: f64, b: f64, h: f64| {
        let q = mid + u * a + w * b;
        let roof = end(q);
        roof - dir * h
    };
    // Ribs across the ceiling and down the walls.
    let ribs = (((u1 - u0) / 0.32).round() as usize).clamp(2, 12);
    let e = (deep * 0.05).clamp(0.012, 0.045);
    let width = |a: f64| -> Option<(f64, f64)> {
        let s: Vec<f64> =
            (0..=60).map(|k| mix(w0, w1, f64::from(k) / 60.0)).filter(|b| inside(a, *b)).collect();
        Some((*s.first()?, *s.last()?)).filter(|s| s.1 - s.0 > e * 4.0)
    };
    for k in 0..ribs {
        let a = mix(u0, u1, (k as f64 + 0.5) / ribs as f64);
        let Some((b0, b1)) = width(a) else { continue };
        let ups = [-dir; 2];
        let line = (at(a, b0, e * 0.4), at(a, b1, e * 0.4));
        for (p, q) in Stowed::clear(&b.stowed, line.0, line.1, 0.012 + e * 0.8, e * 3.0) {
            g.add(
                sweep(&[p, q], Some(&ups), &bar_section(e * 0.6, e * 1.4, e * 0.2), m).shaded(45.0),
            );
        }
        for side in [b0, b1] {
            let s = if side == b0 { 1.0 } else { -1.0 };
            let line = [at(a, side + s * e * 0.2, 0.0), at(a, side + s * e * 0.2, deep * 0.86)];
            if Stowed::clear(&b.stowed, line[0], line[1], 0.010 + e * 0.5, 0.0).len() != 1 {
                continue;
            }
            let ups = [w * s; 2];
            g.add(
                sweep(&line, Some(&ups), &bar_section(e * 0.6, e * 0.9, e * 0.2), m).shaded(45.0),
            );
        }
    }
    // Pipes and boxes: what makes it work.
    let mut chance = Chance((u1 * 1000.0) as u64 + (deep * 977.0) as u64);
    let stowed = &b.stowed;
    // Where something folds in, a pipe looks for a way past it.
    let tries = if stowed.is_empty() { 5 } else { 24 };
    let mut laid = 0;
    for k in 0..tries {
        if laid == 5 {
            break;
        }
        let wide = if k < 5 { [0.18, 0.64] } else { [0.05, 0.90] };
        let b = mix(w0, w1, wide[0] + wide[1] * chance.next());
        let r = mix(0.005, 0.013, chance.next()) * (deep / 0.5).clamp(0.7, 1.6);
        let h = e * 1.9 + r + 0.012 * f64::from(k % 3);
        let mut q = Vec::new();
        for i in 0..7 {
            let a = mix(u0, u1, 0.06 + 0.88 * f64::from(i) / 6.0);
            let sway = (chance.next() - 0.5) * (w1 - w0) * 0.10;
            let b = b + if i % 3 == 1 { sway } else { 0.0 };
            if width(a).is_some_and(|s| b > s.0 + r * 2.0 && b < s.1 - r * 2.0) {
                q.push(at(a, b, h));
            }
        }
        let past = |s: &[V]| Stowed::clear(stowed, s[0], s[1], r + 0.012, 0.0).len() == 1;
        if q.len() < 3 || !q.windows(2).all(past) {
            continue;
        }
        laid += 1;
        let stuff = [Mat::Steel, Mat::Tone2, Mat::Copper, Mat::Rubber, Mat::Satin][k as usize % 5];
        g.add(tube(&spline(&q, &[], false, 2), r, 6, stuff).shaded(60.0));
    }
    let mut laid = 0;
    for _ in 0..if stowed.is_empty() { 3 } else { 16 } {
        if laid == 3 {
            break;
        }
        let a = mix(u0, u1, 0.2 + 0.6 * chance.next());
        let Some((b0, b1)) = width(a) else { continue };
        let s = (b1 - b0) * 0.16;
        let b = mix(b0 + s, b1 - s, chance.next());
        let size = [s * 0.9, e * 2.4, s * 1.3];
        if Stowed::holds(stowed, at(a, b, e * 1.6), s * 0.8 + 0.01) {
            continue;
        }
        laid += 1;
        let g2 = rbox(size, e * 0.25, Mat::Tone2).shaded(45.0);
        let o = at(a, b, e * 1.6);
        g.add(g2.moved(|p| o + w * p.x - dir * p.y + u * p.z).shaded_again());
    }
    Ok(g)
}

trait Again {
    fn shaded_again(self) -> Geo;
}
impl Again for Geo {
    fn shaded_again(mut self) -> Geo {
        self.n.clear();
        outward(self).shaded(45.0)
    }
}

/// The nose or the tail of a hull.
pub(crate) fn end(shop: &Shop, e: &End) -> Result<Geo, String> {
    let on = shop.master(Some(&e.on))?;
    let m = mat(&e.m)?;
    let half: Vec<Vec<V>> =
        e.rings.iter().map(|r| r.iter().map(|p| on.snap(V::of(*p)).0).collect()).collect();
    if half.len() < 3 || half[0].len() < 3 {
        return Err("a closed end needs more points".into());
    }
    let whole = |r: &Vec<V>| -> Vec<V> {
        // Up on the left, down on the right.
        let mut p = r.clone();
        p[0].x = 0.0;
        let k = p.len() - 1;
        p[k].x = 0.0;
        let back: Vec<V> = p[1..k].iter().rev().map(|q| q.mirrored()).collect();
        p.extend(back);
        p
    };
    let rings: Vec<Vec<V>> = half.iter().map(whole).collect();
    let n = rings[0].len();
    let out = |p: V| on.snap(p).1;
    // The edge at the shut line rolls in.
    let first = &rings[0];
    let mut all: Vec<Vec<V>> = Vec::new();
    for (sink, back) in [(0.010, 0.0), (0.0016, 0.0), (0.0005, 0.0008), (0.0, 0.0018)] {
        all.push(
            first
                .iter()
                .zip(&rings[1])
                .map(|(p, q)| *p + (*q - *p).unit() * back - out(*p) * sink)
                .collect(),
        );
    }
    all.extend(rings[1..].iter().cloned());
    let mut g = grid(n, all.len() - 1, m, |i, j| all[j][i % n]);
    let want = if e.front { Z } else { -Z };
    let q = g.q[(all.len() / 2) * n + n / 4];
    let c = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
    if g.face_normal(q).dot(out(c)) < 0.0 {
        g = g.flipped();
    }
    let tip = &all[all.len() - 1];
    g.add(cap_of(tip, m).facing(want));
    Ok(g.shaded(40.0))
}

/// A light on the skin.
pub(crate) fn light(l: &Light) -> Result<Geo, String> {
    let out = V::of(l.dir).unit();
    let mut along = Z - out * Z.dot(out);
    if along.len() < 0.2 {
        along = Y - out * Y.dot(out);
    }
    let along = along.unit();
    let side = out.cross(along);
    let at = V::of(l.at);
    let [long, wide, high] = l.size;
    let own = l.m.as_deref().map(mat).transpose()?;
    // From (side, out, along) to space.
    let put = |g: Geo| g.moved(|p| at + side * p.x + out * p.y + along * p.z).shaded_again();
    let foot = |k: f64, h: f64, m: Mat| -> Geo {
        let ring = |r: f64, y: f64| -> Vec<V> {
            (0..20)
                .map(|i| {
                    let a = f64::from(i) / 20.0 * TAU;
                    v(a.cos() * (wide / 2.0 * k + r), y, a.sin() * (long / 2.0 * k + r))
                })
                .collect()
        };
        loft(
            &[ring(0.004, -0.004), ring(0.004, h * 0.6), ring(0.001, h), ring(-0.004, h)],
            [false, true],
            m,
        )
    };
    let drop = |k: f64, m: Mat, n: usize| -> Geo {
        // Rounder in front, drawn out behind; only what stands out of the
        // skin is seen.
        blob([wide * k, high * 2.0 * k, long * k], 2.0, n, m).moved(|p| {
            let z = if p.z > 0.0 { p.z * 0.62 } else { p.z * 1.22 };
            v(p.x, p.y, z + long * 0.10)
        })
    };
    let mut g = Geo::default();
    match l.kind.as_str() {
        "nav" | "tail" | "strobe" => {
            let bulb = own.unwrap_or(match l.kind.as_str() {
                "nav" => Mat::NavRed,
                "tail" => Mat::NavWhite,
                _ => Mat::FlashWhite,
            });
            g.add(put(foot(1.05, 0.003, Mat::Satin)));
            g.add(put(drop(0.62, bulb, 3)));
            g.add(put(drop(1.0, Mat::Lens, 6)));
        }
        "beacon" => {
            let bulb = own.unwrap_or(Mat::FlashRed);
            g.add(put(foot(1.10, 0.012, Mat::Satin)));
            g.add(put(drop(0.60, bulb, 3)));
            g.add(put(drop(1.0, Mat::LensRed, 6)));
        }
        "land" | "beam" => {
            // A round lamp, looking along `dir`: `land` has a pane of its own.
            let r = wide / 2.0;
            let bulb = own.unwrap_or(Mat::LampBeam);
            // The bowl of a landing light is full of light when it is on.
            let shine = if bulb == Mat::LampSpot { Mat::LampSpotBowl } else { Mat::Reflector };
            let bowl = |s: f64| (-r * 0.72 * (1.0 - s * s) - 0.004, r * 0.97 * s, shine);
            g.add(
                rod(
                    at,
                    at + out,
                    &[
                        (-0.012, r * 1.12, Mat::Satin),
                        (0.002, r * 1.12, Mat::Satin),
                        (0.004, r * 1.09, Mat::Satin),
                        (0.004, r * 1.0, Mat::Satin),
                        bowl(1.0),
                        bowl(0.80),
                        bowl(0.58),
                        bowl(0.34),
                        (-r * 0.72 - 0.004, 0.0, shine),
                    ],
                    28,
                )
                .inside_out(at, out),
            );
            g.add(
                blob([r * 0.6, r * 0.6, r * 0.6], 2.0, 5, bulb)
                    .shaded(60.0)
                    .at(at - out * (r * 0.44)),
            );
            // What holds the bulb.
            g.add(rod(
                at - out * (r * 0.70),
                at,
                &[
                    (0.0, r * 0.26, Mat::Steel),
                    (r * 0.16, r * 0.24, Mat::Steel),
                    (r * 0.18, 0.0, Mat::Steel),
                ],
                16,
            ));
            if l.kind == "beam" {
                return Ok(g);
            }
            g.add(rod(
                at,
                at + out,
                &[(0.0, r * 0.98, Mat::Lens), (0.003, r * 0.6, Mat::Lens), (0.005, 0.0, Mat::Lens)],
                28,
            ));
        }
        "form" => {
            // A flat strip that glows.
            let bulb = own.unwrap_or(Mat::Window);
            let p = round_box(long, wide, wide * 0.3, 3);
            g.add(slab(
                &round_box(long + 0.012, wide + 0.012, wide * 0.3, 3),
                at,
                along,
                side,
                0.003,
                Mat::Tone2,
            ));
            g.add(slab(&p, at + out * 0.0012, along, side, 0.0022, bulb));
        }
        k => {
            return Err(format!(
                "there is no light {k}; there are: nav, tail, strobe, beacon, land, beam, form"
            ));
        }
    }
    Ok(g)
}

trait Bowl {
    fn inside_out(self, at: V, out: V) -> Geo;
}
impl Bowl for Geo {
    /// A bowl that is looked into: every face looks out of it.
    fn inside_out(self, _: V, out: V) -> Geo {
        let mut g = self;
        for k in 0..g.q.len() {
            let q = g.q[k];
            if g.face_normal(q).dot(out) < 0.0 {
                g.q[k] = [q[3], q[2], q[1], q[0]];
            }
        }
        g.n.clear();
        g.shaded(42.0)
    }
}

/// Aerials, probes and other small things on the skin.
pub(crate) fn aerial(shop: &Shop, a: &Aerial) -> Result<Geo, String> {
    let m = mat(&a.m)?;
    let asked = V::of(a.at);
    let (at, n) = if a.on.is_empty() {
        (asked, a.dir.map_or(Y, |d| V::of(d).unit()))
    } else {
        let (p, n) = shop.master(Some(&a.on))?.snap(asked);
        (p, a.dir.map_or(n, |d| V::of(d).unit()))
    };
    let s = a.size;
    let mut along = Z - n * Z.dot(n);
    if along.len() < 0.2 {
        along = Y - n * Y.dot(n);
    }
    let along = along.unit();
    let side = n.cross(along);
    let base = |l: f64, w: f64, h: f64, m: Mat| {
        slab(&round_box(l, w, w * 0.48, 4), at + n * (h * 0.3), along, side, h, m)
    };
    let mut g = Geo::default();
    let fin = |high: f64, root: f64, tip: f64, lean: f64, thick: f64, m: Mat| -> Geo {
        let fine = 7;
        let steps = 6;
        let rings: Vec<Vec<V>> = (0..=steps)
            .map(|j| {
                let t = j as f64 / steps as f64;
                let c = mix(root, tip, t) * if j == steps { 0.90 } else { 1.0 };
                let o = at + n * (high * t - 0.004) - along * (lean * t - root * 0.4);
                (0..fine * 2)
                    .map(|i| {
                        let (x, k) = if i <= fine {
                            (i as f64 / fine as f64, 1.0)
                        } else {
                            (2.0 - i as f64 / fine as f64, -1.0)
                        };
                        let x = 1.0 - (x * PI / 2.0).cos();
                        o - along * (x * c) + side * (k * half("sym", x) * thick * c)
                    })
                    .collect()
            })
            .collect();
        outward(loft(&rings, [false, true], m)).shaded(44.0)
    };
    match a.kind.as_str() {
        "blade" => {
            g.add(base(s * 1.05, s * 0.24, 0.006, m));
            g.add(fin(s, s * 0.82, s * 0.42, s * 0.46, 0.13, m));
        }
        "drain" => {
            g.add(fin(s, s * 0.55, s * 0.40, s * 0.18, 0.16, m));
            g.add(stick(
                at + n * (s * 0.95),
                at + n * (s * 1.02) - along * (s * 0.35),
                s * 0.05,
                8,
                Mat::Steel,
            ));
        }
        "probe" => {
            // An arm out of the skin, the tube looking forward.
            g.add(base(s * 0.9, s * 0.42, 0.005, Mat::Satin));
            g.add(fin(s * 0.62, s * 0.55, s * 0.36, s * 0.10, 0.20, m));
            let o = at + n * (s * 0.62) - along * (s * 0.02);
            g.add(rod(
                o - along * (s * 0.35),
                o + along,
                &[
                    (0.0, 0.0, m),
                    (0.0, s * 0.05, m),
                    (s * 0.7, s * 0.058, m),
                    (s * 1.05, s * 0.040, Mat::Copper),
                    (s * 1.25, s * 0.028, Mat::Copper),
                    (s * 1.25, s * 0.016, Mat::Dark),
                    (s * 1.20, 0.0, Mat::Dark),
                ],
                14,
            ));
        }
        "vane" => {
            g.add(rod(
                at - n * 0.004,
                at + n,
                &[
                    (0.0, s * 0.42, Mat::Satin),
                    (0.006, s * 0.41, Mat::Satin),
                    (0.008, s * 0.16, Mat::Satin),
                    (s * 0.18, s * 0.12, Mat::Satin),
                    (s * 0.20, 0.0, Mat::Satin),
                ],
                20,
            ));
            let o = at + n * (s * 0.17) - along * (s * 0.05);
            let p = [[0.0, 0.0], [-s * 0.72, 0.0], [-s * 0.72, s * 0.34], [-s * 0.16, s * 0.34]];
            g.add(slab(&p, o, along, n, s * 0.05, m));
        }
        "dome" => {
            let b = blob([s * 0.62, s * 0.36, s * 1.5], 2.3, 9, m).moved(|p| {
                at + side * p.x + n * p.y + along * (if p.z < 0.0 { p.z * 1.25 } else { p.z * 0.8 })
            });
            g.add(outward(b).shaded(60.0));
        }
        "wick" => {
            g.add(stick(at, at - along * s, s * 0.03, 6, Mat::Dark));
        }
        "pitot" => {
            // A boom that looks forward from its foot.
            g.add(rod(
                at - n * 0.02,
                at + n,
                &[
                    (0.0, s * 0.045, m),
                    (s * 0.06, s * 0.030, m),
                    (s * 0.10, s * 0.022, m),
                    (s * 0.62, s * 0.016, m),
                    (s * 0.64, s * 0.012, Mat::Satin),
                    (s * 0.98, s * 0.010, Mat::Satin),
                    (s * 1.0, s * 0.007, Mat::Satin),
                    (s * 1.0, s * 0.004, Mat::Dark),
                    (s * 0.98, 0.0, Mat::Dark),
                ],
                16,
            ));
            for k in [1.0, -1.0] {
                let o = at + n * (s * 0.70);
                let p =
                    [[0.0, 0.0], [-s * 0.07, 0.0], [-s * 0.07, s * 0.05], [-s * 0.045, s * 0.05]];
                g.add(slab(&p, o + side * (k * s * 0.010), n, side * k, s * 0.004, Mat::Satin));
            }
        }
        "wire" => {
            let to = V::of(a.to.ok_or("a wire needs its other end, `to`")?);
            let l = (to - asked).len();
            let mut p = Vec::new();
            for k in 0..=12 {
                let t = f64::from(k) / 12.0;
                p.push(asked.lerp(to, t) - Y * (l * 0.008 * 4.0 * t * (1.0 - t)));
            }
            g.add(tube(&p, s.clamp(0.0012, 0.004), 5, Mat::Dark).shaded(60.0));
            for t in [0.05, 0.95] {
                let o = asked.lerp(to, t);
                let d = (to - asked).unit() * 0.03;
                g.add(stick(o - d, o + d, 0.008, 10, Mat::Letter));
            }
        }
        k => {
            return Err(format!(
                "there is no aerial {k}; there are: blade, drain, probe, vane, dome, wick, pitot, wire"
            ));
        }
    }
    Ok(g)
}
