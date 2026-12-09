//! PLY, ASCII and binary: vertices (with normals and UVs when present) and
//! polygon faces (fanned into triangles). A file with no faces is a point
//! cloud, which the viewer does not draw yet.

use std::path::Path;

use ply_rs_bw::parser::Parser;
use ply_rs_bw::ply::{DefaultElement, Property};

use crate::ReadError;
use crate::model::{Mesh, Model};

fn scalar(p: &Property) -> Option<f32> {
    Some(match *p {
        Property::Char(v) => f32::from(v),
        Property::UChar(v) => f32::from(v),
        Property::Short(v) => f32::from(v),
        Property::UShort(v) => f32::from(v),
        Property::Int(v) => v as f32,
        Property::UInt(v) => v as f32,
        Property::Float(v) => v,
        Property::Double(v) => v as f32,
        _ => return None,
    })
}

fn list(p: &Property) -> Option<Vec<u32>> {
    Some(match p {
        Property::ListChar(v) => v.iter().map(|&x| x as u32).collect(),
        Property::ListUChar(v) => v.iter().map(|&x| u32::from(x)).collect(),
        Property::ListShort(v) => v.iter().map(|&x| x as u32).collect(),
        Property::ListUShort(v) => v.iter().map(|&x| u32::from(x)).collect(),
        Property::ListInt(v) => v.iter().map(|&x| x as u32).collect(),
        Property::ListUInt(v) => v.clone(),
        _ => return None,
    })
}

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let mut file =
        std::io::BufReader::new(std::fs::File::open(path).map_err(|e| ReadError(e.to_string()))?);
    let ply = Parser::<DefaultElement>::new()
        .read_ply(&mut file)
        .map_err(|e| ReadError(format!("Not a valid PLY file: {e}")))?;
    let vertices = ply.payload.get("vertex").map(Vec::as_slice).unwrap_or_default();
    let get =
        |e: &DefaultElement, names: &[&str]| names.iter().find_map(|n| e.get(*n).and_then(scalar));
    let mut mesh = Mesh {
        name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        ..Default::default()
    };
    let has_normals = vertices.first().is_some_and(|v| v.contains_key("nx"));
    let has_uvs = vertices.first().is_some_and(|v| v.contains_key("u") || v.contains_key("s"));
    for v in vertices {
        mesh.positions.push([
            get(v, &["x"]).unwrap_or(0.0),
            get(v, &["y"]).unwrap_or(0.0),
            get(v, &["z"]).unwrap_or(0.0),
        ]);
        if has_normals {
            mesh.normals.push([
                get(v, &["nx"]).unwrap_or(0.0),
                get(v, &["ny"]).unwrap_or(1.0),
                get(v, &["nz"]).unwrap_or(0.0),
            ]);
        }
        if has_uvs {
            mesh.uvs.push([
                get(v, &["u", "s"]).unwrap_or(0.0),
                1.0 - get(v, &["v", "t"]).unwrap_or(0.0),
            ]);
        }
    }
    let faces = ply.payload.get("face").map(Vec::as_slice).unwrap_or_default();
    for f in faces {
        let Some(ix) =
            ["vertex_indices", "vertex_index"].iter().find_map(|n| f.get(*n).and_then(list))
        else {
            continue;
        };
        for k in 1..ix.len().saturating_sub(1) {
            mesh.indices.extend_from_slice(&[ix[0], ix[k], ix[k + 1]]);
        }
    }
    let mut out = Model::default();
    if mesh.indices.is_empty() && !mesh.positions.is_empty() {
        out.warnings.push(format!(
            "This PLY file is a point cloud ({} points); point clouds are shown in a later version.",
            mesh.positions.len()
        ));
    }
    out.meshes.push(mesh);
    Ok(out)
}
