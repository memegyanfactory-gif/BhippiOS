//! The file behind an open text: whether something else (an agent, another
//! program) wrote it since it was loaded, so a save never silently throws
//! that away. Used by the Editor panel's tabs and the chat's side view.

use std::path::Path;
use std::time::SystemTime;

/// When a file was last written and how big it was, to notice changes.
pub type Stamp = (SystemTime, u64);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OnDisk {
    /// The file as last loaded, saved or seen changed.
    pub stamp: Option<Stamp>,
    /// Changed on disk while it had unsaved changes: ask Reload / Keep mine.
    pub conflict: bool,
}

impl OnDisk {
    /// A text just loaded from (or saved to) the file with this stamp.
    pub fn new(stamp: Option<Stamp>) -> Self {
        Self { stamp, conflict: false }
    }

    /// Looks at the file again before a save, or because it may have been
    /// written: false when it changed since, or when that was noticed before
    /// and the user has not answered yet. (A deleted file may be saved: it
    /// is made again.)
    pub fn unchanged(&mut self, path: &Path) -> bool {
        if let (Some(known), Some(now)) = (self.stamp, stamp(path))
            && known != now
        {
            self.stamp = Some(now);
            self.conflict = true;
        }
        !self.conflict
    }

    /// Whether the file was written since, asking nothing: a text without
    /// unsaved changes is simply loaded again.
    pub fn is_newer(&self, path: &Path) -> bool {
        self.stamp.is_some() && stamp(path).is_some_and(|now| Some(now) != self.stamp)
    }

    /// Keep mine: the next save writes over the file as it is now.
    pub fn keep_mine(&mut self) {
        self.conflict = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_by_someone_else_is_not_saved_over_until_the_user_says_so() {
        let dir = std::env::temp_dir().join(format!("bhippi-on-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.rs");
        std::fs::write(&file, "one\n").unwrap();
        let mut disk = OnDisk::new(stamp(&file));
        assert!(disk.unchanged(&file));

        std::fs::write(&file, "one\nfrom the agent\n").unwrap();
        assert!(disk.is_newer(&file) && !disk.conflict, "looking asks nothing");
        assert!(!disk.unchanged(&file));
        assert!(disk.conflict);
        assert!(!disk.unchanged(&file), "asked once, still not answered");
        disk.keep_mine();
        assert!(disk.unchanged(&file));

        // Written once more after the answer: asked again.
        std::fs::write(&file, "one\nfrom the agent, again\n").unwrap();
        assert!(!disk.unchanged(&file));

        // Saved, then deleted by someone: saving makes it again.
        let mut disk = OnDisk::new(stamp(&file));
        std::fs::remove_file(&file).unwrap();
        assert!(disk.unchanged(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
