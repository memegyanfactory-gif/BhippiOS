//! What the lamps of vehicles light up (`crate::lamps`): two beams each, and
//! soft glows by the lamps that flash with the signal. They come after the
//! scene's own lights, for the nearest vehicles first and beams before glows,
//! as many as there is room for.
use bhippi_formats::{LampFunction, LampLight, LampShape, LampSide, Model};

use super::views::{self, Bounds};
use super::{GameRenderer, Light, LightKind, M4, MeshRenderer, V3, math};
use crate::lamps::{self, Lamps, Shown};
use crate::world::{Entity, World};

/// A light and where it stands: one of the scene, or one a lamp throws.
#[derive(Clone)]
pub(super) struct Source {
    pub light: Light,
    pub at: V3,
    pub ahead: V3,
    /// `GpuLight::color[3]`.
    pub kind: f32,
    /// The baked light has it already.
    pub baked: bool,
}

// `GpuLight::color[3]`. The last three are spots as well: the two beams of a
// headlamp, and what any other lamp throws around it.
pub(super) const POINT: f32 = 0.0;
pub(super) const SPOT: f32 = 1.0;
const DIPPED: f32 = 2.0;
const FULL: f32 = 3.0;
const GLOW: f32 = 4.0;

/// How far the middle of a beam's cone points below where the lamp does, in
/// degrees, so that it holds the road from the bumper on. `DROP` in game.wgsl.
const DROP: f32 = 8.0;
/// The same for a glow, which leaves the vehicle's own body dark.
const GLOW_DROP: f32 = 30.0;
/// Vehicles whose beams cast shadows: each takes two pictures from the lamps.
const CAST: usize = 2;
/// Below this a light is not worth its time.
const FAINT: f32 = 0.02;

/// A light that the lamps of a model can throw, in the model's coordinates.
pub(super) struct Ray {
    function: LampFunction,
    side: LampSide,
    /// Outside of the model, so that it does not stand in its own light.
    at: V3,
    dir: V3,
    node: Option<usize>,
    /// The most of it is 1.
    hue: V3,
    /// Half the width of the largest lamp of it, in metres.
    size: f32,
    /// Of an emergency light: its place in the round.
    place: f32,
}

/// The middle of some places.
fn middle(of: impl Iterator<Item = V3>) -> V3 {
    let (sum, n) = of.fold(([0.0; 3], 0.0f32), |(s, n), p| (math::add(s, p), n + 1.0));
    math::scale(sum, 1.0 / n.max(1.0))
}

/// Which way a lamp at `x` throws its light. A headlamp shines straight ahead
/// and hardly to its side, wherever the glass over it looks, which on most
/// cars is outwards and up. One aimed down or to a side is meant that way.
pub(super) fn thrown(function: LampFunction, looks: V3, x: f32) -> V3 {
    let glass = looks[2].abs() > 0.5 && looks[1] > -0.1;
    math::normalize(match function {
        LampFunction::Beam | LampFunction::High if glass => {
            [0.03 * x.signum(), 0.0, looks[2].signum()]
        }
        _ => looks,
    })
}

/// The rays of a model: a beam for each headlamp, and for the rest one in
/// the middle of all places that shine together.
pub(super) fn rays(model: &Model, bounds: Bounds) -> Vec<Ray> {
    use LampFunction::{Beam, Brake, Engine, Flash, Fog, High, Reverse, Tail, Turn};
    let lights = &model.lights;
    let mut out = Vec::new();
    let side_of = |l: &LampLight| {
        if l.points[0][0] >= 0.0 { LampSide::Left } else { LampSide::Right }
    };
    let mut ray = |function, side, clear: f32, of: &[&LampLight]| {
        let Some(first) = of.first() else { return };
        let at = middle(of.iter().flat_map(|l| l.points.iter().copied()));
        let dir = thrown(function, middle(of.iter().map(|l| l.dir)), at[0]);
        out.push(Ray {
            function,
            side,
            at: outside(at, dir, bounds, clear),
            dir,
            node: part(model, first).map_or(first.node, |p| p.node),
            hue: hue(model, function, side),
            size: of.iter().map(|l| l.radius).fold(0.0, f32::max),
            place: 0.0,
        });
    };
    for side in [LampSide::Left, LampSide::Right] {
        for f in [Beam, High] {
            let of = |beam: bool| -> Vec<&LampLight> {
                let fits = |l: &&LampLight| {
                    l.function == f && side_of(l) == side && (l.shape == LampShape::Beam) == beam
                };
                lights.iter().filter(fits).collect()
            };
            // What throws its light ahead counts, not what shines beside it.
            let thrown = of(true);
            ray(f, side, 0.05, &if thrown.is_empty() { of(false) } else { thrown });
        }
        for way in [1.0, -1.0] {
            let fits =
                |l: &&LampLight| l.function == Turn && side_of(l) == side && l.dir[2] * way > 0.3;
            ray(Turn, side, 0.18, &lights.iter().filter(fits).collect::<Vec<_>>());
        }
        let fits = |l: &&LampLight| l.function == Engine && side_of(l) == side;
        ray(Engine, side, 0.1, &lights.iter().filter(fits).collect::<Vec<_>>());
    }
    for f in [Tail, Brake, Reverse, Fog] {
        let ahead = f == Fog;
        let fits = |l: &&LampLight| l.function == f && (l.dir[2] > 0.0) == ahead;
        ray(f, LampSide::Both, 0.25, &lights.iter().filter(fits).collect::<Vec<_>>());
    }
    // Emergency lights shine all around: one ray ahead and one back for all
    // on the same part that have the same place in the round.
    let mut rounds: Vec<Round> = Vec::new();
    for l in lights.iter().filter(|l| l.function == Flash) {
        let on = part(model, l);
        let (node, place, hue) =
            on.map_or((l.node, 0.0, [1.0; 3]), |p| (p.node, p.place, tint(p.light)));
        let same = |r: &&mut Round| r.node == node && (r.place - place).abs() < 0.05;
        match rounds.iter_mut().find(same) {
            Some(round) => round.of.push(l),
            None => rounds.push(Round { node, place, hue, of: vec![l] }),
        }
    }
    for Round { node, place, hue, of } in rounds {
        let at = middle(of.iter().flat_map(|l| l.points.iter().copied()));
        out.extend([1.0, -1.0].map(|way| Ray {
            function: Flash,
            side: LampSide::Both,
            at: outside(at, [0.0, 0.0, way], bounds, 0.25),
            dir: [0.0, 0.0, way],
            node,
            hue,
            size: of[0].radius,
            place,
        }));
    }
    out
}

/// A lamp in a room.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    /// The box around what shines.
    pub at: Bounds,
    pub hue: V3,
}

/// The lamps in the rooms of a building: the materials of those end in `_in`.
pub(super) fn rooms(model: &Model) -> Vec<Room> {
    /// What shines this near to each other is one lamp.
    const ONE: f32 = 0.12;
    let near =
        |a: &Bounds, b: &Bounds| (0..3).all(|k| a[0][k] - ONE < b[1][k] && b[0][k] - ONE < a[1][k]);
    let mut out: Vec<Room> = Vec::new();
    for mesh in &model.meshes {
        let of = mesh.material.and_then(|m| model.materials.get(m));
        let Some(m) = of.filter(|m| m.name.ends_with("_in")) else { continue };
        let Some(light) = m.lamp.and_then(|l| l.gives(LampFunction::Day)) else { continue };
        let hue = tint(light);
        for t in mesh.indices.as_chunks::<3>().0 {
            let mut at = [mesh.positions[t[0] as usize]; 2];
            for i in &t[1..] {
                at = views::join(Some(at), [mesh.positions[*i as usize]; 2]).unwrap_or(at);
            }
            // It may lie between two that were apart so far.
            while let Some(i) = out.iter().position(|r| near(&r.at, &at)) {
                at = views::join(Some(at), out.swap_remove(i).at).unwrap_or(at);
            }
            out.push(Room { at, hue });
        }
    }
    out
}

/// Emergency lights that flash at the same time.
struct Round<'a> {
    node: Option<usize>,
    place: f32,
    hue: V3,
    of: Vec<&'a LampLight>,
}

/// The lamp a listed light comes from.
pub(super) struct Part {
    /// Of the model's.
    pub mesh: usize,
    /// What it is on: a turret, a landing gear, the body.
    pub node: Option<usize>,
    /// Of an emergency light: its place in the round.
    pub place: f32,
    pub light: V3,
}

/// A file lists the lights of the whole vehicle in one place, so the lamp of
/// one is that with its function whose corner is nearest.
pub(super) fn part(model: &Model, of: &LampLight) -> Option<Part> {
    let mut nearest = (f32::MAX, None);
    for (i, mesh) in model.meshes.iter().enumerate() {
        let lamp = mesh.material.and_then(|m| model.materials.get(m)?.lamp);
        let Some(light) = lamp.and_then(|l| l.gives(of.function)) else { continue };
        for (k, p) in mesh.positions.iter().enumerate() {
            let off = math::sub(*p, of.points[0]);
            let far = math::dot(off, off);
            if far < nearest.0 {
                let place = mesh.uvs.get(k).map_or(0.0, |uv| uv[0]);
                nearest = (far, Some(Part { mesh: i, node: mesh.node, place, light }));
            }
        }
    }
    nearest.1
}

/// A colour of which the most is 1.
pub(super) fn tint(light: V3) -> V3 {
    let most = light.into_iter().fold(0.0, f32::max);
    if most > 0.0 { light.map(|v| v / most) } else { [1.0; 3] }
}

/// From a place in a model along `dir` to `clear` metres before its box.
fn outside(at: V3, dir: V3, [lo, hi]: Bounds, clear: f32) -> V3 {
    let way = (0..3)
        .filter(|k| dir[*k].abs() > 1e-3)
        .map(|k| ((if dir[k] > 0.0 { hi[k] } else { lo[k] }) - at[k]) / dir[k])
        .fold(f32::MAX, f32::min);
    // A lamp stands near the edge; a box much larger is something else's.
    math::add(at, math::scale(dir, way.clamp(0.0, 4.0) + clear))
}

/// The colour of a function: that of the brightest lamp which has it there.
fn hue(model: &Model, function: LampFunction, side: LampSide) -> V3 {
    let there = |s: LampSide| s == side || s == LampSide::Both || side == LampSide::Both;
    let most = |c: V3| c.into_iter().fold(0.0, f32::max);
    let lamps = model.materials.iter().filter_map(|m| m.lamp).filter(|l| there(l.side));
    let lights = lamps.filter_map(|l| l.gives(function));
    tint(lights.max_by(|a, b| most(*a).total_cmp(&most(*b))).unwrap_or_default())
}

/// How much of a lamp's light shows beside what the sun and the sky give the
/// ground: all of it at night, next to nothing by day. The lights of a scene
/// are set by eye, so there is no exposure to do this.
pub(super) fn darkness(ground: f32) -> f32 {
    1.0 / (1.0 + (ground.max(0.0) / 0.3).powi(3))
}

/// A thing whose lamps show something, and where it stands.
pub(super) struct Lit {
    pub e: Entity,
    pub m: M4,
    pub shown: Shown,
    pub file: String,
}

/// All of them, the nearest first.
pub(super) fn lit(world: &World, eye: V3) -> Vec<Lit> {
    let mut all = Vec::new();
    for (e, mesh) in world.query::<MeshRenderer>() {
        let shown = lamps::shown(world, e).filter(|_| mesh.visible);
        if let Some((shown, file)) = shown.zip(mesh.model.clone()) {
            let m = world.world_matrix(e);
            let far = math::sub([m[3][0], m[3][1], m[3][2]], eye);
            all.push((math::dot(far, far), world.stable_id(e), Lit { e, m, shown, file }));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    all.into_iter().map(|(_, _, lit)| lit).collect()
}

impl GameRenderer {
    /// The lights of all lamps that shine, the most important first.
    /// `dark` is what `darkness` gives.
    pub(super) fn lamp_light(
        &mut self,
        world: &World,
        eye: V3,
        ahead: V3,
        dark: f32,
    ) -> Vec<Source> {
        if dark < FAINT || world.query::<Lamps>().next().is_none() {
            return Vec::new();
        }
        let (mut beams, mut glows, mut casting) = (Vec::new(), Vec::new(), 0);
        let shining = lit(world, eye).into_iter().filter(|l| l.shown.real_lights);
        for Lit { e, m, shown, file } in shining {
            let Some(file) = self.lamps_of(&file) else { continue };
            let Some(Some(model)) = self.models.get(&*file) else { continue };
            let moved = model.moved(world, e);
            let before = beams.len();
            for ray in &model.rays {
                let Some((light, kind)) = ray.throws(&shown, &model.rays, dark) else { continue };
                let by = ray.node.and_then(|n| *moved.get(n)?);
                let m = by.map_or(m, |by| math::mul(&m, &by));
                let at = math::point(&m, ray.at);
                // Behind the camera, and too far off to be seen from it.
                if math::dot(math::sub(at, eye), ahead) < -light.range {
                    continue;
                }
                let ahead = ray.points(&m, kind);
                let source = Source { light, at, ahead, kind, baked: false };
                if kind == GLOW { glows.push(source) } else { beams.push(source) }
            }
            if beams.len() > before {
                casting += 1;
                beams[before..].iter_mut().for_each(|b| b.light.shadows = casting <= CAST);
            }
        }
        beams.append(&mut glows);
        beams
    }
}

impl Ray {
    /// Which way it shines in the world: a little to the ground.
    fn points(&self, m: &M4, kind: f32) -> V3 {
        let way = |v: V3| math::sub(math::point(m, v), math::point(m, [0.0; 3]));
        let (ahead, up) = (math::normalize(way(self.dir)), math::normalize(way([0.0, 1.0, 0.0])));
        let drop = if kind == GLOW { GLOW_DROP } else { DROP };
        let (sin, cos) = drop.to_radians().sin_cos();
        math::normalize(math::sub(math::scale(ahead, cos), math::scale(up, sin)))
    }

    /// The light it gives now and its kind; none when it is off.
    fn throws(&self, shown: &Shown, all: &[Ray], dark: f32) -> Option<(Light, f32)> {
        use LampFunction::{Beam, Brake, Day, Engine, Flash, Fog, High, Reverse, Tail, Turn};
        let much = dark
            * match self.function {
                Flash => f32::from(u8::from(shown.flashes(self.place)?)),
                f => shown.much(f, self.side),
            };
        let full = shown.much(High, self.side) > 0.0;
        // One beam for each headlamp. The full beam is that of the lamp made
        // for it, or else the dipped one shines further.
        let own = all.iter().any(|r| r.function == High && r.side == self.side);
        let (kind, bright, range) = match self.function {
            Beam if full && own => return None,
            Beam if full => (FULL, 9500.0, 160.0),
            High => (FULL, 9500.0, 160.0),
            Beam => (DIPPED, 4500.0, 80.0),
            Turn => (GLOW, 3.0, 6.0),
            // Brake lamps outshine the tail lamps next to them.
            Tail if shown.much(Brake, self.side) > 0.2 => return None,
            Tail => (GLOW, 0.35, 4.0),
            Brake => (GLOW, 1.8, 6.0),
            Reverse => (GLOW, 3.0, 7.0),
            Fog => (GLOW, 3.0, 7.0),
            Flash => (GLOW, 5.0, 12.0),
            Engine => (GLOW, 3.0 + 40.0 * self.size, 6.0 + 20.0 * self.size),
            Day => return None,
        };
        let (inner_angle, outer_angle) = if kind == GLOW { (30.0, 88.0) } else { (22.0, 36.0) };
        let light = Light {
            kind: LightKind::Spot,
            color: self.hue,
            intensity: bright * much,
            range,
            inner_angle,
            outer_angle,
            shadows: false,
            size: Some(0.05),
            live: true,
        };
        // What flashes keeps its place among the lights while it is dark, so
        // that others do not flash in its stead.
        let runs = self.function == Flash || (self.function == Turn && shown.signals(self.side));
        (much > FAINT || runs).then_some((light, kind))
    }
}
