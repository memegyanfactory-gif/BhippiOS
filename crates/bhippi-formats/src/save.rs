//! Saving a file so that a crash, a full disk or a power cut half-way never
//! leaves it cut short: the new contents are written to a file beside it,
//! flushed to the disk, and only then take its place.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes `bytes` to `path` as `fs::write` does, but all or nothing. A link
/// is followed to the file it names, a read-only file is refused, and an
/// existing file keeps its permissions.
pub fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = match fs::canonicalize(path) {
        Ok(target) => target,
        // A link to a file that is not there yet: `fs::write` makes that file.
        Err(_) if fs::symlink_metadata(path).is_ok() => return fs::write(path, bytes),
        Err(_) => path.to_path_buf(),
    };
    let old = match OpenOptions::new().write(true).open(&target) {
        Ok(file) => Some(file.metadata()?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        // Read-only, a folder, in use: the same error as writing to it.
        Err(err) => return Err(err),
    };
    // Another name for the same file must see the new contents too.
    #[cfg(unix)]
    if old.as_ref().is_some_and(|m| std::os::unix::fs::MetadataExt::nlink(m) > 1) {
        return fs::write(&target, bytes);
    }
    let (tmp, mut file) = match new_beside(&target) {
        Ok(made) => made,
        // The folder takes no new files, but this one may be written.
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied && old.is_some() => {
            return fs::write(&target, bytes);
        }
        Err(err) => return Err(err),
    };
    let written = (|| {
        file.write_all(bytes)?;
        if let Some(old) = &old {
            fs::set_permissions(&tmp, old.permissions())?;
        }
        file.sync_all()
    })();
    drop(file);
    if let Err(err) = written {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if put_in_place(&tmp, &target, old.is_some()).is_err() {
        // Another program has the file open and lets it be written but not
        // replaced. The finished copy stays beside it until that worked.
        fs::write(&target, bytes).map_err(|err| {
            io::Error::new(err.kind(), format!("{err} (the text is in {})", tmp.display()))
        })?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

/// A new, empty file in `target`'s folder.
fn new_beside(target: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = target.with_file_name(format!(".bhippi-save-{}-{n}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            // Left by an earlier process with this id.
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
}

fn put_in_place(tmp: &Path, target: &Path, exists: bool) -> io::Result<()> {
    // Renaming over a file on Windows gives it the new file's access rules
    // and attributes; ReplaceFile keeps the old one's.
    #[cfg(windows)]
    if exists && replace_file(tmp, target) {
        return Ok(());
    }
    #[cfg(not(windows))]
    let _ = exists;
    fs::rename(tmp, target)
}

#[cfg(windows)]
fn replace_file(tmp: &Path, target: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *const std::ffi::c_void,
            reserved: *const std::ffi::c_void,
        ) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (target, tmp) = (wide(target), wide(tmp));
    // SAFETY: both names are NUL-terminated and live for the call; the other
    // pointers may be null.
    unsafe {
        ReplaceFileW(
            target.as_ptr(),
            tmp.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        ) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bhippi-save-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn makes_and_replaces_files_and_leaves_nothing_beside_them() {
        let dir = folder("replace");
        let file = dir.join("scène 1.json");
        write_file(&file, b"one").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"one");
        write_file(&file, b"a longer second text").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"a longer second text");
        assert_eq!(names(&dir), ["scène 1.json"]);
        assert!(write_file(&dir.join("missing/x.txt"), b"x").is_err());
        assert!(write_file(&dir, b"x").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /// The file is replaced, never emptied and filled again: whoever opened
    /// it before still reads all of the old text.
    #[test]
    fn a_reader_of_the_old_file_never_sees_half_of_the_new_one() {
        use std::io::Read;
        let dir = folder("reader");
        let file = dir.join("plan.json");
        fs::write(&file, b"the old plan").unwrap();
        let mut reader = File::open(&file).unwrap();
        write_file(&file, b"new").unwrap();
        let mut seen = String::new();
        reader.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "the old plan");
        assert_eq!(fs::read(&file).unwrap(), b"new");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_read_only_file_is_refused_and_kept() {
        let dir = folder("read-only");
        let file = dir.join("a.txt");
        fs::write(&file, b"kept").unwrap();
        let before = fs::metadata(&file).unwrap().permissions();
        let mut locked = before.clone();
        locked.set_readonly(true);
        fs::set_permissions(&file, locked).unwrap();
        // The administrator on macOS and Linux may write to it anyway.
        if OpenOptions::new().write(true).open(&file).is_err() {
            assert!(write_file(&file, b"new").is_err());
            assert_eq!(fs::read(&file).unwrap(), b"kept");
            assert_eq!(names(&dir), ["a.txt"]);
        }
        fs::set_permissions(&file, before).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_open_is_still_saved() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held");
        let file = dir.join("a.txt");
        fs::write(&file, b"old").unwrap();
        // Lets others read and write, but not delete or replace (1 | 2).
        let held = OpenOptions::new().read(true).share_mode(3).open(&file).unwrap();
        write_file(&file, b"new").unwrap();
        drop(held);
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(names(&dir), ["a.txt"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_and_permissions_kept() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = folder("links");
        let (file, link) = (dir.join("run.sh"), dir.join("link"));
        fs::write(&file, b"old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
        symlink(&file, &link).unwrap();
        write_file(&link, b"new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o750);
        // Both names of a hard-linked file see the new text.
        let other = dir.join("other");
        fs::hard_link(&file, &other).unwrap();
        write_file(&file, b"newer").unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"newer");
        let _ = fs::remove_dir_all(&dir);
    }
}
