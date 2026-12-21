//! Posing a rig in the Model editor (engine plan G5.2): forward rotations of
//! each bone, two-bone and chain IK with a pole, switching a chain between
//! IK and FK without a jump, copy, limit and look-at constraints solved in
//! one fixed order (loops refused by name), shape keys and a humanoid rig
//! built from named joints. Everything is in modelling coordinates (Z up).
//!
//! A bone's pose is a rotation about its rest head. A bone with no pose is
//! at rest, so the rest skeleton is the pose of an empty [`Setup`]. World
//! rotation `q[i] = q[parent] * local[i]`; world head
//! `h[i] = h[parent] + q[parent] * (rest_head[i] - rest_head[parent] + shift[i])`.

use crate::rig::Bone;

pub type P = [f32; 3];
/// A unit quaternion `[x, y, z, w]`.
pub type Q = [f32; 4];
pub const IDENTITY: Q = [0., 0., 0., 1.];

// ----- small vector and quaternion maths -----

fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] + b[i])
}
fn scale(a: P, s: f32) -> P {
    a.map(|x| x * s)
}
fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: P) -> f32 {
    dot(a, a).sqrt()
}
fn unit(a: P) -> Option<P> {
    let l = len(a);
    (l > 1e-12).then(|| scale(a, 1. / l))
}
/// Any unit vector at right angles to `a`.
fn across(a: P) -> P {
    let other = if a[0].abs() < 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
    unit(cross(a, other)).unwrap_or([0., 0., 1.])
}

pub fn mul(a: Q, b: Q) -> Q {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}
pub fn conj([x, y, z, w]: Q) -> Q {
    [-x, -y, -z, w]
}
fn normalized(q: Q) -> Q {
    let l = (q.iter().map(|x| x * x).sum::<f32>()).sqrt();
    if l < 1e-12 { IDENTITY } else { q.map(|x| x / l) }
}
pub fn rotate(q: Q, v: P) -> P {
    let u = [q[0], q[1], q[2]];
    let t = scale(cross(u, v), 2.);
    add(add(v, scale(t, q[3])), cross(u, t))
}
pub fn axis_angle(axis: P, radians: f32) -> Q {
    let (s, c) = (radians / 2.).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}
/// The shortest rotation taking direction `a` to direction `b`.
fn between(a: P, b: P) -> Q {
    let (Some(a), Some(b)) = (unit(a), unit(b)) else { return IDENTITY };
    let d = dot(a, b);
    if d < -0.999_999 {
        return axis_angle(across(a), std::f32::consts::PI);
    }
    let c = cross(a, b);
    normalized([c[0], c[1], c[2], 1. + d])
}
/// The angle between two rotations, in degrees.
pub fn angle_between(a: Q, b: Q) -> f32 {
    let d = a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>().abs().min(1.);
    2. * d.acos().to_degrees()
}
/// Degrees about X, then Y, then Z (fixed axes) as a rotation.
pub fn from_euler(deg: P) -> Q {
    let [x, y, z] = deg.map(f32::to_radians);
    let qx = axis_angle([1., 0., 0.], x);
    let qy = axis_angle([0., 1., 0.], y);
    let qz = axis_angle([0., 0., 1.], z);
    mul(qz, mul(qy, qx))
}
/// The inverse of [`from_euler`], in degrees.
pub fn to_euler(q: Q) -> P {
    let [x, y, z, w] = q;
    let rx = (2. * (w * x + y * z)).atan2(1. - 2. * (x * x + y * y));
    let ry = (2. * (w * y - z * x)).clamp(-1., 1.).asin();
    let rz = (2. * (w * z + x * y)).atan2(1. - 2. * (y * y + z * z));
    [rx, ry, rz].map(f32::to_degrees)
}

// ----- what a rig keeps besides bones and weights -----

/// An IK chain: `length` bones ending at `tip`, whose tail reaches for the
/// target; the pole says which way the chain bends.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub name: String,
    pub tip: usize,
    pub length: usize,
    pub target: P,
    pub pole: P,
    /// Off: the chain keeps its forward rotations (FK).
    pub ik: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    /// The bone turns as the other bone does (world rotation).
    CopyRotation(usize),
    /// The bone's head stands on the other bone's head.
    CopyLocation(usize),
    /// Its own rotation, in degrees about X, Y and Z, kept inside a range.
    LimitRotation { min: P, max: P },
    /// The bone points at the other bone's head.
    LookAt(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Constraint {
    pub name: String,
    pub bone: usize,
    pub rule: Rule,
}

impl Constraint {
    pub fn source(&self) -> Option<usize> {
        match self.rule {
            Rule::CopyRotation(s) | Rule::CopyLocation(s) | Rule::LookAt(s) => Some(s),
            Rule::LimitRotation { .. } => None,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self.rule {
            Rule::CopyRotation(_) => "copy_rotation",
            Rule::CopyLocation(_) => "copy_location",
            Rule::LimitRotation { .. } => "limit_rotation",
            Rule::LookAt(_) => "look_at",
        }
    }
}

/// A named set of vertex offsets, mixed in by its value.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeKey {
    pub name: String,
    pub value: f32,
    /// Sorted by vertex.
    pub deltas: Vec<(u32, P)>,
}

impl ShapeKey {
    pub fn delta(&self, vertex: u32) -> Option<P> {
        self.deltas.binary_search_by_key(&vertex, |d| d.0).ok().map(|k| self.deltas[k].1)
    }
}

/// The pose and everything that drives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    /// Forward rotation of each bone against its parent; missing is rest.
    pub local: Vec<Q>,
    pub chains: Vec<Chain>,
    pub constraints: Vec<Constraint>,
    pub shapes: Vec<ShapeKey>,
}

/// A solved pose: each bone's world rotation and head.
#[derive(Clone, Debug, PartialEq)]
pub struct Posed {
    pub rot: Vec<Q>,
    pub head: Vec<P>,
}

impl Posed {
    pub fn tail(&self, bones: &[Bone], i: usize) -> P {
        add(self.head[i], rotate(self.rot[i], sub(bones[i].tail, bones[i].head)))
    }
    /// Where a rest point bound wholly to bone `i` goes.
    pub fn place(&self, bones: &[Bone], i: usize, p: P) -> P {
        add(self.head[i], rotate(self.rot[i], sub(p, bones[i].head)))
    }
}

/// Forward rotations and head shifts, turned into world poses.
struct Work<'a> {
    bones: &'a [Bone],
    local: Vec<Q>,
    shift: Vec<P>,
    posed: Posed,
}

impl<'a> Work<'a> {
    fn new(bones: &'a [Bone], local: &[Q]) -> Self {
        let n = bones.len();
        let mut w = Work {
            bones,
            local: (0..n).map(|i| local.get(i).copied().unwrap_or(IDENTITY)).collect(),
            shift: vec![[0.; 3]; n],
            posed: Posed { rot: vec![IDENTITY; n], head: vec![[0.; 3]; n] },
        };
        w.refresh();
        w
    }
    fn refresh(&mut self) {
        for (i, b) in self.bones.iter().enumerate() {
            let (q, h) = match b.parent {
                Some(p) => {
                    let qp = self.posed.rot[p];
                    let off = add(sub(b.head, self.bones[p].head), self.shift[i]);
                    (mul(qp, self.local[i]), add(self.posed.head[p], rotate(qp, off)))
                }
                None => (self.local[i], add(b.head, self.shift[i])),
            };
            self.posed.rot[i] = normalized(q);
            self.posed.head[i] = h;
        }
    }
    fn parent_rot(&self, i: usize) -> Q {
        self.bones[i].parent.map_or(IDENTITY, |p| self.posed.rot[p])
    }
    /// Gives bone `i` a world rotation; its children follow.
    fn set_rot(&mut self, i: usize, q: Q) {
        self.local[i] = normalized(mul(conj(self.parent_rot(i)), q));
        self.refresh();
    }
    fn set_head(&mut self, i: usize, h: P) {
        let b = &self.bones[i];
        self.shift[i] = match b.parent {
            Some(p) => sub(
                rotate(conj(self.posed.rot[p]), sub(h, self.posed.head[p])),
                sub(b.head, self.bones[p].head),
            ),
            None => sub(h, b.head),
        };
        self.refresh();
    }
}

/// The chain's bones, root first, or why it cannot be one.
pub fn chain_bones(bones: &[Bone], tip: usize, length: usize) -> Result<Vec<usize>, &'static str> {
    if tip >= bones.len() {
        return Err("The chain's tip is not a bone");
    }
    if !(1..=32).contains(&length) {
        return Err("A chain has 1 to 32 bones");
    }
    let mut out = vec![tip];
    while out.len() < length {
        let parent = bones[*out.last().unwrap()].parent;
        out.push(parent.ok_or("The chain is longer than the tip's line of parents")?);
    }
    out.reverse();
    Ok(out)
}

/// Joint positions the chain should take: two bones exactly, more by FABRIK.
fn reach(points: &[P], target: P, pole: P) -> Vec<P> {
    let n = points.len() - 1;
    let lengths: Vec<f32> = points.windows(2).map(|w| len(sub(w[1], w[0]))).collect();
    let total: f32 = lengths.iter().sum();
    let root = points[0];
    let to = sub(target, root);
    let dist = len(to);
    let dir = unit(to).or_else(|| unit(sub(points[n], root))).unwrap_or([0., 0., 1.]);
    // Which way to bend: the pole's side, else the way it bends now.
    let side = |p: P| {
        let v = sub(p, root);
        unit(sub(v, scale(dir, dot(v, dir))))
    };
    let bend = side(pole)
        .or_else(|| points[1..n].iter().find_map(|p| side(*p)))
        .unwrap_or_else(|| across(dir));
    if dist >= total || n == 1 {
        // Out of reach (or one bone): straight at the target.
        let mut out = vec![root];
        let mut at = root;
        for l in &lengths {
            at = add(at, scale(dir, *l));
            out.push(at);
        }
        return out;
    }
    if n == 2 {
        let (a, b) = (lengths[0], lengths[1]);
        let d = dist.max((a - b).abs() + 1e-6);
        let x = (a * a - b * b + d * d) / (2. * d);
        let h = (a * a - x * x).max(0.).sqrt();
        let joint = add(root, add(scale(dir, x), scale(bend, h)));
        return vec![root, joint, add(root, scale(dir, d))];
    }
    // FABRIK, then the inner joints turned about root-target to the pole's side.
    let mut p = points.to_vec();
    for _ in 0..64 {
        p[n] = target;
        for k in (0..n).rev() {
            let d = unit(sub(p[k], p[k + 1])).unwrap_or(scale(dir, -1.));
            p[k] = add(p[k + 1], scale(d, lengths[k]));
        }
        p[0] = root;
        for k in 0..n {
            let d = unit(sub(p[k + 1], p[k])).unwrap_or(dir);
            p[k + 1] = add(p[k], scale(d, lengths[k]));
        }
        if len(sub(p[n], target)) < 1e-6 {
            break;
        }
    }
    let middle = p[1..n].iter().fold([0.; 3], |s, q| add(s, sub(*q, root)));
    if let Some(now) = unit(sub(middle, scale(dir, dot(middle, dir)))) {
        let angle = dot(cross(now, bend), dir).atan2(dot(now, bend));
        let turn = axis_angle(dir, angle);
        for q in &mut p[1..n] {
            *q = add(root, rotate(turn, sub(*q, root)));
        }
    }
    p
}

impl Setup {
    /// The whole pose: forward rotations, then IK chains in order, then
    /// the constraints in [`Setup::order`].
    pub fn solve(&self, bones: &[Bone]) -> Posed {
        let mut w = Work::new(bones, &self.local);
        for c in self.chains.iter().filter(|c| c.ik) {
            if let Ok(list) = chain_bones(bones, c.tip, c.length) {
                solve_chain(&mut w, &list, c.target, c.pole);
            }
        }
        if let Ok(order) = self.order(bones) {
            for k in order {
                self.constraints[k].apply(&mut w);
            }
        }
        w.posed
    }

    /// The constraints' order: a constraint runs after every constraint
    /// that moves its bone or what it reads (through parents too); on one
    /// bone, in the order they were added. A loop is an error naming it.
    pub fn order(&self, bones: &[Bone]) -> Result<Vec<usize>, String> {
        let above = |a: usize, mut b: usize| loop {
            if a == b {
                return true;
            }
            match bones.get(b).and_then(|x| x.parent) {
                Some(p) => b = p,
                None => return false,
            }
        };
        let cs = &self.constraints;
        let n = cs.len();
        // after[k]: constraints that must run before k.
        let after: Vec<Vec<usize>> = (0..n)
            .map(|k| {
                (0..n)
                    .filter(|&j| {
                        let (a, b) = (&cs[j], &cs[k]);
                        let reads = b.source().is_some_and(|s| above(a.bone, s));
                        let moves = if a.bone == b.bone { j < k } else { above(a.bone, b.bone) };
                        (j != k || reads) && (reads || moves)
                    })
                    .collect()
            })
            .collect();
        // Depth-first, so a loop can be named in its order.
        let mut state = vec![0u8; n];
        let mut out = Vec::with_capacity(n);
        fn visit(
            k: usize,
            after: &[Vec<usize>],
            state: &mut [u8],
            path: &mut Vec<usize>,
            out: &mut Vec<usize>,
        ) -> Result<(), Vec<usize>> {
            match state[k] {
                2 => return Ok(()),
                1 => {
                    let from = path.iter().position(|&p| p == k).unwrap_or(0);
                    let mut lp = path[from..].to_vec();
                    lp.push(k);
                    return Err(lp);
                }
                _ => {}
            }
            state[k] = 1;
            path.push(k);
            for &j in &after[k] {
                visit(j, after, state, path, out)?;
            }
            path.pop();
            state[k] = 2;
            out.push(k);
            Ok(())
        }
        for k in 0..n {
            let mut path = Vec::new();
            visit(k, &after, &mut state, &mut path, &mut out).map_err(|lp| {
                let names: Vec<&str> = lp.iter().rev().map(|&i| cs[i].name.as_str()).collect();
                format!("Constraint loop: {}", names.join(" -> "))
            })?;
        }
        Ok(out)
    }

    /// Switches a chain between IK and FK. Its bones keep the pose they
    /// have: to FK, the solved rotations become the forward rotations; to
    /// IK, the target moves to where the tip is now.
    pub fn switch(&mut self, bones: &[Bone], chain: usize, ik: bool) -> Result<(), &'static str> {
        let c = self.chains.get(chain).ok_or("There is no such IK chain")?;
        if c.ik == ik {
            return Ok(());
        }
        let posed = self.solve(bones);
        let list = chain_bones(bones, c.tip, c.length)?;
        let tip = c.tip;
        if ik {
            let target = posed.tail(bones, tip);
            let root = posed.head[list[0]];
            // The pole moves into the plane the chain bends in now, on its
            // side, at the chain's length; a straight chain keeps its pole.
            let dir = unit(sub(target, root));
            let mut side = [0.; 3];
            let mut reach_len = 0.;
            for &i in &list {
                reach_len += len(sub(posed.tail(bones, i), posed.head[i]));
            }
            for &i in &list[1..] {
                let v = sub(posed.head[i], root);
                if let Some(d) = dir {
                    side = add(side, sub(v, scale(d, dot(v, d))));
                }
            }
            let c = &mut self.chains[chain];
            if let Some(s) = unit(side).filter(|_| len(side) > 1e-6) {
                let middle = posed.head[list[list.len() / 2]];
                c.pole = add(middle, scale(s, reach_len.max(1e-3)));
            }
            c.target = target;
        } else {
            self.local.resize(bones.len(), IDENTITY);
            for &i in &list {
                let qp = bones[i].parent.map_or(IDENTITY, |p| posed.rot[p]);
                self.local[i] = normalized(mul(conj(qp), posed.rot[i]));
            }
        }
        self.chains[chain].ik = ik;
        Ok(())
    }

    /// Vertex positions with the shape keys mixed in by their values.
    pub fn shaped(&self, vertex: u32, p: P) -> P {
        self.shapes.iter().fold(p, |p, s| match s.delta(vertex) {
            Some(d) if s.value != 0. => add(p, scale(d, s.value)),
            _ => p,
        })
    }
}

fn solve_chain(w: &mut Work, list: &[usize], target: P, pole: P) {
    let bones = w.bones;
    let tip = *list.last().unwrap();
    let joints = |w: &Work| -> Vec<P> {
        let mut j: Vec<P> = list.iter().map(|&i| w.posed.head[i]).collect();
        j.push(w.posed.tail(bones, tip));
        j
    };
    let want = reach(&joints(w), target, pole);
    for (k, &i) in list.iter().enumerate() {
        let now = joints(w);
        let turn = between(sub(now[k + 1], now[k]), sub(want[k + 1], want[k]));
        let q = mul(turn, w.posed.rot[i]);
        w.set_rot(i, q);
    }
}

impl Constraint {
    fn apply(&self, w: &mut Work) {
        let i = self.bone;
        if i >= w.bones.len() || self.source().is_some_and(|s| s >= w.bones.len()) {
            return;
        }
        match &self.rule {
            Rule::CopyRotation(s) => w.set_rot(i, w.posed.rot[*s]),
            Rule::CopyLocation(s) => w.set_head(i, w.posed.head[*s]),
            Rule::LimitRotation { min, max } => {
                let e = to_euler(w.local[i]);
                let kept: P = std::array::from_fn(|k| e[k].clamp(min[k], max[k]));
                if kept != e {
                    w.local[i] = from_euler(kept);
                    w.refresh();
                }
            }
            Rule::LookAt(s) => {
                let now = sub(w.posed.tail(w.bones, i), w.posed.head[i]);
                let want = sub(w.posed.head[*s], w.posed.head[i]);
                if unit(want).is_some() {
                    let q = mul(between(now, want), w.posed.rot[i]);
                    w.set_rot(i, q);
                }
            }
        }
    }
}

// ----- the humanoid rig -----

/// The joints `humanoid` reads, in order. `.L` joints are on +X (the
/// character's left when it faces -Y); the right side is their mirror.
pub const HUMANOID_JOINTS: [&str; 14] = [
    "hips",
    "spine",
    "chest",
    "neck",
    "head",
    "head_end",
    "shoulder.L",
    "elbow.L",
    "wrist.L",
    "hand_end.L",
    "hip.L",
    "knee.L",
    "ankle.L",
    "toe.L",
];

/// Bones of the humanoid rig: name, parent bone, head joint, tail joint.
/// Side bones (`.L`) are mirrored to `.R` after the trunk.
const TRUNK: [(&str, Option<usize>, usize, usize); 5] = [
    ("Hips", None, 0, 1),
    ("Spine", Some(0), 1, 2),
    ("Chest", Some(1), 2, 3),
    ("Neck", Some(2), 3, 4),
    ("Head", Some(3), 4, 5),
];
/// Parent: a trunk bone by number, or the previous side bone.
const SIDE: [(&str, Option<usize>, usize, usize); 7] = [
    ("Shoulder", Some(2), 3, 6),
    ("UpperArm", None, 6, 7),
    ("LowerArm", None, 7, 8),
    ("Hand", None, 8, 9),
    ("UpperLeg", Some(0), 10, 11),
    ("LowerLeg", None, 11, 12),
    ("Foot", None, 12, 13),
];

/// The humanoid role of a bone of this rig, for retargeting (G5.4).
pub fn humanoid_bone_names() -> Vec<String> {
    let mut out: Vec<String> = TRUNK.iter().map(|t| t.0.to_string()).collect();
    for side in ["L", "R"] {
        out.extend(SIDE.iter().map(|s| format!("{}.{side}", s.0)));
    }
    out
}

/// The bones and IK chains of a humanoid from its 14 joints.
pub fn humanoid(joints: &[P]) -> Result<(Vec<Bone>, Vec<Chain>), &'static str> {
    if joints.len() != HUMANOID_JOINTS.len() {
        return Err("A humanoid needs the 14 joints in the documented order");
    }
    if joints[6..].iter().any(|p| p[0] <= 0.) {
        return Err("Give the left side's joints (.L) on +X");
    }
    let mut bones: Vec<Bone> = TRUNK
        .iter()
        .map(|&(name, parent, h, t)| Bone {
            name: name.into(),
            parent,
            head: joints[h],
            tail: joints[t],
        })
        .collect();
    let mut chains = Vec::new();
    for (side, flip) in [("L", 1f32), ("R", -1.)] {
        let at = |j: usize| {
            let [x, y, z] = joints[j];
            // The trunk's joints stay where they are.
            if j >= 6 { [x * flip, y, z] } else { [x, y, z] }
        };
        let start = bones.len();
        for (k, &(name, parent, h, t)) in SIDE.iter().enumerate() {
            let parent = parent.or(Some(start + k - 1));
            bones.push(Bone { name: format!("{name}.{side}"), parent, head: at(h), tail: at(t) });
        }
        // Arms bend backwards (+Y), knees forwards (-Y).
        let lower_arm = start + 2;
        let lower_leg = start + 5;
        let upper = len(sub(at(7), at(6)));
        let thigh = len(sub(at(11), at(10)));
        chains.push(Chain {
            name: format!("ArmIK.{side}"),
            tip: lower_arm,
            length: 2,
            target: at(8),
            pole: add(at(7), [0., upper, 0.]),
            ik: true,
        });
        chains.push(Chain {
            name: format!("LegIK.{side}"),
            tip: lower_leg,
            length: 2,
            target: at(12),
            pole: add(at(11), [0., -thigh, 0.]),
            ik: true,
        });
    }
    Ok((bones, chains))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm(bend: f32) -> Vec<Bone> {
        // Upper 0.3 along +X, lower 0.25, with an optional small bend at the elbow.
        vec![
            Bone { name: "upper".into(), parent: None, head: [0.; 3], tail: [0.3, 0., 0.] },
            Bone {
                name: "lower".into(),
                parent: Some(0),
                head: [0.3, 0., 0.],
                tail: [0.55, bend, 0.],
            },
        ]
    }
    fn chain(target: P) -> Chain {
        Chain { name: "arm".into(), tip: 1, length: 2, target, pole: [0.3, 1., 0.], ik: true }
    }
    fn dist(a: P, b: P) -> f32 {
        len(sub(a, b))
    }

    #[test]
    fn two_bone_ik_reaches_within_a_millimetre_and_bends_to_the_pole() {
        let bones = arm(0.);
        let lengths = [0.3, len(sub(bones[1].tail, bones[1].head))];
        for target in [[0.4, 0.1, 0.2], [0.1, -0.2, 0.3], [0., 0.35, 0.], [-0.2, 0.2, -0.1]] {
            let s = Setup { chains: vec![chain(target)], ..Setup::default() };
            let p = s.solve(&bones);
            let tip = p.tail(&bones, 1);
            assert!(dist(tip, target) < 1e-3, "{target:?} reached {tip:?}");
            // Lengths kept.
            assert!((dist(p.head[1], p.head[0]) - lengths[0]).abs() < 1e-5);
            assert!((dist(tip, p.head[1]) - lengths[1]).abs() < 1e-5);
            // The elbow is on the pole's side of root-target.
            let dir = unit(target).unwrap();
            let e = p.head[1];
            let off = sub(e, scale(dir, dot(e, dir)));
            let pole = sub([0.3, 1., 0.], scale(dir, dot([0.3, 1., 0.], dir)));
            assert!(dot(off, pole) > 0., "{target:?}: elbow {e:?} away from pole");
        }
    }

    #[test]
    fn ik_beyond_reach_points_straight_at_the_target() {
        let bones = arm(0.05);
        let target = [0., 3., 4.];
        let s = Setup { chains: vec![chain(target)], ..Setup::default() };
        let p = s.solve(&bones);
        let dir = unit(target).unwrap();
        for q in [p.head[1], p.tail(&bones, 1)] {
            let along = dot(q, dir);
            assert!(dist(q, scale(dir, along)) < 1e-4, "{q:?} not on the line");
        }
    }

    #[test]
    fn chain_ik_of_four_bones_reaches_and_keeps_lengths() {
        let bones: Vec<Bone> = (0..4)
            .map(|i| Bone {
                name: format!("b{i}"),
                parent: (i as usize).checked_sub(1),
                head: [0., 0., i as f32 * 0.25],
                tail: [0., 0., (i + 1) as f32 * 0.25],
            })
            .collect();
        let target = [0.4, 0.2, 0.6];
        let s = Setup {
            chains: vec![Chain {
                name: "tail".into(),
                tip: 3,
                length: 4,
                target,
                pole: [-1., 0., 0.5],
                ik: true,
            }],
            ..Setup::default()
        };
        let p = s.solve(&bones);
        assert!(dist(p.tail(&bones, 3), target) < 1e-3);
        for i in 0..4 {
            assert!((dist(p.tail(&bones, i), p.head[i]) - 0.25).abs() < 1e-5);
        }
        assert!(dist(p.head[0], [0.; 3]) < 1e-6);
    }

    #[test]
    fn switching_ik_and_fk_moves_no_joint_more_than_a_tenth_of_a_degree() {
        let bones = arm(0.02);
        let mut s = Setup { chains: vec![chain([0.2, 0.3, 0.1])], ..Setup::default() };
        let ik = s.solve(&bones);
        s.switch(&bones, 0, false).unwrap();
        let fk = s.solve(&bones);
        for i in 0..2 {
            assert!(angle_between(ik.rot[i], fk.rot[i]) <= 0.1);
        }
        // Moving the forward rotation, then back to IK: no jump either.
        s.local[0] = mul(from_euler([0., 0., 20.]), s.local[0]);
        let moved = s.solve(&bones);
        s.switch(&bones, 0, true).unwrap();
        let back = s.solve(&bones);
        for i in 0..2 {
            let a = angle_between(moved.rot[i], back.rot[i]);
            assert!(a <= 0.1, "bone {i} turned {a} degrees");
        }
    }

    fn line(n: usize) -> Vec<Bone> {
        (0..n)
            .map(|i| Bone {
                name: format!("b{i}"),
                parent: i.checked_sub(1),
                head: [0., 0., i as f32],
                tail: [0., 0., i as f32 + 1.],
            })
            .collect()
    }

    #[test]
    fn a_constraint_loop_is_refused_by_name() {
        let bones = line(3);
        let mut s = Setup::default();
        s.constraints.push(Constraint { name: "a".into(), bone: 0, rule: Rule::LookAt(2) });
        let e = s.order(&bones).unwrap_err();
        // b0 reads b2, which hangs below b0.
        assert_eq!(e, "Constraint loop: a -> a");
        let mut s = Setup::default();
        let side = vec![
            Bone { name: "x".into(), parent: None, head: [1., 0., 0.], tail: [1., 0., 1.] },
            Bone { name: "y".into(), parent: None, head: [2., 0., 0.], tail: [2., 0., 1.] },
        ];
        s.constraints.push(Constraint {
            name: "first".into(),
            bone: 0,
            rule: Rule::CopyRotation(1),
        });
        s.constraints.push(Constraint { name: "second".into(), bone: 1, rule: Rule::LookAt(0) });
        let e = s.order(&side).unwrap_err();
        assert!(e.contains("first") && e.contains("second"), "{e}");
        // Two on one bone are no loop.
        let mut s = Setup::default();
        s.constraints.push(Constraint { name: "aim".into(), bone: 0, rule: Rule::LookAt(1) });
        s.constraints.push(Constraint {
            name: "limit".into(),
            bone: 0,
            rule: Rule::LimitRotation { min: [-10.; 3], max: [10.; 3] },
        });
        assert_eq!(s.order(&side).unwrap(), [0, 1]);
    }

    #[test]
    fn constraints_copy_limit_and_look() {
        let side = vec![
            Bone { name: "x".into(), parent: None, head: [1., 0., 0.], tail: [1., 0., 1.] },
            Bone { name: "y".into(), parent: None, head: [2., 0., 0.], tail: [2., 0., 1.] },
            Bone { name: "z".into(), parent: None, head: [0., 3., 0.], tail: [0., 3., 1.] },
        ];
        let turn = from_euler([30., 0., 0.]);
        let mut s = Setup { local: vec![IDENTITY, turn, IDENTITY], ..Setup::default() };
        s.constraints.push(Constraint {
            name: "copy".into(),
            bone: 0,
            rule: Rule::CopyRotation(1),
        });
        s.constraints.push(Constraint {
            name: "limit".into(),
            bone: 0,
            rule: Rule::LimitRotation { min: [-10.; 3], max: [10.; 3] },
        });
        s.constraints.push(Constraint { name: "at".into(), bone: 2, rule: Rule::CopyLocation(1) });
        let p = s.solve(&side);
        let e = to_euler(p.rot[0]);
        assert!((e[0] - 10.).abs() < 1e-3, "{e:?}");
        assert!(dist(p.head[2], [2., 0., 0.]) < 1e-6);
        let mut s = Setup::default();
        s.constraints.push(Constraint { name: "aim".into(), bone: 0, rule: Rule::LookAt(2) });
        let p = s.solve(&side);
        let d = unit(sub(p.tail(&side, 0), p.head[0])).unwrap();
        let want = unit(sub([0., 3., 0.], [1., 0., 0.])).unwrap();
        assert!(dist(d, want) < 1e-5);
    }

    #[test]
    fn euler_round_trips() {
        for e in [[10., 20., 30.], [-45., 5., 170.], [0., -80., 0.]] {
            let back = to_euler(from_euler(e));
            for k in 0..3 {
                assert!((back[k] - e[k]).abs() < 1e-3, "{e:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn humanoid_rest_pose_is_its_own_ik_solution() {
        let joints: Vec<P> = vec![
            [0., 0., 1.0],
            [0., 0., 1.15],
            [0., 0., 1.35],
            [0., 0., 1.5],
            [0., 0., 1.6],
            [0., 0., 1.8],
            [0.2, 0., 1.45],
            [0.45, 0.02, 1.45],
            [0.7, 0., 1.45],
            [0.8, 0., 1.45],
            [0.1, 0., 0.95],
            [0.1, -0.02, 0.5],
            [0.1, 0., 0.08],
            [0.1, -0.15, 0.],
        ];
        let (bones, chains) = humanoid(&joints).unwrap();
        assert_eq!(bones.len(), 19);
        assert_eq!(chains.len(), 4);
        let names: Vec<_> = bones.iter().map(|b| b.name.clone()).collect();
        assert_eq!(names, humanoid_bone_names());
        let s = Setup { chains, ..Setup::default() };
        let p = s.solve(&bones);
        for (i, b) in bones.iter().enumerate() {
            assert!(dist(p.head[i], b.head) < 1e-4, "{} head moved", b.name);
            assert!(dist(p.tail(&bones, i), b.tail) < 1e-4, "{} tail moved", b.name);
        }
        // Right is the mirror of left.
        let l = bones.iter().position(|b| b.name == "Hand.L").unwrap();
        let r = bones.iter().position(|b| b.name == "Hand.R").unwrap();
        assert_eq!(bones[r].head, [-bones[l].head[0], bones[l].head[1], bones[l].head[2]]);
    }
}
