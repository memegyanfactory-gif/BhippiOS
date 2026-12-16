//! FBX, our own pure-Rust reader: binary and ASCII files, FBX 6 and 7.
//! Geometry, node transforms, axes and units (converted to right-handed
//! Y-up metres), materials and textures (beside the file or embedded).
//! Checked against ufbx on its public test corpus (`tests/fbx_corpus.rs`).
//!
//! And our own writer: a scene ([`FbxScene`]) or the viewer's model to
//! binary FBX 7.4 / 7.5 ([`write_scene`], [`write_model`]); `write.rs`,
//! `export.rs` and `encode.rs`.

mod anim;
mod ascii;
mod binary;
mod blend;
mod curve;
mod encode;
mod export;
mod node;
mod scene;
mod write;
#[cfg(test)]
mod write_tests;

pub use export::{Written, scene_from_model, write_model};
pub use write::{
    FbxChannel, FbxClip, FbxCluster, FbxColorSet, FbxInherit, FbxLayer, FbxMapping, FbxMaterial,
    FbxMesh, FbxNode, FbxNodeKind, FbxProperty, FbxScene, FbxSkin, FbxTexture, FbxTextureSlot,
    FbxUvSet, FbxVersion, WriteError, node_matrix, node_world, write_scene,
};

use std::path::Path;

use crate::ReadError;
use crate::model::Model;

/// Parses a file into its node tree and version.
fn parse(data: &[u8]) -> Result<(u32, node::Node), String> {
    if data.starts_with(binary::MAGIC) {
        let parsed = binary::parse(data)?;
        return Ok((parsed.version, parsed.root));
    }
    let text = node::decode_text(data);
    if !text.contains(':') {
        return Err("not an FBX file".into());
    }
    let root = ascii::parse(&text)?;
    let version = root
        .child("FBXHeaderExtension")
        .and_then(|h| h.child_value("FBXVersion"))
        .and_then(node::Value::as_i64)
        .unwrap_or(0) as u32;
    Ok((version, root))
}

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let data = std::fs::read(path).map_err(|e| ReadError(e.to_string()))?;
    let (_, root) = parse(&data).map_err(|e| ReadError(format!("Not a readable FBX file: {e}")))?;
    let scene = scene::Scene::new(&root);
    Ok(scene::build(&scene, path.parent().unwrap_or(Path::new("."))))
}

/// Whether two objects in the file share one id (FBX 7) or one name (FBX 6).
/// Readers disagree on such files: ufbx attaches both to one node and shows
/// one; ours keeps both where the file puts them.
pub fn has_duplicate_objects(data: &[u8]) -> bool {
    parse(data).is_ok_and(|(_, root)| scene::Scene::new(&root).has_duplicates())
}

/// The node tree as text, `depth` levels deep (the debugging example).
pub fn dump(data: &[u8], depth: usize) -> Result<String, String> {
    fn walk(n: &node::Node, level: usize, max: usize, out: &mut String) {
        if level > max {
            return;
        }
        let values: Vec<String> = n
            .values
            .iter()
            .take(4)
            .map(|v| match v {
                node::Value::String(s) => format!("{:?}", s.chars().take(40).collect::<String>()),
                node::Value::Int(i) => i.to_string(),
                node::Value::Float(f) => format!("{f}"),
                node::Value::Bool(b) => b.to_string(),
                node::Value::Bytes(b) => format!("<{} bytes>", b.len()),
                node::Value::Ints(a) => format!("<{} ints>", a.len()),
                node::Value::Floats(a) => format!("<{} floats>", a.len()),
                node::Value::Bools(a) => format!("<{} bools>", a.len()),
            })
            .collect();
        out.push_str(&format!("{}{}: {}\n", "  ".repeat(level), n.name, values.join(", ")));
        for c in &n.children {
            walk(c, level + 1, max, out);
        }
    }
    let (version, root) = parse(data)?;
    let mut out = format!("version {version}\n");
    for c in &root.children {
        walk(c, 0, depth, &mut out);
    }
    Ok(out)
}

/// A mesh of the file with its polygons as they were made, Y up in metres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cage {
    pub name: String,
    pub points: Vec<[f32; 3]>,
    /// The points of each face, in order.
    pub faces: Vec<Vec<u32>>,
}

/// Every mesh with its quads and n-gons kept, for modelling on. [`read`]
/// makes the triangles that are drawn.
pub fn cages(data: &[u8]) -> Result<Vec<Cage>, String> {
    let (_, root) = parse(data)?;
    Ok(scene::cages(&scene::Scene::new(&root)))
}

/// What the corpus test compares with ufbx: mesh geometries, their
/// vertices (control points) and their polygons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub meshes: usize,
    pub vertices: usize,
    pub faces: usize,
}

pub fn counts(data: &[u8]) -> Result<Counts, String> {
    let (_, root) = parse(data)?;
    let scene = scene::Scene::new(&root);
    let mut c = Counts { meshes: 0, vertices: 0, faces: 0 };
    for key in scene.mesh_geometries() {
        let geo = scene.objects[key].node;
        c.meshes += 1;
        c.vertices += geo.child_floats("Vertices").len() / 3;
        c.faces += scene::polygons(&geo.child_ints("PolygonVertexIndex")).len();
    }
    Ok(c)
}

/// Timings of an ASCII file's phases (decode, tokenize+parse), for the
/// performance notes. Not for normal use.
#[doc(hidden)]
pub fn ascii_phases(data: &[u8]) -> (std::time::Duration, std::time::Duration) {
    let t = std::time::Instant::now();
    let text = node::decode_text(data);
    let decode = t.elapsed();
    let t = std::time::Instant::now();
    let _ = ascii::parse(&text);
    (decode, t.elapsed())
}
