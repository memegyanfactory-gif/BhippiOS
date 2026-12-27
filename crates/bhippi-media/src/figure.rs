//! A jointed figure of balls and simple shapes: a body as joints and lengths,
//! posed by angles a person can say, seen through a camera. Lengths are in
//! body heights: x is the way it faces, y its left, z up, 0 the ground.

pub type V = [f64; 3];

pub fn add(a: V, b: V) -> V {
    [0, 1, 2].map(|k| a[k] + b[k])
}
pub fn sub(a: V, b: V) -> V {
    [0, 1, 2].map(|k| a[k] - b[k])
}
pub fn mul(a: V, k: f64) -> V {
    a.map(|v| v * k)
}
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn unit(a: V) -> V {
    mul(a, 1.0 / dot(a, a).sqrt().max(1e-12))
}
/// Turned about an axis through the origin (Rodrigues).
fn turned(v: V, axis: V, degrees: f64) -> V {
    let (s, c) = degrees.to_radians().sin_cos();
    add(add(mul(v, c), mul(cross(axis, v), s)), mul(axis, dot(axis, v) * (1.0 - c)))
}

const FORWARD: V = [1.0, 0.0, 0.0];
const LEFT: V = [0.0, 1.0, 0.0];
const UP: V = [0.0, 0.0, 1.0];

/// What can be set in a pose, in degrees; `lift` and `sway` in body heights.
/// The first ten exist for the left and the right side.
pub const LIMBS: [&str; 10] =
    ["hip", "hip_out", "knee", "leg_turn", "foot", "arm", "arm_out", "arm_turn", "elbow", "hand"];
pub const WHOLE: [&str; 11] = [
    "lean",
    "side_lean",
    "twist",
    "turn",
    "pitch",
    "nod",
    "head_turn",
    "head_tilt",
    "sway",
    "lift",
    "belly",
];

/// All angles of one pose.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Angles {
    /// Left and right, as in [`LIMBS`].
    pub side: [[f64; 10]; 2],
    /// As in [`WHOLE`].
    pub whole: [f64; 11],
}

impl Angles {
    /// Standing at ease.
    pub fn stand() -> Self {
        let mut a = Self::default();
        for s in &mut a.side {
            (s[1], s[2], s[3], s[5], s[6], s[8]) = (2.0, 3.0, 8.0, -2.0, 7.0, 12.0);
        }
        a
    }
}

/// How a body is built.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Build {
    pub head: f64,
    pub neck: f64,
    pub torso: f64,
    pub thigh: f64,
    pub shin: f64,
    pub ankle: f64,
    pub foot: f64,
    pub toe: f64,
    pub upper: f64,
    pub fore: f64,
    pub hand: f64,
    pub shoulder: f64,
    pub hip: f64,
    /// How thick limbs and trunk are, against an average body.
    pub thick: f64,
    pub trunk: f64,
}

impl Build {
    pub const NAMES: &'static [&'static str] = &["average", "slim", "strong", "heavy", "child"];

    /// A body that is `heads` heads tall.
    pub fn new(name: &str, heads: Option<f64>) -> Self {
        let (thick, trunk, shoulder, hip, own) = match name {
            "slim" => (0.84, 0.86, 0.96, 0.97, 7.6),
            "strong" => (1.2, 1.16, 1.18, 1.0, 7.6),
            "heavy" => (1.28, 1.48, 1.08, 1.12, 7.2),
            "child" => (1.02, 1.0, 0.88, 0.95, 5.4),
            _ => (1.0, 1.0, 1.0, 1.0, 7.4),
        };
        let head = 1.0 / heads.unwrap_or(own).clamp(2.0, 10.0);
        // What the head takes, the rest of the body gives.
        let k = (1.0 - head) / (1.0 - 0.135);
        // Small bodies with large heads keep limbs that can be seen.
        let wide = k.powf(0.35);
        Self {
            head,
            neck: 0.035 * k,
            torso: 0.285 * k,
            thigh: 0.247 * k,
            shin: 0.243 * k,
            ankle: 0.045 * k,
            foot: 0.115 * wide,
            toe: 0.045 * wide,
            upper: 0.165 * k,
            fore: 0.145 * k,
            hand: 0.075 * wide,
            shoulder: 0.105 * shoulder * wide,
            hip: 0.048 * hip * wide,
            thick: thick * wide,
            trunk: trunk * wide,
        }
    }
}

/// The joints of one side.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Side {
    pub shoulder: V,
    pub elbow: V,
    pub wrist: V,
    pub hand: V,
    pub thumb: V,
    pub hip: V,
    pub knee: V,
    pub ankle: V,
    pub heel: V,
    pub ball: V,
    pub toe: V,
}

/// Where every joint of a posed body is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joints {
    /// Left, right.
    pub side: [Side; 2],
    pub hips: V,
    pub belly: V,
    pub chest: V,
    pub neck: V,
    pub chin: V,
    pub skull: V,
    pub jaw: V,
    /// The head's own ways: where it looks, its left, its up.
    pub look: [V; 3],
    pub trunk: [V; 3],
}

/// A ball or two balls with what lies between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limb {
    pub a: V,
    pub ra: f64,
    pub b: V,
    pub rb: f64,
    /// 0 the trunk and head, 1 left, 2 right.
    pub side: u8,
    /// Limbs of one part have no line where they meet.
    pub part: u8,
    pub flat: Option<Flat>,
}

/// A trunk or a head is not as wide as it is deep: `ra` and `rb` are then its
/// half widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flat {
    /// Its left and its front.
    pub ways: [V; 2],
    /// Half as deep as it is, at both ends.
    pub deep: [f64; 2],
    /// How far its ends stand out, against how deep it is.
    pub round: f64,
}

pub fn joints(b: &Build, a: &Angles) -> Joints {
    let [lean, side_lean, twist, _, _, nod, head_turn, head_tilt, sway, _, _] = a.whole;
    // The trunk leans, bends to the side and turns against the hips.
    let tilt = |v: V| turned(turned(v, FORWARD, side_lean), LEFT, lean);
    let yaw = |v: V, d: f64| turned(v, UP, d);
    let trunk = [FORWARD, LEFT, UP].map(|v| tilt(yaw(v, twist)));
    let pelvis = [FORWARD, LEFT, UP].map(|v| yaw(v, -twist * 0.5));
    let hips = [0.0, sway, 0.0];
    let along = |up: f64, fwd: f64| add(hips, add(mul(trunk[2], up), mul(trunk[0], fwd)));
    let neck = along(b.torso, 0.0);
    let look = {
        let turn = |v: V| {
            let v = turned(v, trunk[2], head_turn);
            let v = turned(v, turned(trunk[1], trunk[2], head_turn), nod - lean * 0.75);
            turned(v, trunk[0], head_tilt)
        };
        trunk.map(turn)
    };
    let chin = add(neck, mul(unit(add(trunk[2], mul(look[2], 0.6))), b.neck));
    let head =
        |up: f64, fwd: f64| add(chin, add(mul(look[2], up * b.head), mul(look[0], fwd * b.head)));
    let one = |k: usize| {
        let [hip, hip_out, knee, leg_turn, foot, arm, arm_out, arm_turn, elbow, hand] = a.side[k];
        let sign = if k == 0 { 1.0 } else { -1.0 };
        // A leg hangs down, swings forward, then opens to the side.
        let open = |v: V| turned(v, pelvis[0], sign * hip_out);
        let down = open(turned([0.0, 0.0, -1.0], pelvis[1], -hip));
        let hinge = turned(open(pelvis[1]), down, sign * leg_turn);
        let h = add(hips, mul(pelvis[1], sign * b.hip));
        let kn = add(h, mul(down, b.thigh));
        let shin = turned(down, hinge, knee);
        let an = add(kn, mul(shin, b.shin));
        // The foot's angle is against the ground, not against the shin.
        let ahead = unit(cross(hinge, UP));
        let ahead = if dot(ahead, ahead) < 0.5 { pelvis[0] } else { ahead };
        let (s, c) = foot.to_radians().sin_cos();
        let (fx, fy) = (add(mul(ahead, c), mul(UP, s)), add(mul(ahead, -s), mul(UP, c)));
        let heel = sub(sub(an, mul(fy, b.ankle - 0.024 * b.thick)), mul(fx, 0.03 * b.foot / 0.115));
        let ball = add(heel, mul(fx, b.foot));
        // Toes stay flat for a while when the heel comes up.
        let up = foot + if foot < 0.0 { -foot * 0.75 } else { 0.0 };
        let (s, c) = up.to_radians().sin_cos();
        let toe = add(ball, mul(add(mul(ahead, c), mul(UP, s)), b.toe));
        // An arm the same way, from the trunk. Leaning takes it half along.
        let open = |v: V| turned(v, trunk[0], sign * arm_out);
        let hang = turned([0.0, 0.0, -1.0], trunk[1], -arm - lean * 0.5);
        let hang =
            if arm_out.abs() > 45.0 { turned(mul(trunk[2], -1.0), trunk[1], -arm) } else { hang };
        let down = open(hang);
        let sh = add(add(neck, mul(trunk[2], -0.012)), mul(trunk[1], sign * b.shoulder));
        let el = add(sh, mul(down, b.upper));
        let hinge = turned(open(trunk[1]), down, sign * arm_turn);
        let fore = turned(down, hinge, -elbow);
        let wr = add(el, mul(fore, b.fore));
        let palm = turned(fore, hinge, -hand - 8.0);
        let ha = add(wr, mul(palm, b.hand * 0.72));
        let inward = mul(hinge, -sign);
        let thumb = add(
            add(wr, mul(palm, b.hand * 0.42)),
            add(mul(unit(cross(hinge, palm)), -0.022 * b.thick), mul(inward, 0.012)),
        );
        Side {
            shoulder: sh,
            elbow: el,
            wrist: wr,
            hand: ha,
            thumb,
            hip: h,
            knee: kn,
            ankle: an,
            heel,
            ball,
            toe,
        }
    };
    let mut j = Joints {
        side: [one(0), one(1)],
        hips,
        belly: along(b.torso * 0.36, 0.006),
        chest: along(b.torso * 0.72, 0.008),
        neck,
        chin,
        skull: head(0.58, 0.0),
        jaw: head(0.18, 0.18),
        look,
        trunk,
    };
    // The whole body tips about its hips and turns on the spot.
    let (turn, pitch) = (a.whole[3], a.whole[4]);
    if turn != 0.0 || pitch != 0.0 {
        j.each(|p| add(hips, turned(turned(sub(p, hips), LEFT, pitch), UP, turn)));
        for v in j.look.iter_mut().chain(&mut j.trunk) {
            *v = turned(turned(*v, LEFT, pitch), UP, turn);
        }
    }
    j
}

impl Joints {
    /// Moves every joint.
    pub fn each(&mut self, f: impl Fn(V) -> V) {
        for s in &mut self.side {
            for p in [
                &mut s.shoulder,
                &mut s.elbow,
                &mut s.wrist,
                &mut s.hand,
                &mut s.thumb,
                &mut s.hip,
                &mut s.knee,
                &mut s.ankle,
                &mut s.heel,
                &mut s.ball,
                &mut s.toe,
            ] {
                *p = f(*p);
            }
        }
        for p in [
            &mut self.hips,
            &mut self.belly,
            &mut self.chest,
            &mut self.neck,
            &mut self.chin,
            &mut self.skull,
            &mut self.jaw,
        ] {
            *p = f(*p);
        }
    }

    /// Every joint an agent may want to know, by name.
    pub fn named(&self) -> Vec<(String, V)> {
        let mut out: Vec<(String, V)> = [
            ("head", self.skull),
            ("chin", self.chin),
            ("neck", self.neck),
            ("chest", self.chest),
            ("hips", self.hips),
        ]
        .map(|(n, p)| (n.to_string(), p))
        .to_vec();
        for (s, side) in self.side.iter().zip(["left", "right"]) {
            for (n, p) in [
                ("shoulder", s.shoulder),
                ("elbow", s.elbow),
                ("wrist", s.wrist),
                ("hand", s.hand),
                ("hip", s.hip),
                ("knee", s.knee),
                ("ankle", s.ankle),
                ("heel", s.heel),
                ("toe", s.toe),
            ] {
                out.push((format!("{side}_{n}"), p));
            }
        }
        out
    }

    /// The balls and shapes the body is made of.
    pub fn limbs(&self, b: &Build, belly: f64) -> Vec<Limb> {
        let (t, w) = (b.thick, b.trunk);
        let limb = |a: V, ra: f64, b: V, rb: f64, side: u8, part: u8| Limb {
            a,
            ra,
            b,
            rb,
            side,
            part,
            flat: None,
        };
        let mut out = Vec::new();
        let [fwd, left, up] = self.trunk;
        // The trunk: a rib cage wider than it is deep, a waist, the hips; and
        // the slopes beside the neck.
        let at = |p: V, f: f64, u: f64| add(add(p, mul(fwd, f)), mul(up, u));
        let broad = b.shoulder * 0.93;
        let trunk = |a: V, [wa, da]: [f64; 2], b: V, [wb, db]: [f64; 2]| Limb {
            flat: Some(Flat { ways: [left, fwd], deep: [da, db], round: 0.7 }),
            ..limb(a, wa, b, wb, 0, 1)
        };
        let chest = [broad.max(0.07 * w), 0.062 * w];
        let waist = [(broad * 0.74).max(0.062 * w), 0.053 * w];
        let hips = [(b.hip + 0.043 * w) * 0.97, 0.058 * w];
        let belly_ = at(self.belly, 0.002, 0.0);
        out.push(trunk(at(self.chest, 0.004, 0.022), chest, belly_, waist));
        out.push(trunk(belly_, waist, at(self.hips, 0.0, 0.012), hips));
        for s in self.side {
            out.push(limb(self.neck, 0.030 * w, s.shoulder, 0.030 * w, 0, 1));
        }
        if belly > 0.0 {
            let p = at(self.belly, 0.02 + belly * 0.02, -0.01);
            out.push(limb(p, (0.05 + belly * 0.02) * w, p, (0.05 + belly * 0.02) * w, 0, 1));
        }
        out.push(limb(self.neck, 0.031 * t, self.chin, 0.03 * t, 0, 2));
        // The head: a round skull, a face that narrows to the chin, a nose.
        let h = b.head;
        let face = |f: f64, u: f64| {
            add(self.skull, add(mul(self.look[0], f * h), mul(self.look[2], u * h)))
        };
        let part = |a: V, [wa, da]: [f64; 2], b: V, [wb, db]: [f64; 2], round: f64| Limb {
            flat: Some(Flat { ways: [self.look[1], self.look[0]], deep: [da * h, db * h], round }),
            ..limb(a, wa * h, b, wb * h, 0, 3)
        };
        out.push(part(face(-0.01, 0.06), [0.335, 0.41], face(-0.03, -0.06), [0.335, 0.40], 0.88));
        out.push(part(face(0.05, -0.12), [0.315, 0.335], self.jaw, [0.2, 0.19], 0.95));
        out.push(limb(face(0.40, -0.08), 0.035 * h, face(0.445, -0.17), 0.05 * h, 0, 3));
        for (k, s) in self.side.iter().enumerate() {
            let (side, part) = (k as u8 + 1, 10 * (k as u8 + 1));
            out.push(limb(s.hip, 0.056 * t, s.knee, 0.037 * t, side, part));
            out.push(limb(s.knee, 0.037 * t, s.ankle, 0.024 * t, side, part + 1));
            out.push(limb(s.ankle, 0.024 * t, s.heel, 0.024 * t, side, part + 2));
            out.push(limb(s.heel, 0.024 * t, s.ball, 0.021 * t, side, part + 2));
            out.push(limb(s.ball, 0.021 * t, s.toe, 0.015 * t, side, part + 2));
            out.push(limb(s.shoulder, 0.035 * t, s.elbow, 0.026 * t, side, part + 3));
            out.push(limb(s.elbow, 0.026 * t, s.wrist, 0.018 * t, side, part + 4));
            out.push(limb(s.wrist, 0.018 * t, s.hand, 0.019 * t, side, part + 5));
            out.push(limb(
                add(s.wrist, mul(sub(s.hand, s.wrist), 0.3)),
                0.010 * t,
                s.thumb,
                0.009 * t,
                side,
                part + 5,
            ));
        }
        out
    }

    /// The balls to be drawn as rings: where the body bends.
    pub fn balls(&self, b: &Build) -> Vec<(V, f64, u8)> {
        let t = b.thick;
        let mut out = Vec::new();
        for (k, s) in self.side.iter().enumerate() {
            for (p, r) in [
                (s.shoulder, 0.03),
                (s.elbow, 0.023),
                (s.wrist, 0.016),
                (s.hip, 0.04),
                (s.knee, 0.032),
                (s.ankle, 0.02),
            ] {
                out.push((p, r * t, k as u8 + 1));
            }
        }
        out
    }
}

/// The lowest place of a body, and the lowest of its left and right foot.
pub fn lowest(limbs: &[Limb]) -> (f64, [f64; 2]) {
    let low = |l: &Limb| (l.a[2] - l.ra).min(l.b[2] - l.rb);
    let of = |f: &dyn Fn(&&Limb) -> bool| limbs.iter().filter(f).map(low).fold(f64::MAX, f64::min);
    (of(&|_| true), [of(&|l| l.part == 12), of(&|l| l.part == 22)])
}

/// Where the figure is seen from. The figure stands at the origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    at: V,
    right: V,
    up: V,
    ahead: V,
    /// Pixels for a body height at the figure's own distance.
    pub scale: f64,
    far: f64,
    /// Where the middle of what it looks at lies in the picture.
    pub middle: [f64; 2],
}

impl Camera {
    /// `turn` 0 looks at the face, 90 at the right side of the body, which
    /// then walks to the right; `above` tips the camera up over the figure.
    /// `eye` is the camera's height when it is not tipped.
    pub fn new(turn: f64, above: f64, far: f64, eye: f64) -> Self {
        let (s, c) = turn.to_radians().sin_cos();
        let (sa, ca) = above.to_radians().sin_cos();
        let to = [c * ca, -s * ca, sa];
        let ahead = mul(to, -1.0);
        let right = [s, c, 0.0];
        let up = cross(right, ahead);
        let look = if above.abs() < 1e-9 { [0.0, 0.0, eye] } else { [0.0, 0.0, 0.5] };
        Self { at: add(look, mul(to, far)), right, up, ahead, scale: 1.0, far, middle: [0.0; 2] }
    }

    /// Where a point is in the picture, and how far away, in pixels.
    pub fn see(&self, p: V) -> V {
        let d = sub(p, self.at);
        let deep = dot(d, self.ahead).max(0.05);
        let k = self.far / deep * self.scale;
        [
            self.middle[0] + dot(d, self.right) * k,
            self.middle[1] - dot(d, self.up) * k,
            deep * self.scale,
        ]
    }

    /// How large a length at this place shows.
    pub fn grow(&self, p: V) -> f64 {
        self.far / dot(sub(p, self.at), self.ahead).max(0.05) * self.scale
    }

    /// A way as the camera sees it: to the right, down, and toward it.
    pub fn way(&self, v: V) -> V {
        [dot(v, self.right), -dot(v, self.up), -dot(v, self.ahead)]
    }

    /// The way to the camera from a point.
    pub fn toward(&self, p: V) -> V {
        unit(sub(self.at, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn far(a: V, b: V) -> f64 {
        let d = sub(a, b);
        dot(d, d).sqrt()
    }

    #[test]
    fn limbs_keep_their_length_in_every_pose() {
        let b = Build::new("average", None);
        let mut a = Angles::stand();
        for i in 0..200 {
            for (k, v) in a.side.iter_mut().flatten().chain(&mut a.whole).enumerate() {
                *v = (((i * 31 + k * 17) % 97) as f64 / 97.0 - 0.5) * 160.0;
            }
            (a.whole[8], a.whole[9]) = (0.02, 0.0);
            for s in joints(&b, &a).side {
                for (p, q, long) in [
                    (s.hip, s.knee, b.thigh),
                    (s.knee, s.ankle, b.shin),
                    (s.shoulder, s.elbow, b.upper),
                    (s.elbow, s.wrist, b.fore),
                    (s.heel, s.ball, b.foot),
                    (s.ball, s.toe, b.toe),
                ] {
                    assert!((far(p, q) - long).abs() < 1e-9, "{i}");
                }
            }
        }
    }

    #[test]
    fn angles_go_the_way_they_are_named() {
        let b = Build::new("average", None);
        let mut a = Angles::default();
        a.side[0] = [30.0, 0.0, 0.0, 0.0, 0.0, 90.0, 0.0, 0.0, 0.0, 0.0];
        a.side[1] = [0.0, 20.0, 90.0, 0.0, 0.0, 0.0, 90.0, 0.0, 0.0, 0.0];
        let j = joints(&b, &a);
        let [l, r] = j.side;
        assert!(l.knee[0] > 0.1, "the left thigh forward");
        assert!(
            (l.elbow[0] - b.upper).abs() < 1e-9 && (l.elbow[2] - l.shoulder[2]).abs() < 1e-9,
            "the arm straight ahead"
        );
        assert!(
            (r.elbow[1] - r.shoulder[1] + b.upper).abs() < 1e-9,
            "the right arm out to the right"
        );
        assert!(r.knee[1] < r.hip[1] - 0.05, "the right leg out to the right");
        assert!(r.ankle[0] < r.knee[0] - 0.2, "a knee bends backwards");
        a.whole[2] = 30.0;
        let j = joints(&b, &a);
        assert!(
            j.side[0].shoulder[0] < -0.03 && j.side[1].shoulder[0] > 0.03,
            "turned to the left"
        );
        a.whole[0] = 40.0;
        assert!(joints(&b, &a).neck[0] > 0.15, "leaning forward");
        // The head is as tall as it should be, and the body one body height.
        for (name, heads) in
            [("average", None), ("child", None), ("slim", Some(6.0)), ("strong", Some(3.0))]
        {
            let b = Build::new(name, heads);
            let j = joints(&b, &Angles::default());
            let limbs = j.limbs(&b, 0.0);
            let top =
                limbs.iter().map(|l| (l.a[2] + l.ra).max(l.b[2] + l.rb)).fold(f64::MIN, f64::max);
            let tall = top - lowest(&limbs).0;
            assert!((tall - 1.0).abs() < 0.02, "{name}: {tall}");
        }
    }

    #[test]
    fn a_camera_shows_what_is_nearer_larger() {
        let side = Camera { scale: 100.0, ..Camera::new(90.0, 0.0, 4.2, 0.6) };
        // Seen from its right side the figure faces to the right.
        assert!(side.see([0.2, 0.0, 0.5])[0] > 0.0);
        assert!(
            side.grow([0.0, -0.1, 0.5]) > side.grow([0.0, 0.1, 0.5]),
            "its right arm is nearer"
        );
        let front = Camera { scale: 100.0, ..Camera::new(0.0, 0.0, 4.2, 0.6) };
        assert!(front.see([0.0, 0.2, 0.5])[0] > 0.0, "its left hand is on our right");
        assert_eq!(front.see([0.0, 0.0, 0.6]), [0.0, 0.0, 420.0]);
        let top = Camera { scale: 100.0, ..Camera::new(90.0, 60.0, 5.0, 0.6) };
        assert!(top.see([0.0, 0.4, 0.0])[1] < top.see([0.0, -0.4, 0.0])[1], "farther is higher up");
    }
}
