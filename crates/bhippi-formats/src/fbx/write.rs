//! The FBX writer: a scene to a binary FBX 7.4 or 7.5 file.
//!
//! [`FbxScene`] is what the file holds: a node tree with transforms, meshes
//! with polygons of any size (n-gons kept), normals, several UV and colour
//! sets, a material per polygon, materials with their textures (named files
//! or embedded bytes), skins (clusters of weighted control points per bone)
//! and animation (translation, rotation and scale keys per node, linear).
//! [`write_scene`] writes all of it. The viewer's flat [`Model`] goes
//! through [`scene_from_model`] (see `export.rs`), which lists what it
//! cannot carry over.
//!
//! The output is deterministic: object ids are counted up from a fixed
//! number in a fixed order, the creation time is a fixed stamp, and nothing
//! depends on hash-map order.
//!
//! [`Model`]: crate::model::Model

use super::encode::{CREATION_TIME, FILE_ID, Prop, Rec, encode};
use super::scene::{M4, mul};

/// FBX time units in a second.
const TICKS: f64 = super::curve::TICKS;
/// The first object id; the rest count up from it.
const FIRST_ID: i64 = 1_000_000;
/// A key's flags: linear interpolation.
const KEY_LINEAR: i32 = 0x4;

/// Why a scene could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteError(pub String);

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WriteError {}

/// The file version to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FbxVersion {
    /// FBX 7.4 (2014), 32-bit record offsets: read by the most tools.
    #[default]
    V7400,
    /// FBX 7.5 (2016), 64-bit record offsets: for files over 4 GB.
    V7500,
}

impl FbxVersion {
    pub fn number(self) -> u32 {
        match self {
            FbxVersion::V7400 => 7400,
            FbxVersion::V7500 => 7500,
        }
    }
}

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FbxNodeKind {
    /// An empty node (a group or a locator).
    #[default]
    Null,
    /// A skeleton joint.
    Bone,
    /// Shows mesh number n of the scene (several nodes may show one mesh).
    Mesh(usize),
}

/// What a node takes from its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FbxInherit {
    /// Everything: its transform is multiplied by the parent's (`RSrs`).
    #[default]
    Full,
    /// Not the parent's own scale (`Rrs`, Maya's "segment scale
    /// compensate"): it keeps its own size and shape under a scaled
    /// parent. Its translation is still measured in the parent's scaled
    /// space.
    NoParentScale,
}

/// A node of the tree. Its transform is translation × rotation × scale
/// relative to its parent; the rotation is Euler angles in degrees, applied
/// X first, then Y, then Z.
#[derive(Debug, Clone, PartialEq)]
pub struct FbxNode {
    pub name: String,
    pub parent: Option<usize>,
    pub translation: [f64; 3],
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    pub inherit: FbxInherit,
    pub kind: FbxNodeKind,
    /// The scene's materials this node's mesh uses, by slot.
    pub materials: Vec<usize>,
}

impl Default for FbxNode {
    fn default() -> Self {
        Self {
            name: String::new(),
            parent: None,
            translation: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
            inherit: FbxInherit::Full,
            kind: FbxNodeKind::Null,
            materials: Vec::new(),
        }
    }
}

/// What a layer's values belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FbxMapping {
    /// One per control point (`ByVertice`).
    ByVertex,
    /// One per polygon corner (`ByPolygonVertex`).
    #[default]
    ByCorner,
}

/// Normals, UVs or colours of a mesh: one value per control point or per
/// polygon corner, direct or through `indices` into `values`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxLayer<const N: usize> {
    pub values: Vec<[f64; N]>,
    pub indices: Option<Vec<u32>>,
    pub mapping: FbxMapping,
}

/// A named UV set, in FBX's own convention (V runs upwards).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxUvSet {
    pub name: String,
    pub uvs: FbxLayer<2>,
}

/// A named vertex colour set (red, green, blue, alpha).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxColorSet {
    pub name: String,
    pub colors: FbxLayer<4>,
}

/// One bone's hold on a mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct FbxCluster {
    /// The bone's node.
    pub node: usize,
    /// Control points and their weights.
    pub indices: Vec<u32>,
    pub weights: Vec<f64>,
    /// The mesh node's space to the bone's space at bind time (`Transform`),
    /// column-major.
    pub transform: [[f64; 4]; 4],
    /// The bone's world transform at bind time (`TransformLink`).
    pub transform_link: [[f64; 4]; 4],
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxSkin {
    pub clusters: Vec<FbxCluster>,
    /// Per control point, how much dual-quaternion skinning counts (0 to
    /// 1). Empty: linear skinning.
    pub dual_quaternion: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxMesh {
    pub name: String,
    /// Control points.
    pub positions: Vec<[f64; 3]>,
    /// Every polygon's control points, one polygon after the other.
    pub polygon_vertices: Vec<u32>,
    /// How many corners each polygon has (3 a triangle, 4 a quad, more an n-gon).
    pub polygon_sizes: Vec<u32>,
    pub normals: Option<FbxLayer<3>>,
    pub uv_sets: Vec<FbxUvSet>,
    pub color_sets: Vec<FbxColorSet>,
    /// Per polygon, the slot in its node's `materials`. Empty: slot 0 for all.
    pub polygon_materials: Vec<u32>,
    pub skin: Option<FbxSkin>,
}

/// A material property's texture.
#[derive(Debug, Clone, PartialEq)]
pub struct FbxTextureSlot {
    /// The property it feeds, for example `DiffuseColor` or `NormalMap`.
    pub property: String,
    /// The scene's texture.
    pub texture: usize,
}

/// A Phong material (what every FBX reader understands).
#[derive(Debug, Clone, PartialEq)]
pub struct FbxMaterial {
    pub name: String,
    pub diffuse: [f64; 3],
    pub emissive: [f64; 3],
    pub opacity: f64,
    pub shininess: f64,
    /// Written as `ReflectionFactor` (how Blender stores metallic in FBX)
    /// and, when not zero, as `Maya|metalness` (which our reader reads).
    pub metallic: f64,
    pub textures: Vec<FbxTextureSlot>,
}

impl Default for FbxMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            diffuse: [0.8; 3],
            emissive: [0.0; 3],
            opacity: 1.0,
            shininess: 20.0,
            metallic: 0.0,
            textures: Vec::new(),
        }
    }
}

/// An image: a file name, and the encoded file itself when embedded.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxTexture {
    pub name: String,
    pub file_name: String,
    pub relative_file_name: String,
    /// The image file's bytes (PNG, JPEG …). Empty: not embedded.
    pub content: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FbxProperty {
    Translation,
    /// Euler angles in degrees, as in [`FbxNode::rotation`].
    Rotation,
    Scale,
}

/// One node property's keys, interpolated linearly.
#[derive(Debug, Clone, PartialEq)]
pub struct FbxChannel {
    pub node: usize,
    pub property: FbxProperty,
    /// Seconds from the clip's start, rising.
    pub times: Vec<f64>,
    pub values: Vec<[f64; 3]>,
}

/// An animation (an FBX animation stack with one layer).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FbxClip {
    pub name: String,
    /// Seconds.
    pub duration: f64,
    pub channels: Vec<FbxChannel>,
}

/// Everything an FBX file written here holds. Axes are right-handed, Y up.
#[derive(Debug, Clone, PartialEq)]
pub struct FbxScene {
    pub nodes: Vec<FbxNode>,
    pub meshes: Vec<FbxMesh>,
    pub materials: Vec<FbxMaterial>,
    pub textures: Vec<FbxTexture>,
    pub clips: Vec<FbxClip>,
    /// Centimetres in one unit (`UnitScaleFactor`): 100 for metres, 1 for
    /// centimetres.
    pub unit_scale_factor: f64,
}

impl Default for FbxScene {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            meshes: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            clips: Vec::new(),
            unit_scale_factor: 100.0,
        }
    }
}

/// Writes the scene as a binary FBX file. Everything in the scene is
/// written; a scene that does not hold together (an index out of range, a
/// layer of the wrong length, a parent loop) is an error.
pub fn write_scene(scene: &FbxScene, version: FbxVersion) -> Result<Vec<u8>, WriteError> {
    check(scene).map_err(WriteError)?;
    encode(version.number(), &document(scene, version)).map_err(WriteError)
}

/// The scene's faults, if any.
fn check(scene: &FbxScene) -> Result<(), String> {
    let nodes = scene.nodes.len();
    for (i, node) in scene.nodes.iter().enumerate() {
        let at = || format!("node {i} ({})", node.name);
        // A parent chain longer than the node list is a loop.
        let mut cur = node.parent;
        let mut steps = 0;
        while let Some(p) = cur {
            if p >= nodes {
                return Err(format!("{}: parent {p} does not exist", at()));
            }
            steps += 1;
            if steps > nodes {
                return Err(format!("{}: its parents form a loop", at()));
            }
            cur = scene.nodes[p].parent;
        }
        if let FbxNodeKind::Mesh(m) = node.kind
            && m >= scene.meshes.len()
        {
            return Err(format!("{}: mesh {m} does not exist", at()));
        }
        if let Some(m) = node.materials.iter().find(|&&m| m >= scene.materials.len()) {
            return Err(format!("{}: material {m} does not exist", at()));
        }
        let values = node.translation.iter().chain(&node.rotation).chain(&node.scale);
        if values.into_iter().any(|v| !v.is_finite()) {
            return Err(format!("{}: its transform is not a finite number", at()));
        }
    }
    for (i, mesh) in scene.meshes.iter().enumerate() {
        let at = || format!("mesh {i} ({})", mesh.name);
        let points = mesh.positions.len();
        let corners = mesh.polygon_vertices.len();
        if mesh.polygon_sizes.contains(&0) {
            return Err(format!("{}: a polygon has no corners", at()));
        }
        if mesh.polygon_sizes.iter().map(|&n| n as usize).sum::<usize>() != corners {
            return Err(format!("{}: polygon sizes do not add up to its corners", at()));
        }
        if mesh.polygon_vertices.iter().any(|&v| v as usize >= points || v > i32::MAX as u32) {
            return Err(format!("{}: a polygon names a control point it does not have", at()));
        }
        let layer = |what: &str, len: usize, indices: &Option<Vec<u32>>, mapping: FbxMapping| {
            let want = match mapping {
                FbxMapping::ByVertex => points,
                FbxMapping::ByCorner => corners,
            };
            match indices {
                Some(ix) if ix.len() != want => {
                    Err(format!("{}: {what} has {} indices, needs {want}", at(), ix.len()))
                }
                Some(ix) if ix.iter().any(|&i| i as usize >= len || i > i32::MAX as u32) => {
                    Err(format!("{}: {what} has an index outside its values", at()))
                }
                None if len != want => {
                    Err(format!("{}: {what} has {len} values, needs {want}", at()))
                }
                _ => Ok(()),
            }
        };
        if let Some(n) = &mesh.normals {
            layer("normals", n.values.len(), &n.indices, n.mapping)?;
        }
        for set in &mesh.uv_sets {
            layer("a UV set", set.uvs.values.len(), &set.uvs.indices, set.uvs.mapping)?;
        }
        for set in &mesh.color_sets {
            layer(
                "a colour set",
                set.colors.values.len(),
                &set.colors.indices,
                set.colors.mapping,
            )?;
        }
        if !mesh.polygon_materials.is_empty()
            && mesh.polygon_materials.len() != mesh.polygon_sizes.len()
        {
            return Err(format!("{}: material slots do not match its polygons", at()));
        }
        if mesh.polygon_materials.iter().any(|&s| s > i32::MAX as u32) {
            return Err(format!("{}: a material slot is out of range", at()));
        }
        if let Some(skin) = &mesh.skin {
            for c in &skin.clusters {
                if c.node >= nodes {
                    return Err(format!("{}: a skin cluster names node {}", at(), c.node));
                }
                if c.indices.len() != c.weights.len()
                    || c.indices.iter().any(|&v| v as usize >= points)
                {
                    return Err(format!("{}: a skin cluster's weights do not fit", at()));
                }
            }
            if !skin.dual_quaternion.is_empty() && skin.dual_quaternion.len() != points {
                return Err(format!("{}: dual-quaternion weights do not fit", at()));
            }
        }
    }
    for (i, m) in scene.materials.iter().enumerate() {
        if let Some(t) = m.textures.iter().find(|t| t.texture >= scene.textures.len()) {
            return Err(format!("material {i} ({}): texture {} does not exist", m.name, t.texture));
        }
    }
    for (i, clip) in scene.clips.iter().enumerate() {
        for c in &clip.channels {
            if c.node >= nodes {
                return Err(format!("clip {i} ({}): a channel names node {}", clip.name, c.node));
            }
            if c.times.len() != c.values.len() || c.times.iter().any(|t| !t.is_finite()) {
                return Err(format!("clip {i} ({}): a channel's keys do not fit", clip.name));
            }
        }
    }
    if !(scene.unit_scale_factor.is_finite() && scene.unit_scale_factor > 0.0) {
        return Err("the unit scale factor must be above zero".into());
    }
    Ok(())
}

/// Translation × rotation (Euler degrees, X first) × scale, column-major:
/// the transform an [`FbxNode`] stands for.
pub fn node_matrix(translation: [f64; 3], rotation: [f64; 3], scale: [f64; 3]) -> [[f64; 4]; 4] {
    let (sx, cx) = rotation[0].to_radians().sin_cos();
    let (sy, cy) = rotation[1].to_radians().sin_cos();
    let (sz, cz) = rotation[2].to_radians().sin_cos();
    // Rz · Ry · Rx, row by row.
    let r = [
        [cy * cz, sx * sy * cz - cx * sz, cx * sy * cz + sx * sz],
        [cy * sz, sx * sy * sz + cx * cz, cx * sy * sz - sx * cz],
        [-sy, sx * cy, cx * cy],
    ];
    let mut m = [[0.0; 4]; 4];
    for c in 0..3 {
        for (row, r_row) in r.iter().enumerate() {
            m[c][row] = r_row[c] * scale[c];
        }
    }
    m[3] = [translation[0], translation[1], translation[2], 1.0];
    m
}

/// A node's world transform in a scene without parent loops, by FBX's
/// rules for what a node takes from its parent.
pub fn node_world(scene: &FbxScene, node: usize) -> [[f64; 4]; 4] {
    node_frames(scene, node).0
}

/// A node's world transform, the same without the node's own scale, and
/// that scale.
fn node_frames(scene: &FbxScene, node: usize) -> (M4, M4, [f64; 3]) {
    let n = &scene.nodes[node];
    let Some(parent) = n.parent else {
        return (
            node_matrix(n.translation, n.rotation, n.scale),
            node_matrix(n.translation, n.rotation, [1.0; 3]),
            n.scale,
        );
    };
    let (world, unscaled, scale) = node_frames(scene, parent);
    match n.inherit {
        FbxInherit::Full => (
            mul(&world, &node_matrix(n.translation, n.rotation, n.scale)),
            mul(&world, &node_matrix(n.translation, n.rotation, [1.0; 3])),
            n.scale,
        ),
        FbxInherit::NoParentScale => {
            let t = [0, 1, 2].map(|k| n.translation[k] * scale[k]);
            (
                mul(&unscaled, &node_matrix(t, n.rotation, n.scale)),
                mul(&unscaled, &node_matrix(t, n.rotation, [1.0; 3])),
                n.scale,
            )
        }
    }
}

/// "Name" and its class as binary FBX stores an object's name.
fn object_name(name: &str, class: &str) -> Prop {
    Prop::Str(format!("{name}\u{0}\u{1}{class}"))
}

/// One typed property (a `P` record of `Properties70`).
fn p(name: &str, kind: &str, sub: &str, flags: &str, values: &[Prop]) -> Rec {
    let mut rec = Rec::new("P").p(name).p(kind).p(sub).p(flags);
    rec.props.extend(values.iter().cloned());
    rec
}

fn p_int(name: &str, v: i32) -> Rec {
    p(name, "int", "Integer", "", &[v.into()])
}

fn p_enum(name: &str, v: i32) -> Rec {
    p(name, "enum", "", "", &[v.into()])
}

fn p_double(name: &str, v: f64) -> Rec {
    p(name, "double", "Number", "", &[v.into()])
}

fn p_number(name: &str, v: f64) -> Rec {
    p(name, "Number", "", "A", &[v.into()])
}

fn p_color(name: &str, v: [f64; 3]) -> Rec {
    p(name, "Color", "", "A", &[v[0].into(), v[1].into(), v[2].into()])
}

fn p_time(name: &str, ticks: i64) -> Rec {
    p(name, "KTime", "Time", "", &[ticks.into()])
}

fn ticks(seconds: f64) -> i64 {
    (seconds * TICKS).round() as i64
}

fn matrix_values(m: &M4) -> Prop {
    Prop::F64s(m.iter().flatten().copied().collect())
}

/// An object-to-object connection.
fn link(child: i64, parent: i64) -> Rec {
    Rec::new("C").p("OO").p(child).p(parent)
}

/// An object-to-property connection.
fn link_property(child: i64, parent: i64, property: &str) -> Rec {
    Rec::new("C").p("OP").p(child).p(parent).p(property)
}

/// Hands out object ids in order.
struct Ids(i64);

impl Ids {
    fn next(&mut self) -> i64 {
        self.0 += 1;
        self.0 - 1
    }

    fn list(&mut self, n: usize) -> Vec<i64> {
        (0..n).map(|_| self.next()).collect()
    }
}

/// The file's top-level records.
fn document(scene: &FbxScene, version: FbxVersion) -> Vec<Rec> {
    let mut ids = Ids(FIRST_ID);
    let document_id = ids.next();
    let node_ids = ids.list(scene.nodes.len());
    let mesh_ids = ids.list(scene.meshes.len());
    let material_ids = ids.list(scene.materials.len());
    let texture_ids = ids.list(scene.textures.len());
    let video_ids = ids.list(scene.textures.len());

    let mut objects = Rec::new("Objects");
    let mut links = Rec::new("Connections");

    // Meshes, with their skins.
    let mut pose_nodes: Vec<(usize, M4)> = Vec::new();
    for (m, mesh) in scene.meshes.iter().enumerate() {
        objects.push(geometry(mesh, mesh_ids[m]));
        let Some(skin) = &mesh.skin else { continue };
        let skin_id = ids.next();
        objects.push(skin_record(mesh, skin, skin_id));
        links.push(link(skin_id, mesh_ids[m]));
        for (n, node) in scene.nodes.iter().enumerate() {
            if node.kind == FbxNodeKind::Mesh(m) && !pose_nodes.iter().any(|(k, _)| *k == n) {
                pose_nodes.push((n, node_world(scene, n)));
            }
        }
        for cluster in &skin.clusters {
            let id = ids.next();
            let bone = &scene.nodes[cluster.node];
            let mut rec = Rec::new("Deformer")
                .p(id)
                .p(object_name(&bone.name, "SubDeformer"))
                .p("Cluster")
                .c(Rec::leaf("Version", 100))
                .c(Rec::new("UserData").p("").p(""));
            if !cluster.indices.is_empty() {
                rec.push(Rec::leaf(
                    "Indexes",
                    Prop::I32s(cluster.indices.iter().map(|&i| i as i32).collect()),
                ));
                rec.push(Rec::leaf("Weights", Prop::F64s(cluster.weights.clone())));
            }
            rec.push(Rec::leaf("Transform", matrix_values(&cluster.transform)));
            rec.push(Rec::leaf("TransformLink", matrix_values(&cluster.transform_link)));
            objects.push(rec);
            links.push(link(id, skin_id));
            links.push(link(node_ids[cluster.node], id));
            if !pose_nodes.iter().any(|(k, _)| *k == cluster.node) {
                pose_nodes.push((cluster.node, cluster.transform_link));
            }
        }
    }

    // Nodes: a `Model` each, bones with their skeleton attribute.
    for (n, node) in scene.nodes.iter().enumerate() {
        let subtype = match node.kind {
            FbxNodeKind::Null => "Null",
            FbxNodeKind::Bone => "LimbNode",
            FbxNodeKind::Mesh(_) => "Mesh",
        };
        let vec3 = |name: &str, v: [f64; 3]| {
            p(name, name, "", "A", &[v[0].into(), v[1].into(), v[2].into()])
        };
        let inherit = match node.inherit {
            FbxInherit::Full => 1,
            FbxInherit::NoParentScale => 2,
        };
        let mut props = Rec::new("Properties70").c(p_enum("InheritType", inherit));
        if node.kind != FbxNodeKind::Null {
            props.push(p_int("DefaultAttributeIndex", 0));
        }
        props.push(vec3("Lcl Translation", node.translation));
        props.push(vec3("Lcl Rotation", node.rotation));
        props.push(vec3("Lcl Scaling", node.scale));
        objects.push(
            Rec::new("Model")
                .p(node_ids[n])
                .p(object_name(&node.name, "Model"))
                .p(subtype)
                .c(Rec::leaf("Version", 232))
                .c(props)
                .c(Rec::leaf("Shading", true))
                .c(Rec::leaf("Culling", "CullingOff")),
        );
        links.push(link(node_ids[n], node.parent.map_or(0, |p| node_ids[p])));
        match node.kind {
            FbxNodeKind::Null => {}
            FbxNodeKind::Bone => {
                let id = ids.next();
                objects.push(
                    Rec::new("NodeAttribute")
                        .p(id)
                        .p(object_name(&node.name, "NodeAttribute"))
                        .p("LimbNode")
                        .c(Rec::leaf("TypeFlags", "Skeleton")),
                );
                links.push(link(id, node_ids[n]));
            }
            FbxNodeKind::Mesh(m) => links.push(link(mesh_ids[m], node_ids[n])),
        }
        for &m in &node.materials {
            links.push(link(material_ids[m], node_ids[n]));
        }
    }

    // The bind pose of every skinned mesh and its bones.
    if !pose_nodes.is_empty() {
        let mut pose = Rec::new("Pose")
            .p(ids.next())
            .p(object_name("BindPose", "Pose"))
            .p("BindPose")
            .c(Rec::leaf("Type", "BindPose"))
            .c(Rec::leaf("Version", 100))
            .c(Rec::leaf("NbPoseNodes", pose_nodes.len() as i32));
        for (n, world) in &pose_nodes {
            pose.push(
                Rec::new("PoseNode")
                    .c(Rec::leaf("Node", node_ids[*n]))
                    .c(Rec::leaf("Matrix", matrix_values(world))),
            );
        }
        objects.push(pose);
    }

    for (m, material) in scene.materials.iter().enumerate() {
        objects.push(material_record(material, material_ids[m]));
        for slot in &material.textures {
            links.push(link_property(texture_ids[slot.texture], material_ids[m], &slot.property));
        }
    }

    for (t, texture) in scene.textures.iter().enumerate() {
        let mut video = Rec::new("Video")
            .p(video_ids[t])
            .p(object_name(&texture.name, "Video"))
            .p("Clip")
            .c(Rec::leaf("Type", "Clip"))
            .c(Rec::new("Properties70").c(p(
                "Path",
                "KString",
                "XRefUrl",
                "",
                &[texture.file_name.as_str().into()],
            )))
            .c(Rec::leaf("UseMipMap", 0))
            .c(Rec::leaf("Filename", texture.file_name.as_str()))
            .c(Rec::leaf("RelativeFilename", texture.relative_file_name.as_str()));
        if !texture.content.is_empty() {
            video.push(Rec::leaf("Content", Prop::Raw(texture.content.clone())));
        }
        objects.push(video);
        objects.push(
            Rec::new("Texture")
                .p(texture_ids[t])
                .p(object_name(&texture.name, "Texture"))
                .p("")
                .c(Rec::leaf("Type", "TextureVideoClip"))
                .c(Rec::leaf("Version", 202))
                .c(Rec::leaf("TextureName", object_name(&texture.name, "Texture")))
                .c(Rec::leaf("Media", object_name(&texture.name, "Video")))
                .c(Rec::leaf("FileName", texture.file_name.as_str()))
                .c(Rec::leaf("RelativeFilename", texture.relative_file_name.as_str()))
                .c(Rec::new("ModelUVTranslation").p(0.0).p(0.0))
                .c(Rec::new("ModelUVScaling").p(1.0).p(1.0))
                .c(Rec::leaf("Texture_Alpha_Source", "None"))
                .c(Rec::new("Cropping").p(0).p(0).p(0).p(0)),
        );
        links.push(link(video_ids[t], texture_ids[t]));
    }

    // Animation: a stack with one layer per clip; per channel a curve node
    // with a curve for each axis.
    let mut takes = Rec::new("Takes")
        .c(Rec::leaf("Current", scene.clips.first().map_or("", |c| c.name.as_str())));
    let mut longest = 0.0f64;
    for clip in &scene.clips {
        let stack_id = ids.next();
        let layer_id = ids.next();
        let stop = ticks(clip.duration.max(0.0));
        longest = longest.max(clip.duration);
        objects.push(
            Rec::new("AnimationStack").p(stack_id).p(object_name(&clip.name, "AnimStack")).p("").c(
                Rec::new("Properties70")
                    .c(p_time("LocalStart", 0))
                    .c(p_time("LocalStop", stop))
                    .c(p_time("ReferenceStart", 0))
                    .c(p_time("ReferenceStop", stop)),
            ),
        );
        objects.push(
            Rec::new("AnimationLayer").p(layer_id).p(object_name("BaseLayer", "AnimLayer")).p(""),
        );
        links.push(link(layer_id, stack_id));
        for channel in &clip.channels {
            let (short, property) = match channel.property {
                FbxProperty::Translation => ("T", "Lcl Translation"),
                FbxProperty::Rotation => ("R", "Lcl Rotation"),
                FbxProperty::Scale => ("S", "Lcl Scaling"),
            };
            let node = &scene.nodes[channel.node];
            let rest = match channel.property {
                FbxProperty::Translation => node.translation,
                FbxProperty::Rotation => node.rotation,
                FbxProperty::Scale => node.scale,
            };
            let first = channel.values.first().copied().unwrap_or(rest);
            let curve_node_id = ids.next();
            objects.push(
                Rec::new("AnimationCurveNode")
                    .p(curve_node_id)
                    .p(object_name(short, "AnimCurveNode"))
                    .p("")
                    .c(Rec::new("Properties70")
                        .c(p_number("d|X", first[0]))
                        .c(p_number("d|Y", first[1]))
                        .c(p_number("d|Z", first[2]))),
            );
            links.push(link(curve_node_id, layer_id));
            links.push(link_property(curve_node_id, node_ids[channel.node], property));
            if channel.times.is_empty() {
                continue;
            }
            let times: Vec<i64> = channel.times.iter().map(|&t| ticks(t)).collect();
            for (axis, name) in ["d|X", "d|Y", "d|Z"].into_iter().enumerate() {
                let curve_id = ids.next();
                objects.push(
                    Rec::new("AnimationCurve")
                        .p(curve_id)
                        .p(object_name("", "AnimCurve"))
                        .p("")
                        .c(Rec::leaf("Default", first[axis]))
                        .c(Rec::leaf("KeyVer", 4008))
                        .c(Rec::leaf("KeyTime", Prop::I64s(times.clone())))
                        .c(Rec::leaf(
                            "KeyValueFloat",
                            Prop::F32s(channel.values.iter().map(|v| v[axis] as f32).collect()),
                        ))
                        .c(Rec::leaf("KeyAttrFlags", Prop::I32s(vec![KEY_LINEAR])))
                        .c(Rec::leaf("KeyAttrDataFloat", Prop::F32s(vec![0.0; 4])))
                        .c(Rec::leaf("KeyAttrRefCount", Prop::I32s(vec![times.len() as i32]))),
                );
                links.push(link_property(curve_id, curve_node_id, name));
            }
        }
        takes.push(
            Rec::new("Take")
                .p(clip.name.as_str())
                .c(Rec::leaf("FileName", format!("{}.tak", clip.name)))
                .c(Rec::new("LocalTime").p(0i64).p(stop))
                .c(Rec::new("ReferenceTime").p(0i64).p(stop)),
        );
    }

    // How many objects of each kind there are, in order of first use.
    let mut kinds: Vec<(&str, i32)> = vec![("GlobalSettings", 1)];
    for o in &objects.children {
        match kinds.iter_mut().find(|(k, _)| *k == o.name) {
            Some((_, n)) => *n += 1,
            None => kinds.push((o.name.as_str(), 1)),
        }
    }
    let mut definitions = Rec::new("Definitions")
        .c(Rec::leaf("Version", 100))
        .c(Rec::leaf("Count", kinds.iter().map(|(_, n)| n).sum::<i32>()));
    for (kind, count) in &kinds {
        definitions.push(Rec::leaf("ObjectType", *kind).c(Rec::leaf("Count", *count)));
    }

    let creator = "Bhippi FBX writer";
    let header = Rec::new("FBXHeaderExtension")
        .c(Rec::leaf("FBXHeaderVersion", 1003))
        .c(Rec::leaf("FBXVersion", version.number() as i32))
        .c(Rec::leaf("EncryptionType", 0))
        .c(Rec::new("CreationTimeStamp")
            .c(Rec::leaf("Version", 1000))
            .c(Rec::leaf("Year", 1970))
            .c(Rec::leaf("Month", 1))
            .c(Rec::leaf("Day", 1))
            .c(Rec::leaf("Hour", 10))
            .c(Rec::leaf("Minute", 0))
            .c(Rec::leaf("Second", 0))
            .c(Rec::leaf("Millisecond", 0)))
        .c(Rec::leaf("Creator", creator));
    let settings =
        Rec::new("GlobalSettings").c(Rec::leaf("Version", 1000)).c(Rec::new("Properties70")
            .c(p_int("UpAxis", 1))
            .c(p_int("UpAxisSign", 1))
            .c(p_int("FrontAxis", 2))
            .c(p_int("FrontAxisSign", 1))
            .c(p_int("CoordAxis", 0))
            .c(p_int("CoordAxisSign", 1))
            .c(p_int("OriginalUpAxis", -1))
            .c(p_int("OriginalUpAxisSign", 1))
            .c(p_double("UnitScaleFactor", scene.unit_scale_factor))
            .c(p_double("OriginalUnitScaleFactor", scene.unit_scale_factor))
            // 30 frames a second.
            .c(p_enum("TimeMode", 6))
            .c(p_time("TimeSpanStart", 0))
            .c(p_time("TimeSpanStop", ticks(if longest > 0.0 { longest } else { 1.0 }))));
    let documents = Rec::new("Documents").c(Rec::leaf("Count", 1)).c(Rec::new("Document")
        .p(document_id)
        .p("Scene")
        .p("Scene")
        .c(Rec::new("Properties70").c(p("SourceObject", "object", "", "", &[])).c(p(
            "ActiveAnimStackName",
            "KString",
            "",
            "",
            &[scene.clips.first().map_or("", |c| c.name.as_str()).into()],
        )))
        .c(Rec::leaf("RootNode", 0i64)));

    vec![
        header,
        Rec::leaf("FileId", Prop::Raw(FILE_ID.to_vec())),
        Rec::leaf("CreationTime", CREATION_TIME),
        Rec::leaf("Creator", creator),
        settings,
        documents,
        Rec::new("References"),
        definitions,
        objects,
        links,
        takes,
    ]
}

/// A layer element (`LayerElementNormal`, `LayerElementUV` …).
fn layer_element<const N: usize>(
    element: &str,
    number: usize,
    name: &str,
    layer: &FbxLayer<N>,
    data: &str,
    index: &str,
) -> Rec {
    let mut rec = Rec::leaf(element, number as i32)
        .c(Rec::leaf("Version", 101))
        .c(Rec::leaf("Name", name))
        .c(Rec::leaf(
            "MappingInformationType",
            match layer.mapping {
                FbxMapping::ByVertex => "ByVertice",
                FbxMapping::ByCorner => "ByPolygonVertex",
            },
        ))
        .c(Rec::leaf(
            "ReferenceInformationType",
            if layer.indices.is_some() { "IndexToDirect" } else { "Direct" },
        ))
        .c(Rec::leaf(data, Prop::F64s(layer.values.iter().flatten().copied().collect())));
    if let Some(ix) = &layer.indices {
        rec.push(Rec::leaf(index, Prop::I32s(ix.iter().map(|&i| i as i32).collect())));
    }
    rec
}

/// A mesh as a `Geometry` object: control points, polygons (the last
/// corner of each written as `-(index + 1)`), layer elements and the layers
/// that tie them together (layer n holds UV set n and colour set n).
fn geometry(mesh: &FbxMesh, id: i64) -> Rec {
    let mut index = Vec::with_capacity(mesh.polygon_vertices.len());
    let mut at = 0usize;
    for &size in &mesh.polygon_sizes {
        let size = size as usize;
        for (k, &v) in mesh.polygon_vertices[at..at + size].iter().enumerate() {
            index.push(if k + 1 == size { -(v as i32) - 1 } else { v as i32 });
        }
        at += size;
    }
    let mut rec = Rec::new("Geometry")
        .p(id)
        .p(object_name(&mesh.name, "Geometry"))
        .p("Mesh")
        .c(Rec::leaf("GeometryVersion", 124))
        .c(Rec::leaf("Vertices", Prop::F64s(mesh.positions.iter().flatten().copied().collect())))
        .c(Rec::leaf("PolygonVertexIndex", Prop::I32s(index)));
    if let Some(normals) = &mesh.normals {
        rec.push(layer_element("LayerElementNormal", 0, "", normals, "Normals", "NormalsIndex"));
    }
    for (n, set) in mesh.color_sets.iter().enumerate() {
        rec.push(layer_element(
            "LayerElementColor",
            n,
            &set.name,
            &set.colors,
            "Colors",
            "ColorIndex",
        ));
    }
    for (n, set) in mesh.uv_sets.iter().enumerate() {
        rec.push(layer_element("LayerElementUV", n, &set.name, &set.uvs, "UV", "UVIndex"));
    }
    let by_polygon = !mesh.polygon_materials.is_empty();
    rec.push(
        Rec::leaf("LayerElementMaterial", 0)
            .c(Rec::leaf("Version", 101))
            .c(Rec::leaf("Name", ""))
            .c(Rec::leaf(
                "MappingInformationType",
                if by_polygon { "ByPolygon" } else { "AllSame" },
            ))
            .c(Rec::leaf("ReferenceInformationType", "IndexToDirect"))
            .c(Rec::leaf(
                "Materials",
                Prop::I32s(if by_polygon {
                    mesh.polygon_materials.iter().map(|&s| s as i32).collect()
                } else {
                    vec![0]
                }),
            )),
    );
    let layers = mesh.uv_sets.len().max(mesh.color_sets.len()).max(1);
    for n in 0..layers {
        let element = |kind: &str| {
            Rec::new("LayerElement").c(Rec::leaf("Type", kind)).c(Rec::leaf(
                "TypedIndex",
                if kind == "LayerElementMaterial" { 0 } else { n as i32 },
            ))
        };
        let mut layer = Rec::leaf("Layer", n as i32).c(Rec::leaf("Version", 100));
        if n == 0 && mesh.normals.is_some() {
            layer.push(element("LayerElementNormal"));
        }
        if n == 0 {
            layer.push(element("LayerElementMaterial"));
        }
        if n < mesh.color_sets.len() {
            layer.push(element("LayerElementColor"));
        }
        if n < mesh.uv_sets.len() {
            layer.push(element("LayerElementUV"));
        }
        rec.push(layer);
    }
    rec
}

fn skin_record(mesh: &FbxMesh, skin: &FbxSkin, id: i64) -> Rec {
    let dq = &skin.dual_quaternion;
    let kind = if dq.iter().all(|&w| w == 0.0) {
        "Linear"
    } else if dq.iter().all(|&w| w == 1.0) {
        "DualQuaternion"
    } else {
        "Blend"
    };
    let mut rec = Rec::new("Deformer")
        .p(id)
        .p(object_name(&mesh.name, "Deformer"))
        .p("Skin")
        .c(Rec::leaf("Version", 101))
        .c(Rec::leaf("Link_DeformAcuracy", 50.0))
        .c(Rec::leaf("SkinningType", kind));
    if kind == "Blend" {
        rec.push(Rec::leaf("Indexes", Prop::I32s((0..dq.len() as i32).collect())));
        rec.push(Rec::leaf("BlendWeights", Prop::F64s(dq.clone())));
    }
    rec
}

fn material_record(material: &FbxMaterial, id: i64) -> Rec {
    let mut props = Rec::new("Properties70")
        .c(p_color("DiffuseColor", material.diffuse))
        .c(p_number("DiffuseFactor", 1.0))
        .c(p_color("EmissiveColor", material.emissive))
        .c(p_number("EmissiveFactor", 1.0))
        .c(p_number("TransparencyFactor", 1.0 - material.opacity))
        .c(p_double("Opacity", material.opacity))
        .c(p_number("ShininessExponent", material.shininess))
        .c(p_double("Shininess", material.shininess))
        .c(p_number("ReflectionFactor", material.metallic));
    if material.metallic != 0.0 {
        props.push(p_double("Maya|metalness", material.metallic));
    }
    Rec::new("Material")
        .p(id)
        .p(object_name(&material.name, "Material"))
        .p("")
        .c(Rec::leaf("Version", 102))
        .c(Rec::leaf("ShadingModel", "phong"))
        .c(Rec::leaf("MultiLayer", 0))
        .c(props)
}
