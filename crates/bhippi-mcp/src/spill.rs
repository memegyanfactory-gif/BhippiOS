//! Big tool outputs stay out of the agent's context (harness plan H4.6):
//! a text answer longer than [`LIMIT`] is saved to a file in the chat's
//! folder (`.bhippi/tool-output/`, ignored by git) and the agent gets its
//! beginning, its size and the path to read or search the rest. When the
//! call has an obvious question (its own `query`/`pattern` argument, or a
//! failure in the text), the agent gets the lines around it, found by the
//! screener (H3.4), instead of only the beginning.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::rpc::ToolOutput;

/// Longest text block sent as it is (about 4k tokens).
pub const LIMIT: usize = 16_000;
/// How much of a long text the agent still sees.
const HEAD: usize = 1_500;
/// How much of the beginning is still shown next to screened lines.
const SHORT_HEAD: usize = 400;
/// Most screened lines shown.
const SCREEN_LINES: usize = 60;
/// Most characters of screened lines shown (very long lines are cut).
const SCREEN_CHARS: usize = 8_000;
/// How much of a long web page is shown: it is what was asked for, and its
/// words say nothing about a failure.
const PAGE_HEAD: usize = 12_000;
/// What stands around a web page's own text (see `untrusted` in `tools`).
const PAGE_START: &str = "<<<UNTRUSTED PAGE CONTENT";
const PAGE_END: &str = "UNTRUSTED PAGE CONTENT>>>";
/// Words that mark a failure in an output.
const FAILURE_MARKS: [&str; 6] = ["error", "failed", "panicked", "fatal", "exception", "traceback"];
/// Arguments that are the call's own question.
const QUERY_ARGS: [&str; 5] = ["query", "pattern", "search", "question", "filter"];
/// Most files kept; older ones are removed.
const KEEP: usize = 40;
/// Where in a chat's folder the files go.
pub const DIR: &str = ".bhippi/tool-output";

/// `output` with every text block over [`LIMIT`] saved under `folder` and
/// replaced by its head (or its lines around the call's question) and the
/// file's path. Unchanged when there is no folder or the file cannot be
/// written (nothing is lost).
pub fn spill(
    mut output: ToolOutput,
    folder: Option<&Path>,
    tool: &str,
    args: &Value,
) -> ToolOutput {
    let Some(folder) = folder else { return output };
    let long =
        |b: &Value| b["type"] == "text" && b["text"].as_str().is_some_and(|t| t.len() > LIMIT);
    if !output.content.iter().any(long) {
        return output;
    }
    let dir = folder.join(DIR);
    if std::fs::create_dir_all(&dir).is_err() {
        return output;
    }
    // The folder ignores itself, so the files never show up in git.
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        let _ = std::fs::write(&ignore, "*\n");
    }
    for block in output.content.iter_mut().filter(|b| long(b)) {
        let text = block["text"].as_str().unwrap_or_default().to_string();
        let Some(file) = save(&dir, tool, &text) else { continue };
        *block = json!({ "type": "text", "text": summary(&text, &file, args) });
    }
    prune(&dir);
    output
}

fn save(dir: &Path, tool: &str, text: &str) -> Option<PathBuf> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let safe: String =
        tool.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect();
    let file = dir.join(format!("{safe}-{}.txt", &id[..8]));
    std::fs::write(&file, text).ok().map(|()| file)
}

/// The question to screen a long text for: the call's own query argument,
/// else the failures in it; `None` when there is neither.
fn query(text: &str, args: &Value) -> Option<String> {
    let asked = QUERY_ARGS
        .iter()
        .filter_map(|k| args.get(*k).and_then(Value::as_str))
        .find(|q| !q.trim().is_empty());
    if let Some(q) = asked {
        return Some(q.to_string());
    }
    let lower = text.to_lowercase();
    FAILURE_MARKS.iter().any(|m| lower.contains(m)).then(|| FAILURE_MARKS.join(" "))
}

fn summary(text: &str, file: &Path, args: &Value) -> String {
    let lines = text.lines().count();
    let note = format!(
        "[Bhippi: the full output ({} characters, {lines} lines) is in {}. Read or search that \
         file for the rest, or call screen_file (through more_tools) with a query.]",
        text.len(),
        file.display()
    );
    if text.contains(PAGE_START) {
        let head = cut(text, PAGE_HEAD);
        // The page's text stays between its markers.
        let open = head.matches(PAGE_START).count() > head.matches(PAGE_END).count();
        let end = if open { format!("\n{PAGE_END}") } else { String::new() };
        return format!("{head}{end}\n…\n{note}");
    }
    if let Some(q) = query(text, args) {
        let screened = bhippi_core::screen::screen(text, &q, SCREEN_LINES);
        if screened.kept_lines > 0 {
            return format!(
                "{}\n…\n[Bhippi: the {} of {lines} lines that match \"{q}\":]\n{}\n{note}",
                cut(text, SHORT_HEAD),
                screened.kept_lines,
                cut(&screened.text, SCREEN_CHARS).trim_end(),
            );
        }
    }
    format!("{}\n…\n{note}", cut(text, HEAD))
}

fn cut(text: &str, max: usize) -> &str {
    crate::screen_file::cut(text, max)
}

/// Keeps the newest [`KEEP`] files.
fn prune(dir: &Path) {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= KEEP {
        return;
    }
    files.sort();
    for (_, old) in &files[..files.len() - KEEP] {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h0_long_log_preserves_failure() {
        let tasks =
            bhippi_harness::task::parse_set(include_str!("../../../bench/harness/dev.json"))
                .unwrap();
        let task = tasks.iter().find(|t| t.id == "long-log-needle").unwrap();
        let log = task.generate[0].render();
        let hit = &task.generate[0].inserts[0].text;
        assert!(!log[..HEAD].contains(hit));
        let result = bhippi_core::screen::screen(&log, "error", 12);
        assert!(result.text.contains(hit));
        assert!(result.kept_lines <= 12);
        let preview = summary(&log, Path::new("service.log"), &json!({}));
        assert!(preview.contains(&format!("6123: {hit}")));
        assert!(preview.len() < SHORT_HEAD + SCREEN_CHARS + 600);
    }

    #[test]
    fn oversized_diagnostic_keeps_the_file_pointer() {
        let log = format!("{}\nERROR {}", "ok\n".repeat(6000), "界".repeat(3000));
        let preview = summary(&log, Path::new("full.log"), &json!({}));
        assert!(preview.contains("full.log"));
        assert!(preview.len() < SHORT_HEAD + SCREEN_CHARS + 600);
    }

    #[test]
    fn long_text_goes_to_a_file_short_text_and_pictures_stay() {
        let folder = tempfile_dir();
        let long = "line of output\n".repeat(2_000);
        let output = ToolOutput {
            content: vec![
                json!({ "type": "text", "text": long }),
                json!({ "type": "text", "text": "short" }),
                json!({ "type": "image", "data": "x", "mimeType": "image/png" }),
            ],
            is_error: false,
        };
        let out = spill(output.clone(), Some(&folder), "browser_read_text", &json!({}));
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(text.len() < 2_000, "{}", text.len());
        assert!(text.starts_with("line of output") && text.contains("2000 lines"));
        let path = text.split(" is in ").nth(1).unwrap().split(". Read").next().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), long);
        assert_eq!(out.content[1], output.content[1]);
        assert_eq!(out.content[2], output.content[2]);
        assert_eq!(std::fs::read_to_string(folder.join(DIR).join(".gitignore")).unwrap(), "*\n");
        // No folder: nothing is lost.
        assert_eq!(spill(output.clone(), None, "t", &json!({})), output);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_long_web_page_is_read_from_its_start_and_stays_marked() {
        let page = format!(
            "Tab 1: Errors\n{PAGE_START}\n{}\n{PAGE_END}",
            "An error is a deviation from what is right.\n".repeat(1_000)
        );
        let text = summary(&page, Path::new("page.txt"), &json!({}));
        assert!(!text.contains("that match"), "{text}");
        assert!(text.len() > PAGE_HEAD && text.len() < PAGE_HEAD + 600);
        let (inside, after) = text.split_once(PAGE_END).unwrap();
        assert!(inside.contains("deviation") && after.contains("page.txt"));
    }

    /// H3.4: a long log with a failure comes back as the lines around the
    /// failure (not only its beginning) plus the path; a call's own query
    /// argument is what it is screened for.
    #[test]
    fn a_long_log_with_a_failure_comes_back_screened() {
        let folder = tempfile_dir();
        let mut log = String::new();
        for i in 0..3_000 {
            log.push_str(&format!("   Compiling crate_{i} v0.1.0\n"));
            if i == 2_400 {
                log.push_str("error[E0308]: mismatched types in src/grid.rs:88\n");
            }
        }
        let output = ToolOutput::text(log.clone());
        let out = spill(output, Some(&folder), "terminal_read", &json!({}));
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(text.contains("2402: error[E0308]: mismatched types in src/grid.rs:88"), "{text}");
        assert!(text.contains("2401:    Compiling crate_2400"), "context kept: {text}");
        assert!(text.starts_with("   Compiling crate_0"), "a short start stays");
        assert!(text.len() < 3_000, "{}", text.len());
        let path = text.split(" is in ").nth(1).unwrap().split(". Read").next().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), log);

        // The call's own query wins over the failure.
        let out = spill(
            ToolOutput::text(log.clone()),
            Some(&folder),
            "browser_read_text",
            &json!({ "query": "crate_1234" }),
        );
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(text.contains("1235:    Compiling crate_1234 "), "{text}");
        assert!(!text.contains("mismatched"), "{text}");

        // No question and no failure: the beginning, as before.
        let plain = "   Compiling ok\n".repeat(2_000);
        let out = spill(ToolOutput::text(plain), Some(&folder), "t", &json!({}));
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(!text.contains("that match"), "{text}");
        assert!(text.len() > 1_400 && text.len() < 2_000, "{}", text.len());
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn tempfile_dir() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bhippi-spill-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
