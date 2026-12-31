//! 3D file readers: every supported format becomes one [`Model`] (meshes
//! with positions, normals, UVs and indices in world space, PBR materials,
//! decoded textures, and stats). The 3D file viewer and the engine read only
//! this form, so what the viewer shows is what a game gets.

pub mod alembic;
pub mod blend;
pub mod far;
pub mod fbx;
pub mod glb;
pub mod glb_scene;
mod gltf_reader;
pub mod hdri;
mod lamps;
mod meshopt;
mod model;
mod motion;
mod obj;
pub mod picture;
mod ply;
pub mod pose;
pub mod save;
mod stl;
mod threemf;
mod usd;
mod vox;
pub mod wire;

use std::path::Path;

pub use lamps::{Lamp, LampFunction, LampLight, LampShape, LampSide};
pub use model::{
    Bone, CLEAN_STAIN, Clip, FLAKE_SIZE, Like, Material, Mesh, Model, Morph, MorphChannel,
    MorphShape, Skin, Stats, Surface, Texture, TextureSource, Track, WeightTrack, smooth_normals,
};
pub use motion::{Aim, Belt, Follow, Move, MoveKind, Viewpoint};

/// Names the readers' current behaviour. Change it whenever a reader's
/// output for the same file changes (a fix or a new feature), so caches of
/// read models (the app's model cache) never serve an older result.
pub const READERS_TAG: &str = "usd-primitives-and-own-transform-2026-12-10+picture-textures-2026-12-11+obj-faces-2026-12-16\
     +material-maps-2026-12-16+clear-coat-and-wear-2026-12-29+lamps-that-flash-2026-12-29+moving-parts-2026-12-29\
     +baked-wear-2026-12-29+belts-and-tiles-of-true-size-2026-12-30+leaves-2026-12-30+meshopt-2026-12-30";

/// File extensions the viewer opens (lower case, without the dot).
pub const EXTENSIONS: &[&str] = &[
    "glb", "gltf", "obj", "fbx", "stl", "ply", "3mf", "vox", "usd", "usda", "usdc", "usdz", "abc",
    "blend",
];

/// Whether `path` names a 3D file this crate reads.
pub fn is_model_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Why a file could not be read, in words for the viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(pub String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

impl From<String> for ReadError {
    fn from(s: String) -> Self {
        Self(s)
    }
}

/// Reads any supported 3D file, textures decoded. Never panics on bad
/// input: a reader that panics is caught and reported as an error.
pub fn read(path: &Path) -> Result<Model, ReadError> {
    let mut model = read_parts(path)?;
    let decoded =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.decode_textures()));
    if decoded.is_err() {
        model.warnings.push("a texture could not be decoded".into());
    }
    Ok(model)
}

/// What a `.glb` says of itself, without its points and pictures: quick even
/// for a large one.
pub fn head(path: &Path) -> Option<serde_json::Value> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut start = [0; 20];
    file.read_exact(&mut start).ok()?;
    let long = u32::from_le_bytes([start[12], start[13], start[14], start[15]]);
    if &start[..4] != b"glTF" || &start[16..] != b"JSON" {
        return None;
    }
    let mut text = Vec::new();
    file.take(u64::from(long)).read_to_end(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Reads a 3D file with its textures not yet decoded (`Model::pending_textures`),
/// so its shapes can be shown first; `Model::decode_textures` finishes it.
pub fn read_parts(path: &Path) -> Result<Model, ReadError> {
    let ext =
        path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let path = path.to_path_buf();
    let result = std::panic::catch_unwind(move || match ext.as_str() {
        "glb" | "gltf" => gltf_reader::read(&path),
        "obj" => obj::read(&path),
        "fbx" => fbx::read(&path),
        "3mf" => threemf::read(&path),
        "vox" => vox::read(&path),
        "usd" | "usda" | "usdc" | "usdz" => usd::read(&path),
        "stl" => stl::read(&path),
        "abc" => alembic::read(&path),
        "blend" => blend::read(&path),
        "ply" => ply::read(&path),
        other => Err(ReadError(format!("Bhippi cannot read .{other} files yet."))),
    });
    let mut model = match result {
        Ok(model) => model?,
        Err(_) => {
            return Err(ReadError(
                "The file is damaged or uses something the reader does not understand.".into(),
            ));
        }
    };
    model.finish(bytes);
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Acceptance A5: a file with a wrong extension or garbage bytes gives
    /// a readable error, never a panic.
    #[test]
    fn garbage_files_give_readable_errors() {
        let dir =
            std::env::temp_dir().join(format!("bhippi-formats-garbage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let junk: Vec<u8> =
            (0..4096u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        for ext in EXTENSIONS {
            let path = dir.join(format!("junk.{ext}"));
            std::fs::write(&path, &junk).unwrap();
            match read(&path) {
                Err(e) => assert!(!e.to_string().trim().is_empty(), "{ext}: empty message"),
                // Some formats accept almost anything (ASCII STL/PLY/OBJ
                // with no faces): then there must be nothing to show.
                Ok(m) => assert!(m.bounds().is_none() || m.stats.triangles > 0, "{ext}"),
            }
        }
        // A PNG renamed to .fbx and to .glb.
        let png = dir.join("picture.fbx");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
        assert!(read(&png).is_err());
        let glb = dir.join("picture.glb");
        std::fs::write(&glb, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
        assert!(read(&glb).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
