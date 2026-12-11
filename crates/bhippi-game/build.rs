//! Embeds the TypeScript 7 checker package (`@typescript/typescript-win32-x64`
//! 7.0.2, Apache-2.0) when `cargo xtask tools` has fetched it into
//! `target/tools/typescript-7.0.2/`, after checking its SHA-256. Without it
//! the build still works and the type check reports the checker missing.

use sha2::{Digest, Sha256};

const PACKAGE: &str = "typescript-typescript-win32-x64-7.0.2.tgz";
const SHA256: &str = "61fc4e141d2bc687db580e71bbfa63b9c209f0310645d82ca1b457eb3a24fd19";

fn main() {
    println!("cargo::rustc-check-cfg=cfg(bhippi_ts_bundled)");
    println!("cargo:rerun-if-env-changed=BHIPPI_TS_PACKAGE");
    let path =
        std::env::var_os("BHIPPI_TS_PACKAGE").map(std::path::PathBuf::from).unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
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
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"))
        .join("typescript.tgz");
    std::fs::write(&out, &bytes).expect("copy the TypeScript package");
    println!("cargo:rustc-cfg=bhippi_ts_bundled");
}
