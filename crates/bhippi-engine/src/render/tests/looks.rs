//! Materials of the library (`bhippi_material`) on things.
use bhippi_material::{Layer, Library, Material, Onto, PHOTO, Tile, told};

use super::super::looks::{Painter, fitting, framed, side_for, source};
use super::worn::{apart, block, daylight, model, picture};
use super::*;
use crate::looks::{Laid, Looks, pictures_of};

/// Materials that stay in the library, for tests that need some by name.
const THREE: [&str; 3] = ["steel-brushed", "paint-machine", "gold-polished"];

fn laid(part: Option<&str>, look: &str) -> Laid {
    Laid { part: part.map(str::to_string), look: look.into(), set: Default::default() }
}

/// A ball of a third of a metre with this on it.
fn ball(w: &mut World, at: V3, look: &str) -> Entity {
    let t = Transform { translation: at, scale: [0.3; 3], ..Default::default() };
    let e = put(w, look, t);
    w.insert(e, MeshRenderer { primitive: Some(Primitive::Sphere), ..Default::default() });
    w.insert(e, Looks { parts: vec![laid(None, look)] });
    e
}

fn eye(w: &mut World, at: V3, fov: f32) {
    let t = Transform { translation: at, ..Default::default() };
    let c = put(w, "camera", t);
    w.insert(c, Camera { fov, ..Default::default() });
}

/// The shaders, without a graphics card.
#[test]
fn the_shaders_of_looks_are_good() {
    use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};
    for screen in [false, true] {
        let text = source(screen);
        let module = wgpu::naga::front::wgsl::parse_str(&text)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
    }
}

#[test]
fn tiles_are_as_large_as_they_show_and_as_fits() {
    assert_eq!(side_for(1.0, 300.0), 512, "far off");
    assert_eq!(side_for(0.5, 1200.0), 1024);
    assert_eq!(side_for(4.0, 9000.0), 2048, "never more");
    let room = 384 << 20;
    assert_eq!(fitting(vec![(2048, 4), (1024, 1)], room), [2048, 1024], "all fit");
    let wants = vec![(2048, 4), (1024, 1), (2048, 2)];
    assert_eq!(fitting(wants, room), [1024, 1024, 2048], "the largest gives way");
    assert_eq!(fitting(vec![(2048, 8)], 0), [512], "never less");
}

/// Two boards in one mesh, one along x and one along z: the grain runs along
/// both.
#[test]
fn grain_runs_along_each_board() {
    let (a, b) = (block([1.0, 0.02, 0.1], 1, 0), block([0.1, 0.02, 1.0], 1, 0));
    let first = a.positions.len();
    let mut positions = a.positions.clone();
    positions.extend(b.positions.iter().map(|p| [p[0] + 3.0, p[1], p[2]]));
    let mut indices = a.indices.clone();
    indices.extend(b.indices.iter().map(|i| i + first as u32));
    let all = framed(&positions, &indices, 0);
    for (board, name) in [(&all[..first], "along x"), (&all[first..], "along z")] {
        let wide = |k: usize| {
            let v = board.iter().map(|f| f.piece[k]);
            v.clone().fold(f32::MIN, f32::max) - v.fold(f32::MAX, f32::min)
        };
        assert!((wide(0) - 1.0).abs() < 1e-3, "{name}: {}", wide(0));
        assert!(wide(1).max(wide(2)) < 0.11, "{name}: {} {}", wide(1), wide(2));
    }
    // What turns the model's ways to the board's: its long way to x.
    let turned = |q: [f32; 4], v: V3| {
        let u = [q[0], q[1], q[2]];
        let t = math::add(math::cross(u, v), math::scale(v, q[3]));
        math::add(v, math::scale(math::cross(u, t), 2.0))
    };
    let along = turned(all[first].lean, [0.0, 0.0, 1.0]);
    assert!(along[0].abs() > 0.999, "{along:?}");
}

/// The tile of a surface as its file has it.
fn tile_of(library: &Library, surface: &str) -> Tile {
    let layer = Layer { surface: surface.into(), ..Default::default() };
    let m = Material { layers: vec![layer], ..Default::default() };
    told(library, &m, Onto::Any).tiles.remove(0)
}

/// One picture of a tile, as numbers.
fn pixels(r: &GameRenderer, from: &wgpu::Texture, side: u32) -> Vec<[f32; 4]> {
    let wide = from.format() == wgpu::TextureFormat::Rgba16Float;
    let row = side * if wide { 8 } else { 4 };
    let back = r.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * side),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = r.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        from.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &back,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(side),
            },
        },
        wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
    );
    r.queue.submit([encoder.finish()]);
    back.map_async(wgpu::MapMode::Read, .., |_| {});
    r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let bytes = back.get_mapped_range(..).unwrap();
    let half = |b: &[u8]| half::f16::from_le_bytes([b[0], b[1]]).to_f32();
    match wide {
        true => (bytes.as_chunks::<8>().0.iter())
            .map(|p| std::array::from_fn(|k| half(&p[2 * k..])))
            .collect(),
        false => {
            (bytes.as_chunks::<4>().0.iter()).map(|p| p.map(|v| f32::from(v) / 255.0)).collect()
        }
    }
}

/// How much a tile jumps where it meets itself, against the most that any two
/// lines of pixels in it differ.
#[expect(clippy::needless_range_loop, reason = "a channel of every pixel, not a pixel")]
fn jump(pixels: &[[f32; 4]], side: usize) -> f32 {
    let mut worst = 0.0f32;
    for channel in 0..4 {
        for across in [true, false] {
            let at = |line: usize, k: usize| {
                pixels[if across { k * side + line } else { line * side + k }][channel]
            };
            let step = |line: usize| {
                let next = (line + 1) % side;
                (0..side).map(|k| (at(line, k) - at(next, k)).abs()).sum::<f32>() / side as f32
            };
            let inside = (0..side - 1).map(step).fold(0.0, f32::max);
            worst = worst.max(step(side - 1) / (inside + 0.004));
        }
    }
    worst
}

/// Every surface there is, those from photographs too, painted by the graphics
/// card: no tile shows where it begins again.
#[test]
fn every_tile_closes_on_itself() {
    // Those that are one whole picture: bars that stand on the lower edge, and
    // the end of a log with nothing round it.
    const WHOLE: [&str; 2] = ["screen", "wood_end"];
    let dir = project("looks-tiles");
    let Some(r) = renderer(&dir) else { return };
    const SIDE: u32 = 256;
    let mut painter = Painter::new((&r.device, &r.queue), &r.linear, &dir);
    let library = painter.library;
    // The photographs, where a project has them.
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bhippi-material/pictures");
    for p in library.surfaces.values().filter_map(|s| s.picture.as_ref()) {
        for (at, file) in pictures_of(&p.name).iter().zip(PHOTO) {
            let at = dir.join(at);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::copy(kept.join(&p.name).join(file), at).unwrap();
        }
    }
    let (mut bad, mut times) = (Vec::new(), Vec::new());
    for id in library.surfaces.keys() {
        let tile = tile_of(library, id);
        let start = std::time::Instant::now();
        let set = match painter.paint(std::slice::from_ref(&tile), SIDE, 0) {
            Ok(set) => set,
            Err(e) => {
                bad.push(format!("{id}: {e}"));
                continue;
            }
        };
        let first = start.elapsed();
        let start = std::time::Instant::now();
        painter.paint(&[tile], SIDE, 0).unwrap();
        times.push((first, start.elapsed(), id));
        for (picture, what) in set.pictures.iter().zip(["colour", "shape", "touch"]) {
            let pixels = pixels(&r, picture, SIDE);
            if pixels.iter().flatten().any(|v| !v.is_finite()) {
                bad.push(format!("{id}: {what} has numbers that are none"));
            }
            let jump = jump(&pixels, SIDE as usize);
            if jump > 1.3 && !WHOLE.contains(&id.as_str()) {
                bad.push(format!("{id}: {what} jumps {jump:.2} times as far at its edge"));
            }
        }
    }
    times.sort_by_key(|t| std::cmp::Reverse(t.0));
    let ms = |t: &std::time::Duration| t.as_secs_f64() * 1000.0;
    let mean = |of: &dyn Fn(&(std::time::Duration, std::time::Duration, &String)) -> f64| {
        times.iter().map(of).sum::<f64>() / times.len() as f64
    };
    eprintln!(
        "{} surfaces, {SIDE} px: the first time {:.1} ms each with making its program, again {:.1} ms; \
         slowest {} with {:.0} ms",
        times.len(),
        mean(&|t| ms(&t.0)),
        mean(&|t| ms(&t.1)),
        times[0].2,
        ms(&times[0].0),
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Under a sky that is white everywhere nothing may shine brighter than it.
#[test]
fn nothing_gives_back_more_light_than_it_gets() {
    let dir = project("looks-furnace");
    let Some(mut r) = renderer(&dir) else { return };
    // Some by name, and the first with each of the rarer ways of light.
    let library = Library::built_in();
    let mut names: Vec<&str> = THREE.to_vec();
    type Has = fn(&bhippi_material::material::Look) -> bool;
    let words: [(&str, Has); 5] = [
        ("coat", |l| l.coat.is_some_and(|v| v > 0.5)),
        ("sheen", |l| l.sheen.is_some_and(|v| v > 0.3)),
        ("scatter", |l| l.scatter.is_some_and(|v| v > 0.3)),
        ("film", |l| l.film.is_some_and(|v| v > 0.0)),
        ("glass", |l| l.glass.is_some_and(|v| v > 0.0)),
    ];
    for (word, has) in words {
        let glows = |m: &Material| m.layers.iter().any(|l| l.look.glow.is_some());
        let found =
            library.materials.values().find(|m| !glows(m) && m.layers.iter().any(|l| has(&l.look)));
        names.push(&found.unwrap_or_else(|| panic!("nothing has {word}")).id);
    }
    // White light as the picture shows it (`curve` in game.wgsl).
    let white = (2.51 + 0.03) / (2.43 + 0.59 + 0.14f32);
    let white = ((1.055 * white.powf(1.0 / 2.4) - 0.055) * 255.0).round() as u8;
    let mut seen = Vec::new();
    for look in names {
        let mut w = World::new();
        eye(&mut w, [0.0, 0.0, 1.0], 22.0);
        let sky = put(&mut w, "sky", Transform::default());
        let even = [1.0; 3];
        w.insert(
            sky,
            Sky { top: even, horizon: even, ground: even, ambient: 1.0, sun_disc: false },
        );
        w.insert(sky, Environment { show_sky: false, background: [0.0; 3], ..Default::default() });
        ball(&mut w, [0.0; 3], look);
        let f = picture(&mut r, &w, (128, 128));
        let all = f.bgra.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2]));
        let most = all.max().unwrap();
        seen.push(format!("{look} {most} of {white}, in the middle {:?}", px(&f, 64, 64)));
        assert!(most <= white + 1, "{seen:#?}");
        assert!(luma(px(&f, 64, 64)) > 3.0, "it is there: {seen:#?}");
    }
    eprintln!("{seen:#?}");
}

/// Three balls side by side, each with its own look, and what that costs.
#[test]
fn three_materials_on_balls_look_like_themselves() {
    let dir = project("looks-balls");
    let Some(mut r) = renderer(&dir) else { return };
    let mut w = World::new();
    eye(&mut w, [0.0, 0.0, 2.0], 32.0);
    daylight(&mut w);
    for (look, x) in THREE.into_iter().zip([-0.36, 0.0, 0.36]) {
        ball(&mut w, [x, 0.0, 0.0], look);
    }
    let size = (384, 192);
    let start = std::time::Instant::now();
    let f = picture(&mut r, &w, size);
    let first = start.elapsed();
    let again = picture(&mut r, &w, size);
    assert!(f.bgra == again.bgra, "the same again");
    eprintln!("the first picture with three materials took {:.1} s", first.as_secs_f64());
    // The middle of each, over a few pixels.
    let at = |x: u32| -> V3 {
        let mut sum = [0.0; 3];
        for (dx, dy) in (0..20).flat_map(|x| (0..20).map(move |y| (x, y))) {
            let c = px(&f, x + dx - 10, 86 + dy);
            sum = std::array::from_fn(|k| sum[k] + f32::from(c[k]) / 400.0);
        }
        sum
    };
    let middle = |x: f32| (192.0 + x * 96.0 / (2.0 * 16f32.to_radians().tan())) as u32;
    let [steel, machine, gold] = [-0.36, 0.0, 0.36].map(|x| at(middle(x)));
    eprintln!("steel {steel:?}, paint {machine:?}, gold {gold:?}");
    // Under a blue sky steel is as blue, gold is not, and paint is its own.
    let warm = |c: V3| c[0] / c[2];
    assert!(warm(steel) < 1.0 && warm(gold) > warm(steel) * 1.3, "{steel:?} {gold:?}");
    assert!(warm(machine) > 2.0, "{machine:?}");
    let off = |a: V3, b: V3| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>();
    assert!(off(steel, machine) > 25.0 && off(machine, gold) > 25.0, "each its own");
}

/// Milk in a clear thing shows in its own colour, however thick the thing is.
#[test]
fn what_is_cloudy_has_the_colour_of_its_milk() {
    let dir = project("looks-milk");
    let Some(mut r) = renderer(&dir) else { return };
    let library = Library::built_in();
    let milk = |m: &Material| -> Option<V3> {
        let l = m.layers.first()?;
        let look = bhippi_material::look_of(l, library.surface(&l.surface).ok()?);
        look.cloudy.filter(|c| *c > 15.0)?;
        Some(look.cloud_color?.light().map(|v| v as f32))
    };
    // The one with the most colour in its milk.
    let span = |c: V3| {
        c.into_iter().fold(0.0, f32::max) / c.into_iter().fold(f32::MAX, f32::min).max(0.001)
    };
    let all = library.materials.values().filter_map(|m| Some((m, milk(m)?)));
    let (m, color) = all.max_by(|a, b| span(a.1).total_cmp(&span(b.1))).unwrap();
    let mut w = World::new();
    eye(&mut w, [0.0, 0.0, 1.2], 32.0);
    daylight(&mut w);
    ball(&mut w, [0.0; 3], &m.id);
    let f = picture(&mut r, &w, (128, 128));
    let seen = px(&f, 64, 64).map(|v| (f32::from(v) / 255.0).powf(2.2));
    let most = (0..3).max_by(|a, b| color[*a].total_cmp(&color[*b])).unwrap();
    let others = (0..3).filter(|k| *k != most).map(|k| seen[k]).fold(0.0, f32::max);
    eprintln!("{}: milk {color:?}, seen {seen:?}", m.id);
    assert!(seen[most] > 0.03 && seen[most] > others * 2.0, "{}: {seen:?} of {color:?}", m.id);
}

/// A model of a box with two materials: only the part that is named changes,
/// a wrong name is told, and without the component all is as it was.
#[test]
fn a_look_is_on_the_part_that_it_names() {
    use bhippi_formats::glb_scene::{Scene as File, SceneMaterial, SceneNode, write_scene};
    let dir = project("looks-part");
    let Some(mut r) = renderer(&dir) else { return };
    let plain = |name: &str| SceneMaterial {
        name: name.into(),
        base_color: [0.2, 0.2, 0.6, 1.0],
        roughness: 0.7,
        ..Default::default()
    };
    let side = |x: f32, material| SceneNode {
        name: format!("side {material}"),
        translation: [x, 0.0, 0.0],
        meshes: vec![block([0.5, 0.5, 0.5], 2, material)],
        ..Default::default()
    };
    let nodes = vec![side(-0.4, 0), side(0.4, 1)];
    let file = File {
        name: "two".into(),
        nodes,
        materials: vec![plain("left"), plain("right")],
        ..Default::default()
    };
    std::fs::write(dir.join("two.glb"), write_scene(&file).unwrap()).unwrap();
    let mut w = World::new();
    eye(&mut w, [0.0, 0.25, 2.5], 32.0);
    daylight(&mut w);
    let e = model(&mut w, "two.glb", [0.0; 3]);
    let size = (256, 128);
    let before = picture(&mut r, &w, size);
    assert!(r.layers.is_none(), "nothing is made for a scene without looks");
    let half = |f: &Frame, right: bool| Frame {
        width: 128,
        height: 128,
        bgra: (f.bgra.as_chunks::<{ 256 * 4 }>().0.iter())
            .flat_map(|row| if right { &row[512..] } else { &row[..512] })
            .copied()
            .collect(),
    };
    w.insert(e, Looks { parts: vec![laid(Some("right"), THREE[2])] });
    let with = picture(&mut r, &w, size);
    assert!(half(&with, false).bgra == half(&before, false).bgra, "the left one is as it was");
    let change = apart(&half(&with, true), &half(&before, true));
    assert!(change > 3.0, "the right one is gold: {change}");
    // One that is not in the library: told once, and drawn as its file says.
    w.insert(e, Looks { parts: vec![laid(None, "gold-polishd")] });
    let f = r.render(&w, &[], &[], size.0, size.1).unwrap();
    assert!(f.bgra == before.bgra, "as its file says");
    assert!(r.errors[0].contains("gold-polished"), "{:?}", r.errors);
    r.errors.clear();
    w.remove::<Looks>(e);
    assert!(picture(&mut r, &w, size).bgra == before.bgra, "and all is as before");
    assert!(r.layers.is_none(), "what was made is gone");
}
