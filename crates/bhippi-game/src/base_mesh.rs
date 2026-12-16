//! Base meshes (engine plan D5, G3.20b): a model from another program that
//! keeps its polygons, so `model_run` can go on from it. The points and
//! faces are kept beside the asset's lists as `<name>.base.txt` (Z up, as
//! all modelling here); the list of commands then starts on it.
//!
//! What comes in: the polygons with their edge loops. What does not: UVs,
//! materials and bones of the file (`paint_run` unwraps and paints it).

use std::path::Path;

use bhippi_engine::world::{EngineError, did_you_mean};
use bhippi_geom::Mesh;

/// The end of the file's name.
pub(crate) const BASE: &str = ".base.txt";

/// Reads `file` (FBX): the parts named in `parts`, or all, as one mesh. It
/// stands on the ground in the middle; `height` in metres sets its size, for
/// files whose unit is wrong.
pub(crate) fn import(
    file: &Path,
    shown: &str,
    parts: &[String],
    height: Option<f32>,
) -> Result<Mesh, EngineError> {
    let bad = |why: String| EngineError::new("bad_model", shown, why);
    let data =
        std::fs::read(file).map_err(|e| EngineError::new("read_failed", shown, e.to_string()))?;
    let mut cages = bhippi_formats::fbx::cages(&data).map_err(bad)?;
    if !parts.is_empty() {
        let names: Vec<String> = cages.iter().map(|c| c.name.clone()).collect();
        if let Some(p) = parts.iter().find(|p| !names.contains(p)) {
            return Err(EngineError::new(
                "unknown_part",
                p.as_str(),
                format!("The file has no part `{p}`; it has: {}.", names.join(", ")),
            )
            .suggest(did_you_mean(p, names.iter().map(String::as_str))));
        }
        cages.retain(|c| parts.contains(&c.name));
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in cages.iter().flat_map(|c| &c.points) {
        for a in 0..3 {
            (lo[a], hi[a]) = (lo[a].min(p[a]), hi[a].max(p[a]));
        }
    }
    let tall = hi[1] - lo[1];
    if cages.is_empty() || !tall.is_finite() || tall <= 0.0 {
        return Err(bad("There is no mesh with a height in this file.".into()));
    }
    let size = height.map_or(1.0, |h| h / tall);
    let mut mesh = Mesh::new();
    for c in &cages {
        let ids: Vec<_> = c
            .points
            .iter()
            .map(|p| {
                let at = [p[0] - (lo[0] + hi[0]) / 2.0, p[1] - lo[1], p[2] - (lo[2] + hi[2]) / 2.0];
                let [x, y, z] = at.map(|v| v * size);
                // Y up to Z up, the front to -Y.
                mesh.add_vertex([x, 0.0 - z, y])
            })
            .collect();
        for f in &c.faces {
            let corners: Option<Vec<_>> = f.iter().map(|i| ids.get(*i as usize).copied()).collect();
            let corners = corners.ok_or_else(|| bad("A face names a missing point.".into()))?;
            mesh.add_face(&corners).map_err(|e| {
                bad(format!(
                    "Part `{}` cannot be modelled on: {e}. Leave it out with `parts`.",
                    c.name
                ))
            })?;
        }
        for v in ids {
            if mesh.valence(v) == 0 {
                let _ = mesh.remove_isolated_vertex(v);
            }
        }
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{ItemKind, Library, Saving};
    use serde_json::json;

    /// The owner's two base meshes, kept out of the repository:
    /// `BHIPPI_BASE_MESHES=<folder with male/ and female/> cargo test -p
    /// bhippi-game base_mesh -- --ignored`. With `BHIPPI_BASE_LIBRARY` they
    /// are saved in that library, else in a throwaway one.
    #[test]
    #[ignore = "needs the base-mesh files"]
    fn the_owners_base_meshes_become_library_items() {
        let from = std::path::PathBuf::from(std::env::var("BHIPPI_BASE_MESHES").unwrap());
        let d = std::env::temp_dir().join(format!("bhippi-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let library =
            std::env::var("BHIPPI_BASE_LIBRARY").map_or_else(|_| d.join("library"), Into::into);
        let root = d.join("project");
        std::fs::create_dir_all(&root).unwrap();
        for (file, name, height, parts, faces) in [
            ("male/source/Human_BaseMesh_Male.fbx", "Base human male", 1.8, vec![], 4046),
            (
                "female/source/fbm_01_slim.fbx",
                "Base human female",
                1.78,
                vec!["fbm_01_slim_a", "FBM_01_swims_a", "FBM_01_eyes"],
                8846 + 5504 + 1280,
            ),
        ] {
            let about = Saving {
                name,
                kind: ItemKind::Model,
                tags: ["human", "character", "body", "base-mesh"].map(String::from).to_vec(),
                licence: "Supplied by the owner; may be distributed (plan D5)",
                source: Some("the owner's base meshes".into()),
                height_m: Some(height),
                parts: parts.into_iter().map(String::from).collect(),
                scan: false,
            };
            let local = file.rsplit('/').next().unwrap();
            std::fs::copy(from.join(file), root.join(local)).unwrap();
            let id = crate::library::save(&library, &root, local, &about).unwrap();
            let all = Library::open(Some(&library), None);
            let (pack, item) = all.find(&id).unwrap();
            assert!((item.size_m.unwrap()[1] - height).abs() < 0.01, "{:?}", item.size_m);
            let files = crate::library::add(&root, pack, item, &item.id).unwrap();
            assert!(files.iter().any(|f| f.ends_with(BASE)), "{files:?}");
            // Modelling goes on from it, quads and all.
            let tools = crate::asset_tools::AssetTools::default();
            let list = format!("assets/models/{}.model.txt", item.id);
            let run = json!({ "file": list, "commands": ["move_vertex vertex=0 position=[0, 0, 0.1]"], "dry_run": true });
            let out = tools.call(&root, "model_run", &run).unwrap();
            let said: serde_json::Value =
                serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(said["mesh"]["faces"], json!(faces), "{said}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
