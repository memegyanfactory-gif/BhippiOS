//! Our FBX writer on the ufbx public test corpus: every valid file is read
//! by our reader, written by our writer, and read again, by our reader and
//! by ufbx.
//!
//! A file round-trips when the second model matches the first: the same
//! meshes in the same order (name, triangles, every triangle corner's
//! position, normal and UV, material name and colour, texture pixels), the
//! same clips (name, length), and, at a key time of each clip, the same
//! posed meshes (bones and skins applied). Blend shapes are not written
//! (the writer says so in its notes); they are not compared, and a clip
//! that only moves blend shapes comes back by name alone. A mesh that
//! follows a node no clip has keys for comes back as a plain mesh in the
//! same place.
//!
//! Needs the corpus (a clone of github.com/ufbx/ufbx; its `data` folder):
//!   set BHIPPI_FBX_CORPUS=<path to ufbx\data>
//!   cargo test -p bhippi-formats --release --test fbx_write_corpus -- --nocapture

use std::path::{Path, PathBuf};

use bhippi_formats::fbx::{FbxVersion, write_model};
use bhippi_formats::{Clip, Mesh, Model, pose};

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

/// Every triangle corner of a mesh as posed by `worlds`.
fn corners(mesh: &Mesh, worlds: &[[[f32; 4]; 4]]) -> Vec<[f32; 3]> {
    let posed = pose::skin_mesh(mesh, worlds);
    let points = posed.as_ref().map_or(&mesh.positions, |p| &p.0);
    mesh.indices.iter().map(|&i| points[i as usize]).collect()
}

fn gap(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

/// The largest distance between matching corners of all meshes, or why
/// they cannot be matched.
fn posed_gap(
    a: &Model,
    b: &Model,
    clips: Option<(&Clip, &Clip)>,
    time: f32,
) -> Result<f32, String> {
    let wa = pose::bone_worlds(a, clips.map(|c| c.0), time);
    let wb = pose::bone_worlds(b, clips.map(|c| c.1), time);
    let mut worst = 0.0f32;
    for (ma, mb) in a.meshes.iter().zip(&b.meshes) {
        let (ca, cb) = (corners(ma, &wa), corners(mb, &wb));
        if ca.len() != cb.len() {
            return Err(format!("mesh {}: {} corners became {}", ma.name, ca.len(), cb.len()));
        }
        for (p, q) in ca.into_iter().zip(cb) {
            if p.iter().chain(&q).all(|v| v.is_finite()) {
                worst = worst.max(gap(p, q));
            }
        }
    }
    Ok(worst)
}

/// Whether `b` (read back from the written file) matches `a`.
fn compare(a: &Model, b: &Model) -> Result<(), String> {
    let size = a
        .bounds()
        .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0f32, f32::max))
        .unwrap_or(1.0)
        .max(1e-3);
    if a.meshes.len() != b.meshes.len() {
        return Err(format!("{} meshes became {}", a.meshes.len(), b.meshes.len()));
    }
    for (ma, mb) in a.meshes.iter().zip(&b.meshes) {
        let at = &ma.name;
        if ma.name != mb.name {
            return Err(format!("mesh {at} became {}", mb.name));
        }
        if ma.indices.len() != mb.indices.len() {
            return Err(format!(
                "mesh {at}: {} triangles became {}",
                ma.indices.len() / 3,
                mb.indices.len() / 3
            ));
        }
        let (mat_a, mat_b) =
            (ma.material.map(|m| &a.materials[m]), mb.material.map(|m| &b.materials[m]));
        match (mat_a, mat_b) {
            (None, None) => {}
            (Some(x), Some(y)) => {
                if x.name != y.name {
                    return Err(format!("mesh {at}: material {} became {}", x.name, y.name));
                }
                let colour = (0..3).all(|k| (x.base_color[k] - y.base_color[k]).abs() < 1e-4);
                if !colour
                    || (x.roughness - y.roughness).abs() > 1e-4
                    || (x.metallic - y.metallic).abs() > 1e-4
                {
                    return Err(format!("mesh {at}: material {} changed its values", x.name));
                }
                let picture = |m: &Model, t: Option<usize>| t.map(|t| m.textures[t].clone());
                if picture(a, x.base_color_texture) != picture(b, y.base_color_texture) {
                    return Err(format!("mesh {at}: material {} changed its texture", x.name));
                }
            }
            _ => return Err(format!("mesh {at}: its material was lost or added")),
        }
        // A mesh that followed a node nothing moves may come back plain.
        let kind = |m: &Mesh| m.skin.as_ref().is_some_and(|s| s.skinned);
        if kind(ma) != kind(mb) || (ma.skin.is_none() && mb.skin.is_some()) {
            return Err(format!("mesh {at}: its skin changed kind"));
        }
        for (&i, &j) in ma.indices.iter().zip(&mb.indices) {
            let (i, j) = (i as usize, j as usize);
            let (p, q) = (ma.positions[i], mb.positions[j]);
            if p.iter().chain(&q).all(|v| v.is_finite()) && gap(p, q) > 1e-4 * size {
                return Err(format!("mesh {at}: a corner moved from {p:?} to {q:?}"));
            }
            let (n, m) = (ma.normals[i], mb.normals[j]);
            if n.iter().chain(&m).all(|v| v.is_finite()) && gap(n, m) > 2e-3 {
                return Err(format!("mesh {at}: a normal turned from {n:?} to {m:?}"));
            }
            match (ma.uvs.get(i), mb.uvs.get(j)) {
                (None, None) => {}
                (Some(s), Some(t)) => {
                    let off = (s[0] - t[0]).abs().max((s[1] - t[1]).abs());
                    if s.iter().chain(t).all(|v| v.is_finite())
                        && off > 1e-5 * s[0].abs().max(s[1].abs()).max(1.0)
                    {
                        return Err(format!("mesh {at}: a UV moved from {s:?} to {t:?}"));
                    }
                }
                _ => return Err(format!("mesh {at}: its UVs were lost or added")),
            }
        }
    }
    // At rest, posed (skins applied).
    let off = posed_gap(a, b, None, 0.0)?;
    if off > 2e-3 * size {
        return Err(format!("at rest the posed meshes are off by {:.4} of the size", off / size));
    }
    if a.clips.len() != b.clips.len() {
        return Err(format!("{} clips became {}", a.clips.len(), b.clips.len()));
    }
    for (ca, cb) in a.clips.iter().zip(&b.clips) {
        if ca.name != cb.name {
            return Err(format!("clip {} became {}", ca.name, cb.name));
        }
        // A clip without bone keys (blend shapes only) keeps its name.
        let Some(times) = ca.tracks.first().map(|t| &t.times) else { continue };
        if (ca.duration - cb.duration).abs() > 1e-4 * ca.duration.max(1.0) {
            return Err(format!("clip {}: {} s became {} s", ca.name, ca.duration, cb.duration));
        }
        // At key times of the clip: its start, a third in, and its end.
        for time in [times[0], times[times.len() / 3], times[times.len() - 1]] {
            let off = posed_gap(a, b, Some((ca, cb)), time)?;
            if off > 2e-3 * size {
                return Err(format!(
                    "clip {} at {time} s: posed meshes are off by {:.4} of the size",
                    ca.name,
                    off / size
                ));
            }
        }
    }
    Ok(())
}

/// What ufbx makes of a written file: (meshes, faces, clips).
fn reference(bytes: &[u8]) -> Result<(usize, usize, usize), String> {
    let scene =
        ufbx::load_memory(bytes, ufbx::LoadOpts::default()).map_err(|e| format!("{e:?}"))?;
    let faces = scene.meshes.iter().map(|m| m.num_faces).sum();
    Ok((scene.meshes.len(), faces, scene.anim_stacks.len()))
}

#[test]
fn corpus_files_round_trip_through_the_writer() {
    let Some(dir) = std::env::var_os("BHIPPI_FBX_CORPUS") else {
        eprintln!("BHIPPI_FBX_CORPUS not set: skipped");
        return;
    };
    let mut list = Vec::new();
    files(Path::new(&dir), &mut list);
    list.sort();
    let out = std::env::temp_dir().join(format!("bhippi-fbx-write-corpus-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let started = std::time::Instant::now();
    let (mut read, mut ours_ok, mut ufbx_ok, mut same_bytes) = (0, 0, 0, 0);
    let (mut meshes, mut skinned, mut clips, mut textures, mut bytes_out) = (0, 0, 0, 0, 0usize);
    let mut failures = Vec::new();
    // How many files got each kind of "not written" note.
    let mut noted: Vec<(&str, usize)> = vec![
        ("blend shape", 0),
        ("shear", 0),
        ("bind space", 0),
        ("does not fit", 0),
        ("texture", 0),
        ("bad vertex numbers", 0),
    ];
    let mut other_notes = Vec::new();
    for path in &list {
        if path.components().any(|c| c.as_os_str() == "fuzz") {
            continue;
        }
        let Ok(model) = bhippi_formats::read(path) else { continue };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        read += 1;
        let written = match std::panic::catch_unwind(|| write_model(&model, FbxVersion::V7400)) {
            Ok(Ok(w)) => w,
            Ok(Err(e)) => {
                failures.push(format!("{name}: not written: {e}"));
                continue;
            }
            Err(_) => {
                failures.push(format!("{name}: the writer panicked"));
                continue;
            }
        };
        // Deterministic on real files too.
        if write_model(&model, FbxVersion::V7400).is_ok_and(|w| w.bytes == written.bytes) {
            same_bytes += 1;
        } else {
            failures.push(format!("{name}: two writes gave different bytes"));
        }
        for note in &written.not_written {
            match noted.iter_mut().find(|(k, _)| note.contains(*k)) {
                Some((_, n)) => *n += 1,
                None => other_notes.push(format!("{name}: {note}")),
            }
        }
        meshes += model.meshes.len();
        skinned +=
            model.meshes.iter().filter(|m| m.skin.as_ref().is_some_and(|s| s.skinned)).count();
        clips += model.clips.len();
        textures += model.textures.len();
        bytes_out += written.bytes.len();
        // Read by ufbx: the same meshes, faces and clips.
        let triangles: usize = model.meshes.iter().map(|m| m.indices.len() / 3).sum();
        match reference(&written.bytes) {
            Ok(got) if got == (model.meshes.len(), triangles, model.clips.len()) => ufbx_ok += 1,
            Ok(got) => failures.push(format!(
                "{name}: ufbx reads {got:?} (meshes, faces, clips), written {:?}",
                (model.meshes.len(), triangles, model.clips.len())
            )),
            Err(e) => failures.push(format!("{name}: ufbx refuses the written file: {e}")),
        }
        // Read by our reader: the same model.
        let file = out.join("written.fbx");
        std::fs::write(&file, &written.bytes).unwrap();
        match bhippi_formats::read(&file) {
            Ok(back) => match compare(&model, &back) {
                Ok(()) => ours_ok += 1,
                Err(e) => failures.push(format!("{name}: {e}")),
            },
            Err(e) => failures.push(format!("{name}: our reader refuses the written file: {e}")),
        }
    }
    let _ = std::fs::remove_dir_all(&out);
    eprintln!(
        "writer on the corpus: {read} files read; {ours_ok} round-trip through our reader; ufbx reads {ufbx_ok} written files with the same meshes, faces and clips; {same_bytes} written twice byte for byte ({meshes} meshes, {skinned} skinned, {clips} clips, {textures} textures, {:.1} MB written, {:.1} s)",
        bytes_out as f64 / 1e6,
        started.elapsed().as_secs_f64()
    );
    for (kind, n) in &noted {
        eprintln!("  not written, {kind}: notes in {n} places");
    }
    for n in other_notes.iter().take(20) {
        eprintln!("  other note: {n}");
    }
    for f in failures.iter().take(60) {
        eprintln!("  {f}");
    }
    assert!(read > 0, "no corpus files found");
    assert!(failures.is_empty(), "{} problems on the corpus", failures.len());
}
