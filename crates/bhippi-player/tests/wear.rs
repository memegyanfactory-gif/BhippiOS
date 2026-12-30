//! Live wear in a running game (engine plan G3.48c).
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::input::ActionMap;
use bhippi_engine::physics::{BodyKind, Collider, RigidBody};
use bhippi_engine::wear::{Ground, GroundKind, Wear};
use bhippi_engine::world::{Name, Transform, World};
use bhippi_player::runtime::Runtime;

const DRIVE: &str = r#"
export function onUpdate(state: any, dt: number) {
  const car = engine.find("car")!, t = engine.get(car, "transform")!;
  t.translation![2] += 20 * dt;
  engine.set(car, "transform", t);
  if (engine.frame() === 200) engine.log("mud " + engine.wear.levels(car)!.mud.toFixed(1));
}
"#;

/// A car driven over mud by a script gets muddy by itself, step by step the
/// same each time.
#[test]
fn a_drive_through_mud_makes_a_car_muddy() {
    let root = std::env::temp_dir().join(format!("bhippi-player-wear-{}", std::process::id()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(root.join("scripts/drive.ts"), DRIVE).unwrap();
    let registry = bhippi_engine::registry();
    let drive = || {
        let mut w = World::new();
        let solid = |half: [f32; 3]| -> Collider {
            serde_json::from_value(serde_json::json!({
                "shape": { "type": "box", "half_extents": half }
            }))
            .unwrap()
        };
        let at = |y: f32| Transform { translation: [0.0, y, 0.0], ..Default::default() };
        let ground = w.spawn();
        w.insert(ground, at(-0.5));
        w.insert(ground, solid([100.0, 0.5, 200.0]));
        w.insert(ground, Ground { kind: GroundKind::Mud });
        let car = w.spawn();
        w.insert(car, Name("car".into()));
        w.insert(car, at(0.7));
        w.insert(car, solid([0.9, 0.6, 2.2]));
        w.insert(car, RigidBody { kind: BodyKind::Kinematic, ..Default::default() });
        w.insert(car, Wear::default());
        let (three, keys) = (Dimension::ThreeD, ActionMap::default());
        let mut game = Runtime::start(&root, w, 1, three, keys, false).unwrap();
        let (logs, _) = game.step(&registry, 240, vec![], vec![]).unwrap();
        (logs, *game.sim.world.get::<Wear>(car).unwrap())
    };
    let (logs, wear) = drive();
    assert!((0.55..0.7).contains(&wear.mud) && wear.water > 0.4, "80 m of mud: {wear:?}");
    assert_eq!(logs, ["mud 0.6"], "the script reads it");
    assert_eq!(drive(), (logs, wear));
    std::fs::remove_dir_all(root).ok();
}
