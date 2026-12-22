//! The handoff brief: what a new chat needs to continue another chat's work,
//! built from the source chat's transcript and the files it changed.
//!
//! Pure functions over stored events; no agent is asked. The user edits the
//! result before it is sent, so it errs on the side of short and factual.

use bhippi_protocol::{AgentEvent, PlanItemStatus};

/// The first line of every brief; also how a brief is recognised later.
pub const BRIEF_TITLE: &str = "# Handoff from ";

const MAX_GOAL: usize = 600;
const MAX_REQUEST: usize = 300;
const MAX_SUMMARY: usize = 1_200;
const MAX_DECISIONS: usize = 5;
const MAX_FILES: usize = 40;

/// Where the brief's facts come from.
#[derive(Debug, Clone, Default)]
pub struct BriefInput<'a> {
    /// The source chat's planet name ("Mercury").
    pub source_name: &'a str,
    pub project_name: &'a str,
    /// The source chat's agent ("Claude").
    pub agent_name: &'a str,
    /// The worktree branch the new chat continues on, if any.
    pub branch: Option<&'a str>,
    /// The source chat's stored events, oldest first.
    pub events: &'a [AgentEvent],
    /// Changed files from git, relative to the chat's folder.
    pub changed_files: &'a [String],
    /// What the user added in the handoff dialog.
    pub note: Option<&'a str>,
}

/// The facts a brief is made of, before formatting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BriefParts {
    /// The chat's first request (or the goal of the brief it started from).
    pub goal: Option<String>,
    /// The user's latest requests after the first, oldest first (at most 3).
    pub recent_requests: Vec<String>,
    /// The agent's last reply: where the work stands.
    pub last_reply: Option<String>,
    /// Sentences from the agent's replies that record a decision.
    pub decisions: Vec<String>,
    /// Plan items not yet done, from the latest plan.
    pub open_tasks: Vec<String>,
    /// Plan items already done.
    pub done_tasks: Vec<String>,
    /// Changed files: git's list first, then files the agent reported editing.
    pub files: Vec<String>,
}

/// Collects the facts for a brief from a transcript and git's changed files.
pub fn brief_parts(events: &[AgentEvent], changed_files: &[String]) -> BriefParts {
    let mut parts = BriefParts::default();
    let mut requests: Vec<&str> = Vec::new();
    let mut replies: Vec<&str> = Vec::new();
    let mut plan = None;
    let mut reported_files: Vec<&str> = Vec::new();
    for event in events {
        match event {
            AgentEvent::UserMessage { text, .. } => requests.push(text),
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => replies.push(text),
            AgentEvent::PlanUpdate { items } => plan = Some(items),
            AgentEvent::FileChanged { path, .. } => reported_files.push(path),
            _ => {}
        }
    }

    if let Some(first) = requests.first() {
        let goal = goal_of_brief(first).unwrap_or(first);
        parts.goal = Some(clip(&one_paragraph(goal), MAX_GOAL)).filter(|g| !g.is_empty());
    }
    let later = requests.get(1..).unwrap_or_default();
    parts.recent_requests = later[later.len().saturating_sub(3)..]
        .iter()
        .map(|r| clip(&one_paragraph(r), MAX_REQUEST))
        .filter(|r| !r.is_empty())
        .collect();
    parts.last_reply = replies.last().map(|r| clip(r.trim(), MAX_SUMMARY));
    for reply in &replies {
        for sentence in sentences(reply) {
            if is_decision(&sentence) && !parts.decisions.contains(&sentence) {
                parts.decisions.push(sentence);
            }
        }
    }
    let keep = parts.decisions.len().saturating_sub(MAX_DECISIONS);
    parts.decisions.drain(..keep);
    if let Some(items) = plan {
        for item in items {
            let content = one_paragraph(&item.content);
            match item.status {
                PlanItemStatus::Completed => parts.done_tasks.push(content),
                PlanItemStatus::Pending | PlanItemStatus::InProgress => {
                    parts.open_tasks.push(content)
                }
            }
        }
    }
    for file in changed_files.iter().map(String::as_str).chain(reported_files) {
        let file = file.replace('\\', "/");
        if !file.is_empty() && !parts.files.contains(&file) {
            parts.files.push(file);
        }
    }
    parts.files.truncate(MAX_FILES);
    parts
}

/// The brief, in markdown, ready for the user to edit.
pub fn build_brief(input: &BriefInput<'_>) -> String {
    let parts = brief_parts(input.events, input.changed_files);
    let mut out = format!("{BRIEF_TITLE}{}", input.source_name);
    let context: Vec<&str> =
        [input.agent_name, input.project_name].into_iter().filter(|s| !s.is_empty()).collect();
    if !context.is_empty() {
        out.push_str(&format!(" ({})", context.join(" · ")));
    }
    out.push_str(
        "\n\nYou are taking over work another agent started. Read this brief, check the \
         files it names, then continue. Ask if something here does not match what you find.\n",
    );

    section(&mut out, "Goal", parts.goal.as_deref().unwrap_or("(not stated in the chat)"));
    if let Some(note) = input.note.map(str::trim).filter(|n| !n.is_empty()) {
        section(&mut out, "Note from the user", note);
    }
    if !parts.recent_requests.is_empty() {
        section(&mut out, "Latest requests", &bullets(&parts.recent_requests));
    }
    if let Some(reply) = &parts.last_reply {
        section(&mut out, "Where it stands (the last reply)", &quote(reply));
    }
    if !parts.decisions.is_empty() {
        section(&mut out, "Decisions made", &bullets(&parts.decisions));
    }
    if !parts.done_tasks.is_empty() || !parts.open_tasks.is_empty() {
        let mut tasks: Vec<String> =
            parts.done_tasks.iter().map(|t| format!("- [x] {t}")).collect();
        tasks.extend(parts.open_tasks.iter().map(|t| format!("- [ ] {t}")));
        section(&mut out, "Tasks", &tasks.join("\n"));
    }
    if !parts.files.is_empty() {
        let files: Vec<String> = parts.files.iter().map(|f| format!("`{f}`")).collect();
        section(&mut out, "Changed files", &bullets(&files));
    }
    let workspace = match input.branch {
        Some(branch) => format!(
            "You work in the same folder on branch `{branch}`; the changes above are already there."
        ),
        None => "You work in the same project folder; the changes above are already there.".into(),
    };
    section(&mut out, "Where you work", &workspace);
    section(
        &mut out,
        "How to verify",
        "Run the project's build and tests before and after your changes, and say what you ran.",
    );
    out
}

/// The first message of a fresh session in a chat that already has a
/// conversation the new session cannot resume (the chat was switched to
/// another agent, e.g. because its own is not available): a short summary of
/// the earlier conversation, then `request`. Interrupted requests count too.
pub fn earlier_conversation_message(history: &[AgentEvent], request: &str) -> Option<String> {
    let answered = history
        .iter()
        .any(|e| matches!(e, AgentEvent::MessageDone { text, .. } if !text.trim().is_empty()));
    if !answered && !history.iter().any(|e| matches!(e, AgentEvent::UserMessage { text, .. } if !text.trim().is_empty() && text != request)) {
        return None;
    }
    let mut parts = brief_parts(history, &[]);
    // Preserve the order of recent exchanges, including intermediate decisions
    // and the ends of long requests. The caller filters clears and rewinds.
    let mut recent = Vec::new();
    for event in history.iter().rev() {
        let (role, text) = match event {
            AgentEvent::UserMessage { text, .. } => ("User", text),
            AgentEvent::MessageDone { text, .. } => ("Assistant", text),
            _ => continue,
        };
        if text.trim().is_empty() || (recent.is_empty() && role == "User" && text == request) {
            continue;
        }
        let mut excerpt: String = text.chars().take(4000).collect();
        if excerpt.len() < text.len() {
            let tail = text.char_indices().rev().nth(1499).map_or(0, |(i, _)| i);
            if tail > excerpt.len() {
                excerpt.push_str(" … ");
                excerpt.push_str(&text[tail..]);
            } else {
                excerpt.clone_from(text);
            }
        }
        recent.push(format!("{role}: {}", quote(&excerpt)));
        if recent.len() == 16 {
            break;
        }
    }
    recent.reverse();
    // Keep unbounded plan text and long absolute paths out of the switch prefix.
    // The user's new request is always appended intact.
    parts.open_tasks.truncate(8);
    for title in &mut parts.open_tasks {
        *title = clip(title, 140);
    }
    parts.files.truncate(12);
    parts.files.retain(|path| path.chars().count() <= 180);
    let mut out = String::from(
        "[Continuing an earlier conversation]\n\
         This chat started in an earlier session (possibly with another agent) that cannot be \
         resumed here. Here is a short summary of it, for context only. Work already done in \
         the project files is still there; check before repeating it.\n",
    );
    if let Some(goal) = &parts.goal {
        section(&mut out, "Goal", goal);
    }
    let recent = recent.join("\n\n");
    let earlier: Vec<_> = parts
        .decisions
        .iter()
        .filter(|decision| !recent.contains(decision.as_str()))
        .map(|decision| clip(decision, 240))
        .collect();
    if !earlier.is_empty() {
        section(&mut out, "Earlier decisions", &bullets(&earlier));
    }
    section(&mut out, "Recent conversation (context only)", &recent);
    if !parts.open_tasks.is_empty() {
        section(&mut out, "Open tasks", &bullets(&parts.open_tasks));
    }
    if !parts.files.is_empty() {
        let files: Vec<String> = parts.files.iter().map(|f| format!("`{f}`")).collect();
        section(&mut out, "Files it changed", &bullets(&files));
    }
    out.push_str("\n---\n\nThe user's message:\n\n");
    out.push_str(request);
    Some(out)
}

/// The one-off message that asks a chat's own agent to write its handoff brief.
pub fn agent_brief_prompt(source_name: &str, note: Option<&str>) -> String {
    let mut prompt = format!(
        "Bhippi: the user is handing this chat's work to another agent. Write the handoff \
         brief for that agent now, from what you know of this conversation and the code. Reply \
         with the brief only, in markdown, starting with the line \"{BRIEF_TITLE}{source_name}\" \
         and then these sections: ## Goal, ## Done, ## Left to do, ## Key files, ## Decisions, \
         ## How to verify. Be short and factual. Do not change any files for this."
    );
    if let Some(note) = note.map(str::trim).filter(|n| !n.is_empty()) {
        prompt.push_str(&format!("\n\nThe user's note for the next agent: {note}"));
    }
    prompt
}

/// The brief from an agent's reply to [`agent_brief_prompt`]: given the
/// title if it left it out, with the changed files git sees (and the user's
/// note) added when the reply does not list them. `None` for an empty reply.
pub fn finish_agent_brief(
    reply: &str,
    source_name: &str,
    changed_files: &[String],
    note: Option<&str>,
) -> Option<String> {
    let reply = reply.trim();
    if reply.is_empty() {
        return None;
    }
    let mut brief = if reply.starts_with(BRIEF_TITLE) {
        reply.to_string()
    } else {
        format!("{BRIEF_TITLE}{source_name}\n\n{reply}")
    };
    if !changed_files.is_empty() && !brief.contains("## Changed files") {
        let files: Vec<String> = changed_files.iter().take(MAX_FILES).cloned().collect();
        section(&mut brief, "Changed files", &bullets(&files));
    }
    if let Some(note) = note.map(str::trim).filter(|n| !n.is_empty())
        && !brief.contains(note)
    {
        section(&mut brief, "Note from the user", note);
    }
    Some(brief.trim_end().to_string())
}

/// The longest report summary, in characters.
const MAX_REPORT: usize = 180;

/// The first lines of a reply, for the report card in the source chat:
/// markdown marks and code dropped, at most two lines and about 180 characters.
pub fn report_summary(reply: &str) -> String {
    let mut lines = Vec::new();
    let mut in_code = false;
    for line in reply.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        let plain = trimmed.trim_start_matches(['#', '>', '-', '*', ' ']).replace("**", "");
        let plain = plain.replace('`', "");
        if in_code || plain.trim().is_empty() {
            continue;
        }
        lines.push(one_paragraph(&plain));
        if lines.len() == 2 {
            break;
        }
    }
    clip(&lines.join(" "), MAX_REPORT)
}

/// What the report card says: "Venus finished: …".
pub fn report_text(chat_name: &str, summary: &str, ok: bool) -> String {
    match (ok, summary.trim()) {
        (false, "") => format!("{chat_name} stopped with an error."),
        (false, summary) => format!("{chat_name} stopped with an error: {summary}"),
        (true, "") => format!("{chat_name} finished without a reply."),
        (true, summary) => format!("{chat_name} finished: {summary}"),
    }
}

/// The goal section of a message that is itself a brief.
fn goal_of_brief(text: &str) -> Option<&str> {
    if !text.starts_with(BRIEF_TITLE) {
        return None;
    }
    let start = text.find("## Goal\n")? + "## Goal\n".len();
    let rest = &text[start..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    Some(rest[..end].trim())
}

fn section(out: &mut String, title: &str, body: &str) {
    out.push_str(&format!("\n## {title}\n{}\n", body.trim_end()));
}

fn bullets(items: &[String]) -> String {
    items.iter().map(|i| format!("- {i}")).collect::<Vec<_>>().join("\n")
}

fn quote(text: &str) -> String {
    text.lines()
        .map(|l| if l.is_empty() { ">".into() } else { format!("> {l}") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whitespace runs folded into single spaces.
fn one_paragraph(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max` characters, cut at a word with "…" when shortened.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let cut = cut.rfind(char::is_whitespace).map_or(cut.as_str(), |i| &cut[..i]);
    format!("{}…", cut.trim_end())
}

/// Plain sentences of a markdown reply (code blocks skipped).
fn sentences(text: &str) -> Vec<String> {
    let mut prose = String::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if !in_code {
            let line = line.trim().trim_start_matches(['#', '>', '-', '*', ' ']);
            prose.push_str(line);
            prose.push(' ');
        }
    }
    prose
        .split_inclusive(['.', '!', '?'])
        .map(|s| one_paragraph(&s.replace("**", "").replace('`', "")))
        .filter(|s| s.len() > 8)
        .collect()
}

fn is_decision(sentence: &str) -> bool {
    const MARKERS: [&str; 9] = [
        "decided",
        "decision",
        "i'll use",
        "we'll use",
        "going with",
        "chose ",
        "instead of",
        "settled on",
        "opted",
    ];
    let lower = sentence.to_lowercase();
    sentence.len() <= 280 && MARKERS.iter().any(|m| lower.contains(m))
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{FileChange, PlanItem};

    use super::*;

    #[test]
    fn report_text_reads_naturally() {
        assert_eq!(
            report_text("Venus", "Added the page.", true),
            "Venus finished: Added the page."
        );
        assert_eq!(report_text("Venus", " ", true), "Venus finished without a reply.");
        assert_eq!(report_text("Mars", "", false), "Mars stopped with an error.");
        assert_eq!(report_text("Mars", "no auth", false), "Mars stopped with an error: no auth");
    }

    #[test]
    fn report_summary_keeps_the_first_lines() {
        let reply = "## Done\n\nI added **checkout** to `shop.rs`.\n```rust\nfn x() {}\n```\n- tests pass\n- third";
        assert_eq!(report_summary(reply), "Done I added checkout to shop.rs.");
        let long = "word ".repeat(100);
        let summary = report_summary(&long);
        assert!(summary.ends_with('…') && summary.chars().count() <= MAX_REPORT + 1, "{summary}");
        assert_eq!(report_summary("  \n\n"), "");
    }

    #[test]
    fn an_agent_brief_gets_its_title_files_and_note() {
        let files = vec!["src/a.rs".to_string()];
        let brief =
            finish_agent_brief("## Goal\nShip it", "Sun", &files, Some("Use SQLite")).unwrap();
        assert!(brief.starts_with("# Handoff from Sun\n\n## Goal\nShip it"), "{brief}");
        assert!(brief.contains("## Changed files\n- src/a.rs"), "{brief}");
        assert!(brief.ends_with("## Note from the user\nUse SQLite"), "{brief}");
        let own = "# Handoff from Sun\n## Goal\nx\n## Changed files\n- b.rs";
        assert_eq!(finish_agent_brief(own, "Sun", &files, None).unwrap(), own);
        assert_eq!(finish_agent_brief("  ", "Sun", &files, None), None);
        let prompt = agent_brief_prompt("Sun", Some("be quick"));
        assert!(prompt.contains("# Handoff from Sun") && prompt.contains("## How to verify"));
        assert!(prompt.ends_with("The user's note for the next agent: be quick"));
    }

    fn user(text: &str) -> AgentEvent {
        AgentEvent::UserMessage { message_id: "u".into(), text: text.into(), files: Vec::new() }
    }

    fn reply(text: &str) -> AgentEvent {
        AgentEvent::MessageDone { message_id: "m".into(), text: text.into() }
    }

    #[test]
    fn switch_keeps_interrupted_requests_and_intermediate_decisions() {
        let long = format!("{} keep the final constraint", "界".repeat(3000));
        let prefix = earlier_conversation_message(&[user(&long)], "continue").unwrap();
        assert!(prefix.contains("keep the final constraint"));
        let history = [user("build"), reply("use SQLite"), user("ok"), reply("done")];
        let prefix = earlier_conversation_message(&history, "continue").unwrap();
        assert!(prefix.contains("use SQLite"));
        assert!(prefix.ends_with("continue"));
        let mut history =
            vec![user("build"), reply("I decided to use rusqlite instead of diesel.")];
        for _ in 0..4 {
            history.extend([user("check"), reply("ok")]);
        }
        assert!(earlier_conversation_message(&history, "more").unwrap().contains("rusqlite"));
    }

    fn transcript() -> Vec<AgentEvent> {
        vec![
            user("Build an invoice tracker\nwith a SQLite backend."),
            reply("I decided to use rusqlite instead of diesel. The schema is in `db.rs`."),
            user("Add a CSV export"),
            AgentEvent::PlanUpdate {
                items: vec![
                    PlanItem {
                        content: "Schema".into(),
                        status: PlanItemStatus::Completed,
                        active_form: None,
                    },
                    PlanItem {
                        content: "CSV export".into(),
                        status: PlanItemStatus::InProgress,
                        active_form: None,
                    },
                    PlanItem {
                        content: "Tests".into(),
                        status: PlanItemStatus::Pending,
                        active_form: None,
                    },
                ],
            },
            AgentEvent::FileChanged { path: "src\\export.rs".into(), change: FileChange::Created },
            user("Also make the dates ISO 8601"),
            reply("Export works.\n\n```rust\nfn main() {}\n```\nDates are next."),
            AgentEvent::Status { status: bhippi_protocol::ChatStatus::Idle },
        ]
    }

    #[test]
    fn parts_come_from_the_transcript_and_git() {
        let parts = brief_parts(&transcript(), &["src/db.rs".into(), "src/export.rs".into()]);
        assert_eq!(parts.goal.as_deref(), Some("Build an invoice tracker with a SQLite backend."));
        assert_eq!(parts.recent_requests, ["Add a CSV export", "Also make the dates ISO 8601"]);
        assert!(parts.last_reply.as_deref().unwrap().starts_with("Export works."));
        assert_eq!(parts.decisions, ["I decided to use rusqlite instead of diesel."]);
        assert_eq!(parts.done_tasks, ["Schema"]);
        assert_eq!(parts.open_tasks, ["CSV export", "Tests"]);
        // Git's list first; the agent's report is folded in without duplicates.
        assert_eq!(parts.files, ["src/db.rs", "src/export.rs"]);
    }

    #[test]
    fn the_brief_has_every_section_in_order() {
        let changed = ["src/db.rs".to_string()];
        let brief = build_brief(&BriefInput {
            source_name: "Mercury",
            project_name: "Invoices",
            agent_name: "Claude",
            branch: Some("bhippi/mercury"),
            events: &transcript(),
            changed_files: &changed,
            note: Some("  Keep the API stable.  "),
        });
        assert!(brief.starts_with("# Handoff from Mercury (Claude · Invoices)\n"), "{brief}");
        let order = [
            "## Goal\nBuild an invoice tracker",
            "## Note from the user\nKeep the API stable.",
            "## Latest requests\n- Add a CSV export\n- Also make the dates ISO 8601",
            "## Where it stands (the last reply)\n> Export works.",
            "## Decisions made\n- I decided to use rusqlite",
            "## Tasks\n- [x] Schema\n- [ ] CSV export\n- [ ] Tests",
            "## Changed files\n- `src/db.rs`\n- `src/export.rs`",
            "## Where you work\nYou work in the same folder on branch `bhippi/mercury`",
            "## How to verify",
        ];
        let mut at = 0;
        for part in order {
            let found = brief[at..].find(part).unwrap_or_else(|| panic!("{part:?} in {brief}"));
            at += found + part.len();
        }
    }

    #[test]
    fn an_empty_chat_still_gives_a_usable_brief() {
        let brief = build_brief(&BriefInput { source_name: "Sun", ..Default::default() });
        assert!(brief.starts_with("# Handoff from Sun\n"));
        assert!(brief.contains("## Goal\n(not stated in the chat)"));
        assert!(!brief.contains("## Tasks") && !brief.contains("## Changed files"));
        assert!(brief.contains("same project folder"));
    }

    #[test]
    fn a_chat_started_by_a_brief_keeps_the_original_goal() {
        let first = build_brief(&BriefInput {
            source_name: "Mercury",
            events: &[user("Write the parser")],
            ..Default::default()
        });
        let parts = brief_parts(&[user(&first), reply("Done.")], &[]);
        assert_eq!(parts.goal.as_deref(), Some("Write the parser"));
    }

    #[test]
    fn long_text_is_clipped_at_a_word() {
        let long = "word ".repeat(400);
        let parts = brief_parts(&[user(&long)], &[]);
        let goal = parts.goal.unwrap();
        assert!(goal.chars().count() <= MAX_GOAL + 1 && goal.ends_with("word…"), "{goal}");
    }
}
