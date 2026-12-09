//! Makes a project's store file the way `mobile_run release` does, and
//! says where it is.
//!
//!   cargo run -p bhippi-mobile --example release_probe -- <project-folder>

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_mobile::{Run, RunEnv, RunState, Sdk, detect};

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("a project folder"));
    let project = detect(&dir).expect("a project Bhippi knows");
    let sdk = Sdk::discover(None).expect("the Android files");
    let env = RunEnv {
        sdk_root: Some(sdk.sdk_root()),
        adb: None,
        java_home: sdk.java_home(),
        tools: sdk.flutter_bin().into_iter().collect(),
        show: None,
        fetch: None,
    };
    let started = Instant::now();
    let run = Run::release(project.clone(), env).expect("a release build for this kind");
    let mut last = None;
    loop {
        let state = run.state();
        if last.as_ref() != Some(&state) {
            println!("{:>6.1} s  {state:?}", started.elapsed().as_secs_f32());
            last = Some(state.clone());
        }
        if !matches!(state, RunState::Working(_)) || started.elapsed() > Duration::from_secs(560) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    for line in run.tail(8) {
        println!("  | {line}");
    }
    for file in project.release_outputs() {
        let size = std::fs::metadata(&file).map(|m| m.len() / 1024).unwrap_or(0);
        println!("built: {} ({size} KB)", file.display());
    }
}
