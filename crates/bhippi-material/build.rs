//! Packs the surfaces, the materials and, with the feature `pictures`, the
//! photographs for `src/packed.rs`:
//! one file after the other, how long the name is (two bytes), how long the
//! file (four), the name, the file. Texts are deflated.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Every file below a folder that ends like this, by its name from `root` on.
fn below(root: &Path, folder: &Path, ends: &[&str], out: &mut Vec<(String, PathBuf)>) {
    println!("cargo:rerun-if-changed={}", folder.display());
    for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        if path.is_dir() {
            below(root, &path, ends, out);
        } else if let Ok(name) = path.strip_prefix(root) {
            let name = name.to_string_lossy().replace('\\', "/");
            if ends.iter().any(|e| name.ends_with(e)) {
                println!("cargo:rerun-if-changed={}", path.display());
                out.push((name, path));
            }
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    below(&root, &root.join("surfaces"), &[".glsl"], &mut files);
    below(&root, &root.join("library"), &[".material.json"], &mut files);
    let all = ["about.json", ".jpg"];
    let some = 1 + usize::from(std::env::var_os("CARGO_FEATURE_PICTURES").is_some());
    below(&root, &root.join("pictures"), &all[..some], &mut files);
    files.sort();
    let mut all = Vec::new();
    for (name, path) in files {
        // Somebody may just be saving it: then it comes with the next build.
        let Ok(mut bytes) = std::fs::read(&path) else { continue };
        if !name.ends_with(".jpg") {
            let mut small =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
            small.write_all(&bytes).expect("deflate");
            bytes = small.finish().expect("deflate");
        }
        all.extend((name.len() as u16).to_le_bytes());
        all.extend((bytes.len() as u32).to_le_bytes());
        all.extend(name.as_bytes());
        all.extend(bytes);
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("materials.bin"), all).expect("write the packed library");
}
