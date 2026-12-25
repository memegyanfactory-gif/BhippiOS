//! The skeleton, what holds each point to it, and the face keys. Bones rest
//! unturned, along the world's axes: a turn about X nods, about Y looks
//! round, about Z leans, whichever bone it is.

use crate::data::Human;
use crate::math::*;

/// A turn: x, y, z, w.
pub(crate) type Turn = [f32; 4];
pub(crate) const STILL: Turn = [0.0, 0.0, 0.0, 1.0];

/// `degrees` about an axis.
pub(crate) fn turn(axis: V3, degrees: f32) -> Turn {
    let (s, c) = (degrees.to_radians() * 0.5).sin_cos();
    let a = unit(axis);
    [a[0] * s, a[1] * s, a[2] * s, c]
}

/// First `b`, then `a`.
pub(crate) fn then(a: Turn, b: Turn) -> Turn {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub(crate) fn turned(q: Turn, v: V3) -> V3 {
    let u = [q[0], q[1], q[2]];
    let t = mul(cross(u, v), 2.0);
    add(add(v, mul(t, q[3])), cross(u, t))
}

/// The shortest turn from one way to another.
pub(crate) fn from_to(a: V3, b: V3) -> Turn {
    let (a, b) = (unit(a), unit(b));
    let c = cross(a, b);
    let q = [c[0], c[1], c[2], 1.0 + dot(a, b)];
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    q.map(|v| v / l)
}

/// The skeleton on this person, in metres.
pub(crate) struct Rig {
    pub names: Vec<String>,
    pub parents: Vec<Option<usize>>,
    pub heads: Vec<V3>,
    pub tails: Vec<V3>,
}

/// Turns and shifts of single bones; the rest stay as they are.
#[derive(Clone, Default)]
pub(crate) struct Pose {
    pub turns: Vec<(usize, Turn)>,
    pub moves: Vec<(usize, V3)>,
}

/// Where a bone has gone: its turn, and its head.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub turn: Turn,
    pub head: V3,
}

impl Rig {
    pub fn new(human: &Human, points: &[V3]) -> Self {
        let amid = |ids: &[u16]| {
            let sum = ids.iter().fold([0.0; 3], |s, i| add(s, points[usize::from(*i)]));
            mul(sum, 1.0 / ids.len().max(1) as f32)
        };
        Self {
            names: human.bones.iter().map(|b| b.name.clone()).collect(),
            parents: human.bones.iter().map(|b| b.parent).collect(),
            heads: human.bones.iter().map(|b| amid(&b.head)).collect(),
            tails: human.bones.iter().map(|b| amid(&b.tail)).collect(),
        }
    }

    pub fn bone(&self, name: &str) -> usize {
        self.names.iter().position(|n| n == name).unwrap_or(0)
    }

    pub fn places(&self, pose: &Pose) -> Vec<Place> {
        let mut out: Vec<Place> = Vec::with_capacity(self.heads.len());
        for (i, parent) in self.parents.iter().enumerate() {
            let own = pose.turns.iter().filter(|t| t.0 == i).fold(STILL, |q, t| then(t.1, q));
            let shift = pose.moves.iter().filter(|m| m.0 == i).fold([0.0; 3], |s, m| add(s, m.1));
            let place = match parent.map(|p| (out[p], self.heads[p])) {
                None => Place { turn: own, head: add(self.heads[i], shift) },
                Some((at, rest)) => Place {
                    turn: then(at.turn, own),
                    head: add(at.head, turned(at.turn, add(sub(self.heads[i], rest), shift))),
                },
            };
            out.push(place);
        }
        out
    }

    /// Where a point held by one bone goes.
    pub fn carry(&self, places: &[Place], bone: usize, p: V3) -> V3 {
        let at = places[bone];
        add(at.head, turned(at.turn, sub(p, self.heads[bone])))
    }

    pub fn skin(&self, places: &[Place], held: &[(u16, f32); 4], p: V3) -> V3 {
        held.iter()
            .filter(|h| h.1 > 0.0)
            .fold([0.0; 3], |s, (b, w)| add(s, mul(self.carry(places, usize::from(*b), p), *w)))
    }
}

/// What a piece's points hang on.
pub(crate) enum Hold {
    /// Each on a mix of the body's points: goes wherever skin goes.
    Skin(Vec<[(u16, f32); 4]>),
    /// Each firmly on one bone.
    Bones(Vec<u16>),
}

/// The four strongest of a mix, summing to one.
fn strongest(mut all: Vec<(u16, f32)>) -> [(u16, f32); 4] {
    all.sort_by_key(|a| a.0);
    all.dedup_by(|b, a| {
        let same = a.0 == b.0;
        if same {
            a.1 += b.1;
        }
        same
    });
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.truncate(4);
    let sum: f32 = all.iter().map(|a| a.1).sum::<f32>().max(1e-9);
    std::array::from_fn(|i| all.get(i).map_or((0, 0.0), |a| (a.0, a.1 / sum)))
}

impl Hold {
    /// The bones that hold each point.
    pub fn bones(&self, human: &Human) -> Vec<[(u16, f32); 4]> {
        match self {
            Self::Bones(b) => b.iter().map(|b| [(*b, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]).collect(),
            Self::Skin(on) => on
                .iter()
                .map(|mix| {
                    let parts = mix.iter().filter(|m| m.1 > 0.0).flat_map(|(p, w)| {
                        human.held[usize::from(*p)].map(|(b, share)| (b, share * w))
                    });
                    strongest(parts.filter(|p| p.1 > 0.0).collect())
                })
                .collect(),
        }
    }
}

/// Which half of the face a movement keeps to.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Both,
    Left,
    Right,
}
use Side::{Both, Left, Right};

/// One of the 52 face keys, as shapes of the data with their strength and
/// side; what bones do is in [`bend`].
type Key = (&'static str, &'static [(&'static str, f32, Side)]);

pub(crate) const KEYS: [Key; 52] = [
    ("eyeBlinkLeft", &[("eye-left-closure", 1.0, Both)]),
    ("eyeLookDownLeft", &[("eye-left-closure", 0.22, Both)]),
    ("eyeLookInLeft", &[]),
    ("eyeLookOutLeft", &[]),
    ("eyeLookUpLeft", &[("eye-left-opened-up", 0.45, Both)]),
    ("eyeSquintLeft", &[("eye-left-slit", 1.0, Both)]),
    ("eyeWideLeft", &[("eye-left-opened-up", 1.0, Both)]),
    ("eyeBlinkRight", &[("eye-right-closure", 1.0, Both)]),
    ("eyeLookDownRight", &[("eye-right-closure", 0.22, Both)]),
    ("eyeLookInRight", &[]),
    ("eyeLookOutRight", &[]),
    ("eyeLookUpRight", &[("eye-right-opened-up", 0.45, Both)]),
    ("eyeSquintRight", &[("eye-right-slit", 1.0, Both)]),
    ("eyeWideRight", &[("eye-right-opened-up", 1.0, Both)]),
    ("jawForward", &[]),
    ("jawLeft", &[]),
    ("jawRight", &[]),
    ("jawOpen", &[]),
    ("mouthClose", &[]),
    ("mouthFunnel", &[("mouth-eversion", 0.8, Both), ("mouth-protusion", 0.5, Both)]),
    ("mouthPucker", &[("mouth-pursing", 1.0, Both)]),
    ("mouthLeft", &[]),
    ("mouthRight", &[]),
    ("mouthSmileLeft", &[("mouth-corner-puller", 1.0, Left)]),
    ("mouthSmileRight", &[("mouth-corner-puller", 1.0, Right)]),
    ("mouthFrownLeft", &[("mouth-depression", 1.0, Left)]),
    ("mouthFrownRight", &[("mouth-depression", 1.0, Right)]),
    ("mouthDimpleLeft", &[("mouth-retraction", 0.5, Left)]),
    ("mouthDimpleRight", &[("mouth-retraction", 0.5, Right)]),
    ("mouthStretchLeft", &[("mouth-retraction", 1.0, Left)]),
    ("mouthStretchRight", &[("mouth-retraction", 1.0, Right)]),
    ("mouthRollLower", &[]),
    ("mouthRollUpper", &[]),
    ("mouthShrugLower", &[("mouth-elevation", 0.8, Both)]),
    ("mouthShrugUpper", &[("mouth-elevation", 0.4, Both)]),
    ("mouthPressLeft", &[("mouth-compression", 1.0, Left)]),
    ("mouthPressRight", &[("mouth-compression", 1.0, Right)]),
    ("mouthLowerDownLeft", &[("mouth-depression-retraction", 1.0, Left)]),
    ("mouthLowerDownRight", &[("mouth-depression-retraction", 1.0, Right)]),
    ("mouthUpperUpLeft", &[("mouth-upward-retraction", 1.0, Left)]),
    ("mouthUpperUpRight", &[("mouth-upward-retraction", 1.0, Right)]),
    ("browDownLeft", &[("eyebrows-left-down", 1.0, Both)]),
    ("browDownRight", &[("eyebrows-right-down", 1.0, Both)]),
    (
        "browInnerUp",
        &[("eyebrows-left-inner-up", 1.0, Both), ("eyebrows-right-inner-up", 1.0, Both)],
    ),
    ("browOuterUpLeft", &[("eyebrows-left-extern-up", 1.0, Both)]),
    ("browOuterUpRight", &[("eyebrows-right-extern-up", 1.0, Both)]),
    ("cheekPuff", &[("cheek-volume", 1.0, Both)]),
    ("cheekSquintLeft", &[("eye-left-slit", 0.55, Both)]),
    ("cheekSquintRight", &[("eye-right-slit", 0.55, Both)]),
    ("noseSneerLeft", &[("nose-left-elevation", 1.0, Both)]),
    ("noseSneerRight", &[("nose-right-elevation", 1.0, Both)]),
    ("tongueOut", &[]),
];

/// What a face key does to bones. `size` scales shifts.
fn bend(rig: &Rig, key: &str, size: f32) -> Pose {
    let mut pose = Pose::default();
    let jaw = rig.bone("jaw");
    let x = [1.0, 0.0, 0.0];
    let y = [0.0, 1.0, 0.0];
    match key {
        "jawOpen" => pose.turns.push((jaw, turn(x, 21.0))),
        "jawForward" => pose.moves.push((jaw, [0.0, 0.0, 0.006 * size])),
        "jawLeft" => pose.moves.push((jaw, [0.007 * size, 0.0, 0.0])),
        "jawRight" => pose.moves.push((jaw, [-0.007 * size, 0.0, 0.0])),
        "tongueOut" => {
            for (bone, bent) in [("tongue01", -6.0), ("tongue02", 5.0), ("tongue03", 12.0)] {
                pose.moves.push((rig.bone(bone), [0.0, 0.0, 0.0085 * size]));
                pose.turns.push((rig.bone(bone), turn(x, bent)));
            }
        }
        _ => {
            if let Some(rest) = key.strip_prefix("eyeLook") {
                let (way, left) = match rest.strip_suffix("Left") {
                    Some(way) => (way, true),
                    None => (rest.strip_suffix("Right").unwrap_or(rest), false),
                };
                let eye = rig.bone(if left { "eye.L" } else { "eye.R" });
                let side = if left { 1.0 } else { -1.0 };
                pose.turns.push(match way {
                    "Up" => (eye, turn(x, -22.0)),
                    "Down" => (eye, turn(x, 22.0)),
                    "Out" => (eye, turn(y, 28.0 * side)),
                    _ => (eye, turn(y, -28.0 * side)),
                });
            }
        }
    }
    pose
}

/// One face key on this person: how far every point of the data goes, and
/// where bones are, for pieces held by bones alone.
pub(crate) struct Moved {
    pub name: &'static str,
    pub field: Vec<V3>,
    pub places: Option<Vec<Place>>,
}

/// How near a spot of the data lies to the lips: 0 to 1.
fn by_lips(p: V3) -> f32 {
    let d = [p[0] / 0.4, (p[1] - 6.6) / 0.2];
    smooth(1.0, 0.45, (d[0] * d[0] + d[1] * d[1]).sqrt()) * smooth(1.2, 1.36, p[2])
}

/// Every face key. `points` are in metres; `size` is metres per ten dm.
pub(crate) fn keys(human: &Human, rig: &Rig, points: &[V3], size: f32) -> Vec<Moved> {
    let scale = 0.1 * size;
    // The data's few points on the lips would bend them to a point: each
    // goes along with those beside it.
    let mut beside = std::collections::BTreeMap::<usize, std::collections::BTreeSet<usize>>::new();
    for q in human.quads("body") {
        for (k, (p, _)) in q.iter().enumerate() {
            let (a, b) = (usize::from(*p), usize::from(q[(k + 1) % 4].0));
            if a != b && by_lips(human.points[a]) > 0.5 && by_lips(human.points[b]) > 0.5 {
                beside.entry(a).or_default().insert(b);
                beside.entry(b).or_default().insert(a);
            }
        }
    }
    let lips: Vec<(usize, Vec<usize>)> =
        beside.into_iter().map(|(i, n)| (i, n.into_iter().collect())).collect();
    let mut out: Vec<Moved> = Vec::with_capacity(KEYS.len());
    for (name, parts) in KEYS {
        let mut field = vec![[0.0f32; 3]; points.len()];
        for (slider, much, side) in parts {
            let mut own = vec![[0.0f32; 3]; points.len()];
            human.slide(&mut own, slider, *much);
            for ((f, d), at) in field.iter_mut().zip(own).zip(&human.points) {
                let share = match side {
                    Both => 1.0,
                    Left => smooth(-0.07, 0.07, at[0]),
                    Right => smooth(0.07, -0.07, at[0]),
                };
                *f = add(*f, mul(d, scale * share));
            }
        }
        match name {
            // The lips stay shut while the jaw is open.
            "mouthClose" => {
                if let Some(open) = out.iter().find(|m| m.name == "jawOpen") {
                    for ((f, d), at) in field.iter_mut().zip(&open.field).zip(&human.points) {
                        *f = mul(*d, -by_lips(*at));
                    }
                }
            }
            "mouthLeft" | "mouthRight" => {
                let way = if name == "mouthLeft" { 1.0 } else { -1.0 };
                for (f, at) in field.iter_mut().zip(&human.points) {
                    f[0] = way * 0.008 * size * by_lips(*at);
                }
            }
            "mouthRollLower" | "mouthRollUpper" => {
                let lower = name == "mouthRollLower";
                for (f, at) in field.iter_mut().zip(&human.points) {
                    let (from, way) = if lower { (6.61, 1.0) } else { (6.605, -1.0) };
                    let off = (from - at[1]) * way;
                    // Its rim goes in and over the teeth.
                    let near = smooth(0.0, 0.03, off) * smooth(0.13, 0.05, off);
                    let near = near * smooth(0.27, 0.16, at[0].abs()) * smooth(1.42, 1.5, at[2]);
                    *f = mul([0.0, 0.0025 * way, -0.0055], near * size);
                }
            }
            _ => {}
        }
        let pose = bend(rig, name, size);
        let places = (!pose.turns.is_empty() || !pose.moves.is_empty()).then(|| rig.places(&pose));
        if let Some(places) = &places {
            for ((f, p), held) in field.iter_mut().zip(points).zip(&human.held) {
                *f = add(*f, sub(rig.skin(places, held, *p), *p));
            }
        }
        if name.starts_with("mouth") || name == "jawOpen" {
            for _ in 0..12 {
                let before = field.clone();
                for (i, near) in &lips {
                    let sum = near.iter().fold([0.0; 3], |s, n| add(s, before[*n]));
                    field[*i] = lerp(before[*i], mul(sum, 1.0 / near.len() as f32), 0.5);
                }
            }
        }
        for f in &mut field {
            if len(*f) < 0.00004 {
                *f = [0.0; 3];
            }
        }
        out.push(Moved { name, field, places });
    }
    out
}
