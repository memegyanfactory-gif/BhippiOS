//! Lines from the code editor sent with the next message: "Attach as
//! context" (the selection, or the caret's line) and "Add comment" (a note
//! on those lines). Each is kept as a small file in [`context_dir`] so it
//! rides the composer's attachment path as a chip; when the message is
//! sent, [`inline_context`] puts its text into the prompt, so the agent
//! gets the file, the line range and the lines without reading anything.

use std::path::{Path, PathBuf};

/// Suffix of an attached selection's file.
const CONTEXT_SUFFIX: &str = ".ctx.md";
/// Suffix of a comment's file.
const COMMENT_SUFFIX: &str = ".note.md";

/// Where the attached lines are kept until they are sent.
pub fn context_dir() -> PathBuf {
    std::env::temp_dir().join("bhippi-context")
}

/// Lines of a file, and the user's comment on them when it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorContext {
    /// The file the lines are from (absolute).
    pub file: PathBuf,
    /// 1-based, inclusive.
    pub first_line: usize,
    pub last_line: usize,
    /// The lines (or the selected part of them).
    pub text: String,
    pub comment: Option<String>,
}

impl EditorContext {
    fn name(&self) -> String {
        self.file
            .file_name()
            .map_or_else(|| self.file.to_string_lossy(), |n| n.to_string_lossy())
            .into_owned()
    }

    /// "12" or "12-30".
    fn range(&self) -> String {
        if self.last_line > self.first_line {
            format!("{}-{}", self.first_line, self.last_line)
        } else {
            self.first_line.to_string()
        }
    }

    /// The chip's text: `file.rs:12-30`.
    pub fn label(&self) -> String {
        format!("{}:{}", self.name(), self.range())
    }

    /// What the agent reads: the file, the lines, the comment, the text.
    pub fn message(&self) -> String {
        let lines = if self.last_line > self.first_line { "lines" } else { "line" };
        let path = self.file.to_string_lossy();
        let head = match &self.comment {
            Some(comment) => format!(
                "Comment from the user on `{path}` {lines} {}:\n{}",
                self.range(),
                comment.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n")
            ),
            None => format!("Context from the editor: `{path}` {lines} {}:", self.range()),
        };
        let lang = self.file.extension().and_then(|e| e.to_str()).unwrap_or("");
        let fence = fence_for(&self.text);
        let text = self.text.trim_end_matches('\n');
        format!("{head}\n{fence}{lang}\n{text}\n{fence}")
    }

    /// Writes it to [`context_dir`] and returns the file to attach.
    pub fn write(&self) -> std::io::Result<PathBuf> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = context_dir();
        std::fs::create_dir_all(&dir)?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let suffix = if self.comment.is_some() { COMMENT_SUFFIX } else { CONTEXT_SUFFIX };
        // Windows refuses some characters in names: the label is only shown.
        let name: String = self
            .name()
            .chars()
            .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
            .collect();
        let file = format!(
            "{}-{}-{n}~{name}~{}{suffix}",
            crate::now_ms(),
            std::process::id(),
            self.range()
        );
        let path = dir.join(file);
        std::fs::write(&path, self.message())?;
        Ok(path)
    }
}

/// A code fence longer than any run of backticks in `text`.
fn fence_for(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

/// For an attached file made by [`EditorContext::write`]: its chip text
/// (`file.rs:12-30`) and whether it is a comment.
pub fn context_label(path: &Path) -> Option<(String, bool)> {
    if path.parent() != Some(context_dir().as_path()) {
        return None;
    }
    let file = path.file_name()?.to_str()?;
    let (stem, comment) = if let Some(stem) = file.strip_suffix(COMMENT_SUFFIX) {
        (stem, true)
    } else {
        (file.strip_suffix(CONTEXT_SUFFIX)?, false)
    };
    let (_, rest) = stem.split_once('~')?;
    let (name, range) = rest.rsplit_once('~')?;
    Some((format!("{name}:{range}"), comment))
}

/// Whether `path` holds lines attached from the editor.
pub fn is_context_file(path: &Path) -> bool {
    context_label(path).is_some()
}

/// The prompt with the editor's attached lines written into it; the other
/// files are returned to go as attachments.
pub fn inline_context(text: &str, files: &[PathBuf]) -> (String, Vec<PathBuf>) {
    let mut text = text.to_string();
    let mut rest = Vec::with_capacity(files.len());
    for file in files {
        let read = is_context_file(file).then(|| std::fs::read_to_string(file).ok()).flatten();
        match read {
            Some(context) => {
                if !text.is_empty() {
                    text.push_str("\n\n");
                }
                text.push_str(context.trim_end());
            }
            None => rest.push(file.clone()),
        }
    }
    (text, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(comment: Option<&str>) -> EditorContext {
        EditorContext {
            file: PathBuf::from(r"D:\proj\src\file.rs"),
            first_line: 12,
            last_line: 30,
            text: "fn a() {}\n".into(),
            comment: comment.map(str::to_string),
        }
    }

    #[test]
    fn labels_and_messages() {
        let c = sample(None);
        assert_eq!(c.label(), "file.rs:12-30");
        let m = c.message();
        assert!(m.starts_with("Context from the editor: `D:\\proj\\src\\file.rs` lines 12-30:"));
        assert!(m.ends_with("```rs\nfn a() {}\n```"), "{m}");
        let one = EditorContext { last_line: 12, ..sample(Some("why?\nreally")) };
        assert_eq!(one.label(), "file.rs:12");
        assert!(one.message().contains("line 12:\n> why?\n> really\n```rs"));
        // Backticks in the text get a longer fence.
        let ticks = EditorContext { text: "let s = ```x```;".into(), ..sample(None) };
        assert!(ticks.message().contains("````rs\nlet s"));
    }

    #[test]
    fn written_files_show_as_labels_and_inline_into_the_prompt() {
        let attach = sample(None).write().unwrap();
        let note = sample(Some("rename this")).write().unwrap();
        assert_eq!(context_label(&attach), Some(("file.rs:12-30".into(), false)));
        assert_eq!(context_label(&note), Some(("file.rs:12-30".into(), true)));
        assert_eq!(context_label(Path::new(r"C:\x\file.rs")), None);
        let image = PathBuf::from(r"C:\x\shot.png");
        let (text, files) = inline_context("look", &[attach.clone(), image.clone(), note.clone()]);
        assert_eq!(files, [image]);
        assert!(text.starts_with("look\n\nContext from the editor:"));
        assert!(text.contains("Comment from the user on"));
        assert!(text.contains("> rename this"));
        let _ = std::fs::remove_file(attach);
        let _ = std::fs::remove_file(note);
    }
}
