//! Pure translation helpers between Claude Code's stream-JSON / control
//! protocol and Bhippi types. No I/O here, so everything is unit-testable.
//!
//! Where a shape is not verified (from `claude --help`, the Agent SDK code
//! embedded in the 2.1.331 binary, or output captured from it), the comment
//! says "inferred".

use bhippi_protocol::{
    AgentEvent, ExhaustedReason, McpServerRef, ModelInfo, PermissionMode, PlanItem, PlanItemStatus,
    Question, QuestionAnswer, QuestionOption, ToolKind, UserInput,
};
use serde_json::{Map, Value, json};

/// Value for `--permission-mode` at launch and for the `set_permission_mode`
/// control request. Choices verified in 2.1.331's `--help`: acceptEdits, auto,
/// bypassPermissions, manual, dontAsk, plan.
pub(crate) fn permission_mode_name(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "manual",
        PermissionMode::Auto => "auto",
        PermissionMode::AutoEdit => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::FullAuto => "bypassPermissions",
    }
}

pub(crate) fn tool_kind(name: &str) -> ToolKind {
    match name {
        "Bash" | "PowerShell" => ToolKind::Bash,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => ToolKind::Edit,
        "Read" => ToolKind::Read,
        "Grep" | "Glob" => ToolKind::Search,
        "WebFetch" | "WebSearch" => ToolKind::Web,
        _ if name.starts_with("mcp__") => ToolKind::Mcp,
        _ => ToolKind::Other,
    }
}

/// A short human title for a tool call: the command, path, pattern, ...
pub(crate) fn tool_title(name: &str, input: &Value) -> String {
    let field =
        |key: &str| input.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let title = match name {
        "Bash" | "PowerShell" => {
            field("command").map(one_line).or_else(|| field("description").map(str::to_owned))
        }
        "Read" => field("file_path").map(|p| format!("Read {p}")),
        "Edit" | "MultiEdit" => field("file_path").map(|p| format!("Edit {p}")),
        "Write" => field("file_path").map(|p| format!("Write {p}")),
        "NotebookEdit" => field("notebook_path").map(|p| format!("Edit {p}")),
        "Grep" => field("pattern").map(|p| format!("Search for {p}")),
        "Glob" => field("pattern").map(|p| format!("Find {p}")),
        "WebFetch" => field("url").map(|u| format!("Fetch {u}")),
        "WebSearch" => field("query").map(|q| format!("Search the web for {q}")),
        "Task" | "Agent" => field("description").map(str::to_owned),
        "TodoWrite" => Some("Update the plan".to_owned()),
        "TaskCreate" => field("subject").map(|s| format!("Add task: {s}")),
        "TaskUpdate" => field("taskId").map(|id| format!("Update task {id}")),
        _ => name.strip_prefix("mcp__").and_then(|rest| {
            let (server, tool) = rest.split_once("__")?;
            Some(format!("{server}: {tool}"))
        }),
    };
    title.unwrap_or_else(|| name.to_owned())
}

/// What a shell call or a monitor would run, whole: what the user decides on.
/// A monitor can also listen at an address instead of running a command.
pub(crate) fn runs<'a>(name: &str, input: &'a Value) -> Option<&'a str> {
    let text = |at: &str| {
        input.pointer(at).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    };
    text("/command").or_else(|| text("/ws/url").filter(|_| name == "Monitor"))
}

/// First line, at most 200 characters.
fn one_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut out: String = line.chars().take(200).collect();
    if out.len() < line.len() || text.lines().nth(1).is_some() {
        out.push('…');
    }
    out
}

/// Compact JSON for tool input/output; `None` when absent.
pub(crate) fn compact_json(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// Text of a `tool_result` block's `content` (a string or content blocks).
pub(crate) fn tool_result_text(content: Option<&Value>) -> Option<String> {
    let text = match content? {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| match b.get("type").and_then(Value::as_str)? {
                "text" => b.get("text").and_then(Value::as_str).map(str::to_owned),
                "image" => Some(crate::tool_images::image_text(b)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn plan_status(status: Option<&str>) -> PlanItemStatus {
    match status {
        Some("in_progress") => PlanItemStatus::InProgress,
        Some("completed") => PlanItemStatus::Completed,
        _ => PlanItemStatus::Pending,
    }
}

/// `TodoWrite` input (`{todos:[{content,status,activeForm}]}`) → plan items.
pub(crate) fn todo_items(input: &Value) -> Option<Vec<PlanItem>> {
    let todos = input.get("todos")?.as_array()?;
    Some(
        todos
            .iter()
            .filter_map(|t| {
                Some(PlanItem {
                    content: t.get("content").and_then(Value::as_str)?.to_owned(),
                    status: plan_status(t.get("status").and_then(Value::as_str)),
                    active_form: t
                        .get("activeForm")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                })
            })
            .collect(),
    )
}

/// The task list kept by the `TaskCreate` / `TaskUpdate` / `TaskList` tools,
/// which newer Claude Code versions use instead of `TodoWrite`. Tool inputs
/// and outputs follow `sdk-tools.d.ts` of 2.1.331.
#[derive(Debug, Default)]
pub(crate) struct TaskBoard {
    tasks: Vec<(String, PlanItem)>,
}

impl TaskBoard {
    pub(crate) fn items(&self) -> Vec<PlanItem> {
        self.tasks.iter().map(|(_, item)| item.clone()).collect()
    }

    /// Applies a successful task tool call; `true` when the list changed.
    /// `structured` is the user message's `tool_use_result`, `text` the
    /// `tool_result` content.
    pub(crate) fn apply(
        &mut self,
        tool: &str,
        input: &Value,
        structured: Option<&Value>,
        text: Option<&str>,
    ) -> bool {
        match tool {
            "TaskCreate" => {
                let Some(subject) = input.get("subject").and_then(Value::as_str) else {
                    return false;
                };
                let id = structured
                    .and_then(|s| s.pointer("/task/id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| text.and_then(created_task_id))
                    .unwrap_or_else(|| (self.tasks.len() + 1).to_string());
                self.tasks.retain(|(t, _)| *t != id);
                let item = PlanItem {
                    content: subject.to_owned(),
                    status: PlanItemStatus::Pending,
                    active_form: None,
                };
                self.tasks.push((id, item));
                true
            }
            "TaskUpdate" => {
                let Some(id) = input.get("taskId").and_then(Value::as_str) else { return false };
                let status = input.get("status").and_then(Value::as_str);
                if status == Some("deleted") {
                    let before = self.tasks.len();
                    self.tasks.retain(|(t, _)| t != id);
                    return before != self.tasks.len();
                }
                let Some((_, item)) = self.tasks.iter_mut().find(|(t, _)| t == id) else {
                    return false;
                };
                if let Some(subject) = input.get("subject").and_then(Value::as_str) {
                    item.content = subject.to_owned();
                }
                if status.is_some() {
                    item.status = plan_status(status);
                }
                true
            }
            "TaskList" => {
                let Some(tasks) = structured.and_then(|s| s.get("tasks")).and_then(Value::as_array)
                else {
                    return false;
                };
                self.tasks = tasks
                    .iter()
                    .filter_map(|t| {
                        let id = t.get("id").and_then(Value::as_str)?.to_owned();
                        let content = t.get("subject").and_then(Value::as_str)?.to_owned();
                        let status = plan_status(t.get("status").and_then(Value::as_str));
                        Some((id, PlanItem { content, status, active_form: None }))
                    })
                    .collect();
                true
            }
            _ => false,
        }
    }
}

/// `Task #<id> created successfully: ...` (the text the tool returns).
fn created_task_id(text: &str) -> Option<String> {
    let rest = text.split("Task #").nth(1)?;
    let id: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    (!id.is_empty()).then_some(id)
}

/// Turn totals from a `result` message. Only fields the CLI reported are set.
/// `context_used` is the prompt size of the turn's last main-thread API call
/// (from its `message_start` usage); `context_limit` is the largest
/// `modelUsage.*.contextWindow`.
pub(crate) fn usage_from_result(result: &Value, context_used: Option<u64>) -> Option<AgentEvent> {
    let usage = result.get("usage").filter(|u| u.is_object());
    let field = |name: &str| usage.and_then(|u| u.get(name)).and_then(Value::as_u64);
    let input_tokens = field("input_tokens");
    let output_tokens = field("output_tokens");
    let cache_tokens =
        match (field("cache_read_input_tokens"), field("cache_creation_input_tokens")) {
            (None, None) => None,
            (read, write) => Some(read.unwrap_or(0) + write.unwrap_or(0)),
        };
    let cost_usd = result.get("total_cost_usd").and_then(Value::as_f64);
    let context_limit = result
        .get("modelUsage")
        .and_then(Value::as_object)
        .and_then(|models| {
            models.values().filter_map(|m| m.get("contextWindow").and_then(Value::as_u64)).max()
        })
        .filter(|&limit| limit > 0);
    if input_tokens.is_none()
        && output_tokens.is_none()
        && cache_tokens.is_none()
        && cost_usd.is_none()
        && context_limit.is_none()
    {
        return None;
    }
    Some(AgentEvent::Usage {
        input_tokens,
        output_tokens,
        cache_tokens,
        cost_usd,
        context_used: context_used.filter(|_| context_limit.is_some() || input_tokens.is_some()),
        context_limit,
    })
}

/// Prompt size from a `message_start` stream event's `message.usage`.
pub(crate) fn prompt_tokens(message: &Value) -> Option<u64> {
    let usage = message.get("usage")?;
    let field = |name: &str| usage.get(name).and_then(Value::as_u64);
    let input = field("input_tokens")?;
    Some(
        input
            + field("cache_read_input_tokens").unwrap_or(0)
            + field("cache_creation_input_tokens").unwrap_or(0),
    )
}

/// The latest `rate_limit_event.rate_limit_info`. Verified schema:
/// `status: allowed | allowed_warning | rejected`, `resetsAt?: int` (Unix
/// seconds: the CLI compares it with `Date.now() / 1000`), `rateLimitType?:
/// five_hour | seven_day | seven_day_opus | seven_day_sonnet |
/// seven_day_overage_included | overage`, `errorCode?: credits_required`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RateLimit {
    pub status: String,
    pub resets_at: Option<i64>,
    pub kind: Option<String>,
    pub error_code: Option<String>,
}

pub(crate) fn rate_limit(event: &Value) -> Option<RateLimit> {
    let info = event.get("rate_limit_info")?;
    let text = |k: &str| info.get(k).and_then(Value::as_str).map(str::to_owned);
    Some(RateLimit {
        status: text("status")?,
        resets_at: info
            .get("resetsAt")
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))),
        kind: text("rateLimitType"),
        error_code: text("errorCode"),
    })
}

/// The order windows are listed in: the session window first.
const WINDOW_ORDER: [&str; 5] =
    ["five_hour", "seven_day", "seven_day_opus", "seven_day_sonnet", "seven_day_overage_included"];

/// The limit windows of a `rate_limit_event`, by `rateLimitType`. Verified
/// (2.1.331, captured live): `rate_limit_info.unifiedWindows` holds every
/// tracked window as `{utilization: 0–1 fraction (can pass 1), resetsAt:
/// Unix seconds, status?, surpassedThreshold?}` for `five_hour`,
/// `seven_day` and `seven_day_overage_included`; it is absent for API-key,
/// Bedrock and Vertex sessions. The top-level `rateLimitType` /
/// `utilization` / `resetsAt` describe the window currently limiting
/// (which can be `seven_day_opus` or `seven_day_sonnet`, never in
/// `unifiedWindows`); it is used only when it carries a `utilization`.
/// `overage` (usage credits) is not a plan window and is skipped.
pub(crate) fn limit_windows(event: &Value) -> Vec<(String, f64, Option<i64>)> {
    let Some(info) = event.get("rate_limit_info") else { return Vec::new() };
    let seconds = |v: &Value| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64));
    let mut windows: Vec<(String, f64, Option<i64>)> = Vec::new();
    if let Some(unified) = info.get("unifiedWindows").and_then(Value::as_object) {
        for (kind, window) in unified {
            let Some(used) = window.get("utilization").and_then(Value::as_f64) else { continue };
            windows.push((kind.clone(), used * 100.0, window.get("resetsAt").and_then(seconds)));
        }
    }
    if let (Some(kind), Some(used)) = (
        info.get("rateLimitType").and_then(Value::as_str),
        info.get("utilization").and_then(Value::as_f64),
    ) && !windows.iter().any(|(k, ..)| k == kind)
    {
        windows.push((kind.to_owned(), used * 100.0, info.get("resetsAt").and_then(seconds)));
    }
    windows.retain(|(kind, used, _)| kind != "overage" && used.is_finite());
    windows
}

/// Sorts windows into [`WINDOW_ORDER`] (unknown kinds last, by name).
pub(crate) fn window_rank(kind: &str) -> (usize, String) {
    let ix = WINDOW_ORDER.iter().position(|k| *k == kind).unwrap_or(WINDOW_ORDER.len());
    (ix, kind.to_owned())
}

/// The plan of the `initialize` response's `account` (verified:
/// `subscriptionType: "Claude Team"`; the fake agent sends `"max"`).
pub(crate) fn plan(response: &Value) -> Option<String> {
    let raw = response.pointer("/account/subscriptionType").and_then(Value::as_str)?;
    bhippi_protocol::plan_display(raw)
}

/// Why a failed turn means the account cannot serve this chat now.
///
/// `api_error` is the assistant message's `error` field (verified enum:
/// `authentication_failed | oauth_org_not_allowed | account_on_hold |
/// verification_required | billing_error | rate_limit | overloaded | ...`),
/// `status` the HTTP status (`api_error_status`). Mapping `account_on_hold` and
/// `verification_required` to `AuthExpired`, and the HTTP status fallbacks,
/// are inferred.
pub(crate) fn exhausted(
    api_error: Option<&str>,
    status: Option<u64>,
    limit: Option<&RateLimit>,
) -> Option<(ExhaustedReason, Option<i64>)> {
    let rejected = limit.filter(|l| l.status == "rejected");
    let resets_at = limit.and_then(|l| l.resets_at);
    let limit_reason = |l: &RateLimit| {
        if l.error_code.as_deref() == Some("credits_required")
            || l.kind.as_deref() == Some("overage")
        {
            ExhaustedReason::Quota
        } else {
            ExhaustedReason::UsageLimit
        }
    };
    match (api_error, status) {
        (
            Some(
                "authentication_failed"
                | "oauth_org_not_allowed"
                | "account_on_hold"
                | "verification_required",
            ),
            _,
        )
        | (None, Some(401 | 403)) => Some((ExhaustedReason::AuthExpired, None)),
        (Some("billing_error"), _) | (None, Some(402)) => {
            Some((ExhaustedReason::Quota, rejected.and_then(|l| l.resets_at)))
        }
        (Some("rate_limit"), _) | (None, Some(429)) => Some(match rejected {
            Some(l) => (limit_reason(l), l.resets_at),
            None => (ExhaustedReason::RateLimit, resets_at),
        }),
        // A turn that failed while the latest limit reading says rejected.
        _ => rejected.map(|l| (limit_reason(l), l.resets_at)),
    }
}

/// Whether a failed turn's API error may pass by itself: the server was
/// overloaded or failed (`overloaded`, `api_error`, HTTP 5xx / 529). The
/// enum values are the verified ones listed at [`exhausted`]; the status
/// fallback is inferred.
pub(crate) fn transient(api_error: Option<&str>, status: Option<u64>) -> bool {
    matches!(api_error, Some("overloaded" | "api_error"))
        || status.is_some_and(|s| (500..600).contains(&s))
}

/// The words every adapter adds to an error that may pass by itself.
pub(crate) const TRANSIENT_MARK: &str = "(temporary server error)";

/// `error` with [`TRANSIENT_MARK`] at its end (once).
pub(crate) fn mark_transient(error: String) -> String {
    if error.contains(TRANSIENT_MARK) { error } else { format!("{error} {TRANSIENT_MARK}") }
}

/// Whether the `account` object of the `initialize` response shows any way to
/// authenticate. Verified fields: `email, organization, subscriptionType,
/// tokenSource, apiKeySource, apiProvider`; logged out is observed as
/// `{"tokenSource":"none","apiProvider":"firstParty"}`.
pub(crate) fn account_signed_in(account: &Value) -> bool {
    let text = |k: &str| account.get(k).and_then(Value::as_str);
    if text("apiProvider").is_some_and(|p| p != "firstParty") {
        return true; // Bedrock, Vertex, a gateway, ...: auth is external.
    }
    let present = |k: &str| text(k).is_some_and(|s| !s.is_empty() && s != "none");
    present("tokenSource")
        || present("apiKeySource")
        || present("subscriptionType")
        || present("email")
}

/// `claude auth status --json`. Verified with 2.1.332 signed out (empty
/// `CLAUDE_CONFIG_DIR`): `{"loggedIn":false,"authMethod":"none",
/// "apiProvider":"firstParty",...}`. Signed in with a claude.ai login the
/// CLI adds `email, orgId, orgName, subscriptionType` (read from its source,
/// not captured: that needs a real sign-in).
pub(crate) fn auth_status(value: &Value) -> bhippi_protocol::AccountStatusReport {
    let text =
        |k: &str| value.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let identity = bhippi_protocol::AccountIdentity {
        email: text("email").map(str::to_owned),
        org_id: text("orgId").map(str::to_owned),
        org_name: text("orgName").map(str::to_owned),
        plan: text("subscriptionType").and_then(bhippi_protocol::plan_display),
    };
    bhippi_protocol::AccountStatusReport {
        logged_in: value.get("loggedIn").and_then(Value::as_bool),
        identity: (identity != bhippi_protocol::AccountIdentity::default()).then_some(identity),
    }
}

/// The `models` of the `initialize` response. Verified shape (2.1.331):
/// `[{value, displayName, description, resolvedModel?, supportsEffort?,
/// supportedEffortLevels?: ["low", ...], ...}]`. The CLI's own default is the
/// entry whose `value` is `"default"` (it has no explicit default flag).
pub(crate) fn models(response: &Value) -> Vec<ModelInfo> {
    let Some(models) = response.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<ModelInfo> = Vec::new();
    for model in models {
        let text = |k: &str| model.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
        let Some(id) = text("value") else { continue };
        if out.iter().any(|m| m.id == id) {
            continue;
        }
        let efforts = if model.get("supportsEffort").and_then(Value::as_bool) == Some(false) {
            Vec::new()
        } else {
            model
                .get("supportedEffortLevels")
                .and_then(Value::as_array)
                .map(|levels| levels.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default()
        };
        out.push(ModelInfo {
            id: id.to_owned(),
            display_name: text("displayName").unwrap_or(id).to_owned(),
            description: text("description").map(str::to_owned),
            is_default: id == "default",
            default_effort: None,
            reasoning_efforts: efforts,
        });
    }
    out
}

/// Offers "ultracode" after the levels of each model that has the extra high
/// effort it runs at.
pub(crate) fn add_ultracode(models: &mut [ModelInfo]) {
    for model in models {
        let levels = &mut model.reasoning_efforts;
        if levels.iter().any(|l| l == "xhigh") && !levels.iter().any(|l| l == "ultracode") {
            levels.push("ultracode".to_owned());
        }
    }
}

/// The `commands` of the `initialize` answer or of a `system/commands_changed`
/// message: the slash commands and skills that work in stream-json mode.
/// Verified shape (2.1.332): `[{name, description, argumentHint, builtin?,
/// aliases?}]`; skills and custom commands have no `builtin`. `None` when
/// the field is missing (not when the list is empty).
pub(crate) fn commands(message: &Value) -> Option<Vec<bhippi_protocol::AgentCommand>> {
    let list = message.get("commands")?.as_array()?;
    let commands = list
        .iter()
        .filter_map(|c| {
            let text = |k: &str| c.get(k).and_then(Value::as_str).map(str::trim);
            let name = text("name").filter(|n| !n.is_empty())?;
            let command = bhippi_protocol::AgentCommand {
                name: name.to_owned(),
                description: text("description").unwrap_or_default().to_owned(),
                argument_hint: text("argumentHint").filter(|h| !h.is_empty()).map(str::to_owned),
                aliases: c
                    .get("aliases")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default(),
                skill: c.get("builtin").and_then(Value::as_bool) != Some(true),
            };
            bhippi_protocol::is_listed(&command).then_some(command)
        })
        .collect();
    Some(commands)
}

/// `--mcp-config` JSON for our (HTTP) servers; `None` when there are none.
pub(crate) fn mcp_config(servers: &[McpServerRef]) -> Option<String> {
    if servers.is_empty() {
        return None;
    }
    let servers: Map<String, Value> = servers
        .iter()
        .map(|s| {
            // A server that is only a command (one the user added).
            if s.url.is_empty()
                && let Some(stdio) = &s.stdio
            {
                let env: Map<String, Value> =
                    stdio.env.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
                let entry = json!({
                    "type": "stdio", "command": stdio.command, "args": stdio.args, "env": env,
                });
                return (s.name.clone(), entry);
            }
            let headers: Map<String, Value> =
                s.headers.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
            let mut entry = json!({ "type": "http", "url": s.url });
            if !headers.is_empty() {
                entry["headers"] = Value::Object(headers);
            }
            (s.name.clone(), entry)
        })
        .collect();
    Some(json!({ "mcpServers": servers }).to_string())
}

/// One stream-JSON user message. Attached images go as base64 `image`
/// content blocks (the Messages API shape the CLI passes on); other files,
/// and images that cannot be read, are listed as absolute paths after the
/// text for the model to read (`@` mentions in `-p` input are not
/// verified, so they are not relied on).
pub(crate) fn user_message(input: &UserInput, session_id: &str) -> Value {
    let (images, mut others) = crate::attach::split(input);
    let mut blocks = Vec::new();
    for path in images {
        match crate::attach::load_image(&path) {
            Ok(image) => blocks.push(json!({
                "type": "image",
                "source": { "type": "base64", "media_type": image.media_type, "data": image.base64() }
            })),
            Err(_) => others.push(path),
        }
    }
    let text = crate::attach::text_with_files(&input.text, &others);
    let mut content = vec![json!({ "type": "text", "text": text })];
    content.extend(blocks);
    let mut message = json!({
        "type": "user",
        "message": { "role": "user", "content": content },
        "parent_tool_use_id": null,
        "session_id": session_id
    });
    // Claude keeps our uuid as the message's own id: `rewind_conversation`
    // names the message by it later (verified on 2.1.332).
    if let Some(id) = &input.id {
        message["uuid"] = Value::String(id.clone());
    }
    message
}

/// The `rewind_conversation` control request (found in the 2.1.332 binary,
/// verified live): drops the message `uuid` and everything after it.
pub(crate) fn rewind_conversation_request(uuid: &str) -> Value {
    json!({ "subtype": "rewind_conversation", "target_message_uuid": uuid })
}

/// The answer to `rewind_conversation`: `Ok(())` when it rewound, else why
/// not (`{"rewound": false, "reason": "target_not_found", "error": …}`).
pub(crate) fn rewind_outcome(response: &Value) -> Result<(), String> {
    if response.get("rewound").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    Err(response
        .get("error")
        .or_else(|| response.get("reason"))
        .and_then(Value::as_str)
        .unwrap_or("the conversation was not rewound")
        .to_owned())
}

/// A user message written while a turn runs: carries the recorded
/// message's id as its `uuid` (the replayed echo and the result's
/// `user_message_uuids` name it once Claude took it in) and, for "Send
/// now", `priority: "now"` (else Claude's default "next": read as soon as
/// the running tool calls finish).
///
/// It also asks Claude (`requeue_if_interrupted_within_ms`, read by CLIs
/// that advertise `interrupt_requeue_taken_v1`, ignored by others) to put
/// the message back in its queue when an interrupt stops the turn that had
/// just taken it in, so Esc never swallows it: it runs right after instead.
pub(crate) fn steer_message(input: &UserInput, session_id: &str, uuid: &str, now: bool) -> Value {
    let mut message = user_message(input, session_id);
    message["uuid"] = Value::String(uuid.to_owned());
    if now {
        message["priority"] = Value::String("now".to_owned());
    }
    message["requeue_if_interrupted_within_ms"] = json!(REQUEUE_WINDOW_MS);
    message
}

/// The longest window Claude honours for putting a message back after an interrupt.
const REQUEUE_WINDOW_MS: u64 = 10_000;

/// The ids an `interrupt` answer lists under `still_queued`: messages sent
/// mid-turn that survive the interrupt and run right after it. `None` when
/// the answer does not say (older CLIs).
pub(crate) fn still_queued(response: &Value) -> Option<Vec<String>> {
    let list = response.get("still_queued")?.as_array()?;
    Some(list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

/// Whether a refused `stop_task` means the task is not running any more
/// (both wordings found in the 2.1.358 binary).
pub(crate) fn task_is_gone(error: &str) -> bool {
    error.contains("No task found with ID") || error.contains("is not running (status:")
}

/// The plan of an `ExitPlanMode` call. Claude Code adds `plan` (the plan
/// file's text) and `planFilePath` to the tool's input before asking
/// (`sdk-tools.d.ts` of 2.1.33x lists neither: the CLI fills them in);
/// without `plan` the file is read (`read_file`), else any other text
/// field is taken.
pub(crate) fn exit_plan_text(input: &Value, read_file: impl Fn(&str) -> Option<String>) -> String {
    let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    if let Some(plan) = input.get("plan").and_then(text) {
        return plan;
    }
    if let Some(plan) = input
        .get("planFilePath")
        .and_then(Value::as_str)
        .and_then(read_file)
        .and_then(|raw| text(&Value::String(raw)))
    {
        return plan;
    }
    input
        .as_object()
        .and_then(|fields| {
            fields.iter().filter(|(k, _)| k.as_str() != "planFilePath").find_map(|(_, v)| text(v))
        })
        .unwrap_or_default()
}

/// The mode's name in a `setMode` permission update. "default" rather
/// than the "manual" alias, which only some schemas take.
fn set_mode_name(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "default",
        other => permission_mode_name(other),
    }
}

/// Allows an `ExitPlanMode` call and moves the session to `mode` with it,
/// the way Claude's own app does ("Yes, and use auto mode" / "Yes,
/// manually approve edits"): a `setMode` permission update for the session.
pub(crate) fn allow_plan(request_id: &str, input: &Value, mode: PermissionMode) -> Value {
    let update =
        json!([{ "type": "setMode", "mode": set_mode_name(mode), "destination": "session" }]);
    allow(request_id, input, Some(&update))
}

/// The id of a user message Claude echoed back (`--replay-user-messages`):
/// the moment it took the message in. Tool results are not echoes.
pub(crate) fn replayed_uuid(message: &Value) -> Option<&str> {
    if message.get("type").and_then(Value::as_str) != Some("user") {
        return None;
    }
    let content = message.pointer("/message/content");
    let tool_result = content.and_then(Value::as_array).is_some_and(|blocks| {
        blocks.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
    });
    if tool_result {
        return None;
    }
    message.get("uuid").and_then(Value::as_str)
}

/// The ids of the user messages a `result` says the turn took in.
pub(crate) fn result_message_uuids(result: &Value) -> Vec<String> {
    result
        .get("user_message_uuids")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

pub(crate) fn control_request(request_id: &str, request: Value) -> Value {
    json!({ "type": "control_request", "request_id": request_id, "request": request })
}

pub(super) fn control_success(request_id: &str, response: Value) -> Value {
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request_id, "response": response }
    })
}

/// Answer to a CLI control request we do not serve.
pub(crate) fn control_error(request_id: &str, error: &str) -> Value {
    json!({
        "type": "control_response",
        "response": { "subtype": "error", "request_id": request_id, "error": error }
    })
}

/// `can_use_tool` allow. The original input is echoed as `updatedInput`;
/// `updated_permissions` (the request's `permission_suggestions`) makes the
/// approval stick ("always").
pub(crate) fn allow(request_id: &str, input: &Value, updated_permissions: Option<&Value>) -> Value {
    let mut result = json!({ "behavior": "allow", "updatedInput": input });
    if let Some(perms) = updated_permissions.filter(|p| p.as_array().is_some_and(|a| !a.is_empty()))
    {
        result["updatedPermissions"] = perms.clone();
    }
    control_success(request_id, result)
}

/// The questions of an `AskUserQuestion` tool call. Verified shape (the
/// SDK's `AskUserQuestionInput`): `{questions: [{question, header,
/// options: [{label, description, preview?}], multiSelect}]}`; "Other" is
/// always offered by the client.
pub(crate) fn questions(input: &Value) -> Vec<Question> {
    let Some(list) = input.get("questions").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|q| {
            let text = |k: &str| q.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let question = text("question");
            if question.is_empty() {
                return None;
            }
            let options = q
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|o| {
                            let label = o.get("label").and_then(Value::as_str)?.to_owned();
                            let description = o
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            Some(QuestionOption { label, description })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(Question {
                id: question.clone(),
                header: text("header"),
                question,
                options,
                multi_select: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
                allow_other: true,
            })
        })
        .collect()
}

/// `AskUserQuestion` answered: allowed with the input plus `answers`
/// (question text → the answer; picked labels joined with ", ", the SDK's
/// `AskUserQuestionOutput` shape).
pub(crate) fn answer_questions(
    request_id: &str,
    input: &Value,
    questions: &[Question],
    answers: &[QuestionAnswer],
) -> Value {
    let map: Map<String, Value> = questions
        .iter()
        .zip(answers)
        .filter(|(_, a)| !a.is_empty())
        .map(|(q, a)| (q.question.clone(), Value::String(a.joined())))
        .collect();
    let mut updated = if input.is_object() { input.clone() } else { json!({}) };
    updated["answers"] = Value::Object(map);
    control_success(request_id, json!({ "behavior": "allow", "updatedInput": updated }))
}

/// `can_use_tool` deny; `interrupt` also stops the turn.
pub(crate) fn deny(request_id: &str, message: &str, interrupt: bool) -> Value {
    let mut result = json!({ "behavior": "deny", "message": message });
    if interrupt {
        result["interrupt"] = Value::Bool(true);
    }
    control_success(request_id, result)
}

/// `(request_id, Ok(response) | Err(error))` of a `control_response`.
pub(crate) fn control_response(message: &Value) -> Option<(String, Result<Value, String>)> {
    let response = message.get("response")?;
    let id = response.get("request_id").and_then(Value::as_str)?.to_owned();
    let result = match response.get("subtype").and_then(Value::as_str) {
        Some("success") => Ok(response.get("response").cloned().unwrap_or(Value::Null)),
        _ => {
            Err(response.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_owned())
        }
    };
    Some((id, result))
}

/// The error text of a failed `result` message.
pub(crate) fn result_error(result: &Value) -> Option<String> {
    let subtype = result.get("subtype").and_then(Value::as_str).unwrap_or("success");
    let is_error = result.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    if !is_error && subtype == "success" {
        return None;
    }
    let text = result
        .get("result")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let errors: Vec<&str> = result
                .get("errors")
                .and_then(Value::as_array)
                .map(|e| e.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            (!errors.is_empty()).then(|| errors.join("\n"))
        });
    Some(text.unwrap_or_else(|| match subtype {
        "error_max_turns" => "reached its turn limit".to_owned(),
        "error_max_budget_usd" => "reached its budget limit".to_owned(),
        "error_during_execution" => "failed during execution".to_owned(),
        other => format!("the turn failed ({other})"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mid_turn_messages_carry_their_id_and_priority() {
        let input = UserInput::text("also the docs");
        let next = steer_message(&input, "s", "u-1", false);
        assert_eq!(next["uuid"], "u-1");
        assert!(next.get("priority").is_none(), "Claude's default is next");
        assert_eq!(next["message"]["content"][0]["text"], "also the docs");
        assert_eq!(steer_message(&input, "s", "u-1", true)["priority"], "now");

        // The echo names the message; tool results are not echoes.
        let echo = json!({ "type": "user", "uuid": "u-1", "isReplay": true,
            "message": { "role": "user", "content": [{ "type": "text", "text": "also the docs" }] } });
        assert_eq!(replayed_uuid(&echo), Some("u-1"));
        let result = json!({ "type": "user", "uuid": "x",
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t" }] } });
        assert_eq!(replayed_uuid(&result), None);
        let done = json!({ "type": "result", "user_message_uuids": ["u-1", "u-2"] });
        assert_eq!(result_message_uuids(&done), vec!["u-1", "u-2"]);
        assert!(result_message_uuids(&json!({ "type": "result" })).is_empty());
    }

    #[test]
    fn maps_tool_kinds_and_titles() {
        assert_eq!(tool_kind("Bash"), ToolKind::Bash);
        for name in ["Edit", "Write", "MultiEdit", "NotebookEdit"] {
            assert_eq!(tool_kind(name), ToolKind::Edit);
        }
        assert_eq!(tool_kind("Read"), ToolKind::Read);
        assert_eq!(tool_kind("Grep"), ToolKind::Search);
        assert_eq!(tool_kind("Glob"), ToolKind::Search);
        assert_eq!(tool_kind("WebFetch"), ToolKind::Web);
        assert_eq!(tool_kind("WebSearch"), ToolKind::Web);
        assert_eq!(tool_kind("mcp__bhippi__open"), ToolKind::Mcp);
        assert_eq!(tool_kind("TodoWrite"), ToolKind::Other);

        assert_eq!(tool_title("Bash", &json!({ "command": "cargo test\n--all" })), "cargo test…");
        assert_eq!(tool_title("Read", &json!({ "file_path": "C:\\a.rs" })), "Read C:\\a.rs");
        assert_eq!(tool_title("Grep", &json!({ "pattern": "fn main" })), "Search for fn main");
        assert_eq!(tool_title("mcp__bhippi__open", &json!({})), "bhippi: open");
        assert_eq!(tool_title("Mystery", &json!({})), "Mystery");

        let watch = json!({ "command": " tail -f a.log\n", "description": "errors" });
        assert_eq!(runs("Monitor", &watch), Some("tail -f a.log"));
        let listen = json!({ "ws": { "url": "wss://example.com/feed" }, "description": "feed" });
        assert_eq!(runs("Monitor", &listen), Some("wss://example.com/feed"));
        assert_eq!(runs("Bash", &json!({ "description": "Run the tests" })), None);
    }

    #[test]
    fn todo_write_and_task_tools_become_plans() {
        let items = todo_items(&json!({ "todos": [
            { "content": "a", "status": "completed", "activeForm": "A" },
            { "content": "b", "status": "in_progress", "activeForm": "B" },
            { "content": "c", "status": "pending", "activeForm": "C" }
        ]}))
        .unwrap_or_default();
        let statuses: Vec<_> = items.iter().map(|i| i.status).collect();
        assert_eq!(
            statuses,
            [PlanItemStatus::Completed, PlanItemStatus::InProgress, PlanItemStatus::Pending]
        );

        let mut board = TaskBoard::default();
        assert!(board.apply(
            "TaskCreate",
            &json!({ "subject": "Write code", "description": "x" }),
            Some(&json!({ "task": { "id": "7", "subject": "Write code" } })),
            None
        ));
        assert!(board.apply(
            "TaskCreate",
            &json!({ "subject": "Test", "description": "y" }),
            None,
            Some("Task #8 created successfully: Test")
        ));
        assert!(board.apply(
            "TaskUpdate",
            &json!({ "taskId": "7", "status": "completed" }),
            None,
            None
        ));
        assert!(!board.apply(
            "TaskUpdate",
            &json!({ "taskId": "99", "status": "completed" }),
            None,
            None
        ));
        assert_eq!(
            board.items(),
            [
                PlanItem {
                    content: "Write code".into(),
                    status: PlanItemStatus::Completed,
                    active_form: None
                },
                PlanItem {
                    content: "Test".into(),
                    status: PlanItemStatus::Pending,
                    active_form: None
                },
            ]
        );
        assert!(board.apply(
            "TaskUpdate",
            &json!({ "taskId": "8", "status": "deleted" }),
            None,
            None
        ));
        assert_eq!(board.items().len(), 1);
    }

    #[test]
    fn tool_result_content_shapes() {
        assert_eq!(tool_result_text(Some(&json!("ok"))).as_deref(), Some("ok"));
        assert_eq!(
            tool_result_text(Some(&json!([{ "type": "text", "text": "a" }, { "type": "image" }])))
                .as_deref(),
            Some("a\n[image]")
        );
        assert_eq!(tool_result_text(Some(&json!(""))), None);
        assert_eq!(tool_result_text(None), None);
    }

    #[test]
    fn usage_is_never_invented() {
        assert_eq!(
            usage_from_result(&json!({ "type": "result", "subtype": "success" }), Some(5)),
            None
        );
        let result = json!({
            "type": "result",
            "usage": { "input_tokens": 100, "output_tokens": 50, "cache_read_input_tokens": 20 },
            "total_cost_usd": 0.25,
            "modelUsage": { "claude-x": { "costUSD": 0.25, "contextWindow": 200000 } }
        });
        assert_eq!(
            usage_from_result(&result, Some(1200)),
            Some(AgentEvent::Usage {
                input_tokens: Some(100),
                output_tokens: Some(50),
                cache_tokens: Some(20),
                cost_usd: Some(0.25),
                context_used: Some(1200),
                context_limit: Some(200_000),
            })
        );
        let start = json!({ "usage": { "input_tokens": 3, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 7 } });
        assert_eq!(prompt_tokens(&start), Some(1010));
    }

    #[test]
    fn classifies_account_failures() {
        let rejected = RateLimit {
            status: "rejected".into(),
            resets_at: Some(1_767_225_600),
            kind: Some("five_hour".into()),
            error_code: None,
        };
        let allowed = RateLimit { status: "allowed".into(), ..rejected.clone() };
        assert_eq!(
            exhausted(Some("authentication_failed"), None, None),
            Some((ExhaustedReason::AuthExpired, None))
        );
        assert_eq!(
            exhausted(Some("rate_limit"), Some(429), Some(&rejected)),
            Some((ExhaustedReason::UsageLimit, Some(1_767_225_600)))
        );
        assert_eq!(
            exhausted(Some("rate_limit"), Some(429), Some(&allowed)),
            Some((ExhaustedReason::RateLimit, Some(1_767_225_600)))
        );
        let credits = RateLimit {
            error_code: Some("credits_required".into()),
            kind: None,
            ..rejected.clone()
        };
        assert_eq!(
            exhausted(Some("rate_limit"), None, Some(&credits)),
            Some((ExhaustedReason::Quota, Some(1_767_225_600)))
        );
        assert_eq!(
            exhausted(Some("billing_error"), None, None),
            Some((ExhaustedReason::Quota, None))
        );
        assert_eq!(exhausted(Some("overloaded"), Some(529), None), None);
        assert!(transient(Some("overloaded"), Some(529)));
        assert!(transient(None, Some(503)));
        assert!(!transient(Some("rate_limit"), Some(429)));
        assert!(!transient(Some("authentication_failed"), None));
        assert_eq!(mark_transient(mark_transient("x".into())), "x (temporary server error)");
        assert_eq!(exhausted(None, None, Some(&allowed)), None);
        assert_eq!(
            exhausted(None, None, Some(&rejected)),
            Some((ExhaustedReason::UsageLimit, Some(1_767_225_600)))
        );
        assert_eq!(
            rate_limit(&json!({ "type": "rate_limit_event", "rate_limit_info": {
                "status": "rejected", "resetsAt": 1_767_225_600, "rateLimitType": "five_hour"
            }})),
            Some(rejected)
        );
    }

    #[test]
    fn auth_status_reports_sign_in_and_identity() {
        // Captured from `claude auth status --json` 2.1.332 with an empty CLAUDE_CONFIG_DIR.
        let out = json!({ "loggedIn": false, "authMethod": "none", "apiProvider": "firstParty",
            "analyticsDisabled": false, "loginExpiresAt": null, "consoleProfileSignInOffered": true });
        let report = auth_status(&out);
        assert_eq!(report.logged_in, Some(false));
        assert_eq!(report.identity, None);
        let out = json!({ "loggedIn": true, "authMethod": "claude.ai", "email": "b@corp.io",
            "orgId": "org-9", "orgName": "Corp", "subscriptionType": "team" });
        let report = auth_status(&out);
        assert_eq!(report.logged_in, Some(true));
        let identity = report.identity.unwrap();
        assert_eq!(identity.email.as_deref(), Some("b@corp.io"));
        assert_eq!(identity.org_id.as_deref(), Some("org-9"));
        assert_eq!(identity.plan.as_deref(), Some("Team"));
    }

    #[test]
    fn account_sign_in_detection() {
        // Captured from `claude` 2.1.331 with an empty CLAUDE_CONFIG_DIR.
        assert!(!account_signed_in(&json!({ "tokenSource": "none", "apiProvider": "firstParty" })));
        assert!(!account_signed_in(&json!({})));
        assert!(account_signed_in(
            &json!({ "tokenSource": "claude.ai", "apiProvider": "firstParty" })
        ));
        assert!(account_signed_in(&json!({ "apiKeySource": "ANTHROPIC_API_KEY" })));
        assert!(account_signed_in(&json!({ "apiProvider": "bedrock" })));
    }

    #[test]
    fn commands_from_the_initialize_response() {
        // Trimmed from 2.1.332's answer.
        let response = json!({ "commands": [
            { "name": "compact", "description": "Free up context by summarizing the conversation so far",
              "argumentHint": "<optional custom summarization instructions>", "builtin": true },
            { "name": "code-review", "description": "Review the current diff", "argumentHint": "[low|high]",
              "aliases": ["review"], "builtin": true },
            { "name": "__remote-workflow", "description": "internal", "argumentHint": "", "builtin": true },
            { "name": "agents", "description": "(removed) Ask Claude to create subagents", "builtin": true },
            { "name": "docx", "description": "Word documents", "argumentHint": "",
              "aliases": ["anthropic-skills:docx"] }
        ] });
        let commands = commands(&response).unwrap();
        let names: Vec<&str> = commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["compact", "code-review", "docx"]);
        assert!(!commands[0].skill && commands[2].skill);
        assert_eq!(commands[1].aliases, ["review"]);
        assert_eq!(commands[2].argument_hint, None);
        assert!(commands[1].answers_to("review"));
        assert_eq!(super::commands(&json!({})), None);
    }

    #[test]
    fn models_from_the_initialize_response() {
        // Entries as captured from 2.1.331 (signed in), trimmed.
        let response = json!({ "models": [
            { "value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)",
              "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true,
              "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"],
              "supportsAdaptiveThinking": true, "supportsFastMode": true },
            { "value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "displayName": "Sonnet 5.5",
              "description": "Efficient for routine tasks", "supportsEffort": true,
              "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"] },
            { "value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001",
              "displayName": "Haiku 4.5", "description": "Fastest for quick answers", "supportsThinkingOff": true },
            { "value": "odd", "supportsEffort": false, "supportedEffortLevels": ["low"] },
            { "value": "sonnet", "displayName": "duplicate" },
            { "displayName": "no value" }
        ]});
        let models = models(&response);
        assert_eq!(
            models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["default", "sonnet", "claude-haiku-4-5-20251001", "odd"]
        );
        assert_eq!(
            models[0],
            ModelInfo {
                id: "default".into(),
                display_name: "Default (recommended)".into(),
                description: Some("Opus 5.5 · Best for everyday, complex tasks".into()),
                is_default: true,
                default_effort: None,
                reasoning_efforts: ["low", "medium", "high", "xhigh", "max"]
                    .map(String::from)
                    .to_vec(),
            }
        );
        assert!(!models[1].is_default);
        assert_eq!(models[1].display_name, "Sonnet 5.5");
        assert!(models[2].reasoning_efforts.is_empty());
        assert_eq!(models[3].display_name, "odd");
        assert_eq!(models[3].description, None);
        assert!(models[3].reasoning_efforts.is_empty());
        assert!(super::models(&json!({ "commands": [] })).is_empty());
        // Ultracode comes last, once, and only where extra high is offered.
        let mut models = models;
        super::add_ultracode(&mut models);
        super::add_ultracode(&mut models);
        assert_eq!(models[0].reasoning_efforts[4..], ["max", "ultracode"]);
        assert!(models[2].reasoning_efforts.is_empty());
    }

    #[test]
    fn control_messages() {
        let suggestions =
            json!([{ "type": "addRules", "behavior": "allow", "destination": "session" }]);
        let msg = allow("r1", &json!({ "a": 1 }), Some(&suggestions));
        assert_eq!(msg["type"], "control_response");
        assert_eq!(msg["response"]["request_id"], "r1");
        assert_eq!(msg["response"]["response"]["behavior"], "allow");
        assert_eq!(msg["response"]["response"]["updatedInput"], json!({ "a": 1 }));
        assert_eq!(msg["response"]["response"]["updatedPermissions"], suggestions);
        assert!(
            allow("r", &json!({}), Some(&json!([])))["response"]["response"]
                .get("updatedPermissions")
                .is_none()
        );
        let msg = deny("r2", "no", true);
        assert_eq!(
            msg["response"]["response"],
            json!({ "behavior": "deny", "message": "no", "interrupt": true })
        );
        assert_eq!(
            control_response(&json!({ "type": "control_response", "response": {
                "subtype": "error", "request_id": "x", "error": "bad" } })),
            Some(("x".into(), Err("bad".into())))
        );
    }

    #[test]
    fn mcp_config_json() {
        assert_eq!(mcp_config(&[]), None);
        let config = mcp_config(&[McpServerRef {
            name: "bhippi".into(),
            url: "http://127.0.0.1:1/mcp".into(),
            headers: vec![("Authorization".into(), "Bearer x".into())],
            stdio: None,
        }])
        .unwrap_or_default();
        let value: Value = serde_json::from_str(&config).unwrap_or_default();
        assert_eq!(
            value,
            json!({ "mcpServers": { "bhippi": {
                "type": "http", "url": "http://127.0.0.1:1/mcp", "headers": { "Authorization": "Bearer x" }
            }}})
        );
        let config = mcp_config(&[McpServerRef {
            name: "files".into(),
            url: String::new(),
            headers: Vec::new(),
            stdio: Some(bhippi_protocol::StdioServer {
                command: "npx".into(),
                args: vec!["server-files".into()],
                env: Vec::new(),
            }),
        }])
        .unwrap_or_default();
        let value: Value = serde_json::from_str(&config).unwrap_or_default();
        assert_eq!(
            value,
            json!({ "mcpServers": { "files": {
                "type": "stdio", "command": "npx", "args": ["server-files"], "env": {}
            }}})
        );
    }

    #[test]
    fn result_errors() {
        assert_eq!(result_error(&json!({ "subtype": "success", "is_error": false })), None);
        assert_eq!(
            result_error(&json!({ "subtype": "success", "is_error": true, "result": "Not logged in · Please run /login" }))
                .as_deref(),
            Some("Not logged in · Please run /login")
        );
        assert_eq!(
            result_error(&json!({ "subtype": "error_max_turns", "is_error": true })).as_deref(),
            Some("reached its turn limit")
        );
    }

    #[test]
    fn a_message_with_an_id_carries_it_as_its_uuid_and_rewinds_name_it() {
        let input = UserInput { id: Some("u-9".into()), ..UserInput::text("hi") };
        assert_eq!(user_message(&input, "s1")["uuid"], "u-9");
        assert!(user_message(&UserInput::text("hi"), "s1").get("uuid").is_none());
        let request = rewind_conversation_request("u-9");
        assert_eq!(request["subtype"], "rewind_conversation");
        assert_eq!(request["target_message_uuid"], "u-9");
        // Answers captured from 2.1.332.
        let ok = json!({ "rewound": true, "targetMessageUuid": "u-9", "prefillText": "hi",
            "precedingAssistantUuid": "a-1" });
        assert_eq!(rewind_outcome(&ok), Ok(()));
        let missing = json!({ "rewound": false, "prefillText": null, "precedingAssistantUuid": null,
            "error": "target not found", "reason": "target_not_found" });
        assert_eq!(rewind_outcome(&missing), Err("target not found".into()));
    }

    #[test]
    fn user_messages_carry_text_and_files() {
        let msg = user_message(
            &UserInput {
                text: "look".into(),
                files: vec!["C:\\x\\a.rs".into()],
                ..Default::default()
            },
            "s1",
        );
        assert_eq!(msg["type"], "user");
        assert_eq!(msg["session_id"], "s1");
        let text = msg["message"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.starts_with("look\n\nAttached files:\n- "), "{text}");
        assert!(text.ends_with("a.rs"), "{text}");
    }

    #[test]
    fn attached_images_go_as_base64_blocks() {
        let dir = std::env::temp_dir().join(format!("bhippi-claude-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("shot.png");
        let mut bytes = Vec::new();
        image::RgbImage::new(3, 2)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(&png, &bytes).unwrap();
        let missing = dir.join("gone.png");
        let msg = user_message(
            &UserInput {
                text: "see".into(),
                files: vec![png, missing, "C:\\x\\a.rs".into()],
                ..Default::default()
            },
            "s1",
        );
        let content = msg["message"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "{content:?}");
        let text = content[0]["text"].as_str().unwrap();
        assert!(text.contains("gone.png") && text.contains("a.rs") && !text.contains("shot"));
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["source"]["media_type"], "image/png");
        use base64::Engine as _;
        let data = content[1]["source"]["data"].as_str().unwrap();
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(data).unwrap(), bytes);
    }

    #[test]
    fn exit_plan_mode_gives_its_plan_and_allowing_sets_the_mode() {
        let none = |_: &str| None;
        let input = json!({ "plan": "# Plan\n- one", "planFilePath": "C:/p.md" });
        assert_eq!(exit_plan_text(&input, none), "# Plan\n- one");
        // Without `plan`: the file, else any other text.
        let input = json!({ "planFilePath": "C:/p.md" });
        assert_eq!(exit_plan_text(&input, |p| Some(format!("from {p}"))), "from C:/p.md");
        assert_eq!(exit_plan_text(&input, none), "");
        assert_eq!(exit_plan_text(&json!({ "text": " Do it " }), none), "Do it");

        let msg = allow_plan("r1", &json!({ "plan": "x" }), PermissionMode::Auto);
        let result = &msg["response"]["response"];
        assert_eq!(result["behavior"], "allow");
        assert_eq!(result["updatedInput"]["plan"], "x");
        assert_eq!(
            result["updatedPermissions"],
            json!([{ "type": "setMode", "mode": "auto", "destination": "session" }])
        );
        let msg = allow_plan("r1", &json!({}), PermissionMode::Ask);
        assert_eq!(msg["response"]["response"]["updatedPermissions"][0]["mode"], "default");
    }

    #[test]
    fn a_task_that_is_not_running_counts_as_stopped() {
        assert!(task_is_gone("No task found with ID: b1"));
        assert!(task_is_gone("Task b1 is not running (status: completed)"));
        assert!(!task_is_gone("permission denied"));
    }

    #[test]
    fn steer_messages_ask_to_be_put_back_after_an_interrupt() {
        let msg = steer_message(&UserInput::text("also"), "s1", "u-1", false);
        assert_eq!(msg["uuid"], "u-1");
        assert_eq!(msg["requeue_if_interrupted_within_ms"], 10_000);
        assert!(msg.get("priority").is_none());
        assert_eq!(still_queued(&json!({ "still_queued": ["a", "b"] })).unwrap(), ["a", "b"]);
        assert_eq!(still_queued(&json!({})), None);
    }

    #[test]
    fn todo_items_keep_the_active_form() {
        let items = todo_items(&json!({ "todos": [
            { "content": "Run tests", "status": "in_progress", "activeForm": "Running tests" },
            { "content": "Ship", "status": "pending", "activeForm": " " }
        ]}))
        .unwrap();
        assert_eq!(items[0].active_form.as_deref(), Some("Running tests"));
        assert_eq!(items[1].active_form, None);
    }

    #[test]
    fn ask_user_question_is_read_and_answered() {
        let input = json!({ "questions": [
            { "question": "Which library?", "header": "Library", "multiSelect": false,
              "options": [{ "label": "chrono", "description": "Full" }, { "label": "time", "description": "Small" }] },
            { "question": "Which parts?", "header": "Parts", "multiSelect": true,
              "options": [{ "label": "A", "description": "" }, { "label": "B", "description": "" }] },
            { "header": "no text" }
        ]});
        let qs = questions(&input);
        assert_eq!(qs.len(), 2);
        assert_eq!(qs[0].header, "Library");
        assert_eq!(
            qs[0].options[1],
            QuestionOption { label: "time".into(), description: "Small".into() }
        );
        assert!(qs[1].multi_select && qs[1].allow_other);
        let answers = [
            QuestionAnswer { selected: vec![], other: Some("jiff".into()) },
            QuestionAnswer { selected: vec!["A".into(), "B".into()], other: None },
        ];
        let msg = answer_questions("r1", &input, &qs, &answers);
        let result = &msg["response"]["response"];
        assert_eq!(result["behavior"], "allow");
        assert_eq!(result["updatedInput"]["questions"], input["questions"]);
        assert_eq!(
            result["updatedInput"]["answers"],
            json!({ "Which library?": "jiff", "Which parts?": "A, B" })
        );
    }
}
