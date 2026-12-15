//! G3.11 smart masks, smart materials and the starter set (acceptance C15):
//! masks follow the mesh and its bake; each starter material, drawn on the
//! test prop, matches its golden image.

mod common;

use bhippi_geom::{HalfEdgeId, Mesh};
use bhippi_texture::image::raster_triangle;
use bhippi_texture::preview::{PreviewOptions, preview};
use bhippi_texture::smart::{SmartKind, SmartMask, starter_set};
use bhippi_texture::surface::{hard_edges, surface};
use bhippi_texture::uv::{self, UnwrapOptions, UvMap};
use bhippi_texture::{BakeOptions, BakeSet, Channel, Image, TextureDoc, bake};
use common::*;

fn baked(mesh: &Mesh, resolution: u32) -> (UvMap, BakeSet) {
    let seams = hard_edges(mesh, 40.0);
    let o = UnwrapOptions { resolution, padding: 4, seams, ..Default::default() };
    let map = uv::unwrap(mesh, &o).unwrap();
    let o = BakeOptions {
        resolution,
        antialias: 2,
        ao_samples: 64,
        ao_distance: 0.5,
        ..Default::default()
    };
    let set = bake(mesh, &map, None, None, &o).unwrap();
    (map, set)
}

/// The mean of a mask over the texels whose point on the mesh passes.
fn mean(mesh: &Mesh, map: &UvMap, mask: &Image, pick: impl Fn([f32; 3], [f32; 3]) -> bool) -> f32 {
    let (mut sum, mut n) = (0.0, 0);
    for t in surface(mesh, Some(map), 40.0) {
        raster_triangle(t.uv, mask.width, mask.height, |x, y, w| {
            let mix = |v: [[f32; 3]; 3]| {
                [0, 1, 2].map(|k| v[0][k] * w[0] + v[1][k] * w[1] + v[2][k] * w[2])
            };
            if pick(mix(t.pos), mix(t.normal)) {
                sum += mask.get(x, y)[0];
                n += 1;
            }
        });
    }
    assert!(n > 20, "only {n} texels picked");
    sum / n as f32
}

/// Distance to the nearest edge of the unit cube's face.
fn edge(p: [f32; 3]) -> f32 {
    let mut d = p.map(|c| 0.5 - c.abs());
    d.sort_by(f32::total_cmp);
    d[1]
}

#[test]
fn edge_wear_is_on_the_edges_only() {
    let mesh = cube();
    let (map, set) = baked(&mesh, 256);
    let m = SmartMask::edge_wear(0.5).evaluate(&set);
    assert!(mean(&mesh, &map, &m, |p, _| edge(p) < 0.01) > 0.8);
    assert_eq!(mean(&mesh, &map, &m, |p, _| edge(p) > 0.1), 0.0);
}

#[test]
fn dirt_gathers_where_parts_meet_and_not_in_the_open() {
    let mesh = prop();
    let (map, set) = baked(&mesh, 256);
    let m = SmartMask::dirt(0.6).evaluate(&set);
    // The strip of the crate's top beside the block, and its open side.
    let beside = |p: [f32; 3], n: [f32; 3]| {
        n[1] > 0.9
            && (p[1] - 0.7).abs() < 1e-3
            && (0.0..0.03).contains(&(p[0] + 0.05))
            && p[2].abs() < 0.3
    };
    let open = |p: [f32; 3], n: [f32; 3]| n[0] > 0.9 && p[0] > 0.59 && (0.2..0.5).contains(&p[1]);
    let (a, b) = (mean(&mesh, &map, &m, beside), mean(&mesh, &map, &m, open));
    assert!(a > 0.6 && b < 0.05, "beside {a}, open {b}");
}

#[test]
fn dust_slope_position_and_thickness_follow_their_rules() {
    let mesh = prop();
    let (map, set) = baked(&mesh, 256);
    let m = SmartMask::dust(0.4).evaluate(&set);
    assert!(mean(&mesh, &map, &m, |_, n| n[1] > 0.99) > 0.99);
    assert_eq!(mean(&mesh, &map, &m, |_, n| n[1] < 0.3), 0.0);
    // The ball between 30° and 60° from up, and the rest of the mesh.
    let m = SmartMask { softness: 0.01, ..SmartMask::slope(30.0, 60.0) }.evaluate(&set);
    let angle = |n: [f32; 3]| n[1].clamp(-1.0, 1.0).acos().to_degrees();
    assert!(mean(&mesh, &map, &m, |_, n| (36.0..54.0).contains(&angle(n))) > 0.97);
    assert!(mean(&mesh, &map, &m, |_, n| !(22.0..68.0).contains(&angle(n))) < 0.02);
    // Half way up (the prop is 1.215 tall).
    let m = SmartMask::new(SmartKind::Position { from: 0.4, to: 0.6 }).evaluate(&set);
    assert!(mean(&mesh, &map, &m, |p, _| p[1] > 0.75) > 0.99);
    assert!(mean(&mesh, &map, &m, |p, _| p[1] < 0.45) < 0.01);
    // The fin is 0.08 thick, the crate over a metre.
    let m = SmartMask::thin(0.3).evaluate(&set);
    let fin =
        |p: [f32; 3], n: [f32; 3]| p[0] > 0.1 && p[2] < -0.41 && p[1] > 0.75 && n[2].abs() > 0.9;
    let side = |p: [f32; 3], n: [f32; 3]| {
        n[0] > 0.9 && p[0] > 0.59 && (0.2..0.5).contains(&p[1]) && p[2].abs() < 0.4
    };
    assert!(mean(&mesh, &map, &m, fin) > 0.95);
    assert!(mean(&mesh, &map, &m, side) < 0.05);
}

#[test]
fn grunge_is_patchy_repeats_by_seed_and_runs_across_seams() {
    let mesh = cube();
    let (map, set) = baked(&mesh, 256);
    let g =
        |seed| SmartMask::new(SmartKind::Grunge { amount: 0.5, scale: 6.0, seed }).evaluate(&set);
    let a = g(1);
    assert_eq!(a, g(1));
    assert_ne!(a, g(2));
    let all = mean(&mesh, &map, &a, |_, _| true);
    assert!((0.2..0.8).contains(&all), "{all}");
    // Either side of every cut edge shows the same patch.
    for e in map.seams(&mesh) {
        let side = |h: HalfEdgeId| {
            let f = mesh.face(h).unwrap();
            let k = mesh.face_halfedges(f).position(|g| g == h).unwrap();
            let c = map.corners[f.index()].as_ref().unwrap();
            let (p, q) = (c[k], c[(k + 1) % c.len()]);
            [0, 1].map(|i| (p[i] + q[i]) * 0.5)
        };
        let (x, y) = (a.sample(side(e.half(0)))[0], a.sample(side(e.half(1)))[0]);
        assert!((x - y).abs() < 0.15, "{x} {y}");
    }
}

#[test]
fn masks_follow_a_changed_mesh_and_a_changed_bake() {
    let text = "uv_unwrap resolution=128\nbake resolution=128 ao_distance=0.5\n\
                layer_add_fill name=dirt roughness=1\n\
                mask_generator layer=dirt kind=dirt amount=0.7";
    let plate = cuboid([-1.0, -0.2, -1.0], [1.0, 0.0, 1.0]);
    let mut doc = TextureDoc::from_text(merge(std::slice::from_ref(&plate)), text).unwrap();
    let dirty = |d: &TextureDoc| {
        let t = d.textures(128).unwrap();
        t.get(Channel::Roughness).data.iter().filter(|&&v| v > 0.75).count()
    };
    assert_eq!(dirty(&doc), 0);
    // Put a box on the plate: dirt appears round it, with no new commands.
    doc.set_mesh(merge(&[plate, cuboid([-0.4, 0.0, -0.4], [0.4, 0.8, 0.4])])).unwrap();
    let near = dirty(&doc);
    assert!(near > 100, "{near}");
    assert_eq!(doc.to_text().lines().count(), 4);
    // Bake again with AO that sees hardly any distance: less dirt.
    doc.run("bake resolution=128 ao_distance=0.02").unwrap();
    assert!(dirty(&doc) < near);
}

#[test]
fn starter_materials_match_their_golden_images() {
    let mesh = prop();
    let (map, set) = baked(&mesh, 256);
    let all = starter_set();
    assert!(all.len() >= 6);
    let mut seen: Vec<Image> = Vec::new();
    for m in &all {
        let textures = m.stack().evaluate(256, Some(&set));
        let o = PreviewOptions { size: 192, ..Default::default() };
        let img = preview(&mesh, &map, &textures, &o);
        golden(&format!("material_{}", m.name), &img, 0.01);
        assert!(seen.iter().all(|o| *o != img), "{} looks like another", m.name);
        seen.push(img);
    }
}
