//! Build and run commands for a folder (Cargo, npm, Python, Go) or a
//! single file, for the Run menu, Ctrl+Shift+B and F5.

use std::path::Path;

use crate::lang::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskKind {
    Build,
    Run,
    Test,
    Script,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub label: String,
    /// A command line for `cmd /c`.
    pub command: String,
    pub kind: TaskKind,
}

impl Task {
    fn new(label: impl Into<String>, command: impl Into<String>, kind: TaskKind) -> Self {
        Self { label: label.into(), command: command.into(), kind }
    }
}

/// The tasks for `root`, and for `file` (relative to `root`) when it is a
/// runnable file. Builds first, then runs, tests and scripts.
pub fn detect(root: &Path, file: Option<&str>) -> Vec<Task> {
    let mut tasks = Vec::new();
    if root.join("Cargo.toml").is_file() {
        tasks.push(Task::new("cargo build", "cargo build", TaskKind::Build));
        tasks.push(Task::new("cargo run", "cargo run", TaskKind::Run));
        tasks.push(Task::new("cargo test", "cargo test", TaskKind::Test));
        tasks.push(Task::new("cargo check", "cargo check", TaskKind::Build));
        tasks.push(Task::new("cargo clippy", "cargo clippy", TaskKind::Build));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        tasks.extend(npm_tasks(&text, &package_manager(root)));
    }
    if root.join("go.mod").is_file() {
        tasks.push(Task::new("go build", "go build ./...", TaskKind::Build));
        tasks.push(Task::new("go run", "go run .", TaskKind::Run));
        tasks.push(Task::new("go test", "go test ./...", TaskKind::Test));
    }
    let python_project = root.join("pyproject.toml").is_file()
        || root.join("requirements.txt").is_file()
        || root.join("setup.py").is_file();
    if python_project {
        for main in ["main.py", "app.py", "manage.py", "src/main.py"] {
            if root.join(main).is_file() {
                tasks.push(Task::new(
                    format!("python {main}"),
                    format!("python {main}"),
                    TaskKind::Run,
                ));
                break;
            }
        }
        if root.join("tests").is_dir() || root.join("pytest.ini").is_file() {
            tasks.push(Task::new("pytest", "python -m pytest", TaskKind::Test));
        }
    }
    if let Some(file) = file
        && let Some(task) = file_task(file)
        && !tasks.iter().any(|t| t.command == task.command)
    {
        tasks.push(task);
    }
    tasks.sort_by_key(|t| match t.kind {
        TaskKind::Build => 0,
        TaskKind::Run => 1,
        TaskKind::Test => 2,
        TaskKind::Script => 3,
    });
    tasks
}

/// npm, pnpm, yarn or bun, by lock file.
fn package_manager(root: &Path) -> String {
    if root.join("pnpm-lock.yaml").is_file() {
        "pnpm".into()
    } else if root.join("yarn.lock").is_file() {
        "yarn".into()
    } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        "bun".into()
    } else {
        "npm".into()
    }
}

/// `package.json` scripts as tasks.
pub fn npm_tasks(package_json: &str, manager: &str) -> Vec<Task> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(package_json) else {
        return Vec::new();
    };
    let Some(scripts) = json.get("scripts").and_then(|s| s.as_object()) else {
        return Vec::new();
    };
    scripts
        .keys()
        .map(|name| {
            let kind = match name.as_str() {
                "build" | "compile" | "typecheck" | "lint" | "tsc" => TaskKind::Build,
                "dev" | "start" | "serve" | "preview" => TaskKind::Run,
                n if n.starts_with("test") => TaskKind::Test,
                _ => TaskKind::Script,
            };
            let command = format!("{manager} run {name}");
            Task::new(command.clone(), command, kind)
        })
        .collect()
}

/// How to run one file on its own.
pub fn file_task(file: &str) -> Option<Task> {
    let quoted = if file.contains(' ') { format!("\"{file}\"") } else { file.to_string() };
    let native = quoted.replace('/', "\\");
    let (label, command) = match Lang::from_path(file) {
        Lang::Python => (format!("python {file}"), format!("python {quoted}")),
        Lang::JavaScript => (format!("node {file}"), format!("node {quoted}")),
        Lang::TypeScript => (format!("npx tsx {file}"), format!("npx tsx {quoted}")),
        Lang::Go => (format!("go run {file}"), format!("go run {quoted}")),
        Lang::Bash => (format!("bash {file}"), format!("bash {quoted}")),
        Lang::PowerShell => (
            format!("powershell {file}"),
            format!("powershell -ExecutionPolicy Bypass -File {native}"),
        ),
        Lang::Batch => (file.to_string(), native),
        Lang::Rust => {
            let stem = Path::new(file).file_stem()?.to_string_lossy().to_string();
            (format!("rustc {file}"), format!("rustc {quoted} -o {stem}.exe && {stem}.exe"))
        }
        _ => return None,
    };
    Some(Task::new(label, command, TaskKind::Run))
}

/// Files that run a command in a terminal tab while copying its output
/// (stdout and stderr together) to a log, for the Problems list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapper {
    /// (file name, contents) to write into the wrapper's folder.
    pub files: Vec<(String, String)>,
    pub program: String,
    pub args: Vec<String>,
}

/// The wrapper for `command`, its files in `dir`, its output copied to
/// `log`. On Windows: a `.cmd` runs the command with stderr merged, and
/// PowerShell pipes that through `Tee-Object` (so the terminal shows it live).
pub fn wrapper(command: &str, dir: &Path, log: &Path) -> Wrapper {
    let quote_ps = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    if cfg!(windows) {
        let cmd = dir.join("run.cmd");
        let ps1 = dir.join("run.ps1");
        let cmd_text = format!("@echo off\r\n({command}) 2>&1\r\nexit /b %ERRORLEVEL%\r\n");
        let lines = [
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8".to_string(),
            format!("Write-Host '> {}' -ForegroundColor DarkGray", command.replace('\'', "''")),
            format!("& {} | Tee-Object -FilePath {}", quote_ps(&cmd), quote_ps(log)),
            "$code = $LASTEXITCODE".to_string(),
            "Write-Host ''".to_string(),
            "if ($code -eq 0) { Write-Host 'Finished.' -ForegroundColor DarkGray } else { Write-Host \"Exited with code $code.\" -ForegroundColor DarkGray }".to_string(),
            "exit $code".to_string(),
        ];
        Wrapper {
            files: vec![
                ("run.cmd".into(), cmd_text),
                ("run.ps1".into(), lines.join("\r\n") + "\r\n"),
            ],
            program: "powershell.exe".into(),
            args: vec![
                "-NoLogo".into(),
                "-NoProfile".into(),
                "-ExecutionPolicy".into(),
                "Bypass".into(),
                "-File".into(),
                ps1.display().to_string(),
            ],
        }
    } else {
        let sh = dir.join("run.sh");
        let text = format!("#!/bin/sh\n( {command} ) 2>&1 | tee '{}'\n", log.display());
        Wrapper {
            files: vec![("run.sh".into(), text)],
            program: "sh".into(),
            args: vec![sh.display().to_string()],
        }
    }
}

/// The first task of `kind` (Build: else Run), for Ctrl+Shift+B and F5.
pub fn default_task(tasks: &[Task], kind: TaskKind) -> Option<&Task> {
    tasks.iter().find(|t| t.kind == kind).or_else(|| match kind {
        TaskKind::Build => None,
        _ => tasks.iter().find(|t| t.kind == TaskKind::Run),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npm_scripts() {
        let json = r#"{"scripts": {"dev": "vite", "build": "tsc && vite build", "test:unit": "vitest", "fmt": "prettier"}}"#;
        let tasks = npm_tasks(json, "npm");
        let find = |n: &str| tasks.iter().find(|t| t.command == n).map(|t| t.kind);
        assert_eq!(find("npm run build"), Some(TaskKind::Build));
        assert_eq!(find("npm run dev"), Some(TaskKind::Run));
        assert_eq!(find("npm run test:unit"), Some(TaskKind::Test));
        assert_eq!(find("npm run fmt"), Some(TaskKind::Script));
        assert!(npm_tasks("not json", "npm").is_empty());
    }

    #[test]
    fn single_files() {
        assert_eq!(file_task("tools/a b.py").unwrap().command, "python \"tools/a b.py\"");
        assert_eq!(file_task("x.rs").unwrap().command, "rustc x.rs -o x.exe && x.exe");
        assert!(file_task("README.md").is_none());
    }

    #[test]
    fn folders() {
        let dir = std::env::temp_dir().join(format!("bhippi-tasks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        std::fs::write(dir.join("pnpm-lock.yaml"), "").unwrap();
        let tasks = detect(&dir, Some("scripts/run.py"));
        assert_eq!(tasks[0].command, "cargo build");
        assert_eq!(default_task(&tasks, TaskKind::Build).unwrap().command, "cargo build");
        assert_eq!(default_task(&tasks, TaskKind::Run).unwrap().command, "cargo run");
        assert!(tasks.iter().any(|t| t.command == "pnpm run dev"));
        assert!(tasks.iter().any(|t| t.command == "python scripts/run.py"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(default_task(&[], TaskKind::Build).is_none());
    }
    #[test]
    fn wrapper_tees_output() {
        let dir = Path::new("C:/tmp/run dir");
        let w = wrapper("cargo build", dir, &dir.join("out.log"));
        let all: String = w.files.iter().map(|(_, t)| t.as_str()).collect();
        assert!(all.contains("cargo build"));
        assert!(all.contains("out.log"));
        if cfg!(windows) {
            assert!(all.contains("(cargo build) 2>&1"));
            assert!(all.contains("Tee-Object"));
            assert_eq!(w.program, "powershell.exe");
            assert!(w.args.last().unwrap().ends_with("run.ps1"));
        }
    }
}
