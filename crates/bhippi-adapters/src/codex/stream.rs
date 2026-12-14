//! Turns Codex app-server notifications into [`AgentEvent`]s.
//!
//! Pure and stateful: feed it `(method, params)` with [`Translator::handle`].
//! Server requests (approvals) and responses are the session's business.
//!
//! Verified notification shapes (codex-cli 0.172.0 schema): `item/started` and
//! `item/completed` (`{item: ThreadItem, threadId, turnId}`; items are tagged
//! by `type`: `agentMessage`, `reasoning`, `commandExecution`, `fileChange`,
//! `mcpToolCall`, `webSearch`, `dynamicToolCall`, `imageView`, ...),
//! `item/agentMessage/delta`, `item/reasoning/summaryTextDelta`,
//! `item/reasoning/textDelta`, `item/commandExecution/outputDelta`,
//! `item/fileChange/patchUpdated`, `item/mcpToolCall/progress` (all
//! `{threadId, turnId, itemId, ...}`), `turn/plan/updated`,
//! `thread/tokenUsage/updated`, `account/rateLimits/updated`, `error`
//! (`{error: TurnError, willRetry, threadId, turnId}`) and `turn/completed`
//! (`{threadId, turn: {id, status, error}}`).
//!
//! Sub-agents (codex-cli 0.172.0 schema: `collabAgentToolCall` items with
//! `tool: spawnAgent` and `receiverThreadIds`, `subAgentActivity` items with
//! `agentThreadId`) run in their own threads. Their notifications become the
//! same background-task events Claude Code's subagents give: `TaskStarted`
//! when one appears, its own items as `TaskEvent`s, and `TaskEnded` when its
//! turn completes or its parent reports it finished.

use std::collections::HashMap;

use bhippi_protocol::{AgentEvent, ExhaustedReason, TaskKind, TaskStatus, ToolKind};
use serde_json::Value;

use super::map::{self, RateLimits};

/// How a turn ended, from `turn/completed`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TurnEnd {
    pub turn_id: Option<String>,
    pub interrupted: bool,
    /// `Some` when the turn failed.
    pub error: Option<String>,
    pub exhausted: Option<(ExhaustedReason, Option<i64>)>,
}

#[derive(Debug, Clone)]
pub(crate) struct ToolInfo {
    pub kind: ToolKind,
    pub title: String,
    /// `fileChange` items: the latest `changes` array.
    pub changes: Vec<Value>,
    output: String,
}

#[derive(Default)]
struct Message {
    commentary: bool,
    text: String,
    done: bool,
}

impl Message {
    // Keep progress in history as ordinary assistant text so copying,
    // search and replay work even when the UI collapses it.
    fn display_id(&self, id: &str) -> String {
        if self.commentary { format!("codex-progress:{id}") } else { id.to_owned() }
    }
}

/// `TokenUsageBreakdown` fields we use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tokens {
    total: u64,
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
}

impl Tokens {
    fn from(value: Option<&Value>) -> Option<Self> {
        let value = value?;
        let field = |k: &str| value.get(k).and_then(Value::as_u64).unwrap_or(0);
        Some(Self {
            total: field("totalTokens"),
            input: field("inputTokens"),
            cached: field("cachedInputTokens"),
            cache_write: field("cacheWriteInputTokens"),
            output: field("outputTokens"),
        })
    }

    fn minus(self, before: Self) -> Self {
        Self {
            total: self.total.saturating_sub(before.total),
            input: self.input.saturating_sub(before.input),
            cached: self.cached.saturating_sub(before.cached),
            cache_write: self.cache_write.saturating_sub(before.cache_write),
            output: self.output.saturating_sub(before.output),
        }
    }
}

/// A sub-agent's thread, shown as a background task.
struct SubAgent {
    /// The task id its events carry (a new one per turn after the first).
    task_id: String,
    /// Its own thread's notifications, translated like ours.
    tr: Box<Translator>,
    /// When its current task started (for the duration).
    started_ms: i64,
    /// Its task has ended; a new turn starts a new one.
    ended: bool,
    /// How many tasks it has had.
    runs: usize,
    description: String,
    model: Option<String>,
    /// Its latest finished message (the task's summary).
    last_message: Option<String>,
}

#[derive(Default)]
pub(crate) struct Translator {
    thread_id: Option<String>,
    /// Sub-agent threads by thread id.
    subagents: HashMap<String, SubAgent>,
    /// Streamed agent messages by item id, in arrival order.
    messages: Vec<(String, Message)>,
    /// Reasoning items that streamed: item id → summary deltas were seen.
    reasoning: HashMap<String, bool>,
    tools: HashMap<String, ToolInfo>,
    /// Tool calls started and not yet ended, in start order.
    open_tools: Vec<String>,
    /// Running commands shown as background tasks: item id → started (Unix
    /// ms). Only the chat's own thread does this (`nested` is a sub-agent's).
    command_tasks: HashMap<String, i64>,
    nested: bool,
    /// The thread's cumulative usage as last reported (`tokenUsage.total`).
    known_total: Option<Tokens>,
    /// Usage before the current turn, and the turn's latest reading.
    turn_baseline: Option<Tokens>,
    turn_usage: Option<(Tokens, Tokens, Option<u64>)>,
    limits: HashMap<String, RateLimits>,
    /// The last non-retried `error` notification of the turn.
    turn_error: Option<Value>,
}

impl Translator {
    pub(crate) fn set_thread(&mut self, thread_id: &str) {
        self.thread_id = Some(thread_id.to_owned());
    }

    pub(crate) fn tool(&self, item_id: &str) -> Option<&ToolInfo> {
        self.tools.get(item_id)
    }

    /// Notifications for another thread (a sub-agent's) are not shown.
    fn ours(&self, params: &Value) -> bool {
        match (params.get("threadId").and_then(Value::as_str), &self.thread_id) {
            (Some(got), Some(ours)) => got == ours,
            _ => true,
        }
    }

    /// Handles one notification; returns `Some` when it ended a turn.
    pub(crate) fn handle(
        &mut self,
        method: &str,
        params: &Value,
        out: &mut Vec<AgentEvent>,
    ) -> Option<TurnEnd> {
        if method == "account/rateLimits/updated" {
            if let Some(snapshot) = params.get("rateLimits") {
                self.merge_limits(snapshot);
                out.extend(self.usage_limits());
            }
            return None;
        }
        if !self.ours(params) {
            if let Some(thread) = params.get("threadId").and_then(Value::as_str) {
                self.on_subagent(thread, method, params, out);
            }
            return None;
        }
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        match method {
            "item/started" => self.on_item(params.get("item")?, false, out),
            "item/completed" => self.on_item(params.get("item")?, true, out),
            "item/agentMessage/delta" => {
                let (id, delta) = (text("itemId")?, text("delta")?);
                if delta.is_empty() {
                    return None;
                }
                let message = self.message(id);
                if message.done {
                    return None;
                }
                message.text.push_str(delta);
                out.push(AgentEvent::MessageDelta {
                    message_id: message.display_id(id),
                    text: delta.to_owned(),
                });
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let (id, delta) = (text("itemId")?, text("delta")?);
                let summary = method.ends_with("summaryTextDelta");
                let seen_summary = self.reasoning.entry(id.to_owned()).or_insert(false);
                // Raw reasoning is shown only for items that send no summary.
                if summary {
                    *seen_summary = true;
                } else if *seen_summary {
                    return None;
                }
                if !delta.is_empty() {
                    out.push(AgentEvent::ThinkingDelta {
                        message_id: id.to_owned(),
                        text: delta.to_owned(),
                    });
                }
            }
            "item/reasoning/summaryPartAdded" => {
                let id = text("itemId")?;
                if self.reasoning.get(id) == Some(&true) {
                    out.push(AgentEvent::ThinkingDelta {
                        message_id: id.to_owned(),
                        text: "\n\n".to_owned(),
                    });
                }
            }
            "item/commandExecution/outputDelta" => {
                let (id, delta) = (text("itemId")?, text("delta")?);
                let tool = self.tools.get_mut(id)?;
                tool.output.push_str(delta);
                out.push(AgentEvent::ToolUpdate {
                    tool_call_id: id.to_owned(),
                    output: tool.output.clone(),
                });
            }
            "item/fileChange/patchUpdated" => {
                let id = text("itemId")?;
                let changes = params.get("changes").and_then(Value::as_array)?.clone();
                if let Some(tool) = self.tools.get_mut(id) {
                    tool.changes = changes;
                }
            }
            "item/mcpToolCall/progress" => {
                let (id, message) = (text("itemId")?, text("message")?);
                if self.tools.contains_key(id) {
                    out.push(AgentEvent::ToolUpdate {
                        tool_call_id: id.to_owned(),
                        output: message.to_owned(),
                    });
                }
            }
            "turn/plan/updated" => {
                if let Some(items) = params.get("plan").and_then(map::plan_items) {
                    out.push(AgentEvent::PlanUpdate { items });
                }
            }
            "thread/tokenUsage/updated" => self.on_usage(params.get("tokenUsage")?),
            "error" => {
                // A retried error leaves the turn running.
                if params.get("willRetry").and_then(Value::as_bool) != Some(true) {
                    self.turn_error = params.get("error").cloned();
                }
            }
            "turn/completed" => return Some(self.on_turn_completed(params.get("turn")?, out)),
            // turn/started is handled by the session; deltas of plan items,
            // hooks, diffs, MCP startup, warnings and future notifications
            // carry nothing we show.
            _ => {}
        }
        None
    }

    fn message(&mut self, id: &str) -> &mut Message {
        let pos = self.messages.iter().position(|(m, _)| m == id).unwrap_or_else(|| {
            self.messages.push((id.to_owned(), Message::default()));
            self.messages.len() - 1
        });
        &mut self.messages[pos].1
    }

    fn start_tool(
        &mut self,
        id: &str,
        info: ToolInfo,
        input: Option<String>,
        out: &mut Vec<AgentEvent>,
    ) {
        if self.tools.contains_key(id) {
            return;
        }
        out.push(AgentEvent::ToolStart {
            tool_call_id: id.to_owned(),
            kind: info.kind,
            title: info.title.clone(),
            input,
        });
        self.open_tools.push(id.to_owned());
        self.tools.insert(id.to_owned(), info);
    }

    fn end_tool(&mut self, id: &str, ok: bool, output: Option<String>, out: &mut Vec<AgentEvent>) {
        if !self.open_tools.iter().any(|t| t == id) {
            return;
        }
        self.open_tools.retain(|t| t != id);
        let output = output
            .filter(|o| !o.is_empty())
            .or_else(|| self.tools.get(id).map(|t| t.output.clone()).filter(|o| !o.is_empty()));
        out.push(AgentEvent::ToolEnd { tool_call_id: id.to_owned(), ok, output });
    }

    /// A command shown as a background task ended: it moves to Finished.
    fn end_command_task(&mut self, id: &str, status: TaskStatus, out: &mut Vec<AgentEvent>) {
        if let Some(started) = self.command_tasks.remove(id) {
            out.push(AgentEvent::TaskEnded {
                task_id: format!("cmd-{id}"),
                status,
                duration_ms: u64::try_from(bhippi_protocol::now_ms().saturating_sub(started)).ok(),
                summary: None,
            });
        }
    }

    fn on_item(&mut self, item: &Value, completed: bool, out: &mut Vec<AgentEvent>) {
        let Some(id) = item.get("id").and_then(Value::as_str) else { return };
        let text = |k: &str| item.get(k).and_then(Value::as_str);
        let status = text("status");
        let tool = |kind, title: String| ToolInfo {
            kind,
            title,
            changes: Vec::new(),
            output: String::new(),
        };
        match text("type").unwrap_or_default() {
            "agentMessage" if !completed && text("phase") == Some("commentary") => {
                let message = self.message(id);
                if message.text.is_empty() {
                    message.commentary = true;
                }
            }
            "agentMessage" if completed => {
                let full = text("text").unwrap_or_default().to_owned();
                let message = self.message(id);
                if message.done {
                    return;
                }
                if message.text.is_empty() && text("phase") == Some("commentary") {
                    message.commentary = true;
                }
                message.done = true;
                let full = if full.is_empty() { message.text.clone() } else { full };
                if message.commentary
                    && let Some(items) = commentary_plan(&full)
                {
                    out.push(AgentEvent::PlanUpdate { items });
                }
                if !full.is_empty() {
                    out.push(AgentEvent::MessageDone {
                        message_id: message.display_id(id),
                        text: full,
                    });
                }
                // Async questions arrive on a message, without a JSON-RPC
                // request to answer. Only the owning thread may ask the user.
                if !self.nested
                    && let Some(rows) = item.get("questions").and_then(Value::as_array)
                {
                    let questions: Vec<_> = rows
                        .iter()
                        .enumerate()
                        .filter_map(|(index, row)| {
                            let title = row.get("title")?.as_str()?.trim();
                            if title.is_empty() {
                                return None;
                            }
                            let options = row
                                .get("options")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(|label| bhippi_protocol::QuestionOption {
                                    label: label.into(),
                                    description: String::new(),
                                })
                                .collect();
                            Some(bhippi_protocol::Question {
                                id: index.to_string(),
                                header: String::new(),
                                question: title.into(),
                                options,
                                allow_other: true,
                                multi_select: false,
                            })
                        })
                        .collect();
                    if !questions.is_empty() {
                        out.push(AgentEvent::Question {
                            question_id: format!("codex-async:{id}"),
                            tool_call_id: None,
                            questions,
                        });
                    }
                }
            }
            "reasoning" if completed => {
                if self.reasoning.contains_key(id) {
                    return;
                }
                self.reasoning.insert(id.to_owned(), false);
                let parts = |k: &str| -> Vec<String> {
                    item.get(k)
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .unwrap_or_default()
                };
                let summary = parts("summary");
                let text = if summary.is_empty() { parts("content") } else { summary }.join("\n\n");
                if !text.is_empty() {
                    out.push(AgentEvent::ThinkingDelta { message_id: id.to_owned(), text });
                }
            }
            "commandExecution" => {
                let command = text("command").unwrap_or_default();
                // Use Codex's parsed action instead of guessing from shell syntax.
                // Compound and unclassified commands retain the full command.
                let action = item
                    .get("commandActions")
                    .and_then(Value::as_array)
                    .filter(|items| items.len() == 1)
                    .and_then(|items| items.first());
                let parsed = action.and_then(|a| match a.get("type")?.as_str()? {
                    "read" => Some((ToolKind::Read, a.get("path")?.as_str()?.to_owned())),
                    "search" => Some((
                        ToolKind::Search,
                        format!("Search for {}", a.get("query")?.as_str()?),
                    )),
                    _ => None,
                });
                let (kind, label) =
                    parsed.unwrap_or_else(|| (ToolKind::Bash, map::command_label(command)));
                let info = tool(kind, label);
                self.start_tool(id, info, Some(command.to_owned()).filter(|c| !c.is_empty()), out);
                if !completed
                    && !self.nested
                    && status == Some("inProgress")
                    && !self.command_tasks.contains_key(id)
                {
                    let started = bhippi_protocol::now_ms();
                    self.command_tasks.insert(id.to_owned(), started);
                    out.push(AgentEvent::TaskStarted {
                        task_id: format!("cmd-{id}"),
                        kind: TaskKind::Command,
                        description: text("description")
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_owned)
                            .unwrap_or_else(|| {
                                if kind == ToolKind::Bash {
                                    map::command_label(command)
                                } else {
                                    self.tools[id].title.clone()
                                }
                            }),
                        subagent_type: None,
                        model: None,
                        started_at_ms: Some(started),
                        stoppable: false,
                    });
                }
                if completed {
                    let exit_ok =
                        item.get("exitCode").and_then(Value::as_i64).is_none_or(|c| c == 0);
                    let search_empty = item.get("exitCode").and_then(Value::as_i64) == Some(1)
                        && text("aggregatedOutput").is_some_and(|o| o.trim().is_empty())
                        && empty_search(&map::command_label(command));
                    let ok = (status == Some("completed") && exit_ok)
                        || (matches!(status, Some("completed" | "failed")) && search_empty);
                    let output = if search_empty {
                        Some("No matches.".into())
                    } else {
                        text("aggregatedOutput").map(str::to_owned)
                    };
                    self.end_tool(id, ok, output, out);
                    self.end_command_task(
                        id,
                        if ok { TaskStatus::Completed } else { TaskStatus::Failed },
                        out,
                    );
                }
            }
            "fileChange" => {
                let changes =
                    item.get("changes").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut info = tool(ToolKind::Edit, map::file_change_title(&changes));
                info.changes = changes.clone();
                let paths: Vec<&str> =
                    changes.iter().filter_map(|c| c.get("path").and_then(Value::as_str)).collect();
                let input = (!paths.is_empty()).then(|| paths.join("\n"));
                self.start_tool(id, info, input, out);
                if let Some(known) = self.tools.get_mut(id)
                    && !changes.is_empty()
                {
                    known.changes = changes.clone();
                }
                if completed {
                    let ok = status == Some("completed");
                    let changes = self.tools.get(id).map(|t| t.changes.clone()).unwrap_or_default();
                    self.end_tool(id, ok, map::file_change_diff(&changes), out);
                    if ok {
                        for (path, change) in changes.iter().flat_map(map::file_changes) {
                            out.push(AgentEvent::FileChanged { path, change });
                        }
                    }
                }
            }
            "mcpToolCall" => {
                let server = text("server").unwrap_or("mcp");
                let name = text("tool").unwrap_or("tool");
                let info = tool(ToolKind::Mcp, format!("{server}: {name}"));
                // Keep keystrokes out of the persisted activity transcript.
                let input = match name {
                    "computer_type" | "computer_key" => None,
                    _ => map::compact_json(item.get("arguments")),
                };
                self.start_tool(id, info, input, out);
                if completed {
                    let error = item
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .or_else(|| text("error"));
                    let failed = item.get("error").is_some_and(|e| !e.is_null())
                        || item.pointer("/result/isError").and_then(Value::as_bool) == Some(true);
                    let ok = status == Some("completed") && !failed;
                    let output = error
                        .map(str::to_owned)
                        .or_else(|| item.get("result").and_then(map::mcp_result_text));
                    self.end_tool(id, ok, output, out);
                }
            }
            "dynamicToolCall" => {
                let info = tool(ToolKind::Other, text("tool").unwrap_or("Tool").to_owned());
                self.start_tool(id, info, map::compact_json(item.get("arguments")), out);
                if completed {
                    let ok = item.get("success").and_then(Value::as_bool) != Some(false)
                        && status != Some("failed");
                    self.end_tool(id, ok, None, out);
                }
            }
            "webSearch" => {
                self.start_tool(id, tool(ToolKind::Web, map::web_search_title(item)), None, out);
                if completed {
                    self.end_tool(id, true, None, out);
                }
            }
            "imageGeneration" => {
                self.start_tool(id, tool(ToolKind::Other, "Generate image".into()), None, out);
                if completed {
                    let ok = item["failure"].is_null()
                        && !matches!(
                            status,
                            Some("failed" | "cancelled" | "canceled" | "interrupted")
                        );
                    let output = if ok {
                        text("savedPath").filter(|p| !p.is_empty()).map(|p| format!("[image: {p}]"))
                    } else if item.pointer("/failure/type").and_then(Value::as_str)
                        == Some("usageLimitExceeded")
                    {
                        Some("Image generation limit reached.".into())
                    } else {
                        Some(
                            item.pointer("/failure/message")
                                .and_then(Value::as_str)
                                .unwrap_or_else(|| status.unwrap_or("Provider returned no details"))
                                .to_owned(),
                        )
                    };
                    self.end_tool(id, ok, output, out);
                }
            }
            "imageView" => {
                let title = format!("View {}", text("path").unwrap_or("image"));
                self.start_tool(id, tool(ToolKind::Read, title), None, out);
                if completed {
                    self.end_tool(id, true, None, out);
                }
            }
            "collabAgentToolCall" => self.on_collab(item, out),
            "subAgentActivity" => {
                let Some(thread) = text("agentThreadId") else { return };
                match text("kind") {
                    Some("started") => {
                        let path = text("agentPath").unwrap_or_default();
                        let name = path.rsplit(['/', '\\']).next().unwrap_or(path).trim();
                        let description =
                            if name.is_empty() { "Subagent".to_owned() } else { name.to_owned() };
                        let model = text("model").map(str::to_owned);
                        self.start_subagent(thread, description, model, out);
                    }
                    Some("completed") => self.end_subagent(thread, TaskStatus::Completed, out),
                    Some("interrupted") => self.end_subagent(thread, TaskStatus::Stopped, out),
                    _ => {}
                }
            }
            // Codex summarised the conversation to free context: the
            // transcript marks it, as it does for Claude Code's compaction.
            "contextCompaction" if completed && !self.nested => {
                out.push(AgentEvent::Compacted { trigger: Some("auto".into()) });
            }
            // userMessage echoes, plans, hooks, review markers, ...
            _ => {}
        }
    }

    /// A collab tool call: `spawnAgent` starts sub-agents; any call's
    /// `agentsStates` may say some have finished.
    fn on_collab(&mut self, item: &Value, out: &mut Vec<AgentEvent>) {
        let text = |k: &str| item.get(k).and_then(Value::as_str);
        if text("tool") == Some("spawnAgent") {
            let description = text("prompt")
                .map(map::one_line)
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| "Subagent".to_owned());
            let model = text("model").map(str::to_owned);
            let receivers = item.get("receiverThreadIds").and_then(Value::as_array);
            for thread in receivers.into_iter().flatten().filter_map(Value::as_str) {
                self.start_subagent(thread, description.clone(), model.clone(), out);
            }
        }
        let Some(states) = item.get("agentsStates").and_then(Value::as_object) else { return };
        for (thread, state) in states {
            let status = match state.get("status").and_then(Value::as_str) {
                Some("completed" | "shutdown") => TaskStatus::Completed,
                Some("errored" | "notFound") => TaskStatus::Failed,
                Some("interrupted") => TaskStatus::Stopped,
                _ => continue,
            };
            if let Some(message) = state.get("message").and_then(Value::as_str)
                && let Some(sub) = self.subagents.get_mut(thread)
                && !message.trim().is_empty()
            {
                sub.last_message = Some(message.to_owned());
            }
            self.end_subagent(thread, status, out);
        }
    }

    /// Shows a sub-agent's thread as a running background task (once).
    fn start_subagent(
        &mut self,
        thread: &str,
        description: String,
        model: Option<String>,
        out: &mut Vec<AgentEvent>,
    ) {
        if self.subagents.get(thread).is_some_and(|s| !s.ended) {
            return;
        }
        let sub = self.subagents.entry(thread.to_owned()).or_insert_with(|| {
            let mut tr = Translator { nested: true, ..Translator::default() };
            tr.set_thread(thread);
            SubAgent {
                task_id: String::new(),
                tr: Box::new(tr),
                started_ms: 0,
                ended: true,
                runs: 0,
                description: description.clone(),
                model: model.clone(),
                last_message: None,
            }
        });
        if description != "Subagent" || sub.description.is_empty() {
            sub.description = description;
        }
        if model.is_some() {
            sub.model = model;
        }
        sub.runs += 1;
        sub.task_id = if sub.runs == 1 {
            format!("codex-thread-{thread}")
        } else {
            format!("codex-thread-{thread}-{}", sub.runs)
        };
        sub.ended = false;
        sub.started_ms = bhippi_protocol::now_ms();
        sub.last_message = None;
        out.push(AgentEvent::TaskStarted {
            task_id: sub.task_id.clone(),
            kind: TaskKind::Agent,
            description: sub.description.clone(),
            subagent_type: None,
            model: sub.model.clone(),
            started_at_ms: Some(sub.started_ms),
            stoppable: false,
        });
    }

    /// Ends a sub-agent's running task.
    fn end_subagent(&mut self, thread: &str, status: TaskStatus, out: &mut Vec<AgentEvent>) {
        let Some(sub) = self.subagents.get_mut(thread).filter(|s| !s.ended) else { return };
        let mut inner = Vec::new();
        sub.tr.flush(&mut inner);
        let at = bhippi_protocol::now_ms();
        for event in inner {
            out.push(AgentEvent::TaskEvent {
                task_id: sub.task_id.clone(),
                event: Box::new(event),
                at_ms: Some(at),
            });
        }
        sub.ended = true;
        out.push(AgentEvent::TaskEnded {
            task_id: sub.task_id.clone(),
            status,
            duration_ms: u64::try_from(at - sub.started_ms).ok(),
            summary: sub.last_message.clone(),
        });
    }

    /// A notification from another thread: a sub-agent's work, shown under
    /// its task. A thread not announced yet is shown as soon as it speaks.
    fn on_subagent(
        &mut self,
        thread: &str,
        method: &str,
        params: &Value,
        out: &mut Vec<AgentEvent>,
    ) {
        let running = self.subagents.get(thread).is_some_and(|s| !s.ended);
        if !running {
            // A finished sub-agent's late notifications are dropped; a new
            // turn (or a first sign of life) starts a task.
            let known = self.subagents.contains_key(thread);
            if known && method != "turn/started" {
                return;
            }
            if !method.starts_with("item/") && method != "turn/started" {
                return;
            }
            self.start_subagent(thread, "Subagent".to_owned(), None, out);
        }
        let Some(sub) = self.subagents.get_mut(thread) else { return };
        let mut inner = Vec::new();
        let end = sub.tr.handle(method, params, &mut inner);
        let at = bhippi_protocol::now_ms();
        for event in inner {
            if let AgentEvent::MessageDone { text, .. } = &event {
                sub.last_message = Some(text.clone());
            }
            out.push(AgentEvent::TaskEvent {
                task_id: sub.task_id.clone(),
                event: Box::new(event),
                at_ms: Some(at),
            });
        }
        if let Some(end) = end {
            let status = if end.error.is_some() {
                TaskStatus::Failed
            } else if end.interrupted {
                TaskStatus::Stopped
            } else {
                TaskStatus::Completed
            };
            self.end_subagent(thread, status, out);
        }
    }

    /// Sub-agents whose task is still running (for an interrupted or ended
    /// parent turn): ended as stopped.
    pub(crate) fn stop_subagents(&mut self, out: &mut Vec<AgentEvent>) {
        let running: Vec<String> =
            self.subagents.iter().filter(|(_, s)| !s.ended).map(|(t, _)| t.clone()).collect();
        for thread in running {
            self.end_subagent(&thread, TaskStatus::Stopped, out);
        }
    }

    fn on_usage(&mut self, usage: &Value) {
        let (Some(total), Some(last)) =
            (Tokens::from(usage.get("total")), Tokens::from(usage.get("last")))
        else {
            return;
        };
        let window = usage.get("modelContextWindow").and_then(Value::as_u64);
        if self.turn_baseline.is_none() {
            // Before the first reading of a resumed thread the earlier total is
            // unknown: this reading's `last` is the first call of the turn.
            self.turn_baseline = Some(self.known_total.unwrap_or_else(|| total.minus(last)));
        }
        self.known_total = Some(total);
        self.turn_usage = Some((total, last, window));
    }

    fn merge_limits(&mut self, snapshot: &Value) {
        let id = snapshot.get("limitId").and_then(Value::as_str).unwrap_or("codex").to_owned();
        self.limits.entry(id).or_default().merge(snapshot);
    }

    /// Takes an `account/rateLimits/read` answer (`{rateLimits,
    /// rateLimitsByLimitId}`); returns the account's limits to report.
    pub(crate) fn record_rate_limits(&mut self, response: &Value) -> Option<AgentEvent> {
        if let Some(by_id) = response.get("rateLimitsByLimitId").and_then(Value::as_object) {
            for snapshot in by_id.values() {
                self.merge_limits(snapshot);
            }
        } else if let Some(snapshot) = response.get("rateLimits") {
            self.merge_limits(snapshot);
        }
        self.usage_limits()
    }

    /// Every bucket's windows (the main `codex` bucket first), and the plan.
    /// `None` until a reading has windows.
    pub(crate) fn usage_limits(&self) -> Option<AgentEvent> {
        let mut ids: Vec<&String> = self.limits.keys().collect();
        ids.sort_by_key(|id| (id.as_str() != map::MAIN_LIMIT, id.as_str()));
        let windows: Vec<_> =
            ids.iter().flat_map(|id| self.limits[id.as_str()].limit_windows(id)).collect();
        if windows.is_empty() {
            return None;
        }
        let plan = self
            .limits
            .get(map::MAIN_LIMIT)
            .and_then(RateLimits::plan_name)
            .or_else(|| ids.iter().find_map(|id| self.limits[id.as_str()].plan_name()));
        Some(AgentEvent::UsageLimits { plan, windows })
    }

    fn rate_limits(&self) -> RateLimits {
        // The bucket that is full and resets last decides.
        self.limits
            .values()
            .filter(|l| l.resets_at().is_some())
            .max_by_key(|l| l.resets_at())
            .or_else(|| self.limits.get("codex"))
            .cloned()
            .unwrap_or_default()
    }

    /// The turn's usage: the growth of the thread total over the turn.
    /// `input_tokens` excludes cached input (OpenAI counts it inside
    /// `inputTokens`; inferred so totals compare with other agents).
    fn usage_event(&mut self) -> Option<AgentEvent> {
        let (total, last, window) = self.turn_usage.take()?;
        let turn = total.minus(self.turn_baseline.take().unwrap_or_default());
        Some(AgentEvent::Usage {
            input_tokens: Some(turn.input.saturating_sub(turn.cached)),
            output_tokens: Some(turn.output),
            cache_tokens: Some(turn.cached + turn.cache_write),
            cost_usd: None,
            context_used: Some(last.total).filter(|t| *t > 0),
            context_limit: window.filter(|w| *w > 0),
        })
    }

    fn on_turn_completed(&mut self, turn: &Value, out: &mut Vec<AgentEvent>) -> TurnEnd {
        self.flush(out);
        if let Some(usage) = self.usage_event() {
            out.push(usage);
        }
        let status = turn.get("status").and_then(Value::as_str).unwrap_or("completed");
        let error = turn.get("error").filter(|e| e.is_object()).cloned().or(self.turn_error.take());
        self.turn_error = None;
        let failed = status == "failed";
        let message = failed.then(|| {
            error
                .as_ref()
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("the turn failed")
                .to_owned()
        });
        let exhausted = if failed {
            let info = error.as_ref().and_then(|e| e.get("codexErrorInfo"));
            map::exhausted(info, &self.rate_limits())
        } else {
            None
        };
        TurnEnd {
            turn_id: turn.get("id").and_then(Value::as_str).map(str::to_owned),
            interrupted: status == "interrupted",
            error: message,
            exhausted,
        }
    }

    /// Ends the turn's open pieces: streamed text without its completed item
    /// gets `MessageDone`, open tool calls end as failed.
    pub(crate) fn flush(&mut self, out: &mut Vec<AgentEvent>) {
        for (id, message) in std::mem::take(&mut self.messages) {
            if !message.done && !message.text.is_empty() {
                out.push(AgentEvent::MessageDone {
                    message_id: message.display_id(&id),
                    text: message.text,
                });
            }
        }
        for tool_call_id in std::mem::take(&mut self.open_tools) {
            out.push(AgentEvent::ToolEnd { tool_call_id, ok: false, output: None });
        }
        let running: Vec<String> = self.command_tasks.keys().cloned().collect();
        for id in running {
            self.end_command_task(&id, TaskStatus::Stopped, out);
        }
        self.tools.clear();
        self.reasoning.clear();
    }
}

fn empty_search(script: &str) -> bool {
    matches!(script.split_whitespace().next(), Some("rg" | "rg.exe" | "grep"))
        && !script.contains([';', '|', '&', '\n', '>', '<', '\r'])
}

#[test]
fn only_standalone_searches_can_be_empty() {
    assert!(empty_search("rg pattern src"));
    assert!(!empty_search("rg pattern src; cargo test"));
    assert!(!empty_search("cargo test"));
}

/// Codex sessions without a native plan tool can still drive the pinned list.
fn commentary_plan(text: &str) -> Option<Vec<bhippi_protocol::PlanItem>> {
    use bhippi_protocol::{PlanItem, PlanItemStatus::*};
    // Codex often writes a short intro first, and sometimes puts the steps on
    // the `Plan:` line itself: "Plan: [>] A [ ] B". Take the last `Plan:` line
    // and every following line that starts with a step mark.
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let at = lines.iter().rposition(|l| l.starts_with("Plan:"))?;
    let mut body = lines[at]["Plan:".len()..].trim().to_owned();
    for line in &lines[at + 1..] {
        let line = line.trim_start_matches("- ").trim_start_matches("* ");
        if line.is_empty() {
            continue;
        }
        if !(line.starts_with('[') && line.get(2..3) == Some("]")) {
            break;
        }
        body.push('\n');
        body.push_str(line);
    }
    let marks = ["[ ]", "[x]", "[X]", "[>]"];
    let mut rest = body.trim_start_matches("- ").trim_start();
    let mut active = false;
    let mut items = Vec::new();
    while !rest.is_empty() {
        let mark = marks.iter().find(|m| rest.starts_with(**m))?;
        rest = &rest[mark.len()..];
        let next = marks.iter().filter_map(|m| rest.find(m)).min().unwrap_or(rest.len());
        let step = rest[..next].trim().trim_end_matches(['-', '*']).trim();
        rest = rest[next..].trim_start();
        let status = match *mark {
            "[ ]" => Pending,
            "[x]" | "[X]" => Completed,
            _ if !active => {
                active = true;
                InProgress
            }
            _ => return None,
        };
        if step.is_empty() {
            return None;
        }
        items.push(PlanItem { content: step.into(), status, active_form: None });
    }
    (!items.is_empty()).then_some(items)
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{FileChange, PlanItem, PlanItemStatus};

    use super::*;

    fn feed(t: &mut Translator, lines: &str) -> (Vec<AgentEvent>, Option<TurnEnd>) {
        let mut out = Vec::new();
        let mut end = None;
        for line in lines.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
            let Some(method) = value.get("method").and_then(Value::as_str) else { continue };
            let params = value.get("params").cloned().unwrap_or(Value::Null);
            if let Some(e) = t.handle(method, &params, &mut out) {
                end = Some(e);
            }
        }
        (out, end)
    }

    fn translator() -> Translator {
        let mut t = Translator::default();
        t.set_thread("th");
        t
    }

    /// Schema-derived (codex-cli 0.172.0 `ServerNotification`): a turn with
    /// reasoning, a streamed reply, a command with output, a plan and usage.
    const STREAMED_TURN: &str = include_str!("../../tests/fixtures/codex/streamed_turn.jsonl");
    /// Schema-derived: a usage-limit failure with a full primary window.
    const USAGE_LIMIT: &str = include_str!("../../tests/fixtures/codex/usage_limit.jsonl");

    #[test]
    fn native_image_job_exposes_path_without_inline_data() {
        let mut t = translator();
        let mut out = vec![];
        let item = serde_json::json!({"type":"imageGeneration","id":"i","status":"completed","savedPath":"C:/example.png","result":"private bytes"});
        t.on_item(&item, false, &mut out);
        t.on_item(&item, true, &mut out);
        assert!(
            matches!(&out[..],[AgentEvent::ToolStart{title,..},AgentEvent::ToolEnd{ok:true,output:Some(path),..}] if title=="Generate image" && path=="[image: C:/example.png]")
        );
    }

    #[test]
    fn codex_checklist_fallback() {
        let mut t = translator();
        let mut out = Vec::new();
        for status in [">", "x"] {
            let item = serde_json::json!({"type":"agentMessage","phase":"commentary","id":status,"text":format!("Plan:\n[{status}] Review")});
            t.on_item(&item, true, &mut out);
        }
        let states: Vec<_> = out
            .iter()
            .filter_map(|e| match e {
                AgentEvent::PlanUpdate { items } => Some(&items[0].status),
                _ => None,
            })
            .collect();
        use bhippi_protocol::PlanItemStatus::*;
        assert_eq!(states, vec![&InProgress, &Completed]);
        assert!(commentary_plan("Plan:\n[>] A\n[>] B").is_none());
        // An intro paragraph first, and steps run together on the Plan: line.
        let items = commentary_plan(
            "I'll continue the batch.\n\nPlan: [>] Inspect repo [ ] Finish the batch [ ] Verify",
        )
        .unwrap();
        let steps: Vec<_> = items.iter().map(|i| (i.content.as_str(), &i.status)).collect();
        assert_eq!(
            steps,
            vec![
                ("Inspect repo", &InProgress),
                ("Finish the batch", &Pending),
                ("Verify", &Pending)
            ]
        );
        let items = commentary_plan("Intro.\nPlan:\n- [x] A\n- [>] B\n\nDone soon.").unwrap();
        assert_eq!(items.len(), 2);
        assert!(commentary_plan("No plan here [ ] x").is_none());
    }

    #[test]
    fn streamed_turn_maps_items_deltas_plan_and_usage() {
        let mut t = translator();
        let (events, end) = feed(&mut t, STREAMED_TURN);
        assert_eq!(
            end,
            Some(TurnEnd {
                turn_id: Some("turn-1".into()),
                interrupted: false,
                error: None,
                exhausted: None
            })
        );
        let thinking: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ThinkingDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(thinking, ["Checking ", "the files."], "raw text after a summary is dropped");

        assert!(events.contains(&AgentEvent::ToolStart {
            tool_call_id: "call_1".into(),
            kind: ToolKind::Bash,
            title: "dir /b".into(),
            input: Some("dir /b".into()),
        }));
        let updates: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ToolUpdate { output, .. } => Some(output.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(updates, ["a.txt\r\n", "a.txt\r\nb.txt\r\n"], "whole output so far");
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "call_1".into(),
            ok: true,
            output: Some("a.txt\r\nb.txt\r\n".into()),
        }));
        assert!(events.contains(&AgentEvent::PlanUpdate {
            items: vec![
                PlanItem {
                    content: "List files".into(),
                    status: PlanItemStatus::Completed,
                    active_form: None
                },
                PlanItem {
                    content: "Answer".into(),
                    status: PlanItemStatus::InProgress,
                    active_form: None
                },
            ]
        }));
        let deltas: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::MessageDelta { message_id, text } => {
                    Some((message_id.as_str(), text.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(deltas, [("msg_1", "Two "), ("msg_1", "files.")]);
        assert!(events.contains(&AgentEvent::MessageDone {
            message_id: "msg_1".into(),
            text: "Two files.".into()
        }));
        // Two usage readings in one turn are reported once, as the turn's growth.
        let usage: Vec<_> =
            events.iter().filter(|e| matches!(e, AgentEvent::Usage { .. })).collect();
        assert_eq!(
            usage,
            [&AgentEvent::Usage {
                input_tokens: Some(1500),
                output_tokens: Some(80),
                cache_tokens: Some(1000),
                cost_usd: None,
                context_used: Some(1330),
                context_limit: Some(272_000),
            }]
        );
        assert_eq!(events.last().map(AgentEvent::type_name), Some("usage"));

        // A second turn counts only its own growth.
        let (events, _) = feed(
            &mut t,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"th","turnId":"turn-2","tokenUsage":{"total":{"totalTokens":3580,"inputTokens":3400,"cachedInputTokens":1000,"cacheWriteInputTokens":0,"outputTokens":180,"reasoningOutputTokens":0},"last":{"totalTokens":1000,"inputTokens":900,"cachedInputTokens":0,"cacheWriteInputTokens":0,"outputTokens":100,"reasoningOutputTokens":0},"modelContextWindow":null}}}
{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"turn-2","items":[],"status":"completed","error":null}}}"#,
        );
        assert_eq!(
            events,
            [AgentEvent::Usage {
                input_tokens: Some(900),
                output_tokens: Some(100),
                cache_tokens: Some(0),
                cost_usd: None,
                context_used: Some(1000),
                context_limit: None,
            }]
        );
    }

    #[test]
    fn usage_limit_turn_reports_exhaustion_with_reset() {
        let mut t = translator();
        let (events, end) = feed(&mut t, USAGE_LIMIT);
        let end = end.unwrap_or(TurnEnd {
            turn_id: None,
            interrupted: false,
            error: None,
            exhausted: None,
        });
        assert!(end.error.is_some_and(|e| e.contains("usage limit")));
        assert_eq!(end.exhausted, Some((ExhaustedReason::UsageLimit, Some(1_767_225_600))));
        // The rate-limit update is reported as the account's limits.
        let [AgentEvent::UsageLimits { plan, windows }] = events.as_slice() else {
            panic!("{events:?}")
        };
        assert_eq!(plan.as_deref(), Some("Plus"));
        let got: Vec<_> = windows.iter().map(|w| (w.label.as_str(), w.used_pct)).collect();
        assert_eq!(got, [("5-hour limit", 100.0), ("Weekly limit", 61.0)]);
    }

    /// Schema-derived (codex-cli 0.172.0 `GetAccountRateLimitsResponse`;
    /// the CLI here was signed out, so no live reading).
    const RATE_LIMITS_READ: &str = include_str!("../../tests/fixtures/codex/rate_limits_read.json");

    #[test]
    fn rate_limits_read_reports_every_bucket_and_the_plan() {
        let mut t = translator();
        let response: Value = serde_json::from_str(RATE_LIMITS_READ).unwrap();
        let Some(AgentEvent::UsageLimits { plan, windows }) = t.record_rate_limits(&response)
        else {
            panic!()
        };
        assert_eq!(plan.as_deref(), Some("Plus"));
        let got: Vec<_> = windows
            .iter()
            .map(|w| (w.kind.as_str(), w.label.as_str(), w.used_pct, w.resets_at))
            .collect();
        assert_eq!(
            got,
            [
                ("codex:primary", "5-hour limit", 3.0, Some(1_795_805_400)),
                ("codex:secondary", "Weekly limit", 79.0, Some(1_795_863_600)),
                (
                    "codex_bengalfox:primary",
                    "5-hour limit · GPT-5.3-Codex-Spark",
                    0.0,
                    Some(1_795_805_400)
                ),
                (
                    "codex_bengalfox:secondary",
                    "Weekly limit · GPT-5.3-Codex-Spark",
                    12.0,
                    Some(1_795_863_600)
                ),
            ]
        );

        // A sparse update keeps the plan, the null window and the other bucket.
        let mut out = Vec::new();
        t.handle(
            "account/rateLimits/updated",
            &serde_json::json!({ "rateLimits": { "limitId": "codex", "planType": null,
                "primary": { "usedPercent": 9, "windowDurationMins": 300, "resetsAt": 1_795_805_400 },
                "secondary": null } }),
            &mut out,
        );
        let [AgentEvent::UsageLimits { plan, windows }] = out.as_slice() else { panic!("{out:?}") };
        assert_eq!(plan.as_deref(), Some("Plus"));
        assert_eq!(windows.len(), 4);
        assert_eq!((windows[0].used_pct, windows[1].used_pct), (9.0, 79.0));
    }

    /// Schema-derived (codex-cli 0.172.0): `spawnAgent` starts a sub-agent
    /// in its own thread, which streams a reply and runs a command, then its
    /// turn completes; a second one announced by `subAgentActivity` is ended
    /// by the parent's `agentsStates`.
    #[test]
    fn sub_agent_threads_become_background_tasks() {
        let mut t = translator();
        let (events, end) = feed(
            &mut t,
            r#"{"method":"item/started","params":{"threadId":"th","turnId":"t","item":{"type":"collabAgentToolCall","id":"c1","tool":"spawnAgent","senderThreadId":"th","receiverThreadIds":["sub1"],"prompt":"Find the failing test\nand fix it","model":"gpt-5-mini","status":"inProgress","agentsStates":{}}}}
{"method":"turn/started","params":{"threadId":"sub1","turn":{"id":"st","items":[],"status":"inProgress","error":null}}}
{"method":"item/agentMessage/delta","params":{"threadId":"sub1","turnId":"st","itemId":"m1","delta":"Looking"}}
{"method":"item/started","params":{"threadId":"sub1","turnId":"st","item":{"type":"commandExecution","id":"cmd","command":"cargo test","status":"inProgress"}}}
{"method":"item/completed","params":{"threadId":"sub1","turnId":"st","item":{"type":"commandExecution","id":"cmd","command":"cargo test","status":"completed","exitCode":0,"aggregatedOutput":"ok"}}}
{"method":"item/completed","params":{"threadId":"sub1","turnId":"st","item":{"type":"agentMessage","id":"m1","text":"Fixed it."}}}
{"method":"turn/completed","params":{"threadId":"sub1","turn":{"id":"st","items":[],"status":"completed","error":null}}}
{"method":"item/completed","params":{"threadId":"sub1","turnId":"st","item":{"type":"agentMessage","id":"late","text":"late"}}}
{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"subAgentActivity","id":"a1","kind":"started","agentPath":"agents/reviewer","agentThreadId":"sub2","model":null}}}
{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"collabAgentToolCall","id":"c2","tool":"wait","senderThreadId":"th","receiverThreadIds":["sub2"],"status":"completed","agentsStates":{"sub2":{"status":"errored","message":"crashed"}}}}}"#,
        );
        assert_eq!(end, None, "a sub-agent's turn does not end ours {events:#?}");
        let started: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskStarted { task_id, kind, description, model, .. } => {
                    Some((task_id.as_str(), *kind, description.as_str(), model.as_deref()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            started,
            [
                (
                    "codex-thread-sub1",
                    TaskKind::Agent,
                    "Find the failing test…",
                    Some("gpt-5-mini")
                ),
                ("codex-thread-sub2", TaskKind::Agent, "reviewer", None),
            ],
            "{events:#?}"
        );
        let inner: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskEvent { task_id, event, .. } if task_id == "codex-thread-sub1" => {
                    Some(event.type_name())
                }
                _ => None,
            })
            .collect();
        assert_eq!(inner, ["message-delta", "tool-start", "tool-end", "message-done"]);
        let ended: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TaskEnded { task_id, status, summary, .. } => {
                    Some((task_id.as_str(), *status, summary.as_deref()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            ended,
            [
                ("codex-thread-sub1", TaskStatus::Completed, Some("Fixed it.")),
                ("codex-thread-sub2", TaskStatus::Failed, Some("crashed")),
            ]
        );
        // Nothing from a sub-agent leaks into our own transcript.
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })));
    }

    #[test]
    fn an_unannounced_sub_agent_shows_when_it_speaks_and_stops_with_us() {
        let mut t = translator();
        let (events, _) = feed(
            &mut t,
            r#"{"method":"item/completed","params":{"threadId":"other-thread","turnId":"t","item":{"type":"agentMessage","id":"sub","text":"subagent says hi"}}}"#,
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::TaskStarted { description, .. }, AgentEvent::TaskEvent { .. }]
                if description == "Subagent"
        ));
        let mut out = Vec::new();
        t.stop_subagents(&mut out);
        assert!(matches!(
            out.as_slice(),
            [AgentEvent::TaskEnded { status: TaskStatus::Stopped, .. }]
        ));
    }

    #[test]
    fn no_windows_no_limits() {
        let mut t = translator();
        let response = serde_json::json!({ "rateLimits": { "limitId": "codex" } });
        assert_eq!(t.record_rate_limits(&response), None);
    }

    #[test]
    fn rate_limits_read_response_supplies_the_reset() {
        let mut t = translator();
        t.record_rate_limits(&serde_json::json!({
            "rateLimits": { "limitId": "codex", "primary": { "usedPercent": 10, "resetsAt": 1 } },
            "rateLimitsByLimitId": {
                "codex": { "limitId": "codex", "primary": { "usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1_767_225_600 } }
            }
        }));
        let (_, end) = feed(
            &mut t,
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"t","items":[],"status":"failed","error":{"message":"You've hit your usage limit.","codexErrorInfo":"usageLimitExceeded","additionalDetails":null}}}}"#,
        );
        assert_eq!(
            end.and_then(|e| e.exhausted),
            Some((ExhaustedReason::UsageLimit, Some(1_767_225_600)))
        );
    }

    #[test]
    fn unauthorized_and_retried_errors() {
        let mut t = translator();
        let (_, end) = feed(
            &mut t,
            r#"{"method":"error","params":{"threadId":"th","turnId":"t","willRetry":true,"error":{"message":"Reconnecting... 1/5","codexErrorInfo":{"responseStreamDisconnected":{"httpStatusCode":null}},"additionalDetails":null}}}
{"method":"error","params":{"threadId":"th","turnId":"t","willRetry":false,"error":{"message":"401 Unauthorized","codexErrorInfo":"unauthorized","additionalDetails":null}}}
{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"t","items":[],"status":"failed","error":null}}}"#,
        );
        assert_eq!(
            end,
            Some(TurnEnd {
                turn_id: Some("t".into()),
                interrupted: false,
                error: Some("401 Unauthorized".into()),
                exhausted: Some((ExhaustedReason::AuthExpired, None)),
            })
        );
        let (_, end) = feed(
            &mut t,
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"u","items":[],"status":"interrupted","error":null}}}"#,
        );
        assert_eq!(end.map(|e| (e.interrupted, e.error)), Some((true, None)));
    }

    #[test]
    fn async_questions_open_a_single_card_even_without_message_text() {
        let mut t = translator();
        let line = r#"{"method":"item/completed","params":{"threadId":"th","item":{"type":"agentMessage","id":"a","text":"","questions":[{"title":"Publish?","options":["Yes","No"]},{"title":"Which branch?"}]}}}"#;
        let (events, _) = feed(&mut t, line);
        let [AgentEvent::Question { questions, question_id, .. }] = events.as_slice() else {
            panic!("{events:?}")
        };
        assert_eq!(question_id, "codex-async:a");
        assert_eq!(questions[0].options[1].label, "No");
        assert!(questions[1].options.is_empty() && questions[1].allow_other);
        assert!(feed(&mut t, line).0.is_empty());
    }

    #[test]
    fn codex_progress_and_reads_use_compact_rows() {
        let (events, _) = feed(
            &mut translator(),
            r#"{"method":"item/started","params":{"threadId":"th","item":{"type":"agentMessage","id":"a","phase":"commentary"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"th","itemId":"a","delta":"Checking"}}
{"method":"item/completed","params":{"threadId":"th","item":{"type":"agentMessage","id":"a","text":"Checking"}}}
{"method":"item/started","params":{"threadId":"th","item":{"type":"commandExecution","id":"b","command":"cat x","commandActions":[{"type":"read","path":"x"}]}}}
{"method":"item/completed","params":{"threadId":"th","item":{"type":"agentMessage","id":"c","phase":"final_answer","text":"Done"}}}"#,
        );
        assert!(
            matches!(&events[0], AgentEvent::MessageDelta { message_id, .. } if message_id == "codex-progress:a")
        );
        assert!(
            matches!(&events[1], AgentEvent::MessageDone { message_id, .. } if message_id == "codex-progress:a")
        );
        assert!(matches!(&events[2], AgentEvent::ToolStart { kind: ToolKind::Read, .. }));
        assert!(
            matches!(&events[3], AgentEvent::MessageDone { message_id, .. } if message_id == "c")
        );
    }

    #[test]
    fn computer_input_stays_private_and_tool_errors_are_visible() {
        let (events, _) = feed(
            &mut translator(),
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"mcpToolCall","id":"m","server":"bhippi","tool":"computer_type","arguments":{"text":"private sample"},"status":"completed","result":{"isError":true,"content":[{"type":"text","text":"Access denied"}]}}}}"#,
        );
        assert!(matches!(events.first(), Some(AgentEvent::ToolStart { input: None, .. })));
        assert!(
            matches!(events.last(), Some(AgentEvent::ToolEnd { ok: false, output: Some(message), .. }) if message == "Access denied")
        );
    }

    #[test]
    fn file_changes_mcp_and_web_items() {
        let mut t = translator();
        let (events, _) = feed(
            &mut t,
            r#"{"method":"item/started","params":{"threadId":"th","turnId":"t","item":{"type":"fileChange","id":"fc","changes":[{"path":"C:\\p\\hello.txt","kind":{"type":"add"},"diff":"+hi\n"}],"status":"inProgress"}}}
{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"fileChange","id":"fc","changes":[{"path":"C:\\p\\hello.txt","kind":{"type":"add"},"diff":"+hi\n"}],"status":"completed"}}}
{"method":"item/started","params":{"threadId":"th","turnId":"t","item":{"type":"mcpToolCall","id":"m","server":"bhippi","tool":"open","status":"inProgress","arguments":{"path":"x"},"result":null,"error":null}}}
{"method":"item/mcpToolCall/progress","params":{"threadId":"th","turnId":"t","itemId":"m","message":"working"}}
{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"mcpToolCall","id":"m","server":"bhippi","tool":"open","status":"completed","arguments":{"path":"x"},"result":{"content":[{"type":"text","text":"opened"}],"structuredContent":null},"error":null}}}
{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"webSearch","id":"w","query":"rust","action":{"type":"search","query":"rust","queries":null},"results":null}}}"#,
        );
        assert_eq!(
            events,
            [
                AgentEvent::ToolStart {
                    tool_call_id: "fc".into(),
                    kind: ToolKind::Edit,
                    title: "Create C:\\p\\hello.txt".into(),
                    input: Some("C:\\p\\hello.txt".into()),
                },
                AgentEvent::ToolEnd {
                    tool_call_id: "fc".into(),
                    ok: true,
                    output: Some("C:\\p\\hello.txt\n+hi\n".into()),
                },
                AgentEvent::FileChanged {
                    path: "C:\\p\\hello.txt".into(),
                    change: FileChange::Created
                },
                AgentEvent::ToolStart {
                    tool_call_id: "m".into(),
                    kind: ToolKind::Mcp,
                    title: "bhippi: open".into(),
                    input: Some(r#"{"path":"x"}"#.into()),
                },
                AgentEvent::ToolUpdate { tool_call_id: "m".into(), output: "working".into() },
                AgentEvent::ToolEnd {
                    tool_call_id: "m".into(),
                    ok: true,
                    output: Some("opened".into())
                },
                AgentEvent::ToolStart {
                    tool_call_id: "w".into(),
                    kind: ToolKind::Web,
                    title: "Search the web for rust".into(),
                    input: None,
                },
                AgentEvent::ToolEnd { tool_call_id: "w".into(), ok: true, output: None },
            ]
        );
    }

    #[test]
    fn declined_items_and_flush() {
        let mut t = translator();
        let (mut events, _) = feed(
            &mut t,
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"commandExecution","id":"c","command":"rm -rf x","cwd":"C:\\p","processId":null,"source":"agent","status":"declined","commandActions":[],"aggregatedOutput":null,"exitCode":null,"durationMs":null}}}
{"method":"item/started","params":{"threadId":"th","turnId":"t","item":{"type":"commandExecution","id":"c2","command":"sleep 100","cwd":"C:\\p","processId":null,"source":"agent","status":"inProgress","commandActions":[],"aggregatedOutput":null,"exitCode":null,"durationMs":null}}}
{"method":"item/agentMessage/delta","params":{"threadId":"th","turnId":"t","itemId":"m","delta":"half"}}
{"method":"something/fromTheFuture","params":{"x":1}}"#,
        );
        t.flush(&mut events);
        assert_eq!(
            events[1],
            AgentEvent::ToolEnd { tool_call_id: "c".into(), ok: false, output: None }
        );
        assert!(
            events
                .contains(&AgentEvent::MessageDone { message_id: "m".into(), text: "half".into() })
        );
        assert_eq!(
            events[events.len() - 2],
            AgentEvent::ToolEnd { tool_call_id: "c2".into(), ok: false, output: None }
        );
        // The running command showed as a background task and is stopped.
        assert!(events.iter().any(|e| matches!(e,
            AgentEvent::TaskStarted { task_id, kind: TaskKind::Command, .. } if task_id == "cmd-c2")));
        assert!(matches!(events.last(),
            Some(AgentEvent::TaskEnded { task_id, status: TaskStatus::Stopped, .. }) if task_id == "cmd-c2"));
    }

    #[test]
    fn reasoning_without_deltas_comes_from_the_item() {
        let mut t = translator();
        let (events, _) = feed(
            &mut t,
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"t","item":{"type":"reasoning","id":"r","summary":["One","Two"],"content":[]}}}"#,
        );
        assert_eq!(
            events,
            [AgentEvent::ThinkingDelta { message_id: "r".into(), text: "One\n\nTwo".into() }]
        );
    }
}
