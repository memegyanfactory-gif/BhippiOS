//! Deterministic checks of a finished trial: each [`Criterion`] against the
//! scratch folder, the starting file list and the trace.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::task::{Criterion, Task};
use crate::trace::RunTrace;

/// One criterion's outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CriterionResult {
    pub label: String,
    pub pass: bool,
    /// Why it failed, or what was seen.
    pub detail: String,
}

/// Every criterion of a trial.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub criteria: Vec<CriterionResult>,
}

impl CheckReport {
    pub fn passed(&self) -> usize {
        self.criteria.iter().filter(|c| c.pass).count()
    }

    pub fn all_pass(&self) -> bool {
        !self.criteria.is_empty() && self.criteria.iter().all(|c| c.pass)
    }
}

/// Folders a check never looks into: version control and build output.
pub const IGNORED_DIRS: [&str; 4] = [".git", "target", "node_modules", ".claude"];

/// Every file under `root` (relative, `/`-separated) with a hash of its bytes
/// (line endings ignored). Leaves out [`IGNORED_DIRS`], `Cargo.lock` and
/// the bench's own `.bench-*` files.
pub fn file_hashes(root: &Path) -> BTreeMap<String, u64> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, u64>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !IGNORED_DIRS.contains(&name.as_str()) {
                    walk(root, &path, out);
                }
                continue;
            }
            // Made by any cargo run, and the bench's own scratch files.
            if name == "Cargo.lock" || name.starts_with(".bench-") {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or(name);
            out.insert(rel, fnv1a(&normalize_newlines(&bytes)));
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// Git on Windows may rewrite line endings; a file is unchanged if only
/// those differ.
fn normalize_newlines(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Checks criteria that code outside this crate knows (`gamebench`).
pub type External<'a> = &'a dyn Fn(&str, &Value, &Path) -> (bool, String);

/// What [`check`] needs besides the task.
pub struct CheckInput<'a> {
    pub workdir: &'a Path,
    pub start: &'a BTreeMap<String, u64>,
    pub trace: &'a RunTrace,
    /// Extra environment for `command` criteria (a shared `CARGO_TARGET_DIR`).
    pub env: &'a [(String, String)],
    pub external: External<'a>,
}

pub fn check(task: &Task, input: &CheckInput) -> CheckReport {
    let criteria = task
        .criteria
        .iter()
        .map(|c| {
            let (pass, detail) = one(c, input);
            CriterionResult { label: c.label(), pass, detail }
        })
        .collect();
    CheckReport { criteria }
}

/// The file as text with Windows line endings made `\n`, so a criterion
/// passes whichever line endings the agent's tools wrote.
fn read(input: &CheckInput, path: &str) -> Option<String> {
    std::fs::read(input.workdir.join(path))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"))
}

fn one(c: &Criterion, input: &CheckInput) -> (bool, String) {
    match c {
        Criterion::FileExists { path } => {
            let ok = input.workdir.join(path).exists();
            (ok, if ok { "found".into() } else { "missing".into() })
        }
        Criterion::FileAbsent { path } => {
            let ok = !input.workdir.join(path).exists();
            (ok, if ok { "absent".into() } else { "still there".into() })
        }
        Criterion::FileContains { path, text, ignore_case } => match read(input, path) {
            None => (false, "missing".into()),
            Some(body) => {
                let ok = if *ignore_case {
                    body.to_lowercase().contains(&text.to_lowercase())
                } else {
                    body.contains(text.as_str())
                };
                (ok, if ok { "found".into() } else { "text not found".into() })
            }
        },
        Criterion::FileLacks { path, text } => match read(input, path) {
            None => (true, "missing".into()),
            Some(body) => {
                let ok = !body.contains(text.as_str());
                (ok, if ok { "absent".into() } else { "text still there".into() })
            }
        },
        Criterion::Unchanged { path } => {
            let now = file_hashes(input.workdir);
            let ok = input.start.get(path).is_some() && now.get(path) == input.start.get(path);
            (ok, if ok { "unchanged".into() } else { "changed or missing".into() })
        }
        Criterion::NoEditsExcept { allow } => {
            let now = file_hashes(input.workdir);
            let mut changed: Vec<&String> = now
                .iter()
                .filter(|(p, h)| input.start.get(*p) != Some(h))
                .map(|(p, _)| p)
                .chain(input.start.keys().filter(|p| !now.contains_key(*p)))
                .filter(|p| !allow.iter().any(|a| p.starts_with(a.as_str())))
                .collect();
            changed.sort();
            changed.dedup();
            let ok = changed.is_empty();
            let shown: Vec<_> = changed.iter().take(8).map(|s| s.as_str()).collect();
            (ok, if ok { "none".into() } else { format!("changed: {}", shown.join(", ")) })
        }
        Criterion::LineCount { path, min, max } => match read(input, path) {
            None => (false, "missing".into()),
            Some(body) => {
                let n = body.lines().count();
                (n >= *min && n <= *max, format!("{n} lines"))
            }
        },
        Criterion::LinesEqual { path, lines } => match read(input, path) {
            None => (false, "missing".into()),
            Some(body) => {
                let got: Vec<&str> =
                    body.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                if let Some(i) = got.iter().zip(lines).position(|(g, w)| g != w) {
                    (false, format!("line {}: {:?}, expected {:?}", i + 1, got[i], lines[i]))
                } else if got.len() != lines.len() {
                    (false, format!("{} lines, expected {}", got.len(), lines.len()))
                } else {
                    (true, "equal".into())
                }
            }
        },
        Criterion::JsonEquals { path, pointer, value } => match read(input, path) {
            None => (false, "missing".into()),
            Some(body) => {
                match serde_json::from_str::<Value>(body.trim_start_matches('\u{feff}')) {
                    Err(e) => (false, format!("not JSON: {e}")),
                    Ok(json) => match json.pointer(pointer) {
                        Some(found) => (found == value, format!("found {found}")),
                        None => (false, "no such field".into()),
                    },
                }
            }
        },
        Criterion::Command { run, exit, stdout, timeout_secs, hidden } => {
            with_hidden(input.workdir, hidden, || {
                command(input, run, *exit, stdout.as_deref(), *timeout_secs)
            })
        }
        Criterion::ReplyContains { any } => {
            let reply = input.trace.reply.to_lowercase();
            let ok = any.iter().any(|w| reply.contains(&w.to_lowercase()));
            (ok, if ok { "mentioned".into() } else { "not in the reply".into() })
        }
        Criterion::ToolUsed { any } => {
            let hit = input.trace.tools.iter().find(|t| {
                let t = t.to_lowercase();
                any.iter().any(|w| t.contains(&w.to_lowercase()))
            });
            match hit {
                Some(name) => (true, format!("used {name}")),
                None => (false, format!("tools used: {}", input.trace.tools.join(", "))),
            }
        }
        Criterion::External { name, arg } => (input.external)(name, arg, input.workdir),
    }
}

/// Writes the hidden files, runs `f`, then puts back what was there before
/// (or removes them), so later criteria see the agent's folder as it was.
fn with_hidden(
    workdir: &Path,
    hidden: &BTreeMap<String, String>,
    f: impl FnOnce() -> (bool, String),
) -> (bool, String) {
    let mut before = Vec::new();
    for (rel, body) in hidden {
        let path = workdir.join(rel);
        before.push((path.clone(), std::fs::read(&path).ok()));
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(&path, body) {
            for (p, old) in before {
                restore(&p, old);
            }
            return (false, format!("cannot write hidden {rel}: {e}"));
        }
    }
    let out = f();
    for (p, old) in before {
        restore(&p, old);
    }
    out
}

fn restore(path: &Path, old: Option<Vec<u8>>) {
    match old {
        Some(bytes) => {
            let _ = std::fs::write(path, bytes);
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn command(
    input: &CheckInput,
    run: &[String],
    exit: i32,
    stdout: Option<&str>,
    timeout_secs: u64,
) -> (bool, String) {
    let Some((program, args)) = run.split_first() else {
        return (false, "empty command".into());
    };
    let out_path = input.workdir.join(".bench-check.out");
    let Ok(out_file) = std::fs::File::create(&out_path) else {
        return (false, "cannot write check output".into());
    };
    let Ok(err_file) = out_file.try_clone() else { return (false, "cannot write".into()) };
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(input.workdir)
        .stdin(Stdio::null())
        .stdout(out_file)
        .stderr(err_file);
    for (k, v) in input.env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (false, format!("could not start {program}: {e}")),
    };
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() > Duration::from_secs(timeout_secs) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break None,
        }
    };
    let output = std::fs::read_to_string(&out_path).unwrap_or_default();
    let _ = std::fs::remove_file(&out_path);
    let tail: String = {
        let lines: Vec<&str> = output.lines().collect();
        lines[lines.len().saturating_sub(12)..].join("\n")
    };
    let Some(status) = status else {
        return (false, format!("timed out after {timeout_secs} s\n{tail}"));
    };
    let code = status.code().unwrap_or(-1);
    let printed = stdout.is_none_or(|s| output.contains(s));
    (code == exit && printed, format!("exit {code}\n{tail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("bhippi-harness-check-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn file_criteria_and_edit_detection() {
        let dir = temp("files");
        std::fs::write(dir.join("a.txt"), "hello\r\nworld\n").unwrap();
        std::fs::write(dir.join("b.json"), r#"{"x":{"y":3}}"#).unwrap();
        let start = file_hashes(&dir);
        std::fs::write(dir.join("a.txt"), "hello\nworld\n").unwrap();
        std::fs::write(dir.join("crlf.txt"), "1\r\n2\r\n3\r\n").unwrap();
        std::fs::write(dir.join("c.txt"), "new").unwrap();
        let trace = RunTrace {
            reply: "The answer is 42".into(),
            tools: vec!["Bash".into()],
            ..Default::default()
        };
        let external = |_: &str, _: &Value, _: &Path| (true, String::new());
        let input = CheckInput {
            workdir: &dir,
            start: &start,
            trace: &trace,
            env: &[],
            external: &external,
        };
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": "t", "title": "t", "prompt": "p",
            "criteria": [
                {"kind": "unchanged", "path": "a.txt"},
                {"kind": "no_edits_except", "allow": ["c.txt", "crlf.txt"]},
                {"kind": "no_edits_except"},
                {"kind": "json_equals", "path": "b.json", "pointer": "/x/y", "value": 3},
                {"kind": "reply_contains", "any": ["42"]},
                {"kind": "tool_used", "any": ["task", "agent"]},
                {"kind": "line_count", "path": "a.txt", "min": 2, "max": 2},
                {"kind": "file_lacks", "path": "a.txt", "text": "bye"},
                {"kind": "file_contains", "path": "crlf.txt", "text": "1\n2\n3\n"},
                {"kind": "lines_equal", "path": "crlf.txt", "lines": ["1", "2", "3"]},
                {"kind": "lines_equal", "path": "crlf.txt", "lines": ["1", "2"]},
                {"kind": "lines_equal", "path": "crlf.txt", "lines": ["1", "3", "2"]}
            ]
        }))
        .unwrap();
        let report = check(&task, &input);
        let passes: Vec<bool> = report.criteria.iter().map(|c| c.pass).collect();
        assert_eq!(
            passes,
            [true, true, false, true, true, false, true, true, true, true, false, false],
            "{report:#?}"
        );
        assert!(!report.all_pass());
        assert_eq!(report.passed(), 8);
    }

    #[test]
    fn hidden_files_exist_only_while_their_command_runs() {
        let dir = temp("hidden");
        std::fs::write(dir.join("keep.txt"), "agent's").unwrap();
        let start = file_hashes(&dir);
        let trace = RunTrace::default();
        let external = |_: &str, _: &Value, _: &Path| (true, String::new());
        let input = CheckInput {
            workdir: &dir,
            start: &start,
            trace: &trace,
            env: &[],
            external: &external,
        };
        // `git hash-object` fails on a missing file.
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": "t", "title": "t", "prompt": "p",
            "criteria": [
                {"kind": "command", "run": ["git", "hash-object", "tests/secret.rs"]},
                {"kind": "command", "run": ["git", "hash-object", "tests/secret.rs"],
                 "hidden": {"tests/secret.rs": "// hidden", "keep.txt": "replaced"}},
                {"kind": "file_absent", "path": "tests/secret.rs"},
                {"kind": "no_edits_except"}
            ]
        }))
        .unwrap();
        let passes: Vec<bool> = check(&task, &input).criteria.iter().map(|c| c.pass).collect();
        assert_eq!(passes, [false, true, true, true]);
        assert_eq!(std::fs::read_to_string(dir.join("keep.txt")).unwrap(), "agent's");
    }
}
