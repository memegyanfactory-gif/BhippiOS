//! The game renderer on small frames (skipped when there is no graphics
//! adapter). Pixels are checked roughly; looks are judged on screenshots.

use super::*;
use crate::twod::Grid;
use crate::world::{Name, Transform};

fn project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-render-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn renderer(dir: &Path) -> Option<GameRenderer> {
    match GameRenderer::new(dir) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("no graphics adapter ({e}): skipped");
            None
        }
    }
}

/// (r, g, b) 0–255 at (x, y).
fn px(f: &Frame, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * f.width + x) * 4) as usize;
    [f.bgra[i + 2], f.bgra[i + 1], f.bgra[i]]
}

fn luma(c: [u8; 3]) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

fn rotation_x(deg: f32) -> [f32; 4] {
    let h = deg.to_radians() / 2.0;
    [h.sin(), 0.0, 0.0, h.cos()]
}

fn put(w: &mut World, name: &str, t: Transform) -> Entity {
    let e = w.spawn();
    w.insert(e, Name(name.into()));
    w.insert(e, t);
    e
}

/// A camera looking down at the origin from above and behind.
fn camera(w: &mut World) {
    let c = put(
        w,
        "camera",
        Transform {
            translation: [0.0, 6.0, 6.0],
            rotation: rotation_x(-45.0),
            ..Default::default()
        },
    );
    w.insert(c, Camera::default());
}

#[test]
fn the_sun_lights_meshes_and_casts_cascaded_shadows() {
    let dir = project("sun");
    let Some(mut r) = renderer(&dir) else { return };
    let mut w = World::new();
    camera(&mut w);
    let floor = put(&mut w, "floor", Transform { scale: [20.0, 1.0, 20.0], ..Default::default() });
    w.insert(floor, MeshRenderer { primitive: Some(Primitive::Plane), ..Default::default() });
    let cube =
        put(&mut w, "cube", Transform { translation: [0.0, 1.5, 0.0], ..Default::default() });
    w.insert(
        cube,
        MeshRenderer {
            surface: Surface { color: [0.9, 0.2, 0.2, 1.0], ..Default::default() },
            ..Default::default()
        },
    );
    // The sun straight overhead: the cube's shadow falls right under it.
    let sun = put(&mut w, "sun", Transform { rotation: rotation_x(-90.0), ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() });
    w.insert(sun, Sky::default());
    let f = r.render(&w, &[], &[], 160, 120).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // Project the points of interest to pixels.
    let vp = {
        let view =
            math::look_to([0.0, 6.0, 6.0], math::normalize([0.0, -1.0, -1.0]), [0.0, 1.0, 0.0]);
        math::mul(&math::perspective(60f32.to_radians(), 160.0 / 120.0, 0.1, 500.0), &view)
    };
    let to_px = |p: V3| {
        let c = math::point(&vp, p);
        (((c[0] * 0.5 + 0.5) * 160.0) as u32, ((0.5 - c[1] * 0.5) * 120.0) as u32)
    };
    let (sx, sy) = to_px([0.0, 0.0, 0.4]); // the floor in the cube's shadow (just in front of its foot)
    let (lx, ly) = to_px([2.5, 0.0, 0.4]); // the floor in the sun
    let (cx, cy) = to_px([0.0, 2.0, 0.0]); // the cube's top
    let (shadow, lit, top) = (px(&f, sx, sy), px(&f, lx, ly), px(&f, cx, cy));
    assert!(luma(shadow) < luma(lit) * 0.7, "shadow {shadow:?} vs lit {lit:?}");
    assert!(top[0] > top[1] + 40 && top[0] > top[2] + 40, "the red cube's top {top:?}");
    // Beyond the floor's edge the top row looks below the horizon: the sky's ground colour.
    let sky = px(&f, 80, 0);
    let want = Sky::default().ground.map(|c| (c * 255.0) as i32);
    assert!(
        (0..3).all(|i| (sky[i] as i32 - want[i]).abs() < 12),
        "the sky's ground colour {sky:?}"
    );
}

#[test]
fn point_and_spot_lights_light_the_dark() {
    let dir = project("bulb");
    let Some(mut r) = renderer(&dir) else { return };
    let mut w = World::new();
    camera(&mut w);
    let s = put(&mut w, "sky", Transform::default());
    w.insert(
        s,
        Sky { top: [0.0; 3], horizon: [0.0; 3], ground: [0.0; 3], ambient: 0.0, sun_disc: false },
    );
    let floor = put(&mut w, "floor", Transform { scale: [20.0, 1.0, 20.0], ..Default::default() });
    w.insert(floor, MeshRenderer { primitive: Some(Primitive::Plane), ..Default::default() });
    let dark = r.render(&w, &[], &[], 96, 72).unwrap();
    let bulb =
        put(&mut w, "bulb", Transform { translation: [0.0, 1.0, 0.0], ..Default::default() });
    w.insert(
        bulb,
        Light { kind: LightKind::Point, intensity: 8.0, range: 6.0, ..Default::default() },
    );
    let lit = r.render(&w, &[], &[], 96, 72).unwrap();
    assert!(luma(px(&dark, 48, 40)) < 3.0, "no light, no colour");
    assert!(
        luma(px(&lit, 48, 40)) > 60.0,
        "the bulb lights the floor below it: {:?}",
        px(&lit, 48, 40)
    );
    // A spot pointing away from the floor lights nothing there.
    w.insert(
        bulb,
        Light {
            kind: LightKind::Spot,
            intensity: 8.0,
            range: 6.0,
            inner_angle: 10.0,
            outer_angle: 20.0,
            ..Default::default()
        },
    );
    w.insert(
        bulb,
        Transform {
            translation: [0.0, 1.0, 0.0],
            rotation: rotation_x(90.0),
            ..Default::default()
        },
    );
    let away = r.render(&w, &[], &[], 96, 72).unwrap();
    assert!(luma(px(&away, 48, 40)) < 3.0, "spot aimed up: {:?}", px(&away, 48, 40));
}

#[test]
fn sprites_tiles_and_the_2d_camera() {
    let dir = project("2d");
    let Some(mut r) = renderer(&dir) else { return };
    // A 2×1 atlas: red cell, green cell.
    let img = image::RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 255, 0, 255]) }
    });
    img.save(dir.join("atlas.png")).unwrap();
    let mut w = World::new();
    let cam = put(&mut w, "camera", Transform::default());
    w.insert(
        cam,
        Camera2d { view_height: 10.0, clear_color: [0.0, 0.0, 1.0, 1.0], ..Default::default() },
    );
    let s = put(&mut w, "player", Transform::default());
    w.insert(
        s,
        Sprite {
            image: "atlas.png".into(),
            grid: Some(Grid { columns: 2, rows: 1 }),
            cell: 1,
            size: [2.0, 2.0],
            ..Default::default()
        },
    );
    let map =
        put(&mut w, "level", Transform { translation: [-5.0, -3.0, 0.0], ..Default::default() });
    w.insert(
        map,
        Tilemap {
            tileset: "atlas.png".into(),
            grid: Grid { columns: 2, rows: 1 },
            tile_size: 1.0,
            width: 10,
            height: 1,
            tiles: vec![1; 10],
            solid: vec![],
        },
    );
    let f = r.render(&w, &[], &[], 100, 100).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(px(&f, 50, 50), [0, 255, 0], "the sprite shows its green cell");
    assert_eq!(px(&f, 5, 5), [0, 0, 255], "the clear colour");
    assert_eq!(px(&f, 50, 85), [255, 0, 0], "the red tile row (y −3 to −4)");
    // A missing picture is reported once, not drawn.
    w.insert(s, Sprite { image: "nope.png".into(), ..Default::default() });
    r.render(&w, &[], &[], 100, 100).unwrap();
    r.render(&w, &[], &[], 100, 100).unwrap();
    assert_eq!(r.errors.len(), 1);
    assert!(r.errors[0].contains("nope.png"));
}

#[test]
fn particles_and_the_hud_draw_on_top() {
    let dir = project("hud");
    let Some(mut r) = renderer(&dir) else { return };
    let mut w = World::new();
    camera(&mut w);
    let s = put(&mut w, "sky", Transform::default());
    w.insert(
        s,
        Sky { top: [0.0; 3], horizon: [0.0; 3], ground: [0.0; 3], ambient: 0.0, sun_disc: false },
    );
    let sparks = [particles::Sprite {
        position: [0.0, 0.0, 0.0],
        size: 2.0,
        color: [1.0, 1.0, 1.0, 1.0],
        additive: true,
    }];
    let panel = Placed {
        id: "bar".into(),
        kind: UiKind::Panel,
        rect: [0.0, 0.0, 20.0, 10.0],
        text: None,
        image: None,
        font_size: 16.0,
        color: [1.0, 0.0, 0.0, 1.0],
        on_click: None,
        hovered: false,
        pressed: false,
    };
    let f = r.render(&w, &sparks, std::slice::from_ref(&panel), 96, 72).unwrap();
    let vp = {
        let view =
            math::look_to([0.0, 6.0, 6.0], math::normalize([0.0, -1.0, -1.0]), [0.0, 1.0, 0.0]);
        math::mul(&math::perspective(60f32.to_radians(), 96.0 / 72.0, 0.1, 500.0), &view)
    };
    let c = math::point(&vp, [0.0; 3]);
    let (x, y) = (((c[0] * 0.5 + 0.5) * 96.0) as u32, ((0.5 - c[1] * 0.5) * 72.0) as u32);
    assert!(luma(px(&f, x, y)) > 100.0, "the spark glows at its spot: {:?}", px(&f, x, y));
    assert_eq!(px(&f, 5, 5), [255, 0, 0], "the HUD panel in the top-left");
    assert!(luma(px(&f, 90, 66)) < 3.0, "elsewhere stays dark");
}

#[test]
fn model_files_draw_with_their_materials() {
    let dir = project("model");
    let Some(mut r) = renderer(&dir) else { return };
    // A one-triangle OBJ facing the camera, coloured by its material file.
    std::fs::write(dir.join("tri.mtl"), "newmtl green\nKd 0 1 0\n").unwrap();
    std::fs::write(
        dir.join("tri.obj"),
        "mtllib tri.mtl\nusemtl green\nv -3 -3 0\nv 3 -3 0\nv 0 3 0\nf 1 2 3\n",
    )
    .unwrap();
    let mut w = World::new();
    let c = put(&mut w, "camera", Transform { translation: [0.0, 0.0, 5.0], ..Default::default() });
    w.insert(c, Camera::default());
    let m = put(&mut w, "tri", Transform::default());
    w.insert(
        m,
        MeshRenderer { model: Some("tri.obj".into()), primitive: None, ..Default::default() },
    );
    let s = put(&mut w, "sky", Transform::default());
    w.insert(s, Sky { ambient: 1.0, ..Default::default() });
    let f = r.render(&w, &[], &[], 64, 64).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let mid = px(&f, 32, 34);
    assert!(mid[1] > mid[0] + 30 && mid[1] > mid[2] + 30, "green from the .mtl: {mid:?}");
}

/// A HUD widget for the tests.
/// A floor with the given maps, 6 m wide, from a .glb as `paint_run` makes it.
/// `u` and `v` are the ways the texture runs, as (x, z).
fn painted_floor(
    dir: &Path,
    u: [f32; 2],
    v: [f32; 2],
    orm: [u8; 3],
    normal: [u8; 3],
    glow: Option<[u8; 3]>,
) -> Option<[f32; 3]> {
    use bhippi_formats::glb::{GlbAsset, GlbMaps, write};
    let png = |c: [u8; 3]| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 4, image::Rgb(c))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    };
    let corners = [[-3.0, 3.0], [3.0, 3.0], [3.0, -3.0], [-3.0, -3.0]];
    let asset = GlbAsset {
        name: "floor".into(),
        positions: corners.iter().map(|c| [c[0], 0.0, c[1]]).collect(),
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs: corners.iter().map(|c| [u, v].map(|d| c[0] * d[0] + c[1] * d[1])).collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
        maps: Some(GlbMaps {
            base_color: png([150, 150, 150]),
            orm: png(orm),
            normal: png(normal),
            emissive: glow.map(png),
            transparent: false,
        }),
    };
    std::fs::write(dir.join("floor.glb"), write(&asset).unwrap()).unwrap();
    let mut r = renderer(dir)?;
    let mut w = World::new();
    camera(&mut w);
    let e = put(&mut w, "floor", Transform::default());
    w.insert(
        e,
        MeshRenderer { model: Some("floor.glb".into()), primitive: None, ..Default::default() },
    );
    // Light from above and from +Z.
    let sun = put(&mut w, "sun", Transform { rotation: rotation_x(-45.0), ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 2.0, ..Default::default() });
    w.insert(sun, Sky::default());
    let f = r.render(&w, &[], &[], 80, 60).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    Some(px(&f, 40, 30).map(f32::from))
}

/// C16: the game shows every map of a material, the normal map the right
/// way round however the texture lies on the surface.
#[test]
fn every_map_of_a_material_shows() {
    let dir = project("maps");
    let (matt, flat) = ([255, 255, 0], [128, 128, 255]);
    let (x, z) = ([0.1, 0.0], [0.0, 0.1]);
    let floor = |u, v, orm, normal, glow| painted_floor(&dir, u, v, orm, normal, glow);
    let Some(plain) = floor(x, z, matt, flat, None) else { return };
    let light = |c: Option<[f32; 3]>| c.unwrap().iter().sum::<f32>() - plain.iter().sum::<f32>();
    // Green is up in the picture, which is -Z here: away from the sun.
    assert!(light(floor(x, z, matt, [128, 218, 218], None)) < -20.0);
    assert!(light(floor(x, z, matt, [128, 38, 218], None)) > 10.0);
    // Red is along u: towards +Z, then with the texture turned and mirrored.
    assert!(light(floor(z, [-0.1, 0.0], matt, [218, 128, 218], None)) > 10.0);
    assert!(light(floor(z, x, matt, [218, 128, 218], None)) > 10.0);
    assert!(light(floor([0.0, -0.1], x, matt, [38, 128, 218], None)) > 10.0);
    // Occlusion, metal and glow.
    assert!(light(floor(x, z, [0, 255, 0], flat, None)) < -20.0);
    assert!(light(floor(x, z, [255, 255, 255], flat, None)).abs() > 20.0);
    let green = floor(x, z, matt, flat, Some([0, 200, 0])).unwrap();
    assert!(green[1] > plain[1] + 20.0 && (green[0] - plain[0]).abs() < 2.0, "{green:?}");
    let _ = std::fs::remove_dir_all(dir);
}

fn widget(id: &str, kind: UiKind, rect: [f32; 4], text: Option<&str>, color: [f32; 4]) -> Placed {
    Placed {
        id: id.into(),
        kind,
        rect,
        text: text.map(str::to_string),
        image: None,
        font_size: 24.0,
        color,
        on_click: None,
        hovered: false,
        pressed: false,
    }
}

/// Pixels brighter than `min` luma in x, y, w, h.
fn bright(f: &Frame, r: [u32; 4], min: f32) -> usize {
    (r[1]..r[1] + r[3])
        .flat_map(|y| (r[0]..r[0] + r[2]).map(move |x| (x, y)))
        .filter(|(x, y)| luma(px(f, *x, *y)) > min)
        .count()
}

#[test]
fn hud_text_draws_where_it_is_measured_in_its_colour() {
    let dir = project("hud-text");
    let Some(mut r) = renderer(&dir) else { return };
    let w = World::new(); // 3D, default sky: draw on a black panel to see the ink.
    let measure = crate::text::TextEngine::default();
    let size = crate::hud::TextMeasure::measure(&measure, "Score: 120", 24.0);
    let back = widget("back", UiKind::Panel, [0.0, 0.0, 160.0, 60.0], None, [0.0, 0.0, 0.0, 1.0]);
    let text = widget(
        "score",
        UiKind::Text,
        [10.0, 10.0, size[0], size[1]],
        Some("Score: 120"),
        [1.0, 0.85, 0.0, 1.0],
    );
    let f = r.render(&w, &[], &[back.clone(), text.clone()], 160, 60).unwrap();
    let inside = [10, 10, size[0] as u32, size[1] as u32];
    let ink = bright(&f, inside, 60.0);
    assert!(ink > 80, "the text has ink: {ink}");
    let total = bright(&f, [0, 0, 160, 60], 60.0);
    assert_eq!(total, ink, "every inked pixel lies in the measured box");
    // In its colour: the brightest pixel is yellow (red and green, little blue).
    let mut best = [0u8; 3];
    for y in 0..60 {
        for x in 0..160 {
            let c = px(&f, x, y);
            if luma(c) > luma(best) {
                best = c;
            }
        }
    }
    assert!(best[0] > 200 && best[1] > 170 && best[2] < 60, "yellow ink: {best:?}");
    // Different text, different pixels; the same text, the same pixels.
    let other = Placed { text: Some("Score: 999".into()), ..text.clone() };
    let g = r.render(&w, &[], &[back.clone(), other], 160, 60).unwrap();
    assert_ne!(f.bgra, g.bgra);
    let again = r.render(&w, &[], &[back, text], 160, 60).unwrap();
    assert_eq!(f.bgra, again.bgra);
}

#[test]
fn button_labels_are_centred_and_readable_on_their_fill() {
    let dir = project("hud-button");
    let Some(mut r) = renderer(&dir) else { return };
    let w = World::new();
    let dark =
        widget("go", UiKind::Button, [20.0, 10.0, 120.0, 40.0], Some("Go"), [0.1, 0.1, 0.1, 1.0]);
    let f = r.render(&w, &[], std::slice::from_ref(&dark), 160, 60).unwrap();
    // Ink only in the middle third of the button.
    assert!(bright(&f, [60, 15, 40, 30], 150.0) > 20, "a light label on a dark button");
    assert_eq!(bright(&f, [22, 12, 30, 36], 150.0), 0, "the left of the button is plain fill");
    assert_eq!(bright(&f, [108, 12, 30, 36], 150.0), 0, "and the right");
    // A light button gets a dark label.
    let light = Placed { color: [0.95, 0.95, 0.95, 1.0], ..dark };
    let g = r.render(&w, &[], &[light], 160, 60).unwrap();
    let darkish = (15..45)
        .flat_map(|y| (60..100).map(move |x| (x, y)))
        .filter(|(x, y)| luma(px(&g, *x, *y)) < 80.0)
        .count();
    assert!(darkish > 20, "a dark label on a light button: {darkish}");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn a_full_glyph_atlas_starts_again_without_losing_this_frames_text() {
    let dir = project("hud-atlas");
    let Some(mut r) = renderer(&dir) else { return };
    let w = World::new();
    r.atlas = GlyphAtlas::new(64);
    // Earlier frames fill the small atlas with other glyphs.
    for t in ["ABCDEFG", "HIJKLMN", "OPQRSTU"] {
        let p = widget("t", UiKind::Text, [0.0, 0.0, 160.0, 40.0], Some(t), [1.0; 4]);
        r.render(&w, &[], &[p], 160, 40).unwrap();
    }
    let back = widget("b", UiKind::Panel, [0.0, 0.0, 160.0, 40.0], None, [0.0, 0.0, 0.0, 1.0]);
    let p = widget("t", UiKind::Text, [4.0, 4.0, 150.0, 32.0], Some("Wxyz"), [1.0; 4]);
    let f = r.render(&w, &[], &[back, p], 160, 40).unwrap();
    assert!(bright(&f, [0, 0, 160, 40], 100.0) > 40, "the new text still draws");
}

#[test]
fn editor_selects_front_mesh_frames_and_restores_play_pixels() {
    let dir = project("scene-pick");
    let Some(mut r) = renderer(&dir) else {
        return;
    };
    let mut world = World::new();
    camera(&mut world);
    let front =
        put(&mut world, "near", Transform { translation: [0., 1., 1.], ..Default::default() });
    let back = put(&mut world, "far", Transform::default());
    world.insert(front, MeshRenderer::default());
    world.insert(back, MeshRenderer::default());
    let draw = |r: &mut GameRenderer| r.render(&world, &[], &[], 161, 121).unwrap();
    let play = draw(&mut r);
    r.selection = Some(Selection::default());
    assert_eq!(draw(&mut r).bgra, play.bgra);
    let s = r.selection.as_mut().unwrap();
    assert!(s.apply(Some([80, 60])));
    assert_eq!(s.selected(), world.stable_id(front));
    assert!(!s.apply(Some([161, 0])));
    let outlined = draw(&mut r);
    let amber =
        |f: &Frame| f.bgra.as_chunks::<4>().0.iter().filter(|v| **v == [35, 185, 255, 255]).count();
    assert!(amber(&outlined) > 0);
    assert!(r.selection.as_mut().unwrap().apply(None));
    assert!(amber(&draw(&mut r)) > amber(&outlined));
    assert!(r.selection.as_mut().unwrap().apply(None));
    let _ = r.render(&world, &[], &[], 123, 93).unwrap();
    let s = r.selection.as_mut().unwrap();
    assert!(!s.apply(Some([130, 60])));
    assert!(s.apply(Some([0, 0])));
    assert_eq!(s.selected(), None);
    r.selection = None;
    assert_eq!(draw(&mut r).bgra, play.bgra);
}

#[test]
fn editor_picks_through_transparent_sprite_pixels() {
    let dir = project("pick-sprites");
    let Some(mut r) = renderer(&dir) else {
        return;
    };
    let mut world = World::new();
    let cam = put(&mut world, "camera", Transform::default());
    world.insert(cam, Camera2d { view_height: 10.0, ..Default::default() });
    let mut ids = Vec::new();
    for (order, file) in [(0, "back.png"), (1, "front.png")] {
        image::RgbaImage::from_fn(16, 16, |x, _| {
            image::Rgba([255, 255, 255, if order == 1 && x < 8 { 0 } else { 255 }])
        })
        .save(dir.join(file))
        .unwrap();
        let e = put(&mut world, file, Transform::default());
        world.insert(
            e,
            Sprite { image: file.into(), order, size: [8.0, 8.0], ..Default::default() },
        );
        ids.push(world.stable_id(e));
    }
    r.selection = Some(Selection::default());
    r.render(&world, &[], &[], 100, 100).unwrap();
    let s = r.selection.as_mut().unwrap();
    for (i, x) in [25, 75].into_iter().enumerate() {
        assert!(s.apply(Some([x, 50])));
        assert_eq!(s.selected(), ids[i]);
    }
}

/// G4-D11: what the editor's outline and picking cost per frame at 1080p.
///   cargo test -p bhippi-engine --release --lib selection_costs -- --ignored --nocapture
#[test]
#[ignore = "timing: run in release with --ignored"]
fn selection_costs_little_per_frame() {
    let dir = project("select-time");
    let Some(mut r) = renderer(&dir) else { return };
    let mut world = World::new();
    camera(&mut world);
    for i in 0..200 {
        let at = [(i % 20) as f32 - 10., (i / 20) as f32 * 0.5, -(i as f32) * 0.1];
        let e = put(&mut world, "box", Transform { translation: at, ..Default::default() });
        world.insert(e, MeshRenderer::default());
    }
    let near =
        put(&mut world, "near", Transform { translation: [0., 1., 1.], ..Default::default() });
    world.insert(near, MeshRenderer::default());
    let mut time = |selection: Option<Selection>| {
        r.selection = selection;
        let mut ms: Vec<f64> = (0..130)
            .map(|_| {
                let t = std::time::Instant::now();
                r.render(&world, &[], &[], 1920, 1080).unwrap();
                t.elapsed().as_secs_f64() * 1000.
            })
            .skip(10)
            .collect();
        ms.sort_by(f64::total_cmp);
        (ms[60], ms[114])
    };
    let play = time(None);
    let off = time(Some(Selection::default()));
    let mut chosen = Selection::default();
    chosen.restore(world.stable_id(near).unwrap());
    let on = time(Some(chosen));
    eprintln!(
        "1920x1080, 201 boxes, median and 95th percentile in ms: play {play:.2?}, editor {off:.2?}, selected {on:.2?}"
    );
    assert!(on.0 < 16.6, "the editor holds 60 fps with a selection");
}

#[test]
fn outdoor_atmosphere_is_optional_stable_and_respects_hidden_sky() {
    let dir = project("atmosphere");
    let Some(mut r) = renderer(&dir) else { return };
    let mut w = World::new();
    let camera = put(&mut w, "camera", Transform::default());
    w.insert(camera, Camera::default());
    let sky = put(&mut w, "sky", Transform::default());
    w.insert(sky, Sky::default());
    let render = |r: &mut GameRenderer, w: &World| r.render(w, &[], &[], 128, 96).unwrap().bgra;
    let original = render(&mut r, &w);
    let mut env = Environment::default();
    w.insert(sky, env.clone());
    assert_eq!(original, render(&mut r, &w));
    env.atmosphere = true;
    w.insert(sky, env.clone());
    let daylight = render(&mut r, &w);
    assert!(daylight != original);
    assert_eq!(daylight, render(&mut r, &w));
    env.show_sky = false;
    w.insert(sky, env.clone());
    let hidden = render(&mut r, &w);
    env.atmosphere = false;
    w.insert(sky, env);
    assert_eq!(hidden, render(&mut r, &w));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn empty_grid_moves_without_selection_and_returns_to_authored_view() {
    let Some(mut r) = renderer(&project("empty-navigation")) else { return };
    let mut w = World::new();
    let g = put(&mut w, "Grid", Transform { scale: [80., 1., 80.], ..Default::default() });
    w.insert(
        g,
        MeshRenderer { primitive: Some(Primitive::Plane), ground_grid: true, ..Default::default() },
    );
    let sky = put(&mut w, "Sky", Transform::default());
    w.insert(sky, Sky::default());
    w.insert(sky, Environment { atmosphere: true, ..Default::default() });
    r.selection = Some(Selection::default());
    let draw = |r: &mut GameRenderer| r.render(&w, &[], &[], 160, 112).unwrap().bgra;
    let first = draw(&mut r);
    r.selection.as_mut().unwrap().navigate([0.; 2], [0., 0., 1.], false);
    let zoomed = draw(&mut r);
    assert!(first != zoomed);
    r.selection.as_mut().unwrap().navigate([0.3, 0.1], [0.; 3], false);
    let rotated = draw(&mut r);
    assert!(zoomed != rotated);
    r.selection.as_mut().unwrap().navigate([0.; 2], [1., 0., 1.], false);
    assert!(rotated != draw(&mut r));
    r.selection = None;
    assert!(first == draw(&mut r));
    assert!(w.query::<Camera>().next().is_none());
}

/// While the camera moves pictures come without IDs and with an outline the
/// GPU draws. They look like the full one, and the full one that follows is
/// to the bit what a renderer that never moved draws.
#[test]
fn moving_pictures_look_the_same_and_the_still_one_is_exact() {
    let dir = project("moving");
    let (Some(mut r), Some(mut fresh)) = (renderer(&dir), renderer(&dir)) else { return };
    let mut w = World::new();
    camera(&mut w);
    let sun = put(&mut w, "sun", Transform { rotation: rotation_x(-50.0), ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, shadows: true, ..Default::default() });
    let mut put_mesh = |primitive, at: V3, scale: V3| {
        let t = Transform { translation: at, scale, ..Default::default() };
        let e = put(&mut w, "mesh", t);
        w.insert(e, MeshRenderer { primitive: Some(primitive), ..Default::default() });
        w.stable_id(e).unwrap()
    };
    put_mesh(Primitive::Plane, [0.0; 3], [20.0, 1.0, 20.0]);
    let lead = put_mesh(Primitive::Cube, [-1.0, 0.5, 0.0], [1.0; 3]);
    let other = put_mesh(Primitive::Sphere, [1.0, 0.5, 0.0], [1.0; 3]);
    // Before both of them: the line follows only what is seen.
    put_mesh(Primitive::Cube, [0.0, 0.5, 1.2], [1.0, 1.0, 0.2]);

    let (wide, high) = (320u32, 200u32);
    let views = |shading| {
        let mut s = Selection::default();
        s.views.set(vec![ViewState { shading, ..Default::default() }], 0);
        s.choose(Some(lead), &[other]);
        s
    };
    for shading in [Shading::Lit, Shading::Solid] {
        r.selection = Some(views(shading));
        let first = r.render(&w, &[], &[], wide, high).unwrap();
        assert!(r.selection.as_ref().unwrap().has_ids());
        let mut quick = None;
        for _ in 0..3 {
            let s = r.selection.as_mut().unwrap();
            s.views.navigate(0, [0.1, 0.0], [0.0; 3], true, 1.0, None, (wide, high));
            (s.keep, s.quick) = (true, true);
            quick = Some(r.render(&w, &[], &[], wide, high).unwrap());
            assert!(!r.selection.as_ref().unwrap().has_ids());
        }
        let quick = quick.unwrap();
        r.selection.as_mut().unwrap().keep = true;
        let still = r.render(&w, &[], &[], wide, high).unwrap();
        assert!(first.bgra != still.bgra && r.selection.as_ref().unwrap().has_ids());

        let mut s = views(shading);
        s.views = r.selection.as_ref().unwrap().views.clone();
        fresh.selection = Some(s);
        let exact = fresh.render(&w, &[], &[], wide, high).unwrap();
        assert!(exact.bgra == still.bgra, "{shading:?}: the still picture differs");

        let far = |a: &[u8; 4], b: &[u8; 4]| (0..3).any(|i| a[i].abs_diff(b[i]) > 40);
        let pairs = quick.bgra.as_chunks::<4>().0.iter().zip(still.bgra.as_chunks::<4>().0);
        let off = pairs.filter(|(a, b)| far(a, b)).count();
        let count = |f: &Frame, c: [u8; 3]| {
            f.bgra.as_chunks::<4>().0.iter().filter(|p| p[..3] == c).count() as f32
        };
        for (f, colour) in [(&quick, [163, 255, 67]), (&quick, [255, 255, 255])] {
            let (now, then) = (count(f, colour), count(&still, colour));
            assert!(then > 100.0, "{shading:?}: no line in {colour:?}");
            assert!((now / then - 1.0).abs() < 0.15, "{shading:?} {colour:?}: {now} for {then}");
        }
        // The line may stand a pixel beside: a small part of its length.
        assert!(off < 250, "{shading:?}: {off} pixels look different");

        // The same again draws nothing.
        r.selection.as_mut().unwrap().keep = true;
        let again = r.render(&w, &[], &[], wide, high).unwrap();
        assert!(again.bgra == still.bgra && r.selection.as_ref().unwrap().drawn() == 0);
    }
}
