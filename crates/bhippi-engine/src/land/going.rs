//! What goes on in a world from a file while a game runs: the clock of the
//! day, what drives, flies and sails on its ways, and their lamps as soon as
//! it gets dark.

use super::{Land, Landscape, Rides, Way, height_over};
use crate::anim::Rigs;
use crate::day::Day;
use crate::lamps::{Lamps, Lights};
use crate::moves::Moves;
use crate::physics::Character;
use crate::render::MeshRenderer;
use crate::render::math::{self, M4, V3};
use crate::world::{Entity, Name, Transform, World};

/// Between the front wheels and the rear ones, metres: near enough for how
/// far they are turned.
const WHEELS: f32 = 3.0;
/// How fast drivers pick up speed, how hard they brake, and how hard a bend
/// may press them aside, in metres a second each second.
const PICKS_UP: f32 = 1.9;
const BRAKES: f32 = 3.2;
const ASIDE: f32 = 2.6;
/// Metres they leave to what stands before them.
const LEAVES: f32 = 2.2;
/// Seconds after which one that waits goes on all the same.
const PATIENCE: f32 = 9.0;

/// One step of the game.
pub fn step(world: &mut World, rigs: &Rigs, dt: f32) {
    let day = world.query::<Day>().next().map(|(e, d)| (e, d.clone()));
    let mut dark = false;
    if let Some((e, mut day)) = day {
        if day.speed != 0.0 && dt > 0.0 {
            day.go(dt);
            world.insert(e, day.clone());
        }
        let light = day.light();
        dark = light.night > 0.25 || day.rain > 0.6;
    }
    let Some((e, mut of)) = world.query::<Landscape>().next().map(|(e, l)| (e, l.clone())) else {
        return;
    };
    // What is wrong with its file is told by who draws it.
    let Ok(land) = Land::load(rigs.project(), &of.file) else { return };
    if world.query::<Rides>().next().is_none() {
        for (i, way) in land.moving.iter().enumerate() {
            let e = world.spawn();
            world.insert(e, Name(format!("{} {}", way.id, i + 1)));
            let kind = Going::of(&land, way);
            let speed = if kind == Going::Rolls { 0.0 } else { way.speed };
            let metres = way.start;
            world.insert(e, Rides { way: i, kind, metres, speed, waits: 0.0, size: None });
        }
    }
    // It gets its model as soon as there is one.
    let made = land.made(rigs.project(), &of);
    let bare: Vec<_> = world
        .query::<Rides>()
        .filter(|(e, _)| world.get::<Lamps>(*e).is_none())
        .filter_map(|(e, r)| Some((e, *r, land.moving.get(r.way)?)))
        .filter(|(_, _, way)| made.has(&way.id))
        .collect();
    for (e, rides, way) in bare {
        let file = format!("{}/{}.glb", of.pieces, way.id);
        let size = super::solid::size(rigs.project(), &file);
        let model = Some(file);
        world.insert(e, MeshRenderer { model, paint: way.paint, ..Default::default() });
        world.insert(e, Moves { auto: true, ..Moves::default() });
        world.insert(e, Lamps::default());
        world.insert(e, Rides { size, ..rides });
    }
    if dt > 0.0 {
        of.time += dt;
        world.insert(e, of.clone());
    }
    let mut all: Vec<_> = world.query::<Rides>().map(|(e, r)| (e, *r)).collect();
    if dt > 0.0 {
        drive(world, &land, &mut all, dt);
    }
    for (i, (e, rides)) in all.into_iter().enumerate() {
        let Some(way) = land.moving.get(rides.way) else { continue };
        world.insert(e, rides);
        let bend = way.bend(rides.metres);
        let over = height_over(&land, way.at(rides.metres).0);
        let m = match rides.size {
            Some([_, half]) if rides.kind == Going::Rolls => way.held(rides.metres, half[2] * 0.6),
            _ => rides.kind.stands(way, rides.metres, bend, of.time, over, i as f32),
        };
        let (translation, rotation, _) = bhippi_formats::pose::decompose(&m);
        world.insert(e, Transform { translation, rotation, scale: [1.0; 3] });
        let flies = rides.kind == Going::Flies;
        // Not finer than one sees it, so that it is not told anew each time.
        let steer = if flies { 0.0 } else { (WHEELS * bend).atan().to_degrees() };
        let steer = (steer * 4.0).round() / 4.0;
        let engine = if flies || rides.kind == Going::Floats { 1.0 } else { 0.0 };
        if world.get::<Moves>(e).is_some_and(|m| m.steer != steer || m.engine != engine) {
            let old = world.get::<Moves>(e).cloned().unwrap_or_default();
            world.insert(e, Moves { steer, engine, ..old });
        }
        let lights = if dark { Lights::Low } else { Lights::Day };
        let engine = if flies { 0.55 } else { 0.0 };
        if world.get::<Lamps>(e).is_some_and(|l| l.lights != lights || l.engine != engine) {
            let old = world.get::<Lamps>(e).cloned().unwrap_or_default();
            world.insert(e, Lamps { lights, engine, flash: flies, ..old });
        }
    }
}

/// What takes up room on the ground: where it is and which way it looks, and
/// half its length and width.
struct Stands {
    at: V3,
    on: V3,
    half: [f32; 2],
}

impl Stands {
    /// How far a place is from its middle line.
    fn aside(&self, p: V3) -> f32 {
        let off = math::sub(p, self.at);
        let along = (off[0] * self.on[0] + off[2] * self.on[2]).clamp(-self.half[0], self.half[0]);
        (off[0] - self.on[0] * along).hypot(off[2] - self.on[2] * along)
    }
}

/// How far everything gets in `dt`: slower in bends and behind others, and it
/// stops for who stands on the road.
fn drive(world: &World, land: &Land, all: &mut [(Entity, Rides)], dt: f32) {
    let mut there: Vec<Stands> = Vec::new();
    for (_, r) in all.iter().filter(|(_, r)| r.kind == Going::Rolls) {
        let Some(way) = land.moving.get(r.way) else { continue };
        let (at, on) = way.at(r.metres);
        let half = r.size.map_or([2.2, 0.95], |[_, half]| [half[2], half[0].min(1.6)]);
        there.push(Stands { at, on, half });
    }
    let cars = there.len();
    for (e, _) in world.query::<Character>() {
        let m = world.world_matrix(e);
        there.push(Stands { at: [m[3][0], m[3][1], m[3][2]], on: [0.0; 3], half: [0.0, 0.45] });
    }
    let mut own = 0;
    for (_, r) in all.iter_mut() {
        let Some(way) = land.moving.get(r.way) else { continue };
        if r.kind != Going::Rolls {
            (r.speed, r.metres) = (way.speed, r.metres + way.speed * dt);
            continue;
        }
        let me = own;
        own += 1;
        let [long, wide] = there[me].half;
        let mut to = way.speed;
        for ahead in [0.0, 5.0, 10.0] {
            to = to.min((ASIDE / way.bend(r.metres + ahead).abs().max(1e-4)).sqrt());
        }
        // The first place on its way where something is.
        let reach = r.speed * r.speed / (2.0 * BRAKES) + LEAVES + 6.0;
        let near = |s: &Stands| {
            let off = math::sub(s.at, there[me].at);
            off[0].hypot(off[2]) < reach + long + s.half[0] + 3.0 && off[1].abs() < 5.0
        };
        let others: Vec<&Stands> = (there.iter().enumerate())
            .filter(|(i, s)| *i != me && near(s))
            .map(|(_, s)| s)
            .collect();
        let mut room = f32::MAX;
        if !others.is_empty()
            && (way.closed || r.metres.rem_euclid(way.length()) + reach < way.length())
        {
            let mut d = long + 0.5;
            while d < long + reach && room == f32::MAX {
                let p = way.at(r.metres + d).0;
                if others.iter().any(|s| s.aside(p) < wide + s.half[1] + 0.25) {
                    room = d - long;
                }
                d += 1.0;
            }
        }
        if room < f32::MAX && r.waits < PATIENCE {
            to = to.min((2.0 * BRAKES * (room - LEAVES).max(0.0)).sqrt());
        }
        // Whoever has waited too long goes on until the way is free again.
        r.waits = match room == f32::MAX {
            true => 0.0,
            false if r.speed < 0.3 || r.waits >= PATIENCE => r.waits + dt,
            false => r.waits,
        };
        r.speed += (to - r.speed).clamp(-2.0 * BRAKES * dt, PICKS_UP * dt);
        r.metres += r.speed * dt;
    }
    debug_assert_eq!(own, cars);
}

/// How something goes along its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Going {
    /// On wheels, or on rails.
    #[default]
    Rolls,
    /// It leans into its bends.
    Flies,
    /// The waves rock it.
    Floats,
}

impl Going {
    /// By where its way leads: high over the ground, or over water.
    fn of(land: &Land, way: &Way) -> Self {
        const PLACES: usize = 24;
        let (mut high, mut wet) = (0, 0);
        for i in 0..PLACES {
            let at = way.at(way.length() * i as f32 / PLACES as f32).0;
            high += usize::from(height_over(land, at) > 8.0);
            let bed = land.ground.height(at[0], at[2]);
            wet +=
                usize::from(land.water.is_some_and(|w| bed < w - 0.3 && (at[1] - w).abs() < 3.0));
        }
        if high * 3 > PLACES {
            Self::Flies
        } else if wet * 2 > PLACES {
            Self::Floats
        } else {
            Self::Rolls
        }
    }

    /// Its place after so many metres, with what the air or the water does to
    /// it. `over` is how high it is over what lies below it.
    fn stands(self, way: &Way, metres: f32, bend: f32, time: f32, over: f32, own: f32) -> M4 {
        let m = way.matrix(metres);
        let (lean, nod, lift) = match self {
            Self::Rolls => (0.0, 0.0, 0.0),
            Self::Flies => {
                // As far as it takes to stay in the bend, once it is well up.
                let lean = (way.speed * way.speed * bend / 9.81).atan().clamp(-0.9, 0.9);
                (lean * ((over - 3.0) / 12.0).clamp(0.0, 1.0), 0.0, 0.0)
            }
            Self::Floats => {
                let t = time + own * 2.3;
                let roll = (t * 0.83).sin() * 0.022 + (t * 1.37).sin() * 0.010;
                let heel = (way.speed * way.speed * bend / 9.81).atan().clamp(-0.6, 0.6) * 0.22;
                let fast = (way.speed / 12.0).clamp(0.0, 1.0) * 0.045;
                (roll - heel, (t * 0.71).sin() * 0.011 - fast, (t * 0.9).sin() * 0.05)
            }
        };
        if self == Self::Rolls {
            return m;
        }
        let turn = |a: V3, b: V3, by: f32| {
            let (s, c) = by.sin_cos();
            math::add(math::scale(a, c), math::scale(b, s))
        };
        let axis = |k: usize| [m[k][0], m[k][1], m[k][2]];
        let (side, up, on) = (axis(0), axis(1), axis(2));
        // To the left where it bends to the left; then the bow.
        let (side, up) = (turn(side, math::scale(up, -1.0), lean), turn(up, side, lean));
        let (up, on) = (turn(up, on, nod), turn(on, math::scale(up, -1.0), nod));
        let row = |v: V3| [v[0], v[1], v[2], 0.0];
        [row(side), row(up), row(on), [m[3][0], m[3][1] + lift, m[3][2], 1.0]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORLD: &str = r##"{ "name": "Small", "size": [400, 400], "water": 0,
      "ground": { "step": 200, "heights": [2,2,2, 2,2,2, -9,-9,-9], "paint": [{"kind": "lawn"}] },
      "sets": [],
      "moving": [
        {"id": "taxi", "p": [[-50,-100],[50,-100],[50,-50],[-50,-50]], "speed": 10, "loop": true, "color": "#ff0000"},
        {"id": "plane", "p": [[-50,60,-50],[50,60,-50],[50,60,50],[-50,60,50]], "speed": 40, "loop": true},
        {"id": "boat", "p": [[-90,0,150],[90,0,150],[90,0,190],[-90,0,190]], "speed": 5, "loop": true}
      ], "views": [] }"##;

    #[test]
    fn what_moves_drives_flies_and_floats_and_has_its_lamps_on_at_night() {
        let dir = std::env::temp_dir().join(format!("bhippi-going-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets/pieces")).unwrap();
        std::fs::write(dir.join("w.json"), WORLD).unwrap();
        for id in Land::read(WORLD).unwrap().pieces() {
            std::fs::write(dir.join(format!("assets/pieces/{id}.glb")), "a model").unwrap();
        }
        let mut world = World::default();
        let ground = world.spawn();
        world.insert(ground, Landscape { file: "w.json".into(), ..Landscape::default() });
        let day = world.spawn();
        world.insert(day, Day { hour: 12.0, ..Day::default() });
        let rigs = Rigs::new(&dir);
        step(&mut world, &rigs, 0.0);
        let all: Vec<_> = world.query::<Rides>().map(|(e, r)| (e, *r)).collect();
        assert_eq!(
            all.iter().map(|r| r.1.kind).collect::<Vec<_>>(),
            [Going::Rolls, Going::Flies, Going::Floats]
        );
        let [taxi, plane, boat] = [0, 1, 2].map(|i| all[i].0);
        assert_eq!(world.get::<MeshRenderer>(taxi).unwrap().paint, Some([1.0, 0.0, 0.0]));
        assert_eq!(world.get::<Lamps>(taxi).unwrap().lights, Lights::Day);
        let place = |w: &World, e| w.get::<Transform>(e).unwrap().translation;
        assert_eq!(place(&world, taxi)[1], 2.0, "on the ground");
        let before = place(&world, taxi);
        let (mut lean, mut steer, mut rock) = (0f32, 0f32, 0f32);
        for _ in 0..600 {
            step(&mut world, &rigs, 1.0 / 60.0);
            let up = world.world_matrix(plane)[1];
            lean = lean.max(up[0].hypot(up[2]));
            steer = steer.max(world.get::<Moves>(taxi).unwrap().steer.abs());
            rock = rock.max(world.world_matrix(boat)[0][1].abs());
        }
        // All bends of the ways go to the right.
        assert!(lean > 0.3, "the aircraft leans: {lean}");
        assert!((5.0..40.0).contains(&steer), "{steer}");
        assert!((0.005..0.18).contains(&rock), "{rock}");
        let gone = math::sub(place(&world, taxi), before);
        assert!(math::dot(gone, gone) > 100.0);
        world.insert(day, Day { hour: 23.0, ..Day::default() });
        step(&mut world, &rigs, 1.0 / 60.0);
        assert_eq!(world.get::<Lamps>(taxi).unwrap().lights, Lights::Low);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn it_stops_for_others_and_for_who_stands_on_the_road() {
        let text = r##"{ "size": [400, 400], "ground": { "step": 400, "heights": [0,0,0,0] },
          "moving": [
            {"id": "bus", "p": [[-190,0,0],[190,0,0]], "speed": 4, "start": 60},
            {"id": "taxi", "p": [[-190,0,0],[190,0,0]], "speed": 14, "start": 20},
            {"id": "other", "p": [[190,0,-3.5],[-190,0,-3.5]], "speed": 10, "start": 20} ] }"##;
        let land = Land::read(text).unwrap();
        let mut world = World::default();
        let who = world.spawn();
        world.insert(who, Transform { translation: [120.0, 0.9, 0.0], ..Default::default() });
        world.insert(who, Character::default());
        let mut all: Vec<_> = (0..3)
            .map(|way| {
                let e = world.spawn();
                let metres = land.moving[way].start;
                (e, Rides { way, kind: Going::Rolls, metres, speed: 0.0, waits: 0.0, size: None })
            })
            .collect();
        let mut least = f32::MAX;
        for _ in 0..60 * 24 {
            drive(&world, &land, &mut all, 1.0 / 60.0);
            least = least.min(all[0].1.metres - all[1].1.metres);
        }
        // The taxi has caught up, and stays behind the bus.
        assert!((6.6..14.0).contains(&least), "{least}");
        assert!(all[2].1.metres > 200.0, "the other side of the road is free: {}", all[2].1.metres);
        for _ in 0..60 * 40 {
            drive(&world, &land, &mut all, 1.0 / 60.0);
            if all[0].1.waits > 1.0 {
                break;
            }
        }
        let front = all[0].1.metres - 190.0 + 2.2;
        assert!((112.0..119.6).contains(&front), "it stands before who is there: {front}");
        world.despawn(who);
        for _ in 0..60 * 5 {
            drive(&world, &land, &mut all, 1.0 / 60.0);
        }
        assert!(all[0].1.speed > 3.0, "and goes on: {:?}", all[0].1);
    }

    #[test]
    fn it_leans_to_the_side_it_turns_to() {
        // Ahead is +z, so left is +x.
        let way = Way::of_points(&[[0.0, 50.0, 0.0], [0.0, 50.0, 100.0], [100.0, 50.0, 100.0]]);
        let metres = way.length() / 2.0;
        let bend = way.bend(metres);
        assert!(bend > 0.0, "it turns to the left: {bend}");
        let m = Going::Flies.stands(&way, metres, bend, 0.0, 50.0, 0.0);
        let (side, up) = (way.matrix(metres)[0], m[1]);
        assert!(math::dot([up[0], up[1], up[2]], [side[0], side[1], side[2]]) > 0.05);
        for (a, b) in [(0, 1), (1, 2), (0, 2)] {
            let d: f32 = (0..3).map(|k| m[a][k] * m[b][k]).sum();
            assert!(d.abs() < 1e-5);
        }
    }
}
