//! Finding and launching CLI programs, with the Windows details handled:
//! `PATHEXT` lookup (npm installs `.cmd` shims), no console window, and
//! killing the whole process tree a shim starts.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// How many stderr lines are kept for error messages.
pub(crate) const STDERR_LINES: usize = 20;

/// The longest a `models()` exchange may take (shutting the CLI down after it
/// adds a few seconds at most, so the whole call stays under 20 s).
pub(crate) const MODELS_TIMEOUT: Duration = Duration::from_secs(15);

/// The working directory for a short `models()` run: no project is involved,
/// so the CLI starts somewhere neutral.
pub(crate) fn neutral_dir() -> PathBuf {
    std::env::temp_dir()
}

/// Resolves `program` (a bare name or a path) to an executable file, looking
/// through `path_var` (a `PATH`-style list). Agents resolve through
/// [`crate::locate`], which calls this for each place it looks.
///
/// On Windows a bare `opencode` finds `opencode.cmd` or `opencode.exe` the
/// way `cmd.exe` would, and never the extension-less shell script npm also
/// installs next to them.
pub(crate) fn find_program_in(
    program: &str,
    path_var: Option<&OsStr>,
    pathext: Option<&OsStr>,
) -> Option<PathBuf> {
    if program.trim().is_empty() {
        return None;
    }
    let exts = executable_extensions(pathext);
    let candidate = Path::new(program);
    if candidate.is_absolute() || candidate.components().count() > 1 {
        return with_extensions(candidate, &exts);
    }
    std::env::split_paths(path_var?)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| with_extensions(&dir.join(program), &exts))
}

fn executable_extensions(pathext: Option<&OsStr>) -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let raw = pathext.and_then(OsStr::to_str).unwrap_or(".COM;.EXE;.BAT;.CMD");
    raw.split(';')
        .map(str::trim)
        .filter(|ext| ext.len() > 1 && ext.starts_with('.'))
        .map(str::to_owned)
        .collect()
}

fn with_extensions(base: &Path, exts: &[String]) -> Option<PathBuf> {
    if !cfg!(windows) {
        return is_executable(base).then(|| base.to_path_buf());
    }
    let named_with_ext = base
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| exts.iter().any(|known| known[1..].eq_ignore_ascii_case(ext)));
    if named_with_ext && base.is_file() {
        return Some(base.to_path_buf());
    }
    exts.iter().find_map(|ext| {
        let mut name = base.as_os_str().to_owned();
        // PATHEXT is upper case; files on disk almost never are.
        name.push(ext.to_ascii_lowercase());
        let path = PathBuf::from(name);
        path.is_file().then_some(path)
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// A command that never opens a console window on Windows.
///
/// `std` (and so Tokio) runs `.cmd`/`.bat` paths through `cmd.exe` with safe
/// argument quoting, so a resolved shim path can be spawned directly.
pub(crate) fn command(program: &Path) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The title of an approval whose whole command is not known: marked as
/// shortened, so no allow rule takes it for the command.
pub(crate) fn unknown_command(title: &str) -> String {
    let title = title.trim_end();
    if title.ends_with('…') { title.to_owned() } else { format!("{title}…") }
}

/// Waits up to `grace` for the child to exit on its own (its stdin should
/// already be closed), then kills it and, on Windows, everything it started.
pub(crate) async fn terminate(child: &mut Child, grace: Duration) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    if tokio::time::timeout(grace, child.wait()).await.is_ok() {
        return;
    }
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        // A `.cmd` shim is `cmd.exe` running `node`: killing only `cmd.exe`
        // would leave the agent running.
        let taskkill = std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32").join("taskkill.exe"))
            .unwrap_or_else(|| PathBuf::from("taskkill.exe"));
        let mut kill = command(&taskkill);
        kill.args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tokio::time::timeout(Duration::from_secs(5), kill.status()).await;
    }
    let _ = child.kill().await;
}

/// Runs `program args` and returns the first non-empty output line, or `None`
/// on failure or timeout.
pub(crate) async fn first_output_line(
    program: &crate::locate::Launch,
    args: &[String],
    timeout: Duration,
) -> Option<String> {
    let mut cmd = program.command();
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(timeout, cmd.output()).await.ok()?.ok()?;
    let first_line = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned)
    };
    first_line(&output.stdout).or_else(|| first_line(&output.stderr))
}

/// Runs `program args` with `env` added to ours and collects its output;
/// `None` when it cannot start or does not finish within `timeout`.
pub(crate) async fn output_with_env(
    program: &crate::locate::Launch,
    args: &[String],
    env: &[(String, String)],
    timeout: Duration,
) -> Option<std::process::Output> {
    let mut cmd = program.command();
    cmd.args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .current_dir(neutral_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    tokio::time::timeout(timeout, cmd.output()).await.ok()?.ok()
}

/// Writes each line (plus `\n`) to the child's stdin until the sender is
/// dropped or the pipe breaks; dropping every sender closes stdin.
pub(crate) fn spawn_line_writer(stdin: ChildStdin) -> mpsc::UnboundedSender<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(write_lines(stdin, rx));
    tx
}

async fn write_lines(mut stdin: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(mut line) = lines.recv().await {
        line.push('\n');
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            break;
        }
    }
}

/// Calls `on_line` for every line the reader yields (lossy UTF-8, line end
/// included) until EOF, a read error, or `on_line` returns `false`.
pub(crate) async fn read_lines(
    reader: impl AsyncRead + Unpin,
    mut on_line: impl FnMut(&str) -> bool,
) {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if !on_line(&String::from_utf8_lossy(&buf)) {
                    break;
                }
            }
        }
    }
}

/// The last [`STDERR_LINES`] non-empty lines a child wrote to stderr.
pub(crate) struct StderrTail {
    lines: Arc<Mutex<VecDeque<String>>>,
    task: Option<JoinHandle<()>>,
}

impl StderrTail {
    /// Starts collecting from `pipe` (nothing is collected when it is `None`).
    pub(crate) fn spawn(pipe: Option<impl AsyncRead + Unpin + Send + 'static>) -> Self {
        let lines = Arc::new(Mutex::new(VecDeque::new()));
        let task = pipe.map(|pipe| {
            let lines = lines.clone();
            tokio::spawn(read_lines(pipe, move |line| {
                let line = line.trim_end();
                if !line.is_empty() {
                    let mut tail = lines.lock().unwrap_or_else(PoisonError::into_inner);
                    if tail.len() == STDERR_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(line.to_owned());
                }
                true
            }))
        });
        Self { lines, task }
    }

    /// The collected lines, waiting briefly for the pipe to drain first.
    pub(crate) async fn text(&mut self) -> String {
        if let Some(task) = self.task.take() {
            let _ = tokio::time::timeout(Duration::from_millis(500), task).await;
        }
        let lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn scratch_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bhippi-adapters-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    #[test]
    fn empty_and_missing_programs_are_not_found() {
        assert_eq!(find_program_in("", None, None), None);
        let path = std::env::var_os("PATH");
        let missing =
            find_program_in("bhippi-surely-not-installed-anywhere", path.as_deref(), None);
        assert_eq!(missing, None);
    }

    #[cfg(windows)]
    #[test]
    fn pathext_finds_cmd_shims_and_skips_extensionless_scripts() {
        let dir = scratch_dir("pathext");
        std::fs::write(dir.join("tool"), "#!/bin/sh").expect("write");
        std::fs::write(dir.join("tool.CMD"), "@echo off").expect("write");
        let path = std::env::join_paths([dir.clone()]).expect("join");
        let found = find_program_in("tool", Some(&path), Some(OsStr::new(".EXE;.CMD")));
        assert_eq!(found, Some(dir.join("tool.cmd")));
        // A name that already has an executable extension is taken as is.
        let found = find_program_in("tool.cmd", Some(&path), Some(OsStr::new(".EXE;.CMD")));
        assert_eq!(found.map(|p| p.is_file()), Some(true));
        // Without the extension in PATHEXT nothing matches.
        assert_eq!(find_program_in("tool", Some(&path), Some(OsStr::new(".EXE"))), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn explicit_paths_get_extensions_too() {
        let dir = scratch_dir("explicit");
        std::fs::write(dir.join("agent.exe"), "").expect("write");
        let base = dir.join("agent");
        let found = find_program_in(&base.to_string_lossy(), None, None);
        assert_eq!(found, Some(dir.join("agent.exe")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
