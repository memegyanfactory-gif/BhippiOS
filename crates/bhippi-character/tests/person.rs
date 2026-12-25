//! A person as other programs read them back.

use bhippi_character::*;
use bhippi_formats::Model;

fn read(bytes: &[u8], name: &str) -> Model {
    let path = std::env::temp_dir().join(format!("bhippi-{name}-{}.glb", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let model = bhippi_formats::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    model
}

/// Bones, without the plain nodes that hold the pieces together.
fn joints(model: &Model) -> usize {
    model.bones.iter().filter(|b| b.joint).count()
}

fn quick() -> Settings {
    Settings { texture: 256, detail: 0.2, say: Some("Hello there".into()), ..Settings::default() }
}

#[test]
fn a_person_reads_back_in_named_pieces_with_bones_face_keys_and_clips() {
    let person = make(&quick()).unwrap();
    let model = read(&person.glb("ada").unwrap(), "person");
    assert!(model.warnings.is_empty(), "{:?}", model.warnings);
    let names: Vec<&str> = model.meshes.iter().map(|m| m.name.as_str()).collect();
    for piece in ["body", "eyes", "teeth", "tongue", "hair", "t-shirt", "trousers", "shoes"] {
        assert!(names.iter().any(|n| n.contains(piece)), "no {piece} in {names:?}");
    }
    let channels: Vec<&str> = model.morph_channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(face_keys().len(), 52);
    for key in face_keys() {
        assert!(channels.contains(&key), "no {key}");
    }
    let bones: Vec<&str> = model.bones.iter().map(|b| b.name.as_str()).collect();
    for bone in ["jaw", "head", "tongue00"] {
        assert!(bones.contains(&bone), "no {bone} in {bones:?}");
    }
    let clips: Vec<&str> = model.clips.iter().map(|c| c.name.as_str()).collect();
    for clip in ["idle", "walk", "run", "wave", "nod", "talk", "say"] {
        assert!(clips.contains(&clip), "no {clip} in {clips:?}");
    }
    // Every point is held in full.
    for mesh in &model.meshes {
        let skin = mesh.skin.as_ref().unwrap();
        assert!(skin.skinned, "{}", mesh.name);
        for w in &skin.weights {
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-3, "{} {w:?}", mesh.name);
        }
        assert!(mesh.positions.iter().flatten().all(|v| v.is_finite()), "{}", mesh.name);
    }
}

#[test]
fn a_piece_stands_alone_on_the_same_bones() {
    let person = make(&quick()).unwrap();
    let hair = person.parts.iter().find(|p| p.asset.name.contains("hair")).unwrap();
    let model = read(&person.piece(hair).unwrap(), "piece");
    assert_eq!(joints(&model), person.bones.len());
    assert!(model.clips.is_empty());
}

#[test]
fn a_still_figure_has_no_bones() {
    let person = make(&Settings { rig: false, say: None, ..quick() }).unwrap();
    let model = read(&person.glb("still").unwrap(), "still");
    assert!(joints(&model) == 0 && model.clips.is_empty());
}

#[test]
fn the_same_settings_make_the_same_person() {
    let once = || make(&quick()).unwrap().glb("ada").unwrap();
    assert!(once() == once());
}

#[test]
fn a_wrong_setting_names_what_is_known() {
    let wrong = |s: Settings| s.check().unwrap_err();
    let w = wrong(Settings { hair: "bobb".into(), ..Settings::default() });
    assert_eq!(w.setting, "hair");
    assert!(w.known.iter().any(|k| k == "bob"));
    assert_eq!(wrong(Settings { age: 12.0, ..Settings::default() }).setting, "age");
    let shapes = [("nose-of-nobody".to_string(), 0.5)].into();
    assert!(!wrong(Settings { shapes, ..Settings::default() }).known.is_empty());
    assert_eq!(
        wrong(Settings { clothes: vec!["cape".into()], ..Settings::default() }).setting,
        "clothes"
    );
}
