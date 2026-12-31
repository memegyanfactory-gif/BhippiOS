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
//!   --check          only where faces are folded or stand out, worst first
//!   --corners        with --check: the corners of the largest face there
//!   --lamps          only its lamps: what each does, and where
//!   --viewer DIR     data for docs/vehicles/index.html
//! ```

use std::path::PathBuf;
use std::time::Instant;

use bhippi_vehicle::look::{Studio, Style};
use bhippi_vehicle::{FILE, Spec};

mod page;
use page::{index, pack, sheet};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> Res<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let (mut out, mut look, mut shape, mut viewer) = (None, None, None, None);
    let mut views = "q,s,b,f,r,t".to_string();
    let mut style = Style::Full;
    let mut size = (760usize, 430usize);
    let (mut gauge, mut lamps, mut check, mut corners) = (false, false, false, false);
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
            "--check" => check = true,
            "--corners" => corners = true,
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
        if check {
            match bhippi_vehicle::load(f).and_then(|spec| bhippi_vehicle::counts(&spec)) {
                Ok(all) => print_folds(&id, &all, corners),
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
            pack(dir, &id, &spec, &v, "")?;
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

/// Folded faces and points that stand out, the worst places first.
fn print_folds(id: &str, all: &[bhippi_vehicle::Count], corners: bool) {
    let sum = |proud: bool, panels: bool| -> f64 {
        (all.iter().filter(|c| !c.what.starts_with("surface ")))
            .filter(|c| c.what.starts_with("panel ") == panels)
            .flat_map(|c| &c.folds)
            .filter(|f| f.proud == proud)
            .map(|f| f.mm2)
            .sum()
    };
    println!(
        "{id}: panels {:.0} mm2 folded, {:.0} mm out; parts {:.0} mm2 folded",
        sum(false, true),
        sum(true, true),
        sum(false, false)
    );
    for c in all.iter().filter(|c| c.what.starts_with("surface ")) {
        let places: usize = c.folds.iter().map(|f| f.many).sum();
        let [x, y, z] = c.folds[0].at;
        println!(
            "  {} runs back past itself in {places} places, as at {x:.3} {y:.3} {z:.3}",
            c.what
        );
    }
    let mut list: Vec<_> = (all.iter().filter(|c| !c.what.starts_with("surface ")))
        .flat_map(|c| c.folds.iter().map(move |f| (c, f)))
        .collect();
    list.sort_by(|a, b| b.1.mm2.total_cmp(&a.1.mm2));
    for (c, f) in list.iter().filter(|l| l.1.mm2 > 4.0) {
        println!(
            "  {:<22} {:<8} {:>7.0} {} {:>4} at {:.3} {:.3} {:.3}  {}",
            c.what,
            f.of,
            f.mm2,
            if f.proud { "mm out" } else { "mm2   " },
            f.many,
            f.at[0],
            f.at[1],
            f.at[2],
            c.kind
        );
        for [p, n] in f.worst.iter().filter(|_| corners) {
            let [x, y, z] = *p;
            let [a, b, c] = *n;
            println!("      {x:9.4} {y:9.4} {z:9.4}   looks {a:5.2} {b:5.2} {c:5.2}");
        }
    }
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
