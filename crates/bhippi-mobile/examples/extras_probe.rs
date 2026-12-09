//! Checks, on the real emulator: recording a video, turning the phone,
//! and the connected-phone engine (pointed at the emulator, which adb
//! treats like any phone).
//!
//!   cargo run -p bhippi-mobile --example extras_probe -- [out-folder]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_mobile::{
    Adb, AndroidRecording, Device, DeviceState, EmulatorDevice, Input, Key, Layout, Sdk, UsbDevice,
    find,
};

fn newest(device: &mut dyn Device, time: Duration) -> Option<(u32, u32)> {
    let until = Instant::now() + time;
    let mut size = None;
    while Instant::now() < until {
        if let Some(frame) = device.frame() {
            size = Some((frame.width, frame.height));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    size
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let sdk = Sdk::discover(None).expect("the Android files");
    let spec = find("pixel-8").unwrap().clone();
    let mut device = EmulatorDevice::new(sdk.clone(), spec.clone());
    device.start();
    while !matches!(device.state(), DeviceState::Running | DeviceState::Lost(_)) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let serial = device.serial().expect("Android is up");
    let adb = Adb { exe: sdk.adb_exe(), serial: serial.clone() };
    println!("upright frame: {:?}", newest(&mut device, Duration::from_secs(2)));

    // 1. A video, with something moving in it.
    let video = out.join("probe-recording.mp4");
    let _ = std::fs::remove_file(&video);
    let recording = AndroidRecording::start(adb.clone(), &video).expect("recording starts");
    std::thread::sleep(Duration::from_secs(1));
    let (x, h) = (spec.width as i32 / 2, spec.height as i32);
    device.input(Input::Down { x, y: h * 3 / 4 });
    for step in 1..=15 {
        device.input(Input::Move { x, y: h * 3 / 4 - h / 2 * step / 15 });
        std::thread::sleep(Duration::from_millis(20));
    }
    device.input(Input::Up { x, y: h / 4 });
    std::thread::sleep(Duration::from_secs(3));
    device.input(Input::Key(Key::Home));
    std::thread::sleep(Duration::from_secs(1));
    match recording.finish() {
        Ok(file) => println!(
            "video: {} KB at {}",
            std::fs::metadata(&file).map(|m| m.len() / 1024).unwrap_or(0),
            file.display()
        ),
        Err(why) => println!("video failed: {why}"),
    }

    if std::env::var("PROBE_ONLY_RECORDER").is_ok() {
        device.stop();
        while device.state() == DeviceState::Stopping {
            std::thread::sleep(Duration::from_millis(100));
        }
        return;
    }
    // 2. Turned on its side, in an app that turns (Settings).
    let _ = adb.launch("com.android.settings");
    std::thread::sleep(Duration::from_secs(2));
    device.set_layout(Layout { landscape: true, alt: false });
    device.set_view_size(0, 0);
    std::thread::sleep(Duration::from_secs(3));
    println!("turned frame: {:?}", newest(&mut device, Duration::from_secs(3)));
    if let Ok(Ok(shot)) = device.screenshot(1200).recv_timeout(Duration::from_secs(15)) {
        println!("turned screenshot: {} x {}", shot.width, shot.height);
        let _ = std::fs::write(out.join("probe-turned.png"), &shot.png);
    }
    if let Ok(nodes) = device.ui() {
        let widest = nodes.iter().map(|n| n.bounds.2).max().unwrap_or(0);
        println!("turned ui: {} nodes, rightmost edge {widest}", nodes.len());
    }
    device.set_layout(Layout::default());
    std::thread::sleep(Duration::from_secs(3));
    println!("upright again: {:?}", newest(&mut device, Duration::from_secs(2)));
    let _ = adb.stop("com.android.settings");
    device.input(Input::Key(Key::Home));
    std::thread::sleep(Duration::from_secs(1));

    // 3. The connected-phone engine, on the same device.
    device.set_visible(false);
    match UsbDevice::connect(adb.clone(), "Probe phone") {
        Err(why) => println!("phone engine failed: {why}"),
        Ok(mut phone) => {
            println!(
                "phone: {} {} x {} @{}",
                phone.spec().name,
                phone.spec().width,
                phone.spec().height,
                phone.spec().pixel_ratio
            );
            phone.set_view_size(360, 800);
            let started = Instant::now();
            phone.start();
            while phone.state() == DeviceState::Starting {
                std::thread::sleep(Duration::from_millis(50));
            }
            println!(
                "phone state after {:.1} s: {:?}",
                started.elapsed().as_secs_f32(),
                phone.state()
            );
            let counted = Instant::now();
            let mut frames = 0;
            let mut size = None;
            // Swipe up (the app list), watching pictures arrive.
            phone.input(Input::Down { x, y: h * 3 / 4 });
            phone.input(Input::Move { x, y: h / 2 });
            phone.input(Input::Up { x, y: h / 4 });
            while counted.elapsed() < Duration::from_secs(8) {
                if let Some(frame) = phone.frame() {
                    frames += 1;
                    size = Some((frame.width, frame.height));
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            println!("phone: {frames} pictures in 8 s, {size:?}");
            if let Ok(nodes) = phone.ui() {
                let apps =
                    nodes.iter().filter(|n| n.text == "Settings" || n.text == "Chrome").count();
                println!("after the swipe: {} nodes, app list showing: {}", nodes.len(), apps > 0);
            }
            phone.input(Input::Key(Key::Home));
            std::thread::sleep(Duration::from_secs(2));
            phone.stop();
        }
    }

    device.stop();
    while device.state() == DeviceState::Stopping {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("device: {:?}", device.state());
}
