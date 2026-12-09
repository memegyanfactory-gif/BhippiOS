//! Looks for the user's own connected Android phones and, for the first
//! one that allowed this PC, mirrors its screen for a few seconds. It only
//! looks: nothing is tapped, typed, read as text or saved.
//!
//!   cargo run -p bhippi-mobile --example phone_probe

use std::time::{Duration, Instant};

use bhippi_mobile::{Adb, Device, DeviceState, Sdk, UsbDevice, phones};

fn main() {
    let sdk = Sdk::discover(None).expect("the Android files");
    let found = phones(&sdk.adb_exe());
    println!("phones found: {}", found.len());
    for phone in &found {
        println!(
            "  {} ({})",
            phone.model,
            if phone.allowed { "allowed" } else { "not allowed yet" }
        );
    }
    let Some(phone) = found.iter().find(|p| p.allowed) else { return };
    let adb = Adb { exe: sdk.adb_exe(), serial: phone.serial.clone() };
    let mut device = match UsbDevice::connect(adb, &phone.model) {
        Ok(device) => device,
        Err(why) => return println!("could not connect: {why}"),
    };
    let spec = device.spec().clone();
    println!("screen: {} x {} at {} pixels per unit", spec.width, spec.height, spec.pixel_ratio);
    device.set_view_size(spec.width / 3, spec.height / 3);
    let started = Instant::now();
    device.start();
    while device.state() == DeviceState::Starting {
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("state after {:.1} s: {:?}", started.elapsed().as_secs_f32(), device.state());
    let (mut frames, mut size) = (0, None);
    let watching = Instant::now();
    while watching.elapsed() < Duration::from_secs(6) {
        if let Some(frame) = device.frame() {
            frames += 1;
            size = Some((frame.width, frame.height));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    println!("pictures in 6 s: {frames}, size {size:?}");
    device.stop();
}
