//! Sub-chats: chats a chat starts under itself, by its agent
//! (`subchat_spawn`) or by the user ("New sub-chat…", `/subchat`). They live
//! in the same project with `parent_chat_id` set, hang under their parent in
//! the sidebar, and report back when they finish a turn.
//!
//! This module is the pure part: the settings, the guard rails (on/off,
//! depth, children per chat, the cost budget per tree), the tree walks, when
//! a result is handed to the parent's agent, and the texts both agents see.
//! [`crate::ChatHub`] and the core's event recording apply it.

use std::collections::{HashMap, HashSet};

use bhippi_protocol::{ChatOrigin, ChatStatus};
use bhippi_store::{ChatLink, ResultState, Store};

use crate::orchestrator::Budget;

pub const ENABLED_KEY: &str = "subchats.enabled";
pub const MAX_CHILDREN_KEY: &str = "subchats.max_children";
pub const MAX_DEPTH_KEY: &str = "subchats.max_depth";
pub const TEAM_KEY: &str = "subchats.team_runs";
/// Sub-chats one chat may run at once unless the user changes it.
pub const DEFAULT_MAX_CHILDREN: usize = 4;
/// How deep sub-chats may nest (a sub-chat's sub-chat is depth 2).
pub const DEFAULT_MAX_DEPTH: usize = 2;
/// The most the settings page offers for either limit.
pub const MAX_LIMIT: usize = 12;

/// Settings › Chats › Sub-chats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubChatSettings {
    /// "Let chats start sub-chats": agents get `subchat_spawn`.
    pub enabled: bool,
    pub max_children: usize,
    pub max_depth: usize,
    /// "Team runs": agents get `subchat_team`, which runs a task graph on
    /// sub-chats through [`crate::swarm`]. Off unless the user turns it on.
    pub team: bool,
}

impl Default for SubChatSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_children: DEFAULT_MAX_CHILDREN,
            max_depth: DEFAULT_MAX_DEPTH,
            team: false,
        }
    }
}

impl SubChatSettings {
    /// The saved settings; anything missing or unreadable is the default.
    pub fn load(store: &Store) -> Self {
        let get = |key| store.get_setting(key).ok().flatten();
        let limit = |key, default| {
            get(key)
                .and_then(|n: String| n.parse::<usize>().ok())
                .map_or(default, |n| n.clamp(1, MAX_LIMIT))
        };
        Self {
            enabled: get(ENABLED_KEY).is_none_or(|v| v != "off"),
            max_children: limit(MAX_CHILDREN_KEY, DEFAULT_MAX_CHILDREN),
            max_depth: limit(MAX_DEPTH_KEY, DEFAULT_MAX_DEPTH),
            team: get(TEAM_KEY).is_some_and(|v| v == "on"),
        }
    }

    pub fn save(&self, store: &Store) -> bhippi_store::Result<()> {
        store.set_setting(ENABLED_KEY, if self.enabled { "on" } else { "off" })?;
        store.set_setting(MAX_CHILDREN_KEY, &self.max_children.to_string())?;
        store.set_setting(MAX_DEPTH_KEY, &self.max_depth.to_string())?;
        store.set_setting(TEAM_KEY, if self.team { "on" } else { "off" })
    }
}

/// Links that make a tree: sub-chats, and the Orchestrator's chats under its
/// run (handoffs are a sideways move, not a branch).
fn is_branch(origin: ChatOrigin) -> bool {
    origin.is_subchat() || origin == ChatOrigin::Orchestrator
}

/// The chat tree, from [`Store::chat_links`].
pub struct Tree<'a> {
    by_id: HashMap<&'a str, &'a ChatLink>,
    children: HashMap<&'a str, Vec<&'a ChatLink>>,
}

impl<'a> Tree<'a> {
    pub fn new(links: &'a [ChatLink]) -> Self {
        let by_id = links.iter().map(|l| (l.id.as_str(), l)).collect();
        let mut children: HashMap<&str, Vec<&ChatLink>> = HashMap::new();
        for link in links.iter().filter(|l| is_branch(l.origin)) {
            if let Some(parent) = link.parent_chat_id.as_deref() {
                children.entry(parent).or_default().push(link);
            }
        }
        Self { by_id, children }
    }

    fn parent_of(&self, chat_id: &str) -> Option<&'a ChatLink> {
        let link = self.by_id.get(chat_id)?;
        if !is_branch(link.origin) {
            return None;
        }
        self.by_id.get(link.parent_chat_id.as_deref()?).copied()
    }

    /// How many sub-chat links lead up from the chat (a top-level chat is 0;
    /// the Orchestrator's chats start their own count).
    pub fn depth(&self, chat_id: &str) -> usize {
        let mut depth = 0;
        let mut seen = HashSet::new();
        let mut current = chat_id;
        while let Some(link) = self.by_id.get(current) {
            if !link.origin.is_subchat() || !seen.insert(current) {
                break;
            }
            match link.parent_chat_id.as_deref() {
                Some(parent) if self.by_id.contains_key(parent) => {
                    depth += 1;
                    current = parent;
                }
                _ => break,
            }
        }
        depth
    }

    /// The top of the chat's tree (itself when it has no parent).
    pub fn root(&self, chat_id: &str) -> String {
        let mut seen = HashSet::new();
        let mut current = chat_id.to_string();
        while let Some(parent) = self.parent_of(&current) {
            if !seen.insert(current.clone()) {
                break;
            }
            current = parent.id.clone();
        }
        current
    }

    /// The chat of the same project that sent this one out, all the way up:
    /// itself unless it is a sub-chat. The Orchestrator does not count.
    pub fn leads(&self, chat_id: &str) -> String {
        let mut seen = HashSet::new();
        let mut current = chat_id.to_string();
        while let Some(link) = self.by_id.get(current.as_str()).filter(|l| l.origin.is_subchat()) {
            let parent = link.parent_chat_id.as_deref().and_then(|id| self.by_id.get(id));
            let Some(parent) = parent.filter(|p| p.project_id == link.project_id) else { break };
            if !seen.insert(current.clone()) {
                break;
            }
            current = parent.id.clone();
        }
        current
    }

    /// Every chat below `chat_id` (archived too), parents before children.
    pub fn descendants(&self, chat_id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashSet::from([chat_id.to_string()]);
        // Depth first, children in order: each chat before its own sub-chats.
        let mut stack = vec![chat_id.to_string()];
        while let Some(id) = stack.pop() {
            if id != chat_id {
                out.push(id.clone());
            }
            for child in self.children.get(id.as_str()).into_iter().flatten().rev() {
                if seen.insert(child.id.clone()) {
                    stack.push(child.id.clone());
                }
            }
        }
        out
    }

    /// Whether `chat_id` is somewhere below `ancestor`.
    pub fn is_below(&self, ancestor: &str, chat_id: &str) -> bool {
        let mut seen = HashSet::new();
        let mut current = chat_id.to_string();
        while let Some(parent) = self.parent_of(&current) {
            if parent.id == ancestor {
                return true;
            }
            if !seen.insert(current) {
                return false;
            }
            current = parent.id.clone();
        }
        false
    }

    /// The chat's open (not archived) sub-chats.
    pub fn open_subchats(&self, chat_id: &str) -> usize {
        self.children
            .get(chat_id)
            .into_iter()
            .flatten()
            .filter(|l| l.origin.is_subchat() && !l.archived)
            .count()
    }
}

/// Why a sub-chat cannot be started.
#[derive(Debug, Clone, PartialEq)]
pub enum SpawnRefusal {
    /// Settings › Chats › "Let chats start sub-chats" is off.
    Disabled,
    /// The new chat would nest deeper than allowed.
    TooDeep { max: usize },
    /// The parent already has the most sub-chats allowed open.
    TooMany { open: usize, max: usize },
    /// The tree's chats have spent its budget.
    Budget(Budget),
}

impl SpawnRefusal {
    /// What the agent (or the user) is told.
    pub fn message(&self) -> String {
        match self {
            Self::Disabled => "The user has turned sub-chats off (Settings › Chats › Let chats \
                start sub-chats). Do the work in this chat instead."
                .into(),
            Self::TooDeep { max } => format!(
                "Sub-chats may nest only {max} deep and this chat is already at that depth, so \
                 it cannot start its own. Do the work here, or report back so the chat above \
                 can split it."
            ),
            Self::TooMany { open, max } => format!(
                "This chat already has {open} active sub-chats, the limit ({max}). Wait for one \
                 with subchat_wait then start a new chat or reuse it with subchat_send."
            ),
            Self::Budget(budget) => format!(
                "Budget reached: this chat tree's sub-chats have cost {}, so no more sub-chats or \
                 follow-ups. subchat_status, subchat_result and subchat_wait still work. Tell \
                 the user; they can raise the budget in Settings › Orchestrator.",
                budget.describe()
            ),
        }
    }
}

/// Whether a chat at `parent_depth` with `open_children` sub-chats may start
/// another, within `budget`.
pub fn check_spawn(
    settings: &SubChatSettings,
    parent_depth: usize,
    open_children: usize,
    budget: Budget,
) -> Result<(), SpawnRefusal> {
    if !settings.enabled {
        return Err(SpawnRefusal::Disabled);
    }
    if parent_depth + 1 > settings.max_depth {
        return Err(SpawnRefusal::TooDeep { max: settings.max_depth });
    }
    if open_children >= settings.max_children {
        return Err(SpawnRefusal::TooMany { open: open_children, max: settings.max_children });
    }
    if budget.is_reached() {
        return Err(SpawnRefusal::Budget(budget));
    }
    Ok(())
}

/// What happens to a sub-chat's finished turn for its parent's agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Send it to the parent's agent as a message now.
    Now,
    /// Keep it; send it when the parent's current turn ends, unless the
    /// agent collects it first (`subchat_result`, `subchat_wait`).
    Later,
    /// The parent only shows the result card.
    Never,
}

/// The rule for handing results back: only a parent whose agent started the
/// sub-chat gets them, once, while idle; a busy parent gets them when its
/// turn ends (it may well be waiting for them with `subchat_wait`); results
/// it already collected and chats the user started by hand stay as cards.
pub fn delivery(
    origin: ChatOrigin,
    parent_status: ChatStatus,
    parent_archived: bool,
    state: Option<ResultState>,
) -> Delivery {
    if origin != ChatOrigin::SubChat || parent_archived || state != Some(ResultState::Pending) {
        return Delivery::Never;
    }
    match parent_status {
        ChatStatus::Idle | ChatStatus::Done => Delivery::Now,
        ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting => Delivery::Later,
        // A parent that stopped with an error is not restarted by a result.
        ChatStatus::Error => Delivery::Never,
    }
}

/// Where a sub-chat works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubChatWorkspace {
    /// The parent's folder (and branch): fine for reading, research and
    /// edits to files no other chat touches.
    #[default]
    Shared,
    /// Its own git worktree and branch, so parallel edits never collide.
    Worktree,
}

impl SubChatWorkspace {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "shared" | "same" | "" => Some(Self::Shared),
            "worktree" | "own" | "isolated" => Some(Self::Worktree),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }
}

/// The first message a sub-chat gets: who asked, how to finish, the brief.
pub fn child_brief(parent_name: &str, by_agent: bool, brief: &str, branch: Option<&str>) -> String {
    let asker = if by_agent {
        format!("{parent_name}, the agent chat that started you")
    } else {
        format!("the user, from the chat {parent_name}")
    };
    let place = match branch {
        Some(branch) => format!(
            "You work in your own git worktree on branch `{branch}`; commit your work there so \
             it can be merged."
        ),
        None => "You share the folder with the chat that started you; touch only the files \
                 your brief is about."
            .to_string(),
    };
    format!(
        "# Sub-chat brief from {parent_name}\n\n\
         You are a sub-chat started by {asker}. Work on your own until the brief is done; ask \
         the user only if you are truly blocked. {place}\n\n\
         {report} It is passed back to {parent_name}.\n\n\
         ## Brief\n\n{}",
        brief.trim(),
        report = crate::report::instructions(),
    )
}

/// A finished sub-chat, for [`results_message`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubChatResult {
    pub id: String,
    pub name: String,
    pub ok: bool,
    /// Its latest reply.
    pub reply: Option<String>,
    /// What code found wrong with its report (harness H3.2): missing
    /// parts, a commit that does not exist. Empty when in order.
    pub notes: Vec<String>,
}

/// The message a parent's agent gets with its sub-chats' results.
pub fn results_message(results: &[SubChatResult]) -> String {
    let mut out = String::from(
        "[Bhippi] Results from your sub-chats arrived while you were idle. Check them against \
         each brief's definition of done, then continue: follow up with subchat_send, retry or \
         hand off what failed, and finish with a summary of what each sub-chat did and what \
         remains.\n",
    );
    for result in results {
        let state = if result.ok { "finished" } else { "stopped with an error" };
        out.push_str(&format!("\n## {} {state} [chat id {}]\n\n", result.name, result.id));
        match result.reply.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
            Some(reply) => out.push_str(&clip(reply, 6000)),
            None => out.push_str("(no reply)"),
        }
        out.push('\n');
        if !result.notes.is_empty() {
            out.push_str(&format!("\nResult check: {}.\n", result.notes.join("; ")));
        }
    }
    out
}

/// At most `max` characters, cut at a line end when one is near.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let end = cut.rfind('\n').filter(|&ix| ix > max / 2).unwrap_or(cut.len());
    format!("{}\n… (cut; read the rest with subchat_result)", &cut[..end])
}

/// How to split work well: the one text every chat's agent (and the
/// Orchestrator) gets as the Bhippi MCP server's instructions, with the
/// user's current limits filled in.
pub fn guide(settings: &SubChatSettings) -> String {
    format!(
        "Sub-chats: subchat_spawn runs independent tasks in parallel ({children} open at once, \
         {depth} deep, shared budget); finished chats free their slots. Split only sizeable parts; \
         do small work yourself. Give goal, files, limits and checks; worktree for parallel \
         edits, cheaper models for simple work. Wait with subchat_wait (minutes), then summarize. \
         Message any chat via subchat_send. IDs via chat_list, replies via chat_result.",
        children = settings.max_children,
        depth = settings.max_depth,
    )
}

/// What `/subchat <brief>` in a composer asks for: the brief, if the text is that command.
pub fn parse_command(text: &str) -> Option<String> {
    let text = text.trim_start();
    let rest = text.strip_prefix("/subchat")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    Some(rest.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: &str, parent: Option<&str>, origin: ChatOrigin) -> ChatLink {
        ChatLink {
            id: id.into(),
            project_id: "p".into(),
            parent_chat_id: parent.map(Into::into),
            origin,
            archived: false,
        }
    }

    fn tree_links() -> Vec<ChatLink> {
        use ChatOrigin::*;
        vec![
            link("lead", None, User),
            link("orch-child", Some("lead"), Orchestrator),
            link("a", None, User),
            link("a1", Some("a"), SubChat),
            link("a2", Some("a"), SubChatUser),
            link("a1x", Some("a1"), SubChat),
            link("h", Some("a"), Handoff),
            link("o1", Some("orch-child"), SubChat),
        ]
    }

    #[test]
    fn depth_root_and_descendants_follow_sub_chat_links() {
        let links = tree_links();
        let tree = Tree::new(&links);
        assert_eq!(tree.depth("a"), 0);
        assert_eq!(tree.depth("a1"), 1);
        assert_eq!(tree.depth("a1x"), 2);
        // A handoff is not a branch; the Orchestrator's chat starts a new count.
        assert_eq!(tree.depth("h"), 0);
        assert_eq!(tree.depth("orch-child"), 0);
        assert_eq!(tree.depth("o1"), 1);
        assert_eq!(tree.root("a1x"), "a");
        assert_eq!(tree.root("h"), "h");
        assert_eq!(tree.root("o1"), "lead");
        // Who leads the work in a project: the Orchestrator's chat, not it.
        assert_eq!((tree.leads("a1x"), tree.leads("a")), ("a".into(), "a".into()));
        assert_eq!((tree.leads("o1"), tree.leads("h")), ("orch-child".into(), "h".into()));
        assert_eq!(tree.descendants("a"), ["a1", "a1x", "a2"]);
        assert_eq!(tree.descendants("lead"), ["orch-child", "o1"]);
        assert!(tree.is_below("a", "a1x"));
        assert!(!tree.is_below("a1", "a2"));
        assert!(!tree.is_below("a", "h"));
        assert_eq!(tree.open_subchats("a"), 2);
        assert_eq!(tree.depth("missing"), 0);
    }

    #[test]
    fn cycles_do_not_hang_the_walks() {
        let links = vec![
            link("x", Some("y"), ChatOrigin::SubChat),
            link("y", Some("x"), ChatOrigin::SubChat),
        ];
        let tree = Tree::new(&links);
        assert!(tree.depth("x") <= 2);
        let _ = (tree.root("x"), tree.leads("x"));
        assert!(tree.descendants("x").len() <= 1);
        let _ = tree.is_below("z", "x");
    }

    #[test]
    fn spawning_respects_switch_depth_count_and_budget() {
        let settings = SubChatSettings::default();
        let ok = Budget::new(1., 500);
        assert_eq!(check_spawn(&settings, 0, 0, ok), Ok(()));
        assert_eq!(check_spawn(&settings, 1, 3, ok), Ok(()));
        assert_eq!(check_spawn(&settings, 2, 0, ok), Err(SpawnRefusal::TooDeep { max: 2 }));
        assert_eq!(
            check_spawn(&settings, 0, 4, ok),
            Err(SpawnRefusal::TooMany { open: 4, max: 4 })
        );
        let spent = Budget::new(5., 500);
        assert_eq!(check_spawn(&settings, 0, 0, spent), Err(SpawnRefusal::Budget(spent)));
        let off = SubChatSettings { enabled: false, ..settings };
        assert_eq!(check_spawn(&off, 0, 0, ok), Err(SpawnRefusal::Disabled));
        assert!(SpawnRefusal::Budget(spent).message().starts_with("Budget reached"));
        assert!(SpawnRefusal::TooMany { open: 4, max: 4 }.message().contains("subchat_wait"));
        // No limit on cost: only the counts apply.
        assert_eq!(check_spawn(&settings, 0, 0, Budget::new(1e6, 0)), Ok(()));
    }

    #[test]
    fn settings_round_trip_and_clamp() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(SubChatSettings::load(&store), SubChatSettings::default());
        let chosen = SubChatSettings { enabled: false, max_children: 7, max_depth: 1, team: true };
        chosen.save(&store).unwrap();
        assert_eq!(SubChatSettings::load(&store), chosen);
        store.set_setting(MAX_CHILDREN_KEY, "0").unwrap();
        store.set_setting(MAX_DEPTH_KEY, "999").unwrap();
        let loaded = SubChatSettings::load(&store);
        assert_eq!((loaded.max_children, loaded.max_depth), (1, MAX_LIMIT));
        store.set_setting(MAX_CHILDREN_KEY, "many").unwrap();
        assert_eq!(SubChatSettings::load(&store).max_children, DEFAULT_MAX_CHILDREN);
    }

    #[test]
    fn results_go_back_only_to_an_idle_spawning_parent() {
        use ChatStatus::*;
        let pending = Some(ResultState::Pending);
        assert_eq!(delivery(ChatOrigin::SubChat, Idle, false, pending), Delivery::Now);
        assert_eq!(delivery(ChatOrigin::SubChat, Done, false, pending), Delivery::Now);
        for busy in [Running, Queued, Waiting] {
            assert_eq!(delivery(ChatOrigin::SubChat, busy, false, pending), Delivery::Later);
        }
        assert_eq!(delivery(ChatOrigin::SubChat, Error, false, pending), Delivery::Never);
        assert_eq!(delivery(ChatOrigin::SubChat, Idle, true, pending), Delivery::Never);
        // Started by the user: a card only.
        assert_eq!(delivery(ChatOrigin::SubChatUser, Idle, false, pending), Delivery::Never);
        assert_eq!(delivery(ChatOrigin::Handoff, Idle, false, pending), Delivery::Never);
        // Collected or delivered already, or no finished turn.
        for state in [Some(ResultState::Collected), Some(ResultState::Delivered), None] {
            assert_eq!(delivery(ChatOrigin::SubChat, Idle, false, state), Delivery::Never);
        }
    }

    #[test]
    fn texts_frame_the_work() {
        let brief = child_brief("Mercury", true, "  Add tests for the parser.  ", None);
        assert!(brief.starts_with("# Sub-chat brief from Mercury"));
        assert!(brief.ends_with("## Brief\n\nAdd tests for the parser."));
        assert!(brief.contains("share the folder"));
        let own = child_brief("Mercury", false, "x", Some("bhippi/venus"));
        assert!(own.contains("`bhippi/venus`") && own.contains("the user, from the chat Mercury"));

        let message = results_message(&[
            SubChatResult {
                id: "1".into(),
                name: "Venus".into(),
                ok: true,
                reply: Some("Did it.".into()),
                notes: vec!["report lacks Commit".into()],
            },
            SubChatResult {
                id: "2".into(),
                name: "Mars".into(),
                ok: false,
                reply: None,
                notes: Vec::new(),
            },
        ]);
        assert!(message.contains("Did it.\n\nResult check: report lacks Commit.\n"));
        assert!(brief.contains("**Branch**") && brief.contains("**Not done**"));
        assert!(message.starts_with("[Bhippi] Results from your sub-chats"));
        assert!(message.contains("## Venus finished [chat id 1]\n\nDid it."));
        assert!(message.contains("## Mars stopped with an error [chat id 2]\n\n(no reply)"));

        let long = "line\n".repeat(3000);
        let clipped = clip(&long, 100);
        assert!(clipped.len() < 200 && clipped.ends_with("subchat_result)"));
        assert_eq!(clip("short", 100), "short");
    }

    #[test]
    fn the_guide_names_the_tools_and_limits() {
        let text =
            guide(&SubChatSettings { enabled: true, max_children: 3, max_depth: 1, team: false });
        for needle in
            ["subchat_spawn", "subchat_wait", "subchat_send", "worktree", "3 open", "1 deep"]
        {
            assert!(text.contains(needle), "{needle}");
        }
    }

    #[test]
    fn the_subchat_command_is_recognised() {
        assert_eq!(parse_command("/subchat write the docs").as_deref(), Some("write the docs"));
        assert_eq!(parse_command("  /subchat").as_deref(), Some(""));
        assert_eq!(parse_command("/subchatty x"), None);
        assert_eq!(parse_command("please /subchat x"), None);
        assert_eq!(SubChatWorkspace::parse("Worktree"), Some(SubChatWorkspace::Worktree));
        assert_eq!(SubChatWorkspace::parse("shared"), Some(SubChatWorkspace::Shared));
        assert_eq!(SubChatWorkspace::parse("cloud"), None);
    }
}
