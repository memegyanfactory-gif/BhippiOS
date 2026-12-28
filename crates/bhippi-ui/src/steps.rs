//! What one step of a turn is called in the transcript: "Read
//! `src/hook.rs`", "Edit `hook.rs` +12 −3", "Finding newest log file", …
//!
//! Adapters only pass a tool call's kind, a short title and its input (as
//! JSON for Claude Code, a command or paths for Codex, whatever an ACP agent
//! sends), not the tool's own name. [`step_label`] reads all three and always
//! gives a human label: a step row is never left blank.
//!
//! Pure data: no GPUI.

use bhippi_protocol::ToolKind;
use serde_json::{Map, Value};

use crate::activity::{diff_counts, file_name};
use crate::images::IMAGE_MARKER;
use crate::transcript::ToolCall;

/// Longest command or pattern shown in a label before it is cut with "…".
pub const MAX_SUBJECT: usize = 80;

/// A step's label: a verb phrase and what it acted on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepLabel {
    /// "Read", "Edit", "Search for", or the whole label ("Finding newest
    /// log file") when there is no subject. Never empty.
    pub verb: String,
    /// A path, pattern or command; drawn in the code style.
    pub subject: Option<String>,
    /// Lines added and removed, for edits when known.
    pub counts: Option<(usize, usize)>,
    /// What a check found, in a few words, and whether all is well.
    pub found: Option<(bool, String)>,
}

impl StepLabel {
    pub(crate) fn text(verb: impl Into<String>) -> Self {
        Self { verb: verb.into(), subject: None, counts: None, found: None }
    }

    pub(crate) fn with(verb: impl Into<String>, subject: impl Into<String>) -> Self {
        let subject = subject.into();
        let verb = verb.into();
        if subject.trim().is_empty() {
            return Self::text(verb);
        }
        Self { verb, subject: Some(subject), counts: None, found: None }
    }

    /// The label as one line of plain text ("Read src/hook.rs").
    pub fn plain(&self) -> String {
        match &self.subject {
            Some(subject) if self.verb.is_empty() => subject.clone(),
            Some(subject) => format!("{} {subject}", self.verb),
            None => self.verb.clone(),
        }
    }
}

/// Whether a tool call only updated the agent's task list (Claude Code's
/// TodoWrite): the task list card shows it, so it is not a step of its own.
pub fn is_task_list_update(tool: &ToolCall) -> bool {
    tool.kind == ToolKind::Other
        && input_object(tool.input.as_deref()).is_some_and(|input| input.get("todos").is_some())
}

/// The tool of a server that was used, whichever way the agent's CLI writes
/// it, and what it was given: `video_run` of "bhippi: video_run",
/// "mcp__bhippi__video_run", "bhippi/video_run (MCP)" and "video_run (bhippi
/// MCP Server)", and also when `more_tools` calls it. Only for tools whose
/// name has an underscore, as all of Bhippi's have.
pub fn server_tool(title: &str, input: Option<&str>) -> Option<(String, Map<String, Value>)> {
    fn name(text: &str) -> Option<&str> {
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        words.flat_map(|w| w.split("__")).find(|w| w.trim_matches('_').contains('_'))
    }
    let (used, given) = (name(title)?, input_object(input).unwrap_or_default());
    if used == "more_tools"
        && let Some(inner) = given.get("name").and_then(Value::as_str).and_then(name)
    {
        let given = match given.get("arguments") {
            Some(Value::Object(map)) => Some(map.clone()),
            // Some models hand them over as text.
            Some(Value::String(text)) => input_object(Some(text)),
            _ => None,
        };
        // With only a name it asks what the tool takes.
        return Some(
            given
                .map_or_else(|| (used.to_string(), Map::new()), |given| (inner.to_string(), given)),
        );
    }
    Some((used.to_string(), given))
}

/// The label for one tool call. Always has a non-empty `verb`.
pub fn step_label(tool: &ToolCall) -> StepLabel {
    if let Some(label) = crate::videos::label(tool) {
        return label;
    }
    let input = input_object(tool.input.as_deref());
    let field = |key: &str| -> Option<String> {
        input
            .as_ref()?
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let title = tool.title.trim();
    let label = match tool.kind {
        ToolKind::Bash => {
            // Claude Code says what a command is for: that reads best.
            if let Some(description) = field("description") {
                StepLabel::text(one_line(&description, MAX_SUBJECT))
            } else {
                let command = field("command")
                    .or_else(|| (!title.is_empty()).then(|| title.to_owned()))
                    .or_else(|| tool.input.clone().filter(|_| input.is_none()));
                match command {
                    Some(command) => StepLabel::with("Ran", one_line(&command, MAX_SUBJECT)),
                    None => StepLabel::text("Ran a command"),
                }
            }
        }
        ToolKind::Read => {
            let path =
                field("file_path").or_else(|| field("path")).or_else(|| field("notebook_path"));
            match path {
                Some(path) => StepLabel::with("Read", short_path(&path)),
                None => match strip_verb(title, &["Read ", "View "]) {
                    Some((verb, rest)) => StepLabel::with(verb, short_path(rest)),
                    None if title.is_empty() => StepLabel::text("Read a file"),
                    None => StepLabel::with("Read", short_path(title)),
                },
            }
        }
        ToolKind::Edit => {
            let path =
                field("file_path").or_else(|| field("notebook_path")).or_else(|| field("path"));
            let mut label = match path {
                Some(path) => {
                    let writes = input.as_ref().is_some_and(|i| {
                        i.get("content").is_some() && i.get("old_string").is_none()
                    });
                    StepLabel::with(if writes { "Write" } else { "Edit" }, file_name(&path))
                }
                None => {
                    match strip_verb(title, &["Edit ", "Write ", "Create ", "Delete ", "Update "]) {
                        // "Edit 3 files" (Codex) is a whole phrase.
                        Some((verb, rest)) if rest.ends_with(" files") => {
                            StepLabel::text(format!("{verb} {rest}"))
                        }
                        Some((verb, rest)) => StepLabel::with(verb, file_name(rest)),
                        None if title.is_empty() => StepLabel::text("Edited a file"),
                        None => StepLabel::with("Edit", file_name(title)),
                    }
                }
            };
            label.counts = diff_counts(&tool.output)
                .or_else(|| tool.input.as_deref().and_then(crate::file_cards::input_line_counts))
                .or_else(|| tool.input.as_deref().and_then(diff_counts));
            label
        }
        ToolKind::Search => {
            if let Some(pattern) = field("pattern") {
                // Glob patterns find files; Grep patterns search their text.
                let glob = title.starts_with("Find ")
                    || input.as_ref().is_some_and(|i| i.get("output_mode").is_none())
                        && looks_like_glob(&pattern);
                let verb = if glob { "Find" } else { "Search for" };
                StepLabel::with(verb, one_line(&pattern, MAX_SUBJECT))
            } else {
                match strip_verb(title, &["Search for ", "Find ", "Search "]) {
                    Some((verb, rest)) => {
                        StepLabel::with(verb.trim_end(), one_line(rest, MAX_SUBJECT))
                    }
                    None if title.is_empty() => StepLabel::text("Searched the code"),
                    None => StepLabel::with("Search", one_line(title, MAX_SUBJECT)),
                }
            }
        }
        ToolKind::Web => {
            if let Some(url) = field("url") {
                StepLabel::with("Fetch", host(&url))
            } else if let Some(query) = field("query") {
                StepLabel::with("Search the web for", one_line(&query, MAX_SUBJECT))
            } else {
                match strip_verb(title, &["Fetch ", "Search the web for "]) {
                    Some(("Fetch", rest)) => StepLabel::with("Fetch", host(rest)),
                    Some((verb, rest)) => {
                        StepLabel::with(verb.trim_end(), one_line(rest, MAX_SUBJECT))
                    }
                    None if title.is_empty() => StepLabel::text("Searched the web"),
                    None => StepLabel::text(one_line(title, MAX_SUBJECT)),
                }
            }
        }
        ToolKind::Mcp => {
            // "server: tool" from the adapters; "mcp__server__tool" raw.
            let raw = title.strip_prefix("mcp__").and_then(|rest| rest.split_once("__"));
            let pair = raw.or_else(|| title.split_once(": "));
            match pair {
                Some((server, name)) => {
                    // What happens is what `more_tools` calls.
                    let inner = (name == "more_tools")
                        .then(|| server_tool(title, tool.input.as_deref()))
                        .flatten();
                    let name = inner.as_ref().map_or(name, |(name, _)| name);
                    StepLabel::with(humanize(name), server.trim().to_owned())
                }
                None if title.is_empty() => StepLabel::text("Used a tool"),
                None => StepLabel::text(one_line(title, MAX_SUBJECT)),
            }
        }
        ToolKind::Other => {
            if input.as_ref().is_some_and(|i| i.get("todos").is_some()) {
                StepLabel::text("Updated the task list")
            } else if let Some(description) = field("description").filter(|_| title.is_empty()) {
                StepLabel::text(one_line(&description, MAX_SUBJECT))
            } else if title.is_empty() {
                StepLabel::text("Used a tool")
            } else if let Some(rest) = title.strip_prefix("mcp__") {
                match rest.split_once("__") {
                    Some((server, name)) => StepLabel::with(humanize(name), server.to_owned()),
                    None => StepLabel::text(humanize(rest)),
                }
            } else {
                StepLabel::text(one_line(title, MAX_SUBJECT))
            }
        }
    };
    if label.verb.trim().is_empty() && label.subject.is_none() {
        return StepLabel::text("Used a tool");
    }
    label
}

/// Verbs a command's description starts with ("Find newest log file and
/// show its tail"), turned into "-ing" words for the live line.
const VERBS: &[&str] = &[
    "add", "apply", "begin", "build", "check", "clean", "commit", "compare", "compile", "copy",
    "count", "create", "delete", "describe", "diff", "download", "edit", "export", "extract",
    "fetch", "filter", "find", "format", "generate", "get", "inspect", "install", "keep", "kill",
    "launch", "lint", "list", "listen", "look", "make", "mend", "move", "open", "print", "pull",
    "push", "query", "read", "rebuild", "remove", "rename", "restart", "run", "search", "set",
    "show", "sort", "start", "stop", "take", "test", "try", "update", "verify", "view", "wait",
    "write",
];

/// "Find newest log file and show its tail" → "Finding newest log file and
/// showing its tail": the description's verbs in the "-ing" form. Words
/// that are not known verbs stay as they are.
pub fn gerund_phrase(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut verb_next = true;
    for (ix, word) in text.split(' ').enumerate() {
        if ix > 0 {
            out.push(' ');
        }
        let lower = word.to_lowercase();
        if verb_next && VERBS.contains(&lower.as_str()) {
            let ing = gerund(&lower);
            let capital = word.chars().next().is_some_and(char::is_uppercase);
            if capital {
                let mut chars = ing.chars();
                out.extend(chars.next().map(|c| c.to_ascii_uppercase()));
                out.extend(chars);
            } else {
                out.push_str(&ing);
            }
        } else {
            out.push_str(word);
        }
        verb_next = matches!(lower.as_str(), "and" | "then" | "&");
    }
    out
}

fn gerund(verb: &str) -> String {
    match verb {
        "run" | "set" | "get" | "stop" | "commit" | "begin" => {
            let last = verb.chars().last().unwrap_or_default();
            format!("{verb}{last}ing")
        }
        _ if verb.ends_with('e') && !verb.ends_with("ee") => {
            format!("{}ing", &verb[..verb.len() - 1])
        }
        _ => format!("{verb}ing"),
    }
}

/// The present-tense words for the live line while the step runs
/// ("Reading hook.rs", "Finding newest log file").
pub fn running_text(tool: &ToolCall) -> String {
    let label = step_label(tool);
    if tool.kind == ToolKind::Bash && label.subject.is_none() {
        return gerund_phrase(&label.verb);
    }
    if crate::videos::is_step(tool) {
        let doing = gerund_phrase(&label.verb);
        return label.subject.map_or(doing.clone(), |subject| format!("{doing} {subject}"));
    }
    let verb = match label.verb.as_str() {
        "Read" => "Reading",
        "Edit" => "Editing",
        "Write" => "Writing",
        "Ran" => "Running",
        "Find" => "Finding",
        "Search for" => "Searching for",
        "Fetch" => "Fetching",
        "Search the web for" => "Searching the web for",
        "Create" => "Creating",
        "Delete" => "Deleting",
        "View" => "Viewing",
        other => other,
    };
    match label.subject {
        Some(subject) if label.verb == "Read" || label.verb == "Edit" || label.verb == "Write" => {
            format!("{verb} {}", file_name(&subject))
        }
        Some(subject) => format!("{verb} {subject}"),
        None => verb.to_string(),
    }
}

/// One line of a step's detail, coloured by what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailLine {
    Plain(String),
    Added(String),
    Removed(String),
    /// A diff's hunk header or file line, drawn faint.
    Meta(String),
}

impl DetailLine {
    pub fn text(&self) -> &str {
        match self {
            Self::Plain(t) | Self::Added(t) | Self::Removed(t) | Self::Meta(t) => t,
        }
    }
}

/// What an opened step shows above its output: the command for a shell
/// call, the lines changed for an edit, the arguments for anything else.
/// `None` when the label already says it all (a file read).
pub fn step_input(tool: &ToolCall) -> Option<(&'static str, Vec<DetailLine>)> {
    if let Some(given) = crate::videos::input(tool) {
        return Some(given);
    }
    let raw = tool.input.as_deref().map(str::trim).filter(|i| !i.is_empty())?;
    let object = input_object(Some(raw));
    let plain = |text: &str| -> Vec<DetailLine> {
        text.lines().map(|l| DetailLine::Plain(l.to_owned())).collect()
    };
    match (tool.kind, &object) {
        (ToolKind::Bash, Some(input)) => {
            let command = input.get("command").and_then(Value::as_str)?;
            Some(("Command", plain(command)))
        }
        (ToolKind::Bash, None) => Some(("Command", plain(raw))),
        (ToolKind::Read, _) => None,
        (ToolKind::Edit, Some(input)) => {
            let one = |edit: &serde_json::Map<String, Value>, out: &mut Vec<DetailLine>| {
                let text = |k: &str| edit.get(k).and_then(Value::as_str);
                if let (Some(old), Some(new)) = (text("old_string"), text("new_string")) {
                    out.extend(old.lines().map(|l| DetailLine::Removed(l.to_owned())));
                    out.extend(new.lines().map(|l| DetailLine::Added(l.to_owned())));
                    true
                } else {
                    false
                }
            };
            let mut lines = Vec::new();
            if !one(input, &mut lines) {
                if let Some(edits) = input.get("edits").and_then(Value::as_array) {
                    for edit in edits.iter().filter_map(Value::as_object) {
                        if !lines.is_empty() {
                            lines.push(DetailLine::Meta("⋯".into()));
                        }
                        one(edit, &mut lines);
                    }
                } else if let Some(content) = input.get("content").and_then(Value::as_str) {
                    lines.extend(content.lines().map(|l| DetailLine::Added(l.to_owned())));
                }
            }
            (!lines.is_empty()).then_some(("Changes", lines))
        }
        // Codex lists the changed paths; its diff comes as the output.
        (ToolKind::Edit, None) => None,
        (_, Some(input)) if input.is_empty() => None,
        (_, Some(_)) => {
            let value: Value = serde_json::from_str(raw).ok()?;
            let pretty = serde_json::to_string_pretty(&value).unwrap_or_else(|_| raw.to_owned());
            Some(("Input", plain(&pretty)))
        }
        (_, None) => Some(("Input", plain(raw))),
    }
}

/// What an opened step row draws above its output: never an edit's text
/// (the file opens in the side view instead), else [`step_input`].
pub fn shown_input(tool: &ToolCall) -> Option<(&'static str, Vec<DetailLine>)> {
    if tool.kind == ToolKind::Edit { None } else { step_input(tool) }
}

/// A step's output as lines; a unified diff is coloured. Pictures it gave
/// back stand beside the step, not as the names of files here.
pub fn output_lines(output: &str) -> Vec<DetailLine> {
    let diff = diff_counts(output).is_some();
    let picture = |line: &&str| line.starts_with(IMAGE_MARKER) && line.ends_with(']');
    output
        .trim_end()
        .lines()
        .filter(|line| !picture(line))
        .map(|line| {
            if !diff {
                DetailLine::Plain(line.to_owned())
            } else if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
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

/// The first `max` lines and how many more there are.
pub fn clip<T>(lines: &[T], max: usize) -> (&[T], usize) {
    if lines.len() <= max { (lines, 0) } else { (&lines[..max], lines.len() - max) }
}

/// The file or folder a call's input names.
pub(crate) fn input_path(tool: &ToolCall) -> Option<String> {
    let input = input_object(tool.input.as_deref())?;
    ["file_path", "filePath", "path", "notebook_path"]
        .iter()
        .find_map(|key| input.get(*key)?.as_str())
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
}

/// The tool input as a JSON object, when it is one.
fn input_object(input: Option<&str>) -> Option<serde_json::Map<String, Value>> {
    let input = input?.trim();
    if !input.starts_with('{') {
        return None;
    }
    match serde_json::from_str::<Value>(input).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// `title` without one of `verbs` at its start, and the verb it had.
fn strip_verb<'a>(title: &'a str, verbs: &[&'static str]) -> Option<(&'static str, &'a str)> {
    verbs.iter().find_map(|verb| {
        let rest = title.strip_prefix(verb)?.trim();
        (!rest.is_empty()).then_some((verb.trim_end(), rest))
    })
}

/// The last two components of a path ("src/hook.rs"), with forward slashes.
pub fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.trim().split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => path.trim().to_string(),
        [one] => (*one).to_string(),
        [.., dir, name] => format!("{dir}/{name}"),
    }
}

/// The first line of `text`, cut to `max` characters with an ellipsis (also
/// when more lines follow).
pub fn one_line(text: &str, max: usize) -> String {
    let mut lines = text.trim().lines();
    let line = lines.next().unwrap_or("").trim();
    let more = lines.next().is_some();
    if line.chars().count() <= max && !more {
        return line.to_string();
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// "example.com" from "https://example.com/a/b".
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if host.is_empty() { one_line(url, MAX_SUBJECT) } else { host.to_string() }
}

fn looks_like_glob(pattern: &str) -> bool {
    pattern.contains("**") || pattern.starts_with("*.") || pattern.contains("/*")
}

/// "read_page" → "Read page".
fn humanize(name: &str) -> String {
    let words = name.trim().replace(['_', '-'], " ");
    let mut chars = words.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::ToolState;

    fn call(kind: ToolKind, title: &str, input: Option<&str>) -> ToolCall {
        ToolCall {
            tool_call_id: "t".into(),
            kind,
            title: title.into(),
            input: input.map(str::to_owned),
            output: String::new(),
            state: ToolState::Ok,
        }
    }

    // Shapes as the Claude Code adapter sends them: the title from
    // `map::tool_title`, the input as compact JSON of the tool_use block.

    #[test]
    fn claude_bash_uses_its_description() {
        let tool = call(
            ToolKind::Bash,
            "ls -t ~/.claude/logs | head -1 | xargs tail -50",
            Some(
                r#"{"command":"ls -t ~/.claude/logs | head -1 | xargs tail -50","description":"Find newest log file and show its tail"}"#,
            ),
        );
        let label = step_label(&tool);
        assert_eq!(label.plain(), "Find newest log file and show its tail");
        assert_eq!(label.subject, None);

        // Without a description: the command's first line, cut.
        let long = format!("cargo test --workspace {}\necho done", "x".repeat(120));
        let tool = call(
            ToolKind::Bash,
            "cargo test…",
            Some(&serde_json::json!({ "command": long }).to_string()),
        );
        let label = step_label(&tool);
        assert_eq!(label.verb, "Ran");
        let subject = label.subject.unwrap();
        assert!(subject.starts_with("cargo test --workspace") && subject.ends_with('…'));
        assert_eq!(subject.chars().count(), MAX_SUBJECT);
    }

    #[test]
    fn claude_file_tools() {
        let read = call(
            ToolKind::Read,
            "Read D:\\proj\\src\\hook.rs",
            Some(r#"{"file_path":"D:\\proj\\src\\hook.rs"}"#),
        );
        assert_eq!(step_label(&read).plain(), "Read src/hook.rs");
        assert_eq!(running_text(&read), "Reading hook.rs");

        let edit = call(
            ToolKind::Edit,
            "Edit /home/me/proj/src/hook.rs",
            Some(
                r#"{"file_path":"/home/me/proj/src/hook.rs","old_string":"a\nb","new_string":"a\nb\nc\nd"}"#,
            ),
        );
        let label = step_label(&edit);
        assert_eq!((label.verb.as_str(), label.subject.as_deref()), ("Edit", Some("hook.rs")));
        assert_eq!(label.counts, Some((2, 0)), "the two shared lines left out");
        assert_eq!(running_text(&edit), "Editing hook.rs");

        let write = call(
            ToolKind::Edit,
            "Write C:/p/notes.md",
            Some(r#"{"file_path":"C:/p/notes.md","content":"one\ntwo\nthree"}"#),
        );
        let label = step_label(&write);
        assert_eq!(label.plain(), "Write notes.md");
        assert_eq!(label.counts, Some((3, 0)));

        let multi = call(
            ToolKind::Edit,
            "Edit a.rs",
            Some(
                r#"{"file_path":"a.rs","edits":[{"old_string":"x","new_string":"y"},{"old_string":"p","new_string":"q\nr"}]}"#,
            ),
        );
        assert_eq!(step_label(&multi).counts, Some((3, 2)));
    }

    #[test]
    fn claude_search_web_and_tasks() {
        let grep = call(
            ToolKind::Search,
            "Search for fn main",
            Some(r#"{"pattern":"fn main","output_mode":"content"}"#),
        );
        assert_eq!(step_label(&grep).plain(), "Search for fn main");
        let glob = call(ToolKind::Search, "Find **/*.rs", Some(r#"{"pattern":"**/*.rs"}"#));
        assert_eq!(step_label(&glob).plain(), "Find **/*.rs");
        assert_eq!(running_text(&glob), "Finding **/*.rs");

        let fetch = call(
            ToolKind::Web,
            "Fetch https://docs.rs/gpui/latest",
            Some(r#"{"url":"https://docs.rs/gpui/latest","prompt":"x"}"#),
        );
        assert_eq!(step_label(&fetch).plain(), "Fetch docs.rs");
        let search =
            call(ToolKind::Web, "Search the web for gpui list", Some(r#"{"query":"gpui list"}"#));
        assert_eq!(step_label(&search).plain(), "Search the web for gpui list");

        let todo = call(
            ToolKind::Other,
            "Update the plan",
            Some(r#"{"todos":[{"content":"a","status":"pending"}]}"#),
        );
        assert!(is_task_list_update(&todo));
        assert_eq!(step_label(&todo).plain(), "Updated the task list");
        assert!(!is_task_list_update(&search));

        let task =
            call(ToolKind::Other, "Add task: write docs", Some(r#"{"subject":"write docs"}"#));
        assert_eq!(step_label(&task).plain(), "Add task: write docs");
    }

    #[test]
    fn a_servers_tool_is_known_however_it_is_written() {
        let name = |title: &str, input: Option<&str>| server_tool(title, input).map(|(n, _)| n);
        for title in ["bhippi: mobile_tap", "mcp__bhippi__mobile_tap", "bhippi/mobile_tap (MCP)"] {
            assert_eq!(name(title, None).as_deref(), Some("mobile_tap"), "{title}");
        }
        let through = r#"{"name":"game_play","arguments":{"scene":"a"}}"#;
        let (used, given) = server_tool("bhippi: more_tools", Some(through)).unwrap();
        assert_eq!((used.as_str(), given["scene"].as_str()), ("game_play", Some("a")));
        let text = r#"{"name":"game_play","arguments":"{\"scene\":\"b\"}"}"#;
        assert_eq!(server_tool("bhippi: more_tools", Some(text)).unwrap().1["scene"], "b");
        // Only asking what it takes.
        let asks = Some(r#"{"name":"game_play"}"#);
        assert_eq!(name("bhippi: more_tools", asks).as_deref(), Some("more_tools"));
        assert_eq!(name("Mystery", None), None);

        let label = step_label(&call(ToolKind::Mcp, "bhippi: more_tools", Some(through)));
        assert_eq!(label.plain(), "Game play bhippi");
    }

    #[test]
    fn pictures_are_no_lines_of_output() {
        let out = output_lines("What changed:\n[image: C:\\x\\1.png]\nDone");
        assert_eq!(out.iter().map(DetailLine::text).collect::<Vec<_>>(), ["What changed:", "Done"]);
    }

    #[test]
    fn mcp_tools_name_the_server() {
        let mcp = call(ToolKind::Mcp, "bhippi: open_panel", Some("{}"));
        let label = step_label(&mcp);
        assert_eq!((label.verb.as_str(), label.subject.as_deref()), ("Open panel", Some("bhippi")));
        let raw = call(ToolKind::Other, "mcp__github__create_issue", None);
        assert_eq!(step_label(&raw).plain(), "Create issue github");
    }

    #[test]
    fn codex_shapes() {
        // commandExecution: the title is the command, the input the same.
        let cmd = call(ToolKind::Bash, "cargo build", Some("cargo build"));
        assert_eq!(step_label(&cmd).plain(), "Ran cargo build");
        assert_eq!(running_text(&cmd), "Running cargo build");
        // fileChange: "Create path", "Edit N files"; input is the paths.
        let create = call(ToolKind::Edit, "Create src/new.rs", Some("src/new.rs"));
        assert_eq!(step_label(&create).plain(), "Create new.rs");
        let many = call(ToolKind::Edit, "Edit 3 files", Some("a.rs\nb.rs\nc.rs"));
        assert_eq!(step_label(&many).plain(), "Edit 3 files");
        let image = call(ToolKind::Read, "View shot.png", None);
        assert_eq!(step_label(&image).plain(), "View shot.png");
    }

    #[test]
    fn never_blank() {
        // A call only seen through its end event (no start): empty title.
        for kind in [
            ToolKind::Bash,
            ToolKind::Edit,
            ToolKind::Read,
            ToolKind::Search,
            ToolKind::Web,
            ToolKind::Mcp,
            ToolKind::Other,
        ] {
            for input in [None, Some(""), Some("{}"), Some("[1,2]"), Some("not json")] {
                let label = step_label(&call(kind, "", input));
                assert!(!label.verb.trim().is_empty(), "{kind:?} {input:?}: {label:?}");
                assert!(!running_text(&call(kind, "   ", input)).trim().is_empty());
            }
        }
        // An unknown tool keeps its name.
        assert_eq!(step_label(&call(ToolKind::Other, "Mystery", Some("{}"))).plain(), "Mystery");
    }

    #[test]
    fn details_show_commands_and_changed_lines() {
        let bash =
            call(ToolKind::Bash, "ls", Some(r#"{"command":"ls -la\npwd","description":"List"}"#));
        let (label, lines) = step_input(&bash).unwrap();
        assert_eq!(label, "Command");
        assert_eq!(
            lines,
            vec![DetailLine::Plain("ls -la".into()), DetailLine::Plain("pwd".into())]
        );

        let edit = call(
            ToolKind::Edit,
            "Edit a.rs",
            Some(r#"{"file_path":"a.rs","old_string":"x","new_string":"y\nz"}"#),
        );
        let (label, lines) = step_input(&edit).unwrap();
        assert_eq!(label, "Changes");
        assert_eq!(
            lines,
            vec![
                DetailLine::Removed("x".into()),
                DetailLine::Added("y".into()),
                DetailLine::Added("z".into())
            ]
        );
        let read = call(ToolKind::Read, "Read a.rs", Some(r#"{"file_path":"a.rs"}"#));
        assert_eq!(step_input(&read), None);
        let mcp = call(ToolKind::Mcp, "s: t", Some(r#"{"a":1}"#));
        assert_eq!(step_input(&mcp).unwrap().1.len(), 3, "pretty JSON");
        assert_eq!(step_input(&call(ToolKind::Mcp, "s: t", Some("{}"))), None);

        let out = output_lines("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n same");
        assert_eq!(out[0], DetailLine::Meta("--- a/x".into()));
        assert_eq!(out[3], DetailLine::Removed("old".into()));
        assert_eq!(out[4], DetailLine::Added("new".into()));
        assert_eq!(out[5], DetailLine::Plain("same".into()));
        assert_eq!(output_lines("+ not a diff"), vec![DetailLine::Plain("+ not a diff".into())]);
        let (shown, more) = clip(&out, 4);
        assert_eq!((shown.len(), more), (4, 2));
    }

    #[test]
    fn descriptions_read_as_ongoing_work_while_running() {
        assert_eq!(
            gerund_phrase("Find newest log file and show its tail"),
            "Finding newest log file and showing its tail"
        );
        assert_eq!(gerund_phrase("Run the hook tests"), "Running the hook tests");
        assert_eq!(gerund_phrase("Remove build output"), "Removing build output");
        assert_eq!(gerund_phrase("Git status of the repo"), "Git status of the repo");
        let tool = call(
            ToolKind::Bash,
            "cargo test",
            Some(r#"{"command":"cargo test","description":"Check the build then commit"}"#),
        );
        assert_eq!(running_text(&tool), "Checking the build then committing");
        // The finished row keeps the agent's own words.
        assert_eq!(step_label(&tool).plain(), "Check the build then commit");
    }

    #[test]
    fn file_text_is_never_shown_inline() {
        let write = call(
            ToolKind::Edit,
            "Write todo.md",
            Some(r##"{"file_path":"todo.md","content":"# Todo\n- [ ] milk\n- [ ] bread"}"##),
        );
        assert!(step_input(&write).is_some(), "the input has the text");
        assert_eq!(shown_input(&write), None, "but the row never draws it");
        let edit = call(
            ToolKind::Edit,
            "Edit a.rs",
            Some(r#"{"file_path":"a.rs","old_string":"x","new_string":"y"}"#),
        );
        assert_eq!(shown_input(&edit), None);
        let bash = call(ToolKind::Bash, "ls", Some(r#"{"command":"ls"}"#));
        assert!(shown_input(&bash).is_some());
        // A permission request to write a file shows its card, not its JSON.
        let card = crate::file_cards::proposed_file(
            ToolKind::Edit,
            "Write todo.md",
            write.input.as_deref(),
        );
        assert!(card.is_some_and(|c| c.name() == "todo.md"));
    }

    #[test]
    fn paths_and_lines() {
        assert_eq!(short_path("C:\\a\\b\\c.rs"), "b/c.rs");
        assert_eq!(short_path("c.rs"), "c.rs");
        assert_eq!(one_line("a\nb", 10), "a…");
        assert_eq!(one_line("abc", 10), "abc");
        assert_eq!(host("https://example.com/x?y"), "example.com");
    }
}
