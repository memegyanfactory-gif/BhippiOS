//! The 2D physics bridge (engine plan G2.7, §11.1): the same idea as
//! [`crate::physics`] on `rapier2d` 0.36 (`enhanced-determinism`,
//! Apache-2.0). 2D entities use their `Transform`'s x and y and its
//! rotation about Z; bodies reuse the `rigid-body` component.
//!
//! - Components in scene files: [`Collider2d`] (`collider-2d`) and
//!   [`Character2d`] (`character-2d`, platformer or top-down).
//! - [`Physics2d::step`] syncs through change ticks, moves characters by
//!   their [`MoveIntent2d`], steps and writes poses back.

use std::collections::HashMap;

use rapier2d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier2d::prelude::{
    ColliderBuilder, ColliderHandle, PhysicsWorld, Pose, QueryFilter, Ray, RigidBodyBuilder,
    RigidBodyHandle, Rotation, SharedShape, Vector,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::physics::{BodyKind, RigidBody};
use crate::world::{ChangeCursor, Entity, Registry, SceneComponent, Transform, World};

/// A 2D collision shape, in the entity's local space (before its scale).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape2d {
    Box {
        half_extents: [f32; 2],
    },
    Circle {
        radius: f32,
    },
    /// Along the Y axis.
    Capsule {
        half_height: f32,
        radius: f32,
    },
}

/// The 2D collision shape and surface of a body (or a fixed shape on its own).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Collider2d {
    pub shape: Shape2d,
    #[serde(default = "half")]
    pub friction: f32,
    #[serde(default)]
    pub restitution: f32,
    #[serde(default = "one")]
    pub density: f32,
    #[serde(default)]
    pub sensor: bool,
}

fn half() -> f32 {
    0.5
}

fn one() -> f32 {
    1.0
}

impl SceneComponent for Collider2d {
    fn check(&self) -> Result<(), String> {
        let dims: Vec<f32> = match self.shape {
            Shape2d::Box { half_extents } => half_extents.to_vec(),
            Shape2d::Circle { radius } => vec![radius],
            Shape2d::Capsule { half_height, radius } => vec![half_height, radius],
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

/// How a 2D character moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CharacterMode {
    /// Side view: gravity, running left and right, jumping.
    #[default]
    Platformer,
    /// Seen from above: free movement in any direction, no gravity.
    TopDown,
}

/// A 2D character moved by its `move-intent-2d`: a platformer runner with
/// gravity and jumps, or a top-down walker.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Character2d {
    pub mode: CharacterMode,
    /// Units per second.
    pub speed: f32,
    /// Platformer: upward speed of a jump.
    pub jump_speed: f32,
    /// Platformer: steepest slope it walks up, in degrees.
    pub max_slope_degrees: f32,
}

impl Default for Character2d {
    fn default() -> Self {
        Self {
            mode: CharacterMode::Platformer,
            speed: 5.0,
            jump_speed: 8.0,
            max_slope_degrees: 45.0,
        }
    }
}

impl SceneComponent for Character2d {}

/// What a 2D character wants this step: a direction (x, y; length up to 1;
/// platformers use only x) and a jump.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MoveIntent2d {
    pub direction: [f32; 2],
    pub jump: bool,
}

impl SceneComponent for MoveIntent2d {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit2d {
    pub entity: Entity,
    pub distance: f32,
    pub normal: [f32; 2],
}

/// Lets scene files hold the 2D physics components (`rigid-body` comes
/// from [`crate::physics::register`]).
pub fn register(registry: &mut Registry) {
    registry.register::<Collider2d>("collider-2d");
    registry.register::<Character2d>("character-2d");
    registry.register::<MoveIntent2d>("move-intent-2d");
}

/// The angle about Z of a quaternion.
fn angle_of(q: [f32; 4]) -> f32 {
    2.0 * q[2].atan2(q[3])
}

fn quat_of(angle: f32) -> [f32; 4] {
    let (s, c) = (angle / 2.0).sin_cos();
    [0.0, 0.0, s, c]
}

fn pose_of(t: &Transform) -> Pose {
    Pose::from_parts(
        Vector::new(t.translation[0], t.translation[1]),
        Rotation::from_angle(angle_of(t.rotation)),
    )
}

fn shape_of(shape: Shape2d, scale: [f32; 3]) -> SharedShape {
    let s = [scale[0].abs(), scale[1].abs()];
    match shape {
        Shape2d::Box { half_extents: h } => SharedShape::cuboid(h[0] * s[0], h[1] * s[1]),
        Shape2d::Circle { radius } => SharedShape::ball(radius * s[0].max(s[1])),
        Shape2d::Capsule { half_height, radius } => {
            SharedShape::capsule_y(half_height * s[1], radius * s[0])
        }
    }
}

pub struct Physics2d {
    world: PhysicsWorld,
    bodies: HashMap<Entity, RigidBodyHandle>,
    colliders: HashMap<Entity, ColliderHandle>,
    by_collider: HashMap<ColliderHandle, Entity>,
    body_cursor: ChangeCursor,
    collider_cursor: ChangeCursor,
    character_cursor: ChangeCursor,
    fall: HashMap<Entity, f32>,
    grounded: HashMap<Entity, bool>,
}

impl Default for Physics2d {
    fn default() -> Self {
        Self::new([0.0, -20.0])
    }
}

impl Physics2d {
    pub fn new(gravity: [f32; 2]) -> Self {
        let mut world = PhysicsWorld::new();
        world.gravity = Vector::new(gravity[0], gravity[1]);
        Self {
            world,
            bodies: HashMap::new(),
            colliders: HashMap::new(),
            by_collider: HashMap::new(),
            body_cursor: ChangeCursor::default(),
            collider_cursor: ChangeCursor::default(),
            character_cursor: ChangeCursor::default(),
            fall: HashMap::new(),
            grounded: HashMap::new(),
        }
    }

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
        let Some(c) = world.get::<Collider2d>(e).copied() else { return };
        let t = world.get::<Transform>(e).copied().unwrap_or_default();
        let collider = ColliderBuilder::new(shape_of(c.shape, t.scale))
            .friction(c.friction)
            .restitution(c.restitution)
            .density(c.density)
            .sensor(c.sensor)
            .build();
        let character = world.has::<Character2d>(e);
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
                let handle =
                    self.world.colliders.insert_with_parent(collider, body, &mut self.world.bodies);
                self.colliders.insert(e, handle);
                self.by_collider.insert(handle, e);
            }
            None => {
                let mut collider = collider;
                collider.set_position(pose_of(&t));
                let handle = self.world.colliders.insert(collider);
                self.colliders.insert(e, handle);
                self.by_collider.insert(handle, e);
            }
        }
    }

    fn sync(&mut self, world: &mut World) {
        let bodies = world.read_changes::<RigidBody>(&mut self.body_cursor);
        let colliders = world.read_changes::<Collider2d>(&mut self.collider_cursor);
        let characters = world.read_changes::<Character2d>(&mut self.character_cursor);
        let mut rebuild: Vec<Entity> = Vec::new();
        for ch in [&bodies, &colliders, &characters] {
            rebuild.extend(ch.added.iter().chain(&ch.changed).chain(&ch.removed));
        }
        rebuild.sort();
        rebuild.dedup();
        for e in rebuild {
            if world.is_alive(e) && world.has::<Collider2d>(e) {
                self.build(world, e);
            } else {
                self.remove(e);
            }
        }
    }

    pub fn step(&mut self, world: &mut World, dt: f32) {
        self.sync(world);
        self.world.integration_parameters.dt = dt;
        self.move_characters(world, dt);
        self.world.step();
        let moving: Vec<(Entity, RigidBodyHandle)> =
            self.bodies.iter().map(|(e, b)| (*e, *b)).collect();
        for (e, handle) in moving {
            let Some(body) = self.world.bodies.get(handle) else { continue };
            if body.is_fixed() || (body.is_dynamic() && body.is_sleeping()) {
                continue;
            }
            let p = body.position();
            let (x, y, angle) = (p.translation.x, p.translation.y, p.rotation.angle());
            let old = world.get::<Transform>(e).copied().unwrap_or_default();
            let rotation = quat_of(angle);
            if old.translation[0] == x && old.translation[1] == y && old.rotation == rotation {
                continue;
            }
            world.insert(
                e,
                Transform { translation: [x, y, old.translation[2]], rotation, scale: old.scale },
            );
        }
        world.read_changes::<RigidBody>(&mut self.body_cursor);
    }

    fn move_characters(&mut self, world: &mut World, dt: f32) {
        let gravity = self.world.gravity.y;
        let characters: Vec<(Entity, Character2d)> =
            world.query::<Character2d>().map(|(e, c)| (e, *c)).collect();
        for (e, ch) in characters {
            let (Some(&body), Some(&col)) = (self.bodies.get(&e), self.colliders.get(&e)) else {
                continue;
            };
            let intent = world.get::<MoveIntent2d>(e).copied().unwrap_or_default();
            let [dx, dy] = intent.direction;
            let desired = match ch.mode {
                CharacterMode::TopDown => {
                    let len = (dx * dx + dy * dy).sqrt().max(1.0);
                    Vector::new(dx / len * ch.speed * dt, dy / len * ch.speed * dt)
                }
                CharacterMode::Platformer => {
                    let grounded = self.is_grounded(e);
                    let fall = self.fall.entry(e).or_insert(0.0);
                    // On the ground it moves only sideways (snapping keeps it
                    // on slopes); pushing into the floor every step cost part
                    // of the sideways move.
                    if grounded && *fall < 0.0 {
                        *fall = 0.0;
                    }
                    if grounded && intent.jump {
                        *fall = ch.jump_speed;
                    }
                    if !grounded || *fall > 0.0 {
                        *fall += gravity * dt;
                    }
                    Vector::new(dx.clamp(-1.0, 1.0) * ch.speed * dt, *fall * dt)
                }
            };
            let controller = KinematicCharacterController {
                max_slope_climb_angle: ch.max_slope_degrees.to_radians(),
                min_slope_slide_angle: ch.max_slope_degrees.to_radians(),
                autostep: (ch.mode == CharacterMode::Platformer).then_some(CharacterAutostep {
                    max_height: CharacterLength::Absolute(0.25),
                    min_width: CharacterLength::Absolute(0.1),
                    include_dynamic_bodies: false,
                }),
                snap_to_ground: (ch.mode == CharacterMode::Platformer)
                    .then_some(CharacterLength::Absolute(0.2)),
                ..Default::default()
            };
            let (Some(rb), Some(collider)) =
                (self.world.bodies.get(body), self.world.colliders.get(col))
            else {
                continue;
            };
            let pose = *rb.position();
            let shape = collider.shared_shape().clone();
            let queries = self
                .world
                .query_pipeline_with_filter(QueryFilter::default().exclude_rigid_body(body));
            let moved = controller.move_shape(dt, &queries, shape.as_ref(), &pose, desired, |_| {});
            self.grounded.insert(e, moved.grounded);
            let next = pose.translation + moved.translation;
            if let Some(rb) = self.world.bodies.get_mut(body) {
                rb.set_next_kinematic_translation(next);
            }
        }
    }

    pub fn raycast(&self, origin: [f32; 2], direction: [f32; 2], max: f32) -> Option<RayHit2d> {
        let ray = Ray::new(
            Vector::new(origin[0], origin[1]),
            Vector::new(direction[0], direction[1]).normalize(),
        );
        let (handle, hit) = self.world.cast_ray_and_get_normal(
            &ray,
            max,
            true,
            QueryFilter::default().exclude_sensors(),
        )?;
        let entity = *self.by_collider.get(&handle)?;
        Some(RayHit2d {
            entity,
            distance: hit.time_of_impact,
            normal: [hit.normal.x, hit.normal.y],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor(w: &mut World) {
        let f = w.spawn();
        w.insert(f, Transform::default());
        w.insert(
            f,
            Collider2d {
                shape: Shape2d::Box { half_extents: [50.0, 0.5] },
                friction: 0.8,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
    }

    fn character(w: &mut World, mode: CharacterMode, at: [f32; 2]) -> Entity {
        let e = w.spawn();
        w.insert(e, Transform { translation: [at[0], at[1], 0.0], ..Default::default() });
        w.insert(e, RigidBody { kind: BodyKind::Kinematic, ..Default::default() });
        w.insert(
            e,
            Collider2d {
                shape: Shape2d::Capsule { half_height: 0.4, radius: 0.3 },
                friction: 0.5,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        w.insert(e, Character2d { mode, ..Default::default() });
        e
    }

    /// B14 (part, 2D): a platformer runs, stops and jumps back to the floor.
    #[test]
    fn a_platformer_runs_stops_and_jumps() {
        let mut w = World::new();
        floor(&mut w);
        let hero = character(&mut w, CharacterMode::Platformer, [0.0, 2.0]);
        let mut p = Physics2d::default();
        let dt = 1.0 / 60.0;
        for _ in 0..60 {
            p.step(&mut w, dt);
        }
        assert!(p.is_grounded(hero));
        let y_ground = w.get::<Transform>(hero).unwrap().translation[1];
        w.insert(hero, MoveIntent2d { direction: [1.0, 0.0], jump: false });
        for _ in 0..60 {
            p.step(&mut w, dt);
        }
        let x = w.get::<Transform>(hero).unwrap().translation[0];
        assert!((x - 5.0).abs() < 0.5, "ran about 5 units: {x}");
        w.insert(hero, MoveIntent2d { direction: [0.0, 0.0], jump: true });
        p.step(&mut w, dt);
        w.insert(hero, MoveIntent2d::default());
        let mut peak = y_ground;
        for _ in 0..120 {
            p.step(&mut w, dt);
            peak = peak.max(w.get::<Transform>(hero).unwrap().translation[1]);
        }
        assert!(peak > y_ground + 1.0, "jumped: peak {peak}, ground {y_ground}");
        let y = w.get::<Transform>(hero).unwrap().translation[1];
        assert!((y - y_ground).abs() < 0.05, "back on the floor: {y} vs {y_ground}");
        let x_end = w.get::<Transform>(hero).unwrap().translation[0];
        assert!((x_end - x).abs() < 0.05, "stopped running");
    }

    /// B14 (part, 2D): a top-down character moves in any direction with no
    /// gravity, and a wall stops it.
    #[test]
    fn a_top_down_character_moves_freely_and_walls_stop_it() {
        let mut w = World::new();
        let wall = w.spawn();
        w.insert(wall, Transform { translation: [3.0, 0.0, 0.0], ..Default::default() });
        w.insert(
            wall,
            Collider2d {
                shape: Shape2d::Box { half_extents: [0.5, 10.0] },
                friction: 0.0,
                restitution: 0.0,
                density: 1.0,
                sensor: false,
            },
        );
        let hero = character(&mut w, CharacterMode::TopDown, [0.0, 0.0]);
        let mut p = Physics2d::new([0.0, 0.0]);
        let dt = 1.0 / 60.0;
        w.insert(hero, MoveIntent2d { direction: [0.0, 1.0], jump: false });
        for _ in 0..30 {
            p.step(&mut w, dt);
        }
        let t = w.get::<Transform>(hero).unwrap().translation;
        assert!((t[1] - 2.5).abs() < 0.3 && t[0].abs() < 0.05, "moved up 2.5: {t:?}");
        w.insert(hero, MoveIntent2d { direction: [1.0, 0.0], jump: false });
        for _ in 0..120 {
            p.step(&mut w, dt);
        }
        let x = w.get::<Transform>(hero).unwrap().translation[0];
        assert!(x < 2.5 && x > 2.0, "stopped by the wall at about 2.2: {x}");
        let hit = p.raycast([0.0, 0.0], [1.0, 0.0], 10.0).expect("the ray hits the wall");
        assert_eq!(hit.entity, wall);
    }
}
