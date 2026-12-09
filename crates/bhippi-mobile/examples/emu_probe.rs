//! Starts the real Android emulator through `EmulatorDevice`, the way the
//! pane does, and reports what happened: time to the home screen, frames,
//! a swipe, Home, and a clean stop. Needs the Android files (Settings ›
//! Mobile, or a `BhippiMobile` folder at the top of a drive).
//!
//!   cargo run -p bhippi-mobile --example emu_probe -- [model-id] [out-folder]
//!
//! Pictures of the screen are saved as PNG in the out folder.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_mobile::{Device, DeviceState, EmulatorDevice, Frame, Input, Key, Sdk, find};

/// The newest frame after watching for `time` (or as soon as one comes,
/// when `first` is set).
fn watch(device: &mut EmulatorDevice, time: Duration, first: bool) -> (Option<Frame>, usize) {
    let until = Instant::now() + time;
    let (mut newest, mut count) = (None, 0);
    while Instant::now() < until && !(first && newest.is_some()) {
        if let Some(frame) = device.frame() {
            newest = Some(frame);
            count += 1;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    (newest, count)
}

fn save(frame: &Frame, path: &PathBuf) {
    let mut rgba = frame.bgra.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let picture =
        image::RgbaImage::from_raw(frame.width, frame.height, rgba).expect("a whole frame");
    picture.save(path).expect("the picture saves");
    println!("  saved {} ({} x {})", path.display(), frame.width, frame.height);
}

fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "pixel-8".into());
    let out = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let spec = find(&id).expect("a model id from the catalogue").clone();
    let sdk = Sdk::discover(None).expect("the Android files");
    println!("Android files: {}", sdk.home().display());
    println!("system image: {:?}", sdk.system_image());

    let mut device = EmulatorDevice::new(sdk, spec.clone());
    let (w, h) = (spec.width / 2, spec.height / 2);
    device.set_view_size(w, h);
    let started = Instant::now();
    device.start();
    let mut last = DeviceState::Off;
    loop {
        let state = device.state();
        if state != last {
            println!("{:>6.1} s  {state:?}", started.elapsed().as_secs_f32());
            last = state.clone();
        }
        match state {
            DeviceState::Running => break,
            DeviceState::Lost(_) | DeviceState::Off => return,
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let first = watch(&mut device, Duration::from_secs(10), true).0.expect("a first frame");
    println!("{:>6.1} s  first frame", started.elapsed().as_secs_f32());
    save(&first, &out.join("probe_1_start.png"));

    // Swipe up from the bottom (opens the app list on a Pixel home screen).
    let x = spec.width as i32 / 2;
    let (from, to) = (spec.height as i32 * 3 / 4, spec.height as i32 / 4);
    device.input(Input::Down { x, y: from });
    let mut frames = 0;
    for step in 1..=20 {
        device.input(Input::Move { x, y: from + (to - from) * step / 20 });
        frames += watch(&mut device, Duration::from_millis(16), false).1;
    }
    device.input(Input::Up { x, y: to });
    let (newest, more) = watch(&mut device, Duration::from_secs(2), false);
    println!("swipe: {} frames in about 2.3 s", frames + more);
    if let Some(frame) = newest {
        save(&frame, &out.join("probe_2_swiped.png"));
    }

    device.input(Input::Key(Key::Home));
    if let Some(frame) = watch(&mut device, Duration::from_secs(2), false).0 {
        save(&frame, &out.join("probe_3_home.png"));
    }
    // A still screen sends nothing.
    let (_, still) = watch(&mut device, Duration::from_secs(4), false);
    println!("still screen: {still} frames in 4 s");

    // Full size on request.
    device.set_view_size(0, 0);
    if let Some(frame) = watch(&mut device, Duration::from_secs(3), false).0 {
        println!("full size: {} x {}", frame.width, frame.height);
    }

    // What agents use: the screen as text, a picture, apps, logs, typing.
    device.input(Input::Key(Key::Home));
    std::thread::sleep(Duration::from_millis(800));
    let started_ui = Instant::now();
    match device.ui() {
        Ok(nodes) => {
            println!("ui: {} nodes in {:.1} s", nodes.len(), started_ui.elapsed().as_secs_f32());
            for line in bhippi_mobile::render_ui(&nodes, 0.5).lines().take(8) {
                println!("  {line}");
            }
        }
        Err(why) => println!("ui failed: {why}"),
    }
    let asked = Instant::now();
    match device.screenshot(1200).recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(shot)) => println!(
            "screenshot: {} x {}, {} KB PNG in {:.2} s",
            shot.width,
            shot.height,
            shot.png.len() / 1024,
            asked.elapsed().as_secs_f32()
        ),
        other => println!("screenshot failed: {other:?}"),
    }
    if let Some(serial) = device.serial() {
        let adb = bhippi_mobile::Adb { exe: Sdk::discover(None).unwrap().adb_exe(), serial };
        println!("installed by the user: {:?}", adb.packages());
        println!("launch settings: {:?}", adb.launch("com.android.settings"));
        std::thread::sleep(Duration::from_secs(3));
        // Typing: the settings search screen opens with its box focused.
        let opened = adb.run(
            &["shell", "am start -a android.settings.APP_SEARCH_SETTINGS"],
            Duration::from_secs(20),
        );
        println!("search screen: {}", opened.is_ok());
        std::thread::sleep(Duration::from_secs(3));
        device.input(Input::Text("dark theme".into()));
        device.input(Input::Key(Key::Enter));
        std::thread::sleep(Duration::from_secs(4));
        match device.ui() {
            Ok(nodes) => {
                let typed = nodes.iter().any(|n| n.text.to_lowercase().contains("dark theme"));
                println!("typed text shows on screen: {typed} ({} nodes)", nodes.len());
            }
            Err(why) => println!("ui failed: {why}"),
        }
        if let Ok(Ok(shot)) = device.screenshot(1200).recv_timeout(Duration::from_secs(15)) {
            std::fs::write(out.join("probe_4_typed.png"), &shot.png).expect("saved");
        }
        let logs = adb.logs(Some("com.android.settings"), 5);
        println!("logs: {:?}", logs.map(|l| l.lines().count()));
        println!("stop settings: {:?}", adb.stop("com.android.settings"));
        println!("launch nothing: {:?}", adb.launch("com.example.not.installed"));
    }
    device.input(Input::Key(Key::Home));
    std::thread::sleep(Duration::from_millis(500));

    let stopping = Instant::now();
    device.stop();
    while device.state() == DeviceState::Stopping {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("stopped in {:.1} s: {:?}", stopping.elapsed().as_secs_f32(), device.state());
}
