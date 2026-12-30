//! The library's buildings, roads, street things, stones, furniture and plants
//! (engine plan G3.50 to G3.53; UI fixes U63). As with the vehicles, the
//! program holds what they are made from and a small picture of each; the
//! model is made when one is added. The lists lie in `library/`.

use crate::library::{Loaded, Pack};
use crate::packed::{BUILDINGS, PLANTS};

/// The packs by their ids, each with its list.
const LISTS: [(&str, &str, &str); 5] = [
    ("buildings", "Buildings", include_str!("../library/buildings.json")),
    ("street", "Roads and street", include_str!("../library/street.json")),
    ("stones", "Stones and ground", include_str!("../library/stones.json")),
    ("furniture", "Furniture", include_str!("../library/furniture.json")),
    ("plants", "Trees and bushes", include_str!("../library/plants.json")),
];

/// Simple props of earlier versions, and what has taken their place: who
/// still asks by the old name gets the new one.
const NOW: [(&str, &str); 6] = [
    ("starter/chair", "furniture/furniture-chair-slats"),
    ("starter/stool", "furniture/furniture-stool"),
    ("starter/table", "furniture/furniture-table-dining"),
    ("starter/shelf", "furniture/furniture-bookcase"),
    ("starter/bench", "street/bench-park"),
    ("starter/lamp-post", "street/lamp-post-old"),
];

/// What an item is called now.
pub(crate) fn now(id: &str) -> &str {
    let was = |old: &str| old == id || old.strip_prefix("starter/") == Some(id);
    NOW.iter().find(|(old, _)| was(old)).map_or(id, |(_, new)| new)
}

pub(crate) fn packs() -> impl Iterator<Item = Loaded> {
    LISTS.into_iter().map(|(id, name, list)| {
        let pack = serde_json::from_str(list).unwrap_or_else(|_| Pack::empty(name));
        Loaded::built_in(id, pack)
    })
}

/// Settings or a picture (`plants/oak.jpg`) by its name in the packs.
pub(crate) fn file(name: &str) -> Option<Vec<u8>> {
    BUILDINGS.file(name).or_else(|| PLANTS.file(name))
}
