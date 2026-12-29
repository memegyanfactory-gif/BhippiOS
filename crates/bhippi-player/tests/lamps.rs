//! The lamps of a vehicle in a running game (docs/vehicles/CONTRACT.md).
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::input::{ActionMap, DeviceEvent};
use bhippi_engine::lamps::{self, Lamps, Now, Turn};
use bhippi_engine::physics::{BodyKind, Collider, RigidBody};
use bhippi_engine::world::{Name, Transform, World};
use bhippi_player::runtime::Runtime;

/// It drives at 12 m/s, brakes from step 60 on and signals while E is held.
const DRIVE: &str = r#"
export function onUpdate(state: any, dt: number) {
  const car = engine.find("car")!, lamps = engine.lamps;
  state.speed = Math.max(0, (state.speed ?? 12) - (engine.frame() > 60 ? 6 * dt : 0));
  const t = engine.get(car, "transform")!;
  t.translation![2] += state.speed * dt;
  engine.set(car, "transform", t);
  lamps.turn(car, engine.input("right") ? "right" : "off");
  const now = lamps.get(car)!;
  if (now.lit !== state.lit) engine.log(`${engine.frame()} ${now.lit ? "tick" : "tock"}`);
  if ((now.braking > 0) !== state.braking) engine.log(`${engine.frame()} brakes ${now.braking}`);
  [state.lit, state.braking] = [now.lit, now.braking > 0];
}
"#;

/// The signal, its relay and the brake lamps go by the game's own time and
/// motion: the same each time it is played.
#[test]
fn a_car_signals_and_brakes_the_same_each_time() {
    let root = std::env::temp_dir().join(format!("bhippi-player-lamps-{}", std::process::id()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(root.join("scripts/drive.ts"), DRIVE).unwrap();
    let registry = bhippi_engine::registry();
    let drive = || {
        let mut w = World::new();
        let car = w.spawn();
        w.insert(car, Name("car".into()));
        w.insert(car, Transform::default());
        let shape =
            serde_json::json!({ "shape": { "type": "box", "half_extents": [0.9, 0.6, 2.2] } });
        w.insert(car, serde_json::from_value::<Collider>(shape).unwrap());
        w.insert(car, RigidBody { kind: BodyKind::Kinematic, ..Default::default() });
        w.insert(car, Lamps::default());
        let keys: ActionMap =
            serde_json::from_str(r#"{ "right": [ { "device": "key", "key": "e" } ] }"#).unwrap();
        let mut game = Runtime::start(&root, w, 1, Dimension::ThreeD, keys, false).unwrap();
        let mut said = game.step(&registry, 10, vec![], vec![]).unwrap().0;
        let down = DeviceEvent::KeyDown { key: "e".into() };
        said.extend(game.step(&registry, 100, vec![], vec![down]).unwrap().0);
        let during: Now = lamps::now(&game.sim.world, car).unwrap();
        let up = DeviceEvent::KeyUp { key: "e".into() };
        said.extend(game.step(&registry, 130, vec![], vec![up]).unwrap().0);
        (said, during, lamps::now(&game.sim.world, car).unwrap())
    };
    let (said, during, after) = drive();
    assert!(during.lamps.turn == Turn::Right && during.brake == 1.0, "{during:?}");
    assert!(after.lamps == Lamps::default() && !after.lit && after.brake == 0.0, "{after:?}");
    let steps = |word: &str| -> Vec<u32> {
        let of = |l: &String| Some(l.strip_suffix(word)?.trim().parse().unwrap());
        said.iter().filter_map(of).collect()
    };
    // 90 a minute are 40 steps each, of which 22 are lit. They are counted
    // from step 11 on, in which the key goes down; the script that signals
    // can hear the first of them one step later. The last is cut short by
    // letting go of the key.
    assert_eq!(steps("tick"), [12, 51, 91], "{said:?}");
    assert_eq!(steps("tock"), [1, 33, 73, 111], "{said:?}");
    let brakes = [steps("brakes 1"), steps("brakes 0")].concat();
    assert!(
        (62..80).contains(&brakes[0]) && (180..215).contains(brakes.last().unwrap()),
        "{said:?}"
    );
    assert_eq!(drive(), (said, during, after));
    std::fs::remove_dir_all(root).ok();
}
