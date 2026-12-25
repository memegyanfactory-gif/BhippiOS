//! How much light reaches a place on a person: eye corners, nostrils and the
//! folds of an ear are dark because skin stands in front of them.

use crate::data::Quad;
use crate::math::*;
use crate::surface::triangles;

const SIDE: usize = 384;
const WAYS: usize = 96;

/// What is nearest, seen from one side.
struct Seen {
    way: V3,
    right: V3,
    up: V3,
    near: Vec<f32>,
}

/// The skin seen from all round, in a ball round `middle`.
pub(crate) struct Light {
    middle: V3,
    reach: f32,
    seen: Vec<Seen>,
}

impl Light {
    pub fn new(points: &[V3], quads: &[Quad], middle: V3, reach: f32) -> Self {
        let scale = SIDE as f32 * 0.5 / reach;
        let mut seen = Vec::with_capacity(WAYS);
        for i in 0..WAYS {
            // Even steps over a ball.
            let y = 1.0 - (i as f32 + 0.5) / WAYS as f32 * 2.0;
            let turn = i as f32 * 2.399_963;
            let flat = (1.0 - y * y).sqrt();
            let way = [flat * turn.cos(), y, flat * turn.sin()];
            let right =
                unit(cross(if y.abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, way));
            let up = cross(way, right);
            let mut near = vec![f32::MIN; SIDE * SIDE];
            for t in triangles(quads) {
                let c = t.map(|(p, _)| {
                    let p = sub(points[usize::from(p)], middle);
                    let half = SIDE as f32 * 0.5;
                    [dot(p, right) * scale + half, dot(p, up) * scale + half, dot(p, way)]
                });
                let span = |k: usize| {
                    let lo = c[0][k].min(c[1][k]).min(c[2][k]).ceil().max(0.0) as usize;
                    let hi = c[0][k].max(c[1][k]).max(c[2][k]).floor();
                    (lo, if hi < 0.0 { 0 } else { (hi as usize + 1).min(SIDE) })
                };
                let ((x0, x1), (y0, y1)) = (span(0), span(1));
                let [a, b, d] = c;
                let area = (b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1]);
                if area.abs() < 1e-9 {
                    continue;
                }
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (px, py) = (x as f32 - a[0], y as f32 - a[1]);
                        let v = (px * (d[1] - a[1]) - (d[0] - a[0]) * py) / area;
                        let w = ((b[0] - a[0]) * py - px * (b[1] - a[1])) / area;
                        if v < 0.0 || w < 0.0 || v + w > 1.0 {
                            continue;
                        }
                        let z = a[2] + (b[2] - a[2]) * v + (d[2] - a[2]) * w;
                        let at = &mut near[y * SIDE + x];
                        *at = at.max(z);
                    }
                }
            }
            seen.push(Seen { way, right, up, near });
        }
        Self { middle, reach, seen }
    }

    pub fn holds(&self, p: V3) -> bool {
        len(sub(p, self.middle)) < self.reach * 0.95
    }

    /// The share of the light round a place that gets there, 0 to 1.
    pub fn open(&self, p: V3, normal: V3) -> f32 {
        let texel = self.reach * 2.0 / SIDE as f32;
        // A little off the skin, so that it does not shade itself.
        let p = sub(add(p, mul(normal, texel * 1.6)), self.middle);
        let (mut got, mut all) = (0.0, 1e-6);
        for s in &self.seen {
            let facing = dot(s.way, normal);
            if facing <= 0.0 {
                continue;
            }
            all += facing;
            let at = |axis: V3| {
                (dot(p, axis) / texel + SIDE as f32 * 0.5).round().clamp(0.0, SIDE as f32 - 1.0)
            };
            let near = s.near[at(s.up) as usize * SIDE + at(s.right) as usize];
            if dot(p, s.way) + texel * 0.5 >= near {
                got += facing;
            }
        }
        got / all
    }
}
