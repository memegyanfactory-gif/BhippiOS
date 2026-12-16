//! The arithmetic of the load limit: what may still be used, how much work
//! has to pause, and how a game slows its drawing. No system calls, so every
//! rule here is tested with numbers.

/// On battery, or when the processor lowers its clock for heat, the limit is
/// this many points lower.
pub const STEP_DOWN: u32 = 10;
/// Our work always gets this share of the PC, or it would never end while
/// another program is busy.
const LEAST_OWN: f32 = 10.0;
/// The slowest a worker is made: it works at least this part of the time.
const LEAST_DUTY: f32 = 0.05;

/// Where the electricity comes from, and whether the processor is slowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Power {
    pub battery: bool,
    pub throttled: bool,
}

/// What the PC is doing. Shares are percent of the whole PC.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    /// All programs together.
    pub cpu: f32,
    /// Bhippi and the processes it holds.
    pub own_cpu: f32,
    pub memory_used: u64,
    pub memory_total: u64,
    pub power: Power,
}

impl Load {
    /// Memory in use, in percent.
    pub fn memory(&self) -> f32 {
        if self.memory_total == 0 {
            return 0.0;
        }
        (self.memory_used as f64 * 100.0 / self.memory_total as f64) as f32
    }
}

/// The limit that holds now.
pub fn tightened(limit: u32, power: Power) -> u32 {
    if power.battery || power.throttled { limit.saturating_sub(STEP_DOWN).max(10) } else { limit }
}

/// What our own work may use: the limit less what other programs use.
pub fn room(limit: u32, total: f32, own: f32) -> f32 {
    (limit as f32 - (total - own).max(0.0)).max(LEAST_OWN)
}

/// How much of the time workers work, from the last answer and a new reading.
/// Over the limit it falls at once, under it it rises in small steps, so the
/// load stays just below the limit.
pub fn duty(now: f32, limit: u32, total: f32, own: f32) -> f32 {
    let room = room(limit, total, own);
    if own > room {
        (now * (room / own).max(0.5)).max(LEAST_DUTY)
    } else if own < room - 3.0 {
        (now * 1.15 + 0.01).min(1.0)
    } else {
        now
    }
}

/// Worker threads for a job that could use every core.
pub fn pool(cores: usize, limit: u32) -> usize {
    (cores * limit as usize / 100).max(1)
}

/// Whether `bytes` more memory stay inside the limit; the reason if not.
pub fn fits(bytes: u64, limit: u32, used: u64, total: u64) -> Result<(), String> {
    let allowed = total / 100 * u64::from(limit);
    if total == 0 || used.saturating_add(bytes) <= allowed {
        return Ok(());
    }
    let gb = |b: u64| format!("{:.1} GB", b as f64 / f64::from(1u32 << 30));
    Err(format!(
        "This needs about {} of memory. {} of {} are in use and the load limit is {limit} %, so {} are left.",
        gb(bytes),
        gb(used),
        gb(total),
        gb(allowed.saturating_sub(used))
    ))
}

/// How a game draws to stay under the GPU limit. No system can cap the GPU,
/// so the picture rate falls first and then the picture's size; both come
/// back when there is room. The game itself runs at full speed throughout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuPace {
    /// Pictures a second at most.
    pub cap: f32,
    /// Each side of the drawn picture, as a part of the wanted size.
    pub scale: f32,
}

impl Default for GpuPace {
    fn default() -> Self {
        Self { cap: Self::FULL, scale: 1.0 }
    }
}

impl GpuPace {
    pub const FULL: f32 = 60.0;
    const SLOWEST: f32 = 24.0;
    const SMALLEST: f32 = 0.5;

    /// One reading of the GPU (percent, all programs), about once a second.
    /// Returns whether anything changed.
    pub fn read(&mut self, gpu: f32, limit: u32) -> bool {
        let before = *self;
        let limit = limit as f32;
        if gpu > limit {
            let less = (limit / gpu).max(0.6);
            if self.cap > Self::SLOWEST {
                self.cap = (self.cap * less).max(Self::SLOWEST);
            } else {
                self.scale = (self.scale * less.sqrt()).max(Self::SMALLEST);
            }
        } else if gpu < limit - 12.0 {
            if self.scale < 1.0 {
                self.scale = (self.scale * 1.08).min(1.0);
            } else {
                self.cap = (self.cap * 1.15).min(Self::FULL);
            }
        }
        *self != before
    }

    /// Whether the picture is held back now.
    pub fn held(&self) -> bool {
        self.cap < Self::FULL || self.scale < 1.0
    }
}

/// GPU use from Windows' counters: the busiest engine of any adapter, for all
/// programs and for `own` process ids. One engine's parts are added, engines
/// are not: 3D at 60 % and copy at 30 % is a GPU 60 % busy.
pub fn gpu_shares<'a>(
    counters: impl IntoIterator<Item = (&'a str, f64)>,
    own: &[u32],
) -> (f32, f32) {
    let mut engines: std::collections::HashMap<&str, (f64, f64)> = Default::default();
    for (name, value) in counters {
        // pid_4711_luid_0x00000000_0x0000C57E_phys_0_eng_0_engtype_3D
        let Some((pid, engine)) = name.strip_prefix("pid_").and_then(|r| r.split_once('_')) else {
            continue;
        };
        let sum = engines.entry(engine).or_default();
        sum.0 += value;
        if pid.parse().is_ok_and(|p| own.contains(&p)) {
            sum.1 += value;
        }
    }
    let most = |f: fn(&(f64, f64)) -> f64| engines.values().map(f).fold(0.0, f64::max).min(100.0);
    (most(|e| e.0) as f32, most(|e| e.1) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_and_heat_lower_the_limit_once() {
        assert_eq!(tightened(80, Power::default()), 80);
        assert_eq!(tightened(80, Power { battery: true, throttled: false }), 70);
        assert_eq!(tightened(80, Power { battery: true, throttled: true }), 70);
    }

    #[test]
    fn other_programs_come_first() {
        assert_eq!(room(80, 30.0, 30.0), 80.0);
        assert_eq!(room(80, 90.0, 30.0), 20.0);
        // A PC that is full without us still lets our work crawl on.
        assert_eq!(room(80, 100.0, 0.0), 10.0);
    }

    /// A worker that could take the whole PC settles just under the limit,
    /// also when another program starts and stops.
    #[test]
    fn the_duty_settles_under_the_limit() {
        for limit in [50, 80] {
            let mut d = 1.0;
            for round in 0..60 {
                let others = if (20..40).contains(&round) { 25.0 } else { 0.0 };
                let own = 100.0 * d;
                let total = own + others;
                if round % 20 > 10 {
                    assert!(total <= limit as f32 + 1.0, "{limit}: round {round} at {total}");
                    assert!(total > limit as f32 - 16.0, "{limit}: round {round} at {total}");
                }
                d = duty(d, limit, total, own);
            }
        }
        assert_eq!(duty(1.0, 80, 20.0, 15.0), 1.0);
    }

    #[test]
    fn a_job_too_big_for_the_limit_is_refused_with_the_numbers() {
        let gb = 1u64 << 30;
        assert!(fits(4 * gb, 80, 10 * gb, 32 * gb).is_ok());
        let why = fits(20 * gb, 80, 10 * gb, 32 * gb).unwrap_err();
        assert!(
            why.contains("20.0 GB") && why.contains("80 %") && why.contains("15.6 GB"),
            "{why}"
        );
        assert!(fits(gb, 80, 0, 0).is_ok(), "an unknown PC refuses nothing");
    }

    /// A game that would use the whole GPU at 60 pictures a second ends near
    /// the limit, first by rate and then by size, and comes back.
    #[test]
    fn a_heavy_game_is_held_at_the_gpu_limit() {
        let mut p = GpuPace::default();
        let use_of =
            |p: GpuPace, weight: f32| (weight * p.cap / 60.0 * p.scale * p.scale).min(100.0);
        for _ in 0..20 {
            p.read(use_of(p, 110.0), 80);
        }
        assert!(p.held() && p.scale == 1.0, "{p:?}");
        assert!(use_of(p, 110.0) <= 80.0, "{p:?}");
        for _ in 0..20 {
            p.read(use_of(p, 400.0), 80);
        }
        assert!(p.cap == GpuPace::SLOWEST && p.scale < 1.0, "{p:?}");
        assert!(use_of(p, 400.0) <= 80.0, "{p:?}");
        for _ in 0..40 {
            p.read(use_of(p, 30.0), 80);
        }
        assert!(!p.held(), "{p:?}");
    }

    #[test]
    fn the_busiest_engine_counts() {
        let c = [
            ("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 40.0),
            ("pid_20_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 25.0),
            ("pid_10_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", 50.0),
            ("odd", 99.0),
        ];
        assert_eq!(gpu_shares(c, &[10]), (65.0, 50.0));
        assert_eq!(gpu_shares([], &[10]), (0.0, 0.0));
    }
}
