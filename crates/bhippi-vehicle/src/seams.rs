//! Makes a vehicle's shut lines fit each other before its panels are cut.
//!
//! Curves that should meet in one place are bent a little to do so, and where
//! a line that only two panels share turns a corner, the corner is rounded.

use crate::master::Master;
use crate::math::*;
use crate::shop::Shop;
use crate::spec::{Panel, Spec};
use crate::{Sides, sides};

/// A corner of a panel, between two drawn curves.
struct Corner<'a> {
    panel: usize,
    side: usize,
    at: V,
    names: [&'a str; 2],
}

fn corners<'a>(panels: &'a [Panel], all: &[Sides]) -> Vec<Corner<'a>> {
    let mut out = Vec::new();
    for (panel, (p, s)) in panels.iter().zip(all).enumerate() {
        for side in 0..4 {
            let next = (side + 1) % 4;
            let last = p.s[side].split('+').next_back().unwrap_or_default();
            let first = p.s[next].split('+').next().unwrap_or_default();
            if [last, first].iter().any(|n| matches!(*n, "@c" | "-" | "") || n.starts_with('~')) {
                continue;
            }
            out.push(Corner { panel, side, at: s.lines[next].p[0], names: [last, first] });
        }
    }
    out
}

fn same(a: [&str; 2], b: [&str; 2]) -> bool {
    a == b || a == [b[1], b[0]]
}

/// The one curve two corners share, and the other one of each.
fn shared<'a>(a: [&'a str; 2], b: [&'a str; 2]) -> Option<(&'a str, [&'a str; 2])> {
    if same(a, b) {
        return None;
    }
    for i in 0..2 {
        for j in 0..2 {
            if a[i] == b[j] {
                return Some((a[i], [a[1 - i], b[1 - j]]));
            }
        }
    }
    None
}

/// Corners that should be one place, as lists of their numbers.
fn groups(c: &[Corner<'_>]) -> Vec<Vec<usize>> {
    const NEAR: f64 = 0.008;
    const TRIANGLE: f64 = 0.030;
    let mut root: Vec<usize> = (0..c.len()).collect();
    fn top(root: &[usize], mut i: usize) -> usize {
        while root[i] != i {
            i = root[i];
        }
        i
    }
    // The closest first; two corners of one panel never become one.
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for a in 0..c.len() {
        for b in a + 1..c.len() {
            let d = (c[a].at - c[b].at).len();
            if d <= TRIANGLE && c[a].panel != c[b].panel {
                pairs.push((d, a, b));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (d, a, b) in pairs {
        {
            let one = same(c[a].names, c[b].names)
                || shared(c[a].names, c[b].names).is_some_and(|(_, rest)| {
                    // Three curves that cross in pairs close together.
                    d < NEAR
                        || c.iter().any(|o| {
                            same(o.names, rest)
                                && (o.at - c[a].at).len() < TRIANGLE
                                && (o.at - c[b].at).len() < TRIANGLE
                        })
                });
            if one {
                let (x, y) = (top(&root, a), top(&root, b));
                let of = |r: usize| -> Vec<usize> {
                    (0..c.len()).filter(|i| top(&root, *i) == r).map(|i| c[i].panel).collect()
                };
                if x != y && !of(x).iter().any(|p| of(y).contains(p)) {
                    root[x.max(y)] = x.min(y);
                }
            }
        }
    }
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); c.len()];
    for i in 0..c.len() {
        out[top(&root, i)].push(i);
    }
    out.retain(|g| !g.is_empty());
    out
}

/// Bends a curve so that it runs through `to`.
fn bend(line: &Line, m: &Master, to: V) -> Line {
    let (s0, off) = line.nearest(to);
    if off < 1e-6 {
        return line.clone();
    }
    let by = to - line.along(s0);
    let reach = (off * 10.0).clamp(0.05, 0.16).min(line.length() * 0.5);
    let mut p = Vec::with_capacity(line.p.len() + 1);
    let mut put = false;
    for (q, s) in line.p.iter().zip(&line.at) {
        if !put && *s >= s0 - 1e-6 {
            p.push(to);
            put = true;
            if *s < s0 + 1e-6 {
                continue;
            }
        }
        let f = 1.0 - smooth(0.0, reach, (s - s0).abs());
        if f <= 0.0 {
            p.push(*q);
            continue;
        }
        let mut r = m.snap(*q + by * f).0;
        if q.x == 0.0 {
            r.x = 0.0;
        }
        p.push(r);
    }
    if !put {
        p.push(to);
    }
    p.dedup_by(|a, b| (*a - *b).len() < 1e-6);
    Line::new(p)
}

/// Bends the drawn curves until those that nearly meet do meet.
fn gather(shop: &mut Shop, panels: &[Panel]) -> Result<Vec<Sides>, String> {
    let lay = |shop: &Shop| -> Result<Vec<Sides>, String> {
        (panels.iter()).map(|p| sides(shop, p).map_err(|e| format!("panel {}: {e}", p.n))).collect()
    };
    let mut all = lay(shop)?;
    for _ in 0..4 {
        let mut moved = 0.0f64;
        let list = corners(panels, &all);
        for g in groups(&list) {
            let mut names: Vec<&str> = g.iter().flat_map(|i| list[*i].names).collect();
            names.sort_unstable();
            names.dedup();
            if names.iter().any(|n| shop.lines.get(*n).is_none_or(|d| d.closed)) {
                continue;
            }
            // Each pair of curves counts once.
            let mut pairs: Vec<usize> = Vec::new();
            for i in &g {
                if !pairs.iter().any(|j| same(list[*i].names, list[*j].names)) {
                    pairs.push(*i);
                }
            }
            let mut to = V::default();
            for i in &pairs {
                to += list[*i].at * (1.0 / pairs.len() as f64);
            }
            // One that runs on past the place keeps its way.
            let through: Vec<&str> = (names.iter().copied())
                .filter(|n| {
                    let s = shop.lines[*n].line.nearest(to).0;
                    all.iter().any(|a| {
                        a.used.iter().any(|(_, name, from, end)| {
                            name.as_str() == *n && s > from + 0.012 && s < end - 0.012
                        })
                    })
                })
                .collect();
            if let [one] = through[..] {
                let l = &shop.lines[one].line;
                to = l.along(l.nearest(to).0);
            } else {
                let d = &shop.lines[names[0]];
                to = shop.master(Some(&d.on))?.snap(to).0;
            }
            for n in &names {
                if through.len() == 1 && through[0] == *n {
                    continue;
                }
                let d = &shop.lines[*n];
                let off = d.line.nearest(to).1;
                if off < 1e-5 {
                    continue;
                }
                moved = moved.max(off);
                let line = bend(&d.line, shop.master(Some(&d.on))?, to);
                if let Some(d) = shop.lines.get_mut(*n) {
                    d.line = line;
                }
            }
        }
        if moved < 5e-5 {
            break;
        }
        all = lay(shop)?;
    }
    Ok(all)
}

/// A bend from `a` to `b`, which are left and reached along `ta` and `tb`.
pub(crate) fn arc(a: V, ta: V, b: V, tb: V, reach: f64, m: &Master) -> Line {
    let half = ta.dot(tb).clamp(-1.0, 1.0).acos() / 2.0;
    let h = 4.0 / 3.0 * (half / 2.0).tan() / half.tan().max(1e-6) * reach;
    let h = if half < 1e-3 { reach * 0.667 } else { h };
    let (p1, p2) = (a + ta * h, b - tb * h);
    let n = 24;
    let p = (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let q =
                a * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + b * (t * t * t);
            if i == 0 || i == n { q } else { m.snap(q).0 }
        })
        .collect();
    Line::new(p)
}

/// Rounds the corners of lines that only two panels share.
fn round(shop: &Shop, panels: &[Panel], all: &mut [Sides]) -> Result<(), String> {
    struct Turn {
        /// Panels that turn here within a side: panel, side, which turn.
        within: Vec<(usize, usize, usize)>,
        /// The panel that has a corner here, and the side that ends in it.
        corner: Option<(usize, usize)>,
        at: V,
        names: [String; 2],
    }
    let list = corners(panels, all);
    let mut turns: Vec<Turn> = Vec::new();
    for (i, p) in panels.iter().enumerate() {
        for k in 0..4 {
            let names: Vec<&str> = p.s[k].split('+').collect();
            for (n, t) in all[i].turns[k].iter().enumerate() {
                let pair = [names[n], names[n + 1]];
                let at = all[i].lines[k].get(*t);
                if let Some(t) = turns
                    .iter_mut()
                    .find(|t| (t.at - at).len() < 0.002 && same([&t.names[0], &t.names[1]], pair))
                {
                    t.within.push((i, k, n));
                    continue;
                }
                let near: Vec<&Corner<'_>> =
                    list.iter().filter(|c| (c.at - at).len() < 0.012).collect();
                let own = near.iter().filter(|c| same(c.names, pair)).count();
                if near.len() > own || own > 1 {
                    continue;
                }
                turns.push(Turn {
                    within: vec![(i, k, n)],
                    corner: near.first().map(|c| (c.panel, c.side)),
                    at,
                    names: pair.map(String::from),
                });
            }
        }
    }
    for t in &turns {
        if t.within.len() + usize::from(t.corner.is_some()) < 2 {
            continue;
        }
        let (i, k, n) = t.within[0];
        let line = all[i].lines[k].clone();
        let s = all[i].turns[k][n] * line.length();
        let before = (line.along(s) - line.along(s - 0.015)).unit();
        let after = (line.along(s + 0.015) - line.along(s)).unit();
        let half = before.dot(after).clamp(-1.0, 1.0).acos() / 2.0;
        if half < 0.02 {
            continue;
        }
        // As far as every panel here has room for it.
        let mut reach = (0.045 * half.tan()).clamp(0.030, 0.065);
        for (i, k, n) in &t.within {
            let (l, turns) = (&all[*i].lines[*k], &all[*i].turns[*k]);
            let s = turns[*n] * l.length();
            let lo = if *n > 0 { turns[*n - 1] * l.length() } else { 0.0 };
            let hi = turns.get(*n + 1).map_or(l.length(), |t| t * l.length());
            reach = reach.min((s - lo) * 0.42).min((hi - s) * 0.42);
        }
        if let Some((q, side)) = t.corner {
            for k in [side, (side + 1) % 4] {
                reach = reach.min(all[q].lines[k].length() * 0.42);
            }
        }
        if reach < 0.008 {
            continue;
        }
        let m = shop.master(panels[i].on.as_deref())?;
        let (a, b) = (line.along(s - reach), line.along(s + reach));
        let bow = arc(a, line.tangent(s - reach), b, line.tangent(s + reach), reach, m);
        let middle = bow.length() / 2.0;
        let (first, second) = (bow.part(0.0, middle), bow.part(middle, bow.length()));
        let whole = |s: Line, p: Vec<V>| -> Vec<V> {
            let mut out = s.p;
            out.pop();
            out.extend(p);
            out
        };
        for (i, k, n) in &t.within {
            let l = all[*i].lines[*k].clone();
            let s = all[*i].turns[*k][*n] * l.length();
            // It may run along here the other way.
            let same_way = (l.along(s - reach) - a).len() < (l.along(s - reach) - b).len();
            let mut p = bow.p.clone();
            if !same_way {
                p.reverse();
            }
            let head = l.part(0.0, s - reach);
            let tail = l.part(s + reach, l.length());
            let at = head.length() + middle;
            let mut p = whole(head, p);
            p.pop();
            p.extend(tail.p);
            let new = Line::new(p);
            // The other turns keep their places.
            let old = all[*i].turns[*k].clone();
            all[*i].turns[*k] = (old.iter().enumerate())
                .map(|(j, t)| {
                    let s0 = t * l.length();
                    let s = match j.cmp(n) {
                        std::cmp::Ordering::Less => s0,
                        std::cmp::Ordering::Equal => at,
                        std::cmp::Ordering::Greater => s0 + new.length() - l.length(),
                    };
                    s / new.length()
                })
                .collect();
            all[*i].lines[*k] = new;
        }
        if let Some((q, side)) = t.corner {
            let next = (side + 1) % 4;
            let (l, o) = (all[q].lines[side].clone(), all[q].lines[next].clone());
            let end = l.part(0.0, l.length() - reach);
            let start = o.part(reach, o.length());
            let last = end.p[end.p.len() - 1];
            let (mut into, mut on) = (first.p.clone(), second.p.clone());
            if (last - a).len() > (last - b).len() {
                into = second.p.iter().rev().copied().collect();
                on = first.p.iter().rev().copied().collect();
            }
            let (long, other) = (l.length(), o.length());
            let line = Line::new(whole(end, into));
            let grown = line.length();
            all[q].turns[side].iter_mut().for_each(|t| *t *= long / grown);
            all[q].lines[side] = line;
            on.pop();
            on.extend(start.p);
            let line = Line::new(on);
            let grown = line.length();
            all[q].turns[next].iter_mut().for_each(|t| *t = 1.0 - (1.0 - *t) * other / grown);
            all[q].lines[next] = line;
        }
        all[i].bows.push(bow);
    }
    Ok(())
}

/// Where two panels are one piece of metal, neither has an edge.
fn weld(shop: &Shop, spec: &Spec, all: &mut [Sides]) -> Result<(), String> {
    const NEAR: f64 = 0.0015;
    let find = |name: &String| {
        (spec.panels.iter().position(|p| p.n == *name))
            .ok_or_else(|| format!("`join` names the panel {name}, which is not there"))
    };
    for pair in &spec.join {
        let ids = [find(&pair[0])?, find(&pair[1])?];
        let mut any = false;
        for (i, o) in [(ids[0], ids[1]), (ids[1], ids[0])] {
            let other = all[o].lines.clone();
            let beside = |p: V| other.iter().any(|l| l.nearest(p).1 < NEAR);
            for k in 0..4 {
                let l = all[i].lines[k].clone();
                let n = ((l.length() / 0.004).ceil() as usize).max(8);
                let at = |j: usize| l.length() * j as f64 / n as f64;
                let mut from: Option<usize> = None;
                for j in 0..=n + 1 {
                    if j <= n && beside(l.along(at(j))) {
                        from.get_or_insert(j);
                    } else if let Some(f) = from.take() {
                        let (mut a, mut b) = (at(f), at(j - 1));
                        if b - a < 0.03 {
                            continue;
                        }
                        // On round the tip of a window, whose trim covers
                        // the place where the gap ends.
                        for t in &shop.tips {
                            if (l.along(a) - t.at).len() < 0.012 {
                                a = (a - TIP).max(0.0);
                            }
                            if (l.along(b) - t.at).len() < 0.012 {
                                b = (b + TIP).min(l.length());
                            }
                        }
                        any = true;
                        all[i].joined[k].push([a / l.length(), b / l.length()]);
                    }
                }
            }
            // The other line that runs into the same tip.
            for k in 0..4 {
                let (j, l) = ((k + 1) % 4, all[i].lines[k].clone());
                let end = l.p[l.p.len() - 1];
                if !shop.tips.iter().any(|t| (t.at - end).len() < 0.012) {
                    continue;
                }
                let o = &all[i].lines[j];
                let (off, on) = (TIP / l.length(), TIP / o.length());
                let last = all[i].joined[k].iter().any(|r| r[1] > 0.999);
                let first = all[i].joined[j].iter().any(|r| r[0] < 0.001);
                if first && !last {
                    all[i].joined[k].push([1.0 - off, 1.0]);
                } else if last && !first {
                    all[i].joined[j].push([0.0, on]);
                }
            }
        }
        if !any {
            return Err(format!(
                "the panels {} and {} share no line to be joined at",
                pair[0], pair[1]
            ));
        }
    }
    Ok(())
}

/// How far round a window's tip the metal has no edge.
const TIP: f64 = 0.022;

/// The sides of all panels, fitted to each other.
pub(crate) fn fit(shop: &mut Shop, spec: &Spec) -> Result<Vec<Sides>, String> {
    let mut all = gather(shop, &spec.panels)?;
    shop.loops(spec)?;
    round(shop, &spec.panels, &mut all)?;
    weld(shop, spec, &mut all)?;
    shop.sides = (spec.panels.iter().zip(&all))
        .map(|(p, s)| (p.n.clone(), (s.lines.clone(), p.on.clone())))
        .collect();
    Ok(all)
}
