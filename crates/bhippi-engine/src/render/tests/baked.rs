//! What the pictures of a vehicle show already (docs/vehicles/CONTRACT.md),
//! in the game's picture and in the path tracer's: how often each is laid
//! down, how much of the lacquer is left, and paint in another colour under
//! the dirt.
use bhippi_formats::glb_scene::{
    Scene as File, SceneMaterial, SceneMesh, SceneNode, SceneTexture, write_scene,
};

use super::worn::{apart, daylight, model, picture};
use super::*;
use crate::render::probes::ReferenceCamera;

/// The game's picture is so wide and high, and the path tracer's.
const WIDE: u32 = 200;
const FILM: u32 = 48;

pub(super) fn square(size: u32, dot: impl Fn(u32, u32) -> [u8; 3]) -> SceneTexture {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(size, size, |x, y| image::Rgb(dot(x, y)))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    SceneTexture { name: "square".into(), bytes: png.into_inner(), mime: "image/png" }
}

/// A board two metres high that stands on y = 0 and faces +Z; all of them
/// from x = -1 to 1 make one with the whole picture on it.
pub(super) fn board([from, to]: [f32; 2], material: usize) -> SceneMesh {
    let mut m = SceneMesh { material, ..Default::default() };
    for [x, y] in [[from, 0.], [to, 0.], [to, 2.], [from, 2.]] {
        m.positions.push([x, y, 0.]);
        m.normals.push([0., 0., 1.]);
        m.uvs.push([(x + 1.) / 2., 1. - y / 2.]);
    }
    m.indices = vec![0, 1, 2, 0, 2, 3];
    m
}

fn save(
    dir: &Path,
    name: &str,
    boards: Vec<SceneMesh>,
    materials: &[SceneMaterial],
    textures: Vec<SceneTexture>,
) {
    let file = File {
        name: name.into(),
        textures,
        materials: materials.to_vec(),
        nodes: vec![SceneNode { name: "body".into(), meshes: boards, ..Default::default() }],
        ..Default::default()
    };
    std::fs::write(dir.join(name), write_scene(&file).unwrap()).unwrap();
}

/// What the game shows of a file, and what the path tracer does.
pub(super) fn seen(
    r: &mut GameRenderer,
    dir: &Path,
    file: &str,
    paint: Option<V3>,
) -> (Frame, Vec<V3>) {
    let mut w = World::new();
    let _ = level_camera(&mut w, [0., 1., 2.4], 50., (WIDE, WIDE));
    daylight(&mut w);
    let e = model(&mut w, file, [0.; 3]);
    w.get_mut::<MeshRenderer>(e).unwrap().paint = paint;
    let film = ReferenceCamera {
        eye: [0., 1., 2.4],
        target: [0., 1., 0.],
        up: [0., 1., 0.],
        vertical_fov: 50.,
        resolution: FILM,
        samples: 4,
        bounces: 1,
    };
    (picture(r, &w, (WIDE, WIDE)), film.render_film(&w, dir, FILM).unwrap())
}

/// The columns that show a board from `from` to `to`, without its edges.
fn columns([from, to]: [f32; 2], wide: u32) -> std::ops::Range<usize> {
    let half = 2.4 * 25f32.to_radians().tan();
    let at = |x: f32| (x / half * 0.5 + 0.5) * wide as f32;
    (at(from) as usize + 2)..(at(to) as usize - 1)
}

/// How much two pictures differ there on average: the game's (0 to 255) and
/// the path tracer's.
pub(super) fn differ(a: &(Frame, Vec<V3>), b: &(Frame, Vec<V3>), there: [f32; 2]) -> [f32; 2] {
    let rows = |wide: u32| (wide / 4) as usize..(wide * 3 / 4) as usize;
    let (mut game, mut film) = (vec![], vec![]);
    for y in rows(WIDE) {
        for x in columns(there, WIDE) {
            let [a, b] = [a, b].map(|p| px(&p.0, x as u32, y as u32));
            game.extend((0..3).map(|c| f32::from(a[c].abs_diff(b[c]))));
        }
    }
    for y in rows(FILM) {
        for x in columns(there, FILM) {
            let i = y * FILM as usize + x;
            film.extend((0..3).map(|c| (a.1[i][c] - b.1[i][c]).abs()));
        }
    }
    [game, film].map(|all| all.iter().sum::<f32>() / all.len() as f32)
}

/// The colour picture, and that of metal and roughness, can be laid down more
/// often than the others, which keep their places: the same as one that has
/// it so often in itself.
#[test]
fn two_pictures_have_scales_of_their_own() {
    let dir = project("picture-scales");
    let Some(mut r) = renderer(&dir) else { return };
    // The left half leans, the upper half glows.
    let bumps = || square(8, |x, _| if x < 4 { [128, 20, 190] } else { [128, 128, 255] });
    let glow = || square(8, |_, y| if y < 4 { [90, 0, 0] } else { [0; 3] });
    for (what, [one, two]) in [
        ("colour", [[230, 220, 60], [20, 40, 90]]),
        // Rough and dull, smooth and metal.
        ("metal", [[255, 230, 0], [255, 60, 255]]),
    ] {
        // The same eight dots `n` times across.
        let dots =
            |n: u32| square(8 * n, |x, y| if (x % 8 / 3 + y % 8 / 3) % 2 == 0 { one } else { two });
        let [colour, metal] = [what == "colour", what == "metal"];
        for (name, n, often) in [("scaled.glb", 1, 4.), ("whole.glb", 4, 1.), ("once.glb", 1, 1.)] {
            let material = SceneMaterial {
                base_color: if colour { [1.; 4] } else { [0.8, 0.5, 0.2, 1.] },
                base_color_texture: colour.then_some(0),
                base_color_uv: if colour { often } else { 1. },
                metallic: f32::from(u8::from(metal)),
                roughness: 1.,
                metal_rough_texture: metal.then_some(0),
                metal_rough_uv: if metal { often } else { 1. },
                normal_texture: Some(1),
                emissive: [1.; 3],
                emissive_texture: Some(2),
                ..Default::default()
            };
            let pictures = vec![dots(n), bumps(), glow()];
            save(&dir, &format!("{what}-{name}"), vec![board([-1., 1.], 0)], &[material], pictures);
        }
        let [scaled, whole, once] = ["scaled", "whole", "once"]
            .map(|name| seen(&mut r, &dir, &format!("{what}-{name}.glb"), None));
        let (game, film) = (apart(&scaled.0, &whole.0), differ(&scaled, &whole, [-1., 1.])[1]);
        assert!(game < 0.3 && film < 0.01, "{what}: {game} {film}");
        let (game, film) = (apart(&once.0, &whole.0), differ(&once, &whole, [-1., 1.])[1]);
        assert!(game > 3. && film > 0.03, "{what}: {game} {film}");
    }
}

fn lacquered() -> SceneMaterial {
    SceneMaterial {
        name: "body".into(),
        base_color: [0.45, 0.01, 0.01, 1.],
        clearcoat: 1.,
        clearcoat_roughness: 0.03,
        flakes: 0.6,
        surface: "paint",
        ..Default::default()
    }
}

/// Where the red of the picture of metal and roughness is 0 there is no
/// lacquer left, nor the flakes in it, and where it is full all of it.
#[test]
fn lacquer_is_gone_where_the_picture_says_so() {
    let dir = project("rubbed");
    let Some(mut r) = renderer(&dir) else { return };
    let rubbed =
        SceneMaterial { metal_rough_texture: Some(0), clearcoat_texture: Some(0), ..lacquered() };
    // Its red says nothing when the file does not say that it is lacquer.
    let whole = SceneMaterial { clearcoat_texture: None, ..rubbed.clone() };
    let bare = SceneMaterial { clearcoat: 0., flakes: 0., ..lacquered() };
    for (name, material) in
        [("rubbed.glb", rubbed), ("whole.glb", whole), ("new.glb", lacquered()), ("bare.glb", bare)]
    {
        let left = square(64, |x, _| [if x < 32 { 0 } else { 255 }, 255, 255]);
        let pictures = material.metal_rough_texture.map(|_| left).into_iter().collect();
        save(&dir, name, vec![board([-1., 1.], 0)], &[material], pictures);
    }
    let [rubbed, whole, new, bare] = ["rubbed.glb", "whole.glb", "new.glb", "bare.glb"]
        .map(|file| seen(&mut r, &dir, file, None));
    let (left, right) = ([-1., -0.05], [0.05, 1.]);
    let game = |a, b, there| differ(a, b, there)[0];
    assert!(game(&new, &bare, left) > 2., "{}", game(&new, &bare, left));
    assert!(game(&rubbed, &bare, left) < 0.3, "{}", game(&rubbed, &bare, left));
    assert!(game(&rubbed, &new, right) < 0.3, "{}", game(&rubbed, &new, right));
    assert!(game(&whole, &new, [-1., 1.]) < 0.3, "{}", game(&whole, &new, [-1., 1.]));
}

/// Another colour for what a vehicle is painted with goes under the mud in
/// its pictures, which stays as it was. A second colour and the trim stay
/// too; more paint in the first colour comes along.
#[test]
fn paint_in_another_colour_goes_under_the_dirt() {
    let dir = project("repainted");
    let Some(mut r) = renderer(&dir) else { return };
    let red = [179, 25, 25];
    let clean = red.map(|v| math::linear(f32::from(v) / 255.));
    let [r0, g0, b0] = clean;
    let blue = [0.1, 0.25, 0.85];
    let [r1, g1, b1] = blue.map(math::linear);
    let body = SceneMaterial {
        base_color: [1.; 4],
        base_color_texture: Some(0),
        metal_rough_texture: Some(1),
        clearcoat_texture: Some(1),
        paint: Some(clean),
        ..lacquered()
    };
    let other = |base_color, surface| SceneMaterial { base_color, surface, ..lacquered() };
    let others = [
        other([r0, g0, b0, 1.], "paint"),
        other([0.02, 0.3, 0.02, 1.], "paint"),
        other([0.03, 0.03, 0.03, 1.], "plastic"),
    ];
    // Mud on the left half of the pictures.
    let pictures = || {
        vec![
            square(64, |x, _| if x < 32 { [96, 72, 50] } else { red }),
            square(64, |x, _| if x < 32 { [0, 230, 0] } else { [255, 90, 0] }),
        ]
    };
    let (mud, paint) = ([-1., -0.05], [0.05, 0.4]);
    let (bonnet, roof, trim) = ([0.4, 0.6], [0.6, 0.8], [0.8, 1.]);
    let car = |name: &str, body: SceneMaterial, bonnet_in: [f32; 4]| {
        let mut all = vec![body];
        all.extend(others.clone());
        all[1].base_color = bonnet_in;
        let boards = [[-1., 0.4], bonnet, roof, trim];
        let boards = boards.into_iter().enumerate().map(|(i, b)| board(b, i)).collect();
        save(&dir, name, boards, &all, pictures());
    };
    let ready = SceneMaterial {
        base_color: [r1, g1, b1, 1.],
        base_color_texture: None,
        paint: None,
        ..body.clone()
    };
    // Whether the picture says how much lies on the paint, or nobody does.
    let untold = SceneMaterial { clearcoat_texture: None, ..body.clone() };
    car("red.glb", body, [r0, g0, b0, 1.]);
    car("blue.glb", ready, [r1, g1, b1, 1.]);
    car("untold.glb", untold, [r0, g0, b0, 1.]);
    let was = seen(&mut r, &dir, "red.glb", None);
    let blue_one = seen(&mut r, &dir, "blue.glb", None);
    let now = seen(&mut r, &dir, "red.glb", Some(blue));
    let same = |a, b, there| {
        let [game, film] = differ(a, b, there);
        assert!(game < 1.5 && film < 0.01, "{there:?}: {game} {film}");
    };
    let [game, film] = differ(&was, &now, paint);
    assert!(game > 25. && film > 0.05, "another colour: {game} {film}");
    same(&now, &blue_one, paint);
    same(&now, &blue_one, bonnet);
    for there in [mud, roof, trim] {
        same(&now, &was, there);
    }
    let was = seen(&mut r, &dir, "untold.glb", None);
    let now = seen(&mut r, &dir, "untold.glb", Some(blue));
    same(&now, &blue_one, paint);
    same(&now, &was, roof);
    let [game, _] = differ(&now, &blue_one, mud);
    assert!(game > 10., "the mud is still there: {game}");
}
