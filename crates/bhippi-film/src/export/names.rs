//! Names of finished files. Nothing is ever written over, and as long as a
//! file is not whole it has another name.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bhippi_video::seen::same_shape;
use bhippi_video::table::SHAPES;

use super::Format;

/// So often a number is tried.
const MOST: u32 = 10_000;
/// What the name of something ends with that is not whole.
const PART: &str = ".part";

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

/// `trailer.mp4`, then `trailer 2.mp4`. What follows a dot in the name of a
/// folder is no ending.
fn numbered(to: &Path, n: u32, folder: bool) -> PathBuf {
    if n < 2 {
        return to.into();
    }
    let (name, ending) =
        if folder { (to.file_name(), None) } else { (to.file_stem(), to.extension()) };
    let mut name = name.unwrap_or_default().to_os_string();
    name.push(format!(" {n}"));
    if let Some(ending) = ending {
        name.push(".");
        name.push(ending);
    }
    to.with_file_name(name)
}

/// Where the subtitles of a file lie.
fn beside(to: &Path, folder: bool) -> PathBuf {
    let name = if folder { to.file_name() } else { to.file_stem() };
    let mut name = name.unwrap_or_default().to_os_string();
    name.push(".srt");
    to.with_file_name(name)
}

/// The name of something that is not whole: with the number of this process
/// and one of its own behind it, so nobody else has it.
fn part(to: &Path) -> PathBuf {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let mut name: OsString = to.file_name().unwrap_or_default().into();
    let n = NUMBER.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{}-{n}{PART}", std::process::id()));
    to.with_file_name(name)
}

/// Removes parts of this file whose process is gone. It had no time to do it
/// itself.
pub fn clean(to: &Path) {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    remove(to.parent().unwrap_or(to), |of| of == name);
}

/// The same for every file in this folder, which is for exports only.
pub fn tidy(folder: &Path) {
    remove(folder, |_| true);
}

fn remove(folder: &Path, which: impl Fn(&str) -> bool) {
    let of = |part: &str| -> Option<u32> {
        let (name, numbers) = part.strip_suffix(PART)?.rsplit_once('.')?;
        let (process, n) = numbers.split_once('-')?;
        (which(name) && n.parse::<u32>().is_ok()).then(|| process.parse().ok())?
    };
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        if of(&e.file_name().to_string_lossy()).is_some_and(|p| !lives(p)) {
            let folder = e.file_type().is_ok_and(|t| t.is_dir());
            let _ = if folder { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
        }
    }
}

/// Whether there is a process with this number.
#[cfg(windows)]
fn lives(process: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, E_INVALIDARG, STILL_ACTIVE};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is our own and closed again.
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) {
            Ok(handle) => {
                let mut code = 0;
                let known = GetExitCodeProcess(handle, &mut code).is_ok();
                let _ = CloseHandle(handle);
                !known || code == STILL_ACTIVE.0 as u32
            }
            // That is what it says when there is none with this number.
            Err(e) => e.code() != E_INVALIDARG,
        }
    }
}

/// Nobody knows it here: then its part stays.
#[cfg(not(windows))]
fn lives(_: u32) -> bool {
    true
}

/// Gives a finished file, or folder, its name. While somebody else looks at
/// it, a virus scanner for instance, Windows refuses: a little later it works.
pub fn put(part: &Path, to: &Path) -> io::Result<()> {
    let mut wait = 1;
    loop {
        let done = fs::rename(part, to);
        let Err(e) = &done else { return done };
        // The place of a folder that is there is never taken.
        let refused = cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && !to.is_dir();
        if !refused || wait > 256 {
            return done;
        }
        std::thread::sleep(Duration::from_millis(wait));
        wait *= 2;
    }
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
        clean(to);
        let path = part(to);
        if folder {
            fs::create_dir(&path)?;
        } else {
            OpenOptions::new().write(true).create_new(true).open(&path)?;
        }
        Ok(Self { path, to: to.into(), folder, finished: false })
    }

    /// All of it is there: it gets its name, or the next one that is free.
    /// `words` are subtitles that will lie beside it, with the same name.
    pub fn finish(mut self, words: Option<&str>) -> io::Result<(PathBuf, Option<PathBuf>)> {
        for n in 1..MOST {
            let to = numbered(&self.to, n, self.folder);
            let srt = words.map(|_| beside(&to, self.folder));
            // A folder never takes the place of another one, and of a file
            // whoever makes the name first has it.
            let mut mine = Mine(Vec::new());
            let file = (!self.folder).then_some(&to);
            let taken = self.folder && to.exists();
            if taken || !mine.take(file.into_iter().chain(&srt))? {
                continue;
            }
            for (srt, words) in srt.iter().zip(words) {
                fs::write(srt, words)?;
            }
            match put(&self.path, &to) {
                Ok(()) => {
                    mine.0.clear();
                    self.finished = true;
                    return Ok((to, srt));
                }
                // Another one was made in this very moment.
                Err(_) if self.folder && to.exists() => {}
                Err(e) => return Err(e),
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

/// Names nobody else can have any more: empty files. They go with this.
struct Mine(Vec<PathBuf>);

impl Mine {
    /// False: one of them is somebody else's.
    fn take<'a>(&mut self, all: impl Iterator<Item = &'a PathBuf>) -> io::Result<bool> {
        for path in all {
            if !reserve(path)? {
                return Ok(false);
            }
            self.0.push(path.clone());
        }
        Ok(true)
    }
}

impl Drop for Mine {
    fn drop(&mut self) {
        self.0.iter().for_each(|path| drop(fs::remove_file(path)));
    }
}

/// Makes an empty file with this name, unless there is one.
fn reserve(path: &Path) -> io::Result<bool> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        // Where a folder has the name of a file Windows says something else.
        Err(e) if e.kind() == ErrorKind::PermissionDenied && path.exists() => Ok(false),
        Err(e) => Err(e),
    }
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
        let make = |what: &str, words: Option<&str>| {
            let part = Part::new(&to, false).unwrap();
            fs::write(&part.path, what).unwrap();
            part.finish(words).unwrap()
        };
        assert_eq!(make("two", None), (all.join("trailer 16x9 2.mp4"), None));
        // Its subtitles would write over others there.
        let (four, srt) = make("four", Some("said"));
        assert_eq!(four, all.join("trailer 16x9 4.mp4"));
        assert_eq!(srt, Some(all.join("trailer 16x9 4.srt")));
        assert_eq!(make("three", None).0, all.join("trailer 16x9 3.mp4"));
        let read = |p: &Path| fs::read_to_string(p).unwrap();
        assert_eq!((read(&to), read(&four), read(&srt.unwrap())), three("mine", "four", "said"));
        assert_eq!(read(&all.join("trailer 16x9 3.srt")), "words");
        assert_eq!(names(&all).len(), 6, "no part is left: {:?}", names(&all));
        fs::remove_dir_all(all).unwrap();
    }

    fn three(a: &str, b: &str, c: &str) -> (String, String, String) {
        (a.into(), b.into(), c.into())
    }

    #[test]
    fn many_that_end_at_once_have_names_of_their_own() {
        let all = folder("many");
        for (round, folder) in [true, false].into_iter().cycle().take(20).enumerate() {
            let to = all.join(format!("{round}/v1.2"));
            let parts: Vec<Part> = (0..8).map(|_| Part::new(&to, folder).unwrap()).collect();
            let begin = std::sync::Barrier::new(parts.len());
            let run = |(i, part): (usize, Part)| {
                let file = if folder { part.path.join("1.png") } else { part.path.clone() };
                fs::write(file, i.to_string()).unwrap();
                begin.wait();
                let words = i.to_string();
                let (to, srt) = part.finish((i % 2 == 0).then_some(&*words)).unwrap();
                let file = if folder { to.join("1.png") } else { to.clone() };
                for path in std::iter::once(file).chain(srt) {
                    assert_eq!(fs::read_to_string(&path).unwrap(), words, "{path:?}");
                }
                to
            };
            let ended: Vec<PathBuf> = std::thread::scope(|s| {
                let run = &run;
                let all = parts.into_iter().enumerate().map(|p| s.spawn(move || run(p)));
                all.collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect()
            });
            let there = names(to.parent().unwrap());
            assert_eq!(there.len(), 8 + 4, "{there:?}");
            assert!(ended.contains(&to), "{ended:?}");
            // What comes after the dot is an ending or belongs to the name.
            let second = if folder { "v1.2 2" } else { "v1 2.2" };
            assert!(there.iter().any(|n| n == second), "{there:?}");
        }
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
        assert_eq!(b.finish(None).unwrap().0, to);
        let c = Part::new(&to, true).unwrap();
        assert_eq!(c.finish(None).unwrap().0, all.join("new/pictures 2"));
        assert_eq!(names(&all.join("new")), ["pictures", "pictures 2"]);
        fs::remove_dir_all(all).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn what_a_dead_process_left_goes() {
        let all = folder("dead");
        let mut gone = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        let dead = gone.id();
        gone.wait().unwrap();
        assert!(lives(std::process::id()) && !lives(dead));
        let mine = std::process::id();
        for name in [
            format!("a.mp4.{dead}-7.part"),
            // Of somebody who lives, of another file, or none of ours at all.
            format!("a.mp4.{mine}-9999.part"),
            format!("b.mp4.{dead}-7.part"),
            "a.mp4.part".into(),
            "a.mp4.x-1.part".into(),
        ] {
            fs::write(all.join(name), "half").unwrap();
        }
        fs::create_dir(all.join(format!("a.mp4.{dead}-8.part"))).unwrap();
        drop(Part::new(&all.join("a.mp4"), false).unwrap());
        let left = names(&all);
        assert_eq!(left.len(), 4, "{left:?}");
        assert!(!left.iter().any(|n| n.starts_with(&format!("a.mp4.{dead}"))), "{left:?}");
        tidy(&all);
        let left = names(&all);
        assert_eq!(left.len(), 3, "{left:?}");
        assert!(!left.iter().any(|n| n.contains(&format!(".{dead}-"))), "{left:?}");
        fs::remove_dir_all(all).unwrap();
    }

    /// Windows says something else than that it is taken.
    #[test]
    fn a_folder_may_have_the_name_of_a_file() {
        let all = folder("folder");
        fs::create_dir(all.join("a.mp4")).unwrap();
        let part = Part::new(&all.join("a.mp4"), false).unwrap();
        assert_eq!(part.finish(None).unwrap().0, all.join("a 2.mp4"));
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

    #[cfg(windows)]
    #[test]
    fn it_waits_for_whoever_looks_at_the_file() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let all = folder("looks");
        // As long as this is there nobody may move or delete the file.
        let look = |path: &Path| OpenOptions::new().read(true).share_mode(1).open(path).unwrap();
        let begun = |name: &str| {
            let part = Part::new(&all.join(name), false).unwrap();
            fs::write(&part.path, "all of it").unwrap();
            let looks = look(&part.path);
            (part, looks)
        };
        let (part, looks) = begun("a.mp4");
        let done = std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                drop(looks);
            });
            part.finish(None)
        });
        assert_eq!(done.unwrap().0, all.join("a.mp4"));
        assert_eq!(fs::read(all.join("a.mp4")).unwrap(), b"all of it");
        // Not for ever, and then there is no file with that name.
        let (part, looks) = begun("b.mp4");
        assert!(part.finish(None).is_err());
        assert!(!all.join("b.mp4").exists());
        drop(looks);
        let _ = fs::remove_dir_all(&all);
    }
}
