//! Seeded randomness and noise. Our own small functions so the same seed
//! gives the same bytes on every machine and every build.

/// Mixes two numbers into one well-spread seed (splitmix64 finaliser).
pub fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(0x632b_e59b_d9b4_e019);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A small seeded generator (splitmix64).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(mix(seed, 0x5eed))
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix(self.0, 0)
    }
    /// A float in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// A float in [lo, hi).
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
}

fn hash2(x: i32, y: i32, seed: u64) -> u64 {
    mix(seed, ((x as u32 as u64) << 32) | y as u32 as u64)
}

fn rand2(x: i32, y: i32, seed: u64) -> f32 {
    (hash2(x, y, seed) >> 40) as f32 / (1u64 << 24) as f32
}

fn smooth(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Gradient noise in about [-1, 1], tiling every `period` cells.
pub fn gradient_noise(x: f32, y: f32, period: i32, seed: u64) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (xi, yi) = (x0 as i32, y0 as i32);
    let grad = |ix: i32, iy: i32, dx: f32, dy: f32| {
        let a = rand2(ix.rem_euclid(period), iy.rem_euclid(period), seed) * std::f32::consts::TAU;
        a.cos() * dx + a.sin() * dy
    };
    let n00 = grad(xi, yi, fx, fy);
    let n10 = grad(xi + 1, yi, fx - 1.0, fy);
    let n01 = grad(xi, yi + 1, fx, fy - 1.0);
    let n11 = grad(xi + 1, yi + 1, fx - 1.0, fy - 1.0);
    let (u, v) = (smooth(fx), smooth(fy));
    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    (a + (b - a) * v) * std::f32::consts::SQRT_2
}

/// Fractal noise in 0–1 at (u, v) in 0–1; tiles seamlessly.
pub fn fbm(u: f32, v: f32, scale: f32, octaves: u32, roughness: f32, seed: u64) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut cells = scale.max(1.0).round();
    for o in 0..octaves.max(1) {
        let p = cells as i32;
        sum += amp * gradient_noise(u * cells, v * cells, p, mix(seed, o as u64));
        norm += amp;
        amp *= roughness;
        cells *= 2.0;
    }
    (sum / norm * 0.5 + 0.5).clamp(0.0, 1.0)
}

/// Distance to the nearest of one random point per cell (0 at a point),
/// scaled so the typical spacing is 1; tiles seamlessly.
pub fn voronoi(u: f32, v: f32, scale: f32, seed: u64) -> f32 {
    let cells = scale.max(1.0).round();
    let p = cells as i32;
    let (x, y) = (u * cells, v * cells);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let mut best = f32::MAX;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (xi + dx, yi + dy);
            let (wx, wy) = (cx.rem_euclid(p), cy.rem_euclid(p));
            let px = cx as f32 + rand2(wx, wy, seed);
            let py = cy as f32 + rand2(wx, wy, mix(seed, 1));
            let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            best = best.min(d);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let a: Vec<u64> = (0..8).scan(Rng::new(7), |r, _| Some(r.next_u64())).collect();
        let b: Vec<u64> = (0..8).scan(Rng::new(7), |r, _| Some(r.next_u64())).collect();
        let c: Vec<u64> = (0..8).scan(Rng::new(8), |r, _| Some(r.next_u64())).collect();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn noise_stays_in_range_and_tiles() {
        for i in 0..200 {
            let u = i as f32 / 200.0;
            let n = fbm(u, 0.3, 4.0, 4, 0.5, 1);
            assert!((0.0..=1.0).contains(&n));
            assert!((fbm(u, 0.0, 4.0, 3, 0.5, 1) - fbm(u, 1.0, 4.0, 3, 0.5, 1)).abs() < 1e-4);
        }
    }
}
