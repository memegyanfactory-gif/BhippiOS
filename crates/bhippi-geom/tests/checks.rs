//! G3.7 / C6: checks after every step, each finding naming its command.

use bhippi_geom::check::{Budget, check};
use bhippi_geom::{Command, History, Mesh, Polys, Primitive};

fn cube() -> Mesh {
    Primitive::Cube { size: 1.0 }.mesh().unwrap()
}

fn codes(mesh: &Mesh, budget: &Budget) -> Vec<&'static str> {
    check(mesh, budget).iter().map(|f| f.code).collect()
}

#[test]
fn a_clean_cube_has_no_findings() {
    assert!(check(&cube(), &Budget::default()).is_empty());
    for p in [
        Primitive::Sphere { radius: 1.0, segments: 16, rings: 8 },
        Primitive::Torus { major_radius: 1.0, minor_radius: 0.3, major: 16, minor: 8 },
        Primitive::Cylinder { radius: 1.0, depth: 2.0, segments: 12 },
    ] {
        assert!(check(&p.mesh().unwrap(), &Budget::default()).is_empty(), "{p:?}");
    }
}

#[test]
fn a_removed_face_is_a_hole_named_by_its_command() {
    let mut h = History::new(cube());
    h.run(Command::AddVertex { position: [5.0, 0.0, 0.0] }).unwrap();
    h.run(Command::RemoveFace { face: bhippi_geom::FaceId(2) }).unwrap();
    let found = h.checks(&Budget::default());
    let hole = found.iter().find(|f| f.code == "hole").expect("hole");
    assert_eq!(hole.step, Some(2));
    assert_eq!(hole.command.as_deref(), Some("remove_face face=2"));
    assert_eq!(hole.elements.len(), 4);
    let stray = found.iter().find(|f| f.code == "stray_vertex").expect("stray");
    assert_eq!(stray.step, Some(1));
    assert!(stray.to_string().contains("add_vertex"));
}

#[test]
fn flip_turns_the_shell_inwards_and_is_named() {
    let mut h = History::new(cube());
    h.run(Command::MoveVertex { vertex: bhippi_geom::VertexId(0), position: [-0.6, -0.5, -0.5] })
        .unwrap();
    h.run(Command::Flip).unwrap();
    let found = h.checks(&Budget::default());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "flipped_face");
    assert_eq!((found[0].step, found[0].command.as_deref()), (Some(2), Some("flip")));
    h.undo();
    assert!(h.checks(&Budget::default()).is_empty());
}

#[test]
fn two_overlapping_cubes_poke_through() {
    let a = Primitive::Cube { size: 1.0 }.polys().unwrap();
    let mut b = a.clone();
    b.map_points(|p| [p[0] + 0.5, p[1] + 0.3, p[2] + 0.2]);
    let mut both = a.clone();
    both.append(&b);
    let c = codes(&both.to_mesh().unwrap(), &Budget::default());
    assert!(c.contains(&"poking_through") && !c.contains(&"self_intersection"), "{c:?}");
    // Apart: clean.
    let mut apart = a.clone();
    let mut far = a;
    far.map_points(|p| [p[0] + 3.0, p[1], p[2]]);
    apart.append(&far);
    assert!(codes(&apart.to_mesh().unwrap(), &Budget::default()).is_empty());
}

#[test]
fn a_folded_sheet_cuts_itself() {
    // Two strips of one shell crossing: a self-intersection.
    let mut p = Polys::new();
    for q in [
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [2.0, 0.0, 2.0],
        [2.0, 1.0, 2.0],
        [1.0, 0.0, -1.0],
        [1.0, 1.0, -1.0],
    ] {
        p.add_point(q);
    }
    p.faces = vec![vec![0, 2, 3, 1], vec![3, 2, 4, 5], vec![5, 4, 6, 7]];
    let c = codes(&p.to_mesh().unwrap(), &Budget::default());
    assert!(c.contains(&"self_intersection"), "{c:?}");
}

#[test]
fn zero_area_faces_are_found() {
    let m = Mesh::build(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], &[vec![0, 1, 2]])
        .unwrap();
    assert!(codes(&m, &Budget::default()).contains(&"zero_area_face"));
}

#[test]
fn budget_overruns_are_found() {
    let b = Budget { max_faces: Some(5), max_vertices: Some(8), max_triangles: Some(11) };
    let found = check(&cube(), &b);
    let over: Vec<&str> =
        found.iter().filter(|f| f.code == "over_budget").map(|f| f.elements[0].as_str()).collect();
    assert_eq!(over, ["faces", "triangles"]);
}

#[test]
fn renumbering_by_a_later_command_does_not_move_the_blame() {
    let mut h = History::new(cube());
    h.run(Command::parse("remove_face face=0").unwrap()).unwrap();
    h.run(Command::parse("add_vertex position=[5, 5, 5]").unwrap()).unwrap();
    // Modelling commands number every id afresh.
    let top = h.mesh().faces().find(|&f| h.mesh().face_area_normal(f)[2] > 0.5).unwrap();
    h.run(Command::Extrude { faces: vec![top], distance: 0.5 }).unwrap();
    h.run(Command::parse("knife point=[0, 0, 0] normal=[0, 0, 1]").unwrap()).unwrap();
    let hole = |h: &History| {
        let found = h.checks(&Budget::default());
        let holes: Vec<_> = found.into_iter().filter(|f| f.code == "hole").collect();
        assert_eq!(holes.len(), 1, "{holes:?}");
        (holes[0].step, holes[0].elements.len(), holes[0].points.len())
    };
    assert_eq!(hole(&h), (Some(1), 4, 4));
    // A cut that runs through the hole's edge changes it; it is the same hole.
    h.run(Command::parse("knife point=[0.1, 0, 0] normal=[1, 0, 0]").unwrap()).unwrap();
    assert_eq!(hole(&h), (Some(1), 6, 6));
}

#[test]
fn a_problem_that_was_there_at_the_start_has_no_step() {
    let mut open = cube();
    open.remove_face(bhippi_geom::FaceId(0)).unwrap();
    let mut h = History::new(open);
    h.run(Command::parse("mirror axis=x merge=0").unwrap()).unwrap();
    let found = h.checks(&Budget::default());
    let steps: Vec<_> = found.iter().filter(|f| f.code == "hole").map(|f| f.step).collect();
    assert_eq!(steps, [None, Some(1)], "the old hole and its mirror image");
    // Filling it takes the finding away.
    let m = h.mesh();
    let edge = m.edges().find(|&e| m.is_border_edge(e)).unwrap();
    h.run(Command::Fill { edge }).unwrap();
    assert_eq!(h.checks(&Budget::default()).iter().filter(|f| f.code == "hole").count(), 1);
}

#[test]
fn the_inside_of_a_hollow_part_is_not_flipped() {
    let ball = |radius| Primitive::Sphere { radius, segments: 16, rings: 8 }.polys().unwrap();
    let mut hollow = ball(1.0);
    let mut inside = ball(0.5);
    inside.flip();
    hollow.append(&inside);
    assert!(codes(&hollow.to_mesh().unwrap(), &Budget::default()).is_empty());
    // The same inside-out ball beside the first is wrong.
    let mut apart = ball(1.0);
    inside.map_points(|p| [p[0] + 3.0, p[1], p[2]]);
    apart.append(&inside);
    assert_eq!(codes(&apart.to_mesh().unwrap(), &Budget::default()), ["flipped_face"]);
}

#[test]
fn a_dent_is_not_taken_for_a_crossing() {
    // A U-shaped face, and a post that stands in the dent without touching.
    let mut p = Polys::new();
    for q in [[0., 0.], [3., 0.], [3., 3.], [2., 3.], [2., 1.], [1., 1.], [1., 3.], [0., 3.]] {
        p.add_point([q[0], q[1], 0.0]);
    }
    p.faces.push((0..8).collect());
    let post = |x: f64, y: f64| {
        let mut c = Primitive::Cube { size: 0.4 }.polys().unwrap();
        c.map_points(|q| [q[0] + x, q[1] + y, q[2]]);
        c
    };
    let mut clear = p.clone();
    clear.append(&post(1.5, 2.0));
    assert_eq!(codes(&clear.to_mesh().unwrap(), &Budget::default()), ["hole"]);
    p.append(&post(0.5, 2.0));
    assert!(codes(&p.to_mesh().unwrap(), &Budget::default()).contains(&"poking_through"));
}
