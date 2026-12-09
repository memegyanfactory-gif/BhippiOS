use std::io::{BufRead as _, BufReader};
use std::net::TcpListener;
use std::sync::atomic::AtomicUsize;

use super::*;

const TOOLS: &str = r#"<sdk:sdk-repository>
<license id="android-sdk-license" type="text">Terms &amp; Conditions

1. You agree to "this".</license>
<license id="android-sdk-preview-license" type="text">Preview terms</license>
<channel id="channel-0">stable</channel><channel id="channel-2">dev</channel>
<remotePackage path="platform-tools">
  <revision><major>37</major><minor>0</minor><micro>4</micro></revision>
  <uses-license ref="android-sdk-preview-license"/><channelRef ref="channel-2"/>
  <archives><archive><complete><size>8186951</size><checksum type="sha1">AAAA</checksum>
  <url>platform-tools_r37.0.4-win.zip</url></complete><host-os>windows</host-os></archive></archives>
</remotePackage>
<remotePackage path="platform-tools">
  <revision><major>37</major><minor>0</minor><micro>3</micro></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives>
  <archive><complete><size>111</size><checksum type="sha1">linux</checksum><url>pt-linux.zip</url></complete><host-os>linux</host-os></archive>
  <archive><complete><size>8000000</size><checksum type="sha1">BEEF01</checksum><url>platform-tools_r37.0.3-win.zip</url></complete><host-os>windows</host-os></archive>
  </archives>
</remotePackage>
<remotePackage path="platform-tools">
  <revision><major>36</major><minor>9</minor><micro>9</micro></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>7</size><checksum type="sha1">old</checksum><url>old-win.zip</url></complete><host-os>windows</host-os></archive></archives>
</remotePackage>
<remotePackage path="emulator">
  <revision><major>37</major><minor>3</minor><micro>10</micro></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>400000000</size><checksum type="sha1">e1</checksum><url>emulator-windows_x64-1.zip</url></complete><host-os>windows</host-os></archive></archives>
</remotePackage>
</sdk:sdk-repository>"#;

const IMAGES: &str = r#"<channel id="channel-0">stable</channel><channel id="channel-3">canary</channel>
<remotePackage path="system-images;android-36;google_apis;x86_64">
  <revision><major>7</major></revision><uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>1895447397</size><checksum type="sha1">c6bf</checksum><url>x86_64-36_r07.zip</url></complete></archive></archives>
</remotePackage>
<remotePackage path="system-images;android-35;google_apis;x86_64">
  <revision><major>9</major></revision><uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>5</size><checksum type="sha1">x</checksum><url>x86_64-35_r09.zip</url></complete></archive></archives>
</remotePackage>
<remotePackage path="system-images;android-37;google_apis;x86_64">
  <revision><major>1</major></revision><uses-license ref="android-sdk-license"/><channelRef ref="channel-3"/>
  <archives><archive><complete><size>5</size><checksum type="sha1">x</checksum><url>x86_64-37_r01.zip</url></complete></archive></archives>
</remotePackage>
<remotePackage path="system-images;android-36;google_apis;arm64-v8a">
  <revision><major>8</major></revision><uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>5</size><checksum type="sha1">x</checksum><url>arm64-36.zip</url></complete></archive></archives>
</remotePackage>"#;

#[test]
fn the_newest_stable_release_for_this_pc_is_chosen() {
    let tools = parse_tool(TOOLS, Item::PlatformTools, "platform-tools").unwrap();
    // Not the newer preview, not the Linux file, not the older release.
    assert_eq!(tools.version, "37.0.3");
    assert_eq!(
        tools.url,
        "https://dl.google.com/android/repository/platform-tools_r37.0.3-win.zip"
    );
    assert_eq!((tools.size, &tools.checksum), (8_000_000, &Checksum::Sha1("beef01".into())));
    assert_eq!(tools.target, PathBuf::from("sdk").join("platform-tools"));
    let emulator = parse_tool(TOOLS, Item::Emulator, "emulator").unwrap();
    assert_eq!(emulator.version, "37.3.10");
    assert!(parse_tool(TOOLS, Item::Emulator, "no-such-package").is_none());
    assert!(parse_tool("", Item::Emulator, "emulator").is_none());

    let image = parse_image(IMAGES).unwrap();
    // Not the canary 37, not the ARM one.
    assert_eq!(image.version, "Android API 36, revision 7");
    assert!(image.url.ends_with("/sys-img/google_apis/x86_64-36_r07.zip"));
    assert!(image.target.ends_with("system-images/android-36/google_apis/x86_64"));
    assert_eq!(image.size, 1_895_447_397);

    // Platforms and build tools: the newest stable, never a preview.
    let more = r#"<channel id="channel-0">stable</channel><channel id="channel-1">beta</channel>
<remotePackage path="platforms;android-36"><revision><major>2</major></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>60</size><checksum type="sha1">p36</checksum><url>platform-36_r02.zip</url></complete></archive></archives></remotePackage>
<remotePackage path="platforms;android-35"><revision><major>9</major></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>6</size><checksum type="sha1">p35</checksum><url>platform-35.zip</url></complete></archive></archives></remotePackage>
<remotePackage path="platforms;android-Baklava"><revision><major>1</major></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>6</size><checksum type="sha1">x</checksum><url>b.zip</url></complete></archive></archives></remotePackage>
<remotePackage path="build-tools;36.0.0"><revision><major>36</major><minor>0</minor><micro>0</micro></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>70</size><checksum type="sha1">bt36</checksum><url>build-tools_r36_windows.zip</url></complete><host-os>windows</host-os></archive></archives></remotePackage>
<remotePackage path="build-tools;37.0.0-rc1"><revision><major>37</major><minor>0</minor><micro>0</micro><preview>1</preview></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>7</size><checksum type="sha1">rc</checksum><url>rc.zip</url></complete><host-os>windows</host-os></archive></archives></remotePackage>"#;
    let platform = parse_platform(more).unwrap();
    assert_eq!(platform.version, "Android API 36");
    assert!(platform.target.ends_with("platforms/android-36"));
    let tools = parse_build_tools(more).unwrap();
    assert_eq!(tools.version, "36.0.0");
    assert!(tools.target.ends_with("build-tools/36.0.0") && tools.url.ends_with("r36_windows.zip"));

    let license = parse_license(TOOLS, ANDROID_LICENSE).unwrap();
    assert!(license.starts_with("Terms & Conditions") && license.ends_with("\"this\"."));
    assert!(parse_license(TOOLS, "no-such-license").is_none());
}

#[test]
fn java_comes_only_from_adoptiums_own_releases() {
    let answer = |link: &str| {
        format!(
            r#"[{{"binary":{{"package":{{"name":"OpenJDK17U-jdk_x64_windows_hotspot_17.0.13_11.zip",
            "link":"{link}","size":190000000,"checksum":"ABCDEF"}}}},
            "version":{{"openjdk_version":"17.0.13+11"}}}}]"#
        )
    };
    let good = "https://github.com/adoptium/temurin17-binaries/releases/download/x/jdk.zip";
    let java = parse_java(&answer(good)).unwrap();
    assert_eq!((java.item, java.version.as_str()), (Item::Java, "17.0.13+11"));
    assert_eq!(java.checksum, Checksum::Sha256("abcdef".into()));
    assert_eq!(java.target, PathBuf::from("jdk"));
    assert!(parse_java(&answer("https://example.com/jdk.zip")).is_none());
    assert!(parse_java("[]").is_none() && parse_java("not json").is_none());
}

#[test]
fn a_failed_build_says_which_android_parts_it_wants() {
    let lines = |text: &str| text.lines().map(str::to_string).collect::<Vec<_>>();
    assert_eq!(
        missing_packages(&lines(
            "   > Failed to find target with hash string 'android-34' in: D:\\sdk"
        )),
        ["platforms;android-34"]
    );
    assert_eq!(
        missing_packages(&lines("> Failed to find Build Tools revision 34.0.0")),
        ["build-tools;34.0.0"]
    );
    let refused = "> Failed to install the following Android SDK packages as some licences have not been accepted.\n     build-tools;35.0.0 Android SDK Build-Tools 35\n     platforms;android-35 Android SDK Platform 35\n     ndk;27.1.12297006 NDK (Side by side) 27.1.12297006";
    assert_eq!(
        missing_packages(&lines(refused)),
        ["build-tools;35.0.0", "platforms;android-35", "ndk;27.1.12297006"]
    );
    // Ordinary failures ask for nothing, and odd names are not passed on.
    assert!(missing_packages(&lines("error: cannot find symbol\nBUILD FAILED in 3s")).is_empty());
    assert!(
        missing_packages(&lines("Failed to find target with hash string 'android-34;rm -rf'"))
            .is_empty()
    );

    let index = r#"<channel id="channel-0">stable</channel>
<remotePackage path="platforms;android-34"><revision><major>3</major></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives><archive><complete><size>60</size><checksum type="sha1">AB</checksum><url>platform-34-ext7_r03.zip</url></complete></archive></archives></remotePackage>
<remotePackage path="ndk;27.1.12297006"><revision><major>27</major><minor>1</minor><micro>12297006</micro></revision>
  <uses-license ref="android-sdk-license"/><channelRef ref="channel-0"/>
  <archives>
  <archive><complete><size>1</size><checksum type="sha1">l</checksum><url>android-ndk-r27b-linux.zip</url></complete><host-os>linux</host-os></archive>
  <archive><complete><size>700</size><checksum type="sha1">w</checksum><url>android-ndk-r27b-windows.zip</url></complete><host-os>windows</host-os></archive>
  </archives></remotePackage>"#;
    let index = &format!(
        "<sdk:sdk-repository xmlns:sdk=\"http://schemas.android.com/sdk/android/repo/repository2/03\" xmlns:common=\"http://schemas.android.com/repository/android/common/02\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{}",
        index.replace(
            "<remotePackage path=\"platforms;android-34\"><revision>",
            "<remotePackage path=\"platforms;android-34\"><type-details xsi:type=\"sdk:platformDetailsType\"><api-level>34</api-level><layoutlib api=\"15\"/></type-details><display-name>Android SDK Platform 34</display-name><revision>"
        )
    );
    let platform = parse_extra(index, "platforms;android-34").unwrap();
    // It carries its own description for Android's tools, in the index's namespaces.
    let manifest = platform.manifest.clone().expect("a package.xml");
    assert!(manifest.contains("<common:repository xmlns:sdk="), "{manifest}");
    assert!(manifest.contains("<localPackage path=\"platforms;android-34\" obsolete=\"false\">"));
    assert!(
        manifest.contains("<api-level>34</api-level>") && manifest.contains("<major>3</major>")
    );
    assert!(manifest.contains("Android SDK Platform 34") && !manifest.contains("<archives>"));
    assert!(platform.target.ends_with("platforms/android-34") && platform.url.ends_with("r03.zip"));
    let ndk = parse_extra(index, "ndk;27.1.12297006").unwrap();
    assert!(ndk.target.ends_with("ndk/27.1.12297006") && ndk.url.ends_with("windows.zip"));
    assert!(parse_extra(index, "platforms;android-12").is_none());
    assert!(parse_extra(index, "emulator").is_none(), "only the kinds a build asks for");
}

#[test]
fn flutter_is_the_current_stable_from_googles_own_storage() {
    let list = |base: &str| {
        format!(
            r#"{{"base_url":"{base}","current_release":{{"beta":"b1","stable":"s1"}},
            "releases":[
              {{"hash":"b1","channel":"beta","version":"3.51.0-0.1.pre","archive":"beta/windows/b.zip","sha256":"BB"}},
              {{"hash":"s1","channel":"beta","version":"3.50.2","archive":"beta/windows/x.zip","sha256":"XX"}},
              {{"hash":"s1","channel":"stable","version":"3.50.2","archive":"stable/windows/flutter_windows_3.50.2-stable.zip","sha256":"AB12"}}
            ]}}"#
        )
    };
    let good = "https://storage.googleapis.com/flutter_infra_release/releases";
    let flutter = parse_flutter(&list(good)).unwrap();
    assert_eq!((flutter.item, flutter.version.as_str()), (Item::Flutter, "3.50.2"));
    assert!(flutter.url.ends_with("/stable/windows/flutter_windows_3.50.2-stable.zip"));
    assert_eq!(flutter.checksum, Checksum::Sha256("ab12".into()));
    assert_eq!(flutter.target, PathBuf::from("flutter"));
    assert!(parse_flutter(&list("https://example.com/releases")).is_none());
    assert!(parse_flutter("{}").is_none());
    // It is optional, and not under Google's Android licence.
    assert!(Item::Flutter.optional() && !Item::Flutter.android() && !Item::Java.optional());
}

#[test]
fn sizes_and_the_emulators_speed_check_read_plainly() {
    assert_eq!(size_text(8_186_951), "8 MB");
    assert_eq!(size_text(1_895_447_397), "1.8 GB");
    assert_eq!(size_text(10), "1 MB");
    let usable = "accel:\n0\nWHPX(10.0.26300) is installed and usable.\naccel\n";
    assert_eq!(parse_acceleration(usable).unwrap(), "WHPX(10.0.26300) is installed and usable.");
    let missing = "accel:\n6\nPlease enable Windows Hypervisor Platform.\naccel\n";
    assert!(parse_acceleration(missing).unwrap_err().contains("Hypervisor"));
    assert!(parse_acceleration("").is_err());
    assert_eq!(Item::from_key("java"), Some(Item::Java));
    assert!(Item::from_key("python").is_none());
    assert!(Item::Java.needed_to_run() != Item::Emulator.needed_to_run());
}

/// A zip holding `top/hello.txt` and `top/bin/tool`.
fn sample_zip(top: &str, text: &str) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut bytes);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(format!("{top}/hello.txt"), options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
        zip.start_file(format!("{top}/bin/tool"), options).unwrap();
        zip.write_all(&vec![7u8; 300_000]).unwrap();
        zip.finish().unwrap();
    }
    bytes.into_inner()
}

/// Serves `body` on this PC, honouring `Range`, and counts the bytes sent.
fn serve(body: Vec<u8>, sent: Arc<AtomicUsize>) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = format!("http://{}/file.zip", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut from = None;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
                    from = range.trim().trim_end_matches('-').parse::<usize>().ok();
                }
            }
            let mut stream = stream;
            let (status, part) = match from {
                Some(from) => (
                    format!(
                        "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
                        body.len() - 1,
                        body.len()
                    ),
                    &body[from..],
                ),
                None => ("200 OK".to_string(), &body[..]),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                part.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(part);
            sent.fetch_add(part.len(), Ordering::SeqCst);
        }
    });
    address
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-toolchain-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn package(url: &str, body: &[u8], target: &str) -> Package {
    Package {
        item: Item::Java,
        version: "test".into(),
        url: url.to_string(),
        size: body.len() as u64,
        checksum: Checksum::Sha256(hex(&sha2::Sha256::digest(body))),
        target: PathBuf::from(target),
        manifest: None,
    }
}

#[test]
fn a_package_is_fetched_checked_and_put_in_place() {
    let home = scratch("install");
    let body = sample_zip("jdk-17.0.1+2", "hello");
    let sent = Arc::new(AtomicUsize::new(0));
    let url = serve(body.clone(), sent.clone());
    let package = package(&url, &body, "jdk");
    let phases = Mutex::new(Vec::new());
    let note = |phase: Phase| {
        let name = match phase {
            Phase::Downloading { .. } => "download",
            Phase::Checking => "check",
            Phase::Unpacking => "unpack",
        };
        let mut phases = phases.lock().unwrap();
        if phases.last() != Some(&name) {
            phases.push(name);
        }
    };
    let go = AtomicBool::new(false);
    install(&home, &package, &note, &go).unwrap();
    assert_eq!(*phases.lock().unwrap(), ["download", "check", "unpack"]);
    // The archive's one top folder became the target, whatever it was called.
    assert_eq!(fs::read_to_string(home.join("jdk/hello.txt")).unwrap(), "hello");
    assert_eq!(fs::metadata(home.join("jdk/bin/tool")).unwrap().len(), 300_000);
    assert!(!home.join(".unpack-java").exists(), "nothing is left lying about");
    assert!(fs::read_dir(home.join("downloads")).unwrap().next().is_none());

    // An archive with its files at the top (no folder of its own) lands whole.
    let flat = {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut bytes);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("bin/cmake.exe", options).unwrap();
        zip.write_all(b"x").unwrap();
        zip.start_file("source.properties", options).unwrap();
        zip.write_all(b"Pkg.Revision=3.22.1").unwrap();
        zip.finish().unwrap();
        bytes.into_inner()
    };
    let url = serve(flat.clone(), sent.clone());
    install(&home, &self::package(&url, &flat, "sdk/cmake/3.22.1"), &|_| {}, &go).unwrap();
    assert!(home.join("sdk/cmake/3.22.1/bin/cmake.exe").is_file());
    assert!(home.join("sdk/cmake/3.22.1/source.properties").is_file());

    // A newer release replaces the old copy.
    let newer = sample_zip("jdk-17.0.2+1", "newer");
    let url = serve(newer.clone(), sent.clone());
    install(&home, &self::package(&url, &newer, "jdk"), &|_| {}, &go).unwrap();
    assert_eq!(fs::read_to_string(home.join("jdk/hello.txt")).unwrap(), "newer");
    assert!(!home.join("jdk.old").exists());
    let _ = fs::remove_dir_all(home);
}

#[test]
fn a_cut_download_carries_on_and_a_wrong_one_is_deleted() {
    let home = scratch("resume");
    let body = sample_zip("tools", "resumed");
    let sent = Arc::new(AtomicUsize::new(0));
    let url = serve(body.clone(), sent.clone());
    let package = package(&url, &body, "sdk/tools");
    // The first third is already there from last time.
    let downloads = home.join("downloads");
    fs::create_dir_all(&downloads).unwrap();
    let third = body.len() / 3;
    fs::write(downloads.join("file.zip.part"), &body[..third]).unwrap();
    let go = AtomicBool::new(false);
    install(&home, &package, &|_| {}, &go).unwrap();
    assert_eq!(sent.load(Ordering::SeqCst), body.len() - third, "only the rest was sent");
    assert_eq!(fs::read_to_string(home.join("sdk/tools/hello.txt")).unwrap(), "resumed");

    // A file that does not match its checksum is refused and removed.
    let mut wrong = package.clone();
    wrong.checksum = Checksum::Sha256("00".repeat(32));
    wrong.target = PathBuf::from("sdk/other");
    let why = install(&home, &wrong, &|_| {}, &go).unwrap_err();
    assert!(why.contains("checksum") && why.contains("deleted"), "{why}");
    assert!(!home.join("sdk/other").exists(), "nothing was unpacked");
    assert!(fs::read_dir(&downloads).unwrap().next().is_none(), "the bad file is gone");

    // Cancelled before it starts: nothing happens, and it says so.
    let stop = AtomicBool::new(true);
    assert_eq!(install(&home, &package, &|_| {}, &stop).unwrap_err(), "Cancelled.");
    // A server that is not there fails with words.
    let gone = self::package("http://127.0.0.1:9/file.zip", &body, "sdk/gone");
    assert!(install(&home, &gone, &|_| {}, &go).unwrap_err().contains("127.0.0.1"));
    let _ = fs::remove_dir_all(home);
}

#[test]
fn setup_runs_its_packages_in_turn_and_reports() {
    let home = scratch("setup");
    assert_eq!(missing(&home), Item::ALL);
    let body = sample_zip("jdk-x", "java");
    let url = serve(body.clone(), Arc::new(AtomicUsize::new(0)));
    let good = package(&url, &body, "jdk");
    let mut bad = good.clone();
    bad.item = Item::Emulator;
    bad.checksum = Checksum::Sha256("11".repeat(32));
    bad.target = PathBuf::from("sdk/emulator");
    let setup = Setup::start(home.clone(), vec![good, bad]);
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while !setup.state().finished && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let state = setup.state();
    assert_eq!(state.done, [Item::Java]);
    assert!(state.failed.unwrap().contains("Android Emulator"));
    assert!(state.current.is_none());
    // Java counts as installed only with its program in place.
    assert!(!Item::Java.installed(&home));
    fs::create_dir_all(home.join("jdk/bin")).unwrap();
    fs::write(home.join("jdk/bin").join(exe("java")), b"").unwrap();
    assert!(Item::Java.installed(&home));
    assert_eq!(
        missing(&home),
        [
            Item::PlatformTools,
            Item::Emulator,
            Item::SystemImage,
            Item::Platform,
            Item::BuildTools,
            Item::Flutter,
        ]
    );
    let _ = fs::remove_dir_all(home);
}
