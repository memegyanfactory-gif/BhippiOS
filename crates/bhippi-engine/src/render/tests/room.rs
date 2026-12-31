//! The models of a world leave the video memory while nobody needs them, and
//! come back.
use bhippi_formats::far;
use bhippi_formats::glb_scene::{Scene as File, SceneMaterial, SceneNode, write_scene};

use super::worn::{apart, block};
use super::*;
use crate::land::Landscape;

#[test]
fn what_nobody_sees_goes_when_it_is_full_and_comes_back() {
    let dir = project("room");
    let Some(mut r) = renderer(&dir) else { return };
    let pieces = dir.join("assets/pieces");
    std::fs::create_dir_all(&pieces).unwrap();
    for (id, base_color) in [("red", [0.8, 0.1, 0.1, 1.]), ("blue", [0.1, 0.1, 0.8, 1.])] {
        let body = SceneNode {
            name: "body".into(),
            meshes: vec![block([4.; 3], 1, 0)],
            ..Default::default()
        };
        let materials = vec![SceneMaterial { base_color, ..Default::default() }];
        let file = File { nodes: vec![body], materials, ..Default::default() };
        let (glb, name) = (write_scene(&file).unwrap(), format!("{id}.glb"));
        for name in (1..=far::STEPS).map(|step| far::beside(&name, step)).chain([name.clone()]) {
            std::fs::write(pieces.join(name), &glb).unwrap();
        }
    }
    let text = r#"{"size":[900,900],"ground":{"step":50},"sets":[
        {"id":"red","at":[[0,0,0]]},{"id":"blue","at":[[0,0,300]]}]}"#;
    std::fs::write(dir.join("town.json"), text).unwrap();
    let mut w = World::new();
    let ground = w.spawn();
    w.insert(ground, Landscape { file: "town.json".into(), ..Default::default() });
    let eye = put(&mut w, "camera", Transform::default());
    w.insert(eye, Camera { far: 2000., ..Default::default() });
    let sun = put(&mut w, "sun", Transform { rotation: rotation_x(-50.), ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 3., ..Default::default() });
    let mut look = |r: &mut GameRenderer, z: f32, pictures: usize| {
        w.insert(eye, Transform { translation: [0., 3., z + 9.], ..Default::default() });
        let mut last = None;
        for _ in 0..pictures {
            last = Some(r.render(&w, &[], &[], 240, 240).unwrap());
        }
        last.unwrap()
    };
    // Whether a larger version is there, and the smallest.
    let there = |r: &GameRenderer, id: &str| {
        let has = |name: String| r.models.contains_key(&format!("assets/pieces/{name}"));
        let larger = has(id.into()) || (1..far::STEPS).any(|step| has(far::beside(id, step)));
        [larger, has(far::beside(id, far::STEPS))]
    };
    let before = look(&mut r, 0., 2);
    assert!(px(&before, 120, 120)[0] > px(&before, 120, 120)[2] + 40, "the red one");
    assert_eq!(there(&r, "red.glb"), [true, true]);
    assert_eq!(there(&r, "blue.glb"), [false, true], "far off it is small");
    // There is room: all of them stay.
    look(&mut r, 300., 130);
    assert_eq!([there(&r, "red.glb"), there(&r, "blue.glb")], [[true; 2]; 2]);
    r.room = (1, 10);
    look(&mut r, 300., 130);
    assert_eq!(there(&r, "red.glb"), [false, true], "nobody has seen it for a while");
    assert_eq!(there(&r, "blue.glb"), [true, true], "this one is in the picture");
    let after = look(&mut r, 0., 2);
    assert_eq!(there(&r, "red.glb"), [true, true]);
    let off = apart(&before, &after);
    assert!(off < 0.5, "it is the same picture again: {off}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_large_picture_is_made_small_for_a_world() {
    // Black and white in turn, 8 by 4: at half the size all of it is grey.
    let rgba = (0..32).flat_map(|i| [if (i + i / 8) % 2 == 0 { 0 } else { 255 }; 4]).collect();
    let large = bhippi_formats::Texture { width: 8, height: 4, rgba };
    let (w, h, small) = super::super::maker::within(&large, 4);
    assert_eq!((w, h, small.len()), (4, 2, 32));
    assert!(small.iter().all(|v| *v == 128), "{small:?}");
    let (w, h, same) = super::super::maker::within(&large, 8);
    assert_eq!((w, h, &same[..]), (8, 4, &large.rgba[..]));
}
