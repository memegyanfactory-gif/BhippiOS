//! Other apps for project chats and the Orchestrator, while Settings ›
//! Computer use › "Let agents launch apps" is on (the default):
//! `apps_list`, `app_launch` and `app_run_headless`. A headless run goes
//! ahead in a chat whose permission mode runs commands freely (Bypass);
//! otherwise the user is asked on an approval card first. Recipes and the
//! runner are in `bhippi_computer::apps` (Blender always on the CPU).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use bhippi_computer::apps::{
    self, AppEntry, HeadlessRequest, RunOutcome, RunSpec, prepare, recipe_named, refuse_gpu,
    resolve,
};
use serde_json::{Value, json};

use crate::approvals::{ASK_TIMEOUT, Approvals};
use crate::rpc::{Caller, ToolOutput, ToolSet, tool_def};

/// Default and longest wait for a headless run.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(3600);

/// What the tools need from the system.
pub trait AppsOps: Send + Sync {
    /// "Let agents launch apps" (read per call).
    fn enabled(&self) -> bool;
    fn list(&self) -> Vec<AppEntry>;
    /// Starts an app normally; its process id.
    fn launch(&self, app: &AppEntry, args: &[String]) -> Result<u32, String>;
    fn run(&self, spec: &RunSpec) -> Result<RunOutcome, String>;
    /// Where runs keep their output.
    fn runs_dir(&self) -> PathBuf;
    /// The chat's permission mode runs commands without asking.
    fn runs_freely(&self, chat_id: &str) -> bool;
    /// "Prefer Blender when installed" (read per call).
    fn prefers_blender(&self) -> bool {
        false
    }
}

/// [`AppsOps`] on this PC: installed apps (cached for two minutes).
pub struct SystemApps {
    enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    runs_freely: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    prefer_blender: Arc<dyn Fn() -> bool + Send + Sync>,
    runs_dir: PathBuf,
    cache: Mutex<Option<(Instant, Vec<AppEntry>)>>,
}

impl SystemApps {
    pub fn new(
        enabled: Arc<dyn Fn() -> bool + Send + Sync>,
        runs_freely: Arc<dyn Fn(&str) -> bool + Send + Sync>,
        runs_dir: PathBuf,
    ) -> Self {
        Self {
            enabled,
            runs_freely,
            prefer_blender: Arc::new(|| false),
            runs_dir,
            cache: Mutex::new(None),
        }
    }

    /// Reads the setting "Prefer Blender when installed".
    pub fn prefer_blender(mut self, on: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.prefer_blender = on;
        self
    }
}

impl AppsOps for SystemApps {
    fn enabled(&self) -> bool {
        (self.enabled)()
    }

    fn list(&self) -> Vec<AppEntry> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, apps)) = cache.as_ref()
            && at.elapsed() < Duration::from_secs(120)
        {
            return apps.clone();
        }
        let apps = bhippi_computer::installed_apps();
        *cache = Some((Instant::now(), apps.clone()));
        apps
    }

    fn launch(&self, app: &AppEntry, args: &[String]) -> Result<u32, String> {
        if bhippi_protocol::hands_tied() {
            return Err("this is a test run".into());
        }
        let mut command = std::process::Command::new(&app.exe);
        command
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(dir) = app.exe.parent() {
            command.current_dir(dir);
        }
        command.spawn().map(|child| child.id()).map_err(|e| format!("could not start: {e}"))
    }

    fn run(&self, spec: &RunSpec) -> Result<RunOutcome, String> {
        apps::run(spec)
    }

    fn runs_dir(&self) -> PathBuf {
        self.runs_dir.clone()
    }

    fn runs_freely(&self, chat_id: &str) -> bool {
        (self.runs_freely)(chat_id)
    }

    fn prefers_blender(&self) -> bool {
        (self.prefer_blender)()
    }
}

const NAMES: [&str; 3] = ["apps_list", "app_launch", "app_run_headless"];

/// The app tools.
#[derive(Clone)]
pub struct AppTools {
    ops: Arc<dyn AppsOps>,
    approvals: Option<Arc<Approvals>>,
}

fn strings(args: &Value, key: &str) -> Result<Vec<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| match v {
                Value::String(s) => Ok(s.clone()),
                Value::Number(n) => Ok(n.to_string()),
                _ => Err(format!("`{key}` must be a list of strings.")),
            })
            .collect(),
        Some(_) => Err(format!("`{key}` must be a list of strings.")),
    }
}

fn text(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// A command line as a person would type it.
pub fn command_line(exe: &Path, args: &[String]) -> String {
    let quote = |s: &str| {
        if s.is_empty() || s.contains([' ', '\t', '"']) {
            format!("\"{}\"", s.replace('"', "\\\""))
        } else {
            s.to_string()
        }
    };
    let name = exe.file_name().and_then(|f| f.to_str()).unwrap_or("app");
    std::iter::once(quote(name)).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ")
}

/// Blender in the background must go through `app_run_headless` (CPU only).
fn background_blender(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-b" | "--background" | "-f" | "--render-frame" | "-a" | "--render-anim"
        )
    })
}

/// The rest of `app_run_headless`'s arguments, said once in `apps_list`'s
/// answer instead of in every request's schema.
const HEADLESS_EXTRAS: &str = "app_run_headless also takes: file (input), script (path), out_dir (outputs \
listed after), cwd, timeout_s (default 600, max 3600). app_launch takes file.\n";

/// The chat's standing guidance while the app tools are on.
pub const GUIDANCE: &str = "You can find, start and run this PC's other apps with Bhippi's \
apps_list, app_launch and app_run_headless (headless runs may ask the user; Blender renders on \
the CPU only. For shots of a video it is yours to choose; games and other 3D work use Bhippi's \
own engine unless the user names it).";

impl AppTools {
    pub fn new(ops: Arc<dyn AppsOps>, approvals: Option<Arc<Approvals>>) -> Self {
        Self { ops, approvals }
    }

    /// The tools are offered now ("Let agents launch apps").
    pub fn attached(&self) -> bool {
        self.ops.enabled()
    }

    fn definitions() -> Vec<Value> {
        // Kept short: every request pays for these (`cwd` is accepted too).
        let list = json!({ "type": "array", "items": { "type": "string" } });
        let s = json!({ "type": "string" });
        vec![
            tool_def("apps_list", "Installed apps.", json!({ "query": s }), &[]),
            tool_def("app_launch", "Start an app.", json!({ "app": s, "args": list }), &["app"]),
            tool_def(
                "app_run_headless",
                "Run an app headless and wait.",
                json!({
                    "app": s, "args": list,
                }),
                &["app"],
            ),
        ]
    }

    fn find(&self, args: &Value) -> Result<AppEntry, String> {
        let query = text(args, "app").ok_or("Give `app`: a name, recipe id or exe path.")?;
        let apps = self.ops.list();
        resolve(&query, &apps).ok_or_else(|| {
            let hint = recipe_named(&query)
                .map(|r| format!(" {} does not seem to be installed.", r.name))
                .unwrap_or_default();
            format!("No installed app matches \"{query}\".{hint} Try apps_list.")
        })
    }

    fn list_apps(&self, args: &Value) -> String {
        let query = text(args, "query").map(|q| q.to_lowercase());
        let apps: Vec<AppEntry> = self
            .ops
            .list()
            .into_iter()
            .filter(|a| {
                query.as_deref().is_none_or(|q| {
                    a.name.to_lowercase().contains(q)
                        || a.exe.to_string_lossy().to_lowercase().contains(q)
                        || a.recipe.is_some_and(|r| r.contains(q))
                })
            })
            .collect();
        if apps.is_empty() {
            return "No installed apps match.".into();
        }
        let mut out = String::new();
        for app in apps.iter().take(80) {
            match app.recipe {
                Some(r) => {
                    out.push_str(&format!("{} | {} | headless: {r}\n", app.name, app.exe.display()))
                }
                None => out.push_str(&format!("{} | {}\n", app.name, app.exe.display())),
            }
        }
        if apps.len() > 80 {
            out.push_str(&format!("…and {} more; pass `query`.\n", apps.len() - 80));
        }
        let mut hows: Vec<&str> = apps.iter().filter_map(|a| a.recipe).collect();
        hows.sort_unstable();
        hows.dedup();
        for id in hows {
            if let Some(recipe) = recipe_named(id) {
                out.push_str(&format!("{id}: {}\n", recipe.how));
            }
        }
        out.push_str(HEADLESS_EXTRAS);
        out.trim_end().to_string()
    }

    fn launch(&self, args: &Value) -> Result<String, String> {
        let app = self.find(args)?;
        let mut extra = strings(args, "args")?;
        extra.extend(text(args, "file"));
        if let Some(recipe) = app.recipe {
            refuse_gpu(recipe, &extra)?;
            if recipe == "blender" && background_blender(&extra) {
                return Err("Blender renders and background runs go through app_run_headless \
                            (they run on the CPU there)."
                    .into());
            }
        }
        let pid = self.ops.launch(&app, &extra)?;
        Ok(format!("Started {} (pid {pid}).", app.name))
    }

    /// Whether agents may choose Blender themselves.
    pub fn prefers_blender(&self) -> bool {
        self.ops.enabled() && self.ops.prefers_blender()
    }

    /// One Blender request always needs its own approval, even in bypass
    /// mode, unless the user prefers Blender: then it is a run like others.
    pub fn run_blender(
        &self,
        caller: &Caller,
        script: &Path,
        folder: &Path,
    ) -> Result<String, String> {
        if !self.ops.enabled() {
            return Err("App launching is off.".into());
        }
        self.headless(
            caller,
            &json!({"app":"blender","script":script,"cwd":folder,"out_dir":folder}),
            true,
        )
    }

    fn run_headless(&self, caller: &Caller, args: &Value) -> Result<String, String> {
        self.headless(caller, args, false)
    }

    fn headless(
        &self,
        caller: &Caller,
        args: &Value,
        explicit_blender: bool,
    ) -> Result<String, String> {
        let chat = caller.chat_id.as_deref().filter(|c| !c.is_empty()).ok_or(
            "app_run_headless needs a chat (Bhippi asks its user before running anything).",
        )?;
        let app = self.find(args)?;
        let recipe = app.recipe.and_then(recipe_named);
        let request = HeadlessRequest {
            args: strings(args, "args")?,
            file: text(args, "file"),
            script: text(args, "script"),
        };
        let dir = |key: &str| -> Result<Option<PathBuf>, String> {
            match text(args, key) {
                None => Ok(None),
                Some(p) => {
                    let path = PathBuf::from(&p);
                    if !path.is_absolute() {
                        return Err(format!("`{key}` must be an absolute path."));
                    }
                    Ok(Some(path))
                }
            }
        };
        let cwd = dir("cwd")?;
        let out_dir = dir("out_dir")?;
        if let Some(cwd) = &cwd
            && !cwd.is_dir()
        {
            return Err(format!("There is no folder {}.", cwd.display()));
        }
        let timeout = args
            .get("timeout_s")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
            .clamp(Duration::from_secs(1), MAX_TIMEOUT);
        let run_dir = self
            .ops
            .runs_dir()
            .join(apps::run_folder_name(recipe.map_or(&app.name, |r| r.id), SystemTime::now()));
        let prepared = prepare(recipe, &request, &run_dir)?;
        let shown = command_line(&app.exe, &prepared.args);
        if explicit_blender && app.recipe != Some("blender") {
            return Err("Blender is not installed.".into());
        }
        // Asked for with a card of its own.
        let own_card = explicit_blender && !self.ops.prefers_blender();
        if own_card || !self.ops.runs_freely(chat) {
            let Some(approvals) = &self.approvals else {
                return Err(
                    "Running apps needs the user's approval, and there is nobody to ask.".into()
                );
            };
            let title = if own_card {
                format!(
                    "{} requests Blender for this script. Allow only if you asked for Blender.",
                    caller.name
                )
            } else {
                format!("{} wants to run {} headless", caller.name, app.name)
            };
            // The bridge has a kind of its own, asked every time: an "always"
            // given to other headless runs never covers it (§10.5).
            let kind = if own_card { "blender" } else { "headless" };
            if !approvals.ask(chat, &caller.name, kind, &title, &shown, ASK_TIMEOUT) {
                return Err(format!(
                    "The user did not allow running {} (or did not answer). Do not retry; ask \
                     them in your reply.",
                    app.name
                ));
            }
        }
        std::fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
        if let Some(out) = &out_dir {
            std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
        }
        for (path, contents) in &prepared.files {
            std::fs::write(path, contents).map_err(|e| e.to_string())?;
        }
        let mut watch: Vec<PathBuf> = out_dir.iter().chain(cwd.iter()).cloned().collect();
        if let Some(parent) = request.file.as_deref().and_then(|f| Path::new(f).parent())
            && parent.is_absolute()
        {
            watch.push(parent.to_path_buf());
        }
        let spec = RunSpec {
            exe: app.exe.clone(),
            args: prepared.args,
            env: prepared.env,
            cwd,
            run_dir,
            timeout,
            watch,
        };
        let outcome = self.ops.run(&spec)?;
        if explicit_blender && (outcome.timed_out || outcome.exit_code != Some(0)) {
            return Err(report(&app.name, &shown, &outcome, timeout));
        }
        Ok(report(&app.name, &shown, &outcome, timeout))
    }
}

/// The reply for a finished run: short, with the full logs' paths.
pub fn report(name: &str, shown: &str, outcome: &RunOutcome, timeout: Duration) -> String {
    let secs = outcome.elapsed.as_secs_f32();
    let mut out = if outcome.timed_out {
        format!("{name} ran past the {} s timeout and was stopped.\n", timeout.as_secs())
    } else {
        match outcome.exit_code {
            Some(code) => format!("{name} exited with code {code} after {secs:.1} s.\n"),
            None => format!("{name} ended without an exit code after {secs:.1} s.\n"),
        }
    };
    let shown: String = if shown.chars().count() > 400 {
        format!("{}…", shown.chars().take(400).collect::<String>())
    } else {
        shown.to_string()
    };
    out.push_str(&format!("Command: {shown}\n"));
    if !outcome.new_files.is_empty() {
        out.push_str("Output files:\n");
        for file in &outcome.new_files {
            out.push_str(&format!("  {}\n", file.display()));
        }
    }
    out.push_str(&format!(
        "Full output: {} and {}\n",
        outcome.stdout.display(),
        outcome.stderr.display()
    ));
    if !outcome.stdout_tail.is_empty() {
        out.push_str(&format!("stdout (end):\n{}\n", outcome.stdout_tail));
    }
    if !outcome.stderr_tail.is_empty() {
        out.push_str(&format!("stderr (end):\n{}\n", outcome.stderr_tail));
    }
    out.trim_end().to_string()
}

impl ToolSet for AppTools {
    fn list(&self, caller: &Caller) -> Vec<Value> {
        if caller.chat_id.is_some() && self.ops.enabled() {
            Self::definitions()
        } else {
            Vec::new()
        }
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        if !NAMES.contains(&name) {
            return None;
        }
        if !self.ops.enabled() {
            return Some(ToolOutput::error(
                "The user turned app launching off (Settings › Computer use).",
            ));
        }
        let result = match name {
            "apps_list" => Ok(self.list_apps(args)),
            "app_launch" => self.launch(args),
            _ => self.run_headless(caller, args),
        };
        Some(result.map_or_else(ToolOutput::error, ToolOutput::text))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::approvals::ApprovalAnswer;

    struct Fake {
        on: AtomicBool,
        prefer: AtomicBool,
        free: AtomicBool,
        launched: Mutex<Vec<String>>,
        ran: Mutex<Vec<RunSpec>>,
        dir: PathBuf,
    }

    impl Fake {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                on: AtomicBool::new(true),
                prefer: AtomicBool::new(false),
                free: AtomicBool::new(false),
                launched: Mutex::default(),
                ran: Mutex::default(),
                dir: std::env::temp_dir().join(format!(
                    "bhippi-mcp-apps-{}-{:?}",
                    std::process::id(),
                    std::thread::current().id()
                )),
            })
        }
    }

    impl AppsOps for Fake {
        fn enabled(&self) -> bool {
            self.on.load(Ordering::SeqCst)
        }
        fn list(&self) -> Vec<AppEntry> {
            vec![
                AppEntry {
                    name: "Blender".into(),
                    exe: r"C:\Program Files\Blender Foundation\Blender 4.2\blender.exe".into(),
                    recipe: Some("blender"),
                },
                AppEntry {
                    name: "Notepad".into(),
                    exe: r"C:\Windows\notepad.exe".into(),
                    recipe: None,
                },
            ]
        }
        fn launch(&self, app: &AppEntry, args: &[String]) -> Result<u32, String> {
            self.launched.lock().unwrap().push(command_line(&app.exe, args));
            Ok(4242)
        }
        fn run(&self, spec: &RunSpec) -> Result<RunOutcome, String> {
            self.ran.lock().unwrap().push(spec.clone());
            Ok(RunOutcome {
                exit_code: Some(0),
                timed_out: false,
                elapsed: Duration::from_millis(12_400),
                stdout: spec.run_dir.join("stdout.txt"),
                stderr: spec.run_dir.join("stderr.txt"),
                stdout_tail: "Fra:1 Mem:120M | Sample 64/64\nSaved: 'C:\\out\\frame_0001.png'"
                    .into(),
                stderr_tail: String::new(),
                new_files: vec![r"C:\out\frame_0001.png".into()],
            })
        }
        fn runs_dir(&self) -> PathBuf {
            self.dir.clone()
        }
        fn runs_freely(&self, _: &str) -> bool {
            self.free.load(Ordering::SeqCst)
        }
        fn prefers_blender(&self) -> bool {
            self.prefer.load(Ordering::SeqCst)
        }
    }

    fn caller() -> Caller {
        Caller { chat_id: Some("c1".into()), name: "Saturn".into() }
    }

    #[test]
    fn listed_only_when_on_and_for_chats() {
        let fake = Fake::new();
        let tools = AppTools::new(fake.clone(), None);
        assert_eq!(tools.list(&caller()).len(), 3);
        assert!(tools.list(&Caller::anonymous()).is_empty());
        for def in AppTools::definitions() {
            assert!(def["description"].as_str().unwrap().len() < 260, "short: {def}");
        }
        let out = tools.call(&caller(), "apps_list", &json!({})).unwrap();
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(text.contains("Blender | C:\\Program Files") && text.contains("headless: blender"));
        assert!(text.contains("blender: file=.blend"));
        let filtered = tools.call(&caller(), "apps_list", &json!({ "query": "note" })).unwrap();
        assert!(!filtered.content[0]["text"].as_str().unwrap().contains("Blender"));
        fake.on.store(false, Ordering::SeqCst);
        assert!(tools.list(&caller()).is_empty());
        assert!(
            tools.call(&caller(), "app_launch", &json!({ "app": "notepad" })).unwrap().is_error
        );
        assert!(fake.launched.lock().unwrap().is_empty());
        assert!(tools.call(&caller(), "computer_click", &json!({})).is_none());
    }

    #[test]
    fn launching_and_blender_in_the_background() {
        let fake = Fake::new();
        let tools = AppTools::new(fake.clone(), None);
        let ok = tools
            .call(&caller(), "app_launch", &json!({ "app": "notepad", "file": r"C:\a b.txt" }))
            .unwrap();
        assert!(!ok.is_error, "{ok:?}");
        assert_eq!(*fake.launched.lock().unwrap(), [r#"notepad.exe "C:\a b.txt""#]);
        let bg = tools
            .call(
                &caller(),
                "app_launch",
                &json!({ "app": "blender", "args": ["-b", "x.blend", "-f", "1"] }),
            )
            .unwrap();
        assert!(bg.is_error);
        assert!(bg.content[0]["text"].as_str().unwrap().contains("app_run_headless"));
        let missing = tools.call(&caller(), "app_launch", &json!({ "app": "gimp" })).unwrap();
        assert!(missing.is_error);
    }

    /// C33 (G3.26): the Blender bridge asks the user each time, also in a
    /// chat that runs apps freely, and runs on the CPU only.
    #[test]
    fn the_blender_bridge_asks_every_time_and_stays_on_the_cpu() {
        let fake = Fake::new();
        fake.free.store(true, Ordering::SeqCst);
        let approvals = Arc::new(Approvals::new());
        let tools = Arc::new(AppTools::new(fake.clone(), Some(approvals.clone())));
        let folder = fake.dir.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("make.py");
        std::fs::write(&script, "import bpy\n").unwrap();
        let run = |answer: ApprovalAnswer| {
            let (t, s, f) = (tools.clone(), script.clone(), folder.clone());
            let call = std::thread::spawn(move || t.run_blender(&caller(), &s, &f));
            let asked = std::time::Instant::now();
            let card = loop {
                if let Some(card) = approvals.pending().first() {
                    break card.clone();
                }
                assert!(asked.elapsed() < Duration::from_secs(10), "the user was not asked");
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(card.kind, "blender");
            assert!(card.title.contains("Allow only if you asked for Blender"), "{}", card.title);
            assert!(card.detail.contains("make.py"), "{}", card.detail);
            approvals.answer(card.id, answer);
            call.join().unwrap()
        };
        assert!(run(ApprovalAnswer::Deny).is_err());
        assert!(fake.ran.lock().unwrap().is_empty());
        run(ApprovalAnswer::Always).unwrap();
        {
            let ran = fake.ran.lock().unwrap();
            assert!(ran[0].args.windows(3).any(|w| w == ["--", "--cycles-device", "CPU"]));
            assert!(ran[0].env.contains(&("CUDA_VISIBLE_DEVICES".into(), "-1".into())));
        }
        // A yes, even "always", is for one run: the next one asks again.
        run(ApprovalAnswer::Once).unwrap();
        assert_eq!(fake.ran.lock().unwrap().len(), 2);
        // The user prefers Blender: a chat that runs freely is not asked.
        fake.prefer.store(true, Ordering::SeqCst);
        tools.run_blender(&caller(), &script, &folder).unwrap();
        assert!(approvals.pending().is_empty());
        assert!(fake.ran.lock().unwrap()[2].args.contains(&"CPU".to_string()));
        // With app launching off nothing is asked or run.
        fake.on.store(false, Ordering::SeqCst);
        assert!(tools.run_blender(&caller(), &script, &folder).is_err());
        let _ = std::fs::remove_dir_all(&fake.dir);
    }

    #[test]
    fn headless_runs_ask_first_unless_the_chat_runs_freely() {
        let fake = Fake::new();
        let approvals = Arc::new(Approvals::new());
        let tools = Arc::new(AppTools::new(fake.clone(), Some(approvals.clone())));
        let args = json!({
            "app": "blender",
            "file": r"C:\scenes\cube.blend",
            "args": ["-o", r"C:\out\frame_####", "-f", "1"],
        });
        // Denied: nothing runs.
        let (t, a) = (tools.clone(), args.clone());
        let call = std::thread::spawn(move || t.call(&caller(), "app_run_headless", &a).unwrap());
        let card = loop {
            if let Some(card) = approvals.pending().first() {
                break card.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(card.title, "Saturn wants to run Blender headless");
        assert!(
            card.detail.starts_with("blender.exe -b C:\\scenes\\cube.blend"),
            "{}",
            card.detail
        );
        assert!(card.detail.contains("--cycles-device CPU"));
        approvals.answer(card.id, ApprovalAnswer::Deny);
        assert!(call.join().unwrap().is_error);
        assert!(fake.ran.lock().unwrap().is_empty());
        // Bypass: runs at once, CPU only, with its prelude written.
        fake.free.store(true, Ordering::SeqCst);
        let out = tools.call(&caller(), "app_run_headless", &args).unwrap();
        assert!(!out.is_error, "{out:?}");
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(text.starts_with("Blender exited with code 0 after 12.4 s."), "{text}");
        assert!(text.contains("frame_0001.png"));
        let ran = fake.ran.lock().unwrap();
        let spec = &ran[0];
        assert!(spec.args.windows(3).any(|w| w == ["--", "--cycles-device", "CPU"]));
        assert!(spec.env.contains(&("CUDA_VISIBLE_DEVICES".into(), "-1".into())));
        let prelude = spec.run_dir.join("bhippi_cpu_only.py");
        assert!(std::fs::read_to_string(&prelude).unwrap().contains("'CPU'"));
        assert_eq!(spec.timeout, DEFAULT_TIMEOUT);
        let _ = std::fs::remove_dir_all(&fake.dir);
    }

    #[test]
    fn gpu_and_bad_paths_are_refused_before_asking() {
        let fake = Fake::new();
        fake.free.store(true, Ordering::SeqCst);
        let tools = AppTools::new(fake.clone(), None);
        let gpu =
            json!({ "app": "blender", "args": ["-f", "1", "--", "--cycles-device", "OPTIX"] });
        assert!(tools.call(&caller(), "app_run_headless", &gpu).unwrap().is_error);
        let rel = json!({ "app": "blender", "cwd": "relative" });
        assert!(tools.call(&caller(), "app_run_headless", &rel).unwrap().is_error);
        assert!(fake.ran.lock().unwrap().is_empty());
        // Not free and nobody to ask: refused.
        fake.free.store(false, Ordering::SeqCst);
        let ok = json!({ "app": "blender", "args": ["--version"] });
        assert!(tools.call(&caller(), "app_run_headless", &ok).unwrap().is_error);
    }
}
