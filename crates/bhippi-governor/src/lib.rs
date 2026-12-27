//! The load limit (engine plan §9, R13): one percentage the owner sets
//! (Settings › 3D & engine, 80 % unless changed) that caps how much of this
//! PC Bhippi's engine and viewer processes may use.
//!
//! It is a ceiling for the whole PC: what other programs use comes off it.
//! [`begin`] and [`breathe`] hold long work inside the app to it,
//! [`GpuPace`] a game's drawing, and [`fits`] refuses what cannot fit.
//! [`Limits`] turns the percentage into budgets; [`Job`] holds a child
//! process to them. On Windows a job object caps the process's committed
//! memory and its CPU time (hard cap, measured in G0.3: a 50 % cap gave
//! 51.8 %) and ends the process when the job is dropped. Elsewhere the job
//! holds nothing yet (docs/mac-plan.md §8).

use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

mod load;
pub mod meter;
mod work;

pub use load::{GpuPace, Load, Power, gpu_shares, tightened};
pub use work::{
    Cancelled, Entered, Handle, Work, WorkView, begin, breathe, cancel, current, fits, held,
    last_load, limit, limit_now, memory_short, on_change, pause, progress, set_limit, threads,
    works,
};

/// A job's hard cap lies this many points above the limit: the limit itself
/// is met by the work pacing itself, the cap is what stops a runaway.
const CAP_ABOVE: u32 = 3;

/// The budgets for one load-limit percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The share of the PC, 10–100 %.
    pub percent: u32,
}

impl Limits {
    pub fn new(percent: u32) -> Self {
        Self { percent: percent.clamp(10, 100) }
    }

    /// Memory one engine process may commit, in bytes (`None`: unknown PC).
    pub fn memory(&self) -> Option<u64> {
        physical_memory().map(|total| total / 100 * u64::from(self.percent))
    }

    /// The CPU share in hundredths of a percent (what job objects take).
    pub fn cpu_rate(&self) -> u32 {
        self.percent * 100
    }
}

/// This PC's physical memory in bytes (`None`: unknown).
pub fn physical_memory() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is a valid MEMORYSTATUSEX with its length set.
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        Some(status.ullTotalPhys)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// A child process held to a memory budget and a CPU share. Dropping the
/// job ends the process.
pub struct Job {
    #[cfg_attr(not(windows), allow(dead_code))]
    inner: Arc<JobInner>,
}

struct JobInner {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
    /// The cap asked for and the cap set now, in hundredths of a percent.
    #[cfg(windows)]
    asked: u32,
    #[cfg(windows)]
    set: AtomicU32,
}

// SAFETY: a job object handle may be used and closed from any thread.
unsafe impl Send for JobInner {}
// SAFETY: as above; the rest is atomic or never changes.
unsafe impl Sync for JobInner {}

#[cfg(windows)]
impl JobInner {
    /// Caps the job at `rate` hundredths of a percent of the PC's processor.
    fn cap(&self, rate: u32) {
        use windows::Win32::System::JobObjects::{
            JOB_OBJECT_CPU_RATE_CONTROL_ENABLE, JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
            JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JobObjectCpuRateControlInformation,
            SetInformationJobObject,
        };
        let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
            ..Default::default()
        };
        cpu.Anonymous.CpuRate = rate.clamp(1, 10_000);
        // SAFETY: our own job and a correctly sized struct. A cap that
        // cannot be set leaves the memory limit working.
        let done = unsafe {
            SetInformationJobObject(
                self.handle,
                JobObjectCpuRateControlInformation,
                std::ptr::from_ref(&cpu).cast(),
                std::mem::size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
            )
        };
        if done.is_ok() {
            self.set.store(rate, Relaxed);
        }
    }

    /// Gives way to other programs: `room` percent of the PC is left for us.
    fn steer(&self, room: f32) {
        if self.asked >= 10_000 {
            return;
        }
        let rate = ((room * 100.0) as u32).min(self.asked) + CAP_ABOVE * 100;
        if rate.abs_diff(self.set.load(Relaxed)) >= 200 {
            self.cap(rate);
        }
    }

    /// Processor time used by all its processes, in units of 100 ns.
    fn cpu_time(&self) -> u64 {
        use windows::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: querying our own job into a correctly sized struct.
        let read = unsafe {
            QueryInformationJobObject(
                Some(self.handle),
                JobObjectBasicAccountingInformation,
                std::ptr::from_mut(&mut info).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                None,
            )
        };
        if read.is_err() {
            return 0;
        }
        (info.TotalUserTime + info.TotalKernelTime).max(0) as u64
    }
}

#[cfg(not(windows))]
impl JobInner {
    fn steer(&self, _room: f32) {}
    fn cpu_time(&self) -> u64 {
        0
    }
}

impl Job {
    /// Puts the process `pid` in a new job with `memory` bytes (if given)
    /// and `cpu_rate` hundredths of a percent of the CPU (if given).
    #[cfg(windows)]
    pub fn hold(pid: u32, memory: Option<u64>, cpu_rate: Option<u32>) -> Option<Self> {
        Self::made(pid, memory, cpu_rate, false)
    }

    /// The same for something the user listens to or watches right now: it is
    /// not put behind other programs, and what those use is not taken off its
    /// share, or it would stutter whenever the PC is busy.
    #[cfg(windows)]
    pub fn hold_front(pid: u32, memory: Option<u64>, cpu_rate: Option<u32>) -> Option<Self> {
        Self::made(pid, memory, cpu_rate, true)
    }

    #[cfg(windows)]
    fn made(pid: u32, memory: Option<u64>, cpu_rate: Option<u32>, front: bool) -> Option<Self> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PRIORITY_CLASS, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        use windows::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        };
        // SAFETY: plain Win32 calls on handles we own, with correctly sized
        // structs; every result is checked.
        unsafe {
            let job = JobInner {
                handle: CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?,
                asked: cpu_rate.unwrap_or(10_000),
                set: AtomicU32::new(10_000),
            };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if !front {
                // Other programs come first.
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PRIORITY_CLASS;
                info.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS.0;
            }
            if let Some(m) = memory {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                info.ProcessMemoryLimit = usize::try_from(m).unwrap_or(usize::MAX);
            }
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .ok()?;
            if let Some(rate) = cpu_rate.filter(|r| *r < 10_000) {
                job.cap(rate + CAP_ABOVE * 100);
            }
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid).ok()?;
            let assigned = AssignProcessToJobObject(job.handle, process);
            let _ = CloseHandle(process);
            assigned.ok()?;
            let job = Job { inner: Arc::new(job) };
            if !front && cpu_rate.is_some_and(|r| r < 10_000) {
                work::add_job(&job.inner);
            }
            Some(job)
        }
    }

    /// No job objects on this system yet: the process runs without limits.
    #[cfg(not(windows))]
    pub fn hold(_pid: u32, _memory: Option<u64>, _cpu_rate: Option<u32>) -> Option<Self> {
        None
    }

    #[cfg(not(windows))]
    pub fn hold_front(_pid: u32, _memory: Option<u64>, _cpu_rate: Option<u32>) -> Option<Self> {
        None
    }

    /// The most memory the held process committed, in bytes.
    #[cfg(windows)]
    pub fn peak_memory(&self) -> Option<u64> {
        use windows::Win32::System::JobObjects::{
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            QueryInformationJobObject,
        };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: querying our own job into a correctly sized struct.
        unsafe {
            QueryInformationJobObject(
                Some(self.inner.handle),
                JobObjectExtendedLimitInformation,
                std::ptr::from_mut(&mut info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                None,
            )
            .ok()?;
        }
        Some(info.PeakProcessMemoryUsed as u64)
    }

    #[cfg(not(windows))]
    pub fn peak_memory(&self) -> Option<u64> {
        None
    }
}

#[cfg(windows)]
impl Drop for JobInner {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateJobObjectW and is closed once.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_clamped_and_scaled() {
        assert_eq!(Limits::new(5).percent, 10);
        assert_eq!(Limits::new(150).percent, 100);
        assert_eq!(Limits::new(80).cpu_rate(), 8000);
        if let (Some(total), Some(budget)) = (physical_memory(), Limits::new(80).memory()) {
            assert!(budget <= total && budget > total / 2);
        }
    }

    /// The child half of the next test: allocates and touches 512 MB.
    #[test]
    fn child_allocates_a_lot() {
        if std::env::var_os("BHIPPI_GOVERNOR_CHILD").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let v = vec![1u8; 512 << 20];
            assert!(v.iter().step_by(4096).all(|&b| b == 1));
        }
    }

    /// A child held at 160 MB cannot allocate 512 MB; the job reports its peak.
    #[cfg(windows)]
    #[test]
    fn a_held_process_stops_at_its_memory_budget() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::child_allocates_a_lot", "--nocapture"])
            .env("BHIPPI_GOVERNOR_CHILD", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("child");
        let job = Job::hold(child.id(), Some(160 << 20), Some(5000)).expect("job");
        let status = child.wait().expect("wait");
        assert!(!status.success(), "the 512 MB allocation should have failed");
        let peak = job.peak_memory().expect("peak");
        assert!(peak <= 160 << 20, "peak {peak}");
    }
}
