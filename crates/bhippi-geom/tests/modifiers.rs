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

// ----- G4.26: the modifiers added with the editor's stack -----

use bhippi_geom::modifier::{Layer, evaluate_layers};
use bhippi_geom::stack_ops::{STACK_COMMANDS, sample};
use bhippi_geom::{Command, History};

fn sound(m: &Mesh, what: &str) {
    let bad = m.validate();
    assert!(bad.is_empty(), "{what}: {bad:?}");
    assert!(
        bhippi_geom::check::check(m, &Default::default()).is_empty(),
        "{what}: {:?}",
        bhippi_geom::check::check(m, &Default::default())
    );
}

#[test]
fn wireframe_modifier_known_answer() {
    let m = run(&cube(), Modifier::Wireframe { thickness: 0.1 });
    // Every bar is square: 2 sides on the cube's faces (24 frame quads)
    // and 2 inside (4 rim quads round each of the 6 holes). Points: 8
    // corners, 4 inner points a face, and 8 inner corners where three
    // holes meet. A cube's frame has 5 handles: V − E + F = 2 − 2·5.
    assert_eq!(counts(&m), (40, 96, 48));
    assert!(m.is_closed());
    assert_eq!(m.shell_count(), 1);
    assert_eq!(40 - 96 + 48, 2 - 2 * 5);
    // Bars 0.1 × 0.1 along the 12 edges between 8 corner blocks of 0.1³.
    assert!(close(m.volume(), 12.0 * 0.1 * 0.1 * 0.8 + 8.0 * 0.001, 1e-6), "{}", m.volume());
    sound(&m, "wireframe");
    // Open and round shapes give closed frames too.
    let grid = Primitive::Grid { size: 2.0, x: 3, y: 2 }.mesh().unwrap();
    let g = run(&grid, Modifier::Wireframe { thickness: 0.05 });
    assert!(g.is_closed() && g.volume() > 0.0, "{}", g.volume());
    let ball = Primitive::Sphere { radius: 1.0, segments: 12, rings: 6 }.mesh().unwrap();
    let b = run(&ball, Modifier::Wireframe { thickness: 0.03 });
    assert!(b.is_closed() && b.volume() > 0.0);
    assert_eq!(b.shell_count(), 1);
    assert_eq!(
        Stack { modifiers: vec![Modifier::Wireframe { thickness: 0.0 }] }
            .evaluate(&cube(), &none())
            .unwrap_err()
            .code,
        "bad_value"
    );
}

/// A unit square standing in the XY plane, 2 m out along X.
fn profile() -> Mesh {
    let (mut p, _) = Polys::from_mesh(&Primitive::Plane { size: 1.0 }.mesh().unwrap());
    p.map_points(|q| [q[0] + 2.0, q[1], q[2]]);
    p.to_mesh().unwrap()
}

#[test]
fn screw_modifier_known_answer() {
    // A whole turn round Y: a ring with a square cross-section. Its volume
    // is the 32-sided ring's: 32/2 · sin(2π/32) · (2.5² − 1.5²) · 1.
    let axis = Axis::Y;
    let m = run(&profile(), Modifier::Screw { axis, degrees: 360.0, steps: 32, height: 0.0 });
    assert_eq!(counts(&m), (128, 256, 128));
    assert!(m.is_closed());
    let want = 16.0 * (std::f64::consts::TAU / 32.0).sin() * 4.0;
    assert!(close(m.volume(), want, 1e-5), "{} vs {want}", m.volume());
    // A quarter turn: the profile closes both ends.
    let q = run(&profile(), Modifier::Screw { axis, degrees: 90.0, steps: 8, height: 0.0 });
    assert_eq!(counts(&q), (36, 68, 34));
    assert!(q.is_closed());
    let want = 8.0 * 0.5 * (std::f64::consts::FRAC_PI_2 / 8.0).sin() * 4.0;
    assert!(close(q.volume(), want, 1e-5), "{} vs {want}", q.volume());
    // Two turns that rise: a spring, closed at both ends, as long as asked.
    let s = run(&profile(), Modifier::Screw { axis, degrees: 720.0, steps: 64, height: 3.0 });
    assert!(s.is_closed() && s.volume() > 0.0);
    let ys: Vec<f32> = s.vertices().map(|v| s.position(v).unwrap()[1]).collect();
    let span =
        ys.iter().fold(f32::MIN, |a, &b| a.max(b)) - ys.iter().fold(f32::MAX, |a, &b| a.min(b));
    assert!((span - 4.0).abs() < 1e-4, "{span}");
    sound(&q, "screw");
    // A closed model has no profile to sweep.
    let e =
        Stack { modifiers: vec![Modifier::Screw { axis, degrees: 90.0, steps: 4, height: 0.0 }] }
            .evaluate(&cube(), &none())
            .unwrap_err();
    assert_eq!(e.code, "no_border");
    let e = Modifier::Screw { axis, degrees: 400.0, steps: 4, height: 0.0 }.check().unwrap_err();
    assert_eq!(e.code, "bad_value");
}

#[test]
fn displace_modifier_known_answer() {
    let ball = Primitive::Sphere { radius: 1.0, segments: 32, rings: 16 }.mesh().unwrap();
    let flat = run(&ball, Modifier::Displace { strength: 0.0, size: 0.3, seed: 1 });
    assert_eq!(mesh_hash(&flat), mesh_hash(&ball), "no strength, no change");
    let m = run(&ball, Modifier::Displace { strength: 0.1, size: 0.3, seed: 1 });
    assert_eq!(counts(&m), counts(&ball));
    // Every point moved along its normal (out from the centre) by at most
    // the strength, and the bumps are not all the same.
    let r: Vec<f64> = m
        .vertices()
        .map(|v| {
            let p = m.position(v).unwrap();
            (p[0] as f64).hypot(p[1] as f64).hypot(p[2] as f64)
        })
        .collect();
    assert!(r.iter().all(|r| (r - 1.0).abs() <= 0.1 + 1e-5), "{r:?}");
    let (lo, hi) = r.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(hi - lo > 0.05, "{lo}..{hi}");
    let again = run(&ball, Modifier::Displace { strength: 0.1, size: 0.3, seed: 1 });
    let other = run(&ball, Modifier::Displace { strength: 0.1, size: 0.3, seed: 2 });
    assert_eq!(mesh_hash(&again), mesh_hash(&m), "the same seed, the same bumps");
    assert_ne!(mesh_hash(&other), mesh_hash(&m));
    // The noise is smooth: close points get close values.
    let n = |x: f64| bhippi_geom::modifier::noise([x, 0.3, 0.7], 5);
    assert!((n(0.5) - n(0.5001)).abs() < 1e-3);
    assert!((-1.0..=1.0).contains(&n(12.34)));
}

#[test]
fn weld_modifier_known_answer() {
    // Two cubes side by side, not merged, then welded: one 2 × 1 × 1 box.
    let stack =
        Stack::from_text("array count=2 offset=[1, 0, 0] merge=0\nweld distance=0.0001\n").unwrap();
    let m = stack.evaluate(&cube(), &none()).unwrap();
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(m.is_closed());
    assert!(close(m.volume(), 2.0, 1e-6));
    sound(&m, "weld");
    // Too small a distance joins nothing.
    let apart = Stack::from_text("array count=2 offset=[1.5, 0, 0] merge=0\nweld distance=0.1\n")
        .unwrap()
        .evaluate(&cube(), &none())
        .unwrap();
    assert_eq!(apart.shell_count(), 2);
}

#[test]
fn shrinkwrap_modifier_known_answer() {
    let ball = Primitive::Sphere { radius: 1.0, segments: 24, rings: 12 }.mesh().unwrap();
    let objects: HashMap<String, Mesh> = [("box".to_string(), cube())].into();
    let wrapped = |offset: f64| {
        Stack { modifiers: vec![Modifier::Shrinkwrap { object: "box".into(), offset }] }
            .evaluate(&ball, &objects)
            .unwrap()
    };
    let m = wrapped(0.0);
    assert_eq!(counts(&m), counts(&ball));
    // Every point sits on the unit cube's surface.
    for v in m.vertices() {
        let p = m.position(v).unwrap().map(|c| c.abs());
        let big = p[0].max(p[1]).max(p[2]);
        assert!((big - 0.5).abs() < 1e-5, "{p:?}");
    }
    // With an offset the poles stand that far out from the faces.
    let m = wrapped(0.1);
    let top = m.vertices().map(|v| m.position(v).unwrap()[2]).fold(f32::MIN, f32::max);
    assert!((top - 0.6).abs() < 1e-5, "{top}");
    let e = Stack { modifiers: vec![Modifier::Shrinkwrap { object: "bx".into(), offset: 0.0 }] }
        .evaluate(&ball, &objects)
        .unwrap_err();
    assert_eq!(e.code, "unknown_object");
    assert!(e.message.contains("box"));
}

#[test]
fn the_new_modifiers_round_trip_as_text() {
    let all = [
        Modifier::Wireframe { thickness: 0.02 },
        Modifier::Screw { axis: Axis::X, degrees: -90.0, steps: 12, height: 0.5 },
        Modifier::Displace { strength: 0.05, size: 0.25, seed: 9 },
        Modifier::Weld { distance: 0.001 },
        Modifier::Shrinkwrap { object: "big rock".into(), offset: 0.01 },
    ];
    let stack = Stack { modifiers: all.to_vec() };
    let text = stack.to_text();
    assert_eq!(Stack::from_text(&text).unwrap(), stack);
    let e = Modifier::parse("screw axis=q degrees=90 steps=4 height=0").unwrap_err();
    assert_eq!(e.code, "wrong_type");
}

#[test]
fn switched_off_layers_are_skipped_and_errors_name_their_place() {
    let layers = vec![
        Layer { modifier: Modifier::Subdivision { levels: 1 }, on: false },
        Layer { modifier: Modifier::Triangulate, on: true },
        Layer { modifier: Modifier::Decimate { ratio: 2.0 }, on: false },
    ];
    let m = evaluate_layers(&cube(), &layers, &none()).unwrap();
    assert_eq!(m.face_count(), 12, "only the triangulate ran");
    assert!(m.modifiers.is_empty(), "the result carries no stack");
    let mut on = layers.clone();
    on[2].on = true;
    let e = evaluate_layers(&cube(), &on, &none()).unwrap_err();
    assert_eq!((e.code, e.index), ("bad_value", Some(2)));
}

// ----- the stack's commands -----

fn history(lines: &[&str]) -> History {
    let text = format!("bhippi-commands 1\n{}\n", lines.join("\n"));
    History::from_text(Mesh::new(), &text).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_stack_is_saved_with_the_model_and_replays() {
    let h = history(&[
        "cube position=[0, 0, 0] size=1",
        "modifier_subdivision at=0 levels=1",
        "modifier_bevel at=1 width=0.05",
        "modifier_switch at=1 on=0",
        "modifier_mirror at=2 axis=x merge=0.001",
        "modifier_move from=2 to=0",
        "modifier_subdivision at=1 levels=2",
        "modifier_remove at=0",
    ]);
    let mesh = h.mesh();
    assert_eq!(mesh.face_count(), 6, "the cage is the cube");
    let kinds: Vec<(String, bool)> =
        mesh.modifiers.iter().map(|l| (l.modifier.to_string(), l.on)).collect();
    assert_eq!(
        kinds,
        [("subdivision levels=2".to_string(), true), ("bevel width=0.05".to_string(), false)]
    );
    // Saved as text and read back: the same stack, the same result.
    let back = History::from_text(Mesh::new(), &h.to_text()).unwrap();
    assert_eq!(back.mesh().modifiers, mesh.modifiers);
    let result = evaluate_layers(mesh, &mesh.modifiers, &none()).unwrap();
    assert_eq!(result.face_count(), 96);
    // Undo takes the last stack step back like any other.
    let mut h = h;
    assert!(h.undo());
    assert_eq!(h.mesh().modifiers.len(), 3);
    assert!(h.redo());
    assert_eq!(h.mesh().modifiers.len(), 2);
}

#[test]
fn the_stack_survives_edits_of_the_shape() {
    let h = history(&[
        "cube position=[0, 0, 0] size=1",
        "modifier_triangulate at=0",
        "extrude faces=[0] distance=0.5",
        "subdivide levels=1",
        "move_points vertices=[0] by=[0, 0, 0.1]",
    ]);
    assert_eq!(h.mesh().modifiers.len(), 1);
    assert!(h.mesh().face_count() > 6);
}

#[test]
fn applying_makes_one_modifier_part_of_the_mesh() {
    let h = history(&[
        "cube position=[0, 0, 0] size=1",
        "modifier_bevel at=0 width=0.1",
        "modifier_subdivision at=1 levels=1",
        "modifier_apply at=0",
    ]);
    let m = h.mesh();
    assert_eq!(counts(m), (24, 48, 26), "the bevel is in the cage now");
    assert_eq!(m.modifiers.len(), 1);
    assert_eq!(m.modifiers[0].modifier, Modifier::Subdivision { levels: 1 });
    // A boolean reads another model: a list alone cannot apply it.
    let mut h =
        history(&["cube position=[0, 0, 0] size=1", "modifier_boolean at=0 op=union object=other"]);
    let e = h.run(Command::parse("modifier_apply at=0").unwrap()).unwrap_err();
    assert_eq!(e.code, "needs_object");
}

#[test]
fn join_and_separate_lines_add_and_replace_whole_parts() {
    let mut h = history(&["cube position=[0, 0, 0] size=1", "modifier_weld at=0 distance=0.001"]);
    let part = bhippi_geom::stack_ops::Part::of(&Primitive::Cube { size: 1.0 }.mesh().unwrap());
    let mut moved = part.clone();
    moved.points.iter_mut().for_each(|p| p[0] += 3.0);
    let line = Command::Stack(bhippi_geom::stack_ops::StackOp::AddPart(moved)).to_string();
    let change = h.run(Command::parse(&line).unwrap()).unwrap();
    assert_eq!(change.new_faces.len(), 6);
    assert_eq!(h.mesh().shell_count(), 2);
    assert_eq!(h.mesh().modifiers.len(), 1, "joining keeps the stack");
    // Separate keeps the chosen faces only: the rest goes to another model.
    let first: Vec<_> = h.mesh().faces().take(6).collect();
    let kept = bhippi_geom::stack_ops::Part::of_faces(h.mesh(), &first);
    assert_eq!((kept.points.len(), kept.sizes.len()), (8, 6));
    let line = Command::Stack(bhippi_geom::stack_ops::StackOp::SetShape(kept)).to_string();
    h.run(Command::parse(&line).unwrap()).unwrap();
    assert_eq!(counts(h.mesh()), (8, 12, 6));
    assert_eq!(h.mesh().modifiers.len(), 1);
    // A part that is not sound changes nothing.
    let before = h.mesh().clone();
    let bad = "add_part points=[0, 0, 0, 1, 0, 0, 1, 1, 0] sizes=[4] corners=[0, 1, 2]";
    assert_eq!(h.run(Command::parse(bad).unwrap()).unwrap_err().code, "bad_part");
    assert_eq!(h.mesh(), &before);
}

#[test]
fn every_stack_command_names_wrong_values_and_places() {
    for spec in STACK_COMMANDS {
        let line = sample(spec.name);
        let c = Command::parse(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(c.to_string(), line, "the sample is written as the command writes");
        for param in spec.params {
            if param.kind == bhippi_geom::Kind::Word && param.name == "object" {
                continue; // `wrong` is a name like any other
            }
            let call = bhippi_geom::Call::parse(&line).unwrap();
            let mut bad = call.clone();
            for (k, v) in &mut bad.args {
                if k == param.name {
                    *v = bhippi_geom::Value::Word("wrong".into());
                }
            }
            let e = Command::from_call(&bad).unwrap_err();
            assert_eq!(e.code, "wrong_type", "{line} with {}=wrong", param.name);
            assert_eq!(e.location, format!("{}.{}", spec.name, param.name), "{line}");
        }
    }
    let mut h = history(&["cube position=[0, 0, 0] size=1"]);
    let e = h.run(Command::parse("modifier_bevel at=2 width=0.1").unwrap()).unwrap_err();
    assert_eq!(e.code, "missing_modifier");
    assert!(e.fix.contains("0 to 0"), "{}", e.fix);
    let e = Command::parse("modifier_subdivision at=0 levels=9").unwrap_err();
    assert_eq!(e.code, "bad_value");
    let e = Command::parse("modifier_boolean at=0 op=merge object=a").unwrap_err();
    assert_eq!(e.code, "wrong_type");
}
