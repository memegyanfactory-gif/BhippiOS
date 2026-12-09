//! Our FBX reader against ufbx on the ufbx public test corpus.
//!
//! - Valid files (everything outside `fuzz/`): every file ufbx loads must
//!   load in ours with exactly the same mesh, vertex and face counts.
//! - Deliberately damaged files (`fuzz/`): ours must never panic, must open
//!   every file ufbx opens, and must recover at least the meshes, vertices
//!   and faces ufbx recovers. (Where damage cuts ufbx's reading short it
//!   reports fewer meshes than the file holds; ours may recover more.)
//! - Placement: world-space bounds (after node transforms, axes and units)
//!   must match ufbx's on every valid file. Exception: files where two
//!   objects share one id or name, which ufbx collapses into one node; there
//!   ours keeps both, and its bounds must contain ufbx's.
//!
//! Needs the corpus (a clone of github.com/ufbx/ufbx; its `data` folder):
//!   set BHIPPI_FBX_CORPUS=<path to ufbx\data>
//!   cargo test -p bhippi-formats --release --test fbx_corpus -- --nocapture

use std::path::{Path, PathBuf};

use bhippi_formats::fbx::{Counts, counts};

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

fn reference(bytes: &[u8]) -> Option<Counts> {
    let scene = ufbx::load_memory(bytes, ufbx::LoadOpts::default()).ok()?;
    let mut c = Counts { meshes: 0, vertices: 0, faces: 0 };
    for mesh in scene.meshes.iter() {
        c.meshes += 1;
        c.vertices += mesh.num_vertices;
        c.faces += mesh.num_faces;
    }
    Some(c)
}

/// World-space bounds of every mesh instance, by ufbx, converted the way
/// our reader converts (right-handed Y-up, metres, baked into geometry).
fn reference_bounds(bytes: &[u8]) -> Option<([f64; 3], [f64; 3])> {
    let opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };
    let scene = ufbx::load_memory(bytes, opts).ok()?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut any = false;
    for node in scene.nodes.iter() {
        let Some(mesh) = node.mesh.as_ref() else { continue };
        for face in mesh.faces.iter() {
            if face.num_indices < 3 {
                continue;
            }
            for i in face.index_begin..face.index_begin + face.num_indices {
                let p = ufbx::transform_position(
                    &node.geometry_to_world,
                    mesh.vertex_position[i as usize],
                );
                for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                    if v.is_finite() {
                        lo[k] = lo[k].min(v);
                        hi[k] = hi[k].max(v);
                        any = true;
                    }
                }
            }
        }
    }
    any.then_some((lo, hi))
}

#[test]
fn matches_ufbx_on_the_corpus() {
    let Some(dir) = std::env::var_os("BHIPPI_FBX_CORPUS") else {
        eprintln!("BHIPPI_FBX_CORPUS not set: skipped");
        return;
    };
    let mut list = Vec::new();
    files(Path::new(&dir), &mut list);
    list.sort();
    let (mut checked, mut agree, mut extra) = (0, 0, 0);
    let mut failures = Vec::new();
    for path in &list {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let ours = std::panic::catch_unwind(|| counts(&bytes));
        let Ok(ours) = ours else {
            failures.push(format!("PANIC {}", path.display()));
            continue;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let damaged = path.components().any(|c| c.as_os_str() == "fuzz");
        match (reference(&bytes), ours) {
            (Some(r), Ok(o)) if r == o => {
                checked += 1;
                agree += 1;
            }
            (Some(r), Ok(o))
                if damaged
                    && o.meshes >= r.meshes
                    && o.vertices >= r.vertices
                    && o.faces >= r.faces =>
            {
                checked += 1;
                agree += 1;
            }
            (Some(r), Ok(o)) => {
                checked += 1;
                failures.push(format!("{name}: ufbx {r:?}, ours {o:?}"));
            }
            (Some(r), Err(e)) => {
                checked += 1;
                failures.push(format!("{name}: ufbx {r:?}, ours failed: {e}"));
            }
            (None, Ok(_)) => extra += 1,
            (None, Err(_)) => {}
        }
    }
    // The full build (transforms, materials, textures) must also succeed on
    // every file ufbx opens, without a panic.
    let started = std::time::Instant::now();
    for path in &list {
        let Ok(bytes) = std::fs::read(path) else { continue };
        if reference(&bytes).is_some()
            && let Err(e) = bhippi_formats::read(path)
        {
            failures.push(format!("build failed {}: {e}", path.display()));
        }
    }
    eprintln!("full model build over the corpus: {:.2}s", started.elapsed().as_secs_f64());

    // Placement: world-space bounds (after node transforms, axis and unit
    // conversion to right-handed Y-up metres) must match ufbx's.
    let (mut placed, mut placed_ok) = (0, 0);
    let mut placement = Vec::new();
    for path in &list {
        if path.components().any(|c| c.as_os_str() == "fuzz") {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Some(want) = reference_bounds(&bytes) else { continue };
        let Ok(model) = bhippi_formats::read(path) else { continue };
        let Some(got) = model.bounds() else { continue };
        placed += 1;
        let size = (0..3).map(|i| (want.1[i] - want.0[i]).abs()).fold(0.0f64, f64::max).max(1e-6);
        let close = (0..3).all(|i| {
            (f64::from(got.0[i]) - want.0[i]).abs() <= 2e-3 * size
                && (f64::from(got.1[i]) - want.1[i]).abs() <= 2e-3 * size
        });
        // Files with two objects sharing one id or name: ufbx shows only one
        // of them; ours shows both, so ours must contain ufbx's bounds.
        let contains = bhippi_formats::fbx::has_duplicate_objects(&bytes)
            && (0..3).all(|i| {
                f64::from(got.0[i]) <= want.0[i] + 2e-3 * size
                    && f64::from(got.1[i]) >= want.1[i] - 2e-3 * size
            });
        if close || contains {
            placed_ok += 1;
        } else if placement.len() < 25 {
            placement.push(format!(
                "{}: ufbx {:?} ours {:?}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                want,
                got
            ));
        }
    }
    eprintln!("placement: {placed_ok} of {placed} files have the same world bounds as ufbx");
    for p in &placement {
        eprintln!("  {p}");
    }
    if placed_ok != placed {
        failures.push(format!("{} files placed differently from ufbx", placed - placed_ok));
    }
    eprintln!(
        "{} files; ufbx loads {checked}; ours agrees on {agree}; ours also opens {extra} that ufbx refuses",
        list.len()
    );
    for f in failures.iter().take(40) {
        eprintln!("  {f}");
    }
    assert!(failures.is_empty(), "{} files differ from ufbx", failures.len());
}
