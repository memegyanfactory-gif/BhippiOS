//! The files an export needs. Each is looked at once, by whoever needs it
//! first, and several at a time; one that is missing or cannot be read is
//! said with its name before anything is made. And they have to stay the same
//! until the end: a clip that is made anew in the middle must not be kept as
//! the old one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use bhippi_geom::CommandError;
use bhippi_video::doc::Source;
use bhippi_video::seen::Files;

use super::once::Once;
use super::pieces::{Key, Pieces};
use super::reads::Reads;
use crate::copy::{Cache, Entry};
use crate::reader::{By, Facts, Film, LARGE, is_sound, name_of, trouble};

/// One file as it was when it was needed first.
pub struct One {
    pub path: PathBuf,
    /// Another one for every other content.
    pub key: String,
    /// What is kept of it for editing: its sound may be there.
    pub entry: Entry,
    size: Option<[u32; 2]>,
    /// Nothing can be seen through it.
    solid: bool,
    stamp: Stamp,
}

type Stamp = (u64, Option<SystemTime>);

pub struct Known {
    base: PathBuf,
    /// From so many pixels on the graphics card looks at them.
    large: u64,
    cache: Cache,
    pieces: Arc<Pieces>,
    pub reads: Arc<Reads>,
    /// Not to be read: that ended badly before.
    without: Vec<PathBuf>,
    all: Once<String, Result<Arc<One>, CommandError>>,
}

fn stamp(path: &Path) -> std::io::Result<Stamp> {
    let about = path.metadata()?;
    Ok((about.len(), about.modified().ok()))
}

impl Known {
    /// `pieces`: what is found out is remembered there.
    pub fn new(base: &Path, cache: &Path, pieces: Arc<Pieces>, reads: Arc<Reads>) -> Self {
        let cache = Cache::new(cache, u64::MAX);
        let (large, without, all) = (u64::MAX, Vec::new(), Once::new());
        Self { base: base.into(), large, cache, pieces, reads, without, all }
    }

    /// These files cannot be read, and nobody tries.
    pub fn without(mut self, files: &[PathBuf]) -> Self {
        self.without = files.to_vec();
        self
    }

    pub fn use_chip(&mut self) {
        self.large = LARGE;
    }

    pub fn one(&self, source: &Source) -> Result<Arc<One>, CommandError> {
        let name = source.origin.path();
        // Asked for with every picture.
        if let Some(found) = self.all.all().get(name).and_then(|one| one.get()) {
            return found.clone();
        }
        self.all.get(name.into(), || self.look(&self.base.join(name), source).map(Arc::new))
    }

    fn look(&self, path: &Path, source: &Source) -> Result<One, CommandError> {
        let name = name_of(path);
        let gone = |_| {
            let fix = "Put it back, or another file in its place.";
            trouble("source_missing", path, format!("{name} is not there any more."), fix)
        };
        let no = |e: std::io::Error| {
            trouble("cannot_read", path, format!("{name} cannot be read: {e}."), "")
        };
        if self.without.iter().any(|w| w == path) {
            let message = format!("{name} cannot be read: its reader falls over.");
            return Err(trouble("broken_file", path, message, "Try to make the file anew."));
        }
        let stamp = stamp(path).map_err(gone)?;
        let entry = self.cache.entry(path).map_err(no)?;
        let key = entry.key();
        let facts = if source.has_picture() && !is_sound(path) {
            Some(self.facts(path, &entry)?)
        } else {
            None
        };
        let solid = |f: &Facts| f.by == By::Windows || matches!(&*f.codec, "JPEG" | "BMP");
        Ok(One {
            path: path.into(),
            key,
            size: facts.as_ref().map(|f| f.size),
            solid: facts.as_ref().is_some_and(solid),
            entry,
            stamp,
        })
    }

    /// What its copy says, or an earlier export, or the file itself.
    fn facts(&self, path: &Path, entry: &Entry) -> Result<Facts, CommandError> {
        let key = Key::of(&("facts", entry.key()));
        if let Some(facts) = entry.facts().or_else(|| self.pieces.about(key)) {
            return Ok(facts);
        }
        let _read = self.reads.one(path);
        #[cfg(test)]
        crate::host::deadly(path);
        let film = Film::open_with(path, &|f| f.size, self.large);
        let facts = film.map_err(|e| named(e, path))?.facts;
        // Without this the next export looks once more.
        let _ = self.pieces.put(key, &facts, &[]);
        Ok(facts)
    }

    /// Whether every file is what it was. The first that is not is said.
    pub fn same(&self) -> Result<(), CommandError> {
        let all: Vec<_> = self.all.all().values().filter_map(|one| one.get().cloned()).collect();
        for one in all.into_iter().flatten() {
            if stamp(&one.path).ok() != Some(one.stamp) {
                let message =
                    format!("{} changed in the middle of the export.", name_of(&one.path));
                let fix = "Export it again. What did not change is not made again.";
                return Err(trouble("source_changed", &one.path, message, fix));
            }
        }
        Ok(())
    }
}

/// With the name of the file: a video has many.
pub fn named(mut e: CommandError, path: &Path) -> CommandError {
    let name = name_of(path);
    if !e.message.contains(&name) {
        e.message = format!("{name}: {}", e.message);
    }
    e
}

impl Files for Known {
    fn is_solid(&self, source: &Source) -> bool {
        self.one(source).is_ok_and(|o| o.solid)
    }

    fn size(&self, source: &Source) -> Option<[u32; 2]> {
        self.one(source).ok().and_then(|o| o.size).or(source.facts.picture)
    }
}
