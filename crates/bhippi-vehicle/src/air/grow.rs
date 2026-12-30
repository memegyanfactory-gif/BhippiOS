//! Turns the pieces of an aircraft into curves, panels, parts and nodes.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::master::Master;
use crate::parts::air::{foil, gear};

/// A place in a piece's settings that a longer or wider body moves along.
pub(crate) enum Way<'a> {
    At(&'a mut P3),
    Z(&'a mut f64),
    /// z, y.
    Side(&'a mut P2),
    /// x, z.
    Top(&'a mut P2),
}

/// Every place in a piece.
pub(crate) fn places(a: &mut Air, f: &mut dyn FnMut(Way<'_>)) {
    match a {
        Air::Hull(h) => h.rings.iter_mut().for_each(|z| f(Way::Z(z))),
        Air::Row(r) => f(Way::Side(&mut r.at)),
        Air::Lid(l) => {
            if matches!(l.v.as_str(), "f" | "r") {
                return;
            }
            let side = l.v == "s";
            if side {
                f(Way::Side(&mut l.at))
            } else {
                f(Way::Top(&mut l.at))
            }
            for p in &mut l.p {
                if let [a, b, ..] = p.as_mut_slice() {
                    let mut q = [*a, *b];
                    if side {
                        f(Way::Side(&mut q))
                    } else {
                        f(Way::Top(&mut q))
                    }
                    [*a, *b] = q;
                }
            }
        }
        Air::Vent(l) => {
            if matches!(l.v.as_str(), "f" | "r") {
                return;
            }
            let side = l.v == "s";
            if side {
                f(Way::Side(&mut l.at))
            } else {
                f(Way::Top(&mut l.at))
            }
            for p in &mut l.p {
                if let [a, b, ..] = p.as_mut_slice() {
                    let mut q = [*a, *b];
                    if side {
                        f(Way::Side(&mut q))
                    } else {
                        f(Way::Top(&mut q))
                    }
                    [*a, *b] = q;
                }
            }
        }
        Air::Canopy(c) => {
            c.sill.iter_mut().for_each(|p| f(Way::Top(p)));
            c.top.iter_mut().for_each(|p| f(Way::Side(p)));
            c.frames.iter_mut().for_each(|z| f(Way::Z(z)));
            let mut h = [c.hinge[1], c.hinge[0]];
            f(Way::Side(&mut h));
            c.hinge = [h[1], h[0]];
        }
        Air::Foil(w) | Air::Flap(Flap { of: w, .. }) | Air::Cover(Cover { of: w, .. }) => {
            for s in &mut w.s {
                if let [x, y, z, ..] = s.as_mut_slice() {
                    let mut q = [*x, *y, *z];
                    f(Way::At(&mut q));
                    [*x, *y, *z] = q;
                }
            }
        }
        Air::Prop(p) | Air::Turning(p) => f(Way::At(&mut p.at)),
        Air::Rotor(r) | Air::Blades(r) => f(Way::At(&mut r.at)),
        Air::Nacelle(n) => {
            f(Way::At(&mut n.at));
            n.pylon.iter_mut().for_each(|p| f(Way::At(p)));
        }
        Air::Nozzle(n) => f(Way::At(&mut n.at)),
        Air::Fan(n) | Air::Whirl(n) => f(Way::At(&mut n.at)),
        Air::Gear(g) | Air::Leg(Leg { of: g, .. }) => {
            f(Way::At(&mut g.at));
            f(Way::At(&mut g.to));
            for b in &mut g.braces {
                let mut q = [b[1], b[2], b[3]];
                f(Way::At(&mut q));
                [b[1], b[2], b[3]] = q;
            }
        }
        Air::Link(l) => {
            f(Way::At(&mut l.a));
            f(Way::At(&mut l.b));
        }
        Air::Pit(p) => {
            p.seats.iter_mut().for_each(|p| f(Way::At(p)));
            p.ends.iter_mut().for_each(|z| f(Way::Z(z)));
        }
        Air::Seat(s) => f(Way::At(&mut s.at)),
        Air::Cabin(c) => {
            c.ends.iter_mut().for_each(|z| f(Way::Z(z)));
            c.blocks.iter_mut().for_each(|b| f(Way::Z(&mut b[0])));
            c.blocks_wc.iter_mut().for_each(|b| f(Way::Z(&mut b[0])));
            c.walls.iter_mut().chain(&mut c.exits).for_each(|z| f(Way::Z(z)));
        }
        Air::Store(s) => f(Way::At(&mut s.at)),
        Air::Light(l) => f(Way::At(&mut l.at)),
        Air::Duct(d) => f(Way::At(&mut d.to)),
        Air::Aerial(a) => {
            f(Way::At(&mut a.at));
            a.to.iter_mut().for_each(|p| f(Way::At(p)));
        }
        Air::Wheel(w) => f(Way::At(&mut w.at)),
        Air::Lining(l) => l.ends.iter_mut().for_each(|z| f(Way::Z(z))),
        Air::Shelf(l) => l.ends.iter_mut().for_each(|z| f(Way::Z(z))),
        Air::End(e) => f(Way::Z(&mut e.z)),
        Air::Pane(_) | Air::Door(_) | Air::Bay(_) | Air::Walls(_) | Air::Reveal(_) => {}
    }
}

/// A loft's surface by its own lines: rings across, lines along.
pub(crate) struct Tube {
    /// Close points along each line, from front to rear.
    lines: Vec<Vec<V>>,
    /// Whether its lowest and its highest line lie in the middle.
    pub closed: [bool; 2],
    /// Ends of the loft: front, rear.
    pub ends: P2,
    sections: Vec<Vec<V>>,
}

impl Tube {
    pub fn of(spec: &Spec, name: &str) -> Result<Tube, String> {
        let Some(MasterSpec::Loft(l)) = spec.masters.get(name) else {
            return Err(format!("{name} is no loft"));
        };
        let l = l.drawn();
        let sections: Vec<Vec<V>> = l
            .sections
            .iter()
            .map(|s| {
                (s.p.iter())
                    .map(|p| v(p[0], p[1], s.z + p.get(2).copied().unwrap_or(0.0)))
                    .collect()
            })
            .collect();
        let n = sections.first().map_or(0, Vec::len);
        if sections.len() < 2 || n < 2 {
            return Err(format!("{name} has too few sections"));
        }
        let lines: Vec<Vec<V>> = (0..n)
            .map(|j| {
                let p: Vec<V> = sections.iter().map(|s| s[j]).collect();
                spline(&p, &[], false, 14)
            })
            .collect();
        let closed = [0, n - 1].map(|j| sections.iter().all(|s| s[j].x.abs() < 1e-6));
        let ends = [sections[0][n / 2].z, sections[sections.len() - 1][n / 2].z];
        Ok(Tube { lines, closed, ends, sections })
    }
    pub fn count(&self) -> usize {
        self.lines.len()
    }
    /// A point on each line, at z.
    pub fn ring(&self, z: f64) -> Vec<V> {
        self.lines
            .iter()
            .map(|l| {
                for w in l.windows(2) {
                    if (w[0].z - z) * (w[1].z - z) <= 0.0 && (w[0].z - w[1].z).abs() > 1e-12 {
                        return w[0].lerp(w[1], (w[0].z - z) / (w[0].z - w[1].z));
                    }
                }
                let (a, b) = (l[0], l[l.len() - 1]);
                if (a.z - z).abs() < (b.z - z).abs() { a } else { b }
            })
            .collect()
    }
    /// The same, `per` points to each stretch.
    pub fn round(&self, z: f64, per: usize) -> Vec<V> {
        spline_from(&self.ring(z), &[], false, per, self.closed)
    }
    /// The line `at`, from front to rear; between two when it is no whole
    /// number.
    pub fn line(&self, at: f64) -> Vec<V> {
        let at = at.clamp(0.0, self.count() as f64 - 1.0);
        self.sections
            .iter()
            .map(|s| {
                if at.fract() < 1e-9 {
                    return s[at as usize];
                }
                let p = spline_from(s, &[], false, 40, self.closed);
                p[((at * 40.0).round() as usize).min(p.len() - 1)]
            })
            .collect()
    }
    /// Height of the lower or the upper side at x and z.
    pub fn high(&self, x: f64, z: f64, top: bool) -> f64 {
        let r = self.round(z, 16);
        let mut best = None;
        for w in r.windows(2) {
            if (w[0].x - x) * (w[1].x - x) <= 0.0 && (w[0].x - w[1].x).abs() > 1e-12 {
                let y = mix(w[0].y, w[1].y, (w[0].x - x) / (w[0].x - w[1].x));
                best = Some(best.map_or(y, |b: f64| if top { b.max(y) } else { b.min(y) }));
            }
        }
        best.unwrap_or_else(|| {
            let widest = r.iter().max_by(|a, b| a.x.total_cmp(&b.x));
            if x.abs() < 0.05 {
                if top { r[r.len() - 1].y } else { r[0].y }
            } else {
                widest.map_or(0.0, |w| w.y)
            }
        })
    }
    /// How far to the front (or to the rear) the skin reaches at x and y: the
    /// flat top of a saucer, seen along its axis.
    pub fn deep(&self, x: f64, y: f64, front: bool) -> f64 {
        let (a, b) =
            if front { (self.ends[0], self.ends[1]) } else { (self.ends[1], self.ends[0]) };
        let out = |z: f64| {
            let r = self.round(z, 12);
            let low = r.iter().map(|p| p.y).fold(f64::MAX, f64::min);
            let high = r.iter().map(|p| p.y).fold(f64::MIN, f64::max);
            y > low && y < high && self.wide(z, y) >= x.abs()
        };
        let n = 240;
        let at = |k: usize| mix(a, b, k as f64 / f64::from(n));
        let Some(k) = (0..=n as usize).find(|k| out(at(*k))) else { return a };
        if k == 0 {
            return a;
        }
        let (mut lo, mut hi) = (at(k - 1), at(k));
        for _ in 0..30 {
            let m = (lo + hi) / 2.0;
            if out(m) { hi = m } else { lo = m }
        }
        hi
    }
    /// How far out the side is at z and y.
    pub fn wide(&self, z: f64, y: f64) -> f64 {
        let r = self.round(z, 16);
        let mut best: Option<f64> = None;
        for w in r.windows(2) {
            if (w[0].y - y) * (w[1].y - y) <= 0.0 && (w[0].y - w[1].y).abs() > 1e-12 {
                let x = mix(w[0].x, w[1].x, (w[0].y - y) / (w[0].y - w[1].y));
                best = Some(best.map_or(x, |b| b.max(x)));
            }
        }
        best.unwrap_or(0.0)
    }
}

fn numbers(p: V) -> Vec<f64> {
    vec![p.x, p.y, p.z]
}

fn curve(on: &str, p: Vec<Vec<f64>>) -> Curve {
    Curve { p, on: Some(on.into()), ..Curve::default() }
}

struct Grow {
    s: Spec,
    hulls: BTreeMap<String, Hull>,
    /// The file has places of its own to look from.
    own_views: bool,
    /// Where wheels and legs are: how far up they are, both ends, radius.
    gears: Vec<(f64, V, V, f64)>,
}

/// The settings with their aircraft pieces worked out.
pub(crate) fn expanded(spec: &Spec) -> Result<Spec, String> {
    let mut s = spec.clone();
    held(&mut s)?;
    let list = std::mem::take(&mut s.air);
    if list.is_empty() {
        return Ok(s);
    }
    // Cockpits come first among the places to look from, the file's own last.
    let own = s.views.len();
    let gears = ways(&list);
    let mut g = Grow { s, hulls: BTreeMap::new(), own_views: own > 0, gears };
    for (step, a) in (0..4).flat_map(|k| list.iter().map(move |a| (k, a))) {
        let when = match a {
            Air::Hull(_) => 0,
            Air::Canopy(_) => 1,
            Air::Lid(_) | Air::Row(_) | Air::Vent(_) => 2,
            _ => 3,
        };
        if when == step {
            g.piece(a).map_err(|e| format!("{}: {e}", named(a)))?;
        }
    }
    g.s.views.rotate_left(own);
    g.stow();
    // What is fixed to another node comes after it.
    let mut left = std::mem::take(&mut g.s.nodes);
    while !left.is_empty() {
        let there = |n: &Node, all: &[Node]| {
            n.of.is_empty() || n.of == "body" || all.iter().any(|a| a.n == n.of)
        };
        let (now, later): (Vec<Node>, Vec<Node>) = {
            let all = &g.s.nodes;
            left.into_iter().partition(|n| there(n, all))
        };
        if now.is_empty() {
            g.s.nodes.extend(later);
            break;
        }
        g.s.nodes.extend(now);
        left = later;
    }
    Ok(g.s)
}

/// Puts the edges of lofts that grow out of another master onto it.
fn held(s: &mut Spec) -> Result<(), String> {
    let mut done = Vec::new();
    for (name, m) in &s.masters {
        let MasterSpec::Loft(l) = m else { continue };
        let Some(on) = &l.on else { continue };
        let body = s
            .masters
            .get(on)
            .ok_or_else(|| format!("{name} grows out of {on}, which is not there"))?;
        let press: Vec<&Press> =
            s.press.iter().filter(|p| p.on == *on && p.only.is_none() && p.c.is_none()).collect();
        let body = Master::new(body, &press, &[])?;
        let mut l = l.drawn();
        let hold = l.hold;
        for s in l.sections.iter_mut().filter(|s| s.z <= hold[0] && s.z >= hold[1]) {
            let (z, last) = (s.z, s.p.len() - 1);
            for k in [0, last] {
                let p = &mut s.p[k];
                // What lies in the middle stays there: a chin's lower line.
                if p[0].abs() < 1e-9 {
                    continue;
                }
                let q = v(p[0], p[1], z + p.get(2).copied().unwrap_or(0.0));
                let (at, out) = body.snap(q);
                let at = at + out * 0.0004;
                *p = vec![at.x.max(0.0), at.y, at.z - z];
            }
        }
        l.on = None;
        done.push((name.clone(), MasterSpec::Loft(l)));
    }
    s.masters.extend(done);
    Ok(())
}

/// The side something is drawn from; none: laid on the skin from below.
fn seen(v: &str) -> Option<Side> {
    match v {
        "s" => Some(Side::S),
        "t" => Some(Side::T),
        "f" => Some(Side::F),
        "r" => Some(Side::R),
        _ => None,
    }
}

fn named(a: &Air) -> String {
    match a {
        Air::Hull(h) => format!("hull {}", h.n),
        Air::Row(r) => format!("row {}", r.n),
        Air::Lid(l) => format!("lid {}", l.n),
        Air::Vent(l) => format!("vent {}", l.n),
        Air::Canopy(c) => format!("canopy {}", c.n),
        Air::Foil(w) => format!("foil {}", w.n),
        Air::Gear(g) => format!("gear {}", g.n),
        Air::Prop(p) => format!("prop {}", p.n),
        Air::Rotor(r) => format!("rotor {}", r.n),
        Air::Nacelle(n) => format!("nacelle {}", n.n),
        Air::Nozzle(n) => format!("nozzle {}", n.n),
        Air::Fan(n) => format!("fan {}", n.n),
        Air::Pit(p) => format!("pit {}", p.n),
        other => format!("{other:?}").chars().take(40).collect(),
    }
}

fn motion(kind: &str, axis: V, range: P2, name: &str) -> Motion {
    let axis = [axis.x, axis.y, axis.z];
    Motion { kind: kind.into(), axis, range, name: name.into(), shut: 0.0 }
}

/// Where the wheels and legs of all landing gears are, standing (0) and on
/// their way up (1), on both sides: round bars from one end to the other.
fn ways(list: &[Air]) -> Vec<(f64, V, V, f64)> {
    let mut all = Vec::new();
    for g in list.iter().filter_map(|a| if let Air::Gear(g) = a { Some(g) } else { None }) {
        let (at, to, axis) = (V::of(g.at), V::of(g.to), V::of(g.axis).unit());
        let far = if g.range[0].abs() > g.range[1].abs() { g.range[0] } else { g.range[1] };
        let (axles, wheels) = (g.axles.max(1), g.wheels.max(1));
        let from = all.len();
        for share in [0.0, 0.15, 0.3, 0.45, 0.6, 0.7, 0.8, 0.9, 1.0] {
            let folded = |p: V| at + turn(p - at, axis, (far * share).to_radians());
            let [head, foot] = [gear::head(g), gear::foot(g)].map(folded);
            all.push((share, head.lerp(foot, 0.25), foot, g.r));
            for (i, k) in (0..wheels).flat_map(|i| (0..axles).map(move |k| (i, k))) {
                let x = (i as f64 - (wheels as f64 - 1.0) / 2.0) * gear::apart(g);
                let z = (k as f64 - (axles as f64 - 1.0) / 2.0) * g.pace;
                let [a, b] = [-0.5, 0.5].map(|s| {
                    let o = v(x + g.tyre[1] * s, 0.0, z);
                    folded(to + turn(o, axis, (g.trim * share).to_radians()))
                });
                all.push((share, a, b, g.tyre[0]));
            }
            if far == 0.0 {
                break;
            }
        }
        if g.both {
            let other: Vec<_> =
                all[from..].iter().map(|w| (w.0, w.1.mirrored(), w.2.mirrored(), w.3)).collect();
            all.extend(other);
        }
    }
    all
}

/// Turns something that is drawn `open`, from where it would be shut.
fn hung(axis: V, range: P2, open: f64, name: &str) -> Motion {
    Motion { shut: -open, ..motion("turn", axis, [range[0] - open, range[1] - open], name) }
}

fn p3(p: V) -> P3 {
    [p.x, p.y, p.z]
}

impl Grow {
    fn part(&mut self, a: Air) {
        self.s.parts.push(Part::Air(a));
    }

    fn piece(&mut self, a: &Air) -> Result<(), String> {
        match a {
            Air::Hull(h) => self.hull(h)?,
            Air::Row(r) => self.row(r)?,
            Air::Lid(l) => self.lid(l)?,
            Air::Vent(w) => self.vent(w)?,
            Air::Canopy(c) => self.canopy(c)?,
            Air::Foil(w) => self.foil(w)?,
            Air::Prop(p) => {
                let axis = turned(Z, p.rot) * p.way;
                self.s.nodes.push(Node {
                    n: p.n.clone(),
                    at: p.at,
                    both: p.both,
                    motion: Some(motion("spin", axis, [0.0, 8.0], &p.name)),
                    parts: vec![Part::Air(Air::Turning(p.clone()))],
                    ..Node::default()
                });
            }
            Air::Rotor(r) => {
                let axis = turned(Y, r.rot) * r.way;
                self.part(Air::Rotor(r.clone()));
                self.s.nodes.push(Node {
                    n: r.n.clone(),
                    at: r.at,
                    both: r.both,
                    motion: Some(motion("spin", axis, [0.0, r.speed], &r.name)),
                    parts: vec![Part::Air(Air::Blades(r.clone()))],
                    ..Node::default()
                });
            }
            Air::Nacelle(n) => {
                self.part(a.clone());
                let f = crate::parts::air::jet::fan_of(n);
                self.fan(&f);
            }
            Air::Fan(f) => {
                self.part(a.clone());
                self.fan(f);
            }
            Air::Gear(g) => self.gear(g),
            Air::Pit(p) => {
                self.s.inside.push(Part::Air(a.clone()));
                for (k, s) in p.seats.iter().enumerate() {
                    let n = match (p.seats.len(), k) {
                        (1, _) | (2, 0) => "Cockpit".to_string(),
                        (2, _) => "Second seat".into(),
                        (_, k) => format!("Cockpit {}", k + 1),
                    };
                    let (up, ahead) = if p.kind == "glider" { (0.60, -0.34) } else { (0.78, 0.06) };
                    let eye = [s[0], s[1] + up, s[2] + ahead];
                    let to = [s[0], s[1] + 0.36, s[2] + 1.1];
                    self.s.views.push(Look { n, at: eye, to });
                }
            }
            Air::Cabin(c) => {
                self.s.inside.push(Part::Air(a.clone()));
                // Shades belong to passengers.
                let shades = c.blocks.iter().any(|b| b[3] < 1.5);
                self.lining(&c.hull, &c.line, &c.wall_m, c.deep, c.floor, c.ends, shades)?;
                let mid = (c.ends[0] + c.ends[1]) / 2.0;
                let x = crate::parts::air::hold::aisle(c);
                // One from the rear, unless the file has its own.
                if self.own_views {
                    return Ok(());
                }
                self.s.views.push(Look {
                    n: "Cabin".into(),
                    at: [x, c.floor + 1.55, c.ends[1] + 0.8],
                    to: [x, c.floor + 1.25, mid],
                });
            }
            Air::Lining(l) => {
                self.lining(&l.hull, &l.line, &l.m, l.deep, l.floor, l.ends, false)?
            }
            Air::Shelf(_) => self.s.inside.push(Part::Air(a.clone())),
            other => self.part(other.clone()),
        }
        Ok(())
    }

    /// Walls along the skin of a hull, between two ends.
    #[allow(clippy::too_many_arguments)]
    fn lining(
        &mut self,
        hull: &str,
        rows: &[String],
        m: &str,
        deep: f64,
        floor: f64,
        ends: P2,
        shaded: bool,
    ) -> Result<(), String> {
        let h = self.hulls.get(hull).ok_or_else(|| format!("there is no hull {hull}"))?;
        let mut names = Vec::new();
        for (i, w) in h.rings.windows(2).enumerate() {
            if w[0] > ends[1] && w[1] < ends[0] {
                names.extend(rows.iter().map(|r| format!("{hull}{i}{r}")));
            }
        }
        let panels: Vec<Panel> = (self.s.panels.iter())
            .filter(|p| {
                let n = p.only.as_ref().and_then(|s| p.n.strip_suffix(&format!("_{s}")));
                names.iter().any(|w| w == n.unwrap_or(&p.n))
            })
            .cloned()
            .collect();
        if panels.is_empty() {
            return Ok(());
        }
        // Its windows are framed; a cabin's have a shade here and there.
        let shades = if shaded {
            [0.0, 0.0, 0.24, 0.0, 0.0, 0.0, 0.48, 0.0, 1.0, 0.0, 0.0, 0.24, 0.0]
        } else {
            [0.0; 13]
        };
        let (mut frames, mut seen) = (Vec::new(), BTreeSet::new());
        for h in panels.iter().flat_map(|p| &p.holes) {
            let pane = self.s.parts.iter().find_map(|p| match p {
                Part::Air(Air::Pane(p)) if p.c == h.c => Some(p.clone()),
                _ => None,
            });
            let Some(p) = pane.filter(|p| seen.insert(p.c.clone())) else { continue };
            let k = frames.len();
            let shade = [shades[(k * 5 + 2) % shades.len()], shades[(k * 7 + 4) % shades.len()]];
            frames.push(Part::Air(Air::Reveal(Reveal {
                c: p.c,
                on: p.on,
                back: p.back,
                deep,
                shade,
                m: m.into(),
            })));
        }
        let w = Walls { panels, m: m.into(), deep, q: h.q * 1.6, floor, ends };
        self.s.inside.push(Part::Air(Air::Walls(w)));
        self.s.inside.extend(frames);
        Ok(())
    }

    fn fan(&mut self, f: &Fan) {
        if !f.spins {
            return;
        }
        self.s.nodes.push(Node {
            n: format!("{}_fan", f.n),
            at: f.at,
            both: f.both,
            motion: Some(motion("spin", turned(Z, f.rot), [0.05, 6.0], &f.name)),
            parts: vec![Part::Air(Air::Whirl(f.clone()))],
            ..Node::default()
        });
    }

    fn hull(&mut self, h: &Hull) -> Result<(), String> {
        let t = Tube::of(&self.s, &h.on)?;
        if h.rings.len() < 2 {
            return Err("it needs two rings or more".into());
        }
        if self.hulls.contains_key(&h.n) {
            return Err(format!("there are two hulls called {}", h.n));
        }
        let name = |s: String| format!("{}_{s}", h.n);
        for (i, z) in h.rings.iter().enumerate() {
            let p = t.ring(*z).into_iter().map(numbers).collect();
            self.s.curves.insert(name(format!("r{i}")), curve(&h.on, p));
        }
        let last = t.count() as f64 - 1.0;
        let lines = h.lines.clone().unwrap_or_else(|| vec![(last / 2.0).round()]);
        let mut across: Vec<String> = Vec::new();
        for (k, at) in std::iter::once(0.0).chain(lines.iter().copied()).chain([last]).enumerate() {
            let end = [k == 0, k == lines.len() + 1];
            if (end[0] && t.closed[0]) || (end[1] && t.closed[1]) {
                across.push("@c".into());
                continue;
            }
            let n = name(format!("l{k}"));
            let p = t.line(at).into_iter().map(numbers).collect();
            self.s.curves.insert(n.clone(), curve(&h.on, p));
            across.push(n);
        }
        let ways: Vec<char> = h.e.chars().collect();
        let (r, l) = (ways.first().copied().unwrap_or('g'), ways.get(1).copied().unwrap_or('j'));
        // Its outer lines, where it does not reach the middle, and the ends
        // where nothing follows.
        let far = ways.get(2).copied().unwrap_or(l);
        let end = ways.get(3).copied().unwrap_or(r);
        let ends = [end, ways.get(4).copied().unwrap_or(end)];
        let last_ring = h.rings.len() - 2;
        let rows = across.len() - 1;
        for i in 0..h.rings.len() - 1 {
            for j in 0..across.len() - 1 {
                let id = format!("{i}{}", (b'a' + j as u8) as char);
                let own = h.set.get(&id).cloned().unwrap_or_default();
                if own.skip {
                    continue;
                }
                self.s.panels.push(Panel {
                    n: format!("{}{id}", h.n),
                    m: own.m.clone().unwrap_or_else(|| h.m.clone()),
                    s: vec![
                        across[j].clone(),
                        name(format!("r{}", i + 1)),
                        across[j + 1].clone(),
                        name(format!("r{i}")),
                    ],
                    e: own.e.clone().unwrap_or_else(|| {
                        let (a, b) =
                            (if j == 0 { far } else { l }, if j + 1 == rows { far } else { l });
                        let at = |here: bool, k: usize| match (here, h.cap[k]) {
                            (true, true) => 'c',
                            (true, false) => ends[k],
                            _ => r,
                        };
                        let (front, rear) = (at(i == 0, 0), at(i == last_ring, 1));
                        [a, rear, b, front].iter().collect()
                    }),
                    holes: own.holes.clone(),
                    guides: own.guides.clone(),
                    q: Some(own.q.unwrap_or(h.q)),
                    only: None,
                    rim: own.rim.clone(),
                    lift: own.lift,
                    back: h.back.clone(),
                    on: Some(h.on.clone()),
                    gap: Some(h.gap),
                    roll: Some(h.roll),
                });
            }
        }
        for (k, z) in [(0, h.rings[0]), (1, h.rings[h.rings.len() - 1])] {
            if h.cap[k] {
                let front = k == 0;
                // Closer together at the tip, where it is round.
                let tip = t.ends[k];
                let from = z + (tip - z).signum() * h.gap / 2.0;
                let n = (((tip - from).abs() / h.q * 1.3).round() as usize).clamp(6, 40);
                let rings = (0..=n)
                    .map(|i| {
                        let s = 1.0 - i as f64 / n as f64;
                        let ring = Line::new(t.round(tip + (from - tip) * s.powf(1.7), 8));
                        ring.even(20).into_iter().map(p3).collect()
                    })
                    .collect();
                self.part(Air::End(End {
                    on: h.on.clone(),
                    z,
                    rings,
                    m: h.m.clone(),
                    front,
                    gap: h.gap,
                }));
            }
        }
        self.hulls.insert(h.n.clone(), h.clone());
        Ok(())
    }

    /// Which panel of a hull a place lies on.
    fn spot(&self, hull: &str, p: V) -> Result<String, String> {
        let h = self.hulls.get(hull).ok_or_else(|| format!("there is no hull {hull}"))?;
        let t = Tube::of(&self.s, &h.on)?;
        let i = h.rings.windows(2).position(|w| w[0] > p.z && p.z > w[1]);
        let i = i.ok_or_else(|| format!("z {:.2} lies outside of the hull {hull}", p.z))?;
        let ring = t.round(p.z, 40);
        let near = (0..ring.len()).min_by(|a, b| {
            let far = |k: usize| (ring[k] - p).len();
            far(*a).total_cmp(&far(*b))
        });
        let at = near.unwrap_or(0) as f64 / 40.0;
        let last = t.count() as f64 - 1.0;
        let lines = h.lines.clone().unwrap_or_else(|| vec![(last / 2.0).round()]);
        let j = lines.iter().filter(|l| **l < at).count();
        Ok(format!("{i}{}", (b'a' + j as u8) as char))
    }

    /// Cuts an opening into a panel of a hull: on both sides, or on one,
    /// where the panel becomes two.
    fn cut(
        &mut self,
        hull: &str,
        panel: &str,
        hole: HoleSpec,
        only: Option<&str>,
    ) -> Result<String, String> {
        let on = self.hulls.get(hull).map(|h| h.on.clone());
        let on = on.ok_or_else(|| format!("there is no hull {hull}"))?;
        let name = format!("{hull}{panel}");
        let one = |s: &str| format!("{name}_{s}");
        if only.is_some()
            && let Some(i) = self.s.panels.iter().position(|p| p.n == name)
        {
            let both = self.s.panels.remove(i);
            for s in ["r", "l"] {
                let p = Panel { n: one(s), only: Some(s.into()), ..both.clone() };
                self.s.panels.insert(i, p);
            }
        }
        let wanted = |p: &Panel| match only {
            Some(s) => p.n == one(s),
            None => p.n == name || p.n == one("l") || p.n == one("r"),
        };
        let mut hits = 0;
        for p in self.s.panels.iter_mut().filter(|p| wanted(p)) {
            p.holes.push(hole.clone());
            hits += 1;
        }
        if hits == 0 { Err(format!("there is no panel {name}")) } else { Ok(on) }
    }

    fn row(&mut self, r: &Row) -> Result<(), String> {
        let h = self.hulls.get(&r.hull).ok_or_else(|| format!("there is no hull {}", r.hull))?;
        let rings = h.rings.clone();
        for k in (0..r.count).filter(|k| !r.skip.contains(k)) {
            let at = [r.at[0] + r.step[0] * k as f64, r.at[1] + r.step[1] * k as f64];
            let i = rings.windows(2).position(|w| w[0] > at[0] && at[0] > w[1]);
            let i = i.ok_or_else(|| format!("window {k} lies outside of the hull"))?;
            let room = (rings[i] - at[0]).min(at[0] - rings[i + 1]) - r.size[0] / 2.0;
            if room < 0.015 {
                return Err(format!("window {k} at {:.2} lies on a ring", at[0]));
            }
            let (s, c) = r.lean.to_radians().sin_cos();
            let p = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
                let (x, y) = (a * r.size[0] / 2.0, b * r.size[1] / 2.0);
                vec![at[0] + x * c - y * s, at[1] + x * s + y * c, r.r]
            });
            let n = format!("{}{k}", r.n);
            let panel = format!("{i}{}", r.row);
            let hole = HoleSpec {
                c: n.clone(),
                roll: [0.004, 0.012],
                deep: r.back + 0.02,
                dir: None,
                m: "tone1".into(),
            };
            let on = self.cut(&r.hull, &panel, hole, None)?;
            let c = Curve { v: Some(Side::S), closed: true, ..curve(&on, p.to_vec()) };
            self.s.curves.insert(n.clone(), c);
            let frame = r.frame.clone();
            self.part(Air::Pane(Pane {
                c: n,
                on,
                back: r.back,
                m: r.m.clone(),
                frame,
                both: true,
            }));
        }
        Ok(())
    }

    fn vent(&mut self, l: &Vent) -> Result<(), String> {
        let hull = self.hulls.get(&l.hull).ok_or_else(|| format!("there is no hull {}", l.hull))?;
        let on = hull.on.clone();
        let t = Tube::of(&self.s, &on)?;
        let place = |a: f64, b: f64| match l.v.as_str() {
            "s" => v(t.wide(a, b), b, a),
            "t" => v(a, t.high(a, b, true), b),
            "f" => v(a, b, t.deep(a, b, true)),
            "r" => v(a, b, t.deep(a, b, false)),
            _ => v(a, t.high(a, b, false), b),
        };
        let (s, c) = l.lean.to_radians().sin_cos();
        let flat: Vec<Vec<f64>> = if l.p.is_empty() {
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(a, b)| {
                    let (x, y) = (a * l.size[0] / 2.0, b * l.size[1] / 2.0);
                    vec![l.at[0] + x * c - y * s, l.at[1] + x * s + y * c, l.r]
                })
                .to_vec()
        } else {
            l.p.clone()
        };
        let n = flat.len() as f64;
        let mid = flat.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let panel = if l.panel.is_empty() {
            self.spot(&l.hull, place(mid[0], mid[1]))?
        } else {
            l.panel.clone()
        };
        let (side, dir) = match l.v.as_str() {
            "s" => (Some(Side::S), [-1.0, 0.0, 0.0]),
            "t" => (Some(Side::T), [0.0, -1.0, 0.0]),
            "f" => (Some(Side::F), [0.0, 0.0, -1.0]),
            "r" => (Some(Side::R), [0.0, 0.0, 1.0]),
            _ => (None, [0.0, 1.0, 0.0]),
        };
        let p = if side.is_some() {
            flat
        } else {
            (flat.iter())
                .map(|p| {
                    let mut q = numbers(place(p[0], p[1]));
                    q.extend(p.get(2));
                    q
                })
                .collect()
        };
        self.s.curves.insert(l.n.clone(), Curve { v: side, closed: true, ..curve(&on, p) });
        let hole = HoleSpec {
            c: l.n.clone(),
            roll: [0.0016, 0.005],
            deep: l.d + l.back + 0.01,
            dir: Some(dir),
            m: "tone2".into(),
        };
        self.cut(&l.hull, &panel, hole, None)?;
        self.s.parts.push(Part::Grille {
            c: l.n.clone(),
            dir: dir.map(|d: f64| -d),
            style: l.style.clone(),
            size: l.step,
            w: l.w,
            d: l.d,
            back: l.back,
            room: 0.05,
            turn: l.turn,
            m: l.m.clone(),
            frame: 0.0,
            frame_m: l.m.clone(),
            on: Some(on),
            both: l.both,
        });
        Ok(())
    }

    fn lid(&mut self, l: &Lid) -> Result<(), String> {
        let hull = self.hulls.get(&l.hull).ok_or_else(|| format!("there is no hull {}", l.hull))?;
        let on = hull.on.clone();
        let t = Tube::of(&self.s, &on)?;
        // Its outline as it is seen; half of one that lies in the middle.
        let half = l.v != "s" && l.p.is_empty() && l.at[0].abs() < 1e-9;
        let (w, h) = (l.size[0] / 2.0, l.size[1] / 2.0);
        let flat: Vec<Vec<f64>> = if !l.p.is_empty() {
            l.p.clone()
        } else if half {
            let (a, b) = (l.at[1] + h, l.at[1] - h);
            vec![vec![0.0, a], vec![w, a, l.r], vec![w, b, l.r], vec![0.0, b]]
        } else {
            [(-w, -h), (w, -h), (w, h), (-w, h)]
                .map(|(a, b)| vec![l.at[0] + a, l.at[1] + b, l.r])
                .to_vec()
        };
        let half = half || (l.v != "s" && l.p.first().is_some_and(|p| p[0].abs() < 1e-9));
        let place = |p: &[f64]| match l.v.as_str() {
            "s" => v(t.wide(p[0], p[1]), p[1], p[0]),
            "t" => v(p[0], t.high(p[0], p[1], true), p[1]),
            "f" => v(p[0], p[1], t.deep(p[0], p[1], true)),
            "r" => v(p[0], p[1], t.deep(p[0], p[1], false)),
            _ => v(p[0], t.high(p[0], p[1], false), p[1]),
        };
        let c = Curve {
            v: seen(&l.v),
            closed: !half,
            p: if l.v == "b" {
                // From below: every point on the skin, corners kept.
                flat.iter()
                    .map(|p| {
                        let mut q = numbers(place(p));
                        q.extend(p.get(2));
                        q
                    })
                    .collect()
            } else {
                flat.clone()
            },
            ..curve(&on, Vec::new())
        };
        self.s.curves.insert(l.n.clone(), c);
        let dir = l.dir.unwrap_or(match l.v.as_str() {
            "s" => [-1.0, 0.0, 0.0],
            "t" => [0.0, -1.0, 0.0],
            "f" => [0.0, 0.0, -1.0],
            "r" => [0.0, 0.0, 1.0],
            _ => [0.0, 1.0, 0.0],
        });
        if let Some([a, b, w, h, r]) = l.pane {
            let p = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
                .map(|(x, y)| vec![a + x * w, b + y * h, r]);
            let v = seen(&l.v).or(Some(Side::T));
            let c = Curve { v, closed: true, ..curve(&on, p.to_vec()) };
            self.s.curves.insert(format!("{}_w", l.n), c);
        }
        for (k, p) in l.panes.iter().enumerate() {
            let v = seen(&l.v).or(Some(Side::T));
            let c = Curve { v, closed: true, ..curve(&on, p.clone()) };
            self.s.curves.insert(format!("{}_w{k}", l.n), c);
        }
        let hole = HoleSpec {
            c: l.n.clone(),
            roll: [0.0016, 0.006],
            deep: l.thick.max(0.03),
            dir: Some(dir),
            m: l.back.clone(),
        };
        let panel = if l.panel.is_empty() {
            let n = flat.len() as f64;
            let mid = flat.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
            let mid = if half { [0.0, mid[1]] } else { mid };
            self.spot(&l.hull, place(&mid))?
        } else {
            l.panel.clone()
        };
        let only = l.only.as_deref();
        self.cut(&l.hull, &panel, hole, only)?;
        let flip = only == Some("r");
        if let Some((deep, m)) = &l.bay {
            let both = only.is_none() && (l.both || half);
            let stowed = Vec::new();
            let (c, on, m) = (l.n.clone(), on.clone(), m.clone());
            let bay = Bay { c, on, deep: *deep, dir, m, both, stowed };
            let bay = Part::Air(Air::Bay(bay));
            let bay = if flip { flipped(bay) } else { bay };
            if l.open == 0.0 && !l.bare {
                // Its shade counts from the moment it is open.
                self.s.nodes.push(Node {
                    n: format!("{}_bay", l.n),
                    inside: true,
                    parts: vec![bay],
                    ..Node::default()
                });
            } else {
                self.s.parts.push(bay);
            }
        }
        if l.bare {
            return Ok(());
        }
        // Where it hangs.
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &flat {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let side = l.v == "s";
        let left = l.at[0] >= 0.0;
        let halves = l.hinge == "x";
        let edge = match (l.hinge.as_str(), side) {
            ("f", true) => [[hi[0], lo[1]], [hi[0], hi[1]]],
            ("r", true) => [[lo[0], lo[1]], [lo[0], hi[1]]],
            ("u", true) => [[lo[0], hi[1]], [hi[0], hi[1]]],
            ("d", true) => [[lo[0], lo[1]], [hi[0], lo[1]]],
            ("f" | "u", false) => [[lo[0], hi[1]], [hi[0], hi[1]]],
            ("r" | "d", false) => [[lo[0], lo[1]], [hi[0], lo[1]]],
            ("i", false) if left && !half => [[lo[0], lo[1]], [lo[0], hi[1]]],
            ("i", false) => [[hi[0], lo[1]], [hi[0], hi[1]]],
            ("o" | "x", false) if left => [[hi[0], lo[1]], [hi[0], hi[1]]],
            ("o" | "x", false) => [[lo[0], lo[1]], [lo[0], hi[1]]],
            (other, _) => return Err(format!("it cannot hang on {other}")),
        };
        let mut edge = edge.map(|p| place(&p));
        if half && !halves {
            // Its hinge runs across the middle.
            edge = [v(0.0, edge[0].y, edge[0].z), v(0.3, edge[0].y, edge[0].z)];
        }
        let at = if half && !halves { edge[0] } else { edge[0].lerp(edge[1], 0.5) };
        let mut axis = (edge[1] - edge[0]).unit();
        let middle = place(&mid);
        // Out of the skin when the angle grows.
        let out = -V::of(dir);
        if axis.cross(middle - at).dot(out) < 0.0 {
            axis = -axis;
        }
        let both = only.is_none() && if half { halves } else { l.both };
        // The landing gear needs its room beside it.
        let opened;
        let l = if l.open > 0.0 && l.slide.is_none() {
            let spots = (0..=9).flat_map(|i| (0..=14).map(move |k| (i, k)));
            let shut: Vec<V> = spots
                .flat_map(|(i, k)| {
                    let (a, b) = (f64::from(i) / 9.0, f64::from(k) / 14.0);
                    let q = place(&[mix(lo[0], hi[0], a), mix(lo[1], hi[1], b)]);
                    [q, q + V::of(dir) * l.thick]
                })
                .collect();
            let open = self.past(&shut, at, axis, l.open);
            opened = Lid { open, range: [l.range[0], l.range[1].max(open)], ..l.clone() };
            &opened
        } else {
            l
        };
        // Drawn shut, what is inside of it stands by itself: it has no shade.
        let apart = !l.name.is_empty() && l.open == 0.0;
        let one = |part: &str| {
            let (of, on, part) = (l.clone(), on.clone(), part.to_string());
            Part::Air(Air::Door(Door { of, on, half: 0.0, at: p3(at), axis: p3(axis), part }))
        };
        let part = one(if apart { "out" } else { "" });
        let within = apart.then(|| one("in"));
        if l.name.is_empty() {
            self.s.parts.push(if both {
                doubled(part)
            } else if flip {
                flipped(part)
            } else {
                part
            });
            return Ok(());
        }
        // On the right side alone everything is turned over with it.
        let within = within.map(|p| if flip { flipped(p) } else { p });
        let (at, part) = if flip { (v(-at.x, at.y, at.z), flipped(part)) } else { (at, part) };
        let m = match l.slide {
            Some(s) => {
                let s = V::of(s).unit();
                let s = if flip { v(-s.x, s.y, s.z) } else { s };
                motion("slide", s, l.range, &l.name)
            }
            None => {
                let axis = if flip { v(axis.x, -axis.y, -axis.z) } else { axis };
                hung(axis, l.range, l.open, &l.name)
            }
        };
        self.s.nodes.push(Node {
            n: l.n.clone(),
            at: p3(at),
            both,
            motion: Some(m),
            parts: vec![part],
            ..Node::default()
        });
        if let Some(p) = within {
            self.s.nodes.push(Node {
                n: format!("{}_in", l.n),
                of: l.n.clone(),
                at: p3(at),
                both,
                inside: true,
                parts: vec![p],
                ..Node::default()
            });
        }
        Ok(())
    }

    fn canopy(&mut self, c: &Canopy) -> Result<(), String> {
        let t = Tube::of(&self.s, &c.on)?;
        if c.sill.len() < 3 || c.top.len() < 2 {
            return Err("it needs a sill of three points or more, and its middle line".into());
        }
        // Half its width at z; the ends of the sill lie in the middle.
        let flat: Vec<V> = c.sill.iter().map(|p| v(p[0], 0.0, p[1])).collect();
        let outline = Line::new(spline_from(&flat, &[], false, 24, [true; 2]));
        let wide = |z: f64| -> f64 {
            for w in outline.p.windows(2) {
                if (w[0].z - z) * (w[1].z - z) <= 0.0 && (w[0].z - w[1].z).abs() > 1e-12 {
                    return mix(w[0].x, w[1].x, (w[0].z - z) / (w[0].z - w[1].z));
                }
            }
            0.0
        };
        let mut top: Vec<(f64, f64)> = c.top.iter().map(|p| (p[0], p[1])).collect();
        top.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (z0, z1) = (outline.p[0].z, outline.p[outline.p.len() - 1].z);
        // More sections where it rises at the ends.
        let n = 18;
        let sections: Vec<LoftSection> = (0..=n)
            .map(|i| {
                let s = f64::from(i) / f64::from(n);
                let k =
                    mix(0.004, 0.996, mix(s, (1.0 - (s * std::f64::consts::PI).cos()) / 2.0, 0.75));
                let z = mix(z0, z1, k);
                let x = wide(z).max(0.012);
                let foot = t.high(x, z, true);
                let head = through(&top, z).max(foot + 0.003);
                let m = 7;
                let p = (0..m)
                    .map(|j| {
                        let a = f64::from(j) / f64::from(m - 1) * std::f64::consts::FRAC_PI_2;
                        let e = 2.0 / c.full.max(0.6);
                        let out = c.swell * (2.0 * a).sin().max(0.0) * smooth(0.0, 0.25, x);
                        let (q, h) = (a.cos().max(0.0).powf(e), a.sin().max(0.0).powf(e));
                        let x = if j == m - 1 { 0.0 } else { x * q + out };
                        vec![x, foot + (head - foot) * h]
                    })
                    .collect();
                LoftSection { z, p, ..LoftSection::default() }
            })
            .collect();
        let loft = Loft { sections, fit: 1.0, ..Loft::default() };
        self.s.masters.insert(c.n.clone(), MasterSpec::Loft(loft));
        // The opening in the fuselage, a little inside of the sill.
        let inset = c.wide * 0.42;
        let ring: Vec<Vec<f64>> = c
            .sill
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let s = outline.nearest(v(p[0], 0.0, p[1])).0;
                let way = outline.tangent(s);
                // Towards the middle of the cockpit.
                let into = v(way.z, 0.0, -way.x) * inset;
                let q = v(p[0], 0.0, p[1]) + into;
                let end = i == 0 || i + 1 == c.sill.len();
                vec![if end { 0.0 } else { q.x.max(0.0) }, q.z]
            })
            .collect();
        let hole = format!("{}_open", c.n);
        self.s.curves.insert(hole.clone(), Curve { v: Some(Side::T), ..curve(&c.on, ring) });
        let panel = if c.panel.is_empty() {
            let z = (z0 + z1) / 2.0;
            self.spot(&c.hull, v(0.0, t.high(0.0, z, true), z))?
        } else {
            c.panel.clone()
        };
        self.cut(
            &c.hull,
            &panel,
            HoleSpec {
                c: hole,
                roll: [0.002, 0.008],
                deep: c.deep,
                dir: Some([0.0, -1.0, 0.0]),
                m: "tone2".into(),
            },
            None,
        )?;
        let mut rings = vec![z0 - (z0 - z1) * 0.006];
        rings.extend(&c.frames);
        rings.push(z1 + (z0 - z1) * 0.006);
        let mut set = BTreeMap::new();
        for k in &c.solid {
            set.insert(format!("{k}a"), Patch { m: Some(c.frame_m.clone()), ..Patch::default() });
        }
        self.hull(&Hull {
            n: c.n.clone(),
            on: c.n.clone(),
            rings: rings.clone(),
            lines: Some(Vec::new()),
            m: c.m.clone(),
            q: c.q,
            gap: 0.004,
            roll: [0.0012, 0.003],
            e: "gggf".into(),
            set,
            ..Hull::default()
        })?;
        // Frames: along the sill of each part, and at both sides of a joint.
        let strip = |c_: String, span: P2, w: f64, off: f64, lift: f64| Part::Strip {
            c: c_,
            from: span[0],
            to: span[1],
            w,
            h: 0.012,
            off,
            lift,
            m: c.frame_m.clone(),
            both: true,
            on: Some(c.n.clone()),
        };
        let sill = format!("{}_l0", c.n);
        let line = Line::new(Tube::of(&self.s, &c.n)?.line(0.0));
        let share = |z: f64| -> f64 {
            let mut best = (0.0, f64::MAX);
            for (p, s) in line.p.iter().zip(&line.at) {
                if (p.z - z).abs() < best.1 {
                    best = (*s, (p.z - z).abs());
                }
            }
            // Between two sections.
            let i = line.p.iter().position(|p| p.z <= z).unwrap_or(line.p.len() - 1).max(1);
            let (a, b) = (line.p[i - 1], line.p[i]);
            let u = ((a.z - z) / (a.z - b.z).max(1e-9)).clamp(0.0, 1.0);
            mix(line.at[i - 1], line.at[i], u).max(best.0.min(0.0)) / line.length().max(1e-9)
        };
        let parts = rings.len() - 1;
        let mut opens: Vec<Part> = Vec::new();
        let mut still: Vec<Part> = Vec::new();
        for k in 0..parts {
            let to = if c.opens.contains(&k) { &mut opens } else { &mut still };
            let span = [share(rings[k]), share(rings[k + 1])];
            to.push(strip(sill.clone(), span, c.wide, 0.0, -0.004));
            if k > 0 {
                to.push(strip(
                    format!("{}_r{k}", c.n),
                    [0.0, 1.0],
                    c.wide * 0.8,
                    c.wide * 0.42,
                    -0.003,
                ));
            }
            if k + 1 < parts {
                to.push(strip(
                    format!("{}_r{}", c.n, k + 1),
                    [0.0, 1.0],
                    c.wide * 0.8,
                    -c.wide * 0.42,
                    -0.003,
                ));
            }
        }
        let glass = Tube::of(&self.s, &c.n)?;
        for k in 0..parts {
            let moves = c.opens.contains(&k);
            if c.solid.contains(&k) || (!moves && !c.opens.is_empty()) {
                continue;
            }
            let own = fittings(c, &glass, rings[k], rings[k + 1]);
            if moves { opens.extend(own) } else { still.extend(own) }
        }
        self.s.parts.extend(still);
        if opens.is_empty() {
            return Ok(());
        }
        let (kind, axis, range) = if c.slide != 0.0 {
            ("slide", v(0.0, 0.0, -1.0), [0.0, c.slide])
        } else if c.side != 0.0 {
            ("turn", v(0.0, 0.0, -c.side), c.range)
        } else {
            ("turn", v(-1.0, 0.0, 0.0), c.range)
        };
        // Hinged behind it opens upwards; in front of it as well.
        let middle = c.opens.iter().map(|k| (rings[*k] + rings[k + 1]) / 2.0).sum::<f64>()
            / c.opens.len() as f64;
        let axis =
            if kind == "turn" && c.side == 0.0 && c.hinge[1] > middle { -axis } else { axis };
        let x = if c.side != 0.0 { c.side * wide(middle) } else { 0.0 };
        self.s.nodes.push(Node {
            n: c.n.clone(),
            at: [x, c.hinge[0], c.hinge[1]],
            motion: Some(motion(kind, axis, range, "Canopy")),
            take: c.opens.iter().map(|k| format!("{}{k}a", c.n)).collect(),
            parts: opens,
            ..Node::default()
        });
        Ok(())
    }

    fn foil(&mut self, w: &Foil) -> Result<(), String> {
        let shape = foil::Shape::new(w)?;
        // The landing gear needs its room beside open covers.
        let mut w = w.clone();
        for k in 0..w.lids.len() {
            let l = &w.lids[k];
            if l.open > 0.0 && !l.name.is_empty() {
                let (at, axis) = foil::hangs(&w, k)?;
                let open = self.past(&foil::spread(&shape, l), at, axis, l.open);
                let l = &mut w.lids[k];
                (l.open, l.range[1]) = (open, l.range[1].max(open));
            }
        }
        let w = &w;
        self.part(Air::Foil(w.clone()));
        for (k, s) in w.surf.iter().enumerate() {
            if foil::clear(s) {
                self.part(Air::Flap(Flap { of: w.clone(), k }));
                continue;
            }
            let (a, b) = foil::hinge(&shape, s);
            let mut axis = (b - a).unit();
            // Its free edge goes down.
            let mid = shape.at((s.a[0] + s.a[1]) / 2.0, if s.lead { 0.0 } else { 1.0 }, true, 0.0);
            let up = shape.rib((s.a[0] + s.a[1]) / 2.0).up;
            let down = if up.y.abs() > 0.5 { -Y } else { -X };
            if axis.cross(mid - a.lerp(b, 0.5)).dot(down) < 0.0 {
                axis = -axis;
            }
            self.s.nodes.push(Node {
                n: s.n.clone(),
                at: p3(a),
                both: w.both,
                motion: Some(motion("turn", axis, s.range, &s.name)),
                parts: vec![Part::Air(Air::Flap(Flap { of: w.clone(), k }))],
                ..Node::default()
            });
        }
        for (k, l) in w.lids.iter().enumerate().filter(|l| !l.1.name.is_empty()) {
            let (at, axis) = foil::hangs(w, k)?;
            self.s.nodes.push(Node {
                n: l.n.clone(),
                at: p3(at),
                both: w.both,
                motion: Some(hung(axis, l.range, l.open, &l.name)),
                parts: vec![Part::Air(Air::Cover(Cover { of: w.clone(), k }))],
                ..Node::default()
            });
        }
        Ok(())
    }

    /// A brace of a leg that folds: two links, the elbow between them. Its
    /// other end is where the leg's own end of it comes to lie, so that both
    /// links lie along the leg when it is up.
    fn stay(&mut self, g: &Gear, k: usize, share: f64, beside: f64) {
        let (at, axis) = (V::of(g.at), V::of(g.axis).unit());
        let far = if g.range[0].abs() > g.range[1].abs() { g.range[0] } else { g.range[1] };
        let folds = |p: V| crate::math::turn(p, axis, far.to_radians());
        let arm = gear::head(g).lerp(gear::foot(g), share) - at;
        let hold = at + arm + axis * beside;
        let end = at + folds(arm) + axis * beside;
        let elbow = hold.lerp(end, 0.5);
        // Both turn until they point at where the leg hangs.
        let mut link = |n: String, of: String, a: V, to: V| {
            let (from, to) = ((elbow - a).unit(), to.unit());
            let by = from.cross(to);
            let r = g.r * 0.40;
            let part = Air::Link(Link { a: p3(a), b: p3(elbow), r, m: g.m.clone() });
            self.s.nodes.push(Node {
                n,
                of,
                at: p3(a),
                both: g.both,
                motion: Some(motion(
                    "turn",
                    by.unit(),
                    [0.0, by.len().atan2(from.dot(to)).to_degrees()],
                    &g.name,
                )),
                parts: vec![Part::Air(part)],
                ..Node::default()
            });
        };
        link(format!("{}_stay{}", g.n, k + 1), String::new(), end, -folds(arm));
        link(format!("{}_link{}", g.n, k + 1), g.n.clone(), hold, -arm);
    }

    /// Tells every room what folds into it, so that nothing in it stands in
    /// the way.
    fn stow(&mut self) {
        let up = self.gears.iter().filter(|w| w.0 >= 0.7);
        let all: Vec<Stowed> =
            up.map(|(_, a, b, r)| Stowed { a: p3(*a), b: p3(*b), r: *r }).collect();
        if all.is_empty() {
            return;
        }
        let nodes = self.s.nodes.iter_mut().flat_map(|n| n.parts.iter_mut());
        for part in self.s.parts.iter_mut().chain(nodes) {
            match part {
                Part::Air(Air::Bay(b)) => b.stowed.clone_from(&all),
                Part::Air(Air::Foil(f)) => {
                    f.lids.iter_mut().for_each(|l| l.stowed.clone_from(&all));
                }
                _ => {}
            }
        }
    }

    /// How far a cover that stands open turns, so that the landing gear has
    /// room beside it, standing and while it folds: not less than it says.
    /// `p` are places on the cover while it is shut.
    fn past(&self, p: &[V], at: V, axis: V, open: f64) -> f64 {
        if open <= 0.0 || self.gears.is_empty() {
            return open;
        }
        let room = |deg: f64| {
            let q: Vec<V> = p.iter().map(|p| at + turn(*p - at, axis, deg.to_radians())).collect();
            let mut least = f64::MAX;
            for (_, a, b, r) in &self.gears {
                let (way, long) = ((*b - *a).unit(), (*b - *a).len());
                for q in &q {
                    let t = (*q - *a).dot(way);
                    let along = (-t).max(t - long);
                    let beside = (*q - *a - way * t).len() - r;
                    let gap = if along > 0.0 && beside > 0.0 {
                        along.hypot(beside)
                    } else {
                        along.max(beside)
                    };
                    least = least.min(gap);
                }
            }
            least
        };
        let tries: Vec<(f64, f64)> =
            (0..=32).map(|k| open + 2.0 * f64::from(k)).map(|d| (d, room(d))).collect();
        let best = tries.iter().fold(f64::MIN, |a, t| a.max(t.1));
        let want = (best - 0.004).min(0.028);
        tries.into_iter().find(|t| t.1 >= want).map_or(open, |t| t.0)
    }

    fn gear(&mut self, g: &Gear) {
        let moves = g.range[0] != g.range[1];
        let truck = g.trim != 0.0 && g.axles > 1 && moves;
        let of = if truck { format!("{}_truck", g.n) } else { g.n.clone() };
        // Upwards is more than nothing for all of them, so that what goes by
        // another goes by it in every program.
        let turns = |deg: f64| {
            let axis = V::of(g.axis).unit() * if deg < 0.0 { -1.0 } else { 1.0 };
            motion("turn", axis, [0.0, deg.abs()], &g.name)
        };
        let far = if g.range[0].abs() > g.range[1].abs() { g.range[0] } else { g.range[1] };
        self.s.nodes.push(Node {
            n: g.n.clone(),
            at: g.at,
            both: g.both,
            motion: moves.then(|| turns(far)),
            parts: vec![Part::Air(Air::Leg(Leg { of: g.clone(), truck: truck.then_some(false) }))],
            ..Node::default()
        });
        if truck {
            // The bogie goes by the leg.
            let table = vec![[0.0, 0.0], [far.abs(), g.trim.abs()]];
            self.s.nodes.push(Node {
                n: of.clone(),
                of: g.n.clone(),
                at: g.to,
                both: g.both,
                motion: Some(turns(g.trim)),
                follow: Some(Follow { node: g.n.clone(), table }),
                parts: vec![Part::Air(Air::Leg(Leg { of: g.clone(), truck: Some(true) }))],
                ..Node::default()
            });
        }
        for (k, [share, beside]) in g.stays.iter().enumerate() {
            self.stay(g, k, *share, *beside);
        }
        for k in 0..g.axles.max(1) {
            let back = (k as f64 - (g.axles.max(1) as f64 - 1.0) / 2.0) * -g.pace;
            let to = v(g.to[0], g.to[1], g.to[2] + back);
            let n = g.wheels.max(1);
            let parts = (0..n)
                .map(|i| {
                    let x = (i as f64 - (n as f64 - 1.0) / 2.0) * gear::apart(g);
                    let side = if n == 1 { 1.0 } else { x.signum() };
                    let at = p3(to + v(x, 0.0, 0.0));
                    Part::Air(Air::Wheel(Tyre { at, size: g.tyre, m: g.rim.clone(), side }))
                })
                .collect();
            // `wheel_`: a name that programs know, driven by the speed.
            let n =
                if k == 0 { format!("wheel_{}", g.n) } else { format!("wheel_{}{}", g.n, k + 1) };
            self.s.nodes.push(Node {
                n,
                of: of.clone(),
                at: p3(to),
                both: g.both,
                motion: Some(motion("spin", X, [0.0, 3.0], "Wheels")),
                parts,
                ..Node::default()
            });
        }
    }
}

/// What sits under a canopy's glass between two places: the cord that breaks
/// it, mirrors on its front frame, the hooks that hold it shut.
fn fittings(c: &Canopy, glass: &Tube, front: f64, rear: f64) -> Vec<Part> {
    let mut out = Vec::new();
    let long = front - rear;
    let block = |at: V, size: P3, r: f64, rot: P3, m: &str| Part::Box {
        at: p3(at),
        size,
        r,
        rot,
        m: m.into(),
        top: [1.0, 1.0],
        both: false,
    };
    if c.cord {
        let n = (long / 0.022).ceil().max(8.0) as usize;
        let waves = (long / 0.36).round().max(1.0);
        let p = (0..=n)
            .map(|i| {
                let s = i as f64 / n as f64;
                let z = mix(front - c.wide - 0.03, rear + 0.16 * long, s);
                let x = 0.052 * (waves * s * std::f64::consts::TAU).sin();
                [x, glass.high(x.abs(), z, true) - 0.0085, z]
            })
            .collect();
        out.push(Part::Tube { p, r: 0.0030, m: "tone1".into(), n: 6, lin: false, both: false });
    }
    if c.mirrors > 0 {
        let z = front - c.wide * 0.9;
        let ring = Line::new(glass.round(z, 12));
        let shares: &[f64] = if c.mirrors > 1 { &[1.0, 0.60] } else { &[1.0] };
        for s in shares {
            let at = ring.length() * s;
            let (p, way) = (ring.along(at), ring.tangent(at));
            // Towards the head.
            let into = v(-way.y.abs(), -way.x.abs(), 0.0).unit();
            let sides: &[f64] = if *s < 1.0 { &[1.0, -1.0] } else { &[1.0] };
            for k in sides {
                let flip = |q: V| v(q.x * k, q.y, q.z);
                let roll =
                    if *s < 1.0 { -k * into.x.abs().atan2(into.y.abs()).to_degrees() } else { 0.0 };
                let m = flip(p + into * 0.040);
                let rot = [-14.0, 0.0, roll];
                out.push(block(m, [0.120, 0.050, 0.016], 0.007, rot, "tone2"));
                out.push(block(m - Z * 0.0072, [0.106, 0.037, 0.004], 0.003, rot, "mirror"));
                let q = [p3(m + Z * 0.004), p3(flip(p + into * 0.006) + Z * 0.012)].to_vec();
                out.push(Part::Tube {
                    p: q,
                    r: 0.0065,
                    m: "satin".into(),
                    n: 8,
                    lin: true,
                    both: false,
                });
            }
        }
    }
    if !c.opens.is_empty() {
        let sill = glass.line(0.0);
        for k in 0..4 {
            let z = mix(front - 0.12, rear + 0.14 * long, f64::from(k) / 3.0);
            let Some(w) = sill.windows(2).find(|w| w[0].z >= z && w[1].z <= z) else { continue };
            let p = w[0].lerp(w[1], (w[0].z - z) / (w[0].z - w[1].z).max(1e-9));
            for s in [1.0, -1.0] {
                let q = v(s * (p.x - 0.016), p.y - 0.012, z);
                out.push(block(q, [0.012, 0.034, 0.050], 0.003, [0.0; 3], "satin"));
            }
        }
    }
    out
}

/// A part of both sides.
/// On the right side alone.
fn flipped(p: Part) -> Part {
    match doubled(p) {
        Part::Group { parts, at, rot, scale, n, step, round, axis, .. } => {
            Part::Group { parts, at, rot, scale, n, step, round, axis, both: false, flip: true }
        }
        p => p,
    }
}

fn doubled(p: Part) -> Part {
    Part::Group {
        parts: vec![p],
        at: [0.0; 3],
        rot: [0.0; 3],
        scale: 1.0,
        n: [1; 3],
        step: [0.0; 3],
        round: 0,
        axis: [0.0, 1.0, 0.0],
        both: true,
        flip: false,
    }
}
