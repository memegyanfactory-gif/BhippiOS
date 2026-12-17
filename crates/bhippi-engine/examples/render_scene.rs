//! Render a Bhippi project as a PNG with either the viewport or the CPU path tracer.
//! cargo run -p bhippi-engine --example render_scene -- ROOT realtime|path OUT.png W H SPP BOUNCES
use bhippi_engine::{
    files::prefab,
    render::{Camera, GameRenderer, film::display, math, probes::ReferenceCamera},
};
use std::{env, fs, path::Path, time::Instant};

fn main() -> Result<(), String> {
    let a: Vec<_> = env::args().collect();
    if !(a.len() == 8 || (a.len() == 9 && matches!(a[2].as_str(), "path" | "bhippi-renderer"))) {
        return Err("ROOT realtime|path OUT.png WIDTH HEIGHT SAMPLES BOUNCES [FILM_ERROR]".into());
    }
    let root = Path::new(&a[1]);
    let num = |i: usize| a[i].parse::<u32>().map_err(|e| e.to_string());
    let (width, height, samples, bounces) = (num(4)?, num(5)?, num(6)?, num(7)?);
    if !(1..=8192).contains(&width)
        || !(1..=8192).contains(&height)
        || !(1..=65536).contains(&samples)
        || bounces > 128
    {
        return Err("Invalid resolution, samples or depth".into());
    }
    let load = |file: &str| fs::read_to_string(root.join(file)).map_err(|e| e.to_string());
    let project: serde_json::Value =
        serde_json::from_str(&load("game.json")?).map_err(|e| e.to_string())?;
    let file = project["start_scene"].as_str().ok_or("Missing start_scene")?;
    let scene = load(file)?;
    let world = prefab::load(&scene, &bhippi_engine::registry(), file, &prefab::from_project(root))
        .map_err(|e| e.message)?;
    let start = Instant::now();
    let bytes = match a[2].as_str() {
        "eevee-plus" | "realtime" => {
            let mut r = GameRenderer::new(root)?;
            let f = r.render(&world, &[], &[], width, height)?;
            if !r.errors.is_empty() {
                return Err(format!("{:?}", r.errors));
            }
            f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect::<Vec<_>>()
        }
        "bhippi-renderer" | "path" => {
            let (e, cam) = world.query::<Camera>().next().ok_or("Missing camera")?;
            let m = world.world_matrix(e);
            let camera = ReferenceCamera {
                eye: math::point(&m, [0.; 3]),
                target: math::point(&m, [0., 0., -1.]),
                up: [m[1][0], m[1][1], m[1][2]],
                vertical_fov: cam.fov,
                resolution: height,
                samples,
                bounces,
            };
            let error = a
                .get(8)
                .map(|s| s.parse::<f32>())
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or(0.);
            let (pixels, used) =
                camera.sample_film(&world, root, width, error).map_err(|e| e.to_string())?;
            println!(
                "camera samples {used}, mean {:.2} spp",
                used as f64 / f64::from(width * height)
            );
            pixels.into_iter().flat_map(display).collect()
        }
        _ => return Err("Choose eevee-plus or bhippi-renderer".into()),
    };
    println!("{} {}x{} render {:.3} s", a[2], width, height, start.elapsed().as_secs_f64());
    image::save_buffer(&a[3], &bytes, width, height, image::ColorType::Rgb8)
        .map_err(|e| e.to_string())
}
