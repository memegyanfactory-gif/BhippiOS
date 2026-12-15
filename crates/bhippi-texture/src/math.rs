//! Small vector helpers on plain arrays.

pub type V3 = [f32; 3];
pub type V2 = [f32; 2];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
pub fn normalize(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-20 { scale(a, 1.0 / l) } else { [0.0, 0.0, 0.0] }
}
pub fn lerp3(a: V3, b: V3, c: V3, w: [f32; 3]) -> V3 {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
        a[2] * w[0] + b[2] * w[1] + c[2] * w[2],
    ]
}
/// Twice the signed area of a 2D triangle (positive when counter-clockwise).
pub fn area2(a: V2, b: V2, c: V2) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
/// Two unit vectors orthogonal to `n` and to each other (`t × b = n`).
pub fn basis(n: V3) -> (V3, V3) {
    let helper = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let t = normalize(cross(helper, n));
    let b = cross(n, t);
    (t, b)
}
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A small deterministic random source (xorshift64*).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_f32(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / (1u64 << 24) as f32
    }
}

/// An integer hash of a lattice point to [0, 1).
fn hash01(p: [i32; 3], seed: u32) -> f32 {
    let mut h = (p[0] as u32).wrapping_mul(0x8DA6_B343)
        ^ (p[1] as u32).wrapping_mul(0xD816_3841)
        ^ (p[2] as u32).wrapping_mul(0xCB1A_B31F)
        ^ seed.wrapping_mul(0x9E37_79B9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5BD1_E995);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth value noise in [0, 1], one random value per unit cell corner.
pub fn value_noise(p: V3, seed: u32) -> f32 {
    let cell = p.map(|c| c.floor());
    let f = [0, 1, 2].map(|k| smoothstep(0.0, 1.0, p[k] - cell[k]));
    let c = cell.map(|v| v as i32);
    let mut sum = 0.0;
    for i in 0..8 {
        let d = [i & 1, (i >> 1) & 1, (i >> 2) & 1];
        let w: f32 = [0, 1, 2].iter().map(|&k| if d[k] == 1 { f[k] } else { 1.0 - f[k] }).product();
        sum += w * hash01([c[0] + d[0], c[1] + d[1], c[2] + d[2]], seed);
    }
    sum
}
