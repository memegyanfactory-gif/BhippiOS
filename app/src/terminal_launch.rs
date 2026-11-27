//! How a terminal tab starts an agent's CLI (or any program the user named).
//!
//! The pseudo console starts programs with `CreateProcessW`, which runs
//! `.exe` files only. Its own `PATH` search takes the first file named like
//! the program, so a bare `claude` found npm's extension-less shell script
//! (`%APPDATA%\npm\claude`) before `claude.cmd`, and the tab failed with
//! "could not start claude". So the program is resolved first (as detection
//! does: `PATHEXT`, npm shims swapped for the `.exe` they run), and then:
//!
//! - an `.exe` (or anything else) starts directly;
//! - a `.cmd`/`.bat` starts through `cmd.exe /d /c call …`;
//! - a `.ps1` through `powershell.exe -ExecutionPolicy Bypass -File …`;
//! - `keep_open` runs it through `cmd.exe /d /k call …` (`-NoExit` for a
//!   `.ps1`), so the tab is left at a prompt when the program ends.
//!
//! `call` comes first so `cmd` never sees a line starting with a quote: it
//! would strip the first and last quote of the line and break a path with
//! spaces whenever an argument is quoted too.

use std::path::Path;

/// What a terminal tab runs: `program` with `args`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

impl Launch {
    /// The line shown when it fails ("Command: …").
    pub fn command_line(&self) -> String {
        bhippi_terminal::tabs::command_line(&self.program, &self.args)
    }
}

/// How to start `program args…` in a terminal tab on this PC (see the
/// module docs); `keep_open` leaves a prompt when it ends.
pub fn launch(program: &str, args: Vec<String>, keep_open: bool) -> Launch {
    let resolved = bhippi_adapters::locate::terminal_program(program)
        .map_or_else(|| program.to_string(), |p| p.to_string_lossy().into_owned());
    build(&resolved, args, keep_open)
}

/// [`launch`] for an already resolved `program` (pure, for tests).
pub fn build(program: &str, args: Vec<String>, keep_open: bool) -> Launch {
    let ext = Path::new(program)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let through_cmd = |switch: &str| {
        let mut all = vec!["/d".to_string(), switch.to_string(), "call".to_string()];
        all.push(program.to_string());
        all.extend(args.iter().cloned());
        Launch { program: "cmd.exe".into(), args: all }
    };
    match ext.as_str() {
        "ps1" => {
            let mut all = vec!["-NoLogo".to_string()];
            if keep_open {
                all.push("-NoExit".into());
            }
            all.extend(["-ExecutionPolicy".into(), "Bypass".into(), "-File".into()]);
            all.push(program.to_string());
            all.extend(args);
            Launch { program: "powershell.exe".into(), args: all }
        }
        _ if keep_open => through_cmd("/k"),
        "cmd" | "bat" => through_cmd("/c"),
        _ => Launch { program: program.to_string(), args },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn an_exe_starts_directly() {
        let exe = r"C:\Users\me\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe";
        let launch = build(exe, strings(&["--resume", "abc"]), false);
        assert_eq!(launch, Launch { program: exe.into(), args: strings(&["--resume", "abc"]) });
    }

    #[test]
    fn a_path_with_spaces_stays_one_argument() {
        let exe = r"C:\Program Files\Claude Code\claude.exe";
        let launch = build(exe, strings(&["auth", "login", "--email", "a b"]), true);
        assert_eq!(launch.program, "cmd.exe");
        assert_eq!(
            launch.args,
            strings(&["/d", "/k", "call", exe, "auth", "login", "--email", "a b"])
        );
        // `call` first: the line cmd reads never starts with a quote.
        assert_eq!(
            launch.command_line(),
            r#"cmd.exe /d /k call "C:\Program Files\Claude Code\claude.exe" auth login --email "a b""#
        );
    }

    #[test]
    fn cmd_shims_run_through_cmd() {
        let shim = r"C:\Users\me\AppData\Roaming\npm\codex.CMD";
        let launch = build(shim, strings(&["login"]), false);
        assert_eq!(launch.program, "cmd.exe");
        assert_eq!(launch.args, strings(&["/d", "/c", "call", shim, "login"]));
        let kept = build(r"C:\tools\x y\run.bat", Vec::new(), true);
        assert_eq!(kept.args, strings(&["/d", "/k", "call", r"C:\tools\x y\run.bat"]));
    }

    #[test]
    fn powershell_scripts_run_through_powershell() {
        let script = r"C:\Users\me\AppData\Roaming\npm\claude.ps1";
        let launch = build(script, strings(&["--help"]), false);
        assert_eq!(launch.program, "powershell.exe");
        assert_eq!(
            launch.args,
            strings(&["-NoLogo", "-ExecutionPolicy", "Bypass", "-File", script, "--help"])
        );
        assert!(build(script, Vec::new(), true).args.contains(&"-NoExit".to_string()));
    }

    #[test]
    fn an_unknown_bare_name_is_left_as_is() {
        let launch = launch("bhippi-no-such-program-xyz", strings(&["a"]), false);
        assert_eq!(
            launch,
            Launch { program: "bhippi-no-such-program-xyz".into(), args: strings(&["a"]) }
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_bare_name_never_resolves_to_an_extensionless_script() {
        // `cmd` is found as cmd.exe through PATHEXT, wherever PATH has it.
        let launch = launch("cmd", Vec::new(), false);
        assert!(launch.program.to_ascii_lowercase().ends_with("cmd.exe"), "{launch:?}");
    }
}
