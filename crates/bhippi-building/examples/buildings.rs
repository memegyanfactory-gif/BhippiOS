//! Makes buildings from their settings files, to look at.
//!
//! ```text
//! cargo run -p bhippi-building --example buildings -- [options] files...
//!   --out DIR        the .glb files go there
//!   --look FILE.png  one picture with several views of each file
//!   --views LIST     v: from its rooms; q s f r t b: three-quarter, side, front, rear, top,
//!                    back three-quarter; or yaw,pitch,dist,x,y,z
//!   --style S        full, wire or zebra
//!   --size WxH       of one view
//!   --pose LIST      moving parts elsewhere: door=60
//!   --set KEY=VALUE  another value: blocks.0.floors=5, seed=3, vars.w2=1.2
//!   --settings FILE  what the maker of the vehicles gets, as text
//!   --count          only how many quads each part has
//!   --most N         its pictures are at most this wide
//!   --viewer DIR     data for docs/vehicles/index.html
//! ```

use std::path::PathBuf;
use std::time::Instant;

use bhippi_building::{FILE, beside};
use bhippi_vehicle::look::{Studio, Style};
use serde_json::Value;

#[path = "../../bhippi-vehicle/examples/page/mod.rs"]
mod page;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

struct Asked {
    out: Option<PathBuf>,
    look: Option<PathBuf>,
    viewer: Option<PathBuf>,
    settings: Option<PathBuf>,
    views: String,
    style: Style,
    size: (usize, usize),
    pose: Vec<(String, f64)>,
    set: Vec<(String, String)>,
    count: bool,
    most: u32,
}

fn main() -> Res<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut o = Asked {
        out: None,
        look: None,
        viewer: None,
        settings: None,
        views: "q,s,b,f,r,t".into(),
        style: Style::Full,
        size: (760, 560),
        pose: Vec::new(),
        set: Vec::new(),
        count: false,
        most: 4096,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut next = || args.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--out" => o.out = Some(PathBuf::from(next()?)),
            "--look" => o.look = Some(PathBuf::from(next()?)),
            "--viewer" => o.viewer = Some(PathBuf::from(next()?)),
            "--settings" => o.settings = Some(PathBuf::from(next()?)),
            "--views" => o.views = next()?,
            "--count" => o.count = true,
            "--most" => o.most = next()?.parse()?,
            "--set" => {
                let s = next()?;
                let (k, v) = s.split_once('=').ok_or("a value is like blocks.0.floors=5")?;
                o.set.push((k.into(), v.into()));
            }
            "--pose" => {
                for one in next()?.split([',', ';']) {
                    let (n, by) = one.split_once('=').ok_or("a pose is like door=60")?;
                    o.pose.push((n.trim().into(), by.trim().parse()?));
                }
            }
            "--size" => {
                let s = next()?;
                let (w, h) = s.split_once('x').ok_or("a size is like 760x560")?;
                o.size = (w.parse()?, h.parse()?);
            }
            "--style" => {
                o.style = match next()?.as_str() {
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
        let id = (f.file_name().and_then(|n| n.to_str()))
            .map(|n| n.trim_end_matches(FILE).trim_end_matches(".json").to_string())
            .unwrap_or_default();
        if let Err(e) = one(f, &id, &o, files.len() > 1) {
            println!("{id}: {e}");
            failed += 1;
        }
    }
    if let Some(dir) = &o.viewer {
        page::index(dir)?;
    }
    if failed > 0 { Err(format!("{failed} failed").into()) } else { Ok(()) }
}

/// Another value at a key like `blocks.0.floors`.
fn put(v: &mut Value, key: &str, to: &str) -> Result<(), String> {
    let mut at = v;
    for k in key.split('.') {
        at = match k.parse::<usize>() {
            Ok(i) if at.is_array() => at.get_mut(i).ok_or(format!("{key}: there is no {i}"))?,
            _ => {
                if at.is_null() {
                    *at = Value::Object(serde_json::Map::new());
                }
                at.as_object_mut()
                    .ok_or(format!("{key}: {k} is in no object"))?
                    .entry(k)
                    .or_insert(Value::Null)
            }
        };
    }
    *at = serde_json::from_str(to).unwrap_or_else(|_| Value::String(to.into()));
    Ok(())
}

/// A place in a room as a view: what it looks at, and from where round it.
fn seen_from(l: &bhippi_vehicle::spec::Look) -> String {
    let d = [0, 1, 2].map(|k| l.at[k] - l.to[k]);
    let long = d.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-6);
    let (yaw, pitch) = (d[0].atan2(d[2]).to_degrees(), (d[1] / long).asin().to_degrees());
    let [x, y, z] = l.to;
    format!("{yaw:.2},{pitch:.2},{long:.3},{x:.3},{y:.3},{z:.3},64")
}

fn one(f: &std::path::Path, id: &str, o: &Asked, many: bool) -> Res<()> {
    let started = Instant::now();
    let own = beside(f);
    // A file on trial elsewhere still has our modules and styles.
    let ours = beside(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("buildings/x"));
    let fetch = |name: &str| own(name).or_else(|_| ours(name));
    let mut text = std::fs::read_to_string(f)?;
    if !o.set.is_empty() {
        let mut v = bhippi_building::whole(&text, &fetch)?;
        for (k, to) in &o.set {
            put(&mut v, k, to)?;
        }
        if let Some(o) = v.as_object_mut() {
            // Its style is in it by now.
            o.remove("style");
        }
        text = v.to_string();
    }
    let b = bhippi_building::read_with(&text, &fetch)?;
    let all = bhippi_building::settings(&b, &fetch)?;
    if let Some(to) = &o.settings {
        std::fs::write(to, serde_json::to_string_pretty(&all)?)?;
    }
    let spec = bhippi_vehicle::read_with(&all.to_string(), &fetch)?;
    if o.count {
        for c in bhippi_vehicle::counts(&spec)? {
            println!("{}: {} quads {}", c.what, c.quads, c.kind);
        }
        return Ok(());
    }
    let planned = started.elapsed().as_secs_f64();
    let v = bhippi_vehicle::make_at(&spec, o.most)?;
    println!(
        "{id}: {} quads, {} triangles, {:.1}% quads, {:.2} x {:.2} x {:.2} m, {} moving, {} views, {} materials, {:.1} m map, {planned:.2} + {:.1} s",
        v.facts.quads,
        v.facts.triangles,
        v.facts.quad_share * 100.0,
        v.facts.size_m[0],
        v.facts.size_m[1],
        v.facts.size_m[2],
        v.scene.nodes.iter().filter(|n| n.motion.is_some()).count(),
        spec.views.len(),
        v.scene.materials.len(),
        v.facts.map_metres,
        started.elapsed().as_secs_f64() - planned
    );
    if let Some(dir) = &o.out {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(format!("{id}.glb")), v.glb()?)?;
    }
    if let Some(to) = &o.look {
        let to = if many {
            let name = to.file_name().and_then(|n| n.to_str()).unwrap_or("look.png");
            to.with_file_name(format!("{id}-{name}"))
        } else {
            to.clone()
        };
        // `v`: from every place in its rooms; `v3`: from the fourth.
        let rooms: Vec<String> = spec.views.iter().map(seen_from).collect();
        let views: Vec<String> = o
            .views
            .split(';')
            .flat_map(|w| match w.trim() {
                "v" => rooms.clone(),
                w => {
                    let one = w.strip_prefix('v').and_then(|n| rooms.get(n.parse::<usize>().ok()?));
                    vec![one.cloned().unwrap_or_else(|| w.to_string())]
                }
            })
            .collect();
        page::sheet(&Studio::posed(&v.scene, &o.pose), &views.join(";"), o.size, o.style, &to)?;
    }
    if let Some(dir) = &o.viewer {
        page::pack(dir, id, &spec, &v, "buildings")?;
    }
    Ok(())
}
