//! Prints a bone's world position over a clip, ours beside ufbx's.
//!   cargo run -p bhippi-formats --example anim_debug -- <file.fbx> <bone>

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("file");
    let bone_name = args.next().expect("bone");
    let model = bhippi_formats::read(std::path::Path::new(&path)).expect("ours");
    let opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };
    let scene = ufbx::load_file(&path, opts).expect("ufbx");
    let rest = bhippi_formats::pose::bone_worlds(&model, None, 0.0);
    for mesh in &model.meshes {
        if let (Some(skin), Some((posed, _))) =
            (&mesh.skin, bhippi_formats::pose::skin_mesh(mesh, &rest))
        {
            let d = posed
                .iter()
                .zip(&mesh.positions)
                .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max))
                .fold(0.0f32, f32::max);
            println!(
                "{}: {} skin bones, rest pose differs from the static mesh by {d:.4}",
                mesh.name,
                skin.bones.len()
            );
            println!(
                "  static[0] {:?} skinned[0] {:?} bind[0] {:?}",
                mesh.positions[0], posed[0], skin.bind_positions[0]
            );
        }
    }
    let bone = model.bones.iter().position(|b| b.name == bone_name).expect("bone");
    for clip in &model.clips {
        let Some(stack) = scene.anim_stacks.iter().find(|s| s.element.name == clip.name.as_str())
        else {
            continue;
        };
        println!(
            "{}: ours {:.3}s, ufbx {:.3}..{:.3}",
            clip.name, clip.duration, stack.time_begin, stack.time_end
        );
        // One skinned vertex at a third of the clip, ours and ufbx's.
        let local = clip.duration / 3.0;
        let w = bhippi_formats::pose::bone_worlds(&model, Some(clip), local);
        let eopts = ufbx::EvaluateOpts { evaluate_skinning: true, ..Default::default() };
        let eval =
            ufbx::evaluate_scene(&scene, &stack.anim, stack.time_begin + f64::from(local), eopts)
                .expect("eval");
        for mesh in model.meshes.iter().filter(|m| m.skin.is_some()) {
            let skin = mesh.skin.as_ref().unwrap();
            let ours = bhippi_formats::pose::skin_mesh(mesh, &w).unwrap().0[0];
            let raw = skin.bind_positions[0];
            for node in eval.nodes.iter() {
                let Some(um) = node.mesh.as_ref() else { continue };
                if um.skin_deformers.is_empty() {
                    continue;
                }
                let scale = 0.01;
                let Some(cp) = um.vertices.iter().position(|v| {
                    (v.x as f32 - raw[0] * scale).abs() < 1e-5
                        && (v.y as f32 - raw[1] * scale).abs() < 1e-5
                        && (v.z as f32 - raw[2] * scale).abs() < 1e-5
                }) else {
                    println!("  no ufbx vertex at {raw:?}");
                    continue;
                };
                for (ci, cluster) in um.skin_deformers[0].clusters.iter().enumerate().take(3) {
                    let g = &cluster.geometry_to_bone;
                    println!(
                        "  ufbx cluster {ci} ({}) geometry_to_bone rows: [{:.3} {:.3} {:.3} {:.4}] [{:.3} {:.3} {:.3} {:.4}] [{:.3} {:.3} {:.3} {:.4}]",
                        cluster.bone_node.as_ref().map_or("?", |n| n.element.name.as_ref()),
                        g.m00,
                        g.m01,
                        g.m02,
                        g.m03,
                        g.m10,
                        g.m11,
                        g.m12,
                        g.m13,
                        g.m20,
                        g.m21,
                        g.m22,
                        g.m23
                    );
                    let ib = skin.inverse_bind[ci];
                    println!(
                        "  ours  cluster {ci} ({}) inverse bind rows: [{:.3} {:.3} {:.3} {:.4}] [{:.3} {:.3} {:.3} {:.4}] [{:.3} {:.3} {:.3} {:.4}]",
                        model.bones[skin.bones[ci]].name,
                        ib[0][0],
                        ib[1][0],
                        ib[2][0],
                        ib[3][0],
                        ib[0][1],
                        ib[1][1],
                        ib[2][1],
                        ib[3][1],
                        ib[0][2],
                        ib[1][2],
                        ib[2][2],
                        ib[3][2]
                    );
                    if let Some(bn) = cluster.bone_node.as_ref() {
                        let m = &bn.node_to_world;
                        let o = w[skin.bones[ci]];
                        println!(
                            "    bone world ufbx x-axis [{:.3} {:.3} {:.3}] ours [{:.3} {:.3} {:.3}]",
                            m.m00, m.m10, m.m20, o[0][0], o[0][1], o[0][2]
                        );
                    }
                }
                let v = um.skinned_position.values[cp];
                let v = if um.skinned_is_local {
                    ufbx::transform_position(&node.geometry_to_world, v)
                } else {
                    v
                };
                println!(
                    "  vertex: ours {ours:?} ufbx [{:.5} {:.5} {:.5}] (local {})",
                    v.x, v.y, v.z, um.skinned_is_local
                );
            }
        }
        for k in 0..=4 {
            let local = clip.duration * k as f32 / 4.0;
            let w = bhippi_formats::pose::bone_worlds(&model, Some(clip), local);
            let eval = ufbx::evaluate_scene(
                &scene,
                &stack.anim,
                stack.time_begin + f64::from(local),
                Default::default(),
            )
            .expect("eval");
            let n = eval.nodes.iter().find(|n| n.element.name == bone_name.as_str()).expect("node");
            let m = &n.node_to_world;
            println!(
                "  t={local:.3} ours [{:.3} {:.3} {:.3}] ufbx [{:.3} {:.3} {:.3}]",
                w[bone][3][0], w[bone][3][1], w[bone][3][2], m.m03, m.m13, m.m23
            );
        }
    }
}
