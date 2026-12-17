//! Mobile: the devices behind Bhippi's Mobile pane (docs/mobile-dev-plan.md).
//!
//! This crate has no UI. The pane and, later, the agents' `mobile_*` tools
//! are two callers of the same [`MobileHost`], so whatever the user can do
//! to a device an agent can do too, and both see the same screen.
//!
//! Two engines so far, behind the same [`Device`] trait: [`FakeDevice`], a
//! drawn test screen that reacts to touches, for any model in the
//! [`catalog`], turned or folded ([`Layout`]); and [`EmulatorDevice`], a
//! real Android system in the hidden Android emulator. The web preview
//! and real devices come in later phases.

mod adb;
mod catalog;
mod device;
pub mod emulator;
mod fake;
mod fit;
mod host;
mod look;
mod project;
mod record;
mod run;
mod screen;
mod shape;
pub mod toolchain;
mod ui;
mod usb;

pub use adb::{Adb, parse_location, typeable};
pub use catalog::{
    AltScreen, CUSTOM_MAX, CUSTOM_MIN, Cutout, DeviceSpec, Family, Group, System, catalog, find,
    search,
};
pub use device::{
    Device, DeviceState, Frame, Input, Key, Screenshot, ScreenshotReply, encode_png, screenshot_now,
};
pub use emulator::{EmulatorDevice, Sdk};
pub use fake::FakeDevice;
pub use fit::{Fit, Rect};
pub use host::MobileHost;
pub use look::{Button, Look, Side};
pub use project::{Manager, Project, ProjectKind, Step, detect, local_url, plain, project_in};
pub use record::{AndroidRecording, GifRecording, Recording};
pub use run::{FetchParts, Run, RunEnv, RunState, ShowUrl};
pub use screen::{Layout, Screen, Shape};
pub use shape::{SystemShape, apply_shape, parse_shape, read_shape, shape_overlays};
pub use ui::{UiNode, parse_dump, render as render_ui};
pub use usb::{Phone, UsbDevice, phones};

#[cfg(test)]
mod tests;
