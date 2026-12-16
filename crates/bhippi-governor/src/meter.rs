//! Reads how busy this PC is. Windows only for now: elsewhere every reading
//! is missing and nothing is held back (docs/mac-plan.md §8).

use crate::load::{Load, Power};

/// Video memory of the adapter with the most of it, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoMemory {
    pub total: u64,
    /// What Windows lets this process use now.
    pub budget: u64,
    /// What this process uses.
    pub used: u64,
}

impl VideoMemory {
    /// What this process may still take at `limit` percent.
    pub fn room(&self, limit: u32) -> u64 {
        (self.total / 100 * u64::from(limit)).min(self.budget).saturating_sub(self.used)
    }
}

/// Processor use between two calls.
#[derive(Default)]
pub struct Meter {
    last: Option<Times>,
}

#[derive(Clone, Copy)]
struct Times {
    idle: u64,
    all: u64,
    own: u64,
}

impl Meter {
    /// What happened since the last call; `held` is the processor time of the
    /// processes we hold, in units of 100 ns. `None` on the first call.
    pub fn read(&mut self, held: u64) -> Option<Load> {
        let mut now = sys::times()?;
        now.own += held;
        let before = self.last.replace(now)?;
        let all = now.all.saturating_sub(before.all).max(1) as f64;
        let share = |t: u64| (t as f64 * 100.0 / all).clamp(0.0, 100.0) as f32;
        let (memory_used, memory_total) = memory().unwrap_or_default();
        let cpu = 100.0 - share(now.idle.saturating_sub(before.idle));
        Some(Load {
            cpu,
            // A held process that ended takes its time with it.
            own_cpu: share(now.own.saturating_sub(before.own)).min(cpu),
            memory_used,
            memory_total,
            power: power(),
        })
    }
}

/// Memory in use and all memory, in bytes.
pub fn memory() -> Option<(u64, u64)> {
    sys::memory()
}

/// Battery and processor clock.
pub fn power() -> Power {
    sys::power()
}

/// `None`: no graphics card, or not known on this system.
pub fn video_memory() -> Option<VideoMemory> {
    sys::video_memory()
}

/// GPU use of all programs, read from Windows' counters. One reading looks at
/// every process that draws, so once a second is often enough.
pub struct GpuMeter(sys::Gpu);

impl GpuMeter {
    pub fn new() -> Option<Self> {
        sys::Gpu::open().map(Self)
    }

    /// Percent since the last call: all programs, and the processes in `own`.
    pub fn read(&mut self, own: &[u32]) -> Option<(f32, f32)> {
        self.0.read(own)
    }
}

#[cfg(windows)]
mod sys {
    use super::{Power, Times, VideoMemory};
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW,
    };

    fn ticks(t: FILETIME) -> u64 {
        (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
    }

    pub fn times() -> Option<Times> {
        use windows::Win32::System::Threading::{
            GetCurrentProcess, GetProcessTimes, GetSystemTimes,
        };
        let (mut idle, mut kernel, mut user) = Default::default();
        let (mut made, mut ended, mut own_kernel, mut own_user) = Default::default();
        // SAFETY: out-parameters on our stack; our own process handle.
        unsafe {
            GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
            GetProcessTimes(
                GetCurrentProcess(),
                &mut made,
                &mut ended,
                &mut own_kernel,
                &mut own_user,
            )
            .ok()?;
        }
        Some(Times {
            idle: ticks(idle),
            // Kernel time holds the idle time too.
            all: ticks(kernel) + ticks(user),
            own: ticks(own_kernel) + ticks(own_user),
        })
    }

    pub fn memory() -> Option<(u64, u64)> {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is a valid MEMORYSTATUSEX with its length set.
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        Some((status.ullTotalPhys - status.ullAvailPhys, status.ullTotalPhys))
    }

    pub fn power() -> Power {
        use windows::Win32::System::Power::{
            CallNtPowerInformation, GetSystemPowerStatus, PROCESSOR_POWER_INFORMATION,
            ProcessorInformation, SYSTEM_POWER_STATUS,
        };
        let mut status = SYSTEM_POWER_STATUS::default();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut each = vec![PROCESSOR_POWER_INFORMATION::default(); cores];
        // SAFETY: an out-struct, and a buffer whose size is given in bytes.
        unsafe {
            let known = GetSystemPowerStatus(&mut status).is_ok();
            let read = CallNtPowerInformation(
                ProcessorInformation,
                None,
                0,
                Some(each.as_mut_ptr().cast()),
                (cores * std::mem::size_of::<PROCESSOR_POWER_INFORMATION>()) as u32,
            );
            Power {
                battery: known && status.ACLineStatus == 0,
                throttled: read.is_ok()
                    && each.iter().any(|c| c.MaxMhz > 0 && c.MhzLimit * 100 < c.MaxMhz * 95),
            }
        }
    }

    pub fn video_memory() -> Option<VideoMemory> {
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
            IDXGIAdapter3, IDXGIFactory1,
        };
        use windows::core::Interface as _;
        // SAFETY: COM objects released on drop; an out-struct.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            (0..8)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter_map(|a| {
                    let total = a.GetDesc1().ok()?.DedicatedVideoMemory as u64;
                    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                    a.cast::<IDXGIAdapter3>()
                        .ok()?
                        .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                        .ok()?;
                    Some(VideoMemory { total, budget: info.Budget, used: info.CurrentUsage })
                })
                .max_by_key(|m| m.total)
        }
    }

    pub struct Gpu {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
        /// Room for the counters, kept between readings.
        items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
    }

    // SAFETY: a PDH query may be used from any one thread at a time.
    unsafe impl Send for Gpu {}

    impl Gpu {
        pub fn open() -> Option<Self> {
            let mut gpu =
                Self { query: Default::default(), counter: Default::default(), items: Vec::new() };
            // SAFETY: handles we own, closed on drop.
            unsafe {
                if PdhOpenQueryW(None, 0, &mut gpu.query) != 0 {
                    gpu.query = Default::default();
                    return None;
                }
                let path = windows::core::w!("\\GPU Engine(*)\\Utilization Percentage");
                if PdhAddEnglishCounterW(gpu.query, path, 0, &mut gpu.counter) != 0 {
                    return None;
                }
                PdhCollectQueryData(gpu.query);
            }
            Some(gpu)
        }

        pub fn read(&mut self, own: &[u32]) -> Option<(f32, f32)> {
            let (mut size, mut count) = (0u32, 0u32);
            let each = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            // SAFETY: the buffer is as large as PDH asks for; the names it
            // gives lie inside it and end with a zero.
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let _ = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    None,
                );
                self.items.resize((size as usize).div_ceil(each).max(1), Default::default());
                size = (self.items.len() * each) as u32;
                let read = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    Some(self.items.as_mut_ptr()),
                );
                if read != 0 {
                    return None;
                }
                let named: Vec<(String, f64)> = self.items[..count as usize]
                    .iter()
                    .filter_map(|i| {
                        Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue))
                    })
                    .collect();
                Some(crate::load::gpu_shares(named.iter().map(|(n, v)| (n.as_str(), *v)), own))
            }
        }
    }

    impl Drop for Gpu {
        fn drop(&mut self) {
            if !self.query.is_invalid() {
                // SAFETY: our own query, closed once.
                unsafe { PdhCloseQuery(self.query) };
            }
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::{Power, Times, VideoMemory};

    pub fn times() -> Option<Times> {
        None
    }
    pub fn memory() -> Option<(u64, u64)> {
        None
    }
    pub fn power() -> Power {
        Power::default()
    }
    pub fn video_memory() -> Option<VideoMemory> {
        None
    }
    pub struct Gpu;
    impl Gpu {
        pub fn open() -> Option<Self> {
            None
        }
        pub fn read(&mut self, _own: &[u32]) -> Option<(f32, f32)> {
            None
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn this_pc_can_be_read() {
        let mut m = Meter::default();
        assert!(m.read(0).is_none());
        let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
        let mut x = 1u64;
        while std::time::Instant::now() < until {
            x = std::hint::black_box(x.wrapping_mul(31));
        }
        let load = m.read(0).expect("a second reading");
        assert!(load.own_cpu > 0.2 && load.own_cpu <= load.cpu && load.cpu <= 100.0, "{load:?}");
        assert!(load.memory() > 1.0 && load.memory() < 100.0, "{load:?}");
        println!("{load:?} {:?}", video_memory());
        if let Some(mut g) = GpuMeter::new() {
            std::thread::sleep(std::time::Duration::from_millis(300));
            println!("gpu {:?}", g.read(&[std::process::id()]));
        }
    }
}
