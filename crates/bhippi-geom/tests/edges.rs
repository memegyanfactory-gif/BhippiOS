//! G4.23: the edge and vertex tools. Known answers on fixed inputs, the
//! kernel's invariants on random inputs, every command's dry run and
//! errors, and marks that survive saving, replay and the other tools.

use bhippi_geom::modifier::Modifier;
use bhippi_geom::{
    Command, EDGE_COMMANDS, EdgeId, FaceId, History, Mesh, Polys, Primitive, VertexId, edges, edit,
    ops,
};
use proptest::prelude::*;

fn cube() -> Mesh {
    Primitive::Cube { size: 1.0 }.mesh().unwrap()
}

fn grid(x: u32, y: u32, size: f64) -> Mesh {
    Primitive::Grid { size, x, y }.mesh().unwrap()
}

fn counts(m: &Mesh) -> (usize, usize, usize) {
    (m.vertex_count(), m.edge_count(), m.face_count())
}

fn sound(m: &Mesh) {
    let bad = m.validate();
    assert!(bad.is_empty(), "{bad:?}");
}

fn area(m: &Mesh) -> f64 {
    m.faces().map(|f| m.face_area(f)).sum()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn at(m: &Mesh, v: VertexId) -> [f32; 3] {
    m.position(v).unwrap()
}

/// The edge's direction, absolute per axis.
fn way(m: &Mesh, e: EdgeId) -> [f32; 3] {
    let (a, b) = m.edge_vertices(e);
    let (a, b) = (at(m, a), at(m, b));
    [0, 1, 2].map(|k| (b[k] - a[k]).abs())
}

/// The cube's four edges along z.
fn upright(m: &Mesh) -> Vec<EdgeId> {
    m.edges().filter(|e| way(m, *e)[2] > 0.5).collect()
}

/// The two opposite edges of a four-sided face.
fn opposite(m: &Mesh, f: FaceId) -> [EdgeId; 2] {
    let hs: Vec<_> = m.face_halfedges(f).collect();
    [hs[0].edge(), hs[2].edge()]
}

fn face_edges(m: &Mesh, f: FaceId) -> Vec<EdgeId> {
    m.face_halfedges(f).map(|h| h.edge()).collect()
}

fn border(m: &Mesh) -> Vec<EdgeId> {
    m.edges().filter(|e| m.is_border_edge(*e)).collect()
}

/// A 4 × 4 grid of size 4 with the middle 2 × 2 faces taken out.
fn grid_with_hole() -> Mesh {
    let mut g = grid(4, 4, 4.0);
    let middle: Vec<FaceId> = g
        .faces()
        .filter(|f| {
            let n = g.face_vertices(*f).count() as f32;
            let c = g.face_vertices(*f).fold([0f32; 2], |a, v| {
                let p = at(&g, v);
                [a[0] + p[0] / n, a[1] + p[1] / n]
            });
            c[0].abs() < 1.0 && c[1].abs() < 1.0
        })
        .collect();
    assert_eq!(middle.len(), 4);
    for f in middle {
        g.remove_face(f).unwrap();
    }
    g
}

/// Two squares facing each other: a box without sides.
fn two_squares() -> Mesh {
    Mesh::from_text(
        "bhippi-mesh 1\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
         f 0 1 2 3\nf 4 7 6 5\n",
    )
    .unwrap()
}

// ----- known answers -----

#[test]
fn subdivide_edges_known_answer() {
    let c = cube();
    let one = c.edges().next().unwrap();
    let m = edges::subdivide_edges(&c, &[one], 2).unwrap();
    sound(&m);
    // Two new points; the two faces beside the edge gain two corners each.
    assert_eq!(counts(&m), (10, 14, 6));
    assert!(close(m.volume(), 1.0, 1e-6));
    // The four upright edges once: each side is cut across into two.
    let m = edges::subdivide_edges(&c, &upright(&c), 1).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 20, 10));
    assert!(m.is_closed());
    assert!(close(m.volume(), 1.0, 1e-6));
    assert_eq!(edges::subdivide_edges(&c, &[one], 0).unwrap_err().code, "bad_value");
}

#[test]
fn connect_edges_known_answer() {
    let c = cube();
    let top = c.faces().find(|f| ops::face_normal(&c, *f)[2] > 0.9).unwrap();
    let pair = opposite(&c, top);
    let m = edges::connect_edges(&c, &pair, 1).unwrap();
    sound(&m);
    // The top is cut in two; the sides beside it gain a corner.
    assert_eq!(counts(&m), (10, 15, 7));
    let m = edges::connect_edges(&c, &pair, 2).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 18, 8));
    assert!(close(m.volume(), 1.0, 1e-6));
    // All four edges of the top, once each: joined to its middle.
    let m = edges::connect_edges(&c, &face_edges(&c, top), 1).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (13, 20, 9));
    // One edge alone joins nothing.
    assert_eq!(edges::connect_edges(&c, &pair[..1], 1).unwrap_err().code, "nothing_to_connect");
}

#[test]
fn offset_edge_loop_known_answer() {
    let g = grid(1, 2, 2.0);
    let middle: Vec<EdgeId> = g.edges().filter(|e| !g.is_border_edge(*e)).collect();
    assert_eq!(middle.len(), 1);
    let m = edges::offset_edge_loop(&g, &middle, 0.25).unwrap();
    sound(&m);
    // A new edge on each side of the middle one.
    assert_eq!(counts(&m), (10, 13, 4));
    assert!(close(area(&m), 4.0, 1e-9));
    // The new edges are a quarter of the way along the sides.
    let mut ys: Vec<f32> = m.vertices().map(|v| at(&m, v)[1]).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    assert_eq!(ys, [-1.0, -0.25, 0.0, 0.25, 1.0]);
    // Two edges that turn a corner in one face are refused.
    let c = cube();
    let corner: Vec<EdgeId> = face_edges(&c, FaceId(0))[..2].to_vec();
    assert_eq!(edges::offset_edge_loop(&c, &corner, 0.25).unwrap_err().code, "loop_turns");
    assert_eq!(edges::offset_edge_loop(&g, &middle, 0.5).unwrap_err().code, "bad_value");
}

#[test]
fn edge_split_known_answer() {
    // The middle row of a 2 × 2 grid, border to border: two pieces.
    let g = grid(2, 2, 2.0);
    let row: Vec<EdgeId> = g
        .edges()
        .filter(|e| !g.is_border_edge(*e))
        .filter(|e| {
            let (a, b) = g.edge_vertices(*e);
            at(&g, a)[1].abs() < 1e-6 && at(&g, b)[1].abs() < 1e-6
        })
        .collect();
    assert_eq!(row.len(), 2);
    let m = edges::edge_split(&g, &row).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 14, 4));
    assert_eq!(m.shell_count(), 2);
    assert_eq!(m.border_loop_count(), 2);
    // The rim of a cube's face: the face comes off.
    let c = cube();
    let m = edges::edge_split(&c, &face_edges(&c, FaceId(0))).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 16, 6));
    assert_eq!(m.shell_count(), 2);
    // One edge inside a closed surface cannot open.
    let one = c.edges().next().unwrap();
    assert_eq!(edges::edge_split(&c, &[one]).unwrap_err().code, "nothing_to_split");
}

#[test]
fn rip_vertices_known_answer() {
    let c = cube();
    let m = edges::rip_vertices(&c, &[VertexId(0)]).unwrap();
    sound(&m);
    // Three copies of the corner: a triangular hole opens there.
    assert_eq!(counts(&m), (10, 15, 6));
    assert_eq!(m.border_loop_count(), 1);
    // The middle of a 2 × 2 grid: the four faces come apart.
    let g = grid(2, 2, 2.0);
    let mid = g.vertices().find(|v| !g.is_border_vertex(*v)).unwrap();
    let m = edges::rip_vertices(&g, &[mid]).unwrap();
    sound(&m);
    assert_eq!(m.shell_count(), 4);
    assert!(close(area(&m), 4.0, 1e-9));
}

#[test]
fn dissolve_keeps_the_shape_without_holes() {
    // A vertex on the border: its two faces become one, no hole.
    let g = grid(2, 2, 2.0);
    let mid = g.vertices().find(|v| g.is_border_vertex(*v) && g.valence(*v) == 3).unwrap();
    let m = ops::dissolve_vertices(&g, &[mid]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (8, 10, 3));
    assert!(close(area(&m), 4.0, 1e-9));
    assert_eq!(m.border_loop_count(), 1);
    // A corner of the grid: its face loses the corner.
    let corner = g.vertices().find(|v| g.valence(*v) == 2).unwrap();
    let m = ops::dissolve_vertices(&g, &[corner]).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (8, 11, 4));
    assert!(close(area(&m), 3.5, 1e-9));
    // Edges between faces: the faces join, the outline stays.
    let inner: Vec<EdgeId> = g.edges().filter(|e| !g.is_border_edge(*e)).take(1).collect();
    let m = ops::dissolve_edges(&g, &inner).unwrap();
    sound(&m);
    assert_eq!(m.face_count(), 3);
    assert!(close(area(&m), 4.0, 1e-9));
    assert_eq!(m.border_loop_count(), 1);
}

#[test]
fn unsubdivide_known_answer() {
    let c = cube();
    let all: Vec<FaceId> = c.faces().collect();
    // Divided flat: un-subdividing gives the cube back, corner for corner.
    let divided = edit::divide_faces(&c, &all, 1).unwrap();
    assert_eq!(divided.face_count(), 24);
    let m = edges::unsubdivide(&divided, 1).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (8, 12, 6));
    assert!(close(m.volume(), 1.0, 1e-6));
    let mut want: Vec<[f32; 3]> = c.vertices().map(|v| at(&c, v)).collect();
    let mut got: Vec<[f32; 3]> = m.vertices().map(|v| at(&m, v)).collect();
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    got.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(got, want);
    // Twice divided, twice back.
    let twice = edit::divide_faces(&c, &all, 2).unwrap();
    assert_eq!(counts(&edges::unsubdivide(&twice, 2).unwrap()), (8, 12, 6));
    // Smoothed: the topology comes back.
    let smooth = ops::subdivide(&c, 1).unwrap();
    assert_eq!(counts(&edges::unsubdivide(&smooth, 1).unwrap()), (8, 12, 6));
    // A 2 × 2 grid is one face divided.
    let m = edges::unsubdivide(&grid(2, 2, 2.0), 1).unwrap();
    assert_eq!(counts(&m), (4, 4, 1));
    assert!(close(area(&m), 4.0, 1e-9));
    // A plain cube was never subdivided.
    assert_eq!(edges::unsubdivide(&c, 1).unwrap_err().code, "not_subdivided");
    let ball = Primitive::Sphere { radius: 1.0, segments: 8, rings: 4 }.mesh().unwrap();
    assert_eq!(edges::unsubdivide(&ball, 1).unwrap_err().code, "not_quads");
}

#[test]
fn target_weld_known_answer() {
    let c = cube();
    let (a, b) = c.edge_vertices(c.edges().next().unwrap());
    let target = at(&c, b);
    let m = edges::target_weld(&c, a, b).unwrap();
    sound(&m);
    // The edge between them goes; its two faces become triangles.
    assert_eq!(counts(&m), (7, 11, 6));
    assert!(m.is_closed());
    // The target stays where it was; nothing is at the moved vertex's place.
    let gone = at(&c, a);
    assert!(m.vertices().any(|v| at(&m, v) == target));
    assert!(m.vertices().all(|v| at(&m, v) != gone));
    assert_eq!(edges::target_weld(&c, a, a).unwrap_err().code, "same_vertex");
}

#[test]
fn spin_and_screw_known_answer() {
    let plane = Primitive::Plane { size: 1.0 }.mesh().unwrap();
    // The edge at x = 0.5 swept a quarter turn round the y axis.
    let side = *border(&plane)
        .iter()
        .find(|e| {
            let (a, b) = plane.edge_vertices(**e);
            at(&plane, a)[0] > 0.4 && at(&plane, b)[0] > 0.4
        })
        .unwrap();
    let m = edges::spin(&plane, &[side], [0.0; 3], [0.0, 1.0, 0.0], 90.0, 4).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (12, 16, 5));
    // Four strips one long, each a chord of 22.5° on a radius of 0.5.
    let band = 4.0 * (11.25f64).to_radians().sin();
    assert!(close(area(&m), 1.0 + band, 1e-6), "{}", area(&m));
    // One end on the axis: a fan of triangles.
    let (a, _) = plane.edge_vertices(side);
    let pivot = at(&plane, a).map(f64::from);
    let m = edges::spin(&plane, &[side], pivot, [0.0, 0.0, 1.0], 90.0, 3).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (7, 10, 4));
    assert_eq!(
        edges::spin(&plane, &[side], [0.0; 3], [0.0, 1.0, 0.0], 360.0, 8).unwrap_err().code,
        "full_turn"
    );
    let inner = cube().edges().next().unwrap();
    assert_eq!(
        edges::spin(&cube(), &[inner], [0.0; 3], [0.0, 0.0, 1.0], 90.0, 4).unwrap_err().code,
        "not_a_border"
    );
    // Two turns of eight steps rising one each turn.
    let m = edges::screw(&plane, &[side], [0.0; 3], [0.0, 0.0, 1.0], 2.0, 8, 1.0).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (4 + 2 * 16, 4 + 16 + 2 * 16, 17));
    let top = m.vertices().map(|v| at(&m, v)[2]).fold(f32::MIN, f32::max);
    assert!((top - 2.0).abs() < 1e-5, "{top}");
}

#[test]
fn grid_fill_known_answer() {
    let g = grid_with_hole();
    assert_eq!(g.border_loop_count(), 2);
    let hole = border(&g)
        .into_iter()
        .find(|e| {
            let (a, _) = g.edge_vertices(*e);
            let p = at(&g, a);
            p[0].abs() < 1.5 && p[1].abs() < 1.5
        })
        .unwrap();
    let m = edges::grid_fill(&g, hole, 2).unwrap();
    sound(&m);
    // Four faces and one point in the middle; the hole is gone.
    assert_eq!(m.face_count(), 16);
    assert_eq!(m.vertex_count(), g.vertex_count() + 1);
    assert_eq!(m.border_loop_count(), 1);
    assert!(close(area(&m), 16.0, 1e-6));
    assert!(m.vertices().any(|v| at(&m, v) == [0.0, 0.0, 0.0]));
    assert_eq!(edges::grid_fill(&g, hole, 4).unwrap_err().code, "bad_value");
    // A hole of three edges cannot take a grid.
    let t = Mesh::from_text("bhippi-mesh 1\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n").unwrap();
    let e = t.edges().next().unwrap();
    assert_eq!(edges::grid_fill(&t, e, 1).unwrap_err().code, "odd_border");
}

#[test]
fn bridge_loops_known_answer() {
    let s = two_squares();
    let all: Vec<EdgeId> = s.edges().collect();
    // One segment: the same box `bridge` makes.
    let m = edges::bridge_loops(&s, &all, 1, 0).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (8, 12, 6));
    assert!(m.is_closed());
    let old = ops::bridge(&s, all[0], all[4]).unwrap();
    assert_eq!(counts(&m), counts(&old));
    assert!(close(m.volume(), old.volume(), 1e-9));
    // Three segments: two rings of new points between.
    let m = edges::bridge_loops(&s, &all, 3, 0).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (16, 28, 14));
    assert!(m.is_closed());
    // The squares face each other's way in, so the box is inside out.
    assert!(close(m.volume().abs(), 1.0, 1e-6), "{}", m.volume());
    assert!(close(m.volume(), old.volume(), 1e-6));
    // A twist pairs the corners one step round: still closed.
    let m = edges::bridge_loops(&s, &all, 2, 1).unwrap();
    sound(&m);
    assert!(m.is_closed());
    // Open rows: one edge of each square.
    let rows = [all[0], all[4]];
    let m = edges::bridge_loops(&s, &rows, 2, 0).unwrap();
    sound(&m);
    assert_eq!(counts(&m), (10, 13, 4));
    assert_eq!(edges::bridge_loops(&s, &rows, 1, 1).unwrap_err().code, "twist_open");
}

// ----- marks -----

fn run(m: &mut Mesh, line: &str) {
    Command::parse(line).unwrap().apply(m).unwrap_or_else(|e| panic!("{line}: {e}"));
    sound(m);
}

#[test]
fn marks_are_kept_through_text_replay_and_other_tools() {
    let mut m = cube();
    let up = upright(&m);
    let ids = |e: &[EdgeId]| e.iter().map(|e| e.0.to_string()).collect::<Vec<_>>().join(", ");
    run(&mut m, &format!("mark_sharp edges=[{}]", ids(&up)));
    run(&mut m, &format!("mark_seam edges=[{}]", ids(&up[..2])));
    run(&mut m, &format!("crease edges=[{}] weight=0.5", ids(&up[..1])));
    assert_eq!(m.marks.sharp_edges().len(), 4);
    assert_eq!(m.marks.seams().len(), 2);
    assert_eq!(m.marks.creased(), vec![(up[0], 0.5)]);
    // Saved as text and read back, byte for byte.
    let text = m.to_text();
    assert!(text.contains(" sharp seam crease=0.5\n"), "{text}");
    let back = Mesh::from_text(&text).unwrap();
    assert_eq!(back.to_text(), text);
    assert_eq!(back.marks.sharp_edges().len(), 4);
    // Cleared again.
    let mut cleared = back.clone();
    run(&mut cleared, &format!("clear_sharp edges=[{}]", ids(&up)));
    run(&mut cleared, &format!("clear_seam edges=[{}]", ids(&up)));
    run(&mut cleared, &format!("crease edges=[{}] weight=0", ids(&up)));
    assert!(cleared.marks.is_empty());
    // Through a tool that rebuilds: every piece of a cut edge keeps the mark.
    let mut cut = m.clone();
    run(&mut cut, &format!("subdivide_edges edges=[{}] cuts=1", ids(&up)));
    assert_eq!(cut.marks.sharp_edges().len(), 8);
    assert_eq!(cut.marks.seams().len(), 4);
    // Through a kernel split: both halves.
    let mut split = m.clone();
    run(&mut split, &format!("split_edge edge={} position=[0.5, 0.5, 0]", up[0].0));
    assert_eq!(split.marks.sharp_edges().len(), 5);
    // Replay of a saved history gives the same marks.
    let mut h = History::new(cube());
    for line in [
        format!("mark_sharp edges=[{}]", ids(&up)),
        format!("subdivide_edges edges=[{}] cuts=2", ids(&up[..1])),
        format!("crease edges=[{}] weight=1", ids(&up[1..2])),
    ] {
        h.run(Command::parse(&line).unwrap()).unwrap();
    }
    let again = History::from_text(cube(), &h.to_text()).unwrap();
    assert_eq!(again.mesh(), h.mesh());
    assert_eq!(again.mesh().marks.sharp_edges().len(), 6);
    assert_eq!(again.mesh().to_text(), h.mesh().to_text());
    // Undo takes a mark back.
    h.undo();
    assert!(h.mesh().marks.creased().is_empty());
    // A missing edge or a bad weight is refused and changes nothing.
    let before = m.clone();
    for line in ["mark_sharp edges=[999]", "crease edges=[0] weight=2"] {
        assert!(Command::parse(line).unwrap().apply(&mut m).is_err(), "{line}");
        assert_eq!(m, before);
    }
}

#[test]
fn subdivision_reads_creases() {
    let mut c = cube();
    let all: Vec<EdgeId> = c.edges().collect();
    let plain = Modifier::Subdivision { levels: 2 }.apply(&c, &Default::default()).unwrap();
    assert!(plain.volume() < 0.8, "{}", plain.volume());
    edges::set_marks(&mut c, &all, |m| m.crease = 1.0).unwrap();
    // Every edge fully creased: the cube stays a cube.
    let sharp = Modifier::Subdivision { levels: 2 }.apply(&c, &Default::default()).unwrap();
    sound(&sharp);
    assert_eq!(sharp.face_count(), plain.face_count());
    assert!(close(sharp.volume(), 1.0, 1e-6), "{}", sharp.volume());
    // Half a crease: sharp for one level, then smooth; between the two.
    edges::set_marks(&mut c, &all, |m| m.crease = 0.5).unwrap();
    let half = Modifier::Subdivision { levels: 2 }.apply(&c, &Default::default()).unwrap();
    assert!(half.volume() > plain.volume() + 0.01 && half.volume() < 1.0 - 0.01);
    // The Smooth command reads them too.
    let mut s = c.clone();
    edges::set_marks(&mut s, &all, |m| m.crease = 1.0).unwrap();
    let smooth = ops::subdivide(&s, 1).unwrap();
    assert!(close(smooth.volume(), 1.0, 1e-6));
    // Without marks nothing changes: the same bytes as before creases.
    let p = Polys::from_mesh(&cube()).0;
    let a = bhippi_geom::modifier::catmull_clark(&p);
    let b = bhippi_geom::modifier::catmull_clark_creased(&p, &Default::default()).0;
    assert_eq!(a, b);
}

// ----- every command: dry run and precise errors -----

fn ids(e: &[EdgeId]) -> String {
    e.iter().map(|e| e.0.to_string()).collect::<Vec<_>>().join(", ")
}

/// A mesh each command can work on, and one use of it there.
fn sample(name: &str) -> (Mesh, String) {
    let c = cube();
    let top = c.faces().find(|f| ops::face_normal(&c, *f)[2] > 0.9).unwrap();
    let rim = face_edges(&c, top);
    let mut marked = c.clone();
    edges::set_marks(&mut marked, &rim, |m| {
        m.sharp = true;
        m.seam = true;
    })
    .unwrap();
    let mut open = c.clone();
    open.remove_face(top).unwrap();
    let hole = border(&open);
    let all: Vec<FaceId> = c.faces().collect();
    match name {
        "subdivide_edges" => (c, format!("subdivide_edges edges=[{}] cuts=2", rim[0].0)),
        "offset_edge_loop" => (c, format!("offset_edge_loop edges=[{}] fraction=0.25", rim[0].0)),
        "connect_edges" => {
            let pair = opposite(&c, top);
            (c, format!("connect_edges edges=[{}] cuts=1", ids(&pair)))
        }
        "edge_split" => (c, format!("edge_split edges=[{}]", ids(&rim))),
        "rip_vertices" => (c, "rip_vertices vertices=[0]".into()),
        "unsubdivide" => (edit::divide_faces(&c, &all, 1).unwrap(), "unsubdivide levels=1".into()),
        "target_weld" => {
            let (a, b) = c.edge_vertices(rim[0]);
            (c, format!("target_weld from={a} to={b}"))
        }
        "spin" => (
            open,
            format!(
                "spin edges=[{}] center=[0, 0, 0] axis=[0, 0, 1] degrees=90 steps=4",
                hole[0].0
            ),
        ),
        "screw" => (
            open,
            format!(
                "screw edges=[{}] center=[0, 0, 0] axis=[0, 0, 1] turns=1 steps=8 height=1",
                hole[0].0
            ),
        ),
        "grid_fill" => (open, format!("grid_fill edge={} span=1", hole[0].0)),
        "bridge_loops" => {
            let s = two_squares();
            let all: Vec<EdgeId> = s.edges().collect();
            (s, format!("bridge_loops edges=[{}] segments=2 twist=0", ids(&all)))
        }
        "mark_sharp" => (c, format!("mark_sharp edges=[{}]", ids(&rim))),
        "mark_seam" => (c, format!("mark_seam edges=[{}]", ids(&rim))),
        "crease" => (c, format!("crease edges=[{}] weight=0.75", ids(&rim))),
        "clear_sharp" => (marked, format!("clear_sharp edges=[{}]", ids(&rim))),
        "clear_seam" => (marked, format!("clear_seam edges=[{}]", ids(&rim))),
        other => panic!("no sample for `{other}`"),
    }
}

#[test]
fn every_edge_command_has_a_dry_run_and_precise_errors() {
    for spec in EDGE_COMMANDS {
        let (base, line) = sample(spec.name);
        let command = Command::parse(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(command.name(), spec.name);
        assert_eq!(command.to_string(), line, "the text form is canonical");
        let would = command.dry_run(&base).unwrap_or_else(|e| panic!("{line}: {e}"));
        let mut real = base.clone();
        assert_eq!(command.apply(&mut real).unwrap(), would, "{line}");
        sound(&real);
        assert_ne!(real, base, "`{line}` did nothing");

        let wrong = line.replacen(spec.name, &format!("{}x", spec.name), 1);
        let e = Command::parse(&wrong).unwrap_err();
        assert_eq!(e.code, "unknown_command", "{wrong}");
        assert!(e.did_you_mean.iter().any(|n| n == spec.name), "{wrong}: {:?}", e.did_you_mean);
        for param in spec.params {
            let wrong = line.replacen(&format!("{}=", param.name), &format!("{}x=", param.name), 1);
            let e = Command::parse(&wrong).unwrap_err();
            assert_eq!(e.code, "unknown_parameter", "{wrong}");
            assert_eq!(e.did_you_mean, [param.name], "{wrong}");
            let call = bhippi_geom::Call::parse(&line).unwrap();
            let without = bhippi_geom::Call {
                name: call.name.clone(),
                args: call.args.iter().filter(|(k, _)| k != param.name).cloned().collect(),
            };
            let e = Command::from_call(&without).unwrap_err();
            assert_eq!(e.code, "missing_parameter", "{line} without {}", param.name);
            let mut bad = call.clone();
            for (k, v) in &mut bad.args {
                if k == param.name {
                    *v = bhippi_geom::Value::Word("wrong".into());
                }
            }
            let e = Command::from_call(&bad).unwrap_err();
            assert_eq!(e.code, "wrong_type", "{line} with {}=wrong", param.name);
            assert!(!e.fix.is_empty() && !param.about.is_empty());
        }
        // A refusal leaves the mesh as it was.
        let mut empty = Mesh::new();
        if Command::parse(&line).unwrap().apply(&mut empty).is_err() {
            assert_eq!(empty, Mesh::new(), "{line}");
        }
    }
}

// ----- soundness on random inputs -----

fn shapes() -> Vec<Mesh> {
    let c = cube();
    let all: Vec<FaceId> = c.faces().collect();
    vec![
        c.clone(),
        Primitive::Sphere { radius: 1.0, segments: 8, rings: 5 }.mesh().unwrap(),
        Primitive::Cylinder { radius: 1.0, depth: 2.0, segments: 7 }.mesh().unwrap(),
        Primitive::Torus { major_radius: 2.0, minor_radius: 0.5, major: 8, minor: 5 }
            .mesh()
            .unwrap(),
        grid(3, 3, 2.0),
        grid_with_hole(),
        edit::divide_faces(&c, &all, 1).unwrap(),
        two_squares(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]
    #[test]
    fn random_edge_tools_keep_the_mesh_sound(
        shape in 0usize..8,
        op in 0usize..12,
        pick in proptest::collection::vec(0usize..1000, 1..5),
        amount in 0.05f64..0.45,
        n in 1u32..4,
    ) {
        let m = &shapes()[shape];
        let edges: Vec<EdgeId> = pick.iter().map(|i| m.edges().nth(i % m.edge_count()).unwrap()).collect();
        let verts: Vec<VertexId> = pick.iter().map(|i| m.vertices().nth(i % m.vertex_count()).unwrap()).collect();
        let rims = border(m);
        let rim: Vec<EdgeId> = if rims.is_empty() {
            edges.clone()
        } else {
            pick.iter().map(|i| rims[i % rims.len()]).collect()
        };
        let axis = [amount - 0.2, 1.0 - amount, 0.3];
        let out = match op {
            0 => edges::subdivide_edges(m, &edges, n),
            1 => edges::connect_edges(m, &edges, n),
            2 => edges::offset_edge_loop(m, &edges, amount),
            3 => edges::edge_split(m, &edges),
            4 => edges::rip_vertices(m, &verts),
            5 => edges::unsubdivide(m, 1),
            6 => edges::target_weld(m, verts[0], verts[verts.len() - 1]),
            7 => edges::spin(m, &rim, [0.0, amount, 0.0], axis, 200.0 * amount, n * 3),
            8 => edges::screw(m, &rim, [amount, 0.0, 0.0], axis, amount * 4.0, 3 + n, amount),
            9 => edges::grid_fill(m, rim[0], n),
            10 => edges::bridge_loops(m, &rim, n, pick[0] as u32 % 4),
            _ => ops::dissolve_vertices(m, &verts[..1]),
        };
        if let Ok(r) = out {
            let bad = r.validate();
            prop_assert!(bad.is_empty(), "op {op}: {bad:?}");
            prop_assert!(r.pinched_vertices().is_empty(), "op {op}: pinched");
        }
    }

    #[test]
    fn random_marks_survive_text_and_tools(
        shape in 0usize..8,
        pick in proptest::collection::vec(0usize..1000, 1..6),
        weight in 0.0f32..1.0,
        cuts in 1u32..3,
    ) {
        let mut m = shapes()[shape].clone();
        let edges: Vec<EdgeId> = pick.iter().map(|i| m.edges().nth(i % m.edge_count()).unwrap()).collect();
        edges::set_marks(&mut m, &edges, |k| { k.sharp = true; k.crease = weight; }).unwrap();
        let text = m.to_text();
        let back = Mesh::from_text(&text).unwrap();
        prop_assert_eq!(back.to_text(), text);
        prop_assert_eq!(back.marks.sharp_edges().len(), m.marks.sharp_edges().len());
        // Cut every marked edge: each keeps its mark on all its pieces.
        let mut cut = m.clone();
        let line = format!("subdivide_edges edges=[{}] cuts={cuts}", ids(&m.marks.sharp_edges()));
        Command::parse(&line).unwrap().apply(&mut cut).unwrap();
        prop_assert_eq!(cut.marks.sharp_edges().len(), m.marks.sharp_edges().len() * (cuts as usize + 1));
        for (e, _) in cut.marks.iter() {
            prop_assert!(cut.has_edge(e));
        }
    }
}
