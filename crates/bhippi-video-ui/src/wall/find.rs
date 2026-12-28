//! What was found out about the videos of a project the last time, so that
//! the wall stands at once. Both kinds: films, and videos that can be edited.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub use bhippi_film::found::{Found, gather, is_shown, named, walk};
use bhippi_film::found::{newest_first, since_1970};
use bhippi_film::reader::Facts;
use serde::{Deserialize, Serialize};

/// More than one sees at once: each is looked for before the wall stands.
const MOST_AT_FIRST: usize = 40;
const INDEX: &str = "wall.json";

/// The newest videos of the last time, as far as they are still there: what
/// the wall begins with while the folder is gone through.
pub fn remembered(root: &Path, index: &Index) -> Vec<Found> {
    let mut last: Vec<_> = index.iter().collect();
    last.sort_by_key(|(_, k)| std::cmp::Reverse(k.changed));
    let there = |(path, known): (&PathBuf, &Known)| {
        let place = path.parent()?.strip_prefix(root).ok()?;
        let about = fs::metadata(path).ok().filter(|m| m.is_file())?;
        let found = Found {
            path: path.clone(),
            place: place.to_string_lossy().replace('\\', "/"),
            weight: about.len(),
            changed: since_1970(&about),
        };
        known.is(&found).then_some(found)
    };
    let mut all: Vec<Found> = last.into_iter().take(MOST_AT_FIRST).filter_map(there).collect();
    newest_first(&mut all);
    all
}

/// What is remembered of a video, so that the wall stands at once the next
/// time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    weight: u64,
    changed: i64,
    /// Where its copies are.
    pub key: String,
    /// Which of its looks stands for it; of a video that can be edited, which
    /// of its pictures.
    pub poster: usize,
    pub facts: Facts,
    /// Of one that can be edited.
    #[serde(default)]
    pub name: Option<Name>,
}

/// What a video says of itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Name {
    pub name: String,
    /// Who worked on it last.
    pub by: Option<String>,
    /// So many of the files its clips show are not there.
    #[serde(default)]
    pub missing: usize,
}

impl Known {
    pub fn new(of: &Found, key: String, poster: usize, facts: Facts) -> Self {
        Self { weight: of.weight, changed: of.changed, key, poster, facts, name: None }
    }

    pub fn named(self, name: Name) -> Self {
        Self { name: Some(name), ..self }
    }

    /// So many of its files are not there.
    pub fn missing(&self) -> usize {
        self.name.as_ref().map_or(0, |n| n.missing)
    }

    /// Whether the file is still the one it was.
    pub fn is(&self, of: &Found) -> bool {
        self.weight == of.weight && self.changed == of.changed
    }
}

/// By where each file is.
pub type Index = HashMap<PathBuf, Known>;

pub fn load(copies: &Path) -> Index {
    let text = fs::read(copies.join(INDEX)).ok();
    text.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(copies: &Path, index: &Index) -> std::io::Result<()> {
    let text = serde_json::to_vec(index).map_err(std::io::Error::other)?;
    // Never half of it: another window may be reading.
    let part = copies.join(format!("{INDEX}.{}.part", std::process::id()));
    fs::write(&part, text)?;
    fs::rename(part, copies.join(INDEX))
}

#[cfg(test)]
mod tests {
    use bhippi_film::reader::{By, Kind};

    use super::*;

    fn facts() -> Facts {
        Facts {
            kind: Kind::Film,
            size: [1080, 1920],
            rate: 29.97,
            uneven: false,
            pictures: None,
            end: 77,
            codec: "H.264".into(),
            bits: 8,
            sound: None,
            by: By::Windows,
        }
    }

    #[test]
    fn what_is_known_comes_back_until_the_file_is_another_one() {
        let root = std::env::temp_dir().join(format!("bhippi-wall-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for name in ["a.mp4", "out/deep/B.MOV"] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"x").unwrap();
        }
        let all = walk(&root);
        let index: Index =
            [(all[0].path.clone(), Known::new(&all[0], "k".into(), 3, facts()))].into();
        save(&root, &index).unwrap();
        let back = load(&root);
        assert_eq!(back[&all[0].path].facts.size, [1080, 1920]);
        assert!(back[&all[0].path].is(&all[0]));
        let other = Found { weight: all[0].weight + 1, ..all[0].clone() };
        assert!(!back[&all[0].path].is(&other));
        assert!(load(&root.join("nowhere")).is_empty());

        // The next time the wall begins with what is still the same.
        let film = |name: &str| all.iter().find(|f| f.path.ends_with(name)).unwrap();
        let known = |f: &Found| (f.path.clone(), Known::new(f, "k".into(), 0, facts()));
        let gone = Found { path: root.join("gone.mp4"), ..film("a.mp4").clone() };
        let index: Index =
            [known(film("a.mp4")), known(film("B.MOV")), known(&other), known(&gone)].into();
        let mut first = remembered(&root, &index);
        first.sort_by(|a, b| a.place.cmp(&b.place));
        let mut want = vec![film("a.mp4").clone(), film("B.MOV").clone()];
        want.retain(|f| f.path != other.path);
        assert_eq!(first, want);
        fs::remove_dir_all(&root).unwrap();
    }
}
