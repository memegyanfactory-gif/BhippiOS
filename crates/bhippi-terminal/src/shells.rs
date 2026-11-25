//! The shells a terminal tab can start, and finding which are installed.

use std::path::{Path, PathBuf};

/// A shell Settings › Terminal can pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellKind {
    /// PowerShell 7 (`pwsh.exe`).
    Pwsh,
    /// Windows PowerShell 5.1, always present on Windows.
    WindowsPowerShell,
    Cmd,
    GitBash,
}

impl ShellKind {
    pub const ALL: [Self; 4] = [Self::Pwsh, Self::WindowsPowerShell, Self::Cmd, Self::GitBash];

    /// The id saved in settings.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Pwsh => "pwsh",
            Self::WindowsPowerShell => "powershell",
            Self::Cmd => "cmd",
            Self::GitBash => "git-bash",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pwsh => "PowerShell 7",
            Self::WindowsPowerShell => "Windows PowerShell",
            Self::Cmd => "Command Prompt",
            Self::GitBash => "Git Bash",
        }
    }

    /// Arguments that start the shell interactively without a banner.
    pub fn args(self) -> Vec<String> {
        match self {
            Self::Pwsh | Self::WindowsPowerShell => vec!["-NoLogo".into()],
            Self::Cmd => Vec::new(),
            Self::GitBash => vec!["--login".into(), "-i".into()],
        }
    }
}

/// An installed shell: what to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellSpec {
    pub kind: ShellKind,
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl ShellSpec {
    pub fn title(&self) -> &'static str {
        self.kind.label()
    }
}

/// Where to look, so tests can describe a machine without touching the disk.
pub struct ShellEnv<'a> {
    /// The `PATH` variable.
    pub path: Option<&'a str>,
    /// `SystemRoot`, e.g. `C:\WINDOWS`.
    pub system_root: Option<&'a str>,
    /// `ComSpec`, e.g. `C:\WINDOWS\system32\cmd.exe`.
    pub comspec: Option<&'a str>,
    /// `ProgramFiles`.
    pub program_files: Option<&'a str>,
    pub exists: &'a dyn Fn(&Path) -> bool,
}

/// The first `name` in a `;`-separated `PATH`.
pub fn find_in_path(
    name: &str,
    path: Option<&str>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    path?
        .split(';')
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir.trim_matches('"')).join(name))
        .find(|candidate| exists(candidate))
}

/// Where `kind` is installed, if it is.
pub fn locate(kind: ShellKind, env: &ShellEnv<'_>) -> Option<PathBuf> {
    let exists = env.exists;
    let fixed = |p: PathBuf| exists(&p).then_some(p);
    match kind {
        ShellKind::Pwsh => find_in_path("pwsh.exe", env.path, exists).or_else(|| {
            fixed(Path::new(env.program_files?).join("PowerShell").join("7").join("pwsh.exe"))
        }),
        ShellKind::WindowsPowerShell => env
            .system_root
            .and_then(|root| {
                fixed(
                    Path::new(root)
                        .join("System32")
                        .join("WindowsPowerShell")
                        .join("v1.0")
                        .join("powershell.exe"),
                )
            })
            .or_else(|| find_in_path("powershell.exe", env.path, exists)),
        ShellKind::Cmd => env
            .comspec
            .and_then(|c| fixed(PathBuf::from(c)))
            .or_else(|| find_in_path("cmd.exe", env.path, exists)),
        ShellKind::GitBash => {
            let installed = env
                .program_files
                .and_then(|pf| fixed(Path::new(pf).join("Git").join("bin").join("bash.exe")));
            // `...\Git\cmd\git.exe` on PATH means `...\Git\bin\bash.exe`.
            installed.or_else(|| {
                let git = find_in_path("git.exe", env.path, exists)?;
                let root = git.parent()?.parent()?;
                fixed(root.join("bin").join("bash.exe"))
            })
        }
    }
}

/// Every installed shell, in [`ShellKind::ALL`] order.
pub fn detect_in(env: &ShellEnv<'_>) -> Vec<ShellSpec> {
    ShellKind::ALL
        .into_iter()
        .filter_map(|kind| {
            locate(kind, env).map(|program| ShellSpec { kind, program, args: kind.args() })
        })
        .collect()
}

/// The shells installed on this PC.
pub fn detect_shells() -> Vec<ShellSpec> {
    let var = |name: &str| std::env::var(name).ok();
    let (path, root, comspec, pf) =
        (var("PATH"), var("SystemRoot"), var("ComSpec"), var("ProgramFiles"));
    let exists = |p: &Path| p.is_file();
    detect_in(&ShellEnv {
        path: path.as_deref(),
        system_root: root.as_deref(),
        comspec: comspec.as_deref(),
        program_files: pf.as_deref(),
        exists: &exists,
    })
}

/// The shell to start for a saved choice: that one when installed, else the
/// first installed in order (PowerShell 7, Windows PowerShell, cmd, Git Bash).
pub fn pick(saved: Option<ShellKind>, installed: &[ShellSpec]) -> Option<ShellSpec> {
    saved
        .and_then(|kind| installed.iter().find(|s| s.kind == kind))
        .or_else(|| installed.first())
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(files: &'static [&'static str]) -> impl Fn(&Path) -> bool {
        move |p: &Path| files.iter().any(|f| Path::new(f) == p)
    }

    #[test]
    fn finds_shells_from_path_and_known_folders() {
        let exists = machine(&[
            r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe",
            r"C:\WINDOWS\system32\cmd.exe",
            r"D:\Tools\Git\cmd\git.exe",
            r"D:\Tools\Git\bin\bash.exe",
        ]);
        let env = ShellEnv {
            path: Some(r"C:\WINDOWS\system32;D:\Tools\Git\cmd;"),
            system_root: Some(r"C:\WINDOWS"),
            comspec: Some(r"C:\WINDOWS\system32\cmd.exe"),
            program_files: Some(r"C:\Program Files"),
            exists: &exists,
        };
        let found: Vec<ShellKind> = detect_in(&env).into_iter().map(|s| s.kind).collect();
        assert_eq!(found, [ShellKind::WindowsPowerShell, ShellKind::Cmd, ShellKind::GitBash]);
        assert_eq!(
            locate(ShellKind::GitBash, &env),
            Some(PathBuf::from(r"D:\Tools\Git\bin\bash.exe"))
        );
    }

    #[test]
    fn pwsh_from_program_files_when_not_on_path() {
        let exists = machine(&[r"C:\Program Files\PowerShell\7\pwsh.exe"]);
        let env = ShellEnv {
            path: Some(r"C:\nothing"),
            system_root: None,
            comspec: None,
            program_files: Some(r"C:\Program Files"),
            exists: &exists,
        };
        assert_eq!(
            locate(ShellKind::Pwsh, &env),
            Some(PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe"))
        );
    }

    #[test]
    fn saved_shell_falls_back_when_missing() {
        let spec = |kind| ShellSpec { kind, program: PathBuf::from("x"), args: kind.args() };
        let installed = [spec(ShellKind::WindowsPowerShell), spec(ShellKind::Cmd)];
        assert_eq!(pick(Some(ShellKind::Cmd), &installed).map(|s| s.kind), Some(ShellKind::Cmd));
        assert_eq!(
            pick(Some(ShellKind::GitBash), &installed).map(|s| s.kind),
            Some(ShellKind::WindowsPowerShell)
        );
        assert_eq!(pick(None, &[]), None);
        assert_eq!(ShellKind::parse("git-bash"), Some(ShellKind::GitBash));
    }
}
