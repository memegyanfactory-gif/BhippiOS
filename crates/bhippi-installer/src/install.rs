//! Installing and removing Bhippi for the current user: files into one
//! folder, a Start menu shortcut, an optional sign-in start, and an
//! Add/Remove Programs entry, all under HKCU (no admin).
//!
//! Registry and shortcuts go through [`System`], so tests use a fake.

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Bhippi OS";
pub const APP_EXE: &str = "bhippi.exe";
pub const UNINSTALLER: &str = "uninstall.exe";
/// The registry name (Uninstall subkey and Run value) unless overridden.
pub const REG_NAME: &str = "BhippiOS";
pub const UNINSTALL_ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// The Add/Remove Programs entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UninstallEntry {
    pub display_name: String,
    pub display_version: String,
    pub publisher: String,
    pub install_location: String,
    pub display_icon: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub estimated_size_kb: u32,
    /// Where the Start menu shortcut was put, for the uninstaller.
    pub shortcut: String,
}

/// Registry and shell side effects.
pub trait System {
    fn write_uninstall(&self, name: &str, entry: &UninstallEntry) -> io::Result<()>;
    fn read_uninstall(&self, name: &str) -> Option<UninstallEntry>;
    fn remove_uninstall(&self, name: &str) -> io::Result<()>;
    fn set_run(&self, name: &str, command: Option<&str>) -> io::Result<()>;
    fn run_value(&self, name: &str) -> Option<String>;
    fn create_shortcut(&self, lnk: &Path, target: &Path, workdir: &Path) -> io::Result<()>;
    /// Tells Windows the app's icon may have changed, so Explorer, the Start
    /// menu and taskbar pins drop their cached copy of the old one.
    fn refresh_icons(&self, _exe: &Path) {}
}

/// Where things go.
#[derive(Debug, Clone)]
pub struct Layout {
    pub install_dir: PathBuf,
    /// The Start menu folder for the shortcut; `None` for no shortcut.
    pub start_menu: Option<PathBuf>,
    pub reg_name: String,
    pub autostart: bool,
}

impl Layout {
    pub fn exe(&self) -> PathBuf {
        self.install_dir.join(APP_EXE)
    }

    pub fn uninstaller(&self) -> PathBuf {
        self.install_dir.join(UNINSTALLER)
    }

    pub fn shortcut(&self) -> Option<PathBuf> {
        self.start_menu.as_ref().map(|d| d.join(format!("{APP_NAME}.lnk")))
    }
}

/// `%LOCALAPPDATA%\Programs\Bhippi OS`.
pub fn default_install_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join(APP_NAME))
}

/// The current user's Start menu Programs folder.
pub fn default_start_menu() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs"))
}

/// Bhippi's own data (chats, settings): kept unless the user asks.
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("BhippiOS"))
}

fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

/// Extracts the zip into `dir`. A running `bhippi.exe` cannot be
/// overwritten, so an existing one is moved aside to `bhippi.old.exe` (the
/// app deletes it on its next start). Returns the bytes written.
pub fn extract(zip: impl Read + Seek, dir: &Path) -> io::Result<u64> {
    let mut archive = zip::ZipArchive::new(zip).map_err(io::Error::other)?;
    fs::create_dir_all(dir)?;
    let mut total = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(io::Error::other)?;
        // Refuses absolute paths and `..`.
        let Some(relative) = entry.enclosed_name() else {
            return Err(io::Error::other(format!("unsafe path in the payload: {}", entry.name())));
        };
        let target = dir.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        if target.exists() && fs::remove_file(&target).is_err() {
            let aside = target.with_file_name(match target.file_name() {
                Some(n) if n.eq_ignore_ascii_case(APP_EXE) => "bhippi.old.exe".to_string(),
                Some(n) => format!("{}.old", n.to_string_lossy()),
                None => continue,
            });
            let _ = fs::remove_file(&aside);
            fs::rename(&target, &aside)?;
        }
        let mut out = File::create(&target)?;
        total += io::copy(&mut entry, &mut out)?;
    }
    Ok(total)
}

/// Installs from an opened payload. `write_uninstaller` puts the uninstaller
/// at the path it is given.
pub fn install(
    payload: impl Read + Seek,
    layout: &Layout,
    version: &str,
    system: &dyn System,
    write_uninstaller: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    // Earlier versions shipped desktop wallpapers in `assets`; nothing uses
    // them now that the desktop is gone.
    let _ = fs::remove_dir_all(layout.install_dir.join("assets"));
    let written = extract(payload, &layout.install_dir)?;
    if !layout.exe().is_file() {
        return Err(io::Error::other("the payload has no bhippi.exe"));
    }
    write_uninstaller(&layout.uninstaller())?;

    let shortcut = layout.shortcut();
    if let Some(lnk) = &shortcut {
        if let Some(parent) = lnk.parent() {
            fs::create_dir_all(parent)?;
        }
        system.create_shortcut(lnk, &layout.exe(), &layout.install_dir)?;
    }
    // Started at sign-in, the app goes straight to the notification area.
    let run = format!("{} --background", quoted(&layout.exe()));
    system.set_run(&layout.reg_name, layout.autostart.then_some(run.as_str()))?;

    let mut uninstall = format!("{} --uninstall", quoted(&layout.uninstaller()));
    if layout.reg_name != REG_NAME {
        uninstall.push_str(&format!(" --reg-name {}", layout.reg_name));
    }
    let entry = UninstallEntry {
        display_name: APP_NAME.into(),
        display_version: version.into(),
        publisher: "Bhippi".into(),
        install_location: layout.install_dir.display().to_string(),
        display_icon: format!("{},0", layout.exe().display()),
        quiet_uninstall_string: format!("{uninstall} --silent"),
        uninstall_string: uninstall,
        estimated_size_kb: u32::try_from(written / 1024).unwrap_or(u32::MAX),
        shortcut: shortcut.map(|s| s.display().to_string()).unwrap_or_default(),
    };
    system.write_uninstall(&layout.reg_name, &entry)?;
    system.refresh_icons(&layout.exe());
    Ok(())
}

/// Removes everything [`install`] made. The install folder itself is only
/// deleted when it holds the uninstaller (so a wrong `--dir` cannot wipe an
/// unrelated folder); otherwise only Bhippi's own files are removed.
/// `data` is also deleted when given, except [`kept_worktrees`].
pub fn uninstall(
    install_dir: &Path,
    reg_name: &str,
    system: &dyn System,
    data: Option<&Path>,
) -> io::Result<()> {
    let entry = system.read_uninstall(reg_name);
    if let Some(lnk) = entry.as_ref().map(|e| e.shortcut.clone()).filter(|s| !s.is_empty()) {
        let _ = fs::remove_file(lnk);
    }
    let ours = |value: &str| {
        value.to_lowercase().contains(&install_dir.display().to_string().to_lowercase())
    };
    if system.run_value(reg_name).is_some_and(|v| ours(&v)) {
        system.set_run(reg_name, None)?;
    }
    if install_dir.join(UNINSTALLER).is_file() {
        remove_dir_retrying(install_dir)?;
    } else {
        for name in [APP_EXE, "bhippi.old.exe", "bhippi.new.exe", "bhippi.update.json"] {
            let _ = fs::remove_file(install_dir.join(name));
        }
        let _ = fs::remove_dir_all(install_dir.join("assets"));
    }
    if entry.is_some() {
        system.remove_uninstall(reg_name)?;
    }
    if let Some(data) = data {
        retrying(|| remove_data(data)).map_err(|err| {
            let kind = err.kind();
            io::Error::new(
                kind,
                format!(
                    "the app was removed, but not all of its data in {}: {err}",
                    data.display()
                ),
            )
        })?;
    }
    Ok(())
}

/// The folder in Bhippi's data where chats work on their own copies of a
/// project, when it holds anything. Work there may never have been committed,
/// so uninstalling always leaves it.
pub fn kept_worktrees(data: &Path) -> Option<PathBuf> {
    let dir = data.join("worktrees");
    holds_files(&dir).then_some(dir)
}

/// Whether anything but empty folders is in `dir` (yes when it cannot be read).
fn holds_files(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Err(err) => err.kind() != io::ErrorKind::NotFound,
        Ok(mut entries) => entries.any(|entry| match entry {
            Ok(entry) => !entry.file_type().is_ok_and(|t| t.is_dir()) || holds_files(&entry.path()),
            Err(_) => true,
        }),
    }
}

/// Deletes everything in `data` but [`kept_worktrees`]. One thing that cannot
/// be deleted does not keep the rest; the first such error is returned.
fn remove_data(data: &Path) -> io::Result<()> {
    let kept = kept_worktrees(data);
    let entries = match fs::read_dir(data) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let mut result = Ok(());
    for entry in entries {
        let removed = entry.and_then(|entry| {
            let path = entry.path();
            if kept.as_ref() == Some(&path) {
                Ok(())
            } else if entry.file_type()?.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            }
        });
        // Gone already is as good as deleted.
        let removed = removed.or_else(|e| match e.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        });
        result = result.and(removed);
    }
    if kept.is_none() && result.is_ok() {
        return fs::remove_dir(data);
    }
    result
}

/// The app or the parent uninstaller may still be closing; try for a few seconds.
fn remove_dir_retrying(dir: &Path) -> io::Result<()> {
    retrying(|| fs::remove_dir_all(dir))
}

fn retrying(mut remove: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut last = None;
    for _ in 0..50 {
        match remove() {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => last = Some(err),
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Err(last.unwrap_or_else(|| io::Error::other("could not remove the folder")))
}

#[cfg(test)]
mod tests;
