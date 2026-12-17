//! The editor's views of a project as PNGs, with their frame times.
//! cargo run -p bhippi-engine --release --example editor_views -- ROOT OUT_DIR [FRAMES]
use bhippi_engine::control::{Shading, ViewKind, ViewState};
use bhippi_engine::files::prefab;
use bhippi_engine::render::{GameRenderer, MeshRenderer, Selection};
use bhippi_engine::world::{StableId, World};
use std::{env, fs, path::Path, time::Instant};

const SIZE: (u32, u32) = (1600, 900);

fn main() -> Result<(), String> {
    let a: Vec<_> = env::args().collect();
    let (Some(root), Some(out)) = (a.get(1).map(Path::new), a.get(2).map(Path::new)) else {
        return Err("ROOT OUT_DIR [FRAMES]".into());
    };
    let frames: usize = a.get(3).and_then(|n| n.parse().ok()).unwrap_or(0);
    let game = fs::read_to_string(root.join("game.json")).map_err(|e| e.to_string())?;
    let game: serde_json::Value = serde_json::from_str(&game).map_err(|e| e.to_string())?;
    let file = game["start_scene"].as_str().ok_or("Missing start_scene")?;
    let scene = fs::read_to_string(root.join(file)).map_err(|e| e.to_string())?;
    let world = prefab::load(&scene, &bhippi_engine::registry(), file, &prefab::from_project(root))
        .map_err(|e| e.message)?;
    let mut r = GameRenderer::new(root)?;
    r.selection = Some(Selection::default());

    let save = |r: &mut GameRenderer, name: &str| -> Result<(), String> {
        let f = r.render(&world, &[], &[], SIZE.0, SIZE.1)?;
        let rgb: Vec<u8> =
            f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        image::save_buffer(out.join(name), &rgb, f.width, f.height, image::ColorType::Rgb8)
            .map_err(|e| e.to_string())
    };
    let set = |r: &mut GameRenderer, views: Vec<ViewState>| {
        r.selection.as_mut().expect("made above").views.set(views, 1);
    };
    let one = |shading| ViewState { kind: ViewKind::Persp, shading, wire_over: false, grid: true };
    let four = |flat, main| -> Vec<ViewState> {
        let of = |kind, shading| ViewState { kind, shading, wire_over: false, grid: true };
        vec![
            of(ViewKind::Top, flat),
            of(ViewKind::Persp, main),
            of(ViewKind::Front, flat),
            of(ViewKind::Side, flat),
        ]
    };
    // The lead and another, the nearest two things that are not the ground.
    let picked: Vec<StableId> = {
        save(&mut r, "view-0.png")?;
        let s = r.selection.as_ref().expect("made above");
        let mut found: Vec<StableId> = Vec::new();
        for (x, y) in [(0.5, 0.45), (0.35, 0.5), (0.65, 0.5), (0.45, 0.65), (0.6, 0.7)] {
            let at = [(SIZE.0 as f32 * x) as u32, (SIZE.1 as f32 * y) as u32];
            found.extend(s.under(at).1.filter(|id| !found.contains(id)));
        }
        found
    };
    let choose = |r: &mut GameRenderer| {
        let s = r.selection.as_mut().expect("made above");
        s.choose(picked.first().copied(), picked.get(1..2).unwrap_or_default());
    };
    for (name, shading) in [
        ("shade-wire.png", Shading::Wire),
        ("shade-solid.png", Shading::Solid),
        ("shade-xray.png", Shading::Xray),
        ("shade-textured.png", Shading::Textured),
        ("shade-lit.png", Shading::Lit),
    ] {
        set(&mut r, vec![one(shading)]);
        choose(&mut r);
        save(&mut r, name)?;
    }
    set(&mut r, vec![ViewState { wire_over: true, ..one(Shading::Solid) }]);
    save(&mut r, "shade-solid-wire.png")?;
    set(&mut r, four(Shading::Wire, Shading::Lit));
    save(&mut r, "quad.png")?;
    set(&mut r, four(Shading::Solid, Shading::Textured));
    save(&mut r, "quad-solid.png")?;

    if frames > 0 {
        println!("{}x{}, {} meshes", SIZE.0, SIZE.1, world.query::<MeshRenderer>().count());
        let cases: [(&str, Vec<ViewState>, Option<usize>, bool); 8] = [
            ("one view, lit, all new", vec![one(Shading::Lit)], None, false),
            ("one view, solid, all new", vec![one(Shading::Solid)], None, false),
            ("one view, wire, all new", vec![one(Shading::Wire)], None, false),
            ("four views, all new", four(Shading::Wire, Shading::Lit), None, false),
            ("four views, solid, all new", four(Shading::Solid, Shading::Solid), None, false),
            ("four views, the lit one moves", four(Shading::Wire, Shading::Lit), Some(1), true),
            ("four views, the top one moves", four(Shading::Wire, Shading::Lit), Some(0), true),
            ("four views, the selection changes", four(Shading::Solid, Shading::Lit), None, true),
        ];
        for (name, views, moving, keep) in cases {
            set(&mut r, views);
            time(&mut r, &world, name, frames, moving, keep)?;
        }
    }
    if r.errors.is_empty() { Ok(()) } else { Err(format!("{:?}", r.errors)) }
}

fn time(
    r: &mut GameRenderer,
    world: &World,
    name: &str,
    frames: usize,
    moving: Option<usize>,
    keep: bool,
) -> Result<(), String> {
    let mut ms = Vec::new();
    let mut drawn = 0;
    for i in 0..frames + 5 {
        let s = r.selection.as_mut().expect("made above");
        s.keep = keep && i > 0;
        if let Some(view) = moving {
            s.views.navigate(view, [0.002, 0.0], [0.001, 0.0, 0.0], true, 1.0, None, SIZE);
        }
        let start = Instant::now();
        r.render(world, &[], &[], SIZE.0, SIZE.1)?;
        if i >= 5 {
            ms.push(start.elapsed().as_secs_f64() * 1e3);
        }
        drawn = r.selection.as_ref().map_or(0, Selection::drawn);
    }
    ms.sort_by(f64::total_cmp);
    let at = |part: f64| ms[((ms.len() - 1) as f64 * part) as usize];
    println!("{name}: {:.1} ms median, {:.1} ms 95%, {drawn} drawn", at(0.5), at(0.95));
    Ok(())
}
