//! Makes the distance versions of models, beside them or in a folder.
//! cargo run --release -p bhippi-formats --example far -- [--out DIR] FILE.glb …
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut out: Option<PathBuf> = None;
    if args.first().is_some_and(|a| a == "--out") {
        out = Some(PathBuf::from(args.get(1).ok_or("--out needs a folder")?));
        args.drain(..2);
    }
    for file in &args {
        let start = Instant::now();
        let mut model = bhippi_formats::read(Path::new(file)).map_err(|e| e.to_string())?;
        model.decode_textures();
        let read = start.elapsed();
        let versions = bhippi_formats::far::versions(&mut model)?;
        let name = Path::new(file).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let dir = out.clone().or_else(|| Path::new(file).parent().map(Path::to_path_buf));
        let dir = dir.unwrap_or_default();
        print!("{name}: {} triangles", model.stats.triangles);
        for (step, bytes) in versions.iter().enumerate() {
            let to = dir.join(bhippi_formats::far::beside(&name, step + 1));
            std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
            let far = bhippi_formats::read(&to).map_err(|e| e.to_string())?;
            print!(
                "; far{}: {} triangles, {} parts, {} KB",
                step + 1,
                far.stats.triangles,
                far.meshes.len(),
                bytes.len() / 1024
            );
        }
        println!(
            "; read {:.1} s, made {:.1} s",
            read.as_secs_f32(),
            (start.elapsed() - read).as_secs_f32()
        );
    }
    Ok(())
}
