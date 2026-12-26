//! What Claude Code says about its background commands, in its own words:
//! the tool result of a `Bash` call sent to the background, the
//! `<task-notification>` block it queues when one ends, and the one-line
//! summary inside it. Pure text parsing, shared by the Claude adapter (to
//! end the task) and the UI (exit code, output file).
//!
//! Shapes, from Claude Code 2.1.3xx on this PC (its own session logs and
//! Bhippi's stored events, 2026-12-11):
//!
//! ```text
//! Command running in background with ID: b3en1lqit. Output is being written
//! to: C:\Users\…\tasks\b3en1lqit.output. You will be notified when it completes. …
//!
//! <task-notification>
//! <task-id>bcqcnmc0j</task-id>
//! <tool-use-id>toolu_01HN…</tool-use-id>
//! <output-file>C:\Users\…\tasks\bcqcnmc0j.output</output-file>
//! <status>completed</status>
//! <summary>Background command "Wait for …" completed (exit code 0)</summary>
//! </task-notification>
//! ```

/// A background command's start, from its tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundStart {
    /// The CLI's own task id ("b3en1lqit").
    pub task_id: String,
    /// The file its output goes to, when named.
    pub output_file: Option<String>,
}

/// The start of a background command, from its `Bash` tool result text.
pub fn background_start(text: &str) -> Option<BackgroundStart> {
    const ID: &str = "running in background with ID: ";
    let at = text.find(ID)? + ID.len();
    let task_id: String =
        text[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if task_id.is_empty() {
        return None;
    }
    Some(BackgroundStart { task_id, output_file: output_file(text) })
}

/// The output file a tool result or notification names: the path after
/// "Output is being written to: " (up to its `.output`), or inside
/// `<output-file>`. Only paths ending in `.output` count, so nothing else is
/// ever read as a task's output.
pub fn output_file(text: &str) -> Option<String> {
    if let Some(path) = tag(text, "output-file") {
        return path.ends_with(".output").then(|| path.to_owned());
    }
    const TO: &str = "Output is being written to: ";
    let at = text.find(TO)? + TO.len();
    let rest = &text[at..];
    let end = rest.find(".output")? + ".output".len();
    let path = rest[..end].trim();
    (!path.is_empty() && !path.contains('\n')).then(|| path.to_owned())
}

/// One `<task-notification>` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskNotification {
    pub task_id: Option<String>,
    pub tool_use_id: Option<String>,
    /// `completed`, `failed`, `killed`, `stopped`, … as the CLI wrote it.
    pub status: Option<String>,
    pub summary: Option<String>,
    /// What a monitor saw (`<event>`).
    pub event: Option<String>,
    pub output_file: Option<String>,
}

/// Every `<task-notification>` block in `text` (a queued user message may
/// hold several).
pub fn task_notifications(text: &str) -> Vec<TaskNotification> {
    const OPEN: &str = "<task-notification>";
    const CLOSE: &str = "</task-notification>";
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        let body = &rest[start + OPEN.len()..];
        let end = body.find(CLOSE).unwrap_or(body.len());
        let block = &body[..end];
        let field = |name| tag(block, name).map(str::to_owned);
        let note = TaskNotification {
            task_id: field("task-id"),
            tool_use_id: field("tool-use-id"),
            status: field("status"),
            summary: field("summary"),
            event: field("event"),
            output_file: output_file(block),
        };
        if note.task_id.is_some() || note.tool_use_id.is_some() {
            found.push(note);
        }
        rest = &body[end..];
    }
    found
}

/// The trimmed text of the first `<name>…</name>` in `text`.
fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let at = text.find(&open)? + open.len();
    let end = text[at..].find(&close)? + at;
    Some(text[at..end].trim()).filter(|s| !s.is_empty())
}

/// The exit code a summary reports: "… completed (exit code 0)",
/// "… failed with exit code 101".
pub fn exit_code(summary: &str) -> Option<i32> {
    const CODE: &str = "exit code ";
    let at = summary.rfind(CODE)? + CODE.len();
    let digits: String = summary[at..]
        .chars()
        .enumerate()
        .take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && *c == '-'))
        .map(|(_, c)| c)
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tool result of the owner's stuck "Push to main" command
    /// (2026-12-11, Bhippi's stored `tool-end`; user folder shortened).
    const STARTED: &str = "Command running in background with ID: b3en1lqit. Output is being written to: C:\\Users\\u\\AppData\\Local\\Temp\\claude\\14e47266d679ca98\\7512476f-6c25-43c3-9422-dee3b549dd43\\tasks\\b3en1lqit.output. You will be notified when it completes. To check interim output, use Read on that file path.";

    /// A queued notification from Claude Code's own session log on this PC.
    const NOTIFICATION: &str = "<task-notification>\n<task-id>bcqcnmc0j</task-id>\n<tool-use-id>toolu_01HNdHVCHVXpfaZZZWQV2nXQ</tool-use-id>\n<output-file>C:\\Users\\u\\AppData\\Local\\Temp\\claude\\db9ad6de014249b4\\65f54710\\tasks\\bcqcnmc0j.output</output-file>\n<status>completed</status>\n<summary>Background command \"Wait for the audio file\" completed (exit code 0)</summary>\n</task-notification>";

    #[test]
    fn a_background_start_names_the_cli_id_and_output_file() {
        let start = background_start(STARTED).expect("a start");
        assert_eq!(start.task_id, "b3en1lqit");
        assert_eq!(
            start.output_file.as_deref(),
            Some(
                "C:\\Users\\u\\AppData\\Local\\Temp\\claude\\14e47266d679ca98\\7512476f-6c25-43c3-9422-dee3b549dd43\\tasks\\b3en1lqit.output"
            )
        );
        assert_eq!(background_start("8 packets received"), None);
        assert_eq!(background_start("running in background with ID: ."), None);
        // Only `.output` files are ever named.
        assert_eq!(output_file("Output is being written to: C:\\secrets.txt. Done"), None);
    }

    #[test]
    fn notifications_are_read_from_queued_text() {
        let text = format!("{NOTIFICATION}\nRead the output file to retrieve the result.");
        let notes = task_notifications(&text);
        assert_eq!(notes.len(), 1);
        let note = &notes[0];
        assert_eq!(note.task_id.as_deref(), Some("bcqcnmc0j"));
        assert_eq!(note.tool_use_id.as_deref(), Some("toolu_01HNdHVCHVXpfaZZZWQV2nXQ"));
        assert_eq!(note.status.as_deref(), Some("completed"));
        assert!(note.output_file.as_deref().is_some_and(|p| p.ends_with("bcqcnmc0j.output")));
        assert_eq!(note.summary.as_deref().and_then(exit_code), Some(0));
        // Two in one message; none in plain text.
        let two = format!("{NOTIFICATION}{}", NOTIFICATION.replace("bcqcnmc0j", "b2"));
        assert_eq!(task_notifications(&two).len(), 2);
        assert!(task_notifications("<task-notification> arrives when it ends").is_empty());
    }

    #[test]
    fn exit_codes_from_summaries() {
        assert_eq!(exit_code("Background command \"x\" completed (exit code 0)"), Some(0));
        assert_eq!(exit_code("Background command \"x\" failed with exit code 101"), Some(101));
        assert_eq!(
            exit_code("Background command \"x\" was stopped after reaching its limit"),
            None
        );
    }
}
