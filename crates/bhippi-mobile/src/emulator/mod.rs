//! The Android emulator as a [`Device`]: a real Android system, started
//! hidden, whose screen the pane paints and whose touches the pane sends.
//!
//! The emulator is Google's own program (the agreed exception to "all
//! Rust", like the browser engine). Bhippi starts it with no window, talks
//! to its control port on this PC only, behind the token the emulator
//! makes for each run, and keeps it in a job object so it cannot be left
//! running. Each device has a worker thread that owns the process; the
//! pane only reads the newest frame and queues input, so it never waits.

mod process;
mod sdk;
mod session;

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

pub use sdk::{Sdk, SystemImage, avd_name};

use crate::{
    Adb, Device, DeviceSpec, DeviceState, Frame, Input, Layout, Screenshot, ScreenshotReply, UiNode,
};

pub use process::Guarded;
pub(crate) use process::spawn_guarded;

#[cfg(test)]
mod tests;

/// What the pane asks of the worker.
pub(crate) enum Command {
    Input(Input),
    /// The size frames should come in (0 × 0 is full size).
    ViewSize(u32, u32),
    /// Whether the pane is showing: no frames are asked for while it is not.
    Visible(bool),
    /// Turn the phone on its side (true) or upright.
    Turn(bool),
    /// A picture of the whole screen, its long side at most this.
    Screenshot(u32, std::sync::mpsc::Sender<Result<Screenshot, String>>),
    Stop,
}

/// What the worker tells the pane.
pub(crate) struct Shared {
    pub state: DeviceState,
    /// The newest frame not yet taken.
    pub frame: Option<Frame>,
    pub seq: u64,
    /// The device's name to adb, once Android is up.
    pub serial: Option<String>,
    /// The screen's shape as the system reports it.
    pub shape: Option<crate::SystemShape>,
}

pub(crate) type SharedRef = Arc<Mutex<Shared>>;

pub(crate) fn lock(shared: &SharedRef) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Workers of devices that were dropped while still shutting down. A new
/// start waits for them (two emulators cannot share a virtual device), and
/// the app waits for them when it quits.
static LEAVING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

fn take_leaving() -> Vec<JoinHandle<()>> {
    std::mem::take(&mut *LEAVING.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Waits, at most `limit`, for emulators that are shutting down to finish
/// saving their state. Call when the app quits; whatever is still running
/// after that is ended by the job object when the process exits.
pub fn wait_for_exit(limit: Duration) {
    let until = Instant::now() + limit;
    let workers = take_leaving();
    while workers.iter().any(|w| !w.is_finished()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub struct EmulatorDevice {
    spec: DeviceSpec,
    sdk: Sdk,
    shared: SharedRef,
    commands: Option<UnboundedSender<Command>>,
    worker: Option<JoinHandle<()>>,
    view: (u32, u32),
    visible: bool,
    layout: Layout,
}

impl EmulatorDevice {
    pub fn new(sdk: Sdk, spec: DeviceSpec) -> Self {
        let shared =
            Shared { state: DeviceState::Off, frame: None, seq: 0, serial: None, shape: None };
        Self {
            spec,
            sdk,
            shared: Arc::new(Mutex::new(shared)),
            commands: None,
            worker: None,
            view: (0, 0),
            visible: true,
            layout: Layout::default(),
        }
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

impl Device for EmulatorDevice {
    fn spec(&self) -> &DeviceSpec {
        &self.spec
    }

    fn state(&self) -> DeviceState {
        lock(&self.shared).state.clone()
    }

    fn start(&mut self) {
        if matches!(self.state(), DeviceState::Starting | DeviceState::Running) {
            return;
        }
        // Anything still shutting down goes first: this device's own last
        // run, and devices dropped a moment ago.
        let mut before = take_leaving();
        before.extend(self.worker.take());
        {
            let mut shared = lock(&self.shared);
            shared.state = DeviceState::Starting;
            shared.frame = None;
        }
        let (commands, inbox) = unbounded_channel();
        let _ = commands.send(Command::ViewSize(self.view.0, self.view.1));
        let _ = commands.send(Command::Visible(self.visible));
        if self.layout.landscape {
            let _ = commands.send(Command::Turn(true));
        }
        self.commands = Some(commands);
        let (sdk, spec, shared) = (self.sdk.clone(), self.spec.clone(), self.shared.clone());
        let worker = std::thread::Builder::new().name("bhippi-emulator".into()).spawn(move || {
            for old in before {
                let _ = old.join();
            }
            session::run(&sdk, &spec, &shared, inbox);
        });
        match worker {
            Ok(worker) => self.worker = Some(worker),
            Err(e) => lock(&self.shared).state = DeviceState::Lost(format!("Could not start: {e}")),
        }
    }

    fn stop(&mut self) {
        if matches!(self.state(), DeviceState::Starting | DeviceState::Running) {
            lock(&self.shared).state = DeviceState::Stopping;
            self.send(Command::Stop);
        }
    }

    fn input(&mut self, input: Input) {
        self.send(Command::Input(input));
    }

    fn layout(&self) -> Layout {
        self.layout
    }

    /// Turns the phone. (A foldable's other screen is not emulated: the
    /// virtual device has the model's main screen only.)
    fn set_layout(&mut self, layout: Layout) {
        let layout = Layout { landscape: layout.landscape, alt: false };
        if self.layout != layout {
            self.layout = layout;
            lock(&self.shared).frame = None;
            self.send(Command::Turn(layout.landscape));
        }
    }

    fn set_view_size(&mut self, width: u32, height: u32) {
        if self.view != (width, height) {
            self.view = (width, height);
            self.send(Command::ViewSize(width, height));
        }
    }

    fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            self.send(Command::Visible(visible));
        }
    }

    fn screenshot(&mut self, max_side: u32) -> ScreenshotReply {
        let (reply, answer) = std::sync::mpsc::channel();
        match &self.commands {
            Some(commands) if self.state() == DeviceState::Running => {
                let _ = commands.send(Command::Screenshot(max_side, reply));
            }
            _ => drop(reply.send(Err("The device is not running.".into()))),
        }
        answer
    }

    fn ui(&mut self) -> Result<Vec<UiNode>, String> {
        let serial = self.serial().ok_or("The device is not running.")?;
        Adb { exe: self.sdk.adb_exe(), serial }.ui()
    }

    fn set(&mut self, name: &str, value: &str) -> Result<String, String> {
        let serial = self.serial().ok_or("The device is not running.")?;
        Adb { exe: self.sdk.adb_exe(), serial }.set(name, value)
    }

    fn shape(&self) -> Option<crate::SystemShape> {
        lock(&self.shared).shape
    }

    fn serial(&self) -> Option<String> {
        let shared = lock(&self.shared);
        shared.serial.clone().filter(|_| shared.state == DeviceState::Running)
    }

    fn frame(&mut self) -> Option<Frame> {
        let mut shared = lock(&self.shared);
        if shared.state == DeviceState::Running { shared.frame.take() } else { None }
    }
}

impl Drop for EmulatorDevice {
    fn drop(&mut self) {
        // Ask it to shut down (saving its state), and let the worker see
        // that through without holding up whoever dropped the device.
        self.send(Command::Stop);
        self.commands = None;
        if let Some(worker) = self.worker.take() {
            LEAVING.lock().unwrap_or_else(PoisonError::into_inner).push(worker);
        }
    }
}
