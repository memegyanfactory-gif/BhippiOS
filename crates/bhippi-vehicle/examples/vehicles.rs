//! Makes vehicles from their settings files, to look at.
//!
//! ```text
//! cargo run -p bhippi-vehicle --example vehicles -- [options] files...
//!   --out DIR        the .glb files go there
//!   --look FILE.png  one picture with several views of each file
//!   --views LIST     q s f r t b: three-quarter, side, front, rear, top,
//!                    back three-quarter; or yaw,pitch,dist,x,y,z
//!   --style S        full, wire or zebra
//!   --size WxH       of one view
//!   --pose LIST      moving parts elsewhere: turret=30,gear=90
//!   --shape MASTER   only the bare master surface
//!   --gauge          only a list of its shut lines: gap, steps, folds
//!   --count          only how many quads each panel and part has
//!   --lamps          only its lamps: what each does, and where
//!   --viewer DIR     data for docs/vehicles/index.html
//! ```

use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine;
use bhippi_vehicle::look::{Studio, Style, View};
use bhippi_vehicle::{FILE, Spec};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> Res<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let (mut out, mut look, mut shape, mut viewer) = (None, None, None, None);
    let mut views = "q,s,b,f,r,t".to_string();
    let mut style = Style::Full;
    let mut size = (760usize, 430usize);
    let (mut gauge, mut lamps) = (false, false);
    // Scripts of old set a variable; they get the picture as well.
    let (mut count, asked) = (false, std::env::var_os("COUNT").is_some());
    let mut pose: Vec<(String, f64)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut next = || args.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(next()?)),
            "--look" => look = Some(PathBuf::from(next()?)),
            "--views" => views = next()?,
            "--shape" => shape = Some(next()?),
            "--gauge" => gauge = true,
            "--count" => count = true,
            "--lamps" => lamps = true,
            "--pose" => {
                for one in next()?.split([',', ';']) {
                    let (n, by) = one.split_once('=').ok_or("a pose is like turret=30")?;
                    pose.push((n.trim().into(), by.trim().parse()?));
                }
            }
            "--viewer" => viewer = Some(PathBuf::from(next()?)),
            "--size" => {
                let s = next()?;
                let (w, h) = s.split_once('x').ok_or("a size is like 760x430")?;
                size = (w.parse()?, h.parse()?);
            }
            "--style" => {
                style = match next()?.as_str() {
                    "wire" => Style::Wire,
                    "zebra" => Style::Zebra,
                    _ => Style::Full,
                }
            }
            f => files.push(f.into()),
        }
    }
    let mut failed = 0;
    for f in &files {
        let started = Instant::now();
        let id = f
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.trim_end_matches(FILE).trim_end_matches(".json").to_string())
            .unwrap_or_default();
        if gauge {
            let seams = bhippi_vehicle::load(f).and_then(|spec| bhippi_vehicle::gauge(&spec));
            match seams {
                Ok(s) => print_seams(&id, &s),
                Err(e) => {
                    println!("{id}: {e}");
                    failed += 1;
                }
            }
            continue;
        }
        if count || lamps || asked {
            let said = bhippi_vehicle::load(f)
                .and_then(|spec| if lamps { print_lamps(&id, &spec) } else { print_counts(&spec) });
            if let Err(e) = said {
                println!("{id}: {e}");
                failed += 1;
                continue;
            }
        }
        if count || lamps {
            continue;
        }
        let made = bhippi_vehicle::load(f).and_then(|spec| {
            let v = match &shape {
                Some(m) => bhippi_vehicle::shape(&spec, m)?,
                None => bhippi_vehicle::make(&spec)?,
            };
            Ok((spec, v))
        });
        let (spec, v) = match made {
            Ok(v) => v,
            Err(e) => {
                println!("{id}: {e}");
                failed += 1;
                continue;
            }
        };
        println!(
            "{id}: {} quads, {} triangles, {:.1}% quads, {:.2} x {:.2} x {:.2} m, {:.1} m map, {:.1} s",
            v.facts.quads,
            v.facts.triangles,
            v.facts.quad_share * 100.0,
            v.facts.size_m[0],
            v.facts.size_m[1],
            v.facts.size_m[2],
            v.facts.map_metres,
            started.elapsed().as_secs_f64()
        );
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir)?;
            std::fs::write(dir.join(format!("{id}.glb")), v.glb()?)?;
        }
        if let Some(to) = &look {
            let to = if files.len() > 1 {
                to.with_file_name(format!(
                    "{id}-{}",
                    to.file_name().and_then(|n| n.to_str()).unwrap_or("look.png")
                ))
            } else {
                to.clone()
            };
            sheet(&Studio::posed(&v.scene, &pose), &views, size, style, &to)?;
        }
        if let Some(dir) = &viewer {
            pack(dir, &id, &spec, &v)?;
        }
    }
    if let Some(dir) = &viewer {
        index(dir)?;
    }
    if failed > 0 { Err(format!("{failed} failed").into()) } else { Ok(()) }
}

fn print_counts(spec: &Spec) -> Result<(), String> {
    for c in bhippi_vehicle::counts(spec)? {
        let kind = if c.kind.is_empty() { String::new() } else { format!(", {}", c.kind) };
        println!("{}: {} quads{kind}", c.what, c.quads);
    }
    Ok(())
}

fn print_lamps(id: &str, spec: &Spec) -> Result<(), String> {
    let all = bhippi_vehicle::lamps(spec)?;
    println!("{id}: {} lamps, {} lights", all.lamps.len(), all.lights.len());
    for l in &all.lamps {
        let does: Vec<&str> = l.gives.iter().map(|g| g.0).collect();
        let [a, b] = [l.lo, l.hi].map(|p| p.map(|c| format!("{c:.2}")).join(" "));
        println!(
            "  {:28} {:5} {:18} {} quads, {a} to {b}",
            l.name,
            l.side,
            does.join("+"),
            l.quads
        );
    }
    Ok(())
}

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

fn sheet(studio: &Studio, list: &str, (w, h): (usize, usize), style: Style, to: &Path) -> Res<()> {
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

/// One vehicle for the viewer: its model, a picture and its card.
fn pack(dir: &Path, id: &str, spec: &Spec, v: &bhippi_vehicle::Vehicle) -> Res<()> {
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
    let card = serde_json::json!({
        "id": id, "name": spec.name, "kind": spec.kind, "category": spec.category, "maker": "claude", "pair": spec.pair,
        "about": spec.about, "facts": facts, "file": format!("data/{id}.js"), "bytes": bytes,
        "paint": spec.paint, "thumb": format!("data/{id}.png"), "order": spec.order,
    });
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
fn index(dir: &Path) -> Res<()> {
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
    println!("{} vehicles in the viewer", cards.len());
    Ok(())
}

/// The shut lines of one vehicle, the worst ones first.
fn print_seams(id: &str, seams: &[bhippi_vehicle::gauge::Seam]) {
    let long: f64 = seams.iter().map(|s| s.long).sum();
    let off: f64 = seams.iter().map(|s| s.off).sum();
    let folds: usize = seams.iter().map(|s| s.folds).sum();
    println!("{id}: {long:.1} m of shut lines, {:.0} mm uneven, {folds} folds", off * 1000.0);
    let mut list: Vec<_> =
        seams.iter().filter(|s| s.off > 0.0 || s.folds > 0 || s.step > 0.002).collect();
    list.sort_by(|a, b| {
        (b.off + b.folds as f64 * 0.02).total_cmp(&(a.off + a.folds as f64 * 0.02))
    });
    for s in list {
        let [a, b, c] = s.gap.map(|g| g * 1000.0);
        println!(
            "  {:<12} {:<22} gap {a:>5.1} {b:>4.1} {c:>5.1}  uneven {:>4.0} mm  free {:>5.0} mm  step {:>4.1}  folds {:<3} at {:.3} {:.3} {:.3}",
            s.panel,
            s.side,
            s.off * 1000.0,
            s.free * 1000.0,
            s.step * 1000.0,
            s.folds,
            s.at[0],
            s.at[1],
            s.at[2]
        );
    }
}
