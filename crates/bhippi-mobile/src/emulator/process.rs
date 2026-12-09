//! Starting the emulator hidden, finding its control port, and making sure
//! it cannot outlive Bhippi.

use std::fs::File;
use std::io;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use super::sdk::Sdk;

/// A started emulator.
pub(crate) struct Emulator {
    child: Child,
    /// Everything the emulator started dies with this.
    job: Job,
    /// The control port chosen for it.
    pub grpc_port: u16,
    /// The port adb knows it by (`emulator-<port>`).
    pub console_port: u16,
    pub log: PathBuf,
}

/// What a running emulator writes about itself, for clients to find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Discovery {
    /// The emulator's real process (not the small launcher).
    pub pid: u32,
    pub token: String,
}

impl Emulator {
    /// Starts `avd` with no window, its control port open to
    /// this PC only and behind a token.
    pub fn launch(sdk: &Sdk, avd: &str) -> io::Result<Self> {
        let grpc_port = free_port()?;
        let console_port = free_console_port()?;
        let log = sdk.log_file(avd);
        if let Some(dir) = log.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let out = File::create(&log)?;
        let mut command = Command::new(sdk.emulator_exe());
        command
            .args(["-avd", avd])
            // No window of its own, but its sound plays through this PC's
            // speakers like any app's (the microphone stays off: the
            // virtual device is made without one).
            .args(["-no-window", "-no-boot-anim", "-no-metrics"])
            // Pictures are drawn on the CPU: nothing is asked of the
            // graphics card, and it works on every PC.
            .args(["-gpu", "swiftshader_indirect"])
            .args(["-cores", "4", "-memory", "4096"])
            .args(["-grpc", &grpc_port.to_string(), "-grpc-use-token"])
            .args(["-port", &console_port.to_string()])
            .env("ANDROID_SDK_ROOT", sdk.sdk_root())
            .env("ANDROID_HOME", sdk.sdk_root())
            .env("ANDROID_AVD_HOME", sdk.avd_home())
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out);
        // Started paused, put under the guard, then let go: so nothing it
        // starts (its real process, its network helper) can slip out.
        hide_and_pause(&mut command);
        let child = command.spawn()?;
        let job = Job::new();
        job.add_child(&child);
        resume(child.id());
        Ok(Self { child, job, grpc_port, console_port, log })
    }

    /// Whether the launcher has ended (it lives as long as the emulator).
    pub fn has_exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// The running emulator's own note, once it has written it. Also puts
    /// the emulator's real process under the same guard as the launcher.
    pub fn discover(&self) -> Option<Discovery> {
        let found = find_discovery(&discovery_dir(), self.grpc_port)?;
        self.job.add_pid(found.pid);
        Some(found)
    }

    /// Ends the emulator and everything it started, now.
    pub fn kill(&mut self) {
        self.job.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Emulator {
    fn drop(&mut self) {
        if !self.has_exited() {
            self.kill();
        }
    }
}

/// Starts a helper program (adb) hidden and under a guard of its own, so
/// that it, and the background server adb may start, end with Bhippi.
pub(crate) fn spawn_guarded(command: &mut Command) -> io::Result<Child> {
    static HELPERS: std::sync::OnceLock<Job> = std::sync::OnceLock::new();
    hide_and_pause(command);
    let child = command.spawn()?;
    HELPERS.get_or_init(Job::new).add_child(&child);
    resume(child.id());
    Ok(child)
}

/// A program started hidden with a guard of its own: ending it ends
/// everything it started (a dev server's child processes), and it cannot
/// outlive Bhippi.
pub struct Guarded {
    pub child: Child,
    job: Job,
}

impl Guarded {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        hide_and_pause(command);
        let child = command.spawn()?;
        let job = Job::new();
        job.add_child(&child);
        resume(child.id());
        Ok(Self { child, job })
    }

    pub fn kill(&mut self) {
        self.job.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.kill();
        }
    }
}

/// Where running emulators leave their notes.
fn discovery_dir() -> PathBuf {
    std::env::temp_dir().join("avd").join("running")
}

/// The note of the emulator listening on `grpc_port`.
pub(crate) fn find_discovery(dir: &std::path::Path, grpc_port: u16) -> Option<Discovery> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix("pid_").and_then(|n| n.strip_suffix(".ini")) else {
            continue;
        };
        let Ok(pid) = pid.parse() else { continue };
        let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
        if let Some(token) = parse_discovery(&text, grpc_port) {
            return Some(Discovery { pid, token });
        }
    }
    None
}

/// The token in a note, when the note is for `grpc_port`.
pub(crate) fn parse_discovery(text: &str, grpc_port: u16) -> Option<String> {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
    };
    (value("grpc.port")?.parse() == Ok(grpc_port)).then(|| value("grpc.token")).flatten()
}

/// A port nothing listens on, on this PC only.
fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

/// An even port with the next one free too, in the range the emulator and
/// adb expect (5554 to 5682).
fn free_console_port() -> io::Result<u16> {
    (5554..=5680u16)
        .step_by(2)
        .find(|&port| {
            TcpListener::bind(("127.0.0.1", port)).is_ok()
                && TcpListener::bind(("127.0.0.1", port + 1)).is_ok()
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::AddrInUse, "No free emulator port."))
}

#[cfg(windows)]
fn hide_and_pause(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
}

#[cfg(not(windows))]
fn hide_and_pause(_: &mut Command) {}

/// Lets a process started paused run (it has one thread until then).
#[cfg(windows)]
fn resume(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
    // SAFETY: the snapshot and thread handles are closed before returning,
    // and the entry struct carries its own size as the API requires.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return };
        let mut entry =
            THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(snapshot, &raw mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == pid
                && let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
            {
                ResumeThread(thread);
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(snapshot, &raw mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
}

#[cfg(not(windows))]
fn resume(_: u32) {}

/// A Windows job object set to end its processes when Bhippi does, however
/// Bhippi ends (a crash included).
#[cfg(windows)]
struct Job(Option<windows::Win32::Foundation::HANDLE>);

// SAFETY: a job handle may be used from any thread.
#[cfg(windows)]
unsafe impl Send for Job {}
#[cfg(windows)]
unsafe impl Sync for Job {}

#[cfg(windows)]
impl Job {
    fn new() -> Self {
        use windows::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        // SAFETY: plain calls with a zeroed, correctly sized struct.
        unsafe {
            let Ok(job) = CreateJobObjectW(None, windows::core::PCWSTR::null()) else {
                return Self(None);
            };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            Self(Some(job))
        }
    }

    fn add_child(&self, child: &Child) {
        use std::os::windows::io::AsRawHandle as _;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::AssignProcessToJobObject;
        if let Some(job) = self.0 {
            // SAFETY: both handles are open for the length of the call.
            let _ = unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) };
        }
    }

    /// Adds a process started before the launcher was put in the job.
    fn add_pid(&self, pid: u32) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::JobObjects::AssignProcessToJobObject;
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        };
        let Some(job) = self.0 else { return };
        // SAFETY: the process handle is closed before returning.
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid) {
                let _ = AssignProcessToJobObject(job, process);
                let _ = CloseHandle(process);
            }
        }
    }

    fn terminate(&self) {
        if let Some(job) = self.0 {
            // SAFETY: the job handle is open.
            let _ = unsafe { windows::Win32::System::JobObjects::TerminateJobObject(job, 1) };
        }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            // SAFETY: closed once; closing ends whatever is still in it.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(job) };
        }
    }
}

#[cfg(not(windows))]
struct Job;

#[cfg(not(windows))]
impl Job {
    fn new() -> Self {
        Self
    }
    fn add_child(&self, _: &Child) {}
    fn add_pid(&self, _: u32) {}
    fn terminate(&self) {}
}
