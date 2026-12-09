//! Where the Android files are, and the virtual device made for a model.

use std::io;
use std::path::{Path, PathBuf};

use crate::DeviceSpec;

/// The folder Bhippi keeps Android in: `sdk` (the emulator, adb, system
/// images), `avd` (virtual devices) and `logs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sdk {
    home: PathBuf,
}

/// An installed Android system the emulator can boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemImage {
    /// "android-36".
    pub api: String,
    /// "google_apis".
    pub tag: String,
}

impl SystemImage {
    /// Its folder, relative to the SDK, the way AVD files write it.
    fn sysdir(&self) -> String {
        format!("system-images\\{}\\{}\\x86_64\\", self.api, self.tag)
    }

    /// The number in "android-36"; previews ("android-Baklava") sort last.
    fn level(&self) -> u32 {
        self.api.strip_prefix("android-").and_then(|n| n.parse().ok()).unwrap_or(0)
    }
}

impl Sdk {
    /// The Android folder at `home`, if the emulator is really in it.
    pub fn at(home: impl Into<PathBuf>) -> Option<Self> {
        let sdk = Self { home: home.into() };
        sdk.emulator_exe().is_file().then_some(sdk)
    }

    /// Looks in `setting` (Settings › Mobile, when the user chose a place),
    /// then for a `BhippiMobile` folder at the top of any drive.
    pub fn discover(setting: Option<&str>) -> Option<Self> {
        if let Some(found) = setting.filter(|s| !s.trim().is_empty()).and_then(Self::at) {
            return Some(found);
        }
        ('C'..='Z').find_map(|drive| Self::at(format!("{drive}:\\BhippiMobile")))
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn sdk_root(&self) -> PathBuf {
        self.home.join("sdk")
    }

    pub fn avd_home(&self) -> PathBuf {
        self.home.join("avd")
    }

    pub fn emulator_exe(&self) -> PathBuf {
        self.sdk_root().join("emulator").join(exe("emulator"))
    }

    pub fn adb_exe(&self) -> PathBuf {
        self.sdk_root().join("platform-tools").join(exe("adb"))
    }

    /// Bhippi's own Java, when setup has put one in the folder.
    pub fn java_home(&self) -> Option<PathBuf> {
        let home = self.home.join("jdk");
        home.join("bin").join(exe("java")).is_file().then_some(home)
    }

    /// Bhippi's own Flutter, when setup has put one in the folder.
    pub fn flutter_bin(&self) -> Option<PathBuf> {
        let bin = self.home.join("flutter").join("bin");
        bin.join("flutter.bat").is_file().then_some(bin)
    }

    /// The emulator's own output for a virtual device, kept for "why did
    /// it not start".
    pub fn log_file(&self, avd: &str) -> PathBuf {
        self.home.join("logs").join(format!("{avd}.log"))
    }

    /// The newest installed system image for this PC's processor.
    pub fn system_image(&self) -> Option<SystemImage> {
        let mut found = Vec::new();
        for api in dirs(&self.sdk_root().join("system-images")) {
            for tag in dirs(&api) {
                if tag.join("x86_64").join("system.img").is_file() {
                    found.push(SystemImage { api: name(&api), tag: name(&tag) });
                }
            }
        }
        found.into_iter().max_by_key(SystemImage::level)
    }

    /// Makes the virtual device for `spec` if it is not there yet, and
    /// returns its name. An existing one is left as it is (it holds the
    /// user's installed apps).
    pub fn ensure_avd(&self, spec: &DeviceSpec) -> io::Result<String> {
        let avd = avd_name(spec);
        let dir = self.avd_home().join(format!("{avd}.avd"));
        let pointer = self.avd_home().join(format!("{avd}.ini"));
        if dir.join("config.ini").is_file() && pointer.is_file() {
            return Ok(avd);
        }
        let image = self.system_image().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "No Android system image is installed.")
        })?;
        std::fs::create_dir_all(&dir)?;
        if !dir.join("config.ini").is_file() {
            std::fs::write(dir.join("config.ini"), config_ini(spec, &avd, &image))?;
        }
        std::fs::write(pointer, pointer_ini(&dir, &avd, &image))?;
        Ok(avd)
    }
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn dirs(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(parent) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The virtual device's name for a model: `bhippi_pixel_8`. Sizes are part
/// of a custom model's name, so two custom sizes are two devices.
pub fn avd_name(spec: &DeviceSpec) -> String {
    let id = spec.id.replace('-', "_");
    if spec.id == "custom" {
        format!("bhippi_custom_{}x{}", spec.width, spec.height)
    } else {
        format!("bhippi_{id}")
    }
}

/// The small file beside the device's folder that says where it is.
pub(crate) fn pointer_ini(dir: &Path, avd: &str, image: &SystemImage) -> String {
    format!(
        "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd\\{avd}.avd\ntarget={}\n",
        dir.display(),
        image.api
    )
}

/// The virtual device's hardware: the model's screen, and limits that suit
/// a desktop PC doing other work (4 cores, 4 GB, pictures drawn on the CPU).
pub(crate) fn config_ini(spec: &DeviceSpec, avd: &str, image: &SystemImage) -> String {
    let density = (spec.pixel_ratio * 160.).round() as u32;
    let lines = [
        format!("AvdId={avd}"),
        "PlayStore.enabled=false".into(),
        "abi.type=x86_64".into(),
        format!("avd.ini.displayname={}", spec.name),
        "avd.ini.encoding=UTF-8".into(),
        "disk.dataPartition.size=6G".into(),
        "fastboot.forceColdBoot=no".into(),
        "hw.accelerometer=yes".into(),
        "hw.audioInput=no".into(),
        "hw.battery=yes".into(),
        "hw.cpu.arch=x86_64".into(),
        "hw.cpu.ncore=4".into(),
        "hw.dPad=no".into(),
        "hw.gps=yes".into(),
        "hw.gpu.enabled=yes".into(),
        "hw.gpu.mode=swiftshader_indirect".into(),
        "hw.initialOrientation=portrait".into(),
        "hw.keyboard=yes".into(),
        format!("hw.lcd.density={density}"),
        format!("hw.lcd.height={}", spec.height),
        format!("hw.lcd.width={}", spec.width),
        "hw.mainKeys=no".into(),
        "hw.ramSize=4096".into(),
        "hw.sdCard=no".into(),
        "hw.sensors.orientation=yes".into(),
        format!("image.sysdir.1={}", image.sysdir()),
        "runtime.network.latency=none".into(),
        "runtime.network.speed=full".into(),
        "showDeviceFrame=no".into(),
        "skin.dynamic=yes".into(),
        format!("skin.name={}x{}", spec.width, spec.height),
        "skin.path=_no_skin".into(),
        format!("tag.display={}", image.tag.replace('_', " ")),
        format!("tag.id={}", image.tag),
        "vm.heapSize=256".into(),
    ];
    lines.join("\n") + "\n"
}
