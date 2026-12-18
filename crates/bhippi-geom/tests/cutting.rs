//! G4.22 cutting tools: known answers for the knife, loop cuts with a
//! slide, multi-cut, bisect and the slides, and the kernel's promises on
//! random input (always a sound mesh, closed stays closed, same bytes).

use bhippi_geom::cut::{self, Keep, Stop};
use bhippi_geom::ops;
use bhippi_geom::{Command, EdgeId, FaceId, Mesh, Primitive, VertexId};
use proptest::prelude::*;

fn cube() -> Mesh {
    Primitive::Cube { size: 2.0 }.mesh().unwrap()
}

/// 4 × 4 squares of 1 m from -2 to 2, facing +z.
fn grid() -> Mesh {
    Primitive::Grid { size: 4.0, x: 4, y: 4 }.mesh().unwrap()
}

fn counts(m: &Mesh) -> (usize, usize, usize) {
    (m.vertex_count(), m.edge_count(), m.face_count())
}

fn sound(m: &Mesh) {
    let bad = m.validate();
    assert!(bad.is_empty(), "{bad:?}");
}

fn at(m: &Mesh, v: VertexId) -> [f64; 3] {
    m.position(v).unwrap().map(f64::from)
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5)
}

/// The vertex at a place.
fn vertex(m: &Mesh, p: [f64; 3]) -> VertexId {
    m.vertices().find(|v| close(at(m, *v), p)).unwrap_or_else(|| panic!("no vertex at {p:?}"))
}

/// The edge between two places.
fn edge(m: &Mesh, a: [f64; 3], b: [f64; 3]) -> EdgeId {
    m.find_halfedge(vertex(m, a), vertex(m, b)).expect("an edge").edge()
}

/// A place `t` of the way from `a` to `b` along their edge.
fn stop(m: &Mesh, a: [f64; 3], b: [f64; 3], t: f64) -> Stop {
    let e = edge(m, a, b);
    let t = if m.edge_vertices(e).0 == vertex(m, a) { t } else { 1.0 - t };
    Stop::on_edge(m, e, t)
}

fn run(m: &mut Mesh, line: &str) -> bhippi_geom::Change {
    let c = Command::parse(line).unwrap().apply(m).unwrap_or_else(|e| panic!("{line}: {e}"));
    sound(m);
    c
}

// ----- loop cut and slide -----

#[test]
fn loop_cuts_known_answer() {
    let m = cube();
    // The ring round the cube's four sides crosses the vertical edges.
    let e = edge(&m, [-1., -1., -1.], [-1., -1., 1.]);
    let r = cut::loop_cuts(&m, e, 3, 0.0).unwrap();
    sound(&r);
    // Four quads, each in four: 6 + 12 faces, 8 + 12 points.
    assert_eq!(counts(&r), (20, 36, 18));
    assert!(r.is_closed());
    assert!((r.volume() - 8.0).abs() < 1e-9);
    let mut heights: Vec<i64> = r.vertices().map(|v| (at(&r, v)[2] * 1e4).round() as i64).collect();
    heights.sort();
    heights.dedup();
    assert_eq!(heights, [-10000, -5000, 0, 5000, 10000]);

    // Slid half a gap: the loops keep their spacing.
    let r = cut::loop_cuts(&m, e, 3, 0.5).unwrap();
    let mut heights: Vec<i64> = r.vertices().map(|v| (at(&r, v)[2] * 1e4).round() as i64).collect();
    heights.sort();
    heights.dedup();
    // Slid away from the edge's first vertex.
    let from_top = at(&m, m.edge_vertices(e).0)[2] > 0.0;
    let want = if from_top {
        [-10000, -7500, -2500, 2500, 10000]
    } else {
        [-10000, -2500, 2500, 7500, 10000]
    };
    assert_eq!(heights, want);

    // One loop in the middle is the old loop cut at a half.
    let one = cut::loop_cuts(&m, e, 1, 0.0).unwrap();
    let old = ops::loop_cut(&m, e, 0.5).unwrap();
    assert_eq!(counts(&one), counts(&old));
    assert!((one.volume() - old.volume()).abs() < 1e-12);

    // The preview shows each loop across each quad.
    assert_eq!(cut::loop_cuts_lines(&m, e, 2, 0.0).len(), 8);
    assert_eq!(cut::loop_cuts(&m, e, 0, 0.0).unwrap_err().code, "bad_value");
    assert_eq!(cut::loop_cuts(&m, e, 2, 1.0).unwrap_err().code, "bad_value");
    let tri = Primitive::Cone { radius: 1.0, depth: 1.0, segments: 3 }.mesh().unwrap();
    let side = tri.edges().find(|e| tri.face(e.half(0)).is_some()).unwrap();
    assert_eq!(cut::loop_cuts(&tri, side, 1, 0.0).unwrap_err().code, "no_ring");
}

// ----- multi-cut -----

#[test]
fn multi_cut_known_answer() {
    let m = cube();
    // Across the front (-y) from the middle of its left edge to the middle
    // of its right edge, then on round the +x side to its back edge.
    let path = [
        stop(&m, [-1., -1., -1.], [-1., -1., 1.], 0.5),
        stop(&m, [1., -1., -1.], [1., -1., 1.], 0.5),
        stop(&m, [1., 1., -1.], [1., 1., 1.], 0.5),
    ];
    let r = cut::cut_path(&m, &path).unwrap();
    sound(&r);
    assert_eq!(counts(&r), (11, 17, 8));
    assert!(r.is_closed());
    assert!((r.volume() - 8.0).abs() < 1e-9);
    for p in [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.]] {
        vertex(&r, p);
    }

    // Corner to corner: two triangles, no new point.
    let diagonal = [
        stop(&m, [-1., -1., -1.], [1., -1., -1.], 0.0),
        stop(&m, [1., -1., 1.], [-1., -1., 1.], 0.0),
    ];
    let r = cut::cut_path(&m, &diagonal).unwrap();
    assert_eq!(counts(&r), (8, 13, 7));

    // The same through the command, ids written as numbers.
    let mut c = m.clone();
    let (Stop::Edge(a, ta), Stop::Edge(b, tb)) = (path[0], path[1]) else { panic!() };
    run(&mut c, &format!("multi_cut stops=[{}, {ta}, {}, {tb}]", a.0, b.0));
    assert_eq!(counts(&c), (10, 15, 7));

    // Places that share no face; a single place; along an edge.
    let apart = [path[0], stop(&m, [1., 1., -1.], [1., 1., 1.], 0.5)];
    assert_eq!(cut::cut_path(&m, &apart).unwrap_err().code, "not_on_one_face");
    assert_eq!(cut::cut_path(&m, &path[..1]).unwrap_err().code, "nothing_selected");
    let along = [
        stop(&m, [-1., -1., -1.], [1., -1., -1.], 0.0),
        stop(&m, [-1., -1., -1.], [1., -1., -1.], 1.0),
    ];
    assert_eq!(cut::cut_path(&m, &along).unwrap_err().code, "nothing_cut");
    let mut c = m.clone();
    let e = Command::parse("multi_cut stops=[0.5, 0.5, 1, 0.5]").unwrap().apply(&mut c);
    assert_eq!(e.unwrap_err().code, "bad_value");
    assert_eq!(c, m);
}

// ----- knife -----

#[test]
fn knife_cuts_the_surface_seen_or_everything_behind() {
    let m = cube();
    // A line across the front from edge to edge, looking at it (+y).
    let line = [[-1., -1., 0.2], [1., -1., 0.2]];
    let r = cut::knife_path(&m, &line, [0., 1., 0.], false).unwrap();
    sound(&r);
    assert_eq!(counts(&r), (10, 15, 7));
    assert!(r.is_closed());
    vertex(&r, [-1., -1., 0.2]);
    vertex(&r, [1., -1., 0.2]);
    // Through: the back and both ends are cut too.
    let r = cut::knife_path(&m, &line, [0., 1., 0.], true).unwrap();
    assert_eq!(counts(&r), (12, 20, 10));
    assert!((r.volume() - 8.0).abs() < 1e-9);
    // The preview is the same lines.
    assert_eq!(cut::knife_lines(&m, &line, [0., 1., 0.], false).len(), 1);
    assert_eq!(cut::knife_lines(&m, &line, [0., 1., 0.], true).len(), 4);

    // From the back the front is not seen: nothing to cut.
    let e = cut::knife_path(&m, &line, [0., -1., 0.], false).unwrap_err();
    assert_eq!(e.code, "nothing_cut");
    assert_eq!(
        cut::knife_path(&m, &line[..1], [0., 1., 0.], false).unwrap_err().code,
        "nothing_selected"
    );
    assert_eq!(cut::knife_path(&m, &line, [0.; 3], false).unwrap_err().code, "bad_value");
}

#[test]
fn knife_points_inside_faces_steer_the_cut() {
    let g = grid();
    let down = [0., 0., -1.];
    // Corner to corner through grid points: two squares split diagonally.
    let r = cut::knife_path(&g, &[[-1.5, -1.5, 0.], [1.5, 1.5, 0.]], down, false).unwrap();
    sound(&r);
    assert_eq!(counts(&g).0, counts(&r).0);
    assert_eq!(counts(&r).2, counts(&g).2 + 2);
    // Right, then up: the turn inside a square joins the two lines there.
    let bent = [[-1.5, -0.5, 0.], [-0.5, -0.5, 0.], [-0.5, 1.5, 0.]];
    let r = cut::knife_path(&g, &bent, down, false).unwrap();
    sound(&r);
    assert_eq!(counts(&r).0, counts(&g).0 + 3);
    assert_eq!(counts(&r).2, counts(&g).2 + 2);
    for p in [[-1., -0.5, 0.], [-0.5, 0., 0.], [-0.5, 1., 0.]] {
        vertex(&r, p);
    }
    let area: f64 = r.faces().map(|f| r.face_area(f)).sum();
    assert!((area - 16.0).abs() < 1e-9);
    // The command, with its view and switch.
    let mut c = g.clone();
    run(
        &mut c,
        "knife_path points=[-1.5, -0.5, 0, -0.5, -0.5, 0, -0.5, 1.5, 0] view=[0, 0, -1] through=0",
    );
    assert_eq!(counts(&c), counts(&r));
    let mut c = g.clone();
    let e = Command::parse("knife_path points=[0, 0, 0, 1, 1, 0] view=[0, 0, -1] through=2")
        .unwrap()
        .apply(&mut c);
    assert_eq!(e.unwrap_err().code, "bad_value");
}

// ----- bisect -----

#[test]
fn bisect_keeps_a_side_and_fills_the_cut() {
    let m = cube();
    let (o, up) = ([0.; 3], [0., 0., 1.]);
    let both = cut::bisect(&m, o, up, Keep::Both, false).unwrap();
    assert_eq!(counts(&both), (12, 20, 10));
    assert!(both.is_closed());

    let open = cut::bisect(&m, o, up, Keep::Front, false).unwrap();
    sound(&open);
    assert_eq!(counts(&open), (8, 12, 5));
    assert_eq!(open.border_loop_count(), 1);
    assert!(open.vertices().all(|v| at(&open, v)[2] >= -1e-6));

    let top = cut::bisect(&m, o, up, Keep::Front, true).unwrap();
    sound(&top);
    assert_eq!(counts(&top), (8, 12, 6));
    assert!(top.is_closed());
    assert!((top.volume() - 4.0).abs() < 1e-9);

    let low = cut::bisect(&m, [0., 0., 0.5], up, Keep::Back, true).unwrap();
    assert!(low.is_closed());
    assert!((low.volume() - 6.0).abs() < 1e-9);
    assert!(low.vertices().all(|v| at(&low, v)[2] <= 0.5 + 1e-6));

    // A plane past the model leaves nothing on the far side.
    let e = cut::bisect(&m, [0., 0., 5.], up, Keep::Front, false).unwrap_err();
    assert_eq!(e.code, "nothing_left");
    assert_eq!(cut::bisect(&m, o, [0.; 3], Keep::Both, false).unwrap_err().code, "bad_value");
    let mut c = m.clone();
    run(&mut c, "bisect point=[0, 0, 0] normal=[0, 0, 1] keep=2 fill=1");
    assert!((c.volume() - 4.0).abs() < 1e-9);
    let e = Command::parse("bisect point=[0, 0, 0] normal=[0, 0, 1] keep=3 fill=0")
        .unwrap()
        .apply(&mut c.clone());
    assert_eq!(e.unwrap_err().code, "bad_value");
}

// ----- slides -----

#[test]
fn edge_slide_moves_the_line_along_its_rails() {
    let g = grid();
    let middle: Vec<EdgeId> = g
        .edges()
        .filter(|e| {
            let (a, b) = g.edge_vertices(*e);
            at(&g, a)[0].abs() < 1e-9 && at(&g, b)[0].abs() < 1e-9
        })
        .collect();
    assert_eq!(middle.len(), 4);
    let mut one = g.clone();
    let moved = cut::edge_slide(&mut one, &middle, 0.5, false).unwrap();
    assert_eq!(moved.len(), 5);
    let xs: Vec<f64> = moved.iter().map(|v| at(&one, *v)[0]).collect();
    assert!(xs.iter().all(|x| (x.abs() - 0.5).abs() < 1e-6), "{xs:?}");
    assert!(xs.iter().all(|x| x.signum() == xs[0].signum()));
    let mut other = g.clone();
    let back = cut::edge_slide(&mut other, &middle, -0.5, false).unwrap();
    assert!(back.iter().all(|v| (at(&other, *v)[0] + xs[0]).abs() < 1e-6));
    // Ids and faces stay.
    assert_eq!(counts(&one), counts(&g));
    assert_eq!(one.to_text().lines().filter(|l| l.starts_with('f')).count(), 16);

    // Rails of different lengths: a share each, or with `even` the same
    // distance for all.
    let mut uneven = g.clone();
    let side = xs[0].signum();
    for v in uneven.vertices().collect::<Vec<_>>() {
        let p = at(&uneven, v);
        if (p[0] - side).abs() < 1e-9 && p[1] > 0.5 {
            uneven.set_position(v, [(side * 1.5) as f32, p[1] as f32, p[2] as f32]).unwrap();
        }
    }
    let mut shares = uneven.clone();
    cut::edge_slide(&mut shares, &middle, 0.5, false).unwrap();
    let mut even = uneven.clone();
    cut::edge_slide(&mut even, &middle, 0.5, true).unwrap();
    let far = |m: &Mesh| -> Vec<f64> { moved.iter().map(|v| at(m, *v)[0].abs()).collect() };
    assert!(far(&shares).iter().any(|d| (d - 0.75).abs() < 1e-6), "{:?}", far(&shares));
    assert!(far(&even).iter().all(|d| (d - 0.5).abs() < 1e-6), "{:?}", far(&even));

    // Through the command: one step that keeps every id.
    let mut c = g.clone();
    let ids: Vec<u32> = middle.iter().map(|e| e.0).collect();
    let change = run(&mut c, &format!("edge_slide edges={ids:?} amount=0.5 even=1"));
    assert!(!change.rebuilt);
    assert_eq!(change.moved_vertices.len(), 5);
    let e = cut::edge_slide(&mut g.clone(), &middle, 1.5, false).unwrap_err();
    assert_eq!(e.code, "bad_value");
    assert_eq!(
        cut::edge_slide(&mut g.clone(), &[], 0.5, false).unwrap_err().code,
        "nothing_selected"
    );
}

#[test]
fn vertex_slide_moves_along_one_edge() {
    let m = cube();
    let (a, b) = (vertex(&m, [-1., -1., -1.]), vertex(&m, [1., -1., -1.]));
    let mut c = m.clone();
    let change = run(&mut c, &format!("vertex_slide vertex={} toward={} amount=0.25", a.0, b.0));
    assert_eq!(change.moved_vertices, [a]);
    assert!(close(at(&c, a), [-0.5, -1., -1.]));
    let far = vertex(&m, [1., 1., 1.]);
    let e = cut::vertex_slide(&mut m.clone(), a, far, 0.5).unwrap_err();
    assert_eq!(e.code, "not_neighbours");
    assert_eq!(cut::vertex_slide(&mut m.clone(), a, b, 1.5).unwrap_err().code, "bad_value");
}

// ----- random input -----

fn shapes() -> Vec<Mesh> {
    vec![
        cube(),
        Primitive::Sphere { radius: 1.0, segments: 8, rings: 5 }.mesh().unwrap(),
        Primitive::Cylinder { radius: 1.0, depth: 2.0, segments: 7 }.mesh().unwrap(),
        Primitive::Torus { major_radius: 2.0, minor_radius: 0.5, major: 8, minor: 5 }
            .mesh()
            .unwrap(),
        grid(),
        Primitive::Cone { radius: 1.0, depth: 1.0, segments: 6 }.mesh().unwrap(),
    ]
}

/// A random place on a face: one of its corners or a point on one of its
/// edges.
fn place_on(m: &Mesh, f: FaceId, pick: usize, t: f64) -> Stop {
    let halves: Vec<_> = m.face_halfedges(f).collect();
    let h = halves[pick % halves.len()];
    if pick.is_multiple_of(5) { Stop::Vertex(m.from(h)) } else { Stop::on_edge(m, h.edge(), t) }
}

fn centre(m: &Mesh, f: FaceId) -> [f64; 3] {
    let c: Vec<[f64; 3]> = m.face_vertices(f).map(|v| at(m, v)).collect();
    let n = c.len() as f64;
    [0, 1, 2].map(|k| c.iter().map(|p| p[k]).sum::<f64>() / n)
}

/// One random cut of kind `op` (0 loop cuts, 1 multi-cut, 2 knife, 3 knife
/// through, 4 bisect, 5 a slide).
fn random_cut(
    m: &Mesh,
    op: usize,
    pick: &[usize],
    amount: f64,
    count: u32,
) -> Result<Mesh, bhippi_geom::ops::OpError> {
    let face = |i: usize| m.faces().nth(i % m.face_count()).unwrap();
    let edge = |i: usize| m.edges().nth(i % m.edge_count()).unwrap();
    let view = [amount - 0.5, 0.3 - amount, -1.0];
    match op {
        0 => cut::loop_cuts(m, edge(pick[0]), count, amount * 2.0 - 1.0),
        1 => {
            // A walk: each next place on a face of the one before.
            let mut f = face(pick[0]);
            let mut stops = vec![place_on(m, f, pick[1], amount)];
            for (k, &p) in pick.iter().enumerate().skip(1) {
                let s = place_on(m, f, p + k, 1.0 - amount);
                stops.push(s);
                if let Stop::Edge(e, _) = s
                    && let Some(g) = m.face(e.half(0)).filter(|g| *g != f).or(m.face(e.half(1)))
                {
                    f = g;
                }
            }
            cut::cut_path(m, &stops)
        }
        2 | 3 => {
            let points: Vec<_> = pick.iter().map(|p| centre(m, face(*p))).collect();
            cut::knife_path(m, &points, view, op == 3)
        }
        4 => {
            let keep = Keep::from_number((pick[0] % 3) as u32).unwrap();
            cut::bisect(m, centre(m, face(pick[1])), view, keep, pick[2].is_multiple_of(2))
        }
        _ => {
            let mut out = m.clone();
            let edges: Vec<EdgeId> = pick.iter().map(|p| edge(*p)).collect();
            let (a, b) = m.edge_vertices(edges[0]);
            let r = if pick[1].is_multiple_of(2) {
                cut::edge_slide(&mut out, &edges, amount * 2.0 - 1.0, pick[2].is_multiple_of(2))
            } else {
                cut::vertex_slide(&mut out, a, b, amount)
            };
            r.map(|_| out)
        }
    }
}

/// The random test is not empty: every kind of cut succeeds often.
#[test]
fn random_cuts_mostly_succeed() {
    for op in 0..6 {
        let mut ok = 0;
        for (shape, m) in shapes().iter().enumerate() {
            for k in 0..20 {
                let pick = [k * 37 + shape, k * 11 + 3, k * 7 + 1, k + 5];
                ok += usize::from(random_cut(m, op, &pick, 0.3 + 0.02 * k as f64, 2).is_ok());
            }
        }
        assert!(ok >= 30, "op {op}: {ok} of 120");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]
    #[test]
    fn random_cuts_keep_the_mesh_sound(
        shape in 0usize..6,
        op in 0usize..6,
        pick in proptest::collection::vec(0usize..1000, 3..6),
        amount in 0.05f64..0.95,
        count in 1u32..5,
    ) {
        let m = &shapes()[shape];
        let go = |m: &Mesh| random_cut(m, op, &pick, amount, count);
        if let Ok(r) = go(m) {
            let bad = r.validate();
            prop_assert!(bad.is_empty(), "op {op}: {bad:?}");
            // Cuts and slides do not open a closed surface, and keep its kind.
            if m.is_closed() && op != 4 {
                prop_assert!(r.is_closed(), "op {op} opened the surface");
                prop_assert_eq!(r.euler(), m.euler(), "op {}", op);
            }
            // The same input gives the same bytes.
            prop_assert_eq!(go(m).unwrap().to_text(), r.to_text());
        }
    }
}

/// Found on screen (2026-12-18): seen from a corner, a line from the
/// front's left edge to the corner edge also cut the side face running
/// away from the eye, as its far edge lies just as far along the line in
/// space. Along the line is measured across the picture now.
#[test]
fn the_knife_stops_where_the_line_ends_on_screen() {
    let m = cube();
    // Looking at the front and the +x side at once.
    let view = [-0.6, 1.0, -0.4];
    let line = [[-1., -1., 0.], [1., -1., 0.]];
    let r = cut::knife_path(&m, &line, view, false).unwrap();
    sound(&r);
    // Only the front is split; the +x side gains a corner, no cut.
    assert_eq!(counts(&r), (10, 15, 7));
    assert_eq!(cut::knife_lines(&m, &line, view, false).len(), 1);
}
