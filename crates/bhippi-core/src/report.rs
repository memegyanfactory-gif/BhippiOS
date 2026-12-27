//! Sub-chat results in a fixed structure (harness plan H3.2): every sub-chat
//! ends with a report of five parts (Branch, Commit, Built, Tests, Not done).
//! Code reads them from its last reply; when some parts are missing the
//! sub-chat is asked for them once (a message starting with [`ASK_TAG`])
//! before the result goes to its parent. A reply with no report at all goes
//! on as it is. Either way the parent's message notes what is missing, and a
//! commit the report names must exist.

use std::path::Path;

/// The start of the message that asks a sub-chat for its missing parts.
pub const ASK_TAG: &str = "[Result check]";

/// One part of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Branch,
    Commit,
    Built,
    Tests,
    NotDone,
}

impl Part {
    pub const ALL: [Self; 5] =
        [Self::Branch, Self::Commit, Self::Built, Self::Tests, Self::NotDone];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Branch => "Branch",
            Self::Commit => "Commit",
            Self::Built => "Built",
            Self::Tests => "Tests",
            Self::NotDone => "Not done",
        }
    }

    /// The words a heading may use for it (lower case).
    const fn names(self) -> &'static [&'static str] {
        match self {
            Self::Branch => &["branch"],
            Self::Commit => &["commit", "commits"],
            Self::Built => &["built", "done", "what was built"],
            Self::Tests => &["tests", "test", "checks"],
            Self::NotDone => &["not done", "left", "remaining", "open"],
        }
    }
}

/// The report in a reply: each part's text, when given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub parts: Vec<(Part, String)>,
}

impl Report {
    pub fn get(&self, part: Part) -> Option<&str> {
        self.parts.iter().find(|(p, _)| *p == part).map(|(_, t)| t.as_str())
    }

    /// The parts it lacks, in order.
    pub fn missing(&self) -> Vec<Part> {
        Part::ALL.into_iter().filter(|p| self.get(*p).is_none()).collect()
    }
}

/// The part a line starts, and the text after its name on that line.
fn heading(line: &str) -> Option<(Part, String)> {
    let t = line.trim().trim_start_matches(['#', '-', '*', ' ', '>']);
    let lower = t.to_lowercase();
    for part in Part::ALL {
        for name in part.names() {
            let Some(rest) = lower.strip_prefix(name) else { continue };
            // "Built:", "**Built**", "Built —", or the name alone.
            let rest_raw = &t[t.len() - rest.len()..];
            let after = rest_raw.trim_start_matches(['*', '_']).trim_start();
            let Some(after) = after
                .strip_prefix(':')
                .or_else(|| after.strip_prefix('—'))
                .or_else(|| after.strip_prefix(" -"))
                .or_else(|| after.is_empty().then_some(""))
            else {
                continue;
            };
            let after = after.trim().trim_start_matches(['*', '_']).trim();
            return Some((part, after.to_string()));
        }
    }
    None
}

/// Reads the report from a reply: a heading per part ("**Branch**: …",
/// "## Tests", "- Not done: …"), its text up to the next part.
pub fn parse(reply: &str) -> Report {
    let mut parts: Vec<(Part, String)> = Vec::new();
    let mut current: Option<usize> = None;
    for line in reply.lines() {
        if let Some((part, first)) = heading(line)
            && !parts.iter().any(|(p, _)| *p == part)
        {
            parts.push((part, first));
            current = Some(parts.len() - 1);
            continue;
        }
        if let Some(ix) = current {
            let text = line.trim();
            if text.starts_with('#') {
                current = None;
                continue;
            }
            if !text.is_empty() {
                let body = &mut parts[ix].1;
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(text);
            }
        }
    }
    parts.retain(|(_, text)| !text.trim().is_empty());
    Report { parts }
}

/// What a sub-chat is told to end with.
pub fn instructions() -> &'static str {
    "End with a report in exactly these five parts, each on its own line: **Branch**: (or \
     \"none\"), **Commit**: (the hash, or \"none\"), **Built**: (what you did and which files), \
     **Tests**: (what you ran and whether it passed), **Not done**: (what is left or risky, or \
     \"nothing\")."
}

/// The message asking a sub-chat for the parts its report lacks.
pub fn ask(missing: &[Part]) -> String {
    let names: Vec<&str> = missing.iter().map(|p| p.label()).collect();
    format!(
        "{ASK_TAG} Your report is missing: {}. Reply with the whole report only. {}",
        names.join(", "),
        instructions()
    )
}

/// Whether a turn whose request is `request` may ask for a report: not
/// the answer to an ask, nor to a landing follow-up.
pub fn may_ask(request: &str) -> bool {
    let request = request.trim_start();
    !request.starts_with(ASK_TAG) && !request.starts_with(crate::landing::FOLLOW_UP_TAG)
}

/// The parts to ask an agent-started sub-chat for, now that its turn ended:
/// `None` when its report is whole or wholly absent (the parent then gets a
/// note naming what it lacks), the turn answered an ask (or a landing
/// follow-up), or it is not such a sub-chat.
pub fn needs_ask(store: &bhippi_store::Store, chat_id: &str) -> Option<Vec<Part>> {
    let chat = store.chat(chat_id).ok()??;
    if chat.origin != bhippi_protocol::ChatOrigin::SubChat || chat.archived {
        return None;
    }
    let events = store.conversation_events(chat_id).ok()?;
    let facts = crate::landing::facts(crate::landing::last_turn(&events));
    if facts.reply.trim().is_empty() || !may_ask(&facts.request) {
        return None;
    }
    let missing = parse(&facts.reply).missing();
    // A reply with no report at all goes to the parent as it is, with a
    // note naming what it lacks: asking is for a report that is half there.
    (!missing.is_empty() && missing.len() < Part::ALL.len()).then_some(missing)
}

/// After an agent-started sub-chat's turn: asks it once for the parts its
/// report lacks (its result goes to the parent after the answer).
pub(crate) fn after_turn(inner: std::sync::Arc<crate::Inner>, chat_id: &str) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    let Some(missing) = crate::read_long(&inner.store, |s| needs_ask(s, chat_id)) else { return };
    let hub = crate::ChatHub { inner, runtime };
    if let Err(err) = hub.send(chat_id, &ask(&missing)) {
        log_line!("could not ask {chat_id} for its report: {err}");
    }
}

/// The commit hash the report names, if it looks like one.
pub fn commit_hash(report: &Report) -> Option<String> {
    let text = report.get(Part::Commit)?;
    text.split(|c: char| !c.is_ascii_hexdigit())
        .find(|w| (7..=40).contains(&w.len()) && w.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_lowercase)
}

/// Notes on the report for the parent: missing parts, and a named commit
/// that does not exist in `cwd`'s repository. Empty when all is in order.
pub fn notes(report: &Report, cwd: Option<&Path>) -> Vec<String> {
    let mut out = Vec::new();
    let missing = report.missing();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().map(|p| p.label()).collect();
        out.push(format!("report lacks {}", names.join(", ")));
    }
    if let (Some(hash), Some(cwd)) = (commit_hash(report), cwd)
        && bhippi_git::is_repo(cwd)
        && !commit_exists(cwd, &hash)
    {
        out.push(format!("commit {hash} not found in its repository"));
    }
    out
}

fn commit_exists(cwd: &Path, hash: &str) -> bool {
    let mut command = std::process::Command::new("git");
    command
        .args(["cat-file", "-e", &format!("{hash}^{{commit}}")])
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = "All done.\n\n\
        **Branch**: feat/parser\n\
        **Commit**: 1a2b3c4d\n\
        **Built**: the parser and its tests\n\
        in `src/parse.rs`\n\
        **Tests**: cargo test -p parse, 12 passed\n\
        **Not done**: nothing";

    #[test]
    fn a_full_report_has_every_part() {
        let report = parse(FULL);
        assert!(report.missing().is_empty(), "{report:?}");
        assert_eq!(report.get(Part::Branch), Some("feat/parser"));
        assert_eq!(report.get(Part::Built), Some("the parser and its tests\nin `src/parse.rs`"));
        assert_eq!(commit_hash(&report).as_deref(), Some("1a2b3c4d"));
    }

    #[test]
    fn headings_and_old_names_count() {
        let report = parse(
            "## Done\nAdded the cache.\n## Checks\nclippy clean\n## Left\nThe docs.\n\
             - Branch: none\n- Commit: none",
        );
        assert!(report.missing().is_empty(), "{report:?}");
        assert_eq!(report.get(Part::Tests), Some("clippy clean"));
        assert_eq!(commit_hash(&report), None, "\"none\" is no hash");
    }

    #[test]
    fn missing_parts_are_named_and_asked_for_once() {
        let report = parse("**Built**: the parser\n**Tests**: not run");
        assert_eq!(report.missing(), vec![Part::Branch, Part::Commit, Part::NotDone]);
        let text = ask(&report.missing());
        assert!(text.starts_with(ASK_TAG));
        assert!(text.contains("missing: Branch, Commit, Not done"));
        assert!(!may_ask(&text), "the answer to an ask never asks again");
        assert!(!may_ask("[Landing check] Bhippi checked …"));
        assert!(may_ask("Build the parser"));
        assert_eq!(notes(&report, None), vec!["report lacks Branch, Commit, Not done"]);
    }

    #[test]
    fn prose_that_mentions_tests_is_not_a_heading() {
        let report = parse("I wrote tests for it and they pass.");
        assert_eq!(report.get(Part::Tests), None);
    }
}
