//! What one stands on and bumps into in a world from a file: its ground, and
//! the shapes of its pieces.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use bhippi_formats::Model;
use rapier3d::prelude::{ColliderHandle, Pose, Rotation, SharedShape, TriMeshFlags, Vector};

use super::{KINDS, Land, Landscape};
use crate::physics::Physics3d;
use crate::render::math::{self, M4, V3};
use crate::world::World;

/// More triangles than this are not worth it for a piece: the next version
/// for farther off is near enough.
const MOST: usize = 12_000;

/// A shape and where it is.
pub type Solid = (SharedShape, Pose);

/// What of a world's file is in the physics.
#[derive(Default)]
pub struct Laid {
    /// The world it is of, with the folder of its pieces, and its ground.
    of: Option<(Arc<Land>, String)>,
    ground: Option<ColliderHandle>,
    turn: u64,
    pieces: HashSet<String>,
    /// Where each kind's middle is and how far it reaches from there.
    pub(crate) boxes: HashMap<String, [V3; 2]>,
    /// The shape of each place, by its set and its number there.
    pub(crate) seats: HashMap<(usize, usize), ColliderHandle>,
}

/// Takes out what is in there of a world.
fn lift(physics: &mut Physics3d) {
    let old = std::mem::take(&mut physics.laid);
    let mut seats: Vec<_> = old.seats.into_iter().collect();
    seats.sort_by_key(|s| s.0);
    for handle in old.ground.into_iter().chain(seats.into_iter().map(|s| s.1)) {
        physics.take(handle);
    }
}

/// Puts what the world's file has, if there is one, into its physics, and
/// later what has come since.
pub fn under(world: &World, project: &Path, physics: &mut Physics3d) {
    let Some((e, of)) = world.query::<Landscape>().next() else {
        if physics.laid.of.is_some() {
            lift(physics);
        }
        return;
    };
    let Ok(land) = Land::load(project, &of.file) else { return };
    // Another world, or its file was changed: all of it anew.
    let its = physics.laid.of.as_ref();
    if !its.is_some_and(|(l, p)| Arc::ptr_eq(l, &land) && *p == of.pieces) {
        lift(physics);
        physics.laid.of = Some((land.clone(), of.pieces.clone()));
    }
    let made = land.made(project, of);
    if physics.laid.turn == made.turn {
        return;
    }
    let first = physics.laid.turn == 0;
    physics.laid.turn = made.turn;
    let new = |id: &&str| made.has(id) && !physics.laid.pieces.contains(*id);
    let ids: HashSet<String> =
        land.sets.iter().map(|s| s.id.as_str()).filter(new).map(str::to_string).collect();
    if let Some((shape, at)) = first.then(|| ground(&land)).flatten() {
        physics.laid.ground = Some(physics.lay(e, shape, at));
    }
    let mut boxes = HashMap::new();
    for (seat, (shape, at)) in solids(project, of, &land, &ids, &mut boxes) {
        let handle = physics.lay(e, shape, at);
        physics.laid.seats.insert(seat, handle);
    }
    physics.laid.boxes.extend(boxes);
    physics.laid.pieces.extend(ids);
}

/// All pieces of these kinds that stand still.
fn solids(
    project: &Path,
    landscape: &Landscape,
    land: &Land,
    ids: &HashSet<String>,
    boxes: &mut HashMap<String, [V3; 2]>,
) -> Vec<((usize, usize), Solid)> {
    let mut out = Vec::new();
    // A piece in a few sizes at most: its trees need not have a shape each.
    let mut shapes: HashMap<(&str, i32), Option<SharedShape>> = HashMap::new();
    let mut hulls: HashMap<&str, Vec<[V3; 3]>> = HashMap::new();
    for (s, set) in land.sets.iter().enumerate().filter(|(_, s)| ids.contains(&s.id)) {
        let faces = hulls
            .entry(&set.id)
            .or_insert_with(|| faces(project, &format!("{}/{}.glb", landscape.pieces, set.id)));
        if let Some(its) = around(faces.iter().flatten().copied()) {
            boxes.entry(set.id.clone()).or_insert(its);
        }
        for (i, seat) in set.at.iter().enumerate() {
            let size = (seat.scale * 20.0).round().max(1.0) as i32;
            let shape = shapes.entry((&set.id, size)).or_insert_with(|| {
                let by = size as f32 / 20.0;
                shape(faces.iter().map(|t| t.map(|p| math::scale(p, by))))
            });
            if let Some(shape) = shape {
                let at = pose(&super::placed(seat.at, seat.yaw, 1.0));
                out.push(((s, i), (shape.clone(), at)));
            }
        }
    }
    out
}

/// A place without its scale.
pub(crate) fn pose(m: &M4) -> Pose {
    let (at, [x, y, z, w], _) = bhippi_formats::pose::decompose(m);
    Pose::from_parts(Vector::new(at[0], at[1], at[2]), Rotation::from_xyzw(x, y, z, w).normalize())
}

/// The very triangles that are drawn, but for the holes in it.
fn ground(land: &Land) -> Option<Solid> {
    let g = &land.ground;
    let hole = |p: V3| KINDS[usize::from(g.kind(p[0], p[2]))] == "none";
    let at = |i: usize, k: usize| {
        let x = (i as f32 * g.step - g.size[0] * 0.5).min(g.size[0] * 0.5);
        let z = (k as f32 * g.step - g.size[1] * 0.5).min(g.size[1] * 0.5);
        [x, g.heights[k * g.count[0] + i], z]
    };
    let squares = (0..g.count[1] - 1).flat_map(|k| (0..g.count[0] - 1).map(move |i| (i, k)));
    let faces = squares.flat_map(|(i, k)| {
        let [nw, ne, sw, se] = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| at(i + a, k + b));
        [[nw, sw, se], [nw, se, ne]]
    });
    let whole = faces.filter(|t| {
        let middle = math::scale(math::add(math::add(t[0], t[1]), t[2]), 1.0 / 3.0);
        ![t[0], t[1], t[2], middle].into_iter().all(hole)
    });
    Some((shape(whole)?, Pose::IDENTITY))
}

pub(super) fn shape(faces: impl Iterator<Item = [V3; 3]>) -> Option<SharedShape> {
    let points: Vec<Vector> = faces.flatten().map(|[x, y, z]| Vector::new(x, y, z)).collect();
    let triangles: Vec<[u32; 3]> =
        (0..points.len() as u32 / 3).map(|t| [t * 3, t * 3 + 1, t * 3 + 2]).collect();
    if triangles.is_empty() {
        return None;
    }
    // Edges between two faces that lie side by side hold nobody up.
    let flags = TriMeshFlags::MERGE_DUPLICATE_VERTICES
        | TriMeshFlags::DELETE_DEGENERATE_TRIANGLES
        | TriMeshFlags::FIX_INTERNAL_EDGES;
    SharedShape::trimesh_with_flags(points, triangles, flags).ok()
}

/// The faces of a piece that hold somebody: leaves and what else has holes
/// in its picture do not.
fn faces(project: &Path, file: &str) -> Vec<[V3; 3]> {
    let files = crate::render::versions_of(project, file);
    let mut last = Vec::new();
    for (i, file) in files.iter().enumerate().skip(1) {
        if i > 1 && *file == files[i - 1] {
            continue;
        }
        let Ok(model) = bhippi_formats::read_parts(&project.join(&**file)) else { continue };
        last = solid(&model);
        if last.len() <= MOST {
            break;
        }
    }
    last
}

fn solid(model: &Model) -> Vec<[V3; 3]> {
    let mut out = Vec::new();
    for mesh in &model.meshes {
        let holes =
            mesh.material.and_then(|m| model.materials.get(m)).is_some_and(|m| m.cutoff > 0.0);
        if holes {
            continue;
        }
        let faces = mesh.indices.as_chunks::<3>().0;
        out.extend(faces.iter().map(|t| t.map(|i| mesh.positions[i as usize])));
    }
    out
}

/// How far a piece reaches from its middle, and where that is: the size of
/// what drives about.
pub(crate) fn size(project: &Path, file: &str) -> Option<[V3; 2]> {
    let files = crate::render::versions_of(project, file);
    let model = bhippi_formats::read_parts(&project.join(&**files.last()?)).ok()?;
    around(solid(&model).into_iter().flatten())
}

/// The middle of the box around some points, and how far it reaches.
fn around(mut all: impl Iterator<Item = V3>) -> Option<[V3; 2]> {
    let first = all.next()?;
    let (lo, hi) = all.fold((first, first), |(lo, hi), p| {
        ([0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k])))
    });
    Some([math::scale(math::add(lo, hi), 0.5), math::scale(math::sub(hi, lo), 0.5)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_stands_on_the_ground_as_it_is_drawn_and_falls_through_its_holes() {
        let text = r#"{"size":[40,20],"ground":{"step":10,"cell":1,
            "heights":[0,0,0,0,0, 0,0,4,0,0, 0,0,0,0,0],
            "paint":[{"kind":"lawn"},{"kind":"none","rect":[10,-10,20,10]}]}}"#;
        let land = Land::read(text).unwrap();
        let mut world = World::default();
        let e = world.spawn();
        let mut physics = Physics3d::default();
        let (shape, at) = ground(&land).unwrap();
        physics.lay(e, shape, at);
        physics.step(&mut world, 1.0 / 60.0);
        for (x, z) in [(0.0, 0.0), (-3.0, 2.0), (5.0, -4.0), (-14.0, 7.0), (6.0, 6.0)] {
            let hit = physics.raycast([x, 20.0, z], [0.0, -1.0, 0.0], 100.0).unwrap();
            assert_eq!(hit.entity, e);
            let high = 20.0 - hit.distance;
            assert!((high - land.ground.height(x, z)).abs() < 1e-3, "{x} {z}: {high}");
        }
        assert!(physics.raycast([15.0, 20.0, 0.0], [0.0, -1.0, 0.0], 100.0).is_none());
    }

    /// Another file, the same one changed, and none at all.
    #[test]
    fn a_changed_world_is_solid_as_it_is_now() {
        let dir = std::env::temp_dir().join(format!("bhippi-changed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let flat = |file: &str, high: u32| {
            let four = format!("[{high},{high},{high},{high}]");
            let text = format!(r#"{{"size":[40,40],"ground":{{"step":40,"heights":{four}}}}}"#);
            std::fs::write(dir.join(file), text).unwrap();
        };
        flat("a.json", 1);
        flat("b.json", 3);
        let mut world = World::default();
        let e = world.spawn();
        let mut physics = Physics3d::default();
        let mut high = |world: &mut World| {
            under(world, &dir, &mut physics);
            physics.step(world, 1.0 / 60.0);
            let hit = physics.raycast([5.0, 20.0, 3.0], [0.0, -1.0, 0.0], 100.0);
            hit.map(|h| (20.0 - h.distance).round() as u32)
        };
        world.insert(e, Landscape { file: "a.json".into(), ..Default::default() });
        assert_eq!(high(&mut world), Some(1));
        world.insert(e, Landscape { file: "b.json".into(), ..Default::default() });
        assert_eq!(high(&mut world), Some(3));
        // A file's time is not finer than some milliseconds.
        std::thread::sleep(std::time::Duration::from_millis(40));
        flat("b.json", 5);
        assert_eq!(high(&mut world), Some(5));
        world.remove::<Landscape>(e);
        assert_eq!(high(&mut world), None);
        std::fs::remove_dir_all(&dir).ok();
    }
}
