//! Makes plants from their settings files, to look at.
//!
//! ```text
//! cargo run -p bhippi-plant --example plants -- [options] files...
//!   --out DIR        the .glb files go there
//!   --look FILE.png  one picture with several views of each file
//!   --views LIST     q s f r t b: three-quarter, side, front, rear, top,
//!                    back three-quarter; or yaw,pitch,dist,x,y,z
//!   --style S        full, wire or zebra
//!   --size WxH       of one view
//!   --set KEY=VALUE  another value: seed=3, season=autumn, crown.width=9
//!   --bark DIR       only its bark's and its leaf's pictures
//!   --far            the light version, `<id>.far`
//!   --card           two crossed pictures of it, `<id>.card`
//!   --viewer DIR     data for docs/vehicles/index.html
//! ```

use std::path::PathBuf;
use std::time::Instant;

use bhippi_plant::{FILE, beside};
use bhippi_vehicle::look::{Studio, Style};
use serde_json::Value;

#[path = "../../bhippi-vehicle/examples/page/mod.rs"]
mod page;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

struct Asked {
    out: Option<PathBuf>,
    look: Option<PathBuf>,
    viewer: Option<PathBuf>,
    bark: Option<PathBuf>,
    far: bool,
    card: bool,
    views: String,
    style: Style,
    size: (usize, usize),
    set: Vec<(String, String)>,
}

fn main() -> Res<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut o = Asked {
        out: None,
        look: None,
        viewer: None,
        bark: None,
        far: false,
        card: false,
        views: "q,s,b,f,r,t".into(),
        style: Style::Full,
        size: (760, 560),
        set: Vec::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut next = || args.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--out" => o.out = Some(PathBuf::from(next()?)),
            "--look" => o.look = Some(PathBuf::from(next()?)),
            "--viewer" => o.viewer = Some(PathBuf::from(next()?)),
            "--bark" => o.bark = Some(PathBuf::from(next()?)),
            "--far" => o.far = true,
            "--card" => o.card = true,
            "--views" => o.views = next()?,
            "--set" => {
                let s = next()?;
                let (k, v) = s.split_once('=').ok_or("a value is like seed=3")?;
                o.set.push((k.into(), v.into()));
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
            .map(|n| n.trim_end_matches(FILE).to_string())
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

/// Another value at a key like `crown.width`.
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

fn one(f: &std::path::Path, id: &str, o: &Asked, many: bool) -> Res<()> {
    let started = Instant::now();
    let folder = f.parent().and_then(|p| p.parent()).ok_or("a plant lies in a folder `plants`")?;
    let fetch = beside(folder);
    let mut v = bhippi_plant::spec::whole(&std::fs::read_to_string(f)?, "plant", &fetch)?;
    for (k, to) in &o.set {
        put(&mut v, k, to)?;
    }
    let s = bhippi_plant::read_with(&v.to_string(), &fetch)?;
    let p = if o.card {
        bhippi_plant::card(&s, &fetch)?
    } else {
        bhippi_plant::make(&s, o.far, &fetch)?
    };
    let id = &match () {
        () if o.card => format!("{id}.card"),
        () if o.far => format!("{id}.far"),
        () => id.to_string(),
    };
    println!(
        "{id}: {} quads {:?}, {} triangles, {} leaves, {:.1} x {:.1} x {:.1} m, {:.1} s",
        p.quads,
        p.parts,
        p.quads * 2,
        p.leaves,
        p.size[0],
        p.size[1],
        p.size[2],
        started.elapsed().as_secs_f64()
    );
    if let Some(dir) = &o.bark {
        std::fs::create_dir_all(dir)?;
        for t in &p.scene.textures {
            let end = if t.mime == "image/png" { "png" } else { "jpg" };
            std::fs::write(dir.join(format!("{id}-{}.{end}", t.name)), &t.bytes)?;
        }
    }
    if let Some(dir) = &o.out {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(format!("{id}.glb")), p.glb()?)?;
    }
    if o.look.is_none() && o.viewer.is_none() {
        return Ok(());
    }
    let facts = bhippi_vehicle::Facts {
        name: s.name.clone(),
        quads: p.quads,
        triangles: p.quads * 2,
        vertices: p.points,
        quad_share: 1.0,
        category: s.category.clone(),
        size_m: p.size,
        materials: p.scene.materials.len(),
        textures: p.scene.textures.len(),
        ..Default::default()
    };
    let card = bhippi_vehicle::Spec {
        name: s.name.clone(),
        kind: s.kind.clone(),
        category: s.category.clone(),
        about: s.about.clone(),
        order: s.order as _,
        ..Default::default()
    };
    let v = bhippi_vehicle::Vehicle { scene: p.scene, facts };
    if let Some(to) = &o.look {
        let to = if many {
            let name = to.file_name().and_then(|n| n.to_str()).unwrap_or("look.png");
            to.with_file_name(format!("{id}-{name}"))
        } else {
            to.clone()
        };
        page::sheet(&Studio::new(&v.scene), &o.views, o.size, o.style, &to)?;
    }
    if let Some(dir) = &o.viewer {
        page::pack(dir, id, &card, &v, "plants")?;
    }
    Ok(())
}
