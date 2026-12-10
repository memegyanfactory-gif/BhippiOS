//! Wavefront OBJ with its MTL materials and their diffuse textures.

use std::path::Path;

use crate::ReadError;
use crate::model::{Material, Mesh, Model, Texture, srgb_to_linear};

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let options = tobj::LoadOptions { triangulate: true, single_index: true, ..Default::default() };
    let (models, materials) = tobj::load_obj(path, &options)
        .map_err(|e| ReadError(format!("Not a valid OBJ file: {e}")))?;
    let mut out = Model::default();
    let dir = path.parent().unwrap_or(Path::new("."));
    match materials {
        Ok(materials) => {
            for m in materials {
                let base_color_texture = m.diffuse_texture.as_ref().and_then(|name| {
                    let file = dir.join(name.trim());
                    match load_texture(&file) {
                        Some(t) => {
                            out.textures.push(t);
                            Some(out.textures.len() - 1)
                        }
                        None => {
                            out.warnings.push(format!("texture not found or unreadable: {name}"));
                            None
                        }
                    }
                });
                let d = m.diffuse.unwrap_or([0.8, 0.8, 0.8]);
                out.materials.push(Material {
                    name: m.name.clone(),
                    base_color: [d[0], d[1], d[2], m.dissolve.unwrap_or(1.0)],
                    base_color_texture,
                    metallic: 0.0,
                    roughness: m
                        .shininess
                        .map_or(0.6, |s| (1.0 - (s / 1000.0).clamp(0.0, 1.0)).max(0.05)),
                    emissive: [0.0; 3],
                });
            }
        }
        Err(e) => out.warnings.push(format!("materials (.mtl) not loaded: {e}")),
    }
    for m in models {
        let mesh = m.mesh;
        let positions =
            mesh.positions.as_chunks::<3>().0.iter().map(|p| [p[0], p[1], p[2]]).collect();
        let normals = mesh.normals.as_chunks::<3>().0.iter().map(|n| [n[0], n[1], n[2]]).collect();
        // OBJ's V runs up; images' rows run down.
        let uvs = mesh.texcoords.as_chunks::<2>().0.iter().map(|t| [t[0], 1.0 - t[1]]).collect();
        out.meshes.push(Mesh {
            name: m.name,
            positions,
            normals,
            uvs,
            indices: mesh.indices,
            material: mesh.material_id,
            skin: None,
        });
    }
    Ok(out)
}

/// Decodes an image file to RGBA 8-bit.
pub(crate) fn load_texture(file: &Path) -> Option<Texture> {
    let image = image::open(file).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some(Texture { width, height, rgba: image.into_raw() })
}

/// sRGB colour (0–1) to linear, for formats that store colours in sRGB.
#[allow(dead_code)]
pub(crate) fn linear(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(srgb_to_linear)
}
