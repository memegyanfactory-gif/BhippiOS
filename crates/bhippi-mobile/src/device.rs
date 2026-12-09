//! What every engine (fake, web preview, emulator, real device) offers.

use crate::{DeviceSpec, Layout, SystemShape, UiNode};

/// One picture of the screen, in GPUI's BGRA byte order, top row first.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Counts up by one per frame of a device.
    pub seq: u64,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame #{} {}x{}", self.seq, self.width, self.height)
    }
}

/// A picture of the whole screen for an agent, as a PNG file's bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Screenshot {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

impl std::fmt::Debug for Screenshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Screenshot {}x{} ({} bytes)", self.width, self.height, self.png.len())
    }
}

/// Where a [`Device::screenshot`] arrives.
pub type ScreenshotReply = std::sync::mpsc::Receiver<Result<Screenshot, String>>;

/// A reply that is already there.
pub fn screenshot_now(result: Result<Screenshot, String>) -> ScreenshotReply {
    let (reply, answer) = std::sync::mpsc::channel();
    let _ = reply.send(result);
    answer
}

/// Where a device is in its life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    Off,
    Starting,
    Running,
    /// Shutting down and saving its state; it cannot be used or started.
    Stopping,
    /// It stopped by itself; the text says why, in plain words.
    Lost(String),
}

/// The buttons around a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Back,
    Home,
    Recents,
    Enter,
    VolumeUp,
    VolumeDown,
    Power,
    /// Pull the notifications down (Android).
    Notifications,
    /// Pull the quick settings down (Android).
    QuickSettings,
}

/// Something done to a device. Positions are in the device's real pixels,
/// from the top left of the screen as it is currently turned.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// A finger goes down.
    Down {
        x: i32,
        y: i32,
    },
    /// The finger moves while down.
    Move {
        x: i32,
        y: i32,
    },
    /// The finger lifts.
    Up {
        x: i32,
        y: i32,
    },
    Key(Key),
    /// Typed text, for the focused field.
    Text(String),
}

/// A phone or tablet that can be started, shown and touched.
pub trait Device: Send {
    fn spec(&self) -> &DeviceSpec;
    fn state(&self) -> DeviceState;
    /// Turns it on. Does nothing when it is already on.
    fn start(&mut self);
    /// Turns it off.
    fn stop(&mut self);
    fn input(&mut self, input: Input);
    /// How it is held now.
    fn layout(&self) -> Layout;
    /// Turns it, or switches a foldable's screen. Frames and input
    /// positions follow at once.
    fn set_layout(&mut self, layout: Layout);
    /// The size frames should come in: the size the pane shows them at, so
    /// nothing bigger than needed is drawn or copied (0 means full size).
    fn set_view_size(&mut self, width: u32, height: u32);
    /// Whether anyone is looking: a hidden device may stop making frames.
    fn set_visible(&mut self, _visible: bool) {}
    /// Asks for the whole screen now, its long side at most `max_side`
    /// pixels; the answer comes on the returned channel, so the caller
    /// can wait for it without holding the device. Works whether or not
    /// the pane is showing.
    fn screenshot(&mut self, max_side: u32) -> ScreenshotReply;
    /// What is on the screen, as text nodes.
    fn ui(&mut self) -> Result<Vec<UiNode>, String>;
    /// Changes one thing about the device: `dark` ("on" / "off"),
    /// `font_scale` ("1.3"), `location` ("28.61,77.20"). `Err` says what
    /// this engine cannot change.
    fn set(&mut self, name: &str, _value: &str) -> Result<String, String> {
        Err(format!("This device cannot change \"{name}\"."))
    }
    /// Shows a web address, on an engine that is a browser page.
    fn open(&mut self, _link: &str) -> Result<String, String> {
        Err("This device does not open web addresses by itself.".into())
    }
    /// Loads the page again, on an engine that is a browser page.
    fn reload(&mut self) {}
    /// The address showing, on an engine that is a browser page.
    fn url(&self) -> Option<String> {
        None
    }
    /// The screen's shape as the running system itself reports it (the
    /// camera cut-out, the corners), for a real Android system.
    fn shape(&self) -> Option<SystemShape> {
        None
    }
    /// The device's name to adb, for a real Android system that is up.
    fn serial(&self) -> Option<String> {
        None
    }
    /// The newest frame, when the screen changed since the last call. A
    /// still screen returns `None`, so an idle device costs nothing.
    fn frame(&mut self) -> Option<Frame>;
}

/// A frame as a PNG file.
pub fn encode_png(frame: &Frame) -> Result<Screenshot, String> {
    let mut rgba = frame.bgra.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let picture = image::RgbaImage::from_raw(frame.width, frame.height, rgba)
        .ok_or("The picture was cut short.")?;
    let mut png = Vec::new();
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| format!("The picture could not be saved: {e}"))?;
    Ok(Screenshot { width: frame.width, height: frame.height, png })
}
