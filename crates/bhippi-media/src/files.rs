//! Which files a chat may read and write, and reading and writing pictures.
//!
//! Read: the chat's folder and what is attached to the chat; a chat that may
//! use the whole computer (mode Bypass) also reads elsewhere on it. Written:
//! only in the folder, or elsewhere in Bypass, and nothing at all in Plan
//! mode. Never network shares or devices, and never over a file these tools
//! did not make, unless the agent says `replace`.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use bhippi_draw::Pic;
use image::{DynamicImage, ImageDecoder as _, ImageReader, RgbaImage};

use crate::Problem;
use crate::clip::is_video;
use crate::decode::is_sound;

/// Longest side of a picture that is read.
const SIDE: u32 = 16_384;
/// Most pixels of a picture that is read.
const PIXELS: u64 = 120 << 20;

/// Files these tools wrote while the app runs, and how they left them: as long
/// as nobody changed one, they may write it again.
static MADE: Mutex<BTreeMap<PathBuf, Left>> = Mutex::new(BTreeMap::new());

type Left = (u64, Option<SystemTime>);

fn left(path: &Path) -> Option<Left> {
    path.metadata().ok().map(|m| (m.len(), m.modified().ok()))
}

/// Where a chat may read and write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    /// The chat's folder; names of files count from here.
    pub folder: PathBuf,
    /// Files attached to the chat.
    pub attached: Vec<PathBuf>,
    /// The chat may use the whole computer.
    pub open: bool,
    /// The chat plans: it looks, and writes nothing.
    pub look_only: bool,
}

fn shared(path: &Path) -> bool {
    #[cfg(windows)]
    if let Some(Component::Prefix(p)) = path.components().next() {
        use std::path::Prefix::{Disk, VerbatimDisk};
        return !matches!(p.kind(), Disk(_) | VerbatimDisk(_));
    }
    let _ = path;
    false
}

/// The path without `\\?\`, as people and other programs write it.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC") => PathBuf::from(s),
        _ => path,
    }
}

/// Whether a name fits a pattern in which `*` stands for any letters.
fn like(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for part in middle {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// A name in pieces that sort as people count: words and numbers.
fn counted(name: &str) -> Vec<(String, u64)> {
    let mut out = vec![(String::new(), 0u64)];
    let mut digits = false;
    for c in name.to_lowercase().chars() {
        if digits && !c.is_ascii_digit() {
            out.push((String::new(), 0));
        }
        digits = c.is_ascii_digit();
        if let Some(last) = out.last_mut() {
            match c.to_digit(10) {
                Some(d) => last.1 = last.1.saturating_mul(10).saturating_add(u64::from(d)),
                None => last.0.push(c),
            }
        }
    }
    out
}

impl Place {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into(), ..Self::default() }
    }

    fn within(&self, path: &Path) -> bool {
        self.open || self.folder.canonicalize().is_ok_and(|f| path.starts_with(f))
    }

    /// A file to read.
    pub fn read(&self, name: &str) -> Result<PathBuf, Problem> {
        self.real(name, Path::is_file).map(plain)
    }

    /// Pictures in order: one file, all in a folder, or a pattern such as
    /// `walk/walk-*.png`. `walk` comes before `walk-2`, that before `walk-10`.
    pub fn row(&self, name: &str) -> Result<Vec<PathBuf>, Problem> {
        const KINDS: [&str; 7] = [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".jfif"];
        self.all(
            name,
            |file| KINDS.iter().any(|k| file.ends_with(k)),
            "pictures",
            "walk/walk-*.png",
        )
    }

    /// Sounds in order, given in the same ways; of a folder without any sound
    /// its films.
    pub fn sounds(&self, name: &str) -> Result<Vec<PathBuf>, Problem> {
        let of = |fits: fn(&str) -> bool| self.all(name, fits, "sounds", "takes/line1-*.wav");
        match of(is_sound) {
            Err(e) if e.code == "no_file" => of(is_video).map_err(|_| e),
            all => all,
        }
    }

    /// The files of a kind that a name, a folder or a pattern stands for.
    fn all(
        &self,
        name: &str,
        kind: impl Fn(&str) -> bool,
        what: &str,
        example: &str,
    ) -> Result<Vec<PathBuf>, Problem> {
        let name = name.trim().trim_end_matches(['/', '\\']);
        let (dir, ends) = match name.rsplit_once(['/', '\\']).unwrap_or((".", name)) {
            (dir, file) if file.contains('*') => (dir, Some(file.to_lowercase())),
            _ if self.folder.join(name).is_dir() => (name, None),
            _ => return self.read(name).map(|p| vec![p]),
        };
        let dir = self.real(dir, Path::is_dir)?;
        let fits = |file: &str| {
            let file = file.to_lowercase();
            kind(&file) && ends.as_deref().is_none_or(|e| like(e, &file))
        };
        let mut out: Vec<(Vec<(String, u64)>, PathBuf)> = std::fs::read_dir(&dir)
            .map_err(|e| Problem::new("no_file", format!("{name}: {e}."), ""))?
            .filter_map(Result::ok)
            .filter(|f| f.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|f| Some((f.file_name().to_str()?.to_string(), f.path())))
            .filter(|(n, _)| fits(n))
            .map(|(n, p)| (counted(n.rsplit_once('.').map_or(&n, |n| n.0)), plain(p)))
            .collect();
        out.sort();
        if out.is_empty() {
            return Err(Problem::new(
                "no_file",
                format!("There are no {what} in {name}."),
                format!("Give a folder with {what}, or a pattern such as {example}."),
            ));
        }
        Ok(out.into_iter().map(|o| o.1).collect())
    }

    /// Where a name leads, when this chat may look there.
    fn real(&self, name: &str, want: fn(&Path) -> bool) -> Result<PathBuf, Problem> {
        let asked = self.folder.join(name.trim());
        if shared(&asked) {
            return Err(Problem::new(
                "not_local",
                format!("{name} is on a network share or a device."),
                "Copy it into this chat's folder first.",
            ));
        }
        let real = asked.canonicalize().ok().filter(|p| want(p)).ok_or_else(|| {
            Problem::new(
                "no_file",
                format!("There is no file {name}."),
                "Give a path from this chat's folder, such as pictures/room.png, or a full path.",
            )
        })?;
        let given = || self.attached.iter().any(|a| a.canonicalize().is_ok_and(|a| a == real));
        if shared(&real) || !(self.within(&real) || given()) {
            return Err(Problem::new(
                "outside",
                format!("{name} is outside this chat's folder and not attached to it."),
                "Copy it into the folder, or ask the user to attach it.",
            ));
        }
        Ok(real)
    }

    /// A file to write, its folder made; `ends` lists the endings it may have.
    pub fn write(&self, name: &str, ends: &[&str], replace: bool) -> Result<PathBuf, Problem> {
        let name = name.trim();
        if self.look_only {
            return Err(Problem::new(
                "plan_mode",
                format!("{name} is not written: this chat is in Plan mode."),
                "Leave out what is to be saved; looking and measuring work. Or ask the user for another mode.",
            ));
        }
        let asked = self.folder.join(name);
        let fits = |e: &&str| name.to_lowercase().ends_with(*e) && name.len() > e.len();
        if !ends.iter().any(fits) {
            return Err(Problem::new(
                "bad_name",
                format!("{name} must end in {}.", ends.join(" or ")),
                format!("Use a name such as out/result{}.", ends.first().unwrap_or(&"")),
            ));
        }
        let up = |c: Component| matches!(c, Component::ParentDir);
        if shared(&asked) || (Path::new(name).components().any(up) && !self.open) {
            return Err(self.not_here(name));
        }
        // The nearest folder that exists says where this really is.
        let mut there = asked.parent();
        while let Some(p) = there.filter(|p| !p.exists()) {
            there = p.parent();
        }
        let real = there.and_then(|p| p.canonicalize().ok());
        if real.is_none_or(|p| shared(&p) || !self.within(&p)) {
            return Err(self.not_here(name));
        }
        let failed = |e: std::io::Error| Problem::new("write_failed", format!("{name}: {e}."), "");
        let dir = asked.parent().unwrap_or(&self.folder);
        std::fs::create_dir_all(dir).map_err(failed)?;
        let file = asked.file_name().unwrap_or_default();
        let path = dir.canonicalize().map_err(failed)?.join(file);
        // A link here could lead anywhere.
        if path.is_symlink() || path.is_dir() {
            return Err(self.not_here(name));
        }
        let made = || {
            let made = MADE.lock().unwrap_or_else(|e| e.into_inner());
            made.get(&path).copied() == left(&path)
        };
        if path.exists() && !replace && !made() {
            return Err(Problem::new(
                "file_exists",
                format!(
                    "There is already a file {name} that these tools did not make, or that was changed since."
                ),
                "Use another name, or replace=true when it may be lost.",
            ));
        }
        Ok(path)
    }

    fn not_here(&self, name: &str) -> Problem {
        Problem::new(
            "outside",
            format!("{name} is outside this chat's folder."),
            "Write inside the folder, such as out/result.png.",
        )
    }

    /// How a file is named to the agent: from the folder when it is in it.
    pub fn named(&self, path: &Path) -> String {
        let here = self.folder.canonicalize().ok();
        let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let short = here.and_then(|h| real.strip_prefix(h).ok().map(Path::to_path_buf));
        short.unwrap_or_else(|| plain(real)).to_string_lossy().replace('\\', "/")
    }
}

/// Writes a file and remembers that it may be written again.
pub fn store(path: &Path, bytes: &[u8]) -> Result<(), Problem> {
    kept(path, std::fs::write(path, bytes))
}

/// The same with a file that another program made, such as a film.
pub fn bring(from: &Path, to: &Path) -> Result<(), Problem> {
    kept(to, std::fs::copy(from, to).map(drop))
}

fn kept(path: &Path, how: std::io::Result<()>) -> Result<(), Problem> {
    how.map_err(|e| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Problem::new("write_failed", format!("{name} cannot be written: {e}."), "Is it open?")
    })?;
    if let Some(l) = left(path) {
        MADE.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), l);
    }
    Ok(())
}

pub fn png(p: &Pic) -> Result<Vec<u8>, Problem> {
    bhippi_draw::sheet::png(p).map_err(|e| Problem::new("write_failed", e, ""))
}

/// One picture of many, as a film in a folder has them: packed in a twentieth
/// of the time, to about the same size.
pub fn frame(p: &Pic) -> Result<Vec<u8>, Problem> {
    use image::ImageEncoder as _;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(p.px.as_flattened(), p.w as u32, p.h as u32, image::ExtendedColorType::Rgba8)
        .map_err(|e| Problem::new("write_failed", e.to_string(), ""))?;
    Ok(out)
}

/// A picture as it is sent in an answer, and what kind of file that is. PNG,
/// so that lines and letters stay sharp; a large one without holes as JPEG.
pub fn sent(p: &Pic) -> Result<(Vec<u8>, &'static str), Problem> {
    const LARGE: usize = 700 << 10;
    let whole = png(p)?;
    if whole.len() <= LARGE || p.px.iter().any(|c| c[3] < 255) {
        return Ok((whole, "image/png"));
    }
    let rgb = p.px.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut out = Vec::new();
    let made = image::RgbImage::from_raw(p.w as u32, p.h as u32, rgb).map(|i| {
        let jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 93);
        i.write_with_encoder(jpeg)
    });
    Ok(if matches!(made, Some(Ok(()))) { (out, "image/jpeg") } else { (whole, "image/png") })
}

/// Reads a picture as it is meant to be seen: turned as the camera says, the
/// first frame of a moving one.
pub fn picture(path: &Path) -> Result<Pic, Problem> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let bad = |e: String| {
        Problem::new(
            "bad_picture",
            format!("{name} cannot be read as a picture: {e}."),
            "Use a PNG, JPEG, WebP, GIF or BMP file.",
        )
    };
    let reader = ImageReader::open(path).and_then(ImageReader::with_guessed_format);
    let mut decoder =
        reader.map_err(|e| bad(e.to_string()))?.into_decoder().map_err(|e| bad(e.to_string()))?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > SIDE || h > SIDE || u64::from(w) * u64::from(h) > PIXELS {
        return Err(Problem::new(
            "too_big",
            format!("{name} has {w} by {h} pixels."),
            "Make it smaller first; 16384 on a side and 120 million pixels are the most.",
        ));
    }
    let turned = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| bad(e.to_string()))?;
    if let Some(o) = turned {
        img.apply_orientation(o);
    }
    Ok(from_image(img.into_rgba8()))
}

pub fn from_image(img: RgbaImage) -> Pic {
    let (w, h) = img.dimensions();
    Pic { w: w as usize, h: h as usize, px: img.into_raw().as_chunks::<4>().0.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_come_in_the_order_people_count() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["walk-10.png", "walk-2.png", "walk-1.png", "walk.png", "run-3.png", "poses.json"]
        {
            std::fs::write(dir.path().join(n), "x").unwrap();
        }
        let place = Place::new(dir.path());
        let names = |of: &str| -> Vec<String> {
            let row = place.row(of).unwrap();
            row.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        let all = ["run-3.png", "walk.png", "walk-1.png", "walk-2.png", "walk-10.png"];
        assert_eq!(names("."), all);
        assert_eq!(names("walk-*.png"), ["walk-1.png", "walk-2.png", "walk-10.png"]);
        assert_eq!(names("*2*"), ["walk-2.png"]);
        assert_eq!(names("run-3.png"), ["run-3.png"]);
        assert_eq!(place.row("jump*").unwrap_err().code, "no_file");
        assert_eq!(place.sounds("walk").unwrap_err().code, "no_file", "pictures are no sounds");
        assert!(place.row("..").is_err(), "not the folder above");
    }

    #[test]
    fn a_chat_stays_in_its_folder() {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut place = Place::new(dir.path());
        let secret = other.path().join("a.png");
        std::fs::write(&secret, "x").unwrap();
        let full = secret.to_string_lossy().into_owned();
        assert_eq!(place.read("a.png").unwrap_err().code, "no_file");
        assert_eq!(place.read(&full).unwrap_err().code, "outside");
        assert_eq!(place.write(&full, &[".png"], false).unwrap_err().code, "outside");
        assert_eq!(place.write("../b.png", &[".png"], false).unwrap_err().code, "outside");
        assert_eq!(place.write("b.exe", &[".png"], false).unwrap_err().code, "bad_name");
        #[cfg(windows)]
        assert_eq!(place.read(r"\\server\share\a.png").unwrap_err().code, "not_local");
        // Attached files may be read, not written.
        place.attached.push(secret.clone());
        assert!(place.read(&full).is_ok());
        assert!(place.write(&full, &[".png"], true).is_err());
        // A chat that may use the whole computer does both.
        place.open = true;
        assert!(place.write(&full, &[".png"], true).is_ok());
    }

    #[test]
    fn only_its_own_files_are_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place::new(dir.path());
        let path = place.write("out/a.png", &[".png"], false).unwrap();
        store(&path, b"one").unwrap();
        let again = place.write("out/a.png", &[".png"], false).unwrap();
        store(&again, b"two").unwrap();
        assert_eq!(place.named(&again), "out/a.png");
        // A film that FFmpeg made elsewhere is one of its own as well.
        let made = dir.path().join("film.tmp");
        std::fs::write(&made, "film").unwrap();
        for _ in 0..2 {
            bring(&made, &place.write("out/a.mp4", &[".mp4"], false).unwrap()).unwrap();
        }
        std::fs::write(dir.path().join("mine.png"), "x").unwrap();
        assert_eq!(place.write("mine.png", &[".png"], false).unwrap_err().code, "file_exists");
        assert!(place.write("mine.png", &[".png"], true).is_ok());
    }
}
