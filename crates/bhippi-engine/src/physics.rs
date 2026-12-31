//! The 3D physics bridge (engine plan G2.7, §13): our components, kept in
//! step with Rapier (`rapier3d` 0.36 with `enhanced-determinism`, Apache-2.0)
//! behind this interface so the solver can be replaced.
//!
//! - Components in scene files: [`RigidBody`] (`rigid-body`), [`Collider`]
//!   (`collider`) and [`Character`] (`character`).
//! - [`Physics3d::step`] reads what changed in the world since its last step
//!   (change ticks), adds, rebuilds or removes Rapier bodies to match,
//!   moves characters by their [`MoveIntent`], steps the solver and writes
//!   each moving body's pose back to its `Transform`.
//! - [`Physics3d::raycast`] answers with the entity hit, and
//!   [`Physics3d::touches`] with what presses on one.
//!
//! Bodies use their entity's own `Transform` as their world pose, so a body
//! should be a root entity (or under parents without transforms).

use std::collections::HashMap;

use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::prelude::{
    ColliderBuilder, ColliderHandle, PhysicsWorld, Pose, QueryFilter, Ray, RigidBodyBuilder,
    RigidBodyHandle, Rotation, SharedShape, Vector,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::land::Rides;
use crate::world::{ChangeCursor, Entity, Registry, SceneComponent, Transform, World};

/// How a body moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    /// Moved by forces and collisions.
    #[default]
    Dynamic,
    /// Never moves (floors, walls).
    Fixed,
    /// Moved by the game (platforms, characters); pushes dynamic bodies.
    Kinematic,
}

/// A body in the physics world.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RigidBody {
    pub kind: BodyKind,
    /// 1 is normal gravity, 0 floats.
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    /// May rest (stop simulating) when still.
    pub can_sleep: bool,
    /// Continuous collision detection, for fast small bodies.
    pub ccd: bool,
    /// Never rotates (upright characters, crates that slide).
    pub lock_rotation: bool,
}

impl Default for RigidBody {
    fn default() -> Self {
        Self {
            kind: BodyKind::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            can_sleep: true,
            ccd: false,
            lock_rotation: false,
        }
    }
}

impl SceneComponent for RigidBody {
    fn check(&self) -> Result<(), String> {
        let v = [self.gravity_scale, self.linear_damping, self.angular_damping];
        if v.iter().any(|x| !x.is_finite())
            || self.linear_damping < 0.0
            || self.angular_damping < 0.0
        {
            return Err("gravity_scale must be finite and damping not negative".into());
        }
        Ok(())
    }
}

/// A collision shape, in the entity's local space (before its scale).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Box {
        half_extents: [f32; 3],
    },
    Sphere {
        radius: f32,
    },
    /// Along the Y axis.
    Capsule {
        half_height: f32,
        radius: f32,
    },
    /// Along the Y axis.
    Cylinder {
        half_height: f32,
        radius: f32,
    },
    /// As the entity's model is drawn (3D). What stands still is solid as it
    /// is: a house one walks through, whose doors open, a road, a rock. With
    /// a `rigid-body` it is the hull round the model.
    Model,
}

/// The collision shape and surface of a body (or a fixed shape on its own).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Collider {
    pub shape: Shape,
    #[serde(default = "half")]
    pub friction: f32,
    /// 0 no bounce, 1 full bounce.
    #[serde(default)]
    pub restitution: f32,
    #[serde(default = "one")]
    pub density: f32,
    /// Reports overlaps but never pushes (triggers).
    #[serde(default)]
    pub sensor: bool,
}

fn half() -> f32 {
    0.5
}

fn one() -> f32 {
    1.0
}

impl SceneComponent for Collider {
    fn check(&self) -> Result<(), String> {
        let dims: Vec<f32> = match self.shape {
            Shape::Box { half_extents } => half_extents.to_vec(),
            Shape::Sphere { radius } => vec![radius],
            Shape::Capsule { half_height, radius } | Shape::Cylinder { half_height, radius } => {
                vec![half_height, radius]
            }
            Shape::Model => Vec::new(),
        };
        if dims.iter().any(|d| !d.is_finite() || *d <= 0.0) {
            return Err("every size must be a positive number".into());
        }
        if !(self.friction >= 0.0 && self.restitution >= 0.0 && self.density > 0.0) {
            return Err(
                "friction and restitution must not be negative, density must be positive".into()
            );
        }
        Ok(())
    }
}

/// A walking character (with a kinematic body and a collider): moved by
/// its [`MoveIntent`], kept on the ground, climbing slopes up to a limit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Character {
    /// Metres per second.
    pub speed: f32,
    /// Steepest slope it walks up, in degrees.
    pub max_slope_degrees: f32,
    /// Highest step it climbs, in metres.
    pub step_height: f32,
    /// Upward speed of a jump, metres per second.
    pub jump_speed: f32,
}

impl Default for Character {
    fn default() -> Self {
        Self { speed: 4.0, max_slope_degrees: 45.0, step_height: 0.3, jump_speed: 5.0 }
    }
}

impl SceneComponent for Character {}

/// What a character wants to do this step (set by scripts or input): a
/// direction on the ground plane (x, z; length up to 1) and a jump.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MoveIntent {
    pub direction: [f32; 2],
    pub jump: bool,
}

impl SceneComponent for MoveIntent {}

/// A raycast hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub entity: Entity,
    pub distance: f32,
    pub normal: [f32; 3],
}

/// A place where another thing pressed on one in the last step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub other: Entity,
    /// The middle of where they touch, in the world.
    pub at: [f32; 3],
    /// The way it was pushed.
    pub normal: [f32; 3],
    /// How much faster that made it, in metres a second.
    pub push: f32,
    /// How the other one slid past it there, in metres a second.
    pub slide: [f32; 3],
}

/// Lets scene files hold the physics components.
pub fn register(registry: &mut Registry) {
    registry.register::<RigidBody>("rigid-body");
    registry.register::<Collider>("collider");
    registry.register::<Character>("character");
    registry.register::<MoveIntent>("move-intent");
}

/// None: it is as the model is, which `land::close` brings in.
fn shape_of(shape: Shape, scale: [f32; 3]) -> Option<SharedShape> {
    let s = scale.map(f32::abs);
    let round = (s[0] + s[2]) * 0.5;
    Some(match shape {
        Shape::Model => return None,
        Shape::Box { half_extents: h } => {
            SharedShape::cuboid(h[0] * s[0], h[1] * s[1], h[2] * s[2])
        }
        Shape::Sphere { radius } => SharedShape::ball(radius * s[0].max(s[1]).max(s[2])),
        Shape::Capsule { half_height, radius } => {
            SharedShape::capsule_y(half_height * s[1], radius * round)
        }
        Shape::Cylinder { half_height, radius } => {
            SharedShape::cylinder(half_height * s[1], radius * round)
        }
    })
}

fn built(c: &Collider, shape: SharedShape) -> rapier3d::prelude::Collider {
    ColliderBuilder::new(shape)
        .friction(c.friction)
        .restitution(c.restitution)
        .density(c.density)
        .sensor(c.sensor)
        .build()
}

fn pose_of(t: &Transform) -> Pose {
    let [x, y, z, w] = t.rotation;
    Pose::from_parts(
        Vector::new(t.translation[0], t.translation[1], t.translation[2]),
        Rotation::from_xyzw(x, y, z, w).normalize(),
    )
}

/// The physics world of one game.
pub struct Physics3d {
    world: PhysicsWorld,
    bodies: HashMap<Entity, RigidBodyHandle>,
    colliders: HashMap<Entity, ColliderHandle>,
    by_collider: HashMap<ColliderHandle, Entity>,
    body_cursor: ChangeCursor,
    collider_cursor: ChangeCursor,
    character_cursor: ChangeCursor,
    /// Transforms scripts move: kinematic bodies follow them.
    transform_cursor: ChangeCursor,
    /// What of a world from a file is in here already.
    pub(crate) laid: crate::land::solid::Laid,
    /// What drives about in a world from a file, by its size.
    riders: HashMap<Entity, RigidBodyHandle>,
    /// Each character's vertical speed (gravity and jumps).
    fall: HashMap<Entity, f32>,
    grounded: HashMap<Entity, bool>,
}

impl Default for Physics3d {
    fn default() -> Self {
        Self::new([0.0, -9.81, 0.0])
    }
}

impl Physics3d {
    pub fn new(gravity: [f32; 3]) -> Self {
        let mut world = PhysicsWorld::new();
        world.gravity = Vector::new(gravity[0], gravity[1], gravity[2]);
        Self {
            world,
            bodies: HashMap::new(),
            colliders: HashMap::new(),
            by_collider: HashMap::new(),
            body_cursor: ChangeCursor::default(),
            collider_cursor: ChangeCursor::default(),
            character_cursor: ChangeCursor::default(),
            transform_cursor: ChangeCursor::default(),
            laid: Default::default(),
            riders: HashMap::new(),
            fall: HashMap::new(),
            grounded: HashMap::new(),
        }
    }

    /// Puts a shape there that stays where it is until it is told otherwise:
    /// what a world from a file consists of. `of` is the entity it belongs to.
    pub(crate) fn lay(&mut self, of: Entity, shape: SharedShape, at: Pose) -> ColliderHandle {
        let mut c = ColliderBuilder::new(shape).friction(0.9).build();
        c.set_position(at);
        let handle = self.world.colliders.insert(c);
        self.by_collider.insert(handle, of);
        handle
    }

    /// The same for an entity's own collider, whose shape is its model.
    pub(crate) fn lay_own(
        &mut self,
        of: Entity,
        own: &Collider,
        shape: SharedShape,
        at: Pose,
    ) -> ColliderHandle {
        let mut c = built(own, shape);
        c.set_position(at);
        let handle = self.world.colliders.insert(c);
        self.by_collider.insert(handle, of);
        handle
    }

    /// Gives a body its shape once its model is read; false: it has none.
    pub(crate) fn fit(&mut self, e: Entity, own: &Collider, shape: &SharedShape) -> bool {
        if self.colliders.contains_key(&e) {
            return true;
        }
        let Some(&body) = self.bodies.get(&e) else { return false };
        let c = built(own, shape.clone());
        let handle = self.world.colliders.insert_with_parent(c, body, &mut self.world.bodies);
        self.colliders.insert(e, handle);
        self.by_collider.insert(handle, e);
        true
    }

    /// Moves such a shape.
    pub(crate) fn place(&mut self, handle: ColliderHandle, at: Pose) {
        if let Some(c) = self.world.colliders.get_mut(handle) {
            c.set_position(at);
        }
    }

    /// Whether such a shape is in anybody's way.
    pub(crate) fn stands(&mut self, handle: ColliderHandle, does: bool) {
        if let Some(c) = self.world.colliders.get_mut(handle) {
            c.set_enabled(does);
        }
    }

    pub(crate) fn take(&mut self, handle: ColliderHandle) {
        self.by_collider.remove(&handle);
        self.world.remove_collider(handle);
    }

    /// What drives about gets a body as large as it is.
    fn follow_riders(&mut self, world: &World) {
        let mut gone: Vec<Entity> =
            self.riders.keys().filter(|e| !world.has::<Rides>(**e)).copied().collect();
        gone.sort_unstable();
        for e in gone {
            if let Some(body) = self.riders.remove(&e) {
                self.by_collider.retain(|_, of| *of != e);
                self.world.remove_body_with_colliders(body, true);
            }
        }
        for (e, ride) in world.query::<Rides>() {
            let Some([middle, half]) = ride.size else { continue };
            let pose = pose_of(&world.get::<Transform>(e).copied().unwrap_or_default());
            if let Some(body) = self.riders.get(&e) {
                if let Some(body) = self.world.bodies.get_mut(*body) {
                    // At the end of an open way it begins again: it is put
                    // there and pushes nothing on the way.
                    if (body.position().translation - pose.translation).length() > 20.0 {
                        body.set_position(pose, true);
                    } else {
                        body.set_next_kinematic_position(pose);
                    }
                }
                continue;
            }
            let body = RigidBodyBuilder::kinematic_position_based().pose(pose);
            let body = self.world.insert_body(body.build());
            // A little less than it is: nobody bumps into the air at its corners.
            let shape = SharedShape::cuboid(half[0] * 0.94, half[1] * 0.96, half[2] * 0.97);
            let mut c = ColliderBuilder::new(shape).friction(0.6).build();
            c.set_position_wrt_parent(Pose::translation(middle[0], middle[1], middle[2]));
            let handle = self.world.colliders.insert_with_parent(c, body, &mut self.world.bodies);
            self.by_collider.insert(handle, e);
            self.riders.insert(e, body);
        }
    }

    /// Whether a character touched the ground on the last step.
    pub fn is_grounded(&self, e: Entity) -> bool {
        self.grounded.get(&e).copied().unwrap_or(false)
    }

    fn remove(&mut self, e: Entity) {
        if let Some(c) = self.colliders.remove(&e) {
            self.by_collider.remove(&c);
            self.world.remove_collider(c);
        }
        if let Some(b) = self.bodies.remove(&e) {
            self.world.remove_body_with_colliders(b, true);
        }
        self.fall.remove(&e);
        self.grounded.remove(&e);
    }

    fn build(&mut self, world: &World, e: Entity) {
        self.remove(e);
        let t = world.get::<Transform>(e).copied().unwrap_or_default();
        let collider =
            world.get::<Collider>(e).and_then(|c| Some(built(c, shape_of(c.shape, t.scale)?)));
        let character = world.has::<Character>(e);
        match world.get::<RigidBody>(e) {
            Some(rb) => {
                let builder = match (character, rb.kind) {
                    (true, _) | (false, BodyKind::Kinematic) => {
                        RigidBodyBuilder::kinematic_position_based()
                    }
                    (false, BodyKind::Fixed) => RigidBodyBuilder::fixed(),
                    (false, BodyKind::Dynamic) => RigidBodyBuilder::dynamic(),
                };
                let mut builder = builder
                    .pose(pose_of(&t))
                    .gravity_scale(rb.gravity_scale)
                    .linear_damping(rb.linear_damping)
                    .angular_damping(rb.angular_damping)
                    .can_sleep(rb.can_sleep)
                    .ccd_enabled(rb.ccd);
                if rb.lock_rotation || character {
                    builder = builder.lock_rotations();
                }
                let body = self.world.insert_body(builder.build());
                self.bodies.insert(e, body);
                if let Some(c) = collider {
                    let handle =
                        self.world.colliders.insert_with_parent(c, body, &mut self.world.bodies);
                    self.colliders.insert(e, handle);
                    self.by_collider.insert(handle, e);
                }
            }
            None => {
                // A collider on its own is fixed where its entity is.
                if let Some(mut c) = collider {
                    c.set_position(pose_of(&t));
                    let handle = self.world.colliders.insert(c);
                    self.colliders.insert(e, handle);
                    self.by_collider.insert(handle, e);
                }
            }
        }
    }

    /// Brings Rapier in line with the world's physics components.
    fn sync(&mut self, world: &mut World) {
        let bodies = world.read_changes::<RigidBody>(&mut self.body_cursor);
        let colliders = world.read_changes::<Collider>(&mut self.collider_cursor);
        let characters = world.read_changes::<Character>(&mut self.character_cursor);
        let mut rebuild: Vec<Entity> = Vec::new();
        for ch in [&bodies, &colliders] {
            rebuild.extend(ch.added.iter().chain(&ch.changed).chain(&ch.removed));
        }
        // How fast somebody walks is not what they are made of.
        rebuild.extend(characters.added.iter().chain(&characters.removed));
        rebuild.sort();
        rebuild.dedup();
        for e in rebuild {
            if world.is_alive(e) && (world.has::<RigidBody>(e) || world.has::<Collider>(e)) {
                self.build(world, e);
            } else {
                self.remove(e);
            }
        }
        // Kinematic bodies go where scripts put them, characters at once.
        let moved = world.read_changes::<Transform>(&mut self.transform_cursor);
        for e in moved.changed.iter().chain(&moved.added) {
            if world.get::<RigidBody>(*e).is_none_or(|b| b.kind != BodyKind::Kinematic) {
                continue;
            }
            let (Some(handle), Some(t)) = (self.bodies.get(e), world.get::<Transform>(*e)) else {
                continue;
            };
            let Some(rb) = self.world.bodies.get_mut(*handle) else { continue };
            if world.has::<Character>(*e) {
                // Where it walked to it is already.
                let pose = pose_of(t);
                if (rb.position().translation - pose.translation).length() > 1e-3 {
                    rb.set_position(pose, true);
                    self.fall.remove(e);
                }
            } else {
                rb.set_next_kinematic_position(pose_of(t));
            }
        }
    }

    /// One fixed step of `dt` seconds.
    pub fn step(&mut self, world: &mut World, dt: f32) {
        self.sync(world);
        self.follow_riders(world);
        self.world.integration_parameters.dt = dt;
        self.move_characters(world, dt);
        self.world.step();
        // Moving bodies write their pose back.
        let moving: Vec<(Entity, RigidBodyHandle)> =
            self.bodies.iter().map(|(e, b)| (*e, *b)).collect();
        for (e, handle) in moving {
            let Some(body) = self.world.bodies.get(handle) else { continue };
            if body.is_fixed() || (body.is_dynamic() && body.is_sleeping()) {
                continue;
            }
            let p = body.position();
            let (tr, rot) = (p.translation, p.rotation);
            if let Some(t) = world.get::<Transform>(e)
                && t.translation == [tr.x, tr.y, tr.z]
                && t.rotation == [rot.x, rot.y, rot.z, rot.w]
            {
                continue; // unchanged: no change tick
            }
            let scale = world.get::<Transform>(e).map_or([1.0; 3], |t| t.scale);
            world.insert(
                e,
                Transform {
                    translation: [tr.x, tr.y, tr.z],
                    rotation: [rot.x, rot.y, rot.z, rot.w],
                    scale,
                },
            );
        }
        // Rapier's own writes are not changes to rebuild from.
        world.read_changes::<RigidBody>(&mut self.body_cursor);
    }

    fn move_characters(&mut self, world: &mut World, dt: f32) {
        let gravity = self.world.gravity.y;
        let characters: Vec<(Entity, Character)> =
            world.query::<Character>().map(|(e, c)| (e, *c)).collect();
        for (e, ch) in characters {
            let (Some(&body), Some(&col)) = (self.bodies.get(&e), self.colliders.get(&e)) else {
                continue;
            };
            let intent = world.get::<MoveIntent>(e).copied().unwrap_or_default();
            let grounded = self.is_grounded(e);
            let fall = self.fall.entry(e).or_insert(0.0);
            if grounded && *fall < 0.0 {
                *fall = 0.0;
            }
            if grounded && intent.jump {
                *fall = ch.jump_speed;
            }
            *fall += gravity * dt;
            let [dx, dz] = intent.direction;
            let len = (dx * dx + dz * dz).sqrt().max(1.0);
            let desired =
                Vector::new(dx / len * ch.speed * dt, *fall * dt, dz / len * ch.speed * dt);
            let Some(pose) = self.world.bodies.get(body).map(|b| *b.position()) else { continue };
            let Some((next, grounded)) = self.walked(&ch, body, col, pose, desired, dt) else {
                continue;
            };
            self.grounded.insert(e, grounded);
            if let Some(rb) = self.world.bodies.get_mut(body) {
                rb.set_next_kinematic_translation(next);
            }
        }
    }

    /// Where a character gets to from a place, and whether it stands there.
    fn walked(
        &self,
        ch: &Character,
        body: RigidBodyHandle,
        collider: ColliderHandle,
        from: Pose,
        desired: Vector,
        dt: f32,
    ) -> Option<(Vector, bool)> {
        let controller = KinematicCharacterController {
            max_slope_climb_angle: ch.max_slope_degrees.to_radians(),
            min_slope_slide_angle: ch.max_slope_degrees.to_radians(),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(ch.step_height),
                min_width: CharacterLength::Absolute(0.1),
                include_dynamic_bodies: false,
            }),
            snap_to_ground: Some(CharacterLength::Absolute(0.2)),
            ..Default::default()
        };
        let shape = self.world.colliders.get(collider)?.shared_shape().clone();
        let filter = QueryFilter::default().exclude_rigid_body(body);
        let queries = self.world.query_pipeline_with_filter(filter);
        let moved = controller.move_shape(dt, &queries, shape.as_ref(), &from, desired, |_| {});
        Some((from.translation + moved.translation, moved.grounded))
    }

    /// Where a character would get to with one move from somewhere, and
    /// whether it would stand there: for who looks for a way before anybody
    /// walks it. The character itself stays where it is.
    pub fn would_walk(
        &self,
        world: &World,
        e: Entity,
        from: [f32; 3],
        way: [f32; 3],
        dt: f32,
    ) -> Option<([f32; 3], bool)> {
        let ch = world.get::<Character>(e)?;
        let (body, collider) = (*self.bodies.get(&e)?, *self.colliders.get(&e)?);
        let pose = Pose::from_translation(from.into());
        let (to, stands) = self.walked(ch, body, collider, pose, way.into(), dt)?;
        Some(([to.x, to.y, to.z], stands))
    }

    /// The first entity a ray from `origin` along `direction` hits within
    /// `max` metres (sensors ignored).
    pub fn raycast(&self, origin: [f32; 3], direction: [f32; 3], max: f32) -> Option<RayHit> {
        self.raycast_past(origin, direction, max, &|_| false)
    }

    /// `raycast` that goes through the entities `past` names.
    pub fn raycast_past(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        max: f32,
        past: &dyn Fn(Entity) -> bool,
    ) -> Option<RayHit> {
        let stops = |c: ColliderHandle, _: &_| self.by_collider.get(&c).is_none_or(|e| !past(*e));
        let ray = Ray::new(
            Vector::new(origin[0], origin[1], origin[2]),
            Vector::new(direction[0], direction[1], direction[2]).normalize(),
        );
        let (handle, hit) = self.world.cast_ray_and_get_normal(
            &ray,
            max,
            true,
            QueryFilter::default().exclude_sensors().predicate(&stops),
        )?;
        let entity = *self.by_collider.get(&handle)?;
        Some(RayHit {
            entity,
            distance: hit.time_of_impact,
            normal: [hit.normal.x, hit.normal.y, hit.normal.z],
        })
    }

    /// The corners of an entity's collider as it stands unturned, in metres.
    pub fn box_of(&self, e: Entity) -> Option<[[f32; 3]; 2]> {
        let collider = self.world.colliders.get(*self.colliders.get(&e)?)?;
        let b = collider.shape().compute_local_aabb();
        Some([b.mins, b.maxs].map(|v| [v.x, v.y, v.z]))
    }

    /// What pressed on an entity's body in the last step.
    pub fn touches(&self, e: Entity) -> Vec<Touch> {
        let body = self.bodies.get(&e).and_then(|b| self.world.bodies.get(*b));
        let (Some(&own), Some(body)) = (self.colliders.get(&e), body) else { return Vec::new() };
        let mut out = Vec::new();
        for pair in self.world.narrow_phase.contact_pairs_with(own) {
            let first = pair.collider1 == own;
            let other = if first { pair.collider2 } else { pair.collider1 };
            let (Some(&entity), Some(one), Some(rest)) = (
                self.by_collider.get(&other),
                self.world.colliders.get(pair.collider1),
                self.world.colliders.get(other),
            ) else {
                continue;
            };
            for m in pair.manifolds() {
                let (mut at, mut all) = (Vector::ZERO, 0.0);
                for p in &m.points {
                    let place = m.subshape_pos1().map_or(p.local_p1, |s| *s * p.local_p1);
                    let much = p.data.impulse.max(0.0);
                    at += (*one.position() * place) * much;
                    all += much;
                }
                if all <= 0.0 {
                    continue;
                }
                let at = at / all;
                // From the first of the two to the second.
                let normal = if first { -m.data.normal } else { m.data.normal };
                let speed = rest
                    .parent()
                    .and_then(|b| self.world.bodies.get(b))
                    .map_or(Vector::ZERO, |b| b.velocity_at_point(at));
                let past = speed - body.velocity_at_point(at);
                let slide = past - normal * past.dot(normal);
                out.push(Touch {
                    other: entity,
                    at: [at.x, at.y, at.z],
                    normal: [normal.x, normal.y, normal.z],
                    push: all / body.mass().max(1e-6),
                    slide: [slide.x, slide.y, slide.z],
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(w: &mut World) -> Entity {
        let g = w.spawn();
        w.insert(g, Transform::default());
        w.insert(
            g,
            Collider {
                shape: Shape::Box { half_extents: [20.0, 0.5, 20.0] },
                friction: 0.8,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        g
    }

    /// What drives about is in the way, and is not once a script took it out.
    #[test]
    fn a_vehicle_that_is_gone_is_in_nobodys_way() {
        let mut w = World::new();
        let car = w.spawn();
        w.insert(car, Transform::default());
        let kind = crate::land::going::Going::Rolls;
        let size = Some([[0.0, 0.7, 0.0], [0.9, 0.7, 2.0]]);
        w.insert(car, Rides { way: 0, kind, metres: 0.0, speed: 0.0, waits: 0.0, size });
        let mut p = Physics3d::default();
        let mut hit = |w: &mut World| {
            (0..2).for_each(|_| p.step(w, 1.0 / 60.0));
            p.raycast([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], 20.0).map(|h| h.entity)
        };
        assert_eq!(hit(&mut w), Some(car));
        w.despawn(car);
        assert_eq!(hit(&mut w), None);
    }

    /// B14 (part): a dropped box comes to rest on the ground within 2 s of
    /// game time, and a ray from above hits it.
    #[test]
    fn a_dropped_box_rests_and_a_ray_finds_it() {
        let mut w = World::new();
        ground(&mut w);
        let b = w.spawn();
        w.insert(b, Transform { translation: [0.0, 3.0, 0.0], ..Default::default() });
        w.insert(b, RigidBody::default());
        w.insert(
            b,
            Collider {
                shape: Shape::Box { half_extents: [0.5; 3] },
                friction: 0.8,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        let mut p = Physics3d::default();
        let dt = 1.0 / 60.0;
        let mut rest_at = None;
        let mut last_y = f32::MAX;
        for i in 0..240 {
            p.step(&mut w, dt);
            let y = w.get::<Transform>(b).unwrap().translation[1];
            if rest_at.is_none() && (y - last_y).abs() < 1e-4 && y < 1.1 {
                rest_at = Some(i);
            }
            last_y = y;
        }
        let y = w.get::<Transform>(b).unwrap().translation[1];
        assert!((y - 1.0).abs() < 0.05, "rests on the ground at y≈1, got {y}");
        let at = rest_at.expect("came to rest");
        assert!(at <= 120, "at rest after {at} steps (2 s = 120)");
        let hit = p.raycast([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], 50.0).expect("the ray hits");
        assert_eq!(hit.entity, b);
        assert!((hit.distance - 8.5).abs() < 0.05, "{}", hit.distance);
        assert!(hit.normal[1] > 0.99);
    }

    /// B14 (part): a 3D character walks, stops when the intent stops, and
    /// stays on a 20° slope instead of sliding down.
    #[test]
    fn a_character_walks_stops_and_holds_a_slope() {
        let mut w = World::new();
        ground(&mut w);
        let slope = w.spawn();
        let angle = 20f32.to_radians();
        let (s, c) = (angle / 2.0).sin_cos();
        w.insert(
            slope,
            Transform {
                translation: [10.0, 0.0, 0.0],
                rotation: [0.0, 0.0, s, c],
                ..Default::default()
            },
        );
        w.insert(
            slope,
            Collider {
                shape: Shape::Box { half_extents: [4.0, 0.5, 4.0] },
                friction: 0.8,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        let hero = w.spawn();
        w.insert(hero, Transform { translation: [0.0, 1.5, 0.0], ..Default::default() });
        w.insert(hero, RigidBody { kind: BodyKind::Kinematic, ..Default::default() });
        w.insert(
            hero,
            Collider {
                shape: Shape::Capsule { half_height: 0.5, radius: 0.3 },
                friction: 0.5,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        w.insert(hero, Character::default());
        let mut p = Physics3d::default();
        let dt = 1.0 / 60.0;
        for _ in 0..60 {
            p.step(&mut w, dt); // settle onto the ground
        }
        assert!(p.is_grounded(hero));
        let x0 = w.get::<Transform>(hero).unwrap().translation[0];
        w.insert(hero, MoveIntent { direction: [-1.0, 0.0], jump: false });
        for _ in 0..60 {
            p.step(&mut w, dt);
        }
        let x1 = w.get::<Transform>(hero).unwrap().translation[0];
        assert!((x0 - x1 - 4.0).abs() < 0.5, "walked about 4 m in 1 s: {x0} → {x1}");
        w.insert(hero, MoveIntent::default());
        for _ in 0..30 {
            p.step(&mut w, dt);
        }
        let x2 = w.get::<Transform>(hero).unwrap().translation[0];
        assert!((x2 - x1).abs() < 0.05, "stopped: {x1} → {x2}");

        // A script may say how fast at every step.
        w.insert(hero, MoveIntent { direction: [1.0, 0.0], jump: false });
        for _ in 0..60 {
            w.insert(hero, Character { speed: 2.0, ..Character::default() });
            p.step(&mut w, dt);
        }
        let x3 = w.get::<Transform>(hero).unwrap().translation[0];
        assert!((x3 - x2 - 2.0).abs() < 0.2, "walked about 2 m in 1 s: {x2} → {x3}");
        w.insert(hero, MoveIntent::default());
        w.insert(hero, Character::default());

        // Put onto the slope, then stand still on it.
        w.insert(hero, Transform { translation: [10.0, 2.5, 0.0], ..Default::default() });
        for _ in 0..90 {
            p.step(&mut w, dt);
        }
        let before = w.get::<Transform>(hero).unwrap().translation;
        for _ in 0..120 {
            p.step(&mut w, dt);
        }
        let after = w.get::<Transform>(hero).unwrap().translation;
        assert!(
            (after[0] - before[0]).abs() < 0.05 && (after[1] - before[1]).abs() < 0.05,
            "held the slope: {before:?} → {after:?}"
        );
    }

    #[test]
    fn removing_a_body_takes_it_out_of_the_world() {
        let mut w = World::new();
        ground(&mut w);
        let b = w.spawn();
        w.insert(b, Transform { translation: [0.0, 5.0, 0.0], ..Default::default() });
        w.insert(b, RigidBody::default());
        w.insert(
            b,
            Collider {
                shape: Shape::Sphere { radius: 0.5 },
                friction: 0.5,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        let mut p = Physics3d::default();
        p.step(&mut w, 1.0 / 60.0);
        assert!(p.raycast([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], 50.0).is_some_and(|h| h.entity == b));
        w.despawn(b);
        p.step(&mut w, 1.0 / 60.0);
        assert!(p.raycast([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], 50.0).is_none_or(|h| h.entity != b));
    }

    #[test]
    fn bad_physics_values_are_refused() {
        assert!(
            Collider {
                shape: Shape::Sphere { radius: -1.0 },
                friction: 0.5,
                restitution: 0.0,
                density: 1.0,
                sensor: false
            }
            .check()
            .is_err()
        );
        assert!(RigidBody { gravity_scale: f32::NAN, ..Default::default() }.check().is_err());
    }
}
