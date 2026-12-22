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

/// Image files a chat may have shown from its worktree.
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico"];
/// Folders that never hold images an agent showed, and are huge.
const SKIP_DIRS: &[&str] = &["target", "node_modules", ".git", "dist", "build", ".venv"];
const MAX_KEPT_FILES: usize = 400;
const MAX_KEPT_BYTES: u64 = 20 * 1024 * 1024;

/// Copies the images inside a worktree that is about to be deleted into
/// `<data>/media/worktrees/<key>/…`, so previews of them in the chat's
/// transcript keep working after the merge. Returns how many were kept.
pub fn keep_worktree_images(worktree: &Path) -> usize {
    keep_images_in(&media_dir("worktrees"), worktree)
}

/// A kept copy of `missing`, a file that was inside a since-deleted
/// worktree. Only looks when the file is really gone.
/// Answers are remembered for a few seconds, so a transcript drawn every
/// frame does not walk the disk every frame.
pub fn kept_copy(missing: &Path) -> Option<PathBuf> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    type Memo = HashMap<PathBuf, (Instant, Option<PathBuf>)>;
    static MEMO: OnceLock<Mutex<Memo>> = OnceLock::new();
    let memo = MEMO.get_or_init(Default::default);
    if let Ok(memo) = memo.lock()
        && let Some((at, answer)) = memo.get(missing)
        && at.elapsed() < Duration::from_secs(5)
    {
        return answer.clone();
    }
    let answer =
        if missing.exists() { None } else { kept_copy_in(&media_dir("worktrees"), missing) };
    if let Ok(mut memo) = memo.lock() {
        if memo.len() > 512 {
            memo.clear();
        }
        memo.insert(missing.to_path_buf(), (Instant::now(), answer.clone()));
    }
    answer
}

/// `path`, or its kept copy when `path` was in a deleted worktree.
pub fn existing_or_kept(path: PathBuf) -> PathBuf {
    kept_copy(&path).unwrap_or(path)
}

fn key(folder: &Path) -> String {
    let text = folder.to_string_lossy();
    let text = if cfg!(windows) { text.replace('/', "\\").to_lowercase() } else { text.into() };
    let text = text.trim_end_matches(['\\', '/']);
    // FNV-1a: stable across runs and versions, unlike std's hasher.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn keep_images_in(store: &Path, worktree: &Path) -> usize {
    let dest_root = store.join(key(worktree));
    let mut kept = 0;
    let mut stack = vec![worktree.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
                continue;
            }
            let is_image = Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| IMAGE_EXTS.contains(&e));
            let small = entry.metadata().is_ok_and(|m| m.len() <= MAX_KEPT_BYTES);
            let Ok(rel) = path.strip_prefix(worktree) else { continue };
            if !is_image || !small {
                continue;
            }
            let dest = dest_root.join(rel);
            if dest.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok())
                && std::fs::copy(&path, &dest).is_ok()
            {
                kept += 1;
                if kept >= MAX_KEPT_FILES {
                    return kept;
                }
            }
        }
    }
    kept
}

fn kept_copy_in(store: &Path, missing: &Path) -> Option<PathBuf> {
    // The worktree is one of the file's folders; try each, nearest first.
    missing.ancestors().skip(1).find_map(|folder| {
        let rel = missing.strip_prefix(folder).ok()?;
        let copy = store.join(key(folder)).join(rel);
        copy.is_file().then_some(copy)
    })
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

    #[test]
    fn worktree_images_outlive_the_worktree() {
        let base = std::env::temp_dir().join(format!("bhippi-keep-{}", std::process::id()));
        let tree = base.join("worktrees").join("demo").join("sun");
        let store = base.join("media").join("worktrees");
        std::fs::create_dir_all(tree.join("shots")).unwrap();
        std::fs::create_dir_all(tree.join("target")).unwrap();
        std::fs::write(tree.join("shots").join("a.png"), b"png").unwrap();
        std::fs::write(tree.join("target").join("b.png"), b"png").unwrap();
        std::fs::write(tree.join("notes.md"), b"text").unwrap();

        assert_eq!(keep_images_in(&store, &tree), 1, "only the image outside target");
        std::fs::remove_dir_all(&tree).unwrap();

        let shown = tree.join("shots").join("a.png");
        let copy = kept_copy_in(&store, &shown).expect("kept copy found");
        assert_eq!(std::fs::read(copy).unwrap(), b"png");
        assert!(kept_copy_in(&store, &tree.join("notes.md")).is_none());
        assert!(kept_copy_in(&store, &tree.join("target").join("b.png")).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}
