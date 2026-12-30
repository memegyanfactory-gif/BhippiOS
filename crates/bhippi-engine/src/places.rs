//! What a game can use on a model: where one sits or lies, where something to
//! find may be, what gives cover, where one climbs, and what opens. The
//! models of the library list them in their files.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use crate::land::close::Stands;
use crate::land::{Land, Landscape};
use crate::render::MeshRenderer;
use crate::render::math::{self, M4, V3};
use crate::world::{Entity, Transform, World};
use serde_json::Value;

/// One of them, in the model's own metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// `sit`, `lie`, `loot`, `cover`, `climb`.
    pub kind: String,
    pub at: V3,
    /// Which way one looks there, in degrees: 0 along +z, 90 along +x.
    pub yaw: f32,
}

/// A door, a window, a drawer: a part of a model that opens.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    /// Its node: it alone answers to that name (`engine.moves.set`).
    pub part: String,
    /// What it is called: "Front door".
    pub label: String,
    /// Where it turns, or its corner.
    pub at: V3,
    /// How far it goes, in degrees or metres; 0 is as it is built.
    pub ends: [f32; 2],
}

/// What a model's file says a game can use.
#[derive(Debug, Default)]
pub struct Usable {
    pub places: Vec<Place>,
    pub opens: Vec<Opening>,
}

/// One that is somewhere in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// What it is on: an entity, or a piece of the world by its name.
    pub on: On,
    pub place: Place,
    pub distance: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum On {
    Entity(Entity),
    Piece(String),
}

/// What a model's file lists, read once until the file changes. Only its
/// description is read, so this is quick for a large one too.
pub fn of_model(path: &Path) -> Arc<Usable> {
    type Known = HashMap<PathBuf, (Option<SystemTime>, Arc<Usable>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((when, usable)) = known.get(path)
        && *when == changed
    {
        return usable.clone();
    }
    let usable = Arc::new(changed.and_then(|_| read(path)).unwrap_or_default());
    known.insert(path.into(), (changed, usable.clone()));
    usable
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|v| v as f32)
}

fn numbers<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let all: Option<Vec<f32>> = v.as_array()?.iter().map(number).collect();
    all?.try_into().ok()
}

fn read(path: &Path) -> Option<Usable> {
    let head = bhippi_formats::head(path)?;
    let nodes = head["nodes"].as_array()?;
    let place = |p: &Value| {
        let yaw = number(&p["yaw"]).unwrap_or(0.0);
        Some(Place { kind: p["n"].as_str()?.into(), at: numbers(&p["at"])?, yaw })
    };
    let listed = nodes.iter().find_map(|n| n["extras"]["dynamic"]["places"].as_array());
    let places = listed.into_iter().flatten().filter_map(place).collect();
    let mut above: Vec<Option<usize>> = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            if let Some(slot) = c.as_u64().and_then(|c| above.get_mut(c as usize)) {
                *slot = Some(i);
            }
        }
    }
    let opening = |(i, n): (usize, &Value)| {
        let of = &n["extras"]["dynamic"]["move"];
        // What goes by the wheels or by another part is opened by nobody.
        let alone = of["by"].is_null() && of["follow"].is_null();
        let ends = numbers::<2>(&of["range"]).filter(|[lo, hi]| lo < hi)?;
        let goes = match of["kind"].as_str()? {
            "turn" => ends[1] - ends[0] < 359.9,
            kind => kind == "slide",
        };
        if !alone || !goes {
            return None;
        }
        let (mut at, mut up) = ([0.0; 3], Some(i));
        for _ in 0..nodes.len() {
            let Some(n) = up else { break };
            at = math::point(&own(&nodes[n]), at);
            up = above[n];
        }
        let label = of["name"].as_str()?.into();
        Some(Opening { part: n["name"].as_str()?.into(), label, at, ends })
    };
    let opens = nodes.iter().enumerate().filter_map(opening).collect();
    Some(Usable { places, opens })
}

/// Where a node stands on the one above it.
fn own(node: &Value) -> M4 {
    if let Some(all) = numbers::<16>(&node["matrix"]) {
        return std::array::from_fn(|c| std::array::from_fn(|r| all[c * 4 + r]));
    }
    let translation = numbers(&node["translation"]).unwrap_or_default();
    let rotation = numbers(&node["rotation"]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let scale = numbers(&node["scale"]).unwrap_or([1.0; 3]);
    Transform { translation, rotation, scale }.matrix()
}

/// Where it is when its model stands like this.
fn placed(place: &Place, m: &M4) -> Place {
    let (sin, cos) = place.yaw.to_radians().sin_cos();
    let at = math::point(m, place.at);
    let ahead = math::sub(math::point(m, math::add(place.at, [sin, 0.0, cos])), at);
    let yaw = ahead[0].atan2(ahead[2]).to_degrees();
    Place { kind: place.kind.clone(), at, yaw }
}

/// Those of an entity's model, in the world.
pub fn on(world: &World, project: &Path, e: Entity) -> Vec<Place> {
    let file = world.get::<MeshRenderer>(e).and_then(|m| m.model.as_deref());
    let Some(file) = file else { return Vec::new() };
    let m = world.world_matrix(e);
    of_model(&project.join(file)).places.iter().map(|p| placed(p, &m)).collect()
}

/// Every model there is that says what one can use on it: what it is, what it
/// says, and how it stands.
fn each(
    world: &World,
    project: &Path,
    from: V3,
    reach: f32,
    take: &mut dyn FnMut(On, &Usable, &M4),
) {
    for (e, mesh) in world.query::<MeshRenderer>() {
        // What stands for a piece of the world is found with that.
        let Some(file) = mesh.model.as_deref().filter(|_| !world.has::<Stands>(e)) else {
            continue;
        };
        let usable = of_model(&project.join(file));
        if !usable.is_empty() {
            take(On::Entity(e), &usable, &world.world_matrix(e));
        }
    }
    let land = world.query::<Landscape>().next();
    let land = land.and_then(|(_, of)| Some((Land::load(project, &of.file).ok()?, of)));
    if let Some((land, of)) = land {
        for set in &land.sets {
            let usable = of_model(&project.join(&of.pieces).join(format!("{}.glb", set.id)));
            let far = usable.reaches();
            for seat in set.at.iter().filter(|_| !usable.is_empty()) {
                if distance(seat.at, from) <= reach + far * seat.scale {
                    take(On::Piece(set.id.clone()), &usable, &seat.matrix());
                }
            }
        }
    }
}

impl Usable {
    fn is_empty(&self) -> bool {
        self.places.is_empty() && self.opens.is_empty()
    }

    /// How far from its middle the last of it is.
    fn reaches(&self) -> f32 {
        let all = self.places.iter().map(|p| p.at).chain(self.opens.iter().map(|o| o.at));
        all.map(|at| math::dot(at, at).sqrt()).fold(0.0, f32::max)
    }
}

fn distance(a: V3, b: V3) -> f32 {
    let off = math::sub(a, b);
    math::dot(off, off).sqrt()
}

/// All places within `reach` of somewhere, the nearest first: of the pieces a
/// world from a file consists of, and of entities.
pub fn near(world: &World, project: &Path, from: V3, reach: f32, kind: Option<&str>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    each(world, project, from, reach, &mut |on, usable, m| {
        for p in usable.places.iter().filter(|p| kind.is_none_or(|k| p.kind == k)) {
            let place = placed(p, m);
            let distance = distance(place.at, from);
            if distance <= reach {
                out.push(Found { on: on.clone(), place, distance });
            }
        }
    });
    out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    out
}

/// All that opens within `reach` of somewhere, as it stands when it is shut,
/// also where no game runs; the nearest first.
pub fn opens(world: &World, project: &Path, from: V3, reach: f32) -> Vec<(On, Opening)> {
    let mut out: Vec<(f32, On, Opening)> = Vec::new();
    each(world, project, from, reach, &mut |on, usable, m| {
        for o in &usable.opens {
            let at = math::point(m, o.at);
            let far = distance(at, from);
            if far <= reach {
                out.push((far, on.clone(), Opening { at, ..o.clone() }));
            }
        }
    });
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, on, o)| (on, o)).collect()
}
