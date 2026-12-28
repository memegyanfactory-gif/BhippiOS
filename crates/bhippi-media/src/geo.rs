//! Points and lines: lengths, equal steps, simpler lines, the circle that
//! fits best, and smooth curves through many points.

pub type P = [f64; 2];

pub fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}
pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub fn long(a: P) -> f64 {
    a[0].hypot(a[1])
}
pub fn far(a: P, b: P) -> f64 {
    long(sub(a, b))
}
pub fn unit(a: P) -> P {
    let l = long(a);
    if l < 1e-12 { [0.0; 2] } else { mul(a, 1.0 / l) }
}
pub fn mix(a: P, b: P, t: f64) -> P {
    add(mul(a, 1.0 - t), mul(b, t))
}
/// A quarter turn.
pub fn side(a: P) -> P {
    [-a[1], a[0]]
}
pub fn slim(p: P) -> [f32; 2] {
    p.map(|v| v as f32)
}

/// The pieces of a line, the one back to the start too when it is closed.
pub fn pieces(p: &[P], closed: bool) -> impl Iterator<Item = (P, P)> + '_ {
    let back = (closed && p.len() > 1).then(|| (p[p.len() - 1], p[0]));
    p.windows(2).map(|w| (w[0], w[1])).chain(back)
}

pub fn length(p: &[P], closed: bool) -> f64 {
    pieces(p, closed).map(|(a, b)| far(a, b)).sum()
}

/// Points in equal steps of about `step` along a line.
pub fn stepped(p: &[P], closed: bool, step: f64) -> Vec<P> {
    let all = length(p, closed);
    let n = ((all / step).round() as usize).max(if closed { 3 } else { 1 });
    let each = all / n as f64;
    let (mut out, mut next, mut gone) = (Vec::with_capacity(n + 1), 0.0, 0.0);
    for (a, b) in pieces(p, closed) {
        let l = far(a, b);
        while next <= gone + l + 1e-9 && out.len() < n {
            out.push(if l > 0.0 { mix(a, b, ((next - gone) / l).clamp(0.0, 1.0)) } else { a });
            next += each;
        }
        gone += l;
    }
    if !closed && let Some(last) = p.last() {
        out.push(*last);
    }
    out
}

/// How far a point is from a line, and the nearest point on it.
pub fn from_line(at: P, p: &[P], closed: bool) -> (f64, P) {
    if p.len() < 2 {
        return p.first().map_or((f64::MAX, at), |q| (far(at, *q), *q));
    }
    pieces(p, closed)
        .map(|(a, b)| {
            let d = sub(b, a);
            let t = if dot(d, d) > 0.0 {
                (dot(sub(at, a), d) / dot(d, d)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = add(a, mul(d, t));
            (far(at, q), q)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((f64::MAX, at))
}

/// The surface a closed line holds; below 0 when it runs the other way.
pub fn surface(p: &[P]) -> f64 {
    pieces(p, true).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
}

/// Fewer points, none further than `off` from where the line was.
pub fn simpler(p: &[P], closed: bool, off: f64) -> Vec<P> {
    if p.len() < 4 {
        return p.to_vec();
    }
    if closed {
        // Two points far apart cut the ring in two lines.
        let far_from = |a: P| {
            let it = p.iter().enumerate();
            it.max_by(|x, y| far(a, *x.1).total_cmp(&far(a, *y.1))).map_or(0, |(i, _)| i)
        };
        let a = far_from(p[0]);
        let b = far_from(p[a]);
        let (a, b) = (a.min(b), a.max(b));
        let mut one = simpler(&p[a..=b], false, off);
        let rest: Vec<P> = p[b..].iter().chain(&p[..=a]).copied().collect();
        let two = simpler(&rest, false, off);
        one.extend(&two[1..two.len() - 1]);
        return one;
    }
    let (mut keep, mut todo) = (vec![false; p.len()], vec![(0, p.len() - 1)]);
    (keep[0], keep[p.len() - 1]) = (true, true);
    while let Some((a, b)) = todo.pop() {
        let worst = (a + 1..b)
            .map(|i| (i, from_line(p[i], &[p[a], p[b]], false).0))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = worst
            && d > off
        {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    p.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// The circle nearest to these points (least squares), without the few that
/// clearly do not belong. Middle and radius.
pub fn circle(points: &[P]) -> Option<(P, f64)> {
    let mut left: Vec<P> = points.to_vec();
    let mut found = None;
    for _ in 0..6 {
        let n = left.len() as f64;
        if left.len() < 3 {
            return found;
        }
        let m = mul(left.iter().fold([0.0; 2], |a, b| add(a, *b)), 1.0 / n);
        let (mut uu, mut uv, mut vv, mut uw, mut vw) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for p in &left {
            let [u, v] = sub(*p, m);
            let w = u * u + v * v;
            (uu, uv, vv) = (uu + u * u, uv + u * v, vv + v * v);
            (uw, vw) = (uw + u * w / 2.0, vw + v * w / 2.0);
        }
        let k = uu * vv - uv * uv;
        if k.abs() < 1e-9 {
            return found;
        }
        let c = [(uw * vv - vw * uv) / k, (vw * uu - uw * uv) / k];
        let r = (c[0] * c[0] + c[1] * c[1] + (uu + vv) / n).sqrt();
        let c = add(c, m);
        found = Some((c, r));
        let mut off: Vec<f64> = left.iter().map(|p| (far(*p, c) - r).abs()).collect();
        off.sort_by(f64::total_cmp);
        let most = (off[off.len() / 2] * 3.7).max(0.3);
        let kept: Vec<P> =
            left.iter().copied().filter(|p| (far(*p, c) - r).abs() <= most).collect();
        if kept.len() == left.len() || kept.len() * 2 < points.len() {
            break;
        }
        left = kept;
    }
    found
}

/// Where a line turns sharply, seen over `reach` pixels each way. A circle
/// has no corner, however small it is.
pub fn corners(p: &[P], closed: bool, reach: f64) -> Vec<usize> {
    let n = p.len();
    let walk = |i: usize, way: isize, mut left: f64| {
        let mut k = i;
        for _ in 0..n {
            let next = k as isize + way;
            if !closed && !(0..n as isize).contains(&next) {
                break;
            }
            let next = next.rem_euclid(n as isize) as usize;
            let l = far(p[k], p[next]);
            if l >= left && l > 0.0 {
                return mix(p[k], p[next], left / l);
            }
            (left, k) = (left - l, next);
        }
        p[k]
    };
    let turn = |i: usize, d: f64| {
        let (a, b) = (unit(sub(p[i], walk(i, -1, d))), unit(sub(walk(i, 1, d), p[i])));
        dot(a, b).clamp(-1.0, 1.0).acos()
    };
    let least = 35f64.to_radians();
    let mut found: Vec<(f64, usize)> = (0..n)
        .filter(|i| closed || (*i > 0 && *i < n - 1))
        .map(|i| (turn(i, reach), i))
        // Seen half as wide a bend turns half as much, a corner as much.
        .filter(|(t, i)| {
            *t > least && (turn(*i, reach / 2.0) > t * 0.7 || *t > turn(*i, reach * 2.0) * 0.7)
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut way = vec![0.0; n];
    for i in 1..n {
        way[i] = way[i - 1] + far(p[i - 1], p[i]);
    }
    let all = length(p, closed);
    let apart = |a: usize, b: usize| {
        let d = (way[a] - way[b]).abs();
        if closed { d.min(all - d) } else { d }
    };
    let mut out: Vec<usize> = Vec::new();
    for &(t, i) in &found {
        if out.iter().any(|k| apart(*k, i) < reach) {
            continue;
        }
        // A corner cut off turns as much all along the cut: take its middle.
        let ahead = |j: usize| {
            let d = way[j] - way[i];
            if closed && d.abs() > all / 2.0 { d - all * d.signum() } else { d }
        };
        let like = found.iter().filter(|(u, j)| *u > t * 0.9 && apart(*j, i) < reach);
        let (lo, hi) =
            like.fold((0.0f64, 0.0f64), |(lo, hi), (_, j)| (lo.min(ahead(*j)), hi.max(ahead(*j))));
        let middle = (lo + hi) / 2.0;
        let near = |j: &usize| (ahead(*j) - middle).abs();
        out.push((0..n).min_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(i));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// A line without its grain: each point is where a bend through the `k`
/// points on both sides of it runs. Bends keep their shape.
pub fn calmed(p: &[P], closed: bool, k: usize) -> Vec<P> {
    let n = p.len() as isize;
    if n < 5 {
        return p.to_vec();
    }
    let k = (k as isize).min(n / 2 - 1).max(1);
    let one = |i: isize| {
        // Least squares of a + b·t + c·t² for both directions at once.
        let (mut m, mut v) = ([0.0f64; 5], [[0.0f64; 2]; 3]);
        for t in -k..=k {
            let j = i + t;
            if !closed && !(0..n).contains(&j) {
                continue;
            }
            let q = p[j.rem_euclid(n) as usize];
            let t = t as f64;
            let w = (1.0 - (t / (k as f64 + 1.0)).powi(2)).powi(2);
            let mut u = w;
            for (e, m) in m.iter_mut().enumerate() {
                *m += u;
                if e < 3 {
                    (0..2).for_each(|d| v[e][d] += u * q[d]);
                }
                u *= t;
            }
        }
        // The value at t = 0, by Cramer's rule.
        let det = |a: f64, b: f64, c: f64| {
            a * (m[2] * m[4] - m[3] * m[3]) - b * (m[1] * m[4] - m[2] * m[3])
                + c * (m[1] * m[3] - m[2] * m[2])
        };
        let all = det(m[0], m[1], m[2]);
        if all.abs() < 1e-9 {
            return p[i as usize];
        }
        [0, 1].map(|d| det(v[0][d], v[1][d], v[2][d]) / all)
    };
    (0..n).map(one).collect()
}

/// The straight line through points: a place on it and its way.
pub fn straightest(p: &[P]) -> (P, P) {
    let n = p.len().max(1) as f64;
    let m = mul(p.iter().fold([0.0; 2], |a, b| add(a, *b)), 1.0 / n);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for q in p {
        let [x, y] = sub(*q, m);
        (xx, xy, yy) = (xx + x * x, xy + x * y, yy + y * y);
    }
    let a = 0.5 * (2.0 * xy).atan2(xx - yy);
    (m, [a.cos(), a.sin()])
}

/// A line found in a picture as it is without the picture's softness: free
/// of grain, and with each corner where the sides beside it meet when they
/// go on. Softness rounds corners off, so the points near them are left out.
/// `fits` says whether a corner may move from one place to another.
pub fn sharpened(p: &[P], closed: bool, step: f64, fits: impl Fn(P, P) -> bool) -> Vec<P> {
    const SOFT: f64 = 3.5;
    let wide = (8.0 / step).round().max(2.0) as usize;
    let n = p.len();
    let at = corners(p, closed, 6.0);
    if at.is_empty() {
        return calmed(p, closed, wide);
    }
    // The runs from corner to corner; on an open line also to its ends.
    let mut ends: Vec<(usize, usize)> = at.windows(2).map(|w| (w[0], w[1])).collect();
    if closed {
        ends.push((at[at.len() - 1], at[0] + n));
    } else {
        ends.insert(0, (0, at[0]));
        ends.push((at[at.len() - 1], n - 1));
    }
    let runs: Vec<Vec<P>> = ends
        .iter()
        .enumerate()
        .map(|(r, &(a, b))| {
            let all: Vec<P> = (a..=b).map(|i| p[i % n]).collect();
            let (first, last) = (all[0], all[all.len() - 1]);
            let (from, to) = (closed || r > 0, closed || r + 1 < ends.len());
            let clear =
                |q: &&P| (!from || far(**q, first) > SOFT) && (!to || far(**q, last) > SOFT);
            let left: Vec<P> = all.iter().filter(clear).copied().collect();
            // A side too short for that is kept as it was found.
            if left.len() < 4 { Vec::new() } else { calmed(&left, false, wide) }
        })
        .collect();
    let few = (10.0 / step).round().max(3.0) as usize;
    let meet = |a: &[P], b: &[P], was: P| {
        if a.is_empty() || b.is_empty() {
            return was;
        }
        let (p, u) = straightest(&a[a.len().saturating_sub(few)..]);
        let (q, v) = straightest(&b[..b.len().min(few)]);
        let k = u[0] * v[1] - u[1] * v[0];
        if k.abs() < 0.2 {
            return was;
        }
        let d = sub(q, p);
        let c = add(p, mul(u, (d[0] * v[1] - d[1] * v[0]) / k));
        if far(c, was) < SOFT * 2.0 && fits(was, c) { c } else { was }
    };
    let many = runs.len();
    let mut out = Vec::with_capacity(n);
    for (r, run) in runs.iter().enumerate() {
        let (a, b) = ends[r];
        if closed || r > 0 {
            out.push(meet(&runs[(r + many - 1) % many], run, p[a % n]));
        }
        if run.is_empty() {
            out.extend((a + 1..b).map(|i| p[i % n]));
        } else {
            out.extend(run);
        }
    }
    out
}

/// One piece of a smooth line: its two control points and its end.
pub type Bend = [P; 3];

/// Smooth curves (cubic Béziers) that stay within `off` of many points,
/// with a corner where the line turns sharply (after Schneider, 1990).
/// Returns the start and the pieces.
pub fn smooth(p: &[P], closed: bool, off: f64) -> (P, Vec<Bend>) {
    let mut p = p.to_vec();
    p.dedup_by(|a, b| far(*a, *b) < 1e-9);
    if closed && p.len() > 2 && far(p[0], p[p.len() - 1]) < 1e-9 {
        p.pop();
    }
    let n = p.len();
    if n < 3 {
        let start = p.first().copied().unwrap_or_default();
        return (start, p.iter().skip(1).map(|q| straight(start, *q)).collect());
    }
    let mut corners = corners(&p, closed, (off * 4.0).max(3.0));
    let mut out = Vec::new();
    if closed {
        let start = corners.first().copied().unwrap_or(0);
        let round = corners.is_empty();
        p.rotate_left(start);
        let first = p[0];
        p.push(first);
        corners = corners.iter().map(|c| c - start).skip(1).collect();
        let mut from = 0;
        let seam = round.then(|| unit(sub(p[1], p[n - 1])));
        for to in corners.into_iter().chain([n]) {
            let run = &p[from..=to];
            let (a, b) = (seam.unwrap_or_else(|| start_way(run)), seam.map(|s| mul(s, -1.0)));
            fit(run, a, b.unwrap_or_else(|| end_way(run)), off, &mut out);
            from = to;
        }
    } else {
        let mut from = 0;
        for to in corners.into_iter().chain([n - 1]) {
            let run = &p[from..=to];
            fit(run, start_way(run), end_way(run), off, &mut out);
            from = to;
        }
    }
    (p[0], out)
}

fn straight(a: P, b: P) -> Bend {
    [mix(a, b, 1.0 / 3.0), mix(a, b, 2.0 / 3.0), b]
}
/// The way a run of points starts, and the way it comes from at its end.
fn start_way(p: &[P]) -> P {
    unit(sub(p[(p.len() - 1).min(2)], p[0]))
}
fn end_way(p: &[P]) -> P {
    unit(sub(p[(p.len() - 1).saturating_sub(2)], p[p.len() - 1]))
}

fn on_bend(a: P, b: &Bend, t: f64) -> P {
    let s = 1.0 - t;
    let k = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    [0, 1].map(|i| a[i] * k[0] + b[0][i] * k[1] + b[1][i] * k[2] + b[2][i] * k[3])
}

fn fit(p: &[P], a: P, b: P, off: f64, out: &mut Vec<Bend>) {
    let n = p.len();
    if n < 2 {
        return;
    }
    let (first, last) = (p[0], p[n - 1]);
    if n == 2 {
        let l = far(first, last) / 3.0;
        out.push([add(first, mul(a, l)), add(last, mul(b, l)), last]);
        return;
    }
    // Each point's share of the way.
    let mut u = vec![0.0; n];
    for i in 1..n {
        u[i] = u[i - 1] + far(p[i], p[i - 1]);
    }
    let all = u[n - 1].max(1e-12);
    u.iter_mut().for_each(|v| *v /= all);
    let mut worst = (0.0, n / 2);
    for round in 0..5 {
        let bend = best_bend(p, &u, a, b);
        worst = (1..n - 1)
            .map(|i| (far(on_bend(first, &bend, u[i]), p[i]), i))
            .max_by(|x, y| x.0.total_cmp(&y.0))
            .unwrap_or((0.0, n / 2));
        if worst.0 <= off {
            out.push(bend);
            return;
        }
        if round == 4 || worst.0 > off * 8.0 {
            break;
        }
        // Points slide along the curve to where it is nearest (Newton).
        for i in 1..n - 1 {
            u[i] = nearer(first, &bend, p[i], u[i]);
        }
        for i in 1..n {
            u[i] = u[i].clamp(u[i - 1], 1.0);
        }
    }
    let at = worst.1.clamp(1, n - 2);
    let way = unit(sub(p[(at + 1).min(n - 1)], p[at - 1]));
    let way = if way == [0.0; 2] { unit(sub(p[at], p[at - 1])) } else { way };
    fit(&p[..=at], a, mul(way, -1.0), off, out);
    fit(&p[at..], way, b, off, out);
}

/// The two control points on the given ways that come nearest to the points.
fn best_bend(p: &[P], u: &[f64], a: P, b: P) -> Bend {
    let (first, last) = (p[0], p[p.len() - 1]);
    let (mut c, mut x) = ([[0.0f64; 2]; 2], [0.0f64; 2]);
    for (q, &t) in p.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        let (h, k) = (mul(a, b1), mul(b, b2));
        c[0][0] += dot(h, h);
        c[0][1] += dot(h, k);
        c[1][1] += dot(k, k);
        let rest = sub(*q, add(mul(first, b0 + b1), mul(last, b2 + b3)));
        x[0] += dot(h, rest);
        x[1] += dot(k, rest);
    }
    c[1][0] = c[0][1];
    let det = c[0][0] * c[1][1] - c[0][1] * c[1][0];
    let chord = far(first, last);
    let plain = chord / 3.0;
    let (mut l, mut r) = if det.abs() > 1e-9 {
        ((x[0] * c[1][1] - x[1] * c[0][1]) / det, (c[0][0] * x[1] - c[1][0] * x[0]) / det)
    } else {
        (plain, plain)
    };
    if l < chord * 1e-3 || r < chord * 1e-3 || l > chord * 3.0 || r > chord * 3.0 {
        (l, r) = (plain, plain);
    }
    [add(first, mul(a, l)), add(last, mul(b, r)), last]
}

fn nearer(a: P, b: &Bend, q: P, t: f64) -> f64 {
    let d = 1e-3;
    let (lo, hi) = ((t - d).max(0.0), (t + d).min(1.0));
    let (p, l, h) = (on_bend(a, b, t), on_bend(a, b, lo), on_bend(a, b, hi));
    let first = mul(sub(h, l), 1.0 / (hi - lo));
    let second = mul(add(sub(h, p), sub(l, p)), 1.0 / (d * d));
    let away = sub(p, q);
    let under = dot(first, first) + dot(away, second);
    if under.abs() < 1e-9 { t } else { (t - dot(away, first) / under).clamp(0.0, 1.0) }
}

/// The curves as SVG path data, for `path` in a drawing.
pub fn path_data(start: P, bends: &[Bend], closed: bool) -> String {
    let n = |v: f64| {
        let v = (v * 10.0).round() / 10.0;
        if v == 0.0 { "0".to_string() } else { format!("{v}") }
    };
    let mut out = format!("M{} {}", n(start[0]), n(start[1]));
    let mut at = start;
    for [q, r, to] in bends {
        let line = [at, *to];
        if from_line(*q, &line, false).0 < 0.05 && from_line(*r, &line, false).0 < 0.05 {
            out.push_str(&format!("L{} {}", n(to[0]), n(to[1])));
        } else {
            let all = [q[0], q[1], r[0], r[1], to[0], to[1]].map(n);
            out.push_str(&format!("C{}", all.join(" ")));
        }
        at = *to;
    }
    if closed {
        out.push('Z');
    }
    out
}

/// The curves as many points.
pub fn along(start: P, bends: &[Bend], step: f64) -> Vec<P> {
    let mut out = vec![start];
    let mut at = start;
    for b in bends {
        let l = far(at, b[0]) + far(b[0], b[1]) + far(b[1], b[2]);
        let n = (l / step).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|i| on_bend(at, b, i as f64 / n as f64)));
        at = b[2];
    }
    out
}

/// Three equations with three unknowns; none when they do not tell them apart.
pub fn solved(mut a: [[f32; 3]; 3], mut b: [f32; 3]) -> Option<[f32; 3]> {
    for i in 0..3 {
        let p = (i..3).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, p);
        b.swap(i, p);
        if a[i][i].abs() < 1e-9 {
            return None;
        }
        for r in (0..3).filter(|r| *r != i) {
            let f = a[r][i] / a[i][i];
            (0..3).for_each(|c| a[r][c] -= f * a[i][c]);
            b[r] -= f * b[i];
        }
    }
    Some(std::array::from_fn(|i| b[i] / a[i][i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(n: usize, r: f64) -> Vec<P> {
        (0..n)
            .map(|i| {
                let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
                [100.0 + r * c, 80.0 + r * s]
            })
            .collect()
    }

    #[test]
    fn a_circle_is_found_among_wrong_points() {
        let mut p = round(60, 40.0);
        for i in [3, 17, 18, 44] {
            p[i] = add(p[i], [9.0, -14.0]);
        }
        let (c, r) = circle(&p).unwrap();
        assert!(far(c, [100.0, 80.0]) < 0.02 && (r - 40.0).abs() < 0.02, "{c:?} {r}");
        assert!(circle(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_none(), "a straight line");
    }

    #[test]
    fn lines_get_simpler_and_stay_where_they_were() {
        let p = round(400, 60.0);
        for off in [0.3, 1.0, 3.0] {
            let s = simpler(&p, true, off);
            assert!(s.len() < 60, "{}", s.len());
            let worst = p.iter().map(|q| from_line(*q, &s, true).0).fold(0.0, f64::max);
            assert!(worst <= off + 1e-9, "{off}: {worst}");
        }
        let steps = stepped(&p, true, 5.0);
        assert_eq!(steps.len(), (length(&p, true) / 5.0).round() as usize);
        assert!((surface(&p).abs() - std::f64::consts::PI * 3600.0).abs() < 2.0);
    }

    #[test]
    fn many_points_become_few_curves() {
        // A circle in a few pieces, and a box with its four corners.
        let p = round(300, 60.0);
        let (start, bends) = smooth(&p, true, 0.3);
        assert!(bends.len() <= 8, "{}", bends.len());
        let line = along(start, &bends, 1.0);
        let worst = line.iter().map(|q| (far(*q, [100.0, 80.0]) - 60.0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.4, "{worst}");
        let edges = stepped(&[[10.0, 10.0], [90.0, 10.0], [90.0, 50.0], [10.0, 50.0]], true, 1.0);
        let (start, bends) = smooth(&edges, true, 0.3);
        assert_eq!(bends.len(), 4);
        let d = path_data(start, &bends, true);
        for corner in ["10 10", "90 10", "90 50", "10 50"] {
            assert!(d.contains(corner), "{d}");
        }
        assert!(!d.contains('C'), "straight sides stay straight: {d}");
    }

    #[test]
    fn corners_come_back_and_circles_have_none() {
        for r in [6.0, 20.0, 60.0] {
            assert!(corners(&round((r * 4.0) as usize, r), true, 6.0).is_empty(), "{r}");
        }
        // A box as a soft picture shows it: its corners cut off.
        let soft = [
            [12.5, 10.0],
            [87.5, 10.0],
            [90.0, 12.5],
            [90.0, 47.5],
            [87.5, 50.0],
            [12.5, 50.0],
            [10.0, 47.5],
            [10.0, 12.5],
        ];
        let line = sharpened(&stepped(&soft, true, 1.5), true, 1.5, |_, _| true);
        for c in [[10.0, 10.0], [90.0, 10.0], [90.0, 50.0], [10.0, 50.0]] {
            let near = line.iter().map(|q| far(*q, c)).fold(f64::MAX, f64::min);
            assert!(near < 0.05, "{c:?}: {near}");
        }
        // Grain goes, the circle stays as large as it was.
        let mut p = round(250, 60.0);
        for (i, q) in p.iter_mut().enumerate() {
            let off = if (i * 7919) % 5 < 2 { 0.6 } else { -0.4 };
            *q = add(*q, mul(unit(sub(*q, [100.0, 80.0])), off));
        }
        let calm = calmed(&p, true, 6);
        let worst = calm.iter().map(|q| (far(*q, [100.0, 80.0]) - 60.0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.2, "{worst}");
    }
}
