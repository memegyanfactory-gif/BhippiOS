//! G0.7: is Rapier deterministic here? The same scene stepped twice with a
//! fixed timestep must give a bit-identical state hash after 10,000 steps.

use std::time::Instant;

use rapier3d::prelude::*;

const BODIES: usize = 400;
const STEPS: usize = 10_000;

fn run() -> (u64, f64) {
    let mut bodies = RigidBodySet::new();
    let mut colliders = ColliderSet::new();
    colliders.insert(ColliderBuilder::cuboid(50.0, 0.5, 50.0).build());
    for i in 0..BODIES {
        let (x, z) = ((i % 20) as f32 * 1.1 - 11.0, (i / 20) as f32 * 1.1 - 11.0);
        let y = 2.0 + (i % 7) as f32 * 1.3;
        // Never sleeping, so every step does full work (a fair hash and timing).
        let body =
            RigidBodyBuilder::dynamic().translation(Vector::new(x, y, z)).can_sleep(false).build();
        let handle = bodies.insert(body);
        let collider = if i % 2 == 0 {
            ColliderBuilder::ball(0.5).restitution(0.4).build()
        } else {
            ColliderBuilder::cuboid(0.45, 0.45, 0.45).friction(0.7).build()
        };
        colliders.insert_with_parent(collider, handle, &mut bodies);
    }
    let gravity = Vector::new(0.0, -9.81, 0.0);
    let params = IntegrationParameters::default();
    let mut pipeline = PhysicsPipeline::new();
    let mut islands = IslandManager::new();
    let mut broad = DefaultBroadPhase::new();
    let mut narrow = NarrowPhase::new();
    let mut impulse_joints = ImpulseJointSet::new();
    let mut multibody_joints = MultibodyJointSet::new();
    let mut ccd = CCDSolver::new();
    let mut soft_bodies = SoftBodySet::new();
    let started = Instant::now();
    for _ in 0..STEPS {
        pipeline.step(
            gravity,
            &params,
            &mut islands,
            &mut broad,
            &mut narrow,
            &mut bodies,
            &mut colliders,
            &mut impulse_joints,
            &mut multibody_joints,
            &mut soft_bodies,
            &mut ccd,
            &(),
            &(),
        );
    }
    let secs = started.elapsed().as_secs_f64();
    // FNV-1a over every body's position and rotation bits.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (_, body) in bodies.iter() {
        let p = body.position();
        let t = p.translation;
        let r = p.rotation;
        for v in [t.x, t.y, t.z, r.x, r.y, r.z, r.w] {
            for b in v.to_bits().to_le_bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    (hash, secs)
}

fn main() {
    let (a, ta) = run();
    let (b, tb) = run();
    println!("{BODIES} bodies, {STEPS} steps: hash A {a:016x} ({ta:.2}s), hash B {b:016x} ({tb:.2}s)");
    println!("deterministic: {}", a == b);
}
