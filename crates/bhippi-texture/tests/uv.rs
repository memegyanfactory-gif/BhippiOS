//! G3.8 UV core (acceptance C12): auto unwrap gives no flipped and no
//! overlapping UV faces, stretch below a set limit, packs with the asked
//! padding; seams, texel density, checker, overlap and stretch maps.

mod common;

use bhippi_geom::{EdgeId, Mesh};
use bhippi_texture::uv::{self, UnwrapOptions, UvError, UvMap};
use common::*;

fn test_set() -> Vec<(&'static str, Mesh)> {
    vec![
        ("cube", cube()),
        ("sphere", sphere(24, 12)),
        ("torus", torus(24, 12, 1.0, 0.35)),
        ("wavy grid", grid(16, 1.0, |x, y| 0.3 * (3.0 * x).sin() * (2.0 * y).cos())),
        (
            "two shells",
            merge(&[
                common::cuboid([0.0; 3], [1.0, 0.2, 2.0]),
                sphere_pts(12, 6, 0.5, [3.0, 0.0, 0.0]),
            ]),
        ),
    ]
}

#[test]
fn unwrap_of_the_test_set_has_no_flips_overlaps_or_large_stretch() {
    let opts = UnwrapOptions { angle_limit: 60.0, ..Default::default() };
    let limit = 1.0 / 60f32.to_radians().cos() + 1e-3;
    for (name, mesh) in test_set() {
        let map = uv::unwrap(&mesh, &opts).unwrap();
        let r = uv::report(&mesh, &map);
        assert_eq!(r.flipped, 0, "{name}: {r:?}");
        assert_eq!(r.overlapping, 0, "{name}: {r:?}");
        assert_eq!(r.outside, 0, "{name}: {r:?}");
        assert!(r.max_stretch <= limit, "{name}: {r:?}");
        assert!(r.coverage > 0.2, "{name}: packing wastes the square: {r:?}");
        // Every face got UVs.
        assert_eq!(map.corners.iter().filter(|c| c.is_some()).count(), mesh.face_count(), "{name}");
    }
}

#[test]
fn a_tighter_angle_limit_lowers_stretch_and_adds_charts() {
    let mesh = sphere(24, 12);
    let loose =
        uv::unwrap(&mesh, &UnwrapOptions { angle_limit: 70.0, ..Default::default() }).unwrap();
    let tight =
        uv::unwrap(&mesh, &UnwrapOptions { angle_limit: 20.0, ..Default::default() }).unwrap();
    let (rl, rt) = (uv::report(&mesh, &loose), uv::report(&mesh, &tight));
    assert!(rt.charts > rl.charts, "{rl:?} {rt:?}");
    assert!(rt.max_stretch <= 1.0 / 20f32.to_radians().cos() + 1e-3, "{rt:?}");
}

#[test]
fn marked_seams_are_never_crossed() {
    // A flat 4×4 grid would be one chart; mark the middle column line.
    let mesh = grid(4, 1.0, |_, _| 0.0);
    let seams: Vec<EdgeId> = mesh
        .edges()
        .filter(|&e| {
            let (a, b) = mesh.edge_vertices(e);
            let (pa, pb) = (mesh.position(a).unwrap(), mesh.position(b).unwrap());
            pa[0].abs() < 1e-6 && pb[0].abs() < 1e-6
        })
        .collect();
    assert_eq!(seams.len(), 4);
    let free = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    assert_eq!(free.chart_count, 1);
    let cut =
        uv::unwrap(&mesh, &UnwrapOptions { seams: seams.clone(), ..Default::default() }).unwrap();
    assert_eq!(cut.chart_count, 2);
    let out = cut.seams(&mesh);
    for e in &seams {
        assert!(out.contains(e), "seam {e} crossed");
    }
    // An edge that is not in the mesh is refused, naming it.
    let bad = uv::unwrap(&mesh, &UnwrapOptions { seams: vec![EdgeId(9999)], ..Default::default() });
    assert_eq!(bad.unwrap_err(), UvError::UnknownEdge(EdgeId(9999)));
}

fn chart_boxes(mesh: &Mesh, map: &UvMap) -> Vec<[f32; 4]> {
    let mut boxes = vec![[f32::MAX, f32::MAX, f32::MIN, f32::MIN]; map.chart_count as usize];
    for f in mesh.faces() {
        let b = &mut boxes[map.chart_of[f.index()] as usize];
        for v in map.corners[f.index()].as_ref().unwrap() {
            *b = [b[0].min(v[0]), b[1].min(v[1]), b[2].max(v[0]), b[3].max(v[1])];
        }
    }
    boxes
}

#[test]
fn packing_keeps_the_asked_padding_between_charts_and_at_the_border() {
    for (name, mesh) in test_set() {
        for padding in [2, 8] {
            let opts = UnwrapOptions { resolution: 512, padding, ..Default::default() };
            let map = uv::unwrap(&mesh, &opts).unwrap();
            let pad = padding as f32 / 512.0;
            let boxes = chart_boxes(&mesh, &map);
            for (i, a) in boxes.iter().enumerate() {
                assert!(
                    a[0] >= pad * 0.5 - 1e-5 && a[1] >= pad * 0.5 - 1e-5,
                    "{name}: chart {i} at the border"
                );
                assert!(
                    a[2] <= 1.0 - pad * 0.5 + 1e-5 && a[3] <= 1.0 - pad * 0.5 + 1e-5,
                    "{name}: chart {i} at the border"
                );
                for b in &boxes[i + 1..] {
                    let gap = (b[0] - a[2]).max(a[0] - b[2]).max(b[1] - a[3]).max(a[1] - b[3]);
                    assert!(
                        gap >= pad - 1e-5,
                        "{name}: padding {padding}: gap {} texels",
                        gap * 512.0
                    );
                }
            }
        }
    }
}

#[test]
fn texel_density_is_even_and_can_be_asked_for() {
    let mesh = cube();
    let map = uv::unwrap(&mesh, &UnwrapOptions { resolution: 1024, ..Default::default() }).unwrap();
    let r = uv::report(&mesh, &map);
    assert!((r.density_max - r.density_min) / r.density_max < 1e-3, "{r:?}");
    assert!(
        (r.density_max - map.texel_density).abs() / map.texel_density < 1e-3,
        "{r:?} vs {}",
        map.texel_density
    );

    let asked = uv::unwrap(
        &mesh,
        &UnwrapOptions { resolution: 1024, texel_density: Some(200.0), ..Default::default() },
    )
    .unwrap();
    let r = uv::report(&mesh, &asked);
    assert!((r.density_min - 200.0).abs() < 0.5 && (r.density_max - 200.0).abs() < 0.5, "{r:?}");

    match uv::unwrap(
        &mesh,
        &UnwrapOptions { resolution: 1024, texel_density: Some(5000.0), ..Default::default() },
    ) {
        Err(UvError::DoesNotFit { asked, largest }) => {
            assert_eq!(asked, 5000.0);
            assert!((largest - map.texel_density).abs() < 1.0);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn overlap_and_stretch_maps_mark_overlaps_and_stretch() {
    // Two quads given the same UVs overlap; one squashed quad stretches.
    let mesh = grid(2, 1.0, |_, _| 0.0);
    let mut map = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    let r = uv::report(&mesh, &map);
    assert_eq!((r.overlapping, r.flipped), (0, 0));
    let faces: Vec<_> = mesh.faces().collect();
    let first = map.corners[faces[0].index()].clone();
    map.corners[faces[1].index()] = first;
    let r = uv::report(&mesh, &map);
    assert!(r.overlapping >= 1, "{r:?}");
    let counts = uv::overlap_counts(&mesh, &map, 64);
    assert!(counts.data.contains(&2.0));
    let colour = uv::overlap_map(&mesh, &map, 64);
    assert!(colour.data.chunks(3).any(|c| c == [0.9, 0.1, 0.1]));

    // Squash face 2's UVs to half height: stretch 2.
    let squashed: Vec<[f32; 2]> = map.corners[faces[2].index()]
        .as_ref()
        .unwrap()
        .iter()
        .map(|v| [v[0], 0.5 + (v[1] - 0.5) * 0.5])
        .collect();
    map.corners[faces[2].index()] = Some(squashed);
    let r = uv::report(&mesh, &map);
    assert!((r.max_stretch - 2.0).abs() < 1e-3, "{r:?}");
    let s = uv::stretch_map(&mesh, &map, 64);
    let most = s.data.chunks(4).map(|c| c[3]).fold(0.0f32, f32::max);
    assert!((most - 2.0).abs() < 1e-3);
}

#[test]
fn a_mirrored_uv_face_is_reported_flipped() {
    let mesh = grid(1, 1.0, |_, _| 0.0);
    let mut map = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    let f = mesh.faces().next().unwrap();
    let mirrored: Vec<[f32; 2]> =
        map.corners[f.index()].as_ref().unwrap().iter().map(|v| [1.0 - v[0], v[1]]).collect();
    map.corners[f.index()] = Some(mirrored);
    assert_eq!(uv::report(&mesh, &map).flipped, 2);
}

#[test]
fn checker_has_the_asked_cells() {
    let c = uv::checker(64, 8);
    assert_eq!((c.width, c.height, c.channels), (64, 64, 3));
    assert_ne!(c.get(0, 0), c.get(8, 0));
    assert_eq!(c.get(0, 0), c.get(7, 7));
}

#[test]
fn unwrap_is_deterministic() {
    let mesh = torus(16, 8, 1.0, 0.3);
    let a = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    let b = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    assert_eq!(a.corners, b.corners);
}

#[test]
fn a_texture_reads_the_right_way_round_from_outside() {
    // Seen from outside, u grows to the right of the direction v falls in.
    for (name, mesh) in test_set() {
        let map = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
        for t in map.triangles(&mesh) {
            let d = |a: [f32; 2], b: [f32; 2]| [b[0] - a[0], b[1] - a[1]];
            let (e1, e2) = (d(t.uv[0], t.uv[1]), d(t.uv[0], t.uv[2]));
            assert!(e1[0] * e2[1] - e1[1] * e2[0] < 0.0, "{name}: {:?}", t.uv);
        }
    }
}

#[test]
fn a_concave_face_unwraps_without_flips() {
    // An L-shaped prism: its caps are concave.
    let l = [[0., 0.], [1., 0.], [2., 0.], [2., 1.], [1., 1.], [1., 2.], [0., 2.]];
    let n = l.len() as u32;
    let mut pts: Vec<[f32; 3]> = l.iter().map(|p| [p[0], p[1], 0.0]).collect();
    pts.extend(l.iter().map(|p| [p[0], p[1], 1.0]));
    let mut faces = vec![(0..n).rev().collect::<Vec<_>>(), (n..2 * n).collect()];
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push(vec![i, j, j + n, i + n]);
    }
    let mesh = Mesh::build(&pts, &faces).unwrap();
    let map = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    let r = uv::report(&mesh, &map);
    assert_eq!((r.flipped, r.overlapping, r.outside), (0, 0, 0), "{r:?}");
    assert!((r.max_stretch - 1.0).abs() < 1e-3, "{r:?}");
}

#[test]
fn a_face_far_larger_than_the_rest_is_still_checked_for_overlap() {
    // One large quad and a fine strip folded back over it.
    let (mut pts, mut faces) = grid_pts(60, 0.5, |_, _| 0.0);
    let base = pts.len() as u32;
    pts.extend([[-50., -50., 1.], [50., -50., 1.], [50., 50., 1.], [-50., 50., 1.]]);
    faces.push((base..base + 4).collect());
    let mesh = Mesh::build(&pts, &faces).unwrap();
    let mut map = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    assert_eq!(uv::report(&mesh, &map).overlapping, 0);
    let small = mesh.faces().next().unwrap();
    map.corners[small.index()] = Some(vec![[0.4, 0.5], [0.5, 0.5], [0.5, 0.4], [0.4, 0.4]]);
    assert!(uv::report(&mesh, &map).overlapping >= 1);
}

#[test]
fn a_lightmap_set_gives_every_face_its_own_place() {
    let mesh = merge(&[cuboid([0.0; 3], [1.0; 3]), cuboid([2.0; 3], [3.0; 3])]);
    let map = uv::unwrap(&mesh, &UnwrapOptions::lightmap(128)).unwrap();
    let counts = uv::overlap_counts(&mesh, &map, 128);
    assert!(counts.data.iter().all(|&c| c <= 1.0));
}

#[test]
fn repacking_keeps_the_charts_and_gives_the_new_padding_and_density() {
    let mesh = torus(24, 12, 1.0, 0.35);
    let first = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    let o = UnwrapOptions { resolution: 256, padding: 6, ..Default::default() };
    let again = uv::repack(&mesh, &first, &o).unwrap();
    assert_eq!(again.chart_of, first.chart_of);
    let fresh = uv::unwrap(&mesh, &o).unwrap();
    let (a, b) = (uv::report(&mesh, &again), uv::report(&mesh, &fresh));
    assert_eq!((a.flipped, a.overlapping, a.outside), (0, 0, 0));
    assert!((a.density_max - b.density_max).abs() / b.density_max < 1e-2, "{a:?} {b:?}");
    let asked =
        uv::repack(&mesh, &first, &UnwrapOptions { texel_density: Some(20.0), ..o }).unwrap();
    assert!((asked.texel_density - 20.0).abs() < 1e-3);
    assert!((uv::report(&mesh, &asked).density_max - 20.0).abs() < 0.1);
}

#[test]
fn hard_edges_can_be_the_seams() {
    let mesh = cube();
    let seams = bhippi_texture::surface::hard_edges(&mesh, 40.0);
    assert_eq!(seams.len(), 12);
    let map = uv::unwrap(&mesh, &UnwrapOptions { seams, ..Default::default() }).unwrap();
    assert_eq!(map.chart_count, 6);
}

/// C12 / §16.3 budget: 100k triangles in under 2 s. Timing only means
/// something in a release build: `cargo test -p bhippi-texture --release
/// --test uv -- --ignored`.
#[test]
#[ignore]
fn hundred_thousand_triangles_unwrap_in_under_two_seconds() {
    // 224 × 224 quads, each two triangles once fanned: 100,352 triangles.
    let mesh = grid(224, 4.0, |x, y| 0.4 * (x * 1.7).sin() * (y * 1.3).cos());
    let t = std::time::Instant::now();
    let map =
        uv::unwrap(&mesh, &UnwrapOptions { resolution: 4096, padding: 2, ..Default::default() })
            .unwrap();
    let took = t.elapsed();
    let r = uv::report(&mesh, &map);
    println!("100k triangles: unwrap {took:?}, {r:?}");
    assert_eq!(r.triangles, 100_352);
    assert_eq!((r.flipped, r.overlapping), (0, 0));
    assert!(took.as_secs_f32() < 2.0, "{took:?}");
}
