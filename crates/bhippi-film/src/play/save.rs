//! One picture of a film as a file.

use std::fs::OpenOptions;
use std::io::{Cursor, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_geom::CommandError;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use super::{Player, thread};
use crate::picture::Small;
use crate::reader::{Film, trouble};
use crate::talk::Say;

impl Player {
    /// The one that is seen now. The film is opened once more, by a thread of
    /// its own: what plays is not held up.
    pub(super) fn save(&self, to: PathBuf) {
        let s = self.all.lock();
        let Some(film) = s.film.clone() else { return };
        let at = s.seen.map_or(s.at, |seen| seen.film);
        let cut = s.draw.cut.clone();
        drop(s);
        let all = Arc::clone(&self.all);
        thread("save", move || {
            let small = match cut {
                Some(cut) => Ok(cut.best(at)),
                None => picture(&film.path, at),
            };
            let say = match small.and_then(|p| write(p, &to)) {
                Ok(to) => Say::Saved { to },
                Err(e) => Say::Unsaved { error: e.into() },
            };
            all.tell(film.number, say);
        });
    }
}

/// The picture of this moment, from the film itself.
fn picture(film: &Path, at: i64) -> Result<Small, CommandError> {
    let mut open = Film::open(film)?;
    let size = open.facts.size;
    let Some((_, picture)) = open.at(at)? else {
        let why = "There is no picture at this moment.";
        return Err(trouble("no_picture", film, why, "Try another one."));
    };
    Ok(picture.small(size))
}

/// Says what the file is called.
pub(crate) fn write(mut all: Small, to: &Path) -> Result<PathBuf, CommandError> {
    let kind = if all.clear {
        all.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        ExtendedColorType::Rgba8
    } else {
        all.bgra = all.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        ExtendedColorType::Rgb8
    };
    let no = |why: String| {
        let fix = "Is the folder still there, and may it be written to?";
        trouble("not_saved", to, format!("The picture could not be saved: {why}."), fix)
    };
    let mut png = Cursor::new(Vec::new());
    PngEncoder::new(&mut png)
        .write_image(&all.bgra, all.size[0], all.size[1], kind)
        .map_err(|e| no(e.to_string()))?;
    let stem = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for n in 1..1_000 {
        let to = if n == 1 { to.into() } else { to.with_file_name(format!("{stem} {n}.png")) };
        match OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut file) => {
                file.write_all(png.get_ref()).map_err(|e| no(e.to_string()))?;
                return Ok(to);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(no(e.to_string())),
        }
    }
    Err(no("there are a thousand of them by now".into()))
}
