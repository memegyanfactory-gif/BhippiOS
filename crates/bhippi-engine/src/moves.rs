//! Parts of vehicles that move ("Parts that move" in
//! `docs/vehicles/CONTRACT.md`): turrets, landing gear, flaps and doors,
//! wheels that roll and steer, rotors.
//!
//! - [`Moves`] (`moves`) says where the parts should be, by their names in
//!   the model's file.
//! - [`step`] goes after the physics. In the simulation's own time, so that a
//!   replay moves the same, it takes the parts there, rolls the wheels as far
//!   as they were driven and spins what the engine drives.
//! - [`shifts`] is what comes of this and of `parts`, for each bone of the
//!   model. The renderer, sockets and the light of lamps go by it.
use std::collections::BTreeMap;
use std::sync::Arc;

use bhippi_formats::{Belt, Follow, Model, MoveKind, pose as posing};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::anim::{self, Parts, Rig, Rigs};
use crate::lamps;
use crate::render::MeshRenderer;
use crate::render::math::{self, M4, V3};
use crate::world::{Entity, Registry, SceneComponent, World};

/// Moves what the entity's model file says can move: a turret, landing gear,
/// flaps, a door. Wheels roll and steer, rotors turn. Only the picture
/// moves; colliders stay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Moves {
    /// Where parts should be, by name: "Turret", or as the node in the file
    /// is called. A name without its `_l` or `_r` is both of a pair, "gear"
    /// is all whose name begins with it. Degrees for what turns, metres for
    /// what slides, 0 to 1 for the speed of what spins or runs; each stops at its
    /// ends. What is not named stands as the file has it.
    pub to: BTreeMap<String, f32>,
    /// Seconds in which a part gets there; 0 is at once.
    pub over: f32,
    /// Degrees by which the front wheels, a fork or a rudder, whatever
    /// steers, are turned; left is +.
    pub steer: f32,
    /// How fast the engine turns rotors and propellers, 0 to 1. `engine` in
    /// `lamps` does the same.
    pub engine: f32,
    /// Wheels roll and tracks run by themselves, as far as they are driven.
    pub auto: bool,
}

impl Default for Moves {
    fn default() -> Self {
        Self { to: BTreeMap::new(), over: 0.0, steer: 0.0, engine: 0.0, auto: true }
    }
}

impl SceneComponent for Moves {
    fn check(&self) -> Result<(), String> {
        let limits = [
            ("over", self.over, 0.0, 600.0),
            ("steer", self.steer, -90.0, 90.0),
            ("engine", self.engine, 0.0, 1.0),
        ];
        for (name, v, least, most) in limits {
            if !(least..=most).contains(&v) {
                return Err(format!("{name} must be {least} to {most}"));
            }
        }
        match self.to.iter().find(|(_, v)| !v.is_finite()) {
            Some((name, _)) => Err(format!("\"{name}\" must be a number")),
            None => Ok(()),
        }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register::<Moves>("moves");
}

/// How far the front wheels of a car can be turned, in degrees.
const LOCK: f32 = 45.0;
/// Turns a second of a car's wheel that is told to spin at full speed.
const SPINS: f32 = 8.0;
/// Seconds in which a rotor gets most of the way to a new speed.
const SPOOL: f32 = 1.0;

/// A part of a model that can move.
#[derive(Clone, Debug)]
pub struct Mover {
    bone: usize,
    /// The bones it hangs on.
    above: Vec<usize>,
    kind: MoveKind,
    axis: V3,
    /// Of a spin: turns a second at rest and at full speed. Else the lower
    /// end first.
    ends: [f32; 2],
    /// What to call it, and both of a pair.
    label: String,
    /// The names it goes by: its own ones, that of its node first, and those
    /// of both of a pair.
    own: Vec<String>,
    pair: Vec<String>,
    by: By,
    /// It goes by where another one of them is, and nobody names it.
    lead: Option<(usize, Follow)>,
    /// It goes the other way than the first that is called so, as the stay of
    /// a leg does.
    against: bool,
}

/// What moves a part that nobody names.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Nothing,
    /// The steering, the `way` its axis says (1 or -1). The wheels of a car
    /// stand `side` metres left of its middle and `base` metres before the
    /// axle they turn about, so the inner one turns further; 0 for all else.
    Steering {
        side: f32,
        base: f32,
        way: f32,
    },
    Road(Wheel),
    Engine,
    /// A wheel inside a belt goes with that: which of the parts it is, and
    /// how many times the wheel turns while it goes round once.
    Belt {
        of: usize,
        turns: f32,
    },
}

/// What a wheel, or a belt, needs to roll, in the model's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wheel {
    radius: f32,
    hub: V3,
    ahead: V3,
    /// Turns a second it never goes beyond.
    most: f32,
}

/// Whether one of the words of a node's name says so: "gear_nose_wheel_l".
fn says(name: &str, word: impl Fn(&str) -> bool) -> bool {
    name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphabetic()).any(word)
}

/// Whether a node is a wheel by its name, and not the one to steer with.
pub fn is_wheel(name: &str) -> bool {
    says(name, |w| w.starts_with("wheel")) && !says(name, |w| w.starts_with("steer"))
}

/// The place of a car's wheel or hub, by its name: "fl" of "wheel_fl", "r2r"
/// of "hub_r2r", "f" of a bike's "wheel_f".
fn corner(name: &str) -> Option<&str> {
    let at = name.strip_prefix("wheel_").or_else(|| name.strip_prefix("hub_"))?;
    let side = at.strip_prefix(['f', 'm', 'r'])?.trim_start_matches(|c: char| c.is_ascii_digit());
    matches!(side, "" | "l" | "r").then_some(at)
}

/// The name of both of a pair, or of three guns side by side, or the name
/// itself.
fn paired(name: &str) -> &str {
    let ends = ["_l", "_r", "_m", " left", " right", " middle"];
    ends.iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name)
}

/// Every part of a model that can move: those the file tells of, and the
/// wheels of a car, which go by their names.
pub(crate) fn movers(model: &Model) -> Vec<Mover> {
    let rest = posing::bone_worlds(model, None, 0.0);
    let name = |bone: usize| model.bones[bone].name.as_str();
    let above = |bone: usize| {
        let up = move |b: &usize| model.bones[*b].parent.filter(|p| p < b);
        std::iter::successors(Some(bone), up)
    };
    // Of a belt it is known how far it goes, for a wheel what it rolls on.
    let road = |bone: usize, axis: V3, most: f32, round: Option<f32>| {
        let m = &rest[bone];
        let hub = [m[3][0], m[3][1], m[3][2]];
        let axle = math::normalize(math::sub(math::point(m, axis), hub));
        // As far as its meshes reach from the axle.
        let far = || {
            (model.meshes.iter())
                .filter(|mesh| mesh.node.is_some_and(|n| above(n).any(|b| b == bone)))
                .flat_map(|mesh| &mesh.positions)
                .map(|p| math::cross(math::sub(*p, hub), axle))
                .map(|v| math::dot(v, v))
                .fold(0.0, f32::max)
                .sqrt()
        };
        let radius = round.map_or_else(far, |round| round / std::f32::consts::TAU);
        By::Road(Wheel { radius, hub, ahead: math::cross(axle, [0.0, 1.0, 0.0]), most })
    };
    let belt = |bone: usize| model.belts.iter().find(|b| b.node == bone);
    let mut out: Vec<Mover> = Vec::new();
    for m in model.moves.iter().filter(|m| m.node < rest.len()) {
        let node = name(m.node);
        let spins = m.kind.endless();
        // Of a belt metres a second, here as well how often round.
        let length = belt(m.node).filter(|_| m.kind == MoveKind::Run).map(|b| b.length);
        let [a, b] = m.range.map(|v| v / length.unwrap_or(1.0));
        let by = if length.is_some() {
            // What lies on the ground never slips, however fast it is driven.
            road(m.node, m.axis, f32::INFINITY, length)
        } else if spins && is_wheel(node) {
            road(m.node, m.axis, a.abs().max(b.abs()), None)
        } else if spins
            && says(node, |w| w.starts_with("rotor") || w.starts_with("prop") || w == "fan")
        {
            By::Engine
        } else if !spins && says(node, |w| w.starts_with("steer") || w.starts_with("rudder")) {
            // The blade of a rudder is behind its hinge: it goes to the left
            // by turning to the right.
            let way = if says(node, |w| w.starts_with("rudder")) { -1.0 } else { 1.0 };
            By::Steering { side: 0.0, base: 0.0, way }
        } else {
            By::Nothing
        };
        out.push(Mover {
            bone: m.node,
            above: above(m.node).skip(1).collect(),
            kind: m.kind,
            axis: m.axis,
            ends: if spins { [a, b] } else { [a.min(b), a.max(b)] },
            label: paired(&m.name).to_string(),
            own: vec![node.to_string(), m.name.clone()],
            pair: vec![paired(node).to_string(), paired(&m.name).to_string()],
            by,
            lead: None,
            against: false,
        });
    }
    for f in &model.follows {
        let find = |bone: usize| out.iter().position(|m| m.bone == bone && m.lead.is_none());
        let (Some(i), Some(lead)) = (find(f.node), find(f.lead)) else { continue };
        let (own, pair, by) = (Vec::new(), Vec::new(), By::Nothing);
        out[i] = Mover { own, pair, by, lead: Some((lead, f.clone())), ..out[i].clone() };
    }
    for m in &model.moves {
        let Some((bone, around)) = m.belt else { continue };
        let find = |bone: usize| out.iter().position(|m| m.bone == bone && m.kind.endless());
        if let (Some(i), Some(of), Some(belt)) = (find(m.node), find(bone), belt(bone)) {
            // It has no name of its own: nobody turns it but the belt.
            let by = By::Belt { of, turns: belt.length / around };
            out[i] = Mover { own: Vec::new(), pair: Vec::new(), by, ..out[i].clone() };
        }
    }
    let firsts: Vec<f32> = (out.iter())
        .map(|m| out.iter().find(|o| o.label == m.label).map_or(0.0, Mover::far))
        .collect();
    for (m, first) in out.iter_mut().zip(firsts) {
        m.against = first * m.far() < 0.0;
    }
    // Cars: wheels roll about X, and the front ones and their hubs steer.
    let told = |bone: usize| model.moves.iter().any(|m| m.node == bone);
    let car = |bone: &usize| corner(name(*bone)).is_some() && !told(*bone);
    let front = |bone: usize| corner(name(bone)).is_some_and(|at| at.starts_with('f'));
    let along = |front_ones: bool| {
        let z: Vec<f32> = (0..rest.len())
            .filter(|b| car(b) && front(*b) == front_ones)
            .map(|b| rest[b][3][2])
            .collect();
        (!z.is_empty()).then(|| z.iter().sum::<f32>() / z.len() as f32)
    };
    let base = along(true).zip(along(false)).map_or(0.0, |(f, r)| (f - r).abs());
    let steered = |bone: usize| above(bone).any(|b| says(name(b), |w| w.starts_with("steer")));
    for bone in (0..rest.len()).filter(car) {
        let part = |kind, axis, ends, by| {
            let (node, wheel) = (name(bone), matches!(by, By::Road(_)));
            // What steers goes by the steering alone.
            let called = |names: &[&str]| -> Vec<String> {
                names.iter().filter(|_| wheel).map(|n| n.to_string()).collect()
            };
            let two = corner(node).is_some_and(|at| at.len() > 1 && at.ends_with(['l', 'r']));
            let pair = if two { &node[..node.len() - 1] } else { node };
            let (own, pair) = (called(&[node]), called(&[pair]));
            let above = above(bone).skip(1).collect();
            let (label, lead) = (node.to_string(), None);
            Mover { bone, above, kind, axis, ends, label, own, pair, by, lead, against: false }
        };
        if front(bone) && !steered(bone) {
            let by = By::Steering { side: rest[bone][3][0], base, way: 1.0 };
            out.push(part(MoveKind::Turn, [0.0, 1.0, 0.0], [-LOCK, LOCK], by));
        }
        if is_wheel(name(bone)) {
            let axle = [1.0, 0.0, 0.0];
            let by = road(bone, axle, f32::INFINITY, None);
            out.push(part(MoveKind::Spin, axle, [0.0, SPINS], by));
        }
    }
    out
}

impl Mover {
    pub(crate) fn bone(&self) -> usize {
        self.bone
    }

    /// A door, a drawer, a hatch: somebody opens it and it stays so.
    pub(crate) fn opens(&self) -> bool {
        let [lo, hi] = self.ends;
        let named = !self.own.is_empty() && self.by == By::Nothing && self.lead.is_none();
        named && !self.kind.endless() && !self.round() && lo < hi
    }

    /// Every name it can be called by.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.own.iter().chain(&self.pair).map(String::as_str)
    }

    pub(crate) fn label(&self) -> Option<&str> {
        (!self.own.is_empty()).then_some(self.label.as_str())
    }

    /// How well a name fits it: 3 for its own, 2 for that of a pair, 1 for
    /// "gear" of all whose name begins so, 0 not at all.
    fn fit(&self, name: &str) -> u8 {
        let is = |n: &String| n.eq_ignore_ascii_case(name);
        if self.own.iter().any(is) {
            3
        } else if self.pair.iter().any(is) {
            2
        } else {
            let group = !self.kind.endless() && self.own.iter().any(|n| begins(n, name));
            u8::from(group)
        }
    }

    /// Its other end, when it stands at one of them.
    fn far(&self) -> f32 {
        let [a, b] = self.ends;
        if !self.kind.endless() && a * b == 0.0 { a + b } else { 0.0 }
    }

    pub(crate) fn answers(&self, name: &str) -> bool {
        self.fit(name) > 0
    }

    /// A whole circle: it goes the short way round, on and on.
    fn round(&self) -> bool {
        self.kind == MoveKind::Turn && self.ends[1] - self.ends[0] >= 359.9
    }

    /// What it can do of what it is told.
    fn within(&self, v: f32) -> f32 {
        let [lo, hi] = self.ends;
        match self.kind {
            MoveKind::Spin | MoveKind::Run => v.clamp(0.0, 1.0),
            _ if lo == hi => v,
            _ if self.round() => lo + (v - lo).rem_euclid(360.0),
            _ => v.clamp(lo, hi),
        }
    }

    /// The same of what `said` found for it.
    fn told(&self, against: bool, v: f32) -> f32 {
        self.within(if against { -v } else { v })
    }

    /// Where the steering puts it.
    fn steered(&self, degrees: f32) -> f32 {
        let By::Steering { side, base, way } = self.by else { return self.within(degrees) };
        let v = self.within(degrees * way);
        let slope = v.to_radians().tan();
        if base <= 0.0 || slope.abs() < 1e-4 {
            return v;
        }
        // All wheels turn about one point, abeam of the rear axle.
        (base / (base / slope - side)).atan().to_degrees()
    }

    /// Turns a second at a speed from 0 to 1.
    fn turns(&self, speed: f32) -> f32 {
        self.ends[0] + (self.ends[1] - self.ends[0]) * speed
    }

    /// On a whole circle the same place by the shorter way from `now`.
    fn nearest(&self, now: f32, to: f32) -> f32 {
        if self.round() { to + 360.0 * ((now - to) / 360.0).round() } else { to }
    }

    /// What it does to its node, in the node's own coordinates.
    fn matrix(&self, at: &At) -> Option<M4> {
        let angle = match self.kind {
            MoveKind::Slide => {
                let by = math::scale(self.axis, at.now);
                return (at.now != 0.0).then(|| posing::trs(by, [0.0, 0.0, 0.0, 1.0], [1.0; 3]));
            }
            MoveKind::Turn => at.now.to_radians(),
            MoveKind::Spin => at.round * std::f32::consts::TAU,
            // Its links move, each its own way (`run`).
            MoveKind::Run => return None,
        };
        let (sin, cos) = (angle / 2.0).sin_cos();
        let [x, y, z] = math::scale(self.axis, sin);
        (angle != 0.0).then(|| posing::trs([0.0; 3], [x, y, z, cos], [1.0; 3]))
    }
}

/// What takes the link `k` of a belt from where it hangs to where it is once
/// the belt has gone `gone` of its way round, in the link's own coordinates.
fn run(belt: &Belt, k: usize, gone: f32) -> M4 {
    let ([y, z, rest], [to_y, to_z, now]) = (belt.at(k, 0.0), belt.at(k, gone));
    let (s, c) = rest.to_radians().sin_cos();
    let (up, on) = (to_y - y, to_z - z);
    let (sin, cos) = ((now - rest).to_radians() / 2.0).sin_cos();
    posing::trs([0.0, up * c + on * s, on * c - up * s], [sin, 0.0, 0.0, cos], [1.0; 3])
}

/// What `all` says of each part, by the name that fits it best, and whether
/// the part goes against it. A name is for all that are called so; what goes
/// the other way than the first of them turns its sign, so that a leg and its
/// stay fold together. Where there are none it is for those whose names begin
/// with it, without what they carry themselves: "gear" folds the legs and
/// leaves the doors on them alone.
fn said<'a, T>(movers: &[Mover], all: &'a BTreeMap<String, T>) -> Vec<Option<(bool, &'a T)>> {
    let mut out = vec![(0, None); movers.len()];
    for (name, what) in all {
        let fits: Vec<u8> = movers.iter().map(|m| m.fit(name)).collect();
        let named = fits.iter().any(|fit| *fit > 1);
        let carried = |m: &Mover| {
            let mut group = movers.iter().zip(&fits).filter(|(_, fit)| **fit > 0);
            group.any(|(other, _)| m.above.contains(&other.bone))
        };
        for ((m, &fit), best) in movers.iter().zip(&fits).zip(&mut out) {
            if fit > best.0 && (fit > 1 || !named && !carried(m)) {
                let itself = m.own.first().is_some_and(|n| n.eq_ignore_ascii_case(name));
                *best = (fit, Some((m.against && !itself, what)));
            }
        }
    }
    out.into_iter().map(|(_, what)| what).collect()
}

/// "gear_nose" begins with "gear", "gearbox" does not.
fn begins(name: &str, with: &str) -> bool {
    name.get(..with.len()).is_some_and(|n| n.eq_ignore_ascii_case(with))
        && name[with.len()..].starts_with(|c: char| !c.is_ascii_alphanumeric())
}

/// Where a part is, on its way to where it should be. It sets off as fast as
/// it was going and comes to rest there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct At {
    /// Degrees or metres; of what spins or runs, its speed from 0 to 1.
    now: f32,
    /// By how much that changes a second.
    pace: f32,
    to: f32,
    /// Where and with which pace the way began, and the seconds gone of all.
    from: [f32; 2],
    gone: [f32; 2],
    /// Of what spins or runs: how far round it is, 0 to 1.
    round: f32,
    /// Where the hub of a wheel was a step ago.
    stood: Option<V3>,
}

impl At {
    fn rest(now: f32) -> Self {
        Self { now, to: now, ..Self::default() }
    }

    /// One step nearer to `to`, which is `over` seconds away when it is new.
    fn go(&mut self, to: f32, over: f32, dt: f32) {
        if to != self.to {
            (self.to, self.from, self.gone) = (to, [self.now, self.pace], [0.0, over]);
        }
        if self.now == self.to {
            self.pace = 0.0;
            return;
        }
        self.gone[0] += dt;
        let [gone, over] = self.gone;
        if gone >= over - 1e-4 {
            (self.now, self.pace) = (self.to, 0.0);
            return;
        }
        let (s, [from, pace]) = (gone / over, self.from);
        let left = (1.0 - s) * (1.0 - s);
        let now = from + (to - from) * s * s * (3.0 - 2.0 * s) + pace * over * s * left;
        (self.pace, self.now) = ((now - self.now) / dt, now);
    }

    /// One step nearer to the speed of the engine: a rotor is heavy.
    fn follow(&mut self, speed: f32, dt: f32) {
        let left = speed - self.now;
        let by = if left.abs() < 1e-3 { left } else { left * (1.0 - (-dt / SPOOL).exp()) };
        *self = Self { round: self.round, ..Self::rest(self.now + by) };
    }
}

impl Wheel {
    /// How far round it goes on its way from `last` to here, with the thing
    /// it is on at `m` and turned by so many degrees.
    fn rolls(&self, m: &M4, last: Option<V3>, turned: f32, dt: f32) -> f32 {
        let way = |v: V3| math::sub(math::point(m, v), math::point(m, [0.0; 3]));
        let gone = last.map_or([0.0; 3], |last| math::sub(math::point(m, self.hub), last));
        let round = self.radius * std::f32::consts::TAU * length(way([0.0, 1.0, 0.0]));
        // What went further than that was put there, not driven.
        if round <= 0.0 || length(gone) > 120.0 * dt {
            return 0.0;
        }
        let ((sin, cos), [x, y, z]) = (turned.to_radians().sin_cos(), self.ahead);
        let ahead = math::normalize(way([cos * x + sin * z, y, cos * z - sin * x]));
        (math::dot(gone, ahead) / round).clamp(-self.most * dt, self.most * dt)
    }
}

fn length(v: V3) -> f32 {
    math::dot(v, v).sqrt()
}

/// A way a script asked for: its seconds, and where the part was told to be
/// before.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    over: f32,
    before: Option<f32>,
}

/// Where all parts of a thing are. Never saved.
#[derive(Clone, Default)]
struct Running {
    /// What the parts belong to; none before the first step.
    rig: Option<Arc<Rig>>,
    at: Vec<At>,
    asked: BTreeMap<String, Asked>,
}

impl Running {
    fn is_of(&self, rig: &Arc<Rig>) -> bool {
        self.rig.as_ref().is_some_and(|r| Arc::ptr_eq(r, rig))
    }
}

/// The parts of `rig` where a scene has them, before any time passes.
fn standing(rig: &Rig, moves: &Moves) -> Vec<At> {
    let at = |(m, told): (&Mover, Option<(bool, &f32)>)| {
        At::rest(told.map_or_else(
            || match m.by {
                By::Steering { .. } => m.steered(moves.steer),
                By::Engine => moves.engine,
                _ => 0.0,
            },
            |(against, v)| m.told(against, *v),
        ))
    };
    let mut all = rig.movers.iter().zip(said(&rig.movers, &moves.to)).map(at).collect::<Vec<_>>();
    led(&rig.movers, &mut all);
    all
}

/// Puts what goes by another part where that has it.
fn led(movers: &[Mover], at: &mut [At]) {
    for (i, m) in movers.iter().enumerate() {
        if let Some((lead, by)) = &m.lead {
            at[i] = At::rest(by.at(movers[*lead].within(at[*lead].now)));
        }
    }
}

/// Turns what points at another part to where that is now.
fn point(rig: &Rig, moved: &mut [Option<M4>]) {
    let worlds = |by: &[Option<M4>]| {
        let mut all: Vec<M4> = Vec::with_capacity(rig.bones.len());
        for (i, b) in rig.bones.iter().enumerate() {
            let own = by.get(i).copied().flatten().map_or(b.rest, |by| math::mul(&b.rest, &by));
            let up = b.parent.filter(|p| *p < i);
            all.push(up.map_or(own, |p| math::mul(&all[p], &own)));
        }
        all
    };
    let (rest, now) = (worlds(&[]), worlds(moved));
    for a in &rig.aims {
        if moved[a.node].is_some() {
            continue;
        }
        let seen = |all: &[M4]| {
            math::normalize(math::point(&math::invert(&all[a.node]), math::point(&all[a.to], a.at)))
        };
        let (from, to) = (seen(&rest), seen(&now));
        let axis = math::cross(from, to);
        let sin = length(axis);
        if sin > 1e-6 {
            let (s, c) = (sin.atan2(math::dot(from, to)) / 2.0).sin_cos();
            let [x, y, z] = math::scale(axis, s / sin);
            moved[a.node] = Some(posing::trs([0.0; 3], [x, y, z, c], [1.0; 3]));
        }
    }
}

/// One step of the game, after everything has moved; without any time, just
/// what there is that can move, for scripts to know. Names that a model does
/// not have are told in `rigs`.
pub fn step(world: &mut World, rigs: &mut Rigs, dt: f32) {
    let all: Vec<(Entity, Moves)> = world.query::<Moves>().map(|(e, m)| (e, m.clone())).collect();
    for (e, moves) in all {
        let file = world.get::<MeshRenderer>(e).and_then(|m| m.model.clone());
        let Some(rig) = file.and_then(|f| rigs.get(&f)) else { continue };
        if let Err(problem) = rig.check_moves(&moves) {
            rigs.refuse(world.name_of(e), &problem);
        }
        let old = world.get::<Running>(e);
        let mut now = old.cloned().unwrap_or_default();
        let asked = std::mem::take(&mut now.asked);
        let ways = said(&rig.movers, &asked);
        if !now.is_of(&rig) {
            now.at = standing(&rig, &moves);
            for ((m, way), at) in rig.movers.iter().zip(&ways).zip(&mut now.at) {
                if let Some((against, way)) = way {
                    *at = At::rest(way.before.map_or(0.0, |v| m.told(*against, v)));
                }
            }
            now.rig = Some(rig.clone());
        }
        let m = world.world_matrix(e);
        if dt <= 0.0 {
            for (mover, at) in rig.movers.iter().zip(&mut now.at) {
                if let By::Road(wheel) = mover.by {
                    at.stood = Some(math::point(&m, wheel.hub));
                }
            }
            world.insert(e, now);
            continue;
        }
        let engine = lamps::now(world, e).map_or(0.0, |l| l.lamps.engine).max(moves.engine);
        // How far the wheel that comes next is turned by the steering.
        let mut steered = (usize::MAX, 0.0);
        let to = said(&rig.movers, &moves.to).into_iter().zip(ways);
        // How far round each part went.
        let mut went = vec![0.0; rig.movers.len()];
        for (((mover, at), went), (told, way)) in
            rig.movers.iter().zip(&mut now.at).zip(&mut went).zip(to)
        {
            if mover.lead.is_some() {
                continue;
            }
            let told = told.map(|(against, v)| mover.told(against, *v));
            let way = way.map(|(_, way)| way);
            match mover.by {
                By::Steering { .. } if told.is_none() => at.go(mover.steered(moves.steer), 0.0, dt),
                By::Engine if told.is_none() => at.follow(engine, dt),
                _ => {
                    let to = mover.nearest(at.now, told.unwrap_or(0.0));
                    match way {
                        // Also when it is on a slower way there already.
                        Some(way) if way.over <= 0.0 => *at = At { now: to, pace: 0.0, to, ..*at },
                        way => at.go(to, way.map_or(moves.over, |w| w.over), dt),
                    }
                }
            }
            if let By::Steering { .. } = mover.by {
                steered = (mover.bone, at.now);
            }
            let mut turns = mover.turns(at.now) * dt;
            if let By::Road(wheel) = mover.by {
                let turned = if steered.0 == mover.bone { steered.1 } else { 0.0 };
                let last = at.stood.replace(math::point(&m, wheel.hub));
                if told.is_none() {
                    turns = if moves.auto { wheel.rolls(&m, last, turned, dt) } else { 0.0 };
                }
            }
            *went = turns;
        }
        for (i, mover) in rig.movers.iter().enumerate().filter(|(_, m)| m.kind.endless()) {
            let turns = match mover.by {
                By::Belt { of, turns } => went[of] * turns,
                _ => went[i],
            };
            now.at[i].round = (now.at[i].round + turns).rem_euclid(1.0);
        }
        led(&rig.movers, &mut now.at);
        // Nothing is written while nothing moves.
        if !old.is_some_and(|o| o.is_of(&rig) && o.at == now.at && o.asked.is_empty()) {
            world.insert(e, now);
        }
    }
}

/// The rig that the parts of an entity move by while a game runs.
pub(crate) fn rig_of(world: &World, e: Entity) -> Option<&Arc<Rig>> {
    world.get::<Running>(e)?.rig.as_ref()
}

/// How far each bone of an entity's model is from where it hangs, in its own
/// coordinates: by `moves`, and by `parts`, which has the last word on the
/// bones it names. Empty when nothing is moved.
pub fn shifts(world: &World, e: Entity, rig: &Rig) -> Vec<Option<M4>> {
    let (moves, parts) = (world.get::<Moves>(e), world.get::<Parts>(e));
    if moves.is_none() && parts.is_none() {
        return Vec::new();
    }
    let placed = |bone: usize| parts.and_then(|p| p.moved.get(&rig.bones[bone].name));
    let mut out: Vec<Option<M4>> =
        (0..rig.bones.len()).map(|b| placed(b).map(|t| t.matrix())).collect();
    if let Some(moves) = moves {
        // Where no time passes, as in the editor, it stands as it was told.
        let running = world.get::<Running>(e).filter(|r| r.at.len() == rig.movers.len());
        let still = running.map_or_else(|| standing(rig, moves), |_| Vec::new());
        let at = running.map_or(&still, |r| &r.at);
        for belt in &rig.belts {
            let of = rig.movers.iter().zip(at).find(|(m, _)| m.bone == belt.node);
            let gone = of.map_or(0.0, |(_, at)| at.round);
            for (k, link) in belt.links.iter().enumerate().filter(|_| gone != 0.0) {
                out[*link] = out[*link].or_else(|| Some(run(belt, k, gone)));
            }
        }
        for (mover, at) in rig.movers.iter().zip(at).filter(|(m, _)| placed(m.bone).is_none()) {
            if let Some(by) = mover.matrix(at) {
                let before = out[mover.bone];
                out[mover.bone] = Some(before.map_or(by, |b| math::mul(&b, &by)));
            }
        }
    }
    if out.iter().all(Option::is_none) {
        return Vec::new();
    }
    if !rig.aims.is_empty() {
        point(rig, &mut out);
    }
    out
}

/// What scripts read: the component, and of each part where it is at this
/// moment and the ends it moves between. Parts that share a name are there by
/// the names of their nodes as well.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Now {
    #[serde(flatten)]
    pub moves: Moves,
    pub now: BTreeMap<String, f32>,
    pub ends: BTreeMap<String, [f32; 2]>,
}

pub fn now(world: &World, e: Entity) -> Option<Now> {
    let moves = world.get::<Moves>(e)?.clone();
    let mut out = Now { moves, now: BTreeMap::new(), ends: BTreeMap::new() };
    let running = world.get::<Running>(e);
    let Some((rig, all)) = running.and_then(|r| Some((r.rig.as_ref()?, &r.at))) else {
        return Some(out);
    };
    let labels = |m: &Mover| rig.movers.iter().filter(|o| o.label() == m.label()).count();
    for (mover, at) in rig.movers.iter().zip(all) {
        let Some(label) = mover.label() else { continue };
        let ends = if mover.kind.endless() { [0.0, 1.0] } else { mover.ends };
        for name in
            [Some(label), mover.own.first().map(String::as_str).filter(|_| labels(mover) > 1)]
        {
            let Some(name) = name.filter(|n| !out.now.contains_key(*n)) else { continue };
            out.now.insert(name.to_string(), mover.within(at.now));
            out.ends.insert(name.to_string(), ends);
        }
    }
    Some(out)
}

/// What opens there: the part on a bone, or the nearest one it hangs on. Its
/// own name, what it is called, where it is and its ends.
pub(crate) fn part(
    world: &World,
    e: Entity,
    bone: usize,
) -> Option<(String, String, f32, [f32; 2])> {
    let running = world.get::<Running>(e)?;
    let rig = running.rig.as_ref()?;
    let mut at = Some(bone);
    while let Some(b) = at {
        let of = rig.movers.iter().zip(&running.at).find(|(m, _)| m.bone == b && m.opens());
        if let Some((mover, now)) = of {
            let name = rig.bones[b].name.clone();
            return Some((name, mover.label.clone(), mover.within(now.now), mover.ends));
        }
        at = rig.bones[b].parent.filter(|p| *p < b);
    }
    None
}

/// The bones of all parts of an entity that one could open.
pub(crate) fn openings(world: &World, e: Entity) -> Vec<usize> {
    let rig = world.get::<Running>(e).and_then(|r| r.rig.as_ref());
    let movers = rig.map(|r| r.movers.iter()).into_iter().flatten();
    movers.filter(|m| m.opens()).map(|m| m.bone).collect()
}

/// The rig of an entity whose parts move.
pub(crate) fn rig(world: &World, e: Entity) -> Option<Arc<Rig>> {
    world.get::<Running>(e)?.rig.clone()
}

/// Tells a part where to be, `over` so many seconds, or with no place lets go
/// of it. False when the entity has no `moves`.
pub fn set(
    world: &mut World,
    e: Entity,
    part: &str,
    to: Option<f32>,
    over: Option<f32>,
) -> Result<bool, String> {
    let Some(old) = world.get::<Moves>(e) else { return Ok(false) };
    let running = world.get::<Running>(e);
    if let Some(rig) = running.and_then(|r| r.rig.as_ref()) {
        rig.check_mover(part).map_err(|p| anim::told(&p))?;
    }
    let mut new = old.clone();
    let known = new.to.keys().find(|k| k.eq_ignore_ascii_case(part)).cloned();
    let name = known.unwrap_or_else(|| part.to_string());
    let before = match to {
        Some(v) => new.to.insert(name.clone(), v),
        None => new.to.remove(&name),
    };
    let over = over.unwrap_or(old.over);
    Moves { over, ..new.clone() }.check()?;
    let mut running = running.cloned().unwrap_or_default();
    running.asked.insert(name, Asked { over, before });
    world.insert(e, running);
    if world.get::<Moves>(e) != Some(&new) {
        world.insert(e, new);
    }
    Ok(true)
}

/// Changes the rest of it; false when the entity has no `moves`.
pub fn change(world: &mut World, e: Entity, with: impl FnOnce(&mut Moves)) -> Result<bool, String> {
    let Some(old) = world.get::<Moves>(e) else { return Ok(false) };
    let mut new = old.clone();
    with(&mut new);
    new.check()?;
    if new != *old {
        world.insert(e, new);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Transform;
    use bhippi_formats::{Bone, Mesh, Move, Viewpoint};

    const DT: f32 = 1.0 / 60.0;

    /// Bones with a place on their parent, and what the file says of some.
    type Nodes<'a> = &'a [(&'a str, Option<usize>, V3)];
    type Moving<'a> = &'a [(usize, MoveKind, V3, [f32; 2], &'a str)];

    fn model(nodes: Nodes, moving: Moving) -> Model {
        let bone = |(name, parent, at): &(&str, Option<usize>, V3)| Bone {
            name: name.to_string(),
            parent: *parent,
            rest: posing::trs(*at, [0.0, 0.0, 0.0, 1.0], [1.0; 3]),
            inherit: true,
            joint: false,
        };
        let motion = |(node, kind, axis, range, name): &(usize, MoveKind, V3, [f32; 2], &str)| {
            let name = name.to_string();
            Move { node: *node, kind: *kind, axis: *axis, range: *range, name, belt: None }
        };
        Model {
            bones: nodes.iter().map(bone).collect(),
            moves: moving.iter().map(motion).collect(),
            ..Model::default()
        }
    }

    const X: V3 = [1.0, 0.0, 0.0];
    const Y: V3 = [0.0, 1.0, 0.0];

    /// An aeroplane with a gun, so that there is some of everything.
    fn plane() -> Model {
        model(
            &[
                ("body", None, [0.0; 3]),
                ("turret", Some(0), [0.0, 2.0, 0.0]),
                ("turret_barrel", Some(1), [0.0, 0.0, 1.0]),
                ("flap_l", Some(0), [2.0, 1.0, 0.0]),
                ("flap_r", Some(0), [-2.0, 1.0, 0.0]),
                ("gear_nose", Some(0), [0.0, 0.0, 3.0]),
                ("gear_main_l", Some(0), [1.0, 0.0, 0.0]),
                ("gear_nose_wheel", Some(5), [0.0, -1.0, 0.0]),
                ("prop", Some(0), [0.0, 1.0, 4.0]),
                ("rudder", Some(0), [0.0, 2.0, -3.0]),
            ],
            &[
                (1, MoveKind::Turn, Y, [-180.0, 180.0], "Turret"),
                (2, MoveKind::Slide, [0.0, 0.0, -1.0], [0.0, 0.3], "Barrel"),
                (3, MoveKind::Turn, X, [0.0, 40.0], "Flaps left"),
                (4, MoveKind::Turn, X, [0.0, 40.0], "Flaps right"),
                (5, MoveKind::Turn, X, [90.0, 0.0], "Nose gear"),
                (6, MoveKind::Turn, X, [0.0, 80.0], "Main gear"),
                (7, MoveKind::Spin, X, [0.0, 3.0], "Wheels"),
                (8, MoveKind::Spin, [0.0, 0.0, 1.0], [0.0, 8.0], "Propeller"),
                (9, MoveKind::Turn, Y, [-30.0, 30.0], "Rudder"),
            ],
        )
    }

    /// A car as every file has it: nothing said, all by name.
    fn car() -> Model {
        let (f, r) = (1.5, -1.5);
        let mut m = model(
            &[
                ("body", None, [0.0; 3]),
                ("wheel_fl", None, [0.8, 0.3, f]),
                ("wheel_fr", None, [-0.8, 0.3, f]),
                ("hub_fl", None, [0.8, 0.3, f]),
                ("wheel_rl", None, [0.8, 0.3, r]),
                ("wheel_rr", None, [-0.8, 0.3, r]),
                ("hub_rl", None, [0.8, 0.3, r]),
            ],
            &[],
        );
        m.meshes = [(1, 0.8, f), (2, -0.8, f), (4, 0.8, r), (5, -0.8, r)]
            .map(|(node, x, z)| Mesh {
                positions: vec![[x, 0.0, z], [x + 0.1, 0.6, z], [x, 0.3, z + 0.3]],
                node: Some(node),
                ..Mesh::default()
            })
            .into();
        m
    }

    /// A thing with a model that only exists in the cache of rigs.
    fn put(model: &Model, moves: Moves) -> (World, Rigs, Entity) {
        let mut w = World::new();
        let e = w.spawn();
        w.insert(e, Transform::default());
        w.insert(e, MeshRenderer { model: Some("it.glb".into()), ..Default::default() });
        w.insert(e, moves);
        let mut rigs = Rigs::new(std::path::Path::new("."));
        rigs.keep("it.glb", model);
        (w, rigs, e)
    }

    fn told(to: &[(&str, f32)]) -> Moves {
        let to = to.iter().map(|(name, v)| (name.to_string(), *v)).collect();
        Moves { to, ..Moves::default() }
    }

    fn value(w: &World, e: Entity, name: &str) -> f32 {
        now(w, e).unwrap().now[name]
    }

    #[test]
    fn names_reach_a_part_a_pair_or_all_that_begin_so() {
        let all = movers(&plane());
        let reached = |name: &str| -> Vec<&str> {
            let one = BTreeMap::from([(name.to_string(), ())]);
            let reached = all.iter().zip(said(&all, &one)).filter(|(_, it)| it.is_some());
            reached.map(|(m, _)| m.own[0].as_str()).collect()
        };
        assert_eq!(reached("Turret"), ["turret"], "not its barrel, which is called otherwise");
        assert_eq!(reached("barrel"), ["turret_barrel"]);
        assert_eq!(reached("Flaps"), ["flap_l", "flap_r"]);
        assert_eq!(reached("flap"), ["flap_l", "flap_r"]);
        assert_eq!(reached("flap_r"), ["flap_r"]);
        assert_eq!(reached("Flaps left"), ["flap_l"]);
        assert_eq!(reached("gear"), ["gear_nose", "gear_main_l"], "the wheels do not fold");
        assert_eq!(reached("gea"), [""; 0]);
        // The closest name counts: one flap may stand apart from the pair.
        let w = told(&[("flap", 10.0), ("flap_r", 30.0)]);
        let at = standing(&Rig::of(&plane()), &w);
        assert_eq!((at[2].now, at[3].now), (10.0, 30.0));
        // What a file says wrong way round has its lower end first here.
        assert_eq!(all[4].ends, [0.0, 90.0]);
        // Scripts know them all from the start, those of a pair each.
        let (mut w, mut rigs, e) = put(&plane(), told(&[("gear", 45.0)]));
        step(&mut w, &mut rigs, 0.0);
        let now = now(&w, e).unwrap();
        assert_eq!((now.now["Nose gear"], now.now["flap_r"]), (45.0, 0.0));
        assert_eq!((now.ends["Flaps"], now.ends["Propeller"]), ([0.0, 40.0], [0.0, 1.0]));
        assert!(!now.now.contains_key("turret"), "it has a name of its own: {now:?}");
    }

    /// An excavator's arm: the cylinder points at the boom, wherever that is,
    /// and the link goes along with it.
    #[test]
    fn cylinders_point_and_links_follow() {
        let mut arm = model(
            &[
                ("body", None, [0.0; 3]),
                ("barrel", Some(0), [0.0, 1.0, -2.0]),
                ("boom", Some(0), [0.0, 1.0, 0.0]),
                ("link", Some(2), [0.0, 0.0, 3.0]),
            ],
            &[
                (2, MoveKind::Turn, [-1.0, 0.0, 0.0], [0.0, 90.0], "Boom"),
                (3, MoveKind::Turn, X, [0.0, 90.0], ""),
            ],
        );
        arm.aims = vec![bhippi_formats::Aim { node: 1, to: 2, at: [0.0, 0.0, 2.0] }];
        arm.follows = vec![Follow { node: 3, lead: 2, table: vec![[0.0, 0.0], [90.0, 45.0]] }];
        let (mut w, mut rigs, e) = put(&arm, told(&[("Boom", 90.0)]));
        let look = |w: &World, rig: &Rig, bone: usize| {
            let m = shifts(w, e, rig)[bone].unwrap();
            math::sub(math::point(&m, [0.0, 0.0, 1.0]), math::point(&m, [0.0; 3]))
        };
        let near = |a: V3, b: V3| assert!(length(math::sub(a, b)) < 1e-4, "{a:?} {b:?}");
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let rig = Rig::of(&arm);
        // In the editor, where no time passes, and in the game.
        for _ in 0..2 {
            near(look(&w, &rig, 1), [0.0, half, half]);
            near(look(&w, &rig, 3), [0.0, -half, half]);
            step(&mut w, &mut rigs, DT);
        }
        let now = now(&w, e).unwrap();
        assert_eq!(now.now.keys().collect::<Vec<_>>(), ["Boom"], "nobody names the link");
        assert!(set(&mut w, e, "Boom", Some(0.0), Some(0.0)).unwrap());
        step(&mut w, &mut rigs, DT);
        assert!(shifts(&w, e, &rig).is_empty());
    }

    /// The names that real files have: a jet's gear and a battleship's guns.
    #[test]
    fn names_of_jets_and_ships() {
        let reached = |all: &[(&str, Option<usize>, &str)], name: &str| -> String {
            let nodes: Vec<_> = all.iter().map(|(node, on, _)| (*node, *on, [0.0; 3])).collect();
            let kind = |label: &str| match label {
                "Wheels" => MoveKind::Spin,
                _ => MoveKind::Turn,
            };
            let moving = all.iter().enumerate().filter(|(_, (_, _, label))| !label.is_empty());
            let moving: Vec<_> =
                moving.map(|(i, (_, _, label))| (i, kind(label), X, [0.0, 90.0], *label)).collect();
            let all = movers(&model(&nodes, &moving));
            let one = BTreeMap::from([(name.to_string(), ())]);
            let reached = all.iter().zip(said(&all, &one)).filter(|(_, it)| it.is_some());
            reached.map(|(m, _)| m.own[0].as_str()).collect::<Vec<_>>().join(" ")
        };
        let jet = [
            ("body", None, ""),
            ("gear_nose", Some(0), "Landing gear"),
            ("gear_main_l", Some(0), "Landing gear left"),
            ("gear_main_r", Some(0), "Landing gear right"),
            ("gear_main_door_l", Some(0), "Landing gear doors left"),
            ("wheel_gear_nose", Some(1), "Wheels"),
            ("slat_in_l", Some(0), "Leading edge flap left"),
            ("slat_out_l", Some(0), "Leading edge flap, outer left"),
        ];
        for (name, parts) in [
            ("Landing gear", "gear_nose gear_main_l gear_main_r"),
            ("landing gear left", "gear_main_l"),
            ("Landing gear doors", "gear_main_door_l"),
            ("gear", "gear_nose gear_main_l gear_main_r gear_main_door_l"),
            ("Leading edge flap", "slat_in_l"),
            ("slat", "slat_in_l slat_out_l"),
        ] {
            assert_eq!(reached(&jet, name), parts, "{name}");
        }
        let ship = [
            ("body", None, ""),
            ("main_a", Some(0), "Turret"),
            ("main_a_gun_l", Some(1), "Gun"),
            ("main_a_gun_m", Some(1), "Gun"),
            ("main_a_gun_r", Some(1), "Gun"),
            ("main_b", Some(0), "Turret"),
            ("main_b_gun_l", Some(5), "Gun"),
        ];
        for (name, parts) in [
            ("Turret", "main_a main_b"),
            ("main_a", "main_a"),
            ("main", "main_a main_b"),
            ("main_a_gun", "main_a_gun_l main_a_gun_m main_a_gun_r"),
            ("Gun", "main_a_gun_l main_a_gun_m main_a_gun_r main_b_gun_l"),
        ] {
            assert_eq!(reached(&ship, name), parts, "{name}");
        }
    }

    /// An airliner's leg folds forwards and its stay backwards, as their files
    /// have it: one number does for both.
    #[test]
    fn what_shares_a_name_folds_together() {
        let nodes =
            [("body", None), ("gear", Some(0)), ("gear_stay", Some(1)), ("gear_link", Some(2))];
        let turns = |node, range| (node, MoveKind::Turn, X, range, "Landing gear");
        let gear = model(
            &nodes.map(|(name, on)| (name, on, [0.0; 3])),
            &[turns(1, [0.0, -90.0]), turns(2, [0.0, 40.0]), turns(3, [0.0, -30.0])],
        );
        let at = |moves: &Moves| -> Vec<f32> {
            standing(&Rig::of(&gear), moves).iter().map(|at| at.now).collect()
        };
        assert_eq!(at(&told(&[("Landing gear", -90.0)])), [-90.0, 40.0, -30.0]);
        assert_eq!(at(&told(&[("Landing gear", 3.0)])), [0.0; 3], "it folds the other way");
        assert_eq!(at(&told(&[("gear_stay", 20.0)])), [0.0, 20.0, 0.0], "its own name");
        // Scripts find the end to fold it to, and it gets there as one.
        let (mut w, mut rigs, e) = put(&gear, Moves::default());
        step(&mut w, &mut rigs, 0.0);
        let [a, b] = now(&w, e).unwrap().ends["Landing gear"];
        assert_eq!(set(&mut w, e, "Landing gear", Some(a + b), Some(1.0)), Ok(true));
        for (steps, share) in [(30, 0.5), (30, 1.0)] {
            (0..steps).for_each(|_| step(&mut w, &mut rigs, DT));
            let near = |name: &str, end: f32| (value(&w, e, name) - end * share).abs() < 0.01;
            assert!(near("gear", -90.0) && near("gear_stay", 40.0) && near("gear_link", -30.0));
        }
    }

    #[test]
    fn wheels_are_known_by_their_names() {
        for (name, at) in [
            ("wheel_fl", Some("fl")),
            ("hub_r2r", Some("r2r")),
            ("wheel_m1l", Some("m1l")),
            ("wheel_f", Some("f")),
            ("wheel_spare", None),
            ("wheel", None),
            ("hubcap_fl", None),
        ] {
            assert_eq!(corner(name), at, "{name}");
        }
        assert!(is_wheel("gear_nose_wheel_l") && !is_wheel("steering_wheel") && !is_wheel("body"));
        // Both of an axle, and each of a bike's two alone.
        let bike = model(&[("wheel_f", None, [0.0; 3]), ("wheel_r", None, [0.0; 3])], &[]);
        for (all, name, count) in
            [(car(), "wheel_r", 2), (car(), "wheel_rl", 1), (bike, "wheel_r", 1)]
        {
            let one = BTreeMap::from([(name.to_string(), ())]);
            let found = said(&movers(&all), &one).into_iter().flatten().count();
            assert_eq!(found, count, "{name}");
        }
    }

    #[test]
    fn a_wrong_name_is_told_with_those_there_are() {
        let (mut w, mut rigs, e) = put(&plane(), told(&[("Turet", 5.0)]));
        step(&mut w, &mut rigs, DT);
        step(&mut w, &mut rigs, DT);
        let [line] = &rigs.errors[..] else { panic!("{:?}", rigs.errors) };
        for part in
            ["no moving part named \"Turet\"", "Did you mean \"Turret\"", "Flaps", "Nose gear"]
        {
            assert!(line.contains(part), "{line}");
        }
        assert_eq!(line.matches("Flaps").count(), 1, "{line}");
        // Scripts are told at once.
        let error = set(&mut w, e, "Turet", Some(3.0), None).unwrap_err();
        assert!(error.contains("Did you mean \"Turret\""), "{error}");
        assert_eq!(set(&mut w, e, "turret", Some(3.0), None), Ok(true));
        let none = w.spawn();
        assert_eq!(set(&mut w, none, "turret", Some(3.0), None), Ok(false));
    }

    /// Gently off and gently in, and there on time; a new place on the way
    /// neither jumps nor stops it.
    #[test]
    fn a_part_gets_there_in_the_time_it_has() {
        let (mut w, mut rigs, e) = put(&plane(), Moves::default());
        step(&mut w, &mut rigs, DT);
        assert_eq!(set(&mut w, e, "flap", Some(40.0), Some(1.0)), Ok(true));
        let mut seen = vec![0.0];
        for _ in 0..60 {
            step(&mut w, &mut rigs, DT);
            seen.push(value(&w, e, "Flaps"));
        }
        assert!((seen[30] - 20.0).abs() < 0.01 && seen[60] == 40.0, "{seen:?}");
        let paces: Vec<f32> = seen.windows(2).map(|p| p[1] - p[0]).collect();
        assert!(
            paces.iter().all(|p| *p >= 0.0) && paces[0] < 0.05 && paces[59] < 0.05,
            "{paces:?}"
        );
        // Down again, and up before it is there.
        set(&mut w, e, "flap", Some(0.0), Some(1.0)).unwrap();
        let mut last = [40.0, 40.0];
        for i in 0..90 {
            if i == 30 {
                set(&mut w, e, "flap", Some(40.0), Some(1.0)).unwrap();
            }
            step(&mut w, &mut rigs, DT);
            let now = value(&w, e, "Flaps");
            let turn = (now - last[0]) - (last[0] - last[1]);
            assert!(turn.abs() < 0.12, "a jolt of {turn} at {i}");
            last = [now, last[0]];
        }
        assert_eq!(last[0], 40.0);
        // Without a time it is there at once, and never beyond its end.
        set(&mut w, e, "flap", Some(99.0), None).unwrap();
        set(&mut w, e, "Barrel", Some(-1.0), None).unwrap();
        step(&mut w, &mut rigs, DT);
        assert_eq!((value(&w, e, "Flaps"), value(&w, e, "Barrel")), (40.0, 0.0));
        // Let go of, it goes back.
        set(&mut w, e, "flap", None, None).unwrap();
        step(&mut w, &mut rigs, DT);
        assert_eq!(value(&w, e, "Flaps"), 0.0);
    }

    /// A script may ask before the first step, when nothing stands yet.
    #[test]
    fn a_way_asked_for_at_the_very_start_is_gone_too() {
        let (mut w, mut rigs, e) = put(&plane(), told(&[("Nose gear", 90.0)]));
        set(&mut w, e, "Nose gear", Some(0.0), Some(2.0)).unwrap();
        (0..60).for_each(|_| step(&mut w, &mut rigs, DT));
        assert!((value(&w, e, "Nose gear") - 45.0).abs() < 0.1);
        (0..60).for_each(|_| step(&mut w, &mut rigs, DT));
        assert_eq!(value(&w, e, "Nose gear"), 0.0);
    }

    #[test]
    fn a_turret_takes_the_short_way_round() {
        let (mut w, mut rigs, e) = put(&plane(), told(&[("turret", 170.0)]));
        step(&mut w, &mut rigs, DT);
        set(&mut w, e, "turret", Some(-170.0), Some(0.5)).unwrap();
        (0..15).for_each(|_| step(&mut w, &mut rigs, DT));
        let half = value(&w, e, "Turret").rem_euclid(360.0);
        assert!((half - 180.0).abs() < 0.1, "{half}");
        // Any number of times round is the same place.
        set(&mut w, e, "turret", Some(550.0), None).unwrap();
        step(&mut w, &mut rigs, DT);
        assert!((value(&w, e, "Turret").rem_euclid(360.0) - 190.0).abs() < 0.001);
    }

    /// Asked again and again it goes on as it does; without a time it is
    /// there at once, though it was on a slower way to the same place.
    #[test]
    fn the_same_place_asked_for_again() {
        let (mut w, mut rigs, e) = put(&plane(), Moves::default());
        for _ in 0..30 {
            set(&mut w, e, "Barrel", Some(0.3), Some(1.0)).unwrap();
            step(&mut w, &mut rigs, DT);
        }
        assert!((value(&w, e, "Barrel") - 0.15).abs() < 1e-4, "{}", value(&w, e, "Barrel"));
        set(&mut w, e, "Barrel", Some(0.3), None).unwrap();
        step(&mut w, &mut rigs, DT);
        assert_eq!(value(&w, e, "Barrel"), 0.3);
        assert_eq!(value(&w, e, "Turret"), 0.0);
    }

    /// What a wheel shows of `turns`, forwards about X.
    fn round_of(w: &World, e: Entity, k: usize) -> f32 {
        w.get::<Running>(e).unwrap().at[k].round
    }

    #[test]
    fn wheels_roll_as_far_as_they_are_driven() {
        let all = movers(&car());
        let labels: Vec<_> = all.iter().map(|m| (m.bone, m.kind)).collect();
        use MoveKind::{Spin, Turn};
        // The front wheels steer first and roll then; hubs do not roll.
        assert_eq!(
            labels,
            [(1, Turn), (1, Spin), (2, Turn), (2, Spin), (3, Turn), (4, Spin), (5, Spin)]
        );
        let By::Road(wheel) = all[1].by else { panic!("{:?}", all[1]) };
        assert!((wheel.radius - 0.3).abs() < 1e-6 && wheel.ahead == [0.0, 0.0, 1.0], "{wheel:?}");

        let (mut w, mut rigs, e) = put(&car(), Moves::default());
        let mut z = 0.0;
        for i in 0..30 {
            step(&mut w, &mut rigs, DT);
            assert!(i == 0 || round_of(&w, e, 1) > 0.0);
            z += 0.05;
            w.insert(e, Transform { translation: [0.0, 0.0, z], ..Transform::default() });
        }
        // 29 steps of 5 cm have been seen.
        let turns = 29.0 * 0.05 / (std::f32::consts::TAU * 0.3);
        assert!((round_of(&w, e, 1) - turns).abs() < 1e-3, "{} of {turns}", round_of(&w, e, 1));
        assert!((round_of(&w, e, 1) - round_of(&w, e, 6)).abs() < 1e-5);
        // The top of a tyre runs ahead of the car.
        let top = shifts(&w, e, &Rig::of(&car()))[1].unwrap();
        let (sin, cos) = (turns * std::f32::consts::TAU).sin_cos();
        let at = math::point(&top, [0.0, 0.3, 0.0]);
        assert!((at[1] - 0.3 * cos).abs() < 1e-3 && (at[2] - 0.3 * sin).abs() < 1e-3, "{at:?}");
        // Put somewhere else it does not roll there, and back it rolls back.
        w.insert(e, Transform { translation: [0.0, 0.0, 90.0], ..Transform::default() });
        step(&mut w, &mut rigs, DT);
        assert!((round_of(&w, e, 1) - turns).abs() < 1e-3);
        w.insert(e, Transform { translation: [0.0, 0.0, 89.9], ..Transform::default() });
        step(&mut w, &mut rigs, DT);
        assert!(round_of(&w, e, 1) < turns);
        // A burnout: the rear wheels spin, the car stands; then it is over.
        let before = round_of(&w, e, 1);
        set(&mut w, e, "wheel_r", Some(1.0), None).unwrap();
        let rear = round_of(&w, e, 5);
        step(&mut w, &mut rigs, DT);
        assert!((round_of(&w, e, 5) - (rear + SPINS * DT).rem_euclid(1.0)).abs() < 1e-4);
        assert_eq!(round_of(&w, e, 1), before);
        set(&mut w, e, "wheel_r", None, None).unwrap();
        step(&mut w, &mut rigs, DT);
        let rear = round_of(&w, e, 5);
        step(&mut w, &mut rigs, DT);
        assert_eq!(round_of(&w, e, 5), rear);
    }

    const LINKS: usize = 16;
    /// How far it is round a tracked thing's belt: two wheels of half a metre
    /// two metres apart.
    const ROUND: f32 = 4.0 + std::f32::consts::PI;

    /// Where the way of the belt is after `s` metres from the middle of its
    /// upper run: height, how far ahead, degrees.
    fn way(s: f32) -> V3 {
        let half = std::f32::consts::PI * 0.5;
        let round = |s: f32| (s / 0.5).sin_cos();
        match s.rem_euclid(ROUND) {
            s if s < 1.0 => [1.0, s, 0.0],
            s if s < 1.0 + half => {
                let (sin, cos) = round(s - 1.0);
                [0.5 + 0.5 * cos, 1.0 + 0.5 * sin, ((s - 1.0) / 0.5).to_degrees()]
            }
            s if s < 3.0 + half => [0.0, 2.0 + half - s, 180.0],
            s if s < 3.0 + 2.0 * half => {
                let (sin, cos) = round(s - 3.0 - half);
                let turn = 180.0 + ((s - 3.0 - half) / 0.5).to_degrees();
                [0.5 - 0.5 * cos, -1.0 - 0.5 * sin, turn]
            }
            s => [1.0, s - ROUND, 360.0],
        }
    }

    /// Two belts, each round two wheels.
    fn tracked() -> Model {
        let wheels = ["wheel_front_l", "wheel_rear_l", "wheel_front_r", "wheel_rear_r"];
        let mut nodes = vec![
            ("body", None, [0.0; 3]),
            ("track_l", Some(0), X),
            ("track_r", Some(0), [-1.0, 0.0, 0.0]),
        ];
        for (i, name) in wheels.into_iter().enumerate() {
            let side = if i < 2 { 1.0 } else { -1.0 };
            nodes.push((name, Some(0), [side, 0.5, if i % 2 == 0 { 1.0 } else { -1.0 }]));
        }
        let mut moving = vec![
            (1, MoveKind::Run, X, [0.0, 2.0], "Track left"),
            (2, MoveKind::Run, X, [0.0, 2.0], "Track right"),
        ];
        moving.extend((3..7).map(|n| (n, MoveKind::Spin, X, [0.0, 1.0], "Wheels")));
        let mut m = model(&nodes, &moving);
        let path: Vec<V3> =
            (0..LINKS * 4).map(|k| way(k as f32 * ROUND / (LINKS * 4) as f32)).collect();
        for side in [1, 2] {
            let first = m.bones.len();
            for k in 0..LINKS {
                let [y, z, turn] = path[k * 4];
                let (sin, cos) = (turn.to_radians() / 2.0).sin_cos();
                m.bones.push(Bone {
                    name: format!("link_{k}"),
                    parent: Some(side),
                    rest: posing::trs([0.0, y, z], [sin, 0.0, 0.0, cos], [1.0; 3]),
                    inherit: true,
                    joint: true,
                });
            }
            let links = (first..first + LINKS).collect();
            m.belts.push(Belt { node: side, links, length: ROUND, path: path.clone() });
        }
        for (i, of) in m.moves.iter_mut().enumerate().take(6).skip(2) {
            of.belt = Some((1 + (i - 2) / 2, std::f32::consts::PI));
        }
        m
    }

    /// Where the middle of a link is now, and what was above it.
    fn link(w: &World, e: Entity, rig: &Rig, side: usize, k: usize) -> [V3; 2] {
        let all = shifts(w, e, rig);
        let bone = rig.belts[side].links[k];
        let still = posing::trs([0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
        let by = all.get(bone).copied().flatten().unwrap_or(still);
        let there = |p: V3| math::point(&rig.bones[bone].rest, math::point(&by, p));
        [there([0.0; 3]), math::sub(there(Y), there([0.0; 3]))]
    }

    #[test]
    fn tracks_run_as_far_as_they_are_driven() {
        let tank = tracked();
        let rig = Rig::of(&tank);
        let near = |a: V3, b: V3, off: f32| {
            assert!(length(math::sub(a, b)) < off, "{a:?} instead of {b:?}");
        };
        let (mut w, mut rigs, e) = put(&tank, Moves::default());
        let step_to = |w: &mut World, rigs: &mut Rigs, z: f32| {
            w.insert(e, Transform { translation: [0.0, 0.0, z], ..Transform::default() });
            step(w, rigs, DT);
        };
        step_to(&mut w, &mut rigs, 0.0);
        let rest: Vec<_> = (0..LINKS).map(|k| link(&w, e, &rig, 0, k)).collect();
        // Half a link on: the lower run goes back, each link is halfway to
        // where the next one was.
        let half = ROUND / LINKS as f32 / 2.0;
        (1..=10).for_each(|i| step_to(&mut w, &mut rigs, half * i as f32 / 10.0));
        for side in [0, 1] {
            for k in 0..LINKS {
                let [y, z, turn] = way((k * 2 + 1) as f32 * half);
                let (sin, cos) = turn.to_radians().sin_cos();
                let [at, up] = link(&w, e, &rig, side, k);
                near(at, [0.0, y, z], 1e-3);
                near(up, [0.0, cos, sin], 1e-3);
            }
        }
        let [low, _] = link(&w, e, &rig, 0, 7);
        assert!(low[1].abs() < 1e-4 && low[2] < rest[7][0][2] - half * 0.99, "{low:?}");
        // A wheel turns once for every 3.14 m, whatever it measures itself.
        let turned = |w: &World, k: usize| w.get::<Running>(e).unwrap().at[k].round;
        for k in 2..6 {
            assert!((turned(&w, k) - half / std::f32::consts::PI).abs() < 1e-5);
        }
        // Once round, faster than it runs by hand, and every link is back.
        (1..=100).for_each(|i| {
            step_to(&mut w, &mut rigs, half + (ROUND - half) * i as f32 / 100.0);
        });
        for (k, [at, up]) in rest.iter().enumerate() {
            let now = link(&w, e, &rig, 1, k);
            near(now[0], *at, 2e-3);
            near(now[1], *up, 4e-3);
        }
    }

    /// Turning on the spot the two run against each other, equally far.
    #[test]
    fn tracks_turn_a_tank_on_the_spot() {
        let (mut w, mut rigs, e) = put(&tracked(), Moves::default());
        for i in 0..=20 {
            // To the left: what is on the left goes back.
            let (sin, cos) = (0.01 * i as f32).sin_cos();
            w.insert(e, Transform { rotation: [0.0, sin, 0.0, cos], ..Transform::default() });
            step(&mut w, &mut rigs, DT);
        }
        let round = |k: usize| {
            let at = w.get::<Running>(e).unwrap().at[k].round;
            if at > 0.5 { at - 1.0 } else { at }
        };
        let far = 0.4 / ROUND;
        assert!((round(0) + far).abs() < 1e-3, "{}", round(0));
        assert!((round(1) - far).abs() < 1e-3, "{}", round(1));
        assert!(round(2) < 0.0 && round(3) < 0.0 && round(4) > 0.0 && round(5) > 0.0);
    }

    /// By hand a track runs at a share of its speed, and its wheels with it;
    /// those have no name of their own.
    #[test]
    fn a_track_runs_by_hand() {
        let (mut w, mut rigs, e) =
            put(&tracked(), Moves { auto: false, ..told(&[("Track", 0.5)]) });
        step(&mut w, &mut rigs, 0.0);
        let names: Vec<_> = now(&w, e).unwrap().ends.into_iter().collect();
        let ends = |name: &str| (name.to_string(), [0.0, 1.0]);
        assert_eq!(names, ["Track", "track_l", "track_r"].map(ends));
        (0..60).for_each(|_| step(&mut w, &mut rigs, DT));
        // Half of two metres a second, for a second.
        for k in 0..6 {
            let far = if k < 2 { 1.0 / ROUND } else { 1.0 / std::f32::consts::PI };
            assert!((round_of(&w, e, k) - far).abs() < 1e-3, "{k}: {}", round_of(&w, e, k));
        }
        // One side alone.
        set(&mut w, e, "Track", None, None).unwrap();
        set(&mut w, e, "track_r", Some(1.0), None).unwrap();
        let before = round_of(&w, e, 0);
        (0..30).for_each(|_| step(&mut w, &mut rigs, DT));
        assert_eq!(round_of(&w, e, 0), before);
        assert!((round_of(&w, e, 1) - 2.0 / ROUND).abs() < 1e-3);
        assert!(set(&mut w, e, "wheel_front_l", Some(1.0), None).is_err());
    }

    /// The wheels of an axle point at one middle: the inner one turns more.
    #[test]
    fn front_wheels_steer_and_the_inner_one_turns_further() {
        let (mut w, mut rigs, e) = put(&car(), Moves { steer: 20.0, ..Moves::default() });
        step(&mut w, &mut rigs, DT);
        let at = &w.get::<Running>(e).unwrap().at;
        let [left, right, hub] = [at[0].now, at[2].now, at[4].now];
        assert!(left > 20.5 && right < 19.5 && right > 15.0, "{left} {right}");
        assert_eq!(left, hub);
        let middle = |deg: f32, x: f32| x + 3.0 / deg.to_radians().tan();
        assert!((middle(left, 0.8) - middle(right, -0.8)).abs() < 0.01);
        // To the left: ahead of the wheel is towards +X.
        let shifts = shifts(&w, e, &Rig::of(&car()));
        let ahead = math::point(&shifts[1].unwrap(), [0.0, 0.0, 1.0]);
        assert!(ahead[0] > 0.3 && shifts[4].is_none(), "{ahead:?}");
        change(&mut w, e, |m| m.steer = -20.0).unwrap();
        step(&mut w, &mut rigs, DT);
        assert_eq!(w.get::<Running>(e).unwrap().at[2].now, -left);
        assert!(change(&mut w, e, |m| m.steer = 95.0).is_err());
        // A rudder goes as far as it can, its blade to the side one steers to,
        // and so do both of a pair; the fork of a bike turns with the wheel.
        let (mut w, mut rigs, e) = put(&plane(), Moves { steer: 50.0, ..Moves::default() });
        step(&mut w, &mut rigs, DT);
        assert_eq!(value(&w, e, "Rudder"), -30.0);
        let both = [
            (0, MoveKind::Turn, Y, [-35.0, 35.0], "Rudder left"),
            (1, MoveKind::Turn, Y, [-35.0, 35.0], "Rudder right"),
            (2, MoveKind::Turn, Y, [-40.0, 40.0], "Handlebars"),
        ];
        let nodes = [("rudder_l", None, [0.0; 3]), ("rudder_r", None, [0.0; 3])];
        let nodes = [nodes[0], nodes[1], ("steer", None, [0.0; 3])];
        let at =
            standing(&Rig::of(&model(&nodes, &both)), &Moves { steer: 20.0, ..Moves::default() });
        assert_eq!([at[0].now, at[1].now, at[2].now], [-20.0, -20.0, 20.0]);
    }

    #[test]
    fn a_propeller_follows_the_engine_and_takes_its_time() {
        let (mut w, mut rigs, e) = put(&plane(), Moves { engine: 0.0, ..Moves::default() });
        step(&mut w, &mut rigs, DT);
        change(&mut w, e, |m| m.engine = 1.0).unwrap();
        (0..60).for_each(|_| step(&mut w, &mut rigs, DT));
        let after = value(&w, e, "Propeller");
        assert!((after - 0.632).abs() < 0.01, "{after}");
        (0..600).for_each(|_| step(&mut w, &mut rigs, DT));
        assert_eq!(value(&w, e, "Propeller"), 1.0);
        // The engine of its lamps is the same engine.
        change(&mut w, e, |m| m.engine = 0.0).unwrap();
        w.insert(e, lamps::Lamps { engine: 0.5, ..Default::default() });
        (0..900).for_each(|_| step(&mut w, &mut rigs, DT));
        assert_eq!(value(&w, e, "Propeller"), 0.5);
    }

    /// A camera on a part looks from where the part is now.
    #[test]
    fn a_place_to_look_from_goes_where_its_part_goes() {
        let mut m = plane();
        m.views = vec![Viewpoint {
            name: "Gunner".into(),
            at: [0.0, 2.5, 0.5],
            to: [0.0, 2.5, 9.0],
            node: 1,
        }];
        let (mut w, mut rigs, e) = put(&m, told(&[("turret", 90.0)]));
        let eye = w.spawn();
        w.insert(eye, Transform::default());
        w.set_parent(eye, Some(e), None).unwrap();
        w.insert(eye, anim::Socket { bone: "Gunner".into() });
        step(&mut w, &mut rigs, DT);
        anim::follow(&mut w, &mut rigs);
        assert!(rigs.errors.is_empty(), "{:?}", rigs.errors);
        // Ahead of a camera is its -Z; the turret looks to the left.
        let m = w.world_matrix(eye);
        let (at, ahead) = (math::point(&m, [0.0; 3]), math::point(&m, [0.0, 0.0, -1.0]));
        for (is, wants) in [(at, [0.5, 2.5, 0.0]), (ahead, [1.5, 2.5, 0.0])] {
            assert!((0..3).all(|k| (is[k] - wants[k]).abs() < 1e-5), "{is:?}, not {wants:?}");
        }
    }

    /// The same steps give the same places to the last bit, and where
    /// nothing moves nothing is written.
    #[test]
    fn a_replay_moves_the_same_and_rest_writes_nothing() {
        let play = || {
            let (mut w, mut rigs, e) = put(&plane(), told(&[("gear", 90.0)]));
            let mut seen = Vec::new();
            for i in 0..200 {
                if i == 20 {
                    set(&mut w, e, "gear", Some(0.0), Some(1.7)).unwrap();
                    change(&mut w, e, |m| m.engine = 0.7).unwrap();
                }
                step(&mut w, &mut rigs, DT);
                seen.extend(w.get::<Running>(e).unwrap().at.iter().flat_map(|a| [a.now, a.round]));
            }
            seen.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        };
        assert_eq!(play(), play());
        let (mut w, mut rigs, _) = put(&car(), Moves::default());
        (0..3).for_each(|_| step(&mut w, &mut rigs, DT));
        let mut seen = crate::world::ChangeCursor::default();
        w.read_changes::<Running>(&mut seen);
        (0..3).for_each(|_| step(&mut w, &mut rigs, DT));
        assert_eq!(w.read_changes::<Running>(&mut seen), Default::default());
    }

    /// `parts` has the last word on what it names; the rest still moves, and
    /// what hangs on a part comes along.
    #[test]
    fn parts_win_and_nodes_nest() {
        let rig = Rig::of(&plane());
        let (mut w, _, e) = put(&plane(), told(&[("turret", 90.0), ("Barrel", 0.3)]));
        // No step was made: it stands as it was told, as in the editor.
        let muzzle = |w: &World| {
            let moved = anim::moved(&rig, &shifts(w, e, &rig));
            moved[2].map(|m| math::point(&m, [0.0, 2.0, 1.0]))
        };
        let at = muzzle(&w).unwrap();
        assert!((at[0] - 0.7).abs() < 1e-5 && at[2].abs() < 1e-5, "{at:?}");
        let up = Transform { translation: [0.0, 1.0, 0.0], ..Transform::default() };
        w.insert(e, Parts { moved: [("turret".into(), up)].into() });
        let at = muzzle(&w).unwrap();
        assert!((at[1] - 3.0).abs() < 1e-5 && (at[2] - 0.7).abs() < 1e-5, "{at:?}");
        w.insert(e, Moves::default());
        w.remove::<Parts>(e);
        assert!(shifts(&w, e, &rig).is_empty());
    }
}
