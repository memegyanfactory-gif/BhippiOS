//! Chat tools: `handoff_create` for every chat, and the Orchestrator's
//! tools (`project_list`, `project_create`, `project_open`, `chat_spawn`,
//! `chat_send`, `chat_status`, `chat_result`) for its own chat only.
//!
//! [`ChatTools`] parses arguments, applies the guard rails and words the
//! answers; [`ChatOps`] does the work. [`CoreChatOps`] is the real one, over
//! the core's [`ChatHub`].

use std::path::PathBuf;
use std::sync::Arc;

use bhippi_core::orchestrator::OrchestratorSettings;
use bhippi_core::{ChatHub, HandoffRequest, HubNotice, NewChat, Placement};
use bhippi_protocol::{Chat, ChatOrigin, ChatStatus, PermissionMode};
use serde_json::{Value, json};

use crate::rpc::{Caller, ToolOutput, ToolSet};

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
}

impl ChatInfo {
    fn line(&self) -> String {
        let model = self.model.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
        format!(
            "{} — project {}, {}{model}, {} [chat id {}]",
            self.name,
            self.project,
            self.agent,
            self.status.as_str(),
            self.id
        )
    }
}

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
}

/// What the chat tools need. `chat` arguments are a chat id or a planet name.
pub trait ChatOps: Send + Sync {
    fn is_orchestrator(&self, chat_id: &str) -> bool;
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
}

/// The chat tools over any [`ChatOps`].
pub struct ChatTools {
    ops: Arc<dyn ChatOps>,
}

const ORCHESTRATION: [&str; 7] = [
    "project_list",
    "project_create",
    "project_open",
    "chat_spawn",
    "chat_send",
    "chat_status",
    "chat_result",
];

fn text_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn required(args: &Value, key: &str, tool: &str) -> Result<String, String> {
    text_arg(args, key).ok_or_else(|| format!("{tool} needs `{key}`."))
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

fn chat_arg() -> Value {
    json!({ "type": "string", "description": "The chat's id (from chat_spawn) or its planet name, e.g. \"Venus\"." })
}

impl ChatTools {
    pub fn new(ops: Arc<dyn ChatOps>) -> Self {
        Self { ops }
    }

    fn handoff_tool() -> Value {
        tool(
            "handoff_create",
            "Hand your work to a new chat in the same project, for example to switch to another \
             agent or model. Bhippi writes a brief from this conversation (goal, latest requests, \
             decisions, tasks, changed files) unless you pass your own, starts the new chat in the \
             same folder and branch, and links both chats. Use it when the user asks for a handoff.",
            json!({
                "agent": { "type": "string", "description": "Agent id for the new chat: claude, codex, gemini, opencode, … Default: your own agent." },
                "model": { "type": "string", "description": "Model id for the new chat. Default: the agent's default." },
                "note": { "type": "string", "description": "A note added to the brief." },
                "brief": { "type": "string", "description": "Your own brief in markdown, instead of Bhippi's." },
            }),
            &[],
        )
    }

    fn orchestration_tools() -> Vec<Value> {
        vec![
            tool(
                "project_list",
                "List the user's projects: name, folder and number of chats.",
                json!({}),
                &[],
            ),
            tool(
                "project_create",
                "Create a new project: a folder under the user's Projects folder with `git init`, \
                 registered in Bhippi.",
                json!({ "name": { "type": "string", "description": "Folder name, e.g. \"invoice tracker\"." } }),
                &["name"],
            ),
            tool(
                "project_open",
                "Show a project's window to the user.",
                json!({ "name": { "type": "string", "description": "Project name or folder path." } }),
                &["name"],
            ),
            tool(
                "chat_spawn",
                "Start a new agent chat in a project and send it a brief as its first message. \
                 Returns the chat id. The chat shows in the project's sidebar, marked as started by \
                 the Orchestrator. There is a limit on chats per Orchestrator run.",
                json!({
                    "project": { "type": "string", "description": "Project name (see project_list)." },
                    "agent": { "type": "string", "description": "Agent id: claude, codex, gemini, opencode, … Default: the user's default agent." },
                    "model": { "type": "string", "description": "Model id. Default: the agent's default." },
                    "brief": { "type": "string", "description": "What the chat should do: goal, context, constraints, how to verify." },
                }),
                &["project", "brief"],
            ),
            tool(
                "chat_send",
                "Send a follow-up message to a chat. It is queued if the chat is busy.",
                json!({ "chat": chat_arg(), "text": { "type": "string" } }),
                &["chat", "text"],
            ),
            tool(
                "chat_status",
                "A chat's status: idle, queued, running, waiting (needs the user) or error.",
                json!({ "chat": chat_arg() }),
                &["chat"],
            ),
            tool(
                "chat_result",
                "A chat's latest finished reply, and whether it is still working.",
                json!({ "chat": chat_arg() }),
                &["chat"],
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
        };
        let chat = self.ops.handoff(from, request)?;
        Ok(format!(
            "Handed off to {}. The brief was sent as its first message; it continues on its own.\n{}",
            chat.name,
            chat.line()
        ))
    }

    fn orchestrate(&self, caller: &Caller, name: &str, args: &Value) -> Result<String, String> {
        let me = caller.chat_id.as_deref().unwrap_or_default();
        if !self.ops.is_orchestrator(me) {
            return Err(format!("{name} is only available to the Bhippi Orchestrator."));
        }
        match name {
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
            "chat_spawn" => {
                let (used, max) = (self.ops.children(me), self.ops.max_children());
                if used >= max {
                    return Err(format!(
                        "This Orchestrator run has already started {used} chats, the limit ({max}). \
                         Reuse one with chat_send, or ask the user to raise the limit in \
                         Settings › Orchestrator."
                    ));
                }
                let spawn = SpawnArgs {
                    project: required(args, "project", name)?,
                    agent: text_arg(args, "agent"),
                    model: text_arg(args, "model"),
                    brief: required(args, "brief", name)?,
                };
                let chat = self.ops.spawn(me, spawn)?;
                Ok(format!(
                    "Started {} with the brief ({} of {max} chats this run).\n{}\nCheck on it with \
                     chat_status or chat_result.",
                    chat.name,
                    used + 1,
                    chat.line()
                ))
            }
            "chat_send" => {
                let chat = self
                    .ops
                    .send(&required(args, "chat", name)?, &required(args, "text", name)?)?;
                Ok(format!("Sent to {}.\n{}", chat.name, chat.line()))
            }
            "chat_status" => Ok(self.ops.chat(&required(args, "chat", name)?)?.line()),
            "chat_result" => {
                let (chat, reply) = self.ops.result(&required(args, "chat", name)?)?;
                let state = match chat.status {
                    ChatStatus::Running | ChatStatus::Queued => {
                        format!("{} is still working.", chat.name)
                    }
                    ChatStatus::Waiting => {
                        format!(
                            "{} is waiting for the user (an approval or a question).",
                            chat.name
                        )
                    }
                    ChatStatus::Error => format!("{} stopped with an error.", chat.name),
                    ChatStatus::Idle | ChatStatus::Done => {
                        format!("{} has finished its turn.", chat.name)
                    }
                };
                Ok(match reply {
                    Some(reply) => format!("{state} Its latest reply:\n\n{reply}"),
                    None => format!("{state} It has not replied yet."),
                })
            }
            _ => Err(format!("unknown tool {name}")),
        }
    }
}

impl ToolSet for ChatTools {
    fn list(&self, caller: &Caller) -> Vec<Value> {
        let Some(chat) = caller.chat_id.as_deref() else { return Vec::new() };
        let mut tools = vec![Self::handoff_tool()];
        if self.ops.is_orchestrator(chat) {
            tools.extend(Self::orchestration_tools());
        }
        tools
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        let result = match name {
            "handoff_create" => self.handoff(caller, args),
            _ if ORCHESTRATION.contains(&name) => self.orchestrate(caller, name, args),
            _ => return None,
        };
        Some(result.map_or_else(ToolOutput::error, ToolOutput::text))
    }

    fn instructions(&self, caller: &Caller) -> Option<String> {
        let chat = caller.chat_id.as_deref()?;
        self.ops.is_orchestrator(chat).then(|| bhippi_core::orchestrator::PREAMBLE.to_string())
    }
}

/// Every tool the server offers: the chat tools, and the browser tools while
/// the user allows them.
pub struct AllTools {
    pub chats: ChatTools,
    pub browser: Option<crate::BrowserTools>,
    /// Read per request, so the setting applies at once.
    pub browser_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Computer use (the Orchestrator only, while the user has it on).
    pub computer: Option<crate::ComputerTools>,
}

impl ToolSet for AllTools {
    fn list(&self, caller: &Caller) -> Vec<Value> {
        let mut tools = self.chats.list(caller);
        if let Some(browser) = self.browser.as_ref().filter(|_| (self.browser_enabled)()) {
            tools.extend(browser.list(caller));
        }
        if let Some(computer) = &self.computer {
            tools.extend(computer.list(caller));
        }
        tools
    }

    fn instructions(&self, caller: &Caller) -> Option<String> {
        let parts: Vec<String> = [
            self.chats.instructions(caller),
            self.computer.as_ref().and_then(|c| c.instructions(caller)),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        if let Some(output) = self.chats.call(caller, name, args) {
            return Some(output);
        }
        if let Some(output) = self.computer.as_ref().and_then(|c| c.call(caller, name, args)) {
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

    /// A chat by id, else an active chat by planet name or title.
    fn find_chat(&self, chat: &str) -> Result<Chat, String> {
        if let Ok(found) = self.hub.chat(chat) {
            return Ok(found);
        }
        let chats = self.hub.with_store(|s| s.list_chats()).map_err(|e| e.to_string())?;
        chats
            .into_iter()
            .find(|c| {
                c.planet_name.eq_ignore_ascii_case(chat)
                    || c.title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(chat))
            })
            .ok_or_else(|| format!("There is no chat \"{chat}\"."))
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

impl ChatOps for CoreChatOps {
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
        let agent = args
            .agent
            .or(default_agent.filter(|a| self.hub.has_agent(a)))
            .unwrap_or_else(|| bhippi_core::orchestrator::DEFAULT_AGENT.to_string());
        self.check_agent(&agent)?;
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

    fn result(&self, chat: &str) -> Result<(ChatInfo, Option<String>), String> {
        let chat = self.find_chat(chat)?;
        let reply = self.hub.last_reply(&chat.id).map_err(|e| e.to_string())?;
        Ok((self.info(&chat), reply))
    }

    fn handoff(&self, from_chat_id: &str, args: HandoffArgs) -> Result<ChatInfo, String> {
        let source = self.hub.chat(from_chat_id).map_err(|e| e.to_string())?;
        let agent = args.agent.unwrap_or_else(|| source.agent_id.clone());
        self.check_agent(&agent)?;
        let draft =
            self.hub.draft_brief(&source.id, args.note.as_deref()).map_err(|e| e.to_string())?;
        let brief = match args.brief {
            Some(own) => match args.note.as_deref() {
                Some(note) => format!("{own}\n\n## Note\n{note}"),
                None => own,
            },
            None => draft.brief,
        };
        let model = if agent == source.agent_id && args.model.is_none() {
            source.model.clone()
        } else {
            args.model
        };
        let outcome = self
            .hub
            .handoff(HandoffRequest {
                from_chat_id: source.id,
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
    fn only_the_orchestrator_sees_the_orchestration_tools() {
        let s = setup();
        let listed = s.tools.list(&s.lead);
        assert_eq!(names(&listed)[..2], ["handoff_create", "project_list"]);
        assert_eq!(listed.len(), 8);

        let project = s.hub.with_store(|st| st.list_projects()).unwrap()[0].id.clone();
        let user_chat = s.store.lock().unwrap().create_chat(&project, "echo").unwrap();
        let user = Caller { chat_id: Some(user_chat.id), name: user_chat.planet_name };
        assert_eq!(names(&s.tools.list(&user)), ["handoff_create"]);
        assert!(s.tools.instructions(&s.lead).unwrap().contains("Orchestrator"));
        assert_eq!(s.tools.instructions(&user), None);
        assert!(s.tools.list(&Caller::anonymous()).is_empty());
        let (error, text) =
            call(&s.tools, &user, "chat_spawn", json!({ "project": "Shop", "brief": "x" }));
        assert!(error && text.contains("only available to the Bhippi Orchestrator"), "{text}");
        assert!(s.tools.call(&user, "nope", &json!({})).is_none());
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
        assert!(
            text.starts_with("Started Mercury with the brief (1 of 6 chats this run)"),
            "{text}"
        );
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
        while !call(&s.tools, &s.lead, "chat_result", json!({ "chat": "mercury" }))
            .1
            .ends_with("Echo: And tests")
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (_, status) = call(&s.tools, &s.lead, "chat_status", json!({ "chat": "Mercury" }));
        assert!(status.starts_with("Mercury — project Shop, Echo, idle"), "{status}");

        let (error, text) = call(&s.tools, &s.lead, "chat_status", json!({ "chat": "Pluto" }));
        assert!(error && text.contains("no chat"), "{text}");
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
}
