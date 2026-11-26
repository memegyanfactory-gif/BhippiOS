//! Embeds every pet under `assets/pets/<id>/` (its `pet.json` and PNG
//! strips) into the binary, so new pets drawn into that folder are picked up
//! without code changes.

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("pets");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut pets: Vec<_> = std::fs::read_dir(&root)
        .map(|dir| dir.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    pets.sort();
    let mut code = String::from("pub static BUILTIN: &[(&str, &[(&str, &[u8])])] = &[\n");
    for pet in pets {
        if !pet.join("pet.json").is_file() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", pet.display());
        let id = pet.file_name().unwrap_or_default().to_string_lossy().to_string();
        let mut files: Vec<_> = std::fs::read_dir(&pet)
            .map(|dir| dir.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
            .unwrap_or_default();
        files.sort();
        let _ = writeln!(code, "    ({id:?}, &[");
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".png") || lower == "pet.json") {
                continue;
            }
            println!("cargo:rerun-if-changed={}", file.display());
            let _ = writeln!(code, "        ({name:?}, include_bytes!({:?})),", file.display());
        }
        code.push_str("    ]),\n");
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("builtin_pets.rs");
    std::fs::write(out, code).expect("write builtin_pets.rs");
}
