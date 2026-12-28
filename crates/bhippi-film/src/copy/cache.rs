//! Where copies are kept: one folder for each source, found by what the
//! source is, not by where it lies. A film that was moved or renamed still
//! has its copy; one that was changed gets a new one.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::strip::Whole;
use crate::reader::Facts;

/// Another number makes every copy anew, and the ones there are go.
const VERSION: u64 = 2;
/// What nobody needed for so long goes. It is made again when it is needed.
pub(crate) const AGE: Duration = Duration::from_secs(14 * 24 * 3_600);
/// Being needed is noted once in so long.
const AGAIN: Duration = Duration::from_secs(600);
/// So much from both ends says which file it is.
const ENDS: u64 = 1 << 16;
const NOTE: &str = "about.json";

/// All copies of a project, or of a user without one.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
    /// Bytes they may take together.
    limit: u64,
}

/// What is kept of one source. Any part may not be there yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    folder: PathBuf,
}

/// Written beside the copies, for whoever looks into the folder.
#[derive(Serialize, Deserialize)]
struct Note {
    /// The [`VERSION`] of Bhippi's copies it stands beside.
    #[serde(default)]
    version: u64,
    source: PathBuf,
    facts: Facts,
    /// The best of its looks.
    #[serde(default)]
    poster: usize,
}

impl Cache {
    pub fn new(root: impl Into<PathBuf>, limit: u64) -> Self {
        Self { root: root.into(), limit }
    }

    /// The place for this source. Reads a little of it.
    pub fn entry(&self, source: &Path) -> io::Result<Entry> {
        Ok(Entry { folder: self.root.join(format!("{:016x}", which(source)?)) })
    }

    /// The place with this [`key`](Entry::key): for who remembered it, and
    /// need not open the source.
    pub fn kept(&self, key: &str) -> Option<Entry> {
        let folder = self.root.join(key);
        is_ours(&folder).then_some(Entry { folder })
    }

    /// Takes away what nobody used for two weeks, what an older Bhippi made
    /// and what was left behind half-made; then what was not used for longest
    /// until the rest fits. Gives back how many bytes became free.
    pub fn clean(&self) -> u64 {
        let mut all: Vec<(SystemTime, u64, Entry)> = self
            .all()
            .map(|e| {
                let (used, size) = weigh(&e.folder);
                (used, size, e)
            })
            .collect();
        all.sort_by_key(|a| a.0);
        let (mut sum, mut freed) = (all.iter().map(|a| a.1).sum::<u64>(), 0);
        for (used, size, entry) in all {
            let old = used.elapsed().is_ok_and(|t| t > AGE);
            let other = || entry.noted().is_some_and(|n| n.version != VERSION);
            if (sum > self.limit || old || other()) && fs::remove_dir_all(&entry.folder).is_ok() {
                (sum, freed) = (sum - size, freed + size);
            }
        }
        freed
    }

    fn all(&self) -> impl Iterator<Item = Entry> {
        let all = fs::read_dir(&self.root).into_iter().flatten().flatten();
        let ours = |e: &fs::DirEntry| e.file_type().is_ok_and(|t| t.is_dir()) && is_ours(&e.path());
        all.filter(ours).map(|e| Entry { folder: e.path() })
    }

    /// The bytes all of it takes.
    pub fn size(&self) -> u64 {
        self.all().map(|e| weigh(&e.folder).1).sum()
    }

    /// Takes everything away but these.
    pub fn clear(&self, but: &[Entry]) {
        for entry in self.all().filter(|e| !but.contains(e)) {
            let _ = fs::remove_dir_all(&entry.folder);
        }
    }
}

/// A folder this module made: sixteen hexadecimal digits and nothing else.
fn is_ours(folder: &Path) -> bool {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// When it was last used and how much it takes. Half-made files nobody has
/// touched for an hour go at once.
fn weigh(folder: &Path) -> (SystemTime, u64) {
    let (mut used, mut size) = (UNIX_EPOCH, 0);
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        let changed = m.modified().unwrap_or(UNIX_EPOCH);
        let old = changed.elapsed().is_ok_and(|t| t > Duration::from_secs(3_600));
        if old && e.path().extension().is_some_and(|x| x == "part") {
            let _ = fs::remove_file(e.path());
            continue;
        }
        (used, size) = (used.max(changed), size + m.len());
    }
    (used, size)
}

impl Entry {
    /// Which source it belongs to. Another one as soon as that is changed.
    pub fn key(&self) -> String {
        self.folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub fn pictures(&self) -> PathBuf {
        self.folder.join("pictures.film")
    }

    pub fn thumbs(&self) -> PathBuf {
        self.folder.join("thumbs.film")
    }

    /// A few pictures of all of it, a little larger.
    pub fn looks(&self) -> PathBuf {
        self.folder.join("looks.film")
    }

    pub fn sound(&self) -> PathBuf {
        self.folder.join("sound.tape")
    }

    pub fn waves(&self) -> PathBuf {
        self.folder.join("waves.tape")
    }

    pub(super) fn begin(&self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)
    }

    /// Notes what is in the source, so that it need not be opened again.
    pub fn note(&self, source: &Path, facts: &Facts) -> io::Result<()> {
        self.note_poster(source, facts, self.poster())
    }

    /// The same, and which of its looks is the best.
    pub(super) fn note_poster(
        &self,
        source: &Path,
        facts: &Facts,
        poster: usize,
    ) -> io::Result<()> {
        self.begin()?;
        let (source, facts) = (source.to_path_buf(), facts.clone());
        let note = Note { version: VERSION, source, facts, poster };
        let text = serde_json::to_vec_pretty(&note).map_err(io::Error::other)?;
        // Never half a note: another one may be reading.
        let mut to = Whole::new(&self.folder.join(NOTE))?;
        to.write(&text)?;
        to.finish(None)
    }

    fn noted(&self) -> Option<Note> {
        serde_json::from_slice(&fs::read(self.folder.join(NOTE)).ok()?).ok()
    }

    pub fn facts(&self) -> Option<Facts> {
        self.noted().map(|n| n.facts)
    }

    /// Which of its [`looks`](Self::looks) stands for the film.
    pub fn poster(&self) -> usize {
        self.noted().map_or(0, |n| n.poster)
    }

    /// Says that it is needed, so that it is not among the first to go.
    pub fn used(&self) {
        let Ok(f) = File::options().append(true).open(self.folder.join(NOTE)) else { return };
        let last = f.metadata().and_then(|m| m.modified()).ok();
        if last.and_then(|t| t.elapsed().ok()).is_none_or(|t| t > AGAIN) {
            let _ = f.set_modified(SystemTime::now());
        }
    }
}

/// A number for what is in the file: its length, when it was changed, and
/// both its ends.
fn which(source: &Path) -> io::Result<u64> {
    let mut file = File::open(source)?;
    let m = file.metadata()?;
    let changed = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let mut sum = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |b: &[u8]| {
        // FNV-1a: the same number on every computer and with every compiler.
        b.iter().for_each(|b| sum = (sum ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    };
    for n in [VERSION, m.len(), changed.map_or(0, |t| t.as_secs())] {
        add(&n.to_le_bytes());
    }
    let mut b = Vec::new();
    (&mut file).take(ENDS).read_to_end(&mut b)?;
    if m.len() > ENDS {
        file.seek(SeekFrom::Start(m.len().saturating_sub(ENDS).max(ENDS)))?;
        file.take(ENDS).read_to_end(&mut b)?;
    }
    add(&b);
    Ok(sum)
}
