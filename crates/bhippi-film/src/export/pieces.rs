//! Finished pieces of films and of sounds, kept for the next export: what is
//! the same as before is not made again, and an export that was stopped, or
//! whose PC went dark, goes on where it was.
//!
//! Each is a file with the number of everything that is in it as its name.
//! A sum over all of it finds what a sudden end left half written.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::names::put;
use crate::copy::AGE;

const FOLDER: &str = "pieces";
const ENDING: &str = "piece";
const MARK: &[u8; 8] = b"BHPIECE1";
/// Mark, sums of what follows, how long the two parts are.
const HEAD: usize = 40;
/// Something half written belongs to nobody after so long.
const LEFT: Duration = Duration::from_secs(3_600);

/// What a piece is made of, as one number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(u128);

impl Key {
    pub fn of(what: &impl Hash) -> Self {
        let mut sum = Sum::default();
        sum.add(what);
        sum.key()
    }
}

/// Adds up what a piece is made of. The same in every run of the same
/// program.
pub struct Sum([DefaultHasher; 2]);

impl Default for Sum {
    fn default() -> Self {
        let mut two = [DefaultHasher::new(), DefaultHasher::new()];
        two[1].write_u8(1);
        Self(two)
    }
}

impl Sum {
    pub fn add(&mut self, what: &impl Hash) {
        self.0.iter_mut().for_each(|h| what.hash(h));
    }

    pub fn key(&self) -> Key {
        let [a, b] = [0, 1].map(|i| u128::from(self.0[i].finish()));
        Key(a << 64 | b)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", self.0)
    }
}

/// The folder they are in.
pub struct Pieces {
    folder: PathBuf,
    /// Those of this export stay, however full the folder is.
    used: Mutex<HashSet<Key>>,
}

impl Pieces {
    pub fn new(cache: &Path) -> Self {
        Self { folder: cache.join(FOLDER), used: Mutex::default() }
    }

    pub fn path(&self, key: Key) -> PathBuf {
        self.folder.join(format!("{key}.{ENDING}"))
    }

    /// A place for something that is needed only while it is made.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.{}.part", std::process::id()))
    }

    /// The folder is there.
    pub fn ready(&self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)
    }

    fn uses(&self, key: Key) {
        self.used.lock().unwrap_or_else(PoisonError::into_inner).insert(key);
    }

    /// What was written about it. None: it is not there, or not whole.
    pub fn about<T: DeserializeOwned>(&self, key: Key) -> Option<T> {
        self.uses(key);
        let mut file = File::open(self.path(key)).ok()?;
        let (_, about) = head(&mut file)?;
        serde_json::from_slice(&about).ok()
    }

    /// The rest of it, looked over on the way: it has to have this
    /// [`sum`], or somebody made it anew since it was looked at. None: it is
    /// damaged, and gone with this.
    pub fn data(&self, key: Key, want: u64) -> Option<Vec<u8>> {
        let path = self.path(key);
        let found = (|| {
            let mut file = File::open(&path).ok()?;
            let ([_, _, _, long], _) = head(&mut file)?;
            let mut data = vec![0; usize::try_from(long).ok()?];
            file.read_exact(&mut data).ok()?;
            (sum(&data) == want).then_some(data)
        })();
        if found.is_some() {
            // The oldest go first: this one is new again.
            let file = File::options().append(true).open(&path);
            let _ = file.and_then(|f| f.set_modified(SystemTime::now()));
        } else {
            let _ = fs::remove_file(&path);
        }
        found
    }

    pub fn put(&self, key: Key, about: &impl Serialize, data: &[u8]) -> io::Result<()> {
        // Two may write the same one at the same time.
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        self.uses(key);
        self.ready()?;
        let about = serde_json::to_vec(about)?;
        let to = self.path(key);
        let n = NUMBER.fetch_add(1, Ordering::Relaxed);
        let part = to.with_extension(format!("{}-{n}.part", std::process::id()));
        let write = || {
            let mut file = File::create(&part)?;
            file.write_all(MARK)?;
            for n in [sum(&about), sum(data), about.len() as u64, data.len() as u64] {
                file.write_all(&n.to_le_bytes())?;
            }
            file.write_all(&about)?;
            file.write_all(data)?;
            drop(file);
            put(&part, &to)
        };
        write().inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })
    }

    /// This one is of no use after all.
    pub fn remove(&self, key: Key) {
        let _ = fs::remove_file(self.path(key));
    }

    /// The bytes all of them take.
    pub fn size(&self) -> u64 {
        let all = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        all.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
    }

    /// Lets go what nobody needed for two weeks, and the oldest until all of
    /// them take no more than so many bytes.
    pub fn clean(&self, room: u64) {
        let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        let used: HashSet<PathBuf> = used.iter().map(|k| self.path(*k)).collect();
        let Ok(all) = fs::read_dir(&self.folder) else { return };
        let mut all: Vec<(SystemTime, u64, PathBuf)> = all
            .flatten()
            .filter_map(|e| {
                let about = e.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((about.modified().ok()?, about.len(), e.path()))
            })
            .collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut sum = 0;
        for (changed, bytes, path) in all {
            let ends = |e: &str| path.extension().is_some_and(|x| x == e);
            let old = changed.elapsed().is_ok_and(|t| t > LEFT);
            sum += bytes;
            let goes = if ends(ENDING) {
                let unused = changed.elapsed().is_ok_and(|t| t > AGE);
                (sum > room || unused) && !used.contains(&path)
            } else {
                ends("part") && old
            };
            if goes && fs::remove_file(&path).is_ok() {
                sum -= bytes;
            }
        }
    }
}

/// The numbers at the beginning, and what is written about it. None: that is
/// not what it was.
fn head(file: &mut File) -> Option<([u64; 4], Vec<u8>)> {
    let long = file.metadata().ok()?.len();
    let mut b = [0; HEAD];
    file.read_exact(&mut b).ok()?;
    let n = |i: usize| u64::from_le_bytes(std::array::from_fn(|k| b[8 + i * 8 + k]));
    let all = [n(0), n(1), n(2), n(3)];
    let whole = all[2].checked_add(all[3])?.checked_add(HEAD as u64)?;
    if &b[..8] != MARK || whole != long {
        return None;
    }
    let mut about = vec![0; usize::try_from(all[2]).ok()?];
    file.read_exact(&mut about).ok()?;
    (sum(&about) == all[0]).then_some((all, about))
}

/// Quick, and another one whenever anything in it is.
pub fn sum(all: &[u8]) -> u64 {
    const BY: u64 = 0x9e37_79b9_7f4a_7c15;
    let (eights, rest) = all.as_chunks::<8>();
    let mut h = BY ^ all.len() as u64;
    let mut add = |v: u64| h = (h ^ v).wrapping_mul(BY).rotate_left(29);
    eights.iter().for_each(|e| add(u64::from_le_bytes(*e)));
    rest.iter().for_each(|b| add(u64::from(*b)));
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let all = std::env::temp_dir().join(format!("bhippi-pieces-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&all);
        all
    }

    #[test]
    fn a_damaged_piece_is_not_used() {
        let all = folder("damaged");
        let pieces = Pieces::new(&all);
        let key = Key::of(&"one");
        assert_eq!(key.to_string().len(), 32);
        assert_eq!(key, Key::of(&"one"), "the same every time");
        assert!(pieces.about::<Vec<u32>>(key).is_none());
        let data: Vec<u8> = (0..100_001).map(|i| (i * 7 % 251) as u8).collect();
        let put = || pieces.put(key, &vec![1u32, 2, 3], &data).unwrap();
        put();
        assert_eq!(pieces.about::<Vec<u32>>(key).unwrap(), [1, 2, 3]);
        assert_eq!(pieces.data(key, sum(&data)).unwrap(), data);
        // What a power cut does: as long as it should be, the rest zeros.
        let path = pieces.path(key);
        let whole = fs::read(&path).unwrap();
        let mut cut = whole.clone();
        cut[60_000..].fill(0);
        fs::write(&path, &cut).unwrap();
        assert!(pieces.data(key, sum(&data)).is_none());
        assert!(!path.exists(), "it is made anew the next time");
        for n in [0, 20, 45, whole.len() - 1] {
            fs::write(&path, &whole[..n]).unwrap();
            assert!(pieces.about::<Vec<u32>>(key).is_none(), "{n}");
        }
        fs::write(&path, vec![0; whole.len()]).unwrap();
        assert!(pieces.about::<Vec<u32>>(key).is_none());
        put();
        assert!(pieces.data(key, sum(&data)).is_some());
        // Somebody made another one of it: what was known of it is not true.
        pieces.put(key, &vec![1u32], &data[1..]).unwrap();
        assert!(pieces.data(key, sum(&data)).is_none());
        fs::remove_dir_all(all).unwrap();
    }

    #[test]
    fn the_oldest_pieces_go_first() {
        let all = folder("oldest");
        let before = Pieces::new(&all);
        let keys: Vec<Key> = (0..6).map(|i| Key::of(&i)).collect();
        for (i, k) in keys.iter().enumerate() {
            before.put(*k, &i, &[7; 10_000]).unwrap();
            let file = File::options().append(true).open(before.path(*k)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(100 - i as u64)).unwrap();
        }
        // The next export needs the oldest one.
        let now = Pieces::new(&all);
        let first = now.data(keys[0], sum(&[7; 10_000]));
        assert!(first.is_some() && now.about::<usize>(keys[1]).is_some());
        let half = all.join("pieces/half.99.part");
        fs::write(&half, "x").unwrap();
        now.clean(35_000);
        let there: Vec<bool> = keys.iter().map(|k| now.path(*k).exists()).collect();
        assert_eq!(there, [true, true, false, false, true, true]);
        assert!(half.exists(), "somebody may be writing it");
        // Weeks later nobody goes on with that export.
        let file = File::options().append(true).open(before.path(keys[4])).unwrap();
        file.set_modified(SystemTime::now() - AGE * 2).unwrap();
        now.clean(35_000);
        assert!(!now.path(keys[4]).exists() && now.path(keys[5]).exists());
        assert!(now.size() > 30_000 && now.size() < 35_000);
        fs::remove_dir_all(all).unwrap();
    }
}
