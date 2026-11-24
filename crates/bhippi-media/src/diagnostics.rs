//! Process CPU time and memory, for benchmarks and an optional debug overlay.

use std::time::{Duration, Instant};

/// A point-in-time reading of this process's CPU time and memory.
#[derive(Clone, Copy, Debug)]
pub struct ProcessSample {
    pub at: Instant,
    /// User + kernel CPU time consumed by the whole process so far.
    pub cpu_time: Duration,
    /// Working set (resident memory), bytes.
    pub working_set: u64,
    /// Private committed bytes.
    pub private_bytes: u64,
}

impl ProcessSample {
    /// Read the current process counters. `None` if the OS calls fail (or on non-Windows).
    pub fn now() -> Option<Self> {
        let (cpu_time, working_set, private_bytes) = imp::read()?;
        Some(Self { at: Instant::now(), cpu_time, working_set, private_bytes })
    }

    /// CPU usage between two samples, as (% of one core, % of the whole machine).
    /// Task Manager shows the second number.
    pub fn cpu_percent_since(&self, earlier: &ProcessSample) -> (f64, f64) {
        cpu_percent(
            self.cpu_time.saturating_sub(earlier.cpu_time),
            self.at.saturating_duration_since(earlier.at),
            logical_cpus(),
        )
    }
}

/// Number of logical processors (at least 1).
pub fn logical_cpus() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// (% of one core, % of all cores) for `cpu` time used over `wall` time.
pub fn cpu_percent(cpu: Duration, wall: Duration, cpus: usize) -> (f64, f64) {
    if wall.is_zero() {
        return (0.0, 0.0);
    }
    let one_core = cpu.as_secs_f64() / wall.as_secs_f64() * 100.0;
    (one_core, one_core / cpus.max(1) as f64)
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    fn ft_to_duration(ft: FILETIME) -> Duration {
        let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
        Duration::from_nanos(ticks.saturating_mul(100))
    }

    pub(super) fn read() -> Option<(Duration, u64, u64)> {
        // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing; all
        // out-pointers are to locals that live across the calls, and `cb` is the true size of
        // the counters struct we pass.
        unsafe {
            let process = GetCurrentProcess();
            let (mut created, mut exited, mut kernel, mut user) = Default::default();
            GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user).ok()?;
            let mut counters = PROCESS_MEMORY_COUNTERS_EX {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };
            GetProcessMemoryInfo(
                process,
                (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                counters.cb,
            )
            .ok()?;
            Some((
                ft_to_duration(kernel) + ft_to_duration(user),
                counters.WorkingSetSize as u64,
                counters.PrivateUsage as u64,
            ))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn read() -> Option<(std::time::Duration, u64, u64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_maths() {
        let (one, all) = cpu_percent(Duration::from_millis(500), Duration::from_secs(1), 4);
        assert!((one - 50.0).abs() < 1e-9);
        assert!((all - 12.5).abs() < 1e-9);
        assert_eq!(cpu_percent(Duration::from_secs(1), Duration::ZERO, 4), (0.0, 0.0));
    }

    #[cfg(windows)]
    #[test]
    fn sample_reads() {
        let s = ProcessSample::now().unwrap();
        assert!(s.working_set > 0);
    }
}
