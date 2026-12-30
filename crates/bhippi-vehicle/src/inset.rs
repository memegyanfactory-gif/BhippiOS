//! Lays a panel's borders where its finished edge begins. A shut line is drawn
//! along the middle of its gap; the metal ends half a gap before it and is
//! rolled in there. The net is laid within the lines where that rounding
//! starts: one laid up to the drawn line and pulled back afterwards folds
//! wherever its rows stand closer than the edge is round.

use crate::math::*;
use crate::panel::{End, Net, crossing};

/// At least so much of the skin stays between two edges.
const LEFT: f64 = 0.0015;
/// A moved line reaches so far past its ends, to be cut where it meets the
/// next one.
const PAST: f64 = 0.012;

/// How far a net stays back from a shut line.
pub(crate) fn set_back(net: &Net) -> f64 {
    net.gap / 2.0 + net.roll[0]
}

/// A line that was moved, and which way along it belongs to which way along
/// the one that was drawn.
struct Moved {
    line: Line,
    from: Vec<f64>,
    to: Vec<f64>,
}

impl Moved {
    fn stays(l: &Line) -> Moved {
        Moved { line: l.clone(), from: l.at.clone(), to: l.at.clone() }
    }
    /// The way along the moved line for one along the drawn one.
    fn at(&self, s: f64) -> f64 {
        let i = self.from.partition_point(|a| *a <= s).clamp(1, self.from.len() - 1);
        let span = (self.from[i] - self.from[i - 1]).max(1e-12);
        mix(self.to[i - 1], self.to[i], ((s - self.from[i - 1]) / span).clamp(0.0, 1.0))
    }
}

/// Which way to go from a corner so that both lines beside it move by one.
fn mitre(a: V, b: V) -> V {
    let sum = a + b;
    let v = sum * (1.0 / (1.0 + a.dot(b)).max(0.12));
    let long = v.len();
    if long > 3.6 { v * (3.6 / long) } else { v }
}

/// The ways along a line for its own points, and more where they are far apart.
fn fine(l: &Line, most: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::with_capacity(l.at.len());
    for s in &l.at {
        if let Some(last) = out.last().copied() {
            if s - last < 1e-7 {
                continue;
            }
            let n = ((s - last) / most).ceil() as usize;
            out.extend((1..n).map(|i| mix(last, *s, i as f64 / n as f64)));
        }
        out.push(*s);
    }
    out
}

/// The panel with its sides, guides and openings where the net has to be.
pub(crate) fn laid<'a>(net: &Net<'a>) -> Net<'a> {
    let set = set_back(net);
    let gap = |k: usize| net.ends[k] == End::Gap && set > 1e-6;
    let holes: Vec<Line> = net.holes.iter().map(|h| Line::new(h.line.clone())).collect();
    // The borders an opening runs out over: there both end at each other.
    let over: Vec<[bool; 4]> = holes
        .iter()
        .map(|h| {
            let pts = h.even(120);
            std::array::from_fn(|k| pts.iter().any(|p| net.sides[k].nearest(*p).1 < 0.0025))
        })
        .collect();
    let mut out = net.clone();
    let moved: [Moved; 4] = std::array::from_fn(|k| {
        if gap(k) && net.sides[k].length() > 1e-3 {
            side(net, k, &holes, &over)
        } else {
            Moved::stays(&net.sides[k])
        }
    });
    // Where each meets the next.
    let mut cuts = [[0.0f64; 2]; 4];
    let mut corners = [V::default(); 4];
    for k in 0..4 {
        let next = (k + 1) % 4;
        let (a, b) = (&moved[k].line, &moved[next].line);
        let near = |l: &Line| (l.length() * 0.5).min(0.09);
        let la = a.length();
        let (sa, sb, off) = crossing(&a.part(la - near(a), la), &b.part(0.0, near(b)));
        let (sa, sb) = (la - near(a) + sa, sb);
        let (pa, pb) = (a.along(sa), b.along(sb));
        corners[k] = if off > 0.006 {
            // They do not meet: as far as both have to go.
            net.on.snap((pa + pb) * 0.5).0
        } else if !gap(k) {
            pa
        } else if !gap(next) {
            pb
        } else {
            net.on.snap((pa + pb) * 0.5).0
        };
        (cuts[k][1], cuts[next][0]) = (sa, sb);
    }
    for k in 0..4 {
        let ([a, b], m) = (cuts[k], &moved[k]);
        let (first, last) = (corners[(k + 3) % 4], corners[k]);
        let mut l = if b - a > 1e-5 { m.line.part(a, b).p } else { vec![first, last] };
        let n = l.len();
        (l[0], l[n - 1]) = (first, last);
        out.sides[k] = Line::new(l);
        let long = net.sides[k].length();
        out.turns[k] = (net.turns[k].iter())
            .map(|t| (m.at(t * long) - a) / (b - a).max(1e-9))
            .filter(|t| (0.01..0.99).contains(t))
            .collect();
    }
    for g in &mut out.guides {
        let (a, _, off_a) = crossing(g, &out.sides[3]);
        let (b, _, off_b) = crossing(g, &out.sides[1]);
        if b - a > g.length() * 0.3 && off_a.max(off_b) < 0.02 {
            *g = g.part(a, b);
        }
    }
    for (h, over) in holes.iter().zip(&over).filter(|_| net.rows) {
        if let Some(g) = along(&out, h, over) {
            let at = |g: &Line| out.sides[3].nearest(g.p[0]).0;
            // The left side runs down, the guides are counted upwards.
            let k = out.guides.iter().filter(|o| at(o) > at(&g)).count();
            out.guides.insert(k, g);
            out.soft.insert(k, true);
        }
    }
    for (i, h) in out.holes.iter_mut().enumerate() {
        if h.roll[0] > 1e-6 {
            h.line = opening(net, i, &holes, &over[i]);
        }
    }
    out
}

/// A row for the net to follow an opening that comes from the vehicle's middle
/// and reaches far across, as a wide tail lamp does: along the middle of it,
/// and on to the panel's other side. Without one the rows would cross it
/// slantwise, and the whole panel would be loops round it.
fn along(net: &Net, h: &Line, over: &[bool; 4]) -> Option<Line> {
    let s = [3, 1].into_iter().find(|s| over[*s] && net.ends[*s] == End::Middle)?;
    if over.iter().filter(|o| **o).count() != 1 {
        return None;
    }
    let far = (s + 2) % 4;
    let pts = h.even(160);
    let away = |p: V| net.sides[s].nearest(p).1;
    if away(pts[0]).max(away(pts[160])) > 0.02 {
        return None;
    }
    let tip = (0..=160).max_by(|a, b| away(pts[*a]).total_cmp(&away(pts[*b])))?;
    let (reach, wide) = (away(pts[tip]), net.sides[far].nearest(pts[tip]).1);
    if !(20..=140).contains(&tip) || reach < 0.4 * (reach + wide) {
        return None;
    }
    let (one, two) = (Line::new(pts[..=tip].to_vec()), {
        let mut l = pts[tip..].to_vec();
        l.reverse();
        Line::new(l)
    });
    let mut l: Vec<V> = (0..=30)
        .map(|i| f64::from(i) / 30.0 * 0.92)
        .map(|t| net.on.snap((one.get(t) + two.get(t)) * 0.5).0)
        .collect();
    // From its end to a place as high up on the other side.
    let end = *l.last()?;
    let (low, high) = (net.sides[0].nearest(end).1, net.sides[2].nearest(end).1);
    let up = low / (low + high).max(1e-6);
    let to = net.sides[far].get(if far == 1 { up } else { 1.0 - up });
    let n = (((to - end).len() / 0.02).ceil() as usize).max(2);
    l.extend((1..=n).map(|i| net.on.snap(end.lerp(to, i as f64 / n as f64)).0));
    let last = l.len() - 1;
    l[0] = net.sides[s].along(net.sides[s].nearest(l[0]).0);
    l[last] = to;
    let mut l = Line::new(l).faired(0.012, 0.35, [false; 2]).p;
    let last = l.len() - 1;
    for p in &mut l[1..last] {
        *p = net.on.snap(*p).0;
    }
    if s == 1 {
        l.reverse();
    }
    let l = Line::new(l);
    // It needs room beside it, also to the rows that were drawn.
    let clear = |o: &Line, much: f64| {
        (0..=24).all(|i| o.nearest(l.get(f64::from(i) / 24.0)).1 > net.size * much)
    };
    (clear(&net.sides[0], 1.6) && clear(&net.sides[2], 1.6) && net.guides.iter().all(|g| clear(g, 2.0)))
        .then_some(l)
}

/// How far an edge can go back where another one comes near: `far` away, with
/// `gap` and `round` as what both want of either together. The gap is what
/// one sees, so the rounding gives way first. Gives the shares of the two.
fn share(far: f64, gap: f64, round: f64) -> [f64; 2] {
    let room = (far - LEFT).max(0.0);
    let own = if gap > 1e-9 { (room / gap).min(1.0) } else { 1.0 };
    [own.max(0.1), ((room - gap) / round.max(1e-9)).clamp(0.06, 1.0)]
}

/// The lesser of both shares.
fn least(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0].min(b[0]), a[1].min(b[1])]
}

/// One side, moved into its panel.
fn side(net: &Net, k: usize, holes: &[Line], over: &[[bool; 4]]) -> Moved {
    let l = &net.sides[k];
    let long = l.length();
    let on = net.on;
    // A place within the panel, `deep` behind one on this side.
    let across = (net.sides[(k + 1) % 4].length() + net.sides[(k + 3) % 4].length()) / 2.0;
    let deep = (0.025 / across.max(1e-6)).min(0.3);
    let [s0, s1, s2, s3] = &net.sides;
    let behind = |t: f64| -> V {
        let (x, y) = match k {
            0 => (t, deep),
            1 => (1.0 - deep, t),
            2 => (1.0 - t, 1.0 - deep),
            _ => (deep, 1.0 - t),
        };
        let (c00, c10, c11, c01) = (s0.get(0.0), s0.get(1.0), s2.get(0.0), s2.get(1.0));
        let p = s0.get(x) * (1.0 - y)
            + s2.get(1.0 - x) * y
            + s3.get(1.0 - y) * (1.0 - x)
            + s1.get(y) * x
            - (c00 * ((1.0 - x) * (1.0 - y))
                + c10 * (x * (1.0 - y))
                + c01 * ((1.0 - x) * y)
                + c11 * (x * y));
        on.snap(p).0
    };
    let across_from = (k + 2) % 4;
    let ways = fine(l, 0.010);
    let pts: Vec<V> = ways.iter().map(|s| l.along(*s)).collect();
    let n = pts.len();
    let (mut from, mut line): (Vec<f64>, Vec<V>) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for j in 0..n {
        let p = pts[j];
        let t1 = if j > 0 { (p - pts[j - 1]).unit() } else { (pts[1] - p).unit() };
        let t2 = if j + 1 < n { (pts[j + 1] - p).unit() } else { t1 };
        let along = (t1 + t2).unit();
        let way = behind(ways[j] / long) - p;
        let way = (way - along * way.dot(along)).unit();
        // Which way the panel faces there; on an edge of the shape its own
        // side of it counts.
        let m = on.snap(p + way * 0.006).1;
        let sign = m.cross(along).dot(way).signum();
        let step = mitre(m.cross(t1).unit() * sign, m.cross(t2).unit() * sign);
        // Where it runs on into the next panel it stays.
        let mut stays = 1.0f64;
        for r in &net.joined[k] {
            let t = ways[j] / long;
            let off = (r[0] - t).max(t - r[1]).max(0.0) * long;
            stays = stays.min(smooth(0.0, 0.016, off));
        }
        let (half, r) = (net.gap / 2.0, net.roll[0]);
        let both = if net.ends[across_from] == End::Gap { 2.0 } else { 1.0 };
        let mut much = share(net.sides[across_from].nearest(p).1, half * both, r * both);
        for (i, h) in holes.iter().enumerate().filter(|(i, _)| !over[*i][k]) {
            much = least(much, share(h.nearest(p).1, half, r + net.holes[i].roll[0]));
        }
        let q = on.snap(p + step * ((half * much[0] + r * much[1]) * stays)).0;
        // Inside a bend tighter than that the points would run back.
        if line.last().is_some_and(|b| (q - *b).dot(along) <= 1e-5) {
            continue;
        }
        from.push(ways[j]);
        line.push(q);
    }
    if line.len() < 2 {
        return Moved::stays(l);
    }
    let n = line.len();
    let (head, tail) = ((line[0] - line[1]).unit(), (line[n - 1] - line[n - 2]).unit());
    line.insert(0, on.snap(line[0] + head * PAST).0);
    line.push(on.snap(line[n] + tail * PAST).0);
    from.insert(0, -PAST);
    from.push(from[n] + PAST);
    let line = Line::new(line);
    Moved { to: line.at.clone(), from, line }
}

/// The outline of an opening, moved out into its panel by the radius of its
/// edge.
fn opening(net: &Net, i: usize, holes: &[Line], over: &[bool; 4]) -> Vec<V> {
    let l = &holes[i];
    let r = net.holes[i].roll[0];
    let on = net.on;
    let closed = (l.p[0] - l.p[l.p.len() - 1]).len() < 1e-6;
    let ways = fine(l, 0.010);
    let mut pts: Vec<V> = ways.iter().map(|s| l.along(*s)).collect();
    if closed {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return net.holes[i].line.clone();
    }
    let ways: Vec<V> = pts.iter().map(|p| on.snap(*p).1).collect();
    let step = |j: usize| -> (V, V) {
        let before = if j > 0 {
            pts[j] - pts[j - 1]
        } else if closed {
            pts[0] - pts[n - 1]
        } else {
            pts[1] - pts[0]
        };
        let after = if j + 1 < n {
            pts[j + 1] - pts[j]
        } else if closed {
            pts[0] - pts[n - 1]
        } else {
            before
        };
        (before.unit(), after.unit())
    };
    // Which side of the line the panel is on.
    let sign = if closed {
        let mid = pts.iter().fold(V::default(), |a, p| a + *p) * (1.0 / n as f64);
        let turn: f64 = (0..n)
            .map(|j| (pts[j] - mid).cross(pts[(j + 1) % n] - mid).dot(ways[j]))
            .sum();
        -turn.signum()
    } else {
        let deep = |p: V| {
            let far = (0..4).filter(|k| over[*k]).map(|k| net.sides[k].nearest(p).1);
            far.fold(f64::MAX, f64::min)
        };
        let vote: f64 = [n / 4, n / 2, n * 3 / 4]
            .into_iter()
            .map(|j| {
                let (t1, t2) = step(j);
                let w = ways[j].cross((t1 + t2).unit()).unit() * 0.012;
                deep(pts[j] + w) - deep(pts[j] - w)
            })
            .sum();
        if vote < 0.0 { -1.0 } else { 1.0 }
    };
    let mut out: Vec<V> = Vec::with_capacity(n + 1);
    for j in 0..n {
        let (p, (t1, t2)) = (pts[j], step(j));
        let go = mitre(ways[j].cross(t1).unit() * sign, ways[j].cross(t2).unit() * sign);
        let mut much = [1.0f64; 2];
        for k in (0..4).filter(|k| !over[*k]) {
            let shut = net.ends[k] == End::Gap;
            let (half, more) = if shut { (net.gap / 2.0, net.roll[0]) } else { (0.0, 0.0) };
            much = least(much, share(net.sides[k].nearest(p).1, half, r + more));
        }
        for (o, h) in holes.iter().enumerate().filter(|(o, _)| *o != i) {
            much = least(much, share(h.nearest(p).1, 0.0, r + net.holes[o].roll[0]));
        }
        let q = on.snap(p + go * (r * much[1])).0;
        if out.last().is_some_and(|b| (q - *b).dot((t1 + t2).unit()) <= 1e-5) {
            continue;
        }
        out.push(q);
    }
    if out.len() < 3 {
        return net.holes[i].line.clone();
    }
    if closed {
        out.push(out[0]);
    } else {
        // Well over the border it runs out over.
        let n = out.len();
        let (head, tail) = ((out[0] - out[1]).unit(), (out[n - 1] - out[n - 2]).unit());
        out.insert(0, out[0] + head * PAST);
        out.push(out[n] + tail * PAST);
    }
    out
}
