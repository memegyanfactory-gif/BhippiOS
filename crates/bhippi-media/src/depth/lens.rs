//! What a map of nearness is good for: blur as a lens makes it, haze by
//! distance, layers from near to far, and a small move of the camera out of
//! one still picture. In all of them 0 is the farthest place, 1 the nearest.

use bhippi_draw::Pic;
use bhippi_draw::pic::Colour;

use super::near::{even, made, most_near, stretched};
use crate::field::Field;
use crate::planes::{shared, spread};

/// Rows a thread works on at once.
const ROWS: usize = 32;
/// Places looked at for one blurred pixel at most.
const LOOKS: usize = 220;
/// The side of the tiles that say how near anything in them is at most.
const TILE: usize = 8;

/// A picture made pixel by pixel on a few threads.
fn painted(w: usize, h: usize, of: impl Fn(usize, usize) -> [u8; 4] + Sync) -> Pic {
    let rows = shared(h.div_ceil(ROWS), |part| {
        let mut out = Vec::with_capacity(ROWS * w);
        for y in part * ROWS..((part + 1) * ROWS).min(h) {
            out.extend((0..w).map(|x| of(x, y)));
        }
        out
    });
    Pic { w, h, px: rows.concat() }
}

/// What a blur gathers from: light, blur circle and nearness, at one size.
struct Level {
    w: usize,
    h: usize,
    /// Red, green, blue as light (squares), the radius of the blur circle in
    /// pixels of the picture, nearness.
    v: Vec<[f32; 5]>,
}

impl Level {
    fn halved(&self) -> Self {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let v = shared(h.div_ceil(ROWS), |part| {
            let mut out = Vec::with_capacity(ROWS * w);
            for y in part * ROWS..((part + 1) * ROWS).min(h) {
                for x in 0..w {
                    let of = |k: usize| {
                        let (x, y) = (2 * x + (k & 1), 2 * y + (k >> 1));
                        self.v[y.min(self.h - 1) * self.w + x.min(self.w - 1)]
                    };
                    let four = [of(0), of(1), of(2), of(3)];
                    out.push(std::array::from_fn(|n| four.iter().map(|c| c[n]).sum::<f32>() / 4.0));
                }
            }
            out
        });
        Self { w, h, v: v.concat() }
    }
}

/// Blur as a lens makes it that is focused on `focus`. A lens blurs by the
/// difference of 1 / distance, which is just what nearness is: what is
/// `focus` away from it by the whole range becomes a disc of `most` pixels
/// radius. Light is added as light, so bright points become bright discs.
/// What is sharp in front keeps its edge; what is blurred in front spreads.
pub fn blurred(p: &Pic, near: &Field, focus: f32, most: f32) -> Pic {
    let (w, h) = (p.w, p.h);
    let round = |d: f32| (((d - focus).abs() - 0.012).max(0.0) * most).min(most);
    let first = Level {
        w,
        h,
        v: p.px
            .iter()
            .zip(&near.v)
            .map(|(c, d)| {
                let light = |k: usize| (f32::from(c[k]) / 255.0).powi(2);
                [light(0), light(1), light(2), round(*d), *d]
            })
            .collect(),
    };
    let second = first.halved();
    let third = second.halved();
    let levels = [&first, &second, &third];

    // The largest blur circle that can reach a tile.
    const TILE: usize = 16;
    let (tw, th) = (w.div_ceil(TILE), h.div_ceil(TILE));
    let mut own = Field::new(tw, th);
    for (i, v) in first.v.iter().enumerate() {
        let o = &mut own.v[i / w / TILE * tw + i % w / TILE];
        *o = o.max(v[3]);
    }
    let far = (most / TILE as f32).ceil() as usize;
    let reach = made(tw, th, |x, y| {
        let mut out = 0f32;
        for j in y.saturating_sub(far)..(y + far + 1).min(th) {
            for i in x.saturating_sub(far)..(x + far + 1).min(tw) {
                let apart = |a: usize, b: usize| (a.abs_diff(b).max(1) - 1) as f32 * TILE as f32;
                let c = own.v[j * tw + i];
                if c > out && apart(x, i).hypot(apart(y, j)) <= c {
                    out = c;
                }
            }
        }
        out
    });

    // Places spread evenly over a disc, from its middle outwards.
    let spiral: Vec<[f32; 2]> = (0..LOOKS)
        .map(|i| {
            let a = i as f32 * 2.399_963;
            [a.cos(), a.sin()]
        })
        .collect();
    painted(w, h, |x, y| {
        let at = y * w + x;
        let own = first.v[at];
        let widest = reach.v[y / TILE * tw + x / TILE];
        if widest < 0.4 {
            return p.px[at];
        }
        let widest = widest + 0.7;
        let surface = std::f32::consts::PI * widest * widest;
        let n = ((surface / 1.2) as usize).clamp(12, LOOKS);
        // One place stands for so many pixels.
        let each = surface / n as f32;
        let level = levels[if each < 3.0 { 0 } else { 1 + usize::from(each >= 12.0) }];
        let scale = level.w as f32 / w as f32;
        let circle = |r: f32| 1.0 / (std::f32::consts::PI * (r * r).max(0.32));
        let (mut front, mut rest) = ([0f32; 4], [0f32; 4]);
        for (i, way) in spiral[..n].iter().enumerate() {
            let r = widest * ((i as f32 + 0.5) / n as f32).sqrt();
            let (u, v) = (x as f32 + 0.5 + r * way[0], y as f32 + 0.5 + r * way[1]);
            if u < 0.0 || v < 0.0 || u >= w as f32 || v >= h as f32 {
                continue;
            }
            let (i, j) = ((u * scale) as usize, (v * scale) as usize);
            let q = &level.v[j.min(level.h - 1) * level.w + i.min(level.w - 1)];
            // What lies in front spreads by its own circle; what lies behind
            // is seen through this pixel's own.
            let before = even(0.015, 0.05, q[4] - own[4]);
            let behind = even(0.015, 0.05, own[4] - q[4]);
            let c = q[3] + (own[3] - q[3]) * behind;
            let k = (c + 0.5 - r).clamp(0.0, 1.0) * circle(c) * each;
            for (sum, share) in [(&mut front, k * before), (&mut rest, k * (1.0 - before))] {
                (0..3).for_each(|n| sum[n] += q[n] * share);
                sum[3] += share;
            }
        }
        // The pixel itself is always among the rest.
        let own_share = 0.35 * circle(own[3]);
        (0..3).for_each(|n| rest[n] += own[n] * own_share);
        rest[3] += own_share;
        let over = front[3].min(1.0);
        let c: [f32; 3] = std::array::from_fn(|n| {
            let front = if front[3] > 1e-6 { front[n] / front[3] } else { 0.0 };
            let v = front * over + rest[n] / rest[3] * (1.0 - over);
            v.max(0.0).sqrt() * 255.0
        });
        // Where hardly anything is blurred the picture stays as it is.
        let k = even(0.4, 1.2, widest - 0.7);
        let old = p.px[at];
        let mix = |n: usize| {
            let v = f32::from(old[n]) + (c[n] - f32::from(old[n])) * k;
            v.round().clamp(0.0, 255.0) as u8
        };
        [mix(0), mix(1), mix(2), old[3]]
    })
}

/// Haze: the farther, the more of its colour. `much` is how much of the
/// farthest place it hides, 0 to 1; `shift` is what has to be added to a
/// nearness to make it 1 / distance.
pub fn hazed(p: &Pic, near: &Field, much: f32, colour: [f32; 3], shift: f32) -> Pic {
    let far = 1.0 / shift.max(1e-3);
    let thick = -(1.0 - much.clamp(0.0, 0.995)).ln() / far;
    painted(p.w, p.h, |x, y| {
        let i = y * p.w + x;
        let clear = (-thick / (near.v[i].max(0.0) + shift).max(1e-3)).exp();
        let c = p.px[i];
        let one = |k: usize| {
            let v = f32::from(c[k]) * clear + colour[k] * (1.0 - clear);
            v.round().clamp(0.0, 255.0) as u8
        };
        [one(0), one(1), one(2), c[3]]
    })
}

/// The colour haze would have here: that of the farthest part, lighter.
pub fn haze_colour(p: &Pic, near: &Field) -> [f32; 3] {
    let far = near.part(0.12);
    let (mut sum, mut n) = ([0f64; 3], 0.0);
    for (c, _) in p.px.iter().zip(&near.v).filter(|(_, d)| **d <= far) {
        (0..3).for_each(|k| sum[k] += f64::from(c[k]));
        n += 1.0;
    }
    sum.map(|v| {
        let v = (v / f64::max(n, 1.0)) as f32;
        v + (225.0 - v).max(0.0) * 0.55
    })
}

/// Nearness as it is shown and parted: what is far away gets more of the
/// steps, since a near thing alone would take them all.
pub fn opened(near: f32) -> f32 {
    near.max(0.0).sqrt()
}

/// Where nearness falls into `parts` groups: the limits between them, from
/// far to near. The groups are as even in themselves as can be.
pub fn limits(near: &Field, parts: usize) -> Vec<f32> {
    const STEPS: usize = 128;
    let mut many = [0f64; STEPS];
    for v in &near.v {
        many[((opened(*v) * STEPS as f32) as usize).min(STEPS - 1)] += 1.0;
    }
    // Sums from the left, so that any group's spread is known at once.
    let (mut n, mut s, mut q) = (vec![0.0], vec![0.0], vec![0.0]);
    for (i, m) in many.iter().enumerate() {
        let v = (i as f64 + 0.5) / STEPS as f64;
        n.push(n[i] + m);
        s.push(s[i] + m * v);
        q.push(q[i] + m * v * v);
    }
    let cost = |a: usize, b: usize| {
        let (m, s, q) = (n[b] - n[a], s[b] - s[a], q[b] - q[a]);
        if m < 1.0 { 0.0 } else { q - s * s / m }
    };
    let parts = parts.max(1);
    let mut best = vec![vec![(f64::MAX, 0usize); STEPS + 1]; parts + 1];
    best[0][0].0 = 0.0;
    for k in 1..=parts {
        for b in 1..=STEPS {
            for a in 0..b {
                let c = best[k - 1][a].0 + cost(a, b);
                if c < best[k][b].0 {
                    best[k][b] = (c, a);
                }
            }
        }
    }
    let (mut out, mut b) = (Vec::new(), STEPS);
    for k in (2..=parts).rev() {
        b = best[k][b].1;
        // In the middle of the empty stretch, if there is one.
        let (mut lo, mut hi) = (b, b);
        while lo > 1 && many[lo - 1] < 1.0 {
            lo -= 1;
        }
        while hi + 1 < STEPS && many[hi] < 1.0 {
            hi += 1;
        }
        out.push(((lo + hi) as f32 / 2.0 / STEPS as f32).powi(2));
    }
    out.reverse();
    out
}

/// How far the colours of two things are mixed where they meet, in pixels.
fn rim(w: usize, h: usize) -> usize {
    (w.max(h) / 400).max(2)
}

/// A picture without what is nearer than `limit`: what lay behind it is
/// carried on from round it. With it how near each place is then.
pub fn behind(p: &Pic, near: &Field, limit: f32) -> (Pic, Field) {
    let (w, h) = (p.w, p.h);
    // The edge of what is taken away is mixed with it: a little more goes.
    let hidden = most_near(near, rim(w, h), f32::max);
    let mut v: Vec<([f32; 4], f32)> = (0..w * h)
        .map(|i| {
            let c = p.px[i];
            let known = if hidden.v[i] < limit { 1.0 } else { 0.0 };
            let of = |k: usize| f32::from(c[k]);
            ([of(0), of(1), of(2), near.v[i].min(limit)], known)
        })
        .collect();
    if v.iter().all(|v| v.1 == 0.0) {
        return (p.clone(), near.clone());
    }
    let known: Vec<bool> = v.iter().map(|v| v.1 > 0.0).collect();
    spread(&mut v, w, h);
    let px = (0..w * h).map(|i| {
        if known[i] {
            return p.px[i];
        }
        let c = v[i].0.map(|v| v.round().clamp(0.0, 255.0) as u8);
        [c[0], c[1], c[2], 255]
    });
    let px = px.collect();
    (Pic { w, h, px }, Field { w, h, v: v.iter().map(|v| v.0[3]).collect() })
}

/// What is nearer than `limit`, cut out of a picture; `back` is what lies
/// behind it. The rim, where the colours of both are mixed, is parted between
/// them, so that both laid on each other are the picture again.
fn cut(p: &Pic, back: &mut Pic, near: &Field, limit: f32) -> Pic {
    /// Levels, squared: nearer colours than that do not tell what is what, and
    /// the map decides.
    const ALIKE: f32 = 300.0;
    let (w, h) = (p.w, p.h);
    let [least, most] = [f32::min, f32::max].map(|f| most_near(near, rim(w, h), f));
    let of = |c: &Colour| [0, 1, 2].map(|k| f32::from(c[k]));
    // Its own colour, carried on from inside; what is thin is all rim.
    let mut own: Vec<([f32; 3], f32)> = (0..w * h)
        .map(|i| {
            let known = if least.v[i] >= limit {
                1.0
            } else if near.v[i] >= limit {
                0.02
            } else {
                0.0
            };
            (of(&p.px[i]), known)
        })
        .collect();
    spread(&mut own, w, h);
    let mut out = p.clone();
    for i in (0..w * h).filter(|i| least.v[*i] < limit) {
        if most.v[i] < limit {
            out.px[i][3] = 0;
            continue;
        }
        let (c, n, f) = (of(&p.px[i]), own[i].0, of(&back.px[i]));
        let start = [if near.v[i] >= limit { ALIKE } else { 0.0 }, ALIKE];
        let [up, down] = (0..3).fold(start, |[up, down], k| {
            let wide = n[k] - f[k];
            [up + (c[k] - f[k]) * wide, down + wide * wide]
        });
        let a = (up / down).clamp(0.0, 1.0);
        let a = (a * 255.0).round() / 255.0;
        let whole = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        // The side that has more of it takes what is left over.
        let [mut fore, mut rear] = [n, f];
        for k in 0..3 {
            if a >= 0.5 {
                fore[k] = (c[k] - (1.0 - a) * f[k]) / a;
            } else {
                rear[k] = (c[k] - a * n[k]) / (1.0 - a);
            }
        }
        let [r, g, b] = fore.map(whole);
        out.px[i] = [r, g, b, whole(f32::from(p.px[i][3]) * a)];
        let [r, g, b] = rear.map(whole);
        back.px[i] = [r, g, b, back.px[i][3]];
    }
    out
}

/// The picture cut at `limits` into layers, the nearest first. Each one holds
/// what lies between two limits; behind a nearer layer it goes on, so that
/// they can be moved against each other.
pub fn layers(p: &Pic, near: &Field, limits: &[f32]) -> Vec<Pic> {
    let mut out = Vec::new();
    let (mut rest, mut depth) = (p.clone(), near.clone());
    for limit in limits.iter().rev() {
        let (mut back, far) = behind(&rest, &depth, *limit);
        out.push(cut(&rest, &mut back, &depth, *limit));
        (rest, depth) = (back, far);
    }
    out.push(rest);
    out
}

/// A still picture with what lies behind its nearest things, ready to be
/// seen from beside.
pub struct Still {
    front: Pic,
    back: Pic,
    near: [Field; 2],
    /// Tile by tile the nearest there is, of both.
    most: [Field; 2],
    focus: f32,
}

impl Still {
    pub fn new(p: &Pic, near: &Field, focus: f32) -> Self {
        // Steps are given to the far side, so that no rim of it moves along.
        let r = (p.w.max(p.h) / 640).max(1);
        let near = most_near(near, r, f32::max);
        let small = stretched(&near, p.w.div_ceil(4), p.h.div_ceil(4));
        let limit = limits(&small, 2).first().copied().unwrap_or(0.5);
        let (back, far) = behind(p, &near, limit);
        let near = [near, far];
        let most = near.each_ref().map(|f| {
            made(f.w.div_ceil(TILE), f.h.div_ceil(TILE), |x, y| {
                let (x, y) = (x * TILE, y * TILE);
                let row = |r: usize| &f.v[r * f.w + x..r * f.w + (x + TILE).min(f.w)];
                (y..(y + TILE).min(f.h)).flat_map(row).copied().fold(0.0, f32::max)
            })
        });
        Self { front: p.clone(), back, near, most, focus }
    }

    /// Seen from a camera moved by `go`: how far the nearest place moves
    /// against the focus, in pixels to the right and down, and how much larger
    /// it becomes.
    pub fn seen(&self, go: [f32; 3]) -> Pic {
        const STEPS: usize = 48;
        let (w, h) = (self.front.w, self.front.h);
        let middle = [w as f32 / 2.0, h as f32 / 2.0];
        // Where a place that is `d` near comes from.
        let from = |x: f32, y: f32, d: f32| {
            let k = d - self.focus;
            let zoom = 1.0 + go[2] * k;
            [
                (x - middle[0] - go[0] * k) / zoom + middle[0],
                (y - middle[1] - go[1] * k) / zoom + middle[1],
            ]
        };
        // How far a place can have come at most, a little more for safety.
        let reach = [-self.focus - 0.05, 1.05 - self.focus].map(|k| {
            let zoom = 1.0 + go[2] * k;
            let own = go[0].abs().max(go[1].abs()) * k.abs() / zoom;
            own + (1.0 / zoom - 1.0).abs() * middle[0].max(middle[1])
        });
        let tiles = ((reach[0].max(reach[1]) + 2.0) / TILE as f32).ceil() as usize;
        let most = self.most.each_ref().map(|f| most_near(f, tiles, f32::max));
        painted(w, h, |x, y| {
            // Nothing that is nearer than this can be seen here.
            let most = most.each_ref().map(|f| f.v[y / TILE * f.w + x / TILE]);
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let near = |s: usize, d: f32| {
                let [u, v] = from(x, y, d);
                let f = &self.near[s];
                f.at(f64::from(u), f64::from(v))
            };
            // From near to far until the surface is met.
            let met = |s: usize| {
                let first = ((1.0 - most[s]) * STEPS as f32).max(0.0) as usize;
                let mut before = 1.0 - (first as f32 - 1.0) / STEPS as f32;
                for i in first..=STEPS + 1 {
                    let d = 1.0 - i as f32 / STEPS as f32;
                    if near(s, d) >= d {
                        let (mut lo, mut hi) = (d, before);
                        for _ in 0..5 {
                            let m = (lo + hi) / 2.0;
                            if near(s, m) >= m { lo = m } else { hi = m }
                        }
                        // On a surface the map is met; at a step it is jumped.
                        return (lo, near(s, lo) - lo);
                    }
                    before = d;
                }
                (0.0, 0.0)
            };
            let (d, jump) = met(0);
            let (s, d) = if jump < 0.06 { (0, d) } else { (1, met(1).0) };
            let [u, v] = from(x, y, d);
            let pic = if s == 0 { &self.front } else { &self.back };
            let (i, k) = crate::planes::corners(w, h, u - 0.5, v - 0.5);
            let c: [f32; 4] =
                std::array::from_fn(|n| (0..4).map(|j| f32::from(pic.px[i[j]][n]) * k[j]).sum());
            c.map(|v| v.round().clamp(0.0, 255.0) as u8)
        })
    }
}

/// A map as a picture: gray, near is white.
pub fn gray(near: &Field) -> Pic {
    let one = |v: &f32| {
        let v = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        [v, v, v, 255]
    };
    Pic { w: near.w, h: near.h, px: near.v.iter().map(one).collect() }
}

/// The same in heat colours, near is bright.
pub fn hot(near: &Field) -> Pic {
    let one = |v: &f32| -> Colour { crate::chart::heat(opened(*v)) };
    Pic { w: near.w, h: near.h, px: near.v.iter().map(one).collect() }
}
