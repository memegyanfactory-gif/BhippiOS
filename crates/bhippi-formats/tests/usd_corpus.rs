//! Engine plan acceptance A3: every file of the usd-wg/assets collection
//! opens, or (when it is malformed or needs what the viewer cannot show)
//! gives a readable error; none panics.
//!
//!   set BHIPPI_USD_CORPUS=<path to a clone of github.com/usd-wg/assets>
//!   cargo test -p bhippi-formats --release --test usd_corpus -- --nocapture

use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            files(&p, out);
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
            matches!(x.to_ascii_lowercase().as_str(), "usd" | "usda" | "usdc" | "usdz")
        }) {
            out.push(p);
        }
    }
}

#[test]
fn every_usd_asset_opens_or_says_why() {
    let Some(dir) = std::env::var_os("BHIPPI_USD_CORPUS") else {
        eprintln!("BHIPPI_USD_CORPUS not set: skipped");
        return;
    };
    let mut list = Vec::new();
    files(Path::new(&dir), &mut list);
    list.sort();
    assert!(!list.is_empty(), "no USD files found");
    let (mut opened, mut with_meshes, mut errors) = (0, 0, Vec::new());
    let (mut animated, mut moving, mut skinned) = (0, 0, 0);
    let mut still = Vec::new();
    let mut panics = Vec::new();
    let started = std::time::Instant::now();
    for path in &list {
        let name = path.strip_prefix(&dir).unwrap_or(path).display().to_string();
        match std::panic::catch_unwind(|| bhippi_formats::read(path)) {
            Err(_) => panics.push(name),
            Ok(Ok(m)) => {
                opened += 1;
                if m.stats.triangles > 0 {
                    with_meshes += 1;
                }
                if m.meshes.iter().any(|x| x.skin.as_ref().is_some_and(|s| s.skinned)) {
                    skinned += 1;
                }
                if let Some(clip) =
                    m.clips.iter().find(|c| !c.tracks.is_empty() && c.duration > 0.0)
                {
                    animated += 1;
                    let a = bhippi_formats::pose::bone_worlds(&m, Some(clip), 0.0);
                    let moved = [0.2f32, 0.4, 0.6, 0.8, 1.0].iter().any(|f| {
                        let b =
                            bhippi_formats::pose::bone_worlds(&m, Some(clip), clip.duration * f);
                        m.meshes.iter().any(|x| {
                            match (
                                bhippi_formats::pose::skin_mesh(x, &a),
                                bhippi_formats::pose::skin_mesh(x, &b),
                            ) {
                                (Some(p), Some(q)) => {
                                    p.0.iter()
                                        .zip(&q.0)
                                        .any(|(u, v)| (0..3).any(|k| (u[k] - v[k]).abs() > 1e-6))
                                }
                                _ => false,
                            }
                        })
                    });
                    if moved { moving += 1 } else { still.push(name.clone()) }
                }
            }
            Ok(Err(e)) => {
                let msg = e.to_string();
                assert!(!msg.trim().is_empty(), "{name}: empty error");
                errors.push(format!("{name}: {msg}"));
            }
        }
    }
    eprintln!(
        "{} USD files in {:.1}s: {opened} open ({with_meshes} with meshes), {} give an error, {} panic",
        list.len(),
        started.elapsed().as_secs_f64(),
        errors.len(),
        panics.len()
    );
    eprintln!("{skinned} skinned, {animated} animated, {moving} of them move a mesh");
    for s in &still {
        eprintln!("  animation moves no mesh: {s}");
    }
    for e in errors.iter().take(60) {
        eprintln!("  {e}");
    }
    for p in &panics {
        eprintln!("  PANIC {p}");
    }
    assert!(panics.is_empty(), "{} files panicked", panics.len());
}
