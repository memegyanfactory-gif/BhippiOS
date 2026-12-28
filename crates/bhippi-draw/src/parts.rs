//! Parts with a joint: a layer that turns about a point, moves with the
//! layer it hangs on, and stands in every frame between two set poses.
//! A part has one drawing, in its resting place, for all frames.

use std::collections::BTreeMap;

/// How a part stands: degrees clockwise from its resting place, its joint
/// moved by so much, how many times its size, and whether it is seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub turn: f32,
    /// Degrees more at the tip than at the joint.
    pub bend: f32,
    pub by: [f32; 2],
    pub size: f32,
    pub shown: bool,
}

impl Default for Pose {
    fn default() -> Self {
        Self { turn: 0.0, bend: 0.0, by: [0.0; 2], size: 1.0, shown: true }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The point it turns about, in the resting picture.
    pub joint: [f32; 2],
    /// The layer it hangs on.
    pub on: Option<String>,
    /// Its far end, in the resting picture.
    pub tip: Option<[f32; 2]>,
    /// After the last pose comes the first again.
    pub cycle: bool,
    pub poses: BTreeMap<usize, Pose>,
}

/// One part in one frame, in the picture's pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub name: String,
    pub on: Option<String>,
    pub joint: [f32; 2],
    pub tip: Option<[f32; 2]>,
    /// Degrees clockwise from its resting place, with all it hangs on.
    pub turn: f32,
}

/// An affine map: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Map(pub [f64; 6]);

impl Map {
    pub const STAY: Map = Map([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn transform(self) -> tiny_skia::Transform {
        let [a, b, c, d, e, f] = self.0.map(|v| v as f32);
        tiny_skia::Transform::from_row(a, b, c, d, e, f)
    }

    /// Degrees it turns by.
    pub fn turn(self) -> f64 {
        self.0[1].atan2(self.0[0]).to_degrees()
    }

    /// Turned and scaled about `about`, which then goes to `to`.
    pub fn about(about: [f64; 2], to: [f64; 2], turn: f64, size: [f64; 2]) -> Self {
        let (s, c) = turn.to_radians().sin_cos();
        let [a, b, c2, d] = [c * size[0], s * size[0], -s * size[1], c * size[1]];
        Map([
            a,
            b,
            c2,
            d,
            to[0] - a * about[0] - c2 * about[1],
            to[1] - b * about[0] - d * about[1],
        ])
    }

    /// First `inner`, then this.
    pub fn after(self, inner: Map) -> Self {
        let ([a, b, c, d, e, f], [p, q, r, s, t, u]) = (self.0, inner.0);
        Map([
            a * p + c * q,
            b * p + d * q,
            a * r + c * s,
            b * r + d * s,
            a * t + c * u + e,
            b * t + d * u + f,
        ])
    }

    pub fn put(self, p: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * p[0] + c * p[1] + e, b * p[0] + d * p[1] + f]
    }

    pub fn back(self) -> Option<Map> {
        let [a, b, c, d, e, f] = self.0;
        let k = a * d - b * c;
        (k.abs() > 1e-12)
            .then(|| Map([d / k, -b / k, -c / k, a / k, (c * f - d * e) / k, (b * e - a * f) / k]))
    }
}

/// The value at `x` on a smooth way through keys (place, value) in order. It
/// never goes past a key: where the way turns back or stops, it is level
/// (Fritsch and Butland's rule). With `round` the way starts again after so
/// much; without it the first and last values are held.
pub fn between(keys: &[(f32, f32)], x: f32, round: Option<f32>) -> f32 {
    let (n, Some((first, last))) = (keys.len(), keys.first().zip(keys.last())) else { return 0.0 };
    if n == 1 || (round.is_none() && (x <= first.0 || x >= last.0)) {
        return if x <= first.0 { first.1 } else { last.1 };
    }
    // The key `i`, which may lie before the first or after the last.
    let at = |i: isize| -> Option<(f32, f32)> {
        let turns = i.div_euclid(n as isize);
        let (f, v) = keys[i.rem_euclid(n as isize) as usize];
        (turns == 0 || round.is_some()).then_some((f + round.unwrap_or(0.0) * turns as f32, v))
    };
    let after = keys.partition_point(|(f, _)| *f <= x) as isize;
    let Some(((x1, from), (x2, to))) = at(after - 1).zip(at(after)) else { return last.1 };
    let (h, t) = (x2 - x1, (x - x1) / (x2 - x1));
    let slope = (to - from) / h;
    let lean = |s: Option<(f32, f32)>| match s {
        Some((o, g)) if o * slope > 0.0 => {
            let (w1, w2) = (2.0 * h + g, h + 2.0 * g);
            (w1 + w2) / (w1 / o + w2 / slope)
        }
        _ => 0.0,
    };
    let m1 = lean(at(after - 2).map(|(x0, v)| ((from - v) / (x1 - x0), x1 - x0)));
    let m2 = lean(at(after + 1).map(|(x3, v)| ((v - to) / (x3 - x2), x3 - x2)));
    let (t2, t3) = (t * t, t * t * t);
    from * (2.0 * t3 - 3.0 * t2 + 1.0)
        + m1 * h * (t3 - 2.0 * t2 + t)
        + to * (3.0 * t2 - 2.0 * t3)
        + m2 * h * (t3 - t2)
}

pub(crate) fn wide(p: [f32; 2]) -> [f64; 2] {
    p.map(f64::from)
}
pub(crate) fn slim(p: [f64; 2]) -> [f32; 2] {
    p.map(|v| v as f32)
}

impl Part {
    /// How it stands in a frame of `frames`: as set, or on a smooth way
    /// between the poses beside it, which never swings past either.
    pub fn pose(&self, frame: usize, frames: usize) -> Pose {
        if let Some(p) = self.poses.get(&frame) {
            return *p;
        }
        let (Some((first, _)), Some((last, _))) =
            (self.poses.first_key_value(), self.poses.last_key_value())
        else {
            return Pose::default();
        };
        let round = self.cycle.then(|| (frames as f32).max((last - first) as f32 + 1.0));
        let way = |v: fn(&Pose) -> f32| {
            let keys: Vec<(f32, f32)> = self.poses.iter().map(|(f, p)| (*f as f32, v(p))).collect();
            between(&keys, frame as f32, round)
        };
        // A part shows as at the pose before; in a cycle that may be the last.
        let before = self.poses.range(..=frame).next_back();
        let old =
            if self.cycle { self.poses.last_key_value() } else { self.poses.first_key_value() };
        Pose {
            turn: way(|p| p.turn),
            bend: way(|p| p.bend),
            by: [way(|p| p.by[0]), way(|p| p.by[1])],
            size: way(|p| p.size),
            shown: before.or(old).is_none_or(|(_, p)| p.shown),
        }
    }

    /// From its resting place to where it stands, without what it hangs on.
    pub fn map(&self, p: Pose) -> Map {
        let joint = wide(self.joint);
        let to = [joint[0] + f64::from(p.by[0]), joint[1] + f64::from(p.by[1])];
        Map::about(joint, to, f64::from(p.turn), [f64::from(p.size); 2])
    }
}

/// How two parts, the lower hanging on the upper, bring a tip to a point.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bent {
    pub upper: f64,
    pub lower: f64,
    /// Where the joint between them comes to lie.
    pub elbow: [f64; 2],
}

/// Both ways to bring the tip to `to`, or how far it is and the nearest and
/// furthest it can go. `up` runs from the upper joint to the lower one,
/// `low` from there to the tip, both as drawn and in their size; `from` is
/// where the upper joint stands.
pub(crate) fn bend(
    up: [f64; 2],
    low: [f64; 2],
    from: [f64; 2],
    to: [f64; 2],
) -> Result<[Bent; 2], [f64; 3]> {
    let long = |v: [f64; 2]| v[0].hypot(v[1]);
    let way = |v: [f64; 2]| v[1].atan2(v[0]);
    let far = [to[0] - from[0], to[1] - from[1]];
    let (l1, l2, d) = (long(up), long(low), long(far));
    let (near, most) = ((l1 - l2).abs(), l1 + l2);
    if l1 <= 0.0 || l2 <= 0.0 || d > most + 0.05 || d < near - 0.05 || d <= 0.0 {
        return Err([d, near, most]);
    }
    let open = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0).acos();
    Ok([-open, open].map(|open| {
        let first = way(far) + open;
        let elbow = [from[0] + l1 * first.cos(), from[1] + l1 * first.sin()];
        let upper = (first - way(up)).to_degrees();
        let second = way([to[0] - elbow[0], to[1] - elbow[1]]);
        Bent { upper, lower: (second - way(low)).to_degrees() - upper, elbow }
    }))
}

/// `turn`, written so that it is as near to `old` as it can be: a part goes
/// the short way round between two frames.
pub(crate) fn near(turn: f64, old: f64) -> f64 {
    old + (turn - old + 180.0).rem_euclid(360.0) - 180.0
}
