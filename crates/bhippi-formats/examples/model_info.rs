//! Prints what our readers make of a 3D file: meshes, skins, bones, clips.
//!   cargo run -p bhippi-formats --example model_info -- <file>

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let model = bhippi_formats::read(std::path::Path::new(&path)).expect("read");
    println!("{:?}", model.stats);
    for m in &model.meshes {
        let skin = m.skin.as_ref().map(|s| {
            format!(
                "skin: {} bones, skinned {}, {} weights",
                s.bones.len(),
                s.skinned,
                s.weights.len()
            )
        });
        println!("mesh {} ({} verts) {}", m.name, m.positions.len(), skin.unwrap_or_default());
    }
    for (i, b) in model.bones.iter().enumerate() {
        println!("bone {i} {} parent {:?} joint {}", b.name, b.parent, b.joint);
    }
    for c in &model.clips {
        println!("clip {} {:.3}s, {} tracks", c.name, c.duration, c.tracks.len());
        for t in &c.tracks {
            println!(
                "  bone {} keys {} times {:?}..{:?} r0 {:?} rN {:?}",
                t.bone,
                t.times.len(),
                t.times.first(),
                t.times.last(),
                t.rotation.first(),
                t.rotation.last()
            );
        }
    }
    for c in &model.clips {
        for t in c.tracks.iter().filter(|t| t.times.len() <= 6) {
            println!(
                "  bone {} keys {:?} rotations {:?} translations {:?}",
                t.bone, t.times, t.rotation, t.translation
            );
        }
    }
    // Per mesh: how far the first clip (at 40 %) moves it from rest.
    if let Some(clip) = model.clips.iter().find(|c| !c.tracks.is_empty()) {
        let worlds = bhippi_formats::pose::bone_worlds(&model, Some(clip), clip.duration * 0.4);
        for m in &model.meshes {
            if let Some((p, _)) = bhippi_formats::pose::skin_mesh(m, &worlds) {
                let top = |v: &[[f32; 3]]| v.iter().map(|q| q[1]).fold(f32::MIN, f32::max);
                println!(
                    "  {}: rest top {:.3}, posed top {:.3}",
                    m.name,
                    top(&m.positions),
                    top(&p)
                );
            }
        }
    }
    for w in &model.warnings {
        println!("warning: {w}");
    }
}
