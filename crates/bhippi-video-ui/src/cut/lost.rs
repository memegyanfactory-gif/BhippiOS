//! Files that are not where a video says, and where they may be now. A
//! folder that was moved or got another name takes many with it, so all of
//! them are looked for together: by their names, and by what is in them.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bhippi_video::Id;
use bhippi_video::doc::Facts;

use super::footage;
use crate::wall::find::gather;

/// So many files with the right name are looked into.
const TRIES: usize = 6;
/// Not every program measures lengths the same: they may differ by so many
/// seconds.
const SLACK: f64 = 0.1;
/// More files than this with one of these names are not gone through.
const MOST: usize = 2_000;

/// A file that is looked for: whose it is, where it was, and what was in it.
#[derive(Debug, Clone)]
pub(super) struct Lost {
    pub id: Id,
    pub was: PathBuf,
    pub facts: Facts,
}

/// Where each of them is now, with what is in it. What is not in this folder
/// is left out. Reads the disk.
pub(super) async fn search(
    folder: PathBuf,
    copies: PathBuf,
    lost: Vec<Lost>,
) -> Vec<(Id, PathBuf, Facts)> {
    let mut out = Vec::new();
    for (lost, places) in candidates(&folder, lost) {
        let mut good = None;
        for path in places {
            let Ok(now) = footage::facts(path.clone(), copies.clone()).await else { continue };
            match fits(&lost, &path, &now) {
                Fits::Same => {
                    good = Some((path, now));
                    break;
                }
                Fits::Too => good = good.or(Some((path, now))),
                Fits::Not => {}
            }
        }
        out.extend(good.map(|(path, facts)| (lost.id, path, facts)));
    }
    out
}

#[derive(Debug, PartialEq)]
enum Fits {
    /// It is the same file, as far as one can tell.
    Same,
    /// Another one, but all clips can be made of it.
    Too,
    Not,
}

fn fits(lost: &Lost, path: &Path, now: &Facts) -> Fits {
    let was = &lost.facts;
    let named = name(path) == name(&lost.was);
    if was.picture.is_none() && !was.sound {
        // Nobody knows what was in it.
        return if named { Fits::Too } else { Fits::Not };
    }
    if !footage::differs(was, now, SLACK) {
        return Fits::Same;
    }
    let long = match (was.seconds, now.seconds) {
        (Some(was), Some(now)) => now + SLACK >= was,
        (was, now) => was.is_some() == now.is_some(),
    };
    let has = (was.picture.is_none() || now.picture.is_some()) && (!was.sound || now.sound);
    if named && long && has { Fits::Too } else { Fits::Not }
}

/// The files that may be meant by each, the best first.
fn candidates(folder: &Path, lost: Vec<Lost>) -> Vec<(Lost, Vec<PathBuf>)> {
    let wanted: HashSet<String> = lost.iter().map(|l| stem(&l.was)).collect();
    let mut all: HashMap<String, Vec<PathBuf>> = HashMap::new();
    // The newest come first, and stay first among equals.
    for found in gather(folder, MOST, |path, _| wanted.contains(&stem(path))) {
        all.entry(stem(&found.path)).or_default().push(found.path);
    }
    let best = |lost: Lost| {
        let mut places = all.get(&stem(&lost.was)).cloned().unwrap_or_default();
        places.retain(|p| *p != lost.was);
        places.sort_by_key(|p| Reverse((name(p) == name(&lost.was), tail(p, &lost.was))));
        places.truncate(TRIES);
        (lost, places)
    };
    lost.into_iter().map(best).collect()
}

/// In small letters: Windows does not tell them apart, and people do not
/// either.
fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The same without what tells its kind.
fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// So many folders right above them have the same names.
fn tail(a: &Path, b: &Path) -> usize {
    let above = |p: &Path| -> Vec<String> { p.ancestors().skip(1).map(name).collect() };
    let (a, b) = (above(a), above(b));
    a.iter().zip(&b).take_while(|(a, b)| a == b && !a.is_empty()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(seconds: f64) -> Facts {
        Facts { seconds: Some(seconds), picture: Some([960, 540]), sound: false }
    }

    fn lost(was: &str, facts: Facts) -> Lost {
        Lost { id: "lake".into(), was: was.into(), facts }
    }

    #[test]
    fn the_same_file_is_better_than_one_that_fits() {
        let l = lost("media/lake.mp4", film(8.67));
        let at = |path: &str, now: Facts| fits(&l, Path::new(path), &now);
        assert_eq!(at("new/Lake.mp4", film(8.66)), Fits::Same);
        // Somebody has written it as another kind of file.
        assert_eq!(at("new/lake.mov", film(8.66)), Fits::Same);
        // A longer one will do, a shorter one would cut clips short.
        assert_eq!(at("new/lake.mp4", film(12.0)), Fits::Too);
        assert_eq!(at("new/lake.mp4", film(4.0)), Fits::Not);
        assert_eq!(at("new/lake.mov", film(12.0)), Fits::Not);
        // A picture of the lake is no film of it.
        let still = Facts { seconds: None, ..film(0.0) };
        assert_eq!(at("new/lake.png", still), Fits::Not);
        let voice = Facts { seconds: Some(8.67), picture: None, sound: true };
        assert_eq!(at("new/lake.mp4", voice), Fits::Not);
        let l = lost("media/lake.mp4", Facts::default());
        assert_eq!(fits(&l, Path::new("lake.mp4"), &film(1.0)), Fits::Too);
    }

    #[test]
    fn those_from_a_like_folder_come_first() {
        let root = std::env::temp_dir().join(format!("bhippi-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |place: &str| {
            let path = root.join(place);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
            path
        };
        let other = put("old/lake.mp4");
        let same = put("trip/day 1/media/Lake.mp4");
        let kind = put("day 1/media/lake.mov");
        put("day 1/media/canoe.mp4");
        put(".bhippi/cache/video/lake.mp4");
        let was = root.join("films").join("day 1").join("media").join("lake.mp4");
        let found = candidates(&root, vec![lost(&was.to_string_lossy(), film(8.0))]);
        assert_eq!(found[0].1, [same, other, kind]);
        assert_eq!(tail(Path::new("a/b/c.mp4"), Path::new("b/c.mp4")), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
