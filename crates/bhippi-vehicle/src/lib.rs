//! The vehicle maker (engine plan G3.48). A vehicle is a settings file
//! ([`Spec`]): smooth master surfaces, the lines its panels are cut along,
//! and what is fitted to it. [`make`] models it in quads and gives a `.glb`
//! that keeps to `docs/vehicles/CONTRACT.md`: wheels as nodes of their own,
//! one unique unwrap for everything outside, a baked map of sky light,
//! edges and thrown mud, and materials that say what they are.
//!
//! All shapes, pictures and letters are made here.

mod atlas;
mod bake;
mod face;
mod font;
pub mod gauge;
pub mod look;
mod maps;
mod master;
mod math;
mod mats;
mod mesh;
mod panel;
mod parts;
mod screens;
mod seams;
mod shop;
pub mod spec;
mod tree;

use std::collections::{BTreeMap, HashMap};

use bhippi_formats::glb_scene::{
    Scene, SceneLamp, SceneLight, SceneMaterial, SceneMesh, SceneNode, SceneTexture, write_scene,
};

use math::*;
use mats::{Mat, hex};
use mesh::Geo;
use panel::{End, Hole, Net, crossing};
use parts::{cabin, lamp, trim, wheel};
use shop::Shop;
pub use spec::Spec;
use spec::{Panel, Part};

/// The file ending of a vehicle's settings.
pub const FILE: &str = ".vehicle.json";
pub const LICENCE: &str = "CC0-1.0";

/// Where a lamp gives its light, so that its own mirrors can show it.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Light {
    /// `strip`: a line of points; `spot`: one point; `beam`: one point that
    /// throws its light along `dir`.
    pub kind: &'static str,
    /// What it does: one of the functions in "Lamps" of the contract.
    pub group: &'static str,
    pub p: Vec<[f32; 3]>,
    pub r: f32,
    pub dir: [f32; 3],
}

impl Light {
    fn new(kind: &'static str, group: &'static str, p: &[V], r: f64, dir: V) -> Light {
        let round = |v: [f32; 3]| v.map(|c| (c * 1e4).round() / 1e4);
        Light {
            kind,
            group,
            p: p.iter().map(|p| round(p.f32())).collect(),
            r: (r * 1e4).round() as f32 / 1e4,
            dir: round(dir.f32()),
        }
    }
    fn mirrored(&self) -> Light {
        let turn = |p: &[f32; 3]| [-p[0], p[1], p[2]];
        Light { p: self.p.iter().map(turn).collect(), dir: turn(&self.dir), ..self.clone() }
    }
}

/// Numbers about a finished vehicle.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Facts {
    pub name: String,
    pub quads: usize,
    pub triangles: usize,
    pub vertices: usize,
    /// Quads as a share of all faces.
    pub quad_share: f64,
    /// The shelf it stands on.
    pub category: String,
    /// Across, up, long, in metres.
    pub size_m: [f32; 3],
    pub materials: usize,
    pub textures: usize,
    /// Metres of surface on one side of the wear map.
    pub map_metres: f64,
    /// Where its lamps give their light, both sides.
    pub lights: Vec<Light>,
    /// The driver's eye, and the hip point of every seat.
    pub eye: Option<[f32; 3]>,
    pub seats: Vec<[f32; 3]>,
}

pub struct Vehicle {
    pub scene: Scene,
    pub facts: Facts,
}

impl Vehicle {
    pub fn glb(&self) -> Result<Vec<u8>, String> {
        write_scene(&self.scene)
    }
}

/// Reads a settings file.
pub fn read(text: &str) -> Result<Spec, String> {
    let spec: Spec = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if spec.format != "bhippi-vehicle" {
        return Err("a vehicle's settings start with \"format\": \"bhippi-vehicle\"".into());
    }
    Ok(spec)
}

/// The bare master surface, to look at the shape by itself.
pub fn shape(spec: &Spec, master: &str) -> Result<Vehicle, String> {
    let shop = Shop::new(spec)?;
    let (p, n, t) = shop.master(Some(master))?.shown();
    let (mut lo, mut hi) = (V::of([1e9; 3]), V::of([-1e9; 3]));
    for q in &p {
        lo = v(lo.x.min(q.x), lo.y.min(q.y), lo.z.min(q.z));
        hi = v(hi.x.max(q.x), hi.y.max(q.y), hi.z.max(q.z));
    }
    let mut paint = mats::base(Mat::Paint);
    tint(spec, Mat::Paint, &mut paint)?;
    let facts = Facts {
        name: spec.name.clone(),
        triangles: t.len(),
        quads: t.len() / 2,
        quad_share: 1.0,
        size_m: (hi - lo).f32(),
        ..Facts::default()
    };
    let scene = Scene {
        name: format!("{} shape", spec.name),
        textures: Vec::new(),
        materials: vec![paint],
        nodes: vec![SceneNode {
            name: "body".into(),
            parent: None,
            translation: [0.0; 3],
            meshes: vec![SceneMesh {
                name: "shape".into(),
                positions: p.iter().map(|p| p.f32()).collect(),
                normals: n.iter().map(|p| p.f32()).collect(),
                uvs: vec![[0.0; 2]; p.len()],
                indices: t.into_iter().flatten().collect(),
                material: 0,
            }],
        }],
        ..Scene::default()
    };
    Ok(Vehicle { scene, facts })
}

/// A panel's side as it is asked for: one curve, or several, each from
/// where it meets the one before to where it meets the next.
enum Edge<'a> {
    Drawn(Vec<(&'a str, &'a shop::Drawn)>),
    Middle,
    Straight,
    /// Across the tip between its neighbours, where they are this far apart.
    Tip(f64),
}

/// The four sides of a panel, cut where their curves meet.
#[derive(Clone)]
struct Sides {
    lines: [Line; 4],
    /// Where a side turns from one curve to the next, 0 to 1 along it.
    turns: [Vec<f64>; 4],
    /// The part of each curve that was used, and by which side.
    used: Vec<(usize, String, f64, f64)>,
    /// Rounded corners in its sides that lie beside the drawn curves.
    bows: Vec<Line>,
    /// Stretches of each side, 0 to 1 along it, where the next panel is the
    /// same piece of metal.
    joined: [Vec<[f64; 2]>; 4],
}

fn meet(a: (&str, &shop::Drawn), b: (&str, &shop::Drawn)) -> Result<(f64, f64, V), String> {
    let (s, t, off) = crossing(&a.1.line, &b.1.line);
    let q = a.1.line.along(s);
    if off > 0.03 {
        return Err(format!(
            "the curves {} and {} do not meet: they pass {:.0} mm apart near x {:.3} y {:.3} z {:.3}",
            a.0,
            b.0,
            off * 1000.0,
            q.x,
            q.y,
            q.z
        ));
    }
    Ok((s, t, q.lerp(b.1.line.along(t), 0.5)))
}

fn sides(shop: &Shop, p: &Panel) -> Result<Sides, String> {
    if p.s.len() != 4 {
        return Err("a panel has four sides".into());
    }
    let on = shop.master(p.on.as_deref())?;
    let mut e: Vec<Edge<'_>> = Vec::new();
    for s in &p.s {
        e.push(match s.as_str() {
            "@c" => Edge::Middle,
            "-" => Edge::Straight,
            tip if tip.starts_with('~') => Edge::Tip(if tip.len() > 1 {
                tip[1..].parse().map_err(|_| format!("{tip} is no width, as in ~0.013"))?
            } else {
                0.013
            }),
            names => Edge::Drawn(
                names.split('+').map(|n| Ok((n, shop.line(n)?))).collect::<Result<_, String>>()?,
            ),
        });
    }
    // Where each side starts and ends along its first and last curve.
    let mut start = [None::<f64>; 4];
    let mut end = [None::<f64>; 4];
    let mut corner = [None::<V>; 4];
    for k in 0..4 {
        let j = (k + 1) % 4;
        match (&e[k], &e[j]) {
            (Edge::Drawn(a), Edge::Drawn(b)) => {
                let (s, t, at) = meet(a[a.len() - 1], b[0])?;
                end[k] = Some(s);
                start[j] = Some(t);
                corner[k] = Some(at);
            }
            (Edge::Drawn(a), Edge::Middle) => {
                let l = &a[a.len() - 1].1.line;
                let s = middle_end(l);
                end[k] = Some(s);
                corner[k] = Some(v(0.0, l.along(s).y, l.along(s).z));
            }
            (Edge::Middle, Edge::Drawn(b)) => {
                let l = &b[0].1.line;
                let s = middle_end(l);
                start[j] = Some(s);
                corner[k] = Some(v(0.0, l.along(s).y, l.along(s).z));
            }
            _ => {}
        }
    }
    for k in 0..4 {
        let Edge::Tip(wide) = e[k] else { continue };
        let (before, after, across) = ((k + 3) % 4, (k + 1) % 4, (k + 2) % 4);
        let (Edge::Drawn(a), Edge::Drawn(b)) = (&e[before], &e[after]) else {
            return Err("the sides next to a tip `~` must be curves".into());
        };
        let (a, b) = (&a[a.len() - 1].1.line, &b[0].1.line);
        // They run together away from the side across.
        let (Some(from), Some(to)) = (start[before].or(end[across]), end[after].or(start[across])) else {
            return Err("the side across from a tip `~` must be a curve".into());
        };
        let mut best: Option<(f64, f64, f64)> = None;
        for ahead in [true, false] {
            let (lo, hi) = if ahead { (from, a.length()) } else { (0.0, from) };
            if hi - lo < 0.02 {
                continue;
            }
            let (s, t, off) = crossing(&a.part(lo, hi), b);
            // The side across is no tip.
            let s = s + lo;
            if (s - from).abs() > 0.02 && best.is_none_or(|b| off < b.2) {
                best = Some((s, t, off));
            }
        }
        let Some((s, t, off)) = best.filter(|b| b.2 < wide) else {
            return Err(format!("{} and {} do not run together to a tip", p.s[before], p.s[after]));
        };
        let _ = off;
        let (wa, wb) = ((from - s).signum(), (to - t).signum());
        let place = |d: f64| (a.along(s + wa * d), b.along(t + wb * d));
        let (mut lo, mut hi) = (0.0, (from - s).abs().min((to - t).abs()) * 0.8);
        for _ in 0..40 {
            let d = (lo + hi) / 2.0;
            let (p, q) = place(d);
            if (p - q).len() < wide { lo = d } else { hi = d }
        }
        let (p, q) = place(hi);
        (end[before], corner[before]) = (Some(s + wa * hi), Some(p));
        (start[after], corner[k]) = (Some(t + wb * hi), Some(q));
    }
    // Straight sides start where their neighbours end, away from the
    // corner that is known.
    let other = |l: &Line, s: Option<f64>, open: f64| {
        s.map_or(open, |s| if s < l.length() / 2.0 { l.length() } else { 0.0 })
    };
    for k in 0..4 {
        if !matches!(e[k], Edge::Straight) {
            continue;
        }
        let (before, after) = ((k + 3) % 4, (k + 1) % 4);
        if let Edge::Drawn(a) = &e[before] {
            let l = &a[a.len() - 1].1.line;
            let s = if a.len() == 1 { other(l, start[before], l.length()) } else { l.length() };
            end[before] = Some(s);
            corner[before] = Some(l.along(s));
        }
        if let Edge::Drawn(b) = &e[after] {
            let l = &b[0].1.line;
            let s = if b.len() == 1 { other(l, end[after], 0.0) } else { 0.0 };
            start[after] = Some(s);
            corner[k] = Some(l.along(s));
        }
    }
    let mut used = Vec::new();
    let mut turns: [Vec<f64>; 4] = Default::default();
    let mut out: Vec<Line> = Vec::new();
    for k in 0..4 {
        let (Some(a), Some(b)) = (corner[(k + 3) % 4], corner[k]) else {
            return Err(format!("the corners of side {k} could not be found"));
        };
        let mut p3: Vec<V> = Vec::new();
        let mut marks: Vec<usize> = Vec::new();
        match &e[k] {
            Edge::Drawn(list) => {
                let mut from = start[k].unwrap_or(0.0);
                for (i, (name, d)) in list.iter().enumerate() {
                    let (to, next, at) = match list.get(i + 1) {
                        Some(n) => {
                            let (s, t, at) = meet((name, d), *n)?;
                            (s, t, Some(at))
                        }
                        None => (end[k].unwrap_or(d.line.length()), 0.0, None),
                    };
                    let mut l = d.line.part(from, to).p;
                    if d.closed && (from - to).abs() > d.line.length() / 2.0 {
                        // The shorter way round.
                        let (lo, hi) = (from.min(to), from.max(to));
                        l = d.line.part(hi, d.line.length()).p;
                        l.pop();
                        l.extend(d.line.part(0.0, lo).p);
                        if from < to {
                            l.reverse();
                        }
                    } else {
                        used.push((k, (*name).to_string(), from.min(to), from.max(to)));
                    }
                    if let (Some(at), Some(q)) = (at, l.last_mut()) {
                        *q = at;
                    }
                    if i > 0 {
                        marks.push(p3.len() - 1);
                        l.remove(0);
                    }
                    p3.extend(l);
                    from = next;
                }
            }
            Edge::Middle if on.middle(a, b).is_some() => {
                p3 = on.middle(a, b).map(|l| l.even(64)).unwrap_or_default();
            }
            straight => {
                let steps = 32;
                p3 = (0..=steps)
                    .map(|i| {
                        let mut q = on.snap(a.lerp(b, i as f64 / steps as f64)).0;
                        if matches!(straight, Edge::Middle) {
                            q.x = 0.0;
                        }
                        q
                    })
                    .collect();
            }
        }
        let n = p3.len() - 1;
        p3[0] = a;
        p3[n] = b;
        let line = Line::new(p3);
        if line.length() < 1e-4 {
            return Err(format!("side {k} ({}) has no length", p.s[k]));
        }
        turns[k] = marks.iter().map(|i| line.at[*i] / line.length()).collect();
        out.push(line);
    }
    let lines: [Line; 4] = out.try_into().map_err(|_| "a panel has four sides")?;
    Ok(Sides { lines, turns, used, bows: Vec::new(), joined: Default::default() })
}

fn middle_end(l: &Line) -> f64 {
    if l.p[0].x.abs() <= l.p[l.p.len() - 1].x.abs() { 0.0 } else { l.length() }
}

type Used = Vec<(usize, String, f64, f64)>;

/// Measures the gaps between a vehicle's panels.
pub fn gauge(spec: &Spec) -> Result<Vec<gauge::Seam>, String> {
    let mut shop = Shop::new(spec)?;
    let sides = seams::fit(&mut shop, spec)?;
    let mut all = Vec::new();
    for (p, s) in spec.panels.iter().zip(sides) {
        let mut rims = Vec::new();
        panel(&shop, spec, p, s, &mut rims).map_err(|e| format!("panel {}: {e}", p.n))?;
        let gap = p.gap.unwrap_or(if spec.gap > 0.0 { spec.gap } else { 0.004 });
        all.push((p.n.clone(), p.s.clone(), gap, rims));
    }
    Ok(gauge::measure(&all))
}

fn panel(
    shop: &Shop,
    spec: &Spec,
    p: &Panel,
    sides: Sides,
    rims: &mut Vec<gauge::Rim>,
) -> Result<(Geo, Used), String> {
    let on = shop.master(p.on.as_deref())?;
    let Sides { lines: sides, turns, used, joined, .. } = sides;
    let mut ends = [End::Gap; 4];
    for (k, c) in p.e.chars().enumerate().take(4) {
        if c == 'j' {
            ends[k] = End::Joined;
        }
    }
    for k in 0..4 {
        if p.s[k] == "@c" {
            ends[k] = End::Middle;
        }
    }
    let mut holes = Vec::new();
    for h in &p.holes {
        let d = shop.line(&h.c)?;
        let dir = h.dir.map_or(v(-1.0, 0.0, 0.0), |a| V::of(a).unit());
        holes.push(Hole {
            line: d.line.p.clone(),
            roll: h.roll,
            liner: if h.deep > 0.0 { Some((dir, h.deep, trim::mat(&h.m)?)) } else { None },
        });
    }
    let mut guides = Vec::new();
    for g in &p.guides {
        // From the left side to the right one.
        let d = &shop.line(g)?.line;
        let (a, _, off_a) = crossing(d, &sides[3]);
        let (b, _, off_b) = crossing(d, &sides[1]);
        if off_a > 0.03 || off_b > 0.03 {
            return Err(format!(
                "the guide {g} does not reach from the left side to the right one"
            ));
        }
        guides.push(d.part(a, b));
    }
    let middle = ends.contains(&End::Middle);
    let net = Net {
        on,
        sides,
        ends,
        holes,
        size: p.q.unwrap_or(if spec.quad > 0.0 { spec.quad } else { 0.026 }),
        rim: match &p.rim {
            Some((w, m)) => Some((*w, trim::mat(m)?)),
            None => None,
        },
        mat: trim::mat(if p.m.is_empty() { "paint" } else { &p.m })?,
        gap: p.gap.unwrap_or(if spec.gap > 0.0 { spec.gap } else { 0.004 }),
        roll: p.roll.unwrap_or([0.0032, 0.020]),
        lift: p.lift,
        guides,
        turns,
        joined,
    };
    let g = net.build_with(rims)?;
    Ok((if middle { g } else { g.both() }, used))
}

fn pair(g: Geo, both: bool) -> Geo {
    if both { g.both() } else { g }
}

fn part(shop: &Shop, spec: &Spec, p: &Part) -> Result<Geo, String> {
    let m = trim::mat;
    Ok(match p {
        Part::Strip { c, from, to, w, h, off, lift, m: k, both, on } => pair(
            trim::strip(shop, c, on.as_deref(), [*from, *to], [*w, *h], *off, *lift, m(k)?)?,
            *both,
        ),
        Part::Tube { p, r, m: k, n, lin, both } => {
            if p.len() < 2 {
                return Err("a tube needs two points or more".into());
            }
            pair(mesh::tube(&trim::path(p, *lin), *r, *n, m(k)?).shaded(55.0), *both)
        }
        Part::Bar { p, w, h, r, up, m: k, lin, both } => {
            if p.len() < 2 {
                return Err("a bar needs two points or more".into());
            }
            let path = trim::path(p, *lin);
            let ups = vec![V::of(*up); path.len()];
            pair(
                mesh::sweep(&path, Some(&ups), &mesh::bar_section(*w, *h, *r), m(k)?).shaded(48.0),
                *both,
            )
        }
        Part::Box { at, size, r, rot, m: k, top, both } => {
            pair(trim::boxed(V::of(*at), *size, *r, *rot, *top, m(k)?), *both)
        }
        Part::Blob { at, size, pow, rot, m: k, n, both } => {
            let g = mesh::blob(*size, *pow, *n, m(k)?).shaded(60.0).turned(*rot).at(V::of(*at));
            pair(g, *both)
        }
        Part::Lathe { at, p, rot, m: k, n, both } => {
            let l: Vec<(f64, f64)> = p.iter().map(|a| (a[0], a[1].max(0.0004))).collect();
            if l.len() < 2 {
                return Err("a lathe needs two points or more".into());
            }
            pair(mesh::lathe(&l, *n, m(k)?).shaded(38.0).turned(*rot).at(V::of(*at)), *both)
        }
        Part::Loft { s, along, m: k, smooth, both } => {
            pair(trim::sections(s, along, *smooth, m(k)?)?, *both)
        }
        Part::Sheet { p, thick, bulge, m: k, both } => {
            pair(trim::sheet(p, *thick, *bulge, m(k)?)?, *both)
        }
        Part::Lamp { c, dir, depth, cover, house, items, shell, on, both } => {
            let g = lamp::lamp(
                shop,
                &lamp::LampShape {
                    c,
                    dir: V::of(*dir),
                    depth: *depth,
                    cover: m(cover)?,
                    house: m(house)?,
                    items,
                    on: on.as_deref(),
                    quad: if spec.quad > 0.0 { spec.quad.clamp(0.018, 0.026) } else { 0.022 },
                    shell: *shell,
                },
            )?;
            // One that runs across the middle has both its halves.
            pair(g, *both && shop.line(c)?.closed)
        }
        Part::Grille { c, dir, style, size, w, d, back, room,
            turn, m: k, frame, frame_m, on, both } => {
            let g = lamp::grille(
                shop,
                &lamp::GrilleShape {
                    c,
                    dir: V::of(*dir),
                    style,
                    size: *size,
                    w: *w,
                    d: *d,
                    back: *back,
                    room: *room,
                    turn: *turn,
                    roll: (spec.panels.iter().flat_map(|p| &p.holes))
                        .filter(|h| h.c == *c)
                        .fold(0.0, |a, h| h.roll[1].max(a)),
                    m: m(k)?,
                    frame: *frame,
                    frame_m: m(frame_m)?,
                    on: on.as_deref(),
                },
            )?;
            pair(g, *both)
        }
        Part::Mirror { at, size, foot, m: k, slim } => {
            trim::mirror(V::of(*at), V::of(*size), V::of(*foot), *slim, m(k)?).both()
        }
        Part::Handle { at, style, m: k, l, on } => {
            trim::handle(shop, *at, style, *l, m(k)?, on.as_deref())?.both()
        }
        Part::Spare { at, rot, axle, both } => {
            let a = spec.axles.get(*axle).ok_or("no such axle")?;
            let w = spec.wheels.get(&a.wheel).cloned().unwrap_or_default();
            let mut a = a.clone();
            a.disc = 0.0;
            a.dual = false;
            let g = wheel::wheel(&a, &w, 1.0);
            pair(g.turned(*rot).at(V::of(*at)), *both)
        }
        Part::Wiper { foot, tip, blade, on } => {
            trim::wiper(shop, *foot, *tip, *blade, on.as_deref())?
        }
        Part::Blade { s, m: k, both } => pair(trim::blade(s, m(k)?)?, *both),
        Part::Wing { at, span, chord, angle, thick, sweep, plate, feet, flap, m: k, plate_m } => {
            let at = V::of(*at);
            let shape = trim::WingShape {
                at,
                span: *span,
                chord: *chord,
                angle: *angle,
                thick: *thick,
                sweep: *sweep,
                flap: *flap,
            };
            let mut g = trim::wing(&shape, m(k)?);
            if plate[0] > 0.0 {
                let o = at + v(span / 2.0 + 0.006, sweep - plate[1] * 0.18, -chord * 0.10);
                g.add(
                    trim::boxed(
                        o,
                        [0.010, plate[1], plate[0]],
                        0.004,
                        [0.0; 3],
                        [1.0, 0.92],
                        m(plate_m)?,
                    )
                    .both(),
                );
            }
            for f in feet {
                // From its foot up to the wing, swept.
                let (foot, head) = (V::of(*f), v(f[0], at.y - thick * 0.4, at.z + chord * 0.06));
                let mid = foot.lerp(head, 0.55) + v(0.0, 0.0, 0.02);
                let line = spline(&[foot, mid, head], &[], false, 5);
                let ups = vec![X; line.len()];
                g.add(
                    mesh::sweep(
                        &line,
                        Some(&ups),
                        &mesh::bar_section(chord * 0.34, 0.012, 0.005),
                        m(plate_m)?,
                    )
                    .shaded(48.0)
                    .both(),
                );
            }
            g
        }
        Part::Exhaust { at, r, l, wide, rot, m: k, both } => {
            let mut at = V::of(*at);
            let mut skin = None;
            // A tip that points back stands out of the bodywork it goes
            // through, never flush with it.
            if rot.iter().all(|a| a.abs() < 12.0)
                && let Ok(body) = shop.master(None)
            {
                let mut far: Option<f64> = None;
                for i in 0..16 {
                    let a = f64::from(i) / 16.0 * std::f64::consts::TAU;
                    let (x, y) = (at.x + r * wide * 1.3 * a.cos(), at.y + r * 1.3 * a.sin());
                    let q = body.seen(spec::Side::R, x, y).0;
                    if (q.x - x).abs() < 0.012 && (q.y - y).abs() < 0.012 {
                        far = Some(far.map_or(q.z, |f: f64| f.min(q.z)));
                    }
                }
                if let Some(z) = far.filter(|z| (at.z - z).abs() < 0.16) {
                    at.z = at.z.min(z - 0.034);
                    skin = Some(z - at.z);
                }
            }
            pair(trim::exhaust(at, *r, *l, *wide, *rot, m(k)?, skin), *both)
        }
        Part::Plate { at, rot, text, size, both } => {
            pair(trim::plate(V::of(*at), *rot, text, *size), *both)
        }
        Part::Text { text, v: side, at, at3, rot, h, w, wide, d, m: k, on, both } => {
            // Letters of metal have a body to them; printed ones do not.
            let solid = matches!(m(k)?, Mat::Chrome | Mat::Satin | Mat::Gloss | Mat::Steel);
            let d = &if solid { d.max(h * 0.085) } else { *d };
            let g = if let Some(o) = at3 {
                let o = V::of(*o);
                trim::letters(text, *w, *wide, m(k)?, |q, up| v(q[0] * h, q[1] * h, up * d), Z)
                    .turned(*rot)
                    .at(o)
            } else {
                let master = shop.master(on.as_deref())?;
                let (mirror, face) = match side {
                    spec::Side::S => (-1.0, X),
                    spec::Side::T => (1.0, Y),
                    spec::Side::F => (1.0, Z),
                    spec::Side::R => (-1.0, -Z),
                };
                // On top they are read from the front of the vehicle.
                let rise = if *side == spec::Side::T { -h } else { *h };
                let put = |q: [f64; 2], up: f64| {
                    let (p, n) = master.seen(*side, at[0] + mirror * q[0] * h, at[1] + q[1] * rise);
                    p + n * (up * d)
                };
                let g = trim::letters(text, *w, *wide, m(k)?, put, face);
                if *both && *side == spec::Side::S {
                    // Letters must not be mirrored: the right side has its own.
                    let put = |q: [f64; 2], up: f64| {
                        let (p, n) = master.seen(*side, at[0] + q[0] * h, at[1] + q[1] * h);
                        (p + n * (up * d)).mirrored()
                    };
                    let mut g = g;
                    g.add(trim::letters(text, *w, *wide, m(k)?, put, -X));
                    return Ok(g);
                }
                g
            };
            g
        }
        Part::Floor { y, ends, x, fins } => {
            let wells: Vec<(f64, f64, f64)> = spec
                .axles
                .iter()
                .filter(|a| !a.open)
                .map(|a| (a.z, a.arch, trim::well_wall(a)))
                .collect();
            let mut g = trim::floor(shop.master(None)?, *y, *ends, *x, &wells, *fins);
            for a in spec.axles.iter().filter(|a| !a.open) {
                g.add(trim::well(shop, a, *y)?.both());
            }
            g
        }
        Part::Seat { at, style, m: k, m2, both } => {
            pair(cabin::seat(V::of(*at), style, m(k)?, m(m2)?), *both)
        }
        Part::Steering { at, tilt, r, race } => cabin::steering(V::of(*at), *tilt, *r, *race),
    })
}

struct Piece {
    name: String,
    /// Where its node stands; its points are relative to it.
    at: V,
    geo: Geo,
    /// All of it is inside: no wear, no place in the one unwrap.
    inside: bool,
    /// Uses the unwrap of an earlier piece (the wheel on the other side).
    as_piece: Option<usize>,
    /// Islands from this one on take no light from others.
    solid: u32,
}

/// How far under the skin the roof and the pillars are lined.
const LINED: f64 = 0.024;

/// The cabin, its roof and pillars lined along the bodywork.
fn inside(shop: &Shop, spec: &Spec, sides: &[Sides], c: &spec::Cabin) -> Result<Geo, String> {
    let skin = shop.master(None).ok();
    let over = |x: f64, z: f64| -> f64 {
        let seen = skin.map(|s| s.seen(spec::Side::T, x, z).0);
        seen.filter(|p| (p.x - x).abs() < 0.03 && (p.z - z).abs() < 0.03 && (p.y - c.roof).abs() < 0.22)
            .map_or(c.roof, |p| p.y - LINED)
    };
    let mut g = cabin::cabin(c, &over)?;
    if c.roof <= 0.0 {
        return Ok(g);
    }
    let m = if c.style == "race" { Mat::RimDark } else { Mat::Lining };
    let ([z0, z1], belt) = (c.ends, c.belt[1]);
    for (p, s) in spec.panels.iter().zip(sides) {
        let clear = matches!(p.m.as_str(), "glass" | "privacy" | "frit" | "lens" | "mirror");
        if clear || p.on.is_some() || !p.holes.is_empty() {
            continue;
        }
        let copy = Panel {
            e: "jjjj".into(),
            guides: Vec::new(),
            q: Some(0.055),
            rim: None,
            lift: -LINED,
            back: None,
            gap: None,
            roll: None,
            ..p.clone()
        };
        // What cannot be lined this way stays bare; it is in the dark.
        let Ok((skin, _)) = panel(shop, spec, &copy, s.clone(), &mut Vec::new()) else { continue };
        let keep = |q: V, n: V| {
            let roof = n.y > 0.8;
            let [a, b] = c.roof_ends;
            q.y > belt + 0.030
                && q.z < z0 + 0.10
                && q.z > z1 - 0.04
                && (!roof || (q.z < a + 0.10 && q.z > b - 0.10))
        };
        let l = parts::doors::lining(skin, &keep, LINED - 0.001, m);
        if !l.q.is_empty() {
            g.add(l);
        }
    }
    Ok(g)
}

/// A light that stands on the vehicle by itself, not in a lamp with a cover.
struct Lit {
    m: Mat,
    at: V,
    r: f64,
    dir: V,
}

/// Lights that are plain parts: what they do, and where they are.
fn lit(p: &Part, g: &mut Geo, out: &mut Vec<Lit>) {
    if matches!(p, Part::Lamp { .. } | Part::Mirror { .. }) {
        return;
    }
    let strip = matches!(p, Part::Strip { .. });
    let mut boxes: BTreeMap<(Mat, bool), (V, V)> = BTreeMap::new();
    for k in 0..g.m.len() {
        let (a, c) = (g.p[g.q[k][0] as usize], g.p[g.q[k][2] as usize]);
        let m = match g.m[k] {
            Mat::LedWhite if strip => Mat::LampDay,
            Mat::LedRed if strip => Mat::LampTail,
            Mat::LedWhite => Mat::LampFog,
            Mat::LedAmber => Mat::LampMarker,
            Mat::LedRed => Mat::LampThird,
            m => m,
        };
        g.m[k] = m;
        if m.lamp().is_empty() {
            continue;
        }
        let e = boxes.entry((m, a.x + c.x < 0.0)).or_insert((a, a));
        for q in g.q[k] {
            let q = g.p[q as usize];
            e.0 = v(e.0.x.min(q.x), e.0.y.min(q.y), e.0.z.min(q.z));
            e.1 = v(e.1.x.max(q.x), e.1.y.max(q.y), e.1.z.max(q.z));
        }
    }
    if boxes.is_empty() {
        return;
    }
    // When its turn comes in a signal: `lamp_turn@0.5`.
    let name = serde_json::to_value(p).ok().and_then(|p| Some(p.get("m")?.as_str()?.to_string()));
    let turn = name.and_then(|n| n.split_once('@')?.1.parse::<f64>().ok()).unwrap_or(0.0);
    let seen: Vec<bool> = {
        let mut s = vec![false; g.p.len()];
        for (q, _) in g.q.iter().zip(&g.m).filter(|(_, m)| !m.lamp().is_empty()) {
            q.iter().for_each(|i| s[*i as usize] = true);
        }
        s
    };
    for (uv, _) in g.uv.iter_mut().zip(&seen).filter(|(_, s)| **s) {
        *uv = [turn, 0.0];
    }
    for ((m, _), (lo, hi)) in boxes {
        let at = (lo + hi) * 0.5;
        let r = ((hi.x - lo.x).max(hi.y - lo.y) * 0.5).clamp(0.004, 0.12);
        let rear = m.lamp().iter().any(|g| matches!(g.0, "tail" | "brake" | "reverse"));
        let dir = if rear || (at.z < 0.0 && m != Mat::LampFog) { -Z } else { Z };
        out.push(Lit { m, at, r, dir });
    }
}

/// Lights that stand close together count as one.
fn cluster(all: &[Lit], out: &mut Vec<Light>) {
    let mut left: Vec<&Lit> = all.iter().collect();
    while let Some(first) = left.first().copied() {
        let (near, far): (Vec<&Lit>, Vec<&Lit>) = left.iter().partition(|l| {
            l.m == first.m && l.at.x * first.at.x >= 0.0 && (l.at - first.at).len() < 0.75
        });
        let n = near.len() as f64;
        let at = near.iter().fold(V::default(), |a, l| a + l.at) * (1.0 / n);
        let r = near.iter().map(|l| (l.at - at).len() + l.r).fold(0.0, f64::max);
        let beam = first.m.lamp().iter().any(|g| matches!(g.0, "beam" | "high" | "fog"));
        let kind = if beam { "beam" } else { "spot" };
        parts::lamp::shine(out, kind, first.m, &[at], r.min(0.2), first.dir);
        left = far;
    }
}

/// Models a vehicle.
pub fn make(spec: &Spec) -> Result<Vehicle, String> {
    let mut shop = Shop::new(spec)?;
    let sides = seams::fit(&mut shop, spec)?;
    let shop = shop;
    let mut body = Geo::default();
    let mut cuts: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for (p, s) in spec.panels.iter().zip(&sides) {
        let (g, used) = panel(&shop, spec, p, s.clone(), &mut Vec::new())
            .map_err(|e| format!("panel {}: {e}", p.n))?;
        body.add(g);
        for b in &s.bows {
            body.add(trim::behind(shop.master(p.on.as_deref())?, b).both());
        }
        for (k, name, a, b) in used {
            if p.e.chars().nth(k) == Some('j') {
                continue;
            }
            let c = cuts.entry(name).or_insert((a, b));
            *c = (c.0.min(a), c.1.max(b));
        }
    }
    // Two that are one piece of metal also fill the tip of the window
    // between them.
    for pair in &spec.join {
        let of = |n: &String| spec.panels.iter().position(|p| p.n == *n);
        let (Some(a), Some(b)) = (of(&pair[0]), of(&pair[1])) else { continue };
        for t in &shop.tips {
            let near = |i: usize| sides[i].lines.iter().any(|l| l.nearest(t.at).1 < 0.012);
            if near(a) && near(b) {
                let m = &spec.panels[a].m;
                let m = trim::mat(if m.is_empty() { "paint" } else { m })?;
                body.add(trim::web(&shop, t, 0.013, m)?.both());
            }
        }
    }
    // Something dark behind every shut line.
    for (name, (a, b)) in &cuts {
        let d = shop.line(name)?;
        let long = d.line.length();
        if long < 0.05 {
            continue;
        }
        // Not across an open wheel arch.
        let clear = |s: f64| -> bool {
            let p = d.line.along(s);
            spec.axles.iter().filter(|x| !x.open).all(|x| {
                let (dz, dy) = (p.z - x.z, p.y - x.r - x.arch_up);
                let far = if dy > 0.0 { (dz * dz + dy * dy).sqrt() } else { dz.abs() };
                p.x < x.x - x.w || far > x.arch + 0.004
            })
        };
        let steps = ((b - a) / 0.01).ceil().max(1.0) as usize;
        let mut from: Option<f64> = None;
        for i in 0..=steps + 1 {
            let s = mix(*a, *b, i as f64 / steps as f64);
            if i <= steps && clear(s) {
                from.get_or_insert(s);
            } else if let Some(f) = from.take() {
                let to = (s - (b - a) / steps as f64).min(*b);
                if to - f > 0.03 {
                    let span = [f / long, to / long];
                    body.add(trim::backing(&shop, name, span)?.both());
                }
            }
        }
    }
    // Letters and strips lie so close that they would only smear the shade
    // on the metal under them.
    let mut thin = Geo::default();
    let count_parts = std::env::var_os("COUNT").is_some();
    let mut lamps: Vec<Lit> = Vec::new();
    for (i, p) in spec.parts.iter().enumerate() {
        let mut g = part(&shop, spec, p).map_err(|e| format!("part {i}: {e}"))?;
        lit(p, &mut g, &mut lamps);
        if count_parts {
            println!("part {i}: {} quads, {}", g.q.len(), format!("{p:?}").chars().take(70).collect::<String>());
        }
        if matches!(p, Part::Text { .. } | Part::Strip { .. }) { thin.add(g) } else { body.add(g) }
    }
    cluster(&lamps, &mut shop.lights.borrow_mut());
    let solid = body.islands();
    body.add(thin);
    let mut pieces = vec![Piece {
        name: "body".into(),
        at: V::default(),
        geo: body,
        inside: false,
        as_piece: None,
        solid,
    }];
    if let Some(c) = &spec.cabin {
        let mut g = inside(&shop, spec, &sides, c).map_err(|e| format!("cabin: {e}"))?;
        // The wheel wells take their room from it.
        let in_well = |p: V| {
            spec.axles.iter().filter(|a| !a.open).any(|a| {
                let (dz, dy) = (p.z - a.z, (p.y - a.r - a.arch_up).max(0.0));
                p.x.abs() > trim::well_wall(a) - 0.01 && (dz * dz + dy * dy).sqrt() < a.arch + 0.02
            })
        };
        let keep: Vec<bool> =
            g.q.iter().map(|q| !q.iter().any(|i| in_well(g.p[*i as usize]))).collect();
        let mut k = keep.iter();
        g.q.retain(|_| *k.next().unwrap_or(&true));
        let mut k = keep.iter();
        g.m.retain(|_| *k.next().unwrap_or(&true));
        pieces.push(Piece {
            name: "cabin".into(),
            at: V::default(),
            geo: g,
            inside: true,
            as_piece: None,
            solid: u32::MAX,
        });
    }
    let count = spec.axles.len();
    for (k, a) in spec.axles.iter().enumerate() {
        let w = spec
            .wheels
            .get(&a.wheel)
            .cloned()
            .ok_or_else(|| format!("axle {k}: there is no wheel called {}", a.wheel))?;
        let name = if k == 0 {
            "f".to_string()
        } else if k + 1 == count {
            "r".into()
        } else if count == 3 {
            "m".into()
        } else {
            format!("m{k}")
        };
        // What steers and springs with the wheel but does not turn with it.
        let hub = wheel::caliper(a, &w, 1.0);
        if !hub.p.is_empty() {
            let first = pieces.len();
            pieces.push(Piece {
                name: format!("hub_{name}l"),
                at: v(a.x, a.r, a.z),
                geo: hub,
                inside: false,
                as_piece: None,
                solid: u32::MAX,
            });
            pieces.push(Piece {
                name: format!("hub_{name}r"),
                at: v(-a.x, a.r, a.z),
                geo: wheel::caliper(a, &w, -1.0).mirrored(),
                inside: false,
                as_piece: Some(first),
                solid: u32::MAX,
            });
        }
        let left = wheel::wheel(a, &w, 1.0);
        let right = wheel::wheel(a, &w, -1.0).mirrored();
        if count_parts {
            println!("wheel {name}: {} quads", left.q.len());
        }
        let first = pieces.len();
        pieces.push(Piece {
            name: format!("wheel_{name}l"),
            at: v(a.x, a.r, a.z),
            geo: left,
            inside: false,
            as_piece: None,
            solid: u32::MAX,
        });
        pieces.push(Piece {
            name: format!("wheel_{name}r"),
            at: v(-a.x, a.r, a.z),
            geo: right,
            inside: false,
            as_piece: Some(first),
            solid: u32::MAX,
        });
    }
    let mut made = finish(spec, pieces)?;
    made.facts.lights = shop.lights.take();
    made.scene.lights = (made.facts.lights.iter())
        .map(|l| SceneLight { kind: l.kind, group: l.group, p: l.p.clone(), r: l.r, dir: l.dir })
        .collect();
    if let Some(c) = &spec.cabin {
        let (eye, seats) = cabin::places(c);
        made.facts.eye = Some(eye);
        made.facts.seats = seats;
    }
    Ok(made)
}

/// Unwraps, bakes, and puts the file's lists together.
fn finish(spec: &Spec, mut pieces: Vec<Piece>) -> Result<Vehicle, String> {
    // Nothing without a size.
    for p in &mut pieces {
        let g = &mut p.geo;
        let keep: Vec<bool> = g.q.iter().map(|q| g.face_normal(*q).len() > 1e-10).collect();
        let mut k = keep.iter();
        g.q.retain(|_| *k.next().unwrap_or(&true));
        let mut k = keep.iter();
        g.m.retain(|_| *k.next().unwrap_or(&true));
        if g.p.iter().chain(&g.n).any(|v| !(v.x + v.y + v.z).is_finite()) {
            return Err(format!("{} has a point that is not a number", p.name));
        }
    }
    // Which islands lie outside.
    let outside: Vec<Vec<bool>> = pieces
        .iter()
        .map(|p| {
            let mut o = vec![false; p.geo.islands() as usize];
            if !p.inside && p.as_piece.is_none() {
                for (q, m) in p.geo.q.iter().zip(&p.geo.m) {
                    if m.outside() {
                        o[p.geo.isl[q[0] as usize] as usize] = true;
                    }
                }
            }
            o
        })
        .collect();
    let meshes: Vec<&Geo> = pieces.iter().map(|p| &p.geo).collect();
    let (places, metres) =
        atlas::pack(&meshes, &|k, i| outside[k].get(i as usize).copied().unwrap_or(false));
    // Sky light: what stands still shades what stands still.
    let mut tris = Vec::new();
    for p in &pieces {
        bake::blockers(&p.geo, p.at, p.solid, &mut tris);
    }
    let all = tree::Tree::new(tris);
    let wheels: Vec<(f64, f64, f64)> = spec.axles.iter().map(|a| (a.z, a.r, a.x)).collect();
    let (mut lo, mut hi) = (V::of([1e9; 3]), V::of([-1e9; 3]));
    for p in &pieces {
        for q in &p.geo.p {
            let q = *q + p.at;
            lo = v(lo.x.min(q.x), lo.y.min(q.y), lo.z.min(q.z));
            hi = v(hi.x.max(q.x), hi.y.max(q.y), hi.z.max(q.z));
        }
    }
    let size = if metres > 5.0 { 2048 } else { 1024 };
    let mut guide = bake::Picture::new(size);
    let livery = bake::Livery::new(&spec.livery)?;
    let painted = !spec.livery.is_empty();
    let mut color = bake::Picture::new(if painted { 4096 } else { 1 });
    let mut skin: Vec<([[f64; 2]; 3], [V; 3], [V; 3], Mat)> = Vec::new();
    let paint = |m: Mat| -> [f32; 3] {
        let p = if m == Mat::Paint2 {
            spec.paint2.as_ref().unwrap_or(&spec.paint)
        } else {
            &spec.paint
        };
        hex(&p.color).unwrap_or([0.5, 0.0, 0.0])
    };
    for (k, p) in pieces.iter().enumerate() {
        if p.inside || p.as_piece.is_some() {
            continue;
        }
        let g = &p.geo;
        let light = if p.name == "body" || p.name.starts_with("hub_") {
            bake::sky(g, p.at, &all, 40, 0.9)
        } else {
            // A wheel turns: only its own shape shades it.
            let mut own = Vec::new();
            bake::blockers(g, V::default(), p.solid, &mut own);
            bake::sky(g, V::default(), &tree::Tree::new(own), 32, 0.35)
        };
        let edge = bake::edges(g);
        // Backwards: edges that roll in come first, and the skin over them.
        for (q, m) in g.q.iter().zip(&g.m).rev() {
            let place = &places[k][g.isl[q[0] as usize] as usize];
            if !place.used || !m.outside() {
                continue;
            }
            for t in [[0, 1, 2], [0, 2, 3]] {
                let ids = t.map(|c| q[c] as usize);
                if ids[1] == ids[2] {
                    continue;
                }
                let uv = ids.map(|i| place.uv(g.uv[i]));
                let value = ids.map(|i| {
                    let mud = if !p.name.starts_with("wheel_") {
                        bake::mud_at(g.p[i] + p.at, g.n[i], &wheels, (lo.z, hi.z))
                    } else {
                        0.85
                    };
                    [f64::from(light[i]), f64::from(edge[i]), mud]
                });
                guide.triangle(uv, |w| {
                    [0, 1, 2].map(|c| (0..3).map(|k| value[k][c] * w[k]).sum::<f64>() as f32)
                });
                if painted && matches!(m, Mat::Paint | Mat::Paint2) {
                    skin.push((uv, ids.map(|i| g.p[i] + p.at), ids.map(|i| g.n[i]), *m));
                }
            }
        }
    }
    guide.spread(4, [1.0, 0.0, 0.3]);
    let mut textures = vec![SceneTexture {
        name: "sky_edge_mud".into(),
        bytes: guide.png(false)?,
        mime: "image/png",
    }];
    let mut livery_at = None;
    if painted {
        let base = [paint(Mat::Paint), paint(Mat::Paint2)];
        let uv: Vec<[[f64; 2]; 3]> = skin.iter().map(|s| s.0).collect();
        color.triangles(&uv, &|i, w| {
            let (_, at, ns, m) = &skin[i];
            let q = at[0] * w[0] + at[1] * w[1] + at[2] * w[2];
            let n = ns[0] * w[0] + ns[1] * w[1] + ns[2] * w[2];
            livery.color(q, n.unit(), base[usize::from(*m == Mat::Paint2)], *m)
        });
        color.spread(5, base[0]);
        livery_at = Some(textures.len());
        textures.push(SceneTexture {
            name: "livery".into(),
            bytes: color.png(true)?,
            mime: "image/png",
        });
    }
    // Materials, each once, and the pictures they need.
    // What blinks is there once for each side.
    let side = |p: &Piece, q: &[u32; 4], m: Mat| -> u8 {
        if !m.blinks() {
            return 0;
        }
        let x: f64 = q.iter().map(|i| p.geo.p[*i as usize].x + p.at.x).sum();
        if x >= 0.0 { 1 } else { 2 }
    };
    let mut keys: BTreeMap<(Mat, bool, u8), usize> = BTreeMap::new();
    for p in &pieces {
        for (q, m) in p.geo.q.iter().zip(&p.geo.m) {
            let n = keys.len();
            keys.entry((*m, p.inside, side(p, q, *m))).or_insert(n);
        }
    }
    let mut tiles: HashMap<&'static str, usize> = HashMap::new();
    let mut materials: Vec<SceneMaterial> = vec![SceneMaterial::default(); keys.len()];
    let mut tiling: Vec<f64> = vec![1.0; keys.len()];
    for ((m, inside, half), at) in &keys {
        let mut s = mats::base(*m);
        tint(spec, *m, &mut s)?;
        // How wide the material's own picture is, in metres.
        let mut tile = |name: &'static str,
                        make: &dyn Fn() -> Result<Vec<u8>, String>|
         -> Result<usize, String> {
            if let Some(i) = tiles.get(name) {
                return Ok(*i);
            }
            textures.push(SceneTexture { name: name.into(), bytes: make()?, mime: "image/png" });
            tiles.insert(name, textures.len() - 1);
            Ok(textures.len() - 1)
        };
        let mut wide = 0.0;
        match m {
            Mat::Leather | Mat::Leather2 => {
                s.normal_texture = Some(tile("leather_normal", &maps::leather)?);
                s.normal_scale = 0.45;
                wide = 0.055;
            }
            Mat::Perf => {
                s.base_color_texture = Some(tile("perforated_color", &|| Ok(maps::perforated()?.0))?);
                s.normal_texture = Some(tile("perforated_normal", &|| Ok(maps::perforated()?.1))?);
                s.normal_scale = 0.8;
                wide = 0.018;
            }
            Mat::Quilt => {
                s.base_color_texture = Some(tile("quilted_color", &|| Ok(maps::quilted()?.0))?);
                s.normal_texture = Some(tile("quilted_normal", &|| Ok(maps::quilted()?.1))?);
                s.normal_scale = 1.0;
                wide = 0.060;
            }
            Mat::Stitch => {
                s.base_color_texture = Some(tile("stitch_color", &|| Ok(maps::stitch()?.0))?);
                s.normal_texture = Some(tile("stitch_normal", &|| Ok(maps::stitch()?.1))?);
            }
            Mat::Mesh => {
                s.base_color_texture = Some(tile("sieve_color", &|| Ok(maps::sieve()?.0))?);
                s.normal_texture = Some(tile("sieve_normal", &|| Ok(maps::sieve()?.1))?);
                wide = 0.012;
            }
            Mat::Belt => {
                s.normal_texture = Some(tile("webbing_normal", &maps::webbing)?);
                s.normal_scale = 0.7;
                wide = 0.024;
            }
            Mat::Wood => {
                s.base_color_texture = Some(tile("wood_color", &maps::wood)?);
                wide = 0.22;
            }
            Mat::Screen => {
                let glow = mats::base(Mat::Glow).emissive.map(f64::from);
                s.emissive_texture = Some(tile("screens", &|| screens::picture(glow))?);
            }
            Mat::Trim | Mat::Plastic => {
                s.normal_texture = Some(tile("grain_normal", &maps::grain)?);
                s.normal_scale = 0.35;
                wide = 0.07;
            }
            Mat::Lining => {
                s.normal_texture = Some(tile("cloth_normal", &maps::cloth)?);
                s.normal_scale = 0.35;
                wide = 0.035;
            }
            Mat::Fabric | Mat::Carpet => {
                s.normal_texture = Some(tile("cloth_normal", &maps::cloth)?);
                s.normal_scale = 0.8;
                wide = 0.06;
            }
            Mat::Carbon => {
                s.normal_texture = Some(tile("carbon_normal", &|| Ok(maps::carbon()?.1))?);
                s.normal_scale = 0.35;
                s.base_color_texture = Some(tile("carbon_color", &|| Ok(maps::carbon()?.0))?);
                s.base_color = [0.16, 0.165, 0.175, 1.0];
                wide = 0.10;
            }
            Mat::Satin | Mat::Steel => {
                s.normal_texture = Some(tile("brushed_normal", &maps::brushed)?);
                s.normal_scale = 0.25;
                wide = 0.12;
            }
            _ => {}
        }
        if painted && matches!(m, Mat::Paint | Mat::Paint2) {
            s.base_color_texture = livery_at;
            s.base_color = [1.0; 4];
        }
        if *inside {
            s.name = format!("{}_in", s.name);
            s.surface = "none";
        }
        if s.surface != "none" {
            s.occlusion_texture = Some(0);
            if wide > 0.0 {
                tiling[*at] = metres / wide;
                s.wear_uv = (wide / metres) as f32;
            }
        } else {
            tiling[*at] = if wide > 0.0 { 1.0 / wide } else { 1.0 };
        }
        s.double_sided =
            matches!(m, Mat::Glass | Mat::Privacy | Mat::Lens | Mat::LensRed | Mat::LensAmber);
        if !m.lamp().is_empty() {
            let side = ["both", "left", "right"][usize::from(*half)];
            if *half > 0 {
                s.name = format!("{}_{side}", s.name);
            }
            s.lamp = Some(SceneLamp { side, gives: m.lamp().to_vec() });
        }
        materials[*at] = s;
    }
    let mut facts = Facts {
        name: spec.name.clone(),
        category: spec.category.clone(),
        size_m: (hi - lo).f32(),
        materials: materials.len(),
        textures: textures.len(),
        map_metres: (metres * 100.0).round() / 100.0,
        ..Facts::default()
    };
    let mut faces = 0;
    let mut nodes: Vec<SceneNode> = Vec::new();
    for (k, p) in pieces.iter().enumerate() {
        let g = &p.geo;
        let from = p.as_piece.unwrap_or(k);
        let mut parts: BTreeMap<usize, (SceneMesh, HashMap<u32, u32>)> = BTreeMap::new();
        for (q, m) in g.q.iter().zip(&g.m) {
            let at = keys[&(*m, p.inside, side(p, q, *m))];
            let (mesh, names) = parts.entry(at).or_insert_with(|| {
                (
                    SceneMesh {
                        name: format!("{}_{}", p.name, m.name()),
                        material: at,
                        ..SceneMesh::default()
                    },
                    HashMap::new(),
                )
            });
            let ids = q.map(|i| {
                *names.entry(i).or_insert_with(|| {
                    let i = i as usize;
                    // Rounded a little: the file packs better.
                    let round = |x: f32, s: f32| (x * s).round() / s;
                    mesh.positions.push(g.p[i].f32().map(|c| round(c, 32768.0)));
                    let n = g.n[i].f32();
                    mesh.normals.push(n);
                    let place = &places[from][g.isl[i] as usize];
                    let uv = if place.used && !p.inside { place.uv(g.uv[i]) } else { g.uv[i] };
                    mesh.uvs.push([(uv[0] * tiling[at]) as f32, (uv[1] * tiling[at]) as f32]);
                    mesh.positions.len() as u32 - 1
                })
            });
            faces += 1;
            if ids[2] == ids[3] {
                mesh.indices.extend([ids[0], ids[1], ids[2]]);
                facts.triangles += 1;
                continue;
            }
            // Folded along the shorter way across.
            let c = q.map(|i| g.p[i as usize]);
            let start = usize::from((c[2] - c[0]).len() > (c[3] - c[1]).len() * 1.0001);
            let o = [0, 1, 2, 3].map(|j| ids[(j + start) % 4]);
            mesh.indices.extend([o[0], o[1], o[2], o[0], o[2], o[3]]);
            facts.quads += 1;
            facts.triangles += 2;
        }
        let meshes: Vec<SceneMesh> = parts.into_values().map(|p| p.0).collect();
        facts.vertices += meshes.iter().map(|m| m.positions.len()).sum::<usize>();
        nodes.push(SceneNode {
            name: p.name.clone(),
            parent: None,
            translation: p.at.f32(),
            meshes,
        });
    }
    facts.quad_share = facts.quads as f64 / f64::from(faces.max(1));
    let scene =
        Scene { name: spec.name.clone(), textures, materials, nodes, ..Scene::default() };
    Ok(Vehicle { scene, facts })
}

/// The colours a settings file gives.
fn tint(spec: &Spec, m: Mat, s: &mut SceneMaterial) -> Result<(), String> {
    let paint = match m {
        Mat::Paint => Some(&spec.paint),
        Mat::Paint2 => Some(spec.paint2.as_ref().unwrap_or(&spec.paint)),
        _ => None,
    };
    if let Some(p) = paint {
        let c = hex(&p.color).ok_or_else(|| format!("{} is not a colour like #aabbcc", p.color))?;
        s.base_color = [c[0], c[1], c[2], 1.0];
        s.flakes = p.flakes;
        s.flake_size = p.flake_mm / 1000.0;
        s.roughness = p.roughness;
        s.clearcoat = p.coat;
        s.clearcoat_roughness = p.coat_roughness;
        // Flakes are aluminium: the more of them, the more metal it is.
        s.metallic = (p.flakes * 0.85).clamp(0.0, 0.9);
    }
    // The cabin's own colours follow its style and its leather.
    let style = spec.cabin.as_ref().map_or("", |c| c.style.as_str());
    let own = |name: &str| spec.colors.get(name).and_then(|c| hex(c));
    let set = |s: &mut SceneMaterial, c: [f32; 3]| s.base_color = [c[0], c[1], c[2], s.base_color[3]];
    match m {
        Mat::Perf | Mat::Quilt => {
            if let Some(c) = own("leather2") {
                set(s, c);
            }
        }
        Mat::Stitch => {
            let c = own("leather2").unwrap_or([0.28, 0.02, 0.02]);
            // Thread in the accent's colour, or light where that is dark.
            let bright = c[0].max(c[1]).max(c[2]);
            if bright > 0.06 {
                set(s, c.map(|x| (x * 1.5 + 0.01).min(0.85)));
            }
        }
        Mat::Lining if matches!(style, "sport" | "race") => set(s, [0.030, 0.030, 0.032]),
        Mat::Glow => {
            s.emissive = match style {
                "lux" => [1.0, 0.62, 0.28],
                "sport" => [1.0, 0.10, 0.05],
                _ => s.emissive,
            };
        }
        _ => {}
    }
    if let Some(c) = spec.colors.get(m.name()) {
        let c = hex(c).ok_or_else(|| format!("{c} is not a colour like #aabbcc"))?;
        s.base_color = [c[0], c[1], c[2], s.base_color[3]];
    }
    Ok(())
}
