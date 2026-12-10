//! Lists 3D files under a folder whose model has a real skin and a clip.
//!   cargo run -p bhippi-formats --release --example find_skinned -- <folder>
fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(es) = std::fs::read_dir(d) {
        for e in es.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out)
            } else if bhippi_formats::is_model_file(&p) {
                out.push(p)
            }
        }
    }
}
fn main() {
    let dir = std::env::args().nth(1).expect("folder");
    let mut files = Vec::new();
    walk(std::path::Path::new(&dir), &mut files);
    for f in files {
        if let Ok(m) = bhippi_formats::read(&f) {
            let skinned =
                m.meshes.iter().filter(|x| x.skin.as_ref().is_some_and(|s| s.skinned)).count();
            if skinned > 0 {
                println!(
                    "{} skinned meshes, {} clips, {} bones: {}",
                    skinned,
                    m.clips.len(),
                    m.stats.bones,
                    f.display()
                );
            }
        }
    }
}
