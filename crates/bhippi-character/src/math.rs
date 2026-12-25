//! Small vector maths, seeded chance and smooth noise for `character_make`.

pub(crate) type V3 = [f32; 3];

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
pub(crate) fn unit(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}
pub(crate) fn lerp(a: V3, b: V3, t: f32) -> V3 {
    add(a, mul(sub(b, a), t))
}
pub(crate) fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub(crate) fn smooth(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// A line through sorted (x, y) stops.
pub(crate) fn along(stops: &[(f32, f32)], x: f32) -> f32 {
    let mut before = stops[0];
    for s in stops {
        if x <= s.0 {
            let span = s.0 - before.0;
            return if span > 0.0 { mix(before.1, s.1, (x - before.0) / span) } else { s.1 };
        }
        before = *s;
    }
    before.1
}

/// The same numbers for the same seed (SplitMix64).
pub(crate) struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Between -1 and 1.
    pub fn both(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

fn cell(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (z as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise, 0 to 1.
pub(crate) fn noise(p: V3) -> f32 {
    let f = p.map(f32::floor);
    let [x, y, z] = f.map(|v| v as i32);
    let t: V3 = std::array::from_fn(|k| {
        let t = p[k] - f[k];
        t * t * (3.0 - 2.0 * t)
    });
    let row = |y, z| mix(cell(x, y, z), cell(x + 1, y, z), t[0]);
    let face = |z| mix(row(y, z), row(y + 1, z), t[1]);
    mix(face(z), face(z + 1), t[2])
}

/// Three sizes of noise in one.
pub(crate) fn rough(p: V3) -> f32 {
    noise(p) * 0.55 + noise(mul(p, 2.1)) * 0.3 + noise(mul(p, 4.3)) * 0.15
}

/// Cells of chance shape: how far the nearest middle is, and how much
/// farther the next one, which is 0 on the edge between them.
pub(crate) fn cells(p: V3) -> (f32, f32) {
    let f = p.map(f32::floor);
    let [x, y, z] = f.map(|v| v as i32);
    let at = sub(p, f);
    let (mut first, mut second) = (9.0f32, 9.0f32);
    for i in -1..=1 {
        for j in -1..=1 {
            for k in -1..=1 {
                let c = [x + i, y + j, z + k];
                let own = [
                    i as f32 + cell(c[0], c[1], c[2]),
                    j as f32 + cell(c[1], c[2], c[0] ^ 0x55),
                    k as f32 + cell(c[2] ^ 0x33, c[0], c[1]),
                ];
                let d = sub(own, at);
                let d = dot(d, d);
                if d < first {
                    (first, second) = (d, first);
                } else if d < second {
                    second = d;
                }
            }
        }
    }
    let (first, second) = (first.sqrt(), second.sqrt());
    (first, second - first)
}
