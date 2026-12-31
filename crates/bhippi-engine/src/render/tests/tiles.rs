//! Tiles of true size (docs/vehicles/CONTRACT.md) and nodes that share a
//! mesh, as the walls and windows of a house have them.
use bhippi_formats::glb_scene::{
    CLEAN, Scene as File, SceneMaterial, SceneMesh, SceneNode, SceneTexture, write_scene,
};

use super::baked::{board, differ, seen, square};
use super::worn::{apart, daylight, model, picture};
use super::*;

fn save(
    dir: &Path,
    name: &str,
    materials: &[SceneMaterial],
    textures: Vec<SceneTexture>,
    nodes: Vec<SceneNode>,
) {
    let materials = materials.to_vec();
    let file = File { name: name.into(), textures, materials, nodes, ..Default::default() };
    std::fs::write(dir.join(name), write_scene(&file).unwrap()).unwrap();
}

fn srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
}

fn body(meshes: Vec<SceneMesh>) -> SceneNode {
    SceneNode { name: "body".into(), meshes, ..Default::default() }
}

/// Bricks that lie by the second UVs, with sky light and stain by the first,
/// look like a wall that has all of it painted on it.
#[test]
fn tiles_lie_by_the_second_uvs_and_weather_by_the_first() {
    let dir = project("tiles");
    let Some(mut r) = renderer(&dir) else { return };
    let brick = |x: u32, y: u32| (x % 8 / 3 + y % 8 / 3).is_multiple_of(2);
    let colour = |x, y| if brick(x, y) { [190, 90, 60] } else { [150, 140, 130] };
    let rough = |x, y| if brick(x, y) { [255, 240, 0] } else { [255, 120, 0] };
    let relief = |x: u32, _: u32| if x % 8 < 4 { [128, 40, 200] } else { [128, 128, 255] };
    // The left half lies in a corner; soot has run over the upper half.
    let shade = |x: u32, _: u32| if x < 16 { [90; 3] } else { [255; 3] };
    let stain = |_: u32, y: u32| if y < 16 { [160, 120, 90] } else { [CLEAN; 3] };
    let weathered = |x, y| {
        let (own, on) = (colour(x, y), stain(x, y));
        std::array::from_fn(|c| {
            let [own, on] = [own[c], on[c]].map(|v| math::linear(f32::from(v) / 255.));
            (srgb(own * on / 0.8) * 255.).round() as u8
        })
    };
    let wall = SceneMaterial {
        surface: "rubber",
        metallic: 0.,
        roughness: 1.,
        base_color_texture: Some(0),
        metal_rough_texture: Some(1),
        normal_texture: Some(2),
        occlusion_texture: Some(3),
        ..Default::default()
    };
    let tiled = SceneMaterial { tiled: true, stain_texture: Some(4), ..wall.clone() };
    let own = vec![
        square(8, colour),
        square(8, rough),
        square(8, relief),
        square(32, shade),
        square(32, stain),
    ];
    let mut four = board([-1., 1.], 0);
    four.uvs2 = four.uvs.iter().map(|uv| uv.map(|v| v * 4.)).collect();
    save(
        &dir,
        "tiled.glb",
        std::slice::from_ref(&tiled),
        own.clone(),
        vec![body(vec![four.clone()])],
    );
    let whole =
        vec![square(32, weathered), square(32, rough), square(32, relief), square(32, shade)];
    save(&dir, "whole.glb", &[wall], whole, vec![body(vec![board([-1., 1.], 0)])]);
    let clean = SceneMaterial { stain_texture: None, ..tiled };
    save(&dir, "clean.glb", &[clean], own, vec![body(vec![four])]);
    let [tiled, whole, clean] =
        ["tiled.glb", "whole.glb", "clean.glb"].map(|file| seen(&mut r, &dir, file, None));
    assert_eq!(r.errors, Vec::<String>::new());
    let (game, film) = (apart(&tiled.0, &whole.0), differ(&tiled, &whole, [-1., 1.])[1]);
    assert!(game < 1.0 && film < 0.02, "{game} {film}");
    let (game, film) = (apart(&clean.0, &whole.0), differ(&clean, &whole, [-1., 1.])[1]);
    assert!(game > 3.0 && film > 0.02, "without stain: {game} {film}");
}

/// Windows that share a mesh look as if each had its own, and are drawn as
/// one, from one set of vertices.
#[test]
fn nodes_that_share_a_mesh_are_drawn_at_once() {
    let dir = project("shared-meshes");
    let Some(mut r) = renderer(&dir) else { return };
    let paint =
        SceneMaterial { base_color: [0.7, 0.2, 0.1, 1.], roughness: 0.5, ..Default::default() };
    let pane = SceneMaterial { base_color: [0.1, 0.3, 0.7, 1.], ..paint.clone() };
    let mut small = board([-0.15, 0.15], 1);
    small.positions.iter_mut().for_each(|p| *p = [p[0], p[1] * 0.2, 0.1]);
    let node = |k: usize, like: Option<usize>| SceneNode {
        name: format!("window {k}"),
        translation: [k as f32 * 0.4 - 1., 0.3 + 0.2 * k as f32, 0.02 * k as f32],
        meshes: if like.is_some() { Vec::new() } else { vec![small.clone()] },
        like,
        ..Default::default()
    };
    for (name, shared) in [("shared.glb", true), ("each.glb", false)] {
        let mut nodes = vec![body(vec![board([-1., 1.], 0)])];
        nodes.extend((1..5).map(|k| node(k, (shared && k > 1).then_some(1))));
        save(&dir, name, &[paint.clone(), pane.clone()], vec![], nodes);
    }
    let show = |r: &mut GameRenderer, file: &str| {
        let mut w = World::new();
        let _ = level_camera(&mut w, [0., 1., 2.4], 50., (200, 200));
        daylight(&mut w);
        model(&mut w, file, [0.; 3]);
        picture(r, &w, (200, 200))
    };
    let [shared, each] = ["shared.glb", "each.glb"].map(|file| show(&mut r, file));
    assert!(apart(&shared, &each) < 0.05, "{}", apart(&shared, &each));
    let parts = &r.models["shared.glb"].as_ref().unwrap().parts;
    assert_eq!(parts.len(), 5);
    for part in &parts[2..] {
        assert_eq!(part.copy.map(|(first, _)| first), Some(1));
        assert!(part.vertices == parts[1].vertices);
    }
    // The wall is one group and all windows are the other.
    show(&mut r, "shared.glb");
    let scene = r.scene.as_ref().unwrap();
    let groups: std::collections::HashSet<usize> = scene.draws.iter().map(|d| d.group).collect();
    assert_eq!((scene.draws.len(), groups.len()), (5, 2));
}

/// The same tiles lie in the files of many houses: the GPU gets them once.
#[test]
fn models_with_the_same_picture_share_it() {
    let dir = project("same");
    let Some(r) = renderer(&dir) else { return };
    let plaster = |tone: u8| {
        square(16, move |x, y| if (x + y) % 5 < 2 { [tone, 150, 90] } else { [tone, 170, 120] })
    };
    let make = |file: &str, tones: [u8; 2]| {
        let material = |i| SceneMaterial { base_color_texture: Some(i), ..Default::default() };
        let nodes = vec![body(vec![board([-1., 0.], 0), board([0., 1.], 1)])];
        save(&dir, file, &[material(0), material(1)], tones.map(plaster).to_vec(), nodes);
        r.maker.model(&dir.join(file), u32::MAX).unwrap()
    };
    let (one, other) = (make("one.glb", [200, 90]), make("other.glb", [90, 40]));
    let alike = |a: &GpuModel, b: &GpuModel| {
        let same = |p| b.pictures.iter().any(|q| std::sync::Arc::ptr_eq(p, q));
        a.pictures.iter().filter(|p| same(p)).count()
    };
    assert_eq!((one.pictures.len(), other.pictures.len()), (2, 2));
    assert_eq!(alike(&one, &other), 1);
    // Nothing holds on to them when the models have gone.
    let old = std::sync::Arc::downgrade(&one.pictures[0]);
    drop((one, other));
    assert!(old.upgrade().is_none());
}
