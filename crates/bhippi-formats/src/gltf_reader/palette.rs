//! Plain materials that glTF-Transform joined into one, as in all files that
//! were made small for the website: each is a square in strips of pictures (of
//! colours, of roughness and metal, of glow), and all corners of a face stand
//! on one square. Here they become plain materials again: a pane lets its
//! light through, a grip keeps its relief, and nothing that makes a picture
//! smaller mixes two squares that lie side by side.

use serde_json::Value;

use super::{Doc, Set, color_source, texture_image};
use crate::model::{Material, srgb_to_linear};

/// How its materials are called.
const NAME: &str = "PaletteMaterial";
/// A square has no more pixels a side than this.
const SIDE: usize = 16;
/// What packing leaves on a strip: less of a metal than this is none, and
/// that much short of a whole one is a whole one.
const NONE: f32 = 0.1;
/// And a dark pane that is no more coloured than this is gray: large as panes
/// are, one sees it.
const DARK: f32 = 0.3;
const TINT: f32 = 0.12;

/// What a joined material says on each of its squares, from 0 to 1.
pub(super) struct Palette {
    /// The UVs that say on which square a corner stands.
    pub by: Set,
    squares: usize,
    color: Option<Vec<[f32; 4]>>,
    rough: Option<Vec<[f32; 4]>>,
    glow: Option<Vec<[f32; 4]>>,
    /// Its colours' alpha counts.
    clear: bool,
}

impl Palette {
    /// The strips of a material, and the material without them.
    pub fn of(doc: &Doc, material: &Value) -> Option<(Self, Value)> {
        if !material["name"].as_str()?.starts_with(NAME) {
            return None;
        }
        let mut rest = material.clone();
        let pbr = &material["pbrMetallicRoughness"];
        let mut by = None;
        let mut take = |of: &Value, name: &str, rest: &mut Value| {
            let source = color_source([1.0; 4], of.get(name));
            let set = (source.tex_coord, source.transform);
            let squares = squares(doc, source.texture?)?;
            // All of them go by the same UVs.
            (*by.get_or_insert(set) == set).then(|| {
                rest.as_object_mut().map(|m| m.remove(name));
                squares
            })
        };
        let color = take(pbr, "baseColorTexture", &mut rest["pbrMetallicRoughness"]);
        let rough = take(pbr, "metallicRoughnessTexture", &mut rest["pbrMetallicRoughness"]);
        let glow = take(material, "emissiveTexture", &mut rest);
        let squares = [&color, &rough, &glow].into_iter().flatten().map(Vec::len).min()?;
        let clear = matches!(material["alphaMode"].as_str(), Some("BLEND" | "MASK"));
        Some((Self { by: by?, squares, color, rough, glow, clear }, rest))
    }

    /// The faces of each square, in the order in which the squares are met.
    pub fn parts(&self, uvs: &[[f32; 2]], faces: &[u32]) -> Vec<(usize, Vec<u32>)> {
        let mut parts: Vec<(usize, Vec<u32>)> = Vec::new();
        for face in faces.as_chunks::<3>().0 {
            let u = uvs.get(face[0] as usize).map_or(0.0, |uv| uv[0].clamp(0.0, 1.0));
            let square = ((u * self.squares as f32) as usize).min(self.squares - 1);
            match parts.iter_mut().find(|(of, _)| *of == square) {
                Some((_, all)) => all.extend(face),
                None => parts.push((square, face.to_vec())),
            }
        }
        parts
    }

    /// The material of a square, from the joined one without its strips.
    pub fn plain(&self, joined: &Material, square: usize) -> Material {
        let mut one = joined.clone();
        let on = |strip: &Option<Vec<[f32; 4]>>| strip.as_ref().map(|s| s[square]);
        if let Some(mut c) = on(&self.color) {
            let [least, most] = [f32::min, f32::max].map(|f| f(f(c[0], c[1]), c[2]));
            if self.clear && most < DARK && most - least < TINT {
                let gray = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
                c[..3].fill(gray);
            }
            for k in 0..3 {
                one.base_color[k] *= srgb_to_linear(c[k]);
            }
            one.base_color[3] *= if self.clear { c[3] } else { 1.0 };
        }
        if let Some([_, rough, metal, _]) = on(&self.rough) {
            one.roughness *= rough;
            one.metallic *= match metal {
                m if m < NONE => 0.0,
                m if m > 1.0 - NONE => 1.0,
                m => m,
            };
        }
        if let Some(c) = on(&self.glow) {
            for k in 0..3 {
                one.emissive[k] *= srgb_to_linear(c[k]);
            }
        }
        one
    }
}

/// The squares of a strip, if the picture is one: what is in their middle.
fn squares(doc: &Doc, texture: usize) -> Option<Vec<[f32; 4]>> {
    let bytes = doc.image_bytes(texture_image(doc, texture)?).ok()?;
    let (width, height, rgba) = crate::picture::decode_rgba8(bytes, "").ok()?;
    let (width, side) = (width as usize, height as usize);
    if side == 0 || side > SIDE || width < side || !width.is_multiple_of(side) {
        return None;
    }
    let pixels = rgba.as_chunks::<4>().0;
    // The two pixels about the middle, or the only one.
    let middle = (side / 2).saturating_sub(1)..=side / 2;
    let one = |square: usize| {
        let mut sum = [0.0; 4];
        let mut count = 0.0;
        for y in middle.clone() {
            for x in middle.clone() {
                let p = pixels.get(y * width + square * side + x).copied().unwrap_or_default();
                sum = std::array::from_fn(|k| sum[k] + f32::from(p[k]));
                count += 255.0;
            }
        }
        sum.map(|v| v / count)
    };
    Some((0..width / side).map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::glb_scene::{Scene, SceneMaterial, SceneMesh, SceneNode, SceneTexture, write_scene};

    fn picture(name: &str, size: [u32; 2], of: impl Fn(u32) -> [u8; 4]) -> SceneTexture {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(size[0], size[1], |x, _| image::Rgba(of(x)))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        SceneTexture { name: name.into(), bytes: bytes.into_inner(), mime: "image/png" }
    }

    /// Two panes, a brass one between them, and all of it once more: in the
    /// file they are one mesh of one material with a relief, which stands
    /// there twice.
    #[test]
    fn joined_materials_are_plain_ones_again() {
        // The first pixel of a square belongs half to its neighbour, as
        // after packing.
        let strip = |name: &str, of: [[u8; 4]; 2]| {
            picture(name, [8, 4], move |x| if x % 4 == 0 { [90; 4] } else { of[x as usize / 4] })
        };
        // The UVs of the relief run over each quad, those of the strips stand
        // still.
        let mut mesh = SceneMesh::default();
        for (k, square) in [0.25, 0.75, 0.25].into_iter().enumerate() {
            let (x, first) = (k as f32 * 2.0, k as u32 * 4);
            mesh.positions.extend([[x, 0., 0.], [x + 1., 0., 0.], [x + 1., 1., 0.], [x, 1., 0.]]);
            mesh.normals.extend([[0., 0., 1.]; 4]);
            mesh.uvs.extend([[0., 1.], [1., 1.], [1., 0.], [0., 0.]]);
            mesh.uvs2.extend([[square, 0.5]; 4]);
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        }
        let (uvs, twelve) = (mesh.uvs[..8].to_vec(), mesh.indices[..12].to_vec());
        let scene = Scene {
            textures: vec![
                strip("colours", [[60, 70, 65, 71], [200, 150, 60, 255]]),
                strip("PaletteMetallicRoughness", [[0, 13, 14, 255], [0, 90, 250, 255]]),
                strip("PaletteEmissive", [[0, 0, 0, 255], [255, 0, 0, 255]]),
                picture("relief", [16, 16], |x| [120 + x as u8, 128, 255, 255]),
            ],
            materials: vec![SceneMaterial {
                name: "PaletteMaterial001".into(),
                base_color: [1.0; 4],
                metallic: 1.0,
                roughness: 1.0,
                base_color_texture: Some(0),
                metal_rough_texture: Some(1),
                emissive: [1.0; 3],
                emissive_strength: 3.0,
                emissive_texture: Some(2),
                normal_texture: Some(3),
                blend: true,
                tiled: true,
                ..SceneMaterial::default()
            }],
            nodes: vec![
                SceneNode { name: "one".into(), meshes: vec![mesh], ..SceneNode::default() },
                SceneNode {
                    name: "two".into(),
                    translation: [0.0, 3.0, 0.0],
                    like: Some(0),
                    ..SceneNode::default()
                },
            ],
            ..Scene::default()
        };
        // Which UVs each of its pictures goes by, as that program writes it.
        let bytes = write_scene(&scene).unwrap();
        let (json, data) = glb_chunks(&bytes).unwrap();
        let mut json: Value = serde_json::from_slice(&json).unwrap();
        json["materials"][0]["emissiveTexture"]["texCoord"] = 1.into();
        json["materials"][0]["normalTexture"]["texCoord"] = 0.into();
        let bytes = crate::glb::pack(&json, &data.unwrap()).unwrap();
        let path = std::env::temp_dir().join(format!("palette-{}.glb", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let mut model = read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        model.decode_textures();
        assert_eq!(model.warnings, Vec::<String>::new());

        let [pane, brass] = &model.materials[..] else { panic!("{}", model.materials.len()) };
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.003);
        // Of a dark pane only how dark it is counts, not the little colour.
        assert!(near(&pane.base_color, &[0.055, 0.055, 0.055, 0.278]), "{:?}", pane.base_color);
        assert!(near(&brass.base_color, &[0.578, 0.305, 0.045, 1.0]), "{:?}", brass.base_color);
        assert!(near(&[pane.roughness, pane.metallic], &[0.051, 0.0]), "{pane:?}");
        assert!(near(&[brass.roughness, brass.metallic], &[0.353, 1.0]), "{brass:?}");
        assert_eq!((pane.emissive, brass.emissive), ([0.0; 3], [3.0, 0.0, 0.0]));
        for one in [pane, brass] {
            let strips = [one.base_color_texture, one.metal_rough_texture, one.emissive_texture];
            assert_eq!(strips, [None; 3]);
            assert!(one.normal_texture.is_some() && !one.tiled, "its relief lies by its own UVs");
        }
        // The panes in one mesh, the brass in another, with no corner that
        // they do not need; the second node has the same two.
        let [panes, middle, again, more] = &model.meshes[..] else { panic!("{:?}", model.meshes) };
        assert_eq!([panes, middle, again, more].map(|m| m.material), [0, 1, 0, 1].map(Some));
        assert_eq!((&panes.uvs, &panes.indices), (&uvs, &twelve));
        assert_eq!((middle.positions.len(), middle.positions[0]), (4, [2.0, 0.0, 0.0]));
        assert_eq!([panes, middle].map(|m| m.like.is_some()), [false; 2]);
        assert_eq!([again, more].map(|m| m.like.map(|l| l.mesh)), [Some(0), Some(1)]);
        assert_eq!(more.positions[0], [2.0, 3.0, 0.0]);
        assert!(model.meshes.iter().all(|m| m.uvs2.is_empty()));
    }
}
