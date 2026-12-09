//! G0.4: are `manifold-rust` booleans reliable? 1,000 generated cases
//! (random primitives, transforms and operations). Each result must report
//! no error, be watertight (every directed edge has exactly one opposite
//! edge, after merging duplicate vertices) and have a plausible volume.

use std::collections::HashMap;
use std::time::Instant;

use manifold_rust::linalg::Vec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::Error;

const CASES: usize = 1000;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

fn primitive(rng: &mut Rng) -> Manifold {
    let shape = match (rng.next() * 3.0) as u32 {
        0 => Manifold::cube(
            Vec3::new(rng.range(0.5, 2.0), rng.range(0.5, 2.0), rng.range(0.5, 2.0)),
            true,
        ),
        1 => Manifold::sphere(rng.range(0.4, 1.2), 24 + (rng.next() * 40.0) as i32),
        _ => Manifold::cylinder_centered(
            rng.range(0.5, 2.5),
            rng.range(0.2, 0.9),
            rng.range(0.2, 0.9),
            16 + (rng.next() * 48.0) as i32,
            true,
        ),
    };
    shape
        .rotate(rng.range(0.0, 360.0), rng.range(0.0, 360.0), rng.range(0.0, 360.0))
        .translate(Vec3::new(rng.range(-0.8, 0.8), rng.range(-0.8, 0.8), rng.range(-0.8, 0.8)))
}

/// Every directed edge has exactly one matching opposite edge.
fn watertight(m: &Manifold) -> bool {
    let gl = m.get_mesh_gl64(-1);
    let mut merge: HashMap<u64, u64> = HashMap::new();
    for (from, to) in gl.merge_from_vert.iter().zip(&gl.merge_to_vert) {
        merge.insert(*from, *to);
    }
    let v = |i: u64| *merge.get(&i).unwrap_or(&i);
    let mut edges: HashMap<(u64, u64), i32> = HashMap::new();
    for tri in gl.tri_verts.chunks_exact(3) {
        let (a, b, c) = (v(tri[0]), v(tri[1]), v(tri[2]));
        for (x, y) in [(a, b), (b, c), (c, a)] {
            *edges.entry((x, y)).or_default() += 1;
        }
    }
    edges.iter().all(|(&(x, y), &n)| n == 1 && edges.get(&(y, x)) == Some(&1))
}

fn main() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut ok, mut empty, mut bad_status, mut leaky, mut bad_volume) = (0, 0, 0, 0, 0);
    let mut times = Vec::with_capacity(CASES);
    for _ in 0..CASES {
        let (a, b) = (primitive(&mut rng), primitive(&mut rng));
        let (va, vb) = (a.volume(), b.volume());
        let op = (rng.next() * 3.0) as u32;
        let t = Instant::now();
        let r = match op {
            0 => a.union(&b),
            1 => a.difference(&b),
            _ => a.intersection(&b),
        };
        let _ = r.num_tri();
        times.push(t.elapsed().as_secs_f64() * 1000.);
        if r.status() != Error::NoError {
            bad_status += 1;
            continue;
        }
        if r.is_empty() {
            empty += 1;
            continue;
        }
        if !watertight(&r) {
            leaky += 1;
            continue;
        }
        let vr = r.volume();
        let eps = 1e-6 * (va + vb).max(1.0);
        let plausible = match op {
            0 => vr <= va + vb + eps && vr + eps >= va.max(vb),
            1 => vr <= va + eps && vr >= -eps,
            _ => vr <= va.min(vb) + eps && vr >= -eps,
        };
        if plausible {
            ok += 1;
        } else {
            bad_volume += 1;
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{CASES} cases: {ok} watertight and plausible, {empty} empty (valid), {bad_status} error status, {leaky} not watertight, {bad_volume} implausible volume"
    );
    println!(
        "time per boolean: p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
        times[CASES / 2],
        times[CASES * 99 / 100],
        times[CASES - 1]
    );
}
