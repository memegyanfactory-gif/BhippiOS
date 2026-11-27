//! The [`Controller`]: computer use with its guard rails. Every action
//! checks that computer use is on and not stopped for this run; input
//! actions also check the target window (an allow-listed app, not
//! elevated, not a password field) before anything is sent. While an agent
//! is in control the green glow overlay shows and Esc is watched: three presses
//! within 1.5 s stop it and revoke control for the rest of that run.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::control::{self, Button};
use crate::guard::{self, AllowList, Refusal, TripleEsc};
use crate::overlay::Overlay;

/// Longest screenshot edge sent to the agent.
pub const SHOT_EDGE: u32 = 1280;
/// The overlay goes away after this long without an action.
const IDLE: Duration = Duration::from_secs(45);
/// Esc presses this soon after our own input are ours, not the user's.
const QUIET: Duration = Duration::from_millis(200);

/// Settings › Computer use, read before every action.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputerConfig {
    pub enabled: bool,
    pub allow: AllowList,
}

/// What the app hears about computer use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputerEvent {
    /// An agent took control (the overlay is up).
    Controlling { run: String },
    /// Control ended on its own (no actions for a while).
    Released,
    /// The user stopped it; the run may not use the computer again.
    Stopped { run: String, reason: String },
}

/// A screenshot for the agent.
#[derive(Debug, Clone)]
pub struct Screenshot {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The front window, described for the agent.
    pub front: String,
}

#[derive(Default)]
struct State {
    revoked: HashSet<String>,
    active: Option<String>,
    last_action: Option<Instant>,
    /// The latest screenshot's size, per run.
    shot: Option<(String, (u32, u32))>,
    quiet_until: Option<Instant>,
    watching: bool,
}

struct Inner {
    config: Box<dyn Fn() -> ComputerConfig + Send + Sync>,
    state: Mutex<State>,
    overlay: Mutex<Option<Overlay>>,
    events: async_channel::Sender<ComputerEvent>,
    receiver: async_channel::Receiver<ComputerEvent>,
}

/// Computer use for the Orchestrator. Cheap to clone.
#[derive(Clone)]
pub struct Controller {
    inner: Arc<Inner>,
}

impl Controller {
    pub fn new(config: impl Fn() -> ComputerConfig + Send + Sync + 'static) -> Self {
        let (events, receiver) = async_channel::unbounded();
        Self {
            inner: Arc::new(Inner {
                config: Box::new(config),
                state: Mutex::new(State::default()),
                overlay: Mutex::new(None),
                events,
                receiver,
            }),
        }
    }

    pub fn events(&self) -> async_channel::Receiver<ComputerEvent> {
        self.inner.receiver.clone()
    }

    pub fn enabled(&self) -> bool {
        (self.inner.config)().enabled
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The run in control right now.
    pub fn controlling(&self) -> Option<String> {
        self.state().active.clone()
    }

    pub fn is_revoked(&self, run: &str) -> bool {
        self.state().revoked.contains(run)
    }

    /// Stops whatever run is in control and revokes it ("Chamunda end",
    /// the Stop button, Esc ×3). False when nothing was in control.
    pub fn stop(&self, reason: &str) -> bool {
        let run = {
            let mut state = self.state();
            let Some(run) = state.active.take() else { return false };
            state.revoked.insert(run.clone());
            run
        };
        self.overlay(false);
        let _ = self.inner.events.try_send(ComputerEvent::Stopped { run, reason: reason.into() });
        true
    }

    fn overlay(&self, show: bool) {
        let mut overlay = self.inner.overlay.lock().unwrap_or_else(PoisonError::into_inner);
        if overlay.is_none() && show {
            // The pill's Stop button; weak, so the overlay never keeps the
            // controller alive.
            let inner = Arc::downgrade(&self.inner);
            *overlay = Overlay::start(Arc::new(move || {
                if let Some(inner) = inner.upgrade() {
                    Controller { inner }.stop("Stop pressed");
                }
            }))
            .ok();
        }
        if let Some(overlay) = overlay.as_ref() {
            if show { overlay.show() } else { overlay.hide() }
        }
    }

    /// A ripple on the overlay where a click lands.
    fn ripple(&self, x: i32, y: i32) {
        let overlay = self.inner.overlay.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(overlay) = overlay.as_ref() {
            overlay.ripple(x, y);
        }
    }

    /// Checks that this run may act, and puts it in control.
    fn begin(&self, run: &str) -> Result<ComputerConfig, Refusal> {
        let config = (self.inner.config)();
        if !config.enabled {
            return Err(Refusal::Disabled);
        }
        let (newly, watch) = {
            let mut state = self.state();
            if state.revoked.contains(run) {
                return Err(Refusal::Stopped);
            }
            let newly = state.active.as_deref() != Some(run);
            state.active = Some(run.to_string());
            state.last_action = Some(Instant::now());
            let watch = !state.watching;
            state.watching = true;
            (newly, watch)
        };
        if newly {
            self.overlay(true);
            let _ = self.inner.events.try_send(ComputerEvent::Controlling { run: run.into() });
        }
        if watch {
            let this = self.clone();
            let _ = std::thread::Builder::new()
                .name("bhippi-computer-esc".into())
                .spawn(move || this.watch());
        }
        Ok(config)
    }

    /// Watches Esc while a run is in control; ends control when idle.
    fn watch(&self) {
        let mut esc = TripleEsc::default();
        let mut was_down = control::esc_down();
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let now = Instant::now();
            let down = control::esc_down();
            let (active, idle, quiet) = {
                let state = self.state();
                (
                    state.active.is_some(),
                    state.last_action.is_none_or(|t| now.saturating_duration_since(t) > IDLE),
                    state.quiet_until.is_some_and(|t| now < t),
                )
            };
            if !active {
                break;
            }
            if idle {
                self.state().active = None;
                self.overlay(false);
                let _ = self.inner.events.try_send(ComputerEvent::Released);
                break;
            }
            if down && !was_down && !quiet && esc.press(now) {
                self.stop("Esc pressed three times");
                break;
            }
            was_down = down;
        }
        self.state().watching = false;
    }

    /// Marks the next moments as our own input (Esc the agent sends is not a stop).
    fn quiet(&self) {
        self.state().quiet_until = Some(Instant::now() + QUIET);
    }

    fn done(&self) {
        let mut state = self.state();
        state.quiet_until = Some(Instant::now() + QUIET);
        state.last_action = Some(Instant::now());
    }

    /// A screenshot point to a screen point, using this run's latest screenshot.
    fn point(&self, run: &str, x: f64, y: f64) -> Result<(i32, i32), Refusal> {
        let shot = match &self.state().shot {
            Some((r, size)) if r == run => *size,
            _ => return Err(Refusal::NeedScreenshot),
        };
        guard::to_screen((x, y), shot, (0, 0), control::primary_size()).ok_or(Refusal::OffScreen)
    }

    fn check_window(&self, window: Option<isize>, allow: &AllowList) -> Result<String, Refusal> {
        let target = window.map(control::target);
        guard::check_target(target.as_ref(), allow)?;
        Ok(target.map(|t| t.title).unwrap_or_default())
    }

    pub fn screenshot(&self, run: &str) -> Result<Screenshot, String> {
        let config = self.begin(run).map_err(|r| r.to_string())?;
        let size = guard::shot_size(control::primary_size(), SHOT_EDGE);
        let rgba = control::capture_primary(size)?;
        let png = control::encode_png(rgba, size)?;
        self.state().shot = Some((run.to_string(), size));
        let front = match control::foreground().map(control::target) {
            Some(t) => {
                let exe =
                    t.exe.as_deref().and_then(guard::exe_key).unwrap_or_else(|| "unknown".into());
                let allowed = if t.exe.as_deref().is_some_and(|e| config.allow.allows(e)) {
                    "on the allow-list"
                } else {
                    "not on the allow-list"
                };
                format!("\"{}\" ({exe}, {allowed})", t.title)
            }
            None => "none".into(),
        };
        self.done();
        Ok(Screenshot { png, width: size.0, height: size.1, front })
    }

    pub fn click(
        &self,
        run: &str,
        x: f64,
        y: f64,
        button: Button,
        count: u32,
    ) -> Result<String, String> {
        let config = self.begin(run).map_err(|r| r.to_string())?;
        let (sx, sy) = self.point(run, x, y).map_err(|r| r.to_string())?;
        let title = self
            .check_window(control::window_at(sx, sy), &config.allow)
            .map_err(|r| r.to_string())?;
        self.quiet();
        self.ripple(sx, sy);
        let result = control::click(sx, sy, button, count);
        self.done();
        result.map(|_| format!("Clicked ({x}, {y}) in \"{title}\"."))
    }

    pub fn move_to(&self, run: &str, x: f64, y: f64) -> Result<String, String> {
        let config = self.begin(run).map_err(|r| r.to_string())?;
        let (sx, sy) = self.point(run, x, y).map_err(|r| r.to_string())?;
        let title = self
            .check_window(control::window_at(sx, sy), &config.allow)
            .map_err(|r| r.to_string())?;
        let result = control::move_to(sx, sy);
        self.done();
        result.map(|_| format!("Moved the pointer to ({x}, {y}) over \"{title}\"."))
    }

    pub fn scroll(&self, run: &str, x: f64, y: f64, dx: i32, dy: i32) -> Result<String, String> {
        let config = self.begin(run).map_err(|r| r.to_string())?;
        let (sx, sy) = self.point(run, x, y).map_err(|r| r.to_string())?;
        let title = self
            .check_window(control::window_at(sx, sy), &config.allow)
            .map_err(|r| r.to_string())?;
        self.quiet();
        let result = control::scroll(sx, sy, dx, dy);
        self.done();
        result.map(|_| format!("Scrolled in \"{title}\"."))
    }

    pub fn type_text(&self, run: &str, text: &str) -> Result<String, String> {
        let config = self.begin(run).map_err(|r| r.to_string())?;
        if guard::looks_like_card_number(text) {
            return Err(Refusal::Sensitive.to_string());
        }
        let title =
            self.check_window(control::foreground(), &config.allow).map_err(|r| r.to_string())?;
        if control::focused_is_password() == Some(true) {
            return Err(Refusal::Password.to_string());
        }
        self.quiet();
        let result = control::type_text(text);
        self.done();
        result.map(|_| format!("Typed {} characters into \"{title}\".", text.chars().count()))
    }

    pub fn key(&self, run: &str, keys: &str) -> Result<String, String> {
        let combos = crate::keys::parse(keys)?;
        let config = self.begin(run).map_err(|r| r.to_string())?;
        let title =
            self.check_window(control::foreground(), &config.allow).map_err(|r| r.to_string())?;
        self.quiet();
        let result = control::press(&combos);
        self.done();
        result.map(|_| format!("Pressed {keys} in \"{title}\"."))
    }
}
