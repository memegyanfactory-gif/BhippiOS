//! What covers the ground of a [`super::Land`], as pictures: seen from above,
//! of true size and without a seam. They are drawn once, by rule and chance,
//! so no file is needed for them.

use std::sync::LazyLock;

/// Pixels a side of each.
pub(crate) const SIDE: usize = 512;
/// So many metres each is across, in the order of [`super::KINDS`]; the first
/// is a hole and has no picture.
pub(crate) const METRES: [f32; 12] = [1.0, 2.6, 3.4, 6.0, 3.6, 3.0, 4.0, 7.0, 2.2, 3.6, 6.0, 3.0];
/// How far the edge of each goes in and out, in metres: grass grows over it,
/// stone is cut.
pub(crate) const RAGGED: [f32; 12] =
    [0.0, 0.16, 0.35, 0.3, 0.45, 0.4, 0.5, 0.35, 0.22, 0.0, 0.0, 0.03];

/// For each kind but the first `SIDE * SIDE` pixels: the colour (sRGB) with
/// the height, and the way it faces (x, z), its roughness and how much sky
/// gets there.
pub(crate) struct Surfaces {
    pub colour: Vec<[u8; 4]>,
    pub relief: Vec<[u8; 4]>,
}

pub(crate) static SURFACES: LazyLock<Surfaces> = LazyLock::new(Surfaces::draw);

/// Numbers by chance, the same ones each time.
struct Chance(u32);

impl Chance {
    fn next(&mut self) -> f32 {
        // xorshift32
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
    h ^= seed.wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Soft noise from 0 to 1 that repeats after `n` cells.
fn noise(x: f32, y: f32, n: i32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (u, v) = (x - fx, y - fy);
    let at = |a: i32, b: i32| {
        (hash((fx as i32 + a).rem_euclid(n), (fy as i32 + b).rem_euclid(n), seed) & 0xffff) as f32
            / 65_535.0
    };
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * u, at(0, 1) + (at(1, 1) - at(0, 1)) * u);
    a + (b - a) * v
}

/// Several of them, each finer; `n` cells across at first.
fn many(u: f32, v: f32, n: i32, fine: usize, seed: u32) -> f32 {
    let (mut sum, mut much, mut all, mut n) = (0.0, 1.0, 0.0, n);
    for k in 0..fine {
        sum += noise(u * n as f32, v * n as f32, n, seed + k as u32) * much;
        all += much;
        (much, n) = (much * 0.55, n * 2);
    }
    sum / all
}

/// Cells around points: how far the nearest is, how far the next, and a
/// number of the nearest.
fn cells(u: f32, v: f32, n: i32, seed: u32) -> (f32, f32, u32) {
    let (x, y) = (u * n as f32, v * n as f32);
    let (cx, cy) = (x.floor() as i32, y.floor() as i32);
    let mut best = (9.0f32, 9.0f32, 0);
    for b in -1..=1 {
        for a in -1..=1 {
            let h = hash((cx + a).rem_euclid(n), (cy + b).rem_euclid(n), seed);
            let px = (cx + a) as f32 + 0.1 + 0.8 * (h & 0xff) as f32 / 255.0;
            let py = (cy + b) as f32 + 0.1 + 0.8 * (h >> 8 & 0xff) as f32 / 255.0;
            let d = (px - x).hypot(py - y);
            if d < best.0 {
                best = (d, best.0, h);
            } else if d < best.1 {
                best.1 = d;
            }
        }
    }
    best
}

/// Broken stone, `n` by `m` planes that lean each its own way: how high it is
/// there, how far to the next plane, and the plane's number.
fn broken(u: f32, v: f32, [n, m]: [i32; 2], seed: u32) -> (f32, f32, u32) {
    let (x, y) = (u * n as f32, v * m as f32);
    let (cx, cy) = (x.floor() as i32, y.floor() as i32);
    let mut best = (9.0f32, 9.0f32, 0u32, [0.0f32; 2]);
    for j in cy - 1..=cy + 1 {
        for i in cx - 1..=cx + 1 {
            let id = hash(i.rem_euclid(n), j.rem_euclid(m), seed);
            let part = |k: u32| (id >> k & 0xff) as f32 / 255.0;
            let off = [x - i as f32 - part(0), y - j as f32 - part(8)];
            let d = off[0].hypot(off[1]);
            if d < best.0 {
                best = (d, best.0, id, off);
            } else {
                best.1 = best.1.min(d);
            }
        }
    }
    let (d, e, id, off) = best;
    let lean = |k: u32| (id >> k & 0xff) as f32 / 255.0 - 0.5;
    // Its edge is worn a little.
    let h = lean(16) * 0.9 + (off[0] * lean(4) + off[1] * lean(20)) * 1.6;
    (h * step(-0.04, 0.10, e - d), e - d, id)
}

fn step(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

fn times(a: [f32; 3], k: f32) -> [f32; 3] {
    a.map(|v| v * k)
}

/// A picture on the way: colours, heights in metres and roughness.
struct Sheet {
    metres: f32,
    colour: Vec<[f32; 3]>,
    height: Vec<f32>,
    rough: Vec<f32>,
}

impl Sheet {
    fn new(metres: f32, f: impl Fn(f32, f32) -> ([f32; 3], f32, f32)) -> Self {
        let n = SIDE * SIDE;
        let mut s = Self {
            metres,
            colour: Vec::with_capacity(n),
            height: Vec::with_capacity(n),
            rough: Vec::with_capacity(n),
        };
        for y in 0..SIDE {
            for x in 0..SIDE {
                let (c, h, r) = f((x as f32 + 0.5) / SIDE as f32, (y as f32 + 0.5) / SIDE as f32);
                s.colour.push(c);
                s.height.push(h);
                s.rough.push(r);
            }
        }
        s
    }

    /// Blades or leaves, thrown on it one after the other: each lies over
    /// those that are lower.
    fn throw(&mut self, count: usize, seed: u32, mut of: impl FnMut(&mut Chance) -> Blade) {
        let mut chance = Chance(seed | 1);
        let per = SIDE as f32 / self.metres;
        for _ in 0..count {
            let b = of(&mut chance);
            let (x, y) = (chance.next() * SIDE as f32, chance.next() * SIDE as f32);
            let (s, c) = b.turn.sin_cos();
            let (long, wide) = (b.long * per, b.wide * per);
            let steps = (long * 1.3).ceil().max(1.0) as usize;
            let across = wide.ceil().max(1.0) as i32;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                // It bends to one side, and ends in a point.
                let side = b.bend * long * t * t;
                let slim = wide * (1.0 - t * t * b.point);
                for j in -across..=across {
                    let j = j as f32 * 0.5;
                    if j.abs() > slim * 0.5 + 0.25 {
                        continue;
                    }
                    let px = x + c * long * t - s * (side + j);
                    let py = y + s * long * t + c * (side + j);
                    let at = (py.rem_euclid(SIDE as f32) as usize).min(SIDE - 1) * SIDE
                        + (px.rem_euclid(SIDE as f32) as usize).min(SIDE - 1);
                    let h = b.low + (b.high - b.low) * (t * (2.0 - t));
                    if h >= self.height[at] {
                        self.height[at] = h;
                        self.colour[at] = times(b.colour, 0.62 + 0.38 * t + j * 0.06);
                        self.rough[at] = b.rough;
                    }
                }
            }
        }
    }

    fn done(self, colour: &mut Vec<[u8; 4]>, relief: &mut Vec<[u8; 4]>) {
        let (lo, hi) =
            self.height.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        let span = (hi - lo).max(1e-4);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let pixel = self.metres / SIDE as f32;
        for y in 0..SIDE {
            for x in 0..SIDE {
                let i = y * SIDE + x;
                let at = |a: usize, b: usize| self.height[b % SIDE * SIDE + a % SIDE];
                let dx = (at(x + 1, y) - at(x + SIDE - 1, y)) / (2.0 * pixel);
                let dz = (at(x, y + 1) - at(x, y + SIDE - 1)) / (2.0 * pixel);
                let n = (1.0 + dx * dx + dz * dz).sqrt();
                // What lies lower than all around it gets less of the sky.
                let mut around = 0.0;
                for (a, b) in [(4, 0), (0, 4), (SIDE - 4, 0), (0, SIDE - 4), (9, 9), (SIDE - 9, 9)]
                {
                    around += (at(x + a, y + b) - self.height[i]).max(0.0);
                }
                let open = 1.0 / (1.0 + around / 6.0 / (pixel * 5.0));
                let [r, g, b] = self.colour[i];
                colour.push([byte(r), byte(g), byte(b), byte((self.height[i] - lo) / span)]);
                relief.push([
                    byte(-dx / n * 0.5 + 0.5),
                    byte(-dz / n * 0.5 + 0.5),
                    byte(self.rough[i]),
                    byte(open),
                ]);
            }
        }
    }
}

struct Blade {
    long: f32,
    wide: f32,
    turn: f32,
    bend: f32,
    /// 1: it ends in a point; 0: it is as wide there.
    point: f32,
    low: f32,
    high: f32,
    colour: [f32; 3],
    rough: f32,
}

fn round(c: &mut Chance) -> f32 {
    c.next() * std::f32::consts::TAU
}

/// Blades of grass in some tones of green, some of them dry.
fn grass(c: &mut Chance, long: [f32; 2], dry: f32) -> Blade {
    let green = mix([0.165, 0.235, 0.070], [0.385, 0.470, 0.165], c.next().powf(1.3));
    let old = mix([0.42, 0.37, 0.19], [0.60, 0.54, 0.32], c.next());
    let colour = if c.next() < dry { old } else { green };
    let long = c.between(long[0], long[1]);
    Blade {
        long,
        wide: c.between(0.003, 0.006),
        turn: round(c),
        bend: c.between(-0.3, 0.3),
        point: 1.0,
        low: c.between(0.0, 0.012),
        high: c.between(0.4, 1.0) * long * 0.55,
        colour,
        rough: 0.72,
    }
}

fn draw(kind: usize) -> Sheet {
    let m = METRES[kind];
    let soil = |u: f32, v: f32| {
        let a = many(u, v, 5, 6, 11);
        let b = many(u, v, 40, 4, 23);
        (mix([0.150, 0.110, 0.075], [0.330, 0.255, 0.175], a * 0.6 + b * 0.4), b * 0.012 + a * 0.02)
    };
    match super::KINDS[kind] {
        "lawn" => {
            let mut s = Sheet::new(m, |u, v| {
                let (c, h) = soil(u, v);
                (mix(times(c, 0.6), [0.12, 0.17, 0.05], 0.6), h * 0.2, 0.9)
            });
            s.throw(52_000, 71, |c| grass(c, [0.025, 0.06], 0.05));
            s
        }
        "meadow" => {
            let mut s = Sheet::new(m, |u, v| {
                let (c, h) = soil(u, v);
                (mix(times(c, 0.7), [0.15, 0.17, 0.06], 0.4), h * 0.3, 0.9)
            });
            s.throw(46_000, 73, |c| grass(c, [0.05, 0.16], 0.24));
            s.throw(420, 74, |c| {
                let tone = [[0.93, 0.92, 0.86], [0.92, 0.78, 0.18], [0.62, 0.45, 0.78]];
                let colour = tone[(c.next() * 2.999) as usize];
                let wide = c.between(0.012, 0.022);
                Blade {
                    long: wide,
                    wide,
                    turn: round(c),
                    bend: 0.0,
                    point: 0.3,
                    low: 0.11,
                    high: 0.12,
                    colour,
                    rough: 0.7,
                }
            });
            s
        }
        "field" => {
            // Ploughed: furrows with what is left of the straw.
            let mut s = Sheet::new(m, |u, v| {
                let (c, h) = soil(u, v);
                let bent = u + (many(u, v, 3, 3, 5) - 0.5) * 0.012;
                let row = (bent * 14.0).rem_euclid(1.0);
                let up = (row * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                let (_, _, clod) = cells(u, v, 46, 9);
                let lump = (clod >> 16 & 0xff) as f32 / 255.0 * step(0.2, 0.9, up);
                let tone = 0.62 + up * 0.42 + lump * 0.12;
                (times(c, tone), h + up * 0.075 + lump * 0.018, 0.95)
            });
            s.throw(5200, 75, |c| Blade {
                long: c.between(0.05, 0.16),
                wide: 0.007,
                turn: round(c),
                bend: 0.02,
                point: 0.0,
                low: 0.07,
                high: 0.11,
                colour: mix([0.52, 0.42, 0.24], [0.74, 0.64, 0.42], c.next()),
                rough: 0.8,
            });
            s
        }
        "forest" => {
            let mut s = Sheet::new(m, |u, v| {
                let (c, h) = soil(u, v);
                (times(c, 0.62), h, 0.95)
            });
            // Needles, twigs, leaves of last year, a little moss.
            s.throw(16_000, 81, |c| Blade {
                long: c.between(0.02, 0.05),
                wide: 0.005,
                turn: round(c),
                bend: 0.1,
                point: 0.2,
                low: 0.004,
                high: c.between(0.012, 0.03),
                colour: mix([0.23, 0.15, 0.08], [0.42, 0.29, 0.16], c.next()),
                rough: 0.85,
            });
            s.throw(5200, 82, |c| {
                let wide = c.between(0.02, 0.045);
                Blade {
                    long: wide * c.between(1.3, 2.0),
                    wide,
                    turn: round(c),
                    bend: c.between(-0.15, 0.15),
                    point: 0.9,
                    low: c.between(0.01, 0.03),
                    high: c.between(0.02, 0.05),
                    colour: mix([0.28, 0.165, 0.08], [0.56, 0.37, 0.18], c.next()),
                    rough: 0.75,
                }
            });
            s.throw(5000, 83, |c| {
                let b = grass(c, [0.02, 0.06], 0.1);
                Blade { colour: times(b.colour, 0.75), ..b }
            });
            s
        }
        "earth" => {
            let mut s = Sheet::new(m, |u, v| {
                let (c, h) = soil(u, v);
                let (d, e, id) = cells(u, v, 26, 31);
                let stone = f32::from(u8::from(id >> 20 & 7 == 0)) * step(0.05, 0.25, e - d);
                let grey =
                    mix([0.36, 0.33, 0.29], [0.52, 0.49, 0.44], (id >> 8 & 0xff) as f32 / 255.0);
                (mix(times(c, 1.12), grey, stone), h * 1.5 + stone * 0.022, 0.93 - stone * 0.1)
            });
            s.throw(1400, 84, |c| grass(c, [0.02, 0.05], 0.5));
            s
        }
        "sand" => Sheet::new(m, |u, v| {
            let bent = v + (many(u, v, 4, 4, 41) - 0.5) * 0.16;
            let wave = (bent * 26.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5;
            let calm = step(0.3, 0.7, many(u, v, 3, 3, 43));
            let grain = many(u, v, 160, 2, 47);
            let much = wave * (1.0 - calm * 0.8);
            let c = mix([0.70, 0.60, 0.44], [0.86, 0.77, 0.60], grain * 0.7 + much * 0.3);
            (c, much * 0.011 + grain * 0.003, 0.88)
        }),
        "rock" => Sheet::new(m, |u, v| {
            // Planes of three sizes, wider than high as the layers lie, and
            // no two of them straight.
            let bend = [many(u, v, 3, 5, 51) - 0.5, many(u, v, 3, 5, 52) - 0.5];
            let (x, y) = (u + bend[0] * 0.16, v + bend[1] * 0.12);
            let (large, _, _) = broken(x, y, [3, 6], 53);
            let (middle, gap, id) = broken(x + large * 0.02, y, [8, 17], 54);
            let (small, _, _) = broken(x, y + middle * 0.01, [27, 46], 55);
            let fine = many(u, v, 24, 6, 57);
            let slow = many(u, v, 3, 4, 58);
            let own = (id >> 9 & 0xff) as f32 / 255.0;
            let layer = many(0.3, y + bend[0] * 0.05, 9, 5, 59);
            let tone = 0.30 + slow * 0.16 + fine * 0.20 + own * 0.06 + layer * 0.10;
            let warm = 0.03 + 0.05 * layer;
            let c = [tone * (1.0 + warm), tone, tone * (1.0 - warm * 1.6)];
            // Lichen in spots, moss where water stays.
            let spots = step(0.63, 0.70, many(u, v, 11, 5, 60)) * 0.30;
            let c = mix(c, [0.60, 0.60, 0.50], spots);
            let moss =
                step(0.60, 0.74, many(u, v, 4, 5, 61)) * (0.25 + 0.4 * step(0.1, -0.3, middle));
            let c = mix(c, [0.20, 0.23, 0.10], moss);
            let split = 1.0 - (1.0 - step(0.0, 0.05, gap)) * step(0.45, 0.65, many(u, v, 6, 3, 62));
            let h = large * 0.16 + middle * 0.05 + small * 0.013 + fine * 0.022;
            (times(c, 0.72 + 0.28 * split), h - (1.0 - split) * 0.03, 0.88)
        }),
        "gravel" => Sheet::new(m, |u, v| {
            let mut best = ([0.20, 0.18, 0.155], 0.0, 0.95);
            // Stones of three sizes, the larger ones on the others.
            for (n, seed, up) in [(110, 91, 0.004), (64, 92, 0.009), (38, 93, 0.013)] {
                let (d, e, id) = cells(u, v, n, seed);
                let there = n == 110 || id >> 18 & 3 != 0;
                let dome = (1.0 - (d / 0.62).powi(2)).max(0.0) * step(0.0, 0.16, e - d);
                let h = up * dome.sqrt() + up * 0.5;
                if there && dome > 0.02 && h > best.1 {
                    let k = (id >> 8 & 0xff) as f32 / 255.0;
                    let warm = (id >> 24 & 0xff) as f32 / 255.0;
                    let grey = 0.36 + 0.34 * k;
                    let c = [grey * (1.0 + 0.10 * warm), grey, grey * (0.96 - 0.12 * warm)];
                    best = (times(c, 0.72 + 0.28 * dome), h, 0.8);
                }
            }
            best
        }),
        "paving" => Sheet::new(m, |u, v| {
            // Slabs of 60 by 40 cm, each row half a slab on.
            let (rows, across) = (9.0, 6.0);
            let row = (v * rows).floor();
            let x = u * across + f32::from(u8::from(row as i32 % 2 != 0)) * 0.5;
            let (a, b) = (x.rem_euclid(1.0) * 0.6, (v * rows).rem_euclid(1.0) * 0.4);
            let edge = a.min(0.6 - a).min(b).min(0.4 - b);
            let id = hash((x.floor() as i32).rem_euclid(6), row as i32, 97);
            let k = (id & 0xff) as f32 / 255.0;
            let fine = many(u, v, 60, 4, 99);
            let slab = step(0.003, 0.008, edge);
            let tone = 0.52 + k * 0.10 + (fine - 0.5) * 0.10;
            let c = mix([0.24, 0.22, 0.19], [tone * 1.02, tone, tone * 0.955], slab);
            let tilt = ((id >> 8 & 0xff) as f32 / 255.0 - 0.5) * 0.004 * (a - 0.3);
            (c, slab * 0.008 + tilt + fine * 0.0012, 0.86 - slab * 0.10)
        }),
        "concrete" => Sheet::new(m, |u, v| {
            let (a, b) = ((u * 2.0).rem_euclid(1.0) * 3.0, (v * 2.0).rem_euclid(1.0) * 3.0);
            let edge = a.min(3.0 - a).min(b).min(3.0 - b);
            let joint = 1.0 - step(0.004, 0.012, edge);
            let cloud = many(u, v, 4, 6, 101);
            let fine = many(u, v, 130, 2, 103);
            let tone = 0.56 + (cloud - 0.5) * 0.20 + (fine - 0.5) * 0.08;
            let c = mix([tone * 1.01, tone, tone * 0.965], [0.20, 0.19, 0.18], joint);
            (c, -joint * 0.008 + fine * 0.0012 + cloud * 0.001, 0.82)
        }),
        // Asphalt: small stones in black, worn grey.
        _ => Sheet::new(m, |u, v| {
            let (d, e, id) = cells(u, v, 190, 111);
            let k = (id >> 8 & 0xff) as f32 / 255.0;
            let stone = step(0.02, 0.2, e - d) * step(0.75, 0.3, d);
            let worn = many(u, v, 5, 5, 113);
            let tone = 0.215 + stone * (0.06 + 0.15 * k * k) + (worn - 0.5) * 0.07;
            ([tone, tone * 0.995, tone * 0.985], stone * 0.003 * (0.5 + k), 0.86 - stone * 0.08)
        }),
    }
}

/// A kind's number, its colours and its relief.
type Made = (usize, Vec<[u8; 4]>, Vec<[u8; 4]>);

impl Surfaces {
    fn draw() -> Self {
        let kinds: Vec<usize> = (1..super::KINDS.len()).collect();
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6));
        let mut made: Vec<Made> = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..threads)
                .map(|t| {
                    let kinds = &kinds;
                    scope.spawn(move || {
                        let own = kinds.iter().skip(t).step_by(threads);
                        own.map(|k| {
                            let (mut colour, mut relief) = (Vec::new(), Vec::new());
                            draw(*k).done(&mut colour, &mut relief);
                            (*k, colour, relief)
                        })
                        .collect::<Vec<_>>()
                    })
                })
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).flatten().collect()
        });
        made.sort_by_key(|m| m.0);
        let mut all = Self { colour: Vec::new(), relief: Vec::new() };
        for (_, colour, relief) in made {
            all.colour.extend(colour);
            all.relief.extend(relief);
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_picture_without_a_seam() {
        let all = &*SURFACES;
        let n = SIDE * SIDE;
        assert_eq!(all.colour.len(), n * (super::super::KINDS.len() - 1));
        assert_eq!(all.relief.len(), all.colour.len());
        for (k, picture) in all.colour.chunks(n).enumerate() {
            // Over the edge it changes no more than within.
            let step = |a: usize, b: usize| {
                (0..3).map(|c| u64::from(picture[a][c].abs_diff(picture[b][c]))).sum::<u64>()
            };
            let mean = |a: usize, b: usize| {
                (0..SIDE).map(|y| step(y * SIDE + a, y * SIDE + b)).sum::<u64>()
            };
            let within = (1..9).map(|i| mean(i * 50, i * 50 + 1)).max().unwrap_or(0);
            let over = mean(SIDE - 1, 0);
            let name = super::super::KINDS[k + 1];
            assert!(over <= within * 3 / 2 + 1500, "{name}: {over} over the seam, {within} within");
            if let Ok(dir) = std::env::var("LAND_PICTURES") {
                let rgb: Vec<u8> = picture.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
                let side = SIDE as u32;
                image::save_buffer(
                    format!("{dir}/{name}.png"),
                    &rgb,
                    side,
                    side,
                    image::ExtendedColorType::Rgb8,
                )
                .unwrap();
            }
        }
    }
}
