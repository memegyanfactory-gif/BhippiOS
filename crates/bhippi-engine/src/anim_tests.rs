use super::*;
use crate::render::{Camera, GameRenderer, Light, LightKind, Primitive, Selection};
use crate::world::Name;
use serde_json::json;

/// A post two metres high with a bone at its foot and one in its middle,
/// beside a blend shape. Clips: "bend" turns the upper half a quarter
/// round Z in a second, "rise" lifts all of it two metres.
fn post(dir: &Path) -> String {
    post_of(dir, 9, 8)
}

/// The post with `rings` rings of `sides` points.
fn post_of(dir: &Path, rings: usize, sides: usize) -> String {
    let count = rings * sides;
    std::fs::create_dir_all(dir.join("assets/models")).unwrap();
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors) = (Vec::new(), Vec::new());
    let mut add = |floats: &[f32], parts: usize| {
        let kind = ["", "SCALAR", "", "VEC3", "VEC4"].get(parts).copied().unwrap_or("MAT4");
        views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": floats.len() * 4 }));
        let min = floats.iter().copied().fold(f32::MAX, f32::min);
        let max = floats.iter().copied().fold(f32::MIN, f32::max);
        let mut a = json!({ "bufferView": views.len() - 1, "componentType": 5126,
            "count": floats.len() / parts, "type": kind });
        if parts == 1 {
            (a["min"], a["max"]) = (json!([min]), json!([max]));
        }
        if parts == 3 {
            let ends = |f: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..3)
                    .map(|k| floats.iter().skip(k).step_by(3).copied().reduce(f).unwrap())
                    .collect()
            };
            (a["min"], a["max"]) = (json!(ends(f32::min)), json!(ends(f32::max)));
        }
        accessors.push(a);
        bin.extend(floats.iter().flat_map(|f| f.to_le_bytes()));
        accessors.len() - 1
    };
    // Rings of points all the way up: the shade is round, so a wrong
    // normal shows too.
    let (mut at, mut normals, mut weights, mut wide) = (vec![], vec![], vec![], vec![]);
    for ring in 0..rings {
        let y = ring as f32 * 2.0 / (rings - 1) as f32;
        let up = ((y - 0.5) / 1.0).clamp(0.0, 1.0);
        for side in 0..sides {
            let (s, c) = (side as f32 * std::f32::consts::TAU / sides as f32).sin_cos();
            at.extend([c * 0.2, y, s * 0.2]);
            normals.extend([c, 0.0, s]);
            weights.extend([1.0 - up, up, 0.0, 0.0]);
            wide.extend([c * 0.2, 0.0, s * 0.2]);
        }
    }
    let quarter = std::f32::consts::FRAC_1_SQRT_2;
    let one = [1.0f32, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
    let mut down = one;
    down[13] = -1.0;
    let (p, n, w, m) = (add(&at, 3), add(&normals, 3), add(&weights, 4), add(&wide, 3));
    let binds = add(&[one, down].concat(), 16);
    let times = add(&[0.0, 1.0], 1);
    let turns = add(&[0., 0., 0., 1., 0., 0., quarter, quarter], 4);
    let rises = add(&[0., 0., 0., 0., 2., 0.], 3);
    let mut bytes = |data: Vec<u8>, kind: &str, ty: u32, count: usize| {
        views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": data.len() }));
        accessors.push(json!({ "bufferView": views.len() - 1, "componentType": ty,
            "count": count, "type": kind }));
        bin.extend(data);
        accessors.len() - 1
    };
    let joints = bytes([0u8, 1, 0, 0].repeat(count), "VEC4", 5121, count);
    let mut faces: Vec<u16> = Vec::new();
    let round = sides as u16;
    for ring in 0..rings as u16 - 1 {
        for side in 0..round {
            let (a, b) = (ring * round + side, ring * round + (side + 1) % round);
            faces.extend([a, a + round, b, b, a + round, b + round]);
        }
    }
    let corners = faces.len();
    let faces = faces.iter().flat_map(|i| i.to_le_bytes()).collect();
    let index = bytes(faces, "SCALAR", 5123, corners);
    let channel = |node: u32, path: &str, out: usize, name: &str| {
        json!({ "name": name, "samplers": [{ "input": times, "output": out }],
            "channels": [{ "sampler": 0, "target": { "node": node, "path": path } }] })
    };
    let gltf = json!({
        "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0, 1] }],
        "nodes": [
            { "name": "body", "mesh": 0, "skin": 0 },
            { "name": "hips", "children": [2] },
            { "name": "chest", "translation": [0.0, 1.0, 0.0] }
        ],
        "meshes": [{ "weights": [0.0], "extras": { "targetNames": ["wide"] }, "primitives": [{
            "attributes": { "POSITION": p, "NORMAL": n, "WEIGHTS_0": w, "JOINTS_0": joints },
            "indices": index, "targets": [{ "POSITION": m }] }] }],
        "skins": [{ "joints": [1, 2], "inverseBindMatrices": binds }],
        "animations": [channel(2, "rotation", turns, "bend"), channel(1, "translation", rises, "rise")],
        "buffers": [{ "uri": "post.bin", "byteLength": bin.len() }],
        "bufferViews": views, "accessors": accessors
    });
    std::fs::write(dir.join("assets/models/post.bin"), bin).unwrap();
    std::fs::write(dir.join("assets/models/post.gltf"), gltf.to_string()).unwrap();
    "assets/models/post.gltf".into()
}

struct Stage {
    dir: PathBuf,
    world: World,
    rigs: Rigs,
    post: Entity,
}

impl Stage {
    fn new(tag: &str, a: Animation) -> Self {
        let dir = std::env::temp_dir().join(format!("bhippi-anim-{tag}-{}", std::process::id()));
        let model = post(&dir);
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Name("post".into()));
        world.insert(e, Transform::default());
        world.insert(e, MeshRenderer { model: Some(model), primitive: None, ..Default::default() });
        world.insert(e, a);
        Self { rigs: Rigs::new(&dir), dir, world, post: e }
    }

    fn run(&mut self, steps: usize) {
        (0..steps).for_each(|_| animate(&mut self.world, &mut self.rigs, 1.0 / 60.0));
    }

    fn set(&mut self, change: impl Fn(&mut Animation)) {
        change(self.world.get_mut::<Animation>(self.post).unwrap());
    }

    fn now(&self) -> &Animation {
        self.world.get::<Animation>(self.post).unwrap()
    }

    /// Where the post's top centre stands.
    fn top(&mut self) -> [f32; 3] {
        let file = model_of(&self.world, self.post).unwrap().to_string();
        let rig = self.rigs.get(&file).unwrap();
        let chest = rig.bones.iter().position(|b| b.name == "chest").unwrap();
        math::point(&pose(&rig, Some(self.now())).bones[chest], [0.0, 1.0, 0.0])
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn plays(clip: &str) -> Animation {
    Animation { clip: clip.into(), ..Default::default() }
}

fn close(a: [f32; 3], b: [f32; 3], by: f32) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= by)
}

#[test]
fn clips_play_loop_end_and_run_backwards() {
    let mut s = Stage::new("clips", plays("bend"));
    assert!(close(s.top(), [0.0, 2.0, 0.0], 1e-4), "the first pose before a step");
    s.run(30);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert!(close(s.top(), [-half, 1.0 + half, 0.0], 1e-3), "{:?}", s.top());
    s.run(60);
    assert!((s.now().time - 0.5).abs() < 1e-3, "it starts again: {}", s.now().time);
    s.set(|a| a.looping = false);
    s.run(60);
    assert!(s.now().finished && close(s.top(), [-1.0, 1.0, 0.0], 1e-4), "it stays at the end");
    s.set(|a| a.speed = -2.0);
    s.run(15);
    assert!(!s.now().finished && (s.now().time - 0.5).abs() < 1e-3);
    s.set(|a| a.playing = false);
    let still = s.now().clone();
    s.run(10);
    assert_eq!(*s.now(), still);
}

/// A new clip takes over without a jump, also in the middle of another
/// change, and the same steps give the same world.
#[test]
fn clips_cross_fade_without_a_jump() {
    let run = |tag: &str| {
        let mut s = Stage::new(tag, Animation { fade: 0.5, looping: false, ..plays("bend") });
        s.run(55);
        let mut last = s.top();
        let mut seen = vec![last];
        for (clip, steps) in [("rise", 12), ("bend", 12), ("", 60)] {
            s.set(|a| a.clip = clip.into());
            for _ in 0..steps {
                s.run(1);
                let top = s.top();
                let moved = math::dot(math::sub(top, last), math::sub(top, last)).sqrt();
                assert!(moved < 0.12, "{clip}: {moved} m in one step");
                last = top;
                seen.push(top);
            }
        }
        assert!(close(last, [0.0, 2.0, 0.0], 1e-4), "back at rest: {last:?}");
        assert!(s.now().fading.from.is_empty());
        let hash = crate::sim::state_hash(&s.world, &crate::registry()).unwrap();
        (seen, hash)
    };
    assert_eq!(run("fade-a"), run("fade-b"));
}

#[test]
fn a_held_thing_follows_its_bone() {
    let mut s = Stage::new("socket", plays("bend"));
    let hand = s.world.spawn();
    s.world.insert(hand, Socket { bone: "chest".into() });
    s.world.set_parent(hand, Some(s.post), None).unwrap();
    let lamp = s.world.spawn();
    s.world.insert(lamp, Transform { translation: [0.0, 1.0, 0.0], ..Default::default() });
    s.world.set_parent(lamp, Some(hand), None).unwrap();
    s.world.insert(s.post, Transform { translation: [5.0, 0.0, 0.0], ..Default::default() });
    follow(&mut s.world, &mut s.rigs);
    let at = |s: &Stage| math::point(&s.world.world_matrix(lamp), [0.0; 3]);
    assert!(close(at(&s), [5.0, 2.0, 0.0], 1e-4), "{:?}", at(&s));
    s.set(|a| a.looping = false);
    s.run(61);
    assert!(close(at(&s), [4.0, 1.0, 0.0], 1e-3), "{:?}", at(&s));
}

#[test]
fn wrong_names_are_told_once_and_by_the_validator() {
    let mut s = Stage::new("names", plays("bend"));
    s.run(5);
    s.set(|a| a.clip = "bned".into());
    s.set(|a| {
        a.shapes.insert("wid".into(), 1.0);
    });
    s.run(10);
    assert!(s.now().time > 0.2, "the clip before it goes on");
    assert_eq!(s.rigs.errors.len(), 2, "{:?}", s.rigs.errors);
    assert!(s.rigs.errors[0].contains("Did you mean \"bend\""), "{:?}", s.rigs.errors);
    let hand = s.world.spawn();
    s.world.insert(hand, Socket { bone: "chset".into() });
    s.world.set_parent(hand, Some(s.post), None).unwrap();
    let loose = s.world.spawn();
    s.world.insert(loose, plays("bend"));
    s.world.insert(s.post, Parts { moved: [("chset".into(), Transform::default())].into() });
    let found = check(&s.world, &mut s.rigs, "scenes/main.scene.json");
    let codes: Vec<_> = found.iter().map(|e| e.code.as_str()).collect();
    for code in ["unknown_clip", "unknown_shape", "unknown_bone", "unknown_part", "no_model"] {
        assert!(codes.contains(&code), "{code}: {codes:?}");
    }
    assert!(found[0].location.starts_with("scenes/main.scene.json: post/animation"));
}

/// The inspector offers the model's own clips and bones.
#[test]
fn the_inspector_offers_what_the_model_has() {
    let mut s = Stage::new("offer", plays("bend"));
    let hand = s.world.spawn();
    s.world.insert(hand, Socket { bone: "chest".into() });
    s.world.set_parent(hand, Some(s.post), None).unwrap();
    let mut offered = |e: Entity, path: &str| {
        let id = s.world.stable_id(e).unwrap();
        let mut d = crate::inspect::details(&s.world, &crate::registry(), &s.dir, id).unwrap();
        offer(&s.world, &mut s.rigs, &mut d);
        let field = d.parts.into_iter().flat_map(|p| p.fields).find(|f| f.path == path).unwrap();
        match field.kind {
            FieldKind::Choice { options } => options,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(offered(s.post, "/clip"), ["", "bend", "rise"]);
    assert!(offered(hand, "/bone").contains(&"chest".to_string()));
}

/// How many pixels two pictures do not share.
fn pixels_off(a: &[u8], b: &[u8]) -> usize {
    let far = |(x, y): (&[u8; 4], &[u8; 4])| (0..3).any(|k| x[k].abs_diff(y[k]) > 6);
    a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).filter(|p| far(*p)).count()
}

/// G5-D5: the picture of a model bent on the graphics card is the picture
/// of the same model bent by the viewer's own code and saved as it stands,
/// with its shadow, its outline and its blend shape.
#[test]
fn the_card_bends_a_mesh_as_the_viewer_does() {
    let mut a = plays("bend");
    (a.time, a.playing) = (0.8, false);
    a.shapes.insert("wide".into(), 0.5);
    let mut s = Stage::new("card", a);
    let Ok(mut r) = GameRenderer::new(&s.dir) else {
        eprintln!("no graphics adapter: skipped");
        return;
    };
    // The same pose as a still model.
    let model = bhippi_formats::read(&s.dir.join("assets/models/post.gltf")).unwrap();
    let bend = model.clips.iter().find(|c| c.name == "bend");
    let worlds = posing::bone_worlds(&model, bend, 0.8);
    let (at, normals) = posing::pose_mesh(&model.meshes[0], &worlds, &[0.5]).unwrap();
    let mut obj = String::new();
    for p in &at {
        obj += &format!("v {} {} {}\n", p[0], p[1], p[2]);
    }
    for n in &normals {
        obj += &format!("vn {} {} {}\n", n[0], n[1], n[2]);
    }
    for f in model.meshes[0].indices.as_chunks::<3>().0 {
        let [a, b, c] = f.map(|i| i + 1);
        obj += &format!("f {a}//{a} {b}//{b} {c}//{c}\n");
    }
    std::fs::write(s.dir.join("still.obj"), obj).unwrap();

    let add = |w: &mut World, t: Transform| {
        let e = w.spawn();
        w.insert(e, t);
        e
    };
    let eye = add(&mut s.world, Transform { translation: [0.0, 1.2, 4.0], ..Default::default() });
    s.world.insert(eye, Camera::default());
    let turn = [-0.46, 0.2, 0.1, 0.86];
    let sun = add(&mut s.world, Transform { rotation: turn, ..Default::default() });
    let light = Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() };
    s.world.insert(sun, light);
    let floor = add(&mut s.world, Transform { scale: [20.0, 1.0, 20.0], ..Default::default() });
    s.world.insert(floor, MeshRenderer { primitive: Some(Primitive::Plane), ..Default::default() });

    let shot = |r: &mut GameRenderer, w: &World| {
        let mut chosen = Selection::default();
        chosen.restore(w.stable_id(s.post).unwrap());
        r.selection = Some(chosen);
        r.render(w, &[], &[], 480, 360).unwrap().bgra
    };
    let bent = shot(&mut r, &s.world);
    let mut w = std::mem::take(&mut s.world);
    let rest = {
        w.get_mut::<Animation>(s.post).unwrap().clip = String::new();
        w.get_mut::<Animation>(s.post).unwrap().shapes.clear();
        shot(&mut r, &w)
    };
    w.remove::<Animation>(s.post);
    let unmoved = shot(&mut r, &w);
    w.get_mut::<MeshRenderer>(s.post).unwrap().model = Some("still.obj".into());
    let still = shot(&mut r, &w);
    assert_eq!(r.errors, Vec::<String>::new());
    let off = pixels_off;
    let (same, rests, moved) = (off(&bent, &still), off(&rest, &unmoved), off(&bent, &rest));
    eprintln!("pixels off: {same} bent, {rests} at rest, {moved} between the two poses");
    assert!(moved > 2_000, "it moves: {moved}");
    assert!(same < 40, "{same} of {moved} pixels differ from the viewer's pose");
    assert!(rests < 40, "{rests} pixels differ at rest");
}

/// A glTF file without its materials, so only its shape is compared.
fn bare(from: &Path, to: &Path) {
    let strip = |text: &[u8]| {
        let mut v: serde_json::Value = serde_json::from_slice(text).unwrap();
        v.as_object_mut().unwrap().remove("materials");
        for mesh in v["meshes"].as_array_mut().unwrap() {
            for p in mesh["primitives"].as_array_mut().unwrap() {
                p.as_object_mut().unwrap().remove("material");
            }
        }
        v.to_string().into_bytes()
    };
    let file = std::fs::read(from).unwrap();
    if !file.starts_with(b"glTF") {
        return std::fs::write(to, strip(&file)).unwrap();
    }
    let long = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
    let mut text = strip(&file[20..20 + long]);
    text.resize(text.len().next_multiple_of(4), b' ');
    let rest = &file[20 + long..];
    let mut out = file[..8].to_vec();
    out.extend(((20 + text.len() + rest.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(&file[16..20]);
    out.extend(text);
    out.extend(rest);
    std::fs::write(to, out).unwrap();
}

/// Where the shader puts a mesh's vertices: its blend shapes, then the
/// same bone matrices the renderer uploads.
fn as_drawn(mesh: &bhippi_formats::Mesh, pose: &Pose) -> Vec<[f32; 3]> {
    let shaped = posing::morph_mesh(mesh, &pose.shapes).map(|(at, _)| at);
    let Some(skin) = &mesh.skin else { return shaped.unwrap_or_else(|| mesh.positions.clone()) };
    let palette: Vec<M4> = skin
        .bones
        .iter()
        .zip(&skin.inverse_bind)
        .map(|(&b, bind)| math::mul(&pose.bones[b], bind))
        .collect();
    let from = shaped.as_ref().unwrap_or(&skin.bind_positions);
    from.iter()
        .zip(skin.joints.iter().zip(&skin.weights))
        .map(|(p, (joints, weights))| {
            let total: f32 = weights.iter().sum();
            let mut at = [0.0; 3];
            for (j, w) in joints.iter().zip(weights) {
                let q = math::point(&palette[*j as usize], *p);
                (0..3).for_each(|k| at[k] += q[k] * w / total);
            }
            at
        })
        .collect()
}

/// G5-D5: every sample with bones or blend shapes stands as the viewer
/// shows it, to half a millimetre and in the picture. Set
/// BHIPPI_GLTF_CORPUS to a folder with the Khronos samples.
#[test]
fn khronos_samples_stand_as_in_the_viewer() {
    let Some(corpus) = std::env::var_os("BHIPPI_GLTF_CORPUS") else {
        eprintln!("BHIPPI_GLTF_CORPUS not set: skipped");
        return;
    };
    let dir = std::env::temp_dir().join(format!("bhippi-anim-khronos-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut folders = vec![PathBuf::from(corpus)];
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
            match e.extension().and_then(|x| x.to_str()) {
                None if e.is_dir() => folders.push(e),
                Some("glb") => files.push(e),
                // Only whole files: one with a .bin beside it is there as .glb too.
                Some("gltf") if e.parent().is_some_and(|p| !p.ends_with("glTF")) => files.push(e),
                _ => {}
            }
        }
    }
    files.sort();
    let mut renderer = GameRenderer::new(&dir).ok();
    let mut seen = 0;
    for (n, file) in files.iter().enumerate() {
        let Ok(mut model) = bhippi_formats::read(file) else { continue };
        // A file without normals: the viewer smooths each pose anew, a game
        // bends those of the rest pose. The picture compares shape, so both
        // get the same ones.
        for m in &mut model.meshes {
            if let Some(skin) = m.skin.as_mut().filter(|s| s.bind_normals.is_empty()) {
                skin.bind_normals =
                    bhippi_formats::smooth_normals(&skin.bind_positions, &m.indices);
            }
        }
        let moves = |m: &bhippi_formats::Mesh| m.skin.is_some() || !m.morphs.is_empty();
        let Some(clip) = model.clips.first().filter(|_| model.meshes.iter().any(moves)) else {
            continue;
        };
        seen += 1;
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        let time = clip.duration * 0.37;
        let rig = Rig::of(&model);
        let a = Animation { time, playing: false, ..plays(&clip.name) };
        let ours = pose(&rig, Some(&a));
        let worlds = posing::bone_worlds(&model, Some(clip), time);
        let weights = posing::channel_weights(&model, Some(clip), time);
        let (mut obj, mut first, mut worst) = (String::new(), 1, 0.0f32);
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for m in &model.meshes {
            let (at, normals) = posing::pose_mesh(m, &worlds, &weights)
                .unwrap_or_else(|| (m.positions.clone(), m.normals.clone()));
            for (p, q) in at.iter().zip(as_drawn(m, &ours)) {
                let d = math::sub(*p, q);
                worst = worst.max(math::dot(d, d).sqrt());
                (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k])));
                obj += &format!("v {} {} {}\n", p[0], p[1], p[2]);
            }
            normals.iter().for_each(|n| obj += &format!("vn {} {} {}\n", n[0], n[1], n[2]));
            for f in m.indices.as_chunks::<3>().0 {
                let [a, b, c] = f.map(|i| i + first);
                obj += &format!("f {a}//{a} {b}//{b} {c}//{c}\n");
            }
            first += at.len() as u32;
        }
        assert!(worst < 0.0005, "{name}: {} mm off", worst * 1000.0);
        let Some(r) = &mut renderer else { continue };
        let (moving, still) = (format!("{n}-{name}"), format!("{n}.obj"));
        bare(file, &dir.join(&moving));
        std::fs::write(dir.join(&still), obj).unwrap();
        let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max);
        let mut w = World::new();
        let eye = w.spawn();
        w.insert(eye, Transform { translation: [0.0, 0.0, 2.2], ..Default::default() });
        w.insert(eye, Camera::default());
        let sun = w.spawn();
        w.insert(sun, Transform { rotation: [-0.46, 0.2, 0.1, 0.86], ..Default::default() });
        let light = Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() };
        w.insert(sun, light);
        let e = w.spawn();
        let middle = std::array::from_fn(|k| -(lo[k] + hi[k]) / size);
        let t = Transform { translation: middle, scale: [2.0 / size; 3], ..Default::default() };
        w.insert(e, t);
        let shot = |r: &mut GameRenderer, w: &World| r.render(w, &[], &[], 800, 800).unwrap().bgra;
        let empty = shot(r, &w);
        let mesh =
            |f: String| MeshRenderer { model: Some(f), primitive: None, ..Default::default() };
        w.insert(e, mesh(moving));
        w.insert(e, a);
        let bent = shot(r, &w);
        w.remove::<Animation>(e);
        w.insert(e, mesh(still));
        let viewer = shot(r, &w);
        let (off, covers) = (pixels_off(&bent, &viewer), pixels_off(&viewer, &empty));
        eprintln!("{name}: {:.4} mm, {off} of {covers} pixels off", worst * 1000.0);
        assert!(covers > 5_000, "{name} is seen: {covers}");
        assert!(off * 500 < covers, "{name}: {off} of {covers} pixels differ");
        assert_eq!(r.errors, Vec::<String>::new());
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(seen > 0, "no moving model in the folder");
}

/// G5-D5: fifty characters of 10,000 triangles, each in its own pose.
/// Run with --ignored --nocapture, with the PC otherwise idle.
#[test]
#[ignore = "a measurement"]
fn fifty_characters_hold_the_frame_cap() {
    let mut s = Stage::new("fifty", Animation::default());
    let file = post_of(&s.dir, 101, 50);
    let model = bhippi_formats::read(&s.dir.join(&file)).unwrap();
    assert_eq!(model.meshes[0].indices.len() / 3, 10_000);
    s.world.despawn(s.post);
    for i in 0..50 {
        let e = s.world.spawn();
        let at = [(i % 10) as f32 * 2.0 - 9.0, 0.0, (i / 10) as f32 * -2.0];
        s.world.insert(e, Transform { translation: at, ..Default::default() });
        s.world.insert(
            e,
            MeshRenderer { model: Some(file.clone()), primitive: None, ..Default::default() },
        );
        s.world.insert(e, Animation { time: i as f32 * 0.02, ..plays("bend") });
    }
    let eye = s.world.spawn();
    s.world.insert(eye, Transform { translation: [0.0, 3.0, 12.0], ..Default::default() });
    s.world.insert(eye, Camera::default());
    let sun = s.world.spawn();
    s.world.insert(sun, Transform { rotation: [-0.46, 0.2, 0.1, 0.86], ..Default::default() });
    let light = Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() };
    s.world.insert(sun, light);
    let mut r = GameRenderer::new(&s.dir).unwrap();
    let mut took: Vec<(f32, f32)> = Vec::new();
    for _ in 0..120 {
        let start = std::time::Instant::now();
        animate(&mut s.world, &mut s.rigs, 1.0 / 60.0);
        let moved = start.elapsed().as_secs_f32() * 1000.0;
        r.render(&s.world, &[], &[], 1920, 1080).unwrap();
        took.push((start.elapsed().as_secs_f32() * 1000.0, moved));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    took.drain(..20);
    took.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (middle, slow) = (took[took.len() / 2], took[took.len() * 95 / 100]);
    eprintln!("frame {:.2} ms (animation {:.2}), slowest 5% {:.2} ms", middle.0, middle.1, slow.0);
    assert_eq!(r.errors, Vec::<String>::new());
    assert!(slow.0 < 1000.0 / 60.0, "over the 60 Hz cap");
}

/// A part moved by hand goes on top of the clip, and what it holds with it.
#[test]
fn a_moved_part_takes_what_it_holds_along() {
    let mut s = Stage::new("parts", plays("bend"));
    let hand = s.world.spawn();
    s.world.insert(hand, Socket { bone: "chest".into() });
    s.world.set_parent(hand, Some(s.post), None).unwrap();
    let mut at = |chest: Option<[f32; 3]>| {
        if let Some(translation) = chest {
            let t = Transform { translation, ..Default::default() };
            s.world.insert(s.post, Parts { moved: [("chest".into(), t)].into() });
        }
        follow(&mut s.world, &mut s.rigs);
        math::point(&s.world.world_matrix(hand), [0.0; 3])
    };
    let rest = at(None);
    let moved = at(Some([0.0, 0.25, 0.5]));
    assert!(close(moved, [rest[0], rest[1] + 0.25, rest[2] + 0.5], 1e-4), "{rest:?} {moved:?}");
}
