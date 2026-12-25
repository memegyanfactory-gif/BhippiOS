//! Draws people to look at: `look <folder> <settings.json>`, where the file
//! holds a list of `{ "name": …, settings… }`. Each gives `<name>.png`: the
//! whole person, head and face, or the clips and views in `"poses"`.

use bhippi_engine::viewer::{View, Viewer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(args.next().ok_or("give a folder")?);
    let list = std::fs::read_to_string(args.next().ok_or("give a settings file")?)?;
    let people: Vec<serde_json::Map<String, serde_json::Value>> = serde_json::from_str(&list)?;
    let mut viewer = Viewer::new()?;
    let light = bhippi_engine::hdri::BUILT_IN[0].0;
    viewer.set_environment(&bhippi_engine::built_in_environment(light)?);
    for mut person in people {
        let name = person.remove("name").and_then(|n| n.as_str().map(String::from));
        let name = name.unwrap_or_else(|| "person".into());
        // "poses": [["walk", 0.2, "body"], …]: clip, time, and what to look at.
        let poses: Vec<(String, f32, String, f32)> = match person.remove("poses") {
            Some(p) => serde_json::from_value(p)?,
            None => ["body", "head", "face"].map(|w| (String::new(), 0.0, w.into(), 0.0)).to_vec(),
        };
        // "only": some pieces (and the eyes), to see behind the others.
        let only = person.remove("only").map(serde_json::from_value::<Vec<String>>).transpose()?;
        let settings: bhippi_character::Settings = serde_json::from_value(person.into())?;
        let start = std::time::Instant::now();
        let made = bhippi_character::make(&settings)?;
        let took = start.elapsed();
        let file = folder.join(format!("{name}.glb"));
        let mut made = made;
        if let Some(only) = &only {
            made.parts.retain(|p| only.contains(&p.asset.name) || p.asset.name == "eyes");
        }
        let bytes = made.glb(&name)?;
        std::fs::write(&file, &bytes)?;
        let faces: usize = made.parts.iter().map(|p| p.asset.indices.len() / 3).sum();
        let model = bhippi_formats::read(&file)?;
        viewer.set_model(&model);
        let (lo, hi) = model.bounds().ok_or("empty")?;
        let size = [0, 1, 2].map(|k| format!("{:.3}", hi[k] - lo[k])).join(" ");
        let kb = bytes.len() / 1024;
        for p in &made.parts {
            print!("{} {}k  ", p.asset.name, p.asset.indices.len() / 3000);
        }
        println!("{name}: {took:.1?}, {faces} triangles, {kb} KB, size {size} m");
        let eyes = &made.parts.iter().find(|p| p.asset.name == "eyes").ok_or("no eyes")?.asset;
        let y = eyes.positions.iter().map(|p| p[1]).sum::<f32>() / eyes.positions.len() as f32;
        const SIDE: u32 = 512;
        let mut sheet = image::RgbaImage::new(SIDE * poses.len() as u32, SIDE);
        for (i, (clip, time, what, yaw)) in poses.into_iter().enumerate() {
            let bounds = match what.as_str() {
                "head" => ([-0.07, y - 0.09, -0.02], [0.07, y + 0.07, 0.12]),
                "face" => ([-0.05, y - 0.075, 0.04], [0.05, y + 0.025, 0.12]),
                "mouth" => ([-0.022, y - 0.085, 0.06], [0.022, y - 0.045, 0.12]),
                "hand" => ([hi[0] - 0.16, y * 0.44, 0.02], [hi[0], y * 0.55, 0.16]),
                "torso" => ([-0.16, y - 0.62, -0.1], [0.16, y - 0.12, 0.14]),
                "hairline" => ([-0.05, y + 0.01, 0.02], [0.05, y + 0.1, 0.12]),
                "legs" => ([-0.1, 0.0, -0.3], [0.1, 0.8, 0.3]),
                _ => ([-0.1, lo[1] + 0.2, -0.2], [0.1, hi[1] - 0.2, 0.2]),
            };
            let mut view = View::framing(bounds, SIDE, SIDE);
            (view.yaw, view.pitch) = (yaw.to_radians(), 4f32.to_radians());
            view.background = [0.09; 3];
            view.true_material = true;
            view.overlays.gizmo = false;
            view.pose = model.clips.iter().position(|c| c.name == clip).map(|c| (c, time));
            let f = viewer.render(&view)?;
            let rgba =
                f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            let img = image::RgbaImage::from_raw(f.width, f.height, rgba).ok_or("damaged")?;
            image::imageops::replace(&mut sheet, &img, i64::from(i as u32 * SIDE), 0);
        }
        sheet.save(folder.join(format!("{name}.png")))?;
    }
    Ok(())
}
