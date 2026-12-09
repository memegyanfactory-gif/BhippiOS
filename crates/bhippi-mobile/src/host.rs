//! The one place the pane and the agent tools reach a device through.

use crate::{
    Device, DeviceSpec, DeviceState, FakeDevice, Frame, Input, Layout, Screen, ScreenshotReply,
    UiNode,
};

/// Owns the current device. One per app: devices are shared by projects
/// (a project only remembers which one it uses).
pub struct MobileHost {
    device: Box<dyn Device>,
}

impl MobileHost {
    /// A host showing the built-in test device for `spec`.
    pub fn fake(spec: DeviceSpec) -> Self {
        Self { device: Box::new(FakeDevice::new(spec)) }
    }

    pub fn with_device(device: Box<dyn Device>) -> Self {
        Self { device }
    }

    pub fn spec(&self) -> &DeviceSpec {
        self.device.spec()
    }

    pub fn state(&self) -> DeviceState {
        self.device.state()
    }

    pub fn start(&mut self) {
        self.device.start();
    }

    pub fn stop(&mut self) {
        self.device.stop();
    }

    /// Passes `input` on; ignored unless the device is running.
    pub fn input(&mut self, input: Input) {
        if self.device.state() == DeviceState::Running {
            self.device.input(input);
        }
    }

    pub fn layout(&self) -> Layout {
        self.device.layout()
    }

    /// Turns the device or switches a foldable's screen.
    pub fn set_layout(&mut self, layout: Layout) {
        self.device.set_layout(layout);
    }

    /// The screen as it is held now.
    pub fn screen(&self) -> Screen {
        self.device.spec().screen(self.device.layout())
    }

    /// See [`Device::set_visible`].
    pub fn set_visible(&mut self, visible: bool) {
        self.device.set_visible(visible);
    }

    pub fn set_view_size(&mut self, width: u32, height: u32) {
        self.device.set_view_size(width, height);
    }

    /// See [`Device::screenshot`].
    pub fn screenshot(&mut self, max_side: u32) -> Result<ScreenshotReply, String> {
        self.running()?;
        Ok(self.device.screenshot(max_side))
    }

    /// See [`Device::ui`].
    pub fn ui(&mut self) -> Result<Vec<UiNode>, String> {
        self.running()?;
        self.device.ui()
    }

    /// See [`Device::open`].
    pub fn open(&mut self, link: &str) -> Result<String, String> {
        // A page that is still starting takes the address in turn.
        if !matches!(self.device.state(), DeviceState::Starting) {
            self.running()?;
        }
        self.device.open(link)
    }

    /// See [`Device::set`].
    pub fn set(&mut self, name: &str, value: &str) -> Result<String, String> {
        self.running()?;
        self.device.set(name, value)
    }

    pub fn reload(&mut self) {
        self.device.reload();
    }

    pub fn url(&self) -> Option<String> {
        self.device.url()
    }

    /// See [`Device::shape`].
    pub fn shape(&self) -> Option<crate::SystemShape> {
        self.device.shape()
    }

    pub fn serial(&self) -> Option<String> {
        self.device.serial()
    }

    fn running(&self) -> Result<(), String> {
        match self.device.state() {
            DeviceState::Running => Ok(()),
            DeviceState::Starting => Err("The device is still starting.".into()),
            DeviceState::Stopping => Err("The device is shutting down.".into()),
            DeviceState::Off => Err("The device is off.".into()),
            DeviceState::Lost(why) => Err(why),
        }
    }

    /// See [`Device::frame`].
    pub fn frame(&mut self) -> Option<Frame> {
        self.device.frame()
    }

    /// Swaps in another model's test device, upright, keeping it on if it
    /// was on.
    pub fn select_fake(&mut self, spec: DeviceSpec) {
        let on = self.device.state() == DeviceState::Running;
        self.device.stop();
        self.device = Box::new(FakeDevice::new(spec));
        if on {
            self.device.start();
        }
    }
}
