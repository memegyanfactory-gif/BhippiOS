//! Parts of vehicles that move, and places to look from
//! (docs/vehicles/CONTRACT.md), in the game's picture.
use bhippi_formats::glb_scene::{
    Scene as File, SceneBelt, SceneLamp, SceneLight, SceneMaterial, SceneMesh, SceneMotion,
    SceneNode, SceneView, write_scene,
};

use super::lamps::{called, night};
use super::worn::{block, model, picture};
use super::*;
use crate::anim::{self, Rigs, Socket};
use crate::lamps::{self, Lamps};
use crate::moves::{self, Moves};

/// A black box and a red gun on it that points ahead, a blue light at its
/// muzzle: the turret under the gun turns, the gun slides back.
fn tank(dir: &Path) {
    let shine = |emissive: V3| SceneMaterial {
        base_color: [0., 0., 0., 1.],
        emissive,
        ..Default::default()
    };
    let lamp = SceneLamp { side: "both", gives: vec![("flash", [0.3, 1.2, 14.])] };
    let materials = vec![
        shine([0.; 3]),
        shine([1., 0.02, 0.02]),
        SceneMaterial { lamp: Some(lamp), ..shine([0.; 3]) },
    ];
    // From the node's own place on along +Z.
    let ahead = |size: V3, from: f32, material: usize| {
        let mut m = block(size, 1, material);
        m.positions.iter_mut().for_each(|p| p[2] += from + size[2] / 2.);
        m
    };
    let node = |name: &str, parent, translation: V3, meshes, motion: Option<SceneMotion>| {
        let place = SceneNode { name: name.into(), parent, translation, ..Default::default() };
        SceneNode { meshes, motion, ..place }
    };
    let turn = SceneMotion {
        kind: "turn",
        axis: [0., 1., 0.],
        range: [-180., 180.],
        name: "Turret".into(),
    };
    let slide =
        SceneMotion { kind: "slide", axis: [0., 0., -1.], range: [0., 1.], name: "Gun".into() };
    let mut light = ahead([0.2, 0.2, 0.1], 1.5, 2);
    light.uvs.iter_mut().for_each(|uv| uv[0] = 0.);
    let gun: Vec<SceneMesh> = vec![ahead([0.2, 0.2, 1.5], 0., 1), light];
    let nodes = vec![
        node("body", None, [0.; 3], vec![block([1., 0.4, 2.], 1, 0)], None),
        node("turret", Some(0), [0., 0.4, 0.], vec![block([0.6, 0.3, 0.6], 1, 0)], Some(turn)),
        node("turret_gun", Some(1), [0., 0.1, 0.3], gun, Some(slide)),
    ];
    let views = vec![SceneView { name: "Driver".into(), at: [0., 0.6, 0.], to: [-1., 0.6, 0.] }];
    // The body lists the lights of every part, where they are at rest.
    let lights = vec![SceneLight {
        kind: "spot",
        group: "flash",
        p: vec![[0., 0.5, 1.9]],
        r: 0.05,
        dir: [0., 0., 1.],
    }];
    let file = File { name: "tank".into(), nodes, materials, lights, views, ..Default::default() };
    std::fs::write(dir.join("tank.glb"), write_scene(&file).unwrap()).unwrap();
}

/// What is told of a part shows in the picture: what hangs on it comes
/// along, and so do the light of its lamps and what a camera holds on to.
#[test]
fn a_turret_turns_with_all_that_is_on_it() {
    let dir = project("moves");
    let Some(mut r) = renderer(&dir) else { return };
    tank(&dir);
    let size = (120, 120);
    let mut w = World::new();
    night(&mut w);
    // From straight above: +X to the right, ahead (+Z) down in the picture.
    let above =
        Transform { translation: [0., 5., 0.], rotation: rotation_x(-90.), ..Default::default() };
    let camera = put(&mut w, "camera", above);
    w.insert(camera, Camera { fov: 60., ..Default::default() });
    let tank = model(&mut w, "tank.glb", [0.; 3]);
    let half = (5. - 0.6) * 30f32.to_radians().tan();
    let place = |v: f32| ((v / half * 0.5 + 0.5) * 120.) as u32;
    let mut seen = |w: &World| {
        let f = picture(&mut r, w, size);
        // Where the gun reaches to ahead, to the left, behind, to the right.
        [[0., 1.3], [1.3, 0.], [0., -1.3], [-1.3, 0.]]
            .map(|[x, z]| called(px(&f, place(x), place(z))))
    };
    assert_eq!(seen(&w), ["red", "dark", "dark", "dark"], "without `moves` as it was made");
    let told = |w: &mut World, to: &[(&str, f32)]| {
        let to = to.iter().map(|(name, v)| (name.to_string(), *v)).collect();
        w.insert(tank, Moves { to, ..Default::default() });
    };
    for (to, shows) in [
        (vec![], ["red", "dark", "dark", "dark"]),
        (vec![("Turret", 90.)], ["dark", "red", "dark", "dark"]),
        (vec![("turret", -90.)], ["dark", "dark", "dark", "red"]),
        (vec![("Turret", 180.)], ["dark", "dark", "red", "dark"]),
        (vec![("Turret", 90.), ("Gun", 1.)], ["dark"; 4]),
    ] {
        told(&mut w, &to);
        assert_eq!(seen(&w), shows, "{to:?}");
    }

    // Only the gun's end is in this picture, far beyond the model's own box.
    told(&mut w, &[("Turret", 90.)]);
    w.insert(camera, Transform { translation: [1.6, 2., 0.], ..above });
    w.insert(camera, Camera { fov: 10., ..Default::default() });
    let f = picture(&mut r, &w, size);
    assert_eq!(called(px(&f, 60, 60)), "red");

    // Its lamp shines ahead from the muzzle, wherever that is, and back from
    // behind the vehicle: along +X and not along +Z, as the turret stands.
    w.insert(tank, Lamps { flash: true, ..Default::default() });
    lamps::step(&mut w, 1. / 60.);
    let light = r.lamp_light(&w, [0., 5., 0.], [0., -1., 0.], 1.);
    let blue: Vec<V3> = light.iter().filter(|s| s.light.color[2] > 0.5).map(|s| s.at).collect();
    assert!(blue.iter().any(|p| p[0] > 1.9) && blue.iter().any(|p| p[0] < -1.0), "{blue:?}");
    assert!(blue.iter().all(|p| p[2].abs() < 0.01), "{blue:?}");

    // From the driver's place one sees what is to the right, and does so
    // wherever the vehicle goes.
    let seat = put(&mut w, "seat", Transform::default());
    w.set_parent(seat, Some(tank), None).unwrap();
    w.insert(seat, Socket { bone: "Driver".into() });
    let (sin, cos) = (30f32.to_radians().sin(), 30f32.to_radians().cos());
    w.insert(
        tank,
        Transform { translation: [4., 0., 0.], rotation: [0., sin, 0., cos], ..Default::default() },
    );
    let mut rigs = Rigs::new(&dir);
    anim::follow(&mut w, &mut rigs);
    assert!(rigs.errors.is_empty(), "{:?}", rigs.errors);
    let m = w.world_matrix(seat);
    let (at, ahead) = (math::point(&m, [0.; 3]), math::point(&m, [0., 0., -1.]));
    // -X turned by 60 degrees about Y.
    let way = [-60f32.to_radians().cos(), 0., 60f32.to_radians().sin()];
    for k in 0..3 {
        assert!((at[k] - [4., 0.6, 0.][k]).abs() < 1e-4, "{at:?}");
        assert!((ahead[k] - at[k] - way[k]).abs() < 1e-4, "{ahead:?}");
    }
    w.get_mut::<Socket>(seat).unwrap().bone = "Drivr".into();
    anim::follow(&mut w, &mut rigs);
    assert!(rigs.errors[0].contains("Did you mean \"Driver\""), "{:?}", rigs.errors);
}

/// The links of a track are bones: each comes to where the next one was, over
/// the places between them, and once round it is back.
#[test]
fn a_track_runs_round_link_by_link() {
    let dir = project("track");
    let Some(mut r) = renderer(&dir) else { return };
    // Four links round a square of a metre, back along the ground first.
    let place = |k: usize| {
        let (side, f) = (k / 4, (k % 4) as f32 / 4.);
        let [y, z] = [[0., 1. - f], [f, 0.], [1., f], [1. - f, 1.]][side];
        [y, z, 90. * (side as f32 + f)]
    };
    let link = |k: usize| {
        let [y, z, _] = place(k * 4);
        let mut m = block([0.3, 0.2, 0.2], 1, usize::from(k == 0));
        m.positions.iter_mut().for_each(|p| (p[1], p[2]) = (p[1] + y - 0.1, p[2] + z));
        m
    };
    let meshes: Vec<SceneMesh> = (0..4).map(link).collect();
    let on = (0..4u16).map(|k| vec![k; meshes[0].positions.len()]).collect();
    let run =
        SceneMotion { kind: "run", axis: [1., 0., 0.], range: [0., 2.], name: "Track".into() };
    let track = SceneNode {
        name: "track".into(),
        parent: Some(0),
        meshes,
        motion: Some(run),
        belt: Some(SceneBelt { links: 4, length: 4., path: (0..16).map(place).collect(), on }),
        ..Default::default()
    };
    let body = SceneNode {
        name: "body".into(),
        meshes: vec![block([0.1, 0.1, 0.1], 1, 0)],
        ..Default::default()
    };
    let shine = |emissive: V3| SceneMaterial {
        base_color: [0., 0., 0., 1.],
        emissive,
        ..Default::default()
    };
    let materials = vec![shine([0.; 3]), shine([1., 0.02, 0.02])];
    let file =
        File { name: "track".into(), nodes: vec![body, track], materials, ..Default::default() };
    std::fs::write(dir.join("track.glb"), write_scene(&file).unwrap()).unwrap();

    let mut w = World::new();
    night(&mut w);
    // From its left: ahead (+Z) is to the left in the picture.
    let (sin, cos) = 45f32.to_radians().sin_cos();
    let aside = Transform {
        translation: [3., 0.5, 0.5],
        rotation: [0., sin, 0., cos],
        ..Default::default()
    };
    let camera = put(&mut w, "camera", aside);
    w.insert(camera, Camera { fov: 60., ..Default::default() });
    let track = model(&mut w, "track.glb", [0.; 3]);
    let half = (3. - 0.15) * 30f32.to_radians().tan();
    let mut seen = |w: &World| {
        let f = picture(&mut r, w, (120, 120));
        let at = |v: f32| (((0.5 - v) / half * 0.5 + 0.5) * 120.) as u32;
        [[0., 1.], [0., 0.5], [0., 0.], [1., 0.], [1., 1.]]
            .map(|[y, z]| called(px(&f, at(z), at(y))) == "red")
    };
    let only = |k: usize| std::array::from_fn(|i| i == k);
    assert_eq!(seen(&w), only(0), "without `moves` as it was made");
    w.insert(track, Moves { to: [("Track".into(), 1.)].into(), ..Default::default() });
    let mut rigs = Rigs::new(&dir);
    // Half a metre each time: half a link.
    for (steps, there) in [(1, 1), (1, 2), (2, 3), (2, 4), (2, 0)] {
        (0..steps).for_each(|_| moves::step(&mut w, &mut rigs, 0.25));
        assert_eq!(seen(&w), only(there), "{steps} more");
    }
    // Dust lies on it as on wheels: no side of it is always up.
    let parts = &r.models["track.glb"].as_ref().unwrap().parts;
    assert_eq!(parts.iter().map(|p| p.wheel).collect::<Vec<_>>(), [false, true, true, true, true]);
}
