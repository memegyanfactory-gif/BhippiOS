//! The pieces of a world somebody is near: each is an entity of its own as
//! long as somebody is there, drawn as it is up close. Its doors open, one
//! walks through it and up its stairs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use bhippi_formats::Model;
use rapier3d::prelude::{ColliderHandle, Pose, Ray, SharedShape, Vector};

use super::{Land, Landscape, solid};
use crate::anim::{self, Rig, Rigs};
use crate::lamps::Lamps;
use crate::moves::{self, Moves};
use crate::physics::{Character, Physics3d};
use crate::render::math::{self, M4, V3};
use crate::render::{Camera, MeshRenderer};
use crate::world::{Entity, Name, StableId, Transform, World};

/// How near somebody is to a house when it becomes one, and to a thing with
/// doors such as a car, in metres from its walls.
const HOUSE: f32 = 16.0;
const THING: f32 = 3.0;
/// So much farther off it is one of many again.
const LEAVES: f32 = 1.4;
/// No more of them at once.
const MOST: usize = 6;
/// Steps from one look around to the next.
const LOOKS: u64 = 8;
/// Parts smaller than this stop nobody.
const STOPS: f32 = 0.35;

/// Which place of the world's file an entity stands for.
#[derive(Clone, Debug)]
pub struct Stands {
    pub set: usize,
    pub seat: usize,
    pub(crate) body: Arc<Body>,
}

/// What a kind of piece is made of, for who touches it.
#[derive(Debug)]
pub(crate) struct Body {
    rig: Arc<Rig>,
    /// It has lamps in its rooms.
    rooms: bool,
    /// What stays where it is.
    still: Option<Hard>,
    leaves: Vec<Leaf>,
}

/// A shape as the physics takes it.
#[derive(Clone)]
struct Hard(SharedShape);

impl std::fmt::Debug for Hard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0.shape_type())
    }
}

/// A part that moves as one, by the box around it.
#[derive(Debug)]
struct Leaf {
    bone: usize,
    middle: V3,
    half: V3,
}

/// The part a mesh moves with: the nearest one it hangs on.
fn moves_with(rig: &Rig, mut bone: Option<usize>) -> Option<usize> {
    while let Some(b) = bone {
        if rig.movers.iter().any(|m| m.bone() == b) {
            return Some(b);
        }
        bone = rig.bones.get(b)?.parent.filter(|p| *p < b);
    }
    None
}

impl Body {
    /// None for what has nothing one could open.
    fn of(model: &Model) -> Option<Self> {
        let rig = Rig::of(model);
        if !rig.movers.iter().any(|m| m.opens()) {
            return None;
        }
        let mut still: Vec<[V3; 3]> = Vec::new();
        let mut boxes: Vec<(usize, [V3; 2])> = Vec::new();
        for mesh in &model.meshes {
            let of = moves_with(&rig, mesh.node);
            let holes =
                mesh.material.and_then(|m| model.materials.get(m)).is_some_and(|m| m.cutoff > 0.0);
            let Some(bone) = of else {
                if !holes {
                    let faces = mesh.indices.as_chunks::<3>().0;
                    still.extend(faces.iter().map(|t| t.map(|i| mesh.positions[i as usize])));
                }
                continue;
            };
            let i = boxes.iter().position(|b| b.0 == bone).unwrap_or_else(|| {
                boxes.push((bone, [[f32::MAX; 3], [f32::MIN; 3]]));
                boxes.len() - 1
            });
            let [lo, hi] = &mut boxes[i].1;
            for p in &mesh.positions {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let leaves = boxes
            .into_iter()
            .filter(|(_, [lo, hi])| lo[0] <= hi[0])
            .map(|(bone, [lo, hi])| Leaf {
                bone,
                middle: math::scale(math::add(lo, hi), 0.5),
                half: math::scale(math::sub(hi, lo), 0.5),
            })
            .collect();
        let rooms = model.materials.iter().any(|m| m.lamp.is_some() && m.name.ends_with("_in"));
        let still = solid::shape(still.into_iter()).map(Hard);
        Some(Self { rig: Arc::new(rig), rooms, still, leaves })
    }

    /// Where each of its leaves is by now, in its own coordinates.
    fn places(&self, world: &World, e: Entity) -> Vec<M4> {
        let moved = anim::moved(&self.rig, &moves::shifts(world, e, &self.rig));
        self.leaves
            .iter()
            .map(|l| {
                let by = moved.get(l.bone).copied().flatten().unwrap_or(math::IDENTITY);
                math::mul(&by, &moved_by(l.middle))
            })
            .collect()
    }
}

/// Reads a piece when there is something on it one could open.
fn read(path: &Path) -> Option<Body> {
    // Its description says so before its points are read.
    let head = bhippi_formats::head(path)?;
    let nodes = head["nodes"].as_array()?;
    if !nodes.iter().any(|n| n["extras"]["dynamic"]["move"].is_object()) {
        return None;
    }
    Body::of(&bhippi_formats::read_parts(path).ok()?)
}

type Read = (String, Option<Arc<Body>>);

/// Reads them while the game goes on.
struct Reader {
    ask: mpsc::Sender<(String, PathBuf)>,
    got: mpsc::Receiver<Read>,
}

impl Reader {
    fn new() -> Self {
        let (ask, asked) = mpsc::channel::<(String, PathBuf)>();
        let (give, got) = mpsc::channel();
        let work = move || {
            while let Ok((id, path)) = asked.recv() {
                if give.send((id, read(&path).map(Arc::new))).is_err() {
                    return;
                }
            }
        };
        let _ = std::thread::Builder::new().name("close pieces".into()).spawn(work);
        Self { ask, got }
    }
}

/// How much larger than its own metres.
fn size_of(m: &M4) -> f32 {
    math::dot([m[0][0], m[0][1], m[0][2]], [m[0][0], m[0][1], m[0][2]]).sqrt()
}

/// A direction, not a place.
fn turned(m: &M4, v: V3) -> V3 {
    math::sub(math::point(m, v), math::point(m, [0.0; 3]))
}

fn moved_by(v: V3) -> M4 {
    let mut m = math::IDENTITY;
    m[3] = [v[0], v[1], v[2], 1.0];
    m
}

struct Here {
    entity: Entity,
    body: Arc<Body>,
    /// The simple shape it has from farther off.
    simple: Option<ColliderHandle>,
    still: Option<ColliderHandle>,
    leaves: Vec<Option<ColliderHandle>>,
    at: Vec<M4>,
    /// Which leaves are on their way: nobody is caught by one.
    swings: Vec<bool>,
}

/// The pieces that are entities by now.
#[derive(Default)]
pub struct Close {
    reader: Option<Reader>,
    known: HashMap<String, Option<Arc<Body>>>,
    asked: HashSet<String>,
    here: HashMap<(usize, usize), Here>,
    /// How doors were left.
    left: HashMap<(usize, usize), Moves>,
    steps: u64,
}

/// How far a place is from the walls of a piece that stands somewhere.
fn off(at: V3, m: &M4, [middle, half]: &[V3; 2]) -> f32 {
    let p = math::sub(math::point(&math::invert(m), at), *middle);
    let d = [0, 1, 2].map(|k| (p[k].abs() - half[k]).max(0.0));
    math::dot(d, d).sqrt()
}

impl Close {
    /// Goes by who walks about, or where the camera is. `patient` waits for
    /// what must be read, so that every run is the same.
    pub fn step(
        &mut self,
        world: &mut World,
        rigs: &mut Rigs,
        physics: &mut Physics3d,
        patient: bool,
    ) {
        let look = self.steps.is_multiple_of(LOOKS);
        self.steps += 1;
        if look {
            self.look(world, rigs, physics, patient);
        }
        for here in self.here.values_mut() {
            here.follow(world, physics);
        }
    }

    fn look(&mut self, world: &mut World, rigs: &mut Rigs, physics: &mut Physics3d, patient: bool) {
        let Some((_, of)) = world.query::<Landscape>().next().map(|(e, l)| (e, l.clone())) else {
            return;
        };
        let Ok(land) = Land::load(rigs.project(), &of.file) else { return };
        let place = |e| {
            let m = world.world_matrix(e);
            [m[3][0], m[3][1], m[3][2]]
        };
        let mut eyes: Vec<V3> = world.query::<Character>().map(|(e, _)| place(e)).collect();
        if eyes.is_empty() {
            eyes.extend(world.query::<Camera>().map(|(e, _)| place(e)).take(1));
        }
        if let Some(reader) = &self.reader {
            self.known.extend(reader.got.try_iter());
        }
        // Whose walls are near.
        let mut near: Vec<(f32, (usize, usize))> = Vec::new();
        for (s, set) in land.sets.iter().enumerate() {
            let Some(around) = physics.laid.boxes.get(&set.id).copied() else { continue };
            if self.known.get(&set.id).is_some_and(Option::is_none) {
                continue;
            }
            let [_, half] = around;
            let reach = if half[1] > 1.1 && half[0].min(half[2]) > 1.6 { HOUSE } else { THING };
            let round = math::dot(half, half).sqrt() + reach * LEAVES;
            for (i, seat) in set.at.iter().enumerate() {
                let key = (s, i);
                let far = eyes.iter().map(|eye| {
                    let d = math::sub(*eye, seat.at);
                    // Most are nowhere near.
                    if math::dot(d, d).sqrt() > round * seat.scale.max(1.0) + 30.0 {
                        return f32::MAX;
                    }
                    off(*eye, &seat.matrix(), &around)
                });
                let far = far.fold(f32::MAX, f32::min) / reach;
                let far = if self.here.contains_key(&key) { far / LEAVES } else { far };
                if far < 1.0 {
                    near.push((far, key));
                }
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.truncate(MOST);
        let gone: Vec<_> =
            self.here.keys().filter(|k| !near.iter().any(|n| n.1 == **k)).copied().collect();
        for key in gone {
            let Some(here) = self.here.remove(&key) else { continue };
            if let Some(moves) = world.get::<Moves>(here.entity).filter(|m| !m.to.is_empty()) {
                self.left.insert(key, moves.clone());
            }
            here.leave(world, physics);
        }
        for (_, key) in near {
            if self.here.contains_key(&key) {
                continue;
            }
            let id = &land.sets[key.0].id;
            let file = format!("{}/{id}.glb", of.pieces);
            let Some(known) = self.known.get(id) else {
                let path = rigs.project().join(&file);
                if patient {
                    self.known.insert(id.clone(), read(&path).map(Arc::new));
                    // It is there at the next look.
                } else if self.asked.insert(id.clone()) {
                    let reader = self.reader.get_or_insert_with(Reader::new);
                    let _ = reader.ask.send((id.clone(), path));
                }
                continue;
            };
            let Some(body) = known.clone() else { continue };
            rigs.known(&file, body.rig.clone());
            let seat = &land.sets[key.0].at[key.1];
            // The same place is the same entity each time.
            let e = world.spawn();
            let n: usize =
                land.sets[..key.0].iter().filter(|s| s.id == *id).map(|s| s.at.len()).sum();
            world.insert(e, Name(format!("{id} {}", n + key.1 + 1)));
            let (translation, rotation, _) = bhippi_formats::pose::decompose(&seat.matrix());
            world.insert(e, Transform { translation, rotation, scale: [seat.scale; 3] });
            world.insert(
                e,
                MeshRenderer { model: Some(file), paint: seat.paint, ..Default::default() },
            );
            let moves = self.left.get(&key).cloned();
            world.insert(e, moves.unwrap_or(Moves { auto: false, over: 0.8, ..Moves::default() }));
            world.insert(e, Stands { set: key.0, seat: key.1, body: body.clone() });
            self.here.insert(key, Here::new(world, physics, e, body, key));
        }
        // Somebody is at home.
        let dark = crate::day::night(world) > 0.02;
        for here in self.here.values().filter(|h| h.body.rooms) {
            if dark && !world.has::<Lamps>(here.entity) {
                let lamps = Lamps { auto: false, real_lights: false, ..Lamps::default() };
                world.insert(here.entity, lamps);
            } else if !dark {
                world.remove::<Lamps>(here.entity);
            }
        }
    }
}

impl Here {
    fn new(
        world: &World,
        physics: &mut Physics3d,
        entity: Entity,
        body: Arc<Body>,
        key: (usize, usize),
    ) -> Self {
        let m = world.world_matrix(entity);
        let by = size_of(&m);
        let still = body.still.as_ref().and_then(|s| {
            let shape = if (by - 1.0).abs() < 1e-3 {
                s.0.clone()
            } else {
                let mesh = s.0.as_trimesh()?.clone().scaled(Vector::new(by, by, by));
                SharedShape::new(mesh)
            };
            Some(physics.lay(entity, shape, solid::pose(&m)))
        });
        let leaves: Vec<Option<ColliderHandle>> = body
            .leaves
            .iter()
            .map(|l| {
                let half = math::scale(l.half, by);
                // A leaf is as thin as it is, but not thinner than one feels.
                let [x, y, z] = half.map(|v| v.max(0.01));
                let large = half.iter().filter(|v| **v * 2.0 > STOPS).count() >= 2;
                large.then(|| physics.lay(entity, SharedShape::cuboid(x, y, z), Pose::IDENTITY))
            })
            .collect();
        let simple = physics.laid.seats.get(&key).copied();
        if let Some(simple) = simple {
            physics.stands(simple, false);
        }
        let at = body.places(world, entity);
        for (leaf, at) in leaves.iter().zip(&at) {
            if let Some(leaf) = leaf {
                physics.place(*leaf, solid::pose(&math::mul(&m, at)));
            }
        }
        let swings = vec![false; at.len()];
        Self { entity, body, simple, still, leaves, at, swings }
    }

    /// Its leaves stand where they are drawn.
    fn follow(&mut self, world: &World, physics: &mut Physics3d) {
        let at = self.body.places(world, self.entity);
        if at == self.at && !self.swings.contains(&true) {
            return;
        }
        let m = world.world_matrix(self.entity);
        for (i, leaf) in self.leaves.iter().enumerate() {
            let swings = self.at[i] != at[i];
            let Some(leaf) = leaf.filter(|_| swings != self.swings[i]) else { continue };
            // It is in the way again where it comes to rest.
            physics.place(leaf, solid::pose(&math::mul(&m, &at[i])));
            physics.stands(leaf, !swings);
            self.swings[i] = swings;
        }
        self.at = at;
    }

    fn leave(self, world: &mut World, physics: &mut Physics3d) {
        for c in self.still.into_iter().chain(self.leaves.into_iter().flatten()) {
            physics.take(c);
        }
        if let Some(simple) = self.simple {
            physics.stands(simple, true);
        }
        world.despawn(self.entity);
    }
}

/// A part of something near that can be opened, as a look at it finds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: StableId,
    /// The name of its node: it alone answers to it.
    pub part: String,
    /// What it is called: "Front door".
    pub label: String,
    pub now: f32,
    pub ends: [f32; 2],
    /// Its middle, where it is by now.
    pub at: V3,
    pub distance: f32,
}

/// The middle of each part, where it is by now, by its bone.
fn middles(world: &World, e: Entity) -> HashMap<usize, V3> {
    let m = world.world_matrix(e);
    let place = |own: &M4| math::point(&math::mul(&m, own), [0.0; 3]);
    if let Some(stands) = world.get::<Stands>(e) {
        let at = stands.body.places(world, e);
        return stands.body.leaves.iter().zip(&at).map(|(l, at)| (l.bone, place(at))).collect();
    }
    // Of another model only where it turns is known.
    let Some(rig) = moves::rig(world, e) else { return HashMap::new() };
    let moved = anim::stood(&rig, &moves::shifts(world, e, &rig));
    moved.iter().map(place).enumerate().collect()
}

/// All that one could open within `reach` of somewhere, on the pieces of the
/// world one is near and on entities whose parts move; the nearest first.
pub fn near(world: &World, from: V3, reach: f32) -> Vec<Found> {
    let mut out = Vec::new();
    for (e, _) in world.query::<Moves>() {
        let Some(id) = world.stable_id(e) else { continue };
        let bones = moves::openings(world, e);
        let middles = if bones.is_empty() { HashMap::new() } else { middles(world, e) };
        for bone in bones {
            let Some(&at) = middles.get(&bone) else { continue };
            let off = math::sub(at, from);
            let distance = math::dot(off, off).sqrt();
            let part = moves::part(world, e, bone).filter(|_| distance <= reach);
            let Some((part, label, now, ends)) = part else { continue };
            out.push(Found { id, part, label, now, ends, at, distance });
        }
    }
    out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    out
}

/// The part that opens which a look from somewhere meets first, unless
/// something is before it.
pub fn at(world: &World, from: V3, way: V3, reach: f32) -> Option<Found> {
    let way = math::normalize(way);
    let mut best: Option<(f32, Option<Found>)> = None;
    for (e, stands) in world.query::<Stands>() {
        let m = world.world_matrix(e);
        let by = size_of(&m).max(1e-6);
        let ray = |to: &M4| {
            let back = math::invert(to);
            let (o, d) = (math::point(&back, from), turned(&back, way));
            Ray::new(Vector::new(o[0], o[1], o[2]), Vector::new(d[0], d[1], d[2]).normalize())
        };
        let mut meets = |far: f32, found: Option<Found>| {
            if far < best.as_ref().map_or(reach, |b| b.0) {
                best = Some((far, found));
            }
        };
        let own = ray(&m);
        if let Some(hit) =
            stands.body.still.as_ref().and_then(|s| s.0.cast_local_ray(&own, reach / by, true))
        {
            meets(hit * by, None);
        }
        for (leaf, at) in stands.body.leaves.iter().zip(stands.body.places(world, e)) {
            let [x, y, z] = leaf.half.map(|v| v.max(0.01));
            let shape = SharedShape::cuboid(x, y, z);
            let Some(hit) = shape.cast_local_ray(&ray(&math::mul(&m, &at)), reach / by, true)
            else {
                continue;
            };
            let part = moves::part(world, e, leaf.bone);
            let found = part.and_then(|(part, label, now, ends)| {
                let id = world.stable_id(e)?;
                let middle = math::point(&math::mul(&m, &at), [0.0; 3]);
                Some(Found { id, part, label, now, ends, at: middle, distance: hit * by })
            });
            // A handle or a pane before the leaf is a part of it.
            meets(hit * by - 0.02, found);
        }
    }
    best?.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{Collider, MoveIntent, RigidBody, Shape as Form};
    use bhippi_formats::glb_scene::{
        Scene, SceneMaterial, SceneMesh, SceneMotion, SceneNode, write_scene,
    };

    /// The six sides of a box.
    fn block(lo: V3, hi: V3) -> SceneMesh {
        let mut m = SceneMesh::default();
        for axis in 0..3 {
            for (end, turn) in [(lo[axis], [0, 2, 1]), (hi[axis], [0, 1, 2])] {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let at = |a: f32, b: f32| {
                    let mut p = [0.0; 3];
                    (p[axis], p[u], p[v]) = (end, a, b);
                    p
                };
                let corners =
                    [at(lo[u], lo[v]), at(hi[u], lo[v]), at(hi[u], hi[v]), at(lo[u], hi[v])];
                let mut normal = [0.0; 3];
                normal[axis] = if end == lo[axis] { -1.0 } else { 1.0 };
                let first = m.positions.len() as u32;
                m.positions.extend(corners);
                m.normals.extend([normal; 4]);
                for t in [[0, 1, 2], [0, 2, 3]] {
                    m.indices.extend(turn.map(|i: usize| first + t[i]));
                }
            }
        }
        m
    }

    /// A room, 4 m a side, with a door 1 m wide in the wall to the south and
    /// four steps behind it that lead up to a floor.
    fn house() -> Vec<u8> {
        let mut meshes = vec![
            block([-2.0, 0.0, -2.0], [2.0, 2.6, -1.8]),
            block([-2.0, 0.0, -2.0], [-1.8, 2.6, 2.0]),
            block([1.8, 0.0, -2.0], [2.0, 2.6, 2.0]),
            block([-2.0, 0.0, 1.8], [-0.5, 2.6, 2.0]),
            block([0.5, 0.0, 1.8], [2.0, 2.6, 2.0]),
            block([-0.5, 2.1, 1.8], [0.5, 2.6, 2.0]),
        ];
        for i in 0..4 {
            let i = i as f32;
            meshes.push(block([-1.8, 0.0, -1.8], [1.8, 0.18 * (i + 1.0), 0.9 - i * 0.28]));
        }
        let door = SceneNode {
            name: "front_door".into(),
            translation: [-0.5, 0.0, 1.9],
            meshes: vec![block([0.0, 0.0, -0.03], [1.0, 2.1, 0.03])],
            motion: Some(SceneMotion {
                kind: "turn",
                name: "Front door".into(),
                axis: [0.0, 1.0, 0.0],
                range: [0.0, 95.0],
                ..SceneMotion::default()
            }),
            ..SceneNode::default()
        };
        write_scene(&Scene {
            name: "house".into(),
            materials: vec![SceneMaterial::default()],
            nodes: vec![SceneNode { name: "body".into(), meshes, ..SceneNode::default() }, door],
            ..Scene::default()
        })
        .unwrap()
    }

    #[test]
    fn one_opens_the_door_and_walks_in_and_up_the_stairs() {
        let dir = std::env::temp_dir().join(format!("bhippi-close-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets/pieces")).unwrap();
        let text = r#"{"size":[200,200],"ground":{"step":50},
            "sets":[{"id":"house","at":[[10,0,0],[90,0,0]]}]}"#;
        std::fs::write(dir.join("town.json"), text).unwrap();
        std::fs::write(dir.join("assets/pieces/house.glb"), house()).unwrap();
        let mut world = World::default();
        let ground = world.spawn();
        world.insert(ground, Landscape { file: "town.json".into(), ..Landscape::default() });
        let who = world.spawn();
        let start = Transform { translation: [10.0, 0.9, 6.0], ..Transform::default() };
        world.insert(who, start);
        world.insert(
            who,
            RigidBody { kind: crate::physics::BodyKind::Kinematic, ..Default::default() },
        );
        let shape = Form::Capsule { half_height: 0.56, radius: 0.3 };
        world.insert(
            who,
            Collider { shape, friction: 0.0, restitution: 0.0, density: 1.0, sensor: false },
        );
        world.insert(who, Character { speed: 2.0, ..Character::default() });
        let mut rigs = Rigs::new(&dir);
        let (mut physics, mut close) = (Physics3d::default(), Close::default());
        let mut run = |world: &mut World, direction: [f32; 2], steps: usize| {
            world.insert(who, MoveIntent { direction, jump: false });
            for _ in 0..steps {
                solid::under(world, &dir, &mut physics);
                close.step(world, &mut rigs, &mut physics, true);
                physics.step(world, 1.0 / 60.0);
                moves::step(world, &mut rigs, 1.0 / 60.0);
            }
            world.get::<Transform>(who).unwrap().translation
        };
        run(&mut world, [0.0, 0.0], 30);
        let near: Vec<_> = world.query::<Stands>().map(|(e, s)| (e, s.seat)).collect();
        assert_eq!(near.len(), 1, "only the one that is near");
        let (house, 0) = near[0] else { panic!("the first one") };
        assert_eq!(world.get::<Name>(house).unwrap().0, "house 1");
        // The door is shut.
        let [_, _, z] = run(&mut world, [0.0, -1.0], 150);
        assert!((2.1..2.6).contains(&z), "before the door: {z}");
        let found = at(&world, [10.0, 1.5, 3.0], [0.0, 0.0, -1.0], 2.5).unwrap();
        assert_eq!((found.part.as_str(), found.label.as_str()), ("front_door", "Front door"));
        assert_eq!((found.now, found.ends), (0.0, [0.0, 95.0]));
        let all = super::near(&world, [10.0, 1.0, 3.0], 3.0);
        let [door] = &all[..] else { panic!("the door alone: {all:?}") };
        assert_eq!((door.part.as_str(), door.at), ("front_door", [10.0, 1.05, 1.9]));
        assert!((door.distance - 1.1).abs() < 0.01);
        assert!(at(&world, [10.0, 1.5, 3.0], [1.0, 0.0, -1.0], 2.5).is_none(), "that is the wall");
        moves::set(&mut world, house, &found.part, Some(95.0), Some(0.5)).unwrap();
        run(&mut world, [0.0, 0.0], 60);
        let past = at(&world, [10.0, 1.5, 3.0], [0.0, 0.0, -1.0], 2.5);
        assert!(past.is_none(), "one looks through it: {past:?}");
        let [x, y, z] = run(&mut world, [0.0, -1.0], 200);
        assert!(z < -1.0 && (x - 10.0).abs() < 0.3, "in the room: {x} {z}");
        assert!((y - 0.86 - 0.72).abs() < 0.06, "up the four steps: {}", y - 0.86);
        // Far off it is one of many again; the door stays open.
        world.insert(who, Transform { translation: [60.0, 0.9, 0.0], ..start });
        let at = run(&mut world, [0.0, 0.0], 20);
        assert_eq!(world.query::<Stands>().count(), 0, "{at:?}");
        world.insert(who, start);
        run(&mut world, [0.0, 0.0], 30);
        let (e, _) = world.query::<Stands>().next().unwrap();
        assert_eq!(moves::now(&world, e).unwrap().now["Front door"], 95.0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
