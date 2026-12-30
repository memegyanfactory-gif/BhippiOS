//! What the tools of the vehicles and of the buildings share: pictures of what
//! was made, and its files for the page `docs/vehicles/index.html`.

use std::path::Path;

use base64::Engine;
use bhippi_vehicle::look::{Studio, Style, View};
use bhippi_vehicle::{Spec, Vehicle};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn views(studio: &Studio, list: &str) -> Res<Vec<View>> {
    let mut out = Vec::new();
    for one in list.split([';', '|']).flat_map(|p| {
        // Letters are parted by commas, numbers belong together.
        if p.split(',').all(|x| x.trim().parse::<f64>().is_err()) {
            p.split(',').map(str::to_string).collect::<Vec<_>>()
        } else {
            vec![p.to_string()]
        }
    }) {
        out.push(match one.trim() {
            "q" => studio.whole(38.0, 12.0),
            "s" => studio.whole(90.0, 3.0),
            "b" => studio.whole(142.0, 14.0),
            "f" => studio.whole(0.0, 4.0),
            "r" => studio.whole(180.0, 5.0),
            "t" => studio.whole(90.0, 89.0),
            "o" => studio.whole(-52.0, 30.0),
            other => {
                let n: Vec<f64> =
                    other.split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>()?;
                if n.len() < 6 {
                    return Err(format!("a view is yaw,pitch,dist,x,y,z, not {other}").into());
                }
                View {
                    yaw: n[0],
                    pitch: n[1],
                    dist: n[2],
                    aim: [n[3], n[4], n[5]],
                    fov: n.get(6).copied().unwrap_or(24.0),
                }
            }
        });
    }
    Ok(out)
}

pub fn sheet(
    studio: &Studio,
    list: &str,
    (w, h): (usize, usize),
    style: Style,
    to: &Path,
) -> Res<()> {
    let all = views(studio, list)?;
    let across = if all.len() > 3 { 3.min(all.len()) } else { all.len().min(2) };
    let down = all.len().div_ceil(across);
    let mut px = vec![24u8; w * across * h * down * 3];
    for (i, view) in all.iter().enumerate() {
        let one = studio.picture(view, w, h, style);
        let (ox, oy) = (i % across * w, i / across * h);
        for y in 0..h {
            let at = ((oy + y) * w * across + ox) * 3;
            px[at..at + w * 3].copy_from_slice(&one[y * w * 3..(y + 1) * w * 3]);
        }
    }
    save(&px, w * across, h * down, to)
}

fn save(px: &[u8], w: usize, h: usize, to: &Path) -> Res<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    image::save_buffer(to, px, w as u32, h as u32, image::ColorType::Rgb8)?;
    Ok(())
}

/// One piece for the viewer: its model, a picture and its card. `section` is
/// where the page shows it; empty: among the vehicles.
pub fn pack(dir: &Path, id: &str, spec: &Spec, v: &Vehicle, section: &str) -> Res<()> {
    std::fs::create_dir_all(dir)?;
    let bytes = write_model(dir, id, &v.glb()?)?;
    let studio = Studio::new(&v.scene);
    save(
        &studio.picture(&studio.whole(40.0, 11.0), 480, 270, Style::Full),
        480,
        270,
        &dir.join(format!("{id}.png")),
    )?;
    // The page finds the lights in the model itself.
    let mut facts = serde_json::to_value(&v.facts)?;
    if let Some(f) = facts.as_object_mut() {
        f.remove("lights");
    }
    let mut card = serde_json::json!({
        "id": id, "name": spec.name, "kind": spec.kind, "category": spec.category, "maker": "claude", "pair": spec.pair,
        "about": spec.about, "facts": facts, "file": format!("data/{id}.js"), "bytes": bytes,
        "paint": spec.paint, "thumb": format!("data/{id}.png"), "order": spec.order,
    });
    if !section.is_empty() {
        card["section"] = section.into();
    }
    std::fs::write(dir.join(format!("{id}.card.json")), serde_json::to_string_pretty(&card)?)?;
    Ok(())
}

fn write_model(dir: &Path, id: &str, glb: &[u8]) -> Res<usize> {
    use std::io::Write;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
    gz.write_all(glb)?;
    let text = base64::engine::general_purpose::STANDARD.encode(gz.finish()?);
    std::fs::write(
        dir.join(format!("{id}.js")),
        format!("window.vehicleData(\"{id}\",\"{text}\");\n"),
    )?;
    Ok(glb.len())
}

/// The list of all that is there, from the cards.
pub fn index(dir: &Path) -> Res<()> {
    let mut cards: Vec<serde_json::Value> = Vec::new();
    for f in std::fs::read_dir(dir)? {
        let p = f?.path();
        if p.to_string_lossy().ends_with(".card.json") {
            cards.push(serde_json::from_str(&std::fs::read_to_string(p)?)?);
        }
    }
    let key = |c: &serde_json::Value| {
        (
            c["order"].as_i64().unwrap_or(99),
            c["maker"].as_str().unwrap_or("").to_string(),
            c["id"].to_string(),
        )
    };
    cards.sort_by_key(key);
    std::fs::write(
        dir.join("index.js"),
        format!("window.VEHICLES = {};\n", serde_json::to_string_pretty(&cards)?),
    )?;
    println!("{} pieces in the viewer", cards.len());
    Ok(())
}
