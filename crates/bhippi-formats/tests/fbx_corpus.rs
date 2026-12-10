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

/// Animation: at one sampled moment of each clip, every bone's world
/// position (after axis and unit conversion) must match ufbx's evaluation
/// of the same stack at the same time.
#[test]
fn animation_matches_ufbx_on_the_corpus() {
    let Some(dir) = std::env::var_os("BHIPPI_FBX_CORPUS") else {
        eprintln!("BHIPPI_FBX_CORPUS not set: skipped");
        return;
    };
    let mut list = Vec::new();
    files(Path::new(&dir), &mut list);
    list.sort();
    let opts = || ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };
    let (mut clips, mut clips_ok, mut bones_checked, mut meshes_checked) = (0, 0, 0, 0);
    let mut differ = Vec::new();
    for path in &list {
        if path.components().any(|c| c.as_os_str() == "fuzz") {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Ok(scene) = ufbx::load_memory(&bytes, opts()) else { continue };
        let Ok(model) = bhippi_formats::read(path) else { continue };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Bone names that occur once in both (so the match is certain).
        let unique = |n: &str| model.bones.iter().filter(|b| b.name == n).count() == 1;
        for clip in &model.clips {
            if clip.tracks.is_empty() {
                continue;
            }
            let Some(stack) =
                scene.anim_stacks.iter().find(|s| s.element.name == clip.name.as_str())
            else {
                continue;
            };
            // One of our sampled moments, about a third in.
            let samples = &clip.tracks[0].times;
            let local = samples[samples.len() / 3];
            let time = stack.time_begin + f64::from(local);
            let Ok(eval) = ufbx::evaluate_scene(&scene, &stack.anim, time, Default::default())
            else {
                continue;
            };
            let worlds = bhippi_formats::pose::bone_worlds(&model, Some(clip), local);
            let size = model
                .bounds()
                .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0f32, f32::max))
                .unwrap_or(1.0)
                .max(1e-3);
            clips += 1;
            let mut worst = 0.0f32;
            let mut worst_bone = String::new();
            for (bone, world) in model.bones.iter().zip(&worlds) {
                if !unique(&bone.name) {
                    continue;
                }
                let Some(node) = eval.nodes.iter().find(|n| n.element.name == bone.name.as_str())
                else {
                    continue;
                };
                let m = &node.node_to_world;
                let want = [m.m03 as f32, m.m13 as f32, m.m23 as f32];
                let got = [world[3][0], world[3][1], world[3][2]];
                let d = (0..3).map(|i| (want[i] - got[i]).abs()).fold(0.0f32, f32::max) / size;
                bones_checked += 1;
                if d > worst {
                    worst = d;
                    worst_bone = bone.name.clone();
                }
            }
            // The posed meshes: our skinned and node-following meshes against
            // ufbx's skinning, compared as the bounds of the whole posed scene.
            if let Ok(skinned) = ufbx::evaluate_scene(
                &scene,
                &stack.anim,
                time,
                ufbx::EvaluateOpts { evaluate_skinning: true, ..Default::default() },
            ) {
                let mut want = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
                for node in skinned.nodes.iter() {
                    let Some(mesh) = node.mesh.as_ref() else { continue };
                    let skin = !mesh.skin_deformers.is_empty();
                    for face in mesh.faces.iter().filter(|f| f.num_indices >= 3) {
                        for i in face.index_begin..face.index_begin + face.num_indices {
                            let p = if skin {
                                let v = mesh.skinned_position.values
                                    [mesh.skinned_position.indices[i as usize] as usize];
                                if mesh.skinned_is_local {
                                    ufbx::transform_position(&node.geometry_to_world, v)
                                } else {
                                    v
                                }
                            } else {
                                ufbx::transform_position(
                                    &node.geometry_to_world,
                                    mesh.vertex_position[i as usize],
                                )
                            };
                            for (k, v) in
                                [p.x as f32, p.y as f32, p.z as f32].into_iter().enumerate()
                            {
                                if v.is_finite() {
                                    want.0[k] = want.0[k].min(v);
                                    want.1[k] = want.1[k].max(v);
                                }
                            }
                        }
                    }
                }
                let mut got = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
                for mesh in &model.meshes {
                    let posed = bhippi_formats::pose::skin_mesh(mesh, &worlds);
                    let points = posed.as_ref().map_or(&mesh.positions, |p| &p.0);
                    for p in points.iter().filter(|p| p.iter().all(|c| c.is_finite())) {
                        for k in 0..3 {
                            got.0[k] = got.0[k].min(p[k]);
                            got.1[k] = got.1[k].max(p[k]);
                        }
                    }
                }
                if want.0[0].is_finite() && got.0[0].is_finite() {
                    let off = (0..3)
                        .map(|k| (want.0[k] - got.0[k]).abs().max((want.1[k] - got.1[k]).abs()))
                        .fold(0.0f32, f32::max)
                        / size;
                    meshes_checked += 1;
                    if off > worst {
                        worst = off;
                        worst_bone = "(posed mesh bounds)".into();
                    }
                }
            }
            if worst <= 5e-3 {
                clips_ok += 1;
            } else if differ.len() < 30 {
                differ.push(format!(
                    "{name} [{}] bone {worst_bone}: off by {worst:.4} of the model size",
                    clip.name
                ));
            }
        }
    }
    eprintln!(
        "animation: {clips_ok} of {clips} clips match ufbx ({bones_checked} bone positions, {meshes_checked} posed scenes)"
    );
    for d in &differ {
        eprintln!("  {d}");
    }
    assert!(clips > 0, "no animated files found");
    assert_eq!(clips_ok, clips, "{} clips posed differently from ufbx", clips - clips_ok);
}

/// Blend shapes: on every valid file with blend deformers, each uniquely
/// named mesh node is posed by ours and by ufbx (blend shapes, then skin)
/// and compared corner by corner: at a moment of each clip that ours
/// animates, or at rest when the file has no animation.
#[test]
fn blend_shapes_match_ufbx_on_the_corpus() {
    let Some(dir) = std::env::var_os("BHIPPI_FBX_CORPUS") else {
        eprintln!("BHIPPI_FBX_CORPUS not set: skipped");
        return;
    };
    let mut list = Vec::new();
    files(Path::new(&dir), &mut list);
    list.sort();
    let opts = || ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };
    let (mut files_seen, mut moments, mut matched, mut meshes) = (0, 0, 0, 0);
    let mut differ = Vec::new();
    for path in &list {
        if path.components().any(|c| c.as_os_str() == "fuzz") {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Ok(scene) = ufbx::load_memory(&bytes, opts()) else { continue };
        if scene.blend_deformers.is_empty() {
            continue;
        }
        let Ok(model) = bhippi_formats::read(path) else { continue };
        if bhippi_formats::fbx::has_duplicate_objects(&bytes) {
            continue;
        }
        files_seen += 1;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let size = model
            .bounds()
            .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0f32, f32::max))
            .unwrap_or(1.0)
            .max(1e-3);
        // (our clip, its local time, ufbx's anim and time); at rest when the
        // file has no animation.
        let mut cases: Vec<(Option<&bhippi_formats::Clip>, f32, &ufbx::Anim, f64)> = Vec::new();
        for clip in &model.clips {
            let times = match (clip.weights.first(), clip.tracks.first()) {
                (Some(w), _) => &w.times,
                (None, Some(t)) => &t.times,
                _ => continue,
            };
            let Some(stack) =
                scene.anim_stacks.iter().find(|s| s.element.name == clip.name.as_str())
            else {
                continue;
            };
            let local = times[times.len() / 2];
            cases.push((Some(clip), local, &stack.anim, stack.time_begin + f64::from(local)));
        }
        // No clip to check: the file as it stands (ufbx's default animation
        // at 0 must leave it at rest too).
        if cases.is_empty() {
            cases.push((None, 0.0, &scene.anim, 0.0));
        }
        for (clip, local, anim, time) in cases {
            let Ok(eval) = ufbx::evaluate_scene(
                &scene,
                anim,
                time,
                ufbx::EvaluateOpts { evaluate_skinning: true, ..Default::default() },
            ) else {
                continue;
            };
            let worlds = bhippi_formats::pose::bone_worlds(&model, clip, local);
            let weights = bhippi_formats::pose::channel_weights(&model, clip, local);
            moments += 1;
            let mut worst = 0.0f32;
            let mut worst_at = String::new();
            for node in eval.nodes.iter() {
                let Some(mesh) = node.mesh.as_ref() else { continue };
                if mesh.blend_deformers.is_empty() {
                    continue;
                }
                let node_name: &str = node.element.name.as_ref();
                if eval.nodes.iter().filter(|n| n.element.name == node_name).count() != 1 {
                    continue;
                }
                // ufbx's corners in our order: by material slot, then face order.
                let deformed = !mesh.skin_deformers.is_empty() || !mesh.blend_deformers.is_empty();
                let slot = |f: usize| mesh.face_material.get(f).copied().unwrap_or(0);
                let mut slots: Vec<u32> = (0..mesh.faces.len()).map(slot).collect();
                slots.sort_unstable();
                slots.dedup();
                // Triangles as fans of each face (the same split as ours).
                let mut want: Vec<[[f32; 3]; 3]> = Vec::new();
                for s in slots {
                    for (f, face) in mesh.faces.iter().enumerate() {
                        if slot(f) != s || face.num_indices < 3 {
                            continue;
                        }
                        let mut corners: Vec<[f32; 3]> = Vec::new();
                        for i in face.index_begin..face.index_begin + face.num_indices {
                            let p = if deformed {
                                let v = mesh.skinned_position.values
                                    [mesh.skinned_position.indices[i as usize] as usize];
                                if mesh.skinned_is_local {
                                    ufbx::transform_position(&node.geometry_to_world, v)
                                } else {
                                    v
                                }
                            } else {
                                ufbx::transform_position(
                                    &node.geometry_to_world,
                                    mesh.vertex_position[i as usize],
                                )
                            };
                            corners.push([p.x as f32, p.y as f32, p.z as f32]);
                        }
                        for k in 1..corners.len() - 1 {
                            want.push([corners[0], corners[k], corners[k + 1]]);
                        }
                    }
                }
                // Ours: every triangle's three posed points.
                let mut got: Vec<[[f32; 3]; 3]> = Vec::new();
                for m in model.meshes.iter().filter(|m| m.name == node_name) {
                    let posed = bhippi_formats::pose::pose_mesh(m, &worlds, &weights);
                    let points = posed.as_ref().map_or(&m.positions, |p| &p.0);
                    for t in m.indices.as_chunks::<3>().0 {
                        got.push(t.map(|i| points[i as usize]));
                    }
                }
                meshes += 1;
                let gap = |a: [f32; 3], b: [f32; 3]| {
                    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)
                };
                // A mirrored node flips our winding: either order counts.
                let off = if got.len() == want.len() {
                    got.iter()
                        .zip(&want)
                        .map(|(g, w)| {
                            let same = gap(g[0], w[0]).max(gap(g[1], w[1])).max(gap(g[2], w[2]));
                            let flipped = gap(g[0], w[0]).max(gap(g[1], w[2])).max(gap(g[2], w[1]));
                            same.min(flipped)
                        })
                        .fold(0.0f32, f32::max)
                        / size
                } else {
                    f32::INFINITY
                };
                if off > worst {
                    worst = off;
                    worst_at = format!("{node_name} ({} vs {} triangles)", got.len(), want.len());
                }
            }
            if worst <= 1e-3 {
                matched += 1;
            } else if differ.len() < 30 {
                let at = clip.map_or("rest".to_string(), |c| c.name.clone());
                differ
                    .push(format!("{name} [{at}] {worst_at}: off by {worst:.4} of the model size"));
            }
        }
    }
    eprintln!(
        "blend shapes: {matched} of {moments} moments match ufbx ({files_seen} files, {meshes} meshes compared triangle by triangle)"
    );
    for d in &differ {
        eprintln!("  {d}");
    }
    assert!(moments > 0, "no files with blend shapes found");
    assert_eq!(matched, moments, "{} moments posed differently from ufbx", moments - matched);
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
