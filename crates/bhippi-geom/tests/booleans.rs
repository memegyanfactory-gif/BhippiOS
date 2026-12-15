//! C9: booleans on generated pairs, known answers and speed.

use std::time::Instant;

use bhippi_geom::boolean::{BoolOp, boolean};
use bhippi_geom::{Mesh, Polys, Primitive};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

fn shape(rng: &mut Rng) -> Mesh {
    let prim = match (rng.next() * 3.0) as u32 {
        0 => Primitive::Cube { size: rng.range(0.5, 2.0) },
        1 => Primitive::Sphere {
            radius: rng.range(0.4, 1.2),
            segments: 12 + (rng.next() * 20.0) as u32,
            rings: 6 + (rng.next() * 10.0) as u32,
        },
        _ => Primitive::Cylinder {
            radius: rng.range(0.2, 0.9),
            depth: rng.range(0.5, 2.5),
            segments: 8 + (rng.next() * 30.0) as u32,
        },
    };
    let mut p = prim.polys().unwrap();
    let (ax, ay) = (rng.range(0.0, 6.3), rng.range(0.0, 6.3));
    let t = [rng.range(-0.8, 0.8), rng.range(-0.8, 0.8), rng.range(-0.8, 0.8)];
    p.map_points(|v| {
        let (s, c) = ax.sin_cos();
        let v = [v[0], c * v[1] - s * v[2], s * v[1] + c * v[2]];
        let (s, c) = ay.sin_cos();
        let v = [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]];
        [v[0] + t[0], v[1] + t[1], v[2] + t[2]]
    });
    p.to_mesh().unwrap()
}

/// All three operations on every pair. Their volumes must agree with each
/// other: |A ∪ B| + |A ∩ B| = |A| + |B| and |A − B| + |A ∩ B| = |A|.
#[test]
fn a_thousand_generated_pairs_are_watertight_and_their_volumes_agree() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut apart, mut inside, mut worst) = (0, 0, 0.0f64);
    for case in 0..1000 {
        let (a, b) = (shape(&mut rng), shape(&mut rng));
        let (va, vb) = (a.volume(), b.volume());
        let [union, less, both] =
            [BoolOp::Union, BoolOp::Difference, BoolOp::Intersection].map(|op| {
                let r = boolean(&a, &b, op).unwrap_or_else(|e| panic!("case {case} {op:?}: {e}"));
                assert!(r.validate().is_empty(), "case {case} {op:?}: {:?}", r.validate());
                if r.face_count() == 0 {
                    return 0.0;
                }
                assert!(r.is_closed(), "case {case} {op:?}: not closed");
                r.volume()
            });
        apart += usize::from(both == 0.0);
        inside += usize::from(less == 0.0);
        assert!(union > 0.0 && less >= 0.0 && both >= 0.0, "case {case}");
        let off = (union + both - va - vb).abs().max((less + both - va).abs()) / (va + vb);
        assert!(off < 1e-5, "case {case}: volumes differ by {off} of the pair");
        worst = worst.max(off);
    }
    println!("3000 booleans, {apart} pairs apart, {inside} inside, worst volume error {worst:.1e}");
    assert!(apart > 0 && apart < 200, "{apart} pairs do not touch");
}

fn cube_at(x: f64) -> Mesh {
    let mut p = Primitive::Cube { size: 1.0 }.polys().unwrap();
    p.map_points(|v| [v[0] + x, v[1], v[2]]);
    p.to_mesh().unwrap()
}

#[test]
fn offset_cubes_give_known_volumes() {
    let (a, b) = (cube_at(0.0), cube_at(0.5));
    for (op, want) in [(BoolOp::Union, 1.5), (BoolOp::Difference, 0.5), (BoolOp::Intersection, 0.5)]
    {
        let r = boolean(&a, &b, op).unwrap();
        assert!(r.is_closed() && r.validate().is_empty());
        assert!((r.volume() - want).abs() < 0.01 * want, "{op:?}: {}", r.volume());
    }
    let far = boolean(&a, &cube_at(5.0), BoolOp::Intersection).unwrap();
    assert_eq!(far.face_count(), 0);
}

#[test]
fn an_open_operand_is_refused_and_named() {
    let plane = Primitive::Plane { size: 1.0 }.mesh().unwrap();
    let e = boolean(&cube_at(0.0), &plane, BoolOp::Union).unwrap_err();
    assert_eq!(e.code, "not_closed");
    assert!(e.message.contains("second"));
}

#[test]
#[ignore = "timing; run in --release"]
fn hundred_thousand_triangles_under_250_ms() {
    let s = |x: f64| {
        let mut p = Primitive::Sphere { radius: 1.0, segments: 224, rings: 112 }.polys().unwrap();
        p.map_points(|v| [v[0] + x, v[1], v[2]]);
        p.to_mesh().unwrap()
    };
    let (a, b) = (s(0.0), s(0.7));
    let tris = |m: &Mesh| m.faces().map(|f| m.face_vertices(f).count() - 2).sum::<usize>();
    println!("operand triangles: {} + {}", tris(&a), tris(&b));
    // Several runs, all printed: other work on the PC slows some of them.
    let mut times = Vec::new();
    for _ in 0..12 {
        let t = Instant::now();
        let r = boolean(&a, &b, BoolOp::Union).unwrap();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(r.is_closed());
    }
    times.sort_by(f64::total_cmp);
    println!("union of 100k triangles, ms, sorted: {times:.0?}");
    assert!(times[0] < 250.0, "{times:.0?} ms");
}

#[test]
fn a_dented_face_is_cut_along_its_outline() {
    // An L-shaped bar, whose ends are one dented face each.
    let mut l = Polys::new();
    let outline = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
    for z in [0.0, 1.0] {
        for q in outline {
            l.add_point([q[0], q[1], z]);
        }
    }
    // Started at a corner from which a fan would leave the outline.
    l.faces.push(vec![7, 8, 9, 10, 11, 6]);
    l.faces.push(vec![1, 0, 5, 4, 3, 2]);
    for i in 0..6u32 {
        let j = (i + 1) % 6;
        l.faces.push(vec![i, j, j + 6, i + 6]);
    }
    let l = l.to_mesh().unwrap();
    assert!(l.is_closed() && (l.volume() - 3.0).abs() < 1e-6);
    let mut post = Primitive::Cube { size: 0.5 }.polys().unwrap();
    // In the dent, clear of the bar: nothing to take away.
    post.map_points(|v| [v[0] + 1.5, v[1] + 1.5, v[2] + 1.0]);
    let r = boolean(&l, &post.to_mesh().unwrap(), BoolOp::Difference).unwrap();
    assert!(r.is_closed() && (r.volume() - 3.0).abs() < 1e-6, "{}", r.volume());
    // In the bar: a notch of 0.5 × 0.5 × 0.25.
    post.map_points(|v| [v[0] - 1.0, v[1], v[2]]);
    let r = boolean(&l, &post.to_mesh().unwrap(), BoolOp::Difference).unwrap();
    assert!(r.is_closed() && (r.volume() - 2.9375).abs() < 1e-6, "{}", r.volume());
}
