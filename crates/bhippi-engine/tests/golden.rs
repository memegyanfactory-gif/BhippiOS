//! Golden images (engine plan G1.15, §16.1): the viewer's look rules and
//! overlays rendered on fixed scenes and compared with reference images in
//! `tests/golden/` by a perceptual measure (`image-compare`'s hybrid score:
//! structural similarity on brightness, error on colour; 1.0 is identical).
//!
//! - A scene whose score falls below [`MIN_SCORE`] fails; the frame and a
//!   difference map go to `target/golden/` to look at.
//! - A missing reference fails too. References are written only on
//!   purpose: `set BHIPPI_BLESS_GOLDEN=1` and run the test, then look at
//!   the new images before committing them.
//! - Runs on the real GPU, else Windows' software renderer; without any
//!   adapter it says so and passes.

use bhippi_engine::{View, Viewer, built_in_environment};
use bhippi_formats::{Bone, Material, Mesh, Model, Texture};

const W: u32 = 256;
const H: u32 = 256;
/// The pane colour (linear).
const BG: [f32; 3] = [0.03, 0.03, 0.035];
/// The lowest hybrid score that passes. Two renders on one GPU score 1.0;
/// the margin allows another GPU's rounding.
const MIN_SCORE: f64 = 0.98;

fn sphere(material: Option<usize>) -> Mesh {
    let (rings, segments) = (32u32, 64u32);
    let mut m = Mesh { name: "sphere".into(), material, ..Default::default() };
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let theta = v * std::f32::consts::PI;
        for s in 0..=segments {
            let u = s as f32 / segments as f32;
            let phi = u * std::f32::consts::TAU;
            let n = [theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin()];
            m.positions.push([n[0], n[1] + 1.0, n[2]]);
            m.normals.push(n);
            m.uvs.push([u, v]);
        }
    }
    let row = segments + 1;
    for r in 0..rings {
        for s in 0..segments {
            let a = r * row + s;
            m.indices.extend_from_slice(&[a, a + row, a + 1, a + 1, a + row, a + row + 1]);
        }
    }
    m
}

fn checker() -> Texture {
    let n = 64u32;
    let rgba = (0..n * n)
        .flat_map(|i| {
            let (x, y) = (i % n, i / n);
            if ((x / 8) + (y / 8)) % 2 == 0 { [200, 60, 40, 255] } else { [240, 230, 210, 255] }
        })
        .collect();
    Texture { width: n, height: n, rgba }
}

fn one_material(material: Material, textures: Vec<Texture>) -> Model {
    Model {
        meshes: vec![sphere(Some(0))],
        materials: vec![material],
        textures,
        ..Default::default()
    }
}

fn clay() -> Model {
    Model { meshes: vec![sphere(None)], ..Default::default() }
}

fn textured() -> Model {
    one_material(
        Material { base_color_texture: Some(0), base_color: [1.0; 4], ..Default::default() },
        vec![checker()],
    )
}

fn metal() -> Model {
    one_material(
        Material {
            base_color: [0.95, 0.75, 0.4, 1.0],
            metallic: 1.0,
            roughness: 0.15,
            ..Default::default()
        },
        Vec::new(),
    )
}

fn with_skeleton(mut m: Model) -> Model {
    let up = |y: f32| {
        let mut x = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        x[3][1] = y;
        x
    };
    m.bones = vec![
        Bone { name: "root".into(), parent: None, rest: up(0.2), inherit: true, joint: true },
        Bone { name: "spine".into(), parent: Some(0), rest: up(0.8), inherit: true, joint: true },
        Bone { name: "head".into(), parent: Some(1), rest: up(0.7), inherit: true, joint: true },
    ];
    m
}

/// Every golden scene: (name, model, how the view differs from the default).
/// A golden scene: its name, model and how its view differs from the default.
type Scene = (&'static str, Model, Box<dyn Fn(&mut View)>);

fn scenes() -> Vec<Scene> {
    vec![
        ("clay", clay(), Box::new(|_: &mut View| {})),
        ("textured_matte", textured(), Box::new(|_: &mut View| {})),
        ("metal_matte", metal(), Box::new(|_: &mut View| {})),
        ("metal_true_material", metal(), Box::new(|v: &mut View| v.true_material = true)),
        ("wireframe", clay(), Box::new(|v: &mut View| v.overlays.wireframe = true)),
        ("normals", clay(), Box::new(|v: &mut View| v.overlays.normals = true)),
        ("uv_checker", textured(), Box::new(|v: &mut View| v.overlays.uv_checker = true)),
        ("skeleton", with_skeleton(clay()), Box::new(|v: &mut View| v.overlays.skeleton = true)),
        ("bounds", clay(), Box::new(|v: &mut View| v.overlays.bounds = true)),
        ("gizmo", clay(), Box::new(|v: &mut View| v.overlays.gizmo = true)),
        ("transparent", textured(), Box::new(|v: &mut View| v.transparent = true)),
    ]
}

fn render(viewer: &mut Viewer, model: &Model, change: &dyn Fn(&mut View)) -> image::RgbaImage {
    viewer.set_model(model);
    let mut view = View::framing(model.bounds().expect("geometry"), W, H);
    view.background = BG;
    view.overlays.gizmo = false;
    change(&mut view);
    let f = viewer.render(&view).expect("frame");
    let rgba: Vec<u8> = f.bgra.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    image::RgbaImage::from_raw(f.width, f.height, rgba).expect("frame size")
}

#[test]
fn the_viewer_matches_its_golden_images() {
    let mut viewer = match Viewer::new() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("no graphics adapter ({e}): golden images skipped");
            return;
        }
    };
    viewer.set_environment(&built_in_environment("studio_small_09").expect("built-in light"));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let golden = root.join("tests/golden");
    let out = root.join("../../target/golden");
    let _ = std::fs::create_dir_all(&out);
    let bless = std::env::var_os("BHIPPI_BLESS_GOLDEN").is_some_and(|v| v == "1");
    let mut failures = Vec::new();
    for (name, model, change) in scenes() {
        let frame = render(&mut viewer, &model, change.as_ref());
        let path = golden.join(format!("{name}.png"));
        if bless {
            std::fs::create_dir_all(&golden).expect("golden folder");
            frame.save(&path).expect("write golden");
            eprintln!("wrote {}", path.display());
            continue;
        }
        let Ok(want) = image::open(&path) else {
            failures.push(format!(
                "{name}: no reference image (set BHIPPI_BLESS_GOLDEN=1 to write it)"
            ));
            continue;
        };
        let want = want.to_rgba8();
        match image_compare::rgba_hybrid_compare(&frame, &want) {
            Ok(s) => {
                eprintln!("{name}: score {:.5}", s.score);
                if s.score < MIN_SCORE {
                    let _ = frame.save(out.join(format!("{name}.png")));
                    let _ = s.image.to_color_map().save(out.join(format!("{name}_diff.png")));
                    failures.push(format!("{name}: score {:.4} < {MIN_SCORE}", s.score));
                }
            }
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    assert!(failures.is_empty(), "golden images differ:\n  {}", failures.join("\n  "));
}

/// The measure itself: a frame matches itself exactly and clearly differs
/// from another scene (so a broken comparison cannot pass everything).
#[test]
fn the_golden_measure_tells_scenes_apart() {
    let Ok(mut viewer) = Viewer::new() else { return };
    viewer.set_environment(&built_in_environment("studio_small_09").expect("built-in light"));
    let a = render(&mut viewer, &clay(), &|_| {});
    let again = render(&mut viewer, &clay(), &|_| {});
    let b = render(&mut viewer, &textured(), &|_| {});
    let same = image_compare::rgba_hybrid_compare(&a, &again).expect("compare").score;
    let other = image_compare::rgba_hybrid_compare(&a, &b).expect("compare").score;
    assert!(same > 0.9999, "the same scene scored {same}");
    assert!(other < MIN_SCORE, "clay and a textured sphere scored {other}");
}
