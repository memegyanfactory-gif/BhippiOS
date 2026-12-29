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
    /// How far each colour of light bleeds through, 0–1; skin is soft.
    pub soft: [f32; 3],
    /// The colour's alpha cuts it out, as with leaves and hair; seen from
    /// both sides.
    pub cut_out: bool,
    /// How far its shine runs along V, as on hair, 0–1.
    pub strands: f32,
}

/// The binary part, with its views.
#[derive(Default)]
pub(crate) struct Binary {
    pub(crate) bytes: Vec<u8>,
    pub(crate) views: Vec<serde_json::Value>,
}

impl Binary {
    /// Adds a block of data; returns its view's number.
    pub(crate) fn add(&mut self, data: &[u8], target: Option<u32>) -> usize {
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

    pub(crate) fn floats<const N: usize>(&mut self, data: &[[f32; N]]) -> usize {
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
    let most = asset.soft.iter().fold(0.0f32, |m, v| m.max(*v));
    let mut extensions = serde_json::Map::new();
    if most > 0.0 {
        extensions.insert(
            "KHR_materials_diffuse_transmission".into(),
            json!({
                "diffuseTransmissionFactor": most,
                "diffuseTransmissionColorFactor": asset.soft.map(|v| v / most),
            }),
        );
    }
    if asset.strands > 0.0 {
        // A quarter turn from U: along V.
        extensions.insert(
            "KHR_materials_anisotropy".into(),
            json!({
                "anisotropyStrength": asset.strands,
                "anisotropyRotation": std::f32::consts::FRAC_PI_2,
            }),
        );
    }
    if !extensions.is_empty() {
        root["extensionsUsed"] = extensions.keys().cloned().collect();
        material["extensions"] = extensions.into();
    }
    if asset.cut_out {
        material["alphaMode"] = json!("MASK");
        material["alphaCutoff"] = json!(0.5);
        material["doubleSided"] = json!(true);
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

    pack(&root, &bin.bytes)
}

/// A shape key as only the points it moves: index, offset, normal's offset.
#[derive(Clone, Default)]
pub struct Shape {
    pub name: String,
    pub weight: f32,
    pub moves: Vec<(u32, [f32; 3], [f32; 3])>,
}

/// One piece of a thing in several, held by the thing's skeleton.
#[derive(Clone, Default)]
pub struct Part {
    pub asset: GlbAsset,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub shapes: Vec<Shape>,
}

/// A clip: turns of bones, places of the first bone and strengths of shape
/// keys (on every piece that has them), each once per time.
#[derive(Clone, Default)]
pub struct Motion {
    pub name: String,
    pub times: Vec<f32>,
    pub turns: Vec<(usize, Vec<[f32; 4]>)>,
    pub root: Vec<[f32; 3]>,
    pub shapes: Vec<(String, Vec<f32>)>,
}

/// Several assets in one file: a node, a mesh and a material each, under
/// one named node, so that a program shows them as parts of one thing.
pub fn write_parts(name: &str, parts: &[GlbAsset]) -> Result<Vec<u8>, String> {
    let parts: Vec<Part> =
        parts.iter().map(|a| Part { asset: a.clone(), ..Part::default() }).collect();
    write_rigged(name, &parts, &[], &[])
}

/// The same on one skeleton (name, parent, head), with clips.
pub fn write_rigged(
    name: &str,
    parts: &[Part],
    bones: &[(String, Option<usize>, [f32; 3])],
    clips: &[Motion],
) -> Result<Vec<u8>, String> {
    const LISTS: [&str; 7] =
        ["accessors", "bufferViews", "meshes", "materials", "textures", "images", "nodes"];
    const ACCESSORS: usize = 0;
    const VIEWS: usize = 1;
    const NODES: usize = 6;
    if parts.is_empty() {
        return Err("there are no parts".into());
    }
    let mut root = json!({
        "asset": { "version": "2.0", "generator": "Bhippi OS" }, "scene": 0,
        "samplers": [{ "magFilter": 9729, "minFilter": 9987 }],
    });
    let mut lists: [Vec<serde_json::Value>; 7] = Default::default();
    let mut data: Vec<u8> = Vec::new();
    let mut skeleton = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let bound = !part.joints.is_empty();
        let one = write_bound(
            &part.asset,
            &Binding {
                bones: if bound { bones.to_vec() } else { Vec::new() },
                joints: part.joints.clone(),
                weights: part.weights.clone(),
                morphs: Vec::new(),
            },
        )?;
        // Our own file: a header of 12 bytes, then the text and the data.
        let size = |at: usize| {
            one[at..at + 4].iter().rev().fold(0usize, |n, b| (n << 8) | usize::from(*b))
        };
        let end = 20 + size(12);
        let mut doc: serde_json::Value =
            serde_json::from_slice(&one[20..end]).map_err(|e| e.to_string())?;
        if let Some(used) = doc.get("extensionsUsed") {
            root["extensionsUsed"] = used.clone();
        }
        let [accessors, views, _, materials, textures, images, _]: [usize; 7] =
            std::array::from_fn(|i| lists[i].len());
        let move_by = |v: &mut serde_json::Value, by: usize| {
            if let Some(n) = v.as_u64() {
                *v = json!(n as usize + by);
            }
        };
        if bound && skeleton.is_empty() {
            let mut skin = doc["skins"][0].take();
            move_by(&mut skin["inverseBindMatrices"], accessors);
            root["skins"] = json!([skin]);
            skeleton = doc["nodes"].as_array().map_or(Vec::new(), |n| n[1..].to_vec());
        }
        for (kind, list) in LISTS.iter().zip(&mut lists) {
            for mut v in doc[kind].as_array_mut().map(std::mem::take).unwrap_or_default() {
                match *kind {
                    "accessors" | "images" => move_by(&mut v["bufferView"], views),
                    "bufferViews" => move_by(&mut v["byteOffset"], data.len()),
                    "textures" => move_by(&mut v["source"], images),
                    "nodes" => {
                        // The bones come once, after every piece.
                        if v.get("mesh").is_none() {
                            continue;
                        }
                        v["mesh"] = json!(index);
                    }
                    "meshes" => {
                        let p = &mut v["primitives"][0];
                        move_by(&mut p["indices"], accessors);
                        move_by(&mut p["material"], materials);
                        for a in p["attributes"].as_object_mut().into_iter().flatten() {
                            move_by(a.1, accessors);
                        }
                    }
                    _ => {
                        let pbr = "pbrMetallicRoughness";
                        for slot in ["baseColorTexture", "metallicRoughnessTexture"] {
                            if v[pbr].get(slot).is_some() {
                                move_by(&mut v[pbr][slot]["index"], textures);
                            }
                        }
                        for slot in ["occlusionTexture", "normalTexture", "emissiveTexture"] {
                            if v.get(slot).is_some() {
                                move_by(&mut v[slot]["index"], textures);
                            }
                        }
                    }
                }
                list.push(v);
            }
        }
        data.extend_from_slice(&one[end + 8..]);
        if !part.shapes.is_empty() {
            let targets = shape_keys(part, &mut lists, &mut data)?;
            let mesh = &mut lists[2][index];
            mesh["primitives"][0]["targets"] = json!(targets);
            mesh["weights"] = part.shapes.iter().map(|s| s.weight).collect();
            let names: Vec<&str> = part.shapes.iter().map(|s| s.name.as_str()).collect();
            mesh["extras"] = json!({ "targetNames": names });
        }
    }
    let first = parts.len();
    let mut tops: Vec<usize> = (0..first).collect();
    for (i, mut node) in skeleton.into_iter().enumerate() {
        for child in node["children"].as_array_mut().into_iter().flatten() {
            *child = json!(child.as_u64().unwrap_or(1) as usize - 1 + first);
        }
        if bones[i].1.is_none() {
            tops.push(first + i);
        }
        lists[NODES].push(node);
    }
    if root.get("skins").is_some() {
        root["skins"][0]["joints"] = (first..first + bones.len()).collect();
    }
    let top = lists[NODES].len();
    lists[NODES].push(json!({ "name": name, "children": tops }));
    root["scenes"] = json!([{ "nodes": [top] }]);

    let mut animations = Vec::new();
    for clip in clips {
        let n = clip.times.len();
        let mut add = |values: &[f32], kind: &str, wide: usize| -> Result<usize, String> {
            if values.len() != n * wide || values.iter().any(|v| !v.is_finite()) {
                return Err(format!("clip `{}` has a damaged track", clip.name));
            }
            lists[VIEWS].push(json!({
                "buffer": 0, "byteOffset": data.len(), "byteLength": values.len() * 4,
            }));
            data.extend(values.iter().flat_map(|v| v.to_le_bytes()));
            let mut accessor = json!({
                "bufferView": lists[VIEWS].len() - 1, "componentType": 5126,
                "count": if kind == "SCALAR" { values.len() } else { n }, "type": kind,
            });
            if wide == 1 && kind == "SCALAR" {
                accessor["min"] = json!([values.iter().copied().fold(f32::MAX, f32::min)]);
                accessor["max"] = json!([values.iter().copied().fold(f32::MIN, f32::max)]);
            }
            lists[ACCESSORS].push(accessor);
            Ok(lists[ACCESSORS].len() - 1)
        };
        let times = add(&clip.times, "SCALAR", 1)?;
        let (mut samplers, mut channels) = (Vec::new(), Vec::new());
        let mut track = |output: usize, node: usize, path: &str| {
            channels.push(json!({
                "sampler": samplers.len(), "target": { "node": node, "path": path },
            }));
            samplers.push(json!({ "input": times, "output": output, "interpolation": "LINEAR" }));
        };
        for (bone, turns) in clip.turns.iter().filter(|t| t.0 < bones.len()) {
            let mut turns = turns.clone();
            // The short way round between keys.
            for i in 1..turns.len() {
                let with: f32 = (0..4).map(|k| turns[i][k] * turns[i - 1][k]).sum();
                if with < 0.0 {
                    turns[i] = turns[i].map(|v| -v);
                }
            }
            track(add(turns.as_flattened(), "VEC4", 4)?, first + bone, "rotation");
        }
        if !clip.root.is_empty() && !bones.is_empty() {
            track(add(clip.root.as_flattened(), "VEC3", 3)?, first, "translation");
        }
        for (i, part) in parts.iter().enumerate() {
            let own: Vec<_> = part
                .shapes
                .iter()
                .map(|s| clip.shapes.iter().find(|k| k.0 == s.name).map(|k| &k.1))
                .collect();
            if own.iter().all(Option::is_none) {
                continue;
            }
            // A key the clip leaves alone keeps its rest strength.
            let values: Vec<f32> = (0..n)
                .flat_map(|t| {
                    let at = own.iter().zip(&part.shapes);
                    at.map(move |(o, s)| o.map_or(s.weight, |v| v.get(t).copied().unwrap_or(0.0)))
                })
                .collect();
            track(add(&values, "SCALAR", own.len())?, i, "weights");
        }
        animations.push(json!({
            "name": clip.name, "samplers": samplers, "channels": channels,
        }));
    }
    if !animations.is_empty() {
        root["animations"] = json!(animations);
    }
    for (kind, list) in LISTS.iter().zip(lists).filter(|(_, l)| !l.is_empty()) {
        root[*kind] = json!(list);
    }
    root["buffers"] = json!([{ "byteLength": data.len() }]);
    pack(&root, &data)
}

/// Writes a part's shape keys sparsely; answers the mesh's `targets`.
fn shape_keys(
    part: &Part,
    lists: &mut [Vec<serde_json::Value>; 7],
    data: &mut Vec<u8>,
) -> Result<Vec<serde_json::Value>, String> {
    let n = part.asset.positions.len();
    let [accessors, views, ..] = lists;
    let mut targets = Vec::new();
    for shape in &part.shapes {
        let moves = &shape.moves;
        let rising = moves.windows(2).all(|w| w[0].0 < w[1].0);
        let fits = moves.last().is_some_and(|m| (m.0 as usize) < n);
        if !rising || !fits || !shape.weight.is_finite() {
            return Err(format!("shape key `{}` does not fit its mesh", shape.name));
        }
        let mut view = |bytes: Vec<u8>| {
            views.push(json!({
                "buffer": 0, "byteOffset": data.len(), "byteLength": bytes.len(),
            }));
            data.extend(bytes);
            views.len() - 1
        };
        let ids = view(moves.iter().flat_map(|m| m.0.to_le_bytes()).collect());
        let mut target = json!({});
        let normals = moves.iter().any(|m| m.2 != [0.0; 3]);
        for (what, on) in [("POSITION", true), ("NORMAL", normals)] {
            if !on {
                continue;
            }
            let of = |m: &(u32, [f32; 3], [f32; 3])| if what == "POSITION" { m.1 } else { m.2 };
            if moves.iter().flat_map(of).any(|v| !v.is_finite()) {
                return Err(format!("shape key `{}` is damaged", shape.name));
            }
            let bytes = moves.iter().flat_map(of).flat_map(f32::to_le_bytes).collect();
            let values = view(bytes);
            let (mut lo, mut hi) = ([0.0f32; 3], [0.0f32; 3]);
            for m in moves {
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(of(m)[k]), hi[k].max(of(m)[k]));
                }
            }
            accessors.push(json!({
                "componentType": 5126, "count": n, "type": "VEC3", "min": lo, "max": hi,
                "sparse": {
                    "count": moves.len(),
                    "indices": { "bufferView": ids, "componentType": 5125 },
                    "values": { "bufferView": values },
                },
            }));
            target[what] = json!(accessors.len() - 1);
        }
        targets.push(target);
    }
    Ok(targets)
}

/// The two halves as one `.glb`.
pub(crate) fn pack(root: &serde_json::Value, data: &[u8]) -> Result<Vec<u8>, String> {
    let mut text = root.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = 12 + 8 + text.len() + 8 + data.len();
    let size = |n: usize| u32::try_from(n).map_err(|_| "the asset is over 4 GB".to_string());
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size(total)?.to_le_bytes());
    out.extend(size(text.len())?.to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend(size(data.len())?.to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(data);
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
            ..Default::default()
        }
    }

    #[test]
    fn soft_light_and_cut_outs_read_back() {
        let plain = square();
        let soft = GlbAsset { soft: [0.45, 0.17, 0.1], cut_out: true, strands: 0.8, ..square() };
        for (asset, name) in [(plain, "plain"), (soft, "soft")] {
            let file = format!("bhippi-glb-{name}-{}.glb", std::process::id());
            let path = std::env::temp_dir().join(file);
            std::fs::write(&path, write(&asset).unwrap()).unwrap();
            let model = crate::read(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            assert!(model.warnings.is_empty(), "{:?}", model.warnings);
            let m = &model.materials[0];
            for k in 0..3 {
                assert!((m.soft[k] - asset.soft[k]).abs() < 1e-4, "{name}: {:?}", m.soft);
            }
            assert_eq!(m.cutoff > 0.0, asset.cut_out, "{name}");
            assert!((m.strands - asset.strands).abs() < 1e-4, "{name}: {}", m.strands);
        }
    }

    #[test]
    fn a_rigged_glb_keeps_its_bones_shape_keys_and_clip() {
        let shape = Shape {
            name: "lift".into(),
            weight: 0.25,
            moves: vec![(2, [0., 0.5, 0.], [0., 0., 0.])],
        };
        let part = Part {
            asset: square(),
            joints: vec![[0, 1, 0, 0]; 4],
            weights: vec![[0.25, 0.75, 0., 0.]; 4],
            shapes: vec![shape],
        };
        let bones = [("hip".into(), None, [0., 1., 0.]), ("knee".into(), Some(0), [0., 0.5, 0.])];
        let turn = std::f32::consts::FRAC_1_SQRT_2;
        let clip = Motion {
            name: "bend".into(),
            times: vec![0., 1.],
            turns: vec![(1, vec![[0., 0., 0., 1.], [turn, 0., 0., turn]])],
            root: vec![[0., 1., 0.], [0., 1.2, 0.]],
            shapes: vec![("lift".into(), vec![0., 1.])],
        };
        let bytes = write_rigged("leg", &[part.clone(), part], &bones, &[clip]).unwrap();
        let path = std::env::temp_dir().join(format!("bhippi-rig-{}.glb", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let model = crate::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);
        assert_eq!(model.meshes.len(), 2);
        let names: Vec<_> = model.bones.iter().filter(|b| b.joint).map(|b| &b.name).collect();
        assert_eq!(names, ["hip", "knee"]);
        for mesh in &model.meshes {
            let skin = mesh.skin.as_ref().unwrap();
            assert!(skin.skinned);
            // The strongest bone is read first.
            assert_eq!(
                (skin.joints[0][..2].to_vec(), skin.weights[0]),
                (vec![1, 0], [0.75, 0.25, 0., 0.])
            );
            let lift = &mesh.morphs[0].shapes[0];
            let moved = lift.indices.iter().zip(&lift.positions).filter(|(_, p)| p[1] != 0.);
            assert_eq!(moved.collect::<Vec<_>>(), [(&2, &[0., 0.5, 0.])]);
        }
        assert!(model.morph_channels.iter().all(|c| c.name == "lift" && c.weight == 0.25));
        let clip = &model.clips[0];
        assert_eq!((clip.name.as_str(), clip.duration), ("bend", 1.));
        assert!(clip.weights.iter().all(|w| w.weights == [0., 1.]) && !clip.weights.is_empty());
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
