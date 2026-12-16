//! G3.9 baker (acceptance C13): every map against a reference worked out by
//! formula, texel by texel; golden images of a prop; no seams at UV borders
//! at three zoom levels.

mod common;

use bhippi_geom::Mesh;
use bhippi_texture::bake::{BakeError, HighPart, LowPart, id_colour, match_name};
use bhippi_texture::surface::surface;
use bhippi_texture::uv::{self, UnwrapOptions, UvMap};
use bhippi_texture::{BakeOptions, BakeSet, Image, bake as bake_one, bake_parts};
use common::*;

fn unwrapped(mesh: &Mesh, resolution: u32, padding: u32) -> UvMap {
    uv::unwrap(mesh, &UnwrapOptions { resolution, padding, ..Default::default() }).unwrap()
}

/// Calls `f(x, y, object position, low normal)` for every covered texel.
fn each_texel(mesh: &Mesh, map: &UvMap, res: u32, mut f: impl FnMut(u32, u32, [f32; 3], [f32; 3])) {
    for t in surface(mesh, Some(map), 40.0) {
        bhippi_texture::image::raster_triangle(t.uv, res, res, |x, y, w| {
            let mix = |v: [[f32; 3]; 3]| {
                [0, 1, 2].map(|k| v[0][k] * w[0] + v[1][k] * w[1] + v[2][k] * w[2])
            };
            f(x, y, mix(t.pos), mix(t.normal));
        });
    }
}

fn decode(v: &[f32]) -> [f32; 3] {
    [v[0] * 2.0 - 1.0, v[1] * 2.0 - 1.0, v[2] * 2.0 - 1.0]
}
fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = v.iter().map(|c| c * c).sum::<f32>().sqrt();
    v.map(|c| c / l)
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn wave(x: f32, y: f32) -> f32 {
    0.04 * (4.0 * x).sin() * (3.0 * y).cos()
}

#[test]
fn height_position_and_normals_of_a_wavy_plate_match_the_formula() {
    let low = grid(1, 1.0, |_, _| 0.0);
    let high = grid(200, 1.0, wave);
    let map = unwrapped(&low, 128, 4);
    let o =
        BakeOptions { resolution: 128, ao_samples: 0, thickness_samples: 0, ..Default::default() };
    let set = bake_one(&low, &map, Some(&high), None, &o).unwrap();
    assert_eq!(set.missed, 0);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for v in high.vertices() {
        let z = high.position(v).unwrap()[2];
        (lo, hi) = (lo.min(z), hi.max(z));
    }
    // The plate's tangents: +X or a turn of it, read back from the UVs.
    let tri = surface(&low, Some(&map), 40.0)[0];
    let tan = [tri.tangent[0][0], tri.tangent[0][1], tri.tangent[0][2]];
    let sign = tri.tangent[0][3];
    let up = [-tan[1] * sign, tan[0] * sign, 0.0]; // (0,0,1) × tan
    let mut seen = 0;
    each_texel(&low, &map, 128, |x, y, p, _| {
        seen += 1;
        let z = wave(p[0], p[1]);
        let h = set.height.get(x, y)[0];
        assert!((h - (0.5 + z / 0.2)).abs() < 2e-3, "height at {p:?}: {h}");
        let pos = set.position.get(x, y);
        for (got, want) in
            pos.iter().zip([(p[0] + 1.0) / 2.0, (p[1] + 1.0) / 2.0, (z - lo) / (hi - lo)])
        {
            assert!((got - want).abs() < 4e-3, "position at {p:?}: {pos:?}");
        }
        let n = unit([
            -0.16 * (4.0 * p[0]).cos() * (3.0 * p[1]).cos(),
            0.12 * (4.0 * p[0]).sin() * (3.0 * p[1]).sin(),
            1.0,
        ]);
        let world = decode(set.world_normal.get(x, y));
        assert!(dot(world, n) > 0.9999, "world normal at {p:?}: {world:?}, {n:?}");
        let t = decode(set.normal.get(x, y));
        let want = [dot(n, tan), dot(n, up), n[2]];
        assert!(dot(t, want) > 0.9999, "tangent normal at {p:?}: {t:?}, {want:?}");
    });
    assert!(seen > 10_000, "{seen}");
}

#[test]
fn a_normal_map_uses_green_up_and_red_right() {
    // A bump baked onto a plate: in the texture, the texels above its middle
    // face up the picture (green > 0.5), those right of it face right.
    let low = grid(1, 1.0, |_, _| 0.0);
    let high = grid(100, 1.0, |x, y| 0.09 * (-(x * x + y * y) * 8.0).exp());
    let map = unwrapped(&low, 64, 4);
    let o =
        BakeOptions { resolution: 64, ao_samples: 0, thickness_samples: 0, ..Default::default() };
    let n = bake_one(&low, &map, Some(&high), None, &o).unwrap().normal;
    assert!(n.get(32, 24)[1] > 0.58 && n.get(32, 40)[1] < 0.42);
    assert!(n.get(40, 32)[0] > 0.58 && n.get(24, 32)[0] < 0.42);
}

#[test]
fn ao_beside_a_wall_matches_the_formula() {
    // Floor in XY with a wall of height H along the line x = 0, far longer
    // than the floor: the wall hides (1 − x/√(x² + H²)) / 2 of the sky.
    let h = 0.5;
    let low = {
        let (p, f) = grid_pts(1, 1.0, |_, _| 0.0);
        let p: Vec<_> = p.iter().map(|v| [v[0] * 0.5 + 0.52, v[1] * 0.5, 0.0]).collect();
        Mesh::build(&p, &f).unwrap()
    };
    let mut parts = grid_pts(1, 1.0, |_, _| 0.0);
    parts.0 = parts.0.iter().map(|v| [v[0] * 20.0, v[1] * 20.0, 0.0]).collect();
    let wall: Shape =
        (vec![[0., -20., 0.], [0., 20., 0.], [0., 20., h], [0., -20., h]], vec![vec![0, 1, 2, 3]]);
    let high = merge(&[parts, wall]);
    let map = unwrapped(&low, 48, 2);
    let o = BakeOptions {
        resolution: 48,
        ao_samples: 1024,
        ao_distance: 100.0,
        thickness_samples: 0,
        curvature_samples: 0,
        ..Default::default()
    };
    let set = bake_one(&low, &map, Some(&high), None, &o).unwrap();
    let (mut sum, mut n, mut worst) = (0.0, 0, 0.0f32);
    each_texel(&low, &map, 48, |x, y, p, _| {
        let want = 1.0 - 0.5 * (1.0 - p[0] / (p[0] * p[0] + h * h).sqrt());
        let off = (set.ao.get(x, y)[0] - want).abs();
        sum += off;
        n += 1;
        worst = worst.max(off);
    });
    assert!(sum / (n as f32) < 0.01 && worst < 0.05, "mean {} worst {worst}", sum / n as f32);
}

#[test]
fn thickness_of_a_slab_matches_the_formula() {
    // Cosine-weighted rays through a slab of T, cut at M: 2m − m², m = T/M.
    let t = 0.3;
    let slab = merge(&[cuboid([-30.0, -30.0, -t], [30.0, 30.0, 0.0])]);
    let low = grid(1, 1.0, |_, _| 0.0);
    let map = unwrapped(&low, 32, 2);
    let o = BakeOptions {
        resolution: 32,
        thickness_samples: 1024,
        ao_samples: 0,
        ..Default::default()
    };
    let set = bake_one(&low, &map, Some(&slab), None, &o).unwrap();
    each_texel(&low, &map, 32, |x, y, _, _| {
        let got = set.thickness.get(x, y)[0];
        assert!((got - (2.0 * t - t * t)).abs() < 0.02, "{got}");
    });
}

#[test]
fn curvature_of_a_sphere_a_plane_and_an_edge() {
    let o = BakeOptions {
        resolution: 128,
        ao_samples: 0,
        thickness_samples: 0,
        curvature_radius: Some(0.2),
        ..Default::default()
    };
    // A ball of radius 1: 0.5 + 0.5 · 2 · (1/1) · 0.2 = 0.7 everywhere.
    let ball = sphere(96, 48);
    let map = unwrapped(&ball, 128, 2);
    let set = bake_one(&ball, &map, None, None, &o).unwrap();
    each_texel(&ball, &map, 128, |x, y, p, _| {
        let c = set.curvature.get(x, y)[0];
        // Near the poles the long thin triangles are no longer round.
        assert!((c - 0.7).abs() < 0.02 || p[1].abs() > 0.97, "at {p:?}: {c}");
    });
    // A cube: flat in the middle of a face, a band 0.2 wide at its edges.
    let cube = cube();
    let map = unwrapped(&cube, 128, 2);
    let set = bake_one(&cube, &map, None, None, &o).unwrap();
    each_texel(&cube, &map, 128, |x, y, p, _| {
        let mut d = p.map(|c| 0.5 - c.abs());
        d.sort_by(f32::total_cmp);
        let c = set.curvature.get(x, y)[0];
        if d[1] > 0.21 {
            assert!((c - 0.5).abs() < 1e-3, "flat at {p:?}: {c}");
        } else if d[1] < 0.05 {
            assert!(c > 0.8, "edge at {p:?}: {c}");
        }
    });
    // Inside corners are below 0.5.
    let set = bake_one(&prop(), &unwrapped(&prop(), 128, 2), None, None, &o).unwrap();
    assert!(set.curvature.data.iter().any(|&c| c < 0.3));
}

#[test]
fn ids_are_exact_colours_per_shell_or_as_given() {
    let mesh = merge(&[cuboid([0.0; 3], [1.0; 3]), cuboid([2.0, 0., 0.], [3.0, 1., 1.])]);
    let map = unwrapped(&mesh, 64, 2);
    let o = BakeOptions {
        resolution: 64,
        antialias: 2,
        ao_samples: 0,
        thickness_samples: 0,
        ..Default::default()
    };
    let set = bake_one(&mesh, &map, None, None, &o).unwrap();
    let ids: Vec<u32> = (0..mesh.face_slots() as u32).map(|f| f / 2).collect();
    let given = bake_one(&mesh, &map, Some(&mesh), Some(&ids), &o).unwrap();
    for t in map.triangles(&mesh) {
        bhippi_texture::image::raster_triangle(t.uv, 64, 64, |x, y, w| {
            // Away from the outline, where a texel has one owner.
            if w.iter().all(|&w| w > 0.1) {
                let px = t.pos[0][0] * w[0] + t.pos[1][0] * w[1] + t.pos[2][0] * w[2];
                assert_eq!(set.id.get(x, y), id_colour(u32::from(px > 1.5)));
                assert_eq!(given.id.get(x, y), id_colour(t.face.0 / 2));
            }
        });
    }
    assert_ne!(id_colour(0), id_colour(1));
}

#[test]
fn a_coarse_ball_wearing_its_normal_map_shades_like_the_fine_one() {
    let low = sphere(12, 6);
    let high = sphere(160, 80);
    let map = unwrapped(&low, 256, 4);
    let o = BakeOptions {
        max_distance: 0.2,
        ao_samples: 0,
        thickness_samples: 0,
        ..Default::default()
    };
    let set = bake_one(&low, &map, Some(&high), None, &o).unwrap();
    assert_eq!(set.missed, 0);
    let mut worst = 1.0f32;
    for t in surface(&low, Some(&map), o.smooth_angle_low) {
        bhippi_texture::image::raster_triangle(t.uv, 256, 256, |x, y, w| {
            let mix = |v: [[f32; 3]; 3]| {
                [0, 1, 2].map(|k| v[0][k] * w[0] + v[1][k] * w[1] + v[2][k] * w[2])
            };
            // What an engine does with the map.
            let n = unit(mix(t.normal));
            let tan = mix(t.tangent.map(|t| [t[0], t[1], t[2]]));
            let d = dot(tan, n);
            let tan = unit([0, 1, 2].map(|k| tan[k] - n[k] * d));
            let bit = [
                (n[1] * tan[2] - n[2] * tan[1]) * t.tangent[0][3],
                (n[2] * tan[0] - n[0] * tan[2]) * t.tangent[0][3],
                (n[0] * tan[1] - n[1] * tan[0]) * t.tangent[0][3],
            ];
            let m = decode(set.normal.get(x, y));
            let lit = unit([0, 1, 2].map(|k| tan[k] * m[0] + bit[k] * m[1] + n[k] * m[2]));
            worst = worst.min(dot(lit, decode(set.world_normal.get(x, y))));
        });
    }
    assert!(worst > 0.9995, "{worst}");
}

/// Half the size, each texel the mean of four.
fn smaller(img: &Image) -> Image {
    let mut out = Image::new(img.width / 2, img.height / 2, img.channels);
    for y in 0..out.height {
        for x in 0..out.width {
            let v: Vec<f32> = (0..img.channels as usize)
                .map(|c| {
                    let at = |dx, dy| img.get(x * 2 + dx, y * 2 + dy)[c];
                    (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25
                })
                .collect();
            out.set(x, y, &v);
        }
    }
    out
}

#[test]
fn no_seams_show_at_uv_borders_at_three_zoom_levels() {
    // The same point of a seam, read through the UVs of either side, gives
    // the same value at full, half and quarter size.
    let mesh = torus(48, 24, 1.0, 0.4);
    let map = unwrapped(&mesh, 512, 8);
    let o = BakeOptions {
        resolution: 512,
        padding: 8,
        ao_samples: 64,
        antialias: 2,
        ..Default::default()
    };
    let set = bake_one(&mesh, &map, None, None, &o).unwrap();
    let seams = map.seams(&mesh);
    // The position map may change by two texels' worth across a seam.
    let two_texels = 2.0 / (map.texel_density * 0.8);
    assert!(seams.len() > 40);
    let corner = |h: bhippi_geom::HalfEdgeId| {
        let f = mesh.face(h).unwrap();
        let k = mesh.face_halfedges(f).position(|g| g == h).unwrap();
        map.corners[f.index()].as_ref().unwrap()[k]
    };
    for (name, img, limit) in [
        ("world_normal", &set.world_normal, 0.04),
        ("position", &set.position, two_texels),
        ("ao", &set.ao, 0.06),
    ] {
        let mut img = img.clone();
        for zoom in 0..3 {
            let mut worst = 0.0f32;
            for e in &seams {
                let (a, b) = (e.half(0), e.half(1));
                let (a0, a1) = (corner(a), corner(mesh.next(a)));
                let (b1, b0) = (corner(b), corner(mesh.next(b)));
                for s in [0.1, 0.5, 0.9] {
                    let at = |p: [f32; 2], q: [f32; 2]| [0, 1].map(|k| p[k] + (q[k] - p[k]) * s);
                    let (va, vb) = (img.sample(at(a0, a1)), img.sample(at(b0, b1)));
                    for (x, y) in va.iter().zip(&vb) {
                        worst = worst.max((x - y).abs());
                    }
                }
            }
            assert!(worst < limit * (1 << zoom) as f32, "{name} at zoom 1/{}: {worst}", 1 << zoom);
            img = smaller(&img);
        }
    }
    // Without padding the background shows through: the test can see a seam.
    let bare = bake_one(&mesh, &map, None, None, &BakeOptions { padding: 0, ..o }).unwrap();
    let small = smaller(&smaller(&bare.position));
    let gap = seams.iter().any(|e| {
        let (a, b) = (corner(e.half(0)), corner(mesh.next(e.half(1))));
        small.sample(a).iter().zip(small.sample(b)).any(|(x, y)| (x - y).abs() > 0.08)
    });
    assert!(gap);
}

#[test]
fn parts_are_matched_by_name_and_do_not_bleed_into_each_other() {
    assert_eq!(match_name("Wheel_low"), "wheel");
    assert_eq!(match_name("wheel_high_bolts"), "wheel");
    assert_eq!(match_name("lower_arm_hp"), "lower_arm");
    assert_eq!(match_name("body"), "body");

    // Two plates 0.05 apart, closer than the ray distance. Their texture is
    // one square: each takes half.
    let plate = |z: f32| grid(1, 1.0, move |_, _| z);
    let (a, b) = (plate(0.0), plate(0.05));
    let half = |right: bool| {
        let x = if right { 0.5 } else { 0.0 };
        let mut m = unwrapped(&a, 64, 2);
        for c in m.corners.iter_mut().flatten().flatten() {
            c[0] = x + c[0] * 0.5;
        }
        m
    };
    let (ua, ub) = (half(false), half(true));
    let o = BakeOptions {
        resolution: 64,
        thickness_samples: 0,
        curvature_samples: 0,
        ..Default::default()
    };
    let low = [
        LowPart { name: "a_low", mesh: &a, uv: &ua },
        LowPart { name: "b_low", mesh: &b, uv: &ub },
    ];
    let high = [
        HighPart { name: "a_high", mesh: &a, ids: None },
        HighPart { name: "b_high", mesh: &b, ids: None },
    ];
    let set = bake_parts(&low, &high, &o).unwrap();
    // Each plate meets itself: height 0.5 on both, though b is in a's way.
    assert!(set.height.data.iter().all(|h| (h - 0.5).abs() < 1e-4));
    assert_ne!(set.id.get(16, 32), set.id.get(48, 32));
    // AO sees every part: a lies under b, b is open.
    assert!(set.ao.get(16, 32)[0] < 0.2 && set.ao.get(48, 32)[0] > 0.99);

    let stray = [HighPart { name: "c_high", mesh: &a, ids: None }];
    assert_eq!(bake_parts(&low, &stray, &o).unwrap_err(), BakeError::NoLowPart("c_high".into()));
}

#[test]
fn missed_texels_are_counted_and_bad_options_refused() {
    let low = grid(1, 1.0, |_, _| 0.0);
    let far = grid(1, 1.0, |_, _| 5.0);
    let map = unwrapped(&low, 32, 2);
    let o = BakeOptions { resolution: 32, ..Default::default() };
    let set = bake_one(&low, &map, Some(&far), None, &o).unwrap();
    assert_eq!(set.missed, set.coverage.iter().filter(|&&c| c > 0.0).count());
    for bad in [
        BakeOptions { resolution: 0, ..o.clone() },
        BakeOptions { antialias: 3, ..o.clone() },
        BakeOptions { max_distance: f32::NAN, ..o.clone() },
    ] {
        assert!(matches!(bake_one(&low, &map, None, None, &bad), Err(BakeError::BadOption(_))));
    }
}

fn bake_prop(o: &BakeOptions) -> BakeSet {
    let mesh = prop();
    let map = unwrapped(&mesh, o.resolution, o.padding);
    bake_one(&mesh, &map, None, None, o).unwrap()
}

#[test]
fn the_result_does_not_depend_on_the_thread_count() {
    let o =
        BakeOptions { resolution: 128, ao_samples: 8, thickness_samples: 4, ..Default::default() };
    let one = bake_prop(&BakeOptions { threads: 1, ..o.clone() });
    assert_eq!(one, bake_prop(&BakeOptions { threads: 3, ..o.clone() }));
    assert_eq!(one, bake_prop(&BakeOptions { threads: 5, ..o }));
}

#[test]
fn bakes_of_the_prop_match_their_golden_images() {
    let o = BakeOptions { resolution: 128, antialias: 2, ao_samples: 64, ..Default::default() };
    let set = bake_prop(&o);
    for (name, img) in set.maps() {
        // Its own surface has a flat normal and height; those come below.
        if !matches!(name, "normal" | "height") {
            golden(&format!("bake_{name}"), img, 0.01);
        }
    }
    let low = sphere(12, 6);
    let o = BakeOptions { max_distance: 0.2, ..o };
    let map = unwrapped(&low, 128, 4);
    let set = bake_one(&low, &map, Some(&sphere(160, 80)), None, &o).unwrap();
    golden("bake_normal", &set.normal, 0.01);
    golden("bake_height", &set.height, 0.01);
}

/// Timing for the plan: `--release -- --ignored --nocapture`.
#[test]
#[ignore]
fn how_long_a_1k_bake_takes() {
    let low = sphere(24, 12);
    let high = sphere(400, 250);
    let map = unwrapped(&low, 1024, 8);
    let t = std::time::Instant::now();
    let o = BakeOptions { resolution: 1024, padding: 8, ..Default::default() };
    let set = bake_one(&low, &map, Some(&high), None, &o).unwrap();
    println!(
        "1024² bake, 200k triangle high mesh, 3 threads: {:?}, missed {}",
        t.elapsed(),
        set.missed
    );
}

/// C32, measured: a bake that takes every core stays at the load limit, and
/// Stop ends it. Keeps the PC busy for some seconds:
/// `cargo test -p bhippi-texture --release --test bake -- --ignored --nocapture stays_at`.
#[test]
#[ignore = "keeps the processor busy for some seconds"]
fn a_bake_on_every_core_stays_at_the_load_limit() {
    use std::time::{Duration, Instant};
    bhippi_governor::set_limit(60);
    let (low, high) = (sphere(24, 12), sphere(400, 250));
    let map = unwrapped(&low, 2048, 8);
    let o = BakeOptions {
        resolution: 2048,
        padding: 8,
        antialias: 2,
        ao_samples: 512,
        ..Default::default()
    };
    let work = bhippi_governor::begin("Measured bake");
    let watch = std::thread::spawn(|| {
        let mut m = bhippi_governor::meter::Meter::default();
        let (mut seen, start) = (Vec::new(), Instant::now());
        while start.elapsed() < Duration::from_secs(12) {
            std::thread::sleep(Duration::from_secs(1));
            if let Some(l) = m.read(0) {
                seen.push((l.cpu, l.own_cpu, l.memory()));
            }
        }
        let w = &bhippi_governor::works()[0];
        let held = bhippi_governor::held();
        bhippi_governor::cancel(w.id);
        (seen, held, w.progress)
    });
    let _in = work.enter();
    let t = Instant::now();
    let out = bake_one(&low, &map, Some(&high), None, &o);
    let took = t.elapsed();
    let (seen, held, progress) = watch.join().unwrap();
    println!(
        "limit 60 %: (all, ours, memory) each second {seen:.1?}; held {held}; {progress:?}; {took:?}; {}",
        out.as_ref().map_or_else(|e| e.to_string(), |_| "finished".into())
    );
    let late: Vec<f32> = seen.iter().skip(3).map(|s| s.0).collect();
    let mean = late.iter().sum::<f32>() / late.len() as f32;
    assert!(held && mean <= 64.0 && mean > 40.0, "{mean}");
    assert!(matches!(out, Err(BakeError::Stopped)), "Stop ended it");
    bhippi_governor::set_limit(80);
}
