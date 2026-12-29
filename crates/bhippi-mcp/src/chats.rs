//! Chat tools: `handoff_create` and the sub-chat tools (`subchat_spawn`,
//! `subchat_send`, `subchat_status`, `subchat_result`, `subchat_list`,
//! `subchat_wait`) for every chat; the read-only awareness tools
//! (`chat_list`, `chat_status`, `chat_result`, `app_state`) for every chat
//! (plan U12); `peers` (the project's chats, one line each, on demand) for
//! every chat but the Orchestrator; and the Orchestrator's tools that change
//! things (`project_list`, `project_create`, `project_open`,
//! `project_continue`, `chat_spawn`, `chat_send`, `chat_command`,
//! `app_navigate`, `app_action`, `usage_limits`) for its own chat only; deleting a
//! chat through `app_action` asks the user with a Yes/No card first. Spawning and sending stop when the
//! tree's (or run's) cost budget is reached.
//!
//! [`ChatTools`] parses arguments, applies the guard rails and words the
//! answers; [`ChatOps`] does the work. [`CoreChatOps`] is the real one, over
//! the core's [`ChatHub`].

use std::path::PathBuf;
use std::sync::Arc;

use bhippi_core::app_nav::{AppView, NavTarget, parse_nav_target};
use std::time::Duration;

use bhippi_core::awareness::{self, OpenChat, Overview};
use bhippi_core::orchestrator::{Budget, OrchestratorSettings};
use bhippi_core::subchats::{SubChatSettings, SubChatWorkspace};
use bhippi_core::{
    ChatHub, HandoffRequest, HubNotice, NewChat, PeerInfo, Placement, SubChatRequest,
};
use bhippi_protocol::{Chat, ChatOrigin, ChatStatus, PermissionMode};
use serde_json::{Value, json};

use crate::rpc::{Caller, ToolOutput, ToolSet};

/// An `app_action` call: the action and what it names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppActionArgs {
    pub action: String,
    pub chat: Option<String>,
    pub project: Option<String>,
    pub value: Option<String>,
    /// `set_setting`'s new value.
    pub setting: Option<String>,
    /// `set_chat`'s choices.
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
    /// Chats already resolved (and approved) by the tool: `delete_archived`.
    pub ids: Vec<String>,
}

/// An archived chat, as `list_archived` tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedInfo {
    pub id: String,
    pub name: String,
    pub project: String,
}

/// A project, as the tools describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub name: String,
    pub path: String,
    /// Chats that are not archived.
    pub chats: usize,
}

/// A chat, as the tools describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatInfo {
    pub id: String,
    /// The planet name ("Venus").
    pub name: String,
    pub project: String,
    /// The agent's display name.
    pub agent: String,
    pub model: Option<String>,
    pub status: ChatStatus,
    /// The worktree branch it works on, if it has its own.
    pub branch: Option<String>,
}

impl ChatInfo {
    fn line(&self) -> String {
        let model = self.model.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
        let branch = self.branch.as_deref().map(|b| format!(", branch {b}")).unwrap_or_default();
        format!(
            "{} — project {}, {}{model}, {}{branch} [chat id {}]",
            self.name,
            self.project,
            self.agent,
            self.status.as_str(),
            self.id
        )
    }
}

/// What `subchat_spawn` asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubChatArgs {
    pub brief: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<PermissionMode>,
    pub workspace: SubChatWorkspace,
    /// The account (label or id) of the agent to run on; `None`: rotation.
    pub account: Option<String>,
}

/// A sub-chat in `subchat_list`: how deep under the caller, and the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubChatEntry {
    pub depth: usize,
    pub chat: ChatInfo,
}

/// The longest `subchat_wait` may block, in seconds.
pub const MAX_WAIT_SECS: u64 = 600;
/// `subchat_wait`'s timeout when none is given.
pub const DEFAULT_WAIT_SECS: u64 = 180;

/// What `chat_spawn` asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpawnArgs {
    /// Project name (or folder path).
    pub project: String,
    /// Agent id; `None` for the user's default agent.
    pub agent: Option<String>,
    pub model: Option<String>,
    pub brief: String,
}

/// What `handoff_create` asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HandoffArgs {
    /// Agent id for the new chat; `None` keeps the caller's agent.
    pub agent: Option<String>,
    pub model: Option<String>,
    pub note: Option<String>,
    /// The caller's own brief; `None` lets Bhippi write one from the transcript.
    pub brief: Option<String>,
    /// An existing chat to hand the work to (id or planet name).
    pub to_chat: Option<String>,
    /// Another project for the new chat (name or folder).
    pub project: Option<String>,
}

/// What `project_continue` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinueInfo {
    pub project: ProjectInfo,
    /// The project's most recent chat with its latest reply; `None` when the
    /// project had no chat yet (a new one was opened).
    pub chat: Option<(ChatInfo, Option<String>)>,
}

/// What the chat tools need. `chat` arguments are a chat id or a planet name.
pub trait ChatOps: Send + Sync {
    /// Calls back with a chat's id when the user stops it or its session ends.
    fn on_chat_stopped(&self, _callback: bhippi_core::ControlEnd) {}
    fn is_orchestrator(&self, chat_id: &str) -> bool;
    /// The folder the chat works in (its worktree or its project's folder).
    fn chat_folder(&self, chat_id: &str) -> Option<PathBuf> {
        let _ = chat_id;
        None
    }
    fn video_attachments(&self, _chat_id: &str) -> Vec<PathBuf> {
        Vec::new()
    }
    /// The tool groups the chat turned on through `more_tools`, as saved
    /// ("apps,computer"); `None` when nothing is saved (H4.1).
    fn saved_tool_groups(&self, _chat_id: &str) -> Option<String> {
        None
    }
    /// Saves the chat's tool groups so they survive a restart.
    fn save_tool_groups(&self, _chat_id: &str, _groups: &str) {}
    /// Chats one Orchestrator run may spawn.
    fn max_children(&self) -> usize;
    /// Chats this chat has spawned so far.
    fn children(&self, chat_id: &str) -> usize;
    fn projects(&self) -> Vec<ProjectInfo>;
    fn create_project(&self, name: &str) -> Result<ProjectInfo, String>;
    fn open_project(&self, name: &str) -> Result<ProjectInfo, String>;
    fn spawn(&self, parent_chat_id: &str, args: SpawnArgs) -> Result<ChatInfo, String>;
    fn send(&self, chat: &str, text: &str) -> Result<ChatInfo, String>;
    fn chat(&self, chat: &str) -> Result<ChatInfo, String>;
    /// The chat's latest finished reply.
    fn result(&self, chat: &str) -> Result<(ChatInfo, Option<String>), String>;
    fn handoff(&self, from_chat_id: &str, args: HandoffArgs) -> Result<ChatInfo, String>;
    /// The run's spending against its budget (`lead` is the Orchestrator chat).
    fn budget(&self, lead: &str) -> Budget;
    /// What the user is looking at.
    fn app_view(&self) -> AppView;
    /// Chats that are running, queued or waiting for the user.
    fn active_chats(&self) -> Vec<ChatInfo>;
    /// Shows `target` (names are resolved); says what is shown.
    fn navigate(&self, target: NavTarget) -> Result<String, String>;
    /// Opens a project and its most recent chat.
    fn continue_project(&self, name: &str) -> Result<ContinueInfo, String>;
    /// Settings › Chats › Sub-chats.
    fn subchat_settings(&self) -> SubChatSettings;
    /// Starts a sub-chat under `parent_chat_id` (its agent asked for it).
    fn spawn_subchat(&self, parent_chat_id: &str, args: SubChatArgs) -> Result<ChatInfo, String>;
    fn set_team_role(&self, _chat: &str, _role: &'static str) {}
    /// Stops the chat's current turn (a team run was stopped).
    fn interrupt(&self, _chat: &str) {}
    fn team_role(&self, _chat: &str) -> Option<&'static str> {
        None
    }
    /// A chat below `ancestor` (by id or planet name), else why not.
    fn own_chat(&self, ancestor: &str, chat: &str) -> Result<ChatInfo, String>;
    /// Every chat below `chat_id`, parents before their sub-chats.
    fn subchats(&self, chat_id: &str) -> Vec<SubChatEntry>;
    /// Blocks until the chats are between turns (all, or `any` one) or the
    /// time runs out; the chats as they stand and whether they finished.
    fn wait(
        &self,
        ids: &[String],
        any: bool,
        timeout: Duration,
    ) -> Result<(Vec<ChatInfo>, bool), String>;
    /// The parent's agent has read this sub-chat's latest result.
    fn collect(&self, chat_id: &str);
    /// Merging the sub-chat `child`'s branch into `me`'s folder: a dry run
    /// listing conflicts per file, or with `apply` the merge when clean.
    fn merge(&self, me: &str, child: &str, apply: bool) -> Result<String, String> {
        let _ = (me, child, apply);
        Err("Merging is not available here.".into())
    }
    /// The spending of the tree `chat_id` belongs to against its budget.
    fn tree_budget(&self, chat_id: &str) -> Budget;
    /// Runs a conversation command on a chat (`clear`, `compact`,
    /// `rewind`, `export`; `args`: compact's focus); says what it did.
    fn command(&self, chat: &str, command: &str, args: Option<&str>) -> Result<String, String> {
        let _ = (chat, command, args);
        Err("Chat commands are not available here.".into())
    }
    /// Does an `app_action` (already checked and, when risky, approved).
    fn app_action(&self, action: &AppActionArgs) -> Result<String, String> {
        let _ = action;
        Err("App actions are not available here.".into())
    }
    /// Archived chats, oldest first.
    fn archived(&self) -> Vec<ArchivedInfo> {
        Vec::new()
    }
    /// A stored setting.
    fn setting(&self, key: &str) -> Option<String> {
        let _ = key;
        None
    }
    /// Agents switched off for chats (Settings › Providers › Use in chats).
    fn agents_off(&self) -> Vec<String> {
        Vec::new()
    }

    /// Runs a live widget tool (`crate::widget_tools`) for `chat`.
    fn widget(&self, _chat: &str, _tool: &str, _args: &Value) -> Result<String, String> {
        Err("Widgets are not available here.".into())
    }
    /// The agent a new chat uses instead of one that is switched off: the
    /// user's default agent when it is on, else the first that is.
    fn fallback_agent(&self) -> Option<String> {
        None
    }
    /// The other chats of the caller's project (`limit` of them from
    /// `offset` on) and how many others there are in all.
    fn peers(
        &self,
        _chat_id: &str,
        _offset: usize,
        _limit: usize,
    ) -> Result<(Vec<PeerInfo>, usize), String> {
        Ok((Vec::new(), 0))
    }
    /// Every chat of the user's projects as `me` sees it, read now.
    fn overview(&self, _me: Option<&str>) -> Overview {
        Overview::default()
    }
    /// The latest plan-limit reading of every agent account Bhippi knows:
    /// `(who, reading)`, `who` naming the agent and account.
    fn usage_limits(&self) -> Vec<(String, bhippi_protocol::LimitsSnapshot)> {
        Vec::new()
    }
    /// Every agent chats may use with its accounts and models, for
    /// subchat_spawn with agent "?" (`me`: the caller, to mark what it runs on).
    fn agent_options(&self, me: &str) -> Vec<AgentOption> {
        let _ = me;
        Vec::new()
    }
}

/// The setting holding the model ids an agent's CLI listed last (a JSON
/// list), written by the app when it reads the models: `models.known.<agent>`.
pub use bhippi_core::providers::KNOWN_MODELS_PREFIX;

/// One agent in `agent_options`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentOption {
    pub id: String,
    pub name: String,
    /// Model ids the agent's CLI listed last; empty when not read yet.
    pub models: Vec<String>,
    pub accounts: Vec<AccountOption>,
    /// The caller runs on this agent.
    pub current: bool,
}

/// One account of an agent in `agent_options`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AccountOption {
    pub label: String,
    /// "ready", "off", "needs sign-in", "used up for 2h 5m".
    pub state: String,
    /// The most-used limit window, as "5-hour limit 42%".
    pub limit: Option<String>,
    /// The caller runs on this account.
    pub current: bool,
}

/// `agent_options`' answer: one compact block per agent.
pub fn option_lines(options: &[AgentOption]) -> String {
    if options.is_empty() {
        return "No agents are available for chats.".into();
    }
    let mut out = String::new();
    for agent in options {
        let me = if agent.current { " (yours)" } else { "" };
        out.push_str(&format!("{} [agent {}]{me}\n", agent.name, agent.id));
        if agent.models.is_empty() {
            out.push_str("  models: not listed yet (omit model for the default)\n");
        } else {
            out.push_str(&format!("  models: {}\n", agent.models.join(", ")));
        }
        if agent.accounts.is_empty() {
            out.push_str("  accounts: own sign-in only\n");
        }
        for account in &agent.accounts {
            let me = if account.current { ", yours" } else { "" };
            let limit = account.limit.as_deref().map(|l| format!(", {l}")).unwrap_or_default();
            out.push_str(&format!(
                "  account \"{}\": {}{limit}{me}\n",
                account.label, account.state
            ));
        }
    }
    out.push_str(
        "Pass agent, model and account to subchat_spawn; prefer a ready account with the most \
         limit left.",
    );
    out
}

/// `usage_limits`' answer: one block per account, each window with how much
/// is used and when it resets, and which agents report no limits.
pub fn usage_lines(readings: &[(String, bhippi_protocol::LimitsSnapshot)], now: i64) -> String {
    if readings.is_empty() {
        return "No usage-limit readings yet. Claude Code and Codex report their plan limits \
                after a message is sent; other agents (Antigravity, Gemini, OpenCode, Grok, Kimi) \
                do not report plan limits, only token use per chat."
            .into();
    }
    let mut out = String::new();
    for (who, snapshot) in readings {
        let plan = snapshot.plan.as_deref().map(|p| format!(" ({p})")).unwrap_or_default();
        let age_min = (now - snapshot.updated_at_ms / 1000).max(0) / 60;
        out.push_str(&format!("{who}{plan}, read {age_min} min ago:\n"));
        for window in &snapshot.windows {
            let reset = match window.resets_at {
                Some(at) if at > now => {
                    let mins = (at - now) / 60;
                    format!("resets in {}h {}m", mins / 60, mins % 60)
                }
                Some(_) => "has reset since".into(),
                None => "reset time not reported".into(),
            };
            out.push_str(&format!(
                "- {}: {}% used, {reset}\n",
                window.label,
                window.shown_pct(now)
            ));
        }
    }
    out.push_str(
        "Agents not listed (Antigravity, Gemini, OpenCode, Grok, Kimi) do not report plan limits.",
    );
    out
}

/// How many chats one page of `peers` lists.
pub const PEERS_LIMIT: usize = 15;

/// `peers`' answer: the whole count first ("This project has 3 chats: you
/// (Saturn) and 2 others."), then one line per chat, as few tokens as will
/// say it: name, agent, status, where it works, the files it changed this
/// turn and what it does now; then how to see the next page. `others` is
/// how many other chats there are in all, `page` counts from 1.
pub fn peer_lines(me: &str, peers: &[PeerInfo], others: usize, page: usize) -> String {
    let all = others + 1;
    let mut out = if others == 0 {
        format!("This project has 1 chat: only you ({me}).")
    } else {
        format!(
            "This project has {all} chats: you ({me}) and {others} other{}.",
            if others == 1 { "" } else { "s" }
        )
    };
    let first = (page - 1) * PEERS_LIMIT;
    if peers.is_empty() {
        if others > 0 {
            let pages = others.div_ceil(PEERS_LIMIT);
            out.push_str(&format!(" There is no page {page}; pages 1 to {pages}."));
        }
        return out;
    }
    out.push('\n');
    for peer in peers {
        let place = match (&peer.worktree, peer.same_folder) {
            (_, true) => "same folder as you".to_string(),
            (Some(path), false) => format!(
                "worktree {} ({})",
                peer.branch.as_deref().unwrap_or("detached"),
                path.display()
            ),
            (None, false) => "project folder".to_string(),
        };
        let name = match &peer.title {
            Some(title) => format!("\"{title}\" ({})", peer.name),
            None => peer.name.clone(),
        };
        let mut line = format!("{name} · {} · {} · {place}", peer.agent, peer.status.as_str());
        if !peer.files.is_empty() {
            let verb = if peer.status == ChatStatus::Running { "editing" } else { "changed" };
            let shown: Vec<&str> = peer.files.iter().rev().take(4).map(String::as_str).collect();
            let extra = peer.files.len().saturating_sub(shown.len());
            line.push_str(&format!(" · {verb} {}", shown.join(", ")));
            if extra > 0 {
                line.push_str(&format!(" +{extra}"));
            }
        }
        if let Some(activity) = &peer.activity {
            line.push_str(&format!(" · \"{activity}\""));
        }
        out.push_str(&line);
        out.push('\n');
    }
    let shown = first + peers.len();
    if shown < others {
        out.push_str(&format!(
            "(Showing {}–{shown} of {others} others; call peers with page {} for more.)\n",
            first + 1,
            page + 1
        ));
    }
    out.trim_end().to_string()
}

/// The chat tools over any [`ChatOps`].
pub struct ChatTools {
    ops: Arc<dyn ChatOps>,
    teams: crate::team::Teams,
    /// The Yes/No cards for what cannot be undone (`app_action`'s
    /// `delete_chat`); without them such actions are refused.
    approvals: Option<Arc<crate::approvals::Approvals>>,
}

pub(crate) const TEAM_ROLES: [&str; 12] = [
    "Coordinator",
    "Research",
    "Design",
    "UI",
    "Data",
    "Code",
    "Mobile",
    "Game",
    "Browser",
    "Integration",
    "Review",
    "Delivery",
];

const SUBCHAT_TOOLS: [&str; 6] = [
    "subchat_spawn",
    "subchat_send",
    "subchat_status",
    "subchat_result",
    "subchat_list",
    "subchat_wait",
];

/// Tools that change things: the Orchestrator's only.
const ORCHESTRATION: [&str; 10] = [
    "app_action",
    "usage_limits",
    "project_list",
    "project_create",
    "project_open",
    "project_continue",
    "chat_spawn",
    "chat_send",
    "app_navigate",
    "chat_command",
];

/// Read-only tools every chat gets (plan U12): what is open, by name.
const AWARENESS: [&str; 4] = ["chat_list", "chat_status", "chat_result", "app_state"];

/// The short rule every chat's server instructions carry (plan U12.6).
pub const AWARENESS_RULE: &str = "About chats, terminal tabs or the app, answer from chat_list, \
    chat_status or app_state called now, not memory; check chat_list before saying a chat does \
    not exist.";

/// "idle", "running", … and what it means for the caller.
fn state_line(chat: &ChatInfo) -> String {
    match chat.status {
        ChatStatus::Running | ChatStatus::Queued => format!("{} is still working.", chat.name),
        ChatStatus::Waiting => {
            format!("{} is waiting for the user (an approval or a question).", chat.name)
        }
        ChatStatus::Error => format!("{} stopped with an error.", chat.name),
        ChatStatus::Idle | ChatStatus::Done => format!("{} has finished its turn.", chat.name),
    }
}

fn text_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn required(args: &Value, key: &str, tool: &str) -> Result<String, String> {
    text_arg(args, key).ok_or_else(|| format!("{tool} needs `{key}`."))
}

use crate::rpc::tool_def as tool;

fn subchat_arg() -> Value {
    json!({ "type": "string", "description": "Sub-chat id or name." })
}

/// A finished chat's reply for the caller, cut to a sensible length.
fn reply_block(chat: &ChatInfo, reply: Option<String>) -> String {
    let state = state_line(chat);
    match reply {
        Some(reply) => {
            format!("{state} Its latest reply:\n\n{}", bhippi_core::subchats::clip(&reply, 12_000))
        }
        None => format!("{state} It has not replied yet."),
    }
}

fn chat_arg() -> Value {
    json!({ "type": "string", "description": "Chat id or name." })
}

impl ChatTools {
    /// Whether the chat is the Bhippi Orchestrator.
    pub fn is_orchestrator(&self, chat: &str) -> bool {
        self.ops.is_orchestrator(chat)
    }

    /// The folder the chat works in.
    pub fn chat_folder(&self, chat: &str) -> Option<PathBuf> {
        self.ops.chat_folder(chat)
    }

    /// The chat's saved tool groups (see [`ChatOps::saved_tool_groups`]).
    pub fn saved_tool_groups(&self, chat: &str) -> Option<String> {
        self.ops.saved_tool_groups(chat)
    }

    pub fn save_tool_groups(&self, chat: &str, groups: &str) {
        self.ops.save_tool_groups(chat, groups);
    }

    /// A requested agent that is switched off for chats is replaced by the
    /// fallback agent; the note says so (`None` when nothing changed).
    fn screen_agent(&self, agent: Option<String>) -> (Option<String>, Option<String>) {
        let Some(wanted) = agent else { return (None, None) };
        if !self.ops.agents_off().contains(&wanted) {
            return (Some(wanted), None);
        }
        let fallback = self.ops.fallback_agent();
        let note = format!(
            "The agent \"{wanted}\" is switched off for chats (Settings › Providers › Use in \
             chats), so the default agent was used instead."
        );
        (fallback, Some(note))
    }
    pub fn new(ops: Arc<dyn ChatOps>) -> Self {
        Self { ops, teams: crate::team::Teams::default(), approvals: None }
    }

    /// Lets risky `app_action`s ask the user with a Yes/No card. The cards
    /// (every tool shares them) go when their chat is stopped.
    pub fn with_approvals(mut self, approvals: Arc<crate::approvals::Approvals>) -> Self {
        let cards = Arc::downgrade(&approvals);
        self.ops.on_chat_stopped(Arc::new(move |chat| {
            if let Some(cards) = cards.upgrade() {
                cards.cancel_chat(chat);
            }
        }));
        self.approvals = Some(approvals);
        self
    }

    /// `app_action`: checks the action, asks the user Yes/No before one that
    /// cannot be undone or gives agents more reach, then has it done.
    fn app_action(&self, caller: &Caller, args: &Value) -> Result<String, String> {
        use crate::approvals::{CHANGE_SETTING, DELETE_CHAT};
        use bhippi_core::app_actions::{
            ACTIONS, NOT_FOR_AGENTS, SETTINGS, risky_setting, same_kind,
        };
        let action = required(args, "action", "app_action")?;
        if !ACTIONS.iter().any(|(a, _)| *a == action) {
            let names: Vec<&str> = ACTIONS.iter().map(|(a, _)| *a).collect();
            return Err(format!("There is no action \"{action}\". Actions: {}.", names.join(", ")));
        }
        let mut call = AppActionArgs {
            action: action.clone(),
            chat: text_arg(args, "chat"),
            project: text_arg(args, "project"),
            value: text_arg(args, "value"),
            setting: args.get("setting").and_then(Value::as_str).map(|v| v.trim().to_string()),
            agent: text_arg(args, "agent"),
            model: text_arg(args, "model"),
            effort: text_arg(args, "effort"),
            mode: text_arg(args, "mode"),
            ids: Vec::new(),
        };
        // One Yes/No card; `Ok(false)` when the user said no.
        let ask = |kind: &str, title: String, detail: String| -> Result<bool, String> {
            let Some(approvals) = &self.approvals else {
                return Err("This needs the user's Yes, and no card can be shown here; ask them \
                    to do it in the app."
                    .into());
            };
            let me = caller.chat_id.as_deref().unwrap_or_default();
            Ok(approvals.ask(
                me,
                &caller.name,
                kind,
                &title,
                &detail,
                crate::approvals::ASK_TIMEOUT,
            ))
        };
        let no = |what: &str| Ok(format!("The user said no; {what}."));
        match action.as_str() {
            "delete_chat" => {
                let name = call.chat.as_deref().ok_or("delete_chat needs `chat`.")?;
                let chat = self.ops.chat(name)?;
                if matches!(chat.status, ChatStatus::Running | ChatStatus::Queued) {
                    return Err(format!("{} is working; stop it first (stop_chat).", chat.name));
                }
                let title = format!("{} wants to delete the chat {}", caller.name, chat.name);
                let detail = format!(
                    "{} in {}: its messages, its own folder and saved state go for good. \
                     Its git branch and commits stay.",
                    chat.name, chat.project
                );
                if !ask(DELETE_CHAT, title, detail)? {
                    return no(&format!("{} was not deleted", chat.name));
                }
            }
            "list_archived" => {
                let archived = self.ops.archived();
                if archived.is_empty() {
                    return Ok("No archived chats.".into());
                }
                let lines: Vec<String> =
                    archived.iter().map(|a| format!("- {} ({})", a.name, a.project)).collect();
                return Ok(format!("{} archived chats:\n{}", archived.len(), lines.join("\n")));
            }
            "delete_archived" => {
                let wanted = call
                    .value
                    .as_deref()
                    .ok_or("delete_archived needs `value`: all, or chat names.")?;
                let archived = self.ops.archived();
                let chosen: Vec<&ArchivedInfo> = if wanted.eq_ignore_ascii_case("all") {
                    archived.iter().collect()
                } else {
                    let mut chosen = Vec::new();
                    for name in wanted.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                        let found = archived
                            .iter()
                            .find(|a| a.name.eq_ignore_ascii_case(name) || a.id == name);
                        chosen.push(
                            found.ok_or_else(|| format!("No archived chat is called {name}."))?,
                        );
                    }
                    chosen
                };
                if chosen.is_empty() {
                    return Ok("No archived chats to delete.".into());
                }
                let names: Vec<String> =
                    chosen.iter().map(|a| format!("{} ({})", a.name, a.project)).collect();
                let title = format!(
                    "{} wants to delete {} archived chat{}",
                    caller.name,
                    chosen.len(),
                    if chosen.len() == 1 { "" } else { "s" }
                );
                let detail = format!(
                    "{}. Their messages, own folders and saved state go for good; git branches stay.",
                    names.join(", ")
                );
                if !ask(DELETE_CHAT, title, detail)? {
                    return no("nothing was deleted");
                }
                call.ids = chosen.iter().map(|a| a.id.clone()).collect();
            }
            "delete_project" => {
                let name = call.project.as_deref().ok_or("delete_project needs `project`.")?;
                let project = self
                    .ops
                    .projects()
                    .into_iter()
                    .find(|p| p.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| format!("No project is called {name}."))?;
                let title = format!("{} wants to delete the project {}", caller.name, project.name);
                let detail = format!(
                    "{} and its {} chat{} go for good, with their history and own folders. \
                     The project folder {} and its files stay on disk.",
                    project.name,
                    project.chats,
                    if project.chats == 1 { "" } else { "s" },
                    project.path
                );
                if !ask(DELETE_CHAT, title, detail)? {
                    return no(&format!("{} was not deleted", project.name));
                }
            }
            "list_settings" => {
                let lines: Vec<String> = SETTINGS
                    .iter()
                    .map(|k| {
                        format!(
                            "{k} = {}",
                            self.ops.setting(k).unwrap_or_else(|| "(default)".into())
                        )
                    })
                    .collect();
                return Ok(lines.join("\n"));
            }
            "get_setting" => {
                let key = call.value.as_deref().ok_or("get_setting needs `value` = the key.")?;
                if !SETTINGS.contains(&key) {
                    return Err(format!(
                        "{key} is not a setting the Orchestrator may read; see list_settings."
                    ));
                }
                return Ok(format!(
                    "{key} = {}",
                    self.ops.setting(key).unwrap_or_else(|| "(default)".into())
                ));
            }
            "set_setting" => {
                let key = call.value.clone().ok_or("set_setting needs `value` = the key.")?;
                let value =
                    call.setting.clone().ok_or("set_setting needs `setting` = the new value.")?;
                if NOT_FOR_AGENTS.contains(&key.as_str()) {
                    return Err(format!(
                        "{key} is changed only by the user in Settings (it decides what agents may do, \
                         a sign-in, or updates)."
                    ));
                }
                if !SETTINGS.contains(&key.as_str()) {
                    return Err(format!("There is no setting {key}; see list_settings."));
                }
                let current = self.ops.setting(&key);
                if !same_kind(current.as_deref(), &value) {
                    return Err(format!(
                        "{key} is now {:?}; {value:?} is not the same kind of value.",
                        current.unwrap_or_default()
                    ));
                }
                if risky_setting(&key, &value) {
                    let title = format!("{} wants to change a setting", caller.name);
                    let detail = format!(
                        "{key}: {} → {value}. This lets agents or phones do more, or changes where \
                         things are kept.",
                        current.unwrap_or_else(|| "default".into())
                    );
                    if !ask(CHANGE_SETTING, title, detail)? {
                        return no(&format!("{key} was not changed"));
                    }
                }
            }
            "set_chat" => {
                let name = call.chat.as_deref().ok_or("set_chat needs `chat`.")?;
                if call.agent.is_none()
                    && call.model.is_none()
                    && call.effort.is_none()
                    && call.mode.is_none()
                {
                    return Err("set_chat needs agent, model, effort or mode.".into());
                }
                if let Some(mode) = &call.mode {
                    let known =
                        bhippi_protocol::PermissionMode::ALL.iter().any(|m| m.as_str() == mode);
                    if !known {
                        return Err(format!(
                            "There is no mode {mode}: ask, auto, auto-edit, plan or full-auto."
                        ));
                    }
                    if mode == "full-auto" {
                        if self.ops.setting(bhippi_core::BYPASS_ALLOWED_SETTING).as_deref()
                            != Some("on")
                        {
                            return Err(
                                "Full auto is off in Settings › Permissions (Allow Bypass \
                                permissions); only the user can turn it on."
                                    .into(),
                            );
                        }
                        let chat = self.ops.chat(name)?;
                        let title =
                            format!("{} wants {} to run in full auto", caller.name, chat.name);
                        let detail = format!(
                            "{} in {} would run commands and edit files without asking you.",
                            chat.name, chat.project
                        );
                        if !ask(CHANGE_SETTING, title, detail)? {
                            return no(&format!("{} keeps its mode", chat.name));
                        }
                    }
                }
            }
            _ => {}
        }
        self.ops.app_action(&call)
    }

    fn peers_tool() -> Value {
        tool(
            "peers",
            "This project's chats: count, status, folder, files changed. Call before editing \
             shared files.",
            json!({ "page": { "type": "integer", "minimum": 1 } }),
            &[],
        )
    }

    /// The read-only tools every chat gets (plan U12.2).
    fn awareness_tools() -> Vec<Value> {
        vec![
            tool(
                "chat_list",
                "Live chats and terminal tabs per project, with states; you marked.",
                json!({ "project": { "type": "string" } }),
                &[],
            ),
            tool("chat_status", "A chat's status.", json!({ "chat": chat_arg() }), &["chat"]),
            tool(
                "chat_result",
                "A chat's latest reply and whether it still works.",
                json!({ "chat": chat_arg() }),
                &["chat"],
            ),
            tool("app_state", "What Bhippi shows now.", json!({}), &[]),
        ]
    }

    fn handoff_tool() -> Value {
        tool(
            "handoff_create",
            "Hand this chat's work to another chat (new by default, same folder and branch), e.g. \
             to switch agent or model. Bhippi writes the brief unless you pass one. Use when the \
             user asks for a handoff.",
            json!({
                "agent": { "type": "string", "description": "Agent id (claude, codex, …). Default: yours." },
                "model": { "type": "string" },
                "note": { "type": "string", "description": "Added to the brief." },
                "brief": { "type": "string", "description": "Your own markdown brief." },
                "to_chat": { "type": "string", "description": "An idle existing chat instead (id or name)." },
                "project": { "type": "string", "description": "Another project for the new chat." },
            }),
            &[],
        )
    }

    /// The sub-chat tools: `spawn` adds subchat_spawn and subchat_send;
    /// `status` adds subchat_status and subchat_result (the Orchestrator has
    /// chat_status and chat_result instead).
    fn subchat_tools(spawn: bool, status: bool) -> Vec<Value> {
        let mut tools = Vec::new();
        if spawn {
            tools.push(tool(
                "subchat_spawn",
                "Start a parallel sub-chat on one independent part; it reports back. Returns its \
                 id.",
                json!({
                    "role": { "type": "string", "description": "Optional roster label. Unknown labels use Code.", "examples":TEAM_ROLES },
                    "brief": { "type": "string", "description": "Standalone brief: goal, context, constraints, how to verify." },
                    "agent": { "type": "string", "description": "Default: yours. ? lists agents, models, accounts, limits." },
                    "model": { "type": "string", "description": "Default: yours." },
                    "effort": { "type": "string", "description": "Default: yours." },
                    "mode": { "type": "string", "description": "auto, ask, accept-edits or plan. Default: yours." },
                    "workspace": { "type": "string", "enum": ["shared", "worktree"], "description": "worktree for parallel code edits." },
                    "account": { "type": "string", "description": "Default: rotation." },
                }),
                &["brief"],
            ));
            tools.push(tool(
                "subchat_send",
                "Message any chat or sub-chat by ID or name. Queued if busy.",
                json!({ "chat": chat_arg(), "text": { "type": "string" } }),
                &["chat", "text"],
            ));
        }
        tools.push(tool(
            "subchat_wait",
            "Block until chats you started finish (all, or the first with mode any) or the \
             timeout; returns their replies.",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "description": "Default: all still working." },
                "timeout_s": { "type": "integer", "minimum": 1, "maximum": MAX_WAIT_SECS, "description": "Default 180." },
                "mode": { "type": "string", "enum": ["all", "any"] },
            }),
            &[],
        ));
        if status {
            tools.push(tool(
                "subchat_status",
                "A sub-chat's status, or all of yours.",
                json!({ "chat": subchat_arg() }),
                &[],
            ));
            tools.push(tool(
                "subchat_result",
                "A sub-chat's reply; merge check|apply.",
                json!({ "chat": subchat_arg(), "merge": { "type": "string" } }),
                &["chat"],
            ));
        }
        tools.push(tool(
            "subchat_list",
            "Chats you started: roles, status, spend. website_plan: preview only.",
            json!({"website_plan": {"type":"boolean"}}),
            &[],
        ));
        tools
    }

    fn subchat(&self, caller: &Caller, name: &str, args: &Value) -> Result<String, String> {
        let me = caller.chat_id.as_deref().ok_or_else(|| {
            format!("{name} works only from a chat (its MCP path names the chat).")
        })?;
        match name {
            "subchat_spawn" if text_arg(args, "agent").as_deref() == Some("?") => {
                Ok(option_lines(&self.ops.agent_options(me)))
            }
            "subchat_spawn" => {
                if self.ops.is_orchestrator(me) {
                    return Err("The Orchestrator starts chats in projects with chat_spawn.".into());
                }
                let mode = text_arg(args, "mode").map(|m| PermissionMode::parse(&m));
                let workspace = match text_arg(args, "workspace") {
                    Some(w) => SubChatWorkspace::parse(&w).ok_or_else(|| {
                        format!("workspace must be \"shared\" or \"worktree\", not \"{w}\".")
                    })?,
                    None => SubChatWorkspace::Shared,
                };
                let (agent, note) = self.screen_agent(text_arg(args, "agent"));
                // A model belongs to the agent asked for, not to the fallback.
                let model = if note.is_some() { None } else { text_arg(args, "model") };
                // A roster label is optional presentation metadata. It
                // cannot elevate permissions or invalidate a valid brief.
                let role = text_arg(args, "role").map(|role| {
                    TEAM_ROLES
                        .into_iter()
                        .find(|r| r.eq_ignore_ascii_case(role.trim()))
                        .unwrap_or("Code")
                });
                let mut brief = required(args, "brief", name)?;
                if let Some(label) = role {
                    brief = format!(
                        "Team role: {label}. Report your result to the parent chat.\n{brief}"
                    );
                }
                let spawn = SubChatArgs {
                    brief,
                    agent,
                    model,
                    effort: text_arg(args, "effort"),
                    mode,
                    workspace,
                    account: if note.is_some() { None } else { text_arg(args, "account") },
                };
                let chat = self.ops.spawn_subchat(me, spawn)?;
                if let Some(label) = role {
                    self.ops.set_team_role(&chat.id, label);
                }
                let children = self.ops.subchats(me);
                let open = children
                    .iter()
                    .filter(|e| {
                        e.depth == 1
                            && (e.chat.id == chat.id || !bhippi_core::is_settled(e.chat.status))
                    })
                    .count();
                let max = self.ops.subchat_settings().max_children;
                let note = note.map(|n| format!("{n}\n")).unwrap_or_default();
                Ok(format!(
                    "{note}Started sub-chat {} with the brief ({open} of {max} open).\n{}\nIt \
                     works on its own. Wait for it with subchat_wait; if you end your turn first, \
                     its result is sent to you as a message.",
                    chat.name,
                    chat.line()
                ))
            }
            "subchat_send" => {
                let chat = self.ops.chat(&required(args, "chat", name)?)?;
                if chat.id == me {
                    return Err("Choose another chat from chat_list.".into());
                }
                let budget = self.ops.tree_budget(me);
                if let Some(refusal) = budget.refusal(name) {
                    return Err(refusal);
                }
                // Named as the sender: the receiving chat shows who it is from.
                let text = bhippi_protocol::relay_message(
                    me,
                    &self.ops.chat(me)?.name,
                    &required(args, "text", name)?,
                );
                let chat = self.ops.send(&chat.id, &text)?;
                Ok(format!("Sent to {}.\n{}", chat.name, chat.line()))
            }
            "subchat_status" => match text_arg(args, "chat") {
                Some(chat) => Ok(self.ops.own_chat(me, &chat)?.line()),
                None => self.subchat_list(me, false),
            },
            "subchat_result" => {
                let chat = self.ops.own_chat(me, &required(args, "chat", name)?)?;
                match text_arg(args, "merge").as_deref() {
                    Some("check") => return self.ops.merge(me, &chat.id, false),
                    Some("apply") => return self.ops.merge(me, &chat.id, true),
                    Some(other) => {
                        return Err(format!(
                            "merge must be \"check\" or \"apply\", not \"{other}\"."
                        ));
                    }
                    None => {}
                }
                let (chat, reply) = self.ops.result(&chat.id)?;
                if bhippi_core::is_settled(chat.status) {
                    self.ops.collect(&chat.id);
                }
                Ok(reply_block(&chat, reply))
            }
            "subchat_list" => {
                let mut report = self.subchat_list(me, true)?;
                if args.get("website_plan").and_then(Value::as_bool) == Some(true) {
                    report.push_str(&self.website_plan(me)?);
                }
                Ok(report)
            }
            "subchat_wait" => self.subchat_wait(me, args),
            _ => Err(format!("unknown tool {name}")),
        }
    }

    fn team(&self, caller: &Caller, args: &Value) -> Result<String, String> {
        let me = caller.chat_id.as_deref().ok_or("subchat_team works only from a chat.")?;
        if self.ops.is_orchestrator(me) {
            return Err("The Orchestrator starts chats in projects with chat_spawn.".into());
        }
        let settings = self.ops.subchat_settings();
        if !settings.enabled || !settings.team {
            return Err("Team runs are off (Settings › Sub-chats › Team runs).".into());
        }
        self.teams.call(self.ops.as_ref(), me, args)
    }

    fn website_plan(&self, me: &str) -> Result<String, String> {
        use bhippi_core::swarm::{Budget, MAX_LOCAL, Swarm};
        let overview = self.ops.overview(Some(me));
        let project =
            overview.my_project.as_deref().ok_or("Choose a project chat to plan its website.")?;
        let settings = self.ops.subchat_settings();
        let children = self.ops.subchats(me);
        let open = children
            .iter()
            .filter(|entry| entry.depth == 1 && !bhippi_core::is_settled(entry.chat.status))
            .count();
        let busy = children
            .iter()
            .filter(|entry| {
                matches!(
                    entry.chat.status,
                    ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Queued
                )
            })
            .count();
        let free = if settings.enabled && !self.ops.tree_budget(me).is_reached() {
            settings.max_children.saturating_sub(open).min(MAX_LOCAL.saturating_sub(busy))
        } else {
            0
        };
        let mut plan = Swarm::website(project, me, Budget::default())
            .map_err(|_| "The dashboard task graph is unavailable.".to_string())?;
        plan.set_capacity(free, 0);
        let first = plan.dispatch(0);
        let snapshot = plan.snapshot();
        let mut out = format!(
            "\nWebsite preview only. No agents started. {} tasks, at most {free} new local helpers. Respect existing permissions and owner constraints.",
            snapshot.tasks.len()
        );
        for task in snapshot.tasks {
            let ready =
                if first.iter().any(|lease| lease.task == task.id) { " [first wave]" } else { "" };
            out.push_str(&format!(
                "\n#{} {:?} - {}{ready}. Depends on {:?}. Evidence: {}",
                task.id,
                task.spec.need.role,
                task.spec.output,
                task.spec.dependencies,
                task.spec.need.verification
            ));
        }
        Ok(out)
    }

    fn subchat_list(&self, me: &str, with_limits: bool) -> Result<String, String> {
        let entries = self.ops.subchats(me);
        let mut out = if entries.is_empty() {
            "You have no sub-chats.".to_string()
        } else {
            entries
                .iter()
                .map(|e| {
                    let role = self
                        .ops
                        .team_role(&e.chat.id)
                        .map(|r| format!(" [{r}]"))
                        .unwrap_or_default();
                    format!("{}- {}{role}", "  ".repeat(e.depth.saturating_sub(1)), e.chat.line())
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        if with_limits {
            let settings = self.ops.subchat_settings();
            let open = entries.iter().filter(|e| e.depth == 1).count();
            let active = entries
                .iter()
                .filter(|e| e.depth == 1 && !bhippi_core::is_settled(e.chat.status))
                .count();
            let budget = self.ops.tree_budget(me);
            let summary = if open > settings.max_children {
                format!("{open} chats in history, {} concurrent slots", settings.max_children)
            } else {
                format!("{open} of {} open sub-chats", settings.max_children)
            };
            out.push_str(&format!(
                "\nLimits: {summary}, nesting up to {} deep{}. {active} active. Finished chats free their slots. This tree has \
                 spent {}{}.",
                settings.max_depth,
                if settings.enabled { "" } else { " (the user has turned new sub-chats off)" },
                budget.describe(),
                if budget.is_reached() { " (budget reached)" } else { "" }
            ));
        }
        Ok(out)
    }

    fn subchat_wait(&self, me: &str, args: &Value) -> Result<String, String> {
        let asked: Vec<String> = match args.get("ids") {
            Some(Value::Array(ids)) => {
                ids.iter().filter_map(Value::as_str).map(str::to_string).collect()
            }
            Some(Value::String(one)) => vec![one.clone()],
            _ => Vec::new(),
        };
        let chats: Vec<ChatInfo> = if asked.is_empty() {
            self.ops
                .subchats(me)
                .into_iter()
                .map(|e| e.chat)
                .filter(|c| !bhippi_core::is_settled(c.status))
                .collect()
        } else {
            asked.iter().map(|c| self.ops.own_chat(me, c)).collect::<Result<_, _>>()?
        };
        if chats.is_empty() {
            return Ok("None of your sub-chats is working; nothing to wait for. Read results \
                       with subchat_result or see them all with subchat_list."
                .into());
        }
        let secs = args
            .get("timeout_s")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_WAIT_SECS)
            .clamp(1, MAX_WAIT_SECS);
        let any = text_arg(args, "mode").is_some_and(|m| m.eq_ignore_ascii_case("any"));
        let ids: Vec<String> = chats.iter().map(|c| c.id.clone()).collect();
        let (now, finished) = self.ops.wait(&ids, any, Duration::from_secs(secs))?;
        let mut out = if finished {
            String::from("Done waiting.")
        } else {
            format!("Still working after {secs} s; wait again or check on them.")
        };
        for chat in &now {
            if bhippi_core::is_settled(chat.status) {
                let (chat, reply) = self.ops.result(&chat.id)?;
                self.ops.collect(&chat.id);
                out.push_str(&format!(
                    "\n\n## {}\n{}\n{}",
                    chat.name,
                    chat.line(),
                    reply_block(&chat, reply)
                ));
            } else {
                out.push_str(&format!("\n\n## {}\n{}", chat.name, chat.line()));
            }
        }
        Ok(out)
    }

    fn orchestration_tools() -> Vec<Value> {
        let project = || json!({ "type": "string", "description": "Project name." });
        vec![
            tool("project_list", "List the user's projects.", json!({}), &[]),
            tool(
                "project_create",
                "Create a project: a git folder under the user's Projects folder.",
                json!({ "name": { "type": "string", "description": "Folder name." } }),
                &["name"],
            ),
            tool(
                "project_open",
                "Show a project to the user.",
                json!({ "name": { "type": "string", "description": "Name or folder path." } }),
                &["name"],
            ),
            tool(
                "project_continue",
                "Show a project with its latest chat; returns that chat's status and reply.",
                json!({ "project": project() }),
                &["project"],
            ),
            tool(
                "chat_spawn",
                "Start an agent chat in a project with a brief; returns its id.",
                json!({
                    "project": project(),
                    "agent": { "type": "string", "description": "Agent id. Default: the user's." },
                    "model": { "type": "string" },
                    "brief": { "type": "string", "description": "Goal, context, constraints, how to verify." },
                }),
                &["project", "brief"],
            ),
            tool(
                "chat_send",
                "Send a message to a chat (queued if busy).",
                json!({ "chat": chat_arg(), "text": { "type": "string" } }),
                &["chat", "text"],
            ),
            tool(
                "chat_command",
                "Clear, compact, rewind or export a chat's conversation (\"self\": yours).",
                json!({
                    "chat": chat_arg(),
                    "command": { "type": "string", "enum": ["clear", "compact", "rewind", "export"] },
                    "args": { "type": "string" },
                }),
                &["chat", "command"],
            ),
            tool(
                "app_action",
                &format!(
                    "Do something in the Bhippi app for the user. Actions: {}. Panes: {}.",
                    bhippi_core::app_actions::ACTIONS
                        .iter()
                        .map(|(a, needs)| if needs.is_empty() {
                            (*a).to_string()
                        } else {
                            format!("{a} ({needs})")
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    bhippi_core::app_actions::PANES.join(", ")
                ),
                json!({
                    "action": {
                        "type": "string",
                        "enum": bhippi_core::app_actions::ACTIONS.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
                    },
                    "chat": chat_arg(),
                    "project": { "type": "string", "description": "Project name." },
                    "value": { "type": "string", "description": "New title, pane, file path, address, setting key, page or chat names." },
                    "setting": { "type": "string", "description": "set_setting: the new value." },
                    "agent": { "type": "string" },
                    "model": { "type": "string" },
                    "effort": { "type": "string" },
                    "mode": { "type": "string", "enum": ["ask", "auto", "auto-edit", "plan", "full-auto"] },
                }),
                &["action"],
            ),
            tool(
                "usage_limits",
                "The user's plan usage limits per agent account (5-hour, weekly…): percent used and when each resets.",
                json!({}),
                &[],
            ),
            tool(
                "app_navigate",
                "Show the user something.",
                json!({ "target": { "type": "string", "description": "home, mission control, settings [page], project <name> or chat <name>." } }),
                &["target"],
            ),
        ]
    }

    fn handoff(&self, caller: &Caller, args: &Value) -> Result<String, String> {
        let from = caller
            .chat_id
            .as_deref()
            .ok_or("handoff_create works only from a chat (its MCP path names the chat).")?;
        let request = HandoffArgs {
            agent: text_arg(args, "agent"),
            model: text_arg(args, "model"),
            note: text_arg(args, "note"),
            brief: text_arg(args, "brief"),
            to_chat: text_arg(args, "to_chat"),
            project: text_arg(args, "project"),
        };
        let chat = self.ops.handoff(from, request)?;
        Ok(format!(
            "Handed off to {}. The brief was sent to it; it continues on its own, and a short \
             report appears in this chat when it finishes its first turn.\n{}",
            chat.name,
            chat.line()
        ))
    }

    /// The chat `query` names, as `me` sees it (its own project first).
    fn lookup(&self, me: &str, query: &str) -> Result<OpenChat, String> {
        let overview = self.ops.overview(Some(me));
        match overview.resolve(query) {
            Ok(chat) => Ok(chat.clone()),
            // The Orchestrator's own chat is not among the user's chats.
            Err(miss) => match self.ops.chat(query) {
                Ok(info) if info.id == query => Ok(OpenChat {
                    id: info.id,
                    planet: info.name,
                    title: None,
                    project_id: String::new(),
                    project: info.project,
                    agent: info.agent,
                    model: info.model,
                    status: info.status,
                    parent: None,
                    archived: false,
                    me: query == me,
                    on_screen: false,
                    focused: false,
                    activity: None,
                    updated_at: 0,
                }),
                _ => Err(miss),
            },
        }
    }

    /// The read-only tools (plan U12.2), live at the time of the call.
    fn aware(&self, caller: &Caller, name: &str, args: &Value) -> Result<String, String> {
        let me = caller.chat_id.as_deref().ok_or_else(|| {
            format!("{name} works only from a chat (its MCP path names the chat).")
        })?;
        match name {
            "chat_list" => {
                self.ops.overview(Some(me)).inventory(text_arg(args, "project").as_deref())
            }
            "chat_status" => {
                Ok(awareness::status_line(&self.lookup(me, &required(args, "chat", name)?)?))
            }
            "chat_result" => {
                let chat = self.lookup(me, &required(args, "chat", name)?)?;
                let (_, reply) = self.ops.result(&chat.id)?;
                Ok(match reply {
                    Some(reply) => format!(
                        "{} Its latest reply:\n\n{}",
                        awareness::state(&chat),
                        bhippi_core::subchats::clip(&reply, 12_000)
                    ),
                    None => format!("{} It has not replied yet.", awareness::state(&chat)),
                })
            }
            "app_state" => Ok(self.app_state(me)),
            _ => Err(format!("unknown tool {name}")),
        }
    }

    /// `app_state`: what is on screen, the totals, the chats that work or
    /// wait, and (the Orchestrator) this run's spend.
    fn app_state(&self, me: &str) -> String {
        let view = self.ops.app_view();
        let overview = self.ops.overview(Some(me));
        let mut out = view.describe();
        out.push_str(&format!("\nChats: {}", overview.totals()));
        if let Some(chat) = overview.me() {
            out.push_str(&format!(" You are {} in {}.", chat.label(), chat.project));
        }
        let active: Vec<&OpenChat> = overview.open().filter(|c| c.working()).collect();
        if active.is_empty() {
            out.push_str("\nNo chat is running or waiting.");
        } else {
            out.push_str("\nRunning or waiting:");
            for chat in active {
                out.push_str(&format!(
                    "\n- {} — project {}, {}, {}",
                    chat.label(),
                    chat.project,
                    chat.agent,
                    chat.status.as_str()
                ));
            }
        }
        out.push_str("\nEvery chat: chat_list.");
        if self.ops.is_orchestrator(me) {
            let (used, max) = (self.ops.children(me), self.ops.max_children());
            let budget = self.ops.budget(me);
            let started = if max == 0 {
                format!("{used} chat{} started", if used == 1 { "" } else { "s" })
            } else {
                format!("{used} of {max} chats started")
            };
            out.push_str(&format!(
                "\nThis run: {started}, spent {}{}.",
                budget.describe(),
                if budget.is_reached() { " (budget reached)" } else { "" }
            ));
        }
        out
    }

    fn orchestrate(&self, caller: &Caller, name: &str, args: &Value) -> Result<String, String> {
        let me = caller.chat_id.as_deref().unwrap_or_default();
        if !self.ops.is_orchestrator(me) {
            return Err(format!("{name} is only available to the Bhippi Orchestrator."));
        }
        match name {
            "app_action" => self.app_action(caller, args),
            "project_list" => {
                let projects = self.ops.projects();
                if projects.is_empty() {
                    return Ok("No projects yet. Create one with project_create.".into());
                }
                Ok(projects
                    .iter()
                    .map(|p| format!("- {} — {} ({} chats)", p.name, p.path, p.chats))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "project_create" => {
                let project = self.ops.create_project(&required(args, "name", name)?)?;
                Ok(format!("Created project {} at {}.", project.name, project.path))
            }
            "project_open" => {
                let project = self.ops.open_project(&required(args, "name", name)?)?;
                Ok(format!("Showing {} to the user.", project.name))
            }
            "project_continue" => {
                let found = self.ops.continue_project(&required(args, "project", name)?)?;
                let project = &found.project;
                Ok(match found.chat {
                    None => format!(
                        "{} has no chats yet; a new chat is open in it. Start work there with \
                         chat_spawn.",
                        project.name
                    ),
                    Some((chat, reply)) => {
                        let reply = match reply {
                            Some(reply) => format!("Its latest reply:\n\n{reply}"),
                            None => "It has not replied yet.".into(),
                        };
                        format!(
                            "Showing {} with its latest chat, {}.\n{}\n{} {reply}",
                            project.name,
                            chat.name,
                            chat.line(),
                            state_line(&chat)
                        )
                    }
                })
            }
            "usage_limits" => {
                let now = bhippi_protocol::now_ms() / 1000;
                Ok(usage_lines(&self.ops.usage_limits(), now))
            }
            "app_navigate" => {
                let target = parse_nav_target(&required(args, "target", name)?)?;
                self.ops.navigate(target)
            }
            "chat_spawn" => {
                if let Some(refusal) = self.ops.budget(me).refusal(name) {
                    return Err(refusal);
                }
                let (used, max) = (self.ops.children(me), self.ops.max_children());
                // 0: no limit (the default).
                if max != 0 && used >= max {
                    return Err(format!(
                        "This Orchestrator run has already started {used} chats, the limit ({max}). \
                         Reuse one with chat_send, or ask the user to raise the limit in \
                         Settings › Orchestrator."
                    ));
                }
                let (agent, note) = self.screen_agent(text_arg(args, "agent"));
                // A model belongs to the agent asked for, not to the fallback.
                let model = if note.is_some() { None } else { text_arg(args, "model") };
                let spawn = SpawnArgs {
                    project: required(args, "project", name)?,
                    agent,
                    model,
                    brief: required(args, "brief", name)?,
                };
                let chat = self.ops.spawn(me, spawn)?;
                let note = note.map(|n| format!("{n}\n")).unwrap_or_default();
                let count = if max == 0 {
                    format!("chat {} this run", used + 1)
                } else {
                    format!("{} of {max} chats this run", used + 1)
                };
                Ok(format!(
                    "{note}Started {} with the brief ({count}).\n{}\nCheck on it with \
                     chat_status or chat_result.",
                    chat.name,
                    chat.line()
                ))
            }
            "chat_send" => {
                if let Some(refusal) = self.ops.budget(me).refusal(name) {
                    return Err(refusal);
                }
                // Named as the sender: the receiving chat shows who it is from.
                let text = bhippi_protocol::relay_message(
                    me,
                    "Orchestrator",
                    &required(args, "text", name)?,
                );
                let chat = self.ops.send(&required(args, "chat", name)?, &text)?;
                Ok(format!("Sent to {}.\n{}", chat.name, chat.line()))
            }
            "chat_command" => {
                let chat = required(args, "chat", name)?;
                // Its own conversation: "clear the orchestrator chat".
                let chat = if ["self", "me", "orchestrator", "this"]
                    .contains(&chat.trim().to_ascii_lowercase().as_str())
                {
                    me.to_string()
                } else {
                    chat
                };
                let command = required(args, "command", name)?;
                let command = command.trim().trim_start_matches('/').to_ascii_lowercase();
                self.ops.command(&chat, &command, text_arg(args, "args").as_deref())
            }
            _ => Err(format!("unknown tool {name}")),
        }
    }
}

impl ToolSet for ChatTools {
    /// Live widgets: reached through `more_tools` until a chat uses one.
    fn unlisted(&self, caller: &Caller) -> Vec<Value> {
        match caller.chat_id {
            Some(_) => crate::widget_tools::defs(),
            None => Vec::new(),
        }
    }

    fn list(&self, caller: &Caller) -> Vec<Value> {
        let Some(chat) = caller.chat_id.as_deref() else { return Vec::new() };
        let mut tools = vec![Self::handoff_tool()];
        if self.ops.is_orchestrator(chat) {
            // It starts chats with chat_spawn and reads them with chat_*.
            tools.extend(Self::subchat_tools(false, false));
            tools.extend(Self::orchestration_tools());
            tools.extend(Self::awareness_tools());
            return tools;
        }
        // What the project's other chats are doing, on demand.
        tools.push(Self::peers_tool());
        // Every chat, read-only (plan U12.2).
        tools.extend(Self::awareness_tools());
        // Sub-chats while the user allows them; with them off, the reading
        // tools only for a chat that still has sub-chats.
        let settings = self.ops.subchat_settings();
        let spawn = settings.enabled;
        if spawn || !self.ops.subchats(chat).is_empty() {
            tools.extend(Self::subchat_tools(spawn, true));
        }
        // Team runs only when the user turned them on (Settings › Sub-chats).
        if spawn && settings.team {
            tools.push(crate::team::tool());
        }
        tools
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        let result = match name {
            widget if crate::widget_tools::NAMES.contains(&widget) => caller
                .chat_id
                .as_deref()
                .ok_or_else(|| "Open a chat first.".to_string())
                .and_then(|chat| self.ops.widget(chat, widget, args)),
            "handoff_create" => self.handoff(caller, args),
            "peers" => match caller.chat_id.as_deref() {
                Some(me) if !self.ops.is_orchestrator(me) => {
                    let page = args.get("page").and_then(Value::as_u64).unwrap_or(1).max(1);
                    let page = usize::try_from(page).unwrap_or(1);
                    let offset = (page - 1).saturating_mul(PEERS_LIMIT);
                    let my_name = self
                        .ops
                        .overview(Some(me))
                        .me()
                        .map_or_else(|| caller.name.clone(), OpenChat::label);
                    self.ops
                        .peers(me, offset, PEERS_LIMIT)
                        .map(|(list, others)| peer_lines(&my_name, &list, others, page))
                }
                _ => return None,
            },
            _ if AWARENESS.contains(&name) => self.aware(caller, name, args),
            _ if SUBCHAT_TOOLS.contains(&name) => self.subchat(caller, name, args),
            "subchat_team" => self.team(caller, args),
            _ if ORCHESTRATION.contains(&name) => self.orchestrate(caller, name, args),
            _ => return None,
        };
        Some(result.map_or_else(ToolOutput::error, ToolOutput::text))
    }

    fn instructions(&self, caller: &Caller) -> Option<String> {
        let chat = caller.chat_id.as_deref()?;
        if self.ops.is_orchestrator(chat) {
            return Some(bhippi_core::orchestrator::PREAMBLE.to_string());
        }
        let settings = self.ops.subchat_settings();
        Some(match settings.enabled {
            true => format!("{AWARENESS_RULE}\n\n{}", bhippi_core::subchats::guide(&settings)),
            false => AWARENESS_RULE.to_string(),
        })
    }
}

/// Every tool the server offers: the chat tools, and the browser tools while
/// the user allows them.
pub struct AllTools {
    pub chats: ChatTools,
    pub browser: Option<crate::BrowserTools>,
    /// Read per request, so the setting applies at once.
    pub browser_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Computer use (the Orchestrator, and chats when allowed, while the user has it on).
    pub computer: Option<crate::ComputerTools>,
    /// Other apps (list, launch, headless runs) while the user allows it.
    pub apps: Option<crate::AppTools>,
    /// The Mobile pane's phone, once the user has opened that pane.
    pub mobile: Option<crate::MobileTools>,
    /// More tool sets every chat gets (the game engine's tools).
    pub extra: Vec<Arc<dyn ToolSet>>,
    /// The groups each chat has used through `more_tools` (H4.1).
    pub used: crate::more_tools::UsedGroups,
}

impl AllTools {
    /// Standing guidance for a chat's new session about the tools attached
    /// to it (computer use, other apps); `None` when neither is.
    pub fn standing_guidance(&self, chat_id: &str) -> Option<String> {
        let parts: Vec<&str> = [
            self.computer
                .as_ref()
                .filter(|c| c.attached(chat_id))
                .map(|_| crate::computer::GUIDANCE),
            self.apps.as_ref().filter(|a| a.attached()).map(|_| crate::apps::GUIDANCE),
            // Only where the tools are listed: every other chat would read
            // it for nothing.
            self.mobile
                .as_ref()
                .filter(|m| m.attached())
                .filter(|m| {
                    m.relevant(chat_id)
                        || self
                            .used
                            .has(chat_id, "mobile", || self.chats.saved_tool_groups(chat_id))
                })
                .map(|_| crate::mobile::GUIDANCE),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut parts: Vec<String> = parts.into_iter().map(String::from).collect();
        let caller = Caller { chat_id: Some(chat_id.to_string()), name: String::new() };
        parts.extend(self.extra.iter().filter_map(|t| t.instructions(&caller)));
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

impl AllTools {
    /// The tools listed for the caller and the ones it may use but are left
    /// out as not relevant now (harness plan H4.1). The Orchestrator gets
    /// everything it may use. A project chat gets computer use, the app
    /// tools, `browser_extract` and `browser_network` once it has used them,
    /// and the phone tools once it has used them or its project is a phone
    /// app; the game tools decide for themselves (all of them in a game's
    /// folder); picture and film tools come once one of their family was
    /// used, also for the Orchestrator.
    fn split(&self, caller: &Caller) -> (Vec<Value>, Vec<Value>) {
        let chat = caller.chat_id.as_deref().unwrap_or_default();
        let lead = !chat.is_empty() && self.chats.is_orchestrator(chat);
        let used = |group: &str| {
            !chat.is_empty() && self.used.has(chat, group, || self.chats.saved_tool_groups(chat))
        };
        let relevant = |group: &str| lead || used(group);
        let mut listed = self.chats.list(caller);
        let mut hidden = Vec::new();
        let widgets = self.chats.unlisted(caller);
        if let Some(browser) = self.browser.as_ref().filter(|_| (self.browser_enabled)()) {
            // Collecting rows and reading requests are rarer than reading:
            // they are listed once a chat has used them.
            for tool in browser.list(caller) {
                let rare = tool["name"].as_str().and_then(crate::more_tools::group);
                match rare.is_none_or(|g| chat.is_empty() || relevant(g)) {
                    true => listed.push(tool),
                    false => hidden.push(tool),
                }
            }
        }
        let mut place = |defs: Vec<Value>, show: bool| match show {
            true => listed.extend(defs),
            false => hidden.extend(defs),
        };
        if !chat.is_empty() {
            place(vec![crate::video::definition()], relevant("video"));
            place(widgets, relevant("widgets"));
        }
        if let Some(computer) = &self.computer {
            place(computer.list(caller), relevant("computer"));
        }
        if let Some(apps) = &self.apps {
            place(apps.list(caller), relevant("apps"));
        }
        if let Some(mobile) = &self.mobile {
            place(mobile.list(caller), relevant("mobile") || mobile.relevant(chat));
        }
        for extra in &self.extra {
            listed.extend(extra.list(caller));
            for def in extra.unlisted(caller) {
                let group = def["name"].as_str().and_then(crate::more_tools::group);
                match group.is_some_and(used) {
                    true => listed.push(def),
                    false => hidden.push(def),
                }
            }
        }
        // The screener for big files (H3.4) is always one call away.
        if !chat.is_empty() {
            hidden.push(crate::screen_file::definition());
        }
        // Also while a group could be switched on mid-session (computer use,
        // app tools, the phone): the session keeps its tool list, so this is
        // how it reaches them (H4.3).
        let switchable = self.computer.is_some() || self.apps.is_some() || self.mobile.is_some();
        if !chat.is_empty() && (!hidden.is_empty() || switchable) {
            listed.push(crate::more_tools::definition());
        }
        (listed, hidden)
    }

    /// `more_tools`: an unlisted tool's parameters, or a call to it.
    fn more_tools(&self, caller: &Caller, args: &Value) -> ToolOutput {
        use crate::more_tools as more;
        let name = args.get("name").and_then(Value::as_str).unwrap_or_default();
        if name == more::NAME {
            return ToolOutput::error("Give the name of another tool.");
        }
        let (listed, hidden) = self.split(caller);
        let def = hidden.iter().chain(&listed).find(|d| d["name"] == name);
        match args.get("arguments").filter(|a| a.is_object() || a.is_string()) {
            Some(inner) => {
                // Inner arguments are repaired like any direct call's (H1.5).
                let inner = match def {
                    Some(d) => {
                        match crate::lenient::prepare(name, &d["inputSchema"], inner.clone()) {
                            Ok(repaired) => repaired,
                            // "With only the name", some models still send
                            // an empty object.
                            Err(_) if inner.as_object().is_some_and(|o| o.is_empty()) => {
                                return more::describe(d);
                            }
                            // They may never have seen the parameters.
                            Err(problems) => {
                                let schema = &d["inputSchema"];
                                return ToolOutput::error(format!(
                                    "{problems}\nIts parameters: {schema}"
                                ));
                            }
                        }
                    }
                    None => inner.clone(),
                };
                if let Some(chat) = caller.chat_id.as_deref() {
                    self.used.mark(
                        chat,
                        name,
                        || self.chats.saved_tool_groups(chat),
                        |groups| self.chats.save_tool_groups(chat, groups),
                    );
                }
                self.call(caller, name, &inner).unwrap_or_else(|| more::unknown(name, &hidden))
            }
            None => def.map(more::describe).unwrap_or_else(|| {
                more::find(name, hidden.iter().chain(&listed))
                    .unwrap_or_else(|| more::unknown(name, &hidden))
            }),
        }
    }
}

impl ToolSet for AllTools {
    fn list(&self, caller: &Caller) -> Vec<Value> {
        self.split(caller).0
    }

    fn unlisted(&self, caller: &Caller) -> Vec<Value> {
        self.split(caller).1
    }

    fn instructions(&self, caller: &Caller) -> Option<String> {
        let browser = self.browser.as_ref().filter(|_| (self.browser_enabled)());
        let parts: Vec<String> = [
            self.chats.instructions(caller),
            browser.and_then(|b| b.instructions(caller)),
            self.computer.as_ref().and_then(|c| c.instructions(caller)),
        ]
        .into_iter()
        .flatten()
        .chain(
            self.list(caller)
                .iter()
                .any(|t| t["name"] == crate::more_tools::NAME)
                .then(|| crate::more_tools::RULE.to_string()),
        )
        .collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    /// Answers longer than [`crate::spill::LIMIT`] go to a file in the
    /// chat's folder; the agent gets the head and the path (H4.6).
    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        let output = self.call_unspilled(caller, name, args)?;
        let folder = caller.chat_id.as_deref().and_then(|c| self.chats.chat_folder(c));
        Some(crate::spill::spill(output, folder.as_deref(), name, args))
    }
}

impl AllTools {
    fn call_unspilled(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        if name == crate::more_tools::NAME {
            return Some(self.more_tools(caller, args));
        }
        if name == "video_frames" {
            let chat = caller.chat_id.as_deref()?;
            let folder = self.chats.chat_folder(chat)?;
            return Some(
                crate::video::frames(&folder, args, || self.chats.ops.video_attachments(chat))
                    .unwrap_or_else(ToolOutput::error),
            );
        }
        if name == crate::screen_file::NAME {
            let chat = caller.chat_id.as_deref()?;
            return Some(crate::screen_file::run(self.chats.chat_folder(chat).as_deref(), args));
        }
        if let Some(output) = self.chats.call(caller, name, args) {
            return Some(output);
        }
        if let Some(output) = self.computer.as_ref().and_then(|c| c.call(caller, name, args)) {
            return Some(output);
        }
        if let Some(output) = self.apps.as_ref().and_then(|a| a.call(caller, name, args)) {
            return Some(output);
        }
        if let Some(output) = self.mobile.as_ref().and_then(|m| m.call(caller, name, args)) {
            return Some(output);
        }
        if let Some(output) = self.extra.iter().find_map(|t| t.call(caller, name, args)) {
            return Some(output);
        }
        let browser = self.browser.as_ref()?;
        if !(self.browser_enabled)() {
            return name.starts_with("browser_").then(|| {
                ToolOutput::error("The user has turned the browser tools off in Settings.")
            });
        }
        browser.call(caller, name, args)
    }
}

/// [`ChatOps`] over the core.
pub struct CoreChatOps {
    hub: ChatHub,
    /// The Orchestrator's workspace folder (a hidden project).
    orchestrator_dir: PathBuf,
    /// Where `project_create` makes folders (read per call: it is a setting).
    projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
}

/// Settings keys the app writes that the tools read.
pub const DEFAULT_AGENT_KEY: &str = "default_agent";
pub const DEFAULT_MODE_KEY: &str = "default_mode";

impl CoreChatOps {
    pub fn new(
        hub: ChatHub,
        orchestrator_dir: PathBuf,
        projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    ) -> Self {
        Self { hub, orchestrator_dir, projects_root }
    }

    fn orchestrator_project_id(&self) -> Option<String> {
        self.hub.orchestrator_project(&self.orchestrator_dir).ok().map(|p| p.id)
    }

    /// A chat by id, else by planet name or title in any case (open chats
    /// before archived ones); a miss lists the chats there are and the
    /// closest names.
    fn find_chat(&self, chat: &str) -> Result<Chat, String> {
        if let Ok(found) = self.hub.chat(chat) {
            return Ok(found);
        }
        let overview = self.hub.overview(None);
        let id = overview.resolve(chat)?.id.clone();
        self.hub.chat(&id).map_err(|e| e.to_string())
    }

    fn info(&self, chat: &Chat) -> ChatInfo {
        let project = self.hub.project(&chat.project_id).map(|p| p.name).unwrap_or_default();
        ChatInfo {
            id: chat.id.clone(),
            name: chat.planet_name.clone(),
            project,
            agent: self.hub.agent_name(&chat.agent_id),
            model: chat.model.clone(),
            status: chat.status,
            branch: chat.branch.clone(),
        }
    }

    fn find_project(&self, name: &str) -> Result<bhippi_protocol::Project, String> {
        let projects = self.hub.with_store(|s| s.list_projects()).map_err(|e| e.to_string())?;
        let wanted = name.trim();
        projects
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(wanted) || p.path.eq_ignore_ascii_case(wanted))
            .cloned()
            .ok_or_else(|| {
                let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
                format!("There is no project \"{wanted}\". Projects: {}.", names.join(", "))
            })
    }

    fn project_info(&self, project: &bhippi_protocol::Project) -> ProjectInfo {
        let chats =
            self.hub.with_store(|s| s.count_active_chats_in_project(&project.id)).unwrap_or(0);
        ProjectInfo { name: project.name.clone(), path: project.path.clone(), chats }
    }

    /// The id of `agent`'s account named `asked` (label, shown name or id,
    /// any case); `None` for its own sign-in ("default"); else which exist.
    fn resolve_account(&self, agent: &str, asked: &str) -> Result<Option<String>, String> {
        let asked = asked.trim();
        if ["default", "own sign-in", "own"].iter().any(|d| d.eq_ignore_ascii_case(asked)) {
            return Ok(None);
        }
        let accounts =
            self.hub.with_store(|s| s.list_accounts(Some(agent))).map_err(|e| e.to_string())?;
        let found = accounts.iter().find(|a| {
            a.id == asked
                || a.label.eq_ignore_ascii_case(asked)
                || a.shown_name().eq_ignore_ascii_case(asked)
        });
        match found {
            Some(a) if !a.enabled => Err(format!("Account \"{asked}\" is switched off.")),
            Some(a) => Ok(Some(a.id.clone())),
            None if accounts.is_empty() => Err(format!(
                "{} has no added accounts; omit account to use its own sign-in.",
                self.hub.agent_name(agent)
            )),
            None => Err(format!(
                "{} has no account \"{asked}\". Accounts: {}.",
                self.hub.agent_name(agent),
                accounts
                    .iter()
                    .map(|a| format!("\"{}\"", a.shown_name()))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// The model ids an agent's CLI listed last.
    fn known_models(&self, agent: &str) -> Vec<String> {
        self.hub
            .with_store(|s| s.get_setting(&format!("{KNOWN_MODELS_PREFIX}{agent}")).ok().flatten())
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    /// Refuses a model that is another agent's: such a chat can only fail.
    /// A name nobody lists is let through, CLIs know more than they list.
    fn check_model(&self, agent: &str, model: Option<&str>) -> Result<(), String> {
        let Some(model) = model else { return Ok(()) };
        let listed: Vec<(String, Vec<String>)> = self
            .hub
            .agent_ids()
            .into_iter()
            .map(|id| (id.clone(), self.known_models(&id)))
            .collect();
        anothers_model(agent, model, &listed).map_or(Ok(()), Err)
    }

    fn check_agent(&self, agent: &str) -> Result<(), String> {
        if self.hub.has_agent(agent) {
            Ok(())
        } else {
            Err(format!(
                "There is no agent \"{agent}\". Agents: {}.",
                self.hub.agent_ids().join(", ")
            ))
        }
    }
}

/// Why `agent` cannot take `model`, when `listed` says that it is another's.
fn anothers_model(agent: &str, model: &str, listed: &[(String, Vec<String>)]) -> Option<String> {
    let own = &listed.iter().find(|(id, _)| id == agent)?.1;
    if own.is_empty() || own.iter().any(|m| m == model) {
        return None;
    }
    let (other, _) = listed.iter().find(|(_, models)| models.iter().any(|m| m == model))?;
    Some(format!(
        "The model \"{model}\" is one of {other}, not of {agent}. Pass agent \"{other}\", omit \
         model for {agent}'s default, or use one of: {}.",
        own.join(", ")
    ))
}

impl ChatOps for CoreChatOps {
    fn on_chat_stopped(&self, callback: bhippi_core::ControlEnd) {
        self.hub.on_chat_stopped(callback);
    }

    fn video_attachments(&self, chat_id: &str) -> Vec<PathBuf> {
        let events = self.hub.read_long(|st| st.conversation_events(chat_id).unwrap_or_default());
        bhippi_protocol::since_last_clear(bhippi_protocol::visible_events(events))
            .into_iter()
            .filter_map(|event| match event {
                bhippi_protocol::AgentEvent::UserMessage { files, .. } => Some(files),
                _ => None,
            })
            .flatten()
            .map(PathBuf::from)
            .collect()
    }

    fn chat_folder(&self, chat_id: &str) -> Option<PathBuf> {
        self.hub.with_store(|st| {
            let chat = st.chat(chat_id).ok()??;
            let project = st.project(&chat.project_id).ok()??;
            let worktree = st.chat_workspace(chat_id).ok().and_then(|w| w.worktree_path);
            Some(worktree.unwrap_or_else(|| PathBuf::from(project.path)))
        })
    }

    fn saved_tool_groups(&self, chat_id: &str) -> Option<String> {
        let key = crate::more_tools::setting_key(chat_id);
        self.hub.with_store(|st| st.get_setting(&key).ok().flatten())
    }

    fn save_tool_groups(&self, chat_id: &str, groups: &str) {
        let key = crate::more_tools::setting_key(chat_id);
        // Best effort: unsaved, the group is listed again after it is next used.
        let _ = self.hub.with_store(|st| st.set_setting(&key, groups));
    }

    fn agent_options(&self, me: &str) -> Vec<AgentOption> {
        let now = bhippi_protocol::now_ms() / 1000;
        let off = self.agents_off();
        let mine = self.find_chat(me).ok();
        let my_account = self.hub.with_store(|s| s.chat_account_id(me).ok().flatten());
        let limits: std::collections::HashMap<String, bhippi_protocol::LimitsSnapshot> =
            self.hub.with_store(|s| s.all_usage_limits()).unwrap_or_default().into_iter().collect();
        let limit_text = |key: &str| {
            limits
                .get(key)
                .and_then(|snap| snap.most_used(now))
                .map(|w| format!("{} {}% used", w.label, w.shown_pct(now)))
        };
        self.hub
            .agent_ids()
            .into_iter()
            .filter(|id| !off.contains(id))
            .map(|id| {
                let models = self.known_models(&id);
                let accounts = self
                    .hub
                    .with_store(|s| s.list_accounts(Some(&id)))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| {
                        let state = if !a.enabled {
                            "off".to_string()
                        } else if a.needs_login {
                            "needs sign-in".to_string()
                        } else {
                            match a.exhausted_until {
                                Some(until) if until > now => {
                                    let mins = (until - now) / 60;
                                    format!("used up for {}h {}m", mins / 60, mins % 60)
                                }
                                _ => "ready".to_string(),
                            }
                        };
                        AccountOption {
                            label: a.shown_name(),
                            state,
                            limit: limit_text(&a.id),
                            current: my_account.as_deref() == Some(a.id.as_str()),
                        }
                    })
                    .collect::<Vec<_>>();
                let own = format!("{id}:default");
                let mut accounts = accounts;
                if let Some(limit) = limit_text(&own) {
                    let current = accounts.is_empty() || my_account.is_none();
                    accounts.insert(
                        0,
                        AccountOption {
                            label: "own sign-in".into(),
                            state: "ready".into(),
                            limit: Some(limit),
                            current: current && mine.as_ref().is_some_and(|c| c.agent_id == id),
                        },
                    );
                }
                AgentOption {
                    name: self.hub.agent_name(&id),
                    current: mine.as_ref().is_some_and(|c| c.agent_id == id),
                    models,
                    accounts,
                    id,
                }
            })
            .collect()
    }

    fn usage_limits(&self) -> Vec<(String, bhippi_protocol::LimitsSnapshot)> {
        let readings = self.hub.with_store(|s| s.all_usage_limits()).unwrap_or_default();
        readings
            .into_iter()
            .map(|(key, snapshot)| {
                let agent = self.hub.agent_name(&snapshot.agent_id);
                let account = if key.ends_with(":default") {
                    "own sign-in".to_string()
                } else {
                    self.hub
                        .with_store(|s| s.account(&key))
                        .ok()
                        .flatten()
                        .map_or_else(|| key.clone(), |a| a.shown_name())
                };
                (format!("{agent} · {account}"), snapshot)
            })
            .collect()
    }

    fn peers(
        &self,
        chat_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<PeerInfo>, usize), String> {
        self.hub.peers(chat_id, offset, limit).map_err(|e| e.to_string())
    }

    fn overview(&self, me: Option<&str>) -> Overview {
        self.hub.overview(me)
    }

    fn agents_off(&self) -> Vec<String> {
        self.hub.with_store(|s| bhippi_core::providers::off(s))
    }

    fn widget(&self, chat: &str, tool: &str, args: &Value) -> Result<String, String> {
        crate::widget_tools::call(&self.hub, chat, tool, args)
    }

    fn fallback_agent(&self) -> Option<String> {
        let default = self.hub.with_store(|s| s.get_setting(DEFAULT_AGENT_KEY).ok().flatten());
        let agent = bhippi_core::providers::pick_agent(
            default.as_deref().unwrap_or(""),
            &[bhippi_core::orchestrator::DEFAULT_AGENT],
            &self.hub.agent_ids(),
            &self.agents_off(),
        );
        self.hub.has_agent(&agent).then_some(agent)
    }

    fn is_orchestrator(&self, chat_id: &str) -> bool {
        let Ok(chat) = self.hub.chat(chat_id) else { return false };
        self.orchestrator_project_id().is_some_and(|id| id == chat.project_id)
    }

    fn max_children(&self) -> usize {
        self.hub.with_store(|s| OrchestratorSettings::load(s)).max_children
    }

    fn children(&self, chat_id: &str) -> usize {
        self.hub.with_store(|s| s.count_children(chat_id, ChatOrigin::Orchestrator)).unwrap_or(0)
    }

    fn projects(&self) -> Vec<ProjectInfo> {
        let projects = self.hub.with_store(|s| s.list_projects()).unwrap_or_default();
        projects.iter().map(|p| self.project_info(p)).collect()
    }

    fn create_project(&self, name: &str) -> Result<ProjectInfo, String> {
        let project =
            self.hub.create_project(&(self.projects_root)(), name).map_err(|e| e.to_string())?;
        Ok(self.project_info(&project))
    }

    fn open_project(&self, name: &str) -> Result<ProjectInfo, String> {
        let project = self.find_project(name)?;
        self.hub.notify(HubNotice::ShowProject(project.id.clone()));
        Ok(self.project_info(&project))
    }

    fn spawn(&self, parent_chat_id: &str, args: SpawnArgs) -> Result<ChatInfo, String> {
        let project = self.find_project(&args.project)?;
        let (default_agent, mode) = self.hub.with_store(|s| {
            let agent = s.get_setting(DEFAULT_AGENT_KEY).ok().flatten();
            let mode = s.get_setting(DEFAULT_MODE_KEY).ok().flatten();
            (agent, mode.map_or(PermissionMode::Auto, |m| PermissionMode::parse(&m)))
        });
        let agent = match args.agent {
            Some(agent) => agent,
            None => bhippi_core::providers::pick_agent(
                default_agent.as_deref().unwrap_or(""),
                &[bhippi_core::orchestrator::DEFAULT_AGENT],
                &self.hub.agent_ids(),
                &self.agents_off(),
            ),
        };
        self.check_agent(&agent)?;
        self.check_model(&agent, args.model.as_deref())?;
        // Full auto is never chosen by the Orchestrator on its own.
        let mode = if mode == PermissionMode::FullAuto { PermissionMode::Auto } else { mode };
        let chat = self
            .hub
            .create_chat(NewChat {
                project_id: project.id,
                agent_id: agent,
                model: args.model,
                effort: None,
                mode,
                origin: ChatOrigin::Orchestrator,
                parent_chat_id: Some(parent_chat_id.to_string()),
                placement: Placement::Auto,
            })
            .map_err(|e| e.to_string())?;
        self.hub.send(&chat.id, &args.brief).map_err(|e| e.to_string())?;
        Ok(self.info(&chat))
    }

    fn send(&self, chat: &str, text: &str) -> Result<ChatInfo, String> {
        let chat = self.find_chat(chat)?;
        self.hub.send(&chat.id, text).map_err(|e| e.to_string())?;
        Ok(self.info(&self.hub.chat(&chat.id).unwrap_or(chat)))
    }

    fn chat(&self, chat: &str) -> Result<ChatInfo, String> {
        Ok(self.info(&self.find_chat(chat)?))
    }

    fn app_action(&self, call: &AppActionArgs) -> Result<String, String> {
        use bhippi_core::app_actions::{AppAction, PANES, WindowAsk, pane};
        let act = call.action.as_str();
        let show = |action| self.hub.notify(HubNotice::AppAction(action));
        let value = || call.value.as_deref().ok_or_else(|| format!("{act} needs `value`."));
        let chat = || -> Result<Chat, String> {
            let name = call.chat.as_deref().ok_or_else(|| format!("{act} needs `chat`."))?;
            let chat = self.find_chat(name)?;
            if self.orchestrator_project_id().is_some_and(|id| id == chat.project_id) {
                return Err("That is the Orchestrator's own chat.".into());
            }
            Ok(chat)
        };
        match act {
            "new_chat" => {
                let name = call.project.as_deref().ok_or("new_chat needs `project`.")?;
                let project = self.find_project(name)?;
                show(AppAction::NewChat(project.id));
                Ok(format!("A new chat is open in {}.", project.name))
            }
            "stop_chat" => {
                let chat = chat()?;
                self.hub.interrupt(&chat.id);
                Ok(format!("Stopped {}.", chat.planet_name))
            }
            "rename_chat" => {
                let chat = chat()?;
                let title = value()?;
                self.hub
                    .with_store(|s| s.rename_chat(&chat.id, title))
                    .map_err(|e| e.to_string())?;
                self.hub.notify(HubNotice::ChatsChanged);
                Ok(format!("{} is now called \"{title}\".", chat.planet_name))
            }
            "archive_chat" => {
                let chat = chat()?;
                if chat.archived {
                    return Ok(format!("{} is already archived.", chat.planet_name));
                }
                show(AppAction::ArchiveChat(chat.id));
                Ok(format!(
                    "Archived {} (Settings › Archived chats brings it back).",
                    chat.planet_name
                ))
            }
            "restore_chat" => {
                let chat = chat()?;
                if !chat.archived {
                    return Ok(format!("{} is not archived.", chat.planet_name));
                }
                show(AppAction::RestoreChat(chat.id));
                Ok(format!("{} is back in its project.", chat.planet_name))
            }
            "delete_chat" => {
                let chat = chat()?;
                show(AppAction::DeleteChats(vec![chat.id]));
                Ok(format!("Deleting {} and what it stored.", chat.planet_name))
            }
            "delete_archived" => {
                if call.ids.is_empty() {
                    return Ok("No archived chats to delete.".into());
                }
                let n = call.ids.len();
                show(AppAction::DeleteChats(call.ids.clone()));
                Ok(format!(
                    "Deleting {n} archived chat{} and what they stored.",
                    if n == 1 { "" } else { "s" }
                ))
            }
            "set_chat" => {
                let chat = chat()?;
                if let Some(agent) = &call.agent {
                    self.check_agent(agent)?;
                }
                let agent = call.agent.as_deref().unwrap_or(&chat.agent_id);
                self.check_model(agent, call.model.as_deref())?;
                let mode = call.mode.as_deref().map(PermissionMode::parse);
                show(AppAction::ChatSettings {
                    chat: chat.id,
                    agent: call.agent.clone(),
                    model: call.model.clone(),
                    effort: call.effort.clone(),
                    mode,
                });
                let mut set = Vec::new();
                for (what, v) in [
                    ("agent", &call.agent),
                    ("model", &call.model),
                    ("effort", &call.effort),
                    ("mode", &call.mode),
                ] {
                    if let Some(v) = v {
                        set.push(format!("{what} {v}"));
                    }
                }
                Ok(format!(
                    "{} now uses {} from its next message.",
                    chat.planet_name,
                    set.join(", ")
                ))
            }
            "create_project" => {
                let name = call
                    .project
                    .as_deref()
                    .or(call.value.as_deref())
                    .ok_or("create_project needs `project`.")?;
                let project = self.create_project(name)?;
                Ok(format!("Made the project {} at {}.", project.name, project.path))
            }
            "open_project" => {
                let name = call.project.as_deref().ok_or("open_project needs `project`.")?;
                let project = self.open_project(name)?;
                Ok(format!("Showing {}.", project.name))
            }
            "remove_project" | "delete_project" => {
                let name =
                    call.project.as_deref().ok_or_else(|| format!("{act} needs `project`."))?;
                let project = self.find_project(name)?;
                if self.orchestrator_project_id().is_some_and(|id| id == project.id) {
                    return Err("That is the Orchestrator's own project.".into());
                }
                if act == "remove_project" {
                    show(AppAction::RemoveProject(project.id));
                    Ok(format!(
                        "{} is off the projects list; adding its folder again brings its chats back.",
                        project.name
                    ))
                } else {
                    show(AppAction::DeleteProject(project.id));
                    Ok(format!(
                        "Deleting {} and its chats; its folder on disk stays.",
                        project.name
                    ))
                }
            }
            "set_setting" => {
                let key = value()?;
                let new = call.setting.as_deref().ok_or("set_setting needs `setting`.")?;
                self.hub.with_store(|s| s.set_setting(key, new)).map_err(|e| e.to_string())?;
                show(AppAction::SettingChanged(key.to_string()));
                Ok(format!("{key} is now {new}."))
            }
            "mission_control" => {
                self.hub
                    .notify(HubNotice::Navigate(bhippi_core::app_nav::NavTarget::MissionControl));
                Ok("Showing Mission Control.".into())
            }
            "show_settings" => {
                let page = match call.value.as_deref() {
                    Some(name) => Some(
                        bhippi_core::app_nav::settings_section(name)
                            .ok_or_else(|| format!("There is no Settings page \"{name}\"."))?
                            .to_string(),
                    ),
                    None => None,
                };
                let said = page.clone().unwrap_or_else(|| "Settings".into());
                self.hub
                    .notify(HubNotice::Navigate(bhippi_core::app_nav::NavTarget::Settings(page)));
                Ok(format!("Showing {said}."))
            }
            "show_phone_pairing" => {
                self.hub.notify(HubNotice::Navigate(bhippi_core::app_nav::NavTarget::Settings(
                    Some("Phone".into()),
                )));
                Ok("Showing Settings › Phone, with its pairing code and QR for the user to scan."
                    .into())
            }
            "phone_status" => Ok(match self.app_view().phone {
                Some(phone) => format!("Phone mode: {phone}."),
                None => "The app window is not open, so phone mode is unknown.".into(),
            }),
            "open_file" => {
                let path = value()?;
                // In the named chat's or project's folder; else in the one
                // of the chat in front, which the window knows.
                let folder = if call.chat.is_some() {
                    self.chat_folder(&chat()?.id)
                } else if let Some(name) = &call.project {
                    Some(PathBuf::from(self.find_project(name)?.path))
                } else {
                    None
                };
                let at = match folder {
                    Some(folder) => folder.join(path).to_string_lossy().into_owned(),
                    None => path.to_string(),
                };
                let ask = WindowAsk::Show { panel: "file", at: Some(at) };
                self.hub.ask_window("", ask).map(|a| a.said)
            }
            "show_pane" | "close_pane" => {
                let name = value()?;
                let panel = pane(name).ok_or_else(|| {
                    format!("There is no pane \"{name}\". Panes: {}.", PANES.join(", "))
                })?;
                let ask = match act {
                    "show_pane" => WindowAsk::Show { panel, at: None },
                    _ => WindowAsk::Close { panel },
                };
                self.hub.ask_window("", ask).map(|a| a.said)
            }
            "toggle_pane" => {
                let name = value()?;
                let found = pane(name).ok_or_else(|| {
                    format!("There is no pane \"{name}\". Panes: {}.", PANES.join(", "))
                })?;
                show(AppAction::TogglePane(found));
                Ok(format!("Toggled the {found} pane."))
            }
            "toggle_sidebar" => {
                show(AppAction::ToggleSidebar);
                Ok("Toggled the sidebar.".into())
            }
            "switch_theme" => {
                show(AppAction::SwitchTheme);
                Ok("Switched between light and dark.".into())
            }
            "reset_layout" => {
                show(AppAction::ResetLayout);
                Ok("The panels are back to the default layout.".into())
            }
            "open_browser" => {
                show(AppAction::OpenBrowser(call.value.clone()));
                Ok(match &call.value {
                    Some(url) => format!("Opening {url} in the Browser pane."),
                    None => "Showing the Browser pane.".into(),
                })
            }
            other => Err(format!("There is no action \"{other}\".")),
        }
    }

    fn command(&self, chat: &str, command: &str, args: Option<&str>) -> Result<String, String> {
        use bhippi_protocol::ChatAction;
        let chat = self.find_chat(chat)?;
        let name = chat.planet_name.clone();
        let busy = !matches!(chat.status, ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error);
        let after = if busy { " once its current turn ends" } else { "" };
        let act = |action| self.hub.chat_action(&chat.id, action).map_err(|e| e.to_string());
        match command {
            "clear" | "reset" | "new" => {
                act(ChatAction::Clear)?;
                Ok(format!(
                    "{name}'s conversation is cleared{after}: its agent starts fresh with the \
                     next message; the chat shows only what comes next."
                ))
            }
            "compact" => {
                let instructions = args.map(str::to_owned).filter(|a| !a.trim().is_empty());
                act(ChatAction::Compact { instructions })?;
                Ok(format!("{name}'s conversation is being compacted{after}."))
            }
            "rewind" | "undo" => {
                let text = self.hub.rewind_last(&chat.id).map_err(|e| e.to_string())?;
                let text: String = text.chars().take(80).collect();
                Ok(format!("Rewound {name} to before its last message (\"{text}\")."))
            }
            "export" => {
                let path = self.hub.export_chat(&chat.id).map_err(|e| e.to_string())?;
                Ok(format!("Saved {name}'s conversation to {}.", path.display()))
            }
            other => {
                Err(format!("Unknown command \"{other}\". Use clear, compact, rewind or export."))
            }
        }
    }

    fn merge(&self, me: &str, child: &str, apply: bool) -> Result<String, String> {
        let check = self.hub.merge_subchat(me, child, apply).map_err(|e| e.to_string())?;
        let mut out = check.report();
        if apply && check.clean() && check.commits > 0 {
            out.push_str(" Merged.");
        } else if apply && !check.clean() {
            out.push_str(" Not merged: resolve the conflicts on its branch first.");
        }
        Ok(out)
    }

    fn result(&self, chat: &str) -> Result<(ChatInfo, Option<String>), String> {
        let chat = self.find_chat(chat)?;
        let reply = self.hub.last_reply(&chat.id).map_err(|e| e.to_string())?;
        Ok((self.info(&chat), reply))
    }

    fn handoff(&self, from_chat_id: &str, args: HandoffArgs) -> Result<ChatInfo, String> {
        let source = self.hub.chat(from_chat_id).map_err(|e| e.to_string())?;
        let agent = args.agent.unwrap_or_else(|| source.agent_id.clone());
        self.check_agent(&agent)?;
        let to_chat = args.to_chat.as_deref().map(|c| self.find_chat(c)).transpose()?;
        let project_id = match args.project.as_deref() {
            Some(name) => Some(self.find_project(name)?.id),
            None => None,
        };
        let draft =
            self.hub.draft_brief(&source.id, args.note.as_deref()).map_err(|e| e.to_string())?;
        let brief = match args.brief {
            Some(own) => match args.note.as_deref() {
                Some(note) => format!("{own}\n\n## Note\n{note}"),
                None => own,
            },
            None => draft.brief,
        };
        self.check_model(&agent, args.model.as_deref())?;
        let model = if agent == source.agent_id && args.model.is_none() {
            source.model.clone()
        } else {
            args.model
        };
        let outcome = self
            .hub
            .handoff(HandoffRequest {
                from_chat_id: source.id,
                to_chat_id: to_chat.map(|c| c.id),
                project_id,
                agent_id: agent,
                model,
                effort: None,
                mode: None,
                brief_md: brief,
                files: draft.files,
                same_workspace: true,
            })
            .map_err(|e| e.to_string())?;
        Ok(self.info(&outcome.chat))
    }

    fn budget(&self, lead: &str) -> Budget {
        self.hub.run_budget(lead)
    }

    fn app_view(&self) -> AppView {
        self.hub.app_view()
    }

    fn archived(&self) -> Vec<ArchivedInfo> {
        let hidden = self.orchestrator_project_id();
        let chats = self.hub.with_store(|s| s.archived_chats()).unwrap_or_default();
        let projects = self.hub.with_store(|s| s.list_projects()).unwrap_or_default();
        let mut out: Vec<ArchivedInfo> = chats
            .into_iter()
            .filter(|c| hidden.as_deref() != Some(c.project_id.as_str()))
            .map(|c| ArchivedInfo {
                project: projects
                    .iter()
                    .find(|p| p.id == c.project_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                id: c.id,
                name: c.planet_name,
            })
            .collect();
        out.reverse();
        out
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.hub.with_store(|s| s.get_setting(key)).ok().flatten()
    }

    fn active_chats(&self) -> Vec<ChatInfo> {
        let hidden = self.orchestrator_project_id();
        let chats = self.hub.active_chats().unwrap_or_default();
        chats
            .iter()
            .filter(|c| Some(&c.project_id) != hidden.as_ref())
            .map(|c| self.info(c))
            .collect()
    }

    fn navigate(&self, target: NavTarget) -> Result<String, String> {
        let (resolved, said) = match target {
            NavTarget::Home => (NavTarget::Home, "Showing the projects window.".to_string()),
            NavTarget::MissionControl => {
                (NavTarget::MissionControl, "Showing Mission Control.".to_string())
            }
            NavTarget::Settings(section) => {
                let said = match &section {
                    Some(page) => format!("Showing Settings › {page}."),
                    None => "Showing Settings.".to_string(),
                };
                (NavTarget::Settings(section), said)
            }
            NavTarget::Project(name) => {
                let project = self.find_project(&name)?;
                let said = format!("Showing {}.", project.name);
                (NavTarget::Project(project.id), said)
            }
            NavTarget::Chat(name) => {
                let chat = self.find_chat(&name)?;
                if chat.archived {
                    return Err(format!("{} is archived.", chat.planet_name));
                }
                if self.orchestrator_project_id().is_some_and(|id| id == chat.project_id) {
                    return Err("That is the Orchestrator's own chat; it is already open.".into());
                }
                let info = self.info(&chat);
                (NavTarget::Chat(chat.id), format!("Showing {} in {}.", info.name, info.project))
            }
        };
        self.hub.notify(HubNotice::Navigate(resolved));
        Ok(said)
    }

    fn continue_project(&self, name: &str) -> Result<ContinueInfo, String> {
        let project = self.find_project(name)?;
        let chats = self.hub.with_store(|s| s.chats_in_project(&project.id)).unwrap_or_default();
        let latest = chats.into_iter().filter(|c| !c.archived).max_by_key(|c| c.updated_at);
        let info = self.project_info(&project);
        let Some(chat) = latest else {
            // Opening a project without chats starts one, as the sidebar does.
            self.hub.notify(HubNotice::Navigate(NavTarget::Project(project.id)));
            return Ok(ContinueInfo { project: info, chat: None });
        };
        self.hub.notify(HubNotice::Navigate(NavTarget::Chat(chat.id.clone())));
        let reply = self.hub.last_reply(&chat.id).map_err(|e| e.to_string())?;
        Ok(ContinueInfo { project: info, chat: Some((self.info(&chat), reply)) })
    }

    fn subchat_settings(&self) -> SubChatSettings {
        self.hub.subchat_settings()
    }

    fn spawn_subchat(&self, parent_chat_id: &str, args: SubChatArgs) -> Result<ChatInfo, String> {
        if let Some(agent) = &args.agent {
            self.check_agent(agent)?;
        }
        if args.model.is_some() {
            let agent = match &args.agent {
                Some(agent) => agent.clone(),
                None => self.find_chat(parent_chat_id)?.agent_id,
            };
            self.check_model(&agent, args.model.as_deref())?;
        }
        let account_id = match args.account.as_deref() {
            Some(asked) => {
                let agent = match &args.agent {
                    Some(agent) => agent.clone(),
                    None => self.find_chat(parent_chat_id)?.agent_id,
                };
                self.resolve_account(&agent, asked)?
            }
            None => None,
        };
        let chat = self
            .hub
            .spawn_subchat(SubChatRequest {
                account_id,
                parent_chat_id: parent_chat_id.to_string(),
                brief: args.brief,
                agent_id: args.agent,
                model: args.model,
                effort: args.effort,
                mode: args.mode,
                workspace: args.workspace,
                by_agent: true,
            })
            .map_err(|e| e.to_string())?;
        Ok(self.info(&chat))
    }

    fn set_team_role(&self, chat: &str, role: &'static str) {
        self.hub.set_team_role(chat, role);
    }

    fn interrupt(&self, chat: &str) {
        self.hub.interrupt(chat);
    }

    fn team_role(&self, chat: &str) -> Option<&'static str> {
        self.hub.team_role(chat)
    }

    fn own_chat(&self, ancestor: &str, chat: &str) -> Result<ChatInfo, String> {
        // Among chats with the same planet name (archived ones keep theirs),
        // the caller's own comes first.
        let found = match self.hub.chat(chat) {
            Ok(found) => found,
            Err(_) => {
                let chats = self.hub.with_store(|s| s.list_chats()).map_err(|e| e.to_string())?;
                let named = |c: &Chat| {
                    c.planet_name.eq_ignore_ascii_case(chat)
                        || c.title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(chat))
                };
                chats
                    .iter()
                    .find(|c| named(c) && self.hub.is_below(ancestor, &c.id))
                    .or_else(|| chats.iter().find(|c| named(c)))
                    .cloned()
                    .ok_or_else(|| format!("There is no chat \"{chat}\"."))?
            }
        };
        if !self.hub.is_below(ancestor, &found.id) {
            return Err(format!(
                "{} is not one of your sub-chats; you can only manage chats you started (see \
                 subchat_list). Follow it with chat_status and chat_result.",
                found.planet_name
            ));
        }
        Ok(self.info(&found))
    }

    fn subchats(&self, chat_id: &str) -> Vec<SubChatEntry> {
        let links = self.hub.with_store(|s| s.chat_links()).unwrap_or_default();
        let tree = bhippi_core::subchats::Tree::new(&links);
        let depth_of = |id: &str| {
            let mut depth = 0;
            let mut current = id.to_string();
            while let Some(parent) =
                links.iter().find(|l| l.id == current).and_then(|l| l.parent_chat_id.clone())
            {
                depth += 1;
                if parent == chat_id || depth > 16 {
                    break;
                }
                current = parent;
            }
            depth
        };
        tree.descendants(chat_id)
            .into_iter()
            .filter_map(|id| self.hub.chat(&id).ok())
            .filter(|c| !c.archived)
            .map(|c| SubChatEntry { depth: depth_of(&c.id), chat: self.info(&c) })
            .collect()
    }

    fn wait(
        &self,
        ids: &[String],
        any: bool,
        timeout: Duration,
    ) -> Result<(Vec<ChatInfo>, bool), String> {
        let outcome = self.hub.wait_for(ids, any, timeout).map_err(|e| e.to_string())?;
        Ok((outcome.chats.iter().map(|c| self.info(c)).collect(), outcome.finished))
    }

    fn collect(&self, chat_id: &str) {
        self.hub.collect_result(chat_id);
    }

    fn tree_budget(&self, chat_id: &str) -> Budget {
        self.hub.tree_budget(chat_id)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use async_trait::async_trait;
    use bhippi_core::{Core, SharedStore};
    use bhippi_protocol::{
        AdapterError, AgentAdapter, AgentEvent, Capabilities, Install, SessionCommand,
        SessionHandle, StartOptions,
    };
    use bhippi_store::Store;

    use super::*;

    /// Replies "Echo: <text>" to every message, like the demo agent would.
    struct EchoAgent;

    #[async_trait]
    impl AgentAdapter for EchoAgent {
        fn id(&self) -> &str {
            "echo"
        }
        fn display_name(&self) -> &str {
            "Echo"
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }
        async fn detect(&self) -> Option<Install> {
            None
        }
        async fn start(&self, _: StartOptions) -> Result<SessionHandle, AdapterError> {
            let (commands, commands_rx) = async_channel::unbounded();
            let (events_tx, events) = async_channel::unbounded();
            tokio::spawn(async move {
                let _ = events_tx.send(AgentEvent::SessionReady { native_session_id: None }).await;
                while let Ok(SessionCommand::Send(input)) = commands_rx.recv().await {
                    let status = |status| AgentEvent::Status { status };
                    let _ = events_tx.send(status(ChatStatus::Running)).await;
                    let text = format!("Echo: {}", input.text.lines().next().unwrap_or_default());
                    let _ = events_tx
                        .send(AgentEvent::MessageDone { message_id: "m".into(), text })
                        .await;
                    let _ = events_tx.send(status(ChatStatus::Idle)).await;
                }
            });
            Ok(SessionHandle { commands, events })
        }
    }

    struct Setup {
        _core: Core,
        store: SharedStore,
        tools: ChatTools,
        lead: Caller,
        dir: PathBuf,
        hub: ChatHub,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn setup() -> Setup {
        let dir = std::env::temp_dir()
            .join(format!("bhippi-mcp-chats-{}", uuid::Uuid::new_v4().simple()));
        let store: SharedStore = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        store.lock().unwrap().add_project(&dir.join("Shop").to_string_lossy()).unwrap();
        let (core, _updates) = Core::new(store.clone(), vec![Arc::new(EchoAgent)]).unwrap();
        let hub = core.hub();
        let root = dir.join("projects");
        let ops =
            CoreChatOps::new(hub.clone(), dir.join("orchestrator"), Arc::new(move || root.clone()));
        let orchestrator = hub.orchestrator_project(&dir.join("orchestrator")).unwrap();
        let lead = hub
            .create_chat(NewChat {
                project_id: orchestrator.id,
                agent_id: "echo".into(),
                model: None,
                effort: None,
                mode: PermissionMode::Auto,
                origin: ChatOrigin::User,
                parent_chat_id: None,
                placement: Placement::Shared,
            })
            .unwrap();
        store.lock().unwrap().set_setting(DEFAULT_AGENT_KEY, "echo").unwrap();
        let lead = Caller { chat_id: Some(lead.id), name: lead.planet_name };
        Setup { _core: core, store, tools: ChatTools::new(Arc::new(ops)), lead, dir, hub }
    }

    fn call(tools: &ChatTools, caller: &Caller, name: &str, args: Value) -> (bool, String) {
        let output = tools.call(caller, name, &args).expect("a chat tool");
        let text = output.content[0]["text"].as_str().unwrap_or_default().to_string();
        (output.is_error, text)
    }

    fn wait_for_reply(tools: &ChatTools, caller: &Caller, chat: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let (error, text) = call(tools, caller, "chat_result", json!({ "chat": chat }));
            assert!(!error, "{text}");
            if text.contains("has finished") && text.contains("latest reply") {
                return text;
            }
            assert!(Instant::now() < deadline, "no reply: {text}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn names(tools: &[Value]) -> Vec<&str> {
        tools.iter().filter_map(|t| t["name"].as_str()).collect()
    }

    #[test]
    fn stopping_a_chat_takes_its_waiting_cards_away() {
        let s = setup();
        let approvals = Arc::new(crate::approvals::Approvals::new());
        let ops =
            CoreChatOps::new(s.hub.clone(), s.dir.join("orchestrator"), Arc::new(PathBuf::new));
        let _tools = ChatTools::new(Arc::new(ops)).with_approvals(approvals.clone());
        let chat = s.lead.chat_id.clone().unwrap();
        s.hub.send(&chat, "hello").unwrap();
        let (asking, id) = (approvals.clone(), chat.clone());
        let card = std::thread::spawn(move || {
            asking.ask(&id, "Lead", "run", "t", "d", Duration::from_secs(120))
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while approvals.pending().is_empty() {
            assert!(Instant::now() < deadline, "no card");
            std::thread::sleep(Duration::from_millis(5));
        }
        s.hub.interrupt(&chat);
        while !approvals.pending().is_empty() {
            assert!(Instant::now() < deadline, "the card stayed");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!card.join().unwrap(), "a stopped chat's card is a no");
    }

    #[test]
    fn only_the_orchestrator_sees_the_orchestration_tools() {
        let s = setup();
        let listed = s.tools.list(&s.lead);
        assert_eq!(
            names(&listed)[..4],
            ["handoff_create", "subchat_wait", "subchat_list", "project_list"]
        );
        assert_eq!(listed.len(), 17);
        assert!(!names(&listed).contains(&"subchat_spawn"));
        for name in [
            "app_action",
            "project_continue",
            "app_state",
            "usage_limits",
            "app_navigate",
            "chat_command",
            "chat_list",
            "chat_status",
            "chat_result",
        ] {
            assert!(names(&listed).contains(&name), "{name}");
        }

        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let user_chat = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        let user = Caller { chat_id: Some(user_chat.id), name: user_chat.planet_name };
        assert_eq!(
            names(&s.tools.list(&user)),
            [
                "handoff_create",
                "peers",
                "chat_list",
                "chat_status",
                "chat_result",
                "app_state",
                "subchat_spawn",
                "subchat_send",
                "subchat_wait",
                "subchat_status",
                "subchat_result",
                "subchat_list"
            ]
        );
        assert!(s.tools.instructions(&s.lead).unwrap().contains("Orchestrator"));
        let rules = s.tools.instructions(&user).unwrap();
        assert!(rules.starts_with(AWARENESS_RULE) && rules.contains("Sub-chats"), "{rules}");
        assert!(s.tools.list(&Caller::anonymous()).is_empty());
        let (error, text) =
            call(&s.tools, &user, "chat_spawn", json!({ "project": "Shop", "brief": "x" }));
        assert!(error && text.contains("only available to the Bhippi Orchestrator"), "{text}");
        // Read-only for a project chat: nothing that changes other chats.
        for action in ["chat_send", "chat_command", "app_navigate", "project_create"] {
            assert!(!names(&s.tools.list(&user)).contains(&action), "{action}");
            let (error, text) = call(
                &s.tools,
                &user,
                action,
                json!({ "chat": "x", "text": "y", "command": "clear", "target": "home", "name": "z" }),
            );
            assert!(error && text.contains("only available to the Bhippi Orchestrator"), "{text}");
        }
        assert!(s.tools.call(&user, "nope", &json!({})).is_none());
        assert!(!names(&listed).contains(&"peers"), "the Orchestrator has app_state");
    }

    #[test]
    fn peers_lists_the_other_chats_of_the_project_in_one_line_each() {
        let s = setup();
        let me = user_chat(&s);
        let (error, text) = call(&s.tools, &me, "peers", json!({}));
        assert!(!error);
        assert_eq!(text, format!("This project has 1 chat: only you ({}).", me.name));
        let other = user_chat(&s);
        let (_, text) = call(&s.tools, &me, "peers", json!({}));
        assert_eq!(text.lines().count(), 2, "{text}");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("This project has 2 chats: you ({}) and 1 other.", me.name));
        assert!(
            lines[1].starts_with(&format!("{} · Echo · idle · same folder as you", other.name))
        );
        assert!(s.tools.call(&s.lead, "peers", &json!({})).is_none());
    }

    #[test]
    fn peer_lines_are_short_and_capped() {
        let peer = |name: &str, status, worktree: Option<&str>, files: &[&str]| PeerInfo {
            name: name.into(),
            title: (name == "Mars").then(|| "Login fix".to_string()),
            agent: "Claude".into(),
            status,
            branch: worktree.map(|_| "fix/login".to_string()),
            worktree: worktree.map(PathBuf::from),
            same_folder: worktree.is_none(),
            files: files.iter().map(|f| f.to_string()).collect(),
            activity: (status == ChatStatus::Running).then(|| "Running the tests".to_string()),
        };
        let text = peer_lines(
            "Earth",
            &[
                peer("Venus", ChatStatus::Running, None, &["src/a.rs", "src/b.rs"]),
                peer("Mars", ChatStatus::Idle, Some("C:/wt/mars"), &["1", "2", "3", "4", "5", "6"]),
            ],
            PEERS_LIMIT + 3,
            1,
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            format!(
                "This project has {} chats: you (Earth) and {} others.",
                PEERS_LIMIT + 4,
                PEERS_LIMIT + 3
            )
        );
        let lines = &lines[1..];
        assert_eq!(
            lines[0],
            "Venus · Claude · running · same folder as you · editing src/b.rs, src/a.rs · \"Running the tests\""
        );
        assert!(
            lines[1].starts_with("\"Login fix\" (Mars) · Claude · idle · worktree fix/login ("),
            "{}",
            lines[1]
        );
        assert!(lines[1].ends_with("changed 6, 5, 4, 3 +2"), "{}", lines[1]);
        assert_eq!(
            lines[2],
            format!(
                "(Showing 1–2 of {} others; call peers with page 2 for more.)",
                PEERS_LIMIT + 3
            )
        );
    }

    #[test]
    fn spawn_then_result_with_a_real_core() {
        let s = setup();
        let (error, list) = call(&s.tools, &s.lead, "project_list", json!({}));
        assert!(!error && list.starts_with("- Shop — "), "{list}");

        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_spawn",
            json!({ "project": "shop", "brief": "Write the checkout page" }),
        );
        assert!(!error, "{text}");
        assert!(text.starts_with("Started Mercury with the brief (chat 1 this run)"), "{text}");
        let reply = wait_for_reply(&s.tools, &s.lead, "Mercury");
        assert!(reply.ends_with("Echo: Write the checkout page"), "{reply}");

        // The chat is visible in its project, marked as the Orchestrator's.
        let chats = s.store.lock().unwrap().list_chats().unwrap();
        let mercury = chats.iter().find(|c| c.planet_name == "Mercury").unwrap();
        assert_eq!(mercury.origin, ChatOrigin::Orchestrator);
        assert_eq!(mercury.parent_chat_id, s.lead.chat_id);

        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_send",
            json!({ "chat": mercury.id, "text": "And tests" }),
        );
        assert!(!error && text.starts_with("Sent to Mercury"), "{text}");
        let deadline = Instant::now() + Duration::from_secs(5);
        // The chat is told who the message is from (the echo agent repeats
        // the first line it gets).
        let from_lead = |reply: String| {
            reply.contains("Echo: [Message from another chat: Orchestrator (")
                && reply.ends_with(")]")
        };
        while !from_lead(call(&s.tools, &s.lead, "chat_result", json!({ "chat": "mercury" })).1) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (_, status) = call(&s.tools, &s.lead, "chat_status", json!({ "chat": "Mercury" }));
        assert!(status.starts_with("Mercury · Echo · idle — project Shop"), "{status}");

        // Conversation commands: clear Mercury, then the Orchestrator's own chat.
        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_command",
            json!({ "chat": "Mercury", "command": "/clear" }),
        );
        assert!(!error && text.starts_with("Mercury's conversation is cleared:"), "{text}");
        let cleared = |chat_id: &str| {
            s.store
                .lock()
                .unwrap()
                .list_events(chat_id)
                .unwrap()
                .iter()
                .any(|e| matches!(e, AgentEvent::ConversationCleared { .. }))
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cleared(&mercury.id) {
            assert!(Instant::now() < deadline, "Mercury was not cleared");
            std::thread::sleep(Duration::from_millis(10));
        }
        let (error, text) =
            call(&s.tools, &s.lead, "chat_command", json!({ "chat": "self", "command": "clear" }));
        assert!(!error, "{text}");
        let lead_id = s.lead.chat_id.clone().unwrap();
        while !cleared(&lead_id) {
            assert!(Instant::now() < deadline, "the Orchestrator's chat was not cleared");
            std::thread::sleep(Duration::from_millis(10));
        }
        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_command",
            json!({ "chat": "Mercury", "command": "dance" }),
        );
        assert!(error && text.contains("Unknown command"), "{text}");

        let (error, text) = call(&s.tools, &s.lead, "chat_status", json!({ "chat": "Pluto" }));
        assert!(error && text.contains("No chat is called \"Pluto\""), "{text}");
        let (error, text) =
            call(&s.tools, &s.lead, "chat_spawn", json!({ "project": "Nowhere", "brief": "x" }));
        assert!(error && text.contains("Projects: Shop"), "{text}");
        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_spawn",
            json!({ "project": "Shop", "agent": "nope", "brief": "x" }),
        );
        assert!(error && text.contains("Agents: echo"), "{text}");
        let (error, text) = call(&s.tools, &s.lead, "chat_spawn", json!({ "project": "Shop" }));
        assert!(error && text.contains("needs `brief`"), "{text}");
    }

    #[test]
    fn chat_timer_is_scoped_to_the_caller_and_pauses_on_request() {
        let setup = setup();
        let caller = user_chat(&setup);
        let (error, text) = call(&setup.tools, &caller, "chat_timer", json!({"action":"stop"}));
        assert!(error && text.contains("no widget"), "{text}");
        let (error, text) =
            call(&setup.tools, &caller, "chat_timer", json!({"action":"start","title":"Swim"}));
        assert!(!error, "{text}");
        let started: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            (started["revision"].as_i64(), started["running"].as_bool()),
            (Some(2), Some(true))
        );
        // "Pause my timer" from a later message.
        let (error, text) = call(&setup.tools, &caller, "chat_timer", json!({"action":"stop"}));
        assert!(!error, "{text}");
        let paused: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            (paused["revision"].as_i64(), paused["running"].as_bool()),
            (Some(3), Some(false))
        );
        // Another chat cannot see it.
        let (error, _) = call(&setup.tools, &setup.lead, "chat_timer", json!({"action":"read"}));
        assert!(error);
        // Every change went into the chat's log for the cards to draw.
        let chat = caller.chat_id.clone().unwrap();
        let events = setup.store.lock().unwrap().list_events(&chat).unwrap();
        let revisions: Vec<i64> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Widget { revision, .. } => Some(*revision),
                _ => None,
            })
            .collect();
        assert_eq!(revisions, [1, 2, 3]);
    }

    #[test]
    fn chat_table_and_checklist_edit_by_stable_ids() {
        let setup = setup();
        let caller = user_chat(&setup);
        let args = json!({"action":"create","title":"Laps","columns":["Lap","Seconds"],
            "rows":[["1","45"],["2","40"],["3",50]]});
        let (error, text) = call(&setup.tools, &caller, "chat_table", args);
        assert!(!error, "{text}");
        let sort = json!({"action":"sort","column":1});
        let (_, text) = call(&setup.tools, &caller, "chat_table", sort);
        let table: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(table["rows"][0]["row"], 2);
        assert_eq!(table["rows"][2]["cells"][1], "50");
        let edit = json!({"action":"edit_cell","row":2,"column":1,"value":"55"});
        let (_, text) = call(&setup.tools, &caller, "chat_table", edit);
        let table: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(table["rows"][2]["row"], 2, "an edit keeps the sort");
        let (error, _) =
            call(&setup.tools, &caller, "chat_table", json!({"action":"create","columns":["a"]}));
        assert!(error, "the id is taken");

        let list = json!({"action":"create","items":["Towel","Goggles"]});
        assert!(!call(&setup.tools, &caller, "chat_checklist", list).0);
        let (_, text) =
            call(&setup.tools, &caller, "chat_checklist", json!({"action":"check","item":2}));
        let list: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(list["done"], "1 of 2");
        let (error, _) = call(&setup.tools, &caller, "chat_checklist", json!({"action":"dance"}));
        assert!(error);
    }

    #[test]
    fn spawning_an_agent_that_is_off_falls_back_and_says_so() {
        let s = setup();
        // Only "echo" exists, so the fallback is "echo" too; the note still shows.
        s.store
            .lock()
            .unwrap()
            .set_setting(bhippi_core::providers::PROVIDERS_OFF_KEY, "echo")
            .unwrap();
        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_spawn",
            json!({ "project": "Shop", "agent": "echo", "model": "big", "brief": "x" }),
        );
        assert!(!error, "{text}");
        assert!(text.starts_with("The agent \"echo\" is switched off for chats"), "{text}");
        let chats = s.store.lock().unwrap().list_chats().unwrap();
        let mercury = chats.iter().find(|c| c.planet_name == "Mercury").unwrap();
        assert_eq!((mercury.agent_id.as_str(), mercury.model.as_deref()), ("echo", None));

        let me = user_chat(&s);
        let me_id = me.chat_id.clone().unwrap();
        s.store.lock().unwrap().set_chat_status(&me_id, ChatStatus::Running).unwrap();
        let (error, text) =
            call(&s.tools, &me, "subchat_spawn", json!({ "brief": "y", "agent": "echo" }));
        assert!(!error, "{text}");
        assert!(text.contains("is switched off for chats") && text.contains("Started sub-chat"));
        // Asking for no agent in particular says nothing.
        let (_, text) = call(&s.tools, &me, "subchat_spawn", json!({ "brief": "z" }));
        assert!(!text.contains("switched off"), "{text}");
    }

    #[test]
    fn spawning_stops_at_the_limit() {
        let s = setup();
        bhippi_core::orchestrator::OrchestratorSettings { max_children: 2, ..Default::default() }
            .save(&s.store.lock().unwrap())
            .unwrap();
        for n in 1..=2 {
            let (error, text) = call(
                &s.tools,
                &s.lead,
                "chat_spawn",
                json!({ "project": "Shop", "brief": format!("task {n}") }),
            );
            assert!(!error, "{text}");
        }
        let (error, text) =
            call(&s.tools, &s.lead, "chat_spawn", json!({ "project": "Shop", "brief": "task 3" }));
        assert!(error && text.contains("already started 2 chats, the limit (2)"), "{text}");
    }

    #[test]
    fn projects_are_created_and_opened() {
        let s = setup();
        let notices = s._core.notices();
        let (error, text) =
            call(&s.tools, &s.lead, "project_create", json!({ "name": "Invoice Tracker" }));
        assert!(!error && text.starts_with("Created project Invoice Tracker"), "{text}");
        assert!(s.dir.join("projects").join("Invoice Tracker").is_dir());
        let (error, text) =
            call(&s.tools, &s.lead, "project_create", json!({ "name": "bad:name" }));
        assert!(error, "{text}");
        let (error, text) =
            call(&s.tools, &s.lead, "project_open", json!({ "name": "invoice tracker" }));
        assert!(!error && text == "Showing Invoice Tracker to the user.", "{text}");
        let seen: Vec<HubNotice> = std::iter::from_fn(|| notices.try_recv().ok()).collect();
        assert!(seen.contains(&HubNotice::ProjectsChanged));
        assert!(seen.iter().any(|n| matches!(n, HubNotice::ShowProject(_))));
    }

    fn usage(cost: f64) -> bhippi_protocol::AgentEvent {
        AgentEvent::Usage {
            input_tokens: None,
            output_tokens: None,
            cache_tokens: None,
            cost_usd: Some(cost),
            context_used: None,
            context_limit: None,
        }
    }

    #[test]
    fn spawning_and_sending_stop_when_the_budget_is_reached() {
        let s = setup();
        OrchestratorSettings { budget_cents: 100, ..Default::default() }
            .save(&s.store.lock().unwrap())
            .unwrap();
        let (error, text) =
            call(&s.tools, &s.lead, "chat_spawn", json!({ "project": "Shop", "brief": "one" }));
        assert!(!error, "{text}");
        let mercury = wait_for_reply(&s.tools, &s.lead, "Mercury");
        assert!(mercury.contains("Echo: one"));
        let id = s
            .hub
            .with_store(|st| st.list_chats())
            .unwrap()
            .into_iter()
            .find(|c| c.planet_name == "Mercury")
            .unwrap()
            .id;
        s.store.lock().unwrap().append_event(&id, &usage(0.6)).unwrap();
        let (_, state) = call(&s.tools, &s.lead, "app_state", json!({}));
        assert!(state.contains("This run: 1 chat started, spent $0.60 of $1.00."), "{state}");
        s.store.lock().unwrap().append_event(&id, &usage(0.4)).unwrap();

        for (tool, args) in [
            ("chat_spawn", json!({ "project": "Shop", "brief": "two" })),
            ("chat_send", json!({ "chat": "Mercury", "text": "more" })),
        ] {
            let (error, text) = call(&s.tools, &s.lead, tool, args);
            assert!(error && text.starts_with("Budget reached"), "{tool}: {text}");
            assert!(text.contains("$1.00 of its $1.00") && text.contains(tool), "{text}");
        }
        // Checking on chats still works.
        let (error, _) = call(&s.tools, &s.lead, "chat_result", json!({ "chat": "Mercury" }));
        assert!(!error);
        let (_, state) = call(&s.tools, &s.lead, "app_state", json!({}));
        assert!(state.ends_with("spent $1.00 of $1.00 (budget reached)."), "{state}");
        // No limit: spawning works again.
        OrchestratorSettings { budget_cents: 0, ..Default::default() }
            .save(&s.store.lock().unwrap())
            .unwrap();
        let (error, text) =
            call(&s.tools, &s.lead, "chat_spawn", json!({ "project": "Shop", "brief": "three" }));
        assert!(!error, "{text}");
    }

    #[test]
    fn usage_lines_name_each_window_and_its_reset() {
        let now = 1_000_000;
        let snapshot = bhippi_protocol::LimitsSnapshot {
            agent_id: "claude".into(),
            plan: Some("Max".into()),
            windows: vec![bhippi_protocol::LimitWindow {
                kind: "five_hour".into(),
                label: "5-hour limit".into(),
                used_pct: 71.,
                resets_at: Some(now + 90 * 60),
            }],
            updated_at_ms: now * 1000,
        };
        let text = super::usage_lines(&[("Claude Code · Work".into(), snapshot)], now);
        assert!(text.contains("Claude Code · Work (Max)"), "{text}");
        assert!(text.contains("5-hour limit: 71% used, resets in 1h 30m"), "{text}");
        assert!(super::usage_lines(&[], now).contains("No usage-limit readings yet"));
    }

    #[test]
    fn terminal_inventory_tracks_hidden_tabs_and_close_for_both_roles() {
        let s = setup();
        let chat = user_chat(&s);
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        s.hub.set_app_view(&AppView {
            screen: "settings".into(),
            terminals: vec![bhippi_core::app_nav::TerminalInfo {
                id: 42,
                project_id: Some(project),
                project: Some("Shop".into()),
                selected: true,
                kind: "shell".into(),
                state: "exited (1)".into(),
            }],
            ..Default::default()
        });
        for caller in [&s.lead, &chat] {
            for (tool, args) in [("app_state", json!({})), ("chat_list", json!({"project":"Shop"}))]
            {
                let (error, text) = call(&s.tools, caller, tool, args);
                assert!(
                    !error && text.contains("Terminal #42 in Shop") && text.contains("exited (1)"),
                    "{text}"
                );
            }
        }
        s.hub.set_app_view(&AppView::default());
        let (error, text) = call(&s.tools, &s.lead, "chat_list", json!({}));
        assert!(
            !error && text.contains("Open terminal tabs: 0") && !text.contains("#42"),
            "{text}"
        );
    }

    #[test]
    fn app_state_says_what_is_shown_and_running() {
        let s = setup();
        s.hub.set_app_view(&AppView {
            active: true,
            screen: "projects window".into(),
            project: Some("Shop".into()),
            chat: Some("Mercury".into()),
            panes: vec!["Mercury".into()],
            side_panes: vec!["Session".into()],
            ..Default::default()
        });
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let busy = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        s.store.lock().unwrap().set_chat_status(&busy.id, ChatStatus::Waiting).unwrap();
        let (error, text) = call(&s.tools, &s.lead, "app_state", json!({}));
        assert!(!error, "{text}");
        assert!(
            text.starts_with("Showing: projects window\nFocused chat: Mercury in Shop"),
            "{text}"
        );
        assert!(
            text.contains("Running or waiting:\n- Mercury — project Shop, Echo, waiting"),
            "{text}"
        );
        // The lead itself (in the hidden project) is not listed even while it runs.
        let lead = s.lead.chat_id.clone().unwrap();
        s.store.lock().unwrap().set_chat_status(&lead, ChatStatus::Running).unwrap();
        let (_, text) = call(&s.tools, &s.lead, "app_state", json!({}));
        assert_eq!(text.matches("\n- ").count(), 1, "{text}");
    }

    #[test]
    fn app_action_does_what_the_palette_does_and_asks_before_deleting() {
        use bhippi_core::app_actions::AppAction;
        let s = setup();
        let notices = s._core.notices();
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].clone();
        let venus = s.store.lock().unwrap().create_chat(&project.id, "echo").unwrap();
        let drain =
            || -> Vec<HubNotice> { std::iter::from_fn(|| notices.try_recv().ok()).collect() };
        let act = |tools: &ChatTools, args: Value| call(tools, &s.lead, "app_action", args);
        // Safe actions happen at once and reach the UI.
        for (args, said, notice) in [
            (
                json!({"action": "toggle_pane", "value": "Changes"}),
                "Toggled the diff pane.",
                AppAction::TogglePane("diff"),
            ),
            (
                json!({"action": "switch_theme"}),
                "Switched between light and dark.",
                AppAction::SwitchTheme,
            ),
            (
                json!({"action": "new_chat", "project": "shop"}),
                "A new chat is open in Shop.",
                AppAction::NewChat(project.id.clone()),
            ),
        ] {
            let (error, text) = act(&s.tools, args.clone());
            assert!(!error && text == said, "{args}: {text}");
            assert!(drain().contains(&HubNotice::AppAction(notice)), "{args}");
        }
        // Renaming is done by the core.
        let (error, text) = act(
            &s.tools,
            json!({"action": "rename_chat", "chat": venus.planet_name, "value": "Fix export"}),
        );
        assert!(!error, "{text}");
        assert_eq!(s.hub.chat(&venus.id).unwrap().title.as_deref(), Some("Fix export"));
        // Wrong names say what exists.
        let (error, text) = act(&s.tools, json!({"action": "toggle_pane", "value": "kitchen"}));
        assert!(error && text.contains("Panes: session"), "{text}");
        let (error, text) = act(&s.tools, json!({"action": "fly"}));
        assert!(error && text.contains("Actions: new_chat"), "{text}");
        // Deleting needs a card; with none it is refused.
        let delete = json!({"action": "delete_chat", "chat": venus.planet_name});
        let (error, text) = act(&s.tools, delete.clone());
        assert!(error && text.contains("needs the user's Yes"), "{text}");
        // With cards: No keeps the chat, Yes deletes it.
        let approvals = Arc::new(crate::approvals::Approvals::new());
        let tools = Arc::new(ChatTools::new(s.tools.ops.clone()).with_approvals(approvals.clone()));
        for (answer, deleted) in [
            (crate::approvals::ApprovalAnswer::Deny, false),
            (crate::approvals::ApprovalAnswer::Once, true),
        ] {
            drain();
            let (asking, lead, args) = (tools.clone(), s.lead.clone(), delete.clone());
            let waiting = std::thread::spawn(move || call(&asking, &lead, "app_action", args));
            let card = loop {
                if let Some(card) = approvals.pending().first().cloned() {
                    break card;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(card.kind, crate::approvals::DELETE_CHAT);
            assert!(card.title.contains(&venus.planet_name), "{}", card.title);
            approvals.answer(card.id, answer);
            let (error, text) = waiting.join().unwrap();
            assert!(!error, "{text}");
            let notice = HubNotice::AppAction(AppAction::DeleteChats(vec![venus.id.clone()]));
            assert_eq!(drain().contains(&notice), deleted, "{text}");
            if !deleted {
                assert!(text.contains("said no"), "{text}");
            }
        }
    }

    /// Opening a file and showing or closing a panel say what the window
    /// answered, not what was asked of it.
    #[test]
    fn app_action_waits_for_the_window() {
        use bhippi_core::app_actions::WindowAsk;
        let s = setup();
        let notices = s._core.notices();
        let window = std::thread::spawn(move || {
            let mut asked = Vec::new();
            while asked.len() < 4 {
                if let Ok(HubNotice::Ask(call)) = notices.recv_blocking() {
                    call.answer(match asked.len() {
                        1 => Err("There is no such file.".into()),
                        n => Ok(format!("answer {n}").into()),
                    });
                    asked.push(call.ask.clone());
                }
            }
            asked
        });
        let act = |args: Value| call(&s.tools, &s.lead, "app_action", args);
        assert_eq!(
            act(json!({"action": "open_file", "value": "src/main.rs", "project": "Shop"})),
            (false, "answer 0".into())
        );
        let (error, text) = act(json!({"action": "open_file", "value": "nope.rs"}));
        assert!(error && text.contains("no such file"), "{text}");
        assert!(!act(json!({"action": "show_pane", "value": "changes"})).0);
        assert!(!act(json!({"action": "close_pane", "value": "diff"})).0);
        let asked = window.join().unwrap();
        let shop = s.hub.with_store(|st| st.list_projects()).unwrap()[0].path.clone();
        let in_shop = PathBuf::from(shop).join("src/main.rs").to_string_lossy().into_owned();
        assert_eq!(asked[0], WindowAsk::Show { panel: "file", at: Some(in_shop) });
        assert_eq!(asked[1], WindowAsk::Show { panel: "file", at: Some("nope.rs".into()) });
        assert_eq!(asked[2], WindowAsk::Show { panel: "diff", at: None });
        assert_eq!(asked[3], WindowAsk::Close { panel: "diff" });
    }

    #[test]
    fn app_action_covers_projects_settings_archived_and_chat_switching() {
        use bhippi_core::app_actions::AppAction;
        let s = setup();
        let notices = s._core.notices();
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].clone();
        let (venus, mars, earth) = {
            let mut store = s.store.lock().unwrap();
            let a = store.create_chat(&project.id, "echo").unwrap();
            let b = store.create_chat(&project.id, "echo").unwrap();
            let c = store.create_chat(&project.id, "echo").unwrap();
            store.archive_chat(&a.id).unwrap();
            store.archive_chat(&b.id).unwrap();
            (a, b, c)
        };
        let drain =
            || -> Vec<HubNotice> { std::iter::from_fn(|| notices.try_recv().ok()).collect() };
        let approvals = Arc::new(crate::approvals::Approvals::new());
        let tools = Arc::new(ChatTools::new(s.tools.ops.clone()).with_approvals(approvals.clone()));
        // Runs the call, answers the card it shows (if any) and gives the card.
        let with_card = |args: Value, answer: crate::approvals::ApprovalAnswer| {
            let (asking, lead) = (tools.clone(), s.lead.clone());
            let waiting = std::thread::spawn(move || call(&asking, &lead, "app_action", args));
            let card = loop {
                if let Some(card) = approvals.pending().first().cloned() {
                    break card;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            approvals.answer(card.id, answer);
            (waiting.join().unwrap(), card)
        };
        let act = |args: Value| call(&tools, &s.lead, "app_action", args);
        use crate::approvals::ApprovalAnswer::{Deny, Once};

        // The Archived list, and one card naming every chat to delete.
        let (error, text) = act(json!({"action": "list_archived"}));
        assert!(!error && text.contains("2 archived chats"), "{text}");
        assert!(text.contains(&venus.planet_name) && text.contains(&mars.planet_name), "{text}");
        assert!(!text.contains(&earth.planet_name), "{text}");
        drain();
        let ((error, text), card) =
            with_card(json!({"action": "delete_archived", "value": "all"}), Once);
        assert!(!error, "{text}");
        assert_eq!(card.kind, crate::approvals::DELETE_CHAT);
        assert!(card.title.contains("2 archived chats"), "{}", card.title);
        assert!(
            card.detail.contains(&venus.planet_name) && card.detail.contains(&mars.planet_name),
            "{}",
            card.detail
        );
        let seen = drain();
        assert!(
            seen.iter().any(|n| matches!(n, HubNotice::AppAction(AppAction::DeleteChats(ids))
                if ids.len() == 2 && ids.contains(&venus.id) && ids.contains(&mars.id))),
            "{seen:?}"
        );
        let (error, text) = act(json!({"action": "delete_archived", "value": "Pluto"}));
        assert!(error && text.contains("No archived chat is called Pluto"), "{text}");

        // Projects: made and shown at once; deleting asks, and No keeps it.
        let (error, text) = act(json!({"action": "create_project", "project": "Garden"}));
        assert!(!error && text.contains("Made the project Garden"), "{text}");
        let ((error, text), card) =
            with_card(json!({"action": "delete_project", "project": "Shop"}), Deny);
        assert!(!error && text.contains("said no"), "{text}");
        assert!(
            card.title.contains("Shop") && card.detail.contains("stay on disk"),
            "{}",
            card.detail
        );
        assert!(
            !drain().iter().any(|n| matches!(n, HubNotice::AppAction(AppAction::DeleteProject(_))))
        );
        let ((error, text), _) =
            with_card(json!({"action": "delete_project", "project": "Shop"}), Once);
        assert!(!error, "{text}");
        assert!(
            drain().contains(&HubNotice::AppAction(AppAction::DeleteProject(project.id.clone())))
        );
        let (error, _) = act(json!({"action": "remove_project", "project": "Shop"}));
        assert!(!error);
        assert!(
            drain().contains(&HubNotice::AppAction(AppAction::RemoveProject(project.id.clone())))
        );

        // Settings: a safe one is saved at once, one giving more reach asks,
        // and the ones only the user may change are refused.
        let (error, text) =
            act(json!({"action": "set_setting", "value": "ui.theme", "setting": "light"}));
        assert!(!error, "{text}");
        assert_eq!(
            s.hub.with_store(|st| st.get_setting("ui.theme")).unwrap().as_deref(),
            Some("light")
        );
        assert!(
            drain().contains(&HubNotice::AppAction(AppAction::SettingChanged("ui.theme".into())))
        );
        let (error, text) = act(json!({"action": "get_setting", "value": "ui.theme"}));
        assert!(!error && text == "ui.theme = light", "{text}");
        let ((error, text), card) = with_card(
            json!({"action": "set_setting", "value": "computer.enabled", "setting": "on"}),
            Deny,
        );
        assert!(!error && text.contains("said no"), "{text}");
        assert_eq!(card.kind, crate::approvals::CHANGE_SETTING);
        assert_eq!(s.hub.with_store(|st| st.get_setting("computer.enabled")).unwrap(), None);
        let (error, text) =
            act(json!({"action": "set_setting", "value": "default_mode", "setting": "full-auto"}));
        assert!(error && text.contains("only by the user"), "{text}");
        let (error, text) = act(json!({"action": "set_setting", "value": "nope", "setting": "1"}));
        assert!(error && text.contains("no setting nope"), "{text}");
        let (error, text) = act(json!({"action": "list_settings"}));
        assert!(
            !error && text.contains("ui.theme = light") && !text.contains("default_mode"),
            "{text}"
        );

        // A chat's agent, model and mode; full auto stays the user's call.
        let (error, text) = act(
            json!({"action": "set_chat", "chat": earth.planet_name, "model": "fast", "mode": "plan"}),
        );
        assert!(!error, "{text}");
        assert!(drain().contains(&HubNotice::AppAction(AppAction::ChatSettings {
            chat: earth.id.clone(),
            agent: None,
            model: Some("fast".into()),
            effort: None,
            mode: Some(PermissionMode::Plan),
        })));
        let (error, text) =
            act(json!({"action": "set_chat", "chat": earth.planet_name, "agent": "nobody"}));
        assert!(error && text.contains("no agent"), "{text}");
        let full = json!({"action": "set_chat", "chat": earth.planet_name, "mode": "full-auto"});
        let (error, text) = act(full.clone());
        assert!(error && text.contains("only the user can turn it on"), "{text}");
        s.hub.with_store(|st| st.set_setting(bhippi_core::BYPASS_ALLOWED_SETTING, "on")).unwrap();
        let ((error, text), card) = with_card(full, Deny);
        assert!(!error && text.contains("keeps its mode"), "{text}");
        assert!(card.title.contains("full auto"), "{}", card.title);

        // Mission Control, the phone page and its status.
        drain();
        let (error, _) = act(json!({"action": "mission_control"}));
        assert!(!error);
        let (error, text) = act(json!({"action": "show_phone_pairing"}));
        assert!(!error && text.contains("QR"), "{text}");
        let seen = drain();
        assert!(seen.contains(&HubNotice::Navigate(NavTarget::MissionControl)), "{seen:?}");
        assert!(seen.contains(&HubNotice::Navigate(NavTarget::Settings(Some("Phone".into())))));
        s.hub.set_app_view(&AppView {
            phone: Some("on at http://pc:7777; 1 phone connected".into()),
            ..Default::default()
        });
        let (error, text) = act(json!({"action": "phone_status"}));
        assert!(!error && text.contains("1 phone connected"), "{text}");
    }

    #[test]
    fn app_navigate_resolves_names_and_tells_the_ui() {
        let s = setup();
        let notices = s._core.notices();
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].clone();
        let venus = {
            let mut store = s.store.lock().unwrap();
            store.create_chat(&project.id, "echo").unwrap()
        };
        let cases = [
            ("home", "Showing the projects window.", NavTarget::Home),
            ("mission control", "Showing Mission Control.", NavTarget::MissionControl),
            (
                "settings voice",
                "Showing Settings › Voice.",
                NavTarget::Settings(Some("Voice".into())),
            ),
            ("project shop", "Showing Shop.", NavTarget::Project(project.id.clone())),
            (
                &format!("chat {}", venus.planet_name),
                &format!("Showing {} in Shop.", venus.planet_name),
                NavTarget::Chat(venus.id.clone()),
            ),
        ];
        for (target, said, notice) in cases {
            let (error, text) =
                call(&s.tools, &s.lead, "app_navigate", json!({ "target": target }));
            assert!(!error && text == said, "{target}: {text}");
            let seen: Vec<HubNotice> = std::iter::from_fn(|| notices.try_recv().ok()).collect();
            assert!(seen.contains(&HubNotice::Navigate(notice)), "{target}: {seen:?}");
        }
        for (target, problem) in [
            ("project Nowhere", "Projects: Shop"),
            ("chat Pluto", "No chat is called"),
            ("settings wallpaper", "no settings page"),
            ("kitchen", "Targets:"),
        ] {
            let (error, text) =
                call(&s.tools, &s.lead, "app_navigate", json!({ "target": target }));
            assert!(error && text.contains(problem), "{target}: {text}");
        }
        let lead = s.lead.chat_id.clone().unwrap();
        let (error, text) =
            call(&s.tools, &s.lead, "app_navigate", json!({ "target": format!("chat {lead}") }));
        assert!(error && text.contains("Orchestrator's own chat"), "{text}");
    }

    #[test]
    fn project_continue_opens_the_latest_chat() {
        let s = setup();
        let notices = s._core.notices();
        let (error, text) =
            call(&s.tools, &s.lead, "project_continue", json!({ "project": "Shop" }));
        assert!(!error && text.starts_with("Shop has no chats yet"), "{text}");
        assert!(
            std::iter::from_fn(|| notices.try_recv().ok())
                .any(|n| matches!(n, HubNotice::Navigate(NavTarget::Project(_))))
        );

        call(&s.tools, &s.lead, "chat_spawn", json!({ "project": "Shop", "brief": "Build it" }));
        wait_for_reply(&s.tools, &s.lead, "Mercury");
        let (error, text) =
            call(&s.tools, &s.lead, "project_continue", json!({ "project": "shop" }));
        assert!(!error, "{text}");
        assert!(text.starts_with("Showing Shop with its latest chat, Mercury."), "{text}");
        assert!(
            text.contains("Mercury has finished its turn.") && text.ends_with("Echo: Build it"),
            "{text}"
        );
        let mercury = s
            .hub
            .with_store(|st| st.list_chats())
            .unwrap()
            .into_iter()
            .find(|c| c.planet_name == "Mercury")
            .unwrap();
        assert!(
            std::iter::from_fn(|| notices.try_recv().ok())
                .any(|n| n == HubNotice::Navigate(NavTarget::Chat(mercury.id.clone())))
        );
        let (error, text) =
            call(&s.tools, &s.lead, "project_continue", json!({ "project": "Nowhere" }));
        assert!(error && text.contains("no project"), "{text}");
    }

    #[test]
    fn a_chat_hands_off_to_an_existing_chat() {
        let s = setup();
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let (source, other) = {
            let mut store = s.store.lock().unwrap();
            (
                store.create_chat(&project, "echo").unwrap(),
                store.create_chat(&project, "echo").unwrap(),
            )
        };
        s.hub.send(&source.id, "Plan the database").unwrap();
        wait_for_reply(&s.tools, &s.lead, &source.id);
        let caller = Caller { chat_id: Some(source.id.clone()), name: source.planet_name.clone() };
        let (error, text) =
            call(&s.tools, &caller, "handoff_create", json!({ "to_chat": other.planet_name }));
        assert!(!error, "{text}");
        assert!(text.starts_with(&format!("Handed off to {}.", other.planet_name)), "{text}");
        wait_for_reply(&s.tools, &s.lead, &other.id);
        // The source gets a report once the other chat finished its turn.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let events = s.store.lock().unwrap().list_events(&source.id).unwrap();
            if events.iter().any(|e| matches!(e, AgentEvent::HandoffReport { ok: true, .. })) {
                break;
            }
            assert!(Instant::now() < deadline, "no report");
            std::thread::sleep(Duration::from_millis(10));
        }
        let (error, text) =
            call(&s.tools, &caller, "handoff_create", json!({ "project": "Nowhere" }));
        assert!(error && text.contains("no project"), "{text}");
    }

    #[test]
    fn a_chat_hands_off_through_the_tool() {
        let s = setup();
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let source = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        s.hub.send(&source.id, "Plan the database").unwrap();
        let caller = Caller { chat_id: Some(source.id.clone()), name: source.planet_name.clone() };
        wait_for_reply(&s.tools, &s.lead, &source.id);

        let (error, text) =
            call(&s.tools, &caller, "handoff_create", json!({ "note": "Use SQLite" }));
        assert!(!error, "{text}");
        assert!(text.starts_with("Handed off to Venus."), "{text}");
        let reply = wait_for_reply(&s.tools, &s.lead, "Venus");
        // The echo agent repeats the brief's first line.
        assert!(
            reply.ends_with(&format!("Echo: # Handoff from {} (Echo · Shop)", source.planet_name)),
            "{reply}"
        );
        let handoffs = s.store.lock().unwrap().handoffs_for_chat(&source.id).unwrap();
        assert_eq!(handoffs.len(), 1);
        assert!(handoffs[0].brief_md.contains("## Note from the user\nUse SQLite"));
        assert!(handoffs[0].brief_md.contains("## Goal\nPlan the database"));

        let (error, text) = call(&s.tools, &Caller::anonymous(), "handoff_create", json!({}));
        assert!(error && text.contains("only from a chat"), "{text}");
    }

    fn user_chat(s: &Setup) -> Caller {
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let chat = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        Caller { chat_id: Some(chat.id), name: chat.planet_name }
    }

    /// 2026-12-21: the Orchestrator gave Codex a Claude model; every message
    /// of that chat failed.
    #[test]
    fn a_model_of_another_agent_is_refused_and_unknown_names_are_not() {
        let list = |id: &str, models: &[&str]| {
            (id.to_string(), models.iter().map(|m| m.to_string()).collect())
        };
        let listed = [
            list("claude", &["opus", "claude-fable-5-2"]),
            list("codex", &["gpt-6-sol"]),
            list("new", &[]),
        ];
        let why = anothers_model("codex", "claude-fable-5-2", &listed).unwrap();
        assert!(why.contains("Pass agent \"claude\"") && why.contains("gpt-6-sol"), "{why}");
        for (agent, model) in [("codex", "gpt-6-sol"), ("codex", "gpt-7"), ("new", "opus")] {
            assert_eq!(anothers_model(agent, model, &listed), None);
        }
    }

    #[test]
    fn option_lines_list_models_accounts_and_limits() {
        assert_eq!(option_lines(&[]), "No agents are available for chats.");
        let text = option_lines(&[AgentOption {
            id: "claude".into(),
            name: "Claude".into(),
            models: vec!["opus".into(), "sonnet".into()],
            accounts: vec![
                AccountOption {
                    label: "Work".into(),
                    state: "ready".into(),
                    limit: Some("5h 40% used".into()),
                    current: true,
                },
                AccountOption { label: "Home".into(), state: "ready".into(), ..Default::default() },
            ],
            current: true,
        }]);
        assert!(text.contains("Claude [agent claude] (yours)"), "{text}");
        assert!(text.contains("models: opus, sonnet"), "{text}");
        assert!(text.contains("account \"Work\": ready, 5h 40% used, yours"), "{text}");
        assert!(text.contains("account \"Home\": ready"), "{text}");
    }

    #[test]
    fn subchat_spawn_starts_on_the_asked_account() {
        let s = setup();
        let me = user_chat(&s);
        let me_id = me.chat_id.clone().unwrap();
        s.store.lock().unwrap().set_chat_status(&me_id, ChatStatus::Running).unwrap();
        // No accounts yet: asking for one says so, and agent "?" says so too.
        let (error, text) =
            call(&s.tools, &me, "subchat_spawn", json!({ "brief": "y", "account": "Work" }));
        assert!(error && text.contains("no added accounts"), "{text}");
        let (error, text) = call(&s.tools, &me, "subchat_spawn", json!({ "agent": "?" }));
        assert!(
            !error && text.contains("[agent echo]") && text.contains("own sign-in only"),
            "{text}"
        );

        let work = s
            .store
            .lock()
            .unwrap()
            .add_account(
                bhippi_store::NewAccount {
                    id: None,
                    agent_id: "echo".into(),
                    label: "Work".into(),
                    kind: bhippi_store::AccountKind::Profile,
                    profile_dir: None,
                    needs_login: false,
                },
                "Account",
            )
            .unwrap();
        let (error, text) =
            call(&s.tools, &me, "subchat_spawn", json!({ "brief": "y", "account": "Nope" }));
        assert!(error && text.contains("\"Work\""), "{text}");
        let (error, text) = call(&s.tools, &me, "subchat_spawn", json!({ "agent": "?" }));
        assert!(!error && text.contains("account \"Work\": ready"), "{text}");

        let (error, text) =
            call(&s.tools, &me, "subchat_spawn", json!({ "brief": "y", "account": "work" }));
        assert!(!error, "{text}");
        let chats = s.store.lock().unwrap().list_chats().unwrap();
        let sub = chats.iter().find(|c| c.parent_chat_id.as_deref() == Some(&me_id)).unwrap();
        let store = s.store.lock().unwrap();
        assert_eq!(store.chat_account_id(&sub.id).unwrap().as_deref(), Some(work.id.as_str()));
        // Not pinned: when Work runs out mid-task the sub-chat moves on.
        assert!(!store.chat_account_pinned(&sub.id).unwrap());
    }

    #[test]
    fn video_tool_reaches_only_this_chats_attachments() {
        let s = setup();
        std::fs::create_dir_all(s.dir.join("Shop")).unwrap();
        let a = user_chat(&s);
        let b = user_chat(&s);
        let id = a.chat_id.as_deref().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        s.store
            .lock()
            .unwrap()
            .append_event(
                id,
                &bhippi_protocol::AgentEvent::UserMessage {
                    message_id: "v".into(),
                    text: "inspect".into(),
                    files: vec![outside.path().display().to_string()],
                },
            )
            .unwrap();
        let all = AllTools {
            chats: ChatTools::new(s.tools.ops.clone()),
            browser: None,
            browser_enabled: Arc::new(|| false),
            computer: None,
            apps: None,
            mobile: None,
            extra: vec![],
            used: Default::default(),
        };
        assert_eq!(all.chats.ops.video_attachments(id), vec![outside.path().to_owned()]);
        let schema = all.call(&a, "more_tools", &json!({"name":"video_frames"})).unwrap();
        assert!(schema.content[0]["text"].as_str().unwrap().contains("start_frame"));
        let blocked = all
            .call(
                &b,
                "more_tools",
                &json!({"name":"video_frames","arguments":{"path":outside.path()}}),
            )
            .unwrap();
        assert!(
            blocked.is_error && blocked.content[0]["text"].as_str().unwrap().contains("attach"),
            "{:?}",
            blocked.content
        );
        assert!(names(&all.list(&b)).contains(&"video_frames"));
        assert!(!names(&all.list(&a)).contains(&"video_frames"));
    }

    #[test]
    fn peers_and_children_can_message_without_management_rights() {
        let s = setup();
        let a = user_chat(&s);
        let b = user_chat(&s);
        let send = |from: &Caller, to: &Caller| {
            let (error, text) =
                call(&s.tools, from, "subchat_send", json!({"chat":to.chat_id,"text":"hello"}));
            assert!(!error, "{text}");
        };
        send(&a, &b);
        assert!(
            s.tools.ops.own_chat(a.chat_id.as_ref().unwrap(), b.chat_id.as_ref().unwrap()).is_err()
        );
        let (error, text) = call(&s.tools, &a, "subchat_spawn", json!({"brief":"check"}));
        assert!(!error, "{text}");
        let child = s.tools.ops.subchats(a.chat_id.as_ref().unwrap()).remove(0).chat;
        let child = Caller { chat_id: Some(child.id), name: child.name };
        send(&child, &a);
        send(&b, &child);
    }

    /// Plan U12.1/U12.9: three chats open in one project and one in
    /// another; chat A asks how many there are and what chat C is doing.
    /// Before U12 a project chat had only `peers` ("2 others", no total) and
    /// `chat_status` answered "only available to the Bhippi Orchestrator".
    #[test]
    fn three_chats_see_each_other_and_resolve_names() {
        let s = setup();
        let a = user_chat(&s);
        let b = user_chat(&s);
        let c = user_chat(&s);
        let c_id = c.chat_id.clone().unwrap();
        s.store.lock().unwrap().rename_chat(&c_id, "Page fixes").unwrap();
        let other = s.store.lock().unwrap().add_project(&s.dir.join("Blog").to_string_lossy());
        let other = other.unwrap();
        let blog = s.store.lock().unwrap().create_chat(&other.id, "echo").unwrap();
        s.hub.set_app_view(&AppView {
            chat: Some(a.name.clone()),
            chat_id: a.chat_id.clone(),
            panes: vec![a.name.clone(), b.name.clone(), "Page fixes".into()],
            pane_ids: vec![a.chat_id.clone().unwrap(), b.chat_id.clone().unwrap(), c_id.clone()],
            ..Default::default()
        });

        let (error, list) = call(&s.tools, &a, "chat_list", json!({}));
        assert!(!error, "{list}");
        let lines: Vec<&str> = list.lines().collect();
        assert_eq!(
            lines[0],
            format!("4 chats in 2 projects, 0 working. You are {} in Shop.", a.name)
        );
        assert_eq!(lines[1], "Shop (3):");
        assert_eq!(lines[2], format!("- {} (you) · Echo · idle · on screen, focused", a.name));
        assert!(list.contains(&format!("- \"Page fixes\" ({}) · Echo · idle · on screen", c.name)));
        assert!(list.contains(&format!("Blog (1):\n- {} · Echo · idle", blog.planet_name)));

        // By title or planet, any case; the user's word for it works.
        for name in ["page fixes", "PAGE FIXES", &c.name.to_lowercase(), &c_id] {
            let (error, text) = call(&s.tools, &a, "chat_status", json!({ "chat": name }));
            assert!(!error, "{name}: {text}");
            assert!(text.starts_with(&format!("\"Page fixes\" ({}) · Echo · idle", c.name)));
        }
        // A chat in another project is found too.
        let (error, text) = call(&s.tools, &a, "chat_status", json!({ "chat": "blog's" }));
        assert!(error && text.contains("Did you mean") || error, "{text}");
        let (error, text) =
            call(&s.tools, &a, "chat_status", json!({ "chat": blog.planet_name.to_uppercase() }));
        assert!(!error && text.contains("project Blog"), "{text}");
        // A miss says what exists and what is close, never only "no".
        let (error, text) = call(&s.tools, &a, "chat_status", json!({ "chat": "Page fix" }));
        assert!(error, "{text}");
        assert!(text.contains("Did you mean \"Page fixes\""), "{text}");
        assert!(text.contains(&format!("Chats: {} (Shop)", a.name)), "{text}");

        let (error, text) = call(&s.tools, &a, "chat_result", json!({ "chat": "page fixes" }));
        assert!(!error && text.ends_with("It has not replied yet."), "{text}");

        let (error, text) = call(&s.tools, &a, "app_state", json!({}));
        assert!(!error, "{text}");
        assert!(text.contains(&format!("Chats on screen: {}, {}, Page fixes", a.name, b.name)));
        assert!(
            text.contains(&format!("Chats: 4 chats in 2 projects, 0 working. You are {}", a.name))
        );
        assert!(!text.contains("This run"), "no Orchestrator spend: {text}");

        // peers: the whole count, the caller included.
        let (_, text) = call(&s.tools, &a, "peers", json!({}));
        assert!(
            text.starts_with(&format!("This project has 3 chats: you ({}) and 2 others.", a.name)),
            "{text}"
        );
        assert!(text.contains("\"Page fixes\" ("), "{text}");
    }

    #[test]
    fn a_new_chat_is_seen_at_once() {
        let s = setup();
        let a = user_chat(&s);
        let (_, before) = call(&s.tools, &a, "chat_list", json!({}));
        assert!(before.starts_with("1 chat in 1 project"), "{before}");
        let b = user_chat(&s);
        let (_, after) = call(&s.tools, &a, "chat_list", json!({}));
        assert!(after.starts_with("2 chats in 1 project"), "{after}");
        assert!(after.contains(&format!("- {} · Echo · idle", b.name)), "{after}");
        let (error, text) = call(&s.tools, &a, "chat_status", json!({ "chat": b.name }));
        assert!(!error, "{text}");
        s.store
            .lock()
            .unwrap()
            .set_chat_status(b.chat_id.as_deref().unwrap(), ChatStatus::Running)
            .unwrap();
        let (_, text) = call(&s.tools, &a, "chat_status", json!({ "chat": b.name }));
        assert!(text.contains("is still working"), "{text}");
    }

    #[test]
    fn peers_pages_instead_of_cutting_off() {
        let s = setup();
        let me = user_chat(&s);
        for _ in 0..PEERS_LIMIT + 2 {
            user_chat(&s);
        }
        let (_, first) = call(&s.tools, &me, "peers", json!({}));
        let others = PEERS_LIMIT + 2;
        assert!(first.starts_with(&format!(
            "This project has {} chats: you ({}) and {others} others.",
            others + 1,
            me.name
        )));
        assert_eq!(first.lines().count(), PEERS_LIMIT + 2, "{first}");
        assert!(first.ends_with(&format!(
            "(Showing 1–{PEERS_LIMIT} of {others} others; call peers with page 2 for more.)"
        )));
        let (_, second) = call(&s.tools, &me, "peers", json!({ "page": 2 }));
        assert_eq!(second.lines().count(), 3, "{second}");
        let (_, third) = call(&s.tools, &me, "peers", json!({ "page": 3 }));
        assert!(third.ends_with("There is no page 3; pages 1 to 2."), "{third}");
    }

    /// Plan SW01–SW08: a chat hands Bhippi a task list; the scheduler runs it on
    /// real (echo) sub-chats in dependency order, one writer per file, with the
    /// lead's evidence or an independent reviewer before a task counts as done.
    #[test]
    fn a_team_run_drives_sub_chats_through_the_scheduler() {
        let s = setup();
        let me = user_chat(&s);
        let me_id = me.chat_id.clone().unwrap();
        s.store.lock().unwrap().set_chat_status(&me_id, ChatStatus::Running).unwrap();
        let listed = s.tools.list(&me);
        assert!(!names(&listed).contains(&"subchat_team"), "off by default");
        let (error, text) = call(&s.tools, &me, "subchat_team", json!({ "action": "status" }));
        assert!(error && text.contains("Team runs are off"), "{text}");
        s.store.lock().unwrap().set_setting(bhippi_core::subchats::TEAM_KEY, "on").unwrap();
        assert!(names(&s.tools.list(&me)).contains(&"subchat_team"));

        let (error, text) = call(
            &s.tools,
            &me,
            "subchat_team",
            json!({ "action": "start", "tasks": [{ "title": "B", "brief": "x", "after": [0] }] }),
        );
        assert!(error && text.contains("after may only name earlier tasks"), "{text}");

        let tasks = json!([
            { "title": "Write A", "brief": "Do A", "files": ["src/a.rs"] },
            { "title": "Write B", "brief": "Do B", "after": [0], "files": ["src\\a.rs"] },
            { "title": "Write C", "brief": "Do C", "review": true, "role": "Integration" },
        ]);
        let (error, text) =
            call(&s.tools, &me, "subchat_team", json!({ "action": "start", "tasks": tasks }));
        assert!(!error, "{text}");
        assert!(text.contains("#0 Write A — working in"), "{text}");
        assert!(text.contains("#1 Write B — waiting"), "{text}");
        assert!(text.contains("#2 Write C — working in"), "{text}");
        let (error, text) =
            call(&s.tools, &me, "subchat_team", json!({ "action": "start", "tasks": tasks }));
        assert!(error && text.contains("already going"), "{text}");

        let wait = |s: &Setup| {
            let (error, text) = call(&s.tools, &me, "subchat_wait", json!({ "timeout_s": 5 }));
            assert!(!error, "{text}");
        };
        wait(&s);
        let (_, text) = call(&s.tools, &me, "subchat_team", json!({ "action": "status" }));
        assert!(text.contains("#0 Write A — waiting for your check"), "{text}");
        assert!(text.contains("#2 Write C — being reviewed by"), "{text}");
        assert!(text.contains("#1 Write B — waiting"), "B waits for A: {text}");

        let (error, text) = call(
            &s.tools,
            &me,
            "subchat_team",
            json!({ "action": "check", "task": 0, "ok": true, "evidence": " " }),
        );
        assert!(error && text.contains("needs evidence"), "{text}");
        let (error, text) = call(
            &s.tools,
            &me,
            "subchat_team",
            json!({ "action": "check", "task": 0, "ok": true, "evidence": "cargo test: 3 passed" }),
        );
        assert!(!error, "{text}");
        assert!(text.contains("#0 Write A — verified"), "{text}");
        assert!(text.contains("#1 Write B — working in"), "B starts once A is verified: {text}");

        wait(&s);
        let (_, text) = call(&s.tools, &me, "subchat_team", json!({ "action": "status" }));
        assert!(text.contains("#1 Write B — waiting for your check"), "{text}");
        // The echo reviewer never says VERIFIED, so the review fails the task.
        assert!(text.contains("#2 Write C — failed — Review:"), "{text}");

        let (_, text) = call(
            &s.tools,
            &me,
            "subchat_team",
            json!({ "action": "check", "task": 1, "ok": false, "evidence": "B is empty" }),
        );
        assert!(text.contains("#1 Write B — working in"), "one retry: {text}");
        let (_, text) = call(&s.tools, &me, "subchat_team", json!({ "action": "stop" }));
        assert!(text.contains("Stopped: Stopped by the lead."), "{text}");
        assert!(text.contains("#1 Write B — cancelled"), "{text}");
        assert!(text.contains("(peak 2)"), "{text}");

        let open = s.tools.ops.subchats(&me_id).iter().filter(|e| e.depth == 1).count();
        assert!(open <= 3, "idle sub-chats are reused, not respawned: {open}");
        let roles: Vec<_> = s
            .tools
            .ops
            .subchats(&me_id)
            .iter()
            .filter_map(|e| s.tools.ops.team_role(&e.chat.id))
            .collect();
        assert!(roles.contains(&"Review"), "{roles:?}");
    }

    #[test]
    fn descriptive_role_and_four_finished_children_allow_a_new_spawn() {
        let s = setup();
        let me = user_chat(&s);
        let id = me.chat_id.as_deref().unwrap();
        s.store.lock().unwrap().set_chat_status(id, ChatStatus::Running).unwrap();
        for _ in 0..5 {
            let (error, msg) = call(
                &s.tools,
                &me,
                "subchat_spawn",
                json!({"brief":"Finish the next task","role":"G3 completion"}),
            );
            assert!(!error, "{msg}");
            let (error, msg) = call(&s.tools, &me, "subchat_wait", json!({"timeout_s":5}));
            assert!(!error, "{msg}");
        }
        let entries = s.tools.ops.subchats(id);
        assert_eq!(entries.len(), 5);
        assert!(entries.iter().all(|e| s.tools.ops.team_role(&e.chat.id) == Some("Code")));
    }

    #[test]
    fn a_chat_spawns_waits_for_and_reads_its_sub_chats() {
        let s = setup();
        let me = user_chat(&s);
        // The caller is in the middle of its turn while it uses the tools.
        let me_id = me.chat_id.clone().unwrap();
        s.store.lock().unwrap().set_chat_status(&me_id, ChatStatus::Running).unwrap();
        let (error, text) = call(
            &s.tools,
            &me,
            "subchat_spawn",
            json!({ "brief": "Write the README", "workspace": "shared" }),
        );
        assert!(!error, "{text}");
        assert!(text.starts_with("Started sub-chat Venus with the brief (1 of 4 open)"), "{text}");

        let (error, text) =
            call(&s.tools, &me, "subchat_wait", json!({ "ids": ["Venus"], "timeout_s": 5 }));
        assert!(!error, "{text}");
        assert!(text.starts_with("Done waiting."), "{text}");
        assert!(text.contains("Echo: # Sub-chat brief from"), "{text}");
        let venus = s
            .hub
            .with_store(|st| st.list_chats())
            .unwrap()
            .into_iter()
            .find(|c| c.planet_name == "Venus")
            .unwrap();
        assert_eq!(venus.origin, ChatOrigin::SubChat);
        // Read by waiting, so it is not delivered again.
        assert_eq!(
            s.hub.with_store(|st| st.result_state(&venus.id)).unwrap(),
            Some(bhippi_store::ResultState::Collected)
        );

        let (_, list) = call(&s.tools, &me, "subchat_list", json!({}));
        assert!(list.starts_with("- Venus — project Shop, Echo, idle"), "{list}");
        assert!(list.contains("Limits: 1 of 4 open sub-chats, nesting up to 2 deep."), "{list}");
        let (error, text) = call(&s.tools, &me, "subchat_result", json!({ "chat": "Venus" }));
        assert!(!error && text.contains("has finished its turn"), "{text}");
        // Harness H3.3: a sub-chat in the shared folder has no branch to merge.
        let (error, text) =
            call(&s.tools, &me, "subchat_result", json!({ "chat": "Venus", "merge": "check" }));
        assert!(error && text.contains("no branch of its own"), "{text}");
        let (error, text) =
            call(&s.tools, &me, "subchat_result", json!({ "chat": "Venus", "merge": "now" }));
        assert!(error && text.contains("\"check\" or \"apply\""), "{text}");
        let (error, text) = call(
            &s.tools,
            &me,
            "subchat_send",
            json!({ "chat": venus.id, "text": "Add a usage section" }),
        );
        assert!(!error && text.starts_with("Sent to Venus"), "{text}");
        // Nothing working: waiting returns at once.
        let (error, text) = call(&s.tools, &me, "subchat_wait", json!({ "timeout_s": 5 }));
        assert!(!error, "{text}");

        // Another chat cannot drive Venus.
        let other = user_chat(&s);
        let (error, text) = call(&s.tools, &other, "subchat_result", json!({ "chat": "Venus" }));
        assert!(error && text.contains("not one of your sub-chats"), "{text}");
        let (error, text) =
            call(&s.tools, &me, "subchat_spawn", json!({ "brief": "x", "workspace": "cloud" }));
        assert!(error && text.contains("workspace must be"), "{text}");
    }

    #[test]
    fn turning_sub_chats_off_hides_spawning() {
        let s = setup();
        let me = user_chat(&s);
        SubChatSettings { enabled: false, ..Default::default() }
            .save(&s.store.lock().unwrap())
            .unwrap();
        let listed = s.tools.list(&me);
        // No sub-chats to read either: only the handoff, peers and the
        // read-only chat tools are listed.
        assert_eq!(
            names(&listed),
            ["handoff_create", "peers", "chat_list", "chat_status", "chat_result", "app_state"]
        );
        let (error, text) = call(&s.tools, &me, "subchat_spawn", json!({ "brief": "x" }));
        assert!(error && text.contains("turned sub-chats off"), "{text}");
    }

    #[test]
    fn a_chat_with_sub_chats_keeps_reading_them_when_they_are_off() {
        let s = setup();
        let me = user_chat(&s);
        let (error, text) = call(&s.tools, &me, "subchat_spawn", json!({ "brief": "x" }));
        assert!(!error, "{text}");
        SubChatSettings { enabled: false, ..Default::default() }
            .save(&s.store.lock().unwrap())
            .unwrap();
        let listed = s.tools.list(&me);
        assert!(!names(&listed).contains(&"subchat_spawn"));
        assert!(names(&listed).contains(&"subchat_wait"));
        assert!(names(&listed).contains(&"subchat_result"));
    }

    #[test]
    fn the_orchestrator_waits_for_its_chats() {
        let s = setup();
        let (error, text) = call(
            &s.tools,
            &s.lead,
            "chat_spawn",
            json!({ "project": "Shop", "brief": "Build it" }),
        );
        assert!(!error, "{text}");
        let (error, text) =
            call(&s.tools, &s.lead, "subchat_wait", json!({ "ids": ["Mercury"], "timeout_s": 5 }));
        assert!(!error && text.contains("Echo: Build it"), "{text}");
        let (_, list) = call(&s.tools, &s.lead, "subchat_list", json!({}));
        assert!(list.starts_with("- Mercury"), "{list}");
        let (error, text) = call(&s.tools, &s.lead, "subchat_spawn", json!({ "brief": "x" }));
        assert!(error && text.contains("chat_spawn"), "{text}");
    }

    /// A browser that is never driven: listing tools needs none.
    struct IdleBrowser;

    impl crate::BrowserOps for IdleBrowser {
        fn tabs(&self) -> Vec<bhippi_browser::TabInfo> {
            Vec::new()
        }
        fn active(&self) -> Option<bhippi_browser::TabId> {
            None
        }
        fn activate(&self, _: bhippi_browser::TabId) {}
        fn open_tab(&self, _: &str, _: bhippi_browser::TabOwner) -> Result<u64, String> {
            Err("idle".into())
        }
        fn navigate(&self, _: u64, _: &str) -> Result<String, String> {
            Err("idle".into())
        }
        fn wait_loaded(&self, _: u64, _: u64, _: Duration) -> bool {
            false
        }
        fn eval(&self, _: u64, _: &str) -> Result<String, String> {
            Err("idle".into())
        }
        fn cdp(&self, _: u64, _: &str, _: &Value) -> Result<Value, String> {
            Err("idle".into())
        }
        fn console(&self, _: u64) -> Vec<bhippi_browser::ConsoleEntry> {
            Vec::new()
        }
        fn capture(&self, _: u64) -> Result<Value, String> {
            Err("idle".into())
        }
        fn request_site(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn network(&self, _: u64) -> Vec<bhippi_browser::NetRequest> {
            Vec::new()
        }
    }

    /// Computer use switched on, never driven.
    struct IdleComputer;

    impl crate::ComputerOps for IdleComputer {
        fn enabled(&self) -> bool {
            true
        }
        fn screenshot(&self, _: &str) -> Result<crate::computer::Shot, String> {
            Err("idle".into())
        }
        fn click(&self, _: &str, _: f64, _: f64, _: &str, _: u32) -> Result<String, Idle> {
            Err("idle".into())
        }
        fn move_to(&self, _: &str, _: f64, _: f64) -> Result<String, Idle> {
            Err("idle".into())
        }
        fn scroll(&self, _: &str, _: f64, _: f64, _: i32, _: i32) -> Result<String, Idle> {
            Err("idle".into())
        }
        fn type_text(&self, _: &str, _: &str) -> Result<String, Idle> {
            Err("idle".into())
        }
        fn key(&self, _: &str, _: &str) -> Result<String, Idle> {
            Err("idle".into())
        }
        fn grant_once(&self, _: &str, _: bhippi_computer::guard::Risky) {}
    }

    type Idle = bhippi_computer::guard::ActionError;

    /// App launching on (the default), nothing installed or run.
    struct IdleApps;

    impl crate::AppsOps for IdleApps {
        fn enabled(&self) -> bool {
            true
        }
        fn list(&self) -> Vec<bhippi_computer::apps::AppEntry> {
            Vec::new()
        }
        fn launch(&self, _: &bhippi_computer::apps::AppEntry, _: &[String]) -> Result<u32, String> {
            Err("idle".into())
        }
        fn run(
            &self,
            _: &bhippi_computer::apps::RunSpec,
        ) -> Result<bhippi_computer::apps::RunOutcome, String> {
            Err("idle".into())
        }
        fn runs_dir(&self) -> std::path::PathBuf {
            std::env::temp_dir()
        }
        fn runs_freely(&self, _: &str) -> bool {
            false
        }
    }

    /// Harness plan H4.1: a project chat with computer use and app tools
    /// allowed lists neither until it uses them; `more_tools` describes and
    /// runs them, and the group is listed from then on. The Orchestrator
    /// lists everything it may use.
    #[test]
    fn unused_groups_are_unlisted_until_more_tools_runs_one() {
        let s = setup();
        let lead_id = s.lead.chat_id.clone().unwrap();
        let ops = Arc::new(CoreChatOps::new(
            s.hub.clone(),
            s.dir.join("orchestrator"),
            Arc::new({
                let root = s.dir.join("projects");
                move || root.clone()
            }),
        ));
        let all = AllTools {
            chats: ChatTools::new(ops),
            browser: None,
            browser_enabled: Arc::new(|| false),
            computer: Some(crate::ComputerTools::new(
                Arc::new(IdleComputer),
                Arc::new(move |chat: &str| chat == lead_id),
                Arc::new(|| true),
                None,
            )),
            apps: Some(crate::AppTools::new(Arc::new(IdleApps), None)),
            mobile: None,
            extra: Vec::new(),
            used: Default::default(),
        };
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let chat = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        let user = Caller { chat_id: Some(chat.id.clone()), name: chat.planet_name };
        let names = |c: &Caller| -> Vec<String> {
            all.list(c).iter().filter_map(|d| d["name"].as_str().map(String::from)).collect()
        };
        let listed = names(&user);
        assert!(listed.contains(&"more_tools".to_string()), "{listed:?}");
        assert!(!listed.iter().any(|n| n.starts_with("computer_") || n == "apps_list"));
        assert!(crate::rpc::server_instructions(&all, &user).contains("more_tools"));
        let lead = names(&s.lead);
        assert!(lead.contains(&"computer_ui".to_string()) && lead.contains(&"apps_list".into()));

        let about = all.call(&user, "more_tools", &json!({ "name": "apps_list" })).unwrap();
        let text = about.content[0]["text"].as_str().unwrap();
        assert!(!about.is_error && text.contains("parameters"), "{text}");
        let unknown = all.call(&user, "more_tools", &json!({ "name": "nope" })).unwrap();
        assert!(unknown.is_error);
        // The screener (H3.4) is unlisted and one more_tools call away.
        assert!(!listed.contains(&"screen_file".to_string()));
        let about = all.call(&user, "more_tools", &json!({ "name": "screen_file" })).unwrap();
        assert!(!about.is_error, "{:?}", about.content);
        // Empty arguments for a tool that needs some: its parameters again.
        let empty = json!({ "name": "screen_file", "arguments": {} });
        assert_eq!(all.call(&user, "more_tools", &empty).unwrap().content, about.content);
        let wrong = json!({ "name": "screen_file", "arguments": { "nonsense": 1 } });
        let wrong = all.call(&user, "more_tools", &wrong).unwrap();
        let text = wrong.content[0]["text"].as_str().unwrap();
        assert!(wrong.is_error && text.contains("Its parameters:"), "{text}");
        let ran = all
            .call(&user, "more_tools", &json!({ "name": "apps_list", "arguments": {} }))
            .unwrap();
        let direct = all.call(&user, "apps_list", &json!({})).unwrap();
        assert_eq!(ran.content, direct.content, "the same answer as a direct call");
        let listed = names(&user);
        assert!(listed.contains(&"apps_list".to_string()), "turned on: {listed:?}");
        assert!(!listed.iter().any(|n| n.starts_with("computer_")));

        // An app restart: a new server with nothing in memory, over the same
        // store, still lists the group the chat turned on, and only that one.
        let restarted = AllTools {
            chats: ChatTools::new(Arc::new(CoreChatOps::new(
                s.hub.clone(),
                s.dir.join("orchestrator"),
                Arc::new({
                    let root = s.dir.join("projects");
                    move || root.clone()
                }),
            ))),
            browser: None,
            browser_enabled: Arc::new(|| false),
            computer: Some(crate::ComputerTools::new(
                Arc::new(IdleComputer),
                Arc::new(|_: &str| false),
                Arc::new(|| true),
                None,
            )),
            apps: Some(crate::AppTools::new(Arc::new(IdleApps), None)),
            mobile: None,
            extra: Vec::new(),
            used: Default::default(),
        };
        let listed: Vec<String> = restarted
            .list(&user)
            .iter()
            .filter_map(|d| d["name"].as_str().map(String::from))
            .collect();
        assert!(listed.contains(&"apps_list".to_string()), "after a restart: {listed:?}");
        assert!(!listed.iter().any(|n| n.starts_with("computer_")), "{listed:?}");
        let saved = s
            .hub
            .with_store(|st| st.get_setting(&crate::more_tools::setting_key(&chat.id)).unwrap());
        assert_eq!(saved.as_deref(), Some("apps"));
    }

    /// The most tokens a project chat's Bhippi tools (schemas) plus server
    /// instructions may take, with sub-chats and the browser on (the
    /// defaults). Raise it only on purpose: every request pays it.
    // Raised from 1,600 for the peers, apps and chat-command tools (0.1.10),
    // and from 1,700 for the read-only chat tools every chat gets (U12),
    // and from 1,900 for the browser's reading and acting (U43).
    const PROJECT_CHAT_BUDGET: usize = 1_950;

    /// What each kind of chat gets from Bhippi's server, in estimated
    /// tokens: (tool schemas, instructions). Printed for `docs/token-audit.md`
    /// (`cargo test -p bhippi-mcp token_budget -- --nocapture`).
    #[test]
    fn token_budget_per_chat_kind() {
        use crate::budget::{estimate_tokens, tool_tokens};
        let s = setup();
        let lead_id = s.lead.chat_id.clone().unwrap();
        let ops = Arc::new(CoreChatOps::new(
            s.hub.clone(),
            s.dir.join("orchestrator"),
            Arc::new({
                let root = s.dir.join("projects");
                move || root.clone()
            }),
        ));
        let all = AllTools {
            chats: ChatTools::new(ops),
            browser: Some(crate::BrowserTools::new(Arc::new(IdleBrowser))),
            browser_enabled: Arc::new(|| true),
            computer: Some(crate::ComputerTools::new(
                Arc::new(IdleComputer),
                Arc::new(move |chat: &str| chat == lead_id),
                Arc::new(|| false),
                None,
            )),
            apps: Some(crate::AppTools::new(Arc::new(IdleApps), None)),
            mobile: None,
            extra: Vec::new(),
            used: Default::default(),
        };
        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let user_chat = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        let user = Caller { chat_id: Some(user_chat.id.clone()), name: user_chat.planet_name };
        let sub = s
            .hub
            .create_chat(NewChat {
                project_id: project,
                agent_id: "echo".into(),
                model: None,
                effort: None,
                mode: PermissionMode::Auto,
                origin: ChatOrigin::SubChat,
                parent_chat_id: Some(user_chat.id),
                placement: Placement::Shared,
            })
            .unwrap();
        let sub = Caller { chat_id: Some(sub.id), name: sub.planet_name };
        let mut project_total = 0;
        for (kind, caller) in
            [("project chat", &user), ("sub-chat", &sub), ("Orchestrator", &s.lead)]
        {
            let tools = all.list(caller);
            let schemas = tool_tokens(&tools);
            let names: usize = tools
                .iter()
                .map(|t| estimate_tokens(t["name"].as_str().unwrap_or_default()) + 4)
                .sum();
            let instructions = estimate_tokens(&crate::rpc::server_instructions(&all, caller));
            println!(
                "{kind}: {} tools, schemas {schemas} tok, names only {names} tok, \
                 instructions {instructions} tok",
                tools.len()
            );
            if let Ok(dir) = std::env::var("BHIPPI_DUMP_TOOLS") {
                let file = format!("{dir}/{}.json", kind.replace(' ', "-"));
                let dump = json!({
                    "tools": tools,
                    "instructions": crate::rpc::server_instructions(&all, caller),
                });
                std::fs::write(file, dump.to_string()).unwrap();
            }
            if caller == &user {
                project_total = schemas + instructions;
            }
        }
        assert!(
            project_total <= PROJECT_CHAT_BUDGET,
            "a project chat's Bhippi tools and instructions take {project_total} tokens, over \
             the budget of {PROJECT_CHAT_BUDGET}: shorten them or gate the new ones by settings"
        );
    }
}
