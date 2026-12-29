//! Live wear (engine plan G3.48c, `docs/vehicles/SHADING.md`): mud, dust,
//! scratches, water and dents on models whose materials say what they are
//! made of (`surface` in a material's extras).
//!
//! - [`Wear`] (`wear`) holds four levels for all of a thing and its children.
//!   [`Ground`] (`ground`) says what the ground does to what drives over it.
//! - What happens at one place is a [`Mark`]: a splash, a cloud of dust, a
//!   scratch, a dent, or a wash that takes mud and dust away. Marks are kept
//!   with the entity in its own coordinates, and `render::wear` paints them
//!   into the entity's wear map. They are not saved with a scene.
//! - [`step`] goes after the physics: hard hits dent and scratch, and ground
//!   makes muddy, dusty or clean by the way travelled.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::physics::{Physics3d, Touch};
use crate::render::math::{self, V3};
use crate::world::{Entity, Registry, SceneComponent, World};

/// How worn a thing is, with all its children. Only materials that say what
/// surface they are show it; vehicles of the library do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Wear {
    /// 0 clean, 1 as muddy as it gets. It starts where the wheels throw it.
    pub mud: f32,
    /// 0 to 1. It lies thickest on what faces up.
    pub dust: f32,
    /// 0 to 1. Edges chip first: lacquer, then primer, then bare metal.
    pub scratches: f32,
    /// 0 dry, 1 dripping: drops on paint and glass, and mud gets dark and shiny.
    pub water: f32,
    /// Dents show.
    pub dents: bool,
    /// Hard hits leave dents and scratches (for bodies the physics move).
    pub from_hits: bool,
    /// Ground with a `ground` component makes it muddy, dusty, wet or clean.
    pub from_ground: bool,
}

impl Default for Wear {
    fn default() -> Self {
        Self {
            mud: 0.0,
            dust: 0.0,
            scratches: 0.0,
            water: 0.0,
            dents: true,
            from_hits: true,
            from_ground: true,
        }
    }
}

impl Wear {
    /// Mud, dust, scratches, water.
    pub fn levels(&self) -> [f32; 4] {
        [self.mud, self.dust, self.scratches, self.water]
    }

    fn set_levels(&mut self, levels: [f32; 4]) {
        [self.mud, self.dust, self.scratches, self.water] = levels.map(|v| v.clamp(0.0, 1.0));
    }
}

impl SceneComponent for Wear {
    fn check(&self) -> Result<(), String> {
        for (name, v) in ["mud", "dust", "scratches", "water"].into_iter().zip(self.levels()) {
            if !(0.0..=1.0).contains(&v) {
                return Err(format!("{name} must be 0 to 1"));
            }
        }
        Ok(())
    }
}

/// What a ground leaves on what drives over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GroundKind {
    /// Wet mud: some 80 m make a thing muddy.
    Mud,
    /// Sand and dry dirt: some 200 m make it dusty.
    Dust,
    /// Wets it.
    Snow,
    /// Washes mud and dust off.
    Water,
    /// Leaves nothing.
    #[default]
    Clean,
}

/// What this ground does to things with `wear` that move over it. It counts
/// for its children too; it needs a collider to be found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Ground {
    pub kind: GroundKind,
}

impl SceneComponent for Ground {}

pub fn register(registry: &mut Registry) {
    registry.register::<Wear>("wear");
    registry.register::<Ground>("ground");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    /// A splash: a ragged blob with drops round it.
    Mud,
    /// A soft cloud.
    Dust,
    /// Fine lines from one place to another.
    Scratch,
    /// A round hollow.
    Dent,
    /// Takes mud and dust away.
    Wash,
}

/// Something that happened to one place of a thing, in its own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub kind: MarkKind,
    pub from: V3,
    /// Where a scratch ends; the others have it at `from`.
    pub to: V3,
    /// Of a scratch: half its width.
    pub radius: f32,
    /// 0 to 1. Of a dent: 1 is `DEEPEST`.
    pub strength: f32,
}

/// How deep a dent of strength 1 is, in metres. `DENT` in render/dents.wgsl.
pub const DEEPEST: f32 = 0.06;

/// So many marks are kept. The map they are painted into keeps all of them;
/// a renderer started later sees these.
const KEPT: usize = 256;

/// What happened to an entity with [`Wear`]. Never saved.
pub(crate) struct Marks {
    /// No two of these have the same number, so a thing made anew does not
    /// get the map of an old one.
    pub run: u64,
    /// How many there ever were.
    pub count: u64,
    /// One of them was a dent.
    pub dented: bool,
    kept: VecDeque<Mark>,
    /// Where it was at the last step, and the way since the last splash.
    last: Option<V3>,
    way: f32,
    /// Seconds until the next scratch by scraping, and until the next wash.
    rest: f32,
    /// The hits of the last steps: one blow lasts for some of them.
    blow: f32,
}

impl Marks {
    fn new() -> Self {
        static RUN: AtomicU64 = AtomicU64::new(1);
        Self {
            run: RUN.fetch_add(1, Ordering::Relaxed),
            count: 0,
            dented: false,
            kept: VecDeque::new(),
            last: None,
            way: 0.0,
            rest: 0.0,
            blow: 0.0,
        }
    }

    fn add(&mut self, mark: Mark) {
        if self.kept.len() == KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back(mark);
        self.count += 1;
        self.dented |= mark.kind == MarkKind::Dent;
    }

    /// Those made after the first `seen`, as far as they are kept, with the
    /// number each has.
    pub fn since(&self, seen: u64) -> impl Iterator<Item = (u64, &Mark)> {
        let first = self.count - self.kept.len() as u64;
        (first..).zip(&self.kept).filter(move |(n, _)| *n >= seen)
    }

    /// An even number from 0 to 1, another for each mark and `salt`.
    fn chance(&self, salt: u64) -> f32 {
        let mut v = (self.count * 31 + salt).wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        v ^= v >> 27;
        (v >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// The nearest entity with [`Wear`], from this one up: whose levels it shows.
pub fn owner(world: &World, e: Entity) -> Option<Entity> {
    std::iter::successors(Some(e), |e| world.parent(*e)).find(|e| world.has::<Wear>(*e))
}

fn marks_mut(world: &mut World, e: Entity) -> Option<&mut Marks> {
    if !world.has::<Marks>(e) {
        world.insert(e, Marks::new())?;
    }
    world.get_mut::<Marks>(e)
}

/// From the world to a thing's own coordinates, and how much smaller a metre
/// is there.
fn own_space(world: &World, e: Entity) -> (math::M4, f32) {
    let m = world.world_matrix(e);
    let long = |i: usize| {
        let axis = [m[i][0], m[i][1], m[i][2]];
        math::dot(axis, axis).sqrt()
    };
    let size = (long(0) * long(1) * long(2)).cbrt();
    (math::invert(&m), 1.0 / size.max(1e-6))
}

/// Makes a mark at a place in the world, from `from` to `to`, on the entity
/// or what it is a part of. False when neither has [`Wear`].
pub fn mark(world: &mut World, e: Entity, at: Mark) -> bool {
    let fine = at.from.iter().chain(&at.to).all(|v| v.is_finite())
        && at.radius.is_finite()
        && at.strength.is_finite();
    let Some(e) = owner(world, e).filter(|_| fine) else { return false };
    let (own, small) = own_space(world, e);
    let mark = Mark {
        from: math::point(&own, at.from),
        to: math::point(&own, at.to),
        radius: (at.radius * small).max(0.001),
        strength: at.strength.clamp(0.0, 1.0),
        ..at
    };
    match marks_mut(world, e) {
        Some(marks) => {
            marks.add(mark);
            true
        }
        None => false,
    }
}

/// Takes mud and dust off all of it, levels and marks.
pub fn wash_all(world: &mut World, e: Entity) -> bool {
    let Some(e) = owner(world, e) else { return false };
    if let Some(w) = world.get_mut::<Wear>(e) {
        w.set_levels([0.0, 0.0, w.scratches, w.water]);
    }
    if world.has::<Marks>(e)
        && let Some(marks) = marks_mut(world, e)
    {
        let all =
            Mark { kind: MarkKind::Wash, from: [0.0; 3], to: [0.0; 3], radius: 1e6, strength: 1.0 };
        marks.add(all);
    }
    true
}

/// Makes it as new: no levels, no marks, no dents.
pub fn repair(world: &mut World, e: Entity) -> bool {
    let Some(e) = owner(world, e) else { return false };
    if let Some(w) = world.get_mut::<Wear>(e) {
        w.set_levels([0.0; 4]);
    }
    world.remove::<Marks>(e);
    true
}

/// Sets the levels that are given: mud, dust, scratches, water.
pub fn set_levels(world: &mut World, e: Entity, levels: [Option<f32>; 4]) -> bool {
    let Some(w) = owner(world, e).and_then(|e| world.get_mut::<Wear>(e)) else { return false };
    let now = w.levels();
    let sane = |i: usize| levels[i].filter(|v| v.is_finite()).unwrap_or(now[i]);
    w.set_levels(std::array::from_fn(sane));
    true
}

/// The least change of speed at once that leaves a dent, in metres a second.
const DENTS_FROM: f32 = 1.5;
/// Things that slide past slower than this leave no scratch.
const SCRAPES_FROM: f32 = 0.8;

/// One step of the game: what hit each thing with [`Wear`], and what it
/// drove over.
pub fn step(world: &mut World, physics: &Physics3d, dt: f32) {
    let worn: Vec<(Entity, Wear)> = world.query::<Wear>().map(|(e, w)| (e, *w)).collect();
    for (e, wear) in worn {
        let m = world.world_matrix(e);
        let at = [m[3][0], m[3][1], m[3][2]];
        let Some(marks) = marks_mut(world, e) else { continue };
        let gone = marks.last.replace(at).map_or([0.0; 3], |last| math::sub(at, last));
        let metres = math::dot(gone, gone).sqrt();
        // Put somewhere else, not driven there.
        let metres = if metres > 120.0 * dt { 0.0 } else { metres };
        marks.rest = (marks.rest - dt).max(0.0);
        if wear.from_hits {
            hit(world, physics, e);
        }
        if wear.from_ground {
            drive(world, physics, (e, wear), at, metres, dt);
        }
    }
}

/// Dents and scratches from what touches it.
fn hit(world: &mut World, physics: &Physics3d, e: Entity) {
    let touches = physics.touches(e);
    let (own, _) = own_space(world, e);
    // The hardest blow of this step. A crash lasts some steps: what follows
    // one softer than it is the same.
    let hardest = touches.iter().max_by(|a, b| a.push.total_cmp(&b.push)).copied();
    let Some(marks) = marks_mut(world, e) else { return };
    let before = marks.blow;
    marks.blow = hardest.map_or(0.0, |t| t.push).max(before * 0.8);
    let ready = marks.rest <= 0.0;
    let mut made = Vec::new();
    if let Some(t) = hardest.filter(|t| t.push > DENTS_FROM && t.push > before * 1.25) {
        let hard = ((t.push - DENTS_FROM) / 10.0).clamp(0.0, 1.0);
        made.push(Mark {
            kind: MarkKind::Dent,
            from: t.at,
            to: t.at,
            radius: 0.14 + 0.36 * hard,
            strength: 0.25 + 0.75 * hard,
        });
        made.push(scratch(&t, 0.12 + 0.3 * hard, 0.06 + 0.14 * hard, 0.45 + 0.5 * hard));
    }
    let slides = |t: &&Touch| {
        // What it stands on does not scratch it.
        let up = math::sub(math::point(&own, math::add(t.at, t.normal)), math::point(&own, t.at));
        math::normalize(up)[1] < 0.7 && speed(t) > SCRAPES_FROM && t.push > 0.004
    };
    let most = touches.iter().filter(slides).max_by(|a, b| speed(a).total_cmp(&speed(b)));
    if made.is_empty()
        && ready
        && let Some(t) = most
    {
        let long = (speed(t) * 0.12).clamp(0.08, 0.7);
        made.push(scratch(t, long, 0.05, (0.3 + speed(t) * 0.04 + t.push).min(0.9)));
        if let Some(marks) = marks_mut(world, e) {
            marks.rest = 0.12;
        }
    }
    for m in made {
        mark(world, e, m);
    }
}

fn speed(t: &Touch) -> f32 {
    math::dot(t.slide, t.slide).sqrt()
}

/// A scratch the way things slid.
fn scratch(t: &Touch, long: f32, radius: f32, strength: f32) -> Mark {
    let way = if speed(t) > 0.05 {
        math::normalize(t.slide)
    } else {
        // Straight on: across what hit it.
        math::normalize(math::cross(t.normal, [0.3, 1.0, 0.2]))
    };
    let half = math::scale(way, long * 0.5);
    let (from, to) = (math::sub(t.at, half), math::add(t.at, half));
    Mark { kind: MarkKind::Scratch, from, to, radius, strength }
}

/// What the ground under it does.
fn drive(
    world: &mut World,
    physics: &Physics3d,
    (e, wear): (Entity, Wear),
    at: V3,
    metres: f32,
    dt: f32,
) {
    let up = math::add(at, [0.0, 0.5, 0.0]);
    let own = |x: Entity| std::iter::successors(Some(x), |x| world.parent(*x)).any(|x| x == e);
    let under = physics.raycast_past(up, [0.0, -1.0, 0.0], 2.0, &own);
    let kind = under
        .and_then(|hit| {
            std::iter::successors(Some(hit.entity), |x| world.parent(*x))
                .find_map(|x| world.get::<Ground>(x))
        })
        .map_or(GroundKind::Clean, |g| g.kind);
    let [mut mud, mut dust, scratches, mut water] = wear.levels();
    // How much of the rest `way` metres of it add.
    let share = |way: f32, all: f32| 1.0 - (-way / all).exp();
    match kind {
        GroundKind::Mud => {
            mud += (1.0 - mud) * share(metres, 80.0);
            // Fresh mud is wet.
            water += (0.55 - water).max(0.0) * share(metres, 15.0);
        }
        GroundKind::Dust => dust += (1.0 - dust) * share(metres, 200.0) * (1.0 - water),
        GroundKind::Snow => {
            water += (0.5 - water).max(0.0) * share(metres, 30.0);
            dust *= 1.0 - share(metres, 60.0);
        }
        GroundKind::Water => {
            water += (1.0 - water) * share(dt, 0.4);
            mud *= 1.0 - share(metres, 40.0);
            dust *= 1.0 - share(metres, 12.0);
        }
        GroundKind::Clean => {}
    }
    if matches!(kind, GroundKind::Dust | GroundKind::Clean) {
        water = (water - dt / 40.0).max(0.0);
    }
    let next = [mud, dust, scratches, water];
    if next != wear.levels()
        && let Some(w) = world.get_mut::<Wear>(e)
    {
        w.set_levels(next);
    }

    // Splashes low on its sides, and a wash of what is under water.
    let Some([lo, hi]) = physics.box_of(e) else { return };
    let (_, small) = own_space(world, e);
    let [lo, hi] = [lo, hi].map(|v| math::scale(v, small));
    let Some(marks) = marks_mut(world, e) else { return };
    marks.way += metres;
    let fast = metres / dt.max(1e-4);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    match kind {
        GroundKind::Mud if marks.way > 5.0 && fast > 3.0 => {
            marks.way = 0.0;
            let pick: [f32; 5] = std::array::from_fn(|i| marks.chance(i as u64));
            let place = [
                if pick[0] < 0.5 { lo[0] } else { hi[0] },
                mix(lo[1], hi[1], 0.12 + 0.4 * pick[1] * pick[1]),
                mix(lo[2], hi[2], 0.04 + 0.92 * pick[2]),
            ];
            marks.add(Mark {
                kind: MarkKind::Mud,
                from: place,
                to: place,
                radius: (0.10 + 0.22 * pick[3]) * small,
                strength: 0.55 + 0.45 * pick[4],
            });
        }
        GroundKind::Water if marks.way > 2.0 && marks.count > 0 => {
            marks.way = 0.0;
            let low = [mix(lo[0], hi[0], 0.5), lo[1], mix(lo[2], hi[2], 0.5)];
            let across = math::sub(hi, lo);
            marks.add(Mark {
                kind: MarkKind::Wash,
                from: low,
                to: low,
                radius: math::dot(across, across).sqrt() * 0.75,
                strength: 0.25,
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{BodyKind, Collider, RigidBody, Shape};
    use crate::world::Transform;

    fn at(x: f32, y: f32, z: f32) -> Transform {
        Transform { translation: [x, y, z], ..Default::default() }
    }

    fn block(half: [f32; 3]) -> Collider {
        Collider {
            shape: Shape::Box { half_extents: half },
            friction: 0.3,
            restitution: 0.0,
            density: 1.0,
            sensor: false,
        }
    }

    /// A car as a box on wide ground of one kind.
    fn drive_on(kind: GroundKind) -> (World, Entity, Physics3d) {
        let mut w = World::new();
        let ground = w.spawn();
        w.insert(ground, at(0.0, -0.5, 0.0));
        w.insert(ground, block([400.0, 0.5, 400.0]));
        w.insert(ground, Ground { kind });
        let car = w.spawn();
        w.insert(car, at(0.0, 0.7, 0.0));
        w.insert(car, RigidBody { kind: BodyKind::Kinematic, ..Default::default() });
        w.insert(car, block([0.9, 0.6, 2.2]));
        w.insert(car, Wear::default());
        (w, car, Physics3d::default())
    }

    /// `metres` at 20 m a second.
    fn go(w: &mut World, car: Entity, p: &mut Physics3d, metres: f32) {
        let step = 20.0 / 60.0;
        for _ in 0..(metres / step) as usize {
            if let Some(t) = w.get_mut::<Transform>(car) {
                t.translation[2] += step;
            }
            p.step(w, 1.0 / 60.0);
            super::step(w, p, 1.0 / 60.0);
        }
    }

    #[test]
    fn ground_makes_muddy_and_water_washes() {
        let (mut w, car, mut p) = drive_on(GroundKind::Mud);
        go(&mut w, car, &mut p, 80.0);
        let muddy = *w.get::<Wear>(car).unwrap();
        assert!((0.55..0.7).contains(&muddy.mud), "80 m make it muddy: {}", muddy.mud);
        assert!(muddy.water > 0.4 && muddy.dust == 0.0, "fresh mud is wet: {muddy:?}");
        let splashes = w.get::<Marks>(car).unwrap().since(0).count();
        assert!((8..=16).contains(&splashes), "splashes on the way: {splashes}");
        assert!(
            w.get::<Marks>(car)
                .unwrap()
                .since(0)
                .all(|(_, m)| m.from[0].abs() == 0.9 && m.from[1] < 0.0 && m.from[2].abs() < 2.2),
            "low on its sides"
        );
        // Into a river.
        let ground = w.query::<Ground>().next().unwrap().0;
        w.insert(ground, Ground { kind: GroundKind::Water });
        go(&mut w, car, &mut p, 80.0);
        let washed = *w.get::<Wear>(car).unwrap();
        assert!(washed.mud < 0.12 && washed.water > 0.95, "washed: {washed:?}");
        assert!(
            w.get::<Marks>(car).unwrap().since(0).any(|(_, m)| m.kind == MarkKind::Wash),
            "the splashes go too"
        );
        // And dry again on a road.
        w.insert(ground, Ground { kind: GroundKind::Clean });
        go(&mut w, car, &mut p, 400.0);
        let dry = *w.get::<Wear>(car).unwrap();
        assert!(dry.water < washed.water - 0.4 && dry.mud == washed.mud, "{dry:?}");
    }

    #[test]
    fn standing_still_or_being_moved_adds_nothing() {
        let (mut w, car, mut p) = drive_on(GroundKind::Dust);
        for i in 0..60 {
            if i == 30 {
                w.get_mut::<Transform>(car).unwrap().translation[0] = 50.0;
            }
            p.step(&mut w, 1.0 / 60.0);
            step(&mut w, &p, 1.0 / 60.0);
        }
        assert_eq!(w.get::<Wear>(car).unwrap().levels(), [0.0; 4]);
        go(&mut w, car, &mut p, 200.0);
        let dusty = w.get::<Wear>(car).unwrap().dust;
        assert!((0.55..0.7).contains(&dusty), "{dusty}");
    }

    #[test]
    fn a_crash_leaves_one_dent_where_it_was() {
        let mut w = World::new();
        let wall = w.spawn();
        w.insert(wall, at(0.0, 2.0, 10.0));
        w.insert(wall, block([5.0, 5.0, 0.5]));
        // The world's pull is towards the wall: 7 m make 12 m a second. One
        // of the two is told to keep its shape.
        let mut car = |x: f32, from_hits: bool| {
            let car = w.spawn();
            w.insert(car, at(x, 0.7, 0.0));
            w.insert(car, RigidBody::default());
            w.insert(car, block([0.9, 0.6, 2.2]));
            w.insert(car, Wear { from_hits, ..Default::default() });
            car
        };
        let (car, calm) = (car(0.0, true), car(3.0, false));
        let mut p = Physics3d::new([0.0, 0.0, 9.81]);
        for _ in 0..150 {
            p.step(&mut w, 1.0 / 60.0);
            step(&mut w, &p, 1.0 / 60.0);
        }
        let marks = w.get::<Marks>(car).unwrap();
        let dents: Vec<Mark> =
            marks.since(0).map(|(_, m)| *m).filter(|m| m.kind == MarkKind::Dent).collect();
        assert_eq!(dents.len(), 1, "{dents:?}");
        let d = dents[0];
        assert!((d.from[2] - 2.2).abs() < 0.1, "at its front: {:?}", d.from);
        assert!(d.strength > 0.8 && d.radius > 0.35, "hard: {d:?}");
        assert!(marks.dented && marks.since(0).any(|(_, m)| m.kind == MarkKind::Scratch));
        assert_eq!(w.get::<Marks>(calm).unwrap().count, 0);
    }

    #[test]
    fn marks_are_kept_in_its_own_place_and_size() {
        let mut w = World::new();
        let car = w.spawn();
        w.insert(car, Transform { scale: [2.0; 3], ..at(10.0, 0.0, 0.0) });
        let wheel = w.spawn();
        w.set_parent(wheel, Some(car), None).unwrap();
        let place = [12.0, 1.0, 0.0];
        let splash =
            Mark { kind: MarkKind::Mud, from: place, to: place, radius: 0.5, strength: 3.0 };
        assert!(!mark(&mut w, car, splash), "nothing to mark without wear");
        w.insert(car, Wear::default());
        assert!(mark(&mut w, wheel, splash), "a part marks the whole");
        assert!(!mark(&mut w, car, Mark { radius: f32::NAN, ..splash }));
        let marks = w.get::<Marks>(car).unwrap();
        let (_, m) = marks.since(0).next().unwrap();
        assert_eq!((m.from, m.radius, m.strength), ([1.0, 0.5, 0.0], 0.25, 1.0));
        // Only so many are kept, with their numbers.
        for _ in 0..KEPT {
            mark(&mut w, car, splash);
        }
        let marks = w.get::<Marks>(car).unwrap();
        assert_eq!((marks.count, marks.since(0).count()), (KEPT as u64 + 1, KEPT));
        assert_eq!(marks.since(0).next().unwrap().0, 1);
        assert_eq!(marks.since(KEPT as u64).count(), 1);
        let run = marks.run;
        // Levels: only what is given changes, and washing leaves scratches.
        assert!(set_levels(&mut w, wheel, [Some(0.5), Some(7.0), Some(0.3), None]));
        assert_eq!(w.get::<Wear>(car).unwrap().levels(), [0.5, 1.0, 0.3, 0.0]);
        assert!(wash_all(&mut w, car));
        assert_eq!(w.get::<Wear>(car).unwrap().levels(), [0.0, 0.0, 0.3, 0.0]);
        assert_eq!(w.get::<Marks>(car).unwrap().run, run);
        assert!(repair(&mut w, car));
        assert_eq!(w.get::<Wear>(car).unwrap().levels(), [0.0; 4]);
        mark(&mut w, car, splash);
        assert_ne!(w.get::<Marks>(car).unwrap().run, run, "a new map");
    }

    #[test]
    fn levels_out_of_range_are_refused() {
        assert!(Wear::default().check().is_ok());
        for bad in [-0.1, 1.1, f32::NAN] {
            assert_eq!(
                Wear { dust: bad, ..Default::default() }.check(),
                Err("dust must be 0 to 1".into())
            );
        }
    }
}
