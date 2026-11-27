//! The launch splash's frame log: with `BHIPPI_SPLASH_FRAMES` set to a file
//! path, every frame's timing is written there when the splash closes, with
//! the finale's p50 / p95 / max frame times on top. Off (and free) without it.

use std::fmt::Write as _;
use std::time::Instant;

/// One drawn frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameStat {
    /// Seconds since the splash opened.
    pub at: f32,
    /// Seconds since the last frame.
    pub dt: f32,
    /// Seconds into the finale (negative before it).
    pub finale: f32,
    /// Milliseconds spent building and painting the frame.
    pub work_ms: f32,
    /// Milliseconds spent handing the frame to the window (the overlay's
    /// layered-window update; window moves and regions before it).
    pub sys_ms: f32,
}

/// The finale's clock. Frames are drawn once per composition (the overlay
/// waits on the compositor), so each frame shows the moment it will be on
/// screen: the elapsed time snapped to the refresh grid. A frame that
/// wakes a little early or late still shows its own refresh's moment, a
/// frame that misses a refresh shows the later one (motion never slows
/// down with a late frame), and time never runs backwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameClock {
    interval: f32,
    last: u32,
}

impl FrameClock {
    /// A clock for a display refreshing every `interval` seconds.
    pub fn new(interval: f32) -> Self {
        Self { interval: interval.clamp(1. / 500., 1. / 20.), last: 0 }
    }

    /// The time to draw for a frame made `elapsed` seconds in.
    pub fn tick(&mut self, elapsed: f32) -> f32 {
        let n = (elapsed.max(0.) / self.interval).round() as u32;
        self.last = self.last.max(n);
        self.last as f32 * self.interval
    }
}

/// The finale's frame rate is the display's divided by this, so frames
/// come at a steady cadence at or under ~90 fps (143 Hz: every second
/// refresh, 71.5 fps; 60 Hz: every refresh). A steady rate looks smoother
/// than one that flips between every refresh and every other one.
pub fn refresh_divisor(interval: f32) -> u32 {
    let hz = 1. / interval.max(1e-3);
    (hz / 90.).ceil().max(1.) as u32
}

/// Whether, `since` seconds after the last frame went up, it is time for
/// the next one (each composition is waited for; half a refresh of slack
/// absorbs wake-up jitter).
pub fn frame_due(since: f32, interval: f32, divisor: u32) -> bool {
    since >= (divisor as f32 - 0.5) * interval
}

/// The p50, p95 and max of `values` (0s for none).
pub fn percentiles(values: &[f32]) -> (f32, f32, f32) {
    if values.is_empty() {
        return (0., 0., 0.);
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let pick = |q: f32| sorted[((sorted.len() - 1) as f32 * q).round() as usize];
    (pick(0.5), pick(0.95), sorted[sorted.len() - 1])
}

/// The frame log (see the module docs).
pub struct FrameLog {
    path: std::path::PathBuf,
    frames: Vec<FrameStat>,
    started: Instant,
}

impl FrameLog {
    /// A log if `BHIPPI_SPLASH_FRAMES` names a file.
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("BHIPPI_SPLASH_FRAMES")?;
        Some(Self { path: path.into(), frames: Vec::with_capacity(512), started: Instant::now() })
    }

    pub fn push(&mut self, frame: FrameStat) {
        self.frames.push(frame);
    }

    /// The log as text: a summary line, then a line per frame.
    pub fn report(frames: &[FrameStat]) -> String {
        let finale: Vec<f32> =
            frames.iter().filter(|f| f.finale > 0.).map(|f| f.dt * 1000.).collect();
        let idle: Vec<f32> =
            frames.iter().filter(|f| f.finale <= 0. && f.dt > 0.).map(|f| f.dt * 1000.).collect();
        let (p50, p95, max) = percentiles(&finale);
        let (i50, i95, imax) = percentiles(&idle);
        let late = finale.iter().filter(|&&ms| ms > 20.).count();
        let mut out = format!(
            "finale frames {} p50 {p50:.1} ms p95 {p95:.1} ms max {max:.1} ms late(>20ms) {late}\n\
             idle frames {} p50 {i50:.1} ms p95 {i95:.1} ms max {imax:.1} ms\n\
             at_s\tdt_ms\tfinale_s\twork_ms\tsys_ms\n",
            finale.len(),
            idle.len(),
        );
        for f in frames {
            let _ = writeln!(
                out,
                "{:.3}\t{:.2}\t{:.3}\t{:.2}\t{:.2}",
                f.at,
                f.dt * 1000.,
                f.finale,
                f.work_ms,
                f.sys_ms
            );
        }
        out
    }

    /// Writes the log (once, when the splash closes).
    pub fn write(&self) {
        let mut text = Self::report(&self.frames);
        let _ = writeln!(text, "# logged for {:.2} s", self.started.elapsed().as_secs_f32());
        let _ = std::fs::write(&self.path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_clock_snaps_to_refreshes_and_never_slows() {
        let i = 1. / 144.;
        let mut clock = FrameClock::new(i);
        assert_eq!(clock.tick(0.), 0.);
        // A little late or early: still that refresh's moment.
        assert!((clock.tick(i * 1.2) - i).abs() < 1e-6);
        assert!((clock.tick(i * 1.9) - 2. * i).abs() < 1e-6);
        // A missed refresh: the motion jumps to where it should be.
        assert!((clock.tick(i * 5.1) - 5. * i).abs() < 1e-6);
        // Never backwards.
        assert!((clock.tick(i * 4.) - 5. * i).abs() < 1e-6);
        // Silly refresh rates are clamped.
        assert!((FrameClock::new(0.).tick(1.) - 1.).abs() < 1e-3);
    }

    #[test]
    fn high_refresh_displays_get_a_steady_divided_rate() {
        assert_eq!(refresh_divisor(1. / 60.), 1);
        assert_eq!(refresh_divisor(1. / 75.), 1);
        assert_eq!(refresh_divisor(1. / 120.), 2);
        assert_eq!(refresh_divisor(1. / 143.), 2);
        assert_eq!(refresh_divisor(1. / 240.), 3);
        let i = 1. / 143.;
        // Every other refresh, jitter or not.
        assert!(!frame_due(i * 1.02, i, 2));
        assert!(frame_due(i * 1.98, i, 2));
        assert!(frame_due(i * 1.6, i, 2));
        assert!(frame_due(i * 0.9, i, 1));
    }

    #[test]
    fn percentiles_pick_from_the_sorted_values() {
        assert_eq!(percentiles(&[]), (0., 0., 0.));
        let values: Vec<f32> = (1..=100).rev().map(|v| v as f32).collect();
        let (p50, p95, max) = percentiles(&values);
        assert!((p50 - 50.).abs() <= 1.);
        assert!((p95 - 95.).abs() <= 1.);
        assert_eq!(max, 100.);
    }

    #[test]
    fn the_report_summarises_the_finale_apart() {
        let frame =
            |finale: f32, dt: f32| FrameStat { at: 0., dt, finale, work_ms: 1., sys_ms: 0. };
        let text = FrameLog::report(&[frame(-1., 0.016), frame(0.1, 0.016), frame(0.2, 0.05)]);
        let first = text.lines().next().unwrap_or_default();
        assert!(first.starts_with("finale frames 2"), "{first}");
        assert!(first.contains("late(>20ms) 1"), "{first}");
    }
}
