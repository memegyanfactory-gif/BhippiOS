//! Render a Bhippi project as a PNG with either the viewport or the CPU path tracer.
//! cargo run -p bhippi-engine --example render_scene -- ROOT realtime|path OUT.png W H SPP BOUNCES
use bhippi_engine::{
    files::prefab,
    render::{Camera, GameRenderer, math, probes::ReferenceCamera},
};
use std::{env, fs, path::Path, time::Instant};

fn display(x: f32) -> u8 {
    let x = x.max(0.);
    let v = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0., 1.);
    let enc = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
    (enc * 255.).round() as u8
}
fn main() -> Result<(), String> {
    let a: Vec<_> = env::args().collect();
    if a.len() != 8 {
        return Err("ROOT realtime|path OUT.png WIDTH HEIGHT SAMPLES BOUNCES".into());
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
            camera
                .render_film(&world, root, width)
                .map_err(|e| e.to_string())?
                .into_iter()
                .flat_map(|c| c.map(display))
                .collect()
        }
        _ => return Err("Choose eevee-plus or bhippi-renderer".into()),
    };
    println!("{} {}x{} render {:.3} s", a[2], width, height, start.elapsed().as_secs_f64());
    image::save_buffer(&a[3], &bytes, width, height, image::ColorType::Rgb8)
        .map_err(|e| e.to_string())
}
