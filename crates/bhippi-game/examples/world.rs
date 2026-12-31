//! Makes the models of a world around its views, as Bhippi does while a game
//! runs, takes a picture from each view and says how long that takes and how
//! large it is: `world <project> <pictures' folder> [view …]` (all views, if
//! none is named by number).

use std::path::Path;
use std::time::{Duration, Instant};

use bhippi_engine::files::prefab;
use bhippi_engine::land::{Land, Landscape, View};
use bhippi_engine::render::GameRenderer;
use bhippi_game::pieces::Maker;
use serde_json::{Value, json};

const SCENE: &str = "scenes/main.scene.json";

fn component<'a>(scene: &'a mut Value, name: &str) -> Result<&'a mut Value, String> {
    let all = scene["entities"].as_array_mut().ok_or("a scene without entities")?;
    let mut found = all.iter_mut().filter_map(|e| e["components"].get_mut(name));
    found.next().ok_or(format!("no {name} in the scene"))
}

/// The models of a folder, without their versions for farther off, and the
/// megabytes of all.
fn there(folder: &Path) -> (usize, f64) {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let files = files.filter(|f| f.path().extension().is_some_and(|e| e == "glb"));
    let sizes: Vec<_> = files.filter_map(|f| Some(f.metadata().ok()?.len())).collect();
    (sizes.len() / 4, sizes.iter().sum::<u64>() as f64 / 1e6)
}

/// Waits until everything that shows from the view has its model.
fn make(root: &Path, land: &Land, of: &Landscape, view: &View) {
    let (before, started) = (there(&root.join(&of.pieces)), Instant::now());
    let (mut still, mut last) = (0, usize::MAX);
    while still < 3 {
        land.want(root, of, view.at);
        std::thread::sleep(Duration::from_millis(2100));
        let making = land.made(root, of).making;
        still = if making == 0 { still + 1 } else { 0 };
        if making != last {
            last = making;
            println!("  {:>4.0} s: {last} to go", started.elapsed().as_secs_f32());
        }
    }
    let (after, took) = (there(&root.join(&of.pieces)), started.elapsed().as_secs_f32() - 6.3);
    let (more, mb) = (after.0 - before.0, after.1 - before.1);
    println!("{}: {more} models more, {mb:.0} MB, {took:.0} s", view.name);
}

/// The scene with its camera where the view stands, at its hour.
fn seen(scene: &Value, view: &View) -> Result<String, String> {
    let mut scene = scene.clone();
    let d: Vec<f32> = (0..3).map(|k| view.to[k] - view.at[k]).collect();
    let (yaw, pitch) = (d[0].atan2(-d[2]) / -2.0, d[1].atan2(d[0].hypot(d[2])) / 2.0);
    let (sy, cy, sx, cx) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    let entities = scene["entities"].as_array_mut().ok_or("a scene without entities")?;
    let camera = entities.iter_mut().find(|e| e["components"].get("camera").is_some());
    camera.ok_or("no camera in the scene")?["components"]["transform"] =
        json!({ "translation": view.at, "rotation": [cy * sx, sy * cx, -sy * sx, cy * cx] });
    let day = component(&mut scene, "day")?;
    day["hour"] = json!(view.hour);
    day["rain"] = json!(if view.rain { 1.0 } else { 0.0 });
    Ok(scene.to_string())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, out, chosen @ ..] = &args[..] else {
        return Err("world <project> <pictures' folder> [view …]".into());
    };
    let (root, out) = (Path::new(root), Path::new(out));
    let mut scene: Value = std::fs::read_to_string(root.join(SCENE))
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))?;
    let of: Landscape = serde_json::from_value(component(&mut scene, "landscape")?.clone())
        .map_err(|e| e.to_string())?;
    let land = Land::load(root, &of.file)?;
    let chosen: Vec<usize> = chosen.iter().filter_map(|a| a.parse().ok()).collect();
    let mut maker = None;
    Maker::open(&mut maker, root);
    std::thread::sleep(Duration::from_secs(1));
    let mut renderer = GameRenderer::new(root)?;
    for (i, view) in land.views.iter().enumerate() {
        if !chosen.is_empty() && !chosen.contains(&i) {
            continue;
        }
        make(root, &land, &of, view);
        let world = prefab::load(
            &seen(&scene, view)?,
            &bhippi_engine::registry(),
            SCENE,
            &prefab::from_project(root),
        );
        let (world, started) = (world.map_err(|e| e.message)?, Instant::now());
        let (w, h) = (1600, 900);
        let picture = renderer.render(&world, &[], &[], w, h)?;
        let first = started.elapsed().as_secs_f32();
        let rgb: Vec<u8> =
            picture.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let file = out.join(format!("view{i}.png"));
        image::save_buffer(file, &rgb, w, h, image::ColorType::Rgb8).map_err(|e| e.to_string())?;
        let mut later = Vec::new();
        for _ in 0..12 {
            let started = Instant::now();
            renderer.render(&world, &[], &[], w, h)?;
            later.push(started.elapsed().as_secs_f32() * 1000.0);
        }
        later.sort_by(f32::total_cmp);
        println!("  picture {i}: {first:.1} s the first time, then {:.0} ms", later[6]);
        for e in renderer.errors.drain(..) {
            println!("  {e}");
        }
    }
    Ok(())
}
