//! What every plant has to be: readable, out of quads, within its budget, the
//! same again from the same seed.

use std::path::{Path, PathBuf};

use bhippi_plant::{FILE, Plant, beside, make, read_with, spec::Spec};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read(id: &str) -> Spec {
    let text = std::fs::read_to_string(folder().join(format!("plants/{id}{FILE}"))).expect(id);
    read_with(&text, &beside(&folder())).expect(id)
}

fn made(id: &str, far: bool) -> Plant {
    make(&read(id), far, &beside(&folder())).expect(id)
}

fn all() -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(folder().join("plants"))
        .expect("plants")
        .filter_map(|f| f.ok()?.file_name().to_str()?.strip_suffix(FILE).map(String::from))
        .collect();
    ids.sort();
    ids
}

#[test]
fn every_file_is_read_and_says_what_it_is() {
    let ids = all();
    assert!(ids.len() >= 60, "{} plants", ids.len());
    let categories = [
        "broadleaf",
        "conifers",
        "palms",
        "fruit",
        "bushes",
        "hedges",
        "climbing",
        "flowers",
        "mushrooms",
        "grasses",
        "cacti",
        "dead wood",
    ];
    let mut orders = std::collections::HashMap::new();
    for id in &ids {
        let s = read(id);
        assert!(categories.contains(&s.category.as_str()), "{id}: {}", s.category);
        assert!(s.about.len() > 20 && !s.name.is_empty(), "{id} says too little");
        assert!(!s.name.to_lowercase().contains("bhippi"), "{id}");
        assert!((0.0..=1.0).contains(&s.age), "{id}: age {}", s.age);
        if let Some(other) = orders.insert(s.order, id.clone()) {
            panic!("{id} and {other} have the same place in the list");
        }
        let bark = folder().join(format!("barks/{}.bark.json", s.bark));
        assert!(bark.is_file(), "{id}: no bark {}", s.bark);
        for leaf in [Some(&s.leaf), s.flower.as_ref()].into_iter().flatten() {
            let file = folder().join(format!("leaves/{}.leaf.json", leaf.kind));
            assert!(leaf.kind.is_empty() || file.is_file(), "{id}: no leaf {}", leaf.kind);
        }
    }
}

fn sound(id: &str, p: &Plant) {
    let mut faces = 0;
    for m in p.scene.nodes.iter().flat_map(|n| &n.meshes) {
        let n = m.positions.len();
        assert_eq!(m.normals.len(), n, "{id} {}", m.name);
        assert!(m.positions.iter().flatten().all(|x| x.is_finite()), "{id} {}", m.name);
        assert!(m.normals.iter().flatten().all(|x| x.is_finite()), "{id} {}", m.name);
        assert!(m.uvs.iter().flatten().all(|x| x.is_finite()), "{id} {}", m.name);
        assert!(m.indices.iter().all(|i| (*i as usize) < n), "{id} {}", m.name);
        // Two triangles for each quad, which share a side.
        assert_eq!(m.indices.len() % 6, 0, "{id} {}", m.name);
        for q in m.indices.chunks(6) {
            let shared = q[..3].iter().filter(|i| q[3..].contains(i)).count();
            assert_eq!(shared, 2, "{id} {}: {q:?} is no quad", m.name);
        }
        faces += m.indices.len() / 6;
    }
    assert_eq!(faces, p.quads, "{id}: something is no quad");
}

#[test]
fn small_ones_are_whole_and_within_their_budget() {
    for (id, most) in [("grass-tuft", 3000), ("cattail", 6000), ("stump", 14_000), ("fern", 30_000)]
    {
        let p = made(id, false);
        sound(id, &p);
        assert!(p.quads * 2 <= most, "{id}: {} triangles", p.quads * 2);
        let s = read(id);
        assert!(p.size[1] > s.height as f32 * 0.6, "{id} is {} m high", p.size[1]);
    }
}

#[test]
fn light_versions_are_light() {
    for (id, most) in [("oak", 8600), ("spruce", 8600), ("date-palm", 9000), ("cherry", 8600)] {
        let p = made(id, true);
        sound(id, &p);
        assert!(p.quads * 2 <= most, "{id}: {} triangles", p.quads * 2);
        // It keeps its crown.
        let green = p.parts[2] + p.parts[3];
        assert!(green * 3 > p.quads, "{id}: {green} of {} quads are green", p.quads);
    }
}

#[test]
fn a_card_is_two_crossed_pictures() {
    let s = read("birch");
    let p = bhippi_plant::card(&s, &beside(&folder())).expect("card");
    sound("birch.card", &p);
    assert_eq!(p.quads, 4);
    // As high and as wide as the plant itself.
    assert!((p.size[1] - s.height as f32).abs() < s.height as f32 * 0.15, "{:?}", p.size);
    let plant = p.scene.materials[0].plant.as_ref().expect("plant");
    assert_eq!((plant.seasons, plant.season), (5, 1));
}

#[test]
fn the_same_seed_gives_the_same_plant() {
    let glb = |seed: Option<u64>| {
        let mut s = read("grass-tuft");
        s.seed = seed.unwrap_or(s.seed);
        make(&s, false, &beside(&folder())).expect("made").glb().expect("written")
    };
    let first = glb(None);
    assert!(first == glb(None), "the same settings gave another file");
    assert!(first != glb(Some(77)), "another seed gave the same plant");
}

#[test]
fn a_wrong_word_is_an_error() {
    let text = std::fs::read_to_string(folder().join(format!("plants/oak{FILE}"))).expect("oak");
    let wrong = text.replacen("\"height\"", "\"hight\"", 1);
    assert!(read_with(&wrong, &beside(&folder())).is_err());
    let none = text.replacen("\"habit\": \"spread\"", "\"habit\": \"sprawl\"", 1);
    let s = read_with(&none, &beside(&folder())).expect("read");
    assert!(none == text || make(&s, true, &beside(&folder())).is_err());
}
