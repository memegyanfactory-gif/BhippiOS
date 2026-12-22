//! Where the chat's own files are kept: pasted images, images a tool
//! returned, attached editor lines. They are named in saved transcripts,
//! so they live in the app's data folder (`<data>/media/<kind>`), not in
//! the system temp folder, which Windows empties: a chat reopened weeks
//! later would show blank previews. Programs that never set the root
//! (tests, helpers) keep the old temp folders.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static MEDIA_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Called once at start with the app's data folder.
pub fn set_media_root(data_dir: &Path) {
    let _ = MEDIA_ROOT.set(data_dir.join("media"));
}

/// The folder for one kind of kept file (`images`, `attachments`,
/// `context`). Not created here.
pub fn media_dir(kind: &str) -> PathBuf {
    dir_in(MEDIA_ROOT.get().map(PathBuf::as_path), kind)
}

fn dir_in(root: Option<&Path>, kind: &str) -> PathBuf {
    match root {
        Some(root) => root.join(kind),
        None => std::env::temp_dir().join(format!("bhippi-{kind}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_files_leave_temp_once_the_app_names_its_folder() {
        // The root is process-wide, so the test checks the pure part.
        assert_eq!(dir_in(None, "images"), std::env::temp_dir().join("bhippi-images"));
        let media = Path::new(r"D:\data").join("media");
        assert_eq!(dir_in(Some(&media), "images"), media.join("images"));
        assert_eq!(dir_in(Some(&media), "attachments"), media.join("attachments"));
    }
}
