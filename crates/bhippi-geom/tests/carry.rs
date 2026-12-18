//! G4.26 follow-up: paint and edge marks carry through the modifier stack.
//! Each result face is traced onto the cage face it lies on, with weights
//! over that face's corners for each of its corners.

use std::collections::HashMap;

use bhippi_geom::boolean::BoolOp;
use bhippi_geom::carry::{Trace, evaluate_traced};
use bhippi_geom::edges::Mark;
use bhippi_geom::modifier::{Layer, Modifier, evaluate_layers};
use bhippi_geom::ops::Axis;
use bhippi_geom::{FaceId, Mesh, Primitive};

fn cube() -> Mesh {
    Primitive::Cube { size: 1.0 }.mesh().unwrap()
}

fn none() -> HashMap<String, Mesh> {
    HashMap::new()
}

fn on(ms: &[Modifier]) -> Vec<Layer> {
    ms.iter().map(|m| Layer { modifier: m.clone(), on: true }).collect()
}

fn traced(base: &Mesh, ms: &[Modifier]) -> (Mesh, Trace) {
    let (m, t) = evaluate_traced(base, &on(ms), &none()).unwrap();
    let t = t.unwrap_or_else(|name| panic!("{name} has no trace"));
    assert_eq!(t.len(), m.face_count(), "{ms:?}");
    (m, t)
}

/// Where the weights put a corner on the cage.
fn place(base: &Mesh, origin: u32, w: &[(u32, f32)]) -> [f64; 3] {
    let corners: Vec<_> = base.face_vertices(FaceId(origin)).collect();
    let mut out = [0.0; 3];
    for &(k, a) in w {
        let p = base.position(corners[k as usize]).unwrap();
        for (o, c) in out.iter_mut().zip(p) {
            *o += f64::from(c) * f64::from(a);
        }
    }
    out
}

fn result_corners(m: &Mesh) -> Vec<Vec<[f64; 3]>> {
    m.faces()
        .map(|f| m.face_vertices(f).map(|v| m.position(v).unwrap().map(f64::from)).collect())
        .collect()
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// Every corner's weights are over real corners of a live cage face and
/// sum to one.
fn sound(base: &Mesh, t: &Trace) {
    for f in t {
        let n = base.face_vertices(FaceId(f.origin)).count() as u32;
        assert!(n >= 3, "origin {} is a live face", f.origin);
        for w in &f.corners {
            let sum: f32 = w.iter().map(|e| e.1).sum();
            assert!((sum - 1.0).abs() < 1e-4, "{w:?}");
            assert!(w.iter().all(|e| e.0 < n && e.1 >= -1e-6), "{w:?}");
        }
    }
}

#[test]
fn faces_that_only_move_or_split_trace_exactly() {
    let base = cube();
    for ms in [
        vec![Modifier::Triangulate],
        vec![Modifier::Weld { distance: 0.0 }],
        vec![Modifier::Triangulate, Modifier::Weld { distance: 1e-6 }],
    ] {
        let (m, t) = traced(&base, &ms);
        sound(&base, &t);
        for (f, ps) in t.iter().zip(result_corners(&m)) {
            for (w, p) in f.corners.iter().zip(ps) {
                assert!(near(place(&base, f.origin, w), p, 1e-6), "{ms:?}");
            }
        }
    }
}

#[test]
fn copies_trace_back_through_their_move() {
    let base = cube();
    let offset = [1.5, 0.0, 0.0];
    let (m, t) = traced(&base, &[Modifier::Array { count: 3, offset, merge: 0.0 }]);
    assert_eq!(m.face_count(), 18);
    sound(&base, &t);
    for (i, (f, ps)) in t.iter().zip(result_corners(&m)).enumerate() {
        let copy = (i / 6) as f64;
        for (w, p) in f.corners.iter().zip(ps) {
            let back = [p[0] - offset[0] * copy, p[1], p[2]];
            assert!(near(place(&base, f.origin, w), back, 1e-5));
        }
    }
    // A mirror across X of a cube moved off the plane: the copy's corners
    // are the cage's, mirrored, and in the turned-round order.
    let mut moved = base.clone();
    for v in base.vertices() {
        let [x, y, z] = base.position(v).unwrap();
        moved.set_position(v, [x + 1.0, y, z]).unwrap();
    }
    let (m, t) = traced(&moved, &[Modifier::Mirror { axis: Axis::X, merge: 1e-6 }]);
    assert_eq!(m.face_count(), 12);
    sound(&moved, &t);
    for (f, ps) in t.iter().zip(result_corners(&m)) {
        for (w, p) in f.corners.iter().zip(ps) {
            let back = [p[0].abs(), p[1], p[2]];
            assert!(near(place(&moved, f.origin, w), back, 1e-5));
        }
    }
}

#[test]
fn subdivision_traces_each_quad_inside_its_face() {
    let base = cube();
    let (m, t) = traced(&base, &[Modifier::Subdivision { levels: 2 }]);
    assert_eq!(t.len(), 6 * 16);
    sound(&base, &t);
    // Each cage face gives 16 faces, and the 16 cover it: the corner
    // weights' places, averaged, sit at the face's middle.
    let mut by_face: HashMap<u32, Vec<[f64; 3]>> = HashMap::new();
    for f in &t {
        for w in &f.corners {
            by_face.entry(f.origin).or_default().push(place(&base, f.origin, w));
        }
    }
    assert_eq!(by_face.len(), 6);
    for (origin, ps) in by_face {
        assert_eq!(ps.len(), 64);
        let mid = ps.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
        let mid = mid.map(|c| c / 64.0);
        let centre = place(&base, origin, &[(0, 0.25), (1, 0.25), (2, 0.25), (3, 0.25)]);
        assert!(near(mid, centre, 1e-5), "{mid:?} {centre:?}");
    }
    // Neighbouring result faces agree where they meet inside a cage face:
    // a point shared by faces from one cage face has one place there.
    let corners = result_corners(&m);
    let mut seen: HashMap<(u32, [u64; 3]), [f64; 3]> = HashMap::new();
    for (f, ps) in t.iter().zip(&corners) {
        for (w, p) in f.corners.iter().zip(ps) {
            let at = place(&base, f.origin, w);
            let key = (f.origin, p.map(f64::to_bits));
            let first = *seen.entry(key).or_insert(at);
            assert!(near(first, at, 1e-6));
        }
    }
}

#[test]
fn solidify_and_bevel_lie_on_the_faces_they_grew_from() {
    let grid = Primitive::Grid { size: 2.0, x: 2, y: 2 }.mesh().unwrap();
    let (m, t) = traced(&grid, &[Modifier::Solidify { thickness: 0.1 }]);
    sound(&grid, &t);
    // Outer skin, inner skin, one rim quad per border edge.
    assert_eq!(m.face_count(), 4 + 4 + 8);
    let (m, t) = traced(&cube(), &[Modifier::Bevel { width: 0.1 }]);
    sound(&cube(), &t);
    // Each face's corners are within the bevel's reach of their places.
    for (f, ps) in t.iter().zip(result_corners(&m)) {
        for (w, p) in f.corners.iter().zip(ps) {
            assert!(near(place(&cube(), f.origin, w), p, 0.11));
        }
    }
}

#[test]
fn modifiers_that_rebuild_faces_say_so() {
    let mut objects = none();
    objects.insert("other".into(), cube());
    for (m, name) in [
        (Modifier::Decimate { ratio: 0.5 }, "decimate"),
        (Modifier::Boolean { op: BoolOp::Union, object: "other".into() }, "boolean"),
        (Modifier::Wireframe { thickness: 0.05 }, "wireframe"),
    ] {
        let layers = on(&[Modifier::Triangulate, m]);
        let (_, t) = evaluate_traced(&cube(), &layers, &objects).unwrap();
        assert_eq!(t.unwrap_err(), name);
    }
    // Switched off, it is not in the way.
    let mut layers = on(&[Modifier::Decimate { ratio: 0.5 }, Modifier::Triangulate]);
    layers[0].on = false;
    assert!(evaluate_traced(&cube(), &layers, &none()).unwrap().1.is_ok());
}

#[test]
fn the_traced_result_is_the_plain_result() {
    let base = cube();
    for ms in [
        vec![Modifier::Mirror { axis: Axis::Z, merge: 0.01 }],
        vec![Modifier::Array { count: 2, offset: [1.0, 0.0, 0.0], merge: 0.01 }],
        vec![Modifier::Subdivision { levels: 1 }, Modifier::Bevel { width: 0.02 }],
        vec![Modifier::Solidify { thickness: -0.05 }, Modifier::Triangulate],
        vec![Modifier::Displace { strength: 0.1, size: 0.5, seed: 3 }],
    ] {
        let plain = evaluate_layers(&base, &on(&ms), &none()).unwrap();
        let (m, t) = evaluate_traced(&base, &on(&ms), &none()).unwrap();
        assert_eq!(bhippi_geom::mesh_hash(&plain), bhippi_geom::mesh_hash(&m), "{ms:?}");
        let t = t.unwrap();
        assert_eq!(t.len(), m.face_count());
        sound(&base, &t);
    }
}

#[test]
fn sharp_edges_carry_through_the_stack() {
    let mut base = cube();
    // Every edge fully creased keeps the cube a cube; one is also sharp.
    let all: Vec<_> = base.edges().collect();
    for &e in &all {
        base.marks.set(e, Mark { crease: 1.0, ..Mark::default() });
    }
    let e = all[0];
    base.marks.set(e, Mark { sharp: true, seam: true, crease: 1.0 });
    let (a, b) = base.edge_vertices(e);
    let (pa, pb) = (base.position(a).unwrap(), base.position(b).unwrap());
    let layers = on(&[Modifier::Subdivision { levels: 2 }]);
    let m = evaluate_layers(&base, &layers, &none()).unwrap();
    let sharp = m.marks.sharp_edges();
    // The edge stays put, cut in four, every piece sharp.
    assert_eq!(sharp.len(), 4, "{sharp:?}");
    assert!(m.marks.creased().is_empty(), "subdivision used the crease up");
    let on_line = |p: [f32; 3]| {
        let d = (0..3).map(|i| pb[i] - pa[i]).collect::<Vec<_>>();
        let q = (0..3).map(|i| p[i] - pa[i]).collect::<Vec<_>>();
        let t = (0..3).map(|i| q[i] * d[i]).sum::<f32>() / (0..3).map(|i| d[i] * d[i]).sum::<f32>();
        (0..3).all(|i| (q[i] - d[i] * t).abs() < 1e-5)
    };
    for e in sharp {
        let (a, b) = m.edge_vertices(e);
        assert!(on_line(m.position(a).unwrap()) && on_line(m.position(b).unwrap()));
    }
    // Copies keep the mark on each copy.
    let layers = on(&[Modifier::Array { count: 3, offset: [2.0, 0.0, 0.0], merge: 0.0 }]);
    let m = evaluate_layers(&base, &layers, &none()).unwrap();
    assert_eq!(m.marks.sharp_edges().len(), 3);
    assert_eq!(m.marks.creased().len(), 3 * 12);
}
