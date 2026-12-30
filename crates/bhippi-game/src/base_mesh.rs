//! Base meshes (engine plan D5, G3.20b): a model from another program that
//! keeps its polygons, so `model_run` can go on from it. The points and
//! faces are kept beside the asset's lists as `<name>.base.txt` (Z up, as
//! all modelling here); the list of commands then starts on it.
//!
//! What comes in: the polygons with their edge loops. What does not: UVs,
//! materials and bones of the file (`paint_run` unwraps and paints it).

use std::path::Path;

use bhippi_engine::world::{EngineError, did_you_mean};
use bhippi_formats::fbx::Cage;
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
    from_cages(&cages, height).map_err(bad)
}

/// The cages as one mesh, stood on the ground in the middle.
fn from_cages(cages: &[Cage], height: Option<f32>) -> Result<Mesh, String> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in cages.iter().flat_map(|c| &c.points) {
        for a in 0..3 {
            (lo[a], hi[a]) = (lo[a].min(p[a]), hi[a].max(p[a]));
        }
    }
    let tall = hi[1] - lo[1];
    if cages.is_empty() || !tall.is_finite() || tall <= 0.0 {
        return Err("There is no mesh with a height in this file.".into());
    }
    let size = height.map_or(1.0, |h| h / tall);
    let mut mesh = Mesh::new();
    for c in cages {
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
            let corners = corners.ok_or("A face names a missing point.")?;
            mesh.add_face(&corners).map_err(|e| {
                format!("Part `{}` cannot be modelled on: {e}. Leave it out with `parts`.", c.name)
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
    use crate::library::{Item, ItemKind, Library, Pack, Saving};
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

    /// MakeHuman's commit the built-in humans were made from (G3.38).
    const MAKEHUMAN: &str = "https://github.com/makehumancommunity/makehuman/tree/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/makehuman/data";

    /// MakeHuman's body and eyes with shape files (`<point> <dx> <dy> <dz>`)
    /// added by weight. Its helper parts (clothes, joints, hair) stay out.
    fn makehuman(from: &Path, shapes: &[(String, f32)]) -> Vec<Cage> {
        let numbers =
            |l: &str| -> Vec<f32> { l.split_whitespace().map(|w| w.parse().unwrap()).collect() };
        let obj = std::fs::read_to_string(from.join("base.obj")).unwrap();
        assert!(obj.contains("explicitly released as CC0"));
        let mut points: Vec<[f32; 3]> = obj
            .lines()
            .filter_map(|l| l.strip_prefix("v "))
            .map(|l| numbers(l).try_into().unwrap())
            .collect();
        for (file, weight) in shapes {
            let text = std::fs::read_to_string(from.join(format!("{file}.target"))).unwrap();
            assert!(text.contains("explicitly released as CC0"), "{file}");
            for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
                let n = numbers(line);
                for a in 0..3 {
                    points[n[0] as usize][a] += n[a + 1] * weight;
                }
            }
        }
        let mut cages: Vec<Cage> = Vec::new();
        let mut wanted = false;
        for line in obj.lines() {
            if let Some(name) = line.strip_prefix("g ") {
                wanted = matches!(name.trim(), "body" | "helper-l-eye" | "helper-r-eye");
                if wanted {
                    cages.push(Cage { name: name.trim().into(), ..Cage::default() });
                }
            } else if let Some(face) = line.strip_prefix("f ").filter(|_| wanted) {
                let ids = face
                    .split_whitespace()
                    .map(|w| w.split('/').next().unwrap().parse::<u32>().unwrap() - 1);
                cages.last_mut().unwrap().faces.push(ids.collect());
            }
        }
        for c in &mut cages {
            let mut new = std::collections::BTreeMap::new();
            for i in c.faces.iter_mut().flatten() {
                let n = new.len() as u32;
                let at = *new.entry(*i).or_insert(n);
                if at as usize == c.points.len() {
                    c.points.push(points[*i as usize]);
                }
                *i = at;
            }
        }
        cages
    }

    /// Makes the built-in humans again: `BHIPPI_MAKEHUMAN=<folder with
    /// base.obj and the .target files> cargo test -p bhippi-game
    /// record_the_base_humans -- --ignored`.
    #[test]
    #[ignore = "writes library/humans.json and its files"]
    fn record_the_base_humans() {
        let from = std::path::PathBuf::from(std::env::var("BHIPPI_MAKEHUMAN").unwrap());
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("library");
        let mut pack = Pack::empty("Base humans");
        pack.licence = "CC0 1.0 https://creativecommons.org/publicdomain/zero/1.0/".into();
        pack.source = Some(format!("MakeHuman {MAKEHUMAN}"));
        for (gender, height) in [("female", 1.68), ("male", 1.8)] {
            // The middle of the three looks it has, as MakeHuman starts with.
            let mut shapes =
                vec![(format!("universal-{gender}-young-averagemuscle-averageweight"), 1.0)];
            for look in ["african", "asian", "caucasian"] {
                shapes.push((format!("{look}-{gender}-young"), 1.0 / 3.0));
            }
            let mut mesh = from_cages(&makehuman(&from, &shapes), Some(height)).unwrap();
            // A hundredth of a millimetre is plenty, and half the text.
            for v in mesh.vertices().collect::<Vec<_>>() {
                let p = mesh.position(v).unwrap().map(|x| (x * 1e5).round() / 1e5 + 0.0);
                mesh.set_position(v, p).unwrap();
            }
            let id = format!("base-human-{gender}");
            let (base, list) = (mesh.to_text(), "bhippi-commands 1\n".to_string());
            let glb = crate::asset_tools::glb_of(&id, list.clone(), String::new(), base.clone());
            let d = std::env::temp_dir().join(format!("{id}-{}.glb", std::process::id()));
            std::fs::write(&d, glb.unwrap()).unwrap();
            let expect = crate::asset_gate::Expect::default();
            let check = crate::asset_gate::check_asset(&d, &id, &expect).unwrap();
            assert!(check.passed, "{id}: {:?}", check.items);
            let picture = crate::asset_tools::thumbnail(&d, crate::library::THUMBNAIL).unwrap();
            picture.save(dir.join(format!("{id}.png"))).unwrap();
            let _ = std::fs::remove_file(&d);
            std::fs::write(dir.join(format!("{id}{BASE}")), base).unwrap();
            std::fs::write(dir.join(format!("{id}.model.txt")), list).unwrap();
            let size = |k: &str| check.facts["size_m"][k].as_f64().unwrap() as f32;
            pack.items.push(Item {
                id: id.clone(),
                name: format!("Base human {gender}"),
                kind: ItemKind::Model,
                category: "characters/bodies".into(),
                style: Some(crate::library::Style::Realistic),
                online: None,
                tags: [
                    "human",
                    "character",
                    "body",
                    "person",
                    "base-mesh",
                    gender,
                    if gender == "male" { "man" } else { "woman" },
                    if gender == "male" { "men" } else { "women" },
                ]
                .map(String::from)
                .to_vec(),
                files: vec![format!("{id}.model.txt"), format!("{id}{BASE}")],
                thumbnail: Some(format!("{id}.png")),
                triangles: check.facts["triangles"].as_u64(),
                size_m: Some([size("x"), size("y_up"), size("z")]),
                pivot: expect.pivot,
                open: false,
                shared_uvs: false,
                licence: None,
                source: None,
                moves: Vec::new(),
                views: Vec::new(),
            });
        }
        let text = serde_json::to_string_pretty(&pack).unwrap();
        std::fs::write(dir.join("humans.json"), text + "\n").unwrap();
    }

    /// G3.38: an agent finds the built-in humans, adds one with its credit
    /// and goes on modelling from its quads.
    #[test]
    fn built_in_humans_are_found_added_and_modelled_on() {
        let d = std::env::temp_dir().join(format!("bhippi-humans-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let library = Library::open(None, None);
        for (query, gender) in
            [("male human", "male"), ("man", "male"), ("women", "female"), ("woman", "female")]
        {
            let ids: Vec<_> = library
                .search(query, Some(ItemKind::Model), None)
                .into_iter()
                .filter(|(pack, _)| pack.id == "humans")
                .map(|(_, item)| item.id.as_str())
                .collect();
            assert_eq!(ids, [format!("base-human-{gender}")], "{query}");
        }
        for (id, height) in [("base-human-female", 1.68), ("base-human-male", 1.8)] {
            let hits = library.search("human body", Some(ItemKind::Model), None);
            let (pack, item) = hits.into_iter().find(|(_, i)| i.id == id).unwrap();
            assert!(pack.licence(item).contains("CC0"));
            assert!(!item.open, "{id} must pass the closed mesh check");
            assert!((item.size_m.unwrap()[1] - height).abs() < 0.01);
            let files = crate::library::add(&d, pack, item, id).unwrap();
            let expect = crate::asset_gate::Expect {
                size_m: item.size_m,
                pivot: item.pivot,
                open: item.open,
                ..Default::default()
            };
            let check = crate::asset_gate::check_asset(&d.join(&files[0]), id, &expect).unwrap();
            assert!(check.passed, "{id}: {:?}", check.items);
            assert_eq!(check.facts["triangles"].as_u64(), item.triangles);
            let run = json!({ "file": format!("assets/models/{id}.model.txt"), "commands": ["move_vertex vertex=0 position=[0, 0, 0.1]"], "dry_run": true });
            let tools = crate::asset_tools::AssetTools::default();
            let out = tools.call(&d, "model_run", &run).unwrap();
            let said: serde_json::Value =
                serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap();
            // The body and two eyes.
            assert_eq!(said["mesh"]["faces"], json!(13378 + 2 * 70), "{said}");
        }
        assert!(std::fs::read_to_string(d.join("docs/credits.md")).unwrap().contains("MakeHuman"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
