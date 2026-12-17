//! Golden images of the game renderer (engine plan G2.27): a lit 3D scene
//! (sun with cascaded shadows, a point light, PBR shapes, the sky) and a 2D
//! scene (tiles and sprites), compared with references in
//! `tests/golden/game-*.png` by perceptual similarity.
//!
//! A missing reference is written when `BHIPPI_UPDATE_GOLDEN=1` (then look
//! at it before committing). Skipped without a graphics adapter.

use std::path::{Path, PathBuf};

use bhippi_engine::render::{
    Camera, Environment, EnvironmentMode, GameRenderer, Light, LightKind, MeshRenderer, Primitive,
    Sky, Surface,
};
use bhippi_engine::twod::{Camera2d, Grid, Sprite, Tilemap};
use bhippi_engine::world::{Name, Transform, World};

const MIN_SIMILARITY: f64 = 0.97;

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join(format!("{name}.png"))
}

fn put(w: &mut World, name: &str, t: Transform) -> bhippi_engine::world::Entity {
    let e = w.spawn();
    w.insert(e, Name(name.into()));
    w.insert(e, t);
    e
}

fn scene_3d() -> World {
    let mut w = World::new();
    let h = (-25f32).to_radians() / 2.0;
    let c = put(
        &mut w,
        "camera",
        Transform {
            translation: [0.0, 3.5, 7.0],
            rotation: [h.sin(), 0.0, 0.0, h.cos()],
            ..Default::default()
        },
    );
    w.insert(c, Camera::default());
    let sun =
        put(&mut w, "sun", Transform { rotation: [-0.5, 0.3, 0.1, 0.8], ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() });
    w.insert(sun, Sky::default());
    let floor = put(&mut w, "floor", Transform { scale: [20.0, 1.0, 20.0], ..Default::default() });
    w.insert(floor, MeshRenderer { primitive: Some(Primitive::Plane), ..Default::default() });
    for (i, (p, color, metal, rough)) in [
        (Primitive::Cube, [0.85, 0.25, 0.2, 1.0], 0.0, 0.6),
        (Primitive::Sphere, [0.9, 0.9, 0.92, 1.0], 1.0, 0.25),
        (Primitive::Cylinder, [0.2, 0.6, 0.9, 1.0], 0.0, 0.4),
        (Primitive::Capsule, [0.3, 0.8, 0.4, 1.0], 0.0, 0.8),
    ]
    .into_iter()
    .enumerate()
    {
        let e = put(
            &mut w,
            &format!("shape-{i}"),
            Transform {
                translation: [-3.0 + 2.0 * i as f32, 0.75, 0.0],
                scale: [1.5; 3],
                ..Default::default()
            },
        );
        w.insert(
            e,
            MeshRenderer {
                primitive: Some(p),
                surface: Surface { color, metallic: metal, roughness: rough, ..Default::default() },
                ..Default::default()
            },
        );
    }
    let bulb =
        put(&mut w, "bulb", Transform { translation: [0.0, 1.0, 2.0], ..Default::default() });
    w.insert(
        bulb,
        Light {
            kind: LightKind::Point,
            color: [1.0, 0.6, 0.3],
            intensity: 6.0,
            range: 5.0,
            ..Default::default()
        },
    );
    w
}

fn scene_2d(dir: &Path) -> World {
    let img = image::RgbaImage::from_fn(4, 1, |x, _| match x {
        0 => image::Rgba([120, 80, 50, 255]),
        1 => image::Rgba([140, 146, 156, 255]),
        2 => image::Rgba([52, 120, 220, 255]),
        _ => image::Rgba([250, 200, 40, 255]),
    });
    img.save(dir.join("tiles.png")).unwrap();
    let mut w = World::new();
    let c = put(&mut w, "camera", Transform::default());
    w.insert(
        c,
        Camera2d { view_height: 9.0, clear_color: [0.55, 0.78, 0.95, 1.0], ..Default::default() },
    );
    let mut tiles = vec![0; 16 * 3];
    for x in 0..16 {
        tiles[2 * 16 + x] = 1;
    }
    for t in &mut tiles[5..9] {
        *t = 2;
    }
    let map =
        put(&mut w, "level", Transform { translation: [-8.0, -2.0, 0.0], ..Default::default() });
    w.insert(
        map,
        Tilemap {
            tileset: "tiles.png".into(),
            grid: Grid { columns: 4, rows: 1 },
            tile_size: 1.0,
            width: 16,
            height: 3,
            tiles,
            solid: vec![1, 2],
        },
    );
    let p =
        put(&mut w, "player", Transform { translation: [-2.0, -3.5, 0.0], ..Default::default() });
    w.insert(
        p,
        Sprite {
            image: "tiles.png".into(),
            grid: Some(Grid { columns: 4, rows: 1 }),
            cell: 2,
            size: [1.0, 1.0],
            order: 1,
            ..Default::default()
        },
    );
    let coin =
        put(&mut w, "coin", Transform { translation: [2.0, -3.5, 0.0], ..Default::default() });
    w.insert(
        coin,
        Sprite {
            image: "tiles.png".into(),
            grid: Some(Grid { columns: 4, rows: 1 }),
            cell: 3,
            size: [0.6, 0.6],
            ..Default::default()
        },
    );
    w
}

fn check(name: &str, frame: bhippi_engine::render::Frame) {
    let mut rgba = frame.bgra;
    for px in rgba.chunks_mut(4) {
        px.swap(0, 2);
    }
    let got = image::RgbaImage::from_raw(frame.width, frame.height, rgba).unwrap();
    let path = golden(name);
    if !path.is_file() {
        if std::env::var("BHIPPI_UPDATE_GOLDEN").as_deref() == Ok("1") {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            got.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
            return;
        }
        panic!(
            "no reference {}; run with BHIPPI_UPDATE_GOLDEN=1, look at it, then commit it",
            path.display()
        );
    }
    let want = image::open(&path).unwrap().to_rgb8();
    let got = image::DynamicImage::ImageRgba8(got).to_rgb8();
    let sim = image_compare::rgb_hybrid_compare(&want, &got).unwrap().score;
    assert!(sim >= MIN_SIMILARITY, "{name}: similarity {sim:.4} (needs {MIN_SIMILARITY})");
}

#[test]
fn the_game_renderer_matches_its_references() {
    let dir = std::env::temp_dir().join(format!("bhippi-golden-game-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = match GameRenderer::new(&dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("no graphics adapter ({e}): skipped");
            return;
        }
    };
    check("game-3d", r.render(&scene_3d(), &[], &[], 480, 270).unwrap());
    check("game-2d", r.render(&scene_2d(&dir), &[], &[], 480, 270).unwrap());
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    std::fs::remove_dir_all(&dir).ok();
}

/// A room open to the front with a red and a green wall, a doorway of sun
/// and a lamp behind a screen.
fn scene_room() -> World {
    let mut w = World::new();
    let c = put(&mut w, "camera", Transform { translation: [0.0, 2.0, 8.5], ..Default::default() });
    w.insert(c, Camera { fov: 50.0, ..Default::default() });
    let sun =
        put(&mut w, "sun", Transform { rotation: [-0.35, 0.35, 0.14, 0.86], ..Default::default() });
    w.insert(sun, Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() });
    w.insert(sun, Sky::default());
    for (name, at, size, color) in [
        ("floor", [0.0, -0.25, 0.0], [8.0, 0.5, 8.0], [0.8, 0.8, 0.8]),
        ("ceiling", [0.0, 4.25, 0.0], [8.0, 0.5, 8.0], [0.8, 0.8, 0.8]),
        ("back", [0.0, 2.0, -4.0], [8.0, 4.0, 0.5], [0.8, 0.8, 0.8]),
        ("left", [-4.0, 2.0, 0.0], [0.5, 4.0, 8.0], [0.85, 0.12, 0.1]),
        ("right", [4.0, 2.0, 0.0], [0.5, 4.0, 8.0], [0.15, 0.7, 0.2]),
        ("screen", [1.8, 1.0, -1.5], [2.0, 2.0, 0.3], [0.8, 0.8, 0.8]),
        ("block", [-1.6, 0.75, 0.0], [1.5, 1.5, 1.5], [0.9, 0.9, 0.9]),
    ] {
        let e = put(&mut w, name, Transform { translation: at, scale: size, ..Default::default() });
        w.insert(
            e,
            MeshRenderer {
                primitive: Some(Primitive::Cube),
                surface: Surface {
                    color: [color[0], color[1], color[2], 1.0],
                    roughness: 0.9,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
    }
    let lamp =
        put(&mut w, "lamp", Transform { translation: [2.0, 1.2, -2.8], ..Default::default() });
    w.insert(
        lamp,
        Light { color: [1.0, 0.75, 0.45], intensity: 6.0, range: 8.0, ..Default::default() },
    );
    let env = w.spawn();
    w.insert(env, Environment::default());
    w
}

/// G3.27, C34: one room lit live, baked and by its lights alone.
#[test]
fn the_environment_modes_match_their_references() {
    use bhippi_engine::render::probes::{BakeOptions, bake};
    let dir = std::env::temp_dir().join(format!("bhippi-golden-light-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = match GameRenderer::new(&dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("no graphics adapter ({e}): skipped");
            return;
        }
    };
    let mut w = scene_room();
    let options = BakeOptions { spacing: 0.75, ..Default::default() };
    std::fs::write(dir.join("room.light"), bake(&w, &dir, &options).unwrap().to_bytes()).unwrap();
    let env = w.query::<Environment>().next().unwrap().0;
    for (name, mode, show_sky) in [
        ("light-live", EnvironmentMode::Live, true),
        ("light-baked", EnvironmentMode::Baked, true),
        ("light-none", EnvironmentMode::None, false),
    ] {
        let baked = (mode == EnvironmentMode::Baked).then(|| "room.light".to_string());
        w.insert(env, Environment { mode, show_sky, baked, ..Default::default() });
        check(name, r.render(&w, &[], &[], 480, 270).unwrap());
    }
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // A missing file says so and the sky lights the scene.
    let baked = Some("gone.light".to_string());
    w.insert(env, Environment { mode: EnvironmentMode::Baked, baked, ..Default::default() });
    check("light-live", r.render(&w, &[], &[], 480, 270).unwrap());
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    std::fs::remove_dir_all(&dir).ok();
}

/// G2.12: the HUD over the 2D scene: a see-through score card with text,
/// a centred message, and a hovered button with its label.
#[test]
fn the_hud_matches_its_reference() {
    use bhippi_engine::hud::Hud;
    use bhippi_engine::text::TextEngine;
    let dir = std::env::temp_dir().join(format!("bhippi-golden-hud-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = match GameRenderer::new(&dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("no graphics adapter ({e}): skipped");
            return;
        }
    };
    let file = serde_json::from_str(
        r#"{ "version": 1, "root": { "id": "root", "kind": "panel", "anchor": "stretch", "children": [
            { "id": "card", "kind": "panel", "anchor": "top-left", "offset": [12, 12], "size": [170, 44],
              "color": [0.05, 0.06, 0.08, 0.75], "children": [
                { "id": "score", "kind": "text", "anchor": "left", "offset": [12, 0], "text": "Score: 0", "font_size": 22 } ] },
            { "id": "message", "kind": "text", "anchor": "center", "text": "", "font_size": 32,
              "color": [1.0, 0.86, 0.2, 1.0] },
            { "id": "pause", "kind": "button", "anchor": "top-right", "offset": [12, 12], "size": [96, 36],
              "text": "Pause" } ] } }"#,
    )
    .unwrap();
    let mut hud = Hud::new(file);
    hud.set_text("score", "Score: 1250").unwrap();
    hud.set_text("message", "Level complete!").unwrap();
    hud.pointer_moved(Some([420.0, 30.0]));
    let placed = hud.layout([480.0, 270.0], &TextEngine::default());
    check("game-hud", r.render(&scene_2d(&dir), &[], &placed, 480, 270).unwrap());
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    std::fs::remove_dir_all(&dir).ok();
}
