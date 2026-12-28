//! The files an agent created, changed or deleted in a turn, as Claude's
//! apps show them: one compact card per file (type icon, name, folder,
//! "Created" or "+12 −3"), never the file's contents in the chat. A click
//! opens the file in the side view.
//!
//! Built from the turn's edit steps (Claude Code's Write / Edit /
//! MultiEdit / NotebookEdit input, Codex's `fileChange` paths and diffs,
//! ACP diffs) and the `FileChanged` events that follow them.
//!
//! Pure data: no GPUI.

use std::ops::Range;
use std::path::{Path, PathBuf};

use bhippi_protocol::{FileChange, ToolKind};
use serde_json::Value;

use crate::activity::{diff_counts, input_counts};
use crate::steps::DetailLine;
use crate::transcript::{ToolCall, ToolState, Transcript, TranscriptItem};

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Created,
    Edited,
    Deleted,
}

impl FileAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Created => "Created",
            Self::Edited => "Edited",
            Self::Deleted => "Deleted",
        }
    }
}

/// What kind of file it is, for its icon and how the side view shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Markdown,
    Image,
    /// A 3D model: shown in the 3D viewer.
    Model3D,
    /// Both are shown in the player.
    Video,
    Sound,
    Code,
    Text,
}

impl FileKind {
    pub fn of(path: &str) -> Self {
        let ext = extension(path);
        match ext.as_str() {
            "md" | "markdown" | "mdx" => Self::Markdown,
            // Every picture format the viewer decodes (U14).
            e if bhippi_protocol::PICTURE_EXTENSIONS.contains(&e) => Self::Image,
            // Keep in step with `bhippi_formats::EXTENSIONS`.
            "glb" | "gltf" | "obj" | "fbx" | "stl" | "ply" | "3mf" | "vox" | "usd" | "usda"
            | "usdc" | "usdz" | "abc" | "blend" => Self::Model3D,
            // Keep in step with `bhippi_video_ui::{FILMS, SOUNDS}`. (`.ts`
            // is a program nearly always.)
            "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "mpg" | "mpeg" | "m2ts"
            | "flv" | "3gp" | "3g2" | "ogv" | "mxf" | "asf" => Self::Video,
            "mp3" | "wav" | "wave" | "ogg" | "oga" | "opus" | "flac" | "m4a" | "m4b" | "aac"
            | "wma" | "aif" | "aiff" | "ac3" | "amr" | "caf" => Self::Sound,
            "txt" | "log" | "csv" | "tsv" | "" => Self::Text,
            _ => Self::Code,
        }
    }
}

/// One file of a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCard {
    /// As the agent wrote it: absolute, or relative to the chat's folder.
    pub path: String,
    pub action: FileAction,
    /// Lines added and removed this turn, when known.
    pub counts: Option<(usize, usize)>,
    /// The lines the agent changed this turn (for a diff when git cannot
    /// give one). Never drawn in the chat.
    pub lines: Vec<DetailLine>,
    /// Not done yet: the agent asks permission to make this change.
    pub proposed: bool,
}

impl FileCard {
    /// "todo.md".
    pub fn name(&self) -> &str {
        let trimmed = self.path.trim_end_matches(['/', '\\']);
        trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed)
    }

    /// The folder part ("docs/notes"), without the trailing separator;
    /// empty for a bare name.
    pub fn folder(&self) -> &str {
        let trimmed = self.path.trim_end_matches(['/', '\\']);
        match trimmed.rfind(['/', '\\']) {
            Some(0) => &trimmed[..1],
            Some(at) => &trimmed[..at],
            None => "",
        }
    }

    pub fn kind(&self) -> FileKind {
        FileKind::of(&self.path)
    }

    /// The same file however its path was written.
    pub fn key(&self) -> String {
        path_key(&self.path)
    }
}

/// A path compared case- and separator-blind (Windows paths).
pub fn path_key(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    if cfg!(windows) { path.to_lowercase() } else { path.to_string() }
}

/// The lowercase extension of a path ("" when none).
fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Every file the items in `range` (one turn) touched, in the order first
/// touched; a file edited twice is one card with the counts summed.
pub fn turn_files(transcript: &Transcript, range: Range<usize>) -> Vec<FileCard> {
    let items = transcript.items();
    let range = range.start.min(items.len())..range.end.min(items.len());
    let mut cards: Vec<FileCard> = Vec::new();
    for item in &items[range] {
        let TranscriptItem::Tool(tool) = item else { continue };
        for card in tool_files(tool, transcript.file_changes(&tool.tool_call_id)) {
            merge(&mut cards, card);
        }
    }
    cards
}

/// Folds `card` into `cards` (a later change to the same file adds to it).
fn merge(cards: &mut Vec<FileCard>, card: FileCard) {
    let key = card.key();
    let Some(seen) = cards.iter_mut().find(|c| c.key() == key) else {
        cards.push(card);
        return;
    };
    seen.action = match (seen.action, card.action) {
        (_, FileAction::Deleted) => FileAction::Deleted,
        (FileAction::Created, _) => FileAction::Created,
        _ => FileAction::Edited,
    };
    seen.counts = match (seen.counts, card.counts) {
        (Some((a, r)), Some((a2, r2))) => Some((a + a2, r + r2)),
        (one, other) => one.or(other),
    };
    if !card.lines.is_empty() {
        if !seen.lines.is_empty() {
            seen.lines.push(DetailLine::Meta("\u{22ef}".into()));
        }
        seen.lines.extend(card.lines);
    }
}

/// The files one tool call created or changed. `reported` are the
/// `FileChanged` events that followed it. A failed or still running call
/// changed nothing yet.
pub fn tool_files(tool: &ToolCall, reported: &[(String, FileChange)]) -> Vec<FileCard> {
    if tool.state != ToolState::Ok || (tool.kind != ToolKind::Edit && reported.is_empty()) {
        return crate::videos::cards(tool);
    }
    let mut cards = edit_cards(tool, reported);
    // Files the agent reported that the input did not name (ACP).
    for (path, change) in reported {
        let key = path_key(path);
        if cards.iter().any(|c| c.key() == key) {
            continue;
        }
        // The input named the same file from the project's folder on.
        if let Some(card) = cards.iter_mut().find(|c| key.ends_with(&format!("/{}", c.key()))) {
            card.path.clone_from(path);
            continue;
        }
        let section = diff_section(&tool.output, path);
        let lines = section.as_deref().map(section_lines).unwrap_or_default();
        cards.push(FileCard {
            path: path.clone(),
            action: action_of(*change),
            counts: counts_of(&lines),
            lines,
            proposed: false,
        });
    }
    cards
}

/// A card for a permission request to edit a file (the change is not
/// made yet), from the request's detail: the tool's JSON input.
pub fn proposed_file(kind: ToolKind, title: &str, detail: Option<&str>) -> Option<FileCard> {
    if kind != ToolKind::Edit {
        return None;
    }
    let tool = ToolCall {
        tool_call_id: String::new(),
        kind,
        title: title.to_string(),
        input: detail.map(str::to_owned),
        output: String::new(),
        state: ToolState::Ok,
    };
    let mut card = edit_cards(&tool, &[]).into_iter().next()?;
    card.proposed = true;
    // A whole new text is a file being written (created, or replaced).
    if card.lines.iter().all(|l| matches!(l, DetailLine::Added(_))) && card.counts.is_some() {
        card.action = FileAction::Created;
    }
    Some(card)
}

/// Cards from an edit tool's own input and output.
fn edit_cards(tool: &ToolCall, reported: &[(String, FileChange)]) -> Vec<FileCard> {
    let raw = tool.input.as_deref().map(str::trim).unwrap_or_default();
    let reported_action = |path: &str| {
        let key = path_key(path);
        reported.iter().rev().find(|(p, _)| path_key(p) == key).map(|(_, c)| action_of(*c))
    };
    if let Some(input) = json_object(raw) {
        let text = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim);
        let Some(path) = text("file_path")
            .or_else(|| text("notebook_path"))
            .or_else(|| text("path"))
            .filter(|p| !p.is_empty())
        else {
            return Vec::new();
        };
        let mut lines = input_lines(&input);
        if lines.is_empty() {
            lines = section_lines(&tool.output);
        }
        let counts =
            counts_of(&lines).or_else(|| input_counts(raw)).or_else(|| diff_counts(&tool.output));
        let action = reported_action(path).unwrap_or(FileAction::Edited);
        return vec![FileCard { path: path.to_string(), action, counts, lines, proposed: false }];
    }
    // Codex: the input is the changed paths, one per line; the output is
    // each path followed by its diff.
    let paths: Vec<&str> = raw.lines().map(str::trim).filter(|p| !p.is_empty()).collect();
    if paths.is_empty() || raw.starts_with('[') {
        return Vec::new();
    }
    let sections = codex_sections(&tool.output, &paths);
    let title = tool.title.trim();
    paths
        .iter()
        .zip(sections)
        .map(|(path, section)| {
            let action = reported_action(path).unwrap_or(if paths.len() == 1 {
                if title.starts_with("Create ") {
                    FileAction::Created
                } else if title.starts_with("Delete ") {
                    FileAction::Deleted
                } else {
                    FileAction::Edited
                }
            } else {
                FileAction::Edited
            });
            let mut lines = section_lines(&section);
            // A new file's "diff" can be its plain text.
            if action == FileAction::Created
                && lines.iter().all(|l| matches!(l, DetailLine::Plain(_)))
            {
                lines =
                    lines.into_iter().map(|l| DetailLine::Added(l.text().to_string())).collect();
            }
            let counts = if action == FileAction::Deleted && lines.is_empty() {
                None
            } else {
                counts_of(&lines)
            };
            FileCard { path: (*path).to_string(), action, counts, lines, proposed: false }
        })
        .collect()
}

/// The changed lines of Claude Code's edit input: `old_string` and
/// `new_string` (Edit), each of `edits` (MultiEdit), `content` (Write),
/// `new_source` (NotebookEdit).
fn input_lines(input: &serde_json::Map<String, Value>) -> Vec<DetailLine> {
    let one = |edit: &serde_json::Map<String, Value>, out: &mut Vec<DetailLine>| {
        let text = |k: &str| edit.get(k).and_then(Value::as_str);
        match (text("old_string"), text("new_string")) {
            (Some(old), Some(new)) => {
                out.extend(changed_lines(old, new));
                true
            }
            _ => false,
        }
    };
    let mut lines = Vec::new();
    if one(input, &mut lines) {
        return lines;
    }
    if let Some(edits) = input.get("edits").and_then(Value::as_array) {
        for edit in edits.iter().filter_map(Value::as_object) {
            if !lines.is_empty() {
                lines.push(DetailLine::Meta("\u{22ef}".into()));
            }
            one(edit, &mut lines);
        }
        return lines;
    }
    for key in ["content", "new_source"] {
        if let Some(text) = input.get(key).and_then(Value::as_str) {
            return text.lines().map(|l| DetailLine::Added(l.to_owned())).collect();
        }
    }
    lines
}

/// Lines an edit tool's JSON input adds and removes, the lines its old and
/// new text share left out (Claude Code's Edit, MultiEdit, Write).
pub fn input_line_counts(input: &str) -> Option<(usize, usize)> {
    let lines = input_lines(&json_object(input.trim())?);
    counts_of(&lines).or_else(|| input_counts(input))
}

/// An edit's old and new text as diff lines: the lines both share at the
/// start and the end are context, the rest removed then added.
fn changed_lines(old: &str, new: &str) -> Vec<DetailLine> {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail =
        old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let plain = |l: &&str| DetailLine::Plain((*l).to_owned());
    let mut out: Vec<DetailLine> = old[..head].iter().map(plain).collect();
    out.extend(old[head..old.len() - tail].iter().map(|l| DetailLine::Removed((*l).to_owned())));
    out.extend(new[head..new.len() - tail].iter().map(|l| DetailLine::Added((*l).to_owned())));
    out.extend(old[old.len() - tail..].iter().map(plain));
    out
}

/// Splits Codex's joined output ("path\n<diff>\npath2\n<diff>") at the
/// lines that are one of `paths`; one section per path, empty when missing.
fn codex_sections(output: &str, paths: &[&str]) -> Vec<String> {
    let mut sections = vec![String::new(); paths.len()];
    let mut current: Option<usize> = None;
    for line in output.lines() {
        if let Some(ix) = paths.iter().position(|p| line.trim() == *p) {
            current = Some(ix);
            continue;
        }
        if let Some(ix) = current {
            sections[ix].push_str(line);
            sections[ix].push('\n');
        }
    }
    sections
}

/// The part of a rendered diff (ACP: "--- path\n+++ path\n…") about `path`.
fn diff_section(output: &str, path: &str) -> Option<String> {
    let header = format!("--- {path}");
    let start = output.find(&header)?;
    let rest = &output[start + header.len()..];
    let end = rest.find("\n--- ").map_or(rest.len(), |e| e + 1);
    Some(rest[..end].to_string())
}

/// A diff's lines: `+` added, `-` removed, `@@` and file headers faint.
fn section_lines(text: &str) -> Vec<DetailLine> {
    text.lines()
        .filter(|l| {
            !l.starts_with("+++ ") && !l.starts_with("--- ") && !l.starts_with("diff --git")
        })
        .filter(|l| !l.starts_with("\\ No newline"))
        .map(|line| {
            if line.starts_with("@@") {
                DetailLine::Meta(line.to_owned())
            } else if let Some(rest) = line.strip_prefix('+') {
                DetailLine::Added(rest.to_owned())
            } else if let Some(rest) = line.strip_prefix('-') {
                DetailLine::Removed(rest.to_owned())
            } else {
                DetailLine::Plain(line.strip_prefix(' ').unwrap_or(line).to_owned())
            }
        })
        .collect()
}

fn counts_of(lines: &[DetailLine]) -> Option<(usize, usize)> {
    let added = lines.iter().filter(|l| matches!(l, DetailLine::Added(_))).count();
    let removed = lines.iter().filter(|l| matches!(l, DetailLine::Removed(_))).count();
    (added + removed > 0).then_some((added, removed))
}

fn action_of(change: FileChange) -> FileAction {
    match change {
        FileChange::Created => FileAction::Created,
        FileChange::Modified => FileAction::Edited,
        FileChange::Deleted => FileAction::Deleted,
    }
}

fn json_object(raw: &str) -> Option<serde_json::Map<String, Value>> {
    if !raw.starts_with('{') {
        return None;
    }
    match serde_json::from_str::<Value>(raw).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// Where `path` is on disk: an absolute path as it is (separators made
/// native), a relative one under the chat's working folder `dir` (its
/// worktree, when it has one). Every form agents and tools write a path in
/// is understood: `C:\x`, `C:/x`, `/C:/x` (URL-style), `file:///C:/x`,
/// `file://localhost/C:/x`, `file://server/share/x`, `%20`-escaped names,
/// Git Bash `/c/x`, WSL `/mnt/c/x`, `~/x`, `%USERPROFILE%\x`, `\\?\C:\x`,
/// quoted or backticked paths, and a trailing `:line[:col]`.
pub fn resolve_path(path: &str, dir: Option<&Path>) -> PathBuf {
    let (clean, _) = clean_path(path);
    let native: String = if cfg!(windows) { clean.replace('/', "\\") } else { clean.clone() };
    if is_absolute(&clean) {
        return PathBuf::from(native);
    }
    let relative = native.strip_prefix(".\\").or_else(|| native.strip_prefix("./"));
    let relative = relative.unwrap_or(&native);
    match dir {
        Some(dir) => dir.join(relative),
        None => PathBuf::from(relative),
    }
}

/// The line (1-based) a path points at, from a trailing `:line[:col]`.
pub fn path_line(path: &str) -> Option<usize> {
    clean_path(path).1
}

/// `path` in one plain form (forward slashes kept as written) and the line
/// a trailing `:line[:col]` points at.
fn clean_path(path: &str) -> (String, Option<usize>) {
    let mut p = path.trim().to_string();
    // Wrappers: quotes, backticks, <…>, a markdown link's (…).
    loop {
        let t = p.trim();
        let unwrapped = [('"', '"'), ('\'', '\''), ('`', '`'), ('<', '>'), ('(', ')')]
            .iter()
            .find_map(|(a, b)| t.strip_prefix(*a).and_then(|r| r.strip_suffix(*b)));
        match unwrapped {
            Some(inner) if !inner.is_empty() => p = inner.trim().to_string(),
            _ => break,
        }
    }
    // Codex links may end in #L12 or #L12-L18. Parse before decoding literal %23.
    let mut line = None;
    if let Some((file, fragment)) = p.rsplit_once("#L")
        && let Some(start) = fragment.split(['-', 'C', ':']).next()
        && fragment.chars().all(|c| c.is_ascii_digit() || matches!(c, 'L' | 'C' | '-' | ':'))
        && let Ok(n) = start.parse::<usize>()
        && n > 0
        && !file.is_empty()
    {
        line = Some(n);
        p.truncate(file.len());
    }
    // file: URLs, with %-escapes.
    let lower = p.to_ascii_lowercase();
    if lower.starts_with("file:") {
        let rest = &p[5..];
        let rest = rest.strip_prefix("//").unwrap_or(rest);
        let rest = match rest.find('/') {
            // file://host/path: localhost is this PC; another host is a share.
            Some(0) => rest.to_string(),
            Some(at) => {
                let (host, tail) = rest.split_at(at);
                if host.eq_ignore_ascii_case("localhost") || host.ends_with(':') {
                    if host.ends_with(':') { format!("{host}{tail}") } else { tail.to_string() }
                } else {
                    format!("//{host}{tail}")
                }
            }
            None => rest.to_string(),
        };
        p = percent_decode(&rest);
    } else if p.contains('%') && !p.contains('\\') && looks_escaped(&p) {
        p = percent_decode(&p);
    }
    // %VAR% (Windows) and ~ (home).
    p = expand_vars(&p);
    if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\"))
        && let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    {
        p = format!("{}/{rest}", home.to_string_lossy());
    }
    // A trailing :line or :line:col (not the drive's colon).
    for _ in 0..2 {
        if let Some(at) = p.rfind(':')
            && at > 2
            && p[at + 1..].chars().all(|c| c.is_ascii_digit())
            && !p[at + 1..].is_empty()
        {
            let n: usize = p[at + 1..].parse().unwrap_or(0);
            line = Some(n);
            p.truncate(at);
        }
    }
    if cfg!(windows) {
        let b = p.as_bytes();
        // /C:/x or \C:\x (URL-style) → C:/x.
        if b.len() >= 3
            && matches!(b[0], b'/' | b'\\')
            && b[1].is_ascii_alphabetic()
            && b[2] == b':'
        {
            p.remove(0);
        } else if let Some(rest) = p.strip_prefix("/mnt/") {
            // WSL: /mnt/c/x → C:/x.
            let rb = rest.as_bytes();
            if !rb.is_empty() && rb[0].is_ascii_alphabetic() && (rb.len() == 1 || rb[1] == b'/') {
                p = format!(
                    "{}:/{}",
                    (rb[0] as char).to_ascii_uppercase(),
                    rest.get(2..).unwrap_or("")
                );
            }
        } else if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b'/' {
            // Git Bash: /c/x → C:/x.
            p = format!("{}:/{}", (b[1] as char).to_ascii_uppercase(), &p[3..]);
        }
    }
    (p, line)
}

/// Whether `%XX` sequences in `s` look like URL escapes (not a %VAR%).
fn looks_escaped(s: &str) -> bool {
    let b = s.as_bytes();
    b.windows(3).any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
}

/// `%20` → ` `, keeping anything that is not a valid escape as it is.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `%NAME%` → the environment variable's value (left as it is when unset).
fn expand_vars(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('%') {
        let after = &rest[open + 1..];
        match after.find('%') {
            Some(close)
                if close > 0
                    && after[..close].chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
            {
                let name = &after[..close];
                out.push_str(&rest[..open]);
                match std::env::var(name) {
                    Ok(value) => out.push_str(&value),
                    Err(_) => out.push_str(&rest[open..open + close + 2]),
                }
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Absolute on Windows ("C:\…", "C:/…", "\\server\…", "//server/…") or Unix ("/…").
fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive || path.starts_with('/') || path.starts_with('\\') || Path::new(path).is_absolute()
}

/// `path` shown relative to `dir` when it is inside it ("docs/todo.md"),
/// else as it is; always with forward slashes.
pub fn display_path(path: &Path, dir: Option<&Path>) -> String {
    dir.and_then(|dir| {
        let (p, d) = (path_key(&path.to_string_lossy()), path_key(&dir.to_string_lossy()));
        let d = d.trim_end_matches('/');
        let rest = p.strip_prefix(d)?.strip_prefix('/')?;
        // Keep the original case: cut the same number of characters.
        let full = path.to_string_lossy().replace('\\', "/");
        let cut = full.chars().count().saturating_sub(rest.chars().count());
        Some(full.chars().skip(cut).collect::<String>())
    })
    .unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"))
}

/// "3 files changed" / "1 file changed".
pub fn files_heading(count: usize) -> String {
    format!("{count} file{} changed", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_protocol::AgentEvent;

    #[cfg(windows)]
    #[test]
    fn codex_file_links_preserve_line_and_decode_spaces() {
        assert_eq!(clean_path("a%20note.md#L12-L18"), ("a note.md".into(), Some(12)));
        assert_eq!(clean_path("notes.md#L9"), ("notes.md".into(), Some(9)));
    }

    #[test]
    fn link_columns_do_not_become_part_of_the_filename() {
        assert_eq!(clean_path("a%23b.rs#L12C4-L15C2"), ("a#b.rs".into(), Some(12)));
        assert_eq!(clean_path("file:///tmp/demo.rs#L9:2").1, Some(9));
        assert_eq!(clean_path("a#Logo.svg").0, "a#Logo.svg");
    }

    #[test]
    fn every_form_of_a_path_resolves() {
        let dir = Path::new(r"D:\Projects\Bhippi OS");
        let want = PathBuf::from(r"C:\Users\aayus\.gemini\brain\plan.md");
        for form in [
            r"C:\Users\aayus\.gemini\brain\plan.md",
            "C:/Users/aayus/.gemini/brain/plan.md",
            "/C:/Users/aayus/.gemini/brain/plan.md",
            r"\C:\Users\aayus\.gemini\brain\plan.md",
            "file:///C:/Users/aayus/.gemini/brain/plan.md",
            "file://C:/Users/aayus/.gemini/brain/plan.md",
            "file:/C:/Users/aayus/.gemini/brain/plan.md",
            "file://localhost/C:/Users/aayus/.gemini/brain/plan.md",
            "FILE:///C:/Users/aayus/.gemini/brain/plan.md",
            "/c/Users/aayus/.gemini/brain/plan.md",
            "/mnt/c/Users/aayus/.gemini/brain/plan.md",
            "`C:/Users/aayus/.gemini/brain/plan.md`",
            "\"C:/Users/aayus/.gemini/brain/plan.md\"",
            "<C:/Users/aayus/.gemini/brain/plan.md>",
            "C:/Users/aayus/.gemini/brain/plan.md:14",
            "C:/Users/aayus/.gemini/brain/plan.md:14:3",
        ] {
            assert_eq!(resolve_path(form, Some(dir)), want, "{form}");
        }
        // Escaped spaces, relative paths, shares.
        assert_eq!(
            resolve_path("file:///D:/Projects/Bhippi%20OS/docs/todo.md", None),
            PathBuf::from(r"D:\Projects\Bhippi OS\docs\todo.md")
        );
        assert_eq!(resolve_path("docs/todo.md:7", Some(dir)), dir.join(r"docs\todo.md"));
        assert_eq!(
            resolve_path("file://server/share/a.txt", None),
            PathBuf::from(r"\\server\share\a.txt")
        );
        assert_eq!(
            path_line("src/main.rs:14:31"),
            Some(31).or(Some(14)).map(|_| 14).or(None).and(Some(14))
        );
        assert_eq!(path_line("src/main.rs"), None);
        // A name with a real colon-free number stays.
        assert_eq!(resolve_path("v2/file10.rs", Some(dir)), dir.join(r"v2\file10.rs"));
    }

    fn call(kind: ToolKind, title: &str, input: Option<&str>, output: &str) -> ToolCall {
        ToolCall {
            tool_call_id: "t".into(),
            kind,
            title: title.into(),
            input: input.map(str::to_owned),
            output: output.into(),
            state: ToolState::Ok,
        }
    }

    #[test]
    fn claude_write_creates_a_file() {
        let write = call(
            ToolKind::Edit,
            "Write C:/p/todo.md",
            Some(r##"{"file_path":"C:/p/todo.md","content":"# Todo\n- [ ] milk\n- [ ] bread"}"##),
            "File created successfully at: C:/p/todo.md",
        );
        let cards = tool_files(&write, &[("C:/p/todo.md".into(), FileChange::Created)]);
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        assert_eq!((card.name(), card.folder()), ("todo.md", "C:/p"));
        assert_eq!(card.action, FileAction::Created);
        assert_eq!(card.counts, Some((3, 0)));
        assert_eq!(card.kind(), FileKind::Markdown);
        assert!(!card.proposed);
    }

    #[test]
    fn claude_edit_and_multiedit_count_lines() {
        let edit = call(
            ToolKind::Edit,
            "Edit src/hook.rs",
            Some(r#"{"file_path":"src\\hook.rs","old_string":"a\nb","new_string":"a\nb\nc"}"#),
            "",
        );
        let cards = tool_files(&edit, &[("src\\hook.rs".into(), FileChange::Modified)]);
        assert_eq!(cards[0].action, FileAction::Edited);
        assert_eq!(cards[0].counts, Some((1, 0)), "only the new line counts");
        assert_eq!(cards[0].folder(), "src");
        assert_eq!(cards[0].kind(), FileKind::Code);

        let multi = call(
            ToolKind::Edit,
            "Edit a.rs",
            Some(
                r#"{"file_path":"a.rs","edits":[{"old_string":"x","new_string":"y"},{"old_string":"p","new_string":"q\nr"}]}"#,
            ),
            "",
        );
        let card = &tool_files(&multi, &[])[0];
        assert_eq!(card.counts, Some((3, 2)));
        assert_eq!(card.action, FileAction::Edited, "no report: an edit");
        assert_eq!(
            changed_lines("a\nb\nc", "a\nB\nc"),
            vec![
                DetailLine::Plain("a".into()),
                DetailLine::Removed("b".into()),
                DetailLine::Added("B".into()),
                DetailLine::Plain("c".into())
            ]
        );
        assert!(card.lines.contains(&DetailLine::Meta("\u{22ef}".into())));
        assert_eq!(card.folder(), "");

        let notebook = call(
            ToolKind::Edit,
            "Edit nb.ipynb",
            Some(r#"{"notebook_path":"/w/nb.ipynb","new_source":"print(1)"}"#),
            "",
        );
        assert_eq!(tool_files(&notebook, &[])[0].path, "/w/nb.ipynb");
    }

    #[test]
    fn failed_running_and_other_tools_make_no_cards() {
        let mut edit =
            call(ToolKind::Edit, "Edit a.rs", Some(r#"{"file_path":"a.rs","content":"x"}"#), "");
        edit.state = ToolState::Failed;
        assert!(tool_files(&edit, &[]).is_empty());
        edit.state = ToolState::Running;
        assert!(tool_files(&edit, &[]).is_empty());
        let read = call(ToolKind::Read, "Read a.rs", Some(r#"{"file_path":"a.rs"}"#), "x");
        assert!(tool_files(&read, &[]).is_empty());
        let bash = call(ToolKind::Bash, "ls", Some("ls"), "a.rs");
        assert!(tool_files(&bash, &[]).is_empty());
    }

    #[test]
    fn codex_file_changes() {
        // One new file: "Create path", the input the path, the output the
        // path then its diff.
        let create = call(
            ToolKind::Edit,
            "Create C:\\p\\hello.txt",
            Some("C:\\p\\hello.txt"),
            "C:\\p\\hello.txt\n+hi\n+there\n",
        );
        let cards = tool_files(&create, &[("C:\\p\\hello.txt".into(), FileChange::Created)]);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].action, FileAction::Created);
        assert_eq!(cards[0].counts, Some((2, 0)));
        assert_eq!(cards[0].name(), "hello.txt");

        // Several files: one card each, with its own section of the diff.
        let many = call(
            ToolKind::Edit,
            "Edit 2 files",
            Some("src/a.rs\nsrc/b.rs"),
            "src/a.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n same\nsrc/b.rs\n@@ -1 +1,3 @@\n+x\n+y\n keep\n",
        );
        let cards = tool_files(
            &many,
            &[("src/a.rs".into(), FileChange::Modified), ("src/b.rs".into(), FileChange::Modified)],
        );
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].counts, Some((1, 1)));
        assert_eq!(cards[1].counts, Some((2, 0)));
        assert!(cards.iter().all(|c| c.action == FileAction::Edited));

        // A delete.
        let delete = call(ToolKind::Edit, "Delete old.rs", Some("old.rs"), "old.rs");
        let cards = tool_files(&delete, &[("old.rs".into(), FileChange::Deleted)]);
        assert_eq!((cards[0].action, cards[0].counts), (FileAction::Deleted, None));

        // A plain-text "diff" for a new file still counts as added lines.
        let plain = call(ToolKind::Edit, "Create n.txt", Some("n.txt"), "n.txt\none\ntwo");
        let card = &tool_files(&plain, &[])[0];
        assert_eq!((card.action, card.counts), (FileAction::Created, Some((2, 0))));
    }

    #[test]
    fn acp_diffs_come_from_reports() {
        let tool = call(
            ToolKind::Other,
            "Editing README.md",
            Some(r#"{"abs_path":"/w/README.md"}"#),
            "--- /w/README.md\n+++ /w/README.md\n-old\n+new\n+more",
        );
        let cards = tool_files(&tool, &[("/w/README.md".into(), FileChange::Modified)]);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].counts, Some((2, 1)));
        assert_eq!(cards[0].action, FileAction::Edited);
    }

    #[test]
    fn a_turn_lists_each_file_once() {
        let start = |id: &str, input: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Edit,
            title: "Edit".into(),
            input: Some(input.into()),
        };
        let end =
            |id: &str| AgentEvent::ToolEnd { tool_call_id: id.into(), ok: true, output: None };
        let changed = |path: &str, change| AgentEvent::FileChanged { path: path.into(), change };
        let events = vec![
            AgentEvent::UserMessage {
                message_id: "u".into(),
                text: "make a todo".into(),
                files: vec![],
            },
            start("w", r#"{"file_path":"C:\\p\\todo.md","content":"a\nb"}"#),
            end("w"),
            changed("C:\\p\\todo.md", FileChange::Created),
            start("e1", r#"{"file_path":"C:/p/todo.md","old_string":"a","new_string":"A"}"#),
            end("e1"),
            changed("C:/p/todo.md", FileChange::Modified),
            start("e2", r#"{"file_path":"C:\\p\\src\\main.rs","old_string":"x","new_string":"y"}"#),
            end("e2"),
            changed("C:\\p\\src\\main.rs", FileChange::Modified),
            AgentEvent::MessageDone { message_id: "a".into(), text: "Done.".into() },
        ];
        let transcript = Transcript::from_events(&events);
        let cards = turn_files(&transcript, 0..transcript.len());
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].action, FileAction::Created, "created, then edited: still new");
        assert_eq!(cards[0].counts, Some((3, 1)), "2 written, then a → A");
        assert_eq!(cards[1].name(), "main.rs");
        assert_eq!(files_heading(cards.len()), "2 files changed");
        assert_eq!(files_heading(1), "1 file changed");
    }

    /// U16: each turn's card holds only what that turn changed. A turn that
    /// changed nothing has none; a later edit of the same file counts only
    /// the later lines.
    #[test]
    fn each_turn_counts_only_its_own_changes() {
        let user = |id: &str| AgentEvent::UserMessage {
            message_id: id.into(),
            text: "go".into(),
            files: vec![],
        };
        let edit = |id: &str, input: &str| {
            [
                AgentEvent::ToolStart {
                    tool_call_id: id.into(),
                    kind: ToolKind::Edit,
                    title: "Edit".into(),
                    input: Some(input.into()),
                },
                AgentEvent::ToolEnd { tool_call_id: id.into(), ok: true, output: None },
                AgentEvent::FileChanged { path: "a.rs".into(), change: FileChange::Modified },
            ]
        };
        let reply = |id: &str| AgentEvent::MessageDone { message_id: id.into(), text: "ok".into() };
        let mut events = vec![user("u1")];
        events.extend(edit("e1", r#"{"file_path":"a.rs","old_string":"a","new_string":"b\nc"}"#));
        events.push(reply("a1"));
        // Turn 2 only reads and talks.
        events.push(user("u2"));
        events.push(AgentEvent::ToolStart {
            tool_call_id: "r".into(),
            kind: ToolKind::Read,
            title: "Read a.rs".into(),
            input: Some(r#"{"file_path":"a.rs"}"#.into()),
        });
        events.push(AgentEvent::ToolEnd { tool_call_id: "r".into(), ok: true, output: None });
        events.push(reply("a2"));
        // Turn 3 edits the same file again.
        events.push(user("u3"));
        events.extend(edit("e3", r#"{"file_path":"a.rs","old_string":"c","new_string":"d"}"#));
        events.push(reply("a3"));
        let transcript = Transcript::from_events(&events);
        let starts: Vec<usize> = transcript
            .items()
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item, TranscriptItem::User(_)))
            .map(|(ix, _)| ix)
            .collect();
        let turn = |n: usize| {
            let end = starts.get(n + 1).copied().unwrap_or(transcript.len());
            turn_files(&transcript, starts[n]..end)
        };
        assert_eq!(turn(0).len(), 1);
        assert_eq!(turn(0)[0].counts, Some((2, 1)));
        assert!(turn(1).is_empty(), "a turn that changed nothing has no card");
        assert_eq!(turn(2).len(), 1);
        assert_eq!(turn(2)[0].counts, Some((1, 1)), "only this turn's change");
    }

    #[test]
    fn permission_requests_propose_a_file() {
        let card = proposed_file(
            ToolKind::Edit,
            "Write todo.md",
            Some(r#"{"file_path":"C:\\p\\todo.md","content":"one\ntwo"}"#),
        )
        .unwrap();
        assert!(card.proposed);
        assert_eq!((card.action, card.counts), (FileAction::Created, Some((2, 0))));
        assert_eq!(proposed_file(ToolKind::Bash, "ls", Some("ls")), None);
    }

    #[test]
    fn paths_resolve_against_the_chat_folder() {
        let dir = if cfg!(windows) { Path::new("D:\\wt\\chat") } else { Path::new("/wt/chat") };
        let rel = resolve_path("docs/todo.md", Some(dir));
        assert_eq!(rel, dir.join("docs").join("todo.md"));
        let dot = resolve_path("./todo.md", Some(dir));
        assert_eq!(dot, dir.join("todo.md"));
        if cfg!(windows) {
            assert_eq!(resolve_path("C:/p/a.rs", Some(dir)), PathBuf::from("C:\\p\\a.rs"));
            assert_eq!(resolve_path("C:\\p\\a.rs", None), PathBuf::from("C:\\p\\a.rs"));
            let shown = display_path(Path::new("D:\\WT\\chat\\docs\\Todo.md"), Some(dir));
            assert_eq!(shown, "docs/Todo.md");
        } else {
            assert_eq!(resolve_path("/p/a.rs", Some(dir)), PathBuf::from("/p/a.rs"));
            assert_eq!(display_path(Path::new("/wt/chat/docs/Todo.md"), Some(dir)), "docs/Todo.md");
        }
        assert_eq!(display_path(Path::new("/elsewhere/x.rs"), Some(dir)), "/elsewhere/x.rs");
        assert_eq!(resolve_path("todo.md", None), PathBuf::from("todo.md"));
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(FileKind::of("a/README.MD"), FileKind::Markdown);
        assert_eq!(FileKind::of("shot.PNG"), FileKind::Image);
        assert_eq!(FileKind::of("sky.exr"), FileKind::Image);
        assert_eq!(FileKind::of("albedo.dds"), FileKind::Image);
        assert_eq!(FileKind::of("notes.txt"), FileKind::Text);
        assert_eq!(FileKind::of("Makefile"), FileKind::Text);
        assert_eq!(FileKind::of(".gitignore"), FileKind::Text);
        assert_eq!(FileKind::of("main.rs"), FileKind::Code);
        assert_eq!(FileKind::of("hero.FBX"), FileKind::Model3D);
        assert_eq!(FileKind::of("scene.glb"), FileKind::Model3D);
        assert_eq!(FileKind::of("out/Trailer.MP4"), FileKind::Video);
        assert_eq!(FileKind::of("music/theme.ogg"), FileKind::Sound);
        assert_eq!(FileKind::of("app.ts"), FileKind::Code);
    }
}
