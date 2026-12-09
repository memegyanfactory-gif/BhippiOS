//! The parts of the emulator engine that need no emulator. The whole
//! thing is exercised by `examples/emu_probe.rs` on a PC with Android set up.

use std::time::{Duration, Instant};

use super::process::{find_discovery, parse_discovery};
use super::sdk::{SystemImage, config_ini, pointer_ini};
use super::session::{key_name, rgba_to_bgra};
use super::*;
use crate::{Key, find};

fn image() -> SystemImage {
    SystemImage { api: "android-36".into(), tag: "google_apis".into() }
}

/// An empty folder of this test's own.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-mobile-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_virtual_device_has_the_models_screen() {
    let spec = find("pixel-8").unwrap();
    assert_eq!(avd_name(spec), "bhippi_pixel_8");
    let config = config_ini(spec, "bhippi_pixel_8", &image());
    for line in [
        "AvdId=bhippi_pixel_8",
        "avd.ini.displayname=Pixel 8",
        "hw.lcd.width=1080",
        "hw.lcd.height=2400",
        "hw.lcd.density=420",
        "skin.name=1080x2400",
        "image.sysdir.1=system-images\\android-36\\google_apis\\x86_64\\",
        "tag.id=google_apis",
        // Limits that leave the PC usable, and no load on the graphics card.
        "hw.cpu.ncore=4",
        "hw.ramSize=4096",
        "hw.gpu.mode=swiftshader_indirect",
    ] {
        assert!(config.lines().any(|l| l == line), "missing {line}");
    }
    // Other densities come from the model's ratio.
    let s24 = config_ini(find("galaxy-s24").unwrap(), "x", &image());
    assert!(s24.contains("hw.lcd.density=480\n"));
    let pointer = pointer_ini(std::path::Path::new("D:\\Mobile\\avd\\x.avd"), "x", &image());
    assert!(pointer.contains("path=D:\\Mobile\\avd\\x.avd\n"), "{pointer}");
    assert!(pointer.contains("path.rel=avd\\x.avd\n") && pointer.contains("target=android-36\n"));
    // Two custom sizes are two devices.
    let a = crate::DeviceSpec::custom(800, 1280, 2.).unwrap();
    let b = crate::DeviceSpec::custom(600, 1024, 1.).unwrap();
    assert_ne!(avd_name(&a), avd_name(&b));
    assert_eq!(avd_name(&a), "bhippi_custom_800x1280");
}

#[test]
fn android_is_found_only_where_the_emulator_is() {
    let home = scratch("sdk");
    assert!(Sdk::at(&home).is_none(), "an empty folder is not an install");
    let emulator = home.join("sdk").join("emulator");
    std::fs::create_dir_all(&emulator).unwrap();
    std::fs::write(emulator.join(if cfg!(windows) { "emulator.exe" } else { "emulator" }), b"")
        .unwrap();
    let sdk = Sdk::at(&home).expect("found");
    assert_eq!(Sdk::discover(home.to_str()), Some(sdk.clone()));
    assert_eq!(sdk.avd_home(), home.join("avd"));
    assert!(sdk.log_file("bhippi_pixel_8").ends_with("logs/bhippi_pixel_8.log"));

    // No system image: a device cannot be made, and says why.
    let spec = find("pixel-8").unwrap();
    assert!(sdk.system_image().is_none());
    let error = sdk.ensure_avd(spec).unwrap_err().to_string();
    assert!(error.contains("system image"), "{error}");

    // The newest of the installed images is used.
    for api in ["android-34", "android-36", "android-35"] {
        let dir = home.join("sdk").join("system-images").join(api).join("google_apis");
        std::fs::create_dir_all(dir.join("x86_64")).unwrap();
        std::fs::write(dir.join("x86_64").join("system.img"), b"").unwrap();
    }
    // A folder without an image in it does not count.
    std::fs::create_dir_all(home.join("sdk/system-images/android-99/google_apis/x86_64")).unwrap();
    assert_eq!(sdk.system_image(), Some(image()));

    let avd = sdk.ensure_avd(spec).expect("made");
    let config = home.join("avd").join(format!("{avd}.avd")).join("config.ini");
    assert!(config.is_file() && home.join("avd").join(format!("{avd}.ini")).is_file());
    // An existing device is left alone: it holds the user's apps.
    std::fs::write(&config, "edited by hand").unwrap();
    assert_eq!(sdk.ensure_avd(spec).unwrap(), avd);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "edited by hand");
    // A lost pointer file is written again without touching the device.
    std::fs::remove_file(home.join("avd").join(format!("{avd}.ini"))).unwrap();
    sdk.ensure_avd(spec).unwrap();
    assert!(home.join("avd").join(format!("{avd}.ini")).is_file());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "edited by hand");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn the_token_is_read_from_the_right_emulators_note() {
    let note = "port.serial=5554\nport.adb=5555\navd.name=bhippi_pixel_8\n\
                grpc.port = 8554\ngrpc.token= abc123 \ncmdline=emulator -avd x\n";
    assert_eq!(parse_discovery(note, 8554).as_deref(), Some("abc123"));
    assert_eq!(parse_discovery(note, 8555), None, "another emulator's note");
    assert_eq!(parse_discovery("grpc.port=8554\n", 8554), None, "no token: not ours to use");
    assert_eq!(parse_discovery("", 8554), None);

    let dir = scratch("running");
    std::fs::write(dir.join("pid_111.ini"), "grpc.port=7001\ngrpc.token=one\n").unwrap();
    std::fs::write(dir.join("pid_222.ini"), "grpc.port=7002\ngrpc.token=two\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "grpc.port=7003\ngrpc.token=three\n").unwrap();
    std::fs::write(dir.join("pid_x.ini"), "grpc.port=7004\ngrpc.token=four\n").unwrap();
    let found = find_discovery(&dir, 7002).expect("found");
    assert_eq!((found.pid, found.token.as_str()), (222, "two"));
    assert!(find_discovery(&dir, 7003).is_none() && find_discovery(&dir, 7004).is_none());
    assert!(find_discovery(&dir.join("missing"), 7001).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn frames_are_turned_into_the_panes_byte_order() {
    let mut pixels = vec![10, 20, 30, 0, 1, 2, 3, 128];
    rgba_to_bgra(&mut pixels);
    assert_eq!(pixels, [30, 20, 10, 255, 3, 2, 1, 255]);
    // Every button has a name the emulator knows, and no two share one.
    let keys = [
        Key::Back,
        Key::Home,
        Key::Recents,
        Key::Enter,
        Key::VolumeUp,
        Key::VolumeDown,
        Key::Power,
    ];
    let mut names: Vec<_> = keys.into_iter().map(key_name).collect();
    assert!(names.iter().all(|n| !n.is_empty()));
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), keys.len());
}

#[test]
fn a_device_that_was_never_started_is_off_and_harmless() {
    let home = scratch("never");
    let emulator = home.join("sdk").join("emulator");
    std::fs::create_dir_all(&emulator).unwrap();
    std::fs::write(emulator.join(if cfg!(windows) { "emulator.exe" } else { "emulator" }), b"")
        .unwrap();
    let mut device = EmulatorDevice::new(Sdk::at(&home).unwrap(), find("pixel-8").unwrap().clone());
    assert_eq!(device.state(), DeviceState::Off);
    assert!(device.frame().is_none());
    device.input(Input::Text("ignored".into()));
    device.set_view_size(540, 1200);
    device.set_visible(false);
    device.stop();
    assert_eq!(device.state(), DeviceState::Off, "stopping what is off does nothing");
    assert_eq!(device.layout(), Layout::default());
    // Starting with no system image fails with words, not a hang.
    device.start();
    let until = Instant::now() + Duration::from_secs(10);
    while device.state() == DeviceState::Starting && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    match device.state() {
        DeviceState::Lost(why) => assert!(why.contains("system image"), "{why}"),
        other => panic!("expected a plain failure, got {other:?}"),
    }
    // Dropping it leaves nothing to wait for.
    drop(device);
    let waited = Instant::now();
    wait_for_exit(Duration::from_secs(5));
    assert!(waited.elapsed() < Duration::from_secs(4));
    let _ = std::fs::remove_dir_all(home);
}
