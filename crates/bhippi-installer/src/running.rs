//! A Bhippi that is still running from the install folder. Closing its
//! window only hides it to the notification area, so before the files are
//! replaced the installer runs the installed `bhippi.exe --quit` (which
//! makes the running app really quit, as Ctrl+Q does) and waits for every
//! process from that folder to end. Nothing is ever killed.
//!
//! Process lookups go through [`Processes`], so tests use a fake.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::install::APP_EXE;

/// How long to wait for Bhippi to quit.
pub const QUIT_WAIT: Duration = Duration::from_secs(10);
/// How often to look again while waiting.
pub const POLL: Duration = Duration::from_millis(200);

/// The app's argument that makes a running Bhippi quit.
pub const QUIT_ARG: &str = "--quit";

/// Running processes, as far as the installer needs them.
pub trait Processes {
    /// The image paths of the processes running from inside `dir`
    /// (this process excluded).
    fn running_in(&self, dir: &Path) -> Vec<PathBuf>;
    /// Starts `exe --quit` without waiting for it.
    fn request_quit(&self, exe: &Path) -> io::Result<()>;
    fn sleep(&self, duration: Duration);
}

/// How [`close_running`] went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closing {
    /// Nothing ran from the folder.
    NotRunning,
    /// It was running and has quit.
    Quit,
    /// These are still running after the wait.
    StillRunning(Vec<PathBuf>),
}

/// Whether `path` is inside `dir` (case-insensitive, whole folder names:
/// `Bhippi OS2` is not inside `Bhippi OS`).
pub fn inside_dir(path: &Path, dir: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    let dir = norm(dir);
    let dir = dir.trim_end_matches('\\');
    let path = norm(path);
    !dir.is_empty()
        && path.len() > dir.len() + 1
        && path.starts_with(dir)
        && path.as_bytes()[dir.len()] == b'\\'
}

/// Asks the Bhippi running from `install_dir` to quit and waits up to
/// `timeout` for every process from that folder to be gone.
pub fn close_running(processes: &dyn Processes, install_dir: &Path, timeout: Duration) -> Closing {
    if processes.running_in(install_dir).is_empty() {
        return Closing::NotRunning;
    }
    let exe = install_dir.join(APP_EXE);
    if exe.is_file() {
        // When it cannot start, the wait below still gives a Bhippi that is
        // quitting anyway its time.
        let _ = processes.request_quit(&exe);
    }
    let mut waited = Duration::ZERO;
    loop {
        let left = processes.running_in(install_dir);
        if left.is_empty() {
            return Closing::Quit;
        }
        if waited >= timeout {
            return Closing::StillRunning(left);
        }
        processes.sleep(POLL);
        waited += POLL;
    }
}

/// The real processes (Windows' process snapshot).
pub struct WindowsProcesses;

impl Processes for WindowsProcesses {
    fn running_in(&self, dir: &Path) -> Vec<PathBuf> {
        image_paths().into_iter().filter(|path| inside_dir(path, dir)).collect()
    }

    fn request_quit(&self, exe: &Path) -> io::Result<()> {
        let mut command = std::process::Command::new(exe);
        command.arg(QUIT_ARG);
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.spawn().map(|_| ())
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// Every other process's full image path (those this user may query).
#[cfg(windows)]
fn image_paths() -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    let me = std::process::id();
    let mut paths = Vec::new();
    // SAFETY: a process snapshot walked with correctly sized structs; every
    // handle opened here is closed here.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return paths;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if pid != 0
                && pid != me
                && let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            {
                let mut buffer = vec![0u16; 1024];
                let mut len = buffer.len() as u32;
                if QueryFullProcessImageNameW(
                    process,
                    PROCESS_NAME_WIN32,
                    PWSTR(buffer.as_mut_ptr()),
                    &mut len,
                )
                .is_ok()
                {
                    buffer.truncate(len as usize);
                    paths.push(PathBuf::from(std::ffi::OsString::from_wide(&buffer)));
                }
                let _ = CloseHandle(process);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    paths
}

#[cfg(not(windows))]
fn image_paths() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// A Bhippi that quits after `quits_after` polls once asked (never, for `None`).
    struct Fake {
        running: RefCell<Vec<PathBuf>>,
        quits_after: Option<u32>,
        asked: RefCell<Vec<PathBuf>>,
        polls_since_asked: Cell<u32>,
        slept: Cell<Duration>,
    }

    impl Fake {
        fn new(running: &[&str], quits_after: Option<u32>) -> Self {
            Fake {
                running: RefCell::new(running.iter().map(PathBuf::from).collect()),
                quits_after,
                asked: RefCell::default(),
                polls_since_asked: Cell::new(0),
                slept: Cell::new(Duration::ZERO),
            }
        }
    }

    impl Processes for Fake {
        fn running_in(&self, dir: &Path) -> Vec<PathBuf> {
            if !self.asked.borrow().is_empty()
                && self.quits_after.is_some_and(|n| self.polls_since_asked.get() >= n)
            {
                self.running.borrow_mut().clear();
            }
            self.running.borrow().iter().filter(|p| inside_dir(p, dir)).cloned().collect()
        }
        fn request_quit(&self, exe: &Path) -> io::Result<()> {
            self.asked.borrow_mut().push(exe.to_path_buf());
            Ok(())
        }
        fn sleep(&self, duration: Duration) {
            self.slept.set(self.slept.get() + duration);
            self.polls_since_asked.set(self.polls_since_asked.get() + 1);
        }
    }

    fn install_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(APP_EXE), b"exe").unwrap();
        dir
    }

    #[test]
    fn matches_whole_folders_only() {
        let dir = Path::new(r"C:\Users\me\AppData\Local\Programs\Bhippi OS");
        assert!(inside_dir(
            Path::new(r"c:\users\ME\appdata\local\programs\bhippi os\bhippi.exe"),
            dir
        ));
        assert!(inside_dir(
            Path::new(r"C:\Users\me\AppData\Local\Programs\Bhippi OS\sub\x.exe"),
            dir
        ));
        assert!(inside_dir(
            Path::new(r"C:\Users\me\AppData\Local\Programs\Bhippi OS\bhippi.exe"),
            Path::new(r"C:\Users\me\AppData\Local\Programs\Bhippi OS\")
        ));
        assert!(!inside_dir(
            Path::new(r"C:\Users\me\AppData\Local\Programs\Bhippi OS2\bhippi.exe"),
            dir
        ));
        assert!(!inside_dir(Path::new(r"C:\Other\bhippi.exe"), dir));
        assert!(!inside_dir(dir, dir));
        assert!(!inside_dir(Path::new(r"C:\x.exe"), Path::new("")));
    }

    #[test]
    fn nothing_running_installs_at_once() {
        let dir = install_dir();
        let fake = Fake::new(&[r"C:\Elsewhere\bhippi.exe"], Some(0));
        assert_eq!(close_running(&fake, dir.path(), QUIT_WAIT), Closing::NotRunning);
        assert!(fake.asked.borrow().is_empty(), "nothing to ask");
        assert_eq!(fake.slept.get(), Duration::ZERO);
    }

    #[test]
    fn a_running_bhippi_is_asked_to_quit_and_waited_for() {
        let dir = install_dir();
        let exe = dir.path().join(APP_EXE);
        let fake = Fake::new(&[exe.to_str().unwrap()], Some(5));
        assert_eq!(close_running(&fake, dir.path(), QUIT_WAIT), Closing::Quit);
        assert_eq!(*fake.asked.borrow(), vec![exe]);
        assert_eq!(fake.slept.get(), POLL * 5);
    }

    #[test]
    fn one_that_does_not_quit_is_reported_after_the_wait_not_killed() {
        let dir = install_dir();
        let exe = dir.path().join(APP_EXE);
        let fake = Fake::new(&[exe.to_str().unwrap()], None);
        assert_eq!(
            close_running(&fake, dir.path(), QUIT_WAIT),
            Closing::StillRunning(vec![exe.clone()])
        );
        assert_eq!(fake.asked.borrow().len(), 1, "asked once");
        assert_eq!(fake.slept.get(), QUIT_WAIT);
        // Still there: nothing removed it.
        assert_eq!(fake.running.borrow().len(), 1);
    }
}
