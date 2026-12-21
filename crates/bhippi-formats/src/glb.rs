//! A glTF 2.0 binary (`.glb`) writer for the assets Bhippi makes (engine
//! plan G3.14): one mesh with one metallic-roughness material, its maps
//! inside the file, so an asset is a single file any glTF program opens.

use serde_json::json;

/// The maps of a material, each a PNG file's bytes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlbMaps {
    pub base_color: Vec<u8>,
    /// Red occlusion, green roughness, blue metallic.
    pub orm: Vec<u8>,
    /// Tangent space, green up (glTF's).
    pub normal: Vec<u8>,
    /// Left out when nothing glows.
    pub emissive: Option<Vec<u8>>,
    /// The base colour's alpha lets light through.
    pub transparent: bool,
}

/// One mesh, Y up, metres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlbAsset {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    /// One per position.
    pub normals: Vec<[f32; 3]>,
    /// One per position, or none.
    pub uvs: Vec<[f32; 2]>,
    /// Triangles.
    pub indices: Vec<u32>,
    /// Without maps the mesh is plain grey.
    pub maps: Option<GlbMaps>,
}

/// The binary part, with its views.
#[derive(Default)]
struct Binary {
    bytes: Vec<u8>,
    views: Vec<serde_json::Value>,
}

impl Binary {
    /// Adds a block of data; returns its view's number.
    fn add(&mut self, data: &[u8], target: Option<u32>) -> usize {
        let mut view = json!({
            "buffer": 0, "byteOffset": self.bytes.len(), "byteLength": data.len(),
        });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        self.bytes.extend_from_slice(data);
        // Every block starts on four bytes.
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.views.push(view);
        self.views.len() - 1
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]]) -> usize {
        let bytes: Vec<u8> = data.as_flattened().iter().flat_map(|v| v.to_le_bytes()).collect();
        self.add(&bytes, Some(34_962))
    }
}

/// The asset as a `.glb` file. The same asset always gives the same bytes.
#[derive(Default)]
pub struct Binding {
    pub bones: Vec<(String, Option<usize>, [f32; 3])>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// Shape keys as morph targets: name, default weight and one offset
    /// per vertex (written whether or not there are bones).
    pub morphs: Vec<(String, f32, Vec<[f32; 3]>)>,
}
pub fn write(asset: &GlbAsset) -> Result<Vec<u8>, String> {
    write_bound(asset, &Binding::default())
}
pub fn write_bound(asset: &GlbAsset, skin: &Binding) -> Result<Vec<u8>, String> {
    let n = asset.positions.len();
    if n == 0 || asset.indices.is_empty() {
        return Err("the mesh has no faces".into());
    }
    if asset.normals.len() != n || !(asset.uvs.is_empty() || asset.uvs.len() == n) {
        return Err("normals and UVs must match the positions".into());
    }
    if !asset.indices.len().is_multiple_of(3) || asset.indices.iter().any(|i| *i as usize >= n) {
        return Err("a triangle names a vertex the mesh does not have".into());
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &asset.positions {
        for k in 0..3 {
            if !p[k].is_finite() {
                return Err("a position is not a number".into());
            }
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let mut bin = Binary::default();
    let mut accessors = vec![json!({
        "bufferView": bin.floats(&asset.positions), "componentType": 5126, "count": n,
        "type": "VEC3", "min": lo, "max": hi,
    })];
    let mut attributes = json!({ "POSITION": 0, "NORMAL": 1 });
    accessors.push(json!({
        "bufferView": bin.floats(&asset.normals), "componentType": 5126, "count": n, "type": "VEC3",
    }));
    if !asset.uvs.is_empty() {
        attributes["TEXCOORD_0"] = json!(accessors.len());
        accessors.push(json!({
            "bufferView": bin.floats(&asset.uvs), "componentType": 5126, "count": n, "type": "VEC2",
        }));
    }
    let indices: Vec<u8> = asset.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
    let index_accessor = accessors.len();
    accessors.push(json!({
        "bufferView": bin.add(&indices, Some(34_963)), "componentType": 5125,
        "count": asset.indices.len(), "type": "SCALAR",
    }));

    let mut root = json!({
        "asset": { "version": "2.0", "generator": "Bhippi OS" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "name": asset.name, "mesh": 0 }],
    });
    if !skin.joints.is_empty() || !skin.weights.is_empty() {
        if skin.joints.len() != n
            || skin.weights.len() != n
            || skin.joints.iter().flatten().any(|&j| j as usize >= skin.bones.len())
            || skin.weights.iter().any(|w| {
                w.iter().any(|x| !x.is_finite() || *x < 0.)
                    || (w.iter().sum::<f32>() - 1.).abs() > 1e-5
            })
        {
            return Err("Invalid vertex binding".into());
        }
        let mut nodes = vec![json!({"mesh":0,"skin":0,"name":asset.name})];
        let mut roots = vec![0];
        let mut children = vec![Vec::new(); skin.bones.len()];
        let mut matrices = vec![];
        for (i, (name, parent, head)) in skin.bones.iter().enumerate() {
            if !head.iter().all(|x| x.is_finite()) {
                return Err("Invalid joint".into());
            }
            let mut offset = *head;
            if let Some(p) = *parent {
                if p >= i {
                    return Err("Invalid joint parent".into());
                }
                children[p].push(i + 1);
                offset = std::array::from_fn(|k| head[k] - skin.bones[p].2[k]);
            } else {
                roots.push(i + 1);
            }
            nodes.push(json!({"name":name,"translation":offset}));
            let [x, y, z] = *head;
            for value in [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., -x, -y, -z, 1.] {
                matrices.extend(value.to_le_bytes());
            }
        }
        for (i, list) in children.iter().enumerate() {
            if !list.is_empty() {
                nodes[i + 1]["children"] = json!(list);
            }
        }
        root["nodes"] = json!(nodes);
        root["scenes"][0]["nodes"] = json!(roots);
        root["skins"] = json!([{"joints":(1..=skin.bones.len()).collect::<Vec<_>>(),"inverseBindMatrices":accessors.len()}]);
        accessors.push(json!({"bufferView":bin.add(&matrices,None),"componentType":5126,"type":"MAT4","count":skin.bones.len()}));
        let bytes: Vec<_> = skin.joints.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        attributes["JOINTS_0"] = json!(accessors.len());
        accessors.push(json!({"bufferView":bin.add(&bytes,Some(34962)),"componentType":5123,"type":"VEC4","count":n}));
        attributes["WEIGHTS_0"] = json!(accessors.len());
        accessors.push(json!({"bufferView":bin.floats(&skin.weights),"componentType":5126,"type":"VEC4","count":n}));
    }
    let mut material = json!({
        "name": asset.name,
        "pbrMetallicRoughness": {
            "baseColorFactor": [0.6, 0.6, 0.6, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.7,
        },
    });
    if let Some(maps) = asset.maps.as_ref().filter(|_| !asset.uvs.is_empty()) {
        let mut images = Vec::new();
        let mut image = |bin: &mut Binary, png: &[u8], what: &str| {
            images.push(json!({
                "name": format!("{}_{what}", asset.name), "mimeType": "image/png",
                "bufferView": bin.add(png, None),
            }));
            json!({ "index": images.len() - 1 })
        };
        let base = image(&mut bin, &maps.base_color, "baseColor");
        let orm = image(&mut bin, &maps.orm, "occlusionRoughnessMetallic");
        material["pbrMetallicRoughness"] =
            json!({ "baseColorTexture": base, "metallicRoughnessTexture": orm });
        material["occlusionTexture"] = orm;
        material["normalTexture"] = image(&mut bin, &maps.normal, "normal");
        if let Some(glow) = &maps.emissive {
            material["emissiveTexture"] = image(&mut bin, glow, "emissive");
            material["emissiveFactor"] = json!([1.0, 1.0, 1.0]);
        }
        if maps.transparent {
            material["alphaMode"] = json!("BLEND");
        }
        root["textures"] =
            (0..images.len()).map(|i| json!({ "source": i, "sampler": 0 })).collect();
        root["samplers"] = json!([{ "magFilter": 9729, "minFilter": 9987 }]);
        root["images"] = json!(images);
    }
    root["materials"] = json!([material]);
    root["meshes"] = json!([{ "name": asset.name, "primitives": [{
        "attributes": attributes, "indices": index_accessor, "material": 0,
    }] }]);
    if !skin.morphs.is_empty() {
        let mut targets = Vec::new();
        for (_, weight, offsets) in &skin.morphs {
            if offsets.len() != n
                || !weight.is_finite()
                || offsets.iter().flatten().any(|x| !x.is_finite())
            {
                return Err("Invalid shape key".into());
            }
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in offsets {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            targets.push(json!({ "POSITION": accessors.len() }));
            accessors.push(json!({
                "bufferView": bin.floats(offsets), "componentType": 5126, "count": n,
                "type": "VEC3", "min": lo, "max": hi,
            }));
        }
        root["meshes"][0]["primitives"][0]["targets"] = json!(targets);
        root["meshes"][0]["weights"] = json!(skin.morphs.iter().map(|m| m.1).collect::<Vec<_>>());
        root["meshes"][0]["extras"] =
            json!({ "targetNames": skin.morphs.iter().map(|m| m.0.clone()).collect::<Vec<_>>() });
    }
    root["accessors"] = json!(accessors);
    root["bufferViews"] = json!(bin.views);
    root["buffers"] = json!([{ "byteLength": bin.bytes.len() }]);

    let mut text = root.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = 12 + 8 + text.len() + 8 + bin.bytes.len();
    let size = |n: usize| u32::try_from(n).map_err(|_| "the asset is over 4 GB".to_string());
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size(total)?.to_le_bytes());
    out.extend(size(text.len())?.to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend(size(bin.bytes.len())?.to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin.bytes);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(rgba: [u8; 4]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba(rgba))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn square() -> GlbAsset {
        GlbAsset {
            name: "square".into(),
            positions: vec![[0., 0., 0.], [1., 0., 0.], [1., 0., -2.], [0., 0., -2.]],
            normals: vec![[0., 1., 0.]; 4],
            uvs: vec![[0., 1.], [1., 1.], [1., 0.], [0., 0.]],
            indices: vec![0, 1, 2, 0, 2, 3],
            maps: Some(GlbMaps {
                base_color: png([200, 100, 50, 255]),
                orm: png([255, 128, 0, 255]),
                normal: png([128, 128, 255, 255]),
                emissive: Some(png([0, 10, 0, 255])),
                transparent: false,
            }),
        }
    }

    #[test]
    fn a_written_glb_reads_back_the_same() {
        let asset = square();
        let path = std::env::temp_dir().join(format!("bhippi-glb-{}.glb", std::process::id()));
        std::fs::write(&path, write(&asset).unwrap()).unwrap();
        let model = crate::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);
        let m = &model.meshes[0];
        assert_eq!((&m.positions, &m.normals), (&asset.positions, &asset.normals));
        assert_eq!((&m.uvs, &m.indices), (&asset.uvs, &asset.indices));
        let t = &model.textures[model.materials[0].base_color_texture.unwrap()];
        assert_eq!((t.width, &t.rgba[..4]), (2, &[200, 100, 50, 255][..]));
        // Every other map too; occlusion and roughness are one picture.
        let mat = &model.materials[0];
        let first = |slot: Option<usize>| model.textures[slot.unwrap()].rgba[..3].to_vec();
        assert_eq!(mat.metal_rough_texture, mat.occlusion_texture);
        assert_eq!(first(mat.metal_rough_texture), [255, 128, 0]);
        assert_eq!(first(mat.normal_texture), [128, 128, 255]);
        assert_eq!(first(mat.emissive_texture), [0, 10, 0]);
        assert_eq!((mat.metallic, mat.roughness, mat.emissive), (1.0, 1.0, [1.0; 3]));
    }

    #[test]
    fn meshes_that_do_not_hold_together_are_refused() {
        let mut a = square();
        a.indices[0] = 9;
        assert!(write(&a).is_err());
        assert!(write(&GlbAsset { normals: vec![], ..square() }).is_err());
        assert!(write(&GlbAsset::default()).is_err());
        let mut nan = square();
        nan.positions[0][1] = f32::NAN;
        assert!(write(&nan).is_err());
    }
}
