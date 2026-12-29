//! The lamps of vehicles ("Lamps" in `docs/vehicles/CONTRACT.md`): beams,
//! brake lamps, indicators that flash and run outwards, emergency lights and
//! the glow of engines.
//!
//! - [`Lamps`] (`lamps`) says what is on, for a thing and its children. What
//!   each lamp can do, and with which light, is in the model's file.
//! - [`step`] goes after the physics. It counts the flashes of a signal in
//!   the simulation's own time, so a replay flashes the same, and sees from
//!   how a thing moves whether it brakes or rolls back.
//! - [`Shown`] is what comes of both. `render::gather` draws the lamps by it,
//!   `render::lamps` lets them light up what is around, and `render::glare`
//!   makes them dazzle who looks into them.
use bhippi_formats::{Lamp, LampFunction, LampSide};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::render::MeshRenderer;
use crate::render::math::{self, M4, V3};
use crate::world::{Entity, Registry, SceneComponent, World};

/// Which of the main lamps are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Lights {
    Off,
    /// The daytime strips in front.
    #[default]
    Day,
    /// The dipped beam and the red tail lamps, for dusk and night.
    Low,
    /// The full beam as well.
    High,
}

/// What the indicators do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    #[default]
    Off,
    Left,
    Right,
    /// Both sides together.
    Hazard,
}

impl Turn {
    /// Whether it runs on the left and on the right.
    fn sides(self) -> [bool; 2] {
        [matches!(self, Turn::Left | Turn::Hazard), matches!(self, Turn::Right | Turn::Hazard)]
    }
}

/// Which lamps of a vehicle shine, with all its children. It needs a model
/// whose materials say what lamp they are; vehicles of the library do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Lamps {
    pub lights: Lights,
    /// The fog lamps.
    pub fog: bool,
    /// How hard it brakes, 0 to 1: how bright the brake lamps are.
    pub brake: f32,
    /// The white lamps at the rear.
    pub reverse: bool,
    /// The indicators. They flash until this is `off` again.
    pub turn: Turn,
    /// Emergency lights, strobes and beacons.
    pub flash: bool,
    /// How hard the engines burn, 0 to 1: the glow in nozzles and thrusters.
    pub engine: f32,
    /// Flashes a minute.
    pub rate: f32,
    /// Seconds in which the lit part of an indicator runs outwards; 0 lights
    /// all of it at once.
    pub sweep: f32,
    /// Brake lamps and reversing lamps also come on by themselves when it
    /// slows down or rolls back. Its front is +Z.
    pub auto: bool,
    /// In the dark its lamps light up what is around them. Off saves work
    /// for traffic far away; the lamps themselves shine all the same.
    pub real_lights: bool,
    /// How much its lamps dazzle who looks into them: 1 as in clear air, more
    /// in fog, rain or behind a dirty windscreen, 0 not at all.
    pub glare: f32,
}

impl Default for Lamps {
    fn default() -> Self {
        Self {
            lights: Lights::Day,
            fog: false,
            brake: 0.0,
            reverse: false,
            turn: Turn::Off,
            flash: false,
            engine: 0.0,
            rate: 90.0,
            sweep: 0.2,
            auto: true,
            real_lights: true,
            glare: 1.0,
        }
    }
}

impl SceneComponent for Lamps {
    fn check(&self) -> Result<(), String> {
        let limits = [
            ("brake", self.brake, 0.0, 1.0),
            ("engine", self.engine, 0.0, 1.0),
            ("rate", self.rate, 10.0, 600.0),
            ("sweep", self.sweep, 0.0, 2.0),
            ("glare", self.glare, 0.0, 10.0),
        ];
        for (name, v, least, most) in limits {
            if !(least..=most).contains(&v) {
                return Err(format!("{name} must be {least} to {most}"));
            }
        }
        Ok(())
    }
}

pub fn register(registry: &mut Registry) {
    registry.register::<Lamps>("lamps");
}

/// How much of an indicator's flash is lit.
const LIT: f32 = 0.55;
/// Seconds in which it falls dark.
const FALLS: f32 = 0.06;
/// Seconds in which emergency lights have all had their turn, and when in
/// that round one of them is lit: twice, shortly. `shining` in paint.wgsl.
const ROUND: f32 = 0.8;
const BLINKS: [std::ops::Range<f32>; 2] = [0.0..0.10, 0.16..0.26];
/// The round of lights that are all lit, where no time passes.
const STILL: f32 = 2.0;
/// The soft edge of the lit part, of the whole strip. `EDGE` in paint.wgsl.
const EDGE: f32 = 0.03;
/// How much of a tail lamp shows in the sun.
const TAIL_BY_DAY: f32 = 0.25;
/// Two parts of a flash this close are the same: sums of steps are not exact.
const NEAR: f32 = 1e-4;

/// Slowing down by more than this, in metres a second each second, is braking.
const BRAKES_FROM: f32 = 1.5;
/// Brake lamps stay on for so long after it, in seconds.
const HOLDS: f32 = 0.25;

/// What goes on with the lamps of a thing. Never saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Running {
    /// The signal it counts, and how far into a flash that is, 0 to 1.
    turn: Turn,
    phase: f32,
    /// How far into their round the emergency lights are, 0 to 1.
    round: f32,
    motion: Motion,
}

/// How a thing with `auto` moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Motion {
    at: Option<V3>,
    /// Forwards, in metres a second, and how fast it gets less; both evened
    /// out over some steps.
    speed: f32,
    slowing: f32,
    /// Seconds for which the brake lamps stay on.
    hold: f32,
    back: bool,
}

/// Further into something that comes again and again, 0 to 1.
fn further(phase: f32, by: f32) -> f32 {
    let phase = phase + by;
    if phase < 1.0 - NEAR { phase } else { (phase - 1.0).max(0.0) % 1.0 }
}

impl Running {
    /// A signal starts lit, whichever ran before it.
    fn count(&mut self, lamps: &Lamps, dt: f32) {
        if lamps.turn != self.turn {
            (self.turn, self.phase) = (lamps.turn, 0.0);
        }
        if self.turn != Turn::Off {
            self.phase = further(self.phase, dt * lamps.rate / 60.0);
        }
        self.round = if lamps.flash { further(self.round, dt / ROUND) } else { 0.0 };
    }

    fn lit(&self) -> bool {
        self.turn != Turn::Off && self.phase < LIT - NEAR
    }
}

impl Motion {
    /// One step on, with the model now standing at `m`.
    fn go(&mut self, m: &M4, dt: f32) {
        let at = [m[3][0], m[3][1], m[3][2]];
        let ahead = math::normalize([m[2][0], m[2][1], m[2][2]]);
        let gone = self.at.replace(at).map_or([0.0; 3], |last| math::sub(at, last));
        if math::dot(gone, gone).sqrt() > 120.0 * dt {
            // Put somewhere else, not driven there.
            *self = Self { at: Some(at), ..Self::default() };
            return;
        }
        let (now, before) = (math::dot(gone, ahead) / dt, self.speed);
        self.speed += (now - before) * (dt / 0.08).min(1.0);
        if now == 0.0 && self.speed.abs() < 0.01 {
            self.speed = 0.0;
        }
        let less = ((before.abs() - self.speed.abs()) / dt).max(0.0);
        self.slowing += (less - self.slowing) * (dt / 0.1).min(1.0);
        if less == 0.0 && self.slowing < 0.01 {
            self.slowing = 0.0;
        }
        let brakes = self.slowing > BRAKES_FROM && before.abs() > 0.3;
        self.hold = if brakes { HOLDS } else { (self.hold - dt).max(0.0) };
        self.back = self.speed < if self.back { -0.1 } else { -0.3 };
    }
}

/// The nearest entity with [`Lamps`], from this one up: whose signals it shows.
pub fn owner(world: &World, e: Entity) -> Option<Entity> {
    std::iter::successors(Some(e), |e| world.parent(*e)).find(|e| world.has::<Lamps>(*e))
}

/// Which way a vehicle faces: as its model does, on it or below it.
fn stands(world: &World, e: Entity) -> M4 {
    let shows = |e: &Entity| world.get::<MeshRenderer>(*e).is_some_and(|m| m.model.is_some());
    let model = Some(e).filter(shows).or_else(|| world.children(e).iter().copied().find(shows));
    let (mut m, turned) = (world.world_matrix(e), world.world_matrix(model.unwrap_or(e)));
    m[2] = turned[2];
    m
}

/// One step of the game, after everything has moved.
pub fn step(world: &mut World, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    let all: Vec<(Entity, Lamps)> = world.query::<Lamps>().map(|(e, l)| (e, *l)).collect();
    for (e, lamps) in all {
        let old = world.get::<Running>(e).copied();
        let mut now = old.unwrap_or_default();
        now.count(&lamps, dt);
        if lamps.auto {
            now.motion.go(&stands(world, e), dt);
        } else {
            now.motion = Motion::default();
        }
        // Nothing is written while nothing happens.
        if old != Some(now) {
            world.insert(e, now);
        }
    }
}

/// What the lamps of a thing show at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// How much of each function is on, in the order of `LampFunction::ALL`;
    /// nothing of those that flash.
    on: [f32; LampFunction::ALL.len()],
    /// Whether a signal runs on the left and on the right.
    sides: [bool; 2],
    /// How far the lit part of an indicator reaches: all of it from 1 and
    /// its soft edge on. How bright that part is, 0 to 1.
    front: f32,
    level: f32,
    /// How far into their round emergency lights are, or `STILL`; none when
    /// they are off.
    round: Option<f32>,
    pub real_lights: bool,
    pub glare: f32,
}

/// What the lamps of an entity, or of what it is a part of, show now.
pub fn shown(world: &World, e: Entity) -> Option<Shown> {
    let e = owner(world, e)?;
    let lamps = world.get::<Lamps>(e)?;
    Some(Shown::new(lamps, world.get::<Running>(e)))
}

impl Shown {
    fn new(lamps: &Lamps, running: Option<&Running>) -> Self {
        let mut on = [0.0; LampFunction::ALL.len()];
        let mut set = |f: LampFunction, much: f32| on[f as usize] = much;
        let one = |yes: bool| if yes { 1.0 } else { 0.0 };
        let night = matches!(lamps.lights, Lights::Low | Lights::High);
        let motion = running.map(|r| r.motion).filter(|_| lamps.auto).unwrap_or_default();
        set(LampFunction::Day, one(lamps.lights != Lights::Off));
        set(LampFunction::Beam, one(night));
        set(LampFunction::High, one(lamps.lights == Lights::High));
        set(LampFunction::Fog, one(lamps.fog));
        set(LampFunction::Tail, one(night));
        set(LampFunction::Brake, lamps.brake.max(one(motion.hold > 0.0)));
        set(LampFunction::Reverse, one(lamps.reverse || motion.back));
        set(LampFunction::Engine, lamps.engine);

        let all = 1.0 + EDGE;
        // Where no time passes, as in the editor, a signal shows all lit.
        let counted = running.filter(|r| r.turn == lamps.turn && lamps.turn != Turn::Off);
        let (front, level) = counted.map_or((all, 1.0), |r| {
            let flash = 60.0 / lamps.rate;
            let lit = (r.phase * flash).min(LIT * flash);
            let front = if lamps.sweep > 0.0 { (lit / lamps.sweep).min(1.0) * all } else { all };
            let dark = if r.lit() { 0.0 } else { (r.phase - LIT) * flash };
            (front, (1.0 - dark / FALLS).clamp(0.0, 1.0))
        });
        let round = lamps.flash.then(|| running.map_or(STILL, |r| r.round));
        let Lamps { real_lights, glare, .. } = *lamps;
        Self { on, sides: lamps.turn.sides(), front, level, round, real_lights, glare }
    }

    /// The same as it looks while `dark` of the night is there, 0 to 1.
    /// Nothing in a picture can be brighter than white, so what is weak in
    /// the sun has to be darker there: a tail lamp next to a brake lamp.
    pub(crate) fn in_light(mut self, dark: f32) -> Self {
        self.on[LampFunction::Tail as usize] *= TAIL_BY_DAY + (1.0 - TAIL_BY_DAY) * dark;
        self
    }

    /// How much of a function is on, 0 to 1; of the indicators, on that side,
    /// how much of them is lit.
    pub fn much(&self, function: LampFunction, side: LampSide) -> f32 {
        if function != LampFunction::Turn {
            return self.on[function as usize];
        }
        if self.signals(side) { self.front.min(1.0) * self.level } else { 0.0 }
    }

    /// How bright an indicator on that side is, and how much of its strip is
    /// lit, from the inside out.
    pub(crate) fn runs(&self, side: LampSide) -> (f32, f32) {
        if self.signals(side) { (self.level, self.front) } else { (0.0, 0.0) }
    }

    /// Whether a signal runs there, lit or dark at this moment. A lamp without
    /// a side of its own only flashes when both sides do.
    pub(crate) fn signals(&self, side: LampSide) -> bool {
        let [left, right] = self.sides;
        match side {
            LampSide::Left => left,
            LampSide::Right => right,
            LampSide::Both => left && right,
        }
    }

    /// What a lamp gives without its signal: of each colour the most of all
    /// that is on.
    pub fn steady(&self, lamp: &Lamp) -> [f32; 3] {
        let mut sum = [0.0f32; 3];
        for (f, much) in LampFunction::ALL.into_iter().zip(self.on) {
            let light = lamp.gives(f).filter(|_| much > 0.0).unwrap_or_default();
            sum = std::array::from_fn(|k| sum[k].max(light[k] * much));
        }
        sum
    }

    /// While its signal runs, all along the strip: the light of the lit part,
    /// and up to where it is lit.
    pub fn signal(&self, lamp: &Lamp) -> Option<([f32; 3], f32)> {
        let light = lamp.gives(LampFunction::Turn).filter(|_| self.signals(lamp.side))?;
        Some((light.map(|v| v * self.level), self.front))
    }

    /// While it flashes as an emergency light: its light then, and how far
    /// into the round it is; over 1 all of it is lit.
    pub fn flash(&self, lamp: &Lamp) -> Option<([f32; 3], f32)> {
        lamp.gives(LampFunction::Flash).zip(self.round)
    }

    /// Whether an emergency light with this place in the round is lit; none
    /// when they are off.
    pub(crate) fn flashes(&self, place: f32) -> Option<bool> {
        let round = self.round?;
        let since = (round - place + NEAR).rem_euclid(1.0);
        Some(round >= STILL || BLINKS.iter().any(|b| b.contains(&since)))
    }
}

/// What scripts read: the component, and what its lamps do at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    pub lamps: Lamps,
    /// A flash of the signal is lit. It changes with each tick of the relay.
    pub lit: bool,
    /// How bright the brake lamps are and whether it shows that it reverses,
    /// with what `auto` adds.
    pub brake: f32,
    pub reverse: bool,
}

pub fn now(world: &World, e: Entity) -> Option<Now> {
    let e = owner(world, e)?;
    let lamps = *world.get::<Lamps>(e)?;
    let running = world.get::<Running>(e);
    let shown = Shown::new(&lamps, running);
    let much = |f| shown.much(f, LampSide::Both);
    Some(Now {
        lamps,
        lit: running.is_some_and(|r| r.turn == lamps.turn && r.lit()),
        brake: much(LampFunction::Brake),
        reverse: much(LampFunction::Reverse) > 0.0,
    })
}

/// Changes the lamps of an entity or of what it is a part of. False when
/// neither has any; an error when a value is not a sensible one.
pub fn change(
    world: &mut World,
    e: Entity,
    with: impl FnOnce(&Lamps) -> Result<Lamps, String>,
) -> Result<bool, String> {
    let Some(e) = owner(world, e) else { return Ok(false) };
    let Some(old) = world.get::<Lamps>(e).copied() else { return Ok(false) };
    let new = with(&old)?;
    new.check()?;
    if new != old {
        world.insert(e, new);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Transform;
    use LampFunction::{Beam, Brake, Day, Engine, Flash, Fog, High, Reverse, Tail};

    const DT: f32 = 1.0 / 60.0;

    fn car(lamps: Lamps) -> (World, Entity) {
        let mut w = World::new();
        let e = w.spawn();
        w.insert(e, Transform::default());
        w.insert(e, lamps);
        (w, e)
    }

    /// Every function, each with a light of its own.
    fn all(side: LampSide) -> Lamp {
        LampFunction::ALL
            .into_iter()
            .fold(Lamp::new(side), |l, f| l.with(f, [1.0 + f as u8 as f32, 0.5, 0.25]))
    }

    #[test]
    fn each_function_is_on_when_the_contract_says_so() {
        let base = Lamps::default();
        let on = |l: Lamps| -> Vec<LampFunction> {
            let s = Shown::new(&l, None);
            LampFunction::ALL.into_iter().filter(|f| s.much(*f, LampSide::Left) > 0.0).collect()
        };
        let lights = |lights| Lamps { lights, ..base };
        assert_eq!(on(lights(Lights::Off)), []);
        assert_eq!(on(lights(Lights::Day)), [Day]);
        assert_eq!(on(lights(Lights::Low)), [Day, Beam, Tail]);
        assert_eq!(on(lights(Lights::High)), [Day, Beam, High, Tail]);
        let off = lights(Lights::Off);
        assert_eq!(on(Lamps { fog: true, ..off }), [Fog]);
        assert_eq!(on(Lamps { brake: 0.5, ..off }), [Brake]);
        assert_eq!(on(Lamps { reverse: true, ..off }), [Reverse]);
        assert_eq!(on(Lamps { engine: 0.3, ..off }), [Engine]);
        assert_eq!(on(Lamps { turn: Turn::Left, ..off }), [LampFunction::Turn]);
        assert_eq!(on(Lamps { turn: Turn::Right, ..off }), []);

        // Of each colour the most, and brake lamps as bright as it brakes.
        let lamp =
            Lamp::new(LampSide::Both).with(Tail, [1.0, 0.2, 0.0]).with(Brake, [4.0, 0.1, 0.0]);
        let gives = |l: Lamps| Shown::new(&l, None).steady(&lamp);
        assert_eq!(gives(off), [0.0; 3]);
        assert_eq!(gives(lights(Lights::Low)), [1.0, 0.2, 0.0]);
        assert_eq!(gives(Lamps { brake: 0.5, ..lights(Lights::Low) }), [2.0, 0.2, 0.0]);
        assert_eq!(gives(Lamps { brake: 1.0, ..off }), [4.0, 0.1, 0.0]);
        let nozzle = Lamp::new(LampSide::Both).with(Engine, [8.0, 4.0, 1.0]);
        let burns = |engine| Shown::new(&Lamps { engine, ..off }, None).steady(&nozzle);
        assert_eq!((burns(0.0), burns(0.25)), ([0.0; 3], [2.0, 1.0, 0.25]));
    }

    /// Each light of a round is lit twice, shortly, and those half a round
    /// apart take turns.
    #[test]
    fn emergency_lights_take_turns() {
        let (mut w, e) = car(Lamps { flash: true, ..Lamps::default() });
        let blue = Lamp::new(LampSide::Both).with(Flash, [0.3, 1.0, 9.0]);
        let still = shown(&w, e).unwrap();
        assert_eq!([0.0, 0.5].map(|p| still.flashes(p)), [Some(true); 2], "where no time passes");
        assert!(still.flash(&blue).unwrap().1 > 1.0);
        let lit: Vec<[bool; 2]> = (0..96)
            .map(|_| {
                step(&mut w, DT);
                let s = shown(&w, e).unwrap();
                assert_eq!(s.flash(&blue).unwrap().0, [0.3, 1.0, 9.0]);
                [0.0, 0.5].map(|p| s.flashes(p).unwrap())
            })
            .collect();
        // A round is 48 steps: lit until step 4, and from 8 to 12.
        let steps = |k: usize| (0..48).filter(|i| lit[*i][k]).map(|i| i + 1).collect::<Vec<_>>();
        assert_eq!(steps(0), [1, 2, 3, 4, 8, 9, 10, 11, 12, 48]);
        assert_eq!(steps(1), [24, 25, 26, 27, 28, 32, 33, 34, 35, 36]);
        assert_eq!(lit[..48], lit[48..], "the next round is the same");
        assert!(lit.iter().all(|l| *l != [true; 2]), "never both");
        change(&mut w, e, |l| Ok(Lamps { flash: false, ..*l })).unwrap();
        step(&mut w, DT);
        let off = shown(&w, e).unwrap();
        assert_eq!((off.flash(&blue), off.flashes(0.0)), (None, None));
    }

    #[test]
    fn a_signal_belongs_to_its_side() {
        let runs = |turn| {
            let s = Shown::new(&Lamps { turn, ..Lamps::default() }, None);
            [LampSide::Left, LampSide::Right, LampSide::Both]
                .map(|side| s.signal(&all(side)).is_some())
        };
        assert_eq!(runs(Turn::Off), [false, false, false]);
        assert_eq!(runs(Turn::Left), [true, false, false]);
        assert_eq!(runs(Turn::Right), [false, true, false]);
        assert_eq!(runs(Turn::Hazard), [true, true, true]);
        // A lamp that has no indicator goes on as ever.
        let s = Shown::new(&Lamps { turn: Turn::Hazard, ..Lamps::default() }, None);
        let plain = Lamp::new(LampSide::Left).with(Day, [6.0; 3]);
        assert_eq!((s.signal(&plain), s.steady(&plain)), (None, [6.0; 3]));
    }

    /// 90 flashes a minute, lit for 55% of each, running outwards in 0.2 s
    /// and dark 60 ms after.
    #[test]
    fn a_flash_runs_outwards_and_falls_dark() {
        let (mut w, e) = car(Lamps { turn: Turn::Left, ..Lamps::default() });
        let lamp = all(LampSide::Left);
        let still = shown(&w, e).unwrap().signal(&lamp).unwrap();
        assert_eq!(still, ([8.0, 0.5, 0.25], 1.0 + EDGE), "all lit where no time passes");
        let flash: Vec<_> = (0..80)
            .map(|_| {
                step(&mut w, DT);
                let (light, front) = shown(&w, e).unwrap().signal(&lamp).unwrap();
                (now(&w, e).unwrap().lit, light[0] / 8.0, front)
            })
            .collect();
        // Step 1 is a sixtieth of a second into it.
        assert!(flash[0].0 && flash[0].1 == 1.0 && (flash[0].2 - 1.03 / 12.0).abs() < 1e-4);
        let runs = &flash[..12];
        assert!(runs.is_sorted_by(|a, b| a.2 < b.2), "outwards: {runs:?}");
        assert!((flash[11].2 - 1.03).abs() < 1e-4, "all lit after 0.2 s: {:?}", flash[11]);
        let lit: Vec<bool> = flash.iter().map(|f| f.0).collect();
        assert_eq!(lit.iter().position(|l| !l), Some(21), "22 sixtieths are 55% of 40");
        assert_eq!(lit[21..].iter().position(|l| *l), Some(18), "the next one starts after 40");
        assert_eq!(lit[..40].iter().filter(|l| **l).count(), 22);
        // The next flash is the same as the first, step by step.
        let same = |a: &(bool, f32, f32), b: &(bool, f32, f32)| {
            a.0 == b.0 && (a.1 - b.1).abs() < 1e-3 && (a.2 - b.2).abs() < 1e-3
        };
        assert!((0..39).all(|i| same(&flash[i], &flash[i + 40])));
        // Falling: less each step, and nothing from 60 ms on.
        assert!(flash[22].1 > 0.0 && flash[22].1 < flash[21].1, "{:?}", &flash[20..26]);
        assert!(flash[25..38].iter().all(|f| f.1 == 0.0), "{:?}", &flash[20..40]);

        // All at once without a sweep.
        let (mut w, e) = car(Lamps { turn: Turn::Hazard, sweep: 0.0, ..Lamps::default() });
        step(&mut w, DT);
        assert_eq!(shown(&w, e).unwrap().signal(&lamp).unwrap(), ([8.0, 0.5, 0.25], 1.03));
    }

    #[test]
    fn a_signal_starts_lit_and_two_runs_are_the_same() {
        let run = || {
            let (mut w, e) = car(Lamps::default());
            let turns = [
                (0, Turn::Off),
                (7, Turn::Left),
                (37, Turn::Right),
                (45, Turn::Hazard),
                (140, Turn::Off),
            ];
            (0..200)
                .map(|i| {
                    if let Some((_, turn)) = turns.iter().find(|(at, _)| *at == i) {
                        change(&mut w, e, |l| Ok(Lamps { turn: *turn, ..*l })).unwrap();
                    }
                    step(&mut w, DT);
                    (shown(&w, e).unwrap(), now(&w, e).unwrap().lit)
                })
                .collect::<Vec<_>>()
        };
        let first = run();
        assert_eq!(first, run());
        // 37 comes in the dark of a flash, 45 in the middle of a lit one.
        assert!(!first[36].1 && [7, 37, 45].iter().all(|i| first[*i].1), "each starts lit");
        assert!(first[45].0.front < first[44].0.front, "from the start again");
        assert!(first[140..].iter().all(|(s, lit)| !lit && s.sides == [false; 2]));
    }

    /// Drives as fast as `speed` says at each moment, and gives whether the
    /// brake and reversing lamps shine.
    fn drive(lamps: Lamps, seconds: f32, speed: impl Fn(f32) -> f32) -> Vec<(bool, bool)> {
        let (mut w, e) = car(lamps);
        let mut z = 0.0;
        (0..(seconds / DT) as usize)
            .map(|i| {
                z += speed(i as f32 * DT) * DT;
                w.insert(e, Transform { translation: [0.0, 0.0, z], ..Default::default() });
                step(&mut w, DT);
                let n = now(&w, e).unwrap();
                (n.brake > 0.0, n.reverse)
            })
            .collect()
    }

    #[test]
    fn brake_and_reversing_lamps_follow_from_the_motion() {
        let at = |s: f32| (s / DT) as usize;
        // Speeds up, drives on, coasts, brakes, stands.
        let speed = |t: f32| match t {
            t if t < 2.0 => t * 6.0,
            t if t < 3.0 => 12.0,
            t if t < 4.0 => 12.0 - (t - 3.0) * 0.6,
            t if t < 6.0 => (11.4 - (t - 4.0) * 5.7).max(0.0),
            _ => 0.0,
        };
        let seen = drive(Lamps::default(), 8.0, speed);
        assert!(seen[..at(4.0)].iter().all(|s| *s == (false, false)), "not while it drives on");
        assert!(seen[at(4.25)..at(5.9)].iter().all(|s| *s == (true, false)), "while it brakes");
        assert!(seen[at(6.8)..].iter().all(|s| *s == (false, false)), "not once it stands");

        let back = drive(Lamps::default(), 3.0, |t| if t < 1.0 { 0.0 } else { -2.0 });
        assert!(back[..at(1.0)].iter().all(|s| !s.1) && back[at(1.3)..].iter().all(|s| s.1));
        let own = drive(Lamps { auto: false, ..Lamps::default() }, 8.0, speed);
        assert!(own.iter().all(|s| *s == (false, false)), "without `auto` the game says so");
        // Set down elsewhere, it has not braked.
        let far =
            drive(Lamps::default(), 2.0, |t| if (t - 1.0).abs() < 0.5 * DT { 9000.0 } else { 0.0 });
        assert!(far.iter().all(|s| *s == (false, false)));
    }

    #[test]
    fn nothing_is_written_while_nothing_happens() {
        let (mut w, e) = car(Lamps { lights: Lights::High, ..Lamps::default() });
        let mut seen = crate::world::ChangeCursor::default();
        step(&mut w, DT);
        w.read_changes::<Running>(&mut seen);
        for _ in 0..30 {
            step(&mut w, DT);
        }
        assert_eq!(w.read_changes::<Running>(&mut seen), Default::default());
        assert!(change(&mut w, e, |l| Ok(*l)).unwrap());
        w.read_changes::<Lamps>(&mut seen);
        assert!(change(&mut w, e, |l| Ok(*l)).unwrap(), "the same again");
        assert_eq!(w.read_changes::<Lamps>(&mut seen), Default::default());
    }

    #[test]
    fn a_part_shows_what_the_whole_does() {
        let (mut w, truck) = car(Lamps { turn: Turn::Left, ..Lamps::default() });
        let trailer = w.spawn();
        w.set_parent(trailer, Some(truck), None).unwrap();
        assert_eq!(shown(&w, trailer), shown(&w, truck));
        let other = w.spawn();
        assert_eq!(shown(&w, other), None);
        assert_eq!(change(&mut w, other, |l| Ok(*l)), Ok(false));
        let refused = change(&mut w, trailer, |l| Ok(Lamps { brake: 2.0, ..*l }));
        assert_eq!(refused, Err("brake must be 0 to 1".into()));
    }
}
