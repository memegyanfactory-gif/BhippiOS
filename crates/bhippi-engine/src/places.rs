//! What a game can use on a model: where one sits or lies, where something to
//! find may be, what gives cover, where one climbs. The models of the library
//! list them in their files.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use crate::land::close::Stands;
use crate::land::{Land, Landscape};
use crate::render::MeshRenderer;
use crate::render::math::{self, M4, V3};
use crate::world::{Entity, World};

/// One of them, in the model's own metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// `sit`, `lie`, `loot`, `cover`, `climb`.
    pub kind: String,
    pub at: V3,
    /// Which way one looks there, in degrees: 0 along +z, 90 along +x.
    pub yaw: f32,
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
pub fn of_model(path: &Path) -> Arc<Vec<Place>> {
    type Known = HashMap<PathBuf, (Option<SystemTime>, Arc<Vec<Place>>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((when, places)) = known.get(path)
        && *when == changed
    {
        return places.clone();
    }
    let places = changed.and_then(|_| read(path)).unwrap_or_default();
    let places = Arc::new(places);
    known.insert(path.into(), (changed, places.clone()));
    places
}

fn read(path: &Path) -> Option<Vec<Place>> {
    let head = bhippi_formats::head(path)?;
    let listed = head["nodes"]
        .as_array()?
        .iter()
        .find_map(|n| n["extras"]["dynamic"]["places"].as_array())?;
    let place = |p: &serde_json::Value| {
        let number = |v: &serde_json::Value| v.as_f64().map(|v| v as f32);
        let at = p["at"].as_array().filter(|a| a.len() == 3)?;
        Some(Place {
            kind: p["n"].as_str()?.into(),
            at: [number(&at[0])?, number(&at[1])?, number(&at[2])?],
            yaw: number(&p["yaw"]).unwrap_or(0.0),
        })
    };
    Some(listed.iter().filter_map(place).collect())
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
    of_model(&project.join(file)).iter().map(|p| placed(p, &m)).collect()
}

/// All within `reach` of somewhere, the nearest first: of the pieces a world
/// from a file consists of, and of entities.
pub fn near(world: &World, project: &Path, from: V3, reach: f32, kind: Option<&str>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut take = |on: &dyn Fn() -> On, places: &[Place], m: &M4| {
        for p in places.iter().filter(|p| kind.is_none_or(|k| p.kind == k)) {
            let place = placed(p, m);
            let off = math::sub(place.at, from);
            let distance = math::dot(off, off).sqrt();
            if distance <= reach {
                out.push(Found { on: on(), place, distance });
            }
        }
    };
    for (e, mesh) in world.query::<MeshRenderer>() {
        // What stands for a piece of the world is found with that.
        let Some(file) = mesh.model.as_deref().filter(|_| !world.has::<Stands>(e)) else {
            continue;
        };
        let places = of_model(&project.join(file));
        if !places.is_empty() {
            take(&|| On::Entity(e), &places, &world.world_matrix(e));
        }
    }
    let land = world.query::<Landscape>().next();
    let land = land.and_then(|(_, of)| Some((Land::load(project, &of.file).ok()?, of)));
    if let Some((land, of)) = land {
        for set in &land.sets {
            let places = of_model(&project.join(&of.pieces).join(format!("{}.glb", set.id)));
            let far = places.iter().map(|p| math::dot(p.at, p.at).sqrt()).fold(0.0, f32::max);
            for seat in set.at.iter().filter(|_| !places.is_empty()) {
                let off = math::sub(seat.at, from);
                if math::dot(off, off).sqrt() <= reach + far * seat.scale {
                    take(&|| On::Piece(set.id.clone()), &places, &seat.matrix());
                }
            }
        }
    }
    out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    out
}
