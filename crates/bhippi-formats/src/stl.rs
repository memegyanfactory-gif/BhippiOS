//! STL, ASCII and binary (geometry only).

use std::path::Path;

use crate::ReadError;
use crate::model::{Mesh, Model};

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let mut file = std::fs::File::open(path).map_err(|e| ReadError(e.to_string()))?;
    let stl =
        stl_io::read_stl(&mut file).map_err(|e| ReadError(format!("Not a valid STL file: {e}")))?;
    let positions = stl.vertices.iter().map(|v| [v[0], v[1], v[2]]).collect();
    let indices = stl.faces.iter().flat_map(|f| f.vertices.iter().map(|&i| i as u32)).collect();
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Model {
        meshes: vec![Mesh { name, positions, indices, ..Default::default() }],
        ..Default::default()
    })
}
