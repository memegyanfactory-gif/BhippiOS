//! Where copies are kept: one folder for each source, found by what the
//! source is, not by where it lies. A film that was moved or renamed still
//! has its copy; one that was changed gets a new one.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::reader::Facts;

/// Another number makes every copy anew.
const VERSION: u64 = 1;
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
    source: PathBuf,
    facts: Facts,
}

impl Cache {
    pub fn new(root: impl Into<PathBuf>, limit: u64) -> Self {
        Self { root: root.into(), limit }
    }

    /// The place for this source. Reads a little of it.
    pub fn entry(&self, source: &Path) -> io::Result<Entry> {
        Ok(Entry { folder: self.root.join(format!("{:016x}", which(source)?)) })
    }

    /// Takes away what was not used for longest until the rest fits, and what
    /// was left behind half-made. Gives back how many bytes became free.
    pub fn clean(&self) -> u64 {
        let Ok(all) = fs::read_dir(&self.root) else { return 0 };
        let mut all: Vec<(SystemTime, u64, PathBuf)> = all
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && is_ours(&e.path()))
            .map(|e| {
                let (used, size) = weigh(&e.path());
                (used, size, e.path())
            })
            .collect();
        all.sort();
        let (mut sum, mut freed) = (all.iter().map(|a| a.1).sum::<u64>(), 0);
        for (_, size, folder) in all {
            if sum <= self.limit {
                break;
            }
            if fs::remove_dir_all(folder).is_ok() {
                (sum, freed) = (sum - size, freed + size);
            }
        }
        freed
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
    pub fn pictures(&self) -> PathBuf {
        self.folder.join("pictures.film")
    }

    pub fn thumbs(&self) -> PathBuf {
        self.folder.join("thumbs.film")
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
        self.begin()?;
        let note = Note { source: source.to_path_buf(), facts: facts.clone() };
        let text = serde_json::to_vec_pretty(&note).map_err(io::Error::other)?;
        // Never half a note: another one may be reading.
        let part = self.folder.join(format!("{NOTE}.{}.part", std::process::id()));
        fs::write(&part, text)?;
        fs::rename(part, self.folder.join(NOTE))
    }

    pub fn facts(&self) -> Option<Facts> {
        let text = fs::read(self.folder.join(NOTE)).ok()?;
        serde_json::from_slice::<Note>(&text).ok().map(|n| n.facts)
    }

    /// Says that it is needed, so that it is not among the first to go.
    pub fn used(&self) {
        if let Ok(f) = File::options().append(true).open(self.folder.join(NOTE)) {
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
