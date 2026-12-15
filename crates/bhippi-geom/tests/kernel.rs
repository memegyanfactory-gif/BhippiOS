//! The kernel's promise under random edits (engine plan G3.1, acceptance
//! C1–C3): whatever sequence of edits runs, the mesh stays sound; a refused
//! edit changes nothing; the edits that should not change the Euler
//! characteristic do not.

use bhippi_geom::{EdgeId, FaceId, KernelError, Mesh, VertexId};
use proptest::prelude::*;

/// A w × h sheet of quads, open at its rim.
fn grid(w: u32, h: u32) -> Mesh {
    let mut pts = Vec::new();
    for y in 0..=h {
        for x in 0..=w {
            pts.push([x as f32, y as f32, 0.0]);
        }
    }
    let at = |x: u32, y: u32| y * (w + 1) + x;
    let mut faces = Vec::new();
    for y in 0..h {
        for x in 0..w {
            faces.push(vec![at(x, y), at(x + 1, y), at(x + 1, y + 1), at(x, y + 1)]);
        }
    }
    Mesh::build(&pts, &faces).unwrap()
}

/// A closed ring of m × n quads (one handle).
fn torus(m: u32, n: u32) -> Mesh {
    let mut pts = Vec::new();
    for i in 0..m {
        for j in 0..n {
            let (a, b) = (
                i as f32 / m as f32 * std::f32::consts::TAU,
                j as f32 / n as f32 * std::f32::consts::TAU,
            );
            let r = 2.0 + b.cos();
            pts.push([r * a.cos(), r * a.sin(), b.sin()]);
        }
    }
    let at = |i: u32, j: u32| (i % m) * n + (j % n);
    let mut faces = Vec::new();
    for i in 0..m {
        for j in 0..n {
            faces.push(vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    Mesh::build(&pts, &faces).unwrap()
}

fn cube() -> Mesh {
    let p = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [1., 1., 1.],
        [0., 1., 1.],
    ];
    let f = [
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    Mesh::build(&p, &f).unwrap()
}

fn start(shape: u8) -> Mesh {
    match shape % 4 {
        0 => cube(),
        1 => grid(4, 3),
        2 => torus(5, 4),
        _ => {
            // Two shells in one mesh: a cube and a sheet.
            let (a, b) = (cube(), grid(2, 2));
            let mut m = a.clone();
            let base = m.vertex_count() as u32;
            for v in b.vertices() {
                let p = b.position(v).unwrap();
                m.add_vertex([p[0] + 5.0, p[1], p[2]]);
            }
            for f in b.faces() {
                let c: Vec<VertexId> = b.face_vertices(f).map(|v| VertexId(v.0 + base)).collect();
                m.add_face(&c).unwrap();
            }
            m
        }
    }
}

fn pick<T: Copy>(items: &[T], seed: u32) -> Option<T> {
    (!items.is_empty()).then(|| items[seed as usize % items.len()])
}

/// One random edit. Returns whether it should leave V − E + F as it was.
fn edit(m: &mut Mesh, kind: u8, a: u32, b: u32) -> (Result<(), KernelError>, bool) {
    let faces: Vec<FaceId> = m.faces().collect();
    let edges: Vec<EdgeId> = m.edges().collect();
    match kind % 6 {
        0 => {
            let Some(e) = pick(&edges, a) else { return (Ok(()), true) };
            let (p, q) = m.edge_vertices(e);
            let (p, q) = (m.position(p).unwrap(), m.position(q).unwrap());
            let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, (p[2] + q[2]) / 2.0];
            (m.split_edge(e, mid).map(|_| ()), true)
        }
        1 => {
            let Some(f) = pick(&faces, a) else { return (Ok(()), true) };
            let c: Vec<VertexId> = m.face_vertices(f).collect();
            let (i, j) = (a as usize % c.len(), b as usize % c.len());
            (m.split_face(f, c[i], c[j]).map(|_| ()), true)
        }
        2 => {
            let Some(e) = pick(&edges, a) else { return (Ok(()), true) };
            (m.join_faces(e).map(|_| ()), true)
        }
        3 => {
            let Some(f) = pick(&faces, a) else { return (Ok(()), true) };
            (m.remove_face(f), false)
        }
        4 => {
            // Fill a hole: a face over a border loop.
            let borders: Vec<_> = edges
                .iter()
                .flat_map(|e| [e.half(0), e.half(1)])
                .filter(|&h| m.is_border_half(h))
                .collect();
            let Some(h) = pick(&borders, a) else { return (Ok(()), true) };
            let c: Vec<VertexId> = m.loop_from(h).map(|x| m.from(x)).collect();
            (m.add_face(&c).map(|_| ()), false)
        }
        _ => {
            // A face over three arbitrary vertices: mostly refused.
            let vs: Vec<VertexId> = m.vertices().collect();
            let (Some(x), Some(y), Some(z)) = (pick(&vs, a), pick(&vs, b), pick(&vs, a ^ b)) else {
                return (Ok(()), true);
            };
            (m.add_face(&[x, y, z]).map(|_| ()), false)
        }
    }
}

fn run(shape: u8, ops: &[(u8, u32, u32)]) -> Result<(usize, usize), TestCaseError> {
    let mut m = start(shape);
    prop_assert_eq!(m.validate(), Vec::<String>::new());
    let (mut done, mut refused) = (0, 0);
    for &(kind, a, b) in ops {
        let before = m.clone();
        let euler = m.euler();
        let (result, keeps_euler) = edit(&mut m, kind, a, b);
        match result {
            Ok(()) => {
                done += 1;
                if keeps_euler {
                    prop_assert_eq!(m.euler(), euler, "edit kind {} changed V - E + F", kind % 6);
                }
            }
            Err(e) => {
                refused += 1;
                prop_assert!(!e.code().is_empty() && !e.to_string().is_empty());
                prop_assert!(m == before, "refused edit ({}) changed the mesh", e);
            }
        }
        let problems = m.validate();
        prop_assert!(problems.is_empty(), "after edit kind {}: {:?}", kind % 6, problems);
    }
    // What is left survives a save and a load, byte for byte.
    let text = m.to_text();
    let back = Mesh::from_text(&text);
    prop_assert!(back.is_ok(), "saved mesh does not load: {:?}", back.err());
    let back = back.unwrap();
    prop_assert_eq!(back.validate(), Vec::<String>::new());
    prop_assert_eq!(back.to_text(), text);
    prop_assert_eq!(
        (back.vertex_count(), back.edge_count(), back.face_count()),
        (m.vertex_count(), m.edge_count(), m.face_count())
    );
    Ok((done, refused))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    #[test]
    fn random_edits_keep_the_mesh_sound(
        shape in 0u8..4,
        ops in prop::collection::vec((0u8..6, any::<u32>(), any::<u32>()), 1..120),
    ) {
        run(shape, &ops)?;
    }
}

/// Acceptance C1 as written: 1,000 edits in one sequence, on each start shape.
#[test]
fn a_thousand_edits_in_a_row_keep_every_shape_sound() {
    for shape in 0..4u8 {
        let mut x = 0x9E37_79B9u32 ^ (shape as u32 * 7919);
        let mut rng = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        // Splits are favoured a little so the mesh does not empty out.
        let ops: Vec<(u8, u32, u32)> = (0..1000)
            .map(|_| {
                let k = rng() % 10;
                let kind = match k {
                    0..=2 => 0,
                    3..=5 => 1,
                    6 => 2,
                    7 => 3,
                    8 => 4,
                    _ => 5,
                };
                (kind, rng(), rng())
            })
            .collect();
        let (done, refused) = run(shape, &ops).unwrap();
        println!("shape {shape}: {done} edits applied, {refused} refused");
        assert!(done > 300, "too few edits applied to mean anything: {done}");
    }
}

/// The closed shapes have the Euler characteristic their genus says.
#[test]
fn euler_characteristic_matches_the_shape() {
    assert_eq!(cube().euler(), 2);
    assert!(cube().is_closed());
    let t = torus(6, 5);
    assert_eq!((t.euler(), t.shell_count(), t.border_loop_count()), (0, 1, 0));
    assert!(t.is_closed() && t.volume() > 0.0);
    let g = grid(4, 3);
    assert_eq!((g.euler(), g.shell_count(), g.border_loop_count()), (1, 1, 1));
    // V − E + F = 2·shells − 2·handles − border loops.
    let both = start(3);
    assert_eq!((both.shell_count(), both.border_loop_count()), (2, 1));
    assert_eq!(both.euler(), 2 * 2 - 1);
}

/// A case the random test found on 2026-12-15: a face added at a vertex
/// where several fans of faces meet.
#[test]
fn regression_a_face_at_a_vertex_with_several_fans() {
    let ops: &[(u8, u32, u32)] = &[
        (3, 3322131923, 0),
        (2, 2804158014, 0),
        (2, 4009179092, 0),
        (3, 1564190346, 0),
        (1, 503852337, 777543559),
        (0, 3201204605, 0),
        (2, 3841670473, 0),
        (0, 2799117255, 0),
        (2, 1517939654, 0),
        (0, 2459414127, 5281),
        (2, 1951321377, 1663606544),
        (4, 1687184087, 345229294),
        (2, 2906878800, 375026561),
        (1, 3971718814, 3704769928),
        (3, 2727930667, 1949178445),
        (3, 4271525306, 862632652),
        (3, 1631287394, 2498904327),
        (0, 50298046, 2130040281),
        (5, 3404088633, 2167919227),
        (3, 2985660552, 678478131),
        (3, 4136854549, 980819666),
        (3, 572903554, 312264580),
        (5, 3702792519, 756589274),
        (0, 504298310, 2853698828),
        (5, 1786133121, 2758236647),
        (5, 1199285248, 1258883364),
    ];
    // The last edit is the one that must be refused: a face over the two
    // free sides of one fan at a vertex that has two more fans.
    let mut m = start(2);
    for &(kind, a, b) in &ops[..ops.len() - 1] {
        let _ = edit(&mut m, kind, a, b);
    }
    let before = m.clone();
    let (result, _) = edit(&mut m, 5, ops[ops.len() - 1].1, ops[ops.len() - 1].2);
    assert_eq!(result, Err(KernelError::CannotLink { vertex: VertexId(21) }));
    assert_eq!(m, before);
    run(2, ops).unwrap();
}
