//! Long shell commands on Windows. A command line there holds about 32,000
//! characters, and Claude Code refuses a Bash or PowerShell command that
//! does not fit, after the agent has already written all of it. So the CLI
//! asks Bhippi before each one (a `PreToolUse` hook; verified on 2.1.348:
//! it runs before the CLI checks the length), and a long command is put in
//! a file that the same shell then reads. `cd`, variables and functions
//! work as if it had been typed.
//!
//! Permissions are as before: the CLI still asks for approval where it
//! would, and the card shows the command as the agent wrote it.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

/// The hook's name in the answers of `initialize` and `hook_callback`.
const CALLBACK: &str = "bhippi-long-command";
/// Commands up to this many UTF-16 units go as they are. Quoting for the
/// shell can make one five times as long, so this is far below the limit.
const FITS: usize = 6_000;
/// Files are left for commands still running, and removed after this.
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// The `hooks` of the `initialize` request; none where commands can be long.
pub(super) fn hooks() -> Option<Value> {
    cfg!(windows).then(|| {
        json!({ "PreToolUse": [{ "matcher": "Bash|PowerShell", "hookCallbackIds": [CALLBACK] }] })
    })
}

/// The answer to a `hook_callback`; `None` when it is not ours.
pub(super) fn answer(request: &Value) -> Option<Value> {
    if request.get("callback_id").and_then(Value::as_str) != Some(CALLBACK) {
        return None;
    }
    let input = request.get("input").unwrap_or(&Value::Null);
    let tool = input.get("tool_name").and_then(Value::as_str).unwrap_or_default();
    let dir = std::env::temp_dir().join("bhippi-commands");
    // Nothing to say: the command goes on unchanged.
    Some(match shortened(tool, input.get("tool_input").unwrap_or(&Value::Null), &dir) {
        Some(updated) => json!({
            "hookSpecificOutput": { "hookEventName": "PreToolUse", "updatedInput": updated }
        }),
        None => json!({}),
    })
}

/// The tool's input with its command moved into a file in `dir`, when the
/// command is too long and the file could be written.
fn shortened(tool: &str, input: &Value, dir: &Path) -> Option<Value> {
    let command = input.get("command").and_then(Value::as_str)?;
    if command.len() <= FITS || command.encode_utf16().count() <= FITS {
        return None;
    }
    let file = |ending: &str| -> Option<String> {
        std::fs::create_dir_all(dir).ok()?;
        tidy(dir);
        let path: PathBuf = dir.join(format!("{}.{ending}", crate::claude::session::new_id()));
        std::fs::write(&path, command).ok()?;
        Some(path.to_string_lossy().replace('\\', "/").replace('\'', "'\\''"))
    };
    let short = match tool {
        "Bash" => format!(". '{}'", file("sh")?),
        // Read and run as text: a script file may be blocked by the PC's policy.
        "PowerShell" => format!(
            ". ([scriptblock]::Create([IO.File]::ReadAllText('{}')))",
            file("ps1")?.replace("'\\''", "''")
        ),
        _ => return None,
    };
    let mut updated = input.clone();
    updated["command"] = Value::String(short);
    Some(updated)
}

/// Removes files of old commands.
fn tidy(dir: &Path) {
    let now = SystemTime::now();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > KEEP));
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(tool: &str, command: &str) -> Value {
        let input = json!({ "tool_name": tool,
            "tool_input": { "command": command, "timeout": 9000, "run_in_background": true } });
        json!({ "subtype": "hook_callback", "callback_id": CALLBACK, "input": input })
    }

    #[test]
    fn short_commands_and_other_hooks_are_left_alone() {
        assert_eq!(answer(&ask("Bash", "echo hi")), Some(json!({})));
        assert_eq!(answer(&ask("Read", &"x".repeat(FITS + 1))), Some(json!({})));
        assert_eq!(answer(&json!({ "callback_id": "other" })), None);
    }

    /// The file holds the command exactly, and the rest of the input stays.
    #[test]
    fn a_long_command_moves_into_a_file() {
        let command = format!("cat > a.txt <<'E'\nit's \"ä\" $HOME\n{}\nE\n", "y".repeat(40_000));
        for (tool, start) in [("Bash", ". '"), ("PowerShell", ". ([scriptblock]")] {
            let out = answer(&ask(tool, &command)).unwrap();
            let updated = &out["hookSpecificOutput"]["updatedInput"];
            assert!(out["hookSpecificOutput"].get("permissionDecision").is_none());
            assert_eq!(
                (&updated["timeout"], &updated["run_in_background"]),
                (&json!(9000), &json!(true))
            );
            let short = updated["command"].as_str().unwrap();
            assert!(short.starts_with(start) && short.len() < 400, "{short}");
            let path = short.split('\'').nth(1).unwrap();
            assert_eq!(std::fs::read_to_string(path).unwrap(), command);
            std::fs::remove_file(path).unwrap();
        }
    }

    /// The real shells run it as if typed: where a `cd` leads stays.
    #[cfg(windows)]
    #[test]
    fn the_shells_run_the_file_in_place() {
        let dir =
            std::env::temp_dir().join(format!("bhippi it's {}", crate::claude::session::new_id()));
        let long = format!("# {}", "z".repeat(40_000));
        let run = |tool: &str, program: &str, flags: &[&str], command: String, then: &str| {
            let input = json!({ "command": command });
            let short = shortened(tool, &input, &dir).unwrap();
            let line = format!("{}\n{then}", short["command"].as_str().unwrap());
            let out = std::process::Command::new(program).args(flags).arg(line).output();
            let out = out.unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        let ps = format!("$a = 'grüße'.Length\n{long}\nSet-Location C:\\Windows");
        let said = run("PowerShell", "powershell", &["-NoProfile", "-Command"], ps, "\"$a $PWD\"");
        assert_eq!(said, "5 C:\\Windows");
        let bash = Path::new("C:/Program Files/Git/bin/bash.exe");
        if bash.is_file() {
            let sh = format!("a='it'\"'\"'s'\n{long}\ncd /c/Windows");
            let said = run("Bash", &bash.to_string_lossy(), &["-c"], sh, "echo \"$a $PWD\"");
            assert_eq!(said, "it's /c/Windows");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
