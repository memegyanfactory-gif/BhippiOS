//! What a picture of a project's running game costs, stage by stage.
//! cargo run -p bhippi-engine --release --example picture_cost -- ROOT [OUT.png] [PICTURES]
use bhippi_engine::files::prefab;
use bhippi_engine::render::{GameRenderer, MeshRenderer};
use std::collections::BTreeMap;
use std::{env, fs, path::Path, time::Instant};

const SIZE: (u32, u32) = (1920, 1080);

fn main() -> Result<(), String> {
    let a: Vec<_> = env::args().collect();
    let root = a.get(1).map(Path::new).ok_or("ROOT [OUT.png] [PICTURES]")?;
    let count: usize = a.get(3).and_then(|n| n.parse().ok()).unwrap_or(60);
    let read = |file: &str| fs::read_to_string(root.join(file)).map_err(|e| e.to_string());
    let game: serde_json::Value =
        serde_json::from_str(&read("game.json")?).map_err(|e| e.to_string())?;
    let file = game["start_scene"].as_str().ok_or("Missing start_scene")?;
    let from = prefab::from_project(root);
    let world = prefab::load(&read(file)?, &bhippi_engine::registry(), file, &from)
        .map_err(|e| e.message)?;
    let mut r = GameRenderer::new(root)?;
    let start = Instant::now();
    let f = r.render(&world, &[], &[], SIZE.0, SIZE.1)?;
    let meshes = world.query::<MeshRenderer>().count();
    println!("first picture, all files read: {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    if let Some(out) = a.get(2) {
        let rgb: Vec<u8> =
            f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        image::save_buffer(out, &rgb, f.width, f.height, image::ColorType::Rgb8)
            .map_err(|e| e.to_string())?;
    }
    for _ in 0..5 {
        r.render(&world, &[], &[], SIZE.0, SIZE.1)?;
    }
    r.stages.on = true;
    let mut whole = Vec::new();
    let mut stages: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for _ in 0..count {
        r.stages.cpu.clear();
        r.stages.gpu.clear();
        let start = Instant::now();
        r.render(&world, &[], &[], SIZE.0, SIZE.1)?;
        whole.push(start.elapsed().as_secs_f64() * 1e3);
        for (kind, all) in [("cpu", &r.stages.cpu), ("gpu", &r.stages.gpu)] {
            for (name, ms) in all {
                stages.entry(format!("{kind} {name}")).or_default().push(*ms);
            }
        }
    }
    let mid = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    println!("{meshes} meshes, {}x{}: {:.1} ms a picture", SIZE.0, SIZE.1, mid(&mut whole));
    for (name, mut ms) in stages {
        println!("  {name}: {:.2} ms", mid(&mut ms));
    }
    if r.errors.is_empty() { Ok(()) } else { Err(format!("{:?}", r.errors)) }
}
