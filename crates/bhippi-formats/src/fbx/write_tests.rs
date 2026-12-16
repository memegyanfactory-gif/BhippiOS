//! The FBX writer's tests: what it writes is read back by our own reader
//! and by ufbx (an independent parser), and compared with what went in.

use std::path::PathBuf;

use super::anim::invert;
use super::scene::{self, M4, apply, mul};
use super::*;
use crate::model::{
    Bone, Clip, IDENTITY, Material, Mesh, Model, Morph, MorphChannel, MorphShape, Skin, Texture,
    Track,
};
use crate::pose;

/// A folder of this test's own under the system's temporary folder.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-fbx-write-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A 2×2 picture as a PNG file's bytes, and its pixels.
fn png() -> (Vec<u8>, Vec<u8>) {
    let rgba: Vec<u8> = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 250, 240, 30, 255];
    let mut out = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut out),
        &rgba,
        2,
        2,
        image::ExtendedColorType::Rgba8,
    )
    .unwrap();
    (out, rgba)
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

const POINTS: [[f64; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [1.5, 1.0, 0.0],
    [0.5, 1.8, 0.2],
    [-0.5, 1.0, 0.0],
    [-1.0, 0.0, 0.0],
    [-1.0, -1.0, 0.3],
    [0.0, -1.0, 0.0],
];
/// A pentagon, a quad and a triangle.
const CORNERS: [u32; 12] = [0, 1, 2, 3, 4, 0, 4, 5, 6, 0, 6, 7];
const SIZES: [u32; 3] = [5, 4, 3];

/// A hierarchy with non-ASCII names, a mesh with an n-gon, two UV sets, a
/// colour set and two materials over its polygons, and a second mesh under it.
fn sample_scene(texture_file: &str, content: Vec<u8>) -> FbxScene {
    let ngons = FbxMesh {
        name: "Vielecke 多角形".into(),
        positions: POINTS.to_vec(),
        polygon_vertices: CORNERS.to_vec(),
        polygon_sizes: SIZES.to_vec(),
        normals: Some(FbxLayer {
            values: (0..12).map(|k| unit([0.1 * f64::from(k), 0.2, 1.0])).collect(),
            indices: None,
            mapping: FbxMapping::ByCorner,
        }),
        uv_sets: vec![
            FbxUvSet {
                name: "map1".into(),
                uvs: FbxLayer {
                    values: POINTS.iter().map(|p| [p[0] * 0.25 + 0.5, p[1] * 0.25 + 0.5]).collect(),
                    indices: Some(CORNERS.to_vec()),
                    mapping: FbxMapping::ByCorner,
                },
            },
            FbxUvSet {
                name: "Licht ライト".into(),
                uvs: FbxLayer {
                    values: POINTS.iter().map(|p| [p[1] * 0.1 + 0.3, p[0] * 0.1 + 0.6]).collect(),
                    indices: None,
                    mapping: FbxMapping::ByVertex,
                },
            },
        ],
        color_sets: vec![FbxColorSet {
            name: "Farbe".into(),
            colors: FbxLayer {
                values: (0..12).map(|k| [f64::from(k) / 12.0, 0.5, 0.25, 1.0]).collect(),
                indices: None,
                mapping: FbxMapping::ByCorner,
            },
        }],
        polygon_materials: vec![0, 1, 1],
        skin: None,
    };
    let quad = FbxMesh {
        name: "Viereck".into(),
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        polygon_vertices: vec![0, 1, 2, 3],
        polygon_sizes: vec![4],
        normals: Some(FbxLayer {
            values: vec![[0.0, 0.0, 1.0]; 4],
            indices: None,
            mapping: FbxMapping::ByVertex,
        }),
        uv_sets: vec![FbxUvSet {
            name: "map1".into(),
            uvs: FbxLayer {
                values: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                indices: None,
                mapping: FbxMapping::ByVertex,
            },
        }],
        ..FbxMesh::default()
    };
    FbxScene {
        nodes: vec![
            FbxNode {
                name: "Wurzel Ünïcode 根".into(),
                translation: [1.0, 2.0, 3.0],
                rotation: [0.0, 90.0, 0.0],
                scale: [2.0, 2.0, 2.0],
                ..FbxNode::default()
            },
            FbxNode {
                name: "Körper 体".into(),
                parent: Some(0),
                translation: [0.0, 1.0, 0.0],
                rotation: [30.0, 0.0, 0.0],
                kind: FbxNodeKind::Mesh(0),
                materials: vec![0, 1],
                ..FbxNode::default()
            },
            FbxNode {
                name: "Лист".into(),
                parent: Some(1),
                translation: [0.5, 0.0, 0.0],
                rotation: [10.0, 20.0, 45.0],
                scale: [1.0, 2.0, 1.0],
                kind: FbxNodeKind::Mesh(1),
                materials: vec![1],
                ..FbxNode::default()
            },
            FbxNode { name: "leer".into(), ..FbxNode::default() },
            // Under an unevenly scaled parent, keeping its own shape.
            FbxNode {
                name: "eigen".into(),
                parent: Some(2),
                translation: [0.0, 3.0, 1.0],
                rotation: [0.0, 0.0, 30.0],
                scale: [1.5, 1.0, 1.0],
                inherit: FbxInherit::NoParentScale,
                ..FbxNode::default()
            },
        ],
        meshes: vec![ngons, quad],
        materials: vec![
            FbxMaterial {
                name: "Rot ルージュ".into(),
                diffuse: [0.9, 0.1, 0.2],
                shininess: 30.0,
                textures: vec![FbxTextureSlot { property: "DiffuseColor".into(), texture: 0 }],
                ..FbxMaterial::default()
            },
            FbxMaterial {
                name: "Blau".into(),
                diffuse: [0.1, 0.2, 0.9],
                metallic: 0.5,
                ..FbxMaterial::default()
            },
        ],
        textures: vec![FbxTexture {
            name: "Holz 木".into(),
            file_name: texture_file.into(),
            relative_file_name: "holz.png".into(),
            content,
        }],
        clips: Vec::new(),
        unit_scale_factor: 100.0,
    }
}

/// The world transform a node of `scene` should have: for nodes that
/// take everything from their parent, the plain product down the tree.
fn expected_world(scene: &FbxScene, node: usize) -> M4 {
    let n = &scene.nodes[node];
    let local = node_matrix(n.translation, n.rotation, n.scale);
    let world = match n.parent {
        Some(p) if n.inherit == FbxInherit::Full => mul(&expected_world(scene, p), &local),
        Some(_) => node_world(scene, node),
        None => local,
    };
    close_matrix(&world, &node_world(scene, node), 1e-12, "the writer's own world");
    world
}

/// Where a normal ends up under `world` (its inverse transpose), normalised.
fn expected_normal(world: &M4, n: [f64; 3]) -> [f64; 3] {
    let inv = invert(world);
    unit([0, 1, 2].map(|r| inv[r][0] * n[0] + inv[r][1] * n[1] + inv[r][2] * n[2]))
}

fn close_matrix(a: &M4, b: &M4, tolerance: f64, what: &str) {
    for c in 0..4 {
        for r in 0..4 {
            assert!((a[c][r] - b[c][r]).abs() <= tolerance, "{what}: {a:?} != {b:?}");
        }
    }
}

fn close3(a: [f32; 3], b: [f64; 3], tolerance: f64, what: &str) {
    for k in 0..3 {
        assert!((f64::from(a[k]) - b[k]).abs() <= tolerance, "{what}: {a:?} != {b:?}");
    }
}

/// ufbx's 3×4 matrix as ours.
fn from_ufbx(m: &ufbx::Matrix) -> M4 {
    [
        [m.m00, m.m10, m.m20, 0.0],
        [m.m01, m.m11, m.m21, 0.0],
        [m.m02, m.m12, m.m22, 0.0],
        [m.m03, m.m13, m.m23, 1.0],
    ]
}

/// Test 1: write, read with our own reader, compare the node tree, the
/// transforms, the geometry as the file holds it (n-gons, every UV set,
/// colours, material slots) and the model the reader builds from it.
#[test]
fn scene_round_trips_through_our_reader() {
    let dir = temp_dir("ours");
    let (png_bytes, pixels) = png();
    std::fs::write(dir.join("holz.png"), &png_bytes).unwrap();
    let texture_file = dir.join("holz.png").to_string_lossy().into_owned();
    let scene = sample_scene(&texture_file, Vec::new());
    let bytes = write_scene(&scene, FbxVersion::V7400).unwrap();

    // The file as records.
    let (version, root) = parse(&bytes).unwrap();
    assert_eq!(version, 7400);
    let read = scene::Scene::new(&root);
    assert!(!read.has_duplicates());

    // The node tree: names, parents, world transforms.
    let key_of = |name: &str| {
        let mut keys = read
            .order
            .iter()
            .filter(|k| read.objects[*k].class == "Model" && read.objects[*k].name == name);
        let key = keys.next().unwrap_or_else(|| panic!("node {name} is missing"));
        assert!(keys.next().is_none(), "node {name} is there twice");
        key.clone()
    };
    let models = read.order.iter().filter(|k| read.objects[*k].class == "Model").count();
    assert_eq!(models, scene.nodes.len());
    for (i, node) in scene.nodes.iter().enumerate() {
        let key = key_of(&node.name);
        let parent = read.parent_model(&key).map(|p| read.objects[p].name.clone());
        assert_eq!(parent, node.parent.map(|p| scene.nodes[p].name.clone()), "{}", node.name);
        close_matrix(&read.world(&key, 0), &expected_world(&scene, i), 1e-9, &node.name);
        let subtype = match node.kind {
            FbxNodeKind::Null => "Null",
            FbxNodeKind::Bone => "LimbNode",
            FbxNodeKind::Mesh(_) => "Mesh",
        };
        assert_eq!(read.objects[&key].subtype, subtype);
    }

    // The geometry, exactly as written.
    assert_eq!(counts(&bytes).unwrap(), Counts { meshes: 2, vertices: 12, faces: 4 });
    let geometries = read.mesh_geometries();
    let geo = read.objects[geometries[0]].node;
    assert_eq!(read.objects[geometries[0]].name, "Vielecke 多角形");
    assert_eq!(geo.child_floats("Vertices"), POINTS.as_flattened());
    let index = geo.child_ints("PolygonVertexIndex");
    let polygons = scene::polygons(&index);
    assert_eq!(polygons.iter().map(|p| p.len() as u32).collect::<Vec<_>>(), SIZES);
    // Each polygon's last corner is written as -(index + 1).
    for p in &polygons {
        assert!(index[p.end - 1] < 0);
        assert!(index[p.start..p.end - 1].iter().all(|&v| v >= 0));
    }
    let corners: Vec<u32> =
        index.iter().map(|&v| if v < 0 { !v as u32 } else { v as u32 }).collect();
    assert_eq!(corners, CORNERS);
    let mesh = &scene.meshes[0];
    let normals = geo.child("LayerElementNormal").unwrap();
    assert_eq!(normals.child_str("MappingInformationType"), Some("ByPolygonVertex"));
    assert_eq!(
        normals.child_floats("Normals"),
        mesh.normals.as_ref().unwrap().values.as_flattened()
    );
    let uv_sets: Vec<_> = geo.children_named("LayerElementUV").collect();
    assert_eq!(uv_sets.len(), 2);
    for (read_set, set) in uv_sets.iter().zip(&mesh.uv_sets) {
        assert_eq!(read_set.child_str("Name"), Some(set.name.as_str()));
        assert_eq!(read_set.child_floats("UV"), set.uvs.values.as_flattened());
    }
    assert_eq!(uv_sets[0].child_str("ReferenceInformationType"), Some("IndexToDirect"));
    assert_eq!(uv_sets[0].child_ints("UVIndex"), CORNERS.map(i64::from));
    assert_eq!(uv_sets[1].child_str("MappingInformationType"), Some("ByVertice"));
    let colors = geo.child("LayerElementColor").unwrap();
    assert_eq!(colors.child_str("Name"), Some("Farbe"));
    assert_eq!(colors.child_floats("Colors"), mesh.color_sets[0].colors.values.as_flattened());
    let materials = geo.child("LayerElementMaterial").unwrap();
    assert_eq!(materials.child_str("MappingInformationType"), Some("ByPolygon"));
    assert_eq!(materials.child_ints("Materials"), vec![0, 1, 1]);
    // Layer 0 lists all four kinds; layer 1 the second UV set.
    let layers: Vec<_> = geo.children_named("Layer").collect();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].children_named("LayerElement").count(), 4);
    assert_eq!(layers[1].children_named("LayerElement").count(), 1);

    // The model our reader builds: one mesh per node and material slot.
    let path = dir.join("scene.fbx");
    std::fs::write(&path, &bytes).unwrap();
    let model = crate::read(&path).unwrap();
    assert!(model.warnings.is_empty(), "{:?}", model.warnings);
    let found: Vec<(&str, Option<&str>, usize, usize)> = model
        .meshes
        .iter()
        .map(|m| {
            (
                m.name.as_str(),
                m.material.map(|i| model.materials[i].name.as_str()),
                m.positions.len(),
                m.indices.len() / 3,
            )
        })
        .collect();
    assert_eq!(
        found,
        vec![
            ("Körper 体", Some("Rot ルージュ"), 5, 3),
            ("Körper 体", Some("Blau"), 7, 3),
            ("Лист", Some("Blau"), 4, 2),
        ]
    );
    assert_eq!((model.stats.faces, model.stats.quads, model.stats.triangles), (4, 2, 8));
    // Corner by corner: position, normal and first UV set (V flipped by the reader).
    let world = expected_world(&scene, 1);
    let mut corner = 0;
    for m in &model.meshes[..2] {
        for v in 0..m.positions.len() {
            let point = CORNERS[corner] as usize;
            close3(m.positions[v], apply(&world, POINTS[point]), 1e-5, "position");
            let n = mesh.normals.as_ref().unwrap().values[corner];
            close3(m.normals[v], expected_normal(&world, n), 1e-5, "normal");
            let uv = mesh.uv_sets[0].uvs.values[point];
            assert!((f64::from(m.uvs[v][0]) - uv[0]).abs() < 1e-6);
            assert!((f64::from(m.uvs[v][1]) - (1.0 - uv[1])).abs() < 1e-6);
            corner += 1;
        }
    }
    assert_eq!(corner, 12);
    let world = expected_world(&scene, 2);
    for (v, p) in scene.meshes[1].positions.iter().enumerate() {
        close3(model.meshes[2].positions[v], apply(&world, *p), 1e-5, "quad position");
        close3(
            model.meshes[2].normals[v],
            expected_normal(&world, [0.0, 0.0, 1.0]),
            1e-5,
            "normal",
        );
    }
    // Materials and the texture one of them names.
    let red = &model.materials[model.meshes[0].material.unwrap()];
    close3([red.base_color[0], red.base_color[1], red.base_color[2]], [0.9, 0.1, 0.2], 1e-6, "red");
    assert!((red.roughness - 0.25).abs() < 1e-6, "{}", red.roughness);
    let picture = &model.textures[red.base_color_texture.expect("the texture is found")];
    assert_eq!((picture.width, picture.height), (2, 2));
    assert_eq!(picture.rgba, pixels);
    let blue = &model.materials[model.meshes[1].material.unwrap()];
    assert_eq!(blue.base_color_texture, None);
    assert!((blue.metallic - 0.5).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Test 2: the same scene read by ufbx, in both file versions, with the
/// texture embedded.
#[test]
fn scene_is_read_by_ufbx() {
    let (png_bytes, _) = png();
    let scene = sample_scene("C:/textures/holz.png", png_bytes.clone());
    for version in [FbxVersion::V7400, FbxVersion::V7500] {
        let bytes = write_scene(&scene, version).unwrap();
        let read = ufbx::load_memory(&bytes, ufbx::LoadOpts::default())
            .unwrap_or_else(|e| panic!("ufbx refuses the file: {e:?}"));
        assert_eq!(read.metadata.version, version.number());
        assert!(!read.metadata.ascii);
        assert!((read.settings.unit_meters - 1.0).abs() < 1e-12);
        let (axes, want) = (read.settings.axes, ufbx::CoordinateAxes::right_handed_y_up());
        assert!(axes.right == want.right && axes.up == want.up && axes.front == want.front);
        // The node tree (ufbx adds a root node of its own).
        assert_eq!(read.nodes.len(), scene.nodes.len() + 1);
        let node_of = |name: &str| {
            let mut found = read.nodes.iter().filter(|n| n.element.name == name);
            let node = found.next().unwrap_or_else(|| panic!("ufbx has no node {name}"));
            assert!(found.next().is_none());
            node
        };
        for (i, node) in scene.nodes.iter().enumerate() {
            let got = node_of(&node.name);
            let parent = got.parent.as_ref().expect("a parent");
            match node.parent {
                Some(p) => assert!(parent.element.name == scene.nodes[p].name.as_str()),
                None => assert!(parent.is_root),
            }
            let t = got.local_transform.translation;
            let s = got.local_transform.scale;
            for k in 0..3 {
                assert!(([t.x, t.y, t.z][k] - node.translation[k]).abs() < 1e-9);
                assert!(([s.x, s.y, s.z][k] - node.scale[k]).abs() < 1e-9);
            }
            close_matrix(
                &from_ufbx(&got.node_to_world),
                &expected_world(&scene, i),
                1e-9,
                &node.name,
            );
        }
        assert!(node_of("Wurzel Ünïcode 根").mesh.is_none());

        // The n-gon mesh: counts, polygons, every layer corner by corner.
        let want = &scene.meshes[0];
        let node = node_of("Körper 体");
        let mesh = node.mesh.as_ref().expect("a mesh");
        assert!(mesh.element.name == "Vielecke 多角形");
        assert_eq!((mesh.num_vertices, mesh.num_faces, mesh.num_indices), (8, 3, 12));
        assert_eq!(mesh.num_triangles, 3 + 2 + 1);
        let sizes: Vec<u32> = mesh.faces.iter().map(|f| f.num_indices).collect();
        assert_eq!(sizes, SIZES);
        assert_eq!(&*mesh.vertex_indices, &CORNERS[..]);
        assert_eq!(&*mesh.face_material, &[0u32, 1, 1][..]);
        assert_eq!(mesh.uv_sets.len(), 2);
        assert_eq!(mesh.color_sets.len(), 1);
        assert!(mesh.uv_sets[0].name == "map1");
        assert!(mesh.uv_sets[1].name == "Licht ライト");
        assert!(mesh.color_sets[0].name == "Farbe");
        for (corner, &point) in CORNERS.iter().enumerate() {
            let point = point as usize;
            let p = mesh.vertex_position[corner];
            assert_eq!([p.x, p.y, p.z], POINTS[point]);
            let n = mesh.vertex_normal[corner];
            assert_eq!([n.x, n.y, n.z], want.normals.as_ref().unwrap().values[corner]);
            let uv = mesh.uv_sets[0].vertex_uv[corner];
            assert_eq!([uv.x, uv.y], want.uv_sets[0].uvs.values[point]);
            let uv = mesh.uv_sets[1].vertex_uv[corner];
            assert_eq!([uv.x, uv.y], want.uv_sets[1].uvs.values[point]);
            let c = mesh.color_sets[0].vertex_color[corner];
            assert_eq!([c.x, c.y, c.z, c.w], want.color_sets[0].colors.values[corner]);
        }
        // Materials by slot, and the texture with its embedded file.
        let names: Vec<&str> = node.materials.iter().map(|m| m.element.name.as_ref()).collect();
        assert_eq!(names, ["Rot ルージュ", "Blau"]);
        let red = &node.materials[0];
        let d = red.fbx.diffuse_color.value_vec4;
        assert_eq!([d.x, d.y, d.z], [0.9, 0.1, 0.2]);
        assert_eq!(red.textures.len(), 1);
        assert!(red.textures[0].material_prop == "DiffuseColor");
        let texture = &red.textures[0].texture;
        assert!(texture.element.name == "Holz 木");
        assert!(texture.relative_filename == "holz.png");
        assert!(texture.absolute_filename == "C:/textures/holz.png");
        assert_eq!(&*texture.content, &png_bytes[..]);
        assert!(node.materials[1].textures.is_empty());
        // The second mesh under the first.
        let quad = node_of("Лист").mesh.as_ref().expect("a mesh");
        assert_eq!((quad.num_vertices, quad.num_faces), (4, 1));
        assert_eq!(quad.faces[0].num_indices, 4);
        let names: Vec<&str> =
            node_of("Лист").materials.iter().map(|m| m.element.name.as_ref()).collect();
        assert_eq!(names, ["Blau"]);
    }
}

/// Two bones, a strip of two quads skinned to them, and a clip that moves
/// the first bone and turns the second.
fn rig_scene() -> FbxScene {
    let positions: Vec<[f64; 3]> = vec![
        [-0.5, 0.0, 0.0],
        [0.5, 0.0, 0.0],
        [0.5, 1.0, 0.0],
        [-0.5, 1.0, 0.1],
        [0.5, 2.0, 0.0],
        [-0.5, 2.0, 0.0],
    ];
    let hip = node_matrix([0.0, 1.0, 0.0], [0.0; 3], [1.0; 3]);
    let knee = mul(&hip, &node_matrix([0.0, 1.0, 0.0], [0.0; 3], [1.0; 3]));
    let cluster = |node: usize, world: &M4, indices: Vec<u32>, weights: Vec<f64>| FbxCluster {
        node,
        indices,
        weights,
        transform: invert(world),
        transform_link: *world,
    };
    FbxScene {
        nodes: vec![
            FbxNode {
                name: "Hüfte".into(),
                translation: [0.0, 1.0, 0.0],
                kind: FbxNodeKind::Bone,
                ..FbxNode::default()
            },
            FbxNode {
                name: "Knie".into(),
                parent: Some(0),
                translation: [0.0, 1.0, 0.0],
                kind: FbxNodeKind::Bone,
                ..FbxNode::default()
            },
            FbxNode { name: "Haut".into(), kind: FbxNodeKind::Mesh(0), ..FbxNode::default() },
        ],
        meshes: vec![FbxMesh {
            name: "Haut".into(),
            positions,
            polygon_vertices: vec![0, 1, 2, 3, 3, 2, 4, 5],
            polygon_sizes: vec![4, 4],
            skin: Some(FbxSkin {
                clusters: vec![
                    cluster(0, &hip, vec![0, 1, 2, 3], vec![1.0, 1.0, 0.5, 0.5]),
                    cluster(1, &knee, vec![2, 3, 4, 5], vec![0.5, 0.5, 1.0, 1.0]),
                ],
                dual_quaternion: Vec::new(),
            }),
            ..FbxMesh::default()
        }],
        clips: vec![FbxClip {
            name: "Beugen 曲げ".into(),
            duration: 1.0,
            channels: vec![
                FbxChannel {
                    node: 0,
                    property: FbxProperty::Translation,
                    times: vec![0.0, 0.5, 1.0],
                    values: vec![[0.0, 1.0, 0.0], [0.5, 1.0, 0.0], [1.0, 1.0, 0.0]],
                },
                FbxChannel {
                    node: 1,
                    property: FbxProperty::Rotation,
                    times: vec![0.0, 0.5, 1.0],
                    values: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 45.0], [0.0, 0.0, 90.0]],
                },
            ],
        }],
        ..FbxScene::default()
    }
}

/// The knee's world transform and the strip's last point half way through
/// the rig's clip.
fn rig_at_half() -> (M4, [f64; 3]) {
    let hip = node_matrix([0.5, 1.0, 0.0], [0.0; 3], [1.0; 3]);
    let knee = mul(&hip, &node_matrix([0.0, 1.0, 0.0], [0.0, 0.0, 45.0], [1.0; 3]));
    let bind = node_matrix([0.0, 2.0, 0.0], [0.0; 3], [1.0; 3]);
    (knee, apply(&mul(&knee, &invert(&bind)), [-0.5, 2.0, 0.0]))
}

/// Skin clusters and animation curves, through our own reader.
#[test]
fn skin_and_animation_round_trip_through_our_reader() {
    let dir = temp_dir("rig");
    let path = dir.join("rig.fbx");
    std::fs::write(&path, write_scene(&rig_scene(), FbxVersion::V7400).unwrap()).unwrap();
    let model = crate::read(&path).unwrap();
    assert!(model.warnings.is_empty(), "{:?}", model.warnings);
    let names: Vec<(&str, bool)> = model.bones.iter().map(|b| (b.name.as_str(), b.joint)).collect();
    assert_eq!(names, [("Hüfte", true), ("Haut", false), ("Knie", true)]);
    assert_eq!(model.bones.iter().filter(|b| b.joint).count(), 2);
    assert_eq!(model.clips.len(), 1);
    let clip = &model.clips[0];
    assert_eq!(clip.name, "Beugen 曲げ");
    assert!((clip.duration - 1.0).abs() < 1e-6);
    let mesh = &model.meshes[0];
    let skin = mesh.skin.as_ref().expect("a skin");
    assert!(skin.skinned);
    assert_eq!(
        skin.bones.iter().map(|&b| model.bones[b].name.as_str()).collect::<Vec<_>>(),
        ["Hüfte", "Knie"]
    );
    // No normals or UVs: one vertex per control point, in order.
    assert_eq!(mesh.positions.len(), 6);
    assert_eq!((skin.joints[2], skin.weights[2]), ([0, 1, 0, 0], [0.5, 0.5, 0.0, 0.0]));
    assert_eq!((skin.joints[5], skin.weights[5]), ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    // Half way: the knee where the curves put it, the strip's end with it.
    let (knee, end) = rig_at_half();
    let worlds = pose::bone_worlds(&model, Some(clip), 0.5);
    close_matrix(&worlds[2].map(|c| c.map(f64::from)), &knee, 1e-5, "knee");
    let (posed, _) = pose::skin_mesh(mesh, &worlds).expect("posed");
    close3(posed[5], end, 1e-5, "the strip's end");
    // At rest it is as written.
    let (rest, _) = pose::skin_mesh(mesh, &pose::bone_worlds(&model, None, 0.0)).unwrap();
    close3(rest[5], [-0.5, 2.0, 0.0], 1e-6, "rest");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Skin clusters and animation curves, through ufbx.
#[test]
fn skin_and_animation_are_read_by_ufbx() {
    let bytes = write_scene(&rig_scene(), FbxVersion::V7400).unwrap();
    let read = ufbx::load_memory(&bytes, ufbx::LoadOpts::default()).unwrap();
    let bones: Vec<&str> =
        read.nodes.iter().filter(|n| n.bone.is_some()).map(|n| n.element.name.as_ref()).collect();
    assert_eq!(bones, ["Hüfte", "Knie"]);
    let mesh = read.meshes.iter().next().expect("a mesh");
    assert_eq!(mesh.skin_deformers.len(), 1);
    let skin = &mesh.skin_deformers[0];
    assert_eq!(skin.skinning_method, ufbx::SkinningMethod::Linear);
    assert_eq!(skin.clusters.len(), 2);
    let knee_cluster = &skin.clusters[1];
    assert!(knee_cluster.bone_node.as_ref().unwrap().element.name == "Knie");
    assert_eq!(&*knee_cluster.vertices, &[2u32, 3, 4, 5][..]);
    assert_eq!(&*knee_cluster.weights, &[0.5, 0.5, 1.0, 1.0][..]);
    close_matrix(
        &from_ufbx(&knee_cluster.bind_to_world),
        &node_matrix([0.0, 2.0, 0.0], [0.0; 3], [1.0; 3]),
        1e-12,
        "bind",
    );
    assert_eq!(read.poses.len(), 1);
    assert!(read.poses[0].is_bind_pose);
    assert_eq!(read.anim_stacks.len(), 1);
    let stack = &read.anim_stacks[0];
    assert!(stack.element.name == "Beugen 曲げ");
    assert!((stack.time_begin, stack.time_end) == (0.0, 1.0));
    let posed = ufbx::evaluate_scene(
        &read,
        &stack.anim,
        0.5,
        ufbx::EvaluateOpts { evaluate_skinning: true, ..Default::default() },
    )
    .unwrap();
    let (knee, end) = rig_at_half();
    let node = posed.nodes.iter().find(|n| n.element.name == "Knie").unwrap();
    close_matrix(&from_ufbx(&node.node_to_world), &knee, 1e-6, "knee");
    let skinned = posed.meshes.iter().next().unwrap();
    let p = skinned.skinned_position.values[5];
    let node = posed.nodes.iter().find(|n| n.element.name == "Haut").unwrap();
    let p = if skinned.skinned_is_local {
        ufbx::transform_position(&node.geometry_to_world, p)
    } else {
        p
    };
    for (got, want) in [p.x, p.y, p.z].into_iter().zip(end) {
        assert!((got - want).abs() < 1e-6, "{p:?} != {end:?}");
    }
}

fn translate(x: f32, y: f32, z: f32) -> [[f32; 4]; 4] {
    let mut m = IDENTITY;
    m[3] = [x, y, z, 1.0];
    m
}

/// A model as a reader would hand it over: a root conversion (half
/// size), bones with world transforms, a plain mesh, a skinned mesh, a
/// mesh that follows one bone, a textured material, a clip and a blend
/// shape (which the writer does not write).
fn sample_model() -> Model {
    let half =
        [[0.5, 0.0, 0.0, 0.0], [0.0, 0.5, 0.0, 0.0], [0.0, 0.0, 0.5, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let rests = [translate(0.0, 1.0, 0.0), translate(0.0, 2.0, 0.0)];
    let shown = |m: &[[f32; 4]; 4], p: [f32; 3]| {
        crate::model::transform_point(&crate::model::mul(&half, m), p)
    };
    let bind: Vec<[f32; 3]> =
        vec![[-0.5, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 1.0, 0.5], [-0.5, 2.0, 0.0], [0.5, 2.0, 0.0]];
    let up = [0.0, 0.0, 1.0];
    let (_, pixels) = png();
    let turn = |degrees: f32| {
        let half = degrees.to_radians() / 2.0;
        [0.0, 0.0, half.sin(), half.cos()]
    };
    let mut model = Model {
        root: half,
        bones: vec![
            Bone {
                name: "Wurzel".into(),
                parent: None,
                rest: rests[0],
                inherit: false,
                joint: true,
            },
            Bone {
                name: "Spitze 先".into(),
                parent: Some(0),
                rest: rests[1],
                inherit: false,
                joint: true,
            },
        ],
        materials: vec![
            Material {
                name: "Müll".into(),
                base_color: [0.25, 0.5, 0.75, 1.0],
                base_color_texture: Some(0),
                metallic: 0.25,
                roughness: 0.5,
                emissive: [0.0; 3],
                ..Default::default()
            },
            Material { name: "Zwei".into(), ..Material::default() },
        ],
        textures: vec![Texture { width: 2, height: 2, rgba: pixels }],
        meshes: vec![
            Mesh {
                name: "Fläche".into(),
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![up; 4],
                uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.25], [0.0, 0.0]],
                indices: vec![0, 1, 2, 0, 2, 3],
                material: Some(0),
                ..Mesh::default()
            },
            Mesh {
                name: "Haut".into(),
                positions: bind.iter().map(|&p| shown(&IDENTITY, p)).collect(),
                normals: vec![up; 5],
                indices: vec![0, 1, 2, 2, 4, 3],
                material: Some(1),
                skin: Some(Skin {
                    bones: vec![0, 1],
                    inverse_bind: vec![translate(0.0, -1.0, 0.0), translate(0.0, -2.0, 0.0)],
                    joints: vec![
                        [0, 0, 0, 0],
                        [0, 0, 0, 0],
                        [0, 1, 0, 0],
                        [1, 0, 0, 0],
                        [1, 0, 0, 0],
                    ],
                    weights: vec![
                        [1.0, 0.0, 0.0, 0.0],
                        [1.0, 0.0, 0.0, 0.0],
                        [0.25, 0.75, 0.0, 0.0],
                        [1.0, 0.0, 0.0, 0.0],
                        [1.0, 0.0, 0.0, 0.0],
                    ],
                    bind_positions: bind.clone(),
                    bind_normals: vec![up; 5],
                    dual_quaternion: Vec::new(),
                    skinned: true,
                }),
                morphs: vec![Morph {
                    channel: 0,
                    shapes: vec![MorphShape {
                        at: 1.0,
                        indices: vec![2],
                        positions: vec![[0.0, 0.0, 1.0]],
                        normals: Vec::new(),
                    }],
                }],
                ..Mesh::default()
            },
            Mesh {
                name: "Starr".into(),
                positions: bind[..3].iter().map(|&p| shown(&rests[1], p)).collect(),
                normals: vec![up; 3],
                indices: vec![0, 1, 2],
                skin: Some(Skin {
                    bones: vec![1],
                    inverse_bind: vec![IDENTITY],
                    joints: vec![[0; 4]; 3],
                    weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
                    bind_positions: bind[..3].to_vec(),
                    bind_normals: vec![up; 3],
                    dual_quaternion: Vec::new(),
                    skinned: false,
                }),
                ..Mesh::default()
            },
        ],
        morph_channels: vec![MorphChannel { name: "Beule".into(), weight: 0.0 }],
        clips: vec![Clip {
            name: "Winken".into(),
            duration: 1.0,
            // World transforms per key (the bones do not inherit).
            tracks: vec![Track {
                bone: 1,
                times: vec![0.0, 0.5, 1.0],
                translation: vec![[0.0, 2.0, 0.0], [0.5, 2.0, 0.0], [1.0, 2.5, 0.0]],
                rotation: vec![turn(0.0), turn(45.0), turn(90.0)],
                scale: vec![[1.0; 3]; 3],
                matrices: Vec::new(),
            }],
            weights: Vec::new(),
        }],
        ..Model::default()
    };
    model.finish(0);
    model
}

/// Every triangle corner of a mesh, posed by `worlds`.
fn posed_corners(mesh: &Mesh, worlds: &[[[f32; 4]; 4]]) -> Vec<[f32; 3]> {
    let posed = pose::skin_mesh(mesh, worlds);
    let points = posed.as_ref().map_or(&mesh.positions, |p| &p.0);
    mesh.indices.iter().map(|&i| points[i as usize]).collect()
}

/// The viewer's model through the writer and back through our reader:
/// meshes, materials, texture, skin and clip; and the note on what is left out.
#[test]
fn model_round_trips_through_our_reader() {
    let dir = temp_dir("model");
    let model = sample_model();
    let written = write_model(&model, FbxVersion::V7400).unwrap();
    assert_eq!(written.not_written, ["blend shapes were not written (1 channels on 1 meshes)"]);
    let path = dir.join("model.fbx");
    std::fs::write(&path, &written.bytes).unwrap();
    let back = crate::read(&path).unwrap();
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!(back.root, IDENTITY);
    assert_eq!(back.meshes.len(), model.meshes.len());
    for (a, b) in model.meshes.iter().zip(&back.meshes) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.positions.len(), b.positions.len(), "{}", a.name);
        assert_eq!(a.indices.len(), b.indices.len(), "{}", a.name);
        assert_eq!(
            a.material.map(|m| model.materials[m].name.as_str()),
            b.material.map(|m| back.materials[m].name.as_str())
        );
        assert_eq!(a.skin.as_ref().map(|s| s.skinned), b.skin.as_ref().map(|s| s.skinned));
        for (&i, &j) in a.indices.iter().zip(&b.indices) {
            let (i, j) = (i as usize, j as usize);
            close3(b.positions[j], a.positions[i].map(f64::from), 1e-6, &a.name);
            close3(b.normals[j], a.normals[i].map(f64::from), 1e-6, &a.name);
            assert_eq!(a.uvs.get(i), b.uvs.get(j), "{}", a.name);
        }
    }
    let (a, b) = (&model.materials[0], &back.materials[back.meshes[0].material.unwrap()]);
    assert_eq!(a.name, b.name);
    for k in 0..3 {
        assert!((a.base_color[k] - b.base_color[k]).abs() < 1e-6);
    }
    assert!((a.roughness - b.roughness).abs() < 1e-6 && (a.metallic - b.metallic).abs() < 1e-6);
    assert_eq!(back.textures[b.base_color_texture.unwrap()], model.textures[0]);
    // Bones (the skinned and the following mesh's nodes come back as
    // plain bones of their own) and the clip, posed at several moments.
    assert_eq!(back.bones.iter().filter(|b| b.joint).count(), 2);
    assert_eq!(back.clips.len(), 1);
    assert_eq!(back.clips[0].name, "Winken");
    assert!((back.clips[0].duration - 1.0).abs() < 1e-6);
    for time in [0.0, 0.25, 0.5, 1.0] {
        let before = pose::bone_worlds(&model, Some(&model.clips[0]), time);
        let after = pose::bone_worlds(&back, Some(&back.clips[0]), time);
        for (i, bone) in model.bones.iter().enumerate() {
            let j = back.bones.iter().position(|b| b.name == bone.name).unwrap();
            // Between keys the model turns the shortest way and the file's
            // angles run straight: the same here, a turn about one axis.
            close_matrix(
                &after[j].map(|c| c.map(f64::from)),
                &before[i].map(|c| c.map(f64::from)),
                1e-5,
                &bone.name,
            );
        }
        for (a, b) in model.meshes.iter().zip(&back.meshes) {
            for (p, q) in posed_corners(a, &before).into_iter().zip(posed_corners(b, &after)) {
                close3(q, p.map(f64::from), 1e-5, &a.name);
            }
        }
    }
    // The moving mesh did move.
    let rest = posed_corners(&back.meshes[2], &pose::bone_worlds(&back, None, 0.0));
    let end = posed_corners(&back.meshes[2], &pose::bone_worlds(&back, Some(&back.clips[0]), 1.0));
    assert!((rest[0][0] - end[0][0]).abs() > 0.1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The model's file read by ufbx: the same meshes, bones, skin and clip.
#[test]
fn model_is_read_by_ufbx() {
    let model = sample_model();
    let written = write_model(&model, FbxVersion::V7500).unwrap();
    let read = ufbx::load_memory(&written.bytes, ufbx::LoadOpts::default()).unwrap();
    assert_eq!(read.meshes.len(), 3);
    for (mesh, want) in read.meshes.iter().zip(&model.meshes) {
        assert_eq!(mesh.num_vertices, want.positions.len());
        assert_eq!(mesh.num_faces, want.indices.len() / 3);
        assert_eq!(mesh.num_triangles, want.indices.len() / 3);
    }
    // World positions of every mesh corner are the model's.
    for want in &model.meshes {
        let node = read.nodes.iter().find(|n| n.element.name == want.name.as_str()).unwrap();
        let mesh = node.mesh.as_ref().unwrap();
        for (corner, &v) in want.indices.iter().enumerate() {
            let p = ufbx::transform_position(&node.geometry_to_world, mesh.vertex_position[corner]);
            let w = want.positions[v as usize];
            for (got, want) in [p.x, p.y, p.z].into_iter().zip(w) {
                assert!((got - f64::from(want)).abs() < 1e-6, "{p:?} != {w:?}");
            }
        }
    }
    assert_eq!(read.nodes.iter().filter(|n| n.bone.is_some()).count(), 2);
    assert_eq!(read.skin_deformers.len(), 1);
    assert_eq!(read.skin_deformers[0].clusters.len(), 2);
    assert_eq!(read.anim_stacks.len(), 1);
    assert!(read.anim_stacks[0].element.name == "Winken");
    assert_eq!(read.materials.len(), 2);
    assert_eq!(read.textures.len(), 1);
    assert!(read.textures[0].content.starts_with(b"\x89PNG"));
    // The following mesh hangs under its bone.
    let rigid = read.nodes.iter().find(|n| n.element.name == "Starr").unwrap();
    assert!(rigid.parent.as_ref().unwrap().element.name == "Spitze 先");
}

/// Test 4: the same input gives the same bytes, however often and in
/// whichever order it is written.
#[test]
fn writing_is_deterministic() {
    let (png_bytes, _) = png();
    for version in [FbxVersion::V7400, FbxVersion::V7500] {
        let first = write_scene(&sample_scene("a/holz.png", png_bytes.clone()), version).unwrap();
        let rig = write_scene(&rig_scene(), version).unwrap();
        let model = write_model(&sample_model(), version).unwrap();
        for _ in 0..3 {
            let again = write_scene(&sample_scene("a/holz.png", png_bytes.clone()), version);
            assert!(again.unwrap() == first, "the scene's bytes changed");
            assert!(write_scene(&rig_scene(), version).unwrap() == rig, "the rig's bytes changed");
            assert!(write_model(&sample_model(), version).unwrap() == model);
        }
        // The fixed stamp, and ids counted from the same start.
        let (_, root) = parse(&first).unwrap();
        assert_eq!(root.child_str("CreationTime"), Some("1970-01-01 10:00:00:000"));
        let ids: Vec<i64> = root
            .child("Objects")
            .unwrap()
            .children
            .iter()
            .filter_map(|o| o.values.first().and_then(node::Value::as_i64))
            .collect();
        assert!(ids.iter().all(|&id| id > 1_000_000 && id < 1_000_100), "{ids:?}");
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
    }
}

/// A scene that does not hold together is refused with a reason.
#[test]
fn broken_scenes_are_refused() {
    let good = sample_scene("holz.png", Vec::new());
    assert!(write_scene(&good, FbxVersion::V7400).is_ok());
    let mut looped = good.clone();
    looped.nodes[0].parent = Some(2);
    assert!(write_scene(&looped, FbxVersion::V7400).unwrap_err().0.contains("loop"));
    let mut short = good.clone();
    short.meshes[0].polygon_sizes[0] = 4;
    assert!(write_scene(&short, FbxVersion::V7400).is_err());
    let mut point = good.clone();
    point.meshes[0].polygon_vertices[3] = 99;
    assert!(write_scene(&point, FbxVersion::V7400).is_err());
    let mut layer = good.clone();
    layer.meshes[0].uv_sets[1].uvs.values.pop();
    assert!(write_scene(&layer, FbxVersion::V7400).unwrap_err().0.contains("UV"));
    let mut material = good.clone();
    material.nodes[1].materials.push(7);
    assert!(write_scene(&material, FbxVersion::V7400).is_err());
    let mut texture = good;
    texture.materials[0].textures[0].texture = 3;
    assert!(write_scene(&texture, FbxVersion::V7400).is_err());
}

/// A node's transform taken apart and put together again is the same
/// transform, mirrored and straight-up ones included.
#[test]
fn transforms_come_apart_and_go_back_together() {
    let cases = [
        ([1.0, 2.0, 3.0], [10.0, 20.0, 30.0], [1.0, 2.0, 3.0]),
        ([0.0, 0.0, 0.0], [170.0, -80.0, -120.0], [0.5, 0.5, 0.5]),
        ([4.0, 0.0, -1.0], [15.0, 90.0, 40.0], [1.0, 1.0, 1.0]),
        ([4.0, 0.0, -1.0], [15.0, -90.0, 40.0], [2.0, 1.0, 1.0]),
        ([0.0, 1.0, 0.0], [45.0, 30.0, 60.0], [-1.0, 1.0, 2.0]),
    ];
    for (t, r, s) in cases {
        let m = node_matrix(t, r, s);
        let (t2, r2, s2, exact) = export::decompose(&m);
        assert!(exact, "{r:?}");
        close_matrix(&node_matrix(t2, r2, s2), &m, 1e-9, "the same transform");
    }
    // Shear (a turned child of an unevenly scaled parent) is told apart.
    let sheared = mul(
        &node_matrix([0.0; 3], [0.0; 3], [1.0, 3.0, 1.0]),
        &node_matrix([0.0; 3], [0.0, 0.0, 45.0], [1.0; 3]),
    );
    assert!(!export::decompose(&sheared).3);
}

fn scale(x: f32, y: f32, z: f32) -> [[f32; 4]; 4] {
    let mut m = IDENTITY;
    (m[0][0], m[1][1], m[2][2]) = (x, y, z);
    m
}

/// A bone turned under an unevenly scaled parent without taking over that
/// scale (what FBX's own inherit rules give) would need shear as a plain
/// child. It is written as a node that does not take its parent's scale,
/// and comes back exactly, at rest and while the parent's scale changes.
#[test]
fn bones_that_do_not_take_their_parents_scale_round_trip() {
    let turned = |x: f32, degrees: f32| {
        let (s, c) = degrees.to_radians().sin_cos();
        [[c, s, 0.0, 0.0], [-s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [x, 2.0, 0.0, 1.0]]
    };
    let quat = |degrees: f32| {
        let half = degrees.to_radians() / 2.0;
        [0.0, 0.0, half.sin(), half.cos()]
    };
    let corner = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.5]];
    let mut model = Model {
        bones: vec![
            Bone {
                name: "breit".into(),
                parent: None,
                rest: scale(1.0, 3.0, 1.0),
                inherit: false,
                joint: true,
            },
            Bone {
                name: "schief".into(),
                parent: Some(0),
                rest: turned(0.0, 45.0),
                inherit: false,
                joint: true,
            },
        ],
        meshes: vec![Mesh {
            name: "Fahne".into(),
            positions: corner
                .iter()
                .map(|&p| crate::model::transform_point(&turned(0.0, 45.0), p))
                .collect(),
            indices: vec![0, 1, 2],
            skin: Some(Skin {
                bones: vec![1],
                inverse_bind: vec![IDENTITY],
                joints: vec![[0; 4]; 3],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
                bind_positions: corner.to_vec(),
                ..Skin::default()
            }),
            ..Mesh::default()
        }],
        clips: vec![Clip {
            name: "dehnen".into(),
            duration: 1.0,
            tracks: vec![
                Track {
                    bone: 0,
                    times: vec![0.0, 1.0],
                    translation: vec![[0.0; 3]; 2],
                    rotation: vec![quat(0.0); 2],
                    scale: vec![[1.0, 3.0, 1.0], [2.0, 0.5, 1.0]],
                    matrices: Vec::new(),
                },
                Track {
                    bone: 1,
                    times: vec![0.0, 1.0],
                    translation: vec![[0.0, 2.0, 0.0], [1.0, 2.0, 0.0]],
                    rotation: vec![quat(45.0), quat(90.0)],
                    scale: vec![[1.0; 3]; 2],
                    matrices: Vec::new(),
                },
            ],
            weights: Vec::new(),
        }],
        ..Model::default()
    };
    model.finish(0);
    let (scene, notes) = scene_from_model(&model);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(scene.nodes[0].inherit, FbxInherit::Full);
    assert_eq!(scene.nodes[1].inherit, FbxInherit::NoParentScale);
    close_matrix(
        &node_world(&scene, 1),
        &turned(0.0, 45.0).map(|c| c.map(f64::from)),
        1e-6,
        "rest",
    );

    let written = write_model(&model, FbxVersion::V7400).unwrap();
    assert!(written.not_written.is_empty());
    let dir = temp_dir("compensate");
    let path = dir.join("model.fbx");
    std::fs::write(&path, &written.bytes).unwrap();
    let back = crate::read(&path).unwrap();
    let read = ufbx::load_memory(&written.bytes, ufbx::LoadOpts::default()).unwrap();
    let stack = &read.anim_stacks[0];
    for time in [0.0f32, 1.0] {
        let before = pose::bone_worlds(&model, Some(&model.clips[0]), time);
        let after = pose::bone_worlds(&back, Some(&back.clips[0]), time);
        let posed =
            ufbx::evaluate_scene(&read, &stack.anim, f64::from(time), Default::default()).unwrap();
        for (i, bone) in model.bones.iter().enumerate() {
            let want = before[i].map(|c| c.map(f64::from));
            let j = back.bones.iter().position(|b| b.name == bone.name).unwrap();
            close_matrix(&after[j].map(|c| c.map(f64::from)), &want, 1e-5, &bone.name);
            let node = posed.nodes.iter().find(|n| n.element.name == bone.name.as_str()).unwrap();
            close_matrix(&from_ufbx(&node.node_to_world), &want, 1e-5, &bone.name);
        }
        for (p, q) in posed_corners(&model.meshes[0], &before)
            .into_iter()
            .zip(posed_corners(&back.meshes[0], &after))
        {
            close3(q, p.map(f64::from), 1e-5, "the mesh under the bone");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A scale of nothing along an axis still comes apart into a rotation.
#[test]
fn flattened_transforms_come_apart() {
    for s in [[2.0, 0.0, 1.0], [0.0, 0.0, 3.0], [0.0, 0.0, 0.0], [1.0, 2.0, 0.0]] {
        let m = node_matrix([1.0, 2.0, 3.0], [25.0, -40.0, 110.0], s);
        let (t, r, s2, exact) = export::decompose(&m);
        assert!(exact, "{s:?}");
        close_matrix(&node_matrix(t, r, s2), &m, 1e-9, "the same transform");
    }
}
