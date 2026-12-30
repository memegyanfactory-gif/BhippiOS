//! The vehicle maker (engine plan G3.48). A vehicle is a settings file
//! ([`Spec`]): smooth master surfaces, the lines its panels are cut along,
//! and what is fitted to it. [`make`] models it in quads and gives a `.glb`
//! that keeps to `docs/vehicles/CONTRACT.md`: wheels as nodes of their own,
//! one unique unwrap for everything outside, a baked map of sky light,
//! edges and thrown mud, and materials that say what they are.
//!
//! All shapes, pictures and letters are made here.

pub mod air;
mod atlas;
mod bake;
mod belt;
mod face;
pub mod family;
mod flight;
mod folds;
mod font;
pub mod formula;
pub mod gauge;
mod hidden;
mod inset;
mod lamps;
pub mod look;
mod maps;
mod master;
mod math;
mod mats;
mod mesh;
mod panel;
mod parts;
mod readout;
mod road;
mod screens;
mod seams;
mod shop;
pub mod skins;
pub mod spec;
mod stance;
mod tree;
mod warp;
mod wear;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bhippi_formats::glb_scene::{
    Scene, SceneAim, SceneFollow, SceneLamp, SceneLight, SceneMaterial, SceneMesh, SceneMotion,
    SceneNode, SceneTexture, SceneView, write_scene,
};

pub use folds::Fold;
pub use lamps::{Lamp, Lamps, lamps};
use math::*;
use mats::{Mat, hex};
use mesh::Geo;
use panel::{End, Hole, Net, crossing};
use parts::{cabin, cycle, deck, house, lamp, onto, sea, slab, spot, trim, wheel};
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
    /// How high the water reaches, for what floats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waterline: Option<f64>,
    /// Places to look from that the settings name: "Bridge".
    pub views: Vec<spec::Look>,
    /// Places a game can use.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<spec::PlaceAt>,
    /// Its moving parts: node, how, the ends, what it is called.
    pub moves: Vec<Move>,
}

/// A part that moves, for whoever shows the vehicle.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Move {
    pub node: String,
    pub kind: String,
    pub axis: [f32; 3],
    pub range: [f32; 2],
    pub name: String,
}

pub struct Vehicle {
    pub scene: Scene,
    pub facts: Facts,
}

/// How large a panel or a part is.
#[derive(Clone, Debug)]
pub struct Count {
    /// `panel door`, `part 12`, `inside 3`.
    pub what: String,
    /// How its settings begin, for a part.
    pub kind: String,
    pub quads: usize,
    /// Where faces look another way than the shape they lie on.
    pub folds: Vec<Fold>,
}

impl Vehicle {
    pub fn glb(&self) -> Result<Vec<u8>, String> {
        write_scene(&self.scene)
    }
}

/// Reads a settings file that builds on no other.
pub fn read(text: &str) -> Result<Spec, String> {
    read_with(text, &|name| Err(format!("{name} is not there")))
}

/// Reads a settings file from a folder of them, with the files it builds on.
pub fn load(path: &std::path::Path) -> Result<Spec, String> {
    let open = |p: &std::path::Path| {
        std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
    };
    let dir = path.parent().unwrap_or(std::path::Path::new("."));
    read_with(&open(path)?, &|name| open(&dir.join(name)))
}

/// Reads a settings file; `fetch` finds the ones it builds on by name.
pub fn read_with(text: &str, fetch: family::Fetch<'_>) -> Result<Spec, String> {
    let whole = family::whole(text, fetch)?;
    let mut spec: Spec = serde_json::from_value(whole).map_err(|e| e.to_string())?;
    if spec.format != "bhippi-vehicle" {
        return Err("a vehicle's settings start with \"format\": \"bhippi-vehicle\"".into());
    }
    let first: String = spec.name.chars().take(1).collect();
    for w in spec.wheels.values_mut().filter(|w| w.cap.is_empty()) {
        w.cap.clone_from(&first);
    }
    if let Some(c) = spec.cabin.as_mut().filter(|c| c.letter.is_empty()) {
        c.letter = first;
    }
    Ok(spec)
}

/// The bare master surface, to look at the shape by itself.
pub fn shape(spec: &Spec, master: &str) -> Result<Vehicle, String> {
    let spec = &air::expanded(&warp::stretched(spec))?;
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
            meshes: vec![SceneMesh {
                name: "shape".into(),
                positions: p.iter().map(|p| p.f32()).collect(),
                normals: n.iter().map(|p| p.f32()).collect(),
                uvs: vec![[0.0; 2]; p.len()],
                uvs2: Vec::new(),
                indices: t.into_iter().flatten().collect(),
                material: 0,
            }],
            ..SceneNode::default()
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
                let s = middle_end(l, j);
                end[k] = Some(s);
                corner[k] = Some(v(0.0, l.along(s).y, l.along(s).z));
            }
            (Edge::Middle, Edge::Drawn(b)) => {
                let l = &b[0].1.line;
                let s = middle_end(l, k);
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
        let (Some(from), Some(to)) = (start[before].or(end[across]), end[after].or(start[across]))
        else {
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

/// The end of a curve that lies in the middle. One that has both there (it
/// goes round a fuselage) is taken by its lower end for a panel's side 0 and
/// by its upper end for side 2.
fn middle_end(l: &Line, side: usize) -> f64 {
    let (a, b) = (l.p[0], l.p[l.p.len() - 1]);
    let first = if a.x.abs() < 1e-6 && b.x.abs() < 1e-6 && (a - b).len() > 1e-3 {
        (a.y < b.y) == (side == 0)
    } else {
        a.x.abs() <= b.x.abs()
    };
    if first { 0.0 } else { l.length() }
}

type Used = Vec<(usize, String, f64, f64)>;

/// Measures the gaps between a vehicle's panels.
pub fn gauge(spec: &Spec) -> Result<Vec<gauge::Seam>, String> {
    let spec = &air::expanded(&warp::stretched(spec))?;
    let mut all = gaps(spec)?;
    // Things of their own have shut lines too.
    for n in spec.nodes.iter().filter(|n| n.local && n.like.is_empty()) {
        let own = gauge(&alone(spec, n)).map_err(|e| format!("node {}: {e}", n.n))?;
        all.extend(
            own.into_iter().map(|s| gauge::Seam { panel: format!("{}/{}", n.n, s.panel), ..s }),
        );
    }
    Ok(all)
}

fn gaps(spec: &Spec) -> Result<Vec<gauge::Seam>, String> {
    let mut shop = Shop::new(spec)?;
    let sides = seams::fit(&mut shop, spec)?;
    let mut all = Vec::new();
    for (p, s) in spec.panels.iter().zip(sides) {
        let mut rims = Vec::new();
        panel(&shop, spec, p, s, &mut rims).map_err(|e| format!("panel {}: {e}", p.n))?;
        // A free edge has no neighbour to keep a gap to, and at a closed end
        // (`c`) the neighbour is a part.
        rims.retain(|r| !matches!(p.e.chars().nth(r.side), Some('f' | 'c')));
        let gap = p.gap.unwrap_or(if spec.gap > 0.0 { spec.gap } else { 0.004 });
        let only = one_side(p)?;
        if only.is_some_and(|s| s < 0.0) {
            rims = rims.into_iter().map(gauge::Rim::mirrored).collect();
        }
        all.push((p.n.clone(), p.s.clone(), gap, rims, only.is_some()));
    }
    Ok(gauge::measure(&all))
}

/// A finished panel: one side of the vehicle, or all of it when it runs
/// across the middle.
struct Skin {
    g: Geo,
    whole: bool,
    used: Used,
    only: Option<f64>,
}

impl Skin {
    fn both(self) -> Geo {
        if self.whole { self.g } else { sided(self.g, self.only) }
    }
}

/// The side a panel is made for alone: 1 left, -1 right.
fn one_side(p: &Panel) -> Result<Option<f64>, String> {
    match p.only.as_deref() {
        None => Ok(None),
        Some(_) if p.s.iter().any(|s| s == "@c") => {
            Err(format!("panel {}: it crosses the middle, so it is on both sides", p.n))
        }
        Some("l") => Ok(Some(1.0)),
        Some("r") => Ok(Some(-1.0)),
        Some(o) => Err(format!("panel {}: only is l or r, not {o}", p.n)),
    }
}

/// On both sides, or on the one it is made for.
fn sided(g: Geo, only: Option<f64>) -> Geo {
    match only {
        None => g.both(),
        Some(s) if s < 0.0 => g.mirrored(),
        Some(_) => g,
    }
}

fn panel(
    shop: &Shop,
    spec: &Spec,
    p: &Panel,
    sides: Sides,
    rims: &mut Vec<gauge::Rim>,
) -> Result<Skin, String> {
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
        let dir = h.dir.map(|a| V::of(a).unit());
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
        let drawn = d.part(a, b);
        // One a pressing runs along is where it has to be.
        if spec.press.iter().any(|f| f.c.as_deref() == Some(g.as_str())) {
            guides.push(drawn);
            continue;
        }
        // Along the edge it stands for, and a little further, to be cut anew.
        let mut l = on.crest(&drawn).p;
        let n = l.len();
        let (head, tail) = ((l[0] - l[2]).unit(), (l[n - 1] - l[n - 3]).unit());
        l.insert(0, on.snap(l[0] + head * 0.03).0);
        l.push(on.snap(l[n] + tail * 0.03).0);
        let l = Line::new(l);
        let (a, _, off_a) = crossing(&l, &sides[3]);
        let (b, _, off_b) = crossing(&l, &sides[1]);
        let mut l = if off_a.max(off_b) < 0.004 { l.part(a, b) } else { drawn.clone() };
        // Rows need room beside it: not closer to a border, nor to the guide
        // before it, than it was drawn, unless two quads fit between.
        let q = p.q.unwrap_or(if spec.quad > 0.0 { spec.quad } else { 0.026 });
        for (o, away) in [(&sides[0], 1.7), (&sides[2], 1.7)]
            .into_iter()
            .chain(guides.last().map(|g: &Line| (g, 1.2)))
        {
            l = kept_away(on, &l, &drawn, o, q * away);
        }
        let near = |o: &Line| {
            (4..=44).map(|i| l.get(f64::from(i) / 48.0)).map(|p| o.nearest(p).1).fold(1.0, f64::min)
        };
        // An edge that runs into the panel's own border cannot be one of its
        // rows: all those between the two would be pressed into nothing.
        let squeezed = near(&sides[0]).min(near(&sides[2])) < q * 0.75
            || guides.last().is_some_and(|g| near(g) < q * 0.6);
        if !squeezed {
            guides.push(l);
        }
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
        soft: vec![false; guides.len()],
        rows: true,
        guides,
        turns,
        joined,
        back: p.back.as_deref().map(trim::mat).transpose()?,
    };
    // Of several nets the cleanest one: with a row along a wide opening and
    // without, and with smaller quads, as two openings close together need
    // them. One without a fold is taken at once.
    let follows = inset::laid(&net).guides.len() > net.guides.len();
    let mut best: Option<(f64, Geo, Vec<gauge::Rim>)> = None;
    let mut fault = String::new();
    'found: for finer in [1.0, 0.84, 0.7, 0.58, 0.5] {
        for rows in [true, false].into_iter().filter(|r| follows || !*r) {
            let mut edges = Vec::new();
            let one = panel::Net { size: net.size * finer, rows, ..net.clone() };
            match one.build_with(&mut edges) {
                Ok(g) => {
                    let folded = folds::area(&g);
                    if std::env::var_os("BHIPPI_NETS").is_some() {
                        eprintln!("{} x{finer} rows {rows}: {folded:.0}", p.n);
                    }
                    // Smaller quads have to be worth it.
                    let much = if finer < 1.0 { 0.65 } else { 0.95 };
                    if best.as_ref().is_none_or(|b| folded < b.0 * much) {
                        best = Some((folded, g, edges));
                    }
                    if folded < 90.0 {
                        break 'found;
                    }
                }
                Err(e) => {
                    if std::env::var_os("BHIPPI_NETS").is_some() {
                        eprintln!("{} x{finer} rows {rows}: {e}", p.n);
                    }
                    if fault.is_empty() {
                        fault = e;
                    }
                }
            }
        }
        // Without openings smaller quads change nothing about a corner.
        if net.holes.is_empty() && best.is_some() {
            break;
        }
    }
    let Some((_, mut g, mut edges)) = best else { return Err(fault) };
    rims.append(&mut edges);
    if spec.livery.iter().any(|l| !l.m.is_empty()) {
        let livery = bake::Livery::new(&spec.livery)?;
        for k in 0..g.q.len() {
            let q = g.q[k];
            let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
            if let Some(name) = livery.inlay(&p.n, mid, g.face_normal(q).unit(), g.m[k]) {
                g.m[k] = trim::mat(name)?;
            }
        }
    }
    Ok(Skin { g, whole: middle, used, only: one_side(p)? })
}

/// A guide with room for the rows between it and another line of its panel:
/// it stands `room` away from it, or as far as it was drawn if that is less.
/// Its ends stay, for they lie on the panel's sides.
fn kept_away(on: &master::Master, l: &Line, drawn: &Line, from: &Line, room: f64) -> Line {
    let long = l.length();
    let n = ((long / 0.02).round() as usize).clamp(6, 200);
    let (mut out, mut moved) = (Vec::with_capacity(n + 1), false);
    for i in 0..=n {
        let p = l.get(i as f64 / n as f64);
        let plan = drawn.along(drawn.nearest(p).0);
        let near = |q: V| from.along(from.nearest(q).0);
        let (a, b) = (near(p), near(plan));
        let (d, way) = ((p - a).len(), plan - b);
        // Beyond the line it is as good as on it.
        let same = (p - a).dot(way) > 0.0;
        let want = room.min(way.len().max(room * 0.45));
        if i == 0 || i == n || way.len() < 1e-6 || (same && d >= want) {
            out.push(p);
            continue;
        }
        // Less and less towards the ends.
        let t = i as f64 / n as f64;
        let much = smooth(0.0, 0.12, t.min(1.0 - t));
        out.push(on.snap(p.lerp(a + way.unit() * want, much)).0);
        moved = true;
    }
    if !moved {
        return l.clone();
    }
    let mut l = Line::new(out).faired(0.006, 0.3, [false; 2]);
    let last = l.p.len() - 1;
    for p in &mut l.p[1..last] {
        *p = on.snap(*p).0;
    }
    Line::new(l.p)
}

/// Whether an opening is in a panel that one can look behind.
fn seen_behind(spec: &Spec, c: &str) -> bool {
    spec.panels.iter().any(|p| p.back.is_some() && p.holes.iter().any(|h| h.c == c))
}

fn pair(g: Geo, both: bool) -> Geo {
    if both { g.both() } else { g }
}

/// Parts on which something soft is laid, in one.
fn pile(shop: &Shop, spec: &Spec, parts: &[Part]) -> Result<Option<Geo>, String> {
    let mut all = Geo::default();
    for p in parts {
        all.add(part(shop, spec, p)?);
    }
    Ok((!parts.is_empty()).then_some(all))
}

fn part(shop: &Shop, spec: &Spec, p: &Part) -> Result<Geo, String> {
    let mut g = shape_of(shop, spec, p)?;
    named(p, &mut g);
    Ok(g)
}

fn shape_of(shop: &Shop, spec: &Spec, p: &Part) -> Result<Geo, String> {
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
        Part::Bar { p, w, h, r, up, m: k, lin, both, cap, taper, even, off, short } => {
            if p.len() < 2 {
                return Err("a bar needs two points or more".into());
            }
            let mut path = trim::path(p, *lin);
            if *even > 0.0 {
                let l = Line::new(path).faired(*even, 0.5, [false; 2]);
                let long = l.length();
                path = l.stops(0.00025, 0.05, 0.004).iter().map(|t| l.along(t * long)).collect();
            }
            if *off != 0.0 || *short > 0.0 {
                let l = Line::new(path);
                let long = l.length();
                let up = V::of(*up);
                path = (l.part(*short, long - *short).p.iter())
                    .map(|p| *p + l.tangent(l.nearest(*p).0).cross(up).unit() * *off)
                    .collect();
            }
            let ups = vec![V::of(*up); path.len()];
            let section = mesh::bar_section(*w, *h, *r);
            let g = if *cap > 0.0 || *taper > 0.0 {
                onto::capped(&path, &ups, &section, cap.max(*taper), *taper > 0.0, m(k)?)
            } else {
                mesh::sweep(&path, Some(&ups), &section, m(k)?)
            };
            pair(g.shaded(48.0), *both)
        }
        Part::Surround(s) => onto::surround(shop, s)?,
        Part::Slats(s) => onto::slats(shop, s)?,
        Part::Net(s) => onto::net(shop, s)?,
        Part::Fin(s) => onto::fin(shop, s)?,
        Part::Lip(s) => onto::lip(shop, s)?,
        Part::Hump(s) => onto::hump(shop, s)?,
        Part::Box { at, size, r, rot, m: k, top, both } => {
            pair(trim::boxed(V::of(*at), *size, *r, *rot, *top, m(k)?), *both)
        }
        Part::Screen { at, size, rot, show, edge, both } => {
            pair(trim::monitor(V::of(*at), *size, *rot, readout::page(show)?, *edge), *both)
        }
        Part::Blob { at, size, pow, rot, m: k, n, both } => {
            let g = mesh::blob(*size, *pow, *n, m(k)?).shaded(60.0).turned(*rot).at(V::of(*at));
            pair(g, *both)
        }
        Part::Lathe { at, p, rot, m: k, n, arc, both } => {
            let l: Vec<(f64, f64)> = p.iter().map(|a| (a[0], a[1].max(0.0004))).collect();
            if l.len() < 2 {
                return Err("a lathe needs two points or more".into());
            }
            let g = match arc {
                Some(a) => mesh::rounded(mesh::lathe_arc(&l, *n, *a, m(k)?).shaded(38.0)),
                None => mesh::lathe(&l, *n, m(k)?).shaded(38.0),
            };
            pair(g.turned(*rot).at(V::of(*at)), *both)
        }
        Part::Loft { s, along, m: k, smooth, n, both } => {
            pair(trim::sections(s, along, *smooth, *n, m(k)?)?, *both)
        }
        Part::Sheet { p, row, thick, m: k, both, .. } if *row > 0 => {
            pair(trim::net(p, *row, *thick, m(k)?)?, *both)
        }
        Part::Sheet { p, thick, bulge, round, m: k, both, .. } if *round > 0.0 => {
            pair(trim::card(p, *thick, *bulge, *round, m(k)?)?, *both)
        }
        Part::Sheet { p, thick, bulge, m: k, both, .. } => {
            pair(trim::sheet(p, *thick, *bulge, m(k)?)?, *both)
        }
        Part::Slab { p, v, at, thick, r, q, c, holes, m: k, both } => {
            let shape = slab::SlabShape {
                p,
                v: *v,
                at: *at,
                thick: *thick,
                r: *r,
                quad: *q,
                corners: c,
                holes,
            };
            pair(slab::slab(&shape, m(k)?)?, *both)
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
                    shell: *shell || seen_behind(spec, c),
                },
            )?;
            // One that runs across the middle has both its halves.
            pair(g, *both && shop.line(c)?.closed)
        }
        Part::Grille {
            c,
            dir,
            style,
            size,
            w,
            d,
            back,
            room,
            turn,
            m: k,
            frame,
            frame_m,
            on,
            both,
        } => {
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
                    open: seen_behind(spec, c),
                },
            )?;
            pair(g, *both)
        }
        Part::Mirror { at, size, foot, m: k, slim } => {
            let g = trim::mirror(V::of(*at), V::of(*size), V::of(*foot), *slim, m(k)?);
            shop.lights.borrow_mut().extend(lamp::repeater(&g));
            g.both()
        }
        Part::Handle { at, style, m: k, l, on } => {
            trim::handle(shop, *at, style, *l, m(k)?, on.as_deref())?.both()
        }
        Part::Wheel { at, r, w, rim, rot, wheel: name, disc, both } => {
            let shape = match spec.wheels.get(name) {
                Some(w) => w.clone(),
                None if name.is_empty() => spec.wheels.values().next().cloned().unwrap_or_default(),
                None => return Err(format!("there is no wheel {name}")),
            };
            let a = spec::Axle { r: *r, w: *w, rim: *rim, disc: *disc, ..spec::Axle::default() };
            pair(wheel::wheel(&a, &shape, 1.0).turned(*rot).at(V::of(*at)), *both)
        }
        Part::Rail { p, h, r, step, rails, lin, up, m: k, both } => {
            pair(deck::rail(p, *lin, [*h, *r, *step], *rails, V::of(*up).unit(), m(k)?)?, *both)
        }
        Part::Ladder { from, to, w, r, step, out, cage, m: k, both } => pair(
            deck::ladder(V::of(*from), V::of(*to), [*w, *r, *step], V::of(*out), *cage, m(k)?)?,
            *both,
        ),
        Part::Hull { on, m: k, under, boot, deck, wall, cap, decks, rails, rail_h, rail_m } => {
            let Some(spec::MasterSpec::Ship(s)) = spec.masters.get(on) else {
                return Err(format!("{on} is no master of kind ship"));
            };
            let look = sea::Look {
                m: m(k)?,
                under: m(under)?,
                boot: m(boot)?,
                deck: m(deck)?,
                wall: m(if wall.is_empty() { k } else { wall })?,
                cap: m(if cap.is_empty() { k } else { cap })?,
                decks,
                rails,
                rail_h: *rail_h,
                rail_m: m(rail_m)?,
            };
            sea::hull(s, &look)?
        }
        Part::Pillow(w) => {
            let under = pile(shop, spec, &w.upon)?;
            pair(parts::cloth::pillow(w, under.as_ref(), &m)?, w.both)
        }
        Part::Drape(w) => {
            let under = pile(shop, spec, &w.upon)?;
            pair(parts::cloth::drape(w, under.as_ref(), &m)?, w.both)
        }
        Part::Wall(w) => pair(parts::wall::wall(w, &m)?, w.both),
        Part::Mold(w) => pair(parts::wall::mold(w, &m)?, w.both),
        Part::Rim(w) => pair(parts::wall::rim(w, &m)?, w.both),
        Part::Rock(w) => pair(parts::rock::rock(w, &m)?, w.both),
        Part::Many { parts, at, scale } => {
            let ways = |a: &[f64; 4]| [X, Y, Z].map(|w| turn(w, Y, a[3].to_radians()));
            let places: Vec<Stand> = at.iter().map(|a| (v(a[0], a[1], a[2]), ways(a))).collect();
            copies(shop, spec, parts, &places, *scale, false, false)?
        }
        Part::House(h) => {
            let (mut g, rooms) = house::house(h, &m)?;
            g.add(rooms);
            pair(g, h.both)
        }
        Part::Along { parts, p, v: side, on, n, step, lin, up, both } => {
            let places =
                trim::stands(shop, p, *side, on.as_deref(), [*n as f64, *step], *lin, *up)?;
            pair(copies(shop, spec, parts, &places, 1.0, *both, false)?, *both)
        }
        Part::Spot(l) => spot::spot(shop, l)?,
        Part::Cycle(c) => cycle::cycle(c)?,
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
        Part::Wing {
            at,
            span,
            chord,
            angle,
            thick,
            sweep,
            plate,
            feet,
            flap,
            tip,
            m: k,
            plate_m,
        } => {
            let at = V::of(*at);
            let shape = trim::WingShape {
                at,
                span: *span,
                chord: *chord,
                angle: *angle,
                thick: *thick,
                sweep: *sweep,
                flap: *flap,
                // Against a plate it ends flat.
                tip: tip.unwrap_or(if plate[0] > 0.0 { 0.0 } else { 0.003 }),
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
        Part::Plate { at, rot, text, size, both, plinth, seat } => {
            let (mut at, mut plinth) = (*at, *plinth);
            if *seat {
                (at, plinth) = trim::on_the_body(shop.master(None)?, at, *rot, *size);
            }
            let (at, plinth) = (&at, &plinth);
            let mut g = trim::plate(V::of(*at), *rot, text, *size);
            if *plinth > 0.0 {
                let block = [size[0] * 0.94, size[1] * 0.84, plinth + 0.003];
                let back = turned(v(0.0, 0.0, -0.002 - plinth / 2.0), *rot);
                g.add(trim::boxed(
                    V::of(*at) + back,
                    block,
                    0.004,
                    *rot,
                    [1.0, 1.0],
                    mats::Mat::Plastic,
                ));
            }
            pair(g, *both)
        }
        Part::Text { text, v: side, at, at3, rot, h, w, wide, d, flat, m: k, on, both } => {
            // Letters of metal have a body to them; printed ones do not.
            let solid = matches!(m(k)?, Mat::Chrome | Mat::Satin | Mat::Gloss | Mat::Steel);
            let d = &if solid && !flat { d.max(h * 0.085) } else { *d };
            // Raised ones stand a little in the ground: nobody sees under
            // them where it is round.
            let rise = |up: f64| if up <= 0.0 { -0.0009 } else { up * d };
            let letters = |put: &dyn Fn([f64; 2], f64) -> V, face: V| -> Result<Geo, String> {
                Ok(if *flat {
                    trim::printed(text, *w, *wide, m(k)?, &|q| put(q, 1.0), face)
                } else {
                    trim::letters(text, *w, *wide, m(k)?, put, face)
                })
            };
            if let Some(o) = at3 {
                let o = V::of(*o);
                let one = |s: f64| -> Result<Geo, String> {
                    let put = |q: [f64; 2], up: f64| v(s * q[0] * h, q[1] * h, rise(up));
                    Ok(letters(&put, Z)?.turned(*rot).at(o))
                };
                let mut g = one(1.0)?;
                if *both {
                    // The other side's are read from outside as well.
                    g.add(one(-1.0)?.mirrored());
                }
                g
            } else {
                let master = shop.master(on.as_deref())?;
                let (mirror, face) = match side {
                    spec::Side::S => (-1.0, X),
                    spec::Side::T => (1.0, Y),
                    spec::Side::F => (1.0, Z),
                    spec::Side::R => (-1.0, -Z),
                };
                // On top they are read from the front of the vehicle.
                let high = if *side == spec::Side::T { -h } else { *h };
                let put = |q: [f64; 2], up: f64| {
                    let (p, n) = master.seen(*side, at[0] + mirror * q[0] * h, at[1] + q[1] * high);
                    p + n * rise(up)
                };
                let g = letters(&put, face)?;
                if *both && *side == spec::Side::S {
                    // Letters must not be mirrored: the right side has its own.
                    let put = |q: [f64; 2], up: f64| {
                        let (p, n) = master.seen(*side, at[0] + q[0] * h, at[1] + q[1] * h);
                        (p + n * rise(up)).mirrored()
                    };
                    let mut g = g;
                    g.add(letters(&put, -X)?);
                    return Ok(g);
                }
                g
            }
        }
        Part::Decal { v: side, at, r, d, m: k, on, both } => {
            let master = shop.master(on.as_deref())?;
            let put = |q: [f64; 2]| {
                let (p, n) = master.seen(*side, at[0] + q[0], at[1] + q[1]);
                p + n * *d
            };
            let face = match side {
                spec::Side::S => X,
                spec::Side::T => Y,
                spec::Side::F => Z,
                spec::Side::R => -Z,
            };
            pair(trim::decal(*r, m(k)?, &put).facing(face).shaded(40.0), *both)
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
        Part::Group { parts, at, rot, scale, n, step, round, axis, both, flip } => {
            let axis = V::of(*axis).unit();
            let times = n.map(|n| n.max(1));
            let spin = (*round).max(1);
            if times.iter().product::<usize>() * spin > 20_000 {
                return Err("a group of more than 20,000".into());
            }
            let mut places = Vec::new();
            for i in 0..times.iter().product::<usize>() * spin {
                let (k, s) = (i / spin, i % spin);
                let (a, b, c) = (k % times[0], k / times[0] % times[1], k / times[0] / times[1]);
                let o = V::of(*at) + v(step[0] * a as f64, step[1] * b as f64, step[2] * c as f64);
                let angle = s as f64 / spin as f64 * std::f64::consts::TAU;
                places.push((o, [X, Y, Z].map(|w| math::turn(turned(w, *rot), axis, angle))));
            }
            let g = copies(shop, spec, parts, &places, *scale, *both, *flip)?;
            if *flip { g.mirrored() } else { pair(g, *both) }
        }
        Part::Seat { at, style, m: k, m2, both } => {
            let old = style.strip_suffix(" low");
            let g = cabin::seat(V::of(*at), old.unwrap_or(style), old.is_some(), m(k)?, m(m2)?);
            pair(g, *both)
        }
        Part::Air(a) => parts::air::air(shop, a)?,
        Part::Steering { at, tilt, r, race } => {
            let first: String = spec.name.chars().take(1).collect();
            cabin::steering(V::of(*at), *tilt, *r, *race, &first)
        }
    })
}

/// Where one of many stands, and where its x, y and z go.
type Stand = (V, [V; 3]);

/// Parts drawn once and put up at many places.
fn copies(
    shop: &Shop,
    spec: &Spec,
    parts: &[Part],
    places: &[Stand],
    scale: f64,
    both: bool,
    flip: bool,
) -> Result<Geo, String> {
    let before = shop.lights.borrow().len();
    let mut one = Geo::default();
    for (i, p) in parts.iter().enumerate() {
        one.add(part(shop, spec, p).map_err(|e| format!("in the group, {i}: {e}"))?);
    }
    let own: Vec<Light> = shop.lights.borrow_mut().split_off(before);
    let one = one.moved(|p| p * scale);
    let mut g = Geo::default();
    for (o, ways) in places {
        let copy = one.clone().framed(*o, *ways);
        // Many alike share their places in the unwrap.
        if places.len() > 8 {
            g.add_alike(copy, 0)
        } else {
            g.add(copy)
        }
        let way = |p: V| ways[0] * p.x + ways[1] * p.y + ways[2] * p.z;
        let mut lights = shop.lights.borrow_mut();
        for l in &own {
            let l = Light {
                p: l.p.iter().map(|p| (way(V::of32(*p) * scale) + *o).f32()).collect(),
                dir: way(V::of32(l.dir)).f32(),
                r: l.r * scale as f32,
                ..l.clone()
            };
            if both || flip {
                lights.push(l.mirrored());
            }
            if !flip {
                lights.push(l);
            }
        }
    }
    Ok(g)
}

/// One node of the file.
struct Piece {
    name: String,
    /// What it is fixed to, by name; none: it stands by itself.
    of: Option<String>,
    motion: Option<SceneMotion>,
    /// What it points at, and where on the vehicle that is.
    aim: Option<(String, V)>,
    /// What its motion goes by.
    follow: Option<(String, Vec<[f32; 2]>)>,
    /// It goes far from where it is drawn.
    free: bool,
    /// Where its node stands; its points are relative to it.
    at: V,
    geo: Geo,
    /// All of it is inside: no wear, no place in the one unwrap.
    inside: bool,
    /// Uses the unwrap of an earlier piece (the wheel on the other side).
    as_piece: Option<usize>,
    /// Islands from this one on take no light from others.
    solid: u32,
    /// How far it turns until it is shut (radians): where its livery is
    /// painted.
    shut: f64,
    /// Where its own x, y and z go.
    ways: [V; 3],
    /// Which of the shop's lights are on it, or on what is fixed to it.
    lit: [usize; 2],
    /// Its parts are links that run.
    belt: Option<belt::Belt>,
    /// Of a wheel inside a belt: the belt's name, and how far that goes while
    /// the wheel turns once.
    on_belt: Option<(String, f64)>,
}

/// What each piece goes far with, if it does: a turret itself, and the gun and
/// the hatches that stand on it. Those shade each other, and nothing else does.
fn homes(pieces: &[Piece]) -> Vec<Option<usize>> {
    let home = |k: usize| {
        let mut p = &pieces[k];
        loop {
            if p.free {
                return pieces.iter().position(|q| q.name == p.name);
            }
            p = pieces.iter().find(|q| Some(&q.name) == p.of.as_ref())?;
        }
    };
    (0..pieces.len()).map(home).collect()
}

impl Default for Piece {
    fn default() -> Self {
        Self {
            name: String::new(),
            of: None,
            motion: None,
            aim: None,
            follow: None,
            free: false,
            at: V::default(),
            geo: Geo::default(),
            inside: false,
            as_piece: None,
            solid: u32::MAX,
            shut: 0.0,
            ways: [X, Y, Z],
            lit: [0; 2],
            belt: None,
            on_belt: None,
        }
    }
}

impl Piece {
    /// It turns by itself or slides out of the other half of a cylinder: only
    /// its own shape shades it, and it shades nothing.
    fn spins(&self) -> bool {
        self.aim.is_some() || self.motion.as_ref().is_some_and(|m| m.kind == "spin")
    }
    /// Other names for the parts it points at or goes by.
    fn goes_by(&mut self, name: impl Fn(&str) -> String) {
        let parts = self.aim.iter_mut().map(|a| &mut a.0);
        for to in parts.chain(self.follow.iter_mut().map(|f| &mut f.0)) {
            *to = name(to);
        }
    }
    /// What blinks is there once for each side: 1 left, 2 right; the rest 0.
    fn half(&self, q: &[u32; 4], m: Mat) -> u8 {
        if !m.blinks() {
            return 0;
        }
        let x: f64 = q.iter().map(|i| self.geo.p[*i as usize].x + self.at.x).sum();
        if x >= 0.0 { 1 } else { 2 }
    }

    /// A direction on it as it lies when it is shut.
    fn shut(&self, p: V) -> V {
        match &self.motion {
            Some(m) if self.shut != 0.0 => turn(p, V::of32(m.axis), self.shut),
            _ => p,
        }
    }
}

impl Piece {
    /// Lays the tiles of what is `wanted` and looks up by one measure: x to
    /// the right, z towards us.
    fn lie(&mut self, wanted: impl Fn(Mat) -> bool) {
        let g = &mut self.geo;
        let mut flat = vec![true; g.islands() as usize];
        for (q, m) in g.q.iter().zip(&g.m) {
            if !wanted(*m) || g.face_normal(*q).unit().y < 0.7 {
                flat[g.isl[q[0] as usize] as usize] = false;
            }
        }
        for i in 0..g.p.len() {
            if flat[g.isl[i] as usize] {
                let p = g.p[i] + self.at;
                g.uv[i] = [p.x, -p.z];
            }
        }
    }
}

/// Where something stands, and where its own x, y and z go.
#[derive(Clone, Copy)]
struct Footing {
    at: V,
    ways: [V; 3],
}

impl Footing {
    fn of(n: &spec::Node) -> Footing {
        let at = V::of(n.at);
        if !n.local {
            return Footing { at, ways: [X, Y, Z] };
        }
        let ways = [X, Y, Z].map(|w| turned(turned(w, n.rot), [0.0, n.yaw, 0.0]));
        Footing { at, ways }
    }
    fn way(&self, d: V) -> V {
        self.ways[0] * d.x + self.ways[1] * d.y + self.ways[2] * d.z
    }
    fn put(&self, p: V) -> V {
        self.at + self.way(p)
    }
    /// The same, counted from something that stands there.
    fn on(self, there: &Footing) -> Footing {
        Footing { at: there.put(self.at), ways: self.ways.map(|w| there.way(w)) }
    }
    /// What brings a thing from here to there.
    fn to(&self, there: &Footing) -> Footing {
        let [x, y, z] = self.ways;
        let ways = [X, Y, Z].map(|w| there.way(v(w.dot(x), w.dot(y), w.dot(z))));
        let turn = Footing { at: V::default(), ways };
        Footing { at: there.at - turn.way(self.at), ways }
    }
    fn turn(&self, g: &mut Geo) {
        g.p.iter_mut().chain(&mut g.n).for_each(|p| *p = self.way(*p));
    }
    fn light(&self, l: &Light) -> Light {
        let round = |p: V| p.f32().map(|c| (c * 1e4).round() / 1e4 + 0.0);
        let p = l.p.iter().map(|p| round(self.put(V::of32(*p)))).collect();
        Light { p, dir: round(self.way(V::of32(l.dir))), ..l.clone() }
    }
    fn axis(&self, m: &mut SceneMotion) {
        let axis = self.way(V::of32(m.axis)).unit().f32();
        m.axis = axis.map(|c| if c.abs() < 1e-6 { 0.0 } else { c });
    }
    /// Another piece that was drawn from here.
    fn piece(&self, p: &mut Piece) {
        self.turn(&mut p.geo);
        p.at = self.put(p.at);
        p.ways = p.ways.map(|w| self.way(w));
        if let Some(m) = &mut p.motion {
            self.axis(m);
        }
        if let Some((_, to)) = &mut p.aim {
            *to = self.put(*to);
        }
    }
}

/// A node as a vehicle of its own.
fn alone(spec: &Spec, n: &spec::Node) -> Spec {
    Spec {
        masters: n.masters.clone(),
        press: n.press.clone(),
        curves: n.curves.clone(),
        panels: n.panels.clone(),
        join: n.join.clone(),
        parts: n.parts.clone(),
        air: n.air.clone(),
        nodes: n.nodes.clone(),
        inside: n.room.clone(),
        wheels: spec.wheels.clone(),
        quad: spec.quad,
        gap: spec.gap,
        ..Spec::default()
    }
}

/// What moves on a mirror image: what slides goes the other way across, what
/// turns turns the other way round.
fn other_side(m: &SceneMotion) -> SceneMotion {
    let axis = V::of32(m.axis);
    let axis = if m.kind == "slide" { axis.mirrored() } else { -axis.mirrored() };
    let axis = axis.f32().map(|c| if c.abs() < 1e-6 { 0.0 } else { c });
    SceneMotion { axis, ..m.clone() }
}

/// Names that programs know: landing gear, wheels, propellers, rotors.
fn known(name: &str) -> bool {
    ["gear", "wheel_", "prop", "rotor"].iter().any(|k| name.starts_with(k))
}

/// An earlier piece once more, with everything that is fixed to it.
fn again(
    shop: &Shop,
    n: &spec::Node,
    mut there: Footing,
    pieces: &mut Vec<Piece>,
) -> Result<(), String> {
    if n.both {
        return Err("`like` is there once: name the other side's as well".into());
    }
    let first = (pieces.iter().position(|p| p.name == n.like))
        .ok_or_else(|| format!("{} does not come before it", n.like))?;
    let of = if n.of.is_empty() { "body" } else { &n.of };
    if of != "body" && !pieces.iter().any(|p| p.name == of) {
        return Err(format!("it is fixed to {of}, which does not come before it"));
    }
    let from = &pieces[first];
    // The right one of two is a mirror image, and so is the one made like it.
    if from.ways[0].cross(from.ways[1]).dot(from.ways[2]) < 0.0 {
        there.ways[0] = -there.ways[0];
    }
    let go = Footing { at: from.at, ways: from.ways }.to(&there);
    let mut names = BTreeMap::from([(n.like.clone(), n.n.clone())]);
    // Like "pod_l", its "pod_arm_l" is called "third_arm".
    let side = ["_l", "_r"].into_iter().find(|s| n.like.ends_with(s)).unwrap_or("");
    let stem = n.like.strip_suffix(side).unwrap_or(&n.like);
    let mut more: Vec<Piece> = Vec::new();
    for (k, p) in pieces.iter().enumerate().skip(first) {
        let on = if k == first {
            of.to_string()
        } else {
            let Some(on) = p.of.as_ref().and_then(|of| names.get(of)) else { continue };
            let short = p.name.strip_suffix(side).unwrap_or(&p.name);
            let name = match short.strip_prefix(stem) {
                None if known(short) => format!("{short}_{}", n.n),
                own => format!("{}_{}", n.n, own.unwrap_or(short).trim_start_matches('_')),
            };
            let on = on.clone();
            names.insert(p.name.clone(), name);
            on
        };
        let before = shop.lights.borrow().len();
        let lights: Vec<Light> =
            shop.lights.borrow()[p.lit[0]..p.lit[1]].iter().map(|l| go.light(l)).collect();
        shop.lights.borrow_mut().extend(lights);
        let mut copy = Piece {
            name: names[&p.name].clone(),
            of: Some(on),
            motion: p.motion.clone(),
            aim: p.aim.clone(),
            follow: p.follow.clone(),
            free: p.free,
            at: p.at,
            geo: p.geo.clone(),
            inside: p.inside,
            as_piece: (!p.inside).then(|| p.as_piece.unwrap_or(k)),
            solid: p.solid,
            shut: p.shut,
            ways: p.ways,
            lit: [before, shop.lights.borrow().len()],
            belt: p.belt.clone(),
            on_belt: None,
        };
        if copy.belt.is_some() && (go.ways[0] - X).len() + (go.ways[1] - Y).len() > 1e-6 {
            return Err(format!("the belt {} would stand turned", p.name));
        }
        go.piece(&mut copy);
        more.push(copy);
    }
    for p in &mut more {
        p.goes_by(|to| names.get(to).cloned().unwrap_or_else(|| to.to_string()));
    }
    pieces.extend(more);
    Ok(())
}

/// A part that moves by itself, or two of them.
fn moving(
    shop: &Shop,
    spec: &Spec,
    n: &spec::Node,
    sides: &[Sides],
    taken: &mut BTreeMap<String, Skin>,
    backs: &mut BTreeMap<String, Geo>,
    pieces: &mut Vec<Piece>,
) -> Result<(), String> {
    if n.n.is_empty() || pieces.iter().any(|p| p.name == n.n) {
        return Err("a node needs a name of its own".into());
    }
    let of = if n.of.is_empty() { "body" } else { &n.of };
    // Where it stands: a local one counts from what it is fixed to, and
    // turns with it.
    let mut stand = Footing::of(n);
    if n.local && of != "body" {
        stand = stand.on(&spot(spec, of)?);
    }
    if !n.like.is_empty() {
        return again(shop, n, stand, pieces);
    }
    let at = stand.at;
    let before = shop.lights.borrow().len();
    // What is fixed to a thing of its own; its numbers count from itself, 0.
    let mut own_pieces: Vec<Piece> = Vec::new();
    let mut belt = None;
    let runs = n.motion.as_ref().is_some_and(|m| m.kind == "run");
    let whole = !(n.air.is_empty() && n.nodes.is_empty() && n.room.is_empty());
    if runs && (whole || !n.local || n.aim.is_some() || n.follow.is_some()) {
        return Err("a belt is `local` and has links, and nothing besides".into());
    }
    if whole && !n.local {
        return Err("only a `local` node has pieces, nodes and a room of its own".into());
    }
    let mut work = if n.local {
        let own = alone(spec, n);
        let asked = shop.counts.borrow().is_some();
        let (place, mut w) = if whole {
            let own = air::expanded(&own)?;
            let (place, mut all) = self::pieces(&own, asked)?;
            let first = all.remove(0);
            own_pieces = all;
            place.views.borrow_mut().extend(own.views);
            let (geo, solid) = (first.geo, first.solid);
            let none = (BTreeMap::new(), BTreeMap::new());
            (place, Work { geo, solid, taken: none.0, backs: none.1, rooms: Geo::default() })
        } else if runs {
            let mut place = Shop::new(&own)?;
            place.counts = std::cell::RefCell::new(asked.then(Vec::new));
            let (geo, made) = links(&place, &own, &stand)?;
            belt = Some(made);
            let none = (BTreeMap::new(), BTreeMap::new());
            let rooms = Geo::default();
            (place, Work { geo, solid: u32::MAX, taken: none.0, backs: none.1, rooms })
        } else {
            let mut place = Shop::new(&own)?;
            place.counts = std::cell::RefCell::new(asked.then(Vec::new));
            let sides = seams::fit(&mut place, &own)?;
            let w = assemble(&place, &own, &sides)?;
            (place, w)
        };
        if let Some(all) = shop.counts.borrow_mut().as_mut() {
            all.extend(place.counts.take().unwrap_or_default());
        }
        w.geo.add(std::mem::take(&mut w.rooms));
        stand.turn(&mut w.geo);
        shop.lights.borrow_mut().extend(place.lights.take().iter().map(|l| stand.light(l)));
        for mut look in place.views.take() {
            for p in [&mut look.at, &mut look.to] {
                let q = stand.put(V::of(*p));
                *p = [q.x, q.y, q.z];
            }
            shop.views.borrow_mut().push(look);
        }
        // Those stay as they are, where they are free.
        let free = |s: &str| !pieces.iter().any(|p| p.name == s || p.name == format!("{s}_l"));
        let named = |s: &str| {
            if known(s) && free(s) { s.to_string() } else { format!("{}_{s}", n.n) }
        };
        for p in &mut own_pieces {
            stand.piece(p);
            p.of = Some(match &p.of {
                Some(of) if of != "body" => named(of),
                _ => n.n.clone(),
            });
            p.name = named(&p.name);
            p.goes_by(|to| if to == "body" { n.n.clone() } else { named(to) });
            p.inside |= n.inside;
        }
        w
    } else {
        let own = Spec { parts: n.parts.clone(), ..spec.clone() };
        let own = Spec { panels: Vec::new(), join: Vec::new(), nodes: Vec::new(), ..own };
        let mut w = assemble(shop, &own, &[])?;
        w.geo.add(std::mem::take(&mut w.rooms));
        w.geo = w.geo.at(-at);
        w
    };
    let bare = work.geo.islands();
    for name in &n.take {
        let skin = taken.remove(name).ok_or_else(|| format!("there is no panel {name} to take"))?;
        let g = if n.both { skin.g } else { skin.both() };
        work.geo.add(g.at(-at));
    }
    if let Some(g) = backs.remove(&n.n) {
        work.geo.add(g.at(-at));
    }
    // What lines the panels it takes along goes with them.
    for l in &spec.lined {
        work.geo.add(room(shop, spec, sides, l, |p| n.take.contains(p), n.both)?.at(-at));
    }
    if work.solid < bare {
        // Its own letters came first; everything may shade it then.
        work.solid = u32::MAX;
    }
    let motion = |side: f64| -> Result<Option<SceneMotion>, String> {
        let Some(m) = &n.motion else { return Ok(None) };
        let kind = ["turn", "slide", "spin", "run"].into_iter().find(|k| *k == m.kind);
        let kind =
            kind.ok_or_else(|| format!("it cannot {}; it can turn, slide, spin or run", m.kind))?;
        let mut axis = stand.way(V::of(m.axis));
        if side < 0.0 {
            // Mirrored: what slides goes the other way across, what turns
            // turns the other way round.
            axis = if kind == "slide" { axis.mirrored() } else { -axis.mirrored() };
        }
        let name = match (n.both, side < 0.0) {
            (false, _) => m.name.clone(),
            (true, false) => format!("{} left", m.name),
            (true, true) => format!("{} right", m.name),
        };
        let axis = axis.unit().f32().map(|c| if c.abs() < 1e-6 { 0.0 } else { c });
        Ok(Some(SceneMotion { kind, axis, range: m.range.map(|r| r as f32), name }))
    };
    let first = pieces.len();
    let on = |suffix: &str| {
        // What stands on one of two stands on its own side's.
        let twin = format!("{of}{suffix}");
        if pieces.iter().any(|p| p.name == twin) { twin } else { of.to_string() }
    };
    let (left, right) = (on("_l"), on("_r"));
    if of != "body" && !pieces.iter().any(|p| p.name == left) {
        return Err(format!("it is fixed to {of}, which does not come before it"));
    }
    // Another node by its name, or the one of two on this one's side.
    let other = |name: &str, side: f64| {
        let twin = |n: &spec::Node| n.n == name && n.both;
        let end = if side < 0.0 { "_r" } else { "_l" };
        let two = spec.nodes.iter().any(twin) && !name.ends_with(end);
        if two { format!("{name}{end}") } else { name.to_string() }
    };
    let aim = |side: f64| -> Result<Option<(String, V)>, String> {
        let Some(a) = &n.aim else { return Ok(None) };
        let mut to = V::of(a.at);
        if n.local && a.node != "body" {
            to = spot(spec, &a.node)?.put(to);
        }
        Ok(Some((other(&a.node, side), if side < 0.0 { to.mirrored() } else { to })))
    };
    let follow = |side: f64| {
        let table = |f: &spec::Follow| f.table.iter().map(|p| p.map(|v| v as f32)).collect();
        n.follow.as_ref().map(|f| (other(&f.node, side), table(f)))
    };
    let mirror = n.both.then(|| work.geo.mirrored());
    // With letters on it the other one needs a picture of its own, or they
    // would be mirrored there.
    let words = |g: &Geo, at: V| n.both && lettered(spec, g, at);
    let lettered = words(&work.geo, at);
    let middle = shop.lights.borrow().len();
    if n.both {
        // The lamps on it are there on the other side as well.
        let mut lights = shop.lights.borrow_mut();
        let other: Vec<Light> = lights[before..].iter().map(Light::mirrored).collect();
        lights.extend(other);
    }
    pieces.push(Piece {
        name: if n.both { format!("{}_l", n.n) } else { n.n.clone() },
        of: Some(left),
        motion: motion(1.0)?,
        aim: aim(1.0)?,
        follow: follow(1.0),
        free: n.free,
        at,
        geo: work.geo,
        inside: n.inside,
        solid: work.solid,
        shut: n.motion.as_ref().map_or(0.0, |m| m.shut.to_radians()),
        ways: stand.ways,
        lit: [before, middle],
        belt: belt.clone(),
        ..Piece::default()
    });
    if let Some(geo) = mirror {
        pieces.push(Piece {
            name: format!("{}_r", n.n),
            of: Some(right),
            motion: motion(-1.0)?,
            aim: aim(-1.0)?,
            follow: follow(-1.0),
            free: n.free,
            at: at.mirrored(),
            geo,
            inside: n.inside,
            as_piece: (!lettered).then_some(first),
            solid: work.solid,
            shut: n.motion.as_ref().map_or(0.0, |m| m.shut.to_radians()),
            ways: stand.ways.map(V::mirrored),
            lit: [middle, middle * 2 - before],
            belt,
            on_belt: None,
        });
    }
    if own_pieces.is_empty() {
        return Ok(());
    }
    // What is fixed to it follows, first the left ones, then the right.
    let base = pieces.len() - 1;
    let mut right: Vec<Piece> = Vec::new();
    for (k, p) in own_pieces.iter_mut().enumerate() {
        p.as_piece = p.as_piece.map(|i| if i == 0 { first } else { base + i });
        p.lit = [0; 2];
        if !n.both {
            continue;
        }
        let side = |s: &str, name: &str| format!("{name}_{s}");
        let of = p.of.clone().unwrap_or_default();
        let named = |s: &str, m: SceneMotion| {
            // The landing gear goes in and out as one, whatever holds it.
            let name = match m.name.as_str() {
                "" => String::new(),
                n if n.starts_with("Landing gear doors") => "Landing gear doors".into(),
                n if n.starts_with("Landing gear") => "Landing gear".into(),
                n => format!("{n} {s}"),
            };
            SceneMotion { name, ..m }
        };
        let mut other = Piece {
            name: side("r", &p.name),
            of: Some(side("r", &of)),
            motion: p.motion.as_ref().map(|m| named("right", other_side(m))),
            aim: p.aim.as_ref().map(|(to, at)| (to.clone(), at.mirrored())),
            follow: p.follow.clone(),
            free: p.free,
            at: p.at.mirrored(),
            geo: p.geo.mirrored(),
            inside: p.inside,
            as_piece: (!p.inside && !words(&p.geo, p.at))
                .then(|| p.as_piece.unwrap_or(base + 1 + k)),
            solid: p.solid,
            shut: p.shut,
            ways: p.ways.map(V::mirrored),
            lit: [0; 2],
            belt: p.belt.clone(),
            on_belt: None,
        };
        other.goes_by(|to| side("r", to));
        right.push(other);
        p.goes_by(|to| side("l", to));
        p.motion = p.motion.take().map(|m| named("left", m));
        p.of = Some(side("l", &of));
        p.name = side("l", &p.name);
    }
    pieces.append(&mut own_pieces);
    pieces.append(&mut right);
    Ok(())
}

/// The links of a belt, each drawn by itself, and the way they go.
fn links(shop: &Shop, own: &Spec, stand: &Footing) -> Result<(Geo, belt::Belt), String> {
    let (mut geo, mut lies, mut firsts) = (Geo::default(), Vec::new(), Vec::new());
    for (i, p) in own.parts.iter().enumerate() {
        let wrong = |what: &str| Err(format!("link {i}: {what}"));
        let Part::Group { at, rot, n: [1, 1, 1], round: 0 | 1, both: false, .. } = p else {
            return wrong("each link is one kit or group, on this side alone");
        };
        let [x, z] = [X, Z].map(|w| stand.way(turned(w, *rot)));
        if (x - X).len() > 1e-6 {
            return wrong("the links of a belt are turned about x alone");
        }
        let at = stand.way(V::of(*at));
        let g = part(shop, own, p).map_err(|e| format!("link {i}: {e}"))?;
        if g.p.is_empty() {
            return wrong("there is nothing in it");
        }
        shop.count(|| [format!("link {i}"), String::new()], &g);
        lies.push([at.y, at.z, (-z.y).atan2(z.z)]);
        firsts.push(geo.islands());
        geo.add(g);
    }
    Ok((geo, belt::Belt::new(&lies, firsts)?))
}

/// The wheels inside each belt turn with it: those that it bends round by its
/// links, the others on their rims.
fn wheels_in_belts(pieces: &mut [Piece]) {
    let most = |p: &Piece, f: fn(V) -> f64| p.geo.p.iter().fold(0.0, |w: f64, q| w.max(f(*q)));
    for k in 0..pieces.len() {
        let Some(belt) = &pieces[k].belt else { continue };
        let (name, at, of) = (pieces[k].name.clone(), pieces[k].at, &pieces[k].of);
        let wide = most(&pieces[k], |q| q.x.abs());
        let found: Vec<(usize, f64)> = (pieces.iter().enumerate())
            .filter(|(_, p)| p.motion.as_ref().is_some_and(|m| m.kind == "spin"))
            .filter(|(_, p)| p.of == *of && (p.at.x - at.x).abs() < wide)
            .map(|(i, p)| (i, p, [p.at.y - at.y, p.at.z - at.z]))
            .filter(|(.., axle)| belt.holds(*axle))
            .map(|(i, p, axle)| {
                let rim = || most(p, |q| q.y.hypot(q.z)) * std::f64::consts::TAU;
                (i, belt.around(axle).unwrap_or_else(rim))
            })
            .collect();
        for (i, around) in found {
            pieces[i].on_belt = Some((name.clone(), around));
        }
    }
}

/// Whether words of the livery lie on this piece or on its other one: seen
/// from the side, from above or from below.
fn lettered(spec: &Spec, g: &Geo, at: V) -> bool {
    let words = spec.livery.iter().filter(|l| !l.text.is_empty());
    words.into_iter().any(|l| {
        let half = l.h * 0.4 * l.text.chars().count() as f64;
        let (s, c) = l.turn.to_radians().sin_cos();
        let (s, c) = (s.abs(), c.abs());
        let (half, high) = (half * c + l.h * 0.5 * s, half * s + l.h * 0.5 * c);
        let side = !l.under && matches!(l.v, None | Some(spec::Side::S));
        let flat = l.under || l.v == Some(spec::Side::T);
        g.p.iter().zip(&g.n).any(|(p, n)| {
            let p = *p + at;
            if side {
                (p.z - l.at[0]).abs() < half && (p.y - l.at[1]).abs() < high
            } else {
                flat && if l.under { n.y < -0.35 } else { n.y > 0.35 }
                    && (p.x.abs() - l.at[0].abs()).abs() < half
                    && (p.z - l.at[1]).abs() < high
            }
        })
    })
}

/// Where a node stands on the vehicle, and how it is turned.
fn spot(spec: &Spec, name: &str) -> Result<Footing, String> {
    let n = (spec.nodes.iter().find(|n| n.n == name))
        .ok_or_else(|| format!("there is no node {name}"))?;
    let own = Footing::of(n);
    if !n.local || n.of.is_empty() || n.of == "body" {
        return Ok(own);
    }
    Ok(own.on(&spot(spec, &n.of)?))
}

/// How far under the skin the roof and the pillars are lined: deeper than
/// what lies behind the shut lines.
const LINED: f64 = 0.028;

/// The inner side of a panel, `deep` under its skin and sealed round its
/// doors and windows.
#[allow(clippy::too_many_arguments)]
fn lined(
    shop: &Shop,
    spec: &Spec,
    p: &Panel,
    sides: &Sides,
    deep: f64,
    q: f64,
    limits: &[(V, f64)],
    m: Mat,
    half: bool,
) -> Result<Geo, String> {
    // Doors and windows; not what is smaller than a hand.
    let wide = |h: &&spec::HoleSpec| shop.line(&h.c).is_ok_and(|l| l.line.length() > 0.9);
    let round = |h: &spec::HoleSpec| spec::HoleSpec {
        c: h.c.clone(),
        roll: [0.002, 0.003],
        ..spec::HoleSpec::default()
    };
    let copy = Panel {
        holes: p.holes.iter().filter(wide).map(round).collect(),
        e: "jjjj".into(),
        guides: Vec::new(),
        q: Some(q),
        rim: None,
        lift: -deep,
        back: None,
        gap: None,
        roll: None,
        ..p.clone()
    };
    let skin = panel(shop, spec, &copy, sides.clone(), &mut Vec::new())?;
    let skin = if half { skin.g } else { skin.both() };
    Ok(parts::doors::lining(skin, limits, deep - 0.001, m))
}

/// A room lined along the bodywork, behind the panels that are `asked` for;
/// `half`: on the left alone.
fn room(
    shop: &Shop,
    spec: &Spec,
    sides: &[Sides],
    l: &spec::Lined,
    asked: impl Fn(&String) -> bool,
    half: bool,
) -> Result<Geo, String> {
    let limits = [(Y, l.from), (-Z, -l.ends[0]), (Z, l.ends[1])];
    let (m, mut g) = (trim::mat(&l.m)?, Geo::default());
    for name in l.panels.iter().filter(|p| asked(p)) {
        let (p, s) = (spec.panels.iter().zip(sides))
            .find(|(p, _)| p.n == *name)
            .ok_or_else(|| format!("lined: there is no panel {name}"))?;
        g.add(
            lined(shop, spec, p, s, l.deep, l.q, &limits, m, half)
                .map_err(|e| format!("lined, panel {name}: {e}"))?,
        );
    }
    Ok(g)
}

/// How high the roof's lining is at x and z.
fn roof_over<'a>(shop: &'a Shop, c: &'a spec::Cabin) -> impl Fn(f64, f64) -> f64 + 'a {
    let skin = shop.master(c.on.as_deref()).ok();
    move |x, z| {
        let seen = skin.map(|s| s.seen(spec::Side::T, x, z).0);
        seen.filter(|p| {
            (p.x - x).abs() < 0.03 && (p.z - z).abs() < 0.03 && (p.y - c.roof).abs() < 0.22
        })
        .map_or(c.roof, |p| p.y - LINED)
    }
}

/// How far up the bodywork's side is closed at z, from the height `y`: to a
/// window's lower edge, to the edge of an open car. None where it is open
/// there already.
fn closed_to<'a>(
    shop: &'a Shop,
    spec: &'a Spec,
    sides: &'a [Sides],
    y: f64,
) -> impl Fn(f64) -> Option<f64> + 'a {
    // What each panel covers, seen from the side, and its openings.
    let flat = |l: &[V]| -> Vec<[f64; 2]> { l.iter().map(|p| [p.z, p.y]).collect() };
    let faces: Vec<Vec<Vec<[f64; 2]>>> = (spec.panels.iter().zip(sides))
        .filter(|(p, _)| p.m != "glass" && p.m != "privacy" && p.s.iter().all(|s| s != "@c"))
        .map(|(p, s)| {
            let mut round: Vec<V> = Vec::new();
            for l in &s.lines {
                let mut l = l.p.clone();
                let far = |q: &V| round.last().map_or(0.0, |e| (*q - *e).len());
                if far(&l[0]) > far(&l[l.len() - 1]) {
                    l.reverse();
                }
                round.extend(l);
            }
            let holes = p.holes.iter().filter_map(|h| shop.line(&h.c).ok());
            std::iter::once(flat(&round)).chain(holes.map(|d| flat(&d.line.p))).collect()
        })
        .collect();
    // An odd number of its outlines passed on the way out: it covers it.
    let covered = move |z: f64, y: f64| {
        faces.iter().any(|f| {
            let passed = |l: &Vec<[f64; 2]>| {
                let ends = l.iter().zip(l.iter().cycle().skip(1));
                ends.filter(|(a, b)| (a[1] > y) != (b[1] > y))
                    .filter(|(a, b)| z < mix(a[0], b[0], (y - a[1]) / (b[1] - a[1])))
                    .count()
            };
            f.iter().map(passed).sum::<usize>() % 2 == 1
        })
    };
    move |z| {
        let there = |y: f64| [-0.01, 0.0, 0.01].iter().any(|d| covered(z + d, y));
        let mut steps = (0..150).map(|k| y + k as f64 * 0.004);
        let mut top = steps.by_ref().take_while(|y| there(*y)).last()?;
        // Between that one and the next: to a quarter of a millimetre.
        for step in [0.002, 0.001, 0.0005, 0.00025] {
            if there(top + step) {
                top += step;
            }
        }
        Some(top)
    }
}

/// The rubber round a pane: it bridges the gap to the bodywork, half-way down
/// its edge, so that no light comes past the glass.
fn seal(rims: &[gauge::Rim]) -> Geo {
    let key = |p: V| [p.x, p.y, p.z].map(|a| (a * 1e5).round() as i64);
    let mut ways: HashMap<[i64; 3], (V, V)> = HashMap::new();
    for r in rims {
        for p in [r.a, r.b] {
            let e = ways.entry(key(p)).or_default();
            *e = (e.0 + r.out, e.1 + r.n);
        }
    }
    let mut g = Geo::default();
    for r in rims {
        let [a, b] = [r.a, r.b].map(|p| {
            let (out, up) = ways[&key(p)];
            // From just inside the glass's own edge into its neighbour's.
            [-0.0006, 0.0052].map(|far| p + out.unit() * far - up.unit() * 0.007)
        });
        let k = g.p.len() as u32;
        for q in [a[0], b[0], b[1], a[1]] {
            g.vert(q, [0.0, 0.0], 0);
        }
        g.quad([k, k + 1, k + 2, k + 3], Mat::Rubber);
    }
    let g = g.shaded(40.0);
    let mut all = g.clone();
    all.add(g.flipped());
    all
}

/// What the cabin has where the bodywork ends: the shelf below the
/// windscreen with the sills along the doors, and the black print along the
/// windows' edges, which is there from within too.
fn edges(shop: &Shop, spec: &Spec, sides: &[Sides], c: &spec::Cabin) -> Result<Geo, String> {
    let mut g = Geo::default();
    let Ok(skin) = shop.master(c.on.as_deref()) else { return Ok(g) };
    let glass = |p: &Panel| p.on == c.on && matches!(p.m.as_str(), "glass" | "privacy");
    let windows = || spec.panels.iter().zip(sides).filter(|(p, _)| glass(p));
    for (p, s) in windows() {
        let mut rims = Vec::new();
        let mut print = panel(shop, spec, p, s.clone(), &mut rims)?.both();
        rims.retain(|r| !matches!(p.e.chars().nth(r.side), Some('f' | 'c')));
        g.add(seal(&rims).both());
        let of = print.m.clone();
        print.keep(|k| of[k] == Mat::Frit);
        for (p, n) in print.p.iter_mut().zip(&print.n) {
            // As good as at the same place: seen aslant, the two would end
            // beside each other.
            *p = *p - *n * 0.0001;
        }
        g.add(print.flipped());
    }
    // The windscreen: the foremost glass that runs across the middle.
    let far = |l: &Line, k: usize| {
        let p = l.even(8);
        p.iter().map(|p| [p.y, p.z][k]).sum::<f64>() / p.len() as f64
    };
    let screen = windows()
        .filter(|(p, _)| p.s.iter().any(|s| s == "@c"))
        .filter_map(|(_, s)| s.lines.iter().min_by(|a, b| far(a, 0).total_cmp(&far(b, 0))))
        .max_by(|a, b| far(a, 1).total_cmp(&far(b, 1)));
    if let Some(foot) = screen {
        let belt = c.belt[1];
        let top = closed_to(shop, spec, sides, belt - 0.03);
        // Up behind the window's black border; in an open car below its edge.
        let sill = |z: f64| top(z).map(|t| if c.roof > 0.0 { t + 0.009 } else { t - 0.006 });
        let mut shelf = cabin::shelf(c, foot, skin, &sill);
        kept_in(&mut shelf, skin, 0.004, c.roof <= 0.0);
        g.add(shelf);
    }
    Ok(g)
}

/// Takes back inside what would come out through the bodywork: a cabin is as
/// wide all along while the body draws in towards its tail. In an open car
/// only its sides count, for seats stand up out of it.
fn kept_in(g: &mut Geo, skin: &master::Master, deep: f64, open: bool) {
    // How far a place would have to go back, and which way.
    let off = |p: V| -> Option<V> {
        let (at, face) = skin.snap(p);
        let out = p - at;
        // Beyond the edge of a surface that ends, or far outside of it, it has
        // nothing to do with it.
        let over = out.dot(face);
        let beside = (out - face * over).len();
        let side = !open || face.x.abs() > 0.45;
        let near = over > -deep && over < 0.16 && beside < 0.01 + over.max(0.0) * 0.5;
        (side && near).then(|| at - face * deep)
    };
    // Between two places inside a large flat piece may still come out: where
    // one does, the pieces are made small first.
    const SMALL: f64 = 0.05;
    let out = (g.q.iter()).any(|q| {
        let c = q.map(|i| g.p[i as usize]);
        let long = (0..4).any(|k| (c[(k + 1) % 4] - c[k]).len() > SMALL * 1.2);
        let mid = (c[0] + c[1] + c[2] + c[3]) * 0.25;
        long && [mid, c[0], c[2], c[0].lerp(c[1], 0.5), c[2].lerp(c[3], 0.5)]
            .into_iter()
            .any(|p| off(p).is_some())
    });
    if out && g.n.len() == g.p.len() {
        g.fine(SMALL, |_| true);
    }
    let key = |p: V| [p.x, p.y, p.z].map(|a| (a * 1e5).round() as i64);
    let mut done: BTreeMap<[i64; 3], V> = BTreeMap::new();
    let mut close = vec![false; g.p.len()];
    for (p, close) in g.p.iter_mut().zip(&mut close) {
        let was = *p;
        *p = *done.entry(key(was)).or_insert_with(|| off(was).unwrap_or(was));
        *close = (skin.snap(*p).0 - *p).len() < 0.03;
    }
    // Across a groove in the bodywork a piece lies in front of it while its
    // corners are inside: such a one goes in further, all of it.
    let over = |p: V| -> Option<V> {
        let (at, face) = skin.snap(p);
        let out = (p - at).dot(face);
        let side = !open || face.x.abs() > 0.45;
        (side && out > -deep * 0.4 && out < 0.05).then(|| face * -(out + deep))
    };
    for _ in 0..4 {
        let mut push: BTreeMap<[i64; 3], V> = BTreeMap::new();
        for q in g.q.iter().filter(|q| q.iter().any(|i| close[*i as usize])) {
            let c = q.map(|i| g.p[i as usize]);
            let mid = (c[0] + c[1] + c[2] + c[3]) * 0.25;
            let edge = |k: usize| c[k].lerp(c[(k + 1) % 4], 0.5);
            let most = [mid, edge(0), edge(1), edge(2), edge(3)]
                .into_iter()
                .filter_map(over)
                .max_by(|a, b| a.len().total_cmp(&b.len()));
            let Some(by) = most else { continue };
            for p in c {
                let e = push.entry(key(p)).or_insert(by);
                if by.len() > e.len() {
                    *e = by;
                }
            }
        }
        if push.is_empty() {
            break;
        }
        for p in &mut g.p {
            if let Some(by) = push.get(&key(*p)) {
                *p += *by;
            }
        }
    }
}

/// The cabin, its roof and pillars lined along the bodywork.
fn inside(shop: &Shop, spec: &Spec, sides: &[Sides], c: &spec::Cabin) -> Result<Geo, String> {
    let mut g = cabin::cabin(c, &roof_over(shop, c))?;
    if let Ok(skin) = shop.master(c.on.as_deref()) {
        kept_in(&mut g, skin, 0.0045, c.roof <= 0.0);
    }
    g.add(edges(shop, spec, sides, c)?);
    if c.roof <= 0.0 {
        return Ok(g);
    }
    let m = if c.style == "race" { Mat::RimDark } else { Mat::Lining };
    let ([z0, z1], belt) = (c.ends, c.belt[1]);
    for (p, s) in spec.panels.iter().zip(sides) {
        let clear = matches!(p.m.as_str(), "glass" | "privacy" | "frit" | "lens" | "mirror");
        // A car's roof is lined up to its edges, round a window in it too.
        let (whole, across) = (p.holes.is_empty(), p.s.iter().any(|s| s == "@c"));
        let high = |l: &Line| l.p.iter().map(|p| p.y).sum::<f64>() / l.p.len() as f64;
        let low = s.lines.iter().map(high).fold(f64::MAX, f64::min);
        let roof = c.on.is_none() && across && low > mix(belt, c.roof, 0.6);
        if clear || p.on != c.on || c.on.is_none() && !whole && !roof {
            continue;
        }
        let mut limits = vec![(Y, belt + 0.030), (Z, z1 - 0.04)];
        if roof {
            limits.truncate(1);
        } else if whole && across {
            // A lid or the roof itself, no pillar.
            let [a, b] = c.roof_ends;
            limits.extend([(-Z, -z0 - 0.10), (-Z, -a - 0.10), (Z, b - 0.10)]);
        } else {
            // Pillars go down to the foot of the windscreen.
            limits.push((-Z, -z0 - 0.45));
        }
        // What cannot be lined this way stays bare; it is in the dark.
        g.add(lined(shop, spec, p, s, LINED, 0.055, &limits, m, false).unwrap_or_default());
    }
    Ok(g)
}

/// Lights that are plain parts: what they do, and when their turn comes in a
/// signal: `lamp_turn@0.5`.
fn named(p: &Part, g: &mut Geo) {
    let own = matches!(
        p,
        Part::Lamp { .. }
            | Part::Spot(_)
            | Part::Mirror { .. }
            | Part::Surround(_)
            | Part::Slats(_)
            | Part::Net(_)
            | Part::Fin(_)
            | Part::Lip(_)
            | Part::Hump(_)
            | Part::Group { .. }
            | Part::Many { .. }
            | Part::Along { .. }
            | Part::Air(..)
    );
    if own {
        return;
    }
    let strip = matches!(p, Part::Strip { .. });
    let mut seen = vec![false; g.p.len()];
    for (m, q) in g.m.iter_mut().zip(&g.q) {
        *m = match *m {
            Mat::LedWhite if strip => Mat::LampDay,
            Mat::LedRed if strip => Mat::LampTail,
            Mat::LedWhite => Mat::LampSpot,
            Mat::LedAmber => Mat::LampMarker,
            Mat::LedRed => Mat::LampThird,
            m => m,
        };
        if !m.lamp().is_empty() {
            q.iter().for_each(|i| seen[*i as usize] = true);
        }
    }
    if !seen.contains(&true) {
        return;
    }
    let name = serde_json::to_value(p).ok().and_then(|p| Some(p.get("m")?.as_str()?.to_string()));
    let turn = name.and_then(|n| n.split_once('@')?.1.parse::<f64>().ok()).unwrap_or(0.0);
    for (uv, _) in g.uv.iter_mut().zip(&seen).filter(|(_, s)| **s) {
        *uv = [turn, 0.0];
    }
}

/// What a body or a moving part is put together from.
struct Work {
    geo: Geo,
    /// Islands from this one on lie on the skin and shade nothing.
    solid: u32,
    /// Panels that belong to something that moves.
    taken: BTreeMap<String, Skin>,
    /// What lies behind the shut lines between those alone, by the part.
    backs: BTreeMap<String, Geo>,
    /// What is inside of deckhouses one can look into.
    rooms: Geo,
}

/// Panels, what lies behind their gaps, and parts.
fn assemble(shop: &Shop, spec: &Spec, sides: &[Sides]) -> Result<Work, String> {
    let taken: BTreeSet<&str> =
        spec.nodes.iter().flat_map(|n| &n.take).map(String::as_str).collect();
    let mut away = BTreeMap::new();
    let mut body = Geo::default();
    // By name, and by the side it is on alone.
    let mut cuts: BTreeMap<(String, i8), (f64, f64)> = BTreeMap::new();
    let mut open: BTreeSet<String> = BTreeSet::new();
    // The moving part at a line, when nothing that stays has a side there;
    // of two parts the one that carries the other.
    let mut moved: BTreeMap<String, Option<usize>> = BTreeMap::new();
    let index = |name: &str| spec.nodes.iter().position(|n| n.n == name);
    let carries = |a: usize, b: usize| {
        let up = |i: &usize| index(&spec.nodes[*i].of).filter(|k| k < i);
        std::iter::successors(Some(b), up).any(|i| i == a)
    };
    for (p, s) in spec.panels.iter().zip(sides) {
        let mut skin = panel(shop, spec, p, s.clone(), &mut Vec::new())
            .map_err(|e| format!("panel {}: {e}", p.n))?;
        if shop.counts.borrow().is_some() {
            let on = shop.master(p.on.as_deref())?;
            shop.count_panel(&p.n, &skin.g, folds::of_panel(&skin.g, on, p.lift));
        }
        let used = std::mem::take(&mut skin.used);
        let only = skin.only;
        let home = spec.nodes.iter().position(|n| n.take.contains(&p.n));
        for (_, name, ..) in &used {
            let at = moved.entry(name.clone()).or_insert(home);
            *at = match (*at, home) {
                (Some(a), Some(b)) if carries(a, b) => Some(a),
                (Some(a), Some(b)) if carries(b, a) => Some(b),
                _ => None,
            };
        }
        if taken.contains(p.n.as_str()) {
            away.insert(p.n.clone(), skin);
        } else {
            let g = skin.both();
            body.add(g);
        }
        for b in &s.bows {
            body.add(sided(trim::behind(shop.master(p.on.as_deref())?, b), only));
        }
        for (k, name, a, b) in used {
            if matches!(p.e.chars().nth(k), Some('j' | 'f')) {
                continue;
            }
            if p.back.is_some() {
                open.insert(name.clone());
            }
            let c = cuts.entry((name, only.unwrap_or(0.0) as i8)).or_insert((a, b));
            *c = (c.0.min(a), c.1.max(b));
        }
    }
    // A line two panels have, each on its own side, is there on both; and one
    // that is there on both needs nothing more on one.
    for name in cuts.keys().map(|k| k.0.clone()).collect::<BTreeSet<_>>() {
        let mut of = |s: i8| cuts.remove(&(name.clone(), s));
        let (l, both, r) = (of(1), of(0), of(-1));
        match (l, both, r) {
            (Some(c), None, None) => cuts.insert((name, 1), c),
            (None, None, Some(c)) => cuts.insert((name, -1), c),
            _ => {
                let all = [l, both, r].into_iter().flatten();
                let c = all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap_or((0.0, 0.0));
                cuts.insert((name, 0), c)
            }
        };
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
                body.add(trim::web(shop, t, 0.013, m)?.both());
            }
        }
    }
    // Something dark behind every shut line.
    let mut backs: BTreeMap<String, Geo> = BTreeMap::new();
    let lamps: Vec<&Line> = (spec.parts.iter())
        .filter_map(|p| match p {
            Part::Lamp { c, .. } => shop.line(c).ok().map(|d| &d.line),
            _ => None,
        })
        .collect();
    for ((name, side), (a, b)) in &cuts {
        let only = (*side != 0).then_some(f64::from(*side));
        let d = shop.line(name)?;
        let long = d.line.length();
        if long < 0.05 {
            continue;
        }
        // Not through the lamps on both sides of it, whose edge it is there.
        let in_lamp = |s: f64| -> bool {
            let at = |ds: f64| d.line.along((s + ds).clamp(0.0, long));
            lamps.iter().any(|l| [-0.008, 0.0, 0.008].iter().all(|ds| l.nearest(at(*ds)).1 < 0.003))
        };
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
            if i <= steps && clear(s) && !in_lamp(s) {
                from.get_or_insert(s);
            } else if let Some(f) = from.take() {
                let to = (s - (b - a) / steps as f64).min(*b);
                if to - f > 0.03 {
                    let span = [f / long, to / long];
                    let g = trim::backing(shop, name, span, open.contains(name))?;
                    match moved.get(name).copied().flatten().map(|i| &spec.nodes[i]) {
                        Some(n) => {
                            let only = if n.both { Some(1.0) } else { only };
                            backs.entry(n.n.clone()).or_default().add(sided(g, only));
                        }
                        None => body.add(sided(g, only)),
                    }
                }
            }
        }
    }
    // Letters and strips lie so close that they would only smear the shade
    // on the metal under them.
    let mut thin = Geo::default();
    let mut rooms = Geo::default();
    let mut plain = Vec::new();
    for (i, p) in spec.parts.iter().enumerate() {
        let mut p = p.clone();
        // So does the frame of a grille.
        if let Part::Grille { style, frame, .. } = &mut p
            && *frame > 0.0
            && style != "frame"
        {
            let mut edge = spec.parts[i].clone();
            if let Part::Grille { style, .. } = &mut edge {
                *style = "frame".into();
            }
            *frame = 0.0;
            thin.add(part(shop, spec, &edge).map_err(|e| format!("part {i}: {e}"))?);
        }
        let p = &p;
        let g = match p {
            // Rooms are no part of the skin: nothing weathers there. A place
            // under the open sky is.
            Part::House(h)
                if h.roof != "open" && h.rows.iter().any(|r| r.open || r.m == "none") =>
            {
                let (g, inner) =
                    house::house(h, &trim::mat).map_err(|e| format!("part {i}: {e}"))?;
                rooms.add(if h.both { inner.both() } else { inner });
                if h.both { g.both() } else { g }
            }
            _ => part(shop, spec, p).map_err(|e| format!("part {i}: {e}"))?,
        };
        lamps::lit(p, &g, &mut plain);
        let kind = || format!("{p:?}").chars().take(70).collect();
        shop.count(|| [format!("part {i}"), kind()], &g);
        let flat = match p {
            Part::Text { .. } | Part::Strip { .. } | Part::Decal { .. } => true,
            Part::Grille { style, .. } => style == "frame",
            _ => false,
        };
        if flat { thin.add(g) } else { body.add(g) }
    }
    lamps::listed(plain, &mut shop.lights.borrow_mut());
    let solid = body.islands();
    body.add(thin);
    Ok(Work { geo: body, solid, taken: away, backs, rooms })
}

/// Models a vehicle.
pub fn make(spec: &Spec) -> Result<Vehicle, String> {
    make_at(spec, 4096)
}

/// How many quads each panel and part has, and where faces of it are folded;
/// nothing is unwrapped or painted.
pub fn counts(spec: &Spec) -> Result<Vec<Count>, String> {
    let (shop, _) = pieces(&air::expanded(&warp::stretched(spec))?, true)?;
    // The surfaces everything lies on come first.
    let mut all: Vec<Count> = (shop.masters.iter())
        .filter(|m| !m.1.turned.is_empty())
        .map(|(name, m)| Count {
            what: format!("surface {name}"),
            kind: "runs back past itself".into(),
            quads: 0,
            folds: folds::of_surface(&m.turned),
        })
        .collect();
    all.sort_by(|a, b| a.what.cmp(&b.what));
    all.extend(shop.counts.take().unwrap_or_default());
    Ok(all)
}

/// The hollows behind the door handles are openings in the doors: the settings
/// with those openings in their panels. A handle whose door has no room for
/// one keeps a flat patch.
fn cups(shop: &mut Shop, spec: &Spec, sides: &[Sides]) -> Option<Spec> {
    let mut own: Option<Spec> = None;
    for (i, part) in spec.parts.iter().enumerate() {
        let Part::Handle { at, style, l, .. } = part else { continue };
        if matches!(style.as_str(), "flush" | "bar") {
            continue;
        }
        let now = own.as_ref().unwrap_or(spec);
        let found = now.panels.iter().zip(sides).position(|(p, s)| {
            let metal = matches!(p.m.as_str(), "" | "paint" | "paint2" | "satin" | "gloss");
            metal && has_room(shop, p, s, *at, *l)
        });
        let Some(k) = found else { continue };
        let mut panel_with = now.panels[k].clone();
        let on = panel_with.on.clone().unwrap_or_else(|| "body".into());
        let Ok(master) = shop.master(Some(&on)) else { continue };
        let name = format!("@cup{i}");
        let line = trim::cup(master, *at, *l);
        shop.lines.insert(name.clone(), shop::Drawn { line, closed: true, on });
        panel_with.holes.push(spec::HoleSpec {
            c: name,
            roll: [0.0035, 0.006],
            ..spec::HoleSpec::default()
        });
        if panel(shop, now, &panel_with, sides[k].clone(), &mut Vec::new()).is_ok() {
            shop.cups.insert([at[0].to_bits(), at[1].to_bits()]);
            own.get_or_insert_with(|| spec.clone()).panels[k] = panel_with;
        }
    }
    own
}

/// Whether a door has room for the hollow behind a handle, seen from the side.
fn has_room(shop: &Shop, p: &Panel, s: &Sides, at: [f64; 2], l: f64) -> bool {
    if p.s.iter().any(|s| s == "@c") {
        return false;
    }
    let mut round: Vec<[f64; 2]> = Vec::new();
    for l in &s.lines {
        let mut l: Vec<[f64; 2]> = l.p.iter().map(|p| [p.z, p.y]).collect();
        let far = |q: &[f64; 2]| {
            round.last().map_or(0.0, |e: &[f64; 2]| (q[0] - e[0]).hypot(q[1] - e[1]))
        };
        if far(&l[0]) > far(&l[l.len() - 1]) {
            l.reverse();
        }
        round.extend(l);
    }
    let within = |l: &[[f64; 2]], q: [f64; 2]| -> bool {
        let ends = l.iter().zip(l.iter().cycle().skip(1));
        ends.filter(|(a, b)| (a[1] > q[1]) != (b[1] > q[1]))
            .filter(|(a, b)| q[0] < mix(a[0], b[0], (q[1] - a[1]) / (b[1] - a[1])))
            .count()
            % 2
            == 1
    };
    // Its outline with a finger's breadth round it.
    let (w, h) = (l * 0.31 + 0.022, 0.027 + 0.022);
    let around: Vec<[f64; 2]> = (0..24)
        .map(|i| {
            let (s, c) = (f64::from(i) / 24.0 * std::f64::consts::TAU).sin_cos();
            let e = |c: f64| c.signum() * c.abs().powf(0.7);
            [at[0] + e(c) * w, at[1] + e(s) * h]
        })
        .collect();
    let Ok(master) = shop.master(p.on.as_deref()) else { return false };
    let holes: Vec<Vec<[f64; 2]>> = (p.holes.iter())
        .filter_map(|h| shop.line(&h.c).ok())
        .map(|d| d.line.p.iter().map(|p| [p.z, p.y]).collect())
        .collect();
    around.iter().chain([&at]).all(|q| {
        let (on, face) = master.seen(spec::Side::S, q[0], q[1]);
        let there = (on.z - q[0]).abs() < 0.01 && (on.y - q[1]).abs() < 0.01;
        there && face.x > 0.6 && within(&round, *q) && !holes.iter().any(|h| within(h, *q))
    })
}

/// Everything a vehicle is put together from, each with its shape and its
/// materials, before it is unwrapped and painted.
fn pieces(spec: &Spec, count: bool) -> Result<(Shop, Vec<Piece>), String> {
    let mut shop = Shop::new(spec)?;
    shop.counts = std::cell::RefCell::new(count.then(Vec::new));
    let sides = seams::fit(&mut shop, spec)?;
    let cut = cups(&mut shop, spec, &sides);
    let spec = cut.as_ref().unwrap_or(spec);
    let shop = shop;
    let Work { geo, solid, mut taken, mut backs, rooms } = assemble(&shop, spec, &sides)?;
    let mut pieces = vec![Piece { name: "body".into(), geo, solid, ..Piece::default() }];
    for n in &spec.nodes {
        moving(&shop, spec, n, &sides, &mut taken, &mut backs, &mut pieces)
            .map_err(|e| format!("node {}: {e}", n.n))?;
    }
    let mut indoors = rooms;
    for (i, p) in spec.inside.iter().enumerate() {
        let g = part(&shop, spec, p).map_err(|e| format!("inside {i}: {e}"))?;
        shop.count(|| [format!("inside {i}"), String::new()], &g);
        indoors.add(g);
    }
    for l in &spec.lined {
        let stays = |p: &String| !spec.nodes.iter().any(|n| n.take.contains(p));
        indoors.add(room(&shop, spec, &sides, l, stays, false)?);
    }
    if let Some(c) = &spec.cabin {
        let c = &parts::tub::round_wheels(c, &spec.axles);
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
        g.add(std::mem::take(&mut indoors));
        indoors = g;
    }
    if !indoors.p.is_empty() {
        pieces.push(Piece { name: "cabin".into(), geo: indoors, inside: true, ..Piece::default() });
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
                ..Piece::default()
            });
            pieces.push(Piece {
                name: format!("hub_{name}r"),
                at: v(-a.x, a.r, a.z),
                geo: wheel::caliper(a, &w, -1.0).mirrored(),
                as_piece: Some(first),
                ..Piece::default()
            });
        }
        let left = wheel::wheel(a, &w, 1.0);
        let right = wheel::wheel(a, &w, -1.0).mirrored();
        let first = pieces.len();
        pieces.push(Piece {
            name: format!("wheel_{name}l"),
            at: v(a.x, a.r, a.z),
            geo: left,
            ..Piece::default()
        });
        pieces.push(Piece {
            name: format!("wheel_{name}r"),
            at: v(-a.x, a.r, a.z),
            geo: right,
            as_piece: Some(first),
            ..Piece::default()
        });
    }
    wheels_in_belts(&mut pieces);
    let beam =
        |m: Mat| spec.skin.get(m.name()).is_some_and(|s| s.split(':').next() == Some("beam"));
    pieces.iter_mut().for_each(|p| p.geo.grain(beam));
    Ok((shop, pieces))
}

/// A triangle of the skin: where it is on the picture, its corners, which way
/// they look, and what it is made of.
type Skinned = ([[f64; 2]; 3], [V; 3], [V; 3], Mat);

/// Where a place goes, or a way looks, when what was drawn lying down stands
/// up; and back again.
fn upright(p: V) -> V {
    v(-p.x, p.z, p.y)
}

/// Stands a finished vehicle on its tail, with all that belongs to it.
fn stood(spec: &Spec, shop: &Shop, pieces: &mut [Piece]) -> Spec {
    for p in pieces.iter_mut() {
        p.at = upright(p.at);
        p.geo.p.iter_mut().chain(&mut p.geo.n).for_each(|q| *q = upright(*q));
        if let Some(m) = &mut p.motion {
            m.axis = upright(V::of32(m.axis)).f32();
        }
        if let Some((_, to)) = &mut p.aim {
            *to = upright(*to);
        }
    }
    for l in shop.lights.borrow_mut().iter_mut() {
        l.p.iter_mut().for_each(|p| *p = upright(V::of32(*p)).f32());
        l.dir = upright(V::of32(l.dir)).f32();
    }
    let mut spec = spec.clone();
    let turn = |p: &mut spec::P3| {
        let q = upright(V::of(*p));
        *p = [q.x, q.y, q.z];
    };
    for w in &mut spec.views {
        turn(&mut w.at);
        turn(&mut w.to);
    }
    spec.wear.marks.iter_mut().for_each(|m| turn(&mut m.at));
    for s in &mut spec.wear.smoke {
        let (at, way) = (upright(v(s[0], s[1], s[2])), upright(v(s[3], s[4], s[5])));
        *s = [at.x, at.y, at.z, way.x, way.y, way.z, s[6], s[7]];
    }
    spec
}

/// The same with pictures of at most so many pixels a side.
pub fn make_at(spec: &Spec, most: u32) -> Result<Vehicle, String> {
    let most = most.clamp(256, 8192);
    let mut spec = air::expanded(&warp::stretched(spec))?;
    let (shop, mut pieces) = pieces(&spec, false)?;
    spec.views.splice(0..0, shop.views.take());
    if spec.upright {
        if pieces.iter().any(|p| p.belt.is_some()) {
            return Err("what stands on its tail has no belts".into());
        }
        spec = stood(&spec, &shop, &mut pieces);
    }
    let spec = &spec;
    let mut made = finish(spec, pieces, most)?;
    made.facts.lights = shop.lights.take();
    if let Some(s) = spec.stand {
        stance::tip(&mut made, s);
    }
    made.scene.lights = (made.facts.lights.iter())
        .map(|l| SceneLight { kind: l.kind, group: l.group, p: l.p.clone(), r: l.r, dir: l.dir })
        .collect();
    if let Some(c) = &spec.cabin {
        let (eye, seats) = cabin::places(c);
        made.facts.eye = Some(eye);
        made.facts.seats = seats;
        // Its seats first, then the places the settings name; a place there
        // with a seat's name is meant instead of the seat.
        let mut views = cabin::views(c, &roof_over(&shop, c));
        views.retain(|w| !spec.views.iter().any(|own| own.n == w.n));
        views.append(&mut made.facts.views);
        made.facts.views = views;
    }
    made.scene.views = (made.facts.views.iter())
        .map(|w| SceneView { name: w.n.clone(), at: V::of(w.at).f32(), to: V::of(w.to).f32() })
        .collect();
    made.scene.views.extend(spec.places.iter().map(|p| {
        let (at, turn) = (V::of(p.at), p.yaw.to_radians());
        let to = at + v(turn.sin(), 0.0, turn.cos());
        SceneView { name: format!("@{}", p.n), at: at.f32(), to: to.f32() }
    }));
    made.facts.places = spec.places.clone();
    Ok(made)
}

/// A material with a picture that is repeated.
fn repeats(spec: &Spec, m: Mat) -> bool {
    if tiled(spec, m).is_some() {
        return false;
    }
    spec.skin.contains_key(m.name())
        || matches!(
            m,
            Mat::Leather
                | Mat::Leather2
                | Mat::Perf
                | Mat::Quilt
                | Mat::Mesh
                | Mat::Belt
                | Mat::Wood
                | Mat::Trim
                | Mat::Plastic
                | Mat::Lining
                | Mat::Fabric
                | Mat::Carpet
                | Mat::Carbon
                | Mat::Deck
                | Mat::Foil
                | Mat::Solar
                | Mat::Satin
                | Mat::Steel
        )
}

/// A clean place in the picture of what weather left on a surface of true
/// size, as linear light: it can darken, and bleach too.
const CLEAN_STAIN: f32 = 0.8;

/// Whether a material has a surface of true size (`skins.rs`), and whether
/// that is stone, on which nothing chips or rusts.
fn tiled(spec: &Spec, m: Mat) -> Option<bool> {
    spec.skin.get(m.name()).and_then(|s| skins::is(s.split(':').next().unwrap_or("")))
}

/// A skin as a settings file names it: `rivets`, `brick:0.8`,
/// `brick:1:#b9b1a5` with its second colour.
fn skin_named(s: &str) -> Result<(&str, f64, Option<[f32; 3]>), String> {
    let mut all = s.split(':');
    let name = all.next().unwrap_or("");
    let times = match all.next() {
        Some(t) => t.parse().map_err(|_| format!("skin {name}: {t} is no number"))?,
        None => 1.0f64,
    };
    let second = match all.next() {
        Some(c) => Some(hex(c).ok_or_else(|| format!("skin {name}: {c} is not a colour"))?),
        None => None,
    };
    Ok((name, times.max(0.01), second))
}

const SKIN_NAMES: [&str; 13] = [
    "rivets",
    "flush",
    "plates",
    "cast",
    "tread",
    "corrugated",
    "planks",
    "tiles",
    "panels",
    "canvas",
    "grip",
    "net",
    "rope",
];

/// Where smoke comes out: the exhaust pipes, and the engines that glow.
fn smokes(spec: &Spec, pieces: &[Piece]) -> Vec<(V, V, f64)> {
    let mut out = Vec::new();
    for p in &spec.parts {
        if let Part::Exhaust { at, r, rot, both, .. } = p {
            let (at, dir) = (V::of(*at), turned(-Z, *rot));
            out.push((at, dir, *r));
            if *both {
                out.push((at.mirrored(), dir.mirrored(), *r));
            }
        }
    }
    if spec.upright {
        out.iter_mut().for_each(|s| (s.0, s.1) = (upright(s.0), upright(s.1)));
    }
    let mut glows: BTreeMap<[i64; 3], (V, V, V, f64)> = BTreeMap::new();
    for p in pieces.iter().filter(|p| !p.inside) {
        for (q, _) in
            p.geo.q.iter().zip(&p.geo.m).filter(|(_, m)| matches!(m, Mat::Engine | Mat::Engine2))
        {
            let mid = q.iter().fold(V::default(), |a, i| a + p.geo.p[*i as usize]) * 0.25 + p.at;
            let n = p.geo.face_normal(*q);
            let key = [mid.x, mid.y, mid.z].map(|c| (c / 1.6).floor() as i64);
            let e = glows.entry(key).or_insert((mid, mid, V::default(), 0.0));
            e.0 = v(e.0.x.min(mid.x), e.0.y.min(mid.y), e.0.z.min(mid.z));
            e.1 = v(e.1.x.max(mid.x), e.1.y.max(mid.y), e.1.z.max(mid.z));
            e.2 += n;
            e.3 += n.len();
        }
    }
    for (a, b, n, area) in glows.into_values() {
        // Only what looks one way: a nozzle's end.
        if n.len() > area * 0.5 {
            let r = ((b - a).len() / 2.6).max(0.03);
            out.push(((a + b) * 0.5, n.unit(), r));
        }
    }
    out
}

/// Unwraps, bakes, and puts the file's lists together.
fn finish(spec: &Spec, mut pieces: Vec<Piece>, limit: u32) -> Result<Vehicle, String> {
    // Rooms of a building: a thousand boxes that stand on and against others.
    if spec.panels.is_empty() && spec.axles.is_empty() && spec.masters.is_empty() {
        pieces.iter_mut().filter(|p| p.inside).for_each(|p| hidden::drop(&mut p.geo));
    }
    // Nothing without a size, and nothing twice; but the ends of two links
    // that touch come apart where the belt bends.
    for p in &mut pieces {
        let g = &mut p.geo;
        let sized = |q: &[u32; 4]| g.face_normal(*q).len() > 1e-10;
        let twice = if p.belt.is_some() { vec![false; g.q.len()] } else { g.twice() };
        let keep: Vec<bool> = g.q.iter().zip(twice).map(|(q, t)| !t && sized(q)).collect();
        let mut k = keep.iter();
        g.q.retain(|_| *k.next().unwrap_or(&true));
        let mut k = keep.iter();
        g.m.retain(|_| *k.next().unwrap_or(&true));
        if g.p.iter().chain(&g.n).any(|v| !(v.x + v.y + v.z).is_finite()) {
            return Err(format!("{} has a point that is not a number", p.name));
        }
    }
    // Asphalt lies in squares of a hand's width or two, all of it by one measure.
    let paved = |m: Mat| spec.skin.get(m.name()).and_then(|s| road::paved(s));
    let mut asphalt = None;
    if let Some(w) = &spec.wear.road {
        let (mut area, mut from, mut to) = (0.0, [f64::MAX; 2], [f64::MIN; 2]);
        for p in pieces.iter().filter(|p| !p.inside) {
            for (q, _) in p.geo.q.iter().zip(&p.geo.m).filter(|(_, m)| paved(**m).is_some()) {
                area += p.geo.face_normal(*q).len() / 2.0;
                for at in q.map(|i| p.geo.p[i as usize] + p.at) {
                    from = [from[0].min(at.x), from[1].min(at.z)];
                    to = [to[0].max(at.x), to[1].max(at.z)];
                }
            }
        }
        asphalt = Some(road::Road::new(w, [from, to])?);
        let size = (area / 9000.0).sqrt().clamp(0.125, 0.25);
        for p in pieces.iter_mut().filter(|p| !p.inside && p.as_piece.is_none()) {
            // One time makes 48 of a face at the most.
            p.geo.fine(size * 4.0, |m| paved(m).is_some());
            p.geo.fine(size, |m| paved(m).is_some());
            p.lie(|m| paved(m).is_some());
        }
    }
    // Large plain faces in pieces, on a ship larger ones than on a car.
    let size = |k: usize| {
        let all = pieces.iter().flat_map(|p| p.geo.p.iter().map(move |q| (*q + p.at).axis(k)));
        let (lo, hi) = all.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        hi - lo
    };
    let patch = 0.42 * (size(0).max(size(2)) / 5.0).max(0.5).sqrt();
    for p in pieces.iter_mut().filter(|p| !p.inside) {
        p.geo.fine(patch, |m| m.outside());
    }
    pieces.iter_mut().for_each(|p| p.geo.cut_well());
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
    // Sky light: what stands still shades what stands still.
    let mut tris = Vec::new();
    // Each island of each piece has a number of its own.
    let mut firsts = Vec::with_capacity(pieces.len());
    let mut islands = 0;
    for p in &pieces {
        firsts.push(islands);
        islands += p.geo.islands();
    }
    let homes = homes(&pieces);
    let mut owners = vec![Vec::new()];
    for (k, p) in pieces.iter().enumerate().filter(|(k, p)| !p.spins() && homes[*k].is_none()) {
        bake::blockers(&p.geo, p.at, p.solid, &mut tris);
        bake::owners(&p.geo, p.solid, firsts[k], &mut owners[0]);
    }
    let mut trees = vec![tree::Tree::new(tris)];
    let mut far: BTreeMap<usize, usize> = BTreeMap::new();
    for h in homes.iter().flatten() {
        if far.contains_key(h) {
            continue;
        }
        let (mut own, mut whose) = (Vec::new(), Vec::new());
        for (k, p) in pieces.iter().enumerate().filter(|(k, p)| homes[*k] == Some(*h) && !p.spins())
        {
            bake::blockers(&p.geo, p.at, p.solid, &mut own);
            bake::owners(&p.geo, p.solid, firsts[k], &mut whose);
        }
        far.insert(*h, trees.len());
        trees.push(tree::Tree::new(own));
        owners.push(whose);
    }
    let wheels: Vec<(f64, f64, f64)> = spec.axles.iter().map(|a| (a.z, a.r, a.x)).collect();
    let (mut lo, mut hi) = (V::of([1e9; 3]), V::of([-1e9; 3]));
    for p in &pieces {
        for q in &p.geo.p {
            let q = *q + p.at;
            lo = v(lo.x.min(q.x), lo.y.min(q.y), lo.z.min(q.z));
            hi = v(hi.x.max(q.x), hi.y.max(q.y), hi.z.max(q.z));
        }
    }
    // What shades a place stands near it, near being more on a larger thing.
    let reach = 0.9 * ((hi - lo).len() / 5.4).sqrt().clamp(0.4, 9.0);
    // The light on each point of each piece, and the tree that shades it.
    let mut lights: Vec<(Vec<f32>, u16)> = Vec::with_capacity(pieces.len());
    for (k, p) in pieces.iter().enumerate() {
        if p.inside || p.as_piece.is_some() {
            lights.push((Vec::new(), 0));
        } else if !(p.spins() || p.name.starts_with("wheel_")) {
            let tree = homes[k].map_or(0, |h| far[&h]);
            lights.push((bake::sky(&p.geo, p.at, &trees[tree], 40, reach), tree as u16));
        } else {
            // What turns: only its own shape shades it.
            let (mut own, mut whose) = (Vec::new(), Vec::new());
            bake::blockers(&p.geo, V::default(), p.solid, &mut own);
            bake::owners(&p.geo, p.solid, firsts[k], &mut whose);
            trees.push(tree::Tree::new(own));
            owners.push(whose);
            let tree = trees.len() - 1;
            lights.push((bake::sky(&p.geo, V::default(), &trees[tree], 32, 0.35), tree as u16));
        }
    }
    // On a ship pixels are dear: what lies under water or where no light falls
    // is drawn less finely.
    let vast = (hi - lo).len() > 60.0;
    let shares: Vec<Vec<f64>> = pieces
        .iter()
        .zip(&outside)
        .zip(&lights)
        .map(|((p, outside), (light, _))| {
            let mut best = vec![(f64::MIN, 0.0f32); outside.len()];
            if vast {
                for ((q, isl), l) in p.geo.p.iter().zip(&p.geo.isl).zip(light) {
                    let b = &mut best[*isl as usize];
                    *b = (b.0.max(q.y + p.at.y), b.1.max(*l));
                }
            }
            let deep = |top: f64| spec.water.is_some_and(|w| top < w - 0.3);
            (outside.iter().zip(best))
                .map(|(o, (top, light))| match (*o, vast) {
                    (false, _) => 0.0,
                    (true, false) => 1.0,
                    (true, true) if light < 0.03 => 0.2,
                    (true, true) if deep(top) => 0.45,
                    (true, true) => 1.0,
                })
                .collect()
        })
        .collect();
    let meshes: Vec<&Geo> = pieces.iter().map(|p| &p.geo).collect();
    let (places, metres) =
        atlas::pack(&meshes, &|k, i| shares[k].get(i as usize).copied().unwrap_or(0.0));
    let size = match metres {
        m if m > 40.0 => 4096,
        m if m > 5.0 => 2048,
        _ => 1024,
    }
    .min(limit as usize);
    let mut guide = bake::Picture::new(size);
    let livery = bake::Livery::new(&spec.livery)?;
    let painted = spec.livery.iter().any(|l| l.m.is_empty());
    let long = (hi.x - lo.x).max(hi.z - lo.z);
    let fine = if metres > 2.5 { 4096 } else { 2048 }.min(limit as usize);
    let mut ways = wear::Ways::new(spec, long, metres / fine as f64, &smokes(spec, &pieces))?;
    // What has more to show than its tile gets a picture of its own.
    let mut faces: Vec<road::Face> = Vec::new();
    let mut face_of: HashMap<(usize, usize), usize> = HashMap::new();
    let mut drawn = None;
    if let Some(mut r) = asphalt {
        let all: Vec<(Mat, bool)> =
            Mat::ALL.iter().filter_map(|m| paved(*m).map(|p| (*m, p))).collect();
        let mut lies = Vec::new();
        for (m, paint) in &all {
            let mut s = mats::base(*m);
            tint(spec, *m, &mut s)?;
            let (name, _, b) = skin_named(&spec.skin[m.name()])?;
            let skin = skins::NAMES.iter().find(|n| **n == name).copied().unwrap_or("asphalt");
            let a = [0, 1, 2].map(|k| s.base_color[k]);
            lies.push(road::Lies { skin, a, b, paint: *paint });
        }
        for (k, p) in pieces.iter().enumerate().filter(|(_, p)| !p.inside && p.as_piece.is_none()) {
            for (j, (q, m)) in p.geo.q.iter().zip(&p.geo.m).enumerate() {
                let Some(tile) = all.iter().position(|a| a.0 == *m) else { continue };
                if p.geo.face_normal(*q).unit().y < 0.7 || p.motion.is_some() {
                    continue;
                }
                let c = q.map(|i| p.geo.uv[i as usize]);
                let of = |d: usize| c.iter().map(move |u| u[d]);
                let lo = [0, 1].map(|d| of(d).fold(f64::MAX, f64::min));
                let hi = [0, 1].map(|d| of(d).fold(f64::MIN, f64::max));
                face_of.insert((k, j), faces.len());
                faces.push(road::Face { tile, lo, hi });
            }
        }
        drawn = r.draw(&faces, &lies, limit as usize)?;
        ways.asphalt = Some((std::sync::Arc::new(r), all));
    }
    let own_at = |k: usize, j: usize| -> Option<[f64; 3]> {
        drawn.as_ref().and_then(|d: &road::Drawn| d.at[*face_of.get(&(k, j))?])
    };
    let mut color = bake::Picture::new(if painted || !ways.none { fine } else { 1 });
    let mut skin: Vec<Skinned> = Vec::new();
    let mut sheets: Vec<wear::Sheet> = Vec::new();
    let mut lies: Vec<[[f64; 2]; 3]> = Vec::new();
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
        // What goes round is dirty all over, not by where it lies at rest.
        let rolls = p.name.starts_with("wheel_") || p.belt.is_some();
        let turns = p.spins() || rolls;
        let (light, tree) = &lights[k];
        let edge = bake::edges(g);
        let sharp = if ways.none { Vec::new() } else { wear::sharp(g) };
        // Backwards: edges that roll in come first, and the skin over them.
        for (j, (q, m)) in g.q.iter().zip(&g.m).enumerate().rev() {
            let place = &places[k][g.isl[q[0] as usize] as usize];
            if !place.used || !m.outside() {
                continue;
            }
            if !ways.none && wear::takes(*m).1 {
                let at = if turns { V::default() } else { p.at };
                let ids = q.map(|i| i as usize);
                sheets.push(wear::Sheet {
                    p: ids.map(|i| g.p[i] + at),
                    n: ids.map(|i| g.n[i]),
                    k: ids.map(|i| {
                        let mud = if rolls {
                            0.85
                        } else {
                            bake::mud_at(g.p[i] + p.at, g.n[i], &wheels, (lo.z, hi.z))
                        };
                        [light[i], edge[i], mud as f32]
                    }),
                    m: *m,
                    sharp: sharp[j],
                    own: firsts[k] + g.isl[ids[0]],
                    tree: *tree,
                    wheel: turns,
                });
                let uv = ids.map(|i| place.uv(g.uv[i]));
                lies.push([uv[0], uv[1], uv[2]]);
                lies.push([uv[0], uv[2], uv[3]]);
            }
            for t in [[0, 1, 2], [0, 2, 3]] {
                let ids = t.map(|c| q[c] as usize);
                if ids[1] == ids[2] {
                    continue;
                }
                let uv = ids.map(|i| place.uv(g.uv[i]));
                let value = ids.map(|i| {
                    let mud = if !rolls {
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
                    let at = ids.map(|i| p.shut(g.p[i]) + p.at);
                    skin.push((uv, at, ids.map(|i| p.shut(g.n[i])), *m));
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
    let mut rough_at = None;
    if painted {
        let base = [paint(Mat::Paint), paint(Mat::Paint2)];
        let uv: Vec<[[f64; 2]; 3]> = skin.iter().map(|s| s.0).collect();
        color.triangles(&uv, &|i, w| {
            let (_, at, ns, m) = &skin[i];
            let q = at[0] * w[0] + at[1] * w[1] + at[2] * w[2];
            let n = ns[0] * w[0] + ns[1] * w[1] + ns[2] * w[2];
            // Painted while it lay.
            let (q, n) = if spec.upright { (upright(q), upright(n)) } else { (q, n) };
            livery.color(q, n.unit(), base[usize::from(*m == Mat::Paint2)], *m)
        });
        if ways.none {
            color.spread(5, base[0]);
            livery_at = Some(textures.len());
            textures.push(SceneTexture {
                name: "livery".into(),
                bytes: color.png(true)?,
                mime: "image/png",
            });
        }
    }
    // The material as it is when nothing happened to it yet.
    let clean = |m: Mat| -> Result<SceneMaterial, String> {
        let mut s = mats::base(m);
        tint(spec, m, &mut s)?;
        Ok(s)
    };
    if !ways.none {
        for m in Mat::ALL {
            clean(*m)?;
        }
        let hits = bake::Hits::new(fine, &lies);
        let skin = |m: Mat| {
            let s = clean(m).unwrap_or_default();
            // Tiles of true size have their colour elsewhere: here goes only
            // what the weather does to it.
            if let Some(stone) = tiled(spec, m) {
                let grey = f64::from(CLEAN_STAIN);
                let rough = if stone { 0.95 } else { 0.5 };
                return wear::Skin { color: [grey; 3], rough, metal: 0.0, coat: 1.0 };
            }
            wear::Skin {
                color: [0, 1, 2].map(|c| f64::from(s.base_color[c])),
                rough: f64::from(s.roughness),
                metal: f64::from(s.metallic),
                coat: 1.0,
            }
        };
        let px = wear::paint(&hits, &sheets, &trees, &owners, &ways, &mut color.px, &skin);
        let mut rough = bake::Picture { size: fine, px }.half();
        color.spread(5, paint(Mat::Paint));
        rough.spread(3, [1.0, 0.5, 0.0]);
        livery_at = Some(textures.len());
        textures.push(SceneTexture {
            name: "color".into(),
            bytes: color.jpeg(true, 90)?,
            mime: "image/jpeg",
        });
        rough_at = Some(textures.len());
        textures.push(SceneTexture {
            name: "coat_rough_metal".into(),
            bytes: rough.jpeg(false, 86)?,
            mime: "image/jpeg",
        });
    }
    // Materials, each once, and the pictures they need.
    // The longest islands lie smaller in the map than the others. A material
    // that repeats needs its own measure on each of them.
    let shrink = |k: usize, p: &Piece, q: &[u32; 4], m: Mat| -> u32 {
        if p.inside || !repeats(spec, m) {
            return 0;
        }
        let place = &places[p.as_piece.unwrap_or(k)][p.geo.isl[q[0] as usize] as usize];
        let times = place.scale * metres;
        if !place.used || times > 0.995 { 0 } else { (times * 1e6) as u32 }
    };
    let mut keys: BTreeMap<(Mat, bool, u8, u32, bool), usize> = BTreeMap::new();
    for (k, p) in pieces.iter().enumerate() {
        for (j, (q, m)) in p.geo.q.iter().zip(&p.geo.m).enumerate() {
            let (n, own) = (keys.len(), own_at(k, j).is_some());
            keys.entry((*m, p.inside, p.half(q, *m), shrink(k, p, q, *m), own)).or_insert(n);
        }
    }
    let of_road = drawn.as_ref().map(|d| {
        for (name, bytes) in
            [("road_color", &d.color), ("road_rough_metal", &d.rough), ("road_normal", &d.normal)]
        {
            let bytes = bytes.clone();
            textures.push(SceneTexture { name: name.into(), bytes, mime: "image/jpeg" });
        }
        [3, 2, 1].map(|k| textures.len() - k)
    });
    let mut tiles: HashMap<&'static str, usize> = HashMap::new();
    // Colour, roughness and relief of each surface of true size, how wide it
    // is; the last two are the same in every colour.
    let mut faces_of: HashMap<String, [usize; 3]> = HashMap::new();
    let mut metric: Vec<f64> = vec![0.0; keys.len()];
    let mut materials: Vec<SceneMaterial> = vec![SceneMaterial::default(); keys.len()];
    let mut tiling: Vec<f64> = vec![1.0; keys.len()];
    for ((m, inside, half, small, own), at) in &keys {
        let metres = if *small == 0 { metres } else { metres / (f64::from(*small) * 1e-6) };
        let mut s = mats::base(*m);
        tint(spec, *m, &mut s)?;
        if tiled(spec, *m).is_some() {
            let (name, times, second) = skin_named(&spec.skin[m.name()])?;
            let a = [0, 1, 2].map(|k| s.base_color[k]);
            let same = format!("{name} {a:?} {second:?}");
            let wide = skins::wide(name);
            let set = match faces_of.get(&same) {
                _ if *own => of_road.unwrap_or_default(),
                Some(set) => *set,
                None => {
                    let made = skins::make(name, a, second, limit as usize)?;
                    let mut add = |what: &str, bytes: Vec<u8>| {
                        let name = format!("{name}_{what}");
                        textures.push(SceneTexture { name, bytes, mime: "image/jpeg" });
                        textures.len() - 1
                    };
                    let color = add("color", made.color);
                    let set = match faces_of.get(name) {
                        Some([_, r, n]) => [color, *r, *n],
                        None => [color, add("rough_metal", made.rough), add("normal", made.normal)],
                    };
                    faces_of.insert(name.into(), set);
                    faces_of.insert(same, set);
                    set
                }
            };
            s.base_color_texture = Some(set[0]);
            s.metal_rough_texture = Some(set[1]);
            s.normal_texture = Some(set[2]);
            s.paint = Some(a);
            s.base_color = [1.0; 4];
            (s.metallic, s.roughness, s.normal_scale) = (1.0, 1.0, 1.0);
            s.clearcoat = 0.0;
            if *inside {
                s.name = format!("{}_in", s.name);
                s.surface = "none";
                tiling[*at] = 1.0 / (wide * times);
            } else {
                // What a game throws at it stays on it; nothing scratches it
                // down to metal.
                s.surface = if s.surface == "none" { "none" } else { "rubber" };
                s.tiled = true;
                metric[*at] = 1.0 / (wide * times);
                if *own {
                    s.name = format!("{}_own", s.name);
                }
                if s.surface != "none" {
                    s.occlusion_texture = Some(0);
                    s.stain_texture = livery_at.filter(|_| !ways.none);
                }
            }
            materials[*at] = s;
            continue;
        }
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
                s.base_color_texture =
                    Some(tile("perforated_color", &|| Ok(maps::perforated()?.0))?);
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
                wide = 0.30;
            }
            // With a colour of its own a screen is dead, as in a burnt wreck.
            Mat::Screen | Mat::Avionics | Mat::Readout if spec.colors.contains_key(m.name()) => {
                s.emissive = [0.0; 3];
            }
            Mat::Screen => {
                let glow = mats::base(Mat::Glow).emissive.map(f64::from);
                s.emissive_texture = Some(tile("screens", &|| screens::picture(glow))?);
            }
            Mat::Avionics => s.emissive_texture = Some(tile("avionics", &flight::picture)?),
            Mat::Readout => s.emissive_texture = Some(tile("readout", &readout::picture)?),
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
            Mat::Deck => {
                s.base_color_texture = Some(tile("deck_color", &maps::deck)?);
                s.normal_texture = Some(tile("deck_normal", &|| {
                    maps::skin("planks").map_or(Ok(Vec::new()), |k| k.1())
                })?);
                wide = 1.2;
            }
            Mat::Foil => {
                s.normal_texture = Some(tile("foil", &maps::foil)?);
                s.normal_scale = 1.0;
                wide = 0.8;
            }
            Mat::Solar => {
                s.base_color_texture = Some(tile("solar_color", &maps::solar)?);
                wide = 0.64;
            }
            Mat::Satin | Mat::Steel => {
                s.normal_texture = Some(tile("brushed_normal", &maps::brushed)?);
                s.normal_scale = 0.25;
                wide = 0.12;
            }
            _ => {}
        }
        // A relief of its own: rivets, welded plates, rough casting.
        if let Some(name) = spec.skin.get(m.name()).filter(|_| !inside) {
            let (name, times) = name.split_once(':').unwrap_or((name, "1"));
            let times: f64 =
                times.parse().map_err(|_| format!("skin {name}: {times} is no number"))?;
            let (metres, make) = maps::skin(name)
                .ok_or_else(|| format!("there is no skin {name}; there are: {}", maps::SKINS))?;
            let name: &'static str =
                SKIN_NAMES.iter().find(|n| **n == name).copied().unwrap_or("skin");
            s.normal_texture = Some(tile(name, &make)?);
            s.normal_scale = 1.0;
            wide = metres * times.max(0.01);
        }
        let (colored, roughened) = wear::takes(*m);
        let own = if wide > 0.0 { (wide / metres) as f32 } else { 1.0 };
        if !inside
            && if ways.none { painted && matches!(m, Mat::Paint | Mat::Paint2) } else { colored }
        {
            let [r, g, b, _] = s.base_color;
            s.paint = Some([r, g, b]);
            s.base_color_texture = livery_at;
            s.base_color = [1.0; 4];
            s.base_color_uv = own;
        }
        if !inside && !ways.none && roughened {
            s.metal_rough_texture = rough_at;
            s.metal_rough_uv = own;
            s.metallic = 1.0;
            s.roughness = 1.0;
            if s.clearcoat > 0.0 {
                s.clearcoat_texture = rough_at;
            }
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
        s.double_sided = matches!(
            m,
            Mat::Glass | Mat::Canopy | Mat::Privacy | Mat::Lens | Mat::LensRed | Mat::LensAmber
        );
        if !m.lamp().is_empty() {
            let side = lamps::SIDES[usize::from(*half)];
            if *half > 0 {
                s.name = format!("{}_{side}", s.name);
            }
            let mut gives = m.lamp().to_vec();
            if let Some((c, ..)) = spec.colors.get(m.name()).and_then(|c| mats::finish(c)) {
                // As strong as before, in its own colour.
                let most = |c: &[f32; 3]| c.iter().fold(1e-6f32, |a, b| a.max(*b));
                for (_, light) in &mut gives {
                    let k = most(light) / most(&c);
                    *light = c.map(|v| v * k);
                }
                if let Some((_, light)) =
                    gives.iter().find(|g| matches!(g.0, "day" | "beam" | "tail"))
                {
                    s.emissive = light.map(|v| v / most(light));
                }
                if matches!(m, Mat::Engine | Mat::Engine2 | Mat::Window) {
                    s.base_color = mats::base(*m).base_color;
                }
            }
            s.lamp = Some(SceneLamp { side, gives });
        }
        materials[*at] = s;
    }
    let moves = (pieces.iter())
        .filter_map(|p| {
            // What goes by another part does not move by itself.
            let m = p.motion.as_ref().filter(|_| p.follow.is_none())?;
            let (node, kind, name) = (p.name.clone(), m.kind.to_string(), m.name.clone());
            Some(Move { node, kind, axis: m.axis, range: m.range, name })
        })
        .collect();
    let mut facts = Facts {
        name: spec.name.clone(),
        category: spec.category.clone(),
        views: spec.views.clone(),
        places: Vec::new(),
        waterline: spec
            .water
            .or_else(|| matches!(spec.category.as_str(), "boats" | "ships").then_some(0.0)),
        moves,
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
        let moved = |m: Mat| match spec.skin.get(m.name()).and_then(|s| s.split(':').next()) {
            Some("beam" | "log" | "bark" | "concrete_old") => f64::MAX,
            Some(s) if s.starts_with("rock_") || s.starts_with("concrete") => 0.7,
            _ => 0.0,
        };
        let sawn = g.sawn(moved);
        type Made = (SceneMesh, HashMap<(u32, u32), u32>, Vec<u16>);
        let mut parts: BTreeMap<usize, Made> = BTreeMap::new();
        for (j, (q, m)) in g.q.iter().zip(&g.m).enumerate() {
            let own = own_at(k, j);
            let sawn = if moved(*m) > 0.0 { &sawn[..] } else { &[] };
            let at = keys[&(*m, p.inside, p.half(q, *m), shrink(k, p, q, *m), own.is_some())];
            // A face with a picture of its own shares no corner.
            let alone = own.map_or(u32::MAX, |_| j as u32);
            let (mesh, names, on) = parts.entry(at).or_insert_with(|| {
                (
                    SceneMesh {
                        name: format!("{}_{}", p.name, m.name()),
                        material: at,
                        ..SceneMesh::default()
                    },
                    HashMap::new(),
                    Vec::new(),
                )
            });
            let ids = q.map(|i| {
                *names.entry((i, alone)).or_insert_with(|| {
                    let i = i as usize;
                    // Rounded a little: the file packs better.
                    let round = |x: f32, s: f32| (x * s).round() / s;
                    mesh.positions.push(g.p[i].f32().map(|c| round(c, 32768.0)));
                    let n = g.n[i].f32();
                    mesh.normals.push(n);
                    let place = &places[from][g.isl[i] as usize];
                    let mapped = place.used && !p.inside && materials[at].surface != "none";
                    let uv = if mapped { place.uv(g.uv[i]) } else { g.uv[i] };
                    mesh.uvs.push([(uv[0] * tiling[at]) as f32, (uv[1] * tiling[at]) as f32]);
                    if let Some([k, x, y]) = own {
                        let uv = g.uv[i];
                        mesh.uvs2.push([(uv[0] * k + x) as f32, (uv[1] * k + y) as f32]);
                    } else if metric[at] > 0.0 {
                        let [x, y] = sawn.get(i).copied().unwrap_or_default();
                        let uv = g.uv[i];
                        let c = [uv[0] * metric[at] + x, uv[1] * metric[at] + y];
                        mesh.uvs2.push(c.map(|c| c as f32));
                    }
                    on.extend(p.belt.as_ref().map(|b| b.link(g.isl[i])));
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
        let (meshes, on): (Vec<SceneMesh>, Vec<Vec<u16>>) =
            parts.into_values().map(|p| (p.0, p.2)).unzip();
        facts.vertices += meshes.iter().map(|m| m.positions.len()).sum::<usize>();
        let parent = p.of.as_ref().and_then(|of| pieces[..k].iter().position(|p| p.name == *of));
        // The same once more: its meshes are written once.
        let like = p.as_piece.filter(|i| *i < k && p.belt.is_none() && nodes[*i].meshes == meshes);
        let meshes = if like.is_some() { Vec::new() } else { meshes };
        let find = |name: &String| {
            (pieces.iter().position(|o| o.name == *name))
                .ok_or_else(|| format!("node {}: there is no node {name}", p.name))
        };
        let aim = |(name, at): &(String, V)| -> Result<SceneAim, String> {
            let node = find(name)?;
            Ok(SceneAim { node, at: (*at - pieces[node].at).f32() })
        };
        let follow = |(name, table): &(String, Vec<[f32; 2]>)| -> Result<SceneFollow, String> {
            Ok(SceneFollow { node: find(name)?, table: table.clone() })
        };
        nodes.push(SceneNode {
            name: p.name.clone(),
            parent,
            translation: (p.at - parent.map_or(V::default(), |i| pieces[i].at)).f32(),
            meshes,
            like,
            motion: p.motion.clone(),
            aim: p.aim.as_ref().map(aim).transpose()?,
            follow: p.follow.as_ref().map(follow).transpose()?,
            belt: p.belt.as_ref().map(|b| b.told(on)),
            on_belt: match &p.on_belt {
                Some((name, around)) => Some((find(name)?, *around as f32)),
                None => None,
            },
        });
    }
    facts.quad_share = facts.quads as f64 / f64::from(faces.max(1));
    let scene = Scene { name: spec.name.clone(), textures, materials, nodes, ..Scene::default() };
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
    let set =
        |s: &mut SceneMaterial, c: [f32; 3]| s.base_color = [c[0], c[1], c[2], s.base_color[3]];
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
        let (c, rough, metal) = mats::finish(c)
            .ok_or_else(|| format!("{c} is not a colour like #aabbcc or #aabbcc/0.4/1"))?;
        s.base_color = [c[0], c[1], c[2], s.base_color[3]];
        s.roughness = rough.unwrap_or(s.roughness);
        // Glass has no metal in it: there it is how dense its colour is.
        if s.blend {
            s.base_color[3] = metal.unwrap_or(s.base_color[3]);
        } else {
            s.metallic = metal.unwrap_or(s.metallic);
        }
        // A strip of light shines in its colour.
        if m == Mat::Glow {
            let most = c[0].max(c[1]).max(c[2]).max(1e-3);
            s.emissive = c.map(|x| x / most);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_on_a_turret_goes_far_with_it() {
        let piece = |name: &str, of: &str, free: bool| Piece {
            name: name.into(),
            of: (!of.is_empty()).then(|| of.into()),
            free,
            ..Piece::default()
        };
        let all = [
            piece("body", "", false),
            piece("hatch", "body", false),
            piece("turret", "body", true),
            piece("gun", "turret", false),
            piece("breech", "gun", false),
            piece("crane", "turret", true),
        ];
        assert_eq!(homes(&all), [None, None, Some(2), Some(2), Some(2), Some(5)]);
    }
}
