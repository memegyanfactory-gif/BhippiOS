//! Slash commands and `@` references in the composer.
//!
//! Three kinds of `/` command reach the menu:
//!
//! - [`BhippiCommand`]: Bhippi runs these itself, for every agent (`/clear`
//!   starts a fresh agent session, `/model` opens the picker, …).
//! - The agent's own commands and skills ([`AgentCommand`]), as its CLI
//!   reports them (Claude Code's `initialize` answer and `commands_changed`,
//!   ACP's `available_commands_update`). They are sent to the agent as the
//!   message text, e.g. `/compact focus on the parser`.
//! - The project's custom commands (`.claude/commands/*.md`).
//!
//! `@path` in a message names a file or folder of the chat's working folder.

use serde::{Deserialize, Serialize};

use crate::AgentEvent;

/// A command the agent itself runs, as its CLI reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommand {
    /// Without the slash: `compact`, `code-review`, `frontend:component`.
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// What it takes, e.g. `[instructions]` or `<path>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// A skill or a custom command rather than one built into the CLI.
    #[serde(default)]
    pub skill: bool,
}

impl AgentCommand {
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            argument_hint: None,
            aliases: Vec::new(),
            skill: false,
        }
    }

    pub fn hint(mut self, hint: &str) -> Self {
        self.argument_hint = Some(hint.to_owned());
        self
    }

    /// Answers to `name` or one of its aliases.
    pub fn answers_to(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name) || self.aliases.iter().any(|a| a == name)
    }
}

/// Settings key under which the core keeps an agent's last command list.
pub fn agent_commands_key(agent_id: &str) -> String {
    format!("agent-commands:{agent_id}")
}

/// Whether a command an agent reports belongs in the menu: not internal
/// (`__remote-workflow`), not a server-launched workflow, not one its CLI
/// marks as removed or renamed.
pub fn is_listed(command: &AgentCommand) -> bool {
    let name = command.name.as_str();
    let description = command.description.trim_start();
    !(name.is_empty()
        || name.starts_with("__")
        || name == "workflow-launch-exec"
        || description.starts_with("(removed)")
        || description.starts_with("Renamed to"))
}

/// What Bhippi does itself. Works the same for every agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BhippiCommand {
    Clear,
    Compact,
    Model,
    Mode,
    Rewind,
    Fork,
    Export,
    AddDir,
    Usage,
    Rename,
    Resume,
    #[serde(alias = "qa")]
    Qp,
    Handoff,
    Subchat,
    Help,
}

impl BhippiCommand {
    /// In menu order.
    pub const ALL: [Self; 15] = [
        Self::Clear,
        Self::Compact,
        Self::Model,
        Self::Mode,
        Self::Rewind,
        Self::Fork,
        Self::Export,
        Self::AddDir,
        Self::Usage,
        Self::Rename,
        Self::Resume,
        Self::Qp,
        Self::Handoff,
        Self::Subchat,
        Self::Help,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Compact => "compact",
            Self::Model => "model",
            Self::Mode => "mode",
            Self::Rewind => "rewind",
            Self::Fork => "fork",
            Self::Export => "export",
            Self::AddDir => "add-dir",
            Self::Usage => "usage",
            Self::Rename => "rename",
            Self::Resume => "resume",
            Self::Qp => "qp",
            Self::Handoff => "handoff",
            Self::Subchat => "subchat",
            Self::Help => "help",
        }
    }

    /// Other names it answers to (Claude Code's aliases where it has them).
    pub const fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Clear => &["reset", "new"],
            Self::Mode => &["permissions", "allowed-tools"],
            Self::Rewind => &["undo", "checkpoint"],
            Self::Fork => &["branch"],
            Self::Usage => &["cost", "stats", "status"],
            Self::Resume => &["continue"],
            // Its name until 0.1.42.
            Self::Qp => &["qa", "quality"],
            _ => &[],
        }
    }

    pub const fn hint(self) -> Option<&'static str> {
        match self {
            Self::Compact => Some("[instructions]"),
            Self::Model => Some("[model]"),
            Self::Export => Some("[file]"),
            Self::AddDir => Some("[path]"),
            Self::Rename => Some("[name]"),
            Self::Subchat => Some("<brief>"),
            Self::Qp => Some("[3|6|12|off]"),
            _ => None,
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Clear => "Clear the chat and start a fresh conversation",
            Self::Compact => "Summarize the conversation to free up context",
            Self::Model => "Switch the model",
            Self::Mode => "Change the permission mode",
            Self::Rewind => "Go back to an earlier message (code and/or conversation)",
            Self::Fork => "Copy this conversation into a new chat",
            Self::Export => "Save the conversation as a Markdown file",
            Self::AddDir => "Let the agent work in another folder too",
            Self::Usage => "Show usage, cost and plan limits",
            Self::Rename => "Rename this chat",
            Self::Resume => "Find and open an earlier chat",
            Self::Qp => "Quality pass: check the result and make it better, stage by stage",
            Self::Handoff => "Hand the work over to another chat or agent",
            Self::Subchat => "Start a sub-chat for part of the work",
            Self::Help => "Show every command and shortcut",
        }
    }

    /// The command named `name` (or an alias of it), any case.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Self::ALL.into_iter().find(|c| c.name() == name || c.aliases().contains(&name.as_str()))
    }

    /// The Orchestrator bubble's small composer offers only these.
    pub const fn in_small_host(self) -> bool {
        matches!(self, Self::Clear | Self::Compact | Self::Export | Self::Usage | Self::Help)
    }
}

/// What the core does to a chat's conversation for a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum ChatAction {
    /// The agent starts a fresh session with no memory of the conversation
    /// and the chat shows only what comes after (the store keeps the rest).
    /// What an agent may do to a chat.
    Clear,
    /// The user's own `/clear`: as [`Self::Clear`], and everything said
    /// before is deleted for good, as if the chat were new.
    Erase,
    /// The conversation is summarized: by the agent itself when it has a
    /// `compact` command (Claude Code), otherwise the next message starts a
    /// fresh session that gets a summary of it.
    Compact {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instructions: Option<String>,
    },
    /// Another folder the agent may work in (Claude: `--add-dir`).
    AddDir { path: String },
}

/// `/name args` at the very start of `text`: the name (without the slash)
/// and the rest, trimmed. `None` when the text is not a command (a path
/// like `/usr/bin` still parses; callers check the name).
pub fn parse_slash(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..end];
    let valid = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'));
    valid.then(|| (name, rest[end..].trim()))
}

/// Whether `text` is the `/compact` command, for an agent that has it.
/// Nothing may be put before or after it: then it is no command any more,
/// or takes what follows for its instructions.
pub fn is_compact(text: &str) -> bool {
    parse_slash(text).is_some_and(|(name, _)| name == "compact")
}

/// The paths named with `@` in `text`: an `@` at the start or after
/// whitespace, up to the next whitespace (`@"a b.txt"` for names with
/// spaces). Trailing punctuation that ends a sentence is not part of it.
pub fn mention_paths(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' && (i == 0 || text[..i].ends_with(char::is_whitespace)) {
            let rest = &text[i + 1..];
            let (path, used) = if let Some(quoted) = rest.strip_prefix('"') {
                match quoted.find('"') {
                    Some(end) => (quoted[..end].to_owned(), end + 2),
                    None => (String::new(), 1),
                }
            } else {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let path = rest[..end].trim_end_matches([',', ';', ':', '!', '?', ')', '.']);
                (path.to_owned(), end)
            };
            if !path.is_empty() && !out.contains(&path) {
                out.push(path);
            }
            i += 1 + used;
            continue;
        }
        i += 1;
    }
    out
}

/// `@path` as typed in the composer (quoted when it has spaces).
pub fn mention_token(path: &str) -> String {
    if path.contains(char::is_whitespace) { format!("@\"{path}\"") } else { format!("@{path}") }
}

/// The events since the conversation was last cleared: what a fresh session
/// may be told about and what the chat shows.
pub fn since_last_clear(events: Vec<AgentEvent>) -> Vec<AgentEvent> {
    since_last_clear_by(events, |event| event)
}

/// [`since_last_clear`] for items that carry an event (e.g. with its time).
pub fn since_last_clear_by<T>(mut items: Vec<T>, event: impl Fn(&T) -> &AgentEvent) -> Vec<T> {
    if let Some(at) =
        items.iter().rposition(|item| matches!(event(item), AgentEvent::ConversationCleared { .. }))
    {
        items.drain(..=at);
    }
    items
}

/// Claude Code's commands that work in its stream-json mode, until its first
/// session reports the real list (checked against 2.1.332's `initialize`).
pub fn claude_fallback_commands() -> Vec<AgentCommand> {
    let c = AgentCommand::new;
    let mut review = c("code-review", "Review the current diff, a PR, branch or path for bugs")
        .hint("[low|medium|high|xhigh|max] [--fix] [<pr#>|<branch>|<path>]");
    review.aliases = vec!["review".into()];
    vec![
        c("compact", "Free up context by summarizing the conversation so far")
            .hint("<optional custom summarization instructions>"),
        c("context", "Show current context usage"),
        c("init", "Initialize a new CLAUDE.md file with codebase documentation"),
        review,
        c(
            "security-review",
            "Complete a security review of the pending changes on the current branch",
        ),
        c("simplify", "Review the changed code for reuse, simplification and efficiency")
            .hint("[<target>]"),
        c("effort", "Set the model's effort level").hint("<low|medium|high|xhigh|max|auto>"),
        c("fast", "Toggle fast mode").hint("[on|off]"),
        c("mcp", "Manage MCP servers").hint("[reconnect|enable|disable [<server>|all]]"),
        c("output-style", "List output styles or switch to one").hint("[style]"),
        c("recap", "Generate a one-line session recap now"),
        c("goal", "Set a goal: keep working until the condition is met"),
        c("loop", "Run a prompt or slash command on a recurring interval")
            .hint("[interval] [prompt]"),
        c("batch", "Plan a large change, then run it in parallel across worktrees")
            .hint("<instruction>"),
        c("debug", "Enable debug logging for this session and help diagnose issues")
            .hint("[issue description]"),
        c("doctor", "Health-check the Claude Code setup and fix issues"),
        c("autocompact", "Set how full the context gets before auto-summarizing")
            .hint("[auto|<tokens>]"),
        c("advisor", "Let Claude consult a stronger model at key moments")
            .hint("[fable|opus|sonnet|off]"),
        c("insights", "Generate a report analyzing your Claude Code sessions"),
        c("reload-skills", "Pick up skills added or changed on disk during this session"),
        c("skill-doctor", "Show which loaded skills are unused and costing context"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_commands_parse() {
        assert_eq!(parse_slash("/clear"), Some(("clear", "")));
        assert_eq!(
            parse_slash("  /compact keep the API notes "),
            Some(("compact", "keep the API notes"))
        );
        assert_eq!(
            parse_slash("/frontend:component Button"),
            Some(("frontend:component", "Button"))
        );
        assert_eq!(parse_slash("/"), None);
        assert_eq!(parse_slash("hello /clear"), None);
        assert_eq!(parse_slash("/a*b"), None);
    }

    #[test]
    fn bhippi_commands_answer_to_their_aliases() {
        assert_eq!(BhippiCommand::parse("clear"), Some(BhippiCommand::Clear));
        assert_eq!(BhippiCommand::parse("RESET"), Some(BhippiCommand::Clear));
        assert_eq!(BhippiCommand::parse("cost"), Some(BhippiCommand::Usage));
        assert_eq!(BhippiCommand::parse("permissions"), Some(BhippiCommand::Mode));
        assert_eq!(BhippiCommand::parse("code-review"), None);
        for command in BhippiCommand::ALL {
            assert_eq!(BhippiCommand::parse(command.name()), Some(command));
            assert!(!command.description().is_empty());
        }
    }

    #[test]
    fn mentions_are_found() {
        assert_eq!(
            mention_paths("look at @src/main.rs and @docs/, then @\"my notes.md\"."),
            vec!["src/main.rs", "docs/", "my notes.md"]
        );
        // Not an e-mail address; no duplicates; punctuation trimmed.
        assert_eq!(mention_paths("mail a@b.c about @a.rs, @a.rs"), vec!["a.rs"]);
        assert_eq!(mention_paths("@"), Vec::<String>::new());
        assert_eq!(mention_token("a b.txt"), "@\"a b.txt\"");
        assert_eq!(mention_token("src/x.rs"), "@src/x.rs");
    }

    #[test]
    fn a_clear_hides_what_came_before_from_a_fresh_session() {
        let user = |id: &str| AgentEvent::UserMessage {
            message_id: id.into(),
            text: id.into(),
            files: Vec::new(),
        };
        let events = vec![user("a"), AgentEvent::ConversationCleared { erased: false }, user("b")];
        assert_eq!(since_last_clear(events), vec![user("b")]);
        assert_eq!(since_last_clear(vec![user("a")]), vec![user("a")]);
        // With their times, as the chat view loads them: it shows only
        // what came after the last clear.
        let timed = vec![
            (user("a"), 1),
            (AgentEvent::ConversationCleared { erased: false }, 2),
            (user("b"), 3),
            (AgentEvent::ConversationCleared { erased: false }, 4),
            (user("c"), 5),
        ];
        assert_eq!(since_last_clear_by(timed, |(event, _)| event), vec![(user("c"), 5)]);
    }

    #[test]
    fn internal_and_removed_commands_are_not_listed() {
        assert!(is_listed(&AgentCommand::new("compact", "Free up context")));
        assert!(!is_listed(&AgentCommand::new("__remote-workflow", "x")));
        assert!(!is_listed(&AgentCommand::new("agents", "(removed) Ask Claude")));
        assert!(!is_listed(&AgentCommand::new("extra-usage", "Renamed to /usage-credits")));
        assert!(claude_fallback_commands().iter().all(is_listed));
    }
}
