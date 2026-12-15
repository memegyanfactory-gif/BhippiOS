//! G3.3: primitives (C7) and modelling operations (C8): known answers on
//! fixed inputs, and the kernel's invariants on random inputs.

use bhippi_geom::ops::{self, Axis};
use bhippi_geom::{EdgeId, FaceId, Mesh, Polys, Primitive, VertexId};
use proptest::prelude::*;

fn cube() -> Mesh {
    Primitive::Cube { size: 1.0 }.mesh().unwrap()
}

/// Cube faces in `Primitive::Cube` order.
const BOTTOM: FaceId = FaceId(0);
const TOP: FaceId = FaceId(1);

fn edge(m: &Mesh, a: u32, b: u32) -> EdgeId {
    m.find_halfedge(VertexId(a), VertexId(b)).expect("edge").edge()
}

fn without(m: &Mesh, f: FaceId) -> Mesh {
    let mut o = m.clone();
    o.remove_face(f).unwrap();
    o
}

fn counts(m: &Mesh) -> (usize, usize, usize) {
    (m.vertex_count(), m.edge_count(), m.face_count())
}

fn sound(m: &Mesh) {
    let bad = m.validate();
    assert!(bad.is_empty(), "{bad:?}");
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1e-9)
}

// ----- C7 -----

#[test]
fn primitives_are_closed_counted_and_face_outwards() {
    let all = [
        Primitive::Plane { size: 2.0 },
        Primitive::Grid { size: 2.0, x: 3, y: 4 },
        Primitive::Cube { size: 2.0 },
        Primitive::Sphere { radius: 1.0, segments: 16, rings: 8 },
        Primitive::Cylinder { radius: 1.0, depth: 2.0, segments: 12 },
        Primitive::Cone { radius: 1.0, depth: 2.0, segments: 12 },
        Primitive::Torus { major_radius: 2.0, minor_radius: 0.5, major: 24, minor: 12 },
    ];
    for p in all {
        let m = p.mesh().unwrap();
        sound(&m);
        assert_eq!(m.face_count(), p.face_count(), "{p:?}");
        assert_eq!(m.is_closed(), p.closed(), "{p:?}");
        assert_eq!(m.shell_count(), 1, "{p:?}");
        if p.closed() {
            assert!(m.volume() > 0.0, "{p:?} faces point inwards");
            // Every face points away from the centre (the torus: from its ring).
            for f in m.faces() {
                let n = m.face_area_normal(f);
                let c: [f64; 3] = {
                    let vs: Vec<[f32; 3]> =
                        m.face_vertices(f).map(|v| m.position(v).unwrap()).collect();
                    let k = vs.len() as f64;
                    [0, 1, 2].map(|i| vs.iter().map(|q| f64::from(q[i])).sum::<f64>() / k)
                };
                let out = if let Primitive::Torus { major_radius, .. } = p {
                    let r = (c[0] * c[0] + c[1] * c[1]).sqrt();
                    [c[0] - c[0] / r * major_radius, c[1] - c[1] / r * major_radius, c[2]]
                } else {
                    c
                };
                assert!(n[0] * out[0] + n[1] * out[1] + n[2] * out[2] > 0.0, "{p:?} face {f}");
            }
        } else {
            assert!(m.face_area_normal(m.faces().next().unwrap())[2] > 0.0, "{p:?} faces up");
        }
    }
    let exact = [
        (Primitive::Cube { size: 2.0 }, 8.0),
        (
            Primitive::Cylinder { radius: 1.0, depth: 2.0, segments: 256 },
            std::f64::consts::PI * 2.0,
        ),
        (
            Primitive::Sphere { radius: 1.0, segments: 128, rings: 64 },
            4.0 / 3.0 * std::f64::consts::PI,
        ),
        (Primitive::Cone { radius: 1.0, depth: 3.0, segments: 256 }, std::f64::consts::PI),
    ];
    for (p, v) in exact {
        assert!(close(p.mesh().unwrap().volume(), v, 0.01), "{p:?}");
    }
}

#[test]
fn bad_primitive_parameters_are_refused() {
    assert_eq!(
        Primitive::Sphere { radius: 1.0, segments: 2, rings: 4 }.mesh().unwrap_err().code,
        "bad_primitive"
    );
    assert!(Primitive::Cube { size: -1.0 }.mesh().is_err());
    assert!(
        Primitive::Torus { major_radius: 1.0, minor_radius: 2.0, major: 8, minor: 8 }
            .mesh()
            .is_err()
    );
}

// ----- C8: known answers -----

#[test]
fn extrude_top_face_known_answer() {
    let m = ops::extrude_faces(&cube(), &[TOP], 1.0).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(m.is_closed());
    assert!(close(m.volume(), 2.0, 1e-6));
    // Two faces as one region: one shared wall less than extruding apart.
    let m = ops::extrude_faces(&cube(), &[TOP, FaceId(5)], 0.5).unwrap();
    sound(&m);
    assert!(m.is_closed());
    assert_eq!(m.face_count(), 6 + 6);
}

#[test]
fn inset_known_answer() {
    let m = ops::inset_faces(&cube(), &[TOP], 0.5).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(close(m.volume(), 1.0, 1e-6));
    let inner = m.faces().filter(|&f| close(m.face_area(f), 0.25, 1e-6)).count();
    assert_eq!(inner, 1);
    assert_eq!(ops::inset_faces(&cube(), &[TOP], 1.5).unwrap_err().code, "bad_value");
}

#[test]
fn bevel_one_edge_known_answer() {
    let c = cube();
    // The top edge between +y and +z: vertices 6 (x-,y+,z+) and 7 (x+,y+,z+).
    let m = ops::bevel_edges(&c, &[edge(&c, 6, 7)], 0.2).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (10, 15, 7));
    assert!(m.is_closed());
    assert!(close(m.volume(), 1.0 - 0.2 * 0.2 / 2.0, 1e-6), "{}", m.volume());
}

#[test]
fn bevel_every_cube_edge_known_answer() {
    let c = cube();
    let all: Vec<EdgeId> = c.edges().collect();
    let m = ops::bevel_edges(&c, &all, 0.1).unwrap();
    sound(&m);
    // 6 faces + 12 edge faces + 8 corner triangles; 3 points per corner.
    assert_eq!(counts(&m), (24, 48, 26));
    assert!(m.is_closed());
    // Removed: more than the 12 edge prisms between the corners, less than
    // the 12 full-length prisms.
    let w: f64 = 0.1;
    let v = m.volume();
    assert!(
        v < 1.0 - 12.0 * (w * w / 2.0) * (1.0 - 2.0 * w) && v > 1.0 - 12.0 * w * w / 2.0,
        "{v}"
    );
}

#[test]
fn bevel_refuses_what_it_cannot_shape() {
    let g = Primitive::Grid { size: 2.0, x: 2, y: 2 }.mesh().unwrap();
    let inner = g.edges().find(|&e| !g.is_border_edge(e)).unwrap();
    assert!(ops::bevel_edges(&g, &[inner], 0.1).is_err());
    assert_eq!(ops::bevel_edges(&cube(), &[], 0.1).unwrap_err().code, "nothing_selected");
}

#[test]
fn loop_cut_known_answer() {
    let c = cube();
    let m = ops::loop_cut(&c, edge(&c, 0, 4), 0.25).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(close(m.volume(), 1.0, 1e-6));
    // The cut is level, a quarter of the way from the edge's first vertex.
    let e = edge(&c, 0, 4);
    let from_z = c.position(c.edge_vertices(e).0).unwrap()[2];
    let z = from_z - 0.25 * from_z.signum() * 2.0 * 0.5;
    let new: Vec<[f32; 3]> = m.vertices().skip(8).map(|v| m.position(v).unwrap()).collect();
    assert_eq!(new.len(), 4);
    assert!(new.iter().all(|p| (p[2] - z).abs() < 1e-6), "{new:?}");
    // On a torus the ring goes all the way round.
    let t = Primitive::Torus { major_radius: 2.0, minor_radius: 0.5, major: 12, minor: 6 }
        .mesh()
        .unwrap();
    let e = t.edges().next().unwrap();
    let cut = ops::loop_cut(&t, e, 0.5).unwrap();
    sound(&cut);
    assert_eq!(cut.face_count(), t.face_count() + ops::edge_ring(&t, e).len());
}

#[test]
fn knife_plane_known_answer() {
    let m = ops::knife_plane(&cube(), [0.0, 0.0, 0.1], [0.0, 0.0, 1.0]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(close(m.volume(), 1.0, 1e-6));
    // A plane through corners cuts faces diagonally.
    let m = ops::knife_plane(&cube(), [0.0; 3], [1.0, -1.0, 0.0]).unwrap();
    sound(&m);
    assert_eq!(m.face_count(), 8);
}

#[test]
fn fill_and_bridge_known_answer() {
    let c = cube();
    let open = without(&c, TOP);
    assert!(!open.is_closed());
    let hole = open.edges().find(|&e| open.is_border_edge(e)).unwrap();
    let filled = ops::fill(&open, hole).unwrap();
    sound(&filled);
    assert_eq!(counts(&filled), (8, 12, 6));
    assert!(close(filled.volume(), 1.0, 1e-6));

    // Two open boxes facing each other, bridged into one closed solid.
    let (mut a, _) = Polys::from_mesh(&open);
    let b_mesh = without(&c, BOTTOM);
    let (mut b, _) = Polys::from_mesh(&b_mesh);
    b.map_points(|p| [p[0], p[1], p[2] + 2.0]);
    a.append(&b);
    let two = a.to_mesh().unwrap();
    let mut borders = two.edges().filter(|&e| two.is_border_edge(e));
    let ea = borders.next().unwrap();
    let eb = two.edges().filter(|&e| two.is_border_edge(e)).find(|&e| {
        let (v, _) = two.edge_vertices(e);
        two.position(v).unwrap()[2] > 1.0
    });
    let m = ops::bridge(&two, ea, eb.unwrap()).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (16, 28, 14));
    assert!(m.is_closed());
    assert!(close(m.volume(), 3.0, 1e-6), "{}", m.volume());
    assert_eq!(ops::bridge(&two, ea, ea).unwrap_err().code, "same_loop");
}

#[test]
fn merge_known_answer() {
    let c = cube();
    let top: Vec<VertexId> = c.face_vertices(TOP).collect();
    let m = ops::merge_vertices(&c, &top).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (5, 8, 5));
    assert!(close(m.volume(), 1.0 / 3.0, 1e-6));
    // Merge by distance welds a duplicated seam.
    let (mut p, _) = Polys::from_mesh(&c);
    let extra = p.add_point(p.points[7]);
    let f = p.faces.iter_mut().find(|f| f.contains(&7) && f.contains(&5)).unwrap();
    for i in f.iter_mut() {
        if *i == 7 {
            *i = extra;
        }
    }
    let seam = p.to_mesh();
    if let Ok(seam) = seam {
        let m = ops::merge_by_distance(&seam, 1e-5).unwrap();
        sound(&m);
        assert_eq!(counts(&m), (8, 12, 6));
    }
}

#[test]
fn dissolve_known_answer() {
    let g = Primitive::Grid { size: 2.0, x: 2, y: 2 }.mesh().unwrap();
    let centre = g.vertices().find(|&v| g.valence(v) == 4).unwrap();
    let m = ops::dissolve_vertices(&g, &[centre]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (8, 8, 1));
    assert!(close(m.face_area(m.faces().next().unwrap()), 4.0, 1e-9));
    let g = Primitive::Grid { size: 2.0, x: 2, y: 1 }.mesh().unwrap();
    let mid = g.edges().find(|&e| !g.is_border_edge(e)).unwrap();
    let m = ops::dissolve_edges(&g, &[mid]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (6, 6, 1));
    // A cube corner: three faces become one hexagon.
    let c = cube();
    let m = ops::dissolve_vertices(&c, &[VertexId(0)]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (7, 9, 4));
}

#[test]
fn mirror_known_answer() {
    let (mut p, _) = Polys::from_mesh(&cube());
    p.map_points(|q| [q[0] + 0.5, q[1], q[2]]);
    let half = p.to_mesh().unwrap();
    let m = ops::mirror(&half, Axis::X, 1e-6).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(m.is_closed());
    assert!(close(m.volume(), 2.0, 1e-6));
    // Without merging, two separate shells.
    let m = ops::mirror(&half, Axis::X, 0.0).unwrap();
    assert_eq!(m.shell_count(), 2);
}

#[test]
fn selection_helpers() {
    let c = cube();
    assert_eq!(ops::faces_facing(&c, [0.0, 0.0, 1.0], 0.1), vec![TOP]);
    assert_eq!(ops::grow(&c, &[TOP]).len(), 5);
    assert_eq!(ops::linked(&c, TOP).len(), 6);
    assert_eq!(ops::edge_ring(&c, edge(&c, 0, 4)).len(), 4);
    let t = Primitive::Torus { major_radius: 2.0, minor_radius: 0.5, major: 12, minor: 6 }
        .mesh()
        .unwrap();
    let e = t.edges().next().unwrap();
    let l = ops::edge_loop(&t, e);
    assert!(l.len() == 12 || l.len() == 6, "{}", l.len());
}

// ----- C8: invariants on random inputs -----

fn shapes() -> Vec<Mesh> {
    vec![
        cube(),
        Primitive::Sphere { radius: 1.0, segments: 8, rings: 5 }.mesh().unwrap(),
        Primitive::Cylinder { radius: 1.0, depth: 2.0, segments: 7 }.mesh().unwrap(),
        Primitive::Torus { major_radius: 2.0, minor_radius: 0.5, major: 8, minor: 5 }
            .mesh()
            .unwrap(),
        Primitive::Grid { size: 2.0, x: 3, y: 3 }.mesh().unwrap(),
        Primitive::Cone { radius: 1.0, depth: 1.0, segments: 6 }.mesh().unwrap(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn random_operations_keep_the_mesh_sound(shape in 0usize..6, op in 0usize..11, pick in proptest::collection::vec(0usize..1000, 1..4), amount in 0.05f64..0.45) {
        let m = &shapes()[shape];
        let faces: Vec<FaceId> = pick.iter().map(|i| m.faces().nth(i % m.face_count()).unwrap()).collect();
        let edges: Vec<EdgeId> = pick.iter().map(|i| m.edges().nth(i % m.edge_count()).unwrap()).collect();
        let verts: Vec<VertexId> = pick.iter().map(|i| m.vertices().nth(i % m.vertex_count()).unwrap()).collect();
        let out = match op {
            0 => ops::extrude_faces(m, &faces, amount),
            1 => ops::inset_faces(m, &faces, amount),
            2 => ops::bevel_edges(m, &edges, amount * 0.2),
            3 => ops::loop_cut(m, edges[0], amount),
            4 => ops::knife_plane(m, [amount - 0.2, 0.0, amount - 0.25], [amount, 1.0 - amount, 0.3]),
            5 => ops::fill(m, edges[0]),
            6 => ops::bridge(m, edges[0], edges[edges.len() - 1]),
            7 => ops::merge_vertices(m, &verts),
            8 => ops::dissolve_edges(m, &edges),
            9 => ops::dissolve_vertices(m, &verts[..1]),
            _ => ops::mirror(m, Axis::Z, 1e-6),
        };
        if let Ok(r) = out {
            let bad = r.validate();
            prop_assert!(bad.is_empty(), "op {op}: {bad:?}");
        }
        // The input is never changed (operations take it by reference).
    }
}

// ----- regressions -----

/// A flat area's total, for cuts that must not change it.
fn area(m: &Mesh) -> f64 {
    m.faces().map(|f| m.face_area(f)).sum()
}

#[test]
fn bevel_closes_the_gap_at_busy_corners() {
    // One inner edge of a flat grid: each end has three plain edges.
    let g = Primitive::Grid { size: 4.0, x: 4, y: 4 }.mesh().unwrap();
    let inner = |v: VertexId| !g.is_border_vertex(v);
    let e = g
        .edges()
        .find(|&e| {
            let (a, b) = g.edge_vertices(e);
            inner(a) && inner(b)
        })
        .unwrap();
    let m = ops::bevel_edges(&g, &[e], 0.2).unwrap();
    sound(&m);
    // Two points become three each; one bevel face and two corner faces.
    assert_eq!((m.vertex_count(), m.face_count()), (25 + 4, 16 + 3));
    assert_eq!(m.border_loop_count(), 1, "no new hole");
    assert!(close(area(&m), 16.0, 1e-6), "{}", area(&m));
    // Two edges side by side at a corner of four: a triangle fills it.
    let (a, _) = g.edge_vertices(e);
    let ring: Vec<EdgeId> = g.outgoing(a).map(|h| h.edge()).collect();
    let m = ops::bevel_edges(&g, &ring[..2], 0.2);
    if let Ok(m) = m {
        sound(&m);
        assert_eq!(m.border_loop_count(), 1);
        assert!(close(area(&m), 16.0, 1e-6));
    }
    let ball = Primitive::Sphere { radius: 1.0, segments: 8, rings: 6 }.mesh().unwrap();
    for e in ball.edges() {
        let m = ops::bevel_edges(&ball, &[e], 0.05).unwrap();
        sound(&m);
        assert!(m.is_closed(), "edge {e}");
    }
}

#[test]
fn a_knife_cuts_a_dented_face_on_both_sides_of_the_dent() {
    // A U, cut level through both arms.
    let pts = [[0., 0.], [3., 0.], [3., 3.], [2., 3.], [2., 1.], [1., 1.], [1., 3.], [0., 3.]];
    let pts: Vec<[f32; 3]> = pts.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let u = Mesh::build(&pts, &[(0..8).collect()]).unwrap();
    let m = ops::knife_plane(&u, [0.0, 2.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 14, 3));
    assert!(close(area(&m), 7.0, 1e-6), "{}", area(&m));
}

#[test]
fn a_loop_cut_needs_a_four_sided_face() {
    let cone = Primitive::Cone { radius: 1.0, depth: 1.0, segments: 6 }.mesh().unwrap();
    let e = cone.edges().next().unwrap();
    assert_eq!(ops::loop_cut(&cone, e, 0.5).unwrap_err().code, "no_ring");
}

#[test]
fn oversized_primitives_are_refused_before_they_are_built() {
    let p = Primitive::Grid { size: 1.0, x: u32::MAX, y: u32::MAX };
    assert_eq!(p.mesh().unwrap_err().code, "too_many_faces");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    /// On a closed mesh these operations leave no hole, and the same input
    /// gives the same bytes every time.
    #[test]
    fn closed_meshes_stay_closed_and_results_repeat(shape in 0usize..4, op in 0usize..7, pick in proptest::collection::vec(0usize..1000, 1..5), amount in 0.05f64..0.45) {
        let m = &shapes()[shape];
        prop_assert!(m.is_closed());
        let faces: Vec<FaceId> = pick.iter().map(|i| m.faces().nth(i % m.face_count()).unwrap()).collect();
        let edges: Vec<EdgeId> = pick.iter().map(|i| m.edges().nth(i % m.edge_count()).unwrap()).collect();
        let verts: Vec<VertexId> = pick.iter().map(|i| m.vertices().nth(i % m.vertex_count()).unwrap()).collect();
        let run = || match op {
            0 => ops::extrude_faces(m, &faces, amount),
            1 => ops::inset_faces(m, &faces, amount),
            2 => ops::bevel_edges(m, &edges, amount * 0.2),
            3 => ops::loop_cut(m, edges[0], amount),
            4 => ops::knife_plane(m, [amount - 0.2, 0.0, amount - 0.25], [amount, 1.0 - amount, 0.3]),
            5 => ops::dissolve_edges(m, &edges[..1]),
            _ => ops::dissolve_vertices(m, &verts[..1]),
        };
        match run() {
            Ok(r) => {
                prop_assert!(r.is_closed(), "op {op} left a hole");
                prop_assert_eq!(r.euler(), m.euler(), "op {} changed the shape's kind", op);
                prop_assert!(r.volume() > 0.0);
                prop_assert_eq!(r.to_text(), run().unwrap().to_text());
            }
            // These always work here; the others may refuse a selection.
            Err(e) => prop_assert!(!matches!(op, 1 | 2 | 4) && (op != 3 || e.code == "no_ring"), "op {op}: {e}"),
        }
    }
}
