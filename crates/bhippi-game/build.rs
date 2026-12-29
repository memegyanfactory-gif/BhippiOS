//! Packs the vehicles of the library for `src/library_vehicles.rs`, and
//! embeds the TypeScript 7 checker package (`@typescript/typescript-win32-x64`
//! 7.0.2, Apache-2.0) when `cargo xtask tools` has fetched it into
//! `target/tools/typescript-7.0.2/`, after checking its SHA-256. Without it
//! the build still works and the type check reports the checker missing.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const PACKAGE: &str = "typescript-typescript-win32-x64-7.0.2.tgz";
const SHA256: &str = "61fc4e141d2bc687db580e71bbfa63b9c209f0310645d82ca1b457eb3a24fd19";

/// Every settings file and kit of the vehicle maker, deflated, and the
/// pictures of `tools/library/vehicles.py`, one after the other.
fn vehicles(out: &Path) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let settings = here.join("../bhippi-vehicle/vehicles");
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for (folder, prefix, end) in [
        (settings.clone(), "", ".vehicle.json"),
        (settings.join("kits"), "kits/", ".kit.json"),
        (here.join("library/vehicles"), "vehicles/", ".jpg"),
    ] {
        println!("cargo:rerun-if-changed={}", folder.display());
        for path in std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if name.ends_with(end) {
                files.push((format!("{prefix}{name}"), path));
            }
        }
    }
    files.sort();
    let mut all = Vec::new();
    for (name, path) in files {
        let mut bytes = std::fs::read(&path).expect("read a file of the vehicles");
        if name.ends_with(".json") {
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
    std::fs::write(out.join("vehicles.bin"), all).expect("write the vehicles");
}

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    vehicles(&out);
    println!("cargo::rustc-check-cfg=cfg(bhippi_ts_bundled)");
    println!("cargo:rerun-if-env-changed=BHIPPI_TS_PACKAGE");
    let path = std::env::var_os("BHIPPI_TS_PACKAGE").map(PathBuf::from).unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tools/typescript-7.0.2")
            .join(PACKAGE)
    });
    println!("cargo:rerun-if-changed={}", path.display());
    let Ok(bytes) = std::fs::read(&path) else { return };
    let hash = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    if hash != SHA256 {
        println!(
            "cargo:warning={} has SHA-256 {hash}, not the expected one; not embedded",
            path.display()
        );
        return;
    }
    std::fs::write(out.join("typescript.tgz"), &bytes).expect("copy the TypeScript package");
    println!("cargo:rustc-cfg=bhippi_ts_bundled");
}
