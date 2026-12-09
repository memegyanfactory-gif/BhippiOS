//! Builds a project, installs it on the user's own connected phone and
//! opens it, the way Run does; then removes it again. Used with a small
//! throwaway app so nothing of the user's is touched.
//!
//!   cargo run -p bhippi-mobile --example phone_run_probe -- <project-folder>

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_mobile::{
    Adb, Device, DeviceState, Run, RunEnv, RunState, Sdk, UsbDevice, detect, phones,
};

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("a project folder"));
    let project = detect(&dir).expect("a project Bhippi knows");
    let app_id = project.app_id.clone();
    let sdk = Sdk::discover(None).expect("the Android files");
    let Some(phone) = phones(&sdk.adb_exe()).into_iter().find(|p| p.allowed) else {
        return println!("no allowed phone is attached");
    };
    println!("phone: {}", phone.model);
    let adb = Adb { exe: sdk.adb_exe(), serial: phone.serial.clone() };
    let mut device = UsbDevice::connect(adb.clone(), &phone.model).expect("connects");
    device.start();
    while device.state() == DeviceState::Starting {
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("mirroring: {:?}", device.state());

    let env = RunEnv {
        sdk_root: Some(sdk.sdk_root()),
        adb: Some(adb.clone()),
        java_home: sdk.java_home(),
        tools: sdk.flutter_bin().into_iter().collect(),
        show: None,
        fetch: None,
    };
    let started = Instant::now();
    let run = Run::start(project, env);
    let mut last = None;
    while started.elapsed() < Duration::from_secs(400) {
        let state = run.state();
        if last.as_ref() != Some(&state) {
            println!("{:>6.1} s  {state:?}", started.elapsed().as_secs_f32());
            last = Some(state.clone());
        }
        if !matches!(state, RunState::Working(_)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    for line in run.tail(4) {
        println!("  | {line}");
    }
    std::thread::sleep(Duration::from_secs(4));
    // Only the test app's own words are looked for; nothing else on the
    // phone's screen is printed.
    match device.ui() {
        Ok(nodes) => println!(
            "the test app's text is on the phone's screen: {}",
            nodes.iter().any(|n| n.text.contains("Hello from a native build"))
        ),
        Err(why) => println!("the screen could not be read: {why}"),
    }
    let mut pictures = 0;
    let watching = Instant::now();
    while watching.elapsed() < Duration::from_secs(3) {
        pictures += usize::from(device.frame().is_some());
        std::thread::sleep(Duration::from_millis(30));
    }
    println!("pictures while watching: {pictures}");
    if let Some(id) = app_id {
        println!("removed again: {:?}", adb.uninstall(&id));
    }
    device.stop();
}
