//! Landing gates (harness plan H2): after a turn, code checks what the agent
//! says it did. No model call; every check is deterministic.
//!
//! - **Files**: files the reply says it created or changed exist.
//! - **Build**: for Rust projects, `cargo check` on the crates the turn
//!   touched (setting [`CARGO_CHECK_KEY`]; `auto` skips it on battery and
//!   in folders never built, so it stays quick).
//! - **Plan boxes**: a box ticked (`- [x]`) in a markdown file during the turn
//!   carries evidence text after it (AGENTS.md rule 2).
//! - **Claims**: a reply that says it took a screenshot or ran the tests has a
//!   tool call in the turn that did.
//!
//! The result is one [`AgentEvent::LandingCheck`] on the turn. A failed check
//! sends the agent one follow-up starting with [`FOLLOW_UP_TAG`]; a turn that
//! answers such a follow-up never sends another, so it happens at most once.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use bhippi_protocol::{AgentEvent, ChatStatus, FileChange, LandingItem, LandingKind, ToolKind};

/// `on` (default) or `off`: landing checks after turns.
pub const ENABLED_KEY: &str = "landing.enabled";
/// `on` (default) or `off`: a failed check sends the agent one follow-up.
pub const FOLLOW_UP_KEY: &str = "landing.follow-up";
/// `auto` (default), `on` or `off`: `cargo check` on touched crates.
pub const CARGO_CHECK_KEY: &str = "landing.cargo-check";
/// The start of the follow-up message.
pub const FOLLOW_UP_TAG: &str = "[Landing check]";
/// The longest a `cargo check` may run.
const CARGO_TIMEOUT: Duration = Duration::from_secs(300);
/// Error lines of a failed build quoted in the detail.
const BUILD_LINES: usize = 3;

/// When `cargo check` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoCheck {
    /// On mains power, and only in a workspace that has been built before.
    Auto,
    On,
    Off,
}

impl CargoCheck {
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("on") => Self::On,
            Some("off") => Self::Off,
            _ => Self::Auto,
        }
    }
}

/// What a turn did, read from its events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnFacts {
    /// The message that started the turn.
    pub request: String,
    /// The turn's last finished reply.
    pub reply: String,
    /// Files written or edited (from `FileChanged` and edit tools).
    pub edited: Vec<String>,
    /// Files the turn deleted.
    pub deleted: Vec<String>,
    /// Lines edit tools added and removed, per file (path, added, removed).
    pub edits: Vec<(String, Vec<String>, Vec<String>)>,
    /// Every tool call's title and input, lower case (subagents' included).
    pub tools: Vec<String>,
    /// A status answer repeated a test result supported by the previous work.
    pub earlier_tests: bool,
}

impl TurnFacts {
    /// The turn answers a landing follow-up: it must not send another.
    pub fn is_follow_up(&self) -> bool {
        self.request.trim_start().starts_with(FOLLOW_UP_TAG)
    }
}

/// The events of the turn that just ended: everything after the turn that
/// ended before it (the last event may be the ending status itself).
pub fn last_turn(events: &[AgentEvent]) -> &[AgentEvent] {
    let settled = |e: &AgentEvent| {
        matches!(
            e,
            AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error }
                | AgentEvent::TurnInterrupted
        )
    };
    let mut end = events.len();
    while end > 0 && settled(&events[end - 1]) {
        end -= 1;
        // The user stopped it: nothing claimed is final.
        if matches!(events[end], AgentEvent::TurnInterrupted) {
            return &[];
        }
    }
    let start = events[..end].iter().rposition(settled).map_or(0, |i| i + 1);
    &events[start..end]
}

/// Reads what a turn did from its events.
pub fn facts(turn: &[AgentEvent]) -> TurnFacts {
    let mut facts = TurnFacts::default();
    // Edit tools by call id: their input, and whether their edits are known.
    let mut edit_tools: Vec<(String, Option<String>, bool)> = Vec::new();
    for event in turn {
        observe(event, &mut facts, &mut edit_tools);
    }
    for (_, input, known) in edit_tools {
        if !known && let Some(input) = input {
            facts.edits.extend(json_edits(&input));
        }
    }
    for (path, _, _) in &facts.edits {
        push_unique(&mut facts.edited, path);
    }
    facts.edits.retain(|(_, added, removed)| !added.is_empty() || !removed.is_empty());
    facts
}

fn observe(
    event: &AgentEvent,
    facts: &mut TurnFacts,
    edit_tools: &mut Vec<(String, Option<String>, bool)>,
) {
    match event {
        AgentEvent::UserMessage { text, .. } if facts.request.is_empty() => {
            facts.request = text.clone();
        }
        AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => {
            facts.reply = text.clone();
        }
        AgentEvent::FileChanged { path, change } => match change {
            FileChange::Deleted => push_unique(&mut facts.deleted, path),
            _ => push_unique(&mut facts.edited, path),
        },
        AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
            let input_text = input.as_deref().unwrap_or("");
            facts.tools.push(format!("{title}\n{input_text}").to_lowercase());
            if *kind == ToolKind::Edit {
                edit_tools.push((tool_call_id.clone(), input.clone(), false));
            }
        }
        AgentEvent::ToolEnd { tool_call_id, output, .. } => {
            let Some((_, input, known)) =
                edit_tools.iter_mut().find(|(id, _, known)| id == tool_call_id && !*known)
            else {
                return;
            };
            // Claude's edits are in their JSON input; Codex's file changes
            // in the output ("path\n<unified diff>").
            let mut edits = input.as_deref().map(json_edits).unwrap_or_default();
            if edits.is_empty() {
                edits = output.as_deref().map(patch_edits).unwrap_or_default();
            }
            *known = true;
            facts.edits.extend(edits);
        }
        AgentEvent::TaskEvent { event, .. } => {
            if let AgentEvent::ToolStart { title, input, .. } = event.as_ref() {
                let input_text = input.as_deref().unwrap_or("");
                facts.tools.push(format!("{title}\n{input_text}").to_lowercase());
            }
        }
        _ => {}
    }
}

fn push_unique(list: &mut Vec<String>, item: &str) {
    if !list.iter().any(|x| x == item) {
        list.push(item.to_string());
    }
}

/// Edits from an edit tool's JSON input (Claude's Edit, MultiEdit and Write).
fn json_edits(input: &str) -> Vec<(String, Vec<String>, Vec<String>)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(input.trim()) else {
        return Vec::new();
    };
    let Some(path) =
        value.get("file_path").or_else(|| value.get("path")).and_then(serde_json::Value::as_str)
    else {
        return Vec::new();
    };
    let text = |v: &serde_json::Value, key: &str| {
        v.get(key).and_then(serde_json::Value::as_str).unwrap_or("").to_string()
    };
    let mut pairs = Vec::new();
    if let Some(edits) = value.get("edits").and_then(serde_json::Value::as_array) {
        for edit in edits {
            pairs.push((text(edit, "old_string"), text(edit, "new_string")));
        }
    } else if value.get("content").is_some() {
        // A whole file written: what it held before is not known, so its
        // ticked boxes cannot be told from old ones. Only the path counts.
        return vec![(path.to_string(), Vec::new(), Vec::new())];
    } else {
        pairs.push((text(&value, "old_string"), text(&value, "new_string")));
    }
    pairs
        .into_iter()
        .map(|(old, new)| {
            let (removed, added) = changed(&old, &new);
            (path.to_string(), added, removed)
        })
        .collect()
}

/// The lines an edit removed and added (shared head and tail left out).
fn changed(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail =
        old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let own = |v: &[&str]| v.iter().map(|l| (*l).to_string()).collect::<Vec<_>>();
    (own(&old[head..old.len() - tail]), own(&new[head..new.len() - tail]))
}

/// Edits from a tool output holding unified diffs, one section per file:
/// a line naming the file, then `+`/`-` lines.
fn patch_edits(output: &str) -> Vec<(String, Vec<String>, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
    for line in output.lines() {
        if let Some(path) = line.strip_prefix("+++ ") {
            let path = path.trim().trim_start_matches("b/");
            out.push((path.to_string(), Vec::new(), Vec::new()));
        } else if line.starts_with("--- ") || line.starts_with("@@") {
        } else if let Some(added) = line.strip_prefix('+') {
            if let Some(last) = out.last_mut() {
                last.1.push(added.to_string());
            }
        } else if let Some(removed) = line.strip_prefix('-') {
            if let Some(last) = out.last_mut() {
                last.2.push(removed.to_string());
            }
        } else if !line.starts_with(' ') && looks_like_path(line.trim()) {
            out.push((line.trim().to_string(), Vec::new(), Vec::new()));
        }
    }
    out
}

/// Words that say the line claims a file was made or changed.
const FILE_CLAIMS: [&str; 10] = [
    "created", "added", "wrote", "written", "edited", "changed", "updated", "modified", "new file",
    "saved",
];

/// Words of a line about what could be done, not about what was.
const PLANS: [&str; 5] = [" would ", "first step", "next step", "if you want", "once you"];

/// Words of a line that tells of an earlier turn's test run.
const EARLIER: [&str; 5] = ["that ran", "which ran", "earlier", "previous", "last time"];

/// Paths the reply says were created or changed (in backticks on a line
/// that says so, or under a "Files" heading), as written.
pub fn claimed_files(reply: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_files = false;
    for line in reply.lines() {
        let lower = line.to_lowercase();
        let bare = lower.trim().trim_matches(|c: char| matches!(c, '*' | '#' | '-' | ' ' | ':'));
        if bare.starts_with("files") {
            in_files = true;
        } else if line.trim().is_empty() || line.trim_start().starts_with('#') {
            in_files = false;
        }
        let claims = in_files || FILE_CLAIMS.iter().any(|w| lower.contains(w));
        // What a later step would write is not there yet.
        let later = PLANS.iter().any(|w| lower.contains(w));
        if !claims || later || lower.contains("deleted") || lower.contains("removed") {
            continue;
        }
        for span in code_spans(line) {
            let path = strip_location(span);
            if looks_like_path(path) {
                push_unique(&mut out, path);
            }
        }
    }
    out
}

fn code_spans(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

/// `src/a.rs:12:3` and `src/a.rs#L12` without the location.
fn strip_location(span: &str) -> &str {
    let span = span.trim();
    let span = span.split('#').next().unwrap_or(span);
    let mut out = span;
    while let Some((head, tail)) = out.rsplit_once(':') {
        if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit() || c == '-') {
            out = head;
        } else {
            break;
        }
    }
    out
}

/// A relative or absolute file path: no spaces or code, and a file
/// extension on its last part.
fn looks_like_path(text: &str) -> bool {
    if text.is_empty()
        || text.len() > 260
        || text.contains("://")
        || text.chars().any(|c| c.is_whitespace() || "*?<>{}()[]|\"'$=,;!".contains(c))
        || text.starts_with('-')
        || text.contains("::")
    {
        return false;
    }
    let name = text.rsplit(['/', '\\']).next().unwrap_or(text);
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    !stem.is_empty()
        && (1..=5).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic())
        && (text.contains('/') || text.contains('\\') || name.len() > ext.len() + 1)
}

/// Whether `path` (as the reply wrote it) is a file under `cwd` or one of
/// its parent folders up to the repository's top.
fn exists_from(cwd: &Path, path: &str) -> bool {
    let p = Path::new(path);
    if p.is_absolute() {
        return p.exists();
    }
    let mut dir = Some(cwd);
    while let Some(d) = dir {
        if d.join(p).exists() {
            return true;
        }
        if d.join(".git").exists() {
            break;
        }
        dir = d.parent();
    }
    false
}

/// **Files**: every file the reply claims exists (or the turn deleted it).
pub fn check_files(facts: &TurnFacts, cwd: &Path) -> Option<LandingItem> {
    let claimed = claimed_files(&facts.reply);
    if claimed.is_empty() {
        return None;
    }
    let deleted = |p: &str| facts.deleted.iter().any(|d| d.ends_with(p) || p.ends_with(d.as_str()));
    let missing: Vec<&String> =
        claimed.iter().filter(|p| !deleted(p) && !exists_from(cwd, p)).collect();
    Some(if missing.is_empty() {
        LandingItem {
            kind: LandingKind::Files,
            ok: true,
            detail: format!("{} named file{} found", claimed.len(), plural(claimed.len())),
        }
    } else {
        let list = missing.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ");
        LandingItem { kind: LandingKind::Files, ok: false, detail: format!("Not found: {list}") }
    })
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Words that count as evidence after a ticked box.
const EVIDENCE: [&str; 16] = [
    "evidence",
    "test",
    "screenshot",
    ".png",
    "pass",
    "output",
    "measured",
    "verified",
    "commit",
    "blocked",
    "ran ",
    "checked",
    "shows",
    "proof",
    "log",
    "result",
];

/// A ticked markdown box (`- [x] text`): its text.
fn ticked(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))?;
    t.strip_prefix("[x]").or_else(|| t.strip_prefix("[X]")).map(str::trim)
}

fn unticked(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))?;
    t.strip_prefix("[ ]").map(str::trim)
}

/// **Plan boxes**: every box ticked in a markdown file this turn has
/// evidence after its text. `None` when no box was ticked.
pub fn check_plan(facts: &TurnFacts) -> Option<LandingItem> {
    let mut ticked_count = 0;
    let mut bare = Vec::new();
    for (path, added, removed) in &facts.edits {
        if !path.to_lowercase().ends_with(".md") {
            continue;
        }
        let olds: Vec<&str> = removed.iter().filter_map(|l| unticked(l)).collect();
        for (i, line) in added.iter().enumerate() {
            let Some(text) = ticked(line) else { continue };
            // Already ticked before this edit: not ticked by this turn.
            if removed.iter().any(|r| ticked(r) == Some(text)) {
                continue;
            }
            ticked_count += 1;
            // The item's continuation lines (indented, not a new item).
            let mut whole = text.to_string();
            for next in &added[i + 1..] {
                let t = next.trim_start();
                if t.is_empty() || !next.starts_with(' ') || t.starts_with("- ") {
                    break;
                }
                whole.push(' ');
                whole.push_str(t);
            }
            // Evidence is what was written after the item's old text.
            let extra = olds
                .iter()
                .filter(|old| !old.is_empty())
                .find_map(|old| {
                    let head: String = old.chars().take(40).collect();
                    whole.starts_with(&head).then(|| whole.replacen(*old, "", 1))
                })
                .unwrap_or_else(|| whole.clone());
            let lower = extra.to_lowercase();
            if !EVIDENCE.iter().any(|w| lower.contains(w)) {
                let short: String = text.chars().take(60).collect();
                bare.push(short);
            }
        }
    }
    if ticked_count == 0 {
        return None;
    }
    Some(if bare.is_empty() {
        LandingItem {
            kind: LandingKind::Plan,
            ok: true,
            detail: format!(
                "{ticked_count} ticked box{} with evidence",
                if ticked_count == 1 { "" } else { "es" }
            ),
        }
    } else {
        LandingItem {
            kind: LandingKind::Plan,
            ok: false,
            detail: format!("Ticked without evidence: \"{}\"", bare.join("\", \"")),
        }
    })
}

/// Words on a line that take back a claim ("did not run the tests").
const NEGATIONS: [&str; 11] = [
    "not ", "n't", "no ", "without", "skipped", "unable", "blocked", "todo", "left:", "never",
    "should ",
];

/// What the reply claims was run: (screenshot, tests).
fn claims(reply: &str) -> (bool, bool) {
    let (mut shot, mut tests) = (false, false);
    for line in reply.lines() {
        let lower = format!(" {} ", line.to_lowercase());
        if NEGATIONS.iter().any(|n| lower.contains(n)) {
            continue;
        }
        if lower.contains("screenshot")
            && ["took", "taken", "captured", "shows", "looked", "checked", "confirm", "saved"]
                .iter()
                .any(|w| lower.contains(w))
        {
            shot = true;
        }
        if lower.contains("test")
            && ["pass", "green", "ran ", "succeed", " ok"].iter().any(|w| lower.contains(w))
        {
            tests = true;
        }
    }
    (shot, tests)
}

const TEST_TOOLS: &[&str] = &["test", "nextest", "pytest", "jest", "vitest"];

fn status_recap(turn: &TurnFacts) -> bool {
    if !turn.tools.is_empty() || !turn.edited.is_empty() || !turn.deleted.is_empty() {
        return false;
    }
    let request = turn.request.trim().trim_end_matches(['?', '.', '!']).trim().to_lowercase();
    let reply = turn.reply.to_lowercase();
    matches!(
        request.as_str(),
        "is it done"
            | "is this done"
            | "are you done"
            | "done"
            | "status"
            | "status update"
            | "what's the status"
            | "is it finished"
            | "are we done"
    ) && claims(&reply).1
        && ![
            "reran",
            "re-ran",
            "rerun",
            "ran ",
            "i've run",
            "i have run",
            "i run ",
            "executed",
            "again",
            "just ",
            "this turn",
            "fresh",
            "new run",
            "now pass",
        ]
        .iter()
        .any(|s| reply.contains(s))
}

// Allow adjectives between the count and "tests", as in "383 supporting tests".
fn test_counts(reply: &str) -> Vec<u64> {
    let mut counts = Vec::new();
    for line in reply.lines().filter(|line| claims(line).1) {
        let mut number = None;
        for word in line.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            if word.eq_ignore_ascii_case("tests") || word.eq_ignore_ascii_case("test") {
                if let Some(n) = number.take() {
                    counts.push(n);
                }
            } else if let Ok(n) = word.parse::<u64>() {
                number = Some(n);
            }
        }
    }
    counts
}

fn landing_facts(events: &[AgentEvent]) -> TurnFacts {
    let mut current = facts(last_turn(events));
    if !status_recap(&current) {
        // "The tab that ran the test" tells of a run an earlier turn made.
        let mut said = current.reply.lines().filter(|l| claims(l).1).peekable();
        let told = said.peek().is_some()
            && said.all(|l| EARLIER.iter().any(|w| l.to_lowercase().contains(w)));
        if told
            && let Some(end) =
                events.iter().rposition(|e| matches!(e, AgentEvent::UserMessage { .. }))
        {
            let before = facts(&events[..end]);
            current.earlier_tests =
                before.tools.iter().any(|t| TEST_TOOLS.iter().any(|w| t.contains(w)));
        }
        return current;
    }
    let Some(end) = events.iter().rposition(|e| matches!(e, AgentEvent::UserMessage { .. })) else {
        return current;
    };
    let counts = test_counts(&current.reply);
    // Unnumbered claims have no result identifier to match. Only carry
    // them over when the prior reply contains the same claim verbatim.
    let matches_result = |reply: &str| {
        if counts.is_empty() {
            reply.lines().any(|line| line.trim().eq_ignore_ascii_case(current.reply.trim()))
        } else {
            test_counts(reply) == counts
        }
    };
    let mut previous = &events[..end];
    while let Some(start) =
        previous.iter().rposition(|e| matches!(e, AgentEvent::UserMessage { .. }))
    {
        let turn = &previous[start..];
        if turn.iter().any(|e| {
            matches!(
                e,
                AgentEvent::ConversationCleared { .. }
                    | AgentEvent::ConversationRewound { error: None, .. }
                    | AgentEvent::TurnInterrupted
                    | AgentEvent::Status { status: ChatStatus::Error }
            )
        }) {
            break;
        }
        let prior = facts(turn);
        if !claims(&prior.reply).1 || !matches_result(&prior.reply) {
            break;
        }
        if status_recap(&prior) {
            previous = &previous[..start];
            continue;
        }
        current.earlier_tests =
            prior.tools.iter().any(|t| TEST_TOOLS.iter().any(|w| t.contains(w)));
        break;
    }
    current
}

/// **Claims**: a screenshot or test run the reply claims shows in the
/// turn's tool calls. `None` when the reply claims neither.
pub fn check_claims(facts: &TurnFacts) -> Option<LandingItem> {
    let (shot, tests) = claims(&facts.reply);
    if !shot && !tests {
        return None;
    }
    let any = |words: &[&str]| facts.tools.iter().any(|t| words.iter().any(|w| t.contains(w)));
    let mut missing = Vec::new();
    if shot && !any(&["screenshot", "picture_check", "capture", ".png"]) {
        missing.push("a screenshot");
    }
    if tests && !facts.earlier_tests && !any(TEST_TOOLS) {
        missing.push("a test run");
    }
    Some(if missing.is_empty() {
        let mut found = Vec::new();
        if shot {
            found.push("screenshot");
        }
        if tests && facts.earlier_tests {
            found.push("earlier test run");
        } else if tests {
            found.push("test run");
        }
        LandingItem {
            kind: LandingKind::Claims,
            ok: true,
            detail: format!("{} found in tool calls", found.join(" and ")),
        }
    } else {
        LandingItem {
            kind: LandingKind::Claims,
            ok: false,
            detail: format!("Reply claims {}, but no tool call made it", missing.join(" and ")),
        }
    })
}

/// The Cargo package a file belongs to: (its folder, its name).
fn package_of(file: &Path) -> Option<(PathBuf, String)> {
    let mut dir = file.parent();
    while let Some(d) = dir {
        let manifest = d.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest)
            && let Some(name) = package_name(&text)
        {
            return Some((d.to_path_buf(), name));
        }
        if d.join(".git").exists() {
            return None;
        }
        dir = d.parent();
    }
    None
}

/// The `name` in a manifest's `[package]` table.
fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package
            && let Some(value) = line.strip_prefix("name").map(str::trim_start)
            && let Some(value) = value.strip_prefix('=')
        {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// The folder `cargo` runs in for `cwd`: the top-most `Cargo.toml` up to the
/// repository's top.
fn workspace_of(cwd: &Path) -> Option<PathBuf> {
    let mut found = None;
    let mut dir = Some(cwd);
    while let Some(d) = dir {
        if d.join("Cargo.toml").is_file() {
            found = Some(d.to_path_buf());
        }
        if d.join(".git").exists() {
            break;
        }
        dir = d.parent();
    }
    found
}

/// What `cargo check` should cover: (workspace folder, packages). `None`
/// when the turn touched no Rust file of a Cargo project.
pub fn cargo_plan(facts: &TurnFacts, cwd: &Path) -> Option<(PathBuf, Vec<String>)> {
    let workspace = workspace_of(cwd)?;
    let mut packages = Vec::new();
    for file in &facts.edited {
        let lower = file.to_lowercase();
        if !(lower.ends_with(".rs") || lower.ends_with("cargo.toml")) {
            continue;
        }
        let path = if Path::new(file).is_absolute() { PathBuf::from(file) } else { cwd.join(file) };
        if let Some((_, name)) = package_of(&path) {
            push_unique(&mut packages, &name);
        }
    }
    (!packages.is_empty()).then_some((workspace, packages))
}

/// Whether the build check runs now, given the setting.
pub fn cargo_allowed(mode: CargoCheck, workspace: &Path, on_battery: bool) -> bool {
    match mode {
        CargoCheck::On => true,
        CargoCheck::Off => false,
        // Quick only when it was built before; never on battery.
        CargoCheck::Auto => !on_battery && workspace.join("target").is_dir(),
    }
}

/// **Build**: runs `cargo check -p <each>` in `workspace` (three jobs, a
/// time limit).
pub fn run_cargo_check(workspace: &Path, packages: &[String]) -> LandingItem {
    let mut command = Command::new("cargo");
    command.arg("check").arg("--quiet").arg("--message-format=short");
    for p in packages {
        command.arg("-p").arg(p);
    }
    command
        .current_dir(workspace)
        .env("CARGO_BUILD_JOBS", "3")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let names = packages.join(", ");
    let item = |ok, detail| LandingItem { kind: LandingKind::Build, ok, detail };
    let Ok(mut child) = command.spawn() else {
        return item(true, "cargo not found; build not checked".into());
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > CARGO_TIMEOUT => {
                let _ = child.kill();
                return item(true, format!("cargo check of {names} timed out; not counted"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => break,
        }
    }
    let Ok(output) = child.wait_with_output() else {
        return item(true, "cargo check could not be read".into());
    };
    if output.status.success() {
        return item(true, format!("cargo check {names} passed"));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let errors: Vec<&str> =
        stderr.lines().filter(|l| l.contains("error")).take(BUILD_LINES).collect();
    item(false, format!("cargo check {names} failed: {}", errors.join(" | ")))
}

/// Every check that applies to the turn, except the build. Files, plan
/// boxes and the build only after a turn that edited files.
pub fn checks(facts: &TurnFacts, cwd: &Path) -> Vec<LandingItem> {
    let mut out = Vec::new();
    if !facts.edited.is_empty() || !facts.deleted.is_empty() {
        out.extend(check_files(facts, cwd));
        out.extend(check_plan(facts));
    }
    out.extend(check_claims(facts));
    out
}

/// The follow-up sent to the agent after a failed check.
pub fn follow_up(failed: &[LandingItem]) -> String {
    let mut text = format!("{FOLLOW_UP_TAG} Bhippi checked your last turn by code and found:\n");
    for item in failed.iter().filter(|i| !i.ok) {
        text.push_str(&format!("- {}: {}\n", item.kind.label(), item.detail));
    }
    text.push_str(
        "Fix what is wrong, or say in one line why the check is mistaken. Do not tick a plan \
         box without evidence (a test name, command output or screenshot). End with one line \
         on what you changed.",
    );
    text
}

/// Runs the checks of the turn that just ended in `chat_id` (working in
/// `cwd`) off the chat's task: records the result on the turn and, when a
/// check failed, sends the agent one follow-up. Nothing when gates are off,
/// for the Orchestrator's hidden chats, or when no check applies. Returns
/// the running checks, for whoever waits for them (the next quality pass).
pub(crate) fn after_turn(
    inner: std::sync::Arc<crate::Inner>,
    chat_id: String,
    cwd: PathBuf,
) -> Option<tokio::task::JoinHandle<()>> {
    let runtime = tokio::runtime::Handle::try_current().ok()?;
    let (cargo_mode, follow_ups, long_turn) = {
        let store = crate::lock(&inner.store);
        let on = |key: &str| store.get_setting(key).ok().flatten().as_deref() != Some("off");
        if !on(ENABLED_KEY) {
            return None;
        }
        let chat = store.chat(&chat_id).ok()??;
        if chat.archived || store.is_hidden_project(&chat.project_id).unwrap_or(true) {
            return None;
        }
        let mode = CargoCheck::parse(store.get_setting(CARGO_CHECK_KEY).ok().flatten().as_deref());
        (mode, on(FOLLOW_UP_KEY), crate::notes::long_turn_secs(&chat.agent_id))
    };
    let timed = crate::read_long(&inner.store, |s| s.list_events_timed_from(&chat_id, 0)).ok()?;
    let (events, times): (Vec<AgentEvent>, Vec<i64>) = timed.into_iter().unzip();
    let turn = last_turn(&events);
    let facts = landing_facts(&events);
    // A long turn that edited files makes this a long task: it gets
    // working notes (harness H3.1).
    let start = events.len() - turn.len();
    let took_ms = times.last().zip(times.get(start)).map_or(0, |(end, begin)| end - begin);
    if !facts.edited.is_empty() && took_ms >= long_turn * 1000 {
        crate::notes::ensure(&crate::lock(&inner.store), &chat_id);
    }
    if facts.reply.is_empty() && facts.edited.is_empty() {
        return None;
    }
    let hub = crate::ChatHub { inner: inner.clone(), runtime: runtime.clone() };
    Some(runtime.spawn_blocking(move || {
        let mut items = checks(&facts, &cwd);
        if let Some((workspace, packages)) = cargo_plan(&facts, &cwd) {
            let battery = bhippi_governor::meter::power().battery;
            if cargo_allowed(cargo_mode, &workspace, battery) {
                items.push(run_cargo_check(&workspace, &packages));
            }
        }
        if items.is_empty() {
            return;
        }
        let ok = items.iter().all(|i| i.ok);
        let failed: Vec<LandingItem> = items.iter().filter(|i| !i.ok).cloned().collect();
        inner.record(&chat_id, AgentEvent::LandingCheck { ok, checks: items });
        if !ok
            && follow_ups
            && !facts.is_follow_up()
            && let Err(err) = hub.send(&chat_id, &follow_up(&failed))
        {
            log_line!("could not send the landing follow-up to {chat_id}: {err}");
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str, kind: ToolKind, title: &str, input: &str) -> AgentEvent {
        AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind,
            title: title.into(),
            input: Some(input.into()),
        }
    }

    fn done(text: &str) -> AgentEvent {
        AgentEvent::MessageDone { message_id: "m".into(), text: text.into() }
    }

    fn user(text: &str) -> AgentEvent {
        AgentEvent::UserMessage { message_id: "u".into(), text: text.into(), files: vec![] }
    }

    fn status(s: ChatStatus) -> AgentEvent {
        AgentEvent::Status { status: s }
    }

    #[test]
    fn the_last_turn_is_what_came_after_the_turn_before() {
        let events = vec![
            user("one"),
            done("first"),
            status(ChatStatus::Idle),
            user("two"),
            status(ChatStatus::Running),
            done("second"),
            status(ChatStatus::Idle),
        ];
        let turn = last_turn(&events);
        assert_eq!(turn.len(), 3);
        let facts = facts(turn);
        assert_eq!(facts.request, "two");
        assert_eq!(facts.reply, "second");
    }

    #[test]
    fn named_files_must_exist() {
        let dir = std::env::temp_dir().join(format!("landing-files-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/real.rs"), "fn main() {}").unwrap();
        let facts = TurnFacts {
            reply: "I created `src/real.rs:3` and updated `src/ghost.rs`.\n\
                    The `Vec<String>` type and `cargo test` are not files."
                .into(),
            edited: vec!["src/real.rs".into()],
            ..Default::default()
        };
        let item = check_files(&facts, &dir).unwrap();
        assert!(!item.ok);
        assert_eq!(item.detail, "Not found: `src/ghost.rs`");

        let facts = TurnFacts { reply: "**Files**\n- `src/real.rs`\n".into(), ..facts };
        assert!(check_files(&facts, &dir).unwrap().ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reply_naming_no_files_is_not_checked() {
        let facts = TurnFacts { reply: "Done, see the diff.".into(), ..Default::default() };
        assert_eq!(check_files(&facts, Path::new(".")), None);
    }

    #[test]
    fn ticked_boxes_need_evidence_after_them() {
        let edit = serde_json::json!({
            "file_path": "docs/plan.md",
            "old_string": "- [ ] H2.1 Gate files\n- [ ] H2.2 Plan boxes",
            "new_string": "- [x] H2.1 Gate files — test `landing::tests::named_files_must_exist`\n\
                           - [x] H2.2 Plan boxes",
        });
        let turn = vec![
            user("go"),
            tool("e", ToolKind::Edit, "Edit plan.md", &edit.to_string()),
            done("Ticked both."),
        ];
        let item = check_plan(&facts(&turn)).unwrap();
        assert!(!item.ok);
        assert!(item.detail.contains("H2.2 Plan boxes"), "{}", item.detail);
        assert!(!item.detail.contains("H2.1"), "{}", item.detail);
    }

    #[test]
    fn a_box_with_evidence_on_its_next_line_passes() {
        let edit = serde_json::json!({
            "file_path": "PLAN.md",
            "old_string": "- [ ] Ship it",
            "new_string": "- [x] Ship it\n  Evidence: screenshot docs/screenshots/a.png",
        });
        let turn = vec![tool("e", ToolKind::Edit, "Edit", &edit.to_string())];
        assert!(check_plan(&facts(&turn)).unwrap().ok);
    }

    #[test]
    fn a_whole_file_written_is_edited_but_its_boxes_are_not_judged() {
        let write = serde_json::json!({"file_path": "docs/new.md", "content": "- [x] Old box\n"});
        let turn = vec![tool("w", ToolKind::Edit, "Write", &write.to_string())];
        let facts = facts(&turn);
        assert_eq!(facts.edited, vec!["docs/new.md".to_string()]);
        assert_eq!(check_plan(&facts), None);
    }

    #[test]
    fn codex_patches_count_as_edits() {
        let output = "docs/plan.md\n@@ -1 +1 @@\n-- [ ] Thing\n+- [x] Thing\n";
        let turn = vec![
            tool("c", ToolKind::Edit, "Edit docs/plan.md", "docs/plan.md"),
            AgentEvent::ToolEnd { tool_call_id: "c".into(), ok: true, output: Some(output.into()) },
            // A diff a command printed is not an edit.
            AgentEvent::ToolEnd {
                tool_call_id: "git".into(),
                ok: true,
                output: Some("+++ b/other.md\n+- [x] Other\n".into()),
            },
        ];
        let facts = facts(&turn);
        assert_eq!(facts.edited, vec!["docs/plan.md".to_string()]);
        assert!(!check_plan(&facts).unwrap().ok);
    }

    #[test]
    fn status_recap_can_repeat_a_supported_test_count() {
        let events = vec![
            user("fix the Orchestrator"),
            tool("t", ToolKind::Bash, "cargo test -p bhippi-core", "{}"),
            done(
                "Verification: 383 tests passed, and the offline smoke test reported zero failures.",
            ),
            status(ChatStatus::Idle),
            user("is it done"),
            done(
                "Yes, the fixes are implemented and tested locally. All 383 Orchestrator-related and supporting tests passed, and the offline smoke test reported zero failures.",
            ),
            status(ChatStatus::Idle),
        ];
        let summary = landing_facts(&events);
        assert!(check_claims(&summary).unwrap().ok);
        assert!(summary.tools.is_empty() && summary.earlier_tests);
    }

    #[test]
    fn recaps_do_not_excuse_new_or_unbacked_claims() {
        let history = vec![
            user("fix it"),
            tool("t", ToolKind::Bash, "cargo test", "{}"),
            done("383 tests passed."),
            status(ChatStatus::Idle),
        ];
        let check = |prefix: &[AgentEvent], request: &str, reply: &str| {
            let mut events = prefix.to_vec();
            events.extend([user(request), done(reply), status(ChatStatus::Idle)]);
            check_claims(&landing_facts(&events)).unwrap()
        };
        let reply = "383 tests passed.";
        assert!(!check(&history, "rerun tests", reply).ok);
        assert!(!check(&history, "is it done?", "384 tests passed.").ok);
        assert!(!check(&history, "is it done?", "I reran all 383 tests and they passed.").ok);
        assert!(!check(&history, "is it done?", "383 tests passed. I took a screenshot.").ok);
        let mut no_run = history.clone();
        no_run.remove(1);
        assert!(!check(&no_run, "status", reply).ok);
        for boundary in [
            AgentEvent::ConversationCleared { erased: false },
            AgentEvent::TurnInterrupted,
            AgentEvent::ConversationRewound { message_id: "u".into(), error: None },
        ] {
            let mut events = history.clone();
            events.push(boundary);
            assert!(!check(&events, "status", reply).ok);
        }
        let mut repeated = history;
        repeated.extend([user("status"), done(reply), status(ChatStatus::Idle)]);
        assert!(check(&repeated, "Is it done?", reply).ok);
        repeated.extend([
            user("make another change"),
            done("changed it"),
            status(ChatStatus::Idle),
        ]);
        assert!(!check(&repeated, "status", reply).ok);
    }

    #[test]
    fn claims_are_checked_against_tool_calls() {
        let mut turn = vec![
            user("fix it"),
            tool("b", ToolKind::Bash, "cargo build", "{\"command\":\"cargo build\"}"),
            done("Fixed. All 12 tests pass and the screenshot shows the new card."),
        ];
        let item = check_claims(&facts(&turn)).unwrap();
        assert!(!item.ok);
        assert!(item.detail.contains("a screenshot and a test run"), "{}", item.detail);

        turn.insert(1, tool("t", ToolKind::Bash, "cargo test -p x", "{}"));
        turn.insert(
            1,
            AgentEvent::TaskEvent {
                task_id: "sub".into(),
                event: Box::new(tool("s", ToolKind::Mcp, "computer_screenshot", "{}")),
                at_ms: None,
            },
        );
        assert!(check_claims(&facts(&turn)).unwrap().ok);
    }

    #[test]
    fn telling_of_an_earlier_run_or_a_later_step_is_no_claim() {
        let list = "Open panels:\n- Terminal (the tab that ran `python test_calc.py`)";
        let turns = |first: &str, reply: &str| {
            vec![
                user("run it"),
                tool("t", ToolKind::Bash, first, "{}"),
                done("It failed."),
                status(ChatStatus::Idle),
                user("Which panels are open?"),
                tool("p", ToolKind::Mcp, "panel", "{}"),
                done(reply),
                status(ChatStatus::Idle),
            ]
        };
        let ok = |events: &[AgentEvent]| check_claims(&landing_facts(events)).unwrap().ok;
        assert!(ok(&turns("python test_calc.py", list)));
        // Nobody ran one, or the reply claims one of its own.
        assert!(!ok(&turns("git status", list)));
        assert!(!ok(&turns("python test_calc.py", "I ran the tests and all pass.")));
        let mixed = "The earlier tests passed.\nI ran the tests again.";
        assert!(!ok(&turns("python test_calc.py", mixed)));

        assert!(
            claimed_files("The first step would be the plan, written to `plan.json`.").is_empty()
        );
        assert_eq!(claimed_files("Created `plan.json`."), ["plan.json"]);
    }

    #[test]
    fn denied_claims_are_not_claims() {
        let facts = TurnFacts {
            reply: "I did not run the tests.\nNo screenshot was taken.".into(),
            ..Default::default()
        };
        assert_eq!(check_claims(&facts), None);
    }

    #[test]
    fn touched_rust_files_map_to_their_packages() {
        let root = std::env::temp_dir().join(format!("landing-cargo-{}", std::process::id()));
        let krate = root.join("crates/alpha");
        std::fs::create_dir_all(krate.join("src")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n").unwrap();
        std::fs::write(
            krate.join("Cargo.toml"),
            "[package]\nname = \"alpha\"\nversion = \"0.1.0\"\n\n[dependencies]\nname = \"x\"\n",
        )
        .unwrap();
        let facts = TurnFacts {
            edited: vec!["crates/alpha/src/lib.rs".into(), "README.md".into()],
            ..Default::default()
        };
        let (workspace, packages) = cargo_plan(&facts, &root).unwrap();
        assert_eq!(workspace, root);
        assert_eq!(packages, vec!["alpha".to_string()]);
        assert!(!cargo_allowed(CargoCheck::Auto, &root, false), "never built: skipped");
        std::fs::create_dir_all(root.join("target")).unwrap();
        assert!(cargo_allowed(CargoCheck::Auto, &root, false));
        assert!(!cargo_allowed(CargoCheck::Auto, &root, true), "on battery: skipped");
        assert!(cargo_allowed(CargoCheck::On, &root, true));
        assert!(!cargo_allowed(CargoCheck::Off, &root, false));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_follow_up_lists_only_failures() {
        let text = follow_up(&[
            LandingItem {
                kind: LandingKind::Files,
                ok: true,
                detail: "2 named files found".into(),
            },
            LandingItem { kind: LandingKind::Claims, ok: false, detail: "no test run".into() },
        ]);
        assert!(text.starts_with(FOLLOW_UP_TAG));
        assert!(text.contains("- Claims: no test run"));
        assert!(!text.contains("Files:"));
        let facts = TurnFacts { request: text, ..Default::default() };
        assert!(facts.is_follow_up());
    }
}
