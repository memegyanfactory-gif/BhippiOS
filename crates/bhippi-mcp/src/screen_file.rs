//! `screen_file` (harness plan H3.4): the lines of a big file inside the
//! chat's folder that matter for a question, found by plain word search
//! ([`bhippi_core::screen`]). Reached through `more_tools`, never listed
//! upfront, so it costs no schema tokens on every request (H4.2).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::rpc::{ToolOutput, tool_def};

pub const NAME: &str = "screen_file";
/// Lines kept when the call does not say.
const DEFAULT_LINES: usize = 60;
/// Most lines one call may ask for.
const MAX_LINES: usize = 400;
/// Biggest file read (bigger ones are searched in their first part only).
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Most characters returned (very long lines are cut): under the spill
/// limit, so the answer is never saved to a file in turn.
const MAX_CHARS: usize = crate::spill::LIMIT - 1_000;

pub fn definition() -> Value {
    tool_def(
        NAME,
        "Returns only the lines of a big file (log, test output, saved tool output) that match a \
         query, with line numbers and a little context. path: inside the chat's folder.",
        json!({
            "path": { "type": "string" },
            "query": { "type": "string" },
            "max_lines": { "type": "integer" }
        }),
        &["path", "query"],
    )
}

/// Runs the tool for a chat working in `folder`.
pub fn run(folder: Option<&Path>, args: &Value) -> ToolOutput {
    let Some(folder) = folder else {
        return ToolOutput::error("screen_file needs a chat with a folder.");
    };
    let path = args.get("path").and_then(Value::as_str).unwrap_or_default();
    let query = args.get("query").and_then(Value::as_str).unwrap_or_default();
    if path.is_empty() || query.trim().is_empty() {
        return ToolOutput::error("Give a path and a query.");
    }
    let max_lines = args
        .get("max_lines")
        .and_then(Value::as_u64)
        .map_or(DEFAULT_LINES, |n| usize::try_from(n).unwrap_or(MAX_LINES))
        .clamp(1, MAX_LINES);
    let file = match inside(folder, path) {
        Ok(file) => file,
        Err(e) => return ToolOutput::error(e),
    };
    let text = match read(&file) {
        Ok(text) => text,
        Err(e) => return ToolOutput::error(format!("Cannot read {}: {e}", file.display())),
    };
    let screened = bhippi_core::screen::screen(&text, query, max_lines);
    if screened.kept_lines == 0 {
        return ToolOutput::text(format!(
            "No line of {} ({} lines) matches \"{query}\". Try other words.",
            file.display(),
            screened.total_lines
        ));
    }
    ToolOutput::text(format!(
        "{} — {} of {} lines matching \"{query}\":\n{}",
        file.display(),
        screened.kept_lines,
        screened.total_lines,
        cut(&screened.text, MAX_CHARS)
    ))
}

/// `path` (relative to `folder`, or absolute) when it is inside `folder`.
fn inside(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let joined = folder.join(path);
    let file = joined.canonicalize().map_err(|e| format!("No file {}: {e}", joined.display()))?;
    let root = folder.canonicalize().map_err(|e| format!("The chat's folder: {e}"))?;
    if !file.starts_with(&root) {
        return Err(format!("{path} is outside the chat's folder."));
    }
    if !file.is_file() {
        return Err(format!("{path} is not a file."));
    }
    Ok(file)
}

fn read(file: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(file)?.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// `text` cut to at most `max` bytes on a character boundary.
pub(crate) fn cut(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_file_comes_back_as_the_lines_that_matter() {
        let dir = std::env::temp_dir().join(format!("bhippi-screen-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        let mut log = String::new();
        for i in 0..8_000 {
            log.push_str(&format!("test step_{i} ... ok\n"));
            if i == 6_100 {
                log.push_str("thread 'loader' panicked at src/load.rs:42: missing grass.png\n");
            }
        }
        std::fs::write(dir.join("logs/test.txt"), &log).unwrap();
        let out = run(
            Some(&dir),
            &json!({ "path": "logs/test.txt", "query": "why did the loader panic", "max_lines": 20 }),
        );
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(!out.is_error, "{text}");
        assert!(text.contains("6102: thread 'loader' panicked at src/load.rs:42"), "{text}");
        assert!(text.contains("of 8001 lines"), "{text}");
        assert!(text.lines().count() <= 24, "{} lines", text.lines().count());

        // Outside the chat's folder, or missing: refused.
        let outside = run(Some(&dir.join("logs")), &json!({ "path": "../../", "query": "x" }));
        assert!(outside.is_error);
        let missing = run(Some(&dir), &json!({ "path": "nope.txt", "query": "x" }));
        assert!(missing.is_error);
        let nothing = run(Some(&dir), &json!({ "path": "logs/test.txt", "query": "zebra" }));
        assert!(!nothing.is_error);
        assert!(nothing.content[0]["text"].as_str().unwrap().contains("No line"));
        assert!(run(None, &json!({ "path": "logs/test.txt", "query": "x" })).is_error);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
