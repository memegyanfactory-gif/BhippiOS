//! Blend-shape weights of a file by ours and by ufbx, at the middle of each
//! clip. Debugging aid for the FBX reader's blend shapes.

fn main() {
    let path = std::env::args().nth(1).expect("an .fbx file");
    let bytes = std::fs::read(&path).expect("readable");
    let model = bhippi_formats::read(std::path::Path::new(&path)).expect("ours");
    let scene = ufbx::load_memory(&bytes, ufbx::LoadOpts::default()).expect("ufbx");
    for (i, c) in model.morph_channels.iter().enumerate() {
        println!("ours channel {i}: {} rest {}", c.name, c.weight);
    }
    for m in &model.meshes {
        for morph in &m.morphs {
            let shapes: Vec<String> = morph
                .shapes
                .iter()
                .map(|s| format!("at {} ({} offsets)", s.at, s.indices.len()))
                .collect();
            println!(
                "  mesh {} (skin {}) channel {}: {}",
                m.name,
                m.skin.is_some(),
                morph.channel,
                shapes.join(", ")
            );
        }
    }
    for ch in scene.blend_channels.iter() {
        let keys: Vec<String> = ch
            .keyframes
            .iter()
            .map(|k| format!("target {} ({} offsets)", k.target_weight, k.shape.num_offsets))
            .collect();
        println!(
            "ufbx channel {}: weight {} keys {}",
            ch.element.name.as_ref() as &str,
            ch.weight,
            keys.join(", ")
        );
    }
    for clip in &model.clips {
        let Some(t) = clip.weights.first().map(|w| w.times[w.times.len() / 2]) else {
            println!("clip {}: no weight tracks ({} bone tracks)", clip.name, clip.tracks.len());
            continue;
        };
        let w = bhippi_formats::pose::channel_weights(&model, Some(clip), t);
        println!("clip {} at {t}: ours {:?}", clip.name, w);
        if let Some(stack) = scene.anim_stacks.iter().find(|s| s.element.name == clip.name.as_str())
            && let Ok(eval) = ufbx::evaluate_scene(
                &scene,
                &stack.anim,
                stack.time_begin + f64::from(t),
                Default::default(),
            )
        {
            let theirs: Vec<String> = eval
                .blend_channels
                .iter()
                .map(|c| format!("{} {:.4}", c.element.name.as_ref() as &str, c.weight))
                .collect();
            println!("  ufbx {}", theirs.join(", "));
        }
        // Corners of one mesh (argument 2) by ufbx (converted like ours) and ours.
        let Some(target) = std::env::args().nth(2) else { continue };
        let opts = ufbx::LoadOpts {
            target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
            target_unit_meters: 1.0,
            space_conversion: ufbx::SpaceConversion::ModifyGeometry,
            ..Default::default()
        };
        let conv = ufbx::load_memory(&bytes, opts).expect("ufbx");
        let Some(stack) = conv.anim_stacks.iter().find(|s| s.element.name == clip.name.as_str())
        else {
            continue;
        };
        let skin = ufbx::EvaluateOpts { evaluate_skinning: true, ..Default::default() };
        let eval = ufbx::evaluate_scene(&conv, &stack.anim, stack.time_begin + f64::from(t), skin)
            .expect("eval");
        let Some(node) = eval.nodes.iter().find(|n| n.element.name == target.as_str()) else {
            continue;
        };
        let mesh = node.mesh.as_ref().expect("mesh");
        let want: Vec<[f32; 3]> = mesh
            .faces
            .iter()
            .filter(|f| f.num_indices >= 3)
            .flat_map(|f| f.index_begin..f.index_begin + f.num_indices)
            .map(|i| {
                let v = mesh.skinned_position.values
                    [mesh.skinned_position.indices[i as usize] as usize];
                let p = if mesh.skinned_is_local {
                    ufbx::transform_position(&node.geometry_to_world, v)
                } else {
                    v
                };
                [p.x as f32, p.y as f32, p.z as f32]
            })
            .collect();
        if let Some(sk) = mesh.skin_deformers.first() {
            let many = sk.vertices.iter().filter(|v| v.num_weights > 4).count();
            let most = sk.vertices.iter().map(|v| v.num_weights).max().unwrap_or(0);
            println!(
                "  {target}: {} skin vertices, {many} with more than 4 weights (most {most}), skinning {:?}",
                sk.vertices.len(),
                sk.skinning_method
            );
        }
        let worlds = bhippi_formats::pose::bone_worlds(&model, Some(clip), t);
        let zero = vec![0.0; w.len()];
        for (label, weights) in [("with blend", &w), ("without", &zero)] {
            let got: Vec<[f32; 3]> = model
                .meshes
                .iter()
                .filter(|m| m.name == target)
                .flat_map(|m| {
                    bhippi_formats::pose::pose_mesh(m, &worlds, weights)
                        .map_or(m.positions.clone(), |p| p.0)
                })
                .collect();
            let (worst, at) = got
                .iter()
                .zip(&want)
                .enumerate()
                .map(|(i, (a, b))| ((0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max), i))
                .fold((0.0f32, 0), |x, y| if y.0 > x.0 { y } else { x });
            let bad = got
                .iter()
                .zip(&want)
                .filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 1e-3))
                .count();
            println!(
                "  {target} {label}: {} vs {} corners, worst {worst:.5} at corner {at}, {bad} corners off; ours {:?} ufbx {:?}",
                got.len(),
                want.len(),
                got.get(at),
                want.get(at)
            );
        }
    }
}
