//! G0.3: can a Windows job object hold a child's CPU and memory under a
//! limit, and what can we read about the GPU? Prints numbers for the
//! engine plan's §20.
//!
//!   governor-spike [cpu_percent] [mem_mb]
//!
//! Spawns itself twice as a "burner" child: once with no limit (baseline),
//! once inside a job with a CPU hard cap and a memory limit. Each burner
//! spins every core for a few seconds, then allocates memory in 64 MB
//! steps until refused. Then reads whole-GPU engine use (PDH) and the
//! adapter's video-memory budget (DXGI).

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectCpuRateControlInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_ALL_ACCESS};

const BURN: Duration = Duration::from_secs(6);
const STEP_MB: usize = 64;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--burn") {
        burn();
        return;
    }
    let cpu_pct: u32 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(50);
    let mem_mb: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1024);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    println!("cores: {cores}");
    println!("== baseline (no job) ==");
    run_child(None);
    println!("== job: CPU hard cap {cpu_pct}% of the machine, memory {mem_mb} MB ==");
    run_child(Some((cpu_pct, mem_mb)));
    println!("== GPU ==");
    gpu_report();
}

/// The child: spin all cores for `BURN`, report its own CPU share of the
/// machine, then allocate until refused.
fn burn() {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let start = Instant::now();
    let cpu0 = process_cpu();
    let handles: Vec<_> = (0..cores)
        .map(|_| {
            std::thread::spawn(move || {
                let mut x = 1u64;
                while start.elapsed() < BURN {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                }
                x
            })
        })
        .collect();
    let mut sink = 0u64;
    for h in handles {
        sink ^= h.join().unwrap_or(0);
    }
    let wall = start.elapsed().as_secs_f64();
    let cpu = process_cpu() - cpu0;
    println!(
        "  cpu share of machine: {:.1}%  (sink {})",
        100. * cpu / (wall * cores as f64),
        sink & 1
    );
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    loop {
        let mut block: Vec<u8> = Vec::new();
        if block.try_reserve_exact(STEP_MB << 20).is_err() {
            break;
        }
        block.resize(STEP_MB << 20, 1);
        blocks.push(block);
        if blocks.len() * STEP_MB >= 8192 {
            println!("  stopped at the spike's own 8 GB ceiling");
            break;
        }
    }
    println!("  allocated before refusal: {} MB", blocks.len() * STEP_MB);
}

/// This process's user+kernel CPU seconds.
fn process_cpu() -> f64 {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: our own process handle and four out-parameters.
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
    }
    (ft(k) + ft(u)) as f64 / 1e7
}

fn ft(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

fn run_child(limits: Option<(u32, usize)>) {
    let exe = std::env::current_exe().expect("own path");
    let mut child = Command::new(exe)
        .arg("--burn")
        .stdout(Stdio::inherit())
        .spawn()
        .expect("spawn burner");
    let job = limits.map(|(cpu, mem)| make_job(child.id(), cpu, mem));
    let started = Instant::now();
    let status = child.wait().expect("wait");
    println!("  child exit: {status}, ran {:.1}s", started.elapsed().as_secs_f64());
    if let Some(job) = job {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: a job we made and a correctly sized struct.
        unsafe {
            let _ = QueryInformationJobObject(
                Some(job),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                None,
            );
            let _ = CloseHandle(job);
        }
        let cpu = (info.TotalUserTime + info.TotalKernelTime) as f64 / 1e7;
        println!("  job accounting: {cpu:.1} CPU-seconds");
    }
}

fn make_job(pid: u32, cpu_pct: u32, mem_mb: usize) -> HANDLE {
    // SAFETY: plain Win32 calls with correctly sized structs; handles are
    // owned here (the process handle is closed, the job returned).
    unsafe {
        let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).expect("job");
        let mut ext = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        ext.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_JOB_MEMORY;
        ext.JobMemoryLimit = mem_mb << 20;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const ext).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .expect("memory limit");
        let mut rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
            ..Default::default()
        };
        rate.Anonymous.CpuRate = cpu_pct * 100;
        SetInformationJobObject(
            job,
            JobObjectCpuRateControlInformation,
            (&raw const rate).cast(),
            size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
        )
        .expect("cpu cap");
        let process = OpenProcess(PROCESS_ALL_ACCESS, false, pid).expect("open child");
        AssignProcessToJobObject(job, process).expect("assign");
        let _ = CloseHandle(process);
        job
    }
}

fn gpu_report() {
    match gpu_engine_total() {
        Ok(pct) => println!("  GPU engine use, all processes (PDH, 1 s): {pct:.1}%"),
        Err(e) => println!("  GPU engine counters: unavailable ({e})"),
    }
    match vram_budget() {
        Ok((budget, usage)) => println!(
            "  DXGI local video memory: budget {} MB, this process uses {} MB",
            budget >> 20,
            usage >> 20
        ),
        Err(e) => println!("  DXGI budget: unavailable ({e})"),
    }
}

/// Sum of "\GPU Engine(*)\Utilization Percentage" over a one-second window.
fn gpu_engine_total() -> Result<f64, String> {
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PdhAddEnglishCounterW, PdhCloseQuery,
        PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    // SAFETY: PDH query and counter handles owned here; the item buffer is
    // sized from PDH's own answer.
    unsafe {
        let mut query = Default::default();
        let s = PdhOpenQueryW(None, 0, &mut query);
        if s != 0 {
            return Err(format!("PdhOpenQuery {s:#x}"));
        }
        let mut counter = Default::default();
        let s = PdhAddEnglishCounterW(
            query,
            windows::core::w!("\\GPU Engine(*)\\Utilization Percentage"),
            0,
            &mut counter,
        );
        if s != 0 {
            PdhCloseQuery(query);
            return Err(format!("PdhAddEnglishCounter {s:#x}"));
        }
        PdhCollectQueryData(query);
        std::thread::sleep(Duration::from_secs(1));
        PdhCollectQueryData(query);
        let (mut size, mut count) = (0u32, 0u32);
        let _ = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        let items = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()).max(1);
        let mut buf = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items];
        let s = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            Some(buf.as_mut_ptr()),
        );
        PdhCloseQuery(query);
        if s != 0 {
            return Err(format!("PdhGetFormattedCounterArray {s:#x}"));
        }
        let total: f64 = buf[..count as usize].iter().map(|i| i.FmtValue.Anonymous.doubleValue).sum();
        Ok(total.min(100.))
    }
}

fn vram_budget() -> Result<(u64, u64), String> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
        IDXGIAdapter3, IDXGIFactory1,
    };
    use windows::core::Interface as _;
    // SAFETY: COM objects released on drop; an out-struct.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| e.to_string())?;
        let adapter = factory.EnumAdapters1(0).map_err(|e| e.to_string())?;
        let adapter3: IDXGIAdapter3 = adapter.cast().map_err(|e| e.to_string())?;
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        adapter3
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
            .map_err(|e| e.to_string())?;
        Ok((info.Budget, info.CurrentUsage))
    }
}
