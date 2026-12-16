//! Wavefront OBJ with its MTL materials and their diffuse textures.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use crate::ReadError;
use crate::model::{Material, Mesh, Model, TextureSource, srgb_to_linear};

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let options = tobj::LoadOptions { triangulate: true, single_index: true, ..Default::default() };
    let dir = path.parent().unwrap_or(Path::new("."));
    let file = std::fs::File::open(path).map_err(|e| ReadError(e.to_string()))?;
    let mut lines = BufReader::new(Faces { file: BufReader::new(file), line: Vec::new(), at: 0 });
    let (models, materials) =
        tobj::load_obj_buf(&mut lines, &options, |name| tobj::load_mtl(dir.join(name)))
            .map_err(|e| ReadError(format!("Not a valid OBJ file: {e}")))?;
    let mut out = Model::default();
    match materials {
        Ok(materials) => {
            for m in materials {
                let base_color_texture = m.diffuse_texture.as_ref().and_then(|name| {
                    let file = dir.join(name.trim());
                    if file.is_file() {
                        // Decoded later, several at a time.
                        Some(out.pending_texture(TextureSource::Files(vec![file]), name.trim()))
                    } else {
                        out.warnings.push(format!("texture not found: {name}"));
                        None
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
                    ..Material::default()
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
            morphs: Vec::new(),
        });
    }
    Ok(out)
}

/// The file without what the parser trips over or turns into false faces,
/// all of it found in files Blender writes: loose points and lines (they
/// became triangles without area), colours on only some of the vertices, and
/// `usemtl` without a name.
struct Faces<R> {
    file: R,
    line: Vec<u8>,
    at: usize,
}

impl<R: BufRead> Read for Faces<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.at >= self.line.len() {
            self.at = 0;
            self.line.clear();
            if self.file.read_until(b'\n', &mut self.line)? == 0 {
                return Ok(0);
            }
            let mut words = self.line.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty());
            match words.next() {
                Some(b"l" | b"p") => self.line.clear(),
                Some(b"usemtl") if words.next().is_none() => {
                    self.line = b"usemtl (none)\n".to_vec();
                }
                // Six numbers: a place and a colour.
                Some(b"v") if words.clone().count() >= 6 => {
                    let place: Vec<_> = words.take(3).collect();
                    self.line = [b"v ", place.join(&b' ').as_slice(), b"\n"].concat();
                }
                _ => {}
            }
        }
        let n = out.len().min(self.line.len() - self.at);
        out[..n].copy_from_slice(&self.line[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// sRGB colour (0–1) to linear, for formats that store colours in sRGB.
#[allow(dead_code)]
pub(crate) fn linear(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(srgb_to_linear)
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_blender_writes_beside_the_faces_does_no_harm() {
        let dir = std::env::temp_dir().join(format!("bhippi-obj-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("loose.obj");
        let text = "o A\nv 0 0 0 1 0 0\nv 1 0 0 1 0 0\nv 1 1 0 1 0 0\n\
                    o B\nv 0 0 1\nv 1 0 1\nv 1 1 1\nusemtl \nf 1 2 3\nf 4 5 6\nl 1 2\np 3\n";
        std::fs::write(&path, text).unwrap();
        let model = crate::read(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(model.stats.triangles, 2);
        assert_eq!(model.bounds(), Some(([0.0; 3], [1.0; 3])));
    }
}
