//! Names of finished files. Nothing is ever written over, and as long as a
//! file is not whole it has another name.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use bhippi_video::seen::same_shape;
use bhippi_video::table::SHAPES;

use super::Format;

/// So often a number is tried.
const MOST: u32 = 10_000;

/// A name for a file of this video: `trailer 9x16.mp4`. The shape is only
/// said when there are several.
pub fn name(video: &str, size: [u32; 2], several: bool, format: Format) -> String {
    let plain = |c: char| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c };
    let video: String = video.chars().map(plain).collect();
    // Windows does not take names that end with a dot.
    let words: Vec<&str> = video.split_whitespace().collect();
    let mut name = words.join(" ").trim_end_matches(['.', ' ']).to_string();
    if name.is_empty() {
        name = "video".into();
    }
    if several && format.has_picture() {
        name = format!("{name} {}", shape(size));
    }
    match format.ending() {
        "" => name,
        ending => format!("{name}.{ending}"),
    }
}

/// `16x9`, or the size when nobody has a name for the shape.
fn shape(size: [u32; 2]) -> String {
    let same = |s: &&(&str, [u32; 2])| s.0.contains(':') && same_shape(s.1, size);
    let known = SHAPES.iter().find(same).map(|s| s.0.replace(':', "x"));
    known.unwrap_or_else(|| format!("{}x{}", size[0], size[1]))
}

/// `trailer.mp4`, then `trailer 2.mp4`.
fn numbered(to: &Path, n: u32) -> PathBuf {
    if n < 2 {
        return to.into();
    }
    let mut name = to.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(" {n}"));
    if let Some(ending) = to.extension() {
        name.push(".");
        name.push(ending);
    }
    to.with_file_name(name)
}

/// With `.part` behind it.
fn part(to: &Path) -> PathBuf {
    let mut name: OsString = to.file_name().unwrap_or_default().into();
    name.push(".part");
    to.with_file_name(name)
}

/// A file that is not whole yet. It goes when this goes, unless it was
/// [`finish`](Self::finish)ed.
pub struct Part {
    pub path: PathBuf,
    to: PathBuf,
    folder: bool,
    finished: bool,
}

impl Part {
    /// An empty file, or folder, beside the wanted one.
    pub fn new(to: &Path, folder: bool) -> io::Result<Self> {
        if let Some(parent) = to.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        for n in 1..MOST {
            let path = part(&numbered(to, n));
            if folder && left(&path) {
                fs::remove_dir_all(&path)?;
            }
            let mine = if folder { new(fs::create_dir(&path))? } else { reserve(&path)? };
            // There is one: of an export that runs now, or of one that died.
            if mine || (!folder && left(&path)) {
                return Ok(Self { path, to: to.into(), folder, finished: false });
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    /// All of it is there: it gets its name, or the next one that is free.
    /// `beside` are the endings of files that will lie beside it and have to
    /// be free too.
    pub fn finish(mut self, beside: &[&str]) -> io::Result<PathBuf> {
        for n in 1..MOST {
            let to = numbered(&self.to, n);
            if beside.iter().any(|b| to.with_extension(b).exists()) {
                continue;
            }
            // A folder never takes the place of another one.
            if self.folder {
                if to.exists() {
                    continue;
                }
                fs::rename(&self.path, &to)?;
                self.finished = true;
                return Ok(to);
            }
            // Whoever makes the name first has it.
            if reserve(&to)? {
                if let Err(e) = fs::rename(&self.path, &to) {
                    let _ = fs::remove_file(&to);
                    return Err(e);
                }
                self.finished = true;
                return Ok(to);
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let _ =
            if self.folder { fs::remove_dir_all(&self.path) } else { fs::remove_file(&self.path) };
    }
}

/// Makes an empty file with this name, unless there is one.
fn reserve(path: &Path) -> io::Result<bool> {
    new(OpenOptions::new().write(true).create_new(true).open(path))
}

/// Whether something was made, or was there before.
fn new<T>(made: io::Result<T>) -> io::Result<bool> {
    match made {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// A part nobody has written to for an hour belongs to nobody any more.
fn left(path: &Path) -> bool {
    let changed = fs::metadata(path).and_then(|m| m.modified());
    let old = changed.ok().and_then(|t| t.elapsed().ok());
    old.is_some_and(|t| t.as_secs() > 3_600)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let all = std::env::temp_dir().join(format!("bhippi-names-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&all);
        fs::create_dir_all(&all).unwrap();
        all
    }

    fn names(folder: &Path) -> Vec<String> {
        let all = fs::read_dir(folder).unwrap().flatten();
        let mut all: Vec<String> =
            all.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    #[test]
    fn names_never_write_over_a_file() {
        let all = folder("over");
        let to = all.join("trailer 16x9.mp4");
        fs::write(&to, "mine").unwrap();
        fs::write(all.join("trailer 16x9 3.srt"), "words").unwrap();
        let make = |what: &str, beside: &[&str]| {
            let part = Part::new(&to, false).unwrap();
            fs::write(&part.path, what).unwrap();
            part.finish(beside).unwrap()
        };
        assert_eq!(make("two", &[]), all.join("trailer 16x9 2.mp4"));
        // Its subtitles would write over others there.
        assert_eq!(make("four", &["srt"]), all.join("trailer 16x9 4.mp4"));
        assert_eq!(make("three", &[]), all.join("trailer 16x9 3.mp4"));
        assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
        assert_eq!(fs::read_to_string(all.join("trailer 16x9 4.mp4")).unwrap(), "four");
        assert_eq!(names(&all).len(), 5, "no part is left: {:?}", names(&all));
        fs::remove_dir_all(all).unwrap();
    }

    #[test]
    fn what_is_not_finished_leaves_nothing() {
        let all = folder("left");
        let to = all.join("new/pictures");
        let (a, b) = (Part::new(&to, true).unwrap(), Part::new(&to, true).unwrap());
        assert_ne!(a.path, b.path, "two at the same time do not meet");
        fs::write(a.path.join("1.png"), "1").unwrap();
        fs::write(b.path.join("1.png"), "2").unwrap();
        drop(a);
        assert_eq!(b.finish(&[]).unwrap(), to);
        let c = Part::new(&to, true).unwrap();
        assert_eq!(c.finish(&[]).unwrap(), all.join("new/pictures 2"));
        assert_eq!(names(&all.join("new")), ["pictures", "pictures 2"]);
        fs::remove_dir_all(all).unwrap();
    }

    #[test]
    fn a_video_gives_its_files_a_name() {
        let h264 = |v: &str, size, several| name(v, size, several, Format::H264);
        assert_eq!(h264("Dusk Camp", [1920, 1080], false), "Dusk Camp.mp4");
        assert_eq!(h264("Dusk Camp", [1080, 1920], true), "Dusk Camp 9x16.mp4");
        assert_eq!(h264("a/b: c?.", [2584, 1080], true), "a b c 2584x1080.mp4");
        assert_eq!(h264(" . ", [2560, 1080], true), "video 21x9.mp4");
        assert_eq!(name("t", [640, 640], true, Format::Png), "t 1x1");
        assert_eq!(name("t", [640, 640], true, Format::Wav), "t.wav");
    }
}
