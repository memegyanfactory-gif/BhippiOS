//! What a project's videos take on the disk beside themselves: the copies
//! that make them quick, and pieces of exports for the next one. All of it
//! can be made again, so what is not needed goes by itself.

use std::path::Path;

use crate::copy::{Cache, Entry};
use crate::export::ROOM;
use crate::export::pieces::Pieces;

/// The bytes it takes. Reads the folders.
pub fn size(folder: &Path) -> u64 {
    Cache::new(folder, u64::MAX).size() + Pieces::new(folder).size()
}

/// Lets go what nobody needed for weeks, what an older Bhippi made, and the
/// oldest copies until they take no more than so many bytes.
pub fn tidy(folder: &Path, limit: u64) {
    Cache::new(folder, limit).clean();
    Pieces::new(folder).clean(ROOM);
}

/// Everything goes but the copies of these files: somebody looks at them.
/// `pieces`: no export needs them now, so they go too.
pub fn clear<'a>(folder: &Path, but: impl Iterator<Item = &'a Path>, pieces: bool) {
    let cache = Cache::new(folder, u64::MAX);
    let but: Vec<Entry> = but.filter_map(|p| cache.entry(p).ok()).collect();
    cache.clear(&but);
    if pieces {
        Pieces::new(folder).clean(0);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::export::pieces::Key;

    #[test]
    fn all_of_it_is_counted_and_goes() {
        let all = std::env::temp_dir().join(format!("bhippi-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&all);
        let folder = all.join("cache");
        assert_eq!(size(&folder), 0);
        let files = ["one", "two"].map(|n| all.join(n));
        fs::create_dir_all(&all).unwrap();
        for f in &files {
            fs::write(f, f.as_os_str().as_encoded_bytes()).unwrap();
            let to = Cache::new(&folder, u64::MAX).entry(f).unwrap().pictures();
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, [0; 5_000]).unwrap();
        }
        Pieces::new(&folder).put(Key::of(&1), &1, &[0; 3_000]).unwrap();
        assert!((13_000..14_000).contains(&size(&folder)), "{}", size(&folder));
        tidy(&folder, 6_000);
        assert!((8_000..9_000).contains(&size(&folder)), "one copy too many");
        clear(&folder, files.iter().map(|f| f.as_path()), false);
        assert!(size(&folder) > 8_000);
        clear(&folder, files.iter().map(|f| f.as_path()), true);
        assert_eq!(size(&folder), 5_000);
        clear(&folder, std::iter::empty(), true);
        assert_eq!(size(&folder), 0);
        fs::remove_dir_all(all).unwrap();
    }
}
