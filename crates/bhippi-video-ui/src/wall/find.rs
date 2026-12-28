//! Which files are videos, where they are, and what was found out about them
//! the last time. Both kinds: films, and videos that can be edited.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use bhippi_film::reader::Facts;
use bhippi_video::is_video_file;
use serde::{Deserialize, Serialize};

/// What files with moving pictures are called.
pub const FILMS: [&str; 16] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "m2ts", "flv", "3gp", "3g2",
    "ogv", "mxf", "asf",
];
/// Television, or TypeScript.
const DOUBTFUL: [&str; 2] = ["ts", "mts"];
/// No program text is as long as this, and no film as short.
const SHORT: u64 = 400_000;
/// Folders with nothing that anybody made there.
const SKIP: [&str; 2] = ["node_modules", "target"];
/// A folder with more in it is not looked through to its end.
const MOST_FILES: usize = 100_000;
const MOST_FILMS: usize = 3_000;
/// More than one sees at once: each is looked for before the wall stands.
const MOST_AT_FIRST: usize = 40;
const INDEX: &str = "wall.json";

/// Whether this file is a video, as far as its name says; when that can mean
/// two things, a little of it is read.
pub fn is_film(path: &Path) -> bool {
    named(path, || fs::metadata(path).map_or(0, |m| m.len()))
}

pub fn named(path: &Path, weight: impl FnOnce() -> u64) -> bool {
    let end = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let end = end.as_str();
    FILMS.contains(&end)
        || (DOUBTFUL.contains(&end) && weight() > SHORT && is_television(path).unwrap_or(false))
}

/// Television comes in packets of 188 bytes that all begin with the same
/// one; cameras put four more in front of each.
fn is_television(path: &Path) -> Option<bool> {
    let mut b = Vec::new();
    File::open(path).ok()?.take(192 * 4).read_to_end(&mut b).ok()?;
    let every = |first: usize, long: usize| {
        (0..3).all(|i| b.get(first + i * long).is_some_and(|b| *b == 0x47))
    };
    Some(every(0, 188) || every(4, 192))
}

/// A video that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    /// Its folder, as seen from where the search began.
    pub place: String,
    pub weight: u64,
    /// Seconds since 1970.
    pub changed: i64,
}

/// What the system says of a file's age.
fn since_1970(about: &fs::Metadata) -> i64 {
    let changed = about.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    changed.map_or(0, |t| t.as_secs() as i64)
}

fn newest_first(all: &mut [Found]) {
    all.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.path.cmp(&b.path)));
}

/// Every video in this folder and those below it, the newest first. Goes
/// through folders only, and opens next to no file.
pub fn walk(root: &Path) -> Vec<Found> {
    gather(root, MOST_FILMS, |path, weight| is_shown(path, || weight))
}

/// Whether the wall shows this file. GIFs are pictures as a rule, but those
/// that were exported stand beside the other exports.
pub fn is_shown(path: &Path, weight: impl FnOnce() -> u64) -> bool {
    let made = || path.parent().and_then(Path::file_name).is_some_and(|n| n == super::EXPORTS);
    is_video_file(path) || (is_gif(path) && made()) || named(path, weight)
}

pub fn is_gif(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

/// Every file that is wanted by its name and weight, the newest first.
pub fn gather(root: &Path, most: usize, wanted: impl Fn(&Path, u64) -> bool) -> Vec<Found> {
    let (mut all, mut seen) = (Vec::new(), 0);
    let mut open = vec![(root.to_path_buf(), String::new())];
    while let Some((folder, place)) = open.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            seen += 1;
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    let place = if place.is_empty() { name } else { format!("{place}/{name}") };
                    open.push((entry.path(), place));
                }
                continue;
            }
            let path = entry.path();
            // On Windows this came with the name.
            let Ok(about) = entry.metadata() else { continue };
            let weight = about.len();
            if weight == 0 || !wanted(&path, weight) {
                continue;
            }
            let changed = since_1970(&about);
            all.push(Found { path, place: place.clone(), weight, changed });
        }
        if seen > MOST_FILES || all.len() > most {
            break;
        }
    }
    newest_first(&mut all);
    all
}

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
    fn it_finds_videos_and_nothing_else() {
        let root = std::env::temp_dir().join(format!("bhippi-wall-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let put = |name: &str, what: &[u8]| {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, what).unwrap();
        };
        put("a.mp4", b"x");
        put("out/deep/B.MOV", b"x");
        put("empty.mp4", b"");
        put("cat.gif", b"x");
        put("videos/exports/Cut.gif", b"x");
        put("videos/Cut.video.json", b"{}");
        put("videos/Cut.history.jsonl", b"{}");
        put("notes.txt", b"x");
        put("node_modules/no.mp4", b"x");
        put(".git/no.mp4", b"x");
        // Television, and a very long program.
        let packet = |i: usize| if i.is_multiple_of(188) { 0x47 } else { 1 };
        put("tv.ts", &(0..SHORT as usize + 188).map(packet).collect::<Vec<u8>>());
        put("app.ts", &vec![b' '; SHORT as usize + 1]);
        put("small.ts", b"let a = 1;");
        let all = walk(&root);
        let mut names: Vec<_> = all
            .iter()
            .map(|f| (f.path.file_name().unwrap().to_str().unwrap(), f.place.as_str()))
            .collect();
        names.sort_unstable();
        let cut = [("Cut.gif", "videos/exports"), ("Cut.video.json", "videos")];
        let all_of_them = [("B.MOV", "out/deep"), cut[0], cut[1], ("a.mp4", ""), ("tv.ts", "")];
        assert_eq!(names, all_of_them);
        assert!(is_film(&root.join("tv.ts")) && !is_film(&root.join("app.ts")));

        // What is known of them comes back, until the file is another one.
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
