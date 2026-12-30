//! What the parts are made from: the masters, the lines drawn on them, and
//! four-sided cloths that fill an outline.

use std::collections::{BTreeMap, HashMap};

use crate::master::{ArchAt, Master};
use crate::math::*;
use crate::mesh::Geo;
use crate::panel::crossing;
use crate::seams::arc;
use crate::spec::{Curve, Part, Press, Side, Spec};

#[derive(Clone)]
pub(crate) struct Drawn {
    pub line: Line,
    pub closed: bool,
    pub on: String,
}

pub(crate) struct Shop {
    pub masters: HashMap<String, Master>,
    pub lines: BTreeMap<String, Drawn>,
    /// The corners of outlines that several curves enclose, before they were
    /// rounded: the place, and both curves on from there.
    pub tips: Vec<Tip>,
    /// Where the lamps made so far give their light.
    pub lights: std::cell::RefCell<Vec<crate::Light>>,
    /// Places to look from that things of their own bring along.
    pub views: std::cell::RefCell<Vec<crate::spec::Look>>,
    /// Lamps that have a light of their own for a signal.
    pub signals: Signals,
    /// How much further apart the places along its strips lie than on a car:
    /// a lorry is made of larger pieces.
    pub coarse: f64,
    /// How large each panel and part is, when somebody asks ([`crate::counts`]).
    pub counts: std::cell::RefCell<Option<Vec<crate::Count>>>,
    /// The four borders of each panel, once they are fitted to each other,
    /// and which master it lies on.
    pub sides: HashMap<String, ([Line; 4], Option<String>)>,
    /// The door handles that have a hollow of their own in the door: their
    /// places, exactly as they were written.
    pub cups: std::collections::HashSet<[u64; 2]>,
}

pub(crate) struct Tip {
    pub at: V,
    pub ways: [Line; 2],
    pub on: String,
}

/// Which ends have indicators of their own (front, rear), and whether the
/// brake has: else the strips do that as well.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Signals {
    pub turn: [bool; 2],
    pub brake: bool,
}

impl Signals {
    fn of(spec: &Spec) -> Signals {
        let mut s = Signals::default();
        for p in &spec.parts {
            let Part::Lamp { dir, items, .. } = p else { continue };
            if dir[2].abs() < dir[0].abs() {
                continue;
            }
            let rear = dir[2] < 0.0;
            for i in items {
                let plain = i.f.is_empty();
                if (plain && i.m == "led_amber") || i.f.contains("turn") {
                    s.turn[usize::from(rear)] = true;
                }
                let stands = matches!(i.i.as_str(), "cells" | "bulb" | "block");
                if rear && ((plain && stands && i.m == "led_red") || i.f.contains("brake")) {
                    s.brake = true;
                }
            }
        }
        s
    }
}

/// Where each axle's arch is.
pub(crate) fn arches(spec: &Spec) -> Vec<ArchAt> {
    spec.axles.iter().map(|a| ArchAt { z: a.z, y: a.r + a.arch_up, r: a.arch }).collect()
}

impl Shop {
    /// Notes how many quads a panel or a part has and which of them are
    /// folded, for whoever asked.
    pub fn count(&self, what: impl FnOnce() -> [String; 2], g: &Geo) {
        if let Some(all) = self.counts.borrow_mut().as_mut() {
            let [what, kind] = what();
            all.push(crate::Count { what, kind, quads: g.q.len(), folds: crate::folds::of(g) });
        }
    }
    /// The same for a panel, whose folds were looked for already.
    pub fn count_panel(&self, name: &str, g: &Geo, folds: Vec<crate::Fold>) {
        if let Some(all) = self.counts.borrow_mut().as_mut() {
            let what = format!("panel {name}");
            all.push(crate::Count { what, kind: String::new(), quads: g.q.len(), folds });
        }
    }
    pub fn new(spec: &Spec) -> Result<Shop, String> {
        let arches = arches(spec);
        let mut masters = HashMap::new();
        let mut press = spec.press.clone();
        for f in &mut press {
            let Some(name) = &f.c else { continue };
            let c = spec
                .curves
                .get(name)
                .ok_or_else(|| format!("a pressing names the curve {name}, which is not there"))?;
            f.v = c
                .v
                .ok_or_else(|| format!("the pressing's curve {name} must be drawn from a side"))?;
            f.p = c.p.iter().filter(|a| a.len() > 1).map(|a| [a[0], a[1]]).collect();
        }
        for (name, m) in &spec.masters {
            let on = |p: &&Press| p.on == *name;
            let plain: Vec<&Press> = press.iter().filter(on).filter(|p| p.only.is_none()).collect();
            masters.insert(name.clone(), Master::new(m, &plain, &arches)?);
            let mut only: Vec<&String> =
                press.iter().filter(on).filter_map(|p| p.only.as_ref()).collect();
            only.sort();
            only.dedup();
            for o in only {
                let own: Vec<&Press> = press
                    .iter()
                    .filter(on)
                    .filter(|p| p.only.as_ref().is_none_or(|x| x == o))
                    .collect();
                masters.insert(o.clone(), Master::new(m, &own, &arches)?);
            }
        }
        let mut shop = Shop {
            masters,
            lines: BTreeMap::new(),
            tips: Vec::new(),
            lights: Default::default(),
            views: Default::default(),
            signals: Signals::of(spec),
            coarse: if spec.quad > 0.035 { spec.quad / 0.022 } else { 1.0 },
            counts: Default::default(),
            sides: Default::default(),
            cups: Default::default(),
        };
        for (name, c) in spec.curves.iter().filter(|c| c.1.around.is_empty()) {
            let on = c.on.clone().unwrap_or_else(|| "body".into());
            let line = shop.lay(c, &on).map_err(|e| format!("curve {name}: {e}"))?;
            shop.lines.insert(name.clone(), Drawn { line, closed: c.closed, on });
        }
        // Arches, as closed outlines that run down past the sill.
        if shop.masters.contains_key("body") {
            for (k, a) in spec.axles.iter().enumerate().filter(|(_, a)| !a.open) {
                let name = format!("arch{k}");
                if shop.lines.contains_key(&name) {
                    continue;
                }
                let y = a.r + a.arch_up;
                let mut p: Vec<Vec<f64>> = Vec::new();
                let n = 40;
                for i in 0..=n {
                    let t = (i as f64 / n as f64) * std::f64::consts::PI;
                    let (s, c) = t.sin_cos();
                    let e = 2.0 / a.square.max(0.5);
                    p.push(vec![
                        a.z + a.arch * c.signum() * c.abs().powf(e),
                        y + a.arch * s.abs().powf(e),
                    ]);
                }
                p.push(vec![a.z - a.arch * 0.995, y - a.arch * 0.5]);
                p.push(vec![a.z - a.arch * 0.97, -0.05]);
                p.push(vec![a.z + a.arch * 0.97, -0.05]);
                p.push(vec![a.z + a.arch * 0.995, y - a.arch * 0.5]);
                let c = Curve { v: Some(Side::S), p, closed: true, lin: true, ..Curve::default() };
                let line = shop.lay(&c, "body").map_err(|e| format!("{name}: {e}"))?;
                shop.lines.insert(name, Drawn { line, closed: true, on: "body".into() });
            }
        }
        Ok(shop)
    }

    pub fn master(&self, name: Option<&str>) -> Result<&Master, String> {
        let name = name.unwrap_or("body");
        self.masters.get(name).ok_or_else(|| {
            let mut all: Vec<&str> = self.masters.keys().map(String::as_str).collect();
            all.sort_unstable();
            format!("there is no master called {name}; there are: {}", all.join(", "))
        })
    }

    pub fn line(&self, name: &str) -> Result<&Drawn, String> {
        self.lines.get(name).ok_or_else(|| {
            let all: Vec<&str> = self.lines.keys().map(String::as_str).collect();
            format!("there is no curve called {name}; there are: {}", all.join(", "))
        })
    }

    /// The outlines that several curves enclose. They come last, when the
    /// curves lie where they belong.
    pub fn loops(&mut self, spec: &Spec) -> Result<(), String> {
        for (name, c) in spec.curves.iter().filter(|c| !c.1.around.is_empty()) {
            let (d, tips) = self.enclosed(c).map_err(|e| format!("curve {name}: {e}"))?;
            self.lines.insert(name.clone(), d);
            self.tips.extend(tips);
        }
        Ok(())
    }

    fn enclosed(&self, c: &Curve) -> Result<(Drawn, Vec<Tip>), String> {
        let list = c.around.iter().map(|n| self.line(n)).collect::<Result<Vec<_>, _>>()?;
        let n = list.len();
        if n < 2 {
            return Err("a loop needs two curves or more".into());
        }
        let on = c.on.clone().unwrap_or_else(|| list[0].on.clone());
        let m = self.master(Some(&on))?;
        // The part of each curve between its neighbours, all going round. Lines
        // that were moved may cross in a second place: they meet close to
        // where the plain ones did.
        let reach = c.inset.iter().fold(0.0f64, |a, w| a.max(w.abs())) * 12.0 + 0.05;
        let cut = |lines: &[Line], was: Option<&[Line]>| -> Vec<Line> {
            let whole = lines[0].length();
            // Where each meets the next: the way along both.
            let meet: Vec<(f64, f64)> = if n == 2 {
                let half = whole / 2.0;
                let one = crossing(&lines[0].part(0.0, half), &lines[1]);
                let two = crossing(&lines[0].part(half, whole), &lines[1]);
                vec![(two.0 + half, two.1), (one.1, one.0)]
            } else {
                (0..n)
                    .map(|k| {
                        let (l, next) = (&lines[k], &lines[(k + 1) % n]);
                        let Some(was) = was else {
                            let c = crossing(l, next);
                            return (c.0, c.1);
                        };
                        let at = l.nearest(was[k].get(1.0)).0;
                        let from = (at - reach).max(0.0);
                        let c = crossing(&l.part(from, (at + reach).min(l.length())), next);
                        (c.0 + from, c.1)
                    })
                    .collect()
            };
            (0..n)
                .map(|k| {
                    let (a, b) = (meet[(k + n - 1) % n].1, meet[k].0);
                    let mut l = lines[k].part(a.min(b), a.max(b));
                    if a > b {
                        l.p.reverse();
                        l = Line::new(l.p);
                    }
                    l
                })
                .collect()
        };
        let mut lines: Vec<Line> = list.iter().map(|d| d.line.clone()).collect();
        let plain = cut(&lines, None);
        let mut tips = Vec::new();
        for k in 0..n {
            let (a, b) = (&plain[k], &plain[(k + 1) % n]);
            if a.length() < 0.02 || b.length() < 0.02 {
                return Err(format!("{} has next to no length in it", c.around[k]));
            }
            let mut back = a.part((a.length() - 0.08).max(0.0), a.length()).p;
            back.reverse();
            tips.push(Tip {
                at: a.p[a.p.len() - 1].lerp(b.p[0], 0.5),
                ways: [Line::new(back), b.part(0.0, 0.08f64.min(b.length()))],
                on: on.clone(),
            });
        }
        if c.inset.iter().any(|w| *w != 0.0) {
            let all: Vec<V> = plain.iter().flat_map(|l| l.even(24)).collect();
            let mid = all.iter().fold(V::default(), |a, p| a + *p) * (1.0 / all.len() as f64);
            for k in 0..n {
                let by = c.inset.get(k).copied().unwrap_or(0.0);
                if by == 0.0 {
                    continue;
                }
                let across = |l: &Line, s: f64| m.snap(l.along(s)).1.cross(l.tangent(s)).unit();
                let used = &plain[k];
                let sum: f64 = (0..=12)
                    .map(|i| used.length() * f64::from(i) / 12.0)
                    .map(|s| across(used, s).dot(mid - used.along(s)))
                    .sum();
                let ahead = used.tangent(used.length() / 2.0);
                let l = &lines[k];
                let same = l.tangent(l.nearest(used.get(0.5)).0).dot(ahead) >= 0.0;
                let by = by * if (sum >= 0.0) == same { 1.0 } else { -1.0 };
                let p = l.p.iter().zip(&l.at).map(|(p, s)| m.snap(*p + across(l, *s) * by).0);
                let even = Line::new(p.collect()).faired(0.0035, 0.30, [false; 2]);
                lines[k] = Line::new(even.p.iter().map(|p| m.snap(*p).0).collect());
            }
        }
        let parts = cut(&lines, Some(&plain));
        let mut p: Vec<V> = Vec::new();
        // The corners: cut both ways off and bend across.
        let mut trim = vec![[0.0f64; 2]; n];
        let mut bows: Vec<Vec<V>> = Vec::new();
        for k in 0..n {
            let (a, b) = (&parts[k], &parts[(k + 1) % n]);
            let (ta, tb) = (a.tangent(a.length()), b.tangent(0.0));
            let half = ta.dot(tb).clamp(-1.0, 1.0).acos() / 2.0;
            let off = (c.r * half.tan()).min(a.length() * 0.45).min(b.length() * 0.45);
            if off < 1e-4 {
                bows.push(vec![a.p[a.p.len() - 1].lerp(b.p[0], 0.5)]);
                continue;
            }
            trim[k][1] = off;
            trim[(k + 1) % n][0] = off;
            let (s, t) = (a.length() - off, off);
            bows.push(arc(a.along(s), a.tangent(s), b.along(t), b.tangent(t), off, m).p);
        }
        for k in 0..n {
            let l = parts[k].part(trim[k][0], parts[k].length() - trim[k][1]);
            p.extend(l.p);
            p.extend(&bows[k]);
        }
        p.dedup_by(|a, b| (*a - *b).len() < 1e-5);
        while p.len() > 3 && (p[p.len() - 1] - p[0]).len() < 1e-5 {
            p.pop();
        }
        p.push(p[0]);
        Ok((Drawn { line: Line::new(p), closed: true, on }, tips))
    }

    /// A drawn curve, on the surface.
    fn lay(&self, c: &Curve, on: &str) -> Result<Line, String> {
        let m = self.master(Some(on))?;
        let flat = dense(c)?;
        let mut p: Vec<V> = match c.v {
            Some(side) if !c.closed => m.drawn(side, &flat),
            Some(side) => flat.iter().map(|a| m.seen(side, a.x, a.y).0).collect(),
            None => flat.iter().map(|a| m.snap(*a).0).collect(),
        };
        for (q, a) in p.iter_mut().zip(&flat) {
            // Points drawn in the middle stay in the middle.
            let x = match c.v {
                Some(Side::S) => 1.0,
                _ => a.x,
            };
            if x.abs() < 1e-9 {
                q.x = 0.0;
            }
        }
        p.dedup_by(|a, b| (*a - *b).len() < 1e-6);
        if c.closed && p.len() > 2 {
            let first = p[0];
            let last = p.len() - 1;
            if (p[last] - first).len() > 1e-6 {
                p.push(first);
            } else {
                p[last] = first;
            }
        }
        if p.len() < 2 {
            return Err("it has no length on the surface".into());
        }
        let mut line = Line::new(p);
        // In a hollow of the surface a line that was drawn a little above it
        // comes down now on the one side, now on the other, in small waves.
        // Made even it lies close to the surface, and stays even on it.
        let corners = c.p.iter().any(|a| a.len() > if c.v.is_some() { 2 } else { 3 });
        if !c.closed && !c.lin && !corners {
            let middle = |p: V| p.x.abs() < 1e-9 && c.v != Some(Side::S);
            let ends = [middle(line.p[0]), middle(line.p[line.p.len() - 1])];
            for _ in 0..2 {
                let even = line.faired(0.0035, 0.30, ends);
                let last = even.p.len() - 1;
                let on = (even.p.iter().enumerate()).map(|(i, p)| {
                    let mut q = if i == 0 || i == last { *p } else { m.snap(*p).0 };
                    if i == 0 && ends[0] || i == last && ends[1] {
                        q = m.snap(q).0;
                        q.x = 0.0;
                    }
                    q
                });
                line = Line::new(on.collect());
            }
        }
        Ok(line)
    }
}

/// A curve's points close together, corners rounded, before it is laid on.
fn dense(c: &Curve) -> Result<Vec<V>, String> {
    let need = if c.v.is_some() { 2 } else { 3 };
    if c.p.len() < 2 || c.p.iter().any(|p| p.len() < need) {
        return Err(format!("it needs at least two points of {need} numbers"));
    }
    let p: Vec<V> =
        c.p.iter()
            .map(|a| if need == 2 { v(a[0], a[1], 0.0) } else { v(a[0], a[1], a[2]) })
            .collect();
    let round: Vec<Option<f64>> = c.p.iter().map(|a| a.get(need).copied()).collect();
    let corners: Vec<bool> = round.iter().map(|r| r.is_some() || c.lin).collect();
    let per = (240 / p.len()).clamp(8, 40);
    // One that starts or ends in the middle crosses it without a kink.
    let middle = |q: &V| c.v != Some(Side::S) && !c.lin && q.x.abs() < 1e-9;
    let ends = [middle(&p[0]), middle(&p[p.len() - 1])];
    let line = spline_from(&p, &corners, c.closed, per, ends);
    if !round.iter().any(|r| r.is_some_and(|r| r > 0.0)) {
        // One with many points was measured, and waves a little.
        let measured = p.len() >= 7 && !c.closed && !corners.iter().any(|c| *c);
        if measured {
            return Ok(Line::new(line).faired(0.0022, 0.42, ends).p);
        }
        return Ok(line);
    }
    // Round the corners: cut both ways off and bend across.
    let l = Line::new(line);
    let n = p.len();
    let total = l.length();
    let mut cuts: Vec<(f64, f64, V)> = Vec::new();
    for (i, r) in round.iter().enumerate() {
        let Some(r) = r.filter(|r| *r > 0.0) else { continue };
        if !c.closed && (i == 0 || i == n - 1) {
            continue;
        }
        cuts.push((l.at[i * per], r, p[i]));
    }
    // Two that stand closer together than they are round share the way there.
    let all = cuts.clone();
    for k in 0..all.len() {
        let j = (k + 1) % all.len();
        if all.len() < 2 || (j == 0 && !c.closed) {
            continue;
        }
        let far = if j > k { all[j].0 - all[k].0 } else { all[j].0 + total - all[k].0 };
        let share = far / (all[k].1 + all[j].1);
        if share < 1.0 {
            for i in [k, j] {
                cuts[i].1 = cuts[i].1.min(all[i].1 * share);
            }
        }
    }
    let mut out: Vec<V> = Vec::new();
    let bend = |s: f64, r: f64, k: V| -> Vec<V> {
        let wrap = |s: f64| if c.closed { s.rem_euclid(total) } else { s.clamp(0.0, total) };
        let (a, b) = (l.along(wrap(s - r)), l.along(wrap(s + r)));
        (0..=8)
            .map(|i| {
                let t = i as f64 / 8.0;
                a.lerp(k, t).lerp(k.lerp(b, t), t)
            })
            .collect()
    };
    let mut at = 0.0;
    let mut end = total;
    if let Some((s, r, k)) = cuts.first().copied()
        && s < 1e-9
    {
        // The start itself is a rounded corner of a closed line.
        let b = bend(s, r, k);
        out.extend(&b[4..]);
        at = r;
        end = total - r;
        cuts.remove(0);
        for (s, r, k) in &cuts {
            out.extend(between(&l, at, s - r));
            out.extend(bend(*s, *r, *k));
            at = s + r;
        }
        out.extend(between(&l, at, end));
        out.extend(&b[..=4]);
        return Ok(out);
    }
    for (s, r, k) in &cuts {
        out.extend(between(&l, at, s - r));
        out.extend(bend(*s, *r, *k));
        at = s + r;
    }
    out.extend(between(&l, at, end));
    Ok(out)
}

fn between(l: &Line, a: f64, b: f64) -> Vec<V> {
    if b <= a { Vec::new() } else { l.part(a, b).p }
}

/// An outline cut into bottom, right, top and left, each going round. An
/// open outline starts and ends in the middle of the vehicle. `dir` is the
/// way it faces.
pub(crate) fn quarters(d: &Drawn, m: &Master, dir: V) -> Result<[Line; 4], String> {
    let up = if dir.y.abs() > 0.8 { Z } else { Y };
    let right = up.cross(dir).unit();
    let up = dir.cross(right).unit();
    let mut p = Line::new(d.line.p.clone()).even(240);
    if d.closed {
        p.pop();
    }
    let flat = |p: V| [p.dot(right), p.dot(up)];
    let q: Vec<[f64; 2]> = p.iter().map(|p| flat(*p)).collect();
    let turn: f64 = (0..q.len())
        .map(|i| {
            let (a, b) = (q[i], q[(i + 1) % q.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    let (mut p, mut q) = (p, q);
    if turn < 0.0 {
        p.reverse();
        q.reverse();
    }
    let n = p.len();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for a in &q {
        for k in 0..2 {
            lo[k] = lo[k].min(a[k]);
            hi[k] = hi[k].max(a[k]);
        }
    }
    // An open half: its middle is on the vehicle's middle line.
    let open_right = !d.closed && (q[0][0] - lo[0]).abs() < (q[0][0] - hi[0]).abs();
    let mid_x = if d.closed {
        (lo[0] + hi[0]) / 2.0
    } else if open_right {
        lo[0]
    } else {
        hi[0]
    };
    let half_x = if d.closed { (hi[0] - lo[0]) / 2.0 } else { hi[0] - lo[0] };
    let mid = [mid_x, (lo[1] + hi[1]) / 2.0];
    let half = [half_x.max(1e-9), ((hi[1] - lo[1]) / 2.0).max(1e-9)];
    let angle = |a: [f64; 2]| ((a[1] - mid[1]) / half[1]).atan2((a[0] - mid[0]) / half[0]);
    let step = (n / 60).max(1);
    let bend = |i: usize| -> f64 {
        if !d.closed && (i < step || i + step >= n) {
            return 0.0;
        }
        // As it is seen: a crease that the outline crosses is no corner.
        let at = |i: usize| v(q[i % n][0], q[i % n][1], 0.0);
        let (a, b, c) = (at(i + n - step), at(i), at(i + step));
        1.0 - (b - a).unit().dot((c - b).unit())
    };
    let corner = |want: f64| -> usize {
        let off = |i: usize| {
            let d = (angle(q[i]) - want).rem_euclid(std::f64::consts::TAU);
            d.min(std::f64::consts::TAU - d)
        };
        let near = (0..n).min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(0);
        (0..n)
            .filter(|i| off(*i) < 0.65 && bend(*i) > 0.1)
            .max_by(|a, b| (bend(*a) - off(*a) * 0.3).total_cmp(&(bend(*b) - off(*b) * 0.3)))
            .unwrap_or(near)
    };
    use std::f64::consts::FRAC_PI_4;
    let run = |a: usize, b: usize| -> Line {
        let b = if b <= a { b + n } else { b };
        Line::new((a..=b).map(|i| p[i % n]).collect())
    };
    if d.closed {
        let c = [-3.0, -1.0, 1.0, 3.0].map(|k| corner(k * FRAC_PI_4));
        let order_ok = (0..4).all(|k| c[k] != c[(k + 1) % 4]);
        if !order_ok {
            return Err("two corners of the outline fall together".into());
        }
        return Ok([run(c[0], c[1]), run(c[1], c[2]), run(c[2], c[3]), run(c[3], c[0])]);
    }
    // Anticlockwise, a right half runs from the lower to the upper end.
    let middle = |a: V, b: V| -> Line {
        let p: Vec<V> = (0..=24)
            .map(|i| {
                let mut q = m.snap(a.lerp(b, i as f64 / 24.0)).0;
                q.x = 0.0;
                q
            })
            .collect();
        let mut l = p;
        l[0] = a;
        l[24] = b;
        Line::new(l)
    };
    if open_right {
        let (c1, c2) = (corner(-FRAC_PI_4), corner(FRAC_PI_4));
        if c1 == 0 || c2 <= c1 || c2 == n - 1 {
            return Err("the corners of the half outline were not found".into());
        }
        Ok([run(0, c1), run(c1, c2), run(c2, n - 1), middle(p[n - 1], p[0])])
    } else {
        let (c1, c2) = (corner(3.0 * FRAC_PI_4), corner(-3.0 * FRAC_PI_4));
        if c1 == 0 || c2 <= c1 || c2 == n - 1 {
            return Err("the corners of the half outline were not found".into());
        }
        // Bottom from left to right, right side is the middle.
        Ok([run(c2, n - 1), middle(p[n - 1], p[0]), run(0, c1), run(c1, c2)])
    }
}

/// A cloth over an outline: places by (u, v) from lower left to upper right.
pub(crate) struct Cloth {
    n: [usize; 2],
    p: Vec<V>,
    m: Vec<V>,
    /// Mean size across and up.
    pub size: [f64; 2],
}

impl Cloth {
    pub fn new(sides: &[Line; 4], m: &Master) -> Cloth {
        Cloth::over(sides, |q| m.snap(q))
    }
    /// One that only its outline holds, whatever the surface does between.
    pub fn bare(sides: &[Line; 4]) -> Cloth {
        Cloth::over(sides, |q| (q, Y))
    }
    fn over(sides: &[Line; 4], lay: impl Fn(V) -> (V, V)) -> Cloth {
        let n = [36, 20];
        let mut top = sides[2].p.clone();
        top.reverse();
        let mut left = sides[3].p.clone();
        left.reverse();
        let (b, r, t, l) = (&sides[0], &sides[1], Line::new(top), Line::new(left));
        let size = [(b.length() + t.length()) / 2.0, (r.length() + l.length()) / 2.0];
        let (mut p, mut normal) = (Vec::new(), Vec::new());
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                let (x, y) = (i as f64 / n[0] as f64, j as f64 / n[1] as f64);
                let q = b.get(x) * (1.0 - y) + t.get(x) * y + l.get(y) * (1.0 - x) + r.get(y) * x
                    - (b.get(0.0) * ((1.0 - x) * (1.0 - y))
                        + b.get(1.0) * (x * (1.0 - y))
                        + t.get(0.0) * ((1.0 - x) * y)
                        + t.get(1.0) * (x * y));
                let (s, k) = lay(q);
                p.push(s);
                normal.push(k);
            }
        }
        Cloth { n, p, m: normal, size }
    }
    /// The place and the way the surface faces there.
    pub fn at(&self, u: f64, w: f64) -> (V, V) {
        let (x, y) = (u.clamp(0.0, 1.0) * self.n[0] as f64, w.clamp(0.0, 1.0) * self.n[1] as f64);
        let i = (x.floor() as usize).min(self.n[0] - 1);
        let j = (y.floor() as usize).min(self.n[1] - 1);
        let (a, b) = (x - i as f64, y - j as f64);
        let id = |i: usize, j: usize| j * (self.n[0] + 1) + i;
        let pick = |s: &[V]| {
            s[id(i, j)]
                .lerp(s[id(i + 1, j)], a)
                .lerp(s[id(i, j + 1)].lerp(s[id(i + 1, j + 1)], a), b)
        };
        (pick(&self.p), pick(&self.m).unit())
    }
}
