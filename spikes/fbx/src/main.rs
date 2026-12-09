//! G0.8: can the pure-Rust `fbx-rs` replace the C `ufbx` binding? Loads
//! every `.fbx` in the ufbx test corpus with both and compares: did it load,
//! and do meshes, vertices and faces agree.
//!
//!   fbx-spike <corpus dir>

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Counts {
    meshes: usize,
    vertices: usize,
    faces: usize,
}

fn with_ufbx(bytes: &[u8]) -> Option<Counts> {
    let scene = ufbx::load_memory(bytes, ufbx::LoadOpts::default()).ok()?;
    let mut c = Counts { meshes: 0, vertices: 0, faces: 0 };
    for mesh in scene.meshes.iter() {
        c.meshes += 1;
        c.vertices += mesh.num_vertices;
        c.faces += mesh.num_faces;
    }
    Some(c)
}

fn with_fbx_rs(bytes: &[u8]) -> Option<Counts> {
    let scene = fbx_rs::load(bytes, &fbx_rs::LoadOptions::default()).ok()?;
    let mut c = Counts { meshes: 0, vertices: 0, faces: 0 };
    for mesh in scene.meshes() {
        c.meshes += 1;
        c.vertices += mesh.num_vertices();
        c.faces += mesh.faces().len();
    }
    Some(c)
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("fbx")) {
            out.push(p);
        }
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("corpus dir");
    let mut list = Vec::new();
    files(Path::new(&dir), &mut list);
    list.sort();
    let (mut both, mut agree, mut only_ufbx, mut only_rs, mut neither) = (0, 0, 0, 0, 0);
    let (mut t_ufbx, mut t_rs) = (Duration::ZERO, Duration::ZERO);
    let mut differ: Vec<String> = Vec::new();
    let mut rs_missing: Vec<String> = Vec::new();
    for path in &list {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let t = Instant::now();
        let a = with_ufbx(&bytes);
        t_ufbx += t.elapsed();
        let t = Instant::now();
        let b = std::panic::catch_unwind(|| with_fbx_rs(&bytes)).ok().flatten();
        t_rs += t.elapsed();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match (a, b) {
            (Some(a), Some(b)) => {
                both += 1;
                if a == b {
                    agree += 1;
                } else if differ.len() < 8 {
                    differ.push(format!("{name}: ufbx {a:?} vs fbx-rs {b:?}"));
                }
            }
            (Some(_), None) => {
                only_ufbx += 1;
                if rs_missing.len() < 8 {
                    rs_missing.push(name);
                }
            }
            (None, Some(_)) => only_rs += 1,
            (None, None) => neither += 1,
        }
    }
    println!(
        "{} files: both {both} (counts agree {agree}), only ufbx {only_ufbx}, only fbx-rs {only_rs}, neither {neither}",
        list.len()
    );
    println!("total load time: ufbx {:.2}s, fbx-rs {:.2}s", t_ufbx.as_secs_f64(), t_rs.as_secs_f64());
    for d in &differ {
        println!("  differs: {d}");
    }
    for m in &rs_missing {
        println!("  fbx-rs failed: {m}");
    }
}
