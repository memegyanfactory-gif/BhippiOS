//! Putting a verified exe in place of the running one, and undoing it if the
//! new version does not start.
//!
//! Windows will not overwrite a running exe but will rename it, so:
//!
//! 1. [`swap_in`]: `bhippi.exe` → `bhippi.old.exe`, the download copied to
//!    `bhippi.exe`, and a marker (`bhippi.update.json`) written as Pending.
//! 2. [`spawn_guard`]: the old binary (now `bhippi.old.exe`) starts again in
//!    guard mode and the app quits. The guard ([`guard`]) launches the new
//!    `bhippi.exe` and waits for it to mark the update Confirmed ([`confirm`],
//!    once its window is up). If it exits first or does not confirm within the
//!    time limit, the guard stops it, puts the old exe back ([`roll_back`]) and
//!    starts that instead, which then reports the failure ([`on_start`]).
//! 3. The next start (or a moment after confirming) deletes `bhippi.old.exe`
//!    ([`cleanup`]).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::UpdateError;

pub const OLD_EXE: &str = "bhippi.old.exe";
pub const MARKER: &str = "bhippi.update.json";
/// `bhippi.old.exe --update-guard <path to bhippi.exe>`.
pub const GUARD_ARG: &str = "--update-guard";
/// Passed to the new version by the guard.
pub const UPDATED_ARG: &str = "--updated";
/// How long a new version has to confirm it started.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarkerState {
    /// Swapped; the new version has not confirmed yet.
    Pending,
    /// The new version started and confirmed.
    Confirmed,
    /// The new version failed; the old one was put back.
    RolledBack,
}

/// `bhippi.update.json` next to the exe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub from: String,
    pub to: String,
    pub state: MarkerState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn dir_of(exe: &Path) -> Result<&Path, UpdateError> {
    exe.parent().ok_or_else(|| UpdateError::Apply("the app has no folder".into()))
}

pub fn old_exe(exe: &Path) -> PathBuf {
    exe.with_file_name(OLD_EXE)
}

pub fn marker_path(exe: &Path) -> PathBuf {
    exe.with_file_name(MARKER)
}

pub fn read_marker(exe: &Path) -> Option<Marker> {
    serde_json::from_str(&fs::read_to_string(marker_path(exe)).ok()?).ok()
}

fn write_marker(exe: &Path, marker: &Marker) -> Result<(), UpdateError> {
    let text = serde_json::to_string_pretty(marker).map_err(|e| UpdateError::Io(e.to_string()))?;
    let path = marker_path(exe);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Whether this exe may be replaced: not a build in a cargo `target` folder
/// (unless `BHIPPI_UPDATE_ANY_PATH` is set), so development builds are left alone.
pub fn can_replace(exe: &Path) -> Result<(), UpdateError> {
    if std::env::var_os("BHIPPI_UPDATE_ANY_PATH").is_some() {
        return Ok(());
    }
    let parts: Vec<String> =
        exe.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    let in_target =
        parts.windows(2).any(|w| w[0] == "target" && (w[1] == "debug" || w[1] == "release"));
    if in_target {
        return Err(UpdateError::Apply(
            "this is a development build (in a cargo target folder); install Bhippi to update it"
                .into(),
        ));
    }
    Ok(())
}

/// Tries `op` a few times: a stopped process can hold its exe for a moment.
fn retry<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut last = None;
    for attempt in 0..25 {
        match op() {
            Ok(value) => return Ok(value),
            Err(err) => last = Some(err),
        }
        if attempt < 24 {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("retry failed")))
}

/// Puts `new_exe` in place of the running `exe` and marks the update Pending.
/// On any failure the original exe is back where it was.
pub fn swap_in(exe: &Path, new_exe: &Path, from: &str, to: &str) -> Result<(), UpdateError> {
    dir_of(exe)?;
    if !new_exe.is_file() {
        return Err(UpdateError::Apply("the downloaded update is missing".into()));
    }
    let old = old_exe(exe);
    if old.exists() {
        fs::remove_file(&old).map_err(|e| {
            UpdateError::Apply(format!("a previous update is still finishing ({e}); try again"))
        })?;
    }
    fs::rename(exe, &old)
        .map_err(|e| UpdateError::Apply(format!("could not move the app: {e}")))?;
    if let Err(err) = fs::copy(new_exe, exe) {
        let _ = fs::remove_file(exe);
        let _ = fs::rename(&old, exe);
        return Err(UpdateError::Apply(format!("could not place the new version: {err}")));
    }
    let marker =
        Marker { from: from.into(), to: to.into(), state: MarkerState::Pending, reason: None };
    if let Err(err) = write_marker(exe, &marker) {
        let _ = fs::remove_file(exe);
        let _ = fs::rename(&old, exe);
        return Err(err);
    }
    Ok(())
}

/// Puts the old exe back and marks the update RolledBack.
pub fn roll_back(exe: &Path, reason: &str) -> Result<(), UpdateError> {
    let old = old_exe(exe);
    if !old.is_file() {
        return Err(UpdateError::Apply("there is no previous version to go back to".into()));
    }
    if exe.exists() {
        retry(|| fs::remove_file(exe))
            .map_err(|e| UpdateError::Apply(format!("could not remove the failed version: {e}")))?;
    }
    retry(|| fs::rename(&old, exe))
        .map_err(|e| UpdateError::Apply(format!("could not restore the previous version: {e}")))?;
    let mut marker = read_marker(exe).unwrap_or(Marker {
        from: String::new(),
        to: String::new(),
        state: MarkerState::RolledBack,
        reason: None,
    });
    marker.state = MarkerState::RolledBack;
    marker.reason = Some(reason.to_string());
    write_marker(exe, &marker)
}

/// Called by a version once it is up: marks a Pending update to `current` as
/// Confirmed. Returns whether it did.
pub fn confirm(exe: &Path, current: &str) -> bool {
    match read_marker(exe) {
        Some(mut marker) if marker.state == MarkerState::Pending && marker.to == current => {
            marker.state = MarkerState::Confirmed;
            write_marker(exe, &marker).is_ok()
        }
        _ => false,
    }
}

/// Deletes `bhippi.old.exe` and a finished marker. Leaves both while an
/// update is Pending (the guard is still running from the old exe). Returns
/// whether nothing is left behind.
pub fn cleanup(exe: &Path) -> bool {
    if read_marker(exe).is_some_and(|m| m.state == MarkerState::Pending) {
        return false;
    }
    let old = old_exe(exe);
    let old_gone = !old.exists() || fs::remove_file(&old).is_ok();
    if old_gone {
        let _ = fs::remove_file(marker_path(exe));
    }
    old_gone
}

/// What a starting app should know about updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupState {
    Normal,
    /// This is the first start of a new version; confirm once the window is up.
    JustUpdated {
        from: String,
    },
    /// An update to `version` did not start and was undone.
    UpdateFailed {
        version: String,
        reason: Option<String>,
    },
}

/// Reads (and tidies) the update state at start-up.
pub fn on_start(exe: &Path, current: &str) -> StartupState {
    match read_marker(exe) {
        Some(m) if m.state == MarkerState::Pending && m.to == current => {
            StartupState::JustUpdated { from: m.from }
        }
        // Pending for another version: someone started the other exe; leave it be.
        Some(m) if m.state == MarkerState::Pending => StartupState::Normal,
        Some(m) if m.state == MarkerState::RolledBack => {
            let _ = fs::remove_file(marker_path(exe));
            cleanup(exe);
            StartupState::UpdateFailed { version: m.to, reason: m.reason }
        }
        _ => {
            cleanup(exe);
            StartupState::Normal
        }
    }
}

/// A started process, as the guard sees it.
pub trait Child {
    fn has_exited(&mut self) -> bool;
    fn kill(&mut self);
}

pub trait Launcher {
    fn launch(&self, exe: &Path, args: &[&str]) -> io::Result<Box<dyn Child>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardOutcome {
    Confirmed,
    RolledBack(String),
    /// No Pending update (nothing to watch).
    NothingToDo,
    /// Rolling back failed too; the message says why.
    Failed(String),
}

/// Starts the new `exe` and waits for it to confirm; rolls back otherwise.
pub fn guard(
    launcher: &dyn Launcher,
    exe: &Path,
    timeout: Duration,
    poll: Duration,
) -> GuardOutcome {
    let pending = |exe: &Path| read_marker(exe).is_some_and(|m| m.state == MarkerState::Pending);
    let confirmed =
        |exe: &Path| read_marker(exe).is_some_and(|m| m.state == MarkerState::Confirmed);
    if !pending(exe) {
        return GuardOutcome::NothingToDo;
    }
    let reason = match launcher.launch(exe, &[UPDATED_ARG]) {
        Err(err) => format!("the new version could not be started: {err}"),
        Ok(mut child) => {
            let started = Instant::now();
            loop {
                if confirmed(exe) {
                    return GuardOutcome::Confirmed;
                }
                if child.has_exited() {
                    if confirmed(exe) {
                        return GuardOutcome::Confirmed;
                    }
                    break "the new version closed before it finished starting".to_string();
                }
                if started.elapsed() >= timeout {
                    child.kill();
                    break format!("the new version did not start within {} s", timeout.as_secs());
                }
                std::thread::sleep(poll);
            }
        }
    };
    if let Err(err) = roll_back(exe, &reason) {
        return GuardOutcome::Failed(err.to_string());
    }
    match launcher.launch(exe, &[]) {
        Ok(_) => GuardOutcome::RolledBack(reason),
        Err(err) => GuardOutcome::Failed(format!("rolled back, but could not restart: {err}")),
    }
}

/// Real processes.
pub struct ProcessLauncher;

struct ProcessChild(std::process::Child);

impl Child for ProcessChild {
    fn has_exited(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }

    fn kill(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Launcher for ProcessLauncher {
    fn launch(&self, exe: &Path, args: &[&str]) -> io::Result<Box<dyn Child>> {
        let mut command = Command::new(exe);
        command.args(args);
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        Ok(Box::new(ProcessChild(command.spawn()?)))
    }
}

/// `bhippi.old.exe --update-guard <exe>`: run by `main` before anything else.
pub fn run_guard(exe: &Path) -> GuardOutcome {
    guard(&ProcessLauncher, exe, CONFIRM_TIMEOUT, Duration::from_millis(250))
}

/// After [`swap_in`]: starts the old binary as the guard. The caller quits next.
pub fn spawn_guard(exe: &Path) -> io::Result<()> {
    let old = old_exe(exe);
    let mut command = Command::new(&old);
    command.arg(GUARD_ARG).arg(exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command.spawn().map(|_| ())
}

/// Swaps in the verified download and starts the guard. On success the
/// caller must quit right away.
pub fn apply_and_restart(
    exe: &Path,
    new_exe: &Path,
    from: &str,
    to: &str,
) -> Result<(), UpdateError> {
    can_replace(exe)?;
    swap_in(exe, new_exe, from, to)?;
    if let Err(err) = spawn_guard(exe) {
        // Without a guard nobody would start the new version; undo.
        let _ = fs::remove_file(marker_path(exe));
        let _ = fs::remove_file(exe);
        let _ = fs::rename(old_exe(exe), exe);
        return Err(UpdateError::Apply(format!("could not restart: {err}")));
    }
    Ok(())
}

/// The Add/Remove Programs entry the installer writes (HKCU).
/// "Install update on quit": swaps the verified download in while the app
/// is quitting, without starting anything. The next start of Bhippi runs
/// the new version, which finds the pending marker, says what's new and
/// confirms (no guard watches that start; the old exe stays as
/// `bhippi.old.exe` until the new one has confirmed and cleaned up).
pub fn apply_on_quit(exe: &Path, new_exe: &Path, from: &str, to: &str) -> Result<(), UpdateError> {
    can_replace(exe)?;
    swap_in(exe, new_exe, from, to)
}

pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BhippiOS";

/// Keeps Add/Remove Programs' version right after an in-place update, when
/// this exe is the installed one.
#[cfg(windows)]
pub fn record_installed_version(exe: &Path, version: &str) {
    let Ok(key) = windows_registry::CURRENT_USER.options().read().write().open(UNINSTALL_KEY)
    else {
        return;
    };
    let installed = key.get_string("InstallLocation").unwrap_or_default();
    let here = exe.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    if !installed.is_empty()
        && installed.trim_end_matches('\\').eq_ignore_ascii_case(here.trim_end_matches('\\'))
    {
        let _ = key.set_string("DisplayVersion", version);
    }
}

#[cfg(not(windows))]
pub fn record_installed_version(_exe: &Path, _version: &str) {}

#[cfg(test)]
mod tests;
