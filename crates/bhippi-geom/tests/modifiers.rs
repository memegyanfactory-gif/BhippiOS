//! G3.5 / C10: the modifier stack.

use std::collections::HashMap;

use bhippi_geom::boolean::BoolOp;
use bhippi_geom::modifier::{Modifier, Stack};
use bhippi_geom::ops::Axis;
use bhippi_geom::{Mesh, Polys, Primitive, mesh_hash};

fn cube() -> Mesh {
    Primitive::Cube { size: 1.0 }.mesh().unwrap()
}

fn none() -> HashMap<String, Mesh> {
    HashMap::new()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs()
}

fn run(m: &Mesh, md: Modifier) -> Mesh {
    let out = Stack { modifiers: vec![md.clone()] }
        .evaluate(m, &none())
        .unwrap_or_else(|e| panic!("{md}: {e}"));
    let bad = out.validate();
    assert!(bad.is_empty(), "{md}: {bad:?}");
    out
}

fn counts(m: &Mesh) -> (usize, usize, usize) {
    (m.vertex_count(), m.edge_count(), m.face_count())
}

#[test]
fn mirror_modifier_known_answer() {
    let (mut p, _) = Polys::from_mesh(&cube());
    p.map_points(|q| [q[0], q[1] + 0.5, q[2]]);
    let m = run(&p.to_mesh().unwrap(), Modifier::Mirror { axis: Axis::Y, merge: 1e-6 });
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(close(m.volume(), 2.0, 1e-6));
}

#[test]
fn array_modifier_known_answer() {
    let m = run(&cube(), Modifier::Array { count: 3, offset: [1.0, 0.0, 0.0], merge: 1e-6 });
    assert_eq!(counts(&m), (16, 28, 14));
    assert!(m.is_closed());
    assert!(close(m.volume(), 3.0, 1e-6));
    let apart = run(&cube(), Modifier::Array { count: 3, offset: [2.0, 0.0, 0.0], merge: 1e-6 });
    assert_eq!(apart.shell_count(), 3);
}

#[test]
fn solidify_modifier_known_answer() {
    let plane = Primitive::Plane { size: 1.0 }.mesh().unwrap();
    let m = run(&plane, Modifier::Solidify { thickness: 0.1 });
    assert_eq!(counts(&m), (8, 12, 6));
    assert!(m.is_closed());
    assert!(close(m.volume(), 0.1, 1e-6), "{}", m.volume());
}

#[test]
fn subdivision_modifier_known_answer() {
    let m = run(&cube(), Modifier::Subdivision { levels: 1 });
    assert_eq!(counts(&m), (26, 48, 24));
    assert!(m.is_closed());
    let m2 = run(&cube(), Modifier::Subdivision { levels: 2 });
    assert_eq!(m2.face_count(), 96);
    // Catmull–Clark shrinks a cube towards its limit surface; one level of
    // the unit cube encloses exactly 5/12 (corners move to 5/18, edge points
    // to (3/8, 3/8, 0), face points stay).
    assert!(close(m.volume(), 5.0 / 12.0, 1e-6), "{}", m.volume());
    assert!(m2.volume() < m.volume() && m2.volume() > 0.3, "{}", m2.volume());
    // Open grid: the border stays on the plane, the count quadruples.
    let g = Primitive::Grid { size: 2.0, x: 2, y: 2 }.mesh().unwrap();
    let s = run(&g, Modifier::Subdivision { levels: 1 });
    assert_eq!(s.face_count(), 16);
    assert!(s.vertices().all(|v| s.position(v).unwrap()[2] == 0.0));
}

#[test]
fn bevel_modifier_known_answer() {
    let m = run(&cube(), Modifier::Bevel { width: 0.1 });
    assert_eq!(counts(&m), (24, 48, 26));
    assert!(m.is_closed());
}

#[test]
fn boolean_modifier_known_answer() {
    let (mut p, _) = Polys::from_mesh(&cube());
    p.map_points(|q| [q[0] + 0.5, q[1], q[2]]);
    let objects: HashMap<String, Mesh> = [("other".to_string(), p.to_mesh().unwrap())].into();
    let stack =
        Stack { modifiers: vec![Modifier::Boolean { op: BoolOp::Union, object: "other".into() }] };
    let m = stack.evaluate(&cube(), &objects).unwrap();
    assert!(m.validate().is_empty());
    assert!(close(m.volume(), 1.5, 0.01));
    let missing =
        Stack { modifiers: vec![Modifier::Boolean { op: BoolOp::Union, object: "othr".into() }] };
    let e = missing.evaluate(&cube(), &objects).unwrap_err();
    assert_eq!((e.code, e.index), ("unknown_object", Some(0)));
    assert!(e.message.contains("other"));
}

#[test]
fn decimate_modifier_known_answer() {
    let s = Primitive::Sphere { radius: 1.0, segments: 32, rings: 16 }.mesh().unwrap();
    let tris = run(&s, Modifier::Triangulate).face_count();
    let m = run(&s, Modifier::Decimate { ratio: 0.5 });
    assert!(m.is_closed());
    let f = m.face_count();
    assert!(f <= tris / 2 + 2 && f >= tris / 2 - 4, "{f} of {tris}");
    assert!(close(m.volume(), s.volume(), 0.05), "{} vs {}", m.volume(), s.volume());
}

#[test]
fn triangulate_modifier_known_answer() {
    let m = run(&cube(), Modifier::Triangulate);
    assert_eq!(counts(&m), (8, 18, 12));
    assert!(close(m.volume(), 1.0, 1e-9));
    let c = Primitive::Cylinder { radius: 1.0, depth: 1.0, segments: 10 }.mesh().unwrap();
    let t = run(&c, Modifier::Triangulate);
    assert_eq!(t.face_count(), 10 * 2 + 2 * 8);
    assert!(close(t.volume(), c.volume(), 1e-9));
}

#[test]
fn the_base_mesh_is_never_changed() {
    let base = cube();
    let before = mesh_hash(&base);
    let stack = Stack::from_text(
        "subdivision levels=1\nsolidify thickness=0.05\narray count=2 offset=[3, 0, 0] merge=0\ntriangulate\ndecimate ratio=0.8\n",
    )
    .unwrap();
    let out = stack.evaluate(&base, &none()).unwrap();
    assert!(out.validate().is_empty());
    assert_eq!(mesh_hash(&base), before);
}

#[test]
fn reordering_two_modifiers_changes_result_and_only_their_lines() {
    let a = Modifier::Subdivision { levels: 1 };
    let b = Modifier::Bevel { width: 0.1 };
    let one = Stack { modifiers: vec![a.clone(), b.clone()] };
    let two = Stack { modifiers: vec![b, a] };
    let r1 = one.evaluate(&cube(), &none()).unwrap();
    let r2 = two.evaluate(&cube(), &none()).unwrap();
    assert_ne!(mesh_hash(&r1), mesh_hash(&r2));
    let (t1, t2) = (one.to_text(), two.to_text());
    let l1: Vec<&str> = t1.lines().collect();
    let l2: Vec<&str> = t2.lines().collect();
    assert_eq!(l1, vec![l2[1], l2[0]]);
}

#[test]
fn every_modifier_round_trips_as_text() {
    let all = [
        Modifier::Mirror { axis: Axis::Z, merge: 0.001 },
        Modifier::Array { count: 4, offset: [1.5, 0.0, -2.0], merge: 0.0 },
        Modifier::Solidify { thickness: 0.2 },
        Modifier::Subdivision { levels: 2 },
        Modifier::Bevel { width: 0.05 },
        Modifier::Boolean { op: BoolOp::Difference, object: "hole".into() },
        Modifier::Decimate { ratio: 0.25 },
        Modifier::Triangulate,
    ];
    let stack = Stack { modifiers: all.to_vec() };
    let text = stack.to_text();
    let back = Stack::from_text(&text).unwrap();
    assert_eq!(back, stack);
    assert_eq!(back.to_text(), text);
    let e = Stack::from_text("subdivison levels=1").unwrap_err();
    assert_eq!(e.code, "unknown_modifier");
    assert!(e.message.contains("subdivision"));
}

#[test]
fn solidify_keeps_walls_as_thick_as_asked_and_grows_outwards_below_zero() {
    // A closed cube becomes a hollow one: walls of 0.1 on every side.
    let m = run(&cube(), Modifier::Solidify { thickness: 0.1 });
    assert_eq!(m.shell_count(), 2);
    assert!(close(m.volume(), 1.0 - 0.8f64.powi(3), 1e-6), "{}", m.volume());
    assert!(bhippi_geom::check::check(&m, &Default::default()).is_empty());
    let m = run(&cube(), Modifier::Solidify { thickness: -0.1 });
    assert!(close(m.volume(), 1.2f64.powi(3) - 1.0, 1e-6), "{}", m.volume());
    let plane = Primitive::Plane { size: 1.0 }.mesh().unwrap();
    let m = run(&plane, Modifier::Solidify { thickness: -0.1 });
    assert!(close(m.volume(), 0.1, 1e-6), "{}", m.volume());
}

#[test]
fn decimate_spends_triangles_where_the_shape_needs_them() {
    // A finely cut cube needs no more than a cube's 12 triangles.
    let mut fine = cube();
    for k in [-0.25f32, 0.0, 0.25] {
        for n in [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            fine =
                bhippi_geom::ops::knife_plane(&fine, n.map(|c| f64::from(c * k)), n.map(f64::from))
                    .unwrap();
        }
    }
    assert_eq!(fine.face_count(), 96);
    let m = run(&fine, Modifier::Decimate { ratio: 12.0 / 192.0 });
    assert!(m.is_closed() && m.face_count() <= 14, "{}", m.face_count());
    assert!(close(m.volume(), 1.0, 1e-5), "{}", m.volume());
    // An open sheet keeps its outline.
    let sheet = Primitive::Grid { size: 2.0, x: 10, y: 10 }.mesh().unwrap();
    let m = run(&sheet, Modifier::Decimate { ratio: 0.05 });
    let area: f64 = m.faces().map(|f| m.face_area(f)).sum();
    assert!(m.face_count() <= 12, "{}", m.face_count());
    assert!(close(area, 4.0, 1e-5), "{area}");
    assert_eq!(m.border_loop_count(), 1);
    // Asked for nearly nothing, a ball stays a closed solid.
    let ball = Primitive::Sphere { radius: 1.0, segments: 24, rings: 12 }.mesh().unwrap();
    let m = run(&ball, Modifier::Decimate { ratio: 0.001 });
    assert!(m.is_closed() && m.volume() > 0.0 && m.face_count() < 60, "{}", m.face_count());
}

#[test]
fn any_object_name_survives_as_text() {
    for name in ["Cube 2", "a=b", "50% [old]", "løkke, 3", "\u{1F600}"] {
        let m = Modifier::Boolean { op: BoolOp::Union, object: name.into() };
        assert_eq!(Modifier::parse(&m.to_string()).unwrap(), m, "{m}");
    }
    assert_eq!(Modifier::parse("boolean op=union object=a%zz").unwrap_err().code, "wrong_type");
}

#[test]
fn a_misspelled_setting_is_refused_not_ignored() {
    let e = Modifier::parse("solidify thickness=0.1 thicknes=0.2").unwrap_err();
    assert_eq!(e.code, "unknown_parameter");
    assert!(e.message.contains("did you mean thickness?"), "{}", e.message);
    let e = Modifier::parse("subdivision levels=1 levels=2").unwrap_err();
    assert_eq!(e.code, "repeated_parameter");
    let nan = Modifier::parse("array count=2 offset=[0, nan, 0] merge=0").unwrap_err();
    assert_eq!(nan.code, "wrong_type");
}
