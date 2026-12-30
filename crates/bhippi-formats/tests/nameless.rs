//! What people make is theirs (owner, 2026-12-29): no maker's name in any
//! file this crate writes.
use bhippi_formats::fbx::FbxVersion;
use bhippi_formats::glb::{Binding, GlbAsset};
use bhippi_formats::glb_scene::{
    Scene, SceneLamp, SceneLight, SceneMaterial, SceneMesh, SceneMotion, SceneNode, SceneView,
};
use bhippi_formats::{alembic, fbx, glb, glb_scene};

fn nameless(what: &str, bytes: &[u8]) {
    let at = bytes.windows(6).position(|w| w.eq_ignore_ascii_case(b"bhippi"));
    let around = |i: usize| &bytes[i.saturating_sub(40)..(i + 40).min(bytes.len())];
    let found = at.map(|i| String::from_utf8_lossy(around(i)).into_owned());
    assert_eq!(found, None, "{what}");
}

#[test]
fn no_file_has_a_makers_name_in_it() {
    let positions = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let (normals, indices) = (vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2]);
    // A vehicle with all that a file can say about one.
    let material = SceneMaterial {
        name: "lamp".into(),
        surface: "glass",
        flakes: 0.5,
        clearcoat: 1.0,
        lamp: Some(SceneLamp { side: "left", gives: vec![("turn", [9.0, 2.0, 0.1])] }),
        ..Default::default()
    };
    let mesh = SceneMesh {
        name: "skin".into(),
        positions: positions.clone(),
        normals: normals.clone(),
        uvs: vec![[0.0; 2]; 3],
        uvs2: Vec::new(),
        indices: indices.clone(),
        material: 0,
    };
    let node = |name: &str, parent, motion| SceneNode {
        name: name.into(),
        parent,
        meshes: vec![mesh.clone()],
        motion,
        ..Default::default()
    };
    let turn = SceneMotion {
        kind: "turn",
        axis: [0.0, 1.0, 0.0],
        range: [-90.0, 90.0],
        name: "Turret".into(),
    };
    let light = SceneLight {
        kind: "spot",
        group: "turn",
        p: vec![[0.5, 0.5, 2.0]],
        r: 0.03,
        dir: [0.0, 0.0, 1.0],
    };
    let scene = Scene {
        name: "tank".into(),
        materials: vec![material],
        nodes: vec![node("body", None, None), node("turret", Some(0), Some(turn))],
        lights: vec![light],
        views: vec![SceneView { name: "Driver".into(), at: [0.0; 3], to: [0.0, 0.0, 1.0] }],
        ..Default::default()
    };
    let scene = glb_scene::write_scene(&scene).unwrap();
    nameless("a scene as .glb", &scene);

    let one = GlbAsset { name: "stool".into(), positions, normals, indices, ..Default::default() };
    nameless("an asset as .glb", &glb::write(&one).unwrap());
    let skin = Binding {
        bones: vec![("hip".into(), None, [0.0; 3])],
        joints: vec![[0; 4]; 3],
        weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        ..Default::default()
    };
    nameless("an asset with bones as .glb", &glb::write_bound(&one, &skin).unwrap());

    // Read back and handed on in the other formats.
    let path = std::env::temp_dir().join(format!("nameless-{}.glb", std::process::id()));
    std::fs::write(&path, &scene).unwrap();
    let model = bhippi_formats::read(&path).unwrap();
    std::fs::remove_file(&path).ok();
    for version in [FbxVersion::V7400, FbxVersion::V7500] {
        nameless("an .fbx", &fbx::write_model(&model, version).unwrap().bytes);
    }
    nameless("an .abc", &alembic::write::write_model(&model, None, 24.0).unwrap().bytes);
}
