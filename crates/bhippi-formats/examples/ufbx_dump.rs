//! What the reference (ufbx) makes of a file: element counts and its
//! warnings. Debugging aid for the FBX reader.

fn main() {
    let path = std::env::args().nth(1).expect("an .fbx file");
    let data = std::fs::read(&path).expect("readable");
    match ufbx::load_memory(&data, ufbx::LoadOpts::default()) {
        Ok(scene) => {
            println!(
                "nodes {} meshes {} materials {} version {}",
                scene.nodes.len(),
                scene.meshes.len(),
                scene.materials.len(),
                scene.metadata.version
            );
            for w in scene.metadata.warnings.iter() {
                println!(
                    "warning: {} ({:?}, count {})",
                    w.description.as_ref() as &str,
                    w.type_,
                    w.count
                );
            }
        }
        Err(e) => println!("error: {}", e.description.as_ref() as &str),
    }
}
