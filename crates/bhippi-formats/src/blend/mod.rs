//! Blender (`.blend`) reader, our own code (engine plan §9.3, task G3.18).
//!
//! [`file`] reads the container of any version from 2.5 to 5.x (plain, gzip
//! or zstd) by the structure catalogue every file carries. On top of it,
//! `scene` makes the model: the objects the active view layer shows, placed
//! through parents, bones and collection instances; meshes from attribute
//! storage, custom data or the old arrays; materials; armatures, skins and
//! shape keys; actions, old and layered.
//!
//! A file holds what Blender computes from, not what it shows. What is not
//! computed here (modifiers, constraints, drivers, particles, shapes that are
//! not meshes, shader node mixes) is named in the model's warnings, which
//! start with "not reproduced".

mod action;
pub mod file;
mod material;
mod mesh;
mod scene;
#[cfg(test)]
mod tests;

use std::path::Path;

use crate::{Model, ReadError};

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let bytes = std::fs::read(path).map_err(|e| ReadError(e.to_string()))?;
    read_bytes(bytes, path.parent().unwrap_or(Path::new("")))
}

/// `folder`: where the file lies, for images named relative to it.
pub fn read_bytes(bytes: Vec<u8>, folder: &Path) -> Result<Model, ReadError> {
    Ok(scene::read(&file::BlendFile::open(bytes)?, folder))
}
