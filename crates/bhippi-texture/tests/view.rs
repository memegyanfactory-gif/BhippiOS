//! The Model editor's view: what is drawn is what is picked, a rectangle
//! selects through the model or only what is seen, and it keeps up with the
//! hand.

use std::sync::Arc;
use std::time::Instant;

use bhippi_geom::{Command, Mesh};
use bhippi_texture::pick::{self, Kind};
use bhippi_texture::preview::{PreviewOptions, preview_faces};
use bhippi_texture::view::{Camera, Deform, Geometry, Marks, Renderer, Shading, Style};

fn made(lines: &[&str]) -> Mesh {
    let mut m = Mesh::new();
    for l in lines {
        Command::parse(l).unwrap().apply(&mut m).unwrap();
    }
    m
}

/// Looks along -Z from 10 m; a metre at the origin is 60 pixels.
fn front(flat: bool) -> Camera {
    Camera {
        eye: [0., 0., 10.],
        right: [1., 0., 0.],
        up: [0., 1., 0.],
        back: [0., 0., 1.],
        half: if flat { 5. } else { 0.5 },
        flat,
        size: [800., 600.],
    }
}

/// From above and the side.
fn corner(size: [f32; 2], away: f32) -> Camera {
    let (s, c) = 0.6f32.sin_cos();
    let (t, d) = 0.5f32.sin_cos();
    let back = [s * d, t, c * d];
    let right = [c, 0., -s];
    let up = [
        back[1] * right[2] - back[2] * right[1],
        back[2] * right[0] - back[0] * right[2],
        back[0] * right[1] - back[1] * right[0],
    ];
    Camera { eye: back.map(|v| v * away), right, up, back, half: 0.35, flat: false, size }
}

#[test]
fn a_point_projects_and_its_ray_comes_back() {
    for cam in [front(false), front(true), corner([640., 400.], 5.)] {
        let p = [0.3, -0.4, 0.2];
        let at = cam.project(p).unwrap();
        let (o, d) = cam.ray(at[0], at[1]);
        let t: f32 = (0..3).map(|k| (p[k] - o[k]) * d[k]).sum();
        for k in 0..3 {
            assert!((o[k] + d[k] * t - p[k]).abs() < 1e-3, "{cam:?}");
        }
    }
    assert_eq!(front(false).project([0., 0., 20.]), None);
    let at = front(true).project([2., 1., 0.]).unwrap();
    assert_eq!([at[0], at[1]], [520., 240.]);
}

#[test]
fn faces_are_where_they_are_seen_and_rectangles_select() {
    let m = made(&["cube position=[0, 0, 0] size=2"]);
    let g = Geometry::new(&m, None);
    for flat in [false, true] {
        let cam = front(flat);
        let frame = Renderer::default().draw(
            &g,
            &g.rest,
            None,
            &cam,
            &Marks::default(),
            &Style { fine: flat, ..Style::default() },
        );
        let face = frame.face_at(400., 300.).unwrap();
        let towards = m.face_area_normal(bhippi_geom::FaceId(face));
        assert!(towards[2] > 0., "the side that faces the eye");
        assert_eq!(frame.face_at(10., 10.), None);
        let all = [0., 0., 800., 600.];
        let pick = |kind, seen| pick::in_rect(&g, &g.rest, &cam, all, kind, seen).len();
        assert_eq!(
            [pick(Kind::Vertex, None), pick(Kind::Edge, None), pick(Kind::Face, None)],
            [8, 12, 6]
        );
        assert_eq!(pick(Kind::Face, Some(&frame)), 1);
        // Straight on, the far corners of a flat view lie behind the near ones.
        assert_eq!(pick(Kind::Vertex, Some(&frame)), 4, "flat: {flat}");
        // A small rectangle inside one face, away from every edge.
        let small = [390., 290., 410., 310.];
        assert_eq!(pick::in_rect(&g, &g.rest, &cam, small, Kind::Face, Some(&frame)), [face]);
        assert_eq!(pick::in_rect(&g, &g.rest, &cam, small, Kind::Face, None).len(), 2);
        assert!(pick::in_rect(&g, &g.rest, &cam, small, Kind::Edge, None).is_empty());
        // The right half, from outside the model.
        let right = [450., 100., 700., 500.];
        assert_eq!(pick::in_rect(&g, &g.rest, &cam, right, Kind::Vertex, None).len(), 4);
    }
}

#[test]
fn from_the_corner_only_what_is_seen_is_found() {
    let m = made(&["cube position=[0, 0, 0] size=1"]);
    let g = Geometry::new(&m, None);
    let cam = corner([600., 600.], 4.);
    let frame =
        Renderer::default().draw(&g, &g.rest, None, &cam, &Marks::default(), &Style::default());
    let all = [0., 0., 600., 600.];
    let seen = |kind| pick::in_rect(&g, &g.rest, &cam, all, kind, Some(&frame)).len();
    assert_eq!([seen(Kind::Vertex), seen(Kind::Edge), seen(Kind::Face)], [7, 9, 3]);
    // The hidden corner: not by a click, unless asked to look through.
    let hidden = g
        .vertices
        .iter()
        .copied()
        .find(|v| !frame.sees(cam.project(g.rest.pos[*v as usize]).unwrap()))
        .unwrap();
    let p = cam.project(g.rest.pos[hidden as usize]).unwrap();
    let at = |through| pick::at(&g, &g.rest, [p[0], p[1]], 8., Kind::Vertex, &frame, through);
    assert_eq!((at(false), at(true)), (None, Some(hidden)));
    // Every seen edge is found at its middle.
    for e in &g.edges {
        let [a, b] = [e.a, e.b].map(|v| g.rest.pos[v as usize]);
        let p = cam.project([0, 1, 2].map(|k| (a[k] + b[k]) / 2.)).unwrap();
        if frame.sees(p) {
            let found = pick::at(&g, &g.rest, [p[0] + 2., p[1]], 8., Kind::Edge, &frame, false);
            assert_eq!(found, Some(e.id));
        }
    }
}

#[test]
fn a_drag_shows_before_any_command_runs() {
    let m = made(&["cube position=[0, 0, 0] size=1"]);
    let g = Geometry::new(&m, None);
    let up = Deform {
        vertices: Arc::new(g.vertices.clone()),
        to: [[1., 0., 0., 2.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        weights: None,
    };
    let shape = g.shape(&[up]);
    let cam = front(true);
    let frame =
        Renderer::default().draw(&g, &shape, None, &cam, &Marks::default(), &Style::default());
    assert!(frame.face_at(400., 300.).is_none() && frame.face_at(520., 300.).is_some());
}

#[test]
fn marks_and_shadings_show() {
    let m = made(&["cube position=[0, 0, 0] size=2"]);
    let g = Geometry::new(&m, None);
    let cam = corner([200., 200.], 8.);
    let px = |marks: &Marks, shading| {
        let style = Style { shading, dots: true, ..Style::default() };
        let f = Renderer::default().draw(&g, &g.rest, None, &cam, marks, &style);
        let at = (100 * 200 + 108) * 4;
        [f.bgra[at + 2], f.bgra[at + 1], f.bgra[at]]
    };
    let none = Marks::default();
    let plain = px(&none, Shading::Solid);
    assert_ne!(plain, px(&none, Shading::Wire));
    assert_ne!(plain, px(&none, Shading::Xray));
    let chosen = Marks { faces: vec![true; 6], ..Marks::default() };
    let on = px(&chosen, Shading::Solid);
    assert!(i32::from(on[0]) - i32::from(on[2]) > 60, "orange: {on:?}");
}

#[test]
fn rig_colours_follow_weights_without_changing_picks() {
    let m = made(&["cube position=[0, 0, 0] size=2"]);
    let g = Geometry::new(&m, None);
    let cam = corner([200., 200.], 8.);
    let draw = |weights, bones| {
        let marks = Marks { weights, bones, ..Marks::default() };
        Renderer::default().draw(&g, &g.rest, None, &cam, &marks, &Style::default())
    };
    let cold = draw(vec![0.; 8], vec![]);
    let hot = draw(vec![1.; 8], vec![]);
    let rig = draw(vec![1.; 8], vec![([[0., -0.8, 0.], [0., 0.8, 0.]], true)]);
    let i = (100 * 200 + 108) * 4;
    assert!(cold.bgra[i] > cold.bgra[i + 2]);
    assert!(hot.bgra[i] < hot.bgra[i + 2]);
    assert_ne!(rig.bgra, hot.bgra);
    assert_eq!(rig.face_at(100., 100.), cold.face_at(100., 100.));
}

#[test]
fn a_hidden_vertex_shows_nowhere() {
    let m = made(&["cube position=[0, 0, 0] size=2"]);
    let g = Geometry::new(&m, None);
    let ink = [1.0, 0.0, 1.0, 1.0];
    // The far corner moves over every row of the picture's strips.
    for up in 0..70 {
        let mut cam = corner([640., 400.], 8.);
        cam.size[1] += up as f32 * 2.;
        let draw = |dots| {
            let style = Style { dots, dot: ink, ..Style::default() };
            Renderer::default().draw(&g, &g.rest, None, &cam, &Marks::default(), &style)
        };
        let (with, without) = (draw(true), draw(false));
        let far = cam.project([-1., -1., -1.]).unwrap();
        for y in -4..=4 {
            for x in -4..=4 {
                let at = ((far[1] as i32 + y) * 640 + far[0] as i32 + x) as usize * 4;
                assert_eq!(with.bgra[at..at + 4], without.bgra[at..at + 4], "{up}: {x}, {y}");
            }
        }
    }
}

/// `cargo test --release -p bhippi-texture --test view -- --ignored --nocapture`
#[test]
#[ignore = "timing"]
fn how_fast_it_turns() {
    for (segments, rings) in [(48, 24), (200, 125), (400, 250)] {
        let line = format!("sphere position=[0, 0, 0] radius=1 segments={segments} rings={rings}");
        let m = made(&[&line]);
        let t = Instant::now();
        let g = Geometry::new(&m, None);
        let built = t.elapsed();
        let mut r = Renderer::default();
        let size = [1400., 860.];
        println!("{} triangles: ready in {built:.1?}", g.triangles());
        for (what, shading, fine) in [
            ("moving, solid", Shading::Solid, false),
            ("moving, lit", Shading::Lit, false),
            ("still, lit", Shading::Lit, true),
            ("still, wire", Shading::Wire, true),
        ] {
            let style = Style { shading, fine, dots: true, ..Style::default() };
            let mut times: Vec<_> = (0..15)
                .map(|i| {
                    let cam = corner(size, 3.5 + i as f32 * 0.01);
                    let t = Instant::now();
                    r.draw(&g, &g.rest, None, &cam, &Marks::default(), &style);
                    t.elapsed()
                })
                .collect();
            times.sort();
            println!("  {what}: middle {:.1?}, worst {:.1?}", times[7], times[14]);
        }
        let d = Deform {
            vertices: Arc::new(g.vertices.clone()),
            to: [[1., 0., 0., 0.1], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            weights: None,
        };
        let t = Instant::now();
        g.shape(&[d]);
        println!("  a drag's points: {:.1?}", t.elapsed());
        let mut set = bhippi_texture::TextureSet::new(1);
        set.get_mut(bhippi_texture::Channel::Roughness).set(0, 0, &[0.75]);
        let mut corners = vec![None; m.face_slots()];
        for f in m.faces() {
            corners[f.index()] = Some(vec![[0.0; 2]; m.face_vertices(f).count()]);
        }
        let uv = bhippi_texture::UvMap { corners, ..Default::default() };
        for size in [430, 860] {
            let t = Instant::now();
            preview_faces(&m, &uv, &set, &PreviewOptions { size, ..Default::default() });
            println!("  before, {size} px square: {:.1?}", t.elapsed());
        }
    }
}
