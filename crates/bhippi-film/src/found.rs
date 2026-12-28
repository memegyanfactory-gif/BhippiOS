//! Which files are films and videos, and where they lie: a folder is gone
//! through by the names in it, next to no file is opened.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use bhippi_video::is_video_file;

/// The folder beside a video in which its finished files are.
pub const EXPORTS: &str = "exports";
/// What files with moving pictures are called.
pub use bhippi_protocol::FILM_EXTENSIONS as FILMS;
/// Television, or TypeScript.
const DOUBTFUL: [&str; 2] = ["ts", "mts"];
/// No program text is as long as this, and no film as short.
const SHORT: u64 = 400_000;
/// Folders with nothing that anybody made there.
const SKIP: [&str; 2] = ["node_modules", "target"];
/// A folder with more in it is not looked through to its end.
const MOST_FILES: usize = 100_000;
const MOST_FILMS: usize = 3_000;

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
pub fn since_1970(about: &fs::Metadata) -> i64 {
    let changed = about.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    changed.map_or(0, |t| t.as_secs() as i64)
}

pub fn newest_first(all: &mut [Found]) {
    all.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.path.cmp(&b.path)));
}

/// Every video in this folder and those below it, the newest first. Goes
/// through folders only, and opens next to no file.
pub fn walk(root: &Path) -> Vec<Found> {
    gather(root, MOST_FILMS, |path, weight| is_shown(path, || weight))
}

/// Whether the wall shows this file. GIFs and their like are pictures as a
/// rule, but those that were exported stand beside the other exports.
pub fn is_shown(path: &Path, weight: impl FnOnce() -> u64) -> bool {
    let made = || path.parent().and_then(Path::file_name).is_some_and(|n| n == EXPORTS);
    is_video_file(path) || (is_gif(path) && made()) || named(path, weight)
}

/// A picture that may move by itself.
pub fn is_gif(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default();
    ["gif", "webp", "apng"].iter().any(|e| end.eq_ignore_ascii_case(e))
}

/// Every file that is wanted by its name and weight, the newest first.
pub fn gather(root: &Path, most: usize, wanted: impl Fn(&Path, u64) -> bool) -> Vec<Found> {
    gather_within(root, most, Duration::MAX, wanted)
}

/// As many of them as are found in this time. Folders that lie less deep come
/// first.
pub fn gather_within(
    root: &Path,
    most: usize,
    within: Duration,
    wanted: impl Fn(&Path, u64) -> bool,
) -> Vec<Found> {
    let begun = Instant::now();
    let (mut all, mut seen) = (Vec::new(), 0);
    let mut open = VecDeque::from([(root.to_path_buf(), String::new())]);
    while let Some((folder, place)) = open.pop_front() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            seen += 1;
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    let place = if place.is_empty() { name } else { format!("{place}/{name}") };
                    open.push_back((entry.path(), place));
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
        if seen > MOST_FILES || all.len() > most || begun.elapsed() > within {
            break;
        }
    }
    newest_first(&mut all);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_videos_and_nothing_else() {
        let root = std::env::temp_dir().join(format!("bhippi-found-{}", std::process::id()));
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
        // With no time at all only the first folder is looked at.
        let first = gather_within(&root, 100, Duration::ZERO, |p, w| is_shown(p, || w));
        assert_eq!(first.len(), 2, "{first:?}");
        fs::remove_dir_all(&root).unwrap();
    }
}
