//! One run of a project on the device: its commands, their output, and
//! whether the app is up. The commands are the frameworks' own; they are
//! started hidden, aimed at Bhippi's device, and end with the run.

use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::Adb;
use crate::emulator::Guarded;
use crate::project::{Project, ProjectKind, Step, local_url, plain};

/// How many lines of output are kept.
const KEPT_LINES: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    /// A step is going; the text says which ("Installing packages").
    Working(String),
    /// The app is on the device (a dev server may still be running).
    Ready,
    Failed(String),
    Stopped,
}

/// Shows a web address on a device that is a browser page.
pub type ShowUrl = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Installs Android parts by their names in Google's list.
pub type FetchParts = Arc<dyn Fn(&[String]) -> Result<(), String> + Send + Sync>;

/// What a run needs to know about the PC and the device.
#[derive(Clone)]
pub struct RunEnv {
    /// The Android tools' folder, when Android is set up.
    pub sdk_root: Option<PathBuf>,
    /// The running Android device, when the run is for one.
    pub adb: Option<Adb>,
    /// A Java install to build with, when Bhippi has its own.
    pub java_home: Option<PathBuf>,
    /// More folders of programs the commands may need (Bhippi's Flutter).
    pub tools: Vec<PathBuf>,
    /// Shows a web address on the device, when the device is a browser
    /// page (the layout preview) and not Android.
    pub show: Option<ShowUrl>,
    /// Installs named Android parts (`platforms;android-34`) a build
    /// turned out to need; `Err` says why it could not.
    pub fetch: Option<FetchParts>,
}

impl RunEnv {
    fn serial(&self) -> &str {
        self.adb.as_ref().map_or("", |adb| adb.serial.as_str())
    }
}

struct Shared {
    state: RunState,
    lines: VecDeque<String>,
    url: Option<String>,
}

pub struct Run {
    pub project: Project,
    /// What a finished run is called: "running", "built", "created".
    pub done: &'static str,
    pub started: std::time::Instant,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn say(shared: &Mutex<Shared>, line: String) {
    let mut shared = lock(shared);
    if shared.lines.len() == KEPT_LINES {
        shared.lines.pop_front();
    }
    shared.lines.push_back(line);
}

impl Run {
    /// Starts the project's steps on a thread of their own.
    pub fn start(project: Project, env: RunEnv) -> Self {
        let steps = project.steps(env.serial());
        Self::with_steps(project, env, steps, "running")
    }

    /// Makes a new Expo app in `dir` (an empty folder, or one with only a
    /// git repository in it) with Expo's own generator.
    pub fn create_expo(dir: PathBuf) -> Self {
        let project = Project {
            dir,
            kind: ProjectKind::Expo,
            manager: crate::Manager::Npm,
            installed: false,
            dev_script: None,
            app_id: None,
        };
        let step = Step {
            what: "Creating the Expo app",
            program: "npx".into(),
            args: ["--yes", "create-expo-app@latest", ".", "--template", "blank", "--no-install"]
                .iter()
                .map(|a| (*a).to_string())
                .collect(),
            stays: false,
            dir: "",
        };
        let env = RunEnv {
            sdk_root: None,
            adb: None,
            java_home: None,
            tools: Vec::new(),
            show: None,
            fetch: None,
        };
        Self::with_steps(project, env, vec![step], "created")
    }

    /// Starts a release build: the commands that make the file a store
    /// takes. Nothing is put on a device.
    pub fn release(project: Project, env: RunEnv) -> Result<Self, String> {
        let steps = project.release_steps()?;
        Ok(Self::with_steps(project, RunEnv { adb: None, show: None, ..env }, steps, "built"))
    }

    fn with_steps(project: Project, env: RunEnv, steps: Vec<Step>, done: &'static str) -> Self {
        let first = steps.first().map_or("Starting", |s| s.what).to_string();
        let shared = Arc::new(Mutex::new(Shared {
            state: RunState::Working(first),
            lines: VecDeque::new(),
            url: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (thread_project, thread_shared, thread_stop) =
            (project.clone(), shared.clone(), stop.clone());
        let spawned =
            std::thread::Builder::new().name("bhippi-mobile-run".into()).spawn(move || {
                let end = work(&thread_project, &env, &steps, &thread_shared, &thread_stop);
                let mut shared = lock(&thread_shared);
                // A run that reached Ready and then ended (a native app is
                // installed and open) stays Ready.
                shared.state = match end {
                    Ok(()) if thread_stop.load(Ordering::SeqCst) => RunState::Stopped,
                    Ok(()) => RunState::Ready,
                    Err(why) => RunState::Failed(why),
                };
            });
        if let Err(e) = spawned {
            lock(&shared).state = RunState::Failed(format!("Could not start: {e}"));
        }
        Self { project, done, started: std::time::Instant::now(), shared, stop }
    }

    pub fn state(&self) -> RunState {
        lock(&self.shared).state.clone()
    }

    /// The address the app is served at, for a web project.
    pub fn url(&self) -> Option<String> {
        lock(&self.shared).url.clone()
    }

    /// The newest `count` lines of output.
    pub fn tail(&self, count: usize) -> Vec<String> {
        let shared = lock(&self.shared);
        let skip = shared.lines.len().saturating_sub(count);
        shared.lines.iter().skip(skip).cloned().collect()
    }

    /// The lines that look like errors, oldest first, at most `count`.
    pub fn errors(&self, count: usize) -> Vec<String> {
        let shared = lock(&self.shared);
        let looks_bad = |line: &&String| {
            let lower = line.to_lowercase();
            ["error", "failed", "exception", "cannot find", "not found"]
                .iter()
                .any(|sign| lower.contains(sign))
        };
        shared.lines.iter().filter(looks_bad).take(count).cloned().collect()
    }

    /// Ends the run's commands. The state becomes Stopped shortly after.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Runs the steps in order. Returns when the last one has ended, or when
/// stopped; an error says which step failed.
fn work(
    project: &Project,
    env: &RunEnv,
    steps: &[Step],
    shared: &Arc<Mutex<Shared>>,
    stop: &AtomicBool,
) -> Result<(), String> {
    // Expo Go may still hold an earlier run of the project, tied to a dev
    // server that is gone: it would show old code and never reload. Closed
    // first, it opens the project fresh from this run's server.
    if project.kind == ProjectKind::Expo
        && let Some(adb) = &env.adb
    {
        let _ = adb.stop("host.exp.exponent");
    }
    // Servers started before the build they serve (a bundler): they keep
    // running beside the later steps and end with the run.
    let mut servers: Vec<(Guarded, &'static str)> = Vec::new();
    let (mut index, mut fetched) = (0, 0);
    while let Some(step) = steps.get(index) {
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let seen = lock(shared).lines.len();
        lock(shared).state = RunState::Working(step.what.to_string());
        say(shared, format!("> {}", step.line()));
        let mut process = spawn(project, env, step)
            .map_err(|e| format!("{} could not start ({}): {e}", step.what, step.program))?;
        let readers: Vec<_> = [
            process.child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
            process.child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        .map(|pipe| {
            let (shared, project, env) = (shared.clone(), project.clone(), env.clone());
            // Only the last step's output can say the app is up; a server
            // started ahead of the build says nothing about the app.
            let stays = step.stays && index + 1 == steps.len();
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
                    let line = plain(String::from_utf8_lossy(&line).trim_end());
                    if line.trim().is_empty() {
                        continue;
                    }
                    on_line(&project, &env, &shared, &line, stays);
                    say(&shared, line);
                }
            })
        })
        .collect();
        // A server that is not the last step is left running.
        if step.stays && index + 1 < steps.len() {
            servers.push((process, step.what));
            index += 1;
            // A moment for it to come up before what needs it starts.
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        let ended = loop {
            if stop.load(Ordering::SeqCst) {
                process.kill();
                break None;
            }
            if let Some(what) = ended_server(&mut servers) {
                process.kill();
                return Err(format!("{what} ended by itself. See the output."));
            }
            match process.child.try_wait() {
                Ok(Some(status)) => break Some(status.success()),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break Some(false),
            }
        };
        for reader in readers {
            let _ = reader.join();
        }
        match ended {
            None => return Ok(()),
            Some(true) => {}
            Some(false) => {
                // The build may have stopped for want of an Android part
                // (the platform or tools version the project names): fetch
                // what it asked for and try the step again.
                let output: Vec<String> = {
                    let shared = lock(shared);
                    let skip = seen.min(shared.lines.len());
                    shared.lines.iter().skip(skip).cloned().collect()
                };
                let wanted = crate::toolchain::missing_packages(&output);
                if let (false, Some(fetch), true) = (wanted.is_empty(), &env.fetch, fetched < 3) {
                    fetched += 1;
                    lock(shared).state =
                        RunState::Working("Fetching Android parts the project asks for".into());
                    say(shared, format!("> fetch {}", wanted.join(", ")));
                    fetch(&wanted)?;
                    continue;
                }
                // A dev server that ends by itself is a failure too. Failures
                // with a known way out say it.
                return Err(match failure_hint(&output) {
                    Some(hint) => format!("{} failed. {hint}", step.what),
                    None => format!("{} failed. See the output.", step.what),
                });
            }
        }
        if step.stays {
            return Err(format!("{} ended by itself. See the output.", step.what));
        }
        index += 1;
    }
    // The app is on the phone; its server keeps running until the run is
    // stopped (dropping it ends it and what it started).
    if !servers.is_empty() {
        lock(shared).state = RunState::Ready;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            if let Some(what) = ended_server(&mut servers) {
                return Err(format!("{what} ended by itself. See the output."));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    // Built and installed: open it.
    if project.kind == ProjectKind::NativeAndroid
        && let (Some(id), Some(adb)) = (&project.app_id, &env.adb)
    {
        say(shared, format!("> open {id}"));
        adb.launch(id)?;
    }
    Ok(())
}

/// The server that has ended by itself, if one has.
fn ended_server(servers: &mut [(Guarded, &'static str)]) -> Option<&'static str> {
    for (server, what) in servers {
        if !matches!(server.child.try_wait(), Ok(None)) {
            return Some(what);
        }
    }
    None
}

/// What to do about a failure whose cause is a known one.
pub(crate) fn failure_hint(output: &[String]) -> Option<&'static str> {
    let said = |needle: &str| output.iter().any(|line| line.contains(needle));
    if said("longer than 260 characters") || said("Filename too long") {
        Some(
            "Windows allows file paths of at most 260 characters, and this project sits in a folder too deep for the files the build makes: move the project to a shorter path and run again.",
        )
    } else if said("requires NodeJS >=") || said("Unsupported engine") && said("node") {
        Some(
            "The project's tools need a newer Node.js than the one installed. See the output for the version.",
        )
    } else if said("INSTALL_FAILED_USER_RESTRICTED") || said("INSTALL_CANCELED_BY_USER") {
        Some(
            "The phone refused the install: allow Install via USB in its developer options and accept the question on its screen.",
        )
    } else if said("INSTALL_FAILED_INSUFFICIENT_STORAGE") {
        Some("The phone has no room left for the app.")
    } else if said("Unsupported class file major version") || said("requires Java") {
        Some("The project needs a different Java version than the one installed. See the output.")
    } else {
        None
    }
}

/// Reacts to a line of a step's output: the app is up, or a web address
/// to open on the device appeared.
fn on_line(project: &Project, env: &RunEnv, shared: &Arc<Mutex<Shared>>, line: &str, stays: bool) {
    if !stays {
        return;
    }
    if project.is_ready(line) {
        lock(shared).state = RunState::Ready;
    }
    if project.kind == ProjectKind::Web
        && lock(shared).url.is_none()
        && let Some((url, port)) = local_url(line)
    {
        lock(shared).url = Some(url.clone());
        let opened = match (&env.show, &env.adb) {
            // A browser page on this PC reaches the address as it is.
            (Some(show), _) => show(&url),
            // The phone's own localhost:port is made to reach this PC's.
            (None, Some(adb)) => {
                let forward = format!("tcp:{port}");
                adb.run(&["reverse", &forward, &forward], Duration::from_secs(20))
                    .and_then(|_| adb.open_link(&url))
                    .map(|_| ())
            }
            (None, None) => Err("there is no device to show it on".into()),
        };
        let mut shared = lock(shared);
        match opened {
            Ok(_) => shared.state = RunState::Ready,
            Err(why) => shared.lines.push_back(format!("Could not open {url} on the phone: {why}")),
        }
    }
}

fn spawn(project: &Project, env: &RunEnv, step: &Step) -> std::io::Result<Guarded> {
    // Through the shell, so `npm`, `npx` and `gradlew` (scripts on
    // Windows) are found the way a terminal finds them.
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.arg("/C").arg(&step.program);
        command
    } else {
        Command::new(&step.program)
    };
    let mut path = env.tools.clone();
    if let Some(sdk) = &env.sdk_root {
        path.push(sdk.join("platform-tools"));
        command.env("ANDROID_HOME", sdk).env("ANDROID_SDK_ROOT", sdk);
    }
    if let Some(adb) = &env.adb {
        command.env("ANDROID_SERIAL", &adb.serial);
    }
    if let Some(java) = &env.java_home {
        path.push(java.join("bin"));
        command.env("JAVA_HOME", java);
    }
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    command
        .args(&step.args)
        .current_dir(project.dir.join(step.dir))
        .env("PATH", std::env::join_paths(path).unwrap_or_default())
        // Dev servers must not open the PC's browser. (Not `CI`: Expo
        // and others turn reload-on-save off when it is set. Nothing can
        // wait for a key anyway, as there is no input to read.)
        .env("BROWSER", "none")
        .env_remove("CI")
        .env("FORCE_COLOR", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Guarded::spawn(&mut command)
}
