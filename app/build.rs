//! Embeds the Bhippi icon (`crates/bhippi-ui/assets/brand/bhippi.ico`, made
//! by `cargo xtask icon`) as the exe's icon resource. Resource id 1 is the
//! one GPUI loads for its window class, so the window and the taskbar show
//! it too.

fn main() {
    let ico = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/bhippi-ui/assets/brand/bhippi.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let rc = out.join("bhippi.rc");
    let ico = ico.canonicalize().unwrap_or(ico).display().to_string().replace('\\', "/");
    // `\?\` prefixes from canonicalize are not for rc.exe.
    let ico = ico.trim_start_matches("//?/");
    std::fs::write(&rc, format!("1 ICON \"{ico}\"\n")).expect("write bhippi.rc");
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .expect("embed the icon resource");
}
