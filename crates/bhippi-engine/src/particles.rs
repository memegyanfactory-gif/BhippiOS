//! CPU particles with presets (engine plan G2.13).
//!
//! An [`Emitter`] ("emitter") component spawns particles at its entity:
//! a rate and/or bursts, a lifetime, a spawn shape, a start speed and
//! spread, gravity, drag, and colour and size over life. [`Particles`]
//! simulates every emitter on the CPU with the game's seeded random
//! numbers, so the same seed gives the same particles (B5). The renderer
//! draws [`Particles::draw_list`] as camera-facing quads.
//!
//! [`Preset`]s give good starting values: fire, smoke, sparks, rain, snow,
//! dust, magic, explosion.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::sim::Rng;
use crate::world::{Entity, Registry, SceneComponent, World};

/// Where new particles appear, around the emitter.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpawnShape {
    Point,
    Sphere {
        radius: f32,
    },
    Box {
        half_extents: [f32; 3],
    },
    /// A flat disc facing up (Y), e.g. a campfire base.
    Disc {
        radius: f32,
    },
}

/// A named starting point; values set on the emitter override it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Fire,
    Smoke,
    Sparks,
    Rain,
    Snow,
    Dust,
    Magic,
    Explosion,
}

/// Emits particles from its entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Emitter {
    /// Particles per second while playing.
    pub rate: f32,
    /// Particles released at once when the emitter starts (explosions).
    pub burst: u32,
    /// Keeps emitting; otherwise stops after `duration` seconds.
    pub looping: bool,
    pub duration: f32,
    /// Seconds each particle lives, as [shortest, longest].
    pub lifetime: [f32; 2],
    pub shape: SpawnShape,
    /// Start direction (normalised by the engine) and speed range.
    pub direction: [f32; 3],
    pub speed: [f32; 2],
    /// Degrees of random spread around `direction` (180 = every way).
    pub spread: f32,
    /// Acceleration in m/s² (gravity is [0, -9.81, 0]).
    pub gravity: [f32; 3],
    /// Slowing per second (0 = none).
    pub drag: f32,
    /// Size in metres at birth and at death.
    pub size: [f32; 2],
    /// RGBA 0–1 at birth and at death (alpha fades with it).
    pub color_start: [f32; 4],
    pub color_end: [f32; 4],
    /// Most particles alive at once from this emitter.
    pub max_particles: u32,
    /// Particles stay where they were born when the emitter moves.
    pub world_space: bool,
    /// Draw additively (fire, sparks, magic) instead of blended (smoke).
    pub additive: bool,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            rate: 20.0,
            burst: 0,
            looping: true,
            duration: 1.0,
            lifetime: [1.0, 1.5],
            shape: SpawnShape::Point,
            direction: [0.0, 1.0, 0.0],
            speed: [1.0, 2.0],
            spread: 15.0,
            gravity: [0.0; 3],
            drag: 0.0,
            size: [0.2, 0.1],
            color_start: [1.0, 1.0, 1.0, 1.0],
            color_end: [1.0, 1.0, 1.0, 0.0],
            max_particles: 1000,
            world_space: true,
            additive: false,
        }
    }
}

impl Emitter {
    /// The preset's values.
    pub fn preset(p: Preset) -> Self {
        let d = Self::default();
        match p {
            Preset::Fire => Self {
                rate: 60.0,
                lifetime: [0.5, 1.0],
                shape: SpawnShape::Disc { radius: 0.3 },
                speed: [0.8, 1.6],
                spread: 10.0,
                size: [0.35, 0.05],
                color_start: [1.0, 0.75, 0.2, 1.0],
                color_end: [0.9, 0.1, 0.0, 0.0],
                additive: true,
                ..d
            },
            Preset::Smoke => Self {
                rate: 12.0,
                lifetime: [2.5, 4.0],
                shape: SpawnShape::Disc { radius: 0.2 },
                speed: [0.4, 0.8],
                spread: 20.0,
                drag: 0.3,
                size: [0.3, 1.4],
                color_start: [0.35, 0.35, 0.35, 0.6],
                color_end: [0.5, 0.5, 0.5, 0.0],
                ..d
            },
            Preset::Sparks => Self {
                rate: 40.0,
                lifetime: [0.3, 0.8],
                speed: [3.0, 6.0],
                spread: 45.0,
                gravity: [0.0, -9.81, 0.0],
                size: [0.05, 0.02],
                color_start: [1.0, 0.9, 0.5, 1.0],
                color_end: [1.0, 0.4, 0.0, 0.0],
                additive: true,
                ..d
            },
            Preset::Rain => Self {
                rate: 400.0,
                lifetime: [1.0, 1.2],
                shape: SpawnShape::Box { half_extents: [10.0, 0.0, 10.0] },
                direction: [0.0, -1.0, 0.0],
                speed: [12.0, 14.0],
                spread: 2.0,
                size: [0.03, 0.03],
                color_start: [0.7, 0.8, 1.0, 0.6],
                color_end: [0.7, 0.8, 1.0, 0.4],
                max_particles: 4000,
                ..d
            },
            Preset::Snow => Self {
                rate: 150.0,
                lifetime: [5.0, 7.0],
                shape: SpawnShape::Box { half_extents: [10.0, 0.0, 10.0] },
                direction: [0.0, -1.0, 0.0],
                speed: [0.6, 1.2],
                spread: 25.0,
                size: [0.06, 0.06],
                color_start: [1.0, 1.0, 1.0, 0.9],
                color_end: [1.0, 1.0, 1.0, 0.0],
                max_particles: 3000,
                ..d
            },
            Preset::Dust => Self {
                rate: 8.0,
                lifetime: [3.0, 5.0],
                shape: SpawnShape::Box { half_extents: [3.0, 1.0, 3.0] },
                speed: [0.05, 0.2],
                spread: 180.0,
                size: [0.03, 0.03],
                color_start: [0.9, 0.85, 0.7, 0.0],
                color_end: [0.9, 0.85, 0.7, 0.0],
                ..d
            },
            Preset::Magic => Self {
                rate: 50.0,
                lifetime: [0.8, 1.4],
                shape: SpawnShape::Sphere { radius: 0.4 },
                speed: [0.2, 0.6],
                spread: 180.0,
                gravity: [0.0, 0.5, 0.0],
                size: [0.08, 0.0],
                color_start: [0.6, 0.4, 1.0, 1.0],
                color_end: [0.2, 0.8, 1.0, 0.0],
                additive: true,
                ..d
            },
            Preset::Explosion => Self {
                rate: 0.0,
                burst: 150,
                looping: false,
                duration: 0.1,
                lifetime: [0.4, 1.0],
                shape: SpawnShape::Sphere { radius: 0.2 },
                speed: [4.0, 9.0],
                spread: 180.0,
                gravity: [0.0, -4.0, 0.0],
                drag: 1.5,
                size: [0.4, 0.1],
                color_start: [1.0, 0.8, 0.3, 1.0],
                color_end: [0.3, 0.1, 0.05, 0.0],
                additive: true,
                ..d
            },
        }
    }
}

impl SceneComponent for Emitter {
    fn check(&self) -> Result<(), String> {
        let nums = [
            self.rate,
            self.duration,
            self.lifetime[0],
            self.lifetime[1],
            self.speed[0],
            self.speed[1],
            self.spread,
            self.drag,
        ];
        if nums.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("rate, duration, lifetime, speed, spread and drag must be 0 or more".into());
        }
        if self.lifetime[0] > self.lifetime[1] || self.speed[0] > self.speed[1] {
            return Err(
                "ranges are [smallest, largest]: lifetime and speed are the wrong way round".into(),
            );
        }
        if self.lifetime[1] <= 0.0 {
            return Err("lifetime must be above 0 seconds".into());
        }
        if self.max_particles > 100_000 {
            return Err("max_particles is at most 100000 (CPU particles)".into());
        }
        Ok(())
    }
}

pub fn register(registry: &mut Registry) {
    registry.register::<Emitter>("emitter");
}

/// One live particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub age: f32,
    pub lifetime: f32,
}

#[derive(Default)]
struct State {
    particles: Vec<Particle>,
    time: f32,
    carry: f32,
    burst_done: bool,
    origin: [f32; 3],
}

/// One quad to draw.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sprite {
    pub position: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
    pub additive: bool,
}

/// Every emitter's particles.
pub struct Particles {
    rng: Rng,
    states: HashMap<Entity, State>,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 { [0.0, 1.0, 0.0] } else { v.map(|c| c / l) }
}

impl Particles {
    pub fn new(seed: u64) -> Self {
        Self { rng: Rng::new(seed ^ 0x5041_5254), states: HashMap::new() }
    }

    fn range(&mut self, r: [f32; 2]) -> f32 {
        lerp(r[0], r[1], self.rng.next_f64() as f32)
    }

    fn unit(&mut self) -> f32 {
        self.rng.next_f64() as f32 * 2.0 - 1.0
    }

    fn spawn_offset(&mut self, shape: SpawnShape) -> [f32; 3] {
        match shape {
            SpawnShape::Point => [0.0; 3],
            SpawnShape::Sphere { radius } => loop {
                let p = [self.unit(), self.unit(), self.unit()];
                if p[0] * p[0] + p[1] * p[1] + p[2] * p[2] <= 1.0 {
                    break p.map(|c| c * radius);
                }
            },
            SpawnShape::Box { half_extents: h } => {
                [self.unit() * h[0], self.unit() * h[1], self.unit() * h[2]]
            }
            SpawnShape::Disc { radius } => loop {
                let (x, z) = (self.unit(), self.unit());
                if x * x + z * z <= 1.0 {
                    break [x * radius, 0.0, z * radius];
                }
            },
        }
    }

    /// A direction within `spread` degrees of `dir`.
    fn spread_dir(&mut self, dir: [f32; 3], spread: f32) -> [f32; 3] {
        let d = normalize(dir);
        let cos_max = spread.clamp(0.0, 180.0).to_radians().cos();
        let cos_t = lerp(1.0, cos_max, self.rng.next_f64() as f32);
        let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
        let phi = self.rng.next_f64() as f32 * std::f32::consts::TAU;
        // An orthonormal basis around d.
        let up = if d[1].abs() < 0.99 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let a = normalize([
            up[1] * d[2] - up[2] * d[1],
            up[2] * d[0] - up[0] * d[2],
            up[0] * d[1] - up[1] * d[0],
        ]);
        let b = [d[1] * a[2] - d[2] * a[1], d[2] * a[0] - d[0] * a[2], d[0] * a[1] - d[1] * a[0]];
        let (c, s) = (phi.cos() * sin_t, phi.sin() * sin_t);
        [0, 1, 2].map(|i| d[i] * cos_t + a[i] * c + b[i] * s)
    }

    fn emit(&mut self, e: &Emitter, origin: [f32; 3]) -> Particle {
        let off = self.spawn_offset(e.shape);
        let dir = self.spread_dir(e.direction, e.spread);
        let speed = self.range(e.speed);
        let lifetime = self.range(e.lifetime).max(1e-3);
        let base = if e.world_space { origin } else { [0.0; 3] };
        Particle {
            position: [base[0] + off[0], base[1] + off[1], base[2] + off[2]],
            velocity: dir.map(|c| c * speed),
            age: 0.0,
            lifetime,
        }
    }

    /// One fixed step of `dt` seconds for every emitter in `world`.
    pub fn step(&mut self, world: &World, dt: f32) {
        let mut emitters: Vec<(Entity, Emitter)> =
            world.query::<Emitter>().map(|(e, em)| (e, em.clone())).collect();
        // Entity order is the store's; sort for a stable random sequence.
        emitters.sort_by_key(|(e, _)| world.stable_id(*e));
        self.states.retain(|e, _| emitters.iter().any(|(x, _)| x == e));
        for (entity, em) in emitters {
            let m = world.world_matrix(entity);
            let origin = [m[3][0], m[3][1], m[3][2]];
            let mut state = self.states.remove(&entity).unwrap_or_default();
            state.origin = origin;
            // Age and move.
            let damp = (1.0 - em.drag * dt).max(0.0);
            for p in &mut state.particles {
                p.age += dt;
                for i in 0..3 {
                    p.velocity[i] = (p.velocity[i] + em.gravity[i] * dt) * damp;
                    p.position[i] += p.velocity[i] * dt;
                }
            }
            state.particles.retain(|p| p.age < p.lifetime);
            // Spawn.
            let active = em.looping || state.time < em.duration;
            let mut count = 0u32;
            if !state.burst_done {
                count += em.burst;
                state.burst_done = true;
            }
            if active {
                state.carry += em.rate * dt;
                let whole = state.carry.floor();
                state.carry -= whole;
                count += whole as u32;
            }
            let room = em.max_particles.saturating_sub(state.particles.len() as u32);
            for _ in 0..count.min(room) {
                let p = self.emit(&em, origin);
                state.particles.push(p);
            }
            state.time += dt;
            self.states.insert(entity, state);
        }
    }

    /// Live particles of one emitter.
    pub fn of(&self, e: Entity) -> &[Particle] {
        self.states.get(&e).map_or(&[], |s| &s.particles)
    }

    /// Every live particle, with size and colour for its age.
    pub fn draw_list(&self, world: &World) -> Vec<Sprite> {
        let mut out = Vec::new();
        for (e, state) in &self.states {
            let Some(em) = world.get::<Emitter>(*e) else { continue };
            for p in &state.particles {
                let t = (p.age / p.lifetime).clamp(0.0, 1.0);
                let base = if em.world_space { [0.0; 3] } else { state.origin };
                out.push(Sprite {
                    position: [0, 1, 2].map(|i| base[i] + p.position[i]),
                    size: lerp(em.size[0], em.size[1], t),
                    color: [0, 1, 2, 3].map(|i| lerp(em.color_start[i], em.color_end[i], t)),
                    additive: em.additive,
                });
            }
        }
        out
    }

    /// Clears every particle (Stop).
    pub fn clear(&mut self) {
        self.states.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Transform;

    fn world_with(em: Emitter) -> (World, Entity) {
        let mut w = World::new();
        let e = w.spawn();
        w.insert(e, Transform::default());
        w.insert(e, em);
        (w, e)
    }

    #[test]
    fn rate_spawns_steadily_and_particles_expire() {
        let (w, e) = world_with(Emitter { rate: 10.0, lifetime: [0.5, 0.5], ..Default::default() });
        let mut p = Particles::new(1);
        for _ in 0..60 {
            p.step(&w, 1.0 / 60.0);
        }
        // 10/s for 1 s with 0.5 s lifetimes: about 5 alive.
        let n = p.of(e).len();
        assert!((4..=6).contains(&n), "{n} alive");
    }

    #[test]
    fn bursts_fire_once_and_respect_the_cap() {
        let (w, e) = world_with(Emitter {
            rate: 0.0,
            burst: 500,
            max_particles: 200,
            looping: false,
            ..Default::default()
        });
        let mut p = Particles::new(1);
        p.step(&w, 1.0 / 60.0);
        assert_eq!(p.of(e).len(), 200);
        p.step(&w, 1.0 / 60.0);
        assert_eq!(p.of(e).len(), 200, "no second burst");
    }

    #[test]
    fn the_same_seed_gives_the_same_particles() {
        let run = |seed| {
            let (w, e) = world_with(Emitter::preset(Preset::Explosion));
            let mut p = Particles::new(seed);
            for _ in 0..30 {
                p.step(&w, 1.0 / 60.0);
            }
            p.of(e).to_vec()
        };
        assert_eq!(run(7), run(7));
        assert_ne!(run(7), run(8));
    }

    #[test]
    fn gravity_and_spread_shape_the_motion() {
        let (w, e) = world_with(Emitter {
            spread: 0.0,
            speed: [2.0, 2.0],
            gravity: [0.0, -9.81, 0.0],
            rate: 60.0,
            ..Default::default()
        });
        let mut p = Particles::new(3);
        p.step(&w, 1.0 / 60.0);
        let first = p.of(e)[0];
        assert!(
            first.velocity[0].abs() < 1e-5 && first.velocity[2].abs() < 1e-5,
            "no spread: straight up"
        );
        for _ in 0..30 {
            p.step(&w, 1.0 / 60.0);
        }
        assert!(p.of(e)[0].velocity[1] < 0.0, "gravity turned it around");
        // Spread 180: some go down.
        let (w, e) = world_with(Emitter { spread: 180.0, rate: 600.0, ..Default::default() });
        let mut p = Particles::new(3);
        p.step(&w, 1.0 / 60.0);
        assert!(p.of(e).iter().any(|q| q.velocity[1] < 0.0));
    }

    #[test]
    fn every_preset_is_valid_and_draws() {
        for preset in [
            Preset::Fire,
            Preset::Smoke,
            Preset::Sparks,
            Preset::Rain,
            Preset::Snow,
            Preset::Dust,
            Preset::Magic,
            Preset::Explosion,
        ] {
            let em = Emitter::preset(preset);
            em.check().unwrap_or_else(|e| panic!("{preset:?}: {e}"));
            let (w, _) = world_with(em);
            let mut p = Particles::new(1);
            for _ in 0..10 {
                p.step(&w, 1.0 / 60.0);
            }
            assert!(!p.draw_list(&w).is_empty(), "{preset:?} draws");
        }
    }

    #[test]
    fn removed_emitters_drop_their_particles() {
        let (mut w, e) = world_with(Emitter::default());
        let mut p = Particles::new(1);
        p.step(&w, 0.5);
        assert!(!p.of(e).is_empty());
        w.remove::<Emitter>(e);
        p.step(&w, 1.0 / 60.0);
        assert!(p.of(e).is_empty());
    }
}
