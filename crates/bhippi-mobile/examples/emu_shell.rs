//! Starts the emulator for a model, runs the given `adb shell` commands
//! and prints what they say, then stops it. For looking into the system.
//!
//!   cargo run -p bhippi-mobile --example emu_shell -- <model-id> "<command>" ["<command>" …]

use std::time::Duration;

use bhippi_mobile::{Adb, Device, DeviceState, EmulatorDevice, Sdk, find};

fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().expect("a model id");
    let sdk = Sdk::discover(None).expect("the Android files");
    let mut device = EmulatorDevice::new(sdk.clone(), find(&id).expect("a model").clone());
    device.start();
    while !matches!(device.state(), DeviceState::Running | DeviceState::Lost(_)) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let Some(serial) = device.serial() else { return println!("{:?}", device.state()) };
    let adb = Adb { exe: sdk.adb_exe(), serial };
    for command in args {
        println!("$ {command}");
        if let Some(wait) = command.strip_prefix("sleep ") {
            std::thread::sleep(Duration::from_secs(wait.parse().unwrap_or(1)));
            continue;
        }
        if let Some(file) = command.strip_prefix("screenshot ") {
            if let Ok(Ok(shot)) = device.screenshot(1200).recv_timeout(Duration::from_secs(15)) {
                let _ = std::fs::write(file, &shot.png);
            }
            continue;
        }
        match adb.run(&["shell", &command], Duration::from_secs(30)) {
            Ok(said) => println!("{}", said.trim_end()),
            Err(why) => println!("! {why}"),
        }
    }
    device.stop();
    while device.state() == DeviceState::Stopping {
        std::thread::sleep(Duration::from_millis(100));
    }
}
