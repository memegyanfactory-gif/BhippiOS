//! Runs a project on the real emulator the way the pane's Run button and
//! `mobile_run` do, and reports how it went.
//!
//!   cargo run -p bhippi-mobile --example run_probe -- <project-folder> [out-folder] [wait-seconds]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_mobile::{
    Adb, Device, DeviceState, EmulatorDevice, Run, RunEnv, RunState, Sdk, detect, find,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("a project folder"));
    let out = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let wait: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(240);
    let project = detect(&dir).expect("a project Bhippi knows");
    println!(
        "project: {} ({:?}), installed: {}",
        project.kind.label(),
        project.manager,
        project.installed
    );
    for step in project.steps("emulator-xxxx") {
        println!("  step: {} [{}]", step.line(), step.what);
    }

    let sdk = Sdk::discover(None).expect("the Android files");
    let mut device = EmulatorDevice::new(sdk.clone(), find("pixel-8").unwrap().clone());
    device.start();
    while !matches!(device.state(), DeviceState::Running | DeviceState::Lost(_)) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let serial = device.serial().expect("Android is up");
    println!("device: {serial}");
    let adb = Adb { exe: sdk.adb_exe(), serial };
    let env = RunEnv {
        sdk_root: Some(sdk.sdk_root()),
        adb: Some(adb),
        java_home: sdk.java_home(),
        tools: sdk.flutter_bin().into_iter().collect(),
        show: None,
        // As the app does once the licence is accepted: fetch what a build asks for.
        fetch: Some(std::sync::Arc::new({
            let home = sdk.home().to_path_buf();
            move |names: &[String]| {
                println!("  fetching {names:?}");
                let never = std::sync::atomic::AtomicBool::new(false);
                bhippi_mobile::toolchain::install_extra(&home, names, &|_, _| {}, &never)
            }
        })),
    };

    let started = Instant::now();
    let run = Run::start(project, env);
    let mut last = None;
    while started.elapsed() < Duration::from_secs(wait) {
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
    println!("url: {:?}", run.url());
    // Give the app a moment to draw, then look at the phone.
    std::thread::sleep(Duration::from_secs(12));
    for line in run.tail(25) {
        println!("  | {line}");
    }
    if let Ok(Ok(shot)) = device.screenshot(1200).recv_timeout(Duration::from_secs(15)) {
        std::fs::write(out.join("run_probe.png"), &shot.png).expect("saved");
        println!("saved run_probe.png ({} x {})", shot.width, shot.height);
    }
    if let Ok(nodes) = device.ui() {
        for line in bhippi_mobile::render_ui(&nodes, 0.5).lines().take(12) {
            println!("  ui {line}");
        }
    }
    // Reload on save: `BHIPPI_PROBE_EDIT=file|from|to` changes a file while
    // the app runs, then the screen is read again.
    if let Ok(edit) = std::env::var("BHIPPI_PROBE_EDIT") {
        let parts: Vec<&str> = edit.split('|').collect();
        let file = dir.join(parts[0]);
        let before = std::fs::read_to_string(&file).expect("the file to edit");
        std::fs::write(&file, before.replace(parts[1], parts[2])).expect("edited");
        std::thread::sleep(Duration::from_secs(10));
        if let Ok(nodes) = device.ui() {
            for line in bhippi_mobile::render_ui(&nodes, 0.5).lines().take(6) {
                println!("  after edit: {line}");
            }
        }
        std::fs::write(&file, before).expect("put back");
    }
    run.stop();
    std::thread::sleep(Duration::from_secs(2));
    println!("after stop: {:?}", run.state());
    device.stop();
    while device.state() == DeviceState::Stopping {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("device: {:?}", device.state());
}
