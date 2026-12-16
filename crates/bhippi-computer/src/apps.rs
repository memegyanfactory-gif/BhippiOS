//! Other apps for agents: the built-in recipes for tools with a headless
//! or command-line mode (Blender, ffmpeg, ImageMagick, LibreOffice,
//! Inkscape, 7-Zip, Python, Node), the command each headless run gets, and
//! the runner that waits for it with a timeout and keeps its output in
//! files. Finding what is installed is in `apps_win` (Windows).
//!
//! The user's hard rule: Blender never renders on the GPU (a weak power
//! supply). Every Blender run gets `--cycles-device CPU`, a prelude script
//! that sets Cycles to the CPU (and switches GPU-only engines to Cycles for
//! renders), and CUDA/HIP hidden from it; GPU flags are refused. ffmpeg's
//! hardware encoders and decoders are refused for the same reason.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// A tool with a known headless or command-line mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    /// What agents call it: `blender`, `ffmpeg`, …
    pub id: &'static str,
    pub name: &'static str,
    /// Other names that find it ("soffice", "imagemagick").
    pub aliases: &'static [&'static str],
    /// Its exe names, the best one for headless use first.
    pub exes: &'static [&'static str],
    /// Where it usually lives: environment variables in `%…%`, at most one
    /// `*` per path segment.
    pub places: &'static [&'static str],
    /// One line on how a headless run is put together.
    pub how: &'static str,
}

pub const RECIPES: [Recipe; 9] = [
    Recipe {
        id: "blender",
        name: "Blender",
        aliases: &[],
        exes: &["blender.exe"],
        places: &[
            r"%ProgramFiles%\Blender Foundation\Blender*\blender.exe",
            r"%LOCALAPPDATA%\Programs\Blender Foundation\Blender*\blender.exe",
            r"%ProgramFiles(x86)%\Steam\steamapps\common\Blender\blender.exe",
        ],
        how: "file=.blend, script=.py, args (-o, -f 1, -a; after -- for the script); CPU only",
    },
    Recipe {
        id: "ffmpeg",
        name: "FFmpeg",
        aliases: &[],
        exes: &["ffmpeg.exe"],
        places: &[
            r"%ProgramFiles%\ffmpeg\bin\ffmpeg.exe",
            r"C:\ffmpeg\bin\ffmpeg.exe",
            r"%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe",
        ],
        how: "file=input (-i), args as for ffmpeg; no GPU codecs",
    },
    Recipe {
        id: "ffprobe",
        name: "FFprobe",
        aliases: &[],
        exes: &["ffprobe.exe"],
        places: &[
            r"%ProgramFiles%\ffmpeg\bin\ffprobe.exe",
            r"C:\ffmpeg\bin\ffprobe.exe",
            r"%LOCALAPPDATA%\Microsoft\WinGet\Links\ffprobe.exe",
        ],
        how: "file=input, args as for ffprobe",
    },
    Recipe {
        id: "magick",
        name: "ImageMagick",
        aliases: &["imagemagick", "convert"],
        exes: &["magick.exe"],
        places: &[r"%ProgramFiles%\ImageMagick*\magick.exe"],
        how: "file=input, args (… out.png)",
    },
    Recipe {
        id: "libreoffice",
        name: "LibreOffice",
        aliases: &["soffice", "office"],
        exes: &["soffice.com", "soffice.exe"],
        places: &[
            r"%ProgramFiles%\LibreOffice\program\soffice.com",
            r"%ProgramFiles%\LibreOffice\program\soffice.exe",
        ],
        how: "args (--convert-to pdf --outdir DIR), file last; runs --headless",
    },
    Recipe {
        id: "inkscape",
        name: "Inkscape",
        aliases: &[],
        exes: &["inkscape.com", "inkscape.exe"],
        places: &[
            r"%ProgramFiles%\Inkscape\bin\inkscape.com",
            r"%ProgramFiles%\Inkscape\bin\inkscape.exe",
        ],
        how: "file=input, args (--export-type=png --export-filename=OUT)",
    },
    Recipe {
        id: "7zip",
        name: "7-Zip",
        aliases: &["7z", "7-zip"],
        exes: &["7z.exe"],
        places: &[r"%ProgramFiles%\7-Zip\7z.exe", r"%ProgramFiles(x86)%\7-Zip\7z.exe"],
        how: "args (a out.7z DIR | x in.zip -oDIR)",
    },
    Recipe {
        id: "python",
        name: "Python",
        aliases: &["py", "python3"],
        exes: &["python.exe", "py.exe"],
        places: &[
            r"%LOCALAPPDATA%\Programs\Python\Python3*\python.exe",
            r"%ProgramFiles%\Python3*\python.exe",
        ],
        how: "script=.py, args",
    },
    Recipe {
        id: "node",
        name: "Node.js",
        aliases: &["nodejs"],
        exes: &["node.exe"],
        places: &[r"%ProgramFiles%\nodejs\node.exe"],
        how: "script=.js, args",
    },
];

/// The recipe an agent means by `query` (its id, name or another name).
pub fn recipe_named(query: &str) -> Option<&'static Recipe> {
    let q = query.trim().to_lowercase();
    let q = q.strip_suffix(".exe").unwrap_or(&q);
    RECIPES.iter().find(|r| r.id == q || r.name.eq_ignore_ascii_case(q) || r.aliases.contains(&q))
}

/// The recipe for an exe (by its file name).
pub fn recipe_for_exe(exe: &Path) -> Option<&'static Recipe> {
    let file = exe.file_name()?.to_str()?.to_lowercase();
    RECIPES.iter().find(|r| r.exes.contains(&file.as_str()))
}

/// An installed app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    pub exe: PathBuf,
    /// The recipe id when it has a known headless mode.
    pub recipe: Option<&'static str>,
}

/// Finds the app an agent means: a recipe id or name, an exe name, part
/// of an app's name, or a full path to an exe that exists.
pub fn resolve(query: &str, apps: &[AppEntry]) -> Option<AppEntry> {
    let q = query.trim().trim_matches('"');
    if q.is_empty() {
        return None;
    }
    let path = Path::new(q);
    if path.is_absolute() && path.is_file() {
        let recipe = recipe_for_exe(path).map(|r| r.id);
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or(q).to_string();
        return Some(AppEntry { name, exe: path.to_path_buf(), recipe });
    }
    let lower = q.to_lowercase();
    let exe_name = if lower.ends_with(".exe") || lower.ends_with(".com") {
        lower.clone()
    } else {
        format!("{lower}.exe")
    };
    if let Some(recipe) = recipe_named(&lower)
        && let Some(found) = apps.iter().find(|a| a.recipe == Some(recipe.id))
    {
        return Some(found.clone());
    }
    let file_is = |a: &AppEntry| {
        a.exe
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(|f| f.eq_ignore_ascii_case(&exe_name))
    };
    apps.iter()
        .find(|a| a.name.eq_ignore_ascii_case(q))
        .or_else(|| apps.iter().find(|a| file_is(a)))
        .or_else(|| apps.iter().find(|a| a.name.to_lowercase().contains(&lower)))
        .cloned()
}

/// `%NAME%` replaced from `lookup`; `None` when a variable is not set.
pub fn expand_env(pattern: &str, lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('%')?;
        out.push_str(&lookup(&after[..end])?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Paths matching `pattern` (one `*` per segment), newest version first
/// (names sorted descending, so "Blender 4.2" before "Blender 3.6").
pub fn glob(pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::new()];
    for (i, part) in pattern.split(['\\', '/']).enumerate() {
        if part.is_empty() {
            continue;
        }
        let mut next = Vec::new();
        for base in &found {
            if i == 0 || !part.contains('*') {
                let joined =
                    if i == 0 { PathBuf::from(format!("{part}\\")) } else { base.join(part) };
                next.push(joined);
                continue;
            }
            let (head, tail) = part.split_once('*').unwrap_or((part, ""));
            let (head, tail) = (head.to_lowercase(), tail.to_lowercase());
            let mut names: Vec<PathBuf> = std::fs::read_dir(base)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_lowercase();
                    name.starts_with(&head) && name.ends_with(&tail)
                })
                .map(|e| e.path())
                .collect();
            names.sort();
            names.reverse();
            next.extend(names);
        }
        found = next;
    }
    found.into_iter().filter(|p| p.is_file()).collect()
}

/// What a headless run was asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadlessRequest {
    pub args: Vec<String>,
    /// The file to work on (a .blend, an input video, a document…).
    pub file: Option<String>,
    /// A script to run (Blender's Python, a .py or .js).
    pub script: Option<String>,
}

/// A headless run ready to start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prepared {
    pub args: Vec<String>,
    /// Files to write first (Blender's CPU prelude).
    pub files: Vec<(PathBuf, String)>,
    /// Environment for the process.
    pub env: Vec<(String, String)>,
}

/// The prelude every Blender run gets before anything else runs.
pub fn blender_prelude(render: bool) -> String {
    format!(
        r#"# Written by Bhippi: renders run on the CPU only (the user's rule; the GPU stays idle).
import bpy
from bpy.app.handlers import persistent

SWITCH_ENGINE = {switch}

@persistent
def _bhippi_cpu_only(*_args):
    try:
        bpy.context.preferences.addons['cycles'].preferences.compute_device_type = 'NONE'
    except Exception:
        pass
    for scene in bpy.data.scenes:
        try:
            if SWITCH_ENGINE and scene.render.engine != 'CYCLES':
                print("Bhippi: switching", scene.name, "from", scene.render.engine, "to Cycles on the CPU")
                scene.render.engine = 'CYCLES'
            scene.cycles.device = 'CPU'
        except Exception:
            pass
        try:
            scene.render.compositor_device = 'CPU'
        except Exception:
            pass

@persistent
def _bhippi_cpu_render(*_args):
    global SWITCH_ENGINE
    SWITCH_ENGINE = True
    _bhippi_cpu_only()

_bhippi_cpu_only()
for _handlers, _fn in (
    (bpy.app.handlers.load_post, _bhippi_cpu_only),
    (bpy.app.handlers.render_init, _bhippi_cpu_render),
    (bpy.app.handlers.render_pre, _bhippi_cpu_render),
):
    if _fn not in _handlers:
        _handlers.append(_fn)
"#,
        switch = if render { "True" } else { "False" }
    )
}

const FFMPEG_GPU: [&str; 13] = [
    "nvenc",
    "cuvid",
    "cuda",
    "qsv",
    "amf",
    "vaapi",
    "videotoolbox",
    "d3d11va",
    "d3d12va",
    "dxva2",
    "vulkan",
    "opencl",
    "-hwaccel",
];

fn flag_value<'a>(args: &'a [String], flags: &[&str]) -> Vec<&'a str> {
    let mut values = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        for flag in flags {
            if arg == flag {
                if let Some(v) = args.get(i + 1) {
                    values.push(v.as_str());
                }
            } else if let Some(v) = arg.strip_prefix(&format!("{flag}=")) {
                values.push(v);
            }
        }
    }
    values
}

/// Refuses GPU work (the user's rule: GPU under 200 W, renders on the CPU).
pub fn refuse_gpu(recipe: &str, args: &[String]) -> Result<(), String> {
    match recipe {
        "blender" => {
            for engine in flag_value(args, &["-E", "--engine"]) {
                let upper = engine.to_uppercase();
                if upper.contains("EEVEE") || upper.contains("WORKBENCH") {
                    return Err(format!(
                        "{engine} renders on the GPU, which is not allowed on this PC. Use \
                         -E CYCLES (it runs on the CPU)."
                    ));
                }
            }
            for device in flag_value(args, &["--cycles-device"]) {
                if !device.eq_ignore_ascii_case("CPU") {
                    return Err(format!(
                        "--cycles-device {device} is not allowed: Blender renders on the CPU \
                         only on this PC (Bhippi adds --cycles-device CPU itself)."
                    ));
                }
            }
            Ok(())
        }
        "ffmpeg" => {
            let hit = args.iter().find(|a| {
                let lower = a.to_lowercase();
                FFMPEG_GPU.iter().any(|g| lower.contains(g))
            });
            match hit {
                Some(arg) => Err(format!(
                    "\"{arg}\" uses the GPU, which is not allowed on this PC; use a CPU codec \
                     (libx264, libx265, libvpx-vp9, libaom-av1…)."
                )),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// Blender's informational runs (`--version`, `--help`) need nothing else.
fn blender_info_only(req: &HeadlessRequest) -> bool {
    req.file.is_none()
        && req.script.is_none()
        && !req.args.is_empty()
        && req.args.iter().all(|a| matches!(a.as_str(), "--version" | "-v" | "--help" | "-h"))
}

/// `file:///C:/x/y` for LibreOffice's `-env:UserInstallation`.
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.trim_start_matches("//?/");
    format!("file:///{}", text.trim_start_matches('/').replace(' ', "%20"))
}

/// The arguments for a headless run of `recipe` (or of any app when
/// `None`: `args`, then `file`). `run_dir` is the run's own folder.
pub fn prepare(
    recipe: Option<&Recipe>,
    req: &HeadlessRequest,
    run_dir: &Path,
) -> Result<Prepared, String> {
    let mut out = Prepared::default();
    let file = req.file.clone();
    let script = req.script.clone();
    let args = req.args.clone();
    let Some(recipe) = recipe else {
        out.args = args;
        out.args.extend(script);
        out.args.extend(file);
        return Ok(out);
    };
    refuse_gpu(recipe.id, &args)?;
    match recipe.id {
        "blender" => {
            if blender_info_only(req) {
                out.args = args;
                return Ok(out);
            }
            let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
            let (before, after) = args.split_at(split);
            let after = after.get(1..).unwrap_or_default();
            let render = before.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "-f" | "--render-frame" | "-a" | "--render-anim" | "-s" | "-e" | "-j"
                )
            });
            let prelude = run_dir.join("bhippi_cpu_only.py");
            out.files.push((prelude.clone(), blender_prelude(render)));
            out.args.push("-b".into());
            out.args.extend(file);
            out.args.extend(["-noaudio", "--python-exit-code", "1", "-P"].map(String::from));
            out.args.push(prelude.to_string_lossy().into_owned());
            if let Some(script) = script {
                out.args.push("-P".into());
                out.args.push(script);
            }
            let mut skip = false;
            for arg in before {
                if skip {
                    skip = false;
                    continue;
                }
                match arg.as_str() {
                    "-b" | "--background" => {}
                    "--cycles-device" => skip = true,
                    _ => out.args.push(arg.clone()),
                }
            }
            out.args.push("--".into());
            out.args.push("--cycles-device".into());
            out.args.push("CPU".into());
            let mut skip = false;
            for arg in after {
                if skip {
                    skip = false;
                } else if arg == "--cycles-device" {
                    skip = true;
                } else if !arg.starts_with("--cycles-device=") {
                    out.args.push(arg.clone());
                }
            }
            // The GPU stays invisible to it as well.
            out.env.push(("CUDA_VISIBLE_DEVICES".into(), "-1".into()));
            out.env.push(("HIP_VISIBLE_DEVICES".into(), "-1".into()));
        }
        "ffmpeg" => {
            out.args.extend(["-hide_banner", "-nostdin"].map(String::from));
            if let Some(file) = file {
                out.args.push("-i".into());
                out.args.push(file);
            }
            out.args.extend(args);
        }
        "libreoffice" => {
            let profile = run_dir.join("lo-profile");
            out.args.extend(
                ["--headless", "--norestore", "--nologo", "--nolockcheck", "--nodefault"]
                    .map(String::from),
            );
            // Its own profile, so a LibreOffice the user has open does not swallow the run.
            out.args.push(format!("-env:UserInstallation={}", file_url(&profile)));
            out.args.extend(args);
            out.args.extend(file);
        }
        "7zip" => {
            out.args.extend(args);
            out.args.extend(file);
        }
        "python" => {
            out.args.push("-u".into());
            out.args.extend(script);
            out.args.extend(args);
            out.args.extend(file);
        }
        "node" => {
            out.args.extend(script);
            out.args.extend(args);
            out.args.extend(file);
        }
        // ffprobe, magick, inkscape: the input first.
        _ => {
            out.args.extend(file);
            out.args.extend(args);
        }
    }
    Ok(out)
}

/// The last `max_lines` lines of `text`, at most `max_chars` characters.
pub fn tail(text: &str, max_lines: usize, max_chars: usize) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let from = lines.len().saturating_sub(max_lines);
    let joined = lines[from..].join("\n");
    let count = joined.chars().count();
    if count <= max_chars {
        joined
    } else {
        let skipped: String = joined.chars().skip(count - max_chars).collect();
        format!("…{skipped}")
    }
}

/// One process for a headless run.
#[derive(Debug, Clone)]
pub struct RunSpec {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Working folder; the run's own folder when `None`.
    pub cwd: Option<PathBuf>,
    /// The run's own folder (output logs, prelude).
    pub run_dir: PathBuf,
    pub timeout: Duration,
    /// Folders to look in for files the run made.
    pub watch: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub elapsed: Duration,
    pub stdout: PathBuf,
    pub stderr: PathBuf,
    pub stdout_tail: String,
    pub stderr_tail: String,
    /// Files made or changed in the watched folders while it ran.
    pub new_files: Vec<PathBuf>,
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn no_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn read_tail(path: &Path) -> String {
    let Ok(mut file) = std::fs::File::open(path) else { return String::new() };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    tail(&String::from_utf8_lossy(&bytes), 30, 2500)
}

fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = no_window(Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    let _ = pid;
}

fn new_files(dirs: &[PathBuf], since: SystemTime, skip: &Path) -> Vec<PathBuf> {
    fn walk(
        dir: &Path,
        depth: u32,
        since: SystemTime,
        skip: &Path,
        out: &mut Vec<(SystemTime, PathBuf)>,
    ) {
        if dir.starts_with(skip) {
            return;
        }
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if depth > 0 {
                    walk(&path, depth - 1, since, skip, out);
                }
            } else if let Ok(modified) = meta.modified()
                && modified >= since
            {
                out.push((modified, path));
            }
        }
    }
    let mut found = Vec::new();
    for dir in dirs {
        walk(dir, 2, since, skip, &mut found);
    }
    found.sort();
    found.dedup_by(|a, b| a.1 == b.1);
    found.into_iter().rev().take(20).map(|(_, p)| p).collect()
}

/// Runs a headless process to the end or the timeout (then its whole
/// process tree is ended), inside the load limit (CPU, memory, and other
/// programs first; what it started ends with it). Output goes straight to `stdout.txt` and
/// `stderr.txt` in the run folder, so long output costs nothing; no window
/// opens and nothing can wait on input.
pub fn run(spec: &RunSpec) -> Result<RunOutcome, String> {
    std::fs::create_dir_all(&spec.run_dir)
        .map_err(|e| format!("could not make {}: {e}", spec.run_dir.display()))?;
    let stdout = spec.run_dir.join("stdout.txt");
    let stderr = spec.run_dir.join("stderr.txt");
    let out = std::fs::File::create(&stdout).map_err(|e| e.to_string())?;
    let err = std::fs::File::create(&stderr).map_err(|e| e.to_string())?;
    // A second earlier than now: file times are coarse on some disks.
    let since = SystemTime::now() - Duration::from_secs(1);
    let started = Instant::now();
    let mut command = Command::new(&spec.exe);
    command
        .args(&spec.args)
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .current_dir(spec.cwd.as_deref().unwrap_or(&spec.run_dir))
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));
    let mut child = no_window(&mut command)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", spec.exe.display()))?;
    let limits = bhippi_governor::Limits::new(bhippi_governor::limit_now());
    let _held = bhippi_governor::Job::hold(child.id(), limits.memory(), Some(limits.cpu_rate()));
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= spec.timeout => {
                timed_out = true;
                kill_tree(child.id());
                let _ = child.kill();
                break child.wait().ok();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let elapsed = started.elapsed();
    Ok(RunOutcome {
        exit_code: status.and_then(|s| s.code()),
        timed_out,
        elapsed,
        stdout_tail: read_tail(&stdout),
        stderr_tail: read_tail(&stderr),
        new_files: new_files(&spec.watch, since, &spec.run_dir),
        stdout,
        stderr,
    })
}

/// A folder name for a run: `20261129-143005-blender`.
pub fn run_folder_name(app: &str, now: SystemTime) -> String {
    let secs = now.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let slug: String = app
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .take(24)
        .collect();
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}-{slug}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn recipes_are_found_by_any_name() {
        assert_eq!(recipe_named("Blender").map(|r| r.id), Some("blender"));
        assert_eq!(recipe_named("soffice").map(|r| r.id), Some("libreoffice"));
        assert_eq!(recipe_named("7z.exe").map(|r| r.id), Some("7zip"));
        assert_eq!(recipe_named("ImageMagick").map(|r| r.id), Some("magick"));
        assert_eq!(recipe_named("notepad"), None);
        assert_eq!(
            recipe_for_exe(Path::new(r"C:\Program Files\Inkscape\bin\inkscape.com")).map(|r| r.id),
            Some("inkscape")
        );
    }

    #[test]
    fn blender_always_renders_on_the_cpu() {
        let dir = Path::new(r"C:\runs\r1");
        let req = HeadlessRequest {
            args: s(&["-o", "//out/frame_####", "-f", "1", "--", "--size", "512"]),
            file: Some(r"C:\scenes\cube.blend".into()),
            script: Some(r"C:\scripts\setup.py".into()),
        };
        let prepared = prepare(recipe_named("blender"), &req, dir).unwrap();
        let prelude = dir.join("bhippi_cpu_only.py").to_string_lossy().into_owned();
        assert_eq!(
            prepared.args,
            s(&[
                "-b",
                r"C:\scenes\cube.blend",
                "-noaudio",
                "--python-exit-code",
                "1",
                "-P",
                &prelude,
                "-P",
                r"C:\scripts\setup.py",
                "-o",
                "//out/frame_####",
                "-f",
                "1",
                "--",
                "--cycles-device",
                "CPU",
                "--size",
                "512",
            ])
        );
        let (path, text) = &prepared.files[0];
        assert!(path.ends_with("bhippi_cpu_only.py"));
        assert!(text.contains("compute_device_type = 'NONE'"));
        assert!(text.contains("scene.cycles.device = 'CPU'"));
        assert!(text.contains("SWITCH_ENGINE = True"), "a render switches GPU engines");
        assert!(prepared.env.contains(&("CUDA_VISIBLE_DEVICES".into(), "-1".into())));
        // No render: the prelude still sets the CPU, without touching the engine.
        let req = HeadlessRequest { args: vec![], file: None, script: Some("x.py".into()) };
        let prepared = prepare(recipe_named("blender"), &req, dir).unwrap();
        assert!(prepared.files[0].1.contains("SWITCH_ENGINE = False"));
        assert!(prepared.args.ends_with(&s(&["--", "--cycles-device", "CPU"])));
        // Duplicates of what Bhippi adds are dropped.
        let req = HeadlessRequest {
            args: s(&["--background", "--cycles-device", "CPU", "-f", "2"]),
            ..Default::default()
        };
        let args = prepare(recipe_named("blender"), &req, dir).unwrap().args;
        assert_eq!(args.iter().filter(|a| *a == "--cycles-device").count(), 1);
        assert_eq!(args.iter().filter(|a| *a == "-b" || *a == "--background").count(), 1);
    }

    #[test]
    fn gpu_flags_are_refused() {
        let blender = recipe_named("blender");
        let dir = Path::new("C:/r");
        let req = |args: &[&str]| HeadlessRequest { args: s(args), ..Default::default() };
        assert!(prepare(blender, &req(&["-E", "BLENDER_EEVEE_NEXT", "-f", "1"]), dir).is_err());
        assert!(prepare(blender, &req(&["--engine=BLENDER_WORKBENCH"]), dir).is_err());
        assert!(
            prepare(blender, &req(&["-f", "1", "--", "--cycles-device", "OPTIX"]), dir).is_err()
        );
        assert!(prepare(blender, &req(&["--", "--cycles-device", "CUDA+CPU"]), dir).is_err());
        assert!(prepare(blender, &req(&["-E", "CYCLES", "-f", "1"]), dir).is_ok());
        let ffmpeg = recipe_named("ffmpeg");
        assert!(prepare(ffmpeg, &req(&["-c:v", "h264_nvenc", "out.mp4"]), dir).is_err());
        assert!(prepare(ffmpeg, &req(&["-hwaccel", "auto", "out.mp4"]), dir).is_err());
        let ok = prepare(
            ffmpeg,
            &HeadlessRequest {
                args: s(&["-c:v", "libx264", "out.mp4"]),
                file: Some("in.mov".into()),
                script: None,
            },
            dir,
        )
        .unwrap();
        assert_eq!(
            ok.args,
            s(&["-hide_banner", "-nostdin", "-i", "in.mov", "-c:v", "libx264", "out.mp4"])
        );
    }

    #[test]
    fn blender_version_runs_plain() {
        let req = HeadlessRequest { args: s(&["--version"]), ..Default::default() };
        let prepared = prepare(recipe_named("blender"), &req, Path::new("C:/r")).unwrap();
        assert_eq!(prepared.args, s(&["--version"]));
        assert!(prepared.files.is_empty());
    }

    #[test]
    fn other_recipes_put_things_in_order() {
        let dir = Path::new(r"C:\runs\r 2");
        let lo = prepare(
            recipe_named("libreoffice"),
            &HeadlessRequest {
                args: s(&["--convert-to", "pdf", "--outdir", r"C:\out"]),
                file: Some(r"C:\docs\a.docx".into()),
                script: None,
            },
            dir,
        )
        .unwrap();
        assert_eq!(lo.args[0], "--headless");
        assert!(lo.args.contains(&"-env:UserInstallation=file:///C:/runs/r%202/lo-profile".into()));
        assert_eq!(lo.args.last().unwrap(), r"C:\docs\a.docx");
        let py = prepare(
            recipe_named("python"),
            &HeadlessRequest { args: s(&["--n", "3"]), file: None, script: Some("go.py".into()) },
            dir,
        )
        .unwrap();
        assert_eq!(py.args, s(&["-u", "go.py", "--n", "3"]));
        let magick = prepare(
            recipe_named("magick"),
            &HeadlessRequest {
                args: s(&["-resize", "50%", "b.png"]),
                file: Some("a.png".into()),
                script: None,
            },
            dir,
        )
        .unwrap();
        assert_eq!(magick.args, s(&["a.png", "-resize", "50%", "b.png"]));
        let any = prepare(
            None,
            &HeadlessRequest { args: s(&["--x"]), file: Some("f".into()), script: None },
            dir,
        )
        .unwrap();
        assert_eq!(any.args, s(&["--x", "f"]));
    }

    #[test]
    fn env_and_tails() {
        let lookup = |k: &str| (k == "ProgramFiles").then(|| r"C:\Program Files".to_string());
        assert_eq!(
            expand_env(r"%ProgramFiles%\7-Zip\7z.exe", lookup).as_deref(),
            Some(r"C:\Program Files\7-Zip\7z.exe")
        );
        assert_eq!(expand_env(r"%Nope%\x", lookup), None);
        assert_eq!(expand_env(r"C:\plain", lookup).as_deref(), Some(r"C:\plain"));
        let text: String = (1..=50).map(|i| format!("line {i}\n")).collect();
        let t = tail(&text, 3, 1000);
        assert_eq!(t, "line 48\nline 49\nline 50");
        assert_eq!(tail(&text, 3, 7), "…line 50");
        assert_eq!(tail("", 3, 10), "");
    }

    #[test]
    fn apps_are_resolved_by_name() {
        let apps = vec![
            AppEntry {
                name: "Blender 4.2".into(),
                exe: r"C:\B\blender.exe".into(),
                recipe: Some("blender"),
            },
            AppEntry { name: "Notepad++".into(), exe: r"C:\N\notepad++.exe".into(), recipe: None },
        ];
        assert_eq!(resolve("blender", &apps).unwrap().exe, PathBuf::from(r"C:\B\blender.exe"));
        assert_eq!(resolve("notepad++.exe", &apps).unwrap().name, "Notepad++");
        assert_eq!(resolve("notepad", &apps).unwrap().name, "Notepad++");
        assert!(resolve("gimp", &apps).is_none());
        assert!(resolve("", &apps).is_none());
    }

    #[test]
    fn folder_names_have_a_date() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_795_962_605);
        assert_eq!(run_folder_name("Blender 4.2", at), "20261129-143005-blender-4-2");
    }

    /// C33: an outside program runs inside the load limit. The job that
    /// holds it also sets its priority, which the program can read.
    #[cfg(windows)]
    #[test]
    fn a_run_is_held_to_the_load_limit() {
        let dir = std::env::temp_dir().join(format!("bhippi-apps-held-{}", std::process::id()));
        let read = "Start-Sleep -Milliseconds 300; (Get-Process -Id $PID).PriorityClass";
        let spec = RunSpec {
            exe: "powershell.exe".into(),
            args: s(&["-NoProfile", "-Command", read]),
            env: vec![],
            cwd: None,
            run_dir: dir.clone(),
            timeout: Duration::from_secs(60),
            watch: vec![],
        };
        assert_eq!(run(&spec).unwrap().stdout_tail.trim(), "BelowNormal");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn runs_capture_output_and_time_out() {
        let dir = std::env::temp_dir().join(format!("bhippi-apps-test-{}", std::process::id()));
        let spec = RunSpec {
            exe: "cmd.exe".into(),
            args: s(&["/c", "echo hello& echo oops 1>&2& echo made> made.txt& exit /b 3"]),
            env: vec![],
            cwd: None,
            run_dir: dir.join("one"),
            timeout: Duration::from_secs(20),
            watch: vec![dir.join("one")],
        };
        let outcome = run(&spec).unwrap();
        assert_eq!(outcome.exit_code, Some(3));
        assert!(!outcome.timed_out);
        assert_eq!(outcome.stdout_tail.trim(), "hello");
        assert_eq!(outcome.stderr_tail.trim(), "oops");
        // The run folder itself is not reported as output.
        assert!(outcome.new_files.is_empty(), "{:?}", outcome.new_files);
        let spec = RunSpec {
            exe: "ping.exe".into(),
            args: s(&["-n", "30", "127.0.0.1"]),
            run_dir: dir.join("two"),
            timeout: Duration::from_millis(600),
            watch: vec![],
            ..spec
        };
        let started = Instant::now();
        let outcome = run(&spec).unwrap();
        assert!(outcome.timed_out);
        assert!(started.elapsed() < Duration::from_secs(15));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
