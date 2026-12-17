//! What kind of mobile project a folder holds, and the commands that put
//! it on the phone. The frameworks' own tools do the building, installing
//! and opening; Bhippi starts them aimed at its device.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    Expo,
    ReactNative,
    Flutter,
    NativeAndroid,
    Capacitor,
    /// A web app with a dev server, shown in the phone's browser.
    Web,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Expo => "Expo",
            Self::ReactNative => "React Native",
            Self::Flutter => "Flutter",
            Self::NativeAndroid => "Android (Gradle)",
            Self::Capacitor => "Capacitor",
            Self::Web => "Web app",
        }
    }

    /// Building it compiles Android code, which needs Java.
    pub fn needs_java(self) -> bool {
        !matches!(self, Self::Expo | Self::Web)
    }

    pub fn needs_flutter(self) -> bool {
        self == Self::Flutter
    }

    pub fn needs_node(self) -> bool {
        !matches!(self, Self::Flutter | Self::NativeAndroid)
    }
}

/// Which tool installs a JavaScript project's packages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl Manager {
    fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }

    /// The program that runs a package's own command (`npx expo …`).
    fn runner(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Npm => ("npx", &[]),
            Self::Pnpm => ("pnpm", &["exec"]),
            Self::Yarn => ("yarn", &[]),
            Self::Bun => ("bunx", &[]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub dir: PathBuf,
    pub kind: ProjectKind,
    pub manager: Manager,
    /// Its packages are installed (`node_modules` is there).
    pub installed: bool,
    /// The package.json script that starts a web dev server.
    pub dev_script: Option<String>,
    /// A native Android app's id, read from its Gradle file.
    pub app_id: Option<String>,
}

/// One command of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What it is doing, for the status line ("Installing packages").
    pub what: &'static str,
    pub program: String,
    pub args: Vec<String>,
    /// It keeps running (a dev server); otherwise the next step waits for
    /// it to end well.
    pub stays: bool,
    /// The folder inside the project it runs in ("" is the project's own).
    pub dir: &'static str,
}

impl Step {
    fn new(what: &'static str, program: &str, args: &[&str], stays: bool) -> Self {
        Self {
            what,
            program: program.to_string(),
            args: args.iter().map(|a| (*a).to_string()).collect(),
            stays,
            dir: "",
        }
    }

    fn inside(mut self, dir: &'static str) -> Self {
        self.dir = dir;
        self
    }

    /// The command as one line, for showing.
    pub fn line(&self) -> String {
        std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Reads `dir` and says what project it is; `None` when it is not one
/// Bhippi knows how to put on a phone.
pub fn detect(dir: &Path) -> Option<Project> {
    let has = |name: &str| dir.join(name).exists();
    let package: Option<serde_json::Value> = std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let depends = |name: &str| {
        package.as_ref().is_some_and(|p| {
            ["dependencies", "devDependencies"].iter().any(|k| p[*k].get(name).is_some())
        })
    };
    let script = |name: &str| {
        package.as_ref().and_then(|p| p["scripts"].get(name)).map(|_| name.to_string())
    };
    let kind = if has("pubspec.yaml") {
        ProjectKind::Flutter
    } else if depends("expo") {
        ProjectKind::Expo
    } else if ["capacitor.config.ts", "capacitor.config.js", "capacitor.config.json"]
        .iter()
        .any(|name| has(name))
    {
        ProjectKind::Capacitor
    } else if depends("react-native") && has("android") {
        ProjectKind::ReactNative
    } else if has("settings.gradle") || has("settings.gradle.kts") {
        ProjectKind::NativeAndroid
    } else if package.is_some() && (script("dev").is_some() || script("start").is_some()) {
        ProjectKind::Web
    } else {
        return None;
    };
    let manager = if has("pnpm-lock.yaml") {
        Manager::Pnpm
    } else if has("yarn.lock") {
        Manager::Yarn
    } else if has("bun.lockb") || has("bun.lock") {
        Manager::Bun
    } else {
        Manager::Npm
    };
    let app_id = (kind == ProjectKind::NativeAndroid).then(|| gradle_app_id(dir)).flatten();
    Some(Project {
        dir: dir.to_path_buf(),
        kind,
        manager,
        installed: has("node_modules"),
        dev_script: script("dev").or_else(|| script("start")),
        app_id,
    })
}

/// The project of `dir`: its own, or the one in a folder inside it (an app
/// beside a game, or `app/` in a repository), phone apps first.
pub fn project_in(dir: &Path) -> Option<Project> {
    if let Some(own) = detect(dir) {
        return Some(own);
    }
    let mut level = vec![dir.to_path_buf()];
    let mut web = None;
    for _ in 0..2 {
        let mut next = Vec::new();
        for folder in &level {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    !name.starts_with('.')
                        && !["node_modules", "target", "dist", "build", "export"]
                            .contains(&name.as_str())
                })
                .map(|e| e.path())
                .collect();
            inside.sort();
            next.extend(inside);
        }
        for folder in &next {
            match detect(folder) {
                Some(p) if p.is_phone_app() => return Some(p),
                Some(p) if web.is_none() => web = Some(p),
                _ => {}
            }
        }
        level = next;
    }
    web
}

/// `applicationId "com.example.app"` (or `= "…"`) in the app module.
fn gradle_app_id(dir: &Path) -> Option<String> {
    ["app/build.gradle", "app/build.gradle.kts"].iter().find_map(|file| {
        let text = std::fs::read_to_string(dir.join(file)).ok()?;
        let rest = &text[text.find("applicationId")? + "applicationId".len()..];
        let rest = &rest[rest.find(['"', '\''])? + 1..];
        let id = &rest[..rest.find(['"', '\''])?];
        (!id.is_empty()).then(|| id.to_string())
    })
}

impl Project {
    /// Made for a phone: a native or cross-platform app, or a web app that
    /// can be installed (it has a web manifest). A plain web page is not.
    pub fn is_phone_app(&self) -> bool {
        self.kind != ProjectKind::Web
            || ["manifest.json", "manifest.webmanifest", "site.webmanifest"].iter().any(|f| {
                ["", "public", "static", "src"].iter().any(|d| self.dir.join(d).join(f).is_file())
            })
    }

    /// The commands that put the project on the device `serial`, in order.
    pub fn steps(&self, serial: &str) -> Vec<Step> {
        let mut steps = Vec::new();
        if self.kind.needs_node() && !self.installed {
            steps.push(Step::new(
                "Installing packages",
                self.manager.program(),
                &["install"],
                false,
            ));
        }
        let (runner, lead) = self.manager.runner();
        let with = |args: &[&str]| -> Vec<String> {
            lead.iter().chain(args).map(|a| (*a).to_string()).collect()
        };
        let step = |what, args: &[&str], stays| Step {
            what,
            program: runner.to_string(),
            args: with(args),
            stays,
            dir: "",
        };
        match self.kind {
            ProjectKind::Expo => {
                steps.push(step("Starting Expo", &["expo", "start", "--android"], true));
            }
            ProjectKind::ReactNative => {
                // The bundler first: the app asks it for its code the
                // moment it opens.
                steps.push(step("Starting the bundler", &["react-native", "start"], true));
                steps.push(step(
                    "Building and installing",
                    &["react-native", "run-android", "--no-packager"],
                    false,
                ));
            }
            ProjectKind::Capacitor => {
                // The Android side of the project is made the first time.
                if !self.dir.join("android").is_dir() {
                    steps.push(step(
                        "Adding Android to the project",
                        &["cap", "add", "android"],
                        false,
                    ));
                }
                steps.push(step(
                    "Building and installing",
                    &["cap", "run", "android", "--target", serial],
                    false,
                ));
            }
            ProjectKind::Flutter => {
                steps.push(Step::new(
                    "Building and running",
                    "flutter",
                    &["run", "-d", serial],
                    true,
                ));
            }
            ProjectKind::NativeAndroid => {
                let gradle = if cfg!(windows) { r".\gradlew.bat" } else { "./gradlew" };
                steps.push(Step::new("Building and installing", gradle, &["installDebug"], false));
            }
            ProjectKind::Web => {
                let script = self.dev_script.as_deref().unwrap_or("dev");
                steps.push(Step::new(
                    "Starting the dev server",
                    self.manager.program(),
                    &["run", script],
                    true,
                ));
            }
        }
        steps
    }

    /// The commands that make the file a store takes (an Android app
    /// bundle), in order; `Err` says why Bhippi cannot make one here.
    pub fn release_steps(&self) -> Result<Vec<Step>, String> {
        let gradle = if cfg!(windows) { r".\gradlew.bat" } else { "./gradlew" };
        let (runner, lead) = self.manager.runner();
        let package = |what, args: &[&str]| Step {
            what,
            program: runner.to_string(),
            args: lead.iter().chain(args).map(|a| (*a).to_string()).collect(),
            stays: false,
            dir: "",
        };
        let mut steps = Vec::new();
        if self.kind.needs_node() && !self.installed {
            steps.push(Step::new(
                "Installing packages",
                self.manager.program(),
                &["install"],
                false,
            ));
        }
        match self.kind {
            ProjectKind::NativeAndroid => {
                steps.push(Step::new(
                    "Building the release bundle",
                    gradle,
                    &["bundleRelease"],
                    false,
                ));
            }
            ProjectKind::ReactNative => steps.push(
                Step::new("Building the release bundle", gradle, &["bundleRelease"], false)
                    .inside("android"),
            ),
            ProjectKind::Capacitor => {
                steps.push(package("Copying the web app in", &["cap", "sync", "android"]));
                steps.push(
                    Step::new("Building the release bundle", gradle, &["bundleRelease"], false)
                        .inside("android"),
                );
            }
            ProjectKind::Flutter => steps.push(Step::new(
                "Building the release bundle",
                "flutter",
                &["build", "appbundle"],
                false,
            )),
            ProjectKind::Web => {
                steps.push(Step::new(
                    "Building the site",
                    self.manager.program(),
                    &["run", "build"],
                    false,
                ));
            }
            ProjectKind::Expo => {
                return Err("An Expo app's store build is made by Expo's own service (EAS), \
                            which needs the user's Expo account: `npx eas build -p android`, \
                            run by the user in a terminal."
                    .into());
            }
        }
        Ok(steps)
    }

    /// Where a release build leaves its file, newest first.
    pub fn release_outputs(&self) -> Vec<PathBuf> {
        let folders: &[&str] = match self.kind {
            ProjectKind::NativeAndroid => &["app/build/outputs/bundle/release"],
            ProjectKind::ReactNative | ProjectKind::Capacitor => {
                &["android/app/build/outputs/bundle/release"]
            }
            ProjectKind::Flutter => &["build/app/outputs/bundle/release"],
            ProjectKind::Web => &["dist", "build", "out"],
            ProjectKind::Expo => &[],
        };
        let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
        for folder in folders {
            let dir = self.dir.join(folder);
            if self.kind == ProjectKind::Web {
                if dir.is_dir() {
                    return vec![dir];
                }
                continue;
            }
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "aab")
                    && let Ok(changed) = entry.metadata().and_then(|m| m.modified())
                {
                    found.push((changed, path));
                }
            }
        }
        found.sort_by_key(|(changed, _)| std::cmp::Reverse(*changed));
        found.into_iter().map(|(_, path)| path).collect()
    }

    /// Whether `line` of a step's output means the app is up.
    pub fn is_ready(&self, line: &str) -> bool {
        let signs: &[&str] = match self.kind {
            // The first bundle reaching the phone, not just the server being up.
            ProjectKind::Expo => &["Android Bundled"],
            ProjectKind::Flutter => &["Flutter run key commands", "Syncing files to device"],
            ProjectKind::ReactNative => {
                &["Dev server ready", "Welcome to Metro", "Welcome to React Native"]
            }
            _ => &[],
        };
        signs.iter().any(|sign| line.contains(sign))
    }
}

/// A local web address in a line of output (`http://localhost:5173/`).
pub fn local_url(line: &str) -> Option<(String, u16)> {
    for host in ["http://localhost:", "http://127.0.0.1:", "http://0.0.0.0:", "http://[::1]:"] {
        if let Some(at) = line.find(host) {
            let rest = &line[at + host.len()..];
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            let port: u16 = digits.parse().ok()?;
            let path: String = rest[digits.len()..]
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
                .collect();
            let path = if path.starts_with('/') { path } else { "/".to_string() };
            return Some((format!("http://localhost:{port}{path}"), port));
        }
    }
    None
}

/// Removes terminal colour and cursor codes from a line of output.
pub fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            if !c.is_control() || c == '\t' {
                out.push(c);
            }
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                // Parameters, then one final letter.
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() || c == '~' {
                        break;
                    }
                }
            }
            Some(']') => {
                // A title or link: up to a bell or the string end.
                for c in chars.by_ref() {
                    if c == '\u{7}' || c == '\\' {
                        break;
                    }
                }
            }
            _ => {
                chars.next();
            }
        }
    }
    out
}
