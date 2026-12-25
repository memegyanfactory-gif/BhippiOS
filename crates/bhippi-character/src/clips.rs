//! Movements made in code: idle, walk, run, wave, nod, talk, and `say`,
//! which speaks a written line with the face keys.

use crate::math::*;
use crate::rig::{Pose, Rig, STILL, Turn, from_to, then, turn};

/// Keys at even times; every bone and face key named has one per time.
pub(crate) struct Clip {
    pub name: String,
    pub times: Vec<f32>,
    pub turns: Vec<(usize, Vec<Turn>)>,
    pub root: Vec<V3>,
    pub face: Vec<(&'static str, Vec<f32>)>,
}

/// Mouth shapes of speech, by the face keys that make them.
pub(crate) const VISEMES: [(&str, &[(&str, f32)]); 15] = [
    ("sil", &[]),
    ("PP", &[("mouthPressLeft", 0.7), ("mouthPressRight", 0.7), ("mouthRollLower", 0.3)]),
    (
        "FF",
        &[
            ("jawOpen", 0.08),
            ("mouthRollLower", 0.8),
            ("mouthUpperUpLeft", 0.35),
            ("mouthUpperUpRight", 0.35),
        ],
    ),
    (
        "TH",
        &[
            ("jawOpen", 0.2),
            ("tongueOut", 0.45),
            ("mouthLowerDownLeft", 0.2),
            ("mouthLowerDownRight", 0.2),
        ],
    ),
    (
        "DD",
        &[
            ("jawOpen", 0.16),
            ("mouthLowerDownLeft", 0.3),
            ("mouthLowerDownRight", 0.3),
            ("tongueOut", 0.12),
        ],
    ),
    ("kk", &[("jawOpen", 0.2), ("mouthStretchLeft", 0.15), ("mouthStretchRight", 0.15)]),
    ("CH", &[("jawOpen", 0.1), ("mouthFunnel", 0.6), ("mouthPucker", 0.15)]),
    (
        "SS",
        &[
            ("jawOpen", 0.05),
            ("mouthStretchLeft", 0.35),
            ("mouthStretchRight", 0.35),
            ("mouthLowerDownLeft", 0.25),
            ("mouthLowerDownRight", 0.25),
        ],
    ),
    (
        "nn",
        &[
            ("jawOpen", 0.13),
            ("mouthLowerDownLeft", 0.15),
            ("mouthLowerDownRight", 0.15),
            ("tongueOut", 0.1),
        ],
    ),
    ("RR", &[("jawOpen", 0.14), ("mouthFunnel", 0.35), ("mouthPucker", 0.25)]),
    (
        "aa",
        &[
            ("jawOpen", 0.62),
            ("mouthLowerDownLeft", 0.2),
            ("mouthLowerDownRight", 0.2),
            ("mouthUpperUpLeft", 0.15),
            ("mouthUpperUpRight", 0.15),
        ],
    ),
    (
        "E",
        &[
            ("jawOpen", 0.32),
            ("mouthStretchLeft", 0.4),
            ("mouthStretchRight", 0.4),
            ("mouthUpperUpLeft", 0.15),
            ("mouthUpperUpRight", 0.15),
        ],
    ),
    (
        "ih",
        &[
            ("jawOpen", 0.2),
            ("mouthSmileLeft", 0.3),
            ("mouthSmileRight", 0.3),
            ("mouthStretchLeft", 0.2),
            ("mouthStretchRight", 0.2),
        ],
    ),
    ("oh", &[("jawOpen", 0.42), ("mouthFunnel", 0.6), ("mouthPucker", 0.15)]),
    ("ou", &[("jawOpen", 0.14), ("mouthPucker", 0.75), ("mouthFunnel", 0.2)]),
];

/// English letters to mouth shapes with a length in seconds: longest match
/// first. Rough, but lips, teeth and open vowels land where they should.
const SOUNDS: [(&str, &str, f32); 47] = [
    ("tion", "CH", 0.14),
    ("ough", "oh", 0.16),
    ("igh", "aa", 0.16),
    ("tch", "CH", 0.1),
    ("th", "TH", 0.09),
    ("sh", "CH", 0.1),
    ("ch", "CH", 0.1),
    ("ph", "FF", 0.09),
    ("wh", "ou", 0.07),
    ("ck", "kk", 0.07),
    ("ng", "nn", 0.08),
    ("qu", "ou", 0.1),
    ("oo", "ou", 0.15),
    ("ee", "ih", 0.15),
    ("ea", "ih", 0.14),
    ("ai", "E", 0.15),
    ("ay", "E", 0.15),
    ("oa", "oh", 0.15),
    ("ow", "oh", 0.15),
    ("ou", "oh", 0.15),
    ("oi", "oh", 0.16),
    ("oy", "oh", 0.16),
    ("au", "aa", 0.15),
    ("aw", "aa", 0.15),
    ("er", "RR", 0.11),
    ("a", "aa", 0.13),
    ("e", "E", 0.1),
    ("i", "ih", 0.1),
    ("o", "oh", 0.13),
    ("u", "ou", 0.11),
    ("y", "ih", 0.1),
    ("b", "PP", 0.08),
    ("p", "PP", 0.08),
    ("m", "PP", 0.09),
    ("f", "FF", 0.09),
    ("v", "FF", 0.08),
    ("d", "DD", 0.07),
    ("t", "DD", 0.06),
    ("l", "nn", 0.08),
    ("n", "nn", 0.07),
    ("s", "SS", 0.09),
    ("z", "SS", 0.08),
    ("x", "SS", 0.09),
    ("r", "RR", 0.08),
    ("w", "ou", 0.08),
    ("j", "CH", 0.09),
    ("k", "kk", 0.07),
];

/// The mouth shapes of a line: when each is reached, and which.
fn speech(text: &str) -> (Vec<(f32, &'static str)>, f32) {
    let text = text.to_lowercase();
    let mut out = vec![(0.0, "sil")];
    let mut at = 0.15;
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if let Some((s, v, long)) = SOUNDS.iter().find(|(s, ..)| rest.starts_with(s)) {
            out.push((at + long * 0.5, *v));
            at += long;
            rest = &rest[s.len()..];
            // A doubled letter is one sound; an e at a word's end is silent.
            if s.len() == 1 && rest.starts_with(s) {
                rest = &rest[s.len()..];
            }
            if let Some(after) = rest.strip_prefix('e')
                && !after.starts_with(char::is_alphabetic)
                && !matches!(*v, "E" | "ih" | "aa" | "oh" | "ou")
            {
                rest = after;
            }
            continue;
        }
        let pause = match c {
            '.' | '!' | '?' => 0.4,
            ',' | ';' | ':' | '\n' => 0.24,
            ' ' => 0.03,
            'c' | 'g' | 'h' => {
                out.push((at + 0.035, "kk"));
                0.07
            }
            _ => 0.0,
        };
        if pause > 0.1 {
            out.push((at + 0.08, "sil"));
            out.push((at + pause - 0.04, "sil"));
        }
        at += pause;
        rest = &rest[c.len_utf8()..];
    }
    out.push((at + 0.12, "sil"));
    (out, at + 0.35)
}

/// How strong a face key is at `t` in a line.
fn mouth(line: &[(f32, &str)], key: &str, t: f32) -> f32 {
    let of = |v: &str| {
        let shape = VISEMES.iter().find(|s| s.0 == v).map_or(&[][..], |s| s.1);
        shape.iter().find(|k| k.0 == key).map_or(0.0, |k| k.1)
    };
    let next = line.partition_point(|l| l.0 <= t);
    let a = line[next.saturating_sub(1)];
    let b = line[next.min(line.len() - 1)];
    mix(of(a.1), of(b.1), smooth(a.0, b.0.max(a.0 + 1e-3), t))
}

const X: V3 = [1.0, 0.0, 0.0];
const Y: V3 = [0.0, 1.0, 0.0];
const Z: V3 = [0.0, 0.0, 1.0];

/// Turns by bone name, composed in the order they are given.
struct Body<'a> {
    rig: &'a Rig,
    pose: Pose,
}

impl Body<'_> {
    fn bend(&mut self, bone: &str, axis: V3, degrees: f32) {
        self.set(bone, turn(axis, degrees));
    }
    fn set(&mut self, bone: &str, by: Turn) {
        self.pose.turns.push((self.rig.bone(bone), by));
    }
    /// From the data's spread arms to arms at the sides, then swung forward
    /// (degrees), with the elbow bent.
    fn arm(&mut self, side: &str, swing: f32, elbow: f32) {
        let s = if side == "L" { 1.0 } else { -1.0 };
        let upper = self.rig.bone(&format!("upperarm01.{side}"));
        let fore = self.rig.bone(&format!("lowerarm01.{side}"));
        let hand = self.rig.bone(&format!("wrist.{side}"));
        let along = unit(sub(self.rig.heads[fore], self.rig.heads[upper]));
        let hang = [s * 0.13, -1.0, -0.02];
        // The shoulder takes its share, or it would stand up as a hump.
        let share = from_to(along, unit(lerp(along, hang, 0.3)));
        self.set(&format!("shoulder01.{side}"), share);
        let whole = then(turn(X, -swing), from_to(along, hang));
        let back = |q: Turn| [-q[0], -q[1], -q[2], q[3]];
        self.set(&format!("upperarm01.{side}"), then(back(share), whole));
        // The forearm goes forward and a little in, whatever the arm does.
        let along = sub(self.rig.heads[hand], self.rig.heads[fore]);
        let (up, bent) = (swing.to_radians(), elbow.to_radians());
        let goal = [s * mix(0.05, -0.12, elbow / 90.0), -(up + bent).cos(), (up + bent).sin()];
        let goal = crate::rig::turned(back(whole), unit(goal));
        self.set(&format!("lowerarm01.{side}"), from_to(along, goal));
        self.fingers(side, 1.0);
    }
    /// A hand at rest: fingers together and a little bent.
    fn fingers(&mut self, side: &str, much: f32) {
        let way = |b: &Self, name: &str| {
            let i = b.rig.bone(name);
            unit(sub(b.rig.tails[i], b.rig.heads[i]))
        };
        let middle = way(self, &format!("finger3-1.{side}"));
        for (f, near) in [(1, 0.3), (2, 0.55), (3, 0.0), (4, 0.55), (5, 0.6)] {
            for (part, curl) in [(1, 9.0), (2, 20.0), (3, 12.0)] {
                let name = format!("finger{f}-{part}.{side}");
                let along = way(self, &name);
                if part == 1 {
                    self.set(&name, from_to(along, unit(lerp(along, middle, near * much))));
                }
                // Towards the palm, which looks down and forward at rest.
                let hinge = cross(along, [0.0, -0.8, -0.6]);
                let curl = if f == 1 { curl * 0.4 } else { curl * (0.8 + f as f32 * 0.08) };
                self.bend(&name, hinge, curl * much);
            }
        }
    }
    /// Thigh forward, knee and foot, in degrees.
    fn leg(&mut self, side: &str, hip: f32, knee: f32, foot: f32) {
        let s = if side == "L" { 1.0 } else { -1.0 };
        let thigh = self.rig.bone(&format!("upperleg01.{side}"));
        let shin = self.rig.bone(&format!("lowerleg01.{side}"));
        let along = sub(self.rig.heads[shin], self.rig.heads[thigh]);
        // The data stands with its feet apart.
        let lean = (along[0] * s / -along[1]).atan().to_degrees() * 0.8;
        let inward = turn(Z, -s * lean);
        self.set(&format!("upperleg01.{side}"), then(turn(X, -hip), inward));
        self.bend(&format!("lowerleg01.{side}"), X, knee);
        self.bend(&format!("foot.{side}"), X, foot);
    }
}

fn blink(t: f32, at: &[f32]) -> f32 {
    at.iter().map(|b| smooth(0.0, 0.07, t - b) * smooth(0.2, 0.09, t - b)).fold(0.0, f32::max)
}

const RATE: f32 = 24.0;

/// Samples a movement: `at` poses the body and gives face keys for a time.
fn clip(
    rig: &Rig,
    name: &str,
    long: f32,
    grounded: bool,
    at: impl Fn(&mut Body, f32) -> Vec<(&'static str, f32)>,
) -> Clip {
    let n = (long * RATE).round().max(2.0) as usize;
    let mut out = Clip {
        name: name.into(),
        times: Vec::new(),
        turns: Vec::new(),
        root: Vec::new(),
        face: Vec::new(),
    };
    let soles: Vec<usize> = (0..rig.names.len())
        .filter(|i| rig.names[*i].starts_with("foot") || rig.names[*i].starts_with("toe"))
        .collect();
    let low = |places: &[crate::rig::Place]| {
        let tip = |i: &usize| {
            let tail = rig.carry(places, *i, rig.tails[*i])[1];
            // The heel lies under and behind the ankle.
            let heel = add(rig.heads[*i], [0.0, -rig.heads[*i][1] * 0.75, -0.04]);
            tail.min(rig.carry(places, *i, heel)[1])
        };
        soles.iter().map(tip).fold(f32::MAX, f32::min)
    };
    let rest = low(&rig.places(&Pose::default()));
    for i in 0..=n {
        let t = i as f32 / n as f32 * long;
        let mut body = Body { rig, pose: Pose::default() };
        let face = at(&mut body, t);
        let pose = body.pose;
        let sink = if grounded { rest - low(&rig.places(&pose)) } else { 0.0 };
        let shift = pose.moves.iter().fold([0.0, sink, 0.0], |s, m| add(s, m.1));
        out.times.push(t);
        out.root.push(add(rig.heads[0], shift));
        let mut done: Vec<usize> = Vec::new();
        for (bone, _) in &pose.turns {
            if done.contains(bone) {
                continue;
            }
            done.push(*bone);
            let q = pose.turns.iter().filter(|t| t.0 == *bone).fold(STILL, |q, t| then(t.1, q));
            match out.turns.iter_mut().find(|t| t.0 == *bone) {
                Some(track) => track.1.push(q),
                None => out.turns.push((*bone, vec![q])),
            }
        }
        for (key, v) in face {
            match out.face.iter_mut().find(|f| f.0 == key) {
                Some(track) => track.1.push(v),
                None => out.face.push((key, vec![v])),
            }
        }
    }
    out
}

fn blinks(t: f32, at: &[f32]) -> Vec<(&'static str, f32)> {
    let b = blink(t, at);
    vec![("eyeBlinkLeft", b), ("eyeBlinkRight", b)]
}

/// Standing and breathing; `lively` adds what talking hands and heads do.
fn stand(b: &mut Body, t: f32, long: f32, lively: f32) {
    use std::f32::consts::TAU;
    let turns = (long / 4.0).round().max(1.0);
    let breath = (t / long * turns * TAU).sin();
    let sway = (t / long * TAU).sin();
    b.bend("spine03", X, breath * 0.5);
    b.bend("spine01", X, -breath * 1.1);
    b.bend("clavicle.L", Z, breath * 1.0);
    b.bend("clavicle.R", Z, -breath * 1.0);
    b.bend("spine05", Z, sway * 0.6);
    let (n1, n2) = (noise([t * 1.7, 0.5, 0.5]) - 0.5, noise([t * 1.3, 9.5, 0.5]) - 0.5);
    // Quiet at both ends, so that it loops.
    let ends = smooth(0.0, 0.5, t) * smooth(0.0, 0.5, long - t);
    let live = lively * ends;
    b.bend("neck02", Y, sway * 2.0 + n2 * 12.0 * live);
    b.bend("head", X, breath * 0.6 + n1 * 11.0 * live);
    b.bend("head", Z, n2 * 6.0 * live);
    let hand = smooth(0.35, 0.65, noise([t * 0.9, 3.5, 0.5])) * live;
    let other = smooth(0.45, 0.75, noise([t * 0.8, 7.5, 0.5])) * live;
    b.arm("R", 3.0 + 16.0 * hand, 14.0 + 62.0 * hand + n1 * 30.0 * live);
    b.arm("L", 3.0 + 12.0 * other, 14.0 + 50.0 * other + n2 * 30.0 * live);
    b.leg("L", 0.5, 2.0, -1.5);
    b.leg("R", 0.5, 2.0, -1.5);
}

fn gait(b: &mut Body, phase: f32, run: bool) {
    use std::f32::consts::{PI, TAU};
    let a = phase * TAU;
    let (stride, lift, lean, arm, elbow) =
        if run { (36.0, 88.0, 9.0, 34.0, 82.0) } else { (22.0, 52.0, 2.5, 20.0, 16.0) };
    b.bend("spine05", X, lean);
    b.bend("spine05", Y, -a.cos() * 4.0);
    b.bend("spine02", Y, a.cos() * 8.0);
    b.bend("neck02", Y, -a.cos() * 3.0);
    b.bend("head", X, -lean * 0.7);
    b.bend("spine04", Z, a.sin() * 1.6);
    for (side, a) in [("L", a), ("R", a + PI)] {
        // Forward most at 0, back most at half; the knee folds on the way
        // forward and gives a little as the foot takes the weight.
        let hip = a.cos() * stride + if run { 10.0 } else { 5.0 };
        let swing = smooth(0.0, 1.0, -(a + 0.35).sin()).powf(0.8);
        let give = smooth(0.35, 1.0, (a - 0.1).sin()) * if run { 26.0 } else { 11.0 };
        let knee = 5.0 + swing * lift + give;
        // Heel first, then off the toes.
        let push = smooth(0.2, 1.0, -(a - 0.35).cos()) * smooth(-0.6, 0.4, (a - 0.2).sin());
        let foot = -(knee - hip) * 0.45 - a.cos().max(0.0) * 8.0 + push * 24.0;
        b.leg(side, hip, knee, foot);
        b.bend(&format!("toe1-1.{side}"), X, -push * 24.0);
        for toe in 2..=5 {
            b.bend(&format!("toe{toe}-1.{side}"), X, -push * 24.0);
        }
        let swing = -a.cos() * arm;
        b.arm(side, swing, elbow + (swing * 0.6).max(-elbow * 0.5));
    }
}

/// Every clip; `say` adds one that speaks the line.
pub(crate) fn all(rig: &Rig, say: Option<&str>) -> Vec<Clip> {
    let mut out = vec![
        clip(rig, "idle", 6.0, false, |b, t| {
            stand(b, t, 6.0, 0.0);
            blinks(t, &[1.4, 4.3])
        }),
        clip(rig, "walk", 1.08, true, |b, t| {
            gait(b, t / 1.08, false);
            blinks(t, &[])
        }),
        clip(rig, "run", 0.7, true, |b, t| {
            gait(b, t / 0.7, true);
            blinks(t, &[])
        }),
        clip(rig, "wave", 2.6, false, |b, t| {
            stand(b, t, 2.6, 0.0);
            let up = smooth(0.0, 0.5, t) * smooth(2.6, 2.1, t);
            let side = (t * 9.0).sin() * smooth(0.4, 0.7, t) * smooth(2.3, 2.0, t);
            b.pose.turns.retain(|q| {
                let n = &b.rig.names[q.0];
                !["shoulder01.R", "upperarm01.R", "lowerarm01.R"].contains(&n.as_str())
            });
            let (upper, fore) = (b.rig.bone("upperarm01.R"), b.rig.bone("lowerarm01.R"));
            let along = sub(b.rig.heads[fore], b.rig.heads[upper]);
            let hang = [-0.16, -1.0, -0.02];
            let goal = lerp(hang, [-1.0, 0.12, 0.35], up);
            b.set("upperarm01.R", from_to(along, goal));
            // The forearm's goal, seen from the upper arm as it now is.
            let q = from_to(along, goal);
            let hand = sub(b.rig.heads[b.rig.bone("wrist.R")], b.rig.heads[fore]);
            let now = crate::rig::turned(q, hand);
            let high = lerp(unit(now), [-0.25 + side * 0.4, 1.0, 0.25], up);
            let back = [-q[0], -q[1], -q[2], q[3]];
            b.set("lowerarm01.R", from_to(hand, crate::rig::turned(back, high)));
            let mut face = blinks(t, &[0.3]);
            face.extend([("mouthSmileLeft", up * 0.7), ("mouthSmileRight", up * 0.7)]);
            face
        }),
        clip(rig, "nod", 1.4, false, |b, t| {
            stand(b, t, 1.4, 0.0);
            let nod = (t / 1.4 * 2.0 * std::f32::consts::TAU).sin().max(-0.35);
            b.bend("head", X, nod * 13.0 * smooth(1.4, 1.2, t));
            b.bend("neck02", X, nod * 5.0 * smooth(1.4, 1.2, t));
            blinks(t, &[0.2])
        }),
    ];
    let lines = [
        ("talk", Some("Hello, how are you today? It is so good to see you, my friend.")),
        ("say", say),
    ];
    for (name, text) in lines {
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else { continue };
        let (line, long) = speech(text);
        out.push(clip(rig, name, long, false, |b, t| {
            stand(b, t, long, 1.0);
            let every: Vec<f32> =
                (0..(long / 2.7) as usize + 1).map(|i| 0.5 + i as f32 * 2.7).collect();
            let mut face = blinks(t, &every);
            let ends = smooth(0.0, 0.3, t) * smooth(0.0, 0.3, long - t);
            let brow = smooth(0.5, 0.8, noise([t * 1.5, 5.5, 0.5])) * ends;
            face.extend([
                ("browInnerUp", brow * 0.5),
                ("browOuterUpLeft", brow * 0.45),
                ("browOuterUpRight", brow * 0.45),
            ]);
            let mut keys: Vec<&'static str> =
                VISEMES.iter().flat_map(|v| v.1.iter().map(|k| k.0)).collect();
            keys.sort_unstable();
            keys.dedup();
            face.extend(keys.into_iter().map(|k| (k, mouth(&line, k, t))));
            face
        }));
    }
    out
}
