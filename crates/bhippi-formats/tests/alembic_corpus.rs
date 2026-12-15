//! Engine plan G3.16: every Alembic archive of Blender's test data opens
//! with our own reader, and damaged copies of them never panic.
//!
//!   set BHIPPI_ABC_CORPUS=<path to blender-test-data\alembic>
//!   cargo test -p bhippi-formats --release --test alembic_corpus -- --nocapture
//!
//! The corpus is not committed; without the variable the tests are skipped.

use std::path::{Path, PathBuf};

use bhippi_formats::alembic::{self, Kind, Shape};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            files(&p, out);
        } else if p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| x.eq_ignore_ascii_case("abc"))
        {
            out.push(p);
        }
    }
}

fn corpus() -> Option<(PathBuf, Vec<PathBuf>)> {
    let Some(dir) = std::env::var_os("BHIPPI_ABC_CORPUS") else {
        eprintln!("BHIPPI_ABC_CORPUS not set: skipped");
        return None;
    };
    let dir = PathBuf::from(dir);
    let mut list = Vec::new();
    files(&dir, &mut list);
    list.sort();
    assert!(!list.is_empty(), "no .abc files found");
    Some((dir, list))
}

#[test]
fn every_alembic_archive_opens_or_says_why() {
    let Some((dir, list)) = corpus() else { return };
    let (mut opened, mut with_meshes, mut errors, mut panics) = (0, 0, Vec::new(), Vec::new());
    for path in &list {
        let name = path.strip_prefix(&dir).unwrap_or(path).display().to_string();
        match std::panic::catch_unwind(|| bhippi_formats::read(path)) {
            Err(_) => panics.push(name),
            Ok(Err(e)) => {
                let msg = e.to_string();
                assert!(!msg.trim().is_empty(), "{name}: empty error");
                errors.push(format!("{name}: {msg}"));
            }
            Ok(Ok(m)) => {
                opened += 1;
                with_meshes += usize::from(m.stats.triangles > 0);
                // The object tree as the file has it, for the record.
                let bytes = std::fs::read(path).expect("read again");
                let scene =
                    alembic::read_scene(&bytes).expect("the scene reads when the model does");
                let count = |k: Kind| scene.objects.iter().filter(|o| o.kind == k).count();
                let animated = scene.objects.iter().filter(|o| o.samples > 1).count();
                let most = scene.objects.iter().map(|o| o.samples).max().unwrap_or(0);
                eprintln!(
                    "{name}: {} objects ({} xform, {} polymesh, {} subd, {} curves, {} points, {} camera, {} other), \
                     {} meshes, {} triangles, {} vertices, {} faces ({} quads), {animated} animated (up to {most} samples)",
                    scene.objects.len(),
                    count(Kind::Xform),
                    count(Kind::PolyMesh),
                    count(Kind::SubD),
                    count(Kind::Curves),
                    count(Kind::Points),
                    count(Kind::Camera),
                    count(Kind::Other) + count(Kind::FaceSet) + count(Kind::Group),
                    m.stats.meshes,
                    m.stats.triangles,
                    m.stats.vertices,
                    m.stats.faces,
                    m.stats.quads,
                );
                // Signed volume: positive when closed meshes face outwards.
                let volume: f64 = m
                    .meshes
                    .iter()
                    .flat_map(|x| x.indices.as_chunks::<3>().0.iter().map(move |t| (x, t)))
                    .map(|(x, t)| {
                        let [a, b, c] =
                            [0, 1, 2].map(|k| x.positions[t[k] as usize].map(f64::from));
                        (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                            + a[2] * (b[0] * c[1] - b[1] * c[0]))
                            / 6.0
                    })
                    .sum();
                // Blender's test cubes are closed: turned the right way
                // round (Alembic faces are clockwise) their volume is positive.
                if name.contains("cube") {
                    assert!(volume > 0.0, "{name}: the cubes face inwards (volume {volume})");
                }
                let uvs = m.meshes.iter().filter(|x| !x.uvs.is_empty()).count();
                eprintln!(
                    "    signed volume {volume:.3}, {uvs} meshes with UVs, bounds {:?}",
                    m.bounds()
                );
                for w in &m.warnings {
                    eprintln!("    warning: {w}");
                }
                // What the model holds is sound: every mesh object with
                // faces became a mesh with as many vertices' worth of
                // normals, in finite numbers.
                for mesh in &m.meshes {
                    assert_eq!(mesh.normals.len(), mesh.positions.len(), "{name}: {}", mesh.name);
                    assert!(mesh.uvs.is_empty() || mesh.uvs.len() == mesh.positions.len());
                    assert!(
                        mesh.positions.iter().flatten().all(|v| v.is_finite()),
                        "{name}: {} has positions that are not finite",
                        mesh.name
                    );
                }
                let visible_meshes = scene
                    .objects
                    .iter()
                    .filter(|o| {
                        o.visible && matches!(&o.shape, Shape::Mesh(d) if d.face_counts.iter().any(|&c| c >= 3))
                    })
                    .count();
                assert_eq!(m.stats.meshes, visible_meshes, "{name}: a mesh in the file is missing");
            }
        }
    }
    eprintln!(
        "{} Alembic archives: {opened} open ({with_meshes} with meshes), {} give an error, {} panic",
        list.len(),
        errors.len(),
        panics.len()
    );
    for e in &errors {
        eprintln!("  {e}");
    }
    for p in &panics {
        eprintln!("  PANIC {p}");
    }
    assert!(panics.is_empty(), "{} files panicked", panics.len());
    // Blender's test archives are all valid Ogawa files: each must open.
    assert!(errors.is_empty(), "{} archives did not open", errors.len());
}

/// A small fixed-seed generator (xorshift), so a failure can be repeated.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The fuzz evidence on real archives (the repo has no `fuzz/` set-up):
/// truncated, bit-flipped and overwritten copies of every small archive
/// are read to the end. Errors are fine; a panic fails the test.
#[test]
fn damaged_archives_never_panic() {
    let Some((dir, list)) = corpus() else { return };
    const SMALL: u64 = 4 << 20;
    let (mut archives, mut tried, mut opened) = (0, 0u32, 0u32);
    for path in &list {
        if std::fs::metadata(path).map_or(true, |m| m.len() > SMALL) {
            continue;
        }
        archives += 1;
        let name = path.strip_prefix(&dir).unwrap_or(path).display().to_string();
        let original = std::fs::read(path).expect("read");
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ original.len() as u64);
        let mut check = |bytes: &[u8], what: String| {
            tried += 1;
            match std::panic::catch_unwind(|| alembic::read_bytes(bytes).map(|m| m.meshes.len())) {
                Ok(r) => opened += u32::from(r.is_ok()),
                Err(_) => panic!("{name}: the reader panicked with {what}"),
            }
        };
        // Truncated: 200 lengths spread over the file, and the last 64 bytes
        // one by one (the root group is at the end).
        for i in 0..200 {
            let len = original.len() * i / 200;
            check(&original[..len], format!("the file cut to {len} bytes"));
        }
        for cut in 1..=64.min(original.len()) {
            let len = original.len() - cut;
            check(&original[..len], format!("the file cut to {len} bytes"));
        }
        // One bit flipped, 1500 times; half of them in the last 4 KiB,
        // where the headers and group tables are.
        let mut bytes = original.clone();
        for i in 0..1500 {
            let at = if i % 2 == 0 {
                rng.below(bytes.len())
            } else {
                bytes.len() - 1 - rng.below(bytes.len().min(4096))
            };
            let bit = rng.below(8);
            bytes[at] ^= 1 << bit;
            check(&bytes, format!("bit {bit} of byte {at} flipped"));
            bytes[at] ^= 1 << bit;
        }
        // Eight bytes overwritten with a huge or random number, 500 times.
        for _ in 0..500 {
            let at = rng.below(bytes.len().saturating_sub(8));
            let saved: [u8; 8] = bytes[at..at + 8].try_into().expect("8 bytes");
            let value = match rng.below(4) {
                0 => u64::MAX,
                1 => 1 << 63,
                2 => rng.next() % (bytes.len() as u64 * 2),
                _ => rng.next(),
            };
            bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
            check(&bytes, format!("bytes {at}..{} set to {value:#x}", at + 8));
            bytes[at..at + 8].copy_from_slice(&saved);
        }
        // Several flips at once, 300 times.
        for round in 0..300 {
            let mut copy = original.clone();
            for _ in 0..1 + rng.below(16) {
                let at = rng.below(copy.len());
                copy[at] ^= 1 << rng.below(8);
            }
            check(&copy, format!("several bits flipped (round {round})"));
        }
    }
    eprintln!(
        "{archives} of {} archives are small enough to damage: {tried} damaged copies read, {opened} still open, 0 panics",
        list.len()
    );
    assert!(archives > 0, "no small archives");
}

/// Acceptance C25: what we write reads back as the same model. Every model
/// of the corpus folder (`.abc`, and `.fbx` with its first clip baked).
#[test]
fn models_written_as_alembic_read_back_the_same() {
    let Some(dir) = std::env::var_os("BHIPPI_ABC_CORPUS") else {
        eprintln!("BHIPPI_ABC_CORPUS not set: skipped");
        return;
    };
    let (_, list) = corpus().expect("set above");
    let mut paths = list;
    if let Some(fbx) = std::env::var_os("BHIPPI_FBX_CORPUS") {
        let found = std::fs::read_dir(fbx).into_iter().flatten().flatten().map(|e| e.path());
        paths.extend(found.filter(|p| p.extension().is_some_and(|x| x == "fbx")));
    }
    let (mut same, mut baked) = (0, 0);
    for path in &paths {
        let Ok(model) = bhippi_formats::read(path) else { continue };
        let name = path.strip_prefix(&dir).unwrap_or(path).display();
        let written = match alembic::write::write_model(&model, None, 24.0) {
            Ok(w) => w,
            // Broken input (points that are not numbers) is refused in words.
            Err(e) => {
                eprintln!("{name}: refused: {e}");
                continue;
            }
        };
        let back = alembic::read_bytes(&written.bytes).expect("our own file opens");
        let full: Vec<_> = model.meshes.iter().filter(|m| m.indices.len() >= 3).collect();
        assert_eq!(full.len(), back.meshes.len(), "{name}");
        for (a, b) in full.iter().zip(&back.meshes) {
            assert_eq!(a.positions, b.positions, "{name}: {}", a.name);
            assert_eq!(a.indices, b.indices, "{name}: {}", a.name);
            let close = |a: &[f32], b: &[f32]| {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5 * a.abs().max(1.0))
            };
            assert!(close(a.uvs.as_flattened(), b.uvs.as_flattened()), "{name}: {} UVs", a.name);
            let unit =
                a.normals.iter().all(|n| (n.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-3);
            assert!(
                !unit || close(a.normals.as_flattened(), b.normals.as_flattened()),
                "{name}: {} normals",
                a.name
            );
        }
        same += 1;
        if let Some(clip) = model.clips.first()
            && clip.duration < 10.0
            && let Ok(w) = alembic::write::write_model(&model, Some(clip), 24.0)
        {
            alembic::read_bytes(&w.bytes).expect("a baked clip opens");
            baked += 1;
        }
    }
    eprintln!("{same} models the same after a round trip, {baked} clips baked");
    assert!(same > 0);
}
