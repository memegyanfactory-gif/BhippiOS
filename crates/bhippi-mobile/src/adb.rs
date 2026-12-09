//! Android's own tool for talking to a device (`adb`): the screen as text,
//! installing and starting apps, logs.

use std::io::Read as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::ui::{UiNode, parse_dump};

/// `adb` aimed at one device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adb {
    pub exe: PathBuf,
    /// The device's name to adb ("emulator-5554").
    pub serial: String,
}

const QUICK: Duration = Duration::from_secs(20);
/// A large app can take a while to copy and install.
const INSTALL: Duration = Duration::from_secs(180);

impl Adb {
    /// Runs `adb -s <serial> <args>` and returns what it printed, or its
    /// error text. Ends it after `limit`.
    pub fn run(&self, args: &[&str], limit: Duration) -> Result<String, String> {
        match self.run_once(args, limit) {
            // The first call may find adb's background server not started
            // yet, or the device not yet known to it: wait, then once more.
            Err(why) if not_ready(&why) => {
                let _ = self.run_once(&["wait-for-device"], QUICK);
                self.run_once(args, limit)
            }
            other => other,
        }
    }

    fn run_once(&self, args: &[&str], limit: Duration) -> Result<String, String> {
        self.exec(true, args, limit).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Like [`Adb::run`], for a command whose answer is not text (a picture).
    pub fn run_bytes(&self, args: &[&str], limit: Duration) -> Result<Vec<u8>, String> {
        self.exec(true, args, limit)
    }

    /// Runs `adb <args>` aimed at no one device (`adb devices`).
    pub fn run_plain(&self, args: &[&str], limit: Duration) -> Result<String, String> {
        self.exec(false, args, limit).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn exec(&self, aimed: bool, args: &[&str], limit: Duration) -> Result<Vec<u8>, String> {
        let mut command = Command::new(&self.exe);
        if aimed {
            command.args(["-s", &self.serial]);
        }
        command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = crate::emulator::spawn_guarded(&mut command)
            .map_err(|e| format!("Could not run adb: {e}"))?;
        // Both pipes are read as it runs, so a long answer cannot block it.
        let reader = |pipe: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(mut pipe) = pipe {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                bytes
            })
        };
        let printed = reader(child.stdout.take().map(|p| Box::new(p) as _));
        let errors = reader(child.stderr.take().map(|p| Box::new(p) as _));
        let until = Instant::now() + limit;
        let ok = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status.success()),
                Ok(None) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let (printed, errors) =
            (printed.join().unwrap_or_default(), errors.join().unwrap_or_default());
        match ok {
            Some(true) => Ok(printed),
            Some(false) => {
                let errors = String::from_utf8_lossy(&errors);
                let said = if errors.trim().is_empty() {
                    String::from_utf8_lossy(&printed).trim().to_string()
                } else {
                    errors.trim().to_string()
                };
                Err(said)
            }
            None => Err("The device did not answer in time.".into()),
        }
    }

    fn shell(&self, command: &str) -> Result<String, String> {
        self.run(&["shell", command], QUICK)
    }

    /// What is on the screen, as nodes.
    pub fn ui(&self) -> Result<Vec<UiNode>, String> {
        let xml = self.run(&["exec-out", "uiautomator", "dump", "/dev/tty"], QUICK)?;
        if !xml.contains("<hierarchy") {
            return Err(format!("The screen could not be read: {}", xml.trim()));
        }
        Ok(parse_dump(&xml))
    }

    /// Installs an app file, replacing an older copy and keeping its data.
    pub fn install(&self, apk: &std::path::Path) -> Result<String, String> {
        let path = apk.to_string_lossy();
        let said = self.run(&["install", "-r", &path], INSTALL)?;
        if said.contains("Success") { Ok("Installed.".into()) } else { Err(said.trim().into()) }
    }

    /// Opens an app the way tapping its icon does.
    pub fn launch(&self, package: &str) -> Result<String, String> {
        check_package(package)?;
        let said =
            self.shell(&format!("monkey -p {package} -c android.intent.category.LAUNCHER 1"));
        match said {
            Ok(said) if !said.contains("No activities found") => Ok(format!("Opened {package}.")),
            _ => Err(format!("{package} is not installed, or has no screen to open.")),
        }
    }

    /// Types into the focused field. Plain ASCII only: Android's `input`
    /// command cannot type anything else. A line break presses Enter.
    pub fn type_text(&self, text: &str) -> Result<(), String> {
        if !typeable(text) {
            return Err("Only plain English letters, digits and punctuation can be typed.".into());
        }
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.shell("input keyevent 66")?;
            }
            if !line.is_empty() {
                self.shell(&format!("input text {}", quote_for_input(line)))?;
            }
        }
        Ok(())
    }

    pub fn stop(&self, package: &str) -> Result<String, String> {
        check_package(package)?;
        self.shell(&format!("am force-stop {package}")).map(|_| format!("Stopped {package}."))
    }

    pub fn clear_data(&self, package: &str) -> Result<String, String> {
        check_package(package)?;
        let said = self.shell(&format!("pm clear {package}"))?;
        if said.contains("Success") {
            Ok(format!("Cleared {package}'s data."))
        } else {
            Err(said.trim().into())
        }
    }

    pub fn uninstall(&self, package: &str) -> Result<String, String> {
        check_package(package)?;
        let said = self.run(&["uninstall", package], QUICK)?;
        if said.contains("Success") {
            Ok(format!("Uninstalled {package}."))
        } else {
            Err(said.trim().into())
        }
    }

    /// Pulls down the notifications (`true`) or the quick settings.
    pub fn open_panel(&self, notifications: bool) -> Result<String, String> {
        let which = if notifications { "expand-notifications" } else { "expand-settings" };
        self.shell(&format!("cmd statusbar {which}"))
    }

    /// Presses Android's own Paste key (what is on the clipboard goes
    /// into the focused field).
    pub fn paste(&self) -> Result<String, String> {
        self.shell("input keyevent 279")
    }

    /// Changes a system setting: `dark` ("on" / "off") or `font_scale`
    /// (0.85 to 2). `location` is the emulator's alone.
    pub fn set(&self, name: &str, value: &str) -> Result<String, String> {
        match name {
            "dark" => {
                let night = match value {
                    "on" | "true" | "yes" | "dark" => "yes",
                    "off" | "false" | "no" | "light" => "no",
                    _ => return Err("`dark` is on or off.".into()),
                };
                self.shell(&format!("cmd uimode night {night}"))?;
                Ok(format!("Dark mode is {}.", if night == "yes" { "on" } else { "off" }))
            }
            "font_scale" => {
                let scale: f32 =
                    value.parse().map_err(|_| "`font_scale` is a number like 1.3.".to_string())?;
                if !(0.85..=2.).contains(&scale) {
                    return Err("`font_scale` is between 0.85 and 2.".into());
                }
                self.shell(&format!("settings put system font_scale {scale}"))?;
                Ok(format!("Text size is {scale} times the usual."))
            }
            "location" => {
                let (lat, lon) = parse_location(value)?;
                // The emulator's own console command; a real phone has none.
                if !self.serial.starts_with("emulator-") {
                    return Err("A real phone's location cannot be set from here.".into());
                }
                self.run(&["emu", "geo", "fix", &lon.to_string(), &lat.to_string()], QUICK)?;
                Ok(format!("The phone now reports being at {lat}, {lon}."))
            }
            _ => Err("`setting` is dark, font_scale or location.".into()),
        }
    }

    /// Opens a link (a web address or an app's own link).
    pub fn open_link(&self, link: &str) -> Result<String, String> {
        if link.is_empty() || link.chars().any(|c| c.is_whitespace() || "'\"`$;|&<>\\".contains(c))
        {
            return Err("That link has characters that cannot be passed on.".into());
        }
        self.shell(&format!("am start -a android.intent.action.VIEW -d '{link}'"))
            .map(|_| format!("Opened {link}."))
    }

    /// Apps the user installed (not the system's own), sorted.
    pub fn packages(&self) -> Result<Vec<String>, String> {
        let said = self.shell("pm list packages -3")?;
        let mut names: Vec<String> = said
            .lines()
            .filter_map(|line| line.trim().strip_prefix("package:"))
            .map(str::to_string)
            .collect();
        names.sort();
        Ok(names)
    }

    /// The newest `lines` log lines: of one app when `package` is given
    /// and running, otherwise warnings and errors from everything.
    pub fn logs(&self, package: Option<&str>, lines: usize) -> Result<String, String> {
        let count = lines.clamp(1, 500).to_string();
        let pid = match package {
            Some(package) => {
                check_package(package)?;
                let pid = self.shell(&format!("pidof {package}")).unwrap_or_default();
                let pid = pid.split_whitespace().next().unwrap_or_default().to_string();
                if pid.is_empty() {
                    return self.crash(package);
                }
                Some(pid)
            }
            None => None,
        };
        let mut args = vec!["logcat", "-d", "-v", "brief", "-t", &count];
        let pid_arg;
        match &pid {
            Some(pid) => {
                pid_arg = format!("--pid={pid}");
                args.push(&pid_arg);
            }
            None => args.push("*:W"),
        }
        self.run(&args, QUICK)
    }

    /// Why an app that is not running last died, from the crash log.
    fn crash(&self, package: &str) -> Result<String, String> {
        let said = self.run(&["logcat", "-d", "-b", "crash", "-v", "brief", "-t", "200"], QUICK)?;
        let about: Vec<&str> = said.lines().filter(|line| !line.starts_with("-----")).collect();
        if about.iter().any(|line| line.contains(package)) {
            Ok(format!("{package} is not running. Its last crash:\n{}", about.join("\n")))
        } else {
            Ok(format!("{package} is not running, and no crash of it is in the log."))
        }
    }
}

/// `28.61,77.20` as latitude and longitude.
pub fn parse_location(value: &str) -> Result<(f64, f64), String> {
    let wrong = || "`location` is latitude,longitude, like 28.61,77.20.".to_string();
    let (lat, lon) = value.split_once(',').ok_or_else(wrong)?;
    let (lat, lon): (f64, f64) =
        (lat.trim().parse().map_err(|_| wrong())?, lon.trim().parse().map_err(|_| wrong())?);
    if !(-90. ..=90.).contains(&lat) || !(-180. ..=180.).contains(&lon) {
        return Err(wrong());
    }
    Ok((lat, lon))
}

fn not_ready(why: &str) -> bool {
    ["device offline", "daemon not running", "no devices", "not found"]
        .iter()
        .any(|sign| why.contains(sign))
}

/// Whether [`Adb::type_text`] can type `text`.
pub fn typeable(text: &str) -> bool {
    text.chars().all(|c| c == '\n' || (c.is_ascii() && !c.is_ascii_control()))
}

/// `text` as one argument of the device's `input text`: in single quotes
/// for the device's shell, with spaces written the way `input` wants.
fn quote_for_input(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        match c {
            ' ' => quoted.push_str("%s"),
            '\'' => quoted.push_str("'\\''"),
            c => quoted.push(c),
        }
    }
    quoted.push('\'');
    quoted
}

/// App ids are letters, digits, dots and underscores: nothing a shell
/// could read as a command.
fn check_package(package: &str) -> Result<(), String> {
    let fine = !package.is_empty()
        && package.contains('.')
        && package.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    if fine { Ok(()) } else { Err(format!("\"{package}\" is not an app id like com.example.app.")) }
}

#[cfg(test)]
pub(crate) fn package_is_safe(package: &str) -> bool {
    check_package(package).is_ok()
}

#[cfg(test)]
pub(crate) fn quoted(text: &str) -> String {
    quote_for_input(text)
}
