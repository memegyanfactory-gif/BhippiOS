//! The scene's things in folders (U58): nobody has to sort them. What a thing
//! is decides first (a light, a sound), then the words of its name; a car
//! keeps its wheels, lamps and smoke. Many alike are one folder with a count.
//! Only what is shown is sorted: the scene file stays as it is.

use std::collections::{BTreeMap, HashMap};

use bhippi_engine::control::TreeRow;
use bhippi_ui::icons::Icon;

/// Up to this many things a plain list is easier to read.
const PLAIN: usize = 14;
/// So many alike get a folder of their own.
const ALIKE: usize = 4;

/// Folders in the order they are shown; a `/` is a folder inside.
const FOLDERS: &[(&str, &[&str])] = &[
    (
        "World/Ground",
        &[
            "terrain", "ground", "floor", "hill", "mountain", "cliff", "sea", "ocean", "water",
            "river", "lake", "sand", "beach", "island", "platform", "grid",
        ],
    ),
    (
        "World/Roads",
        &[
            "road",
            "track",
            "kerb",
            "curb",
            "bridge",
            "tunnel",
            "lane",
            "gantry",
            "chevron",
            "chev",
            "warn",
            "warning",
            "sign",
            "barrier",
            "guardrail",
            "rail",
            "cone",
            "finish",
            "checkpoint",
            "path",
            "street",
        ],
    ),
    (
        "World/Plants",
        &[
            "grass", "bush", "tree", "pine", "cypress", "cyp", "oak", "palm", "birch", "fir",
            "flower", "fern", "plant", "leaf", "leaves", "hedge", "shrub", "ivy", "cactus",
            "mushroom", "crop", "vine", "reed", "forest",
        ],
    ),
    ("World/Rocks", &["rock", "stone", "boulder", "pebble", "crystal", "asteroid"]),
    (
        "World/Buildings",
        &[
            "house",
            "building",
            "tower",
            "wall",
            "shop",
            "lighthouse",
            "hut",
            "castle",
            "door",
            "window",
            "roof",
            "barn",
            "fence",
            "gate",
            "stairs",
            "room",
            "column",
            "pillar",
            "church",
            "station",
            "stadium",
            "grandstand",
            "tent",
            "arch",
        ],
    ),
    (
        "World/Props",
        &[
            "lamp",
            "crate",
            "box",
            "barrel",
            "billboard",
            "bill",
            "bench",
            "chair",
            "table",
            "flag",
            "banner",
            "prop",
            "pole",
            "post",
            "pipe",
            "tyre",
            "tire",
            "bin",
            "shelf",
            "bed",
            "statue",
            "bottle",
            "cup",
        ],
    ),
    (
        "World/Sky and air",
        &["sky", "cloud", "fog", "sun", "moon", "star", "weather", "rain", "snow"],
    ),
    (
        "Vehicles",
        &[
            "car",
            "truck",
            "bus",
            "bike",
            "rival",
            "vehicle",
            "tank",
            "plane",
            "aircraft",
            "helicopter",
            "boat",
            "ship",
            "van",
            "kart",
            "train",
            "tractor",
            "spaceship",
            "motorbike",
            "wheel",
            "opponent",
        ],
    ),
    (
        "Characters",
        &[
            "player",
            "enemy",
            "enemies",
            "npc",
            "character",
            "hero",
            "zombie",
            "monster",
            "human",
            "person",
            "people",
            "animal",
            "dog",
            "cat",
            "bird",
            "fish",
            "boss",
            "soldier",
            "robot",
            "villager",
            "crowd",
            "head",
            "body",
            "hand",
            "arm",
            "leg",
        ],
    ),
    (
        "Items",
        &[
            "coin", "gem", "pickup", "key", "item", "weapon", "sword", "gun", "ammo", "potion",
            "powerup", "chest", "goal", "ball", "bullet", "arrow", "bomb",
        ],
    ),
    ("Lights", &["light", "lamplight", "spotlight", "headlight"]),
    ("Cameras", &["camera", "cam"]),
    ("Sounds", &["snd", "sound", "music", "sfx", "audio"]),
    (
        "Effects",
        &[
            "skid",
            "smoke",
            "spark",
            "dust",
            "spray",
            "flame",
            "fire",
            "explosion",
            "fx",
            "effect",
            "particle",
            "splash",
            "trail",
            "decal",
            "shadow",
            "glow",
        ],
    ),
    ("HUD texts", &["hud", "ui", "label", "score"]),
    ("Rules", &["spawn", "spawner", "trigger", "zone", "manager", "game", "logic", "controller"]),
];
const OTHER: &str = "Other";

/// The folder's glyph.
pub(super) fn glyph(path: &str) -> Icon {
    match path {
        "Lights" => Icon::Sun,
        "Cameras" => Icon::Camera,
        "Sounds" => Icon::VolumeUp,
        "Effects" => Icon::Sparkles,
        _ => Icon::Folder,
    }
}

/// `carWheel_12` as car, wheel; the number is left out.
fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut new = true;
    let mut lower = false;
    for c in name.chars() {
        if !c.is_alphabetic() {
            new = true;
            continue;
        }
        if new || (c.is_uppercase() && lower) {
            out.push(String::new());
        }
        (new, lower) = (false, c.is_lowercase());
        if let Some(w) = out.last_mut() {
            w.extend(c.to_lowercase());
        }
    }
    out
}

fn by_word(word: &str) -> Option<&'static str> {
    let one = word.strip_suffix('s').unwrap_or(word);
    let has = |all: &[&str]| all.contains(&word) || all.contains(&one);
    FOLDERS.iter().find(|(_, all)| has(all)).map(|(f, _)| *f)
}

/// Whose part something is: `car0` of `car0-wheel-2`.
fn owner(name: &str) -> &str {
    let end = name.find(|c: char| !c.is_alphanumeric()).unwrap_or(name.len());
    &name[..end]
}

/// The name without the number at its end: `grass-12` as `grass`.
fn alike(name: &str) -> &str {
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let bare = bare.trim_end_matches(|c: char| !c.is_alphanumeric());
    if bare.is_empty() { name } else { bare }
}

fn titled(s: &str) -> String {
    let s = s.replace(['-', '_', '.'], " ");
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn folder(row: &TreeRow) -> String {
    let words = words(&row.name);
    let first = words.first().and_then(|w| by_word(w));
    // A car's lamp is a part of the car, a street's lamp is not.
    if let Some(whole @ ("Vehicles" | "Characters")) = first {
        let own = owner(&row.name);
        if own.len() < row.name.len() || own.ends_with(|c: char| c.is_ascii_digit()) {
            return format!("{whole}/{}", titled(own));
        }
        return whole.into();
    }
    let kind = match row.kind.as_str() {
        "light" => Some("Lights"),
        "camera" | "camera-2d" => Some("Cameras"),
        "audio-source" | "audio-listener" => Some("Sounds"),
        "emitter" => Some("Effects"),
        "sky" | "environment" => Some("World/Sky and air"),
        "tilemap" => Some("World/Ground"),
        "ui-text" => Some("HUD texts"),
        k if k.starts_with("character") => Some("Characters"),
        _ => None,
    };
    let named = || first.or_else(|| words.iter().rev().find_map(|w| by_word(w)));
    kind.or_else(named).unwrap_or(OTHER).into()
}

/// A line of the sorted tree.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Sorted {
    Folder {
        path: String,
        name: String,
        depth: u32,
        count: usize,
    },
    /// The row of this number, so much deeper than the scene has it.
    Thing {
        at: usize,
        deeper: u32,
    },
}

/// Puts the things that stand on their own into folders; what hangs below
/// them goes along.
pub(super) fn sort(rows: &[TreeRow]) -> Vec<Sorted> {
    let tops: Vec<usize> = (0..rows.len()).filter(|i| rows[*i].depth == 0).collect();
    if tops.len() <= PLAIN {
        return (0..rows.len()).map(|at| Sorted::Thing { at, deeper: 0 }).collect();
    }
    let mut folders: BTreeMap<(usize, String), Vec<usize>> = BTreeMap::new();
    for at in tops {
        let path = folder(&rows[at]);
        let place = FOLDERS.iter().position(|(f, _)| {
            path == *f || path.strip_prefix(f).is_some_and(|rest| rest.starts_with('/'))
        });
        folders.entry((place.unwrap_or(FOLDERS.len()), path)).or_default().push(at);
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for ((_, path), all) in &folders {
        let top = path.split('/').next().unwrap_or(path);
        *counts.entry(top).or_default() += all.len();
    }
    let mut out = Vec::new();
    let mut open = "";
    for ((_, path), all) in &folders {
        let (top, inner) =
            path.split_once('/').map_or((path.as_str(), None), |(t, i)| (t, Some(i)));
        if top != open {
            open = top;
            let count = counts.get(top).copied().unwrap_or(all.len());
            out.push(Sorted::Folder { path: top.into(), name: top.into(), depth: 0, count });
        }
        let mut deep = 1;
        if let Some(name) = inner {
            let (path, name) = (path.clone(), name.to_string());
            out.push(Sorted::Folder { path, name, depth: 1, count: all.len() });
            deep = 2;
        }
        put(rows, all, path, deep, &mut out);
    }
    out
}

/// The things of one folder, those with many alike in folders of their own.
fn put(rows: &[TreeRow], all: &[usize], path: &str, deep: u32, out: &mut Vec<Sorted>) {
    let mut kinds: Vec<(&str, Vec<usize>)> = Vec::new();
    let mut known: HashMap<&str, usize> = HashMap::new();
    for at in all {
        let kind = alike(&rows[*at].name);
        let i = *known.entry(kind).or_insert_with(|| {
            kinds.push((kind, Vec::new()));
            kinds.len() - 1
        });
        kinds[i].1.push(*at);
    }
    let thing = |top: usize, deeper: u32, out: &mut Vec<Sorted>| {
        out.push(Sorted::Thing { at: top, deeper });
        let below = rows[top + 1..].iter().take_while(|r| r.depth > 0).count();
        out.extend((top + 1..=top + below).map(|at| Sorted::Thing { at, deeper }));
    };
    let only = kinds.len() == 1;
    for (kind, all) in kinds {
        // Not a folder in which there is but one folder.
        if all.len() < ALIKE || only {
            all.into_iter().for_each(|at| thing(at, deep, out));
            continue;
        }
        let (path, name) = (format!("{path}/{kind}"), titled(kind));
        out.push(Sorted::Folder { path, name, depth: deep, count: all.len() });
        all.into_iter().for_each(|at| thing(at, deep + 1, out));
    }
}

/// Leaves the things that `is` finds, and the folders they lie in, each with
/// the count of what was found.
pub(super) fn keep(lines: &mut Vec<Sorted>, is: impl Fn(usize) -> bool) {
    let mut kept = Vec::new();
    // From the last line up: a folder comes before what it holds.
    let mut below: Vec<(u32, usize)> = Vec::new();
    for line in lines.drain(..).rev() {
        match line {
            Sorted::Thing { at, .. } if is(at) => {
                below.push((u32::MAX, 1));
                kept.push(line);
            }
            Sorted::Thing { .. } => {}
            Sorted::Folder { path, name, depth, .. } => {
                let inside = below.iter().rev().take_while(|(d, _)| *d > depth).count();
                let count: usize = below.drain(below.len() - inside..).map(|(_, n)| n).sum();
                if count > 0 {
                    below.push((depth, count));
                    kept.push(Sorted::Folder { path, name, depth, count });
                }
            }
        }
    }
    kept.reverse();
    *lines = kept;
}

/// Whether a folder is open before anyone touched it: the first level only.
pub(super) fn open_at_first(path: &str) -> bool {
    !path.contains('/') && !matches!(path, "Sounds" | "Effects" | "Lights" | OTHER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_engine::world::StableId;

    fn row(name: &str, kind: &str, depth: u32) -> TreeRow {
        TreeRow {
            id: StableId(1),
            depth,
            name: name.into(),
            kind: kind.into(),
            prefab: None,
            inherited: false,
        }
    }

    fn of(name: &str, kind: &str) -> String {
        folder(&row(name, kind, 0))
    }

    #[test]
    fn a_thing_goes_where_one_looks_for_it() {
        assert_eq!(of("grass-12", "mesh"), "World/Plants");
        assert_eq!(of("PineTree_03", "mesh"), "World/Plants");
        assert_eq!(of("terrain7", "mesh"), "World/Ground");
        assert_eq!(of("lamp4", "mesh"), "World/Props");
        assert_eq!(of("lamp4", "light"), "Lights");
        assert_eq!(of("snd-eng-3", "audio-source"), "Sounds");
        assert_eq!(of("sun", "light"), "Lights");
        assert_eq!(of("rocks", "mesh"), "World/Rocks");
        assert_eq!(of("big red house", "mesh"), "World/Buildings");
        assert_eq!(of("xq-7", "mesh"), "Other");
        assert_eq!(of("", ""), "Other");
        assert_eq!(of("木", "mesh"), "Other");
    }

    #[test]
    fn a_car_keeps_its_parts() {
        for part in ["car0", "car0-w1", "car0-smoke-1", "car0-lamp"] {
            assert_eq!(
                of(part, if part.contains("smoke") { "emitter" } else { "mesh" }),
                "Vehicles/Car0"
            );
        }
        assert_eq!(of("car", "mesh"), "Vehicles");
        assert_eq!(of("car-body", "mesh"), "Vehicles/Car");
    }

    #[test]
    fn few_things_stay_a_plain_list() {
        let rows: Vec<TreeRow> = (0..PLAIN).map(|i| row(&format!("grass{i}"), "mesh", 0)).collect();
        assert!(sort(&rows).iter().all(|s| matches!(s, Sorted::Thing { deeper: 0, .. })));
    }

    #[test]
    fn every_thing_is_there_once_with_what_hangs_below_it() {
        let mut rows = Vec::new();
        for i in 0..50 {
            rows.push(row(&format!("grass-{i}"), "mesh", 0));
            rows.push(row(&format!("bush-{i}"), "mesh", 0));
        }
        rows.push(row("house", "mesh", 0));
        rows.push(row("door", "mesh", 1));
        rows.push(row("handle", "mesh", 2));
        rows.push(row("sun", "light", 0));
        let sorted = sort(&rows);
        let mut seen: Vec<usize> = sorted
            .iter()
            .filter_map(|s| if let Sorted::Thing { at, .. } = s { Some(*at) } else { None })
            .collect();
        let house = seen.iter().position(|at| *at == 100).unwrap();
        assert_eq!(seen[house..house + 3], [100, 101, 102], "door and handle stay with it");
        seen.sort_unstable();
        assert_eq!(seen, (0..rows.len()).collect::<Vec<_>>());
        let folders: Vec<(String, u32, usize)> = sorted
            .iter()
            .filter_map(|s| match s {
                Sorted::Folder { path, depth, count, .. } => Some((path.clone(), *depth, *count)),
                _ => None,
            })
            .collect();
        let want = [
            ("World", 0, 101),
            ("World/Plants", 1, 100),
            ("World/Plants/grass", 2, 50),
            ("World/Plants/bush", 2, 50),
            ("World/Buildings", 1, 1),
            ("Lights", 0, 1),
        ];
        assert_eq!(folders, want.map(|(p, d, c)| (p.to_string(), d, c)));
    }
}
