//! The font library (`docs/ui-fixes-plan.md` U55): Google's open collection
//! in one compressed file, for every AI, in games, films and pages.
//!
//! - [`Pack`] opens the file and takes families out of it, each checked by
//!   its hash. `scripts/font-pack/build.py` writes it and says what is in it.
//! - [`find`] finds families by words such as "bold racing" or "horror".
//! - [`draw`] writes a line in a font, for pictures of what was found.

pub mod draw;
pub mod find;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The pack's name beside the app.
pub const FILE: &str = "bhippi-fonts.pack";
/// Another place for it, for tests and trials.
pub const PLACE: &str = "BHIPPI_FONTS";

const MAGIC: &[u8; 8] = b"BHFONTS1";
/// More than any index or family has; a broken file asks for no more memory.
const MOST: u64 = 64 << 20;

#[derive(Debug, Clone, Deserialize)]
pub struct FontFile {
    pub file: String,
    /// `normal` or `italic`.
    pub style: String,
    pub weight: u16,
    pub size: usize,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Family {
    pub name: String,
    /// sans serif, serif, display, handwriting, monospace.
    pub category: Vec<String>,
    /// What it is like, 25 to 100: futuristic, vintage, brush, pixel.
    pub tags: BTreeMap<String, u8>,
    pub scripts: Vec<String>,
    pub designer: String,
    pub licence: String,
    pub licence_file: String,
    #[serde(default)]
    licence_size: usize,
    /// What can be set freely, such as `wght` from 100 to 900.
    pub axes: BTreeMap<String, [f32; 2]>,
    pub files: Vec<FontFile>,
    /// Where it begins; `None` when it is only named, not in the pack.
    at: Option<u64>,
    #[serde(default)]
    packed: u64,
}

impl Family {
    pub fn is_here(&self) -> bool {
        self.at.is_some()
    }

    /// Lightest and boldest it can be.
    pub fn weights(&self) -> [u16; 2] {
        if let Some([low, high]) = self.axes.get("wght") {
            return [*low as u16, *high as u16];
        }
        let all = self.files.iter().map(|f| f.weight);
        [all.clone().min().unwrap_or(400), all.max().unwrap_or(400)]
    }

    pub fn has_italic(&self) -> bool {
        self.files.iter().any(|f| f.style == "italic")
    }

    /// The upright file nearest to a weight.
    pub fn nearest(&self, weight: u16) -> usize {
        let far = |f: &FontFile| (f.style == "italic", f.weight.abs_diff(weight));
        (0..self.files.len()).min_by_key(|i| far(&self.files[*i])).unwrap_or(0)
    }
}

/// A family taken out of the pack.
pub struct Taken {
    /// Name and contents, in the order of [`Family::files`].
    pub files: Vec<(String, Vec<u8>)>,
    pub licence: (String, Vec<u8>),
}

#[derive(Deserialize)]
struct Index {
    families: Vec<Family>,
}

pub struct Pack {
    path: PathBuf,
    body: u64,
    pub families: Vec<Family>,
}

fn broken(what: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the font library is damaged: {what}"))
}

fn unpack(packed: &[u8]) -> io::Result<Vec<u8>> {
    let reader = ruzstd::decoding::StreamingDecoder::new(packed).map_err(broken)?;
    let mut out = Vec::new();
    reader.take(MOST).read_to_end(&mut out)?;
    Ok(out)
}

/// A file name and nothing more: no folder, no way up.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.starts_with('.')
}

impl Pack {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let mut head = [0; 12];
        file.read_exact(&mut head)?;
        if &head[..8] != MAGIC {
            return Err(broken("it begins with something else"));
        }
        let long = u32::from_le_bytes([head[8], head[9], head[10], head[11]]) as u64;
        if long > MOST {
            return Err(broken("its index is too long"));
        }
        let mut index = vec![0; long as usize];
        file.read_exact(&mut index)?;
        let Index { families } = serde_json::from_slice(&unpack(&index)?).map_err(broken)?;
        let names = families.iter().flat_map(|f| {
            f.files.iter().map(|one| &one.file).chain(std::iter::once(&f.licence_file))
        });
        if let Some(bad) = names.into_iter().find(|n| !plain(n)) {
            return Err(broken(format!("a file is called {bad}")));
        }
        Ok(Self { path: path.to_path_buf(), body: 12 + long, families })
    }

    /// The app's own, opened once. `None` when it is not there.
    pub fn own() -> Option<&'static Self> {
        static OWN: OnceLock<Pack> = OnceLock::new();
        if let Some(pack) = OWN.get() {
            return Some(pack);
        }
        let beside = || Some(std::env::current_exe().ok()?.parent()?.join(FILE));
        let path = std::env::var_os(PLACE).map(PathBuf::from).or_else(beside)?;
        let pack = Self::open(&path).ok()?;
        Some(OWN.get_or_init(|| pack))
    }

    /// The family of this name, however it is written.
    pub fn family(&self, name: &str) -> Option<&Family> {
        let same = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let wanted = same(name);
        self.families.iter().find(|f| same(&f.name) == wanted)
    }

    pub fn take(&self, family: &Family) -> io::Result<Taken> {
        let Some(at) = family.at else {
            let why = format!("{} is too large for the font library", family.name);
            return Err(io::Error::new(io::ErrorKind::NotFound, why));
        };
        if family.packed > MOST {
            return Err(broken("a family is too long"));
        }
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.body + at))?;
        let mut packed = vec![0; family.packed as usize];
        file.read_exact(&mut packed)?;
        let all = unpack(&packed)?;
        let mut rest = all.as_slice();
        let mut cut = |size: usize| {
            let (one, after) =
                rest.split_at_checked(size).ok_or_else(|| broken("a family is short"))?;
            rest = after;
            Ok::<_, io::Error>(one.to_vec())
        };
        let mut files = Vec::new();
        for f in &family.files {
            let one = cut(f.size)?;
            let hash: String = Sha256::digest(&one).iter().map(|b| format!("{b:02x}")).collect();
            if hash != f.sha256 {
                return Err(broken(format!("{} is not as it was", f.file)));
            }
            files.push((f.file.clone(), one));
        }
        Ok(Taken { files, licence: (family.licence_file.clone(), cut(family.licence_size)?) })
    }
}

#[cfg(test)]
mod tests;
