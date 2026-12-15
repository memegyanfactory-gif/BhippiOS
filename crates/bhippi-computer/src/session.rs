//! The [`Controller`]: computer use with its guard rails. Every action
//! checks that computer use is on and not stopped for this chat; input
//! actions also check the target window (an allow-listed app or any app,
//! not elevated, not a password field, not the secure desktop) and whether
//! the action downloads or runs something, before anything is sent.
//!
//! While an agent is in control the green glow overlay shows and the
//! user's own input is watched through low-level hooks (see [`crate::stop`]):
//! moving the mouse (once the agent has started acting), a click, the wheel,
//! or Esc twice within a second stop it at once. So do the overlay's Stop
//! and the voice stop phrase. A stop lets go of anything Bhippi holds down,
//! ends the action in progress within a few keys, and refuses that chat's
//! computer use until the user allows it again.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::control::{self, Button};
use crate::glow::Action;
use crate::guard::{
    self, Act, ActionError, AllowList, EscStop, Policy, Refusal, Risky, Seen, Target,
};
use crate::look::{self, Settled};
use crate::overlay::Overlay;
use crate::stop::{JITTER_PX, RawKind, StopCause, StopDetector};

/// Longest screenshot edge sent to the agent (safe for every vision model
/// Bhippi runs); smaller screens are never upscaled.
pub const SHOT_EDGE: u32 = 1568;
/// The overlay goes away after this long without an action (an agent that
/// went quiet mid-turn; a finished turn hands control back at once, see
/// [`Controller::release`]).
const IDLE: Duration = Duration::from_secs(12);
/// Esc presses this soon after our own input are ours, not the user's
/// (only used when the hooks could not be installed).
const QUIET: Duration = Duration::from_millis(200);

/// Settings â€º Computer use, read before every action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerConfig {
    pub enabled: bool,
    pub allow: AllowList,
    /// Any app may be clicked and typed into, not just the allow-list.
    pub any_app: bool,
    /// Refuse administrator windows, password fields and card numbers (on by default).
    pub refuse_sensitive: bool,
    /// Downloads and running programs without asking (only with `any_app`).
    pub downloads_run: bool,
}

impl Default for ComputerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            allow: AllowList::default(),
            any_app: false,
            refuse_sensitive: true,
            downloads_run: false,
        }
    }
}

impl ComputerConfig {
    pub fn policy(&self) -> Policy {
        Policy { any_app: self.any_app, refuse_sensitive: self.refuse_sensitive }
    }

    /// Downloads and running programs go ahead without an approval card.
    pub fn risky_allowed(&self) -> bool {
        self.any_app && self.downloads_run
    }
}

/// What the app hears about computer use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputerEvent {
    /// An agent took control (the overlay is up).
    Controlling { run: String },
    /// Control ended without a stop: no actions for a while, or the run
    /// handed it back ([`Controller::release`]).
    Released,
    /// The user stopped it ("you moved the mouse"); that chat may not use
    /// the computer again until the user allows it. `takeover`: the user
    /// only took the mouse (a pause, see [`StopCause::is_takeover`]); else a
    /// hard stop (Stop, Esc twice, the stop phrase) that also ends the turn.
    Stopped { run: String, reason: String, takeover: bool },
    /// The user allowed a stopped chat again.
    Allowed { run: String },
}

/// A screenshot for the agent.
#[derive(Debug, Clone)]
pub struct Screenshot {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The front window, described for the agent.
    pub front: String,
    /// Where the pointer is, in this screenshot's pixels (a marker is drawn
    /// there); `None` when it is off the primary monitor or this is a zoom.
    pub pointer: Option<(u32, u32)>,
}

#[derive(Default)]
struct State {
    turn_active: Option<TurnGuard>,
    /// Stopped chats and why.
    revoked: HashMap<String, String>,
    /// The stopped chats of `revoked` whose stop was a takeover (paused).
    takeovers: HashSet<String>,
    active: Option<String>,
    last_action: Option<Instant>,
    /// The latest screenshot's size, per run.
    shot: Option<(String, (u32, u32))>,
    quiet_until: Option<Instant>,
    watching: bool,
    /// The run in control has acted (not just looked): mouse use stops it.
    armed: bool,
    /// The next approval belongs only to the action and window that requested it.
    approval: Option<PendingApproval>,
    /// When the user last used the mouse while the agent only looked.
    user_active_at: Option<Instant>,
}

type TurnGuard = Arc<dyn Fn(&str) -> bool + Send + Sync>;

struct PendingApproval {
    owner: String,
    risky: Risky,
    window: isize,
    process: u32,
    fingerprint: u64,
    asked: Instant,
    granted: bool,
}

impl State {
    /// Why `run` may not act: it was stopped, or the user took over.
    fn refusal(&self, run: &str) -> Option<Refusal> {
        let why = self.revoked.get(run)?.clone();
        Some(if self.takeovers.contains(run) {
            Refusal::TookOver(why)
        } else {
            Refusal::Stopped(why)
        })
    }
}

/// After the user's own mouse use, the agent waits this long before acting.
const USER_SETTLE: Duration = Duration::from_millis(1500);

struct Inner {
    config: Box<dyn Fn() -> ComputerConfig + Send + Sync>,
    state: Mutex<State>,
    /// One physical action at a time across all chats. Never queue an old click.
    input: Mutex<()>,
    overlay: Mutex<Option<Overlay>>,
    events: async_channel::Sender<ComputerEvent>,
    receiver: async_channel::Receiver<ComputerEvent>,
}

/// Computer use for agents. Cheap to clone.
#[derive(Clone)]
pub struct Controller {
    inner: Arc<Inner>,
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}â€¦", text.chars().take(max).collect::<String>())
    }
}

impl Controller {
    pub fn new(config: impl Fn() -> ComputerConfig + Send + Sync + 'static) -> Self {
        let (events, receiver) = async_channel::unbounded();
        Self {
            inner: Arc::new(Inner {
                config: Box::new(config),
                state: Mutex::new(State::default()),
                input: Mutex::new(()),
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

    fn input(&self) -> Result<std::sync::MutexGuard<'_, ()>, Refusal> {
        self.inner.input.try_lock().map_err(|_| Refusal::Busy)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The run in control right now.
    pub fn controlling(&self) -> Option<String> {
        self.state().active.clone()
    }

    /// Check under the ownership lock so an in-flight capture cannot
    /// reacquire control after the core has ended its turn.
    pub fn set_turn_guard(&self, guard: impl Fn(&str) -> bool + Send + Sync + 'static) {
        self.state().turn_active = Some(Arc::new(guard));
    }

    pub fn is_revoked(&self, run: &str) -> bool {
        self.state().revoked.contains_key(run)
    }

    /// Stopped chats and why, for Settings.
    pub fn stopped(&self) -> Vec<(String, String)> {
        let mut list: Vec<(String, String)> =
            self.state().revoked.iter().map(|(r, w)| (r.clone(), w.clone())).collect();
        list.sort();
        list
    }

    /// Lets a stopped chat use the computer again. False when it was not stopped.
    pub fn reallow(&self, run: &str) -> bool {
        let was = {
            let mut state = self.state();
            state.takeovers.remove(run);
            state.revoked.remove(run).is_some()
        };
        if was {
            let _ = self.inner.events.try_send(ComputerEvent::Allowed { run: run.into() });
        }
        was
    }

    /// One download or program run the user allowed on an approval card.
    pub fn grant_once(&self, run: &str, risky: Risky) {
        self.grant_pending(run, risky);
    }

    pub fn grant_pending(&self, run: &str, risky: Risky) -> bool {
        let mut state = self.state();
        if state.active.as_deref() == Some(run)
            && let Some(approval) = &mut state.approval
            && approval.owner == run
            && approval.risky == risky
            && approval.asked.elapsed() < IDLE
        {
            approval.granted = true;
            return true;
        }
        false
    }

    /// Stops whatever run is in control and revokes it. False when nothing
    /// was in control.
    pub fn stop(&self, reason: &str) -> bool {
        self.stop_cause(StopCause::Other(reason.into()))
    }

    /// Stops the run in control: lets go of held keys and buttons, hides
    /// the overlay and refuses that chat until the user allows it again.
    /// A takeover ([`StopCause::is_takeover`]) pauses it the same way; the
    /// event says which kind it was.
    pub fn stop_cause(&self, cause: StopCause) -> bool {
        let reason = cause.reason();
        let takeover = cause.is_takeover();
        let run = {
            let mut state = self.state();
            let Some(run) = state.active.take() else { return false };
            state.revoked.insert(run.clone(), reason.clone());
            if takeover {
                state.takeovers.insert(run.clone());
            } else {
                state.takeovers.remove(&run);
            }
            state.approval = None;
            state.shot = None;
            state.armed = false;
            run
        };
        control::release_held();
        self.clear_marks();
        self.overlay(false);
        let _ = self.inner.events.try_send(ComputerEvent::Stopped { run, reason, takeover });
        true
    }

    /// The run hands control back (its turn ended): the overlay goes away
    /// at once and anything held is let go, without blocking the chat.
    /// False when `run` was not in control.
    pub fn release(&self, run: &str) -> bool {
        {
            let mut state = self.state();
            if state.active.as_deref() != Some(run) {
                return false;
            }
            state.active = None;
            state.approval = None;
            state.shot = None;
            state.armed = false;
        }
        control::release_held();
        self.overlay(false);
        let _ = self.inner.events.try_send(ComputerEvent::Released);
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
                    Controller { inner }.stop_cause(StopCause::StopButton);
                }
            }))
            .ok();
        }
        if let Some(overlay) = overlay.as_ref() {
            if show { overlay.show() } else { overlay.hide() }
        }
    }

    /// Takes down anything drawn on the screen.
    fn clear_marks(&self) {
        let overlay = self.inner.overlay.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(overlay) = overlay.as_ref() {
            overlay.clear_marks();
        }
    }

    fn indicate(&self, run: &str, action: Action) {
        let state = self.state();
        if state.active.as_deref() != Some(run) {
            return;
        }
        if let Some(overlay) =
            self.inner.overlay.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
        {
            overlay.indicate(action);
        }
    }

    /// A ripple on the overlay where a click lands.
    fn ripple(&self, x: i32, y: i32) {
        let overlay = self.inner.overlay.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(overlay) = overlay.as_ref() {
            overlay.ripple(x, y);
        }
    }

    /// Checks that this run may act, and puts it in control. `acting`:
    /// it is about to send input (not just look), so mouse use stops it.
    fn begin(&self, run: &str, acting: bool) -> Result<ComputerConfig, Refusal> {
        let config = (self.inner.config)();
        if !config.enabled {
            return Err(Refusal::Disabled);
        }
        let now = Instant::now();
        let (newly, watch) = {
            let mut state = self.state();
            if state.turn_active.as_ref().is_some_and(|active| !active(run)) {
                return Err(Refusal::Stopped("the turn has ended".into()));
            }
            if let Some(refusal) = state.refusal(run) {
                return Err(refusal);
            }
            let busy = state.active.as_deref().is_some_and(|other| other != run)
                && state.last_action.is_some_and(|t| now.saturating_duration_since(t) < IDLE);
            if busy {
                return Err(Refusal::Busy);
            }
            // Never start acting under the user's hand.
            if acting
                && !state.armed
                && state
                    .user_active_at
                    .is_some_and(|t| now.saturating_duration_since(t) < USER_SETTLE)
            {
                return Err(Refusal::UserActive);
            }
            let newly = state.active.as_deref() != Some(run);
            if newly {
                state.approval = None;
                state.shot = None;
                state.armed = false;
            }
            state.armed |= acting;
            state.active = Some(run.to_string());
            state.last_action = Some(now);
            let watch = !state.watching;
            state.watching = true;
            (newly, watch)
        };
        if newly {
            self.overlay(true);
            let mut state = self.state();
            if state.active.as_deref() != Some(run) {
                if watch {
                    state.watching = false;
                }
                let hide = state.active.is_none();
                drop(state);
                if hide {
                    self.overlay(false);
                }
                return Err(Refusal::Stopped("control ended".into()));
            }
            let _ = self.inner.events.try_send(ComputerEvent::Controlling { run: run.into() });
        }
        if watch {
            let this = self.clone();
            let spawned = std::thread::Builder::new()
                .name("bhippi-computer-watch".into())
                .spawn(move || this.watch());
            if spawned.is_err() {
                // Never act unwatched.
                self.state().watching = false;
                self.stop_cause(StopCause::Other("the stop watch could not start".into()));
                return Err(Refusal::Stopped("the stop watch could not start".into()));
            }
        }
        if acting {
            // What was drawn explained the screen as it was.
            self.clear_marks();
        }
        Ok(config)
    }

    /// Watches the user's input while a run is in control; ends control
    /// when idle.
    fn watch(&self) {
        let (sink, events) = mpsc::channel();
        let mut hooks = match crate::hooks::Hooks::start(sink) {
            Ok(hooks) => Some(hooks),
            Err(err) => {
                eprintln!("computer use: {err}; watching by polling instead");
                None
            }
        };
        let hooked = hooks.is_some();
        let mut watched: Option<String> = None;
        let mut detector = StopDetector::new(control::cursor_pos());
        // The polling fallback (no hooks).
        let mut esc = EscStop::default();
        let mut was_down = control::esc_down();
        let mut anchor = control::cursor_pos();
        let mut user_pos = control::cursor_pos();
        loop {
            let first = events.recv_timeout(Duration::from_millis(20));
            let now = Instant::now();
            let (active, idle, quiet, armed) = {
                let mut state = self.state();
                if state.active.is_none() {
                    // Unhooked before another watch may start.
                    drop(hooks.take());
                    state.watching = false;
                    break;
                }
                (
                    state.active.clone(),
                    state.last_action.is_none_or(|t| now.saturating_duration_since(t) > IDLE),
                    state.quiet_until.is_some_and(|t| now < t),
                    state.armed,
                )
            };
            if idle {
                // A new command may have arrived since the watchdog sampled the clock.
                if let Ok(_input) = self.input()
                    && let Some(run) = active.as_deref()
                {
                    let still_idle = self.state().last_action.is_none_or(|t| t.elapsed() > IDLE);
                    if still_idle {
                        self.release(run);
                    }
                }
                continue;
            }
            if active != watched {
                // Another run took over: start from where the pointer is.
                watched = active;
                detector = StopDetector::new(control::cursor_pos());
                anchor = control::cursor_pos();
                esc.reset();
            }
            detector.set_armed(armed);
            let mut cause = None;
            for event in first.ok().into_iter().chain(events.try_iter()) {
                if let Some(c) = detector.on_event(&event) {
                    cause = Some(c);
                    break;
                }
                // The user's own mouse use while the agent only looks
                // (jitter aside) holds off its first action for a moment.
                if !armed && !event.is_ours() {
                    let used = match event.kind {
                        RawKind::Move { x, y } => {
                            let moved = user_pos.is_none_or(|(px, py): (i32, i32)| {
                                let (dx, dy) = (i64::from(x - px), i64::from(y - py));
                                dx * dx + dy * dy >= i64::from(JITTER_PX * JITTER_PX)
                            });
                            if moved {
                                user_pos = Some((x, y));
                            }
                            moved
                        }
                        RawKind::Button { .. } | RawKind::Wheel { .. } => true,
                        RawKind::Key { .. } => false,
                    };
                    if used {
                        self.state().user_active_at = Some(event.at);
                    }
                }
            }
            if !hooked {
                let down = control::esc_down();
                if down && !was_down && !quiet && esc.press(now) {
                    cause = cause.or(Some(StopCause::EscTwice));
                }
                was_down = down;
                if let Some(pos) = control::cursor_pos() {
                    match anchor {
                        Some(a) if armed && !quiet => {
                            let (dx, dy) = (i64::from(pos.0 - a.0), i64::from(pos.1 - a.1));
                            if dx * dx + dy * dy >= i64::from(JITTER_PX * JITTER_PX) {
                                cause = cause.or(Some(StopCause::MovedMouse));
                            }
                        }
                        _ => anchor = Some(pos),
                    }
                }
            }
            if let Some(cause) = cause {
                self.stop_cause(cause);
            }
        }
    }

    /// Marks the next moments as our own input (only matters without hooks).
    fn quiet(&self) {
        self.state().quiet_until = Some(Instant::now() + QUIET);
    }

    fn done(&self) {
        let mut state = self.state();
        state.quiet_until = Some(Instant::now() + QUIET);
        state.last_action = Some(Instant::now());
    }

    /// Whether `run` is still in control (an action in progress checks this
    /// between keys and ends early once the user stopped it).
    fn go_on(&self, run: &str) -> impl Fn() -> bool + use<> {
        let this = self.clone();
        let run = run.to_string();
        move || {
            let state = this.state();
            state.active.as_deref() == Some(run.as_str()) && !state.revoked.contains_key(&run)
        }
    }

    /// A screenshot point to a screen point, using this run's latest screenshot.
    fn point(&self, run: &str, x: f64, y: f64) -> Result<(i32, i32), Refusal> {
        let shot = match &self.state().shot {
            Some((r, size)) if r == run => *size,
            _ => return Err(Refusal::NeedScreenshot),
        };
        guard::to_screen((x, y), shot, (0, 0), control::primary_size())
            .ok_or(Refusal::OffScreen(shot.0, shot.1))
    }

    /// The window an action lands in, checked against the policy.
    fn target(&self, window: Option<isize>, config: &ComputerConfig) -> Result<Target, Refusal> {
        if !control::input_desktop_is_default() {
            return Err(Refusal::SecureDesktop);
        }
        let target = window.map(control::target);
        guard::check_target(target.as_ref(), &config.allow, config.policy())?;
        target.ok_or(Refusal::NoWindow)
    }

    /// Downloads and program runs need the user's yes, unless allowed in Settings.
    #[allow(clippy::too_many_arguments)]
    fn check_risky(
        &self,
        run: &str,
        config: &ComputerConfig,
        act: Act<'_>,
        target: &Target,
        window: Option<isize>,
        pointer: Option<(i32, i32, Button, &[u16])>,
        seen: Seen<'_>,
    ) -> Result<(), ActionError> {
        use std::hash::{Hash, Hasher};
        let window = window.ok_or(Refusal::NoWindow)?;
        let process = crate::win::pid_of(crate::win::hwnd(window));
        let mut digest = std::collections::hash_map::DefaultHasher::new();
        target.exe.hash(&mut digest);
        target.title.hash(&mut digest);
        pointer.hash(&mut digest);
        std::mem::discriminant(&act).hash(&mut digest);
        match act {
            Act::Click { count } => count.hash(&mut digest),
            Act::Type(value) | Act::Keys(value) => value.hash(&mut digest),
        }
        let fingerprint = digest.finish();
        let risk = guard::risk_of(act, target.exe.as_deref(), &target.title, seen);
        let last = self.state().approval.take();
        if let Some(approved) = last.filter(|request| request.granted) {
            if approved.owner != run
                || Some(approved.risky) != risk
                || approved.window != window
                || approved.process != process
                || process == 0
                || approved.fingerprint != fingerprint
                || approved.asked.elapsed() >= IDLE
            {
                return Err("Approval expired or target changed. Inspect the screen again.".into());
            }
            return Ok(());
        }
        let Some(risky) = risk else { return Ok(()) };
        // Deleting, sending, paying and installing ask whatever the settings.
        if config.risky_allowed() && !risky.every_time() {
            return Ok(());
        }
        self.state().approval = Some(PendingApproval {
            owner: run.to_owned(),
            risky,
            window,
            process,
            fingerprint,
            asked: Instant::now(),
            granted: false,
        });
        let exe = target.exe.as_deref().and_then(guard::exe_key).unwrap_or_else(|| "?".into());
        self.indicate(run, Action::Approval);
        let on = seen.on.map(|c| format!(" {}", c.label())).unwrap_or_default();
        let doing = match act {
            Act::Click { count } if count >= 2 => format!("double-clicking{on}"),
            Act::Click { .. } => format!("clicking{on}"),
            Act::Type(text) => format!("typing \"{}\"", clip(text, 80)),
            Act::Keys(keys) => format!("pressing {keys}"),
        };
        Err(ActionError::NeedsApproval {
            risky,
            what: format!("{doing} in \"{}\" ({exe})", clip(&target.title, 60)),
        })
    }

    pub fn screenshot(&self, run: &str) -> Result<Screenshot, String> {
        let _input = self.input().map_err(|err| err.to_string())?;
        let config = self.begin(run, false).map_err(|r| r.to_string())?;
        let size = guard::shot_size(control::primary_size(), SHOT_EDGE);
        self.indicate(run, Action::Read);
        let mut rgba = control::capture_primary(size)?;
        // The capture leaves the pointer out: mark where it is.
        let pointer = control::cursor_pos()
            .and_then(|at| look::pointer_in_shot(at, (0, 0), control::primary_size(), size));
        if let Some(at) = pointer {
            look::draw_pointer(&mut rgba, size, at);
        }
        let png = control::encode_png(rgba, size)?;
        {
            let mut state = self.state();
            if state.active.as_deref() != Some(run) {
                return Err("Control ended during screen capture.".into());
            }
            state.shot = Some((run.to_string(), size));
        }
        let front = self.front(&config);
        self.done();
        Ok(Screenshot { png, width: size.0, height: size.1, front, pointer })
    }

    /// The front window, described for the agent.
    fn front(&self, config: &ComputerConfig) -> String {
        match control::foreground().map(control::target) {
            Some(t) => {
                let exe =
                    t.exe.as_deref().and_then(guard::exe_key).unwrap_or_else(|| "unknown".into());
                let allowed = if config.any_app {
                    "any app allowed"
                } else if t.exe.as_deref().is_some_and(|e| config.allow.allows(e)) {
                    "on the allow-list"
                } else {
                    "not on the allow-list"
                };
                format!("\"{}\" ({exe}, {allowed})", t.title)
            }
            None => "none".into(),
        }
    }

    /// A region of the latest screenshot (`[x0, y0, x1, y1]` in its pixels),
    /// captured from the real screen at full resolution (never upscaled,
    /// longest edge at most [`SHOT_EDGE`]). Coordinates for the other
    /// actions stay those of the full screenshot.
    pub fn zoom(&self, run: &str, region: [f64; 4]) -> Result<Screenshot, String> {
        let _input = self.input().map_err(|err| err.to_string())?;
        let config = self.begin(run, false).map_err(|r| r.to_string())?;
        let shot = match &self.state().shot {
            Some((r, size)) if r == run => *size,
            _ => return Err(Refusal::NeedScreenshot.to_string()),
        };
        let rect = look::zoom_rect(region, shot, (0, 0), control::primary_size())?;
        let size = guard::shot_size((rect.width, rect.height), SHOT_EDGE);
        self.indicate(run, Action::Read);
        let rgba = control::capture_rect(rect, size)?;
        let png = control::encode_png(rgba, size)?;
        if self.state().active.as_deref() != Some(run) {
            return Err("Control ended during screen capture.".into());
        }
        let front = self.front(&config);
        self.done();
        Ok(Screenshot { png, width: size.0, height: size.1, front, pointer: None })
    }

    /// Waits until the screen stops changing (at most `max`, ending at once
    /// on a stop). Sends nothing.
    pub fn settle(&self, run: &str, max: Duration) -> Settled {
        let size = guard::shot_size(control::primary_size(), look::THUMB_EDGE);
        let go_on = self.go_on(run);
        let settled = look::settle(
            || control::capture_primary(size).ok(),
            &go_on,
            std::thread::sleep,
            look::SETTLE_STEP,
            max,
        );
        if go_on() {
            self.state().last_action = Some(Instant::now());
        }
        settled
    }

    /// Waits `time` (ending early on a stop) while staying in control.
    pub fn wait(&self, run: &str, time: Duration) -> Result<String, ActionError> {
        let _input = self.input()?;
        self.begin(run, false)?;
        self.indicate(run, Action::Wait);
        let go_on = self.go_on(run);
        let finished = look::wait_while(time, &go_on, |step| {
            std::thread::sleep(step);
            // Waiting is not idling: the overlay stays.
            self.state().last_action = Some(Instant::now());
        });
        if !finished {
            return Err(self.stopped_refusal(run).into());
        }
        self.done();
        Ok(format!("Waited {} ms.", time.as_millis()))
    }

    /// The front window's controls as text (UI Automation): role, name and
    /// centre in screenshot pixels. Sets the coordinate space like a
    /// screenshot does, so the agent may click what it lists.
    pub fn ui(&self, run: &str) -> Result<String, String> {
        let _input = self.input().map_err(|err| err.to_string())?;
        let config = self.begin(run, false).map_err(|r| r.to_string())?;
        if !control::input_desktop_is_default() {
            return Err(Refusal::SecureDesktop.to_string());
        }
        let window = control::foreground().ok_or_else(|| Refusal::NoWindow.to_string())?;
        self.indicate(run, Action::Read);
        let controls = crate::ui::read(window, crate::ui::READ_LIMIT)?;
        let screen = control::primary_size();
        let size = guard::shot_size(screen, SHOT_EDGE);
        {
            let mut state = self.state();
            if state.active.as_deref() != Some(run) {
                return Err("Control ended while reading the window.".into());
            }
            state.shot = Some((run.to_string(), size));
        }
        let front = self.front(&config);
        self.done();
        Ok(format!(
            "In front: {front}. Coordinates are pixels of a {}x{} screenshot.\n{}",
            size.0,
            size.1,
            crate::ui::describe(&controls, (0, 0), screen, size)
        ))
    }

    /// Draws marks on the screen to explain something (`marks`: the tool's
    /// JSON list, points and regions in the latest screenshot's pixels, see
    /// [`crate::draw::parse`]) for `seconds` (0: the default; capped). The
    /// marks take no input and are left out of screenshots; they go on the
    /// agent's next input action, on a stop, when the user presses Esc, or
    /// with [`Self::clear_drawing`]. They outlive the turn, so the user can
    /// read them after the agent has answered.
    pub fn draw(
        &self,
        run: &str,
        marks: &serde_json::Value,
        seconds: u64,
    ) -> Result<String, String> {
        let _input = self.input().map_err(|err| err.to_string())?;
        self.begin(run, false).map_err(|r| r.to_string())?;
        let shot = match &self.state().shot {
            Some((r, size)) if r == run => *size,
            _ => return Err(Refusal::NeedScreenshot.to_string()),
        };
        let screen = control::primary_size();
        let marks =
            crate::draw::parse(marks, &|x, y| guard::to_screen((x, y), shot, (0, 0), screen))?;
        let seconds = match seconds {
            0 => crate::draw::DEFAULT_SECONDS,
            s => s.min(crate::draw::MAX_SECONDS),
        };
        let count = marks.len();
        {
            let overlay = self.inner.overlay.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(overlay) = overlay.as_ref() else {
                return Err("The screen overlay is not available, so nothing was drawn.".into());
            };
            // A small picture of the screen, so each mark is black or white
            // to suit what is behind it (dark if it cannot be read).
            let small = guard::shot_size(screen, 240);
            let backdrop = control::capture_primary(small).map_or_else(
                |_| crate::draw::Backdrop::flat(32),
                |rgba| crate::draw::Backdrop::from_rgba(&rgba, small),
            );
            overlay.draw(marks, backdrop, Duration::from_secs(seconds));
        }
        self.done();
        Ok(format!(
            "Drew {count} mark{} for {seconds} s. The user sees them; your screenshots do not. \
             They clear on your next click, key or scroll, when the user presses Esc, or with \
             computer_clear.",
            if count == 1 { "" } else { "s" }
        ))
    }

    /// Takes down what [`Self::draw`] drew.
    pub fn clear_drawing(&self, run: &str) -> Result<String, String> {
        let _input = self.input().map_err(|err| err.to_string())?;
        self.begin(run, false).map_err(|r| r.to_string())?;
        self.clear_marks();
        self.done();
        Ok("Cleared the drawing.".into())
    }

    pub fn click(
        &self,
        run: &str,
        x: f64,
        y: f64,
        button: Button,
        count: u32,
    ) -> Result<String, ActionError> {
        self.click_with(run, x, y, button, count, &[])
    }

    /// Like [`Self::click`], holding `modifiers` (virtual keys, see
    /// [`crate::keys::parse_modifiers`]) for the clicks only.
    pub fn click_with(
        &self,
        run: &str,
        x: f64,
        y: f64,
        button: Button,
        count: u32,
        modifiers: &[u16],
    ) -> Result<String, ActionError> {
        let _input = self.input()?;
        let config = self.begin(run, true)?;
        let (sx, sy) = self.point(run, x, y)?;
        let window = control::window_at(sx, sy);
        let target = self.target(window, &config)?;
        // What is there, read before the click changes it.
        let named = crate::ui::at_point(sx, sy, crate::ui::POINT_LIMIT);
        self.check_risky(
            run,
            &config,
            Act::Click { count },
            &target,
            window,
            Some((sx, sy, button, modifiers)),
            Seen { on: named.as_ref(), send_nearby: false },
        )?;
        if control::window_at(sx, sy) != window {
            return Err("The click target changed. Inspect the screen again.".into());
        }
        if !(self.go_on(run))() {
            return Err(self.stopped_refusal(run).into());
        }
        self.quiet();
        self.indicate(run, if count >= 2 { Action::Double } else { Action::Click });
        let go_on = self.go_on(run);
        let result = control::click_while(sx, sy, button, count, modifiers, &|| {
            go_on() && control::window_at(sx, sy) == window
        });
        if result.is_ok() && go_on() {
            self.ripple(sx, sy);
        }
        self.done();
        let held = crate::keys::modifiers_label(modifiers);
        let what = match named {
            Some(control) => format!("{held}clicked {} at ({x}, {y})", control.label()),
            None => format!("{held}clicked ({x}, {y})"),
        };
        let mut what: Vec<char> = what.chars().collect();
        what[0] = what[0].to_ascii_uppercase();
        let what: String = what.into_iter().collect();
        result.map(|_| format!("{what} in \"{}\".", target.title)).map_err(Into::into)
    }

    /// Drags with `button` from one screenshot point to another: press,
    /// glide, let go. Both ends must be in windows computer use may act on;
    /// the button is let go of on every path, a stop included.
    pub fn drag(
        &self,
        run: &str,
        from: (f64, f64),
        to: (f64, f64),
        button: Button,
    ) -> Result<String, ActionError> {
        let _input = self.input()?;
        let config = self.begin(run, true)?;
        let (fx, fy) = self.point(run, from.0, from.1)?;
        let (tx, ty) = self.point(run, to.0, to.1)?;
        let window = control::window_at(fx, fy);
        let target = self.target(window, &config)?;
        let drop_on = self.target(control::window_at(tx, ty), &config)?;
        self.check_risky(
            run,
            &config,
            Act::Click { count: 1 },
            &target,
            window,
            Some((fx, fy, button, &[])),
            Seen::default(),
        )?;
        if control::window_at(fx, fy) != window {
            return Err("The drag target changed. Inspect the screen again.".into());
        }
        if !(self.go_on(run))() {
            return Err(self.stopped_refusal(run).into());
        }
        self.quiet();
        self.indicate(run, Action::Drag);
        let go_on = self.go_on(run);
        let result = control::drag((fx, fy), (tx, ty), button, &|| {
            let ok = go_on();
            if ok {
                self.quiet();
            }
            ok
        });
        self.done();
        match result {
            Ok(()) => Ok(format!(
                "Dragged from ({}, {}) in \"{}\" to ({}, {}) in \"{}\".",
                from.0, from.1, target.title, to.0, to.1, drop_on.title
            )),
            Err(_) if !go_on() => Err(self.stopped_refusal(run).into()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn move_to(&self, run: &str, x: f64, y: f64) -> Result<String, ActionError> {
        let _input = self.input()?;
        let config = self.begin(run, true)?;
        let (sx, sy) = self.point(run, x, y)?;
        let target = self.target(control::window_at(sx, sy), &config)?;
        self.quiet();
        self.indicate(run, Action::Move);
        if !(self.go_on(run))() {
            return Err(self.stopped_refusal(run).into());
        }
        let result = control::glide_while(sx, sy, &self.go_on(run));
        self.done();
        result
            .map(|_| format!("Moved the pointer to ({x}, {y}) over \"{}\".", target.title))
            .map_err(Into::into)
    }

    pub fn scroll(
        &self,
        run: &str,
        x: f64,
        y: f64,
        dx: i32,
        dy: i32,
    ) -> Result<String, ActionError> {
        self.scroll_with(run, x, y, dx, dy, &[])
    }

    /// Like [`Self::scroll`], holding `modifiers` for the wheel only
    /// (Ctrl+wheel zooms in most apps).
    pub fn scroll_with(
        &self,
        run: &str,
        x: f64,
        y: f64,
        dx: i32,
        dy: i32,
        modifiers: &[u16],
    ) -> Result<String, ActionError> {
        let _input = self.input()?;
        let config = self.begin(run, true)?;
        let (sx, sy) = self.point(run, x, y)?;
        let window = control::window_at(sx, sy);
        let target = self.target(window, &config)?;
        self.quiet();
        self.indicate(run, Action::scroll(dx, dy));
        if !(self.go_on(run))() {
            return Err(self.stopped_refusal(run).into());
        }
        let go_on = self.go_on(run);
        let result = control::scroll_while(sx, sy, dx, dy, modifiers, &|| {
            go_on() && control::window_at(sx, sy) == window
        });
        self.done();
        result.map(|_| format!("Scrolled in \"{}\".", target.title)).map_err(Into::into)
    }

    pub fn type_text(&self, run: &str, text: &str) -> Result<String, ActionError> {
        let _input = self.input()?;
        let config = self.begin(run, true)?;
        if config.refuse_sensitive && guard::looks_like_card_number(text) {
            return Err(Refusal::Sensitive.into());
        }
        let window = control::foreground();
        let target = self.target(window, &config)?;
        if config.refuse_sensitive && control::focused_is_password() == Some(true) {
            return Err(Refusal::Password.into());
        }
        let (focused, send_nearby) = self.look_at_focus(window, text.contains('\n'));
        let seen = Seen { on: focused.as_ref(), send_nearby };
        self.check_risky(run, &config, Act::Type(text), &target, window, None, seen)?;
        self.quiet();
        let go_on = self.go_on(run);
        self.indicate(run, Action::Type);
        let result = control::type_text_while(text, &|| {
            let ok = go_on() && control::foreground() == window;
            if ok {
                self.quiet();
            }
            ok
        });
        self.done();
        match result {
            Ok(()) => {
                Ok(format!("Typed {} characters into \"{}\".", text.chars().count(), target.title))
            }
            Err(_) if !go_on() => Err(self.stopped_refusal(run).into()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn key(&self, run: &str, keys: &str) -> Result<String, ActionError> {
        self.key_with(run, keys, 1, Duration::ZERO)
    }

    /// Like [`Self::key`], pressing the combos `repeat` times, or (one
    /// combo, `hold` not zero) holding it down for `hold`.
    pub fn key_with(
        &self,
        run: &str,
        keys: &str,
        repeat: u32,
        hold: Duration,
    ) -> Result<String, ActionError> {
        let combos = crate::keys::parse(keys)?;
        let plan = crate::keys::plan(combos.len(), repeat, hold)?;
        let _input = self.input()?;
        let config = self.begin(run, true)?;
        let window = control::foreground();
        let target = self.target(window, &config)?;
        let lower = keys.to_lowercase();
        let names: Vec<&str> = lower.split(|c: char| c == '+' || c.is_whitespace()).collect();
        let enter = names.iter().any(|n| matches!(*n, "enter" | "return"));
        let (focused, send_nearby) = if enter
            || names.iter().any(|n| matches!(*n, "delete" | "del" | "space" | "spacebar"))
        {
            self.look_at_focus(window, enter)
        } else {
            (None, false)
        };
        let seen = Seen { on: focused.as_ref(), send_nearby };
        self.check_risky(run, &config, Act::Keys(keys), &target, window, None, seen)?;
        self.quiet();
        let go_on = self.go_on(run);
        self.indicate(run, Action::Key);
        let same = || {
            let ok = go_on() && control::foreground() == window;
            if ok {
                self.quiet();
            }
            ok
        };
        let (result, how) = match plan {
            crate::keys::Plan::Hold(time) => (
                control::hold_while(&combos[0], time, &same),
                format!("Held {keys} for {} ms", time.as_millis()),
            ),
            crate::keys::Plan::Press(1) => {
                (control::press_while(&combos, &same), format!("Pressed {keys}"))
            }
            crate::keys::Plan::Press(times) => {
                let mut result = Ok(());
                for _ in 0..times {
                    result = control::press_while(&combos, &same);
                    if result.is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                (result, format!("Pressed {keys} {times} times"))
            }
        };
        self.done();
        match result {
            Ok(()) => Ok(format!("{how} in \"{}\".", target.title)),
            Err(_) if !go_on() => Err(self.stopped_refusal(run).into()),
            Err(err) => Err(err.into()),
        }
    }

    /// The focused control, and (when `sending` could happen: Enter while
    /// writing) whether the window offers a Send control. Read through UI
    /// Automation with short limits; an app that does not answer in time
    /// counts as "nothing seen".
    fn look_at_focus(
        &self,
        window: Option<isize>,
        sending: bool,
    ) -> (Option<crate::ui::Control>, bool) {
        let focused = crate::ui::focused(crate::ui::POINT_LIMIT);
        let writing = focused.as_ref().is_some_and(|c| matches!(c.kind, 50004 | 50030));
        let send_nearby = sending
            && writing
            && window
                .and_then(|w| crate::ui::read(w, crate::ui::SEND_LIMIT).ok())
                .is_some_and(|controls| guard::offers_send(&controls));
        (focused, send_nearby)
    }

    fn stopped_refusal(&self, run: &str) -> Refusal {
        let refusal = self.state().refusal(run);
        refusal.unwrap_or_else(|| Refusal::Stopped("the user took over".into()))
    }
}

#[cfg(test)]
mod stop_release_tests {
    use super::*;

    /// A controller with computer use on and `run` in control (no overlay,
    /// no watch thread, no input sent).
    fn in_control(run: &str) -> Controller {
        let controller = Controller::new(|| ComputerConfig { enabled: true, ..Default::default() });
        {
            let mut state = controller.state();
            state.active = Some(run.into());
            state.armed = true;
            state.last_action = Some(Instant::now());
        }
        controller
    }

    #[test]
    fn delayed_capture_cannot_reopen_a_finished_turn() {
        let c = in_control("a");
        c.set_turn_guard(|_| false);
        assert!(c.release("a"));
        assert!(matches!(c.begin("a", false), Err(Refusal::Stopped(_))));
        assert_eq!(c.controlling(), None);
        assert!(!c.is_revoked("a"));
    }

    #[test]
    fn release_ends_control_without_blocking() {
        let controller = in_control("a");
        let events = controller.events();
        assert!(!controller.release("b"), "another run is not in control");
        assert_eq!(controller.controlling().as_deref(), Some("a"));
        assert!(controller.release("a"));
        assert_eq!(controller.controlling(), None);
        assert!(!controller.state().armed);
        assert!(!controller.is_revoked("a"), "a release never blocks the chat");
        assert_eq!(controller.state().refusal("a"), None);
        assert_eq!(events.try_recv(), Ok(ComputerEvent::Released));
        // Nothing left to release.
        assert!(!controller.release("a"));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn a_takeover_pauses_and_a_hard_stop_stops() {
        let controller = in_control("a");
        let events = controller.events();
        assert!(controller.stop_cause(StopCause::MovedMouse));
        assert_eq!(
            events.try_recv(),
            Ok(ComputerEvent::Stopped {
                run: "a".into(),
                reason: "you moved the mouse".into(),
                takeover: true,
            })
        );
        assert!(controller.is_revoked("a"), "a takeover blocks until resumed");
        assert_eq!(
            controller.stopped_refusal("a"),
            Refusal::TookOver("you moved the mouse".into())
        );
        assert!(controller.stopped_refusal("a").to_string().contains("Ask the user"));
        assert!(controller.reallow("a"));
        assert_eq!(events.try_recv(), Ok(ComputerEvent::Allowed { run: "a".into() }));
        assert_eq!(controller.state().refusal("a"), None);

        controller.state().active = Some("a".into());
        assert!(controller.stop_cause(StopCause::StopButton));
        assert_eq!(
            events.try_recv(),
            Ok(ComputerEvent::Stopped {
                run: "a".into(),
                reason: "you pressed Stop".into(),
                takeover: false,
            })
        );
        assert_eq!(controller.stopped_refusal("a"), Refusal::Stopped("you pressed Stop".into()));
        // A release after the stop changes nothing: the chat stays blocked.
        assert!(!controller.release("a"));
        assert!(controller.is_revoked("a"));
    }

    #[test]
    fn control_ends_after_twelve_quiet_seconds() {
        assert_eq!(IDLE, Duration::from_secs(12));
    }
}
