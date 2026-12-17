//! The Model editor's commands on many vertices, edges and faces at once:
//! known answers, soundness on random selections, and replay.

use std::collections::BTreeSet;

use bhippi_geom::{Command, EdgeId, FaceId, History, Mesh, VertexId, edit};

fn run(m: &mut Mesh, line: &str) {
    Command::parse(line).unwrap().apply(m).unwrap_or_else(|e| panic!("{line}: {e}"));
    assert_eq!(m.validate(), Vec::<String>::new(), "{line}");
}
fn refused(m: &Mesh, line: &str) -> &'static str {
    let mut copy = m.clone();
    let code = Command::parse(line).unwrap().apply(&mut copy).unwrap_err().code;
    assert_eq!(copy, *m, "{line} changed the mesh");
    code
}
fn made(lines: &[&str]) -> Mesh {
    let mut m = Mesh::new();
    lines.iter().for_each(|l| run(&mut m, l));
    m
}
fn counts(m: &Mesh) -> (usize, usize, usize) {
    (m.vertex_count(), m.edge_count(), m.face_count())
}
fn at(m: &Mesh, v: u32) -> [f32; 3] {
    m.position(VertexId(v)).unwrap()
}
fn near(m: &Mesh, at: [f32; 3]) -> u32 {
    let far = |v: &VertexId| {
        let p = m.position(*v).unwrap();
        (0..3).map(|k| (p[k] - at[k]).powi(2)).sum::<f32>()
    };
    m.vertices().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap().0
}

const CUBE: &str = "cube position=[0, 0, 0] size=2";
const GRID: &str = "grid position=[0, 0, 0] size=4 columns=4 rows=4";

#[test]
fn points_move_turn_and_scale_together_and_keep_their_ids() {
    let cube = made(&[CUBE]);
    let top: Vec<u32> = cube.vertices().map(|v| v.0).filter(|v| at(&cube, *v)[2] > 0.).collect();
    assert_eq!(top.len(), 4);
    let mut m = cube.clone();
    run(&mut m, &format!("move_points vertices={top:?} by=[1, 0, 2]"));
    for v in cube.vertices() {
        let by = if top.contains(&v.0) { [1., 0., 2.] } else { [0.; 3] };
        assert_eq!(at(&m, v.0), [0, 1, 2].map(|k| at(&cube, v.0)[k] + by[k]));
    }
    assert_eq!(m.to_text().lines().filter(|l| l.starts_with('f')).count(), 6);

    let mut m = cube.clone();
    run(
        &mut m,
        &format!("turn_points vertices={top:?} center=[0, 0, 0] axis=[0, 0, 3] degrees=90"),
    );
    for &v in &top {
        let ([x, y, z], q) = (at(&cube, v), at(&m, v));
        let want = [-y, x, z];
        assert!((0..3).all(|k| (q[k] - want[k]).abs() < 1e-5), "{q:?} {want:?}");
    }
    let mut m = cube.clone();
    run(&mut m, &format!("scale_points vertices={top:?} center=[0, 0, 1] factor=[0.5, 2, 1]"));
    for &v in &top {
        let ([x, y, z], q) = (at(&cube, v), at(&m, v));
        assert_eq!(q, [x * 0.5, y * 2., z]);
    }
    assert_eq!(refused(&cube, "move_points vertices=[0, 99] by=[0, 0, 1]"), "missing_vertex");
    assert_eq!(refused(&cube, "move_points vertices=[] by=[0, 0, 1]"), "nothing_selected");
    let turn = "turn_points vertices=[0] center=[0, 0, 0] axis=[0, 0, 0] degrees=5";
    assert_eq!(refused(&cube, turn), "bad_value");
    // A slanted axis: a third of a turn round the diagonal swaps the axes.
    let q = edit::turned([1., 0., 0.], [0.; 3], [1.; 3], 120.);
    assert!((0..3).all(|k| (q[k] - [0., 1., 0.][k]).abs() < 1e-9), "{q:?}");
}

#[test]
fn deleting_closes_the_surface() {
    // The middle vertex and its neighbour: one 10-sided face of six quads.
    let grid = made(&[GRID]);
    let (a, b) = (near(&grid, [0.; 3]), near(&grid, [1., 0., 0.]));
    let mut m = grid.clone();
    run(&mut m, &format!("delete_vertices vertices=[{a}, {b}]"));
    assert_eq!((m.vertex_count(), m.face_count()), (23, 11));
    assert_eq!(m.border_loop_count(), 1, "no hole");
    // A corner of a cube: three faces become one.
    let mut m = made(&[CUBE]);
    run(&mut m, "delete_vertices vertices=[0]");
    assert_eq!(counts(&m), (7, 9, 4));
    assert!(m.is_closed());
    // One on the border is taken off the outline.
    let side = near(&grid, [2., 0., 0.]);
    let mut m = grid.clone();
    run(&mut m, &format!("delete_vertices vertices=[{side}]"));
    assert_eq!((m.vertex_count(), m.face_count()), (24, 15));
    let all: Vec<u32> = (0..8).collect();
    let cube = made(&[CUBE]);
    assert_eq!(refused(&cube, &format!("delete_vertices vertices={all:?}")), "nothing_left");

    // An inserted loop, deleted, leaves the cube as it was.
    let mut m = made(&[CUBE, "loop_cut edge=0 fraction=0.5"]);
    assert_eq!(counts(&m), (12, 20, 10));
    let ring: Vec<u32> = m
        .edges()
        .filter(|e| {
            let (a, b) = m.edge_vertices(*e);
            [a, b].iter().all(|v| at(&m, v.0).iter().any(|c| c.abs() < 1e-6))
        })
        .map(|e| e.0)
        .collect();
    assert_eq!(ring.len(), 4);
    run(&mut m, &format!("delete_edges edges={ring:?}"));
    assert_eq!(counts(&m), (8, 12, 6));
    assert_eq!(
        refused(&made(&["plane position=[0, 0, 0] size=1"]), "delete_edges edges=[0]"),
        "border_edge"
    );
}

#[test]
fn faces_come_loose_are_copied_and_cut() {
    let cube = made(&[CUBE]);
    let mut m = cube.clone();
    run(&mut m, "detach_faces faces=[1]");
    assert_eq!((m.face_count(), m.vertex_count(), m.shell_count()), (6, 12, 2));
    // The faces keep their places.
    for f in 0..6 {
        let corners = |m: &Mesh| -> Vec<[f32; 3]> {
            m.face_vertices(FaceId(f)).map(|v| m.position(v).unwrap()).collect()
        };
        assert_eq!(corners(&m), corners(&cube), "face {f}");
    }
    assert_eq!(refused(&m, "detach_faces faces=[1]"), "already_apart");
    let mut m = cube.clone();
    run(&mut m, "duplicate_faces faces=[0, 1, 2, 3, 4, 5] by=[3, 0, 0]");
    assert_eq!((m.face_count(), m.shell_count(), m.is_closed()), (12, 2, true));
    assert!((m.volume() - 16.).abs() < 1e-5);
    assert_eq!(refused(&m, "flip_faces faces=[0, 1]"), "part_of_a_shell");
    run(&mut m, "flip_faces faces=[6, 7, 8, 9, 10, 11]");
    assert!(m.volume().abs() < 1e-5);

    let mut m = cube.clone();
    run(&mut m, "extrude_each faces=[0, 1, 2, 3, 4, 5] distance=0.5");
    assert_eq!((m.face_count(), m.is_closed()), (30, true));
    assert!((m.volume() - (8. + 6. * 2.)).abs() < 1e-5, "{}", m.volume());
    let mut m = cube.clone();
    run(&mut m, "poke_faces faces=[0, 3]");
    assert_eq!((m.face_count(), m.vertex_count()), (12, 10));
    let mut m = cube.clone();
    run(&mut m, "triangulate_faces faces=[0, 1, 2, 3, 4, 5]");
    assert_eq!((m.face_count(), m.vertex_count()), (12, 8));
    let mut m = cube.clone();
    run(&mut m, "divide_faces faces=[0, 1, 2, 3, 4, 5] levels=2");
    assert_eq!(counts(&m), (98, 192, 96));
    assert!((m.volume() - 8.).abs() < 1e-5);
    // One face: the four beside it gain corners, not holes.
    let mut m = cube.clone();
    run(&mut m, "divide_faces faces=[0] levels=1");
    assert_eq!((m.face_count(), m.vertex_count(), m.is_closed()), (9, 13, true));
}

#[test]
fn vertices_are_connected_chamfered_merged_and_evened_out() {
    let plane = made(&["plane position=[0, 0, 0] size=2"]);
    let mut m = plane.clone();
    run(&mut m, "connect vertices=[0, 2]");
    assert_eq!(counts(&m), (4, 5, 2));
    assert_eq!(refused(&plane, "connect vertices=[0, 1]"), "nothing_to_connect");
    let mut m = plane.clone();
    run(&mut m, "chamfer_vertices vertices=[0, 1, 2, 3] fraction=0.25");
    assert_eq!(counts(&m), (8, 8, 1));
    let mut m = made(&[CUBE]);
    run(&mut m, "chamfer_vertices vertices=[0, 1, 2, 3, 4, 5, 6, 7] fraction=0.3");
    assert_eq!(counts(&m), (24, 36, 14), "a truncated cube");
    assert!(m.is_closed());

    let cube = made(&[CUBE]);
    let mut m = cube.clone();
    run(&mut m, "collapse_edges edges=[0]");
    assert_eq!(counts(&m), (7, 11, 6));
    let mut m = cube.clone();
    run(&mut m, "merge_near vertices=[0, 1] distance=2.5");
    assert_eq!(m.vertex_count(), 7);
    assert_eq!(refused(&cube, "merge_near vertices=[0, 1] distance=1"), "nothing_near");

    let mut m = made(&[GRID]);
    let mid = near(&m, [0.; 3]);
    run(&mut m, &format!("move_points vertices=[{mid}] by=[0, 0, 1]"));
    run(&mut m, &format!("average_points vertices=[{mid}] strength=1"));
    assert!(at(&m, mid)[2].abs() < 1e-6);
}

#[test]
fn borders_are_pulled_filled_and_bridged() {
    let mut m = made(&[CUBE, "remove_faces faces=[1]"]);
    let rim: Vec<u32> = m.edges().filter(|e| m.is_border_edge(*e)).map(|e| e.0).collect();
    assert_eq!(rim.len(), 4);
    let inside = m.edges().find(|e| !m.is_border_edge(*e)).unwrap();
    assert_eq!(
        refused(&m, &format!("extrude_edges edges=[{inside}] by=[0, 0, 1]")),
        "not_a_border"
    );
    let open = m.clone();
    run(&mut m, &format!("extrude_edges edges={rim:?} by=[0, 0, 1]"));
    assert_eq!((m.face_count(), m.vertex_count(), m.border_loop_count()), (9, 12, 1));
    let mut m = open.clone();
    run(&mut m, &format!("fill_holes edges=[{}]", rim[0]));
    assert_eq!((m.face_count(), m.is_closed()), (6, true));
    assert!((m.volume() - 8.).abs() < 1e-5, "{}", m.volume());

    // Two cubes facing each other, open: the whole rims, then one edge each.
    let mut m = made(&[CUBE, "cube position=[5, 0, 0] size=2"]);
    let side = |m: &Mesh, x: f32| {
        let on = |f: &FaceId| m.face_vertices(*f).all(|v| (at(m, v.0)[0] - x).abs() < 1e-5);
        m.faces().find(on).unwrap().0
    };
    let (a, b) = (side(&m, 1.), side(&m, 4.));
    run(&mut m, &format!("remove_faces faces=[{a}, {b}]"));
    let open = m.clone();
    let rim: Vec<u32> = m.edges().filter(|e| m.is_border_edge(*e)).map(|e| e.0).collect();
    run(&mut m, &format!("bridge_edges edges={rim:?}"));
    assert!(m.is_closed());
    assert!((m.volume() - (8. + 8. + 12.)).abs() < 1e-4, "{}", m.volume());
    let mut m = open;
    let top: Vec<u32> = rim
        .iter()
        .copied()
        .filter(|e| {
            let (a, b) = m.edge_vertices(EdgeId(*e));
            [a, b].iter().all(|v| at(&m, v.0)[2] > 0.9)
        })
        .collect();
    assert_eq!(top.len(), 2);
    run(&mut m, &format!("bridge_edges edges={top:?}"));
    assert_eq!((m.face_count(), m.shell_count()), (11, 1));
    assert_eq!(
        refused(
            &m,
            &format!("bridge_edges edges=[{}]", m.edges().find(|e| m.is_border_edge(*e)).unwrap())
        ),
        "not_two_rows"
    );
}

/// Whatever is chosen, a command either leaves a sound mesh or changes
/// nothing; and the list that ran replays to the same bytes.
#[test]
fn random_selections_stay_sound_and_replay() {
    let mut seed = 0x9e37_79b9u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut ran = BTreeSet::new();
    for start in [CUBE, GRID, "sphere position=[0, 0, 0] radius=1 segments=8 rings=5"] {
        for _ in 0..12 {
            let mut h = History::default();
            h.run(Command::parse(start).unwrap()).unwrap();
            for _ in 0..40 {
                if h.mesh().face_count() > 1500 || h.mesh().face_count() == 0 {
                    break;
                }
                let m = h.mesh();
                let mut some = |ids: Vec<u32>| -> Vec<u32> {
                    (0..1 + next() % 4).map(|_| ids[next() as usize % ids.len()]).collect()
                };
                let v = some(m.vertices().map(|v| v.0).collect());
                let e = some(m.edges().map(|v| v.0).collect());
                let f = some(m.faces().map(|v| v.0).collect());
                let x = (next() % 100) as f32 / 100. - 0.5;
                let line = match next() % 20 {
                    0 => format!("move_points vertices={v:?} by=[{x}, 0.1, 0]"),
                    1 => format!(
                        "turn_points vertices={v:?} center=[0, 0, 0] axis=[1, {x}, 0] degrees=20"
                    ),
                    2 => {
                        format!("scale_points vertices={v:?} center=[0, 0, 0] factor=[1.1, {x}, 1]")
                    }
                    3 => format!("average_points vertices={v:?} strength=0.5"),
                    4 => format!("merge_near vertices={v:?} distance=0.8"),
                    5 => format!("collapse_edges edges={e:?}"),
                    6 => format!("delete_vertices vertices={v:?}"),
                    7 => format!("delete_edges edges={e:?}"),
                    8 => format!("detach_faces faces={f:?}"),
                    9 => format!("duplicate_faces faces={f:?} by=[0, 0, 2]"),
                    10 => format!("extrude_each faces={f:?} distance={x}"),
                    11 => format!("poke_faces faces={f:?}"),
                    12 => format!("triangulate_faces faces={f:?}"),
                    13 => format!("divide_faces faces={f:?} levels=1"),
                    14 => format!("connect vertices={v:?}"),
                    15 => format!("chamfer_vertices vertices={v:?} fraction=0.2"),
                    16 => format!("extrude_edges edges={e:?} by=[0, 0, {x}]"),
                    17 => format!("fill_holes edges={e:?}"),
                    18 => format!("remove_faces faces={:?}", &f[..1]),
                    _ => format!("bridge_edges edges={e:?}"),
                };
                let command = Command::parse(&line).unwrap();
                let before = h.hash();
                match h.run(command) {
                    Ok(_) => {
                        assert_eq!(h.mesh().validate(), Vec::<String>::new(), "{line}");
                        ran.insert(line.split(' ').next().unwrap().to_string());
                    }
                    Err(_) => assert_eq!(h.hash(), before, "{line}"),
                }
            }
            let again = History::from_text(Mesh::new(), &h.to_text()).unwrap();
            assert_eq!(again.mesh().to_text(), h.mesh().to_text());
        }
    }
    assert!(ran.len() >= 18, "{ran:?}");
}
