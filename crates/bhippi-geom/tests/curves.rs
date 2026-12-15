//! G3.6 curves: known answers for Bezier evaluation, sweep, loft, revolve.

use std::f64::consts::{PI, TAU};

use bhippi_geom::curve::{
    Curve, Segment, fill_polygon, loft, profile, revolve, sweep, sweep_closed,
};
use bhippi_geom::mesh::Mesh;

fn sound_solid(m: &Mesh) -> f64 {
    assert!(m.validate().is_empty(), "{:?}", m.validate());
    assert!(m.is_closed());
    let v = m.volume();
    assert!(v > 0.0, "volume {v}");
    v
}

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs(), "{a} vs {b}");
}

#[test]
fn bezier_ends_and_middle_are_exact() {
    let c = Curve {
        start: [0.0, 0.0, 0.0],
        segments: vec![Segment::Cubic {
            c1: [0.0, 1.0, 0.0],
            c2: [1.0, 1.0, 0.0],
            to: [1.0, 0.0, 0.0],
        }],
        closed: false,
    };
    assert_eq!(c.point(0.0), [0.0, 0.0, 0.0]);
    assert_eq!(c.point(1.0), [1.0, 0.0, 0.0]);
    assert_eq!(c.point(0.5), [0.5, 0.75, 0.0]);
    assert_eq!(c.tangent(0.0), [0.0, 1.0, 0.0]);
    assert_eq!(c.tangent(0.5), [1.0, 0.0, 0.0]);
    assert_eq!(c.sample(4).len(), 5);
    let poly = Curve::poly(&[[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]], true);
    assert_eq!(poly.point(1.5), [2.0, 1.0, 0.0]);
    assert_eq!(poly.sample(8).len(), 3);
}

#[test]
fn revolved_rectangle_is_a_cylinder() {
    let (r, h) = (1.0, 2.0);
    let m = revolve(&[[0.0, 0.0], [r, 0.0], [r, h], [0.0, h]], TAU, 64, false).unwrap();
    let v = sound_solid(&m);
    close(v, PI * r * r * h, 0.01);
    // Axis points shared: 2 on the axis + 2 rings of 64.
    assert_eq!(m.vertex_count(), 130);
}

#[test]
fn half_turn_gets_caps_and_a_closed_profile_makes_a_torus() {
    let half = revolve(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], PI, 32, false).unwrap();
    close(sound_solid(&half), PI / 2.0 * (32.0 / PI * (PI / 32.0).sin()), 1e-6);
    let ring = revolve(
        &profile::rect(0.5, 0.5).iter().map(|q| [q[0] + 2.0, q[1]]).collect::<Vec<_>>(),
        TAU,
        64,
        true,
    )
    .unwrap();
    close(sound_solid(&ring), 2.0 * PI * 2.0 * 0.25, 0.01);
}

#[test]
fn swept_circle_along_a_line_is_a_cylinder() {
    let path: Vec<_> = (0..=4).map(|i| [0.0, 0.0, i as f64 * 0.75]).collect();
    let m = sweep(&profile::circle(0.5, 128), &path, true).unwrap();
    close(sound_solid(&m), PI * 0.25 * 3.0, 0.01);
}

#[test]
fn sweep_along_a_bent_bezier_stays_sound() {
    let c = Curve {
        start: [0.0; 3],
        segments: vec![Segment::Cubic {
            c1: [0.0, 0.0, 2.0],
            c2: [2.0, 0.0, 2.0],
            to: [2.0, 1.0, 3.0],
        }],
        closed: false,
    };
    let m = sweep(&profile::rect(0.2, 0.1), &c.sample(32), true).unwrap();
    sound_solid(&m);
}

#[test]
fn loft_of_two_squares_is_a_box() {
    let sq = |z: f64| profile::rect(2.0, 3.0).iter().map(|q| [q[0], q[1], z]).collect::<Vec<_>>();
    let m = loft(&[sq(0.0), sq(1.0), sq(4.0)], true).unwrap();
    close(sound_solid(&m), 24.0, 1e-9);
    assert!(loft(&[sq(0.0)], true).is_err());
}

#[test]
fn concave_outline_is_ear_clipped() {
    let pts = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [1.0, 1.0, 0.0], [0.0, 2.0, 0.0]];
    let faces = fill_polygon(&pts, &[0, 1, 2, 3, 4]);
    assert_eq!(faces.len(), 3);
    assert!(faces.iter().all(|f| f.len() == 3));
    assert_eq!(fill_polygon(&pts, &[0, 1, 2]).len(), 1);
}

/// The area of a flat outline, for what a mitred sweep must enclose.
const FRAME: (f64, f64) = (0.2, 0.1);

#[test]
fn bends_are_mitred_so_the_sides_keep_their_thickness() {
    // A right-angled path: exactly area × length along the middle.
    let path = [[0.0; 3], [2.0, 0.0, 0.0], [2.0, 3.0, 0.0]];
    let m = sweep(&profile::rect(FRAME.0, FRAME.1), &path, true).unwrap();
    close(sound_solid(&m), FRAME.0 * FRAME.1 * 5.0, 1e-5);
    // A point given twice changes nothing.
    let twice = [path[0], path[1], path[1], path[2]];
    let again = sweep(&profile::rect(FRAME.0, FRAME.1), &twice, true).unwrap();
    assert_eq!(again.to_text(), m.to_text());
    let back = [[0.0; 3], [1.0, 0.0, 0.0], [0.0; 3]];
    let e = sweep(&profile::circle(0.1, 8), &back, true).unwrap_err();
    assert_eq!(e.code, "path_folds_back");
}

#[test]
fn a_closed_path_gives_a_ring() {
    let square = [[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
    let m = sweep_closed(&profile::rect(FRAME.0, FRAME.1), &square).unwrap();
    close(sound_solid(&m), FRAME.0 * FRAME.1 * 8.0, 1e-5);
    assert_eq!((m.vertex_count(), m.face_count(), m.euler()), (16, 16, 0));
    // A loop that leaves the plane twists its frame; the ends still meet.
    let wave: Vec<_> = (0..48)
        .map(|i| {
            let t = TAU * f64::from(i) / 48.0;
            [2.0 * t.cos(), 2.0 * t.sin(), 0.6 * (2.0 * t).sin() + 0.3 * t.cos()]
        })
        .collect();
    let m = sweep_closed(&profile::rect(0.3, 0.1), &wave).unwrap();
    sound_solid(&m);
    assert!(bhippi_geom::check::check(&m, &Default::default()).is_empty());
    let longest = m
        .edges()
        .map(|e| {
            let (a, b) = m.edge_vertices(e);
            let (p, q) = (m.position(a).unwrap(), m.position(b).unwrap());
            (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>().sqrt()
        })
        .fold(0.0, f32::max);
    assert!(longest < 0.45, "the last ring meets the first without a jump: {longest}");
}

#[test]
fn a_dented_outline_is_capped_inside_its_outline() {
    // An L-shaped profile: area 3 of a 2 × 2 square.
    let l = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
    let m = sweep(&l, &[[0.0; 3], [0.0, 0.0, 2.0]], true).unwrap();
    close(sound_solid(&m), 6.0, 1e-6);
    assert!(bhippi_geom::check::check(&m, &Default::default()).is_empty());
    // A corner on a straight side gives no triangle without area.
    let pts = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
    let tris = bhippi_geom::polys::triangles(&pts, &[0, 1, 2, 3, 4]);
    let areas = tris.iter().map(|t| {
        let [a, b, c] = t.map(|i| pts[i as usize]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
    });
    let areas: Vec<f64> = areas.collect();
    assert!(areas.iter().all(|a| *a > 0.1), "{areas:?}");
    assert_eq!(areas.iter().sum::<f64>(), 4.0);
}

#[test]
fn bad_curve_values_are_refused() {
    let rect = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for angle in [0.0, f64::NAN, 7.0] {
        assert_eq!(revolve(&rect, angle, 8, false).unwrap_err().code, "bad_revolve");
    }
    let nan = [[0.0; 3], [f64::NAN, 0.0, 0.0]];
    assert_eq!(sweep(&rect, &nan, true).unwrap_err().code, "bad_value");
}
