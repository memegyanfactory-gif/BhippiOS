//! Groups consecutive tool calls into one summary line, the way the
//! conversation shows them: "Ran 3 commands, edited **tests.rs** +3 −1".
//!
//! Pure data: no GPUI.

use bhippi_protocol::ToolKind;

use crate::steps::step_label;
use crate::transcript::{ToolCall, ToolState, TranscriptItem};
use crate::videos::{self, Counts};

/// Edited files named one by one before the line switches to "edited N files".
const MAX_NAMED_FILES: usize = 3;

/// A run of consecutive steps (tool calls and thinking blocks): `start..end`
/// indexes into the transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolGroup {
    pub start: usize,
    pub end: usize,
}

impl ToolGroup {
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.end == self.start
    }
}

/// Whether an item is a step of the agent's work that folds into one
/// activity line with its neighbours: a tool call or a thinking block.
pub fn is_step(item: &TranscriptItem) -> bool {
    // Bypass receipts remain in history but must not split a run of commands.
    matches!(item, TranscriptItem::Tool(_) | TranscriptItem::Thinking(_))
        || matches!(item, TranscriptItem::Approval(a)
            if a.rule.as_deref() == Some(bhippi_protocol::BYPASS_RULE)
                && a.state == crate::transcript::ApprovalState::Decided(bhippi_protocol::ApprovalDecision::AllowOnce))
}

/// The group the item at `ix` belongs to, if it is a step (a tool call or a
/// thinking block): the run of consecutive steps around it.
pub fn group_at(items: &[TranscriptItem], ix: usize) -> Option<ToolGroup> {
    if !items.get(ix).is_some_and(is_step) {
        return None;
    }
    let mut start = ix;
    while start > 0 && is_step(&items[start - 1]) {
        start -= 1;
    }
    let mut end = ix + 1;
    while items.get(end).is_some_and(is_step) {
        end += 1;
    }
    Some(ToolGroup { start, end })
}

/// Every group, in order.
pub fn tool_groups(items: &[TranscriptItem]) -> Vec<ToolGroup> {
    let mut groups = Vec::new();
    let mut ix = 0;
    while ix < items.len() {
        match group_at(items, ix) {
            Some(group) => {
                ix = group.end;
                groups.push(group);
            }
            None => ix += 1,
        }
    }
    groups
}

/// One piece of a summary line, styled by its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// A verb phrase, in the secondary colour ("Ran 3 commands").
    Text(String),
    /// A file name, in the primary colour and medium weight.
    File(String),
    /// Lines added, green.
    Added(usize),
    /// Lines removed, red.
    Removed(usize),
    /// How many calls failed, red.
    Failed(usize),
}

/// What a group of tool calls did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolSummary {
    pub commands: usize,
    pub reads: usize,
    pub searches: usize,
    pub fetches: usize,
    /// So often it looked at a video or listened to it, or had it checked.
    pub looks: usize,
    pub checks: usize,
    /// So often it went through the footage.
    pub finds: usize,
    /// The video it looked at last.
    pub video: Option<String>,
    pub other: usize,
    /// Edited files in first-seen order, with their line counts when known.
    pub edits: Vec<FileEdit>,
    pub failed: usize,
    /// The last call has not finished.
    pub running: bool,
    /// The file name when exactly one file was read.
    pub read_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdit {
    pub name: String,
    pub counts: Option<(usize, usize)>,
}

/// Counts what the calls did.
pub fn summarize<'a>(tools: impl IntoIterator<Item = &'a ToolCall>) -> ToolSummary {
    let mut summary = ToolSummary::default();
    let mut read_names = Vec::new();
    for tool in tools {
        match tool.kind {
            ToolKind::Bash => summary.commands += 1,
            ToolKind::Read => {
                summary.reads += 1;
                read_names.push(tool_file(tool));
            }
            ToolKind::Search => summary.searches += 1,
            ToolKind::Web => summary.fetches += 1,
            ToolKind::Edit => {
                let counts = diff_counts(&tool.output)
                    .or_else(|| tool.input.as_deref().and_then(diff_counts))
                    .or_else(|| {
                        tool.input.as_deref().and_then(crate::file_cards::input_line_counts)
                    });
                summary.edited(tool_file(tool), counts);
            }
            ToolKind::Mcp | ToolKind::Other => {
                if let Some(card) = videos::edited(tool) {
                    summary.edited(videos::name_of(&card), card.counts);
                } else {
                    let counts = videos::counts_as(tool);
                    if matches!(counts, Some(Counts::Look | Counts::Check)) {
                        summary.video = videos::about(tool).or(summary.video.take());
                    }
                    match counts {
                        Some(Counts::Look) => summary.looks += 1,
                        Some(Counts::Check) => summary.checks += 1,
                        Some(Counts::Find) => summary.finds += 1,
                        Some(Counts::Read) => {
                            summary.reads += 1;
                            read_names.push(step_label(tool).subject.unwrap_or_default());
                        }
                        Some(Counts::Other) | None => summary.other += 1,
                    }
                }
            }
        }
        if tool.state == ToolState::Failed {
            summary.failed += 1;
        }
        summary.running = tool.state == ToolState::Running;
    }
    if let [name] = read_names.as_slice()
        && !name.is_empty()
    {
        summary.read_name = Some(name.clone());
    }
    summary
}

impl ToolSummary {
    /// One more edit of a file; the lines of all of them are added up.
    fn edited(&mut self, name: String, counts: Option<(usize, usize)>) {
        match self.edits.iter_mut().find(|edit| edit.name == name) {
            Some(edit) => {
                edit.counts = match (edit.counts, counts) {
                    (Some((a, d)), Some((a2, d2))) => Some((a + a2, d + d2)),
                    (known, None) | (None, known) => known,
                }
            }
            None => self.edits.push(FileEdit { name, counts }),
        }
    }

    /// The line as styled pieces. The first verb is capitalized.
    pub fn spans(&self) -> Vec<Span> {
        let mut clauses: Vec<Vec<Span>> = Vec::new();
        let plural = |n: usize, one: &str, many: &str| {
            if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
        };
        let done = !self.running;
        let verb = |past: &'static str, present: &'static str| if done { past } else { present };
        if self.commands > 0 {
            clauses.push(vec![Span::Text(format!(
                "{} {}",
                verb("ran", "running"),
                plural(self.commands, "command", "commands")
            ))]);
        }
        if !self.edits.is_empty() {
            let mut clause = Vec::new();
            if self.edits.len() > MAX_NAMED_FILES {
                clause.push(Span::Text(format!(
                    "{} {} files",
                    verb("edited", "editing"),
                    self.edits.len()
                )));
                let known: Vec<_> = self.edits.iter().filter_map(|edit| edit.counts).collect();
                if !known.is_empty() {
                    let added = known.iter().map(|c| c.0).sum();
                    let removed = known.iter().map(|c| c.1).sum();
                    push_counts(&mut clause, (added, removed));
                }
            } else {
                clause.push(Span::Text(verb("edited", "editing").to_string()));
                for (ix, edit) in self.edits.iter().enumerate() {
                    if ix > 0 {
                        clause.push(Span::Text(",".into()));
                    }
                    clause.push(Span::File(edit.name.clone()));
                    if let Some(counts) = edit.counts {
                        push_counts(&mut clause, counts);
                    }
                }
            }
            clauses.push(clause);
        }
        if self.reads > 0 {
            let read = verb("read", "reading");
            clauses.push(match &self.read_name {
                Some(name) => vec![Span::Text(read.to_string()), Span::File(name.clone())],
                None => vec![Span::Text(format!("{read} {}", plural(self.reads, "file", "files")))],
            });
        }
        if self.searches > 0 {
            clauses.push(vec![Span::Text(format!(
                "{} {}",
                verb("searched for", "searching for"),
                plural(self.searches, "pattern", "patterns")
            ))]);
        }
        if self.fetches > 0 {
            clauses.push(vec![Span::Text(format!(
                "{} {}",
                verb("fetched", "fetching"),
                plural(self.fetches, "page", "pages")
            ))]);
        }
        if self.finds > 0 {
            let looked = verb("looked through", "looking through");
            clauses.push(vec![Span::Text(format!("{looked} the footage"))]);
        }
        // The video by its name, unless that was said already.
        let mut named =
            self.video.clone().filter(|v| !self.edits.iter().any(|edit| &edit.name == v));
        if self.looks > 0 {
            let often = match self.looks {
                1 => "once".to_string(),
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            let looked = verb("looked", "looking");
            clauses.push(match named.take() {
                Some(name) => {
                    let mut clause = vec![Span::Text(format!("{looked} at")), Span::File(name)];
                    if done && self.looks > 1 {
                        clause.push(Span::Text(often));
                    }
                    clause
                }
                None if done => vec![Span::Text(format!("{looked} {often}"))],
                None => vec![Span::Text(format!("{looked} at it"))],
            });
        }
        if self.checks > 0 {
            let checked = verb("checked", "checking");
            clauses.push(match named.take() {
                Some(name) => vec![Span::Text(checked.to_string()), Span::File(name)],
                None => vec![Span::Text(format!("{checked} it"))],
            });
        }
        if self.other > 0 {
            clauses.push(vec![Span::Text(format!(
                "{} {}",
                verb("used", "using"),
                plural(self.other, "tool", "tools")
            ))]);
        }
        let mut spans = Vec::new();
        for (ix, clause) in clauses.into_iter().enumerate() {
            if ix > 0
                && let Some(Span::Text(text)) = spans.last_mut()
            {
                text.push(',');
            } else if ix > 0 {
                spans.push(Span::Text(",".into()));
            }
            spans.extend(clause);
        }
        if let Some(Span::Text(first)) = spans.first_mut() {
            *first = capitalize(first);
        }
        if self.failed > 0 {
            spans.push(Span::Failed(self.failed));
        }
        spans
    }

    /// The line as plain text, e.g. for tests and tooltips.
    pub fn text(&self) -> String {
        self.layout().0
    }

    /// The line as text plus the byte range each span occupies in it, for
    /// drawing the spans in their own colours.
    pub fn layout(&self) -> (String, Vec<(std::ops::Range<usize>, Span)>) {
        let mut out = String::new();
        let mut ranges = Vec::new();
        for span in self.spans() {
            let piece = match &span {
                Span::Text(text) if text == "," => {
                    out.push(',');
                    continue;
                }
                Span::Text(text) => text.clone(),
                Span::File(name) => name.clone(),
                Span::Added(n) => format!("+{n}"),
                Span::Removed(n) => format!("\u{2212}{n}"),
                Span::Failed(n) => format!("· {n} failed"),
            };
            if !out.is_empty() {
                out.push(' ');
            }
            let start = out.len();
            out.push_str(&piece);
            ranges.push((start..out.len(), span));
        }
        (out, ranges)
    }
}

fn push_counts(clause: &mut Vec<Span>, (added, removed): (usize, usize)) {
    clause.push(Span::Added(added));
    if removed > 0 {
        clause.push(Span::Removed(removed));
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The file a call is about: the one its input names, else its title's
/// (some agents title every read just "read").
fn tool_file(tool: &ToolCall) -> String {
    crate::steps::input_path(tool).map_or_else(
        || file_name(&tool.title),
        |path| path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string(),
    )
}

/// The file name a tool title points at: the last path component, without a
/// leading verb such as "Edit ".
pub fn file_name(title: &str) -> String {
    let title = title.trim();
    let title = ["Edit ", "Write ", "Update ", "Read ", "Create "]
        .iter()
        .find_map(|verb| title.strip_prefix(verb))
        .unwrap_or(title);
    let path = title.split_whitespace().next().unwrap_or_default();
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// `(added, removed)` lines when `text` is a unified diff; `None` otherwise.
/// Lines added and removed by an edit tool's JSON input: Claude Code's
/// `old_string`/`new_string` (Edit), `edits` (MultiEdit) or `content` (Write).
pub fn input_counts(input: &str) -> Option<(usize, usize)> {
    let value: serde_json::Value = serde_json::from_str(input).ok()?;
    let lines = |key: &str, v: &serde_json::Value| {
        v.get(key).and_then(|s| s.as_str()).map(|s| s.lines().count())
    };
    let one = |v: &serde_json::Value| match (lines("new_string", v), lines("old_string", v)) {
        (Some(new), Some(old)) => Some((new, old)),
        _ => None,
    };
    if let Some(counts) = one(&value) {
        return Some(counts);
    }
    if let Some(edits) = value.get("edits").and_then(|e| e.as_array()) {
        return edits.iter().filter_map(one).reduce(|a, b| (a.0 + b.0, a.1 + b.1));
    }
    lines("content", &value).map(|added| (added, 0))
}

pub fn diff_counts(text: &str) -> Option<(usize, usize)> {
    let is_diff = text.lines().any(|line| {
        line.starts_with("@@") || line.starts_with("diff --git") || line.starts_with("+++ ")
    });
    if !is_diff {
        return None;
    }
    let mut counts = (0, 0);
    for line in text.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            counts.0 += 1;
        } else if line.starts_with('-') {
            counts.1 += 1;
        }
    }
    Some(counts)
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::AgentEvent;

    use super::*;
    use crate::transcript::Transcript;

    fn tool(kind: ToolKind, title: &str, output: &str, state: ToolState) -> ToolCall {
        ToolCall {
            tool_call_id: title.into(),
            kind,
            title: title.into(),
            input: None,
            output: output.into(),
            state,
        }
    }

    const DIFF: &str =
        "--- a/tests.rs\n+++ b/tests.rs\n@@ -1,3 +1,5 @@\n fn a() {}\n-old\n+new\n+more\n+again\n";

    #[test]
    fn bypass_receipts_do_not_split_commands_or_hide_pending_requests() {
        let start = |id: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: id.into(),
            input: None,
        };
        let ask = |id: &str| AgentEvent::ApprovalRequest {
            approval_id: id.into(),
            tool_call_id: None,
            kind: ToolKind::Bash,
            title: "Run".into(),
            detail: None,
        };
        let t = Transcript::from_events(&[
            start("a"),
            ask("1"),
            AgentEvent::ApprovalAutoAllowed {
                approval_id: "1".into(),
                rule: bhippi_protocol::BYPASS_RULE.into(),
            },
            start("b"),
            ask("2"),
        ]);
        assert_eq!(tool_groups(t.items()), [ToolGroup { start: 0, end: 3 }]);
        assert!(matches!(t.items()[1], TranscriptItem::Approval(_)));
        assert!(!is_step(&t.items()[3]));
    }

    #[test]
    fn groups_cover_consecutive_tools_only() {
        let start = |id: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: id.into(),
            input: None,
        };
        let t = Transcript::from_events(&[
            AgentEvent::UserMessage {
                message_id: "u".into(),
                text: "go".into(),
                files: Vec::new(),
            },
            start("a"),
            start("b"),
            AgentEvent::MessageDone { message_id: "m".into(), text: "ok".into() },
            start("c"),
        ]);
        let groups = tool_groups(t.items());
        assert_eq!(groups, vec![ToolGroup { start: 1, end: 3 }, ToolGroup { start: 4, end: 5 }]);
        assert_eq!(group_at(t.items(), 2), Some(ToolGroup { start: 1, end: 3 }));
        assert_eq!(group_at(t.items(), 0), None);
        assert_eq!(group_at(t.items(), 99), None);
        assert_eq!(groups[0].len(), 2);
    }

    #[test]
    fn commands_and_an_edit_with_a_diff() {
        let tools = [
            tool(ToolKind::Bash, "cargo test", "ok", ToolState::Ok),
            tool(ToolKind::Bash, "cargo fmt", "", ToolState::Ok),
            tool(ToolKind::Bash, "git status", "", ToolState::Ok),
            tool(ToolKind::Edit, "Edit crates/x/src/tests.rs", DIFF, ToolState::Ok),
        ];
        let summary = summarize(&tools);
        assert_eq!(summary.commands, 3);
        assert_eq!(summary.edits, vec![FileEdit { name: "tests.rs".into(), counts: Some((3, 1)) }]);
        assert_eq!(
            summary.spans(),
            vec![
                Span::Text("Ran 3 commands,".into()),
                Span::Text("edited".into()),
                Span::File("tests.rs".into()),
                Span::Added(3),
                Span::Removed(1),
            ]
        );
        assert_eq!(summary.text(), "Ran 3 commands, edited tests.rs +3 \u{2212}1");
    }

    #[test]
    fn counts_are_omitted_without_a_diff() {
        let tools = [tool(ToolKind::Edit, "src/main.rs", "Applied 1 edit", ToolState::Ok)];
        assert_eq!(summarize(&tools).text(), "Edited main.rs");
    }

    #[test]
    fn reads_searches_and_failures() {
        let tools = [
            tool(ToolKind::Read, "net/client.rs", "", ToolState::Ok),
            tool(ToolKind::Search, "retry", "", ToolState::Ok),
            tool(ToolKind::Search, "backoff", "", ToolState::Failed),
            tool(ToolKind::Mcp, "lookup", "", ToolState::Ok),
        ];
        let summary = summarize(&tools);
        assert_eq!(summary.failed, 1);
        assert_eq!(
            summary.text(),
            "Read client.rs, searched for 2 patterns, used 1 tool · 1 failed"
        );

        let two_reads = [
            tool(ToolKind::Read, "a.rs", "", ToolState::Ok),
            tool(ToolKind::Read, "b.rs", "", ToolState::Ok),
        ];
        assert_eq!(summarize(&two_reads).text(), "Read 2 files");
    }

    #[test]
    fn running_groups_use_the_present_tense() {
        let tools = [
            tool(ToolKind::Bash, "a", "", ToolState::Ok),
            tool(ToolKind::Bash, "b", "", ToolState::Running),
        ];
        let summary = summarize(&tools);
        assert!(summary.running);
        assert_eq!(summary.text(), "Running 2 commands");
    }

    #[test]
    fn many_edited_files_are_counted_and_repeats_merge() {
        let tools: Vec<ToolCall> = ["a.rs", "b.rs", "a.rs", "c.rs", "d.rs"]
            .iter()
            .map(|name| tool(ToolKind::Edit, name, DIFF, ToolState::Ok))
            .collect();
        let summary = summarize(&tools);
        assert_eq!(summary.edits.len(), 4);
        assert_eq!(summary.edits[0].counts, Some((6, 2)));
        assert_eq!(summary.text(), "Edited 4 files +15 \u{2212}5");

        let two: Vec<ToolCall> = ["x.rs", "y.rs"]
            .iter()
            .map(|name| tool(ToolKind::Edit, name, "", ToolState::Ok))
            .collect();
        assert_eq!(summarize(&two).text(), "Edited x.rs, y.rs");
    }

    #[test]
    fn diff_detection_and_file_names() {
        assert_eq!(diff_counts(DIFF), Some((3, 1)));
        assert_eq!(diff_counts("- a list item\n+ not a diff"), None);
        assert_eq!(diff_counts("@@ -1 +1 @@\n-a\n+b"), Some((1, 1)));
        assert_eq!(file_name("Edit crates\\ui\\lib.rs"), "lib.rs");
        assert_eq!(file_name("README.md"), "README.md");
        assert_eq!(file_name(""), "");
    }
}
