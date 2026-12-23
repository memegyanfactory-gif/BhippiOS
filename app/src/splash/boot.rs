//! What the start-up reports to the launch splash: each real step as it
//! starts and ends ([`StepId`]), and when the app window is drawn and may be
//! seen. Anything may report from any thread; the splash's thread reads a
//! [`Snapshot`] every frame. Without a splash (it is off) the reports are
//! still kept, for the one line about the start in the log.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use bhippi_core::AgentInfo;

use super::steps::{StepId, Steps};

/// The clock's start: when the process was created, not when `main` ran.
static CLOCK: OnceLock<(Instant, f32)> = OnceLock::new();
/// The app window has been let out from behind the splash.
static SHOWN: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Boot {
    steps: Steps,
    /// A splash is up and takes the app window when it is ready.
    splash: bool,
    /// The app window, drawn and waiting (cloaked), and since when.
    app: Option<(isize, f32)>,
    /// The splash has nothing to wait for (it was turned off, or the app
    /// window was shown without it): it goes.
    over: bool,
    shown: Option<async_channel::Sender<()>>,
}

static BOOT: Mutex<Option<Boot>> = Mutex::new(None);

fn boot() -> MutexGuard<'static, Option<Boot>> {
    BOOT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn with<R>(f: impl FnOnce(&mut Boot) -> R) -> R {
    f(boot().get_or_insert_with(Boot::default))
}

/// Starts the clock (first thing in `main`).
pub fn start_clock() {
    CLOCK.get_or_init(|| (Instant::now(), since_created().unwrap_or(0.)));
}

/// Seconds since the process was created.
pub fn now() -> f32 {
    let (at, before) = CLOCK.get_or_init(|| (Instant::now(), 0.));
    before + at.elapsed().as_secs_f32()
}

/// How long this process has existed, from Windows' own record of it (the
/// loader's work happens before `main` and counts too).
#[cfg(windows)]
fn since_created() -> Option<f32> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: fills the four FILETIMEs it is given, for this process.
    unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }.ok()?;
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    // 100 ns ticks since 1601 to seconds since 1970.
    let created = ticks as f64 / 1e7 - 11_644_473_600.;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let secs = (now.as_secs_f64() - created) as f32;
    (0. ..30.).contains(&secs).then_some(secs)
}

#[cfg(not(windows))]
fn since_created() -> Option<f32> {
    None
}

/// A splash is up from now on (its steps start over in the smoke's demo).
pub fn listen(fresh: bool) {
    with(|b| {
        if fresh {
            *b = Boot::default();
        }
        b.splash = true;
        b.over = false;
    });
    SHOWN.store(false, Ordering::SeqCst);
}

/// The splash has gone, or must go: nothing waits for it any more.
pub fn end() {
    with(|b| {
        b.splash = false;
        b.over = true;
    });
}

pub fn begin(step: StepId) {
    let at = now();
    with(|b| b.steps.begin(step, at));
}

/// `step` is done; `note` is what it found ("" for the usual word).
pub fn done(step: StepId, note: &str) {
    let at = now();
    with(|b| b.steps.done(step, at, note));
}

pub fn fail(step: StepId, why: &str) {
    with(|b| b.steps.fail(step, why));
}

/// Agent detection answered.
pub fn agents(found: &[AgentInfo]) {
    done(StepId::Agents, &agents_line(found));
}

/// The app window is drawn and waits, cloaked, for the splash to let it
/// out. `None` when no splash is there to do it: the caller shows it.
/// Otherwise the receiver hears when it is out.
pub fn app_ready(hwnd: isize) -> Option<async_channel::Receiver<()>> {
    let at = now();
    let (tx, rx) = async_channel::bounded(1);
    with(|b| {
        b.app = Some((hwnd, at));
        b.shown = Some(tx);
        b.splash.then_some(rx)
    })
}

/// The app window is out.
pub fn shown() {
    SHOWN.store(true, Ordering::SeqCst);
    if let Some(tx) = with(|b| b.shown.take()) {
        let _ = tx.try_send(());
    }
}

/// Whether the app window has been let out.
pub fn was_shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

/// The start-up as it stands.
pub struct Snapshot {
    pub steps: Steps,
    pub app: Option<(isize, f32)>,
    pub over: bool,
}

pub fn snapshot() -> Snapshot {
    with(|b| Snapshot { steps: b.steps.clone(), app: b.app, over: b.over })
}

/// The start in one line for the log: "ready in 0.9 s (Your data 48 ms, …)".
pub fn summary() -> String {
    let snapshot = snapshot();
    let ready = snapshot.app.map_or_else(now, |(_, at)| at);
    format!("ready in {} ({})", super::steps::duration(ready), snapshot.steps.times())
}

/// "Claude Code, Codex +3": the two main agents by name when installed, and
/// how many others were found.
pub fn agents_line(found: &[AgentInfo]) -> String {
    let mut main = Vec::new();
    let mut others = 0;
    for agent in found.iter().filter(|a| a.install.is_some()) {
        match agent.id.as_str() {
            "claude" | "codex" => main.push(agent.display_name.as_str()),
            id if id != crate::workspace::DEMO_AGENT => others += 1,
            _ => {}
        }
    }
    match (main.is_empty(), others) {
        (true, 0) => "none installed".into(),
        (true, n) => format!("{n} found"),
        (false, 0) => main.join(", "),
        (false, n) => format!("{} +{n}", main.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, name: &str, installed: bool) -> AgentInfo {
        AgentInfo {
            id: id.into(),
            display_name: name.into(),
            install: installed.then(|| bhippi_protocol::Install {
                path: std::path::PathBuf::from("x"),
                version: None,
                logged_in: None,
            }),
        }
    }

    #[test]
    fn the_agents_line_names_the_main_two_and_counts_the_rest() {
        let found = [
            agent("claude", "Claude Code", true),
            agent("codex", "Codex", false),
            agent("gemini", "Gemini CLI", true),
            agent("qwen", "Qwen Code", false),
            agent(crate::workspace::DEMO_AGENT, "Demo agent", true),
        ];
        assert_eq!(agents_line(&found), "Claude Code +1");
        assert_eq!(agents_line(&found[1..4]), "1 found");
        assert_eq!(agents_line(&[]), "none installed");
    }

    #[test]
    fn the_app_window_goes_to_the_splash_only_while_there_is_one() {
        listen(true);
        begin(StepId::Data);
        done(StepId::Data, "");
        assert_eq!(snapshot().steps.progress().0, 1);
        let heard = app_ready(7).expect("a splash is up");
        assert_eq!(snapshot().app.map(|(hwnd, _)| hwnd), Some(7));
        assert!(!was_shown());
        shown();
        assert!(was_shown() && heard.try_recv().is_ok());
        assert!(summary().contains("Your data"), "{}", summary());
        // Without one the caller shows the window itself.
        end();
        assert!(snapshot().over);
        assert!(app_ready(8).is_none());
    }

    #[test]
    fn the_clock_counts_from_the_process_start() {
        start_clock();
        let first = now();
        assert!(first >= 0.);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(now() > first);
    }
}
