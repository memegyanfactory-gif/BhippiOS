//! Packs what the vehicles, buildings and plants of the library are made from
//! for `src/packed.rs`, and embeds the TypeScript 7 checker package (`@typescript/typescript-win32-x64`
//! 7.0.2, Apache-2.0) when `cargo xtask tools` has fetched it into
//! `target/tools/typescript-7.0.2/`, after checking its SHA-256. Without it
//! the build still works and the type check reports the checker missing.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const PACKAGE: &str = "typescript-typescript-win32-x64-7.0.2.tgz";
const SHA256: &str = "61fc4e141d2bc687db580e71bbfa63b9c209f0310645d82ca1b457eb3a24fd19";

/// Files of folders one after the other, for `src/packed.rs`: a name gets what
/// is said before it; settings are deflated.
fn pack(folders: &[(PathBuf, &str, &str)]) -> Vec<u8> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for (folder, prefix, end) in folders {
        println!("cargo:rerun-if-changed={}", folder.display());
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if name.ends_with(end) {
                files.push((format!("{prefix}{name}"), path));
            }
        }
    }
    files.sort();
    let mut all = Vec::new();
    for (name, path) in files {
        let mut bytes = std::fs::read(&path).expect("read a file to pack");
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
    all
}

/// Adds the sources in a folder to what is hashed.
fn sources(hash: &mut Sha256, folder: &Path) {
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut all: Vec<PathBuf> =
        std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    for path in all {
        if path.is_dir() {
            sources(hash, &path);
        } else if path.extension().is_some_and(|e| e == "rs") {
            hash.update(std::fs::read(&path).expect("read a source"));
        }
    }
}

/// What the makers of vehicles, buildings and plants work from, and a name
/// for all they can make: it changes when a maker or its settings do.
fn makers(out: &Path) {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let [vehicles, buildings, plants] =
        ["bhippi-vehicle", "bhippi-building", "bhippi-plant"].map(|c| crates.join(c));
    let of = |folder: PathBuf, prefix, end| (folder, prefix, end);
    let pictures = |folder| (crates.join("bhippi-game/library").join(folder), folder, ".jpg");
    let packs = [
        (
            "vehicles.bin",
            vec![
                of(vehicles.join("vehicles"), "", ".vehicle.json"),
                of(vehicles.join("vehicles/kits"), "kits/", ".kit.json"),
                of(crates.join("bhippi-game/library/vehicles"), "vehicles/", ".jpg"),
            ],
        ),
        (
            "buildings.bin",
            vec![
                of(buildings.join("buildings"), "", ".building.json"),
                of(buildings.join("styles"), "styles/", ".style.json"),
                of(buildings.join("kits"), "kits/", ".kit.json"),
                pictures("buildings/"),
                pictures("street/"),
                pictures("stones/"),
                pictures("furniture/"),
            ],
        ),
        (
            "plants.bin",
            vec![
                of(plants.join("plants"), "plants/", ".plant.json"),
                of(plants.join("leaves"), "leaves/", ".leaf.json"),
                of(plants.join("barks"), "barks/", ".bark.json"),
                pictures("plants/"),
            ],
        ),
        ("materials.bin", vec![pictures("materials/")]),
    ];
    let mut hash = Sha256::new();
    for (name, folders) in packs {
        let all = pack(&folders);
        hash.update(&all);
        std::fs::write(out.join(name), all).expect("write what the makers need");
    }
    for its in [vehicles, buildings, plants, crates.join("bhippi-formats")] {
        sources(&mut hash, &its.join("src"));
    }
    let key: String = hash.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect();
    println!("cargo:rustc-env=BHIPPI_PIECES_KEY={key}");
}

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    makers(&out);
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
