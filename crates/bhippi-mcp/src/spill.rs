//! Big tool outputs stay out of the agent's context (harness plan H4.6):
//! a text answer longer than [`LIMIT`] is saved to a file in the chat's
//! folder (`.bhippi/tool-output/`, ignored by git) and the agent gets its
//! beginning, possible failure lines, its size and the path to the rest.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::rpc::ToolOutput;

/// Longest text block sent as it is (about 4k tokens).
pub const LIMIT: usize = 16_000;
/// How much of a long text the agent still sees.
const HEAD: usize = 1_500;
/// Most files kept; older ones are removed.
const KEEP: usize = 40;
/// Where in a chat's folder the files go.
pub const DIR: &str = ".bhippi/tool-output";

/// `output` with every text block over [`LIMIT`] saved under `folder` and
/// replaced by its head and the file's path. Unchanged when there is no
/// folder or the file cannot be written (nothing is lost).
pub fn spill(mut output: ToolOutput, folder: Option<&Path>, tool: &str) -> ToolOutput {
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
        *block = json!({ "type": "text", "text": summary(&text, &file) });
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

fn summary(text: &str, file: &Path) -> String {
    let mut cut = HEAD.min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    // Bound search work on huge dumps. Keep the head and file pointer even
    // if a single diagnostic line exceeds the excerpt budget.
    let mut excerpt = String::new();
    if text.len() <= 2 * 1024 * 1024 && text.contains('\n') {
        let hits = bhippi_core::screen::screen(text, "error", 12);
        if hits.kept_lines > 0 && hits.text.len() <= HEAD {
            excerpt = format!("Possible failures (numbered lines):\n{}", hits.text);
        }
    }
    format!(
        "{}\n…\n{excerpt}[Bhippi: the full output ({} bytes, {} lines) is in {}. Read or search that \
         file for the rest.]",
        &text[..cut],
        text.len(),
        text.lines().count(),
        file.display()
    )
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
        let preview = summary(&log, Path::new("service.log"));
        assert!(preview.contains(&format!("6123: {hit}")));
        assert!(preview.len() < 2 * HEAD + 300);
    }

    #[test]
    fn oversized_diagnostic_keeps_the_file_pointer() {
        let log = format!("{}\nERROR {}", "ok\n".repeat(6000), "界".repeat(3000));
        let preview = summary(&log, Path::new("full.log"));
        assert!(preview.contains("full.log"));
        assert!(preview.len() < HEAD + 300);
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
        let out = spill(output.clone(), Some(&folder), "browser_read_text");
        let text = out.content[0]["text"].as_str().unwrap();
        assert!(text.len() < 2_000, "{}", text.len());
        assert!(text.starts_with("line of output") && text.contains("2000 lines"));
        let path = text.split(" is in ").nth(1).unwrap().split(". Read").next().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), long);
        assert_eq!(out.content[1], output.content[1]);
        assert_eq!(out.content[2], output.content[2]);
        assert_eq!(std::fs::read_to_string(folder.join(DIR).join(".gitignore")).unwrap(), "*\n");
        // No folder: nothing is lost.
        assert_eq!(spill(output.clone(), None, "t"), output);
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn tempfile_dir() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bhippi-spill-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
