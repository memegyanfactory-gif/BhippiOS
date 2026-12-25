//! The library pack inside the program: `library/` of this crate. The test
//! `record_the_built_in_pack` measures the items and draws their pictures.

use crate::library::{Loaded, Pack};

/// The pack's id.
pub(crate) const ID: &str = "starter";

macro_rules! files {
    ($($name:literal),* $(,)?) => {
        const FILES: &[(&str, &[u8])] =
            &[$(($name, include_bytes!(concat!("../library/", $name)))),*];
    };
}
files![
    "student.character.json",
    "student.png",
    "runner.character.json",
    "runner.png",
    "office-worker.character.json",
    "office-worker.png",
    "builder.character.json",
    "builder.png",
    "grandmother.character.json",
    "grandmother.png",
    "grandfather.character.json",
    "grandfather.png",
    "barber.character.json",
    "barber.png",
    "dancer.character.json",
    "dancer.png",
    "teacher.character.json",
    "teacher.png",
    "boxer.character.json",
    "boxer.png",
    "punk.character.json",
    "punk.png",
    "guitarist.character.json",
    "guitarist.png",
    "redhead.character.json",
    "redhead.png",
    "fisherman.character.json",
    "fisherman.png",
    "swimmer.character.json",
    "swimmer.png",
    "shopkeeper.character.json",
    "shopkeeper.png",
    "base-human-female.model.txt",
    "base-human-female.base.txt",
    "base-human-female.png",
    "base-human-male.model.txt",
    "base-human-male.base.txt",
    "base-human-male.png",
    "glacier-ceramic.png",
    "verdigris-copper.png",
    "volcanic-brass.png",
    "rock-wall.png",
    "verdigris-copper.paint.txt",
    "glacier-ceramic.paint.txt",
    "volcanic-brass.paint.txt",
    "rock-wall-diff.jpg",
    "rock-wall-nor_gl.jpg",
    "rock-wall-rough.jpg",
    "rock-wall-ao.jpg",
    "rock-wall-disp.jpg",
    "avocado.glb",
    "avocado.png",
    "lantern.glb",
    "lantern.png",
    "chair.model.txt",
    "chair.paint.txt",
    "chair.png",
    "stool.model.txt",
    "stool.paint.txt",
    "stool.png",
    "table.model.txt",
    "table.paint.txt",
    "table.png",
    "shelf.model.txt",
    "shelf.paint.txt",
    "shelf.png",
    "crate.model.txt",
    "crate.paint.txt",
    "crate.png",
    "oil-drum.model.txt",
    "oil-drum.paint.txt",
    "oil-drum.png",
    "barrel.model.txt",
    "barrel.paint.txt",
    "barrel.png",
    "bench.model.txt",
    "bench.paint.txt",
    "bench.png",
    "lamp-post.model.txt",
    "lamp-post.paint.txt",
    "lamp-post.png",
    "pillar.model.txt",
    "pillar.paint.txt",
    "pillar.png",
    "well.model.txt",
    "well.paint.txt",
    "well.png",
    "vase.model.txt",
    "vase.paint.txt",
    "vase.png",
    "traffic-cone.model.txt",
    "traffic-cone.paint.txt",
    "traffic-cone.png",
    "anvil.model.txt",
    "anvil.paint.txt",
    "anvil.png",
    "boulder.model.txt",
    "boulder.paint.txt",
    "boulder.png",
    "sword.model.txt",
    "sword.paint.txt",
    "sword.png",
    "painted-metal.paint.txt",
    "painted-metal.png",
    "worn-steel.paint.txt",
    "worn-steel.png",
    "oiled-wood.paint.txt",
    "oiled-wood.png",
    "raw-wood.paint.txt",
    "raw-wood.png",
    "dusty-stone.paint.txt",
    "dusty-stone.png",
    "fired-clay.paint.txt",
    "fired-clay.png",
    "fabric.paint.txt",
    "fabric.png",
    "skin.paint.txt",
    "skin.png",
];

const MANIFEST: &str = include_str!("../library/pack.json");

pub(crate) fn pack() -> Loaded {
    // A test opens it: an empty pack never ships.
    let pack =
        serde_json::from_str(MANIFEST).unwrap_or_else(|_| Pack::empty("Bhippi starter props"));
    Loaded::built_in(ID, pack)
}

pub(crate) fn file(name: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|f| f.0 == name).map(|f| f.1)
}

pub(crate) fn sample_props() -> Loaded {
    let pack = serde_json::from_str(include_str!("../library/cc0.json"))
        .unwrap_or_else(|_| Pack::empty("Khronos sample props"));
    Loaded::built_in("cc0", pack)
}

pub(crate) fn surfaces() -> Loaded {
    let pack = serde_json::from_str(include_str!("../library/surfaces.json"))
        .unwrap_or_else(|_| Pack::empty("Surface studies"));
    Loaded::built_in("surfaces", pack)
}

/// The catalogue of Poly Haven's models: names, shelves and sizes only, made
/// by `tools/library/polyhaven.py`. A model is downloaded when it is added.
pub(crate) fn scans() -> Loaded {
    let pack = serde_json::from_str(include_str!("../library/polyhaven.json"))
        .unwrap_or_else(|_| Pack::empty("Poly Haven"));
    Loaded::built_in("polyhaven", pack)
}

/// Finished people, each a file of settings that `character_make` reads;
/// made by `tools/library/people.py`.
pub(crate) fn people() -> Loaded {
    let pack = serde_json::from_str(include_str!("../library/people.json"))
        .unwrap_or_else(|_| Pack::empty("People"));
    Loaded::built_in("people", pack)
}

/// Male and female bodies to start a character on, from MakeHuman (CC0).
pub(crate) fn humans() -> Loaded {
    let pack = serde_json::from_str(include_str!("../library/humans.json"))
        .unwrap_or_else(|_| Pack::empty("Base humans"));
    Loaded::built_in("humans", pack)
}
