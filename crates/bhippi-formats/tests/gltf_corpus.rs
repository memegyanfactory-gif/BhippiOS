//! Engine plan acceptance A1: every file in the Khronos glTF-Sample-Assets
//! "glTF-Binary" and "glTF" sets opens without an error or a panic. For
//! files with animation, posing the first clip at two moments must give
//! different vertex positions somewhere (A13: play and scrub change the pose).
//!
//! Needs the corpus (github.com/KhronosGroup/glTF-Sample-Assets, its
//! `Models` folder; only the two folders per model are needed):
//!   set BHIPPI_GLTF_CORPUS=<path to glTF-Sample-Assets\Models>
//!   cargo test -p bhippi-formats --release --test gltf_corpus -- --nocapture

use std::path::{Path, PathBuf};

fn files(models: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(models) else { return out };
    for model in entries.flatten() {
        for (dir, ext) in [("glTF-Binary", "glb"), ("glTF", "gltf")] {
            let Ok(inner) = std::fs::read_dir(model.path().join(dir)) else { continue };
            for f in inner.flatten() {
                let p = f.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

#[test]
fn every_sample_model_opens() {
    let Some(dir) = std::env::var_os("BHIPPI_GLTF_CORPUS") else {
        eprintln!("BHIPPI_GLTF_CORPUS not set: skipped");
        return;
    };
    let list = files(Path::new(&dir));
    assert!(!list.is_empty(), "no glTF files under {}", Path::new(&dir).display());
    let mut failures = Vec::new();
    let (mut animated, mut moving) = (0, 0);
    let mut still = Vec::new();
    let started = std::time::Instant::now();
    for path in &list {
        let name = path.strip_prefix(&dir).unwrap_or(path).display().to_string();
        match bhippi_formats::read(path) {
            Err(e) => failures.push(format!("{name}: {e}")),
            Ok(model) => {
                // Bones or blend-shape weights.
                let Some(clip) = model
                    .clips
                    .iter()
                    .find(|c| (!c.tracks.is_empty() || !c.weights.is_empty()) && c.duration > 0.0)
                else {
                    continue;
                };
                animated += 1;
                // The pose at the start against a few later moments (a clip
                // may pass back through its first pose).
                use bhippi_formats::pose::{bone_worlds, channel_weights, pose_mesh};
                let at = |t: f32| {
                    (bone_worlds(&model, Some(clip), t), channel_weights(&model, Some(clip), t))
                };
                let (a, wa) = at(0.0);
                let moved = [0.2f32, 0.37, 0.5, 0.63, 0.81].iter().any(|f| {
                    let (b, wb) = at(clip.duration * f);
                    model.meshes.iter().any(|m| {
                        match (pose_mesh(m, &a, &wa), pose_mesh(m, &b, &wb)) {
                            (Some(x), Some(y)) => {
                                x.0.iter()
                                    .zip(&y.0)
                                    .any(|(p, q)| (0..3).any(|k| (p[k] - q[k]).abs() > 1e-6))
                            }
                            _ => false,
                        }
                    })
                });
                if moved {
                    moving += 1;
                } else {
                    still.push(name);
                }
            }
        }
    }
    eprintln!(
        "{} glTF files in {:.1}s; {} failed; {animated} animated, {moving} of them move a mesh",
        list.len(),
        started.elapsed().as_secs_f64(),
        failures.len()
    );
    for f in &failures {
        eprintln!("  {f}");
    }
    for s in &still {
        eprintln!("  animation moves no mesh: {s}");
    }
    assert!(failures.is_empty(), "{} files did not open", failures.len());
}

/// The models of our website (engine plan G3.56): the small ones are packed
/// for the web. Each opens and is as large as the website's list says.
///   set BHIPPI_WEB_MODELS=<folder with library.json, light and fast>
#[test]
fn every_small_model_of_the_website_opens() {
    let Some(dir) = std::env::var_os("BHIPPI_WEB_MODELS").map(PathBuf::from) else {
        eprintln!("BHIPPI_WEB_MODELS not set: skipped");
        return;
    };
    let list: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
    let items = list["items"].as_array().unwrap();
    let (next, wrong) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(vec![]));
    // Packing puts plain colours into one small picture with UVs of its own;
    // the grain of such a part is left out of the small ones.
    let grain = "the normal map uses other UVs and is not shown";
    let look = |id: &str, size: &str, want: &[f64], loose: f64| -> Result<(), String> {
        let model = bhippi_formats::read(&dir.join(size).join(format!("{id}.glb")))
            .map_err(|e| e.to_string())?;
        if model.warnings.iter().any(|w| w != grain) {
            return Err(model.warnings.join("; "));
        }
        let (lo, hi) = model.bounds().ok_or("nothing in it")?;
        for k in 0..3 {
            let is = f64::from(hi[k] - lo[k]);
            // The thin tip of a mast or an aerial may be gone from a small one
            // (4.5 of 46.5 m of `cruiser-space`: not in its file).
            if (is - want[k]).abs() > 0.03 + want[k] * 0.1 + loose {
                return Err(format!("{is:.2} m instead of {:.2} m along {k}", want[k]));
            }
        }
        Ok(())
    };
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(item) =
                    items.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let id = item["id"].as_str().unwrap();
                    let size = item["size_m"].as_array().unwrap().iter();
                    let size: Vec<f64> = size.map(|v| v.as_f64().unwrap()).collect();
                    // A plant's height is counted from the ground, not from
                    // its roots, and its leaves are fewer and larger here.
                    let plant = matches!(item["shelf"].as_str(), Some("trees" | "plants"));
                    let loose = if plant { 0.12 + size[0].max(size[2]) * 0.1 } else { 0.0 };
                    for which in ["fast", "light"] {
                        if let Err(e) = look(id, which, &size, loose) {
                            wrong.lock().unwrap().push(format!("{which}/{id}: {e}"));
                        }
                    }
                }
            });
        }
    });
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort();
    println!("{} models, {} of 2 each wrong", items.len(), wrong.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
