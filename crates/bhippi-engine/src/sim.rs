//! Deterministic simulation (engine plan G2.6, principle 5): a fixed
//! timestep, seeded randomness, exact frame stepping and a state hash, so
//! the same seed and the same input give the same game every run.
//!
//! - [`FixedClock`] turns real frame time into whole fixed steps (at most
//!   [`FixedClock::MAX_STEPS`] per frame, so a stall never snowballs).
//! - [`Rng`] is our own xoshiro256** seeded through splitmix64: fast, good
//!   quality, identical on every platform.
//! - [`state_hash`] hashes the world's canonical scene text (FNV-1a 64), so
//!   two worlds with the same entities, ids, names, components and tree
//!   hash alike, whatever order they were built in.
//! - [`Sim`] runs systems over a world at the fixed step; `step(n)` is
//!   exactly n steps.

use std::time::Duration;

use crate::world::{EngineError, Registry, World, save_scene};

/// Accumulates real time and hands out fixed steps.
#[derive(Clone, Debug)]
pub struct FixedClock {
    step: Duration,
    carry: Duration,
}

impl FixedClock {
    /// At most this many steps per frame; the rest of a long stall is dropped.
    pub const MAX_STEPS: u32 = 8;

    /// A clock stepping `hz` times a second.
    pub fn new(hz: u32) -> Self {
        Self { step: Duration::from_secs(1) / hz.max(1), carry: Duration::ZERO }
    }

    pub fn step(&self) -> Duration {
        self.step
    }

    /// How many fixed steps `real` time covers (time left over carries on).
    pub fn advance(&mut self, real: Duration) -> u32 {
        self.carry += real;
        let mut steps = 0;
        while self.carry >= self.step && steps < Self::MAX_STEPS {
            self.carry -= self.step;
            steps += 1;
        }
        if steps == Self::MAX_STEPS && self.carry >= self.step {
            // A long stall: drop the backlog instead of running behind forever.
            self.carry = Duration::ZERO;
        }
        steps
    }

    /// Real time until the next step is due.
    pub fn until_next(&self) -> Duration {
        self.step.saturating_sub(self.carry)
    }

    /// How far into the next step real time is (0 to 1), for smooth drawing.
    pub fn blend(&self) -> f32 {
        self.carry.as_secs_f32() / self.step.as_secs_f32()
    }
}

/// Seeded random numbers: xoshiro256**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    s: [u64; 4],
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        // splitmix64 spreads any seed (even 0) over the four words.
        let mut x = seed;
        let mut next = || {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        Self { s: [next(), next(), next(), next()] }
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// A float in [0, 1) with 53 random bits (what scripts' `Math.random` gets).
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// A whole number in `0..n` without bias (`n` > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0)");
        let zone = u64::MAX - (u64::MAX % n);
        loop {
            let v = self.next_u64();
            if v < zone {
                return v % n;
            }
        }
    }
}

/// FNV-1a over the world's canonical scene text: equal worlds hash alike.
pub fn state_hash(world: &World, registry: &Registry) -> Result<u64, EngineError> {
    let text = save_scene(world, registry)?;
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01B3);
    }
    Ok(h)
}

/// A system: called once per fixed step with the world, the seeded random
/// numbers and the step length in seconds.
pub type System = Box<dyn FnMut(&mut World, &mut Rng, f32) + Send>;

/// A world run at a fixed step by its systems, in order.
pub struct Sim {
    pub world: World,
    pub rng: Rng,
    pub clock: FixedClock,
    /// Fixed steps run so far.
    pub frame: u64,
    systems: Vec<System>,
}

impl Sim {
    pub fn new(world: World, seed: u64, hz: u32) -> Self {
        Self {
            world,
            rng: Rng::new(seed),
            clock: FixedClock::new(hz),
            frame: 0,
            systems: Vec::new(),
        }
    }

    pub fn add_system(&mut self, system: System) {
        self.systems.push(system);
    }

    /// Exactly `n` fixed steps.
    pub fn step(&mut self, n: u64) {
        let dt = self.clock.step().as_secs_f32();
        for _ in 0..n {
            for system in &mut self.systems {
                system(&mut self.world, &mut self.rng, dt);
            }
            self.frame += 1;
        }
    }

    /// Runs the steps `real` frame time covers; returns how many ran.
    pub fn run_for(&mut self, real: Duration) -> u32 {
        let steps = self.clock.advance(real);
        self.step(u64::from(steps));
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Transform;

    /// Entities that wander: each step every transform moves by a random
    /// amount, and now and then one more spawns.
    fn wander(seed: u64) -> Sim {
        let mut w = World::new();
        for _ in 0..20 {
            let e = w.spawn();
            w.insert(e, Transform::default());
        }
        let mut sim = Sim::new(w, seed, 60);
        sim.add_system(Box::new(|world: &mut World, rng: &mut Rng, dt: f32| {
            let movers: Vec<_> = world.query::<Transform>().map(|(e, _)| e).collect();
            for e in movers {
                let dx = (rng.next_f64() as f32 - 0.5) * dt;
                world.get_mut::<Transform>(e).unwrap().translation[0] += dx;
            }
            if rng.below(100) == 0 {
                let e = world.spawn();
                world.insert(
                    e,
                    Transform {
                        translation: [rng.next_f64() as f32, 0.0, 0.0],
                        ..Default::default()
                    },
                );
            }
        }));
        sim
    }

    /// B11 (engine part): the same seed gives the same state after 10,000
    /// steps, run after run; another seed gives another state.
    #[test]
    fn the_same_seed_gives_the_same_state() {
        let reg = Registry::new();
        let run = |seed| {
            let mut sim = wander(seed);
            sim.step(10_000);
            state_hash(&sim.world, &reg).unwrap()
        };
        let a = run(7);
        assert_eq!(a, run(7));
        assert_eq!(a, run(7));
        assert_ne!(a, run(8));
    }

    /// B12 (engine part): stepping n frames equals n single steps, and
    /// equals running the same time through the clock.
    #[test]
    fn stepping_is_exact() {
        let reg = Registry::new();
        let mut a = wander(3);
        a.step(600);
        let mut b = wander(3);
        for _ in 0..600 {
            b.step(1);
        }
        let mut c = wander(3);
        let mut ran = 0;
        for _ in 0..600 {
            ran += c.run_for(Duration::from_secs(1) / 60);
        }
        assert_eq!(ran, 600);
        assert_eq!(a.frame, 600);
        let h = state_hash(&a.world, &reg).unwrap();
        assert_eq!(h, state_hash(&b.world, &reg).unwrap());
        assert_eq!(h, state_hash(&c.world, &reg).unwrap());
    }

    #[test]
    fn the_clock_carries_time_and_drops_long_stalls() {
        let mut clock = FixedClock::new(60);
        let step = clock.step();
        assert_eq!(clock.advance(step / 2), 0);
        assert_eq!(clock.advance(step / 2), 1, "two halves make a step");
        assert_eq!(clock.advance(step * 3), 3);
        assert_eq!(
            clock.advance(Duration::from_secs(5)),
            FixedClock::MAX_STEPS,
            "a stall is capped"
        );
        assert_eq!(clock.advance(Duration::ZERO), 0, "and its backlog dropped");
        clock.advance(step / 4);
        assert!((clock.blend() - 0.25).abs() < 0.01);
    }

    #[test]
    fn random_numbers_are_seeded_and_in_range() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let xs: Vec<u64> = (0..1000).map(|_| a.next_u64()).collect();
        let ys: Vec<u64> = (0..1000).map(|_| b.next_u64()).collect();
        assert_eq!(xs, ys);
        assert_ne!(Rng::new(0).next_u64(), Rng::new(1).next_u64());
        let mut r = Rng::new(9);
        let mut counts = [0u32; 6];
        for _ in 0..60_000 {
            let f = r.next_f64();
            assert!((0.0..1.0).contains(&f));
            counts[r.below(6) as usize] += 1;
        }
        assert!(counts.iter().all(|c| (9_000..11_000).contains(c)), "{counts:?}");
    }
}
