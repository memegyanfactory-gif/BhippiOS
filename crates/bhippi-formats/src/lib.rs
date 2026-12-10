//! 3D file readers: every supported format becomes one [`Model`] (meshes
//! with positions, normals, UVs and indices in world space, PBR materials,
//! decoded textures, and stats). The 3D file viewer and the engine read only
//! this form, so what the viewer shows is what a game gets.

pub mod fbx;
mod gltf_reader;
pub mod hdri;
mod model;
mod obj;
mod ply;
pub mod pose;
mod stl;

use std::path::Path;

pub use model::{Bone, Clip, Material, Mesh, Model, Skin, Stats, Texture, Track};

/// File extensions the viewer opens (lower case, without the dot).
pub const EXTENSIONS: &[&str] = &["glb", "gltf", "obj", "fbx", "stl", "ply"];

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

/// Reads any supported 3D file. Never panics on bad input: a reader that
/// panics is caught and reported as an error.
pub fn read(path: &Path) -> Result<Model, ReadError> {
    let ext =
        path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let path = path.to_path_buf();
    let result = std::panic::catch_unwind(move || match ext.as_str() {
        "glb" | "gltf" => gltf_reader::read(&path),
        "obj" => obj::read(&path),
        "fbx" => fbx::read(&path),
        "stl" => stl::read(&path),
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
