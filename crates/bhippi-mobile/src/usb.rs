//! A real Android phone, plugged in (or paired over Wi-Fi) and allowed for
//! debugging, as a [`Device`]. It is mirrored through `adb` alone: a
//! screenshot every so often and taps and swipes sent back. That is slow
//! (a picture or two a second) but needs nothing installed on the phone.
//!
//! A real phone holds the user's own accounts and data, so nothing here
//! ever wipes it, powers it off or installs anything by itself.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::{
    Adb, Cutout, Device, DeviceSpec, DeviceState, Family, Frame, Input, Key, Layout, Screenshot,
    ScreenshotReply, System, UiNode, screenshot_now,
};

/// A phone `adb` can see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    pub serial: String,
    /// "Pixel 8", from the phone itself.
    pub model: String,
    /// Ready to use: the user allowed this PC on the phone's screen.
    pub allowed: bool,
}

/// The real phones connected now (emulators are left out). A phone that
/// was plugged in a moment ago, or seen by an adb that only just started,
/// takes a second or two to finish connecting, so the list is read again
/// while any phone is still on its way.
pub fn phones(adb_exe: &Path) -> Vec<Phone> {
    let adb = Adb { exe: adb_exe.to_path_buf(), serial: String::new() };
    let mut found = Vec::new();
    for attempt in 0..4 {
        let said = adb.run_plain(&["devices", "-l"], Duration::from_secs(15)).unwrap_or_default();
        found = parse_devices(&said);
        let settling = said.lines().any(|l| l.contains("offline") || l.contains("authorizing"));
        if !settling || attempt == 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1200));
    }
    found
}

/// The lines of `adb devices -l`.
pub(crate) fn parse_devices(said: &str) -> Vec<Phone> {
    said.lines()
        .skip_while(|line| !line.starts_with("List of devices"))
        .skip(1)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (serial, state) = (words.next()?, words.next()?);
            if serial.starts_with("emulator-") {
                return None;
            }
            let model = words
                .find_map(|word| word.strip_prefix("model:"))
                .map_or_else(|| serial.to_string(), |model| model.replace('_', " "));
            Some(Phone { serial: serial.to_string(), model, allowed: state == "device" })
        })
        .collect()
}

/// `Physical size: 1080x2400` (an `Override size` line wins) and
/// `Physical density: 420`.
pub(crate) fn parse_screen(size: &str, density: &str) -> Option<(u32, u32, f32)> {
    let last = |text: &str| text.lines().rfind(|l| l.contains(':')).map(str::to_string);
    let size = last(size)?;
    let (w, h) = size.rsplit(':').next()?.trim().split_once('x')?;
    let density = last(density)?;
    let dpi: f32 = density.rsplit(':').next()?.trim().parse().ok()?;
    Some((w.parse().ok()?, h.parse().ok()?, (dpi / 160.).clamp(1., 4.)))
}

/// A finger that is down: where it went down, where it is, and since when.
type Stroke = ((i32, i32), (i32, i32), std::time::Instant);

enum Command {
    Input(Input),
    View(u32, u32),
    Visible(bool),
    Stop,
}

struct Shared {
    state: DeviceState,
    frame: Option<Frame>,
    seq: u64,
}

pub struct UsbDevice {
    spec: DeviceSpec,
    adb: Adb,
    shared: Arc<Mutex<Shared>>,
    commands: Option<Sender<Command>>,
    view: (u32, u32),
    visible: bool,
    /// The phone's own account of its screen's shape.
    shape: Option<crate::SystemShape>,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl UsbDevice {
    /// Asks the phone for its screen's size and makes a device of it.
    pub fn connect(adb: Adb, model: &str) -> Result<Self, String> {
        let size = adb.run(&["shell", "wm size"], Duration::from_secs(15))?;
        let density = adb.run(&["shell", "wm density"], Duration::from_secs(15))?;
        let (width, height, ratio) = parse_screen(&size, &density)
            .ok_or("The phone did not say how large its screen is.")?;
        let mut spec = DeviceSpec::custom(width.min(height), width.max(height), ratio)
            .ok_or("The phone's screen size is outside what Bhippi can show.")?;
        // The name lives as long as the app: one short text per connection.
        spec.name = Box::leak(model.to_string().into_boxed_str());
        spec.id = "usb";
        spec.maker = "Connected phone";
        spec.family = if spec.points().0 >= 600 { Family::Tablet } else { Family::Phone };
        spec.system = System::Android;
        spec.corner_radius = (width.min(height) as f32 * 0.07) as u32;
        spec.cutout = Cutout::None;
        let shared = Shared { state: DeviceState::Off, frame: None, seq: 0 };
        // The real cut-out and corners, as the phone reports them.
        let shape = crate::read_shape(&adb);
        if let Some(radius) = shape.and_then(|shape| shape.corner_radius) {
            spec.corner_radius = radius;
        }
        Ok(Self {
            shape,
            spec,
            adb,
            shared: Arc::new(Mutex::new(shared)),
            commands: None,
            view: (0, 0),
            visible: true,
        })
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

/// Android's numbers for the buttons.
pub(crate) fn key_code(key: Key) -> u32 {
    match key {
        Key::Back => 4,
        Key::Home => 3,
        Key::Recents => 187,
        Key::Enter => 66,
        Key::VolumeUp => 24,
        Key::VolumeDown => 25,
        Key::Power => 26,
        // Not keys: handled by the worker through Android's own command.
        Key::Notifications | Key::QuickSettings => 0,
    }
}

/// One screenshot from the phone, decoded.
fn capture(adb: &Adb) -> Result<image::RgbaImage, String> {
    let png = adb.run_bytes(&["exec-out", "screencap", "-p"], Duration::from_secs(20))?;
    image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .map(image::DynamicImage::into_rgba8)
        .map_err(|_| "The phone's screen could not be read (is it locked?).".to_string())
}

fn worker(adb: &Adb, shared: &Mutex<Shared>, inbox: &Receiver<Command>) -> Result<(), String> {
    // A first picture proves the phone answers before saying it is on.
    let first = capture(adb)?;
    lock(shared).state = DeviceState::Running;
    let (mut view, mut visible) = ((0u32, 0u32), true);
    let mut finger: Option<Stroke> = None;
    let mut pending = Some(first);
    let mut last_bytes = 0usize;
    loop {
        // A picture takes most of a second, so input is taken first.
        loop {
            match inbox.recv_timeout(Duration::from_millis(40)) {
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(Command::View(w, h)) => view = (w, h),
                Ok(Command::Visible(on)) => visible = on,
                Ok(Command::Input(Input::Down { x, y })) => {
                    finger = Some(((x, y), (x, y), std::time::Instant::now()));
                }
                Ok(Command::Input(Input::Move { x, y })) => {
                    if let Some(finger) = &mut finger {
                        finger.1 = (x, y);
                    }
                }
                Ok(Command::Input(Input::Up { x, y })) => {
                    if let Some((from, _, since)) = finger.take() {
                        let moved = (from.0 - x).abs() + (from.1 - y).abs();
                        let held = since.elapsed().as_millis().clamp(60, 3000);
                        // A short still touch is a tap; anything else is
                        // sent as the stroke it was.
                        let command = if moved < 24 && held < 350 {
                            format!("input tap {x} {y}")
                        } else {
                            format!("input swipe {} {} {x} {y} {held}", from.0, from.1)
                        };
                        let _ = adb.run(&["shell", &command], Duration::from_secs(15));
                    }
                }
                Ok(Command::Input(Input::Key(key @ (Key::Notifications | Key::QuickSettings)))) => {
                    let _ = adb.open_panel(key == Key::Notifications);
                }
                Ok(Command::Input(Input::Key(key))) => {
                    let command = format!("input keyevent {}", key_code(key));
                    let _ = adb.run(&["shell", &command], Duration::from_secs(15));
                }
                Ok(Command::Input(Input::Text(text))) => {
                    let _ = adb.type_text(&text);
                }
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
        if !visible {
            continue;
        }
        let picture = match pending.take() {
            Some(picture) => picture,
            None => capture(adb).map_err(|_| "The phone was unplugged or locked.".to_string())?,
        };
        // The same screen gives the same bytes: nothing to redraw.
        let bytes = picture.as_raw().iter().step_by(997).map(|b| *b as usize).sum::<usize>();
        if bytes == last_bytes && lock(shared).seq > 0 {
            continue;
        }
        last_bytes = bytes;
        let picture = match view {
            (0, _) | (_, 0) => picture,
            (w, h) if w < picture.width() => {
                image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle)
            }
            _ => picture,
        };
        let (width, height) = picture.dimensions();
        let mut bgra = picture.into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let mut shared = lock(shared);
        shared.seq += 1;
        shared.frame = Some(Frame { width, height, bgra, seq: shared.seq });
    }
}

impl Device for UsbDevice {
    fn spec(&self) -> &DeviceSpec {
        &self.spec
    }

    fn state(&self) -> DeviceState {
        lock(&self.shared).state.clone()
    }

    /// Starts showing the phone's screen. The phone itself is never
    /// started or stopped.
    fn start(&mut self) {
        if matches!(self.state(), DeviceState::Starting | DeviceState::Running) {
            return;
        }
        lock(&self.shared).state = DeviceState::Starting;
        let (commands, inbox) = channel();
        let _ = commands.send(Command::View(self.view.0, self.view.1));
        let _ = commands.send(Command::Visible(self.visible));
        self.commands = Some(commands);
        let (adb, shared) = (self.adb.clone(), self.shared.clone());
        let spawned =
            std::thread::Builder::new().name("bhippi-mobile-usb".into()).spawn(move || {
                let end = worker(&adb, &shared, &inbox);
                let mut shared = lock(&shared);
                shared.frame = None;
                shared.state = match end {
                    Ok(()) => DeviceState::Off,
                    Err(why) => DeviceState::Lost(why),
                };
            });
        if let Err(e) = spawned {
            lock(&self.shared).state = DeviceState::Lost(format!("Could not start: {e}"));
        }
    }

    fn stop(&mut self) {
        self.send(Command::Stop);
        self.commands = None;
    }

    fn input(&mut self, input: Input) {
        self.send(Command::Input(input));
    }

    /// The phone is shown as it is held; turning it is done by hand.
    fn layout(&self) -> Layout {
        Layout::default()
    }

    fn set_layout(&mut self, _: Layout) {}

    fn set_view_size(&mut self, width: u32, height: u32) {
        if self.view != (width, height) {
            self.view = (width, height);
            self.send(Command::View(width, height));
        }
    }

    fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            self.send(Command::Visible(visible));
        }
    }

    fn screenshot(&mut self, max_side: u32) -> ScreenshotReply {
        // Taken on a thread of its own: it takes most of a second.
        let (reply, answer) = channel();
        let adb = self.adb.clone();
        let spawned = std::thread::Builder::new().spawn(move || {
            let result = capture(&adb).and_then(|picture| {
                let long = picture.width().max(picture.height());
                let scale = (max_side.max(1) as f32 / long as f32).min(1.);
                let (w, h) = (
                    (picture.width() as f32 * scale).round() as u32,
                    (picture.height() as f32 * scale).round() as u32,
                );
                let picture = if scale < 1. {
                    image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle)
                } else {
                    picture
                };
                let mut png = Vec::new();
                picture
                    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                Ok(Screenshot { width: picture.width(), height: picture.height(), png })
            });
            let _ = reply.send(result);
        });
        match spawned {
            Ok(_) => answer,
            Err(e) => screenshot_now(Err(e.to_string())),
        }
    }

    fn ui(&mut self) -> Result<Vec<UiNode>, String> {
        self.adb.ui()
    }

    fn set(&mut self, name: &str, value: &str) -> Result<String, String> {
        self.adb.set(name, value)
    }

    fn shape(&self) -> Option<crate::SystemShape> {
        self.shape
    }

    fn serial(&self) -> Option<String> {
        (self.state() == DeviceState::Running).then(|| self.adb.serial.clone())
    }

    fn frame(&mut self) -> Option<Frame> {
        let mut shared = lock(&self.shared);
        if shared.state == DeviceState::Running { shared.frame.take() } else { None }
    }
}

impl Drop for UsbDevice {
    fn drop(&mut self) {
        self.send(Command::Stop);
    }
}
