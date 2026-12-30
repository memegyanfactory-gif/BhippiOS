//! Gives every surface to the GLSL reader that wgpu uses and tells which it
//! does not take, and why.

use bhippi_material::{glsl, surface::Surface};
use std::collections::BTreeMap;

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("surfaces");
    let texts: BTreeMap<String, String> = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| {
            let id = e.path().file_stem().unwrap().to_string_lossy().into_owned();
            (id, std::fs::read_to_string(e.path()).unwrap().replace("\r\n", "\n"))
        })
        .collect();
    let only = std::env::args().nth(1);
    let (mut good, mut bad) = (0, 0);
    for (id, text) in &texts {
        if !text.starts_with("//!") || only.as_ref().is_some_and(|o| o != id) {
            continue;
        }
        let about = |name: &str| {
            let file = root.join("../pictures").join(name).join("about.json");
            serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
        };
        let s = match Surface::read(id, text, about) {
            Ok(s) => s,
            Err(e) => {
                println!("{e}");
                bad += 1;
                continue;
            }
        };
        let parts: Vec<&str> = s.needs.iter().map(|n| texts[n].as_str()).collect();
        let source = glsl::paint(&texts["tools"], &parts, &s);
        let started = std::time::Instant::now();
        let mut reader = naga::front::glsl::Frontend::default();
        let read = reader.parse(&naga::ShaderStage::Fragment.into(), &source);
        let read = read.map_err(|e| e.emit_to_string(&source)).and_then(|module| {
            let mut v = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::default(),
            );
            v.validate(&module).map_err(|e| e.emit_to_string(&source))
        });
        match read {
            Ok(_) => {
                good += 1;
                if only.is_some() {
                    println!("{id}: good, {:?}", started.elapsed());
                }
            }
            Err(e) => {
                bad += 1;
                let most = if only.is_some() { 200 } else { 9 };
                let told: Vec<String> =
                    e.lines().take(most).map(|l| l.chars().take(300).collect()).collect();
                println!("---- {id}\n{}", told.join("\n"));
            }
        }
    }
    println!("{good} good, {bad} bad");
}
