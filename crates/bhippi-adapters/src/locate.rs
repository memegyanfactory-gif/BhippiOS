//! Finding an agent's CLI so that the answer can never go stale.
//!
//! Every session start and every detection resolves the program afresh, in
//! this order:
//!
//! 1. the path the user set in Settings › Providers ([`set_program_override`]);
//! 2. the process `PATH`;
//! 3. the user and machine `PATH` as the registry has them *now* (`%VAR%`
//!    expanded), so a CLI installed while Bhippi runs is found;
//! 4. the folders the CLI's installers use, whether or not they are on `PATH`
//!    (Claude's native installer, npm, bun, cargo, …).
//!
//! An npm `.cmd` shim found this way is then turned into something that is
//! safe to start with JSON arguments (see [`launch_for`]).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::process::find_program_in;

/// Program paths the user set per agent id.
fn overrides() -> &'static Mutex<HashMap<String, PathBuf>> {
    static OVERRIDES: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    OVERRIDES.get_or_init(Mutex::default)
}

/// Sets (or with `None`, clears) the program an agent runs, tried before
/// anything else. An override that does not exist is skipped.
pub fn set_program_override(agent_id: &str, path: Option<PathBuf>) {
    let mut map = overrides().lock().unwrap_or_else(PoisonError::into_inner);
    match path.filter(|p| !p.as_os_str().is_empty()) {
        Some(path) => {
            map.insert(agent_id.to_owned(), path);
        }
        None => {
            map.remove(agent_id);
        }
    }
}

/// The program path the user set for an agent, if any.
pub fn program_override(agent_id: &str) -> Option<PathBuf> {
    overrides().lock().unwrap_or_else(PoisonError::into_inner).get(agent_id).cloned()
}

pub(crate) fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub(crate) fn home() -> Option<PathBuf> {
    env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}

/// Folders most agent installers use: npm, pnpm, bun, `~/.local/bin`,
/// cargo, scoop and Node's own folder.
pub fn common_install_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(appdata) = env_dir("APPDATA") {
        dirs.push(appdata.join("npm"));
    }
    if let Some(home) = home() {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        dirs.push(home.join("scoop").join("shims"));
    }
    if let Some(local) = env_dir("LOCALAPPDATA") {
        dirs.push(local.join("pnpm"));
        dirs.push(local.join("Programs").join("nodejs"));
    }
    if let Some(pf) = env_dir("ProgramFiles") {
        dirs.push(pf.join("nodejs"));
    }
    dirs
}

/// Where Claude Code's installers put `claude`.
pub(crate) fn claude_install_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = home() {
        dirs.push(home.join(".local").join("bin")); // native installer
    }
    if let Some(appdata) = env_dir("APPDATA") {
        dirs.push(appdata.join("npm"));
    }
    if let Some(home) = home() {
        dirs.push(home.join(".claude").join("local")); // `claude migrate-installer`
    }
    if let Some(local) = env_dir("LOCALAPPDATA") {
        dirs.push(local.join("Programs").join("claude"));
    }
    if let Some(home) = home() {
        dirs.push(home.join(".bun").join("bin"));
    }
    with_common(dirs)
}

/// Where the Codex CLI's installers put `codex`.
pub(crate) fn codex_install_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(appdata) = env_dir("APPDATA") {
        dirs.push(appdata.join("npm"));
    }
    if let Some(home) = home() {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        dirs.push(home.join(".codex").join("bin"));
    }
    with_common(dirs)
}

/// Where an ACP agent named `command` may be installed.
pub(crate) fn acp_install_dirs(command: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = home() {
        // e.g. opencode's installer: ~/.opencode/bin.
        dirs.push(home.join(format!(".{command}")).join("bin"));
    }
    if let Some(local) = env_dir("LOCALAPPDATA") {
        dirs.push(local.join("Programs").join(command));
        dirs.push(local.join("Programs").join(command).join("bin"));
    }
    with_common(dirs)
}

fn with_common(mut dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    for dir in common_install_dirs() {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// `%NAME%` references expanded from the current environment; unknown names
/// are left as they are.
pub fn expand(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(windows)]
fn registry_values() -> Vec<String> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let mut out = Vec::new();
    if let Ok(key) =
        LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
        && let Ok(v) = key.get_string("Path")
    {
        out.push(v);
    }
    if let Ok(key) = CURRENT_USER.open("Environment")
        && let Ok(v) = key.get_string("Path")
    {
        out.push(v);
    }
    out
}

#[cfg(not(windows))]
fn registry_values() -> Vec<String> {
    Vec::new()
}

/// The machine and user `PATH` as the registry has them now, `%VAR%` expanded.
pub fn registry_path() -> Vec<PathBuf> {
    // A run that presses every button finds the demo agent only.
    if bhippi_protocol::hands_tied() {
        return Vec::new();
    }
    registry_values()
        .iter()
        .flat_map(|v| {
            expand(v)
                .split(';')
                .map(|s| PathBuf::from(s.trim()))
                .filter(|p| !p.as_os_str().is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `current` followed by every entry of `extra` not already in it (compared
/// case-insensitively, ignoring a trailing slash), skipping empty entries.
pub fn merge_paths(current: &[PathBuf], extra: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let key = |p: &PathBuf| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let mut seen: Vec<String> = current.iter().map(key).collect();
    let mut out: Vec<PathBuf> = current.to_vec();
    for p in extra {
        if p.as_os_str().is_empty() {
            continue;
        }
        let k = key(&p);
        if !seen.contains(&k) {
            seen.push(k);
            out.push(p);
        }
    }
    out
}

/// The process `PATH` with the registry's entries and the existing common
/// install folders added: what the app sets as its `PATH` at startup, so
/// terminals and tools it starts find the same programs.
pub fn merged_process_path() -> Option<OsString> {
    let current: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let known = common_install_dirs().into_iter().filter(|d| d.is_dir());
    let merged = merge_paths(&current, registry_path().into_iter().chain(known));
    // `join_paths` fails on an entry with a `"`; drop such entries rather than everything.
    let merged: Vec<PathBuf> =
        merged.into_iter().filter(|p| !p.to_string_lossy().contains('"')).collect();
    std::env::join_paths(merged).ok()
}

/// The places to look, in order (see the module docs). Pure, for tests.
pub(crate) struct Search<'a> {
    pub override_path: Option<&'a Path>,
    pub process_path: Option<&'a OsStr>,
    pub registry_path: &'a [PathBuf],
    pub install_dirs: &'a [PathBuf],
    pub pathext: Option<&'a OsStr>,
}

/// Resolves `command` through [`Search`]'s places, first hit wins.
pub(crate) fn resolve_in(command: &str, search: &Search<'_>) -> Option<PathBuf> {
    if let Some(path) = search.override_path
        && let Some(found) = find_program_in(&path.to_string_lossy(), None, search.pathext)
    {
        return Some(found);
    }
    if command.trim().is_empty() {
        return None;
    }
    let candidate = Path::new(command);
    if candidate.is_absolute() || candidate.components().count() > 1 {
        // An explicit path is taken as given (tests, custom installs).
        return find_program_in(command, None, search.pathext);
    }
    if let Some(found) = find_program_in(command, search.process_path, search.pathext) {
        return Some(found);
    }
    let dirs_var = |dirs: &[PathBuf]| {
        std::env::join_paths(dirs.iter().filter(|d| !d.to_string_lossy().contains('"'))).ok()
    };
    if let Some(var) = dirs_var(search.registry_path)
        && let Some(found) = find_program_in(command, Some(&var), search.pathext)
    {
        return Some(found);
    }
    let var = dirs_var(search.install_dirs)?;
    find_program_in(command, Some(&var), search.pathext)
}

/// Resolves an agent's `command` now (see the module docs).
pub(crate) fn resolve(agent_id: &str, command: &str, install_dirs: &[PathBuf]) -> Option<PathBuf> {
    let override_path = program_override(agent_id);
    let process_path = std::env::var_os("PATH");
    let pathext = std::env::var_os("PATHEXT");
    let registry = registry_path();
    resolve_in(
        command,
        &Search {
            override_path: override_path.as_deref(),
            process_path: process_path.as_deref(),
            registry_path: &registry,
            install_dirs,
            pathext: pathext.as_deref(),
        },
    )
}

/// A program for a terminal tab, found the way detection finds the agents'
/// CLIs: `program` as given when it is a path (an extension added when it
/// has none), else `PATH` with `PATHEXT` (never the extension-less shell
/// script npm puts next to `claude.cmd`), the registry's `PATH`, then the
/// install folders. An npm `.cmd` shim that runs a native `.exe` is swapped
/// for that exe. `None` when nothing is found.
pub fn terminal_program(program: &str) -> Option<PathBuf> {
    // Settings and detection already supply resolved paths. Skip registry
    // and installation directory searches on the terminal UI thread.
    let path = Path::new(program);
    if path.is_absolute() && path.extension().is_some() && path.is_file() {
        return Some(native_target(path.to_owned()));
    }
    let process_path = std::env::var_os("PATH");
    let pathext = std::env::var_os("PATHEXT");
    let registry = registry_path();
    let found = resolve_in(
        program,
        &Search {
            override_path: None,
            process_path: process_path.as_deref(),
            registry_path: &registry,
            install_dirs: &claude_install_dirs(),
            pathext: pathext.as_deref(),
        },
    )?;
    Some(native_target(found))
}

/// The native `.exe` an npm `.cmd` shim runs, when it exists; else `path`.
pub fn native_target(path: PathBuf) -> PathBuf {
    if !is_batch(&path) {
        return path;
    }
    match shim_target(&path) {
        Some(target)
            if target.is_file()
                && target.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) =>
        {
            target
        }
        _ => path,
    }
}

/// How to start a resolved program: `program` with `prefix` before the
/// adapter's own arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub program: PathBuf,
    pub prefix: Vec<String>,
}

impl Launch {
    pub(crate) fn direct(program: PathBuf) -> Self {
        Self { program, prefix: Vec::new() }
    }

    /// What to show as the install's path: the script Node runs, else the program.
    pub(crate) fn shown(&self) -> PathBuf {
        self.prefix.first().map_or_else(|| self.program.clone(), PathBuf::from)
    }

    /// A command for this launch with the prefix arguments already added.
    pub(crate) fn command(&self) -> tokio::process::Command {
        let mut cmd = crate::process::command(&self.program);
        cmd.args(&self.prefix);
        cmd
    }
}

fn is_batch(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// The target of an npm-style shim: the last `"%dp0%\…"` (or `"%~dp0\…"`)
/// path it runs, resolved next to the shim.
pub(crate) fn shim_target(shim: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(shim).ok()?;
    let dir = shim.parent()?;
    let mut target = None;
    for quoted in text.split('"').skip(1).step_by(2) {
        let rest = ["%dp0%\\", "%dp0%/", "%~dp0\\", "%~dp0", "%dp0%"]
            .iter()
            .find_map(|prefix| quoted.strip_prefix(prefix));
        let Some(rest) = rest else { continue };
        let rest = rest.trim_start_matches(['\\', '/']);
        if rest.is_empty() || rest.eq_ignore_ascii_case("node.exe") || rest.contains('%') {
            continue;
        }
        target = Some(dir.join(rest.replace('/', "\\")));
    }
    target
}

/// Turns a resolved program into a safe [`Launch`]:
///
/// - anything but a `.cmd`/`.bat` starts as is;
/// - an npm shim whose target is a native `.exe` that exists starts that exe;
/// - a shim that runs a JavaScript entry starts `node <entry>` (the shim's
///   own `node.exe`, else Node from `PATH` or its install folders);
/// - otherwise the shim itself starts: Rust runs batch files through
///   `cmd.exe /d /e:ON /v:OFF /c` and quotes each argument so `cmd` passes
///   it on unchanged (quotes, `%`, `&` and `^` included), refusing any it
///   cannot pass safely.
pub(crate) fn launch_for(program: PathBuf) -> Launch {
    if !is_batch(&program) {
        return Launch::direct(program);
    }
    let Some(target) = shim_target(&program) else { return Launch::direct(program) };
    let ext = target.extension().and_then(OsStr::to_str).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "exe" if target.is_file() => Launch::direct(target),
        "js" | "cjs" | "mjs" if target.is_file() => {
            let bundled = program.with_file_name("node.exe");
            let node = if bundled.is_file() {
                Some(bundled)
            } else {
                resolve("node", "node", &common_install_dirs())
                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
            };
            match node {
                Some(node) => {
                    Launch { program: node, prefix: vec![target.to_string_lossy().into_owned()] }
                }
                None => Launch::direct(program),
            }
        }
        _ => Launch::direct(program),
    }
}

/// The folders Claude Code and Codex keep their files in when no account folder is chosen.
pub fn default_homes() -> Vec<PathBuf> {
    [
        crate::auto_compact::config_dir("CLAUDE_CONFIG_DIR", &[], ".claude"),
        crate::auto_compact::config_dir("CODEX_HOME", &[], ".codex"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bhippi-locate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, "@echo off").expect("write");
    }

    const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

    #[cfg(windows)]
    #[test]
    fn terminal_programs_run_a_shims_native_exe() {
        let dir = scratch("native");
        let exe = dir.join("node_modules").join("@x").join("bin").join("claude.exe");
        touch(&exe);
        let shim = dir.join("claude.cmd");
        std::fs::write(&shim, "@ECHO off\r\n\"%dp0%\\node_modules\\@x\\bin\\claude.exe\"   %*\r\n")
            .expect("write shim");
        assert_eq!(native_target(shim), exe);
        let plain = dir.join("tool.cmd");
        touch(&plain);
        assert_eq!(native_target(plain.clone()), plain);
        assert_eq!(native_target(exe.clone()), exe);
        // The extension-less shell script npm also writes is never picked.
        std::fs::write(dir.join("claude"), "#!/bin/sh\n").expect("write sh");
        let found = terminal_program(&dir.join("claude").to_string_lossy());
        assert_eq!(found, Some(exe));
    }

    #[test]
    fn merge_keeps_order_and_skips_duplicates() {
        let current = vec![PathBuf::from(r"C:\A"), PathBuf::from(r"C:\B\")];
        let merged = merge_paths(
            &current,
            [
                PathBuf::from(r"c:\a"),
                PathBuf::from(r"C:\B"),
                PathBuf::from(""),
                PathBuf::from(r"D:\New"),
            ],
        );
        assert_eq!(
            merged,
            vec![PathBuf::from(r"C:\A"), PathBuf::from(r"C:\B\"), PathBuf::from(r"D:\New")]
        );
    }

    #[test]
    fn expand_replaces_known_names_and_keeps_unknown_ones() {
        // SAFETY: test-only variable name, unique to this test.
        unsafe { std::env::set_var("BHIPPI_TEST_EXPAND", "X") };
        assert_eq!(
            expand(r"%BHIPPI_TEST_EXPAND%\bin;%NOPE_NOT_SET%\x;50%"),
            r"X\bin;%NOPE_NOT_SET%\x;50%"
        );
    }

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    fn make_executable(_: &Path) {}

    #[test]
    fn resolution_order_override_path_registry_install_dirs() {
        let root = scratch("order");
        let (over, on_path, registry, installed) =
            (root.join("over"), root.join("path"), root.join("registry"), root.join("installed"));
        let pathext = Some(OsStr::new(".EXE;.CMD"));
        let name = format!("agent{EXE}");
        for dir in [&over, &on_path, &registry, &installed] {
            touch(&dir.join(&name));
            make_executable(&dir.join(&name));
        }
        let path_var = std::env::join_paths([&on_path]).expect("join");
        let registry_dirs = vec![registry.clone()];
        let install_dirs = vec![installed.clone()];
        let override_file = over.join(&name);
        let found = |override_path: Option<&Path>, process: Option<&OsStr>| {
            let search = Search {
                override_path,
                process_path: process,
                registry_path: &registry_dirs,
                install_dirs: &install_dirs,
                pathext,
            };
            resolve_in("agent", &search)
        };

        assert_eq!(found(Some(&override_file), Some(&path_var)), Some(override_file.clone()));
        // A missing override is skipped.
        let gone = root.join("gone").join(&name);
        assert_eq!(found(Some(&gone), Some(&path_var)), Some(on_path.join(&name)));
        assert_eq!(found(None, None), Some(registry.join(&name)));
        std::fs::remove_file(registry.join(&name)).expect("rm");
        assert_eq!(found(None, None), Some(installed.join(&name)));
        std::fs::remove_file(installed.join(&name)).expect("rm");
        assert_eq!(found(None, None), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn stale_path_entry_falls_through_to_the_npm_folder() {
        // The native install was on PATH and then removed (Claude's updater
        // moved it to npm): the npm shim in the install folders is found.
        let root = scratch("stale");
        let native = root.join("local-bin");
        let npm = root.join("npm");
        std::fs::create_dir_all(&native).expect("mkdir");
        touch(&npm.join("claude.cmd"));
        let path_var = std::env::join_paths([&native]).expect("join");
        let install = vec![native.clone(), npm.clone()];
        let found = resolve_in(
            "claude",
            &Search {
                override_path: None,
                process_path: Some(&path_var),
                registry_path: &[],
                install_dirs: &install,
                pathext: Some(OsStr::new(".COM;.EXE;.BAT;.CMD;.JS")),
            },
        );
        assert_eq!(found, Some(npm.join("claude.cmd")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn shim_targets_native_exe_or_node_script() {
        let root = scratch("shim");
        let claude = root.join("claude.cmd");
        std::fs::write(
            &claude,
            "@ECHO off\r\nGOTO start\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\
             \"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe\"   %*\r\n",
        )
        .expect("write");
        let exe = root.join(r"node_modules\@anthropic-ai\claude-code\bin\claude.exe");
        assert_eq!(shim_target(&claude), Some(exe.clone()));
        // The target is missing: the shim itself is launched.
        assert_eq!(launch_for(claude.clone()), Launch::direct(claude.clone()));
        touch(&exe);
        assert_eq!(launch_for(claude), Launch::direct(exe));

        let codex = root.join("codex.cmd");
        std::fs::write(
            &codex,
            "IF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n\
             SET \"_prog=node\"\r\n)\r\n\"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n",
        )
        .expect("write");
        let js = root.join(r"node_modules\@openai\codex\bin\codex.js");
        assert_eq!(shim_target(&codex), Some(js.clone()));
        touch(&js);
        touch(&root.join("node.exe"));
        assert_eq!(
            launch_for(codex),
            Launch {
                program: root.join("node.exe"),
                prefix: vec![js.to_string_lossy().into_owned()]
            }
        );
        // Not a shim at all.
        let plain = root.join("tool.exe");
        assert_eq!(launch_for(plain.clone()), Launch::direct(plain));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn overrides_are_per_agent() {
        set_program_override("bhippi-test-agent", Some(PathBuf::from(r"C:\x\agent.exe")));
        assert_eq!(program_override("bhippi-test-agent"), Some(PathBuf::from(r"C:\x\agent.exe")));
        assert_eq!(program_override("bhippi-other-agent"), None);
        set_program_override("bhippi-test-agent", None);
        assert_eq!(program_override("bhippi-test-agent"), None);
    }

    #[test]
    fn claude_dirs_include_the_known_locations() {
        let dirs = claude_install_dirs();
        if let Some(appdata) = env_dir("APPDATA") {
            assert!(dirs.contains(&appdata.join("npm")));
        }
        if let Some(home) = home() {
            assert!(dirs.contains(&home.join(".local").join("bin")));
            assert!(dirs.contains(&home.join(".claude").join("local")));
        }
    }
}
