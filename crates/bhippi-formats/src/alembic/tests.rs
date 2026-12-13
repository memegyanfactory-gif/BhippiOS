//! Tests on archives written by `testkit`, byte by byte.

use super::archive::Core;
use super::ogawa::{DATA_BIT, Node, Ogawa};
use super::testkit::{self as kit, Obj, Prop};
use super::*;

/// Reads through to a finished model, as `crate::read` does.
fn model(bytes: &[u8]) -> Model {
    let mut m = read_bytes(bytes).expect("the archive reads");
    m.finish(bytes.len() as u64);
    m
}

fn square(name: &str, extra: Vec<Prop>) -> Obj {
    kit::mesh(name, "AbcGeom_PolyMesh_v1", &kit::SQUARE, &[4], &[0, 1, 2, 3], extra)
}

fn warned(m: &Model, part: &str) -> bool {
    m.warnings.iter().any(|w| w.contains(part))
}

// ---- container ----

#[test]
fn ogawa_reads_groups_and_data() {
    let mut o = kit::Ogawa::new();
    let d = o.data(b"hello");
    let empty = o.data(b"");
    let inner = o.group(&[d]);
    let root = o.group(&[d, empty, inner, 0]);
    let bytes = o.finish(root);
    let (ogawa, root) = Ogawa::open(&bytes).unwrap();
    assert_eq!(root.count, 4);
    assert_eq!(ogawa.data(ogawa.child(root, 0).unwrap()).unwrap(), b"hello");
    assert_eq!(ogawa.data(ogawa.child(root, 1).unwrap()).unwrap(), b"");
    let inner = ogawa.group(ogawa.child(root, 2).unwrap()).unwrap();
    assert_eq!(inner.count, 1);
    assert_eq!(ogawa.group(ogawa.child(root, 3).unwrap()).unwrap().count, 0);
    // Asking for the wrong kind, or a child that is not there, is an error.
    assert!(ogawa.data(ogawa.child(root, 2).unwrap()).is_err());
    assert!(ogawa.group(ogawa.child(root, 0).unwrap()).is_err());
    assert!(ogawa.child(root, 4).is_err());
}

#[test]
fn ogawa_refuses_what_is_not_a_finished_ogawa_file() {
    let hdf5 = b"\x89HDF\r\n\x1a\n\0\0\0\0\0\0\0\0\0\0";
    let e = read_bytes(hdf5).unwrap_err().to_string();
    assert!(e.contains("HDF5") && e.contains("Ogawa"), "{e}");
    assert!(read_bytes(b"").is_err());
    assert!(read_bytes(b"Ogawa").is_err());
    assert!(read_bytes(b"not an alembic file at all").is_err());
    let mut unfinished = kit::archive(vec![], &[]);
    unfinished[5] = 0;
    assert!(read_bytes(&unfinished).unwrap_err().to_string().contains("not finished"));
}

#[test]
fn ogawa_checks_sizes_against_the_file() {
    // A group that claims more children than the file could hold.
    let mut o = kit::Ogawa::new();
    let at = o.group(&[0, 0]);
    o.buf[at as usize..at as usize + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    let bytes = o.finish(at);
    assert!(Ogawa::open(&bytes).is_err());
    // A data block whose size runs past the end, and one at a wild offset.
    let mut o = kit::Ogawa::new();
    let d = o.data(b"abc");
    let at = (d & !DATA_BIT) as usize;
    o.buf[at..at + 8].copy_from_slice(&(1u64 << 62).to_le_bytes());
    let root = o.group(&[d, DATA_BIT | (u64::MAX >> 1), DATA_BIT | 3]);
    let bytes = o.finish(root);
    let (ogawa, root) = Ogawa::open(&bytes).unwrap();
    for i in 0..2 {
        assert!(ogawa.data(ogawa.child(root, i).unwrap()).is_err());
    }
    assert!(ogawa.group(Node::Group(u64::MAX - 4)).is_err());
    assert!(ogawa.group(Node::Group(bytes.len() as u64 - 3)).is_err());
}

// ---- core ----

#[test]
fn core_reads_headers_samples_and_time_samplings() {
    let long_name = "n".repeat(300); // forces two-byte sizes in its header
    let props = vec![
        Prop::scalar("one", kit::I32, 1, kit::i32s(&[7])),
        Prop::array("many", kit::F32, 3, kit::f32s(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]))
            .samples(vec![kit::f32s(&[9.0, 9.0, 9.0]), kit::f32s(&[])], 1)
            .meta("geoScope=vtx;interpretation=point"),
        Prop::compound(
            "inner",
            vec![Prop::scalar(&long_name, kit::F64, 2, kit::f64s(&[0.5, 1.5]))],
        ),
        {
            let mut p = Prop::scalar("still", kit::U8, 1, vec![4]).samples(vec![vec![4]; 9], 1);
            p.constant = true;
            p
        },
    ];
    let bytes =
        kit::archive(vec![Obj::new("thing", "", props)], &kit::uniform_sampling(3, 24.0, 0.5));
    let core = Core::open(&bytes).unwrap();
    assert_eq!(core.metadata, "_ai_Application=testkit");
    assert_eq!(core.time_samplings.len(), 2);
    assert!((core.time_samplings[1].rate().unwrap() - 24.0).abs() < 1e-9);
    assert_eq!(core.time_samplings[1].start(), 0.5);

    let headers = core.object_headers(core.top).unwrap();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].name, "thing");
    let thing = core.ogawa.group(core.ogawa.child(core.top, 1).unwrap()).unwrap();
    let props = core.compound(core.ogawa.child(thing, 0).unwrap()).unwrap();
    assert_eq!(props.headers.len(), 4);

    let one = core.sample(&props, "one", 0).unwrap().unwrap();
    assert_eq!(one.ints().collect::<Vec<_>>(), [7]);

    let (_, many) = props.find("many").unwrap();
    assert_eq!((many.samples, many.time_sampling, many.extent), (3, 1, 3));
    assert_eq!(super::archive::meta(&many.metadata, "geoScope"), Some("vtx"));
    let first = core.sample(&props, "many", 0).unwrap().unwrap();
    assert_eq!(first.elements(), 2);
    assert_eq!(first.floats().collect::<Vec<_>>(), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let second = core.sample(&props, "many", 1).unwrap().unwrap();
    assert_eq!(second.floats().collect::<Vec<_>>(), [9.0, 9.0, 9.0]);
    assert_eq!(core.sample(&props, "many", 2).unwrap().unwrap().elements(), 0);
    // Past the last sample: the last one.
    assert_eq!(core.sample(&props, "many", 99).unwrap().unwrap().elements(), 0);

    let inner = core.sub(&props, "inner").unwrap().unwrap();
    let pair = core.sample(&inner, &long_name, 0).unwrap().unwrap();
    assert_eq!(pair.floats().collect::<Vec<_>>(), [0.5, 1.5]);

    // Ten samples that are all the same are stored once.
    let (_, still) = props.find("still").unwrap();
    assert_eq!(still.samples, 10);
    assert_eq!(core.sample(&props, "still", 7).unwrap().unwrap().ints().next(), Some(4));

    assert!(core.sample(&props, "absent", 0).unwrap().is_none());
    assert!(core.sub(&props, "one").unwrap().is_none());
}

#[test]
fn array_dimensions_cannot_claim_more_than_the_bytes() {
    // Rewrite the dimensions block of P (a u64 count) to a huge number.
    let mut bytes = kit::archive(vec![square("s", vec![])], &[]);
    let dims = 4u64.to_le_bytes();
    let block: Vec<u8> = 8u64.to_le_bytes().into_iter().chain(dims).collect();
    let at = bytes.windows(16).position(|w| w == block.as_slice()).expect("the dimensions of P");
    bytes[at + 8..at + 16].copy_from_slice(&(1u64 << 60).to_le_bytes());
    let m = model(&bytes);
    assert_eq!(m.stats.vertices, 4);
}

// ---- schemas into the model ----

#[test]
fn a_quad_under_two_transforms_lands_in_world_space() {
    let parent = kit::xform(
        "parent",
        kit::translation(10.0, 0.0, 0.0),
        vec![kit::xform("child", kit::translation(0.0, 5.0, 0.0), vec![square("quad", vec![])])],
    );
    let bytes = kit::archive(vec![parent], &[]);
    let scene = read_scene(&bytes).unwrap();
    let names: Vec<_> = scene.objects.iter().map(|o| (o.name.as_str(), o.kind, o.parent)).collect();
    assert_eq!(
        names,
        [
            ("parent", Kind::Xform, None),
            ("child", Kind::Xform, Some(0)),
            ("quad", Kind::PolyMesh, Some(1))
        ]
    );
    assert_eq!(scene.objects[2].world[3], [10.0, 5.0, 0.0, 1.0]);
    assert_eq!(scene.objects[2].schema, "AbcGeom_PolyMesh_v1");

    let m = model(&bytes);
    assert_eq!((m.stats.meshes, m.stats.vertices, m.stats.triangles), (1, 4, 2));
    assert_eq!((m.stats.faces, m.stats.quads), (1, 1));
    assert_eq!(m.meshes[0].name, "quad");
    assert_eq!(m.meshes[0].positions[2], [11.0, 6.0, 0.0]);
    // The face was clockwise seen from +Z; the triangles face +Z.
    assert!(m.meshes[0].normals.iter().all(|n| *n == [0.0, 0.0, 1.0]), "{:?}", m.meshes[0].normals);
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[test]
fn a_transform_that_does_not_inherit_ignores_its_parent() {
    let mut child =
        kit::xform("child", kit::translation(0.0, 5.0, 0.0), vec![square("quad", vec![])]);
    let Some(Prop { body: kit::Body::Compound(x), .. }) = child.props.first_mut() else { panic!() };
    x[0] = Prop::scalar(".inherits", 0, 1, vec![0]);
    let bytes = kit::archive(
        vec![kit::xform("parent", kit::translation(10.0, 0.0, 0.0), vec![child])],
        &[],
    );
    assert_eq!(model(&bytes).meshes[0].positions[0], [0.0, 5.0, 0.0]);
}

#[test]
fn a_mirrored_mesh_keeps_facing_out() {
    let mut flip = kit::translation(0.0, 0.0, 0.0);
    flip[0] = -1.0;
    let bytes = kit::archive(vec![kit::xform("flip", flip, vec![square("quad", vec![])])], &[]);
    let m = model(&bytes);
    // Mirrored in X, the square still faces +Z.
    assert!(m.meshes[0].normals.iter().all(|n| *n == [0.0, 0.0, 1.0]), "{:?}", m.meshes[0].normals);
}

#[test]
fn normals_and_indexed_uvs_per_corner() {
    let n =
        Prop::array("N", kit::F32, 3, kit::f32s(&[0.0, 0.0, 1.0].repeat(4))).meta("geoScope=fvr");
    let uv = Prop::compound(
        "uv",
        vec![
            Prop::array(".vals", kit::F32, 2, kit::f32s(&[0.0, 0.0, 1.0, 0.25])),
            Prop::array(".indices", kit::U32, 1, kit::u32s(&[0, 0, 1, 1])),
        ],
    )
    .meta("geoScope=fvr");
    let bytes = kit::archive(vec![square("quad", vec![n, uv])], &[]);
    let m = model(&bytes);
    let mesh = &m.meshes[0];
    assert_eq!(mesh.positions.len(), 4);
    assert_eq!(mesh.normals, vec![[0.0, 0.0, 1.0]; 4]);
    // V is flipped to the model's top-left origin.
    assert_eq!(mesh.uvs, [[0.0, 1.0], [0.0, 1.0], [1.0, 0.75], [1.0, 0.75]]);
    assert_eq!(mesh.indices, [0, 2, 1, 0, 3, 2]);
}

#[test]
fn per_point_values_keep_points_shared() {
    // Two triangles sharing an edge, a UV per point, scope not named.
    let uv = Prop::array("uv", kit::F32, 2, kit::f32s(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0]));
    let mesh = kit::mesh(
        "tris",
        "AbcGeom_PolyMesh_v1",
        &kit::SQUARE,
        &[3, 3],
        &[0, 1, 2, 0, 2, 3],
        vec![uv],
    );
    let m = model(&kit::archive(vec![mesh], &[]));
    assert_eq!(m.meshes[0].positions.len(), 4);
    assert_eq!(m.meshes[0].uvs[1], [0.0, 0.0]);
    assert_eq!((m.stats.faces, m.stats.quads, m.stats.triangles), (2, 0, 2));
}

#[test]
fn bad_faces_are_skipped_with_a_warning() {
    let mesh = kit::mesh(
        "holes",
        "AbcGeom_PolyMesh_v1",
        &kit::SQUARE,
        &[3, -2, 3, 2, 3, 3],
        &[0, 1, 2, 0, 1, 99, 0, 1, 0, 2, 3, 1, 2],
        vec![],
    );
    let m = model(&kit::archive(vec![mesh], &[]));
    assert_eq!(m.stats.triangles, 2);
    assert!(warned(&m, "holes: 3 faces with bad point numbers"), "{:?}", m.warnings);
}

#[test]
fn what_is_not_shown_is_named() {
    let subd = kit::mesh(
        "smooth",
        "AbcGeom_SubD_v1",
        &kit::SQUARE,
        &[4],
        &[0, 1, 2, 3],
        vec![
            Prop::array(".creaseLengths", kit::I32, 1, kit::i32s(&[2])),
            Prop::compound(".arbGeomParams", vec![]),
        ],
    );
    let curves = Obj::new(
        "hair",
        "AbcGeom_Curve_v2",
        vec![Prop::compound(
            ".geom",
            vec![
                Prop::array("P", kit::F32, 3, kit::f32s(&[0.0; 18])),
                Prop::array("nVertices", kit::I32, 1, kit::i32s(&[3, 3])),
            ],
        )],
    );
    let points = Obj::new(
        "dust",
        "AbcGeom_Points_v1",
        vec![Prop::compound(".geom", vec![Prop::array("P", kit::F32, 3, kit::f32s(&[0.0; 15]))])],
    );
    let mut core = [0.0; 16];
    (core[0], core[1], core[14], core[15]) = (50.0, 3.6, 0.1, 1000.0);
    let camera = Obj::new(
        "shot",
        "AbcGeom_Camera_v1",
        vec![Prop::compound(".geom", vec![Prop::scalar(".core", kit::F64, 16, kit::f64s(&core))])],
    );
    let face_set = Obj::new(
        "red",
        "AbcGeom_FaceSet_v1",
        vec![Prop::compound(".faceset", vec![Prop::array(".faces", kit::I32, 1, kit::i32s(&[0]))])],
    );
    let hidden = {
        let mut o = square("ghost", vec![]);
        o.props.push(Prop::scalar("visible", kit::I8, 1, vec![0]));
        o
    };
    let light = Obj::new("lamp", "AbcGeom_Light_v1", vec![]);
    let group =
        Obj::new("folder", "", vec![]).with(vec![square("quad", vec![]).with(vec![face_set])]);
    let bytes = kit::archive(vec![subd, curves, points, camera, hidden, light, group], &[]);

    let scene = read_scene(&bytes).unwrap();
    let find = |name: &str| scene.objects.iter().find(|o| o.name == name).unwrap();
    assert_eq!(find("hair").shape, Shape::Curves { curves: 2, points: 6 });
    assert_eq!(find("dust").shape, Shape::Points { points: 5 });
    assert_eq!(
        find("shot").shape,
        Shape::Camera { focal_length: 50.0, horizontal_aperture_mm: 36.0, near: 0.1, far: 1000.0 }
    );
    assert_eq!(find("red").shape, Shape::FaceSet { faces: 1 });
    assert_eq!((find("lamp").kind, find("folder").kind), (Kind::Other, Kind::Group));
    assert!(!find("ghost").visible);
    let Shape::Mesh(data) = &find("smooth").shape else { panic!("a SubD is a mesh") };
    assert_eq!(data.creases, 1);

    let m = model(&bytes);
    // The SubD's control mesh and the plain quad; the hidden one is left out.
    let mut shown: Vec<_> = m.meshes.iter().map(|x| x.name.as_str()).collect();
    shown.sort_unstable();
    assert_eq!(shown, ["quad", "smooth"]);
    for part in [
        "cameras are not shown: shot (50 mm)",
        "curves are not shown: hair (2 curves, 6 points)",
        "points are not shown: dust (5 points)",
        "1 subdivision surfaces are shown as their control meshes, not smoothed; creases",
        "1 face sets",
        "1 hidden objects",
        "unknown kinds are not read: lamp (AbcGeom_Light_v1)",
        "custom attributes (vertex colours, user properties) on 1 objects",
    ] {
        assert!(warned(&m, part), "no warning with {part:?} in {:?}", m.warnings);
    }
}

#[test]
fn animation_shows_the_first_sample_and_reports_the_rest() {
    let mut moved = kit::SQUARE;
    moved[2] = 7.0;
    let mut quad = square("quad", vec![]);
    let Some(Prop { body: kit::Body::Compound(geom), .. }) = quad.props.first_mut() else {
        panic!()
    };
    geom[0] = geom[0].clone().samples(vec![kit::f32s(&moved), kit::f32s(&moved)], 1);
    let mut mover = kit::xform("mover", kit::translation(1.0, 0.0, 0.0), vec![quad]);
    let Some(Prop { body: kit::Body::Compound(x), .. }) = mover.props.first_mut() else { panic!() };
    x[2] = x[2].clone().samples(vec![kit::f64s(&kit::translation(2.0, 0.0, 0.0))], 1);
    let bytes = kit::archive(vec![mover], &kit::uniform_sampling(3, 24.0, 1.0 / 24.0));

    let scene = read_scene(&bytes).unwrap();
    assert_eq!((scene.objects[0].samples, scene.objects[0].time_sampling), (2, 1));
    assert_eq!((scene.objects[1].samples, scene.objects[1].time_sampling), (3, 1));
    assert!(!scene.objects[1].topology_changes);
    let m = model(&bytes);
    assert_eq!(m.meshes[0].positions[0], [1.0, 0.0, 0.0]);
    assert!(
        warned(&m, "2 objects change over time, up to 3 samples, 24.000 per second from 0.042 s"),
        "{:?}",
        m.warnings
    );
}

#[test]
fn an_empty_archive_says_so() {
    let m = model(&kit::archive(vec![], &[]));
    assert!(m.meshes.is_empty());
    assert!(warned(&m, "no objects"));
}

// ---- hostile files ----

#[test]
fn a_tree_that_loops_ends() {
    // An object whose only child is its own parent.
    let mut o = kit::Ogawa::new();
    let mut headers = 4u32.to_le_bytes().to_vec();
    headers.extend_from_slice(b"loop\xFF\0\0\0\0");
    headers.extend_from_slice(&[0; 32]);
    let headers = o.data(&headers);
    let child = o.group(&[0, 0, headers]);
    let top = o.group(&[0, child, headers]);
    o.set_child(child, 1, top);
    let bytes = kit::finish_archive(o, top, &[]);
    let m = model(&bytes);
    assert!(
        warned(&m, "nested deeper") || warned(&m, "twice") || warned(&m, "more objects"),
        "{:?}",
        m.warnings
    );

    // An object that is its own child.
    let mut o = kit::Ogawa::new();
    let mut h = 4u32.to_le_bytes().to_vec();
    h.extend_from_slice(b"self\xFF\0\0\0\0");
    h.extend_from_slice(&[0; 32]);
    let h = o.data(&h);
    let top = o.group(&[0, 0, h]);
    o.set_child(top, 1, top);
    let bytes = kit::finish_archive(o, top, &[]);
    let m = model(&bytes);
    assert!(!m.warnings.is_empty());
}

#[test]
fn many_objects_sharing_one_mesh_stay_within_the_budget() {
    // A top object with thousands of children that all point at one mesh
    // group: read once, the rest named as repeats (and the list is capped).
    let mut o = kit::Ogawa::new();
    let mesh = kit::write_object(&mut o, &square("m", vec![]));
    let mut headers = Vec::new();
    let count = 5000;
    for _ in 0..count {
        headers.extend_from_slice(&1u32.to_le_bytes());
        headers.extend_from_slice(b"m\xFF");
        let meta = b"schema=AbcGeom_PolyMesh_v1";
        headers.extend_from_slice(&(meta.len() as u32).to_le_bytes());
        headers.extend_from_slice(meta);
    }
    headers.extend_from_slice(&[0; 32]);
    let mut children = vec![0];
    children.extend(std::iter::repeat_n(mesh, count));
    children.push(o.data(&headers));
    let top = o.group(&children);
    let m = model(&kit::finish_archive(o, top, &[]));
    assert_eq!(m.stats.meshes, 1);
    assert!(m.warnings.len() < 64);
}

/// Archives that between them use every part of the reader.
fn samples() -> Vec<Vec<u8>> {
    let n =
        Prop::array("N", kit::F32, 3, kit::f32s(&[0.0, 0.0, 1.0].repeat(4))).meta("geoScope=fvr");
    let uv = Prop::compound(
        "uv",
        vec![
            Prop::array(".vals", kit::F32, 2, kit::f32s(&[0.0, 0.0, 1.0, 0.25])),
            Prop::array(".indices", kit::U32, 1, kit::u32s(&[0, 0, 1, 1])),
        ],
    )
    .meta("geoScope=fvr");
    let camera = Obj::new(
        "shot",
        "AbcGeom_Camera_v1",
        vec![Prop::compound(
            ".geom",
            vec![Prop::scalar(".core", kit::F64, 16, kit::f64s(&[1.0; 16]))],
        )],
    );
    let curves = Obj::new(
        "hair",
        "AbcGeom_Curve_v2",
        vec![Prop::compound(
            ".geom",
            vec![
                Prop::array("P", kit::F32, 3, kit::f32s(&[0.0; 9])),
                Prop::array("nVertices", kit::I32, 1, kit::i32s(&[3])),
            ],
        )],
    );
    let mut quad = square("quad", vec![n, uv]);
    quad.props.push(Prop::scalar("visible", kit::I8, 1, vec![1]));
    let Some(Prop { body: kit::Body::Compound(geom), .. }) = quad.props.first_mut() else {
        panic!()
    };
    geom[0] = geom[0].clone().samples(vec![kit::f32s(&kit::SQUARE)], 1);
    vec![
        kit::archive(vec![], &[]),
        kit::archive(vec![square("plain", vec![])], &[]),
        kit::archive(
            vec![
                kit::xform("x", kit::translation(1.0, 2.0, 3.0), vec![quad, camera]),
                kit::mesh("sub", "AbcGeom_SubD_v1", &kit::SQUARE, &[4], &[0, 1, 2, 3], vec![]),
                curves,
            ],
            &kit::uniform_sampling(2, 24.0, 0.0),
        ),
    ]
}

/// The fuzz evidence for hand-built archives (the repo has no `fuzz/`
/// set-up): every truncation, every single-bit flip and every byte set to
/// 0x00 or 0xFF of each sample archive is read to a finished model. A
/// panic fails the test; errors and warnings are the expected outcome.
#[test]
fn truncated_and_bit_flipped_archives_never_panic() {
    let (mut tried, mut opened) = (0u32, 0u32);
    let mut check = |bytes: &[u8], what: &dyn Fn() -> String| {
        tried += 1;
        match std::panic::catch_unwind(|| {
            read_bytes(bytes).map(|mut m| {
                m.finish(bytes.len() as u64);
                m.stats.triangles
            })
        }) {
            Ok(result) => opened += u32::from(result.is_ok()),
            Err(_) => panic!("the reader panicked on {}", what()),
        }
    };
    for (n, archive) in samples().iter().enumerate() {
        for len in 0..archive.len() {
            check(&archive[..len], &|| format!("archive {n} cut to {len} bytes"));
        }
        let mut bytes = archive.clone();
        for at in 0..bytes.len() {
            let original = bytes[at];
            for bit in 0..8 {
                bytes[at] = original ^ (1 << bit);
                check(&bytes, &|| format!("archive {n} with bit {bit} of byte {at} flipped"));
            }
            for value in [0x00, 0xFF] {
                bytes[at] = value;
                check(&bytes, &|| format!("archive {n} with byte {at} set to {value:#04x}"));
            }
            bytes[at] = original;
        }
    }
    eprintln!("alembic mutations: {tried} tried, {opened} still open, 0 panics");
    assert!(tried > 10_000 && opened > 0);
}

// ---- through the crate's entry point ----

#[test]
fn an_abc_file_opens_through_read() {
    let dir = std::env::temp_dir().join(format!("bhippi-abc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Quad.ABC");
    std::fs::write(&path, kit::archive(vec![square("quad", vec![])], &[])).unwrap();
    assert!(crate::is_model_file(&path));
    let m = crate::read(&path).unwrap();
    assert_eq!((m.stats.meshes, m.stats.triangles, m.stats.quads), (1, 2, 1));
    assert!(m.stats.file_bytes > 0);
    let old = dir.join("old.abc");
    std::fs::write(&old, b"\x89HDF\r\n\x1a\n\0\0\0\0\0\0\0\0").unwrap();
    assert!(crate::read(&old).unwrap_err().to_string().contains("HDF5"));
    let _ = std::fs::remove_dir_all(&dir);
}
