//! glTF 2.0 (`.gltf` with its buffers and images, and binary `.glb`).

use std::path::Path;

use crate::ReadError;
use crate::model::{self, Material, Mesh, Model, Texture};

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let (doc, buffers, images) =
        gltf::import(path).map_err(|e| ReadError(format!("Not a valid glTF file: {e}")))?;
    let mut out = Model { textures: images.iter().map(texture).collect(), ..Model::default() };
    for m in doc.materials() {
        let pbr = m.pbr_metallic_roughness();
        out.materials.push(Material {
            name: m.name().unwrap_or("").to_string(),
            base_color: pbr.base_color_factor(),
            base_color_texture: pbr.base_color_texture().map(|t| t.texture().source().index()),
            metallic: pbr.metallic_factor(),
            roughness: pbr.roughness_factor(),
            emissive: m.emissive_factor(),
        });
    }
    let scene = doc.default_scene().or_else(|| doc.scenes().next());
    match scene {
        Some(scene) => {
            for node in scene.nodes() {
                visit(&node, model::IDENTITY, &buffers, &mut out);
            }
        }
        None => {
            // No scene: show every mesh untransformed.
            for mesh in doc.meshes() {
                add_mesh(&mesh, model::IDENTITY, &buffers, &mut out);
            }
        }
    }
    out.bones = doc.skins().map(|s| s.joints().count()).sum();
    out.clips = doc
        .animations()
        .enumerate()
        .map(|(i, a)| a.name().map_or_else(|| format!("Animation {}", i + 1), str::to_string))
        .collect();
    Ok(out)
}

fn visit(
    node: &gltf::Node,
    parent: [[f32; 4]; 4],
    buffers: &[gltf::buffer::Data],
    out: &mut Model,
) {
    let world = model::mul(&parent, &node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        add_mesh(&mesh, world, buffers, out);
    }
    for child in node.children() {
        visit(&child, world, buffers, out);
    }
}

fn add_mesh(
    mesh: &gltf::Mesh,
    world: [[f32; 4]; 4],
    buffers: &[gltf::buffer::Data],
    out: &mut Model,
) {
    for (i, prim) in mesh.primitives().enumerate() {
        if prim.mode() != gltf::mesh::Mode::Triangles {
            out.warnings.push(format!(
                "{}: a {:?} primitive was skipped (only triangles are shown)",
                mesh.name().unwrap_or("mesh"),
                prim.mode()
            ));
            continue;
        }
        let reader = prim.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
        let Some(positions) = reader.read_positions() else { continue };
        let positions: Vec<[f32; 3]> =
            positions.map(|p| model::transform_point(&world, p)).collect();
        let normals: Vec<[f32; 3]> = reader
            .read_normals()
            .map(|n| n.map(|n| model::transform_dir(&world, n)).collect())
            .unwrap_or_default();
        let uvs: Vec<[f32; 2]> =
            reader.read_tex_coords(0).map(|t| t.into_f32().collect()).unwrap_or_default();
        let indices: Vec<u32> = match reader.read_indices() {
            Some(ix) => ix.into_u32().collect(),
            None => (0..positions.len() as u32).collect(),
        };
        // A mirrored transform flips the winding.
        let mut indices = indices;
        if determinant(&world) < 0.0 {
            for t in indices.as_chunks_mut::<3>().0.iter_mut() {
                t.swap(1, 2);
            }
        }
        out.meshes.push(Mesh {
            name: match mesh.name() {
                Some(n) if i == 0 => n.to_string(),
                Some(n) => format!("{n}.{i}"),
                None => format!("Mesh {}", out.meshes.len() + 1),
            },
            positions,
            normals,
            uvs,
            indices,
            material: prim.material().index(),
        });
    }
}

fn determinant(m: &[[f32; 4]; 4]) -> f32 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}

fn texture(image: &gltf::image::Data) -> Texture {
    use gltf::image::Format;
    let px = (image.width * image.height) as usize;
    let rgba = match image.format {
        Format::R8G8B8A8 => image.pixels.clone(),
        Format::R8G8B8 => {
            image.pixels.as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect()
        }
        Format::R8G8 => {
            image.pixels.as_chunks::<2>().0.iter().flat_map(|c| [c[0], c[0], c[0], c[1]]).collect()
        }
        Format::R8 => image.pixels.iter().flat_map(|&c| [c, c, c, 255]).collect(),
        // 16-bit and float images: take the high byte of each channel.
        Format::R16G16B16A16 => image.pixels.as_chunks::<2>().0.iter().map(|c| c[1]).collect(),
        Format::R16G16B16 => {
            image.pixels.as_chunks::<6>().0.iter().flat_map(|c| [c[1], c[3], c[5], 255]).collect()
        }
        _ => vec![200; px * 4],
    };
    let rgba = if rgba.len() == px * 4 { rgba } else { vec![200; px * 4] };
    Texture { width: image.width, height: image.height, rgba }
}
