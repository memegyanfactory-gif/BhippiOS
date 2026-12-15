//! The `.blend` reader against Blender's own test files.
//!
//!   git clone https://projects.blender.org/blender/blender-test-data
//!   set BHIPPI_BLEND_CORPUS=<path to blender-test-data>
//!   cargo test -p bhippi-formats --test blend_corpus -- --nocapture
//!
//! Skipped when the variable is not set (the files are not in this repository).

use std::path::{Path, PathBuf};

use bhippi_formats::Model;

fn corpus() -> Option<PathBuf> {
    let dir = std::env::var_os("BHIPPI_BLEND_CORPUS");
    if dir.is_none() {
        eprintln!("BHIPPI_BLEND_CORPUS not set: skipped");
    }
    dir.map(PathBuf::from)
}

fn blends(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            blends(&path, out);
        } else if path.extension().is_some_and(|e| e == "blend") {
            out.push(path);
        }
    }
    out.sort();
}

#[test]
fn every_blend_file_opens_or_says_why() {
    let Some(dir) = corpus() else { return };
    let mut list = Vec::new();
    blends(&dir, &mut list);
    let (mut opened, mut refused, mut meshes, mut skins, mut clips) = (0, 0, 0, 0, 0);
    for path in &list {
        let name = path.strip_prefix(&dir).unwrap_or(path).display();
        let start = std::time::Instant::now();
        match bhippi_formats::read_parts(path) {
            Ok(m) => {
                opened += 1;
                meshes += usize::from(m.stats.meshes > 0);
                skins += usize::from(
                    m.meshes.iter().any(|m| m.skin.as_ref().is_some_and(|s| s.skinned)),
                );
                clips += usize::from(m.stats.clips > 0);
                for mesh in &m.meshes {
                    assert!(!mesh.name.is_empty(), "{name}: a mesh without a name");
                }
                if std::env::var_os("BHIPPI_BLEND_LIST").is_some() {
                    eprintln!(
                        "{name}: {} meshes, {} faces, {} bones, {} clips, {} shapes, {:?}, {} ms",
                        m.stats.meshes,
                        m.stats.faces,
                        m.stats.bones,
                        m.stats.clips,
                        m.stats.blend_shapes,
                        m.bounds(),
                        start.elapsed().as_millis()
                    );
                    m.warnings.iter().for_each(|w| eprintln!("    {w}"));
                }
            }
            Err(e) => {
                refused += 1;
                assert!(!e.to_string().contains("does not understand"), "{name}: a panic");
                eprintln!("{name}: refused: {e}");
            }
        }
    }
    eprintln!(
        "{} files: {opened} open ({meshes} with meshes, {skins} skinned, {clips} animated), {refused} refused",
        list.len()
    );
    assert!(opened > 0);
}

type Corner = [f32; 8];

/// Every face corner of a model: place, UV and normal (zeros when left out).
fn corners(
    model: &Model,
    place: impl Fn([f32; 3]) -> [f32; 3],
    uvs: bool,
    normals: bool,
) -> Vec<Corner> {
    let mut out = Vec::new();
    for m in &model.meshes {
        for &i in &m.indices {
            let i = i as usize;
            let (p, n) = (place(m.positions[i]), place(m.normals[i]));
            let uv = m.uvs.get(i).filter(|_| uvs).copied().unwrap_or_default();
            let len = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            let n = if normals { n.map(|v| v / len) } else { [0.0; 3] };
            out.push([p[0], p[1], p[2], uv[0], uv[1], n[0], n[1], n[2]]);
        }
    }
    // The same corner is in several triangles.
    let bits = |c: &Corner| c.map(f32::to_bits);
    out.sort_by_key(bits);
    out.dedup_by_key(|c| bits(c));
    out
}

/// How many of `a` have no equal in `b`, as exact as the text of the export.
fn without_equal(a: &[Corner], b: &[Corner]) -> usize {
    let same = |x: &Corner, y: &Corner| x.iter().zip(y).all(|(x, y)| (x - y).abs() < 5e-4);
    a.iter().filter(|x| !b.iter().any(|y| same(x, y))).count()
}

/// Blender's own export of these scenes (kept in its tests as `.obj`) is the
/// same shape: every corner's place, and its UV and normal where exported.
/// The exports differ in their settings: which way is up, and the scale.
#[test]
fn scenes_match_what_blender_exports_from_them() {
    let Some(dir) = corpus() else { return };
    let mut failed = Vec::new();
    for (name, y_up, scale) in [
        ("all_quads", true, 2.0),
        ("all_tris", true, 1.0),
        ("cube_loose_edges_verts", false, 1.0),
        ("cube_vertex_groups", false, 1.0),
        ("cubes_positioned", true, 2.0),
        ("cubes_vertex_colors", true, 1.0),
        ("cubes_with_textures", true, 1.0),
        ("fgons", false, 1.0),
        ("materials_pbr", true, 1.0),
        ("non_uniform_scale", true, 1.0),
        ("suzanne_all_data", false, 1.0),
    ] {
        let blend = dir.join(format!("io_tests/blend_geometry/{name}.blend"));
        let obj = dir.join(format!("io_tests/obj/{name}.obj"));
        let ours = bhippi_formats::read_parts(&blend).expect("the scene opens");
        let theirs = bhippi_formats::read_parts(&obj).expect("the export opens");
        let text = std::fs::read_to_string(&obj).expect("readable");
        let has = |what: &str| text.lines().any(|l| l.starts_with(what));
        let (uvs, normals) = (has("vt "), has("vn "));
        let as_exported = |[x, y, z]: [f32; 3]| {
            let p = if y_up { [x, y, z] } else { [x, -z, y] };
            p.map(|v| v * scale)
        };
        let a = corners(&ours, as_exported, uvs, normals);
        let b = corners(&theirs, |p| p, uvs, normals);
        let (missing, extra) = (without_equal(&b, &a), without_equal(&a, &b));
        let triangles = (ours.stats.triangles, theirs.stats.triangles);
        eprintln!(
            "{name}: {} corners, {missing} missing, {extra} extra, triangles {triangles:?}, UVs {uvs}, normals {normals}",
            b.len()
        );
        if missing + extra > 0 || triangles.0 != triangles.1 {
            failed.push(name);
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
