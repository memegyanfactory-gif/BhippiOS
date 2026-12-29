//! A glTF 2.0 binary (`.glb`) writer for things of many pieces, such as
//! vehicles (engine plan G3.48): named nodes with their own places, a mesh of
//! several materials on each, and one list of pictures that materials share.
//! What a file of this kind keeps to is in `docs/vehicles/CONTRACT.md`.

use serde_json::{Map, Value, json};

use crate::glb::{Binary, pack};

/// A picture that any material may name by its place in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneTexture {
    pub name: String,
    /// The file's bytes.
    pub bytes: Vec<u8>,
    /// `image/png` or `image/jpeg`.
    pub mime: &'static str,
}

/// A material; textures are places in [`Scene::textures`].
#[derive(Debug, Clone, PartialEq)]
pub struct SceneMaterial {
    pub name: String,
    /// Linear RGBA.
    pub base_color: [f32; 4],
    pub base_color_texture: Option<usize>,
    pub metallic: f32,
    pub roughness: f32,
    /// Green roughness, blue metallic.
    pub metal_rough_texture: Option<usize>,
    /// Tangent space, green up.
    pub normal_texture: Option<usize>,
    pub normal_scale: f32,
    /// Red sky light, green edges, blue mud thrown by the wheels.
    pub occlusion_texture: Option<usize>,
    pub emissive: [f32; 3],
    /// Times `emissive`; over 1 for lamps.
    pub emissive_strength: f32,
    pub emissive_texture: Option<usize>,
    /// Lacquer over it, 0 to 1.
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// Index of refraction.
    pub ior: f32,
    /// How much light goes through, 0 to 1.
    pub transmission: f32,
    /// Where the colour's alpha is below this there is nothing; 0: not cut out.
    pub cutoff: f32,
    /// The colour's alpha lets light through.
    pub blend: bool,
    pub double_sided: bool,
    /// What it is, for the live wear: `paint`, `metal`, `plastic`, `glass`,
    /// `rubber` or `none`.
    pub surface: &'static str,
    /// How much metal flake lies in the paint, 0 to 1.
    pub flakes: f32,
    /// Across, in metres.
    pub flake_size: f32,
    /// The UVs times this give the place in the vehicle's one wear map.
    pub wear_uv: f32,
}

impl Default for SceneMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color: [0.8, 0.8, 0.8, 1.0],
            base_color_texture: None,
            metallic: 0.0,
            roughness: 0.6,
            metal_rough_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
            occlusion_texture: None,
            emissive: [0.0; 3],
            emissive_strength: 1.0,
            emissive_texture: None,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            ior: 1.5,
            transmission: 0.0,
            cutoff: 0.0,
            blend: false,
            double_sided: false,
            surface: "none",
            flakes: 0.0,
            flake_size: 0.000_35,
            wear_uv: 1.0,
        }
    }
}

/// Triangles of one material, in the coordinates of their node. Their order
/// is kept, so quads can be read back from pairs of triangles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    /// One per position.
    pub normals: Vec<[f32; 3]>,
    /// One per position, or none.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: usize,
}

/// A part that may move by itself: its origin is where it turns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneNode {
    pub name: String,
    /// An earlier node; none: it stands in the scene itself.
    pub parent: Option<usize>,
    /// From its parent, metres.
    pub translation: [f32; 3],
    /// Written as one mesh with a primitive each.
    pub meshes: Vec<SceneMesh>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    pub name: String,
    pub textures: Vec<SceneTexture>,
    pub materials: Vec<SceneMaterial>,
    pub nodes: Vec<SceneNode>,
}

const SURFACES: [&str; 6] = ["none", "paint", "metal", "plastic", "glass", "rubber"];

/// A short decimal: `0.4`, not `0.4000000059604645`.
fn short(v: f32) -> Value {
    json!((f64::from(v) * 1e7).round() / 1e7)
}

fn shorts<const N: usize>(v: [f32; N]) -> Value {
    v.iter().map(|x| short(*x)).collect()
}

/// The scene as a `.glb` file. The same scene always gives the same bytes.
/// Pictures no material uses are left out.
pub fn write_scene(scene: &Scene) -> Result<Vec<u8>, String> {
    let mut bin = Binary::default();
    let mut used = Map::new();

    // Pictures, each once however many materials use it.
    let mut wanted = vec![false; scene.textures.len()];
    for m in &scene.materials {
        for slot in slots(m) {
            let Some(t) = slot else { continue };
            let Some(it) = wanted.get_mut(t) else {
                let there = wanted.len();
                return Err(format!("material `{}` names texture {t}, there are {there}", m.name));
            };
            *it = true;
        }
    }
    let (mut images, mut place) = (Vec::new(), vec![0; wanted.len()]);
    for (i, t) in scene.textures.iter().enumerate().filter(|(i, _)| wanted[*i]) {
        if t.bytes.is_empty() || !matches!(t.mime, "image/png" | "image/jpeg") {
            return Err(format!("texture `{}` is not a PNG or JPEG file", t.name));
        }
        place[i] = images.len();
        images.push(json!({
            "name": t.name, "mimeType": t.mime, "bufferView": bin.add(&t.bytes, None),
        }));
    }

    let mut materials = Vec::new();
    for m in &scene.materials {
        materials.push(material(m, &place, &mut used)?);
    }

    let mut accessors: Vec<Value> = Vec::new();
    let (mut nodes, mut meshes) = (Vec::new(), Vec::new());
    let mut children = vec![Vec::new(); scene.nodes.len()];
    let mut tops = Vec::new();
    for (i, node) in scene.nodes.iter().enumerate() {
        match node.parent {
            Some(p) if p < i => children[p].push(i),
            Some(_) => return Err(format!("node `{}` comes before its parent", node.name)),
            None => tops.push(i),
        }
        if node.translation.iter().any(|v| !v.is_finite()) {
            return Err(format!("node `{}` has no place", node.name));
        }
        let mut out = json!({ "name": node.name });
        if node.translation != [0.0; 3] {
            out["translation"] = shorts(node.translation);
        }
        let mut primitives = Vec::new();
        for mesh in &node.meshes {
            primitives.push(primitive(mesh, scene.materials.len(), &mut bin, &mut accessors)?);
        }
        if !primitives.is_empty() {
            out["mesh"] = json!(meshes.len());
            meshes.push(json!({ "name": node.name, "primitives": primitives }));
        }
        nodes.push(out);
    }
    if meshes.is_empty() {
        return Err("the scene has no meshes".into());
    }
    for (node, own) in nodes.iter_mut().zip(children) {
        if !own.is_empty() {
            node["children"] = json!(own);
        }
    }
    // One thing for programs that show a file as one.
    let top = nodes.len();
    nodes.push(json!({ "name": scene.name, "children": tops }));

    let mut root = json!({
        "asset": { "version": "2.0", "generator": "Bhippi OS" },
        "scene": 0, "scenes": [{ "name": scene.name, "nodes": [top] }],
        "nodes": nodes, "meshes": meshes, "accessors": accessors, "bufferViews": bin.views,
        "buffers": [{ "byteLength": bin.bytes.len() }],
    });
    if !materials.is_empty() {
        root["materials"] = json!(materials);
    }
    if !images.is_empty() {
        root["textures"] =
            (0..images.len()).map(|i| json!({ "source": i, "sampler": 0 })).collect();
        root["samplers"] =
            json!([{ "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497 }]);
        root["images"] = json!(images);
    }
    if !used.is_empty() {
        root["extensionsUsed"] = used.keys().cloned().collect();
    }
    pack(&root, &bin.bytes)
}

fn slots(m: &SceneMaterial) -> [Option<usize>; 5] {
    [
        m.base_color_texture,
        m.metal_rough_texture,
        m.normal_texture,
        m.occlusion_texture,
        m.emissive_texture,
    ]
}

fn material(
    m: &SceneMaterial,
    place: &[usize],
    used: &mut Map<String, Value>,
) -> Result<Value, String> {
    if !SURFACES.contains(&m.surface) {
        return Err(format!(
            "material `{}`: `{}` is no surface; there are {}",
            m.name,
            m.surface,
            SURFACES.join(", ")
        ));
    }
    let numbers = [
        m.metallic,
        m.roughness,
        m.normal_scale,
        m.emissive_strength,
        m.clearcoat,
        m.clearcoat_roughness,
        m.ior,
        m.transmission,
        m.cutoff,
        m.flakes,
        m.flake_size,
        m.wear_uv,
    ];
    if numbers.iter().chain(&m.base_color).chain(&m.emissive).any(|v| !v.is_finite()) {
        return Err(format!("material `{}` has a value that is not a number", m.name));
    }
    let picture = |t: usize| json!({ "index": place[t] });
    let mut pbr = json!({
        "baseColorFactor": shorts(m.base_color),
        "metallicFactor": short(m.metallic), "roughnessFactor": short(m.roughness),
    });
    if let Some(t) = m.base_color_texture {
        pbr["baseColorTexture"] = picture(t);
    }
    if let Some(t) = m.metal_rough_texture {
        pbr["metallicRoughnessTexture"] = picture(t);
    }
    let mut out = json!({ "name": m.name, "pbrMetallicRoughness": pbr });
    if let Some(t) = m.normal_texture {
        out["normalTexture"] = picture(t);
        if (m.normal_scale - 1.0).abs() > 1e-6 {
            out["normalTexture"]["scale"] = short(m.normal_scale);
        }
    }
    if let Some(t) = m.occlusion_texture {
        out["occlusionTexture"] = picture(t);
    }
    if let Some(t) = m.emissive_texture {
        out["emissiveTexture"] = picture(t);
    }
    let mut more = Map::new();
    if m.emissive.iter().any(|v| *v > 0.0) && m.emissive_strength > 0.0 {
        // The factor stays within 0 to 1, as the format asks.
        let most = m.emissive.iter().fold(1.0f32, |a, v| a.max(*v));
        out["emissiveFactor"] = shorts(m.emissive.map(|v| (v / most).max(0.0)));
        let strength = m.emissive_strength * most;
        if (strength - 1.0).abs() > 1e-6 {
            more.insert(
                "KHR_materials_emissive_strength".into(),
                json!({ "emissiveStrength": short(strength) }),
            );
        }
    }
    if m.clearcoat > 0.0 {
        more.insert(
            "KHR_materials_clearcoat".into(),
            json!({
                "clearcoatFactor": short(m.clearcoat),
                "clearcoatRoughnessFactor": short(m.clearcoat_roughness),
            }),
        );
    }
    if (m.ior - 1.5).abs() > 1e-6 {
        more.insert("KHR_materials_ior".into(), json!({ "ior": short(m.ior) }));
    }
    if m.transmission > 0.0 {
        more.insert(
            "KHR_materials_transmission".into(),
            json!({ "transmissionFactor": short(m.transmission) }),
        );
    }
    if !more.is_empty() {
        for name in more.keys() {
            used.insert(name.clone(), Value::Null);
        }
        out["extensions"] = more.into();
    }
    if m.cutoff > 0.0 {
        out["alphaMode"] = json!("MASK");
        out["alphaCutoff"] = short(m.cutoff);
    } else if m.blend {
        out["alphaMode"] = json!("BLEND");
    }
    if m.double_sided {
        out["doubleSided"] = json!(true);
    }
    if m.surface != "none" || m.flakes > 0.0 || (m.wear_uv - 1.0).abs() > 1e-9 {
        let mut own = json!({ "surface": m.surface, "wear_uv": short(m.wear_uv) });
        if m.flakes > 0.0 {
            own["flakes"] = short(m.flakes);
            own["flake_size_mm"] = short(m.flake_size * 1000.0);
        }
        out["extras"] = json!({ "bhippi": own });
    }
    Ok(out)
}

fn primitive(
    mesh: &SceneMesh,
    materials: usize,
    bin: &mut Binary,
    accessors: &mut Vec<Value>,
) -> Result<Value, String> {
    let wrong = |what: &str| Err(format!("mesh `{}`: {what}", mesh.name));
    let n = mesh.positions.len();
    if n == 0 || mesh.indices.is_empty() {
        return wrong("it has no faces");
    }
    if mesh.normals.len() != n || !(mesh.uvs.is_empty() || mesh.uvs.len() == n) {
        return wrong("normals and UVs must match the positions");
    }
    if !mesh.indices.len().is_multiple_of(3) || mesh.indices.iter().any(|i| *i as usize >= n) {
        return wrong("a triangle names a vertex the mesh does not have");
    }
    if mesh.material >= materials {
        return wrong("there is no such material");
    }
    let all = mesh.positions.as_flattened().iter().chain(mesh.normals.as_flattened());
    if all.chain(mesh.uvs.as_flattened()).any(|v| !v.is_finite()) {
        return wrong("a value is not a number");
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &mesh.positions {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let mut add = |accessor: Value| {
        accessors.push(accessor);
        accessors.len() - 1
    };
    let mut attributes = json!({
        "POSITION": add(json!({
            "bufferView": bin.floats(&mesh.positions), "componentType": 5126, "count": n,
            "type": "VEC3", "min": lo, "max": hi,
        })),
        "NORMAL": add(json!({
            "bufferView": bin.floats(&mesh.normals), "componentType": 5126, "count": n,
            "type": "VEC3",
        })),
    });
    if !mesh.uvs.is_empty() {
        attributes["TEXCOORD_0"] = json!(add(json!({
            "bufferView": bin.floats(&mesh.uvs), "componentType": 5126, "count": n,
            "type": "VEC2",
        })));
    }
    // Two bytes for each number where they fit; 65535 itself is kept free,
    // as the format asks.
    let (bytes, kind): (Vec<u8>, u32) = if n < 65_535 {
        (mesh.indices.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect(), 5123)
    } else {
        (mesh.indices.iter().flat_map(|i| i.to_le_bytes()).collect(), 5125)
    };
    let indices = add(json!({
        "bufferView": bin.add(&bytes, Some(34_963)), "componentType": kind,
        "count": mesh.indices.len(), "type": "SCALAR",
    }));
    let mut out =
        json!({ "attributes": attributes, "indices": indices, "material": mesh.material });
    if !mesh.name.is_empty() {
        out["extras"] = json!({ "name": mesh.name });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Surface;

    fn picture(name: &str, rgba: [u8; 4]) -> SceneTexture {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba(rgba))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        SceneTexture { name: name.into(), bytes: out.into_inner(), mime: "image/png" }
    }

    /// Two squares side by side, the second starting at another corner: only
    /// their order says which triangles belong together.
    fn quads(material: usize) -> SceneMesh {
        SceneMesh {
            name: "panel".into(),
            positions: vec![
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 1., 0.],
                [0., 1., 0.],
                [2., 0., 0.],
                [2., 1., 0.],
            ],
            normals: vec![[0., 0., 1.]; 6],
            uvs: vec![[0., 1.], [4., 1.], [4., 0.], [0., 0.], [8., 1.], [8., 0.]],
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 2, 4, 2, 1],
            material,
        }
    }

    fn vehicle() -> Scene {
        let paint = SceneMaterial {
            name: "paint".into(),
            base_color: [0.5, 0.02, 0.03, 1.0],
            metallic: 0.25,
            roughness: 0.42,
            normal_texture: Some(1),
            occlusion_texture: Some(0),
            clearcoat: 1.0,
            clearcoat_roughness: 0.04,
            ior: 1.52,
            surface: "paint",
            flakes: 0.7,
            flake_size: 0.0004,
            wear_uv: 0.125,
            ..SceneMaterial::default()
        };
        let lamp = SceneMaterial {
            name: "lamp".into(),
            occlusion_texture: Some(0),
            emissive: [3.0, 1.5, 0.0],
            emissive_strength: 2.0,
            transmission: 0.8,
            blend: true,
            double_sided: true,
            ..SceneMaterial::default()
        };
        let node = |name: &str, parent, translation, meshes| SceneNode {
            name: name.into(),
            parent,
            translation,
            meshes,
        };
        Scene {
            name: "car".into(),
            textures: vec![
                picture("guide", [255, 0, 128, 255]),
                picture("orange peel", [128, 128, 255, 255]),
                picture("nobody uses it", [1, 2, 3, 255]),
            ],
            materials: vec![paint, lamp],
            nodes: vec![
                node("body", None, [0.; 3], vec![quads(0), quads(1)]),
                node("wheel_fl", Some(0), [0.8, 0.35, 1.4], vec![quads(0)]),
            ],
        }
    }

    fn read_back(name: &str, bytes: Vec<u8>) -> crate::Model {
        let path = std::env::temp_dir().join(format!("bhippi-{name}-{}.glb", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let model = crate::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        model
    }

    #[test]
    fn a_vehicle_reads_back_with_its_parts_places_and_materials() {
        let scene = vehicle();
        let bytes = write_scene(&scene).unwrap();
        assert_eq!(bytes, write_scene(&scene).unwrap(), "the same bytes every time");
        let model = read_back("scene", bytes);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);
        // Two pictures, though three materials' slots name them and one is
        // left over.
        assert_eq!(model.textures.len(), 2);
        let names: Vec<_> = model.bones.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["car", "body", "wheel_fl"]);
        assert_eq!(model.meshes.len(), 3);
        // The order of triangles, so quads can be found again.
        assert!(model.meshes.iter().all(|m| m.indices == quads(0).indices));
        // The wheel stands where its node says.
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
        assert!(near(model.meshes[2].positions[0], [0.8, 0.35, 1.4]));
        let on = |mesh: usize| model.bones[model.meshes[mesh].node.unwrap()].name.as_str();
        assert_eq!([on(0), on(1), on(2)], ["body", "body", "wheel_fl"], "what a game moves it by");

        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let paint = &model.materials[0];
        assert!(close(paint.clearcoat, 1.0) && close(paint.clearcoat_roughness, 0.04));
        assert!(close(paint.ior, 1.52) && close(paint.metallic, 0.25));
        assert!(close(paint.flakes, 0.7) && (paint.flake_size - 0.0004).abs() < 1e-7);
        assert_eq!((paint.surface, paint.wear_uv), (Surface::Paint, 0.125));
        assert!(paint.occlusion_texture.is_some() && paint.normal_texture.is_some());
        assert_eq!(paint.metal_rough_texture, None);
        let lamp = &model.materials[1];
        assert_eq!(lamp.surface, Surface::None);
        assert!(close(lamp.emissive[0], 6.0) && close(lamp.emissive[1], 3.0));
        assert!(close(lamp.transmission, 0.8));
        assert_eq!((lamp.clearcoat, lamp.flakes, lamp.wear_uv), (0.0, 0.0, 1.0));

        // And through the form a model is passed on and cached in.
        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!(again.materials, model.materials);
    }

    #[test]
    fn what_does_not_fit_is_refused_by_name() {
        let refused = |change: &dyn Fn(&mut Scene)| {
            let mut scene = vehicle();
            change(&mut scene);
            write_scene(&scene).unwrap_err()
        };
        assert!(refused(&|s| s.materials[0].surface = "wood").contains("`wood`"));
        assert!(refused(&|s| s.materials[0].normal_texture = Some(9)).contains("texture 9"));
        assert!(refused(&|s| s.nodes[0].parent = Some(1)).contains("`body`"));
        assert!(refused(&|s| s.nodes[1].meshes[0].material = 5).contains("material"));
        assert!(refused(&|s| s.nodes[1].meshes[0].indices[3] = 60).contains("`panel`"));
        assert!(refused(&|s| s.nodes[1].meshes[0].uvs[0][0] = f32::NAN).contains("number"));
        assert!(refused(&|s| s.nodes.clear()).contains("no meshes"));
    }
}
