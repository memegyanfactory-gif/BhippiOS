//! `pose_guide`: a jointed figure in a chosen perspective, frame by frame, as
//! ordinary pictures for whatever makes the final ones. Walks, runs and other
//! ready actions, own poses on top of them, or only own poses.

use std::collections::BTreeMap;

use bhippi_draw::Pic;
use bhippi_draw::args::hex;
use bhippi_draw::parts::between;
use bhippi_draw::pic::{Blend, Colour};
use serde_json::{Map, Value, json};

use crate::args::{Args, Kind, Tool, may};
use crate::canvas::{self, resized};
use crate::figure::{self, Angles, Build, Camera, Joints, LIMBS, Limb, V, WHOLE};
use crate::files::{picture, png, store};
use crate::{Answer, Place, Problem, short};

const ACTIONS: &[&str] = &["walk", "run", "sneak", "limp", "heavy", "jump", "stand"];
const VIEWS: &[&str] = &["side", "front", "back", "three_quarter", "three_quarter_back"];
const STYLES: &[&str] = &["mannequin", "gray", "lines", "openpose", "depth"];

pub const TOOL: Tool = Tool {
    name: "pose_guide",
    family: "pictures",
    about: "Draws a jointed figure of balls and simple shapes, frame by frame, in the perspective you choose: a walk in 24 frames, a run, a jump, or your own poses. Shows all frames on one sheet to check; with `folder` it writes one ordinary PNG per frame, to hand to any picture maker as the pose, and poses.json with every joint in pixels.",
    params: &[
        may(
            "action",
            Kind::Word(ACTIONS),
            "A ready action (stand). walk, run, sneak, limp and heavy are one cycle of two steps",
        ),
        may(
            "poses",
            Kind::Texts,
            "Own poses, each at a frame: \"frame=1 right_arm=150 right_elbow=30 lean=10\". They replace those angles of the action; between two poses the way is filled in. Without left_ or right_ both sides are meant. All names come with `action`: stand and no folder",
        ),
        may("frames", Kind::Whole, "How many frames (24; 1 for stand)"),
        may(
            "view",
            Kind::Word(VIEWS),
            "side (default), front, back, three_quarter, three_quarter_back",
        ),
        may(
            "turn",
            Kind::Number,
            "Instead of view: 0 sees the face, 90 the side, 180 the back; any number between",
        ),
        may(
            "above",
            Kind::Number,
            "Camera above the figure, in degrees: 0 level (default), 45 looks down, 90 from the top, below 0 from under",
        ),
        may(
            "distance",
            Kind::Number,
            "Camera distance in body heights: 2 strong perspective, 4.2 (default), 20 flat",
        ),
        may(
            "horizon",
            Kind::Number,
            "The eye line of the picture it goes into, in pixels from the top; sets the perspective by itself",
        ),
        may("facing", Kind::Word(&["right", "left"]), "Which way it goes (right)"),
        may("size", Kind::Numbers, "[width, height] of each frame ([1024, 1024])"),
        may(
            "stand",
            Kind::Numbers,
            "Where it stands in the frame: [x, y of the ground, body height] in pixels (fitted)",
        ),
        may(
            "travel",
            Kind::Flag,
            "It moves on through the picture; false (default) walks on the spot",
        ),
        may("body", Kind::Word(Build::NAMES), "average, slim, strong, heavy, child"),
        may(
            "heads",
            Kind::Number,
            "How many heads tall: 7.4 is real, 6 to 7 anime, 3 a small cute figure",
        ),
        may(
            "style",
            Kind::Word(STYLES),
            "mannequin (left side blue, right side orange); gray; lines (bones and joints); openpose or depth (for pose or depth control in ComfyUI)",
        ),
        may(
            "floor",
            Kind::Word(&["line", "grid", "none"]),
            "line under the feet (default), a grid in perspective, none",
        ),
        may("behind", Kind::Text, "A picture to stand in; its size is used"),
        may("background", Kind::Text, "Colour behind the figure (#ececec)"),
        may("folder", Kind::Text, "Write the frames here, as <action>-01.png and so on"),
        may("replace", Kind::Flag, "Write over frames that are there"),
    ],
    run: guide,
};

/// One cycle in eight moments: this side's foot lands, takes the weight, passes
/// under the body, pushes up, leaves the ground, lifts, passes, reaches.
struct Cycle {
    hip: [f64; 8],
    knee: [f64; 8],
    foot: [f64; 8],
    arm: [f64; 8],
    elbow: [f64; 8],
    lift: [f64; 8],
    lean: f64,
    twist: f64,
    sway: f64,
    seconds: f64,
}

const WALK: Cycle = Cycle {
    hip: [25.0, 21.0, 5.0, -11.0, -23.0, -13.0, 17.0, 29.0],
    knee: [3.0, 17.0, 6.0, 4.0, 20.0, 54.0, 62.0, 27.0],
    foot: [17.0, 0.0, 0.0, -8.0, -36.0, -52.0, -18.0, 6.0],
    arm: [-24.0, -21.0, -7.0, 8.0, 24.0, 21.0, 7.0, -12.0],
    elbow: [10.0, 12.0, 16.0, 22.0, 30.0, 28.0, 20.0, 13.0],
    lift: [0.0; 8],
    lean: 3.0,
    twist: 9.0,
    sway: 0.012,
    seconds: 1.0,
};

fn cycle(action: &str) -> Option<Cycle> {
    Some(match action {
        "walk" => WALK,
        "run" => Cycle {
            hip: [34.0, 26.0, 4.0, -22.0, -30.0, -4.0, 34.0, 52.0],
            knee: [22.0, 42.0, 34.0, 14.0, 46.0, 96.0, 104.0, 62.0],
            foot: [6.0, 0.0, 0.0, -30.0, -62.0, -70.0, -30.0, 2.0],
            arm: [-46.0, -38.0, -10.0, 18.0, 44.0, 36.0, 8.0, -26.0],
            elbow: [82.0, 84.0, 90.0, 96.0, 100.0, 98.0, 92.0, 86.0],
            lift: [0.0, 0.0, 0.0, 0.035, 0.0, 0.0, 0.0, 0.035],
            lean: 13.0,
            twist: 15.0,
            sway: 0.008,
            seconds: 0.62,
        },
        "sneak" => Cycle {
            hip: [38.0, 34.0, 20.0, 2.0, -14.0, 4.0, 42.0, 52.0],
            knee: [24.0, 40.0, 36.0, 28.0, 36.0, 74.0, 92.0, 62.0],
            foot: [-8.0, 0.0, 0.0, -6.0, -30.0, -46.0, -30.0, -14.0],
            arm: [-10.0, -8.0, 0.0, 8.0, 14.0, 12.0, 4.0, -6.0],
            elbow: [96.0, 98.0, 102.0, 106.0, 108.0, 106.0, 102.0, 98.0],
            lean: 20.0,
            twist: 5.0,
            seconds: 1.7,
            ..WALK
        },
        "limp" => Cycle {
            hip: [22.0, 18.0, 4.0, -10.0, -20.0, -10.0, 12.0, 24.0],
            knee: [8.0, 30.0, 14.0, 6.0, 26.0, 58.0, 56.0, 26.0],
            foot: [12.0, 0.0, 0.0, -10.0, -38.0, -46.0, -14.0, 4.0],
            lean: 12.0,
            twist: 12.0,
            sway: 0.03,
            seconds: 1.2,
            ..WALK
        },
        "heavy" => Cycle {
            hip: [20.0, 17.0, 4.0, -9.0, -18.0, -10.0, 13.0, 22.0],
            knee: [6.0, 22.0, 10.0, 7.0, 18.0, 40.0, 46.0, 22.0],
            foot: [10.0, 0.0, 0.0, -6.0, -26.0, -36.0, -12.0, 4.0],
            arm: [-15.0, -13.0, -4.0, 5.0, 15.0, 13.0, 4.0, -8.0],
            elbow: [22.0, 24.0, 27.0, 30.0, 34.0, 32.0, 28.0, 24.0],
            lean: 4.0,
            twist: 12.0,
            sway: 0.03,
            seconds: 1.4,
            ..WALK
        },
        _ => return None,
    })
}

/// A jump from standing to standing, at these shares of the way.
const JUMP: [(f64, &str); 8] = [
    (0.0, ""),
    (0.2, "hip=74 knee=104 foot=0 lean=38 arm=-52 elbow=14 lift=0"),
    (0.32, "hip=-4 knee=4 foot=-46 lean=4 arm=120 elbow=20 lift=0"),
    (0.44, "hip=22 knee=52 foot=-38 lean=6 arm=158 elbow=16 lift=0.2"),
    (0.52, "hip=44 knee=74 foot=-22 lean=12 arm=140 elbow=22 lift=0.27"),
    (0.66, "hip=26 knee=18 foot=2 lean=10 arm=70 elbow=20 lift=0.06"),
    (0.76, "hip=70 knee=94 foot=0 lean=34 arm=24 elbow=26 lift=0"),
    (1.0, ""),
];

/// A smooth closed way through eight moments (Catmull and Rom).
fn round(v: &[f64; 8], p: f64) -> f64 {
    let p = p.rem_euclid(1.0) * 8.0;
    let (i, f) = (p as usize, p.fract());
    let [a, b, c, d] = [7, 0, 1, 2].map(|k| v[(i + k) % 8]);
    b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
}

/// Which angle a name sets: the side (None for both) and its place, or the
/// place among those of the whole body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Angle {
    Side(u8, u8),
    Whole(u8),
}

fn angles_named(name: &str) -> Vec<Angle> {
    let (sides, rest) = if let Some(r) = name.strip_prefix("left_") {
        (0..1, r)
    } else if let Some(r) = name.strip_prefix("right_") {
        (1..2, r)
    } else {
        (0..2, name)
    };
    if let Some(i) = LIMBS.iter().position(|l| *l == rest) {
        return sides.map(|s| Angle::Side(s, i as u8)).collect();
    }
    WHOLE.iter().position(|l| *l == name).map(|i| Angle::Whole(i as u8)).into_iter().collect()
}

fn all_names() -> String {
    format!("{} (each also with left_ or right_), {}", LIMBS.join(", "), WHOLE.join(", "))
}

/// The angles set along the way: for each its keys, frame and value.
type Keys = BTreeMap<Angle, Vec<(f32, f32)>>;

/// Reads `hip=20 knee=30`, also `hip: 20, knee: 30`, into keys at a frame.
fn read_pose(line: &str, at: f32, keys: &mut Keys) -> Result<Option<f32>, String> {
    let mut frame = None;
    let mut read = Vec::new();
    let gap = |c: char| c.is_whitespace() || "=:,;{}\"".contains(c);
    let words: Vec<&str> = line.split(gap).filter(|w| !w.is_empty()).collect();
    for pair in words.chunks(2) {
        let name = pair[0].to_ascii_lowercase().replace('-', "_");
        let angles = angles_named(&name);
        if angles.is_empty() && name != "frame" {
            return Err(format!("There is no \"{name}\". Names: frame, {}.", all_names()));
        }
        let value = pair.get(1).and_then(|v| v.trim_end_matches('°').parse::<f32>().ok());
        let Some(value) = value.filter(|v| v.is_finite()) else {
            return Err(format!("{name} needs a number."));
        };
        if name == "frame" {
            frame = Some(value);
        }
        read.extend(angles.into_iter().map(|a| (a, value)));
    }
    let at = frame.unwrap_or(at);
    for (a, v) in read {
        let k = keys.entry(a).or_default();
        k.retain(|(f, _)| *f != at);
        k.push((at, v));
        k.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    Ok(frame)
}

/// The whole way: an action and own poses on top.
pub struct Way {
    action: String,
    jump: Keys,
    own: Keys,
    pub frames: usize,
    /// The last frame leads to the first.
    pub again: bool,
    pub build: Build,
}

impl Way {
    /// The body's angles at a share of the way, 0 to 1.
    fn angles(&self, p: f64) -> Angles {
        let mut a = Angles::stand();
        if let Some(c) = cycle(&self.action) {
            let turn = std::f64::consts::TAU;
            // Who limps hurries over the leg that hurts, the right one.
            let limps = self.action == "limp";
            let p = if limps { p + 0.45 * ((turn * p).cos() - 1.0) / turn } else { p };
            for (s, side) in a.side.iter_mut().enumerate() {
                let q = p + 0.5 * s as f64;
                side[0] = round(&c.hip, q);
                side[2] = round(&c.knee, q).max(0.0);
                side[4] = round(&c.foot, q);
                side[5] = round(&c.arm, q);
                side[8] = round(&c.elbow, q);
                (side[1], side[3], side[6]) = (0.5, 4.0, 9.0);
            }
            if limps {
                // It stays bent and steps short; the body falls to that side.
                let on = (-(turn * p).sin()).max(0.0);
                a.side[1][0] *= 0.75;
                a.side[1][2] += 10.0 * on;
                a.whole[1] = 11.0 * on;
            }
            // The shoulders go against the hips: with the left foot ahead the
            // left shoulder is back.
            a.whole[0] = c.lean;
            a.whole[2] = c.twist * (turn * p).cos();
            a.whole[8] = c.sway * (turn * (p + 0.02)).sin() * if limps { 0.6 } else { 1.0 };
            a.whole[9] = round(&c.lift, p).max(0.0);
        }
        let mut set = |keys: &Keys, x: f32, again: Option<f32>| {
            for (angle, k) in keys {
                let v = f64::from(between(k, x, again));
                match angle {
                    Angle::Side(s, i) => a.side[usize::from(*s)][usize::from(*i)] = v,
                    Angle::Whole(i) => a.whole[usize::from(*i)] = v,
                }
            }
        };
        set(&self.jump, p as f32, None);
        let n = self.frames as f32;
        // Frames count from 1; a cycle comes back to 1 after the last.
        let x = 1.0 + p as f32 * if self.again { n } else { (n - 1.0).max(0.0) };
        set(&self.own, x, self.again.then_some(n));
        a
    }

    fn share(&self, frame: usize) -> f64 {
        let n = self.frames as f64;
        frame as f64 / if self.again { n } else { (n - 1.0).max(1.0) }
    }

    /// The body at a share of the way, standing on the ground.
    fn body(&self, p: f64) -> (Joints, Vec<Limb>) {
        let a = self.angles(p);
        let mut j = figure::joints(&self.build, &a);
        let low = figure::lowest(&j.limbs(&self.build, a.whole[10])).0;
        j.each(|v| [v[0], v[1], v[2] - low + a.whole[9]]);
        let limbs = j.limbs(&self.build, a.whole[10]);
        (j, limbs)
    }

    /// How far the body has gone at each frame when the foot on the ground
    /// stays where it is, and how far in the whole cycle; in body heights.
    fn gone(&self) -> (Vec<f64>, f64) {
        const FINE: usize = 20;
        let n = self.frames * FINE;
        // The places a foot can stand on: heel, ball and toe of both feet.
        let all = |i: usize| {
            let limbs = self.body(i as f64 / n as f64).1;
            let feet = limbs.into_iter().filter(|l| matches!(l.part, 12 | 22));
            feet.map(|l| [l.b[0], l.b[2] - l.rb]).collect::<Vec<_>>()
        };
        let (mut at, mut speed, mut out) = (0.0, None::<f64>, Vec::new());
        let mut before = all(0);
        for i in 0..n {
            if i % FINE == 0 {
                out.push(at);
            }
            let now = all(i + 1);
            // The same place of the same foot before and after.
            let low = before
                .iter()
                .zip(&now)
                .min_by(|a, b| (a.0[1] + a.1[1]).total_cmp(&(b.0[1] + b.1[1])));
            let Some((a, b)) = low else { break };
            let step = (a[0] - b[0]).max(0.0);
            // In the air it goes on as fast as before.
            let step = if b[1] < 0.012 { step } else { speed.unwrap_or(step) };
            speed = Some(speed.map_or(step, |s| s * 0.9 + step * 0.1));
            at += step;
            before = now;
        }
        (out, at)
    }
}

/// A picture of the figure being made: twice as fine as it will be.
struct Clay {
    w: usize,
    h: usize,
    deep: Vec<f32>,
    part: Vec<u8>,
    color: Vec<[f32; 3]>,
}

fn tint(side: u8, part: u8, style: &str) -> [f32; 3] {
    let end = matches!(part % 10, 2 | 5) && part >= 10;
    let c: [f32; 3] = match (style, side) {
        ("gray", 0) => [196.0, 199.0, 206.0],
        ("gray", 1) => [176.0, 180.0, 189.0],
        ("gray", _) => [214.0, 217.0, 223.0],
        (_, 1) => [104.0, 150.0, 232.0],
        (_, 2) => [240.0, 158.0, 84.0],
        _ if part == 3 => [222.0, 222.0, 226.0],
        _ => [188.0, 190.0, 197.0],
    };
    if end { c.map(|v| v * 0.86) } else { c }
}

impl Clay {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            deep: vec![f32::MAX; w * h],
            part: vec![0; w * h],
            color: vec![[0.0; 3]; w * h],
        }
    }

    /// Lays on two balls and what lies between them, each pixel at its depth.
    fn lay(&mut self, [a, b]: [V; 2], [ra, rb]: [f64; 2], part: u8, color: [f32; 3]) {
        let (r, dx, dy) = (ra.max(rb), b[0] - a[0], b[1] - a[1]);
        let lo = |k: usize| (a[k].min(b[k]) - r).floor().max(0.0) as usize;
        let hi = |k: usize, most: usize| ((a[k].max(b[k]) + r).ceil().max(0.0) as usize).min(most);
        let all = dx * dx + dy * dy;
        for y in lo(1)..hi(1, self.h) {
            for x in lo(0)..hi(0, self.w) {
                let (px, py) = (x as f64 + 0.5 - a[0], y as f64 + 0.5 - a[1]);
                let t = if all > 1e-9 { ((px * dx + py * dy) / all).clamp(0.0, 1.0) } else { 0.0 };
                let (cx, cy) = (px - dx * t, py - dy * t);
                let r = ra + (rb - ra) * t;
                let d2 = cx * cx + cy * cy;
                if d2 > r * r {
                    continue;
                }
                let h = (r * r - d2).sqrt();
                let z = (a[2] + (b[2] - a[2]) * t - h) as f32;
                let i = y * self.w + x;
                if z >= self.deep[i] {
                    continue;
                }
                // Soft light from the upper left.
                let l = ((-0.42 * cx - 0.62 * cy + 0.66 * h) / r).max(0.0) as f32;
                let k = 0.66 + 0.42 * l;
                self.deep[i] = z;
                self.part[i] = part;
                self.color[i] = color.map(|c| (c * k).min(255.0));
            }
        }
    }

    /// Lays on a trunk: at each place along it the cut is an ellipse, `wide`
    /// along `left` and `deep` along `fwd` (both as the camera sees them).
    fn lay_flat(
        &mut self,
        [a, b]: [V; 2],
        wide: [f64; 2],
        deep: [f64; 2],
        ([left, fwd], round): ([V; 2], f64),
        part: u8,
        color: [f32; 3],
    ) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        let r = wide[0].max(wide[1]).max(deep[0]).max(deep[1]);
        // Along the trunk on the picture, and across it.
        let along = if long > 1e-6 { [dx / long, dy / long] } else { [0.0, 1.0] };
        let across = [-along[1], along[0]];
        let on = |v: V, w: [f64; 2]| v[0] * w[0] + v[1] * w[1];
        let (ln, fn_, la, fa) =
            (on(left, across), on(fwd, across), on(left, along), on(fwd, along));
        let lo = |k: usize| (a[k].min(b[k]) - r).floor().max(0.0) as usize;
        let hi = |k: usize, most: usize| ((a[k].max(b[k]) + r).ceil().max(0.0) as usize).min(most);
        for y in lo(1)..hi(1, self.h) {
            for x in lo(0)..hi(0, self.w) {
                let p = [x as f64 + 0.5 - a[0], y as f64 + 0.5 - a[1]];
                let (u, s) =
                    (p[0] * along[0] + p[1] * along[1], p[0] * across[0] + p[1] * across[1]);
                let t = if long > 1e-6 { (u / long).clamp(0.0, 1.0) } else { 0.0 };
                let beyond = u - t * long;
                let w2 = (wide[0] + (wide[1] - wide[0]) * t).powi(2);
                let d2 = (deep[0] + (deep[1] - deep[0]) * t).powi(2);
                let nn = w2 * ln * ln + d2 * fn_ * fn_;
                let nv = w2 * ln * left[2] + d2 * fn_ * fwd[2];
                let vv = w2 * left[2] * left[2] + d2 * fwd[2] * fwd[2];
                let cap = (w2 * la * la + d2 * fa * fa).max(d2 * round * round);
                let left_over = 1.0 - s * s / nn - beyond * beyond / cap;
                if left_over < 0.0 {
                    continue;
                }
                let thick = (vv - nv * nv / nn).max(0.0).sqrt();
                let h = nv / nn * s + thick * left_over.sqrt();
                let z = (a[2] + (b[2] - a[2]) * t - h) as f32;
                let i = y * self.w + x;
                if z >= self.deep[i] {
                    continue;
                }
                // Which way the surface faces: across, along, to the camera.
                let c = left_over.sqrt() / thick.max(1e-6);
                let n = [s / nn - nv / nn * c, beyond / cap, c];
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
                let (nx, ny) =
                    (n[0] * across[0] + n[1] * along[0], n[0] * across[1] + n[1] * along[1]);
                let light = ((-0.42 * nx - 0.62 * ny + 0.66 * n[2]) / l).max(0.0) as f32;
                self.deep[i] = z;
                self.part[i] = part;
                self.color[i] = color.map(|c| (c * (0.66 + 0.42 * light)).min(255.0));
            }
        }
    }

    /// Dark lines round the figure and where one part lies before another.
    fn lines(&self, wide: isize, step: f32) -> Vec<bool> {
        let mut out = vec![false; self.part.len()];
        let ring: Vec<(isize, isize)> = (0..12)
            .map(|i| {
                let (s, c) = (f64::from(i) * 30.0).to_radians().sin_cos();
                ((c * wide as f64).round() as isize, (s * wide as f64).round() as isize)
            })
            .collect();
        for y in 0..self.h as isize {
            for x in 0..self.w as isize {
                let i = y as usize * self.w + x as usize;
                if self.part[i] == 0 {
                    continue;
                }
                out[i] = ring.iter().any(|(dx, dy)| {
                    let (x, y) = (x + dx, y + dy);
                    if x < 0 || y < 0 || x >= self.w as isize || y >= self.h as isize {
                        return false;
                    }
                    let j = y as usize * self.w + x as usize;
                    let gap = self.deep[j] - self.deep[i];
                    self.part[j] == 0
                        || (gap > step && (self.part[j] != self.part[i] || gap > step * 2.0))
                });
            }
        }
        out
    }
}

const INK: Colour = [38, 40, 46, 255];

/// Draws one frame's figure on a picture. `sees` gives a place in pixels.
fn draw(
    on: &mut Pic,
    (j, limbs): &(Joints, Vec<Limb>),
    cam: &Camera,
    b: &Build,
    style: &str,
    range: (f64, f64),
) {
    match style {
        "openpose" => return openpose(on, j, cam, b),
        "lines" => return bones(on, j, cam, b),
        _ => {}
    }
    // Only as much as the figure needs.
    let seen: Vec<([V; 2], [f64; 2], &Limb)> = limbs
        .iter()
        .map(|l| ([cam.see(l.a), cam.see(l.b)], [l.ra * cam.grow(l.a), l.rb * cam.grow(l.b)], l))
        .collect();
    let edge = |k: usize, sign: f64| {
        let far = seen.iter().flat_map(|(p, r, _)| [p[0][k] * sign + r[0], p[1][k] * sign + r[1]]);
        far.fold(f64::MIN, f64::max) * sign
    };
    let most = [on.w as f64, on.h as f64];
    let lo = [0, 1].map(|k| (edge(k, -1.0) - 4.0).floor().clamp(0.0, most[k]));
    let hi = [0, 1].map(|k| (edge(k, 1.0) + 4.0).ceil().clamp(0.0, most[k]));
    let [w, h] = [0, 1].map(|k| (hi[k] - lo[k]).max(0.0) as usize);
    if w == 0 || h == 0 {
        return;
    }
    let mut clay = Clay::new(w * 2, h * 2);
    let fine = |p: V| [(p[0] - lo[0]) * 2.0, (p[1] - lo[1]) * 2.0, p[2] * 2.0];
    for (p, r, l) in &seen {
        let color = tint(l.side, l.part, style);
        match l.flat {
            Some(f) => {
                let deep = [f.deep[0] * cam.grow(l.a) * 2.0, f.deep[1] * cam.grow(l.b) * 2.0];
                let ways = (f.ways.map(|w| cam.way(w)), f.round);
                clay.lay_flat(p.map(fine), r.map(|r| r * 2.0), deep, ways, l.part, color);
            }
            None => clay.lay(p.map(fine), r.map(|r| r * 2.0), l.part, color),
        }
    }
    let tall = cam.scale;
    let wide = (tall * 0.0042).clamp(1.0, 5.0);
    let lines = clay.lines((wide * 2.0).round() as isize, (tall * 2.0 * 0.018) as f32);
    let (near, far) = range;
    let px = (0..clay.part.len())
        .map(|i| {
            if clay.part[i] == 0 {
                return [0; 4];
            }
            if style == "depth" {
                let t = (f64::from(clay.deep[i]) / 2.0 - near) / (far - near).max(1e-6);
                let v = (250.0 - 185.0 * t.clamp(0.0, 1.0)) as u8;
                return [v, v, v, 255];
            }
            if lines[i] {
                return INK;
            }
            let [r, g, b] = clay.color[i].map(|v| v as u8);
            [r, g, b, 255]
        })
        .collect();
    let pic = Pic { w: w * 2, h: h * 2, px };
    let pic = resized(&pic, [0.0, 0.0, pic.w as f64, pic.h as f64], w, h);
    on.lay(&pic, [lo[0] as i32, lo[1] as i32], 1.0, Blend::Normal);
    if style == "depth" {
        return;
    }
    // What lies in front hides the balls and the lines on the face.
    let open = |p: V, slack: f64| {
        let q = fine(cam.see(p));
        let (x, y) = (q[0] as isize, q[1] as isize);
        x >= 0
            && y >= 0
            && (x as usize) < clay.w
            && (y as usize) < clay.h
            && f64::from(clay.deep[y as usize * clay.w + x as usize]) >= q[2] - slack * tall * 2.0
    };
    let thin = (tall * 0.0026).clamp(0.8, 3.0) as f32;
    let soft = [INK[0], INK[1], INK[2], 130];
    for (p, r, _) in j.balls(b) {
        if open(p, r * 1.7) {
            let q = cam.see(p);
            canvas::ring(on, [q[0] as f32, q[1] as f32], (r * cam.grow(p)) as f32, thin, soft);
        }
    }
    // The middle line of the face and the line of the eyes.
    let face = |yaw: f64, up: f64| {
        let ((s, c), (su, cu)) = (yaw.to_radians().sin_cos(), up.to_radians().sin_cos());
        let [f, l, u] = j.look;
        let at = |[a, b, c]: V| {
            figure::add(figure::add(figure::mul(f, a), figure::mul(l, b)), figure::mul(u, c))
        };
        let (deep, wide, tall) = (0.408 * b.head, 0.337 * b.head, 0.4 * b.head);
        let place = figure::add(j.skull, at([deep * c * cu, wide * s * cu, tall * su]));
        (place, figure::unit(at([c * cu / deep, s * cu / wide, su / tall])))
    };
    let mut path = |points: Vec<(V, V)>| {
        for w in points.windows(2) {
            let clear =
                |(p, way): &(V, V)| figure::dot(cam.toward(*p), *way) > 0.12 && open(*p, 0.03);
            if w.iter().all(clear) {
                let q = [cam.see(w[0].0), cam.see(w[1].0)].map(|q| [q[0] as f32, q[1] as f32]);
                canvas::line(on, &q, false, thin, soft);
            }
        }
    };
    let steps = |from: i32, to: i32| (from..=to).map(|i| f64::from(i) * 6.0);
    path(steps(-13, 13).map(|a| face(a, -6.0)).collect());
    path(steps(3, 13).map(|a| face(0.0, a)).collect());
}

/// Bones as lines and joints as rings.
fn bones(on: &mut Pic, j: &Joints, cam: &Camera, b: &Build) {
    let see = |p: V| {
        let q = cam.see(p);
        [q[0] as f32, q[1] as f32]
    };
    let wide = (cam.scale * 0.009).clamp(1.5, 9.0) as f32;
    let color = |s: usize| if s == 0 { [52, 104, 214, 255] } else { [226, 118, 32, 255] };
    let far = usize::from(cam.see(j.side[0].shoulder)[2] < cam.see(j.side[1].shoulder)[2]);
    for k in [far, 1 - far] {
        let s = &j.side[k];
        for run in [
            vec![s.shoulder, s.elbow, s.wrist, s.hand],
            vec![s.hip, s.knee, s.ankle, s.heel, s.ball, s.toe],
        ] {
            canvas::line(on, &run.into_iter().map(see).collect::<Vec<_>>(), false, wide, color(k));
        }
        if k == far {
            let grey = [90, 94, 104, 255];
            let under = figure::add(j.skull, figure::mul(j.look[2], -0.42 * b.head));
            let back = [j.hips, j.belly, j.chest, j.neck, j.chin, under];
            canvas::line(on, &back.map(see), false, wide, grey);
            let [l, r] = j.side.map(|s| (s.shoulder, s.hip));
            canvas::line(on, &[see(l.0), see(r.0)], false, wide, grey);
            canvas::line(on, &[see(l.1), see(r.1)], false, wide, grey);
            canvas::ring(on, see(j.skull), (0.42 * b.head * cam.grow(j.skull)) as f32, wide, grey);
            let look = figure::add(j.skull, figure::mul(j.look[0], 0.62 * b.head));
            canvas::line(on, &[see(j.skull), see(look)], false, wide * 0.7, grey);
        }
    }
    for (p, r, side) in j.balls(b) {
        let r = (r * 0.62 * cam.grow(p)) as f32;
        canvas::dot(on, see(p), r, [255, 255, 255, 255]);
        canvas::ring(on, see(p), r, wide * 0.7, color(usize::from(side) - 1));
    }
}

/// The 18 points and 17 lines of OpenPose pictures, in their usual colours
/// (as ControlNet's own drawing of them).
fn openpose(on: &mut Pic, j: &Joints, cam: &Camera, b: &Build) {
    const LINES: [[usize; 2]; 17] = [
        [2, 3],
        [2, 6],
        [3, 4],
        [4, 5],
        [6, 7],
        [7, 8],
        [2, 9],
        [9, 10],
        [10, 11],
        [2, 12],
        [12, 13],
        [13, 14],
        [2, 1],
        [1, 15],
        [15, 17],
        [1, 16],
        [16, 18],
    ];
    const COLOURS: [[u8; 3]; 18] = [
        [255, 0, 0],
        [255, 85, 0],
        [255, 170, 0],
        [255, 255, 0],
        [170, 255, 0],
        [85, 255, 0],
        [0, 255, 0],
        [0, 255, 85],
        [0, 255, 170],
        [0, 255, 255],
        [0, 170, 255],
        [0, 85, 255],
        [0, 0, 255],
        [85, 0, 255],
        [170, 0, 255],
        [255, 0, 255],
        [255, 0, 170],
        [255, 0, 85],
    ];
    let [l, r] = &j.side;
    let [f, left, up] = j.look;
    let face = |fwd: f64, side: f64, high: f64| {
        let part = |v: V, k: f64| figure::mul(v, k * b.head);
        figure::add(
            j.skull,
            figure::add(part(f, fwd), figure::add(part(left, side), part(up, high))),
        )
    };
    // An eye or ear is left out when the head hides it.
    let seen = |p: V| {
        let way = figure::unit(figure::sub(p, j.skull));
        (figure::dot(cam.toward(p), way) > -0.25).then_some(p)
    };
    let neck = figure::mul(figure::add(l.shoulder, r.shoulder), 0.5);
    let points = [
        seen(face(0.44, 0.0, -0.1)),
        Some(neck),
        Some(r.shoulder),
        Some(r.elbow),
        Some(r.wrist),
        Some(l.shoulder),
        Some(l.elbow),
        Some(l.wrist),
        Some(r.hip),
        Some(r.knee),
        Some(r.ankle),
        Some(l.hip),
        Some(l.knee),
        Some(l.ankle),
        seen(face(0.36, -0.16, 0.0)),
        seen(face(0.36, 0.16, 0.0)),
        seen(face(0.0, -0.41, -0.03)),
        seen(face(0.0, 0.41, -0.03)),
    ];
    let see = |p: V| {
        let q = cam.see(p);
        [q[0] as f32, q[1] as f32]
    };
    let thick = (on.w.min(on.h) as f32 / 512.0 * 4.0).max(2.0);
    for (p, c) in points.iter().zip(COLOURS) {
        if let Some(p) = p {
            canvas::dot(on, see(*p), thick, [c[0], c[1], c[2], 255]);
        }
    }
    for ([a, b], c) in LINES.iter().zip(COLOURS) {
        let (Some(a), Some(b)) = (points[a - 1], points[b - 1]) else { continue };
        let (a, b) = (see(a), see(b));
        let (mx, my) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
        let (dx, dy) = ((b[0] - a[0]) / 2.0, (b[1] - a[1]) / 2.0);
        let long = dx.hypot(dy).max(0.01);
        // A slim ellipse from one point to the other, six tenths solid.
        let ring: Vec<[f32; 2]> = (0..48)
            .map(|i| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 48.0).sin_cos();
                [mx + dx * c - dy / long * thick * s, my + dy * c + dx / long * thick * s]
            })
            .collect();
        canvas::fill(on, &ring, [c[0], c[1], c[2], 153]);
    }
}

fn floor(on: &mut Pic, kind: &str, cam: &Camera, at: f64, soft: Colour) {
    let see = |p: V| {
        let q = cam.see(p);
        [q[0] as f32, q[1] as f32]
    };
    let ahead = |p: V| cam.see(p)[2] > cam.scale * 0.3;
    match kind {
        "line" => {
            let y = cam.see([at, 0.0, 0.0])[1] as f32;
            canvas::line(on, &[[0.0, y], [on.w as f32, y]], false, 1.5, soft);
        }
        "grid" => {
            let (step, n) = (0.25, 12);
            let mut line = |a: V, b: V| {
                // In short pieces, so that none passes behind the camera.
                let q =
                    |i: i32| figure::add(a, figure::mul(figure::sub(b, a), f64::from(i) / 12.0));
                for i in 0..12 {
                    if ahead(q(i)) && ahead(q(i + 1)) {
                        canvas::line(on, &[see(q(i)), see(q(i + 1))], false, 1.2, soft);
                    }
                }
            };
            for i in -n..=n {
                let (v, e) = (f64::from(i) * step, f64::from(n) * step);
                line([v, -e, 0.0], [v, e, 0.0]);
                line([-e, v, 0.0], [e, v, 0.0]);
            }
        }
        _ => {}
    }
}

/// What was asked for, made ready.
struct Plan {
    way: Way,
    cam: Camera,
    size: [usize; 2],
    gone: Vec<f64>,
    cycle_long: f64,
    /// The body never turns its back on the picture: 1 right, -1 left.
    mirrored: bool,
}

fn plan(a: &Args, behind: Option<&Pic>) -> Result<Plan, Problem> {
    let action = a.text("action").unwrap_or("stand").to_string();
    let poses = a.texts("poses");
    let mut own = Keys::new();
    let mut last = 0f32;
    for (i, line) in poses.iter().enumerate() {
        let at = if i == 0 { 1.0 } else { last + 6.0 };
        let set = read_pose(line, at, &mut own).map_err(|m| {
            a.wrong(
                "poses",
                format!("Pose {}: {m}", i + 1),
                "Write \"frame=1 left_arm=40 knee=20\".",
            )
        })?;
        last = set.unwrap_or(at);
        if !(1.0..=240.0).contains(&last) {
            return Err(a.wrong(
                "poses",
                format!("Pose {} is at frame {last}.", i + 1),
                "Frames count from 1 to 240.",
            ));
        }
    }
    let steps = cycle(&action).is_some();
    let usual = match (steps || action == "jump", last as usize) {
        (true, _) => 24,
        (false, n) => n.max(1),
    };
    let frames = a.whole("frames", 1, 240, usual)?;
    if last as usize > frames {
        let m = format!("A pose is at frame {last}, but there are {frames} frames.");
        return Err(a.wrong("poses", m, "Give more frames or an earlier frame."));
    }
    let mut jump = Keys::new();
    if action == "jump" {
        let rest = "hip=0 knee=3 foot=0 lean=0 arm=-2 elbow=12 lift=0";
        for (at, line) in JUMP {
            let line = if line.is_empty() { rest } else { line };
            read_pose(line, at as f32, &mut jump).map_err(|m| Problem::new("bad_value", m, ""))?;
        }
    }
    let build = Build::new(
        a.text("body").unwrap_or("average"),
        a.number("heads").map(|_| a.within("heads", 2.0, 10.0, 7.4)).transpose()?,
    );
    let way = Way { action, jump, own, frames, again: steps, build };

    let size = match (a.numbers("size")[..].to_vec().as_slice(), behind) {
        ([], Some(p)) => [p.w, p.h],
        ([], None) => [1024, 1024],
        ([w, h], _) if [w, h].iter().all(|v| (64.0..=2048.0).contains(*v)) => {
            [*w as usize, *h as usize]
        }
        _ => {
            return Err(a.wrong(
                "size",
                "It must be two numbers from 64 to 2048.",
                "Write [1024, 1024].",
            ));
        }
    };
    let turn = match a.text("view").unwrap_or("side") {
        "front" => 0.0,
        "back" => 180.0,
        "three_quarter" => 40.0,
        "three_quarter_back" => 140.0,
        _ => 90.0,
    };
    let turn = a.within("turn", -360.0, 360.0, turn)?;
    let above = a.within("above", -60.0, 90.0, 0.0)?;
    let far = a.within("distance", 1.2, 100.0, 4.2)?;
    let (gone, cycle_long) = if steps { way.gone() } else { (vec![0.0; frames], 0.0) };
    let gone = if a.flag("travel") { gone } else { vec![0.0; frames] };

    let stand = a.numbers("stand");
    let stand = match stand[..] {
        [] => None,
        [x, y, tall] if tall >= 16.0 => Some([x, y, tall]),
        _ => {
            return Err(a.wrong(
                "stand",
                "It needs three numbers.",
                "Write [x, y of the ground, body height in pixels].",
            ));
        }
    };
    let horizon = a.number("horizon");
    if horizon.is_some() && above != 0.0 {
        return Err(a.wrong(
            "horizon",
            "It cannot go with `above`.",
            "Give the horizon alone: it sets how high the camera is.",
        ));
    }
    let mirrored = a.text("facing") == Some("left");
    let eye = match (horizon, stand) {
        (Some(h), Some([_, y, tall])) => ((y - h) / tall).clamp(-20.0, 40.0),
        _ => 0.62,
    };
    // First any scale; then as large and where it was asked for.
    let mut cam = Camera::new(turn, above, far, eye);
    cam.scale = 1000.0;
    if let Some([x, y, tall]) = stand {
        let (foot, head) = (cam.see([0.0; 3]), cam.see([0.0, 0.0, 1.0]));
        let shown = (foot[0] - head[0]).hypot(foot[1] - head[1]).max(1.0);
        cam.scale *= tall / if above.abs() < 60.0 { shown } else { 1000.0 };
        let foot = cam.see([0.0; 3]);
        let x = if mirrored { size[0] as f64 - x } else { x };
        cam.middle = [x - foot[0], y - foot[1]];
    } else {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (f, gone) in gone.iter().enumerate().take(frames) {
            for l in way.body(way.share(f)).1 {
                for (p, r) in [(l.a, l.ra), (l.b, l.rb)] {
                    let p = [p[0] + gone, p[1], p[2]];
                    let (q, r) = (cam.see(p), r * cam.grow(p));
                    (0..2)
                        .for_each(|k| (lo[k], hi[k]) = (lo[k].min(q[k] - r), hi[k].max(q[k] + r)));
                }
            }
        }
        let room = [0, 1].map(|k| size[k] as f64 * 0.86 / (hi[k] - lo[k]).max(1.0));
        let k = room[0].min(room[1]);
        cam.scale *= k;
        cam.middle = [0, 1].map(|i| size[i] as f64 / 2.0 - (lo[i] + hi[i]) / 2.0 * k);
        if let Some(h) = horizon {
            // Now that its size is known, the eye line says how high the eye is.
            let ground = cam.see([0.0; 3])[1];
            let eye = ((ground - h) / cam.scale).clamp(-20.0, 40.0);
            let (scale, middle) = (cam.scale, cam.middle);
            cam = Camera::new(turn, 0.0, far, eye);
            (cam.scale, cam.middle) = (scale, middle);
            cam.middle[1] += ground - cam.see([0.0; 3])[1];
        }
    }
    Ok(Plan { way, cam, size, gone, cycle_long, mirrored })
}

fn guide(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let behind = a.text("behind").map(|b| picture(&place.read(b)?)).transpose()?;
    let plan = plan(a, behind.as_ref())?;
    let Plan { way, cam, size, gone, .. } = &plan;
    let style = a.text("style").unwrap_or("mannequin");
    let dark = matches!(style, "openpose" | "depth");
    let back = match a.text("background") {
        Some(c) => hex(c).ok_or_else(|| {
            a.wrong("background", format!("{c} is no colour."), "Write it as #ececec.")
        })?,
        None if dark => [0, 0, 0, 255],
        None => [236, 236, 236, 255],
    };
    let line =
        if crate::field::bright(back) < 110.0 { [92, 95, 104, 255] } else { [186, 188, 194, 255] };
    let kind = a.text("floor").unwrap_or(if dark || behind.is_some() { "none" } else { "line" });
    let ground = {
        let mut p = behind.as_ref().map_or_else(
            || canvas::blank(size[0], size[1], back),
            |b| resized(b, [0.0, 0.0, b.w as f64, b.h as f64], size[0], size[1]),
        );
        if plan.mirrored {
            p = p.flipped(true);
        }
        floor(&mut p, kind, cam, 0.0, line);
        p
    };
    let bodies: Vec<(Joints, Vec<Limb>)> = (0..way.frames)
        .map(|f| {
            let (mut j, _) = way.body(way.share(f));
            j.each(|p| [p[0] + gone[f], p[1], p[2]]);
            let belly = way.angles(way.share(f)).whole[10];
            let limbs = j.limbs(&way.build, belly);
            (j, limbs)
        })
        .collect();
    let deep = |l: &Limb| [cam.see(l.a)[2] - l.ra * cam.scale, cam.see(l.b)[2] - l.rb * cam.scale];
    let all: Vec<f64> = bodies.iter().flat_map(|b| b.1.iter().flat_map(deep)).collect();
    let range = (
        all.iter().copied().fold(f64::MAX, f64::min),
        all.iter().copied().fold(f64::MIN, f64::max),
    );
    let mut pics = Vec::with_capacity(way.frames);
    for body in &bodies {
        let mut p = ground.clone();
        draw(&mut p, body, cam, &way.build, style, range);
        pics.push(if plan.mirrored { p.flipped(true) } else { p });
    }

    let mut out = Answer::default();
    let name = way.action.as_str();
    out.fact("frames", way.frames);
    out.fact("size", json!(size));
    let x = |v: f64| if plan.mirrored { size[0] as f64 - v } else { v };
    let foot = cam.see([0.0; 3]);
    let round = |v: f64| short(v, 1);
    out.fact("stands_at", json!([round(x(foot[0])), round(foot[1]), round(cam.scale)]));
    out.fact("stands_at_means", "x, y of the ground, body height in pixels");
    let on_ground: Vec<&str> = bodies
        .iter()
        .map(|b| {
            let feet = figure::lowest(&b.1).1.map(|z| z < 0.012);
            match feet {
                [true, true] => "both",
                [true, false] => "left",
                [false, true] => "right",
                _ => "none",
            }
        })
        .collect();
    out.fact("foot_on_the_ground", runs(&on_ground));
    if let Some(c) = cycle(name) {
        out.fact("cycle", "Frame 1 follows the last frame.");
        out.fact("seconds_for_a_cycle", c.seconds);
        out.fact("way_per_cycle_px", round(plan.cycle_long * cam.scale));
        if !a.flag("travel") {
            out.fact("tip", "It walks on the spot: move the background back by way_per_cycle_px in each cycle, or the feet slide.");
        }
    }
    let gone_out = bodies.iter().zip(1..).filter(|(b, _)| {
        b.1.iter().any(|l| {
            let q = cam.see(l.a);
            q[0] < 0.0 || q[1] < 0.0 || q[0] > size[0] as f64 || q[1] > size[1] as f64
        })
    });
    let gone_out: Vec<usize> = gone_out.map(|(_, i)| i).collect();
    if !gone_out.is_empty() {
        out.fact("leaves_the_picture_in_frames", json!(gone_out));
    }

    if let Some(folder) = a.text("folder") {
        let replace = a.flag("replace");
        let wide = way.frames.to_string().len().max(2);
        let file = |i: usize| {
            format!("{}/{name}-{:0wide$}.png", folder.trim_end_matches(['/', '\\']), i + 1)
        };
        // All names are checked before the first file is written.
        let paths = (0..way.frames)
            .map(|i| place.write(&file(i), &[".png"], replace))
            .collect::<Result<Vec<_>, _>>()?;
        let list = place.write(
            &format!("{}/poses.json", folder.trim_end_matches(['/', '\\'])),
            &[".json"],
            replace,
        )?;
        for (p, path) in pics.iter().zip(&paths) {
            store(path, &png(p)?)?;
        }
        let frames: Vec<Value> = bodies
            .iter()
            .enumerate()
            .map(|(i, (j, _))| {
                let mut points = Map::new();
                for (n, p) in j.named() {
                    let q = cam.see(p);
                    points.insert(n, json!([round(x(q[0])), round(q[1])]));
                }
                json!({ "frame": i + 1, "file": place.named(&paths[i]), "on_the_ground": on_ground[i], "joints": points })
            })
            .collect();
        let body = json!({
            "action": name, "size": size, "stands_at": [round(x(foot[0])), round(foot[1]), round(cam.scale)],
            "way_per_cycle_px": round(plan.cycle_long * cam.scale), "frames": frames,
        });
        store(&list, serde_json::to_string_pretty(&body).unwrap_or_default().as_bytes())?;
        out.fact("first", place.named(&paths[0]));
        out.fact("last", place.named(&paths[way.frames - 1]));
        out.fact("joints", place.named(&list));
        out.fact("use", "Each frame is an ordinary picture: give one at a time to your picture maker with the character's own picture. Say: keep the pose of the mannequin exactly, same place, size and angle of every arm and leg; replace only the mannequin.");
    } else if a.text("action").is_none_or(|a| a == "stand") && a.texts("poses").is_empty() {
        out.fact("angles", format!("In degrees; lift and sway in body heights: {}", all_names()));
        out.fact(
            "angles_mean",
            "hip and arm swing forward, *_out opens to the side, knee and elbow bend, *_turn turns the limb about itself, foot points the toes up (below 0 the heel comes up), lean bends the back forward, side_lean to its right, twist turns the shoulders to its left, turn the whole body, pitch tips the whole body forward, nod the head down, lift leaves the ground",
        );
    }

    // One sheet of all frames, cut to where the figure is.
    let count = pics.len();
    if count == 1 {
        let p = &pics[0];
        let long = p.w.max(p.h) as f64;
        let k = (900.0 / long).min(1.0);
        let [w, h] = [p.w, p.h].map(|v| ((v as f64 * k).round() as usize).max(1));
        out.show(
            format!("{name}, {}.", said(a)),
            resized(p, [0.0, 0.0, p.w as f64, p.h as f64], w, h),
        );
        return Ok(out);
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for l in bodies.iter().flat_map(|b| &b.1) {
        for (p, r) in [(l.a, l.ra), (l.b, l.rb)] {
            let (q, r) = (cam.see(p), r * cam.grow(p));
            let q = [x(q[0]), q[1]];
            (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(q[k] - r), hi[k].max(q[k] + r)));
        }
    }
    let room = cam.scale * 0.06;
    let area = crate::trace::cut_to(
        [lo[0] - room, lo[1] - room, hi[0] - lo[0] + room * 2.0, hi[1] - lo[1] + room * 2.0],
        *size,
    );
    // At most 48 on a sheet; more would be too small to judge.
    let every = count.div_ceil(48);
    let shown: Vec<usize> = (0..count).step_by(every).collect();
    let (aw, ah) = (area[2], area[3]);
    // The number of columns that shows them largest on a sheet of this size.
    let (sheet_w, sheet_h) = (1400.0, 1100.0);
    let fit = |c: usize| {
        let rows = shown.len().div_ceil(c) as f64;
        ((sheet_w / c as f64 - 12.0) / aw).min((sheet_h / rows - 36.0) / ah)
    };
    let columns =
        (1..=shown.len()).max_by(|a, b| fit(*a).total_cmp(&fit(*b)).then(b.cmp(a))).unwrap_or(1);
    let k = fit(columns).clamp(0.02, 1.0);
    let [w, h] = [aw, ah].map(|v| ((v * k).round() as usize).max(1));
    let tiles: Vec<(String, Pic)> = shown
        .iter()
        .map(|&i| (format!("{}  {}", i + 1, on_ground[i]), resized(&pics[i], area, w, h)))
        .collect();
    out.show(
        format!(
            "{name}, {}: {} frames. Beside each number: the foot on the ground.",
            said(a),
            shown.len()
        ),
        canvas::sheet(&tiles, columns),
    );
    Ok(out)
}

/// The view in words.
fn said(a: &Args) -> String {
    let mut out = match a.number("turn") {
        Some(t) => format!("turned {t} degrees"),
        None => a.text("view").unwrap_or("side").replace('_', " "),
    };
    if let Some(v) = a.number("above").filter(|v| *v != 0.0) {
        out.push_str(&format!(", {v} degrees from above"));
    }
    out
}

/// `left 1-12, right 13-24`.
fn runs(v: &[&str]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    for i in 1..=v.len() {
        if i == v.len() || v[i] != v[from] {
            out.push(if i - from == 1 {
                format!("{} {}", v[from], i)
            } else {
                format!("{} {}-{i}", v[from], from + 1)
            });
            from = i;
        }
    }
    out.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(action: &str, frames: usize, poses: &[&str]) -> Way {
        let mut own = Keys::new();
        for p in poses {
            read_pose(p, 1.0, &mut own).unwrap();
        }
        let build = Build::new("average", None);
        let again = cycle(action).is_some();
        Way { action: action.into(), jump: Keys::new(), own, frames, again, build }
    }

    #[test]
    fn a_walk_comes_back_and_its_halves_are_alike() {
        for action in ["walk", "run", "sneak", "heavy"] {
            let w = way(action, 24, &[]);
            let (a, b) = (w.body(0.0).0, w.body(1.0).0);
            for ((n, p), (_, q)) in a.named().iter().zip(b.named()) {
                let d = figure::sub(*p, q);
                assert!(figure::dot(d, d) < 1e-12, "{action} {n}");
            }
            for f in 0..12 {
                let (a, b) = (w.body(w.share(f)).0, w.body(w.share(f + 12)).0);
                let (l, r) = (a.side[0].knee, b.side[1].knee);
                assert!((l[0] - r[0]).abs() < 1e-3 && (l[2] - r[2]).abs() < 1e-3, "{action} {f}");
            }
            // The feet stand on the ground, never in it.
            for f in 0..240 {
                let l = w.body(f64::from(f) / 240.0).1;
                let low = figure::lowest(&l).0;
                assert!((0.0..0.04).contains(&(low + 1e-9)), "{action} {f}: {low}");
            }
        }
    }

    #[test]
    fn own_poses_replace_only_what_they_name() {
        let w =
            way("walk", 24, &["frame=1 right_arm=150 right_elbow=20", "frame=13 right_arm=120"]);
        let plain = way("walk", 24, &[]);
        for f in 0..24 {
            let (a, b) = (w.angles(w.share(f)), plain.angles(plain.share(f)));
            let arm = a.side[1][5];
            assert!((120.0..=150.0).contains(&arm), "{f}: {arm}");
            assert_eq!(a.side[0], b.side[0], "the left side walks on");
            assert_eq!(a.side[1][..5], b.side[1][..5], "so do the legs");
        }
        assert_eq!(w.angles(0.0).side[1][5], 150.0);
        assert_eq!(w.angles(0.5).side[1][5], 120.0);
        assert_eq!(w.angles(w.share(5)).side[1][8], 20.0);
        let e = read_pose("right_wing=3", 1.0, &mut Keys::new()).unwrap_err();
        assert!(e.contains("right_wing") && e.contains("elbow"), "{e}");
        assert_eq!(read_pose("frame = 5, knee: 30", 1.0, &mut Keys::new()), Ok(Some(5.0)));
    }

    #[test]
    fn the_standing_foot_does_not_slide() {
        for action in ["walk", "run", "sneak", "limp"] {
            let w = way(action, 24, &[]);
            let (gone, all) = w.gone();
            assert!((0.5..1.6).contains(&all), "{action}: {all}");
            let at: Vec<(Joints, Vec<Limb>)> = (0..24).map(|f| w.body(w.share(f))).collect();
            for f in 0..23 {
                let low = |i: usize| figure::lowest(&at[i].1).1;
                for k in 0..2 {
                    // Flat on the ground in both frames: it is the same place.
                    let flat = |i: usize| {
                        let s = at[i].0.side[k];
                        low(i)[k] < 1e-6 && (s.heel[2] - s.ball[2]).abs() < 0.012
                    };
                    if flat(f) && flat(f + 1) {
                        let x = |i: usize| at[i].0.side[k].ball[0] + gone[i];
                        assert!((x(f + 1) - x(f)).abs() < 0.006, "{action} {f} {k}");
                    }
                }
            }
        }
    }
}
