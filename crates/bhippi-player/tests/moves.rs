//! The moving parts of a vehicle in a running game ("Parts that move" in
//! docs/vehicles/CONTRACT.md).
use bhippi_engine::anim::Rigs;
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::input::{ActionMap, DeviceEvent};
use bhippi_engine::moves::{self, Moves, Now};
use bhippi_engine::render::MeshRenderer;
use bhippi_engine::world::{Name, Transform, World};
use bhippi_player::runtime::Runtime;

/// Six metres in a second, then the ramp opens in another.
const DRIVE: &str = r#"
export function onStart(state: any) {
  const parts = engine.moves.get(engine.find("van")!)!;
  engine.log(Object.entries(parts.ends).map(([name, ends]) => `${name} ${ends}`).join(", "));
  state.open = parts.ends.Ramp[1];
}
export function onUpdate(state: any, dt: number) {
  const van = engine.find("van")!, moves = engine.moves, n = (state.n = (state.n ?? 0) + 1);
  const t = engine.get(van, "transform")!;
  if (n <= 60) t.translation![2] += 6 * dt;
  engine.set(van, "transform", t);
  moves.steer(van, 20 * engine.input("steer"));
  if (n === 61) moves.set(van, "ramp", state.open, 1);
  if (n % 15 === 0) engine.log(`${n} ${moves.get(van)!.now.Ramp.toFixed(1)}`);
}
"#;

/// Four wheels, each a triangle that reaches 0.3 m from its axle, and a ramp.
fn van() -> String {
    let corners: [f32; 9] = [0., -0.3, 0., 0., 0.3, 0., 0., 0., 0.3];
    let hex: String = corners
        .iter()
        .flat_map(|f| f.to_le_bytes())
        .fold(String::new(), |s, b| s + &format!("%{b:02x}"));
    let wheels = [("fl", 0.8, 1.5), ("fr", -0.8, 1.5), ("rl", 0.8, -1.5), ("rr", -0.8, -1.5)]
        .map(|(at, x, z)| {
            format!(r#"{{ "name": "wheel_{at}", "mesh": 0, "translation": [{x}, 0.3, {z}] }}"#)
        })
        .join(", ");
    format!(
        r#"{{ "asset": {{ "version": "2.0" }}, "scene": 0, "scenes": [{{ "nodes": [0] }}],
        "nodes": [{{ "name": "body", "children": [1, 2, 3, 4, 5] }}, {wheels},
            {{ "name": "ramp", "mesh": 0, "translation": [0, 0.5, -2.2], "extras": {{ "dynamic": {{ "move": {{
                "kind": "turn", "axis": [1, 0, 0], "range": [0, 100], "name": "Ramp" }} }} }} }}],
        "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }} }}] }}],
        "buffers": [{{ "uri": "data:application/octet-stream,{hex}", "byteLength": 36 }}],
        "bufferViews": [{{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }}],
        "accessors": [{{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
            "min": [0, -0.3, 0], "max": [0, 0.3, 0.3] }}] }}"#
    )
}

/// A script knows from the start what can move, takes it there in the time
/// it says and steers, and the wheels roll as far as the van went: the same
/// each time it is played.
#[test]
fn a_van_rolls_steers_and_opens_its_ramp_the_same_each_time() {
    let root = std::env::temp_dir().join(format!("bhippi-player-moves-{}", std::process::id()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(root.join("scripts/drive.ts"), DRIVE).unwrap();
    std::fs::write(root.join("van.gltf"), van()).unwrap();
    let registry = bhippi_engine::registry();
    let rig = Rigs::new(&root).get("van.gltf").unwrap();
    let drive = || {
        let mut w = World::new();
        let van = w.spawn();
        w.insert(van, Name("van".into()));
        w.insert(van, Transform::default());
        w.insert(van, MeshRenderer { model: Some("van.gltf".into()), ..Default::default() });
        w.insert(van, Moves::default());
        let keys: ActionMap =
            serde_json::from_str(r#"{ "steer": [ { "device": "key", "key": "a" } ] }"#).unwrap();
        let mut game = Runtime::start(&root, w, 1, Dimension::ThreeD, keys, false).unwrap();
        let mut said = game.step(&registry, 60, vec![], vec![]).unwrap().0;
        // How far round about the axle, and how far to the side, a wheel is.
        let wheel = |game: &Runtime, name: &str| {
            let all = moves::shifts(&game.sim.world, van, &rig);
            let m = all[rig.bones.iter().position(|b| b.name == name).unwrap()].unwrap();
            [m[1][2].atan2(m[1][1]), (-m[0][2]).atan2(m[0][0])].map(f32::to_degrees)
        };
        let rolled = wheel(&game, "wheel_rl");
        let down = DeviceEvent::KeyDown { key: "a".into() };
        said.extend(game.step(&registry, 75, vec![], vec![down]).unwrap().0);
        let steered = ["wheel_fl", "wheel_fr", "wheel_rr"].map(|name| wheel(&game, name)[1]);
        (said, rolled, steered, moves::now(&game.sim.world, van).unwrap())
    };
    let (said, rolled, steered, now) = drive();
    assert_eq!(said[0], "Ramp 0,100, wheel_fl 0,1, wheel_fr 0,1, wheel_rl 0,1, wheel_rr 0,1");
    // The ramp sets off gently on step 61, and comes to rest gently.
    let ramp = ["75 13.8", "90 47.5", "105 82.5", "120 99.9", "135 100.0"];
    assert_eq!(said[1..5], ["15 0.0", "30 0.0", "45 0.0", "60 0.0"]);
    assert_eq!(said[5..], ramp);
    // 6 m on a tyre of 1.885 m round: three times and 66 degrees.
    assert!((rolled[0] - 65.9).abs() < 0.5 && rolled[1].abs() < 0.1, "{rolled:?}");
    assert!(steered[0] > 20.5 && (15.0..19.5).contains(&steered[1]), "{steered:?}");
    assert!(steered[2].abs() < 0.1, "the rear ones do not steer: {steered:?}");
    let Now { moves, now: at, .. } = &now;
    assert!(moves.steer == 20.0 && moves.to["ramp"] == 100.0 && at["Ramp"] == 100.0, "{now:?}");
    assert_eq!(drive(), (said, rolled, steered, now));
    std::fs::remove_dir_all(root).ok();
}
