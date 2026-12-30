//! Walks through a building as a game does: opens its doors, looks for every
//! place one gets to on foot, and tells which floors, doors, drawers, seats
//! and finds that are.
//!
//! `cargo run -p bhippi-engine --example walk_house -- house.glb [more.glb]`
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;

use bhippi_engine::anim::Rigs;
use bhippi_engine::land::close::{self, Close};
use bhippi_engine::land::{Landscape, solid};
use bhippi_engine::moves;
use bhippi_engine::physics::{BodyKind, Character, Collider, Physics3d, RigidBody, Shape};
use bhippi_engine::world::{Transform, World};
use bhippi_engine::{places, render::math};

/// From the middle of who walks to the soles, and the size of a cell.
const FEET: f32 = 0.86;
const CELL: f32 = 0.35;
const DT: f32 = 1.0 / 60.0;

fn main() {
    for file in std::env::args().skip(1) {
        if let Err(e) = walk(Path::new(&file)) {
            println!("{file}: {e}");
        }
    }
}

fn walk(file: &Path) -> Result<(), String> {
    let id = file.file_stem().and_then(|n| n.to_str()).ok_or("no name")?;
    let since = std::time::Instant::now();
    let dir = std::env::temp_dir().join(format!("walk-{}-{id}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets/pieces")).map_err(|e| e.to_string())?;
    let to = dir.join("assets/pieces").join(format!("{id}.glb"));
    std::fs::copy(file, &to).map_err(|e| e.to_string())?;
    let text = format!(
        r#"{{"size":[400,400],"ground":{{"step":100}},"sets":[{{"id":"{id}","at":[[0,0,0]]}}]}}"#
    );
    std::fs::write(dir.join("town.json"), text).map_err(|e| e.to_string())?;
    let mut world = World::default();
    let ground = world.spawn();
    world.insert(ground, Landscape { file: "town.json".into(), ..Landscape::default() });
    let mut rigs = Rigs::new(&dir);
    let (mut physics, mut close) = (Physics3d::default(), Close::default());
    solid::under(&world, &dir, &mut physics);
    let model = bhippi_formats::read_parts(&to).map_err(|e| e.to_string())?;
    let all = model.meshes.iter().flat_map(|m| m.positions.iter().copied());
    let (lo, hi) = all.fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), p| {
        ([0, 1, 2].map(|k| a[k].min(p[k])), [0, 1, 2].map(|k| b[k].max(p[k])))
    });
    // Who walks begins in front of it.
    let who = world.spawn();
    let start = [(lo[0] + hi[0]) * 0.5, FEET + 0.06, hi[2] + 1.0];
    world.insert(who, Transform { translation: start, ..Transform::default() });
    world.insert(who, RigidBody { kind: BodyKind::Kinematic, ..RigidBody::default() });
    let shape = Shape::Capsule { half_height: 0.56, radius: 0.3 };
    let collider = Collider { shape, friction: 0.0, restitution: 0.0, density: 1.0, sensor: false };
    world.insert(who, collider);
    let speed = 3.2;
    world.insert(who, Character { speed, step_height: 0.32, ..Character::default() });
    let mut steps = |world: &mut World, physics: &mut Physics3d, n: usize| {
        for _ in 0..n {
            solid::under(world, &dir, physics);
            close.step(world, &mut rigs, physics, true);
            physics.step(world, DT);
            moves::step(world, &mut rigs, DT);
        }
    };
    steps(&mut world, &mut physics, 40);
    let opens = close::near(&world, start, 500.0);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for part in &opens {
        *kinds.entry(&part.label).or_default() += 1;
    }
    // Every door is opened: as far as one would push it.
    let doors = |l: &str| ["door", "gate"].iter().any(|d| l.to_lowercase().contains(d));
    for part in opens.iter().filter(|p| doors(&p.label)) {
        let [a, b] = part.ends;
        let wide = if b.abs() >= a.abs() { b } else { a };
        let e = world.entity(part.id).ok_or("it is gone")?;
        moves::set(&mut world, e, &part.part, Some(wide), Some(0.2)).map_err(|e| e.to_string())?;
    }
    steps(&mut world, &mut physics, 40);
    let ready = since.elapsed().as_secs_f32();
    // Every place one gets to from there.
    let cell = |p: [f32; 3]| {
        let y = ((p[1] - FEET) / 0.5).round() as i32;
        ((p[0] / CELL).round() as i32, y, (p[2] / CELL).round() as i32)
    };
    let mut seen: HashMap<(i32, i32, i32), [f32; 3]> = HashMap::new();
    let mut open = VecDeque::from([start]);
    seen.insert(cell(start), start);
    while let Some(from) = open.pop_front() {
        for k in 0..8 {
            let (sin, cos) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let mut at = from;
            let mut fall = 0.0f32;
            let long = CELL * if k % 2 == 1 { std::f32::consts::SQRT_2 } else { 1.0 };
            for _ in 0..(long / (speed * DT)).ceil() as usize {
                fall -= 9.81 * DT;
                let way = [sin * speed * DT, fall * DT, cos * speed * DT];
                let Some((to, stands)) = physics.would_walk(&world, who, at, way, DT) else {
                    break;
                };
                at = to;
                if stands {
                    fall = 0.0;
                }
            }
            let inside = (0..3).step_by(2).all(|k| at[k] > lo[k] - 1.5 && at[k] < hi[k] + 1.5);
            if !inside || at[1] < -1.0 || seen.contains_key(&cell(at)) {
                continue;
            }
            seen.insert(cell(at), at);
            open.push_back(at);
        }
    }
    // The floors: heights at which much of it lies.
    let mut floors: BTreeMap<i32, usize> = BTreeMap::new();
    for p in seen.values().filter(|p| {
        p[0] > lo[0] + 0.3 && p[0] < hi[0] - 0.3 && p[2] > lo[2] + 0.3 && p[2] < hi[2] - 0.3
    }) {
        *floors.entry(((p[1] - FEET) * 10.0).round() as i32).or_default() += 1;
    }
    let area = |n: usize| n as f32 * CELL * CELL;
    let told: Vec<String> = floors
        .iter()
        .filter(|(_, n)| area(**n) > 3.0)
        .map(|(y, n)| format!("{:.1} m: {:.0} m²", *y as f32 / 10.0, area(*n)))
        .collect();
    println!(
        "{id}: {:.1} × {:.1} × {:.1} m, ready in {ready:.1} s, walked in {:.1} s",
        hi[0] - lo[0],
        hi[1] - lo[1],
        hi[2] - lo[2],
        since.elapsed().as_secs_f32() - ready
    );
    println!("  floors one gets to: {}", told.join(", "));
    let near = |at: [f32; 3]| {
        seen.values().any(|p| {
            let off = math::sub([p[0], p[1] - FEET, p[2]], at);
            (off[0] * off[0] + off[2] * off[2]).sqrt() < 1.1 && (-2.1..0.6).contains(&off[1])
        })
    };
    let mut usable: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    let listed = places::of_model(&to);
    let mut far = Vec::new();
    for p in &listed.places {
        let of = usable.entry(&p.kind).or_default();
        of[1] += 1;
        if near(p.at) { of[0] += 1 } else { far.push(format!("{} {:?}", p.kind, p.at)) }
    }
    let told: Vec<String> =
        usable.iter().map(|(k, [a, all])| format!("{k} {a} of {all}")).collect();
    println!("  places in reach: {}", told.join(", "));
    if !far.is_empty() {
        println!("  out of reach: {}", far[..far.len().min(8)].join("; "));
    }
    let told: Vec<String> = kinds.iter().map(|(k, n)| format!("{n} {k}")).collect();
    println!("  opens: {}", told.join(", "));
    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}
