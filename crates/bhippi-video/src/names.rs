//! What the files of a video are called: a name nobody has yet, another name,
//! and a copy. A video is two files, its text and its history, and they go
//! together.

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::store::{history_path, stem, write_whole};
use crate::{SUFFIX, Video, file};

/// So often a number is tried.
const MOST: u32 = 10_000;
/// A name with more letters is cut: the whole path must not get too long.
const LONG: usize = 80;

/// A name as a file can have it.
pub fn clean(name: &str) -> String {
    let plain = |c: char| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c };
    let name: String = name.chars().map(plain).collect();
    let words: Vec<&str> = name.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(LONG).collect();
    // Windows does not take names that end with a dot, and keeps a few for itself.
    let name = name.trim_matches(['.', ' ']);
    let first = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let kept = ["CON", "PRN", "AUX", "NUL"].contains(&&*first)
        || matches!(
            first.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        );
    match name {
        "" => "video".into(),
        _ if kept => format!("video {name}"),
        _ => name.into(),
    }
}

/// Where a new video of this name goes: `trailer.video.json`, or
/// `trailer 2.video.json` when there is one already.
pub fn free(folder: &Path, name: &str) -> PathBuf {
    free_but(folder, name, None)
}

/// The same for one that lies there itself: it is not in its own way.
fn free_but(folder: &Path, name: &str, own: Option<&Path>) -> PathBuf {
    let name = clean(name);
    let all = (1..MOST).map(|n| if n < 2 { name.clone() } else { format!("{name} {n}") });
    let mut all = all.map(|name| folder.join(name + SUFFIX));
    let is_free = |p: &PathBuf| own.is_some_and(|own| same(own, p)) || !is_taken(p);
    all.find(is_free).unwrap_or_else(|| folder.join(name + SUFFIX))
}

fn is_taken(video: &Path) -> bool {
    video.exists() || history_path(video).exists()
}

/// Do both name the same file?
fn same(a: &Path, b: &Path) -> bool {
    a == b
        || (cfg!(windows)
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
}

/// Gives the files of a video another name, and says where it is then. While
/// somebody else reads one of them this may [not be possible](is_busy).
pub fn rename(video: &Path, name: &str) -> io::Result<PathBuf> {
    let folder = video.parent().unwrap_or(Path::new(""));
    let to = free_but(folder, name, Some(video));
    if to == video {
        return Ok(to);
    }
    let (old, new) = (history_path(video), history_path(&to));
    let steps = old.is_file();
    if steps {
        fs::rename(&old, &new)?;
    }
    if let Err(e) = fs::rename(video, &to) {
        if steps {
            let _ = fs::rename(&new, &old);
        }
        return Err(e);
    }
    Ok(to)
}

/// Somebody else has the file, a virus scanner for instance: a little later
/// it works.
pub fn is_busy(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

/// What went wrong, as it is said to people: without the number the system
/// has for it.
pub fn plain(e: &io::Error) -> String {
    let text = e.to_string();
    text.split(" (os error").next().unwrap_or_default().trim_end_matches('.').to_string()
}

/// A copy of the video in this file, beside it: "trailer 2". Nothing has been
/// done in it yet, so there is nothing to undo.
pub fn twin(path: &Path, video: &Video) -> io::Result<PathBuf> {
    let folder = path.parent().unwrap_or(Path::new(""));
    let own =
        if video.name.trim().is_empty() { stem(path).into() } else { Cow::from(&*video.name) };
    let base = without_number(own.trim());
    let named = |n: u32| {
        let name = format!("{base} {n}");
        (folder.join(clean(&name) + SUFFIX), name)
    };
    let free = (2..MOST).map(named).find(|(p, _)| !is_taken(p));
    let (to, name) = free.ok_or(io::ErrorKind::AlreadyExists)?;
    let copy = Video { name, ..video.clone() };
    write_whole(&to, &file::write(&copy))?;
    Ok(to)
}

/// `trailer` of `trailer 2`.
fn without_number(name: &str) -> &str {
    let number = |n: &str| !n.is_empty() && n.len() < 5 && n.bytes().all(|b| b.is_ascii_digit());
    match name.rsplit_once(' ') {
        Some((base, n)) if number(n) && !base.trim().is_empty() => base.trim_end(),
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use crate::{NoWorld, Rate, Who};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("bhippi-names-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn files(&self) -> Vec<String> {
            let all = fs::read_dir(&self.0).unwrap().flatten();
            let mut all: Vec<_> =
                all.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            all.sort();
            all
        }

        fn video(&self, name: &str) -> PathBuf {
            let path = free(&self.0, name);
            let mut store = Store::create(&path, Video::new(name, [1080, 1920], Rate::USUAL), 1);
            let you = Who::you();
            store.history_mut().run(&you, &NoWorld, "title_add text=Hello at=0", None, 2).unwrap();
            store.save(3).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_name_that_files_can_have() {
        for (typed, name) in [
            ("Dusk Camp trailer", "Dusk Camp trailer"),
            ("  Wide:  16/9?  ", "Wide 16 9"),
            ("...", "video"),
            ("", "video"),
            ("v1.2.", "v1.2"),
            ("con", "video con"),
            ("Lpt1.old", "video Lpt1.old"),
            ("Constance", "Constance"),
            ("夕暮れ", "夕暮れ"),
        ] {
            assert_eq!(clean(typed), name);
        }
        assert_eq!(clean(&"é ".repeat(200)).chars().count(), 79);
    }

    #[test]
    fn a_new_name_is_nobody_elses() {
        let dir = Folder::new("rename");
        let (a, b) = (dir.video("Trailer"), dir.video("Trailer"));
        let all = [
            "Trailer 2.history.jsonl",
            "Trailer 2.video.json",
            "Trailer.history.jsonl",
            "Trailer.video.json",
        ];
        assert_eq!(dir.files(), all);
        // Its own name in other letters is no trouble.
        let a = rename(&a, "TRAILER").unwrap();
        assert!(a.ends_with("TRAILER.video.json"), "{a:?}");
        assert_eq!(rename(&a, "TRAILER").unwrap(), a);
        let b = rename(&b, "trailer").unwrap();
        assert!(b.ends_with(if cfg!(windows) {
            "trailer 2.video.json"
        } else {
            "trailer.video.json"
        }));
        let b = rename(&b, "Night: drive").unwrap();
        assert!(b.ends_with("Night drive.video.json"), "{b:?}");
        assert_eq!(dir.files().len(), 4);
        // Every step is still there.
        let (store, _) = Store::open(&b, 9).unwrap();
        assert_eq!(store.history().path().count(), 2);
        assert_eq!(store.video().main.count(), 1);
        assert!(rename(&dir.0.join("gone.video.json"), "x").is_err());
        assert_eq!(dir.files().len(), 4);
    }

    #[test]
    fn a_copy_counts_on() {
        let dir = Folder::new("twin");
        let a = dir.video("Trailer");
        let video = |p: &Path| Store::open(p, 5).unwrap().0.video().clone();
        let b = twin(&a, &video(&a)).unwrap();
        assert!(b.ends_with("Trailer 2.video.json"));
        let c = twin(&b, &video(&b)).unwrap();
        assert!(c.ends_with("Trailer 3.video.json"));
        let (store, _) = Store::open(&c, 9).unwrap();
        assert_eq!((&*store.video().name, store.history().path().count()), ("Trailer 3", 1));
        assert_eq!(store.video().size, [1080, 1920]);
        assert_eq!(store.video().main.count(), 1);
        assert_eq!(without_number("Take 2 of 1999 b"), "Take 2 of 1999 b");
        assert_eq!(without_number("2"), "2");
    }
}
