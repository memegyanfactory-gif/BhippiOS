//! Places in space, chance that is always the same, and soft noise.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v(x: f64, y: f64, z: f64) -> V {
    V { x, y, z }
}

pub const Y: V = v(0.0, 1.0, 0.0);

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        v(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for V {
    fn add_assign(&mut self, o: V) {
        *self = *self + o;
    }
}

impl SubAssign for V {
    fn sub_assign(&mut self, o: V) {
        *self = *self - o;
    }
}

impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        v(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for V {
    type Output = V;
    fn mul(self, k: f64) -> V {
        v(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        self * -1.0
    }
}

impl V {
    pub fn dot(self, o: V) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V) -> V {
        v(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Of length 1; upwards when it has none.
    pub fn unit(self) -> V {
        let l = self.len();
        if l > 1e-12 { self * (1.0 / l) } else { Y }
    }

    pub fn lerp(self, o: V, t: f64) -> V {
        self + (o - self) * t
    }

    /// What is left of it across `d`, which has length 1.
    pub fn across(self, d: V) -> V {
        self - d * self.dot(d)
    }

    pub fn f32(self) -> [f32; 3] {
        [self.x as f32, self.y as f32, self.z as f32]
    }
}

/// `p` turned about `axis` (length 1) by `a` radians.
pub fn turn(p: V, axis: V, a: f64) -> V {
    let (s, c) = a.sin_cos();
    p * c + axis.cross(p) * s + axis * (axis.dot(p) * (1.0 - c))
}

/// Something across `d`, which has length 1.
pub fn beside(d: V) -> V {
    let o = if d.y.abs() < 0.9 { Y } else { v(1.0, 0.0, 0.0) };
    o.across(d).unit()
}

pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Chance, the same for the same seed.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x51ab_3c77_90de_1f25)
    }

    /// Another row of numbers for a part of the work, so that changing one
    /// part leaves the others as they are.
    pub fn part(seed: u64, what: u64) -> Rng {
        Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(what.wrapping_mul(7_919)))
    }

    /// 0 up to 1.
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn from(&mut self, a: f64, b: f64) -> f64 {
        mix(a, b, self.next())
    }

    /// Around 0, seldom beyond 1 either way.
    pub fn near(&mut self) -> f64 {
        (self.next() + self.next() + self.next()) * (2.0 / 3.0) - 1.0
    }

    /// Any way, of length 1.
    pub fn way(&mut self) -> V {
        let y = self.from(-1.0, 1.0);
        let a = self.next() * std::f64::consts::TAU;
        let r = (1.0 - y * y).sqrt();
        v(r * a.cos(), y, r * a.sin())
    }
}

pub fn hash(x: i64, y: i64, z: i64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x8da6_b343)
        ^ (y as u64).wrapping_mul(0xd816_3841)
        ^ (z as u64).wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 32)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn ease(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Soft noise from -1 to 1 along a line.
pub fn wave(t: f64, seed: i64) -> f64 {
    let f = t.floor();
    let at = |k: i64| hash(f as i64 + k, seed, 77) * 2.0 - 1.0;
    mix(at(0), at(1), ease(t - f))
}

/// Soft noise from 0 to 1 that repeats after `wx` and `wy` whole steps.
pub fn noise(x: f64, y: f64, wx: i64, wy: i64, seed: i64) -> f64 {
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (ease(x - fx), ease(y - fy));
    let at = |i: i64, j: i64| {
        hash((fx as i64 + i).rem_euclid(wx.max(1)), (fy as i64 + j).rem_euclid(wy.max(1)), seed)
    };
    mix(mix(at(0, 0), at(1, 0), tx), mix(at(0, 1), at(1, 1), tx), ty)
}
