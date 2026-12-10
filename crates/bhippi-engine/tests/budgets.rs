//! The viewer's performance budgets (engine plan §16.3, G1.15; acceptance
//! A16, A17), timed on generated ASCII FBX files of one dense grid:
//!
//! - a 50 MB file: open to first frame < 1.5 s, then ≥ 60 fps orbiting;
//! - a 200 MB file: the early look (what the import worker sends first: a
//!   500k-triangle preview through the wire format) on screen < 2 s.
//!
//! Timings mean something only in a release build on the owner's PC, so the
//! test is ignored by default; the files (about 250 MB) go to
//! `target/budgets/` and are reused:
//!   cargo test -p bhippi-engine --release --test budgets -- --ignored --nocapture

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bhippi_engine::{View, Viewer, built_in_environment};

/// A wavy grid of `n` × `n` quads as ASCII FBX 7.4 (as `make_big_fbx`).
fn grid(path: &Path, n: usize) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("create"));
    let verts = (n + 1) * (n + 1);
    writeln!(f, "; FBX 7.4.0 project file\nFBXHeaderExtension:  {{\n\tFBXVersion: 7400\n}}")
        .unwrap();
    writeln!(
        f,
        "GlobalSettings:  {{\n\tVersion: 1000\n\tProperties70:  {{\n\t\tP: \"UpAxis\", \"int\", \"Integer\", \"\",1\n\t\t\
         P: \"UnitScaleFactor\", \"double\", \"Number\", \"\",100\n\t}}\n}}"
    )
    .unwrap();
    writeln!(f, "Objects:  {{\n\tGeometry: 1000, \"Geometry::Grid\", \"Mesh\" {{").unwrap();
    write!(f, "\t\tVertices: *{} {{\n\t\t\ta: ", verts * 3).unwrap();
    for y in 0..=n {
        for x in 0..=n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let h = ((u * 25.0).sin() * (v * 19.0).cos()) * 0.05;
            let sep = if x == 0 && y == 0 { "" } else { "," };
            write!(f, "{sep}{:.5},{:.5},{:.5}", u - 0.5, h, v - 0.5).unwrap();
        }
    }
    writeln!(f, "\n\t\t}}").unwrap();
    write!(f, "\t\tPolygonVertexIndex: *{} {{\n\t\t\ta: ", n * n * 4).unwrap();
    for y in 0..n {
        for x in 0..n {
            let i = y * (n + 1) + x;
            let (a, b, c, d) = (i, i + 1, i + n + 2, i + n + 1);
            let sep = if x == 0 && y == 0 { "" } else { "," };
            write!(f, "{sep}{a},{d},{c},{}", -(b as i64) - 1).unwrap();
        }
    }
    writeln!(f, "\n\t\t}}\n\t}}").unwrap();
    writeln!(f, "\tModel: 2000, \"Model::Grid\", \"Mesh\" {{\n\t\tVersion: 232\n\t}}\n}}").unwrap();
    writeln!(f, "Connections:  {{\n\tC: \"OO\",1000,2000\n\tC: \"OO\",2000,0\n}}").unwrap();
    f.flush().unwrap();
}

/// A generated file of about `mb` megabytes (written once).
fn file(mb: u64, n: usize) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/budgets");
    std::fs::create_dir_all(&dir).expect("folder");
    let path = dir.join(format!("grid_{mb}mb.fbx"));
    if !path.exists() {
        grid(&path, n);
    }
    let size = std::fs::metadata(&path).expect("written").len() as f64 / 1_048_576.0;
    eprintln!("{}: {size:.0} MB", path.display());
    path
}

fn renderer() -> Viewer {
    let mut v = Viewer::new().expect("a graphics adapter");
    v.set_environment(&built_in_environment("studio_small_09").expect("light"));
    v
}

#[test]
#[ignore = "timing budget: run in release with --ignored"]
fn a_50_mb_fbx_opens_in_time_and_orbits_smoothly() {
    let path = file(50, 1000);
    let (w, h) = (1280, 800);
    let t0 = Instant::now();
    let gpu = std::thread::spawn(renderer);
    let model = bhippi_formats::read(&path).expect("read");
    let mut v = gpu.join().expect("renderer");
    v.set_model(&model);
    let mut view = View::framing(model.bounds().expect("geometry"), w, h);
    v.render(&view).expect("frame");
    let first = t0.elapsed().as_secs_f64();
    let frames = 120;
    let t1 = Instant::now();
    for i in 0..frames {
        view.yaw += 0.02 * (i % 7) as f32;
        v.render(&view).expect("frame");
    }
    let fps = f64::from(frames) / t1.elapsed().as_secs_f64();
    eprintln!(
        "50 MB ({} triangles): first frame {:.0} ms, orbit {fps:.0} fps",
        model.stats.triangles,
        first * 1e3
    );
    assert!(first < 1.5, "first frame after {first:.2} s (budget 1.5 s)");
    assert!(fps >= 60.0, "orbit at {fps:.0} fps (budget 60)");
}

#[test]
#[ignore = "timing budget: run in release with --ignored"]
fn a_200_mb_fbx_shows_an_early_look_in_time() {
    let path = file(200, 1950);
    let (w, h) = (1280, 800);
    let t0 = Instant::now();
    // The app starts the renderer while the worker reads.
    let gpu = std::thread::spawn(renderer);
    let parts = bhippi_formats::read_parts(&path).expect("read");
    assert!(parts.stats.triangles > 1_000_000, "the file is meant to be big");
    // What the worker sends first, through the wire format.
    let bytes = bhippi_formats::wire::encode(&parts.preview(500_000));
    let early = bhippi_formats::wire::decode(&bytes).expect("decode");
    let mut v = gpu.join().expect("renderer");
    v.set_model(&early);
    v.render(&View::framing(early.bounds().expect("geometry"), w, h)).expect("frame");
    let shown = t0.elapsed().as_secs_f64();
    eprintln!(
        "200 MB ({} triangles): early look on screen after {:.0} ms",
        parts.stats.triangles,
        shown * 1e3
    );
    assert!(shown < 2.0, "early look after {shown:.2} s (budget 2 s)");
}
