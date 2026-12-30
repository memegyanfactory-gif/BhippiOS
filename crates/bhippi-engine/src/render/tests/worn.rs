//! Car paint and live wear (docs/vehicles/SHADING.md) in the game's picture.
use bhippi_formats::glb_scene::{
    Scene as File, SceneMaterial, SceneMesh, SceneNode, SceneTexture, write_scene,
};

use super::*;
use crate::wear::{self, Mark, MarkKind, Wear};

/// A box standing on y = 0 whose sides are grids of quads, each with its own
/// place in the one square of UVs.
pub(super) fn block([x, y, z]: V3, across: u32, material: usize) -> SceneMesh {
    let mut m = SceneMesh { name: "block".into(), material, ..Default::default() };
    // Outward, along U, along V (down in the picture).
    let sides: [[V3; 3]; 6] = [
        [[1., 0., 0.], [0., 0., -1.], [0., -1., 0.]],
        [[-1., 0., 0.], [0., 0., 1.], [0., -1., 0.]],
        [[0., 1., 0.], [1., 0., 0.], [0., 0., 1.]],
        [[0., -1., 0.], [1., 0., 0.], [0., 0., -1.]],
        [[0., 0., 1.], [1., 0., 0.], [0., -1., 0.]],
        [[0., 0., -1.], [-1., 0., 0.], [0., -1., 0.]],
    ];
    for (i, [n, u, v]) in sides.into_iter().enumerate() {
        let first = m.positions.len() as u32;
        for row in 0..=across {
            for column in 0..=across {
                let [s, t] = [column, row].map(|k| k as f32 / across as f32);
                let at: V3 = std::array::from_fn(|k| {
                    [x, y, z][k] * 0.5 * (n[k] + u[k] * (2. * s - 1.) + v[k] * (2. * t - 1.))
                });
                m.positions.push([at[0], at[1] + y * 0.5, at[2]]);
                m.normals.push(n);
                m.uvs.push(place(i, [s, t]));
            }
        }
        for row in 0..across {
            for column in 0..across {
                let a = first + row * (across + 1) + column;
                let b = a + across + 1;
                m.indices.extend([a, b, b + 1, a, b + 1, a + 1]);
            }
        }
    }
    m
}

/// Where a place on a side of `block` is among the UVs.
fn place(side: usize, [s, t]: [f32; 2]) -> [f32; 2] {
    [((side % 3) as f32 + 0.03 + 0.94 * s) / 3., ((side / 3) as f32 + 0.03 + 0.94 * t) / 2.]
}

fn paint() -> SceneMaterial {
    SceneMaterial {
        name: "paint".into(),
        base_color: [0.45, 0.01, 0.01, 1.],
        clearcoat: 1.,
        clearcoat_roughness: 0.03,
        flakes: 0.6,
        surface: "paint",
        ..Default::default()
    }
}

fn save(dir: &Path, name: &str, nodes: Vec<SceneNode>, materials: Vec<SceneMaterial>) {
    let file = File { name: name.into(), nodes, materials, ..Default::default() };
    std::fs::write(dir.join(name), write_scene(&file).unwrap()).unwrap();
}

/// A block of one material in a file of its own.
fn block_file(dir: &Path, name: &str, size: V3, across: u32, material: SceneMaterial) {
    let node = SceneNode {
        name: "body".into(),
        meshes: vec![block(size, across, 0)],
        ..Default::default()
    };
    save(dir, name, vec![node], vec![material]);
}

pub(super) fn model(w: &mut World, file: &str, at: V3) -> Entity {
    let e = put(w, file, Transform { translation: at, ..Default::default() });
    w.insert(e, MeshRenderer { model: Some(file.into()), primitive: None, ..Default::default() });
    e
}

/// Daylight from the front and above.
pub(super) fn daylight(w: &mut World) {
    let sun = put(w, "sun", Transform { rotation: rotation_x(-40.), ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 2.5, ..Default::default() });
    w.insert(sun, Sky::default());
}

pub(super) fn picture(r: &mut GameRenderer, w: &World, (x, y): (u32, u32)) -> Frame {
    let f = r.render(w, &[], &[], x, y).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    f
}

/// How much two pictures differ on average, 0 to 255.
pub(super) fn apart(a: &Frame, b: &Frame) -> f32 {
    let sum: u32 = a.bgra.iter().zip(&b.bgra).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
    sum as f32 / a.bgra.len() as f32
}

fn splash(kind: MarkKind, at: V3, radius: f32) -> Mark {
    Mark { kind, from: at, to: at, radius, strength: 1. }
}

/// Lacquer adds the sun's sharp highlight and mirrors the sky at grazing
/// angles; under it the paint keeps its colour.
#[test]
fn lacquer_shines_over_the_paint() {
    let dir = project("lacquer");
    let Some(mut r) = renderer(&dir) else { return };
    let size = (240, 160);
    let bare = SceneMaterial { clearcoat: 0., flakes: 0., ..paint() };
    let solid = SceneMaterial { flakes: 0., ..paint() };
    for (name, material) in [("bare.glb", bare), ("solid.glb", solid), ("flakes.glb", paint())] {
        // The top is seen under a flat angle and mirrors the low sky.
        block_file(&dir, name, [2., 0.5, 2.], 2, material);
    }
    let mut shot = |file: &str| {
        let mut w = World::new();
        let on = level_camera(&mut w, [0., 0.8, 3.], 50., size);
        daylight(&mut w);
        model(&mut w, file, [0.; 3]);
        let f = picture(&mut r, &w, size);
        let ([tx, ty], [fx, fy]) =
            ([on([0.3, 0.5, -0.6]), on([0.3, 0.25, 1.])].map(|(x, y)| [x, y])).into();
        (px(&f, tx, ty), px(&f, fx, fy), f)
    };
    let (bare_top, bare_front, _) = shot("bare.glb");
    let (top, front, first) = shot("solid.glb");
    assert!(top[2] > bare_top[2] + 25, "the top mirrors the sky: {top:?}, bare {bare_top:?}");
    assert!(front[0] > front[2] + 60, "the front is still red: {front:?}, bare {bare_front:?}");
    let (_, _, flakes) = shot("flakes.glb");
    assert!(apart(&first, &flakes) > 0.5, "flakes show");
    assert!(shot("solid.glb").2.bgra == first.bgra, "the same again");
}

/// A mark lands in the wear map where the place on the thing is, on both
/// sides of a seam, and nowhere else.
#[test]
fn marks_land_where_they_were_made() {
    let dir = project("marks");
    let Some(mut r) = renderer(&dir) else { return };
    block_file(&dir, "car.glb", [2., 1., 4.], 8, paint());
    let mut w = World::new();
    let _ = level_camera(&mut w, [0., 1., 8.], 50., (64, 64));
    daylight(&mut w);
    let car = model(&mut w, "car.glb", [5., 0., 0.]);
    w.insert(car, Wear::default());
    picture(&mut r, &w, (64, 64));
    assert!(r.wear_map(car).is_none(), "no map without marks");

    // On the upper edge of its left side (+X), in the middle.
    assert!(wear::mark(&mut w, car, splash(MarkKind::Mud, [6., 1., 0.], 0.3)));
    picture(&mut r, &w, (64, 64));
    let side = super::super::wear::SIDE as f32;
    let at = |map: &[[u8; 4]], uv: [f32; 2]| {
        let [x, y] = uv.map(|v| (v * side) as usize);
        map[y * side as usize + x]
    };
    // 5 cm from the edge, on the side and on the top.
    let (left, top) = (place(0, [0.5, 0.05]), place(2, [0.975, 0.5]));
    let map = r.wear_map(car).unwrap();
    assert!(at(&map, left)[0] > 90 && at(&map, top)[0] > 90, "both sides of the edge");
    // The very edge has its colour beyond the edge too.
    let beyond = place(0, [0.5, 0.0]);
    let row = (beyond[1] * side) as usize;
    assert!(map[(row - 1) * side as usize + (beyond[0] * side) as usize][0] > 60);
    for far in [place(1, [0.5, 0.05]), place(0, [0.05, 0.5]), place(4, [0.5, 0.5])] {
        assert_eq!(at(&map, far), [0; 4]);
    }

    // The others go into their own channel, and a wash takes mud and dust only.
    let scratch = Mark { to: [6., 0.5, 1.4], ..splash(MarkKind::Scratch, [6., 0.5, 0.6], 0.08) };
    for m in [
        splash(MarkKind::Dust, [6., 0.5, -1.], 0.3),
        scratch,
        splash(MarkKind::Dent, [6., 0.5, -1.], 0.3),
    ] {
        wear::mark(&mut w, car, m);
    }
    picture(&mut r, &w, (64, 64));
    let map = r.wear_map(car).unwrap();
    // On the left side U runs from the front (+Z) to the back.
    let (dusty, lines) = (place(0, [0.75, 0.5]), place(0, [0.25, 0.5]));
    let [mud, dust, cut, deep] = at(&map, dusty);
    assert!(mud == 0 && dust > 100 && cut == 0 && deep > 200, "{:?}", at(&map, dusty));
    let across = |i: i32| at(&map, [lines[0], lines[1] + i as f32 / side])[2];
    let cuts: Vec<u8> = (-60..60).map(across).collect();
    assert!(cuts.iter().max() > Some(&120), "scratched: {cuts:?}");
    assert!(cuts[..8].iter().chain(&cuts[112..]).all(|c| *c == 0), "only there: {cuts:?}");
    wear::mark(&mut w, car, splash(MarkKind::Wash, [6., 0.5, -1.], 1.));
    picture(&mut r, &w, (64, 64));
    let washed = r.wear_map(car).unwrap();
    assert!(at(&washed, dusty)[1] == 0 && at(&washed, dusty)[3] == deep, "dents stay");
    assert!(
        cuts.iter()
            .zip(-60..60)
            .all(|(c, i)| { at(&washed, [lines[0], lines[1] + i as f32 / side])[2] == *c })
    );

    // Repaired: a new map with nothing of the old one. Without wear: none.
    wear::repair(&mut w, car);
    picture(&mut r, &w, (64, 64));
    assert!(r.wear_map(car).is_none());
    wear::mark(&mut w, car, splash(MarkKind::Mud, [4., 0.5, 0.], 0.3));
    picture(&mut r, &w, (64, 64));
    let new = r.wear_map(car).unwrap();
    assert!(at(&new, dusty) == [0; 4] && at(&new, place(1, [0.5, 0.5]))[0] > 90);
    w.remove::<Wear>(car);
    picture(&mut r, &w, (64, 64));
    assert!(r.wear_map(car).is_none(), "the map goes with the wear");
}

/// Mud, dust, scratches and water each change how a painted thing looks, on
/// its parts too; one whose materials say nothing stays as it is.
#[test]
fn a_muddy_car_looks_unlike_a_clean_one() {
    let dir = project("muddy");
    let Some(mut r) = renderer(&dir) else { return };
    let size = (240, 160);
    block_file(&dir, "car.glb", [2., 1., 2.], 4, paint());
    let tyre = SceneMaterial {
        base_color: [0.02, 0.02, 0.02, 1.],
        roughness: 0.9,
        surface: "rubber",
        ..Default::default()
    };
    block_file(&dir, "wheel.glb", [0.4, 0.4, 0.4], 2, tyre);
    let plain = SceneMaterial { surface: "none", clearcoat: 0., flakes: 0., ..paint() };
    block_file(&dir, "plain.glb", [2., 1., 2.], 4, plain);
    let mut w = World::new();
    let on = level_camera(&mut w, [0., 1.4, 4.5], 45., size);
    daylight(&mut w);
    let car = model(&mut w, "car.glb", [0.; 3]);
    let wheel = model(&mut w, "wheel.glb", [1.4, 0., 0.8]);
    w.set_parent(wheel, Some(car), None).unwrap();
    let clean = picture(&mut r, &w, size);
    w.insert(car, Wear::default());
    assert!(picture(&mut r, &w, size).bgra == clean.bgra, "wear at zero changes nothing");
    let mut worn = |levels: [f32; 4]| {
        wear::set_levels(&mut w, car, levels.map(Some));
        picture(&mut r, &w, size)
    };
    let (body, tyre) = (on([0., 0.5, 1.]), on([1.4, 0.2, 1.]));
    let muddy = worn([1., 0., 0., 0.]);
    let brown = px(&muddy, body.0, body.1);
    assert!(
        brown[0] > brown[2] + 15 && brown[1] > px(&clean, body.0, body.1)[1] + 15,
        "mud: {brown:?}, clean {:?}",
        px(&clean, body.0, body.1)
    );
    let (before, after) = (luma(px(&clean, tyre.0, tyre.1)), luma(px(&muddy, tyre.0, tyre.1)));
    assert!(after > before + 25., "the wheel too: {before} then {after}");
    let mut seen = vec![muddy];
    for levels in [[0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.], [1., 0., 0., 1.]] {
        let f = worn(levels);
        assert!(apart(&f, &clean) > 0.15, "{levels:?} shows: {}", apart(&f, &clean));
        assert!(seen.iter().all(|s| apart(s, &f) > 0.15), "{levels:?} looks like another");
        seen.push(f);
    }
    // Wet mud is darker than dry.
    let light = |f: &Frame| luma(px(f, body.0, body.1));
    assert!(light(&seen[4]) < light(&seen[0]) - 10.);
    assert!(worn([0.; 4]).bgra == clean.bgra, "and clean again");

    // Told once that it cannot show.
    w.despawn(car);
    let plain = model(&mut w, "plain.glb", [0.; 3]);
    let before = picture(&mut r, &w, size);
    w.insert(plain, Wear { mud: 1., ..Default::default() });
    for _ in 0..2 {
        assert!(r.render(&w, &[], &[], size.0, size.1).unwrap().bgra == before.bgra);
    }
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert!(r.errors[0].contains("plain.glb"));
}

/// A dent moves the outline of a thing and that of its shadow.
#[test]
fn dents_move_the_outline_and_the_shadow() {
    let dir = project("dents");
    let Some(mut r) = renderer(&dir) else { return };
    let size = (320, 240);
    block_file(&dir, "car.glb", [1., 0.4, 0.6], 24, SceneMaterial { flakes: 0., ..paint() });
    let mut w = World::new();
    let on = level_camera(&mut w, [0., 0.2, 2.2], 30., size);
    let wall = put(
        &mut w,
        "wall",
        Transform { translation: [0., 0., -1.], rotation: rotation_x(90.), scale: [6., 1., 6.] },
    );
    let primitive = Some(Primitive::Plane);
    w.insert(wall, MeshRenderer { primitive, ..Default::default() });
    // From low on the camera's side: its shadow rises above it on the wall.
    let sun = put(&mut w, "sun", Transform { rotation: rotation_x(20.), ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 3., ..Default::default() });
    w.insert(sun, Sky { ambient: 0.3, ..Default::default() });
    let car = model(&mut w, "car.glb", [0.; 3]);
    w.insert(car, Wear::default());
    let whole = picture(&mut r, &w, size);
    // Across the middle of its top.
    for z in [-0.3, 0., 0.3] {
        wear::mark(&mut w, car, splash(MarkKind::Dent, [0., 0.4, z], 0.3));
    }
    let dented = picture(&mut r, &w, size);
    // The first row from above that is red in the middle, and further out.
    let top = |f: &Frame, x: u32| {
        (0..size.1).find(|y| {
            let c = px(f, x, *y);
            c[0] > c[2].saturating_add(40)
        })
    };
    let (middle, _) = on([0., 0.4, 0.3]);
    let (aside, _) = on([0.42, 0.4, 0.3]);
    let (a, b) = (top(&whole, middle).unwrap(), top(&dented, middle).unwrap());
    assert!(b >= a + 5, "the edge is lower: row {a}, then {b}");
    assert!(top(&whole, aside).unwrap().abs_diff(top(&dented, aside).unwrap()) <= 1);
    // One whose dents are switched off keeps its shape.
    w.insert(car, Wear { dents: false, ..Default::default() });
    let flat = picture(&mut r, &w, size);
    assert_eq!(top(&flat, middle), Some(a));
    // Down the wall until it is dark.
    let shadow = |f: &Frame, x: u32| {
        (0..size.1).find(|y| luma(px(f, x, *y)) < luma(px(f, x, 2)) * 0.75).unwrap()
    };
    let (a, b) = (shadow(&flat, middle), shadow(&dented, middle));
    assert!(b >= a + 4, "its shadow too: row {a}, then {b}");
    assert!(shadow(&flat, aside).abs_diff(shadow(&dented, aside)) <= 1);
}

/// The occlusion map of a surface that wears is read at its place in the
/// wear map, and says where mud comes first.
#[test]
fn the_guide_says_where_mud_comes_first() {
    let dir = project("guide");
    let Some(mut r) = renderer(&dir) else { return };
    let size = (240, 160);
    // Blue (mud thrown by the wheels) on the left half of the map only.
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(64, 64, |x, _| image::Rgb([255, 0, if x < 32 { 255 } else { 0 }]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut m = block([2., 1., 2.], 4, 0);
    // The front's UVs run four times over; `wear_uv` brings them back.
    m.uvs.iter_mut().for_each(|uv| *uv = uv.map(|v| v * 4.));
    let front = place(4, [0.5, 0.5])[0];
    assert!((0.33..0.67).contains(&front), "the front has the middle of the map: {front}");
    let file = File {
        textures: vec![SceneTexture {
            name: "guide".into(),
            bytes: png.into_inner(),
            mime: "image/png",
        }],
        materials: vec![SceneMaterial {
            occlusion_texture: Some(0),
            wear_uv: 0.25,
            flakes: 0.,
            ..paint()
        }],
        nodes: vec![SceneNode { name: "body".into(), meshes: vec![m], ..Default::default() }],
        ..Default::default()
    };
    std::fs::write(dir.join("car.glb"), write_scene(&file).unwrap()).unwrap();
    let mut w = World::new();
    let on = level_camera(&mut w, [0., 0.5, 4.5], 45., size);
    daylight(&mut w);
    let car = model(&mut w, "car.glb", [0.; 3]);
    let clean = picture(&mut r, &w, size);
    w.insert(car, Wear { mud: 0.6, ..Default::default() });
    let muddy = picture(&mut r, &w, size);
    // How much of each half of the front changed.
    let half = |from: f32, to: f32| {
        let ((x0, y0), (x1, y1)) = (on([from, 0.9, 1.]), on([to, 0.1, 1.]));
        let mut all = 0.;
        for y in y0..y1 {
            for x in x0..x1 {
                all += (luma(px(&clean, x, y)) - luma(px(&muddy, x, y))).abs();
            }
        }
        all / ((x1 - x0) * (y1 - y0)) as f32
    };
    let (left, right) = (half(-0.9, -0.1), half(0.1, 0.9));
    assert!(left > right * 3., "{left} where the wheels throw it, {right} elsewhere");
}

/// A script turns the wheels of a still model by their names in the file:
/// each about its own hub, what hangs on it with it, the rest untouched.
#[test]
fn named_parts_of_a_model_turn_about_their_own_middle() {
    let dir = project("parts");
    let Some(mut r) = renderer(&dir) else { return };
    let size = (240, 160);
    let material = |name: &str, base_color, surface| SceneMaterial {
        name: name.into(),
        base_color,
        surface,
        ..Default::default()
    };
    // A plank along Z for a wheel, so that one sees it turn, with a nut
    // near its front end.
    let mut plank = block([0.1, 0.1, 0.9], 2, 1);
    plank.positions.iter_mut().for_each(|p| p[1] -= 0.05);
    let node = |name: &str, parent, translation, meshes| {
        let place = SceneNode { name: name.into(), parent, translation, ..Default::default() };
        SceneNode { meshes, ..place }
    };
    let nodes = vec![
        node("body", None, [0.; 3], vec![block([0.4, 0.4, 2.], 2, 0)]),
        node("wheel_fl", None, [0.5, 0.6, 0.], vec![plank]),
        node("nut", Some(1), [0.1, -0.05, 0.35], vec![block([0.1, 0.1, 0.1], 1, 2)]),
    ];
    let materials = vec![
        material("body", [0.5, 0.0, 0.0, 1.], "paint"),
        material("tyre", [0.0, 0.5, 0.0, 1.], "rubber"),
        material("nut", [0.0, 0.0, 0.8, 1.], "metal"),
    ];
    save(&dir, "car.glb", nodes, materials);
    let mut w = World::new();
    // From its left side: the front (+Z) is on the left of the picture.
    let eye = put(&mut w, "camera", {
        let half = std::f32::consts::FRAC_PI_4;
        let rotation = [0., half.sin(), 0., half.cos()];
        Transform { translation: [4., 0.6, 0.], rotation, ..Default::default() }
    });
    w.insert(eye, Camera { fov: 40., ..Default::default() });
    daylight(&mut w);
    let car = model(&mut w, "car.glb", [0.; 3]);
    let still = picture(&mut r, &w, size);
    // Right and up from the hub in metres, on the picture.
    let at = |f: &Frame, right: f32, up: f32| {
        let scale = size.1 as f32 / (2. * (20f32).to_radians().tan() * 3.4);
        let [x, y] = [120. + right * scale, 80. - up * scale];
        let [r, g, b] = px(f, x as u32, y as u32);
        if g > r && g > b {
            'g'
        } else if b > r + 40 && b > g + 40 {
            'b'
        } else {
            '.'
        }
    };
    let look = |f: &Frame| [at(f, -0.35, 0.), at(f, 0.35, 0.), at(f, 0., 0.35), at(f, 0., -0.35)];
    assert_eq!(look(&still)[..2], ['b', 'g'], "nut in front, plank behind");
    assert!(!look(&still)[2..].contains(&'g') && !look(&still)[2..].contains(&'b'));

    let mut turn = |w: &mut World, name: &str, rotation: [f32; 4]| {
        let t = Transform { rotation, ..Default::default() };
        w.insert(car, crate::anim::Parts { moved: [(name.to_string(), t)].into() });
        r.render(w, &[], &[], size.0, size.1).unwrap()
    };
    // A quarter round X, as in rolling on: what was in front goes down.
    let quarter = std::f32::consts::FRAC_1_SQRT_2;
    let rolled = turn(&mut w, "wheel_fl", [quarter, 0., 0., quarter]);
    assert_eq!(look(&rolled)[2..], ['g', 'b'], "the nut is below, the plank above");
    assert!(!look(&rolled)[..2].contains(&'g') && !look(&rolled)[..2].contains(&'b'));
    let back = turn(&mut w, "wheel_fl", [0., 0., 0., 1.]);
    assert!(back.bgra == still.bgra, "not turned: as the file has it");
    let wrong = turn(&mut w, "wheel_lf", [quarter, 0., 0., quarter]);
    assert!(wrong.bgra == still.bgra);
    turn(&mut w, "wheel_lf", [quarter, 0., 0., quarter]);
    assert_eq!(r.errors.len(), 1, "told once: {:?}", r.errors);
    assert!(r.errors[0].contains("no part named \"wheel_lf\"") && r.errors[0].contains("wheel_fl"));
}
